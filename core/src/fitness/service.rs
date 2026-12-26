//! What the phone's service asks for and is told, in JSON.
//!
//! Android's service (`dioxus/android/kotlin/dev/kofler/zenosyne/fitness`)
//! has the sensors and a notification, and nothing of what they mean. It
//! hands what it measured to [`answer`], and does what comes back. It can run
//! while the app does not, so what it goes by is in a file, the [`Plan`].

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::activity::AUTO;
use super::live;
use super::recorder::{Event, Options, Phase, Setup};
use super::steps::{Counter, StepDay};
use super::{Activities, DeviceSettings, Origin, Settings, Store, Units, Workout, units};
use crate::fsutil::{Kind, write_atomic};

const PLAN: &str = "plan.json";
const STEPS: &str = "steps.json";
/// How often the steps are put in their file while they go up.
const WRITE_MS: i64 = 60_000;

/// Where the service and the app keep what they share, in the app's private
/// `files` directory.
pub fn directory(files: &Path) -> PathBuf {
	files.join("fitness")
}

/// The settings, as the service gets them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
	pub settings: Settings,
	pub device: DeviceSettings,
	pub units: Units,
	pub weight_kg: Option<f64>,
}

impl Plan {
	fn read(files: &Path) -> Self {
		std::fs::read(directory(files).join(PLAN))
			.ok()
			.and_then(|bytes| serde_json::from_slice(&bytes).ok())
			.unwrap_or_default()
	}

	/// Puts it where the service reads it. Returns whether it is news.
	pub fn publish(&self, files: &Path) -> std::io::Result<bool> {
		let directory = directory(files);
		let path = directory.join(PLAN);
		let plan = serde_json::to_vec(self)?;
		if std::fs::read(&path).is_ok_and(|known| known == plan) {
			return Ok(false);
		}
		std::fs::create_dir_all(&directory)?;
		write_atomic(&path, &plan, Kind::Private)?;
		Ok(true)
	}
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Request {
	/// These things happened, each at its time.
	Feed { events: Vec<(i64, Event)> },
	/// Record somebody who set off without starting anything.
	Alone { at: i64 },
	/// Keep the workout that was stopped.
	Save,
	/// Go on with a recording that was cut short, if there is one.
	Recover { at: i64 },
	/// The step sensor's number.
	Steps { at: i64, total: u64 },
}

/// Answers the service. `files` is the app's private files directory.
pub fn answer(files: &Path, request: &str) -> Result<Value, String> {
	let request = serde_json::from_str(request).map_err(|error| error.to_string())?;
	match request {
		Request::Feed { events } => Ok(reply(events)),
		Request::Alone { at } => {
			if live::look().is_some() {
				return Ok(reply([]));
			}
			let plan = Plan::read(files);
			let mut options = Options::new(&plan.settings, plan.units, plan.weight_kg);
			options.alone = true;
			let setup = Setup {
				id: super::new_id(),
				activity: Activities::default().get(AUTO).clone(),
				options,
				..Setup::default()
			};
			live::open(&directory(files), setup, at);
			Ok(reply([(at, Event::Begin)]))
		}
		Request::Save => {
			// It stays in its journal, and is saved when the app is next open.
			let store = Store::for_service(files).ok_or("The app has to be opened first.")?;
			Ok(match save(&store)? {
				Some(saved) => json!({
					"saved": saved.workout.id,
					"title": format!("{} recorded", saved.activity),
					"text": saved.text,
					// Nobody pressed anything, so it is news even in the app.
					"alone": saved.workout.origin == Origin::Automatic,
				}),
				None => json!({}),
			})
		}
		Request::Recover { at } => {
			live::recover(&directory(files), at);
			Ok(reply([]))
		}
		Request::Steps { at, total } => count_steps(files, at, total),
	}
}

/// What to do now, or nothing if nothing is being recorded.
fn reply(events: impl IntoIterator<Item = (i64, Event)>) -> Value {
	live::feed(events).map_or_else(|| json!({}), |reply| json!(reply))
}

/// A workout that was just kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
	pub workout: Workout,
	pub activity: String,
	pub text: String,
}

/// Puts the recording that was stopped in the database, and on its way to
/// wherever new workouts go. `None` if there is none, if somebody else just
/// did, or if there was nothing worth keeping in it.
pub fn save(store: &Store) -> Result<Option<Saved>, String> {
	// The app and the service may both see that it stopped.
	static SAVING: Mutex<()> = Mutex::new(());
	let _saving = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
	let stopped = || live::look().is_some_and(|live| live.state.phase == Phase::Stopped);
	if !stopped() {
		return Ok(None);
	}
	let activities = store.activities()?;
	let Some((workout, track)) = live::finished(&activities) else {
		live::close();
		return Ok(None);
	};
	store.put(&workout, Some(&track))?;
	let shown = live::units().unwrap_or_default();
	if let Err(error) = store.queue_export(&workout.id) {
		log::warn!("a new workout will not be exported: {error}");
	}
	live::close();
	let length = units::duration(workout.active_ms);
	Ok(Some(Saved {
		activity: activities.get(&workout.activity).name.clone(),
		text: if workout.distance_m > 0.0 {
			format!("{} in {length}", shown.distance(workout.distance_m))
		} else {
			length
		},
		workout,
	}))
}

// -------------------------------------------------------------------- steps

/// The steps this phone counted, as they are kept between two services.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
	/// Tells this phone's steps from another's.
	device: String,
	counter: Counter,
	#[serde(skip)]
	written: i64,
}

static KEPT: Mutex<Option<(PathBuf, Kept)>> = Mutex::new(None);

/// Works with the steps in `files`, reading them the first time.
fn kept<T>(files: &Path, work: impl FnOnce(&mut Kept) -> T) -> T {
	let mut known = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
	if known.as_ref().is_none_or(|(path, _)| path != files) {
		let read = std::fs::read(directory(files).join(STEPS))
			.ok()
			.and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
		let mut found = read.unwrap_or_default();
		if found.device.is_empty() {
			found.device = super::new_id();
		}
		*known = Some((files.into(), found));
	}
	work(&mut known.as_mut().expect("just read").1)
}

fn count_steps(files: &Path, at: i64, total: u64) -> Result<Value, String> {
	let plan = Plan::read(files);
	let recording = live::look().is_some();
	kept(files, |kept| {
		if recording {
			kept.counter.hush(at);
		}
		let threshold = plan.device.record_alone.then_some(plan.device.threshold);
		let counted = kept.counter.feed(at, total, threshold);
		if !counted.save.is_empty()
			&& let Some(store) = Store::for_service(files)
		{
			match store.put_steps(&kept.device, &counted.save) {
				Ok(()) => kept.counter.kept(),
				Err(error) => log::warn!("could not keep the steps counted: {error}"),
			}
		}
		if at - kept.written >= WRITE_MS || at < kept.written {
			kept.written = at;
			write(files, kept).unwrap_or_else(|error| {
				log::warn!("could not write the steps counted: {error}");
			});
		}
		let today = kept.counter.today();
		Ok(json!({
			"steps": today.steps,
			"active": today.active_minutes,
			"goal": plan.settings.step_goal,
			"set_off": counted.set_off,
		}))
	})
}

fn write(files: &Path, kept: &Kept) -> std::io::Result<()> {
	let directory = directory(files);
	std::fs::create_dir_all(&directory)?;
	write_atomic(
		&directory.join(STEPS),
		&serde_json::to_vec(kept)?,
		Kind::Private,
	)
}

/// Today's steps as this phone has them so far, which the database gets every
/// few minutes only.
pub fn steps_now(files: &Path, today: chrono::NaiveDate) -> Option<StepDay> {
	kept(files, |kept| Some(kept.counter.today().clone()))
		.filter(|day| day.date == today && day.steps > 0)
}

#[cfg(test)]
mod tests {
	use super::super::live::tests::turn;
	use super::*;
	use crate::fitness::export::{Place, Target, What};
	use crate::fitness::recorder::Fix;

	/// 2030-05-04 08:00 UTC.
	const T0: i64 = 1_904_112_000_000;

	/// A phone's files, with a database if `set_up`.
	fn phone(set_up: bool) -> tempfile::TempDir {
		let files = tempfile::tempdir().unwrap();
		if set_up {
			let path = files.path().join("data/zenosyne/zenosyne.sqlite3");
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			drop(crate::task_db::Database::open(&path).unwrap());
		}
		files
	}

	fn ask(files: &Path, request: Value) -> Value {
		answer(files, &request.to_string()).unwrap()
	}

	/// Walks north for `seconds` from second `from` on.
	fn walk(files: &Path, from: i64, seconds: i64) -> Value {
		let events: Vec<Value> = (from..from + seconds)
			.map(|second| {
				let fix = Event::Fix(Fix {
					lat: 52.0 + second as f64 * 1.4 / 111_320.0,
					lon: 13.0,
					acc: Some(5.0),
					..Fix::default()
				});
				json!([T0 + second * 1000, fix])
			})
			.collect();
		ask(files, json!({"do": "feed", "events": events}))
	}

	#[test]
	fn a_walk_nobody_started_is_recorded_and_kept() {
		let _turn = turn();
		let phone = phone(true);
		let files = phone.path();
		let plan = Plan {
			weight_kg: Some(70.0),
			..Plan::default()
		};
		assert!(plan.publish(files).unwrap());
		assert!(!plan.publish(files).unwrap());
		let store = Store::for_service(files).unwrap();
		let place = Place::Server {
			url: "http://127.0.0.1:1/".into(),
		};
		store
			.put_export_target(&Target::new(What::Workouts, place), None)
			.unwrap();

		assert_eq!(
			ask(files, json!({"do": "alone", "at": T0}))["phase"],
			"running"
		);
		assert_eq!(walk(files, 0, 300)["phase"], "running");
		assert_eq!(ask(files, json!({"do": "save"})), json!({}));
		let stop = json!({"do": "feed", "events": [[T0 + 300_000, {"k": "stop"}]]});
		assert_eq!(ask(files, stop)["phase"], "stopped");
		let saved = ask(files, json!({"do": "save"}));
		assert_eq!(saved["title"], "Walking recorded");
		assert_eq!(saved["alone"], true);
		assert!(
			saved["text"].as_str().unwrap().ends_with(" in 5 min"),
			"{saved}"
		);
		let workout = store
			.workout(saved["saved"].as_str().unwrap())
			.unwrap()
			.unwrap();
		assert_eq!(workout.activity, "walking");
		assert_eq!(store.export_targets().unwrap()[0].1.waiting, [workout.id]);
		// The app looks too, and finds that nothing is left to do.
		assert_eq!(save(&store).unwrap(), None);
		assert_eq!(ask(files, json!({"do": "feed", "events": []})), json!({}));
	}

	#[test]
	fn a_recording_waits_for_a_database_the_app_has_yet_to_make() {
		let _turn = turn();
		let phone = phone(false);
		let files = phone.path();
		ask(files, json!({"do": "alone", "at": T0}));
		walk(files, 0, 300);
		ask(
			files,
			json!({"do": "feed", "events": [[T0 + 300_000, {"k": "stop"}]]}),
		);
		assert!(answer(files, r#"{"do": "save"}"#).is_err());
		assert!(live::look().is_some());
		live::close();
	}

	#[test]
	fn steps_are_counted_kept_and_notice_a_walk() {
		let _turn = turn();
		let phone = phone(true);
		let files = phone.path();
		let mut plan = Plan::default();
		plan.device.record_alone = true;
		plan.publish(files).unwrap();
		let mut set_off = 0;
		for minute in 0..8_i64 {
			let told = ask(
				files,
				json!({"do": "steps", "at": T0 + minute * 60_000, "total": 5000 + minute * 110}),
			);
			set_off += i32::from(told["set_off"] == true);
			assert_eq!(told["steps"], minute * 110);
		}
		assert_eq!(set_off, 1);
		let today = chrono::DateTime::from_timestamp_millis(T0)
			.unwrap()
			.with_timezone(&chrono::Local)
			.date_naive();
		assert_eq!(steps_now(files, today).unwrap().steps, 770);
		assert_eq!(steps_now(files, today.succ_opt().unwrap()), None);
		// The database has them up to a few minutes ago, under one device.
		let store = Store::for_service(files).unwrap();
		assert_eq!(store.steps(today, today).unwrap()[0].steps, 660);
		// Another service goes on from the file.
		*KEPT.lock().unwrap() = None;
		let told = ask(
			files,
			json!({"do": "steps", "at": T0 + 480_000, "total": 5800}),
		);
		assert_eq!(told["steps"], 800);
	}
}

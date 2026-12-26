//! Workouts and steps in the local database.
//!
//! A workout is a row, and its route another, so that lists and statistics
//! never read a route. Every part of a route is one value to the sync between
//! devices: half of one and half of another would be neither. See
//! `settings::schema` for the tables.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::activity::{Activities, Activity};
use super::compendium;
use super::intervals::{Interval, IntervalSet};
use super::steps::StepDay;
use super::workout::{self, Count, Mark, Pause, Track, Workout};
use crate::settings::schema::{
	FITNESS_ACTIVITIES, FITNESS_EXPORTS, FITNESS_INTERVALS, FITNESS_STEPS, FITNESS_TRACKS,
	FITNESS_WORKOUTS,
};
use crate::task_db::{self, Database};

type Result<T> = std::result::Result<T, String>;

/// The database workouts are kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
	path: PathBuf,
}

/// A [`Track`] as its row has it.
#[derive(Serialize, Deserialize)]
struct TrackRow {
	workout: String,
	samples: String,
	beats: String,
	counts: String,
	pauses: String,
	marks: String,
}

#[derive(Serialize, Deserialize)]
struct ActivityRow {
	id: String,
	body: Activity,
}

#[derive(Serialize, Deserialize)]
struct IntervalRow {
	id: String,
	name: String,
	intervals: String,
}

#[derive(Serialize, Deserialize)]
struct StepRow {
	device: String,
	date: NaiveDate,
	steps: u32,
	active_minutes: u32,
	windows: String,
}

/// An automatic export as its row has it (see [`super::export`]).
#[derive(Serialize, Deserialize)]
struct ExportRow {
	id: String,
	target: super::export::Target,
	state: super::export::State,
}

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

fn list(items: &impl Serialize, is_empty: bool) -> Result<String> {
	if is_empty {
		Ok(String::new())
	} else {
		serde_json::to_string(items).map_err(text)
	}
}

fn unlist<T: serde::de::DeserializeOwned>(text_: &str) -> Result<Vec<T>> {
	if text_.is_empty() {
		Ok(Vec::new())
	} else {
		serde_json::from_str(text_).map_err(text)
	}
}

impl TrackRow {
	fn of(id: &str, track: &Track) -> Result<Self> {
		Ok(Self {
			workout: id.into(),
			samples: workout::pack_samples(&track.samples),
			beats: workout::pack_beats(&track.beats),
			counts: list(&track.counts, track.counts.is_empty())?,
			pauses: list(&track.pauses, track.pauses.is_empty())?,
			marks: list(&track.marks, track.marks.is_empty())?,
		})
	}

	fn track(&self) -> Result<Track> {
		Ok(Track {
			samples: workout::unpack_samples(&self.samples)?,
			beats: workout::unpack_beats(&self.beats)?,
			counts: unlist::<Count>(&self.counts)?,
			pauses: unlist::<Pause>(&self.pauses)?,
			marks: unlist::<Mark>(&self.marks)?,
		})
	}
}

impl StepRow {
	fn day(&self) -> StepDay {
		let mut windows: Vec<u32> = unlist(&self.windows).unwrap_or_default();
		windows.resize(super::steps::WINDOWS, 0);
		StepDay {
			date: self.date,
			steps: self.steps,
			active_minutes: self.active_minutes,
			windows,
		}
	}
}

fn put_workout(db: &Connection, workout: &Workout, track: Option<&Track>) -> Result<()> {
	FITNESS_WORKOUTS.put(db, workout)?;
	match track {
		Some(track) if track.is_empty() => FITNESS_TRACKS
			.delete(db, &[json!(workout.id)])
			.map_err(text),
		Some(track) => FITNESS_TRACKS.put(db, TrackRow::of(&workout.id, track)?),
		None => Ok(()),
	}
}

/// Schema 30: the activities of the food diary, which had a table of their
/// own, become workouts. They count as older than any edit, so one another
/// device has since changed or deleted stays as it left it.
pub(crate) fn adopt_food_workouts(tx: &Connection) -> io::Result<()> {
	let old: bool = tx
		.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='food_workouts')",
			[],
			|row| row.get(0),
		)
		.map_err(io::Error::other)?;
	if !old {
		return Ok(());
	}
	let rows: Vec<[String; 7]> = tx
		.prepare("SELECT id, date, time, code, name, minutes, kcal FROM food_workouts")
		.and_then(|mut query| {
			query
				.query_map([], |row| {
					let mut columns: [String; 7] = Default::default();
					for (index, column) in columns.iter_mut().enumerate() {
						*column = row.get(index)?;
					}
					Ok(columns)
				})?
				.collect()
		})
		.map_err(io::Error::other)?;
	crate::database_sync::store::seeding(tx, || {
		for row in rows {
			let Some(workout) = from_food(&row) else {
				log::warn!("leaving out a damaged activity of {:?}", row[1]);
				continue;
			};
			let key = json!([workout.id]).to_string();
			if crate::database_sync::store::known(tx, FITNESS_WORKOUTS.name, &key)? {
				continue;
			}
			FITNESS_WORKOUTS
				.put(tx, &workout)
				.map_err(io::Error::other)?;
		}
		tx.execute_batch("DROP TABLE food_workouts;")
			.map_err(io::Error::other)
	})
}

/// An activity as the food diary had it: its ID, day, time, number in the
/// Compendium, name, minutes and energy.
fn from_food([id, date, time, code, name, minutes, kcal]: &[String; 7]) -> Option<Workout> {
	let date: NaiveDate = date.parse().ok()?;
	let at = date.and_time(time.parse::<NaiveTime>().ok()?);
	// A time the clocks skipped is the same time an hour later.
	let start = Local
		.from_local_datetime(&at)
		.earliest()
		.or_else(|| {
			Local
				.from_local_datetime(&(at + Duration::hours(1)))
				.earliest()
		})?
		.to_utc();
	let number = |text: &str| text.parse::<f64>().ok().filter(|value| value.is_finite());
	let length = Duration::milliseconds((number(minutes)?.max(0.0) * 60_000.0) as i64);
	let listed = compendium::by_code(code);
	let mut workout = Workout::new(
		listed.map_or(super::activity::OTHER, |listed| listed.id()),
		start,
		length,
	);
	workout.id.clone_from(id);
	workout.origin = workout::Origin::Entered;
	workout.date = date;
	workout.energy_kcal = number(kcal)?;
	if listed.is_none() {
		// Typed in: its name is all there is to tell it by.
		workout.comment.clone_from(name);
	}
	Some(workout)
}

fn put_steps(db: &Connection, device: &str, day: &StepDay) -> Result<()> {
	// A service that lost its file counts a day from nothing again, and must
	// not take back what was counted before.
	let before: Option<StepRow> = FITNESS_STEPS
		.parsed(
			db,
			"WHERE device=?1 AND date=?2",
			params![device, day.date.to_string()],
		)?
		.pop();
	if before.is_some_and(|before: StepRow| before.steps > day.steps) {
		return Ok(());
	}
	FITNESS_STEPS.put(
		db,
		StepRow {
			device: device.into(),
			date: day.date,
			steps: day.steps,
			active_minutes: day.active_minutes,
			windows: serde_json::to_string(&day.windows).map_err(text)?,
		},
	)
}

/// Everything there is, for a backup.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Everything {
	pub workouts: Vec<(Workout, Track)>,
	pub activities: Vec<Activity>,
	pub intervals: Vec<IntervalSet>,
	/// The days each device counted steps on.
	pub steps: Vec<(String, StepDay)>,
}

/// How much of a backup was new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Restored {
	pub workouts: usize,
	pub known: usize,
}

impl Store {
	/// This device's database.
	pub fn open() -> Result<Self> {
		task_db::path()
			.map(Self::at)
			.ok_or_else(|| "There is nowhere to keep workouts on this device.".into())
	}

	pub fn at(path: impl Into<PathBuf>) -> Self {
		Self { path: path.into() }
	}

	/// The database as Android's service finds it, which can run while the
	/// app does not. `files` is the app's private files directory. `None` if
	/// the app has yet to set its database up, or to upgrade it: it does so
	/// with more at hand than a service has.
	pub fn for_service(files: &Path) -> Option<Self> {
		// As `config::project_dirs` has it on Android.
		let path = files.join("data/zenosyne/zenosyne.sqlite3");
		task_db::is_current(&path).then(|| Self::at(path))
	}

	pub fn path(&self) -> &Path {
		&self.path
	}

	fn read<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
		let mut database = Database::open(&self.path)?;
		read(database.connection())
	}

	fn write<T>(&self, write: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
		let mut database = Database::open(&self.path)?;
		let tx = database
			.connection()
			.transaction_with_behavior(TransactionBehavior::Immediate)
			.map_err(text)?;
		let result = write(&tx)?;
		tx.commit().map_err(text)?;
		Ok(result)
	}

	// ---- workouts

	/// All workouts, the newest first.
	pub fn workouts(&self) -> Result<Vec<Workout>> {
		self.read(|db| {
			let mut workouts: Vec<Workout> =
				FITNESS_WORKOUTS.parsed(db, "WHERE started_at != ''", [])?;
			workouts.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(b.id.cmp(&a.id)));
			Ok(workouts)
		})
	}

	/// Those that began on the days from `from` to `to`, the oldest first.
	pub fn between(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<Workout>> {
		self.read(|db| between(db, from, to))
	}

	/// What the Life tree grows by from `from` to `to`: the day of each workout,
	/// and each day whose steps reached the goal.
	pub fn good_days(
		&self,
		from: NaiveDate,
		to: NaiveDate,
		step_goal: u32,
	) -> Result<Vec<NaiveDate>> {
		let workouts = self.between(from, to)?;
		let steps = self.steps(from, to)?;
		let walked = steps.iter().filter(|day| day.reaches(step_goal));
		Ok(workouts
			.iter()
			.map(|workout| workout.date)
			.chain(walked.map(|day| day.date))
			.collect())
	}

	pub fn workout(&self, id: &str) -> Result<Option<Workout>> {
		self.read(|db| Ok(FITNESS_WORKOUTS.parsed(db, "WHERE id=?1", [id])?.pop()))
	}

	/// Its route and whatever else was measured. Empty for one typed in.
	pub fn track(&self, id: &str) -> Result<Track> {
		self.read(|db| {
			let row: Option<TrackRow> = FITNESS_TRACKS.parsed(db, "WHERE workout=?1", [id])?.pop();
			row.map_or(Ok(Track::default()), |row| row.track())
		})
	}

	/// Adds a workout, or replaces the one with its ID. `track` replaces its
	/// route, and without one the route stays.
	pub fn put(&self, workout: &Workout, track: Option<&Track>) -> Result<()> {
		self.write(|db| put_workout(db, workout, track))
	}

	/// Adds workouts from files, except those that are there already: a file
	/// may be imported twice. Returns the new ones' IDs.
	pub fn import(&self, workouts: &[(Workout, Track)]) -> Result<Vec<String>> {
		self.write(|db| {
			let mut new = Vec::new();
			for (workout, track) in workouts {
				let there = db
					.query_row(
						"SELECT 1 FROM fitness_workouts WHERE id=?1 OR (started_at=?2 AND ended_at=?3)",
						params![
							workout.id,
							stamp(workout.started_at),
							stamp(workout.ended_at)
						],
						|_| Ok(()),
					)
					.optional()
					.map_err(text)?;
				if there.is_none() {
					put_workout(db, workout, Some(track))?;
					new.push(workout.id.clone());
				}
			}
			Ok(new)
		})
	}

	pub fn delete(&self, id: &str) -> Result<()> {
		self.write(|db| {
			FITNESS_TRACKS.delete(db, &[json!(id)]).map_err(text)?;
			FITNESS_WORKOUTS.delete(db, &[json!(id)]).map_err(text)
		})
	}

	/// The activities done, the one done last first.
	pub fn recent_activities(&self) -> Result<Vec<String>> {
		self.read(|db| {
			let mut query = db
				.prepare(
					"SELECT activity FROM fitness_workouts GROUP BY activity ORDER BY max(started_at) DESC",
				)
				.map_err(text)?;
			query
				.query_map([], |row| row.get(0))
				.and_then(Iterator::collect)
				.map_err(text)
		})
	}

	// ---- activities and intervals

	pub fn activities(&self) -> Result<Activities> {
		self.read(|db| Ok(Activities::with(own_activities(db)?)))
	}

	pub fn put_activity(&self, activity: &Activity) -> Result<()> {
		self.write(|db| put_activity(db, activity))
	}

	/// Forgets one of the person's own. Its workouts stay, and read as Other.
	pub fn delete_activity(&self, id: &str) -> Result<()> {
		self.write(|db| FITNESS_ACTIVITIES.delete(db, &[json!(id)]).map_err(text))
	}

	pub fn interval_sets(&self) -> Result<Vec<IntervalSet>> {
		self.read(interval_sets)
	}

	pub fn put_interval_set(&self, set: &IntervalSet) -> Result<()> {
		self.write(|db| put_interval_set(db, set))
	}

	pub fn delete_interval_set(&self, id: &str) -> Result<()> {
		self.write(|db| FITNESS_INTERVALS.delete(db, &[json!(id)]).map_err(text))
	}

	// ---- steps

	/// Keeps the days `device` counted.
	pub fn put_steps(&self, device: &str, days: &[StepDay]) -> Result<()> {
		if device.is_empty() {
			return Err("The phone did not say which one it is.".into());
		}
		self.write(|db| days.iter().try_for_each(|day| put_steps(db, device, day)))
	}

	/// The days with steps from `from` to `to`, in order. Two phones in one
	/// pocket count the same steps, so a day is that of the one that counted
	/// the most.
	pub fn steps(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<StepDay>> {
		self.read(|db| {
			let rows: Vec<StepRow> = FITNESS_STEPS.parsed(
				db,
				"WHERE date >= ?1 AND date <= ?2 ORDER BY date, device",
				params![from.to_string(), to.to_string()],
			)?;
			let mut days: BTreeMap<NaiveDate, StepRow> = BTreeMap::new();
			for row in rows {
				let known = days.get(&row.date).map_or(0, |known| known.steps);
				if row.steps > known {
					days.insert(row.date, row);
				}
			}
			Ok(days.values().map(StepRow::day).collect())
		})
	}

	pub fn has_steps(&self) -> Result<bool> {
		self.read(|db| {
			db.query_row("SELECT EXISTS(SELECT 1 FROM fitness_steps)", [], |row| {
				row.get(0)
			})
			.map_err(text)
		})
	}

	/// The last weight measured by the end of `date`, in kilograms.
	pub fn weight(&self, date: NaiveDate) -> Result<Option<f64>> {
		let weights = crate::metrics::Store::at(&self.path).weights()?;
		// Someone who began to weigh themself later weighed about as much.
		let before = weights.iter().rev().find(|(day, _)| *day <= date);
		Ok(before.or(weights.first()).map(|(_, kg)| *kg))
	}

	// ---- backups

	pub fn everything(&self) -> Result<Everything> {
		let workouts = self.workouts()?;
		self.read(|db| {
			let mut tracks: BTreeMap<String, Track> = FITNESS_TRACKS
				.parsed::<TrackRow>(db, "", [])?
				.into_iter()
				.map(|row| Ok((row.workout.clone(), row.track()?)))
				.collect::<Result<_>>()?;
			Ok(Everything {
				workouts: workouts
					.into_iter()
					.map(|workout| {
						let track = tracks.remove(&workout.id).unwrap_or_default();
						(workout, track)
					})
					.collect(),
				activities: own_activities(db)?,
				intervals: interval_sets(db)?,
				steps: FITNESS_STEPS
					.parsed::<StepRow>(db, "", [])?
					.into_iter()
					.map(|row| (row.device.clone(), row.day()))
					.collect(),
			})
		})
	}

	/// Adds what is in a backup. With `replace` everything here goes first;
	/// otherwise what is here stays as it is, and only what is missing is
	/// added.
	pub fn restore(&self, backup: &Everything, replace: bool) -> Result<Restored> {
		self.write(|db| {
			let mut restored = Restored::default();
			if replace {
				for table in [
					&FITNESS_WORKOUTS,
					&FITNESS_TRACKS,
					&FITNESS_ACTIVITIES,
					&FITNESS_INTERVALS,
					&FITNESS_STEPS,
				] {
					db.execute(&format!("DELETE FROM {}", table.name), [])
						.map_err(text)?;
				}
			}
			let there = |table: &str, id: &str| {
				db.query_row(&format!("SELECT 1 FROM {table} WHERE id=?1"), [id], |_| {
					Ok(())
				})
				.optional()
				.map(|found| found.is_some())
				.map_err(text)
			};
			for (workout, track) in &backup.workouts {
				if there(FITNESS_WORKOUTS.name, &workout.id)? {
					restored.known += 1;
				} else {
					put_workout(db, workout, Some(track))?;
					restored.workouts += 1;
				}
			}
			for activity in &backup.activities {
				if !there(FITNESS_ACTIVITIES.name, &activity.id)? {
					put_activity(db, activity)?;
				}
			}
			for set in &backup.intervals {
				if !there(FITNESS_INTERVALS.name, &set.id)? {
					put_interval_set(db, set)?;
				}
			}
			for (device, day) in &backup.steps {
				put_steps(db, device, day)?;
			}
			Ok(restored)
		})
	}

	// ---- automatic exports

	pub(super) fn exports(&self) -> Result<Vec<(super::export::Target, super::export::State)>> {
		self.read(|db| {
			Ok(FITNESS_EXPORTS
				.parsed::<ExportRow>(db, "", [])?
				.into_iter()
				.map(|row| (row.target, row.state))
				.collect())
		})
	}

	pub(super) fn put_export(
		&self,
		target: &super::export::Target,
		change: impl FnOnce(&mut super::export::State),
	) -> Result<()> {
		self.write(|db| {
			let row: Option<ExportRow> = FITNESS_EXPORTS
				.parsed(db, "WHERE id=?1", [&target.id])?
				.pop();
			let mut state = row.map(|row| row.state).unwrap_or_default();
			change(&mut state);
			FITNESS_EXPORTS.put(
				db,
				ExportRow {
					id: target.id.clone(),
					target: target.clone(),
					state,
				},
			)
		})
	}

	pub(super) fn delete_export(&self, id: &str) -> Result<()> {
		self.write(|db| FITNESS_EXPORTS.delete(db, &[json!(id)]).map_err(text))
	}
}

/// A moment as its column has it.
fn stamp(at: DateTime<Utc>) -> String {
	match serde_json::to_value(at) {
		Ok(serde_json::Value::String(stamp)) => stamp,
		_ => String::new(),
	}
}

pub(crate) fn between(db: &Connection, from: NaiveDate, to: NaiveDate) -> Result<Vec<Workout>> {
	FITNESS_WORKOUTS.parsed(
		db,
		"WHERE date >= ?1 AND date <= ?2 AND started_at != '' ORDER BY started_at, id",
		params![from.to_string(), to.to_string()],
	)
}

pub(crate) fn own_activities(db: &Connection) -> Result<Vec<Activity>> {
	let mut own: Vec<Activity> = FITNESS_ACTIVITIES
		.parsed::<ActivityRow>(db, "", [])?
		.into_iter()
		.map(|row| Activity {
			id: row.id,
			..row.body
		})
		.collect();
	own.sort_by_cached_key(|activity| activity.name.to_lowercase());
	Ok(own)
}

fn put_activity(db: &Connection, activity: &Activity) -> Result<()> {
	FITNESS_ACTIVITIES.put(
		db,
		ActivityRow {
			id: activity.id.clone(),
			body: activity.clone(),
		},
	)
}

fn interval_sets(db: &Connection) -> Result<Vec<IntervalSet>> {
	let mut sets: Vec<IntervalSet> = FITNESS_INTERVALS
		.parsed::<IntervalRow>(db, "", [])?
		.into_iter()
		.map(|row| IntervalSet {
			intervals: unlist::<Interval>(&row.intervals)
				.inspect_err(|error| log::warn!("ignoring damaged intervals: {error}"))
				.unwrap_or_default(),
			id: row.id,
			name: row.name,
		})
		.collect();
	sets.sort_by_cached_key(|set| set.name.to_lowercase());
	Ok(sets)
}

fn put_interval_set(db: &Connection, set: &IntervalSet) -> Result<()> {
	FITNESS_INTERVALS.put(
		db,
		IntervalRow {
			id: set.id.clone(),
			name: set.name.clone(),
			intervals: serde_json::to_string(&set.intervals).map_err(text)?,
		},
	)
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;
	use crate::fitness::intervals::tests::fast_and_slow;
	use crate::fitness::steps::WINDOWS;
	use crate::fitness::workout::Beat;
	use crate::fitness::workout::tests::run;

	pub(crate) fn store() -> (tempfile::TempDir, Store) {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("test.sqlite3"));
		(directory, store)
	}

	fn day(number: u32, steps: u32) -> StepDay {
		StepDay {
			date: NaiveDate::from_ymd_opt(2030, 5, number).unwrap(),
			steps,
			active_minutes: steps / 200,
			windows: vec![steps; WINDOWS],
		}
	}

	#[test]
	fn a_workout_and_its_route_are_kept_and_deleted_together() {
		let (_directory, store) = store();
		let (mut workout, mut track) = run(600, 3.0);
		track.beats = vec![Beat { t: 5, bpm: 120 }];
		track.marks = vec![Mark {
			t: 9,
			name: "Fast".into(),
		}];
		track.pauses = vec![Pause {
			from: 1,
			to: 2,
			by_hand: true,
		}];
		store.put(&workout, Some(&track)).unwrap();
		assert_eq!(store.workouts().unwrap(), [workout.clone()]);
		let read = store.track(&workout.id).unwrap();
		assert_eq!(
			(read.beats, read.marks, read.pauses),
			(track.beats, track.marks, track.pauses)
		);
		assert_eq!(read.samples.len(), track.samples.len());

		workout.comment = "Windy".into();
		store.put(&workout, None).unwrap();
		assert_eq!(
			store.workout(&workout.id).unwrap().unwrap().comment,
			"Windy"
		);
		assert_eq!(store.track(&workout.id).unwrap().samples.len(), 601);

		store.delete(&workout.id).unwrap();
		assert!(store.workouts().unwrap().is_empty());
		assert!(store.track(&workout.id).unwrap().is_empty());
	}

	#[test]
	fn the_same_file_is_imported_once() {
		let (_directory, store) = store();
		let (workout, track) = run(60, 3.0);
		let again = Workout {
			id: "another".into(),
			..workout.clone()
		};
		let id = workout.id.clone();
		assert_eq!(store.import(&[(workout, track.clone())]).unwrap(), [id]);
		assert!(store.import(&[(again, track)]).unwrap().is_empty());
		assert_eq!(store.workouts().unwrap().len(), 1);
	}

	#[test]
	fn activities_are_the_built_in_ones_and_the_persons_own() {
		let (_directory, store) = store();
		let kayak = Activity {
			name: "Kayak".into(),
			..Activity::blank()
		};
		store.put_activity(&kayak).unwrap();
		assert_eq!(
			store.activities().unwrap().own(),
			std::slice::from_ref(&kayak)
		);
		let (mut workout, _) = run(60, 3.0);
		workout.activity = kayak.id.clone();
		store.put(&workout, None).unwrap();
		assert_eq!(
			store.recent_activities().unwrap(),
			std::slice::from_ref(&kayak.id)
		);
		store.delete_activity(&kayak.id).unwrap();
		assert_eq!(store.activities().unwrap().get(&kayak.id).id, "other");
	}

	#[test]
	fn a_workout_and_a_step_goal_are_each_good_for_their_day() {
		let (_directory, store) = store();
		let (workout, _) = run(60, 3.0);
		store.put(&workout, None).unwrap();
		let day = workout.date;
		let steps = |date, steps| StepDay {
			steps,
			..StepDay::new(date)
		};
		let next = day.succ_opt().unwrap();
		let days = [steps(day, 9_999), steps(next, 10_000)];
		store.put_steps("a phone", &days).unwrap();
		let good = |goal| store.good_days(day, next, goal).unwrap();
		assert_eq!(good(10_000), [day, next]);
		assert_eq!(good(9_000), [day, day, next]);
		// Without a goal there is none to reach.
		assert_eq!(good(0), [day]);
	}

	#[test]
	fn interval_sets_are_kept_in_their_order() {
		let (_directory, store) = store();
		let set = fast_and_slow();
		store.put_interval_set(&set).unwrap();
		assert_eq!(store.interval_sets().unwrap(), std::slice::from_ref(&set));
		store.delete_interval_set(&set.id).unwrap();
		assert!(store.interval_sets().unwrap().is_empty());
	}

	#[test]
	fn steps_are_those_of_the_phone_that_counted_most() {
		let (_directory, store) = store();
		assert!(!store.has_steps().unwrap());
		store
			.put_steps("pixel", &[day(1, 4000), day(2, 900)])
			.unwrap();
		store
			.put_steps("tablet", &[day(1, 300), day(2, 1200)])
			.unwrap();
		let steps = store.steps(day(1, 0).date, day(3, 0).date).unwrap();
		assert_eq!(steps, [day(1, 4000), day(2, 1200)]);
		// A counter that began again takes nothing back.
		store.put_steps("pixel", &[day(1, 10)]).unwrap();
		assert_eq!(
			store.steps(day(1, 0).date, day(1, 0).date).unwrap(),
			[day(1, 4000)]
		);
		assert!(store.put_steps("", &[day(1, 1)]).is_err());
	}

	#[test]
	fn the_weight_is_the_one_of_that_time() {
		let (_directory, store) = store();
		let date = |number| day(number, 0).date;
		assert_eq!(store.weight(date(1)).unwrap(), None);
		let metrics = crate::metrics::Store::at(store.path());
		metrics.put_weight(date(5), 80.0).unwrap();
		metrics.put_weight(date(9), 78.0).unwrap();
		assert_eq!(store.weight(date(1)).unwrap(), Some(80.0));
		assert_eq!(store.weight(date(8)).unwrap(), Some(80.0));
		assert_eq!(store.weight(date(20)).unwrap(), Some(78.0));
	}

	#[test]
	fn a_service_leaves_a_database_it_does_not_know_alone() {
		let directory = tempfile::tempdir().unwrap();
		assert_eq!(Store::for_service(directory.path()), None);
		let path = directory.path().join("data/zenosyne/zenosyne.sqlite3");
		std::fs::create_dir_all(path.parent().unwrap()).unwrap();
		drop(Database::open(&path).unwrap());
		assert_eq!(Store::for_service(directory.path()), Some(Store::at(&path)));
		Connection::open(&path)
			.unwrap()
			.execute_batch("PRAGMA user_version=26")
			.unwrap();
		assert_eq!(Store::for_service(directory.path()), None);
	}

	#[test]
	fn activities_of_the_food_diary_become_workouts_once() {
		let (_directory, store) = store();
		let mut run = Workout::new(
			"running",
			"2030-05-04T08:00:00Z".parse().unwrap(),
			Duration::minutes(5),
		);
		run.id = "known".into();
		store.put(&run, None).unwrap();
		store
			.write(|db| {
				db.execute_batch(
					"CREATE TABLE food_workouts (id TEXT PRIMARY KEY, date TEXT, time TEXT, code TEXT, name TEXT, minutes TEXT, kcal TEXT);
					 INSERT INTO food_workouts VALUES
						('tennis','2030-05-01','18:30:00','15675','Tennis','60.0','584.5'),
						('run','2030-05-02','07:00:00','12150','Running','30','310'),
						('own','2030-05-02','09:00:00','99999','Climbing stairs','0','120'),
						('known','2030-05-03','09:00:00','15675','Tennis','60','584'),
						('broken','soon','09:00:00','15675','Tennis','60','584');
					 PRAGMA user_version=29;",
				)
				.map_err(text)
			})
			.unwrap();
		let there = |id: &str| store.workout(id).unwrap().unwrap();
		let tennis = there("tennis");
		assert_eq!(tennis.activity, "15675");
		assert_eq!(tennis.date, "2030-05-01".parse().unwrap());
		let start = tennis.started_at.with_timezone(&Local);
		assert_eq!(start.format("%H:%M").to_string(), "18:30");
		assert_eq!((tennis.active_ms, tennis.energy_kcal), (3_600_000, 584.5));
		assert_eq!(tennis.origin, workout::Origin::Entered);
		// Counted with the other runs, and with the energy it had.
		assert_eq!(
			(there("run").activity, there("run").energy_kcal),
			("running".into(), 310.0)
		);
		let own = there("own");
		assert_eq!(
			(own.activity.as_str(), own.comment.as_str()),
			("other", "Climbing stairs")
		);
		assert_eq!(there("known"), run, "what is known is kept");
		assert_eq!(store.workouts().unwrap().len(), 4);
		let left: bool = store
			.read(|db| {
				db.query_row(
					"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='food_workouts')",
					[],
					|row| row.get(0),
				)
				.map_err(text)
			})
			.unwrap();
		assert!(!left);
	}
}

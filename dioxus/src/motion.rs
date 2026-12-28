//! Movement and sound on the phone. `motion.js` does the moving; this tells it
//! what happened, with numbers from `zenosyne_core::motion`, so both apps move
//! alike. Ordinary controls, the pictures in the navigation and the page slide
//! need nothing from a view. A moment worth a leaf or a sound calls [`cue`].

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use zenosyne_core::calendar::Event;
use zenosyne_core::config::AppearanceSettings;
use zenosyne_core::habits::Library;
use zenosyne_core::motion::growth::Growth;
use zenosyne_core::motion::{self, Cue, Leaf, Path};
use zenosyne_core::sounds;

static SOUNDS: AtomicBool = AtomicBool::new(true);

/// The sounds the page already has.
static SENT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

/// When something was last ticked, and when its leaf reaches the tree.
static TICKED: Mutex<Option<Instant>> = Mutex::new(None);

/// How long after a tick the day can still turn out to be finished by it.
const SETTLING: Duration = Duration::from_secs(5);

/// When each step of a squash is, as the shares of it that [`motion::squash`]
/// turns at.
const SQUASH_STEPS: [f32; 5] = [0.0, 0.22, 0.5, 0.75, 1.0];

/// `motion.js` with the timings filled in.
fn script() -> String {
	let (x, y) = motion::LEAF_FROM;
	let outline = motion::LEAF_CURVES
		.iter()
		.fold(format!("M{x} {y}"), |path, [a, b, to]| {
			format!("{path}C{} {} {} {} {} {}", a.0, a.1, b.0, b.1, to.0, to.1)
		});
	let times = serde_json::json!({
		"pressScale": motion::PRESS_SCALE,
		"pressInset": motion::PRESS_INSET,
		"press": motion::PRESS.as_millis() as u64,
		"spring": motion::css(motion::SPRING),
		"easeOut": motion::css(motion::EASE_OUT),
		"icon": motion::ICON.as_millis() as u64,
		"page": motion::PAGE.as_millis() as u64,
		"pageSlide": motion::PAGE_SLIDE,
		"pageFade": motion::PAGE_FADE,
		"land": motion::LAND.as_millis() as u64,
		"squash": SQUASH_STEPS,
		"leaf": outline + "Z",
	});
	include_str!("motion.js").replace("__TIMES__", &times.to_string())
}

/// Starts the script and keeps it to the Animations and Interface sounds
/// settings.
pub(crate) fn use_motion(appearance: Memo<(bool, bool)>) {
	use_effect(|| {
		*SENT.lock().unwrap() = None;
		let _ = document::eval(&script());
	});
	use_effect(move || {
		let (animations, sounds) = appearance();
		SOUNDS.store(sounds, Ordering::Relaxed);
		let _ = document::eval(&format!("window.__motion?.set({animations});"));
	});
}

pub(crate) fn preferences(appearance: &AppearanceSettings) -> (bool, bool) {
	(appearance.animations, appearance.interface_sounds)
}

fn leaf(leaf: Leaf) -> serde_json::Value {
	let color = match leaf.path {
		Path::Brown => crate::css_color(motion::BROWN_LEAF),
		_ => format!("var(--life-leaf-{})", leaf.index % 3),
	};
	// A hundredth is plenty, of a pixel or of a turn.
	let steps: Vec<Vec<f32>> = motion::steps(leaf)
		.into_iter()
		.map(|step| {
			step.into_iter()
				.map(|value| (value * 100.0).round() / 100.0)
				.collect()
		})
		.collect();
	serde_json::json!({
		"steps": steps,
		"delay": leaf.delay.as_millis() as u64,
		"length": leaf.length.as_millis() as u64,
		"size": leaf.size,
		"color": color,
	})
}

/// What `motion.js` is told about a moment.
fn moment(cue: Cue) -> serde_json::Value {
	let (k, length) = cue.squash();
	let (x, y): (Vec<f32>, Vec<f32>) = SQUASH_STEPS
		.into_iter()
		.map(|step| motion::squash(k, step))
		.unzip();
	let leaves: Vec<Leaf> = cue.leaves().each().collect();
	let landings: Vec<u64> = leaves
		.iter()
		.filter(|leaf| leaf.path == Path::ToTree)
		.map(|leaf| (leaf.delay + leaf.length).as_millis() as u64)
		.collect();
	serde_json::json!({
		"squash": [x, y],
		"length": length.as_millis() as u64,
		"leaves": leaves.into_iter().map(leaf).collect::<Vec<_>>(),
		"landings": landings,
	})
}

/// Answers something the user did: the row it was done on squashes, leaves fly
/// if it is part of living well, and it makes its sound.
pub(crate) fn cue(cue: Cue) {
	answer(cue, None);
}

/// The same, where what squashes is not under the finger: it is whatever
/// `selector` finds.
pub(crate) fn cue_on(cue: Cue, selector: &str) {
	answer(cue, Some(selector));
}

fn answer(cue: Cue, on: Option<&str>) {
	if matches!(cue, Cue::Tick | Cue::Habit) {
		*TICKED.lock().unwrap() = Some(Instant::now());
	}
	if cue != Cue::Open && cue != Cue::Step {
		let mut moment = moment(cue);
		moment["on"] = on.into();
		let _ = document::eval(&format!("window.__motion?.play({moment});"));
	}
	sound(cue);
}

/// Something was marked done, or not done after all.
pub(crate) fn ticked(done: bool, habit: bool) {
	cue(match (done, habit) {
		(false, _) => Cue::Undo,
		(true, true) => Cue::Habit,
		(true, false) => Cue::Tick,
	});
}

fn sound(cue: Cue) {
	if !SOUNDS.load(Ordering::Relaxed) || crate::sleep_alarms::is_ringing() {
		return;
	}
	let name = cue.name();
	// What was pressed is often gone at once, and its sound should not be.
	spawn_forever(async move {
		let known = SENT
			.lock()
			.unwrap()
			.as_ref()
			.is_some_and(|sent| sent.contains(name));
		let wav = crate::editor::worker(move || {
			if !may_sound() {
				return Ok(None);
			}
			if known {
				return Ok(Some(String::new()));
			}
			use base64::Engine;
			Ok(sounds::interface::render(cue)
				.map(|pcm| base64::engine::general_purpose::STANDARD.encode(sounds::wav(&pcm))))
		})
		.await;
		let Ok(Some(wav)) = wav else {
			return;
		};
		if !known {
			SENT.lock()
				.unwrap()
				.get_or_insert_with(HashSet::new)
				.insert(name);
		}
		let _ = document::eval(&format!("window.__motion?.sound('{name}', '{wav}');"));
	});
}

/// Whether the phone is set to make noises. Silent and vibrate keep these
/// quiet too, which sounds played by a page would not do on their own.
#[cfg(target_os = "android")]
fn may_sound() -> bool {
	use ::jni::{self, JValue, jni_sig, jni_str, objects::JObject};
	/// `AudioManager.RINGER_MODE_NORMAL`.
	const NORMAL: i32 = 2;

	let context = ndk_context::android_context();
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	vm.attach_current_thread(|env| -> jni::errors::Result<bool> {
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let service = env.new_string("audio")?;
		let audio = env
			.call_method(
				&activity,
				jni_str!("getSystemService"),
				jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
				&[JValue::Object(&service)],
			)?
			.l()?;
		let mode = env
			.call_method(&audio, jni_str!("getRingerMode"), jni_sig!("()I"), &[])?
			.i()?;
		Ok(mode == NORMAL)
	})
	.unwrap_or(false)
}

/// Tests must not make a noise.
#[cfg(not(target_os = "android"))]
fn may_sound() -> bool {
	zenosyne_core::test_storage::runtime_dir().is_none()
}

/// Slides the page in when `place` changes, from the side it is on. The places
/// go from left to right as the navigation has them.
pub(crate) fn use_page_slide(place: Memo<(usize, usize)>) {
	let mut shown = use_signal(|| None::<(usize, usize)>);
	use_effect(move || {
		let place = place();
		let before = shown.replace(Some(place));
		if let Some(before) = before.filter(|before| *before != place) {
			let side = if place < before { -1 } else { 1 };
			let _ = document::eval(&format!("window.__motion?.slide({side});"));
			cue(Cue::Open);
		}
	});
}

/// How much of `day` is done: its tasks and habits, and the habits kept that
/// are not on its calendar.
fn growth(events: &[Event], library: &Library, day: NaiveDate) -> Growth {
	let kept = library
		.habits
		.iter()
		.filter(|habit| {
			habit.compute(day).status(day).completed()
				&& !events
					.iter()
					.any(|event| library.habit_of(event, []) == Some(habit.id.as_str()))
		})
		.count();
	Growth::of(events).with_kept(kept)
}

/// Reads how grown the tree is from the database. Without a `water_goal`,
/// drinks do not count.
pub(crate) fn read_growth(
	day: NaiveDate,
	day_end_hour: u32,
	step_goal: u32,
	water_goal: Option<f64>,
) -> Result<Growth, String> {
	let path = zenosyne_core::task_db::path().ok_or("Cannot locate the local database")?;
	let read = zenosyne_core::calendar::repository::read(&path, &[day], day_end_hour)?;
	let events: Vec<Event> = read
		.snapshot
		.events
		.into_iter()
		.filter(|event| zenosyne_core::calendar::happens_on(event, day, day_end_hour))
		.collect();
	let library = crate::habits::read(Some(path.clone())).library;
	let good = zenosyne_core::fitness::Store::at(&path).good_days(day, day, step_goal)?;
	let watered = match water_goal {
		Some(goal) => zenosyne_core::food::Store::at(&path).watered_days(day, day, goal)?,
		None => Vec::new(),
	};
	Ok(growth(&events, &library, day).with_kept(good.len() + watered.len()))
}

/// How many of the Life tree's clusters are open.
#[derive(Clone, Copy)]
pub(crate) struct Tree(pub Signal<usize>);

/// Sets `open` from how much of the day is done, following as each leaf lands.
/// Finishing the day with a tick is celebrated on the way.
pub(crate) fn use_tree(
	read: Resource<Result<(NaiveDate, Growth), String>>,
	mut open: Signal<usize>,
) {
	let mut last = use_signal(|| None::<(NaiveDate, Growth)>);
	use_effect(move || {
		// A failed read leaves the tree as it was.
		let Some(Ok((day, growth))) = *read.read() else {
			return;
		};
		let before = last.replace(Some((day, growth)));
		let ticked = *TICKED.lock().unwrap();
		let same_day = before.filter(|(shown, _)| *shown == day);
		if let Some((_, before)) = same_day
			&& !before.finished()
			&& growth.finished()
			&& ticked.is_some_and(|at| at.elapsed() < SETTLING)
		{
			cue(Cue::AllDone);
		}
		let landing = ticked
			.map(|at| motion::FLIGHT.saturating_sub(at.elapsed()))
			.filter(|left| same_day.is_some() && !left.is_zero());
		spawn(async move {
			if let Some(left) = landing {
				tokio::time::sleep(left).await;
			}
			open.set(growth.leaves());
		});
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_script_has_its_timings_filled_in() {
		let script = script();
		assert!(!script.contains("__TIMES__"));
		assert!(script.contains("cubic-bezier(0.3, 1.9, 0.5, 1)"));
		assert!(script.contains("M-0.5 -0.5C"));
	}

	#[test]
	fn the_page_slide_leaves_the_bars_and_quick_menus_still() {
		let script = script();
		let slide = script.split("function slide(").nth(1).unwrap();
		let slide = slide.split("// ---").next().unwrap();
		for still in [
			".nav-card",
			".panel-footer",
			".quick-menu",
			".alarm-ringing-banner",
		] {
			assert!(slide.contains(still), "{still}");
		}
	}

	#[test]
	fn a_tick_sends_one_leaf_to_the_tree_and_a_timer_none() {
		let tick = moment(Cue::Tick);
		assert_eq!(tick["leaves"].as_array().unwrap().len(), 1);
		assert_eq!(tick["landings"], serde_json::json!([700]));
		let timer = moment(Cue::TimerStart);
		assert!(timer["leaves"].as_array().unwrap().is_empty());
		assert!(timer["landings"].as_array().unwrap().is_empty());
		// It still gives.
		assert!(timer["squash"][0][1].as_f64().unwrap() > 1.0);
	}

	#[test]
	fn the_squash_turns_where_the_script_says_it_does() {
		// Between the steps the shared curve must only ease from one to the next.
		for pair in SQUASH_STEPS.windows(2) {
			let ends = [pair[0], pair[1]].map(|t| motion::squash(0.2, t).0);
			let middle = motion::squash(0.2, (pair[0] + pair[1]) / 2.0).0;
			assert!((middle - (ends[0] + ends[1]) / 2.0).abs() < 1e-4);
		}
	}

	#[test]
	fn a_moment_is_small_enough_to_send_as_it_happens() {
		for cue in Cue::ALL {
			let size = moment(cue).to_string().len();
			assert!(size < 40_000, "{} is {size} bytes", cue.name());
		}
	}
}

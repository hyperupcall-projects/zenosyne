//! The Fitness Tracker's screens, drawn from made-up workouts in a directory
//! of their own. Nothing here opens the app's database, asks a map server or
//! uses a phone.

use std::time::{Duration as Wait, Instant};

use chrono::{DateTime, Duration, Local, TimeZone, Utc};
use zenosyne_core::fitness::activity::{CYCLING, Counts, Picture, RUNNING, WALKING};
use zenosyne_core::fitness::profile::MapStyle;
use zenosyne_core::fitness::steps::WINDOWS;
use zenosyne_core::fitness::workout::{Beat, Count, Mark, Pause, Sample};
use zenosyne_core::fitness::{Fact, Interval, Origin};

use super::*;
use crate::day_picker::tests::{listeners, send};

fn now() -> DateTime<Utc> {
	zenosyne_core::clock::utc_now()
}

/// A ride or run around a hill: faster downhill, with a pause, a heart rate,
/// steps and two intervals.
fn route(meters: f64, seconds: i64, seed: f64) -> Track {
	let mut track = Track::default();
	let turn = std::f64::consts::TAU;
	let radius = meters / turn / 111_320.0;
	let mut along: f64 = 0.0;
	let pause = Pause {
		from: seconds * 400,
		to: seconds * 400 + 90_000,
		by_hand: true,
	};
	let mut t = 0;
	while t <= seconds * 1000 {
		if t < pause.from || t > pause.to {
			let share = along;
			let angle = turn * share + seed;
			let wobble = 1.0 + 0.18 * (3.0 * angle).sin();
			let speed = meters / seconds as f64 * (1.0 + 0.25 * (2.0 * angle).cos());
			track.samples.push(Sample {
				t,
				lat: 48.137 + radius * wobble * angle.sin(),
				lon: 11.575 + radius * wobble * angle.cos() / 48.137_f64.to_radians().cos(),
				height: Some(520.0 + 34.0 * (turn * share).sin()),
				speed,
			});
			track.beats.push(Beat {
				t,
				bpm: (128.0 + 26.0 * share + 8.0 * (5.0 * angle).sin()) as u16,
			});
			track.counts.push(Count {
				t,
				count: 13,
				per_minute: 156.0 + 6.0 * (4.0 * angle).cos(),
			});
			along += speed * 5.0 / meters;
		}
		t += 5000;
	}
	track.pauses.push(pause);
	track.marks = vec![
		Mark {
			t: 60_000,
			name: "Run".into(),
		},
		Mark {
			t: seconds * 600,
			name: "Walk".into(),
		},
	];
	track
}

/// Fourteen weeks of workouts and steps, the newest of them this morning.
fn fill(store: &Store) {
	let skiing = Activity {
		id: "own".into(),
		name: "Ski touring".into(),
		picture: Picture::Skiing,
		color: "#0288d1".into(),
		met: 9.0,
		counts: Counts::Nothing,
		min_distance: 7.0,
	};
	store.put_activity(&skiing).unwrap();
	store
		.put_interval_set(&IntervalSet {
			id: "intervals".into(),
			name: "Two on, one off".into(),
			intervals: vec![
				Interval {
					name: "Run".into(),
					seconds: 120,
				},
				Interval {
					name: "Walk".into(),
					seconds: 60,
				},
			],
		})
		.unwrap();
	let activities = store.activities().unwrap();
	let today = zenosyne_core::clock::now().date_naive();
	let local_start = |hour, minute| {
		Local
			.from_local_datetime(&today.and_hms_opt(hour, minute, 0).unwrap())
			.earliest()
			.unwrap()
			.to_utc()
	};
	for index in 0..36i64 {
		let (activity, meters, seconds) = match index % 5 {
			0 => (RUNNING, 5200.0 + 90.0 * index as f64, 1830),
			1 => (CYCLING, 21_400.0, 3900),
			2 => (WALKING, 3400.0, 2520),
			3 => (RUNNING, 8100.0, 2790),
			_ => ("own", 6300.0, 5400),
		};
		let start = if index == 0 {
			local_start(17, 12)
		} else {
			now() - Duration::hours(2) - Duration::hours(65 * index)
		};
		let mut workout = Workout::new(activity, start, Duration::seconds(seconds));
		workout.id = format!("workout-{index}");
		workout.origin = Origin::Recorded;
		if index == 0 {
			workout.comment = "Along the river\nWindy on the way back".into();
		}
		let track = route(meters, seconds, index as f64);
		workout.measure(&track, activities.get(activity), 72.0);
		store.put(&workout, Some(&track)).unwrap();
	}
	for (id, activity, start, distance, kcal) in [
		("today-ride", CYCLING, local_start(12, 18), 6800.0, 284.0),
		("today-walk", WALKING, local_start(7, 12), 1600.0, 126.0),
	] {
		let mut workout = Workout::new(activity, start, Duration::minutes(36));
		workout.id = id.into();
		workout.distance_m = distance;
		workout.energy_kcal = kcal;
		store.put(&workout, None).unwrap();
	}
	let days: Vec<StepDay> = (0..40)
		.map(|back| {
			let mut windows = vec![0; WINDOWS];
			for (quarter, steps) in windows.iter_mut().enumerate().take(80).skip(28) {
				*steps = ((quarter * 37 + back * 53) % 340) as u32;
			}
			StepDay {
				date: today - Duration::days(back as i64),
				steps: windows.iter().sum(),
				active_minutes: 18 + (back % 5) as u32 * 6,
				windows,
			}
		})
		.collect();
	store.put_steps("a phone", &days).unwrap();
}

/// A copy of [`fill`]'s database, which is only written once.
fn filled(path: &std::path::Path) {
	static WORKOUTS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
	let workouts = WORKOUTS.get_or_init(|| {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("fitness.sqlite3"));
		fill(&store);
		// In one file, without what is still in the log beside it.
		let copy = directory.path().join("copy.sqlite3");
		rusqlite::Connection::open(store.path())
			.unwrap()
			.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
			.unwrap();
		std::fs::read(copy).unwrap()
	});
	std::fs::write(path, workouts).unwrap();
}

#[component]
fn Harness(
	store: CopyValue<Store>,
	change: Callback<(), Config>,
	prepare: Callback<Tracker>,
) -> Element {
	let config = use_signal(|| change.call(()));
	let tracker = use_tracker(config, store.peek().clone());
	use_loading(tracker);
	use_hook(|| prepare.call(tracker));
	rsx! { Shell {} }
}

/// Draws a screen once everything it reads has been read.
fn render(
	name: &str,
	has_workouts: bool,
	change: fn(&mut Config),
	prepare: fn(Tracker),
	ready: &str,
) -> String {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	if has_workouts {
		filled(&path);
	}
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	#[derive(Clone)]
	struct Setup(Store, fn(&mut Config), fn(Tracker));
	#[component]
	fn Root() -> Element {
		let Setup(store, change, prepare) = use_context::<Setup>();
		let store = use_hook(|| CopyValue::new(store));
		let change = use_callback(move |()| {
			let mut config = Config::default();
			config.fitness.welcomed = true;
			change(&mut config);
			config
		});
		let prepare = use_callback(prepare);
		rsx! { Harness { store, change, prepare } }
	}
	let html = runtime.block_on(async {
		let mut dom =
			VirtualDom::new(Root).with_root_context(Setup(Store::at(&path), change, prepare));
		dom.rebuild_in_place();
		let until = Instant::now() + Wait::from_secs(20);
		loop {
			let html = dioxus_ssr::render(&dom);
			let done = html.contains(ready) && !html.contains("Loading…");
			if done || Instant::now() > until {
				break html;
			}
			let _ = tokio::time::timeout(Wait::from_millis(200), dom.wait_for_work()).await;
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
		}
	});
	preview(name, &html);
	assert!(html.contains(ready), "{name} never showed {ready}: {html}");
	assert!(!html.contains(r#"role="alert""#), "{name}: {html}");
	assert!(
		!html.contains("NaN") && !html.contains(">inf"),
		"{name}: {html}"
	);
	html
}

/// `ZENOSYNE_FITNESS_PREVIEW=<dir>` saves each screen as a page to look at.
fn preview(name: &str, html: &str) {
	let Ok(directory) = std::env::var("ZENOSYNE_FITNESS_PREVIEW") else {
		return;
	};
	for theme in ["light", "dark"] {
		std::fs::write(
			std::path::Path::new(&directory).join(format!("{name}-{theme}.html")),
			format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\">{html}</div></body></html>",
				crate::style::preview_css()
			),
		)
		.unwrap();
	}
}

fn unchanged(_: &mut Config) {}

fn show(tracker: Tracker, tab: Tab) {
	let mut shown = tracker.tab;
	shown.set(tab);
}

fn steps_statistics(mut tracker: Tracker) {
	tracker.subject.set(Some(Subject::Steps));
	tracker.go(Tab::Statistics);
}

fn assert_all(html: &str, labels: &[&str]) {
	for label in labels {
		assert!(html.contains(label), "{label}: {html}");
	}
}

#[test]
fn the_first_time_asks_for_a_weight() {
	let html = render(
		"welcome",
		false,
		|config| config.fitness.welcomed = false,
		|_| {},
		"Before you start",
	);
	assert_all(&html, &["Enter my weight", "Not now"]);
}

#[test]
fn home_lists_the_week_the_steps_and_the_workouts() {
	let html = render("home", true, unchanged, |_| {}, ">Log<");
	assert_all(
		&html,
		&[
			"Steps by hour",
			"Distance by hour",
			"Calories by hour",
			"See breakdown",
			"--goal-fill:",
			"07:00 to 08:00",
			">06:00<",
			"Activities by start time",
			">Log<",
			">12:18<",
			">07:12<",
			">6.80 km<",
			">1.60 km<",
			"Cycling",
			"Today",
		],
	);
	assert_eq!(
		html.matches("class=\"btn fit-day-total\"").count(),
		3,
		"{html}"
	);
	for removed in [
		"Last 7 days",
		"Day chart",
		"aria-haspopup=\"dialog\" aria-label",
		">Month<",
		"Before you start",
		"Active minutes",
		"Along the river",
		"fit-list",
	] {
		assert!(!html.contains(removed), "{removed}: {html}");
	}
}

/// Press a button named by the view, without assuming a particular node id.
fn press_named(
	dom: &mut VirtualDom,
	edits: &[dioxus::core::Mutation],
	matches: impl Fn(&str) -> bool,
) -> Vec<dioxus::core::Mutation> {
	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{PlatformEventData, SerializedMouseData};
	let id = edits
		.iter()
		.find_map(|edit| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(label),
				id,
				..
			} if matches(label) => Some(*id),
			_ => None,
		})
		.expect("the expected control was rendered");
	send(
		dom,
		"click",
		id,
		PlatformEventData::new(Box::<SerializedMouseData>::default()),
	)
}

#[test]
fn totals_and_route_metrics_change_their_charts_and_a_breakdown_opens() {
	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let mut tracker = use_tracker(use_signal(Config::default), store.clone());
		use_hook(move || {
			let today = tracker.today();
			tracker
				.data
				.set(Some(Data::load(&store, today, today).unwrap()));
		});
		rsx! {
			if let Some(id) = tracker.screens.read().last().and_then(|screen| match screen {
				Screen::Workout(id) => Some(id.clone()), _ => None,
			}) {
				workout::Details { id }
			} else {
				today::Day {}
			}
		}
	}
	let scratch = tempfile::tempdir().unwrap();
	let path = scratch.path().join("cardio.sqlite3");
	filled(&path);
	let back = crate::back::Steps::default();
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		let mut dom = VirtualDom::new(Root)
			.with_root_context(Store::at(&path))
			.with_root_context(back.clone());
		let edits = dom.rebuild_to_vec().edits;
		// The only listener on an element without a name of its own.
		let open = |dom: &mut VirtualDom| {
			let named: Vec<_> = edits
				.iter()
				.filter_map(|edit| match edit {
					dioxus::core::Mutation::SetAttribute { id, .. } => Some(*id),
					_ => None,
				})
				.collect();
			let button = listeners(&edits, "click")
				.into_iter()
				.find(|id| !named.contains(id))
				.expect("See breakdown");
			let click = dioxus::html::PlatformEventData::new(Box::<
				dioxus::html::SerializedMouseData,
			>::default());
			send(dom, "click", button, click);
			dioxus_ssr::render(dom)
		};
		assert!(dioxus_ssr::render(&dom).contains("Steps by hour\" aria-pressed=\"true\""));
		let html = open(&mut dom);
		preview("breakdown-steps", &html);
		assert_all(
			&html,
			&[
				"modal-backdrop",
				"Goal: 10,000 steps",
				"to go",
				"Other steps",
				"food-ring",
			],
		);
		back.press();
		dom.render_immediate_to_vec();
		assert!(!dioxus_ssr::render(&dom).contains("modal-backdrop"));
		assert!(back.is_empty());
		// A total turns the chart to itself, and opens nothing.
		press_named(&mut dom, &edits, |label| {
			label.ends_with(". Distance by hour")
		});
		let html = dioxus_ssr::render(&dom);
		assert!(
			html.contains("Distance by hour\" aria-pressed=\"true\""),
			"{html}"
		);
		assert!(html.contains("07:00 to 08:00: 1.6 km"), "{html}");
		assert!(!html.contains("modal-backdrop"), "{html}");
		let html = open(&mut dom);
		preview("breakdown-distance", &html);
		let (_, popup) = html.split_once("modal-backdrop").unwrap();
		assert_all(
			popup,
			&["Cycling", "6.8 km", "Walking", "1.6 km", "Running"],
		);
		assert!(!popup.contains("Goal"), "{popup}");
		back.press();
		dom.render_immediate_to_vec();
		let mut updates = press_named(&mut dom, &edits, |label| label == "Running, 17:12");
		let until = Instant::now() + Wait::from_secs(10);
		while !dioxus_ssr::render(&dom).contains("Speed over time") {
			assert!(Instant::now() < until);
			let _ = tokio::time::timeout(Wait::from_millis(100), dom.wait_for_work()).await;
			updates.extend(dom.render_immediate_to_vec().edits);
		}
		press_named(&mut dom, &updates, |label| {
			label.starts_with("Elevation gain:")
		});
		assert!(dioxus_ssr::render(&dom).contains("Elevation over time"));
		press_named(&mut dom, &updates, |label| label.starts_with("Distance:"));
		assert!(dioxus_ssr::render(&dom).contains("Distance over time"));
		press_named(&mut dom, &updates, |label| {
			label.starts_with("Energy burned:")
		});
		assert!(dioxus_ssr::render(&dom).contains("Only the activity total is logged"));
	});
}

#[test]
fn glance_shows_elevation_and_toggles_speed_and_pace_in_place() {
	use zenosyne_core::fitness::{
		Numbers,
		recorder::{Phase, Signal as Gps, State},
	};
	#[component]
	fn Root() -> Element {
		let mut tracker = use_tracker(use_signal(Config::default), use_context::<Store>());
		let live = use_hook(|| {
			let live = Live {
				id: "sample-ride".into(),
				activity: Activities::default().get(CYCLING).clone(),
				points: 0,
				resumed: false,
				intervals: None,
				state: State {
					phase: Phase::Running,
					signal: Gps::Good,
					numbers: Numbers {
						active_ms: 768_000,
						total_ms: 768_000,
						distance_m: 3500.0,
						elevation_m: Some(140.0),
						speed: 5.0,
						energy_kcal: 110.0,
						..Numbers::default()
					},
					..State::default()
				},
			};
			tracker.live.set(Some(live.clone()));
			live
		});
		rsx! { ScreenHead { title: live.activity.name.clone() } record::Underway { live } }
	}
	let scratch = tempfile::tempdir().unwrap();
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		let mut dom = VirtualDom::new(Root)
			.with_root_context(Store::at(scratch.path().join("cardio.sqlite3")));
		let edits = dom.rebuild_to_vec().edits;
		let html = dioxus_ssr::render(&dom);
		assert_all(
			&html,
			&[
				"12:48",
				"Elevation: 140 m",
				"GPS connected",
				"Current speed: 18.0 km/h",
			],
		);
		assert!(
			html.find("Workout readouts").unwrap()
				< html.find("Map with your route so far").unwrap()
		);
		assert!(!html.contains(">Recording<"), "{html}");
		preview("recording-glance", &html);
		let edits = press_named(&mut dom, &edits, |label| {
			label.starts_with("Current speed:")
		});
		assert_all(
			&dioxus_ssr::render(&dom),
			&["Current pace: 3:20 min/km", "Elevation: 140 m"],
		);
		press_named(&mut dom, &edits, |label| label.starts_with("Current pace:"));
		assert!(dioxus_ssr::render(&dom).contains("Current speed: 18.0 km/h"));
	});
}

#[test]
fn home_shows_the_day_that_is_picked() {
	let html = render(
		"home-earlier",
		true,
		unchanged,
		|tracker| tracker.pick(tracker.today() - Duration::days(4)),
		">Log<",
	);
	let day = zenosyne_core::clock::now().date_naive() - Duration::days(4);
	let (_, picked) = html.split_once(r#"aria-pressed="true""#).unwrap();
	assert!(
		picked.starts_with(&format!(r#" aria-label="{}""#, day.format("%A, %B %-d"))),
		"{picked}"
	);
	// The steps of that day, not today's.
	let steps: u32 = (28..80)
		.map(|quarter| ((quarter * 37 + 4 * 53) % 340) as u32)
		.sum();
	assert_all(
		&html,
		&[
			&format!("{} steps. Steps by hour", super::steps::grouped(steps)),
			">Log<",
			"</svg>Cardio</h2>",
		],
	);
	// The ride belongs to today, not the selected day.
	assert!(!html.contains(">12:18<"), "{html}");
}

#[test]
fn home_opens_on_today_and_the_statistics_on_the_day_in_view() {
	let html = render(
		"home-again",
		true,
		unchanged,
		|tracker| {
			tracker.pick(tracker.today() - Duration::days(4));
			tracker.go(Tab::Home);
		},
		">Log<",
	);
	assert_all(
		&html,
		&[
			">12:18<",
			"</svg>Today&#39;s Cardio</h2>",
			"var(--footer-fitness-0)",
		],
	);
	let html = render(
		"steps-earlier",
		true,
		unchanged,
		|tracker| {
			tracker.pick(tracker.today() - Duration::days(4));
			steps_statistics(tracker);
		},
		"Steps on each day",
	);
	let day = zenosyne_core::clock::now().date_naive() - Duration::days(4);
	assert_all(
		&html,
		&[
			&format!("{}: ", day.format("%a %-d %b")),
			"</svg>Cardio Statistics</h2>",
		],
	);
	assert!(!html.contains("day-picker"), "{html}");
}

#[test]
fn steps_are_only_counted_without_a_goal() {
	fn without(config: &mut Config) {
		config.fitness.step_goal = 0;
	}
	let html = render("home-no-goal", true, without, |_| {}, ">Log<");
	assert_all(&html, &["Steps by hour", "--goal-fill:0.00%"]);
	let ready = "Steps on each day";
	let html = render("steps", true, unchanged, steps_statistics, ready);
	assert_all(
		&html,
		&["a day, of 10,000", "Goal reached", "fit-bars-goal"],
	);
	let html = render("steps-no-goal", true, without, steps_statistics, ready);
	assert_all(&html, &["steps a day", "All steps", "Active minutes"]);
	assert!(!html.contains("Goal") && !html.contains("-goal"), "{html}");

	let open = |t: Tracker| t.open(Screen::Settings(settings::Page::Steps));
	let ready = "Length of a step";
	let html = render("steps-settings", true, unchanged, open, ready);
	assert_all(&html, &["Step goal", "Steps a day", "value=\"10000\""]);
	let html = render("steps-settings-no-goal", true, without, open, ready);
	assert!(html.contains("Step goal"), "{html}");
	assert!(!html.contains("Steps a day"), "{html}");
}

#[test]
fn a_step_goal_can_be_turned_off_and_comes_back_as_it_was() {
	#[component]
	fn Root() -> Element {
		let config = use_signal(|| {
			let mut config = Config::default();
			config.fitness.step_goal = 7_500;
			config
		});
		use_tracker(config, use_context::<Store>());
		rsx! { settings::Screen { page: settings::Page::Steps } }
	}
	assert!(zenosyne_core::config::isolated());
	let scratch = tempfile::tempdir().unwrap();
	let store = Store::at(scratch.path().join("cardio.sqlite3"));
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		let mut dom = VirtualDom::new(Root).with_root_context(store);
		let edits = dom.rebuild_to_vec().edits;
		// A computer has no step sensor, so the goal's is the only switch.
		let switch = edits
			.iter()
			.find_map(|edit| match edit {
				dioxus::core::Mutation::SetAttribute {
					name: "checked",
					id,
					..
				} => Some(*id),
				_ => None,
			})
			.unwrap();
		let mut turn = |on: bool| {
			let value = dioxus::html::SerializedFormData::new(on.to_string(), Vec::new());
			let change = dioxus::html::PlatformEventData::new(Box::new(value));
			send(&mut dom, "change", switch, change);
			dioxus_ssr::render(&dom)
		};
		let html = turn(false);
		assert!(html.contains("Step goal"), "{html}");
		assert!(!html.contains("Steps a day"), "{html}");
		let html = turn(true);
		assert_all(&html, &["Steps a day", r#"initial_value="7500""#]);
	});
}

#[test]
fn times_follow_the_format_that_was_chosen() {
	use zenosyne_core::calendar::time_format::TimeFormat;
	let html = render(
		"home-twelve-hours",
		true,
		|config| config.appearance.time_format = TimeFormat::TwelveHour,
		|_| {},
		">Log<",
	);
	assert_all(
		&html,
		&[">12 AM<", ">6 PM<", ">11 PM<", "7 AM to 8 AM", ">12:18PM<"],
	);
	assert!(!html.contains(">17:12<"), "{html}");
	let html = render(
		"workout-compact",
		true,
		|config| config.appearance.time_format = TimeFormat::Compact,
		|tracker| tracker.open(Screen::Workout("workout-0".into())),
		"Laps",
	);
	assert_all(&html, &["<dt>Time</dt><dd>5:12 – 5:42p</dd>"]);
}

#[test]
fn miles_reach_every_number() {
	let html = render(
		"home-miles",
		true,
		|config| config.appearance.distance_unit = zenosyne_core::units::DistanceUnit::Miles,
		|_| {},
		">Log<",
	);
	assert!(html.contains(" mi<") && !html.contains(" km<"), "{html}");
}

#[test]
fn a_workout_shows_its_numbers_charts_and_laps() {
	let html = render(
		"workout",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Workout("workout-0".into())),
		"Laps",
	);
	assert_all(
		&html,
		&[
			"Running",
			"Windy on the way back",
			"Distance",
			"5.07 km",
			"Workout timing",
			"<dt>Date</dt><dd>Today</dd>",
			"<dt>Time</dt><dd>17:12 – 17:42</dd>",
			"<dt>Duration</dt><dd>29 min</dd>",
			"<dt>Paused</dt><dd>2 min</dd>",
			"Elevation gain",
			"Energy burned",
			Fact::HeartMean.label(),
			"Time at each speed",
			"Speed over time",
			"fastest",
			"slowest",
		],
	);
	let at = |marker| {
		html.find(marker)
			.unwrap_or_else(|| panic!("{marker}: {html}"))
	};
	assert!(at("Workout timing") < at("fit-workout-map"));
	assert!(at("fit-workout-map") < at("Activity chart metric"));
	assert!(at("Activity chart metric") < at("Speed over time"));
	let workout_chart = &html[at("Activity chart metric")..at("More measurements")];
	assert!(!workout_chart.contains("on average"), "{workout_chart}");
}

#[test]
fn a_route_can_be_looked_at_beside_its_charts() {
	let html = render(
		"route",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Route("workout-3".into())),
		"Intervals",
	);
	assert_all(&html, &["Zoom in", "OpenStreetMap", "Speed", "Height"]);
}

#[test]
fn a_workout_that_is_gone_says_so() {
	let html = render(
		"gone",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Workout("nothing".into())),
		"was deleted",
	);
	assert!(!html.contains("Laps"), "{html}");
}

#[test]
fn a_workout_can_be_entered_and_edited() {
	let html = render(
		"enter",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::Edit(Box::new(edit::blank(
				RUNNING,
				Duration::zero(),
			))))
		},
		"Enter a workout",
	);
	assert_all(
		&html,
		&["Running", "Minutes", r#"value="10""#, r#"value="0.5""#],
	);
	let html = render(
		"edit",
		true,
		unchanged,
		|tracker| {
			let store = tracker.store.peek().clone();
			let workout = store.workout("workout-0").unwrap().unwrap();
			tracker.open(Screen::Edit(Box::new(workout)));
		},
		"change its start and end",
	);
	assert_all(&html, &["Edit the workout", "Along the river"]);
}

/// What was played or lifted is entered with one of the many activities that
/// are not offered at once.
#[test]
fn any_activity_can_be_chosen_for_a_workout() {
	let html = render("add", true, unchanged, |_| {}, ">Log<");
	// The button fans out those done lately, and past them the other ways.
	let (_, fan) = html.split_once(r#"id="fitness-add""#).unwrap();
	let places: Vec<_> = [
		"Running",
		"Cycling",
		"More activities",
		"Enter by hand",
		"Import GPX files",
	]
	.map(|label| fan.find(&format!(r#"aria-label="{label}""#)).expect(label))
	.into();
	assert!(places.is_sorted(), "{fan}");
	assert_eq!(fan.matches(r#"role="menuitem""#).count(), 4 + 3, "{fan}");
	assert!(!html.contains("Detect"), "{html}");

	#[component]
	fn Root() -> Element {
		rsx! {
			main { class: "food-page",
				crate::food::widgets::Dialog { title: "What did you do?", on_close: |()| {},
					parts::Catalogue { activities: Activities::default(), current: "15675", on_pick: |_| {} }
				}
			}
		}
	}
	let mut dom = VirtualDom::new(Root);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	preview("catalogue", &html);
	for kind in zenosyne_core::fitness::compendium::Kind::ALL {
		assert!(html.contains(kind.label()), "{}", kind.label());
	}
	assert_all(
		&html,
		&[
			"Popular",
			"Tennis",
			"Yoga",
			"punching bag",
			"Something else",
		],
	);
	assert_eq!(html.matches(r#"aria-checked="true""#).count(), 1, "{html}");
	// What is popular is there once.
	assert_eq!(
		html.matches("<strong>Running</strong>").count(),
		2,
		"{html}"
	);

	let html = render(
		"enter-tennis",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::Edit(Box::new(edit::blank(
				"15675",
				Duration::zero(),
			))))
		},
		"Enter a workout",
	);
	assert_all(
		&html,
		&["Tennis", "Energy burned", r#"placeholder="About 613""#],
	);
	let html = render(
		"enter-other",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::Edit(Box::new(edit::blank(
				"other",
				Duration::zero(),
			))))
		},
		"What it was",
	);
	assert!(html.contains("cannot be worked out"), "{html}");
}

/// From the + to the form, with real presses.
#[test]
fn more_activities_are_searched_and_open_their_form() {
	use dioxus::core::{ElementId, Mutation};
	use dioxus::html::{PlatformEventData, SerializedFormData, SerializedMouseData};

	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let tracker = use_tracker(use_signal(Config::default), store);
		use_loading(tracker);
		let chosen = tracker.screens.read().last().map(|screen| match screen {
			Screen::Edit(workout) => format!("form for {}", workout.activity),
			_ => "another screen".to_owned(),
		});
		rsx! {
			if let Some(chosen) = chosen {
				p { "{chosen}" }
			} else if tracker.data.read().is_some() {
				{home::add(tracker)}
				if (tracker.choosing)() {
					home::Choose {}
				}
			}
		}
	}
	/// The button that says `text`: the last one begun before it is written.
	fn button(edits: &[Mutation], text: &str) -> ElementId {
		let buttons = listeners(edits, "click");
		let mut begun = None;
		for edit in edits {
			match edit {
				Mutation::LoadTemplate { id, .. } if buttons.contains(id) => begun = Some(*id),
				Mutation::CreateTextNode { value, .. } if value == text => {
					return begun.expect(text);
				}
				_ => {}
			}
		}
		panic!("no {text}: {edits:?}")
	}
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let directory = tempfile::tempdir().unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	for (query, choice, form) in [
		("", "Yoga", "form for 02160"),
		("tennis", "Other", "form for other"),
	] {
		let store = Store::at(directory.path().join("zenosyne.sqlite3"));
		runtime.block_on(async {
			let mut dom = VirtualDom::new(Root).with_root_context(store);
			dom.rebuild_in_place();
			let until = Instant::now() + Wait::from_secs(20);
			let edits = loop {
				let _ = tokio::time::timeout(Wait::from_millis(200), dom.wait_for_work()).await;
				let edits = dom.render_immediate_to_vec().edits;
				let html = dioxus_ssr::render(&dom);
				if html.contains("More activities") {
					break edits;
				}
				assert!(Instant::now() < until, "{html}");
			};
			let press = |dom: &mut VirtualDom, id: ElementId| {
				let click = PlatformEventData::new(Box::<SerializedMouseData>::default());
				send(dom, "click", id, click)
			};
			let more = button(&edits, "More");
			let edits = press(&mut dom, more);
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains("What did you do?"), "{html}");
			let choice = button(&edits, choice);
			if !query.is_empty() {
				let [search] = listeners(&edits, "input")[..] else {
					panic!("{edits:?}");
				};
				let typed = SerializedFormData::new(query.into(), Vec::new());
				let typed = PlatformEventData::new(Box::new(typed));
				send(&mut dom, "input", search, typed);
				let html = dioxus_ssr::render(&dom);
				assert!(html.contains("<strong>Tennis</strong>"), "{html}");
				for gone in ["Yoga", "Popular", "Dancing"] {
					assert!(!html.contains(gone), "{gone}: {html}");
				}
			}
			press(&mut dom, choice);
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(form), "{html}");
		});
	}
}

#[test]
fn the_ends_of_a_route_can_be_cut_and_it_can_be_shared() {
	let html = render(
		"cut",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Cut("workout-1".into())),
		"are kept",
	);
	assert_all(&html, &["Start a point later", "End a point earlier"]);
	let html = render(
		"share",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Share("workout-1".into())),
		"Numbers on it",
	);
	assert_all(&html, &["Cycling", "Distance", "Duration"]);
}

#[test]
fn four_labelled_tabs_flank_the_add_button() {
	let html = render("tabs", true, unchanged, |_| {}, ">Log<");
	let (_, nav) = html.split_once(r#"<nav class="tracker-nav""#).unwrap();
	let at = |name: &str| nav.find(name).unwrap_or_else(|| panic!("{name}: {nav}"));
	let picture = |tab| zenosyne_core::motion::icon::Icon::Tab(tab).class(0);
	let places = [
		at(r#"aria-label="Today" aria-current="page""#),
		at(&picture(TabIcon::Sunrise)),
		at("<span>Today</span>"),
		at(&picture(TabIcon::Workouts)),
		at("<span>Workouts</span>"),
		at("tracker-nav-add"),
		at("<span>Statistics</span>"),
		at("<span>Settings</span>"),
	];
	assert!(places.is_sorted(), "{nav}");
	assert_eq!(nav.matches("tracker-nav-item").count(), 4, "{nav}");
}

#[test]
fn workouts_shows_today_and_older_workouts_and_back_returns_to_today() {
	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let mut tracker = use_tracker(use_signal(Config::default), store.clone());
		use_hook(move || {
			let today = tracker.today();
			tracker
				.data
				.set(Some(Data::load(&store, today, today).unwrap()));
		});
		rsx! { Shell {} }
	}
	let scratch = tempfile::tempdir().unwrap();
	let path = scratch.path().join("cardio.sqlite3");
	filled(&path);
	let back = crate::back::Steps::default();
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		let mut dom = VirtualDom::new(Root)
			.with_root_context(Store::at(&path))
			.with_root_context(back.clone());
		let edits = dom.rebuild_to_vec().edits;
		assert!(back.is_empty());
		press_named(&mut dom, &edits, |label| label == "Workouts");
		let html = dioxus_ssr::render(&dom);
		let (body, _) = html.split_once(r#"<nav class="tracker-nav""#).unwrap();
		assert_all(
			body,
			&["Along the river", "6.80 km", "Ski touring", "Show more"],
		);
		assert!(!body.contains("Steps by hour"), "{body}");
		assert_all(&html, &[r#"aria-label="Workouts" aria-current="page""#]);
		preview("workout-history", &html);
		assert!(!back.is_empty());
		dom.in_runtime(|| back.press());
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_all(
			&html,
			&[r#"aria-label="Today" aria-current="page""#, "Steps by hour"],
		);
		assert!(back.is_empty());
	});
}

#[test]
fn an_empty_history_points_to_the_add_button() {
	let html = render(
		"workout-history-empty",
		false,
		unchanged,
		|tracker| show(tracker, Tab::Workouts),
		"Cardio Workouts",
	);
	assert_all(
		&html,
		&[
			r#"aria-label="Workouts" aria-current="page""#,
			"</svg>Cardio Workouts</h2>",
			"Record or add a workout",
		],
	);
	assert!(!html.contains("Show more"));
}

#[test]
fn the_steps_of_longer_times_are_in_the_statistics() {
	let html = render(
		"statistics-steps",
		true,
		unchanged,
		steps_statistics,
		"Steps on each day",
	);
	assert_all(
		&html,
		&[
			r#"aria-pressed="false">Workouts<"#,
			r#"aria-pressed="true">Steps<"#,
			r#"aria-pressed="true">Week<"#,
			">Month<",
			">Year<",
			"a day, of 10,000",
			"All steps",
			"Goal reached",
		],
	);
	// They are in the Settings tab, with the others.
	assert!(!html.contains("Step settings"), "{html}");
	// A day's are on Home.
	assert!(!html.contains(">Day<"), "{html}");
}

#[test]
fn statistics_add_up_and_can_be_about_one_activity() {
	let html = render(
		"statistics",
		true,
		unchanged,
		|tracker| show(tracker, Tab::Statistics),
		"By activity",
	);
	assert_all(&html, &["Distance", "Ski touring", "In km", "Month"]);
	let html = render(
		"statistics-one",
		true,
		unchanged,
		|tracker| {
			let mut about = tracker.about;
			about.set(Some("own".into()));
			show(tracker, Tab::Statistics);
		},
		"In km",
	);
	assert!(!html.contains("By activity"), "{html}");
}

#[test]
fn nothing_recorded_is_no_dead_end() {
	let html = render(
		"statistics-empty",
		false,
		unchanged,
		|tracker| show(tracker, Tab::Statistics),
		"Nothing to count yet",
	);
	assert!(html.contains("Record or add a workout"), "{html}");
}

/// The labels of what the + fans out.
fn fanned_out(html: &str) -> Vec<String> {
	let (_, fan) = html.split_once(r#"id="fitness-add""#).unwrap();
	let fan = fan.split_once("quick-caption").unwrap().0;
	let labels = fan.split(r#"aria-label=""#).skip(2);
	labels
		.map(|label| label.split_once('"').unwrap().0.to_owned())
		.collect()
}

#[test]
fn the_button_fans_out_the_bubbles_that_were_chosen() {
	use zenosyne_core::plus_menu::{Bubbles, CardioBubble};
	fn of(id: &str) -> CardioBubble {
		CardioBubble::Activity(id.into())
	}
	fn chosen(config: &mut Config) {
		use CardioBubble::{Detect, Enter, Recent};
		config.fitness.plus_menu = Bubbles::new([
			vec![Recent, of(CYCLING), Recent, of("a deleted one")],
			vec![Detect],
			vec![Enter, of("own"), of("15675")],
		]);
	}
	let html = render("plus-chosen", true, chosen, |_| {}, ">Log<");
	let labels = fanned_out(&html);
	// Cycling was done lately too, but has a bubble already.
	assert_eq!(labels[..3], ["Running", "Cycling", "Walking"]);
	assert_eq!(labels[3..5], ["Enter by hand", "Ski touring"]);
	assert_eq!(labels.len(), 6, "{labels:?}");

	let open = |t: Tracker| t.open(Screen::Settings(settings::Page::PlusMenu));
	let html = render("plus-menu-chosen", true, chosen, open, "Reset to default");
	assert_all(
		&html,
		&[
			"Recent activity. Rung 1, bubble 1",
			"Cycling. Rung 1, bubble 2",
			"Add a bubble to rung 1",
			"Ski touring. Rung 3, bubble 2",
		],
	);
	assert!(!html.contains("Rung 1, bubble 4"), "{html}");

	// A computer cannot detect anything, and there is still a way to add.
	fn detects(config: &mut Config) {
		config.fitness.plus_menu = Bubbles::new([vec![CardioBubble::Detect]]);
	}
	let html = render("plus-nothing", true, detects, |_| {}, ">Log<");
	assert_eq!(fanned_out(&html), ["Running"]);
}

#[test]
fn an_activity_is_given_a_bubble_in_the_settings_and_it_is_kept() {
	#[component]
	fn Root() -> Element {
		let tracker = use_tracker(use_signal(Config::default), use_context::<Store>());
		use_loading(tracker);
		rsx! {
			main { class: "food-page",
				settings::Screen { page: settings::Page::PlusMenu }
				{home::add(tracker)}
			}
		}
	}
	assert!(zenosyne_core::config::isolated());
	let scratch = tempfile::tempdir().unwrap();
	let path = scratch.path().join("cardio.sqlite3");
	filled(&path);
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		let mut dom = VirtualDom::new(Root).with_root_context(Store::at(&path));
		let mut edits = dom.rebuild_to_vec().edits;
		let until = Instant::now() + Wait::from_secs(20);
		while !dioxus_ssr::render(&dom).contains("Add a rung") && Instant::now() < until {
			let _ = tokio::time::timeout(Wait::from_millis(200), dom.wait_for_work()).await;
			edits.extend(dom.render_immediate_to_vec().edits);
		}
		let edits = press_named(&mut dom, &edits, |label| {
			label == "Recent activity. Rung 1, bubble 1"
		});
		let html = dioxus_ssr::render(&dom);
		preview("plus-menu-choosing", &html);
		// Recent is there four times already, and needs no mark for it.
		assert_all(&html, &["Ways to add", "Always the same activity"]);
		assert!(html.contains(r#"aria-label="Recent activity""#), "{html}");
		assert!(!html.contains(r#"aria-label="Detect""#), "{html}");
		press_named(&mut dom, &edits, |label| label == "Ski touring");
		let html = dioxus_ssr::render(&dom);
		assert_all(
			&html,
			&["Ski touring. Rung 1, bubble 1", "Reset to default"],
		);
		assert!(!html.contains(r#"role="dialog""#), "{html}");
		assert_eq!(fanned_out(&html)[..2], ["Ski touring", "Running"]);
	});
}

#[test]
fn while_recording_the_button_leads_back_and_starts_nothing_else() {
	use zenosyne_core::fitness::recorder::{Phase, State};
	#[component]
	fn Root() -> Element {
		let mut tracker = use_tracker(use_signal(Config::default), use_context::<Store>());
		use_hook(|| {
			tracker.live.set(Some(Live {
				id: "a-ride".into(),
				activity: Activities::default().get(CYCLING).clone(),
				points: 0,
				resumed: false,
				intervals: None,
				state: State {
					phase: Phase::Running,
					..State::default()
				},
			}));
		});
		home::add(tracker)
	}
	let scratch = tempfile::tempdir().unwrap();
	let store = Store::at(scratch.path().join("cardio.sqlite3"));
	let mut dom = VirtualDom::new(Root).with_root_context(store);
	dom.rebuild_in_place();
	assert_eq!(
		fanned_out(&dioxus_ssr::render(&dom)),
		[
			"Back to your recording",
			"More activities",
			"Enter by hand",
			"Import GPX files",
		]
	);
}

#[test]
fn every_page_of_the_settings_can_be_opened() {
	let html = render(
		"settings",
		true,
		unchanged,
		|tracker| show(tracker, Tab::Settings),
		"Your data",
	);
	assert_all(
		&html,
		&["1 activity of your own", "1 set of your own", ">Steps<"],
	);
	type Opened = (&'static str, fn(Tracker), &'static str);
	let pages: [Opened; 9] = [
		(
			"plus-menu",
			|t| t.open(Screen::Settings(settings::Page::PlusMenu)),
			"Each Recent bubble",
		),
		(
			"recording",
			|t| t.open(Screen::Settings(settings::Page::Recording)),
			"Pause by itself",
		),
		(
			"voice",
			|t| t.open(Screen::Settings(settings::Page::Voice)),
			"What is said",
		),
		(
			"heart",
			|t| t.open(Screen::Settings(settings::Page::Heart)),
			"chest strap",
		),
		(
			"steps-settings",
			|t| t.open(Screen::Settings(settings::Page::Steps)),
			"Length of a step",
		),
		(
			"map",
			|t| t.open(Screen::Settings(settings::Page::Map)),
			"Purple rain",
		),
		(
			"files",
			|t| t.open(Screen::Settings(settings::Page::Files)),
			"Restore a backup",
		),
		(
			"osm",
			|t| t.open(Screen::Settings(settings::Page::Osm)),
			"Client ID",
		),
		(
			"about",
			|t| t.open(Screen::Settings(settings::Page::About)),
			"FitoTrack on Codeberg",
		),
	];
	for (name, open, ready) in pages {
		render(name, true, unchanged, open, ready);
	}
}

#[test]
fn mapbox_is_asked_for_a_token_and_credited_with_its_logo_and_links() {
	fn mapbox(config: &mut Config) {
		config.fitness.map = MapStyle::Mapbox;
	}
	fn with_token(config: &mut Config) {
		mapbox(config);
		config.travel.api_key = "pk.test".into();
	}
	let open = |tracker: Tracker| tracker.open(Screen::Settings(settings::Page::Map));
	let html = render("map-mapbox", true, mapbox, open, "Mapbox access token");
	assert_all(&html, &["free monthly amount", ">Get a token<", ">Prices<"]);
	let html = render("map-standard", true, unchanged, open, "Purple rain");
	assert!(!html.contains("Mapbox access token"), "{html}");

	let share = |tracker: Tracker| tracker.open(Screen::Share("workout-1".into()));
	let html = render("share-mapbox", true, with_token, share, "Numbers on it");
	assert_all(
		&html,
		&[
			r#"alt="Mapbox""#,
			">© Mapbox<",
			">© OpenStreetMap<",
			">Improve this map<",
		],
	);
	assert!(!html.contains("Add a Mapbox access token"), "{html}");
	assert!(!html.contains("pk.test"), "the token stays out of the page");
	let route = |tracker: Tracker| tracker.open(Screen::Route("workout-3".into()));
	let html = render("route-mapbox", true, with_token, route, "Improve this map");
	assert!(html.contains(r#"class="fit-map-logo""#), "{html}");
	let html = render("share-no-token", true, mapbox, share, "Numbers on it");
	assert!(html.contains("Add a Mapbox access token"), "{html}");
	let html = render("share-standard", true, unchanged, share, "Numbers on it");
	assert!(!html.contains("Improve this map"), "{html}");
}

#[test]
fn activities_and_intervals_can_be_changed() {
	let html = render(
		"activities",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Activities),
		"Ski touring",
	);
	assert_all(
		&html,
		&["Always there", "Add an activity", "Inline skating"],
	);
	assert!(!html.contains("Detect"), "{html}");
	let html = render(
		"activity",
		true,
		unchanged,
		|tracker| {
			let store = tracker.store.peek().clone();
			let own = store.activities().unwrap().own()[0].clone();
			tracker.open(Screen::Activity(Box::new(own)));
		},
		"Effort (MET)",
	);
	assert_all(&html, &[r#"value="Ski touring""#, r#"value="9""#, "Delete"]);
	let html = render(
		"intervals",
		true,
		unchanged,
		|tracker| {
			let store = tracker.store.peek().clone();
			let set = store.interval_sets().unwrap().remove(0);
			tracker.open(Screen::IntervalSet(Box::new(set)));
		},
		"One round takes 03:00",
	);
	assert_all(&html, &[r#"value="Walk""#, "Move Walk up"]);
}

/// A recording's page needs a phone; what it is without one is no dead end.
#[test]
fn a_computer_says_why_it_cannot_record() {
	let html = render(
		"record",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Record),
		"On a computer you can",
	);
	assert!(!html.contains("Allow location"), "{html}");
}

/// What the switch is drawn with, and what is done to it first.
#[derive(Clone)]
struct Counting {
	has_sensor: bool,
	on: bool,
	turn: Option<bool>,
}

/// Draws the setup switch until it shows `ready`.
fn counting(name: &str, props: Counting, ready: &str) -> String {
	#[component]
	fn Root() -> Element {
		let Counting {
			has_sensor,
			on,
			turn,
		} = use_context::<Counting>();
		let config = use_signal(|| {
			let mut config = Config::default();
			config.fitness_device.count_steps = on;
			config
		});
		let error = use_signal(|| None::<String>);
		use_hook(|| {
			if let Some(on) = turn {
				settings::count_steps(config, error, on);
			}
		});
		rsx! {
			section { class: "settings-section",
				StepCounting { config, has_sensor }
				p { {error()} }
			}
		}
	}
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let html = runtime.block_on(async {
		let mut dom = VirtualDom::new(Root).with_root_context(props);
		dom.rebuild_in_place();
		let until = Instant::now() + Wait::from_secs(20);
		loop {
			let html = dioxus_ssr::render(&dom);
			if html.contains(ready) || Instant::now() > until {
				break html;
			}
			let _ = tokio::time::timeout(Wait::from_millis(200), dom.wait_for_work()).await;
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
		}
	});
	preview(name, &html);
	assert!(html.contains(ready), "{name} never showed {ready}: {html}");
	html
}

#[test]
fn the_setup_switch_updates_automatic_step_counting() {
	const OFF: &str = r#"aria-checked="false""#;
	const ON: &str = r#"aria-checked="true""#;
	let setup = Counting {
		has_sensor: true,
		on: false,
		turn: None,
	};
	let html = counting("counting-setup", setup.clone(), OFF);
	assert_all(
		&html,
		&[
			"Count steps automatically",
			r#"role="switch""#,
			"Android shows a notification",
		],
	);
	counting(
		"counting-on",
		Counting {
			on: true,
			..setup.clone()
		},
		ON,
	);

	assert!(zenosyne_core::config::isolated());
	let off = Counting {
		on: true,
		turn: Some(false),
		..setup.clone()
	};
	counting("counting-off", off, OFF);
	// Without a phone to ask, it stays off and says why.
	let refused = Counting {
		turn: Some(true),
		..setup.clone()
	};
	let html = counting("counting-refused", refused, "Only the Android app");
	assert!(html.contains(OFF), "{html}");

	let without = Counting {
		has_sensor: false,
		..setup
	};
	let html = counting("counting-no-sensor", without, "no step sensor");
	assert!(!html.contains("switch"), "{html}");
}

#[test]
fn without_steps_no_workout_records_itself() {
	let mut phone = DeviceSettings::default();
	settings::set_counting(&mut phone, true);
	assert!(phone.count_steps && !phone.record_alone);
	phone.record_alone = true;
	settings::set_counting(&mut phone, true);
	assert!(phone.record_alone);
	settings::set_counting(&mut phone, false);
	assert!(!phone.count_steps && !phone.record_alone);
}

/// Puts a workout with what `track` measured in the database, and opens it.
fn finished(tracker: Tracker, seconds: i64, track: &Track) {
	let mut workout = Workout::new(WALKING, now(), Duration::seconds(seconds));
	workout.id = "just-finished".into();
	workout.measure(track, Activities::default().get(WALKING), 72.0);
	tracker.store.peek().put(&workout, Some(track)).unwrap();
	tracker.open(Screen::Workout(workout.id));
}

#[test]
fn a_short_walk_has_its_route_and_every_chart_too() {
	let html = render(
		"workout-short",
		false,
		unchanged,
		|tracker| {
			// Forty seconds with a phone that says neither its speed nor
			// its height.
			let track = Track {
				samples: (0..=8)
					.map(|index| Sample {
						t: index * 5000,
						lat: 48.137 + index as f64 * 5e-5,
						lon: 11.575 + (index * index) as f64 * 5e-6,
						height: None,
						speed: 0.0,
					})
					.collect(),
				..Track::default()
			};
			finished(tracker, 40, &track);
		},
		"Laps",
	);
	assert_all(
		&html,
		&[
			"fit-workout-map",
			"Speed over time",
			"fit-bar-part",
			"Elevation gain",
		],
	);
}

#[test]
fn a_recording_without_a_position_says_why_there_is_no_route() {
	let html = render(
		"workout-indoors",
		false,
		unchanged,
		|tracker| {
			let track = Track {
				counts: (1..=30)
					.map(|index| Count {
						t: index * 6000,
						count: 10,
						per_minute: 100.0,
					})
					.collect(),
				..Track::default()
			};
			finished(tracker, 180, &track);
		},
		"Energy burned",
	);
	assert_all(
		&html,
		&["found too few positions", "Cadence over time", "300"],
	);
	assert!(!html.contains("fit-workout-map"), "{html}");
	assert!(!html.contains("Time at each speed"), "{html}");
}

//! The Fitness Tracker's screens, drawn from made-up workouts in a directory
//! of their own. Nothing here opens the app's database, asks a map server or
//! uses a phone.

use std::time::{Duration as Wait, Instant};

use chrono::{DateTime, Duration, Utc};
use zenosyne_core::fitness::activity::{CYCLING, Counts, Picture, RUNNING, WALKING};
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
	for index in 0..36i64 {
		let (activity, meters, seconds) = match index % 5 {
			0 => (RUNNING, 5200.0 + 90.0 * index as f64, 1830),
			1 => (CYCLING, 21_400.0, 3900),
			2 => (WALKING, 3400.0, 2520),
			3 => (RUNNING, 8100.0, 2790),
			_ => ("own", 6300.0, 5400),
		};
		let start = now() - Duration::hours(2) - Duration::hours(65 * index);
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
	let today = zenosyne_core::clock::now().date_naive();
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
	let html = render("home", true, unchanged, |_| {}, "Along the river");
	assert_all(
		&html,
		&[
			"Steps today",
			"Active minutes",
			"of 10,000",
			"Steps in each hour",
			"7:00 to 8:00",
			"Last 7 days",
			"Ski touring",
			"Cycling",
			"Today",
		],
	);
	// Longer times are in Statistics.
	assert!(!html.contains(">Month<"), "{html}");
	assert!(!html.contains("Before you start"), "{html}");
}

#[test]
fn home_shows_the_day_that_is_picked_and_what_was_before() {
	let html = render(
		"home-earlier",
		true,
		unchanged,
		|tracker| tracker.pick(tracker.today() - Duration::days(4)),
		"7 days to",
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
			&format!("{} of 10000 steps", steps),
			"<strong>Steps</strong>",
			&format!("<h3>{}</h3>", day.format("%a %-d %b")),
		],
	);
	// This morning's run comes after it.
	assert!(!html.contains("Along the river"), "{html}");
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
		"Along the river",
	);
	assert_all(&html, &["Steps today", "Last 7 days"]);
	let html = render(
		"steps-earlier",
		true,
		unchanged,
		|tracker| {
			tracker.pick(tracker.today() - Duration::days(4));
			tracker.compare(Subject::Steps);
		},
		"Steps on each day",
	);
	let day = zenosyne_core::clock::now().date_naive() - Duration::days(4);
	assert_all(&html, &[&format!("{}: ", day.format("%a %-d %b"))]);
	assert!(!html.contains("day-picker"), "{html}");
}

#[test]
fn miles_reach_every_number() {
	let html = render(
		"home-miles",
		true,
		|config| config.appearance.distance_unit = zenosyne_core::units::DistanceUnit::Miles,
		|_| {},
		"Along the river",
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
			"Pause",
			"01:30",
			"Ascent",
			Fact::HeartMean.label(),
			"Time at each speed",
			"Lowest",
			"Highest",
			"Speed over time",
			"Height over time",
			"kcal/min",
			"fastest",
			"slowest",
			"Pace",
		],
	);
	for chart in zenosyne_core::fitness::series::Chart::ALL {
		assert!(html.contains(chart.label()), "{}: {html}", chart.label());
	}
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
	let html = render("add", true, unchanged, |_| {}, "Along the river");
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
fn home_is_the_only_tab_beside_the_statistics_and_settings() {
	let html = render("tabs", true, unchanged, |_| {}, "Along the river");
	let (_, nav) = html.split_once(r#"<nav class="food-nav""#).unwrap();
	let at = |name: &str| nav.find(name).unwrap_or_else(|| panic!("{name}: {nav}"));
	let places = [
		at("<span>Home</span>"),
		at("food-nav-add"),
		at("<span>Statistics</span>"),
		at("<span>Settings</span>"),
	];
	assert!(places.is_sorted(), "{nav}");
	assert_eq!(nav.matches("food-nav-item").count(), 3, "{nav}");
}

#[test]
fn the_steps_of_longer_times_are_in_the_statistics() {
	let html = render(
		"statistics-steps",
		true,
		unchanged,
		|tracker| tracker.compare(Subject::Steps),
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
			"Step settings",
		],
	);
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

#[test]
fn every_page_of_the_settings_can_be_opened() {
	let html = render(
		"settings",
		true,
		unchanged,
		|tracker| show(tracker, Tab::Settings),
		"Your data",
	);
	assert_all(&html, &["1 activity of your own", "1 set of your own"]);
	type Opened = (&'static str, fn(Tracker), &'static str);
	let pages: [Opened; 8] = [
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

/// Counting is turned on in setup or in Settings, not from these tabs.
#[test]
fn no_tab_offers_to_count_steps() {
	let home = render("home-empty", false, unchanged, |_| {}, "No workouts yet");
	let steps = render(
		"steps-empty",
		false,
		unchanged,
		|tracker| tracker.compare(Subject::Steps),
		"No steps yet",
	);
	for html in [home, steps] {
		assert!(!html.contains("Count steps"), "{html}");
		assert!(!html.contains("Count your steps"), "{html}");
	}
}

/// What the switch is drawn with, and what is done to it first.
#[derive(Clone)]
struct Counting {
	heading: bool,
	has_sensor: bool,
	on: bool,
	turn: Option<bool>,
}

/// Draws the switch of Settings and setup until it shows `ready`.
fn counting(name: &str, props: Counting, ready: &str) -> String {
	#[component]
	fn Root() -> Element {
		let Counting {
			heading,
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
				StepCounting { config, heading, has_sensor }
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
fn steps_are_counted_from_a_switch_in_settings_and_setup() {
	const OFF: &str = r#"aria-checked="false""#;
	const ON: &str = r#"aria-checked="true""#;
	let settings = Counting {
		heading: true,
		has_sensor: true,
		on: true,
		turn: None,
	};
	let html = counting("counting-settings", settings.clone(), ON);
	assert_all(
		&html,
		&[
			r#"<h3 class="settings-heading">Fitness Tracker</h3>"#,
			"Count steps automatically",
			r#"role="switch""#,
		],
	);
	let setup = Counting {
		heading: false,
		on: false,
		..settings.clone()
	};
	let html = counting("counting-setup", setup.clone(), OFF);
	assert!(!html.contains("<h3"), "{html}");
	assert!(html.contains("Android shows a notification"), "{html}");

	assert!(zenosyne_core::config::isolated());
	let off = Counting {
		turn: Some(false),
		..settings.clone()
	};
	counting("counting-off", off, OFF);
	// Without a phone to ask, it stays off and says why.
	let refused = Counting {
		turn: Some(true),
		..setup
	};
	let html = counting("counting-refused", refused, "Only the Android app");
	assert!(html.contains(OFF), "{html}");

	let without = Counting {
		has_sensor: false,
		..settings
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
			"did not say how high it was",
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
	assert_all(&html, &["found no position", "Cadence over time", "300"]);
	assert!(!html.contains("fit-workout-map"), "{html}");
	assert!(!html.contains("Time at each speed"), "{html}");
}

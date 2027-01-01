// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! Today’s steps and workouts, and the Workouts tab’s full history.
//! After FitoTrack's `ui/home`.

use chrono::{Duration, Local};
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format;
use zenosyne_core::fitness::activity::{AUTO, OTHER, RUNNING};
use zenosyne_core::fitness::units::duration;
use zenosyne_core::fitness::{Activities, Activity, Workout};
use zenosyne_core::motion::Cue;
use zenosyne_core::plus_menu::{Bubbles, CardioBubble};
use zenosyne_core::quick_menu;

use super::{Data, Screen, Tab, Tracker, device, files, parts, record, today};
use crate::fan::editor::{self, Tile};
use crate::fan::{Circle, fan};
use crate::food::widgets::{Dialog, Icon, icon};
use crate::tracker_nav;

/// How many workouts are listed until more are asked for.
const PAGE: usize = 30;

#[component]
pub fn Home() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	let on_day: Vec<&Workout> = data
		.workouts
		.iter()
		.filter(|workout| workout.date == data.date)
		.collect();
	rsx! {
		if !settings.welcomed && data.weight_kg.is_none() {
			Welcome {}
		}
		for date in [data.date] {
			today::Day { key: "{date}" }
		}
		section { class: "food-section fit-logged", aria_label: "Log",
			div { class: "food-section-head",
				h3 { "Log" }
			}
			if on_day.is_empty() && !data.workouts.is_empty() {
				p { class: "hint", "No activities logged on this day." }
			}
			for workout in on_day {
				{logged_entry(workout, data, tracker)}
			}
		}
	}
}

/// The full history is independent of the day selected on Today.
#[component]
pub fn Workouts() -> Element {
	let tracker = use_context::<Tracker>();
	let mut shown = use_signal(|| PAGE);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	rsx! {
		{months(data.workouts.iter().take(shown()), data, tracker)}
		if data.workouts.len() > shown() {
			button {
				class: "btn food-wide",
				r#type: "button",
				onclick: move |_| shown += PAGE,
				"Show more"
			}
		}
	}
}

/// Workouts by month, the newest first.
fn months<'a>(
	workouts: impl Iterator<Item = &'a Workout>,
	data: &Data,
	tracker: Tracker,
) -> Element {
	let mut months: Vec<(String, Vec<&Workout>)> = Vec::new();
	for workout in workouts {
		let month = workout.date.format("%B %Y").to_string();
		match months.last_mut() {
			Some((last, workouts)) if *last == month => workouts.push(workout),
			_ => months.push((month, vec![workout])),
		}
	}
	rsx! {
		for (month, workouts) in months {
			section { key: "{month}", class: "food-section",
				div { class: "food-section-head",
					h3 { "{month}" }
				}
				div { class: "food-card food-list fit-list",
					for workout in workouts {
						{entry(workout, data, tracker)}
					}
				}
			}
		}
	}
}

/// Today's logs use the activity name and keep distance in the same place,
/// even when an activity did not measure it.
pub(super) fn logged_entry(workout: &Workout, data: &Data, tracker: Tracker) -> Element {
	let activity = data.activities.get(&workout.activity);
	let units = tracker.units();
	let start = time_format::clock(
		workout.started_at.with_timezone(&Local),
		tracker.time_format(),
	);
	let distance = (workout.distance_m > 0.0).then(|| units.distance(workout.distance_m));
	let id = workout.id.clone();
	rsx! {
		button {
			key: "{workout.id}",
			class: "food-row fit-logged-row",
			r#type: "button",
			onclick: move |_| tracker.open(Screen::Workout(id.clone())),
			{parts::badge(activity, 32)}
			span { class: "food-row-text",
				strong { "{activity.name}" }
				time { class: "hint", datetime: "{workout.started_at.to_rfc3339()}", "{start}" }
			}
			span { class: "food-entry-value fit-entry-value",
				strong {
					if let Some(distance) = distance { "{distance}" }
					else { span { aria_label: "No distance", "—" } }
				}
				span { class: "hint", "{units.energy(workout.energy_kcal)}" }
			}
			{icon(Icon::Next, 16)}
		}
	}
}

/// A workout in a list.
pub fn entry(workout: &Workout, data: &Data, tracker: Tracker) -> Element {
	let activity = data.activities.get(&workout.activity);
	let units = tracker.units();
	let title = parts::title(workout, &data.activities);
	let length = duration(workout.active_ms);
	let (value, note) = if workout.distance_m > 0.0 {
		(units.distance(workout.distance_m), length)
	} else {
		(length, String::new())
	};
	let id = workout.id.clone();
	rsx! {
		button {
			key: "{workout.id}",
			class: "food-row",
			r#type: "button",
			onclick: move |_| tracker.open(Screen::Workout(id.clone())),
			{parts::badge(activity, 40)}
			span { class: "food-row-text",
				strong { "{title}" }
				span { class: "hint", "{parts::when(workout.started_at, data.today, tracker.time_format())}" }
			}
			span { class: "food-entry-value fit-entry-value",
				strong { "{value}" }
				if !note.is_empty() {
					span { class: "hint", "{note}" }
				}
			}
		}
	}
}

/// Points out once where the weight is entered, while there is none.
#[component]
fn Welcome() -> Element {
	let tracker = use_context::<Tracker>();
	rsx! {
		section { class: "food-card",
			strong { "Before you start" }
			p { class: "hint",
				"The energy you burn is estimated from your weight. Without it, 80 kg is assumed. Units are under Settings → Preferences."
			}
			div { class: "fit-buttons",
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| crate::me::open(),
					"Enter my weight"
				}
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| tracker.save(|settings| settings.welcomed = true),
					"Not now"
				}
			}
		}
	}
}

/// Opens the form for a workout that was not recorded, on the day in view
/// unless another tab hides which that is.
fn by_hand(tracker: Tracker, activity: &str) {
	let ago = if *tracker.tab.peek() == Tab::Home {
		tracker.today() - tracker.shown_day()
	} else {
		Duration::zero()
	};
	tracker.open(Screen::Edit(Box::new(super::edit::blank(activity, ago))));
}

/// The button that adds a workout, with the bubbles chosen for it. While one is
/// being recorded, the way back to it is there for those that would start another.
pub fn add(tracker: Tracker) -> Element {
	let data = tracker.data.read();
	let usual = Activities::default();
	let (activities, recent) = data.as_ref().map_or((&usual, &[][..]), |data| {
		(&data.activities, &data.recent[..])
	});
	let recording = tracker.recording().is_some();
	let bubbles = known(&tracker.settings().plus_menu, activities);
	let mut lately = activities.by_use(recent).into_iter().filter(|activity| {
		let has_own = bubbles.place(&CardioBubble::Activity(activity.id.clone()));
		has_own.is_none() && (activity.id != OTHER || recent.contains(&activity.id))
	});
	let mut circle = |bubble: &CardioBubble| match bubble {
		_ if recording && starts(bubble) => None,
		CardioBubble::Recent => lately.next().map(|activity| begin(tracker, activity, None)),
		CardioBubble::Activity(id) => Some(begin(tracker, activities.get(id).clone(), None)),
		CardioBubble::Detect => {
			device::RECORDS.then(|| begin(tracker, activities.get(AUTO).clone(), Some("Detect")))
		}
		CardioBubble::More | CardioBubble::Enter | CardioBubble::Import => {
			let (name, label, picture) = way(bubble);
			let bubble = bubble.clone();
			let on_pick = move || match bubble {
				CardioBubble::More => {
					let mut choosing = tracker.choosing;
					choosing.set(true);
				}
				CardioBubble::Enter => by_hand(tracker, RUNNING),
				_ => files::import_routes(tracker),
			};
			Some(Circle::new(name, label, picture, on_pick))
		}
	};
	let mut rungs: Vec<Vec<Circle>> = bubbles
		.rungs()
		.iter()
		.map(|rung| rung.iter().filter_map(&mut circle).collect())
		.collect();
	if recording {
		let back = move || tracker.open(Screen::Record);
		let label = "Back to your recording";
		rungs[0].insert(0, Circle::new("Back", label, icon(Icon::Run, 26), back));
	}
	rungs.retain(|rung| !rung.is_empty());
	if rungs.is_empty() {
		// A computer cannot detect what was done, and that was all there is.
		rungs.push(vec![begin(tracker, activities.get(RUNNING).clone(), None)]);
	}
	let counts: Vec<usize> = rungs.iter().map(Vec::len).collect();
	fan(
		"fitness-add",
		"Record or add a workout",
		tracker_nav::FAN,
		std::time::Duration::ZERO,
		&quick_menu::fan(&counts),
		rungs.into_iter().flatten().collect(),
		icon(Icon::Plus, tracker_nav::PLUS),
	)
}

/// The bubbles without those of activities that were deleted.
fn known(bubbles: &Bubbles<CardioBubble>, activities: &Activities) -> Bubbles<CardioBubble> {
	bubbles.only(|bubble| match bubble {
		CardioBubble::Activity(id) => activities.knows(id),
		_ => true,
	})
}

/// Whether a bubble starts a workout, which there can only be one of at a time.
fn starts(bubble: &CardioBubble) -> bool {
	matches!(
		bubble,
		CardioBubble::Recent | CardioBubble::Activity(_) | CardioBubble::Detect
	)
}

/// The name, the label and the picture of a bubble that is not one activity.
fn way(bubble: &CardioBubble) -> (&'static str, &'static str, Element) {
	match bubble {
		CardioBubble::More => ("More", "More activities", icon(Icon::Search, 26)),
		CardioBubble::Enter => ("Enter", "Enter by hand", icon(Icon::Pencil, 26)),
		CardioBubble::Import => ("Import", "Import GPX files", icon(Icon::Down, 26)),
		_ => ("Recent", "Recent activity", icon(Icon::Repeat, 26)),
	}
}

/// What the + between the tabs fans out, in the settings.
#[component]
pub fn PlusMenu() -> Element {
	const WAYS: &str = "Ways to add";
	const ACTIVITIES: &str = "Always the same activity";
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let bubbles = known(&tracker.settings().plus_menu, &data.activities);
	let activity = |activity: &Activity, value, name: Option<&str>, category| Tile {
		value,
		name: name.unwrap_or(&activity.name).to_owned(),
		label: activity.name.clone(),
		picture: parts::badge(activity, 30),
		category,
		used: false,
		away: false,
	};
	let plain = |bubble: CardioBubble| {
		let (name, label, picture) = way(&bubble);
		Tile {
			value: bubble,
			name: name.to_owned(),
			label: label.to_owned(),
			picture,
			category: WAYS,
			used: false,
			away: false,
		}
	};
	let mut tiles = vec![plain(CardioBubble::Recent)];
	if device::RECORDS {
		let auto = data.activities.get(AUTO);
		tiles.push(activity(auto, CardioBubble::Detect, Some("Detect"), WAYS));
	}
	tiles.extend(
		[
			CardioBubble::More,
			CardioBubble::Enter,
			CardioBubble::Import,
		]
		.map(plain),
	);
	// Those done lately and those always offered, with any that has a bubble.
	let mut offered = data.activities.by_use(&data.recent);
	for (_, bubble) in bubbles.places() {
		if let CardioBubble::Activity(id) = bubble
			&& !offered.iter().any(|activity| activity.id == *id)
		{
			offered.push(data.activities.get(id).clone());
		}
	}
	offered.retain(|activity| activity.id != AUTO);
	tiles.extend(offered.iter().map(|one| {
		let bubble = CardioBubble::Activity(one.id.clone());
		activity(one, bubble, None, ACTIVITIES)
	}));
	rsx! {
		editor::PlusMenu::<CardioBubble> {
			bubbles,
			tiles,
			categories: vec![WAYS, ACTIVITIES],
			on_edit: move |edit| {
				let data = tracker.data.peek();
				let Some(data) = data.as_ref() else { return };
				tracker.save(|settings| {
					settings.plus_menu = known(&settings.plus_menu, &data.activities);
					settings.plus_menu.edit(edit);
				});
			},
		}
		p { class: "hint",
			"Each Recent bubble is the next activity you did lately that has no bubble of its own."
		}
	}
}

/// A circle that records an activity, or opens the form to enter it.
fn begin(tracker: Tracker, activity: Activity, name: Option<&str>) -> Circle {
	let picture = parts::badge(&activity, 30);
	let Activity { id, name: full, .. } = activity;
	let name = name.unwrap_or(&full).to_owned();
	Circle::new(name, full, picture, move || {
		if device::RECORDS {
			crate::motion::cue(Cue::Add);
			record::choose(tracker, id.clone());
		} else {
			by_hand(tracker, &id);
		}
	})
}

/// Every activity there is, to enter one that was done.
#[component]
pub fn Choose() -> Element {
	let tracker = use_context::<Tracker>();
	let mut choosing = tracker.choosing;
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	rsx! {
		Dialog { title: "What did you do?", on_close: move |()| choosing.set(false),
			parts::Catalogue {
				activities: data.activities.clone(),
				on_pick: move |id: String| by_hand(tracker, &id),
			}
		}
	}
}

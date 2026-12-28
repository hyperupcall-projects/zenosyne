// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Today tab: a day's steps and workouts, the seven days up to it, and
//! every workout before it.
//! After FitoTrack's `ui/home`.

use chrono::{Duration, Local};
use dioxus::prelude::*;
use zenosyne_core::fitness::activity::{AUTO, OTHER, RUNNING};
use zenosyne_core::fitness::stats::Sum;
use zenosyne_core::fitness::units::duration;
use zenosyne_core::fitness::{Activities, Activity, Workout};
use zenosyne_core::motion::Cue;
use zenosyne_core::quick_menu;

use super::{Data, Screen, Subject, Tab, Tracker, device, files, parts, record, today};
use crate::fan::{Circle, fan};
use crate::food::widgets::{Dialog, Icon, empty, icon};

/// How many workouts are listed until more are asked for.
const PAGE: usize = 30;

#[component]
pub fn Home() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let mut shown = use_signal(|| PAGE);
	let settings = tracker.settings();
	let all = data.workouts.len();
	let on_day: Vec<&Workout> = data
		.workouts
		.iter()
		.filter(|workout| workout.date == data.date)
		.collect();
	let earlier: Vec<&Workout> = data
		.workouts
		.iter()
		.filter(|workout| workout.date < data.date)
		.collect();
	rsx! {
		if !settings.welcomed && data.weight_kg.is_none() {
			Welcome {}
		}
		for date in [data.date] {
			today::Day { key: "{date}" }
		}
		section { class: "food-section fit-logged", aria_label: "Logged Activities",
			div { class: "food-section-head",
				h3 { "Logged Activities" }
			}
			if on_day.is_empty() && all > 0 {
				p { class: "hint", "No activities logged on this day." }
			}
			for workout in on_day {
				{logged_entry(workout, data, tracker)}
			}
		}
		if all > 0 {
			{week(data, tracker)}
		} else {
			{empty(
				"No workouts yet",
				if device::RECORDS {
					"Press + to record your first one, or to bring in GPX files."
				} else {
					"Workouts are recorded on the phone. Here you can enter them and bring in GPX files."
				},
			)}
		}
		{months(earlier.iter().copied().take(shown()), data, tracker)}
		if earlier.len() > shown() {
			button {
				class: "btn food-wide",
				r#type: "button",
				onclick: move |_| shown += PAGE * 2,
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
	let start = workout.started_at.with_timezone(&Local).format("%H:%M");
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
				span { class: "hint", "{parts::when(workout.started_at, data.today)}" }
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

/// What was done in the seven days up to the one in view.
fn week(data: &Data, tracker: Tracker) -> Element {
	let first = data.date - Duration::days(6);
	let title = if data.date == data.today {
		"Last 7 days".to_owned()
	} else {
		format!("7 days to {}", data.date.format("%a %-d %b"))
	};
	let sum = Sum::of(
		data.workouts
			.iter()
			.filter(|workout| workout.date >= first && workout.date <= data.date),
	);
	let units = tracker.units();
	rsx! {
		button {
			class: "food-card food-entry fit-card-button",
			r#type: "button",
			onclick: move |_| tracker.compare(Subject::Workouts),
			span { class: "fit-card-title",
				strong { "{title}" }
				{icon(Icon::Next, 18)}
			}
			if sum.count == 0 {
				span { class: "hint", "No workouts" }
			} else {
				dl { class: "fit-stats",
					{parts::stat("Workouts", &sum.count.to_string())}
					{parts::stat("Distance", &units.distance(sum.distance_m))}
					{parts::stat("Duration", &duration(sum.active_ms))}
					{parts::stat("Energy", &units.energy(sum.energy_kcal))}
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

/// The button that adds a workout. Closest to it are those done most lately,
/// which are recorded where that can be done and entered where not. Past them are
/// the other ways to add one.
pub fn add(tracker: Tracker) -> Element {
	let data = tracker.data.read();
	let usual = Activities::default();
	let (activities, recent) = data.as_ref().map_or((&usual, &[][..]), |data| {
		(&data.activities, &data.recent[..])
	});
	let mut circles: Vec<Circle> = if tracker.recording().is_some() {
		let label = "Back to your recording";
		let back = move || tracker.open(Screen::Record);
		vec![Circle::new("Back", label, icon(Icon::Run, 26), back)]
	} else {
		activities
			.by_use(recent)
			.into_iter()
			.filter(|activity| activity.id != OTHER || recent.contains(&activity.id))
			.take(quick_menu::RING)
			.map(|activity| begin(tracker, activity, None))
			.collect()
	};
	let inner = circles.len();
	if device::RECORDS && tracker.recording().is_none() {
		circles.push(begin(tracker, activities.get(AUTO).clone(), Some("Detect")));
	}
	circles.extend([
		Circle::new(
			"More",
			"More activities",
			icon(Icon::Search, 26),
			move || {
				let mut choosing = tracker.choosing;
				choosing.set(true);
			},
		),
		Circle::new(
			"Enter",
			"Enter by hand",
			icon(Icon::Pencil, 26),
			move || {
				by_hand(tracker, RUNNING);
			},
		),
		Circle::new(
			"Import",
			"Import GPX files",
			icon(Icon::Down, 26),
			move || {
				files::import_routes(tracker);
			},
		),
	]);
	fan(
		"fitness-add",
		"Record or add a workout",
		("food-nav-fan", "food-nav-add"),
		&quick_menu::fan(&[inner, circles.len() - inner]),
		circles,
		icon(Icon::Plus, 26),
	)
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

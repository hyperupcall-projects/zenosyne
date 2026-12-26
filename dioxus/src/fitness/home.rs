// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Home tab: a day's steps and workouts, the seven days up to it, and
//! every workout before it.
//! After FitoTrack's `ui/home`.

use chrono::Duration;
use dioxus::prelude::*;
use zenosyne_core::fitness::Workout;
use zenosyne_core::fitness::activity::{AUTO, OTHER, RUNNING};
use zenosyne_core::fitness::stats::Sum;
use zenosyne_core::fitness::units::duration;
use zenosyne_core::motion::Cue;

use super::{Data, Screen, Subject, Tab, Tracker, device, files, parts, record, steps};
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
		steps::Day {}
		if all > 0 {
			section { class: "food-section", aria_label: "Workouts",
				div { class: "food-section-head",
					h3 { "{parts::day_title(data.date, data.today)}" }
				}
				if on_day.is_empty() {
					p { class: "hint", "No workouts" }
				} else {
					div { class: "food-card food-list fit-list",
						for workout in on_day {
							{entry(workout, data, tracker)}
						}
					}
				}
			}
			{week(data, tracker)}
		}
		if all == 0 {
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

/// The ways to add a workout.
#[component]
pub fn Add() -> Element {
	let tracker = use_context::<Tracker>();
	let mut adding = tracker.adding;
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let mut more = use_signal(|| false);
	if more() {
		return rsx! {
			Dialog { title: "What did you do?", on_close: move |()| adding.set(false),
				parts::Catalogue {
					activities: data.activities.clone(),
					on_pick: move |id: String| by_hand(tracker, &id),
				}
			}
		};
	}
	let last = data.recent.first().cloned().unwrap_or_default();
	let lately: Vec<_> = data
		.activities
		.by_use(&data.recent)
		.into_iter()
		.filter(|activity| activity.id != OTHER || data.recent.contains(&activity.id))
		.take(5)
		.chain(device::RECORDS.then(|| data.activities.get(AUTO).clone()))
		.collect();
	let going = tracker.recording().is_some();
	rsx! {
		Dialog { title: "Add a workout", on_close: move |()| adding.set(false),
			if going {
				{parts::action(Icon::Run, "Back to your recording", "It is still running", move || {
					tracker.open(Screen::Record);
				})}
			} else {
				div {
					class: "food-add-grid",
					role: "group",
					aria_label: if device::RECORDS { "Record" } else { "Popular" },
					for activity in lately {
						button {
							key: "{activity.id}",
							class: "food-tile",
							r#type: "button",
							"data-suggested": (activity.id == last).to_string(),
							onclick: {
								let id = activity.id.clone();
								move |_| {
									if device::RECORDS {
										crate::motion::cue(Cue::Add);
										record::choose(tracker, id.clone());
									} else {
										by_hand(tracker, &id);
									}
								}
							},
							{parts::badge(&activity, 40)}
							strong { "{activity.name}" }
						}
					}
				}
			}
			div { class: "food-list",
				{parts::action(Icon::Search, "Another activity", "Tennis, yoga, weights and many more you did", move || {
					more.set(true);
				})}
				{parts::action(Icon::Pencil, "Enter by hand", "One you did without recording it", move || {
					by_hand(tracker, RUNNING);
				})}
				{parts::action(Icon::Down, "Import GPX files", "Routes from another app or device", move || {
					adding.set(false);
					files::import_routes(tracker);
				})}
			}
		}
	}
}

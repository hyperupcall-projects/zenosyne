// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Home tab: a day's steps and workouts, the seven days up to it, and
//! every workout before it.
//! After FitoTrack's `ui/home`.

use chrono::{Datelike, Duration};
use dioxus::prelude::*;
use zenosyne_core::fitness::activity::{AUTO, OTHER};
use zenosyne_core::fitness::stats::Sum;
use zenosyne_core::fitness::units::{System, duration};
use zenosyne_core::fitness::{Workout, steps};
use zenosyne_core::motion::Cue;

use super::{Data, Screen, Tab, Tracker, device, files, parts, record, settings};
use crate::food::widgets::{Dialog, Icon, NumberField, Ring, empty, icon, parse, segments};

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
		if !settings.welcomed {
			Welcome {}
		}
		Steps {}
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
	let mut tab = tracker.tab;
	rsx! {
		button {
			class: "food-card food-entry fit-card-button",
			r#type: "button",
			onclick: move |_| tab.set(Tab::Statistics),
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

/// The day's steps, once any are counted.
#[component]
fn Steps() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	if !tracker.device().count_steps && !data.has_steps {
		return rsx! {};
	}
	let day = data.steps_on(data.date);
	let is_today = data.date == data.today;
	let settings = tracker.settings();
	let goal = settings.step_goal.max(1);
	let units = tracker.units();
	let most = data
		.week
		.iter()
		.map(|day| day.steps)
		.chain([goal])
		.max()
		.unwrap_or(1);
	let mut tab = tracker.tab;
	rsx! {
		button {
			class: "food-card food-entry fit-card-button fit-steps",
			r#type: "button",
			"data-today": is_today.to_string(),
			onclick: move |_| tab.set(Tab::Steps),
			Ring {
				part: f64::from(day.steps) / f64::from(goal),
				size: 104,
				stroke: 10,
				label: format!("{} of {goal} steps", day.steps),
				strong { class: "fit-steps-count", "{super::steps::grouped(day.steps)}" }
				span { class: "hint", "of {super::steps::grouped(goal)}" }
			}
			span { class: "fit-steps-side",
				span { class: "fit-card-title",
					strong { if is_today { "Steps today" } else { "Steps" } }
					{icon(Icon::Next, 18)}
				}
				span { class: "hint",
					"{units.distance(f64::from(day.steps) * settings.step_length_m)} · {day.active_minutes} of {steps::ACTIVE_GOAL} active minutes"
				}
				span { class: "fit-week", "aria-hidden": "true",
					for back in (0..7).rev() {
						{
							let date = data.date - Duration::days(back);
							let steps = data.steps_on(date).steps;
							let share = f64::from(steps) / f64::from(most) * 100.0;
							let reached = steps >= goal;
							rsx! {
								span { key: "{date}",
									i { "data-reached": "{reached}", style: "height:{share.max(3.0):.0}%" }
									small { {date.weekday().to_string().get(..1).unwrap_or_default().to_owned()} }
								}
							}
						}
					}
				}
			}
		}
	}
}

/// What the numbers go by, asked once.
#[component]
fn Welcome() -> Element {
	let tracker = use_context::<Tracker>();
	let units = tracker.units();
	let known = tracker
		.data
		.read()
		.as_ref()
		.and_then(|data| data.weight_kg)
		.map(|kg| zenosyne_core::fitness::units::trimmed(units.weight(kg), 1));
	let weight = use_signal(|| known.unwrap_or_default());
	let current = tracker.settings().units;
	let simple = match current {
		System::Metric | System::MetricSeconds => System::Metric,
		System::Imperial | System::ImperialMeters | System::UsCustomary => System::Imperial,
	};
	rsx! {
		section { class: "food-card",
			strong { "Before you start" }
			{segments(
				"Units",
				[(System::Metric, "Kilometers"), (System::Imperial, "Miles")],
				Some(simple),
				move |units| tracker.save(|settings| settings.units = units),
			)}
			NumberField { label: "Your weight", value: weight, unit: units.weight_unit() }
			p { class: "hint", "Used to estimate the energy you burn. Without it, 80 kg is assumed." }
			button {
				class: "btn primary",
				r#type: "button",
				onclick: move |_| {
					if let Some(value) = parse(&weight.peek()).filter(|value| *value > 0.0) {
						settings::weigh(tracker, units.from_weight(value));
					}
					tracker.save(|settings| settings.welcomed = true);
				},
				"Done"
			}
		}
	}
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
	let last = data.recent.first().cloned().unwrap_or_default();
	let lately: Vec<_> = data
		.activities
		.by_use(&data.recent)
		.into_iter()
		.filter(|activity| activity.id != OTHER || data.recent.contains(&activity.id))
		.take(5)
		.chain([data.activities.get(AUTO).clone()])
		.collect();
	let going = tracker.recording().is_some();
	rsx! {
		Dialog { title: "Add a workout", on_close: move |()| adding.set(false),
			if going {
				{parts::action(Icon::Run, "Back to your recording", "It is still running", move || {
					tracker.open(Screen::Record);
				})}
			} else if device::RECORDS {
				div { class: "food-add-grid", role: "group", aria_label: "Record",
					for activity in lately {
						button {
							key: "{activity.id}",
							class: "food-tile",
							r#type: "button",
							"data-suggested": (activity.id == last).to_string(),
							onclick: {
								let id = activity.id.clone();
								move |_| {
									crate::motion::cue(Cue::Add);
									record::choose(tracker, id.clone());
								}
							},
							{parts::badge(&activity, 40)}
							strong { "{activity.name}" }
						}
					}
				}
			}
			div { class: "food-list",
				{parts::action(Icon::Pencil, "Enter by hand", "One you did without recording it", move || {
					// On the day in view, unless another tab hides which that is.
					let ago = if *tracker.tab.peek() == Tab::Home {
						tracker.today() - tracker.shown_day()
					} else {
						Duration::zero()
					};
					tracker.open(Screen::Edit(Box::new(super::edit::blank(ago))));
				})}
				{parts::action(Icon::Down, "Import GPX files", "Routes from another app or device", move || {
					adding.set(false);
					files::import_routes(tracker);
				})}
			}
		}
	}
}

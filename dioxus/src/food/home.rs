// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Home: what is left of a day's goal, the macros, activity, the meals and
//! every other nutrient.
//! After OpenNutriTracker's `features/home`.

use chrono::{Datelike, Duration, Months, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::clock;
use zenosyne_core::food::diary::{Fast, Rating};
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::trends::Summary;
use zenosyne_core::food::{Day, Entry, Meal, Nutrient, Settings, Workout};

use super::dialogs::Dialog;
use super::nutrients::Nutrients;
use super::widgets::{Icon, Ring, bar, icon, macro_color, thumb};
use super::{Screen, Tracker};
use crate::day_picker::{DayPicker, Mark};
use crate::editor::worker;

/// The day that Home shows, and the calendar to pick another from, where each
/// day is marked by how it went.
#[component]
pub fn Days() -> Element {
	let tracker = use_context::<Tracker>();
	let mut day = tracker.day;
	// A day of the month in the calendar, once that has been opened.
	let mut month = use_signal(|| None::<NaiveDate>);
	let marks = use_resource(move || {
		// Again after every change to the database.
		let _ = (tracker.reload)();
		let goals = tracker.data.read().as_ref().map(|data| data.goals);
		let wanted = month().zip(goals);
		let store = tracker.store.read().clone();
		async move {
			let Some((month, goals)) = wanted else {
				return Ok(Vec::new());
			};
			let first = month.with_day(1).unwrap_or(month);
			let last = first + Months::new(1) - Duration::days(1);
			worker(move || store.summaries(first, last, goals)).await
		}
	});
	let (marks, failed) = match marks.read().as_ref() {
		Some(Ok(days)) => (days.iter().filter_map(mark).collect(), None),
		Some(Err(error)) => (Vec::new(), Some(error.clone())),
		None => (Vec::new(), None),
	};
	rsx! {
		DayPicker {
			day: day(),
			today: tracker.today(),
			first_weekday: tracker.config.read().calendar.first_day_of_week,
			marks,
			on_month: move |shown| month.set(Some(shown)),
			on_pick: move |date| day.set(date),
		}
		if let Some(error) = failed {
			p { class: "error-text", role: "alert", "{error}" }
		}
	}
}

/// How a day went, once it has a goal to go by.
fn mark(day: &Summary) -> Option<Mark> {
	let (name, said) = match day.rating()? {
		Rating::OnTrack => ("on", "on track"),
		Rating::OffTrack => ("off", "off track"),
	};
	Some(Mark {
		date: day.date,
		name,
		said,
	})
}

#[component]
pub fn Home() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	// The data's own day: another one that was just picked is still being read.
	let (date, day) = (data.date, &data.day);
	let weight = data.weight_on(date).map_or("Weight".to_owned(), |kg| {
		format!("{} {}", settings.weight(kg), settings.weight_unit())
	});
	let water = format!(
		"{} / {} {}",
		settings.water(day.water_ml()),
		settings.water(settings.water_goal()),
		settings.water_unit(),
	);
	let is_today = date == data.today;
	let minimum = settings.recommended_minimum_kcal();
	let low = is_today && data.goals.is_some_and(|goals| goals.kcal < minimum);
	rsx! {
		if !settings.hide_weight || !settings.hide_water {
			div { class: "food-chips",
				if !settings.hide_weight {
					button {
						class: "food-chip",
						r#type: "button",
						title: "Log weight",
						onclick: move |_| dialog.set(Some(Dialog::Weight(date))),
						span { class: "food-chip-accent", {icon(Icon::Scale, 18)} }
						"{weight}"
						span { class: "food-chip-muted", {icon(Icon::Pencil, 15)} }
					}
				}
				if !settings.hide_water {
					button {
						class: "food-chip",
						r#type: "button",
						title: "Log water",
						onclick: move |_| dialog.set(Some(Dialog::Water(date))),
						span { class: "food-chip-water", {icon(Icon::Drop, 18)} }
						"{water}"
						span { class: "food-chip-accent", {icon(Icon::Plus, 16)} }
					}
				}
			}
		}
		if is_today && let Some(fast) = data.fast.clone() {
			FastBanner { fast }
		}
		{dashboard(tracker, day, is_today, &settings)}
		{macros(day)}
		if low {
			div { class: "food-card food-warning", role: "note",
				strong { "This daily target is on the low side" }
				p { class: "hint",
					"Most adults shouldn't eat fewer than {settings.energy(minimum)} {settings.energy_unit()} a day for any length of time without medical guidance. Please consider speaking with a healthcare professional before sticking with a target this low."
				}
			}
		}
		{sections(tracker, date, day, &settings)}
		if !day.entries.is_empty() {
			Nutrients {}
		}
	}
}

/// "3h 12m left", or that it is over.
pub fn fast_left(fast: &Fast) -> String {
	match fast.left(clock::utc_now()) {
		Some(left) => format!("{} left", hours(left)),
		None => "complete".into(),
	}
}

/// "10h 59m", or "16h" for whole hours.
pub fn hours(time: chrono::Duration) -> String {
	let minutes = time.num_minutes();
	match (minutes / 60, minutes % 60) {
		(hours, 0) => format!("{hours}h"),
		(hours, minutes) => format!("{hours}h {minutes:02}m"),
	}
}

#[component]
fn FastBanner(fast: Fast) -> Element {
	let tracker = use_context::<Tracker>();
	let mut now = use_signal(|| 0u32);
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(20)).await;
			now += 1;
		}
	});
	let _ = now();
	rsx! {
		button {
			class: "food-fast-banner",
			r#type: "button",
			onclick: move |_| tracker.open(Screen::Fasting),
			{icon(Icon::Timer, 20)}
			"Fasting · {fast_left(&fast)}"
		}
	}
}

/// The day's energy: eaten, burned, and what is left of the goal.
fn dashboard(tracker: Tracker, day: &Day, is_today: bool, settings: &Settings) -> Element {
	let unit = settings.energy_unit();
	let eaten = day.eaten_kcal();
	let Some(goal) = day.goal_kcal() else {
		let when = if is_today { "today" } else { "on this day" };
		return rsx! {
			div { class: "food-card food-setup",
				strong { "Set your daily goal" }
				p { class: "hint",
					"A few questions about you give the energy and macros a day should bring. Until then, what you eat is only counted: {settings.energy(eaten)} {unit} {when}."
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Setup),
					"Set up"
				}
			}
		};
	};
	let left = goal - eaten;
	let over = left < 0.0;
	let shown = settings.energy(left.abs());
	let caption = if over {
		format!("{unit} too much")
	} else {
		format!("{unit} left")
	};
	let part = if goal > 0.0 { eaten / goal } else { 1.0 };
	rsx! {
		div { class: "food-card food-dashboard",
			div { class: "food-flow",
				span { class: "food-flow-icon", style: "--flow:var(--food-protein);", {icon(Icon::Down, 20)} }
				strong { "{settings.energy(eaten)}" }
				span { class: "hint", "supplied" }
			}
			Ring {
				part,
				size: 180,
				stroke: 16,
				color: if over { "var(--danger)" } else { "var(--accent)" },
				label: "{shown} {caption}",
				strong { class: "food-left", "{shown}" }
				span { class: "hint", "{caption}" }
			}
			if !settings.hide_activity {
				div { class: "food-flow food-flow-end",
					span { class: "food-flow-icon", style: "--flow:var(--food-carbs);", {icon(Icon::Flame, 20)} }
					strong { "{settings.energy(day.burned_kcal())}" }
					span { class: "hint", "burned" }
				}
			}
		}
	}
}

/// "95/86 g", or only what was eaten without a goal.
pub fn grams(eaten: f64, goal: Option<f64>) -> String {
	match goal {
		Some(goal) => format!("{eaten:.0}/{goal:.0} g"),
		None => format!("{eaten:.0} g"),
	}
}

fn macros(day: &Day) -> Element {
	rsx! {
		div { class: "food-macros",
			for nutrient in Nutrient::MACROS {
				{
					let (eaten, goal) = day.macro_progress(nutrient);
					rsx! {
						div { key: "{nutrient.key()}", class: "food-card food-macro",
							span { class: "food-macro-name",
								i { style: "background:{macro_color(nutrient)};" }
								"{nutrient.label()}"
							}
							{bar(goal.map_or(0.0, |goal| eaten / goal), &macro_color(nutrient))}
							strong { "{grams(eaten, goal)}" }
						}
					}
				}
			}
		}
	}
}

/// A day's activity and meals.
fn sections(tracker: Tracker, date: NaiveDate, day: &Day, settings: &Settings) -> Element {
	let shares = settings.meal_shares;
	rsx! {
		if !settings.hide_activity {
			section { class: "food-section", aria_label: "Activity",
				div { class: "food-section-head",
					{icon(Icon::Run, 24)}
					h3 { "Activity" }
				}
				for workout in &day.workouts {
					{workout_card(tracker, workout, settings)}
				}
				for workout in &day.recorded {
					{recorded_card(workout, settings)}
				}
				button {
					class: "food-add-row",
					r#type: "button",
					title: "Add activity",
					aria_label: "Add activity",
					onclick: move |_| {
						let mut target = tracker.target;
						target.write().date = date;
						tracker.open(Screen::Activities);
					},
					{icon(Icon::Plus, 20)}
				}
			}
		}
		for meal in Meal::ALL {
			if shares.of(meal) > 0 || day.entries.iter().any(|entry| entry.meal == meal) {
				{meal_section(tracker, date, day, meal, settings)}
			}
		}
	}
}

fn workout_card(tracker: Tracker, workout: &Workout, settings: &Settings) -> Element {
	let mut dialog = tracker.dialog;
	let opened = workout.clone();
	rsx! {
		button {
			key: "{workout.id}",
			class: "food-card food-entry",
			r#type: "button",
			onclick: move |_| dialog.set(Some(Dialog::Workout(opened.clone()))),
			span { class: "food-thumb", "aria-hidden": "true",
				span { class: "food-emoji", "{workout.kind().emoji()}" }
			}
			span { class: "food-entry-text",
				strong { "{workout.name}" }
				if workout.minutes > 0.0 {
					span { class: "hint", "{trimmed(workout.minutes, 0)} min" }
				}
			}
			span { class: "food-entry-value",
				"{settings.energy(workout.kcal)} {settings.energy_unit()}"
			}
		}
	}
}

/// A workout the Fitness Tracker has. It is changed there.
fn recorded_card(workout: &Workout, settings: &Settings) -> Element {
	rsx! {
		div {
			key: "{workout.id}",
			class: "food-card food-entry",
			span { class: "food-thumb", "aria-hidden": "true",
				span { class: "food-emoji", "{workout.kind().emoji()}" }
			}
			span { class: "food-entry-text",
				strong { "{workout.name}" }
				span { class: "hint", "{trimmed(workout.minutes, 0)} min · Fitness Tracker" }
			}
			span { class: "food-entry-value",
				"{settings.energy(workout.kcal)} {settings.energy_unit()}"
			}
		}
	}
}

fn meal_section(
	tracker: Tracker,
	date: NaiveDate,
	day: &Day,
	meal: Meal,
	settings: &Settings,
) -> Element {
	let mut dialog = tracker.dialog;
	let entries = day.meal(meal, (tracker.order)());
	let nutrients: Vec<_> = entries.iter().map(|entry| entry.nutrients()).collect();
	let total = |nutrient| {
		zenosyne_core::food::nutrients::total(&nutrients, nutrient)
			.value
			.unwrap_or(0.0)
	};
	let eaten = settings.energy(entries.iter().map(|entry| entry.kcal()).sum());
	let unit = settings.energy_unit();
	let energy = match day.goal_kcal() {
		Some(goal) => format!(
			"{eaten} / {} {unit}",
			settings.energy(settings.meal_shares.target(meal, goal))
		),
		None => format!("{eaten} {unit}"),
	};
	let split = Nutrient::MACROS
		.iter()
		.map(|nutrient| {
			let initial = nutrient.label().chars().next().unwrap_or_default();
			format!("{:.0} {}", total(*nutrient), initial.to_lowercase())
		})
		.collect::<Vec<_>>()
		.join("  ");
	let label = meal.label();
	rsx! {
		section { key: "{meal.slug()}", class: "food-section", aria_label: label,
			div { class: "food-section-head",
				span { class: "food-chip-icon", {icon(Icon::of(meal), 22)} }
				h3 { "{label}" }
				span { class: "food-section-total",
					span { "{energy}" }
					if !entries.is_empty() {
						span { "{split}" }
					}
				}
				if !entries.is_empty() {
					button {
						class: "food-round food-section-more",
						r#type: "button",
						title: "Sort, copy or delete {label}",
						aria_label: "Sort, copy or delete {label}",
						onclick: move |_| dialog.set(Some(Dialog::Meal(date, meal))),
						{icon(Icon::More, 20)}
					}
				}
			}
			for entry in entries {
				{entry_card(tracker, entry, settings)}
			}
			button {
				class: "food-add-row",
				r#type: "button",
				title: "Add to {label}",
				aria_label: "Add to {label}",
				onclick: move |_| tracker.add_to(date, meal),
				{icon(Icon::Plus, 20)}
			}
		}
	}
}

fn entry_card(tracker: Tracker, entry: &Entry, settings: &Settings) -> Element {
	let mut dialog = tracker.dialog;
	let opened = entry.clone();
	let energy = match entry.nutrients().kcal {
		Some(kcal) => format!("{} {}", settings.energy(kcal), settings.energy_unit()),
		None => "—".into(),
	};
	rsx! {
		button {
			key: "{entry.id}",
			class: "food-card food-entry",
			r#type: "button",
			onclick: move |_| dialog.set(Some(Dialog::Entry(Box::new(opened.clone())))),
			{thumb(&entry.food)}
			span { class: "food-entry-text",
				strong { "{entry.food.name}" }
				span { class: "hint",
					"{entry.amount_label()}"
					if !entry.food.brand.is_empty() { " · {entry.food.brand}" }
				}
			}
			span { class: "food-entry-value", "{energy}" }
		}
	}
}

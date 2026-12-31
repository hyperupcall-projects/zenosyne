// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Home: what is left of a day's goal, the macros, water, what was eaten and
//! every other nutrient.
//! After OpenNutriTracker's `features/home`.

use chrono::{Datelike, Duration, Months, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::clock;
use zenosyne_core::food::diary::{Fast, Rating};
use zenosyne_core::food::trends::Summary;
use zenosyne_core::food::water::GLASS_ML;
use zenosyne_core::food::{Day, Entry, Nutrient};
use zenosyne_core::units::Units;

use super::dialogs::Dialog;
use super::nutrients::Nutrients;
use super::widgets::{Icon, bar, icon, macro_color, row, thumb};
use super::{Screen, Tracker, energy};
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
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	let units = tracker.units();
	// The data's own day: another one that was just picked is still being read.
	let (date, day) = (data.date, &data.day);
	let is_today = date == data.today;
	let minimum = settings.recommended_minimum_kcal();
	let low = is_today && data.goals.is_some_and(|goals| goals.kcal < minimum);
	rsx! {
		if is_today && let Some(fast) = data.fast.clone() {
			FastBanner { fast }
		}
		if day.goals.is_some() {
			{energy::card(tracker, data, &settings)}
		} else {
			{setup(tracker, day, is_today)}
			section { class: "food-card food-dashboard", aria_label: "Macros and water",
				{macros(day)}
				{water(tracker, date, day)}
			}
		}
		if low {
			div { class: "food-card food-warning", role: "note",
				strong { "This daily target is on the low side" }
				p { class: "hint",
					"Most adults shouldn't eat fewer than {units.energy(minimum)} a day for any length of time without medical guidance. Please consider speaking with a healthcare professional before sticking with a target this low."
				}
			}
		}
		{food_section(tracker, date, day)}
		if !day.entries.is_empty() {
			Nutrients {}
		}
		// One that is running is at the top.
		if is_today && data.fast.is_none() {
			div { class: "food-card food-list",
				{row(Icon::Timer, "Fasting timer", "", move || tracker.open(Screen::Fasting))}
			}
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

/// The way to a goal, for a day that has none yet.
fn setup(tracker: Tracker, day: &Day, is_today: bool) -> Element {
	let units = tracker.units();
	let when = if is_today { "today" } else { "on this day" };
	rsx! {
		div { class: "food-card food-setup",
			strong { "Set your daily goal" }
			p { class: "hint",
				"A few questions about you give the energy and macros a day should bring. Until then, what you eat is only counted: {units.energy(day.eaten_kcal())} {when}."
			}
			button {
				class: "btn primary",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Setup),
				"Set up"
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

pub fn macros(day: &Day) -> Element {
	rsx! {
		div { class: "food-macros",
			for nutrient in Nutrient::MACROS {
				{
					let (eaten, goal) = day.macro_progress(nutrient);
					rsx! {
						div { key: "{nutrient.key()}", class: "food-macro",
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

/// What was drunk on a day, with a button for one more glass. The rest of it
/// opens the form for any other amount.
pub fn water(tracker: Tracker, date: NaiveDate, day: &Day) -> Element {
	let settings = tracker.settings();
	if settings.hide_water {
		return rsx! {};
	}
	let units = tracker.units();
	let unit = units.water_unit();
	let (drunk, goal) = (day.water_ml(), settings.water_goal());
	let glass = format!("{} {unit}", units.water(GLASS_ML));
	rsx! {
		div { class: "food-water",
			button {
				class: "food-water-open",
				r#type: "button",
				title: "Add another amount, or take one back",
				onclick: move |_| {
					tracker.start(Screen::Manual);
					tracker.draft.begin_water();
				},
				span { class: "food-water-text",
					span { class: "food-water-name", {icon(Icon::Drop, 18)} "Water" }
					span {
						strong { "{units.water(drunk)}" }
						" / {units.water(goal)} {unit}"
					}
				}
				{bar(drunk / goal, "var(--food-protein)")}
			}
			button {
				class: "btn small food-glass",
				r#type: "button",
				title: "Add a glass of water, {glass}",
				aria_label: "Add a glass of water, {glass}",
				onclick: move |_| tracker.drink_glass(date),
				{icon(Icon::Plus, 16)}
				"Glass"
			}
		}
	}
}

/// Everything eaten on a day, in the order it was. The button between the tabs
/// adds to it, so without anything in it there is nothing to show.
fn food_section(tracker: Tracker, date: NaiveDate, day: &Day) -> Element {
	let mut dialog = tracker.dialog;
	let units = tracker.units();
	let format = tracker.config.read().appearance.time_format;
	let entries = day.ordered((tracker.order)());
	if entries.is_empty() {
		return rsx! {};
	}
	rsx! {
		section { class: "food-section", aria_label: "Food",
			div { class: "food-section-head",
				span { class: "food-chip-icon", {icon(Icon::Dinner, 22)} }
				h3 { "Food" }
				button {
					class: "food-round food-section-more",
					r#type: "button",
					title: "Sort, copy or delete the day's food",
					aria_label: "Sort, copy or delete the day's food",
					onclick: move |_| dialog.set(Some(Dialog::Foods(date))),
					{icon(Icon::More, 20)}
				}
			}
			for entry in entries {
				{entry_card(tracker, entry, units, format)}
			}
		}
	}
}

fn entry_card(tracker: Tracker, entry: &Entry, units: Units, format: TimeFormat) -> Element {
	let mut dialog = tracker.dialog;
	let opened = entry.clone();
	let energy = match entry.nutrients().kcal {
		Some(kcal) => units.energy(kcal),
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
					"{time_format::clock(entry.time, format)} · {entry.amount_label()}"
					if !entry.food.brand.is_empty() { " · {entry.food.brand}" }
				}
			}
			span { class: "food-entry-value", "{energy}" }
		}
	}
}

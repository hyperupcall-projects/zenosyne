// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Any day, picked from its month, with its nutrients and meals.
//! After OpenNutriTracker's `features/diary`.

use chrono::{Datelike, Duration, Months, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::food::diary::{PanelLine, Rating, panel};
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::{Day, Nutrient};
use zenosyne_core::units::Units;

use super::home::{grams, sections};
use super::widgets::{Icon, Ring, bar, icon, macro_color, segments};
use super::{Data, Tracker};

#[component]
pub fn Diary() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	rsx! {
		{month(tracker, data)}
		h3 { class: "food-date", "{data.date.format(\"%A, %B %-d, %Y\")}" }
		{overview(&data.day, tracker.units())}
		if !data.day.entries.is_empty() {
			Nutrients {}
		}
		{sections(tracker, data.date, &data.day, &settings)}
	}
}

/// The month of the day in view, each day marked by how it went.
fn month(tracker: Tracker, data: &Data) -> Element {
	let mut day = tracker.day;
	let selected = day();
	let first_weekday = tracker.config.read().calendar.first_day_of_week;
	let weekdays = first_weekday.weekdays();
	let first = selected.with_day(1).unwrap_or(selected);
	let lead = weekdays
		.iter()
		.position(|weekday| *weekday == first.weekday())
		.unwrap_or(0) as i64;
	let last = first + Months::new(1) - Duration::days(1);
	let cells = (lead + last.signed_duration_since(first).num_days() + 1 + 6) / 7 * 7;
	let start = first - Duration::days(lead);
	let days = (0..cells).map(|offset| start + Duration::days(offset));
	let today = data.today;
	let turn = move |forward: bool| {
		let other = if forward {
			selected.checked_add_months(Months::new(1))
		} else {
			selected.checked_sub_months(Months::new(1))
		};
		move |_| {
			if let Some(other) = other {
				day.set(other);
			}
		}
	};
	let rating = |date: NaiveDate| {
		data.ratings
			.iter()
			.find(|(rated, _)| *rated == date)
			.map(|(_, rating)| *rating)
	};
	rsx! {
		div { class: "food-card food-month",
			div { class: "food-month-head",
				button {
					class: "food-round",
					r#type: "button",
					title: "Previous month",
					aria_label: "Previous month",
					onclick: turn(false),
					{icon(Icon::Previous, 20)}
				}
				strong { "{selected.format(\"%B %Y\")}" }
				button {
					class: "food-round",
					r#type: "button",
					title: "Next month",
					aria_label: "Next month",
					onclick: turn(true),
					{icon(Icon::Next, 20)}
				}
			}
			div { class: "food-month-grid",
				for name in first_weekday.short_labels() {
					span { key: "{name}", class: "food-weekday", "{name}" }
				}
				for date in days {
					{
						let (mark, said) = match rating(date) {
							Some(Rating::OnTrack) => ("on", ", on track"),
							Some(Rating::OffTrack) => ("off", ", off track"),
							None => ("", ""),
						};
						rsx! {
							button {
								key: "{date}",
								class: "food-day",
								r#type: "button",
								"data-outside": (date.month() != selected.month()).to_string(),
								"data-today": (date == today).to_string(),
								aria_pressed: (date == selected).to_string(),
								aria_label: "{date.format(\"%A, %B %-d\")}{said}",
								onclick: move |_| day.set(date),
								span { "{date.day()}" }
								i { "data-mark": mark }
							}
						}
					}
				}
			}
		}
	}
}

/// The day's energy and macros against its goals.
fn overview(day: &Day, units: Units) -> Element {
	let unit = units.energy_unit();
	let eaten = units.energy_value(day.eaten_kcal());
	let energy = match day.goal_kcal() {
		Some(goal) => format!("{eaten}/{} {unit}", units.energy_value(goal)),
		None => format!("{eaten} {unit}"),
	};
	let rating = match day.rating() {
		Some(Rating::OnTrack) => "on",
		Some(Rating::OffTrack) => "off",
		None => "",
	};
	rsx! {
		div { class: "food-card food-overview",
			strong { class: "food-energy", "data-mark": rating, "{energy}" }
			div { class: "food-overview-macros",
				for nutrient in Nutrient::MACROS {
					{
						let (eaten, goal) = day.macro_progress(nutrient);
						rsx! {
							div { key: "{nutrient.key()}",
								Ring {
									part: goal.map_or(0.0, |goal| eaten / goal),
									size: 32,
									stroke: 6,
									color: macro_color(nutrient),
								}
								span {
									strong { "{grams(eaten, goal)}" }
									span { class: "hint", "{nutrient.label()}" }
								}
							}
						}
					}
				}
			}
		}
	}
}

/// The nutrients beside the macros, for the day or as the week's average.
#[component]
fn Nutrients() -> Element {
	let tracker = use_context::<Tracker>();
	let mut open = use_signal(|| false);
	let mut weekly = use_signal(|| false);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let targets = tracker.settings().targets(data.today);
	let days: Vec<&Day> = if weekly() {
		data.week.iter().collect()
	} else {
		vec![&data.day]
	};
	let lines = panel(&days, &targets);
	let partial = lines.iter().any(|line| line.total.partial);
	rsx! {
		div { class: "food-card food-nutrients",
			button {
				class: "food-fold",
				r#type: "button",
				aria_expanded: open().to_string(),
				onclick: move |_| open.toggle(),
				strong { if weekly() { "Average of the last 7 days" } else { "The day's nutrients" } }
				{icon(Icon::Expand, 20)}
			}
			if open() {
				{segments(
					"Nutrients of",
					[(false, "Day"), (true, "Week")],
					Some(weekly()),
					move |choice| weekly.set(choice),
				)}
				for line in &lines {
					{nutrient_line(line)}
				}
				if partial {
					p { class: "hint",
						"≥ marks a nutrient that some of the foods say nothing about, so there was at least this much."
					}
				}
				p { class: "hint",
					"The references are the IOM Dietary Reference Intakes for adults, by age and gender. They're a point of reference, not a target — your own needs may differ."
				}
			}
		}
	}
}

fn nutrient_line(line: &PanelLine) -> Element {
	let nutrient = line.target.nutrient;
	let decimals = |value: f64| if value < 10.0 { 1 } else { 0 };
	let amount = match line.total.value {
		Some(value) => format!(
			"{}{} / {} {}",
			if line.total.partial { "≥" } else { "" },
			trimmed(value, decimals(value)),
			trimmed(line.target.amount, decimals(line.target.amount)),
			nutrient.unit(),
		),
		None => "not stated".into(),
	};
	let part = line.part();
	let color = match (line.target.limit, part) {
		(true, part) if part > 1.0 => "var(--danger)",
		(true, part) if part >= 0.8 => "var(--warning)",
		(false, part) if part < 1.0 => "var(--warning)",
		_ => "var(--success)",
	};
	rsx! {
		div { key: "{nutrient.key()}", class: "food-nutrient",
			span { "{nutrient.label()}" }
			span { class: "food-nutrient-amount",
				if line.target.limit {
					em { if line.is_excess() { "over the limit" } else { "limit" } }
				}
				strong { "{amount}" }
			}
			{bar(part, color)}
		}
	}
}

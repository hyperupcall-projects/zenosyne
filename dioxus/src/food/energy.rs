// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! A day's energy: how much is left as a bar, what a day takes with how that
//! is worked out, and everything that went into one day.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::food::profile::{Breakdown, Equation, Estimate};
use zenosyne_core::food::{Day, Entry, Settings};
use zenosyne_core::units::{EnergyUnit, Units, trimmed};

use super::dialogs::Dialog;
use super::widgets::Dialog as Sheet;
use super::{Data, Screen, Tracker};
use crate::fitness::parts::day_title;

/// 12,345, or −12,345.
fn grouped(value: i64) -> String {
	match value {
		..0 => format!("−{}", grouped(-value)),
		0..1000 => value.to_string(),
		_ => format!("{},{:03}", grouped(value / 1000), value % 1000),
	}
}

/// An energy without its unit.
fn count(kcal: f64, units: Units) -> String {
	grouped(units.energy_value(kcal))
}

/// An energy such as `1,460 kcal`.
fn amount(kcal: f64, units: Units) -> String {
	format!("{} {}", count(kcal, units), units.energy_unit())
}

/// What is added or taken off, with its sign.
fn change(kcal: f64, units: Units) -> String {
	let sign = if units.energy_value(kcal) > 0 {
		"+"
	} else {
		""
	};
	format!("{sign}{}", amount(kcal, units))
}

/// Where the parts of the bar end, in percent of its width.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Parts {
	/// What was eaten within the budget.
	eaten: f64,
	/// The goal before workouts, unless it is the whole budget.
	marker: Option<f64>,
}

/// The bar is as wide as the budget, or as what was eaten when that is more.
fn parts(eaten: f64, goal: f64, budget: f64) -> Parts {
	let whole = budget.max(eaten);
	let percent = |value: f64| {
		if whole > 0.0 {
			(value / whole * 100.0).clamp(0.0, 100.0)
		} else {
			0.0
		}
	};
	Parts {
		eaten: percent(eaten.min(budget)),
		marker: (percent(goal) < 99.5).then(|| percent(goal)),
	}
}

/// How the goal of a day comes about.
#[derive(Debug, Clone, PartialEq)]
struct Origin {
	estimate: Estimate,
	steps: Breakdown,
	/// Whether it gives the goal the day has. A day keeps its goal when the
	/// profile changes.
	fits: bool,
}

/// Goes by the weight and age that give the day's goal, today's or the day's.
fn origin(settings: &Settings, data: &Data, date: NaiveDate, day: &Day) -> Option<Origin> {
	let goal = day.goals?.kcal;
	let with = |weight: Option<f64>, date| {
		let weight = weight?;
		let steps = settings.breakdown(weight, date)?;
		Some(Origin {
			estimate: settings.estimate(weight, date)?,
			steps,
			fits: (steps.total() - goal).abs() < 1.0,
		})
	};
	let then = with(data.weight_on(date), date);
	let now = with(data.weight_kg(), data.today);
	match (then, now) {
		(Some(then), Some(now)) => Some(if now.fits && !then.fits { now } else { then }),
		(then, now) => then.or(now),
	}
}

/// "753.07 − 10.83 × 30 years + 6.5 × 180 cm + 14.1 × 80 kg".
fn formula(estimate: &Estimate, equation: &Equation) -> String {
	let term = |factor: f64, of: String| {
		let sign = if factor < 0.0 { "−" } else { "+" };
		format!(" {sign} {} × {of}", trimmed(factor.abs(), 2))
	};
	let start = trimmed(equation.start.abs(), 2);
	let mut text = if equation.start < 0.0 {
		format!("−{start}")
	} else {
		start
	};
	text += &term(equation.age, format!("{} years", estimate.age));
	text += &term(
		equation.height,
		format!("{} cm", trimmed(estimate.height_cm, 1)),
	);
	text += &term(
		equation.weight,
		format!("{} kg", trimmed(estimate.weight_kg, 1)),
	);
	if equation.growth > 0.0 {
		text += &format!(" + {} for growing", trimmed(equation.growth, 0));
	}
	text
}

/// What is left of the day, and at the bottom what a day takes.
pub fn card(tracker: Tracker, data: &Data, settings: &Settings) -> Element {
	let mut dialog = tracker.dialog;
	let units = tracker.units();
	let (date, day) = (data.date, &data.day);
	let (Some(goals), Some(budget)) = (day.goals, day.goal_kcal()) else {
		return rsx! {};
	};
	let eaten = day.eaten_kcal();
	let burned = day.burned_kcal();
	let left = budget - eaten;
	let what = match units.energy {
		EnergyUnit::Kilocalories => "Calories",
		EnergyUnit::Kilojoules => "Kilojoules",
	};
	let Parts {
		eaten: filled,
		marker,
	} = parts(eaten, goals.kcal, budget);
	let shows_workouts = !settings.hide_activity;
	rsx! {
		section { class: "food-card food-dashboard", aria_label: "Energy",
			div {
				strong { class: "food-left", "{count(left.abs(), units)}" }
				p { class: "hint",
					if left < 0.0 { "{what} over" } else { "{what} left" }
				}
			}
			div {
				class: "food-budget",
				"data-over": (left < 0.0).to_string(),
				"aria-hidden": "true",
				div { class: "food-budget-track",
					i { class: "food-budget-part", style: "width:{filled:.1}%;" }
				}
				if let Some(marker) = marker.filter(|_| shows_workouts) {
					i { class: "food-budget-marker", style: "left:{marker:.1}%;" }
				}
			}
			div { class: "food-budget-key",
				span {
					i { "aria-hidden": "true" }
					strong { "{count(eaten, units)}" }
					" eaten"
				}
				if shows_workouts {
					span { "data-burned": "true",
						i { "aria-hidden": "true" }
						strong { "{count(burned, units)}" }
						" burned"
					}
				}
			}
			p { class: "food-budget-goal",
				if shows_workouts {
					if marker.is_some() { "Daily goal marker " } else { "Daily goal " }
					strong { "{count(goals.kcal, units)}" }
					if burned > 0.0 {
						" · Adjusted budget "
						strong { "{count(budget, units)}" }
					}
				} else {
					"Daily budget "
					strong { "{count(budget, units)}" }
				}
			}
			div { class: "food-info",
				if let Some(origin) = origin(settings, data, date, day) {
					{maintenance(&origin.estimate, units)}
					if shows_workouts {
						{used(origin.estimate.kcal(), burned, date == data.today, units)}
					}
				}
				button {
					class: "btn food-wide",
					r#type: "button",
					onclick: move |_| dialog.set(Some(Dialog::Energy(date))),
					"See this day’s breakdown"
				}
			}
		}
	}
}

/// One number of the info box: what it is and how it is worked out.
fn explained(name: &str, value: String, text: &str, sums: Vec<String>) -> Element {
	rsx! {
		div { class: "food-info-part",
			div { class: "food-info-head",
				strong { "{name}" }
				strong { "{value}" }
			}
			p { class: "hint", "{text}" }
			for sum in sums {
				p { key: "{sum}", class: "food-sum", "{sum}" }
			}
		}
	}
}

fn maintenance(estimate: &Estimate, units: Units) -> Element {
	let several = estimate.equations.len() > 1;
	let mut sums: Vec<String> = estimate
		.equations
		.iter()
		.map(|(name, equation)| {
			let sum = format!(
				"{} = {} kcal",
				formula(estimate, equation),
				grouped(estimate.by(equation).round() as i64)
			);
			if several {
				format!("{name}: {sum}")
			} else {
				sum
			}
		})
		.collect();
	if several {
		sums.push(format!(
			"The mean of both = {} kcal",
			grouped(estimate.kcal().round() as i64)
		));
	}
	explained(
		"Maintenance calories",
		amount(estimate.kcal(), units),
		"Your Estimated Energy Requirement (EER): what keeps your weight steady on a usual day, without workouts.",
		sums,
	)
}

fn used(maintenance: f64, burned: f64, is_today: bool, units: Units) -> Element {
	let text = if is_today {
		"Total daily energy expenditure (TDEE): all the energy today takes, with the workouts recorded so far."
	} else {
		"Total daily energy expenditure (TDEE): all the energy this day took, with its workouts."
	};
	explained(
		"Total daily energy",
		amount(maintenance + burned, units),
		text,
		vec![format!(
			"{} maintenance + {} burned = {}",
			count(maintenance, units),
			count(burned, units),
			amount(maintenance + burned, units)
		)],
	)
}

fn line(name: &str, value: &str, is_sum: bool) -> Element {
	rsx! {
		tr { class: if is_sum { "food-table-sum" },
			th { scope: "row", "{name}" }
			td { "{value}" }
		}
	}
}

/// Everything that went into one day's energy.
#[component]
pub fn DayEnergy(date: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let units = tracker.units();
	let settings = tracker.settings();
	let data = tracker.data.read();
	let day = data.as_ref().map(|data| {
		if data.date == date {
			&data.day
		} else {
			&data.now
		}
	});
	let (Some(data), Some(day)) = (data.as_ref(), day) else {
		return rsx! {};
	};
	let title = format!("Energy, {}", day_title(date, data.today));
	let (Some(goals), Some(budget)) = (day.goals, day.goal_kcal()) else {
		return rsx! {
			Sheet { title, on_close: move |()| dialog.set(None),
				p { "There is no goal yet." }
				button {
					class: "btn primary food-wide",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Setup),
					"Set up"
				}
			}
		};
	};
	let origin = origin(&settings, data, date, day);
	let eaten = day.eaten_kcal();
	let burned = day.burned_kcal();
	let left = budget - eaten;
	let mut foods: Vec<&Entry> = day.entries.iter().collect();
	foods.sort_by(|a, b| b.kcal().total_cmp(&a.kcal()));
	rsx! {
		Sheet { title, on_close: move |()| dialog.set(None),
			h3 { class: "food-group", "Budget" }
			table { class: "food-table",
				tbody {
					if let Some(Origin { steps, fits: true, .. }) = &origin {
						{line("Maintenance (EER)", &amount(steps.expenditure, units), false)}
						{line(settings.goal.label(), &change(steps.weight, units), false)}
						{line("Daily adjustment", &change(steps.adjustment, units), false)}
					}
					{line("Daily goal", &amount(goals.kcal, units), true)}
					{line("Burned in workouts", &change(burned, units), false)}
					{line("Adjusted budget", &amount(budget, units), true)}
					{line("Eaten", &change(-eaten, units), false)}
					{line(if left < 0.0 { "Over" } else { "Left" }, &amount(left.abs(), units), true)}
				}
			}
			if origin.as_ref().is_some_and(|origin| !origin.fits) {
				p { class: "hint",
					"This day keeps the goal it was given. Your profile, weight or the equation changed since, so what is worked out below does not lead to it."
				}
			}
			h3 { class: "food-group", "Eaten" }
			if foods.is_empty() {
				p { class: "hint", "Nothing is logged on this day." }
			} else {
				table { class: "food-table",
					tbody {
						for entry in foods {
							{line(&entry.food.name, &amount(entry.kcal(), units), false)}
						}
						{line("In all", &amount(eaten, units), true)}
					}
				}
			}
			h3 { class: "food-group", "Burned" }
			if day.workouts.is_empty() {
				p { class: "hint", "No workouts are recorded on this day." }
			} else {
				table { class: "food-table",
					tbody {
						for workout in &day.workouts {
							{line(
								&format!("{}, {:.0} min", workout.name, workout.minutes),
								&amount(workout.kcal, units),
								false,
							)}
						}
						{line("In all", &amount(burned, units), true)}
					}
				}
			}
			if let Some(Origin { estimate, .. }) = &origin {
				h3 { class: "food-group", "Maintenance (EER), step by step" }
				p { class: "hint", "Activity level: {settings.activity.label()}. The equation counts in kcal, cm and kg." }
				for (name, equation) in &estimate.equations {
					{steps(name, estimate, equation)}
				}
				if estimate.equations.len() > 1 {
					p { class: "food-sum", "The mean of both = {grouped(estimate.kcal().round() as i64)} kcal" }
				}
				h3 { class: "food-group", "Total daily energy (TDEE)" }
				table { class: "food-table",
					tbody {
						{line("Maintenance (EER)", &amount(estimate.kcal(), units), false)}
						{line("Burned in workouts", &change(burned, units), false)}
						{line("TDEE", &amount(estimate.kcal() + burned, units), true)}
					}
				}
			}
			p { class: "hint",
				"The equations are those of the 2023 Dietary Reference Intakes for Energy, by the National Academies. They describe groups of people, so your own need can differ. The goal is a starting point, not medical advice."
			}
		}
	}
}

/// A number of an equation to its last decimal, so that the parts add up.
fn exact(kcal: f64, is_change: bool) -> String {
	let sign = match kcal {
		..0.0 => "−",
		_ if is_change => "+",
		_ => "",
	};
	format!("{sign}{} kcal", trimmed(kcal.abs(), 2))
}

/// What each part of the equation comes to.
fn steps(name: &str, estimate: &Estimate, equation: &Equation) -> Element {
	let part = |label: &str, factor: f64, by: f64, unit: &str| {
		line(
			&format!(
				"{label}: {} × {} {unit}",
				trimmed(factor, 2).replace('-', "−"),
				trimmed(by, 1)
			),
			&exact(factor * by, true),
			false,
		)
	};
	rsx! {
		table { key: "{name}", class: "food-table", aria_label: "{name} equation",
			tbody {
				{line(&format!("{name} equation, start"), &exact(equation.start, false), false)}
				{part("Age", equation.age, estimate.age as f64, "years")}
				{part("Height", equation.height, estimate.height_cm, "cm")}
				{part("Weight", equation.weight, estimate.weight_kg, "kg")}
				if equation.growth > 0.0 {
					{line("Growing", &exact(equation.growth, true), false)}
				}
				{line("EER", &exact(estimate.by(equation), false), true)}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_bar_is_as_wide_as_the_budget() {
		let Parts { eaten, marker } = parts(1460.0, 2000.0, 2340.0);
		assert!((eaten - 62.4).abs() < 0.1, "{eaten}");
		assert!((marker.unwrap() - 85.5).abs() < 0.1, "{marker:?}");
		// Without workouts the goal is the end of the bar.
		assert_eq!(parts(1460.0, 2000.0, 2000.0).marker, None);
		assert_eq!(parts(0.0, 0.0, 0.0).eaten, 0.0);
	}

	#[test]
	fn eating_more_than_the_budget_leaves_the_rest_of_the_bar_over() {
		let Parts { eaten, marker } = parts(3000.0, 2000.0, 2400.0);
		assert_eq!(eaten, 80.0);
		assert!((marker.unwrap() - 66.7).abs() < 0.1);
	}

	#[test]
	fn numbers_have_their_thousands_apart_and_their_sign() {
		assert_eq!(grouped(880), "880");
		assert_eq!(grouped(1_234_005), "1,234,005");
		assert_eq!(grouped(-1460), "−1,460");
		assert_eq!(change(340.0, Units::default()), "+340 kcal");
		assert_eq!(change(-500.0, Units::default()), "−500 kcal");
		assert_eq!(change(0.0, Units::default()), "0 kcal");
		assert_eq!(exact(-346.56, true), "−346.56 kcal");
		assert_eq!(exact(1494.0, true), "+1494 kcal");
		assert_eq!(exact(581.47, false), "581.47 kcal");
	}

	#[test]
	fn the_formula_reads_as_it_is_worked_out() {
		let equation = Equation {
			start: -517.88,
			age: -10.83,
			height: 15.61,
			weight: 19.11,
			growth: 0.0,
		};
		let estimate = Estimate {
			age: 30,
			height_cm: 180.0,
			weight_kg: 80.5,
			equations: vec![("Male", equation)],
		};
		assert_eq!(
			formula(&estimate, &equation),
			"−517.88 − 10.83 × 30 years + 15.61 × 180 cm + 19.11 × 80.5 kg"
		);
	}
}

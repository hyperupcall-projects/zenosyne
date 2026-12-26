// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! A day's energy: how much is left as a bar, what a day takes with how that
//! is worked out, and everything that went into one day.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::food::methods::{Body, Equation, Estimate, Method, RECORD_DAYS, Workouts};
use zenosyne_core::food::profile::Breakdown;
use zenosyne_core::food::{Day, Entry, Goals, Settings};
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
pub fn count(kcal: f64, units: Units) -> String {
	grouped(units.energy_value(kcal))
}

/// An energy such as `1,460 kcal`.
pub fn amount(kcal: f64, units: Units) -> String {
	format!("{} {}", count(kcal, units), units.energy_unit())
}

/// What is added or taken off, with its sign.
pub fn change(kcal: f64, units: Units) -> String {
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
	goals: Goals,
	/// Whether it gives the goal the day has. A day keeps its goal when the
	/// profile changes.
	fits: bool,
}

/// Goes by the weight and age that give the day's goal, today's or the day's.
fn origin(settings: &Settings, data: &Data, date: NaiveDate, day: &Day) -> Option<Origin> {
	let goal = day.goals?;
	let with = |body: Option<Body>, date| {
		let body = body?;
		let goals = settings.goals(body, date)?;
		Some(Origin {
			estimate: settings.estimate(body, date)?,
			steps: settings.breakdown(body, date)?,
			goals,
			fits: (goals.kcal - goal.kcal).abs() < 1.0 && goals.workouts == goal.workouts,
		})
	};
	let now = with(data.body, data.today);
	let then = if date == data.date {
		with(data.then, date)
	} else {
		None
	};
	match (then, now) {
		(Some(then), Some(now)) => Some(if now.fits && !then.fits { now } else { then }),
		(then, now) => then.or(now),
	}
}

/// "581.47 − 10.83 × 32 years + 8.3 × 180 cm + 14.94 × 80 kg", or with what
/// that is multiplied by.
fn formula(estimate: &Estimate, equation: &Equation) -> String {
	let term = |factor: f64, of: String| {
		let sign = if factor < 0.0 { "−" } else { "+" };
		if factor == 0.0 {
			String::new()
		} else {
			format!(" {sign} {} × {of}", trimmed(factor.abs(), 3))
		}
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
	if equation.activity != 1.0 {
		text = format!("({text}) × {} for activity", trimmed(equation.activity, 3));
	}
	if equation.growth > 0.0 {
		text += &format!(" + {} for growing", trimmed(equation.growth, 0));
	}
	text
}

/// The calculation of a usual day in a line or a few.
pub fn sums(estimate: &Estimate, units: Units) -> Vec<String> {
	let whole = |kcal: f64| grouped(kcal.round() as i64);
	if estimate.method == Method::Records {
		let records = &estimate.records;
		let stored = records.stored();
		let mut sum = format!("{} eaten", count(records.eaten, units));
		if stored < 0.0 {
			sum += &format!(" + {} from lost weight", count(-stored, units));
		} else {
			sum += &format!(" − {} stored as weight", count(stored, units));
		}
		if estimate.workouts == Workouts::Add {
			sum += &format!(" − {} burned in workouts", count(records.burned, units));
		}
		return vec![format!("{sum} = {} a day", amount(estimate.kcal(), units))];
	}
	let several = estimate.equations.len() > 1;
	let mut sums: Vec<String> = estimate
		.equations
		.iter()
		.map(|(name, equation)| {
			let sum = format!(
				"{} = {} kcal",
				formula(estimate, equation),
				whole(estimate.by(equation))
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
			whole(estimate.kcal())
		));
	}
	sums
}

/// What the energy of a usual day is called.
fn maintenance_name(method: Method) -> &'static str {
	match method {
		Method::Dri => "Maintenance (EER)",
		_ => "Maintenance",
	}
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
					if goals.added(burned) > 0.0 {
						" · Adjusted budget "
						strong { "{count(budget, units)}" }
					} else if burned > 0.0 {
						" · workouts are in it already"
					}
				} else {
					"Daily budget "
					strong { "{count(budget, units)}" }
				}
			}
			div { class: "food-info",
				if let Some(origin) = origin(settings, data, date, day) {
					{maintenance(&origin.estimate, settings, units)}
					if shows_workouts {
						{used(origin.estimate.kcal(), &origin.goals, burned, date == data.today, units)}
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

fn maintenance(estimate: &Estimate, settings: &Settings, units: Units) -> Element {
	let what = match estimate.method {
		Method::Dri => {
			"Your Estimated Energy Requirement (EER): what keeps your weight steady on a usual day"
		}
		_ => "What keeps your weight steady on a usual day",
	};
	let workouts = match settings.workouts {
		Workouts::Add => "without workouts",
		Workouts::Extra | Workouts::Included => "with your usual activity in it",
	};
	let mut text = format!("{what}, {workouts}. Method: {}.", estimate.method.label());
	if estimate.method != settings.method {
		text += &format!(" “{}” cannot be used yet.", settings.method.label());
	}
	explained(
		"Maintenance calories",
		amount(estimate.kcal(), units),
		&text,
		sums(estimate, units),
	)
}

fn used(maintenance: f64, goals: &Goals, burned: f64, is_today: bool, units: Units) -> Element {
	let text = match (goals.workouts, is_today) {
		(Workouts::Included, _) => {
			"Total daily energy expenditure (TDEE): all the energy a day takes. Your maintenance calories have your usual workouts in them, so nothing is added."
		}
		(_, true) => {
			"Total daily energy expenditure (TDEE): all the energy today takes, with the workouts recorded so far."
		}
		(_, false) => {
			"Total daily energy expenditure (TDEE): all the energy this day took, with its workouts."
		}
	};
	let added = goals.added(burned);
	let mut sums = Vec::new();
	if goals.workouts == Workouts::Extra && burned > 0.0 {
		sums.push(format!(
			"{} burned, of which {} is in your maintenance already",
			count(burned, units),
			count(burned - added, units)
		));
	}
	if goals.workouts != Workouts::Included {
		sums.push(format!(
			"{} maintenance + {} {} = {}",
			count(maintenance, units),
			count(added, units),
			if goals.workouts == Workouts::Add {
				"burned"
			} else {
				"extra"
			},
			amount(maintenance + added, units)
		));
	}
	explained(
		"Total daily energy",
		amount(maintenance + added, units),
		text,
		sums,
	)
}

pub fn line(name: &str, value: &str, is_sum: bool) -> Element {
	rsx! {
		tr { class: if is_sum { "food-table-sum" },
			th { scope: "row", "{name}" }
			td { "{value}" }
		}
	}
}

/// What the workouts of a day burned, and how much of it is not added.
fn burned_lines(goals: &Goals, burned: f64, units: Units) -> Element {
	let added = goals.added(burned);
	rsx! {
		{line("Burned in workouts", &change(burned, units), false)}
		if added < burned {
			{line("Already in maintenance", &change(added - burned, units), false)}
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
					if let Some(Origin { estimate, steps, fits: true, .. }) = &origin {
						{line(maintenance_name(estimate.method), &amount(steps.expenditure, units), false)}
						{line(settings.goal.label(), &change(steps.weight, units), false)}
						{line("Daily adjustment", &change(steps.adjustment, units), false)}
					}
					{line("Daily goal", &amount(goals.kcal, units), true)}
					{burned_lines(&goals, burned, units)}
					{line("Adjusted budget", &amount(budget, units), true)}
					{line("Eaten", &change(-eaten, units), false)}
					{line(if left < 0.0 { "Over" } else { "Left" }, &amount(left.abs(), units), true)}
				}
			}
			if origin.as_ref().is_some_and(|origin| !origin.fits) {
				p { class: "hint",
					"This day keeps the goal it was given. Your profile, records or the calculation changed since, so what is worked out below does not lead to it."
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
			if let Some(Origin { estimate, goals, .. }) = &origin {
				h3 { class: "food-group", "{maintenance_name(estimate.method)}, step by step" }
				if estimate.method == Method::Records {
					p { class: "hint", "Method: {estimate.method.label()}, from the {RECORD_DAYS} days before." }
					{record_steps(estimate, units)}
				} else {
					p { class: "hint", "Method: {estimate.method.label()}. Activity level: {settings.activity.label()}. The equation counts in kcal, cm and kg." }
				}
				for (name, equation) in &estimate.equations {
					{steps(name, estimate, equation)}
				}
				if estimate.equations.len() > 1 {
					p { class: "food-sum", "The mean of both = {grouped(estimate.kcal().round() as i64)} kcal" }
				}
				h3 { class: "food-group", "Total daily energy (TDEE)" }
				table { class: "food-table",
					tbody {
						{line(maintenance_name(estimate.method), &amount(estimate.kcal(), units), false)}
						{burned_lines(goals, burned, units)}
						{line("TDEE", &amount(estimate.kcal() + goals.added(burned), units), true)}
					}
				}
			}
			p { class: "hint",
				"Equations describe groups of people, so your own need can differ. The goal is a starting point, not medical advice."
			}
			button {
				class: "btn food-wide",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Calculation),
				"Choose how this is calculated"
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
				trimmed(factor, 3).replace('-', "−"),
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
				if equation.age != 0.0 {
					{part("Age", equation.age, estimate.age as f64, "years")}
				}
				if equation.height != 0.0 {
					{part("Height", equation.height, estimate.height_cm, "cm")}
				}
				{part("Weight", equation.weight, estimate.weight_kg, "kg")}
				if equation.activity != 1.0 {
					{line("At rest", &exact(estimate.sum(equation), false), true)}
					{line(
						&format!("Activity: × {}", trimmed(equation.activity, 3)),
						&exact(estimate.sum(equation) * (equation.activity - 1.0), true),
						false,
					)}
				}
				if equation.growth > 0.0 {
					{line("Growing", &exact(equation.growth, true), false)}
				}
				{line(
					if estimate.method == Method::Dri { "EER" } else { "A usual day" },
					&exact(estimate.by(equation), false),
					true,
				)}
			}
		}
	}
}

/// How the records of the weeks before give a usual day.
fn record_steps(estimate: &Estimate, units: Units) -> Element {
	let records = &estimate.records;
	let stored = records.stored();
	rsx! {
		table { class: "food-table",
			tbody {
				{line(
					&format!("Eaten a day, over {} logged days", records.logged),
					&amount(records.eaten, units),
					false,
				)}
				{line(
					&format!(
						"{} {} {} a week, over {} weights",
						if stored < 0.0 { "Lost" } else { "Gained" },
						units.weight(records.gained_kg.abs() * 7.0),
						units.weight_unit(),
						records.weighings,
					),
					&change(-stored, units),
					false,
				)}
				if estimate.workouts == Workouts::Add {
					{line("Burned in workouts a day", &change(-records.burned, units), false)}
				}
				{line("A usual day", &amount(estimate.kcal(), units), true)}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use zenosyne_core::food::methods::Records;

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
			..Equation::default()
		};
		let mut estimate = Estimate {
			method: Method::Dri,
			workouts: Workouts::Add,
			age: 30,
			height_cm: 180.0,
			weight_kg: 80.5,
			equations: vec![("Male", equation)],
			records: Records::default(),
		};
		assert_eq!(
			formula(&estimate, &equation),
			"−517.88 − 10.83 × 30 years + 15.61 × 180 cm + 19.11 × 80.5 kg"
		);
		let at_rest = Equation {
			start: 873.1,
			weight: 11.472,
			activity: 1.55,
			..Equation::default()
		};
		assert_eq!(
			formula(&estimate, &at_rest),
			"(873.1 + 11.472 × 80.5 kg) × 1.55 for activity"
		);
		estimate.method = Method::Records;
		estimate.records = Records {
			eaten: 2400.0,
			burned: 200.0,
			gained_kg: -0.05,
			..Records::default()
		};
		assert_eq!(
			sums(&estimate, Units::default()),
			["2,400 eaten + 385 from lost weight − 200 burned in workouts = 2,585 kcal a day"]
		);
	}
}

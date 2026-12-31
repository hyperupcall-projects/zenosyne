// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Energy, macros, water and weight over time. After OpenNutriTracker's
//! `features/trends`.
//!
//! Every chart is drawn like the ones of Screen time: hairline gridlines, a
//! tap that picks a day and reads it out, and its numbers in a table too.

use chrono::{Datelike, Duration, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::trends::{Projection, Summary, moving_average, projection, streaks};
use zenosyne_core::food::{Goals, Nutrient, Weight};
use zenosyne_core::units::Units;

use super::dialogs::Dialog;
use super::home::grams;
use super::widgets::{Icon, bar, empty, icon, macro_color, row, segments};
use super::{Tracker, worker, you};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
	Week,
	Month,
	Quarter,
	All,
}

impl Range {
	const ALL: [(Self, &'static str); 4] = [
		(Self::Week, "7d"),
		(Self::Month, "30d"),
		(Self::Quarter, "90d"),
		(Self::All, "All"),
	];

	fn start(self, today: NaiveDate, first: Option<NaiveDate>) -> NaiveDate {
		let days = match self {
			Self::Week => 6,
			Self::Month => 29,
			Self::Quarter => 89,
			Self::All => {
				return first.unwrap_or(today).min(today - Duration::days(6));
			}
		};
		today - Duration::days(days)
	}
}

/// The most points a chart shows one by one; more are averaged by the week.
const MAX_POINTS: usize = 100;

#[component]
pub fn Trends() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut error = tracker.error;
	let mut range = use_signal(|| Range::Month);
	// Every day there is, which the streaks need, and the charts pick from.
	let mut days = use_signal(|| None::<Vec<Summary>>);
	use_resource(move || {
		// Read again whenever the page's own data was.
		let wanted = tracker
			.data
			.read()
			.as_ref()
			.map(|data| (data.today, data.goals));
		let store = tracker.store.peek().clone();
		async move {
			let Some((today, goals)) = wanted else {
				return;
			};
			match worker(move || all_days(&store, today, goals)).await {
				Ok(loaded) => days.set(Some(loaded)),
				Err(message) => error.set(Some(message)),
			}
		}
	});
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let all = days.read();
	let Some(all) = all.as_ref() else {
		return rsx! {
			p { class: "hint", role: "status", "Loading…" }
		};
	};
	let settings = tracker.settings();
	let units = tracker.units();
	let today = data.today;
	let start = range().start(today, all.first().map(|day| day.date));
	let shown: Vec<Summary> = all
		.iter()
		.filter(|day| day.date >= start)
		.copied()
		.collect();
	rsx! {
		{streak_card(all, today)}
		{segments("Range", Range::ALL, Some(range()), move |choice| range.set(choice))}
		{energy(&shown, units)}
		{averages(&shown)}
		if !settings.hide_water {
			{water(&shown, settings.water_goal(), units)}
		}
		if !settings.hide_weight {
			section { class: "food-card food-trend",
				div { class: "food-trend-head",
					h3 { "Weight" }
					button {
						class: "food-round",
						r#type: "button",
						title: "Log weight",
						aria_label: "Log weight",
						onclick: move |_| dialog.set(Some(Dialog::Weight(today))),
						{icon(Icon::Plus, 20)}
					}
				}
				{weight(&data.weights, start, settings.target_weight_kg, units)}
				{you::body(settings.height_cm, data.weight_kg(), units)}
				if !data.weights.is_empty() {
					{row(
						Icon::Calendar,
						"Weight history",
						&format!(
							"{} {}",
							data.weights.len(),
							if data.weights.len() == 1 { "entry" } else { "entries" },
						),
						move || dialog.set(Some(Dialog::Profile(you::Field::Weights))),
					)}
				}
			}
		}
	}
}

fn all_days(
	store: &zenosyne_core::food::Store,
	today: NaiveDate,
	goals: Option<Goals>,
) -> Result<Vec<Summary>, String> {
	let first = store
		.first_day()?
		.unwrap_or(today)
		.min(today - Duration::days(89));
	store.summaries(first, today, goals)
}

fn streak_card(days: &[Summary], today: NaiveDate) -> Element {
	let streaks = streaks(days, today);
	let unit = if streaks.current == 1 { "day" } else { "days" };
	rsx! {
		div { class: "food-card food-streak",
			span { class: "food-chip-icon food-streak-icon", {icon(Icon::Flame, 28)} }
			span { class: "food-streak-text",
				strong { class: "food-streak-count", "{streaks.current} {unit}" }
				span { class: "hint", "on track in a row, best {streaks.best}" }
			}
			span { class: "food-streak-side",
				strong { "{streaks.this_week} of 7" }
				span { class: "hint", "last week {streaks.last_week}" }
			}
		}
	}
}

fn energy(days: &[Summary], units: Units) -> Element {
	let logged: Vec<&Summary> = days.iter().filter(|day| day.logged).collect();
	let unit = units.energy_unit();
	let goals: Vec<f64> = logged.iter().filter_map(|day| day.goal_kcal()).collect();
	let goal = average(&goals).map(|goal| units.energy_value(goal) as f64);
	let mean = average(&logged.iter().map(|day| day.kcal).collect::<Vec<_>>());
	let points = points(days, |day| {
		day.logged.then(|| units.energy_value(day.kcal) as f64)
	});
	rsx! {
		section { class: "food-card food-trend",
			div { class: "food-trend-head",
				h3 { "Calories" }
				if let Some(mean) = mean {
					span { class: "hint", "{units.energy_value(mean)} {unit} a day" }
				}
			}
			if logged.is_empty() {
				{empty("No meals in this time", "Days with food show here.")}
			} else {
				LineChart {
					title: "Calories",
					points,
					unit,
					goal: goal.map(|goal| ("goal".to_owned(), goal)),
				}
			}
		}
	}
}

fn averages(days: &[Summary]) -> Element {
	let logged: Vec<&Summary> = days.iter().filter(|day| day.logged).collect();
	if logged.is_empty() {
		return rsx! {};
	}
	let eaten = |nutrient: Nutrient| {
		let values: Vec<f64> = logged
			.iter()
			.map(|day| match nutrient {
				Nutrient::Carbs => day.carbs,
				Nutrient::Fat => day.fat,
				_ => day.protein,
			})
			.collect();
		average(&values).unwrap_or(0.0)
	};
	let goal = |nutrient: Nutrient| {
		let values: Vec<f64> = logged
			.iter()
			.filter_map(|day| Some(day.goals?.grams(nutrient, day.burned)))
			.collect();
		average(&values)
	};
	rsx! {
		section { class: "food-card food-trend",
			h3 { "Daily average" }
			for nutrient in Nutrient::MACROS {
				div { key: "{nutrient.key()}", class: "food-nutrient",
					span { "{nutrient.label()}" }
					strong { "{grams(eaten(nutrient), goal(nutrient))}" }
					{bar(
						goal(nutrient).map_or(0.0, |goal| eaten(nutrient) / goal),
						&macro_color(nutrient),
					)}
				}
			}
		}
	}
}

fn water(days: &[Summary], goal: f64, units: Units) -> Element {
	let drunk: Vec<f64> = days
		.iter()
		.map(|day| day.water_ml)
		.filter(|ml| *ml > 0.0)
		.collect();
	let unit = units.water_unit();
	let shown = |ml: f64| units.water(ml).parse::<f64>().unwrap_or(0.0);
	let points = points(days, |day| {
		(day.water_ml > 0.0).then(|| shown(day.water_ml))
	});
	rsx! {
		section { class: "food-card food-trend",
			div { class: "food-trend-head",
				h3 { "Water" }
				if let Some(mean) = average(&drunk) {
					span { class: "hint", "{units.water(mean)} / {units.water(goal)} {unit}" }
				}
			}
			if drunk.is_empty() {
				{empty("No water in this time", "Days with a drink show here.")}
			} else {
				LineChart {
					title: "Water",
					points,
					unit,
					goal: ("goal".to_owned(), shown(goal)),
				}
			}
		}
	}
}

fn weight(weights: &[Weight], start: NaiveDate, target_kg: Option<f64>, units: Units) -> Element {
	let within: Vec<Weight> = weights
		.iter()
		.filter(|weight| weight.date >= start)
		.copied()
		.collect();
	let unit = units.weight_unit();
	let shown = |kg: f64| units.weight(kg).parse::<f64>().unwrap_or(kg);
	if within.is_empty() {
		return empty(
			"No weight in this time",
			"Log your weight to see where it is going.",
		);
	}
	let point = |weight: &Weight| Point {
		date: weight.date,
		value: Some(shown(weight.kg)),
	};
	let averages = moving_average(weights);
	let smooth: Vec<Point> = if within.len() >= 5 {
		averages
			.iter()
			.filter(|weight| weight.date >= start)
			.map(point)
			.collect()
	} else {
		Vec::new()
	};
	let heading = projection(&within, target_kg).map(|projection| {
		let Projection {
			kg_per_week,
			weeks_to_target,
		} = projection;
		let rate = shown(kg_per_week.abs());
		let sign = if kg_per_week < 0.0 { "−" } else { "+" };
		let mut text = format!("{sign}{} {unit}/week", trimmed(rate, 1));
		if let Some(weeks) = weeks_to_target {
			text.push_str(&format!(
				" · ~{weeks} {} to goal",
				if weeks == 1 { "week" } else { "weeks" }
			));
		}
		text
	});
	rsx! {
		if let Some(heading) = heading {
			p { class: "hint", "{heading}" }
		}
		LineChart {
			title: "Weight",
			points: within.iter().map(point).collect::<Vec<_>>(),
			smooth,
			unit,
			from_zero: false,
			goal: target_kg.map(|target| ("target".to_owned(), shown(target))),
		}
	}
}

fn average(values: &[f64]) -> Option<f64> {
	(!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
	date: NaiveDate,
	/// `None` on a day nothing was recorded.
	value: Option<f64>,
}

/// A point a day, or a week's average each when there are too many.
fn points(days: &[Summary], value: impl Fn(&Summary) -> Option<f64>) -> Vec<Point> {
	if days.len() <= MAX_POINTS {
		return days
			.iter()
			.map(|day| Point {
				date: day.date,
				value: value(day),
			})
			.collect();
	}
	days.chunk_by(|a, b| a.date.iso_week() == b.date.iso_week())
		.map(|week| Point {
			date: week[0].date,
			value: average(&week.iter().filter_map(&value).collect::<Vec<_>>())
				.map(|value| (value * 10.0).round() / 10.0),
		})
		.collect()
}

const WIDTH: f64 = 320.0;
const HEIGHT: f64 = 150.0;
const LEFT: f64 = 36.0;
const RIGHT: f64 = 6.0;
const TOP: f64 = 12.0;
const BOTTOM: f64 = 20.0;

/// A round step that splits `span` into at most four parts.
fn step(span: f64) -> f64 {
	let span = if span > 0.0 { span } else { 1.0 };
	let unit = 10f64.powf((span / 4.0).log10().floor());
	[1.0, 2.0, 2.5, 5.0, 10.0]
		.into_iter()
		.map(|factor| factor * unit)
		.find(|step| span / step <= 4.0)
		.unwrap_or(unit * 10.0)
}

/// Values over time as a line, with a dashed one to hold them against.
#[component]
fn LineChart(
	title: String,
	points: Vec<Point>,
	/// The same evened out, drawn over it.
	#[props(default)]
	smooth: Vec<Point>,
	unit: String,
	#[props(default)] goal: Option<(String, f64)>,
	#[props(default = true)] from_zero: bool,
) -> Element {
	let mut picked = use_signal(|| None::<NaiveDate>);
	let known: Vec<(NaiveDate, f64)> = points
		.iter()
		.filter_map(|point| Some((point.date, point.value?)))
		.collect();
	let (Some(first), Some(last)) = (points.first(), points.last()) else {
		return rsx! {};
	};
	let all = || {
		known
			.iter()
			.map(|(_, value)| *value)
			.chain(goal.as_ref().map(|(_, value)| *value))
	};
	let highest = all()
		.fold(f64::MIN, f64::max)
		.max(if from_zero { 1.0 } else { f64::MIN });
	let lowest = if from_zero {
		0.0
	} else {
		all().fold(f64::MAX, f64::min)
	};
	let step = step((highest - lowest).max(if from_zero { 0.0 } else { 1.0 }));
	let bottom = (lowest / step).floor() * step;
	let mut top = (highest / step).ceil() * step;
	if top <= bottom {
		top = bottom + step;
	}
	let span = last
		.date
		.signed_duration_since(first.date)
		.num_days()
		.max(1) as f64;
	let base = HEIGHT - BOTTOM;
	let width = WIDTH - LEFT - RIGHT;
	let start = first.date;
	let single = first.date == last.date;
	let x = move |date: NaiveDate| {
		if single {
			return LEFT + width / 2.0;
		}
		LEFT + date.signed_duration_since(start).num_days() as f64 / span * width
	};
	let y = move |value: f64| base - (value - bottom) / (top - bottom) * (base - TOP);
	let ticks: Vec<f64> = (0..=((top - bottom) / step).round() as i64)
		.map(|index| bottom + index as f64 * step)
		.collect();
	// Lines only join neighbours: a day without a record leaves a gap.
	// Weights are measured now and then, so those are all joined.
	let runs: Vec<Vec<(f64, f64)>> = if from_zero {
		points
			.split(|point| point.value.is_none())
			.map(|run| {
				run.iter()
					.filter_map(|point| Some((x(point.date), y(point.value?))))
					.collect()
			})
			.filter(|run: &Vec<_>| !run.is_empty())
			.collect()
	} else {
		vec![
			known
				.iter()
				.map(|(date, value)| (x(*date), y(*value)))
				.collect(),
		]
	};
	let path = |run: &[(f64, f64)]| {
		run.iter()
			.enumerate()
			.map(|(index, (x, y))| format!("{}{x:.1} {y:.1}", if index == 0 { "M" } else { "L" }))
			.collect::<Vec<_>>()
			.join(" ")
	};
	let smoothed = path(
		&smooth
			.iter()
			.filter_map(|point| Some((x(point.date), y(point.value?))))
			.collect::<Vec<_>>(),
	);
	let dots = known.len() <= 31;
	let readout = picked()
		.and_then(|date| known.iter().find(|(known, _)| *known == date))
		.or(known.last())
		.copied();
	let marked = picked().and(readout);
	let slot = width / known.len().max(1) as f64;
	let day = |date: NaiveDate| {
		if date.year() == last.date.year() {
			date.format("%a, %b %-d").to_string()
		} else {
			date.format("%b %-d, %Y").to_string()
		}
	};
	let short = |date: NaiveDate| date.format("%b %-d").to_string();
	let value_label = |value: f64| format!("{} {unit}", trimmed(value, 1));
	rsx! {
		figure { class: "screen-chart food-chart",
			if !smooth.is_empty() {
				div { class: "food-legend",
					span { i { class: "food-key" } "Measured" }
					span { i { class: "food-key food-key-smooth" } "7-day average" }
				}
			}
			svg {
				class: "screen-chart-svg",
				view_box: "0 0 {WIDTH} {HEIGHT}",
				role: "group",
				"aria-label": "{title}",
				for tick in ticks {
					g { key: "{tick}",
						line {
							class: "screen-chart-grid",
							x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{y(tick):.1}", y2: "{y(tick):.1}",
						}
						text {
							class: "screen-chart-tick",
							x: "{LEFT - 6.0}", y: "{y(tick) + 3.5:.1}", text_anchor: "end",
							"{trimmed(tick, 1)}"
						}
					}
				}
				if from_zero {
					for (index, run) in runs.iter().enumerate() {
						if run.len() > 1 {
							path {
								key: "area{index}",
								class: "food-chart-area",
								d: "{path(run)} L{run[run.len() - 1].0:.1} {base} L{run[0].0:.1} {base} Z",
							}
						}
					}
				}
				if let Some((name, goal)) = &goal {
					line {
						class: "screen-chart-reference",
						x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{y(*goal):.1}", y2: "{y(*goal):.1}",
					}
					text {
						class: "screen-chart-reference-label",
						x: "{WIDTH - RIGHT}", y: "{y(*goal) - 4.0:.1}", text_anchor: "end",
						"{name} {trimmed(*goal, 1)}"
					}
				}
				for (index, run) in runs.iter().enumerate() {
					if run.len() > 1 {
						path { key: "line{index}", class: "food-chart-line", d: "{path(run)}" }
					}
				}
				if !smoothed.is_empty() {
					path { class: "food-chart-smooth", d: "{smoothed}" }
				}
				for (index, run) in runs.iter().enumerate() {
					for (at, (x, y)) in run.iter().enumerate() {
						if dots || run.len() == 1 {
							circle { key: "dot{index}-{at}", class: "food-chart-dot", cx: "{x:.1}", cy: "{y:.1}", r: "2.2" }
						}
					}
				}
				if let Some((date, value)) = marked {
					line {
						class: "food-chart-cross",
						x1: "{x(date):.1}", x2: "{x(date):.1}", y1: "{TOP}", y2: "{base}",
					}
					circle { class: "food-chart-dot picked", cx: "{x(date):.1}", cy: "{y(value):.1}", r: "4" }
				}
				line {
					class: "screen-chart-baseline",
					x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{base}", y2: "{base}",
				}
				text { class: "screen-chart-axis", x: "{LEFT}", y: "{HEIGHT - 5.0}", "{short(first.date)}" }
				if !single {
					text {
						class: "screen-chart-axis",
						x: "{WIDTH - RIGHT}", y: "{HEIGHT - 5.0}", text_anchor: "end",
						"{short(last.date)}"
					}
				}
				for (date, value) in known.iter().copied() {
					rect {
						key: "{date}",
						class: "screen-chart-hit",
						x: "{x(date) - slot / 2.0:.1}", y: "{TOP}",
						width: "{slot:.1}", height: "{base - TOP}",
						tabindex: "0",
						role: "button",
						"aria-label": "{day(date)}: {value_label(value)}",
						onclick: move |_| picked.set(Some(date)),
						onmouseenter: move |_| picked.set(Some(date)),
						onfocus: move |_| picked.set(Some(date)),
					}
				}
			}
			if let Some((date, value)) = readout {
				figcaption { class: "food-readout",
					strong { "{value_label(value)}" }
					span { class: "hint", "{day(date)}" }
				}
			}
			details { class: "food-micros",
				summary { "As a table" }
				table { class: "food-table",
					tbody {
						for (date, value) in known.iter().rev() {
							tr { key: "{date}",
								th { scope: "row", "{day(*date)}" }
								td { "{value_label(*value)}" }
							}
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_axis_has_at_most_four_round_steps() {
		for (span, expected) in [(2400.0, 1000.0), (2000.0, 500.0), (3.0, 1.0), (0.9, 0.25)] {
			assert_eq!(step(span), expected, "{span}");
			assert!(span / step(span) <= 4.0);
		}
		assert!(step(0.0) > 0.0);
	}

	#[test]
	fn long_ranges_are_averaged_by_the_week_without_empty_days() {
		let start = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();
		let day = |offset: i64, kcal: f64| Summary {
			logged: kcal > 0.0,
			kcal,
			..Summary::empty(start + Duration::days(offset))
		};
		let days: Vec<Summary> = (0..140)
			.map(|offset| day(offset, if offset % 2 == 0 { 2000.0 } else { 0.0 }))
			.collect();
		let points = points(&days, |day| day.logged.then_some(day.kcal));
		assert_eq!(points.len(), 20);
		assert!(points.iter().all(|point| point.value == Some(2000.0)));
	}
}

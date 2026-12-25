// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Steps tab: the steps of a day by the hour, and of longer times by the
//! day or month, against the goal. After FitoTrack's `ui/steps`.

use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::fitness::stats::Span;
use zenosyne_core::fitness::steps::{ACTIVE_GOAL, StepDay, Total};

use super::chart::{Bar, Bars};
use super::{Screen, Tracker, device, parts, settings};
use crate::editor::worker;
use crate::food::widgets::{Icon, Ring, empty, icon, segments};

/// 12,345
pub fn grouped(count: u32) -> String {
	if count < 1000 {
		count.to_string()
	} else {
		format!("{},{:03}", grouped(count / 1000), count % 1000)
	}
}

/// A stretch of days as bars: a day by its hours, a year by its months, and
/// anything else by its days.
fn bars(days: &[StepDay], span: Span, start: NaiveDate) -> Vec<Bar> {
	let bar = |label: String, name: String, steps: u32| Bar {
		label,
		name,
		text: format!("{} steps", grouped(steps)),
		value: f64::from(steps),
		range: None,
		known: steps > 0,
	};
	match span {
		Span::Day => {
			let hours = days.first().map(StepDay::hours).unwrap_or_default();
			(0..24)
				.map(|hour| {
					bar(
						if hour % 6 == 0 {
							format!("{hour}")
						} else {
							String::new()
						},
						format!("{hour}:00 to {}:00", hour + 1),
						hours.get(hour).copied().unwrap_or(0),
					)
				})
				.collect()
		}
		Span::Year => (0..12)
			.map(|month| {
				let first = Span::Month.shift(start, month);
				let total = Total::of(days.iter().filter(|day| day.date.month() == first.month()));
				Bar {
					text: format!("{} steps a day", grouped(total.mean())),
					..bar(
						first.format("%b").to_string()[..1].to_owned(),
						first.format("%B").to_string(),
						total.mean(),
					)
				}
			})
			.collect(),
		_ => {
			let mut bars = Vec::new();
			let mut date = start;
			let end = span.end(start);
			while date < end {
				let steps = days
					.iter()
					.find(|day| day.date == date)
					.map_or(0, |day| day.steps);
				let label = if span == Span::Week {
					date.format("%a").to_string()
				} else if date.day() % 7 == 1 {
					date.day().to_string()
				} else {
					String::new()
				};
				bars.push(bar(label, date.format("%a %-d %b").to_string(), steps));
				date = Span::Day.end(date);
			}
			bars
		}
	}
}

#[component]
pub fn Steps() -> Element {
	let tracker = use_context::<Tracker>();
	let has_sensor = use_hook(|| device::status().has_steps);
	let mut span = use_signal(|| Span::Day);
	let mut date = use_signal(|| tracker.today());
	let mut picked = use_signal(|| None::<usize>);
	let first = tracker.config.read().calendar.first_day_of_week;
	let start = use_memo(move || span().start(date(), first));
	let days = use_resource(move || {
		// Again after every change to the database.
		let today = tracker.data.read().as_ref().map(|data| data.now());
		let store = tracker.store.read().clone();
		let (from, to) = (start(), span().end(start()).pred_opt().unwrap_or(start()));
		async move {
			let mut days = worker(move || store.steps(from, to)).await?;
			// The phone has counted more than it has saved.
			if let Some(now) =
				today.filter(|now| now.date >= from && now.date <= to && now.steps > 0)
			{
				days.retain(|day| day.date != now.date);
				days.push(now);
			}
			Ok::<_, String>(days)
		}
	});
	let phone = tracker.device();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	if !data.has_steps && !phone.count_steps {
		return rsx! {
			{empty(
				"No steps yet",
				if has_sensor {
					"The phone can count them all day, with its own step sensor."
				} else {
					"Steps are counted on a phone with a step sensor, and are shown here once they are synced."
				},
			)}
			if has_sensor {
				button {
					class: "btn primary food-wide",
					r#type: "button",
					onclick: move |_| settings::count_steps(tracker, true),
					"Count steps"
				}
			}
		};
	}
	let loaded = days.read();
	let (days, failed): (&[StepDay], _) = match loaded.as_ref() {
		Some(Ok(days)) => (days, None),
		Some(Err(error)) => (&[], Some(error.clone())),
		// Nothing is not the same as no steps.
		None => return rsx! { p { class: "hint", role: "status", "Loading…" } },
	};
	let settings = tracker.settings();
	let units = tracker.units();
	let goal = settings.step_goal.max(1);
	let total = Total::of(days);
	let is_day = span() == Span::Day;
	let counted = if is_day { total.steps } else { total.mean() };
	let bars = bars(days, span(), start());
	let reading = picked()
		.and_then(|index| bars.get(index))
		.map(|bar| format!("{}: {}", bar.name, bar.text));
	let mut go = move |by: i32| {
		let next = span().shift(start(), by);
		date.set(next);
		picked.set(None);
	};
	let is_last = span().end(start()) > data.today;
	let title = if is_day {
		parts::day_title(start(), data.today)
	} else {
		span().title(start())
	};
	rsx! {
		{segments(
			"Time span",
			[Span::Day, Span::Week, Span::Month, Span::Year].map(|span| (span, span.label())),
			Some(span()),
			move |chosen| {
				span.set(chosen);
				picked.set(None);
				if date() > tracker.today() {
					date.set(tracker.today());
				}
			},
		)}
		section { class: "food-card",
			div { class: "fit-span",
				button {
					class: "food-round",
					r#type: "button",
					title: "Earlier",
					aria_label: "Earlier",
					onclick: move |_| go(-1),
					{icon(Icon::Previous, 22)}
				}
				div { role: "status", strong { "{title}" } }
				button {
					class: "food-round",
					r#type: "button",
					title: "Later",
					aria_label: "Later",
					disabled: is_last,
					onclick: move |_| go(1),
					{icon(Icon::Next, 22)}
				}
			}
			div { class: "fit-steps-day",
				Ring {
					part: f64::from(counted) / f64::from(goal),
					size: 148,
					stroke: 13,
					label: format!("{counted} of {goal} steps"),
					strong { class: "fit-steps-count", "{grouped(counted)}" }
					span { class: "hint",
						if is_day { "of {grouped(goal)}" } else { "a day, of {grouped(goal)}" }
					}
				}
				dl { class: "fit-stats",
					{parts::stat(
						"Distance",
						&units.distance(f64::from(total.steps) * settings.step_length_m),
					)}
					{parts::stat(
						"Active minutes",
						&if is_day {
							format!("{} of {ACTIVE_GOAL}", total.active_minutes)
						} else {
							grouped(total.active_minutes)
						},
					)}
					if !is_day {
						{parts::stat("All steps", &grouped(total.steps))}
						{parts::stat(
							"Goal reached",
							&format!("{} of {} days", days.iter().filter(|day| day.steps >= goal).count(), total.days),
						)}
					}
				}
			}
			Bars {
				key: "{span().label()}",
				title: "Steps",
				bars,
				goal: (!is_day).then(|| ("Goal".to_owned(), f64::from(goal))),
				picked: picked(),
				on_pick: move |index| picked.set(Some(index)),
			}
			p { class: "hint", role: "status",
				{reading.unwrap_or_else(|| match span() {
					Span::Day => "Steps in each hour".into(),
					Span::Year => "Steps a day, by month".into(),
					_ => "Steps on each day".into(),
				})}
			}
		}
		if let Some(error) = failed {
			p { class: "error-text", role: "alert", "{error}" }
		}
		p { class: "hint", "A minute is active when you take at least 100 steps in it. {ACTIVE_GOAL} a day is a good aim." }
		button {
			class: "btn food-wide",
			r#type: "button",
			onclick: move |_| tracker.open(Screen::Settings(settings::Page::Steps)),
			"Step settings"
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn counts_have_their_thousands_apart() {
		assert_eq!(grouped(0), "0");
		assert_eq!(grouped(999), "999");
		assert_eq!(grouped(12_045), "12,045");
		assert_eq!(grouped(1_000_007), "1,000,007");
	}

	#[test]
	fn every_day_of_a_stretch_has_a_bar() {
		let start = NaiveDate::from_ymd_opt(2028, 2, 1).unwrap();
		let mut day = StepDay::new(start);
		day.steps = 4321;
		let days = [day];
		let month = bars(&days, Span::Month, start);
		assert_eq!(month.len(), 29);
		assert_eq!(month[0].text, "4,321 steps");
		assert!(!month[1].known);
		assert_eq!(bars(&days, Span::Day, start).len(), 24);
		let year = bars(
			&days,
			Span::Year,
			NaiveDate::from_ymd_opt(2028, 1, 1).unwrap(),
		);
		assert_eq!(year.len(), 12);
		assert_eq!(year[1].value, 4321.0);
	}
}

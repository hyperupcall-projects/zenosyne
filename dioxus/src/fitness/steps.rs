// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! Steps against the goal: a day's by the hour, in Today, and those of longer
//! times by the day or month, in Statistics. After FitoTrack's `ui/steps`.

use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::fitness::stats::Span;
use zenosyne_core::fitness::steps::{ACTIVE_GOAL, StepDay, Total};

use super::chart::{Bar, Bars};
use super::{Screen, Subject, Tracker, device, parts, settings};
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

/// The steps of the day that Home shows, by the hour, once any are counted.
#[component]
pub fn Day() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	if !tracker.device().count_steps && !data.has_steps {
		return rsx! {};
	}
	let is_today = data.date == data.today;
	rsx! {
		section {
			class: "food-card fit-steps",
			aria_label: "Steps",
			"data-today": is_today.to_string(),
			button {
				class: "fit-card-title fit-link-title",
				r#type: "button",
				onclick: move |_| tracker.compare(Subject::Steps),
				strong { if is_today { "Steps today" } else { "Steps" } }
				{icon(Icon::Next, 18)}
			}
			Figures { days: vec![data.steps.clone()], span: Span::Day, start: data.date }
		}
	}
}

/// The steps of a week, month or year, in Statistics.
#[component]
pub fn Statistics() -> Element {
	let tracker = use_context::<Tracker>();
	let mut span = use_signal(|| Span::Week);
	// The day that Home showed, until another stretch is turned to here.
	let mut date = use_signal(|| tracker.shown_day());
	let first = tracker.config.read().calendar.first_day_of_week;
	let start = use_memo(move || span().start(date(), first));
	let days = use_resource(move || {
		// Again after every change to the database.
		let today = tracker.data.read().as_ref().map(|data| data.now.clone());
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
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	if !data.has_steps && !tracker.device().count_steps {
		return empty(
			"No steps yet",
			if device::has_step_sensor() {
				"The phone can count them all day. Turn on Count steps automatically in Fitness Tracker → Settings → Steps."
			} else {
				"Steps are counted on a phone with a step sensor, and are shown here once they are synced."
			},
		);
	}
	let loaded = days.read();
	let (days, failed) = match loaded.as_ref() {
		Some(Ok(days)) => (days.clone(), None),
		Some(Err(error)) => (Vec::new(), Some(error.clone())),
		// Nothing is not the same as no steps.
		None => return rsx! { p { class: "hint", role: "status", "Loading…" } },
	};
	let mut go = move |by: i32| {
		let next = span().shift(start(), by);
		date.set(next);
	};
	let (from, after) = (start(), span().end(start()));
	let is_now = (from..after).contains(&data.today);
	rsx! {
		{segments(
			"Time span",
			[Span::Week, Span::Month, Span::Year].map(|span| (span, span.label())),
			Some(span()),
			move |chosen| span.set(chosen),
		)}
		section { class: "food-card fit-steps", aria_label: "Steps", "data-today": is_now.to_string(),
			div { class: "fit-span",
				button {
					class: "food-round",
					r#type: "button",
					title: "Earlier",
					aria_label: "Earlier",
					onclick: move |_| go(-1),
					{icon(Icon::Previous, 22)}
				}
				div { role: "status", strong { "{span().title(from)}" } }
				button {
					class: "food-round",
					r#type: "button",
					title: "Later",
					aria_label: "Later",
					disabled: after > data.today,
					onclick: move |_| go(1),
					{icon(Icon::Next, 22)}
				}
			}
			Figures { days, span: span(), start: from }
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

/// How many steps some days had against the goal, and when.
#[component]
fn Figures(days: Vec<StepDay>, span: Span, start: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	// A bar of one stretch means nothing on another.
	let mut pressed = use_signal(|| None::<(Span, NaiveDate, usize)>);
	let picked = pressed()
		.filter(|(of, from, _)| (*of, *from) == (span, start))
		.map(|(.., index)| index);
	let settings = tracker.settings();
	let units = tracker.units();
	let goal = settings.step_goal.max(1);
	let total = Total::of(&days);
	let is_day = span == Span::Day;
	let counted = if is_day { total.steps } else { total.mean() };
	let bars = bars(&days, span, start);
	let reading = picked
		.and_then(|index| bars.get(index))
		.map(|bar| format!("{}: {}", bar.name, bar.text));
	rsx! {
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
		// In a list for its key: a longer time starts at its own end.
		for bars in [bars] {
			Bars {
				key: "{span.label()}",
				title: "Steps",
				bars,
				goal: (!is_day).then(|| ("Goal".to_owned(), f64::from(goal))),
				picked,
				on_pick: move |index| pressed.set(Some((span, start, index))),
			}
		}
		p { class: "hint", role: "status",
			{reading.unwrap_or_else(|| match span {
				Span::Day => "Steps in each hour".into(),
				Span::Year => "Steps a day, by month".into(),
				_ => "Steps on each day".into(),
			})}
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

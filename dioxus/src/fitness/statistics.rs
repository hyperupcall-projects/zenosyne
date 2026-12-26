// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Statistics tab: any number of the workouts over time, and what each
//! activity adds to them, or the steps of longer times than a day (see
//! [`steps`]). After FitoTrack's `ui/statistics`.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::fitness::stats::{self, Bucket, Property, Span, Sum};
use zenosyne_core::fitness::units::{duration, trimmed};
use zenosyne_core::fitness::{Units, Workout};

use super::chart::{Bar, Bars, Scale};
use super::{Subject, Tracker, home, parts, steps};
use crate::food::widgets::{Icon, bar, empty, icon, segments};

/// How many workouts of a stretch are listed under its bar.
const LISTED: usize = 20;

/// A number in the unit its bars are drawn in, so that the axis is round.
fn drawn(property: Property, value: f64, units: Units) -> f64 {
	match property {
		Property::Distance => units.long(value),
		Property::Duration => value / 3_600_000.0,
		Property::Pause => value / 60_000.0,
		Property::Energy => units.energy_value(value) as f64,
		Property::Speed => units.speed_value(value),
		// Seconds for a kilometer, or for a mile.
		Property::Pace => units.pace_value(1000.0 / value.max(1.0)).unwrap_or(0.0),
		Property::Ascent => units.short(value),
		Property::Count
		| Property::Heart
		| Property::Cadence
		| Property::Repetitions
		| Property::Start
		| Property::End => value,
	}
}

/// The unit of the axis.
fn unit(property: Property, units: Units) -> &'static str {
	match property {
		Property::Distance => units.long_unit(),
		Property::Duration => "hours",
		Property::Pause => "minutes",
		Property::Energy => units.energy_unit(),
		Property::Speed => units.speed_unit(),
		Property::Pace => units.pace_unit(),
		Property::Ascent => units.short_unit(),
		Property::Heart => "bpm",
		Property::Cadence => "a minute",
		Property::Count | Property::Repetitions | Property::Start | Property::End => "",
	}
}

fn scale(property: Property) -> Scale {
	match property {
		Property::Pace => Scale::Pace,
		Property::Start | Property::End => Scale::Day,
		_ => Scale::Number,
	}
}

fn bars(buckets: &[Bucket], property: Property, span: Span, units: Units) -> Vec<Bar> {
	// So many labels that they would touch are thinned out.
	let every = match span {
		Span::Day => 7,
		Span::Week => 2,
		_ => 1,
	};
	buckets
		.iter()
		.enumerate()
		.map(|(index, bucket)| {
			let known = bucket.count > 0;
			let value = bucket.value(property);
			let shown = property.shown(value, units);
			Bar {
				label: if (buckets.len() - 1 - index).is_multiple_of(every) {
					span.short_title(bucket.start)
				} else {
					String::new()
				},
				name: span.title(bucket.start),
				text: match (known, property.adds_up()) {
					(false, _) => "nothing".into(),
					(true, true) => shown,
					(true, false) if bucket.count == 1 => shown,
					(true, false) => format!(
						"{shown} on average, {} to {}",
						property.shown(bucket.least, units),
						property.shown(bucket.most, units)
					),
				},
				value: drawn(property, value, units),
				range: (known && !property.adds_up()).then(|| {
					(
						drawn(property, bucket.least, units),
						drawn(property, bucket.most, units),
					)
				}),
				known,
			}
		})
		.collect()
}

#[component]
pub fn Statistics() -> Element {
	let tracker = use_context::<Tracker>();
	let mut subject = tracker.subject;
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	// Whoever only has steps sees them first.
	let only_steps = data.workouts.is_empty() && (data.has_steps || tracker.device().count_steps);
	let shown = subject().unwrap_or(if only_steps {
		Subject::Steps
	} else {
		Subject::Workouts
	});
	rsx! {
		{segments(
			"Statistics of",
			[(Subject::Workouts, "Workouts"), (Subject::Steps, "Steps")],
			Some(shown),
			move |chosen| subject.set(Some(chosen)),
		)}
		match shown {
			Subject::Workouts => rsx! { Workouts {} },
			Subject::Steps => rsx! { steps::Statistics {} },
		}
	}
}

#[component]
fn Workouts() -> Element {
	let tracker = use_context::<Tracker>();
	let mut property = use_signal(|| Property::Distance);
	let mut span = use_signal(|| Span::Month);
	let mut choosing = use_signal(|| false);
	// The first day of the bar that was pressed.
	let mut picked = use_signal(|| None::<NaiveDate>);
	let mut about = tracker.about;
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	if data.workouts.is_empty() {
		return empty(
			"Nothing to count yet",
			"Once there are workouts, their distances, durations and more are here.",
		);
	}
	let units = tracker.units();
	let first = tracker.config.read().calendar.first_day_of_week;
	let used = stats::by_activity(&data.workouts);
	let workouts: Vec<Workout> = data
		.workouts
		.iter()
		.filter(|workout| {
			about
				.read()
				.as_ref()
				.is_none_or(|id| *id == workout.activity)
		})
		.cloned()
		.collect();
	let buckets = stats::history(&workouts, property(), span(), first);
	let here = picked()
		.and_then(|date| buckets.iter().position(|bucket| bucket.start == date))
		.or(buckets.len().checked_sub(1));
	let bucket = here.map(|index| buckets[index]);
	let within: Vec<&Workout> = bucket.map_or_else(Vec::new, |bucket| {
		let end = span().end(bucket.start);
		workouts
			.iter()
			.filter(|workout| {
				span() == Span::All || (workout.date >= bucket.start && workout.date < end)
			})
			.collect()
	});
	let sum = Sum::of(within.iter().copied());
	let starts: Vec<NaiveDate> = buckets.iter().map(|bucket| bucket.start).collect();
	let drawn = bars(&buckets, property(), span(), units);
	let read = here.map(|index| drawn[index].text.clone());
	let move_by =
		|by: isize| here.and_then(|index| starts.get(index.checked_add_signed(by)?).copied());
	let (before, after) = (move_by(-1), move_by(1));
	let unit = unit(property(), units);
	rsx! {
		if used.len() > 1 {
			div { class: "food-filters", role: "group", aria_label: "Activity",
				button {
					class: "food-chip",
					r#type: "button",
					aria_pressed: about.read().is_none().to_string(),
					onclick: move |_| about.set(None),
					"All"
				}
				for sum in used.iter() {
					{
						let activity = data.activities.get(&sum.activity);
						let id = sum.activity.clone();
						rsx! {
							button {
								key: "{sum.activity}",
								class: "food-chip",
								r#type: "button",
								aria_pressed: (about.read().as_ref() == Some(&sum.activity)).to_string(),
								onclick: move |_| about.set(Some(id.clone())),
								{parts::picture(activity.picture, 18)}
								"{activity.name}"
							}
						}
					}
				}
			}
		}
		{segments(
			"Time span",
			Span::ALL.map(|span| (span, span.label())),
			Some(span()),
			move |chosen| {
				span.set(chosen);
				picked.set(None);
			},
		)}
		section { class: "food-card",
			button {
				class: "fit-card-title fit-link-title",
				r#type: "button",
				onclick: move |_| choosing.set(true),
				strong { "{property().label()}" }
				{icon(Icon::Expand, 18)}
			}
			if let Some(bucket) = bucket {
				div { class: "fit-span",
					button {
						class: "food-round",
						r#type: "button",
						title: "Earlier",
						aria_label: "Earlier",
						disabled: before.is_none(),
						onclick: move |_| picked.set(before),
						{icon(Icon::Previous, 22)}
					}
					div { role: "status",
						strong { {read.clone().unwrap_or_default()} }
						span { class: "hint", "{span().title(bucket.start)}" }
					}
					button {
						class: "food-round",
						r#type: "button",
						title: "Later",
						aria_label: "Later",
						disabled: after.is_none(),
						onclick: move |_| picked.set(after),
						{icon(Icon::Next, 22)}
					}
				}
			}
			if buckets.len() > 1 {
				Bars {
					key: "{span().label()}{property().label()}",
					title: property().label(),
					bars: drawn,
					scale: scale(property()),
					picked: here,
					on_pick: move |index: usize| picked.set(starts.get(index).copied()),
				}
				if !unit.is_empty() {
					p { class: "hint", "In {unit}" }
				}
			}
		}
		if sum.count > 0 {
			section { class: "food-card",
				strong { {bucket.map(|bucket| span().title(bucket.start)).unwrap_or_default()} }
				dl { class: "fit-stats",
					{parts::stat("Workouts", &sum.count.to_string())}
					{parts::stat("Distance", &units.distance(sum.distance_m))}
					{parts::stat("Duration", &duration(sum.active_ms))}
					{parts::stat("Energy", &units.energy(sum.energy_kcal))}
					{parts::stat("Ascent", &units.elevation(sum.ascent_m))}
				}
			}
			if about.read().is_none() {
				{shares(&within, data, units)}
			}
			section { class: "food-section",
				div { class: "food-section-head", h3 { "Workouts" } }
				div { class: "food-card food-list fit-list",
					for workout in within.iter().take(LISTED) {
						{home::entry(workout, data, tracker)}
					}
				}
				if within.len() > LISTED {
					p { class: "hint", "and {within.len() - LISTED} more" }
				}
			}
		} else {
			p { class: "hint", "No workouts in this time." }
		}
		if choosing() {
			{parts::options(
				"What to count",
				Property::ALL.map(|property| (property, property.label().to_owned())),
				Some(property()),
				move |chosen| {
					property.set(chosen);
					choosing.set(false);
				},
				move || choosing.set(false),
			)}
		}
	}
}

/// How much of the time went to each activity.
fn shares(workouts: &[&Workout], data: &super::Data, units: Units) -> Element {
	let sums = stats::by_activity(workouts.iter().copied());
	if sums.len() < 2 {
		return rsx! {};
	}
	let whole = sums.iter().map(|sum| sum.active_ms).sum::<i64>().max(1) as f64;
	rsx! {
		section { class: "food-card",
			strong { "By activity" }
			for sum in sums {
				{
					let activity = data.activities.get(&sum.activity);
					let part = sum.active_ms as f64 / whole;
					let distance = if sum.distance_m > 0.0 {
						format!(" · {}", units.distance(sum.distance_m))
					} else {
						String::new()
					};
					rsx! {
						div { key: "{sum.activity}", class: "fit-share-row",
							{parts::badge(activity, 32)}
							div {
								span { class: "fit-card-title",
									strong { "{activity.name}" }
									span { "{trimmed(part * 100.0, 0)}%" }
								}
								{bar(part, &activity.color)}
								span { class: "hint", "{sum.count}× · {duration(sum.active_ms)}{distance}" }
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
	fn bars_are_in_the_unit_the_axis_says() {
		let units = Units::default();
		assert_eq!(drawn(Property::Distance, 5000.0, units), 5.0);
		assert_eq!(drawn(Property::Duration, 5_400_000.0, units), 1.5);
		// 5:00 for a kilometer.
		assert!((drawn(Property::Pace, 300.0, units) - 300.0).abs() < 0.01);
		assert_eq!(unit(Property::Distance, units), "km");
	}

	#[test]
	fn what_is_not_added_up_shows_its_range() {
		let start = NaiveDate::from_ymd_opt(2030, 5, 1).unwrap();
		let bucket = Bucket {
			start,
			count: 2,
			total: 280.0,
			least: 120.0,
			most: 160.0,
		};
		let empty = Bucket {
			count: 0,
			total: 0.0,
			..bucket
		};
		let bars = bars(
			&[bucket, empty],
			Property::Heart,
			Span::Month,
			Units::default(),
		);
		assert_eq!(bars[0].range, Some((120.0, 160.0)));
		assert_eq!(bars[0].text, "140 bpm on average, 120 bpm to 160 bpm");
		assert!(!bars[1].known && bars[1].range.is_none());
	}
}

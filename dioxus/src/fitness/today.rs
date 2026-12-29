//! The selected day's totals, hourly chart and activity markers.

use chrono::{Local, Timelike};
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format;
use zenosyne_core::fitness::activity::Counts;
use zenosyne_core::fitness::{Activities, Units, Workout, units::trimmed};

use super::chart::{Bar, Bars, Slice, Slices};
use super::{Data, Screen, Tracker, home, parts, steps};
use crate::food::widgets::{Dialog, Icon, bar, icon};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Metric {
	Steps,
	Distance,
	Energy,
}

impl Metric {
	const ALL: [Self; 3] = [Self::Steps, Self::Distance, Self::Energy];

	fn label(self) -> &'static str {
		match self {
			Self::Steps => "Steps",
			Self::Distance => "Distance",
			Self::Energy => "Calories",
		}
	}

	fn value(self, amount: f64, units: Units) -> (f64, String) {
		match self {
			Self::Steps => (amount, format!("{} steps", steps::grouped(amount as u32))),
			Self::Distance => {
				let shown = units.long(amount);
				(
					shown,
					format!("{} {}", trimmed(shown, 2), units.long_unit()),
				)
			}
			Self::Energy => (units.energy_value(amount) as f64, units.energy(amount)),
		}
	}

	/// What a log adds to the day's total.
	fn of(self, workout: &Workout, activities: &Activities) -> f64 {
		match self {
			// Other activities count pedal strokes or repetitions there.
			Self::Steps if activities.get(&workout.activity).counts == Counts::Steps => {
				workout.repetitions.max(0) as f64
			}
			Self::Steps => 0.0,
			Self::Distance => workout.distance_m,
			Self::Energy => workout.energy_kcal,
		}
	}
}

fn start_hour(workout: &Workout) -> usize {
	workout.started_at.with_timezone(&Local).hour() as usize
}

/// A log contributes its saved totals once, to the hour it started in. This
/// neither adds step-estimated distance nor invents when energy was burned.
fn logged_hours(workouts: &[&Workout], activities: &Activities, metric: Metric) -> [f64; 24] {
	let mut hours = [0.0; 24];
	for workout in workouts {
		hours[start_hour(workout)] += metric.of(workout, activities);
	}
	hours
}

/// The logs that added to a total, the largest share first.
fn contributors<'a>(
	workouts: &[&'a Workout],
	activities: &Activities,
	metric: Metric,
) -> Vec<(&'a Workout, f64)> {
	let mut found: Vec<_> = workouts
		.iter()
		.map(|workout| (*workout, metric.of(workout, activities)))
		.filter(|(_, amount)| *amount > 0.0)
		.collect();
	found.sort_by(|(_, a), (_, b)| b.total_cmp(a));
	found
}

fn goal_fill(steps: Option<u32>, goal: u32) -> f64 {
	match (steps, goal) {
		(Some(steps), 1..) => 100.0 * f64::from(steps.min(goal)) / f64::from(goal),
		_ => 0.0,
	}
}

/// For what belongs to no activity, which have colors of their own.
const OTHER_COLOR: &str = "var(--muted)";

#[component]
pub(super) fn Day() -> Element {
	let tracker = use_context::<Tracker>();
	let mut chart = use_signal(|| {
		if tracker
			.data
			.peek()
			.as_ref()
			.is_some_and(|data| data.steps_known)
		{
			Metric::Steps
		} else {
			Metric::Distance
		}
	});
	let mut hour = use_signal(|| None::<usize>);
	let mut breakdown = use_signal(|| false);
	let mut cluster = use_signal(|| None::<usize>);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let units = tracker.units();
	let format = tracker.time_format();
	let chosen = chart();
	let logs: Vec<_> = data
		.workouts
		.iter()
		.filter(|workout| workout.date == data.date)
		.collect();
	let distances = logged_hours(&logs, &data.activities, Metric::Distance);
	let energy = logged_hours(&logs, &data.activities, Metric::Energy);
	let steps = data.steps_known.then_some(data.steps.steps);
	let goal = tracker.settings().step_goal;
	let total = |metric| match metric {
		Metric::Steps => steps.map(f64::from),
		Metric::Distance => Some(distances.iter().sum()),
		Metric::Energy => Some(energy.iter().sum()),
	};
	let value = |metric: Metric| {
		total(metric).map_or("– steps".into(), |total| metric.value(total, units).1)
	};
	let steps_hours = data.steps.hours();
	let hours = |from: usize, to: usize| {
		let hour = |hour: usize| time_format::hour(hour as u32, format);
		format!("{} to {}", hour(from), hour(to))
	};
	let bars: Vec<_> = (0..24)
		.map(|h| {
			let amount = match chosen {
				Metric::Steps => f64::from(steps_hours.get(h).copied().unwrap_or_default()),
				Metric::Distance => distances[h],
				Metric::Energy => energy[h],
			};
			let (value, text) = chosen.value(amount, units);
			Bar {
				label: if h % 6 == 0 || h == 23 {
					time_format::hour(h as u32, format)
				} else {
					String::new()
				},
				name: hours(h, h + 1),
				text,
				value,
				known: amount > 0.0,
				..Bar::default()
			}
		})
		.collect();
	let reading = hour()
		.and_then(|hour| bars.get(hour))
		.map(|bar| format!("{} · {}", bar.name, bar.text));
	// Each two-hour slot has enough space for a tappable marker; overlapping
	// activities are grouped without losing their actual start times.
	let groups: [Vec<&Workout>; 12] = std::array::from_fn(|bin| {
		logs.iter()
			.copied()
			.filter(|log| start_hour(log) / 2 == bin)
			.collect()
	});
	rsx! {
		section { class: "fit-day", aria_label: "Day totals and chart",
			div { class: "fit-day-totals", role: "group", aria_label: "Day totals",
				for metric in Metric::ALL {
					button {
						key: "{metric.label()}", class: "btn fit-day-total", r#type: "button",
						"data-total": if metric == Metric::Energy { "energy" } else { "main" },
						style: if metric == Metric::Steps { format!("--goal-fill:{:.2}%", goal_fill(steps, goal)) } else { String::new() },
						aria_label: format!("{}. {} by hour", value(metric), metric.label()),
						aria_pressed: (chosen == metric).to_string(),
						onclick: move |_| {
							chart.set(metric);
							hour.set(None);
						},
						if metric == Metric::Energy { {icon(Icon::Flame, 16)} }
						strong { "{value(metric)}" }
					}
				}
			}
			if chosen == Metric::Steps && !data.steps_known {
				p { class: "hint", "No step readings on this day." }
			} else {
				Bars { title: format!("{} by hour", chosen.label()), bars, picked: hour(), on_pick: move |index| hour.set(Some(index)) }
			}
			if !logs.is_empty() {
				div { class: "fit-day-marks", role: "group", aria_label: "Activities by start time",
					for (bin, group) in groups.iter().enumerate() {
						if let Some(log) = group.first() {
							{
								let activity = data.activities.get(&log.activity);
								let time = time_format::clock(log.started_at.with_timezone(&Local), format);
								let count = group.len();
								let label = if count == 1 { format!("{}, {time}", activity.name) } else { format!("{count} activities, {}", hours(bin * 2, bin * 2 + 2)) };
								let id = log.id.clone();
								rsx! {
									button {
										key: "{bin}", class: "btn fit-day-mark", r#type: "button",
										style: "grid-column:{bin + 1}", aria_label: "{label}", title: "{label}",
										onclick: move |_| if count == 1 { tracker.open(Screen::Workout(id.clone())) } else { cluster.set(Some(bin)) },
										if count == 1 { {parts::badge(activity, 20)} } else { "{count}" }
									}
								}
							}
						}
					}
				}
			}
			if let Some(reading) = reading {
				p { class: "hint", role: "status", "{reading}" }
			} else if chosen != Metric::Steps {
				p { class: "hint", "By activity start hour" }
			}
			button {
				class: "btn food-wide", r#type: "button", aria_haspopup: "dialog",
				onclick: move |_| breakdown.set(true),
				"See breakdown"
			}
		}
		if breakdown() {
			Dialog { title: chosen.label(), centered: true, on_close: move |()| breakdown.set(false),
				{contents(chosen, total(chosen), if chosen == Metric::Steps { goal } else { 0 }, &logs, data, tracker)}
			}
		}
		if let Some(bin) = cluster() {
			Dialog { title: "Log", on_close: move |_| cluster.set(None),
				for log in groups[bin].iter() {
					{home::logged_entry(log, data, tracker)}
				}
			}
		}
	}
}

/// A day's total against its goal, if it has one (0 is none), and what each
/// log added to it.
fn contents(
	metric: Metric,
	total: Option<f64>,
	goal: u32,
	logs: &[&Workout],
	data: &Data,
	tracker: Tracker,
) -> Element {
	let Some(total) = total else {
		return rsx! { p { class: "hint", "No step readings on this day." } };
	};
	let units = tracker.units();
	let format = tracker.time_format();
	let text = |amount| metric.value(amount, units).1;
	let found = contributors(logs, &data.activities, metric);
	let logged: f64 = found.iter().map(|(_, amount)| amount).sum();
	// The phone counts all day, not only during what is logged.
	let other = (total - logged).max(0.0);
	let has_other = metric == Metric::Steps && other > 0.0;
	let slices = found
		.iter()
		.map(|(log, amount)| Slice {
			color: data.activities.get(&log.activity).color.clone(),
			value: *amount,
		})
		.chain(has_other.then(|| Slice {
			color: OTHER_COLOR.into(),
			value: other,
		}))
		.collect::<Vec<_>>();
	// A watch may have counted more during a log than the phone did all day.
	let all = total.max(logged);
	let share = |amount: f64| amount / all.max(f64::MIN_POSITIVE);
	let percent = |amount: f64| match share(amount) * 100.0 {
		part if part < 1.0 => "<1%".to_owned(),
		part => format!("{part:.0}%"),
	};
	let current = text(total);
	let (number, unit) = current.rsplit_once(' ').unwrap_or((&current, ""));
	let goal_value = f64::from(goal);
	let label = if goal > 0 {
		format!("{current} of {}", text(goal_value))
	} else {
		current.clone()
	};
	rsx! {
		div { class: "fit-breakdown-total",
			Slices { slices, whole: goal_value, label,
				span { class: "hint", "Current" }
				strong { class: "fit-steps-count", "{number}" }
				span { class: "hint", "{unit}" }
			}
			if goal > 0 {
				p { class: "fit-breakdown-goal",
					{icon(if total >= goal_value { Icon::Check } else { Icon::Target }, 20)}
					strong { "Goal: {text(goal_value)}" }
					span { class: "hint",
						if total >= goal_value { "Reached" } else { "{text(goal_value - total)} to go" }
					}
				}
			}
		}
		if found.is_empty() {
			p { class: "hint", "No logged activity added to this." }
		}
		if !found.is_empty() || has_other {
			ul { class: "fit-breakdown", aria_label: "What it is made of",
				for (log, amount) in found {
					{
						let activity = data.activities.get(&log.activity);
						let start = time_format::clock(log.started_at.with_timezone(&Local), format);
						rsx! {
							li { key: "{log.id}",
								{parts::badge(activity, 36)}
								span { class: "food-row-text",
									strong { "{activity.name}" }
									span { class: "hint", "{start}" }
								}
								span { class: "food-entry-value fit-entry-value",
									strong { "{text(amount)}" }
									span { class: "hint", "{percent(amount)}" }
								}
								{bar(share(amount), &activity.color)}
							}
						}
					}
				}
				if has_other {
					li {
						span { class: "fit-badge fit-breakdown-other", "aria-hidden": "true", {icon(Icon::Steps, 22)} }
						span { class: "food-row-text",
							strong { "Other steps" }
							span { class: "hint", "Not counted by an activity" }
						}
						span { class: "food-entry-value fit-entry-value",
							strong { "{text(other)}" }
							span { class: "hint", "{percent(other)}" }
						}
						{bar(share(other), OTHER_COLOR)}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, TimeZone};
	use zenosyne_core::fitness::activity::{CYCLING, RUNNING};

	#[test]
	fn a_log_contributes_once_at_its_local_start_hour() {
		let mut ride = Workout::new(
			CYCLING,
			Local
				.with_ymd_and_hms(2026, 2, 7, 17, 48, 0)
				.unwrap()
				.to_utc(),
			Duration::minutes(40),
		);
		ride.distance_m = 6830.0;
		ride.energy_kcal = 155.3;
		let activities = Activities::default();
		let distance = logged_hours(&[&ride], &activities, Metric::Distance);
		let energy = logged_hours(&[&ride], &activities, Metric::Energy);
		assert_eq!(distance[17], ride.distance_m);
		assert_eq!(energy[17], ride.energy_kcal);
		assert_eq!(energy[18], 0.0);
		assert_eq!(distance.iter().sum::<f64>(), ride.distance_m);
	}

	#[test]
	fn only_what_added_to_a_total_is_in_its_breakdown() {
		let activities = Activities::default();
		let log = |activity, meters, counted| {
			let mut workout = Workout::new(activity, chrono::Utc::now(), Duration::minutes(40));
			workout.distance_m = meters;
			workout.repetitions = counted;
			workout
		};
		let ride = log(CYCLING, 9000.0, 3100);
		let (short, long) = (log(RUNNING, 2000.0, 2400), log(RUNNING, 5000.0, 6100));
		let logs = [&ride, &short, &long];
		let amounts = |metric| {
			contributors(&logs, &activities, metric)
				.into_iter()
				.map(|(_, amount)| amount)
				.collect::<Vec<_>>()
		};
		// Turns of the pedals are not steps.
		assert_eq!(amounts(Metric::Steps), [6100.0, 2400.0]);
		assert_eq!(amounts(Metric::Distance), [9000.0, 5000.0, 2000.0]);
		assert!(amounts(Metric::Energy).is_empty());
	}

	#[test]
	fn a_goal_fill_is_bounded_and_missing_data_is_not_a_goal_hit() {
		assert_eq!(goal_fill(Some(6000), 10_000), 60.0);
		assert_eq!(goal_fill(Some(11_000), 10_000), 100.0);
		assert_eq!(goal_fill(None, 10_000), 0.0);
		assert_eq!(goal_fill(Some(11_000), 0), 0.0);
	}
}

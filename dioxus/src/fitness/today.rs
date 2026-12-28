//! The selected day's totals, hourly chart and activity markers.

use chrono::{Local, Timelike};
use dioxus::prelude::*;
use zenosyne_core::fitness::{Units, Workout, units::trimmed};

use super::chart::{Bar, Bars};
use super::{Screen, Subject, Tracker, home, parts, steps};
use crate::food::widgets::{Dialog, Icon, icon, segments};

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
}

fn start_hour(workout: &Workout) -> usize {
	workout.started_at.with_timezone(&Local).hour() as usize
}

/// A log contributes its saved totals once, to the hour it started in. This
/// neither adds step-estimated distance nor invents when energy was burned.
fn logged_hours(workouts: &[&Workout], metric: Metric) -> [f64; 24] {
	let mut hours = [0.0; 24];
	for workout in workouts {
		hours[start_hour(workout)] += match metric {
			Metric::Distance => workout.distance_m,
			Metric::Energy => workout.energy_kcal,
			Metric::Steps => 0.0,
		};
	}
	hours
}

fn goal_fill(steps: Option<u32>, goal: u32) -> f64 {
	match (steps, goal) {
		(Some(steps), 1..) => 100.0 * f64::from(steps.min(goal)) / f64::from(goal),
		_ => 0.0,
	}
}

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
	let mut detail = use_signal(|| None::<Metric>);
	let mut cluster = use_signal(|| None::<usize>);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let units = tracker.units();
	let settings = tracker.settings();
	let chosen = chart();
	let logs: Vec<_> = data
		.workouts
		.iter()
		.filter(|workout| workout.date == data.date)
		.collect();
	let distances = logged_hours(&logs, Metric::Distance);
	let energy = logged_hours(&logs, Metric::Energy);
	let steps = data.steps_known.then_some(data.steps.steps);
	let goal = settings.step_goal;
	let value = |metric| match metric {
		Metric::Steps => steps.map_or("– steps".into(), |steps| {
			Metric::Steps.value(f64::from(steps), units).1
		}),
		Metric::Distance => Metric::Distance.value(distances.iter().sum(), units).1,
		Metric::Energy => Metric::Energy.value(energy.iter().sum(), units).1,
	};
	let steps_hours = data.steps.hours();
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
					format!("{h:02}")
				} else {
					String::new()
				},
				name: format!("{h:02}:00 to {:02}:00", h + 1),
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
						aria_label: format!("{}. {} details", value(metric), metric.label()),
						aria_haspopup: "dialog",
						onclick: move |_| detail.set(Some(metric)),
						if metric == Metric::Energy { {icon(Icon::Flame, 16)} }
						strong { "{value(metric)}" }
						{icon(Icon::Next, 16)}
					}
				}
			}
			h3 { "Day chart" }
			{segments("Day chart metric", Metric::ALL.map(|metric| (metric, metric.label())), Some(chosen), move |metric| {
				chart.set(metric);
				hour.set(None);
			})}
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
								let time = log.started_at.with_timezone(&Local).format("%H:%M");
								let count = group.len();
								let label = if count == 1 { format!("{}, {time}", activity.name) } else { format!("{count} activities, {:02}:00 to {:02}:00", bin * 2, bin * 2 + 2) };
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
		}
		if let Some(metric) = detail() {
			Dialog { title: metric.label(), on_close: move |_| detail.set(None),
				dl { class: "fit-stats fit-stats-large",
					{parts::stat("Total", &value(metric))}
					if metric == Metric::Steps && goal > 0 {
						{parts::stat("Daily goal", &format!("{} steps", steps::grouped(goal)))}
						if let Some(steps) = steps {
							{parts::stat("Progress", &if steps >= goal { "Goal reached".into() } else { format!("{} steps to go", steps::grouped(goal - steps)) })}
						}
					}
				}
				if metric == Metric::Steps {
					if let Some(steps) = steps {
						p { class: "hint", "About {units.distance(f64::from(steps) * settings.step_length_m)} from steps." }
					} else {
						p { class: "hint", "No step readings on this day." }
					}
					button { class: "btn", r#type: "button", onclick: move |_| { detail.set(None); tracker.compare(Subject::Steps); }, "Step statistics" }
				} else {
					p { class: "hint", "From this day's logged activities." }
					for log in logs.iter().filter(|log| match metric { Metric::Distance => log.distance_m > 0.0, _ => log.energy_kcal > 0.0 }) {
						{
							let amount = if metric == Metric::Distance { log.distance_m } else { log.energy_kcal };
							let contribution = metric.value(amount, units).1;
							rsx! {
								div { key: "{log.id}", class: "fit-day-breakdown",
									span { "{data.activities.get(&log.activity).name}" }
									strong { "{contribution}" }
								}
							}
						}
					}
				}
			}
		}
		if let Some(bin) = cluster() {
			Dialog { title: "Logged activities", on_close: move |_| cluster.set(None),
				for log in groups[bin].iter() {
					{home::logged_entry(log, data, tracker)}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, TimeZone};
	use zenosyne_core::fitness::activity::CYCLING;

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
		let distance = logged_hours(&[&ride], Metric::Distance);
		let energy = logged_hours(&[&ride], Metric::Energy);
		assert_eq!(distance[17], ride.distance_m);
		assert_eq!(energy[17], ride.energy_kcal);
		assert_eq!(energy[18], 0.0);
		assert_eq!(distance.iter().sum::<f64>(), ride.distance_m);
	}

	#[test]
	fn a_goal_fill_is_bounded_and_missing_data_is_not_a_goal_hit() {
		assert_eq!(goal_fill(Some(6000), 10_000), 60.0);
		assert_eq!(goal_fill(Some(11_000), 10_000), 100.0);
		assert_eq!(goal_fill(None, 10_000), 0.0);
		assert_eq!(goal_fill(Some(11_000), 0), 0.0);
	}
}

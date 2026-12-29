// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Fitness Tracker's charts: a number along a workout as a line, and
//! days, weeks or laps as bars. Each has one series, in the app's accent.

use dioxus::prelude::*;
use zenosyne_core::fitness::series::{self, Point};
use zenosyne_core::fitness::units::{clock, trimmed};

const WIDTH: f64 = 340.0;
const HEIGHT: f64 = 150.0;
const LEFT: f64 = 36.0;
const RIGHT: f64 = 6.0;
const TOP: f64 = 12.0;
const BOTTOM: f64 = 20.0;
/// More points than this are not told apart on a phone.
const POINTS: usize = 200;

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

/// The same for a stretch of time, in milliseconds.
fn time_step(span: i64) -> i64 {
	const STEPS: [i64; 14] = [
		5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14_400, 28_800,
	];
	STEPS
		.into_iter()
		.map(|seconds| seconds * 1000)
		.find(|step| span / step <= 4)
		.unwrap_or(86_400_000)
}

/// The lowest and highest line of an axis for values from `low` to `high`.
fn axis(low: f64, high: f64) -> (f64, f64, f64) {
	let step = step((high - low).max(high.abs() * 0.02));
	let bottom = (low / step).floor() * step;
	let top = (high / step).ceil() * step;
	(bottom, if top > bottom { top } else { bottom + step }, step)
}

/// A number along a workout. Sliding a finger over it picks a moment, which
/// the map and the other charts show too.
#[component]
pub fn Line(
	title: String,
	/// In the unit they are shown in, by milliseconds since the start.
	points: Vec<Point>,
	unit: String,
	/// How long the workout took, in milliseconds.
	length: i64,
	mean: Option<f64>,
	/// Moments with a name, such as where an interval began.
	#[props(default)]
	marks: Vec<(i64, String)>,
	picked: Signal<Option<i64>>,
	/// Whether the axis starts at 0.
	#[props(default = true)]
	from_zero: bool,
) -> Element {
	let points = series::thinned(&points, POINTS);
	let Some((low, high)) = series::range(&points) else {
		return rsx! {};
	};
	// GPS measures speed apart from where it is, so the mean over the distance
	// can be beyond every one of the speeds.
	let (low, high) = (low.min(mean.unwrap_or(low)), high.max(mean.unwrap_or(high)));
	let (bottom, top, step) = axis(if from_zero { low.min(0.0) } else { low }, high);
	let length = length.max(points.last().map_or(1, |point| point.t)).max(1);
	let base = HEIGHT - BOTTOM;
	let x = |t: i64| LEFT + (WIDTH - LEFT - RIGHT) * t as f64 / length as f64;
	let y = |value: f64| base - (base - TOP) * (value - bottom) / (top - bottom);
	let line = points
		.iter()
		.enumerate()
		.map(|(index, point)| {
			let to = if index == 0 { "M" } else { "L" };
			format!("{to}{:.1} {:.1}", x(point.t), y(point.value))
		})
		.collect::<Vec<_>>()
		.join(" ");
	let area = format!(
		"{line} L{:.1} {base} L{:.1} {base} Z",
		x(points[points.len() - 1].t),
		x(points[0].t)
	);
	let ticks =
		(0..=((top - bottom) / step).round() as usize).map(|index| bottom + index as f64 * step);
	let every = time_step(length);
	let times = (0..=length / every).map(|index| index * every);
	let value = |value: f64| format!("{} {unit}", trimmed(value, 1));
	let here = picked().and_then(|t| Some((t, series::at(&points, t)?)));
	let read = match (here, mean) {
		(Some((t, now)), _) => Some((value(now), format!("after {}", clock(t)))),
		(None, Some(mean)) => Some((value(mean), "on average".to_owned())),
		(None, None) => None,
	};
	rsx! {
		figure { class: "screen-chart fit-chart",
			figcaption { class: "fit-chart-head",
				span { "{title}" }
				if let Some((value, note)) = read {
					span { class: "fit-chart-read",
						strong { "{value}" }
						span { class: "hint", " {note}" }
					}
				}
			}
			div { class: "fit-chart-plot",
				svg {
					class: "screen-chart-svg",
					view_box: "0 0 {WIDTH} {HEIGHT}",
					"aria-hidden": "true",
					for tick in ticks {
						g { key: "{tick}",
							line {
								class: "screen-chart-grid",
								x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{y(tick):.1}", y2: "{y(tick):.1}",
							}
							text {
								class: "screen-chart-tick",
								x: "{LEFT - 6.0}", y: "{y(tick) + 3.5:.1}", text_anchor: "end",
								"{trimmed(tick, 2)}"
							}
						}
					}
					for (index, (t, name)) in marks.iter().enumerate() {
						g { key: "mark{index}",
							line {
								class: "fit-chart-mark",
								x1: "{x(*t):.1}", x2: "{x(*t):.1}", y1: "{TOP}", y2: "{base}",
							}
							text { class: "screen-chart-axis", x: "{x(*t) + 3.0:.1}", y: "{TOP + 7.0}", "{name}" }
						}
					}
					path { class: "food-chart-area", d: "{area}" }
					path { class: "food-chart-line", d: "{line}" }
					if let Some(mean) = mean {
						line {
							class: "screen-chart-reference",
							x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{y(mean):.1}", y2: "{y(mean):.1}",
						}
					}
					if let Some((t, now)) = here {
						line {
							class: "food-chart-cross",
							x1: "{x(t):.1}", x2: "{x(t):.1}", y1: "{TOP}", y2: "{base}",
						}
						circle { class: "food-chart-dot picked", cx: "{x(t):.1}", cy: "{y(now):.1}", r: "4" }
					}
					line {
						class: "screen-chart-baseline",
						x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{base}", y2: "{base}",
					}
					for t in times {
						text {
							key: "time{t}",
							class: "screen-chart-axis",
							x: "{x(t):.1}", y: "{HEIGHT - 5.0}",
							text_anchor: if t == 0 { "start" } else { "middle" },
							"{clock(t)}"
						}
					}
				}
				// Slides over the plot, and can be used with a keyboard or
				// without seeing the line.
				input {
					class: "fit-chart-slider",
					style: "--left:{LEFT / WIDTH * 100.0:.2}%;--right:{RIGHT / WIDTH * 100.0:.2}%;",
					r#type: "range",
					min: "0",
					max: "{length}",
					step: "1000",
					value: "{picked().unwrap_or(0)}",
					aria_label: "{title}, moment of the workout",
					"aria-valuetext": match here {
						Some((t, now)) => format!("{} after {}", value(now), clock(t)),
						None => "No moment picked".to_owned(),
					},
					oninput: move |event| {
						if let Ok(t) = event.value().parse::<f64>() {
							picked.set(Some(t as i64));
						}
					},
				}
			}
		}
	}
}

/// How the numbers beside the bars are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scale {
	#[default]
	Number,
	/// Minutes into the day, as 14:30.
	Day,
	/// Seconds, as 5:30.
	Pace,
	/// How long something took, in seconds, as 5:30.
	Time,
}

impl Scale {
	fn step(self, span: f64) -> f64 {
		match self {
			Self::Number => step(span),
			Self::Day | Self::Pace => [15.0, 30.0, 60.0, 120.0, 180.0, 360.0, 720.0]
				.into_iter()
				.find(|step| span / step <= 4.0)
				.unwrap_or(1440.0),
			Self::Time => time_step((span * 1000.0).ceil() as i64) as f64 / 1000.0,
		}
	}

	fn tick(self, value: f64) -> String {
		match self {
			Self::Number if value >= 10_000.0 => format!("{}k", trimmed(value / 1000.0, 1)),
			Self::Number => trimmed(value, 2),
			Self::Time if value >= 3600.0 => clock((value * 1000.0) as i64),
			Self::Day | Self::Pace | Self::Time => {
				let value = value.round() as i64;
				format!("{}:{:02}", value / 60, value % 60)
			}
		}
	}
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bar {
	/// Under the bar. Leave it out where there is no room.
	pub label: String,
	/// What it stands for, and its number, in full.
	pub name: String,
	pub text: String,
	pub value: f64,
	/// For what is not added up: the lowest and highest beside the mean.
	pub range: Option<(f64, f64)>,
	/// Whether there is anything to show.
	pub known: bool,
}

/// Bars beside each other. Those there is no room for are scrolled to.
#[component]
pub fn Bars(
	title: String,
	bars: Vec<Bar>,
	#[props(default)] scale: Scale,
	/// Turns the names under the bars on their side, so that each has one.
	#[props(default)]
	turned: bool,
	#[props(default)] goal: Option<(String, f64)>,
	#[props(default)] picked: Option<usize>,
	#[props(default)] on_pick: Option<EventHandler<usize>>,
) -> Element {
	let known = || bars.iter().filter(|bar| bar.known);
	let ranges = known().any(|bar| bar.range.is_some());
	let high = known()
		.map(|bar| bar.range.map_or(bar.value, |(_, high)| high))
		// With room for its name over the line.
		.chain(goal.iter().map(|(_, goal)| *goal * 1.05))
		.fold(0.0, f64::max);
	let low = if ranges {
		known()
			.map(|bar| bar.range.map_or(bar.value, |(low, _)| low))
			.fold(f64::INFINITY, f64::min)
			.min(high)
	} else {
		0.0
	};
	let nothing = known().next().is_none();
	let every = if nothing {
		1.0
	} else {
		scale.step((high - low).max(high * 0.05))
	};
	let bottom = (low / every).floor() * every;
	let top = ((high / every).ceil() * every).max(bottom + every);
	let share = |value: f64| ((value - bottom) / (top - bottom) * 100.0).clamp(0.0, 100.0);
	let ticks: Vec<f64> = (0..=((top - bottom) / every).round() as usize)
		.map(|index| bottom + index as f64 * every)
		// Without anything to measure there is only the ground.
		.take(if nothing && goal.is_none() {
			1
		} else {
			usize::MAX
		})
		.collect();
	let count = bars.len();
	rsx! {
		figure {
			class: "fit-bars",
			"data-turned": turned.to_string(),
			role: "group", aria_label: "{title}",
			div { class: "fit-bars-axis", "aria-hidden": "true",
				for tick in ticks {
					span { key: "{tick}", style: "bottom:{share(tick):.1}%", "{scale.tick(tick)}" }
				}
			}
			div {
				class: "fit-bars-scroll",
				// The latest are at the end.
				onmounted: move |_| {
					let _ = document::eval(
						"for (const e of document.querySelectorAll('.fit-bars-scroll')) e.scrollLeft = e.scrollWidth;",
					);
				},
				div { class: "fit-bars-row", style: "--count:{count};",
					if let Some((name, goal)) = &goal {
						i {
							class: "fit-bars-goal",
							style: "bottom:calc(var(--labels) + (100% - var(--labels)) * {share(*goal) / 100.0:.4})",
							"aria-hidden": "true",
							span { "{name}" }
						}
					}
					for (index, bar) in bars.into_iter().enumerate() {
						button {
							key: "{index}",
							class: "fit-bar",
							r#type: "button",
							disabled: on_pick.is_none(),
							aria_pressed: (picked == Some(index)).to_string(),
							aria_label: "{bar.name}: {bar.text}",
							title: "{bar.name}: {bar.text}",
							onclick: move |_| {
								if let Some(on_pick) = on_pick {
									on_pick.call(index);
								}
							},
							span { class: "fit-bar-plot",
								if bar.known {
									if let Some((low, high)) = bar.range {
										i {
											class: "fit-bar-range",
											style: "bottom:{share(low):.1}%;height:{(share(high) - share(low)).max(2.0):.1}%",
										}
										i { class: "fit-bar-mean", style: "bottom:{share(bar.value):.1}%" }
									} else {
										i { class: "fit-bar-part", style: "height:{share(bar.value).max(1.0):.1}%" }
									}
								}
							}
							span { class: "fit-bar-label", "{bar.label}" }
						}
					}
				}
			}
		}
	}
}

/// A part of a total.
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
	pub color: String,
	pub value: f64,
}

/// How far around the ring each slice starts and how long it is, both from 0
/// to 1. The ring is as much as `whole`, or as the slices where they are more.
fn arcs(slices: &[Slice], whole: f64) -> Vec<(f64, f64)> {
	let sum: f64 = slices.iter().map(|slice| slice.value).sum();
	let whole = sum.max(whole).max(f64::MIN_POSITIVE);
	let mut from = 0.0;
	slices
		.iter()
		.map(|slice| {
			let part = slice.value / whole;
			let start = from;
			from += part;
			(start, part)
		})
		.collect()
}

/// What a total is made of, around it as a ring. What is left of `whole`
/// stays empty.
#[component]
pub fn Slices(slices: Vec<Slice>, whole: f64, label: String, children: Element) -> Element {
	const SIZE: f64 = 172.0;
	const STROKE: f64 = 16.0;
	/// Between two slices, so that alike colors are told apart.
	const GAP: f64 = 2.0;
	let middle = SIZE / 2.0;
	let radius = (SIZE - STROKE) / 2.0;
	let around = std::f64::consts::TAU * radius;
	let gap = if slices.len() > 1 { GAP } else { 0.0 };
	let arcs = arcs(&slices, whole);
	rsx! {
		div {
			class: "food-ring",
			style: "width:{SIZE}px;height:{SIZE}px;",
			role: "img",
			aria_label: label,
			svg {
				width: "{SIZE}", height: "{SIZE}", view_box: "0 0 {SIZE} {SIZE}",
				"aria-hidden": "true",
				circle {
					class: "food-ring-track",
					cx: "{middle}", cy: "{middle}", r: "{radius}", stroke_width: "{STROKE}",
				}
				for (index, (slice, (from, part))) in slices.iter().zip(arcs).enumerate() {
					circle {
						key: "{index}",
						cx: "{middle}", cy: "{middle}", r: "{radius}", stroke_width: "{STROKE}",
						style: "stroke:{slice.color}",
						stroke_dasharray: "{(around * part - gap).max(1.0):.2} {around:.2}",
						transform: "rotate({360.0 * from - 90.0:.2} {middle} {middle})",
					}
				}
			}
			div { class: "food-ring-middle", {children} }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn slices_go_around_as_far_as_the_goal_or_all_the_way() {
		let slices = [30.0, 10.0].map(|value| Slice {
			color: String::new(),
			value,
		});
		assert_eq!(arcs(&slices, 80.0), [(0.0, 0.375), (0.375, 0.125)]);
		assert_eq!(arcs(&slices, 20.0), [(0.0, 0.75), (0.75, 0.25)]);
		assert_eq!(arcs(&slices, 0.0), [(0.0, 0.75), (0.75, 0.25)]);
	}

	#[test]
	fn axes_have_round_steps_around_what_they_show() {
		assert_eq!(axis(0.0, 13.2), (0.0, 15.0, 5.0));
		assert_eq!(axis(212.0, 388.0), (200.0, 400.0, 50.0));
		// Flat ground still has a line above and below.
		let (low, high, _) = axis(80.0, 80.0);
		assert!(low <= 80.0 && high > low);
		assert_eq!(time_step(25 * 60_000), 600_000);
		assert_eq!(time_step(0), 5_000);
		assert_eq!(Scale::Time.step(290.0), 60.0);
		assert_eq!(Scale::Time.tick(299.0), "4:59");
		assert_eq!(Scale::Time.tick(4500.0), "1:15:00");
		assert_eq!(Scale::Day.tick(870.0), "14:30");
		assert_eq!(Scale::Number.tick(12_500.0), "12.5k");
	}
}

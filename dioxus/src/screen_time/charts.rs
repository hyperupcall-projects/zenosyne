//! Screen time's charts, drawn as SVG the way the habit charts are.
//!
//! Each is one series, so the column picked out is in the accent and the
//! rest in a quieter step of it; nothing is told apart by color alone. A tap
//! picks a column (the phone's hover), its value shows under the chart, and
//! every chart has its numbers in a table too.

use dioxus::prelude::*;
use zenosyne_core::screen_time::duration_label;

/// What a chart's numbers are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
	/// Milliseconds.
	Duration,
	Count,
}

impl Unit {
	pub fn label(self, value: u64) -> String {
		match self {
			Self::Duration => duration_label(value),
			Self::Count => value.to_string(),
		}
	}

	/// A round step that splits `max` into at most four parts.
	fn step(self, max: u64) -> u64 {
		let steps: &[u64] = match self {
			Self::Duration => &[
				60_000, 120_000, 300_000, 600_000, 900_000, 1_800_000, 3_600_000, 7_200_000,
				10_800_000, 14_400_000, 21_600_000,
			],
			Self::Count => &[
				1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1_000, 2_000, 5_000,
			],
		};
		steps
			.iter()
			.copied()
			.find(|step| max.div_ceil(*step) <= 4)
			.unwrap_or_else(|| max.div_ceil(4).max(1))
	}

	fn tick(self, value: u64) -> String {
		match self {
			Self::Duration if value >= 3_600_000 && value.is_multiple_of(3_600_000) => {
				format!("{}h", value / 3_600_000)
			}
			Self::Duration => duration_label(value),
			Self::Count => value.to_string(),
		}
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
	/// Under the column; empty leaves it unlabeled.
	pub axis: String,
	/// What it is, in the readout and table: "Mon 21 Dec".
	pub name: String,
	/// Missing measurements are shown as "No data".
	pub value: Option<u64>,
}

impl Column {
	fn reading(&self, unit: Unit) -> String {
		self.value
			.map_or_else(|| "No data".to_owned(), |value| unit.label(value))
	}
}

const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 150.0;
const LEFT: f32 = 38.0;
const RIGHT: f32 = 6.0;
const TOP: f32 = 14.0;
const BOTTOM: f32 = 20.0;

fn fmt(value: f32) -> String {
	format!("{value:.1}")
}

/// A column grown from the baseline, with its top corners rounded.
fn column_path(x: f32, width: f32, top: f32, base: f32) -> String {
	let height = base - top;
	let radius = 4.0_f32.min(width / 2.0).min(height);
	format!(
		"M{} {} V{} Q{} {} {} {} H{} Q{} {} {} {} V{} Z",
		fmt(x),
		fmt(base),
		fmt(top + radius),
		fmt(x),
		fmt(top),
		fmt(x + radius),
		fmt(top),
		fmt(x + width - radius),
		fmt(x + width),
		fmt(top),
		fmt(x + width),
		fmt(top + radius),
		fmt(base),
	)
}

/// Columns over time or the hours of a day. `reference` draws a dashed
/// line across, with its name and value: the daily average.
#[component]
pub fn Columns(
	title: String,
	columns: Vec<Column>,
	unit: Unit,
	selected: Option<usize>,
	#[props(default)] reference: Option<(String, u64)>,
	on_select: EventHandler<usize>,
) -> Element {
	let count = columns.len().max(1);
	let highest = columns
		.iter()
		.filter_map(|column| column.value)
		.chain(reference.as_ref().map(|(_, value)| *value))
		.max()
		.unwrap_or(0)
		.max(1);
	let step = unit.step(highest);
	let top_value = highest.div_ceil(step) * step;
	let plot_width = WIDTH - LEFT - RIGHT;
	let base = HEIGHT - BOTTOM;
	let y = |value: u64| base - (value as f32 / top_value as f32) * (base - TOP);
	let slot = plot_width / count as f32;
	let bar = (slot * 0.62).clamp(2.0, 24.0);
	let ticks: Vec<u64> = (0..=top_value / step).map(|index| index * step).collect();
	let readout = selected.and_then(|index| columns.get(index)).cloned();
	rsx! {
		figure { class: "screen-chart",
			svg {
				class: "screen-chart-svg",
				view_box: "0 0 {WIDTH} {HEIGHT}",
				role: "group",
				"aria-label": "{title}",
				for tick in ticks.iter().copied() {
					g { key: "{tick}",
						line {
							class: "screen-chart-grid",
							x1: "{LEFT}", x2: "{WIDTH - RIGHT}",
							y1: "{fmt(y(tick))}", y2: "{fmt(y(tick))}",
						}
						text {
							class: "screen-chart-tick",
							x: "{LEFT - 6.0}", y: "{fmt(y(tick) + 3.5)}",
							text_anchor: "end",
							"{unit.tick(tick)}"
						}
					}
				}
				for (index, column) in columns.iter().enumerate() {
					{
						let x = LEFT + index as f32 * slot + (slot - bar) / 2.0;
						let picked = selected == Some(index);
						let label = format!("{}: {}", column.name, column.reading(unit));
						rsx! {
							g { key: "{index}",
								if let Some(value) = column.value.filter(|value| *value > 0) {
									path {
										class: if picked { "screen-chart-bar picked" } else { "screen-chart-bar" },
										d: column_path(x, bar, y(value), base),
									}
								}
								if !column.axis.is_empty() {
									text {
										class: if picked { "screen-chart-axis picked" } else { "screen-chart-axis" },
										x: "{fmt(x + bar / 2.0)}", y: "{HEIGHT - 5.0}",
										text_anchor: "middle",
										"{column.axis}"
									}
								}
								// The tap target is the whole slot, not just the column.
								rect {
									class: "screen-chart-hit",
									x: "{fmt(LEFT + index as f32 * slot)}", y: "0",
									width: "{fmt(slot)}", height: "{base}",
									role: "button",
									tabindex: "0",
									"aria-label": "{label}",
									"aria-pressed": picked.to_string(),
									onclick: move |_| on_select.call(index),
									onkeydown: move |event: KeyboardEvent| {
										if event.key() == Key::Enter || event.key() == Key::Character(" ".into()) {
											on_select.call(index);
										}
									},
									title { "{label}" }
								}
							}
						}
					}
				}
				if let Some((name, value)) = reference.clone() {
					line {
						class: "screen-chart-reference",
						x1: "{LEFT}", x2: "{WIDTH - RIGHT}",
						y1: "{fmt(y(value))}", y2: "{fmt(y(value))}",
					}
					text {
						class: "screen-chart-reference-label",
						x: "{WIDTH - RIGHT}", y: "{fmt(y(value) - 4.0)}",
						text_anchor: "end",
						"{name} {unit.label(value)}"
					}
				}
				line { class: "screen-chart-baseline", x1: "{LEFT}", x2: "{WIDTH - RIGHT}", y1: "{base}", y2: "{base}" }
			}
			figcaption { class: "screen-chart-readout", aria_live: "polite",
				if let Some(column) = readout {
					strong { "{column.reading(unit)}" }
					span { " · {column.name}" }
				} else {
					span { "{title}" }
				}
			}
			details { class: "screen-chart-table",
				summary { "Show as a table" }
				table {
					tbody {
						for (index, column) in columns.iter().enumerate() {
							tr { key: "{index}",
								th { scope: "row", "{column.name}" }
								td { "{column.reading(unit)}" }
							}
						}
					}
				}
			}
		}
	}
}

/// How full a meter is, which its color says along with its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
	Fine,
	Close,
	Over,
}

impl Level {
	pub fn of(value: u64, limit: u64) -> Self {
		if limit == 0 || value >= limit {
			Self::Over
		} else if value * 5 >= limit * 4 {
			Self::Close
		} else {
			Self::Fine
		}
	}

	fn class(self) -> &'static str {
		match self {
			Self::Fine => "fine",
			Self::Close => "close",
			Self::Over => "over",
		}
	}
}

/// A thin bar for a share of a limit or of the day, its track a lighter step
/// of the same color.
#[component]
pub fn Meter(
	share: f32,
	#[props(default)] level: Option<Level>,
	#[props(default)] color: Option<String>,
) -> Element {
	let width = (share.clamp(0.0, 1.0) * 100.0).round();
	let class = match level {
		Some(level) => format!("screen-meter {}", level.class()),
		None => "screen-meter".to_owned(),
	};
	let style = color
		.map(|color| format!("--meter:{color};"))
		.unwrap_or_default();
	rsx! {
		span { class: "{class}", style: "{style}", aria_hidden: "true",
			span { class: "screen-meter-fill", style: "width:{width}%;" }
		}
	}
}

/// A figure with its label, and how it compares.
#[component]
pub fn StatTile(label: String, value: String, #[props(default)] note: Option<String>) -> Element {
	rsx! {
		div { class: "screen-stat",
			span { class: "screen-stat-label", "{label}" }
			span { class: "screen-stat-value", "{value}" }
			if let Some(note) = note {
				span { class: "screen-stat-note", "{note}" }
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn axes_take_round_steps() {
		assert_eq!(Unit::Duration.step(3 * 3_600_000 + 1), 3_600_000);
		assert_eq!(Unit::Duration.step(25 * 60_000), 600_000);
		assert_eq!(Unit::Count.step(37), 10);
		assert_eq!(Unit::Count.step(3), 1);
		assert_eq!(Unit::Duration.tick(7_200_000), "2h");
		assert_eq!(Unit::Duration.tick(1_800_000), "30m");
	}

	#[test]
	fn meters_warn_from_four_fifths() {
		assert_eq!(Level::of(10, 100), Level::Fine);
		assert_eq!(Level::of(80, 100), Level::Close);
		assert_eq!(Level::of(100, 100), Level::Over);
	}

	#[test]
	fn columns_round_only_their_tops() {
		let path = column_path(10.0, 20.0, 50.0, 130.0);
		assert!(path.starts_with("M10.0 130.0 V54.0"), "{path}");
		assert!(path.ends_with("V130.0 Z"), "{path}");
		// A column shorter than the radius is rounded only as far as it is tall.
		assert!(column_path(0.0, 20.0, 128.0, 130.0).contains("V130.0 Q0.0 128.0 2.0 128.0"));
	}
}

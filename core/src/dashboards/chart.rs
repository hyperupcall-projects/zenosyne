//! Charts as shapes, which both apps draw as they are: the desktop on a
//! canvas, the phone as an SVG.
//!
//! What everything looks like follows a few rules. There is one axis. Marks
//! are thin, and the grid stays behind them. Color tells which metric it is,
//! always in the same order, and never says anything by itself: there is a
//! legend, a tooltip and a table for every chart. Text is never in the color
//! of a mark.

use chrono::{Datelike, NaiveDate};
use iced_core::Color;

use super::WidgetKind;
use super::view::{Chart, Content, Goal, Heatmap, Number, SHADES};
use crate::metrics::{Bucket, Period, Point, State, Unit};

/// What a shape is drawn in. The apps turn it into a color of the theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ink {
	/// The metric with this place on the chart.
	Series(u8),
	/// The same, for what is not over yet or lies behind.
	Faint(u8),
	/// The same, as a wash under a line.
	Wash(u8),
	/// A shade of a heatmap, 0 for none.
	Shade(u8),
	Grid,
	Text,
	Quiet,
	/// The card under the chart, for rings and gaps.
	Card,
	/// A rule: the line it draws, and the band between two.
	Rule,
	Band,
	/// It was kept.
	Met,
}

/// The series colors, in the order they are given out, in a light theme and a
/// dark one. They were checked against every card color of the app for color
/// blindness and contrast.
const SERIES: [(u32, u32); 4] = [
	(0x257DE0, 0x338CED),
	(0xF47230, 0xE76624),
	(0x00B894, 0x00A888),
	(0xF2A600, 0xD28E05),
];
/// From a little to a lot. The most is what stands out from the card most.
const SHADES_LIGHT: [u32; SHADES as usize] = [0xCCE3FD, 0x9DC8F7, 0x6AABF1, 0x257DE0, 0x1757AC];
const SHADES_DARK: [u32; SHADES as usize] = [0x0F4A96, 0x1B64BE, 0x338CED, 0x6AABF1, 0xB6D5F8];
const MET: (u32, u32) = (0x008A17, 0x0AAC23);

fn hex(value: u32) -> Color {
	let [_, r, g, b] = value.to_be_bytes();
	Color::from_rgb8(r, g, b)
}

/// The colors of the theme that inks are made of.
#[derive(Debug, Clone, Copy)]
pub struct Surface {
	pub card: Color,
	pub text: Color,
	pub quiet: Color,
	pub dark: bool,
}

impl Ink {
	pub fn color(self, on: &Surface) -> Color {
		let pick = |(light, dark): (u32, u32)| hex(if on.dark { dark } else { light });
		let series = |place: u8| pick(SERIES[usize::from(place) % SERIES.len()]);
		match self {
			Self::Series(place) => series(place),
			Self::Faint(place) => series(place).scale_alpha(0.45),
			Self::Wash(place) => series(place).scale_alpha(0.12),
			Self::Shade(0) => on.text.scale_alpha(0.07),
			Self::Shade(shade) => {
				let shades = if on.dark { SHADES_DARK } else { SHADES_LIGHT };
				hex(shades[usize::from(shade.min(SHADES) - 1)])
			}
			Self::Grid => on.text.scale_alpha(0.10),
			Self::Text => on.text,
			Self::Quiet => on.quiet,
			Self::Card => on.card,
			Self::Rule => on.quiet,
			Self::Band => on.text.scale_alpha(0.06),
			Self::Met => pick(MET),
		}
	}

	/// What can be read on it.
	pub fn on(self, on: &Surface) -> Color {
		crate::calendar::colors::on_color(self.color(on))
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
	Start,
	Middle,
	End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
	Rect {
		x: f32,
		y: f32,
		width: f32,
		height: f32,
		/// Of the upper corners, and of the lower ones.
		round: (f32, f32),
		ink: Ink,
	},
	/// An outline alone.
	Frame {
		x: f32,
		y: f32,
		width: f32,
		height: f32,
		round: f32,
		ink: Ink,
	},
	Path {
		points: Vec<(f32, f32)>,
		width: f32,
		dashed: bool,
		ink: Ink,
	},
	/// The ground between a line and `base`.
	Area {
		points: Vec<(f32, f32)>,
		base: f32,
		ink: Ink,
	},
	Dot {
		x: f32,
		y: f32,
		radius: f32,
		ink: Ink,
		/// Whether a ring of the card's color sets it off from a line.
		ring: bool,
	},
	/// One line of text, centered on `y`.
	Text {
		x: f32,
		y: f32,
		text: String,
		size: f32,
		align: Align,
		ink: Ink,
		/// Whether the card's color is behind it, so that it can be read over
		/// a line.
		backed: bool,
	},
}

/// What is told about one place on a chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
	/// Where the pointer has to be.
	pub x: f32,
	pub y: f32,
	pub width: f32,
	pub height: f32,
	/// Where the marks it tells about are.
	pub marks: Vec<(f32, f32, Ink)>,
	/// How far down a line through them goes from the top, if there is one.
	pub crosshair: Option<f32>,
	pub title: String,
	/// A value and what it is of. The ink marks which one it is.
	pub rows: Vec<(Option<Ink>, String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
	pub width: f32,
	pub height: f32,
	pub shapes: Vec<Shape>,
	pub spots: Vec<Spot>,
}

impl Drawing {
	/// The spot under a point.
	pub fn spot(&self, x: f32, y: f32) -> Option<usize> {
		self.spots.iter().position(|spot| {
			(spot.x..spot.x + spot.width).contains(&x)
				&& (spot.y..spot.y + spot.height).contains(&y)
		})
	}

	fn text(&mut self, x: f32, y: f32, text: impl Into<String>, align: Align, ink: Ink) {
		self.shapes.push(Shape::Text {
			x,
			y,
			text: text.into(),
			size: TEXT,
			align,
			ink,
			backed: false,
		});
	}

	fn across(&mut self, y: f32, from: f32, ink: Ink, width: f32, dashed: bool) {
		self.shapes.push(Shape::Path {
			points: vec![(from, y), (self.width, y)],
			width,
			dashed,
			ink,
		});
	}
}

/// The size of the text on a chart.
pub const TEXT: f32 = 11.0;
/// How long the pieces of a dashed line are, and how far apart.
pub const DASH: (f32, f32) = (6.0, 4.0);
/// The widest a bar gets.
const BAR: f32 = 24.0;
/// The room between marks that touch otherwise.
const GAP: f32 = 2.0;
const ROUND: f32 = 4.0;
const LINE: f32 = 2.0;

/// About how wide `text` is at `size`, which is close enough to leave room.
pub fn text_width(text: &str, size: f32) -> f32 {
	text.chars().count() as f32 * size * 0.56
}

/// The shapes of what a widget shows. Nothing for one that is only words.
pub fn draw(content: &Content, width: f32, height: f32) -> Drawing {
	match content {
		Content::Number(number) => spark(number, width, height),
		Content::Chart(chart) => plot(chart, width, height),
		Content::Heatmap(heatmap) => squares(heatmap, width, height),
		Content::Goal(goal) => strip(goal, width, height),
		Content::Note(_) | Content::Nothing(_) => Drawing {
			width,
			height,
			..Drawing::default()
		},
	}
}

impl WidgetKind {
	/// What it looks like, in small.
	pub fn picture(self) -> Drawing {
		let mut drawing = Drawing {
			width: 40.0,
			height: 26.0,
			..Drawing::default()
		};
		let rect = |x, y, width, height, round, ink| Shape::Rect {
			x,
			y,
			width,
			height,
			round,
			ink,
		};
		match self {
			Self::Number => drawing.shapes.push(Shape::Text {
				x: 20.0,
				y: 13.0,
				text: "42".into(),
				size: 22.0,
				align: Align::Middle,
				ink: Ink::Series(0),
				backed: false,
			}),
			Self::Line => {
				let points = vec![(2.0, 21.0), (11.0, 12.0), (20.0, 16.0), (38.0, 4.0)];
				drawing.shapes.push(Shape::Area {
					points: points.clone(),
					base: 25.0,
					ink: Ink::Wash(0),
				});
				drawing.shapes.push(Shape::Path {
					points,
					width: LINE,
					dashed: false,
					ink: Ink::Series(0),
				});
			}
			Self::Bars => {
				for (place, height) in [10.0, 18.0, 13.0, 23.0].into_iter().enumerate() {
					let x = 3.0 + place as f32 * 9.0;
					let round = (2.0, 0.0);
					let bar = rect(x, 25.0 - height, 7.0, height, round, Ink::Series(0));
					drawing.shapes.push(bar);
				}
			}
			Self::Heatmap => {
				for (place, shade) in [1, 3, 0, 2, 5, 4, 1, 2, 4, 3, 2, 5, 0, 3, 4]
					.into_iter()
					.enumerate()
				{
					let (x, y) = ((place % 5) as f32 * 8.0, (place / 5) as f32 * 8.0);
					let shade = Ink::Shade(shade);
					let square = rect(x + 0.5, y + 1.5, 7.0, 7.0, (2.0, 2.0), shade);
					drawing.shapes.push(square);
				}
			}
			Self::Goal => {
				for (place, met) in [true, true, false, true].into_iter().enumerate() {
					let x = 1.0 + place as f32 * 10.0;
					let (y, size, round) = (8.0, 8.0, 2.5);
					drawing.shapes.push(if met {
						rect(x, y, size, size, (round, round), Ink::Met)
					} else {
						Shape::Frame {
							x: x + 0.5,
							y: y + 0.5,
							width: size - 1.0,
							height: size - 1.0,
							round,
							ink: Ink::Quiet,
						}
					});
				}
			}
			Self::Note => {
				for (y, width) in [(5.0, 24.0), (12.0, 34.0), (19.0, 29.0)] {
					let line = rect(3.0, y, width, 3.0, (1.5, 1.5), Ink::Quiet);
					drawing.shapes.push(line);
				}
			}
		}
		drawing
	}
}

/// What the colors of a chart stand for. Nothing when there is only one.
pub fn legend(chart: &Chart) -> Vec<(Ink, String)> {
	if chart.average.is_some() {
		return vec![
			(Ink::Faint(0), chart.series[0].name.clone()),
			(Ink::Series(0), super::view::AVERAGE.into()),
		];
	}
	if chart.series.len() < 2 {
		return Vec::new();
	}
	chart
		.series
		.iter()
		.enumerate()
		.map(|(place, series)| (Ink::Series(place as u8), series.name.clone()))
		.collect()
}

/// Round numbers from at or below `low` to at or above `high`, about `count`
/// of them.
pub fn ticks(low: f64, high: f64, count: usize, unit: &Unit) -> Vec<f64> {
	let range = (high - low).max(f64::MIN_POSITIVE);
	let rough = range / count.max(1) as f64;
	let step = match unit {
		Unit::Minute if rough > 1.0 => clock_step(rough),
		Unit::Hour if rough < 1.0 => clock_step(rough * 60.0) / 60.0,
		_ => round_step(rough),
	};
	let (first, last) = ((low / step).floor(), (high / step).ceil());
	(0..=(last - first).max(1.0) as usize)
		.map(|index| (first + index as f64) * step)
		.collect()
}

/// The next of 1, 2, 5, 10, 20… from `rough` on.
fn round_step(rough: f64) -> f64 {
	let power = 10_f64.powf(rough.log10().floor());
	let of = |times: f64| times * power;
	[of(1.0), of(2.0), of(5.0)]
		.into_iter()
		.find(|step| *step >= rough * 0.999)
		.unwrap_or(of(10.0))
}

/// The same for minutes, which are round at 15, 30 and whole hours.
fn clock_step(rough: f64) -> f64 {
	[
		2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 180.0, 240.0, 360.0, 480.0, 720.0,
	]
	.into_iter()
	.find(|step| *step >= rough * 0.999)
	.unwrap_or_else(|| round_step(rough / 60.0) * 60.0)
}

/// A number on the axis. Its unit is said once, above the chart, except for
/// time, which reads as "2h".
fn tick_label(unit: &Unit, value: f64) -> String {
	match unit {
		Unit::Minute | Unit::Hour if value == 0.0 => "0".into(),
		Unit::Minute | Unit::Hour | Unit::Percent => unit.show(value),
		_ => unit.number(value),
	}
}

/// What a period is called under the axis.
fn period_label(period: Period, bucket: Bucket, days: usize) -> String {
	match bucket {
		Bucket::Month if period.start.month() == 1 => period.start.format("%Y").to_string(),
		Bucket::Month => period.start.format("%b").to_string(),
		Bucket::Day if days <= 7 => period.start.format("%a").to_string(),
		_ => period.start.format("%b %-d").to_string(),
	}
}

/// Labels under evenly wide slots, the last one always and as many of the
/// others as there is room for.
fn label_slots(labels: &[String], slot: f32) -> Vec<usize> {
	let widest = labels
		.iter()
		.map(|label| text_width(label, TEXT))
		.fold(0.0, f32::max);
	let every = (((widest + 10.0) / slot.max(0.1)).ceil() as usize).max(1);
	(0..labels.len()).rev().step_by(every).collect()
}

fn spot_value(unit: &Unit, value: Option<f64>) -> String {
	value.map_or_else(|| "No data".to_owned(), |value| unit.show(value))
}

/// Whether there may be more to come in `period`.
fn is_open(point: &Point, today: NaiveDate) -> bool {
	point.open || point.period.contains(today)
}

fn plot(chart: &Chart, width: f32, height: f32) -> Drawing {
	let mut drawing = Drawing {
		width,
		height,
		..Drawing::default()
	};
	let count = chart
		.series
		.iter()
		.map(|series| series.points.len())
		.max()
		.unwrap_or_default();
	if count == 0 || width < 40.0 || height < 40.0 {
		return drawing;
	}

	// The axis: every value, and the rule they are held against.
	let mut low = f64::INFINITY;
	let mut high = f64::NEG_INFINITY;
	let mut widen = |value: f64| {
		low = low.min(value);
		high = high.max(value);
	};
	for value in chart
		.series
		.iter()
		.flat_map(|series| series.points.iter().filter_map(|point| point.value))
		.chain(chart.average.iter().flatten().filter_map(|value| *value))
	{
		widen(value);
	}
	if let Some(rule) = &chart.rule {
		rule.low.into_iter().chain(rule.high).for_each(&mut widen);
	}
	if chart.from_zero {
		widen(0.0);
	}
	if high <= low {
		// One value alone: some room around it.
		let room = if low == 0.0 {
			1.0
		} else {
			(low.abs() * 0.02).max(0.5)
		};
		high = low + room;
		if !chart.from_zero {
			low -= room;
		}
	}
	const BOTTOM: f32 = 18.0;
	/// Leaves the newest day's name about where its day is.
	const RIGHT: f32 = 8.0;
	const TOP: f32 = 7.0;
	let lines = ((height / 45.0) as usize).clamp(2, 6);
	let ticks = ticks(low, high, lines, &chart.unit);
	let (low, high) = (ticks[0], ticks[ticks.len() - 1]);
	let labels: Vec<String> = ticks
		.iter()
		.map(|tick| tick_label(&chart.unit, *tick))
		.collect();
	let left = labels
		.iter()
		.map(|label| text_width(label, TEXT))
		.fold(0.0, f32::max)
		+ 8.0;
	let floor = height - BOTTOM;
	let y = move |value: f64| {
		let share = ((value - low) / (high - low)) as f32;
		floor - share * (floor - TOP)
	};
	for (tick, label) in ticks.iter().zip(labels) {
		drawing.across(y(*tick), left, Ink::Grid, 1.0, false);
		drawing.text(left - 6.0, y(*tick), label, Align::End, Ink::Quiet);
	}

	let slot = (width - RIGHT - left) / count as f32;
	let center = move |index: usize| left + (index as f32 + 0.5) * slot;
	let names: Vec<String> = chart.series[0]
		.points
		.iter()
		.map(|point| period_label(point.period, chart.bucket, count))
		.collect();
	// From the newest on, which is always named. One pushed in from the edge
	// can leave too little room for its neighbor.
	let mut room = width;
	for index in label_slots(&names, slot) {
		let half = text_width(&names[index], TEXT) / 2.0;
		let least = left + half - 4.0;
		let x = center(index).clamp(least, (width - half).max(least));
		if x + half > room {
			continue;
		}
		room = x - half - 4.0;
		let name = names[index].clone();
		drawing.text(x, height - 7.0, name, Align::Middle, Ink::Quiet);
	}

	if let Some(rule) = &chart.rule
		&& let (Some(low), Some(high)) = (rule.low, rule.high)
	{
		drawing.shapes.push(Shape::Rect {
			x: left,
			y: y(high),
			width: width - left,
			height: y(low) - y(high),
			round: (0.0, 0.0),
			ink: Ink::Band,
		});
	}

	if chart.bars {
		bars(&mut drawing, chart, slot, center, y);
	} else {
		curves(&mut drawing, chart, center, y);
	}

	if let Some(rule) = &chart.rule {
		for value in rule.low.into_iter().chain(rule.high) {
			drawing.across(y(value), left, Ink::Rule, 1.5, true);
		}
		// Named once, on whichever side of its line there is room.
		if let Some(value) = rule.high.or(rule.low) {
			let above = y(value) - 9.0;
			drawing.shapes.push(Shape::Text {
				x: left + 4.0,
				y: if above < TOP { y(value) + 9.0 } else { above },
				text: rule.label.clone(),
				size: TEXT,
				align: Align::Start,
				ink: Ink::Quiet,
				backed: true,
			});
		}
	}

	for index in 0..count {
		let mut marks = Vec::new();
		let mut rows = Vec::new();
		let several = chart.series.len() > 1 || chart.average.is_some();
		for (place, series) in chart.series.iter().enumerate() {
			let ink = if chart.average.is_some() {
				Ink::Faint(place as u8)
			} else {
				Ink::Series(place as u8)
			};
			let value = series.points[index].value;
			if let (Some(value), false) = (value, chart.bars) {
				marks.push((center(index), y(value), ink));
			}
			rows.push((
				several.then_some(ink),
				spot_value(&chart.unit, value),
				if several {
					series.name.clone()
				} else {
					String::new()
				},
			));
		}
		if let Some(average) = &chart.average
			&& let Some(value) = average[index]
		{
			marks.push((center(index), y(value), Ink::Series(0)));
			rows.push((
				Some(Ink::Series(0)),
				chart.unit.show(value),
				super::view::AVERAGE.into(),
			));
		}
		let point = &chart.series[0].points[index];
		let mut title = point.period.label(chart.today);
		if point.period.contains(chart.today) && chart.from_zero {
			title.push_str(" so far");
		}
		drawing.spots.push(Spot {
			x: left + index as f32 * slot,
			y: 0.0,
			width: slot,
			height,
			marks,
			crosshair: Some(floor),
			title,
			rows,
		});
	}
	drawing
}

fn bars(
	drawing: &mut Drawing,
	chart: &Chart,
	slot: f32,
	center: impl Fn(usize) -> f32,
	y: impl Fn(f64) -> f32,
) {
	let several = chart.series.len() as f32;
	let gap = if slot / several > 5.0 { GAP } else { 0.5 };
	// Bars of one period touch each other but for the gap, and leave more
	// room to those of the next.
	let room = if chart.series.len() > 1 {
		slot * 0.8
	} else {
		slot - gap
	};
	let bar = ((room - gap * (several - 1.0)) / several).clamp(1.0, BAR);
	let group = bar * several + gap * (several - 1.0);
	for (place, series) in chart.series.iter().enumerate() {
		for (index, point) in series.points.iter().enumerate() {
			let Some(value) = point.value.filter(|value| *value != 0.0) else {
				continue;
			};
			let (top, bottom) = (y(value.max(0.0)), y(value.min(0.0)));
			let height = (bottom - top).max(1.0);
			let round = ROUND.min(bar / 2.0).min(height);
			drawing.shapes.push(Shape::Rect {
				x: center(index) - group / 2.0 + place as f32 * (bar + gap),
				y: bottom - height,
				width: bar,
				height,
				round: if value > 0.0 {
					(round, 0.0)
				} else {
					(0.0, round)
				},
				ink: if is_open(point, chart.today) {
					Ink::Faint(place as u8)
				} else {
					Ink::Series(place as u8)
				},
			});
		}
	}
}

/// Runs of points a line goes through without a break.
fn runs(points: impl Iterator<Item = Option<(f32, f32)>>, connects: bool) -> Vec<Vec<(f32, f32)>> {
	let mut runs = vec![Vec::new()];
	for point in points {
		match point {
			Some(point) => runs.last_mut().expect("never empty").push(point),
			None if connects => {}
			None => runs.push(Vec::new()),
		}
	}
	runs.retain(|run| !run.is_empty());
	runs
}

fn curves(
	drawing: &mut Drawing,
	chart: &Chart,
	center: impl Fn(usize) -> f32,
	y: impl Fn(f64) -> f32,
) {
	let floor = y(0.0);
	let alone = chart.series.len() == 1;
	for (place, series) in chart.series.iter().enumerate() {
		let place = place as u8;
		let points = || {
			series
				.points
				.iter()
				.enumerate()
				.map(|(index, point)| Some((center(index), y(point.value?))))
		};
		if let Some(average) = &chart.average {
			// The readings themselves are scattered; the average is the line.
			for (x, y) in points().flatten() {
				drawing.shapes.push(Shape::Dot {
					x,
					y,
					radius: 2.5,
					ink: Ink::Faint(place),
					ring: false,
				});
			}
			let averages = average
				.iter()
				.enumerate()
				.map(|(index, value)| Some((center(index), y((*value)?))));
			for run in runs(averages, series.connects) {
				drawing.shapes.push(Shape::Path {
					points: run,
					width: LINE,
					dashed: false,
					ink: Ink::Series(place),
				});
			}
			continue;
		}
		let known = points().flatten().count();
		let newest = points().flatten().last();
		for run in runs(points(), series.connects) {
			if alone && chart.from_zero && run.len() > 1 {
				drawing.shapes.push(Shape::Area {
					points: run.clone(),
					base: floor,
					ink: Ink::Wash(place),
				});
			}
			// The newest is marked, and a point with nothing on either side
			// would not be seen without a mark.
			let dots = if known <= 31 && alone || run.len() == 1 {
				run.clone()
			} else {
				run.last()
					.copied()
					.filter(|point| newest == Some(*point))
					.into_iter()
					.collect()
			};
			if run.len() > 1 {
				drawing.shapes.push(Shape::Path {
					points: run,
					width: LINE,
					dashed: false,
					ink: Ink::Series(place),
				});
			}
			for (x, y) in dots {
				drawing.shapes.push(Shape::Dot {
					x,
					y,
					radius: if known <= 31 { 3.5 } else { 3.0 },
					ink: Ink::Series(place),
					ring: true,
				});
			}
		}
	}
}

/// The small line under a number: no axis, and nothing but how it went.
fn spark(number: &Number, width: f32, height: f32) -> Drawing {
	let mut drawing = Drawing {
		width,
		height,
		..Drawing::default()
	};
	let values: Vec<f64> = number
		.points
		.iter()
		.filter_map(|point| point.value)
		.collect();
	if values.len() < 2 || height < 8.0 {
		return drawing;
	}
	let flow = number.kind == crate::metrics::Kind::Flow;
	let least = values.iter().copied().fold(f64::INFINITY, f64::min);
	let low = if flow { least.min(0.0) } else { least };
	let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
	let range = if high > low { high - low } else { 1.0 };
	const EDGE: f32 = 4.0;
	let slot = width / number.points.len() as f32;
	let y = |value: f64| {
		height - EDGE - ((value - low) / range) as f32 * (height - EDGE * 2.0).max(1.0)
	};
	if flow {
		let bar = (slot - 1.5).clamp(1.0, 10.0);
		for (index, point) in number.points.iter().enumerate() {
			let Some(value) = point.value.filter(|value| *value > 0.0) else {
				continue;
			};
			let height = (y(0.0) - y(value)).max(1.0);
			drawing.shapes.push(Shape::Rect {
				x: (index as f32 + 0.5) * slot - bar / 2.0,
				y: y(value),
				width: bar,
				height,
				round: (2.0_f32.min(bar / 2.0).min(height), 0.0),
				ink: Ink::Faint(0),
			});
		}
		return drawing;
	}
	let points: Vec<(f32, f32)> = number
		.points
		.iter()
		.enumerate()
		.filter_map(|(index, point)| {
			let x = ((index as f32 + 0.5) * slot).clamp(EDGE, width - EDGE);
			Some((x, y(point.value?)))
		})
		.collect();
	let last = points[points.len() - 1];
	drawing.shapes.push(Shape::Path {
		points,
		width: LINE,
		dashed: false,
		ink: Ink::Faint(0),
	});
	drawing.shapes.push(Shape::Dot {
		x: last.0,
		y: last.1,
		radius: 3.5,
		ink: Ink::Series(0),
		ring: true,
	});
	drawing
}

/// Up to this many days a heatmap is laid out like a page of a calendar, and
/// beyond it with a column for each week.
const CALENDAR_DAYS: usize = 45;

fn squares(heatmap: &Heatmap, width: f32, height: f32) -> Drawing {
	let mut drawing = Drawing {
		width,
		height,
		..Drawing::default()
	};
	let Some(first) = heatmap.days.first() else {
		return drawing;
	};
	let start = heatmap.first_day.week_start(first.period.start);
	let place = |day: NaiveDate| {
		let days = (day - start).num_days() as usize;
		(days / 7, days % 7)
	};
	let last = heatmap.days[heatmap.days.len() - 1].period.start;
	let weeks = place(last).0 + 1;
	let initials = heatmap.first_day.short_labels();
	let cell = |drawing: &mut Drawing, day: &Point, x: f32, y: f32, size: (f32, f32)| {
		let gap = if size.0.min(size.1) > 9.0 { GAP } else { 1.0 };
		let (across, down) = ((size.0 - gap).max(1.0), (size.1 - gap).max(1.0));
		let round = (across.min(down) * 0.25).min(ROUND);
		let shade = day.value.map(|value| heatmap.shade(value));
		drawing.shapes.push(match shade {
			Some(shade) => Shape::Rect {
				x,
				y,
				width: across,
				height: down,
				round: (round, round),
				ink: Ink::Shade(shade),
			},
			// Nobody knows about this day, which is not the same as none.
			None => Shape::Frame {
				x,
				y,
				width: across,
				height: down,
				round,
				ink: Ink::Grid,
			},
		});
		drawing.spots.push(Spot {
			x,
			y,
			width: size.0,
			height: size.1,
			marks: Vec::new(),
			crosshair: None,
			title: day.period.start.format("%A, %B %-d").to_string(),
			rows: vec![(
				None,
				spot_value(&heatmap.unit, day.value),
				if day.period.contains(heatmap.today) && day.value.is_some() {
					"so far".into()
				} else {
					String::new()
				},
			)],
		});
	};

	if heatmap.days.len() <= CALENDAR_DAYS {
		const HEAD: f32 = 16.0;
		let across = width / 7.0;
		let down = ((height - HEAD) / weeks as f32).min(40.0);
		for (index, name) in initials.iter().enumerate() {
			drawing.text(
				(index as f32 + 0.5) * across - GAP / 2.0,
				6.0,
				*name,
				Align::Middle,
				Ink::Quiet,
			);
		}
		for day in &heatmap.days {
			let (week, weekday) = place(day.period.start);
			cell(
				&mut drawing,
				day,
				weekday as f32 * across,
				HEAD + week as f32 * down,
				(across, down),
			);
		}
		return drawing;
	}

	const HEAD: f32 = 16.0;
	const SIDE: f32 = 28.0;
	// The oldest weeks give way when not all of them fit.
	let fits = ((width - SIDE) / 5.0).max(1.0) as usize;
	let skip = weeks.saturating_sub(fits);
	let size = ((width - SIDE) / (weeks - skip) as f32).min((height - HEAD) / 7.0);
	for (index, name) in initials.iter().enumerate() {
		if index % 2 == 1 {
			drawing.text(
				0.0,
				HEAD + (index as f32 + 0.5) * size - GAP / 2.0,
				*name,
				Align::Start,
				Ink::Quiet,
			);
		}
	}
	// Where each month begins. One with only a few days in sight, the first,
	// makes way for the name of the next.
	let mut months: Vec<(f32, String)> = Vec::new();
	let mut month = None;
	for day in &heatmap.days {
		let date = day.period.start;
		let (week, weekday) = place(date);
		if week < skip {
			continue;
		}
		let x = SIDE + (week - skip) as f32 * size;
		// A month is named over the first week that begins in it.
		if month != Some(date.month()) && (weekday == 0 || month.is_none()) {
			months.push((x, date.format("%b").to_string()));
			month = Some(date.month());
		}
		cell(
			&mut drawing,
			day,
			x,
			HEAD + weekday as f32 * size,
			(size, size),
		);
	}
	let past = |(x, name): &(f32, String)| x + text_width(name, TEXT) + 8.0;
	if months.len() > 1 && past(&months[0]) > months[1].0 {
		months.remove(0);
	}
	let mut free = SIDE;
	for month in months {
		let after = past(&month);
		if month.0 >= free && after - 8.0 <= width {
			drawing.text(month.0, 6.0, month.1, Align::Start, Ink::Quiet);
			free = after;
		}
	}
	drawing
}

/// How a rule went, a square for each period: filled when it was kept, empty
/// when it was not, a dot when nobody knows, and a frame while it can still go
/// either way.
fn strip(goal: &Goal, width: f32, height: f32) -> Drawing {
	let mut drawing = Drawing {
		width,
		height,
		..Drawing::default()
	};
	let count = goal.periods.len();
	if count == 0 || width < 12.0 || height < 12.0 {
		return drawing;
	}
	// The largest squares that all fit, down to where they stop being seen.
	let mut size = 30.0_f32;
	let fits = |size: f32| (width / size) as usize * (height / size) as usize;
	while fits(size) < count && size > 9.0 {
		size -= 1.0;
	}
	let columns = ((width / size) as usize).max(1);
	let shown = fits(size).min(count);
	let latest = &goal.periods[count - shown..];
	for (index, one) in latest.iter().enumerate() {
		let x = (index % columns) as f32 * size;
		let y = (index / columns) as f32 * size;
		let side = size - if size > 14.0 { 3.0 } else { 2.0 };
		let round = (side * 0.28).min(6.0);
		let filled = |ink| Shape::Rect {
			x,
			y,
			width: side,
			height: side,
			round: (round, round),
			ink,
		};
		match one.state {
			State::Met => {
				drawing.shapes.push(filled(Ink::Met));
				if side >= 12.0 {
					let at = |a: f32, b: f32| (x + side * a, y + side * b);
					drawing.shapes.push(Shape::Path {
						points: vec![at(0.28, 0.52), at(0.44, 0.68), at(0.73, 0.35)],
						width: (side * 0.1).max(1.5),
						dashed: false,
						ink: Ink::Card,
					});
				}
			}
			State::Missed => drawing.shapes.push(filled(Ink::Shade(0))),
			State::Unknown => drawing.shapes.push(Shape::Dot {
				x: x + side / 2.0,
				y: y + side / 2.0,
				radius: 1.5,
				ink: Ink::Quiet,
				ring: false,
			}),
			State::InProgress => drawing.shapes.push(Shape::Frame {
				x,
				y,
				width: side,
				height: side,
				round,
				ink: Ink::Met,
			}),
		}
		drawing.spots.push(Spot {
			x,
			y,
			width: size,
			height: size,
			marks: Vec::new(),
			crosshair: None,
			title: one.period.label(goal.today),
			rows: vec![(
				None,
				spot_value(&goal.unit, one.value),
				one.state.label().into(),
			)],
		});
	}
	drawing
}

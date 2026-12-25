//! Dashboards to start from.

use super::WidgetKind::{Bars, Goal, Heatmap, Line, Number};
use super::{Body, Height, Range};
use crate::metrics::{Agg, Comparison, Group, Metric, Rule, Success, Target, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
	Blank,
	Overview,
	Body,
	Nutrition,
	ScreenTime,
	Habits,
	Focus,
}

/// The most habits one dashboard starts with.
const MOST_HABITS: usize = 8;

/// A rule over each day of an amount, kept five days of seven.
fn daily(catalog: &[Metric], key: &str, is: Comparison, value: f64) -> Option<Body> {
	let metric = catalog.iter().find(|metric| metric.key.as_str() == key)?;
	let mut body = Body::of(Goal, key);
	body.target = Some(Target {
		window: Window::Day,
		agg: Agg::Sum,
		rule: Rule::new(is, value),
		unit: metric.shown.clone(),
		success: Success::often(5, 7),
		metric: metric.key.clone(),
	});
	Some(body)
}

impl Template {
	pub const ALL: [Self; 7] = [
		Self::Blank,
		Self::Overview,
		Self::Body,
		Self::Nutrition,
		Self::ScreenTime,
		Self::Habits,
		Self::Focus,
	];

	/// What a dashboard made from it is called at first.
	pub fn name(self) -> &'static str {
		match self {
			Self::Blank => "New dashboard",
			Self::Overview => "Overview",
			Self::Body => "Body",
			Self::Nutrition => "Nutrition",
			Self::ScreenTime => "Screen time",
			Self::Habits => "Habits",
			Self::Focus => "Work and sleep",
		}
	}

	/// What it is called where one is chosen.
	pub fn label(self) -> &'static str {
		match self {
			Self::Blank => "Blank",
			named => named.name(),
		}
	}

	pub fn hint(self) -> &'static str {
		match self {
			Self::Blank => "Start with nothing on it.",
			Self::Overview => "Weight, sleep, work and screen time at a glance.",
			Self::Body => "Weight and its average, body fat, heart rate and exercise.",
			Self::Nutrition => "Energy and protein, the other macros, and water.",
			Self::ScreenTime => "Time on the phone, unlocks, and which days were heavy.",
			Self::Habits => "Every habit's days, one square each.",
			Self::Focus => "Tracked work and distractions beside the sleep behind them.",
		}
	}

	pub(super) fn range(self) -> Range {
		match self {
			Self::Body | Self::Habits => Range::Days(90),
			_ => Range::default(),
		}
	}

	pub(super) fn widgets(self, catalog: &[Metric]) -> Vec<Body> {
		let averaged = |body: Body| Body {
			average: true,
			..body
		};
		match self {
			Self::Blank => Vec::new(),
			Self::Overview => vec![
				Body::of(Number, "body.weight"),
				Body::of(Number, "sleep.duration"),
				Body::of(Number, "work.tracked"),
				Body::of(Number, "screen.total"),
				averaged(Body::of(Line, "body.weight")),
				Body::of(Bars, "work.tracked"),
				Body::of(Bars, "sleep.duration"),
				Body::of(Bars, "screen.total"),
			],
			Self::Body => vec![
				averaged(Body::of(Line, "body.weight").wide(4)),
				Body::of(Number, "body.weight"),
				Body::of(Number, "body.fat"),
				Body::of(Number, "body.waist"),
				Body::of(Number, "body.heart_rate"),
				Body::of(Bars, "food.exercise"),
				Body::of(Heatmap, "food.exercise"),
			],
			Self::Nutrition => {
				let mut widgets = vec![
					Body::of(Number, "food.kcal"),
					Body::of(Number, "food.protein"),
					Body::of(Number, "food.fiber"),
					Body::of(Number, "food.water"),
					Body::of(Bars, "food.kcal"),
					Body {
						title: "Macros".into(),
						..Body::new(
							Line,
							vec![
								"food.protein".into(),
								"food.carbs".into(),
								"food.fat".into(),
							],
						)
					},
				];
				widgets.extend(daily(catalog, "food.protein", Comparison::AtLeast, 100.0));
				widgets.push(Body::of(Bars, "food.water"));
				widgets
			}
			Self::ScreenTime => vec![
				Body::of(Number, "screen.total"),
				Body::of(Number, "screen.unlocks"),
				Body::of(Number, "screen.opens"),
				Body::of(Number, "screen.videos"),
				Body::of(Bars, "screen.total").wide(4),
				Body::of(Heatmap, "screen.total"),
				Body::of(Bars, "screen.focus"),
			],
			Self::Habits => catalog
				.iter()
				.filter(|metric| {
					metric.group == Group::Habits && metric.key.as_str().starts_with("habit_times:")
				})
				.take(MOST_HABITS)
				.map(|metric| Body {
					title: metric.name.trim_end_matches(" (times)").into(),
					..Body::new(Heatmap, vec![metric.key.clone()])
				})
				.collect(),
			Self::Focus => vec![
				Body::of(Number, "work.tracked"),
				Body::of(Number, "work.distracted"),
				Body::of(Number, "sleep.duration"),
				Body::of(Number, "screen.focus"),
				Body {
					title: "Work and distractions".into(),
					..Body::new(Bars, vec!["work.tracked".into(), "work.distracted".into()])
				}
				.wide(4),
				Body::of(Line, "sleep.duration"),
				Body::of(Heatmap, "work.tracked").high(Height::Normal),
			],
		}
	}
}

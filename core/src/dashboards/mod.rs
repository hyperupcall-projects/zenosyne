//! Dashboards: pages of charts the person puts together out of any numbers
//! the app records.
//!
//! A dashboard is a row in one table and each of its widgets a row in another
//! ([`store`]), so two devices can change different widgets, or different
//! things about one, and keep both. A widget says what to read (one or more
//! [metrics](crate::metrics)) and how to show it ([`Body`]). What it shows is
//! worked out when it is looked at ([`view`]) and drawn from the same shapes
//! on both apps ([`chart`]).
//!
//! Widgets flow like words on a page: each has a place in one order and a
//! width in columns, and [`rows`] fills the width there is. A layout made on
//! a wide window so reads in the same order on a phone.

pub mod chart;
mod form;
mod page;
pub mod store;
mod templates;
#[cfg(test)]
mod tests;
pub mod view;

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::metrics::{Agg, Bucket, MetricKey, Period, Target, Unit};

pub use form::{WidgetEdit, WidgetForm};
pub use page::{Act, Effect, LogForm, Moved, Notice, Now, Over, Page, Question, load};
pub use store::Store;
pub use templates::Template;
pub use view::{Content, View};

/// The time a dashboard shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Range {
	/// The days up to today, that many of them.
	Days(u32),
	Month,
	Year,
	All,
}

impl Default for Range {
	fn default() -> Self {
		Self::Days(30)
	}
}

impl From<String> for Range {
	/// One this build does not know, from a newer one, is shown as the usual.
	fn from(key: String) -> Self {
		match key.as_str() {
			"month" => Self::Month,
			"year" => Self::Year,
			"all" => Self::All,
			_ => key
				.strip_suffix('d')
				.and_then(|days| days.parse().ok())
				.filter(|days| (1..=3660).contains(days))
				.map_or_else(Self::default, Self::Days),
		}
	}
}

impl From<Range> for String {
	fn from(range: Range) -> Self {
		match range {
			Range::Days(days) => format!("{days}d"),
			Range::Month => "month".into(),
			Range::Year => "year".into(),
			Range::All => "all".into(),
		}
	}
}

impl Range {
	pub const CHOICES: [Self; 8] = [
		Self::Days(7),
		Self::Days(30),
		Self::Days(90),
		Self::Days(180),
		Self::Days(365),
		Self::Month,
		Self::Year,
		Self::All,
	];

	pub fn label(self) -> String {
		match self {
			Self::Days(180) => "Last 6 months".into(),
			Self::Days(365) => "Last 12 months".into(),
			Self::Days(days) => format!("Last {days} days"),
			Self::Month => "Month".into(),
			Self::Year => "Year".into(),
			Self::All => "All time".into(),
		}
	}

	/// Whether there are earlier ones to go back to.
	pub fn has_pages(self) -> bool {
		self != Self::All
	}

	/// The days it covers, `back` ranges ago, without any after `today`.
	/// Nothing for all time, whose start is wherever the values begin.
	pub fn span(self, back: u32, today: NaiveDate) -> Option<Period> {
		let first = |day: NaiveDate, months: u32| {
			day.with_day(1)
				.and_then(|day| day.checked_sub_months(Months::new(months)))
		};
		let until = |start: NaiveDate, months: u32| {
			let end = start
				.checked_add_months(Months::new(months))
				.and_then(|next| next.pred_opt())?;
			Some(Period::new(start, end.min(today)))
		};
		match self {
			Self::Days(days) => {
				let days = u64::from(days.max(1));
				let end = today.checked_sub_days(Days::new(days * u64::from(back)))?;
				Some(Period::new(end.checked_sub_days(Days::new(days - 1))?, end))
			}
			Self::Month => until(first(today, back)?, 1),
			Self::Year => until(first(today.with_ordinal(1)?, back * 12)?, 12),
			Self::All => None,
		}
	}

	/// What a time of [`Self::span`] is compared with: as many days, one
	/// range earlier.
	fn before(self, span: Period) -> Period {
		let start = match self {
			Self::Month => span.start.checked_sub_months(Months::new(1)),
			Self::Year => span.start.checked_sub_months(Months::new(12)),
			_ => None,
		}
		.unwrap_or(span.start - Days::new(u64::from(span.days())));
		let end = start + Days::new(u64::from(span.days().max(1) - 1));
		Period::new(start, end.min(span.start - Days::new(1)))
	}
}

/// How a widget shows its numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
	/// One number, how it changed and a small line of how it got there.
	#[default]
	Number,
	Line,
	Bars,
	/// A square for each day, darker the more there is.
	Heatmap,
	/// A rule held against each day or week: met, missed, and the streak.
	Goal,
	/// Words: a heading, or what the numbers are for.
	Note,
}

impl WidgetKind {
	pub const ALL: [Self; 6] = [
		Self::Number,
		Self::Line,
		Self::Bars,
		Self::Heatmap,
		Self::Goal,
		Self::Note,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Number => "Number",
			Self::Line => "Line",
			Self::Bars => "Bars",
			Self::Heatmap => "Heatmap",
			Self::Goal => "Goal",
			Self::Note => "Note",
		}
	}

	/// What it is good for.
	pub fn hint(self) -> &'static str {
		match self {
			Self::Number => "Where one number stands, and how it changed.",
			Self::Line => "How a reading moves over time, like weight.",
			Self::Bars => "How much there was each day, week or month.",
			Self::Heatmap => "Which days had a lot and which a little.",
			Self::Goal => "How often a rule was kept, and the streak.",
			Self::Note => "A heading, or a few words.",
		}
	}

	/// How big one is when it is added.
	pub fn usual_size(self) -> (u8, Height) {
		match self {
			Self::Number => (1, Height::Short),
			Self::Note => (2, Height::Short),
			_ => (2, Height::Normal),
		}
	}

	/// Whether it can show several metrics at once.
	pub fn takes_more(self) -> bool {
		matches!(self, Self::Line | Self::Bars)
	}

	/// What the place its metrics are chosen in is called.
	pub fn numbers_label(self) -> &'static str {
		if self.takes_more() {
			"Numbers"
		} else {
			"Number"
		}
	}

	/// Whether its values can be held against a rule. A goal always is.
	pub fn takes_rule(self) -> bool {
		matches!(self, Self::Number | Self::Line | Self::Bars)
	}

	/// Whether its days can be put together into weeks or months.
	pub fn takes_bucket(self) -> bool {
		matches!(self, Self::Line | Self::Bars)
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Height {
	Short,
	#[default]
	Normal,
	Tall,
}

impl Height {
	pub const ALL: [Self; 3] = [Self::Short, Self::Normal, Self::Tall];

	pub fn label(self) -> &'static str {
		match self {
			Self::Short => "Short",
			Self::Normal => "Medium",
			Self::Tall => "Tall",
		}
	}

	/// In pixels, its title and padding included.
	pub fn pixels(self) -> f32 {
		match self {
			Self::Short => 144.0,
			Self::Normal => 216.0,
			Self::Tall => 340.0,
		}
	}

	/// One step taller, or shorter. Nothing at either end.
	pub fn step(self, taller: bool) -> Option<Self> {
		match (self, taller) {
			(Self::Short, true) | (Self::Tall, false) => Some(Self::Normal),
			(Self::Normal, true) => Some(Self::Tall),
			(Self::Normal, false) => Some(Self::Short),
			(Self::Short, false) | (Self::Tall, true) => None,
		}
	}
}

/// The most columns there are, on a wide window.
pub const COLUMNS: u8 = 4;

/// The most metrics on one chart. More could not be told apart by color.
pub const MOST_SERIES: usize = 4;

/// What a widget shows. Every field left out has its default, so that ones
/// added later read as nothing in particular on what is there already.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Body {
	pub kind: WidgetKind,
	/// What it is called. The metric's name when empty.
	#[serde(skip_serializing_if = "String::is_empty")]
	pub title: String,
	/// The metrics it shows, the main one first.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub metrics: Vec<MetricKey>,
	/// The unit they are shown in. The main metric's when missing.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub unit: Option<Unit>,
	/// How several values become one. What suits the metric when missing.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub agg: Option<Agg>,
	pub bucket: Bucket,
	/// Whether a line also shows its average over seven days.
	#[serde(skip_serializing_if = "std::ops::Not::not")]
	pub average: bool,
	/// A goal's rule. On other kinds only its rule counts, and it is held
	/// against each value shown.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub target: Option<Target>,
	/// A time of its own, in place of the dashboard's.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub range: Option<Range>,
	/// In columns, out of [`COLUMNS`].
	pub width: u8,
	pub height: Height,
	/// A note's words, in Markdown.
	#[serde(skip_serializing_if = "String::is_empty")]
	pub text: String,
	/// What a newer build keeps here, kept as it is.
	#[serde(flatten)]
	pub other: Map<String, Value>,
}

impl Default for Body {
	fn default() -> Self {
		Self::new(WidgetKind::default(), Vec::new())
	}
}

impl Body {
	pub fn new(kind: WidgetKind, metrics: Vec<MetricKey>) -> Self {
		let (width, height) = kind.usual_size();
		Self {
			kind,
			title: String::new(),
			metrics,
			unit: None,
			agg: None,
			bucket: Bucket::default(),
			average: false,
			target: None,
			range: None,
			width,
			height,
			text: String::new(),
			other: Map::new(),
		}
	}

	pub fn note(text: &str) -> Self {
		Self {
			text: text.into(),
			..Self::new(WidgetKind::Note, Vec::new())
		}
	}

	pub fn of(kind: WidgetKind, metric: &str) -> Self {
		Self::new(kind, vec![metric.into()])
	}

	pub fn wide(mut self, width: u8) -> Self {
		self.width = width;
		self
	}

	pub fn high(mut self, height: Height) -> Self {
		self.height = height;
		self
	}
}

/// A page of widgets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dashboard {
	pub id: String,
	pub name: String,
	#[serde(default)]
	pub range: Range,
	/// Orders them.
	#[serde(default)]
	pub position: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widget {
	pub id: String,
	/// The dashboard it is on.
	pub dashboard: String,
	/// Orders them on it.
	#[serde(default)]
	pub position: f64,
	#[serde(default)]
	pub body: Body,
}

/// Which widgets share a row of `columns`: each with its place in `widths`
/// and how many columns it gets. One that no longer fits starts the next row.
pub fn rows(widths: &[u8], columns: u8) -> Vec<Vec<(usize, u8)>> {
	let columns = columns.max(1);
	let mut rows: Vec<Vec<(usize, u8)>> = Vec::new();
	let mut free = 0;
	for (index, width) in widths.iter().enumerate() {
		let width = (*width).clamp(1, columns);
		if width > free {
			rows.push(Vec::new());
			free = columns;
		}
		free -= width;
		if let Some(row) = rows.last_mut() {
			row.push((index, width));
		}
	}
	rows
}

/// The width one step wider or narrower than a widget of `width` is seen to be
/// on a page of `columns`. Nothing when it is as wide or as narrow as can be.
pub fn step_width(width: u8, columns: u8, wider: bool) -> Option<u8> {
	let shown = width.clamp(1, columns.max(1));
	if wider {
		(shown < columns).then_some(shown + 1)
	} else {
		(shown > 1).then(|| shown - 1)
	}
}

/// How many columns fit in `width` pixels.
pub fn columns(width: f32) -> u8 {
	match width {
		width if width < 300.0 => 1,
		width if width < 720.0 => 2,
		width if width < 1000.0 => 3,
		_ => COLUMNS,
	}
}

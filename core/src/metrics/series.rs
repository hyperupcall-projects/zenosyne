//! Values over time: how long a stretch of it is, and what a stretch adds up
//! to.

use chrono::{Datelike, Days, Months, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use super::Kind;

/// One value a source gave. An amount that adds up has one for each day it
/// is known for, and 0 is a value like any other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sample {
	pub date: NaiveDate,
	/// Orders readings of one day.
	pub time: NaiveTime,
	pub value: f64,
	/// Whether the day was not measured to its end, so that there may be more
	/// than is known.
	pub open: bool,
}

impl Sample {
	pub(crate) fn day(date: NaiveDate, value: f64) -> Self {
		Self {
			date,
			time: NaiveTime::MIN,
			value,
			open: false,
		}
	}
}

/// How several values become one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agg {
	#[default]
	Latest,
	/// The average reading; for an amount that adds up, the average day.
	Mean,
	Sum,
	Min,
	Max,
}

impl Agg {
	/// What says most about a metric.
	pub fn usual(kind: Kind) -> Self {
		match kind {
			Kind::Level => Self::Latest,
			Kind::Flow => Self::Sum,
		}
	}

	/// The ones that mean something: readings do not add up.
	pub fn choices(kind: Kind) -> &'static [Self] {
		match kind {
			Kind::Level => &[Self::Latest, Self::Mean, Self::Min, Self::Max],
			Kind::Flow => &[Self::Sum, Self::Mean, Self::Min, Self::Max],
		}
	}

	pub fn label(self, kind: Kind) -> &'static str {
		match (self, kind) {
			(Self::Latest, _) => "Latest",
			(Self::Mean, Kind::Level) => "Average",
			(Self::Mean, Kind::Flow) => "Daily average",
			(Self::Sum, _) => "Total",
			(Self::Min, Kind::Level) => "Lowest",
			(Self::Min, Kind::Flow) => "Lowest day",
			(Self::Max, Kind::Level) => "Highest",
			(Self::Max, Kind::Flow) => "Highest day",
		}
	}
}

/// Some days, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Period {
	pub start: NaiveDate,
	pub end: NaiveDate,
}

impl Period {
	pub fn new(start: NaiveDate, end: NaiveDate) -> Self {
		Self { start, end }
	}

	pub fn day(day: NaiveDate) -> Self {
		Self::new(day, day)
	}

	pub fn contains(&self, day: NaiveDate) -> bool {
		self.start <= day && day <= self.end
	}

	pub fn days(&self) -> u32 {
		((self.end - self.start).num_days() + 1).max(0) as u32
	}

	/// "Dec 3", "Dec 1 – 7", "Nov 28 – Dec 4" or "December".
	pub fn label(&self, today: NaiveDate) -> String {
		let year = |day: NaiveDate| {
			if day.year() == today.year() {
				String::new()
			} else {
				format!(", {}", day.year())
			}
		};
		let (start, end) = (self.start, self.end);
		if start == end {
			return format!("{}{}", start.format("%b %-d"), year(start));
		}
		if start.day() == 1 && end == month_end(start) {
			return format!("{}{}", start.format("%B"), year(start));
		}
		let last = if (start.year(), start.month()) == (end.year(), end.month()) {
			end.format("%-d").to_string()
		} else {
			end.format("%b %-d").to_string()
		};
		format!("{} – {last}{}", start.format("%b %-d"), year(end))
	}
}

pub(crate) fn month_end(day: NaiveDate) -> NaiveDate {
	day.with_day(1)
		.and_then(|first| first.checked_add_months(Months::new(1)))
		.and_then(|next| next.pred_opt())
		.unwrap_or(day)
}

/// How long a stretch a rule is held against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Window {
	#[default]
	Day,
	/// Seven days, always.
	Week,
	Month,
	/// The days up to each day, that many of them.
	Rolling(u32),
}

/// A Monday, from which weeks are counted when nothing else says where they
/// begin.
const A_MONDAY: NaiveDate = NaiveDate::from_ymd_opt(2001, 1, 1).unwrap();

impl Window {
	pub const CHOICES: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Rolling(7)];

	pub fn label(self) -> String {
		match self {
			Self::Day => "Each day".into(),
			Self::Week => "Each week".into(),
			Self::Month => "Each month".into(),
			Self::Rolling(days) => format!("Last {days} days"),
		}
	}

	/// "day", "week": what one of them is called.
	pub fn noun(self) -> &'static str {
		match self {
			Self::Day | Self::Rolling(_) => "day",
			Self::Week => "week",
			Self::Month => "month",
		}
	}

	/// "per day", after a rule.
	pub fn per(self) -> String {
		match self {
			Self::Day => "a day".into(),
			Self::Week => "a week".into(),
			Self::Month => "a month".into(),
			Self::Rolling(days) => format!("over {days} days"),
		}
	}

	/// The periods from the one holding `from` to the one holding `to`,
	/// oldest first.
	///
	/// Weeks are counted in sevens from `anchor`, so an objective's first week
	/// begins the day it does. Without one they run Monday to Sunday. The
	/// calendar's first day of the week never matters.
	pub fn periods(self, anchor: Option<NaiveDate>, from: NaiveDate, to: NaiveDate) -> Vec<Period> {
		let mut periods = Vec::new();
		let mut start = self.start(anchor, from);
		while start <= to {
			let period = self.period(start);
			periods.push(period);
			let next = match self {
				Self::Rolling(_) => start.succ_opt(),
				_ => period.end.succ_opt(),
			};
			let Some(next) = next else { break };
			start = next;
		}
		periods
	}

	fn start(self, anchor: Option<NaiveDate>, day: NaiveDate) -> NaiveDate {
		match self {
			Self::Day | Self::Rolling(_) => day,
			Self::Week => {
				let days = (day - anchor.unwrap_or(A_MONDAY)).num_days().rem_euclid(7);
				day - Days::new(days as u64)
			}
			Self::Month => day.with_day(1).unwrap_or(day),
		}
	}

	/// The period beginning on `start`; the one ending on it when rolling.
	fn period(self, start: NaiveDate) -> Period {
		match self {
			Self::Day => Period::day(start),
			Self::Week => Period::new(start, start + Days::new(6)),
			Self::Month => Period::new(start, month_end(start)),
			Self::Rolling(days) => {
				Period::new(start - Days::new(u64::from(days.max(1) - 1)), start)
			}
		}
	}
}

/// How a chart groups its days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
	/// Whatever suits the time shown.
	#[default]
	Auto,
	Day,
	Week,
	Month,
}

impl Bucket {
	pub const ALL: [Self; 4] = [Self::Auto, Self::Day, Self::Week, Self::Month];

	pub fn label(self) -> &'static str {
		match self {
			Self::Auto => "Automatic",
			Self::Day => "Day",
			Self::Week => "Week",
			Self::Month => "Month",
		}
	}

	/// [`Self::Auto`] made up its mind for a time of `days`.
	pub fn for_days(self, days: u32) -> Self {
		match self {
			Self::Auto if days <= 45 => Self::Day,
			Self::Auto if days <= 200 => Self::Week,
			Self::Auto => Self::Month,
			chosen => chosen,
		}
	}

	/// `span` in groups, oldest first. Weeks are counted back from its last
	/// day, so the latest one is whole and only the first can be cut short,
	/// in which case it is left out.
	pub fn split(self, span: Period) -> Vec<Period> {
		match self.for_days(span.days()) {
			Self::Week => {
				let weeks = (span.days() / 7).max(1);
				(0..weeks)
					.rev()
					.map(|back| {
						let end = span.end - Days::new(u64::from(back) * 7);
						Period::new((end - Days::new(6)).max(span.start), end)
					})
					.collect()
			}
			Self::Month => Window::Month
				.periods(None, span.start, span.end)
				.into_iter()
				.map(|month| Period::new(month.start.max(span.start), month.end.min(span.end)))
				.collect(),
			_ => Window::Day.periods(None, span.start, span.end),
		}
	}
}

/// What one period came to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
	pub period: Period,
	/// Nothing when no day of it is known.
	pub value: Option<f64>,
	/// How many of its days are known.
	pub known: u32,
	/// Whether one of them was not measured to its end.
	pub open: bool,
}

/// What `samples` (oldest first) come to in `period`.
pub(crate) fn total(samples: &[Sample], period: Period, agg: Agg) -> Point {
	let from = samples.partition_point(|sample| sample.date < period.start);
	let to = samples.partition_point(|sample| sample.date <= period.end);
	let inside = &samples[from..to.max(from)];
	let mut known = 0;
	let mut last = None;
	for sample in inside {
		if last != Some(sample.date) {
			known += 1;
			last = Some(sample.date);
		}
	}
	let values = || inside.iter().map(|sample| sample.value);
	let value = match agg {
		_ if inside.is_empty() => None,
		Agg::Latest => inside.last().map(|sample| sample.value),
		Agg::Sum => Some(values().sum()),
		Agg::Mean => Some(values().sum::<f64>() / inside.len() as f64),
		Agg::Min => values().reduce(f64::min),
		Agg::Max => values().reduce(f64::max),
	};
	Point {
		period,
		value,
		known,
		open: inside.iter().any(|sample| sample.open),
	}
}

/// Entries of an amount that adds up, as one value for each day.
pub(crate) fn by_day(samples: Vec<Sample>) -> Vec<Sample> {
	let mut days: Vec<Sample> = Vec::new();
	for sample in samples {
		match days.last_mut() {
			Some(day) if day.date == sample.date => {
				day.value += sample.value;
				day.open |= sample.open;
			}
			_ => days.push(Sample {
				time: NaiveTime::MIN,
				..sample
			}),
		}
	}
	days
}

#[cfg(test)]
mod tests {
	use super::*;

	fn day(text: &str) -> NaiveDate {
		text.parse().unwrap()
	}
	fn span(start: &str, end: &str) -> Period {
		Period::new(day(start), day(end))
	}

	#[test]
	fn weeks_are_seven_days_from_the_anchor_or_from_a_monday() {
		let weeks = |anchor| Window::Week.periods(anchor, day("2030-05-01"), day("2030-05-09"));
		// May 1, 2030 is a Wednesday.
		assert_eq!(
			weeks(None),
			[
				span("2030-04-29", "2030-05-05"),
				span("2030-05-06", "2030-05-12")
			]
		);
		assert_eq!(
			weeks(Some(day("2030-05-01"))),
			[
				span("2030-05-01", "2030-05-07"),
				span("2030-05-08", "2030-05-14")
			]
		);
		// Also for days before it.
		assert_eq!(
			weeks(Some(day("2030-05-10")))[0],
			span("2030-04-26", "2030-05-02")
		);
	}

	#[test]
	fn rolling_periods_end_on_each_day() {
		let periods = Window::Rolling(7).periods(None, day("2030-05-08"), day("2030-05-09"));
		assert_eq!(
			periods,
			[
				span("2030-05-02", "2030-05-08"),
				span("2030-05-03", "2030-05-09")
			]
		);
	}

	#[test]
	fn a_charts_weeks_count_back_from_its_last_day() {
		let weeks = Bucket::Week.split(span("2030-05-01", "2030-05-17"));
		assert_eq!(
			weeks,
			[
				span("2030-05-04", "2030-05-10"),
				span("2030-05-11", "2030-05-17")
			],
			"the three days before a whole week are left out"
		);
		let months = Bucket::Month.split(span("2030-04-20", "2030-05-17"));
		assert_eq!(
			months,
			[
				span("2030-04-20", "2030-04-30"),
				span("2030-05-01", "2030-05-17")
			]
		);
		assert_eq!(
			Bucket::Auto.split(span("2030-05-01", "2030-05-30")).len(),
			30
		);
		assert_eq!(Bucket::Auto.for_days(90), Bucket::Week);
		assert_eq!(Bucket::Auto.for_days(365), Bucket::Month);
		assert_eq!(Bucket::Day.for_days(365), Bucket::Day);
	}

	#[test]
	fn a_total_tells_nothing_from_zero() {
		let samples = [
			Sample::day(day("2030-05-01"), 0.0),
			Sample::day(day("2030-05-03"), 4.0),
			Sample::day(day("2030-05-03"), 8.0),
		];
		let over = |start, end, agg| total(&samples, span(start, end), agg);
		assert_eq!(over("2030-05-02", "2030-05-02", Agg::Sum).value, None);
		assert_eq!(over("2030-05-01", "2030-05-01", Agg::Sum).value, Some(0.0));
		let all = |agg| over("2030-04-01", "2030-05-31", agg);
		assert_eq!(all(Agg::Sum).value, Some(12.0));
		assert_eq!(all(Agg::Sum).known, 2);
		assert_eq!(all(Agg::Mean).value, Some(4.0));
		assert_eq!(all(Agg::Latest).value, Some(8.0));
		assert_eq!(all(Agg::Min).value, Some(0.0));
		assert_eq!(all(Agg::Max).value, Some(8.0));
	}

	#[test]
	fn amounts_are_added_up_by_day_before_anything_else() {
		let days = by_day(vec![
			Sample::day(day("2030-05-01"), 1.0),
			Sample::day(day("2030-05-01"), 2.0),
			Sample::day(day("2030-05-02"), 5.0),
		]);
		assert_eq!(days.len(), 2);
		assert_eq!(
			total(&days, span("2030-05-01", "2030-05-02"), Agg::Mean).value,
			Some(4.0)
		);
	}

	#[test]
	fn periods_are_named_as_short_as_they_can_be() {
		let today = day("2030-06-01");
		assert_eq!(span("2030-05-03", "2030-05-03").label(today), "May 3");
		assert_eq!(span("2030-05-01", "2030-05-07").label(today), "May 1 – 7");
		assert_eq!(
			span("2030-04-28", "2030-05-04").label(today),
			"Apr 28 – May 4"
		);
		assert_eq!(span("2030-05-01", "2030-05-31").label(today), "May");
		assert_eq!(span("2029-05-01", "2029-05-31").label(today), "May, 2029");
	}
}

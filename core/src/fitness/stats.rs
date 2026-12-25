// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `aggregation/*` and `ui/statistics2/*`.

//! Workouts and steps added up by day, week, month and year.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, Local, Months, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};

use super::units::{self, Units};
use super::workout::Workout;
use crate::calendar::first_day::FirstDayOfWeek;

/// A stretch of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Span {
	Day,
	#[default]
	Week,
	Month,
	Year,
	All,
}

impl Span {
	pub const ALL: [Self; 5] = [Self::Day, Self::Week, Self::Month, Self::Year, Self::All];

	pub fn label(self) -> &'static str {
		match self {
			Self::Day => "Day",
			Self::Week => "Week",
			Self::Month => "Month",
			Self::Year => "Year",
			Self::All => "All",
		}
	}

	/// The first day of the one `date` is in.
	pub fn start(self, date: NaiveDate, first: FirstDayOfWeek) -> NaiveDate {
		match self {
			Self::Day => date,
			Self::Week => first.week_start(date),
			Self::Month => date.with_day(1).unwrap_or(date),
			Self::Year => date.with_ordinal(1).unwrap_or(date),
			Self::All => NaiveDate::MIN,
		}
	}

	/// The first day after the one that begins on `start`.
	pub fn end(self, start: NaiveDate) -> NaiveDate {
		self.shift(start, 1)
	}

	/// The start of the one `by` later, or earlier.
	pub fn shift(self, start: NaiveDate, by: i32) -> NaiveDate {
		let count = by.unsigned_abs();
		let days = |days: u64| {
			let days = Days::new(days * u64::from(count));
			if by < 0 {
				start.checked_sub_days(days)
			} else {
				start.checked_add_days(days)
			}
		};
		let months = |months: u32| {
			let months = Months::new(months * count);
			if by < 0 {
				start.checked_sub_months(months)
			} else {
				start.checked_add_months(months)
			}
		};
		let moved = match self {
			Self::Day => days(1),
			Self::Week => days(7),
			Self::Month => months(1),
			Self::Year => months(12),
			Self::All => Some(NaiveDate::MAX),
		};
		moved.unwrap_or(start)
	}

	/// What the one that begins on `start` is called.
	pub fn title(self, start: NaiveDate) -> String {
		match self {
			Self::Day => start.format("%a, %b %-d, %Y").to_string(),
			Self::Week => {
				let last = self.end(start) - Days::new(1);
				let from = if last.year() == start.year() {
					start.format("%b %-d")
				} else {
					start.format("%b %-d, %Y")
				};
				format!("{from} – {}", last.format("%b %-d, %Y"))
			}
			Self::Month => start.format("%B %Y").to_string(),
			Self::Year => start.format("%Y").to_string(),
			Self::All => "All time".into(),
		}
	}

	/// The same in little room, for under a bar.
	pub fn short_title(self, start: NaiveDate) -> String {
		match self {
			Self::Day | Self::Week => start.format("%b %-d").to_string(),
			Self::Month => start.format("%b").to_string(),
			Self::Year => start.format("%Y").to_string(),
			Self::All => "All".into(),
		}
	}
}

/// Something every workout has a number for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Property {
	#[default]
	Distance,
	Count,
	Duration,
	Pause,
	Energy,
	Speed,
	Pace,
	Ascent,
	Heart,
	Cadence,
	Repetitions,
	Start,
	End,
}

impl Property {
	pub const ALL: [Self; 13] = [
		Self::Distance,
		Self::Count,
		Self::Duration,
		Self::Energy,
		Self::Speed,
		Self::Pace,
		Self::Ascent,
		Self::Heart,
		Self::Cadence,
		Self::Repetitions,
		Self::Pause,
		Self::Start,
		Self::End,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Distance => "Distance",
			Self::Count => "Number of workouts",
			Self::Duration => "Duration",
			Self::Pause => "Pause time",
			Self::Energy => "Energy burned",
			Self::Speed => "Average speed",
			Self::Pace => "Average pace",
			Self::Ascent => "Ascent",
			Self::Heart => "Heart rate",
			Self::Cadence => "Cadence",
			Self::Repetitions => "Steps",
			Self::Start => "Start time",
			Self::End => "End time",
		}
	}

	/// Whether it can be added up. The others are only compared.
	pub fn adds_up(self) -> bool {
		matches!(
			self,
			Self::Distance
				| Self::Count
				| Self::Duration
				| Self::Pause
				| Self::Energy
				| Self::Ascent
				| Self::Repetitions
		)
	}

	/// Its number in a workout that has one: meters, milliseconds, kcal,
	/// m/s, seconds for a kilometer, or minutes into the day.
	pub fn of(self, workout: &Workout) -> Option<f64> {
		let known = |value: f64| (value > 0.0).then_some(value);
		let clock = |at: chrono::DateTime<chrono::Utc>| {
			let local = at.with_timezone(&Local);
			Some(f64::from(local.hour() * 60 + local.minute()))
		};
		match self {
			Self::Distance => known(workout.distance_m),
			Self::Count => Some(1.0),
			Self::Duration => Some(workout.active_ms as f64),
			Self::Pause => Some(workout.pause_ms() as f64),
			Self::Energy => known(workout.energy_kcal),
			Self::Speed => known(workout.speed()),
			Self::Pace => known(workout.speed()).map(|speed| 1000.0 / speed),
			Self::Ascent => (workout.distance_m > 0.0).then_some(workout.ascent_m),
			Self::Heart => known(workout.heart_mean),
			Self::Cadence => known(workout.cadence()),
			Self::Repetitions => known(workout.repetitions as f64),
			Self::Start => clock(workout.started_at),
			Self::End => clock(workout.ended_at),
		}
	}

	pub fn shown(self, value: f64, units: Units) -> String {
		match self {
			Self::Distance => units.distance(value),
			Self::Count | Self::Repetitions => units::trimmed(value, 1),
			Self::Duration | Self::Pause => units::duration(value as i64),
			Self::Energy => units.energy(value),
			Self::Speed => units.speed(value),
			Self::Pace => units.pace(1000.0 / value.max(1.0)),
			Self::Ascent => units.elevation(value),
			Self::Heart => format!("{value:.0} bpm"),
			Self::Cadence => format!("{value:.0} /min"),
			Self::Start | Self::End => {
				let minutes = value.round() as i64;
				format!("{:02}:{:02}", minutes / 60, minutes % 60)
			}
		}
	}
}

/// A property's numbers in one stretch of days.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bucket {
	pub start: NaiveDate,
	pub count: u32,
	pub total: f64,
	pub least: f64,
	pub most: f64,
}

impl Bucket {
	fn empty(start: NaiveDate) -> Self {
		Self {
			start,
			count: 0,
			total: 0.0,
			least: f64::INFINITY,
			most: 0.0,
		}
	}

	fn add(&mut self, value: f64) {
		self.count += 1;
		self.total += value;
		self.least = self.least.min(value);
		self.most = self.most.max(value);
	}

	pub fn mean(&self) -> f64 {
		if self.count > 0 {
			self.total / f64::from(self.count)
		} else {
			0.0
		}
	}

	/// Its sum, for what adds up, or else its mean.
	pub fn value(&self, property: Property) -> f64 {
		if property.adds_up() {
			self.total
		} else {
			self.mean()
		}
	}
}

/// More bars than anybody could look at.
const MAX_BUCKETS: usize = 4000;

/// A bucket for every stretch from the first workout's to the last one's,
/// those without any included.
pub fn history(
	workouts: &[Workout],
	property: Property,
	span: Span,
	first: FirstDayOfWeek,
) -> Vec<Bucket> {
	let mut buckets: BTreeMap<NaiveDate, Bucket> = BTreeMap::new();
	for workout in workouts {
		let start = span.start(workout.date, first);
		let bucket = buckets.entry(start).or_insert_with(|| Bucket::empty(start));
		if let Some(value) = property.of(workout) {
			bucket.add(value);
		}
	}
	let (Some(from), Some(to)) = (
		buckets.first_key_value().map(|(date, _)| *date),
		buckets.last_key_value().map(|(date, _)| *date),
	) else {
		return Vec::new();
	};
	let mut filled = Vec::new();
	let mut start = from;
	while start <= to && filled.len() < MAX_BUCKETS {
		filled.push(
			buckets
				.remove(&start)
				.unwrap_or_else(|| Bucket::empty(start)),
		);
		let next = span.end(start);
		if next <= start {
			break;
		}
		start = next;
	}
	filled
}

/// What was done of one activity, or of all of them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sum {
	pub activity: String,
	pub count: u32,
	pub distance_m: f64,
	pub active_ms: i64,
	pub energy_kcal: f64,
	pub ascent_m: f64,
}

impl Sum {
	fn add(&mut self, workout: &Workout) {
		self.count += 1;
		self.distance_m += workout.distance_m;
		self.active_ms += workout.active_ms;
		self.energy_kcal += workout.energy_kcal;
		self.ascent_m += workout.ascent_m;
	}

	pub fn of<'a>(workouts: impl IntoIterator<Item = &'a Workout>) -> Self {
		let mut sum = Self::default();
		for workout in workouts {
			sum.add(workout);
		}
		sum
	}
}

/// Every activity's sum, the most frequent first.
pub fn by_activity<'a>(workouts: impl IntoIterator<Item = &'a Workout>) -> Vec<Sum> {
	let mut sums: BTreeMap<&str, Sum> = BTreeMap::new();
	for workout in workouts {
		let sum = sums.entry(&workout.activity).or_default();
		sum.activity.clone_from(&workout.activity);
		sum.add(workout);
	}
	let mut sums: Vec<Sum> = sums.into_values().collect();
	sums.sort_by(|a, b| b.count.cmp(&a.count).then(b.active_ms.cmp(&a.active_ms)));
	sums
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::workout::Workout;

	const MONDAY: FirstDayOfWeek = FirstDayOfWeek::Monday;

	fn date(text: &str) -> NaiveDate {
		text.parse().unwrap()
	}

	fn workout(day: &str, activity: &str, meters: f64) -> Workout {
		Workout {
			activity: activity.into(),
			date: date(day),
			distance_m: meters,
			active_ms: 600_000,
			..Workout::default()
		}
	}

	#[test]
	fn spans_begin_and_end_where_the_calendar_does() {
		let day = date("2030-05-15");
		assert_eq!(Span::Week.start(day, MONDAY), date("2030-05-13"));
		assert_eq!(
			Span::Week.start(day, FirstDayOfWeek::Sunday),
			date("2030-05-12")
		);
		assert_eq!(Span::Month.start(day, MONDAY), date("2030-05-01"));
		assert_eq!(Span::Year.end(date("2030-01-01")), date("2031-01-01"));
		assert_eq!(
			Span::Month.shift(date("2030-03-01"), -3),
			date("2029-12-01")
		);
		assert_eq!(
			Span::Week.title(date("2030-05-13")),
			"May 13 – May 19, 2030"
		);
		assert_eq!(
			Span::Week.title(date("2029-12-31")),
			"Dec 31, 2029 – Jan 6, 2030"
		);
	}

	#[test]
	fn weeks_without_workouts_are_there_too() {
		let workouts = [
			workout("2030-05-01", "running", 3000.0),
			workout("2030-05-02", "running", 5000.0),
			workout("2030-05-22", "cycling", 9000.0),
		];
		let history = history(&workouts, Property::Distance, Span::Week, MONDAY);
		let totals: Vec<f64> = history.iter().map(|bucket| bucket.total).collect();
		assert_eq!(totals, [8000.0, 0.0, 0.0, 9000.0]);
		assert_eq!(
			(history[0].mean(), history[0].least, history[0].most),
			(4000.0, 3000.0, 5000.0)
		);
		assert_eq!(history[1].value(Property::Speed), 0.0);
		assert!(super::history(&[], Property::Distance, Span::Week, MONDAY).is_empty());
		assert_eq!(
			super::history(&workouts, Property::Count, Span::All, MONDAY).len(),
			1
		);
	}

	#[test]
	fn activities_are_added_up_on_their_own() {
		let workouts = [
			workout("2030-05-01", "running", 3000.0),
			workout("2030-05-02", "cycling", 5000.0),
			workout("2030-05-22", "cycling", 9000.0),
		];
		let sums = by_activity(&workouts);
		assert_eq!((sums[0].activity.as_str(), sums[0].count), ("cycling", 2));
		assert_eq!(sums[0].distance_m, 14_000.0);
		assert_eq!(Sum::of(&workouts).active_ms, 1_800_000);
	}

	#[test]
	fn every_property_can_be_shown() {
		let workout = workout("2030-05-01", "running", 1800.0);
		for property in Property::ALL {
			if let Some(value) = property.of(&workout) {
				assert!(!property.shown(value, Units::default()).is_empty());
			}
			assert!(!property.shown(0.0, Units::default()).contains("NaN"));
		}
		assert_eq!(
			Property::Pace.shown(Property::Pace.of(&workout).unwrap(), Units::default()),
			"5:33 min/km"
		);
		assert_eq!(Property::Heart.of(&workout), None);
	}
}

// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `recording/background/*.kt` and
// `data/StepSample.kt`.

//! Steps counted all day, and noticing that somebody set off.

use std::collections::VecDeque;

use chrono::{DateTime, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};

/// Quarters of an hour in a day.
pub const WINDOWS: usize = 96;
/// More steps than this in a minute make it an active one.
pub const ACTIVE_STEPS: u32 = 100;
/// The active minutes to aim for in a day.
pub const ACTIVE_GOAL: u32 = 30;
/// How long nothing new is recorded by itself after the last time.
const COOLDOWN_MS: i64 = 10 * 60_000;
/// How often the day is written to the database.
const SAVE_MS: i64 = 3 * 60_000;

/// How brisk a walk has to be to be recorded by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Threshold {
	Low,
	#[default]
	Medium,
	High,
}

impl Threshold {
	pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

	pub fn label(self) -> &'static str {
		match self {
			Self::Low => "Early",
			Self::Medium => "Normal",
			Self::High => "Late",
		}
	}

	/// Steps a minute, and for how many minutes.
	pub fn rule(self) -> (u32, u32) {
		match self {
			Self::Low => (60, 3),
			Self::Medium => (80, 4),
			Self::High => (100, 5),
		}
	}
}

/// The steps of a day, as one phone counted them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StepDay {
	pub date: NaiveDate,
	pub steps: u32,
	pub active_minutes: u32,
	/// The steps of each quarter of an hour.
	pub windows: Vec<u32>,
}

impl StepDay {
	pub fn new(date: NaiveDate) -> Self {
		Self {
			date,
			windows: vec![0; WINDOWS],
			..Self::default()
		}
	}

	/// Whether these are as many steps as somebody set out to take.
	pub fn reaches(&self, goal: u32) -> bool {
		goal > 0 && self.steps >= goal
	}

	/// The steps of each hour.
	pub fn hours(&self) -> Vec<u32> {
		(0..24)
			.map(|hour| self.windows.iter().skip(hour * 4).take(4).sum())
			.collect()
	}
}

/// Counts the steps the phone's sensor reports. It is kept in a file, so a
/// service that Android restarts goes on where it was.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Counter {
	/// The sensor's last number: the steps since the phone was turned on.
	last: Option<u64>,
	today: StepDay,
	/// Days that are over and not in the database yet.
	unsaved: Vec<StepDay>,
	/// The minute that is running, since 1970, and its steps.
	minute: (i64, u32),
	recent: VecDeque<(i64, u32)>,
	quiet_until: i64,
	saved: i64,
}

/// What came of a reading.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Counted {
	pub new: u32,
	/// Somebody set off, and a recording should begin.
	pub set_off: bool,
	/// The days to put in the database now, if any.
	pub save: Vec<StepDay>,
}

impl Counter {
	pub fn today(&self) -> &StepDay {
		&self.today
	}

	/// The sensor said `total` at `at`, in milliseconds since 1970.
	pub fn feed(&mut self, at: i64, total: u64, threshold: Option<Threshold>) -> Counted {
		let Some(moment) = DateTime::<Utc>::from_timestamp_millis(at) else {
			return Counted::default();
		};
		self.feed_at(
			at,
			moment.with_timezone(&Local).naive_local(),
			total,
			threshold,
		)
	}

	fn feed_at(
		&mut self,
		at: i64,
		local: chrono::NaiveDateTime,
		total: u64,
		threshold: Option<Threshold>,
	) -> Counted {
		let new = match self.last.replace(total) {
			None => 0,
			// The phone was turned off and on, and counts from zero again.
			Some(last) if total < last => total,
			Some(last) => total - last,
		}
		.min(100_000) as u32;
		let mut counted = Counted {
			new,
			..Counted::default()
		};
		if self.today.date != local.date() {
			let day = std::mem::replace(&mut self.today, StepDay::new(local.date()));
			if day.steps > 0 {
				self.unsaved.push(day);
			}
			self.saved = 0;
		}
		self.today.windows.resize(WINDOWS, 0);
		let window = (local.num_seconds_from_midnight() / 900) as usize;
		self.today.steps += counted.new;
		self.today.windows[window.min(WINDOWS - 1)] += counted.new;

		let minute = at.div_euclid(60_000);
		if self.minute.0 != minute {
			self.minute = (minute, 0);
		}
		let was_active = self.minute.1 > ACTIVE_STEPS;
		self.minute.1 += counted.new;
		if !was_active && self.minute.1 > ACTIVE_STEPS {
			self.today.active_minutes += 1;
		}

		self.recent.push_back((at, counted.new));
		if let Some(threshold) = threshold {
			let (rate, minutes) = threshold.rule();
			let from = at - i64::from(minutes) * 60_000;
			while self.recent.front().is_some_and(|(at, _)| *at <= from) {
				self.recent.pop_front();
			}
			let steps: u32 = self.recent.iter().map(|(_, steps)| steps).sum();
			if steps >= rate * minutes && at >= self.quiet_until {
				counted.set_off = true;
				self.hush(at);
			}
		} else {
			self.recent.clear();
		}

		if !self.unsaved.is_empty() || at - self.saved >= SAVE_MS {
			counted.save = self.unsaved.clone();
			if self.today.steps > 0 {
				counted.save.push(self.today.clone());
			}
			self.saved = at;
		}
		counted
	}

	/// Notices nobody setting off for a while: a recording is running, or was.
	pub fn hush(&mut self, at: i64) {
		self.quiet_until = at + COOLDOWN_MS;
		self.recent.clear();
	}

	/// The days it handed over are in the database.
	pub fn kept(&mut self) {
		self.unsaved.clear();
	}
}

/// Steps in a row of days, and what a chart of them needs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Total {
	pub steps: u32,
	pub active_minutes: u32,
	/// Days with any steps.
	pub days: u32,
}

impl Total {
	pub fn of<'a>(days: impl IntoIterator<Item = &'a StepDay>) -> Self {
		days.into_iter().fold(Self::default(), |sum, day| Self {
			steps: sum.steps + day.steps,
			active_minutes: sum.active_minutes + day.active_minutes,
			days: sum.days + u32::from(day.steps > 0),
		})
	}

	/// The steps of a day on which there were any.
	pub fn mean(&self) -> u32 {
		self.steps.checked_div(self.days).unwrap_or(0)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Feeds readings at a time of day on some day, which stands for UTC too.
	fn feed(
		counter: &mut Counter,
		day: u32,
		seconds: i64,
		total: u64,
		threshold: Option<Threshold>,
	) -> Counted {
		let midnight = NaiveDate::from_ymd_opt(2030, 5, day)
			.unwrap()
			.and_time(chrono::NaiveTime::MIN);
		let local = midnight + chrono::Duration::seconds(seconds);
		counter.feed_at(local.and_utc().timestamp_millis(), local, total, threshold)
	}

	#[test]
	fn steps_land_in_their_quarter_of_an_hour() {
		let mut counter = Counter::default();
		// What the phone counted before nobody asked for.
		assert_eq!(feed(&mut counter, 1, 28_800, 5000, None).new, 0);
		assert_eq!(feed(&mut counter, 1, 28_860, 5100, None).new, 100);
		assert_eq!(feed(&mut counter, 1, 30_000, 5150, None).new, 50);
		let today = counter.today();
		assert_eq!(today.steps, 150);
		assert_eq!((today.windows[32], today.windows[33]), (100, 50));
		assert_eq!(today.hours()[8], 150);
	}

	#[test]
	fn turning_the_phone_off_and_on_loses_nothing() {
		let mut counter = Counter::default();
		feed(&mut counter, 1, 100, 9000, None);
		feed(&mut counter, 1, 200, 9010, None);
		assert_eq!(feed(&mut counter, 1, 500, 40, None).new, 40);
		assert_eq!(counter.today().steps, 50);
	}

	#[test]
	fn a_brisk_minute_is_an_active_one() {
		let mut counter = Counter::default();
		feed(&mut counter, 1, 0, 0, None);
		for second in 1..=180 {
			feed(&mut counter, 1, second, second as u64 * 2, None);
		}
		assert_eq!(counter.today().active_minutes, 3);
	}

	#[test]
	fn a_day_that_is_over_is_handed_over_until_it_is_kept() {
		let mut counter = Counter::default();
		feed(&mut counter, 1, 80_000, 0, None);
		feed(&mut counter, 1, 80_001, 30, None);
		let saved = feed(&mut counter, 2, 10, 45, None).save;
		assert_eq!(saved.len(), 2);
		assert_eq!((saved[0].steps, saved[1].steps), (30, 15));
		// The database was busy: they come again.
		assert_eq!(feed(&mut counter, 2, 11, 45, None).save.len(), 2);
		counter.kept();
		assert!(feed(&mut counter, 2, 12, 46, None).save.is_empty());
		assert_eq!(feed(&mut counter, 2, 300, 50, None).save.len(), 1);
	}

	#[test]
	fn setting_off_is_noticed_once() {
		let mut counter = Counter::default();
		let mut noticed = Vec::new();
		for second in 0..1500 {
			let total = second as u64 * 3 / 2;
			if feed(&mut counter, 1, second, total, Some(Threshold::Medium)).set_off {
				noticed.push(second);
			}
		}
		// 320 steps at 90 a minute, and again after every ten minutes.
		assert_eq!(noticed.len(), 3, "{noticed:?}");
		assert!((200..240).contains(&noticed[0]), "{noticed:?}");
		assert!(noticed[1] - noticed[0] >= 600);
		// Strolling is not setting off.
		let mut counter = Counter::default();
		for second in 0..1500 {
			let counted = feed(
				&mut counter,
				1,
				second,
				second as u64,
				Some(Threshold::Medium),
			);
			assert!(!counted.set_off);
		}
	}

	#[test]
	fn the_mean_is_of_days_with_steps() {
		let day = |steps| StepDay {
			steps,
			..StepDay::default()
		};
		let total = Total::of(&[day(4000), day(0), day(8000)]);
		assert_eq!((total.mean(), total.days), (6000, 2));
		assert_eq!(Total::default().mean(), 0);
	}
}

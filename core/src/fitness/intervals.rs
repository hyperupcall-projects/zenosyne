// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `data/IntervalSet.java`, `Interval.java`
// and `recording/announcement/interval`.

//! Interval sets: spoken names, each for a time, over and over.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Interval {
	/// What is said when it begins.
	pub name: String,
	pub seconds: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IntervalSet {
	pub id: String,
	pub name: String,
	pub intervals: Vec<Interval>,
}

impl IntervalSet {
	/// One round of it.
	pub fn length_ms(&self) -> i64 {
		self.intervals
			.iter()
			.map(|interval| i64::from(interval.seconds) * 1000)
			.sum()
	}

	/// Whether it can be run through: without any time it would never end.
	pub fn is_usable(&self) -> bool {
		self.length_ms() > 0
	}

	/// The intervals that begin after `after` and up to `until`, each with
	/// when it does, in milliseconds since the set was started.
	pub fn begun(&self, after: i64, until: i64) -> Vec<(i64, &Interval)> {
		let length = self.length_ms();
		if length <= 0 || until <= after {
			return Vec::new();
		}
		let mut begun = Vec::new();
		let mut round = (after.max(0) / length) * length;
		while round <= until {
			let mut at = round;
			for interval in &self.intervals {
				if at > after && at <= until && interval.seconds > 0 {
					begun.push((at, interval));
				}
				at += i64::from(interval.seconds) * 1000;
			}
			round += length;
		}
		begun
	}

	/// The interval running at `at`, and how much of it is left.
	pub fn at(&self, at: i64) -> Option<(&Interval, i64)> {
		let length = self.length_ms();
		if length <= 0 || at < 0 {
			return None;
		}
		let mut left = at % length;
		for interval in &self.intervals {
			let long = i64::from(interval.seconds) * 1000;
			if left < long {
				return Some((interval, long - left));
			}
			left -= long;
		}
		None
	}
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;

	pub(crate) fn fast_and_slow() -> IntervalSet {
		IntervalSet {
			id: "set".into(),
			name: "Sprints".into(),
			intervals: vec![
				Interval {
					name: "Fast".into(),
					seconds: 30,
				},
				Interval {
					name: "Slow".into(),
					seconds: 60,
				},
			],
		}
	}

	#[test]
	fn a_set_goes_round_and_round() {
		let set = fast_and_slow();
		let names = |after, until| -> Vec<(i64, String)> {
			set.begun(after, until)
				.into_iter()
				.map(|(at, interval)| (at / 1000, interval.name.clone()))
				.collect()
		};
		assert_eq!(names(-1, 0), [(0, "Fast".into())]);
		assert_eq!(names(0, 29_999), []);
		assert_eq!(
			names(0, 120_000),
			[
				(30, "Slow".into()),
				(90, "Fast".into()),
				(120, "Slow".into())
			]
		);
		assert_eq!(names(90_000, 91_000), []);
	}

	#[test]
	fn it_knows_what_is_running() {
		let set = fast_and_slow();
		let (interval, left) = set.at(100_000).unwrap();
		assert_eq!((interval.name.as_str(), left), ("Fast", 20_000));
		assert_eq!(set.at(-5), None);
	}

	#[test]
	fn a_set_without_any_time_never_runs() {
		let set = IntervalSet {
			intervals: vec![Interval::default()],
			..IntervalSet::default()
		};
		assert!(!set.is_usable());
		assert!(set.begun(-1, 100_000).is_empty());
		assert_eq!(set.at(5), None);
	}
}

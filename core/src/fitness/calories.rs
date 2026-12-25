// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// Translated from FitoTrack (see `super`): `data/calorie/*.kt`.

//! The energy a workout takes, from how hard it is, how long it goes on and
//! how much it climbs.

use super::activity::{self, Activity};

/// Taken when no weight is known.
pub const USUAL_WEIGHT_KG: f64 = 80.0;

/// Miles per hour and how hard that is, from the Compendium of Physical
/// Activities.
const WALKING: &[(f64, f64)] = &[
	(2.0, 2.8),
	(2.5, 3.0),
	(3.0, 3.5),
	(3.5, 4.3),
	(4.0, 5.0),
	(5.0, 8.3),
];
const RUNNING: &[(f64, f64)] = &[
	(4.0, 6.0),
	(5.0, 8.3),
	(5.2, 9.0),
	(6.0, 9.8),
	(6.7, 10.5),
	(7.0, 11.0),
	(7.5, 11.8),
	(8.0, 11.8),
	(8.6, 12.3),
	(9.0, 12.8),
	(10.0, 14.5),
	(11.0, 16.0),
	(12.0, 19.0),
	(13.0, 19.8),
	(14.0, 23.0),
];
const CYCLING: &[(f64, f64)] = &[
	(5.5, 3.5),
	(9.4, 5.8),
	(11.0, 6.8),
	(13.0, 8.0),
	(15.0, 10.0),
	(17.5, 12.0),
];

/// The straight line that fits `points` best, at `x`.
fn fitted(points: &[(f64, f64)], x: f64) -> f64 {
	let count = points.len() as f64;
	let mean_x = points.iter().map(|(x, _)| x).sum::<f64>() / count;
	let mean_y = points.iter().map(|(_, y)| y).sum::<f64>() / count;
	let (mut over, mut under) = (0.0, 0.0);
	for (px, py) in points {
		over += (px - mean_x) * (py - mean_y);
		under += (px - mean_x).powi(2);
	}
	mean_y + over / under * (x - mean_x)
}

/// How hard `activity` is at this speed (m/s), as a multiple of resting.
pub fn effort(activity: &Activity, mps: f64) -> f64 {
	let kmh = if mps.is_finite() {
		mps.max(0.0) * 3.6
	} else {
		0.0
	};
	let mph = kmh * 0.621_371;
	let by_table = match activity.id.as_str() {
		activity::WALKING | activity::HIKING => fitted(WALKING, mph),
		activity::RUNNING => fitted(RUNNING, mph),
		activity::CYCLING => fitted(CYCLING, mph),
		_ => 0.0,
	};
	if by_table > 0.0 {
		return by_table;
	}
	match activity.id.as_str() {
		activity::RUNNING | activity::WALKING | activity::HIKING => (0.97 * kmh).max(3.0),
		activity::CYCLING => (0.00818 * kmh * kmh + 0.1925 * kmh + 1.13).max(3.5),
		activity::INLINE_SKATING => (0.6747 * kmh - 2.1893).max(3.0),
		activity::SKATEBOARDING => (0.43 * kmh + 0.89).max(4.0),
		activity::ROWING => (0.18 * kmh * kmh - 1.375 * kmh + 5.2).max(2.5),
		_ => activity.met.max(0.0),
	}
}

/// Kilocalories for `active_ms` of `activity` at `mps` on average.
pub fn burned(activity: &Activity, weight_kg: f64, active_ms: i64, ascent_m: f64, mps: f64) -> f64 {
	let effort = effort(activity, mps);
	if effort <= 0.0 || active_ms <= 0 {
		return 0.0;
	}
	let minutes = active_ms as f64 / 60_000.0;
	minutes * (effort * 3.5 * weight_kg) / 200.0 + ascent_m.max(0.0).round()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::activity::Activities;

	#[test]
	fn effort_grows_with_speed() {
		let activities = Activities::default();
		for id in ["running", "walking", "cycling", "inline_skating"] {
			let activity = activities.get(id);
			let efforts: Vec<f64> = [2.0, 3.0, 5.0, 8.0].map(|mps| effort(activity, mps)).into();
			assert!(efforts.is_sorted(), "{id}: {efforts:?}");
			assert!(efforts[0] >= 1.0, "{id}: {efforts:?}");
		}
		// Six miles an hour is 9.8 in the table the line is fitted to.
		let running = effort(activities.get("running"), 6.0 * 1.609_344 / 3.6);
		assert!((9.0..10.5).contains(&running), "{running}");
	}

	#[test]
	fn an_hour_of_running_burns_what_one_expects() {
		let activities = Activities::default();
		let hour = 3_600_000;
		let kcal = burned(activities.get("running"), 80.0, hour, 0.0, 10.0 / 3.6);
		assert!((750.0..900.0).contains(&kcal), "{kcal}");
		let climbing = burned(activities.get("running"), 80.0, hour, 300.0, 10.0 / 3.6);
		assert!((climbing - kcal - 300.0).abs() < 1e-9);
	}

	#[test]
	fn standing_still_and_the_unknown_burn_nothing_odd() {
		let activities = Activities::default();
		assert_eq!(burned(activities.get("other"), 80.0, 60_000, 0.0, 2.0), 0.0);
		assert_eq!(burned(activities.get("running"), 80.0, 0, 0.0, 2.0), 0.0);
		// The line for walking goes below zero at a standstill.
		assert!(effort(activities.get("walking"), 0.0) >= 0.0);
		assert!(effort(activities.get("cycling"), f64::NAN) >= 0.0);
	}
}

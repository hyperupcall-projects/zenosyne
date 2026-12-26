// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// Translated from FitoTrack (see `super`): `util/unit/*.java`.

//! How the distances, speeds, heights and times of workouts are written and
//! spoken, in the units of [`crate::units`].

use crate::units::{CM_PER_INCH, SpeedUnit};
pub use crate::units::{Units, trimmed};

const MILES_PER_KM: f64 = 0.621_371_192_237_334;
const FEET_PER_M: f64 = 3.280_839_895_013_123;

fn plural(count: f64, one: &'static str, many: &'static str) -> &'static str {
	if count == 1.0 { one } else { many }
}

impl Units {
	// ---- distance

	/// Kilometers or miles.
	pub fn long(self, meters: f64) -> f64 {
		if self.in_miles() {
			meters / 1000.0 * MILES_PER_KM
		} else {
			meters / 1000.0
		}
	}

	pub fn from_long(self, long: f64) -> f64 {
		if self.in_miles() {
			long / MILES_PER_KM * 1000.0
		} else {
			long * 1000.0
		}
	}

	pub fn long_unit(self) -> &'static str {
		if self.in_miles() { "mi" } else { "km" }
	}

	/// Meters or feet, for short distances and for heights.
	pub fn short(self, meters: f64) -> f64 {
		if self.in_miles() {
			meters * FEET_PER_M
		} else {
			meters
		}
	}

	pub fn from_short(self, short: f64) -> f64 {
		short / self.short(1.0)
	}

	pub fn short_unit(self) -> &'static str {
		if self.in_miles() { "ft" } else { "m" }
	}

	fn short_spoken(self, meters: f64) -> String {
		let short = self.short(meters).round();
		let unit = if self.in_miles() {
			plural(short, "foot", "feet")
		} else {
			plural(short, "meter", "meters")
		};
		format!("{short} {unit}")
	}

	pub fn distance(self, meters: f64) -> String {
		if meters >= 1000.0 {
			format!("{:.2} {}", self.long(meters), self.long_unit())
		} else {
			format!("{:.0} {}", self.short(meters), self.short_unit())
		}
	}

	pub fn distance_spoken(self, meters: f64) -> String {
		if meters < 1000.0 {
			return self.short_spoken(meters);
		}
		let long = self.long(meters);
		let unit = if self.in_miles() {
			plural(long, "mile", "miles")
		} else {
			plural(long, "kilometer", "kilometers")
		};
		format!("{} {unit}", trimmed(long, 2))
	}

	pub fn elevation(self, meters: f64) -> String {
		format!("{} {}", trimmed(self.short(meters), 0), self.short_unit())
	}

	pub fn elevation_spoken(self, meters: f64) -> String {
		self.short_spoken(meters)
	}

	// ---- speed

	pub fn speed_value(self, mps: f64) -> f64 {
		match self.speed {
			SpeedUnit::KilometersPerHour => mps * 3.6,
			SpeedUnit::MilesPerHour => mps * 3.6 * MILES_PER_KM,
		}
	}

	pub fn from_speed(self, speed: f64) -> f64 {
		speed / self.speed_value(1.0)
	}

	pub fn speed_unit(self) -> &'static str {
		match self.speed {
			SpeedUnit::KilometersPerHour => "km/h",
			SpeedUnit::MilesPerHour => "mph",
		}
	}

	pub fn speed(self, mps: f64) -> String {
		format!("{:.1} {}", self.speed_value(mps), self.speed_unit())
	}

	pub fn speed_spoken(self, mps: f64) -> String {
		let unit = match self.speed {
			SpeedUnit::KilometersPerHour => "kilometers per hour",
			SpeedUnit::MilesPerHour => "miles per hour",
		};
		format!("{:.0} {unit}", self.speed_value(mps))
	}

	/// Seconds for a kilometer or a mile, or `None` when standing still.
	pub fn pace_value(self, mps: f64) -> Option<f64> {
		(mps > 0.05).then(|| self.from_long(1.0) / mps)
	}

	pub fn pace_unit(self) -> &'static str {
		if self.in_miles() { "min/mi" } else { "min/km" }
	}

	pub fn pace(self, mps: f64) -> String {
		match self.pace_value(mps) {
			Some(seconds) => {
				let seconds = seconds.round() as i64;
				format!("{}:{:02} {}", seconds / 60, seconds % 60, self.pace_unit())
			}
			None => format!("– {}", self.pace_unit()),
		}
	}

	pub fn pace_spoken(self, mps: f64) -> String {
		let Some(seconds) = self.pace_value(mps) else {
			return "standing still".into();
		};
		let seconds = seconds.round() as i64;
		let per = if self.in_miles() { "mile" } else { "kilometer" };
		format!("{} per {per}", spoken_time(seconds * 1000, true))
	}

	/// A step's length, in centimeters or inches.
	pub fn step(self, meters: f64) -> f64 {
		if self.in_miles() {
			meters * 100.0 / CM_PER_INCH
		} else {
			meters * 100.0
		}
	}

	pub fn from_step(self, step: f64) -> f64 {
		step / self.step(1.0)
	}

	pub fn step_unit(self) -> &'static str {
		if self.in_miles() { "in" } else { "cm" }
	}
}

/// `1:05:09`, or `05:09` below an hour.
pub fn clock(ms: i64) -> String {
	let seconds = ms.max(0) / 1000;
	let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
	if hours > 0 {
		format!("{hours}:{minutes:02}:{seconds:02}")
	} else {
		format!("{minutes:02}:{seconds:02}")
	}
}

/// `1 h 5 min`, `25 min`, `40 s`: for lists, where seconds rarely matter.
pub fn duration(ms: i64) -> String {
	let seconds = ms.max(0) / 1000;
	if seconds < 60 {
		return format!("{seconds} s");
	}
	let minutes = (seconds + 30) / 60;
	match (minutes / 60, minutes % 60) {
		(0, minutes) => format!("{minutes} min"),
		(hours, 0) => format!("{hours} h"),
		(hours, minutes) => format!("{hours} h {minutes} min"),
	}
}

/// `1 hour and 5 minutes`.
pub fn spoken_time(ms: i64, with_seconds: bool) -> String {
	let seconds = ms.max(0) / 1000;
	let mut parts = Vec::new();
	let mut push = |count: i64, one: &str, many: &str| {
		parts.push(format!("{count} {}", if count == 1 { one } else { many }));
	};
	let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
	if hours > 0 {
		push(hours, "hour", "hours");
	}
	if minutes > 0 || (hours == 0 && !with_seconds) {
		push(minutes, "minute", "minutes");
	}
	if with_seconds && (rest > 0 || (hours == 0 && minutes == 0)) {
		push(rest, "second", "seconds");
	}
	parts.join(" and ")
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::units::DistanceUnit;

	fn miles() -> Units {
		Units {
			distance: DistanceUnit::Miles,
			speed: SpeedUnit::MilesPerHour,
			..Units::default()
		}
	}

	#[test]
	fn distances_switch_to_the_long_unit_at_a_kilometer() {
		let metric = Units::default();
		assert_eq!(metric.distance(999.0), "999 m");
		assert_eq!(metric.distance(1234.0), "1.23 km");
		assert_eq!(miles().distance(500.0), "1640 ft");
		assert_eq!(miles().distance(1609.344), "1.00 mi");
	}

	#[test]
	fn speeds_and_paces() {
		let metric = Units::default();
		assert_eq!(metric.speed(2.5), "9.0 km/h");
		assert_eq!(metric.pace(1000.0 / 330.0), "5:30 min/km");
		assert_eq!(metric.pace(0.0), "– min/km");
		assert_eq!(miles().speed(2.5), "5.6 mph");
		assert_eq!(miles().pace(1609.344 / 480.0), "8:00 min/mi");
		assert!((metric.from_speed(metric.speed_value(3.3)) - 3.3).abs() < 1e-9);
		// Each has a choice of its own, and a pace goes with the distance.
		let mixed = Units {
			speed: SpeedUnit::MilesPerHour,
			..Units::default()
		};
		assert_eq!(mixed.speed(2.5), "5.6 mph");
		assert_eq!(mixed.pace(1000.0 / 330.0), "5:30 min/km");
	}

	#[test]
	fn small_distances_follow_the_long_ones() {
		assert_eq!(miles().elevation(100.0), "328 ft");
		assert_eq!(miles().elevation_spoken(0.3048), "1 foot");
		assert_eq!(miles().step_unit(), "in");
		assert_eq!(Units::default().elevation(-0.2), "0 m");
		assert_eq!(Units::default().step_unit(), "cm");
	}

	#[test]
	fn times_are_written_and_spoken() {
		assert_eq!(clock(65_000), "01:05");
		assert_eq!(clock(3_909_000), "1:05:09");
		assert_eq!(duration(3_600_000), "1 h");
		assert_eq!(duration(3_900_000), "1 h 5 min");
		assert_eq!(duration(40_000), "40 s");
		assert_eq!(spoken_time(3_660_000, false), "1 hour and 1 minute");
		assert_eq!(spoken_time(30_000, false), "0 minutes");
		assert_eq!(spoken_time(330_000, true), "5 minutes and 30 seconds");
	}

	#[test]
	fn numbers_are_spoken_without_trailing_zeros() {
		let metric = Units::default();
		assert_eq!(metric.distance_spoken(2000.0), "2 kilometers");
		assert_eq!(metric.distance_spoken(1000.0), "1 kilometer");
		assert_eq!(metric.distance_spoken(1.0), "1 meter");
	}
}

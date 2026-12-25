// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// Translated from FitoTrack (see `super`): `util/unit/*.java`.

//! How distances, speeds, heights, energy and times are written and spoken.

use serde::{Deserialize, Serialize};

const MILES_PER_KM: f64 = 0.621_371_192_237_334;
const YARDS_PER_M: f64 = 1.093_613_298_337_708;
const FEET_PER_M: f64 = 3.280_839_895_013_123;
const LB_PER_KG: f64 = 2.204_622_621_848_776;
const KJ_PER_KCAL: f64 = 4.1868;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum System {
	#[default]
	Metric,
	/// Metric, with speeds in meters per second.
	MetricSeconds,
	Imperial,
	/// Imperial, with heights in meters.
	ImperialMeters,
	/// Miles and feet.
	UsCustomary,
}

/// The units everything in the Fitness Tracker is shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Units {
	pub system: System,
	pub kilojoules: bool,
}

impl System {
	pub const ALL: [Self; 5] = [
		Self::Metric,
		Self::MetricSeconds,
		Self::Imperial,
		Self::ImperialMeters,
		Self::UsCustomary,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Metric => "Metric",
			Self::MetricSeconds => "Metric, speed in m/s",
			Self::Imperial => "Imperial",
			Self::ImperialMeters => "Imperial, height in meters",
			Self::UsCustomary => "US customary",
		}
	}

	/// What it uses, for a list of the systems.
	pub fn note(self) -> &'static str {
		match self {
			Self::Metric => "km, m, km/h, kg",
			Self::MetricSeconds => "km, m, m/s, kg",
			Self::Imperial => "mi, yd, mi/h, lb",
			Self::ImperialMeters => "mi, yd, mi/h, lb, height in m",
			Self::UsCustomary => "mi, ft, mi/h, lb",
		}
	}

	fn is_metric(self) -> bool {
		matches!(self, Self::Metric | Self::MetricSeconds)
	}
}

fn plural(count: f64, one: &'static str, many: &'static str) -> &'static str {
	if count == 1.0 { one } else { many }
}

/// A number with up to `digits` decimals and no trailing zeros.
pub fn trimmed(value: f64, digits: usize) -> String {
	let text = format!("{value:.digits$}");
	let text = if text.contains('.') {
		text.trim_end_matches('0').trim_end_matches('.')
	} else {
		&text
	};
	if text == "-0" {
		"0".into()
	} else {
		text.to_owned()
	}
}

impl Units {
	pub fn new(system: System, kilojoules: bool) -> Self {
		Self { system, kilojoules }
	}

	// ---- distance

	/// Kilometers or miles.
	pub fn long(self, meters: f64) -> f64 {
		if self.system.is_metric() {
			meters / 1000.0
		} else {
			meters / 1000.0 * MILES_PER_KM
		}
	}

	pub fn from_long(self, long: f64) -> f64 {
		if self.system.is_metric() {
			long * 1000.0
		} else {
			long / MILES_PER_KM * 1000.0
		}
	}

	pub fn long_unit(self) -> &'static str {
		if self.system.is_metric() { "km" } else { "mi" }
	}

	fn short(self, meters: f64) -> f64 {
		match self.system {
			System::Metric | System::MetricSeconds => meters,
			System::Imperial | System::ImperialMeters => meters * YARDS_PER_M,
			System::UsCustomary => meters * FEET_PER_M,
		}
	}

	pub fn from_short(self, short: f64) -> f64 {
		short / self.short(1.0)
	}

	pub fn short_unit(self) -> &'static str {
		match self.system {
			System::Metric | System::MetricSeconds => "m",
			System::Imperial | System::ImperialMeters => "yd",
			System::UsCustomary => "ft",
		}
	}

	pub fn distance(self, meters: f64) -> String {
		if meters >= 1000.0 {
			format!("{:.2} {}", self.long(meters), self.long_unit())
		} else {
			format!("{:.0} {}", self.short(meters), self.short_unit())
		}
	}

	pub fn distance_spoken(self, meters: f64) -> String {
		if meters >= 1000.0 {
			let long = self.long(meters);
			let unit = if self.system.is_metric() {
				plural(long, "kilometer", "kilometers")
			} else {
				plural(long, "mile", "miles")
			};
			format!("{} {unit}", trimmed(long, 2))
		} else {
			let short = self.short(meters).round();
			let unit = match self.system {
				System::Metric | System::MetricSeconds => plural(short, "meter", "meters"),
				System::Imperial | System::ImperialMeters => plural(short, "yard", "yards"),
				System::UsCustomary => plural(short, "foot", "feet"),
			};
			format!("{short} {unit}")
		}
	}

	// ---- height

	pub fn height(self, meters: f64) -> f64 {
		if self.height_unit() == "m" {
			meters
		} else {
			meters * FEET_PER_M
		}
	}

	pub fn from_height(self, height: f64) -> f64 {
		height / self.height(1.0)
	}

	pub fn height_unit(self) -> &'static str {
		match self.system {
			System::Metric | System::MetricSeconds | System::ImperialMeters => "m",
			System::Imperial | System::UsCustomary => "ft",
		}
	}

	pub fn elevation(self, meters: f64) -> String {
		format!("{} {}", trimmed(self.height(meters), 0), self.height_unit())
	}

	pub fn elevation_spoken(self, meters: f64) -> String {
		let height = self.height(meters).round();
		let unit = if self.height_unit() == "m" {
			plural(height, "meter", "meters")
		} else {
			plural(height, "foot", "feet")
		};
		format!("{height} {unit}")
	}

	// ---- speed

	pub fn speed_value(self, mps: f64) -> f64 {
		match self.system {
			System::Metric => mps * 3.6,
			System::MetricSeconds => mps,
			_ => mps * 3.6 * MILES_PER_KM,
		}
	}

	pub fn from_speed(self, speed: f64) -> f64 {
		speed / self.speed_value(1.0)
	}

	pub fn speed_unit(self) -> &'static str {
		match self.system {
			System::Metric => "km/h",
			System::MetricSeconds => "m/s",
			_ => "mi/h",
		}
	}

	pub fn speed(self, mps: f64) -> String {
		format!("{:.1} {}", self.speed_value(mps), self.speed_unit())
	}

	pub fn speed_spoken(self, mps: f64) -> String {
		let value = self.speed_value(mps);
		match self.system {
			// Whole meters per second would say almost nothing.
			System::MetricSeconds => format!("{} meters per second", trimmed(value, 1)),
			System::Metric => format!("{value:.0} kilometers per hour"),
			_ => format!("{value:.0} miles per hour"),
		}
	}

	/// Seconds for a kilometer or a mile, or `None` when standing still.
	pub fn pace_value(self, mps: f64) -> Option<f64> {
		(mps > 0.05).then(|| self.from_long(1.0) / mps)
	}

	pub fn pace_unit(self) -> &'static str {
		if self.system.is_metric() {
			"min/km"
		} else {
			"min/mi"
		}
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
		let per = if self.system.is_metric() {
			"kilometer"
		} else {
			"mile"
		};
		format!("{} per {per}", spoken_time(seconds * 1000, true))
	}

	// ---- weight and energy

	pub fn weight(self, kg: f64) -> f64 {
		if self.system.is_metric() {
			kg
		} else {
			kg * LB_PER_KG
		}
	}

	pub fn from_weight(self, weight: f64) -> f64 {
		weight / self.weight(1.0)
	}

	pub fn weight_unit(self) -> &'static str {
		if self.system.is_metric() { "kg" } else { "lb" }
	}

	pub fn energy_value(self, kcal: f64) -> f64 {
		if self.kilojoules {
			kcal * KJ_PER_KCAL
		} else {
			kcal
		}
	}

	pub fn energy_unit(self) -> &'static str {
		if self.kilojoules { "kJ" } else { "kcal" }
	}

	pub fn energy(self, kcal: f64) -> String {
		format!("{:.0} {}", self.energy_value(kcal), self.energy_unit())
	}

	/// A step's length, in centimeters or inches.
	pub fn step(self, meters: f64) -> f64 {
		if self.system.is_metric() {
			meters * 100.0
		} else {
			meters * 100.0 / 2.54
		}
	}

	pub fn from_step(self, step: f64) -> f64 {
		step / self.step(1.0)
	}

	pub fn step_unit(self) -> &'static str {
		if self.system.is_metric() { "cm" } else { "in" }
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

	fn units(system: System) -> Units {
		Units::new(system, false)
	}

	#[test]
	fn distances_switch_to_the_long_unit_at_a_kilometer() {
		let metric = units(System::Metric);
		assert_eq!(metric.distance(999.0), "999 m");
		assert_eq!(metric.distance(1234.0), "1.23 km");
		assert_eq!(units(System::Imperial).distance(500.0), "547 yd");
		assert_eq!(units(System::UsCustomary).distance(500.0), "1640 ft");
		assert_eq!(units(System::Imperial).distance(1609.344), "1.00 mi");
	}

	#[test]
	fn speeds_and_paces() {
		let metric = units(System::Metric);
		assert_eq!(metric.speed(2.5), "9.0 km/h");
		assert_eq!(metric.pace(1000.0 / 330.0), "5:30 min/km");
		assert_eq!(metric.pace(0.0), "– min/km");
		assert_eq!(units(System::MetricSeconds).speed(2.5), "2.5 m/s");
		assert_eq!(
			units(System::Imperial).pace(1609.344 / 480.0),
			"8:00 min/mi"
		);
		assert!((metric.from_speed(metric.speed_value(3.3)) - 3.3).abs() < 1e-9);
	}

	#[test]
	fn heights_follow_the_system() {
		assert_eq!(units(System::Imperial).elevation(100.0), "328 ft");
		assert_eq!(units(System::ImperialMeters).elevation(100.0), "100 m");
		assert_eq!(units(System::Metric).elevation(-0.2), "0 m");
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
		let metric = units(System::Metric);
		assert_eq!(metric.distance_spoken(2000.0), "2 kilometers");
		assert_eq!(metric.distance_spoken(1000.0), "1 kilometer");
		assert_eq!(metric.distance_spoken(1.0), "1 meter");
	}

	#[test]
	fn energy_can_be_in_kilojoules() {
		assert_eq!(Units::new(System::Metric, true).energy(100.0), "419 kJ");
		assert_eq!(units(System::Metric).energy(99.6), "100 kcal");
	}
}

// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// Translated from FitoTrack (see `super`): `recording/information/*.kt` and
// `ui/workout/information`.

//! The numbers a recording can show or speak, and those a finished workout
//! can be shared with.

use chrono::{DateTime, Local, Timelike};
use serde::{Deserialize, Serialize};

use super::units::{self, Units};
use super::workout::Workout;
use crate::units::EnergyUnit;

/// Where a recording is right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Numbers {
	pub active_ms: i64,
	pub total_ms: i64,
	pub distance_m: f64,
	pub energy_kcal: f64,
	pub ascent_m: f64,
	/// GPS elevation above sea level, when the fix reported it.
	pub elevation_m: Option<f64>,
	pub descent_m: f64,
	/// Meters per second, now.
	pub speed: f64,
	/// Beats per minute, while a sensor is there.
	pub heart: Option<u16>,
	/// Steps, or whatever is counted, a minute.
	pub cadence: f64,
	pub repetitions: i64,
}

impl Numbers {
	pub fn pause_ms(&self) -> i64 {
		(self.total_ms - self.active_ms).max(0)
	}

	pub fn mean_speed(&self) -> f64 {
		over(self.distance_m, self.active_ms)
	}

	pub fn mean_speed_total(&self) -> f64 {
		over(self.distance_m, self.total_ms)
	}
}

fn over(amount: f64, ms: i64) -> f64 {
	if ms > 0 {
		amount / (ms as f64 / 1000.0)
	} else {
		0.0
	}
}

/// A number shown or spoken during a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Info {
	Clock,
	Duration,
	Distance,
	Speed,
	MeanSpeed,
	MeanSpeedTotal,
	Pace,
	MeanPace,
	Energy,
	Pause,
	Ascent,
	Elevation,
	Heart,
	Cadence,
	MeanCadence,
	Repetitions,
}

impl Info {
	pub const ALL: [Self; 16] = [
		Self::Clock,
		Self::Duration,
		Self::Distance,
		Self::Speed,
		Self::MeanSpeed,
		Self::MeanSpeedTotal,
		Self::Pace,
		Self::MeanPace,
		Self::Energy,
		Self::Pause,
		Self::Ascent,
		Self::Elevation,
		Self::Heart,
		Self::Cadence,
		Self::MeanCadence,
		Self::Repetitions,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Clock => "Time of day",
			Self::Duration => "Duration",
			Self::Distance => "Distance",
			Self::Speed => "Current speed",
			Self::MeanSpeed => "Average speed",
			Self::MeanSpeedTotal => "Average speed with pauses",
			Self::Pace => "Current pace",
			Self::MeanPace => "Average pace",
			Self::Energy => "Energy burned",
			Self::Pause => "Pause time",
			Self::Ascent => "Ascent",
			Self::Elevation => "Elevation",
			Self::Heart => "Heart rate",
			Self::Cadence => "Current cadence",
			Self::MeanCadence => "Average cadence",
			Self::Repetitions => "Steps",
		}
	}

	pub fn shown(self, now: &Numbers, units: Units, clock: DateTime<Local>) -> String {
		let per_minute = |value: f64| format!("{value:.0} /min");
		match self {
			Self::Clock => format!("{:02}:{:02}", clock.hour(), clock.minute()),
			Self::Duration => units::clock(now.active_ms),
			Self::Distance => units.distance(now.distance_m),
			Self::Speed => units.speed(now.speed),
			Self::MeanSpeed => units.speed(now.mean_speed()),
			Self::MeanSpeedTotal => units.speed(now.mean_speed_total()),
			Self::Pace => units.pace(now.speed),
			Self::MeanPace => units.pace(now.mean_speed()),
			Self::Energy => units.energy(now.energy_kcal),
			Self::Pause => units::clock(now.pause_ms()),
			Self::Ascent => units.elevation(now.ascent_m),
			Self::Elevation => now
				.elevation_m
				.map_or_else(|| "–".into(), |meters| units.elevation(meters)),
			Self::Heart => now.heart.map_or("–".into(), |bpm| format!("{bpm} bpm")),
			Self::Cadence => per_minute(now.cadence),
			Self::MeanCadence => per_minute(over(now.repetitions as f64, now.active_ms) * 60.0),
			Self::Repetitions => now.repetitions.to_string(),
		}
	}

	/// The same as a sentence to be read out.
	pub fn spoken(
		self,
		now: &Numbers,
		units: Units,
		clock: DateTime<Local>,
		seconds: bool,
	) -> String {
		let value = match self {
			Self::Clock => format!("{} {:02}", clock.hour(), clock.minute()),
			Self::Duration => units::spoken_time(now.active_ms, seconds),
			Self::Distance => units.distance_spoken(now.distance_m),
			Self::Speed => units.speed_spoken(now.speed),
			Self::MeanSpeed => units.speed_spoken(now.mean_speed()),
			Self::MeanSpeedTotal => units.speed_spoken(now.mean_speed_total()),
			Self::Pace => units.pace_spoken(now.speed),
			Self::MeanPace => units.pace_spoken(now.mean_speed()),
			Self::Energy => format!(
				"{} {}",
				units.energy_value(now.energy_kcal),
				match units.energy {
					EnergyUnit::Kilocalories => "calories",
					EnergyUnit::Kilojoules => "kilojoules",
				}
			),
			Self::Pause => units::spoken_time(now.pause_ms(), seconds),
			Self::Ascent => units.elevation_spoken(now.ascent_m),
			Self::Elevation => match now.elevation_m {
				Some(meters) => units.elevation_spoken(meters),
				None => return "Elevation not available.".into(),
			},
			Self::Heart => match now.heart {
				Some(bpm) => format!("{bpm} beats per minute"),
				None => return "Heart rate not available.".into(),
			},
			Self::Cadence => format!("{:.0} a minute", now.cadence),
			Self::MeanCadence => {
				format!(
					"{:.0} a minute",
					over(now.repetitions as f64, now.active_ms) * 60.0
				)
			}
			Self::Repetitions => now.repetitions.to_string(),
		};
		format!("{}: {value}.", self.label())
	}
}

/// A number a finished workout is shared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
	Nothing,
	Distance,
	Duration,
	TotalTime,
	Pause,
	Pace,
	Speed,
	SpeedTotal,
	TopSpeed,
	Energy,
	Ascent,
	Descent,
	HeartMean,
	HeartMax,
	Cadence,
	Repetitions,
}

impl Fact {
	pub const ALL: [Self; 16] = [
		Self::Nothing,
		Self::Distance,
		Self::Duration,
		Self::TotalTime,
		Self::Pause,
		Self::Pace,
		Self::Speed,
		Self::SpeedTotal,
		Self::TopSpeed,
		Self::Energy,
		Self::Ascent,
		Self::Descent,
		Self::HeartMean,
		Self::HeartMax,
		Self::Cadence,
		Self::Repetitions,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Nothing => "Nothing",
			Self::Distance => "Distance",
			Self::Duration => "Duration",
			Self::TotalTime => "Total time",
			Self::Pause => "Pauses",
			Self::Pace => "Average pace",
			Self::Speed => "Average speed",
			Self::SpeedTotal => "Average speed with pauses",
			Self::TopSpeed => "Top speed",
			Self::Energy => "Energy burned",
			Self::Ascent => "Ascent",
			Self::Descent => "Descent",
			Self::HeartMean => "Average heart rate",
			Self::HeartMax => "Highest heart rate",
			Self::Cadence => "Average cadence",
			Self::Repetitions => "Steps",
		}
	}

	/// Its value, or `None` when the workout does not have one.
	pub fn of(self, workout: &Workout, units: Units) -> Option<String> {
		let some = |known: bool, text: String| known.then_some(text);
		match self {
			Self::Nothing => None,
			Self::Distance => some(workout.distance_m > 0.0, units.distance(workout.distance_m)),
			Self::Duration => Some(units::clock(workout.active_ms)),
			Self::TotalTime => Some(units::clock(workout.total_ms())),
			Self::Pause => Some(units::clock(workout.pause_ms())),
			Self::Pace => some(workout.distance_m > 0.0, units.pace(workout.speed())),
			Self::Speed => some(workout.distance_m > 0.0, units.speed(workout.speed())),
			Self::SpeedTotal => some(workout.distance_m > 0.0, units.speed(workout.speed_total())),
			Self::TopSpeed => some(workout.top_speed > 0.0, units.speed(workout.top_speed)),
			Self::Energy => some(workout.energy_kcal > 0.0, units.energy(workout.energy_kcal)),
			Self::Ascent => some(workout.ascent_m > 0.0, units.elevation(workout.ascent_m)),
			Self::Descent => some(workout.descent_m > 0.0, units.elevation(workout.descent_m)),
			Self::HeartMean => some(
				workout.heart_mean > 0.0,
				format!("{:.0} bpm", workout.heart_mean),
			),
			Self::HeartMax => some(
				workout.heart_max > 0.0,
				format!("{:.0} bpm", workout.heart_max),
			),
			Self::Cadence => some(
				workout.repetitions > 0,
				format!("{:.0} /min", workout.cadence()),
			),
			Self::Repetitions => some(workout.repetitions > 0, workout.repetitions.to_string()),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::workout::tests::run;

	#[test]
	fn every_number_can_be_shown_and_spoken() {
		let now = Numbers {
			active_ms: 600_000,
			total_ms: 660_000,
			distance_m: 1800.0,
			speed: 3.0,
			heart: Some(140),
			repetitions: 1500,
			..Numbers::default()
		};
		let units = Units::default();
		let clock = Local::now();
		for info in Info::ALL {
			assert!(!info.shown(&now, units, clock).is_empty());
			assert!(info.spoken(&now, units, clock, false).ends_with('.'));
			// Nothing has been measured at the very start.
			let empty = Numbers::default();
			assert!(!info.shown(&empty, units, clock).contains("NaN"));
			assert!(!info.spoken(&empty, units, clock, true).contains("NaN"));
		}
		assert_eq!(Info::MeanCadence.shown(&now, units, clock), "150 /min");
		assert_eq!(
			Info::Distance.spoken(&now, units, clock, false),
			"Distance: 1.8 kilometers."
		);
		assert_eq!(Info::Pause.shown(&now, units, clock), "01:00");
	}

	#[test]
	fn a_workout_only_has_the_facts_it_measured() {
		let (workout, _) = run(600, 3.0);
		let units = Units::default();
		assert_eq!(Fact::Distance.of(&workout, units).unwrap(), "1.80 km");
		assert_eq!(Fact::Duration.of(&workout, units).unwrap(), "10:00");
		assert_eq!(Fact::HeartMean.of(&workout, units), None);
		assert_eq!(Fact::Nothing.of(&workout, units), None);
	}
}

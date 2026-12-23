// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `intake_type_entity.dart`,
// `meal_pattern_entity.dart` and `meal_type_suggester.dart`.

//! The four meals of a day, and how the day's energy is shared between them.

use chrono::{NaiveTime, Timelike};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Meal {
	Breakfast,
	Lunch,
	Dinner,
	#[default]
	Snack,
}

impl Meal {
	pub const ALL: [Self; 4] = [Self::Breakfast, Self::Lunch, Self::Dinner, Self::Snack];

	pub fn label(self) -> &'static str {
		match self {
			Self::Breakfast => "Breakfast",
			Self::Lunch => "Lunch",
			Self::Dinner => "Dinner",
			Self::Snack => "Snack",
		}
	}

	pub fn slug(self) -> &'static str {
		match self {
			Self::Breakfast => "breakfast",
			Self::Lunch => "lunch",
			Self::Dinner => "dinner",
			Self::Snack => "snack",
		}
	}

	fn at_hour(hour: u32) -> Self {
		match hour {
			4..11 => Self::Breakfast,
			11..15 => Self::Lunch,
			17..22 => Self::Dinner,
			_ => Self::Snack,
		}
	}

	/// The meal someone adding food at `time` most likely means: the one at
	/// that hour, or the nearest one their day has.
	pub fn suggested(time: NaiveTime, shares: &Shares) -> Self {
		const DAY: i64 = 24 * 60;
		let now = i64::from(time.hour() * 60 + time.minute());
		let by_time = Self::at_hour(time.hour());
		(0..=DAY / 2)
			.flat_map(|offset| [now + offset, now - offset])
			.map(|minute| Self::at_hour((minute.rem_euclid(DAY) / 60) as u32))
			.find(|meal| shares.of(*meal) > 0)
			.unwrap_or(by_time)
	}
}

/// Percent of the day's energy for each meal. A meal at zero is not part of
/// the day, and is only shown once something is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shares {
	pub breakfast: u8,
	pub lunch: u8,
	pub dinner: u8,
	pub snack: u8,
}

impl Default for Shares {
	fn default() -> Self {
		Self::PATTERNS[0].1
	}
}

impl Shares {
	const fn new(breakfast: u8, lunch: u8, dinner: u8, snack: u8) -> Self {
		Self {
			breakfast,
			lunch,
			dinner,
			snack,
		}
	}

	pub const PATTERNS: [(&'static str, Self); 5] = [
		("Standard", Self::new(30, 40, 20, 10)),
		("Mediterranean", Self::new(25, 45, 20, 10)),
		("Two meals", Self::new(40, 0, 50, 10)),
		("One meal a day", Self::new(0, 0, 100, 0)),
		("Five small meals", Self::new(20, 25, 25, 30)),
	];

	pub fn of(&self, meal: Meal) -> u8 {
		match meal {
			Meal::Breakfast => self.breakfast,
			Meal::Lunch => self.lunch,
			Meal::Dinner => self.dinner,
			Meal::Snack => self.snack,
		}
	}

	pub fn set(&mut self, meal: Meal, percent: u8) {
		match meal {
			Meal::Breakfast => self.breakfast = percent,
			Meal::Lunch => self.lunch = percent,
			Meal::Dinner => self.dinner = percent,
			Meal::Snack => self.snack = percent,
		}
	}

	pub fn sum(&self) -> u32 {
		Meal::ALL.iter().map(|meal| u32::from(self.of(*meal))).sum()
	}

	/// The part of `kcal` that belongs to `meal`.
	pub fn target(&self, meal: Meal, kcal: f64) -> f64 {
		kcal * f64::from(self.of(meal)) / 100.0
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn at(hour: u32, minute: u32) -> NaiveTime {
		NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
	}

	#[test]
	fn every_pattern_shares_out_the_whole_day() {
		for (name, shares) in Shares::PATTERNS {
			assert_eq!(shares.sum(), 100, "{name}");
		}
	}

	#[test]
	fn the_hour_suggests_the_meal() {
		let shares = Shares::default();
		for (hour, meal) in [
			(4, Meal::Breakfast),
			(10, Meal::Breakfast),
			(11, Meal::Lunch),
			(15, Meal::Snack),
			(17, Meal::Dinner),
			(22, Meal::Snack),
			(3, Meal::Snack),
		] {
			assert_eq!(Meal::suggested(at(hour, 59), &shares), meal, "{hour}");
		}
	}

	#[test]
	fn a_meal_the_day_lacks_gives_way_to_the_nearest() {
		let two_meals = Shares::PATTERNS[2].1;
		assert_eq!(Meal::suggested(at(11, 5), &two_meals), Meal::Breakfast);
		assert_eq!(Meal::suggested(at(14, 50), &two_meals), Meal::Snack);
		let one_meal = Shares::PATTERNS[3].1;
		assert_eq!(Meal::suggested(at(9, 0), &one_meal), Meal::Dinner);
		let none = Shares::new(0, 0, 0, 0);
		assert_eq!(Meal::suggested(at(9, 0), &none), Meal::Breakfast);
	}
}

// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `intake_type_entity.dart`
// and `meal_type_suggester.dart`.

//! The part of the day something was eaten in. Nobody is asked for it and no
//! screen shows it: it follows from the time, and is kept with each entry for
//! devices with an earlier version, which sort the day by it.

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
	pub fn at(time: NaiveTime) -> Self {
		match time.hour() {
			4..11 => Self::Breakfast,
			11..15 => Self::Lunch,
			17..22 => Self::Dinner,
			_ => Self::Snack,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_hour_says_which_meal_it_is() {
		for (hour, meal) in [
			(4, Meal::Breakfast),
			(10, Meal::Breakfast),
			(11, Meal::Lunch),
			(15, Meal::Snack),
			(17, Meal::Dinner),
			(22, Meal::Snack),
			(3, Meal::Snack),
		] {
			let time = NaiveTime::from_hms_opt(hour, 59, 0).unwrap();
			assert_eq!(Meal::at(time), meal, "{hour}");
		}
	}
}

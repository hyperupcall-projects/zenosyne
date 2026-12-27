// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `intake_type_entity.dart`
// and `meal_type_suggester.dart`.

//! The part of the day something was eaten in. Nobody is asked for it: it
//! follows from the time, and is kept with each entry for devices with an
//! earlier version, which sort the day by it. It also says what was eaten
//! together, so that a whole meal can be had again ([`PastMeal`]).

use chrono::{Duration, NaiveDate, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};

use super::diary::Entry;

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

	pub fn label(self) -> &'static str {
		match self {
			Self::Breakfast => "Breakfast",
			Self::Lunch => "Lunch",
			Self::Dinner => "Dinner",
			Self::Snack => "Snack",
		}
	}
}

/// How long after the food before it something still belongs to the same meal.
const TOGETHER: Duration = Duration::minutes(90);

/// What was eaten together once. It has at least one entry.
#[derive(Debug, Clone, PartialEq)]
pub struct PastMeal {
	pub entries: Vec<Entry>,
}

impl PastMeal {
	pub fn date(&self) -> NaiveDate {
		self.entries[0].date
	}

	pub fn meal(&self) -> Meal {
		self.entries[0].meal
	}

	/// Its foods, in the order they were eaten.
	pub fn name(&self) -> String {
		let names: Vec<&str> = self
			.entries
			.iter()
			.map(|entry| entry.food.name.as_str())
			.collect();
		names.join(", ")
	}

	/// Its energy, or `None` when no food in it states any.
	pub fn kcal(&self) -> Option<f64> {
		self.entries
			.iter()
			.filter_map(|entry| entry.nutrients().kcal)
			.reduce(|sum, kcal| sum + kcal)
	}

	/// What tells it from another meal: its foods, however much of each.
	fn contents(&self) -> Vec<String> {
		let mut contents: Vec<_> = self
			.entries
			.iter()
			.map(|entry| entry.food.name.to_lowercase())
			.collect();
		contents.sort();
		contents
	}
}

/// The meals that `entries` were, the latest first. The same foods had several
/// times are there once, with the amounts of the last time.
pub fn past(mut entries: Vec<Entry>) -> Vec<PastMeal> {
	entries.sort_by(|a, b| (a.date, a.time, &a.id).cmp(&(b.date, b.time, &b.id)));
	let mut meals: Vec<PastMeal> = Vec::new();
	for entry in entries {
		let belongs = meals
			.last()
			.and_then(|meal| meal.entries.last())
			.is_some_and(|last| {
				(last.date, last.meal) == (entry.date, entry.meal)
					&& entry.time - last.time <= TOGETHER
			});
		match meals.last_mut() {
			Some(meal) if belongs => meal.entries.push(entry),
			_ => meals.push(PastMeal {
				entries: vec![entry],
			}),
		}
	}
	let mut known = std::collections::HashSet::new();
	meals.reverse();
	meals.retain(|meal| known.insert(meal.contents()));
	meals
}

#[cfg(test)]
mod tests {
	use super::*;

	fn eaten(day: u32, hour: u32, minute: u32, name: &str, grams: f64) -> Entry {
		let at = (
			NaiveDate::from_ymd_opt(2026, 3, day).unwrap(),
			NaiveTime::from_hms_opt(hour, minute, 0).unwrap(),
		);
		let food = super::super::Food {
			name: name.into(),
			per_100: super::super::Nutrients {
				kcal: (name != "Tea").then_some(100.0),
				..Default::default()
			},
			..Default::default()
		};
		Entry::new(at, food, grams, super::super::Unit::Gram)
	}

	#[test]
	fn what_was_eaten_together_is_a_meal() {
		let meals = past(vec![
			eaten(2, 8, 20, "Toast", 50.0),
			eaten(2, 8, 5, "Egg", 60.0),
			eaten(2, 12, 30, "Soup", 300.0),
			// Both are snacks, hours apart.
			eaten(2, 15, 10, "Tea", 200.0),
			eaten(2, 22, 40, "Apple", 100.0),
		]);
		let names: Vec<_> = meals.iter().map(PastMeal::name).collect();
		assert_eq!(names, ["Apple", "Tea", "Soup", "Egg, Toast"]);
		assert_eq!(meals[3].meal(), Meal::Breakfast);
		assert_eq!(meals[3].kcal(), Some(110.0));
		assert_eq!(meals[1].kcal(), None);
	}

	#[test]
	fn a_meal_had_again_is_listed_once_where_it_was_last_had() {
		let meals = past(vec![
			eaten(1, 8, 0, "Egg", 60.0),
			eaten(1, 8, 1, "Toast", 50.0),
			eaten(2, 8, 0, "Egg", 120.0),
			// The same two, the other way round and more of one.
			eaten(3, 9, 0, "toast", 80.0),
			eaten(3, 9, 1, "Egg", 60.0),
		]);
		let days: Vec<_> = meals.iter().map(|meal| meal.date().to_string()).collect();
		assert_eq!(days, ["2026-03-03", "2026-03-02"]);
		assert_eq!(meals[0].entries[0].amount, 80.0);
	}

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

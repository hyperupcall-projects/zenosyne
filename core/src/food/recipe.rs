// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `recipe_entity.dart`,
// `recipe_ingredient_entity.dart` and `compute_recipe_nutrition_usecase.dart`.

//! A meal made of several foods, eaten like any other food.

use serde::{Deserialize, Serialize};

use super::item::{Food, Source, Unit};
use super::nutrients::{Nutrient, Nutrients, total};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ingredient {
	/// The food as it was when it was added.
	pub food: Food,
	pub amount: f64,
	/// See [`Unit::key`].
	pub unit: String,
}

impl Ingredient {
	pub fn new(food: Food, amount: f64, unit: Unit) -> Self {
		Self {
			food,
			amount,
			unit: unit.key(),
		}
	}

	pub fn unit(&self) -> Unit {
		Unit::from_key(&self.unit).unwrap_or_default()
	}

	/// Its weight. Liquids are taken as 1 g per ml.
	pub fn grams(&self) -> f64 {
		self.amount * self.food.base_per(self.unit()).unwrap_or(0.0)
	}

	pub fn nutrients(&self) -> Nutrients {
		self.food.nutrients(self.amount, self.unit())
	}
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
	pub id: String,
	pub name: String,
	#[serde(skip_serializing_if = "String::is_empty")]
	pub description: String,
	pub ingredients: Vec<Ingredient>,
	/// The finished weight, when it differs from the ingredients' (water
	/// boils off). `None` uses their sum.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub weight_g: Option<f64>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub servings: Option<f64>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub tags: Vec<String>,
}

impl Recipe {
	pub fn ingredient_weight(&self) -> f64 {
		self.ingredients.iter().map(Ingredient::grams).sum()
	}

	pub fn weight(&self) -> f64 {
		self.weight_g
			.filter(|grams| *grams > 0.0)
			.unwrap_or_else(|| self.ingredient_weight())
	}

	/// Everything in it. A nutrient no ingredient states stays unknown.
	pub fn nutrients(&self) -> Nutrients {
		let parts: Vec<Nutrients> = self.ingredients.iter().map(Ingredient::nutrients).collect();
		let mut result = Nutrients::default();
		for nutrient in Nutrient::ALL {
			result.set(*nutrient, total(&parts, *nutrient).value);
		}
		result
	}

	/// Why it cannot be saved yet.
	pub fn problem(&self) -> Option<&'static str> {
		if !super::parser::is_food_name(&self.name) {
			Some("The recipe needs a name")
		} else if self.ingredients.is_empty() {
			Some("Add at least one ingredient")
		} else if self.weight() <= 0.0 {
			Some("The total weight must be greater than zero")
		} else {
			None
		}
	}

	/// The recipe as a food to log.
	pub fn food(&self) -> Food {
		let weight = self.weight();
		let servings = self.servings.filter(|servings| *servings > 0.0);
		Food {
			code: self.id.clone(),
			name: self.name.clone(),
			source: Source::Recipe,
			serving: servings.map(|servings| weight / servings),
			per_100: if weight > 0.0 {
				self.nutrients().scaled(100.0 / weight)
			} else {
				Nutrients::default()
			},
			..Default::default()
		}
	}
}

/// Tags typed as "breakfast, vegan".
pub fn tags(text: &str) -> Vec<String> {
	let mut tags: Vec<String> = Vec::new();
	for tag in text.split(',').map(str::trim).filter(|tag| !tag.is_empty()) {
		if !tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
			tags.push(tag.to_owned());
		}
	}
	tags
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ingredient(kcal: f64, iron: Option<f64>, grams: f64) -> Ingredient {
		let food = Food {
			name: "Part".into(),
			per_100: Nutrients {
				kcal: Some(kcal),
				iron,
				..Default::default()
			},
			..Default::default()
		};
		Ingredient::new(food, grams, Unit::Gram)
	}

	fn stew() -> Recipe {
		Recipe {
			id: "stew".into(),
			name: "Stew".into(),
			ingredients: vec![
				ingredient(100.0, Some(2.0), 300.0),
				ingredient(400.0, None, 100.0),
			],
			..Default::default()
		}
	}

	#[test]
	fn a_recipe_adds_up_its_ingredients() {
		let recipe = stew();
		assert_eq!(recipe.weight(), 400.0);
		assert_eq!(recipe.nutrients().kcal, Some(700.0));
		assert_eq!(recipe.nutrients().iron, Some(6.0));
		assert_eq!(recipe.nutrients().zinc, None, "no ingredient states it");
		let food = recipe.food();
		assert_eq!((food.per_100.kcal, food.serving), (Some(175.0), None));
	}

	#[test]
	fn a_cooked_weight_and_servings_change_the_portions_not_the_total() {
		let recipe = Recipe {
			weight_g: Some(350.0),
			servings: Some(2.0),
			..stew()
		};
		let food = recipe.food();
		assert_eq!(food.per_100.kcal, Some(200.0));
		assert_eq!(food.serving, Some(175.0));
		assert_eq!(food.nutrients(2.0, Unit::Serving).kcal, Some(700.0));
	}

	#[test]
	fn an_unfinished_recipe_says_what_is_missing() {
		assert_eq!(stew().problem(), None);
		assert!(Recipe::default().problem().unwrap().contains("name"));
		let empty = Recipe {
			name: "Air".into(),
			..Default::default()
		};
		assert!(empty.problem().unwrap().contains("ingredient"));
	}

	#[test]
	fn tags_are_trimmed_and_kept_once() {
		assert_eq!(tags("breakfast, Vegan,, vegan "), ["breakfast", "Vegan"]);
	}
}

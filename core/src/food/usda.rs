// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `fdc_data_source.dart`,
// `fdc_food_dto.dart` and `fdc_const.dart`.

//! Generic foods, from USDA FoodData Central (<https://fdc.nal.usda.gov>).
//!
//! The data is in the public domain. Asking needs a key. Without one of the
//! person's own, the shared `DEMO_KEY` is used, which allows only a few
//! requests an hour. Branded products are left to Open Food Facts.

use serde_json::Value;

use super::http::{Failure, get};
use super::item::{Food, Portion, Source};
use super::nutrients::{Nutrients, number};
use crate::secrets::{self, keys::USDA_KEY};

pub const NAME: &str = "USDA FoodData Central";
/// Where to get a key.
pub const SIGN_UP_URL: &str = "https://fdc.nal.usda.gov/api-key-signup";
pub const ATTRIBUTION: &str =
	"U.S. Department of Agriculture, Agricultural Research Service. FoodData Central.";
/// Published for trying the service out.
const DEMO_KEY: &str = "DEMO_KEY";
/// The collections of foods rather than products.
const TYPES: &str = "Foundation,SR%20Legacy,Survey%20%28FNDDS%29";
const ASKED: usize = 25;

#[derive(Clone)]
pub struct Server {
	pub url: String,
	pub key: String,
}

impl Server {
	/// The real one, with this device's key.
	pub fn new() -> Self {
		let key = key();
		Self {
			url: "https://api.nal.usda.gov/fdc/v1".into(),
			key: if key.is_empty() { DEMO_KEY.into() } else { key },
		}
	}

	fn get(&self, path: &str) -> Result<Value, Failure> {
		get(
			&format!("{}/{path}", self.url),
			&[("X-Api-Key", self.key.as_str())],
		)
	}
}

impl Default for Server {
	fn default() -> Self {
		Self::new()
	}
}

/// This device's key, or empty.
pub fn key() -> String {
	secrets::path()
		.and_then(|path| {
			secrets::read(&path, USDA_KEY)
				.inspect_err(|error| log::warn!("could not read the USDA key: {error}"))
				.ok()
				.flatten()
		})
		.unwrap_or_default()
}

/// Saves the key on this device, or removes it when blank.
pub fn save_key(key: &str) -> std::io::Result<()> {
	let path = secrets::path().ok_or_else(|| std::io::Error::other("no directory for secrets"))?;
	match key.trim() {
		"" => secrets::remove(&path, USDA_KEY),
		key => secrets::write(&path, USDA_KEY, key),
	}
}

fn text(value: &Value) -> String {
	value.as_str().unwrap_or_default().trim().to_owned()
}

/// A portion's name from whichever of its fields say something.
fn portion_label(portion: &Value) -> String {
	let description = text(&portion["portionDescription"]);
	if !description.is_empty() && description != "Quantity not specified" {
		return description;
	}
	let unit = [
		text(&portion["measureUnit"]["name"]),
		text(&portion["measureUnit"]["abbreviation"]),
	]
	.into_iter()
	.find(|unit| !unit.is_empty() && unit != "undetermined")
	.unwrap_or_default();
	let words = [unit, text(&portion["modifier"])]
		.into_iter()
		.filter(|word| !word.is_empty())
		.collect::<Vec<_>>()
		.join(", ");
	match number(&portion["amount"]).filter(|amount| *amount > 0.0) {
		Some(amount) if !words.is_empty() => {
			format!("{} {words}", super::nutrients::trimmed(amount, 2))
		}
		_ => words,
	}
}

fn portions(food: &Value) -> Vec<Portion> {
	let mut result: Vec<Portion> = Vec::new();
	let mut add = |label: String, grams: Option<f64>| {
		if let Some(grams) = grams.filter(|grams| *grams > 0.0)
			&& !label.is_empty()
			&& !result.iter().any(|known| known.label == label)
		{
			result.push(Portion { label, grams });
		}
	};
	for portion in food["foodPortions"].as_array().into_iter().flatten() {
		add(portion_label(portion), number(&portion["gramWeight"]));
	}
	for measure in food["foodMeasures"].as_array().into_iter().flatten() {
		let label = text(&measure["disseminationText"]);
		if label != "Quantity not specified" {
			add(label, number(&measure["gramWeight"]));
		}
	}
	result
}

fn food(value: &Value, partial: bool) -> Option<Food> {
	let code = value["fdcId"].as_i64()?.to_string();
	let name = text(&value["description"]);
	if name.is_empty() {
		return None;
	}
	Some(Food {
		url: format!("https://fdc.nal.usda.gov/fdc-app.html#/food-details/{code}/nutrients"),
		code,
		name,
		source: Source::Usda,
		portions: portions(value),
		partial,
		per_100: Nutrients::from_usda(&value["foodNutrients"]),
		..Default::default()
	})
}

/// Foods matching `query`, in the order the database gives them.
pub fn search(server: &Server, query: &str) -> Result<Vec<Food>, Failure> {
	let answer = server.get(&format!(
		"foods/search?query={}&dataType={TYPES}&pageSize={ASKED}",
		urlencoding::encode(query.trim())
	))?;
	Ok(answer["foods"]
		.as_array()
		.into_iter()
		.flatten()
		.filter_map(|value| food(value, true))
		.filter(|food| food.per_100.is_consistent())
		.collect())
}

/// The full record of a food, with its portions.
pub fn food_details(server: &Server, code: &str) -> Result<Option<Food>, Failure> {
	match server.get(&format!("food/{}", urlencoding::encode(code))) {
		Ok(answer) => Ok(food(&answer, false)),
		Err(Failure::Status(404)) => Ok(None),
		Err(failure) => Err(failure),
	}
}

#[cfg(test)]
mod tests {
	use super::super::http::serve;
	use super::*;
	use serde_json::json;

	#[test]
	fn foods_and_their_portions_are_read() {
		let (url, server) = serve(vec![
			(
				200,
				json!({"foods": [
					{"fdcId": 171287, "description": "Egg, whole, raw, fresh", "foodNutrients": [{"nutrientId": 1008, "value": 143}],
					 "foodMeasures": [{"disseminationText": "1 large", "gramWeight": 50}, {"disseminationText": "Quantity not specified", "gramWeight": 50}]},
					{"fdcId": 1, "description": ""},
					{"fdcId": 2, "description": "Impossible", "foodNutrients": [{"nutrientId": 1004, "value": 120}]},
				]}),
			),
			(
				200,
				json!({"fdcId": 171287, "description": "Egg, whole, raw, fresh",
				"foodNutrients": [{"nutrient": {"id": 1008}, "amount": 143}],
				"foodPortions": [
					{"amount": 1, "modifier": "large", "gramWeight": 50, "measureUnit": {"name": "undetermined"}},
					{"amount": 1, "gramWeight": 243, "measureUnit": {"name": "cup"}, "modifier": "(4.86 large eggs)"},
					{"portionDescription": "1 egg", "gramWeight": 50},
					{"portionDescription": "Quantity not specified", "gramWeight": 50},
				]}),
			),
			(404, json!({})),
		]);
		let usda = Server {
			url,
			key: "secret".into(),
		};
		let found = search(&usda, "egg").unwrap();
		assert_eq!(found.len(), 1);
		assert_eq!(
			(found[0].code.as_str(), found[0].per_100.kcal),
			("171287", Some(143.0))
		);
		assert!(found[0].partial);
		assert_eq!(found[0].portions.len(), 1);
		let full = food_details(&usda, "171287").unwrap().unwrap();
		let labels: Vec<&str> = full.portions.iter().map(|p| p.label.as_str()).collect();
		assert_eq!(labels, ["1 large", "1 cup, (4.86 large eggs)", "1 egg"]);
		assert_eq!(food_details(&usda, "9").unwrap(), None);
		let requests = server.join().unwrap();
		assert!(!requests[0].lines().next().unwrap().contains("secret"));
		assert!(requests[0].to_lowercase().contains("x-api-key: secret"));
	}
}

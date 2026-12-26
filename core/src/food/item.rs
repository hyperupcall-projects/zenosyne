// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `meal_entity.dart`,
// `meal_portion_entity.dart`, `portion_unit.dart`, `portion_match.dart`,
// `quick_serving_option.dart` and `unit_calc.dart`.

//! A food as it is searched for, looked at and eaten, and the units an amount
//! of it can be given in.

use serde::{Deserialize, Serialize};

use crate::units::Units;

use super::nutrients::{Nutrients, trimmed};

pub const GRAMS_PER_OUNCE: f64 = 28.3495;
pub const ML_PER_FLUID_OUNCE: f64 = 29.5735;

/// Where a food's values come from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
	/// Typed in on this or another device.
	#[default]
	Custom,
	OpenFoodFacts,
	Usda,
	/// Added up from a recipe's ingredients.
	Recipe,
}

impl Source {
	pub fn label(self) -> &'static str {
		match self {
			Self::Custom => "My food",
			Self::OpenFoodFacts => "Open Food Facts",
			Self::Usda => "USDA FoodData Central",
			Self::Recipe => "Recipe",
		}
	}

	/// The person's own, which come before a database's in search results.
	pub fn is_own(self) -> bool {
		matches!(self, Self::Custom | Self::Recipe)
	}
}

/// A named amount of a food, such as "1 cup, sliced", and its weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Portion {
	pub label: String,
	pub grams: f64,
}

/// A food, with its values. A diary entry keeps its own copy, so a later
/// change to a product or recipe leaves what was eaten as it was.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Food {
	/// The barcode, the USDA number, or an ID of the person's own food.
	pub code: String,
	pub name: String,
	#[serde(skip_serializing_if = "String::is_empty")]
	pub brand: String,
	#[serde(skip_serializing_if = "String::is_empty")]
	pub image: String,
	/// The web page the values come from.
	#[serde(skip_serializing_if = "String::is_empty")]
	pub url: String,
	pub source: Source,
	/// Its values are per 100 ml rather than per 100 g.
	#[serde(skip_serializing_if = "std::ops::Not::not")]
	pub liquid: bool,
	/// One serving, in grams or millilitres.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub serving: Option<f64>,
	/// How the label words a serving, such as "2 biscuits (25 g)".
	#[serde(skip_serializing_if = "String::is_empty")]
	pub serving_label: String,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub portions: Vec<Portion>,
	/// A search result, which leaves out servings and portions. The full
	/// record is fetched when it is opened.
	#[serde(skip_serializing_if = "std::ops::Not::not")]
	pub partial: bool,
	pub per_100: Nutrients,
}

/// What an amount counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Unit {
	#[default]
	Gram,
	Milliliter,
	Ounce,
	FluidOunce,
	Serving,
	/// One of [`Food::portions`].
	Portion(usize),
}

impl Unit {
	/// How it is stored: "g", "serving", "portion#2".
	pub fn key(self) -> String {
		match self {
			Self::Gram => "g".into(),
			Self::Milliliter => "ml".into(),
			Self::Ounce => "oz".into(),
			Self::FluidOunce => "fl.oz".into(),
			Self::Serving => "serving".into(),
			Self::Portion(index) => format!("portion#{index}"),
		}
	}

	pub fn from_key(key: &str) -> Option<Self> {
		Some(match key {
			"g" => Self::Gram,
			"ml" => Self::Milliliter,
			"oz" => Self::Ounce,
			"fl.oz" => Self::FluidOunce,
			"serving" => Self::Serving,
			_ => Self::Portion(key.strip_prefix("portion#")?.parse().ok()?),
		})
	}
}

impl Food {
	/// The weight or volume of one serving. A label's "2 biscuits (25 g)"
	/// gives it when the database has no number of its own.
	pub fn serving_amount(&self) -> Option<f64> {
		self.serving
			.or_else(|| metric_amount(&self.serving_label))
			.filter(|amount| amount.is_finite() && *amount > 0.0)
	}

	/// The unit its values are per 100 of.
	pub fn base_unit(&self) -> &'static str {
		if self.liquid { "ml" } else { "g" }
	}

	/// How many grams or millilitres one `unit` of it is.
	pub fn base_per(&self, unit: Unit) -> Option<f64> {
		match unit {
			Unit::Gram | Unit::Milliliter => Some(1.0),
			Unit::Ounce => Some(GRAMS_PER_OUNCE),
			Unit::FluidOunce => Some(ML_PER_FLUID_OUNCE),
			Unit::Serving => self.serving_amount(),
			Unit::Portion(index) => self
				.portions
				.get(index)
				.map(|portion| portion.grams)
				.filter(|grams| *grams > 0.0),
		}
	}

	/// What `amount` of it holds.
	pub fn nutrients(&self, amount: f64, unit: Unit) -> Nutrients {
		self.per_100
			.scaled(amount * self.base_per(unit).unwrap_or(0.0) / 100.0)
	}

	/// The units its amount can be given in.
	pub fn units(&self, shown_in: Units) -> Vec<Unit> {
		let mut units = Vec::new();
		if self.serving_amount().is_some() {
			units.push(Unit::Serving);
		}
		units.extend((0..self.portions.len()).map(Unit::Portion));
		let (metric, ounces) = if self.liquid {
			(Unit::Milliliter, Unit::FluidOunce)
		} else {
			(Unit::Gram, Unit::Ounce)
		};
		units.extend(if shown_in.in_pounds() {
			[ounces, metric]
		} else {
			[metric, ounces]
		});
		units
	}

	/// What a unit of it is called, such as "Slice (28 g)".
	pub fn unit_label(&self, unit: Unit) -> String {
		match unit {
			Unit::Gram => "g".into(),
			Unit::Milliliter => "ml".into(),
			Unit::Ounce => "oz".into(),
			Unit::FluidOunce => "fl oz".into(),
			Unit::Serving => {
				let amount = self.serving_amount().unwrap_or(0.0);
				let own = self.serving_label.trim();
				if own.is_empty() || metric_only(own) {
					format!("Serving ({} {})", trimmed(amount, 1), self.base_unit())
				} else {
					format!("Serving: {own}")
				}
			}
			Unit::Portion(index) => match self.portions.get(index) {
				Some(portion) => format!("{} ({} g)", portion.label, trimmed(portion.grams, 1)),
				None => "Portion".into(),
			},
		}
	}

	/// An amount in words, such as "150 g" or "2 × Slice".
	pub fn amount_label(&self, amount: f64, unit: Unit) -> String {
		let count = trimmed(amount, 2);
		match unit {
			Unit::Serving if amount == 1.0 => "1 serving".into(),
			Unit::Serving => format!("{count} servings"),
			Unit::Portion(index) => match self.portions.get(index) {
				Some(portion) => format!("{count} × {}", portion.label),
				None => format!("{count} portions"),
			},
			unit => format!("{count} {}", self.unit_label(unit)),
		}
	}

	/// What to start from when nothing says how much was eaten: one serving
	/// when it has one, else 100 g.
	pub fn default_amount(&self) -> (f64, Unit) {
		if self.serving_amount().is_some() {
			(1.0, Unit::Serving)
		} else if self.liquid {
			(100.0, Unit::Milliliter)
		} else {
			(100.0, Unit::Gram)
		}
	}

	/// The amounts one tap away on its page.
	pub fn quick_amounts(&self) -> Vec<(String, f64, Unit)> {
		let mut options = Vec::new();
		if self.serving_amount().is_some() {
			options.extend(
				[("½×", 0.5), ("1×", 1.0), ("2×", 2.0)]
					.map(|(label, amount)| (label.to_owned(), amount, Unit::Serving)),
			);
		}
		let unit = if self.liquid {
			Unit::Milliliter
		} else {
			Unit::Gram
		};
		options.extend(
			[50.0, 100.0, 150.0, 200.0, 250.0]
				.map(|amount| (format!("{amount} {}", self.base_unit()), amount, unit)),
		);
		options
	}

	/// The portion that words like "slice" or "medium" mean, if any.
	pub fn portion_named(&self, words: &str) -> Option<usize> {
		let tokens = terms(words);
		let mut best = (0, Vec::new());
		for (index, portion) in self.portions.iter().enumerate() {
			let score = terms(&without_parentheses(&portion.label))
				.iter()
				.filter(|term| tokens.iter().any(|token| same_word(token, term)))
				.map(|term| term.chars().count())
				.sum::<usize>();
			if score == 0 || score < best.0 {
				continue;
			}
			if score > best.0 {
				best = (score, Vec::new());
			}
			best.1.push(index);
		}
		let medium = best.1.iter().find(|index| {
			terms(&self.portions[**index].label)
				.iter()
				.any(|term| ["medium", "regular"].contains(&term.as_str()))
		});
		medium.or(best.1.first()).copied()
	}
}

/// The last "NN g" or "NN ml" in a serving's wording.
pub(super) fn metric_amount(text: &str) -> Option<f64> {
	let lower = text.to_lowercase();
	let mut found = None;
	let mut rest = lower.as_str();
	while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
		let digits = rest[start..]
			.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
			.unwrap_or(rest.len() - start);
		let number = &rest[start..start + digits];
		rest = &rest[start + digits..];
		let after = rest.trim_start();
		let word = after
			.find(|c: char| !c.is_alphabetic())
			.map_or(after, |end| &after[..end]);
		if matches!(word, "g" | "ml") {
			found = number
				.trim_end_matches(['.', ','])
				.replace(',', ".")
				.parse()
				.ok()
				.or(found);
		}
	}
	found
}

/// Whether a serving is only worded as its weight, such as "30 g".
fn metric_only(text: &str) -> bool {
	!text
		.split(|c: char| !c.is_alphabetic())
		.any(|word| !word.is_empty() && !matches!(word.to_lowercase().as_str(), "g" | "ml"))
}

fn without_parentheses(text: &str) -> String {
	let mut depth = 0_u32;
	text.chars()
		.filter(|c| match c {
			'(' => {
				depth += 1;
				false
			}
			')' => {
				depth = depth.saturating_sub(1);
				false
			}
			_ => depth == 0,
		})
		.collect()
}

fn terms(text: &str) -> Vec<String> {
	text.to_lowercase()
		.split(|c: char| !c.is_alphabetic())
		.filter(|word| word.chars().count() >= 3)
		.map(str::to_owned)
		.collect()
}

/// Words that differ by at most an ending: "slice" and "slices".
fn same_word(a: &str, b: &str) -> bool {
	let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
	long.starts_with(short) && long.chars().count() - short.chars().count() <= 2
}

#[cfg(test)]
mod tests {
	use super::*;

	fn bread() -> Food {
		Food {
			name: "Rye bread".into(),
			serving_label: "2 slices (56,5 g)".into(),
			portions: vec![
				Portion {
					label: "small slice".into(),
					grams: 20.0,
				},
				Portion {
					label: "medium slice (4 in)".into(),
					grams: 28.0,
				},
				Portion {
					label: "loaf".into(),
					grams: 500.0,
				},
			],
			per_100: Nutrients {
				kcal: Some(200.0),
				..Default::default()
			},
			..Default::default()
		}
	}

	#[test]
	fn a_servings_weight_is_read_from_its_wording() {
		assert_eq!(bread().serving_amount(), Some(56.5));
		assert_eq!(metric_amount("1 can (330 ml)"), Some(330.0));
		assert_eq!(metric_amount("1 oz (28 g)"), Some(28.0));
		assert_eq!(metric_amount("3 glasses"), None);
		assert_eq!(metric_amount(""), None);
	}

	#[test]
	fn amounts_in_any_unit_reach_the_same_values() {
		let bread = bread();
		let kcal = |amount, unit| bread.nutrients(amount, unit).kcal.unwrap();
		for (amount, unit, expected) in [
			(100.0, Unit::Gram, 200.0),
			(2.0, Unit::Serving, 226.0),
			(3.0, Unit::Portion(1), 168.0),
			(1.0, Unit::Ounce, 56.699),
		] {
			assert!((kcal(amount, unit) - expected).abs() < 1e-6, "{unit:?}");
		}
		assert_eq!(kcal(1.0, Unit::Portion(9)), 0.0, "a portion it lacks");
	}

	#[test]
	fn units_keep_their_stored_names() {
		for unit in [
			Unit::Gram,
			Unit::Milliliter,
			Unit::Ounce,
			Unit::FluidOunce,
			Unit::Serving,
			Unit::Portion(3),
		] {
			assert_eq!(Unit::from_key(&unit.key()), Some(unit));
		}
		assert_eq!(Unit::from_key("cup"), None);
	}

	#[test]
	fn labels_read_naturally() {
		let bread = bread();
		assert_eq!(bread.amount_label(150.0, Unit::Gram), "150 g");
		assert_eq!(bread.amount_label(1.0, Unit::Serving), "1 serving");
		assert_eq!(bread.amount_label(1.5, Unit::Serving), "1.5 servings");
		assert_eq!(bread.amount_label(2.0, Unit::Portion(2)), "2 × loaf");
		assert_eq!(
			bread.unit_label(Unit::Serving),
			"Serving: 2 slices (56,5 g)"
		);
		let plain = Food {
			serving_label: "30 g".into(),
			..Default::default()
		};
		assert_eq!(plain.unit_label(Unit::Serving), "Serving (30 g)");
	}

	#[test]
	fn a_named_portion_prefers_the_medium_one() {
		let bread = bread();
		assert_eq!(bread.portion_named("slices"), Some(1));
		assert_eq!(bread.portion_named("small slice"), Some(0));
		assert_eq!(bread.portion_named("loaf"), Some(2));
		assert_eq!(bread.portion_named("cup"), None);
	}

	#[test]
	fn a_food_without_a_serving_starts_at_100() {
		assert_eq!(Food::default().default_amount(), (100.0, Unit::Gram));
		assert_eq!(bread().default_amount(), (1.0, Unit::Serving));
		let milk = Food {
			liquid: true,
			..Default::default()
		};
		assert_eq!(milk.default_amount(), (100.0, Unit::Milliliter));
		let pounds = Units {
			weight: crate::units::WeightUnit::Pounds,
			..Default::default()
		};
		assert_eq!(milk.units(pounds), [Unit::FluidOunce, Unit::Milliliter]);
	}

	#[test]
	fn an_older_snapshot_still_reads() {
		let food: Food = serde_json::from_str(r#"{"name":"Apple","per_100":{"kcal":52}}"#).unwrap();
		assert_eq!(
			(food.per_100.kcal, food.source),
			(Some(52.0), Source::Custom)
		);
	}
}

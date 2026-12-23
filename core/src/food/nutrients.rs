// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`):
// `meal_nutriments_entity.dart`, `fdc_const.dart` and `off_const.dart`.

//! What is in 100 g (or 100 ml) of a food.
//!
//! Every value is optional. Food databases leave many out, and a missing
//! value is not zero: it is shown as "—", and a total says it is a minimum
//! once anything in it is unknown.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Grams of a total that rounding on a label may be out by.
const TOLERANCE_G: f64 = 1.0;
/// How far the stated energy may be from what the macros add up to.
const ENERGY_TOLERANCE: f64 = 0.25;
pub const KJ_PER_KCAL: f64 = 4.184;

pub const CARBS_KCAL_PER_G: f64 = 4.0;
pub const FAT_KCAL_PER_G: f64 = 9.0;
pub const PROTEIN_KCAL_PER_G: f64 = 4.0;

macro_rules! nutrients {
	($($field:ident $kind:ident $label:literal $unit:literal $off:literal * $scale:literal [$($fdc:literal),+];)+) => {
		/// Amounts per 100 g, in each nutrient's own unit.
		#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
		#[serde(default)]
		pub struct Nutrients {
			$(#[serde(skip_serializing_if = "Option::is_none")] pub $field: Option<f64>,)+
		}

		#[derive(Debug, Clone, Copy, PartialEq, Eq)]
		pub enum Nutrient { $($kind),+ }

		impl Nutrient {
			pub const ALL: &'static [Self] = &[$(Self::$kind),+];

			/// The name it is stored under.
			pub fn key(self) -> &'static str {
				match self { $(Self::$kind => stringify!($field)),+ }
			}
			pub fn label(self) -> &'static str {
				match self { $(Self::$kind => $label),+ }
			}
			pub fn unit(self) -> &'static str {
				match self { $(Self::$kind => $unit),+ }
			}
			/// Its name in Open Food Facts, and what turns that database's
			/// grams into [`Self::unit`].
			fn open_food_facts(self) -> (&'static str, f64) {
				match self { $(Self::$kind => ($off, $scale)),+ }
			}
			/// Its IDs in USDA FoodData Central, the preferred one first.
			fn usda(self) -> &'static [i64] {
				match self { $(Self::$kind => &[$($fdc),+]),+ }
			}
		}

		impl Nutrients {
			pub fn get(&self, nutrient: Nutrient) -> Option<f64> {
				match nutrient { $(Nutrient::$kind => self.$field),+ }
			}
			pub fn set(&mut self, nutrient: Nutrient, value: Option<f64>) {
				let value = value.filter(|value| value.is_finite() && *value >= 0.0);
				match nutrient { $(Nutrient::$kind => self.$field = value),+ }
			}
		}
	};
}

nutrients! {
	kcal Energy "Energy" "kcal" "energy-kcal" * 1.0 [2048, 2047, 1008];
	carbs Carbs "Carbs" "g" "carbohydrates" * 1.0 [1005];
	fat Fat "Fat" "g" "fat" * 1.0 [1004];
	protein Protein "Protein" "g" "proteins" * 1.0 [1003];
	sugars Sugars "Sugar" "g" "sugars" * 1.0 [2000, 1063];
	saturated_fat SaturatedFat "Saturated fat" "g" "saturated-fat" * 1.0 [1258];
	fiber Fiber "Fiber" "g" "fiber" * 1.0 [1079];
	monounsaturated_fat MonounsaturatedFat "Monounsaturated fat" "g" "monounsaturated-fat" * 1.0 [1292];
	polyunsaturated_fat PolyunsaturatedFat "Polyunsaturated fat" "g" "polyunsaturated-fat" * 1.0 [1293];
	trans_fat TransFat "Trans fat" "g" "trans-fat" * 1.0 [1257];
	cholesterol Cholesterol "Cholesterol" "mg" "cholesterol" * 1e3 [1253];
	sodium Sodium "Sodium" "mg" "sodium" * 1e3 [1093];
	potassium Potassium "Potassium" "mg" "potassium" * 1e3 [1092];
	magnesium Magnesium "Magnesium" "mg" "magnesium" * 1e3 [1090];
	calcium Calcium "Calcium" "mg" "calcium" * 1e3 [1087];
	iron Iron "Iron" "mg" "iron" * 1e3 [1089];
	zinc Zinc "Zinc" "mg" "zinc" * 1e3 [1095];
	phosphorus Phosphorus "Phosphorus" "mg" "phosphorus" * 1e3 [1091];
	vitamin_a VitaminA "Vitamin A" "µg" "vitamin-a" * 1e6 [1106];
	vitamin_c VitaminC "Vitamin C" "mg" "vitamin-c" * 1e3 [1162];
	vitamin_d VitaminD "Vitamin D" "µg" "vitamin-d" * 1e6 [1114];
	vitamin_b6 VitaminB6 "Vitamin B6" "mg" "vitamin-b6" * 1e3 [1175];
	vitamin_b12 VitaminB12 "Vitamin B12" "µg" "vitamin-b12" * 1e6 [1178];
	niacin Niacin "Niacin (B3)" "mg" "vitamin-pp" * 1e3 [1167];
}

impl Nutrient {
	/// Those behind Micronutrients on a food's page.
	pub fn micronutrients() -> impl Iterator<Item = Self> {
		Self::ALL.iter().copied().skip(7)
	}

	/// The macros, in the order they are shown.
	pub const MACROS: [Self; 3] = [Self::Carbs, Self::Fat, Self::Protein];

	/// The color a macro is drawn in. OpenNutriTracker's amber, red and teal,
	/// moved apart so that they also differ with a color-vision deficiency.
	pub fn color(self, dark: bool) -> iced_core::Color {
		let (light, night) = match self {
			Self::Carbs => (0xB9_85_00, 0xBD_8D_14),
			Self::Fat => (0xBE_2F_48, 0xD9_4A_66),
			Self::Protein => (0x10_9A_8A, 0x2D_B5_A4),
			_ => (0x4A_55_68, 0xA0_AE_C0),
		};
		let rgb: u32 = if dark { night } else { light };
		iced_core::Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
	}
}

/// A number, or text holding one, as Open Food Facts mixes the two.
pub(super) fn number(value: &Value) -> Option<f64> {
	let number = match value {
		Value::Number(number) => number.as_f64(),
		Value::String(text) => text.trim().replace(',', ".").parse().ok(),
		_ => None,
	}?;
	number.is_finite().then_some(number)
}

impl Nutrients {
	/// From a product's `nutriments`. Energy given only in kilojoules is
	/// converted.
	pub fn from_open_food_facts(nutriments: &Value) -> Self {
		let mut result = Self::default();
		for nutrient in Nutrient::ALL {
			let (name, scale) = nutrient.open_food_facts();
			let value = number(&nutriments[format!("{name}_100g")]).map(|value| value * scale);
			result.set(*nutrient, value);
		}
		if result.kcal.is_none() {
			let kj = number(&nutriments["energy-kj_100g"])
				.or_else(|| number(&nutriments["energy_100g"]));
			result.set(Nutrient::Energy, kj.map(|kj| kj / KJ_PER_KCAL));
		}
		result
	}

	/// From a USDA food's `foodNutrients`, in either of the two forms its
	/// search and its details use.
	pub fn from_usda(nutrients: &Value) -> Self {
		let amount = |id: i64| {
			nutrients.as_array()?.iter().find_map(|entry| {
				let found = entry["nutrientId"]
					.as_i64()
					.or_else(|| entry["nutrient"]["id"].as_i64())?;
				(found == id)
					.then(|| number(&entry["value"]).or_else(|| number(&entry["amount"])))
					.flatten()
			})
		};
		let mut result = Self::default();
		for nutrient in Nutrient::ALL {
			result.set(*nutrient, nutrient.usda().iter().find_map(|id| amount(*id)));
		}
		result
	}

	/// These amounts times `factor`.
	pub fn scaled(&self, factor: f64) -> Self {
		let mut result = Self::default();
		for nutrient in Nutrient::ALL {
			result.set(*nutrient, self.get(*nutrient).map(|value| value * factor));
		}
		result
	}

	pub fn has_micronutrients(&self) -> bool {
		Nutrient::micronutrients().any(|nutrient| self.get(nutrient).is_some())
	}

	/// Whether the values can all be true of 100 g of something. Records that
	/// fail are typing mistakes, and are left out of search results.
	pub fn is_consistent(&self) -> bool {
		let within = |part: Option<f64>, whole: Option<f64>| match (part, whole) {
			(Some(part), Some(whole)) => part <= whole + TOLERANCE_G,
			_ => true,
		};
		let macros = [self.carbs, self.fat, self.protein]
			.into_iter()
			.flatten()
			.sum::<f64>();
		within(self.sugars, self.carbs)
			&& within(self.saturated_fat, self.fat)
			&& macros <= 100.0 + TOLERANCE_G
	}

	/// Whether the energy is about what the macros provide. A record without
	/// either cannot be checked and passes.
	pub fn energy_matches_macros(&self) -> bool {
		let Some(kcal) = self.kcal.filter(|kcal| *kcal > 0.0) else {
			return true;
		};
		if self.carbs.is_none() && self.fat.is_none() && self.protein.is_none() {
			return true;
		}
		let computed = CARBS_KCAL_PER_G * self.carbs.unwrap_or(0.0)
			+ FAT_KCAL_PER_G * self.fat.unwrap_or(0.0)
			+ PROTEIN_KCAL_PER_G * self.protein.unwrap_or(0.0);
		(kcal - computed).abs() / kcal <= ENERGY_TOLERANCE
	}
}

/// A sum of several foods, which remembers what it does not know.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Total {
	/// The sum of the known values. `None` when no food had one.
	pub value: Option<f64>,
	/// Some food did not say, so the real total is at least `value`.
	pub partial: bool,
}

/// The total of `nutrient` over amounts already scaled to what was eaten.
pub fn total<'a>(foods: impl IntoIterator<Item = &'a Nutrients>, nutrient: Nutrient) -> Total {
	let mut total = Total::default();
	for food in foods {
		match food.get(nutrient) {
			Some(value) => total.value = Some(total.value.unwrap_or(0.0) + value),
			None => total.partial = true,
		}
	}
	total
}

/// `value` with at most `decimals` of them, without trailing zeros.
pub fn trimmed(value: f64, decimals: usize) -> String {
	let text = format!("{value:.decimals$}");
	let text = if text.contains('.') {
		text.trim_end_matches('0').trim_end_matches('.')
	} else {
		&text
	};
	if text == "-0" { "0" } else { text }.to_owned()
}

/// What a nutrient's value is shown as: "—" when it is unknown.
pub fn shown(nutrient: Nutrient, value: Option<f64>) -> String {
	match value {
		Some(value) => {
			let decimals = if value < 10.0 { 2 } else { 1 };
			format!("{} {}", trimmed(value, decimals), nutrient.unit())
		}
		None => "—".to_owned(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	#[test]
	fn open_food_facts_grams_become_each_nutrients_own_unit() {
		let nutrients = Nutrients::from_open_food_facts(&json!({
			"energy-kcal_100g": 250, "carbohydrates_100g": "12,5", "sodium_100g": 0.4,
			"vitamin-d_100g": 0.000005, "vitamin-pp_100g": 0.016, "fat_100g": null,
		}));
		assert_eq!(nutrients.kcal, Some(250.0));
		assert_eq!(nutrients.carbs, Some(12.5));
		assert_eq!(nutrients.sodium, Some(400.0));
		assert!((nutrients.vitamin_d.unwrap() - 5.0).abs() < 1e-9);
		assert_eq!(nutrients.niacin, Some(16.0));
		assert_eq!(nutrients.fat, None, "missing is not zero");
		let kilojoules = Nutrients::from_open_food_facts(&json!({"energy_100g": 418.4}));
		assert!((kilojoules.kcal.unwrap() - 100.0).abs() < 1e-9);
	}

	#[test]
	fn usda_energy_prefers_the_specific_atwater_value() {
		let search = json!([
			{"nutrientId": 1008, "value": 52}, {"nutrientId": 2047, "value": 60},
			{"nutrientId": 2048, "value": 58}, {"nutrientId": 1003, "value": 0.3},
		]);
		let nutrients = Nutrients::from_usda(&search);
		assert_eq!((nutrients.kcal, nutrients.protein), (Some(58.0), Some(0.3)));
		let detail = json!([{"nutrient": {"id": 1008}, "amount": 52}]);
		assert_eq!(Nutrients::from_usda(&detail).kcal, Some(52.0));
	}

	#[test]
	fn impossible_records_are_told_apart_from_incomplete_ones() {
		let nutrients = |carbs, sugars, fat, protein| Nutrients {
			carbs,
			sugars,
			fat,
			protein,
			..Default::default()
		};
		assert!(nutrients(Some(10.0), Some(10.8), None, None).is_consistent());
		assert!(!nutrients(Some(10.0), Some(12.0), None, None).is_consistent());
		assert!(!nutrients(Some(60.0), None, Some(30.0), Some(20.0)).is_consistent());
		assert!(nutrients(None, Some(12.0), None, None).is_consistent());

		let energy = |kcal| Nutrients {
			kcal,
			..nutrients(Some(50.0), None, Some(10.0), Some(10.0))
		};
		assert!(energy(Some(330.0)).energy_matches_macros());
		assert!(!energy(Some(33.0)).energy_matches_macros());
		assert!(energy(None).energy_matches_macros());
	}

	#[test]
	fn a_total_says_when_something_in_it_is_unknown() {
		let known = Nutrients {
			iron: Some(2.0),
			..Default::default()
		};
		let unknown = Nutrients::default();
		assert_eq!(
			total([&known, &known], Nutrient::Iron),
			Total {
				value: Some(4.0),
				partial: false
			}
		);
		assert_eq!(
			total([&known, &unknown], Nutrient::Iron),
			Total {
				value: Some(2.0),
				partial: true
			}
		);
		assert_eq!(total([&unknown], Nutrient::Iron).value, None);
		assert_eq!(shown(Nutrient::Iron, None), "—");
		assert_eq!(shown(Nutrient::Iron, Some(2.50)), "2.5 mg");
	}

	#[test]
	fn unknown_and_impossible_values_are_never_stored() {
		let mut nutrients = Nutrients::default();
		nutrients.set(Nutrient::Fat, Some(f64::NAN));
		nutrients.set(Nutrient::Carbs, Some(-1.0));
		nutrients.set(Nutrient::Protein, Some(0.0));
		assert_eq!(
			serde_json::to_value(nutrients).unwrap(),
			json!({"protein": 0.0})
		);
	}
}

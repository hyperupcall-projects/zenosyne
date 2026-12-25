// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `tdee_calc.dart`,
// `pal_calc.dart`, `bmi_calc.dart`, `calorie_goal_calc.dart`,
// `macro_calc.dart`, `dri_reference.dart`, `healthy_weight_calc.dart` and
// `ranges_const.dart`.

//! Who the goals are for, and the goals worked out from that.
//!
//! The energy a day takes is the Institute of Medicine's 2005 estimate for
//! adults (Dietary Reference Intakes, <https://doi.org/10.17226/10490>,
//! p. 204), and the vitamin and mineral references are the National
//! Academies'. They describe populations, not a person: every goal is a
//! starting point that can be adjusted.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::meals::Shares;
use super::nutrients::{
	CARBS_KCAL_PER_G, FAT_KCAL_PER_G, KJ_PER_KCAL, Nutrient, PROTEIN_KCAL_PER_G, trimmed,
};

pub const LB_PER_KG: f64 = 1.0 / 0.453_592_37;
pub const CM_PER_INCH: f64 = 2.54;
/// Kilocalories a day that change weight by a kilogram a week.
const KCAL_PER_KG_PER_WEEK: f64 = 1100.0;
/// What a goal to lose or gain weight changes without a weekly rate.
const DEFAULT_ADJUSTMENT: f64 = 500.0;
/// The change to the goal fades out between these distances to the target.
const TAPER_FROM_KG: f64 = 5.0;
const TAPER_TO_KG: f64 = 1.0;

pub const MIN_AGE: i64 = 13;
/// Below this the adult equations are an extrapolation, which the form says.
pub const ADULT_AGE: i64 = 19;
pub const HEIGHT_CM: std::ops::RangeInclusive<f64> = 30.0..=300.0;
pub const WEIGHT_KG: std::ops::RangeInclusive<f64> = 2.0..=640.0;
pub const WATER_ML: std::ops::RangeInclusive<f64> = 100.0..=10_000.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
	Male,
	#[default]
	Female,
	NonBinary,
}

impl Gender {
	pub const ALL: [Self; 3] = [Self::Female, Self::Male, Self::NonBinary];

	pub fn label(self) -> &'static str {
		match self {
			Self::Male => "Male",
			Self::Female => "Female",
			Self::NonBinary => "Non-binary",
		}
	}
}

/// The reference a non-binary person's goals use. The published equations
/// exist only for male and female samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reference {
	#[default]
	Averaged,
	EstrogenTypical,
	TestosteroneTypical,
}

impl Reference {
	pub const ALL: [Self; 3] = [
		Self::Averaged,
		Self::EstrogenTypical,
		Self::TestosteroneTypical,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Averaged => "Averaged reference",
			Self::EstrogenTypical => "Estrogen-typical reference",
			Self::TestosteroneTypical => "Testosterone-typical reference",
		}
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
	Sedentary,
	#[default]
	LowActive,
	Active,
	VeryActive,
}

impl Activity {
	pub const ALL: [Self; 4] = [
		Self::Sedentary,
		Self::LowActive,
		Self::Active,
		Self::VeryActive,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Sedentary => "Sedentary",
			Self::LowActive => "Low active",
			Self::Active => "Active",
			Self::VeryActive => "Very active",
		}
	}

	pub fn description(self) -> &'static str {
		match self {
			Self::Sedentary => "Office work, and mostly sitting in free time",
			Self::LowActive => "Sitting or standing at work, with light activity in free time",
			Self::Active => "Mostly standing or walking at work, and active in free time",
			Self::VeryActive => "Mostly walking, running or carrying at work, and active after it",
		}
	}

	/// The physical activity coefficients of the equations, male and female.
	fn coefficients(self) -> (f64, f64) {
		match self {
			Self::Sedentary => (1.0, 1.0),
			Self::LowActive => (1.12, 1.14),
			Self::Active => (1.27, 1.27),
			Self::VeryActive => (1.54, 1.45),
		}
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
	Lose,
	#[default]
	Maintain,
	Gain,
}

impl Goal {
	pub const ALL: [Self; 3] = [Self::Lose, Self::Maintain, Self::Gain];

	pub fn label(self) -> &'static str {
		match self {
			Self::Lose => "Lose weight",
			Self::Maintain => "Maintain weight",
			Self::Gain => "Gain weight",
		}
	}
}

/// Percent of the energy from each macronutrient.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macros {
	pub carbs: u8,
	pub fat: u8,
	pub protein: u8,
}

impl Default for Macros {
	fn default() -> Self {
		Self {
			carbs: 60,
			fat: 25,
			protein: 15,
		}
	}
}

impl Macros {
	pub fn sum(&self) -> u32 {
		u32::from(self.carbs) + u32::from(self.fat) + u32::from(self.protein)
	}
}

/// The Food Tracker's settings, shared with every device (the `food`
/// section). Weight is not here: it is measured again and again, and the last
/// measurement counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
	pub birthday: Option<NaiveDate>,
	pub gender: Gender,
	pub reference: Reference,
	pub height_cm: Option<f64>,
	pub activity: Activity,
	pub goal: Goal,
	/// Kilograms a week to lose or gain, always positive.
	pub weekly_rate_kg: Option<f64>,
	pub target_weight_kg: Option<f64>,
	/// Ease the goal back to maintenance near the target weight.
	pub taper: bool,
	/// Kilocalories a day added to (or taken off) the calculated goal.
	pub kcal_adjustment: f64,
	pub macros: Macros,
	pub meal_shares: Shares,
	pub water_goal_ml: Option<f64>,
	/// Pounds, ounces and fluid ounces.
	pub imperial: bool,
	pub kilojoules: bool,
	pub hide_activity: bool,
	pub hide_water: bool,
	pub hide_weight: bool,
	/// Leave the day's energy off the calendar.
	pub hide_on_calendar: bool,
	/// The note about disordered eating was read, so the timer opens.
	pub fasting_acknowledged: bool,
}

/// Which of the two published references apply.
#[derive(Clone, Copy, PartialEq)]
enum Route {
	Male,
	Female,
	Averaged,
}

impl Route {
	fn pick(self, male: f64, female: f64) -> f64 {
		match self {
			Self::Male => male,
			Self::Female => female,
			Self::Averaged => (male + female) / 2.0,
		}
	}
}

/// How body mass index is classified by the WHO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BmiBand {
	pub label: &'static str,
	pub risk: &'static str,
	pub healthy: bool,
}

pub fn bmi(weight_kg: f64, height_cm: f64) -> f64 {
	let height = height_cm / 100.0;
	weight_kg / (height * height)
}

pub fn bmi_band(bmi: f64) -> BmiBand {
	let (label, risk) = match bmi {
		_ if bmi < 18.5 => ("Underweight", "Low"),
		_ if bmi < 25.0 => ("Normal weight", "Average"),
		_ if bmi < 30.0 => ("Pre-obesity", "Increased"),
		_ if bmi < 35.0 => ("Obesity class I", "Moderate"),
		_ if bmi < 40.0 => ("Obesity class II", "Severe"),
		_ => ("Obesity class III", "Very severe"),
	};
	BmiBand {
		label,
		risk,
		healthy: (18.5..25.0).contains(&bmi),
	}
}

/// The weights with a healthy body mass index at this height.
pub fn healthy_weights(height_cm: f64) -> (f64, f64) {
	let square = (height_cm / 100.0).powi(2);
	(18.5 * square, 24.9 * square)
}

/// What a day's goals are made of, for the sheet that explains them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakdown {
	/// The energy a day like theirs takes.
	pub expenditure: f64,
	/// For losing or gaining weight.
	pub weight: f64,
	pub adjustment: f64,
}

impl Breakdown {
	pub fn total(&self) -> f64 {
		(self.expenditure + self.weight + self.adjustment).max(0.0)
	}
}

/// The goals of one day, kept with the day so that a later change to the
/// profile does not rewrite the past.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Goals {
	/// Before what activity adds.
	pub kcal: f64,
	pub macros: Macros,
}

impl Goals {
	pub fn kcal_with(&self, burned: f64) -> f64 {
		self.kcal + burned
	}

	/// Grams of carbs, fat or protein, activity included.
	pub fn grams(&self, nutrient: Nutrient, burned: f64) -> f64 {
		let (percent, per_gram) = match nutrient {
			Nutrient::Carbs => (self.macros.carbs, CARBS_KCAL_PER_G),
			Nutrient::Fat => (self.macros.fat, FAT_KCAL_PER_G),
			Nutrient::Protein => (self.macros.protein, PROTEIN_KCAL_PER_G),
			_ => return 0.0,
		};
		self.kcal_with(burned) * f64::from(percent) / 100.0 / per_gram
	}
}

/// How a nutrient is judged against its reference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
	pub nutrient: Nutrient,
	pub amount: f64,
	/// A limit to stay under, rather than an amount to reach.
	pub limit: bool,
}

impl Settings {
	pub fn age(&self, today: NaiveDate) -> Option<i64> {
		self.birthday
			.map(|birthday| today.signed_duration_since(birthday).num_days() / 365)
			.filter(|age| (0..=130).contains(age))
	}

	/// Whether there is enough to work out goals from, given a weight.
	pub fn is_set_up(&self) -> bool {
		self.birthday.is_some() && self.height_cm.is_some_and(|cm| HEIGHT_CM.contains(&cm))
	}

	fn route(&self) -> Route {
		match (self.gender, self.reference) {
			(Gender::Male, _) | (Gender::NonBinary, Reference::TestosteroneTypical) => Route::Male,
			(Gender::Female, _) | (Gender::NonBinary, Reference::EstrogenTypical) => Route::Female,
			(Gender::NonBinary, Reference::Averaged) => Route::Averaged,
		}
	}

	/// The energy a day takes, by the 2005 equations.
	pub fn expenditure(&self, weight_kg: f64, today: NaiveDate) -> Option<f64> {
		let age = self.age(today)? as f64;
		let height = self.height_cm? / 100.0;
		let (male, female) = self.activity.coefficients();
		Some(self.route().pick(
			864.0 - 9.72 * age + male * (14.2 * weight_kg + 503.0 * height),
			387.0 - 7.31 * age + female * (10.9 * weight_kg + 660.7 * height),
		))
	}

	/// What losing or gaining weight changes a day, signed.
	pub fn weight_adjustment(&self, weight_kg: f64) -> f64 {
		let sign = match self.goal {
			Goal::Lose => -1.0,
			Goal::Maintain => return 0.0,
			Goal::Gain => 1.0,
		};
		let full = sign
			* self
				.weekly_rate_kg
				.map_or(DEFAULT_ADJUSTMENT, |rate| rate.abs() * KCAL_PER_KG_PER_WEEK);
		let Some(target) = self.target_weight_kg.filter(|_| self.taper) else {
			return full;
		};
		// Positive while the target is still ahead, negative once past it.
		let left = (target - weight_kg) * sign;
		full * ((left - TAPER_TO_KG) / (TAPER_FROM_KG - TAPER_TO_KG)).clamp(0.0, 1.0)
	}

	pub fn breakdown(&self, weight_kg: f64, today: NaiveDate) -> Option<Breakdown> {
		Some(Breakdown {
			expenditure: self.expenditure(weight_kg, today)?,
			weight: self.weight_adjustment(weight_kg),
			adjustment: self.kcal_adjustment,
		})
	}

	pub fn goals(&self, weight_kg: f64, today: NaiveDate) -> Option<Goals> {
		Some(Goals {
			kcal: self.breakdown(weight_kg, today)?.total(),
			macros: self.macros,
		})
	}

	/// The energy few adults should go below for long without medical advice.
	pub fn recommended_minimum_kcal(&self) -> f64 {
		if self.route() == Route::Male {
			1500.0
		} else {
			1200.0
		}
	}

	pub fn water_goal(&self) -> f64 {
		self.water_goal_ml
			.filter(|ml| WATER_ML.contains(ml))
			.unwrap_or_else(|| self.route().pick(1900.0, 1500.0))
	}

	/// The nutrients the diary follows beside the macros, and their
	/// reference amounts for this person.
	pub fn targets(&self, today: NaiveDate) -> Vec<Target> {
		let age = self.age(today).unwrap_or(30);
		let route = self.route();
		// By age: up to 30, 50, 70, and above.
		let stage = usize::from(age > 30) + usize::from(age > 50) + usize::from(age > 70);
		let by_age = |male: [f64; 4], female: [f64; 4]| route.pick(male[stage], female[stage]);
		let target = |nutrient, amount| Target {
			nutrient,
			amount,
			limit: false,
		};
		let limit = |nutrient, amount| Target {
			nutrient,
			amount,
			limit: true,
		};
		vec![
			target(
				Nutrient::Fiber,
				by_age([38.0, 38.0, 30.0, 30.0], [25.0, 25.0, 21.0, 21.0]),
			),
			limit(Nutrient::Sodium, 2300.0),
			limit(Nutrient::SaturatedFat, 20.0),
			limit(Nutrient::Sugars, 50.0),
			target(
				Nutrient::Calcium,
				by_age(
					[1000.0, 1000.0, 1000.0, 1200.0],
					[1000.0, 1000.0, 1200.0, 1200.0],
				),
			),
			target(Nutrient::Iron, by_age([8.0; 4], [18.0, 18.0, 8.0, 8.0])),
			target(Nutrient::Potassium, by_age([3400.0; 4], [2600.0; 4])),
			target(
				Nutrient::VitaminD,
				by_age([15.0, 15.0, 15.0, 20.0], [15.0, 15.0, 15.0, 20.0]),
			),
			target(Nutrient::VitaminB12, 2.4),
			target(
				Nutrient::Magnesium,
				by_age([400.0, 420.0, 420.0, 420.0], [310.0, 320.0, 320.0, 320.0]),
			),
		]
	}

	pub fn energy_unit(&self) -> &'static str {
		if self.kilojoules { "kJ" } else { "kcal" }
	}

	/// Kilocalories as the number shown, in the chosen unit.
	pub fn energy(&self, kcal: f64) -> i64 {
		(if self.kilojoules {
			kcal * KJ_PER_KCAL
		} else {
			kcal
		})
		.round() as i64
	}

	/// The other way: a number typed in the chosen unit, as kilocalories.
	pub fn energy_from_input(&self, value: f64) -> f64 {
		if self.kilojoules {
			value / KJ_PER_KCAL
		} else {
			value
		}
	}

	pub fn weight_unit(&self) -> &'static str {
		if self.imperial { "lb" } else { "kg" }
	}

	pub fn weight(&self, kg: f64) -> String {
		trimmed(if self.imperial { kg * LB_PER_KG } else { kg }, 1)
	}

	pub fn weight_from_input(&self, value: f64) -> f64 {
		if self.imperial {
			value / LB_PER_KG
		} else {
			value
		}
	}

	pub fn water_unit(&self) -> &'static str {
		if self.imperial { "fl oz" } else { "ml" }
	}

	pub fn water(&self, ml: f64) -> String {
		if self.imperial {
			trimmed(ml / super::item::ML_PER_FLUID_OUNCE, 0)
		} else {
			trimmed(ml, 0)
		}
	}

	/// A height such as `178 cm` or `5 ft 10 in`.
	pub fn height(&self, cm: f64) -> String {
		if self.imperial {
			let inches = (cm / CM_PER_INCH).round() as i64;
			format!("{} ft {} in", inches / 12, inches % 12)
		} else {
			format!("{} cm", trimmed(cm, 1))
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn day(year: i32, month: u32, day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(year, month, day).unwrap()
	}

	/// 30 years old, 180 cm, on 2026-01-01.
	fn person(gender: Gender) -> Settings {
		Settings {
			birthday: Some(day(1996, 1, 1)),
			gender,
			height_cm: Some(180.0),
			activity: Activity::Active,
			..Default::default()
		}
	}
	const TODAY: (i32, u32, u32) = (2026, 1, 1);

	fn near(value: f64, expected: f64) {
		assert!((value - expected).abs() < 0.01, "{value} != {expected}");
	}

	#[test]
	fn expenditure_follows_the_2005_equations() {
		let today = day(TODAY.0, TODAY.1, TODAY.2);
		let male = person(Gender::Male).expenditure(80.0, today).unwrap();
		near(male, 864.0 - 291.6 + 1.27 * (1136.0 + 905.4));
		let female = person(Gender::Female).expenditure(80.0, today).unwrap();
		near(female, 387.0 - 219.3 + 1.27 * (872.0 + 1189.26));
		let mut other = person(Gender::NonBinary);
		near(
			other.expenditure(80.0, today).unwrap(),
			(male + female) / 2.0,
		);
		other.reference = Reference::TestosteroneTypical;
		near(other.expenditure(80.0, today).unwrap(), male);
	}

	#[test]
	fn goals_need_an_age_and_a_height() {
		let today = day(TODAY.0, TODAY.1, TODAY.2);
		assert!(Settings::default().goals(80.0, today).is_none());
		assert!(!Settings::default().is_set_up());
		assert!(person(Gender::Male).is_set_up());
	}

	#[test]
	fn a_weekly_rate_replaces_the_usual_change() {
		let mut person = person(Gender::Male);
		assert_eq!(person.weight_adjustment(80.0), 0.0);
		person.goal = Goal::Lose;
		assert_eq!(person.weight_adjustment(80.0), -500.0);
		person.weekly_rate_kg = Some(0.25);
		assert_eq!(person.weight_adjustment(80.0), -275.0);
		person.goal = Goal::Gain;
		assert_eq!(person.weight_adjustment(80.0), 275.0);
	}

	#[test]
	fn the_change_tapers_off_near_the_target() {
		let mut person = person(Gender::Male);
		person.goal = Goal::Lose;
		person.target_weight_kg = Some(75.0);
		assert_eq!(person.weight_adjustment(76.0), -500.0, "taper is off");
		person.taper = true;
		assert_eq!(person.weight_adjustment(85.0), -500.0);
		assert_eq!(person.weight_adjustment(78.0), -250.0);
		assert_eq!(person.weight_adjustment(75.5), 0.0);
		assert_eq!(person.weight_adjustment(70.0), 0.0, "past the target");
		person.goal = Goal::Gain;
		assert_eq!(person.weight_adjustment(72.0), 250.0);
	}

	#[test]
	fn macros_come_from_their_share_of_the_energy() {
		let goals = Goals {
			kcal: 2000.0,
			macros: Macros::default(),
		};
		near(goals.grams(Nutrient::Carbs, 0.0), 300.0);
		near(goals.grams(Nutrient::Fat, 0.0), 55.56);
		near(goals.grams(Nutrient::Protein, 0.0), 75.0);
		near(goals.grams(Nutrient::Protein, 400.0), 90.0);
	}

	#[test]
	fn body_mass_index_and_its_healthy_weights_agree() {
		near(bmi(80.0, 180.0), 24.69);
		assert_eq!(bmi_band(24.69).label, "Normal weight");
		assert_eq!(bmi_band(18.4).label, "Underweight");
		assert_eq!(bmi_band(40.0).risk, "Very severe");
		let (low, high) = healthy_weights(180.0);
		assert!(bmi_band(bmi(low, 180.0)).healthy && bmi_band(bmi(high, 180.0)).healthy);
	}

	#[test]
	fn references_follow_sex_and_age() {
		let amount = |settings: &Settings, today, nutrient| {
			settings
				.targets(today)
				.into_iter()
				.find(|target| target.nutrient == nutrient)
				.unwrap()
				.amount
		};
		let female = person(Gender::Female);
		assert_eq!(amount(&female, day(2026, 1, 1), Nutrient::Iron), 18.0);
		assert_eq!(amount(&female, day(2048, 1, 1), Nutrient::Iron), 8.0);
		assert_eq!(amount(&female, day(2068, 1, 1), Nutrient::VitaminD), 20.0);
		let male = person(Gender::Male);
		assert_eq!(amount(&male, day(2026, 1, 1), Nutrient::Fiber), 38.0);
		assert_eq!(male.water_goal(), 1900.0);
		assert_eq!(person(Gender::NonBinary).water_goal(), 1700.0);
	}

	#[test]
	fn amounts_are_shown_in_the_chosen_units() {
		let mut settings = Settings::default();
		assert_eq!(
			(settings.energy(100.0), settings.energy_unit()),
			(100, "kcal")
		);
		assert_eq!(settings.weight(80.04), "80");
		assert_eq!(settings.height(178.0), "178 cm");
		settings.kilojoules = true;
		settings.imperial = true;
		assert_eq!(
			(settings.energy(100.0), settings.energy_unit()),
			(418, "kJ")
		);
		near(settings.energy_from_input(418.4), 100.0);
		assert_eq!(settings.weight(80.0), "176.4");
		near(settings.weight_from_input(176.3696), 80.0);
		assert_eq!(settings.height(178.0), "5 ft 10 in");
		assert_eq!(settings.water(250.0), "8");
	}
}

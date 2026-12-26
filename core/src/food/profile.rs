// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `tdee_calc.dart`,
// `pal_calc.dart`, `bmi_calc.dart`, `calorie_goal_calc.dart`,
// `macro_calc.dart`, `dri_reference.dart`, `healthy_weight_calc.dart` and
// `ranges_const.dart`.

//! Who the goals are for, and the goals worked out from that.
//!
//! The energy a day takes is the Estimated Energy Requirement of the National
//! Academies' Dietary Reference Intakes for Energy of 2023
//! (<https://doi.org/10.17226/26818>), and the vitamin and mineral references
//! are the National Academies' too. They describe populations, not a person: every goal is a
//! starting point that can be adjusted.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::nutrients::{CARBS_KCAL_PER_G, FAT_KCAL_PER_G, Nutrient, PROTEIN_KCAL_PER_G};

/// Kilocalories a day that change weight by a kilogram a week.
const KCAL_PER_KG_PER_WEEK: f64 = 1100.0;
/// What a goal to lose or gain weight changes without a weekly rate.
const DEFAULT_ADJUSTMENT: f64 = 500.0;
/// The change to the goal fades out between these distances to the target.
const TAPER_FROM_KG: f64 = 5.0;
const TAPER_TO_KG: f64 = 1.0;

pub const MIN_AGE: i64 = 13;
/// Below this other equations apply, which leave energy for growing. The form
/// says to have the result checked.
pub const ADULT_AGE: i64 = 19;
pub const HEIGHT_CM: std::ops::RangeInclusive<f64> = 30.0..=300.0;
pub const WEIGHT_KG: std::ops::RangeInclusive<f64> = 2.0..=640.0;
pub const WATER_ML: std::ops::RangeInclusive<f64> = 100.0..=10_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
	Male,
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
			Self::Sedentary => "Inactive",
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

	/// The 2023 equations of this level at an age, male and female.
	fn equations(self, age: i64) -> (Equation, Equation) {
		let line = |start, age, height, weight| Equation {
			start,
			age,
			height,
			weight,
			growth: 0.0,
		};
		if age >= ADULT_AGE {
			let man = |start, height, weight| line(start, -10.83, height, weight);
			let woman = |start, height, weight| line(start, -7.01, height, weight);
			return match self {
				Self::Sedentary => (man(753.07, 6.50, 14.10), woman(584.90, 5.72, 11.71)),
				Self::LowActive => (man(581.47, 8.30, 14.94), woman(575.77, 6.60, 12.14)),
				Self::Active => (man(1004.82, 6.52, 15.91), woman(710.25, 6.54, 12.34)),
				Self::VeryActive => (man(-517.88, 15.61, 19.11), woman(511.83, 9.07, 12.56)),
			};
		}
		// Those for 3 to 18 years. The ages below 9 cannot be entered.
		let growth = if age < 14 { (25.0, 30.0) } else { (20.0, 20.0) };
		let boy = |start, height, weight| Equation {
			growth: growth.0,
			..line(start, 3.68, height, weight)
		};
		let girl = |start, height, weight| Equation {
			growth: growth.1,
			..line(start, -22.25, height, weight)
		};
		match self {
			Self::Sedentary => (boy(-447.51, 13.01, 13.15), girl(55.59, 8.43, 17.07)),
			Self::LowActive => (boy(19.12, 8.62, 20.28), girl(-297.54, 12.77, 14.73)),
			Self::Active => (boy(-388.19, 12.66, 20.46), girl(-189.55, 11.74, 18.34)),
			Self::VeryActive => (boy(-671.75, 15.38, 23.25), girl(-709.59, 18.22, 14.25)),
		}
	}
}

/// An equation for the energy a day takes: where it starts, and what each
/// year, centimeter and kilogram adds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Equation {
	pub start: f64,
	pub age: f64,
	pub height: f64,
	pub weight: f64,
	/// What growing takes, before 19.
	pub growth: f64,
}

/// The Estimated Energy Requirement (EER) of a person, with everything it is
/// worked out from.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
	pub age: i64,
	pub height_cm: f64,
	pub weight_kg: f64,
	/// With whom each was measured. Of two, the mean counts.
	pub equations: Vec<(&'static str, Equation)>,
}

impl Estimate {
	/// What one of its equations gives.
	pub fn by(&self, equation: &Equation) -> f64 {
		equation.start
			+ equation.age * self.age as f64
			+ equation.height * self.height_cm
			+ equation.weight * self.weight_kg
			+ equation.growth
	}

	pub fn kcal(&self) -> f64 {
		let sum: f64 = self.equations.iter().map(|(_, one)| self.by(one)).sum();
		sum / self.equations.len().max(1) as f64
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
/// section). The birthday, gender and height are entered on the Me page (see
/// [`crate::me`]) and are kept here, where they have always been. Weight is
/// not: it is measured again and again, and the last measurement counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
	pub birthday: Option<NaiveDate>,
	/// `None` until it was chosen.
	pub gender: Option<Gender>,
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
	pub water_goal_ml: Option<f64>,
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
	/// Whether nothing was set yet.
	pub fn is_default(&self) -> bool {
		*self == Self::default()
	}

	pub fn age(&self, today: NaiveDate) -> Option<i64> {
		today.years_since(self.birthday?).map(i64::from)
	}

	/// Whether there is enough to work out goals from, given a weight.
	pub fn is_set_up(&self) -> bool {
		self.birthday.is_some()
			&& self.gender.is_some()
			&& self.height_cm.is_some_and(|cm| HEIGHT_CM.contains(&cm))
	}

	fn route(&self) -> Route {
		match (self.gender, self.reference) {
			(Some(Gender::Male), _) | (Some(Gender::NonBinary), Reference::TestosteroneTypical) => {
				Route::Male
			}
			(Some(Gender::Female), _) | (Some(Gender::NonBinary), Reference::EstrogenTypical) => {
				Route::Female
			}
			(Some(Gender::NonBinary), Reference::Averaged) | (None, _) => Route::Averaged,
		}
	}

	/// The energy a day takes, by the 2023 equations.
	pub fn estimate(&self, weight_kg: f64, today: NaiveDate) -> Option<Estimate> {
		self.gender?;
		let age = self.age(today)?;
		let (male, female) = self.activity.equations(age);
		let (male, female) = (("Male", male), ("Female", female));
		Some(Estimate {
			age,
			height_cm: self.height_cm?,
			weight_kg,
			equations: match self.route() {
				Route::Male => vec![male],
				Route::Female => vec![female],
				Route::Averaged => vec![male, female],
			},
		})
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
			expenditure: self.estimate(weight_kg, today)?.kcal(),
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
			gender: Some(gender),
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
	fn the_energy_a_day_takes_follows_the_2023_equations() {
		let today = day(TODAY.0, TODAY.1, TODAY.2);
		let kcal = |person: &Settings| person.estimate(80.0, today).unwrap().kcal();
		let male = kcal(&person(Gender::Male));
		near(male, 1004.82 - 324.9 + 1173.6 + 1272.8);
		let female = kcal(&person(Gender::Female));
		near(female, 710.25 - 210.3 + 1177.2 + 987.2);
		let mut other = person(Gender::NonBinary);
		near(kcal(&other), (male + female) / 2.0);
		other.reference = Reference::TestosteroneTypical;
		near(kcal(&other), male);
	}

	#[test]
	fn more_activity_takes_more_energy_at_every_age() {
		let today = day(TODAY.0, TODAY.1, TODAY.2);
		for gender in [Gender::Male, Gender::Female] {
			for (born, height, weight) in [
				(2012, 160.0, 50.0),
				(2009, 170.0, 60.0),
				(1980, 175.0, 75.0),
			] {
				let mut person = person(gender);
				person.birthday = Some(day(born, 1, 1));
				person.height_cm = Some(height);
				let levels = Activity::ALL.map(|level| {
					person.activity = level;
					person.estimate(weight, today).unwrap().kcal()
				});
				assert!(levels.is_sorted(), "{gender:?} {born}: {levels:?}");
				assert!(levels[0] > 1500.0 && levels[3] < 4000.0, "{levels:?}");
			}
		}
	}

	#[test]
	fn growing_takes_energy_before_19() {
		let mut person = person(Gender::Female);
		person.activity = Activity::Sedentary;
		person.height_cm = Some(160.0);
		person.birthday = Some(day(2012, 6, 1));
		let at = |date| person.estimate(50.0, date).unwrap();
		let thirteen = at(day(2026, 1, 1));
		near(thirteen.kcal(), 55.59 - 289.25 + 1348.8 + 853.5 + 30.0);
		assert_eq!(at(day(2026, 6, 1)).equations[0].1.growth, 20.0);
		assert_eq!(at(day(2031, 6, 1)).equations[0].1.growth, 0.0);
	}

	#[test]
	fn goals_need_an_age_and_a_height() {
		let today = day(TODAY.0, TODAY.1, TODAY.2);
		assert!(Settings::default().goals(80.0, today).is_none());
		assert!(!Settings::default().is_set_up());
		assert!(person(Gender::Male).is_set_up());
		// Nor is a gender assumed.
		let mut unknown = person(Gender::Male);
		unknown.gender = None;
		assert!(!unknown.is_set_up() && unknown.goals(80.0, today).is_none());
	}

	#[test]
	fn an_age_changes_on_the_birthday() {
		let person = person(Gender::Male);
		assert_eq!(person.age(day(2025, 12, 31)), Some(29));
		assert_eq!(person.age(day(2026, 1, 1)), Some(30));
		assert_eq!(person.age(day(1995, 1, 1)), None, "not born yet");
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
}

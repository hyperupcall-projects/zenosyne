//! The ways to work out the energy of a usual day, and what a workout adds
//! to it. The person chooses one of each (see [`super::profile::Settings`]).
//!
//! Three of the methods estimate the energy of a day at rest and multiply it
//! by how active somebody is. The 2023 Dietary Reference Intakes give the
//! whole day at once, with an equation for each level of activity. The last
//! one needs no equation: what was eaten, less what the body stored of it, is
//! what the days took.
//!
//! Where the numbers come from:
//! - National Academies, Dietary Reference Intakes for Energy, 2023,
//!   <https://doi.org/10.17226/26818>
//! - Mifflin and others, 1990, <https://doi.org/10.1093/ajcn/51.2.241>, with
//!   the activity factors that calculators commonly use with it
//! - EFSA, 2013, <https://doi.org/10.2903/j.efsa.2013.3005>, with Henry's
//!   equations of 2005, <https://doi.org/10.1079/PHN2005801>
//! - FAO/WHO/UNU, Human energy requirements, 2004, with Schofield's equations

use serde::{Deserialize, Serialize};

use super::diary::Weight;
use super::profile::{ADULT_AGE, Activity};
use super::trends::Summary;

/// The energy in a kilogram of body weight.
pub const KCAL_PER_KG: f64 = 7700.0;

/// How many days before a day its records are taken from.
pub const RECORD_DAYS: i64 = 28;
/// What there has to be in them for the result to mean anything. Weight goes
/// up and down with water by more than it changes in a week.
pub const MIN_LOGGED_DAYS: usize = 14;
pub const MIN_WEIGHINGS: usize = 8;
pub const MIN_WEIGHED_SPAN: i64 = 21;
/// How far from the 2023 equation the records may lead. Beyond that it is
/// more likely that meals are missing.
const PLAUSIBLE: std::ops::RangeInclusive<f64> = 0.7..=1.5;

/// How the energy of a usual day is worked out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
	#[default]
	Dri,
	Mifflin,
	Efsa,
	Fao,
	Records,
}

impl Method {
	pub const ALL: [Self; 5] = [
		Self::Dri,
		Self::Mifflin,
		Self::Efsa,
		Self::Fao,
		Self::Records,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Dri => "2023 DRI (EER)",
			Self::Mifflin => "Mifflin–St Jeor",
			Self::Efsa => "EFSA (Henry)",
			Self::Fao => "FAO/WHO/UNU (Schofield)",
			Self::Records => "Your own records",
		}
	}

	/// Who it suits, in a line.
	pub fn summary(self) -> &'static str {
		match self {
			Self::Dri => "The newest equations, from the US and Canada. A good place to start.",
			Self::Mifflin => "What MyFitnessPal and Cronometer start from.",
			Self::Efsa => "What the European Union's food authority uses.",
			Self::Fao => "The United Nations' method, from weight and age only.",
			Self::Records => {
				"From the food and weight you log, as MacroFactor does. The most personal, once there is enough."
			}
		}
	}

	pub fn explanation(self) -> &'static str {
		match self {
			Self::Dri => {
				"One equation gives the energy of the whole day. Your activity level decides which equation is used, so nothing is multiplied afterwards. It was fitted to measurements of the energy people used in daily life."
			}
			Self::Mifflin => {
				"First the energy your body takes at rest, from weight, height, age and sex. Then that is multiplied by a factor for your activity level: 1.2, 1.375, 1.55 or 1.725."
			}
			Self::Efsa => {
				"First the energy your body takes at rest, by Henry's equations for your age group. Then that is multiplied by a factor for your activity level: 1.4, 1.6, 1.8 or 2."
			}
			Self::Fao => {
				"First the energy your body takes at rest, by Schofield's equations for your age group, which leave out height. Then that is multiplied by a factor for your activity level. The report gives ranges, and this uses 1.4, 1.55, 1.85 or 2.2 from them. For most adults its energy at rest is higher than Henry's."
			}
			Self::Records => {
				"No equation: if your weight stays the same, you eat what you use. If it falls, you used more than you ate, by about 7,700 kcal for each kilogram. This takes the average of the days you logged in the last 28 and the trend of your weight. Days with only some of the food logged make it too low."
			}
		}
	}

	/// The equations of a level of activity at an age, male and female.
	/// `None` where the method has none for that age.
	fn equations(self, level: Activity, age: i64) -> Option<(Equation, Equation)> {
		if self == Self::Dri {
			return Some(dri(level, age));
		}
		if age < ADULT_AGE {
			return None;
		}
		let line = |start, height, weight| Equation {
			start,
			height,
			weight,
			activity: self.factor(level),
			..Equation::default()
		};
		// By age: under 30, under 60, and above.
		let group = usize::from(age >= 30) + usize::from(age >= 60);
		Some(match self {
			Self::Mifflin => (
				Equation {
					age: -5.0,
					..line(5.0, 6.25, 10.0)
				},
				Equation {
					age: -5.0,
					..line(-161.0, 6.25, 10.0)
				},
			),
			Self::Efsa => (
				[
					line(113.0, 3.13, 14.4),
					line(-137.0, 5.41, 11.4),
					line(-256.0, 5.41, 11.4),
				][group],
				[
					line(-282.0, 6.15, 10.4),
					line(-11.6, 5.02, 8.18),
					line(10.7, 4.21, 8.52),
				][group],
			),
			Self::Fao => (
				[
					line(692.2, 0.0, 15.057),
					line(873.1, 0.0, 11.472),
					line(587.7, 0.0, 11.711),
				][group],
				[
					line(486.6, 0.0, 14.818),
					line(845.6, 0.0, 8.126),
					line(658.5, 0.0, 9.082),
				][group],
			),
			Self::Dri | Self::Records => return None,
		})
	}

	/// What the energy at rest is multiplied by.
	fn factor(self, level: Activity) -> f64 {
		let [inactive, low, active, very] = match self {
			Self::Mifflin => [1.2, 1.375, 1.55, 1.725],
			Self::Efsa => [1.4, 1.6, 1.8, 2.0],
			Self::Fao => [1.4, 1.55, 1.85, 2.2],
			Self::Dri | Self::Records => [1.0; 4],
		};
		match level {
			Activity::Sedentary => inactive,
			Activity::LowActive => low,
			Activity::Active => active,
			Activity::VeryActive => very,
		}
	}
}

/// The 2023 equations of a level of activity at an age, male and female.
fn dri(level: Activity, age: i64) -> (Equation, Equation) {
	let line = |start, age, height, weight| Equation {
		start,
		age,
		height,
		weight,
		..Equation::default()
	};
	if age >= ADULT_AGE {
		let man = |start, height, weight| line(start, -10.83, height, weight);
		let woman = |start, height, weight| line(start, -7.01, height, weight);
		return match level {
			Activity::Sedentary => (man(753.07, 6.50, 14.10), woman(584.90, 5.72, 11.71)),
			Activity::LowActive => (man(581.47, 8.30, 14.94), woman(575.77, 6.60, 12.14)),
			Activity::Active => (man(1004.82, 6.52, 15.91), woman(710.25, 6.54, 12.34)),
			Activity::VeryActive => (man(-517.88, 15.61, 19.11), woman(511.83, 9.07, 12.56)),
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
	match level {
		Activity::Sedentary => (boy(-447.51, 13.01, 13.15), girl(55.59, 8.43, 17.07)),
		Activity::LowActive => (boy(19.12, 8.62, 20.28), girl(-297.54, 12.77, 14.73)),
		Activity::Active => (boy(-388.19, 12.66, 20.46), girl(-189.55, 11.74, 18.34)),
		Activity::VeryActive => (boy(-671.75, 15.38, 23.25), girl(-709.59, 18.22, 14.25)),
	}
}

/// What a workout adds to the energy of a usual day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Workouts {
	/// All it burned.
	#[default]
	Add,
	/// What it burned beyond the activity a usual day already has.
	Extra,
	/// Nothing: a usual day has the workouts in it.
	Included,
}

impl Workouts {
	pub const ALL: [Self; 3] = [Self::Add, Self::Extra, Self::Included];

	pub fn label(self) -> &'static str {
		match self {
			Self::Add => "Add everything burned",
			Self::Extra => "Add only what is extra",
			Self::Included => "Add nothing",
		}
	}

	pub fn summary(self) -> &'static str {
		match self {
			Self::Add => {
				"You can eat more on days you train. Choose your activity level without workouts. MyFitnessPal does this with cardio."
			}
			Self::Extra => {
				"Your activity level already has some activity in it. Only what you burn beyond that is added, so nothing counts twice. Cronometer also avoids counting twice."
			}
			Self::Included => {
				"The same budget every day. Choose your activity level with your workouts in it."
			}
		}
	}

	/// How the question about activity is meant with this.
	pub fn activity_question(self) -> &'static str {
		match self {
			Self::Add => "How active are you? (without workouts)",
			Self::Extra | Self::Included => "How active are you? (with your workouts)",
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
	/// What the sum is multiplied by, where it is the energy at rest. 1 where
	/// it is the whole day's.
	pub activity: f64,
	/// What growing takes, before 19.
	pub growth: f64,
}

impl Default for Equation {
	fn default() -> Self {
		Self {
			start: 0.0,
			age: 0.0,
			height: 0.0,
			weight: 0.0,
			activity: 1.0,
			growth: 0.0,
		}
	}
}

/// What somebody ate, burned and weighed in the [`RECORD_DAYS`] before a day.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Records {
	/// Days with food logged.
	pub logged: usize,
	pub weighings: usize,
	/// Days from the first weight to the last.
	pub span: i64,
	/// Kilocalories eaten on a logged day, on average.
	pub eaten: f64,
	/// Kilocalories burned in workouts a day, on average.
	pub burned: f64,
	/// Kilograms gained a day, along the trend of the weights.
	pub gained_kg: f64,
}

impl Records {
	pub fn of(days: &[Summary], weights: &[Weight]) -> Self {
		let mean = |values: Vec<f64>| values.iter().sum::<f64>() / values.len().max(1) as f64;
		let logged: Vec<f64> = days
			.iter()
			.filter(|day| day.logged)
			.map(|day| day.kcal)
			.collect();
		let first = weights.first().map(|weight| weight.date);
		let points: Vec<(f64, f64)> = weights
			.iter()
			.filter_map(|weight| Some(((weight.date - first?).num_days() as f64, weight.kg)))
			.collect();
		let (middle, kg) = (
			mean(points.iter().map(|point| point.0).collect()),
			mean(points.iter().map(|point| point.1).collect()),
		);
		let spread: f64 = points.iter().map(|(x, _)| (x - middle).powi(2)).sum();
		let slope: f64 = points.iter().map(|(x, y)| (x - middle) * (y - kg)).sum();
		Self {
			logged: logged.len(),
			weighings: weights.len(),
			span: points.last().map_or(0, |point| point.0 as i64),
			eaten: mean(logged),
			burned: mean(days.iter().map(|day| day.burned).collect()),
			gained_kg: if spread > 0.0 { slope / spread } else { 0.0 },
		}
	}

	pub fn is_enough(&self) -> bool {
		self.logged >= MIN_LOGGED_DAYS
			&& self.weighings >= MIN_WEIGHINGS
			&& self.span >= MIN_WEIGHED_SPAN
	}

	/// What the body stored of the food a day, or gave when it is negative.
	pub fn stored(&self) -> f64 {
		self.gained_kg * KCAL_PER_KG
	}

	/// The energy of a day, with its workouts in it unless those are added.
	pub fn kcal(&self, workouts: Workouts) -> f64 {
		let whole = self.eaten - self.stored();
		match workouts {
			Workouts::Add => whole - self.burned,
			Workouts::Extra | Workouts::Included => whole,
		}
	}
}

/// What the energy of a day goes by, beside the profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
	pub weight_kg: f64,
	pub records: Records,
}

impl From<f64> for Body {
	/// Only a weight, without records.
	fn from(weight_kg: f64) -> Self {
		Self {
			weight_kg,
			records: Records::default(),
		}
	}
}

/// Why a method gives nothing for somebody.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Missing {
	/// The birthday, gender or height.
	Profile,
	/// It is for adults only.
	Adults,
	/// There are too few records.
	Records,
	/// The records lead to this, which is hard to believe.
	Implausible(f64),
}

/// The energy of a usual day, with everything it is worked out from.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
	/// How it was worked out, which is not what was chosen where that gives
	/// nothing.
	pub method: Method,
	pub workouts: Workouts,
	pub age: i64,
	pub height_cm: f64,
	pub weight_kg: f64,
	/// With whom each was measured. Of two, the mean counts. None for the
	/// records.
	pub equations: Vec<(&'static str, Equation)>,
	pub records: Records,
}

impl Estimate {
	/// What an equation gives before activity: the energy at rest, except
	/// with the 2023 equations.
	pub fn sum(&self, equation: &Equation) -> f64 {
		equation.start
			+ equation.age * self.age as f64
			+ equation.height * self.height_cm
			+ equation.weight * self.weight_kg
	}

	/// What one of its equations gives.
	pub fn by(&self, equation: &Equation) -> f64 {
		self.sum(equation) * equation.activity + equation.growth
	}

	pub fn kcal(&self) -> f64 {
		if self.method == Method::Records {
			return self.records.kcal(self.workouts);
		}
		let sum: f64 = self.equations.iter().map(|(_, one)| self.by(one)).sum();
		sum / self.equations.len().max(1) as f64
	}
}

impl super::profile::Settings {
	/// The energy of a usual day by one method.
	pub fn estimate_by(
		&self,
		method: Method,
		body: impl Into<Body>,
		today: chrono::NaiveDate,
	) -> Result<Estimate, Missing> {
		let body = body.into();
		let (Some(_), Some(age), Some(height_cm)) = (self.gender, self.age(today), self.height_cm)
		else {
			return Err(Missing::Profile);
		};
		let mut estimate = Estimate {
			method,
			workouts: self.workouts,
			age,
			height_cm,
			weight_kg: body.weight_kg,
			equations: Vec::new(),
			records: body.records,
		};
		if method != Method::Records {
			let (male, female) = method
				.equations(self.activity, age)
				.ok_or(Missing::Adults)?;
			estimate.equations = self.referenced(("Male", male), ("Female", female));
			return Ok(estimate);
		}
		if age < ADULT_AGE {
			return Err(Missing::Adults);
		}
		if !body.records.is_enough() {
			return Err(Missing::Records);
		}
		let expected = self.estimate_by(Method::Dri, body, today)?.kcal();
		if !PLAUSIBLE.contains(&(estimate.kcal() / expected)) {
			return Err(Missing::Implausible(estimate.kcal()));
		}
		Ok(estimate)
	}

	/// The energy of a usual day by the chosen method, or by the 2023
	/// equations while that gives nothing.
	pub fn estimate(&self, body: impl Into<Body>, today: chrono::NaiveDate) -> Option<Estimate> {
		let body = body.into();
		self.estimate_by(self.method, body, today)
			.or_else(|_| self.estimate_by(Method::Dri, body, today))
			.ok()
	}

	/// How much of what a workout burns the energy of a usual day already
	/// has: what the level of activity makes of an inactive day, or what the
	/// workouts of the records burned a day.
	pub(super) fn covered(&self, estimate: &Estimate, body: Body, today: chrono::NaiveDate) -> f64 {
		if estimate.method == Method::Records {
			return estimate.records.burned;
		}
		let inactive = Self {
			activity: Activity::Sedentary,
			..self.clone()
		};
		inactive
			.estimate_by(estimate.method, body, today)
			.map_or(0.0, |inactive| estimate.kcal() - inactive.kcal())
			.max(0.0)
	}
}

#[cfg(test)]
mod tests {
	use chrono::{Duration, NaiveDate};

	use super::super::profile::{Gender, Reference, Settings};
	use super::*;

	fn today() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
	}

	/// 180 cm, active, and as old as asked.
	fn person(gender: Gender, age: i32) -> Settings {
		Settings {
			birthday: NaiveDate::from_ymd_opt(2026 - age, 1, 1),
			gender: Some(gender),
			height_cm: Some(180.0),
			activity: Activity::Active,
			..Default::default()
		}
	}

	fn near(value: f64, expected: f64) {
		assert!((value - expected).abs() < 0.01, "{value} != {expected}");
	}

	fn kcal(person: &Settings, method: Method) -> f64 {
		person.estimate_by(method, 80.0, today()).unwrap().kcal()
	}

	/// Four weeks of eating `kcal`, burning 200 a day, with a weight that
	/// changes by `kg` a day.
	fn records(eaten: f64, kg: f64) -> Body {
		let first = today() - Duration::days(RECORD_DAYS);
		let days: Vec<Summary> = (0..RECORD_DAYS)
			.map(|day| Summary {
				// A few days are not logged, which is not eating nothing.
				logged: day % 7 != 0,
				kcal: if day % 7 != 0 { eaten } else { 0.0 },
				burned: 200.0,
				..Summary::empty(first + Duration::days(day))
			})
			.collect();
		let weights: Vec<Weight> = (0..RECORD_DAYS)
			.step_by(2)
			.map(|day| Weight {
				date: first + Duration::days(day),
				kg: 80.0 + kg * day as f64,
			})
			.collect();
		Body {
			weight_kg: 80.0,
			records: Records::of(&days, &weights),
		}
	}

	#[test]
	fn the_2023_equations_give_the_whole_day() {
		let male = kcal(&person(Gender::Male, 30), Method::Dri);
		near(male, 1004.82 - 324.9 + 1173.6 + 1272.8);
		let female = kcal(&person(Gender::Female, 30), Method::Dri);
		near(female, 710.25 - 210.3 + 1177.2 + 987.2);
	}

	#[test]
	fn the_other_equations_multiply_the_energy_at_rest() {
		let male = person(Gender::Male, 30);
		let female = person(Gender::Female, 30);
		near(kcal(&male, Method::Mifflin), 1780.0 * 1.55);
		near(kcal(&female, Method::Mifflin), 1614.0 * 1.55);
		near(kcal(&male, Method::Efsa), (912.0 + 973.8 - 137.0) * 1.8);
		near(kcal(&female, Method::Efsa), (654.4 + 903.6 - 11.6) * 1.8);
		near(kcal(&male, Method::Fao), (917.76 + 873.1) * 1.85);
		near(kcal(&female, Method::Fao), (650.08 + 845.6) * 1.85);
	}

	#[test]
	fn an_age_group_has_equations_of_its_own() {
		for (age, efsa, fao) in [
			(29, 1152.0 + 563.4 + 113.0, 1204.56 + 692.2),
			(59, 912.0 + 973.8 - 137.0, 917.76 + 873.1),
			(60, 912.0 + 973.8 - 256.0, 936.88 + 587.7),
		] {
			let person = person(Gender::Male, age);
			near(kcal(&person, Method::Efsa), efsa * 1.8);
			near(kcal(&person, Method::Fao), fao * 1.85);
		}
	}

	#[test]
	fn a_non_binary_person_gets_the_mean_or_the_reference_they_chose() {
		let mut other = person(Gender::NonBinary, 30);
		for method in [Method::Dri, Method::Mifflin, Method::Efsa, Method::Fao] {
			other.reference = Reference::Averaged;
			let male = kcal(&person(Gender::Male, 30), method);
			let female = kcal(&person(Gender::Female, 30), method);
			near(kcal(&other, method), (male + female) / 2.0);
			other.reference = Reference::TestosteroneTypical;
			near(kcal(&other, method), male);
		}
	}

	#[test]
	fn more_activity_takes_more_energy_by_every_equation() {
		for gender in [Gender::Male, Gender::Female] {
			for (age, height, weight) in [(13, 160.0, 50.0), (17, 170.0, 60.0), (45, 175.0, 75.0)] {
				for method in [Method::Dri, Method::Mifflin, Method::Efsa, Method::Fao] {
					let mut person = person(gender, age);
					person.height_cm = Some(height);
					let levels = Activity::ALL.map(|level| {
						person.activity = level;
						person
							.estimate_by(method, weight, today())
							.map(|estimate| estimate.kcal())
					});
					if i64::from(age) < ADULT_AGE && method != Method::Dri {
						assert_eq!(levels, [Err(Missing::Adults); 4]);
						continue;
					}
					let levels = levels.map(Result::unwrap);
					assert!(levels.is_sorted(), "{gender:?} {age}: {levels:?}");
					assert!(levels[0] > 1500.0 && levels[3] < 4000.0, "{levels:?}");
				}
			}
		}
	}

	#[test]
	fn growing_takes_energy_before_19() {
		let mut person = person(Gender::Female, 13);
		person.activity = Activity::Sedentary;
		person.height_cm = Some(160.0);
		let at = |age| {
			let mut person = person.clone();
			person.birthday = NaiveDate::from_ymd_opt(2026 - age, 1, 1);
			person.estimate(50.0, today()).unwrap()
		};
		near(at(13).kcal(), 55.59 - 289.25 + 1348.8 + 853.5 + 30.0);
		assert_eq!(at(14).equations[0].1.growth, 20.0);
		assert_eq!(at(19).equations[0].1.growth, 0.0);
	}

	#[test]
	fn records_tell_what_the_days_took() {
		// A weight that stays: what was eaten was used, 200 of it in workouts.
		let steady = records(2800.0, 0.0).records;
		assert_eq!((steady.logged, steady.weighings, steady.span), (24, 14, 26));
		near(steady.kcal(Workouts::Included), 2800.0);
		near(steady.kcal(Workouts::Add), 2600.0);
		// Half a kilogram less a week: 550 a day came from the body.
		let losing = records(2400.0, -0.5 / 7.0).records;
		near(losing.kcal(Workouts::Included), 2950.0);
		let gaining = records(3000.0, 0.1 / 7.0).records;
		near(gaining.kcal(Workouts::Included), 2890.0);
	}

	#[test]
	fn records_count_once_there_are_enough_to_believe() {
		let mut person = person(Gender::Male, 30);
		person.method = Method::Records;
		let method = |body: Body| person.estimate(body, today()).unwrap().method;
		assert_eq!(method(records(2900.0, 0.0)), Method::Records);
		assert_eq!(method(80.0.into()), Method::Dri, "nothing was logged");
		// Only breakfasts were logged, which must not become the goal.
		let breakfasts = records(700.0, 0.0);
		assert_eq!(method(breakfasts), Method::Dri);
		assert_eq!(
			person.estimate_by(Method::Records, breakfasts, today()),
			Err(Missing::Implausible(500.0))
		);
		let mut few = records(2900.0, 0.0);
		few.records.weighings = MIN_WEIGHINGS - 1;
		assert_eq!(
			person.estimate_by(Method::Records, few, today()),
			Err(Missing::Records)
		);
	}

	#[test]
	fn a_workout_adds_what_was_chosen() {
		let mut person = person(Gender::Male, 30);
		person.method = Method::Mifflin;
		let mut added = |workouts, burned| {
			person.workouts = workouts;
			let goals = person.goals(80.0, today()).unwrap();
			near(goals.kcal, 1780.0 * 1.55);
			goals.added(burned)
		};
		assert_eq!(added(Workouts::Add, 900.0), 900.0);
		assert_eq!(added(Workouts::Included, 900.0), 0.0);
		// An active day has 0.35 of the energy at rest over an inactive one.
		near(added(Workouts::Extra, 900.0), 900.0 - 1780.0 * 0.35);
		assert_eq!(added(Workouts::Extra, 300.0), 0.0);
	}

	#[test]
	fn a_workout_is_extra_when_it_burns_more_than_the_usual_ones() {
		let mut person = person(Gender::Male, 30);
		person.method = Method::Records;
		person.workouts = Workouts::Extra;
		let goals = person.goals(records(2900.0, 0.0), today()).unwrap();
		near(goals.kcal, 2900.0);
		near(goals.added(500.0), 300.0);
		// Added in full, they are taken out of the usual day first.
		person.workouts = Workouts::Add;
		let goals = person.goals(records(2900.0, 0.0), today()).unwrap();
		near(goals.kcal_with(200.0), 2900.0);
	}

	#[test]
	fn goals_from_before_there_was_a_choice_add_every_workout() {
		let goals: super::super::Goals =
			serde_json::from_str(r#"{"kcal":2000.0,"macros":{}}"#).unwrap();
		assert_eq!(goals.kcal_with(300.0), 2300.0);
	}
}

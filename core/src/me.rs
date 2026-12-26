//! More → Me: weight, height, birthday and gender, which the Food Tracker's
//! goals and the energy of a workout are worked out from.
//!
//! What is typed is kept as text in a [`Form`] until it is saved. The
//! birthday, gender and height are settings (see
//! [`food::Settings`](crate::food::Settings)). A weight is a measurement of
//! the day it is entered on.

use chrono::NaiveDate;

use crate::food::profile::{Gender, HEIGHT_CM, MIN_AGE, WEIGHT_KG};
use crate::food::{Settings, Store, Weight};
use crate::units::{CM_PER_INCH, Units, feet_and_inches, parse, trimmed};

/// Nobody has reached this age so far.
const MAX_AGE: i64 = 125;

/// What the page is for, under its title.
pub const DESCRIPTION: &str = "Used to estimate the energy you need and the energy you burn.";

/// What the fields hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fields {
	/// As `YYYY-MM-DD`.
	pub birthday: String,
	pub gender: Option<Gender>,
	/// Centimeters, or whole feet.
	pub height: String,
	/// The inches beside the feet.
	pub inches: String,
	pub weight: String,
}

/// The page's fields as they are being changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Form {
	pub fields: Fields,
	/// What they held when the page was opened or last saved.
	saved: Fields,
	/// The units of its numbers.
	pub units: Units,
}

/// How old somebody is, such as `31 years old`.
pub fn age_label(birthday: &str, today: NaiveDate) -> Option<String> {
	let age = today.years_since(birthday.trim().parse().ok()?)?;
	Some(format!(
		"{age} {} old",
		if age == 1 { "year" } else { "years" }
	))
}

impl Form {
	pub fn new(settings: &Settings, weight_kg: Option<f64>, units: Units) -> Self {
		let (height, inches) = match settings.height_cm {
			Some(cm) if units.in_miles() => {
				let (feet, inches) = feet_and_inches(cm);
				(feet.to_string(), inches.to_string())
			}
			Some(cm) => (trimmed(cm, 1), String::new()),
			None => Default::default(),
		};
		let fields = Fields {
			birthday: settings
				.birthday
				.map_or(String::new(), |date| date.to_string()),
			gender: settings.gender,
			height,
			inches,
			weight: weight_kg.map_or(String::new(), |kg| units.weight(kg)),
		};
		Self {
			saved: fields.clone(),
			fields,
			units,
		}
	}

	/// Whether there is anything to save.
	pub fn is_changed(&self) -> bool {
		self.fields != self.saved
	}

	/// Puts what was changed into `settings`. What was not stays as it is
	/// there, which may be more exact than what is shown, or newer. An
	/// emptied field forgets what it held.
	pub fn apply(&self, settings: &mut Settings, today: NaiveDate) -> Result<(), String> {
		let (now, was) = (&self.fields, &self.saved);
		let birthday = if now.birthday == was.birthday {
			settings.birthday
		} else {
			self.birthday(today)?
		};
		let height_cm = if (&now.height, &now.inches) == (&was.height, &was.inches) {
			settings.height_cm
		} else {
			self.height_cm()?
		};
		if now.gender != was.gender {
			settings.gender = now.gender;
		}
		settings.birthday = birthday;
		settings.height_cm = height_cm;
		Ok(())
	}

	fn birthday(&self, today: NaiveDate) -> Result<Option<NaiveDate>, String> {
		let text = self.fields.birthday.trim();
		if text.is_empty() {
			return Ok(None);
		}
		let date: NaiveDate = text
			.parse()
			.map_err(|_| "Enter your birthday as YYYY-MM-DD, such as 1994-05-17")?;
		let age = today.years_since(date).map(i64::from);
		if !age.is_some_and(|age| (MIN_AGE..=MAX_AGE).contains(&age)) {
			return Err(format!(
				"Check your birthday. The goals are for people from {MIN_AGE} years."
			));
		}
		Ok(Some(date))
	}

	fn height_cm(&self) -> Result<Option<f64>, String> {
		let Fields { height, inches, .. } = &self.fields;
		if height.trim().is_empty() && inches.trim().is_empty() {
			return Ok(None);
		}
		let cm = if self.units.in_miles() {
			let inches = if inches.trim().is_empty() {
				Some(0.0)
			} else {
				parse(inches).filter(|inches| (0.0..12.0).contains(inches))
			};
			parse(height)
				.zip(inches)
				.map(|(feet, inches)| (feet * 12.0 + inches) * CM_PER_INCH)
		} else {
			parse(height)
		};
		cm.filter(|cm| HEIGHT_CM.contains(cm))
			.map(Some)
			.ok_or_else(|| {
				if self.units.in_miles() {
					"Enter a height in feet and inches, such as 5 ft 10 in".to_owned()
				} else {
					"Enter a height in centimeters, such as 178".to_owned()
				}
			})
	}

	/// The weight, in kilograms, if another one was entered. Emptying the
	/// field leaves the measurements there are.
	pub fn new_weight(&self) -> Result<Option<f64>, String> {
		let text = &self.fields.weight;
		if *text == self.saved.weight || text.trim().is_empty() {
			return Ok(None);
		}
		parse(text)
			.map(|value| self.units.weight_from_input(value))
			.filter(|kg| WEIGHT_KG.contains(kg))
			.map(Some)
			.ok_or_else(|| {
				format!(
					"Enter a weight from {} to {} {}",
					self.units.weight(*WEIGHT_KG.start()),
					self.units.weight(*WEIGHT_KG.end()),
					self.units.weight_unit()
				)
			})
	}
}

/// Records a weight for `today`, if there is one, and works out today's goals
/// again with it and with `settings`, which were just saved.
pub fn record(
	store: &Store,
	settings: &Settings,
	weight_kg: Option<f64>,
	today: NaiveDate,
) -> Result<(), String> {
	if let Some(kg) = weight_kg {
		store.put_weight(Weight { date: today, kg })?;
	}
	store.refresh_goals(settings, today)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::units::{DistanceUnit, WeightUnit};

	fn today() -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, 16).unwrap()
	}

	fn person() -> Settings {
		Settings {
			birthday: NaiveDate::from_ymd_opt(1994, 5, 17),
			gender: Some(Gender::Female),
			height_cm: Some(180.0),
			..Settings::default()
		}
	}

	fn imperial() -> Units {
		Units {
			distance: DistanceUnit::Miles,
			weight: WeightUnit::Pounds,
			..Units::default()
		}
	}

	#[test]
	fn what_was_not_changed_stays_exact() {
		let mut form = Form::new(&person(), Some(80.0), imperial());
		assert_eq!(
			(
				&*form.fields.height,
				&*form.fields.inches,
				&*form.fields.weight
			),
			("5", "11", "176.4")
		);
		assert!(!form.is_changed());
		form.fields.gender = Some(Gender::NonBinary);
		assert!(form.is_changed());
		// Another device set a height meanwhile.
		let mut settings = person();
		settings.height_cm = Some(181.5);
		form.apply(&mut settings, today()).unwrap();
		assert_eq!(settings.height_cm, Some(181.5), "not 5 ft 11 in");
		assert_eq!(settings.gender, Some(Gender::NonBinary));
		assert_eq!(form.new_weight(), Ok(None));
	}

	#[test]
	fn numbers_are_read_in_the_units_they_are_shown_in() {
		let mut form = Form::new(&Settings::default(), None, imperial());
		form.fields.height = "5".into();
		form.fields.inches = "10".into();
		form.fields.weight = "176,4".into();
		let mut settings = Settings::default();
		form.apply(&mut settings, today()).unwrap();
		assert!((settings.height_cm.unwrap() - 177.8).abs() < 1e-9);
		assert!((form.new_weight().unwrap().unwrap() - 80.0).abs() < 0.05);

		let mut form = Form::new(&settings, None, Units::default());
		assert_eq!(form.fields.height, "177.8");
		form.fields.height = String::new();
		form.fields.weight = "80".into();
		form.apply(&mut settings, today()).unwrap();
		assert_eq!(settings.height_cm, None, "emptied");
		assert_eq!(form.new_weight(), Ok(Some(80.0)));
	}

	#[test]
	fn what_cannot_be_is_not_saved() {
		let wrong = |change: fn(&mut Fields)| {
			let mut form = Form::new(&person(), Some(80.0), imperial());
			change(&mut form.fields);
			let mut settings = person();
			let result = form
				.apply(&mut settings, today())
				.and_then(|()| form.new_weight());
			assert_eq!(settings, person());
			result.unwrap_err()
		};
		assert!(wrong(|fields| fields.birthday = "May 17".into()).contains("YYYY-MM-DD"));
		assert!(wrong(|fields| fields.birthday = "2029-01-01".into()).contains("birthday"));
		assert!(wrong(|fields| fields.birthday = "2031-01-01".into()).contains("birthday"));
		assert!(wrong(|fields| fields.inches = "12".into()).contains("feet and inches"));
		assert!(wrong(|fields| fields.height = "50".into()).contains("feet and inches"));
		assert!(wrong(|fields| fields.weight = "heavy".into()).contains("lb"));
	}

	#[test]
	fn an_age_is_told_in_whole_years() {
		assert_eq!(
			age_label("1994-05-17", today()).as_deref(),
			Some("35 years old")
		);
		assert_eq!(
			age_label("2029-05-16", today()).as_deref(),
			Some("1 year old")
		);
		assert_eq!(age_label("2031-05-16", today()), None);
		assert_eq!(age_label("", today()), None);
	}

	#[test]
	fn a_saved_weight_is_todays_and_sets_todays_goal() {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("tasks.db"));
		record(&store, &person(), Some(80.0), today()).unwrap();
		record(&store, &person(), Some(81.0), today()).unwrap();
		record(&store, &person(), None, today()).unwrap();
		let weights = store.weights().unwrap();
		assert_eq!(
			weights,
			[Weight {
				date: today(),
				kg: 81.0
			}]
		);
		let goals = store.day(today(), None).unwrap().goals;
		assert_eq!(goals, person().goals(81.0, today()));
		assert!(goals.is_some());
	}
}

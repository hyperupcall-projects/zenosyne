//! The units numbers are shown in, chosen under Settings → Preferences.
//!
//! Everything is stored in metric units and only converted to be shown or
//! read. Small distances have no choice of their own: feet and inches go with
//! miles, meters and centimeters with kilometers. Ounces and fluid ounces go
//! with pounds.
//!
//! What workouts need beside this, such as paces and spoken numbers, is in
//! [`crate::fitness::units`].

use serde::{Deserialize, Serialize};

use crate::food::item::ML_PER_FLUID_OUNCE;
pub use crate::places::DistanceUnit;

pub const LB_PER_KG: f64 = 1.0 / 0.453_592_37;
pub const CM_PER_INCH: f64 = 2.54;
pub const KJ_PER_KCAL: f64 = 4.184;

/// A choice between two units: its options, and their names in Preferences.
macro_rules! choice {
	($(#[$about:meta])* $name:ident { $first:ident = $first_name:literal, $second:ident = $second_name:literal }) => {
		$(#[$about])*
		#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
		#[serde(rename_all = "snake_case")]
		pub enum $name {
			#[default]
			$first,
			$second,
		}

		impl $name {
			pub const ALL: [Self; 2] = [Self::$first, Self::$second];
		}

		impl std::fmt::Display for $name {
			fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				f.write_str(match self {
					Self::$first => $first_name,
					Self::$second => $second_name,
				})
			}
		}
	};
}

choice!(WeightUnit { Kilograms = "Kilograms", Pounds = "Pounds" });
choice!(TemperatureUnit { Celsius = "Celsius", Fahrenheit = "Fahrenheit" });
choice!(EnergyUnit { Kilocalories = "Kilocalories", Kilojoules = "Kilojoules" });
choice!(SpeedUnit {
	KilometersPerHour = "Kilometers per hour",
	MilesPerHour = "Miles per hour"
});

/// The chosen units of everything that is shown so far. No screen shows a
/// temperature yet, so that choice is only in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Units {
	pub distance: DistanceUnit,
	pub weight: WeightUnit,
	pub energy: EnergyUnit,
	pub speed: SpeedUnit,
}

/// A number with up to `digits` decimals and no trailing zeros.
pub fn trimmed(value: f64, digits: usize) -> String {
	let text = format!("{value:.digits$}");
	let text = if text.contains('.') {
		text.trim_end_matches('0').trim_end_matches('.')
	} else {
		&text
	};
	if text == "-0" {
		"0".into()
	} else {
		text.to_owned()
	}
}

/// A number as it is typed; a comma is taken as a decimal point.
pub fn parse(text: &str) -> Option<f64> {
	text.trim()
		.replace(',', ".")
		.parse()
		.ok()
		.filter(|value: &f64| value.is_finite())
}

impl Units {
	/// Whether distances are in miles, and with them small ones in feet and
	/// inches.
	pub fn in_miles(self) -> bool {
		self.distance == DistanceUnit::Miles
	}

	/// Whether weights are in pounds, and with them small ones in ounces.
	pub fn in_pounds(self) -> bool {
		self.weight == WeightUnit::Pounds
	}

	// ---- weight

	pub fn weight_unit(self) -> &'static str {
		if self.in_pounds() { "lb" } else { "kg" }
	}

	/// The number shown for a weight, without its unit.
	pub fn weight(self, kg: f64) -> String {
		trimmed(if self.in_pounds() { kg * LB_PER_KG } else { kg }, 1)
	}

	/// The other way: a number typed in the chosen unit, as kilograms.
	pub fn weight_from_input(self, value: f64) -> f64 {
		if self.in_pounds() {
			value / LB_PER_KG
		} else {
			value
		}
	}

	// ---- energy

	pub fn energy_unit(self) -> &'static str {
		match self.energy {
			EnergyUnit::Kilocalories => "kcal",
			EnergyUnit::Kilojoules => "kJ",
		}
	}

	/// The number shown for an energy, without its unit.
	pub fn energy_value(self, kcal: f64) -> i64 {
		(match self.energy {
			EnergyUnit::Kilocalories => kcal,
			EnergyUnit::Kilojoules => kcal * KJ_PER_KCAL,
		})
		.round() as i64
	}

	/// An energy such as `420 kcal`.
	pub fn energy(self, kcal: f64) -> String {
		format!("{} {}", self.energy_value(kcal), self.energy_unit())
	}

	/// How fast energy is burned, such as `2.65 kcal/min`.
	pub fn energy_rate(self, kcal_per_minute: f64) -> String {
		let value = match self.energy {
			EnergyUnit::Kilocalories => kcal_per_minute,
			EnergyUnit::Kilojoules => kcal_per_minute * KJ_PER_KCAL,
		};
		format!("{} {}/min", trimmed(value, 2), self.energy_unit())
	}

	/// A number typed in the chosen unit, as kilocalories.
	pub fn energy_from_input(self, value: f64) -> f64 {
		match self.energy {
			EnergyUnit::Kilocalories => value,
			EnergyUnit::Kilojoules => value / KJ_PER_KCAL,
		}
	}

	// ---- water

	pub fn water_unit(self) -> &'static str {
		if self.in_pounds() { "fl oz" } else { "ml" }
	}

	/// The number shown for an amount of water, without its unit.
	pub fn water(self, ml: f64) -> String {
		trimmed(
			if self.in_pounds() {
				ml / ML_PER_FLUID_OUNCE
			} else {
				ml
			},
			0,
		)
	}

	pub fn water_from_input(self, value: f64) -> f64 {
		if self.in_pounds() {
			value * ML_PER_FLUID_OUNCE
		} else {
			value
		}
	}

	// ---- a person's height

	/// A person's height such as `178 cm` or `5 ft 10 in`.
	pub fn body_height(self, cm: f64) -> String {
		if self.in_miles() {
			let (feet, inches) = feet_and_inches(cm);
			format!("{feet} ft {inches} in")
		} else {
			format!("{} cm", trimmed(cm, 1))
		}
	}
}

/// A height in whole inches, the full feet apart.
pub fn feet_and_inches(cm: f64) -> (i64, i64) {
	let inches = (cm / CM_PER_INCH).round() as i64;
	(inches / 12, inches % 12)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn numbers_are_shown_and_read_in_the_chosen_units() {
		let metric = Units::default();
		assert_eq!(metric.energy(100.4), "100 kcal");
		assert_eq!(
			(metric.weight(80.04), metric.weight_unit()),
			("80".into(), "kg")
		);
		assert_eq!(metric.body_height(178.0), "178 cm");
		assert_eq!(
			(metric.water(250.0), metric.water_unit()),
			("250".into(), "ml")
		);

		let other = Units {
			distance: DistanceUnit::Miles,
			weight: WeightUnit::Pounds,
			energy: EnergyUnit::Kilojoules,
			speed: SpeedUnit::MilesPerHour,
		};
		assert_eq!(other.energy(100.0), "418 kJ");
		assert!((other.energy_from_input(418.4) - 100.0).abs() < 1e-9);
		assert_eq!(
			(other.weight(80.0), other.weight_unit()),
			("176.4".into(), "lb")
		);
		assert!((other.weight_from_input(176.369_81) - 80.0).abs() < 1e-4);
		assert_eq!(
			(other.water(250.0), other.water_unit()),
			("8".into(), "fl oz")
		);
		assert_eq!(other.body_height(178.0), "5 ft 10 in");
		// Eleven and a half inches are a foot, not twelve inches.
		assert_eq!(other.body_height(182.4), "6 ft 0 in");
	}

	#[test]
	fn numbers_are_read_with_a_comma_or_a_point() {
		assert_eq!(parse(" 1,5 "), Some(1.5));
		assert_eq!(parse("2.25"), Some(2.25));
		assert_eq!(parse(""), None);
		assert_eq!(parse("inf"), None);
		assert_eq!(parse("two"), None);
	}

	#[test]
	fn a_persons_height_follows_the_distance_unit_alone() {
		let units = Units {
			weight: WeightUnit::Pounds,
			..Units::default()
		};
		assert_eq!(units.body_height(178.0), "178 cm");
	}
}

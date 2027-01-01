//! What numbers are counted in, and turning one unit into another.

use std::fmt;

use serde::{Deserialize, Serialize};

/// What a unit measures. Only units of the same dimension convert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
	Mass,
	Duration,
	Energy,
	Volume,
	Length,
	Ratio,
	HeartRate,
	Pressure,
	/// Things counted, which convert to nothing else.
	Count,
}

macro_rules! units {
	($($kind:ident $dimension:ident $symbol:literal $factor:literal [$($alias:literal),*];)+) => {
		/// A unit. One nobody thought of is kept as it was written, and only
		/// converts to itself.
		#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
		#[serde(from = "String", into = "String")]
		pub enum Unit {
			$($kind,)+
			Other(String),
		}

		impl Unit {
			/// The units with a conversion, by dimension.
			pub const KNOWN: &'static [Self] = &[$(Self::$kind),+];

			/// How it is written after a number.
			pub fn symbol(&self) -> &str {
				match self {
					$(Self::$kind => $symbol,)+
					Self::Other(text) => text,
				}
			}

			pub fn dimension(&self) -> Dimension {
				match self {
					$(Self::$kind => Dimension::$dimension,)+
					Self::Other(_) => Dimension::Count,
				}
			}

			/// How much of its dimension's base unit one of it is.
			fn factor(&self) -> f64 {
				match self {
					$(Self::$kind => $factor,)+
					Self::Other(_) => 1.0,
				}
			}

			/// Reads a unit as people write it: `lbs`, `Hours`, `pages`.
			pub fn parse(text: &str) -> Self {
				let text = text.trim();
				let lower = text.to_lowercase();
				$(
					if lower == $symbol.to_lowercase() $(|| lower == $alias)* {
						return Self::$kind;
					}
				)+
				Self::Other(text.to_owned())
			}
		}
	};
}

units! {
	Kilogram Mass "kg" 1000.0 ["kgs", "kilo", "kilos", "kilogram", "kilograms"];
	Pound Mass "lb" 453.592_37 ["lbs", "pound", "pounds"];
	Stone Mass "st" 6_350.293_18 ["stone", "stones"];
	Gram Mass "g" 1.0 ["gram", "grams"];
	Milligram Mass "mg" 1e-3 ["milligram", "milligrams"];
	Microgram Mass "µg" 1e-6 ["ug", "mcg", "μg", "microgram", "micrograms"];
	Ounce Mass "oz" 28.349_523_125 ["ounce", "ounces"];
	Minute Duration "min" 60.0 ["mins", "minute", "minutes"];
	Hour Duration "h" 3600.0 ["hr", "hrs", "hour", "hours"];
	Second Duration "s" 1.0 ["sec", "secs", "second", "seconds"];
	Kilocalorie Energy "Cal" 1.0 ["kcal", "kilocalorie", "kilocalories", "cals", "calorie", "calories"];
	Kilojoule Energy "kJ" 0.239_005_736_137_667_3 ["kilojoule", "kilojoules"];
	Milliliter Volume "ml" 1.0 ["milliliter", "milliliters", "millilitre", "millilitres"];
	Liter Volume "L" 1000.0 ["liter", "liters", "litre", "litres"];
	FluidOunce Volume "fl oz" 29.573_529_562_5 ["floz", "fl. oz", "fluid ounce", "fluid ounces"];
	Centimeter Length "cm" 1.0 ["centimeter", "centimeters", "centimetre", "centimetres"];
	Inch Length "in" 2.54 ["inch", "inches"];
	Foot Length "ft" 30.48 ["foot", "feet"];
	Meter Length "m" 100.0 ["meter", "meters", "metre", "metres"];
	Kilometer Length "km" 100_000.0 ["kms", "kilometer", "kilometers", "kilometre", "kilometres"];
	Mile Length "mi" 160_934.4 ["mile", "miles"];
	Percent Ratio "%" 1.0 ["percent", "per cent"];
	BeatsPerMinute HeartRate "bpm" 1.0 ["beats per minute"];
	MillimeterOfMercury Pressure "mmHg" 1.0 [];
}

impl From<String> for Unit {
	fn from(text: String) -> Self {
		Self::parse(&text)
	}
}

impl From<Unit> for String {
	fn from(unit: Unit) -> Self {
		unit.symbol().to_owned()
	}
}

impl Default for Unit {
	/// A plain number.
	fn default() -> Self {
		Self::Other(String::new())
	}
}

impl fmt::Display for Unit {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.symbol())
	}
}

impl Unit {
	pub fn converts_to(&self, other: &Self) -> bool {
		self == other
			|| (self.dimension() == other.dimension() && self.dimension() != Dimension::Count)
	}

	/// `value` of this unit in `other`, unless they measure different things.
	pub fn convert(&self, value: f64, other: &Self) -> Option<f64> {
		if self == other {
			return Some(value);
		}
		self.converts_to(other)
			.then(|| value * self.factor() / other.factor())
	}

	/// The units that can be chosen for something kept in this one, itself
	/// first.
	pub fn alternatives(&self) -> Vec<Self> {
		let mut units = vec![self.clone()];
		units.extend(
			Self::KNOWN
				.iter()
				.filter(|unit| *unit != self && self.converts_to(unit))
				.cloned(),
		);
		units
	}

	/// The number alone, with as many decimals as say something: `1,850`,
	/// `72.4`, `0.35`.
	pub fn number(&self, value: f64) -> String {
		let size = value.abs();
		let decimals = if size >= 1000.0 || (size - size.round()).abs() < 5e-4 {
			0
		} else if size >= 10.0 {
			1
		} else {
			2
		};
		grouped(value, decimals)
	}

	/// The number with its unit: `199.4 lb`, `2h 5m`, `37%`.
	pub fn show(&self, value: f64) -> String {
		match self {
			Self::Minute | Self::Hour => {
				let minutes = if *self == Self::Hour {
					value * 60.0
				} else {
					value
				};
				duration(minutes)
			}
			Self::Percent => format!("{}%", self.number(value)),
			Self::Other(text) if text.is_empty() => self.number(value),
			_ => format!("{} {}", self.number(value), self.symbol()),
		}
	}

	/// A difference, with its sign: `+1.2 kg`, `−15m`.
	pub fn show_change(&self, change: f64) -> String {
		let sign = if change > 0.0 {
			"+"
		} else if change < 0.0 {
			"−"
		} else {
			""
		};
		format!("{sign}{}", self.show(change.abs()))
	}
}

/// Minutes in words: `45 min`, `2h`, `2h 5m`. Under a minute, in seconds.
fn duration(minutes: f64) -> String {
	let sign = if minutes < 0.0 { "−" } else { "" };
	let minutes = minutes.abs();
	if minutes > 0.0 && minutes < 1.0 {
		return format!("{sign}{:.0} s", (minutes * 60.0).max(1.0));
	}
	let whole = minutes.round() as i64;
	let (hours, rest) = (whole / 60, whole % 60);
	match (hours, rest) {
		(0, rest) => format!("{sign}{rest} min"),
		(hours, 0) => format!("{sign}{hours}h"),
		(hours, rest) => format!("{sign}{hours}h {rest}m"),
	}
}

/// A number with thousands set apart and without trailing zeros.
fn grouped(value: f64, decimals: usize) -> String {
	let text = format!("{:.decimals$}", value.abs());
	let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
	let mut out = String::new();
	for (index, digit) in whole.chars().enumerate() {
		if index > 0 && (whole.len() - index) % 3 == 0 {
			out.push(',');
		}
		out.push(digit);
	}
	let fraction = fraction.trim_end_matches('0');
	if !fraction.is_empty() {
		out.push('.');
		out.push_str(fraction);
	}
	if value < 0.0 && out.chars().any(|c| c.is_ascii_digit() && c != '0') {
		out.insert(0, '−');
	}
	out
}

/// Reads a number someone typed, with a comma or a point for its decimals and
/// commas between its thousands.
pub fn parse_number(text: &str) -> Option<f64> {
	let text = text.trim().replace(['\u{a0}', ' '], "");
	let text = match (text.matches(',').count(), text.contains('.')) {
		(0, _) => text,
		// `1,850` is a thousand; `72,5` is not.
		(1, false) if text.rsplit(',').next().is_none_or(|tail| tail.len() != 3) => {
			text.replace(',', ".")
		}
		_ => text.replace(',', ""),
	};
	text.replace('−', "-")
		.parse::<f64>()
		.ok()
		.filter(|value| value.is_finite())
}

/// Whether two numbers are the same as far as anyone measuring could tell.
/// Values are kept in base units, and 200 lb there and back is not always
/// quite 200.
pub(crate) fn close(a: f64, b: f64) -> bool {
	(a - b).abs() <= 1e-6_f64.max(b.abs() * 5e-6)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn units_convert_within_their_dimension_only() {
		let kg = Unit::Pound.convert(200.0, &Unit::Kilogram).unwrap();
		assert!((kg - 90.718_474).abs() < 1e-9);
		assert!(close(
			Unit::Kilogram.convert(kg, &Unit::Pound).unwrap(),
			200.0
		));
		assert_eq!(Unit::Hour.convert(1.5, &Unit::Minute), Some(90.0));
		assert_eq!(Unit::Gram.convert(1.0, &Unit::Minute), None);
		let pages = Unit::parse("pages");
		assert_eq!(pages.convert(3.0, &pages), Some(3.0));
		assert_eq!(pages.convert(3.0, &Unit::parse("chapters")), None);
	}

	#[test]
	fn units_are_read_as_people_write_them_and_round_trip() {
		assert_eq!(Unit::parse(" LBS "), Unit::Pound);
		assert_eq!(Unit::parse("mcg"), Unit::Microgram);
		// What was saved before it was called "Cal".
		assert_eq!(Unit::parse("kcal"), Unit::Kilocalorie);
		assert_eq!(Unit::parse("µg"), Unit::Microgram);
		for unit in Unit::KNOWN.iter().cloned().chain([Unit::parse("pages")]) {
			let json = serde_json::to_string(&unit).unwrap();
			assert_eq!(serde_json::from_str::<Unit>(&json).unwrap(), unit);
		}
	}

	#[test]
	fn values_are_shown_with_the_decimals_that_matter() {
		assert_eq!(Unit::Pound.show(199.43), "199.4 lb");
		assert_eq!(Unit::Pound.show(200.000_000_1), "200 lb");
		assert_eq!(Unit::Kilocalorie.show(1850.4), "1,850 Cal");
		assert_eq!(Unit::Minute.show(125.0), "2h 5m");
		assert_eq!(Unit::Minute.show(0.0), "0 min");
		assert_eq!(Unit::Minute.show(0.5), "30 s");
		assert_eq!(Unit::Hour.show(7.75), "7h 45m");
		assert_eq!(Unit::Percent.show(37.0), "37%");
		assert_eq!(Unit::default().show(3.0), "3");
		assert_eq!(Unit::Kilogram.show_change(-1.25), "−1.25 kg");
		assert_eq!(Unit::Kilogram.show_change(0.0), "0 kg");
	}

	#[test]
	fn typed_numbers_allow_either_decimal_mark() {
		assert_eq!(parse_number("72,5"), Some(72.5));
		assert_eq!(parse_number("1,850"), Some(1850.0));
		assert_eq!(parse_number("1,850.5"), Some(1850.5));
		assert_eq!(parse_number(" 0 "), Some(0.0));
		assert_eq!(parse_number("-2"), Some(-2.0));
		assert_eq!(parse_number("lots"), None);
		assert_eq!(parse_number("inf"), None);
	}
}

//! One photo of something to eat, whatever it shows: a barcode, a table of
//! nutrition facts, or the food itself.
//!
//! The barcode is looked for on this device ([`scan`]). When the product it
//! names has its values, that is the answer, and the photo goes nowhere. If
//! not, the image model looks at the photo once, for a label or for foods
//! ([`super::reader::from_picture`]), and [`choose`] puts the two together.

use super::item::Food;
use super::nutrients::Nutrient;
use super::parser::Parsed;
use super::reader::Seen;
use super::search::{self, Sources};
use super::{Store, barcode};

/// What a photo's barcode says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scan {
	pub code: Option<String>,
	pub product: Option<Food>,
	/// Why the product could not be looked up.
	pub problem: Option<String>,
}

impl Scan {
	/// Whether nothing more has to be read: the product is known, with its
	/// energy and macros.
	pub fn is_enough(&self) -> bool {
		self.product.as_ref().is_some_and(|product| {
			product.per_100.kcal.is_some()
				&& Nutrient::MACROS
					.iter()
					.all(|one| product.per_100.get(*one).is_some())
		})
	}
}

/// Reads the barcode in a photo, if there is one, and looks it up.
pub fn scan(store: &Store, sources: &Sources, bytes: &[u8]) -> Result<Scan, String> {
	let Some(code) = barcode::read(bytes)? else {
		return Ok(Scan::default());
	};
	let (product, problem) = match search::by_barcode(store, sources, &code) {
		Ok(product) => (product, None),
		Err(problem) => (None, Some(problem)),
	};
	Ok(Scan {
		code: Some(code),
		product,
		problem,
	})
}

/// What a photo turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
	/// A product from a database.
	Product(Food),
	/// A food with its values from the label, to check before it is kept.
	Label(Food),
	/// What the photo looks like.
	Foods(Parsed),
	/// A barcode that nothing is known about.
	Unknown(String),
	Nothing,
}

/// The most certain answer: the product, then the label, and a guess only
/// without either. A label fills in what the product's record leaves out.
pub fn choose(scan: Scan, seen: Seen) -> Answer {
	match (scan.product, seen.label, scan.code) {
		(Some(mut product), label, _) => {
			// Values for 100 ml do not fit a product measured in grams.
			if let Some(label) = label.filter(|label| label.liquid == product.liquid) {
				for nutrient in Nutrient::ALL {
					if product.per_100.get(*nutrient).is_none() {
						product.per_100.set(*nutrient, label.per_100.get(*nutrient));
					}
				}
				if product.serving_amount().is_none() {
					product.serving = label.serving;
					product.serving_label = label.serving_label;
				}
			}
			Answer::Product(product)
		}
		(None, Some(label), code) => Answer::Label(Food {
			code: code.unwrap_or_default(),
			..label
		}),
		(None, None, _) if !seen.foods.mentions.is_empty() => Answer::Foods(seen.foods),
		(None, None, Some(code)) => Answer::Unknown(code),
		(None, None, None) => Answer::Nothing,
	}
}

#[cfg(test)]
mod tests {
	use super::super::nutrients::Nutrients;
	use super::super::parser;
	use super::*;

	const CODE: &str = "7394376616228";

	fn food(name: &str, kcal: Option<f64>, fat: Option<f64>) -> Food {
		Food {
			name: name.into(),
			per_100: Nutrients {
				kcal,
				fat,
				..Nutrients::default()
			},
			..Food::default()
		}
	}

	fn scanned(product: Option<Food>) -> Scan {
		Scan {
			code: Some(CODE.into()),
			product,
			problem: None,
		}
	}

	#[test]
	fn a_product_comes_first_and_the_label_fills_its_gaps() {
		let label = Food {
			serving: Some(25.0),
			..food("", Some(999.0), Some(12.0))
		};
		let seen = Seen {
			label: Some(label),
			foods: parser::parse("2 eggs"),
			problem: None,
		};
		let scan = scanned(Some(food("Oat drink", Some(46.0), None)));
		assert!(!scan.is_enough());
		let Answer::Product(product) = choose(scan, seen) else {
			panic!("not the product");
		};
		assert_eq!(product.name, "Oat drink");
		assert_eq!(product.per_100.kcal, Some(46.0));
		assert_eq!(product.per_100.fat, Some(12.0));
		assert_eq!(product.serving, Some(25.0));
	}

	#[test]
	fn a_label_keeps_the_barcode_of_a_product_nobody_knows() {
		let seen = Seen {
			label: Some(food("Biscuits", Some(480.0), None)),
			..Seen::default()
		};
		let Answer::Label(label) = choose(scanned(None), seen.clone()) else {
			panic!("not the label");
		};
		assert_eq!(
			(label.code.as_str(), label.name.as_str()),
			(CODE, "Biscuits")
		);
		let Answer::Label(label) = choose(Scan::default(), seen) else {
			panic!("not the label");
		};
		assert_eq!(label.code, "");
	}

	#[test]
	fn a_guess_is_made_only_without_a_product_and_a_label() {
		let foods = parser::parse("2 eggs");
		let seen = Seen {
			foods: foods.clone(),
			..Seen::default()
		};
		assert_eq!(
			choose(Scan::default(), seen.clone()),
			Answer::Foods(foods.clone())
		);
		assert_eq!(choose(scanned(None), seen), Answer::Foods(foods));
		assert_eq!(
			choose(scanned(None), Seen::default()),
			Answer::Unknown(CODE.into())
		);
		assert_eq!(choose(Scan::default(), Seen::default()), Answer::Nothing);
	}
}

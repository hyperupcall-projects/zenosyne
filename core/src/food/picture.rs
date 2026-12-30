//! A photo of a package: its barcode or QR code, or its nutrition facts.
//!
//! All of it is read on this device, and the photo goes nowhere unless the
//! person shares it ([`super::contribute`]). The code comes
//! first ([`scan`]). When the product it names has its values, that is the
//! answer. If not, the printed text is read for nutrition facts
//! ([`read_label`]), and [`choose`] puts the two together.
//!
//! A photo of the food itself is something else, which only an image model can
//! read. It is sent to one only when the person asks for that
//! ([`super::reader::from_picture`]).

use super::item::Food;
use super::nutrients::Nutrient;
use super::search::{self, Sources};
use super::{Store, barcode, label};
use crate::ocr;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::io::Cursor;

const MAX_PIXELS: u64 = 120_000_000;

/// The picture in a JPEG, PNG or WebP file, upright.
pub(super) fn opened(bytes: &[u8]) -> Result<DynamicImage, String> {
	let unreadable = |error: image::ImageError| {
		log::warn!("could not open a photo: {error}");
		"This picture could not be opened. Try another.".to_owned()
	};
	let mut decoder = ImageReader::new(Cursor::new(bytes))
		.with_guessed_format()
		.map_err(|error| error.to_string())?
		.into_decoder()
		.map_err(unreadable)?;
	let (width, height) = decoder.dimensions();
	if u64::from(width) * u64::from(height) > MAX_PIXELS {
		return Err("This picture is too large.".into());
	}
	let orientation = decoder.orientation().map_err(unreadable)?;
	let mut picture = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
	picture.apply_orientation(orientation);
	Ok(picture)
}

/// What a photo's barcode or QR code says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scan {
	pub code: Option<String>,
	pub product: Option<Food>,
	/// Why the product could not be looked up.
	pub problem: Option<String>,
	/// There is a QR code, but it names no product.
	pub other_code: bool,
}

impl Scan {
	/// Whether nothing more has to be read: the product is known, with its
	/// energy and macros.
	pub fn is_enough(&self) -> bool {
		self.product
			.as_ref()
			.is_some_and(|product| product.per_100.has_facts())
	}
}

/// Reads the code in a photo, if there is one, and looks its product up.
pub fn scan(store: &Store, sources: &Sources, bytes: &[u8]) -> Result<Scan, String> {
	let found = barcode::read(bytes)?;
	let Some(code) = found.product else {
		return Ok(Scan {
			other_code: found.other_code,
			..Scan::default()
		});
	};
	Ok(known(store, sources, code))
}

/// The product with a code that was read before, looked up as in [`scan`].
pub fn known(store: &Store, sources: &Sources, code: String) -> Scan {
	let (product, problem) = match search::by_barcode(store, sources, &code) {
		Ok(product) => (product, None),
		Err(problem) => (None, Some(problem)),
	};
	Scan {
		code: Some(code),
		product,
		problem,
		other_code: false,
	}
}

/// Finds nutrition facts in front of the camera, without reading their values.
pub struct FactsFinder(ocr::Glancer);

impl FactsFinder {
	/// Loads the models, which takes a moment.
	pub fn new(models: ocr::Models) -> Result<Self, String> {
		ocr::Glancer::new(models).map(Self)
	}

	/// Where they are in a picture.
	pub fn find(&mut self, bytes: &[u8]) -> Result<Option<barcode::Corners>, String> {
		let picture = opened(bytes)?.into_rgb8();
		let (lines, (width, height)) = self.0.read(&picture, label::LEAST_NAMES)?;
		Ok(label::outline(&lines).map(|corners| {
			corners.map(|(x, y)| {
				(
					(x / width as f32).clamp(0.0, 1.0),
					(y / height as f32).clamp(0.0, 1.0),
				)
			})
		}))
	}
}

/// The food whose nutrition facts are in a photo, or `None` when it shows none.
pub fn read_label(bytes: &[u8], models: ocr::Models) -> Result<Option<Food>, String> {
	let picture = opened(bytes)?.into_rgb8();
	label::read_lines(&ocr::read(&picture, models)?)
}

/// What a photo of a package turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
	/// A product from a database.
	Product(Food),
	/// A food with its values from the label, to check before it is kept.
	Label(Food),
	/// A barcode that nothing is known about.
	Unknown(String),
	Nothing,
}

/// The most certain answer: the product, and then the label. A label fills in
/// what the product's record leaves out.
pub fn choose(scan: Scan, label: Option<Food>) -> Answer {
	match (scan.product, label, scan.code) {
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
		(None, None, Some(code)) => Answer::Unknown(code),
		(None, None, None) => Answer::Nothing,
	}
}

#[cfg(test)]
mod tests {
	use super::super::nutrients::Nutrients;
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
			..Scan::default()
		}
	}

	#[test]
	fn a_product_comes_first_and_the_label_fills_its_gaps() {
		let label = Food {
			serving: Some(25.0),
			..food("", Some(999.0), Some(12.0))
		};
		let scan = scanned(Some(food("Oat drink", Some(46.0), None)));
		assert!(!scan.is_enough());
		let Answer::Product(product) = choose(scan, Some(label)) else {
			panic!("not the product");
		};
		assert_eq!(product.name, "Oat drink");
		assert_eq!(product.per_100.kcal, Some(46.0));
		assert_eq!(product.per_100.fat, Some(12.0));
		assert_eq!(product.serving, Some(25.0));
	}

	#[test]
	fn a_label_keeps_the_barcode_of_a_product_nobody_knows() {
		let label = Some(food("Biscuits", Some(480.0), None));
		let Answer::Label(label) = choose(scanned(None), label.clone()) else {
			panic!("not the label");
		};
		assert_eq!(
			(label.code.as_str(), label.name.as_str()),
			(CODE, "Biscuits")
		);
		let Answer::Label(label) = choose(Scan::default(), Some(label)) else {
			panic!("not the label");
		};
		assert_eq!(label.code, "");
	}

	#[test]
	fn without_values_only_the_code_is_left() {
		assert_eq!(choose(scanned(None), None), Answer::Unknown(CODE.into()));
		assert_eq!(choose(Scan::default(), None), Answer::Nothing);
	}

	#[test]
	fn what_is_no_picture_is_an_error() {
		assert!(opened(b"not a picture").is_err());
	}
}

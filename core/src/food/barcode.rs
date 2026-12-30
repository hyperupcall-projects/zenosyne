// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// `is_valid` is translated from OpenNutriTracker (see `super`):
// `barcode_validator.dart`.

//! The product's number in a photo of its barcode or QR code, read on this
//! device.
//!
//! In the Android app ML Kit looks for them, with the model that comes in the
//! app, so without Google Play services. It is only made for Android and iOS,
//! so elsewhere `rxing` does.

#[cfg(not(target_os = "android"))]
use std::collections::HashSet;

/// What the codes in a photo say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
	/// The number of the product.
	pub product: Option<String>,
	/// There is a QR code, but without such a number: an advertisement.
	pub other_code: bool,
}

/// Where something is in a picture: its corners in order around it, as shares
/// of the picture's width and height.
pub type Corners = [(f32, f32); 4];

/// A code in front of the camera.
#[derive(Debug, Clone, PartialEq)]
pub struct Sight {
	/// A QR code or a Data Matrix, and not a barcode.
	pub is_square: bool,
	/// The number of the product, if it says.
	pub product: Option<String>,
	/// Unknown where `rxing` looks for them, which no camera does.
	pub corners: Option<Corners>,
}

/// The most certain number: that of a barcode, and else of a QR code.
fn chosen(codes: &[Code]) -> Found {
	let number = |qr: bool| {
		codes
			.iter()
			.filter(|code| code.is_square == qr)
			.find_map(|code| product_number(&code.text))
	};
	let product = number(false).or_else(|| number(true));
	Found {
		other_code: product.is_none() && codes.iter().any(|code| code.is_square),
		product,
	}
}

/// One code in a photo.
#[derive(Debug, Clone, PartialEq)]
struct Code {
	/// A QR code or a Data Matrix, which can hold any text.
	is_square: bool,
	text: String,
	corners: Option<Corners>,
}

/// The number of a product in what a code holds. Codes on packages have it by
/// itself, as `(01)` with 14 digits, or in a link such as
/// `https://id.gs1.org/01/07394376616228` (GS1 Digital Link).
fn product_number(text: &str) -> Option<String> {
	let text = text.trim();
	let digits = |text: &str| -> String { text.chars().take_while(char::is_ascii_digit).collect() };
	let whole = |digits: String| is_valid(&digits).then_some(digits);
	if text.bytes().all(|byte| byte.is_ascii_digit()) && text.len() <= 14 {
		return whole(shortened(text));
	}
	if let Some((_, address)) = text.split_once("://") {
		let path = address.split(['?', '#']).next()?;
		let (_, after) = path
			.split_once("/01/")
			.or_else(|| path.split_once("/gtin/"))?;
		return whole(shortened(&digits(after)));
	}
	// A group separator may come first.
	let text = text.trim_start_matches(|one: char| one.is_control());
	let after = text
		.strip_prefix("(01)")
		.or_else(|| text.strip_prefix("01"))?;
	let number = digits(after.get(..14)?);
	(number.len() == 14).then(|| whole(shortened(&number)))?
}

/// 14 digits have zeros before a number that is shorter on the barcode.
fn shortened(digits: &str) -> String {
	let mut digits = digits;
	while digits.len() == 14 && digits.starts_with('0') {
		digits = &digits[1..];
	}
	digits.to_owned()
}

/// Whether `code` can be a product's number: 8 to 14 digits, and for the 13
/// of an EAN, the check digit fits.
pub fn is_valid(code: &str) -> bool {
	if !(8..=14).contains(&code.len()) || !code.bytes().all(|byte| byte.is_ascii_digit()) {
		return false;
	}
	if code.len() != 13 {
		return true;
	}
	let digits: Vec<u32> = code.bytes().map(|byte| u32::from(byte - b'0')).collect();
	let sum: u32 = digits[..12]
		.iter()
		.enumerate()
		.map(|(index, digit)| if index % 2 == 0 { *digit } else { 3 * digit })
		.sum();
	(10 - sum % 10) % 10 == digits[12]
}

/// The codes in a JPEG, PNG or WebP picture.
pub fn read(bytes: &[u8]) -> Result<Found, String> {
	Ok(chosen(&codes(bytes, true)?))
}

/// All codes in one of many looks through a camera, the most certain number
/// first. It is quicker, but misses a code that is far away, which will be held
/// closer.
pub fn glance(bytes: &[u8]) -> Result<Vec<Sight>, String> {
	Ok(sights(codes(bytes, false)?))
}

fn sights(codes: Vec<Code>) -> Vec<Sight> {
	let mut sights: Vec<Sight> = codes
		.into_iter()
		.map(|code| Sight {
			is_square: code.is_square,
			product: product_number(&code.text),
			corners: code.corners,
		})
		.collect();
	sights.sort_by_key(|sight| (sight.product.is_none(), sight.is_square));
	sights
}

/// What `Barcodes.kt` found.
#[cfg(any(target_os = "android", test))]
fn answered(answer: &serde_json::Value) -> Vec<Code> {
	let corners = |code: &serde_json::Value| {
		let corners: Vec<(f32, f32)> = serde_json::from_value(code["corners"].clone()).ok()?;
		corners.try_into().ok()
	};
	answer["codes"]
		.as_array()
		.into_iter()
		.flatten()
		.filter_map(|code| {
			Some(Code {
				is_square: code["square"].as_bool()?,
				text: code["text"].as_str().map(str::to_owned)?,
				corners: corners(code),
			})
		})
		.collect()
}

#[cfg(target_os = "android")]
fn codes(bytes: &[u8], thorough: bool) -> Result<Vec<Code>, String> {
	let answer = crate::android::run_with(
		"dev.kofler.zenosyne.food.Barcodes",
		&serde_json::json!({ "thorough": thorough }),
		bytes,
		"barcodes",
	)
	.map_err(|error| error.to_string())?;
	Ok(answered(&answer))
}

#[cfg(not(target_os = "android"))]
fn codes(bytes: &[u8], thorough: bool) -> Result<Vec<Code>, String> {
	/// The longest sides tried. A large photo is mostly noise between the bars;
	/// a barcode far away needs more of it.
	const SIDES: [u32; 3] = [1000, 1800, 600];
	let picture = super::picture::opened(bytes)?;
	let longest = picture.width().max(picture.height());
	let mut tried = HashSet::new();
	let mut square = None;
	let sides = if thorough { &SIDES[..] } else { &SIDES[..1] };
	for side in sides.iter().map(|side| *side.min(&longest)) {
		if !tried.insert(side) {
			continue;
		}
		let scaled = if side < longest {
			picture.resize(side, side, image::imageops::FilterType::Triangle)
		} else {
			picture.clone()
		};
		if let Some(code) = decoded(&scaled, false).or_else(|| decoded(&scaled.rotate90(), false)) {
			return Ok(vec![code]);
		}
		square = square.or_else(|| decoded(&scaled, true));
	}
	Ok(square.into_iter().collect())
}

#[cfg(not(target_os = "android"))]
fn decoded(picture: &image::DynamicImage, is_square: bool) -> Option<Code> {
	use rxing::common::HybridBinarizer;
	use rxing::{
		BarcodeFormat, BinaryBitmap, DecodeHints, Luma8LuminanceSource, MultiFormatReader, Reader,
	};
	let gray = picture.to_luma8();
	let (width, height) = gray.dimensions();
	let formats: &[BarcodeFormat] = if is_square {
		&[BarcodeFormat::QR_CODE]
	} else {
		&[
			BarcodeFormat::EAN_13,
			BarcodeFormat::EAN_8,
			BarcodeFormat::UPC_A,
			BarcodeFormat::UPC_E,
		]
	};
	let hints = DecodeHints {
		TryHarder: Some(true),
		PossibleFormats: Some(formats.iter().copied().collect()),
		..Default::default()
	};
	let source = Luma8LuminanceSource::new(gray.into_raw(), width, height).ok()?;
	let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
	let found = MultiFormatReader::default()
		.decode_with_hints(&mut bitmap, &hints)
		.ok()?;
	let text = found.getText().to_owned();
	// Bars are sometimes seen where there are none.
	(is_square || is_valid(&text)).then_some(Code {
		is_square,
		text,
		corners: None,
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use image::{DynamicImage, GrayImage, ImageFormat, Luma};
	use std::io::Cursor;

	const LEFT: [&str; 10] = [
		"0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011",
		"0110111", "0001011",
	];
	/// Which of the first six digits use the mirrored set, by first digit.
	const PARITY: [&str; 10] = [
		"LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL",
		"LGGLGL",
	];

	/// Draws an EAN-13 the way a printer would.
	fn drawn(code: &str) -> DynamicImage {
		let digits: Vec<usize> = code.bytes().map(|byte| usize::from(byte - b'0')).collect();
		let flip = |bits: &str| -> String {
			bits.chars()
				.map(|bit| if bit == '0' { '1' } else { '0' })
				.collect()
		};
		let mut bars = "101".to_owned();
		for (digit, parity) in digits[1..7].iter().zip(PARITY[digits[0]].chars()) {
			let left = LEFT[*digit];
			if parity == 'L' {
				bars.push_str(left);
			} else {
				bars.extend(flip(left).chars().rev());
			}
		}
		bars.push_str("01010");
		for digit in &digits[7..] {
			bars.push_str(&flip(LEFT[*digit]));
		}
		bars.push_str("101");
		let (bar, quiet) = (4, 60);
		let width = bars.len() as u32 * bar + 2 * quiet;
		let bars: Vec<bool> = bars.chars().map(|bit| bit == '1').collect();
		DynamicImage::ImageLuma8(GrayImage::from_fn(width, 300, |x, y| {
			let inside = (40..260).contains(&y);
			let dark = x
				.checked_sub(quiet)
				.and_then(|x| bars.get((x / bar) as usize))
				.is_some_and(|dark| *dark);
			Luma([if inside && dark { 20 } else { 240 }])
		}))
	}
	fn encoded(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
		let mut bytes = Cursor::new(Vec::new());
		picture.write_to(&mut bytes, format).unwrap();
		bytes.into_inner()
	}

	#[test]
	fn a_barcode_is_read_upright_and_on_its_side() {
		let picture = drawn("7394376616228");
		for picture in [picture.clone(), picture.rotate90()] {
			assert_eq!(
				read(&encoded(&picture, ImageFormat::Jpeg)).unwrap(),
				Found {
					product: Some("7394376616228".into()),
					other_code: false,
				}
			);
		}
	}

	#[test]
	fn a_glance_reads_a_code_held_close() {
		let picture = encoded(&drawn("7394376616228"), ImageFormat::Jpeg);
		let seen = glance(&picture).unwrap();
		assert_eq!(seen[0].product, read(&picture).unwrap().product);
		assert!(seen[0].product.is_some() && !seen[0].is_square);
	}

	#[test]
	fn every_code_in_view_has_its_place() {
		let place = serde_json::json!([[0.1, 0.2], [0.5, 0.2], [0.5, 0.4], [0.1, 0.4]]);
		let codes = answered(&serde_json::json!({"codes": [
			{"square": true, "text": "https://example.com/win", "corners": place},
			{"square": true, "text": "(01)07394376616228", "corners": [[0.1, 0.2]]},
			{"square": false, "text": "7394376616228", "corners": place},
		]}));
		let seen = sights(codes);
		let kinds: Vec<_> = seen
			.iter()
			.map(|sight| (sight.is_square, sight.product.is_some()))
			.collect();
		assert_eq!(kinds, [(false, true), (true, true), (true, false)]);
		assert_eq!(seen[0].corners.unwrap()[2], (0.5, 0.4));
		assert_eq!(seen[1].corners, None, "it has no four corners");
	}

	#[test]
	fn a_photo_without_one_says_so() {
		let blank = DynamicImage::ImageLuma8(GrayImage::from_pixel(200, 100, Luma([200])));
		assert_eq!(
			read(&encoded(&blank, ImageFormat::Png)).unwrap(),
			Found::default()
		);
		assert!(read(b"not a picture").is_err());
	}

	/// Draws a QR code.
	fn squares(text: &str) -> DynamicImage {
		use rxing::{BarcodeFormat, EncodeHints, Writer, qrcode::QRCodeWriter};
		let code = QRCodeWriter
			.encode_with_hints(
				text,
				&BarcodeFormat::QR_CODE,
				400,
				400,
				&EncodeHints::default(),
			)
			.unwrap();
		DynamicImage::ImageLuma8(GrayImage::from_fn(400, 400, |x, y| {
			Luma([if code.get(x, y) { 20 } else { 240 }])
		}))
	}

	#[test]
	fn a_qr_code_gives_its_products_number_or_is_something_else() {
		let read = |text| read(&encoded(&squares(text), ImageFormat::Png)).unwrap();
		assert_eq!(
			read("https://id.gs1.org/01/07394376616228?17=271231"),
			Found {
				product: Some("7394376616228".into()),
				other_code: false,
			}
		);
		assert_eq!(
			read("https://example.com/win"),
			Found {
				product: None,
				other_code: true,
			}
		);
	}

	#[test]
	fn a_number_is_found_in_every_form_a_code_has_it_in() {
		for text in [
			"7394376616228",
			"07394376616228",
			"(01)07394376616228(17)271231",
			"\u{1d}010739437661622817271231",
			"https://brand.example/01/07394376616228/10/AB1",
			"https://brand.example/gtin/7394376616228",
		] {
			assert_eq!(
				product_number(text).as_deref(),
				Some("7394376616228"),
				"{text:?}"
			);
		}
		for text in [
			"",
			"7394376616229",
			"https://example.com/2024/01/news",
			"https://example.com/?id=7394376616228",
			"01 is not a number",
			"01é",
			"WIFI:S:cafe;;",
		] {
			assert_eq!(product_number(text), None, "{text:?}");
		}
	}

	#[test]
	fn a_barcode_goes_before_a_qr_code() {
		let code = |is_square, text: &str| Code {
			is_square,
			text: text.into(),
			corners: None,
		};
		let found = chosen(&[
			code(true, "https://a.example/01/00012345678905"),
			code(false, "7394376616228"),
		]);
		assert_eq!(found.product.as_deref(), Some("7394376616228"));
	}

	#[test]
	fn numbers_are_checked_before_they_are_looked_up() {
		assert!(is_valid("7394376616228"));
		assert!(!is_valid("7394376616229"));
		assert!(is_valid("12345670"));
		for code in ["", "1234567", "123456789012345", "12345abc"] {
			assert!(!is_valid(code), "{code}");
		}
	}
}

// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// `is_valid` is translated from OpenNutriTracker (see `super`):
// `barcode_validator.dart`.

//! The number under a product's barcode, read from a photo on this device.

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader};
use rxing::common::HybridBinarizer;
use rxing::{
	BarcodeFormat, BinaryBitmap, DecodeHints, Luma8LuminanceSource, MultiFormatReader, Reader,
};
use std::collections::HashSet;
use std::io::Cursor;

/// The longest sides tried. A large photo is mostly noise between the bars; a
/// barcode far away needs more of it.
const SIDES: [u32; 3] = [1000, 1800, 600];
const MAX_PIXELS: u64 = 120_000_000;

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

/// The barcode in a JPEG, PNG or WebP picture, or `None` when there is none
/// to be found.
pub fn read(bytes: &[u8]) -> Result<Option<String>, String> {
	let unreadable = |error: image::ImageError| {
		log::warn!("could not open a photo of a barcode: {error}");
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
	let longest = picture.width().max(picture.height());
	let mut tried = HashSet::new();
	for side in SIDES.map(|side| side.min(longest)) {
		if !tried.insert(side) {
			continue;
		}
		let scaled = if side < longest {
			picture.resize(side, side, FilterType::Triangle)
		} else {
			picture.clone()
		};
		if let Some(code) = decode(&scaled).or_else(|| decode(&scaled.rotate90())) {
			return Ok(Some(code));
		}
	}
	Ok(None)
}

fn decode(picture: &DynamicImage) -> Option<String> {
	let gray = picture.to_luma8();
	let (width, height) = gray.dimensions();
	let hints = DecodeHints {
		TryHarder: Some(true),
		PossibleFormats: Some(HashSet::from([
			BarcodeFormat::EAN_13,
			BarcodeFormat::EAN_8,
			BarcodeFormat::UPC_A,
			BarcodeFormat::UPC_E,
		])),
		..Default::default()
	};
	let source = Luma8LuminanceSource::new(gray.into_raw(), width, height).ok()?;
	let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
	let found = MultiFormatReader::default()
		.decode_with_hints(&mut bitmap, &hints)
		.ok()?;
	let code = found.getText().to_owned();
	is_valid(&code).then_some(code)
}

#[cfg(test)]
mod tests {
	use super::*;
	use image::{GrayImage, ImageFormat, Luma};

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
				Some("7394376616228".into())
			);
		}
	}

	#[test]
	fn a_photo_without_one_says_so() {
		let blank = DynamicImage::ImageLuma8(GrayImage::from_pixel(200, 100, Luma([200])));
		assert_eq!(read(&encoded(&blank, ImageFormat::Png)).unwrap(), None);
		assert!(read(b"not a picture").is_err());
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

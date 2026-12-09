//! The typeface both apps write in, and measuring text set in it.
//!
//! Zenosyne Sans is Noto Sans (SIL Open Font License, `assets/fonts/OFL.txt`)
//! at its normal width, with weights 300 to 700, trimmed to Latin, Greek and
//! Cyrillic and renamed so it never mixes with an installed Noto Sans.
//! `scripts/build-fonts.py` makes it from Google's release.
//! Zenosyne Sans Mono is made the same way from Noto Sans Mono under the
//! same license.
//!
//! Shipping the font is what lets a layout be worked out before anything is
//! drawn: the webview and the desktop draw these exact outlines, so a width
//! measured here is the width they draw. Text the font has no letters for,
//! such as Japanese or emoji, is drawn in whatever the system falls back to,
//! so it is counted at the width those scripts almost always take, rounded up.

use std::cell::RefCell;

use rustybuzz::{Face, UnicodeBuffer, Variation, ttf_parser::Tag};
use unicode_width::UnicodeWidthChar;

/// The family name the font is installed under.
pub const FAMILY: &str = "Zenosyne Sans";

/// The upright font, every weight in one variable font.
pub static SANS: &[u8] = include_bytes!("../assets/fonts/ZenosyneSans.ttf");

/// The italic font, every weight in one variable font.
pub static SANS_ITALIC: &[u8] = include_bytes!("../assets/fonts/ZenosyneSans-Italic.ttf");

/// The bundled Noto Sans Mono family and its upright variable font.
pub const MONO_FAMILY: &str = "Zenosyne Sans Mono";
pub static SANS_MONO: &[u8] = include_bytes!("../assets/fonts/ZenosyneSansMono.ttf");

/// The weights the font can be set in.
pub const LIGHTEST: u16 = 300;
pub const BOLDEST: u16 = 700;

/// A stylesheet rule that gives a webview the upright font, every weight, so
/// it draws exactly what `text_width` measured. The font is inlined, so it is
/// there for the first frame. `block` hides text for the moment it takes to
/// read, rather than flashing a fallback font.
pub fn css_font_face() -> String {
	css_face(FAMILY, SANS)
}

/// A stylesheet rule for the bundled monospace font.
pub fn css_mono_font_face() -> String {
	css_face(MONO_FAMILY, SANS_MONO)
}

fn css_face(family: &str, font: &[u8]) -> String {
	use base64::Engine;
	let data = base64::engine::general_purpose::STANDARD.encode(font);
	format!(
		"@font-face {{ font-family: \"{family}\"; font-style: normal; \
		 font-weight: {LIGHTEST} {BOLDEST}; font-display: block; \
		 src: url(data:font/ttf;base64,{data}) format(\"truetype\"); }}"
	)
}

thread_local! {
	/// The font at each weight measured so far. Setting a weight changes the
	/// face, so each weight keeps its own.
	static FACES: RefCell<Vec<(u16, Face<'static>)>> = const { RefCell::new(Vec::new()) };
}

/// Runs `measure` with the upright font set at `weight`.
fn with_face<R>(weight: u16, measure: impl FnOnce(&Face<'static>) -> R) -> R {
	let weight = weight.clamp(LIGHTEST, BOLDEST);
	FACES.with(|faces| {
		let mut faces = faces.borrow_mut();
		let index = match faces.iter().position(|(at, _)| *at == weight) {
			Some(index) => index,
			None => {
				let mut face = Face::from_slice(SANS, 0).expect("the bundled font reads");
				face.set_variations(&[Variation {
					tag: Tag::from_bytes(b"wght"),
					value: f32::from(weight),
				}]);
				faces.push((weight, face));
				faces.len() - 1
			}
		};
		measure(&faces[index].1)
	})
}

/// How wide `text` is on one line, set `size` pixels high at `weight`.
pub fn text_width(text: &str, size: f32, weight: u16) -> f32 {
	with_face(weight, |face| {
		let scale = size / face.units_per_em() as f32;
		let mut width = 0.0;
		let mut run = String::new();
		let shape = |run: &mut String| {
			if run.is_empty() {
				return 0.0;
			}
			let mut buffer = UnicodeBuffer::new();
			buffer.push_str(run);
			buffer.guess_segment_properties();
			run.clear();
			let shaped = rustybuzz::shape(face, &[], buffer);
			shaped
				.glyph_positions()
				.iter()
				.map(|position| position.x_advance as f32 * scale)
				.sum::<f32>()
		};
		for character in text.chars() {
			if face.glyph_index(character).is_some() || character == ' ' {
				run.push(character);
			} else {
				width += shape(&mut run) + fallback_width(character) * size;
			}
		}
		width + shape(&mut run)
	})
}

/// How wide a character the font has no letter for is drawn, in ems, by
/// whatever font the system falls back to. Rounded up, as a guess too wide
/// only keeps an event out of the way of the one it would be drawn over.
fn fallback_width(character: char) -> f32 {
	if is_emoji(character) {
		return 1.25;
	}
	match character.width() {
		// Marks that join the letter before them, and the invisible ones.
		Some(0) | None => 0.0,
		// Chinese, Japanese and Korean, and other full-width forms, are as wide
		// as they are high.
		Some(2) => 1.0,
		// Anything else is a narrow letter from a script left out of the
		// font. These vary the most, so they get the most room.
		_ => 0.75,
	}
}

/// Whether a character is drawn as an emoji picture.
fn is_emoji(character: char) -> bool {
	matches!(
		u32::from(character),
		0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF
	)
}

/// How many lines `text` takes in a box `width` wide, set `size` pixels high
/// at `weight`, when the first line starts `lead` in, as a webview breaks
/// it: at spaces, between full-width letters, and anywhere in a word too long
/// for a line of its own (`overflow-wrap: anywhere`). Line breaks in the text
/// count as spaces, as they do in a webview's normal flow.
///
/// A line only counts as fitting with a pixel to spare, so the count errs
/// high: a title thought to take a line more than it does costs nothing
/// worse than an event drawn beside it instead of over it.
pub fn line_count(text: &str, size: f32, weight: u16, width: f32, lead: f32) -> usize {
	const SPARE: f32 = 1.0;
	let room = |lines: usize| {
		if lines == 0 {
			width - lead - SPARE
		} else {
			width - SPARE
		}
	};
	let measure = |content: &str| text_width(content, size, weight);
	let mut lines = 0;
	let mut line = String::new();
	for (joiner, word) in words(text) {
		let candidate = if line.is_empty() {
			word.clone()
		} else {
			format!("{line}{joiner}{word}")
		};
		if measure(&candidate) <= room(lines) {
			line = candidate;
			continue;
		}
		if !line.is_empty() {
			lines += 1;
			line.clear();
		}
		if measure(&word) <= room(lines) {
			line = word;
			continue;
		}
		// Too long for a line of its own, so it breaks between letters.
		for character in word.chars() {
			let candidate = format!("{line}{character}");
			if line.is_empty() || measure(&candidate) <= room(lines) {
				line = candidate;
			} else {
				lines += 1;
				line = character.to_string();
			}
		}
	}
	if line.is_empty() { lines } else { lines + 1 }
}

/// The words a line can break between, each with what joins it to the one
/// before: a space, or nothing between full-width letters.
fn words(text: &str) -> Vec<(&'static str, String)> {
	let mut words: Vec<(&'static str, String)> = Vec::new();
	for chunk in text.split_whitespace() {
		let mut joiner = " ";
		let mut word = String::new();
		for character in chunk.chars() {
			if character.width() == Some(2) {
				if !word.is_empty() {
					words.push((joiner, std::mem::take(&mut word)));
					joiner = "";
				}
				words.push((joiner, character.to_string()));
				joiner = "";
			} else {
				word.push(character);
			}
		}
		if !word.is_empty() {
			words.push((joiner, word));
		}
	}
	words
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_browser_extension_ships_the_same_font() {
		let copy = include_bytes!("../../webextension/fonts/ZenosyneSans.ttf");
		assert!(
			copy.as_slice() == SANS,
			"webextension/fonts is stale: run scripts/build-fonts.py"
		);
		let mono = include_bytes!("../../webextension/fonts/ZenosyneSansMono.ttf");
		assert!(
			mono.as_slice() == SANS_MONO,
			"webextension/fonts is stale: run scripts/build-fonts.py --mono"
		);
	}

	#[test]
	fn bundled_mono_font_is_fixed_width_and_exposed_to_webviews() {
		let face = Face::from_slice(SANS_MONO, 0).expect("the bundled mono font reads");
		let narrow = face
			.glyph_hor_advance(face.glyph_index('i').unwrap())
			.unwrap();
		let wide = face
			.glyph_hor_advance(face.glyph_index('W').unwrap())
			.unwrap();
		assert_eq!(narrow, wide);
		let css = css_mono_font_face();
		assert!(css.contains(&format!("font-family: \"{MONO_FAMILY}\"")));
		assert!(css.contains("data:font/ttf;base64,"));
	}

	#[test]
	fn heavier_and_larger_text_is_wider() {
		let regular = text_width("Morning Routine", 13.0, 400);
		assert!(regular > 60.0 && regular < 130.0, "{regular}");
		assert!(text_width("Morning Routine", 13.0, 600) > regular);
		assert!(text_width("Morning Routine", 26.0, 400) > regular * 1.9);
		assert_eq!(text_width("", 13.0, 400), 0.0);
	}

	#[test]
	fn letters_the_font_lacks_take_a_full_width_each() {
		let latin = text_width("Japan ", 13.0, 400);
		let both = text_width("Japan 日本語", 13.0, 400);
		assert!((both - latin - 3.0 * 13.0).abs() < 0.01, "{latin} {both}");
		assert!((text_width("🚀", 10.0, 400) - 12.5).abs() < 0.01);
	}

	#[test]
	fn lines_break_at_spaces_then_anywhere() {
		let one = text_width("Morning Routine", 13.0, 600);
		assert_eq!(line_count("Morning Routine", 13.0, 600, one + 2.0, 0.0), 1);
		// The lead takes room from the first line only.
		assert_eq!(line_count("Morning Routine", 13.0, 600, one + 2.0, 20.0), 2);
		let word = text_width("Morning", 13.0, 600);
		assert_eq!(line_count("Morning Routine", 13.0, 600, word + 2.0, 0.0), 2);
		// A word wider than the box is broken up.
		assert!(line_count("Supercalifragilistic", 13.0, 600, 40.0, 0.0) >= 3);
		assert_eq!(line_count("", 13.0, 600, 100.0, 0.0), 0);
	}

	#[test]
	fn full_width_letters_break_between_each_other() {
		let three = text_width("日本語", 13.0, 400);
		assert_eq!(line_count("日本語日本語", 13.0, 400, three + 2.0, 0.0), 2);
	}
}

//! Theme hues and the wash applied to calendar source colors at draw time.

use std::fmt;
use std::sync::LazyLock;

use iced_core::Color;
use iced_core::theme::{
	Palette,
	palette::{Extended, Pair},
};
use serde::{Deserialize, Serialize};

use super::{Scheme, palettes};
use crate::calendar::colors;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hue {
	// The aliases are the ids saved before the hues were renamed.
	#[default]
	#[serde(alias = "warm-paper")]
	Cream,
	#[serde(alias = "cool-slate")]
	Blue,
	#[serde(alias = "warm-linen")]
	Beige,
	Teal,
	Purple,
	Pink,
	Gray,
}

impl Hue {
	pub const ALL: [Self; 7] = [
		Self::Cream,
		Self::Blue,
		Self::Beige,
		Self::Teal,
		Self::Purple,
		Self::Pink,
		Self::Gray,
	];

	pub fn id(self) -> &'static str {
		match self {
			Self::Cream => "cream",
			Self::Blue => "blue",
			Self::Beige => "beige",
			Self::Teal => "teal",
			Self::Purple => "purple",
			Self::Pink => "pink",
			Self::Gray => "gray",
		}
	}

	/// The hue's own accent and the soft fill behind accent-colored text, or
	/// `None` where it keeps the default coffee brown.
	fn accent(self, dark: bool) -> Option<(u32, u32)> {
		let (light, dark_pair) = match self {
			Self::Cream => return None,
			// Navy reads as a classic pairing with beige, apart from Cream's brown.
			Self::Beige => ((0x3E5372, 0xE7E9EC), (0xA3B1C6, 0x333A44)),
			Self::Blue => ((0x4B6E92, 0xE6EDF6), (0x9BBCE1, 0x30465D)),
			Self::Teal => ((0x3B7C77, 0xE1EFED), (0x7FC3BC, 0x24423F)),
			Self::Purple => ((0x6A5FA3, 0xECE9F6), (0xB4A9E8, 0x3A3558)),
			Self::Pink => ((0x9A5470, 0xF4E8EC), (0xDDA0B8, 0x4F3340)),
			Self::Gray => ((0x4C5BB0, 0xEAECF7), (0xA3AEF0, 0x30355A)),
		};
		Some(if dark { dark_pair } else { light })
	}

	pub fn extended(self, scheme: Scheme) -> Extended {
		use Scheme::*;
		let dark = matches!(scheme, Dark | DarkHighContrast);
		let high = matches!(scheme, LightHighContrast | DarkHighContrast);
		let (background, text, surfaces, muted) = match (self, scheme) {
			(Self::Cream, _) => return scheme.extended(),
			(Self::Blue, Light) => (
				0xE8EEF5,
				0x242D37,
				[
					0xFBFDFF, 0xF1F6FB, 0xE2EAF3, 0xD2DDE9, 0xB9C8D8, 0x8C9DB1, 0x596A7C,
				],
				0x45586B,
			),
			(Self::Blue, Dark) => (
				0x171E27,
				0xE7EDF4,
				[
					0x262F3A, 0x313D4B, 0x3A4757, 0x47596C, 0x586A7D, 0x72859B, 0xABB8C6,
				],
				0xABB8C6,
			),
			(Self::Blue, LightHighContrast) => (
				0xE9F0FA,
				0x101A24,
				[
					0xFFFFFF, 0xF3F7FD, 0xE2EAF6, 0xB4C3D4, 0x536170, 0x415266, 0x28394B,
				],
				0x364657,
			),
			(Self::Blue, DarkHighContrast) => (
				0x0D131B,
				0xF0F3F6,
				[
					0x1D2835, 0x263447, 0x32445B, 0x52657A, 0x92A2B4, 0xA7B5C7, 0xCAD5E3,
				],
				0xBAC7D5,
			),
			(Self::Beige, Light) => (
				0xEFEAE1,
				0x302A23,
				[
					0xFFFCF7, 0xF8F1E6, 0xEAE0D2, 0xDCD3C5, 0xC9C0B0, 0xA59B8A, 0x706456,
				],
				0x585147,
			),
			(Self::Beige, Dark) => (
				0x1B1916,
				0xF1E8DA,
				[
					0x292620, 0x34312B, 0x403A31, 0x575046, 0x635D54, 0x897F70, 0xC1B39F,
				],
				0xB5ADA1,
			),
			(Self::Beige, LightHighContrast) => (
				0xF0EAE0,
				0x19140E,
				[
					0xFFFDF9, 0xF7F0E2, 0xE9DECF, 0xB8AC9E, 0x62594D, 0x4C4336, 0x31281D,
				],
				0x40372F,
			),
			(Self::Beige, DarkHighContrast) => (
				0x0C0B09,
				0xFFF7E9,
				[
					0x211D16, 0x2A251D, 0x373022, 0x636058, 0xA39B8E, 0xB8AD9A, 0xDACFB9,
				],
				0xC8BFB1,
			),
			(Self::Teal, Light) => (
				0xE7F0EF,
				0x1F2D2C,
				[
					0xFAFDFC, 0xF0F6F5, 0xDDE9E7, 0xCCDCD9, 0xB1C6C3, 0x84A09C, 0x59706D,
				],
				0x4A5F5D,
			),
			(Self::Teal, Dark) => (
				0x141C1C,
				0xE3EEEC,
				[
					0x1F2A29, 0x283534, 0x313F3E, 0x3C4D4B, 0x4C5F5D, 0x667D7A, 0xA2B6B3,
				],
				0xA2B6B3,
			),
			(Self::Teal, LightHighContrast) => (
				0xE9F3F2,
				0x0E1C1B,
				[
					0xFFFFFF, 0xF2F8F7, 0xDFEDEB, 0xAFC6C3, 0x4F6664, 0x3D5452, 0x263837,
				],
				0x5F6B6A,
			),
			(Self::Teal, DarkHighContrast) => (
				0x0B1414,
				0xEEF6F5,
				[
					0x182423, 0x213130, 0x2B3F3D, 0x4C6461, 0x8EA9A5, 0xA6BDBA, 0xCADAD8,
				],
				0xCBD6D4,
			),
			(Self::Purple, Light) => (
				0xEDEBF3,
				0x29263A,
				[
					0xFCFBFE, 0xF4F2F9, 0xE4E1EE, 0xD7D3E4, 0xC0BAD2, 0x958DAD, 0x67617C,
				],
				0x57526B,
			),
			(Self::Purple, Dark) => (
				0x1A1824,
				0xEAE7F3,
				[
					0x252232, 0x2E2B3D, 0x373347, 0x433F56, 0x534E68, 0x6E6885, 0xADA8C0,
				],
				0xADA8C0,
			),
			(Self::Purple, LightHighContrast) => (
				0xEFEDF7,
				0x17142A,
				[
					0xFFFFFF, 0xF5F3FB, 0xE5E1F1, 0xBDB6D2, 0x5D5774, 0x48425F, 0x302B44,
				],
				0x67646F,
			),
			(Self::Purple, DarkHighContrast) => (
				0x110F1A,
				0xF3F1F9,
				[
					0x1E1B2B, 0x282438, 0x332E47, 0x5A5474, 0x9F98B8, 0xB5AFCB, 0xD4D0E2,
				],
				0xD2CEE0,
			),
			(Self::Pink, Light) => (
				0xF4ECEB,
				0x33272A,
				[
					0xFFFBFA, 0xF8F1F0, 0xEBDFDD, 0xE0D2D0, 0xCDBAB7, 0xA88F8B, 0x776367,
				],
				0x66545A,
			),
			(Self::Pink, Dark) => (
				0x1E1719,
				0xF1E6E8,
				[
					0x2A2124, 0x342A2D, 0x3D3236, 0x4A3D41, 0x5B4C51, 0x79676C, 0xB9A8AD,
				],
				0xB9A8AD,
			),
			(Self::Pink, LightHighContrast) => (
				0xF6EEED,
				0x1E1215,
				[
					0xFFFDFC, 0xFAF2F1, 0xEEE0DE, 0xC7B3B0, 0x6A5A5E, 0x52424A, 0x382A30,
				],
				0x6C6466,
			),
			(Self::Pink, DarkHighContrast) => (
				0x140E10,
				0xFAF0F2,
				[
					0x22191C, 0x2D2226, 0x3A2C31, 0x66565B, 0xA8959B, 0xBCAAB0, 0xDBCDD1,
				],
				0xDACDD1,
			),
			(Self::Gray, Light) => (
				0xF1F1F2,
				0x1E1E21,
				[
					0xFFFFFF, 0xF6F6F7, 0xE7E7E9, 0xDADADD, 0xC2C2C7, 0x96969C, 0x6C6C72,
				],
				0x5D5D63,
			),
			(Self::Gray, Dark) => (
				0x161618,
				0xEDEDEF,
				[
					0x212124, 0x2A2A2E, 0x333337, 0x3E3E43, 0x505056, 0x6C6C73, 0xA8A8AF,
				],
				0xA8A8AF,
			),
			(Self::Gray, LightHighContrast) => (
				0xF5F5F6,
				0x0A0A0C,
				[
					0xFFFFFF, 0xF2F2F3, 0xE4E4E6, 0xC4C4C8, 0x5E5E63, 0x444448, 0x27272A,
				],
				0x666669,
			),
			(Self::Gray, DarkHighContrast) => (
				0x0C0C0D,
				0xF3F3F5,
				[
					0x19191B, 0x232326, 0x2E2E32, 0x4D4D53, 0x8E8E95, 0xA8A8AF, 0xCECED2,
				],
				0xD0D0D4,
			),
		};
		let base = scheme.palette();
		let accent = self.accent(dark);
		let palette = Palette {
			background: rgb(background),
			text: rgb(text),
			primary: accent.map_or(base.primary, |(accent, _)| rgb(accent)),
			..base
		};
		if high {
			let everyday = if dark { Dark } else { Light };
			palettes::high_contrast_extended(palette, surfaces, self.extended(everyday).primary)
		} else {
			let mut extended = palettes::calm_extended(palette, surfaces, rgb(muted));
			if let Some((_, soft)) = accent {
				extended.primary.weak.color = rgb(soft);
			}
			if self == Self::Blue {
				extended.primary.weak = Pair::new(
					extended.primary.weak.color,
					rgb(if dark { 0xE6F0FC } else { 0x294968 }),
				);
			}
			extended
		}
	}
}

impl fmt::Display for Hue {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::Cream => "Cream",
			Self::Blue => "Blue",
			Self::Beige => "Beige",
			Self::Teal => "Teal",
			Self::Purple => "Purple",
			Self::Pink => "Pink",
			Self::Gray => "Gray",
		})
	}
}

const fn rgb(hex: u32) -> Color {
	Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn wash_depth(dark: bool, high: bool) -> f32 {
	match (dark, high) {
		(false, false) => 0.30,
		(true, false) => 0.26,
		(false, true) => 0.23,
		(true, true) => 0.19,
	}
}

/// Keep a share of the original source color after adapting it to the theme.
const fn wash_source_share(high: bool) -> f32 {
	if high { 0.08 } else { 0.20 }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TuneStrength {
	Low,
	// The top stop used to be High; saved configs load it as Medium.
	#[default]
	#[serde(alias = "high")]
	Medium,
}

impl TuneStrength {
	pub const ALL: [Self; 2] = [Self::Low, Self::Medium];

	pub fn from_position(value: u8) -> Self {
		Self::ALL[usize::from(value.min(Self::ALL.len() as u8 - 1))]
	}

	pub const fn position(self) -> u8 {
		self as u8
	}

	/// The last stop on the "Color tuning" slider, which runs Off, Low,
	/// Medium.
	pub const TUNING_MAX: u8 = Self::ALL.len() as u8;

	/// Where `tuning` sits on the "Color tuning" slider: 0 is Off.
	pub fn tuning_position(tuning: Option<Self>) -> u8 {
		tuning.map_or(0, |strength| strength.position() + 1)
	}

	/// The tuning at a stop on the "Color tuning" slider.
	pub fn tuning_at(position: u8) -> Option<Self> {
		position.checked_sub(1).map(Self::from_position)
	}

	/// How the "Color tuning" setting names `tuning`.
	pub fn tuning_label(tuning: Option<Self>) -> &'static str {
		match tuning {
			None => "Off",
			Some(Self::Low) => "Low",
			Some(Self::Medium) => "Medium",
		}
	}

	const fn source_mix(self) -> f32 {
		match self {
			Self::Low => 1.0,
			Self::Medium => 0.5,
		}
	}
}

impl fmt::Display for TuneStrength {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::Low => "Low",
			Self::Medium => "Medium",
		})
	}
}

pub const fn unresolved_tint(dark: bool, high: bool) -> f32 {
	match (dark, high) {
		(true, true) => 0.09,
		(true, false) => 0.18,
		(false, _) => 0.40,
	}
}

/// Tint the timeline surface for today independently of the navigation accent.
pub fn day_strip_today(palette: &Extended) -> Color {
	super::tint(
		palette.background.base.color,
		palette.warning.base.color,
		0.30,
	)
}

/// Preserves the source hue while reducing saturation and adapting lightness.
struct Wash {
	light: Color,
	dark: Color,
	strength: f32,
	source: Color,
}

impl Wash {
	fn from_source(source: Color) -> Self {
		let low = source.r.min(source.g).min(source.b);
		let high = source.r.max(source.g).max(source.b);
		let spread = high - low;
		let strength = (spread / (78.0 / 255.0)).min(1.0);
		let lightness_adjustment = ((high + low) / 2.0 - 0.5) * (0.29 - 0.13 * strength);
		let range = if spread > 0.0 {
			let saturation = spread / (1.0 - (high + low - 1.0).abs());
			((96.0 + 57.0 * saturation) / 255.0) * strength
		} else {
			0.0
		};
		let anchor = |center: f32| {
			let channel = |value: f32| {
				let offset = if spread > 0.0 {
					((value - low) / spread - 0.5) * range
				} else {
					0.0
				};
				center / 255.0 + lightness_adjustment + offset
			};
			Color::from_rgb(channel(source.r), channel(source.g), channel(source.b))
		};
		Self {
			light: anchor(145.0),
			dark: anchor(159.0),
			strength: 0.46 + 0.54 * strength,
			source,
		}
	}

	fn base_fill(&self, surface: Color, dark: bool, high: bool) -> Color {
		let anchor = if dark { self.dark } else { self.light };
		let washed = mix(surface, anchor, wash_depth(dark, high) * self.strength);
		let retention = if dark { 1.0 - self.dark_dimming() } else { 1.0 };
		mix(washed, self.source, wash_source_share(high) * retention)
	}

	fn fill(&self, surface: Color, dark: bool, high: bool, strength: TuneStrength) -> Color {
		let fill = self.base_fill(surface, dark, high);
		mix(
			fill,
			self.source,
			self.source_room(dark, high) * strength.source_mix(),
		)
	}

	/// How far the tuning can move back toward the source while retaining
	/// readable theme ink, even in the hue with the least contrast.
	fn source_room(&self, dark: bool, high: bool) -> f32 {
		let (plane, ink) = CONTRAST_LIMITS[usize::from(dark) * 2 + usize::from(high)];
		let fill = self.base_fill(plane, dark, high);
		let toward_source: fn(f32, f32) -> f32 = if dark { f32::max } else { f32::min };
		// Count only changes that reduce contrast, so the bound holds at
		// every tuning strength.
		let limit = Color::from_rgb(
			toward_source(fill.r, self.source.r),
			toward_source(fill.g, self.source.g),
			toward_source(fill.b, self.source.b),
		);
		let target = if high { 7.08 } else { 4.58 };
		let mut upper = 0.55;
		if mix(fill, limit, upper).relative_contrast(ink) >= target {
			return upper;
		}
		let mut lower = 0.0;
		for _ in 0..8 {
			let mid = (lower + upper) / 2.0;
			if mix(fill, limit, mid).relative_contrast(ink) >= target {
				lower = mid;
			} else {
				upper = mid;
			}
		}
		lower
	}

	/// Bright source colors need more moderation to keep light text legible.
	fn dark_dimming(&self) -> f32 {
		0.74 * self.source.relative_luminance()
	}
}

static CONTRAST_LIMITS: LazyLock<[(Color, Color); 4]> = LazyLock::new(|| {
	Scheme::ALL.map(|scheme| {
		let dark = matches!(scheme, Scheme::Dark | Scheme::DarkHighContrast);
		let merge = |a: Color, b: Color, channel: fn(f32, f32) -> f32| {
			Color::from_rgb(channel(a.r, b.r), channel(a.g, b.g), channel(a.b, b.b))
		};
		// Events sit on the base surface or the weakest one, in every hue.
		let mut surfaces = Hue::ALL.into_iter().flat_map(|hue| {
			let background = hue.extended(scheme).background;
			[background.base, background.weakest]
		});
		let first = surfaces.next().expect("a hue");
		surfaces.fold((first.color, first.text), |(plane, ink), surface| {
			if dark {
				(
					merge(plane, surface.color, f32::max),
					merge(ink, surface.text, f32::min),
				)
			} else {
				(
					merge(plane, surface.color, f32::min),
					merge(ink, surface.text, f32::max),
				)
			}
		})
	})
});

/// The fill and text drawn for a calendar event in the active palette.
pub fn event_paint(
	source: Color,
	surface: Color,
	surface_text: Color,
	dark: bool,
	high: bool,
	tuning: Option<TuneStrength>,
) -> (Color, Color) {
	let (fill, preferred) = match tuning {
		Some(strength) => (
			Wash::from_source(source).fill(surface, dark, high, strength),
			surface_text,
		),
		None => (source, colors::on_color(source)),
	};
	(fill, ink(fill, preferred, high))
}

pub fn ink(fill: Color, preferred: Color, high: bool) -> Color {
	if fill.relative_contrast(preferred) >= if high { 7.0 } else { 4.5 } {
		preferred
	} else if fill.relative_contrast(Color::WHITE) > fill.relative_contrast(Color::BLACK) {
		Color::WHITE
	} else {
		Color::BLACK
	}
}

fn edge_weight(high: bool) -> f32 {
	if high { 0.64 } else { 0.25 }
}

pub fn edge(fill: Color, ink: Color, high: bool) -> Color {
	mix(fill, ink, edge_weight(high))
}

fn mix(from: Color, to: Color, amount: f32) -> Color {
	let channel = |from, to| from + (to - from) * amount;
	Color::from_rgb(
		channel(from.r, to.r),
		channel(from.g, to.g),
		channel(from.b, to.b),
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_color_tuning_slider_runs_off_low_medium() {
		let stops: Vec<_> = (0..=TuneStrength::TUNING_MAX)
			.map(TuneStrength::tuning_at)
			.collect();
		assert_eq!(
			stops,
			[None, Some(TuneStrength::Low), Some(TuneStrength::Medium)]
		);
		let labels: Vec<_> = stops
			.iter()
			.map(|&t| TuneStrength::tuning_label(t))
			.collect();
		assert_eq!(labels, ["Off", "Low", "Medium"]);
		for (position, tuning) in (0..).zip(stops) {
			assert_eq!(TuneStrength::tuning_position(tuning), position);
		}
	}

	#[test]
	fn a_saved_high_tuning_loads_as_medium() {
		let loaded: TuneStrength = serde_json::from_str("\"high\"").unwrap();
		assert_eq!(loaded, TuneStrength::Medium);
		assert_eq!(
			serde_json::to_string(&TuneStrength::Medium).unwrap(),
			"\"medium\""
		);
	}

	#[test]
	fn hues_saved_under_their_old_names_still_load() {
		for (old, hue) in [
			("warm-paper", Hue::Cream),
			("cool-slate", Hue::Blue),
			("warm-linen", Hue::Beige),
		] {
			let loaded: Hue = serde_json::from_str(&format!("\"{old}\"")).unwrap();
			assert_eq!(loaded, hue);
			assert_eq!(
				serde_json::to_string(&hue).unwrap(),
				format!("\"{}\"", hue.id())
			);
		}
	}

	#[test]
	fn the_wash_keeps_source_hues_and_readable_theme_ink() {
		for hue in Hue::ALL {
			for scheme in Scheme::ALL {
				let theme = hue.extended(scheme);
				let high = matches!(scheme, Scheme::LightHighContrast | Scheme::DarkHighContrast);
				for surface in [theme.background.base, theme.background.weakest] {
					for r in [0, 64, 128, 192, 255] {
						for g in [0, 64, 128, 192, 255] {
							for b in [0, 64, 128, 192, 255] {
								let source = Color::from_rgb8(r, g, b);
								for strength in TuneStrength::ALL {
									let (fill, ink) = event_paint(
										source,
										surface.color,
										surface.text,
										theme.is_dark,
										high,
										Some(strength),
									);
									assert!(
										fill.relative_contrast(surface.text)
											>= if high { 7.0 } else { 4.5 },
										"{hue} {scheme:?} {strength}: {source:?} on {fill:?}",
									);
									if high {
										assert!(
											fill.relative_contrast(edge(fill, ink, high)) >= 3.0
										);
									}
								}
							}
						}
					}
					let red = Wash::from_source(Color::from_rgb(1.0, 0.0, 0.0));
					assert!(red.light.r > red.light.g);
					assert_eq!(red.light.g, red.light.b);
				}
			}
		}
	}
}

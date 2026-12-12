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
	#[default]
	WarmPaper,
	CoolSlate,
	WarmLinen,
}

impl Hue {
	pub const ALL: [Self; 3] = [Self::WarmPaper, Self::CoolSlate, Self::WarmLinen];

	pub fn id(self) -> &'static str {
		match self {
			Self::WarmPaper => "warm-paper",
			Self::CoolSlate => "cool-slate",
			Self::WarmLinen => "warm-linen",
		}
	}

	pub fn extended(self, scheme: Scheme) -> Extended {
		use Scheme::*;
		let dark = matches!(scheme, Dark | DarkHighContrast);
		let high = matches!(scheme, LightHighContrast | DarkHighContrast);
		let (background, text, surfaces, muted) = match (self, scheme) {
			(Self::WarmPaper, _) => return scheme.extended(),
			(Self::CoolSlate, Light) => (
				0xE8EEF5,
				0x242D37,
				[
					0xFBFDFF, 0xF1F6FB, 0xE2EAF3, 0xD2DDE9, 0xB9C8D8, 0x8C9DB1, 0x596A7C,
				],
				0x45586B,
			),
			(Self::CoolSlate, Dark) => (
				0x171E27,
				0xE7EDF4,
				[
					0x262F3A, 0x313D4B, 0x3A4757, 0x47596C, 0x586A7D, 0x72859B, 0xABB8C6,
				],
				0xABB8C6,
			),
			(Self::CoolSlate, LightHighContrast) => (
				0xE9F0FA,
				0x101A24,
				[
					0xFFFFFF, 0xF3F7FD, 0xE2EAF6, 0xB4C3D4, 0x536170, 0x415266, 0x28394B,
				],
				0x364657,
			),
			(Self::CoolSlate, DarkHighContrast) => (
				0x0D131B,
				0xF0F3F6,
				[
					0x1D2835, 0x263447, 0x32445B, 0x52657A, 0x92A2B4, 0xA7B5C7, 0xCAD5E3,
				],
				0xBAC7D5,
			),
			(Self::WarmLinen, Light) => (
				0xEFEAE1,
				0x302A23,
				[
					0xFFFCF7, 0xF8F1E6, 0xEAE0D2, 0xDCD3C5, 0xC9C0B0, 0xA59B8A, 0x706456,
				],
				0x585147,
			),
			(Self::WarmLinen, Dark) => (
				0x1B1916,
				0xF1E8DA,
				[
					0x292620, 0x34312B, 0x403A31, 0x575046, 0x635D54, 0x897F70, 0xC1B39F,
				],
				0xB5ADA1,
			),
			(Self::WarmLinen, LightHighContrast) => (
				0xF0EAE0,
				0x19140E,
				[
					0xFFFDF9, 0xF7F0E2, 0xE9DECF, 0xB8AC9E, 0x62594D, 0x4C4336, 0x31281D,
				],
				0x40372F,
			),
			(Self::WarmLinen, DarkHighContrast) => (
				0x0C0B09,
				0xFFF7E9,
				[
					0x211D16, 0x2A251D, 0x373022, 0x636058, 0xA39B8E, 0xB8AD9A, 0xDACFB9,
				],
				0xC8BFB1,
			),
		};
		let base = scheme.palette();
		let palette = Palette {
			background: rgb(background),
			text: rgb(text),
			primary: if self == Self::CoolSlate {
				rgb(if dark { 0x9BBCE1 } else { 0x4B6E92 })
			} else {
				base.primary
			},
			..base
		};
		if high {
			let everyday = if dark { Dark } else { Light };
			palettes::high_contrast_extended(palette, surfaces, self.extended(everyday).primary)
		} else {
			let mut extended = palettes::calm_extended(palette, surfaces, rgb(muted));
			if self == Self::CoolSlate {
				extended.primary.weak = if dark {
					Pair::new(rgb(0x30465D), rgb(0xE6F0FC))
				} else {
					Pair::new(rgb(0xE6EDF6), rgb(0x294968))
				};
			}
			extended
		}
	}
}

impl fmt::Display for Hue {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::WarmPaper => "Warm Paper",
			Self::CoolSlate => "Cool Slate",
			Self::WarmLinen => "Warm Linen",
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
	#[default]
	Medium,
	High,
}

impl TuneStrength {
	pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

	pub fn from_position(value: u8) -> Self {
		Self::ALL[usize::from(value.min(2))]
	}

	pub const fn position(self) -> u8 {
		self as u8
	}

	const fn source_mix(self) -> f32 {
		match self {
			Self::Low => 1.0,
			Self::Medium => 0.5,
			Self::High => 0.0,
		}
	}
}

impl fmt::Display for TuneStrength {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::Low => "Low",
			Self::Medium => "Medium",
			Self::High => "High",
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

	fn high_fill(&self, surface: Color, dark: bool, high: bool) -> Color {
		let anchor = if dark { self.dark } else { self.light };
		let washed = mix(surface, anchor, wash_depth(dark, high) * self.strength);
		let retention = if dark { 1.0 - self.dark_dimming() } else { 1.0 };
		mix(washed, self.source, wash_source_share(high) * retention)
	}

	fn fill(&self, surface: Color, dark: bool, high: bool, strength: TuneStrength) -> Color {
		let fill = self.high_fill(surface, dark, high);
		if strength == TuneStrength::High {
			return fill;
		}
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
		let fill = self.high_fill(plane, dark, high);
		let toward_source: fn(f32, f32) -> f32 = if dark { f32::max } else { f32::min };
		// Count only changes that reduce contrast, so the bound holds at
		// every setting between High and the least-tuned fill.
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

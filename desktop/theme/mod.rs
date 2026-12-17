//! The four selectable light, dark, and high contrast themes.

pub mod palettes;

use std::sync::LazyLock;

use iced::theme::{Base, Palette};
use iced::{Color, Theme};
use zenosyne_core::theme::Scheme;
use zenosyne_core::theme::calendar::Hue;

/// The colors a six-slot [`Palette`] has no room for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Accents {
	/// The big readout.
	pub digits: Color,
	/// The progress ring.
	pub ring: Color,
	/// The screen flash, when the config does not override it.
	pub flash: Color,
}

impl Accents {
	/// Picks sensible accents out of a theme's generated palette.
	///
	/// The strong primary is used for the digits because the base primary is
	/// tuned for filled buttons and tends to be too light to read as text on
	/// the background.
	pub fn derive(theme: &Theme) -> Self {
		let palette = theme.extended_palette();

		Self {
			digits: palette.primary.strong.color,
			ring: palette.primary.base.color,
			flash: palette.danger.base.color,
		}
	}
}

/// One selectable theme.
#[derive(Debug, Clone)]
pub struct Entry {
	pub name: String,
	pub theme: Theme,
	pub accents: Accents,
}

/// The theme picker's follow-the-system light/dark choice.
pub const SYSTEM: &str = "System";

/// The theme picker's follow-the-system choice using the high contrast
/// variants of whichever tone the system is using.
pub const SYSTEM_HIGH_CONTRAST: &str = "System high contrast";

/// Whether a stored theme name is one of the follow-the-system choices.
pub fn is_system(name: &str) -> bool {
	name == SYSTEM || name == SYSTEM_HIGH_CONTRAST
}

pub(crate) fn is_high_contrast(theme: &Theme) -> bool {
	matches!(theme.name(), "Light high contrast" | "Dark high contrast")
}

pub(crate) fn system_name(name: &str, mode: iced::theme::Mode) -> &str {
	match (name, mode == iced::theme::Mode::Dark) {
		(SYSTEM, true) => "Dark",
		(SYSTEM, false) => "Light",
		(SYSTEM_HIGH_CONTRAST, true) => "Dark high contrast",
		(SYSTEM_HIGH_CONTRAST, false) => "Light high contrast",
		(name, _) => name,
	}
}

/// The names the theme picker offers, in display order.
pub fn picker_names(catalog: &Catalog) -> Vec<String> {
	let mut names = catalog.names();
	names.push(SYSTEM.to_owned());
	names.push(SYSTEM_HIGH_CONTRAST.to_owned());
	names
}

/// The name to show as selected for a stored theme, falling back to Light when
/// the stored name is no longer in the catalog.
pub fn selected_name(catalog: &Catalog, name: &str) -> String {
	if is_system(name) {
		name.to_owned()
	} else {
		catalog.resolve(name).name.clone()
	}
}

impl Entry {
	fn of(scheme: Scheme, hue: Hue) -> Self {
		let extended = hue.extended(scheme);
		let palette = Palette {
			background: extended.background.base.color,
			text: extended.background.base.text,
			primary: extended.primary.base.color,
			..scheme.palette()
		};
		let theme = Theme::custom_with_fn(scheme.name().to_owned(), palette, |_| extended);

		Self {
			name: scheme.name().to_owned(),
			accents: Accents::derive(&theme),
			theme,
		}
	}
}

/// Every theme the picker offers.
#[derive(Debug, Clone)]
pub struct Catalog {
	entries: Vec<Entry>,
}

impl Catalog {
	/// The catalog is fixed; user theme files do not add picker options.
	pub fn load() -> Self {
		Self::built_in()
	}

	pub fn built_in() -> Self {
		Self::with_hue(Hue::default())
	}

	fn with_hue(hue: Hue) -> Self {
		Self {
			entries: Scheme::ALL.map(|scheme| Entry::of(scheme, hue)).to_vec(),
		}
	}

	pub fn resolve_hue(&self, name: &str, hue: Hue) -> &Entry {
		static BLUE: LazyLock<Catalog> = LazyLock::new(|| Catalog::with_hue(Hue::Blue));
		static BEIGE: LazyLock<Catalog> = LazyLock::new(|| Catalog::with_hue(Hue::Beige));
		static TEAL: LazyLock<Catalog> = LazyLock::new(|| Catalog::with_hue(Hue::Teal));
		static PURPLE: LazyLock<Catalog> = LazyLock::new(|| Catalog::with_hue(Hue::Purple));
		static PINK: LazyLock<Catalog> = LazyLock::new(|| Catalog::with_hue(Hue::Pink));
		static GRAY: LazyLock<Catalog> = LazyLock::new(|| Catalog::with_hue(Hue::Gray));
		match hue {
			Hue::Cream => self,
			Hue::Blue => &BLUE,
			Hue::Beige => &BEIGE,
			Hue::Teal => &TEAL,
			Hue::Purple => &PURPLE,
			Hue::Pink => &PINK,
			Hue::Gray => &GRAY,
		}
		.resolve(name)
	}

	pub fn names(&self) -> Vec<String> {
		self.entries
			.iter()
			.map(|entry| entry.name.clone())
			.collect()
	}

	pub fn get(&self, name: &str) -> Option<&Entry> {
		self.entries.iter().find(|entry| entry.name == name)
	}

	/// Falls back to Light when the configured theme has been removed. The
	/// follow-the-system names resolve to their light variants here; the app
	/// itself picks the tone at runtime in `active_theme`.
	pub fn resolve(&self, name: &str) -> &Entry {
		let name = match name {
			SYSTEM => "Light",
			SYSTEM_HIGH_CONTRAST => "Light high contrast",
			name => name,
		};
		self.get(name).unwrap_or_else(|| {
			self.entries
				.first()
				.expect("the catalog always has the built-in themes")
		})
	}
}

/// The theme used by the flash overlay window.
///
/// The transparent background is the whole point: iced paints a window with
/// its theme's background color before drawing anything, so anything opaque
/// here would black out the screen instead of tinting it. `Palette` keeps the
/// background color verbatim, alpha included, which is what lets this work.
pub static FLASH: LazyLock<Theme> = LazyLock::new(|| {
	Theme::custom(
		"Zenosyne Flash",
		Palette {
			background: Color::TRANSPARENT,
			text: Color::WHITE,
			primary: Color::from_rgb8(0xFF, 0x20, 0x20),
			success: Color::from_rgb8(0x6F, 0xB0, 0x7A),
			warning: Color::from_rgb8(0xE0, 0xA5, 0x4B),
			danger: Color::from_rgb8(0xFF, 0x20, 0x20),
		},
	)
});

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_flash_theme_paints_nothing_of_its_own() {
		use iced::theme::Base;

		assert_eq!(FLASH.base().background_color.a, 0.0);
	}

	#[test]
	fn the_catalog_only_offers_the_four_supported_themes() {
		let expected = ["Light", "Light high contrast", "Dark", "Dark high contrast"];
		assert_eq!(Catalog::built_in().names(), expected);
		assert_eq!(Catalog::load().names(), expected);
	}

	#[test]
	fn the_theme_picker_adds_the_two_system_choices() {
		let catalog = Catalog::built_in();

		assert_eq!(
			picker_names(&catalog),
			[
				"Light",
				"Light high contrast",
				"Dark",
				"Dark high contrast",
				"System",
				"System high contrast",
			]
		);
		assert_eq!(selected_name(&catalog, "System"), "System");
		assert_eq!(
			selected_name(&catalog, "System high contrast"),
			"System high contrast"
		);
		assert_eq!(selected_name(&catalog, "Sakura"), "Light");
		assert_eq!(catalog.resolve("System").name, "Light");
		assert_eq!(
			catalog.resolve("System high contrast").name,
			"Light high contrast"
		);
		assert!(is_system("System"));
		assert!(is_system("System high contrast"));
		assert!(!is_system("Dark"));
	}

	#[test]
	fn a_removed_or_unknown_theme_falls_back_to_light() {
		let catalog = Catalog::built_in();
		for name in ["Sakura", "GitHub Dark", "Deleted By User"] {
			assert!(catalog.get(name).is_none());
			assert_eq!(catalog.resolve(name).name, "Light");
		}
	}
}

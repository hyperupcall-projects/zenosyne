//! Puts the bundled typeface (see `zenosyne_core::fonts`) in front of the
//! system's, so the desktop draws in the font text is measured in, as the
//! phone does.

use std::borrow::Cow;

use zenosyne_core::fonts::{FAMILY, MONO_FAMILY, SANS, SANS_ITALIC, SANS_MONO};

/// Loads the font into iced's font database and makes it the sans-serif
/// font, which `Font::DEFAULT` asks for. Call before the first window.
pub fn install() {
	let mut fonts = iced::advanced::graphics::text::font_system()
		.write()
		.expect("the font database is not poisoned");
	fonts.load_font(Cow::Borrowed(SANS));
	fonts.load_font(Cow::Borrowed(SANS_ITALIC));
	fonts.load_font(Cow::Borrowed(SANS_MONO));
	fonts.raw().db_mut().set_sans_serif_family(FAMILY);
	fonts.raw().db_mut().set_monospace_family(MONO_FAMILY);
}

/// A dock font database, with the font loaded and made the sans-serif font.
pub fn dock_system() -> cosmic_text::FontSystem {
	let mut system = cosmic_text::FontSystem::new();
	let db = system.db_mut();
	db.load_font_data(SANS.to_vec());
	db.load_font_data(SANS_ITALIC.to_vec());
	db.load_font_data(SANS_MONO.to_vec());
	db.set_sans_serif_family(FAMILY);
	db.set_monospace_family(MONO_FAMILY);
	system
}

#[cfg(test)]
mod tests {
	use super::*;
	use cosmic_text::fontdb::{Family, Query};

	#[test]
	fn dock_monospace_resolves_to_the_bundled_family() {
		let system = dock_system();
		let id = system
			.db()
			.query(&Query {
				families: &[Family::Monospace],
				..Query::default()
			})
			.expect("a monospace font is available");
		let face = system.db().face(id).expect("the font is registered");
		assert!(face.families.iter().any(|(name, _)| name == MONO_FAMILY));
	}
}

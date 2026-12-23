//! Shared priority colors for task pickers and badges.

use iced_core::Color;

use super::palettes::rgb;
use crate::timeblocking::Priority;

#[derive(Clone, Copy)]
pub struct Paint {
	pub fill: Color,
	pub ink: Color,
	pub edge: Color,
}

impl Paint {
	const fn new(fill: u32, ink: u32, edge: u32) -> Self {
		Self {
			fill: rgb(fill),
			ink: rgb(ink),
			edge: rgb(edge),
		}
	}
}

/// P1 keeps more color than even a selected P2. P3 uses the theme's neutrals.
pub fn paint(priority: Priority, dark: bool, selected: bool) -> Option<Paint> {
	match (priority, dark, selected) {
		(Priority::P1, false, false) => Some(Paint::new(0xF2BFBB, 0x81282A, 0xAA4143)),
		(Priority::P1, false, true) => Some(Paint::new(0xA7373C, 0xFFFFFF, 0x8C252C)),
		(Priority::P1, true, false) => Some(Paint::new(0x84363E, 0xFFDAD8, 0xE48688)),
		(Priority::P1, true, true) => Some(Paint::new(0xF48789, 0x301619, 0xF6A5A3)),
		(Priority::P2, false, false) => Some(Paint::new(0xFFF8D8, 0x6C5319, 0xAB9050)),
		(Priority::P2, false, true) => Some(Paint::new(0xFAEAB0, 0x6C5319, 0xA9863E)),
		(Priority::P2, true, false) => Some(Paint::new(0x382F1D, 0xE7D18D, 0x947C43)),
		(Priority::P2, true, true) => Some(Paint::new(0x493C1E, 0xF4DB92, 0x9A8147)),
		(Priority::P3, _, _) => None,
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::theme::{Scheme, tint};

	#[test]
	fn unselected_p1_keeps_more_edge_contrast_than_selected_p2() {
		for scheme in Scheme::ALL {
			let palette = scheme.extended();
			let panel = palette.background.weaker.color;
			let p1 = paint(Priority::P1, palette.is_dark, false).unwrap();
			let p2 = paint(Priority::P2, palette.is_dark, true).unwrap();
			assert!(p1.edge.relative_contrast(panel) > p2.edge.relative_contrast(panel));
		}
	}

	#[test]
	fn priority_labels_are_readable_at_rest_and_when_pressed() {
		for priority in [Priority::P1, Priority::P2] {
			for dark in [false, true] {
				for selected in [false, true] {
					let Paint { fill, ink, .. } = paint(priority, dark, selected).unwrap();
					assert!(ink.relative_contrast(fill) >= 4.5);
					assert!(ink.relative_contrast(tint(fill, ink, 0.06)) >= 4.5);
				}
			}
		}
	}
}

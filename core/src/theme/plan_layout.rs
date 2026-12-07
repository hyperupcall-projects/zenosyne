//! Miniatures of the planning views, on the navbar's 24-unit square.
//!
//! Like the calendar icon, they are filled with no outline: days in faint
//! ink, with events picked out in the calendar icon's colors, reaching out to
//! the same margin as the other navbar pictures.

use crate::more_menu::Shape;
use Shape::{Circle, RoundedRect};

pub const AGENDA_LABEL: &str = "Agenda";

/// Space kept clear on every side of the square, as for the calendar icon.
pub const MARGIN: f32 = super::calendar_page::MARGIN;

/// How strongly the plain days show the icon's ink.
pub const PLAIN_ALPHA: f32 = super::calendar_page::PLAIN_DAY_ALPHA;

/// What a part of a miniature is filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
	/// The icon's ink at [`PLAIN_ALPHA`].
	Plain,
	/// The calendar icon's red header.
	Header,
	/// The calendar icon's blue today.
	Today,
	/// The calendar icon's green event.
	Event,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanLayout {
	MultiDay,
	Week,
	TwoWeeks,
	Month,
	AgendaList,
}

impl PlanLayout {
	pub const ALL: [Self; 5] = [
		Self::MultiDay,
		Self::Week,
		Self::TwoWeeks,
		Self::Month,
		Self::AgendaList,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::MultiDay => "Multi-day",
			Self::Week => "Week",
			Self::TwoWeeks => "Two weeks",
			Self::Month => "Month",
			Self::AgendaList => "Agenda",
		}
	}

	/// The filled parts, back to front.
	pub fn parts(self) -> &'static [(Shape, Paint)] {
		match self {
			Self::MultiDay => MULTI_DAY,
			Self::Week => WEEK,
			Self::TwoWeeks => TWO_WEEKS,
			Self::Month => MONTH,
			Self::AgendaList => AGENDA_LIST,
		}
	}
}

impl Paint {
	/// The color of a part that isn't [`Paint::Plain`], deep on light themes
	/// and bright on dark ones.
	pub fn accent(self, dark: bool) -> Option<iced_core::Color> {
		let [header, today, event] = super::calendar_page::colors(dark);
		match self {
			Self::Plain => None,
			Self::Header => Some(header),
			Self::Today => Some(today),
			Self::Event => Some(event),
		}
	}
}

/// Two tall days side by side, each with an event.
const MULTI_DAY: &[(Shape, Paint)] = &[
	(rect(2.0, 2.0, 9.0, 20.0, 1.8), Paint::Plain),
	(rect(13.0, 2.0, 9.0, 20.0, 1.8), Paint::Plain),
	(rect(3.5, 4.5, 6.0, 7.5, 1.2), Paint::Today),
	(rect(14.5, 11.0, 6.0, 8.5, 1.2), Paint::Event),
];

/// Five narrow days, two of them busy.
const WEEK: &[(Shape, Paint)] = &[
	(rect(2.0, 2.0, 3.2, 20.0, 1.1), Paint::Plain),
	(rect(6.2, 2.0, 3.2, 20.0, 1.1), Paint::Plain),
	(rect(10.4, 2.0, 3.2, 20.0, 1.1), Paint::Plain),
	(rect(14.6, 2.0, 3.2, 20.0, 1.1), Paint::Plain),
	(rect(18.8, 2.0, 3.2, 20.0, 1.1), Paint::Plain),
	(rect(6.2, 5.0, 3.2, 7.0, 1.1), Paint::Today),
	(rect(14.6, 10.0, 3.2, 8.0, 1.1), Paint::Event),
];

/// Two weeks as rows, with an event running across days in each.
const TWO_WEEKS: &[(Shape, Paint)] = &[
	(rect(2.0, 2.0, 20.0, 9.0, 1.8), Paint::Plain),
	(rect(2.0, 13.0, 20.0, 9.0, 1.8), Paint::Plain),
	(rect(4.0, 4.5, 9.0, 4.0, 1.2), Paint::Today),
	(rect(10.0, 15.5, 10.0, 4.0, 1.2), Paint::Event),
];

/// A four by four grid of days with today and an event picked out.
const MONTH: &[(Shape, Paint)] = &[
	(day(0, 0), Paint::Plain),
	(day(1, 0), Paint::Plain),
	(day(2, 0), Paint::Plain),
	(day(3, 0), Paint::Plain),
	(day(0, 1), Paint::Plain),
	(day(1, 1), Paint::Today),
	(day(2, 1), Paint::Plain),
	(day(3, 1), Paint::Plain),
	(day(0, 2), Paint::Plain),
	(day(1, 2), Paint::Plain),
	(day(2, 2), Paint::Plain),
	(day(3, 2), Paint::Event),
	(day(0, 3), Paint::Plain),
	(day(1, 3), Paint::Plain),
	(day(2, 3), Paint::Plain),
	(day(3, 3), Paint::Plain),
];

/// Three entries, each a colored dot beside its line.
const AGENDA_LIST: &[(Shape, Paint)] = &[
	(dot(4.5), Paint::Header),
	(entry(4.5), Paint::Plain),
	(dot(12.0), Paint::Today),
	(entry(12.0), Paint::Plain),
	(dot(19.5), Paint::Event),
	(entry(19.5), Paint::Plain),
];

const fn rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Shape {
	RoundedRect {
		x,
		y,
		width,
		height,
		radius,
	}
}

/// A day of the month at `column` and `row`.
const fn day(column: u8, row: u8) -> Shape {
	const SIDE: f32 = 4.1;
	const STEP: f32 = SIDE + 1.2;
	rect(
		MARGIN + column as f32 * STEP,
		MARGIN + row as f32 * STEP,
		SIDE,
		SIDE,
		1.0,
	)
}

const fn dot(y: f32) -> Shape {
	Circle {
		x: 4.5,
		y,
		radius: 2.5,
	}
}

const fn entry(y: f32) -> Shape {
	rect(9.0, y - 2.0, 13.0, 4.0, 1.4)
}

#[cfg(test)]
mod tests {
	use super::*;

	/// (left, top, right, bottom)
	fn extent(shape: Shape) -> (f32, f32, f32, f32) {
		match shape {
			RoundedRect {
				x,
				y,
				width,
				height,
				..
			} => (x, y, x + width, y + height),
			Circle { x, y, radius } => (x - radius, y - radius, x + radius, y + radius),
			other => panic!("only filled shapes: {other:?}"),
		}
	}

	#[test]
	fn every_miniature_reaches_the_margin_and_stays_inside_it() {
		for layout in PlanLayout::ALL {
			let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, 0.0_f32, 0.0_f32);
			for &(shape, _) in layout.parts() {
				let (l, t, r, b) = extent(shape);
				left = left.min(l);
				top = top.min(t);
				right = right.max(r);
				bottom = bottom.max(b);
			}
			let edges = [left, top, 24.0 - right, 24.0 - bottom];
			for edge in edges {
				assert!((edge - MARGIN).abs() < 1e-4, "{} {edges:?}", layout.label());
			}
		}
	}

	#[test]
	fn every_miniature_has_color() {
		for layout in PlanLayout::ALL {
			assert!(
				layout
					.parts()
					.iter()
					.any(|(_, paint)| paint.accent(false).is_some()),
				"{}",
				layout.label()
			);
		}
	}
}

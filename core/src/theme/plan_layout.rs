//! Miniatures of the planning views, on the navbar's 24-unit square.

use crate::more_menu::Shape;
use Shape::{Circle, Lines, RoundedRect};

pub const AGENDA_LABEL: &str = "Agenda";

#[derive(Clone, Copy)]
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
			Self::AgendaList => "Agenda list",
		}
	}

	/// The outline and the blue event marks, respectively.
	pub fn shapes(self) -> (&'static [Shape], &'static [Shape]) {
		match self {
			Self::MultiDay => {
				const {
					(
						&[
							rect(3.0, 4.0, 8.0, 16.0, 1.6),
							rect(13.0, 4.0, 8.0, 16.0, 1.6),
						],
						&[
							rect(5.75, 7.0, 2.5, 7.0, 1.25),
							rect(15.75, 10.0, 2.5, 7.0, 1.25),
						],
					)
				}
			}
			Self::Week => {
				const {
					(
						&[
							rect(2.75, 5.0, 18.5, 14.0, 2.0),
							Lines(&[(7.4, 5.0), (7.4, 19.0)]),
							Lines(&[(12.0, 5.0), (12.0, 19.0)]),
							Lines(&[(16.6, 5.0), (16.6, 19.0)]),
						],
						&[
							rect(8.8, 8.0, 1.8, 6.0, 0.9),
							rect(18.0, 11.0, 1.8, 5.0, 0.9),
						],
					)
				}
			}
			Self::TwoWeeks => {
				const {
					(
						&[
							rect(2.75, 5.0, 18.5, 5.5, 1.6),
							rect(2.75, 13.5, 18.5, 5.5, 1.6),
						],
						&[
							rect(6.0, 6.8, 5.0, 1.9, 0.95),
							rect(12.5, 15.3, 5.0, 1.9, 0.95),
						],
					)
				}
			}
			Self::Month => {
				const {
					(
						&[
							rect(3.0, 3.0, 18.0, 18.0, 2.0),
							Lines(&[(9.0, 3.0), (9.0, 21.0)]),
							Lines(&[(15.0, 3.0), (15.0, 21.0)]),
							Lines(&[(3.0, 9.0), (21.0, 9.0)]),
							Lines(&[(3.0, 15.0), (21.0, 15.0)]),
						],
						&[rect(10.5, 10.5, 3.0, 3.0, 0.5)],
					)
				}
			}
			Self::AgendaList => {
				const {
					(
						&[
							Lines(&[(9.0, 5.0), (21.0, 5.0)]),
							Lines(&[(9.0, 12.0), (21.0, 12.0)]),
							Lines(&[(9.0, 19.0), (21.0, 19.0)]),
						],
						&[dot(5.0), dot(12.0), dot(19.0)],
					)
				}
			}
		}
	}
}

const fn rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Shape {
	RoundedRect {
		x,
		y,
		width,
		height,
		radius,
	}
}

const fn dot(y: f32) -> Shape {
	Circle {
		x: 3.5,
		y,
		radius: 1.6,
	}
}

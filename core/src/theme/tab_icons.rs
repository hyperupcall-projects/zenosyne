//! The line icons beside the tabs of a page, shared by the desktop and phone.
//! Each is drawn with strokes two units wide on a 24-unit square.

use crate::more_menu::Shape;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabIcon {
	Areas,
	Timeline,
	Review,
	Locations,
	Connections,
	Schedule,
	Unfinished,
	Inbox,
	Today,
	Backlog,
	Task,
	Habit,
	/// The Today tab of Habits, Food, Screen Time, and Fitness.
	Sunrise,
	Workouts,
	Statistics,
	Sliders,
	/// Screen time's.
	Limits,
	/// What the Food Tracker adds.
	Food,
	Water,
}

/// Somebody running: the head, the arms, the body, then the two legs. The
/// Fitness Tracker's picture.
pub const RUNNER: &[Shape] = &[
	circle(15.0, 4.6, 1.9),
	Shape::Lines(&[
		(5.0, 11.6),
		(8.8, 8.8),
		(12.8, 8.8),
		(15.4, 11.9),
		(19.0, 11.9),
	]),
	Shape::Lines(&[(12.8, 8.8), (10.2, 14.2)]),
	Shape::Lines(&[(10.2, 14.2), (14.0, 16.6), (13.0, 21.2)]),
	Shape::Lines(&[(10.2, 14.2), (8.4, 17.8), (4.4, 17.8)]),
];

const fn circle(x: f32, y: f32, radius: f32) -> Shape {
	Shape::Circle { x, y, radius }
}

const fn tile(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Shape {
	Shape::RoundedRect {
		x,
		y,
		width,
		height,
		radius,
	}
}

impl TabIcon {
	pub const ALL: [Self; 19] = [
		Self::Areas,
		Self::Timeline,
		Self::Review,
		Self::Locations,
		Self::Connections,
		Self::Schedule,
		Self::Unfinished,
		Self::Inbox,
		Self::Today,
		Self::Backlog,
		Self::Task,
		Self::Habit,
		Self::Sunrise,
		Self::Workouts,
		Self::Statistics,
		Self::Sliders,
		Self::Limits,
		Self::Food,
		Self::Water,
	];

	pub fn picture(self) -> &'static [Shape] {
		match self {
			Self::Areas => {
				const {
					&[
						tile(3.5, 3.5, 7.0, 7.0, 1.8),
						tile(13.5, 3.5, 7.0, 7.0, 1.8),
						tile(3.5, 13.5, 7.0, 7.0, 1.8),
						tile(13.5, 13.5, 7.0, 7.0, 1.8),
					]
				}
			}
			Self::Timeline => &[
				Shape::Lines(&[(4.0, 6.0), (13.0, 6.0)]),
				Shape::Lines(&[(8.0, 12.0), (20.0, 12.0)]),
				Shape::Lines(&[(5.0, 18.0), (13.0, 18.0)]),
			],
			Self::Review => {
				const {
					&[
						circle(12.0, 12.0, 8.5),
						Shape::Lines(&[(8.2, 12.4), (10.9, 15.0), (15.9, 9.6)]),
					]
				}
			}
			Self::Locations => {
				const {
					&[
						Shape::Curve {
							from: (12.0, 21.0),
							through: &[
								[(8.0, 17.0), (5.0, 13.5), (5.0, 10.0)],
								[(5.0, 6.1), (8.1, 3.0), (12.0, 3.0)],
								[(15.9, 3.0), (19.0, 6.1), (19.0, 10.0)],
								[(19.0, 13.5), (16.0, 17.0), (12.0, 21.0)],
							],
						},
						circle(12.0, 10.0, 2.5),
					]
				}
			}
			Self::Connections => {
				const {
					&[
						circle(5.5, 18.5, 2.5),
						circle(18.5, 5.5, 2.5),
						Shape::Curve {
							from: (8.0, 18.5),
							through: &[[(18.0, 18.5), (6.0, 5.5), (16.0, 5.5)]],
						},
					]
				}
			}
			Self::Schedule => {
				const {
					&[
						tile(4.0, 5.0, 16.0, 15.5, 2.5),
						Shape::Lines(&[(4.0, 10.0), (20.0, 10.0)]),
						Shape::Lines(&[(8.0, 3.0), (8.0, 6.5)]),
						Shape::Lines(&[(16.0, 3.0), (16.0, 6.5)]),
					]
				}
			}
			Self::Unfinished => {
				const {
					&[
						circle(12.0, 12.0, 8.5),
						Shape::Lines(&[(12.0, 7.5), (12.0, 12.8)]),
						Shape::Lines(&[(12.0, 16.2), (12.0, 16.3)]),
					]
				}
			}
			Self::Inbox => {
				const {
					&[
						tile(3.5, 4.0, 17.0, 16.0, 3.0),
						Shape::Lines(&[
							(3.5, 13.0),
							(8.0, 13.0),
							(10.0, 16.0),
							(14.0, 16.0),
							(16.0, 13.0),
							(20.5, 13.0),
						]),
					]
				}
			}
			Self::Today => {
				const {
					&[
						circle(12.0, 12.0, 4.0),
						Shape::Lines(&[(19.5, 12.0), (21.5, 12.0)]),
						Shape::Lines(&[(17.3, 17.3), (18.72, 18.72)]),
						Shape::Lines(&[(12.0, 19.5), (12.0, 21.5)]),
						Shape::Lines(&[(6.7, 17.3), (5.28, 18.72)]),
						Shape::Lines(&[(4.5, 12.0), (2.5, 12.0)]),
						Shape::Lines(&[(6.7, 6.7), (5.28, 5.28)]),
						Shape::Lines(&[(12.0, 4.5), (12.0, 2.5)]),
						Shape::Lines(&[(17.3, 6.7), (18.72, 5.28)]),
					]
				}
			}
			Self::Backlog => {
				const {
					&[
						tile(3.5, 4.0, 17.0, 5.0, 1.5),
						Shape::Lines(&[(5.5, 9.0), (5.5, 20.0), (18.5, 20.0), (18.5, 9.0)]),
						Shape::Lines(&[(10.0, 13.5), (14.0, 13.5)]),
					]
				}
			}
			Self::Task => {
				const {
					&[
						tile(4.0, 4.0, 16.0, 16.0, 2.5),
						Shape::Lines(&[(8.0, 12.0), (10.8, 14.8), (16.0, 9.5)]),
					]
				}
			}
			Self::Habit => crate::more_menu::Item::Habits.picture(),
			// The sun and its rays rise over a still horizon.
			Self::Sunrise => &[
				Shape::Arc {
					x: 12.0,
					y: 15.5,
					radius: 5.0,
					from: 180.0,
					to: 360.0,
				},
				Shape::Lines(&[(12.0, 3.5), (12.0, 6.0)]),
				Shape::Lines(&[(5.0, 7.0), (6.7, 8.7)]),
				Shape::Lines(&[(19.0, 7.0), (17.3, 8.7)]),
				Shape::Lines(&[(3.0, 15.5), (21.0, 15.5)]),
				Shape::Lines(&[(6.5, 19.8), (10.0, 19.8)]),
				Shape::Lines(&[(14.0, 19.8), (17.5, 19.8)]),
			],
			Self::Workouts => {
				const {
					&[
						Shape::Lines(&[(8.0, 12.0), (16.0, 12.0)]),
						tile(4.5, 6.5, 3.5, 11.0, 1.0),
						tile(16.0, 6.5, 3.5, 11.0, 1.0),
						Shape::Lines(&[(2.0, 9.5), (2.0, 14.5)]),
						Shape::Lines(&[(22.0, 9.5), (22.0, 14.5)]),
					]
				}
			}
			Self::Statistics => &[
				Shape::Lines(&[(6.0, 20.0), (6.0, 13.0)]),
				Shape::Lines(&[(12.0, 20.0), (12.0, 4.0)]),
				Shape::Lines(&[(18.0, 20.0), (18.0, 9.0)]),
			],
			// The two knobs come last.
			Self::Sliders => {
				const {
					&[
						Shape::Lines(&[(4.0, 7.5), (12.4, 7.5)]),
						Shape::Lines(&[(17.6, 7.5), (20.0, 7.5)]),
						Shape::Lines(&[(4.0, 16.5), (6.4, 16.5)]),
						Shape::Lines(&[(11.6, 16.5), (20.0, 16.5)]),
						circle(15.0, 7.5, 2.6),
						circle(9.0, 16.5, 2.6),
					]
				}
			}
			// An hourglass, the same either way up.
			Self::Limits => &[
				Shape::Lines(&[(5.5, 3.0), (18.5, 3.0)]),
				Shape::Lines(&[
					(7.5, 3.0),
					(7.5, 7.0),
					(12.0, 12.0),
					(16.5, 7.0),
					(16.5, 3.0),
				]),
				Shape::Lines(&[
					(7.5, 21.0),
					(7.5, 17.0),
					(12.0, 12.0),
					(16.5, 17.0),
					(16.5, 21.0),
				]),
				Shape::Lines(&[(5.5, 21.0), (18.5, 21.0)]),
			],
			// A fork, its tines before its handle, and a knife.
			Self::Food => &[
				Shape::Curve {
					from: (4.2, 3.0),
					through: &[
						[(4.2, 4.6), (4.2, 6.2), (4.2, 7.2)],
						[(4.2, 11.0), (9.8, 11.0), (9.8, 7.2)],
						[(9.8, 6.2), (9.8, 4.6), (9.8, 3.0)],
					],
				},
				Shape::Lines(&[(7.0, 3.0), (7.0, 21.0)]),
				Shape::Curve {
					from: (17.5, 21.0),
					through: &[
						[(17.5, 15.0), (17.5, 9.0), (17.5, 3.0)],
						[(14.6, 4.8), (13.6, 9.4), (13.8, 14.0)],
						[(15.0, 14.0), (16.2, 14.0), (17.5, 14.0)],
					],
				},
			],
			// A drop, with the light on it.
			Self::Water => &[
				Shape::Curve {
					from: (12.0, 3.0),
					through: &[
						[(15.4, 7.0), (18.2, 10.2), (18.2, 14.2)],
						[(18.2, 17.9), (15.4, 20.6), (12.0, 20.6)],
						[(8.6, 20.6), (5.8, 17.9), (5.8, 14.2)],
						[(5.8, 10.2), (8.6, 7.0), (12.0, 3.0)],
					],
				},
				Shape::Curve {
					from: (9.2, 14.4),
					through: &[[(9.3, 16.0), (10.3, 17.1), (11.8, 17.3)]],
				},
			],
		}
	}
}

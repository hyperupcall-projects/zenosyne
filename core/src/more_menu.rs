//! The More menu: its destinations, how they are laid out, and their pictures.
//!
//! The desktop and the phone share tile pictures and define their own rows.

use iced_core::Color;

/// A destination in the More menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
	Clock,
	Tree,
	Notepad,
	Habits,
	Notes,
	Dashboards,
	Measurements,
	Me,
	People,
	Travel,
	BrainDump,
	ScreenTime,
	Food,
	Fitness,
	Strength,
	Flow,
	Routines,
	Alarms,
	Logs,
	About,
}

/// Navbar destinations in the order they move to the top of More on a narrow
/// screen. The phone has only the tree among them.
pub const OVERFLOW: [Item; 2] = [Item::Clock, Item::Tree];

/// The desktop's tiles, top to bottom. A row of one fills the menu's width.
/// Its logs are in the footer instead, while a button there has them, and its
/// alarms are in the clock beside this menu. Notes, People and Me are in the
/// quick menus, and join these only while
/// [no circle](crate::quick_menu::MobileSettings::left_out) opens them.
pub const ROWS: [&[Item]; 4] = [
	&[Item::Notepad],
	&[Item::Dashboards, Item::Measurements],
	&[Item::Travel, Item::BrainDump],
	&[Item::Routines, Item::About],
];

/// The phone's tiles. Its clock, which has the alarms too, and its notes,
/// people, Me, habits, Food Tracker, screen time and Fitness Tracker are in the
/// [quick menus](crate::quick_menu::Page::ONLY_HERE), and only join these while
/// [no circle](crate::quick_menu::MobileSettings::left_out) opens them.
pub const PHONE_ROWS: [&[Item]; 3] = [
	&[Item::Notepad, Item::Dashboards],
	&[Item::Travel, Item::BrainDump],
	&[Item::Measurements, Item::About],
];

/// The navbar's masonry tiles, in (x, y, width, height) on a 24-unit square.
/// Each tile takes its color from one of the destinations in the menu.
pub const MASONRY_TILES: [(Item, [f32; 4]); 4] = [
	(Item::BrainDump, [2.0, 2.0, 8.5, 11.0]),
	(Item::Travel, [2.0, 15.5, 8.5, 6.5]),
	(Item::Notes, [13.5, 2.0, 8.5, 7.0]),
	(Item::People, [13.5, 11.5, 8.5, 10.5]),
];
pub const MASONRY_TILE_RADIUS: f32 = 1.8;

/// One stroke of a picture, on a 24-unit square with y pointing down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
	/// Straight lines through each point in turn.
	Lines(&'static [(f32, f32)]),
	/// Straight lines through each point, back to the first.
	Polygon(&'static [(f32, f32)]),
	Circle {
		x: f32,
		y: f32,
		radius: f32,
	},
	/// Clockwise from `from` to `to`, in degrees from the positive x-axis.
	Arc {
		x: f32,
		y: f32,
		radius: f32,
		from: f32,
		to: f32,
	},
	RoundedRect {
		x: f32,
		y: f32,
		width: f32,
		height: f32,
		radius: f32,
	},
	/// Cubic curves, each by its two control points and where it ends.
	Curve {
		from: (f32, f32),
		through: &'static [[(f32, f32); 3]],
	},
}

impl Item {
	pub fn label(self) -> &'static str {
		match self {
			Self::Clock => "Clock",
			Self::Tree => "Tree",
			Self::Notepad => "Notepad",
			Self::Habits => "Habits",
			Self::Notes => "Notes",
			Self::Dashboards => "Dashboards",
			Self::Measurements => "Measurements",
			Self::Me => "Me",
			Self::People => "People",
			Self::Travel => "Travel",
			Self::BrainDump => "Brain dump",
			Self::ScreenTime => "Screen time",
			Self::Food => "Food Tracker",
			Self::Fitness => "Cardio",
			Self::Strength => "Strength",
			Self::Flow => "Flow",
			Self::Routines => "Routines",
			Self::Alarms => "Alarms",
			Self::Logs => "Logs",
			Self::About => "About",
		}
	}

	/// A name for the item in stylesheets.
	pub fn slug(self) -> &'static str {
		match self {
			Self::Clock => "clock",
			Self::Tree => "tree",
			Self::Notepad => "notepad",
			Self::Habits => "habits",
			Self::Notes => "notes",
			Self::Dashboards => "dashboards",
			Self::Measurements => "measurements",
			Self::Me => "me",
			Self::People => "people",
			Self::Travel => "travel",
			Self::BrainDump => "brain-dump",
			Self::ScreenTime => "screen-time",
			Self::Food => "food",
			Self::Fitness => "fitness",
			Self::Strength => "strength",
			Self::Flow => "flow",
			Self::Routines => "routines",
			Self::Alarms => "alarms",
			Self::Logs => "logs",
			Self::About => "about",
		}
	}

	/// The tile's color, deep on a light theme and bright on a dark one.
	pub fn color(self, dark: bool) -> Color {
		let (light, night) = match self {
			Self::Clock => (0x75_44_A5, 0xC7_A8_ED),
			Self::Tree => (0x1E_73_51, 0x81_D5_B0),
			Self::Notepad => (0xB4_6A_0B, 0xF2_C1_4E),
			Self::Habits => (0x2F_85_5A, 0x68_D3_91),
			Self::Notes => (0x2B_6C_B0, 0x63_B3_ED),
			Self::Dashboards => (0xA6_3D_4F, 0xF2_9B_A8),
			Self::Measurements => (0x6E_6A_12, 0xD9_D3_62),
			Self::Me => (0x8A_4B_2A, 0xE6_B0_8E),
			Self::People => (0xB8_32_80, 0xF6_87_B3),
			Self::Travel => (0x0F_76_6E, 0x4F_D1_C5),
			Self::BrainDump => (0x6B_46_C1, 0xB7_94_F4),
			Self::ScreenTime => (0x0E_6E_8C, 0x5C_C8_E6),
			Self::Food => (0x5B_77_12, 0xB5_D3_5B),
			Self::Fitness => (0xC4_3D_1B, 0xFF_A0_82),
			Self::Strength => (0x36_53_9E, 0x8A_A8_F8),
			Self::Flow => (0x0D_8A_8A, 0x5E_EA_D4),
			Self::Routines => (0x43_38_CA, 0x81_8C_F8),
			Self::Alarms => (0xC5_30_30, 0xFC_81_81),
			Self::Logs => (0x4A_55_68, 0xA0_AE_C0),
			Self::About => (0xC0_56_21, 0xF6_AD_55),
		};
		let rgb: u32 = if dark { night } else { light };
		Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
	}

	/// The strokes of the item's picture.
	pub fn picture(self) -> &'static [Shape] {
		match self {
			Self::Clock => CLOCK,
			Self::Tree => TREE,
			Self::Notepad => NOTEPAD,
			Self::Habits => HABITS,
			Self::Notes => NOTES,
			Self::Dashboards => DASHBOARDS,
			Self::Measurements => MEASUREMENTS,
			Self::Me => ME,
			Self::People => PEOPLE,
			Self::Travel => TRAVEL,
			Self::BrainDump => BRAIN_DUMP,
			Self::ScreenTime => SCREEN_TIME,
			Self::Food => FOOD,
			Self::Fitness => crate::theme::tab_icons::RUNNER,
			Self::Strength => STRENGTH,
			Self::Flow => FLOW,
			Self::Routines => ROUTINES,
			Self::Alarms => ALARMS,
			Self::Logs => LOGS,
			Self::About => ABOUT,
		}
	}
}

/// A stopwatch with a crown, pusher and hand.
const CLOCK: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 14.0,
		radius: 7.5,
	},
	Shape::Lines(&[(9.5, 3.0), (14.5, 3.0)]),
	Shape::Lines(&[(12.0, 3.0), (12.0, 6.5)]),
	Shape::Lines(&[(18.0, 8.0), (20.0, 6.0)]),
	Shape::Lines(&[(12.0, 10.0), (12.0, 14.0), (15.0, 15.5)]),
];

/// A broadleaf tree with branching limbs.
const TREE: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 10.0,
		radius: 7.5,
	},
	Shape::Lines(&[(12.0, 11.5), (12.0, 22.0)]),
	Shape::Lines(&[(8.0, 10.5), (12.0, 14.0), (16.0, 10.5)]),
];

/// A pad bound at the top, with two lines written on it.
const NOTEPAD: &[Shape] = &[
	Shape::RoundedRect {
		x: 5.0,
		y: 4.0,
		width: 14.0,
		height: 17.0,
		radius: 2.0,
	},
	Shape::Lines(&[(9.0, 2.0), (9.0, 6.0)]),
	Shape::Lines(&[(15.0, 2.0), (15.0, 6.0)]),
	Shape::Lines(&[(9.0, 11.0), (15.0, 11.0)]),
	Shape::Lines(&[(9.0, 15.5), (13.0, 15.5)]),
];

/// A ticked circle.
const HABITS: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Lines(&[(8.0, 12.5), (11.0, 15.5), (16.5, 9.0)]),
];

/// A page with a folded corner.
const NOTES: &[Shape] = &[
	Shape::Polygon(&[
		(6.0, 3.0),
		(14.0, 3.0),
		(19.0, 8.0),
		(19.0, 21.0),
		(6.0, 21.0),
	]),
	Shape::Lines(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]),
	Shape::Lines(&[(9.5, 13.0), (15.5, 13.0)]),
	Shape::Lines(&[(9.5, 17.0), (13.5, 17.0)]),
];

/// A panel with the three bars of a chart.
const DASHBOARDS: &[Shape] = &[
	Shape::RoundedRect {
		x: 3.0,
		y: 3.0,
		width: 18.0,
		height: 18.0,
		radius: 2.5,
	},
	Shape::Lines(&[(8.0, 16.5), (8.0, 12.5)]),
	Shape::Lines(&[(12.0, 16.5), (12.0, 7.5)]),
	Shape::Lines(&[(16.0, 16.5), (16.0, 10.5)]),
];

/// A ruler with its marks.
const MEASUREMENTS: &[Shape] = &[
	Shape::RoundedRect {
		x: 2.0,
		y: 7.5,
		width: 20.0,
		height: 9.0,
		radius: 1.8,
	},
	Shape::Lines(&[(6.0, 7.5), (6.0, 10.5)]),
	Shape::Lines(&[(10.0, 7.5), (10.0, 12.5)]),
	Shape::Lines(&[(14.0, 7.5), (14.0, 10.5)]),
	Shape::Lines(&[(18.0, 7.5), (18.0, 12.5)]),
];

/// One person, in a round frame.
const ME: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Circle {
		x: 12.0,
		y: 9.5,
		radius: 2.8,
	},
	Shape::Arc {
		x: 12.0,
		y: 19.5,
		radius: 5.2,
		from: 190.0,
		to: 350.0,
	},
];

/// One person in front of another.
const PEOPLE: &[Shape] = &[
	Shape::Circle {
		x: 9.0,
		y: 8.0,
		radius: 3.5,
	},
	Shape::Arc {
		x: 9.0,
		y: 21.0,
		radius: 7.0,
		from: 180.0,
		to: 360.0,
	},
	Shape::Arc {
		x: 16.0,
		y: 8.0,
		radius: 3.5,
		from: 280.0,
		to: 440.0,
	},
	Shape::Arc {
		x: 17.0,
		y: 21.0,
		radius: 5.0,
		from: 300.0,
		to: 360.0,
	},
];

/// A map pin.
const TRAVEL: &[Shape] = &[
	Shape::Arc {
		x: 12.0,
		y: 10.0,
		radius: 7.0,
		from: 150.0,
		to: 390.0,
	},
	Shape::Lines(&[(5.94, 13.5), (12.0, 22.0), (18.06, 13.5)]),
	Shape::Circle {
		x: 12.0,
		y: 10.0,
		radius: 2.5,
	},
];

/// A fork and a knife.
const FOOD: &[Shape] = &[
	Shape::Lines(&[(5.0, 3.0), (5.0, 8.0)]),
	Shape::Lines(&[(8.0, 3.0), (8.0, 21.0)]),
	Shape::Lines(&[(11.0, 3.0), (11.0, 8.0)]),
	Shape::Arc {
		x: 8.0,
		y: 8.0,
		radius: 3.0,
		from: 0.0,
		to: 180.0,
	},
	Shape::Lines(&[
		(17.5, 21.0),
		(17.5, 3.0),
		(14.5, 7.0),
		(14.5, 13.5),
		(17.5, 13.5),
	]),
];

/// A thought cloud with its trail of bubbles.
const BRAIN_DUMP: &[Shape] = &[
	Shape::Arc {
		x: 7.0,
		y: 11.5,
		radius: 3.5,
		from: 90.0,
		to: 270.0,
	},
	Shape::Arc {
		x: 12.0,
		y: 8.0,
		radius: 5.0,
		from: 180.0,
		to: 360.0,
	},
	Shape::Arc {
		x: 17.0,
		y: 11.5,
		radius: 3.5,
		from: 270.0,
		to: 450.0,
	},
	Shape::Lines(&[(7.0, 15.0), (17.0, 15.0)]),
	Shape::Circle {
		x: 9.5,
		y: 18.5,
		radius: 1.4,
	},
	Shape::Circle {
		x: 6.0,
		y: 21.5,
		radius: 0.8,
	},
];

/// A phone with an hourglass on its screen.
const SCREEN_TIME: &[Shape] = &[
	Shape::RoundedRect {
		x: 5.5,
		y: 2.0,
		width: 13.0,
		height: 20.0,
		radius: 2.5,
	},
	Shape::Lines(&[(10.5, 5.0), (13.5, 5.0)]),
	Shape::Polygon(&[(9.0, 8.5), (15.0, 8.5), (12.0, 12.5)]),
	Shape::Polygon(&[(12.0, 12.5), (15.0, 16.5), (9.0, 16.5)]),
	Shape::Lines(&[(10.5, 19.0), (13.5, 19.0)]),
];

/// An arrow coming back around to where it started.
const ROUTINES: &[Shape] = &[
	Shape::Arc {
		x: 12.0,
		y: 12.0,
		radius: 8.0,
		from: 60.0,
		to: 330.0,
	},
	Shape::Lines(&[(15.47, 6.0), (18.93, 8.0), (18.93, 4.0)]),
];

/// An alarm clock with two bells and two feet.
const ALARMS: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 13.0,
		radius: 8.0,
	},
	Shape::Lines(&[(12.0, 9.0), (12.0, 13.0), (15.0, 15.0)]),
	Shape::Lines(&[(3.0, 6.0), (6.0, 3.0)]),
	Shape::Lines(&[(21.0, 6.0), (18.0, 3.0)]),
	Shape::Lines(&[(6.5, 19.5), (5.0, 21.5)]),
	Shape::Lines(&[(17.5, 19.5), (19.0, 21.5)]),
];

/// A terminal: a prompt and a cursor in a box the size of the footer's
/// other pictures.
pub(crate) const LOGS: &[Shape] = &[
	Shape::RoundedRect {
		x: 3.0,
		y: 3.0,
		width: 18.0,
		height: 18.0,
		radius: 2.5,
	},
	Shape::Lines(&[(7.5, 9.0), (10.5, 12.0), (7.5, 15.0)]),
	Shape::Lines(&[(13.0, 15.0), (16.5, 15.0)]),
];

/// A dumbbell.
const STRENGTH: &[Shape] = &[
	Shape::Lines(&[(7.3, 12.0), (16.7, 12.0)]),
	Shape::RoundedRect {
		x: 4.5,
		y: 6.0,
		width: 2.8,
		height: 12.0,
		radius: 1.1,
	},
	Shape::RoundedRect {
		x: 2.0,
		y: 8.2,
		width: 2.5,
		height: 7.6,
		radius: 1.0,
	},
	Shape::RoundedRect {
		x: 16.7,
		y: 6.0,
		width: 2.8,
		height: 12.0,
		radius: 1.1,
	},
	Shape::RoundedRect {
		x: 19.5,
		y: 8.2,
		width: 2.5,
		height: 7.6,
		radius: 1.0,
	},
];

/// Three flowing waves.
const FLOW: &[Shape] = &[
	Shape::Curve {
		from: (2.5, 7.5),
		through: &[
			[(6.5, 4.0), (9.5, 4.0), (12.0, 7.5)],
			[(14.5, 11.0), (17.5, 11.0), (21.5, 7.5)],
		],
	},
	Shape::Curve {
		from: (2.5, 12.5),
		through: &[
			[(6.5, 9.0), (9.5, 9.0), (12.0, 12.5)],
			[(14.5, 16.0), (17.5, 16.0), (21.5, 12.5)],
		],
	},
	Shape::Curve {
		from: (2.5, 17.5),
		through: &[
			[(6.5, 14.0), (9.5, 14.0), (12.0, 17.5)],
			[(14.5, 21.0), (17.5, 21.0), (21.5, 17.5)],
		],
	},
];

/// A lowercase i in a circle.
const ABOUT: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Lines(&[(12.0, 11.0), (12.0, 16.5)]),
	Shape::Lines(&[(12.0, 7.5), (12.0, 7.6)]),
];

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_destination_appears_once_and_neither_menu_has_logs() {
		let items: Vec<Item> = PHONE_ROWS
			.iter()
			.flat_map(|row| row.iter().copied())
			.collect();
		assert_eq!(
			items,
			[
				Item::Notepad,
				Item::Dashboards,
				Item::Travel,
				Item::BrainDump,
				Item::Measurements,
				Item::About,
			]
		);
		assert!(!ROWS.iter().any(|row| row.contains(&Item::Logs)));
		for item in [Item::ScreenTime, Item::Food, Item::Fitness] {
			assert!(!ROWS.iter().any(|row| row.contains(&item)), "{item:?}");
		}
		assert!(!PHONE_ROWS.iter().any(|row| row.contains(&Item::Logs)));
		// These are in the quick menus instead.
		for page in crate::quick_menu::Page::ONLY_HERE {
			assert!(!items.contains(&page.item().unwrap()), "{page:?}");
		}
	}

	#[test]
	fn desktop_tiles_have_the_expected_rows() {
		assert_eq!(
			ROWS,
			[
				&[Item::Notepad][..],
				&[Item::Dashboards, Item::Measurements],
				&[Item::Travel, Item::BrainDump],
				&[Item::Routines, Item::About],
			],
		);
		for item in [Item::Notes, Item::Me, Item::People] {
			assert!(!ROWS.iter().any(|row| row.contains(&item)), "{item:?}");
		}
		assert!(!PHONE_ROWS.iter().any(|row| row.contains(&Item::Routines)));
	}

	#[test]
	fn every_picture_stays_on_its_square() {
		let on_square = |(x, y): (f32, f32)| (0.0..=24.0).contains(&x) && (0.0..=24.0).contains(&y);
		let items = OVERFLOW
			.iter()
			.chain(ROWS.iter().chain(&PHONE_ROWS).flat_map(|row| row.iter()))
			.copied()
			.chain(
				crate::quick_menu::Page::ALL
					.into_iter()
					.filter_map(crate::quick_menu::Page::item),
			)
			.map(|item| (item.label(), item.picture()));
		let tabs = crate::theme::tab_icons::TabIcon::ALL
			.iter()
			.map(|icon| ("a tab", icon.picture()));
		let tasks = crate::theme::task_icons::TaskIcon::ALL
			.iter()
			.map(|icon| ("a task action", icon.picture()));
		for (item, picture) in items.chain(tabs).chain(tasks) {
			assert!(!picture.is_empty(), "{item}");
			for shape in picture {
				let inside = match *shape {
					Shape::Lines(points) | Shape::Polygon(points) => {
						points.iter().all(|point| on_square(*point))
					}
					Shape::Circle { x, y, radius } | Shape::Arc { x, y, radius, .. } => {
						on_square((x - radius, y - radius)) && on_square((x + radius, y))
					}
					Shape::RoundedRect {
						x,
						y,
						width,
						height,
						..
					} => on_square((x, y)) && on_square((x + width, y + height)),
					Shape::Curve { from, through } => {
						on_square(from) && through.iter().flatten().all(|point| on_square(*point))
					}
				};
				assert!(inside, "{item} leaves its square: {shape:?}");
			}
		}
	}
}

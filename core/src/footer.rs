//! The panel footer's words and pictures: Logs and the Add button, and the
//! From media button at the top of the form Add opens. The pictures of the
//! [quick menus](crate::quick_menu) between them are here too.
//!
//! The desktop and the phone both draw their footers from here, in the same
//! strokes as the More menu's pictures, so the two cannot drift apart.

use crate::more_menu::{MASONRY_TILE_RADIUS, MASONRY_TILES, Shape};
use crate::theme::plan_layout::{self, PlanLayout};
use crate::theme::settings_sliders::{self, Slider};
use crate::theme::{calendar_page, clock_icon, life_tree};
use iced_core::Color;

/// How tall the footer is below its rule.
pub const HEIGHT: f32 = 30.0;

/// What the footer's Add button says beside its hand, and the heading of the
/// form it opens.
pub const ADD_LABEL: &str = "Add";
/// What the button at the top of the add form says. It lists the ways to fill
/// the form in from voice, text or a picture.
pub const FROM_MEDIA_LABEL: &str = "From media";

/// What the activity segment says when nothing is under way. It opens the log.
pub const LOGS_LABEL: &str = "Logs";
/// Cloud writes in flight.
pub const SAVING_LABEL: &str = "Saving...";
/// A cloud read in flight.
pub const LOADING_LABEL: &str = "Loading...";
/// Local edits being sent to the database sync server.
pub const SYNCING_LABEL: &str = "Syncing...";
/// Sync is offline or waiting to retry.
pub const RETRYING_LABEL: &str = "Retrying...";
/// Something failed and its log entry has not been looked at yet.
pub const ERROR_LABEL: &str = "Error";

/// The section of Settings about getting around, which is the same in both apps.
/// Database sync shares what is chosen there.
pub const NAVIGATION_PREFERENCES: &str = "Navigation preferences";
/// The part of it that says what the footer's buttons do.
/// Puts back what the drawing of the footer shows.
pub const RESET_NAVIGATION: &str = "Reset to default";

/// What each button says when the pointer rests on it.
pub const LOGS_TIP: &str = "View logs";
pub const MULTIMEDIA_TIP: &str = "Add from multimedia";
/// The two buttons that fan out the [quick menus](crate::quick_menu).
pub const QUICK_TIP: &str = "Quick menu";
pub const VIEWS_TIP: &str = "Views menu";

/// Logs: a terminal, as on the phone's More tile.
pub const LOGS: &[Shape] = crate::more_menu::LOGS;

/// How one layer of a colored picture is put down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
	Fill(Color),
	Stroke { color: Color, width: f32 },
}

/// One shape of a picture drawn in its own color, painted back to front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
	pub shape: Shape,
	pub paint: Paint,
}

impl Paint {
	pub fn color(self) -> Color {
		match self {
			Self::Fill(color) | Self::Stroke { color, .. } => color,
		}
	}
}

/// The square both colored pictures sit in, and their frame's weight.
const FRAME: Shape = Shape::RoundedRect {
	x: 3.0,
	y: 3.0,
	width: 18.0,
	height: 18.0,
	radius: 2.5,
};
const FRAME_WIDTH: f32 = 2.0;

/// Everything inside [`FRAME`] below the line `y`, following its rounded
/// bottom corners so a fill never pokes out past the frame.
macro_rules! inside_below {
	($(($x:expr, $y:expr)),* $(,)?) => {
		Shape::Polygon(&[
			$(($x, $y),)*
			(21.0, 18.5),
			(20.27, 20.27),
			(18.5, 21.0),
			(5.5, 21.0),
			(3.73, 20.27),
			(3.0, 18.5),
		])
	};
}

fn fill(shape: Shape, rgb: u32) -> Layer {
	Layer {
		shape,
		paint: Paint::Fill(self::rgb(rgb)),
	}
}

fn stroke(shape: Shape, rgb: u32, width: f32) -> Layer {
	Layer {
		shape,
		paint: Paint::Stroke {
			color: self::rgb(rgb),
			width,
		},
	}
}

/// Logs: a little terminal window, with a grey title bar and its three
/// colored buttons over a dark screen, a green prompt and a light cursor.
pub fn logs(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	vec![
		fill(FRAME, pick(0xCB_D5_E0, 0x5A_67_78)),
		fill(
			inside_below!((3.0, 8.0), (21.0, 8.0)),
			pick(0x1E_2A_38, 0x10_17_22),
		),
		fill(
			Shape::Circle {
				x: 6.4,
				y: 6.0,
				radius: 0.95,
			},
			0xFF_5F_57,
		),
		fill(
			Shape::Circle {
				x: 9.0,
				y: 6.0,
				radius: 0.95,
			},
			0xFE_BC_2E,
		),
		fill(
			Shape::Circle {
				x: 11.6,
				y: 6.0,
				radius: 0.95,
			},
			0x28_C8_40,
		),
		stroke(
			Shape::Lines(&[(7.0, 11.0), (9.5, 13.5), (7.0, 16.0)]),
			pick(0x4A_DE_80, 0x68_D3_91),
			1.8,
		),
		stroke(
			Shape::Lines(&[(11.5, 16.0), (16.0, 16.0)]),
			pick(0xE2_E8_F0, 0xF7_FA_FC),
			1.8,
		),
		stroke(FRAME, pick(0x4A_55_68, 0xA0_AE_C0), FRAME_WIDTH),
	]
}

/// Multimedia entry: a slate-framed picture of a sun and a cloud in a blue
/// sky, over two rolling green hills, the nearer one lighter.
pub fn multimedia(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	vec![
		fill(FRAME, pick(0x9B_D8_F5, 0x4A_9F_D8)),
		fill(
			Shape::Circle {
				x: 8.5,
				y: 8.5,
				radius: 2.4,
			},
			0xFF_D5_4A,
		),
		stroke(
			Shape::Circle {
				x: 8.5,
				y: 8.5,
				radius: 2.4,
			},
			0xF5_A6_23,
			1.0,
		),
		fill(
			Shape::Circle {
				x: 15.2,
				y: 7.6,
				radius: 1.4,
			},
			0xFF_FF_FF,
		),
		fill(
			Shape::Circle {
				x: 17.0,
				y: 6.8,
				radius: 1.8,
			},
			0xFF_FF_FF,
		),
		fill(
			Shape::Circle {
				x: 18.6,
				y: 7.8,
				radius: 1.3,
			},
			0xFF_FF_FF,
		),
		fill(
			inside_below!(
				(3.0, 17.0),
				(8.0, 13.0),
				(11.5, 16.0),
				(15.0, 11.5),
				(21.0, 17.0)
			),
			pick(0x1D_76_3A, 0x3B_A0_5E),
		),
		fill(
			inside_below!(
				(3.0, 19.0),
				(7.5, 16.8),
				(12.0, 18.6),
				(17.0, 16.2),
				(21.0, 18.0)
			),
			pick(0x7C_C2_42, 0x8B_D0_5A),
		),
		stroke(FRAME, pick(0x71_80_96, 0xCB_D5_E0), FRAME_WIDTH),
	]
}

/// Record voice: a silver microphone on its stand, beside a red light that
/// says it is recording.
pub fn voice(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let ink = pick(0x4A_55_68, 0xA0_AE_C0);
	let capsule = Shape::RoundedRect {
		x: 8.5,
		y: 2.0,
		width: 7.0,
		height: 12.5,
		radius: 3.5,
	};
	vec![
		fill(capsule, pick(0xCB_D5_E0, 0xE2_E8_F0)),
		stroke(Shape::Lines(&[(9.8, 5.5), (14.2, 5.5)]), 0x71_80_96, 1.0),
		stroke(Shape::Lines(&[(9.8, 8.0), (14.2, 8.0)]), 0x71_80_96, 1.0),
		stroke(Shape::Lines(&[(9.8, 10.5), (14.2, 10.5)]), 0x71_80_96, 1.0),
		stroke(capsule, ink, 1.5),
		stroke(
			Shape::Arc {
				x: 12.0,
				y: 11.0,
				radius: 6.5,
				from: 0.0,
				to: 180.0,
			},
			ink,
			2.0,
		),
		stroke(Shape::Lines(&[(12.0, 17.5), (12.0, 21.0)]), ink, 2.0),
		stroke(Shape::Lines(&[(8.5, 21.5), (15.5, 21.5)]), ink, 2.0),
		fill(
			Shape::Circle {
				x: 20.0,
				y: 4.0,
				radius: 2.0,
			},
			0xE5_3E_3E,
		),
		fill(
			Shape::Circle {
				x: 19.4,
				y: 3.4,
				radius: 0.6,
			},
			0xFE_B2_B2,
		),
	]
}

/// Paste text: a sheet of written lines on a wooden clipboard, under a
/// steel clip.
pub fn paste_text(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let board = Shape::RoundedRect {
		x: 4.5,
		y: 4.0,
		width: 15.0,
		height: 18.0,
		radius: 2.0,
	};
	let clip = Shape::RoundedRect {
		x: 8.5,
		y: 2.5,
		width: 7.0,
		height: 4.0,
		radius: 1.2,
	};
	vec![
		fill(board, pick(0xC9_8A_4B, 0xD6_9E_5E)),
		stroke(board, pick(0x8B_5A_2B, 0xA8_6F_3A), 1.5),
		fill(
			Shape::RoundedRect {
				x: 7.0,
				y: 6.5,
				width: 10.0,
				height: 13.5,
				radius: 1.0,
			},
			0xFF_FF_FF,
		),
		stroke(Shape::Lines(&[(9.0, 10.5), (15.0, 10.5)]), 0x42_99_E1, 1.3),
		stroke(Shape::Lines(&[(9.0, 13.0), (15.0, 13.0)]), 0x42_99_E1, 1.3),
		stroke(Shape::Lines(&[(9.0, 15.5), (13.0, 15.5)]), 0x42_99_E1, 1.3),
		fill(clip, 0xA0_AE_C0),
		stroke(clip, 0x4A_55_68, 1.2),
	]
}

/// Take picture: a camera with a blue glass lens in a silver ring, and a red
/// shutter button.
pub fn camera(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let body = Shape::RoundedRect {
		x: 2.5,
		y: 6.5,
		width: 19.0,
		height: 14.0,
		radius: 2.5,
	};
	vec![
		fill(
			Shape::RoundedRect {
				x: 8.0,
				y: 4.0,
				width: 8.0,
				height: 4.5,
				radius: 1.2,
			},
			pick(0x2D_37_48, 0x71_80_96),
		),
		fill(body, pick(0x4A_55_68, 0x8A_96_A8)),
		stroke(body, pick(0x2D_37_48, 0xCB_D5_E0), 1.2),
		fill(
			Shape::Circle {
				x: 18.5,
				y: 9.3,
				radius: 1.0,
			},
			0xF5_65_65,
		),
		fill(
			Shape::Circle {
				x: 12.0,
				y: 13.5,
				radius: 4.8,
			},
			0xE2_E8_F0,
		),
		fill(
			Shape::Circle {
				x: 12.0,
				y: 13.5,
				radius: 3.4,
			},
			0x2B_6C_B0,
		),
		fill(
			Shape::Circle {
				x: 12.0,
				y: 13.5,
				radius: 1.8,
			},
			0x1A_36_5D,
		),
		fill(
			Shape::Circle {
				x: 10.8,
				y: 12.3,
				radius: 0.9,
			},
			0xFF_FF_FF,
		),
	]
}

/// Upload a file or screenshot: a page with its corner folded down, and a
/// green badge with an arrow rising out of it.
pub fn upload(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let edge = pick(0x71_80_96, 0xA0_AE_C0);
	let page = Shape::Polygon(&[
		(5.0, 2.5),
		(14.0, 2.5),
		(19.0, 7.5),
		(19.0, 21.5),
		(5.0, 21.5),
	]);
	let fold = Shape::Polygon(&[(14.0, 2.5), (14.0, 7.5), (19.0, 7.5)]);
	vec![
		fill(page, 0xFF_FF_FF),
		stroke(page, edge, 1.5),
		fill(fold, 0xCB_D5_E0),
		stroke(fold, edge, 1.5),
		stroke(Shape::Lines(&[(8.0, 9.0), (11.5, 9.0)]), 0xA0_AE_C0, 1.3),
		stroke(Shape::Lines(&[(8.0, 12.0), (14.0, 12.0)]), 0xA0_AE_C0, 1.3),
		fill(
			Shape::Circle {
				x: 17.0,
				y: 17.5,
				radius: 4.8,
			},
			pick(0x38_A1_69, 0x48_BB_78),
		),
		stroke(Shape::Lines(&[(17.0, 20.0), (17.0, 15.0)]), 0xFF_FF_FF, 1.7),
		stroke(
			Shape::Lines(&[(14.8, 17.2), (17.0, 15.0), (19.2, 17.2)]),
			0xFF_FF_FF,
			1.7,
		),
	]
}

/// Habits: a day's ring most of the way round, about a green badge with a
/// tick. [`crate::motion::icon`] moves the ring, the badge and the tick.
pub fn habits(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let (x, y, radius) = (12.0, 12.0, 9.2);
	vec![
		stroke(
			Shape::Circle { x, y, radius },
			pick(0xBF_E8_CF, 0x2E_5B_45),
			3.2,
		),
		stroke(
			Shape::Arc {
				x,
				y,
				radius,
				from: -90.0,
				to: 190.0,
			},
			pick(0x2F_9E_62, 0x5F_D3_94),
			3.2,
		),
		fill(
			Shape::Circle { x, y, radius: 6.3 },
			pick(0x38_A1_69, 0x48_BB_78),
		),
		stroke(
			Shape::Lines(&[(9.2, 12.3), (11.2, 14.3), (15.0, 9.9)]),
			0xFF_FF_FF,
			2.2,
		),
	]
}

/// The Food Tracker: a red apple with its stalk and one leaf, which are the
/// last three layers.
pub fn food(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let apple = Shape::Curve {
		from: (12.0, 7.4),
		through: &[
			[(10.4, 5.9), (7.6, 5.7), (5.7, 7.4)],
			[(3.4, 9.5), (3.3, 13.3), (4.8, 16.8)],
			[(6.0, 19.7), (7.9, 21.9), (9.7, 21.7)],
			[(10.7, 21.6), (11.2, 21.1), (12.0, 21.1)],
			[(12.8, 21.1), (13.3, 21.6), (14.3, 21.7)],
			[(16.1, 21.9), (18.0, 19.7), (19.2, 16.8)],
			[(20.7, 13.3), (20.6, 9.5), (18.3, 7.4)],
			[(16.4, 5.7), (13.6, 5.9), (12.0, 7.4)],
		],
	};
	let leaf = Shape::Curve {
		from: (12.6, 5.2),
		through: &[
			[(12.8, 2.8), (15.0, 1.4), (18.0, 1.8)],
			[(17.9, 4.4), (15.6, 6.0), (12.6, 5.2)],
		],
	};
	vec![
		fill(apple, pick(0xE5_48_4D, 0xF2_66_6A)),
		stroke(apple, pick(0xA8_24_2C, 0xB9_3A_40), 1.3),
		stroke(
			Shape::Curve {
				from: (7.0, 10.2),
				through: &[[(6.3, 11.4), (6.3, 13.0), (6.8, 14.5)]],
			},
			pick(0xFF_B3_B0, 0xFF_D0_CE),
			1.6,
		),
		stroke(
			Shape::Curve {
				from: (12.0, 7.6),
				through: &[[(12.0, 6.0), (11.6, 4.4), (10.6, 3.2)]],
			},
			pick(0x7B_4B_22, 0xB0_7A_48),
			1.7,
		),
		fill(leaf, pick(0x4C_AF_50, 0x6F_CB_73)),
		stroke(leaf, pick(0x2E_7D_32, 0x3F_9A_45), 1.0),
	]
}

/// Add Recipe: a cookbook with a plate on its cover. The first two layers are
/// the pages, and the last is the spine that the cover opens from.
pub fn recipe(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let block = |x, y, width, height, radius| Shape::RoundedRect {
		x,
		y,
		width,
		height,
		radius,
	};
	let pages = block(5.0, 3.6, 15.0, 17.6, 1.6);
	let cover = block(4.0, 2.2, 15.4, 19.2, 2.2);
	let plate = |radius| Shape::Circle {
		x: 13.2,
		y: 11.8,
		radius,
	};
	let edge = pick(0x9A_48_0E, 0xB3_5C_1C);
	vec![
		fill(pages, 0xFF_FF_FF),
		stroke(pages, 0x71_80_96, 1.2),
		fill(cover, pick(0xED_85_36, 0xF6_A0_5C)),
		stroke(cover, edge, 1.3),
		fill(plate(4.3), 0xFF_FF_FF),
		stroke(plate(2.2), pick(0x38_A1_69, 0x2F_85_5A), 1.4),
		fill(block(3.4, 1.6, 4.0, 20.4, 1.6), edge),
	]
}

/// Screen time: a phone with an hourglass running on its screen. The first
/// three layers are the phone and the rest the hourglass.
pub fn screen_time(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let wood = 0x8B_5A_2B;
	let sand = 0xF5_A6_23;
	vec![
		fill(
			Shape::RoundedRect {
				x: 5.0,
				y: 1.5,
				width: 14.0,
				height: 21.0,
				radius: 2.8,
			},
			pick(0x3B_46_57, 0x76_84_9A),
		),
		fill(
			Shape::RoundedRect {
				x: 6.8,
				y: 4.0,
				width: 10.4,
				height: 15.6,
				radius: 1.0,
			},
			pick(0xBF_E6_FA, 0xCD_EB_FB),
		),
		stroke(
			Shape::Lines(&[(10.8, 21.0), (13.2, 21.0)]),
			pick(0xCB_D5_E0, 0xED_F2_F7),
			1.0,
		),
		fill(
			Shape::Polygon(&[(9.2, 7.4), (14.8, 7.4), (9.2, 16.2), (14.8, 16.2)]),
			0xFF_FF_FF,
		),
		fill(
			Shape::Polygon(&[(10.3, 9.1), (13.7, 9.1), (12.0, 11.8)]),
			sand,
		),
		fill(
			Shape::Polygon(&[(12.0, 13.6), (14.6, 16.2), (9.4, 16.2)]),
			sand,
		),
		stroke(
			Shape::Polygon(&[(9.2, 7.4), (14.8, 7.4), (9.2, 16.2), (14.8, 16.2)]),
			pick(0x4A_6F_A5, 0x3E_62_8F),
			1.0,
		),
		stroke(Shape::Lines(&[(8.8, 7.2), (15.2, 7.2)]), wood, 1.6),
		stroke(Shape::Lines(&[(8.8, 16.4), (15.2, 16.4)]), wood, 1.6),
	]
}

/// Cardio: an orange running shoe with a yellow heel and white
/// laces, on a white sole.
pub fn fitness(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let shoe = Shape::Curve {
		from: (2.8, 7.6),
		through: &[
			[(4.4, 9.2), (6.8, 8.8), (8.0, 6.4)],
			[(8.6, 5.2), (10.0, 5.2), (10.7, 6.3)],
			[(12.4, 9.2), (14.6, 11.0), (17.6, 11.6)],
			[(20.6, 12.2), (21.9, 13.6), (21.9, 16.6)],
			[(15.4, 16.6), (8.8, 16.6), (2.3, 16.6)],
			[(1.9, 13.4), (2.0, 10.4), (2.8, 7.6)],
		],
	};
	let sole = Shape::RoundedRect {
		x: 1.6,
		y: 16.2,
		width: 20.8,
		height: 3.6,
		radius: 1.7,
	};
	vec![
		fill(shoe, pick(0xF0_60_2F, 0xFF_8A_5C)),
		stroke(shoe, pick(0xA9_3A_12, 0xC4_55_2B), 1.2),
		fill(
			Shape::Curve {
				from: (2.3, 16.6),
				through: &[
					[(2.0, 14.6), (2.0, 12.8), (2.2, 11.2)],
					[(4.6, 11.6), (6.0, 13.6), (6.2, 16.6)],
				],
			},
			pick(0xFF_C5_3D, 0xFF_D4_66),
		),
		stroke(Shape::Lines(&[(10.0, 10.6), (12.0, 8.9)]), 0xFF_FF_FF, 1.4),
		stroke(Shape::Lines(&[(12.2, 12.4), (14.1, 10.7)]), 0xFF_FF_FF, 1.4),
		stroke(
			Shape::Curve {
				from: (8.6, 14.6),
				through: &[[(11.6, 15.0), (14.0, 14.6), (16.4, 13.4)]],
			},
			pick(0xFF_D9_C7, 0xFF_E9_DF),
			1.4,
		),
		fill(sole, 0xFF_FF_FF),
		stroke(sole, pick(0x4A_55_68, 0xA0_AE_C0), 1.2),
	]
}

/// Strength: a steel dumbbell with blue iron plates.
pub fn strength(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let edge = pick(0x23_35_66, 0x3D_57_99);
	let outer = pick(0x3B_5B_A9, 0x6B_8F_E6);
	let inner = pick(0x4A_70_C8, 0x82_A5_F5);
	let bar = block([6.5, 10.4, 11.0, 3.2], 1.0);
	let left_outer = block([1.6, 7.8, 2.8, 8.4], 1.1);
	let left_inner = block([4.4, 5.2, 3.4, 13.6], 1.3);
	let right_inner = block([16.2, 5.2, 3.4, 13.6], 1.3);
	let right_outer = block([19.6, 7.8, 2.8, 8.4], 1.1);
	vec![
		fill(bar, pick(0xA0_AE_C0, 0xCB_D5_E0)),
		stroke(bar, pick(0x4A_55_68, 0x71_80_96), 1.1),
		fill(left_outer, outer),
		stroke(left_outer, edge, 1.2),
		fill(left_inner, inner),
		stroke(left_inner, edge, 1.2),
		fill(right_inner, inner),
		stroke(right_inner, edge, 1.2),
		fill(right_outer, outer),
		stroke(right_outer, edge, 1.2),
		stroke(Shape::Lines(&[(10.2, 12.0), (13.8, 12.0)]), 0x4A_55_68, 1.2),
	]
}

/// Flow: three teal-to-aqua flowing waves.
pub fn flow(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let top = Shape::Curve {
		from: (2.5, 7.5),
		through: &[
			[(6.5, 4.0), (9.5, 4.0), (12.0, 7.5)],
			[(14.5, 11.0), (17.5, 11.0), (21.5, 7.5)],
		],
	};
	let middle = Shape::Curve {
		from: (2.5, 12.5),
		through: &[
			[(6.5, 9.0), (9.5, 9.0), (12.0, 12.5)],
			[(14.5, 16.0), (17.5, 16.0), (21.5, 12.5)],
		],
	};
	let bottom = Shape::Curve {
		from: (2.5, 17.5),
		through: &[
			[(6.5, 14.0), (9.5, 14.0), (12.0, 17.5)],
			[(14.5, 21.0), (17.5, 21.0), (21.5, 17.5)],
		],
	};
	vec![
		stroke(top, pick(0x14_B8_A6, 0x5E_EA_D4), 2.6),
		stroke(middle, pick(0x0D_94_88, 0x2D_D4_BF), 2.6),
		stroke(bottom, pick(0x0F_76_6E, 0x14_B8_A6), 2.6),
	]
}

/// A view of the calendar, as the menu bar draws it.
fn plan(layout: PlanLayout, dark: bool) -> Vec<Layer> {
	let ink = if dark { 0xF7_FA_FC } else { 0x1A_20_2C };
	let plain = Color {
		a: plan_layout::PLAIN_ALPHA,
		..rgb(ink)
	};
	let parts = layout.parts().iter();
	parts
		.map(|&(shape, paint)| Layer {
			shape,
			paint: Paint::Fill(paint.accent(dark).unwrap_or(plain)),
		})
		.collect()
}

pub fn multi_day(dark: bool) -> Vec<Layer> {
	plan(PlanLayout::MultiDay, dark)
}

pub fn month(dark: bool) -> Vec<Layer> {
	plan(PlanLayout::Month, dark)
}

pub fn week(dark: bool) -> Vec<Layer> {
	plan(PlanLayout::Week, dark)
}

pub fn two_weeks(dark: bool) -> Vec<Layer> {
	plan(PlanLayout::TwoWeeks, dark)
}

pub fn agenda(dark: bool) -> Vec<Layer> {
	plan(PlanLayout::AgendaList, dark)
}

/// Life: its tree in full leaf. The first three layers are the trunk and the two
/// branches, and the rest the leaves.
pub fn life(dark: bool) -> Vec<Layer> {
	let bark = if dark { 0xB0_7A_48 } else { 0x7B_4B_22 };
	let branch = |from, through| stroke(Shape::Curve { from, through }, bark, 1.2);
	let greens = life_tree::colors(dark);
	let mut layers = vec![
		fill(
			Shape::Polygon(&[(11.0, 23.0), (12.9, 23.0), (12.4, 9.0), (11.6, 9.0)]),
			bark,
		),
		branch((11.9, 18.2), &[[(9.97, 17.8), (8.53, 16.27), (7.6, 13.6)]]),
		branch(
			(12.3, 17.2),
			&[[(14.1, 16.93), (15.53, 15.67), (16.6, 13.4)]],
		),
	];
	let leaves = life_tree::LEAVES.into_iter();
	layers.extend(leaves.map(|(x, y, radius, shade)| Layer {
		shape: Shape::Circle { x, y, radius },
		paint: Paint::Fill(greens[shade]),
	}));
	layers
}

/// Timer: the menu bar's stopwatch with some of its time gone. Its crown is the
/// first layer and what has gone is the last but one.
pub fn timer(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let brass = pick(0xD6_8A_12, 0xF2_C1_4E);
	let ink = pick(0x4A_55_68, 0xCB_D5_E0);
	let [x, y] = clock_icon::CENTER;
	let face = Shape::Circle {
		x,
		y,
		radius: clock_icon::FACE_RADIUS,
	};
	let block = |[x, y, width, height]: [f32; 4], radius| {
		fill(
			Shape::RoundedRect {
				x,
				y,
				width,
				height,
				radius,
			},
			brass,
		)
	};
	vec![
		block(clock_icon::CROWN, clock_icon::CROWN_RADIUS),
		block(clock_icon::NECK, 0.0),
		stroke(Shape::Lines(&[(17.9, 5.5), (19.6, 3.8)]), brass, 2.4),
		fill(face, pick(0xDC_EB_F8, 0x2A_43_65)),
		stroke(face, ink, 1.8),
		fill(
			Shape::Polygon(&[
				(12.0, 14.0),
				(12.0, 7.6),
				(13.98, 7.91),
				(15.76, 8.82),
				(17.18, 10.24),
				(18.09, 12.02),
				(18.4, 14.0),
			]),
			pick(0x7C_4D_DB, 0xB7_94_F4),
		),
		fill(Shape::Circle { x, y, radius: 1.5 }, brass),
	]
}

/// Notes: a page with a folded corner and three written lines, which are the last
/// layers.
pub fn notes(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let page = Shape::Polygon(&[
		(5.0, 2.5),
		(14.0, 2.5),
		(19.5, 8.0),
		(19.5, 21.5),
		(5.0, 21.5),
	]);
	let fold = Shape::Polygon(&[(14.0, 2.5), (14.0, 8.0), (19.5, 8.0)]);
	let edge = pick(0x2B_6C_B0, 0x63_B3_ED);
	vec![
		fill(page, 0xFF_FF_FF),
		stroke(page, edge, 1.5),
		fill(fold, pick(0x90_CD_F4, 0xBE_E3_F8)),
		stroke(fold, edge, 1.5),
		stroke(Shape::Lines(&[(8.0, 11.5), (16.5, 11.5)]), 0x71_80_96, 1.5),
		stroke(Shape::Lines(&[(8.0, 14.8), (16.5, 14.8)]), 0x71_80_96, 1.5),
		stroke(Shape::Lines(&[(8.0, 18.1), (13.0, 18.1)]), 0x71_80_96, 1.5),
	]
}

/// People: someone in front of someone else. The first four layers are the one
/// behind.
pub fn people(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let behind = Shape::Curve {
		from: (11.0, 19.0),
		through: &[
			[(11.0, 14.6), (13.4, 12.4), (16.8, 12.4)],
			[(20.2, 12.4), (22.6, 14.6), (22.6, 19.0)],
			[(18.7, 19.0), (14.9, 19.0), (11.0, 19.0)],
		],
	};
	let front = Shape::Curve {
		from: (1.4, 21.5),
		through: &[
			[(1.4, 16.6), (4.2, 14.2), (8.4, 14.2)],
			[(12.6, 14.2), (15.4, 16.6), (15.4, 21.5)],
			[(10.7, 21.5), (6.1, 21.5), (1.4, 21.5)],
		],
	};
	let head = |x, y, radius| Shape::Circle { x, y, radius };
	let (far, near) = (head(16.8, 7.2, 3.4), head(8.4, 8.2, 4.0));
	let skin = (pick(0xE0_A0_70, 0xE8_B4_8A), pick(0x9C_5F_35, 0xA8_6F_45));
	let other = (pick(0xF3_C6_A0, 0xF6_D2_B2), pick(0xB0_74_46, 0xBE_85_58));
	vec![
		fill(behind, pick(0x31_97_95, 0x4F_D1_C5)),
		stroke(behind, pick(0x1D_61_60, 0x2C_90_88), 1.1),
		fill(far, skin.0),
		stroke(far, skin.1, 1.1),
		fill(front, pick(0xD5_3F_8C, 0xF6_87_B3)),
		stroke(front, pick(0x8F_22_5A, 0xB8_4A_80), 1.1),
		fill(near, other.0),
		stroke(near, other.1, 1.1),
	]
}

/// Me: one person in a round frame, whose edge is drawn last, over the
/// shoulders. The two layers before it are the head.
pub fn me(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let frame = Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.8,
	};
	let shoulders = Shape::Curve {
		from: (5.4, 19.0),
		through: &[
			[(5.4, 16.0), (8.2, 14.6), (12.0, 14.6)],
			[(15.8, 14.6), (18.6, 16.0), (18.6, 19.0)],
			[(16.9, 20.7), (14.5, 21.6), (12.0, 21.6)],
			[(9.5, 21.6), (7.1, 20.7), (5.4, 19.0)],
		],
	};
	let head = Shape::Circle {
		x: 12.0,
		y: 9.4,
		radius: 3.6,
	};
	vec![
		fill(frame, pick(0xFB_D3_8D, 0xF6_C4_6A)),
		fill(shoulders, pick(0x5A_67_D8, 0x7F_9C_F5)),
		stroke(shoulders, pick(0x36_3F_96, 0x43_4F_B0), 1.1),
		fill(head, pick(0xE0_A0_70, 0xE8_B4_8A)),
		stroke(head, pick(0x9C_5F_35, 0xA8_6F_45), 1.1),
		stroke(frame, pick(0x9A_5B_12, 0xA8_6A_1C), 1.3),
	]
}

/// A rounded rectangle, from its (x, y, width, height).
fn block([x, y, width, height]: [f32; 4], radius: f32) -> Shape {
	Shape::RoundedRect {
		x,
		y,
		width,
		height,
		radius,
	}
}

fn painted(shape: Shape, color: Color) -> Layer {
	Layer {
		shape,
		paint: Paint::Fill(color),
	}
}

/// The menu bar's calendar page: its header, its two rings, then its days. Each
/// length is multiplied by `scale`.
fn calendar(dark: bool, scale: f32) -> Vec<Layer> {
	let ink = rgb(if dark { 0xF7_FA_FC } else { 0x1A_20_2C });
	let plain = Color {
		a: calendar_page::PLAIN_DAY_ALPHA,
		..ink
	};
	let part = |bounds: [f32; 4], radius: f32, color| {
		painted(block(bounds.map(|at| at * scale), radius * scale), color)
	};
	let [header, ..] = calendar_page::colors(dark);
	let mut layers = vec![part(
		calendar_page::HEADER,
		calendar_page::HEADER_RADIUS,
		header,
	)];
	let rings = calendar_page::RINGS.into_iter();
	layers.extend(rings.map(|ring| part(ring, calendar_page::RING_RADIUS, ink)));
	let days = calendar_page::DAYS.into_iter();
	layers.extend(days.map(|(day, accent)| {
		let color = accent.map_or(plain, |accent| accent.color(dark));
		part(day, calendar_page::DAY_RADIUS, color)
	}));
	layers
}

/// Timeline: the menu bar's calendar page.
pub fn timeline(dark: bool) -> Vec<Layer> {
	calendar(dark, 1.0)
}

/// Tasks: the menu bar's green tile, then its check.
pub fn tasks(dark: bool) -> Vec<Layer> {
	let tile = block([1.8, 1.8, 20.4, 20.4], 5.8);
	vec![
		fill(tile, if dark { 0x1A_A2_5B } else { 0x12_81_4A }),
		stroke(
			Shape::Lines(&[(7.1, 12.0), (10.7, 15.6), (17.3, 8.5)]),
			0xFF_FF_FF,
			2.7,
		),
	]
}

/// The switch between the two: the calendar, with the tasks in its corner. The
/// last three layers are the tasks, and the first of those sets them apart.
pub fn toggle(dark: bool) -> Vec<Layer> {
	let mut layers = calendar(dark, 0.78);
	layers.extend([
		fill(
			block([10.3, 10.3, 13.4, 13.4], 4.2),
			if dark { 0x2D_37_48 } else { 0xFF_FF_FF },
		),
		fill(
			block([11.5, 11.5, 11.0, 11.0], 3.1),
			if dark { 0x1A_A2_5B } else { 0x12_81_4A },
		),
		stroke(
			Shape::Lines(&[(14.4, 17.0), (16.3, 18.9), (19.8, 15.1)]),
			0xFF_FF_FF,
			1.7,
		),
	]);
	layers
}

/// More: the menu bar's four tiles.
pub fn more(dark: bool) -> Vec<Layer> {
	let tiles = MASONRY_TILES.into_iter();
	tiles
		.map(|(item, tile)| painted(block(tile, MASONRY_TILE_RADIUS), item.color(dark)))
		.collect()
}

/// The colors of the two app drawers, row by row, on a light theme and a dark one.
const APPS: [(u32, u32); 9] = [
	(0xC5_30_30, 0xFC_81_81),
	(0xC0_56_21, 0xF6_AD_55),
	(0xB4_6A_0B, 0xF2_C1_4E),
	(0x2F_85_5A, 0x68_D3_91),
	(0x0F_76_6E, 0x4F_D1_C5),
	(0x2B_6C_B0, 0x63_B3_ED),
	(0x43_38_CA, 0x81_8C_F8),
	(0x6B_46_C1, 0xB7_94_F4),
	(0xB8_32_80, 0xF6_87_B3),
];

/// Where the middle of each is.
fn app(index: usize) -> (f32, f32) {
	let along = |place: usize| 4.8 + 7.2 * place as f32;
	(along(index % 3), along(index / 3))
}

fn apps(dark: bool, paint: impl Fn(f32, f32, u32) -> Layer) -> Vec<Layer> {
	let colors = APPS.into_iter().enumerate();
	colors
		.map(|(index, (light, night))| {
			let (x, y) = app(index);
			paint(x, y, if dark { night } else { light })
		})
		.collect()
}

/// Every app: three rows of dots.
pub fn all_apps(dark: bool) -> Vec<Layer> {
	apps(dark, |x, y, color| {
		fill(Shape::Circle { x, y, radius: 2.8 }, color)
	})
}

/// The apps without a button: the same dots, hollow.
pub fn other_apps(dark: bool) -> Vec<Layer> {
	apps(dark, |x, y, color| {
		stroke(Shape::Circle { x, y, radius: 2.0 }, color, 1.6)
	})
}

/// For each slider of the menu bar's picture: its active track, then the rest of
/// it.
const TRACKS: [&[(f32, f32)]; 4] = {
	use settings_sliders::SLIDERS;
	const TOP: Slider = SLIDERS[0];
	const BOTTOM: Slider = SLIDERS[1];
	[
		&[(TOP.active_track().0, TOP.y), (TOP.active_track().1, TOP.y)],
		&[(TOP.rest_track().0, TOP.y), (TOP.rest_track().1, TOP.y)],
		&[
			(BOTTOM.active_track().0, BOTTOM.y),
			(BOTTOM.active_track().1, BOTTOM.y),
		],
		&[
			(BOTTOM.rest_track().0, BOTTOM.y),
			(BOTTOM.rest_track().1, BOTTOM.y),
		],
	]
};

/// Settings: the menu bar's two sliders, each of them its active track, the rest
/// of it, and its knob.
pub fn settings(dark: bool) -> Vec<Layer> {
	let ink = rgb(if dark { 0xF7_FA_FC } else { 0x1A_20_2C });
	let line = |shape, color| Layer {
		shape,
		paint: Paint::Stroke {
			color,
			width: settings_sliders::STROKE_WIDTH,
		},
	};
	let accents = settings_sliders::colors(dark);
	let sliders = settings_sliders::SLIDERS.into_iter().zip(accents);
	sliders
		.enumerate()
		.flat_map(|(index, (slider, accent))| {
			let knob = Shape::Circle {
				x: slider.knob_x,
				y: slider.y,
				radius: settings_sliders::KNOB_RADIUS,
			};
			[
				line(Shape::Lines(TRACKS[2 * index]), accent),
				line(Shape::Lines(TRACKS[2 * index + 1]), ink),
				line(knob, accent),
			]
		})
		.collect()
}

/// Clock: a clock for the wall. Its two hands are the third and fourth layers,
/// the hour first.
pub fn clock(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let circle = |radius| Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius,
	};
	let ink = pick(0x2D_37_48, 0xED_F2_F7);
	vec![
		fill(circle(9.6), pick(0xF3_EC_FC, 0x3C_2A_5E)),
		stroke(circle(9.6), pick(0x75_44_A5, 0xC7_A8_ED), 2.2),
		stroke(Shape::Lines(&[(12.0, 12.0), (15.6, 14.1)]), ink, 2.1),
		stroke(Shape::Lines(&[(12.0, 12.0), (12.0, 5.9)]), ink, 1.7),
		fill(circle(1.4), pick(0xD6_8A_12, 0xF2_C1_4E)),
	]
}

/// Alarms: a red alarm clock with two brass bells.
pub fn alarms(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let circle = |x, y, radius| Shape::Circle { x, y, radius };
	let foot = pick(0x4A_55_68, 0xCB_D5_E0);
	let brass = pick(0xD6_8A_12, 0xF2_C1_4E);
	vec![
		stroke(Shape::Lines(&[(7.0, 19.0), (5.2, 21.6)]), foot, 2.0),
		stroke(Shape::Lines(&[(17.0, 19.0), (18.8, 21.6)]), foot, 2.0),
		fill(circle(5.7, 5.6, 3.3), brass),
		fill(circle(18.3, 5.6, 3.3), brass),
		fill(circle(12.0, 13.0, 8.6), pick(0xD6_3A_3A, 0xF5_7A_7A)),
		fill(circle(12.0, 13.0, 6.2), 0xFF_FF_FF),
		stroke(
			Shape::Lines(&[(12.0, 9.2), (12.0, 13.0), (14.7, 14.6)]),
			0x2D_37_48,
			1.7,
		),
	]
}

/// Notepad: a yellow pad bound at the top. The third layer is its first sheet and
/// the two after it what is written there. The last two are the rings.
pub fn notepad(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let pad = block([4.0, 3.8, 16.0, 18.2], 2.2);
	let ring = |x| Shape::RoundedRect {
		x,
		y: 1.8,
		width: 2.0,
		height: 4.6,
		radius: 1.0,
	};
	let steel = pick(0x4A_55_68, 0xCB_D5_E0);
	vec![
		fill(pad, pick(0xE0_9A_1B, 0xD9_9A_2B)),
		stroke(pad, pick(0x9A_62_08, 0xB0_7A_1C), 1.2),
		fill(
			block([5.4, 5.4, 13.2, 15.0], 1.2),
			pick(0xFF_E9_A8, 0xFF_E3_94),
		),
		stroke(Shape::Lines(&[(8.0, 11.2), (16.0, 11.2)]), 0x8A_6A_1E, 1.5),
		stroke(Shape::Lines(&[(8.0, 15.4), (13.0, 15.4)]), 0x8A_6A_1E, 1.5),
		fill(ring(7.6), steel),
		fill(ring(14.4), steel),
	]
}

/// Brain dump: a thought cloud, then the two bubbles that lead to it, the nearer
/// one first.
pub fn brain_dump(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let cloud = Shape::Curve {
		from: (6.6, 15.6),
		through: &[
			[(3.8, 15.6), (2.0, 13.8), (2.0, 11.5)],
			[(2.0, 9.3), (3.6, 7.6), (5.8, 7.4)],
			[(6.4, 4.6), (8.8, 2.6), (11.8, 2.6)],
			[(14.9, 2.6), (17.4, 4.5), (18.0, 7.3)],
			[(20.4, 7.5), (22.0, 9.3), (22.0, 11.5)],
			[(22.0, 13.8), (20.2, 15.6), (17.6, 15.6)],
			[(13.9, 15.6), (10.3, 15.6), (6.6, 15.6)],
		],
	};
	let bubble = |x, y, radius| Shape::Circle { x, y, radius };
	let edge = pick(0x6B_46_C1, 0xA9_84_EC);
	vec![
		fill(cloud, pick(0xD3_C3_F7, 0xD9_CB_FA)),
		stroke(cloud, edge, 1.6),
		fill(bubble(8.2, 18.9, 1.8), edge),
		fill(bubble(5.2, 21.7, 1.2), edge),
	]
}

/// Dashboards: a panel, then the three bars of its chart.
pub fn dashboards(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let bar = |x, height| block([x, 18.0 - height, 3.0, height], 0.9);
	vec![
		fill(FRAME, pick(0xF7_FA_FC, 0x2D_37_48)),
		stroke(FRAME, pick(0x71_80_96, 0xCB_D5_E0), FRAME_WIDTH),
		fill(bar(6.3, 5.4), pick(0x2B_6C_B0, 0x63_B3_ED)),
		fill(bar(10.5, 11.2), pick(0xE6_76_17, 0xF6_99_3F)),
		fill(bar(14.7, 8.0), pick(0x2F_85_5A, 0x68_D3_91)),
	]
}

/// Measurements: a yellow ruler, then its marks from left to right.
pub fn measurements(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let ruler = block([1.4, 7.0, 21.2, 10.0], 1.8);
	let ink = 0x5C_45_06;
	vec![
		fill(ruler, pick(0xF6_C9_45, 0xFF_D8_6B)),
		stroke(ruler, pick(0x9A_6F_08, 0xB9_8A_1E), 1.4),
		stroke(Shape::Lines(&[(5.4, 7.6), (5.4, 10.6)]), ink, 1.4),
		stroke(Shape::Lines(&[(9.8, 7.6), (9.8, 12.6)]), ink, 1.4),
		stroke(Shape::Lines(&[(14.2, 7.6), (14.2, 10.6)]), ink, 1.4),
		stroke(Shape::Lines(&[(18.6, 7.6), (18.6, 12.6)]), ink, 1.4),
	]
}

/// Travel: a red map pin, over the spot on the ground that it marks.
pub fn travel(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let pin = Shape::Curve {
		from: (12.0, 21.2),
		through: &[
			[(8.2, 16.8), (5.0, 13.4), (5.0, 9.2)],
			[(5.0, 5.2), (8.1, 2.2), (12.0, 2.2)],
			[(15.9, 2.2), (19.0, 5.2), (19.0, 9.2)],
			[(19.0, 13.4), (15.8, 16.8), (12.0, 21.2)],
		],
	};
	vec![
		stroke(
			Shape::Lines(&[(8.0, 21.6), (16.0, 21.6)]),
			pick(0x0F_76_6E, 0x4F_D1_C5),
			2.0,
		),
		fill(pin, pick(0xE5_48_4D, 0xF2_66_6A)),
		stroke(pin, pick(0xA8_24_2C, 0xB9_3A_40), 1.2),
		fill(
			Shape::Circle {
				x: 12.0,
				y: 9.2,
				radius: 2.8,
			},
			0xFF_FF_FF,
		),
	]
}

/// Routines: a sun, and the arrow that comes back around it, whose head is the
/// last layer.
pub fn routines(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let arrow = pick(0x43_38_CA, 0x81_8C_F8);
	vec![
		fill(
			Shape::Circle {
				x: 12.0,
				y: 12.0,
				radius: 3.9,
			},
			pick(0xF5_A6_23, 0xFF_C8_57),
		),
		stroke(
			Shape::Arc {
				x: 12.0,
				y: 12.0,
				radius: 8.4,
				from: 40.0,
				to: 318.0,
			},
			arrow,
			2.6,
		),
		fill(
			Shape::Polygon(&[(21.6, 2.6), (21.6, 9.8), (14.4, 9.8)]),
			arrow,
		),
	]
}

/// About: a lowercase i in an orange circle, with its dot last.
pub fn about(dark: bool) -> Vec<Layer> {
	let circle = |y, radius| Shape::Circle { x: 12.0, y, radius };
	vec![
		fill(
			circle(12.0, 10.0),
			if dark { 0xED_8A_3C } else { 0xD0_61_1F },
		),
		stroke(Shape::Lines(&[(12.0, 11.4), (12.0, 17.0)]), 0xFF_FF_FF, 2.4),
		fill(circle(7.3, 1.5), 0xFF_FF_FF),
	]
}

/// Sleep: a crescent moon with two stars in its hollow.
pub fn sleep(dark: bool) -> Vec<Layer> {
	let pick = |light: u32, night: u32| if dark { night } else { light };
	let moon = Shape::Curve {
		from: (20.97, 12.8),
		through: &[
			[(20.6, 17.4), (16.7, 21.0), (12.0, 21.0)],
			[(7.03, 21.0), (3.0, 16.97), (3.0, 12.0)],
			[(3.0, 7.3), (6.6, 3.4), (11.21, 3.03)],
			[(8.98, 5.79), (9.19, 9.79), (11.7, 12.3)],
			[(14.21, 14.81), (18.21, 15.03), (20.97, 12.8)],
		],
	};
	let star = |x, y, radius| Shape::Circle { x, y, radius };
	let stars = pick(0x5A_67_D8, 0x9F_B4_FF);
	vec![
		fill(moon, pick(0xFB_D0_5A, 0xF6_D0_6A)),
		stroke(moon, pick(0x9A_62_08, 0xB0_7A_1C), 1.3),
		fill(star(16.4, 7.4, 1.5), stars),
		fill(star(20.4, 4.6, 1.0), stars),
	]
}

/// Draws a picture's layers for a dark or light theme.
pub type Picture = fn(bool) -> Vec<Layer>;

/// Every picture painted in layers, by the name the phone's stylesheet gives
/// its colors: `--footer-{name}-{layer}`.
pub const LAYERED: [(&str, Picture); 40] = [
	("logs", logs),
	("multimedia", multimedia),
	("voice", voice),
	("text", paste_text),
	("camera", camera),
	("upload", upload),
	("habits", habits),
	("food", food),
	("recipe", recipe),
	("screen-time", screen_time),
	("fitness", fitness),
	("strength", strength),
	("flow", flow),
	("multi-day", multi_day),
	("month", month),
	("agenda", agenda),
	("life", life),
	("timer", timer),
	("notes", notes),
	("people", people),
	("me", me),
	("week", week),
	("two-weeks", two_weeks),
	("timeline", timeline),
	("tasks", tasks),
	("toggle", toggle),
	("more", more),
	("all-apps", all_apps),
	("other-apps", other_apps),
	("settings", settings),
	("clock", clock),
	("alarms", alarms),
	("notepad", notepad),
	("brain-dump", brain_dump),
	("dashboards", dashboards),
	("measurements", measurements),
	("travel", travel),
	("routines", routines),
	("about", about),
	("sleep", sleep),
];

/// The hand is filled in an emoji's yellow on either theme, and outlined in
/// a deeper gold that keeps its fingers apart.
pub fn manual_color(dark: bool) -> Color {
	rgb(if dark { 0xE0_A8_2E } else { 0xC2_8A_0E })
}

pub const MANUAL_FILL: Color = rgb(0xFF_CC_4D);

const fn rgb(rgb: u32) -> Color {
	Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Multimedia entry: a framed picture of a sun over a hill.
pub const MULTIMEDIA: &[Shape] = &[
	Shape::RoundedRect {
		x: 3.0,
		y: 3.0,
		width: 18.0,
		height: 18.0,
		radius: 2.5,
	},
	Shape::Circle {
		x: 8.5,
		y: 8.5,
		radius: 2.0,
	},
	Shape::Lines(&[(6.0, 21.0), (15.0, 12.0), (21.0, 18.0)]),
];

/// Manual entry: an open hand, four fingers up and the thumb out to the left.
pub const MANUAL: &[Shape] = &[
	// Index finger.
	Shape::Lines(&[(6.0, 14.0), (6.0, 6.0)]),
	fingertip(8.0, 6.0),
	// Middle finger, then the ring finger, each sharing an edge with the last.
	Shape::Lines(&[(10.0, 11.0), (10.0, 4.0)]),
	fingertip(12.0, 4.0),
	Shape::Lines(&[(14.0, 4.0), (14.0, 11.0)]),
	fingertip(16.0, 6.0),
	Shape::Lines(&[(18.0, 6.0), (18.0, 12.0)]),
	// Little finger, running down into the heel of the hand.
	fingertip(20.0, 9.0),
	Shape::Lines(&[(22.0, 9.0), (22.0, 14.0)]),
	Shape::Arc {
		x: 14.0,
		y: 14.0,
		radius: 8.0,
		from: 0.0,
		to: 90.0,
	},
	Shape::Lines(&[(14.0, 22.0), (12.0, 22.0)]),
	Shape::Arc {
		x: 12.0,
		y: 14.0,
		radius: 8.0,
		from: 90.0,
		to: 135.0,
	},
	// The thumb, out along the diagonal and back in to the index finger.
	Shape::Lines(&[(6.34, 19.66), (2.8, 16.12)]),
	Shape::Arc {
		x: 4.21,
		y: 14.71,
		radius: 2.0,
		from: 135.0,
		to: 315.0,
	},
	Shape::Lines(&[(5.62, 13.3), (7.0, 14.68)]),
];

/// The hand's silhouette, to fill beneath [`MANUAL`]'s strokes: up and over
/// each fingertip from the index finger, round the heel and the thumb.
pub const MANUAL_PALM: &[Shape] = &[
	Shape::Lines(&[(6.0, 14.0), (6.0, 6.0)]),
	fingertip(8.0, 6.0),
	Shape::Lines(&[(10.0, 6.0), (10.0, 4.0)]),
	fingertip(12.0, 4.0),
	Shape::Lines(&[(14.0, 4.0), (14.0, 6.0)]),
	fingertip(16.0, 6.0),
	Shape::Lines(&[(18.0, 6.0), (18.0, 9.0)]),
	MANUAL[7],
	MANUAL[8],
	MANUAL[9],
	MANUAL[10],
	MANUAL[11],
	MANUAL[12],
	MANUAL[13],
	MANUAL[14],
];

/// The points along a run of lines and arcs, each picking up where the last
/// left off, for filling as one closed shape.
pub fn outline(shapes: &[Shape]) -> Vec<(f32, f32)> {
	/// Enough steps that the stroke over the edge hides the corners.
	const STEP_DEGREES: f32 = 15.0;
	let mut points = Vec::new();
	for shape in shapes {
		match *shape {
			Shape::Lines(through) | Shape::Polygon(through) => points.extend_from_slice(through),
			Shape::Arc {
				x,
				y,
				radius,
				from,
				to,
			} => {
				let steps = ((to - from).abs() / STEP_DEGREES).ceil().max(1.0) as u16;
				for step in 0..=steps {
					let degrees = from + (to - from) * f32::from(step) / f32::from(steps);
					let (sin, cos) = degrees.to_radians().sin_cos();
					points.push((x + radius * cos, y + radius * sin));
				}
			}
			Shape::Circle { .. } | Shape::RoundedRect { .. } | Shape::Curve { .. } => {}
		}
	}
	points
}

/// The rounded top of a finger two units either side of `x`.
const fn fingertip(x: f32, y: f32) -> Shape {
	Shape::Arc {
		x,
		y,
		radius: 2.0,
		from: 180.0,
		to: 360.0,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Where each stroke starts and ends, for checking that they meet.
	fn ends(shape: Shape) -> Option<((f32, f32), (f32, f32))> {
		match shape {
			Shape::Lines(points) => Some((points[0], points[points.len() - 1])),
			Shape::Arc {
				x,
				y,
				radius,
				from,
				to,
			} => {
				let at = |degrees: f32| {
					let (sin, cos) = degrees.to_radians().sin_cos();
					(x + radius * cos, y + radius * sin)
				};
				Some((at(from), at(to)))
			}
			_ => None,
		}
	}

	#[test]
	fn the_palm_runs_unbroken_and_comes_back_to_where_it_began() {
		for pair in MANUAL_PALM.windows(2) {
			let (_, end) = ends(pair[0]).unwrap();
			let (start, _) = ends(pair[1]).unwrap();
			assert!(
				(end.0 - start.0).abs() < 0.02 && (end.1 - start.1).abs() < 0.02,
				"{:?} ends at {end:?} but {:?} starts at {start:?}",
				pair[0],
				pair[1],
			);
		}
		let points = outline(MANUAL_PALM);
		let (first, last) = (points[0], points[points.len() - 1]);
		assert!((first.0 - last.0).hypot(first.1 - last.1) < 1.5);
	}

	#[test]
	fn the_logs_fill_the_same_square_as_the_multimedia_picture() {
		assert_eq!(LOGS[0], MULTIMEDIA[0]);
		assert_eq!(logs(false)[0].shape, MULTIMEDIA[0]);
		assert_eq!(multimedia(false)[0].shape, MULTIMEDIA[0]);
	}

	#[test]
	fn the_colored_pictures_keep_their_shapes_on_either_theme() {
		for (_, pictures) in LAYERED {
			let shapes = |dark| {
				pictures(dark)
					.into_iter()
					.map(|layer| layer.shape)
					.collect::<Vec<_>>()
			};
			assert_eq!(shapes(false), shapes(true));
		}
	}

	#[test]
	fn the_colored_pictures_end_on_their_frame() {
		for layers in [logs(false), multimedia(false)] {
			let last = layers.last().unwrap();
			assert_eq!(last.shape, FRAME);
			assert!(matches!(last.paint, Paint::Stroke { .. }));
		}
	}

	#[test]
	fn the_hands_outline_runs_unbroken_from_the_little_finger_to_the_thumb() {
		// From the little finger's tip round the heel to the thumb's knuckle.
		let outline = &MANUAL[7..];
		for pair in outline.windows(2) {
			let (_, end) = ends(pair[0]).unwrap();
			let (start, _) = ends(pair[1]).unwrap();
			assert!(
				(end.0 - start.0).abs() < 0.02 && (end.1 - start.1).abs() < 0.02,
				"{:?} ends at {end:?} but {:?} starts at {start:?}",
				pair[0],
				pair[1],
			);
		}
	}
}

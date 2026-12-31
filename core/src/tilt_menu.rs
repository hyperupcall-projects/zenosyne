//! The menu that holding the power button shows on the phone: eight buttons,
//! two across and four down. Keeping the phone tilted toward one opens it.
//!
//! Android draws it itself, as it has to be there before the app is.
//! [`snapshot`] is everything that takes: `dioxus/src/app/tilt_menu.rs` writes
//! it to a file, and `android/kotlin/dev/kofler/zenosyne/assist` reads it. The
//! tilting is worked out there too, in `TiltGrid.kt`.

use serde::{Deserialize, Serialize};

use crate::calendar::colors;
use crate::config::CalendarSettings;
use crate::footer::{self, Paint};
use crate::more_menu::{Item, Shape};
use crate::quick_menu::{Choice, Page, QuickAction};
use crate::theme::{self, Elevation};
use iced_core::Color;

pub const COLUMNS: usize = 2;
pub const ROWS: usize = 4;
pub const BUTTONS: usize = COLUMNS * ROWS;

/// How far the phone has to be tilted to reach a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tilt {
	#[serde(rename = "far")]
	Low,
	#[default]
	Medium,
	#[serde(rename = "slight")]
	High,
}

impl Tilt {
	pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

	/// What the usual angles are multiplied by.
	pub fn scale(self) -> f32 {
		match self {
			Self::Low => 1.5,
			Self::Medium => 1.0,
			Self::High => 0.65,
		}
	}
}

impl std::fmt::Display for Tilt {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Low => "Low",
			Self::Medium => "Medium",
			Self::High => "High",
		})
	}
}

/// How soon a button opens while the phone is kept tilted toward it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
	Slow,
	#[default]
	Medium,
	Fast,
}

impl Speed {
	pub const ALL: [Self; 3] = [Self::Slow, Self::Medium, Self::Fast];

	pub fn millis(self) -> u32 {
		match self {
			Self::Slow => 1200,
			Self::Medium => 700,
			Self::Fast => 400,
		}
	}
}

impl std::fmt::Display for Speed {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Slow => "Slow",
			Self::Medium => "Medium",
			Self::Fast => "Fast",
		})
	}
}

/// The menu as it is kept, for every phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TiltMenu {
	pub on: bool,
	pub tilt: Tilt,
	pub speed: Speed,
	/// What each button opens or adds, row by row from the top left.
	pub buttons: [Choice; BUTTONS],
}

/// What the buttons do until someone chooses otherwise.
pub const USUAL: [Choice; BUTTONS] = [
	Choice::Open(Page::Food),
	Choice::Open(Page::Habits),
	Choice::Open(Page::Fitness),
	Choice::Open(Page::Timer),
	Choice::Open(Page::Agenda),
	Choice::Open(Page::Notes),
	Choice::Open(Page::Life),
	Choice::Open(Page::ScreenTime),
];

impl Default for TiltMenu {
	fn default() -> Self {
		Self {
			on: true,
			tilt: Tilt::default(),
			speed: Speed::default(),
			buttons: USUAL,
		}
	}
}

/// A change made to the menu in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
	On(bool),
	Tilt(Tilt),
	Speed(Speed),
	/// Give a button something else to do. If another one does it already, the
	/// two trade.
	Choose(usize, Choice),
	/// The usual buttons again.
	Reset,
}

impl TiltMenu {
	pub fn edit(&mut self, edit: Edit) {
		match edit {
			Edit::On(on) => self.on = on,
			Edit::Tilt(tilt) => self.tilt = tilt,
			Edit::Speed(speed) => self.speed = speed,
			Edit::Choose(index, choice) => {
				let Some(before) = self.buttons.get(index).copied() else {
					return;
				};
				if let Some(other) = self.place(choice) {
					self.buttons[other] = before;
				}
				self.buttons[index] = choice;
			}
			Edit::Reset => self.buttons = USUAL,
		}
	}

	/// The first button that does this.
	pub fn place(&self, choice: Choice) -> Option<usize> {
		self.buttons.iter().position(|other| *other == choice)
	}
}

/// Where a button is, to be read out.
pub fn position(index: usize) -> String {
	let side = if index.is_multiple_of(COLUMNS) {
		"left"
	} else {
		"right"
	};
	format!("Row {}, {side}", index / COLUMNS + 1)
}

/// Everything Android needs to show the menu.
#[derive(Debug, PartialEq, Serialize)]
pub struct Snapshot {
	on: bool,
	tilt: f32,
	/// For how many milliseconds a button is tilted toward before it opens.
	hold: u32,
	/// Whether the button tilted toward may grow.
	animate: bool,
	panel: Surface,
	button: Surface,
	buttons: Vec<Button>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Surface {
	radius: f32,
	shadow_y: f32,
	shadow_blur: f32,
	shadow_light: f32,
	shadow_dark: f32,
}

impl Surface {
	fn new(radius: f32, shadow: Elevation) -> Self {
		Self {
			radius,
			shadow_y: shadow.y,
			shadow_blur: shadow.blur,
			shadow_light: shadow.color(false).a,
			shadow_dark: shadow.color(true).a,
		}
	}
}

#[derive(Debug, PartialEq, Serialize)]
struct Button {
	/// What comes back when it is chosen. See [`chosen`].
	choice: Choice,
	name: &'static str,
	label: &'static str,
	/// The corner and the side of the square its picture is drawn in.
	corner: f32,
	side: f32,
	layers: Vec<Layer>,
}

/// One shape of a picture, back to front.
#[derive(Debug, PartialEq, Serialize)]
struct Layer {
	/// SVG path data using only absolute `M`, `L`, `C` and `Z`.
	path: String,
	/// How wide its line is. Without one it is filled.
	#[serde(skip_serializing_if = "Option::is_none")]
	width: Option<f32>,
	light: String,
	dark: String,
}

pub fn snapshot(menu: &TiltMenu, calendar: &CalendarSettings, animate: bool) -> Snapshot {
	Snapshot {
		on: menu.on,
		tilt: menu.tilt.scale(),
		hold: menu.speed.millis(),
		animate,
		panel: Surface::new(theme::RADIUS_CARD, theme::MENU),
		button: Surface::new(theme::RADIUS_CONTROL, theme::BUTTON),
		buttons: menu
			.buttons
			.iter()
			.map(|choice| button(*choice, calendar))
			.collect(),
	}
}

/// The choice that Android wrote when a button was chosen.
pub fn chosen(text: &str) -> Option<Choice> {
	serde_json::from_value(text.into()).ok()
}

fn button(choice: Choice, calendar: &CalendarSettings) -> Button {
	let kind = match choice {
		Choice::Add(QuickAction::Task) => Some((calendar.task_event_color(), TASK)),
		Choice::Add(QuickAction::Event) => Some((colors::DEFAULT_EVENT, EVENT)),
		Choice::Add(QuickAction::TimeBlock) => Some((calendar.time_block_color(), TIME_BLOCK)),
		Choice::Add(QuickAction::Habit) => Some((calendar.habit_color(), Item::Habits.picture())),
		_ => None,
	};
	let (corner, side, layers) = match (choice, kind) {
		(_, Some((color, glyph))) => (DISC.0, DISC.1, disc(color, glyph)),
		(Choice::Open(page), _) => (0.0, GRID, painted(page.picture())),
		(Choice::Add(action), _) => (0.0, GRID, capture(action)),
	};
	Button {
		choice,
		name: choice.name(),
		label: choice.label(),
		corner,
		side,
		layers,
	}
}

/// The square nearly every picture is drawn in.
const GRID: f32 = 24.0;
/// The corner and side of the one around a disc, which goes past that.
const DISC: (f32, f32) = (-6.0, 36.0);

/// A check in a circle, for a new task.
const TASK: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Lines(&[(8.0, 12.3), (11.0, 15.2), (16.2, 9.4)]),
];

/// A calendar's page, for a new event.
const EVENT: &[Shape] = &[
	Shape::RoundedRect {
		x: 4.0,
		y: 5.0,
		width: 16.0,
		height: 15.0,
		radius: 2.0,
	},
	Shape::Lines(&[(4.0, 10.0), (20.0, 10.0)]),
	Shape::Lines(&[(8.0, 3.0), (8.0, 6.0)]),
	Shape::Lines(&[(16.0, 3.0), (16.0, 6.0)]),
];

/// A clock, for a new time block.
const TIME_BLOCK: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Lines(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]),
];

fn painted(picture: footer::Picture) -> Vec<Layer> {
	let layers = picture(false).into_iter().zip(picture(true));
	layers
		.map(|(light, dark)| Layer {
			path: path_data(light.shape),
			width: match light.paint {
				Paint::Fill(_) => None,
				Paint::Stroke { width, .. } => Some(width),
			},
			light: hex(light.paint.color()),
			dark: hex(dark.paint.color()),
		})
		.collect()
}

/// What an item is added from, as in the From media list.
fn capture(action: QuickAction) -> Vec<Layer> {
	match action {
		QuickAction::Voice => painted(footer::voice),
		QuickAction::Text => painted(footer::paste_text),
		QuickAction::Picture => painted(footer::camera),
		QuickAction::Upload => painted(footer::upload),
		_ => hand(),
	}
}

/// The hand on the footer's Add button.
fn hand() -> Vec<Layer> {
	let palm = footer::outline(footer::MANUAL_PALM);
	let palm = Layer {
		path: format!("{} Z", through(&palm)),
		width: None,
		light: hex(footer::MANUAL_FILL),
		dark: hex(footer::MANUAL_FILL),
	};
	let lines = footer::MANUAL.iter().map(|shape| Layer {
		path: path_data(*shape),
		width: Some(2.0),
		light: hex(footer::manual_color(false)),
		dark: hex(footer::manual_color(true)),
	});
	std::iter::once(palm).chain(lines).collect()
}

/// A kind of item's glyph on a disc of its color.
fn disc(color: Color, glyph: &[Shape]) -> Vec<Layer> {
	let ink = hex(colors::on_color(color));
	let back = Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 18.0,
	};
	let back = Layer {
		path: path_data(back),
		width: None,
		light: hex(color),
		dark: hex(color),
	};
	let glyph = glyph.iter().map(|shape| Layer {
		path: path_data(*shape),
		width: Some(2.0),
		light: ink.clone(),
		dark: ink.clone(),
	});
	std::iter::once(back).chain(glyph).collect()
}

fn hex(color: Color) -> String {
	let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"#{:02x}{:02x}{:02x}",
		channel(color.r),
		channel(color.g),
		channel(color.b)
	)
}

fn through(points: &[(f32, f32)]) -> String {
	let steps = points.iter().enumerate().map(|(index, (x, y))| {
		let letter = if index == 0 { 'M' } else { 'L' };
		format!("{letter}{x} {y}")
	});
	steps.collect::<Vec<_>>().join(" ")
}

/// The curves of an arc, clockwise in degrees, each a quarter turn at most.
fn arc(x: f32, y: f32, radius: f32, from: f32, to: f32) -> String {
	let pieces = ((to - from) / 90.0).ceil().max(1.0);
	let turn = ((to - from) / pieces).to_radians();
	// How far along its tangent each control point is.
	let reach = radius * 4.0 / 3.0 * (turn / 4.0).tan();
	let mut path = Vec::new();
	for piece in 0..pieces as usize {
		let start = from.to_radians() + turn * piece as f32;
		let ((sin, cos), (end_sin, end_cos)) = (start.sin_cos(), (start + turn).sin_cos());
		path.push(format!(
			"C{} {} {} {} {} {}",
			x + radius * cos - reach * sin,
			y + radius * sin + reach * cos,
			x + radius * end_cos + reach * end_sin,
			y + radius * end_sin - reach * end_cos,
			x + radius * end_cos,
			y + radius * end_sin,
		));
	}
	path.join(" ")
}

/// A shape as path data that Android's side of the app reads, which knows no
/// arcs.
fn path_data(shape: Shape) -> String {
	match shape {
		Shape::Lines(points) => through(points),
		Shape::Polygon(points) => format!("{} Z", through(points)),
		Shape::Circle { x, y, radius } => {
			format!("M{} {y} {} Z", x + radius, arc(x, y, radius, 0.0, 360.0))
		}
		Shape::Arc {
			x,
			y,
			radius,
			from,
			to,
		} => {
			let (sin, cos) = from.to_radians().sin_cos();
			format!(
				"M{} {} {}",
				x + radius * cos,
				y + radius * sin,
				arc(x, y, radius, from, to)
			)
		}
		Shape::RoundedRect {
			x,
			y,
			width,
			height,
			radius,
		} => {
			let (left, top) = (x + radius, y + radius);
			let (right, bottom) = (x + width - radius, y + height - radius);
			format!(
				"M{left} {y} L{right} {y} {} L{} {bottom} {} L{left} {} {} L{x} {top} {} Z",
				arc(right, top, radius, -90.0, 0.0),
				x + width,
				arc(right, bottom, radius, 0.0, 90.0),
				y + height,
				arc(left, bottom, radius, 90.0, 180.0),
				arc(left, top, radius, 180.0, 270.0),
			)
		}
		Shape::Curve { from, through } => {
			let mut path = format!("M{} {}", from.0, from.1);
			for [(ax, ay), (bx, by), (x, y)] in through {
				path += &format!(" C{ax} {ay} {bx} {by} {x} {y}");
			}
			path
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::marks::{Step, steps};

	#[test]
	fn a_button_given_what_another_has_trades_with_it() {
		let mut menu = TiltMenu::default();
		let voice = Choice::Add(QuickAction::Voice);
		menu.edit(Edit::Choose(2, voice));
		assert_eq!(menu.buttons[2], voice);
		assert_eq!(menu.place(Choice::Open(Page::Fitness)), None);
		menu.edit(Edit::Choose(7, voice));
		assert_eq!(menu.buttons[7], voice);
		assert_eq!(menu.buttons[2], Choice::Open(Page::ScreenTime));
		menu.edit(Edit::Choose(7, voice));
		assert_eq!(menu.buttons[7], voice);
		// There is no ninth.
		menu.edit(Edit::Choose(BUTTONS, Choice::Open(Page::Month)));
		assert_eq!(menu.place(Choice::Open(Page::Month)), None);
		menu.edit(Edit::On(false));
		menu.edit(Edit::Reset);
		assert_eq!(menu.buttons, USUAL);
		assert!(!menu.on, "only the buttons go back");
	}

	#[test]
	fn no_two_of_the_usual_buttons_do_the_same() {
		for (index, choice) in USUAL.iter().enumerate() {
			assert_eq!(TiltMenu::default().place(*choice), Some(index));
		}
	}

	#[test]
	fn a_button_is_found_by_its_row_and_side() {
		assert_eq!(position(0), "Row 1, left");
		assert_eq!(position(7), "Row 4, right");
	}

	#[test]
	fn old_tilt_settings_keep_their_sensitivity() {
		for (stored, sensitivity) in [
			("far", Tilt::Low),
			("medium", Tilt::Medium),
			("slight", Tilt::High),
		] {
			let old = serde_json::json!({"tilt": stored, "wait": "long"});
			let menu: TiltMenu = serde_json::from_value(old).unwrap();
			assert_eq!(menu.tilt, sensitivity);
			assert_eq!(menu.speed, Speed::Medium, "from before there was one");
			assert_eq!(
				snapshot(&menu, &CalendarSettings::default(), true).tilt,
				sensitivity.scale()
			);
		}
	}

	#[test]
	fn a_faster_menu_opens_a_button_sooner() {
		let hold = |speed| {
			let mut menu = TiltMenu::default();
			menu.edit(Edit::Speed(speed));
			snapshot(&menu, &CalendarSettings::default(), true).hold
		};
		let [slow, medium, fast] = Speed::ALL.map(hold);
		assert!(slow > medium && medium > fast);
	}

	#[test]
	fn the_menu_is_kept_in_the_database() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		let mut menu = TiltMenu::default();
		for edit in [
			Edit::On(false),
			Edit::Tilt(Tilt::High),
			Edit::Speed(Speed::Fast),
			Edit::Choose(0, Choice::Add(QuickAction::Event)),
		] {
			menu.edit(edit);
		}
		crate::settings::update(&path, |config: &mut crate::config::Config| {
			assert_eq!(config.mobile.power_menu, TiltMenu::default());
			config.mobile.power_menu = menu.clone();
		})
		.unwrap();
		let load = || crate::settings::load::<crate::config::Config>(&path, |_| {}).unwrap();
		assert_eq!(load().value.mobile.power_menu, menu);

		// One that a newer version stored puts the menu back and nothing else.
		let unknown = serde_json::json!({"mobile": {
			"power_menu": {"buttons": ["hologram"]}, "quick_menu_right": [["life"]],
		}});
		crate::settings::save(&path, &serde_json::json!({}), &unknown).unwrap();
		let mobile = load().value.mobile;
		assert_eq!(mobile.power_menu, TiltMenu::default());
		assert_eq!(mobile.right.counts(), [1]);
	}

	#[test]
	fn what_android_sends_back_is_the_button_it_was_given() {
		for choice in Choice::all() {
			let sent = serde_json::to_value(choice).unwrap();
			assert_eq!(chosen(sent.as_str().unwrap()), Some(choice));
		}
		assert_eq!(chosen("hologram"), None);
		assert_eq!(chosen(""), None);
	}

	#[test]
	fn every_picture_is_drawn_inside_its_square_with_nothing_left_out() {
		let calendar = CalendarSettings::default();
		for choice in Choice::all() {
			let button = button(choice, &calendar);
			assert!(!button.layers.is_empty(), "{choice}");
			let (low, high) = (button.corner - 0.01, button.corner + button.side + 0.01);
			for layer in &button.layers {
				let read = steps(&layer.path);
				let letters = layer.path.chars().filter(char::is_ascii_alphabetic);
				assert_eq!(read.len(), letters.count(), "{choice}: {}", layer.path);
				for step in read {
					let points = match step {
						Step::Move(x, y) | Step::Line(x, y) => vec![[x, y]],
						Step::Quad(a, to) => vec![a, to],
						Step::Cubic(a, b, to) => vec![a, b, to],
						Step::Close => vec![],
					};
					for [x, y] in points {
						assert!((low..=high).contains(&x), "{choice}: {}", layer.path);
						assert!((low..=high).contains(&y), "{choice}: {}", layer.path);
					}
				}
			}
		}
	}

	#[test]
	fn an_arc_ends_where_it_should_and_stays_on_its_circle() {
		let quarter = arc(10.0, 10.0, 4.0, 0.0, 90.0);
		let [Step::Cubic(a, b, end)] = steps(&quarter)[..] else {
			panic!("{quarter}");
		};
		assert!((end[0] - 10.0).abs() < 1e-3 && (end[1] - 14.0).abs() < 1e-3);
		// Halfway along the curve.
		let middle = |from: f32, a: f32, b: f32, to: f32| (from + 3.0 * a + 3.0 * b + to) / 8.0;
		let x = middle(14.0, a[0], b[0], end[0]) - 10.0;
		let y = middle(10.0, a[1], b[1], end[1]) - 10.0;
		assert!((x.hypot(y) - 4.0).abs() < 0.01, "{x} {y}");
	}
}

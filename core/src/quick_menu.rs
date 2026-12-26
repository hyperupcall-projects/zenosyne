//! The quick menus: two buttons in the footer that each fan out rungs of circles.
//! A circle adds something, or opens a page or a view of the calendar. The person
//! chooses what every circle does, and how many there are. The three [wide
//! buttons](Wide) between and beside the two can do the same things.
//!
//! The desktop and the phone lay the circles out and aim at them by the same
//! numbers. The phone's `quick_menu.js` aims as [`aim`] does.

use serde::{Deserialize, Serialize};

use crate::ai_input::Capture;
use crate::footer::{self, Picture};
use crate::more_menu::{Item, Shape};
use crate::motion::icon::Icon;
use crate::theme::plan_layout::PlanLayout;

/// How many circles a rung can have.
pub const RING: usize = 4;
/// How many rungs a fan can have.
pub const RUNGS: usize = 3;
/// How wide a circle is.
pub const CIRCLE: f32 = 64.0;
/// From the middle of the button to the middle of each circle, by rung.
pub const REACH: [f32; RUNGS] = [112.0, 188.0, 264.0];

/// How far a slide goes before it picks, and how near it returns to let go.
pub const PICK: f32 = 28.0;
pub const CANCEL: f32 = 20.0;
/// How far past the circles' directions a slide still counts, in degrees.
pub const PAST: f32 = 40.0;
/// How far past a circle's middle a slide lets go of it, when no other is
/// nearer, and how near it returns to pick it again. That is about half a circle
/// clear of it, so a slide that only overshoots it still picks it.
pub const LEAVE: f32 = 72.0;
pub const RETURN: f32 = 60.0;
/// How much nearer another circle must be to take over, in pixels, so a slide
/// resting between two does not flicker.
pub const STICK: f32 = 12.0;

/// One of the footer's two buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
	/// Between Logs and the middle of the footer.
	Left,
	/// Between the middle and Add.
	Right,
}

impl Side {
	pub const ALL: [Self; 2] = [Self::Left, Self::Right];

	/// Where the button's middle is, as a share of the footer's width. The two
	/// divide the footer into thirds.
	pub fn across(self) -> f32 {
		match self {
			Self::Left => 1.0 / 3.0,
			Self::Right => 2.0 / 3.0,
		}
	}

	/// What the button is called.
	pub fn label(self) -> &'static str {
		match self {
			Self::Left => footer::QUICK_TIP,
			Self::Right => footer::VIEWS_TIP,
		}
	}

	/// What tells the two apart in Settings.
	pub fn title(self) -> &'static str {
		match self {
			Self::Left => "Left round button",
			Self::Right => "Right round button",
		}
	}

	/// A name for its parts in stylesheets and tests.
	pub fn slug(self) -> &'static str {
		match self {
			Self::Left => "left",
			Self::Right => "right",
		}
	}

	/// The picture on the button.
	pub fn picture(self) -> ButtonPicture {
		match self {
			// The dots fan out over the plus, as the circles do over the button.
			Self::Left => ButtonPicture {
				lines: &[
					Shape::Lines(&[(12.0, 10.5), (12.0, 20.5)]),
					Shape::Lines(&[(7.0, 15.5), (17.0, 15.5)]),
				],
				width: 2.6,
				dots: &[(1.9, 11.3), (7.8, 5.3), (16.2, 5.3), (22.1, 11.3)],
				radius: 1.7,
			},
			Self::Right => ButtonPicture {
				lines: &[
					Shape::RoundedRect {
						x: 3.5,
						y: 5.0,
						width: 17.0,
						height: 15.5,
						radius: 2.4,
					},
					Shape::Lines(&[(3.5, 9.8), (20.5, 9.8)]),
					Shape::Lines(&[(8.0, 2.8), (8.0, 5.6)]),
					Shape::Lines(&[(16.0, 2.8), (16.0, 5.6)]),
				],
				width: 1.9,
				dots: &[
					(8.0, 13.4),
					(12.0, 13.4),
					(16.0, 13.4),
					(8.0, 16.9),
					(12.0, 16.9),
				],
				radius: 1.15,
			},
		}
	}
}

/// What a button shows, in the color of its ink: lines of one weight, and dots.
#[derive(Clone, Copy, Debug)]
pub struct ButtonPicture {
	pub lines: &'static [Shape],
	pub width: f32,
	pub dots: &'static [(f32, f32)],
	pub radius: f32,
}

/// Where a circle rests, about the middle of the button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
	pub reach: f32,
	/// The cosine and sine of its direction: to the right, and up.
	pub x: f32,
	pub y: f32,
}

impl Spot {
	/// Its middle, to the right of the button's and up from it.
	pub fn middle(self) -> (f32, f32) {
		(self.x * self.reach, self.y * self.reach)
	}
}

/// How far to either side of straight up a rung's first and last circle are, in
/// degrees, for one circle to four, about a button in the middle of the screen.
/// The outer rungs span less, so that they fit a phone 320 pixels wide.
const CENTERED: [[f32; RING]; RUNGS] = [
	[0.0, 35.0, 55.0, 67.5],
	[0.0, 20.0, 32.0, 42.0],
	[0.0, 14.0, 20.0, 26.0],
];
/// The same for up to three circles about one of the footer's buttons, a third of
/// the way across.
const ASIDE: [[f32; RING - 1]; RUNGS] = [[0.0, 30.0, 39.0], [0.0, 15.0, 22.0], [0.0, 10.0, 15.5]];
/// A full rung about one of those does not fit evenly to either side, so it leans
/// toward the middle of the screen: where its circle nearest the edge is, in
/// degrees past straight up, and how far on each of the others is.
const LEANING: [(f32, f32); RUNGS] = [(38.6, 35.7), (21.9, 24.0), (15.4, 17.0)];

/// The angle of the `index`th of `count` circles on a rung, from the left, in
/// degrees above the right.
fn angle(side: Option<Side>, rung: usize, index: usize, count: usize) -> f32 {
	let evenly = |spread: f32| {
		let share = index as f32 / (count.max(2) - 1) as f32;
		90.0 + spread * (1.0 - 2.0 * share)
	};
	match side {
		None => evenly(CENTERED[rung][count - 1]),
		Some(_) if count < RING => evenly(ASIDE[rung][count - 1]),
		Some(side) => {
			let (first, step) = LEANING[rung];
			match side {
				Side::Left => 90.0 + first - step * index as f32,
				Side::Right => 90.0 - first + step * (RING - 1 - index) as f32,
			}
		}
	}
}

fn arrange(side: Option<Side>, counts: &[usize]) -> Vec<Spot> {
	let rungs = counts.iter().take(RUNGS).enumerate();
	rungs
		.flat_map(|(rung, count)| {
			let count = (*count).min(RING);
			(0..count).map(move |index| {
				let (y, x) = angle(side, rung, index, count).to_radians().sin_cos();
				Spot {
					reach: REACH[rung],
					x,
					y,
				}
			})
		})
		.collect()
}

/// Where the circles of one of the footer's menus are, for this many on each of
/// its rungs: the first rung from left to right, then the next.
pub fn spots(side: Side, counts: &[usize]) -> Vec<Spot> {
	arrange(Some(side), counts)
}

/// How wide the button is that adds a circle to a rung, where Settings draws one
/// of the footer's menus.
pub const ADDER: f32 = 36.0;

/// Where that button is: on the rung beside its last circle, on the side toward
/// the middle of the screen, where there is always room. On an empty rung it is
/// straight up.
pub fn adder(side: Side, rung: usize, count: usize) -> Spot {
	let reach = REACH[rung];
	let degrees = if count == 0 {
		90.0
	} else {
		let apart = (CIRCLE + ADDER) / 2.0 + 6.0;
		let step = 2.0 * (apart / 2.0 / reach).asin().to_degrees();
		match side {
			Side::Left => angle(Some(side), rung, count - 1, count) - step,
			Side::Right => angle(Some(side), rung, 0, count) + step,
		}
	};
	let (y, x) = degrees.to_radians().sin_cos();
	Spot { reach, x, y }
}

/// The same for a menu whose button is in the middle of the screen.
pub fn fan(counts: &[usize]) -> Vec<Spot> {
	arrange(None, counts)
}

/// The circle of `spots` that a slide points at, having gone `right` and `up`
/// from the button. `held` is the one it pointed at before. A short slide has to
/// be in a circle's direction, a longer one reaches the outer rungs, and one that
/// goes on well past the last circle that way points at nothing again.
pub fn aim(spots: &[Spot], right: f32, up: f32, held: Option<usize>) -> Option<usize> {
	let distance = right.hypot(up);
	let (near, far) = if held.is_some() {
		(CANCEL, LEAVE)
	} else {
		(PICK, RETURN)
	};
	let nearest = spots.iter().map(|spot| spot.reach).reduce(f32::min)?;
	let farthest = spots.iter().map(|spot| spot.reach).reduce(f32::max)?;
	if distance < near {
		return None;
	}
	let scale = distance.clamp(nearest, farthest) / distance;
	let off = |index: usize, spot: &Spot| {
		let (x, y) = spot.middle();
		let away = (right * scale - x).hypot(up * scale - y);
		away - if held == Some(index) { STICK } else { 0.0 }
	};
	let (index, spot) = spots
		.iter()
		.enumerate()
		.min_by(|(a, first), (b, second)| off(*a, first).total_cmp(&off(*b, second)))?;
	let along = (right * spot.x + up * spot.y) / distance;
	(distance < spot.reach + far && along >= PAST.to_radians().cos()).then_some(index)
}

/// Somewhere a circle can go: a page of its own, or a view of the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
	MultiDay,
	Month,
	Agenda,
	Life,
	Timer,
	Notes,
	People,
	Me,
	Habits,
	Food,
	ScreenTime,
	Fitness,
}

impl Page {
	pub const ALL: [Self; 12] = [
		Self::MultiDay,
		Self::Month,
		Self::Agenda,
		Self::Life,
		Self::Timer,
		Self::Notes,
		Self::People,
		Self::Me,
		Self::Habits,
		Self::Food,
		Self::ScreenTime,
		Self::Fitness,
	];

	/// The trackers, which the left button's second rung usually has.
	const TRACKERS: [Self; 4] = [Self::Habits, Self::Food, Self::ScreenTime, Self::Fitness];

	/// The pages that the phone's quick menus alone lead to. More has one of
	/// them only while no circle does.
	pub const ONLY_HERE: [Self; 8] = [
		Self::Timer,
		Self::Notes,
		Self::People,
		Self::Me,
		Self::Habits,
		Self::Food,
		Self::ScreenTime,
		Self::Fitness,
	];

	/// The view of the calendar it is, unless it is a page.
	pub fn view(self) -> Option<PlanLayout> {
		match self {
			Self::MultiDay => Some(PlanLayout::MultiDay),
			Self::Month => Some(PlanLayout::Month),
			Self::Agenda => Some(PlanLayout::AgendaList),
			_ => None,
		}
	}

	/// Its destination in the More menu, unless it is a view of the calendar.
	pub fn item(self) -> Option<Item> {
		Some(match self {
			Self::MultiDay | Self::Month | Self::Agenda => return None,
			Self::Life => Item::Tree,
			Self::Timer => Item::Clock,
			Self::Notes => Item::Notes,
			Self::People => Item::People,
			Self::Me => Item::Me,
			Self::Habits => Item::Habits,
			Self::Food => Item::Food,
			Self::ScreenTime => Item::ScreenTime,
			Self::Fitness => Item::Fitness,
		})
	}

	/// The word inside the circle, which [`Self::label`] always contains.
	pub fn name(self) -> &'static str {
		match self {
			Self::Food => "Food",
			Self::ScreenTime => "Screen",
			Self::Fitness => "Fitness",
			_ => self.label(),
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::MultiDay => PlanLayout::MultiDay.label(),
			Self::Month => PlanLayout::Month.label(),
			Self::Agenda => PlanLayout::AgendaList.label(),
			Self::Life => "Life",
			Self::Timer => "Timer",
			Self::Notes => Item::Notes.label(),
			Self::People => Item::People.label(),
			Self::Me => Item::Me.label(),
			Self::Habits => Item::Habits.label(),
			Self::Food => Item::Food.label(),
			Self::ScreenTime => Item::ScreenTime.label(),
			Self::Fitness => Item::Fitness.label(),
		}
	}

	/// The name of its picture in [`footer::LAYERED`], and of its circle.
	pub fn slug(self) -> &'static str {
		match self {
			Self::MultiDay => "multi-day",
			Self::Month => "month",
			Self::Agenda => "agenda",
			Self::Life => "life",
			Self::Timer => "timer",
			Self::Notes => "notes",
			Self::People => "people",
			Self::Me => "me",
			Self::Habits => "habits",
			Self::Food => "food",
			Self::ScreenTime => "screen-time",
			Self::Fitness => "fitness",
		}
	}

	/// Its picture, painted in the same way as those of the captures.
	pub fn picture(self) -> Picture {
		match self {
			Self::MultiDay => footer::multi_day,
			Self::Month => footer::month,
			Self::Agenda => footer::agenda,
			Self::Life => footer::life,
			Self::Timer => footer::timer,
			Self::Notes => footer::notes,
			Self::People => footer::people,
			Self::Me => footer::me,
			Self::Habits => footer::habits,
			Self::Food => footer::food,
			Self::ScreenTime => footer::screen_time,
			Self::Fitness => footer::fitness,
		}
	}

	/// How its picture moves. A view's moves as it does in the menu bar.
	pub fn moves(self) -> Icon {
		self.view().map_or(Icon::Page(self), Icon::Plan)
	}
}

/// What a circle that adds something adds.
///
/// There is no separate "New task": the add form starts on a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickAction {
	Voice,
	Picture,
	Text,
	Upload,
	Manual,
	Event,
	TimeBlock,
	Habit,
}

impl QuickAction {
	pub const ALL: [Self; 8] = [
		Self::Voice,
		Self::Picture,
		Self::Text,
		Self::Upload,
		Self::Manual,
		Self::Event,
		Self::TimeBlock,
		Self::Habit,
	];

	/// How the item is taken in.
	pub fn capture(self) -> Capture {
		match self {
			Self::Voice => Capture::Voice,
			Self::Picture => Capture::Picture,
			Self::Text => Capture::Text,
			Self::Upload => Capture::Upload,
			Self::Manual | Self::Event | Self::TimeBlock | Self::Habit => Capture::Manual,
		}
	}

	/// The word inside the circle. [`Self::label`] always contains it, so
	/// that what is read out matches what is seen.
	pub fn name(self) -> &'static str {
		match self {
			Self::Voice => "Voice",
			Self::Picture => "Picture",
			Self::Text => "Text",
			Self::Upload => "Upload",
			Self::Manual => "Add",
			Self::Event => "Event",
			Self::TimeBlock => "Block",
			Self::Habit => "Habit",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Event => "New event",
			Self::TimeBlock => "New time block",
			Self::Habit => "New habit",
			_ => self.capture().label(),
		}
	}
}

impl std::fmt::Display for QuickAction {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// What a circle does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Choice {
	Add(QuickAction),
	Open(Page),
}

impl Choice {
	/// Everything a circle can do: the places it can go, then what it can add.
	pub fn all() -> impl Iterator<Item = Self> {
		let pages = Page::ALL.into_iter().map(Self::Open);
		pages.chain(QuickAction::ALL.into_iter().map(Self::Add))
	}

	pub fn name(self) -> &'static str {
		match self {
			Self::Add(action) => action.name(),
			Self::Open(page) => page.name(),
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Add(action) => action.label(),
			Self::Open(page) => page.label(),
		}
	}
}

impl std::fmt::Display for Choice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// One of the footer's three wide buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
	Left,
	Middle,
	Right,
}

impl Slot {
	pub const ALL: [Self; 3] = [Self::Left, Self::Middle, Self::Right];

	/// What tells the three apart in Settings.
	pub fn title(self) -> &'static str {
		match self {
			Self::Left => "Left wide button",
			Self::Middle => "Middle wide button",
			Self::Right => "Right wide button",
		}
	}

	/// A name for it in stylesheets and tests.
	pub fn slug(self) -> &'static str {
		match self {
			Self::Left => "left",
			Self::Middle => "middle",
			Self::Right => "right",
		}
	}
}

/// What a wide button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wide {
	/// What is happening in the background, and the log of it.
	Logs,
	/// Between the calendar and the task lists.
	Toggle,
	/// The form that adds something.
	Add,
	/// What a circle can do.
	#[serde(untagged)]
	Circle(Choice),
}

impl Wide {
	/// What the three do until someone chooses otherwise.
	pub const USUAL: [Self; 3] = [Self::Logs, Self::Toggle, Self::Add];

	/// Everything a wide button can do. Adding by hand is there once, as
	/// [`Self::Add`].
	pub fn all() -> impl Iterator<Item = Self> {
		let circles = Choice::all().filter(|choice| *choice != Choice::Add(QuickAction::Manual));
		Self::USUAL.into_iter().chain(circles.map(Self::Circle))
	}

	/// The word on the button.
	pub fn name(self) -> &'static str {
		match self {
			Self::Logs => footer::LOGS_LABEL,
			Self::Toggle => "Toggle",
			Self::Add => footer::ADD_LABEL,
			Self::Circle(choice) => choice.name(),
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Logs => footer::LOGS_LABEL,
			Self::Toggle => "Toggle calendar and tasks",
			Self::Add => footer::ADD_LABEL,
			Self::Circle(choice) => choice.label(),
		}
	}
}

impl std::fmt::Display for Wide {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// The circles of one menu, rung by rung from the button out, and each rung from
/// left to right. It has one rung to [`RUNGS`], and each has one circle to
/// [`RING`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Stored", into = "Vec<Vec<Choice>>")]
pub struct Fan(Vec<Vec<Choice>>);

/// A fan as it is kept. Before the outer rungs could be chosen, only what the
/// four inner circles add was.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
	Rungs(Vec<Vec<Choice>>),
	Inner([QuickAction; RING]),
}

impl TryFrom<Stored> for Fan {
	type Error = &'static str;

	fn try_from(stored: Stored) -> Result<Self, Self::Error> {
		let rungs = match stored {
			Stored::Rungs(rungs) => rungs,
			Stored::Inner(actions) => return Ok(Self::adding(actions)),
		};
		if !(1..=RUNGS).contains(&rungs.len()) {
			return Err("a quick menu has one rung to three");
		}
		if rungs.iter().any(|rung| !(1..=RING).contains(&rung.len())) {
			return Err("a rung has one circle to four");
		}
		Ok(Self(rungs))
	}
}

impl From<Fan> for Vec<Vec<Choice>> {
	fn from(fan: Fan) -> Self {
		fan.0
	}
}

impl Fan {
	/// The left button's usual fan, with these on its first rung.
	fn adding(actions: [QuickAction; RING]) -> Self {
		Self(vec![
			actions.map(Choice::Add).to_vec(),
			Page::TRACKERS.map(Choice::Open).to_vec(),
		])
	}

	/// What a button fans out until someone chooses otherwise.
	pub fn usual(side: Side) -> Self {
		use Page::{Agenda, Life, Me, Month, MultiDay, Notes, People, Timer};
		match side {
			Side::Left => Self::adding([
				QuickAction::Voice,
				QuickAction::Picture,
				QuickAction::Text,
				QuickAction::Upload,
			]),
			// The views go up from the nearest days out, the last of them beside
			// Notes.
			Side::Right => Self(
				[
					&[Timer, MultiDay, Me][..],
					&[Life, Month, People],
					&[Notes, Agenda],
				]
				.map(|rung| rung.iter().copied().map(Choice::Open).collect())
				.into(),
			),
		}
	}

	pub fn rungs(&self) -> &[Vec<Choice>] {
		&self.0
	}

	/// How many circles each rung has.
	pub fn counts(&self) -> Vec<usize> {
		self.0.iter().map(Vec::len).collect()
	}

	/// The circles in the order of [`spots`].
	pub fn choices(&self) -> impl Iterator<Item = Choice> + '_ {
		self.0.iter().flatten().copied()
	}
}

/// One circle of the two menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
	pub side: Side,
	pub rung: usize,
	pub circle: usize,
}

/// What Settings says while no wide button has the logs.
pub const WITHOUT_LOGS: &str = "Logs is in More while no wide button has it. Only that button shows when something is being saved, or has failed.";

/// Something in the footer that can be given something else to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
	Wide(Slot),
	Circle(Place),
}

/// A change made to the footer in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
	/// Give a circle something else to do. If another circle does it already,
	/// the two trade, so nothing is ever on two circles.
	Choose(Place, Choice),
	/// Another circle at the end of a rung, or on a new one past the last.
	Add(Side, usize),
	/// Take a circle away, and its rung with it if it was the last there.
	Remove(Place),
	/// The usual circles again. What only one of them can have goes back to it
	/// from the other menu.
	Reset(Side),
	/// Give a wide button something else to do. It trades with another wide
	/// button that does it already. A circle may do the same as one of them.
	ChooseWide(Slot, Wide),
	/// The usual three wide buttons again.
	ResetWide,
}

/// What the footer's buttons and the power button's menu do, on every device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MobileSettings {
	#[serde(rename = "quick_menu")]
	pub left: Fan,
	#[serde(rename = "quick_menu_right")]
	pub right: Fan,
	/// What the wide buttons do, from left to right.
	#[serde(rename = "wide_buttons")]
	pub wide: [Wide; 3],
	/// What holding the power button shows.
	pub power_menu: crate::tilt_menu::TiltMenu,
}

impl Default for MobileSettings {
	fn default() -> Self {
		Self {
			left: Fan::usual(Side::Left),
			right: Fan::usual(Side::Right),
			wide: Wide::USUAL,
			power_menu: Default::default(),
		}
	}
}

impl MobileSettings {
	pub fn is_default(&self) -> bool {
		*self == Self::default()
	}

	pub fn fan(&self, side: Side) -> &Fan {
		match side {
			Side::Left => &self.left,
			Side::Right => &self.right,
		}
	}

	fn fan_mut(&mut self, side: Side) -> &mut Fan {
		match side {
			Side::Left => &mut self.left,
			Side::Right => &mut self.right,
		}
	}

	pub fn wide(&self, slot: Slot) -> Wide {
		self.wide[slot as usize]
	}

	/// The first wide button that does this.
	pub fn slot(&self, wide: Wide) -> Option<Slot> {
		Slot::ALL.into_iter().find(|slot| self.wide(*slot) == wide)
	}

	/// What a circle does, if there is one there.
	pub fn choice(&self, place: Place) -> Option<Choice> {
		let rung = self.fan(place.side).0.get(place.rung)?;
		rung.get(place.circle).copied()
	}

	fn circle_mut(&mut self, place: Place) -> Option<&mut Choice> {
		let rung = self.fan_mut(place.side).0.get_mut(place.rung)?;
		rung.get_mut(place.circle)
	}

	/// The first circle that does this.
	pub fn place(&self, choice: Choice) -> Option<Place> {
		Side::ALL.into_iter().find_map(|side| {
			let rungs = self.fan(side).0.iter().enumerate();
			rungs.into_iter().find_map(|(rung, circles)| {
				let circle = circles.iter().position(|other| *other == choice)?;
				Some(Place { side, rung, circle })
			})
		})
	}

	/// The first thing that no circle does yet.
	fn unused(&self) -> Option<Choice> {
		Choice::all().find(|choice| self.place(*choice).is_none())
	}

	/// Whether a rung has room for another circle, or the fan for another rung
	/// when `rung` is one past its last, and there is something left to put there.
	pub fn can_add(&self, side: Side, rung: usize) -> bool {
		let rungs = &self.fan(side).0;
		let room = match rungs.get(rung) {
			Some(circles) => circles.len() < RING,
			None => rung == rungs.len() && rung < RUNGS,
		};
		room && self.unused().is_some()
	}

	/// Every button keeps at least one circle.
	pub fn can_remove(&self, side: Side) -> bool {
		self.fan(side).choices().nth(1).is_some()
	}

	/// What nothing else leads to while no circle or wide button does, for More to
	/// have instead.
	pub fn left_out(&self) -> impl Iterator<Item = Item> + '_ {
		Page::ONLY_HERE
			.into_iter()
			.filter(|page| {
				let choice = Choice::Open(*page);
				self.place(choice).is_none() && self.slot(Wide::Circle(choice)).is_none()
			})
			.filter_map(Page::item)
			.chain(self.slot(Wide::Logs).is_none().then_some(Item::Logs))
	}

	/// Makes a change, and says what to have picked out after it.
	pub fn edit(&mut self, edit: Edit) -> Option<Part> {
		match edit {
			Edit::Choose(place, choice) => {
				let before = self.choice(place)?;
				if let Some(other) = self.place(choice).and_then(|other| self.circle_mut(other)) {
					*other = before;
				}
				*self.circle_mut(place)? = choice;
				Some(Part::Circle(place))
			}
			Edit::Add(side, rung) => {
				if !self.can_add(side, rung) {
					return None;
				}
				let choice = self.unused()?;
				let rungs = &mut self.fan_mut(side).0;
				if rung == rungs.len() {
					rungs.push(Vec::new());
				}
				rungs[rung].push(choice);
				let circle = rungs[rung].len() - 1;
				Some(Part::Circle(Place { side, rung, circle }))
			}
			Edit::Remove(place) => {
				self.choice(place)?;
				if self.can_remove(place.side) {
					let rungs = &mut self.fan_mut(place.side).0;
					rungs[place.rung].remove(place.circle);
					rungs.retain(|rung| !rung.is_empty());
				}
				None
			}
			Edit::Reset(side) => {
				let usual = Fan::usual(side);
				let other = match side {
					Side::Left => Side::Right,
					Side::Right => Side::Left,
				};
				*self.fan_mut(side) = usual.clone();
				let rungs = &mut self.fan_mut(other).0;
				for rung in rungs.iter_mut() {
					rung.retain(|choice| !usual.choices().any(|taken| taken == *choice));
				}
				rungs.retain(|rung| !rung.is_empty());
				if rungs.is_empty() {
					*self.fan_mut(other) = Fan::usual(other);
				}
				None
			}
			Edit::ChooseWide(slot, wide) => {
				if let Some(other) = self.slot(wide) {
					self.wide[other as usize] = self.wide(slot);
				}
				self.wide[slot as usize] = wide;
				Some(Part::Wide(slot))
			}
			Edit::ResetWide => {
				self.wide = Wide::USUAL;
				None
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use QuickAction::{Event, Picture, Text, Upload, Voice};

	fn at(side: Side, rung: usize, circle: usize) -> Place {
		Place { side, rung, circle }
	}

	fn first_rung(settings: &MobileSettings) -> Vec<Choice> {
		settings.left.rungs()[0].clone()
	}

	fn adds(actions: [QuickAction; 4]) -> Vec<Choice> {
		actions.map(Choice::Add).to_vec()
	}

	/// Every number of circles on up to three rungs.
	fn arrangements() -> impl Iterator<Item = Vec<usize>> {
		let one = 1..=RING;
		one.flat_map(|first| {
			(0..=RING).flat_map(move |second| {
				let last = if second == 0 { 0 } else { RING };
				(0..=last).map(move |third| {
					let mut counts = vec![first, second, third];
					counts.retain(|count| *count > 0);
					counts
				})
			})
		})
	}

	#[test]
	fn the_right_button_has_the_views_going_up_through_three_rungs() {
		let right = Fan::usual(Side::Right);
		assert_eq!(
			(right.rungs().len(), Fan::usual(Side::Left).rungs().len()),
			(3, 2)
		);
		let circles: Vec<_> = right
			.choices()
			.zip(spots(Side::Right, &right.counts()))
			.collect();
		for (rung, page) in [Page::MultiDay, Page::Month, Page::Agenda]
			.into_iter()
			.enumerate()
		{
			let (_, spot) = circles
				.iter()
				.find(|(choice, _)| *choice == Choice::Open(page))
				.unwrap();
			// Agenda has Notes at its left, and so is a little to the right.
			let straight = page != Page::Agenda;
			assert_eq!(spot.x.abs() < 0.001, straight, "{page:?}: {spot:?}");
			assert_eq!(spot.reach, REACH[rung], "{page:?}");
		}
		let middle = |page| {
			let circle = circles
				.iter()
				.find(|(choice, _)| *choice == Choice::Open(page));
			circle.unwrap().1.middle()
		};
		for page in [Page::Life, Page::Timer] {
			assert!(middle(page).0 < 0.0, "{page:?}");
		}
		// Me is just under People, at the right.
		let (people, me) = (middle(Page::People), middle(Page::Me));
		assert!(me.0 > 0.0 && (people.0 - me.0).abs() < CIRCLE / 2.0);
		assert!(me.1 < people.1);
		// Notes is at the top left.
		let notes = middle(Page::Notes);
		assert!(notes.0 < 0.0);
		assert!(
			circles
				.iter()
				.all(|(_, spot)| spot.middle().1 <= notes.1 + 0.001)
		);
	}

	#[test]
	fn a_choice_moves_between_circles_instead_of_being_doubled() {
		let mut settings = MobileSettings::default();
		let mut choose = |circle, action| {
			let place = at(Side::Left, 0, circle);
			let picked = settings.edit(Edit::Choose(place, Choice::Add(action)));
			assert_eq!(picked, (circle < 4).then_some(Part::Circle(place)));
			first_rung(&settings)
		};
		assert_eq!(choose(3, Event), adds([Voice, Picture, Text, Event]));
		assert_eq!(choose(0, Event), adds([Event, Picture, Text, Voice]));
		assert_eq!(choose(0, Event), adds([Event, Picture, Text, Voice]));
		assert_eq!(choose(4, Upload), adds([Event, Picture, Text, Voice]));

		// The other button's circles trade too.
		let agenda = at(Side::Right, 2, 1);
		settings.edit(Edit::Choose(agenda, Choice::Open(Page::Habits)));
		assert_eq!(settings.choice(agenda), Some(Choice::Open(Page::Habits)));
		assert_eq!(
			settings.choice(at(Side::Left, 1, 0)),
			Some(Choice::Open(Page::Agenda))
		);
	}

	#[test]
	fn circles_and_rungs_are_added_up_to_three_of_four_and_removed_down_to_one() {
		let mut settings = MobileSettings::default();
		// The left button's two rungs are full, but it can have a third.
		assert!(!settings.can_add(Side::Left, 0) && !settings.can_add(Side::Left, 3));
		let added = settings.edit(Edit::Add(Side::Left, 2)).unwrap();
		assert_eq!(added, Part::Circle(at(Side::Left, 2, 0)));
		assert_eq!(settings.left.counts(), [4, 4, 1]);
		assert!(settings.can_add(Side::Left, 2) && !settings.can_add(Side::Left, 3));
		// What it does was on no other circle.
		let choices: Vec<_> = settings
			.left
			.choices()
			.chain(settings.right.choices())
			.collect();
		for (index, choice) in choices.iter().enumerate() {
			assert!(!choices[..index].contains(choice), "{choice}");
		}

		// It stops when there is nothing left to add.
		while [
			(Side::Left, 2),
			(Side::Right, 0),
			(Side::Right, 1),
			(Side::Right, 2),
		]
		.into_iter()
		.any(|(side, rung)| settings.edit(Edit::Add(side, rung)).is_some())
		{}
		let used = settings
			.left
			.choices()
			.chain(settings.right.choices())
			.count();
		assert_eq!(used, Choice::all().count());

		for side in Side::ALL {
			while settings.can_remove(side) {
				settings.edit(Edit::Remove(at(side, 0, 0)));
			}
			settings.edit(Edit::Remove(at(side, 0, 0)));
			assert_eq!(settings.fan(side).counts(), [1], "{side:?} keeps one");
		}
		assert!(settings.left_out().count() >= 2);

		for side in Side::ALL {
			settings.edit(Edit::Reset(side));
		}
		assert!(settings.is_default());
		assert_eq!(settings.left_out().count(), 0);
	}

	#[test]
	fn a_wide_button_does_anything_a_circle_can_and_trades_with_the_other_two() {
		let mut settings = MobileSettings::default();
		let month = Wide::Circle(Choice::Open(Page::Month));
		let picked = settings.edit(Edit::ChooseWide(Slot::Middle, month));
		assert_eq!(picked, Some(Part::Wide(Slot::Middle)));
		assert_eq!(settings.wide, [Wide::Logs, month, Wide::Add]);
		// Its circle stays.
		assert!(settings.place(Choice::Open(Page::Month)).is_some());
		settings.edit(Edit::ChooseWide(Slot::Left, Wide::Add));
		assert_eq!(settings.wide, [Wide::Add, month, Wide::Logs]);
		settings.edit(Edit::ChooseWide(Slot::Left, Wide::Add));
		assert_eq!(settings.wide, [Wide::Add, month, Wide::Logs]);
		settings.edit(Edit::ResetWide);
		assert!(settings.is_default());

		let all: Vec<_> = Wide::all().collect();
		assert_eq!(all.len(), Choice::all().count() + 2);
		for (index, wide) in all.iter().enumerate() {
			let label = wide.label().to_lowercase();
			assert!(label.contains(&wide.name().to_lowercase()), "{wide}");
			assert!(
				!all[..index]
					.iter()
					.any(|other| other.label() == wide.label())
			);
		}
	}

	#[test]
	fn more_has_what_neither_a_circle_nor_a_wide_button_leads_to() {
		let mut settings = MobileSettings::default();
		let habits = Choice::Open(Page::Habits);
		settings.edit(Edit::Remove(settings.place(habits).unwrap()));
		assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Habits]);
		settings.edit(Edit::ChooseWide(Slot::Left, Wide::Circle(habits)));
		assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Logs]);
	}

	#[test]
	fn resetting_one_button_takes_back_what_the_other_had_of_it() {
		let mut settings = MobileSettings::default();
		let voice = Choice::Add(Voice);
		settings.edit(Edit::Choose(at(Side::Right, 2, 0), voice));
		settings.edit(Edit::Reset(Side::Left));
		assert_eq!(settings.left, Fan::usual(Side::Left));
		assert_eq!(settings.place(voice), Some(at(Side::Left, 0, 0)));
		assert_eq!(settings.right.counts(), [3, 3, 1]);
	}

	/// `distance` pixels away, `angle` degrees above the right, about a button in
	/// the middle of the screen with two full rungs.
	fn slide(angle: f32, distance: f32, held: Option<usize>) -> Option<usize> {
		let (y, x) = angle.to_radians().sin_cos();
		aim(&fan(&[RING, RING]), x * distance, y * distance, held)
	}

	#[test]
	fn the_circles_keep_apart_and_fit_a_narrow_phone() {
		const PHONE: f32 = 320.0;
		for (side, across) in [
			(None, 0.5),
			(Some(Side::Left), Side::Left.across()),
			(Some(Side::Right), Side::Right.across()),
		] {
			for counts in arrangements() {
				let middles: Vec<_> = arrange(side, &counts)
					.into_iter()
					.map(Spot::middle)
					.collect();
				assert_eq!(middles.len(), counts.iter().sum::<usize>());
				for (index, a) in middles.iter().enumerate() {
					let x = PHONE * across + a.0;
					let room = CIRCLE / 2.0;
					assert!(
						x >= room && x <= PHONE - room,
						"{side:?} {counts:?}, {index}: {x}"
					);
					// Clear of the footer.
					assert!(a.1 >= 41.0, "{side:?} {counts:?}, {index}: {a:?}");
					for b in &middles[..index] {
						let apart = (a.0 - b.0).hypot(a.1 - b.1);
						assert!(
							apart >= CIRCLE + 4.0,
							"{side:?} {counts:?}, {index}: {apart}"
						);
					}
				}
				let mut rest = &middles[..];
				for count in counts {
					let (rung, after) = rest.split_at(count);
					assert!(rung.is_sorted_by(|a, b| a.0 < b.0), "left to right");
					rest = after;
				}
			}
		}
	}

	#[test]
	fn what_adds_a_circle_stands_clear_of_the_rest() {
		for side in Side::ALL {
			for counts in arrangements() {
				let circles = spots(side, &counts);
				let mut adders: Vec<_> = counts
					.iter()
					.enumerate()
					.filter(|(_, count)| **count < RING)
					.map(|(rung, count)| (adder(side, rung, *count), ADDER))
					.collect();
				if counts.len() < RUNGS {
					adders.push((adder(side, counts.len(), 0), CIRCLE));
				}
				for (spot, size) in adders {
					let (x, y) = spot.middle();
					let across = 320.0 * side.across() + x;
					assert!(across >= size / 2.0 && across <= 320.0 - size / 2.0);
					assert!(y >= 36.0, "{side:?} {counts:?}: {y}");
					for circle in &circles {
						let (a, b) = circle.middle();
						let apart = (a - x).hypot(b - y);
						assert!(
							apart >= (CIRCLE + size) / 2.0 + 4.0,
							"{side:?} {counts:?}: {apart}"
						);
					}
				}
			}
		}
	}

	#[test]
	fn the_two_buttons_mirror_each_other() {
		for counts in arrangements() {
			let left = spots(Side::Left, &counts);
			let right = spots(Side::Right, &counts);
			let mut start = 0;
			for count in counts {
				for index in 0..count {
					let (a, b) = (left[start + index], right[start + count - 1 - index]);
					assert!((a.x + b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001);
				}
				start += count;
			}
		}
	}

	#[test]
	fn a_slide_to_any_circle_of_any_fan_picks_it() {
		for side in [None, Some(Side::Left), Some(Side::Right)] {
			for counts in arrangements() {
				let spots = arrange(side, &counts);
				for (index, spot) in spots.iter().enumerate() {
					let (x, y) = spot.middle();
					assert_eq!(aim(&spots, x, y, None), Some(index), "{side:?} {counts:?}");
				}
				let last = spots.last().unwrap();
				let (x, y) = (last.x * 340.0, last.y * 340.0);
				assert_eq!(aim(&spots, x, y, Some(spots.len() - 1)), None);
			}
		}
		assert_eq!(aim(&[], 0.0, 100.0, None), None);
	}

	#[test]
	fn a_slide_picks_the_inner_ring_by_direction_and_the_outer_by_going_further() {
		for (index, spot) in fan(&[RING, RING]).into_iter().enumerate() {
			// Past the outer ring, the direction is enough.
			if index >= RING {
				let (x, y) = spot.middle();
				assert_eq!(
					aim(&fan(&[RING, RING]), x * 1.3, y * 1.3, None),
					Some(index)
				);
			}
		}
		for (angle, circle) in [
			(170.0, 0),
			(157.0, 0),
			(112.0, 1),
			(68.0, 2),
			(22.0, 3),
			(0.0, 3),
		] {
			for distance in [30.0, 80.0, 115.0] {
				assert_eq!(
					slide(angle, distance, None),
					Some(circle),
					"{angle}° {distance}"
				);
			}
		}
	}

	#[test]
	fn a_slide_well_past_the_last_circle_that_way_picks_nothing() {
		// Not on the circle's own edge, nor so far that a thumb cannot get there.
		let edge = REACH[1] + CIRCLE / 2.0;
		assert!(RETURN < LEAVE && REACH[1] + RETURN >= edge + 24.0);
		assert!(REACH[1] + LEAVE <= edge + CIRCLE);
		for angle in [48.0, 76.0, 90.0, 104.0, 132.0] {
			let circle = slide(angle, REACH[1], None);
			assert!(circle.is_some());
			assert_eq!(slide(angle, 258.0, circle), circle, "{angle}°");
			assert_eq!(slide(angle, 260.0, circle), None, "{angle}°");
			// It has to come back a little before it picks again.
			assert_eq!(slide(angle, 250.0, None), None, "{angle}°");
			assert_eq!(slide(angle, 247.0, None), circle, "{angle}°");
			assert_eq!(slide(angle, 600.0, None), None, "{angle}°");
		}
		// The last rung has only its middle circle, so beside it the one before
		// is the last there is.
		let counts = Fan::usual(Side::Right).counts();
		let spots = spots(Side::Right, &counts);
		let slide = |angle: f32, distance: f32| {
			let (y, x) = angle.to_radians().sin_cos();
			aim(&spots, x * distance, y * distance, Some(3))
		};
		assert_eq!(slide(112.0, 250.0), Some(3));
		assert_eq!(slide(118.0, 270.0), None);
		assert_eq!(slide(90.0, 264.0), Some(6));
	}

	#[test]
	fn a_slide_back_or_down_picks_nothing_and_one_between_two_keeps_its_circle() {
		assert_eq!(slide(112.0, 27.0, None), None);
		assert_eq!(slide(112.0, 27.0, Some(1)), Some(1));
		assert_eq!(slide(112.0, 10.0, Some(1)), None);
		assert_eq!(slide(-90.0, 60.0, None), None);
		assert_eq!(slide(88.0, 110.0, Some(1)), Some(1));
		assert_eq!(slide(88.0, 110.0, Some(2)), Some(2));
		assert_eq!(slide(80.0, 110.0, Some(1)), Some(2));
	}

	#[test]
	fn every_label_contains_the_word_in_its_circle() {
		for choice in Choice::all() {
			let (label, name) = (choice.label().to_lowercase(), choice.name().to_lowercase());
			assert!(label.contains(&name), "{label}: {name}");
		}
	}

	fn load(path: &std::path::Path) -> crate::settings::Loaded<crate::config::Config> {
		crate::settings::load::<crate::config::Config>(path, |_| {}).unwrap()
	}

	fn store(path: &std::path::Path, mobile: serde_json::Value) {
		let everything = serde_json::json!({"mobile": mobile, "calendar": {"day_end_hour": 3}});
		crate::settings::save(path, &serde_json::json!({}), &everything).unwrap();
	}

	#[test]
	fn the_circles_are_kept_in_the_database() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		let mut chosen = MobileSettings::default();
		chosen.edit(Edit::Choose(at(Side::Left, 0, 1), Choice::Add(Event)));
		chosen.edit(Edit::Remove(at(Side::Right, 2, 0)));
		chosen.edit(Edit::Add(Side::Left, 2));
		chosen.edit(Edit::ChooseWide(
			Slot::Right,
			Wide::Circle(Choice::Add(Voice)),
		));
		crate::settings::update(&path, |config: &mut crate::config::Config| {
			assert_eq!(config.mobile, MobileSettings::default());
			config.mobile = chosen.clone();
		})
		.unwrap();
		assert_eq!(load(&path).value.mobile, chosen);
	}

	#[test]
	fn the_inner_circles_chosen_before_the_rungs_could_be_are_kept() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		store(
			&path,
			serde_json::json!({"quick_menu": ["voice", "event", "habit", "upload"]}),
		);
		let loaded = load(&path);
		assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
		let mobile = loaded.value.mobile;
		let chosen = adds([Voice, Event, QuickAction::Habit, Upload]);
		assert_eq!(first_rung(&mobile), chosen);
		assert_eq!(mobile.left.rungs()[1], Fan::usual(Side::Left).rungs()[1]);
		assert_eq!(mobile.right, Fan::usual(Side::Right));
	}

	#[test]
	fn wide_buttons_that_make_no_sense_go_back_and_nothing_else_does() {
		for bad in [
			serde_json::json!(["logs", "hologram", "add"]),
			serde_json::json!(["logs", "add"]),
			serde_json::json!("logs"),
		] {
			let directory = tempfile::tempdir().unwrap();
			let path = directory.path().join("test.db");
			store(
				&path,
				serde_json::json!({"wide_buttons": bad, "quick_menu_right": [["life"]]}),
			);
			let loaded = load(&path);
			assert_eq!(loaded.value.mobile.wide, Wide::USUAL, "{bad}");
			assert_eq!(loaded.value.mobile.right.counts(), [1], "{bad}");
			assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
		}
	}

	#[test]
	fn circles_that_make_no_sense_put_that_button_back_and_nothing_else() {
		for bad in [
			// One that a newer version stored.
			serde_json::json!([["voice", "hologram"]]),
			serde_json::json!(["voice", "hologram", "text", "upload"]),
			serde_json::json!([]),
			serde_json::json!([["voice"], []]),
			serde_json::json!([["voice"], ["text"], ["event"], ["month"]]),
			serde_json::json!([["voice", "text", "event", "month", "life"]]),
		] {
			let directory = tempfile::tempdir().unwrap();
			let path = directory.path().join("test.db");
			store(
				&path,
				serde_json::json!({"quick_menu": bad, "quick_menu_right": [["life"]]}),
			);
			let loaded = load(&path);
			assert_eq!(loaded.value.mobile.left, Fan::usual(Side::Left), "{bad}");
			assert_eq!(loaded.value.mobile.right.counts(), [1], "{bad}");
			assert_eq!(loaded.value.calendar.day_end_hour, 3);
			assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
		}
	}
}

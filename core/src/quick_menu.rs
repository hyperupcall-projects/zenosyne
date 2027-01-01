//! The quick menus: two buttons in the footer that each fan out rungs of circles.
//! A circle adds something, or opens a page or a view of the calendar. The person
//! chooses what every circle does, and how many there are. The three [wide
//! buttons](Wide) between and beside the two can do the same things, and holding
//! one opens [more of them](crate::hold_menu).
//!
//! The desktop and the phone lay the circles out and aim at them by the same
//! numbers. The phone's `quick_menu.js` aims as [`aim`] does.

use std::fmt;
use std::time::Duration;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::ai_input::Capture;
use crate::footer::{self, Picture};
use crate::hold_menu::Stack;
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
	beside(Some(side), rung, count, 6.0)
}

/// The same for a menu whose button is in the middle of the screen, where it is to
/// the right of the last circle.
pub fn fan_adder(rung: usize, count: usize) -> Spot {
	beside(None, rung, count, 2.0)
}

/// A place for an [`ADDER`], `gap` clear of a rung's circles.
fn beside(side: Option<Side>, rung: usize, count: usize, gap: f32) -> Spot {
	let reach = REACH[rung];
	let degrees = if count == 0 {
		90.0
	} else {
		let apart = (CIRCLE + ADDER) / 2.0 + gap;
		let step = 2.0 * (apart / 2.0 / reach).asin().to_degrees();
		match side {
			Some(Side::Right) => angle(side, rung, 0, count) + step,
			_ => angle(side, rung, count - 1, count) - step,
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

/// Somewhere a circle can go: a page of its own, a view of the calendar, or
/// something that opens over the page. A new page or view in either app belongs
/// here too, so that a button can be made to open it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
	MultiDay,
	Week,
	TwoWeeks,
	Month,
	Agenda,
	/// The day on its own.
	Timeline,
	/// The task lists on their own.
	Tasks,
	/// Between those two.
	Toggle,
	Life,
	Habits,
	Routines,
	Timer,
	Clock,
	Alarms,
	Notes,
	Notepad,
	BrainDump,
	People,
	Me,
	Dashboards,
	Measurements,
	Travel,
	Food,
	ScreenTime,
	Fitness,
	Strength,
	Flow,
	More,
	Settings,
	/// The log of what happens in the background.
	Logs,
	About,
}

impl Page {
	pub const ALL: [Self; 31] = [
		Self::MultiDay,
		Self::Week,
		Self::TwoWeeks,
		Self::Month,
		Self::Agenda,
		Self::Timeline,
		Self::Tasks,
		Self::Toggle,
		Self::Life,
		Self::Habits,
		Self::Routines,
		Self::Timer,
		Self::Clock,
		Self::Alarms,
		Self::Notes,
		Self::Notepad,
		Self::BrainDump,
		Self::People,
		Self::Me,
		Self::Dashboards,
		Self::Measurements,
		Self::Travel,
		Self::Food,
		Self::ScreenTime,
		Self::Fitness,
		Self::Strength,
		Self::Flow,
		Self::More,
		Self::Settings,
		Self::Logs,
		Self::About,
	];

	/// The trackers, which the left button's second rung usually has.
	const TRACKERS: [Self; 4] = [Self::Habits, Self::Food, Self::ScreenTime, Self::Fitness];

	/// The pages that the phone's quick menus alone lead to. More has one of
	/// them only while no circle does.
	pub const ONLY_HERE: [Self; 12] = [
		Self::Timer,
		Self::Notes,
		Self::Notepad,
		Self::Dashboards,
		Self::People,
		Self::Me,
		Self::Habits,
		Self::Food,
		Self::ScreenTime,
		Self::Fitness,
		Self::Strength,
		Self::Flow,
	];

	/// Whether the desktop has it. The others record with, or measure, the phone.
	pub fn on_desktop(self) -> bool {
		!matches!(self, Self::Food | Self::ScreenTime | Self::Fitness)
	}

	/// Whether the phone has it.
	pub fn on_phone(self) -> bool {
		!matches!(self, Self::Week | Self::TwoWeeks | Self::Routines)
	}

	/// The view of the calendar it is, unless it is a page.
	pub fn view(self) -> Option<PlanLayout> {
		match self {
			Self::MultiDay => Some(PlanLayout::MultiDay),
			Self::Week => Some(PlanLayout::Week),
			Self::TwoWeeks => Some(PlanLayout::TwoWeeks),
			Self::Month => Some(PlanLayout::Month),
			Self::Agenda => Some(PlanLayout::AgendaList),
			_ => None,
		}
	}

	/// Its destination in the More menu, unless that never has it.
	pub fn item(self) -> Option<Item> {
		Some(match self {
			Self::MultiDay
			| Self::Week
			| Self::TwoWeeks
			| Self::Month
			| Self::Agenda
			| Self::Timeline
			| Self::Tasks
			| Self::Toggle
			| Self::More
			| Self::Settings => return None,
			Self::Life => Item::Tree,
			Self::Timer | Self::Clock => Item::Clock,
			Self::Alarms => Item::Alarms,
			Self::Routines => Item::Routines,
			Self::Notepad => Item::Notepad,
			Self::BrainDump => Item::BrainDump,
			Self::Dashboards => Item::Dashboards,
			Self::Measurements => Item::Measurements,
			Self::Travel => Item::Travel,
			Self::Logs => Item::Logs,
			Self::About => Item::About,
			Self::Notes => Item::Notes,
			Self::People => Item::People,
			Self::Me => Item::Me,
			Self::Habits => Item::Habits,
			Self::Food => Item::Food,
			Self::ScreenTime => Item::ScreenTime,
			Self::Fitness => Item::Fitness,
			Self::Strength => Item::Strength,
			Self::Flow => Item::Flow,
		})
	}

	/// The word inside the circle, which [`Self::label`] always contains.
	pub fn name(self) -> &'static str {
		match self {
			Self::Food => "Food",
			Self::ScreenTime => "Screen",
			Self::Toggle => "Toggle",
			Self::BrainDump => "Brain",
			Self::Dashboards => "Boards",
			Self::Measurements => "Measure",
			_ => self.label(),
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::MultiDay => PlanLayout::MultiDay.label(),
			Self::Week => PlanLayout::Week.label(),
			Self::TwoWeeks => PlanLayout::TwoWeeks.label(),
			Self::Month => PlanLayout::Month.label(),
			Self::Agenda => PlanLayout::AgendaList.label(),
			Self::Timeline => "Timeline",
			Self::Tasks => "Tasks",
			Self::Toggle => "Toggle timeline and tasks",
			Self::Life => "Life",
			Self::Timer => "Timer",
			Self::Clock => Item::Clock.label(),
			Self::Alarms => Item::Alarms.label(),
			Self::Routines => Item::Routines.label(),
			Self::Notepad => Item::Notepad.label(),
			Self::BrainDump => Item::BrainDump.label(),
			Self::Dashboards => Item::Dashboards.label(),
			Self::Measurements => Item::Measurements.label(),
			Self::Travel => Item::Travel.label(),
			Self::More => "More",
			Self::Settings => "Settings",
			Self::Logs => footer::LOGS_LABEL,
			Self::About => Item::About.label(),
			Self::Notes => Item::Notes.label(),
			Self::People => Item::People.label(),
			Self::Me => Item::Me.label(),
			Self::Habits => Item::Habits.label(),
			Self::Food => Item::Food.label(),
			Self::ScreenTime => Item::ScreenTime.label(),
			Self::Fitness => Item::Fitness.label(),
			Self::Strength => Item::Strength.label(),
			Self::Flow => Item::Flow.label(),
		}
	}

	/// What its own titles call it.
	fn titled(self) -> &'static str {
		match self {
			Self::Food => "Food",
			Self::ScreenTime => "Screen Time",
			_ => self.label(),
		}
	}

	/// The title over a day of it. Only today's says so: the picker under the
	/// title has any other.
	pub fn day_title(self, day: NaiveDate, today: NaiveDate) -> String {
		if day == today {
			format!("Today's {}", self.titled())
		} else {
			self.titled().to_owned()
		}
	}

	/// The title over one of its tabs, such as "Cardio Statistics".
	pub fn tab_title(self, tab: &str) -> String {
		format!("{} {tab}", self.titled())
	}

	/// The name of its picture in [`footer::LAYERED`], and of its circle.
	pub fn slug(self) -> &'static str {
		match self {
			Self::MultiDay => "multi-day",
			Self::Week => "week",
			Self::TwoWeeks => "two-weeks",
			Self::Timeline => "timeline",
			Self::Tasks => "tasks",
			Self::Toggle => "toggle",
			Self::Routines => "routines",
			Self::Clock => "clock",
			Self::Alarms => "alarms",
			Self::Notepad => "notepad",
			Self::BrainDump => "brain-dump",
			Self::Dashboards => "dashboards",
			Self::Measurements => "measurements",
			Self::Travel => "travel",
			Self::More => "more",
			Self::Settings => "settings",
			Self::Logs => "logs",
			Self::About => "about",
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
			Self::Strength => "strength",
			Self::Flow => "flow",
		}
	}

	/// Its picture, painted in the same way as those of the captures.
	pub fn picture(self) -> Picture {
		match self {
			Self::MultiDay => footer::multi_day,
			Self::Week => footer::week,
			Self::TwoWeeks => footer::two_weeks,
			Self::Timeline => footer::timeline,
			Self::Tasks => footer::tasks,
			Self::Toggle => footer::toggle,
			Self::Routines => footer::routines,
			Self::Clock => footer::clock,
			Self::Alarms => footer::alarms,
			Self::Notepad => footer::notepad,
			Self::BrainDump => footer::brain_dump,
			Self::Dashboards => footer::dashboards,
			Self::Measurements => footer::measurements,
			Self::Travel => footer::travel,
			Self::More => footer::more,
			Self::Settings => footer::settings,
			Self::Logs => footer::logs,
			Self::About => footer::about,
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
			Self::Strength => footer::strength,
			Self::Flow => footer::flow,
		}
	}

	/// How its picture moves. One that the menu bar has too moves as it does there.
	pub fn moves(self) -> Icon {
		match self {
			Self::Timeline => Icon::Agenda,
			Self::Tasks => Icon::Tasks,
			Self::More => Icon::More,
			Self::Settings => Icon::Settings,
			_ => self.view().map_or(Icon::Page(self), Icon::Plan),
		}
	}
}

/// What a circle that adds something adds.
///
/// The add form starts on a task, so [`Self::Task`] opens it as [`Self::Manual`]
/// does. It stands beside the other kinds, where
/// it is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickAction {
	Voice,
	Picture,
	Text,
	Upload,
	Manual,
	Task,
	Event,
	TimeBlock,
	Habit,
}

impl QuickAction {
	pub const ALL: [Self; 9] = [
		Self::Voice,
		Self::Picture,
		Self::Text,
		Self::Upload,
		Self::Manual,
		Self::Task,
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
			Self::Manual | Self::Task | Self::Event | Self::TimeBlock | Self::Habit => {
				Capture::Manual
			}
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
			Self::Task => "Task",
			Self::Event => "Event",
			Self::TimeBlock => "Block",
			Self::Habit => "Habit",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Task => "New task",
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

	/// What it is found under in Settings.
	pub fn category(self) -> Category {
		let page = match self {
			Self::Add(_) => return Category::Add,
			Self::Open(page) => page,
		};
		match page {
			Page::MultiDay
			| Page::Week
			| Page::TwoWeeks
			| Page::Month
			| Page::Agenda
			| Page::Timeline
			| Page::Tasks
			| Page::Toggle => Category::Calendar,
			Page::Life
			| Page::Habits
			| Page::Routines
			| Page::Dashboards
			| Page::Measurements
			| Page::Food
			| Page::ScreenTime
			| Page::Fitness
			| Page::Strength
			| Page::Flow => Category::Health,
			Page::Timer | Page::Clock | Page::Alarms => Category::Clock,
			Page::Notes | Page::Notepad | Page::BrainDump => Category::Notes,
			Page::People | Page::Me | Page::Travel => Category::People,
			Page::More | Page::Settings | Page::Logs | Page::About => Category::App,
		}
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

/// What Settings sorts everything a button can do into, each under its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
	Calendar,
	Add,
	Health,
	Clock,
	Notes,
	People,
	App,
}

impl Category {
	pub const ALL: [Self; 7] = [
		Self::Calendar,
		Self::Add,
		Self::Health,
		Self::Clock,
		Self::Notes,
		Self::People,
		Self::App,
	];

	pub fn title(self) -> &'static str {
		match self {
			Self::Calendar => "Calendar and tasks",
			Self::Add => "Add something",
			Self::Health => "Life and health",
			Self::Clock => "Clock",
			Self::Notes => "Notes",
			Self::People => "People and travel",
			Self::App => "App",
		}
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
	/// The drawer of the rest of the places in the app.
	More,
	/// The form that adds something.
	Add,
	/// What a circle can do.
	#[serde(untagged)]
	Circle(Choice),
}

impl Wide {
	/// What the three do until someone chooses otherwise.
	pub const USUAL: [Self; 3] = [Self::Logs, Self::Toggle, Self::More];

	/// Everything a wide button can do. What it has a way of its own to do is there
	/// once, as that.
	pub fn all() -> impl Iterator<Item = Self> {
		Choice::all().map(|choice| match choice {
			Choice::Open(Page::Logs) => Self::Logs,
			Choice::Open(Page::Toggle) => Self::Toggle,
			Choice::Open(Page::More) => Self::More,
			Choice::Add(QuickAction::Manual) => Self::Add,
			_ => Self::Circle(choice),
		})
	}

	/// What a circle that does the same has.
	pub fn choice(self) -> Choice {
		match self {
			Self::Logs => Choice::Open(Page::Logs),
			Self::Toggle => Choice::Open(Page::Toggle),
			Self::More => Choice::Open(Page::More),
			Self::Add => Choice::Add(QuickAction::Manual),
			Self::Circle(choice) => choice,
		}
	}

	/// The word on the button.
	pub fn name(self) -> &'static str {
		match self {
			Self::Logs => footer::LOGS_LABEL,
			Self::Toggle => Page::Toggle.name(),
			Self::More => Page::More.name(),
			Self::Add => footer::ADD_LABEL,
			Self::Circle(choice) => choice.name(),
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Logs => footer::LOGS_LABEL,
			Self::Toggle => Page::Toggle.label(),
			Self::More => Page::More.label(),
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
			vec![Choice::Open(Page::Strength), Choice::Open(Page::Flow)],
		])
	}

	/// What a button fans out until someone chooses otherwise.
	pub fn usual(side: Side) -> Self {
		use Page::{Agenda, Dashboards, Life, Me, Month, MultiDay, Notepad, Notes, People, Timer};
		match side {
			Side::Left => Self::adding([
				QuickAction::Voice,
				QuickAction::Picture,
				QuickAction::Text,
				QuickAction::Upload,
			]),
			// The views go up from the nearest days out, with Notes and Quick
			// Note beside Agenda and Dashboards to its right.
			Side::Right => Self(
				[
					&[Timer, MultiDay, Me][..],
					&[Life, Month, People],
					&[Notes, Notepad, Agenda, Dashboards],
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

/// Something in the footer that can be given something else to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
	Wide(Slot),
	Circle(Place),
	/// A box that holding a wide button opens, counted from the lowest.
	Box(Slot, usize),
}

/// The two kinds of buttons in the footer that open something when held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Buttons {
	/// The two that fan out circles.
	Round,
	/// The three with [boxes](Stack).
	Wide,
}

impl Buttons {
	pub const ALL: [Self; 2] = [Self::Round, Self::Wide];

	/// What Settings calls the choice of their [`Pace`].
	pub fn pace_title(self) -> &'static str {
		match self {
			Self::Round => "How fast round buttons open",
			Self::Wide => "How fast wide buttons open",
		}
	}
}

/// How soon a button in the footer opens while it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pace {
	Slow,
	Normal,
	Fast,
}

impl Pace {
	pub const ALL: [Self; 3] = [Self::Slow, Self::Normal, Self::Fast];

	/// How long the button is held before it opens. A slide toward what is in it
	/// opens it sooner, and so does a tap on a round one.
	pub const fn hold(self, buttons: Buttons) -> Duration {
		let normal = crate::hold_menu::HOLD.as_millis() as u64;
		Duration::from_millis(match (buttons, self) {
			(Buttons::Round, Self::Slow) => 300,
			(Buttons::Round, Self::Normal) => 150,
			// As it is pressed.
			(Buttons::Round, Self::Fast) => 0,
			(Buttons::Wide, Self::Slow) => 650,
			(Buttons::Wide, Self::Normal) => normal,
			(Buttons::Wide, Self::Fast) => 250,
		})
	}
}

impl fmt::Display for Pace {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::Slow => "Slow",
			Self::Normal => "Normal",
			Self::Fast => "Fast",
		})
	}
}

/// What Settings draws over the footer, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Menu {
	/// The circles of a round button.
	Round(Side),
	/// The boxes of a wide one.
	Held(Slot),
}

impl Menu {
	pub const ALL: [Self; 5] = [
		Self::Round(Side::Left),
		Self::Round(Side::Right),
		Self::Held(Slot::Left),
		Self::Held(Slot::Middle),
		Self::Held(Slot::Right),
	];

	/// Which of the five it is, over what is chosen for it in Settings.
	pub fn title(self) -> &'static str {
		match self {
			Self::Round(side) => side.title(),
			Self::Held(Slot::Left) => "Hold left",
			Self::Held(Slot::Middle) => "Hold middle",
			Self::Held(Slot::Right) => "Hold right",
		}
	}

	/// What choosing its button in Settings does, which draws it.
	pub fn edit_label(self) -> &'static str {
		match self {
			Self::Round(Side::Left) => "Edit the left round button",
			Self::Round(Side::Right) => "Edit the right round button",
			Self::Held(Slot::Left) => "Edit the left wide button",
			Self::Held(Slot::Middle) => "Edit the middle wide button",
			Self::Held(Slot::Right) => "Edit the right wide button",
		}
	}
}

/// A change made to the footer in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
	/// Give a circle something else to do. Others may do the same.
	Choose(Place, Choice),
	/// Another circle at the end of a rung, or on a new one past the last.
	Add(Side, usize),
	/// Take a circle away, and its rung with it if it was the last there.
	Remove(Place),
	/// The usual circles or boxes of one menu again, and the usual wide buttons,
	/// which are what Settings draws together. The other menus stay as they are, and
	/// so does how fast they open.
	Reset(Menu),
	/// Give a wide button something else to do. Others may do the same.
	ChooseWide(Slot, Wide),
	/// Give a wide button's box something else to do.
	ChooseBox(Slot, usize, Choice),
	/// Another box on top of a wide button's.
	AddBox(Slot),
	/// Take a box away. Without any, holding the button does nothing.
	RemoveBox(Slot, usize),
	/// How soon one kind of button opens.
	Pace(Buttons, Pace),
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
	/// What holding each of them opens.
	#[serde(rename = "hold_menus")]
	pub held: [Stack; 3],
	#[serde(rename = "quick_menu_pace")]
	pub round_pace: Pace,
	#[serde(rename = "hold_menu_pace")]
	pub wide_pace: Pace,
	/// What holding the power button shows.
	pub power_menu: crate::tilt_menu::TiltMenu,
}

impl Default for MobileSettings {
	fn default() -> Self {
		Self {
			left: Fan::usual(Side::Left),
			right: Fan::usual(Side::Right),
			wide: Wide::USUAL,
			held: Slot::ALL.map(Stack::usual),
			round_pace: Pace::Fast,
			wide_pace: Pace::Normal,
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

	/// The boxes that holding a wide button opens.
	pub fn held(&self, slot: Slot) -> &Stack {
		&self.held[slot as usize]
	}

	/// How soon one kind of button opens while it is held.
	pub fn pace(&self, buttons: Buttons) -> Pace {
		match buttons {
			Buttons::Round => self.round_pace,
			Buttons::Wide => self.wide_pace,
		}
	}

	pub fn hold(&self, buttons: Buttons) -> Duration {
		self.pace(buttons).hold(buttons)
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

	/// What a new circle or box does: the first thing that no other does yet, out of
	/// what both apps have.
	fn unused(&self) -> Choice {
		let everywhere = |choice: &Choice| match choice {
			Choice::Add(_) => true,
			Choice::Open(page) => page.on_desktop() && page.on_phone(),
		};
		Choice::all()
			.filter(everywhere)
			.find(|choice| {
				let boxed = |stack: &Stack| stack.choices().contains(choice);
				self.place(*choice).is_none() && !self.held.iter().any(boxed)
			})
			.unwrap_or(Choice::Open(Page::Toggle))
	}

	/// Whether a rung has room for another circle, or the fan for another rung
	/// when `rung` is one past its last.
	pub fn can_add(&self, side: Side, rung: usize) -> bool {
		let rungs = &self.fan(side).0;
		match rungs.get(rung) {
			Some(circles) => circles.len() < RING,
			None => rung == rungs.len() && rung < RUNGS,
		}
	}

	/// Whether one menu and the wide buttons are as [`Edit::Reset`] leaves them.
	pub fn is_usual(&self, menu: Menu) -> bool {
		let usual = match menu {
			Menu::Round(side) => *self.fan(side) == Fan::usual(side),
			Menu::Held(slot) => *self.held(slot) == Stack::usual(slot),
		};
		usual && self.wide == Wide::USUAL
	}

	/// Every button keeps at least one circle.
	pub fn can_remove(&self, side: Side) -> bool {
		self.fan(side).choices().nth(1).is_some()
	}

	/// What nothing else leads to while no circle, wide button or box does, for More
	/// to have instead.
	pub fn left_out(&self) -> impl Iterator<Item = Item> + '_ {
		Page::ONLY_HERE
			.into_iter()
			.chain([Page::Logs])
			.filter_map(Page::item)
			.filter(|item| !self.opens().any(|page| page.item() == Some(*item)))
	}

	/// Every page that a circle, a wide button or a box leads to.
	fn opens(&self) -> impl Iterator<Item = Page> + '_ {
		let circles = self.left.choices().chain(self.right.choices());
		let wide = self.wide.iter().map(|wide| wide.choice());
		let boxes = self.held.iter().flat_map(Stack::choices).copied();
		circles
			.chain(wide)
			.chain(boxes)
			.filter_map(|choice| match choice {
				Choice::Open(page) => Some(page),
				Choice::Add(_) => None,
			})
	}

	/// Makes a change, and says which button, circle or box it gave something to do.
	pub fn edit(&mut self, edit: Edit) -> Option<Part> {
		match edit {
			Edit::Choose(place, choice) => {
				*self.circle_mut(place)? = choice;
				Some(Part::Circle(place))
			}
			Edit::Add(side, rung) => {
				if !self.can_add(side, rung) {
					return None;
				}
				let choice = self.unused();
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
			Edit::Reset(menu) => {
				match menu {
					Menu::Round(side) => *self.fan_mut(side) = Fan::usual(side),
					Menu::Held(slot) => self.held[slot as usize] = Stack::usual(slot),
				}
				self.wide = Wide::USUAL;
				None
			}
			Edit::ChooseWide(slot, wide) => {
				self.wide[slot as usize] = wide;
				Some(Part::Wide(slot))
			}
			Edit::ChooseBox(slot, index, choice) => {
				*self.held[slot as usize].get_mut(index)? = choice;
				Some(Part::Box(slot, index))
			}
			Edit::AddBox(slot) => {
				let choice = self.unused();
				let index = self.held[slot as usize].push(choice)?;
				Some(Part::Box(slot, index))
			}
			Edit::RemoveBox(slot, index) => {
				self.held[slot as usize].remove(index);
				None
			}
			Edit::Pace(buttons, pace) => {
				match buttons {
					Buttons::Round => self.round_pace = pace,
					Buttons::Wide => self.wide_pace = pace,
				}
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

	#[test]
	fn titles_say_which_tab_it_is_and_only_today_is_todays() {
		let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
		let yesterday = today.pred_opt().unwrap();
		for (page, name) in [
			(Page::Fitness, "Cardio"),
			(Page::Food, "Food"),
			(Page::ScreenTime, "Screen Time"),
			(Page::Habits, "Habits"),
			(Page::Strength, "Strength"),
			(Page::Flow, "Flow"),
		] {
			assert_eq!(page.day_title(today, today), format!("Today's {name}"));
			assert_eq!(page.day_title(yesterday, today), name);
			assert_eq!(page.tab_title("Settings"), format!("{name} Settings"));
		}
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
			(3, 3)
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
		// Notes and Quick Note sit left of Agenda on the top rung, Dashboards right.
		let notes = middle(Page::Notes);
		let notepad = middle(Page::Notepad);
		let agenda = middle(Page::Agenda);
		let dashboards = middle(Page::Dashboards);
		assert!(notes.0 < notepad.0 && notepad.0 < agenda.0 && agenda.0 < dashboards.0);
		assert!(
			circles
				.iter()
				.all(|(_, spot)| spot.middle().1 <= agenda.1 + 0.001)
		);
	}

	#[test]
	fn a_circle_can_be_given_what_another_has_and_both_keep_it() {
		let mut settings = MobileSettings::default();
		let mut choose = |circle, action| {
			let place = at(Side::Left, 0, circle);
			let picked = settings.edit(Edit::Choose(place, Choice::Add(action)));
			assert_eq!(picked, (circle < 4).then_some(Part::Circle(place)));
			first_rung(&settings)
		};
		assert_eq!(choose(3, Event), adds([Voice, Picture, Text, Event]));
		assert_eq!(choose(0, Event), adds([Event, Picture, Text, Event]));
		assert_eq!(choose(0, Event), adds([Event, Picture, Text, Event]));
		assert_eq!(choose(4, Upload), adds([Event, Picture, Text, Event]));

		// The other button's circles stay as they are too.
		let agenda = at(Side::Right, 2, 1);
		settings.edit(Edit::Choose(agenda, Choice::Open(Page::Habits)));
		assert_eq!(settings.choice(agenda), Some(Choice::Open(Page::Habits)));
		assert_eq!(
			settings.choice(at(Side::Left, 1, 0)),
			Some(Choice::Open(Page::Habits))
		);
	}

	#[test]
	fn circles_and_rungs_are_added_up_to_three_of_four_and_removed_down_to_one() {
		let mut settings = MobileSettings::default();
		// The left button's first two rungs are full, and the third has room for more.
		assert!(!settings.can_add(Side::Left, 0) && !settings.can_add(Side::Left, 3));
		let added = settings.edit(Edit::Add(Side::Left, 2)).unwrap();
		assert_eq!(added, Part::Circle(at(Side::Left, 2, 2)));
		assert_eq!(settings.left.counts(), [4, 4, 3]);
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

		// Both can be filled.
		for side in Side::ALL {
			for rung in 0..RUNGS {
				while settings.edit(Edit::Add(side, rung)).is_some() {}
			}
			assert_eq!(settings.fan(side).counts(), [RING; RUNGS]);
			// Both apps have everything that was put there.
			for choice in settings.fan(side).choices() {
				if let Choice::Open(page) = choice
					&& !Fan::usual(side).choices().any(|usual| usual == choice)
				{
					assert!(page.on_phone() && page.on_desktop(), "{choice}");
				}
			}
		}

		for side in Side::ALL {
			while settings.can_remove(side) {
				settings.edit(Edit::Remove(at(side, 0, 0)));
			}
			settings.edit(Edit::Remove(at(side, 0, 0)));
			assert_eq!(settings.fan(side).counts(), [1], "{side:?} keeps one");
		}
		assert!(settings.left_out().count() >= 2);

		for side in Side::ALL {
			settings.edit(Edit::Reset(Menu::Round(side)));
		}
		assert!(settings.is_default());
		assert_eq!(settings.left_out().count(), 0);
	}

	#[test]
	fn a_wide_button_does_anything_a_circle_can_and_what_another_one_does() {
		let mut settings = MobileSettings::default();
		let month = Wide::Circle(Choice::Open(Page::Month));
		let picked = settings.edit(Edit::ChooseWide(Slot::Middle, month));
		assert_eq!(picked, Some(Part::Wide(Slot::Middle)));
		assert_eq!(settings.wide, [Wide::Logs, month, Wide::More]);
		// Its circle stays.
		assert!(settings.place(Choice::Open(Page::Month)).is_some());
		settings.edit(Edit::ChooseWide(Slot::Left, Wide::More));
		assert_eq!(settings.wide, [Wide::More, month, Wide::More]);
		assert!(
			!settings.is_usual(Menu::Round(Side::Left))
				&& !settings.is_usual(Menu::Round(Side::Right))
		);
		settings.edit(Edit::Reset(Menu::Round(Side::Left)));
		assert!(settings.is_default());

		let all: Vec<_> = Wide::all().collect();
		// Logs, the toggle, More and adding by hand are there once each.
		assert_eq!(all.len(), Choice::all().count());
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
	fn everything_a_button_does_is_under_one_heading_and_none_is_empty() {
		for category in Category::ALL {
			let under = |choice: &Choice| choice.category() == category;
			assert!(Choice::all().filter(under).count() > 2, "{category:?}");
			// A wide button has the same under each, in the same order.
			let wide = Wide::all().map(Wide::choice).filter(under);
			assert!(wide.eq(Choice::all().filter(under)), "{category:?}");
		}
		let sorted = |choice: Choice| Category::ALL.contains(&choice.category());
		assert!(Choice::all().all(sorted));
	}

	#[test]
	fn more_has_what_neither_a_circle_nor_a_wide_button_leads_to() {
		let mut settings = MobileSettings::default();
		let habits = Choice::Open(Page::Habits);
		settings.edit(Edit::Remove(settings.place(habits).unwrap()));
		assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Habits]);
		settings.edit(Edit::ChooseWide(Slot::Left, Wide::Circle(habits)));
		assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Logs]);
		// A circle can have the logs too.
		let logs = Edit::Choose(at(Side::Left, 0, 0), Choice::Open(Page::Logs));
		settings.edit(logs);
		assert_eq!(settings.left_out().count(), 0);
		// The clock is the clock, whichever part of it opens.
		let timer = settings.place(Choice::Open(Page::Timer)).unwrap();
		settings.edit(Edit::Remove(timer));
		assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Clock]);
		let Some(Part::Circle(added)) = settings.edit(Edit::Add(Side::Left, 2)) else {
			panic!("expected room on rung 3");
		};
		settings.edit(Edit::Choose(added, Choice::Open(Page::Clock)));
		assert_eq!(settings.left_out().count(), 0);
	}

	#[test]
	fn a_wide_button_has_up_to_six_boxes_and_as_few_as_none() {
		let mut settings = MobileSettings::default();
		let views = Stack::usual(Slot::Middle);
		assert_eq!(settings.held(Slot::Middle), &views);
		// The buttons at the sides have none until someone adds them.
		for slot in [Slot::Left, Slot::Right] {
			assert!(settings.held(slot).is_empty());
			let added = settings.edit(Edit::AddBox(slot));
			assert_eq!(added, Some(Part::Box(slot, 0)));
		}
		let [logs, more] = [Slot::Left, Slot::Right].map(|slot| settings.held(slot).choices()[0]);
		assert_ne!(logs, more, "a new one does what no other does");

		let voice = Choice::Add(Voice);
		let picked = settings.edit(Edit::ChooseBox(Slot::Left, 0, voice));
		assert_eq!(picked, Some(Part::Box(Slot::Left, 0)));
		assert_eq!(settings.held(Slot::Left).choices(), [voice]);
		assert_eq!(settings.edit(Edit::ChooseBox(Slot::Left, 1, voice)), None);

		while settings.edit(Edit::AddBox(Slot::Middle)).is_some() {}
		let boxes = settings.held(Slot::Middle).choices();
		assert_eq!(boxes.len(), crate::hold_menu::MOST);
		assert_eq!(boxes[..3], *views.choices());

		// Resetting one leaves the others as they are.
		assert!(!settings.is_usual(Menu::Held(Slot::Middle)));
		settings.edit(Edit::Reset(Menu::Held(Slot::Middle)));
		assert!(settings.is_usual(Menu::Held(Slot::Middle)));
		assert!(settings.is_usual(Menu::Round(Side::Left)));
		assert_eq!(settings.held(Slot::Left).choices(), [voice]);

		for slot in Slot::ALL {
			for _ in 0..4 {
				settings.edit(Edit::RemoveBox(slot, 0));
			}
			assert!(settings.held(slot).is_empty(), "{slot:?}");
		}
	}

	#[test]
	fn a_page_only_a_box_leads_to_is_not_in_more() {
		let mut settings = MobileSettings::default();
		let habits = Choice::Open(Page::Habits);
		settings.edit(Edit::Remove(settings.place(habits).unwrap()));
		assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Habits]);
		settings.edit(Edit::ChooseBox(Slot::Middle, 1, habits));
		assert_eq!(settings.left_out().count(), 0);
	}

	#[test]
	fn every_place_in_the_navigation_can_be_chosen() {
		for page in [Page::Toggle, Page::Settings, Page::More, Page::Logs] {
			assert!(Choice::all().any(|choice| choice == Choice::Open(page)));
			assert!(page.on_phone() && page.on_desktop(), "{page:?}");
		}
		// Whatever More leads to can have a button of its own.
		use crate::more_menu::{OVERFLOW, PHONE_ROWS, ROWS};
		let rows = ROWS.iter().chain(&PHONE_ROWS).copied().flatten();
		for item in OVERFLOW.iter().chain(rows) {
			let there = Page::ALL.into_iter().any(|page| page.item() == Some(*item));
			assert!(there, "{item:?}");
		}
		for layout in PlanLayout::ALL {
			let there = Page::ALL
				.into_iter()
				.any(|page| page.view() == Some(layout));
			assert!(there, "{layout:?}");
		}
		// Each has a name of its own, short enough for its circle.
		for (index, choice) in Choice::all().enumerate() {
			assert!(choice.name().chars().count() <= 10, "{choice}");
			let same = |other: &Choice| other.name() == choice.name();
			assert_eq!(Choice::all().position(|other| same(&other)), Some(index));
		}
	}

	/// They are kept by the same words, and a wide button has its own way to.
	#[test]
	fn the_logs_and_the_toggle_are_the_same_on_a_wide_button_as_on_a_circle() {
		for (page, wide) in [
			(Page::Logs, Wide::Logs),
			(Page::Toggle, Wide::Toggle),
			(Page::More, Wide::More),
		] {
			let kept = serde_json::to_value(Wide::Circle(Choice::Open(page))).unwrap();
			assert_eq!(serde_json::from_value::<Wide>(kept).unwrap(), wide);
		}
	}

	#[test]
	fn resetting_one_menu_leaves_the_other_as_it_is() {
		let mut settings = MobileSettings::default();
		let voice = Choice::Add(Voice);
		let notes = at(Side::Right, 2, 0);
		settings.edit(Edit::Choose(notes, voice));
		settings.edit(Edit::Remove(at(Side::Left, 0, 0)));
		settings.edit(Edit::Reset(Menu::Round(Side::Left)));
		assert!(
			settings.is_usual(Menu::Round(Side::Left))
				&& !settings.is_usual(Menu::Round(Side::Right))
		);
		assert_eq!(settings.choice(notes), Some(voice));
		settings.edit(Edit::Reset(Menu::Round(Side::Right)));
		assert!(settings.is_default());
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
	fn what_adds_a_circle_to_a_menu_in_the_middle_has_room_on_a_small_phone() {
		for (rung, count) in (0..RUNGS).flat_map(|rung| (0..RING).map(move |count| (rung, count))) {
			let size = if count == 0 { CIRCLE } else { ADDER };
			let (x, y) = fan_adder(rung, count).middle();
			assert!(x.abs() + size / 2.0 <= 160.0, "{rung} {count}: {x}");
			assert!(y > 0.0, "{rung} {count}: {y}");
			let mut counts = vec![0; rung];
			counts.push(count);
			for circle in fan(&counts) {
				let (a, b) = circle.middle();
				let apart = (a - x).hypot(b - y);
				assert!(apart >= (CIRCLE + size) / 2.0 + 1.0, "{rung} {count}");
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
		// The last rung has only its middle circles, so beside them the one before
		// is the last there is.
		let spots = spots(Side::Right, &[3, 3, 2]);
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
		chosen.edit(Edit::AddBox(Slot::Left));
		chosen.edit(Edit::RemoveBox(Slot::Middle, 1));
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
	fn each_kind_of_button_has_its_own_pace() {
		let mut settings = MobileSettings::default();
		// Until someone chooses, a round button opens as it is pressed.
		assert_eq!(settings.hold(Buttons::Round), Duration::ZERO);
		assert_eq!(settings.hold(Buttons::Wide), crate::hold_menu::HOLD);
		for buttons in Buttons::ALL {
			let [slow, normal, fast] = Pace::ALL.map(|pace| pace.hold(buttons));
			assert!(slow > normal && normal > fast, "{buttons:?}");
		}
		settings.edit(Edit::Pace(Buttons::Round, Pace::Slow));
		assert_eq!(settings.pace(Buttons::Wide), Pace::Normal);
		settings.edit(Edit::Pace(Buttons::Wide, Pace::Fast));
		assert_eq!(settings.pace(Buttons::Round), Pace::Slow);
		for menu in Menu::ALL {
			settings.edit(Edit::Reset(menu));
			assert!(settings.is_usual(menu));
		}
		assert_eq!(settings.pace(Buttons::Round), Pace::Slow, "it stays");

		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		store(
			&path,
			serde_json::json!({"quick_menu_pace": "slow", "hold_menu_pace": "warp"}),
		);
		let loaded = load(&path);
		assert_eq!(loaded.value.mobile.round_pace, Pace::Slow);
		assert_eq!(loaded.value.mobile.wide_pace, Pace::Normal);
		assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
	}

	#[test]
	fn boxes_that_make_no_sense_go_back_and_nothing_else_does() {
		for bad in [
			serde_json::json!([[], ["hologram"], []]),
			serde_json::json!([[], []]),
			serde_json::json!([vec!["life"; crate::hold_menu::MOST + 1], [], []]),
			serde_json::json!("month"),
		] {
			let directory = tempfile::tempdir().unwrap();
			let path = directory.path().join("test.db");
			store(
				&path,
				serde_json::json!({"hold_menus": bad, "quick_menu_right": [["life"]]}),
			);
			let loaded = load(&path);
			let usual = MobileSettings::default().held;
			assert_eq!(loaded.value.mobile.held, usual, "{bad}");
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

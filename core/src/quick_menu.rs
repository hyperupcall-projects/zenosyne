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
/// How wide the footer's two round buttons are, and the picture on one.
pub const BUTTON: f32 = 40.0;
pub const BUTTON_PICTURE: f32 = 25.0;
/// Where the circles fan out from, above the foot. It is a little over the middle
/// of the button, which keeps the lowest of them clear of the footer.
pub const SOURCE: f32 = 24.0;
/// How wide a circle is.
pub const CIRCLE: f32 = 64.0;
/// From the [`SOURCE`] to the middle of each circle, by rung.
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
	/// The [drawer](crate::app_drawer) of every app.
	AllApps,
	/// The one of the apps that nothing in the footer opens.
	OtherApps,
	Settings,
	/// The log of what happens in the background.
	Logs,
	About,
}

impl Page {
	pub const ALL: [Self; 33] = [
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
		Self::AllApps,
		Self::OtherApps,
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
			| Self::AllApps
			| Self::OtherApps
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
			Self::OtherApps => "Other apps",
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
			Self::AllApps => "All apps",
			Self::OtherApps => "Other apps without a button",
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
			Self::AllApps => "all-apps",
			Self::OtherApps => "other-apps",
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
			Self::AllApps => footer::all_apps,
			Self::OtherApps => footer::other_apps,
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
			Page::More
			| Page::AllApps
			| Page::OtherApps
			| Page::Settings
			| Page::Logs
			| Page::About => Category::App,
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
	#[serde(rename = "hold_menus", with = "kept_boxes")]
	pub held: [Stack; 3],
	#[serde(rename = "quick_menu_pace")]
	pub round_pace: Pace,
	#[serde(rename = "hold_menu_pace")]
	pub wide_pace: Pace,
	/// What holding the power button shows.
	pub power_menu: crate::tilt_menu::TiltMenu,
}

/// How the boxes of the three wide buttons are kept. The buttons at the sides once
/// had none to begin with, and that was stored with any change to the others. So an
/// empty list there means that nobody chose, and boxes that were all taken away are
/// kept as a word instead.
mod kept_boxes {
	use serde::{Deserialize, Deserializer, Serialize, Serializer};

	use super::{Slot, Stack};

	#[derive(Serialize, Deserialize)]
	#[serde(rename_all = "snake_case")]
	enum Emptied {
		None,
	}

	#[derive(Serialize, Deserialize)]
	#[serde(untagged)]
	enum Kept {
		Boxes(Stack),
		Emptied(Emptied),
	}

	pub fn serialize<S: Serializer>(held: &[Stack; 3], to: S) -> Result<S::Ok, S::Error> {
		let kept = Slot::ALL.map(|slot| match &held[slot as usize] {
			boxes if boxes.is_empty() && slot != Slot::Middle => Kept::Emptied(Emptied::None),
			boxes => Kept::Boxes(boxes.clone()),
		});
		kept.serialize(to)
	}

	pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<[Stack; 3], D::Error> {
		let mut slots = Slot::ALL.into_iter();
		Ok(<[Kept; 3]>::deserialize(from)?.map(|kept| {
			let slot = slots.next().unwrap_or(Slot::Middle);
			match kept {
				Kept::Boxes(boxes) if boxes.is_empty() && slot != Slot::Middle => {
					Stack::usual(slot)
				}
				Kept::Boxes(boxes) => boxes,
				Kept::Emptied(Emptied::None) => Stack::default(),
			}
		}))
	}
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

	/// Whether something in the footer leads to `page`. The toggle leads to both
	/// pages it goes between.
	pub fn has_place(&self, page: Page) -> bool {
		let toggled = matches!(page, Page::Timeline | Page::Tasks);
		self.opens()
			.any(|open| open == page || (toggled && open == Page::Toggle))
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
mod tests;

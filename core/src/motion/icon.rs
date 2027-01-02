//! How each picture in the navigation moves when it is pressed. Every picture
//! does what the thing it shows would do: sliders slide, a stopwatch's hand
//! goes round, a tree sways.
//!
//! A picture is a list of parts, in the order both apps draw them, and
//! [`Icon::part`] says where each one is at a time from 0 to 1. The desktop
//! asks on every frame, and the phone's stylesheet is written from the same
//! answers by [`css`].

use std::f32::consts::{PI, TAU};
use std::fmt::Write;

use super::{ICON, keyframes, spring};
use crate::footer;
use crate::more_menu::MASONRY_TILES;
use crate::quick_menu::Page;
use crate::theme::plan_layout::PlanLayout;
use crate::theme::settings_sliders::{SLIDERS, Slider, TRACK_END, TRACK_START};
use crate::theme::tab_icons::TabIcon;
use crate::theme::{calendar_page, clock_icon};

/// A picture in the navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
	/// The calendar page: its header, its two rings, then its days.
	Agenda,
	/// The green tile, then its check.
	Tasks,
	/// The parts of the planning view's miniature.
	Plan(PlanLayout),
	/// The four tiles.
	More,
	/// The crown, the face, then the hand's sweep.
	Clock,
	/// The trunk and branches, then the leaves.
	Life,
	/// For each slider: its active track, the rest of it, and its knob.
	Settings,
	/// The shapes of a page tab's line icon.
	Tab(TabIcon),
	/// The layers of the Food Tracker's cookbook, for adding a recipe.
	Recipe,
	/// The layers of a page's picture in the quick menus. Those that the menu bar
	/// has too move as they do there: see [`Page::moves`].
	Page(Page),
}

/// How one part differs from how it is drawn at rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
	/// Moved by this much, on the picture's 24-unit square.
	pub dx: f32,
	pub dy: f32,
	/// Scaled and turned about this point.
	pub origin: (f32, f32),
	pub scale: (f32, f32),
	/// In radians, clockwise.
	pub angle: f32,
	/// How much of its line is drawn, from its start.
	pub drawn: f32,
}

impl Default for Part {
	fn default() -> Self {
		Self::REST
	}
}

const MIDDLE: (f32, f32) = (12.0, 12.0);

impl Part {
	pub const REST: Self = Self {
		dx: 0.0,
		dy: 0.0,
		origin: MIDDLE,
		scale: (1.0, 1.0),
		angle: 0.0,
		drawn: 1.0,
	};

	fn moved(dx: f32, dy: f32) -> Self {
		Self {
			dx,
			dy,
			..Self::REST
		}
	}

	fn scaled(origin: (f32, f32), scale: (f32, f32)) -> Self {
		Self {
			origin,
			scale,
			..Self::REST
		}
	}

	fn turned(origin: (f32, f32), angle: f32) -> Self {
		Self {
			origin,
			angle,
			..Self::REST
		}
	}

	fn drawn(drawn: f32) -> Self {
		Self {
			drawn,
			..Self::REST
		}
	}

	pub fn is_at_rest(self) -> bool {
		Self {
			origin: MIDDLE,
			..self
		} == Self::REST
	}
}

/// `t` for the `index`th of `count` parts that go one after another, with each
/// taking `length` of the whole.
fn staggered(t: f32, index: usize, count: usize, length: f32) -> f32 {
	let gap = (1.0 - length) / count.saturating_sub(1).max(1) as f32;
	((t - gap * index as f32) / length).clamp(0.0, 1.0)
}

/// Shrinks a little, then springs back to full size.
fn pop(t: f32, smallest: f32) -> f32 {
	if t <= 0.0 || t >= 1.0 {
		return 1.0;
	}
	const TURN: f32 = 0.22;
	if t < TURN {
		1.0 + (smallest - 1.0) * (t / TURN)
	} else {
		smallest + (1.0 - smallest) * spring((t - TURN) / (1.0 - TURN))
	}
}

/// Up and down once, with a small second bounce.
fn hop(t: f32, height: f32) -> f32 {
	keyframes(
		&[
			(0.0, 0.0),
			(0.3, -height),
			(0.6, 0.0),
			(0.78, -height * 0.3),
			(1.0, 0.0),
		],
		t,
	)
}

/// From side to side, dying away.
fn sway(t: f32, reach: f32) -> f32 {
	reach * (t * 2.0 * TAU).sin() * (1.0 - t) * (t * PI).sin().min(0.6) / 0.6
}

/// A line that is wiped away and drawn again from its start.
fn redrawn(t: f32) -> f32 {
	if t <= 0.0 || t >= 1.0 {
		1.0
	} else {
		keyframes(&[(0.0, 0.0), (0.12, 0.0), (0.7, 1.0), (1.0, 1.0)], t)
	}
}

/// Where a slider's knob is at `t`: over to the far side of its track, past
/// it a little, and back.
pub fn knob_x(slider: Slider, t: f32) -> f32 {
	let across = TRACK_START + TRACK_END - slider.knob_x;
	slider.knob_x
		+ (across - slider.knob_x)
			* keyframes(
				&[
					(0.0, 0.0),
					(0.4, 1.12),
					(0.52, 1.0),
					(0.88, -0.14),
					(1.0, 0.0),
				],
				t,
			)
}

fn center([x, y, width, height]: [f32; 4]) -> (f32, f32) {
	(x + width / 2.0, y + height / 2.0)
}

impl Icon {
	/// The name of its CSS classes.
	pub fn slug(self) -> &'static str {
		match self {
			Self::Agenda => "agenda",
			Self::Tasks => "tasks",
			Self::Plan(PlanLayout::MultiDay) => "plan-multi-day",
			Self::Plan(PlanLayout::Week) => "plan-week",
			Self::Plan(PlanLayout::TwoWeeks) => "plan-two-weeks",
			Self::Plan(PlanLayout::Month) => "plan-month",
			Self::Plan(PlanLayout::AgendaList) => "plan-agenda",
			Self::More => "more",
			Self::Clock => "clock",
			Self::Life => "life",
			Self::Settings => "settings",
			Self::Tab(TabIcon::Areas) => "tab-areas",
			Self::Tab(TabIcon::Timeline) => "tab-timeline",
			Self::Tab(TabIcon::Review) => "tab-review",
			Self::Tab(TabIcon::Locations) => "tab-locations",
			Self::Tab(TabIcon::Connections) => "tab-connections",
			Self::Tab(TabIcon::Schedule) => "tab-schedule",
			Self::Tab(TabIcon::Unfinished) => "tab-unfinished",
			Self::Tab(TabIcon::Inbox) => "tab-inbox",
			Self::Tab(TabIcon::Today) => "tab-today",
			Self::Tab(TabIcon::Backlog) => "tab-backlog",
			Self::Tab(TabIcon::Task) => "tab-task",
			Self::Tab(TabIcon::Habit) => "tab-habit",
			Self::Tab(TabIcon::Sunrise) => "tab-sunrise",
			Self::Tab(TabIcon::Workouts) => "tab-workouts",
			Self::Tab(TabIcon::Statistics) => "tab-statistics",
			Self::Tab(TabIcon::Sliders) => "tab-sliders",
			Self::Page(Page::Habits) => "page-habits",
			Self::Page(Page::Food) => "page-food",
			Self::Page(Page::ScreenTime) => "page-screen-time",
			Self::Page(Page::Fitness) => "page-fitness",
			Self::Page(Page::Strength) => "page-strength",
			Self::Page(Page::Flow) => "page-flow",
			Self::Page(Page::Life) => "page-life",
			Self::Page(Page::Timer) => "page-timer",
			Self::Page(Page::Notes) => "page-notes",
			Self::Page(Page::People) => "page-people",
			Self::Page(Page::Me) => "page-me",
			Self::Page(Page::MultiDay) => "page-multi-day",
			Self::Page(Page::Month) => "page-month",
			Self::Page(Page::Agenda) => "page-agenda",
			Self::Page(Page::Week) => "page-week",
			Self::Page(Page::TwoWeeks) => "page-two-weeks",
			Self::Page(Page::Timeline) => "page-timeline",
			Self::Page(Page::Tasks) => "page-tasks",
			Self::Page(Page::Toggle) => "page-toggle",
			Self::Page(Page::Routines) => "page-routines",
			Self::Page(Page::Clock) => "page-clock",
			Self::Page(Page::Alarms) => "page-alarms",
			Self::Page(Page::Notepad) => "page-notepad",
			Self::Page(Page::BrainDump) => "page-brain-dump",
			Self::Page(Page::Dashboards) => "page-dashboards",
			Self::Page(Page::Measurements) => "page-measurements",
			Self::Page(Page::Travel) => "page-travel",
			Self::Page(Page::More) => "page-more",
			Self::Page(Page::AllApps) => "page-all-apps",
			Self::Page(Page::OtherApps) => "page-other-apps",
			Self::Page(Page::Settings) => "page-settings",
			Self::Page(Page::Logs) => "page-logs",
			Self::Page(Page::About) => "page-about",
			Self::Tab(TabIcon::Limits) => "tab-limits",
			Self::Tab(TabIcon::Food) => "tab-food",
			Self::Tab(TabIcon::Water) => "tab-water",
			Self::Recipe => "recipe",
		}
	}

	/// The class of its part at `index`. Parts that move as one share it.
	pub fn class(self, index: usize) -> String {
		format!("mv-{}-{}", self.slug(), self.leader(index))
	}

	/// The first of the parts that the one at `index` moves as one with.
	fn leader(self, index: usize) -> usize {
		let starts: &[usize] = match self {
			Self::Tab(TabIcon::Sunrise) => &[0, 4],
			Self::Page(Page::Habits) => &[0, 1, 2],
			Self::Page(Page::Food) => &[0, 4],
			Self::Page(Page::ScreenTime) => &[0, 3],
			Self::Page(Page::Fitness) => &[0],
			Self::Page(Page::Strength) => &[0],
			Self::Page(Page::Life) => &[0, 3],
			Self::Page(Page::Timer) => &[0, 1, 5, 6],
			Self::Page(Page::Notes) => &[0, 4, 5, 6],
			Self::Page(Page::People) => &[0, 4],
			Self::Page(Page::Me) => &[0, 3, 5],
			Self::Page(Page::Toggle) => &[0, 9],
			Self::Page(Page::Clock) => &[0, 2, 3, 4],
			Self::Page(Page::Alarms) => &[0],
			Self::Page(Page::Notepad) => &[0, 2, 5],
			Self::Page(Page::BrainDump) => &[0, 2, 3],
			Self::Page(Page::Travel) => &[0, 1],
			Self::Page(Page::Routines) => &[0, 1],
			Self::Page(Page::OtherApps) => &[0, 3, 6],
			Self::Recipe => &[0, 2, 6],
			_ => return index,
		};
		let led = starts.partition_point(|start| *start <= index);
		starts[led - 1]
	}

	pub fn all() -> impl Iterator<Item = Self> {
		[
			Self::Agenda,
			Self::Tasks,
			Self::More,
			Self::Clock,
			Self::Life,
			Self::Settings,
			Self::Recipe,
		]
		.into_iter()
		.chain(PlanLayout::ALL.into_iter().map(Self::Plan))
		.chain(TabIcon::ALL.into_iter().map(Self::Tab))
		.chain(
			Page::ALL
				.into_iter()
				.filter(|page| page.moves() == Self::Page(*page))
				.map(Self::Page),
		)
	}

	pub fn parts(self) -> usize {
		match self {
			Self::Agenda => 1 + calendar_page::RINGS.len() + calendar_page::DAYS.len(),
			Self::Tasks | Self::Life => 2,
			Self::Plan(layout) => layout.parts().len(),
			Self::More => MASONRY_TILES.len(),
			Self::Clock => 3,
			Self::Settings => 3 * SLIDERS.len(),
			Self::Tab(tab) => tab.picture().len(),
			Self::Page(page) => page.picture()(false).len(),
			Self::Recipe => footer::recipe(false).len(),
		}
	}

	/// Where the part at `index` is at `t`. At rest at 0 and at 1.
	pub fn part(self, index: usize, t: f32) -> Part {
		if t <= 0.0 || t >= 1.0 {
			return Part::REST;
		}
		match self {
			Self::Agenda => agenda(index, t),
			Self::Tasks => match index {
				0 => {
					let scale = pop(t, 0.88);
					Part::scaled(MIDDLE, (scale, scale))
				}
				_ => Part::drawn(redrawn(t)),
			},
			Self::Plan(layout) => plan(layout, index, t),
			Self::More => {
				let (_, tile) = MASONRY_TILES[index];
				let origin = center(tile);
				// Top left, top right, bottom right, bottom left.
				let turn = [0, 3, 1, 2][index];
				let scale = pop(staggered(t, turn, 4, 0.62), 0.45);
				Part::scaled(origin, (scale, scale))
			}
			Self::Clock => match index {
				// Pressed in, as a stopwatch is started.
				0 => Part::moved(
					0.0,
					keyframes(&[(0.0, 0.0), (0.16, 1.7), (0.36, -0.4), (0.5, 0.0)], t),
				),
				1 => Part::REST,
				_ => {
					let [x, y] = clock_icon::CENTER;
					let around = keyframes(&[(0.1, 0.0), (0.82, 1.05), (1.0, 1.0)], t);
					Part::turned((x, y), TAU * around)
				}
			},
			Self::Life => match index {
				0 => Part::REST,
				// The crown moves; the foot of the trunk does not.
				_ => Part {
					scale: (pop(t, 0.93), pop(t, 0.93)),
					..Part::turned((12.0, 18.0), sway(t, 11_f32.to_radians()))
				},
			},
			Self::Settings => settings(index, t),
			Self::Tab(tab) => tab_part(tab, index, t),
			// The cover opens from the spine, and falls shut again.
			Self::Recipe => match index {
				2..=5 => Part::scaled(
					(5.4, 12.0),
					(
						keyframes(&[(0.0, 1.0), (0.4, 0.2), (0.75, 1.08), (1.0, 1.0)], t),
						1.0,
					),
				),
				_ => Part::REST,
			},
			Self::Page(page) => match page.moves() {
				Self::Page(page) => page_part(page, index, t),
				moves => moves.part(index, t),
			},
		}
	}
}

/// The page is turned: its rings hop and its days are dealt out again.
fn agenda(index: usize, t: f32) -> Part {
	let rings = calendar_page::RINGS.len();
	match index {
		0 => Part::moved(0.0, hop(t, 0.9)),
		index if index <= rings => Part::moved(0.0, hop(staggered(t, index - 1, rings, 0.85), 1.6)),
		index => {
			let day = index - 1 - rings;
			let scale = pop(staggered(t, day, calendar_page::DAYS.len(), 0.55), 0.3);
			Part::scaled(center(calendar_page::DAYS[day].0), (scale, scale))
		}
	}
}

/// Its days grow in one after another, and the events drop into them.
fn plan(layout: PlanLayout, index: usize, t: f32) -> Part {
	let parts = layout.parts();
	let (shape, _) = parts[index];
	let t = staggered(t, index, parts.len(), 0.6);
	let (x, y) = middle(shape);
	let scale = pop(t, 0.4);
	match layout {
		// Columns rise from their foot.
		PlanLayout::MultiDay | PlanLayout::Week => Part::scaled((x, 22.0), (1.0, scale)),
		// Rows and lines run out from the left.
		PlanLayout::TwoWeeks => Part::scaled((2.0, y), (scale, 1.0)),
		PlanLayout::AgendaList => Part::moved(-7.0 * (1.0 - scale), 0.0),
		PlanLayout::Month => Part::scaled((x, y), (scale, scale)),
	}
}

fn middle(shape: crate::more_menu::Shape) -> (f32, f32) {
	use crate::more_menu::Shape;
	match shape {
		Shape::RoundedRect {
			x,
			y,
			width,
			height,
			..
		} => center([x, y, width, height]),
		Shape::Circle { x, y, .. } | Shape::Arc { x, y, .. } => (x, y),
		_ => MIDDLE,
	}
}

fn settings(index: usize, t: f32) -> Part {
	let which = index / 3;
	let rest = SLIDERS[which];
	// The lower knob sets off a moment after the upper one.
	let now = Slider {
		knob_x: knob_x(rest, staggered(t, which, SLIDERS.len(), 0.88)),
		..rest
	};
	let length = |(from, to): (f32, f32)| (to - from).max(0.01);
	match index % 3 {
		0 => Part::scaled(
			(TRACK_START, rest.y),
			(
				length(now.active_track()) / length(rest.active_track()),
				1.0,
			),
		),
		1 => Part::scaled(
			(TRACK_END, rest.y),
			(length(now.rest_track()) / length(rest.rest_track()), 1.0),
		),
		_ => Part::moved(now.knob_x - rest.knob_x, 0.0),
	}
}

fn tab_part(tab: TabIcon, index: usize, t: f32) -> Part {
	let shapes = tab.picture();
	let in_turn = |length| staggered(t, index, shapes.len(), length);
	match tab {
		TabIcon::Areas => {
			let scale = pop(in_turn(0.6), 0.4);
			Part::scaled(middle(shapes[index]), (scale, scale))
		}
		TabIcon::Timeline => {
			let side = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
			Part::moved(side * -hop(in_turn(0.75), 3.0), 0.0)
		}
		TabIcon::Review => match index {
			0 => Part::REST,
			_ => Part::drawn(redrawn(t)),
		},
		TabIcon::Locations => Part::moved(0.0, hop(t, 3.0)),
		TabIcon::Connections => match index {
			0 | 1 => {
				let scale = pop(in_turn(0.6), 0.4);
				Part::scaled(middle(shapes[index]), (scale, scale))
			}
			_ => Part::REST,
		},
		TabIcon::Schedule => match index {
			0 | 1 => Part::REST,
			_ => Part::moved(0.0, hop(t, 2.0)),
		},
		TabIcon::Unfinished => match index {
			0 => Part::REST,
			_ => Part::turned(MIDDLE, sway(t, 26_f32.to_radians())),
		},
		TabIcon::Inbox => match index {
			0 => Part::REST,
			// Something lands in the tray.
			_ => Part::moved(0.0, -hop(t, 1.8)),
		},
		TabIcon::Today => match index {
			0 => {
				let scale = pop(t, 0.7);
				Part::scaled(MIDDLE, (scale, scale))
			}
			// The rays turn to where the next one was.
			_ => Part::turned(MIDDLE, TAU / 8.0 * spring(t)),
		},
		TabIcon::Backlog => match index {
			// The lid lifts.
			0 => Part {
				dy: hop(t, 2.2),
				..Part::turned(
					(3.5, 9.0),
					-keyframes(&[(0.0, 0.0), (0.3, 0.12), (0.6, 0.0)], t),
				)
			},
			_ => Part::REST,
		},
		// Ticked, as the Tasks picture is.
		TabIcon::Task => Icon::Tasks.part(index, t),
		TabIcon::Habit => match index {
			0 => {
				let scale = pop(t, 0.8);
				Part::scaled(MIDDLE, (scale, scale))
			}
			// Its check bounces: done once, and then again.
			_ => Part::moved(0.0, hop(t, 2.0)),
		},
		TabIcon::Sunrise => match index {
			0..=3 => Part::moved(0.0, hop(t, 1.8)),
			_ => Part::REST,
		},
		// Lift the whole dumbbell together, then set it back down.
		TabIcon::Workouts => Part::moved(0.0, hop(t, 2.5)),
		TabIcon::Statistics => {
			let scale = pop(in_turn(0.6), 0.3);
			Part::scaled((12.0, 20.0), (1.0, scale))
		}
		TabIcon::Sliders => {
			let slid = keyframes(
				&[
					(0.0, 0.0),
					(0.4, 1.1),
					(0.52, 1.0),
					(0.88, -0.12),
					(1.0, 0.0),
				],
				t,
			);
			match index {
				4 => Part::moved(-6.0 * slid, 0.0),
				5 => Part::moved(6.0 * slid, 0.0),
				_ => Part::REST,
			}
		}
		// Turned over, to start again.
		TabIcon::Limits => Part::turned(MIDDLE, PI * spring(t)),
		// The knife cuts beside the fork that holds.
		TabIcon::Food => match index {
			0 | 1 => Part::turned((7.0, 21.0), sway(t, 8_f32.to_radians())),
			_ => Part::moved(0.0, hop(t, 2.4)),
		},
		// It falls, and lands round.
		TabIcon::Water => {
			let tall = pop(t, 0.78);
			Part {
				dy: hop(t, 2.2),
				..Part::scaled((12.0, 20.6), (2.0 - tall, tall))
			}
		}
	}
}

fn page_part(page: Page, index: usize, t: f32) -> Part {
	match page {
		Page::Habits => match index {
			0 => Part::REST,
			// The day comes round again, and is ticked off.
			1 => Part::turned(
				MIDDLE,
				TAU * keyframes(&[(0.0, 0.0), (0.75, 1.04), (1.0, 1.0)], t),
			),
			_ => {
				let scale = pop(t, 0.6);
				Part::scaled(MIDDLE, (scale, scale))
			}
		},
		// It swings from its stalk, and the leaf flutters.
		Page::Food => match index {
			0..=3 => Part::turned((11.0, 3.5), sway(t, 14_f32.to_radians())),
			_ => Part::turned((12.6, 5.2), sway(t, -32_f32.to_radians())),
		},
		// The hourglass is turned over, and over again.
		Page::ScreenTime => match index {
			0..=2 => Part::REST,
			_ => Part::turned(
				(12.0, 11.8),
				TAU * keyframes(&[(0.0, 0.0), (0.4, 0.5), (0.55, 0.5), (1.0, 1.0)], t),
			),
		},
		// Two strides, up on its toe.
		Page::Fitness => Part {
			dy: hop(t, 2.4),
			..Part::turned((20.0, 19.0), -hop(t, 0.24))
		},
		// Pressed overhead and set back down.
		Page::Strength => Part::moved(
			0.0,
			keyframes(
				&[
					(0.0, 0.0),
					(0.35, -3.2),
					(0.55, -3.2),
					(0.85, 0.5),
					(1.0, 0.0),
				],
				t,
			),
		),
		// Three waves rippling one after another.
		Page::Flow => {
			let phase = staggered(t, index, 3, 0.7);
			Part::moved(
				keyframes(&[(0.0, 0.0), (0.35, 2.2), (0.75, -1.2), (1.0, 0.0)], phase),
				keyframes(&[(0.0, 0.0), (0.5, -1.0), (1.0, 0.0)], phase),
			)
		}
		// As in the menu bar: the tree sways, and the stopwatch is pressed and
		// its time goes round.
		Page::Life => Icon::Life.part(usize::from(index >= 3), t),
		Page::Timer => match index {
			0 => Icon::Clock.part(0, t),
			5 => Icon::Clock.part(2, t),
			_ => Part::REST,
		},
		// Its lines are written again, one after another.
		Page::Notes => match index {
			0..=3 => Part::REST,
			_ => Part::drawn(redrawn(staggered(t, index - 4, 3, 0.6))),
		},
		// They bob up in turn, the one in front first.
		Page::People => {
			let turn = usize::from(index < 4);
			Part::moved(0.0, hop(staggered(t, turn, 2, 0.75), 2.0))
		}
		// The head tilts to one side and the other, over the shoulders.
		Page::Me => match index {
			3 | 4 => Part::turned((12.0, 17.0), sway(t, 13_f32.to_radians())),
			_ => Part::REST,
		},
		// The calendar and the tasks change places, and change back.
		Page::Toggle => {
			let across = keyframes(
				&[
					(0.0, 0.0),
					(0.4, 1.12),
					(0.52, 1.0),
					(0.88, -0.12),
					(1.0, 0.0),
				],
				t,
			);
			let away = if index < 9 { 5.0 } else { -7.0 };
			Part::moved(away * across, away * across)
		}
		// The minute hand goes round once.
		Page::Clock => match index {
			3 => Part::turned(
				MIDDLE,
				TAU * keyframes(&[(0.0, 0.0), (0.78, 1.04), (1.0, 1.0)], t),
			),
			_ => Part::REST,
		},
		// It rings, rocking on its feet.
		Page::Alarms => Part::turned((12.0, 21.0), sway(t, 15_f32.to_radians())),
		// The sheet is lifted from its rings, and falls back.
		Page::Notepad => match index {
			2..=4 => Part::scaled(
				(12.0, 5.4),
				(
					1.0,
					keyframes(&[(0.0, 1.0), (0.4, 0.2), (0.75, 1.06), (1.0, 1.0)], t),
				),
			),
			_ => Part::REST,
		},
		// One bubble after the other rises to the cloud.
		Page::BrainDump => {
			let (turn, origin) = match index {
				3 => (0, (5.2, 21.7)),
				2 => (1, (8.2, 18.9)),
				_ => (2, (12.0, 9.0)),
			};
			let scale = pop(
				staggered(t, turn, 3, 0.6),
				if turn == 2 { 0.86 } else { 0.3 },
			);
			Part::scaled(origin, (scale, scale))
		}
		// The bars rise again, one after another.
		Page::Dashboards => match index {
			0 | 1 => Part::REST,
			_ => Part::scaled(
				(12.0, 18.0),
				(1.0, pop(staggered(t, index - 2, 3, 0.65), 0.25)),
			),
		},
		// Its marks are drawn from one end to the other.
		Page::Measurements => match index {
			0 | 1 => Part::REST,
			_ => Part::drawn(redrawn(staggered(t, index - 2, 4, 0.55))),
		},
		// The pin hops, and lands on its spot.
		Page::Travel => match index {
			0 => Part::REST,
			_ => Part::moved(0.0, hop(t, 3.0)),
		},
		// The arrow comes back around.
		Page::Routines => match index {
			0 => Part::REST,
			_ => Part::turned(
				MIDDLE,
				TAU * keyframes(&[(0.0, 0.0), (0.75, 1.05), (1.0, 1.0)], t),
			),
		},
		// The prompt is typed again, then what follows it.
		Page::Logs => match index {
			5 | 6 => Part::drawn(redrawn(staggered(t, index - 5, 2, 0.65))),
			_ => Part::REST,
		},
		// The i bounces its dot.
		Page::About => match index {
			2 => Part::moved(0.0, hop(t, 2.2)),
			_ => Part::REST,
		},
		// The apps come up from the top left corner to the other one.
		Page::AllApps => {
			let (x, y) = middle(page.picture()(false)[index].shape);
			let scale = pop(staggered(t, index % 3 + index / 3, 5, 0.6), 0.35);
			Part::scaled((x, y), (scale, scale))
		}
		// They jump up in turn to be seen, a row at a time.
		Page::OtherApps => Part::moved(0.0, hop(staggered(t, index / 3, 3, 0.7), 1.6)),
		Page::MultiDay
		| Page::Week
		| Page::TwoWeeks
		| Page::Month
		| Page::Agenda
		| Page::Timeline
		| Page::Tasks
		| Page::More
		| Page::Settings => page.moves().part(index, t),
	}
}

/// How many steps the stylesheet writes each part's movement in.
const STEPS: usize = 12;

/// A number for the stylesheet, without zeros nobody needs.
fn short(value: f32, digits: usize) -> String {
	let text = format!("{value:.digits$}");
	let text = text.trim_end_matches('0').trim_end_matches('.');
	match text {
		"" | "0" | "-0" => "0".into(),
		_ => match text.strip_prefix('-') {
			Some(text) => format!("-{}", text.trim_start_matches('0')),
			None => text.trim_start_matches('0').into(),
		},
	}
}

/// The same as a length.
fn pixels(value: f32) -> String {
	match short(value, 2).as_str() {
		"0" => "0".into(),
		length => format!("{length}px"),
	}
}

/// Where a part is at a step of its keyframes. One that has turned to where it
/// looks the same as at rest is still turned at the last step, or the browser
/// would turn it all the way back on the way there.
fn pose(icon: Icon, index: usize, step: usize) -> Part {
	let part = icon.part(index, step as f32 / STEPS as f32);
	let end = icon.part(index, 0.9999);
	if step == STEPS && end.angle.abs() > 0.1 {
		return Part {
			origin: end.origin,
			angle: end.angle,
			..part
		};
	}
	part
}

/// The phone's rules: a part moves while something around it has
/// `data-playing`.
pub fn css() -> String {
	let mut css = String::new();
	for icon in Icon::all() {
		// Parts that move as one, such as the sun's rays, share their steps.
		let mut written: Vec<(String, String)> = Vec::new();
		for index in 0..icon.parts() {
			let at = |step: usize| pose(icon, index, step);
			if icon.leader(index) != index || (0..=STEPS).all(|step| at(step).is_at_rest()) {
				continue;
			}
			let name = icon.class(index);
			let (x, y) = at(STEPS / 2).origin;
			let draws = (0..=STEPS).any(|step| at(step).drawn < 1.0);
			let any = |test: fn(Part) -> bool| (0..=STEPS).any(|step| test(at(step)));
			let moves = any(|part| part.dx != 0.0 || part.dy != 0.0);
			let turns = any(|part| part.angle != 0.0);
			let scales = any(|part| part.scale != (1.0, 1.0));
			let mut frames = String::new();
			for step in 0..=STEPS {
				let part = at(step);
				let _ = write!(
					frames,
					"{}%{{",
					short(step as f32 * 100.0 / STEPS as f32, 2)
				);
				if draws {
					// Paths drawn in have `pathLength` 1. A round cap shows
					// even where nothing is drawn, so go a little past it.
					let hidden = if part.drawn <= 0.0 {
						1.01
					} else {
						1.0 - part.drawn
					};
					let _ = write!(
						frames,
						"stroke-dasharray:1 1;stroke-dashoffset:{}",
						short(hidden, 3)
					);
				} else if part.is_at_rest() {
					frames.push_str("transform:none");
				} else {
					frames.push_str("transform:");
					if moves {
						let _ =
							write!(frames, "translate({},{})", pixels(part.dx), pixels(part.dy));
					}
					if turns {
						let _ = write!(frames, "rotate({}rad)", short(part.angle, 3));
					}
					if scales {
						let _ = write!(
							frames,
							"scale({},{})",
							short(part.scale.0, 3),
							short(part.scale.1, 3)
						);
					}
				}
				frames.push('}');
			}
			let steps = match written.iter().find(|(same, _)| *same == frames) {
				Some((_, earlier)) => earlier.clone(),
				None => {
					let _ = writeln!(css, "@keyframes {name}{{{frames}}}");
					written.push((frames, name.clone()));
					name.clone()
				}
			};
			let _ = writeln!(
				css,
				"[data-playing] .{name}{{transform-box:view-box;transform-origin:{x:.2}px {y:.2}px;animation:{steps} {}ms linear}}",
				ICON.as_millis()
			);
		}
	}
	css
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_picture_moves_and_ends_where_it_began() {
		for icon in Icon::all() {
			let parts = 0..icon.parts();
			assert!(
				parts.clone().any(|part| !icon.part(part, 0.4).is_at_rest()),
				"{icon:?} never moves"
			);
			for part in parts {
				assert_eq!(icon.part(part, 0.0), Part::REST);
				assert_eq!(icon.part(part, 1.0), Part::REST);
			}
		}
	}

	#[test]
	fn no_part_jumps_as_it_comes_to_rest() {
		for icon in Icon::all() {
			for index in 0..icon.parts() {
				let end = icon.part(index, 0.999);
				let near = |a: f32, b: f32| (a - b).abs() < 0.08;
				assert!(near(end.dx, 0.0) && near(end.dy, 0.0), "{icon:?} {index}");
				assert!(near(end.scale.0, 1.0) && near(end.scale.1, 1.0));
				// A whole turn, or a ray's share of one, looks the same.
				let turns = end.angle / (TAU / 8.0);
				assert!((turns - turns.round()).abs() < 0.08, "{icon:?} {index}");
				assert!(near(end.drawn, 1.0));
			}
		}
	}

	#[test]
	fn parts_that_share_a_class_move_alike() {
		for icon in Icon::all() {
			for index in 0..icon.parts() {
				let leader = icon.leader(index);
				for t in [0.1, 0.35, 0.6, 0.9] {
					assert_eq!(
						icon.part(index, t),
						icon.part(leader, t),
						"{icon:?} {index}"
					);
				}
			}
		}
	}

	#[test]
	fn slugs_are_unique() {
		let slugs: Vec<_> = Icon::all().map(Icon::slug).collect();
		let unique: std::collections::HashSet<_> = slugs.iter().collect();
		assert_eq!(unique.len(), slugs.len());
	}

	#[test]
	fn the_knobs_cross_their_tracks_without_leaving_them() {
		use crate::theme::settings_sliders::{KNOB_RADIUS, STROKE_WIDTH};
		let half = KNOB_RADIUS + STROKE_WIDTH / 2.0;
		for slider in SLIDERS {
			let mut furthest = 0.0_f32;
			for step in 0..=100 {
				let x = knob_x(slider, step as f32 / 100.0);
				furthest = furthest.max((x - slider.knob_x).abs());
				assert!(x - half >= 0.0 && x + half <= 24.0, "{x}");
			}
			assert!(furthest > 5.0);
		}
	}

	#[test]
	fn numbers_in_the_stylesheet_are_short() {
		assert_eq!(short(0.0, 2), "0");
		assert_eq!(short(-0.001, 2), "0");
		assert_eq!(short(100.0, 2), "100");
		assert_eq!(short(8.333_33, 2), "8.33");
		assert_eq!(short(-0.5, 3), "-.5");
		assert_eq!(pixels(1.2), "1.2px");
		assert_eq!(pixels(0.0), "0");
	}

	#[test]
	fn nothing_turns_back_at_the_last_step() {
		for icon in Icon::all() {
			for part in 0..icon.parts() {
				let last = pose(icon, part, STEPS).angle;
				let before = icon.part(part, 0.999).angle;
				assert!(
					(last - before).abs() < 0.1,
					"{icon:?} {part}: {before} {last}"
				);
			}
		}
	}

	#[test]
	fn the_stylesheet_moves_every_icon() {
		let css = css();
		for icon in Icon::all() {
			assert!(css.contains(&format!("@keyframes mv-{}-", icon.slug())));
			for part in 0..icon.parts() {
				let moves = (0..=STEPS)
					.any(|step| !icon.part(part, step as f32 / STEPS as f32).is_at_rest());
				let rule = format!("[data-playing] .{}{{", icon.class(part));
				assert_eq!(css.contains(&rule), moves, "{rule}");
			}
		}
		// Every rule goes by steps that are there.
		for rule in css.split("animation:").skip(1) {
			let steps = rule.split_once(' ').unwrap().0;
			assert!(css.contains(&format!("@keyframes {steps}{{")), "{steps}");
		}
		assert!(css.len() < 85_000, "{}", css.len());
	}
}

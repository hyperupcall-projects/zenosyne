//! How the apps move: springy, with a tree that grows as the day gets done.
//!
//! The desktop and the phone draw with different toolkits, so this holds what
//! they must agree on: the easing curves, how long things take, which moments
//! ([`Cue`]) get leaves, and how each picture in the navigation moves when it
//! is pressed ([`icon`]). Everything is a pure function of time.
//!
//! Leaves belong to tasks, the timeline, routines, habits and life goals.
//! Timers and ordinary controls are springy and nothing more.

pub mod growth;
pub mod icon;

use std::time::Duration;

/// How far a pressed control shrinks, for a control as small as a button.
pub const PRESS_SCALE: f32 = 0.9;
/// The most a pressed control's edge moves in, in pixels, so a wide row gives
/// as little as a button does.
pub const PRESS_INSET: f32 = 5.0;
/// How far a control that casts a shadow rises under the pointer, in pixels.
/// One that lies flat stays where it is.
pub const HOVER_LIFT: f32 = 2.0;
/// How long a control takes to settle after a press or a hover.
pub const PRESS: Duration = Duration::from_millis(220);
/// How long a row squashes for.
pub const SQUASH: Duration = Duration::from_millis(420);
/// How long a leaf takes to reach the tree.
pub const FLIGHT: Duration = Duration::from_millis(700);
/// How long after the one before it each leaf of a group sets off.
pub const FLIGHT_GAP: Duration = Duration::from_millis(110);
/// How long the tree bounces when a leaf lands.
pub const LAND: Duration = Duration::from_millis(320);
/// How long a page takes to slide in. Quick, so it never holds anyone up.
pub const PAGE: Duration = Duration::from_millis(170);
/// How far a page slides, in pixels. Small, so it is felt more than seen.
pub const PAGE_SLIDE: f32 = 9.0;
/// How much of the page is still hidden as it starts to slide.
pub const PAGE_FADE: f32 = 0.45;
/// How long a navigation picture moves for.
pub const ICON: Duration = Duration::from_millis(560);

/// The control points of the spring a pressed control returns on. It goes past
/// its end and comes back.
pub const SPRING: [f32; 4] = [0.3, 1.9, 0.5, 1.0];
/// The control points of the curve everything without a bounce uses.
pub const EASE_OUT: [f32; 4] = [0.2, 0.7, 0.2, 1.0];

/// Where a CSS `cubic-bezier` curve is at `t`, both from 0 to 1.
pub fn bezier([x1, y1, x2, y2]: [f32; 4], t: f32) -> f32 {
	if t <= 0.0 {
		return 0.0;
	}
	if t >= 1.0 {
		return 1.0;
	}
	let curve = |a: f32, b: f32, s: f32| {
		let rest = 1.0 - s;
		3.0 * rest * rest * s * a + 3.0 * rest * s * s * b + s * s * s
	};
	// `x` only ever rises with `s`, so halving finds it.
	let (mut low, mut high) = (0.0, 1.0);
	for _ in 0..20 {
		let middle = (low + high) / 2.0;
		if curve(x1, x2, middle) < t {
			low = middle;
		} else {
			high = middle;
		}
	}
	curve(y1, y2, (low + high) / 2.0)
}

pub fn spring(t: f32) -> f32 {
	bezier(SPRING, t)
}

pub fn ease_out(t: f32) -> f32 {
	bezier(EASE_OUT, t)
}

/// `cubic-bezier(…)`, for the stylesheet.
pub fn css([x1, y1, x2, y2]: [f32; 4]) -> String {
	format!("cubic-bezier({x1}, {y1}, {x2}, {y2})")
}

/// The scale of a control this wide while it is held down.
pub fn press_scale(width: f32) -> f32 {
	PRESS_SCALE.max(1.0 - 2.0 * PRESS_INSET / width.max(1.0))
}

/// Where `t` is between keyframes of (time, value), eased between each two.
pub fn keyframes(frames: &[(f32, f32)], t: f32) -> f32 {
	let Some(&(first, start)) = frames.first() else {
		return 0.0;
	};
	if t <= first {
		return start;
	}
	for pair in frames.windows(2) {
		let ((from, a), (to, b)) = (pair[0], pair[1]);
		if t <= to {
			let share = (t - from) / (to - from).max(f32::EPSILON);
			let eased = share * share * (3.0 - 2.0 * share);
			return a + (b - a) * eased;
		}
	}
	frames[frames.len() - 1].1
}

/// The width and height, as scales, of something squashed by `k` at `t`: it
/// goes flat and wide, tall and thin, and settles.
pub fn squash(k: f32, t: f32) -> (f32, f32) {
	(
		keyframes(
			&[
				(0.0, 1.0),
				(0.22, 1.0 + 0.4 * k),
				(0.5, 1.0 - 0.35 * k),
				(0.75, 1.0 + 0.12 * k),
				(1.0, 1.0),
			],
			t,
		),
		keyframes(
			&[
				(0.0, 1.0),
				(0.22, 1.0 - k),
				(0.5, 1.0 + 0.45 * k),
				(0.75, 1.0 - 0.12 * k),
				(1.0, 1.0),
			],
			t,
		),
	)
}

/// The size of something squashed by `k` at `t` where it can only be scaled
/// evenly: it gives, swells and settles.
pub fn bounce(k: f32, t: f32) -> f32 {
	keyframes(
		&[
			(0.0, 1.0),
			(0.22, 1.0 - 0.6 * k),
			(0.5, 1.0 + 0.4 * k),
			(0.75, 1.0 - 0.1 * k),
			(1.0, 1.0),
		],
		t,
	)
}

/// How far through `length` something that began `elapsed` ago is, or `None`
/// once it is over.
pub fn progress(elapsed: Duration, length: Duration) -> Option<f32> {
	(elapsed < length).then(|| elapsed.as_secs_f32() / length.as_secs_f32())
}

/// Something the user did, or that happened, which the app answers with
/// movement, a sound, and leaves if it is part of living well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
	/// Another page.
	Open,
	/// The next or previous step of a routine.
	Step,
	/// Something new was added.
	Add,
	/// A task or milestone was done.
	Tick,
	/// It was not done after all. Nothing on the tree withers for it.
	Undo,
	/// Something on the timeline was picked up.
	Lift,
	/// It was put down.
	Drop,
	/// Something was put in its place on a page the person arranges, such as a
	/// dashboard. Springy only.
	Arrange,
	/// A habit was kept.
	Habit,
	/// A habit was kept for a week running.
	Streak,
	/// Work on a task or a routine began.
	Start,
	/// Time for a break.
	Break,
	/// Everything planned for today is done.
	AllDone,
	/// A goal or objective was reached.
	Goal,
	/// The day was shut down.
	Shutdown,
	/// A timer or the stopwatch began. Springy only.
	TimerStart,
	/// A timer ran out. Springy only, and silent, as its alarm rings.
	TimerEnd,
}

/// The leaves a [`Cue`] lets go of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Leaves {
	/// These fly from where it happened to the Life tree.
	pub to_tree: u8,
	/// These burst out from where it happened and fall.
	pub scatter: u8,
	/// These drift down from the top of the window.
	pub shower: u8,
	/// These are brown, and float gently away.
	pub brown: u8,
}

impl Cue {
	pub const ALL: [Self; 17] = [
		Self::Open,
		Self::Step,
		Self::Add,
		Self::Tick,
		Self::Undo,
		Self::Lift,
		Self::Drop,
		Self::Arrange,
		Self::Habit,
		Self::Streak,
		Self::Start,
		Self::Break,
		Self::AllDone,
		Self::Goal,
		Self::Shutdown,
		Self::TimerStart,
		Self::TimerEnd,
	];

	pub fn name(self) -> &'static str {
		match self {
			Self::Open => "open",
			Self::Step => "step",
			Self::Add => "add",
			Self::Tick => "tick",
			Self::Undo => "undo",
			Self::Lift => "lift",
			Self::Drop => "drop",
			Self::Arrange => "arrange",
			Self::Habit => "habit",
			Self::Streak => "streak",
			Self::Start => "start",
			Self::Break => "break",
			Self::AllDone => "all-done",
			Self::Goal => "goal",
			Self::Shutdown => "shutdown",
			Self::TimerStart => "timer-start",
			Self::TimerEnd => "timer-end",
		}
	}

	pub fn leaves(self) -> Leaves {
		let none = Leaves::default();
		match self {
			Self::Tick | Self::Habit => Leaves { to_tree: 1, ..none },
			Self::Streak => Leaves { to_tree: 7, ..none },
			Self::Goal => Leaves {
				to_tree: 1,
				scatter: 14,
				..none
			},
			Self::AllDone => Leaves {
				to_tree: 1,
				shower: 20,
				..none
			},
			Self::Shutdown => Leaves { shower: 12, ..none },
			Self::Break => Leaves { shower: 8, ..none },
			Self::Start | Self::Drop => Leaves { scatter: 4, ..none },
			Self::Add => Leaves { scatter: 3, ..none },
			Self::Undo => Leaves { brown: 1, ..none },
			Self::Open
			| Self::Step
			| Self::Lift
			| Self::Arrange
			| Self::TimerStart
			| Self::TimerEnd => none,
		}
	}

	/// How hard the thing it happened to is squashed, and for how long.
	pub fn squash(self) -> (f32, Duration) {
		let ms = Duration::from_millis;
		match self {
			Self::Tick => (0.14, SQUASH),
			Self::Undo => (0.07, SQUASH),
			Self::Drop | Self::Arrange => (0.2, ms(480)),
			Self::Habit | Self::Streak => (0.3, ms(460)),
			Self::Start => (0.25, SQUASH),
			Self::Break => (0.2, ms(480)),
			Self::Goal => (0.1, ms(600)),
			Self::TimerEnd | Self::TimerStart => (0.12, ms(700)),
			_ => (0.12, SQUASH),
		}
	}
}

/// A brown leaf's color, the same in either theme.
pub const BROWN_LEAF: iced_core::Color = iced_core::Color::from_rgb8(0xB9, 0x8A, 0x45);

/// Where a leaf is and how it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
	pub x: f32,
	pub y: f32,
	/// In radians.
	pub angle: f32,
	pub scale: f32,
	pub alpha: f32,
}

/// How a leaf travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
	ToTree,
	Scatter,
	Shower,
	Brown,
}

/// One leaf in the air.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leaf {
	pub path: Path,
	/// Counts up within its group, for its color and to keep it apart from
	/// the others.
	pub index: usize,
	/// How long after the moment it sets off.
	pub delay: Duration,
	pub length: Duration,
	/// Its width and height.
	pub size: f32,
}

/// A number from 0 to 1 that looks picked at random but is always the same for
/// the same leaf, so a leaf does not jump about between frames.
fn scatter(index: usize, salt: u32) -> f32 {
	let mut x = (index as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
	x ^= x >> 15;
	x = x.wrapping_mul(0x2C1B_3C6D);
	x ^= x >> 12;
	x = x.wrapping_mul(0x297A_2D39);
	x ^= x >> 15;
	(x % 10_000) as f32 / 10_000.0
}

impl Leaves {
	/// Every leaf of the group.
	pub fn each(self) -> impl Iterator<Item = Leaf> {
		let group = |path, count: u8| {
			(0..usize::from(count)).map(move |index| {
				let ms = Duration::from_millis;
				let index_ms = index as u64;
				let (delay, length, size) = match path {
					Path::ToTree => (FLIGHT_GAP * index as u32, FLIGHT, 12.0),
					Path::Scatter => (ms(0), ms(620), 7.0 + 4.0 * scatter(index, 1)),
					Path::Shower => (
						ms(index_ms * 45),
						ms(1500 + (700.0 * scatter(index, 2)) as u64),
						8.0 + 6.0 * scatter(index, 3),
					),
					Path::Brown => (ms(0), ms(900), 10.0),
				};
				Leaf {
					path,
					index,
					delay,
					length,
					size,
				}
			})
		};
		group(Path::Shower, self.shower)
			.chain(group(Path::Scatter, self.scatter))
			.chain(group(Path::Brown, self.brown))
			.chain(group(Path::ToTree, self.to_tree))
	}

	/// When the last leaf is gone.
	pub fn length(self) -> Duration {
		self.each()
			.map(|leaf| leaf.delay + leaf.length)
			.max()
			.unwrap_or_default()
	}
}

impl Leaf {
	/// Where the leaf is `elapsed` after its moment, having left `from`, on
	/// its way to the tree at `to`, in a window of this width and height.
	/// `None` before it leaves and once it is gone.
	pub fn at(
		self,
		elapsed: Duration,
		from: (f32, f32),
		to: (f32, f32),
		(width, height): (f32, f32),
	) -> Option<Pose> {
		let t = progress(elapsed.checked_sub(self.delay)?, self.length)?;
		let random = |salt| scatter(self.index, salt);
		Some(match self.path {
			Path::ToTree => {
				// An arc that lifts off before it heads over.
				let along = t * t * (3.0 - 2.0 * t);
				let lift = (t * std::f32::consts::PI).sin();
				Pose {
					x: from.0 + (to.0 - from.0) * along,
					y: from.1 + (to.1 - from.1) * along - 26.0 * lift,
					angle: 330_f32.to_radians() * along,
					scale: keyframes(&[(0.0, 0.3), (0.2, 1.25), (0.8, 1.0), (1.0, 0.55)], t),
					alpha: keyframes(&[(0.0, 1.0), (0.9, 1.0), (1.0, 0.4)], t),
				}
			}
			Path::Scatter => {
				let angle = std::f32::consts::TAU * (self.index as f32 * 0.382 + 0.1 * random(4));
				let reach = (18.0 + 26.0 * random(5)) * ease_out(t);
				Pose {
					x: from.0 + reach * angle.cos(),
					y: from.1 + reach * angle.sin() + 22.0 * t * t,
					angle: angle + 4.0 * t,
					scale: keyframes(&[(0.0, 0.2), (0.25, 1.0), (1.0, 0.8)], t),
					alpha: keyframes(&[(0.0, 1.0), (0.6, 1.0), (1.0, 0.0)], t),
				}
			}
			Path::Shower => {
				let sway = (t * 6.0 + 6.0 * random(6)).sin();
				Pose {
					x: width * random(7) + 22.0 * sway,
					y: -16.0 + (height + 16.0) * (0.55 + 0.4 * random(8)) * t,
					angle: 7.0 * t + 6.0 * random(9),
					scale: 1.0,
					alpha: keyframes(&[(0.0, 1.0), (0.65, 1.0), (1.0, 0.0)], t),
				}
			}
			Path::Brown => Pose {
				x: from.0 + keyframes(&[(0.0, 0.0), (0.5, 16.0), (1.0, -4.0)], t),
				y: from.1 + 80.0 * t,
				angle: 200_f32.to_radians() * t,
				scale: 1.0,
				alpha: keyframes(&[(0.0, 1.0), (0.6, 1.0), (1.0, 0.0)], t),
			},
		})
	}
}

/// A leaf's travel written out for the phone's script, which knows where the
/// press and the tree are only once it runs. Each step is how much of the
/// press's, the tree's and the window's x to add to an x of its own, the same
/// for y, then the angle, scale and opacity.
pub fn steps(leaf: Leaf) -> Vec<[f32; 11]> {
	const STEPS: u32 = 14;
	(0..STEPS)
		.map(|step| {
			let elapsed = leaf.delay
				+ leaf
					.length
					.mul_f32(step as f32 / (STEPS - 1) as f32 * 0.999);
			let nowhere = (0.0, 0.0);
			let at = |from, to, size| {
				leaf.at(elapsed, from, to, size).unwrap_or(Pose {
					x: 0.0,
					y: 0.0,
					angle: 0.0,
					scale: 0.0,
					alpha: 0.0,
				})
			};
			let own = at(nowhere, nowhere, nowhere);
			// Every path adds these up, so one unit of each says how much.
			let unit = (1.0, 1.0);
			let from = at(unit, nowhere, nowhere);
			let to = at(nowhere, unit, nowhere);
			let size = at(nowhere, nowhere, unit);
			[
				from.x - own.x,
				to.x - own.x,
				size.x - own.x,
				own.x,
				from.y - own.y,
				to.y - own.y,
				size.y - own.y,
				own.y,
				own.angle,
				own.scale,
				own.alpha,
			]
		})
		.collect()
}

/// The outline of a leaf one unit square about its middle: two sharp corners
/// and two round ones. Its first point, then curves by their two control
/// points and where they end.
pub const LEAF_FROM: (f32, f32) = (-0.5, -0.5);
pub const LEAF_CURVES: [[(f32, f32); 3]; 2] = [
	[(0.25, -0.5), (0.5, -0.25), (0.5, 0.5)],
	[(-0.25, 0.5), (-0.5, 0.25), (-0.5, -0.5)],
];

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_spring_goes_past_its_end_and_settles_on_it() {
		assert_eq!(spring(0.0), 0.0);
		assert_eq!(spring(1.0), 1.0);
		let highest = (0..=100)
			.map(|t| spring(t as f32 / 100.0))
			.fold(0.0, f32::max);
		assert!((1.05..1.4).contains(&highest), "{highest}");
		let steepest = (0..=100)
			.map(|t| ease_out(t as f32 / 100.0))
			.fold(0.0, f32::max);
		assert!(steepest <= 1.0);
	}

	#[test]
	fn the_phones_steps_put_a_leaf_where_the_desktop_draws_it() {
		let (from, to, size) = ((40.0, 500.0), (330.0, 20.0), (360.0, 720.0));
		for leaf in Cue::ALL.into_iter().flat_map(|cue| cue.leaves().each()) {
			let steps = steps(leaf);
			let last = (steps.len() - 1) as f32;
			for (index, step) in steps.into_iter().enumerate() {
				let elapsed = leaf.delay + leaf.length.mul_f32(index as f32 / last * 0.999);
				let pose = leaf.at(elapsed, from, to, size).unwrap();
				let [a, b, c, x, d, e, f, y, ..] = step;
				let x = a * from.0 + b * to.0 + c * size.0 + x;
				let y = d * from.1 + e * to.1 + f * size.1 + y;
				assert!(
					(x - pose.x).abs() < 0.1 && (y - pose.y).abs() < 0.1,
					"{leaf:?} {index}: {x},{y} is not {pose:?}"
				);
			}
		}
	}

	#[test]
	fn a_wide_row_gives_no_more_than_a_few_pixels() {
		assert_eq!(press_scale(30.0), PRESS_SCALE);
		let row = 400.0;
		assert!((row * (1.0 - press_scale(row)) / 2.0 - PRESS_INSET).abs() < 0.01);
	}

	#[test]
	fn a_squash_starts_and_ends_at_rest() {
		for cue in Cue::ALL {
			let (k, length) = cue.squash();
			assert_eq!(squash(k, 0.0), (1.0, 1.0));
			assert_eq!(squash(k, 1.0), (1.0, 1.0));
			assert!(length <= Duration::from_millis(700));
		}
		let (wide, short) = squash(0.2, 0.22);
		assert!(wide > 1.0 && short < 1.0);
	}

	#[test]
	fn only_what_makes_life_better_grows_the_tree() {
		for cue in [
			Cue::Open,
			Cue::Step,
			Cue::Lift,
			Cue::TimerStart,
			Cue::TimerEnd,
		] {
			assert_eq!(cue.leaves(), Leaves::default(), "{cue:?}");
		}
		for cue in [Cue::Tick, Cue::Habit, Cue::Streak, Cue::Goal, Cue::AllDone] {
			assert!(cue.leaves().to_tree > 0, "{cue:?}");
		}
	}

	#[test]
	fn a_leaf_leaves_where_it_was_done_and_lands_on_the_tree() {
		let (from, to, window) = ((40.0, 300.0), (330.0, 20.0), (380.0, 700.0));
		let leaf = Cue::Tick.leaves().each().next().unwrap();
		let start = leaf.at(Duration::ZERO, from, to, window).unwrap();
		assert_eq!((start.x, start.y), from);
		let end = leaf
			.at(FLIGHT - Duration::from_millis(1), from, to, window)
			.unwrap();
		assert!((end.x - to.0).abs() < 1.0 && (end.y - to.1).abs() < 1.0);
		assert_eq!(leaf.at(FLIGHT, from, to, window), None);
	}

	#[test]
	fn every_leaf_is_gone_by_the_end_of_its_group() {
		for cue in Cue::ALL {
			let leaves = cue.leaves();
			for leaf in leaves.each() {
				assert_eq!(
					leaf.at(leaves.length(), (0.0, 0.0), (9.0, 9.0), (100.0, 100.0)),
					None
				);
			}
			assert!(leaves.length() < Duration::from_millis(3200));
		}
	}

	#[test]
	fn names_are_unique() {
		let names: std::collections::HashSet<_> = Cue::ALL.map(Cue::name).into_iter().collect();
		assert_eq!(names.len(), Cue::ALL.len());
	}
}

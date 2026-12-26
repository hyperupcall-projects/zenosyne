//! The quick menu: two rings of circles that fan out from the middle of the
//! footer. The inner four add something, and the outer four open a page.
//!
//! The desktop and the phone lay the circles out and aim at them by the same
//! numbers. The phone's `quick_menu.js` aims as [`aim`] does.

use serde::{Deserialize, Serialize};

use crate::ai_input::Capture;
use crate::footer::{self, Picture};
use crate::more_menu::Item;

/// How many circles each ring has.
pub const RING: usize = 4;
/// How wide a circle is.
pub const CIRCLE: f32 = 64.0;
/// From the middle of the button to the middle of each circle, on the inner
/// and the outer ring.
pub const REACH: [f32; 2] = [112.0, 188.0];
/// How far to either side of straight up a ring's first and last circle are, in
/// degrees, for one circle to four. The outer ring spans less, so that it fits
/// a phone 320 pixels wide.
const SPREAD: [[f32; RING]; 2] = [[0.0, 35.0, 55.0, 67.5], [0.0, 20.0, 32.0, 42.0]];

/// How far a slide goes before it picks, and how near it returns to let go.
pub const PICK: f32 = 28.0;
pub const CANCEL: f32 = 20.0;
/// How far past the circles' directions a slide still counts, in degrees.
pub const PAST: f32 = 40.0;
/// How far past the outermost ring's middle a slide lets go of its circle, and
/// how near it returns to pick one again. That is about half a circle clear of
/// the last one, so a slide that only overshoots it still picks it.
pub const LEAVE: f32 = 72.0;
pub const RETURN: f32 = 60.0;
/// How much nearer another circle must be to take over, in pixels, so a slide
/// resting between two does not flicker.
pub const STICK: f32 = 12.0;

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

/// Where the `index`th of `count` circles on a ring is, from the left.
fn spot(ring: usize, index: usize, count: usize) -> Spot {
	let share = index as f32 / (count.max(2) - 1) as f32;
	let aside = SPREAD[ring][count - 1] * (1.0 - 2.0 * share);
	let (y, x) = (90.0 + aside).to_radians().sin_cos();
	Spot {
		reach: REACH[ring],
		x,
		y,
	}
}

/// Where the circles are: the inner ring from left to right, then the outer.
pub fn spots() -> [Spot; 2 * RING] {
	std::array::from_fn(|index| spot(index / RING, index % RING, RING))
}

/// The same for a menu with fewer circles: `inner` and `outer` of them, each at
/// most [`RING`].
pub fn fan(inner: usize, outer: usize) -> Vec<Spot> {
	[inner, outer]
		.into_iter()
		.enumerate()
		.flat_map(|(ring, count)| (0..count).map(move |index| spot(ring, index, count)))
		.collect()
}

/// The circle a slide points at, having gone `right` and `up` from the button.
/// `held` is the one it pointed at before. A short slide has to be in a
/// circle's direction, a longer one reaches the outer ring, and one that goes
/// on well past that points at nothing again.
pub fn aim(right: f32, up: f32, held: Option<usize>) -> Option<usize> {
	let distance = right.hypot(up);
	let (near, far) = if held.is_some() {
		(CANCEL, LEAVE)
	} else {
		(PICK, RETURN)
	};
	if distance < near || distance >= REACH[1] + far {
		return None;
	}
	let scale = distance.clamp(REACH[0], REACH[1]) / distance;
	let off = |index: usize, spot: Spot| {
		let (x, y) = spot.middle();
		let away = (right * scale - x).hypot(up * scale - y);
		away - if held == Some(index) { STICK } else { 0.0 }
	};
	let (index, spot) = spots()
		.into_iter()
		.enumerate()
		.min_by(|(a, first), (b, second)| off(*a, *first).total_cmp(&off(*b, *second)))?;
	let along = (right * spot.x + up * spot.y) / distance;
	(along >= PAST.to_radians().cos()).then_some(index)
}

/// A page a circle of the outer ring opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
	Habits,
	Food,
	ScreenTime,
	Fitness,
}

impl Page {
	/// The circles, from left to right.
	pub const ALL: [Self; RING] = [Self::Habits, Self::Food, Self::ScreenTime, Self::Fitness];

	pub fn item(self) -> Item {
		match self {
			Self::Habits => Item::Habits,
			Self::Food => Item::Food,
			Self::ScreenTime => Item::ScreenTime,
			Self::Fitness => Item::Fitness,
		}
	}

	/// The word inside the circle, which [`Self::label`] always contains.
	pub fn name(self) -> &'static str {
		match self {
			Self::Habits => "Habits",
			Self::Food => "Food",
			Self::ScreenTime => "Screen",
			Self::Fitness => "Fitness",
		}
	}

	pub fn label(self) -> &'static str {
		self.item().label()
	}

	/// Its picture, painted in the same way as the inner ring's.
	pub fn picture(self) -> Picture {
		match self {
			Self::Habits => footer::habits,
			Self::Food => footer::food,
			Self::ScreenTime => footer::screen_time,
			Self::Fitness => footer::fitness,
		}
	}
}

/// What one circle of the inner ring adds.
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

/// What the quick menu's inner ring adds, on every device. The phone's
/// settings choose it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MobileSettings {
	/// The circles, from the left of the fan to the right.
	pub quick_menu: [QuickAction; RING],
}

impl Default for MobileSettings {
	fn default() -> Self {
		Self {
			quick_menu: [
				QuickAction::Voice,
				QuickAction::Picture,
				QuickAction::Text,
				QuickAction::Upload,
			],
		}
	}
}

impl MobileSettings {
	pub fn is_default(&self) -> bool {
		*self == Self::default()
	}

	/// Gives a circle an action. If another circle has it, the two trade, so
	/// no action is ever on two circles.
	pub fn set_quick_action(&mut self, circle: usize, action: QuickAction) {
		if circle >= self.quick_menu.len() {
			return;
		}
		match self.quick_menu.iter().position(|other| *other == action) {
			Some(other) => self.quick_menu.swap(circle, other),
			None => self.quick_menu[circle] = action,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use QuickAction::{Event, Picture, Text, Upload, Voice};

	#[test]
	fn an_action_moves_between_circles_instead_of_being_doubled() {
		let mut settings = MobileSettings::default();
		settings.set_quick_action(3, Event);
		assert_eq!(settings.quick_menu, [Voice, Picture, Text, Event]);
		settings.set_quick_action(0, Event);
		assert_eq!(settings.quick_menu, [Event, Picture, Text, Voice]);
		settings.set_quick_action(0, Event);
		assert_eq!(settings.quick_menu, [Event, Picture, Text, Voice]);
		settings.set_quick_action(4, Upload);
		assert_eq!(settings.quick_menu, [Event, Picture, Text, Voice]);
	}

	/// `distance` pixels away, `angle` degrees above the right.
	fn slide(angle: f32, distance: f32, held: Option<usize>) -> Option<usize> {
		let (y, x) = angle.to_radians().sin_cos();
		aim(x * distance, y * distance, held)
	}

	#[test]
	fn the_circles_keep_apart_and_fit_a_narrow_phone() {
		assert_eq!(fan(RING, RING), spots());
		for (inner, outer) in
			(1..=RING).flat_map(|inner| (0..=RING).map(move |outer| (inner, outer)))
		{
			let middles: Vec<_> = fan(inner, outer).into_iter().map(Spot::middle).collect();
			assert_eq!(middles.len(), inner + outer);
			for (index, a) in middles.iter().enumerate() {
				assert!(a.0.abs() + CIRCLE / 2.0 <= 160.0, "{index}: {a:?}");
				for b in &middles[..index] {
					let apart = (a.0 - b.0).hypot(a.1 - b.1);
					assert!(
						apart >= CIRCLE + 8.0,
						"{inner} and {outer}, {index}: {apart}"
					);
				}
			}
			let (inner, outer) = middles.split_at(inner);
			for ring in [inner, outer] {
				assert!(ring.is_sorted_by(|a, b| a.0 < b.0), "left to right");
				let sum: f32 = ring.iter().map(|circle| circle.0).sum();
				assert!(sum.abs() < 0.01, "as many to either side");
			}
		}
	}

	#[test]
	fn a_slide_picks_the_inner_ring_by_direction_and_the_outer_by_going_further() {
		for (index, spot) in spots().into_iter().enumerate() {
			let (x, y) = spot.middle();
			assert_eq!(aim(x, y, None), Some(index));
			// Past the outer ring, the direction is enough.
			if index >= RING {
				assert_eq!(aim(x * 1.3, y * 1.3, None), Some(index));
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
	fn a_slide_well_past_the_last_ring_picks_nothing() {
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
		for page in Page::ALL {
			assert!(page.label().contains(page.name()), "{page:?}");
		}
		for action in QuickAction::ALL {
			let (label, name) = (action.label().to_lowercase(), action.name().to_lowercase());
			assert!(label.contains(&name), "{label}: {name}");
		}
	}

	#[test]
	fn the_circles_are_kept_in_the_database() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		crate::settings::update(&path, |config: &mut crate::config::Config| {
			assert_eq!(config.mobile, MobileSettings::default());
			config.mobile.set_quick_action(1, Event);
		})
		.unwrap();
		let loaded = crate::settings::load::<crate::config::Config>(&path, |_| {}).unwrap();
		assert_eq!(loaded.value.mobile.quick_menu, [Voice, Event, Text, Upload]);

		// A circle a newer version stored puts the usual four back, and
		// leaves every other setting alone.
		crate::settings::save(
			&path,
			&serde_json::json!({}),
			&serde_json::json!({
				"mobile": {"quick_menu": ["voice", "hologram", "text", "upload"]},
				"calendar": {"day_end_hour": 3},
			}),
		)
		.unwrap();
		let loaded = crate::settings::load::<crate::config::Config>(&path, |_| {}).unwrap();
		assert_eq!(loaded.value.mobile, MobileSettings::default());
		assert_eq!(loaded.value.calendar.day_end_hour, 3);
		assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
	}
}

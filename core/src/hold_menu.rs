//! What holding one of the footer's [wide buttons](crate::quick_menu::Wide)
//! opens: boxes stacked over the button and joined to it by a neck, which passes
//! between the round buttons. A tap still does what the button does. Holding it,
//! sliding up from it, or on the desktop clicking it with the right button opens
//! the boxes; slide to one and let go, or lift and then tap one. Each does what a
//! circle of the [quick menus](crate::quick_menu) can.
//!
//! While the button is held, a shadow rises inside it, and gets to its top as they
//! open. The rest of the screen darkens only then, all at once, as it does behind
//! the quick menus.
//!
//! The desktop and the phone lay the boxes out and aim at them by the same
//! numbers. The phone's `hold_menu.js` aims as [`aim`] does.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::quick_menu::{Choice, Page, Slot};

/// How many boxes a button can have.
pub const MOST: usize = 6;
/// How tall a box is, and how wide.
pub const ROW: f32 = 44.0;
pub const WIDTH: f32 = 216.0;
/// From the top of the footer to the lowest box. The round buttons beside the neck
/// rise less than this.
pub const NECK: f32 = 26.0;
/// The least between the boxes and the sides of the screen.
pub const EDGE: f32 = 6.0;

/// How long a press is held before the boxes open, unless Settings says otherwise
/// with another [`Pace`](crate::quick_menu::Pace). The task list has the same.
pub const HOLD: Duration = Duration::from_millis(400);
/// How long before the shadow sets off, so that a tap does not flash it.
pub const WAIT: Duration = Duration::from_millis(90);
/// How long the shadow takes to go all the way back down, and the boxes to go.
pub const BACK: Duration = Duration::from_millis(140);
/// How far down from its upper edge the shadow is still getting darker.
pub const SOFT: f32 = 10.0;

/// How far a finger moves before it is a slide. Going up, that opens the boxes.
pub const SLIDE: f32 = 10.0;
/// How far above the boxes, and beside them, a slide still picks one.
pub const PAST: (f32, f32) = (34.0, 44.0);

/// What a box says: all of what it does where that fits.
pub fn name(choice: Choice) -> &'static str {
	const FITS: usize = 19;
	let label = choice.label();
	if label.chars().count() <= FITS {
		label
	} else {
		choice.name()
	}
}

/// How much of the way up its button the shadow is, `held` after a press began
/// that opens the boxes after `hold`.
pub fn risen(held: Duration, hold: Duration) -> f32 {
	let share = held.saturating_sub(WAIT).as_secs_f32() / (hold - WAIT).as_secs_f32();
	share.min(1.0)
}

/// The boxes of one button, from the lowest up. Without any, holding it does
/// nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Choice>", into = "Vec<Choice>")]
pub struct Stack(Vec<Choice>);

impl TryFrom<Vec<Choice>> for Stack {
	type Error = &'static str;

	fn try_from(choices: Vec<Choice>) -> Result<Self, Self::Error> {
		if choices.len() > MOST {
			return Err("a button has at most six boxes");
		}
		Ok(Self(choices))
	}
}

impl From<Stack> for Vec<Choice> {
	fn from(stack: Stack) -> Self {
		stack.0
	}
}

impl Stack {
	/// What a button has until someone chooses otherwise: the calendar's views over
	/// the switch between the timeline and the tasks. Over the others are places that
	/// no circle opens, with the app drawers over More.
	pub fn usual(slot: Slot) -> Self {
		let pages: &[Page] = match slot {
			Slot::Middle => &[Page::MultiDay, Page::Month, Page::Agenda],
			Slot::Left => &[Page::Alarms, Page::BrainDump, Page::Travel],
			Slot::Right => &[Page::AllApps, Page::OtherApps, Page::Settings],
		};
		Self(pages.iter().copied().map(Choice::Open).collect())
	}

	pub fn choices(&self) -> &[Choice] {
		&self.0
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}

	pub fn has_room(&self) -> bool {
		self.0.len() < MOST
	}

	pub(crate) fn get_mut(&mut self, index: usize) -> Option<&mut Choice> {
		self.0.get_mut(index)
	}

	/// Puts one more on top, and says which it is.
	pub(crate) fn push(&mut self, choice: Choice) -> Option<usize> {
		self.has_room().then(|| self.0.push(choice))?;
		Some(self.0.len() - 1)
	}

	pub(crate) fn remove(&mut self, index: usize) {
		if index < self.0.len() {
			self.0.remove(index);
		}
	}
}

/// From where to where something is across the footer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
	pub left: f32,
	pub right: f32,
}

impl Span {
	pub fn width(self) -> f32 {
		self.right - self.left
	}

	pub fn has(self, x: f32) -> bool {
		(self.left..=self.right).contains(&x)
	}
}

/// Where a wide button is in a footer `width` wide that leaves `space` for each of
/// the round ones.
pub fn button(slot: Slot, width: f32, space: f32) -> Span {
	let third = width / 3.0 - space / 2.0;
	let (left, right) = match slot {
		Slot::Left => (0.0, third),
		Slot::Middle => (third + space, width - third - space),
		Slot::Right => (width - third, width),
	};
	Span { left, right }
}

/// Where the boxes over a wide button are, and their neck. Over one at the side
/// both start at the same distance from that side of the screen. The neck is never
/// the wider of the two.
pub fn place(slot: Slot, width: f32, space: f32) -> (Span, Span) {
	let button = button(slot, width, space);
	let boxes = WIDTH.min(width - 2.0 * EDGE);
	let from = |left: f32| Span {
		left,
		right: left + boxes,
	};
	let boxes = from(match slot {
		Slot::Left => EDGE,
		Slot::Middle => (width - boxes) / 2.0,
		Slot::Right => width - EDGE - boxes,
	});
	let neck = Span {
		left: button.left.max(boxes.left),
		right: button.right.min(boxes.right),
	};
	(boxes, neck)
}

/// Which of `count` boxes a slide points at, `x` across the footer and `up` from
/// its top. Each is `row` tall. Over the neck it is the lowest one already. Back on
/// the footer it is none, and so it is well past the others.
pub fn aim(count: usize, row: f32, boxes: Span, x: f32, up: f32) -> Option<usize> {
	let (above, beside) = PAST;
	let there = up > 0.0
		&& up <= NECK + count as f32 * row + above
		&& (boxes.left - beside..=boxes.right + beside).contains(&x);
	let index = ((up - NECK) / row).max(0.0) as usize;
	(there && count > 0).then(|| index.min(count - 1))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::quick_menu::{Buttons, Pace, Side};

	#[test]
	fn the_middle_button_has_the_views_from_the_nearest_days_up() {
		let pages = [Page::MultiDay, Page::Month, Page::Agenda].map(Choice::Open);
		assert_eq!(Stack::usual(Slot::Middle).choices(), pages);
	}

	#[test]
	fn every_button_starts_with_boxes_that_both_apps_can_open() {
		let mut seen = Vec::new();
		for slot in Slot::ALL {
			let stack = Stack::usual(slot);
			assert!(!stack.is_empty() && stack.has_room(), "{slot:?}");
			for choice in stack.choices() {
				let Choice::Open(page) = choice else {
					panic!("{choice} adds something");
				};
				assert!(page.on_phone() && page.on_desktop(), "{choice}");
				assert!(!seen.contains(choice), "{choice}");
				seen.push(*choice);
			}
		}
	}

	#[test]
	fn the_shadow_waits_out_a_tap_and_is_up_as_the_boxes_open() {
		for pace in Pace::ALL {
			let hold = pace.hold(Buttons::Wide);
			assert_eq!(risen(Duration::ZERO, hold), 0.0);
			assert_eq!(risen(WAIT, hold), 0.0);
			let half = risen(WAIT + (hold - WAIT) / 2, hold);
			assert!((half - 0.5).abs() < 0.001, "{pace}: {half}");
			assert_eq!(risen(hold, hold), 1.0);
			assert_eq!(risen(2 * hold, hold), 1.0);
		}
	}

	#[test]
	fn the_boxes_fit_any_footer_and_stand_over_their_button() {
		// The desktop leaves less space for its round buttons on a narrow panel.
		for (width, space) in [
			(180.0, 34.0),
			(320.0, 58.0),
			(360.0, 58.0),
			(430.0, 58.0),
			(900.0, 50.0),
		] {
			for slot in Slot::ALL {
				let (boxes, neck) = place(slot, width, space);
				let button = button(slot, width, space);
				assert!(boxes.left >= EDGE - 0.001 && boxes.right <= width - EDGE + 0.001);
				assert!(neck.width() > 0.0, "{slot:?} {width}");
				assert!(neck.left >= boxes.left && neck.right <= boxes.right);
				assert!(neck.left >= button.left && neck.right <= button.right);
				// Clear of what is cut out for the round buttons.
				for side in Side::ALL {
					let middle = width * side.across();
					let gap = (middle - neck.right).max(neck.left - middle);
					assert!(gap >= space / 2.0 - 0.001, "{slot:?} {width}: {gap}");
				}
			}
			let (left, _) = place(Slot::Left, width, space);
			let (right, _) = place(Slot::Right, width, space);
			assert!((left.left - (width - right.right)).abs() < 0.001);
		}
	}

	#[test]
	fn a_slide_picks_the_box_at_its_height() {
		let (boxes, _) = place(Slot::Middle, 360.0, 58.0);
		let at = |x: f32, up: f32| aim(3, ROW, boxes, x, up);
		assert_eq!(at(180.0, 0.0), None, "still on the button");
		assert_eq!(at(180.0, 5.0), Some(0), "over the neck");
		for index in 0..3 {
			let bottom = NECK + index as f32 * ROW;
			assert_eq!(at(180.0, bottom + 1.0), Some(index));
			assert_eq!(at(180.0, bottom + ROW - 1.0), Some(index));
		}
		let top = NECK + 3.0 * ROW;
		assert_eq!(at(180.0, top + PAST.0 - 1.0), Some(2));
		assert_eq!(at(180.0, top + PAST.0 + 1.0), None);
		assert_eq!(at(boxes.left - PAST.1 + 1.0, 60.0), Some(0));
		assert_eq!(at(boxes.right + PAST.1 + 1.0, 60.0), None);
		assert_eq!(aim(0, ROW, boxes, 180.0, 60.0), None);
	}
}

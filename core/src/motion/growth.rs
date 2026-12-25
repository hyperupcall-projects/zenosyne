//! The Life tree in the navigation starts each day pale and its leaves
//! brighten as the day's tasks and habits get done.

use chrono::NaiveDate;

use crate::calendar::Event;
use crate::theme::life_tree::LEAVES;
use crate::timeblocking::{TaskStatus, task_status};

/// Which of [`LEAVES`] opens first, second and so on: the crown and the ends
/// of the branches take turns, so the tree looks whole at every size.
pub const ORDER: [usize; LEAVES.len()] = [0, 4, 7, 5, 2, 6, 1, 3];

/// How strongly a cluster that has not opened yet shows. It is full size and
/// strong enough that the tree is easy to see before anything is done.
pub const BUD_ALPHA: f32 = 0.6;

/// [`BUD_ALPHA`] for a renderer that blends in linear light, as the desktop's
/// does, where the same share looks too strong on a dark surface and too weak
/// on a light one.
pub fn linear_bud_alpha(dark: bool) -> f32 {
	if dark { 0.38 } else { 0.75 }
}

/// How much of a day's tasks and habits is done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Growth {
	pub done: usize,
	pub planned: usize,
}

impl Growth {
	/// Counts the tasks and habits among a day's events. One that is ignored
	/// is not part of the day, and an event that is on it twice counts once.
	pub fn of<'a>(events: impl IntoIterator<Item = &'a Event>) -> Self {
		let mut seen = std::collections::HashSet::new();
		let mut growth = Self::default();
		for event in events {
			if !(event.is_task() || event.details.habit)
				|| event.is_task() && task_status(event) == TaskStatus::Ignored
				|| !seen.insert(event.id.as_str())
			{
				continue;
			}
			growth.planned += 1;
			growth.done += usize::from(event.completed);
		}
		growth
	}

	/// Adds habits that were kept, and workouts that were done, without being
	/// on the calendar. Only what was
	/// done counts for these: one that was not kept takes nothing away.
	pub fn with_kept(self, habits: usize) -> Self {
		Self {
			done: self.done + habits,
			planned: self.planned + habits,
		}
	}

	/// How many of the tree's clusters are open. The first thing done opens
	/// one however long the day's list is, and only a finished day opens all.
	pub fn leaves(self) -> usize {
		if self.done == 0 || self.planned == 0 {
			return 0;
		}
		if self.done >= self.planned {
			return LEAVES.len();
		}
		(LEAVES.len() * self.done / self.planned).clamp(1, LEAVES.len() - 1)
	}

	pub fn finished(self) -> bool {
		self.planned > 0 && self.done >= self.planned
	}
}

/// Whether the cluster at `index` in [`LEAVES`] is open with this many open.
pub fn is_open(index: usize, leaves: usize) -> bool {
	ORDER.iter().take(leaves).any(|&open| open == index)
}

/// A habit is a streak worth celebrating when `day` is the seventh day, or a
/// later multiple of seven, in a row that it was kept.
pub fn is_streak(day: NaiveDate, kept: impl Fn(NaiveDate) -> bool) -> bool {
	let run = std::iter::successors(Some(day), chrono::NaiveDate::pred_opt)
		.take(3660)
		.take_while(|day| kept(*day))
		.count();
	run > 0 && run % 7 == 0
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_tree_fills_as_the_day_gets_done() {
		let at = |done, planned| Growth { done, planned }.leaves();
		assert_eq!(at(0, 0), 0);
		assert_eq!(at(0, 5), 0);
		assert_eq!(at(1, 40), 1);
		assert_eq!(at(4, 8), 4);
		assert_eq!(at(39, 40), 7);
		assert_eq!(at(3, 3), LEAVES.len());
		for planned in 1..30 {
			for done in 1..=planned {
				assert!(at(done, planned) >= at(done - 1, planned));
			}
		}
	}

	#[test]
	fn each_cluster_opens_once() {
		let mut order = ORDER;
		order.sort_unstable();
		assert_eq!(order.to_vec(), (0..LEAVES.len()).collect::<Vec<_>>());
		assert!(!is_open(ORDER[0], 0));
		assert!(is_open(ORDER[0], 1));
		assert!(!is_open(ORDER[1], 1));
	}

	#[test]
	fn a_week_in_a_row_is_a_streak() {
		let day = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
		let since = |days: i64| {
			let start = day - chrono::Duration::days(days - 1);
			is_streak(day, move |on| on >= start)
		};
		assert!(!since(0));
		assert!(!since(6));
		assert!(since(7));
		assert!(!since(8));
		assert!(since(14));
	}
}

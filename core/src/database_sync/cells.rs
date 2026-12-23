//! The merge rules, as plain functions over plain values.
//!
//! Everything devices share is kept as [`Cell`]s: one per field of a row, or
//! per piece of a JSON value ([`super::tree`]). A cell holds its latest value
//! and when it was set, not how it got there, so there is no history to
//! replay or fold. Two versions of a cell always compare the same way
//! ([`Cell::rank`]), so devices that hold the same cells show the same data,
//! whatever order those arrived in and however often.
//!
//! # Time
//!
//! `hlc` is a hybrid logical clock: the wall clock in milliseconds, shifted
//! to leave room to count. An edit is always stamped later than the version it
//! replaces, whatever the clock says, so a device with a wrong clock can win
//! over an edit it did not know of but never lose to one it replaced.
//!
//! # Deletion
//!
//! `life` counts how often a row was made and deleted: odd while it exists,
//! even once it is deleted. It ranks before the time. So a deletion wins over
//! an edit made meanwhile elsewhere, making the row again wins over the
//! deletion, and fields of an earlier life never show in a later one.
use std::collections::{BTreeMap, BTreeSet};

/// What this device had when it first kept cells. It loses to anything the
/// server knows: see [`super::store::join`].
pub(crate) const BASELINE: i64 = 0;
/// Imported from the old sync format, or from a settings file. The same on
/// every device, and older than any edit.
pub(crate) const SEED: i64 = 1;
/// An edit the old sync format had not sent yet.
pub(crate) const UNSENT: i64 = 2;

/// The field that says whether the row exists. Its value is always null.
pub(crate) const EXISTS: &str = "";

/// Which edits a version of a text includes: the latest from each device.
pub(crate) type Seen = BTreeMap<String, i64>;

/// Which cell: table, row key and field.
pub(crate) type Key = (String, String, String);

/// The latest version of one field that a device knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
	pub life: i64,
	pub hlc: i64,
	/// JSON, or `None` when the field has been removed.
	pub value: Option<String>,
	/// Kept for texts only: see [`lost_lines`].
	pub seen: Seen,
}

impl Cell {
	/// What versions of one cell are compared by; the highest wins. The value
	/// only decides between versions with the same time, so that every device
	/// decides alike.
	pub(crate) fn rank(&self) -> (i64, i64, Option<&str>) {
		(self.life, self.hlc, self.value.as_deref())
	}

	/// Whether whoever wrote this version had seen `device`'s edit at `hlc`.
	pub(crate) fn has_seen(&self, device: &str, hlc: i64) -> bool {
		hlc <= SEED || self.seen.get(device).is_some_and(|seen| *seen >= hlc)
	}
}

/// Whether a row in this `life` exists.
pub(crate) fn alive(life: i64) -> bool {
	life % 2 == 1
}

/// The time to give an edit made at `at_ms` that replaces `previous`. Zero
/// stands for an import, which is older than any edit.
pub(crate) fn stamp(at_ms: i64, previous: Option<i64>) -> i64 {
	let at = if at_ms <= 0 { SEED } else { at_ms << 16 };
	previous.map_or(at, |previous| at.max(previous + 1))
}

/// Text put above lines [`with_lost_lines`] adds.
const ALSO: &str = "Also written on another device:";

/// The lines of `mine` that would be lost if `winner` replaced it: those that
/// are in neither `winner` nor `ancestor`, the last version both include.
fn lost_lines<'a>(mine: &'a str, winner: &str, ancestor: &str) -> Vec<&'a str> {
	let kept: BTreeSet<&str> = winner
		.lines()
		.chain(ancestor.lines())
		.map(str::trim)
		.collect();
	mine.lines()
		.filter(|line| {
			!line.trim().is_empty() && line.trim() != ALSO && !kept.contains(line.trim())
		})
		.collect()
}

/// `winner` followed by what only `mine` had, when two devices wrote a text
/// at once and `winner` won. `None` when nothing would be lost.
pub(crate) fn with_lost_lines(mine: &str, winner: &str, ancestor: &str) -> Option<String> {
	let lost = lost_lines(mine, winner, ancestor);
	if lost.is_empty() {
		return None;
	}
	let lost = lost.join("\n");
	Some(if winner.trim().is_empty() {
		lost
	} else {
		format!("{}\n\n{ALSO}\n{lost}", winner.trim_end())
	})
}

/// `now`, a stored text, with the change from `before` to `after` made to it:
/// for a save made from a view that may since have changed. If both changed it,
/// the save wins and what it would lose is added after it.
pub(crate) fn rebase_text(before: &str, now: &str, after: &str) -> String {
	if before == after {
		return now.to_owned();
	}
	with_lost_lines(now, after, before).unwrap_or_else(|| after.to_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn cell(life: i64, hlc: i64, value: Option<&str>) -> Cell {
		Cell {
			life,
			hlc,
			value: value.map(str::to_owned),
			seen: Seen::new(),
		}
	}

	#[test]
	fn a_deletion_beats_a_later_edit_and_making_the_row_again_beats_the_deletion() {
		let edit = cell(1, 900, Some("9"));
		let deleted = cell(2, 100, None);
		let again = cell(3, 50, Some("1"));
		assert!(deleted.rank() > edit.rank());
		assert!(again.rank() > deleted.rank());
		assert!(alive(1) && !alive(2) && alive(3) && !alive(0));
	}

	#[test]
	fn an_edit_is_later_than_what_it_replaces_even_with_a_slow_clock() {
		let ahead = stamp(5_000, None);
		assert_eq!(stamp(1_000, Some(ahead)), ahead + 1);
		assert!(stamp(6_000, Some(ahead)) > ahead + 1);
		assert_eq!(stamp(0, None), SEED);
		assert!(stamp(1, None) > UNSENT);
	}

	#[test]
	fn only_lines_that_would_be_lost_are_added() {
		let ancestor = "milk\neggs";
		assert_eq!(
			with_lost_lines("milk\neggs\nbread", "milk\neggs\nbutter", ancestor).unwrap(),
			"milk\neggs\nbutter\n\nAlso written on another device:\nbread"
		);
		// A line the other device deleted stays deleted.
		assert_eq!(with_lost_lines("milk\neggs", "eggs", ancestor), None);
		assert_eq!(with_lost_lines("milk\n\neggs ", "milk\neggs\nx", ""), None);
		// Cleared there, added to here.
		assert_eq!(
			with_lost_lines("milk\neggs\nbread", "", ancestor).as_deref(),
			Some("bread")
		);
		// Doing it again adds nothing.
		let once = with_lost_lines("a", "b", "").unwrap();
		assert_eq!(with_lost_lines("a", &once, ""), None);
		assert_eq!(with_lost_lines(&once, "b\na", ""), None);
	}
}

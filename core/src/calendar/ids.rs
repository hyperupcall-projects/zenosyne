//! How Google Tasks appear among calendar events.
//!
//! A task becomes an [`Event`] whose ID is `task:` followed by the task's ID
//! and whose calendar ID is `tasks:` followed by its list's ID. These are the
//! only places that know that encoding.

use super::Event;

/// The prefix of a task's event ID.
pub const TASK: &str = "task:";
/// The prefix of a task list's calendar ID.
pub const TASK_LIST: &str = "tasks:";

/// A Google Task: its list and its own ID, without the prefixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskRef<'a> {
	pub list: &'a str,
	pub task: &'a str,
}

impl<'a> TaskRef<'a> {
	/// The task an event stands for, when both of its IDs say it is one.
	pub fn of(event: &'a Event) -> Option<Self> {
		Some(Self {
			list: event.calendar_id.strip_prefix(TASK_LIST)?,
			task: event.id.strip_prefix(TASK)?,
		})
	}

	pub fn event_id(self) -> String {
		event_id(self.task)
	}

	pub fn calendar_id(self) -> String {
		calendar_id(self.list)
	}
}

/// The event ID of the task with Google ID `task`.
pub fn event_id(task: &str) -> String {
	format!("{TASK}{}", bare_task(task))
}

/// The calendar ID of the task list with Google ID `list`.
pub fn calendar_id(list: &str) -> String {
	format!("{TASK_LIST}{}", bare_list(list))
}

/// The calendar of a dated task made before the app's own is known.
pub const LOCAL_CALENDAR: &str = "local-calendar";

/// Whether `calendar` stands in for one Google has yet to name: an item
/// recorded on it shows up in a fetch under another calendar ID.
pub fn is_stand_in(calendar: &str) -> bool {
	calendar == LOCAL_CALENDAR
		|| matches!(
			calendar.strip_prefix(TASK_LIST),
			Some("local-inbox" | "local-triaged" | "local-backlog")
		)
}

/// A task's Google ID from its event ID, or the ID itself if it has no
/// prefix.
pub fn bare_task(id: &str) -> &str {
	id.trim_start_matches(TASK)
}

/// A list's Google ID from its calendar ID, or the ID itself if it has no
/// prefix.
pub fn bare_list(id: &str) -> &str {
	id.trim_start_matches(TASK_LIST)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn task_ids_round_trip_and_tolerate_either_form() {
		let mut event = crate::calendar::sample_snapshot().events.remove(0);
		event.id = event_id("abc");
		event.calendar_id = calendar_id("tasks:list");
		assert_eq!(event.id, "task:abc");
		assert_eq!(event.calendar_id, "tasks:list");
		let task = TaskRef::of(&event).unwrap();
		assert_eq!((task.list, task.task), ("list", "abc"));
		assert_eq!(task.event_id(), event.id);
		assert_eq!(task.calendar_id(), event.calendar_id);
		assert_eq!(bare_task("task:abc"), "abc");
		assert_eq!(bare_task("abc"), "abc");
		event.calendar_id = "primary".into();
		assert!(TaskRef::of(&event).is_none());
	}
}

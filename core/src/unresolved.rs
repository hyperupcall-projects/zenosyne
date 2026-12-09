//! The tasks the day view asks to be dealt with: unfinished ones, the inbox,
//! and the day's tasks with no time yet. Both apps show them as one bar,
//! "N unresolved tasks", that opens into a row per kind.

/// One kind of unresolved task, in the order the bar lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	/// Past their deadline or planned for an earlier day, and not done.
	Unfinished,
	/// Waiting to be triaged, invitations included.
	Inbox,
	/// Planned for the day in view with no block or time slot.
	Unslotted,
}

impl Kind {
	pub const ALL: [Self; 3] = [Self::Unfinished, Self::Inbox, Self::Unslotted];

	pub fn label(self) -> &'static str {
		match self {
			Self::Unfinished => "Unfinished",
			Self::Inbox => "In inbox",
			Self::Unslotted => "Not slotted in",
		}
	}

	pub fn detail(self) -> &'static str {
		match self {
			Self::Unfinished => "Past their deadline or planned for an earlier day",
			Self::Inbox => "Not planned for a day yet",
			Self::Unslotted => "Planned for this day, but with no time yet",
		}
	}
}

/// How many tasks of each kind there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unresolved {
	pub unfinished: usize,
	pub inbox: usize,
	pub unslotted: usize,
}

impl Unresolved {
	pub fn count(self, kind: Kind) -> usize {
		match kind {
			Kind::Unfinished => self.unfinished,
			Kind::Inbox => self.inbox,
			Kind::Unslotted => self.unslotted,
		}
	}

	pub fn total(self) -> usize {
		self.unfinished + self.inbox + self.unslotted
	}

	pub fn needs_attention(self) -> bool {
		self.total() > 0
	}

	/// The kind that colors the bar: the most pressing one with any tasks.
	pub fn most_urgent(self) -> Option<Kind> {
		Kind::ALL.into_iter().find(|&kind| self.count(kind) > 0)
	}

	/// What the closed bar says.
	pub fn headline(self) -> String {
		match self.total() {
			0 => "No unresolved tasks".to_owned(),
			1 => "1 unresolved task".to_owned(),
			total => format!("{total} unresolved tasks"),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_headline_counts_every_kind() {
		let none = Unresolved::default();
		assert_eq!(none.headline(), "No unresolved tasks");
		assert_eq!(none.most_urgent(), None);
		let one = Unresolved { inbox: 1, ..none };
		assert_eq!(one.headline(), "1 unresolved task");
		let many = Unresolved {
			unfinished: 51,
			inbox: 1,
			unslotted: 0,
		};
		assert_eq!(many.headline(), "52 unresolved tasks");
	}

	#[test]
	fn the_most_urgent_kind_is_the_first_with_tasks() {
		let unslotted = Unresolved {
			unslotted: 2,
			..Unresolved::default()
		};
		assert_eq!(unslotted.most_urgent(), Some(Kind::Unslotted));
		let both = Unresolved {
			inbox: 3,
			..unslotted
		};
		assert_eq!(both.most_urgent(), Some(Kind::Inbox));
	}
}

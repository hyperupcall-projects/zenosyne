//! Undo and redo for desktop multiline editors.

use iced::widget::text_editor::{self, Cursor, Edit};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const HISTORY_LIMIT: usize = 100;
const TYPING_PAUSE: Duration = Duration::from_millis(750);

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
	Editor(text_editor::Action),
	Undo,
	Redo,
}

struct Snapshot {
	text: String,
	cursor: Cursor,
}

#[derive(Default)]
pub struct Content {
	pub(crate) raw: text_editor::Content,
	undo: VecDeque<Snapshot>,
	redo: Vec<Snapshot>,
	last_insert: Option<Instant>,
}

impl Content {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn with_text(text: &str) -> Self {
		Self {
			raw: text_editor::Content::with_text(text),
			..Self::default()
		}
	}

	pub fn text(&self) -> String {
		self.raw.text()
	}

	/// Returns whether the buffer changed and its draft needs updating.
	pub fn perform(&mut self, action: Action) -> bool {
		let last_insert = self.last_insert.take();
		match action {
			Action::Editor(action) => {
				if !action.is_edit() {
					self.raw.perform(action);
					return false;
				}

				let before = self.snapshot();
				let typing = matches!(action, text_editor::Action::Edit(Edit::Insert(_)));
				self.raw.perform(action);
				if before.text == self.text() {
					return false;
				}

				if typing {
					self.last_insert = Some(Instant::now());
				}
				let continues_typing =
					typing && last_insert.is_some_and(|last| last.elapsed() < TYPING_PAUSE);
				if !continues_typing {
					self.push_undo(before);
				}
				self.redo.clear();
			}
			Action::Undo => {
				let Some(previous) = self.undo.pop_back() else {
					return false;
				};
				self.redo.push(self.snapshot());
				self.restore(previous);
			}
			Action::Redo => {
				let Some(next) = self.redo.pop() else {
					return false;
				};
				self.push_undo(self.snapshot());
				self.restore(next);
			}
		}
		true
	}

	/// Apply a confirmed change from the expanded description as one edit.
	pub fn replace_with(&mut self, other: &Self) {
		let before = self.snapshot();
		let after = other.snapshot();
		if before.text != after.text {
			self.push_undo(before);
			self.redo.clear();
			self.last_insert = None;
			self.restore(after);
		}
	}

	fn push_undo(&mut self, snapshot: Snapshot) {
		if self.undo.len() == HISTORY_LIMIT {
			self.undo.pop_front();
		}
		self.undo.push_back(snapshot);
	}

	fn snapshot(&self) -> Snapshot {
		Snapshot {
			text: self.text(),
			cursor: self.raw.cursor(),
		}
	}

	fn restore(&mut self, snapshot: Snapshot) {
		self.raw = text_editor::Content::with_text(&snapshot.text);
		self.raw.move_to(snapshot.cursor);
	}
}

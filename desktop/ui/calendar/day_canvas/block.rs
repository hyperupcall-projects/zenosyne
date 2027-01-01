//! One event, task, habit or night as the grid draws it.

use super::*;

#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct Block {
	pub(in crate::ui::calendar) rail: bool,
	pub(in crate::ui::calendar) id: String,
	pub(in crate::ui::calendar) title: String,
	pub(in crate::ui::calendar) when: String,
	pub(in crate::ui::calendar) start_min: i32,
	pub(in crate::ui::calendar) end_min: i32,
	pub(in crate::ui::calendar) column: usize,
	pub(in crate::ui::calendar) columns: usize,
	pub(in crate::ui::calendar) column_span: usize,
	pub(in crate::ui::calendar) color: Color,
	/// Timed task blocks and calendar events can both be dragged.
	pub(in crate::ui::calendar) editable: bool,
	/// Whether a change to this event is still being written to Google.
	/// The block is drawn lighter, and cannot be opened, dragged or ticked
	/// off, until the write is confirmed.
	pub(in crate::ui::calendar) pending: bool,
	/// A new task only on this device: it looks pending, but can be used.
	pub(in crate::ui::calendar) unsynced: bool,
	/// An invitation the user has yet to answer: drawn in the theme's primary
	/// color with a dotted edge, rather than its calendar's color.
	pub(in crate::ui::calendar) invitation: bool,
	pub(in crate::ui::calendar) tasks: Vec<(String, String, u32)>,
	pub(in crate::ui::calendar) time_block: bool,
	/// The minutes it would take up in a time block, for a task or habit
	/// that can be dragged into one. `None` for anything else.
	pub(in crate::ui::calendar) block_minutes: Option<u32>,
	/// The habit this event counts towards and the day it would be recorded
	/// on, for its Record button.
	pub(in crate::ui::calendar) habit: Option<(String, NaiveDate)>,
	/// Completion of a visible task or habit occurrence.
	pub(in crate::ui::calendar) completion: Option<Completion>,
	/// Whether a night offers its Go to bed button.
	pub(in crate::ui::calendar) go_to_bed: bool,
	/// Whether it is a night's sleep, which its glyph shows.
	pub(in crate::ui::calendar) sleep: bool,
	/// The newest note connected to it, marked with a page icon that opens
	/// that note.
	pub(in crate::ui::calendar) note: Option<String>,
	/// Where it happens, on the map chosen in settings, marked with a pin
	/// icon that opens it.
	pub(in crate::ui::calendar) location: Option<String>,
	/// The corners that meet a neighbour directly above or below.
	pub(in crate::ui::calendar) joined: layout::Joined,
}

impl Block {
	/// What its bottom-left icons show: (notes, location).
	pub(in crate::ui::calendar) fn marked(&self) -> (bool, bool) {
		(self.note.is_some(), self.location.is_some())
	}

	pub(in crate::ui::calendar) fn action_kind(&self) -> ActionKind {
		if self.time_block {
			ActionKind::TimeBlock
		} else if self.sleep {
			ActionKind::Sleep
		} else if self.habit.is_some() || matches!(self.completion, Some(Completion::Habit(_))) {
			ActionKind::Habit {
				completed: self.completion.is_some_and(Completion::completed),
			}
		} else if let Some(Completion::Task(completed)) = self.completion {
			ActionKind::Task { completed }
		} else {
			ActionKind::Event
		}
	}

	pub(super) fn primary_message(&self) -> Option<Message> {
		if self.time_block {
			Some(Message::TimeBlocking(crate::timeblocking::Action::View(
				self.id.clone(),
			)))
		} else if self.sleep {
			Some(if self.go_to_bed {
				Message::Settings(SettingsMessage::GoToBedPressed(self.id.clone()))
			} else {
				Message::Event(EventMessage::EventOpened(self.id.clone()))
			})
		} else if let Some((id, day)) = &self.habit {
			Some(Message::Habits(crate::habits::Action::OpenDay(
				id.clone(),
				*day,
			)))
		} else {
			self.completion
				.map(|completion| completion.toggle(&self.id))
		}
	}

	pub(super) fn menu_actions(&self, width: f32) -> Vec<(&'static str, Message)> {
		let kind = self.action_kind();
		let mut actions = Vec::new();
		if !kind.show_primary(width)
			&& let (Some(label), Some(message)) = (kind.primary(), self.primary_message())
		{
			actions.push((label, message));
		}
		if self.time_block {
			actions.push((
				"Plan",
				Message::TimeBlocking(crate::timeblocking::Action::Plan(self.id.clone())),
			));
		}
		actions.push((
			"Edit",
			Message::Event(EventMessage::EventEditOpened(self.id.clone())),
		));
		actions
	}

	pub(in crate::ui::calendar) fn menu_bounds(
		&self,
		block: Rectangle,
		count: usize,
		viewport: Rectangle,
	) -> Rectangle {
		let trigger = snap(timeline_controls(self.action_kind(), block).2);
		let width = f32::min(if count == 1 { 70.0 } else { 92.0 }, viewport.width);
		let height = count as f32 * MENU_ROW + 2.0 * MENU_PADDING;
		let right = trigger.x + trigger.width;
		let below = trigger.y + trigger.height - 1.0;
		let y = if below + height <= viewport.y + viewport.height {
			below
		} else {
			trigger.y - height + 1.0
		};
		Rectangle {
			x: (right - width).clamp(viewport.x, viewport.x + (viewport.width - width)),
			y: y.clamp(viewport.y, viewport.y + (viewport.height - height).max(0.0)),
			width,
			height,
		}
	}

	/// The Record action replaces the completion checkbox on linked habits.
	#[cfg(test)]
	pub(super) fn completion(&self) -> Option<Completion> {
		self.completion.filter(|_| self.habit.is_none())
	}

	/// Its fill and the ink drawn on it. An invitation waiting for an answer
	/// takes the theme's soft primary, so it stands apart from the calendar
	/// colors around it without shouting over them. A task is a plain card, as
	/// on the Tasks page, and its ring has the color.
	pub(in crate::ui::calendar) fn paint(
		&self,
		theme: &Theme,
		tuned: Option<zenosyne_core::theme::calendar::TuneStrength>,
	) -> (Color, Color) {
		if self.invitation {
			let primary = theme.extended_palette().primary;
			(primary.weak.color, primary.weak.text)
		} else if self.action_kind().is_task() {
			let card = crate::ui::controls::card_color(theme);
			(card.color, card.text)
		} else {
			event_paint(theme, self.color, tuned)
		}
	}
}

impl Block {
	/// The columns the packing gave it.
	pub(super) fn slot(&self) -> layout::Packed {
		layout::Packed {
			column: self.column,
			columns: self.columns,
			column_span: self.column_span,
		}
	}
}

/// The dotted edge of an invitation waiting for an answer, in the theme's
/// strong primary.
pub(super) fn invitation_edge(theme: &Theme) -> Stroke<'static> {
	Stroke {
		style: Style::Solid(theme.extended_palette().primary.strong.color),
		width: 2.0,
		line_cap: canvas::LineCap::Round,
		line_dash: canvas::LineDash {
			segments: &[1.0, 4.0],
			offset: 0,
		},
		..Stroke::default()
	}
}

//! Dragging a block, the draft or empty grid space, and the times it comes to.

use super::*;

/// A drag on empty grid space that is drawing out a new event.
///
/// Both ends are snapped to the quarter hour as the pointer moves, so the
/// preview lands on the same times the event will.
#[derive(Debug, Clone, Copy)]
pub(in crate::ui::calendar) struct CreateDrag {
	/// The minute the press landed on.
	pub(in crate::ui::calendar) anchor_min: i32,
	/// The minute under the pointer now.
	pub(in crate::ui::calendar) head_min: i32,
}

/// What a drag on a block is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui::calendar) enum DragMode {
	/// Slide the whole event, keeping its length.
	Move,
	/// Pull the top edge up or down, keeping the end fixed.
	ResizeStart,
	/// Pull the bottom edge up or down, keeping the start fixed.
	ResizeEnd,
}

/// A drag in progress on the day grid.
///
/// The preview is kept here rather than in the store: the event is only written
/// once, when the pointer is released, so a drag does not rebuild the day on
/// every pixel of travel. The event is named by id rather than by its place in
/// the block list, so a sync landing mid-drag cannot move the wrong one.
#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct Drag {
	/// The event being dragged.
	pub(in crate::ui::calendar) id: String,
	pub(in crate::ui::calendar) mode: DragMode,
	/// Where the pointer was when the drag started, in grid pixels.
	pub(in crate::ui::calendar) origin_y: f32,
	/// The block's start and end when the drag started, in minutes.
	pub(in crate::ui::calendar) start_min: i32,
	pub(in crate::ui::calendar) end_min: i32,
	/// The times the block is drawn at while the drag is in progress.
	pub(in crate::ui::calendar) preview_start: i32,
	pub(in crate::ui::calendar) preview_end: i32,
	/// The time block a task or habit dragged over one would go into if let
	/// go now. It then goes in the block instead of taking the preview's
	/// times.
	pub(in crate::ui::calendar) into: Option<String>,
}

/// A drag that moves or resizes the uncommitted draft block on the grid.
#[derive(Debug, Clone, Copy)]
pub(super) struct DraftDrag {
	pub(in crate::ui::calendar) mode: DragMode,
	/// Where the pointer was when the drag started, in grid pixels.
	pub(in crate::ui::calendar) origin_y: f32,
	/// The draft's start and end when the drag started, in minutes.
	pub(in crate::ui::calendar) start_min: i32,
	pub(in crate::ui::calendar) end_min: i32,
	/// The times the draft is drawn at while the drag is in progress.
	pub(in crate::ui::calendar) preview_start: i32,
	pub(in crate::ui::calendar) preview_end: i32,
}

impl DayCanvas {
	/// Whether `id` is one of several selected events, which move together.
	pub(super) fn in_group(&self, id: &str) -> bool {
		self.selected.len() > 1 && self.selected.iter().any(|other| other == id)
	}

	/// The time block a task or habit dragged to `point` would go into: the
	/// one under the pointer. Only a move takes one, so resizing still only
	/// changes the time.
	pub(in crate::ui::calendar) fn block_to_join(
		&self,
		drag: &Drag,
		point: Point,
		width: f32,
	) -> Option<String> {
		if drag.mode != DragMode::Move {
			return None;
		}
		self.blocks
			.iter()
			.find(|block| block.id == drag.id)?
			.block_minutes?;
		self.blocks
			.iter()
			.rev()
			.find(|block| {
				block.time_block
					&& !block.pending
					&& block.id != drag.id
					&& self.block_rect(block, width).contains(point)
			})
			.map(|block| block.id.clone())
	}

	/// Which block is under the pointer, and which part of it was grabbed.
	///
	/// The top and bottom edges resize; the middle moves. The edge zone is
	/// capped at a third of the block so a short event still has a middle.
	pub(in crate::ui::calendar) fn grab(
		&self,
		point: Point,
		width: f32,
	) -> Option<(usize, DragMode)> {
		let index = self.hit(Some(point), width)?;
		let block = self.blocks.get(index)?;
		let bounds = self.block_rect(block, width);
		let edge = EDGE_GRAB.min(bounds.height / 3.0);

		let mode = if block.start_min >= 0 && point.y - bounds.y <= edge {
			DragMode::ResizeStart
		} else if block.end_min <= DAY_MINUTES && bounds.y + bounds.height - point.y <= edge {
			DragMode::ResizeEnd
		} else {
			DragMode::Move
		};

		Some((index, mode))
	}

	/// Whether the block at this index can be dragged at all.
	pub(super) fn draggable(&self, index: usize) -> bool {
		self.blocks
			.get(index)
			.is_some_and(|block| block.editable && !block.pending)
	}

	/// The drag as it stands with the pointer at `cursor_y`.
	///
	/// The travel is snapped to [`SNAP_MINUTES`] and added to the times the
	/// drag started from, so the event keeps its offset and a press that does
	/// not move leaves the times untouched.
	pub(in crate::ui::calendar) fn preview(&self, drag: &Drag, cursor_y: f32) -> Drag {
		let minute_height = self.hour_height / 60.0;
		let travel = (cursor_y - drag.origin_y) / minute_height;
		let delta = (travel / SNAP_MINUTES as f32).round() as i32 * SNAP_MINUTES;
		let duration = drag.end_min - drag.start_min;
		// Keep any part outside this day. Clamping the stored interval to
		// the visible slice would shorten an overnight event on its first edit.
		let lower = drag.start_min.min(0);
		let upper = drag.end_min.max(DAY_MINUTES);

		let (start, end) = match drag.mode {
			DragMode::Move => {
				let start = (drag.start_min + delta).clamp(lower, upper - duration);
				(start, start + duration)
			}
			DragMode::ResizeStart => {
				let start = (drag.start_min + delta).clamp(lower, drag.end_min - MIN_DURATION);
				(start, drag.end_min)
			}
			DragMode::ResizeEnd => {
				let end = (drag.end_min + delta).clamp(drag.start_min + MIN_DURATION, upper);
				(drag.start_min, end)
			}
		};

		Drag {
			preview_start: start,
			preview_end: end,
			..drag.clone()
		}
	}

	/// The minute-of-day a grid pixel lands on, snapped to the quarter hour
	/// and clamped to the day.
	pub(in crate::ui::calendar) fn snap_minute(&self, y: f32) -> i32 {
		let minute_height = self.hour_height / 60.0;
		let minutes = (y / minute_height).round() as i32;
		let snapped = (minutes as f32 / SNAP_MINUTES as f32).round() as i32 * SNAP_MINUTES;
		snapped.clamp(0, DAY_MINUTES)
	}

	/// The span a new-event drag covers.
	///
	/// A click, or a drag too short to be a real span, gets
	/// [`DEFAULT_DURATION`] from where it started, the way Google Calendar
	/// does. The span is then clamped so it stays inside the day and never
	/// inverts.
	pub(in crate::ui::calendar) fn create_range(&self, create: &CreateDrag) -> (i32, i32) {
		let (mut start, mut end) = if create.anchor_min <= create.head_min {
			(create.anchor_min, create.head_min)
		} else {
			(create.head_min, create.anchor_min)
		};

		if end - start < MIN_DURATION {
			end = start + DEFAULT_DURATION;
		}

		start = start.clamp(0, DAY_MINUTES - MIN_DURATION);
		end = end.clamp(start + MIN_DURATION, DAY_MINUTES);
		(start, end)
	}

	/// The rectangle of the uncommitted draft block on this grid.
	pub(in crate::ui::calendar) fn draft_rect(
		&self,
		start: i32,
		end: i32,
		width: f32,
	) -> Rectangle {
		let minute_height = self.hour_height / 60.0;
		let grid_width = (width - self.gutter).max(40.0);
		Rectangle {
			x: self.gutter + EVENT_GAP / 2.0,
			y: start as f32 * minute_height,
			width: (grid_width - EVENT_GAP).max(8.0),
			height: ((end - start) as f32 * minute_height).max(16.0),
		}
	}

	/// Which part of the adjustable draft block is under `point`, if any.
	pub(super) fn grab_draft(&self, point: Point, width: f32) -> Option<(i32, i32, DragMode)> {
		let (start, end) = self.draft_selection?;
		let bounds = self.draft_rect(start, end, width);
		if !bounds.contains(point) {
			return None;
		}
		let edge = EDGE_GRAB.min(bounds.height / 3.0);
		let mode = if start >= 0 && point.y - bounds.y <= edge {
			DragMode::ResizeStart
		} else if end <= DAY_MINUTES && bounds.y + bounds.height - point.y <= edge {
			DragMode::ResizeEnd
		} else {
			DragMode::Move
		};
		Some((start, end, mode))
	}

	/// The draft block drag as it stands with the pointer at `cursor_y`.
	pub(super) fn preview_draft(&self, drag: &DraftDrag, cursor_y: f32) -> DraftDrag {
		let minute_height = self.hour_height / 60.0;
		let travel = (cursor_y - drag.origin_y) / minute_height;
		let delta = (travel / SNAP_MINUTES as f32).round() as i32 * SNAP_MINUTES;
		let duration = drag.end_min - drag.start_min;
		let (start, end) = match drag.mode {
			DragMode::Move => {
				let start = (drag.start_min + delta).clamp(0, DAY_MINUTES - duration);
				(start, start + duration)
			}
			DragMode::ResizeStart => {
				let start = (drag.start_min + delta).clamp(0, drag.end_min - MIN_DURATION);
				(start, drag.end_min)
			}
			DragMode::ResizeEnd => {
				let end = (drag.end_min + delta).clamp(drag.start_min + MIN_DURATION, DAY_MINUTES);
				(drag.start_min, end)
			}
		};
		DraftDrag {
			preview_start: start,
			preview_end: end,
			..*drag
		}
	}

	/// Stores the draft block's unscrolled rectangle so the floating
	/// confirmation popup anchors cleanly to it.
	pub(super) fn set_create_anchor(&self, bounds: Rectangle, start: i32, end: i32) {
		CREATE_ANCHOR.with(|anchor| {
			anchor.set(Rectangle {
				x: bounds.x + self.gutter,
				y: bounds.y + start as f32 * self.hour_height / 60.0,
				width: (bounds.width - self.gutter).max(1.0),
				height: (end - start) as f32 * self.hour_height / 60.0,
			})
		});
	}
}

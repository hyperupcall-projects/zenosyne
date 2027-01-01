//! What the canvas keeps between events: its caches, and what is hovered, dragged or
//! open.

use super::*;

/// Geometry for the grid, the events and their labels, reused while scrolling.
///
/// The labels are traced into glyph outlines by [`fill_glyphs`], and that
/// tracing is the expensive part: it shapes every string and builds a path for
/// every glyph. The cache keeps that work for when the events or the zoom
/// actually change. The needle is drawn outside the cache so it can move
/// without rebuilding the titles.
pub(in crate::ui::calendar) struct DrawState {
	pub(super) grids: std::cell::RefCell<Vec<canvas::Cache>>,
	pub(in crate::ui::calendar) key: std::cell::Cell<u64>,
	/// Whether Ctrl is held, which turns the wheel into a zoom.
	pub(super) zoom_held: std::cell::Cell<bool>,
	/// Whether Shift is held, which turns a click into a range selection.
	pub(super) shift_held: std::cell::Cell<bool>,
	/// Whether the drag in progress carries the whole selection. It only
	/// moves, so the time a group starts changes and never its length.
	pub(super) group_drag: std::cell::Cell<bool>,
	/// Event and control under the pointer. Kept out of the grid cache.
	pub(in crate::ui::calendar) hovered: std::cell::Cell<Option<HoverTarget>>,
	/// The timetable whose rail is under the pointer.
	pub(in crate::ui::calendar) rail: std::cell::Cell<Option<u64>>,
	/// The drag in progress, if any. Kept out of the grid cache so the preview
	/// can follow the pointer without retracing the day.
	pub(in crate::ui::calendar) drag: std::cell::RefCell<Option<Drag>>,
	/// The new-event drag in progress, if any. Kept out of the grid cache for
	/// the same reason as `drag`.
	pub(in crate::ui::calendar) create: std::cell::RefCell<Option<CreateDrag>>,
	/// The move or resize of the adjustable draft block in progress, if any.
	pub(super) draft_drag: std::cell::RefCell<Option<DraftDrag>>,
	/// The last cancellation token this canvas acted on.
	pub(in crate::ui::calendar) cancel_token: std::cell::Cell<u64>,
	/// Whether the pointer has moved since the block was picked up, so the
	/// app knows a real drag is under way rather than a click.
	pub(super) drag_announced: std::cell::Cell<bool>,
	pub(super) action_menu: std::cell::RefCell<Option<String>>,
	pub(super) menu_selection: std::cell::Cell<usize>,
	pub(super) viewport: std::cell::Cell<Option<Rectangle>>,
	/// How far the grid is scrolled from where it is laid out.
	pub(super) scrolled: std::cell::Cell<iced::Vector>,
}

impl DrawState {
	/// A copy of the drag in progress, if there is one.
	pub(in crate::ui::calendar) fn drag(&self) -> Option<Drag> {
		self.drag.borrow().as_ref().cloned()
	}

	/// Replaces the drag in progress, or clears it with `None`.
	pub(in crate::ui::calendar) fn set_drag(&self, drag: Option<Drag>) {
		*self.drag.borrow_mut() = drag;
	}

	/// Starts a drag that has not moved yet, as a press that may still become
	/// a click.
	pub(super) fn set_drag_start(&self, drag: Drag) {
		self.drag_announced.set(false);
		self.set_drag(Some(drag));
	}

	/// A copy of the new-event drag in progress, if there is one.
	pub(in crate::ui::calendar) fn create(&self) -> Option<CreateDrag> {
		*self.create.borrow()
	}

	/// Replaces the new-event drag in progress, or clears it with `None`.
	pub(super) fn set_create(&self, create: Option<CreateDrag>) {
		*self.create.borrow_mut() = create;
	}

	/// A copy of the draft block drag in progress, if there is one.
	pub(super) fn draft_drag(&self) -> Option<DraftDrag> {
		*self.draft_drag.borrow()
	}

	/// Replaces the draft block drag in progress, or clears it with `None`.
	pub(super) fn set_draft_drag(&self, drag: Option<DraftDrag>) {
		*self.draft_drag.borrow_mut() = drag;
	}

	/// Drops a block drag when the app says Escape cancelled it. Returns
	/// whether this canvas had a drag to put back.
	pub(in crate::ui::calendar) fn cancel_drag(&self, token: u64) -> bool {
		if self.cancel_token.get() == token {
			return false;
		}
		self.cancel_token.set(token);
		let had_drag = self.drag().is_some();
		self.set_drag(None);
		had_drag
	}
}

impl Default for DrawState {
	fn default() -> Self {
		Self {
			grids: std::cell::RefCell::default(),
			key: std::cell::Cell::new(0),
			zoom_held: std::cell::Cell::new(false),
			shift_held: std::cell::Cell::new(false),
			group_drag: std::cell::Cell::new(false),
			hovered: std::cell::Cell::new(None),
			rail: std::cell::Cell::new(None),
			drag: std::cell::RefCell::new(None),
			create: std::cell::RefCell::new(None),
			draft_drag: std::cell::RefCell::new(None),
			cancel_token: std::cell::Cell::new(0),
			drag_announced: std::cell::Cell::new(false),
			action_menu: std::cell::RefCell::new(None),
			menu_selection: std::cell::Cell::new(0),
			viewport: std::cell::Cell::new(None),
			scrolled: std::cell::Cell::new(iced::Vector::ZERO),
		}
	}
}

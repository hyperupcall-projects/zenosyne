//! The canvas that draws the day grid and handles dragging on it.

mod action_menu;
mod arrange;
mod block;
mod clock_marks;
mod drag;
mod draw_state;
mod hover;
mod layered;
mod paint;
mod previews;
mod rails;
mod trips;

pub(super) use action_menu::*;
pub(super) use arrange::*;
pub(super) use block::*;
pub(super) use clock_marks::*;
pub(super) use drag::*;
pub(super) use draw_state::*;
pub(super) use hover::*;
pub(super) use layered::*;
use paint::*;
pub(super) use previews::*;
pub(super) use rails::*;
pub(super) use trips::*;

use super::*;
use calendar::timeline_actions::{self, Kind as ActionKind};
use zenosyne_core::theme::{BLOCK_ACTION_RADIUS, EVENT_DROPS, HOUR_LINE, TRAVEL_EDGE};

pub(super) struct DayCanvas {
	pub(super) tuning: Option<zenosyne_core::theme::calendar::TuneStrength>,
	pub(super) time_format: TimeFormat,
	pub(super) blocks: Vec<Block>,
	pub(super) priorities: Vec<usize>,
	pub(super) travel: Vec<TravelBox>,
	pub(super) travel_color: Color,
	pub(super) needle: Option<i32>,
	/// The alarms that fall on this day.
	pub(super) alarms: Vec<AlarmMark>,
	pub(super) clock: ClockMarks,
	pub(super) timetables: Timetables,
	/// Whether the grid is in alarm setting mode: a purple needle follows the
	/// pointer, and a click sets an alarm where it is.
	pub(super) alarm_mode: bool,
	pub(super) hour_height: f32,
	pub(super) gutter: f32,
	/// Where to draw the divider when the agenda supplies the top seam.
	pub(super) leading_divider: Option<f32>,
	pub(super) compact: bool,
	/// The hour drawn at the top of the grid. The day's window opens here, so
	/// with a 3am end of day the top row reads 3 AM and the small hours sit at
	/// the foot.
	pub(super) day_start_hour: u32,
	/// The date the grid is showing, so a dragged block can be turned back into
	/// a real time when it is dropped.
	pub(super) day: NaiveDate,
	/// Whether empty grid space draws out a new event. False while a card is
	/// open, so a click there still dismisses it.
	pub(super) can_create: bool,
	/// Whether an adjustable new-event time draft is open anywhere on the
	/// calendar (possibly on another day column in week view).
	pub(super) draft_open: bool,
	/// The span, in minutes into this day, of the adjustable new-event draft.
	/// It can be moved and resized directly on the grid before confirming.
	pub(super) draft_selection: Option<(i32, i32)>,
	/// The span, in minutes into this day, selected by the open new-event form.
	/// It stays highlighted while the form is filled in.
	pub(super) selection: Option<(i32, i32)>,
	/// Keep the block being planned outlined when the pointer moves to its panel.
	pub(super) planned_block: Option<String>,
	pub(super) opened: Option<String>,
	/// The dragged event a question is open about, which the prompt points at.
	pub(super) asked: Option<String>,
	pub(super) external_drag: bool,
	/// The app's token for a cancelled drag. A later token means Escape put
	/// the dragged block back, so its preview is dropped.
	pub(super) cancel_token: u64,
	/// The task in the air as it would be placed on this day if let go now.
	pub(super) drop_preview: Option<Block>,
	/// The time block the task in the air would join if let go now.
	pub(super) drop_block: Option<String>,
	/// An event that was just ticked or put down, which squashes.
	pub(super) touched: Option<(String, crate::motion::Mark)>,
	/// The events picked out with Ctrl or Shift and a click, which a drag
	/// on any of them moves together.
	pub(super) selected: Vec<String>,
	/// How many minutes the selection is being dragged in another day's
	/// column, so this one's selected events follow.
	pub(super) group_shift: Option<i32>,
	/// Where the blocks go at the last grid width asked about.
	pub(super) arranged: std::cell::RefCell<Option<(u32, std::rc::Rc<Arranged>)>>,
}

impl canvas::Program<Message> for DayCanvas {
	type State = DrawState;

	fn update(
		&self,
		state: &mut Self::State,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		// Escape drops the drag before any later pointer event is read, so
		// letting go after cancelling cannot still move the block.
		if state.cancel_drag(self.cancel_token) {
			return Some(canvas::Action::request_redraw().and_capture());
		}
		// Only its own frames keep a squash going: any other event is left for
		// what it was meant for.
		if matches!(
			event,
			iced::Event::Window(iced::window::Event::RedrawRequested(_))
		) && self
			.squash(bounds.width, std::time::Instant::now())
			.is_some()
		{
			return Some(canvas::Action::request_redraw());
		}
		if state.action_menu.borrow().is_some() {
			if let Some(action) = self.update_action_menu(state, event, bounds, cursor) {
				return Some(action);
			}
		}
		// Alarm mode takes the pointer for itself: the grid is not a place to
		// drag events or draw new ones until the mode is left. Zooming still
		// works, so the time can be picked more finely.
		if self.alarm_mode
			&& !matches!(
				event,
				iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(_))
					| iced::Event::Mouse(mouse::Event::WheelScrolled { .. })
			) {
			return self.alarm_mode_update(event, bounds, cursor);
		}

		if matches!(
			event,
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
		) && self.external_drag
		{
			let point = cursor.position_in(bounds)?;
			let block = self.blocks.iter().find(|b| {
				b.time_block
					&& self
						.rect_for(b, bounds.width, b.start_min, b.end_min)
						.contains(point)
			});
			if let Some(block) = block {
				return Some(
					canvas::Action::publish(Message::TimeBlocking(
						crate::timeblocking::Action::DropBlock(block.id.clone()),
					))
					.and_capture(),
				);
			}
			return Some(
				canvas::Action::publish(Message::TimeBlocking(
					crate::timeblocking::Action::DropTime(self.time_at(self.snap_minute(point.y))),
				))
				.and_capture(),
			);
		}
		if !self.draft_open || self.draft_selection.is_none() {
			state.set_draft_drag(None);
		}
		match event {
			iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
				state.zoom_held.set(modifiers.command());
				state.shift_held.set(modifiers.shift());
				None
			}
			iced::Event::Mouse(mouse::Event::WheelScrolled { delta })
				if state.zoom_held.get() && cursor.position_in(bounds).is_some() =>
			{
				let steps = zoom_steps(*delta);
				if steps == 0.0 {
					return None;
				}

				// The row under the pointer, in grid pixels, so the zoom can
				// keep it anchored instead of letting the grid slide away.
				let anchor = cursor.position_in(bounds)?.y;

				// Scroll up spreads the hours apart; scroll down packs them.
				Some(
					canvas::Action::publish(Message::Calendar(CalendarMessage::CalendarZoomed {
						factor: WHEEL_ZOOM.powf(steps),
						anchor: Some(anchor),
					}))
					.and_capture(),
				)
			}
			iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
				// Moving or resizing the draft block owns the pointer until
				// release, even if the pointer briefly leaves the grid edges.
				if let Some(draft_drag) = state.draft_drag() {
					if let Some(position) = cursor.position() {
						let moved = self.preview_draft(&draft_drag, position.y - bounds.y);
						if moved.preview_start != draft_drag.preview_start
							|| moved.preview_end != draft_drag.preview_end
						{
							state.set_draft_drag(Some(moved));
							return Some(canvas::Action::request_redraw().and_capture());
						}
					}
					return Some(canvas::Action::capture());
				}

				// A drag owns the pointer until it is released, so the hover
				// highlight stays out of the way while the block follows it.
				if let Some(drag) = state.drag() {
					// A press that has not moved yet may still be a click, so
					// the app is only told about a drag once the pointer moves.
					let announce = !state.drag_announced.replace(true);
					let mut moved = false;
					let group = state.group_drag.get();
					let next = match cursor.position_in(bounds) {
						// A group only moves in time.
						Some(point) if group => Drag {
							into: None,
							..self.preview(&drag, point.y)
						},
						Some(point) => Drag {
							into: self.block_to_join(&drag, point, bounds.width),
							..self.preview(&drag, point.y)
						},
						// Off the grid, it is over no time block.
						None => Drag {
							into: None,
							..drag.clone()
						},
					};
					if next.preview_start != drag.preview_start
						|| next.preview_end != drag.preview_end
						|| next.into != drag.into
					{
						state.set_drag(Some(next.clone()));
						moved = true;
					}
					// The other days' columns are told how far it has gone, so
					// their selected events follow.
					if group && (announce || moved) {
						return Some(
							canvas::Action::publish(Message::Calendar(
								CalendarMessage::SelectionDragged(Some(
									next.preview_start - next.start_min,
								)),
							))
							.and_capture(),
						);
					}
					if announce {
						return Some(
							canvas::Action::publish(Message::Calendar(
								CalendarMessage::CalendarDragStarted,
							))
							.and_capture(),
						);
					}
					if moved {
						return Some(canvas::Action::request_redraw().and_capture());
					}
					return Some(canvas::Action::capture());
				}

				// A new-event drag owns the pointer too, so the hover highlight
				// stays out of the way while the preview follows it.
				if let Some(create) = state.create() {
					if let Some(point) = cursor.position_in(bounds) {
						let head = self.snap_minute(point.y);
						if head != create.head_min {
							state.set_create(Some(CreateDrag {
								head_min: head,
								..create
							}));
							return Some(canvas::Action::request_redraw().and_capture());
						}
					}
					return Some(canvas::Action::capture());
				}

				self.track_hover(state, bounds, cursor)
			}
			iced::Event::Mouse(mouse::Event::CursorLeft) => self.track_hover(state, bounds, cursor),
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let point = cursor.position_in(bounds)?;

				// While a draft block is open, grabbing it moves or resizes it,
				// and clicking anywhere else on the grid cancels it without
				// activating underlying events.
				if self.draft_open {
					if let Some((start_min, end_min, mode)) = self.grab_draft(point, bounds.width) {
						state.set_draft_drag(Some(DraftDrag {
							mode,
							origin_y: point.y,
							start_min,
							end_min,
							preview_start: start_min,
							preview_end: end_min,
						}));
						return Some(
							canvas::Action::publish(Message::EventDraft(
								EventDraftMessage::EventDraftDragging(true),
							))
							.and_capture(),
						);
					}
					return Some(
						canvas::Action::publish(Message::EventDraft(
							EventDraftMessage::EventDraftCancelled,
						))
						.and_capture(),
					);
				}

				// A timetable's rail picks it, or puts it back.
				if let Some(id) = self.rail_at(point) {
					return Some(
						canvas::Action::publish(Message::Timetables(
							crate::timetables::Action::Focus(id),
						))
						.and_capture(),
					);
				}

				// An alarm's needle opens the alarm for editing.
				if let Some(id) = self.alarm_at(point, bounds.width) {
					return Some(
						canvas::Action::publish(Message::Alarms(alarms::Action::Open(id)))
							.and_capture(),
					);
				}

				// A visible travel box opens the trip's details.
				if let Some(travel) = self.travel_at(point, bounds.width) {
					return Some(
						canvas::Action::publish(Message::Travel(crate::travel::Action::OpenLeg(
							travel.leg,
							Some(travel.between.clone()),
						)))
						.and_capture(),
					);
				}

				// A block whose change is still on its way to Google is locked.
				if let Some(index) = self.hit(Some(point), bounds.width)
					&& self.blocks.get(index).is_some_and(|block| block.pending)
				{
					return Some(canvas::Action::capture());
				}

				// Ctrl or Shift and a click picks the event out instead of
				// opening it, wherever on the event the click lands.
				let modifiers = (state.zoom_held.get(), state.shift_held.get());
				if (modifiers.0 || modifiers.1)
					&& let Some(index) = self.hit(Some(point), bounds.width)
					&& self.draggable(index)
				{
					let mode = if modifiers.1 {
						crate::app::SelectMode::Range
					} else {
						crate::app::SelectMode::Toggle
					};
					return Some(
						canvas::Action::publish(Message::Calendar(CalendarMessage::EventSelected(
							self.blocks[index].id.clone(),
							mode,
						)))
						.and_capture(),
					);
				}

				// The note and location icons open what they mark rather than
				// the event.
				if let Some(message) = self.mark_at(point, bounds.width) {
					return Some(canvas::Action::publish(message).and_capture());
				}

				if let Some(index) = self.hit(Some(point), bounds.width) {
					let block = &self.blocks[index];
					let rect = self.block_rect(block, bounds.width);
					let (_, primary, more) = timeline_controls(block.action_kind(), rect);
					if more.contains(point) {
						*state.action_menu.borrow_mut() = Some(block.id.clone());
						state.menu_selection.set(0);
						return Some(canvas::Action::request_redraw().and_capture());
					}
					if primary.contains(point)
						&& let Some(message) = block.primary_message()
					{
						return Some(canvas::Action::publish(message).and_capture());
					}
				}

				// A press on a draggable block starts a drag. The click that
				// opens the details card is decided on release, so a press that
				// never moves still opens it.
				if let Some((index, mode)) = self.grab(point, bounds.width)
					&& self.draggable(index)
				{
					let block = self.blocks.get(index)?;
					// Any selected event drags the whole selection.
					let group = self.in_group(&block.id);
					state.group_drag.set(group);
					state.set_drag_start(Drag {
						id: block.id.clone(),
						mode: if group { DragMode::Move } else { mode },
						origin_y: point.y,
						start_min: block.start_min,
						end_min: block.end_min,
						preview_start: block.start_min,
						preview_end: block.end_min,
						into: None,
					});
					return Some(canvas::Action::request_redraw().and_capture());
				}

				// Empty time either draws out a new event or closes any open
				// card, which is how clicking away still works now that there
				// is no dismiss layer.
				match self.hit(Some(point), bounds.width) {
					Some(index) => {
						let id = self.blocks.get(index)?.id.clone();
						Some(
							canvas::Action::publish(Message::Event(EventMessage::EventOpened(id)))
								.and_capture(),
						)
					}
					// A click away from the selection lets go of it.
					None if !self.selected.is_empty() => Some(
						canvas::Action::publish(Message::Calendar(
							CalendarMessage::SelectionCleared,
						))
						.and_capture(),
					),
					None if self.can_create => {
						let anchor = self.snap_minute(point.y);
						state.set_create(Some(CreateDrag {
							anchor_min: anchor,
							head_min: anchor,
						}));
						Some(canvas::Action::request_redraw().and_capture())
					}
					None => Some(
						canvas::Action::publish(Message::Event(EventMessage::EventClosed))
							.and_capture(),
					),
				}
			}
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
				if let Some(draft_drag) = state.draft_drag.take() {
					self.set_create_anchor(
						bounds,
						draft_drag.preview_start,
						draft_drag.preview_end,
					);
					return Some(
						canvas::Action::publish(Message::EventDraft(
							EventDraftMessage::EventDraftAdjusted {
								start: self.time_at(draft_drag.preview_start),
								end: self.time_at(draft_drag.preview_end),
							},
						))
						.and_capture(),
					);
				}

				// A new-event drag is finished first: it never shares the
				// pointer with a move or resize.
				if let Some(create) = state.create.take() {
					let (start, end) = self.create_range(&create);
					self.set_create_anchor(bounds, start, end);
					return Some(
						canvas::Action::publish(Message::EventDraft(
							EventDraftMessage::EventDraftStarted {
								start: self.time_at(start),
								end: self.time_at(end),
							},
						))
						.and_capture(),
					);
				}

				let drag = state.drag.take()?;

				if state.group_drag.replace(false) {
					let minutes = drag.preview_start - drag.start_min;
					// A press that never moved opens the event, which lets go
					// of the selection.
					let message = if minutes == 0 {
						Message::Event(EventMessage::EventOpened(drag.id))
					} else {
						Message::Calendar(CalendarMessage::SelectionMoved(minutes))
					};
					return Some(canvas::Action::publish(message).and_capture());
				}

				// Let go over a time block, a task or habit goes into it and
				// keeps out of the time it was dragged to.
				if let Some(block) = drag.into {
					return Some(
						canvas::Action::publish(Message::TimeBlocking(
							crate::timeblocking::Action::IntoBlock(drag.id, block),
						))
						.and_capture(),
					);
				}

				// A press that never moved is a click, not a drag.
				let action =
					if drag.preview_start == drag.start_min && drag.preview_end == drag.end_min {
						canvas::Action::publish(Message::Event(EventMessage::EventOpened(drag.id)))
					} else {
						canvas::Action::publish(Message::Event(EventMessage::EventTimeChanged {
							id: drag.id,
							start: self.time_at(drag.preview_start),
							end: self.time_at(drag.preview_end),
						}))
					};

				Some(action.and_capture())
			}
			_ => None,
		}
	}

	fn mouse_interaction(
		&self,
		state: &Self::State,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if state.action_menu.borrow().is_some() {
			return mouse::Interaction::Pointer;
		}
		if self.alarm_mode {
			return match cursor.position_in(bounds) {
				Some(point) if self.alarm_can_be_set(point.y) => mouse::Interaction::Crosshair,
				Some(_) => mouse::Interaction::NotAllowed,
				None => mouse::Interaction::default(),
			};
		}

		if self.external_drag {
			return mouse::Interaction::Grabbing;
		}

		if cursor
			.position_in(bounds)
			.and_then(|point| self.rail_at(point))
			.is_some()
		{
			return mouse::Interaction::Pointer;
		}

		if self.draft_selection.is_some()
			&& let Some(draft_drag) = state.draft_drag()
		{
			return match draft_drag.mode {
				DragMode::Move => mouse::Interaction::Grabbing,
				DragMode::ResizeStart | DragMode::ResizeEnd => {
					mouse::Interaction::ResizingVertically
				}
			};
		}

		if self.draft_open {
			return match cursor
				.position_in(bounds)
				.and_then(|point| self.grab_draft(point, bounds.width))
			{
				Some((_, _, DragMode::Move)) => mouse::Interaction::Grab,
				Some((_, _, DragMode::ResizeStart | DragMode::ResizeEnd)) => {
					mouse::Interaction::ResizingVertically
				}
				None => mouse::Interaction::default(),
			};
		}

		if cursor
			.position_in(bounds)
			.is_some_and(|point| self.alarm_at(point, bounds.width).is_some())
		{
			return mouse::Interaction::Pointer;
		}
		if cursor
			.position_in(bounds)
			.is_some_and(|point| self.travel_at(point, bounds.width).is_some())
		{
			return mouse::Interaction::Pointer;
		}
		if state.create().is_some() {
			return mouse::Interaction::Crosshair;
		}

		if let Some(drag) = state.drag() {
			return match drag.mode {
				DragMode::Move => mouse::Interaction::Grabbing,
				DragMode::ResizeStart | DragMode::ResizeEnd => {
					mouse::Interaction::ResizingVertically
				}
			};
		}

		if let Some(point) = cursor.position_in(bounds) {
			if let Some(index) = self.hit(Some(point), bounds.width)
				&& self.blocks[index].pending
			{
				return mouse::Interaction::NotAllowed;
			}
			if let Some(index) = self.hit(Some(point), bounds.width) {
				let block = &self.blocks[index];
				let (_, primary, more) =
					timeline_controls(block.action_kind(), self.block_rect(block, bounds.width));
				if primary.contains(point) || more.contains(point) {
					return mouse::Interaction::Pointer;
				}
			}
			if self.mark_at(point, bounds.width).is_some() {
				return mouse::Interaction::Pointer;
			}
		}

		match cursor
			.position_in(bounds)
			.and_then(|point| self.grab(point, bounds.width))
		{
			Some((index, _)) if self.draggable(index) && self.in_group(&self.blocks[index].id) => {
				mouse::Interaction::Grab
			}
			Some((index, mode)) if self.draggable(index) => match mode {
				DragMode::Move => mouse::Interaction::Grab,
				DragMode::ResizeStart | DragMode::ResizeEnd => {
					mouse::Interaction::ResizingVertically
				}
			},
			Some(_) => mouse::Interaction::Pointer,
			None => mouse::Interaction::default(),
		}
	}

	fn draw(
		&self,
		state: &Self::State,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		// A cancelled drag is cleared here too, so the rebuilt view shows the
		// block back at its original time without waiting for another event.
		state.cancel_drag(self.cancel_token);
		// The dragged block is left out of the cached grid and drawn on top
		// instead, so the preview can follow the pointer without retracing the
		// day. Retrace stationary blocks only when their joined corners change.
		let drag = state.drag();
		// A group leaves every event where it was until it lands, so its
		// events are drawn over the grid rather than taken out of it.
		let group = state.group_drag.get() && drag.is_some();
		let solo = drag.as_ref().filter(|_| !group);
		let corners = solo.map(|drag| self.preview_corners(drag, bounds.width));
		let dragging =
			solo.and_then(|drag| self.blocks.iter().position(|block| block.id == drag.id));
		// So is a block that is squashing, a frame at a time.
		let squash = self
			.squash(bounds.width, std::time::Instant::now())
			.filter(|_| drag.is_none());
		let lifted = dragging.or(squash.map(|(index, _)| index));
		let palette = theme.extended_palette();
		let surface = palette.background.base;
		let divider_key = self
			.leading_divider
			.map_or(0, |x| 1 + u64::from(x.to_bits()));
		let paint_key = [
			surface.color,
			surface.text,
			palette.secondary.base.color,
			palette.background.strong.color,
		]
		.into_iter()
		.fold(
			self.tuning
				.map_or(0, |strength| 1 + u64::from(strength.position()))
				| (u64::from(crate::theme::is_high_contrast(theme)) << 2)
				| (divider_key << 3),
			|key, color| {
				key.wrapping_mul(31)
					.wrapping_add(u64::from(u32::from_be_bytes(color.into_rgba8())))
			},
		);
		let key = cache_key(
			&self.blocks,
			self.hour_height,
			self.gutter,
			self.compact,
			self.day_start_hour,
			lifted,
		)
		.wrapping_mul(31)
		.wrapping_add(travel_key(&self.travel))
		.wrapping_mul(31)
		.wrapping_add(u32::from_be_bytes(self.travel_color.into_rgba8()) as u64)
		.wrapping_mul(31)
		.wrapping_add(self.priorities.iter().fold(0u64, |key, &priority| {
			key.wrapping_mul(31).wrapping_add(priority as u64)
		}))
		.wrapping_mul(31)
		.wrapping_add(self.time_format as u64)
		.wrapping_mul(31)
		.wrapping_add(corners.as_deref().map_or(0, corners_key))
		.wrapping_mul(31)
		.wrapping_add(invitation_key(&self.blocks, theme))
		.wrapping_mul(31)
		.wrapping_add(paint_key)
		.wrapping_mul(31)
		.wrapping_add(self.clock.zone.as_ref().map_or(0, ZoneHours::key))
		.wrapping_mul(31)
		.wrapping_add(self.timetables.key());
		if let Some(id) = &self.asked
			&& let Some(block) = self.blocks.iter().find(|block| &block.id == id)
			&& let Some(shown) = self.block_rect(block, bounds.width).intersection(
				&state
					.viewport
					.get()
					.unwrap_or(Rectangle::with_size(bounds.size())),
			) {
			mark_moved(shown + iced::Vector::new(bounds.x, bounds.y) - state.scrolled.get());
		}
		let arranged = self.arranged(bounds.width);
		let mut layers = {
			let mut grids = state.grids.borrow_mut();
			if state.key.replace(key) != key {
				for grid in &*grids {
					grid.clear();
				}
			}
			grids.resize_with(arranged.layers.len(), canvas::Cache::new);
			grids
				.iter()
				.zip(&arranged.layers)
				.enumerate()
				.map(|(layer, (grid, pieces))| {
					grid.draw(renderer, bounds.size(), |frame| {
						if layer == 0 {
							self.draw_grid(frame, theme);
						}
						self.draw_pieces(frame, theme, pieces, lifted, corners.as_deref());
					})
				})
				.collect::<Vec<_>>()
		};

		if let Some((index, scale)) = squash {
			let block = &self.blocks[index];
			let center = self.block_rect(block, bounds.width).center();
			let mut frame = Frame::new(renderer, bounds.size());
			frame.translate(iced::Vector::new(center.x, center.y));
			frame.scale(scale);
			frame.translate(iced::Vector::new(-center.x, -center.y));
			self.draw_block(&mut frame, theme, block);
			layers.push(frame.into_geometry());
		}

		let mut overlay = Frame::new(renderer, bounds.size());
		let mut top: Option<Frame> = None;
		// A task in the air can land anywhere on the grid, so tinting the whole
		// day in the theme's primary color reads as one big drop target.
		if self.external_drag && !self.alarm_mode {
			overlay.fill_rectangle(
				Point::new(self.gutter, 0.0),
				Size::new((bounds.width - self.gutter).max(0.0), bounds.height),
				theme
					.extended_palette()
					.primary
					.base
					.color
					.scale_alpha(0.10),
			);
			if let Some(preview) = &self.drop_preview {
				let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
				self.draw_block(frame, theme, preview);
				let rect = self.block_rect(preview, bounds.width);
				frame.stroke(
					&Path::rounded_rectangle(
						Point::new(rect.x, rect.y),
						Size::new(rect.width, rect.height),
						EVENT_RADIUS.into(),
					),
					Stroke {
						style: Style::Solid(theme.extended_palette().primary.strong.color),
						width: 2.0,
						..Stroke::default()
					},
				);
			}
		}
		// The block a task is about to go into, or waiting to while its
		// repeat is asked about, stays outlined.
		if !self.alarm_mode
			&& let Some(id) = &self.drop_block
			&& let Some(block) = self.blocks.iter().find(|block| &block.id == id)
		{
			self.draw_block_drop(&mut overlay, theme, block);
		}
		self.draw_timetable_marks(&mut overlay, state.rail.get());
		self.draw_needle(&mut overlay);
		self.draw_timers(&mut overlay);
		self.draw_alarms(&mut overlay, cursor.position_in(bounds));
		let hover = if !self.alarm_mode
			&& state.create().is_none()
			&& !self.draft_open
			&& self.selection.is_none()
			&& drag.is_none()
			&& !self.external_drag
		{
			self.hover_at(cursor.position_in(bounds), bounds.width)
		} else {
			None
		};
		if let Some(index) = self.blocks.iter().position(|block| {
			self.planned_block.as_ref() == Some(&block.id)
				|| self.opened.as_ref() == Some(&block.id)
		}) && dragging != Some(index)
			&& !matches!(hover, Some(HoverTarget::Event(hovered, _)) if hovered == index)
		{
			self.draw_hover(
				&mut overlay,
				theme,
				HoverTarget::Event(index, HoverPart::Body),
			);
		}
		if self.alarm_mode {
			if let Some(point) = cursor.position_in(bounds) {
				self.draw_alarm_cursor(&mut overlay, point);
			}
		} else if self.draft_selection.is_some()
			&& let Some(draft_drag) = state.draft_drag()
		{
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(
				frame,
				theme,
				draft_drag.preview_start,
				draft_drag.preview_end,
				true,
			);
		} else if let Some((start, end)) = self.draft_selection {
			self.set_create_anchor(bounds, start, end);
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(frame, theme, start, end, true);
		} else if let Some(create) = state.create() {
			let (start, end) = self.create_range(&create);
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(frame, theme, start, end, false);
		} else if let Some((start, end)) = self.selection {
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(frame, theme, start, end, false);
		} else if let Some(drag) = drag.as_ref().filter(|_| !group) {
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			if let Some(block) = &drag.into {
				self.draw_into(frame, theme, drag, block);
			} else {
				let joined = dragging
					.and_then(|index| corners.as_ref().map(|corners| corners[index]))
					.unwrap_or_default();
				self.draw_drag(frame, theme, drag, joined);
			}
		} else if let Some(target) = hover {
			self.draw_hover(&mut overlay, theme, target);
		}

		if !self.selected.is_empty() {
			let shift = match &drag {
				Some(drag) if group => Some(drag.preview_start - drag.start_min),
				_ => self.group_shift,
			};
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_selected(frame, theme, shift.filter(|minutes| *minutes != 0));
		}

		layers.push(overlay.into_geometry());
		if let Some(frame) = top {
			layers.push(frame.into_geometry());
		}
		if let Some(id) = state.action_menu.borrow().as_ref()
			&& let Some(block) = self
				.blocks
				.iter()
				.find(|block| &block.id == id && !block.pending)
		{
			let mut menu = Frame::new(renderer, bounds.size());
			let rect = self.block_rect(block, bounds.width);
			let kind = block.action_kind();
			let actions = block.menu_actions(rect.width);
			let menu_bounds = block.menu_bounds(
				rect,
				actions.len(),
				state
					.viewport
					.get()
					.unwrap_or(Rectangle::with_size(bounds.size())),
			);
			let labels: Vec<&str> = actions.iter().map(|(label, _)| *label).collect();
			draw_action_menu(
				&mut menu,
				theme,
				menu_bounds,
				&labels,
				state.menu_selection.get(),
				kind,
				snap(timeline_controls(kind, rect).2),
			);
			layers.push(menu.into_geometry());
		}
		layers
	}
}

impl DayCanvas {
	/// The pixel row a minute of the day sits on.
	pub(super) fn y_of(&self, minutes: i32) -> f32 {
		minutes as f32 * (self.hour_height / 60.0)
	}

	/// The real time a previewed minute-of-day lands on.
	pub(super) fn time_at(&self, minutes: i32) -> DateTime<Local> {
		let offset = self.day_start_hour as i32 * 60;
		let naive = self.day.and_hms_opt(0, 0, 0).unwrap_or_default()
			+ chrono::Duration::minutes(i64::from(offset + minutes));

		calendar::local_time(naive)
	}

	/// The wall-clock time a previewed minute-of-day lands on.
	fn naive_time(&self, minutes: i32) -> chrono::NaiveTime {
		let total = (self.day_start_hour as i32 * 60 + minutes).rem_euclid(DAY_MINUTES);
		chrono::NaiveTime::from_hms_opt((total / 60) as u32, (total % 60) as u32, 0).unwrap()
	}

	/// A previewed range such as "8 – 10p", sharing the period when both ends do.
	pub(super) fn range_label(&self, start: i32, end: i32) -> String {
		calendar::time_format::range(
			self.naive_time(start),
			self.naive_time(end),
			self.time_format,
		)
	}
}

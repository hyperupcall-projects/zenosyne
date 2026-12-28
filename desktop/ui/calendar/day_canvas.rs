//! The canvas that draws the day grid and handles dragging on it.

use super::*;
use calendar::timeline_actions::{self, Kind as ActionKind};

#[derive(Debug, Clone)]
pub(super) struct Block {
	pub(super) rail: bool,
	pub(super) id: String,
	pub(super) title: String,
	pub(super) when: String,
	pub(super) start_min: i32,
	pub(super) end_min: i32,
	pub(super) column: usize,
	pub(super) columns: usize,
	pub(super) column_span: usize,
	pub(super) color: Color,
	/// Timed task blocks and calendar events can both be dragged.
	pub(super) editable: bool,
	/// Whether a change to this event is still being written to Google.
	/// The block is drawn lighter, and cannot be opened, dragged or ticked
	/// off, until the write is confirmed.
	pub(super) pending: bool,
	/// A new task only on this device: it looks pending, but can be used.
	pub(super) unsynced: bool,
	/// An invitation the user has yet to answer: drawn in the theme's primary
	/// color with a dotted edge, rather than its calendar's color.
	pub(super) invitation: bool,
	pub(super) tasks: Vec<(String, String, u32)>,
	pub(super) time_block: bool,
	/// The minutes it would take up in a time block, for a task or habit
	/// that can be dragged into one. `None` for anything else.
	pub(super) block_minutes: Option<u32>,
	/// The habit this event counts towards and the day it would be recorded
	/// on, for its Record button.
	pub(super) habit: Option<(String, NaiveDate)>,
	/// Completion of a visible task or habit occurrence.
	pub(super) completion: Option<Completion>,
	/// Whether a night offers its Go to bed button.
	pub(super) go_to_bed: bool,
	/// Whether it is a night's sleep, which its glyph shows.
	pub(super) sleep: bool,
	/// The newest note connected to it, marked with a page icon that opens
	/// that note.
	pub(super) note: Option<String>,
	/// Where it happens, on the map chosen in settings, marked with a pin
	/// icon that opens it.
	pub(super) location: Option<String>,
	/// The corners that meet a neighbour directly above or below.
	pub(super) joined: layout::Joined,
}

impl Block {
	/// What its bottom-left icons show: (notes, location).
	pub(super) fn marked(&self) -> (bool, bool) {
		(self.note.is_some(), self.location.is_some())
	}

	pub(super) fn action_kind(&self) -> ActionKind {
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

	fn primary_message(&self) -> Option<Message> {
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

	fn menu_actions(&self, width: f32) -> Vec<(&'static str, Message)> {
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

	pub(super) fn menu_bounds(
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
	fn completion(&self) -> Option<Completion> {
		self.completion.filter(|_| self.habit.is_none())
	}

	/// Its fill and the ink drawn on it. An invitation waiting for an answer
	/// takes the theme's soft primary, so it stands apart from the calendar
	/// colors around it without shouting over them.
	pub(super) fn paint(
		&self,
		theme: &Theme,
		tuned: Option<zenosyne_core::theme::calendar::TuneStrength>,
	) -> (Color, Color) {
		if self.invitation {
			let primary = theme.extended_palette().primary;
			(primary.weak.color, primary.weak.text)
		} else {
			event_paint(theme, self.color, tuned)
		}
	}
}

/// The dotted edge of an invitation waiting for an answer, in the theme's
/// strong primary.
fn invitation_edge(theme: &Theme) -> Stroke<'static> {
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

/// An alarm's needle on the day in view.
#[derive(Debug, Clone)]
pub(super) struct AlarmMark {
	pub(super) id: u64,
	/// Minutes from the top of the day, 0 to 24h.
	pub(super) minutes: i32,
	pub(super) label: String,
}

/// What the clock adds to a day: where running timers end, and a world
/// clock's hours beside the day's own.
#[derive(Debug, Clone, Default)]
pub(super) struct ClockMarks {
	pub(super) timers: Vec<TimerMark>,
	pub(super) zone: Option<ZoneHours>,
}

/// A running timer's end, drawn as a dashed purple needle.
#[derive(Debug, Clone)]
pub(super) struct TimerMark {
	/// Minutes from the top of the day.
	pub(super) minutes: i32,
	pub(super) label: String,
}

/// A world clock's hours, one for each row of the grid.
#[derive(Debug, Clone)]
pub(super) struct ZoneHours {
	pub(super) labels: Vec<String>,
}

impl ZoneHours {
	/// What the cached grid depends on.
	fn key(&self) -> u64 {
		use std::hash::{Hash, Hasher};
		let mut hasher = std::collections::hash_map::DefaultHasher::new();
		self.labels.hash(&mut hasher);
		hasher.finish()
	}
}

/// The timetables switched on, beside a day: a narrow rail each at the right
/// of the gutter, and the open hours of the one picked tinted across the grid.
#[derive(Debug, Clone, Default)]
pub(super) struct Timetables {
	pub(super) lanes: Vec<TimetableLane>,
	/// The timetable picked by clicking its rail, whose open hours are tinted
	/// and labelled.
	pub(super) focus: Option<u64>,
}

/// One timetable's rail.
#[derive(Debug, Clone)]
pub(super) struct TimetableLane {
	pub(super) id: u64,
	pub(super) color: Color,
	/// Where it is open, in minutes from the top of the day.
	pub(super) runs: Vec<(i32, i32)>,
	/// Where it opens and closes, labelled `Library Hours, 9a`.
	pub(super) marks: Vec<zenosyne_core::timetables::Mark>,
}

impl Timetables {
	/// The room the rails take at the right of the gutter.
	pub(super) fn width(&self) -> f32 {
		zenosyne_core::timetables::rails_width(self.lanes.len())
	}

	fn focused(&self) -> Option<&TimetableLane> {
		let id = self.focus?;
		self.lanes.iter().find(|lane| lane.id == id)
	}

	/// What the cached grid depends on: the rails, and the tint.
	fn key(&self) -> u64 {
		use std::hash::{Hash, Hasher};
		let mut hasher = std::collections::hash_map::DefaultHasher::new();
		self.focus.hash(&mut hasher);
		for lane in &self.lanes {
			lane.id.hash(&mut hasher);
			lane.color.into_rgba8().hash(&mut hasher);
			lane.runs.hash(&mut hasher);
		}
		hasher.finish()
	}
}

/// A trip drawn beside the events it joins: in a gray box just before the
/// event it leads to, or just after the day's last event for the trip home.
#[derive(Debug, Clone)]
pub(super) struct TravelBox {
	pub(super) leg: crate::travel::Leg,
	/// What the trip leaves and what it reaches, for its details card.
	pub(super) between: (String, String),
	pub(super) label: String,
	/// The minute of the day the box is fixed to: the start of the event it
	/// comes before, or the end of the event it follows.
	pub(super) anchor_min: i32,
	/// Whether the box hangs below its anchor rather than above it.
	pub(super) below: bool,
	/// How long the trip takes, once known, which sets the box's height.
	pub(super) minutes: u32,
	/// The block it belongs to, so the box lines up with it however the
	/// blocks are arranged.
	pub(super) block: Option<usize>,
	/// Where the event it belongs to sits, so the box lines up with it.
	pub(super) column: usize,
	pub(super) columns: usize,
	pub(super) column_span: usize,
	/// The corners that meet an event directly above or below.
	pub(super) joined: layout::Joined,
}

/// Its corners: square where they are joined, rounded elsewhere.
fn joined_radius(joined: layout::Joined) -> iced::border::Radius {
	let [top_left, top_right, bottom_right, bottom_left] = joined.radii(EVENT_RADIUS);
	iced::border::Radius {
		top_left,
		top_right,
		bottom_right,
		bottom_left,
	}
}

/// Squares the corners where blocks and trip boxes meet each other, so a run
/// of back-to-back events, or an event, the walk to the next and the next,
/// reads as one continuous strip. `spans` are the blocks' packed minutes.
/// `minute_height` is how tall a minute is drawn, which sets how much of the
/// grid a short trip's box covers.
pub(super) fn join_corners(
	spans: &[layout::Span],
	blocks: &mut [Block],
	travel: &mut [TravelBox],
	minute_height: f32,
) {
	let block_slots: Vec<_> = blocks.iter().map(Block::slot).collect();
	let trip_slots: Vec<_> = travel.iter().map(TravelBox::slot).collect();
	let mut joined =
		corner_joins(spans, &block_slots, travel, &trip_slots, minute_height).into_iter();
	for (block, joined) in blocks.iter_mut().zip(joined.by_ref()) {
		block.joined = joined;
	}
	for (trip, joined) in travel.iter_mut().zip(joined) {
		trip.joined = joined;
	}
}

/// The corners of blocks at `block_slots` and trips at `trip_slots` that
/// meet another.
fn corner_joins(
	spans: &[layout::Span],
	block_slots: &[layout::Packed],
	travel: &[TravelBox],
	trip_slots: &[layout::Packed],
	minute_height: f32,
) -> Vec<layout::Joined> {
	let (all_spans, slots) = joined_pieces(spans, block_slots, travel, trip_slots, minute_height);
	layout::joined_corners(&all_spans, &slots)
}

/// The minutes and columns of every piece corners are joined between: the
/// blocks, then the trips.
fn joined_pieces(
	spans: &[layout::Span],
	block_slots: &[layout::Packed],
	travel: &[TravelBox],
	trip_slots: &[layout::Packed],
	minute_height: f32,
) -> (Vec<layout::Span>, Vec<layout::Packed>) {
	let mut all_spans = spans.to_vec();
	let mut slots = block_slots.to_vec();
	for (trip, slot) in travel.iter().zip(trip_slots) {
		all_spans.push(trip.drawn_span(minute_height));
		slots.push(*slot);
	}
	(all_spans, slots)
}

impl Block {
	/// The columns the packing gave it.
	fn slot(&self) -> layout::Packed {
		layout::Packed {
			column: self.column,
			columns: self.columns,
			column_span: self.column_span,
		}
	}
}

impl TravelBox {
	fn drawn_span(&self, minute_height: f32) -> layout::Span {
		layout::travel_span(
			self.anchor_min,
			layout::drawn_trip_minutes(self.minutes, minute_height),
			self.below,
		)
	}

	/// The columns of the event it belongs to, as the packing gave them.
	fn slot(&self) -> layout::Packed {
		layout::Packed {
			column: self.column,
			columns: self.columns,
			column_span: self.column_span,
		}
	}
}

/// Only corner changes require retracing the stationary blocks during a drag.
pub(super) fn corners_key(corners: &[layout::Joined]) -> u64 {
	corners.iter().fold(0u64, |hash, joined| {
		[
			joined.top_left,
			joined.top_right,
			joined.bottom_right,
			joined.bottom_left,
		]
		.into_iter()
		.fold(hash, |hash, corner| {
			hash.wrapping_mul(31).wrapping_add(u64::from(corner))
		})
	})
}

use zenosyne_core::theme::{BLOCK_ACTION_RADIUS, EVENT_DROPS, HOUR_LINE, TRAVEL_EDGE};
pub(super) use zenosyne_core::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};

/// The gray boxes for the day's trips, found from the blocks already laid out.
///
/// A trip to a task or habit planned in a time block is drawn on that block,
/// ending at the minute the task starts.
pub(super) fn travel_boxes(state: &State, blocks: &[Block], day: NaiveDate) -> Vec<TravelBox> {
	let offset = state.config.calendar.day_end_minutes();
	crate::travel::day_hops(state, day)
		.into_iter()
		.filter_map(|hop| {
			let (index, anchor_min) = match blocks.iter().position(|block| block.id == hop.before) {
				Some(index) => (index, blocks[index].start_min),
				None => {
					let index = blocks.iter().position(|block| {
						block.time_block && block.tasks.iter().any(|task| task.0 == hop.before)
					})?;
					let block = &blocks[index];
					let task = state.calendar.event(&hop.before)?;
					let start = minutes_into_day(task.start, day, offset);
					(index, start.clamp(block.start_min, block.end_min))
				}
			};
			let block = &blocks[index];
			let minutes = match crate::travel::summary(state, hop.leg) {
				crate::travel::Summary::Ready(route) => route.seconds.div_ceil(60),
				_ => 0,
			};

			Some(TravelBox {
				leg: hop.leg,
				label: crate::travel::short_label(state, hop.leg),
				between: (hop.from_title, hop.to_title),
				anchor_min,
				below: false,
				minutes,
				block: Some(index),
				column: block.column,
				columns: block.columns,
				column_span: block.column_span,
				joined: layout::Joined::default(),
			})
		})
		.collect()
}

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

/// Where the blocks are drawn at one width of the grid.
///
/// The packing in [`Block`] puts overlapping events side by side. An event
/// starting late in another, though, is drawn over that one's end instead,
/// stepped in far enough that the one underneath keeps its title and time in
/// view, when that fits better. How far depends on how the words of the one
/// underneath wrap, so on the width.
#[derive(Debug)]
pub(super) struct Arranged {
	/// Each block's columns, and how far in from their left it starts.
	slots: Vec<layout::Stacked>,
	/// The pieces in the order they are drawn, bottom first.
	pieces: Vec<GridPiece>,
	/// Overlapping pieces paint in separate renderer layers.
	layers: Vec<Vec<GridPiece>>,
	/// The corners of the blocks, then the trips, after repacking.
	corners: Option<Vec<layout::Joined>>,
}

#[derive(Clone, Copy, Debug)]
enum GridPiece {
	Block(usize),
	Travel(usize),
}

impl Arranged {
	/// Whether anything is drawn over another.
	#[cfg(test)]
	pub(super) fn stacked(&self) -> bool {
		self.slots.iter().any(|placed| placed.inset > 0.0)
	}
}

/// How much of the event underneath shows left of one drawn over it, when
/// none of its words are covered.
const STACK_PEEK: f32 = 14.0;
/// The room between the words of the event underneath and the left edge of
/// one drawn over it.
const STACK_TEXT_GAP: f32 = 6.0;
/// The room kept under the title of the event underneath.
const STACK_CLEARANCE: f32 = 2.0;
/// The least of its column an event drawn over another keeps. Any narrower,
/// and side by side reads better.
const STACK_MIN_SHARE: f32 = 0.5;

/// A drag on empty grid space that is drawing out a new event.
///
/// Both ends are snapped to the quarter hour as the pointer moves, so the
/// preview lands on the same times the event will.
#[derive(Debug, Clone, Copy)]
pub(super) struct CreateDrag {
	/// The minute the press landed on.
	pub(super) anchor_min: i32,
	/// The minute under the pointer now.
	pub(super) head_min: i32,
}

/// What a drag on a block is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragMode {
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
pub(super) struct Drag {
	/// The event being dragged.
	pub(super) id: String,
	pub(super) mode: DragMode,
	/// Where the pointer was when the drag started, in grid pixels.
	pub(super) origin_y: f32,
	/// The block's start and end when the drag started, in minutes.
	pub(super) start_min: i32,
	pub(super) end_min: i32,
	/// The times the block is drawn at while the drag is in progress.
	pub(super) preview_start: i32,
	pub(super) preview_end: i32,
	/// The time block a task or habit dragged over one would go into if let
	/// go now. It then goes in the block instead of taking the preview's
	/// times.
	pub(super) into: Option<String>,
}

/// A drag that moves or resizes the uncommitted draft block on the grid.
#[derive(Debug, Clone, Copy)]
pub(super) struct DraftDrag {
	pub(super) mode: DragMode,
	/// Where the pointer was when the drag started, in grid pixels.
	pub(super) origin_y: f32,
	/// The draft's start and end when the drag started, in minutes.
	pub(super) start_min: i32,
	pub(super) end_min: i32,
	/// The times the draft is drawn at while the drag is in progress.
	pub(super) preview_start: i32,
	pub(super) preview_end: i32,
}

/// The control under the pointer, tracked separately from its event so moving
/// between controls redraws the overlay without rebuilding the cached grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoverPart {
	Body,
	Action(Rectangle),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoverTarget {
	Event(usize, HoverPart),
	Travel(usize),
}

/// Geometry for the grid, the events and their labels, reused while scrolling.
///
/// The labels are traced into glyph outlines by [`fill_glyphs`], and that
/// tracing is the expensive part: it shapes every string and builds a path for
/// every glyph. The cache keeps that work for when the events or the zoom
/// actually change. The needle is drawn outside the cache so it can move
/// without rebuilding the titles.
pub(super) struct DrawState {
	grids: std::cell::RefCell<Vec<canvas::Cache>>,
	pub(super) key: std::cell::Cell<u64>,
	/// Whether Ctrl is held, which turns the wheel into a zoom.
	pub(super) zoom_held: std::cell::Cell<bool>,
	/// Whether Shift is held, which turns a click into a range selection.
	pub(super) shift_held: std::cell::Cell<bool>,
	/// Whether the drag in progress carries the whole selection. It only
	/// moves, so the time a group starts changes and never its length.
	pub(super) group_drag: std::cell::Cell<bool>,
	/// Event and control under the pointer. Kept out of the grid cache.
	pub(super) hovered: std::cell::Cell<Option<HoverTarget>>,
	/// The timetable whose rail is under the pointer.
	pub(super) rail: std::cell::Cell<Option<u64>>,
	/// The drag in progress, if any. Kept out of the grid cache so the preview
	/// can follow the pointer without retracing the day.
	pub(super) drag: std::cell::RefCell<Option<Drag>>,
	/// The new-event drag in progress, if any. Kept out of the grid cache for
	/// the same reason as `drag`.
	pub(super) create: std::cell::RefCell<Option<CreateDrag>>,
	/// The move or resize of the adjustable draft block in progress, if any.
	pub(super) draft_drag: std::cell::RefCell<Option<DraftDrag>>,
	/// The last cancellation token this canvas acted on.
	pub(super) cancel_token: std::cell::Cell<u64>,
	/// Whether the pointer has moved since the block was picked up, so the
	/// app knows a real drag is under way rather than a click.
	pub(super) drag_announced: std::cell::Cell<bool>,
	pub(super) action_menu: std::cell::RefCell<Option<String>>,
	menu_selection: std::cell::Cell<usize>,
	viewport: std::cell::Cell<Option<Rectangle>>,
	/// How far the grid is scrolled from where it is laid out.
	scrolled: std::cell::Cell<iced::Vector>,
}

impl DrawState {
	/// A copy of the drag in progress, if there is one.
	pub(super) fn drag(&self) -> Option<Drag> {
		self.drag.borrow().as_ref().cloned()
	}

	/// Replaces the drag in progress, or clears it with `None`.
	pub(super) fn set_drag(&self, drag: Option<Drag>) {
		*self.drag.borrow_mut() = drag;
	}

	/// Starts a drag that has not moved yet, as a press that may still become
	/// a click.
	pub(super) fn set_drag_start(&self, drag: Drag) {
		self.drag_announced.set(false);
		self.set_drag(Some(drag));
	}

	/// A copy of the new-event drag in progress, if there is one.
	pub(super) fn create(&self) -> Option<CreateDrag> {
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
	pub(super) fn cancel_drag(&self, token: u64) -> bool {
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
	fn update_action_menu(
		&self,
		state: &DrawState,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		use iced::keyboard::{Event as KeyEvent, Key, key::Named};
		let id = state.action_menu.borrow().clone()?;
		let Some(block) = self
			.blocks
			.iter()
			.find(|block| block.id == id && !block.pending)
		else {
			state.action_menu.replace(None);
			return Some(canvas::Action::request_redraw());
		};
		let rect = self.block_rect(block, bounds.width);
		let actions = block.menu_actions(rect.width);
		let menu = block.menu_bounds(
			rect,
			actions.len(),
			state
				.viewport
				.get()
				.unwrap_or(Rectangle::with_size(bounds.size())),
		);
		let selected = state.menu_selection.get().min(actions.len() - 1);
		let activate = match event {
			iced::Event::Keyboard(KeyEvent::KeyPressed {
				key: Key::Named(Named::Escape),
				..
			}) => {
				state.action_menu.replace(None);
				return Some(canvas::Action::request_redraw().and_capture());
			}
			iced::Event::Keyboard(KeyEvent::KeyPressed {
				key: Key::Named(Named::ArrowDown | Named::ArrowUp),
				..
			}) => {
				let down = matches!(
					event,
					iced::Event::Keyboard(KeyEvent::KeyPressed {
						key: Key::Named(Named::ArrowDown),
						..
					})
				);
				state.menu_selection.set(if down {
					(selected + 1) % actions.len()
				} else {
					(selected + actions.len() - 1) % actions.len()
				});
				return Some(canvas::Action::request_redraw().and_capture());
			}
			iced::Event::Keyboard(KeyEvent::KeyPressed {
				key: Key::Named(Named::Enter | Named::Space),
				..
			}) => Some(selected),
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let selected = cursor.position_in(bounds).and_then(|point| {
					actions
						.iter()
						.enumerate()
						.position(|(index, _)| menu_row(menu, index).contains(point))
				});
				state.action_menu.replace(None);
				selected
			}
			iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
				if let Some(index) = cursor.position_in(bounds).and_then(|point| {
					(0..actions.len()).find(|&index| menu_row(menu, index).contains(point))
				}) {
					state.menu_selection.set(index);
				}
				return Some(canvas::Action::request_redraw());
			}
			iced::Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
				state.action_menu.replace(None);
				return Some(canvas::Action::request_redraw());
			}
			_ => return None,
		};
		state.action_menu.replace(None);
		Some(match activate {
			Some(index) => canvas::Action::publish(actions[index].1.clone()).and_capture(),
			None => canvas::Action::request_redraw().and_capture(),
		})
	}

	/// Whether `id` is one of several selected events, which move together.
	pub(super) fn in_group(&self, id: &str) -> bool {
		self.selected.len() > 1 && self.selected.iter().any(|other| other == id)
	}

	/// Outlines the selected events, or draws them `shift` minutes on while
	/// the selection is dragged.
	fn draw_selected(&self, frame: &mut Frame, theme: &Theme, shift: Option<i32>) {
		for block in &self.blocks {
			if !self.selected.contains(&block.id) {
				continue;
			}
			if let Some(minutes) = shift {
				let drag = Drag {
					id: block.id.clone(),
					mode: DragMode::Move,
					origin_y: 0.0,
					start_min: block.start_min,
					end_min: block.end_min,
					preview_start: block.start_min + minutes,
					preview_end: block.end_min + minutes,
					into: None,
				};
				self.draw_drag(frame, theme, &drag, layout::Joined::default());
				continue;
			}
			let bounds = self.block_rect(block, frame.width());
			let radius = self.radius_of(block, frame.width());
			frame.stroke(
				&inner_outline(bounds, radius, 2.0),
				Stroke {
					style: Style::Solid(block.paint(theme, self.tuning).1),
					width: 2.0,
					..Stroke::default()
				},
			);
		}
	}

	/// Joins at the preview's times, keeping the columns drawn during the drag.
	pub(super) fn preview_corners(&self, drag: &Drag, width: f32) -> Vec<layout::Joined> {
		let spans: Vec<_> = self
			.blocks
			.iter()
			.map(|block| {
				let (start, end) = if block.id == drag.id {
					// Held over a time block, it is out of the grid, so
					// nothing joins it.
					if drag.into.is_some() {
						(0, 0)
					} else {
						(drag.preview_start, drag.preview_end)
					}
				} else {
					(block.start_min, block.end_min)
				};
				layout::Span {
					start_min: start.clamp(0, DAY_MINUTES),
					end_min: end.clamp(0, DAY_MINUTES),
				}
			})
			.collect();
		let arranged = self.arranged(width);
		self.joins(&spans, &arranged.slots, width)
	}

	fn draw_grid(&self, frame: &mut Frame, theme: &Theme) {
		let palette = theme.extended_palette();
		let surface = palette.background.base;
		frame.fill_rectangle(Point::ORIGIN, frame.size(), surface.color);
		// The picked timetable's open hours, tinted under the hour lines.
		if let Some(lane) = self.timetables.focused() {
			for &(from, to) in &lane.runs {
				let (top, bottom) = (self.y_of(from), self.y_of(to));
				frame.fill_rectangle(
					Point::new(self.gutter, top),
					Size::new((frame.width() - self.gutter).max(0.0), bottom - top),
					lane.color.scale_alpha(TIMETABLE_TINT),
				);
			}
		}
		let gutter_ink = zenosyne_core::theme::calendar::ink(
			surface.color,
			palette.secondary.base.color,
			crate::theme::is_high_contrast(theme),
		);
		let grid_left = self.gutter;
		// The hours are written left of the timetables' rails.
		let label_edge = self.gutter - self.timetables.width();
		let label_size = super::hour_label_size(self.compact);

		for hour in 0..24 {
			let y = hour as f32 * self.hour_height;
			if hour != 0 || self.leading_divider.is_none() {
				frame.stroke(
					&Path::line(Point::new(grid_left, y), Point::new(frame.width(), y)),
					Stroke {
						style: Style::Solid(HOUR_LINE),
						width: 1.0,
						..Stroke::default()
					},
				);
			}

			if label_edge <= 0.0 {
				continue;
			}
			fill_glyphs(
				frame,
				Text {
					content: calendar::time_format::hour(
						(self.day_start_hour + hour) % 24,
						self.time_format,
					),
					position: Point::new(label_edge - 6.0, y + 2.0),
					color: gutter_ink,
					size: Pixels(label_size),
					font: Font::DEFAULT,
					align_x: iced::alignment::Horizontal::Right.into(),
					align_y: iced::alignment::Vertical::Top,
					line_height: text::LineHeight::default(),
					shaping: text::Shaping::Basic,
					max_width: label_edge - 8.0,
				},
			);
			// The world clock's hour under the day's own.
			if let Some(zone) = &self.clock.zone
				&& let Some(label) = zone.labels.get(hour as usize)
				&& self.hour_height >= label_size * 3.0
			{
				fill_glyphs(
					frame,
					Text {
						content: label.clone(),
						position: Point::new(label_edge - 6.0, y + 3.0 + label_size * 1.2),
						// The world clock's teal, as in the clock.
						color: zenosyne_core::more_menu::Item::Travel
							.color(theme.extended_palette().is_dark),
						size: Pixels(label_size - 1.5),
						font: Font::DEFAULT,
						align_x: iced::alignment::Horizontal::Right.into(),
						align_y: iced::alignment::Vertical::Top,
						line_height: text::LineHeight::default(),
						shaping: text::Shaping::Basic,
						max_width: label_edge - 8.0,
					},
				);
			}
		}
		self.draw_rails(frame);
		// Time markers cross the column edge, so paint the divider with the grid.
		if let Some(x) = self.leading_divider {
			frame.fill_rectangle(
				Point::new(x, 0.0),
				Size::new(1.0, frame.height()),
				palette.background.strong.color,
			);
		}
	}

	/// The timetables' rails, one narrow coloured bar for each open run,
	/// side by side at the right of the gutter. With one picked, the others
	/// step back.
	fn draw_rails(&self, frame: &mut Frame) {
		use zenosyne_core::timetables::RAIL_WIDTH;
		let focus = self.timetables.focus;
		for (index, lane) in self.timetables.lanes.iter().enumerate() {
			let x = self.rail_x(index);
			let dim = focus.is_some_and(|id| id != lane.id);
			for &(from, to) in &lane.runs {
				let (top, bottom) = (self.y_of(from), self.y_of(to));
				frame.fill(
					&Path::rounded_rectangle(
						Point::new(x, top + 1.0),
						Size::new(RAIL_WIDTH, (bottom - top - 2.0).max(2.0)),
						(RAIL_WIDTH / 2.0).into(),
					),
					lane.color.scale_alpha(if dim { 0.32 } else { 1.0 }),
				);
			}
		}
	}

	/// Where the rail of the `index`th timetable starts.
	fn rail_x(&self, index: usize) -> f32 {
		use zenosyne_core::timetables::{RAIL_GAP, RAIL_WIDTH};
		self.gutter - self.timetables.width() + RAIL_GAP + index as f32 * (RAIL_WIDTH + RAIL_GAP)
	}

	/// The timetable whose rail is under `point`.
	pub(super) fn rail_at(&self, point: Point) -> Option<u64> {
		use zenosyne_core::timetables::{RAIL_GAP, RAIL_WIDTH};
		if point.x >= self.gutter {
			return None;
		}
		self.timetables
			.lanes
			.iter()
			.enumerate()
			.find(|(index, lane)| {
				let x = self.rail_x(*index);
				(x - RAIL_GAP / 2.0..x + RAIL_WIDTH + RAIL_GAP / 2.0).contains(&point.x)
					&& lane.runs.iter().any(|&(from, to)| {
						(self.y_of(from) - 3.0..=self.y_of(to) + 3.0).contains(&point.y)
					})
			})
			.map(|(_, lane)| lane.id)
	}

	/// The picked timetable's opening and closing times, and the hovered
	/// one's: a dashed line across the grid with the name and the time at
	/// its right end, `Library Hours, 9a`, the time in bold.
	fn draw_timetable_marks(&self, frame: &mut Frame, hovered: Option<u64>) {
		let shown = self
			.timetables
			.lanes
			.iter()
			.filter(|lane| Some(lane.id) == self.timetables.focus || Some(lane.id) == hovered);
		for lane in shown {
			for mark in &lane.marks {
				let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
				frame.stroke(
					&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
					Stroke {
						style: Style::Solid(lane.color),
						width: 1.5,
						line_dash: canvas::LineDash {
							segments: &[5.0, 4.0],
							offset: 0,
						},
						..Stroke::default()
					},
				);
				self.draw_timetable_tag(frame, lane.color, mark, y);
			}
		}
	}

	/// A mark's label in a pill of the timetable's colour, above the line
	/// where it opens and below it where it closes, so it sits outside the
	/// open hours.
	fn draw_timetable_tag(
		&self,
		frame: &mut Frame,
		color: Color,
		mark: &zenosyne_core::timetables::Mark,
		y: f32,
	) {
		const BOLD: Font = Font {
			weight: iced::font::Weight::Bold,
			..Font::DEFAULT
		};
		let time = text_width_in(&mark.time, ALARM_PILL_TEXT, BOLD);
		let room = (frame.width() - self.gutter - ALARM_PILL_MARGIN * 2.0).max(24.0);
		let name = fit_line(&mark.name, ALARM_PILL_TEXT, (room - time - 12.0).max(0.0));
		let width = (text_width_of(&name, ALARM_PILL_TEXT) + time + 12.0).min(room);
		let above = mark.opens && y >= ALARM_PILL_HEIGHT + 2.0
			|| !mark.opens && y + ALARM_PILL_HEIGHT + 2.0 > frame.height();
		let pill = Rectangle {
			x: (frame.width() - width - ALARM_PILL_MARGIN).max(self.gutter),
			y: if above {
				y - ALARM_PILL_HEIGHT - 1.0
			} else {
				y + 2.0
			},
			width,
			height: ALARM_PILL_HEIGHT,
		};
		frame.fill(
			&Path::rounded_rectangle(pill.position(), pill.size(), 4.0.into()),
			color,
		);
		let text = |content: String, x: f32, font: Font| Text {
			content,
			position: Point::new(x, pill.center_y()),
			color: Color::WHITE,
			size: Pixels(ALARM_PILL_TEXT),
			font,
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		};
		let right = pill.x + pill.width - 6.0;
		fill_glyphs(frame, text(mark.time.clone(), right - time, BOLD));
		fill_glyphs(frame, text(name, pill.x + 6.0, Font::DEFAULT));
	}

	fn draw_pieces(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		pieces: &[GridPiece],
		dragging: Option<usize>,
		corners: Option<&[layout::Joined]>,
	) {
		for &piece in pieces {
			match piece {
				GridPiece::Block(index) if Some(index) != dragging => {
					let block = &self.blocks[index];
					let joined = corners.map_or_else(
						|| self.joined_of(block, frame.width()),
						|corners| corners[index],
					);
					self.draw_block_with_radius(frame, theme, block, joined_radius(joined));
				}
				GridPiece::Travel(index) => {
					let joined = corners.map_or_else(
						|| self.trip_joined(index, frame.width()),
						|corners| corners[self.blocks.len() + index],
					);
					self.draw_trip(frame, &self.travel[index], joined);
				}
				GridPiece::Block(_) => {}
			}
		}
	}

	/// The block that was just touched, and the size its squash has it at.
	fn squash(&self, width: f32, now: std::time::Instant) -> Option<(usize, f32)> {
		let (id, mark) = self.touched.as_ref()?;
		let index = self.blocks.iter().position(|block| &block.id == id)?;
		let width = self.block_rect(&self.blocks[index], width).width;
		Some((index, crate::ui::motion::squashed(*mark, width, now)?))
	}

	/// Outlines the time block a task in the air would join.
	fn draw_block_drop(&self, frame: &mut Frame, theme: &Theme, block: &Block) {
		let color = theme.extended_palette().primary.strong.color;
		let bounds = self.block_rect(block, frame.width());
		frame.stroke(
			&Path::rounded_rectangle(
				Point::new(bounds.x, bounds.y),
				Size::new(bounds.width, bounds.height),
				self.radius_of(block, frame.width()),
			),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
	}

	/// Draws one event block with its label, actions and planned capacity.
	pub(super) fn draw_block(&self, frame: &mut Frame, theme: &Theme, block: &Block) {
		let radius = self.radius_of(block, frame.width());
		self.draw_block_with_radius(frame, theme, block, radius);
	}

	fn draw_block_with_radius(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		block: &Block,
		radius: iced::border::Radius,
	) {
		{
			let block_bounds = self.block_rect(block, frame.width());
			let shape = Path::rounded_rectangle(
				Point::new(block_bounds.x, block_bounds.y),
				Size::new(block_bounds.width, block_bounds.height),
				radius,
			);

			let (fill, ink) = block.paint(theme, self.tuning);
			let high = crate::theme::is_high_contrast(theme);
			let edge = zenosyne_core::theme::calendar::edge(fill, ink, high);
			// Canvas fills have no shadow of their own, so faint offset
			// copies of the block stand in for one.
			for (drop, alpha) in EVENT_DROPS {
				frame.fill(
					&Path::rounded_rectangle(
						Point::new(block_bounds.x, block_bounds.y + drop),
						Size::new(block_bounds.width, block_bounds.height),
						radius,
					),
					Color::BLACK.scale_alpha(if theme.extended_palette().is_dark {
						alpha * 2.5
					} else {
						alpha
					}),
				);
			}
			// Drawn over another, it is cut out of it by a ring of the card
			// behind them, so the two edges don't run together.
			if self.inset_of(block, frame.width()) > 0.0 {
				frame.stroke(
					&shape,
					Stroke {
						style: Style::Solid(theme.extended_palette().background.base.color),
						width: STACK_RING * 2.0,
						..Stroke::default()
					},
				);
			}
			frame.fill(&shape, fill);
			// An unconfirmed write is outlined in grey with an italic label,
			// so the block reads as not yet final until Google answers.
			frame.stroke(
				&shape,
				if block.pending || block.unsynced {
					Stroke {
						style: Style::Solid(crate::ui::controls::PENDING_BORDER),
						width: 2.0,
						..Stroke::default()
					}
				} else if block.invitation {
					invitation_edge(theme)
				} else {
					Stroke {
						style: Style::Solid(edge),
						width: 1.0,
						..Stroke::default()
					}
				},
			);

			let title_size = self.title_size();
			let kind = block.action_kind();
			let (_, primary, more) = timeline_controls(kind, block_bounds);
			if block.rail {
				self.draw_rail(frame, block, block_bounds, ink, None);
				draw_controls(frame, theme, kind, primary, more);
				return;
			}
			let label_bounds = label_bounds(block, block_bounds);
			let text_bottom = if label_bounds.height >= MIN_LABEL_HEIGHT {
				draw_labelled(
					frame,
					label_bounds,
					&block.title,
					&block.when,
					None,
					ink,
					title_size,
					block.pending || block.unsynced,
				)
			} else {
				label_bounds.y
			};
			draw_marks(
				frame,
				label_bounds,
				text_bottom,
				self.compact,
				block.marked(),
				ink,
			);
			draw_controls(frame, theme, kind, primary, more);
		}
	}

	/// Draws the title clockwise, repeating it down the length of the rail.
	fn draw_rail(
		&self,
		frame: &mut Frame,
		block: &Block,
		bounds: Rectangle,
		ink: Color,
		preview_time: Option<&str>,
	) {
		let controls = preview_time.is_none();
		let top = bounds.y
			+ if controls {
				layout::RAIL_LABEL_TOP
			} else {
				3.0
			};
		let icons = controls
			.then(|| rail_marks(block, bounds))
			.unwrap_or_default();
		let bottom = icons
			.first()
			.map_or(bounds.y + bounds.height, |(_, icon)| icon.y);
		let height = (bottom - top).max(0.0);
		let size = self.title_size().min(bounds.width - 4.0);
		if size >= 8.0 && height >= 24.0 {
			let mut title = block.title.split_whitespace().collect::<Vec<_>>().join(" ");
			if let Some(when) = preview_time {
				title = format!("{when} · {title}");
			}
			let title_width = text_width_in(&title, size, TITLE_FONT);
			let count = layout::rail_label_count(height, title_width);
			let step = height / count as f32;
			let room = step - 12.0;
			let title = if title_width <= room {
				title
			} else {
				cut_line_in(&title, size, room, TITLE_FONT)
			};
			for i in 0..count {
				frame.with_save(|frame| {
					frame.translate(iced::Vector::new(
						bounds.center_x(),
						top + step * (i as f32 + 0.5),
					));
					frame.rotate(std::f32::consts::FRAC_PI_2);
					fill_glyphs(
						frame,
						Text {
							content: title.clone(),
							position: Point::ORIGIN,
							color: ink.scale_alpha(if block.pending || block.unsynced {
								0.6
							} else {
								1.0
							}),
							size: Pixels(size),
							font: TITLE_FONT,
							align_x: iced::alignment::Horizontal::Center.into(),
							align_y: iced::alignment::Vertical::Center,
							line_height: text::LineHeight::default(),
							shaping: text::Shaping::Advanced,
							max_width: room,
						},
					);
				});
			}
		}
		for (mark, rect) in icons {
			draw_mark(frame, mark, rect, ink.scale_alpha(0.85));
		}
	}

	/// Draws a trip in the same column and at the same depth as its block.
	fn draw_trip(&self, frame: &mut Frame, trip: &TravelBox, joined: layout::Joined) {
		let size = if self.compact { 10.0 } else { 11.0 };
		let bounds = self.travel_rect(trip, frame.width());
		if bounds.height <= 0.0 {
			return;
		}
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			joined_radius(joined),
		);

		frame.fill(&shape, self.travel_color);
		frame.stroke(
			&shape,
			Stroke {
				style: Style::Solid(TRAVEL_EDGE),
				width: 1.0,
				..Stroke::default()
			},
		);

		// A trip too short for a line of words is left blank.
		if bounds.height < TRAVEL_LABEL_HEIGHT {
			return;
		}
		let room = bounds.width - BLOCK_PADDING - BLOCK_PADDING_RIGHT;
		if room < 8.0 {
			return;
		}
		fill_glyphs(
			frame,
			Text {
				content: fit_line(&trip.label, size, room),
				position: Point::new(bounds.x + BLOCK_PADDING, bounds.y + 2.0),
				color: on_color(self.travel_color),
				size: Pixels(size),
				font: Font::DEFAULT,
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Top,
				line_height: text::LineHeight::default(),
				shaping: text::Shaping::Basic,
				max_width: room,
			},
		);
	}

	/// Where a trip's box sits: on the event it belongs to, hanging off its
	/// start (or its end, for the trip home) by as long as the trip takes. A
	/// trip whose time isn't known yet is drawn just tall enough for its words.
	pub(super) fn travel_rect(&self, trip: &TravelBox, width: f32) -> Rectangle {
		let placed = self.trip_slot(trip, &self.arranged(width).slots);
		self.trip_rect(trip, placed, width)
	}

	/// Where the event a trip belongs to is arranged, and how far it is
	/// stepped in.
	fn trip_slot(&self, trip: &TravelBox, slots: &[layout::Stacked]) -> layout::Stacked {
		trip.block
			.and_then(|index| slots.get(index))
			.copied()
			.unwrap_or_else(|| layout::Stacked::beside(trip.slot()))
	}

	/// [`DayCanvas::travel_rect`] with the event it belongs to at `slot`.
	fn trip_rect(&self, trip: &TravelBox, placed: layout::Stacked, width: f32) -> Rectangle {
		let minute_height = self.hour_height / 60.0;
		let (left, box_width) = placed.horizontal((width - self.gutter).max(40.0));
		let height = if trip.minutes == 0 {
			TRAVEL_LABEL_HEIGHT
		} else {
			(trip.minutes as f32 * minute_height).max(TRAVEL_MIN_HEIGHT)
		};
		let anchor = trip.anchor_min.clamp(0, DAY_MINUTES) as f32 * minute_height;

		Rectangle {
			x: self.gutter + left,
			y: if trip.below {
				anchor
			} else {
				(anchor - height).max(0.0)
			},
			width: box_width.max(if placed.rail.has_rails() { 0.0 } else { 8.0 }),
			height: height.min(if trip.below {
				DAY_MINUTES as f32 * minute_height - anchor
			} else {
				anchor
			}),
		}
	}

	/// The visible trip under a grid point, respecting the paint order.
	pub(super) fn travel_at(&self, point: Point, width: f32) -> Option<&TravelBox> {
		self.travel_hit(point, width)
			.map(|index| &self.travel[index])
	}

	fn travel_hit(&self, point: Point, width: f32) -> Option<usize> {
		if self.travel.is_empty() {
			return None;
		}
		for &piece in self.arranged(width).pieces.iter().rev() {
			match piece {
				GridPiece::Travel(index)
					if self.travel_rect(&self.travel[index], width).contains(point) =>
				{
					return Some(index);
				}
				GridPiece::Block(index)
					if self.block_rect(&self.blocks[index], width).contains(point) =>
				{
					return None;
				}
				_ => {}
			}
		}
		None
	}

	pub(super) fn draw_needle(&self, frame: &mut Frame) {
		let Some(minutes) = self.needle else {
			return;
		};

		let y = (minutes as f32 * (self.hour_height / 60.0)).clamp(0.0, frame.height());
		frame.stroke(
			&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
			Stroke {
				style: Style::Solid(colors::NEEDLE),
				width: 2.0,
				..Stroke::default()
			},
		);
		frame.fill(
			&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
			colors::NEEDLE,
		);
	}

	/// The pixel row a minute of the day sits on.
	pub(super) fn y_of(&self, minutes: i32) -> f32 {
		minutes as f32 * (self.hour_height / 60.0)
	}

	/// The minute of the day under a grid pixel, to the whole minute.
	///
	/// Alarms are exact where events snap to the quarter hour, so the needle
	/// follows the pointer minute by minute.
	pub(super) fn alarm_minute(&self, y: f32) -> i32 {
		let minute_height = self.hour_height / 60.0;

		((y / minute_height).round() as i32).clamp(0, DAY_MINUTES)
	}

	/// Whether an alarm can be set at the minute under a grid pixel.
	pub(super) fn alarm_can_be_set(&self, y: f32) -> bool {
		alarms::can_set(crate::clock::now(), self.time_at(self.alarm_minute(y)))
	}

	/// What alarm setting mode does with the pointer: the needle follows it,
	/// and a click sets the alarm if its time is still to come.
	pub(super) fn alarm_mode_update(
		&self,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		match event {
			iced::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
				Some(canvas::Action::request_redraw())
			}
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let point = cursor.position_in(bounds)?;
				let at = self.time_at(self.alarm_minute(point.y));

				// A time that has passed is refused here as well as where the
				// alarm is set, and the click is still taken so it cannot fall
				// through to an event underneath.
				if alarms::can_set(crate::clock::now(), at) {
					Some(
						canvas::Action::publish(Message::Alarms(alarms::Action::Place(at)))
							.and_capture(),
					)
				} else {
					Some(canvas::Action::capture())
				}
			}
			_ => None,
		}
	}

	/// Draws where each running timer ends: a dashed purple needle with what
	/// it is at its left, so it reads apart from an alarm's.
	pub(super) fn draw_timers(&self, frame: &mut Frame) {
		for mark in &self.clock.timers {
			let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
			frame.stroke(
				&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
				Stroke {
					style: Style::Solid(colors::ALARM.scale_alpha(0.8)),
					width: 2.0,
					line_dash: canvas::LineDash {
						segments: &[5.0, 4.0],
						offset: 0,
					},
					..Stroke::default()
				},
			);
			let width = self.alarm_pill_width(&mark.label, frame.width());
			let pill = Rectangle {
				x: self.gutter + 4.0,
				y: if y >= ALARM_PILL_HEIGHT + 2.0 {
					y - ALARM_PILL_HEIGHT - 1.0
				} else {
					y + 2.0
				},
				width,
				height: ALARM_PILL_HEIGHT,
			};
			let label = fit_line(&mark.label, ALARM_PILL_TEXT, pill.width - 8.0);
			draw_pill(frame, pill, &label, colors::ALARM.scale_alpha(0.8));
		}
	}

	/// The pill an alarm's label sits in, above the right end of its needle.
	pub(super) fn alarm_pill(&self, mark: &AlarmMark, width: f32) -> Rectangle {
		let size = Size::new(self.alarm_pill_width(&mark.label, width), ALARM_PILL_HEIGHT);
		let y = self.y_of(mark.minutes);

		Rectangle {
			x: (width - size.width - ALARM_PILL_MARGIN).max(self.gutter),
			// Below the needle instead when there is no room above it.
			y: if y >= size.height + 2.0 {
				y - size.height - 1.0
			} else {
				y + 2.0
			},
			width: size.width,
			height: size.height,
		}
	}

	pub(super) fn alarm_pill_width(&self, label: &str, width: f32) -> f32 {
		let room = (width - self.gutter - ALARM_PILL_MARGIN * 2.0).max(24.0);

		(text_width_of(label, ALARM_PILL_TEXT) + 12.0).min(room)
	}

	/// The alarm under a grid point, if any.
	///
	/// The pill and the dot on the gutter always count. The needle's own line
	/// only counts where no event is, so an alarm never makes the event it
	/// crosses impossible to click.
	pub(super) fn alarm_at(&self, point: Point, width: f32) -> Option<u64> {
		let free = self.hit(Some(point), width).is_none();

		self.alarms.iter().rev().find_map(|mark| {
			let y = self.y_of(mark.minutes);
			let on_pill = self.alarm_pill(mark, width).contains(point);
			let on_dot = point.distance(Point::new(self.gutter, y)) <= NEEDLE_RADIUS + 3.0;
			let on_line = free && point.x >= self.gutter && (point.y - y).abs() <= 4.0;

			(on_pill || on_dot || on_line).then_some(mark.id)
		})
	}

	/// Draws every alarm's needle, with the one under the pointer thicker.
	pub(super) fn draw_alarms(&self, frame: &mut Frame, pointer: Option<Point>) {
		let hovered = if self.alarm_mode {
			None
		} else {
			pointer.and_then(|point| self.alarm_at(point, frame.width()))
		};

		for mark in &self.alarms {
			let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
			let lit = hovered == Some(mark.id);

			frame.stroke(
				&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
				Stroke {
					style: Style::Solid(colors::ALARM),
					width: if lit { 3.5 } else { 2.0 },
					..Stroke::default()
				},
			);
			frame.fill(
				&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
				colors::ALARM,
			);

			let pill = self.alarm_pill(mark, frame.width());
			let label = fit_line(&mark.label, ALARM_PILL_TEXT, pill.width - 8.0);
			draw_pill(frame, pill, &label, colors::ALARM);
		}
	}

	/// Draws the needle that follows the pointer in alarm setting mode, with
	/// its offset from now beside it.
	///
	/// The needle goes grey and the offset turns negative once the pointer is
	/// over a time that has passed, which is the one place an alarm cannot go.
	pub(super) fn draw_alarm_cursor(&self, frame: &mut Frame, pointer: Point) {
		let minutes = self.alarm_minute(pointer.y);
		let at = self.time_at(minutes);
		let now = crate::clock::now();

		let color = if alarms::can_set(now, at) {
			colors::ALARM
		} else {
			colors::ALARM_REFUSED
		};
		let y = self.y_of(minutes);

		frame.stroke(
			&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
		frame.fill(
			&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
			color,
		);

		let label = alarms::offset_label(alarms::minutes_between(now, at));
		let width = text_width_of(&label, ALARM_PILL_TEXT) + 12.0;
		let x = (pointer.x + 14.0).clamp(
			self.gutter + 4.0,
			(frame.width() - width - 4.0).max(self.gutter),
		);
		let top = if y >= ALARM_PILL_HEIGHT + 4.0 {
			y - ALARM_PILL_HEIGHT - 3.0
		} else {
			y + 5.0
		};

		draw_pill(
			frame,
			Rectangle {
				x,
				y: top,
				width,
				height: ALARM_PILL_HEIGHT,
			},
			&label,
			color,
		);
	}

	pub(super) fn draw_hover(&self, frame: &mut Frame, theme: &Theme, target: HoverTarget) {
		let (bounds, radius, color) = match target {
			HoverTarget::Event(index, _) => {
				let Some(block) = self.blocks.get(index) else {
					return;
				};
				(
					self.block_rect(block, frame.width()),
					self.radius_of(block, frame.width()),
					block.paint(theme, self.tuning).1,
				)
			}
			HoverTarget::Travel(index) => {
				let Some(trip) = self.travel.get(index) else {
					return;
				};
				(
					self.travel_rect(trip, frame.width()),
					joined_radius(self.trip_joined(index, frame.width())),
					on_color(self.travel_color),
				)
			}
		};
		frame.stroke(
			&inner_outline(bounds, radius, 2.0),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
		let HoverTarget::Event(index, part) = target else {
			return;
		};
		let block = &self.blocks[index];
		match part {
			HoverPart::Body => {}
			HoverPart::Action(part) => {
				let (_, primary, more) = timeline_controls(block.action_kind(), bounds);
				let part = snap(part);
				let radius = control_radius(snap(primary), snap(more), part);
				frame.fill(
					&Path::rounded_rectangle(part.position(), part.size(), radius),
					crate::ui::controls::card_color(theme)
						.text
						.scale_alpha(0.09),
				);
				frame.stroke(
					&inner_outline(part, radius, 1.0),
					Stroke {
						style: Style::Solid(color),
						width: 1.0,
						..Stroke::default()
					},
				);
			}
		}
	}

	/// Draws the block being dragged at its preview position, in its own
	/// color with a black outline.
	fn draw_drag(&self, frame: &mut Frame, theme: &Theme, drag: &Drag, joined: layout::Joined) {
		let Some(block) = self.blocks.iter().find(|block| block.id == drag.id) else {
			return;
		};
		let bounds = self.rect_for(block, frame.width(), drag.preview_start, drag.preview_end);
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			joined_radius(joined),
		);

		let (fill, ink) = block.paint(theme, self.tuning);
		frame.fill(&shape, fill);
		frame.stroke(
			&inner_outline(bounds, joined_radius(joined), 2.0),
			Stroke {
				style: Style::Solid(ink),
				width: 2.0,
				..Stroke::default()
			},
		);

		// The label shows the time the event will land on, not the one it had.
		let when = self.range_label(drag.preview_start, drag.preview_end);
		if block.rail {
			self.draw_rail(frame, block, bounds, ink, Some(&when));
			return;
		}
		let title_size = self.title_size();
		let text_bottom = draw_labelled(
			frame,
			bounds,
			&block.title,
			&when,
			None,
			ink,
			title_size,
			false,
		);
		draw_marks(
			frame,
			bounds,
			text_bottom,
			self.compact,
			block.marked(),
			ink,
		);
	}

	/// Draws a task or habit dragged over a time block as letting go would
	/// leave it: the block lit up, and the item as a card inside it, after
	/// the block's planned tasks where it would be planned, in place of the
	/// time it was dragged to.
	pub(super) fn draw_into(&self, frame: &mut Frame, theme: &Theme, drag: &Drag, block: &str) {
		let (Some(item), Some(block)) = (
			self.blocks.iter().find(|item| item.id == drag.id),
			self.blocks.iter().find(|other| other.id == block),
		) else {
			return;
		};
		let accent = theme.extended_palette().primary.strong.color;
		let bounds = self.block_rect(block, frame.width());
		let radius = self.radius_of(block, frame.width());
		frame.fill(
			&Path::rounded_rectangle(bounds.position(), bounds.size(), radius),
			accent.scale_alpha(0.18),
		);
		self.draw_block_drop(frame, theme, block);

		let card = self.card_in_block(item, block, frame.width());
		let shape = Path::rounded_rectangle(card.position(), card.size(), EVENT_RADIUS.into());
		let (fill, ink) = item.paint(theme, self.tuning);
		frame.fill(&shape, fill);
		frame.stroke(
			&inner_outline(card, EVENT_RADIUS.into(), 2.0),
			Stroke {
				style: Style::Solid(ink),
				width: 2.0,
				..Stroke::default()
			},
		);
		let size = if self.compact { 10.0 } else { 11.0 };
		draw_block_label(
			frame,
			card,
			&item.title,
			&format!("Into {}", block.title),
			ink,
			size,
			false,
		);
	}

	/// Where the card for `item` sits in `block` while it is dragged over it:
	/// in the block's label column, below the planned tasks, as tall as the
	/// time it would take up. It stays inside the block, and below the
	/// block's title and time where there is room for them all.
	pub(super) fn card_in_block(&self, item: &Block, block: &Block, width: f32) -> Rectangle {
		const INSET: f32 = 3.0;
		let bounds = self.block_rect(block, width);
		let label = timeline_controls(ActionKind::TimeBlock, bounds).0;
		let minute_height = self.hour_height / 60.0;
		let planned: u32 = block.tasks.iter().map(|task| task.2).sum();
		let after = (block.start_min + planned as i32)
			.clamp(block.start_min.max(0), block.end_min.min(DAY_MINUTES));
		let title_size = if self.compact { 11.0 } else { 12.0 };
		let below_label = bounds.y
			+ BLOCK_TOP
			+ line_height(title_size)
			+ BLOCK_GAP
			+ line_height(title_size - 1.0);
		let room = (bounds.height - 2.0 * INSET).max(0.0);
		let one_line = line_height(if self.compact { 10.0 } else { 11.0 }) + 4.0;
		let height = (item.block_minutes.unwrap_or(30) as f32 * minute_height)
			.max(one_line)
			.min(room);
		let lowest = bounds.y + bounds.height - INSET - height;
		Rectangle {
			x: label.x + INSET,
			y: self
				.y_of(after)
				.max(below_label)
				.min(lowest)
				.max(bounds.y + INSET),
			width: (label.width - 2.0 * INSET).max(8.0),
			height,
		}
	}

	/// The time block a task or habit dragged to `point` would go into: the
	/// one under the pointer. Only a move takes one, so resizing still only
	/// changes the time.
	pub(super) fn block_to_join(&self, drag: &Drag, point: Point, width: f32) -> Option<String> {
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
	pub(super) fn grab(&self, point: Point, width: f32) -> Option<(usize, DragMode)> {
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

	#[cfg(test)]
	pub(super) fn completion_at(&self, point: Point, width: f32) -> Option<(&str, Completion)> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		let completion = block.completion()?;
		let bounds = self.block_rect(block, width);
		timeline_controls(block.action_kind(), bounds)
			.1
			.contains(point)
			.then_some((block.id.as_str(), completion))
	}

	/// How large a block's title is written.
	fn title_size(&self) -> f32 {
		if self.compact { 11.0 } else { 12.0 }
	}

	/// What the note or location icon under a grid point opens, if there is
	/// one. A little slack around each icon keeps it from being missed.
	pub(super) fn mark_at(&self, point: Point, width: f32) -> Option<Message> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		if block.note.is_none() && block.location.is_none() {
			return None;
		}
		let bounds = self.block_rect(block, width);
		let icons = if block.rail {
			rail_marks(block, bounds)
		} else {
			let label = label_bounds(block, bounds);
			let text_bottom = if label.height >= MIN_LABEL_HEIGHT {
				label_layout_with(label, &block.title, &block.when, self.title_size(), false).bottom
			} else {
				label.y
			};
			mark_slots(
				label,
				text_bottom,
				self.compact,
				marks(block.note.is_some(), block.location.is_some()),
			)
		};
		let (mark, _) = icons
			.into_iter()
			.find(|(_, rect)| mark_target(*rect).contains(point))?;
		match mark {
			Mark::Note => block
				.note
				.clone()
				.map(|id| Message::Notes(crate::notes::Action::Open(id))),
			Mark::Location => block
				.location
				.clone()
				.map(|url| Message::Travel(crate::travel::Action::OpenLocation(url))),
		}
	}

	/// The habit and day of the Record button under a grid point, if any.
	#[cfg(test)]
	pub(super) fn record_at(&self, point: Point, width: f32) -> Option<(&str, NaiveDate)> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		let (id, day) = block.habit.as_ref()?;
		timeline_controls(block.action_kind(), self.block_rect(block, width))
			.1
			.contains(point)
			.then_some((id.as_str(), *day))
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
	pub(super) fn preview(&self, drag: &Drag, cursor_y: f32) -> Drag {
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
	pub(super) fn snap_minute(&self, y: f32) -> i32 {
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
	pub(super) fn create_range(&self, create: &CreateDrag) -> (i32, i32) {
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
	pub(super) fn draft_rect(&self, start: i32, end: i32, width: f32) -> Rectangle {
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
	fn set_create_anchor(&self, bounds: Rectangle, start: i32, end: i32) {
		CREATE_ANCHOR.with(|anchor| {
			anchor.set(Rectangle {
				x: bounds.x + self.gutter,
				y: bounds.y + start as f32 * self.hour_height / 60.0,
				width: (bounds.width - self.gutter).max(1.0),
				height: (end - start) as f32 * self.hour_height / 60.0,
			})
		});
	}

	/// Draws the new-event preview: an opaque neutral block labelled with the
	/// span being drawn, outlined in gray so it sits cleanly above other blocks.
	pub(super) fn draw_create(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		start: i32,
		end: i32,
		adjustable: bool,
	) {
		let bounds = self.draft_rect(start, end, frame.width());
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			EVENT_RADIUS.into(),
		);

		let palette = theme.extended_palette();
		let fill = if palette.is_dark {
			let alpha = if adjustable { 0.18 } else { 0.14 };
			zenosyne_core::theme::over(
				palette.background.base.color,
				Color::WHITE.scale_alpha(alpha),
			)
		} else {
			Color::from_rgb8(0xEE, 0xEE, 0xF0)
		};
		let outline = crate::ui::controls::PENDING_BORDER;
		let width = if adjustable { 2.0 } else { 1.0 };
		frame.fill(&shape, fill);
		frame.stroke(
			&shape,
			Stroke {
				style: Style::Solid(outline),
				width,
				..Stroke::default()
			},
		);

		let ink = palette.background.base.text;
		let title_size = if self.compact { 11.0 } else { 12.0 };
		let text_width = (bounds.width - BLOCK_PADDING - BLOCK_PADDING_RIGHT).max(8.0);
		let label = self.range_label(start, end);
		fill_glyphs(
			frame,
			Text {
				content: fit_line(&label, title_size, text_width),
				position: Point::new(bounds.x + BLOCK_PADDING, bounds.y + 3.0),
				color: ink,
				size: Pixels(title_size),
				font: Font::DEFAULT,
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Top,
				line_height: text::LineHeight::default(),
				shaping: text::Shaping::Basic,
				max_width: text_width,
			},
		);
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

	pub(super) fn track_hover(
		&self,
		state: &mut DrawState,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let hit = self.hover_at(cursor.position_in(bounds), bounds.width);
		let rail = cursor
			.position_in(bounds)
			.and_then(|point| self.rail_at(point));
		if state.hovered.get() == hit && state.rail.get() == rail {
			return None;
		}
		state.hovered.set(hit);
		state.rail.set(rail);
		Some(canvas::Action::request_redraw())
	}

	fn hover_at(&self, local: Option<Point>, width: f32) -> Option<HoverTarget> {
		let point = local?;
		if self.alarm_at(point, width).is_some() {
			return None;
		}
		if let Some(index) = self.travel_hit(point, width) {
			return Some(HoverTarget::Travel(index));
		}
		let index = self.hit(Some(point), width)?;
		let block = &self.blocks[index];
		if block.pending {
			return None;
		}
		let bounds = self.block_rect(block, width);
		let (_, primary, more) = timeline_controls(block.action_kind(), bounds);
		for action in [primary, more] {
			if action.contains(point) {
				return Some(HoverTarget::Event(index, HoverPart::Action(action)));
			}
		}
		Some(HoverTarget::Event(index, HoverPart::Body))
	}

	pub(super) fn hit(&self, local: Option<Point>, width: f32) -> Option<usize> {
		let point = local?;
		let arranged = self.arranged(width);
		arranged
			.pieces
			.iter()
			.rev()
			.filter_map(|piece| match *piece {
				GridPiece::Block(index) => Some(index),
				GridPiece::Travel(_) => None,
			})
			.find(|&index| self.block_rect(&self.blocks[index], width).contains(point))
	}

	/// Where a block is drawn: as arranged when it is one of the day's, or
	/// in the columns it carries when it is a preview.
	pub(super) fn block_rect(&self, block: &Block, width: f32) -> Rectangle {
		match self.index_of(block) {
			Some(index) => {
				let placed = self.arranged(width).slots[index];
				self.place(placed, width, block.start_min, block.end_min)
			}
			None => self.rect_for(block, width, block.start_min, block.end_min),
		}
	}

	/// Which of the day's blocks `block` is, when it is one of them rather
	/// than a copy.
	fn index_of(&self, block: &Block) -> Option<usize> {
		self.blocks
			.iter()
			.position(|other| std::ptr::eq(other, block))
	}

	/// How far a block is stepped in from the left of its column, to show
	/// what it is drawn over.
	pub(super) fn inset_of(&self, block: &Block, width: f32) -> f32 {
		self.index_of(block)
			.map_or(0.0, |index| self.arranged(width).slots[index].inset)
	}

	/// The corners of a block that meet another.
	fn joined_of(&self, block: &Block, width: f32) -> layout::Joined {
		let arranged = self.arranged(width);
		match (self.index_of(block), &arranged.corners) {
			(Some(index), Some(corners)) => corners[index],
			_ => block.joined,
		}
	}

	/// A block's corners: square where it meets a neighbour, rounded
	/// elsewhere.
	fn radius_of(&self, block: &Block, width: f32) -> iced::border::Radius {
		joined_radius(self.joined_of(block, width))
	}

	/// The corners of a trip that meet another.
	fn trip_joined(&self, index: usize, width: f32) -> layout::Joined {
		let arranged = self.arranged(width);
		match &arranged.corners {
			Some(corners) => corners[self.blocks.len() + index],
			None => self.travel[index].joined,
		}
	}

	/// Where the blocks go at `width`, worked out once for each width.
	pub(super) fn arranged(&self, width: f32) -> std::rc::Rc<Arranged> {
		let key = width.to_bits();
		if let Some((at, arranged)) = &*self.arranged.borrow()
			&& *at == key
			&& arranged.slots.len() == self.blocks.len()
		{
			return arranged.clone();
		}
		let arranged = std::rc::Rc::new(self.arrange(width));
		*self.arranged.borrow_mut() = Some((key, arranged.clone()));
		arranged
	}

	/// The minutes of the day each block covers, as they were packed.
	fn spans(&self) -> Vec<layout::Span> {
		self.blocks
			.iter()
			.map(|block| {
				let (start_min, end_min) = layout::clamp_day(block.start_min, block.end_min)
					.unwrap_or_else(|| {
						let start = block.start_min.clamp(0, DAY_MINUTES);
						(start, (start + 15).min(DAY_MINUTES))
					});
				layout::Span { start_min, end_min }
			})
			.collect()
	}

	fn arrange(&self, width: f32) -> Arranged {
		let spans = self.spans();
		let minute_height = self.hour_height / 60.0;
		let trips = self
			.travel
			.iter()
			.filter_map(|trip| Some((trip.block?, trip.drawn_span(minute_height))));
		let packed_spans = layout::spans_with_travel(&spans, trips);
		let repack = packed_spans != spans;
		let rails: Vec<_> = self.blocks.iter().map(|block| block.rail).collect();
		let has_rails = rails.contains(&true);
		let priorities: Vec<_> = if repack || has_rails {
			(0..self.blocks.len())
				.map(|index| self.priorities.get(index).copied().unwrap_or(0))
				.collect()
		} else {
			self.blocks.iter().map(|block| block.column).collect()
		};
		let offset = |overlay: &layout::Overlay, rail| {
			self.overlay_offset(overlay, rail, width, packed_spans[overlay.over].start_min)
		};
		let mut slots = if has_rails {
			layout::pack_with_rails(&packed_spans, &priorities, &rails, true, offset)
		} else if layout::any_stackable(&packed_spans) {
			layout::pack_stacked(&packed_spans, &priorities, |overlay| {
				offset(overlay, Default::default())
			})
		} else {
			Vec::new()
		};
		let stacked = slots.iter().any(|placed| placed.inset > 0.0);
		if !stacked && !has_rails {
			let packed = if repack {
				layout::pack_prioritized(&packed_spans, &priorities)
			} else {
				self.blocks.iter().map(Block::slot).collect()
			};
			slots = packed.into_iter().map(layout::Stacked::beside).collect();
		}

		let mut order: Vec<_> = (0..self.blocks.len()).collect();
		if stacked {
			order.sort_by_key(|&index| packed_spans[index].start_min);
		}
		let mut pieces = Vec::with_capacity(self.blocks.len() + self.travel.len());
		for index in order {
			pieces.push(GridPiece::Block(index));
			pieces.extend(
				self.travel
					.iter()
					.enumerate()
					.filter_map(|(trip_index, trip)| {
						(trip.block == Some(index)).then_some(GridPiece::Travel(trip_index))
					}),
			);
		}
		pieces.extend(
			self.travel.iter().enumerate().filter_map(|(index, trip)| {
				trip.block.is_none().then_some(GridPiece::Travel(index))
			}),
		);
		let corners = (!self.travel.is_empty() || stacked || has_rails)
			.then(|| self.joins(&spans, &slots, width));
		let layers = self.paint_layers(&pieces, &slots, width);
		Arranged {
			slots,
			pieces,
			layers,
			corners,
		}
	}

	/// The GPU batches all text after the shapes in a layer. Put each piece
	/// above earlier pieces it covers so their text stays behind its fill.
	fn paint_layers(
		&self,
		pieces: &[GridPiece],
		slots: &[layout::Stacked],
		width: f32,
	) -> Vec<Vec<GridPiece>> {
		let mut layers = vec![Vec::new()];
		let mut covered: Vec<(Rectangle, usize)> = Vec::new();
		for &piece in pieces {
			let bounds = match piece {
				GridPiece::Block(index) => {
					let block = &self.blocks[index];
					let placed = slots[index];
					self.place(placed, width, block.start_min, block.end_min)
				}
				GridPiece::Travel(index) => {
					let trip = &self.travel[index];
					self.trip_rect(trip, self.trip_slot(trip, slots), width)
				}
			};
			let layer = covered
				.iter()
				.filter(|(other, _)| bounds.intersects(other))
				.map(|(_, layer)| layer + 1)
				.max()
				.unwrap_or(0);
			if layer == layers.len() {
				layers.push(Vec::new());
			}
			layers[layer].push(piece);
			covered.push((bounds, layer));
		}
		layers
	}

	/// How far right of the left edge of the event underneath one drawn over
	/// its end has to start, so it hides none of the title above it and none
	/// of the time or icons beside it. `None` when that leaves it too narrow,
	/// or covers the title or the buttons down the right of the one
	/// underneath, so the two go side by side instead.
	fn overlay_offset(
		&self,
		overlay: &layout::Overlay,
		rail: layout::RailSpace,
		width: f32,
		over_start: i32,
	) -> Option<f32> {
		let under = &self.blocks[overlay.under];
		let over = &self.blocks[overlay.over];
		let bounds = self.place(
			layout::Stacked {
				slot: overlay.under_slot,
				inset: overlay.under_inset,
				rail,
			},
			width,
			under.start_min,
			under.end_min,
		);
		let label = label_bounds(under, bounds);
		if label.height < MIN_LABEL_HEIGHT {
			return None;
		}
		let size = self.title_size();
		let text = label_layout_with(label, &under.title, &under.when, size, false);
		let (_, last) = text.title.last()?;
		let top = self.y_of(over_start.clamp(0, DAY_MINUTES));
		let shown = (last.y + line_height(size))
			.max(bounds.y + timeline_actions::HEIGHT + timeline_actions::INSET);
		if top < shown + STACK_CLEARANCE {
			return None;
		}
		let when_line = line_height(size - 1.0);
		let times = text
			.times
			.iter()
			.filter(|(_, at)| at.y + when_line > top)
			.map(|(line, at)| at.x + text_width_of(line, size - 1.0));
		let icons = mark_slots(
			label,
			text.bottom,
			self.compact,
			marks(under.note.is_some(), under.location.is_some()),
		)
		.into_iter()
		.filter(|(_, icon)| icon.y + icon.height > top)
		.map(|(_, icon)| icon.x + icon.width);
		let offset = times
			.chain(icons)
			.reduce(f32::max)
			.map_or(STACK_PEEK, |right| right - bounds.x + STACK_TEXT_GAP);
		let column = self.place(
			layout::Stacked {
				rail,
				..layout::Stacked::beside(overlay.over_slot)
			},
			width,
			over.start_min,
			over.end_min,
		);
		let kept = column.width - overlay.under_inset - offset;
		(kept >= column.width * STACK_MIN_SHARE).then_some(offset)
	}

	/// The corners of the blocks at `slots`, then of the trips, that meet
	/// another. Corners an event stepped in no longer reaches stay round.
	fn joins(
		&self,
		spans: &[layout::Span],
		slots: &[layout::Stacked],
		width: f32,
	) -> Vec<layout::Joined> {
		let minute_height = self.hour_height / 60.0;
		let stacked = slots.iter().any(|placed| placed.inset > 0.0);
		let block_slots: Vec<_> = slots.iter().map(|placed| placed.slot).collect();
		let trips: Vec<_> = self
			.travel
			.iter()
			.map(|trip| self.trip_slot(trip, slots))
			.collect();
		let trip_slots: Vec<_> = trips.iter().map(|placed| placed.slot).collect();
		let (all_spans, all_slots) = joined_pieces(
			spans,
			&block_slots,
			&self.travel,
			&trip_slots,
			minute_height,
		);
		let has_rails = slots.iter().any(|placed| placed.rail.has_rails());
		let mut joined = layout::joined_corners(&all_spans, &all_slots);
		if !stacked && !has_rails {
			return joined;
		}
		let reach: Vec<_> = self
			.blocks
			.iter()
			.zip(slots)
			.map(|(block, placed)| self.place(*placed, width, block.start_min, block.end_min))
			.chain(
				self.travel
					.iter()
					.zip(&trips)
					.map(|(trip, placed)| self.trip_rect(trip, *placed, width)),
			)
			.map(|rect| (rect.x, rect.x + rect.width))
			.collect();
		if has_rails {
			return layout::joined_reaches(&all_spans, &reach);
		}
		layout::trim_joins(&all_spans, &reach, &mut joined);
		joined
	}

	/// Where a block in `slot`, stepped `inset` in, sits between two times.
	fn place(
		&self,
		placed: layout::Stacked,
		width: f32,
		start_min: i32,
		end_min: i32,
	) -> Rectangle {
		let start_min = start_min.clamp(0, DAY_MINUTES);
		let end_min = end_min.clamp(0, DAY_MINUTES);
		let minute_height = self.hour_height / 60.0;
		let (left, block_width) = placed.horizontal((width - self.gutter).max(40.0));
		Rectangle {
			x: self.gutter + left,
			y: start_min as f32 * minute_height,
			width: block_width.max(if placed.rail.has_rails() { 0.0 } else { 8.0 }),
			height: ((end_min - start_min) as f32 * minute_height).max(16.0),
		}
	}

	/// The rectangle a block occupies for a given pair of times, so the drag
	/// preview can be drawn at times the block does not hold yet.
	pub(super) fn rect_for(
		&self,
		block: &Block,
		width: f32,
		start_min: i32,
		end_min: i32,
	) -> Rectangle {
		let placed = self
			.index_of(block)
			.filter(|_| self.blocks.iter().any(|block| block.rail))
			.map_or_else(
				|| layout::Stacked::beside(block.slot()),
				|index| self.arranged(width).slots[index],
			);
		self.place(placed, width, start_min, end_min)
	}
}

/// The text size inside an alarm's pill.
pub(super) const ALARM_PILL_TEXT: f32 = 10.0;
/// How strongly a picked timetable tints its open hours.
const TIMETABLE_TINT: f32 = 0.11;
pub(super) const ALARM_PILL_HEIGHT: f32 = 16.0;
/// The gap between an alarm's pill and the right edge of the grid, which keeps
/// it clear of the scrollbar.
pub(super) const ALARM_PILL_MARGIN: f32 = 10.0;

/// A rounded label with white text on a solid color.
pub(super) fn draw_pill(frame: &mut Frame, bounds: Rectangle, label: &str, color: Color) {
	frame.fill(
		&Path::rounded_rectangle(bounds.position(), bounds.size(), 4.0.into()),
		color,
	);
	fill_glyphs(
		frame,
		Text {
			content: label.to_owned(),
			position: Point::new(bounds.center_x(), bounds.center_y()),
			color: Color::WHITE,
			size: Pixels(ALARM_PILL_TEXT),
			align_x: iced::alignment::Horizontal::Center.into(),
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		},
	);
}

/// Compact controls share the top-right edge. Tight columns keep only the menu.
pub(super) fn timeline_controls(
	kind: ActionKind,
	bounds: Rectangle,
) -> (Rectangle, Rectangle, Rectangle) {
	let room = kind.controls_width(bounds.width);
	let height =
		timeline_actions::HEIGHT.min((bounds.height - 2.0 * timeline_actions::INSET).max(0.0));
	let menu_width = timeline_actions::MENU_WIDTH.min((bounds.width - 4.0).max(0.0));
	let more = Rectangle {
		x: bounds.x + bounds.width - menu_width - timeline_actions::INSET,
		y: bounds.y + timeline_actions::INSET,
		width: menu_width,
		height,
	};
	let primary_width = if kind.show_primary(bounds.width) {
		kind.primary_width()
	} else {
		0.0
	};
	let primary = Rectangle {
		x: more.x - primary_width,
		width: primary_width,
		..more
	};
	let label = Rectangle {
		width: (bounds.width - room).max(0.0),
		..bounds
	};
	(label, primary, more)
}

/// A block menu's rows sit inside a little padding, like the webview's.
const MENU_PADDING: f32 = 3.0;
const MENU_ROW: f32 = 28.0;
const MENU_RADIUS: f32 = crate::ui::controls::RADIUS_ROW;
const MENU_ROW_RADIUS: f32 = crate::ui::controls::RADIUS_SMALL;

pub(super) fn menu_row(bounds: Rectangle, index: usize) -> Rectangle {
	Rectangle {
		x: bounds.x + MENU_PADDING,
		y: bounds.y + MENU_PADDING + index as f32 * MENU_ROW,
		width: (bounds.width - 2.0 * MENU_PADDING).max(0.0),
		height: MENU_ROW,
	}
}

/// Draws a block's menu as one card, a raised panel with its rows inside,
/// and the selected row picked out without an outline of its own.
fn draw_action_menu(
	frame: &mut Frame,
	theme: &Theme,
	bounds: Rectangle,
	labels: &[&str],
	selected: usize,
	kind: ActionKind,
	trigger: Rectangle,
) {
	let palette = theme.extended_palette();
	let bounds = snap(bounds);
	let card = crate::ui::controls::card_color(theme);
	let edge = crate::ui::controls::edge_color(theme);
	let right = bounds.x + bounds.width;
	let bottom = bounds.y + bounds.height;
	let aligned = right == trigger.x + trigger.width && bounds.x <= trigger.x;
	let joins_below = aligned && bounds.y == trigger.y + trigger.height - 1.0;
	let joins_above = aligned && bottom == trigger.y + 1.0;
	let radius = iced::border::Radius {
		top_left: MENU_RADIUS,
		top_right: if joins_below { 0.0 } else { MENU_RADIUS },
		bottom_left: MENU_RADIUS,
		bottom_right: if joins_above { 0.0 } else { MENU_RADIUS },
	};
	let depth = if palette.is_dark { 2.5 } else { 1.0 };
	for (drop, alpha) in EVENT_DROPS {
		frame.fill(
			&Path::rounded_rectangle(Point::new(bounds.x, bounds.y + drop), bounds.size(), radius),
			Color::BLACK.scale_alpha(alpha * depth * 0.55),
		);
	}
	frame.fill(
		&Path::rounded_rectangle(bounds.position(), bounds.size(), radius),
		card.color,
	);
	frame.stroke(
		&inner_outline(bounds, radius, 1.0),
		Stroke {
			style: Style::Solid(edge),
			width: 1.0,
			..Stroke::default()
		},
	);
	if joins_below || joins_above {
		// Cover the shared horizontal edge while leaving the tray's side
		// border and the split button's divider visible.
		frame.fill_rectangle(
			Point::new(
				trigger.x + 1.0,
				if joins_below { bounds.y } else { bottom - 1.0 },
			),
			Size::new((trigger.width - 2.0).max(0.0), 1.0),
			card.color,
		);
	}
	let selection = palette.background.weaker;
	for (index, &label) in labels.iter().enumerate() {
		let row = menu_row(bounds, index);
		let ink = if index == selected {
			frame.fill(
				&Path::rounded_rectangle(row.position(), row.size(), MENU_ROW_RADIUS.into()),
				selection.color,
			);
			selection.text
		} else {
			card.text
		};
		let mut left = row.x + MENU_LABEL_INSET;
		let glyph = match label {
			"Edit" => Some(timeline_actions::EDIT_PATH),
			_ if kind.shows_check() && kind.primary() == Some(label) => {
				Some(timeline_actions::CHECK_PATH)
			}
			_ => None,
		};
		if let Some(path) = glyph {
			draw_action_glyph(frame, path, left, row.center_y(), ink);
			left += timeline_actions::GLYPH_SIZE + timeline_actions::GLYPH_GAP;
		}
		let room = (row.x + row.width - MENU_LABEL_INSET - left).max(0.0);
		fill_glyphs(
			frame,
			Text {
				content: fit_line(label, MENU_TEXT, room),
				position: Point::new(left, row.center_y()),
				color: ink,
				size: Pixels(MENU_TEXT),
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Center,
				max_width: room,
				..Text::default()
			},
		);
	}
}

const MENU_TEXT: f32 = 12.0;
const MENU_LABEL_INSET: f32 = 8.0;

/// A stroke of `width` drawn wholly inside `bounds`, so outlining a block
/// leaves its size and edges where they are.
fn inner_outline(bounds: Rectangle, radius: iced::border::Radius, width: f32) -> Path {
	let half = width / 2.0;
	let inset = |corner: f32| (corner - half).max(0.0);
	Path::rounded_rectangle(
		Point::new(bounds.x + half, bounds.y + half),
		Size::new(
			(bounds.width - width).max(0.0),
			(bounds.height - width).max(0.0),
		),
		iced::border::Radius {
			top_left: inset(radius.top_left),
			top_right: inset(radius.top_right),
			bottom_right: inset(radius.bottom_right),
			bottom_left: inset(radius.bottom_left),
		},
	)
}

/// One of the buttons drawn on a block.
/// Draws a block's controls as one split button, like the webview's: the
/// primary action, when there's room for it, joined to the menu by a single
/// divider, all under one outline.
fn draw_controls(
	frame: &mut Frame,
	theme: &Theme,
	kind: ActionKind,
	primary: Rectangle,
	more: Rectangle,
) {
	let (primary, more) = (snap(primary), snap(more));
	if more.width <= 0.0 || more.height <= 0.0 {
		return;
	}
	let joined = primary.width > 0.0;
	let whole = if joined {
		Rectangle {
			width: more.x + more.width - primary.x,
			..primary
		}
	} else {
		more
	};
	let radius = iced::border::Radius::from(BLOCK_ACTION_RADIUS);
	let card = crate::ui::controls::card_color(theme);
	let edge = crate::ui::controls::edge_color(theme);
	frame.fill(
		&Path::rounded_rectangle(whole.position(), whole.size(), radius),
		card.color,
	);
	let line = Stroke {
		style: Style::Solid(edge),
		width: 1.0,
		..Stroke::default()
	};
	if joined {
		draw_primary_action(frame, primary, kind, card.text);
		frame.stroke(
			&Path::line(
				Point::new(more.x + 0.5, more.y),
				Point::new(more.x + 0.5, more.y + more.height),
			),
			line,
		);
	}
	draw_caret(frame, more, card.text);
	frame.stroke(&inner_outline(whole, radius, 1.0), line);
}

fn draw_primary_action(frame: &mut Frame, rect: Rectangle, kind: ActionKind, ink: Color) {
	use timeline_actions::{CHECK_PATH, GLYPH_GAP, GLYPH_SIZE, TEXT_SIZE};

	let size = TEXT_SIZE.min(rect.height);
	let lead = if kind.shows_check() && rect.height >= GLYPH_SIZE {
		GLYPH_SIZE + GLYPH_GAP
	} else {
		0.0
	};
	let label = kind.primary().unwrap_or_default();
	let font = iced::Font {
		weight: iced::font::Weight::Medium,
		..iced::Font::DEFAULT
	};
	let width = lead + text_width_in(label, size, font);
	let x = rect.center_x() - width / 2.0;
	let y = rect.center_y();
	if lead > 0.0 {
		draw_action_glyph(frame, CHECK_PATH, x, y, ink);
	}
	fill_glyphs(
		frame,
		Text {
			content: label.to_owned(),
			position: Point::new(x + lead, y),
			color: ink,
			size: Pixels(size),
			font,
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		},
	);
}

fn draw_action_glyph(frame: &mut Frame, path: &str, x: f32, center_y: f32, ink: Color) {
	let size = timeline_actions::GLYPH_SIZE;
	stroke_icon(
		frame,
		path,
		Rectangle::new(Point::new(x, center_y - size / 2.0), Size::new(size, size)),
		ink,
		3.0,
	);
}

/// Rounds a control's edges to whole pixels so its hairlines stay crisp.
fn snap(rect: Rectangle) -> Rectangle {
	let (x, y) = (rect.x.round(), rect.y.round());
	Rectangle {
		x,
		y,
		width: ((rect.x + rect.width).round() - x).max(0.0),
		height: ((rect.y + rect.height).round() - y).max(0.0),
	}
}

/// The corners `part` rounds as one half of a block's split button: the
/// primary keeps its left corners and the menu its right ones.
fn control_radius(primary: Rectangle, more: Rectangle, part: Rectangle) -> iced::border::Radius {
	let round = BLOCK_ACTION_RADIUS;
	if primary.width <= 0.0 {
		return round.into();
	}
	let left = part.x <= primary.x;
	let right = part.x + part.width >= more.x + more.width;
	iced::border::Radius {
		top_left: if left { round } else { 0.0 },
		bottom_left: if left { round } else { 0.0 },
		top_right: if right { round } else { 0.0 },
		bottom_right: if right { round } else { 0.0 },
	}
}

/// A small downward chevron centred in the menu button.
fn draw_caret(frame: &mut Frame, rect: Rectangle, ink: Color) {
	let half = (rect.width.min(rect.height) * 0.16).min(3.5);
	if half < 1.5 {
		return;
	}
	let center = rect.center();
	let caret = Path::new(|path| {
		path.move_to(Point::new(center.x - half, center.y - half / 2.0));
		path.line_to(Point::new(center.x, center.y + half / 2.0));
		path.line_to(Point::new(center.x + half, center.y - half / 2.0));
	});
	frame.stroke(
		&caret,
		Stroke {
			style: Style::Solid(ink),
			width: 1.2,
			line_cap: canvas::LineCap::Round,
			line_join: canvas::LineJoin::Round,
			..Stroke::default()
		},
	);
}

/// Blends a color toward white, for the lighter shade an unconfirmed time
/// change is drawn in.
pub(super) fn lighten(color: Color) -> Color {
	const AMOUNT: f32 = 0.3;
	Color {
		r: color.r + (1.0 - color.r) * AMOUNT,
		g: color.g + (1.0 - color.g) * AMOUNT,
		b: color.b + (1.0 - color.b) * AMOUNT,
		a: color.a,
	}
}

/// Like `iced::widget::canvas`, except each geometry after the first is drawn
/// in its own renderer layer.
///
/// Under `iced_wgpu`, every `Geometry` in one layer batches all triangle meshes
/// before all text, which makes text from underlying grid blocks paint over an
/// opaque overlay block (such as the temporary draft block or a dragged event).
/// Putting overlay geometries into separate layers guarantees that underlying
/// blocks and their text finish rendering before the overlay paints on top.
pub(super) struct LayeredCanvas<P> {
	width: Length,
	height: Length,
	program: P,
	last_mouse_interaction: Option<mouse::Interaction>,
}

pub(super) fn layered_canvas<P: canvas::Program<Message, State = DrawState>>(
	program: P,
) -> LayeredCanvas<P> {
	LayeredCanvas {
		width: Length::Fixed(100.0),
		height: Length::Fixed(100.0),
		program,
		last_mouse_interaction: None,
	}
}

impl<P> LayeredCanvas<P> {
	pub(super) fn width(mut self, width: impl Into<Length>) -> Self {
		self.width = width.into();
		self
	}

	pub(super) fn height(mut self, height: impl Into<Length>) -> Self {
		self.height = height.into();
		self
	}
}

impl<P: canvas::Program<Message, State = DrawState>>
	iced::advanced::Widget<Message, Theme, iced::Renderer> for LayeredCanvas<P>
{
	fn tag(&self) -> iced::advanced::widget::tree::Tag {
		struct Tag<T>(T);
		iced::advanced::widget::tree::Tag::of::<Tag<P::State>>()
	}

	fn state(&self) -> iced::advanced::widget::tree::State {
		iced::advanced::widget::tree::State::new(P::State::default())
	}

	fn size(&self) -> Size<Length> {
		Size {
			width: self.width,
			height: self.height,
		}
	}

	fn layout(
		&mut self,
		_tree: &mut iced::advanced::widget::Tree,
		_renderer: &iced::Renderer,
		limits: &iced::advanced::layout::Limits,
	) -> iced::advanced::layout::Node {
		iced::advanced::layout::atomic(limits, self.width, self.height)
	}

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &iced::Renderer,
		_clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let bounds = layout.bounds();
		let state = tree.state.downcast_mut::<P::State>();
		let is_redraw_request = matches!(
			event,
			iced::Event::Window(iced::window::Event::RedrawRequested(_))
		);

		if let Some(action) = self.program.update(state, event, bounds, cursor) {
			let (message, redraw_request, event_status) = action.into_inner();
			shell.request_redraw_at(redraw_request);
			if let Some(message) = message {
				shell.publish(message);
			}
			if event_status == iced::event::Status::Captured {
				shell.capture_event();
			}
		}

		if shell.redraw_request() != iced::window::RedrawRequest::NextFrame {
			let mouse_interaction =
				self.mouse_interaction(tree, layout, cursor, viewport, renderer);
			if is_redraw_request {
				self.last_mouse_interaction = Some(mouse_interaction);
			} else if self
				.last_mouse_interaction
				.is_some_and(|last| last != mouse_interaction)
			{
				shell.request_redraw();
			}
		}
	}

	fn mouse_interaction(
		&self,
		tree: &iced::advanced::widget::Tree,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		_viewport: &Rectangle,
		_renderer: &iced::Renderer,
	) -> mouse::Interaction {
		let bounds = layout.bounds();
		let state = tree.state.downcast_ref::<P::State>();
		self.program.mouse_interaction(state, bounds, cursor)
	}

	fn draw(
		&self,
		tree: &iced::advanced::widget::Tree,
		renderer: &mut iced::Renderer,
		theme: &Theme,
		_style: &iced::advanced::renderer::Style,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		use iced::advanced::graphics::geometry::Renderer as _;

		let bounds = layout.bounds();
		if bounds.width < 1.0 || bounds.height < 1.0 {
			return;
		}
		let Some(clip) = bounds.intersection(viewport) else {
			return;
		};

		let state = tree.state.downcast_ref::<DrawState>();
		state.viewport.set(Some(Rectangle {
			x: clip.x - bounds.x,
			y: clip.y - bounds.y,
			width: clip.width,
			height: clip.height,
		}));
		state.scrolled.set(scroll_offset(viewport));
		let layers = self.program.draw(state, renderer, theme, bounds, cursor);
		let translation = iced::Vector::new(bounds.x, bounds.y);
		let mut layers = layers.into_iter();

		if let Some(base) = layers.next() {
			renderer.with_translation(translation, |renderer| {
				renderer.draw_geometry(base);
			});
		}
		for layer in layers {
			renderer.with_layer(clip, |renderer| {
				renderer.with_translation(translation, |renderer| {
					renderer.draw_geometry(layer);
				});
			});
		}
	}
}

impl<'a, P: canvas::Program<Message, State = DrawState> + 'a> From<LayeredCanvas<P>>
	for Element<'a, Message>
{
	fn from(canvas: LayeredCanvas<P>) -> Element<'a, Message> {
		Element::new(canvas)
	}
}

/// A block shorter than this has no room for its label.
const MIN_LABEL_HEIGHT: f32 = 14.0;
/// How far the ring around an event drawn over another reaches past its edge.
const STACK_RING: f32 = 1.5;

/// What of a block is left for its title, time and icons once its buttons
/// and checkbox have their share, before the checkbox is taken out.
fn actions_bounds(block: &Block, bounds: Rectangle) -> Rectangle {
	timeline_controls(block.action_kind(), bounds).0
}

pub(super) fn label_bounds(block: &Block, bounds: Rectangle) -> Rectangle {
	actions_bounds(block, bounds)
}

/// The area that answers a press on a block's icon: the icon and a little
/// around it.
pub(super) fn mark_target(icon: Rectangle) -> Rectangle {
	const SLACK: f32 = 2.0;
	Rectangle::new(
		Point::new(icon.x - SLACK, icon.y - SLACK),
		Size::new(icon.width + 2.0 * SLACK, icon.height + 2.0 * SLACK),
	)
}

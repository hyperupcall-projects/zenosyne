//! The trips between events: where they go and how they are drawn.

use super::*;

/// A trip drawn beside the events it joins: in a gray box just before the
/// event it leads to, or just after the day's last event for the trip home.
#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct TravelBox {
	pub(in crate::ui::calendar) leg: crate::travel::Leg,
	/// What the trip leaves and what it reaches, for its details card.
	pub(in crate::ui::calendar) between: (String, String),
	pub(in crate::ui::calendar) label: String,
	/// The minute of the day the box is fixed to: the start of the event it
	/// comes before, or the end of the event it follows.
	pub(in crate::ui::calendar) anchor_min: i32,
	/// Whether the box hangs below its anchor rather than above it.
	pub(in crate::ui::calendar) below: bool,
	/// How long the trip takes, once known, which sets the box's height.
	pub(in crate::ui::calendar) minutes: u32,
	/// The block it belongs to, so the box lines up with it however the
	/// blocks are arranged.
	pub(in crate::ui::calendar) block: Option<usize>,
	/// Where the event it belongs to sits, so the box lines up with it.
	pub(in crate::ui::calendar) column: usize,
	pub(in crate::ui::calendar) columns: usize,
	pub(in crate::ui::calendar) column_span: usize,
	/// The corners that meet an event directly above or below.
	pub(in crate::ui::calendar) joined: layout::Joined,
}

impl TravelBox {
	pub(super) fn drawn_span(&self, minute_height: f32) -> layout::Span {
		layout::travel_span(
			self.anchor_min,
			layout::drawn_trip_minutes(self.minutes, minute_height),
			self.below,
		)
	}

	/// The columns of the event it belongs to, as the packing gave them.
	pub(super) fn slot(&self) -> layout::Packed {
		layout::Packed {
			column: self.column,
			columns: self.columns,
			column_span: self.column_span,
		}
	}
}

pub(in crate::ui::calendar) use zenosyne_core::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};

impl DayCanvas {
	/// Draws a trip in the same column and at the same depth as its block.
	pub(super) fn draw_trip(&self, frame: &mut Frame, trip: &TravelBox, joined: layout::Joined) {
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
	pub(in crate::ui::calendar) fn travel_rect(&self, trip: &TravelBox, width: f32) -> Rectangle {
		let placed = self.trip_slot(trip, &self.arranged(width).slots);
		self.trip_rect(trip, placed, width)
	}

	/// Where the event a trip belongs to is arranged, and how far it is
	/// stepped in.
	pub(super) fn trip_slot(&self, trip: &TravelBox, slots: &[layout::Stacked]) -> layout::Stacked {
		trip.block
			.and_then(|index| slots.get(index))
			.copied()
			.unwrap_or_else(|| layout::Stacked::beside(trip.slot()))
	}

	/// [`DayCanvas::travel_rect`] with the event it belongs to at `slot`.
	pub(super) fn trip_rect(
		&self,
		trip: &TravelBox,
		placed: layout::Stacked,
		width: f32,
	) -> Rectangle {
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
	pub(in crate::ui::calendar) fn travel_at(
		&self,
		point: Point,
		width: f32,
	) -> Option<&TravelBox> {
		self.travel_hit(point, width)
			.map(|index| &self.travel[index])
	}

	pub(super) fn travel_hit(&self, point: Point, width: f32) -> Option<usize> {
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

	/// The corners of a trip that meet another.
	pub(super) fn trip_joined(&self, index: usize, width: f32) -> layout::Joined {
		let arranged = self.arranged(width);
		match &arranged.corners {
			Some(corners) => corners[self.blocks.len() + index],
			None => self.travel[index].joined,
		}
	}
}

/// The gray boxes for the day's trips, found from the blocks already laid out.
///
/// A trip to a task or habit planned in a time block is drawn on that block,
/// ending at the minute the task starts.
pub(in crate::ui::calendar) fn travel_boxes(
	state: &State,
	blocks: &[Block],
	day: NaiveDate,
) -> Vec<TravelBox> {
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

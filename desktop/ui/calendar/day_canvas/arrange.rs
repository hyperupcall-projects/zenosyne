//! Where the blocks and trips go at one width of the grid, and which of their corners
//! meet.

use super::*;

/// Where the blocks are drawn at one width of the grid.
///
/// The packing in [`Block`] puts overlapping events side by side. An event
/// starting late in another, though, is drawn over that one's end instead,
/// stepped in far enough that the one underneath keeps its title and time in
/// view, when that fits better. How far depends on how the words of the one
/// underneath wrap, so on the width.
#[derive(Debug)]
pub(in crate::ui::calendar) struct Arranged {
	/// Each block's columns, and how far in from their left it starts.
	pub(super) slots: Vec<layout::Stacked>,
	/// The pieces in the order they are drawn, bottom first.
	pub(super) pieces: Vec<GridPiece>,
	/// Overlapping pieces paint in separate renderer layers.
	pub(super) layers: Vec<Vec<GridPiece>>,
	/// The corners of the blocks, then the trips, after repacking.
	pub(super) corners: Option<Vec<layout::Joined>>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum GridPiece {
	Block(usize),
	Travel(usize),
}

impl Arranged {
	/// Whether anything is drawn over another.
	#[cfg(test)]
	pub(in crate::ui::calendar) fn stacked(&self) -> bool {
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

impl DayCanvas {
	/// Where a block is drawn: as arranged when it is one of the day's, or
	/// in the columns it carries when it is a preview.
	pub(in crate::ui::calendar) fn block_rect(&self, block: &Block, width: f32) -> Rectangle {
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
	pub(super) fn joined_of(&self, block: &Block, width: f32) -> layout::Joined {
		let arranged = self.arranged(width);
		match (self.index_of(block), &arranged.corners) {
			(Some(index), Some(corners)) => corners[index],
			_ => block.joined,
		}
	}

	/// A block's corners: square where it meets a neighbour, rounded
	/// elsewhere.
	pub(super) fn radius_of(&self, block: &Block, width: f32) -> iced::border::Radius {
		joined_radius(self.joined_of(block, width))
	}

	/// Where the blocks go at `width`, worked out once for each width.
	pub(in crate::ui::calendar) fn arranged(&self, width: f32) -> std::rc::Rc<Arranged> {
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
	pub(super) fn spans(&self) -> Vec<layout::Span> {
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

	pub(super) fn arrange(&self, width: f32) -> Arranged {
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
	pub(super) fn joins(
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
	pub(in crate::ui::calendar) fn rect_for(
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

/// Its corners: square where they are joined, rounded elsewhere.
pub(super) fn joined_radius(joined: layout::Joined) -> iced::border::Radius {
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
pub(in crate::ui::calendar) fn join_corners(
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

/// Only corner changes require retracing the stationary blocks during a drag.
pub(in crate::ui::calendar) fn corners_key(corners: &[layout::Joined]) -> u64 {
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

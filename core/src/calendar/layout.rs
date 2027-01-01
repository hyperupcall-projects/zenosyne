//! How timed events share a column, the way Google Calendar's day view does.
//!
//! Overlapping events are packed into columns left to right. Each cluster of
//! events that touch each other shares the same column count, so a pair of
//! overlapping meetings each take half the width, matching the web UI. An event
//! then widens into any columns to its right that are free for its whole time.

mod rails;
pub use rails::{RAIL_LABEL_TOP, RailSpace, long_event_rail, pack_with_rails, rail_label_count};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
	pub start_min: i32,
	pub end_min: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packed {
	pub column: usize,
	pub columns: usize,
	/// How many columns wide the event is drawn, starting at `column`.
	pub column_span: usize,
}

const WIDEN_MIN_MINUTES: i32 = 30;

/// Assigns columns to timed events.
///
/// `spans` is parallel to the caller's event list; the returned vec is in the
/// same order. Zero-length or inverted spans still get a slot so a malformed
/// event does not vanish from the grid.
pub fn pack(spans: &[Span]) -> Vec<Packed> {
	let n = spans.len();
	if n == 0 {
		return Vec::new();
	}

	let mut order: Vec<usize> = (0..n).collect();
	order.sort_by_key(|&index| (spans[index].start_min, spans[index].end_min));

	let mut column = vec![0usize; n];
	let mut column_end: Vec<i32> = Vec::new();

	for &index in &order {
		let span = normalized(spans[index]);
		let chosen = column_end
			.iter()
			.position(|&end| end <= span.start_min)
			.unwrap_or_else(|| {
				column_end.push(span.start_min);
				column_end.len() - 1
			});

		column[index] = chosen;
		column_end[chosen] = span.end_min;
	}

	// Connected clusters share a column count, so a later non-overlapping
	// event does not force earlier ones to stay skinny.
	let mut columns = vec![1usize; n];
	let mut cluster = Vec::new();
	let mut cluster_end = i32::MIN;

	for &index in &order {
		let span = normalized(spans[index]);
		if cluster.is_empty() || span.start_min < cluster_end {
			cluster.push(index);
			cluster_end = cluster_end.max(span.end_min);
		} else {
			apply_cluster(&cluster, &column, &mut columns);
			cluster.clear();
			cluster.push(index);
			cluster_end = span.end_min;
		}
	}
	apply_cluster(&cluster, &column, &mut columns);

	let mut packed: Vec<_> = (0..n)
		.map(|index| Packed {
			column: column[index],
			columns: columns[index].max(1),
			column_span: 1,
		})
		.collect();
	let normalized_spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	widen_into_free_columns(&normalized_spans, &mut packed);
	packed
}

/// Packs overlaps with lower priorities always to the left of higher ones.
/// Unlike sorting by start time, this also handles a leftmost source starting
/// later than an event it overlaps. Equal-priority events reuse free columns.
/// Each disconnected cluster starts at column zero and gets its own width.
pub fn pack_prioritized(spans: &[Span], priorities: &[usize]) -> Vec<Packed> {
	assert_eq!(spans.len(), priorities.len());
	if priorities.windows(2).all(|pair| pair[0] == pair[1]) {
		return pack(spans);
	}
	let spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	let mut order: Vec<_> = (0..spans.len()).collect();
	order.sort_by_key(|&index| (spans[index].start_min, spans[index].end_min));
	pack_with(&spans, priorities, &order, &|_, _| false)
}

/// The most two events can overlap, in minutes, and still be drawn one over
/// the other rather than side by side.
pub const STACK_MAX_OVERLAP: i32 = 30;

/// Where [`pack_stacked`] puts an event: its columns, and how far its left
/// edge is pushed in from the left of its column, in pixels, so that the
/// events it is drawn over still show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stacked {
	pub slot: Packed,
	pub inset: f32,
	pub rail: RailSpace,
}

impl Stacked {
	pub fn beside(slot: Packed) -> Self {
		Self {
			slot,
			inset: 0.0,
			rail: RailSpace::default(),
		}
	}

	/// Left edge and width in pixels, including the gap between pieces.
	pub fn horizontal(self, width: f32) -> (f32, f32) {
		let lane = self.rail.lane_width(width);
		let (left, span) = self.rail.fractions(self.slot);
		let gap = crate::theme::EVENT_GAP;
		(
			left.0 * width + left.1 * lane + gap / 2.0 + self.inset,
			span.0 * width + span.1 * lane - gap - self.inset,
		)
	}
}

/// One event about to be drawn over the lower part of another in its column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlay {
	/// The event that starts first, underneath.
	pub under: usize,
	pub under_slot: Packed,
	/// How far the one underneath is already pushed in.
	pub under_inset: f32,
	/// The event that starts later, on top.
	pub over: usize,
	pub over_slot: Packed,
}

/// Whether `over` may be drawn over the end of `under`: it starts later, and
/// they share no more than [`STACK_MAX_OVERLAP`] minutes.
fn can_stack(spans: &[Span], under: usize, over: usize) -> bool {
	let (under, over) = (spans[under], spans[over]);
	let shared = under.end_min.min(over.end_min) - under.start_min.max(over.start_min);
	over.start_min > under.start_min && shared > 0 && shared <= STACK_MAX_OVERLAP
}

/// Whether any two events could be packed differently by [`pack_stacked`]
/// than by [`pack_prioritized`].
pub fn any_stackable(spans: &[Span]) -> bool {
	let spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	(0..spans.len()).any(|under| (0..spans.len()).any(|over| can_stack(&spans, under, over)))
}

/// Packs like [`pack_prioritized`], except that an event starting late in
/// another, sharing no more than [`STACK_MAX_OVERLAP`] minutes with it, may be
/// drawn over that one's end in the same column instead of beside it. A free
/// column is still used first, so stacking only saves a column.
///
/// `offset` is asked about each pair drawn that way, and says how far right
/// of the left edge of the one underneath the one on top has to start, so
/// what shows of the one underneath stays readable. `None` means the one on
/// top would hide too much of it, and they go side by side after all.
pub fn pack_stacked(
	spans: &[Span],
	priorities: &[usize],
	mut offset: impl FnMut(&Overlay) -> Option<f32>,
) -> Vec<Stacked> {
	assert_eq!(spans.len(), priorities.len());
	let spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	let mut order: Vec<_> = (0..spans.len()).collect();
	order.sort_by_key(|&index| (spans[index].start_min, spans[index].end_min));
	let mut refused = std::collections::HashSet::new();
	loop {
		let stacks = |under: usize, over: usize| {
			can_stack(&spans, under, over) && !refused.contains(&(under, over))
		};
		let packed = pack_with(&spans, priorities, &order, &stacks);
		let mut insets = vec![0.0f32; spans.len()];
		let mut refusals = Vec::new();
		// Each is placed after everything it might sit on.
		for &over in &order {
			for &under in &order {
				if packed[under].column != packed[over].column || !stacks(under, over) {
					continue;
				}
				let overlay = Overlay {
					under,
					under_slot: packed[under],
					under_inset: insets[under],
					over,
					over_slot: packed[over],
				};
				match offset(&overlay) {
					Some(offset) => insets[over] = insets[over].max(insets[under] + offset),
					None => refusals.push((under, over)),
				}
			}
		}
		if refusals.is_empty() {
			return packed
				.into_iter()
				.zip(insets)
				.map(|(slot, inset)| Stacked {
					inset,
					..Stacked::beside(slot)
				})
				.collect();
		}
		// Every round refuses at least one more pair, so this ends.
		refused.extend(refusals);
	}
}

/// [`pack_prioritized`]'s packing, where a pair `stacks` allows may share a
/// column. `order` is every index by start, and `spans` are normalized.
fn pack_with(
	spans: &[Span],
	priorities: &[usize],
	order: &[usize],
	stacks: &impl Fn(usize, usize) -> bool,
) -> Vec<Packed> {
	let overlaps = |a: usize, b: usize| {
		spans[a].start_min < spans[b].end_min && spans[b].start_min < spans[a].end_min
	};
	let conflicts = |a: usize, b: usize| overlaps(a, b) && !stacks(a, b) && !stacks(b, a);
	let mut result = vec![
		Packed {
			column: 0,
			columns: 1,
			column_span: 1
		};
		spans.len()
	];
	let mut begin = 0;
	while begin < order.len() {
		let mut end = begin + 1;
		let mut cluster_end = spans[order[begin]].end_min;
		while end < order.len() && spans[order[end]].start_min < cluster_end {
			cluster_end = cluster_end.max(spans[order[end]].end_min);
			end += 1;
		}
		let mut cluster = order[begin..end].to_vec();
		cluster.sort_by_key(|&index| {
			(
				priorities[index],
				spans[index].start_min,
				spans[index].end_min,
			)
		});
		for (position, &index) in cluster.iter().enumerate() {
			let earlier = &cluster[..position];
			let first = earlier
				.iter()
				.copied()
				.filter(|&other| priorities[other] < priorities[index] && conflicts(other, index))
				.map(|other| result[other].column + 1)
				.max()
				.unwrap_or(0);
			let used = earlier
				.iter()
				.map(|&other| result[other].column + 1)
				.max()
				.unwrap_or(0);
			let holds = |column: usize, clash: &dyn Fn(usize) -> bool| {
				earlier
					.iter()
					.any(|&other| result[other].column == column && clash(other))
			};
			// A column of its own first, then one it can be drawn over.
			let column = (first..used)
				.find(|&column| !holds(column, &|other| overlaps(other, index)))
				.or_else(|| {
					(first..used).find(|&column| !holds(column, &|other| conflicts(other, index)))
				})
				.unwrap_or(used.max(first));
			result[index].column = column;
		}
		let columns = cluster
			.iter()
			.map(|&index| result[index].column + 1)
			.max()
			.unwrap_or(1);
		for &index in &cluster {
			result[index].columns = columns;
		}
		begin = end;
	}
	widen_into_free_columns(spans, &mut result);
	result
}

/// Stretches each event right, up to the nearest column holding an event it
/// overlaps. Left edges stay put, so source order is unaffected. Short events
/// are drawn taller than they last, so they count as lasting at least
/// `WIDEN_MIN_MINUTES` here, which stops a neighbour widening over them.
fn widen_into_free_columns(spans: &[Span], packed: &mut [Packed]) {
	let placed = packed.to_vec();
	let drawn_end = |span: &Span| span.end_min.max(span.start_min + WIDEN_MIN_MINUTES);
	for (index, slot) in packed.iter_mut().enumerate() {
		let limit = spans
			.iter()
			.zip(&placed)
			.filter(|(other, other_slot)| {
				other_slot.column > slot.column
					&& other.start_min < drawn_end(&spans[index])
					&& spans[index].start_min < drawn_end(other)
			})
			.map(|(_, other_slot)| other_slot.column)
			.min()
			.unwrap_or(slot.columns);
		slot.column_span = limit - slot.column;
	}
}

fn apply_cluster(cluster: &[usize], column: &[usize], columns: &mut [usize]) {
	let width = cluster
		.iter()
		.map(|&index| column[index] + 1)
		.max()
		.unwrap_or(1);
	for &index in cluster {
		columns[index] = width;
	}
}

fn normalized(span: Span) -> Span {
	if span.end_min <= span.start_min {
		Span {
			start_min: span.start_min,
			end_min: span.start_min + 15,
		}
	} else {
		span
	}
}

/// Which corners of a placed event meet the edge of another one, directly
/// above or below it. Those corners are drawn square, so back-to-back events
/// read as one continuous strip rather than two pinched-in rounded boxes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joined {
	pub top_left: bool,
	pub top_right: bool,
	pub bottom_right: bool,
	pub bottom_left: bool,
}

impl Joined {
	/// Each corner's radius: square where it is joined, `radius` elsewhere,
	/// as top left, top right, bottom right, bottom left.
	pub fn radii(self, radius: f32) -> [f32; 4] {
		let corner = |joined: bool| if joined { 0.0 } else { radius };
		[
			corner(self.top_left),
			corner(self.top_right),
			corner(self.bottom_right),
			corner(self.bottom_left),
		]
	}
}

/// Finds the corners where pieces on the grid touch: one ends at the minute
/// the other starts, and the other's columns reach under (or over) that
/// corner. Pieces that overlap, like a trip box drawn over the end of the
/// event before it, are not joined.
/// `spans` and `packed` are parallel, as `pack` takes and returns them.
pub fn joined_corners(spans: &[Span], packed: &[Packed]) -> Vec<Joined> {
	assert_eq!(spans.len(), packed.len());
	// A slot's left and right edges as fractions of the grid, `column /
	// columns`, kept as numerator and denominator so they compare exactly.
	let edges = |slot: &Packed| {
		let columns = slot.columns.max(1);
		(
			(slot.column, columns),
			(slot.column + slot.column_span.max(1), columns),
		)
	};
	let at_or_before = |(a, b): (usize, usize), (c, d): (usize, usize)| a * d <= c * b;
	let before = |(a, b): (usize, usize), (c, d): (usize, usize)| a * d < c * b;
	// Whether `other` covers the point `x`, counting its left edge but not
	// its right one, or its right edge but not its left one.
	let covers_left = |other: &Packed, x| {
		let (left, right) = edges(other);
		at_or_before(left, x) && before(x, right)
	};
	let covers_right = |other: &Packed, x| {
		let (left, right) = edges(other);
		before(left, x) && at_or_before(x, right)
	};

	spans
		.iter()
		.zip(packed)
		.enumerate()
		.map(|(index, (span, slot))| {
			let mut joined = Joined::default();
			if span.end_min <= span.start_min {
				return joined;
			}
			let (left, right) = edges(slot);
			for (other_index, (other, other_slot)) in spans.iter().zip(packed).enumerate() {
				if other_index == index || other.end_min <= other.start_min {
					continue;
				}
				if other.end_min == span.start_min {
					joined.top_left |= covers_left(other_slot, left);
					joined.top_right |= covers_right(other_slot, right);
				}
				if other.start_min == span.end_min {
					joined.bottom_left |= covers_left(other_slot, left);
					joined.bottom_right |= covers_right(other_slot, right);
				}
			}
			joined
		})
		.collect()
}

/// The touching corners of pieces with unequal column widths (rail layout).
pub fn joined_reaches(spans: &[Span], reach: &[(f32, f32)]) -> Vec<Joined> {
	let mut joined: Vec<_> = spans
		.iter()
		.map(|span| {
			let visible = span.start_min < span.end_min;
			Joined {
				top_left: visible,
				top_right: visible,
				bottom_left: visible,
				bottom_right: visible,
			}
		})
		.collect();
	trim_joins(spans, reach, &mut joined);
	joined
}

/// Keeps only the corners [`joined_corners`] joined that a neighbour still
/// reaches once events are stepped in. `reach` is each piece's left and right
/// edge as drawn, parallel to `spans` and `joined`.
pub fn trim_joins(spans: &[Span], reach: &[(f32, f32)], joined: &mut [Joined]) {
	const SLACK: f32 = 0.5;
	let reaches = |other: usize, x: f32| {
		let (left, right) = reach[other];
		left <= x + SLACK && x <= right + SLACK
	};
	for index in 0..joined.len() {
		let span = spans[index];
		let (left, right) = reach[index];
		let meets = |x: f32, above: bool| {
			(0..spans.len()).any(|other| {
				let touching = if above {
					spans[other].end_min == span.start_min
				} else {
					spans[other].start_min == span.end_min
				};
				other != index
					&& spans[other].start_min < spans[other].end_min
					&& touching
					&& reaches(other, x)
			})
		};
		let corners = &mut joined[index];
		corners.top_left &= meets(left, true);
		corners.top_right &= meets(right, true);
		corners.bottom_left &= meets(left, false);
		corners.bottom_right &= meets(right, false);
	}
}

/// How many minutes a trip's box covers on a grid where a minute is
/// `minute_height` pixels tall. That is its time, unless the box is drawn
/// taller than that so its corners show (or, with no time yet, so its words
/// do). Joining by what is drawn means a short trip's box that runs over the
/// event before it isn't squared against it, as the grid's gestures see it.
pub fn drawn_trip_minutes(minutes: u32, minute_height: f32) -> u32 {
	use crate::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};
	let shortest = if minutes == 0 {
		TRAVEL_LABEL_HEIGHT
	} else {
		TRAVEL_MIN_HEIGHT
	};
	// Allow for rounding, so a box exactly a whole number of minutes tall
	// isn't counted a minute longer.
	let drawn = (shortest / minute_height.max(f32::EPSILON) - 1e-3).ceil();
	minutes.max(drawn.max(0.0) as u32)
}

/// The minutes a trip's box covers: ending at its anchor, or starting there
/// when it hangs below. A trip with no time yet is still drawn, so it counts
/// as lasting a minute.
pub fn travel_span(anchor_min: i32, minutes: u32, below: bool) -> Span {
	let minutes = minutes.max(1) as i32;
	if below {
		Span {
			start_min: anchor_min,
			end_min: anchor_min + minutes,
		}
	} else {
		Span {
			start_min: anchor_min - minutes,
			end_min: anchor_min,
		}
	}
}

/// Expands each event's packing span to cover its attached trips. Callers
/// keep the original spans for drawing the individual pieces.
pub fn spans_with_travel(
	events: &[Span],
	trips: impl IntoIterator<Item = (usize, Span)>,
) -> Vec<Span> {
	let mut spans = events.to_vec();
	for (event, trip) in trips {
		spans[event].start_min = spans[event].start_min.min(trip.start_min.max(0));
		spans[event].end_min = spans[event].end_min.max(trip.end_min.min(24 * 60));
	}
	spans
}

/// Minutes from midnight, clamped to a single day so the grid never draws
/// off either end.
pub fn clamp_day(start_min: i32, end_min: i32) -> Option<(i32, i32)> {
	let start = start_min.clamp(0, 24 * 60);
	let end = end_min.clamp(0, 24 * 60);

	if end <= 0 || start >= 24 * 60 || end <= start {
		None
	} else {
		Some((start, end))
	}
}

#[cfg(test)]
mod tests;

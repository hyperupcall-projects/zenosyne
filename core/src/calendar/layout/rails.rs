//! Narrow left-hand lanes for long timed events, separate from normal columns.

use chrono::{DateTime, Duration, Local};

use super::{
	Overlay, Packed, Span, Stacked, any_stackable, normalized, pack, pack_prioritized, pack_stacked,
};
use crate::calendar::{Event, deadline};

/// A strictly longer-than-24-hour event gets a rail only on planning days
/// where it takes up at least four elapsed hours. Use actual day boundaries
/// so a custom day start and daylight saving both count correctly.
pub fn long_event_rail(
	event: &Event,
	day: (DateTime<Local>, DateTime<Local>),
	time_block: bool,
) -> bool {
	!time_block
		&& !event.all_day
		&& !event.is_task()
		&& !event.is_habit()
		&& event.details.sleep.is_none()
		&& !deadline::is_marker(event)
		&& event.end - event.start > Duration::days(1)
		&& event.end.min(day.1) - event.start.max(day.0) >= Duration::hours(4)
}

/// A title needs only a line's height plus padding and room for the menu.
const LANE_WIDTH: f32 = 28.0;
/// Leave at least this much room for normal events on a narrow day column.
const GRID_SHARE: f32 = 0.55;
/// Start the repeated titles below the menu, not beside it.
pub const RAIL_LABEL_TOP: f32 = crate::calendar::timeline_actions::HEIGHT + 4.0;

/// Split the available height evenly, so the tail end gets a title too.
/// Allow longer titles more room, but cap it so they still repeat.
pub fn rail_label_count(height: f32, title_width: f32) -> usize {
	let needed = (title_width + 12.0).clamp(64.0, 192.0);
	(height / 200.0)
		.ceil()
		.min((height / needed).floor())
		.max(1.0) as usize
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RailSpace {
	lane: Option<usize>,
	lanes: usize,
}

impl RailSpace {
	pub fn is_rail(self) -> bool {
		self.lane.is_some()
	}

	pub fn has_rails(self) -> bool {
		self.lanes > 0
	}

	/// Preferred lane width and maximum fraction of the day's width per lane.
	pub fn lane_limit(self) -> (f32, f32) {
		(LANE_WIDTH, (1.0 - GRID_SHARE) / self.lanes.max(1) as f32)
	}

	pub(super) fn lane_width(self, width: f32) -> f32 {
		let (preferred, share) = self.lane_limit();
		preferred.min(width * share)
	}

	/// Left and width before gaps/insets, each as (fraction of grid, lanes).
	/// The webview can resolve the same geometry without a measured grid width.
	pub fn fractions(self, slot: Packed) -> ((f32, f32), (f32, f32)) {
		if let Some(lane) = self.lane {
			return ((0.0, lane as f32), (0.0, 1.0));
		}
		let columns = slot.columns.max(1) as f32;
		let left = slot.column as f32 / columns;
		let width = slot.column_span.max(1) as f32 / columns;
		(
			(left, (1.0 - left) * self.lanes as f32),
			(width, -width * self.lanes as f32),
		)
	}
}

/// Pack each connected set of overlapping pieces. The rails reuse freed lanes
/// on the left; only the normal events share the remaining flexible columns.
/// Spans include attached travel, so a trip keeps its event's lane or columns.
pub fn pack_with_rails(
	spans: &[Span],
	priorities: &[usize],
	rails: &[bool],
	stack: bool,
	mut offset: impl FnMut(&Overlay, RailSpace) -> Option<f32>,
) -> Vec<Stacked> {
	assert_eq!(spans.len(), rails.len());
	assert_eq!(spans.len(), priorities.len());
	let spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	let mut order: Vec<_> = (0..spans.len()).collect();
	order.sort_by_key(|&i| (spans[i].start_min, spans[i].end_min, priorities[i]));
	let full = Packed {
		column: 0,
		columns: 1,
		column_span: 1,
	};
	let mut result = vec![Stacked::beside(full); spans.len()];
	let mut rest = order.as_slice();
	while let Some(&first) = rest.first() {
		let mut end = spans[first].end_min;
		let mut count = 1;
		for &i in &rest[1..] {
			if spans[i].start_min >= end {
				break;
			}
			end = end.max(spans[i].end_min);
			count += 1;
		}
		let (vertical, normal): (Vec<_>, Vec<_>) =
			rest[..count].iter().copied().partition(|&i| rails[i]);
		rest = &rest[count..];
		let vertical_slots = pack(&vertical.iter().map(|&i| spans[i]).collect::<Vec<_>>());
		let lanes = vertical_slots
			.iter()
			.map(|slot| slot.column + 1)
			.max()
			.unwrap_or(0);
		for (&i, slot) in vertical.iter().zip(vertical_slots) {
			result[i].rail = RailSpace {
				lane: Some(slot.column),
				lanes,
			};
		}
		let rail = RailSpace { lane: None, lanes };
		let normal_spans: Vec<_> = normal.iter().map(|&i| spans[i]).collect();
		let normal_priorities: Vec<_> = normal.iter().map(|&i| priorities[i]).collect();
		let placed = if stack && any_stackable(&normal_spans) {
			pack_stacked(&normal_spans, &normal_priorities, |overlay| {
				offset(
					&Overlay {
						under: normal[overlay.under],
						over: normal[overlay.over],
						..*overlay
					},
					rail,
				)
			})
		} else {
			pack_prioritized(&normal_spans, &normal_priorities)
				.into_iter()
				.map(Stacked::beside)
				.collect()
		};
		for (i, placed) in normal.into_iter().zip(placed) {
			result[i] = Stacked { rail, ..placed };
		}
	}
	result
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{NaiveDate, TimeZone};

	#[test]
	fn a_long_event_rail_requires_more_than_a_day_and_four_hours_in_this_slice() {
		let at = |day, hour, minute| {
			Local
				.with_ymd_and_hms(2026, 2, day, hour, minute, 0)
				.unwrap()
		};
		let day =
			|date| crate::calendar::day_bounds(NaiveDate::from_ymd_opt(2026, 2, date).unwrap(), 3);
		let mut event = Event::new("trip", "personal", "Trip", at(10, 23, 0), at(12, 6, 59));
		assert!(long_event_rail(&event, day(10), false)); // Exactly four hours, through 03:00.
		assert!(long_event_rail(&event, day(11), false));
		assert!(!long_event_rail(&event, day(12), false));
		event.end = event.start + Duration::days(1);
		assert!(!long_event_rail(&event, day(11), false));
		event.end += Duration::seconds(1);
		assert!(long_event_rail(&event, day(11), false));
		assert!(!long_event_rail(&event, day(11), true));
		event.all_day = true;
		assert!(!long_event_rail(&event, day(11), false));
	}

	#[test]
	fn left_rails_reuse_lanes_and_leave_normal_columns_room() {
		let span = |start_min, end_min| Span { start_min, end_min };
		let spans = [
			span(0, 300),
			span(30, 330),
			span(100, 140),
			span(300, 600),
			span(620, 650),
		];
		let slots = pack_with_rails(
			&spans,
			&[5, 4, 0, 3, 0],
			&[true, true, false, true, false],
			false,
			|_, _| None,
		);
		for width in [100.0, 400.0] {
			let [(x1, w1), (x2, w2), (x3, w3), fourth, later] =
				std::array::from_fn(|i| slots[i].horizontal(width));
			assert_eq!(x1, 1.0);
			assert!(x1 + w1 < x2 && x2 + w2 < x3);
			assert_eq!(fourth, (x1, w1));
			assert!(w3 >= width * GRID_SHARE - crate::theme::EVENT_GAP - 0.01);
			assert_eq!(later, (1.0, width - 2.0));
		}
	}
}

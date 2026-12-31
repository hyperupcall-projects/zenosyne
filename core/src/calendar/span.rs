//! Duration formatting and editing for start-to-end spans.

use chrono::{DateTime, Local};

use super::{Calendar, Event, event_enabled};
use crate::config::CalendarSettings;
use crate::timeblocking::membership::in_block;

/// What the button beside a start time says it does.
pub const SET_NOW: &str = "Set to current time";

/// How far one press of the stepper moves the length.
pub const STEP_MINUTES: i64 = 15;

/// The length one press longer or shorter. An off-grid length snaps to the
/// next quarter hour in that direction, and a span never shrinks below one
/// step.
pub fn step(minutes: i64, longer: bool) -> i64 {
	let minutes = minutes.max(0);
	if longer {
		(minutes / STEP_MINUTES + 1) * STEP_MINUTES
	} else {
		((minutes - 1).max(0) / STEP_MINUTES * STEP_MINUTES).max(STEP_MINUTES)
	}
}

/// Whether the span can be made any shorter.
pub fn can_shorten(minutes: i64) -> bool {
	minutes > STEP_MINUTES
}

/// "40 min", "1 hr 30 min", "2 hr", "1 day 3 hr".
pub fn label(minutes: i64) -> String {
	let minutes = minutes.max(0);
	let (days, hours, minutes) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
	let plural = |n: i64| if n == 1 { "" } else { "s" };
	match (days, hours, minutes) {
		(0, 0, m) => format!("{m} min"),
		(0, h, 0) => format!("{h} hr"),
		(0, h, m) => format!("{h} hr {m} min"),
		(d, 0, _) => format!("{d} day{}", plural(d)),
		(d, h, _) => format!("{d} day{} {h} hr", plural(d)),
	}
}

/// The duration on the resize track, including leftover minutes on long events.
pub fn resize_label(minutes: i64) -> String {
	let remainder = minutes % 60;
	if minutes >= 1440 && remainder > 0 {
		format!("{} {remainder} min", label(minutes))
	} else {
		label(minutes)
	}
}

pub const RESIZE_STEP: i64 = 5;
pub const MIN_RESIZE: i64 = 1;
const TRACK_HEADROOM: i64 = 30;

/// Another event's occupied range in minutes relative to the draft's start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Occupied {
	pub from: f64,
	pub to: f64,
}

impl Occupied {
	/// The portion of this event inside the resized interval.
	pub fn overlap(self, minutes: i64) -> Option<(f64, f64)> {
		let from = self.from.max(0.0);
		let to = self.to.min(minutes as f64);
		(from < to).then_some((from, to))
	}
}

pub fn occupied(
	start: DateTime<Local>,
	edited: Option<&Event>,
	events: &[Event],
	calendars: &[Calendar],
	settings: &CalendarSettings,
) -> Vec<Occupied> {
	let day_start = settings.day_start_hour();
	let edited = edited.map(|event| {
		super::all_day::partner(event, events)
			.filter(|partner| !partner.all_day)
			.unwrap_or(event)
	});
	let offset = |time| {
		let elapsed: chrono::Duration = time - start;
		elapsed.num_milliseconds() as f64 / 60_000.0
	};
	let mut occupied: Vec<_> = events
		.iter()
		.filter(|event| {
			!event.all_day
				&& event.end > start
				&& event.end > event.start
				&& edited.is_none_or(|edited| {
					event.id != edited.id
						&& !in_block(event, edited, day_start)
						&& !in_block(edited, event, day_start)
				})
				&& event_enabled(calendars, event, settings)
		})
		.map(|event| Occupied {
			from: offset(event.start),
			to: offset(event.end),
		})
		.collect();
	occupied.sort_by(|a, b| a.from.total_cmp(&b.from));
	occupied
}

/// A two-hour track for short events, with room after longer durations. Keep
/// the same scale through a drag so ticks and busy events stay put.
pub fn track_limit(minutes: i64, longest: Option<i64>, previous: Option<i64>) -> i64 {
	let initial = || ((minutes.max(60) / 60) + 1) * 60;
	let limit = previous
		.filter(|&limit| minutes <= limit)
		.unwrap_or_else(initial);
	limit.min(longest.unwrap_or(i64::MAX)).max(MIN_RESIZE)
}

/// After a gesture, leave room for the next drag without changing the duration.
pub fn track_limit_after_adjustment(minutes: i64, limit: i64, longest: Option<i64>) -> i64 {
	limit
		.max(minutes.saturating_add(TRACK_HEADROOM))
		.min(longest.unwrap_or(i64::MAX))
}

fn stops(limit: i64, occupied: &[Occupied]) -> impl Iterator<Item = i64> + '_ {
	occupied.iter().filter_map(move |slot| {
		// If a timed event has seconds, stop at the last representable minute
		// before it so the slider cannot create an overlap at the boundary.
		let minute = slot.from.floor() as i64;
		(MIN_RESIZE..=limit).contains(&minute).then_some(minute)
	})
}

pub fn snap(raw: f64, limit: i64, occupied: &[Occupied]) -> i64 {
	let raw = raw.clamp(MIN_RESIZE as f64, limit as f64);
	let grid = (raw / RESIZE_STEP as f64).round() as i64 * RESIZE_STEP;
	[MIN_RESIZE, limit]
		.into_iter()
		.chain(stops(limit, occupied))
		.fold(grid.clamp(MIN_RESIZE, limit), |best, point| {
			if (point as f64 - raw).abs() <= (best as f64 - raw).abs() {
				point
			} else {
				best
			}
		})
}

pub fn next_stop(minutes: i64, longer: bool, limit: i64, occupied: &[Occupied]) -> i64 {
	let grid = if longer {
		((minutes / RESIZE_STEP + 1) * RESIZE_STEP).min(limit)
	} else {
		((minutes - 1).max(0) / RESIZE_STEP * RESIZE_STEP).max(MIN_RESIZE)
	};
	stops(limit, occupied).fold(grid, |next, stop| {
		if longer && stop > minutes && stop < next || !longer && stop < minutes && stop > next {
			stop
		} else {
			next
		}
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn steps_move_by_quarter_hours_and_snap_off_grid_lengths() {
		assert_eq!(step(30, true), 45);
		assert_eq!(step(30, false), 15);
		assert_eq!(step(40, true), 45);
		assert_eq!(step(40, false), 30);
		assert_eq!(step(5, true), 15);
	}

	#[test]
	fn a_span_never_shrinks_below_one_step() {
		assert_eq!(step(15, false), 15);
		assert_eq!(step(5, false), 15);
		assert!(!can_shorten(15));
		assert!(can_shorten(16));
	}

	#[test]
	fn labels_read_naturally() {
		assert_eq!(label(40), "40 min");
		assert_eq!(label(60), "1 hr");
		assert_eq!(label(90), "1 hr 30 min");
		assert_eq!(label(1440), "1 day");
		assert_eq!(label(1440 * 2 + 180), "2 days 3 hr");
	}

	#[test]
	fn resize_snaps_to_the_grid_and_free_edge_before_an_off_grid_event() {
		let occupied = [Occupied {
			from: 47.0,
			to: 69.0,
		}];
		assert_eq!(snap(44.0, 120, &occupied), 45);
		assert_eq!(snap(46.8, 120, &occupied), 47);
		assert_eq!(snap(49.0, 120, &occupied), 50);
		assert_eq!(next_stop(45, true, 120, &occupied), 47);
		assert_eq!(next_stop(50, false, 120, &occupied), 47);
		assert_eq!(occupied[0].overlap(47), None);
		assert_eq!(occupied[0].overlap(48), Some((47.0, 48.0)));
		assert_eq!(track_limit(45, None, Some(180)), 180);
		assert_eq!(track_limit(181, None, Some(180)), 240);
		assert_eq!(resize_label(1441), "1 day 1 min");
	}

	#[test]
	fn a_finished_adjustment_leaves_room_for_another_drag() {
		assert_eq!(track_limit_after_adjustment(90, 120, None), 120);
		assert_eq!(track_limit_after_adjustment(115, 120, None), 145);
		assert_eq!(track_limit_after_adjustment(120, 120, None), 150);
		assert_eq!(track_limit_after_adjustment(150, 150, None), 180);
		assert_eq!(track_limit_after_adjustment(1430, 1439, Some(1439)), 1439);
	}

	#[test]
	fn resizing_from_the_all_day_half_does_not_overlap_its_own_timed_half() {
		let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
		let start = super::super::at_clock(day, 9, 0);
		let minutes = chrono::Duration::minutes;
		let midnight = super::super::at_clock(day, 0, 0);
		let mut all_day = Event::new(
			"whole",
			"work",
			"Review",
			midnight,
			midnight + chrono::Duration::days(1),
		);
		all_day.all_day = true;
		all_day.details.all_day_pair = Some("pair".into());
		let mut timed = Event::new("timed", "work", "Review", start, start + minutes(30));
		timed.details.all_day_pair = all_day.details.all_day_pair.clone();
		let other = Event::new(
			"other",
			"work",
			"Check-in",
			start + minutes(47),
			start + minutes(60),
		);
		let busy = occupied(
			start,
			Some(&all_day),
			&[all_day.clone(), timed, other],
			&[],
			&CalendarSettings::default(),
		);
		assert_eq!(
			busy,
			[Occupied {
				from: 47.0,
				to: 60.0,
			}]
		);
	}
}

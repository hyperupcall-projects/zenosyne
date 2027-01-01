use super::*;

#[test]
fn non_overlapping_events_share_the_full_width() {
	let packed = pack(&[
		Span {
			start_min: 9 * 60,
			end_min: 10 * 60,
		},
		Span {
			start_min: 11 * 60,
			end_min: 12 * 60,
		},
	]);

	assert_eq!(
		packed,
		vec![
			Packed {
				column: 0,
				columns: 1,
				column_span: 1
			},
			Packed {
				column: 0,
				columns: 1,
				column_span: 1
			},
		]
	);
}

#[test]
fn overlapping_events_split_the_row() {
	let packed = pack(&[
		Span {
			start_min: 9 * 60,
			end_min: 11 * 60,
		},
		Span {
			start_min: 10 * 60,
			end_min: 12 * 60,
		},
	]);

	assert_eq!(packed[0].columns, 2);
	assert_eq!(packed[1].columns, 2);
	assert_ne!(packed[0].column, packed[1].column);
}

#[test]
fn a_cluster_does_not_widen_a_later_unrelated_event() {
	let packed = pack(&[
		Span {
			start_min: 9 * 60,
			end_min: 10 * 60,
		},
		Span {
			start_min: 9 * 60 + 30,
			end_min: 10 * 60 + 30,
		},
		Span {
			start_min: 14 * 60,
			end_min: 15 * 60,
		},
	]);

	assert_eq!(packed[0].columns, 2);
	assert_eq!(packed[1].columns, 2);
	assert_eq!(packed[2].columns, 1);
	assert_eq!(packed[2].column, 0);
}

#[test]
fn inverted_spans_still_occupy_a_slot() {
	let packed = pack(&[Span {
		start_min: 60,
		end_min: 60,
	}]);

	assert_eq!(packed[0].columns, 1);
}

#[test]
fn source_priority_beats_start_time_and_unrelated_events_stay_full_width() {
	let spans = [
		Span {
			start_min: 60,
			end_min: 180,
		},
		Span {
			start_min: 90,
			end_min: 150,
		},
		Span {
			start_min: 300,
			end_min: 360,
		},
	];
	let packed = pack_prioritized(&spans, &[2, 0, 1]);
	assert_eq!(
		packed[1],
		Packed {
			column: 0,
			columns: 2,
			column_span: 1
		}
	);
	assert_eq!(
		packed[0],
		Packed {
			column: 1,
			columns: 2,
			column_span: 1
		}
	);
	assert_eq!(
		packed[2],
		Packed {
			column: 0,
			columns: 1,
			column_span: 1
		}
	);
	let reversed = pack_prioritized(&spans, &[0, 2, 1]);
	assert_eq!(reversed[0].column, 0);
	assert_eq!(reversed[1].column, 1);
}

#[test]
fn later_sources_stay_right_of_every_overlapping_track_in_a_source() {
	let spans = [
		Span {
			start_min: 0,
			end_min: 60,
		},
		Span {
			start_min: 30,
			end_min: 120,
		},
		Span {
			start_min: 60,
			end_min: 90,
		},
	];
	let packed = pack_prioritized(&spans, &[0, 0, 1]);
	assert_eq!(packed[0].column, 0);
	assert_eq!(packed[1].column, 1);
	// Column zero is now free, but using it would put this source on the left.
	assert_eq!(packed[2].column, 2);
}

#[test]
fn prioritized_packing_keeps_all_overlaps_separate_and_in_source_order() {
	let spans: Vec<_> = (0..80)
		.map(|i| Span {
			start_min: (i * 37) % 300,
			end_min: (i * 37) % 300 + (i * 19) % 90 + 1,
		})
		.collect();
	let priorities: Vec<_> = (0..80).map(|i| i % 4).collect();
	let packed = pack_prioritized(&spans, &priorities);
	for i in 0..spans.len() {
		assert!(packed[i].column < packed[i].columns);
		for j in 0..spans.len() {
			if i == j
				|| spans[i].start_min >= spans[j].end_min
				|| spans[j].start_min >= spans[i].end_min
			{
				continue;
			}
			assert_ne!(packed[i].column, packed[j].column);
			assert_eq!(packed[i].columns, packed[j].columns);
			// Widened events must never be drawn over an overlapping one.
			let (left, right) = if packed[i].column < packed[j].column {
				(packed[i], packed[j])
			} else {
				(packed[j], packed[i])
			};
			assert!(left.column + left.column_span <= right.column);
			if priorities[i] < priorities[j] {
				assert!(packed[i].column < packed[j].column);
			}
		}
	}
}

fn span(start_min: i32, end_min: i32) -> Span {
	Span { start_min, end_min }
}

#[test]
fn a_long_event_widens_up_to_the_first_overlapping_column() {
	let spans = [
		span(0, 105),   // Long event, clear of the short trio below it.
		span(118, 120), // The trio fills columns zero to two.
		span(118, 120),
		span(118, 120),
		span(90, 120),  // Overlaps the long event and the trio: column three.
		span(90, 400),  // Overlaps everything from a later source: column four.
		span(120, 150), // Back in column zero once the trio has ended.
	];
	let packed = pack_prioritized(&spans, &[0, 0, 0, 0, 1, 2, 1]);
	assert!(packed.iter().all(|slot| slot.columns == 5));
	let placed: Vec<_> = packed
		.iter()
		.map(|slot| (slot.column, slot.column_span))
		.collect();
	assert_eq!(
		placed,
		[
			(0, 3),
			(0, 1),
			(1, 1),
			(2, 1),
			(3, 1),
			(4, 1),
			// Column one looks free, but the short event there is drawn
			// taller than it lasts.
			(0, 1),
		]
	);
}

#[test]
fn same_source_events_widen_too() {
	let packed = pack(&[
		span(0, 30),
		span(0, 30),
		span(0, 100),
		span(40, 60), // Back in column zero, with column one free beside it.
	]);
	assert_eq!((packed[3].column, packed[3].column_span), (0, 2));
	assert_eq!((packed[2].column, packed[2].column_span), (2, 1));
}

fn stacked(spans: &[Span], offset: Option<f32>) -> Vec<Stacked> {
	pack_stacked(spans, &vec![0; spans.len()], |_| offset)
}

#[test]
fn a_late_short_overlap_is_drawn_over_the_end_of_the_first() {
	let placed = stacked(&[span(540, 600), span(580, 630)], Some(14.0));
	assert!(
		placed
			.iter()
			.all(|placed| placed.slot.column == 0 && placed.slot.columns == 1)
	);
	assert_eq!((placed[0].inset, placed[1].inset), (0.0, 14.0));
}

#[test]
fn a_refused_overlay_goes_side_by_side() {
	let placed = stacked(&[span(540, 600), span(580, 630)], None);
	assert_eq!(placed[0].slot.columns, 2);
	assert_ne!(placed[0].slot.column, placed[1].slot.column);
	assert!(placed.iter().all(|placed| placed.inset == 0.0));
}

#[test]
fn long_overlaps_and_shared_starts_never_stack() {
	let mut asked = false;
	let spans = [
		span(540, 660),
		span(600, 720),
		span(800, 830),
		span(800, 820),
	];
	let placed = pack_stacked(&spans, &[0; 4], |_| {
		asked = true;
		Some(14.0)
	});
	assert!(!asked);
	assert_eq!(placed[0].slot.columns, 2);
	assert_eq!(placed[2].slot.columns, 2);
	assert!(!any_stackable(&spans));
}

#[test]
fn a_free_column_beats_stacking() {
	// The short event's column is free again by the time the third
	// event starts.
	let spans = [span(540, 720), span(540, 570), span(700, 750)];
	let placed = stacked(&spans, Some(14.0));
	assert_eq!(placed[2].slot.column, placed[1].slot.column);
	assert_ne!(placed[2].slot.column, placed[0].slot.column);
	assert_eq!(placed[2].inset, 0.0);
}

#[test]
fn each_overlay_steps_in_from_the_one_under_it() {
	let spans = [span(540, 600), span(585, 645), span(630, 690)];
	let placed = stacked(&spans, Some(14.0));
	assert!(placed.iter().all(|placed| placed.slot.columns == 1));
	let insets: Vec<_> = placed.iter().map(|placed| placed.inset).collect();
	assert_eq!(insets, [0.0, 14.0, 28.0]);
}

#[test]
fn only_the_refused_pair_is_split() {
	let spans = [span(540, 600), span(585, 645), span(630, 690)];
	// The first may be covered, but not the second.
	let placed = pack_stacked(&spans, &[0; 3], |overlay| {
		(overlay.under == 0).then_some(14.0)
	});
	assert_eq!(placed[1].slot.column, placed[0].slot.column);
	assert_ne!(placed[2].slot.column, placed[1].slot.column);
	assert_eq!(placed[1].inset, 14.0);
}

#[test]
fn back_to_back_events_join_where_they_touch() {
	let spans = [
		span(9 * 60, 10 * 60),
		span(10 * 60, 11 * 60),
		span(12 * 60, 13 * 60),
	];
	let joined = joined_corners(&spans, &pack(&spans));
	let all = Joined {
		top_left: true,
		top_right: true,
		bottom_right: true,
		bottom_left: true,
	};
	assert_eq!(
		joined,
		[
			Joined {
				top_left: false,
				top_right: false,
				..all
			},
			Joined {
				bottom_left: false,
				bottom_right: false,
				..all
			},
			// A gap keeps it apart.
			Joined::default(),
		]
	);
}

#[test]
fn only_the_corners_a_neighbour_reaches_are_joined() {
	// A full-width event over two side by side, and a third under the
	// right one alone.
	let spans = [span(0, 60), span(60, 120), span(60, 120), span(120, 180)];
	let packed = [
		Packed {
			column: 0,
			columns: 1,
			column_span: 1,
		},
		Packed {
			column: 0,
			columns: 2,
			column_span: 1,
		},
		Packed {
			column: 1,
			columns: 2,
			column_span: 1,
		},
		Packed {
			column: 0,
			columns: 1,
			column_span: 1,
		},
	];
	let joined = joined_corners(&spans, &packed);
	// Both its bottom corners have a neighbour under them.
	assert!(joined[0].bottom_left && joined[0].bottom_right);
	// Each half is joined across its whole top and bottom.
	for half in &joined[1..3] {
		assert!(half.top_left && half.top_right);
		assert!(half.bottom_left && half.bottom_right);
	}
	assert!(joined[3].top_left && joined[3].top_right);

	// A narrow event under the middle of a wide one reaches neither of
	// its corners.
	let spans = [span(0, 60), span(60, 120)];
	let packed = [
		Packed {
			column: 0,
			columns: 3,
			column_span: 3,
		},
		Packed {
			column: 1,
			columns: 3,
			column_span: 1,
		},
	];
	let joined = joined_corners(&spans, &packed);
	assert_eq!(joined[0], Joined::default());
	assert!(joined[1].top_left && joined[1].top_right);
}

#[test]
fn a_trip_joins_only_the_events_it_touches() {
	let full = Packed {
		column: 0,
		columns: 1,
		column_span: 1,
	};
	let both = |joined: &Joined, top: bool, bottom: bool| {
		joined.top_left == top
			&& joined.top_right == top
			&& joined.bottom_left == bottom
			&& joined.bottom_right == bottom
	};
	// 8:30 to 9:45, then a 16 minute walk to a 10:00 start. The walk
	// runs a minute into the first event, so only the second joins it.
	let spans = [span(510, 585), span(600, 710), travel_span(600, 16, false)];
	let joined = joined_corners(&spans, &[full; 3]);
	assert!(both(&joined[0], false, false));
	assert!(both(&joined[1], true, false));
	assert!(both(&joined[2], false, true));

	// A walk that exactly fills the gap joins both.
	let spans = [span(510, 584), span(600, 710), travel_span(600, 16, false)];
	let joined = joined_corners(&spans, &[full; 3]);
	assert!(both(&joined[0], false, true));
	assert!(both(&joined[2], true, true));

	// The trip home hangs below the event it follows.
	let spans = [span(1020, 1080), travel_span(1080, 20, true)];
	let joined = joined_corners(&spans, &[full; 2]);
	assert!(both(&joined[0], false, true));
	assert!(both(&joined[1], true, false));
}

#[test]
fn a_trip_covers_the_minutes_its_box_is_drawn_over() {
	use crate::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};
	// A pixel a minute: a two minute walk is drawn as tall as the
	// shortest box, and a long one as long as it takes.
	assert_eq!(drawn_trip_minutes(2, 1.0), TRAVEL_MIN_HEIGHT as u32);
	assert_eq!(drawn_trip_minutes(30, 1.0), 30);
	assert_eq!(drawn_trip_minutes(0, 1.0), TRAVEL_LABEL_HEIGHT as u32);
	// Zoomed in, the walk has room of its own.
	assert_eq!(drawn_trip_minutes(2, 4.0), 2);

	// So a two minute walk that runs over the end of the event before
	// it isn't joined to it, though its time alone would just touch it.
	let full = Packed {
		column: 0,
		columns: 1,
		column_span: 1,
	};
	let spans = [
		span(540, 598),
		span(600, 660),
		travel_span(600, drawn_trip_minutes(2, 1.0), false),
	];
	let joined = joined_corners(&spans, &[full; 3]);
	assert!(!joined[0].bottom_left && !joined[2].top_left);
	assert!(joined[1].top_left && joined[2].bottom_left);
}

#[test]
fn joined_corners_are_square() {
	let joined = Joined {
		top_left: true,
		bottom_right: true,
		..Joined::default()
	};
	assert_eq!(joined.radii(6.0), [0.0, 6.0, 0.0, 6.0]);
}

#[test]
fn events_outside_the_day_are_dropped() {
	assert_eq!(clamp_day(-60, -10), None);
	assert_eq!(clamp_day(24 * 60, 25 * 60), None);
	assert_eq!(clamp_day(-30, 30), Some((0, 30)));
	assert_eq!(clamp_day(23 * 60, 25 * 60), Some((23 * 60, 24 * 60)));
}

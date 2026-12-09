//! Where the day's events sit on the grid and what is written on them,
//! worked out before the webview draws anything.
//!
//! Text is measured in the bundled font (`zenosyne_core::fonts`), which is the
//! font the webview draws it in, and the grid is as wide as it was measured
//! last time. So events can be drawn over one another, as on the desktop,
//! from the first frame, with the same rules the desktop follows.

use dioxus::prelude::*;
use zenosyne_core::calendar::layout::{self, Joined, Overlay, Packed, Span, Stacked};
use zenosyne_core::calendar::search::Search;
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::fonts;
use zenosyne_core::marks::{self as mark_look, Glyph};
use zenosyne_core::theme as look;

use crate::day::{TimedEvent, TravelBox};
use crate::{BlockMarks, EVENT_MIN_HEIGHT, TIME_LINE, TITLE_LINE};

/// The size and weight of an event's title and of its time, as the
/// stylesheet writes them.
const TITLE_SIZE: f32 = 13.0;
const TITLE_WEIGHT: u16 = 600;
const TIME_SIZE: f32 = 12.0;
const TIME_WEIGHT: u16 = 400;
/// The edge drawn around every event, inside its box.
const EDGE: f32 = 0.5;
/// How wide the glyph before a title is.
const GLYPH_SIZE: f32 = 12.0;
/// The widest a task's checkbox square is, and the most of its event it takes.
const CHECK_LANE: f32 = 32.0;
const CHECK_SHARE: f32 = 0.4;
/// The most of a time block, habit or night its button takes.
const ACTION_SHARE: f32 = 1.0 - look::TIME_BLOCK_LABEL_SHARE;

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

// ---------------------------------------------------------------- the grid

/// How wide the day's grid is, in CSS pixels, as last measured. It is kept
/// between launches, so the first frame already knows it.
pub(crate) static GRID_WIDTH: GlobalSignal<Option<f32>> = Signal::global(saved_width);

/// How wide the grid is: as measured, or, before it ever has been, as the
/// window says it will be.
pub(crate) fn grid_width() -> Option<f32> {
	GRID_WIDTH().or_else(window_estimate)
}

/// The grid's width worked out from the window: everything left of it and
/// beside it taken off. It errs narrow, which only keeps events apart, and is
/// replaced by the measured width once the page is drawn.
fn window_estimate() -> Option<f32> {
	#[cfg(not(target_os = "android"))]
	use dioxus::desktop as platform;
	#[cfg(target_os = "android")]
	use dioxus::mobile as platform;

	let context = try_consume_context::<platform::DesktopContext>()?;
	let window = &context.window;
	let width = window.inner_size().width as f32 / window.scale_factor() as f32;
	// The task list stays beside the grid in a wide window.
	let sidebar = if width >= 821.0 { 344.0 } else { 0.0 };
	// The hours down the left, a second clock's hours beside them, and the
	// scroll bar.
	let estimate = width - sidebar - look::GUTTER * 2.0 - 1.0 - 6.0;
	(estimate > 80.0).then_some(estimate)
}

/// Where the measured width is kept between launches.
fn width_path() -> Option<std::path::PathBuf> {
	let directories = zenosyne_core::config::project_dirs()?;
	Some(
		directories
			.state_dir()
			.unwrap_or_else(|| directories.data_local_dir())
			.join("grid-width"),
	)
}

fn saved_width() -> Option<f32> {
	let text = std::fs::read_to_string(width_path()?).ok()?;
	text.trim().parse::<f32>().ok().filter(|width| *width > 0.0)
}

/// Takes a width the page measured, and keeps it for the next launch.
fn learn_width(width: f32) {
	if GRID_WIDTH
		.peek()
		.is_some_and(|known| (known - width).abs() < 0.5)
	{
		return;
	}
	*GRID_WIDTH.write() = Some(width);
	let Some(path) = width_path() else {
		return;
	};
	let result = path
		.parent()
		.map_or(Ok(()), std::fs::create_dir_all)
		.and_then(|()| {
			zenosyne_core::fsutil::write_atomic(
				&path,
				format!("{width:.1}").as_bytes(),
				zenosyne_core::fsutil::Kind::Private,
			)
		});
	if let Err(error) = result {
		eprintln!("could not save the grid's width: {error}");
	}
}

/// Reports the width of the day's grid now and whenever it changes.
const MEASURE_SCRIPT: &str = r#"
if (window.__gridWidth) window.__gridWidth.disconnect();
const grid = document.querySelector('#calendar-pane .grid');
if (grid) {
    let last = 0;
    const report = () => {
        const width = grid.getBoundingClientRect().width;
        if (width > 0 && Math.abs(width - last) >= 0.5) {
            last = width;
            dioxus.send(width);
        }
    };
    const observer = new ResizeObserver(report);
    observer.observe(grid);
    window.__gridWidth = observer;
    report();
}
await new Promise(() => {});
"#;

/// Measures the day's grid once it is on the page, and again when it
/// changes width, so the next frame and the next launch lay out to it.
#[component]
pub(crate) fn MeasureGrid() -> Element {
	use_effect(|| {
		spawn(async {
			let mut eval = document::eval(MEASURE_SCRIPT);
			while let Ok(width) = eval.recv::<f32>().await {
				learn_width(width);
			}
		});
	});
	rsx! {}
}

// ---------------------------------------------------------------- an event

/// What an event is drawn as, which decides what takes room beside its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EventKind {
	/// A time block, with Plan down its right.
	Block,
	/// A habit, with Record down its right.
	Habit,
	/// A night that can be started, with Go to bed down its right.
	Night,
	/// A task, with its checkbox in its top-right corner.
	Check,
	Plain,
}

impl EventKind {
	pub(crate) fn of(timed: &TimedEvent, search: &Search) -> Self {
		let hidden = search.hides_details(&timed.event);
		if timed.time_block {
			Self::Block
		} else if timed.event.is_habit() && !hidden {
			Self::Habit
		} else if !hidden
			&& calendar::sleep::can_go_to_bed(&timed.event, zenosyne_core::clock::now())
		{
			Self::Night
		} else if crate::shows_completion(&timed.event, search) {
			Self::Check
		} else {
			Self::Plain
		}
	}

	/// Whether buttons run down its right side, which an event drawn over
	/// its end would cover.
	fn has_controls(self) -> bool {
		matches!(self, Self::Block | Self::Habit | Self::Night)
	}

	/// How wide the words are on an event `width` wide, as the stylesheet
	/// lays them out: inside its edge and padding, beside its button or
	/// checkbox.
	fn text_width(self, width: f32) -> f32 {
		let inner = width - 2.0 * EDGE;
		let beside = match self {
			Self::Block => inner * ACTION_SHARE,
			Self::Habit => (inner * ACTION_SHARE).min(look::HABIT_RECORD_WIDTH),
			Self::Night => (inner * ACTION_SHARE).min(look::SLEEP_TIMER_WIDTH),
			Self::Check => check_lane(inner),
			Self::Plain => 0.0,
		};
		inner - beside - look::BLOCK_PADDING - look::BLOCK_PADDING_RIGHT
	}
}

/// The side of a task's checkbox square, on an event `inner` wide inside its edge.
fn check_lane(inner: f32) -> f32 {
	CHECK_LANE.min(inner * CHECK_SHARE)
}

/// The glyph before an event's title, saying what kind of event it is.
pub(crate) fn glyph(event: &Event, time_block: bool, search: &Search) -> Option<Glyph> {
	if search.hides_details(event) {
		None
	} else if time_block {
		Some(Glyph::TimeBlock)
	} else if event.details.sleep.is_some() {
		Some(Glyph::Sleep)
	} else if event.is_habit() || event.details.habit {
		Some(Glyph::Habit)
	} else {
		None
	}
}

/// What is written on an event, and where.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Label {
	/// The gap above the title, which shrinks on a short event.
	pub top: f32,
	pub glyph: Option<Glyph>,
	pub title: String,
	/// The most lines the title may take.
	pub title_lines: u32,
	/// The lines the title does take, as far as is known.
	pub title_taken: usize,
	/// The time after the title on its line, on an event too short for a
	/// line of its own: " · 9:00 – 9:30".
	pub inline: Option<String>,
	/// The lines of the time under the title.
	pub times: Vec<String>,
}

/// What separates a title from the time after it on the same line.
const INLINE_SEPARATOR: &str = " · ";

/// Lays out an event's words in `height`, and across `width` when it is
/// known: a title always gets a line, then the time, then the rest goes to
/// the title. Where there is no room for the time under the title, it
/// follows the title on its line, as on the desktop.
pub(crate) fn label(
	title: String,
	when: &str,
	glyph: Option<Glyph>,
	kind: EventKind,
	height: f32,
	width: Option<f32>,
) -> Label {
	let top = (height - TITLE_LINE).clamp(0.0, look::BLOCK_TOP);
	let room = height - top;
	let time_lines =
		(((room - TITLE_LINE) / TIME_LINE).floor().max(0.0) as usize).min(when.lines().count());
	let title_lines = ((room - time_lines as f32 * TIME_LINE) / TITLE_LINE)
		.floor()
		.max(1.0) as u32;
	let text_width = width.map(|width| kind.text_width(width));
	let glyph_lead = GLYPH_SIZE + mark_look::GLYPH_GAP;
	// Too narrow for the glyph and a few letters, it goes without.
	let glyph =
		glyph.filter(|_| text_width.is_none_or(|text| text - glyph_lead >= TITLE_SIZE * 2.0));
	let lead = if glyph.is_some() { glyph_lead } else { 0.0 };
	let taken = text_width
		.map(|text| fonts::line_count(&title, TITLE_SIZE, TITLE_WEIGHT, text, lead).max(1));
	let title_taken = taken.map_or(title_lines as usize, |taken| {
		taken.min(title_lines as usize)
	});
	let inline = match (text_width, taken, when.lines().next()) {
		(Some(text), Some(1), Some(first)) if time_lines == 0 => {
			let room = text
				- lead
				- fonts::text_width(&title, TITLE_SIZE, TITLE_WEIGHT)
				- fonts::text_width(INLINE_SEPARATOR, TITLE_SIZE, TIME_WEIGHT)
				- 1.0;
			time_that_fits(first, TITLE_SIZE, room).map(|time| format!("{INLINE_SEPARATOR}{time}"))
		}
		_ => None,
	};
	Label {
		top,
		glyph,
		title,
		title_lines,
		title_taken,
		inline,
		times: when.lines().take(time_lines).map(str::to_owned).collect(),
	}
}

/// The time to write where there is `room`: all of it, or when too narrow
/// for the whole range, its start, which is the half that says when the
/// event is.
fn time_that_fits(when: &str, size: f32, room: f32) -> Option<String> {
	if fonts::text_width(when, size, TIME_WEIGHT) <= room {
		return Some(when.to_owned());
	}
	when.split_once(" – ")
		.filter(|(start, _)| fonts::text_width(start, size, TIME_WEIGHT) <= room)
		.map(|(start, _)| start.to_owned())
}

// ---------------------------------------------------------------- stacking

/// Where each of a day's events and trips goes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Arranged {
	/// Parallel to the day's events: its columns, and how far it is stepped
	/// in from the left of them.
	pub events: Vec<Stacked>,
	/// Parallel to the day's trips.
	pub trips: Vec<Stacked>,
	pub event_joins: Vec<Joined>,
	pub trip_joins: Vec<Joined>,
}

impl Arranged {
	/// Side by side, as the day was packed.
	fn side_by_side(timed: &[TimedEvent], travel: &[TravelBox], minute_height: f32) -> Self {
		let (event_joins, trip_joins) = crate::day::joined_corners(timed, travel, minute_height);
		Self {
			events: timed
				.iter()
				.map(|timed| unstacked(timed.column, timed.columns, timed.column_span))
				.collect(),
			trips: travel
				.iter()
				.map(|trip| unstacked(trip.column, trip.columns, trip.column_span))
				.collect(),
			event_joins,
			trip_joins,
		}
	}
}

fn unstacked(column: usize, columns: usize, column_span: usize) -> Stacked {
	Stacked {
		slot: Packed {
			column,
			columns,
			column_span,
		},
		inset: 0.0,
	}
}

/// What the layout needs to know about each event besides its time.
pub(crate) struct Facts<'a> {
	pub search: &'a Search,
	pub when: &'a dyn Fn(&Event) -> String,
	pub marks: &'a dyn Fn(&TimedEvent) -> BlockMarks,
}

/// Draws an event that starts late in another over that one's end, rather
/// than beside it, wherever that hides none of the title, checkbox, time or
/// icons of the one underneath, with the same rules as the desktop. Without
/// the grid's width, everything stays side by side.
pub(crate) fn arrange(
	timed: &[TimedEvent],
	travel: &[TravelBox],
	width: Option<f32>,
	minute_height: f32,
	facts: &Facts,
) -> Arranged {
	let spans: Vec<Span> = timed
		.iter()
		.map(|timed| Span {
			start_min: timed.start_min,
			end_min: timed.end_min,
		})
		.collect();
	let Some(width) = width.filter(|_| layout::any_stackable(&spans)) else {
		return Arranged::side_by_side(timed, travel, minute_height);
	};
	let priorities: Vec<_> = timed.iter().map(|timed| timed.column).collect();
	let events = layout::pack_stacked(&spans, &priorities, |overlay| {
		overlay_offset(timed, overlay, width, minute_height, facts)
	});
	if events.iter().all(|placed| placed.inset == 0.0) {
		return Arranged::side_by_side(timed, travel, minute_height);
	}
	// A trip hangs off the event it leads to, wherever that went.
	let trips: Vec<Stacked> = travel
		.iter()
		.map(|trip| {
			timed
				.iter()
				.position(|timed| timed.event.id == trip.event_id)
				.map_or_else(
					|| unstacked(trip.column, trip.columns, trip.column_span),
					|index| events[index],
				)
		})
		.collect();
	let (event_joins, trip_joins) =
		joins(timed, travel, &spans, &events, &trips, width, minute_height);
	Arranged {
		events,
		trips,
		event_joins,
		trip_joins,
	}
}

/// How wide an event in `slot`, stepped `inset` in, is drawn on a grid
/// `width` wide, and where its left edge is.
pub(crate) fn horizontal(slot: Packed, inset: f32, width: f32) -> (f32, f32) {
	let column = width / slot.columns.max(1) as f32;
	let left = slot.column as f32 * column + look::EVENT_GAP / 2.0 + inset;
	let span = slot.column_span.max(1) as f32 * column - look::EVENT_GAP - inset;
	(left, span)
}

/// How tall an event is drawn.
fn height_of(timed: &TimedEvent, minute_height: f32) -> f32 {
	((timed.end_min - timed.start_min) as f32 * minute_height).max(EVENT_MIN_HEIGHT)
}

/// How far right of the left edge of the event underneath one drawn over its
/// end has to start, so it hides none of the title above it and none of the
/// time or icons beside it. `None` when that leaves it too narrow, or covers
/// the title, the checkbox or the buttons of the one underneath, so the two
/// go side by side instead.
fn overlay_offset(
	timed: &[TimedEvent],
	overlay: &Overlay,
	width: f32,
	minute_height: f32,
	facts: &Facts,
) -> Option<f32> {
	let under = &timed[overlay.under];
	let over = &timed[overlay.over];
	let kind = EventKind::of(under, facts.search);
	if kind.has_controls() {
		return None;
	}
	let (_, under_width) = horizontal(overlay.under_slot, overlay.under_inset, width);
	let height = height_of(under, minute_height);
	let when = (facts.when)(&under.event);
	let text = label(
		crate::shown_title(under, facts.search),
		&when,
		glyph(&under.event, under.time_block, facts.search),
		kind,
		height,
		Some(under_width),
	);
	let top = (over.start_min - under.start_min) as f32 * minute_height;
	let title_bottom = EDGE + text.top + text.title_taken as f32 * TITLE_LINE;
	let checkbox_bottom = if kind == EventKind::Check {
		EDGE + check_lane(under_width - 2.0 * EDGE).min(height - 2.0 * EDGE)
	} else {
		0.0
	};
	if top < title_bottom.max(checkbox_bottom) + STACK_CLEARANCE {
		return None;
	}
	let left = EDGE + look::BLOCK_PADDING;
	let text_width = kind.text_width(under_width);
	let times = text.times.iter().enumerate().filter_map(|(index, line)| {
		let line_top = title_bottom + index as f32 * TIME_LINE;
		(line_top + TIME_LINE > top && line_top < height)
			.then(|| left + fonts::text_width(line, TIME_SIZE, TIME_WEIGHT).min(text_width))
	});
	// The icons sit along the bottom, when there is room for them there.
	let marks = (facts.marks)(under).marks().count();
	let icons = (marks > 0).then(|| {
		let icons_bottom = height - EDGE - mark_look::BOTTOM;
		let reach = left + marks as f32 * mark_look::SIZE + (marks - 1) as f32 * mark_look::GAP;
		(icons_bottom > top).then_some(reach)
	});
	let offset = times
		.chain(icons.flatten())
		.reduce(f32::max)
		.map_or(STACK_PEEK, |right| right + STACK_TEXT_GAP);
	let (_, column) = horizontal(overlay.over_slot, 0.0, width);
	let kept = column - overlay.under_inset - offset;
	(kept >= column * STACK_MIN_SHARE).then_some(offset)
}

/// The corners of the events, then of the trips, that meet another. Corners
/// an event stepped in no longer reaches stay round.
fn joins(
	timed: &[TimedEvent],
	travel: &[TravelBox],
	spans: &[Span],
	events: &[Stacked],
	trips: &[Stacked],
	width: f32,
	minute_height: f32,
) -> (Vec<Joined>, Vec<Joined>) {
	let trip_spans = travel.iter().map(|trip| {
		let minutes = layout::drawn_trip_minutes(trip.minutes, minute_height);
		layout::travel_span(trip.anchor_min, minutes, false)
	});
	let all_spans: Vec<Span> = spans.iter().copied().chain(trip_spans).collect();
	let all: Vec<Stacked> = events.iter().chain(trips).copied().collect();
	let slots: Vec<Packed> = all.iter().map(|placed| placed.slot).collect();
	let mut joined = layout::joined_corners(&all_spans, &slots);
	let reach: Vec<(f32, f32)> = all
		.iter()
		.map(|placed| {
			let (left, span) = horizontal(placed.slot, placed.inset, width);
			(left, left + span)
		})
		.collect();
	// The columns say a neighbour reaches a corner; check it still does once
	// events are stepped in.
	const SLACK: f32 = 0.5;
	let reaches = |other: usize, x: f32| {
		let (left, right) = reach[other];
		left <= x + SLACK && x <= right + SLACK
	};
	for index in 0..joined.len() {
		let span = all_spans[index];
		let (left, right) = reach[index];
		let meets = |x: f32, above: bool| {
			(0..all_spans.len()).any(|other| {
				let touching = if above {
					all_spans[other].end_min == span.start_min
				} else {
					all_spans[other].start_min == span.end_min
				};
				other != index && touching && reaches(other, x)
			})
		};
		let corners = &mut joined[index];
		corners.top_left &= meets(left, true);
		corners.top_right &= meets(right, true);
		corners.bottom_left &= meets(left, false);
		corners.bottom_right &= meets(right, false);
	}
	let trip_joins = joined.split_off(timed.len());
	(joined, trip_joins)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_short_event_writes_its_time_after_its_title() {
		let text = label(
			"Standup".into(),
			"9:00 – 9:30",
			None,
			EventKind::Plain,
			30.0,
			Some(300.0),
		);
		assert!(text.times.is_empty());
		assert_eq!(text.inline.as_deref(), Some(" · 9:00 – 9:30"));
		assert_eq!(text.title_taken, 1);
		// Without a width nothing is measured, and nothing is guessed.
		let text = label(
			"Standup".into(),
			"9:00 – 9:30",
			None,
			EventKind::Plain,
			30.0,
			None,
		);
		assert_eq!(text.inline, None);
	}

	#[test]
	fn a_narrow_event_keeps_the_start_or_nothing() {
		let narrow = label(
			"Standup".into(),
			"9:00 – 9:30",
			None,
			EventKind::Plain,
			30.0,
			Some(110.0),
		);
		assert_eq!(narrow.inline.as_deref(), Some(" · 9:00"));
		let narrower = label(
			"Standup".into(),
			"9:00 – 9:30",
			None,
			EventKind::Plain,
			30.0,
			Some(70.0),
		);
		assert_eq!(narrower.inline, None);
	}

	#[test]
	fn a_tall_event_writes_its_time_under_its_title() {
		let text = label(
			"Write".into(),
			"9:00 – 10:00",
			None,
			EventKind::Plain,
			60.0,
			Some(300.0),
		);
		assert_eq!(text.times, ["9:00 – 10:00"]);
		assert_eq!(text.inline, None);
	}

	#[test]
	fn the_glyph_goes_when_the_title_has_no_room() {
		let wide = label(
			"Run".into(),
			"",
			Some(Glyph::Habit),
			EventKind::Plain,
			60.0,
			Some(200.0),
		);
		assert_eq!(wide.glyph, Some(Glyph::Habit));
		let narrow = label(
			"Run".into(),
			"",
			Some(Glyph::Habit),
			EventKind::Plain,
			60.0,
			Some(40.0),
		);
		assert_eq!(narrow.glyph, None);
	}

	#[test]
	fn a_checkbox_and_buttons_take_from_the_words() {
		let plain = EventKind::Plain.text_width(200.0);
		assert!((plain - (199.0 - 10.0)).abs() < 0.01);
		assert!((EventKind::Check.text_width(200.0) - (plain - 32.0)).abs() < 0.01);
		assert!(EventKind::Block.text_width(200.0) < EventKind::Habit.text_width(200.0));
	}
}

//! Where the day's events sit on the grid and what is written on them,
//! worked out before the webview draws anything.
//!
//! Text is measured in the bundled font (`zenosyne_core::fonts`), which is the
//! font the webview draws it in, and the grid is as wide as it was measured
//! last time. So events can be drawn over one another, as on the desktop,
//! from the first frame, with the same rules the desktop follows.

use dioxus::prelude::*;
use zenosyne_core::calendar::layout::{self, Joined, Overlay, RailSpace, Span, Stacked};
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

pub(crate) fn title_width(title: &str) -> f32 {
	fonts::text_width(title, TITLE_SIZE, TITLE_WEIGHT)
}

const TIME_SIZE: f32 = 12.0;
const TIME_WEIGHT: u16 = 400;
/// The edge drawn around every event, inside its box.
const EDGE: f32 = 0.5;
/// How wide the glyph before a title is.
const GLYPH_SIZE: f32 = 12.0;

/// The room a task's ring takes before its words, as on the Tasks page.
pub(crate) const RING_LANE: f32 = 24.0;
/// A task narrower than this has no ring, and is finished from its menu. The
/// stylesheet writes the same width.
const RING_MIN_WIDTH: f32 = 90.0;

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
		log::warn!("could not save the grid's width: {error}");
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
	/// A time block with Focus and a Plan menu item.
	Block,
	/// A habit with Execute or Executed.
	Habit {
		completed: bool,
	},
	/// A night with Record.
	Night,
	/// A task with its ring.
	Check {
		completed: bool,
	},
	Plain,
}

impl EventKind {
	pub(crate) fn of(timed: &TimedEvent, search: &Search) -> Self {
		let hidden = search.hides_details(&timed.event);
		if hidden {
			Self::Plain
		} else if timed.time_block {
			Self::Block
		} else if timed.event.is_habit() {
			Self::Habit {
				completed: timed.event.completed,
			}
		} else if !hidden && timed.event.details.sleep.is_some() {
			Self::Night
		} else if crate::shows_completion(&timed.event, search) {
			Self::Check {
				completed: timed.event.completed,
			}
		} else {
			Self::Plain
		}
	}

	pub(crate) fn actions(self) -> calendar::timeline_actions::Kind {
		use calendar::timeline_actions::Kind;
		match self {
			Self::Block => Kind::TimeBlock,
			Self::Habit { completed } => Kind::Habit { completed },
			Self::Night => Kind::Sleep,
			Self::Check { completed } => Kind::Task { completed },
			Self::Plain => Kind::Event,
		}
	}

	/// Where the words start, from the event's left edge.
	fn text_left(self, width: f32) -> f32 {
		if self.actions().is_task() && width >= RING_MIN_WIDTH {
			EDGE + RING_LANE
		} else {
			EDGE + look::BLOCK_PADDING
		}
	}

	fn text_width(self, width: f32) -> f32 {
		use calendar::timeline_actions::Kind;
		let actions = match self.actions() {
			Kind::Task { .. } => Kind::Event,
			actions => actions,
		};
		width
			- self.text_left(width)
			- EDGE
			- actions.controls_width(width)
			- look::BLOCK_PADDING_RIGHT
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
				- title_width(&title)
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
	/// Events in paint order, with each trip drawn alongside its event.
	pub order: Vec<usize>,
	/// Parallel to the day's events: its columns, and how far it is stepped
	/// in from the left of them.
	pub events: Vec<Stacked>,
	/// Parallel to the day's trips.
	pub trips: Vec<Stacked>,
	pub event_joins: Vec<Joined>,
	pub trip_joins: Vec<Joined>,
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
	minute_height: f32,
	stacking: Option<(f32, &Facts)>,
) -> Arranged {
	let spans: Vec<_> = timed
		.iter()
		.map(|timed| Span {
			start_min: timed.start_min,
			end_min: timed.end_min,
		})
		.collect();
	let trip_spans: Vec<_> = travel
		.iter()
		.map(|trip| trip.drawn_span(minute_height))
		.collect();
	let packed_spans = layout::spans_with_travel(
		&spans,
		travel
			.iter()
			.zip(&trip_spans)
			.map(|(trip, &span)| (trip.block, span)),
	);
	let repack = packed_spans != spans;
	let rails: Vec<_> = timed.iter().map(|timed| timed.rail).collect();
	let has_rails = rails.contains(&true);
	let priorities: Vec<_> = timed
		.iter()
		.map(|event| {
			if repack || has_rails {
				event.priority
			} else {
				event.column
			}
		})
		.collect();
	let offset = |overlay: &Overlay, rail| {
		let (width, facts) = stacking?;
		overlay_offset(
			timed,
			overlay,
			rail,
			packed_spans[overlay.over].start_min,
			width,
			minute_height,
			facts,
		)
	};
	let mut events = if has_rails {
		layout::pack_with_rails(
			&packed_spans,
			&priorities,
			&rails,
			stacking.is_some(),
			offset,
		)
	} else if stacking.is_some() && layout::any_stackable(&packed_spans) {
		layout::pack_stacked(&packed_spans, &priorities, |overlay| {
			offset(overlay, RailSpace::default())
		})
	} else {
		Vec::new()
	};
	let stacked = events.iter().any(|placed| placed.inset > 0.0);
	if !stacked && !has_rails {
		let packed = if repack {
			layout::pack_prioritized(&packed_spans, &priorities)
		} else {
			timed.iter().map(crate::unstacked_slot).collect()
		};
		events = packed.into_iter().map(Stacked::beside).collect();
	}
	let trips: Vec<_> = travel.iter().map(|trip| events[trip.block]).collect();
	let mut order: Vec<_> = (0..timed.len()).collect();
	if stacked {
		order.sort_by_key(|&index| packed_spans[index].start_min);
	}
	let all_spans: Vec<_> = spans.into_iter().chain(trip_spans).collect();
	let width = stacking
		.filter(|_| stacked || has_rails)
		.map(|(width, _)| width);
	let (event_joins, trip_joins) = joins(&all_spans, &events, &trips, width);
	Arranged {
		order,
		events,
		trips,
		event_joins,
		trip_joins,
	}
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
	rail: RailSpace,
	over_start: i32,
	width: f32,
	minute_height: f32,
	facts: &Facts,
) -> Option<f32> {
	let under = &timed[overlay.under];
	let kind = EventKind::of(under, facts.search);
	let (_, under_width) = Stacked {
		slot: overlay.under_slot,
		inset: overlay.under_inset,
		rail,
	}
	.horizontal(width);
	let height = height_of(under, minute_height);
	let when = (facts.when)(&under.event);
	let text = label(
		crate::shown_title(under, facts.search),
		&when,
		None,
		kind,
		height,
		Some(under_width),
	);
	let top = (over_start - under.start_min) as f32 * minute_height;
	let title_bottom = EDGE + text.top + text.title_taken as f32 * TITLE_LINE;
	let controls_bottom = calendar::timeline_actions::INSET + calendar::timeline_actions::HEIGHT;
	if top < title_bottom.max(controls_bottom) + STACK_CLEARANCE {
		return None;
	}

	let left = kind.text_left(under_width);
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
	let (_, column) = Stacked {
		rail,
		..Stacked::beside(overlay.over_slot)
	}
	.horizontal(width);
	let kept = column - overlay.under_inset - offset;
	(kept >= column * STACK_MIN_SHARE).then_some(offset)
}

/// The corners of the events, then of the trips, that meet another. Corners
/// an event stepped in no longer reaches stay round.
fn joins(
	spans: &[Span],
	events: &[Stacked],
	trips: &[Stacked],
	width: Option<f32>,
) -> (Vec<Joined>, Vec<Joined>) {
	let all: Vec<_> = events.iter().chain(trips).copied().collect();
	let slots: Vec<_> = all.iter().map(|placed| placed.slot).collect();
	let has_rails = all.iter().any(|placed| placed.rail.has_rails());
	let reach = |width| {
		all.iter()
			.map(|placed| {
				let (left, span) = placed.horizontal(width);
				(left, left + span.max(0.0))
			})
			.collect::<Vec<_>>()
	};
	let mut joined = if has_rails {
		if let Some(width) = width {
			layout::joined_reaches(spans, &reach(width))
		} else {
			// Across days of unknown width, only join pieces of matching geometry.
			let mut joined = layout::joined_reaches(spans, &reach(100.0));
			layout::trim_joins(spans, &reach(1000.0), &mut joined);
			joined
		}
	} else {
		layout::joined_corners(spans, &slots)
	};
	if !has_rails && let Some(width) = width {
		layout::trim_joins(spans, &reach(width), &mut joined);
	}
	let trip_joins = joined.split_off(events.len());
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
			Some(136.0),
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
	fn compact_actions_leave_room_for_the_title() {
		let plain = EventKind::Plain.text_width(200.0);
		assert!((plain - (199.0 - 10.0 - 26.0)).abs() < 0.01);
		let task = EventKind::Check { completed: false };
		let ring = RING_LANE - look::BLOCK_PADDING;
		assert!((task.text_width(200.0) - (plain - ring)).abs() < 0.01);
		assert_eq!(task.text_width(80.0), EventKind::Plain.text_width(80.0));
		assert_eq!(
			task.text_width(200.0),
			EventKind::Check { completed: true }.text_width(200.0)
		);
		assert!(
			EventKind::Habit { completed: false }.text_width(200.0)
				> EventKind::Habit { completed: true }.text_width(200.0)
		);
	}
}

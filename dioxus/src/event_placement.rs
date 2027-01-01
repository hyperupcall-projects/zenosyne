//! Where an event or trip goes on the timed grid, and how large it is drawn.

use super::*;

/// Default height of one hour on the timeline, in pixels.
pub(crate) const HOUR_HEIGHT: f32 = 60.0;

/// The shortest an event is drawn, so a finger can land on it.
pub(crate) const EVENT_MIN_HEIGHT: f32 = 22.0;

/// The line heights of an event's title and time in the stylesheet.
pub(crate) const TITLE_LINE: f32 = 16.0;

pub(crate) const TIME_LINE: f32 = 15.0;

/// Scale calendar geometry without scaling fonts or finger targets. The webview
/// updates this variable directly during a pinch, avoiding native round trips.
pub(crate) fn scaled_px(pixels: f32) -> String {
	format!("calc({pixels:.4}px * var(--calendar-zoom, 1))")
}

pub(crate) fn event_height(timed: &TimedEvent, zoom: f32) -> f32 {
	((timed.end_min - timed.start_min) as f32 * HOUR_HEIGHT * zoom / 60.0).max(EVENT_MIN_HEIGHT)
}

/// Where a column starts and how wide its span is, as percentages of the grid.
fn column_position(column: usize, columns: usize, span: usize) -> (f32, f32) {
	let width = 100.0 / columns.max(1) as f32;
	(column as f32 * width, span.max(1) as f32 * width)
}

/// The width of `span` percent of the grid, less the gap and `inset`.
fn stepped_width(span: f32, inset: f32) -> String {
	format!("calc({span:.4}% - {:.2}px)", look::EVENT_GAP + inset)
}

/// Where an event goes on the grid, and what color it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placement {
	/// Its columns, and how far it is stepped in to show what it is drawn over.
	pub(crate) placed: calendar::layout::Stacked,
	pub(crate) joined: calendar::layout::Joined,
	/// How wide the grid is, when known.
	pub(crate) width: Option<f32>,
}

impl Placement {
	/// In the columns `timed` was packed into, beside the others.
	#[cfg(test)]
	pub(crate) fn unstacked(timed: &TimedEvent) -> Self {
		Self {
			placed: calendar::layout::Stacked::beside(unstacked_slot(timed)),
			joined: Default::default(),
			width: None,
		}
	}
}

/// The columns `timed` was packed into.
pub(crate) fn unstacked_slot(timed: &TimedEvent) -> calendar::layout::Packed {
	calendar::layout::Packed {
		column: timed.column,
		columns: timed.columns,
		column_span: timed.column_span,
	}
}

/// Positions an event in its assigned columns and applies its inset.
pub(crate) fn placed_style(
	timed: &TimedEvent,
	placed: calendar::layout::Stacked,
	joined: calendar::layout::Joined,
	search: &Search,
	event_palette: &style::EventPalette,
) -> String {
	let top = scaled_px(timed.start_min as f32 * HOUR_HEIGHT / 60.0);
	let duration = scaled_px((timed.end_min - timed.start_min) as f32 * HOUR_HEIGHT / 60.0);
	let height = format!("max({EVENT_MIN_HEIGHT}px, {duration})");
	let horizontal = timeline_horizontal(placed);
	let color = if search.hides_details(&timed.event) {
		calendar::search::PRIVATE_COLOR
	} else {
		timed.color
	};
	let colors = event_palette.style(color);

	let corners = joined_corners(joined);

	format!("top:{top};height:{height};{horizontal}{corners}{colors}")
}

/// Rails use the same capped track width as the desktop, resolved by CSS
/// against the day column itself rather than the width of the window.
fn timeline_horizontal(placed: calendar::layout::Stacked) -> String {
	let inset = look::EVENT_GAP / 2.0 + placed.inset;
	if !placed.rail.has_rails() {
		let slot = placed.slot;
		let (left, span) = column_position(slot.column, slot.columns, slot.column_span);
		let width = stepped_width(span, placed.inset);
		return format!("left:calc({left:.4}% + {inset}px);width:{width};");
	}
	let ((left, left_lanes), (span, span_lanes)) = placed.rail.fractions(placed.slot);
	let (lane_px, lane_share) = placed.rail.lane_limit();
	let lane = format!("min({lane_px}px, {:.6}%)", lane_share * 100.0);
	let gap = look::EVENT_GAP + placed.inset;
	format!(
		"left:calc({:.6}% + {lane} * {left_lanes} + {inset}px);width:max(0px, calc({:.6}% + {lane} * {span_lanes} - {gap}px));",
		left * 100.0,
		span * 100.0
	)
}

/// Squares the corners where an event meets a neighbour above or below it,
/// so back-to-back events read as one continuous strip.
pub(crate) fn joined_corners(joined: calendar::layout::Joined) -> String {
	// Always reset all four corners. Omitting newly rounded corners can
	// leave a previous square corner behind when the webview patches styles.
	let corners = joined
		.radii(look::EVENT_RADIUS)
		.map(|radius| format!("{radius}px"))
		.join(" ");
	format!("--event-corners:{corners};")
}

/// How tall a trip's box is at `zoom`, as `travel_style` draws it.
pub(crate) fn travel_height(trip: &day::TravelBox, zoom: f32) -> f32 {
	let height = if trip.minutes == 0 {
		look::TRAVEL_LABEL_HEIGHT
	} else {
		(trip.minutes as f32 * HOUR_HEIGHT * zoom / 60.0).max(look::TRAVEL_MIN_HEIGHT)
	};
	height.min(trip.anchor_min as f32 * HOUR_HEIGHT * zoom / 60.0)
}

/// Where a trip's box sits: ending at the start of the event it leads to, in
/// that event's column. It is as tall as the trip takes, though never too
/// short for its rounded corners, or just tall enough for its words while its
/// time isn't known.
pub(crate) fn travel_style(
	trip: &day::TravelBox,
	placed: calendar::layout::Stacked,
	joined: calendar::layout::Joined,
	color: zenosyne_core::Color,
) -> String {
	let height = if trip.minutes == 0 {
		format!("{}px", look::TRAVEL_LABEL_HEIGHT)
	} else {
		let duration = scaled_px(trip.minutes as f32 * HOUR_HEIGHT / 60.0);
		format!("max({}px, {duration})", look::TRAVEL_MIN_HEIGHT)
	};
	let anchor = scaled_px(trip.anchor_min as f32 * HOUR_HEIGHT / 60.0);
	let top = format!("max(0px, calc({anchor} - {height}))");
	let horizontal = timeline_horizontal(placed);
	let background = css_color(color);
	let edge = css_color(look::over(color, look::TRAVEL_EDGE));
	let ink = css_color(calendar::colors::on_color(color));
	let corners = joined_corners(joined);

	format!(
		"top:{top};height:min({height}, {anchor});{horizontal}{corners}background:{background};border-color:{edge};color:{ink};"
	)
}

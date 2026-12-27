//! The small icons along the bottom of a block that say what else it holds:
//! a page for connected notes, then a pin for a location. Their shapes and
//! spacing are shared with the dock and the phone, in
//! [`zenosyne_core::marks`].

use super::*;
use iced::widget::canvas::{LineCap, LineJoin};
use zenosyne_core::marks::{self as look, Step};
pub(super) use zenosyne_core::marks::{Glyph, Mark, marks};

/// Where each icon goes in the bottom-left corner of `bounds`, below text
/// that reaches down to `text_bottom`. The icons are the least important part
/// of a block, so those without room are left out rather than crowding the
/// title or time, or reaching past the block's edge.
pub(super) fn mark_slots(
	bounds: Rectangle,
	text_bottom: f32,
	compact: bool,
	marks: impl Iterator<Item = Mark>,
) -> Vec<(Mark, Rectangle)> {
	let size = if compact {
		look::SIZE_COMPACT
	} else {
		look::SIZE
	};
	let y = bounds.y + bounds.height - look::BOTTOM - size;
	if y < text_bottom + look::CLEARANCE || y < bounds.y {
		return Vec::new();
	}
	let right = bounds.x + bounds.width - BLOCK_PADDING_RIGHT;
	let mut x = bounds.x + BLOCK_PADDING;
	let mut slots = Vec::new();
	for mark in marks {
		if x + size > right {
			break;
		}
		slots.push((
			mark,
			Rectangle::new(Point::new(x, y), Size::new(size, size)),
		));
		x += size + look::GAP;
	}
	slots
}

/// Draws the icons for `note` and `location` in the bottom-left corner of
/// `bounds`, where there is room for them below the text.
pub(super) fn draw_marks(
	frame: &mut Frame,
	bounds: Rectangle,
	text_bottom: f32,
	compact: bool,
	(note, location): (bool, bool),
	ink: Color,
) {
	for (mark, rect) in mark_slots(bounds, text_bottom, compact, marks(note, location)) {
		draw_mark(frame, mark, rect, ink.scale_alpha(0.85));
	}
}

/// Stacks the same icons in the foot of a long event's narrow rail.
pub(super) fn rail_marks(block: &Block, bounds: Rectangle) -> Vec<(Mark, Rectangle)> {
	let marks: Vec<_> = marks(block.note.is_some(), block.location.is_some()).collect();
	let size = look::SIZE;
	let step = size + look::GAP;
	let top = bounds.y + bounds.height - look::BOTTOM - marks.len() as f32 * step;
	if bounds.width < size + 2.0 || top < bounds.y + layout::RAIL_LABEL_TOP + 24.0 {
		return Vec::new();
	}
	marks
		.into_iter()
		.enumerate()
		.map(|(i, mark)| {
			(
				mark,
				Rectangle::new(
					Point::new(bounds.center_x() - size / 2.0, top + i as f32 * step),
					Size::new(size, size),
				),
			)
		})
		.collect()
}

/// One icon, its grid scaled to `rect`.
pub(super) fn draw_mark(frame: &mut Frame, mark: Mark, rect: Rectangle, color: Color) {
	stroke_icon(frame, mark.path(), rect, color, look::STROKE);
}

/// Draws `glyph` in `rect`.
pub(super) fn draw_glyph(frame: &mut Frame, glyph: Glyph, rect: Rectangle, color: Color) {
	if let Some(filled) = glyph.filled() {
		frame.fill(&icon_path(filled, rect), color);
	}
	stroke_icon(frame, glyph.path(), rect, color, look::GLYPH_STROKE);
}

/// `path` on the 24-unit grid, scaled to `rect`.
fn icon_path(path: &str, rect: Rectangle) -> Path {
	let s = rect.width.min(rect.height) / look::GRID;
	let p = |[x, y]: [f32; 2]| Point::new(rect.x + x * s, rect.y + y * s);
	Path::new(|b| {
		for step in look::steps(path) {
			match step {
				Step::Move(x, y) => b.move_to(p([x, y])),
				Step::Line(x, y) => b.line_to(p([x, y])),
				Step::Quad(control, to) => b.quadratic_curve_to(p(control), p(to)),
				Step::Cubic(a, c, to) => b.bezier_curve_to(p(a), p(c), p(to)),
				Step::Close => b.close(),
			}
		}
	})
}

/// Strokes `path`, scaled to `rect`, `stroke` grid units wide.
pub(super) fn stroke_icon(
	frame: &mut Frame,
	path: &str,
	rect: Rectangle,
	color: Color,
	stroke: f32,
) {
	let s = rect.width.min(rect.height) / look::GRID;
	frame.stroke(
		&icon_path(path, rect),
		Stroke::default()
			.with_color(color)
			.with_width((stroke * s).max(1.0))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round),
	);
}

//! Fitting text into event blocks on the canvas.

use super::*;

/// Use the GPU glyph atlas for readable, hinted calendar labels. Software
/// builds retain cached outlines to preserve clipping while scrolling.
pub(super) fn fill_glyphs(frame: &mut Frame, text: impl Into<Text>) {
	#[cfg(feature = "wgpu")]
	frame.fill_text(text);
	#[cfg(not(feature = "wgpu"))]
	text.into()
		.draw_with(|glyph, color| frame.fill(&glyph, color));
}

/// The weight a block's title is written in, so it reads apart from the
/// time under it.
pub(super) const TITLE_FONT: Font = Font {
	weight: iced::font::Weight::Semibold,
	..Font::DEFAULT
};

/// Draws a block's title and the time under it, inside the block.
///
/// A Google summary is free text: it can be longer than the event it names,
/// it can bring its own line breaks, and it can hold a word too wide for the
/// block on its own. The title is broken into the lines that fit and cut
/// short with an ellipsis when there are more of them than the block has
/// room for, so a label never reaches past the edge of the event it belongs
/// to and lands on top of the ones below it.
///
/// Returns how far down the block the text reaches, for what is drawn below.
pub(super) fn draw_block_label(
	frame: &mut Frame,
	bounds: Rectangle,
	title: &str,
	when: &str,
	ink: Color,
	title_size: f32,
	pending: bool,
) -> f32 {
	draw_labelled(frame, bounds, title, when, None, ink, title_size, pending)
}

/// [`draw_block_label`], with `glyph` before the title to say what kind of
/// event it is.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_labelled(
	frame: &mut Frame,
	bounds: Rectangle,
	title: &str,
	when: &str,
	glyph: Option<Glyph>,
	ink: Color,
	title_size: f32,
	pending: bool,
) -> f32 {
	let title_font = crate::ui::controls::pending_font(TITLE_FONT, pending);
	let font = crate::ui::controls::pending_font(Font::DEFAULT, pending);
	let layout = label_layout_with(bounds, title, when, title_size, glyph.is_some());
	let text_width = label_width(bounds);
	if let (Some(glyph), Some(rect)) = (glyph, layout.glyph) {
		draw_glyph(frame, glyph, rect, ink);
	}
	let lines = layout
		.title
		.into_iter()
		.map(|line| (line, title_size, ink, title_font))
		.chain(
			layout
				.inline
				.into_iter()
				.map(|line| (line, title_size, ink, font)),
		)
		.chain(
			layout
				.times
				.into_iter()
				.map(|line| (line, title_size - 1.0, ink, font)),
		);
	for ((content, position), size, color, font) in lines {
		fill_glyphs(
			frame,
			Text {
				content,
				position,
				color,
				size: Pixels(size),
				font,
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Top,
				line_height: text::LineHeight::default(),
				shaping: text::Shaping::Basic,
				max_width: text_width,
			},
		);
	}

	layout.bottom
}

/// Where a block's title and time go, as [`draw_block_label`] draws them.
pub(super) struct LabelLayout {
	/// The title's lines, each with where its top-left corner goes.
	pub(super) title: Vec<(String, Point)>,
	/// The time on the end of the title's only line, on a block too short
	/// for a line of its own: " · 1 – 1:15p".
	pub(super) inline: Option<(String, Point)>,
	/// The time's lines under the title, placed the same way.
	pub(super) times: Vec<(String, Point)>,
	/// Where the glyph before the title goes, when it has one and the title
	/// has room.
	pub(super) glyph: Option<Rectangle>,
	/// How far down the block the text reaches.
	pub(super) bottom: f32,
}

/// The width a block's text is fitted into.
fn label_width(bounds: Rectangle) -> f32 {
	(bounds.width - BLOCK_PADDING - BLOCK_PADDING_RIGHT).max(8.0)
}

/// How wide the glyph before a title written at `title_size` is drawn.
pub(super) fn glyph_size(title_size: f32) -> f32 {
	(title_size - 1.0).round()
}

/// The room the glyph and the gap after it take at the start of a title.
fn glyph_lead(title_size: f32) -> f32 {
	glyph_size(title_size) + zenosyne_core::marks::GLYPH_GAP
}

/// Lays out a block's title and time without drawing them, so what is drawn
/// below them, and found under the pointer there, sits where they end.
#[cfg(test)]
pub(super) fn label_layout(
	bounds: Rectangle,
	title: &str,
	when: &str,
	title_size: f32,
) -> LabelLayout {
	label_layout_with(bounds, title, when, title_size, false)
}

/// [`label_layout`], leaving room before the title for a glyph when
/// `glyph` is set.
pub(super) fn label_layout_with(
	bounds: Rectangle,
	title: &str,
	when: &str,
	title_size: f32,
	glyph: bool,
) -> LabelLayout {
	let when_size = title_size - 1.0;
	let title_line = line_height(title_size);
	let when_line = line_height(when_size);
	let text_width = label_width(bounds);
	let lead = if glyph { glyph_lead(title_size) } else { 0.0 };
	// A block too narrow for the glyph and a few letters goes without it.
	let lead = if text_width - lead < title_size * 2.0 {
		0.0
	} else {
		lead
	};

	let (top, room) = text_room(bounds.height, title_size);
	let title_top = bounds.y + top;

	let lines = fit_lines_in(title, title_size, text_width, room, lead, TITLE_FONT);

	// The time sits under the title, so it has to clear however many lines
	// the title took rather than a fixed one-line offset.
	let title_bottom = title_top + lines.len() as f32 * title_line;
	let mut bottom = if lines.is_empty() {
		bounds.y
	} else {
		title_bottom
	};
	let left = bounds.x + BLOCK_PADDING;
	let glyph = (lead > 0.0 && !lines.is_empty()).then(|| {
		let size = glyph_size(title_size);
		Rectangle::new(
			Point::new(left, title_top + (title_line - size) / 2.0),
			Size::new(size, size),
		)
	});
	let first_end = lines
		.first()
		.map(|line| left + lead + text_width_in(line, title_size, TITLE_FONT));
	let one_line = lines.len() == 1;
	let cut = lines.first().is_some_and(|line| line.ends_with(ELLIPSIS));
	let title = lines
		.into_iter()
		.enumerate()
		.map(|(index, line)| {
			let indent = if index == 0 { lead } else { 0.0 };
			(
				line,
				Point::new(left + indent, title_top + index as f32 * title_line),
			)
		})
		.collect();

	let when_top = title_bottom + BLOCK_GAP;
	let mut times = Vec::new();
	for (index, line) in when.lines().enumerate() {
		let top = when_top + index as f32 * when_line;
		if top + when_line > bounds.y + bounds.height {
			break;
		}
		let Some(when) = time_label(line, when_size, text_width) else {
			continue;
		};
		bottom = top + when_line;
		times.push((when, Point::new(left, top)));
	}

	// Too short for the time under the title, so it follows the title on
	// its line where there is room.
	let inline = match (first_end, when.lines().next()) {
		(Some(end), Some(first)) if times.is_empty() && one_line && !cut => {
			let room = left + text_width - end - text_width_of(INLINE_SEPARATOR, title_size);
			time_label(first, title_size, room).map(|time| {
				(
					format!("{INLINE_SEPARATOR}{time}"),
					Point::new(end, title_top),
				)
			})
		}
		_ => None,
	};

	LabelLayout {
		title,
		inline,
		times,
		glyph,
		bottom,
	}
}

/// What comes between a title and the time after it on the same line.
const INLINE_SEPARATOR: &str = " · ";

/// The time to write under a title, if there is one that fits.
///
/// A block too narrow for the whole range keeps its start time, which is the
/// half that says when the event is.
pub(super) fn time_label(when: &str, size: f32, width: f32) -> Option<String> {
	if text_width_of(when, size) <= width {
		return Some(when.to_owned());
	}

	when.split_once(" – ")
		.filter(|(start, _)| text_width_of(start, size) <= width)
		.map(|(start, _)| start.to_owned())
}

/// The gap above a block's first line of text, and how many lines fit below it.
///
/// The gap shrinks on a short block, so that a line of text still fits inside
/// it rather than hanging over the edge.
pub(super) fn text_room(height: f32, size: f32) -> (f32, usize) {
	let line = line_height(size);
	let top = (height - line).clamp(0.0, BLOCK_TOP);

	(top, ((height - top) / line).floor().max(0.0) as usize)
}

/// The lines of a title that fit in `room` lines of `width`.
///
/// A title that needs more lines than the block has room for is cut short and
/// marked with an ellipsis, so that it stays inside the block.
#[cfg(test)]
pub(super) fn fit_lines(title: &str, size: f32, width: f32, room: usize) -> Vec<String> {
	fit_lines_in(title, size, width, room, 0.0, Font::DEFAULT)
}

/// [`fit_lines`] in `font`, with the first line starting `lead` in.
pub(super) fn fit_lines_in(
	title: &str,
	size: f32,
	width: f32,
	room: usize,
	lead: f32,
	font: Font,
) -> Vec<String> {
	if room == 0 {
		return Vec::new();
	}

	let mut lines = wrap_title_in(title, size, width, lead, font);

	if lines.len() > room {
		lines.truncate(room);
		let last_width = if room == 1 { width - lead } else { width };

		if let Some(last) = lines.last_mut() {
			*last = cut_line_in(last, size, last_width, font);
		}
	}

	lines
}

/// Breaks a title into the lines it takes inside a block `width` wide.
///
/// Words are broken at the character level when they are too wide to sit on a
/// line of their own, so that no line reaches past the edge of the block.
#[cfg(test)]
pub(super) fn wrap_title(title: &str, size: f32, width: f32) -> Vec<String> {
	wrap_title_in(title, size, width, 0.0, Font::DEFAULT)
}

/// [`wrap_title`] in `font`, with the first line starting `lead` in.
fn wrap_title_in(title: &str, size: f32, width: f32, lead: f32, font: Font) -> Vec<String> {
	let measure = |content: &str| text_width_in(content, size, font);
	// A title that fits on one line is the common case, and it costs a single
	// measurement.
	if !title.contains('\n') && measure(title) <= width - lead {
		return vec![title.to_owned()];
	}

	let mut lines = Vec::new();
	// The first line is shorter by the lead.
	let room = |lines: &Vec<String>| {
		if lines.is_empty() {
			width - lead
		} else {
			width
		}
	};

	for source in title.split('\n') {
		let mut line = String::new();

		for word in source.split_whitespace() {
			let candidate = if line.is_empty() {
				word.to_owned()
			} else {
				format!("{line} {word}")
			};

			if measure(&candidate) <= room(&lines) {
				line = candidate;
				continue;
			}

			// The word does not fit on the line being built, so that line is
			// finished off and the word goes on one of its own.
			if !line.is_empty() {
				lines.push(std::mem::take(&mut line));
			}

			if measure(word) <= room(&lines) {
				line = word.to_owned();
				continue;
			}

			// The word is too wide for a line of its own as well, so it is
			// broken up at the character level rather than left to reach past
			// the edge of the block.
			let pieces = break_word_in(word, size, room(&lines), font);
			let last = pieces.len().saturating_sub(1);

			for (index, piece) in pieces.into_iter().enumerate() {
				if index == last {
					line = piece;
				} else {
					lines.push(piece);
				}
			}
		}

		lines.push(line);
	}

	lines
}

/// Breaks a word too wide for a line into the pieces that fit.
fn break_word_in(word: &str, size: f32, width: f32, font: Font) -> Vec<String> {
	let mut pieces = Vec::new();
	let mut piece = String::new();

	for character in word.chars() {
		let candidate = format!("{piece}{character}");

		if !piece.is_empty() && text_width_in(&candidate, size, font) > width {
			pieces.push(std::mem::take(&mut piece));
		}

		piece.push(character);
	}

	if !piece.is_empty() {
		pieces.push(piece);
	}

	pieces
}

/// A line with an ellipsis on the end, cut short enough to fit `width`.
pub(super) fn cut_line(line: &str, size: f32, width: f32) -> String {
	cut_line_in(line, size, width, Font::DEFAULT)
}

pub(super) fn cut_line_in(line: &str, size: f32, width: f32, font: Font) -> String {
	let characters: Vec<char> = line.chars().collect();

	// The longest run of the line that still leaves room for the ellipsis.
	let (mut low, mut high) = (0usize, characters.len());
	while low < high {
		let middle = (low + high).div_ceil(2);
		let candidate: String = characters[..middle].iter().collect();

		if text_width_in(&format!("{candidate}{ELLIPSIS}"), size, font) <= width {
			low = middle;
		} else {
			high = middle - 1;
		}
	}

	let prefix: String = characters[..low].iter().collect();
	format!("{prefix}{ELLIPSIS}")
}

/// A line as it fits `width`, cut short with an ellipsis when it does not.
pub(super) fn fit_line(line: &str, size: f32, width: f32) -> String {
	if text_width_of(line, size) <= width {
		line.to_owned()
	} else {
		cut_line(line, size, width)
	}
}

/// The height of one line of text at `size`.
pub(super) fn line_height(size: f32) -> f32 {
	text::LineHeight::default().to_absolute(Pixels(size)).0
}

/// The width a string takes on a single line.
pub(crate) fn text_width_of(content: &str, size: f32) -> f32 {
	text_width_in(content, size, Font::DEFAULT)
}

/// [`text_width_of`] in bold.
pub(crate) fn bold_text_width_of(content: &str, size: f32) -> f32 {
	text_width_in(
		content,
		size,
		Font {
			weight: iced::font::Weight::Bold,
			..Font::DEFAULT
		},
	)
}

/// [`text_width_of`] in `font`.
pub(super) fn text_width_in(content: &str, size: f32, font: Font) -> f32 {
	use iced::advanced::text::Paragraph as _;

	paragraph_in(content, size, MEASURE_WIDTH, font).min_width()
}

/// A paragraph in `font` laid out for measuring.
///
/// The width is wide enough that nothing wraps, so the paragraph measures the
/// text as it is written rather than as it would be broken up.
fn paragraph_in(
	content: &str,
	size: f32,
	width: f32,
	font: Font,
) -> iced::advanced::graphics::text::Paragraph {
	use iced::advanced::graphics::text::Paragraph;
	use iced::advanced::text::Paragraph as _;

	Paragraph::with_text(iced::advanced::text::Text {
		content,
		bounds: Size::new(width, f32::INFINITY),
		size: Pixels(size),
		line_height: text::LineHeight::default(),
		font,
		align_x: iced::advanced::text::Alignment::Left,
		align_y: iced::alignment::Vertical::Top,
		shaping: text::Shaping::Basic,
		wrapping: text::Wrapping::None,
	})
}

/// Everything the cached geometry is drawn from, so a rebuilt [`Block`] with a
/// different label or shade retraces instead of going stale.
/// The theme's part in the cached grid: invitations are painted in its
/// primary, so a theme change has to retrace them. Nothing when there are none.
pub(super) fn invitation_key(blocks: &[Block], theme: &Theme) -> u64 {
	if !blocks.iter().any(|block| block.invitation) {
		return 0;
	}
	let primary = theme.extended_palette().primary;
	[primary.weak.color, primary.strong.color]
		.iter()
		.flat_map(|color| [color.r, color.g, color.b, color.a])
		.fold(1, |hash: u64, part| {
			hash.wrapping_mul(31).wrapping_add(part.to_bits() as u64)
		})
}

pub(super) fn cache_key(
	blocks: &[Block],
	hour_height: f32,
	gutter: f32,
	compact: bool,
	day_start_hour: u32,
	dragging: Option<usize>,
) -> u64 {
	let mut hash = hour_height.to_bits() as u64;
	hash = hash.wrapping_mul(31).wrapping_add(gutter.to_bits() as u64);
	hash = hash.wrapping_mul(31).wrapping_add(u64::from(compact));
	hash = hash
		.wrapping_mul(31)
		.wrapping_add(u64::from(day_start_hour));
	// Which block is being dragged decides which one the cached grid leaves
	// out, so the grid has to retrace when a drag starts or ends.
	hash = hash
		.wrapping_mul(31)
		.wrapping_add(dragging.map_or(u64::MAX, |index| index as u64));

	for block in blocks {
		hash = hash.wrapping_mul(31).wrapping_add(block.start_min as u64);
		hash = hash.wrapping_mul(31).wrapping_add(block.end_min as u64);
		hash = hash.wrapping_mul(31).wrapping_add(u64::from(block.rail));
		hash = hash.wrapping_mul(31).wrapping_add(block.column as u64);
		hash = hash.wrapping_mul(31).wrapping_add(block.columns as u64);
		hash = hash.wrapping_mul(31).wrapping_add(block.column_span as u64);
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(block.color.r.to_bits() as u64);
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(block.color.g.to_bits() as u64);
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(block.color.b.to_bits() as u64);
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(block.color.a.to_bits() as u64);
		// An unconfirmed write changes the shade, so it has to retrace too.
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.pending || block.unsynced));
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.invitation));
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.note.is_some()))
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.location.is_some()));
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.time_block));
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.habit.is_some()))
			.wrapping_mul(31)
			.wrapping_add(match block.completion {
				None => 0,
				Some(Completion::Habit(false)) => 1,
				Some(Completion::Habit(true)) => 2,
				Some(Completion::Task(false)) => 3,
				Some(Completion::Task(true)) => 4,
			})
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.go_to_bed))
			.wrapping_mul(31)
			.wrapping_add(u64::from(block.sleep));
		for (id, title, minutes) in &block.tasks {
			hash = hash.wrapping_mul(31).wrapping_add(u64::from(*minutes));
			for byte in id.bytes().chain(title.bytes()) {
				hash = hash.wrapping_mul(31).wrapping_add(u64::from(byte));
			}
		}
		for byte in block.title.bytes() {
			hash = hash.wrapping_mul(31).wrapping_add(u64::from(byte));
		}
		for byte in block.when.bytes() {
			hash = hash.wrapping_mul(31).wrapping_add(u64::from(byte));
		}
	}

	hash
}

/// The part of the grid's cache key that comes from the travel boxes.
pub(super) fn travel_key(travel: &[TravelBox]) -> u64 {
	let mut hash = 0u64;

	for trip in travel {
		hash = hash.wrapping_mul(31).wrapping_add(trip.anchor_min as u64);
		hash = hash.wrapping_mul(31).wrapping_add(u64::from(trip.below));
		hash = hash.wrapping_mul(31).wrapping_add(u64::from(trip.minutes));
		hash = hash.wrapping_mul(31).wrapping_add(trip.column as u64);
		hash = hash.wrapping_mul(31).wrapping_add(trip.columns as u64);
		hash = hash.wrapping_mul(31).wrapping_add(trip.column_span as u64);
		hash = hash
			.wrapping_mul(31)
			.wrapping_add(trip.block.map_or(u64::MAX, |index| index as u64));
		for byte in trip.label.bytes() {
			hash = hash.wrapping_mul(31).wrapping_add(u64::from(byte));
		}
	}

	hash
}

/// How far one notch of the wheel zooms.
pub(super) const WHEEL_ZOOM: f32 = 1.12;

/// Wheel notches to apply. Scroll up is positive.
///
/// Pixel deltas from a trackpad are large, so they are scaled down to the
/// same step as a mouse notch. Whichever axis moved more wins, because some
/// mice and desktops report the wheel on the other axis.
pub(super) fn zoom_steps(delta: mouse::ScrollDelta) -> f32 {
	let (x, y, scale) = match delta {
		mouse::ScrollDelta::Lines { x, y } => (x, y, 1.0),
		mouse::ScrollDelta::Pixels { x, y } => (x, y, 1.0 / 60.0),
	};
	let dominant = if x.abs() > y.abs() { x } else { y };
	dominant * scale
}

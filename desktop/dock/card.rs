//! The card beside the strip: a coloured stripe down its left edge, an icon
//! and the title along the top with dots for any overlapping events, then a
//! picture of the event's time (a bar, a block's tasks as a small timeline,
//! or a night) and its details.
//!
//! A card is laid out once into a list of drawing operations, which gives
//! its height, and then painted into an image of exactly that size.

use cosmic_text::{FontSystem, SwashCache, Weight};
use iced::Color;
use tiny_skia::{FillRule, Mask, Path, PathBuilder, Pixmap, Stroke, Transform};

use super::{
	Block, CARD_MARGIN, Control, JOIN_HEIGHT, Layout, Palette, Placed, draw_block, paint_for,
	shaped_width, text_block, text_color,
};
use crate::dock::model::{Body, Card, Icon, Join, Kind, Slot, Stretch, Timeline};

/// Room inside the card's edge.
pub const PADDING: f32 = 12.0;
/// The coloured stripe down the card's left edge.
pub const STRIPE: f32 = 4.0;
/// Where everything inside the card starts, from its left edge.
pub const INSET: f32 = STRIPE + PADDING;
const RADIUS: f32 = 10.0;
const TITLE: f32 = 15.0;
const TEXT: f32 = 12.5;
const SMALL: f32 = 11.0;
const TINY: f32 = 9.0;
const LINE: f32 = 1.3;
const TITLE_ICON: f32 = 16.0;
const ROW_ICON: f32 = 14.0;
/// Space between the parts of a card.
const GAP: f32 = 10.0;
const BAR: f32 = 6.0;
const CHECKBOX: f32 = 13.0;
/// The size of the dot for the event shown, and for the others.
const DOT_ON: f32 = 10.0;
const DOT_OFF: f32 = 8.0;
const DOT_CELL: f32 = 14.0;
const ARROW_CELL: f32 = 16.0;
/// Roughly how tall a minute of a block is, and the tallest the timeline
/// gets before minutes are squeezed.
const PIXELS_PER_MINUTE: f32 = 0.9;
const TIMELINE_ROOM: f32 = 340.0;
const TASK_ROW: f32 = 22.0;
const NEXT_ROW: f32 = 48.0;

/// The events overlapping where a card was opened, as a dot each.
pub struct Dots<'a> {
	/// Each event's colour and title, front to back.
	pub items: Vec<(Color, &'a str)>,
	/// The one the card describes.
	pub selected: usize,
	/// Whether they take clicks, which only a pinned card's do.
	pub interactive: bool,
	/// The control under the pointer.
	pub hovered: Option<Control>,
}

/// What a card needs besides itself.
pub struct Extras<'a> {
	pub dots: Option<&'a Dots<'a>>,
	/// The button that joins the event's call, and whether it is hovered.
	pub join: Option<(&'a Join, bool)>,
	pub now: Option<f32>,
	pub width: f32,
	/// The tallest the card may be. A longer one ends after the last part
	/// that fits.
	pub room: f32,
}

/// Draws `card` into an image of its own, [`CARD_MARGIN`] in from its top
/// left. Returns the image, the card's height, and where its controls went
/// in the image.
pub fn draw(
	font_system: &mut FontSystem,
	swash: &mut SwashCache,
	layout: &Layout,
	palette: &Palette,
	card: &Card,
	extras: &Extras,
) -> Option<(Pixmap, f32, Vec<Placed>)> {
	let mut painter = Painter {
		font_system: &mut *font_system,
		layout,
		palette,
		accent: if card.kind == Kind::Note {
			palette.accent
		} else {
			card.color
		},
		ops: Vec::new(),
		controls: Vec::new(),
		breaks: Vec::new(),
		left: INSET,
		right: (extras.width - PADDING).max(INSET + 10.0),
	};
	let content = painter.card(card, extras);

	// Cut a card too tall for the room after the last part that fits.
	let limit = extras.room - PADDING;
	let end = if content <= limit {
		content
	} else {
		painter
			.breaks
			.iter()
			.copied()
			.filter(|&at| at <= limit)
			.fold(PADDING, f32::max)
	};
	let height = (end + PADDING).min(extras.room).max(0.0);
	let Painter {
		ops,
		mut controls,
		accent,
		..
	} = painter;
	controls.retain(|(_, (_, y, _, h))| y + h <= end);

	let s = layout.scale;
	let mut image = Pixmap::new(
		((extras.width + 2.0 * CARD_MARGIN) * s).ceil().max(1.0) as u32,
		((height + 2.0 * CARD_MARGIN) * s).ceil().max(1.0) as u32,
	)?;
	let at = Transform::from_scale(s, s).pre_translate(CARD_MARGIN, CARD_MARGIN);

	// The card, then its stripe kept inside the rounded corners.
	let outline = rounded(0.0, 0.0, extras.width, height, RADIUS);
	if let Some(outline) = &outline {
		image.fill_path(
			outline,
			&paint_for(palette.card, 1.0),
			FillRule::Winding,
			at,
			None,
		);
		if card.kind != Kind::Note {
			let mut mask = Mask::new(image.width(), image.height())?;
			mask.fill_path(outline, FillRule::Winding, true, at);
			if let Some(stripe) = rect(0.0, 0.0, STRIPE, height) {
				image.fill_path(
					&stripe,
					&paint_for(accent, 1.0),
					FillRule::Winding,
					at,
					Some(&mask),
				);
			}
		}
		let stroke = Stroke {
			width: 1.0,
			..Stroke::default()
		};
		image.stroke_path(outline, &paint_for(palette.border, 1.0), &stroke, at, None);
	}

	for (bottom, op) in ops {
		if bottom > end + 0.5 {
			continue;
		}
		match op {
			Op::Fill(path, color) => {
				image.fill_path(&path, &paint_for(color, 1.0), FillRule::Winding, at, None);
			}
			Op::Stroke(path, color, width) => {
				let stroke = Stroke {
					width,
					line_cap: tiny_skia::LineCap::Round,
					line_join: tiny_skia::LineJoin::Round,
					..Stroke::default()
				};
				image.stroke_path(&path, &paint_for(color, 1.0), &stroke, at, None);
			}
			Op::Text(mut block, x, y) => draw_block(
				&mut image,
				layout,
				font_system,
				swash,
				&mut block,
				x + CARD_MARGIN,
				y + CARD_MARGIN,
			),
		}
	}
	for (_, (x, y, _, _)) in &mut controls {
		*x += CARD_MARGIN;
		*y += CARD_MARGIN;
	}
	Some((image, height, controls))
}

enum Op {
	Fill(Path, Color),
	/// A path stroked with round ends, this many logical pixels wide.
	Stroke(Path, Color, f32),
	Text(Block, f32, f32),
}

/// Lays a card out as drawing operations, in logical pixels from the card's
/// top left.
struct Painter<'a> {
	font_system: &'a mut FontSystem,
	layout: &'a Layout,
	palette: &'a Palette,
	accent: Color,
	/// Each operation with how far down the card it reaches.
	ops: Vec<(f32, Op)>,
	controls: Vec<Placed>,
	/// Where the card may be cut short: after each part.
	breaks: Vec<f32>,
	left: f32,
	right: f32,
}

impl Painter<'_> {
	/// Lays out the whole card and returns how far down its content goes.
	fn card(&mut self, card: &Card, extras: &Extras) -> f32 {
		let mut y = PADDING;
		y = self.header(card, extras.dots, y);
		self.breaks.push(y);

		let now = extras.now;
		let body_top = y + GAP;
		y = match &card.body {
			Body::None => y,
			Body::Track => self.track(card, now, body_top),
			Body::Timeline(timeline) => self.timeline(card, timeline, now, body_top),
			Body::Night { slept, planned } => self.night(slept, planned, body_top),
		};
		self.breaks.push(y);

		if let Some((join, hovered)) = extras.join {
			y = self.join(join, hovered, y + GAP);
			self.breaks.push(y);
		}

		if !card.rows.is_empty() {
			y += GAP - 3.0;
			for row in &card.rows {
				y = self.row(row.icon, &row.text, row.muted, y + 3.0);
				self.breaks.push(y);
			}
		}

		if let Some(hint) = &card.hint {
			let gap = if card.kind == Kind::Note { 2.0 } else { GAP };
			let muted = self.palette.muted;
			let width = self.right - self.left;
			let block = self.wrapped(hint, SMALL, Weight::NORMAL, muted, width);
			let height = block.height;
			self.text(block, self.left, y + gap);
			y += gap + height;
			self.breaks.push(y);
		}
		y
	}

	/// The icon and the title, with the dots on the right when other events
	/// overlap. Returns where it ends.
	fn header(&mut self, card: &Card, dots: Option<&Dots>, y: f32) -> f32 {
		let line = TITLE * LINE;
		let mut right = self.right;
		if let Some(dots) = dots.filter(|dots| dots.items.len() > 1) {
			right = self.dots(dots, y, line) - 8.0;
		}

		let mut x = self.left;
		let middle = y + line / 2.0;
		match card.kind {
			Kind::Note => {}
			Kind::Task { done } => {
				self.checkbox(x, middle - (TITLE_ICON - 1.0) / 2.0, TITLE_ICON - 1.0, done);
				x += TITLE_ICON + 7.0;
			}
			kind => {
				let icon = match kind {
					Kind::Block => Icon::Layers,
					Kind::Habit => Icon::Repeat,
					Kind::Sleep => Icon::Moon,
					_ => Icon::Calendar,
				};
				let muted = self.palette.muted;
				self.icon(icon, x, middle - TITLE_ICON / 2.0, TITLE_ICON, muted);
				x += TITLE_ICON + 7.0;
			}
		}

		let done = matches!(card.kind, Kind::Task { done: true });
		let ink = if done {
			self.palette.muted
		} else {
			self.palette.text
		};
		let block = self.line(&card.title, TITLE, Weight::BOLD, ink, right - x);
		if done {
			let width = shaped_width(&block, self.layout);
			self.strike(x, y, width, TITLE, ink);
		}
		self.text(block, x, y);
		y + line
	}

	/// `‹ ● ● ›` against the right edge, level with the title. Returns where
	/// they start.
	fn dots(&mut self, dots: &Dots, y: f32, line: f32) -> f32 {
		let count = dots.items.len() as f32;
		let width = 2.0 * ARROW_CELL + count * DOT_CELL;
		let left = self.right - width + 4.0;
		let middle = y + line / 2.0;
		let cell = |x: f32, w: f32| (x, middle - 10.0, w, 20.0);
		let hovered = |control| dots.interactive && dots.hovered == Some(control);

		let mut x = left;
		for (control, step) in [(Control::Prev, -1.0), (Control::Next, 1.0)] {
			let at = if step < 0.0 {
				x
			} else {
				x + width - ARROW_CELL
			};
			let ink = if hovered(control) {
				self.palette.text
			} else {
				self.palette.muted
			};
			let centre = at + ARROW_CELL / 2.0;
			let (tip, tail) = (centre + 2.5 * step, centre - 2.5 * step);
			self.polyline(
				&[(tail, middle - 4.5), (tip, middle), (tail, middle + 4.5)],
				ink,
				1.6,
			);
			if dots.interactive {
				self.controls.push((control, cell(at, ARROW_CELL)));
			}
		}

		x += ARROW_CELL;
		for (index, &(color, _)) in dots.items.iter().enumerate() {
			let centre = x + DOT_CELL / 2.0;
			if hovered(Control::Tab(index)) {
				let halo = mix(self.palette.text, self.palette.card, 0.1);
				self.circle(centre, middle, DOT_CELL / 2.0, halo);
			}
			let (size, fill) = if index == dots.selected {
				(DOT_ON, color)
			} else {
				(DOT_OFF, mix(color, self.palette.card, 0.45))
			};
			self.circle(centre, middle, size / 2.0, fill);
			if dots.interactive {
				self.controls.push((Control::Tab(index), cell(x, DOT_CELL)));
			}
			x += DOT_CELL;
		}
		left
	}

	/// A bar from the start to the end, filled up to now, with the time left
	/// written between now and the end.
	fn track(&mut self, card: &Card, now: Option<f32>, y: f32) -> f32 {
		let (start, end) = (card.start_min as f32, card.end_min as f32);
		let (left, right) = (self.left, self.right);
		let width = right - left;
		let progress = match now {
			Some(now) if end > start => ((now - start) / (end - start)).clamp(0.0, 1.0),
			_ => 0.0,
		};
		let trough = mix(self.accent, self.palette.card, 0.25);
		self.fill_rounded((left, y, width, BAR), BAR / 2.0, trough);
		if progress > 0.0 {
			let filled = (width * progress).max(BAR);
			self.fill_rounded((left, y, filled, BAR), BAR / 2.0, self.accent);
		}
		let during = now.filter(|&now| start <= now && now < end);
		let now_x = left + width * progress;
		if during.is_some() {
			self.fill_rounded(
				(now_x - 1.0, y - 3.0, 2.0, BAR + 6.0),
				1.0,
				self.palette.now,
			);
		}

		let labels = y + BAR + 5.0;
		let muted = self.palette.muted;
		let first = self.line(&card.start_label, SMALL, Weight::NORMAL, muted, width / 3.0);
		let last = self.line(&card.end_label, SMALL, Weight::NORMAL, muted, width / 3.0);
		let first_w = shaped_width(&first, self.layout);
		let last_w = shaped_width(&last, self.layout);
		let height = first.height;
		self.text(first, left, labels);
		self.text(last, right - last_w, labels);

		// Between the two ends: the time left while it runs, centred in what
		// is left of the bar; how long until it starts; or how long it is.
		let (middle, ink, weight, centre) = match (now, during) {
			(_, Some(now)) => (
				format!("{} left", duration((end - now).ceil() as i32)),
				self.palette.text,
				Weight::SEMIBOLD,
				(now_x + right) / 2.0,
			),
			(Some(now), None) if now < start => (
				format!("in {}", duration((start - now).ceil() as i32)),
				muted,
				Weight::NORMAL,
				(left + right) / 2.0,
			),
			_ => (
				duration(card.end_min - card.start_min),
				muted,
				Weight::NORMAL,
				(left + right) / 2.0,
			),
		};
		let (from, to) = (left + first_w + 8.0, right - last_w - 8.0);
		let block = self.line(&middle, SMALL, weight, ink, (to - from).max(0.0));
		let middle_w = shaped_width(&block, self.layout);
		if middle_w <= to - from {
			let x = (centre - middle_w / 2.0).clamp(from, to - middle_w);
			self.text(block, x, labels);
		}
		labels + height
	}

	/// A recorded night: the plan and the sleep as two bars on one scale.
	fn night(&mut self, slept: &Stretch, planned: &Stretch, y: f32) -> f32 {
		let muted = self.palette.muted;
		let names = [
			self.line("Planned", SMALL, Weight::NORMAL, muted, 80.0),
			self.line("Slept", SMALL, Weight::NORMAL, muted, 80.0),
		];
		let name_w = names
			.iter()
			.map(|name| shaped_width(name, self.layout))
			.fold(0.0, f32::max);
		let lane_h = SMALL * LINE;
		let bar_x = self.left + name_w + 8.0;
		let bar_w = (self.right - bar_x).max(1.0);
		let early = slept.start_min.min(planned.start_min);
		let late = slept.end_min.max(planned.end_min);
		let span = (late - early).max(1) as f32;
		let along = |minute: i32| bar_x + (minute - early) as f32 / span * bar_w;

		let mut top = y;
		let lanes = [
			(planned, mix(self.accent, self.palette.card, 0.35)),
			(slept, self.accent),
		];
		for (name, (stretch, fill)) in names.into_iter().zip(lanes) {
			self.text(name, self.left, top);
			let middle = top + lane_h / 2.0;
			let trough = mix(self.palette.text, self.palette.card, 0.07);
			self.fill_rounded((bar_x, middle - 3.5, bar_w, 7.0), 3.5, trough);
			let (from, to) = (along(stretch.start_min), along(stretch.end_min));
			self.fill_rounded((from, middle - 3.5, (to - from).max(7.0), 7.0), 3.5, fill);
			top += lane_h + 3.0;
		}

		let first = if slept.start_min <= planned.start_min {
			&slept.start_label
		} else {
			&planned.start_label
		};
		let last = if slept.end_min >= planned.end_min {
			&slept.end_label
		} else {
			&planned.end_label
		};
		let first = self.line(first, SMALL, Weight::NORMAL, muted, bar_w / 3.0);
		let last = self.line(last, SMALL, Weight::NORMAL, muted, bar_w / 3.0);
		let last_w = shaped_width(&last, self.layout);
		let first_w = shaped_width(&first, self.layout);
		let height = first.height;
		self.text(first, bar_x, top);
		self.text(last, self.right - last_w, top);
		let summary = format!(
			"{} of {}",
			duration(slept.end_min - slept.start_min),
			duration(planned.end_min - planned.start_min)
		);
		let (from, to) = (bar_x + first_w + 8.0, self.right - last_w - 8.0);
		let block = self.line(&summary, SMALL, Weight::NORMAL, muted, (to - from).max(0.0));
		let width = shaped_width(&block, self.layout);
		if width <= to - from {
			self.text(block, from + (to - from - width) / 2.0, top);
		}
		top + height
	}

	/// A block's tasks down a rail at their times, sized by length, with the
	/// next one to do in a tinted box and a red line at now. Tasks that run
	/// past the block's end turn the rail red there.
	fn timeline(&mut self, card: &Card, timeline: &Timeline, now: Option<f32>, y: f32) -> f32 {
		struct Row<'a> {
			start: i32,
			minutes: i32,
			label: &'a str,
			task: Option<&'a Slot>,
		}
		let (start, end) = (card.start_min, card.end_min);
		let finish = timeline.finish_min;
		let over = finish - end;
		let mut rows: Vec<Row> = timeline
			.tasks
			.iter()
			.map(|task| Row {
				start: task.start_min,
				minutes: task.minutes.max(1),
				label: &task.start_label,
				task: Some(task),
			})
			.collect();
		if finish < end {
			rows.push(Row {
				start: finish,
				minutes: end - finish,
				label: if timeline.tasks.is_empty() {
					&card.start_label
				} else {
					&timeline.finish_label
				},
				task: None,
			});
		}
		let next = timeline.tasks.iter().position(|task| !task.done);
		let end_label = if over > 0 {
			&timeline.finish_label
		} else {
			&card.end_label
		};

		// The times sit in a column just wide enough for the widest, so the
		// tasks get the rest.
		let muted = self.palette.muted;
		let red = self.palette.now;
		let mut times: Vec<Block> = rows
			.iter()
			.map(|row| self.line(row.label, SMALL, Weight::NORMAL, muted, 80.0))
			.collect();
		let (end_ink, end_weight) = if over > 0 {
			(red, Weight::SEMIBOLD)
		} else {
			(muted, Weight::NORMAL)
		};
		let end_time = self.line(end_label, SMALL, end_weight, end_ink, 80.0);
		let column = times
			.iter()
			.chain([&end_time])
			.map(|time| shaped_width(time, self.layout))
			.fold(0.0, f32::max);
		let rail_x = self.left + column + 5.0;
		let rail_centre = rail_x + 6.0;
		let label_x = rail_x + 12.0 + 6.0;

		let least = |index: usize| {
			if Some(index) == next {
				NEXT_ROW
			} else {
				TASK_ROW
			}
		};
		let heights = |per_minute: f32| -> Vec<f32> {
			rows.iter()
				.enumerate()
				.map(|(index, row)| (row.minutes as f32 * per_minute).max(least(index)))
				.collect()
		};
		let mut per_minute = PIXELS_PER_MINUTE;
		let mut sizes = heights(per_minute);
		while sizes.iter().sum::<f32>() > TIMELINE_ROOM && per_minute > 0.1 {
			per_minute *= 0.8;
			sizes = heights(per_minute);
		}

		let mut top = y + 2.0;
		let mut now_y = None;
		for (index, (row, height)) in rows.iter().zip(sizes).enumerate() {
			let time = std::mem::replace(&mut times[index], self.empty());
			let time_w = shaped_width(&time, self.layout);
			self.text(time, rail_x - 5.0 - time_w, top - 2.0);
			if let Some(now) = now
				&& row.start as f32 <= now
				&& now < (row.start + row.minutes) as f32
			{
				now_y = Some(top + (now - row.start as f32) / row.minutes as f32 * height);
			}

			match row.task {
				None => {
					let line = mix(self.palette.text, self.palette.card, 0.25);
					self.dashed(rail_centre, top + 1.0, top + height - 1.0, line);
					let label = if timeline.tasks.is_empty() {
						format!("No tasks yet · {} free", duration(row.minutes))
					} else {
						format!("{} free", duration(row.minutes))
					};
					let block =
						self.line(&label, SMALL, Weight::NORMAL, muted, self.right - label_x);
					self.text(block, label_x, top + 1.0);
				}
				Some(task) => {
					let is_next = Some(index) == next;
					self.rail(
						(rail_centre, top, height),
						(row.start, row.minutes, end),
						task.done || is_next,
						is_next,
					);
					if is_next {
						let heading = next_heading(task, now);
						self.next_task(task, &heading, (label_x, top, height));
					} else {
						self.task(task, label_x, top);
					}
				}
			}
			top += height;
		}

		// The end: the block's end, or in red when the tasks run past it, by
		// how much. While the block runs, how long it has left.
		let end_w = shaped_width(&end_time, self.layout);
		let end_height = end_time.height;
		self.text(end_time, rail_x - 5.0 - end_w, top - 2.0);
		if let Some(now) = now
			&& (start as f32) <= now
			&& now < end.max(finish) as f32
			&& now_y.is_none()
		{
			now_y = Some(top);
		}
		let width = self.right - label_x;
		if over > 0 {
			let block = self.line(
				&format!("{} over", duration(over)),
				SMALL,
				Weight::SEMIBOLD,
				red,
				width,
			);
			let over_w = shaped_width(&block, self.layout);
			self.text(block, label_x, top - 2.0);
			let ends = format!("· block ends {}", card.end_label);
			let rest = width - over_w - 5.0;
			if rest > 20.0 {
				let block = self.line(&ends, SMALL, Weight::NORMAL, muted, rest);
				self.text(block, label_x + over_w + 5.0, top - 2.0);
			}
		} else if let Some(now) = now.filter(|&now| start as f32 <= now && now < end as f32) {
			let left = format!("{} left", duration((end as f32 - now).ceil() as i32));
			let ink = self.palette.text;
			let block = self.line(&left, SMALL, Weight::SEMIBOLD, ink, width);
			self.text(block, label_x, top - 2.0);
		}
		top += end_height - 2.0;

		if let Some(now_y) = now_y {
			let red = self.palette.now;
			let line = (
				self.left - 2.0,
				now_y - 1.0,
				rail_centre - self.left + 2.0,
				2.0,
			);
			self.fill_rounded(line, 1.0, red);
			self.circle(rail_centre, now_y, 4.0, red);
		}

		if !timeline.tasks.is_empty() && next.is_none() {
			top += 6.0;
			let count = timeline.tasks.len();
			let done = if count == 1 {
				"The task is done".to_owned()
			} else {
				format!("All {count} tasks done")
			};
			top = self.row(Icon::Check, &done, true, top);
		}
		top
	}

	/// One task's stretch of the rail: solid once done or when next, pale
	/// otherwise, red past the block's `end`.
	fn rail(
		&mut self,
		(centre, top, height): (f32, f32, f32),
		(start, minutes, end): (i32, i32, i32),
		strong: bool,
		is_next: bool,
	) {
		let width = if is_next { 6.0 } else { 4.0 };
		let (top, height) = (top + 1.0, (height - 2.0).max(1.0));
		if is_next {
			let halo = mix(self.accent, self.palette.card, 0.3);
			let rect = (
				centre - width / 2.0 - 2.0,
				top - 2.0,
				width + 4.0,
				height + 4.0,
			);
			self.fill_rounded(rect, width / 2.0 + 2.0, halo);
		}
		let base = if strong {
			self.accent
		} else {
			mix(self.accent, self.palette.card, 0.4)
		};
		let rect = (centre - width / 2.0, top, width, height);
		self.fill_rounded(rect, width / 2.0, base);
		if start + minutes > end {
			let cut = ((end - start).max(0) as f32 / minutes as f32 * height).min(height);
			let red = (centre - width / 2.0, top + cut, width, height - cut);
			let radius = if cut > 0.0 { 0.0 } else { width / 2.0 };
			let path = corners(red, [radius, radius, width / 2.0, width / 2.0]);
			self.push_fill(path, top + height, self.palette.now);
		}
	}

	/// A task's row: its checkbox, name, and length on the right.
	fn task(&mut self, task: &Slot, x: f32, top: f32) {
		let line = TEXT * LINE;
		self.checkbox(x, top + (line - CHECKBOX) / 2.0, CHECKBOX, task.done);
		self.task_name(task, x + CHECKBOX + 6.0, top, Weight::NORMAL);
	}

	fn task_name(&mut self, task: &Slot, x: f32, top: f32, weight: Weight) {
		let muted = self.palette.muted;
		let length = self.line(&duration(task.minutes), SMALL, Weight::NORMAL, muted, 60.0);
		let length_w = shaped_width(&length, self.layout);
		let line = TEXT * LINE;
		self.text(
			length,
			self.right - length_w,
			top + (line - SMALL * LINE) / 2.0,
		);

		let ink = if task.done { muted } else { self.palette.text };
		let room = self.right - length_w - 6.0 - x;
		let name = self.line(&task.title, TEXT, weight, ink, room);
		if task.done {
			let width = shaped_width(&name, self.layout);
			self.strike(x, top, width, TEXT, ink);
		}
		self.text(name, x, top);
	}

	/// The next task to do, in a box tinted with the block's colour, under a
	/// heading that says when it is.
	fn next_task(&mut self, task: &Slot, heading: &str, (x, top, height): (f32, f32, f32)) {
		let tint = mix(self.accent, self.palette.card, 0.22);
		let boxed = (x - 4.0, top, self.right - x + 6.0, height - 3.0);
		self.fill_rounded(boxed, 6.0, tint);
		let ink = mix(self.palette.text, self.accent, 0.62);
		let heading = self.line(heading, TINY, Weight::BOLD, ink, self.right - x);
		let heading_h = heading.height;
		let content = heading_h + 1.0 + TEXT * LINE;
		let first = top + ((height - 3.0 - content) / 2.0).max(3.0);
		self.text(heading, x + 3.0, first);
		let row = first + heading_h + 1.0;
		let line = TEXT * LINE;
		self.checkbox(x + 3.0, row + (line - CHECKBOX) / 2.0, CHECKBOX, false);
		let right = self.right;
		self.right -= 4.0;
		self.task_name(task, x + 3.0 + CHECKBOX + 6.0, row, Weight::SEMIBOLD);
		self.right = right;
	}

	/// A detail: an icon and text that wraps.
	fn row(&mut self, icon: Icon, text: &str, muted: bool, y: f32) -> f32 {
		let ink = if muted {
			self.palette.muted
		} else {
			self.palette.text
		};
		let x = self.left + ROW_ICON + 8.0;
		let block = self.wrapped(text, TEXT * 0.96, Weight::NORMAL, ink, self.right - x);
		let height = block.height;
		let first = TEXT * 0.96 * LINE;
		let muted = self.palette.muted;
		self.icon(
			icon,
			self.left,
			y + (first - ROW_ICON) / 2.0,
			ROW_ICON,
			muted,
		);
		self.text(block, x, y);
		y + height
	}

	/// The button that joins the call.
	fn join(&mut self, join: &Join, hovered: bool, y: f32) -> f32 {
		let rect = (self.left, y, self.right - self.left, JOIN_HEIGHT);
		let fill = Color {
			a: if hovered { 1.0 } else { 0.85 },
			..self.palette.accent
		};
		self.fill_rounded(rect, 6.0, fill);
		let ink = self.palette.background;
		let block = self.line(&join.label, TEXT, Weight::BOLD, ink, rect.2 - 12.0);
		let width = shaped_width(&block, self.layout);
		let top = y + (JOIN_HEIGHT - block.height) / 2.0;
		self.text(block, self.left + (rect.2 - width) / 2.0, top);
		self.controls.push((Control::Join, rect));
		y + JOIN_HEIGHT
	}

	fn checkbox(&mut self, x: f32, y: f32, size: f32, done: bool) {
		let radius = size * 0.24;
		if done {
			self.fill_rounded((x, y, size, size), radius, self.accent);
			let k = size / 13.0;
			let points = [
				(x + 3.2 * k, y + 6.8 * k),
				(x + 5.6 * k, y + 9.2 * k),
				(x + 9.9 * k, y + 4.2 * k),
			];
			self.polyline(&points, on(self.accent), 1.7 * k);
		} else {
			let inset = 0.75;
			let outline = rounded(
				x + inset,
				y + inset,
				size - 2.0 * inset,
				size - 2.0 * inset,
				radius,
			);
			let muted = self.palette.muted;
			self.push_stroke(outline, y + size, muted, 1.5);
		}
	}

	fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, ink: Color) {
		let path = icon_path(icon).and_then(|path| {
			path.transform(Transform::from_scale(size / 24.0, size / 24.0).post_translate(x, y))
		});
		self.push_stroke(path, y + size, ink, (size / 24.0 * 2.0).max(1.25));
	}

	fn strike(&mut self, x: f32, top: f32, width: f32, size: f32, ink: Color) {
		let y = top + size * LINE * 0.55;
		self.fill_rounded((x, y - 0.5, width, 1.0), 0.0, ink);
	}

	/// A dashed vertical line, two pixels wide.
	fn dashed(&mut self, x: f32, from: f32, to: f32, ink: Color) {
		let mut y = from;
		while y < to {
			let length = 3.0f32.min(to - y);
			self.fill_rounded((x - 1.0, y, 2.0, length), 0.0, ink);
			y += 6.0;
		}
	}

	fn polyline(&mut self, points: &[(f32, f32)], ink: Color, width: f32) {
		let mut path = PathBuilder::new();
		let Some(&(x, y)) = points.first() else {
			return;
		};
		path.move_to(x, y);
		for &(x, y) in &points[1..] {
			path.line_to(x, y);
		}
		let bottom = points.iter().map(|&(_, y)| y).fold(f32::MIN, f32::max);
		self.push_stroke(path.finish(), bottom, ink, width);
	}

	fn circle(&mut self, x: f32, y: f32, radius: f32, fill: Color) {
		self.push_fill(PathBuilder::from_circle(x, y, radius), y + radius, fill);
	}

	fn fill_rounded(&mut self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, fill: Color) {
		self.push_fill(rounded(x, y, w, h, radius), y + h, fill);
	}

	fn push_fill(&mut self, path: Option<Path>, bottom: f32, fill: Color) {
		if let Some(path) = path {
			self.ops.push((bottom, Op::Fill(path, fill)));
		}
	}

	fn push_stroke(&mut self, path: Option<Path>, bottom: f32, ink: Color, width: f32) {
		if let Some(path) = path {
			self.ops.push((bottom, Op::Stroke(path, ink, width)));
		}
	}

	fn text(&mut self, block: Block, x: f32, y: f32) {
		let bottom = y + block.height;
		self.ops.push((bottom, Op::Text(block, x, y)));
	}

	/// A block of text that wraps at `width`.
	fn wrapped(&mut self, text: &str, size: f32, weight: Weight, ink: Color, width: f32) -> Block {
		let color = text_color(ink);
		text_block(
			self.font_system,
			self.layout,
			text,
			size,
			weight,
			color,
			width.max(1.0),
		)
	}

	/// One line of text, cut short with an ellipsis to fit `width`.
	fn line(&mut self, text: &str, size: f32, weight: Weight, ink: Color, width: f32) -> Block {
		let fits = |painter: &mut Self, text: &str| {
			let block = painter.wrapped(text, size, weight, ink, 100_000.0);
			let fits = shaped_width(&block, painter.layout) <= width;
			(block, fits)
		};
		let (block, whole) = fits(self, text);
		if whole {
			return block;
		}
		// The longest start of the text that fits with an ellipsis.
		let chars: Vec<char> = text.chars().collect();
		let (mut low, mut high) = (0, chars.len());
		while low < high {
			let middle = (low + high).div_ceil(2);
			let short = shortened(&chars, middle);
			if fits(self, &short).1 {
				low = middle;
			} else {
				high = middle - 1;
			}
		}
		fits(self, &shortened(&chars, low)).0
	}

	fn empty(&mut self) -> Block {
		self.wrapped("", SMALL, Weight::NORMAL, self.palette.muted, 1.0)
	}
}

fn shortened(chars: &[char], count: usize) -> String {
	let mut short: String = chars[..count]
		.iter()
		.collect::<String>()
		.trim_end()
		.to_owned();
	short.push('…');
	short
}

/// What the next task's box is headed: whether it is under way, how soon
/// it starts, or how far behind it is.
fn next_heading(task: &Slot, now: Option<f32>) -> String {
	let (start, end) = (
		task.start_min as f32,
		(task.start_min + task.minutes) as f32,
	);
	let heading = match now {
		Some(now) if start <= now && now < end => {
			format!("Now · {} left", duration((end - now).ceil() as i32))
		}
		Some(now) if now < start => {
			format!("Next up · in {}", duration((start - now).ceil() as i32))
		}
		Some(now) => format!("Next up · {} behind", duration((now - end).floor() as i32)),
		None => "Next up".to_owned(),
	};
	heading.to_uppercase()
}

/// "45m", "2h" or "1h 5m".
pub fn duration(minutes: i32) -> String {
	let minutes = minutes.max(0);
	match (minutes / 60, minutes % 60) {
		(0, rest) => format!("{rest}m"),
		(hours, 0) => format!("{hours}h"),
		(hours, rest) => format!("{hours}h {rest}m"),
	}
}

/// `a` laid over `b` at `share` of its strength.
fn mix(a: Color, b: Color, share: f32) -> Color {
	let blend = |a: f32, b: f32| a * share + b * (1.0 - share);
	Color {
		r: blend(a.r, b.r),
		g: blend(a.g, b.g),
		b: blend(a.b, b.b),
		a: 1.0,
	}
}

/// Dark or light, whichever reads on `background`.
fn on(background: Color) -> Color {
	let light = |c: f32| c.powf(2.2);
	let luminance =
		0.2126 * light(background.r) + 0.7152 * light(background.g) + 0.0722 * light(background.b);
	if luminance > 0.4 {
		Color::from_rgb8(0x1d, 0x23, 0x2b)
	} else {
		Color::WHITE
	}
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
	tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect)
}

fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
	corners((x, y, w, h), [radius; 4])
}

/// A rectangle whose corners, clockwise from the top left, are rounded by
/// `radii`, in logical pixels.
fn corners((x, y, w, h): (f32, f32, f32, f32), radii: [f32; 4]) -> Option<Path> {
	if w <= 0.0 || h <= 0.0 {
		return None;
	}
	let [tl, tr, br, bl] = radii.map(|r| r.min(w / 2.0).min(h / 2.0).max(0.0));
	let mut path = PathBuilder::new();
	path.move_to(x + tl, y);
	path.line_to(x + w - tr, y);
	path.quad_to(x + w, y, x + w, y + tr);
	path.line_to(x + w, y + h - br);
	path.quad_to(x + w, y + h, x + w - br, y + h);
	path.line_to(x + bl, y + h);
	path.quad_to(x, y + h, x, y + h - bl);
	path.line_to(x, y + tl);
	path.quad_to(x, y, x + tl, y);
	path.close();
	path.finish()
}

/// Adds a circular arc around `(cx, cy)` from angle `from` to `to`, in
/// radians, clockwise on screen when `to` is larger. The path must already
/// be at the arc's start.
fn arc(path: &mut PathBuilder, (cx, cy): (f32, f32), radius: f32, from: f32, to: f32) {
	let sweep = to - from;
	let pieces = (sweep.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
	let step = sweep / pieces as f32;
	let k = 4.0 / 3.0 * (step / 4.0).tan();
	for piece in 0..pieces {
		let a = from + step * piece as f32;
		let b = a + step;
		let (sa, ca) = a.sin_cos();
		let (sb, cb) = b.sin_cos();
		path.cubic_to(
			cx + radius * (ca - k * sa),
			cy + radius * (sa + k * ca),
			cx + radius * (cb + k * sb),
			cy + radius * (sb - k * cb),
			cx + radius * cb,
			cy + radius * sb,
		);
	}
}

/// A line icon on a 24 by 24 grid, to be stroked.
fn icon_path(icon: Icon) -> Option<Path> {
	use std::f32::consts::PI;
	let mut p = PathBuilder::new();
	let line = |p: &mut PathBuilder, points: &[(f32, f32)]| {
		p.move_to(points[0].0, points[0].1);
		for &(x, y) in &points[1..] {
			p.line_to(x, y);
		}
	};
	let rounded_rect = |p: &mut PathBuilder, (x, y, w, h): (f32, f32, f32, f32), r: f32| {
		p.move_to(x + r, y);
		p.line_to(x + w - r, y);
		p.quad_to(x + w, y, x + w, y + r);
		p.line_to(x + w, y + h - r);
		p.quad_to(x + w, y + h, x + w - r, y + h);
		p.line_to(x + r, y + h);
		p.quad_to(x, y + h, x, y + h - r);
		p.line_to(x, y + r);
		p.quad_to(x, y, x + r, y);
		p.close();
	};
	match icon {
		Icon::Calendar => {
			rounded_rect(&mut p, (3.0, 5.0, 18.0, 16.0), 2.5);
			line(&mut p, &[(3.0, 10.0), (21.0, 10.0)]);
			line(&mut p, &[(8.0, 3.0), (8.0, 7.0)]);
			line(&mut p, &[(16.0, 3.0), (16.0, 7.0)]);
		}
		Icon::Layers => {
			line(
				&mut p,
				&[(12.0, 3.0), (21.0, 8.0), (12.0, 13.0), (3.0, 8.0)],
			);
			p.close();
			line(&mut p, &[(3.0, 12.5), (12.0, 17.5), (21.0, 12.5)]);
			line(&mut p, &[(3.0, 16.5), (12.0, 21.5), (21.0, 16.5)]);
		}
		Icon::Repeat => {
			line(&mut p, &[(17.0, 2.5), (20.5, 6.0), (17.0, 9.5)]);
			p.move_to(3.5, 11.0);
			p.line_to(3.5, 9.5);
			p.quad_to(3.5, 6.0, 7.0, 6.0);
			p.line_to(20.5, 6.0);
			line(&mut p, &[(7.0, 21.5), (3.5, 18.0), (7.0, 14.5)]);
			p.move_to(20.5, 13.0);
			p.line_to(20.5, 14.5);
			p.quad_to(20.5, 18.0, 17.0, 18.0);
			p.line_to(3.5, 18.0);
		}
		Icon::Moon => {
			// What is left of one circle with another taken out of its
			// top right.
			let (outer, r1): ((f32, f32), f32) = ((11.0, 13.0), 8.5);
			let (inner, r2): ((f32, f32), f32) = ((17.0, 7.0), 7.0);
			let (dx, dy) = (inner.0 - outer.0, inner.1 - outer.1);
			let d = (dx * dx + dy * dy).sqrt();
			let towards = dy.atan2(dx);
			let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
			let spread = (a / r1).clamp(-1.0, 1.0).acos();
			let (start, end) = (towards + spread, towards + 2.0 * PI - spread);
			let at = |angle: f32| (outer.0 + r1 * angle.cos(), outer.1 + r1 * angle.sin());
			let (sx, sy) = at(start);
			let (ex, ey) = at(end);
			p.move_to(sx, sy);
			arc(&mut p, outer, r1, start, end);
			// Back along the inner circle, the short way, inside the outer.
			let from = (ey - inner.1).atan2(ex - inner.0);
			let mut to = (sy - inner.1).atan2(sx - inner.0);
			let away = towards + PI;
			let mid = |from: f32, to: f32| (from + to) / 2.0;
			let distance = |angle: f32| {
				let delta = (angle - away).rem_euclid(2.0 * PI);
				delta.min(2.0 * PI - delta)
			};
			if to < from {
				to += 2.0 * PI;
			}
			// Either way round; take the one through the side facing out.
			if distance(mid(from, to)) > distance(mid(from, to - 2.0 * PI)) {
				to -= 2.0 * PI;
			}
			arc(&mut p, inner, r2, from, to);
			p.close();
		}
		Icon::User => {
			p.push_circle(12.0, 8.0, 4.0);
			p.move_to(4.0, 21.0);
			p.cubic_to(4.0, 17.0, 7.6, 15.0, 12.0, 15.0);
			p.cubic_to(16.4, 15.0, 20.0, 17.0, 20.0, 21.0);
		}
		Icon::Users => {
			p.push_circle(9.0, 8.0, 3.5);
			p.move_to(2.5, 20.0);
			p.cubic_to(2.5, 16.5, 5.4, 14.5, 9.0, 14.5);
			p.cubic_to(12.6, 14.5, 15.5, 16.5, 15.5, 20.0);
			p.move_to(16.0, 4.6);
			arc(&mut p, (15.2, 8.0), 3.5, -1.33, 1.33);
			p.move_to(18.0, 14.6);
			p.cubic_to(20.3, 15.1, 21.6, 17.0, 21.6, 20.0);
		}
		Icon::Pin => {
			p.move_to(12.0, 21.0);
			p.cubic_to(12.0, 21.0, 5.0, 14.8, 5.0, 9.5);
			arc(&mut p, (12.0, 9.5), 7.0, PI, 2.0 * PI);
			p.cubic_to(19.0, 14.8, 12.0, 21.0, 12.0, 21.0);
			p.push_circle(12.0, 9.5, 2.5);
		}
		Icon::Video => {
			rounded_rect(&mut p, (2.5, 6.0, 13.0, 12.0), 2.5);
			line(
				&mut p,
				&[(15.5, 10.5), (21.0, 7.5), (21.0, 16.5), (15.5, 13.5)],
			);
			p.close();
		}
		Icon::Notes => {
			line(&mut p, &[(4.0, 6.0), (20.0, 6.0)]);
			line(&mut p, &[(4.0, 12.0), (20.0, 12.0)]);
			line(&mut p, &[(4.0, 18.0), (14.0, 18.0)]);
		}
		Icon::Check => {
			line(&mut p, &[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)]);
		}
	}
	p.finish()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn durations_read_as_hours_and_minutes() {
		assert_eq!(duration(0), "0m");
		assert_eq!(duration(45), "45m");
		assert_eq!(duration(120), "2h");
		assert_eq!(duration(65), "1h 5m");
		assert_eq!(duration(-5), "0m");
	}

	#[test]
	fn every_icon_has_a_shape() {
		for icon in [
			Icon::Calendar,
			Icon::Layers,
			Icon::Repeat,
			Icon::Moon,
			Icon::User,
			Icon::Users,
			Icon::Pin,
			Icon::Video,
			Icon::Notes,
			Icon::Check,
		] {
			let bounds = icon_path(icon).unwrap().bounds();
			assert!(bounds.left() >= 0.5 && bounds.right() <= 23.5, "{icon:?}");
			assert!(bounds.top() >= 0.5 && bounds.bottom() <= 23.5, "{icon:?}");
		}
	}

	#[test]
	fn the_next_task_says_when_it_is() {
		let task = Slot {
			title: "Write".into(),
			start_min: 600,
			minutes: 30,
			start_label: "10a".into(),
			done: false,
		};
		assert_eq!(next_heading(&task, Some(590.0)), "NEXT UP · IN 10M");
		assert_eq!(next_heading(&task, Some(610.0)), "NOW · 20M LEFT");
		assert_eq!(next_heading(&task, Some(645.0)), "NEXT UP · 15M BEHIND");
	}
}

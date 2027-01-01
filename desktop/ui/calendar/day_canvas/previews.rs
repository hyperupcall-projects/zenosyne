//! Drawing what is being dragged, drawn out or moved with the selection.

use super::*;

impl DayCanvas {
	/// Outlines the selected events, or draws them `shift` minutes on while
	/// the selection is dragged.
	pub(super) fn draw_selected(&self, frame: &mut Frame, theme: &Theme, shift: Option<i32>) {
		for block in &self.blocks {
			if !self.selected.contains(&block.id) {
				continue;
			}
			if let Some(minutes) = shift {
				let drag = Drag {
					id: block.id.clone(),
					mode: DragMode::Move,
					origin_y: 0.0,
					start_min: block.start_min,
					end_min: block.end_min,
					preview_start: block.start_min + minutes,
					preview_end: block.end_min + minutes,
					into: None,
				};
				self.draw_drag(frame, theme, &drag, layout::Joined::default());
				continue;
			}
			let bounds = self.block_rect(block, frame.width());
			let radius = self.radius_of(block, frame.width());
			frame.stroke(
				&inner_outline(bounds, radius, 2.0),
				Stroke {
					style: Style::Solid(block.paint(theme, self.tuning).1),
					width: 2.0,
					..Stroke::default()
				},
			);
		}
	}

	/// Joins at the preview's times, keeping the columns drawn during the drag.
	pub(in crate::ui::calendar) fn preview_corners(
		&self,
		drag: &Drag,
		width: f32,
	) -> Vec<layout::Joined> {
		let spans: Vec<_> = self
			.blocks
			.iter()
			.map(|block| {
				let (start, end) = if block.id == drag.id {
					// Held over a time block, it is out of the grid, so
					// nothing joins it.
					if drag.into.is_some() {
						(0, 0)
					} else {
						(drag.preview_start, drag.preview_end)
					}
				} else {
					(block.start_min, block.end_min)
				};
				layout::Span {
					start_min: start.clamp(0, DAY_MINUTES),
					end_min: end.clamp(0, DAY_MINUTES),
				}
			})
			.collect();
		let arranged = self.arranged(width);
		self.joins(&spans, &arranged.slots, width)
	}

	/// Outlines the time block a task in the air would join.
	pub(super) fn draw_block_drop(&self, frame: &mut Frame, theme: &Theme, block: &Block) {
		let color = theme.extended_palette().primary.strong.color;
		let bounds = self.block_rect(block, frame.width());
		frame.stroke(
			&Path::rounded_rectangle(
				Point::new(bounds.x, bounds.y),
				Size::new(bounds.width, bounds.height),
				self.radius_of(block, frame.width()),
			),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
	}

	/// Draws the block being dragged at its preview position, in its own
	/// color with a black outline.
	pub(super) fn draw_drag(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		drag: &Drag,
		joined: layout::Joined,
	) {
		let Some(block) = self.blocks.iter().find(|block| block.id == drag.id) else {
			return;
		};
		let bounds = self.rect_for(block, frame.width(), drag.preview_start, drag.preview_end);
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			joined_radius(joined),
		);

		let (fill, ink) = block.paint(theme, self.tuning);
		frame.fill(&shape, fill);
		frame.stroke(
			&inner_outline(bounds, joined_radius(joined), 2.0),
			Stroke {
				style: Style::Solid(ink),
				width: 2.0,
				..Stroke::default()
			},
		);

		// The label shows the time the event will land on, not the one it had.
		let when = self.range_label(drag.preview_start, drag.preview_end);
		if block.rail {
			self.draw_rail(frame, block, bounds, ink, Some(&when));
			return;
		}
		let title_size = self.title_size();
		let text_bottom = draw_labelled(
			frame,
			bounds,
			&block.title,
			&when,
			None,
			ink,
			title_size,
			false,
		);
		draw_marks(
			frame,
			bounds,
			text_bottom,
			self.compact,
			block.marked(),
			ink,
		);
	}

	/// Draws a task or habit dragged over a time block as letting go would
	/// leave it: the block lit up, and the item as a card inside it, after
	/// the block's planned tasks where it would be planned, in place of the
	/// time it was dragged to.
	pub(super) fn draw_into(&self, frame: &mut Frame, theme: &Theme, drag: &Drag, block: &str) {
		let (Some(item), Some(block)) = (
			self.blocks.iter().find(|item| item.id == drag.id),
			self.blocks.iter().find(|other| other.id == block),
		) else {
			return;
		};
		let accent = theme.extended_palette().primary.strong.color;
		let bounds = self.block_rect(block, frame.width());
		let radius = self.radius_of(block, frame.width());
		frame.fill(
			&Path::rounded_rectangle(bounds.position(), bounds.size(), radius),
			accent.scale_alpha(0.18),
		);
		self.draw_block_drop(frame, theme, block);

		let card = self.card_in_block(item, block, frame.width());
		let shape = Path::rounded_rectangle(card.position(), card.size(), EVENT_RADIUS.into());
		let (fill, ink) = item.paint(theme, self.tuning);
		frame.fill(&shape, fill);
		frame.stroke(
			&inner_outline(card, EVENT_RADIUS.into(), 2.0),
			Stroke {
				style: Style::Solid(ink),
				width: 2.0,
				..Stroke::default()
			},
		);
		let size = if self.compact { 10.0 } else { 11.0 };
		draw_block_label(
			frame,
			card,
			&item.title,
			&format!("Into {}", block.title),
			ink,
			size,
			false,
		);
	}

	/// Where the card for `item` sits in `block` while it is dragged over it:
	/// in the block's label column, below the planned tasks, as tall as the
	/// time it would take up. It stays inside the block, and below the
	/// block's title and time where there is room for them all.
	pub(in crate::ui::calendar) fn card_in_block(
		&self,
		item: &Block,
		block: &Block,
		width: f32,
	) -> Rectangle {
		const INSET: f32 = 3.0;
		let bounds = self.block_rect(block, width);
		let label = timeline_controls(ActionKind::TimeBlock, bounds).0;
		let minute_height = self.hour_height / 60.0;
		let planned: u32 = block.tasks.iter().map(|task| task.2).sum();
		let after = (block.start_min + planned as i32)
			.clamp(block.start_min.max(0), block.end_min.min(DAY_MINUTES));
		let title_size = if self.compact { 11.0 } else { 12.0 };
		let below_label = bounds.y
			+ BLOCK_TOP
			+ line_height(title_size)
			+ BLOCK_GAP
			+ line_height(title_size - 1.0);
		let room = (bounds.height - 2.0 * INSET).max(0.0);
		let one_line = line_height(if self.compact { 10.0 } else { 11.0 }) + 4.0;
		let height = (item.block_minutes.unwrap_or(30) as f32 * minute_height)
			.max(one_line)
			.min(room);
		let lowest = bounds.y + bounds.height - INSET - height;
		Rectangle {
			x: label.x + INSET,
			y: self
				.y_of(after)
				.max(below_label)
				.min(lowest)
				.max(bounds.y + INSET),
			width: (label.width - 2.0 * INSET).max(8.0),
			height,
		}
	}

	/// Draws the new-event preview: an opaque neutral block labelled with the
	/// span being drawn, outlined in gray so it sits cleanly above other blocks.
	pub(super) fn draw_create(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		start: i32,
		end: i32,
		adjustable: bool,
	) {
		let bounds = self.draft_rect(start, end, frame.width());
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			EVENT_RADIUS.into(),
		);

		let palette = theme.extended_palette();
		let fill = if palette.is_dark {
			let alpha = if adjustable { 0.18 } else { 0.14 };
			zenosyne_core::theme::over(
				palette.background.base.color,
				Color::WHITE.scale_alpha(alpha),
			)
		} else {
			Color::from_rgb8(0xEE, 0xEE, 0xF0)
		};
		let outline = crate::ui::controls::PENDING_BORDER;
		let width = if adjustable { 2.0 } else { 1.0 };
		frame.fill(&shape, fill);
		frame.stroke(
			&shape,
			Stroke {
				style: Style::Solid(outline),
				width,
				..Stroke::default()
			},
		);

		let ink = palette.background.base.text;
		let title_size = if self.compact { 11.0 } else { 12.0 };
		let text_width = (bounds.width - BLOCK_PADDING - BLOCK_PADDING_RIGHT).max(8.0);
		let label = self.range_label(start, end);
		fill_glyphs(
			frame,
			Text {
				content: fit_line(&label, title_size, text_width),
				position: Point::new(bounds.x + BLOCK_PADDING, bounds.y + 3.0),
				color: ink,
				size: Pixels(title_size),
				font: Font::DEFAULT,
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Top,
				line_height: text::LineHeight::default(),
				shaping: text::Shaping::Basic,
				max_width: text_width,
			},
		);
	}
}

/// Blends a color toward white, for the lighter shade an unconfirmed time
/// change is drawn in.
pub(in crate::ui::calendar) fn lighten(color: Color) -> Color {
	const AMOUNT: f32 = 0.3;
	Color {
		r: color.r + (1.0 - color.r) * AMOUNT,
		g: color.g + (1.0 - color.g) * AMOUNT,
		b: color.b + (1.0 - color.b) * AMOUNT,
		a: color.a,
	}
}

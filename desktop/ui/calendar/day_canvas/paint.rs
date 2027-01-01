//! Drawing the grid and the blocks on it.

use super::*;

/// A block shorter than this has no room for its label.
pub(super) const MIN_LABEL_HEIGHT: f32 = 14.0;
/// How far the ring around an event drawn over another reaches past its edge.
const STACK_RING: f32 = 1.5;

impl DayCanvas {
	pub(super) fn draw_grid(&self, frame: &mut Frame, theme: &Theme) {
		let palette = theme.extended_palette();
		let surface = palette.background.base;
		frame.fill_rectangle(Point::ORIGIN, frame.size(), surface.color);
		// The picked timetable's open hours, tinted under the hour lines.
		if let Some(lane) = self.timetables.focused() {
			for &(from, to) in &lane.runs {
				let (top, bottom) = (self.y_of(from), self.y_of(to));
				frame.fill_rectangle(
					Point::new(self.gutter, top),
					Size::new((frame.width() - self.gutter).max(0.0), bottom - top),
					lane.color.scale_alpha(TIMETABLE_TINT),
				);
			}
		}
		let gutter_ink = zenosyne_core::theme::calendar::ink(
			surface.color,
			palette.secondary.base.color,
			crate::theme::is_high_contrast(theme),
		);
		let grid_left = self.gutter;
		// The hours are written left of the timetables' rails.
		let label_edge = self.gutter - self.timetables.width();
		let label_size = super::hour_label_size(self.compact);

		for hour in 0..24 {
			let y = hour as f32 * self.hour_height;
			if hour != 0 || self.leading_divider.is_none() {
				frame.stroke(
					&Path::line(Point::new(grid_left, y), Point::new(frame.width(), y)),
					Stroke {
						style: Style::Solid(HOUR_LINE),
						width: 1.0,
						..Stroke::default()
					},
				);
			}

			if label_edge <= 0.0 {
				continue;
			}
			fill_glyphs(
				frame,
				Text {
					content: calendar::time_format::hour(
						(self.day_start_hour + hour) % 24,
						self.time_format,
					),
					position: Point::new(label_edge - 6.0, y + 2.0),
					color: gutter_ink,
					size: Pixels(label_size),
					font: Font::DEFAULT,
					align_x: iced::alignment::Horizontal::Right.into(),
					align_y: iced::alignment::Vertical::Top,
					line_height: text::LineHeight::default(),
					shaping: text::Shaping::Basic,
					max_width: label_edge - 8.0,
				},
			);
			// The world clock's hour under the day's own.
			if let Some(zone) = &self.clock.zone
				&& let Some(label) = zone.labels.get(hour as usize)
				&& self.hour_height >= label_size * 3.0
			{
				fill_glyphs(
					frame,
					Text {
						content: label.clone(),
						position: Point::new(label_edge - 6.0, y + 3.0 + label_size * 1.2),
						// The world clock's teal, as in the clock.
						color: zenosyne_core::more_menu::Item::Travel
							.color(theme.extended_palette().is_dark),
						size: Pixels(label_size - 1.5),
						font: Font::DEFAULT,
						align_x: iced::alignment::Horizontal::Right.into(),
						align_y: iced::alignment::Vertical::Top,
						line_height: text::LineHeight::default(),
						shaping: text::Shaping::Basic,
						max_width: label_edge - 8.0,
					},
				);
			}
		}
		self.draw_rails(frame);
		// Time markers cross the column edge, so paint the divider with the grid.
		if let Some(x) = self.leading_divider {
			frame.fill_rectangle(
				Point::new(x, 0.0),
				Size::new(1.0, frame.height()),
				palette.background.strong.color,
			);
		}
	}

	pub(super) fn draw_pieces(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		pieces: &[GridPiece],
		dragging: Option<usize>,
		corners: Option<&[layout::Joined]>,
	) {
		for &piece in pieces {
			match piece {
				GridPiece::Block(index) if Some(index) != dragging => {
					let block = &self.blocks[index];
					let joined = corners.map_or_else(
						|| self.joined_of(block, frame.width()),
						|corners| corners[index],
					);
					self.draw_block_with_radius(frame, theme, block, joined_radius(joined));
				}
				GridPiece::Travel(index) => {
					let joined = corners.map_or_else(
						|| self.trip_joined(index, frame.width()),
						|corners| corners[self.blocks.len() + index],
					);
					self.draw_trip(frame, &self.travel[index], joined);
				}
				GridPiece::Block(_) => {}
			}
		}
	}

	/// The block that was just touched, and the size its squash has it at.
	pub(super) fn squash(&self, width: f32, now: std::time::Instant) -> Option<(usize, f32)> {
		let (id, mark) = self.touched.as_ref()?;
		let index = self.blocks.iter().position(|block| &block.id == id)?;
		let width = self.block_rect(&self.blocks[index], width).width;
		Some((index, crate::ui::motion::squashed(*mark, width, now)?))
	}

	/// Draws one event block with its label, actions and planned capacity.
	pub(super) fn draw_block(&self, frame: &mut Frame, theme: &Theme, block: &Block) {
		let radius = self.radius_of(block, frame.width());
		self.draw_block_with_radius(frame, theme, block, radius);
	}

	fn draw_block_with_radius(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		block: &Block,
		radius: iced::border::Radius,
	) {
		{
			let block_bounds = self.block_rect(block, frame.width());
			let shape = Path::rounded_rectangle(
				Point::new(block_bounds.x, block_bounds.y),
				Size::new(block_bounds.width, block_bounds.height),
				radius,
			);

			let (fill, ink) = block.paint(theme, self.tuning);
			let high = crate::theme::is_high_contrast(theme);
			let kind = block.action_kind();
			let task = kind.is_task() && !block.invitation;
			let edge = if task {
				crate::ui::controls::edge_color(theme)
			} else {
				zenosyne_core::theme::calendar::edge(fill, ink, high)
			};
			// Canvas fills have no shadow of their own, so faint offset
			// copies of the block stand in for one.
			for (drop, alpha) in EVENT_DROPS {
				frame.fill(
					&Path::rounded_rectangle(
						Point::new(block_bounds.x, block_bounds.y + drop),
						Size::new(block_bounds.width, block_bounds.height),
						radius,
					),
					Color::BLACK.scale_alpha(if theme.extended_palette().is_dark {
						alpha * 2.5
					} else {
						alpha
					}),
				);
			}
			// Drawn over another, it is cut out of it by a ring of the card
			// behind them, so the two edges don't run together.
			if self.inset_of(block, frame.width()) > 0.0 {
				frame.stroke(
					&shape,
					Stroke {
						style: Style::Solid(theme.extended_palette().background.base.color),
						width: STACK_RING * 2.0,
						..Stroke::default()
					},
				);
			}
			frame.fill(&shape, fill);
			// An unconfirmed write is outlined in grey with an italic label,
			// so the block reads as not yet final until Google answers.
			frame.stroke(
				&shape,
				if block.pending || block.unsynced {
					Stroke {
						style: Style::Solid(crate::ui::controls::PENDING_BORDER),
						width: 2.0,
						..Stroke::default()
					}
				} else if block.invitation {
					invitation_edge(theme)
				} else {
					Stroke {
						style: Style::Solid(edge),
						width: 1.0,
						..Stroke::default()
					}
				},
			);

			let title_size = self.title_size();
			let (_, primary, more) = timeline_controls(kind, block_bounds);
			if block.rail {
				self.draw_rail(frame, block, block_bounds, ink, None);
				draw_controls(frame, theme, kind, primary, more);
				return;
			}
			let label_bounds = label_bounds(block, block_bounds);
			// Done, it is quieter.
			let ink = if task && kind.shows_check() {
				theme.extended_palette().secondary.base.color
			} else {
				ink
			};
			let text_bottom = if label_bounds.height >= MIN_LABEL_HEIGHT {
				draw_labelled(
					frame,
					label_bounds,
					&block.title,
					&block.when,
					None,
					ink,
					title_size,
					block.pending || block.unsynced,
				)
			} else {
				label_bounds.y
			};
			draw_marks(
				frame,
				label_bounds,
				text_bottom,
				self.compact,
				block.marked(),
				ink,
			);
			draw_controls(frame, theme, kind, primary, more);
			if kind.is_task() {
				use zenosyne_core::theme::calendar::edge;
				let (source, on_source) = event_paint(theme, block.color, self.tuning);
				let ring = edge(edge(source, on_source, high), ink, false);
				let completed = kind.shows_check();
				draw_ring(frame, theme, primary, ring, completed);
			}
		}
	}

	/// Draws the title clockwise, repeating it down the length of the rail.
	pub(super) fn draw_rail(
		&self,
		frame: &mut Frame,
		block: &Block,
		bounds: Rectangle,
		ink: Color,
		preview_time: Option<&str>,
	) {
		let controls = preview_time.is_none();
		let top = bounds.y
			+ if controls {
				layout::RAIL_LABEL_TOP
			} else {
				3.0
			};
		let icons = controls
			.then(|| rail_marks(block, bounds))
			.unwrap_or_default();
		let bottom = icons
			.first()
			.map_or(bounds.y + bounds.height, |(_, icon)| icon.y);
		let height = (bottom - top).max(0.0);
		let size = self.title_size().min(bounds.width - 4.0);
		if size >= 8.0 && height >= 24.0 {
			let mut title = block.title.split_whitespace().collect::<Vec<_>>().join(" ");
			if let Some(when) = preview_time {
				title = format!("{when} · {title}");
			}
			let title_width = text_width_in(&title, size, TITLE_FONT);
			let count = layout::rail_label_count(height, title_width);
			let step = height / count as f32;
			let room = step - 12.0;
			let title = if title_width <= room {
				title
			} else {
				cut_line_in(&title, size, room, TITLE_FONT)
			};
			for i in 0..count {
				frame.with_save(|frame| {
					frame.translate(iced::Vector::new(
						bounds.center_x(),
						top + step * (i as f32 + 0.5),
					));
					frame.rotate(std::f32::consts::FRAC_PI_2);
					fill_glyphs(
						frame,
						Text {
							content: title.clone(),
							position: Point::ORIGIN,
							color: ink.scale_alpha(if block.pending || block.unsynced {
								0.6
							} else {
								1.0
							}),
							size: Pixels(size),
							font: TITLE_FONT,
							align_x: iced::alignment::Horizontal::Center.into(),
							align_y: iced::alignment::Vertical::Center,
							line_height: text::LineHeight::default(),
							shaping: text::Shaping::Advanced,
							max_width: room,
						},
					);
				});
			}
		}
		for (mark, rect) in icons {
			draw_mark(frame, mark, rect, ink.scale_alpha(0.85));
		}
	}

	/// How large a block's title is written.
	pub(super) fn title_size(&self) -> f32 {
		if self.compact { 11.0 } else { 12.0 }
	}
}

/// A stroke of `width` drawn wholly inside `bounds`, so outlining a block
/// leaves its size and edges where they are.
pub(super) fn inner_outline(bounds: Rectangle, radius: iced::border::Radius, width: f32) -> Path {
	let half = width / 2.0;
	let inset = |corner: f32| (corner - half).max(0.0);
	Path::rounded_rectangle(
		Point::new(bounds.x + half, bounds.y + half),
		Size::new(
			(bounds.width - width).max(0.0),
			(bounds.height - width).max(0.0),
		),
		iced::border::Radius {
			top_left: inset(radius.top_left),
			top_right: inset(radius.top_right),
			bottom_right: inset(radius.bottom_right),
			bottom_left: inset(radius.bottom_left),
		},
	)
}

/// What of a block is left for its title, time and icons once its buttons
/// and checkbox have their share, before the checkbox is taken out.
fn actions_bounds(block: &Block, bounds: Rectangle) -> Rectangle {
	timeline_controls(block.action_kind(), bounds).0
}

pub(super) fn label_bounds(block: &Block, bounds: Rectangle) -> Rectangle {
	actions_bounds(block, bounds)
}

//! A block's buttons, and the menu that opens from them.

use super::*;

/// A block menu's rows sit inside a little padding, like the webview's.
pub(super) const MENU_PADDING: f32 = 3.0;
pub(super) const MENU_ROW: f32 = 28.0;
const MENU_RADIUS: f32 = crate::ui::controls::RADIUS_ROW;
const MENU_ROW_RADIUS: f32 = crate::ui::controls::RADIUS_SMALL;
const MENU_TEXT: f32 = 12.0;
const MENU_LABEL_INSET: f32 = 8.0;

impl DayCanvas {
	pub(super) fn update_action_menu(
		&self,
		state: &DrawState,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		use iced::keyboard::{Event as KeyEvent, Key, key::Named};
		let id = state.action_menu.borrow().clone()?;
		let Some(block) = self
			.blocks
			.iter()
			.find(|block| block.id == id && !block.pending)
		else {
			state.action_menu.replace(None);
			return Some(canvas::Action::request_redraw());
		};
		let rect = self.block_rect(block, bounds.width);
		let actions = block.menu_actions(rect.width);
		let menu = block.menu_bounds(
			rect,
			actions.len(),
			state
				.viewport
				.get()
				.unwrap_or(Rectangle::with_size(bounds.size())),
		);
		let selected = state.menu_selection.get().min(actions.len() - 1);
		let activate = match event {
			iced::Event::Keyboard(KeyEvent::KeyPressed {
				key: Key::Named(Named::Escape),
				..
			}) => {
				state.action_menu.replace(None);
				return Some(canvas::Action::request_redraw().and_capture());
			}
			iced::Event::Keyboard(KeyEvent::KeyPressed {
				key: Key::Named(Named::ArrowDown | Named::ArrowUp),
				..
			}) => {
				let down = matches!(
					event,
					iced::Event::Keyboard(KeyEvent::KeyPressed {
						key: Key::Named(Named::ArrowDown),
						..
					})
				);
				state.menu_selection.set(if down {
					(selected + 1) % actions.len()
				} else {
					(selected + actions.len() - 1) % actions.len()
				});
				return Some(canvas::Action::request_redraw().and_capture());
			}
			iced::Event::Keyboard(KeyEvent::KeyPressed {
				key: Key::Named(Named::Enter | Named::Space),
				..
			}) => Some(selected),
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let selected = cursor.position_in(bounds).and_then(|point| {
					actions
						.iter()
						.enumerate()
						.position(|(index, _)| menu_row(menu, index).contains(point))
				});
				state.action_menu.replace(None);
				selected
			}
			iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
				if let Some(index) = cursor.position_in(bounds).and_then(|point| {
					(0..actions.len()).find(|&index| menu_row(menu, index).contains(point))
				}) {
					state.menu_selection.set(index);
				}
				return Some(canvas::Action::request_redraw());
			}
			iced::Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
				state.action_menu.replace(None);
				return Some(canvas::Action::request_redraw());
			}
			_ => return None,
		};
		state.action_menu.replace(None);
		Some(match activate {
			Some(index) => canvas::Action::publish(actions[index].1.clone()).and_capture(),
			None => canvas::Action::request_redraw().and_capture(),
		})
	}
}

/// Compact controls share the top-right edge. Tight columns keep only the menu.
pub(in crate::ui::calendar) fn timeline_controls(
	kind: ActionKind,
	bounds: Rectangle,
) -> (Rectangle, Rectangle, Rectangle) {
	let room = kind.controls_width(bounds.width);
	let height =
		timeline_actions::HEIGHT.min((bounds.height - 2.0 * timeline_actions::INSET).max(0.0));
	let menu_width = timeline_actions::MENU_WIDTH.min((bounds.width - 4.0).max(0.0));
	let more = Rectangle {
		x: bounds.x + bounds.width - menu_width - timeline_actions::INSET,
		y: bounds.y + timeline_actions::INSET,
		width: menu_width,
		height,
	};
	let primary_width = if kind.show_primary(bounds.width) {
		kind.primary_width()
	} else {
		0.0
	};
	let lane = kind.ring_lane(bounds.width);
	let primary = if kind.is_task() {
		// Its ring, level with the first line of the title.
		Rectangle {
			width: lane,
			height: bounds.height.min(timeline_actions::RING_LANE),
			..bounds
		}
	} else {
		Rectangle {
			x: more.x - primary_width,
			width: primary_width,
			..more
		}
	};
	// The label keeps its own padding, which the lane already includes.
	let lane = (lane - zenosyne_core::theme::BLOCK_PADDING).max(0.0);
	let label = Rectangle {
		x: bounds.x + lane,
		width: (bounds.width - lane - room).max(0.0),
		..bounds
	};
	(label, primary, more)
}

pub(in crate::ui::calendar) fn menu_row(bounds: Rectangle, index: usize) -> Rectangle {
	Rectangle {
		x: bounds.x + MENU_PADDING,
		y: bounds.y + MENU_PADDING + index as f32 * MENU_ROW,
		width: (bounds.width - 2.0 * MENU_PADDING).max(0.0),
		height: MENU_ROW,
	}
}

/// Draws a block's menu as one card, a raised panel with its rows inside,
/// and the selected row picked out without an outline of its own.
pub(super) fn draw_action_menu(
	frame: &mut Frame,
	theme: &Theme,
	bounds: Rectangle,
	labels: &[&str],
	selected: usize,
	kind: ActionKind,
	trigger: Rectangle,
) {
	let palette = theme.extended_palette();
	let bounds = snap(bounds);
	let card = crate::ui::controls::card_color(theme);
	let edge = crate::ui::controls::edge_color(theme);
	let right = bounds.x + bounds.width;
	let bottom = bounds.y + bounds.height;
	let aligned = right == trigger.x + trigger.width && bounds.x <= trigger.x;
	let joins_below = aligned && bounds.y == trigger.y + trigger.height - 1.0;
	let joins_above = aligned && bottom == trigger.y + 1.0;
	let radius = iced::border::Radius {
		top_left: MENU_RADIUS,
		top_right: if joins_below { 0.0 } else { MENU_RADIUS },
		bottom_left: MENU_RADIUS,
		bottom_right: if joins_above { 0.0 } else { MENU_RADIUS },
	};
	let depth = if palette.is_dark { 2.5 } else { 1.0 };
	for (drop, alpha) in EVENT_DROPS {
		frame.fill(
			&Path::rounded_rectangle(Point::new(bounds.x, bounds.y + drop), bounds.size(), radius),
			Color::BLACK.scale_alpha(alpha * depth * 0.55),
		);
	}
	frame.fill(
		&Path::rounded_rectangle(bounds.position(), bounds.size(), radius),
		card.color,
	);
	frame.stroke(
		&inner_outline(bounds, radius, 1.0),
		Stroke {
			style: Style::Solid(edge),
			width: 1.0,
			..Stroke::default()
		},
	);
	if joins_below || joins_above {
		// Cover the shared horizontal edge while leaving the tray's side
		// border and the split button's divider visible.
		frame.fill_rectangle(
			Point::new(
				trigger.x + 1.0,
				if joins_below { bounds.y } else { bottom - 1.0 },
			),
			Size::new((trigger.width - 2.0).max(0.0), 1.0),
			card.color,
		);
	}
	let selection = palette.background.weaker;
	for (index, &label) in labels.iter().enumerate() {
		let row = menu_row(bounds, index);
		let ink = if index == selected {
			frame.fill(
				&Path::rounded_rectangle(row.position(), row.size(), MENU_ROW_RADIUS.into()),
				selection.color,
			);
			selection.text
		} else {
			card.text
		};
		let mut left = row.x + MENU_LABEL_INSET;
		let glyph = match label {
			"Edit" => Some(timeline_actions::EDIT_PATH),
			_ if kind.shows_check() && kind.primary() == Some(label) => {
				Some(timeline_actions::CHECK_PATH)
			}
			_ => None,
		};
		if let Some(path) = glyph {
			draw_action_glyph(frame, path, left, row.center_y(), ink);
			left += timeline_actions::GLYPH_SIZE + timeline_actions::GLYPH_GAP;
		}
		let room = (row.x + row.width - MENU_LABEL_INSET - left).max(0.0);
		fill_glyphs(
			frame,
			Text {
				content: fit_line(label, MENU_TEXT, room),
				position: Point::new(left, row.center_y()),
				color: ink,
				size: Pixels(MENU_TEXT),
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Center,
				max_width: room,
				..Text::default()
			},
		);
	}
}

/// One of the buttons drawn on a block.
/// Draws a block's controls as one split button, like the webview's: the
/// primary action, when there's room for it, joined to the menu by a single
/// divider, all under one outline.
pub(super) fn draw_controls(
	frame: &mut Frame,
	theme: &Theme,
	kind: ActionKind,
	primary: Rectangle,
	more: Rectangle,
) {
	let (primary, more) = (snap(primary), snap(more));
	if more.width <= 0.0 || more.height <= 0.0 {
		return;
	}
	let joined = primary.width > 0.0 && !kind.is_task();
	let whole = if joined {
		Rectangle {
			width: more.x + more.width - primary.x,
			..primary
		}
	} else {
		more
	};
	let radius = iced::border::Radius::from(BLOCK_ACTION_RADIUS);
	let card = crate::ui::controls::card_color(theme);
	let edge = crate::ui::controls::edge_color(theme);
	frame.fill(
		&Path::rounded_rectangle(whole.position(), whole.size(), radius),
		card.color,
	);
	let line = Stroke {
		style: Style::Solid(edge),
		width: 1.0,
		..Stroke::default()
	};
	if joined {
		draw_primary_action(frame, primary, kind, card.text);
		frame.stroke(
			&Path::line(
				Point::new(more.x + 0.5, more.y),
				Point::new(more.x + 0.5, more.y + more.height),
			),
			line,
		);
	}
	draw_caret(frame, more, card.text);
	frame.stroke(&inner_outline(whole, radius, 1.0), line);
}

/// Draws the ring that finishes a task: the Tasks page's own, in the color the
/// task has on the calendar.
pub(super) fn draw_ring(
	frame: &mut Frame,
	theme: &Theme,
	lane: Rectangle,
	color: Color,
	completed: bool,
) {
	use timeline_actions::RING_SIZE;

	if lane.width <= 0.0 {
		return;
	}
	let radius = (RING_SIZE / 2.0).min(lane.height / 2.0 - 1.0).max(0.0);
	let circle = |radius| Path::circle(lane.center(), radius);
	let card = crate::ui::controls::card_color(theme);
	if completed {
		let done = theme.extended_palette().secondary.base.color;
		frame.fill(&circle(radius), done);
		let size = timeline_actions::GLYPH_SIZE;
		draw_action_glyph(
			frame,
			timeline_actions::CHECK_PATH,
			lane.center_x() - size / 2.0,
			lane.center_y(),
			card.color,
		);
	} else {
		frame.stroke(
			&circle((radius - 1.0).max(0.0)),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
	}
}

fn draw_primary_action(frame: &mut Frame, rect: Rectangle, kind: ActionKind, ink: Color) {
	use timeline_actions::{CHECK_PATH, GLYPH_GAP, GLYPH_SIZE, TEXT_SIZE};

	let size = TEXT_SIZE.min(rect.height);
	let lead = if kind.shows_check() && rect.height >= GLYPH_SIZE {
		GLYPH_SIZE + GLYPH_GAP
	} else {
		0.0
	};
	let label = kind.primary().unwrap_or_default();
	let font = iced::Font {
		weight: iced::font::Weight::Medium,
		..iced::Font::DEFAULT
	};
	let width = lead + text_width_in(label, size, font);
	let x = rect.center_x() - width / 2.0;
	let y = rect.center_y();
	if lead > 0.0 {
		draw_action_glyph(frame, CHECK_PATH, x, y, ink);
	}
	fill_glyphs(
		frame,
		Text {
			content: label.to_owned(),
			position: Point::new(x + lead, y),
			color: ink,
			size: Pixels(size),
			font,
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		},
	);
}

fn draw_action_glyph(frame: &mut Frame, path: &str, x: f32, center_y: f32, ink: Color) {
	let size = timeline_actions::GLYPH_SIZE;
	stroke_icon(
		frame,
		path,
		Rectangle::new(Point::new(x, center_y - size / 2.0), Size::new(size, size)),
		ink,
		3.0,
	);
}

/// Rounds a control's edges to whole pixels so its hairlines stay crisp.
pub(super) fn snap(rect: Rectangle) -> Rectangle {
	let (x, y) = (rect.x.round(), rect.y.round());
	Rectangle {
		x,
		y,
		width: ((rect.x + rect.width).round() - x).max(0.0),
		height: ((rect.y + rect.height).round() - y).max(0.0),
	}
}

/// The corners `part` rounds as one half of a block's split button: the
/// primary keeps its left corners and the menu its right ones.
pub(super) fn control_radius(
	primary: Rectangle,
	more: Rectangle,
	part: Rectangle,
) -> iced::border::Radius {
	let round = BLOCK_ACTION_RADIUS;
	if primary.width <= 0.0 {
		return round.into();
	}
	let left = part.x <= primary.x;
	let right = part.x + part.width >= more.x + more.width;
	iced::border::Radius {
		top_left: if left { round } else { 0.0 },
		bottom_left: if left { round } else { 0.0 },
		top_right: if right { round } else { 0.0 },
		bottom_right: if right { round } else { 0.0 },
	}
}

/// A small downward chevron centred in the menu button.
fn draw_caret(frame: &mut Frame, rect: Rectangle, ink: Color) {
	let half = (rect.width.min(rect.height) * 0.16).min(3.5);
	if half < 1.5 {
		return;
	}
	let center = rect.center();
	let caret = Path::new(|path| {
		path.move_to(Point::new(center.x - half, center.y - half / 2.0));
		path.line_to(Point::new(center.x, center.y + half / 2.0));
		path.line_to(Point::new(center.x + half, center.y - half / 2.0));
	});
	frame.stroke(
		&caret,
		Stroke {
			style: Style::Solid(ink),
			width: 1.2,
			line_cap: canvas::LineCap::Round,
			line_join: canvas::LineJoin::Round,
			..Stroke::default()
		},
	);
}

//! The inline duration track shared by the desktop event and sleep editors,
//! and the blocks of a timetable.

use crate::ui::button;
use iced::widget::{canvas, container, float, row, stack, text, tooltip};
use iced::{
	Color, Element, Event, Fill, Font, Padding, Point, Rectangle, Size, Theme, Vector, mouse, touch,
};

use crate::app::{EventEditMessage, Message, State};
use crate::calendar::{self, EditDraft, span};
use zenosyne_core::fonts;

const HEIGHT: f32 = 30.0;
const INSET: f32 = 8.0;
const GRIP: f32 = 6.0;

pub(in crate::ui) fn view<'a>(
	state: &State,
	event: &calendar::Event,
	draft: &EditDraft,
	longest: Option<i64>,
	size: f32,
) -> Element<'a, Message> {
	let minutes = (draft.end - draft.start).num_minutes();
	let limit = span::track_limit(minutes, longest, draft.duration_track_limit);
	let enabled = !draft.saving && !draft.loading;
	let occupied = span::occupied(
		draft.start,
		Some(event),
		&state.calendar.events,
		&state.calendar.calendars,
		&state.config.calendar,
	);
	track(
		Length {
			minutes,
			limit,
			longest,
			occupied,
			enabled,
			fine: draft.duration_track_limit.is_some(),
		},
		size,
		change,
	)
}

/// A length on a track, and what the track shows around it.
pub(in crate::ui) struct Length {
	pub minutes: i64,
	/// How far the track reaches, from [`span::track_limit`].
	pub limit: i64,
	/// The most it can be.
	pub longest: Option<i64>,
	/// What else is going on, from the start, drawn under the track.
	pub occupied: Vec<span::Occupied>,
	pub enabled: bool,
	/// Whether to offer a minute more or less, once the track has been used.
	pub fine: bool,
}

/// The track for any length. `change` gets the new length in minutes and how
/// far the track should reach next.
pub(in crate::ui) fn track<'a>(
	length: Length,
	size: f32,
	change: impl Fn(i64, i64) -> Message + 'a,
) -> Element<'a, Message> {
	let Length {
		minutes,
		limit,
		longest,
		occupied,
		enabled,
		fine,
	} = length;
	let change: std::rc::Rc<dyn Fn(i64, i64) -> Message + 'a> = std::rc::Rc::new(change);
	let nudge = |glyph, hint, next| {
		tooltip(
			button(text(glyph).size(size + 2.0).center())
				.width(28)
				.height(25)
				.padding(0)
				.style(super::super::controls::secondary)
				.on_press_maybe(
					(enabled
						&& next >= span::MIN_RESIZE
						&& (next < minutes || longest.is_none_or(|max| next <= max)))
					.then(|| {
						change(
							next,
							span::track_limit_after_adjustment(next, limit, longest),
						)
					}),
				),
			text(hint).size(size),
			tooltip::Position::Top,
		)
	};
	let fine = (enabled && fine).then(|| {
		let buttons = container(
			row![
				nudge("−", "Shorten by 1 minute", minutes - 1),
				nudge("+", "Lengthen by 1 minute", minutes + 1),
			]
			.spacing(2),
		)
		.padding(2)
		.id("duration-minute-buttons")
		.style(super::super::controls::surface);
		container(float(buttons).translate(|bounds, _| Vector::new(0.0, -bounds.height)))
			.padding(Padding::ZERO.right(INSET))
			.align_right(Fill)
			.into()
	});
	let track = container(
		canvas(Track {
			minutes,
			limit,
			longest,
			occupied,
			enabled,
			size: size.clamp(13.0, 16.0),
			change: change.clone(),
		})
		.width(Fill)
		.height(HEIGHT),
	)
	.id("event-duration-track")
	.width(Fill);
	// The track stays the base layer and keeps its pointer grab when the buttons appear.
	stack![track].extend(fine).into()
}

fn change(minutes: i64, track_limit: i64) -> Message {
	Message::EventEdit(EventEditMessage::EventEditLengthChanged {
		minutes,
		track_limit,
	})
}

struct Track<'a> {
	minutes: i64,
	limit: i64,
	longest: Option<i64>,
	occupied: Vec<span::Occupied>,
	enabled: bool,
	size: f32,
	change: std::rc::Rc<dyn Fn(i64, i64) -> Message + 'a>,
}

#[derive(Default)]
struct Drag {
	offset: Option<f32>,
	last: Option<i64>,
}

impl Track<'_> {
	fn x(&self, width: f32, minute: f64) -> f32 {
		INSET + (width - 2.0 * INSET).max(1.0) * (minute / self.limit as f64).clamp(0.0, 1.0) as f32
	}

	fn minute(&self, width: f32, x: f32) -> i64 {
		let raw = (x - INSET) / (width - 2.0 * INSET).max(1.0) * self.limit as f32;
		span::snap(f64::from(raw), self.limit, &self.occupied)
	}

	fn finish_drag(&self, drag: &mut Drag) -> Option<Message> {
		drag.offset = None;
		let minutes = drag.last.take()?;
		let limit = span::track_limit_after_adjustment(minutes, self.limit, self.longest);
		(limit != self.limit).then(|| (self.change)(minutes, limit))
	}
}

impl canvas::Program<Message> for Track<'_> {
	type State = Drag;

	fn update(
		&self,
		drag: &mut Drag,
		event: &Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		use iced::keyboard::{self, Key, key::Named};
		use mouse::{Button, Event as Mouse};
		if !self.enabled {
			*drag = Drag::default();
			return None;
		}
		match event {
			Event::Mouse(Mouse::ButtonPressed(Button::Left))
			| Event::Touch(touch::Event::FingerPressed { .. }) => {
				let position = match event {
					Event::Touch(touch::Event::FingerPressed { position, .. }) => *position,
					_ => cursor.position()?,
				};
				if !bounds.contains(position) {
					return None;
				}
				let x = position.x - bounds.x;
				let offset = x - self.x(bounds.width, self.minutes as f64);
				let on_handle = offset.abs() <= GRIP + 2.0;
				drag.offset = Some(if on_handle { offset } else { 0.0 });
				let minutes = if on_handle && self.minutes > 0 {
					self.minutes
				} else {
					self.minute(bounds.width, x)
				};
				drag.last = Some(minutes);
				Some(canvas::Action::publish((self.change)(minutes, self.limit)).and_capture())
			}
			Event::Mouse(Mouse::CursorMoved { position })
			| Event::Touch(touch::Event::FingerMoved { position, .. }) => {
				let offset = drag.offset?;
				let minutes = self.minute(bounds.width, position.x - bounds.x - offset);
				if drag.last == Some(minutes) {
					return Some(canvas::Action::capture());
				}
				drag.last = Some(minutes);
				Some(canvas::Action::publish((self.change)(minutes, self.limit)).and_capture())
			}
			Event::Mouse(Mouse::ButtonReleased(Button::Left))
			| Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
				if drag.offset.is_some() =>
			{
				Some(
					self.finish_drag(drag)
						.map_or_else(canvas::Action::capture, |message| {
							canvas::Action::publish(message).and_capture()
						}),
				)
			}
			Event::Window(iced::window::Event::Unfocused) => {
				self.finish_drag(drag).map(canvas::Action::publish)
			}
			Event::Keyboard(keyboard::Event::KeyPressed {
				key: Key::Named(key),
				..
			}) if cursor.is_over(bounds) => {
				let minutes = match key {
					Named::ArrowLeft | Named::ArrowDown => {
						span::next_stop(self.minutes, false, self.limit, &self.occupied)
					}
					Named::ArrowRight | Named::ArrowUp => {
						span::next_stop(self.minutes, true, self.limit, &self.occupied)
					}
					Named::Home => span::MIN_RESIZE,
					Named::End => self.limit,
					_ => return None,
				};
				let limit = span::track_limit_after_adjustment(minutes, self.limit, self.longest);
				Some(canvas::Action::publish((self.change)(minutes, limit)).and_capture())
			}
			_ => None,
		}
	}

	fn mouse_interaction(
		&self,
		drag: &Drag,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if self.enabled && (drag.offset.is_some() || cursor.is_over(bounds)) {
			mouse::Interaction::ResizingHorizontally
		} else {
			mouse::Interaction::None
		}
	}

	fn draw(
		&self,
		_: &Drag,
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		use canvas::{Path, Stroke};
		let mut frame = canvas::Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		let card = super::super::controls::card_color(theme);
		let edge = super::super::controls::edge_color(theme);
		let danger = palette.danger.base.color;
		let active = palette.primary.base.color;
		let tint = |color: Color, strength: f32| {
			Color::from_rgb(
				card.color.r + (color.r - card.color.r) * strength,
				card.color.g + (color.g - card.color.g) * strength,
				card.color.b + (color.b - card.color.b) * strength,
			)
		};
		let x = |minute| self.x(bounds.width, minute);
		let left = x(0.0);
		let right = x(self.limit as f64);
		let end = x(self.minutes as f64);
		let band = 3.0;
		let depth = HEIGHT - band * 2.0;
		let rounded = |left, top, width, height, radius: f32| {
			Path::rounded_rectangle(
				Point::new(left, top),
				Size::new(width, height),
				radius.into(),
			)
		};
		let track = rounded(left, band, right - left, depth, 5.0);
		frame.fill(&track, tint(card.text, 0.08));
		let busy = palette.success.base.color;
		for slot in &self.occupied {
			let a = x(slot.from);
			let b = x(slot.to);
			if b > a {
				frame.fill(
					&rounded(a, band + 2.0, b - a, depth - 4.0, 3.0),
					tint(busy, 0.28),
				);
			}
		}
		frame.fill(
			&rounded(left, band, end - left, depth, 5.0),
			tint(active, if self.enabled { 0.4 } else { 0.22 }),
		);
		let mut conflict = false;
		for slot in &self.occupied {
			let a = x(slot.from);
			if let Some((from, to)) = slot.overlap(self.minutes) {
				let left = x(from);
				let right = x(to);
				conflict = true;
				let top = band + 1.0;
				let bottom = HEIGHT - band - 1.0;
				if right > left {
					frame.fill_rectangle(
						Point::new(left, top),
						Size::new(right - left, bottom - top),
						tint(danger, 0.19),
					);
					let mut line = left - (bottom - top);
					while line < right {
						let d0 = (left - line).max(0.0);
						let d1 = (right - line).min(bottom - top);
						frame.stroke(
							&Path::line(
								Point::new(line + d0, bottom - d0),
								Point::new(line + d1, bottom - d1),
							),
							Stroke::default()
								.with_color(tint(danger, 0.6))
								.with_width(1.25),
						);
						line += 5.0;
					}
				}
			}
			if slot.from > 0.0 && slot.from < self.limit as f64 {
				let ink = if self.minutes == slot.from.floor() as i64 {
					active
				} else {
					busy
				};
				frame.stroke(
					&Path::line(Point::new(a, band), Point::new(a, HEIGHT - band)),
					Stroke::default().with_color(ink),
				);
			}
		}
		frame.stroke(&track, Stroke::default().with_color(edge));
		let grip = rounded(end - GRIP, band + 2.0, GRIP * 2.0, depth - 4.0, 4.0);
		let grip_ink = if conflict { danger } else { active };
		frame.fill(&grip, card.color);
		frame.stroke(&grip, Stroke::default().with_color(grip_ink));
		for offset in [-1.5, 1.5] {
			frame.stroke(
				&Path::line(
					Point::new(end + offset, 11.0),
					Point::new(end + offset, 19.0),
				),
				Stroke::default().with_color(grip_ink),
			);
		}

		let label = span::resize_label(self.minutes);
		let badge =
			(fonts::text_width(&label, self.size, 600) + 9.0).min((right - left - 6.0).max(1.0));
		let desired = if end - left > badge + GRIP + 6.0 {
			left + 3.0
		} else {
			end + GRIP + 3.0
		};
		let tag = desired.min(right - badge - 3.0).max(left);
		frame.fill(
			&rounded(tag, band + 3.0, badge, depth - 6.0, 4.0),
			card.color,
		);
		frame.fill_text(canvas::Text {
			content: label,
			position: Point::new(tag + 4.0, HEIGHT / 2.0),
			align_y: iced::alignment::Vertical::Center,
			size: self.size.into(),
			font: Font {
				weight: iced::font::Weight::Semibold,
				..Font::DEFAULT
			},
			color: card.text,
			..Default::default()
		});
		vec![frame.into_geometry()]
	}
}

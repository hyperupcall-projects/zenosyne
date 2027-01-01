//! What the clock adds to the grid: the current time, alarms, timers and the hours of
//! other time zones.

use super::*;

/// An alarm's needle on the day in view.
#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct AlarmMark {
	pub(in crate::ui::calendar) id: u64,
	/// Minutes from the top of the day, 0 to 24h.
	pub(in crate::ui::calendar) minutes: i32,
	pub(in crate::ui::calendar) label: String,
}

/// What the clock adds to a day: where running timers end, and a world
/// clock's hours beside the day's own.
#[derive(Debug, Clone, Default)]
pub(in crate::ui::calendar) struct ClockMarks {
	pub(in crate::ui::calendar) timers: Vec<TimerMark>,
	pub(in crate::ui::calendar) zone: Option<ZoneHours>,
}

/// A running timer's end, drawn as a dashed purple needle.
#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct TimerMark {
	/// Minutes from the top of the day.
	pub(in crate::ui::calendar) minutes: i32,
	pub(in crate::ui::calendar) label: String,
}

/// A world clock's hours, one for each row of the grid.
#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct ZoneHours {
	pub(in crate::ui::calendar) labels: Vec<String>,
}

impl ZoneHours {
	/// What the cached grid depends on.
	pub(super) fn key(&self) -> u64 {
		use std::hash::{Hash, Hasher};
		let mut hasher = std::collections::hash_map::DefaultHasher::new();
		self.labels.hash(&mut hasher);
		hasher.finish()
	}
}

/// The text size inside an alarm's pill.
pub(super) const ALARM_PILL_TEXT: f32 = 10.0;
pub(super) const ALARM_PILL_HEIGHT: f32 = 16.0;
/// The gap between an alarm's pill and the right edge of the grid, which keeps
/// it clear of the scrollbar.
pub(super) const ALARM_PILL_MARGIN: f32 = 10.0;

impl DayCanvas {
	pub(super) fn draw_needle(&self, frame: &mut Frame) {
		let Some(minutes) = self.needle else {
			return;
		};

		let y = (minutes as f32 * (self.hour_height / 60.0)).clamp(0.0, frame.height());
		frame.stroke(
			&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
			Stroke {
				style: Style::Solid(colors::NEEDLE),
				width: 2.0,
				..Stroke::default()
			},
		);
		frame.fill(
			&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
			colors::NEEDLE,
		);
	}

	/// The minute of the day under a grid pixel, to the whole minute.
	///
	/// Alarms are exact where events snap to the quarter hour, so the needle
	/// follows the pointer minute by minute.
	fn alarm_minute(&self, y: f32) -> i32 {
		let minute_height = self.hour_height / 60.0;

		((y / minute_height).round() as i32).clamp(0, DAY_MINUTES)
	}

	/// Whether an alarm can be set at the minute under a grid pixel.
	pub(super) fn alarm_can_be_set(&self, y: f32) -> bool {
		alarms::can_set(crate::clock::now(), self.time_at(self.alarm_minute(y)))
	}

	/// What alarm setting mode does with the pointer: the needle follows it,
	/// and a click sets the alarm if its time is still to come.
	pub(super) fn alarm_mode_update(
		&self,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		match event {
			iced::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
				Some(canvas::Action::request_redraw())
			}
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let point = cursor.position_in(bounds)?;
				let at = self.time_at(self.alarm_minute(point.y));

				// A time that has passed is refused here as well as where the
				// alarm is set, and the click is still taken so it cannot fall
				// through to an event underneath.
				if alarms::can_set(crate::clock::now(), at) {
					Some(
						canvas::Action::publish(Message::Alarms(alarms::Action::Place(at)))
							.and_capture(),
					)
				} else {
					Some(canvas::Action::capture())
				}
			}
			_ => None,
		}
	}

	/// Draws where each running timer ends: a dashed purple needle with what
	/// it is at its left, so it reads apart from an alarm's.
	pub(super) fn draw_timers(&self, frame: &mut Frame) {
		for mark in &self.clock.timers {
			let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
			frame.stroke(
				&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
				Stroke {
					style: Style::Solid(colors::ALARM.scale_alpha(0.8)),
					width: 2.0,
					line_dash: canvas::LineDash {
						segments: &[5.0, 4.0],
						offset: 0,
					},
					..Stroke::default()
				},
			);
			let width = self.alarm_pill_width(&mark.label, frame.width());
			let pill = Rectangle {
				x: self.gutter + 4.0,
				y: if y >= ALARM_PILL_HEIGHT + 2.0 {
					y - ALARM_PILL_HEIGHT - 1.0
				} else {
					y + 2.0
				},
				width,
				height: ALARM_PILL_HEIGHT,
			};
			let label = fit_line(&mark.label, ALARM_PILL_TEXT, pill.width - 8.0);
			draw_pill(frame, pill, &label, colors::ALARM.scale_alpha(0.8));
		}
	}

	/// The pill an alarm's label sits in, above the right end of its needle.
	pub(in crate::ui::calendar) fn alarm_pill(&self, mark: &AlarmMark, width: f32) -> Rectangle {
		let size = Size::new(self.alarm_pill_width(&mark.label, width), ALARM_PILL_HEIGHT);
		let y = self.y_of(mark.minutes);

		Rectangle {
			x: (width - size.width - ALARM_PILL_MARGIN).max(self.gutter),
			// Below the needle instead when there is no room above it.
			y: if y >= size.height + 2.0 {
				y - size.height - 1.0
			} else {
				y + 2.0
			},
			width: size.width,
			height: size.height,
		}
	}

	fn alarm_pill_width(&self, label: &str, width: f32) -> f32 {
		let room = (width - self.gutter - ALARM_PILL_MARGIN * 2.0).max(24.0);

		(text_width_of(label, ALARM_PILL_TEXT) + 12.0).min(room)
	}

	/// The alarm under a grid point, if any.
	///
	/// The pill and the dot on the gutter always count. The needle's own line
	/// only counts where no event is, so an alarm never makes the event it
	/// crosses impossible to click.
	pub(in crate::ui::calendar) fn alarm_at(&self, point: Point, width: f32) -> Option<u64> {
		let free = self.hit(Some(point), width).is_none();

		self.alarms.iter().rev().find_map(|mark| {
			let y = self.y_of(mark.minutes);
			let on_pill = self.alarm_pill(mark, width).contains(point);
			let on_dot = point.distance(Point::new(self.gutter, y)) <= NEEDLE_RADIUS + 3.0;
			let on_line = free && point.x >= self.gutter && (point.y - y).abs() <= 4.0;

			(on_pill || on_dot || on_line).then_some(mark.id)
		})
	}

	/// Draws every alarm's needle, with the one under the pointer thicker.
	pub(super) fn draw_alarms(&self, frame: &mut Frame, pointer: Option<Point>) {
		let hovered = if self.alarm_mode {
			None
		} else {
			pointer.and_then(|point| self.alarm_at(point, frame.width()))
		};

		for mark in &self.alarms {
			let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
			let lit = hovered == Some(mark.id);

			frame.stroke(
				&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
				Stroke {
					style: Style::Solid(colors::ALARM),
					width: if lit { 3.5 } else { 2.0 },
					..Stroke::default()
				},
			);
			frame.fill(
				&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
				colors::ALARM,
			);

			let pill = self.alarm_pill(mark, frame.width());
			let label = fit_line(&mark.label, ALARM_PILL_TEXT, pill.width - 8.0);
			draw_pill(frame, pill, &label, colors::ALARM);
		}
	}

	/// Draws the needle that follows the pointer in alarm setting mode, with
	/// its offset from now beside it.
	///
	/// The needle goes grey and the offset turns negative once the pointer is
	/// over a time that has passed, which is the one place an alarm cannot go.
	pub(super) fn draw_alarm_cursor(&self, frame: &mut Frame, pointer: Point) {
		let minutes = self.alarm_minute(pointer.y);
		let at = self.time_at(minutes);
		let now = crate::clock::now();

		let color = if alarms::can_set(now, at) {
			colors::ALARM
		} else {
			colors::ALARM_REFUSED
		};
		let y = self.y_of(minutes);

		frame.stroke(
			&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
		frame.fill(
			&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
			color,
		);

		let label = alarms::offset_label(alarms::minutes_between(now, at));
		let width = text_width_of(&label, ALARM_PILL_TEXT) + 12.0;
		let x = (pointer.x + 14.0).clamp(
			self.gutter + 4.0,
			(frame.width() - width - 4.0).max(self.gutter),
		);
		let top = if y >= ALARM_PILL_HEIGHT + 4.0 {
			y - ALARM_PILL_HEIGHT - 3.0
		} else {
			y + 5.0
		};

		draw_pill(
			frame,
			Rectangle {
				x,
				y: top,
				width,
				height: ALARM_PILL_HEIGHT,
			},
			&label,
			color,
		);
	}
}

/// A rounded label with white text on a solid color.
fn draw_pill(frame: &mut Frame, bounds: Rectangle, label: &str, color: Color) {
	frame.fill(
		&Path::rounded_rectangle(bounds.position(), bounds.size(), 4.0.into()),
		color,
	);
	fill_glyphs(
		frame,
		Text {
			content: label.to_owned(),
			position: Point::new(bounds.center_x(), bounds.center_y()),
			color: Color::WHITE,
			size: Pixels(ALARM_PILL_TEXT),
			align_x: iced::alignment::Horizontal::Center.into(),
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		},
	);
}

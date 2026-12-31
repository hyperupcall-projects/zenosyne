//! The popover a time field opens: Day or Night, the hour and minute as large
//! numbers, and a round dial to pick either by pressing or dragging.
//!
//! The dial has twelve positions. A 24-hour clock shows the half of the day
//! that Day or Night picks, 00–11 or 12–23.
//!
//! The same readout and dial make up [`picker`], which the clock also uses to
//! set a timer's length (hours, minutes and seconds, with no Day or Night)
//! and an alarm's time.

use super::controls::{Action, RADIUS_CONTROL, card_color, edge_color, elevated};
use crate::app::Message;
use crate::calendar::{span::SET_NOW, time_format::TimeFormat};
use crate::ui::button;
use chrono::{NaiveTime, Timelike};
use iced::widget::canvas::{self, Frame, LineCap, Path, Stroke};
use iced::widget::{Space, column, container, row, text, tooltip};
use iced::{
	Alignment, Border, Color, Element, Fill, Font, Point, Rectangle, Renderer, Shadow, Size, Theme,
	Vector, font::Weight, mouse, touch,
};

/// How wide the popover is, dial included.
pub const WIDTH: f32 = 228.0;
const DIAL: f32 = 184.0;

/// What the dial is picking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
	#[default]
	Hour,
	Minute,
	Second,
}

/// How a [`picker`] is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
	/// Whether Day and Night choose the half of the day. Without them the
	/// hours are a length of time, 0 to 23.
	pub day_night: bool,
	/// Whether there are seconds to set as well.
	pub seconds: bool,
	pub time_format: TimeFormat,
	/// The dial's side.
	pub dial: f32,
	/// Whether the arrows beside the readout step whichever unit is chosen,
	/// rather than always the minutes.
	pub step_chosen: bool,
	/// Smaller numbers, for a narrow panel.
	pub compact: bool,
}

/// The popover for a field showing `time`, picking minutes rather than hours
/// when `minutes`. Each change is sent through `change` as `HH:MM`.
pub fn popover<'a>(
	time_format: TimeFormat,
	time: Option<NaiveTime>,
	minutes: bool,
	change: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	let time = time.unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap());
	let spec = Spec {
		day_night: true,
		seconds: false,
		time_format,
		dial: DIAL,
		step_chosen: false,
		compact: false,
	};
	container(picker(
		spec,
		(time.hour(), time.minute(), 0),
		if minutes { Unit::Minute } else { Unit::Hour },
		move |hour, minute, _| change(format!("{hour:02}:{minute:02}")),
		|unit| Message::Picker(Action::ClockMinutes(unit != Unit::Hour)),
	))
	.padding(12)
	.width(Fill)
	.style(super::controls::surface)
	.into()
}

/// The readout and the dial: `value` is the hour, minute and second, and
/// `unit` the one the dial is picking. Each change is sent through `change`,
/// and pressing a number in the readout, or letting go of the dial, through
/// `select`.
pub fn picker<'a>(
	spec: Spec,
	(hour, minute, second): (u32, u32, u32),
	unit: Unit,
	change: impl Fn(u32, u32, u32) -> Message + Clone + 'a,
	select: impl Fn(Unit) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	let at = {
		let change = change.clone();
		move |hour: u32, minute: u32, second: u32| change(hour, minute, second)
	};
	let shown_hour = if !spec.day_night || spec.time_format.is_24_hour() {
		hour
	} else {
		(hour + 11) % 12 + 1
	};
	// The arrows step the unit being picked, or always the minutes.
	let stepped = if spec.step_chosen { unit } else { Unit::Minute };
	let (add, subtract) = match stepped {
		Unit::Hour => ("Add hour", "Subtract hour"),
		Unit::Minute => ("Add minute", "Subtract minute"),
		Unit::Second => ("Add second", "Subtract second"),
	};
	let step = |delta: i32, label| {
		let (hour, minute, second) = match stepped {
			Unit::Hour => ((hour as i32 + delta).rem_euclid(24) as u32, minute, second),
			Unit::Minute => (hour, (minute as i32 + delta).rem_euclid(60) as u32, second),
			Unit::Second => (hour, minute, (second as i32 + delta).rem_euclid(60) as u32),
		};
		let button = button(canvas(Chevron { up: delta > 0 }).width(10).height(10))
			.padding([5, 7])
			.style(quiet)
			.on_press(at(hour, minute, second));
		if spec.day_night {
			picker_tooltip(button, label, tooltip::Position::Left)
		} else {
			button.into()
		}
	};
	let steps = column![step(1, add), step(-1, subtract)].align_x(Alignment::Center);
	// Three numbers have to fit where two did.
	let (size, width) = match (spec.seconds, spec.compact) {
		(true, false) => (24.0, 46.0),
		(true, true) => (19.0, 34.0),
		(false, false) => (28.0, 54.0),
		(false, true) => (23.0, 42.0),
	};
	let colon = || text(":").size(size - 4.0).style(muted_text);
	// Match the width of the arrows so the numbers stay centered over the dial.
	let leading: Element<'_, Message> = if spec.day_night {
		let change = change.clone();
		picker_tooltip(
			button(canvas(NowIcon).width(16).height(16))
				.width(STEPS_WIDTH)
				.padding([7, 4])
				.style(quiet)
				.on_press_with(move || {
					let now = crate::clock::now();
					change(now.hour(), now.minute(), 0)
				}),
			SET_NOW,
			tooltip::Position::Bottom,
		)
	} else {
		Space::new().width(STEPS_WIDTH).into()
	};
	let mut readout = row![
		leading,
		number(
			if spec.day_night {
				format!("{shown_hour:02}")
			} else {
				shown_hour.to_string()
			},
			unit == Unit::Hour,
			select(Unit::Hour),
			size,
			width,
		),
		colon(),
		number(
			format!("{minute:02}"),
			unit == Unit::Minute,
			select(Unit::Minute),
			size,
			width,
		),
	]
	.spacing(4)
	.align_y(Alignment::Center);
	if spec.seconds {
		readout = readout.push(colon()).push(number(
			format!("{second:02}"),
			unit == Unit::Second,
			select(Unit::Second),
			size,
			width,
		));
	}
	let readout = readout.push(container(steps).width(STEPS_WIDTH));
	let dial = iced::widget::canvas(Dial {
		hour,
		minute,
		second,
		unit,
		twenty_four: spec.time_format.is_24_hour(),
		length: !spec.day_night,
		seconds: spec.seconds,
		change,
		select,
	})
	.width(spec.dial)
	.height(spec.dial);
	// As wide as it is allowed, so the readout and the dial are centred in it.
	let mut parts = column![].spacing(10).align_x(Alignment::Center).width(Fill);
	if spec.day_night {
		let night = hour >= 12;
		let period = container(
			row![
				half(Half::Day, !night, at(hour % 12, minute, second)),
				half(Half::Night, night, at(hour % 12 + 12, minute, second)),
			]
			.spacing(4),
		)
		.padding(3)
		.width(Fill)
		.style(|theme: &Theme| container::Style {
			background: Some(soft(theme).into()),
			border: Border {
				radius: super::controls::RADIUS_ROUND.into(),
				..Border::default()
			},
			..Default::default()
		});
		parts = parts.push(period);
	}
	parts.push(readout).push(dial).into()
}

const STEPS_WIDTH: f32 = 24.0;

/// Sets the time beside it to the current one, which `change` gets as
/// `HH:MM`. The day stays as it is, as with the button inside the clock. It
/// sits in a container whose ID is [`now_id`].
pub fn now_button<'a>(
	enabled: bool,
	size: f32,
	change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
	// As tall as the time beside it.
	let height = (size * 1.3).max(16.0);
	let icon = container(canvas(NowIcon).width(16).height(16)).center_y(height);
	let mut now = button(icon)
		.padding([7, 9])
		.style(super::controls::secondary);
	if enabled {
		now = now.on_press_with(move || change(crate::calendar::clock_label(crate::clock::now())));
	}
	picker_tooltip(container(now).id(now_id()), SET_NOW, tooltip::Position::Top)
}

/// The ID of [`now_button`], which shows no words to find it by.
pub fn now_id() -> iced::widget::Id {
	iced::widget::Id::new("set-start-to-now")
}

fn picker_tooltip<'a>(
	button: impl Into<Element<'a, Message>>,
	label: &'static str,
	position: tooltip::Position,
) -> Element<'a, Message> {
	tooltip(button, text(label).size(12), position)
		.gap(4)
		.padding(6)
		.style(super::controls::surface)
		.into()
}

#[derive(Clone, Copy, PartialEq)]
enum Half {
	Day,
	Night,
}

/// One side of the Day/Night switch. The chosen side is the raised thumb.
fn half<'a>(which: Half, chosen: bool, message: Message) -> Element<'a, Message> {
	let label = if which == Half::Day { "Day" } else { "Night" };
	button(
		container(
			row![
				canvas(SkyIcon(which, chosen)).width(14).height(14),
				text(label).size(13).font(Font {
					weight: Weight::Semibold,
					..Font::DEFAULT
				}),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		)
		.center_x(Fill),
	)
	.padding([5, 0])
	.width(Fill)
	.style(move |theme: &Theme, status| {
		let palette = theme.extended_palette();
		let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: if chosen {
				Some(card_color(theme).color.into())
			} else if hovered {
				Some(palette.background.weaker.color.scale_alpha(0.6).into())
			} else {
				None
			},
			text_color: if chosen {
				card_color(theme).text
			} else {
				muted(theme)
			},
			border: Border {
				radius: super::controls::RADIUS_ROUND.into(),
				color: if chosen {
					edge_color(theme)
				} else {
					Color::TRANSPARENT
				},
				width: 1.0,
			},
			shadow: if chosen {
				elevated(theme, zenosyne_core::theme::NAV_ACTIVE)
			} else {
				Shadow::default()
			},
			..Default::default()
		}
	})
	.on_press_maybe((!chosen).then_some(message))
	.into()
}

/// The hour or minute in the readout, tinted while the dial is picking it.
fn number<'a>(
	value: String,
	on: bool,
	message: Message,
	size: f32,
	width: f32,
) -> Element<'a, Message> {
	button(
		text(value)
			.size(size)
			.font(Font {
				weight: Weight::Semibold,
				..Font::DEFAULT
			})
			.center()
			.width(Fill),
	)
	.padding([3, 0])
	.width(width)
	.style(move |theme: &Theme, status| {
		let palette = theme.extended_palette();
		let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: if on {
				Some(palette.primary.weak.color.into())
			} else if hovered {
				Some(soft(theme).into())
			} else {
				None
			},
			text_color: if on { accent(theme) } else { muted(theme) },
			border: Border {
				radius: RADIUS_CONTROL.into(),
				..Border::default()
			},
			..Default::default()
		}
	})
	.on_press(message)
	.into()
}

/// A borderless button that only shades while the pointer is on it.
fn quiet(theme: &Theme, status: button::Status) -> button::Style {
	let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
	button::Style {
		background: hovered.then(|| soft(theme).into()),
		text_color: if hovered { accent(theme) } else { muted(theme) },
		border: Border {
			radius: super::controls::RADIUS_SMALL.into(),
			..Border::default()
		},
		..Default::default()
	}
}

fn soft(theme: &Theme) -> Color {
	theme.extended_palette().background.weak.color
}

fn muted(theme: &Theme) -> Color {
	theme
		.extended_palette()
		.background
		.base
		.text
		.scale_alpha(0.62)
}

fn muted_text(theme: &Theme) -> text::Style {
	text::Style {
		color: Some(muted(theme)),
	}
}

/// The accent as text: the darker shade reads better on the tinted fill.
fn accent(theme: &Theme) -> Color {
	theme.extended_palette().primary.strong.color
}

fn canvas<P: canvas::Program<Message>>(program: P) -> iced::widget::Canvas<P, Message> {
	iced::widget::canvas(program)
}

struct NowIcon;

impl canvas::Program<Message> for NowIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let outline =
			Path::rounded_rectangle(Point::new(5.0, 2.0), Size::new(9.0, 12.0), 2.0.into());
		frame.stroke(&outline, Stroke::default().with_color(muted(theme)));
		let ticker = Color::from_rgb8(0xb5, 0x6d, 0x71);
		let left = Point::new(2.75, 6.0);
		frame.stroke(
			&Path::line(left, Point::new(14.5, left.y)),
			Stroke::default()
				.with_color(ticker)
				.with_width(1.5)
				.with_line_cap(LineCap::Round),
		);
		frame.fill(&Path::circle(left, 1.6), ticker);
		vec![frame.into_geometry()]
	}
}

/// An up or down chevron in the text color it sits on.
struct Chevron {
	up: bool,
}

impl canvas::Program<Message> for Chevron {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let (w, h) = (bounds.width, bounds.height);
		let (tip, base) = if self.up {
			(h * 0.3, h * 0.7)
		} else {
			(h * 0.7, h * 0.3)
		};
		let path = Path::new(|p| {
			p.move_to(Point::new(w * 0.15, base));
			p.line_to(Point::new(w * 0.5, tip));
			p.line_to(Point::new(w * 0.85, base));
		});
		frame.stroke(
			&path,
			Stroke::default()
				.with_color(muted(theme))
				.with_width(1.4)
				.with_line_cap(LineCap::Round),
		);
		vec![frame.into_geometry()]
	}
}

/// A sun for Day, a crescent moon for Night, on the raised thumb when chosen.
struct SkyIcon(Half, bool);

impl canvas::Program<Message> for SkyIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let day = self.0 == Half::Day;
		let size = bounds.width.min(bounds.height);
		let behind = if self.1 {
			card_color(theme).color
		} else {
			soft(theme)
		};
		draw_sky_icon(
			&mut frame,
			Point::new(size / 2.0, size / 2.0),
			size,
			day,
			sky_color(day, theme.extended_palette().is_dark),
			behind,
		);
		vec![frame.into_geometry()]
	}
}

pub(super) fn sky_color(day: bool, dark: bool) -> Color {
	if day {
		Color::from_rgb8(0xe0, 0x9a, 0x2b)
	} else if dark {
		Color::from_rgb8(0xc9, 0xc4, 0xf2)
	} else {
		Color::from_rgb8(0x4a, 0x48, 0x7a)
	}
}

pub(super) fn draw_sky_icon(
	frame: &mut Frame,
	center: Point,
	size: f32,
	day: bool,
	color: Color,
	behind: Color,
) {
	let s = size / 16.0;
	if day {
		frame.fill(&Path::circle(center, 3.2 * s), color);
		let stroke = Stroke::default()
			.with_color(color)
			.with_width(1.4 * s)
			.with_line_cap(LineCap::Round);
		for i in 0..8 {
			let angle = i as f32 * std::f32::consts::FRAC_PI_4;
			let (sin, cos) = angle.sin_cos();
			frame.stroke(
				&Path::line(
					Point::new(center.x + 5.2 * s * cos, center.y + 5.2 * s * sin),
					Point::new(center.x + 7.0 * s * cos, center.y + 7.0 * s * sin),
				),
				stroke,
			);
		}
	} else {
		// A full moon with a disc of whatever is behind it taken out.
		frame.fill(&Path::circle(center, 6.0 * s), color);
		frame.fill(
			&Path::circle(Point::new(center.x + 3.4 * s, center.y - 2.6 * s), 5.2 * s),
			behind,
		);
	}
}

/// The dial. Pressing or dragging on it picks the number nearest the
/// pointer; letting go of an hour moves on to the minutes, and of the minutes
/// to the seconds when there are any.
struct Dial<F, G> {
	hour: u32,
	minute: u32,
	second: u32,
	unit: Unit,
	twenty_four: bool,
	/// Whether the hours are a length of time rather than a time of day.
	length: bool,
	seconds: bool,
	change: F,
	select: G,
}

// The dial is drawn on a 240-unit square and scaled to fit.
const CENTER: f32 = 120.0;
const R_FACE: f32 = 114.0;
const R_NUMBER: f32 = 84.0;
const R_HAND: f32 = 64.0;
const R_TICK_OUT: f32 = 110.0;
const R_TICK_IN: f32 = 102.0;

impl<F, G> Dial<F, G> {
	/// The hour, minute and second the dial position at `angle` degrees
	/// picks.
	fn pick(&self, angle: f32) -> (u32, u32, u32) {
		let index = (angle / 30.0).round() as u32 % 12;
		match self.unit {
			Unit::Minute => (self.hour, index * 5, self.second),
			Unit::Second => (self.hour, self.minute, index * 5),
			// The dial keeps the half of the day Day or Night chose.
			Unit::Hour => (self.hour / 12 * 12 + index, self.minute, self.second),
		}
	}

	fn label(&self, index: u32) -> String {
		match self.unit {
			Unit::Minute | Unit::Second => format!("{:02}", index * 5),
			Unit::Hour if self.length => (self.hour / 12 * 12 + index).to_string(),
			Unit::Hour if self.twenty_four => format!("{:02}", self.hour / 12 * 12 + index),
			Unit::Hour if index == 0 => "12".into(),
			Unit::Hour => index.to_string(),
		}
	}

	/// What the dial moves on to once it is let go of.
	fn next(&self) -> Option<Unit> {
		match self.unit {
			Unit::Hour => Some(Unit::Minute),
			Unit::Minute if self.seconds => Some(Unit::Second),
			_ => None,
		}
	}
}

/// Degrees clockwise from twelve o'clock of `point` around the dial's center.
fn angle_of(point: Point, bounds: Rectangle) -> f32 {
	let k = bounds.width.min(bounds.height) / 240.0;
	let (x, y) = (point.x / k - CENTER, point.y / k - CENTER);
	x.atan2(-y).to_degrees().rem_euclid(360.0)
}

#[derive(Default)]
struct DialState {
	dragging: bool,
}

impl<F: Fn(u32, u32, u32) -> Message, G: Fn(Unit) -> Message> canvas::Program<Message>
	for Dial<F, G>
{
	type State = DialState;

	fn update(
		&self,
		state: &mut DialState,
		event: &canvas::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let pressed = matches!(
			event,
			canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
				| canvas::Event::Touch(touch::Event::FingerPressed { .. })
		);
		let moved = matches!(
			event,
			canvas::Event::Mouse(mouse::Event::CursorMoved { .. })
				| canvas::Event::Touch(touch::Event::FingerMoved { .. })
		);
		let released = matches!(
			event,
			canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
				| canvas::Event::Touch(
					touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }
				)
		);
		if released && state.dragging {
			state.dragging = false;
			return Some(match self.next() {
				Some(unit) => canvas::Action::publish((self.select)(unit)).and_capture(),
				None => canvas::Action::capture(),
			});
		}
		let point = match event {
			canvas::Event::Touch(
				touch::Event::FingerPressed { position, .. }
				| touch::Event::FingerMoved { position, .. },
			) => Some(*position - Vector::new(bounds.x, bounds.y)),
			_ => cursor.position_in(bounds),
		};
		if pressed {
			// A press elsewhere is not the dial's.
			point?;
			state.dragging = true;
		} else if !(moved && state.dragging) {
			return None;
		}
		let point = point.or_else(|| {
			cursor
				.position()
				.map(|p| p - Vector::new(bounds.x, bounds.y))
		})?;
		let (hour, minute, second) = self.pick(angle_of(point, bounds));
		if (hour, minute, second) == (self.hour, self.minute, self.second) {
			return Some(canvas::Action::capture());
		}
		Some(canvas::Action::publish((self.change)(hour, minute, second)).and_capture())
	}

	fn draw(
		&self,
		_state: &DialState,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let k = bounds.width.min(bounds.height) / 240.0;
		let palette = theme.extended_palette();
		let at = |radius: f32, degrees: f32| {
			let (sin, cos) = degrees.to_radians().sin_cos();
			Point::new((CENTER + radius * sin) * k, (CENTER - radius * cos) * k)
		};
		let center = Point::new(CENTER * k, CENTER * k);
		frame.fill(&Path::circle(center, R_FACE * k), soft(theme));
		for tick in 0..60 {
			let major = tick % 5 == 0;
			let degrees = tick as f32 * 6.0;
			let inner = if major { R_TICK_IN } else { R_TICK_IN + 4.0 };
			frame.stroke(
				&Path::line(at(inner, degrees), at(R_TICK_OUT, degrees)),
				Stroke::default()
					.with_color(if major {
						muted(theme).scale_alpha(0.55)
					} else {
						edge_color(theme)
					})
					.with_width(if major { 1.5 } else { 1.2 } * k.max(0.8))
					.with_line_cap(LineCap::Round),
			);
		}
		let (degrees, chosen) = match self.unit {
			Unit::Minute => (
				self.minute as f32 * 6.0,
				self.minute.is_multiple_of(5).then_some(self.minute / 5),
			),
			Unit::Second => (
				self.second as f32 * 6.0,
				self.second.is_multiple_of(5).then_some(self.second / 5),
			),
			Unit::Hour => ((self.hour % 12) as f32 * 30.0, Some(self.hour % 12)),
		};
		let accent_fill = palette.primary.base.color;
		if let Some(index) = chosen {
			let ring = Path::circle(at(R_NUMBER, index as f32 * 30.0), 15.0 * k);
			frame.fill(&ring, palette.primary.weak.color);
			frame.stroke(
				&ring,
				Stroke::default().with_color(accent_fill).with_width(1.0),
			);
		}
		for index in 0..12 {
			let on = chosen == Some(index);
			frame.fill_text(canvas::Text {
				content: self.label(index),
				position: at(R_NUMBER, index as f32 * 30.0),
				color: if on { accent(theme) } else { muted(theme) },
				size: iced::Pixels(13.5 * k.max(0.85)),
				font: Font {
					weight: if on { Weight::Bold } else { Weight::Medium },
					..Font::DEFAULT
				},
				align_x: iced::alignment::Horizontal::Center.into(),
				align_y: iced::alignment::Vertical::Center,
				..canvas::Text::default()
			});
		}
		let tip = at(R_HAND, degrees);
		frame.stroke(
			&Path::line(center, tip),
			Stroke::default()
				.with_color(accent_fill)
				.with_width(2.0 * k.max(0.8))
				.with_line_cap(LineCap::Round),
		);
		frame.fill(&Path::circle(tip, 5.5 * k), accent_fill);
		frame.fill(&Path::circle(center, 4.0 * k), accent_fill);
		vec![frame.into_geometry()]
	}

	fn mouse_interaction(
		&self,
		state: &DialState,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if state.dragging {
			mouse::Interaction::Grabbing
		} else if cursor.is_over(bounds) {
			mouse::Interaction::Pointer
		} else {
			mouse::Interaction::default()
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	type Test = Dial<fn(u32, u32, u32) -> Message, fn(Unit) -> Message>;

	fn dial(hour: u32, minutes: bool, twenty_four: bool) -> Test {
		Dial {
			hour,
			minute: 30,
			second: 0,
			unit: if minutes { Unit::Minute } else { Unit::Hour },
			twenty_four,
			length: false,
			seconds: false,
			change: |_, _, _| Message::Ignored,
			select: |_| Message::Ignored,
		}
	}

	#[test]
	fn the_dial_keeps_the_half_of_the_day() {
		// Three o'clock is three in the morning or fifteen in the afternoon.
		assert_eq!(dial(9, false, true).pick(90.0), (3, 30, 0));
		assert_eq!(dial(21, false, true).pick(90.0), (15, 30, 0));
		assert_eq!(dial(21, false, false).pick(0.0), (12, 30, 0));
		assert_eq!(dial(9, false, false).pick(0.0), (0, 30, 0));
	}

	#[test]
	fn minutes_snap_to_fives() {
		assert_eq!(dial(9, true, false).pick(100.0), (9, 15, 0));
		assert_eq!(dial(9, true, false).pick(355.0), (9, 0, 0));
	}

	#[test]
	fn a_24_hour_dial_labels_its_half_of_the_day() {
		assert_eq!(dial(9, false, true).label(0), "00");
		assert_eq!(dial(21, false, true).label(3), "15");
		assert_eq!(dial(21, false, false).label(0), "12");
		assert_eq!(dial(21, true, false).label(3), "15");
	}

	#[test]
	fn a_length_counts_hours_from_nought_and_goes_on_to_seconds() {
		let length = Dial {
			length: true,
			seconds: true,
			unit: Unit::Second,
			..dial(2, false, false)
		};
		assert_eq!(length.pick(90.0), (2, 30, 15));
		assert_eq!(
			Dial {
				unit: Unit::Hour,
				..length
			}
			.label(0),
			"0"
		);
		assert_eq!(
			Dial {
				unit: Unit::Hour,
				..length
			}
			.next(),
			Some(Unit::Minute)
		);
		assert_eq!(
			Dial {
				unit: Unit::Minute,
				..length
			}
			.next(),
			Some(Unit::Second)
		);
		assert_eq!(length.next(), None);
		assert_eq!(dial(9, true, false).next(), None);
	}

	#[test]
	fn angles_run_clockwise_from_twelve() {
		let bounds = Rectangle::new(Point::ORIGIN, iced::Size::new(240.0, 240.0));
		assert_eq!(angle_of(Point::new(120.0, 0.0), bounds).round(), 0.0);
		assert_eq!(angle_of(Point::new(240.0, 120.0), bounds).round(), 90.0);
		assert_eq!(angle_of(Point::new(0.0, 120.0), bounds).round(), 270.0);
	}
}

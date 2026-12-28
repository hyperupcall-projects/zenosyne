//! Draws the shapes of [`zenosyne_core::dashboards::chart`], and tells what
//! is under the pointer.

use std::borrow::Cow;

use iced::border::Radius;
use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineDash, LineJoin, Path, Stroke};
use iced::widget::{Space, column, container, row, text, tooltip};
use iced::{Color, Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use zenosyne_core::dashboards::chart::{
	Align, DASH, Drawing, Ink, Shape, Spot, Surface, draw, text_width,
};
use zenosyne_core::dashboards::{Content, WidgetKind};

use super::controls;
use crate::app::Message;

pub(super) fn surface(theme: &Theme) -> Surface {
	let palette = theme.extended_palette();
	Surface {
		card: controls::card_color(theme).color,
		text: controls::card_color(theme).text,
		quiet: palette.secondary.base.color,
		dark: palette.is_dark,
	}
}

/// A widget's chart, as big as it is let. `on_hover` is told the spot the
/// pointer comes to, and that it left. `hover` is what it was told last.
pub(super) fn chart<'a>(
	content: Cow<'a, Content>,
	hover: Option<&'a Spot>,
	on_hover: impl Fn(Option<Box<Spot>>) -> Message + 'a,
) -> Element<'a, Message> {
	let picture = iced::widget::canvas(Interactive { content, on_hover })
		.width(Fill)
		.height(Fill);
	let tip: Element<'a, Message> = match hover {
		Some(spot) => told(spot),
		None => Space::new().into(),
	};
	let showing = hover.is_some();
	// Always there, so that the chart keeps its state when the pointer comes
	// and goes.
	tooltip(picture, tip, tooltip::Position::FollowCursor)
		.gap(12)
		.padding(if showing { 8 } else { 0 })
		.style(move |theme| {
			if showing {
				controls::surface(theme)
			} else {
				container::Style::default()
			}
		})
		.into()
}

/// What is told about a spot.
fn told<'a>(spot: &'a Spot) -> Element<'a, Message> {
	let mut lines = column![text(&spot.title).size(11).style(text::secondary)].spacing(3);
	for (ink, value, name) in &spot.rows {
		let mut line = row![].spacing(6).align_y(iced::Center);
		if let Some(ink) = ink {
			line = line.push(swatch(*ink));
		}
		line = line.push(text(value).size(12).font(iced::Font {
			weight: iced::font::Weight::Semibold,
			..iced::Font::DEFAULT
		}));
		if !name.is_empty() {
			line = line.push(text(name).size(12).style(text::secondary));
		}
		lines = lines.push(line);
	}
	lines.into()
}

/// A dab of a color on a chart, beside what it stands for.
pub(super) fn swatch<'a>(ink: Ink) -> Element<'a, Message> {
	container(Space::new())
		.width(10)
		.height(10)
		.style(move |theme: &Theme| container::Style {
			background: Some(ink.color(&surface(theme)).into()),
			border: iced::Border {
				radius: crate::ui::controls::RADIUS_MARK.into(),
				..Default::default()
			},
			..Default::default()
		})
		.into()
}

/// What a kind of widget looks like.
pub(super) fn picture<'a>(kind: WidgetKind) -> Element<'a, Message> {
	let drawing = kind.picture();
	let (width, height) = (drawing.width, drawing.height);
	iced::widget::canvas(Still(drawing))
		.width(Length::Fixed(width))
		.height(Length::Fixed(height))
		.into()
}

struct Still(Drawing);

impl canvas::Program<Message> for Still {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		paint(&mut frame, &self.0, &surface(theme));
		vec![frame.into_geometry()]
	}
}

struct Interactive<'a, F> {
	content: Cow<'a, Content>,
	on_hover: F,
}

impl<F: Fn(Option<Box<Spot>>) -> Message> canvas::Program<Message> for Interactive<'_, F> {
	/// The spot that is pointed at.
	type State = Option<usize>;

	fn update(
		&self,
		state: &mut Self::State,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		if !matches!(event, iced::Event::Mouse(_)) {
			return None;
		}
		let drawing = draw(&self.content, bounds.width, bounds.height);
		let spot = cursor
			.position_in(bounds)
			.and_then(|point| drawing.spot(point.x, point.y));
		if spot == *state {
			return None;
		}
		*state = spot;
		let spot = spot.and_then(|spot| drawing.spots.into_iter().nth(spot));
		Some(canvas::Action::publish((self.on_hover)(spot.map(Box::new))))
	}

	fn draw(
		&self,
		state: &Self::State,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let on = surface(theme);
		let drawing = draw(&self.content, bounds.width, bounds.height);
		paint(&mut frame, &drawing, &on);
		if let Some(spot) = state.and_then(|spot| drawing.spots.get(spot)) {
			point_out(&mut frame, spot, &on);
		}
		vec![frame.into_geometry()]
	}
}

/// Marks the spot under the pointer.
fn point_out(frame: &mut Frame, spot: &Spot, on: &Surface) {
	if let Some(down) = spot.crosshair {
		let x = spot
			.marks
			.first()
			.map_or(spot.x + spot.width / 2.0, |mark| mark.0);
		frame.stroke(
			&Path::line(Point::new(x, 0.0), Point::new(x, down)),
			Stroke::default()
				.with_width(1.0)
				.with_color(on.quiet.scale_alpha(0.6)),
		);
	}
	for (x, y, ink) in &spot.marks {
		dot(frame, *x, *y, 4.5, ink.color(on), Some(on.card));
	}
}

fn dot(frame: &mut Frame, x: f32, y: f32, radius: f32, color: Color, ring: Option<Color>) {
	let at = Point::new(x, y);
	if let Some(ring) = ring {
		frame.fill(&Path::circle(at, radius + 2.0), ring);
	}
	frame.fill(&Path::circle(at, radius), color);
}

fn paint(frame: &mut Frame, drawing: &Drawing, on: &Surface) {
	for shape in &drawing.shapes {
		match shape {
			Shape::Rect {
				x,
				y,
				width,
				height,
				round,
				ink,
			} => {
				// No corner is rounder than there is room for.
				let most = (width / 2.0).min(*height);
				let radius = Radius::default()
					.top(round.0.min(most))
					.bottom(round.1.min(most));
				let size = Size::new(*width, *height);
				let path = Path::rounded_rectangle(Point::new(*x, *y), size, radius);
				frame.fill(&path, ink.color(on));
			}
			Shape::Frame {
				x,
				y,
				width,
				height,
				round,
				ink,
			} => {
				let size = Size::new(*width, *height);
				let path = Path::rounded_rectangle(Point::new(*x, *y), size, (*round).into());
				frame.stroke(
					&path,
					Stroke::default().with_width(1.0).with_color(ink.color(on)),
				);
			}
			Shape::Path {
				points,
				width,
				dashed,
				ink,
			} => {
				let segments: &[f32] = if *dashed { &[DASH.0, DASH.1] } else { &[] };
				frame.stroke(
					&through(points, None),
					Stroke {
						line_dash: LineDash {
							segments,
							offset: 0,
						},
						..Stroke::default()
							.with_width(*width)
							.with_color(ink.color(on))
							.with_line_cap(LineCap::Round)
							.with_line_join(LineJoin::Round)
					},
				);
			}
			Shape::Area { points, base, ink } => {
				frame.fill(&through(points, Some(*base)), ink.color(on));
			}
			Shape::Dot {
				x,
				y,
				radius,
				ink,
				ring,
			} => dot(
				frame,
				*x,
				*y,
				*radius,
				ink.color(on),
				ring.then_some(on.card),
			),
			Shape::Text {
				x,
				y,
				text,
				size,
				align,
				ink,
				backed,
			} => {
				let align_x = match align {
					Align::Start => iced::alignment::Horizontal::Left,
					Align::Middle => iced::alignment::Horizontal::Center,
					Align::End => iced::alignment::Horizontal::Right,
				};
				if *backed {
					let width = text_width(text, *size) + 6.0;
					let left = match align {
						Align::Start => x - 3.0,
						Align::Middle => x - width / 2.0,
						Align::End => x - width + 3.0,
					};
					frame.fill_rectangle(
						Point::new(left, y - size * 0.7),
						Size::new(width, size * 1.4),
						on.card,
					);
				}
				frame.fill_text(canvas::Text {
					content: text.clone(),
					position: Point::new(*x, *y),
					color: ink.color(on),
					size: (*size).into(),
					align_x: align_x.into(),
					align_y: iced::alignment::Vertical::Center,
					..canvas::Text::default()
				});
			}
		}
	}
}

/// A line through `points`, closed along `base` if there is one.
fn through(points: &[(f32, f32)], base: Option<f32>) -> Path {
	Path::new(|path| {
		let (Some(first), Some(last)) = (points.first(), points.last()) else {
			return;
		};
		path.move_to(Point::new(first.0, first.1));
		for (x, y) in &points[1..] {
			path.line_to(Point::new(*x, *y));
		}
		if let Some(base) = base {
			path.line_to(Point::new(last.0, base));
			path.line_to(Point::new(first.0, base));
			path.close();
		}
	})
}

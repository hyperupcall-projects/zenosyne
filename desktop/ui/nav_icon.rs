//! Navbar icons, drawn independently of the installed fonts.

use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Color, Element, Point, Rectangle, Renderer, Size, Theme, Vector, mouse};
use zenosyne_core::more_menu::{Item, MASONRY_TILE_RADIUS, MASONRY_TILES};
use zenosyne_core::motion::icon::{self as moves, Part};
use zenosyne_core::motion::{self, growth};
use zenosyne_core::theme::plan_layout::{self, PlanLayout};
use zenosyne_core::theme::{calendar_page, clock_icon, life_tree, settings_sliders};

use super::motion::{partly_drawn, playing, posed};
use crate::app::Message;
use crate::motion::Tree;

#[derive(Clone, Copy)]
pub(super) enum Icon {
	Masonry,
	Settings,
	Info,
	/// Life: a tree, with the leaves that today has grown so far.
	Tree(Tree),
	/// The day timeline.
	Calendar,
	Plan(PlanLayout),
	Tasks,
	/// The clock: a stopwatch whose purple sweep follows what is going on,
	/// the share of the soonest timer still to run, say. `None` when
	/// nothing is, which leaves a short sweep standing still.
	Clock(Option<f32>),
}

impl Icon {
	fn moves(self) -> Option<moves::Icon> {
		Some(match self {
			Self::Masonry => moves::Icon::More,
			Self::Settings => moves::Icon::Settings,
			Self::Info => return None,
			Self::Tree(_) => moves::Icon::Life,
			Self::Calendar => moves::Icon::Agenda,
			Self::Plan(layout) => moves::Icon::Plan(layout),
			Self::Tasks => moves::Icon::Tasks,
			Self::Clock(_) => moves::Icon::Clock,
		})
	}
}

pub(super) fn view<'a>(icon: Icon, size: f32, active: bool) -> Element<'a, Message> {
	pressed_view(icon, size, active, None)
}

/// The same picture, moving if the button it is on was `pressed` just now.
pub(super) fn pressed_view<'a>(
	icon: Icon,
	size: f32,
	active: bool,
	pressed: Option<Instant>,
) -> Element<'a, Message> {
	iced::widget::canvas(NavIcon {
		icon,
		active,
		pressed,
	})
	.width(size)
	.height(size)
	.into()
}

struct NavIcon {
	icon: Icon,
	active: bool,
	pressed: Option<Instant>,
}

/// How far past its square a picture may reach while it moves.
const ROOM: f32 = 6.0;

/// How long a cluster takes to open or close.
const OPENING: Duration = Duration::from_millis(360);

/// How far open a cluster of the tree is, from 0 to a little over 1, at rest
/// at either 0 or 1.
fn openness(tree: Tree, index: usize, now: Instant) -> f32 {
	let was = f32::from(growth::is_open(index, tree.from));
	let is = f32::from(growth::is_open(index, tree.to));
	let Some(grown) = tree.grown.filter(|_| was != is && crate::motion::enabled()) else {
		return is;
	};
	if now < grown {
		return was;
	}
	motion::progress(now - grown, OPENING).map_or(is, |t| was + (is - was) * motion::spring(t))
}

/// How much bigger the tree is as a leaf lands on it.
fn landing(tree: Tree, now: Instant) -> f32 {
	tree.landed
		.and_then(|landed| motion::progress(now.checked_duration_since(landed)?, motion::LAND))
		.map_or(1.0, |t| {
			motion::keyframes(&[(0.0, 1.0), (0.4, 1.2), (0.75, 0.96), (1.0, 1.0)], t)
		})
}

/// When the tree next needs drawing, if it is moving or about to.
fn tree_redraw(tree: Tree, now: Instant) -> Option<iced::window::RedrawRequest> {
	use iced::window::RedrawRequest;
	let spans = [(tree.landed, motion::LAND), (tree.grown, OPENING)];
	spans
		.into_iter()
		.filter_map(|(start, length)| Some((start?, length)))
		.filter_map(|(start, length)| {
			if now < start {
				Some(RedrawRequest::At(start))
			} else {
				(now < start + length).then_some(RedrawRequest::NextFrame)
			}
		})
		.min()
}

impl canvas::Program<Message> for NavIcon {
	type State = ();

	fn update(
		&self,
		_state: &mut (),
		event: &iced::Event,
		_bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		if !matches!(
			event,
			iced::Event::Window(iced::window::Event::RedrawRequested(_))
		) {
			return None;
		}
		let now = Instant::now();
		if playing(self.pressed, now).is_some() {
			return Some(canvas::Action::request_redraw());
		}
		let Icon::Tree(tree) = self.icon else {
			return None;
		};
		match tree_redraw(tree, now)? {
			iced::window::RedrawRequest::At(at) => Some(canvas::Action::request_redraw_at(at)),
			_ => Some(canvas::Action::request_redraw()),
		}
	}

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		// A little room around the picture, so that nothing is cut off as it
		// moves.
		let mut frame =
			Frame::with_bounds(renderer, Rectangle::with_size(bounds.size()).expand(ROOM));
		let scale = bounds.width.min(bounds.height) / 24.0;
		let point = |x, y| Point::new(x * scale, y * scale);
		let palette = theme.extended_palette();
		let color = if self.active {
			palette.primary.weak.text
		} else {
			palette.background.base.text
		};
		let stroke = Stroke {
			style: canvas::Style::Solid(color),
			width: 1.8 * scale,
			line_cap: LineCap::Round,
			line_join: LineJoin::Round,
			..Default::default()
		};
		let now = Instant::now();
		let played = playing(self.pressed, now).zip(self.icon.moves());
		let part = |index| played.map_or(Part::REST, |(t, icon)| icon.part(index, t));
		match self.icon {
			Icon::Masonry => {
				for (index, (item, [x, y, width, height])) in MASONRY_TILES.into_iter().enumerate()
				{
					let tile = Path::rounded_rectangle(
						point(x, y),
						Size::new(width * scale, height * scale),
						(MASONRY_TILE_RADIUS * scale).into(),
					);
					posed(&mut frame, scale, part(index), |frame| {
						frame.fill(&tile, item.color(palette.is_dark));
					});
				}
			}
			Icon::Settings => {
				// Two horizontal sliders (top knob right, bottom knob left),
				// with each active track and knob ring in color and the
				// remaining track in the icon's ink.
				let accents = settings_sliders::colors(palette.is_dark);
				let slider_stroke = |paint| Stroke {
					style: canvas::Style::Solid(paint),
					width: settings_sliders::STROKE_WIDTH * scale,
					..stroke
				};
				for (index, (slider, accent)) in settings_sliders::SLIDERS
					.into_iter()
					.zip(accents)
					.enumerate()
				{
					let slider = settings_sliders::Slider {
						knob_x: slider.knob_x + part(index * 3 + 2).dx,
						..slider
					};
					let (active_from, active_to) = slider.active_track();
					let (rest_from, rest_to) = slider.rest_track();
					frame.stroke(
						&Path::line(point(active_from, slider.y), point(active_to, slider.y)),
						slider_stroke(accent),
					);
					frame.stroke(
						&Path::line(point(rest_from, slider.y), point(rest_to, slider.y)),
						slider_stroke(color),
					);
					frame.stroke(
						&Path::circle(
							point(slider.knob_x, slider.y),
							settings_sliders::KNOB_RADIUS * scale,
						),
						slider_stroke(accent),
					);
				}
			}
			Icon::Info => {
				frame.stroke(&Path::circle(point(12.0, 12.0), 10.0 * scale), stroke);
				frame.stroke(&Path::line(point(12.0, 11.0), point(12.0, 17.0)), stroke);
				frame.fill(&Path::circle(point(12.0, 7.5), 1.4 * scale), color);
			}
			Icon::Tree(tree) => {
				// A tall, thin tree whose branches end in round clusters of
				// leaves, in three greens so that neighbouring clusters stand
				// apart. The trunk is drawn in the icon's ink.
				let leaves = life_tree::colors(palette.is_dark);
				let size = landing(tree, now);
				frame.translate(Vector::new(12.0 * scale, 23.0 * scale));
				frame.scale(size);
				frame.translate(Vector::new(-12.0 * scale, -23.0 * scale));
				let trunk = Path::new(|builder| {
					builder.move_to(point(11.0, 23.0));
					builder.line_to(point(12.9, 23.0));
					builder.line_to(point(12.4, 9.0));
					builder.line_to(point(11.6, 9.0));
					builder.close();
				});
				frame.fill(&trunk, color);
				let branches = Path::new(|builder| {
					builder.move_to(point(11.9, 18.2));
					builder.quadratic_curve_to(point(9.0, 17.6), point(7.6, 13.6));
					builder.move_to(point(12.3, 17.2));
					builder.quadratic_curve_to(point(15.0, 16.8), point(16.6, 13.4));
				});
				frame.stroke(
					&branches,
					Stroke {
						width: 1.1 * scale,
						..stroke
					},
				);
				posed(&mut frame, scale, part(1), |frame| {
					for (index, (x, y, radius, shade)) in life_tree::LEAVES.into_iter().enumerate()
					{
						let open = openness(tree, index, now);
						let radius =
							radius * (growth::BUD_SCALE + (1.0 - growth::BUD_SCALE) * open);
						let bud = growth::linear_bud_alpha(palette.is_dark);
						let alpha = bud + (1.0 - bud) * open.clamp(0.0, 1.0);
						frame.fill(
							&Path::circle(point(x, y), radius * scale),
							leaves[shade].scale_alpha(alpha),
						);
					}
				});
			}
			Icon::Clock(sweep) => {
				use clock_icon::*;
				let dark = palette.is_dark;
				let amber = Item::Notepad.color(dark);
				let [x, y] = CENTER;
				let center = point(x, y);
				let [x, y, width, height] = CROWN;
				let crown = Path::rounded_rectangle(
					point(x, y),
					Size::new(width * scale, height * scale),
					(CROWN_RADIUS * scale).into(),
				);
				posed(&mut frame, scale, part(0), |frame| {
					frame.fill(&crown, amber)
				});
				let [x, y, width, height] = NECK;
				frame.fill(
					&Path::rectangle(point(x, y), Size::new(width * scale, height * scale)),
					amber,
				);
				let [[x1, y1], [x2, y2]] = SHOULDER;
				frame.stroke(
					&Path::line(point(x1, y1), point(x2, y2)),
					Stroke {
						style: canvas::Style::Solid(amber),
						width: 2.4 * scale,
						..stroke
					},
				);
				let face = Path::circle(center, FACE_RADIUS * scale);
				frame.fill(&face, Item::Notes.color(dark).scale_alpha(0.24));
				frame.stroke(&face, stroke);
				if let Some(points) = sweep_points(sweep) {
					let wedge = Path::new(|builder| {
						builder.move_to(center);
						for [x, y] in points {
							builder.line_to(point(x, y));
						}
						builder.close();
					});
					posed(&mut frame, scale, part(2), |frame| {
						frame.fill(&wedge, Item::BrainDump.color(dark));
					});
				}
				for [[x1, y1], [x2, y2]] in TICKS {
					frame.stroke(
						&Path::line(point(x1, y1), point(x2, y2)),
						Stroke {
							style: canvas::Style::Solid(color.scale_alpha(0.6)),
							width: 1.4 * scale,
							..stroke
						},
					);
				}
				frame.fill(&Path::circle(center, 1.5 * scale), amber);
			}
			Icon::Plan(layout) => {
				for (index, &(shape, paint)) in layout.parts().iter().enumerate() {
					let fill = paint
						.accent(palette.is_dark)
						.unwrap_or(color.scale_alpha(plan_layout::PLAIN_ALPHA));
					let shape = super::more_menu::path(shape, scale);
					posed(&mut frame, scale, part(index), |frame| {
						frame.fill(&shape, fill);
					});
				}
			}
			Icon::Tasks => {
				draw_tasks(&mut frame, bounds.size(), part(0), part(1).drawn);
			}
			Icon::Calendar => {
				// A filled page with no outline: a red header held by two
				// rings in the icon's ink, over day tiles where today and an
				// event stand out in color from the faint plain days.
				let tile = |[x, y, width, height]: [f32; 4], radius: f32| {
					Path::rounded_rectangle(
						point(x, y),
						Size::new(width * scale, height * scale),
						(radius * scale).into(),
					)
				};
				let [header, ..] = calendar_page::colors(palette.is_dark);
				let page = tile(calendar_page::HEADER, calendar_page::HEADER_RADIUS);
				posed(&mut frame, scale, part(0), |frame| {
					frame.fill(&page, header)
				});
				for (index, ring) in calendar_page::RINGS.into_iter().enumerate() {
					let ring = tile(ring, calendar_page::RING_RADIUS);
					posed(&mut frame, scale, part(1 + index), |frame| {
						frame.fill(&ring, color);
					});
				}
				let first_day = 1 + calendar_page::RINGS.len();
				for (index, (day, accent)) in calendar_page::DAYS.into_iter().enumerate() {
					let paint = accent.map_or(
						color.scale_alpha(calendar_page::PLAIN_DAY_ALPHA),
						|accent| accent.color(palette.is_dark),
					);
					let day = tile(day, calendar_page::DAY_RADIUS);
					posed(&mut frame, scale, part(first_day + index), |frame| {
						frame.fill(&day, paint);
					});
				}
			}
		}
		vec![frame.into_geometry()]
	}
}

/// The green tile with its check, as in `assets/tasks.svg`, which the phone
/// shows. It is drawn here so that the check can be drawn in by hand.
fn draw_tasks(frame: &mut Frame, size: Size, tile: Part, check: f32) {
	/// The drawing's own square: where it starts and how wide it is.
	const ORIGIN: f32 = 5.0;
	const WIDTH: f32 = 54.0;
	const CHECK: [(f32, f32); 3] = [(21.0, 31.0), (29.0, 39.0), (44.0, 23.0)];
	const DARK: Color = Color::from_rgb8(0x06, 0x3B, 0x24);
	let scale = size.width.min(size.height) / WIDTH;
	let point = |x: f32, y: f32| Point::new((x - ORIGIN) * scale, (y - ORIGIN) * scale);
	let square = |x: f32, y: f32, width: f32, radius: f32| {
		Path::rounded_rectangle(
			point(x, y),
			Size::new(width * scale, width * scale),
			(radius * scale).into(),
		)
	};
	posed(frame, size.width.min(size.height) / 24.0, tile, |frame| {
		frame.fill(
			&square(9.0, 12.0, 46.0, 13.0),
			Color::from_rgb8(0x06, 0x4D, 0x2D).scale_alpha(0.28),
		);
		frame.fill(
			&square(9.0, 8.0, 46.0, 13.0),
			canvas::gradient::Linear::new(point(9.0, 8.0), point(55.0, 54.0))
				.add_stop(0.0, Color::from_rgb8(0x1A, 0xA2, 0x5B))
				.add_stop(1.0, Color::from_rgb8(0x08, 0x60, 0x39)),
		);
		frame.stroke(
			&square(12.5, 11.5, 39.0, 10.0),
			Stroke::default()
				.with_color(Color::from_rgb8(0xC9, 0xFF, 0xDA).scale_alpha(0.5))
				.with_width(1.6 * scale),
		);
		let points = partly_drawn(&CHECK, check);
		if points.is_empty() {
			return;
		}
		for (drop, color, width) in [(2.0, DARK.scale_alpha(0.55), 6.5), (0.0, Color::WHITE, 6.0)] {
			let line = Path::new(|path| {
				for (index, &(x, y)) in points.iter().enumerate() {
					let at = point(x, y + drop);
					if index == 0 {
						path.move_to(at);
					} else {
						path.line_to(at);
					}
				}
			});
			frame.stroke(
				&line,
				Stroke::default()
					.with_color(color)
					.with_width(width * scale)
					.with_line_cap(LineCap::Round)
					.with_line_join(LineJoin::Round),
			);
		}
	});
}

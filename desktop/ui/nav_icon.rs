//! Navbar line icons, drawn independently of the installed fonts.

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke, gradient};
use iced::{Color, Element, Point, Rectangle, Renderer, Size, Theme, mouse};
use zenosyne_core::more_menu::{Item, MASONRY_TILE_RADIUS, MASONRY_TILES};
use zenosyne_core::theme::plan_layout::{self, PlanLayout};
use zenosyne_core::theme::{calendar_page, life_tree, settings_sliders};

use crate::app::Message;

#[derive(Clone, Copy)]
pub(super) enum Icon {
	Masonry,
	Settings,
	Info,
	/// Life: a tree.
	Tree,
	/// The day timeline.
	Calendar,
	Plan(PlanLayout),
	Checklist,
	/// The clock: a stopwatch whose purple sweep follows what is going on,
	/// the share of the soonest timer still to run, say. `None` when
	/// nothing is, which leaves a short sweep standing still.
	Clock(Option<f32>),
}

pub(super) fn view<'a>(icon: Icon, size: f32, active: bool) -> Element<'a, Message> {
	iced::widget::canvas(NavIcon { icon, active })
		.width(size)
		.height(size)
		.into()
}

struct NavIcon {
	icon: Icon,
	active: bool,
}

impl canvas::Program<Message> for NavIcon {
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
		match self.icon {
			Icon::Masonry => {
				for (item, [x, y, width, height]) in MASONRY_TILES {
					let tile = Path::rounded_rectangle(
						point(x, y),
						Size::new(width * scale, height * scale),
						(MASONRY_TILE_RADIUS * scale).into(),
					);
					frame.fill(&tile, item.color(palette.is_dark));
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
				for (slider, accent) in settings_sliders::SLIDERS.into_iter().zip(accents) {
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
			Icon::Tree => {
				// A tall, thin tree whose branches end in round clusters of
				// leaves, in three greens so that neighbouring clusters stand
				// apart. The trunk is drawn in the icon's ink.
				let leaves = life_tree::colors(palette.is_dark);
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
				for (x, y, radius, shade) in life_tree::LEAVES {
					frame.fill(&Path::circle(point(x, y), radius * scale), leaves[shade]);
				}
			}
			Icon::Clock(sweep) => {
				let dark = palette.is_dark;
				let amber = Item::Notepad.color(dark);
				let center = point(12.0, 14.0);
				// The crown on top and the button at its shoulder.
				frame.fill(
					&Path::rounded_rectangle(
						point(9.3, 1.2),
						Size::new(5.4 * scale, 2.6 * scale),
						(1.1 * scale).into(),
					),
					amber,
				);
				frame.fill(
					&Path::rectangle(point(11.15, 3.4), Size::new(1.7 * scale, 2.4 * scale)),
					amber,
				);
				frame.stroke(
					&Path::line(point(17.9, 5.5), point(19.6, 3.8)),
					Stroke {
						style: canvas::Style::Solid(amber),
						width: 2.4 * scale,
						..stroke
					},
				);
				// A face tinted like the More menu's tiles, ringed in ink.
				frame.fill(
					&Path::circle(center, 8.6 * scale),
					Item::Notes.color(dark).scale_alpha(0.24),
				);
				frame.stroke(&Path::circle(center, 8.6 * scale), stroke);
				let share = sweep.unwrap_or(0.2).clamp(0.0, 1.0);
				if share > 0.005 {
					let radius = 6.4 * scale;
					let wedge = Path::new(|builder| {
						builder.move_to(center);
						let steps = (share * 60.0).ceil().max(2.0) as usize;
						for step in 0..=steps {
							let angle = std::f32::consts::TAU * share * step as f32 / steps as f32;
							builder.line_to(Point::new(
								center.x + radius * angle.sin(),
								center.y - radius * angle.cos(),
							));
						}
						builder.close();
					});
					frame.fill(&wedge, Item::BrainDump.color(dark));
				}
				for (from, to) in [
					((12.0, 7.0), (12.0, 8.3)),
					((19.0, 14.0), (17.7, 14.0)),
					((12.0, 21.0), (12.0, 19.7)),
					((5.0, 14.0), (6.3, 14.0)),
				] {
					frame.stroke(
						&Path::line(point(from.0, from.1), point(to.0, to.1)),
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
				for &(shape, paint) in layout.parts() {
					let fill = paint
						.accent(palette.is_dark)
						.unwrap_or(color.scale_alpha(plan_layout::PLAIN_ALPHA));
					frame.fill(&super::more_menu::path(shape, scale), fill);
				}
			}
			Icon::Checklist => checklist(&mut frame, scale),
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
				frame.fill(
					&tile(calendar_page::HEADER, calendar_page::HEADER_RADIUS),
					header,
				);
				for ring in calendar_page::RINGS {
					frame.fill(&tile(ring, calendar_page::RING_RADIUS), color);
				}
				for (day, accent) in calendar_page::DAYS {
					let paint = accent.map_or(
						color.scale_alpha(calendar_page::PLAIN_DAY_ALPHA),
						|accent| accent.color(palette.is_dark),
					);
					frame.fill(&tile(day, calendar_page::DAY_RADIUS), paint);
				}
			}
		}
		vec![frame.into_geometry()]
	}
}

/// An apricot notepad, bound by three short rings, with one item ticked off
/// and two still to do. It is drawn in its own colors, the way an emoji is,
/// so it reads the same on every theme.
fn checklist(frame: &mut Frame, scale: f32) {
	let point = |x: f32, y: f32| Point::new(x * scale, y * scale);
	let rgb = |rgb: u32| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
	let rounded = |x: f32, y: f32, width: f32, height: f32, radius: f32| {
		Path::rounded_rectangle(
			point(x, y),
			Size::new(width * scale, height * scale),
			(radius * scale).into(),
		)
	};
	let line = |paint: Color, width: f32| Stroke {
		style: canvas::Style::Solid(paint),
		width: width * scale,
		line_cap: LineCap::Round,
		line_join: LineJoin::Round,
		..Default::default()
	};

	// The pad, lifted off the page by a soft shadow below and to its right.
	frame.fill(
		&rounded(3.2, 4.4, 18.8, 17.6, 2.8),
		rgb(0xBD623B).scale_alpha(0.33),
	);
	let (left, top, width, height) = (2.0, 3.0, 19.0, 18.0);
	frame.fill(
		&rounded(left, top, width, height, 2.8),
		gradient::Linear::new(point(left, top), point(left + width, top + height))
			.add_stop(0.0, rgb(0xFFE28D))
			.add_stop(1.0, rgb(0xFFB25D)),
	);
	frame.stroke(
		&Path::line(point(left, 7.6), point(left + width, 7.6)),
		Stroke {
			line_cap: LineCap::Butt,
			..line(rgb(0x9F5A32).scale_alpha(0.45), 0.6)
		},
	);
	for x in [7.0, 11.5, 16.0] {
		frame.stroke(
			&Path::line(point(x, 2.8), point(x, 6.2)),
			line(rgb(0x72433F), 1.5),
		);
	}

	// The items: ticked, then two empty boxes, each beside its line.
	let rows = [11.0, 14.8, 18.6];
	for (y, end) in rows.into_iter().zip([17.5, 17.5, 15.0]) {
		frame.stroke(
			&Path::line(point(10.0, y), point(end, y)),
			line(rgb(0x98583E), 1.1),
		);
	}
	for y in &rows[1..] {
		let check_box = rounded(4.6, y - 1.4, 2.8, 2.8, 0.6);
		frame.fill(&check_box, rgb(0xFFF2CC));
		frame.stroke(&check_box, line(rgb(0xA5603E), 0.5));
	}
	let tick = Path::new(|builder| {
		builder.move_to(point(4.5, 10.9));
		builder.line_to(point(5.5, 12.0));
		builder.line_to(point(7.6, 9.6));
	});
	frame.stroke(&tick, line(rgb(0x246A53), 1.2));
}

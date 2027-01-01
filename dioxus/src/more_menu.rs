//! The More sheet: a picture tile for each of the app's other pages.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::more_menu::{Item, PHONE_ROWS, Shape};

/// `left_out` is what no button or circle in the footer opens, which has tiles
/// here until one does.
#[component]
pub fn MoreSheet(
	left_out: Vec<Item>,
	on_close: EventHandler<()>,
	on_open: EventHandler<Item>,
) -> Element {
	let alone = left_out.len() % 2 == 1;
	let last = left_out.len().saturating_sub(1);
	let tiles = std::iter::once((Item::Tree, true))
		.chain(PHONE_ROWS.iter().flat_map(|row| {
			let wide = row.len() == 1;
			row.iter().map(move |&item| (item, wide))
		}))
		.chain(
			left_out
				.into_iter()
				.enumerate()
				.map(move |(index, item)| (item, alone && index == last)),
		);
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			div {
				class: "modal",
				role: "dialog",
				aria_label: "More",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::More)} "More" }
					div { class: "spacer" }
					button {
						class: "modal-close",
						title: "Close",
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body more-body",
					div { class: "more-grid",

						for (item, wide) in tiles {
							button {
								key: "{item.slug()}",
								class: match item {
									Item::Tree => "more-tile more-tile-wide more-tree",
									_ if wide => "more-tile more-tile-wide",
									_ => "more-tile",
								},
								style: "--tile:var(--more-{item.slug()});--tile-ink:var(--more-ink-{item.slug()});",
								onclick: move |_| on_open.call(item),
								if wide {
									span { class: "more-backdrop", {picture(item, 92)} }
								}
								span { class: "more-badge",
									if item == Item::Clock {
										crate::app::timekeeping::NavbarIcon { size: 26 }
									} else {
										{picture(item, 26)}
									}
								}
								span { class: "more-label", "{item.label()}" }
							}
						}
					}
				}
			}
		}
	}
}

fn picture(item: Item, size: u32) -> Element {
	rsx! {
		svg {
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			for shape in item.picture() {
				path { d: svg_path(*shape) }
			}
		}
	}
}

/// A picture painted in layers of color, each taken from the theme's
/// `--footer-{name}-{index}` so it follows light and dark. Its `layers` give
/// the shapes, which are the same on either theme.
pub(crate) fn layered_icon(
	class: &'static str,
	name: &'static str,
	layers: Vec<zenosyne_core::footer::Layer>,
) -> Element {
	moving_icon(class, name, layers, None)
}

/// The same, with the layers moving as `moves` does when its button is
/// pressed.
pub(crate) fn moving_icon(
	class: &'static str,
	name: &'static str,
	layers: Vec<zenosyne_core::footer::Layer>,
	moves: Option<zenosyne_core::motion::icon::Icon>,
) -> Element {
	use zenosyne_core::footer::Paint;
	let part = |index| moves.map(|icon| icon.class(index));
	rsx! {
		svg {
			class: "{class} {name}", width: "20", height: "20", view_box: "0 0 24 24",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			for (index, layer) in layers.into_iter().enumerate() {
				match layer.paint {
					Paint::Fill(_) => rsx! {
						path {
							class: part(index),
							d: svg_path(layer.shape),
							fill: "var(--footer-{name}-{index})", stroke: "none",
						}
					},
					Paint::Stroke { width, .. } => rsx! {
						path {
							class: part(index),
							d: svg_path(layer.shape),
							// For lines that are drawn in: see `motion::icon::css`.
							"pathLength": "1",
							fill: "none", stroke: "var(--footer-{name}-{index})", stroke_width: "{width}",
						}
					},
				}
			}
		}
	}
}

/// The stroke as SVG path data.
pub(crate) fn svg_path(shape: Shape) -> String {
	let through = |points: &[(f32, f32)]| {
		points
			.iter()
			.enumerate()
			.map(|(index, (x, y))| format!("{}{x} {y}", if index == 0 { "M" } else { "L" }))
			.collect::<Vec<_>>()
			.join(" ")
	};
	match shape {
		Shape::Lines(points) => through(points),
		Shape::Polygon(points) => format!("{} Z", through(points)),
		Shape::Circle { x, y, radius: r } => {
			let left = x - r;
			let across = r * 2.0;
			format!("M{left} {y} a{r} {r} 0 1 1 {across} 0 a{r} {r} 0 1 1 -{across} 0")
		}
		Shape::Arc {
			x,
			y,
			radius: r,
			from,
			to,
		} => {
			let at = |degrees: f32| {
				let (sin, cos) = degrees.to_radians().sin_cos();
				(x + r * cos, y + r * sin)
			};
			let (start_x, start_y) = at(from);
			let (end_x, end_y) = at(to);
			let large = i32::from(to - from > 180.0);
			format!("M{start_x} {start_y} A{r} {r} 0 {large} 1 {end_x} {end_y}")
		}
		Shape::RoundedRect {
			x,
			y,
			width,
			height,
			radius: r,
		} => {
			let (right, bottom) = (x + width, y + height);
			format!(
				"M{} {y} H{} A{r} {r} 0 0 1 {right} {} V{} A{r} {r} 0 0 1 {} {bottom} H{} A{r} {r} 0 0 1 {x} {} V{} A{r} {r} 0 0 1 {} {y} Z",
				x + r,
				right - r,
				y + r,
				bottom - r,
				right - r,
				x + r,
				bottom - r,
				y + r,
				x + r,
			)
		}
		Shape::Curve { from, through } => {
			let mut path = format!("M{} {}", from.0, from.1);
			for [a, b, end] in through {
				path.push_str(&format!(
					" C{} {} {} {} {} {}",
					a.0, a.1, b.0, b.1, end.0, end.1
				));
			}
			path
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn render(left_out: Vec<Item>) -> String {
		fn app(left_out: Vec<Item>) -> Element {
			rsx! {
				MoreSheet { left_out, on_close: |_| {}, on_open: |_| {} }
			}
		}
		let mut dom = VirtualDom::new_with_props(app, left_out);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn the_tiles_come_in_the_menus_order_each_with_a_picture() {
		let html = render(Vec::new());
		let mut from = 0;
		for label in ["Tree", "Travel", "Brain dump", "Measurements", "About"] {
			let wanted = format!(">{label}<");
			let found = html[from..]
				.find(&wanted)
				.unwrap_or_else(|| panic!("{label}: {html}"));
			from += found + wanted.len();
		}
		assert_eq!(html.matches("more-badge").count(), 5, "{html}");
		assert_eq!(html.matches("more-tile-wide").count(), 1, "{html}");
		// These are in the quick menus.
		for page in zenosyne_core::quick_menu::Page::ONLY_HERE {
			let label = format!(">{}<", page.item().unwrap().label());
			assert!(!html.contains(&label), "{page:?}: {html}");
		}
	}

	#[test]
	fn a_page_no_circle_opens_has_a_tile() {
		use zenosyne_core::quick_menu::{Edit, MobileSettings, Side};
		let mut settings = MobileSettings::default();
		// Take away everything but the last page of the left button.
		while settings.left.choices().count() > 1 {
			let place = zenosyne_core::quick_menu::Place {
				side: Side::Left,
				rung: 0,
				circle: 0,
			};
			settings.edit(Edit::Remove(place));
		}
		let html = render(settings.left_out().collect());
		for label in [
			"Habits",
			"Food Tracker",
			"Screen time",
			"Cardio",
			"Strength",
		] {
			assert!(html.contains(&format!(">{label}<")), "{label}: {html}");
		}
		assert!(!html.contains(">Flow<"));
	}

	#[test]
	fn a_page_that_loses_its_circle_has_a_tile_in_color() {
		use zenosyne_core::quick_menu::{Choice, Edit, MobileSettings, Page};
		let css = crate::style::preview_css();
		for page in Page::ONLY_HERE {
			let mut settings = MobileSettings::default();
			let place = settings.place(Choice::Open(page)).unwrap();
			settings.edit(Edit::Remove(place));
			let html = render(settings.left_out().collect());
			let item = page.item().unwrap();
			assert!(html.contains(&format!(">{}<", item.label())), "{html}");
			let slug = item.slug();
			for color in [format!("--more-{slug}"), format!("--more-ink-{slug}")] {
				assert!(html.contains(&format!("var({color})")), "{color}");
				assert!(css.contains(&format!("{color}:")), "{color}");
			}
		}
	}

	#[test]
	fn arcs_and_circles_become_svg_path_data() {
		assert_eq!(
			svg_path(Shape::Circle {
				x: 12.0,
				y: 12.0,
				radius: 2.0
			}),
			"M10 12 a2 2 0 1 1 4 0 a2 2 0 1 1 -4 0"
		);
		assert!(
			svg_path(Shape::Arc {
				x: 12.0,
				y: 10.0,
				radius: 7.0,
				from: 150.0,
				to: 390.0
			})
			.contains(" A7 7 0 1 1 ")
		);
	}
}

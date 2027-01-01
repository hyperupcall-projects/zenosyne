//! The pictures in the navigation, and the back, today and forward icons.

use super::*;

pub(crate) enum NavIcon {
	Masonry,
	Calendar,
	Tasks,
	Plan(look::plan_layout::PlanLayout),
	/// How many of the tree's clusters are open.
	Life(usize),
	Settings,
}

/// The green check, with its two lines marked so they can be drawn in.
pub(crate) static TASKS_SVG: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
	let check = zenosyne_core::motion::icon::Icon::Tasks.class(1);
	include_str!("../../assets/tasks.svg").replace(
		"<path d=\"m21 3",
		&format!("<path class=\"{check}\" pathLength=\"1\" d=\"m21 3"),
	)
});

/// Navbar icons use the desktop's 24-unit drawings. The `mv-` classes are the
/// parts that move when the button is pressed; `style.rs` has their rules.
pub(crate) fn nav_icon(icon: NavIcon) -> Element {
	use look::{calendar_page, life_tree, settings_sliders};
	use zenosyne_core::more_menu::{MASONRY_TILE_RADIUS, MASONRY_TILES};
	use zenosyne_core::motion::{growth, icon::Icon as Moves};

	let drawing = match icon {
		NavIcon::Tasks => {
			return rsx! {
				span { aria_hidden: "true", class: Moves::Tasks.class(0), dangerous_inner_html: TASKS_SVG.as_str() }
			};
		}
		NavIcon::Masonry => rsx! {
			for (index, (item, [x, y, width, height])) in MASONRY_TILES.into_iter().enumerate() {
				rect {
					class: Moves::More.class(index),
					x, y, width, height, rx: MASONRY_TILE_RADIUS,
					fill: "var(--more-{item.slug()})", stroke: "none",
				}
			}
		},
		NavIcon::Calendar => {
			let [x, y, width, height] = calendar_page::HEADER;
			rsx! {
				rect { class: Moves::Agenda.class(0), x, y, width, height, rx: calendar_page::HEADER_RADIUS, fill: "var(--calendar-header)", stroke: "none" }
				for (index, [x, y, width, height]) in calendar_page::RINGS.into_iter().enumerate() {
					rect { class: Moves::Agenda.class(1 + index), x, y, width, height, rx: calendar_page::RING_RADIUS, fill: "currentColor", stroke: "none" }
				}
				for (index, ([x, y, width, height], accent)) in calendar_page::DAYS.into_iter().enumerate() {
					rect {
						class: Moves::Agenda.class(1 + calendar_page::RINGS.len() + index),
						x, y, width, height, rx: calendar_page::DAY_RADIUS, stroke: "none",
						fill: match accent {
							Some(calendar_page::Accent::Today) => "var(--calendar-today)",
							Some(calendar_page::Accent::Event) => "var(--calendar-event)",
							None => "currentColor",
						},
						opacity: if accent.is_some() { 1.0 } else { calendar_page::PLAIN_DAY_ALPHA },
					}
				}
			}
		}
		NavIcon::Plan(layout) => {
			use look::plan_layout::{PLAIN_ALPHA, Paint};
			rsx! {
				for (index, &(shape, paint)) in layout.parts().iter().enumerate() {
					path {
						class: Moves::Plan(layout).class(index),
						d: more_menu::svg_path(shape),
						stroke: "none",
						fill: match paint {
							Paint::Plain => "currentColor",
							Paint::Today => "var(--calendar-today)",
							Paint::Event => "var(--calendar-event)",
						},
						opacity: if paint == Paint::Plain { PLAIN_ALPHA } else { 1.0 },
					}
				}
			}
		}
		NavIcon::Life(open) => rsx! {
			path { d: "M11 23H12.9L12.4 9H11.6Z", fill: "currentColor", stroke: "none" }
			path { d: "M11.9 18.2Q9 17.6 7.6 13.6M12.3 17.2Q15 16.8 16.6 13.4", stroke_width: "1.1" }
			g { class: Moves::Life.class(1),
				for (index, (x, y, radius, shade)) in life_tree::LEAVES.into_iter().enumerate() {
					circle {
						class: "life-leaf",
						"data-open": growth::is_open(index, open).to_string(),
						cx: x, cy: y, r: radius, fill: "var(--life-leaf-{shade})", stroke: "none",
					}
				}
			}
		},
		NavIcon::Settings => rsx! {
			for (index, slider) in settings_sliders::SLIDERS.into_iter().enumerate() {
				line {
					class: Moves::Settings.class(3 * index),
					x1: slider.active_track().0,
					y1: slider.y,
					x2: slider.active_track().1,
					y2: slider.y,
					stroke: "var(--settings-slider-{index})",
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
				line {
					class: Moves::Settings.class(3 * index + 1),
					x1: slider.rest_track().0,
					y1: slider.y,
					x2: slider.rest_track().1,
					y2: slider.y,
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
				circle {
					class: Moves::Settings.class(3 * index + 2),
					cx: slider.knob_x,
					cy: slider.y,
					r: settings_sliders::KNOB_RADIUS,
					stroke: "var(--settings-slider-{index})",
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
			}
		},
	};
	rsx! {
		svg {
			width: "24", height: "24", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{drawing}
		}
	}
}

/// Back, today and forward, as on the desktop: rounded chevrons either side
/// of a ring with a dot at its centre, "you are here".
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
	Back,
	Today,
	Forward,
}

/// A step icon, drawn in the button's text color.
pub(crate) fn step_icon(step: Step) -> Element {
	let shape = match step {
		Step::Back => rsx! { path { d: "M15 5 L8 12 L15 19" } },
		Step::Forward => rsx! { path { d: "M9 5 L16 12 L9 19" } },
		Step::Today => rsx! {
			circle { cx: "12", cy: "12", r: "7.5", stroke_width: "2" }
			circle { cx: "12", cy: "12", r: "3", fill: "currentColor", stroke: "none" }
		},
	};
	rsx! {
		svg {
			class: "step-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.4",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{shape}
		}
	}
}

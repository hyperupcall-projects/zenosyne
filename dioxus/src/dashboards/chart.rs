//! A widget's chart as an SVG, from the same shapes the desktop draws
//! ([`zenosyne_core::dashboards::chart`]).

use std::fmt::Write;
use std::rc::Rc;

use dioxus::prelude::*;
use zenosyne_core::dashboards::chart::{self, Align, DASH, Drawing, Ink, Shape, Spot, Surface};
use zenosyne_core::dashboards::view::SHADES;
use zenosyne_core::dashboards::{Content, WidgetKind};

/// Every ink there is, for the stylesheet.
fn inks() -> impl Iterator<Item = Ink> {
	let series = (0..zenosyne_core::dashboards::MOST_SERIES as u8)
		.flat_map(|place| [Ink::Series(place), Ink::Faint(place), Ink::Wash(place)]);
	series.chain((0..=SHADES).map(Ink::Shade)).chain([
		Ink::Grid,
		Ink::Text,
		Ink::Quiet,
		Ink::Card,
		Ink::Rule,
		Ink::Band,
		Ink::Met,
	])
}

fn name(ink: Ink) -> String {
	match ink {
		Ink::Series(place) => format!("series-{place}"),
		Ink::Faint(place) => format!("faint-{place}"),
		Ink::Wash(place) => format!("wash-{place}"),
		Ink::Shade(shade) => format!("shade-{shade}"),
		Ink::Grid => "grid".into(),
		Ink::Text => "text".into(),
		Ink::Quiet => "quiet".into(),
		Ink::Card => "card".into(),
		Ink::Rule => "rule".into(),
		Ink::Band => "band".into(),
		Ink::Met => "met".into(),
	}
}

/// The inks' colors for one scheme.
pub(crate) fn variables(on: &Surface) -> String {
	let mut css = String::new();
	for ink in inks() {
		let _ = write!(
			css,
			"--chart-{}:{};",
			name(ink),
			crate::css_color(ink.color(on))
		);
	}
	css
}

pub(super) fn paint(ink: Ink) -> String {
	format!("var(--chart-{})", name(ink))
}

/// A dab of a color on a chart, beside what it stands for.
pub(super) fn swatch(ink: Ink) -> Element {
	let color = paint(ink);
	rsx! { span { class: "dash-swatch", style: "background:{color}", aria_hidden: "true" } }
}

fn through(points: &[(f32, f32)]) -> String {
	let mut path = String::new();
	for (index, (x, y)) in points.iter().enumerate() {
		let step = if index == 0 { 'M' } else { 'L' };
		let _ = write!(path, "{step}{x:.1} {y:.1}");
	}
	path
}

/// A rectangle whose upper and lower corners differ.
fn block((x, y): (f32, f32), (width, height): (f32, f32), (up, down): (f32, f32)) -> String {
	let (right, bottom) = (x + width, y + height);
	format!(
		"M{x:.1} {:.1}Q{x:.1} {y:.1} {:.1} {y:.1}L{:.1} {y:.1}Q{right:.1} {y:.1} {right:.1} {:.1}L{right:.1} {:.1}Q{right:.1} {bottom:.1} {:.1} {bottom:.1}L{:.1} {bottom:.1}Q{x:.1} {bottom:.1} {x:.1} {:.1}Z",
		y + up,
		x + up,
		right - up,
		y + up,
		bottom - down,
		right - down,
		x + down,
		bottom - down,
	)
}

fn shape(key: usize, shape: &Shape) -> Element {
	match shape {
		Shape::Rect {
			x,
			y,
			width,
			height,
			round,
			ink,
		} => {
			let path = block((*x, *y), (*width, *height), *round);
			rsx! { path { key: "{key}", d: "{path}", fill: paint(*ink) } }
		}
		Shape::Frame {
			x,
			y,
			width,
			height,
			round,
			ink,
		} => rsx! {
			rect {
				key: "{key}",
				x: "{x:.1}", y: "{y:.1}", width: "{width:.1}", height: "{height:.1}", rx: "{round}",
				fill: "none", stroke: paint(*ink), stroke_width: "1",
			}
		},
		Shape::Path {
			points,
			width,
			dashed,
			ink,
		} => {
			let path = through(points);
			let dash = dashed.then(|| format!("{} {}", DASH.0, DASH.1));
			rsx! {
				path {
					key: "{key}",
					d: "{path}", fill: "none", stroke: paint(*ink), stroke_width: "{width}",
					stroke_linecap: if *dashed { "butt" } else { "round" }, stroke_linejoin: "round",
					stroke_dasharray: dash,
				}
			}
		}
		Shape::Area { points, base, ink } => {
			let (Some(first), Some(last)) = (points.first(), points.last()) else {
				return rsx! {};
			};
			let path = format!(
				"{}L{:.1} {base:.1}L{:.1} {base:.1}Z",
				through(points),
				last.0,
				first.0
			);
			rsx! { path { key: "{key}", d: "{path}", fill: paint(*ink) } }
		}
		Shape::Dot {
			x,
			y,
			radius,
			ink,
			ring,
		} => rsx! {
			circle {
				key: "{key}",
				cx: "{x:.1}", cy: "{y:.1}", r: "{radius}", fill: paint(*ink),
				stroke: ring.then(|| paint(Ink::Card)), stroke_width: ring.then_some("2"),
				"paint-order": "stroke",
			}
		},
		Shape::Text {
			x,
			y,
			text: words,
			size,
			align,
			ink,
			backed,
		} => rsx! {
			text {
				key: "{key}",
				x: "{x:.1}", y: "{y:.1}", fill: paint(*ink), font_size: "{size}",
				dominant_baseline: "central",
				text_anchor: match align {
					Align::Start => "start",
					Align::Middle => "middle",
					Align::End => "end",
				},
				stroke: backed.then(|| paint(Ink::Card)), stroke_width: backed.then_some("4"),
				"paint-order": "stroke",
				"{words}"
			}
		},
	}
}

/// What a place on the chart that was tapped is marked with.
fn marks(spot: &Spot) -> Element {
	let x = spot
		.marks
		.first()
		.map_or(spot.x + spot.width / 2.0, |mark| mark.0);
	rsx! {
		if let Some(down) = spot.crosshair {
			path { d: "M{x:.1} 0L{x:.1} {down:.1}", stroke: paint(Ink::Quiet), stroke_width: "1" }
		} else {
			rect {
				x: "{spot.x:.1}", y: "{spot.y:.1}", width: "{spot.width:.1}", height: "{spot.height:.1}", rx: "4",
				fill: "none", stroke: paint(Ink::Text), stroke_width: "2",
			}
		}
		for (index, (x, y, ink)) in spot.marks.iter().enumerate() {
			circle {
				key: "{index}",
				cx: "{x:.1}", cy: "{y:.1}", r: "4.5", fill: paint(*ink), stroke: paint(Ink::Card), stroke_width: "2",
			}
		}
	}
}

/// What is told about the place that was tapped. It stands clear of the
/// place, and of the finger.
fn told(spot: &Spot, width: f32, height: f32) -> Element {
	let x = spot
		.marks
		.first()
		.map_or(spot.x + spot.width / 2.0, |mark| mark.0);
	// It leans to whichever side keeps it on the chart.
	let share = (x / width.max(1.0)).clamp(0.0, 1.0) * 100.0;
	let up = if spot.crosshair.is_some() {
		0.0
	} else {
		spot.y
	};
	let bottom = height - up + 6.0;
	rsx! {
		div {
			class: "dash-told",
			role: "status",
			style: "left:{x:.1}px;bottom:{bottom:.1}px;transform:translateX(-{share:.0}%)",
			span { class: "dash-told-title", "{spot.title}" }
			for (index, (ink, value, name)) in spot.rows.iter().enumerate() {
				span { key: "{index}", class: "dash-told-row",
					if let Some(ink) = ink {
						{swatch(*ink)}
					}
					strong { "{value}" }
					if !name.is_empty() {
						span { class: "hint", "{name}" }
					}
				}
			}
		}
	}
}

/// A widget's chart. It is drawn for the room it has, which is `room` until
/// that has been measured. A tap tells about the place under it, and another
/// one there puts that away.
#[component]
pub(super) fn Picture(
	content: Content,
	room: (f32, f32),
	label: String,
	spot: Option<usize>,
	on_spot: EventHandler<Option<usize>>,
) -> Element {
	let mut measured = use_signal(|| None::<(f32, f32)>);
	let (width, height) = measured().unwrap_or(room);
	let drawing: Rc<Drawing> = Rc::new(chart::draw(&content, width, height));
	let shown = spot.and_then(|spot| drawing.spots.get(spot).cloned());
	rsx! {
		div {
			class: "dash-chart",
			onresize: move |event| {
				// The grid around it would take this for its own width.
				event.stop_propagation();
				if let Ok(size) = event.get_content_box_size() {
					let size = (size.width as f32, size.height as f32);
					if size.0 > 1.0 && size.1 > 1.0 && *measured.peek() != Some(size) {
						measured.set(Some(size));
					}
				}
			},
			svg {
				view_box: "0 0 {width:.1} {height:.1}",
				role: "img",
				"aria-label": "{label}",
				for (index, one) in drawing.shapes.iter().enumerate() {
					{shape(index, one)}
				}
				if let Some(shown) = &shown {
					{marks(shown)}
				}
			}
			if !drawing.spots.is_empty() {
				div {
					class: "dash-touch",
					onclick: {
						let drawing = drawing.clone();
						move |event: MouseEvent| {
							let at = event.element_coordinates();
							let hit = drawing.spot(at.x as f32, at.y as f32);
							on_spot.call(hit.filter(|hit| spot != Some(*hit)));
						}
					},
				}
			}
			if let Some(shown) = &shown {
				{told(shown, width, height)}
			}
		}
	}
}

/// What a kind of widget looks like, in small.
pub(super) fn picture(kind: WidgetKind) -> Element {
	let drawing = kind.picture();
	rsx! {
		svg {
			class: "dash-kind-picture",
			width: "{drawing.width}", height: "{drawing.height}",
			view_box: "0 0 {drawing.width} {drawing.height}",
			"aria-hidden": "true", "focusable": "false",
			for (index, one) in drawing.shapes.iter().enumerate() {
				{shape(index, one)}
			}
		}
	}
}

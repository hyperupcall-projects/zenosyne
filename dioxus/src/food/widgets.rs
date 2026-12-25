// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The pieces the Food Tracker's screens share: icons, rings, bars, dialogs.
//! After OpenNutriTracker's `core/presentation/widgets`.

use dioxus::prelude::*;
use zenosyne_core::food::{self, Food, Meal, Nutrient};

/// The page's pictures, as strokes on a 24-unit square.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
	Home,
	Diary,
	Plus,
	Trends,
	Person,
	Scale,
	Drop,
	Pencil,
	Down,
	Flame,
	Run,
	Timer,
	More,
	Breakfast,
	Lunch,
	Dinner,
	Snack,
	Barcode,
	Camera,
	Spark,
	Voice,
	Search,
	Back,
	Previous,
	Next,
	Expand,
	Trash,
	Copy,
	Flag,
	Target,
	Height,
	Calendar,
	Sliders,
	Recipe,
	Star,
	Check,
	Close,
	Minus,
	Play,
	Pause,
	Stop,
	Share,
	Heart,
	Map,
	Steps,
	Upload,
	Cut,
	Fit,
	Up,
	Repeat,
	Speaker,
	Info,
}

impl Icon {
	pub fn of(meal: Meal) -> Self {
		match meal {
			Meal::Breakfast => Self::Breakfast,
			Meal::Lunch => Self::Lunch,
			Meal::Dinner => Self::Dinner,
			Meal::Snack => Self::Snack,
		}
	}

	fn path(self) -> &'static str {
		match self {
			Self::Home => "M3 11.5 12 4l9 7.5M5.5 9.5V20h13V9.5M10 20v-6h4v6",
			Self::Diary => "M6 3h12v18H6zM10 3v7l2.5-2L15 10V3",
			Self::Plus => "M12 5v14M5 12h14",
			Self::Trends => "M3 17.5l5.5-6.5 4 3.5L21 6M15.5 6H21v5.5",
			Self::Person => "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4.5 20.5a7.5 7.5 0 0 1 15 0",
			Self::Scale => "M4 4h16v16H4zM8 9.5a5 5 0 0 1 8 0l-2.5 2h-3zM12 11.5V9",
			Self::Drop => "M12 3c3.5 4.2 6 7 6 10.5a6 6 0 0 1-12 0C6 10 8.5 7.2 12 3z",
			Self::Pencil => "M4 20l1-4L16.5 4.5l3 3L8 19zM14.5 6.5l3 3",
			Self::Down => "M12 5v14M6 13l6 6 6-6",
			Self::Flame => {
				"M12 3c.5 3.5 5.5 5.5 5.5 11a5.5 5.5 0 0 1-11 0c0-2 .8-3.5 2-4.5.2 1.5 1 2.3 2 2.5-.5-3.5.2-6.5 1.5-9z"
			}
			Self::Run => {
				"M13 4.5a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0M5 11l4-3h4l2.5 3.5H19M12.5 8.5 10 14l4 2.5L13 21M9.5 14.5 8 17.5H4.5"
			}
			Self::Timer => "M12 21a7.5 7.5 0 1 0 0-15 7.5 7.5 0 0 0 0 15M9.5 3h5M12 9.5v4l2.5 1.5",
			Self::More => "M12 5.5v.01M12 12v.01M12 18.5v.01",
			Self::Breakfast => {
				"M5 9h11v5a5 5 0 0 1-5 5h-1a5 5 0 0 1-5-5zM16 10h1.5a2.5 2.5 0 0 1 0 5H16M8 3v2.5M12 3v2.5"
			}
			Self::Lunch => {
				"M3.5 12h17a8.5 8.5 0 0 1-5 7.5h-7a8.5 8.5 0 0 1-5-7.5zM9 9c0-2 2-2 2-4M14 9c0-2 2-2 2-4"
			}
			Self::Dinner => {
				"M7 10v11M4.5 3v4.5a2.5 2.5 0 0 0 5 0V3M7 3v7M17 21V3c-2.5 1.5-3.5 4-3.5 7.5V14H17"
			}
			Self::Snack => {
				"M12 8c-2-1.8-7-1.3-7 4.5C5 17 8 21 10 21c1 0 1.2-.5 2-.5s1 .5 2 .5c2 0 5-4 5-8.5C19 6.7 14 6.2 12 8zM12 8c0-2 1-4 3-5"
			}
			Self::Barcode => {
				"M3 7V4h3M18 4h3v3M21 17v3h-3M6 20H3v-3M7.5 8v8M10.5 8v8M13.5 8v8M16.5 8v8"
			}
			Self::Camera => "M4 8h3l1.5-2.5h7L17 8h3v11H4zM12 16.5a3 3 0 1 0 0-6 3 3 0 0 0 0 6",
			Self::Spark => {
				"M11 4l1.8 5.2L18 11l-5.2 1.8L11 18l-1.8-5.2L4 11l5.2-1.8zM18.5 16v4.5M16.2 18.2h4.6"
			}
			Self::Voice => {
				"M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"
			}
			Self::Search => "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13M15.5 15.5l5 5",
			Self::Back => "M19 12H5M11 6l-6 6 6 6",
			Self::Previous => "M14.5 6l-6 6 6 6",
			Self::Next => "M9.5 6l6 6-6 6",
			Self::Expand => "M6 9.5l6 6 6-6",
			Self::Trash => "M5 7h14M10 7V4.5h4V7M7 7l.8 13h8.4L17 7M10.5 11v5.5M13.5 11v5.5",
			Self::Copy => "M9 9h11v11H9zM5 15H4V4h11v1",
			Self::Flag => "M6 21V4h11l-2 3.5 2 3.5H6",
			Self::Target => {
				"M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8M12 12v.01"
			}
			Self::Height => "M12 3v18M8.5 6.5 12 3l3.5 3.5M8.5 17.5 12 21l3.5-3.5",
			Self::Calendar => "M4 6h16v14H4zM4 10h16M8 3.5V7M16 3.5V7",
			Self::Sliders => {
				"M4 8h9M17 8h3M4 16h3M11 16h9M15 10a2 2 0 1 0 0-4 2 2 0 0 0 0 4M9 18a2 2 0 1 0 0-4 2 2 0 0 0 0 4"
			}
			Self::Recipe => {
				"M5 4h6a1 1 0 0 1 1 1v15a2 2 0 0 0-2-1.5H5zM19 4h-6a1 1 0 0 0-1 1v15a2 2 0 0 1 2-1.5h5z"
			}
			Self::Star => {
				"M12 3.5l2.6 5.4 5.9.8-4.3 4.1 1 5.9-5.2-2.8-5.2 2.8 1-5.9L3.5 9.7l5.9-.8z"
			}
			Self::Check => "M5 12.5l4.5 4.5L19 7.5",
			Self::Close => "M6 6l12 12M18 6 6 18",
			Self::Minus => "M5 12h14",
			Self::Play => "M7 4.5v15l12-7.5z",
			Self::Pause => "M8 5v14M16 5v14",
			Self::Stop => "M6 6h12v12H6z",
			Self::Share => "M12 15V4M8 7.5 12 3.5l4 4M6 11H5v9h14v-9h-1",
			Self::Heart => {
				"M12 20C5 15 3.5 11.5 3.5 8.5a4.25 4.25 0 0 1 8.5-1 4.25 4.25 0 0 1 8.5 1c0 3-1.5 6.5-8.5 11.5z"
			}
			Self::Map => "M9 4 3.5 6.5V20L9 17.5l6 2.5 5.5-2.5V4L15 6.5zM9 4v13.5M15 6.5V20",
			Self::Steps => {
				"M4 7a3 3 0 0 1 6 0c0 2-.5 3-.5 5h-4C5.5 10 4 9 4 7M5.7 15h3.7M14 11a3 3 0 0 1 6 0c0 2-1.5 3-1.5 5h-4c0-2-.5-3-.5-5M14.6 19h3.7"
			}
			Self::Upload => "M12 16V5M7.5 9 12 4.5 16.5 9M5 19.5h14",
			Self::Cut => {
				"M6 9a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5M6 20a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5M8 8l12 9M8 16 20 7"
			}
			Self::Fit => "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
			Self::Up => "M6 14.5l6-6 6 6",
			Self::Repeat => {
				"M4 11.5V10a3 3 0 0 1 3-3h12M16 4l3 3-3 3M20 12.5V14a3 3 0 0 1-3 3H5M8 20l-3-3 3-3"
			}
			Self::Speaker => {
				"M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a7.8 7.8 0 0 1 0 11"
			}
			Self::Info => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M12 11v5.5M12 7.8v.01",
		}
	}
}

pub fn icon(icon: Icon, size: u32) -> Element {
	rsx! {
		svg {
			class: "food-icon",
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "1.9",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: icon.path() }
		}
	}
}

/// How full something is, as a ring with its content in the middle. `part`
/// may be above 1, which fills the ring.
#[component]
pub fn Ring(
	part: f64,
	/// The outer width, in pixels.
	size: u32,
	stroke: u32,
	#[props(default = "var(--accent)".to_owned())] color: String,
	#[props(default)] label: Option<String>,
	children: Element,
) -> Element {
	let radius = f64::from(size - stroke) / 2.0;
	let middle = f64::from(size) / 2.0;
	let around = std::f64::consts::TAU * radius;
	let part = if part.is_finite() {
		part.clamp(0.0, 1.0)
	} else {
		0.0
	};
	let filled = around * part;
	rsx! {
		div {
			class: "food-ring",
			style: "width:{size}px;height:{size}px;",
			role: label.as_ref().map(|_| "img"),
			aria_label: label,
			svg {
				width: "{size}", height: "{size}", view_box: "0 0 {size} {size}",
				"aria-hidden": "true",
				circle {
					class: "food-ring-track",
					cx: "{middle}", cy: "{middle}", r: "{radius}", stroke_width: "{stroke}",
				}
				if part > 0.0 {
					circle {
						class: "food-ring-part",
						cx: "{middle}", cy: "{middle}", r: "{radius}", stroke_width: "{stroke}",
						stroke_dasharray: "{filled:.2} {around:.2}",
						stroke: "{color}",
						transform: "rotate(-90 {middle} {middle})",
					}
				}
			}
			div { class: "food-ring-middle", {children} }
		}
	}
}

/// How full something is, as a bar.
pub fn bar(part: f64, color: &str) -> Element {
	let percent = if part.is_finite() {
		(part * 100.0).clamp(0.0, 100.0)
	} else {
		0.0
	};
	rsx! {
		div { class: "food-bar", "aria-hidden": "true",
			div { class: "food-bar-part", style: "width:{percent:.1}%;background:{color};" }
		}
	}
}

/// A macro's color, as a style value.
pub fn macro_color(nutrient: Nutrient) -> String {
	format!("var(--food-{})", nutrient.key())
}

/// A food's picture: its photo when it has one, over an emoji for its name.
pub fn thumb(food: &Food) -> Element {
	let photo = food
		.image
		.starts_with("https://")
		.then(|| food.image.clone());
	rsx! {
		span { class: "food-thumb", "aria-hidden": "true",
			if let Some(emoji) = food::emoji(&food.name) {
				span { class: "food-emoji", "{emoji}" }
			} else {
				{icon(if food.source == food::Source::Recipe { Icon::Recipe } else { Icon::Dinner }, 24)}
			}
			if let Some(photo) = photo {
				img { src: "{photo}", alt: "", loading: "lazy", referrerpolicy: "no-referrer" }
			}
		}
	}
}

/// A sheet over the page.
#[component]
pub fn Dialog(
	title: String,
	on_close: EventHandler<()>,
	#[props(default)] footer: Option<Element>,
	children: Element,
) -> Element {
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			div {
				class: "modal food-dialog",
				role: "dialog",
				aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", "{title}" }
					button {
						class: "modal-close",
						r#type: "button",
						title: "Close",
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body", {children} }
				if let Some(footer) = footer {
					div { class: "food-dialog-actions", {footer} }
				}
			}
		}
	}
}

/// A number typed into a field; a comma is taken as a decimal point.
pub fn parse(text: &str) -> Option<f64> {
	text.trim()
		.replace(',', ".")
		.parse()
		.ok()
		.filter(|value: &f64| value.is_finite())
}

/// A labelled field for a number, with its unit after it.
#[component]
pub fn NumberField(
	label: String,
	value: Signal<String>,
	#[props(default)] unit: String,
	#[props(default)] placeholder: String,
	#[props(default)] autofocus: bool,
	#[props(default)] on_enter: Option<EventHandler<()>>,
) -> Element {
	rsx! {
		label { class: "food-field",
			span { class: "food-field-label", "{label}" }
			span { class: "food-field-box",
				input {
					class: "client-input",
					r#type: "text",
					inputmode: "decimal",
					autocomplete: "off",
					aria_label: if unit.is_empty() { label.clone() } else { format!("{label} ({unit})") },
					placeholder,
					value: "{value}",
					onmounted: move |event| async move {
						if autofocus {
							let _ = event.set_focus(true).await;
						}
					},
					oninput: move |event| value.set(event.value()),
					onkeydown: move |event| {
						if event.key() == Key::Enter && let Some(enter) = on_enter {
							enter.call(());
						}
					},
				}
				if !unit.is_empty() {
					span { class: "food-field-unit", "{unit}" }
				}
			}
		}
	}
}

#[component]
pub fn TextField(
	label: String,
	value: Signal<String>,
	#[props(default)] placeholder: String,
	#[props(default)] inputmode: Option<&'static str>,
) -> Element {
	rsx! {
		label { class: "food-field",
			span { class: "food-field-label", "{label}" }
			input {
				class: "client-input",
				r#type: "text",
				autocomplete: "off",
				inputmode,
				placeholder,
				value: "{value}",
				oninput: move |event| value.set(event.value()),
			}
		}
	}
}

/// One choice of a few, side by side.
pub fn segments<T: Copy + PartialEq + 'static>(
	label: &'static str,
	options: impl IntoIterator<Item = (T, &'static str)>,
	current: Option<T>,
	mut on_pick: impl FnMut(T) + Copy + 'static,
) -> Element {
	rsx! {
		div { class: "food-segments", role: "group", aria_label: label,
			for (option, name) in options {
				button {
					key: "{name}",
					r#type: "button",
					aria_pressed: (current == Some(option)).to_string(),
					onclick: move |_| on_pick(option),
					"{name}"
				}
			}
		}
	}
}

/// One choice of several, one a line, each with a note.
pub fn choices<T: Copy + PartialEq + 'static>(
	label: &'static str,
	options: impl IntoIterator<Item = (T, &'static str, &'static str)>,
	current: T,
	mut on_pick: impl FnMut(T) + Copy + 'static,
) -> Element {
	rsx! {
		div { class: "food-choices", role: "radiogroup", aria_label: label,
			for (option, name, note) in options {
				button {
					key: "{name}",
					r#type: "button",
					role: "radio",
					aria_checked: (current == option).to_string(),
					onclick: move |_| on_pick(option),
					span { class: "food-choice-text",
						strong { "{name}" }
						if !note.is_empty() {
							span { class: "hint", "{note}" }
						}
					}
					if current == option {
						{icon(Icon::Check, 20)}
					}
				}
			}
		}
	}
}

/// A setting that is on or off.
#[component]
pub fn Toggle(
	label: String,
	#[props(default)] note: String,
	on: bool,
	on_change: EventHandler<bool>,
) -> Element {
	rsx! {
		label { class: "food-toggle",
			span { class: "food-choice-text",
				strong { "{label}" }
				if !note.is_empty() {
					span { class: "hint", "{note}" }
				}
			}
			input {
				r#type: "checkbox",
				role: "switch",
				checked: on,
				onchange: move |event| on_change.call(event.checked()),
			}
		}
	}
}

/// A row that opens something: a picture, a title and what it is now.
pub fn row(
	picture: Icon,
	title: &str,
	value: &str,
	mut on_open: impl FnMut() + 'static,
) -> Element {
	rsx! {
		button {
			class: "food-row",
			r#type: "button",
			onclick: move |_| on_open(),
			span { class: "food-chip-icon", {icon(picture, 22)} }
			span { class: "food-row-text",
				strong { "{title}" }
				if !value.is_empty() {
					span { class: "hint", "{value}" }
				}
			}
			{icon(Icon::Next, 18)}
		}
	}
}

/// What an empty list says.
pub fn empty(title: &str, note: &str) -> Element {
	rsx! {
		div { class: "food-empty",
			strong { "{title}" }
			p { class: "hint", "{note}" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn numbers_are_read_with_a_comma_or_a_point() {
		assert_eq!(parse(" 1,5 "), Some(1.5));
		assert_eq!(parse("2.25"), Some(2.25));
		assert_eq!(parse(""), None);
		assert_eq!(parse("inf"), None);
		assert_eq!(parse("two"), None);
	}
}

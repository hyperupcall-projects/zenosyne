//! A button that fans circles out over itself: press it, slide toward one and let
//! go, or tap it and then tap one. The quick menus in the footer are two, and so
//! are the + buttons of the Food and the Fitness Tracker. `quick_menu.js`, which
//! the footer loads for all of them, follows the finger. [`editor`] is where what
//! they do is chosen.
use dioxus::prelude::*;
use std::rc::Rc;
use std::time::Duration;
use zenosyne_core::quick_menu::{REACH, Spot};

pub(crate) mod editor;

/// One circle, and what it does.
pub struct Circle {
	/// The word inside it, which `label` contains.
	pub name: String,
	/// What it does, said above the fan while a finger is on it.
	pub label: String,
	pub picture: Element,
	pub disabled: bool,
	/// What it opens is on show.
	pub current: bool,
	pub on_pick: Rc<dyn Fn()>,
}

impl Circle {
	pub fn new(
		name: impl Into<String>,
		label: impl Into<String>,
		picture: Element,
		on_pick: impl Fn() + 'static,
	) -> Self {
		Self {
			name: name.into(),
			label: label.into(),
			picture,
			disabled: false,
			current: false,
			on_pick: Rc::new(on_pick),
		}
	}
}

/// Where a circle is, for the stylesheet.
fn place(Spot { reach, x, y }: Spot) -> String {
	format!("--reach:{reach}px;--x:{x:.4};--y:{y:.4};")
}

/// The button, which shows `picture`, and its circles, each at its place in
/// `spots`. `id` tells it apart from others on the page, and `hold` is how long a
/// press waits before it opens.
pub fn fan(
	id: &'static str,
	label: &str,
	(menu_class, button_class): (&str, &str),
	hold: Duration,
	spots: &[Spot],
	circles: Vec<Circle>,
	picture: Element,
) -> Element {
	// The caption stands over the last ring there is.
	let last = spots.iter().map(|spot| spot.reach).fold(0.0, f32::max);
	rsx! {
		div { class: "quick-menu {menu_class}", style: "--quick-outer:{last}px;--quick-hold:{hold.as_millis()}ms;",
			div { class: "quick-scrim" }
			div {
				id,
				class: "quick-actions",
				role: "menu",
				aria_label: "{label}",
				for (index, (circle, spot)) in circles.into_iter().zip(spots).enumerate() {
					button {
						key: "{index}",
						class: if spot.reach > REACH[0] { "quick-action quick-page" } else { "quick-action" },
						style: place(*spot),
						r#type: "button",
						role: "menuitem",
						aria_label: "{circle.label}",
						aria_current: circle.current.then_some("page"),
						disabled: circle.disabled,
						onclick: move |_| (circle.on_pick)(),
						{circle.picture}
						span { class: "quick-name", "{circle.name}" }
					}
				}
				// Filled in by the script, while a finger slides.
				div { class: "quick-caption", aria_hidden: "true" }
			}
			button {
				class: "quick-toggle {button_class}",
				r#type: "button",
				aria_label: "{label}",
				aria_haspopup: "menu",
				aria_expanded: "false",
				aria_controls: id,
				{picture}
			}
		}
	}
}

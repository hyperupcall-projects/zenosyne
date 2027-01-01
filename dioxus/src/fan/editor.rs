//! Choosing what the circles of a [fan](super) do, in a drawing of it as it opens.
//! Settings → Navigation preferences draws the footer's menus with the parts of
//! this, and the settings of the Food Tracker and of Cardio have [`PlusMenu`].
use dioxus::prelude::*;
use zenosyne_core::footer;
use zenosyne_core::motion::Cue;
use zenosyne_core::plus_menu::{Bubble, Bubbles, Edit, Place};
use zenosyne_core::quick_menu::{self as menu, Spot};

use crate::back::Back;

/// What both trackers call the page with their [`PlusMenu`], and say of it.
pub(crate) const PLUS_MENU: &str = "+ button";
pub(crate) const PLUS_MENU_NOTE: &str = "Choose the bubbles it opens";

/// How wide the phone is that the drawing shows the foot of, in the pixels the
/// menus are laid out in.
pub(crate) const WIDE: f32 = 320.0;
/// How much of it [`PlusMenu`] draws, how far up the middle of its button is, and
/// how big that is.
const TALL: f32 = 346.0;
const FOOT: f32 = 29.0;
const BUTTON: f32 = 48.0;

/// Where something `size` wide goes in the drawing, about the middle of a button
/// that is `across` and `foot` up.
pub(crate) fn at(across: f32, foot: f32, spot: Spot, size: f32) -> String {
	let (x, y) = spot.middle();
	format!(
		"--at-x:{:.2};--at-y:{:.2};--size:{size};",
		across + x,
		foot + y
	)
}

/// The same on the button itself.
pub(crate) fn on_button(across: f32, foot: f32, size: f32) -> String {
	let spot = Spot {
		reach: 0.0,
		x: 0.0,
		y: 0.0,
	};
	at(across, foot, spot, size)
}

/// A dashed line along each rung.
pub(crate) fn arcs(across: f32, foot: f32, rungs: usize) -> Element {
	rsx! {
		for (index, reach) in menu::REACH.iter().take(rungs).enumerate() {
			div { key: "arc-{index}", class: "fan-arc", style: on_button(across, foot, 2.0 * reach) }
		}
	}
}

pub(crate) fn plus() -> Element {
	rsx! {
		svg {
			view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.6",
			stroke_linecap: "round", "aria-hidden": "true", "focusable": "false",
			path { d: "M12 5v14M5 12h14" }
		}
	}
}

/// One of the things that something could do.
#[derive(Clone, PartialEq)]
pub(crate) struct Tile<T> {
	pub value: T,
	pub name: String,
	/// What it does, to be read out.
	pub label: String,
	pub picture: Element,
	/// The title it is found under.
	pub category: &'static str,
	/// Another one does it, and would trade.
	pub used: bool,
	/// Only the desktop has it.
	pub away: bool,
}

/// Everything a circle or button, as `what` calls it, could do, in one list with a
/// title over each of the `categories`.
pub(crate) fn tiles<T: Clone + PartialEq + 'static>(
	what: &str,
	chosen: Option<&T>,
	categories: &[&'static str],
	all: impl Iterator<Item = Tile<T>>,
	on_choose: impl Fn(T) + Copy + 'static,
) -> Element {
	let mut all: Vec<_> = all.collect();
	let categories = categories.iter().map(|category| {
		let under = all.extract_if(.., |tile| tile.category == *category);
		(*category, under.collect::<Vec<_>>())
	});
	let categories: Vec<_> = categories.filter(|(_, tiles)| !tiles.is_empty()).collect();
	rsx! {
		div { class: "fan-choices", role: "group", aria_label: "What the {what} does",
			for (title, tiles) in categories {
				div { key: "{title}", class: "fan-category", role: "group", aria_label: title,
					h3 { class: "fan-category-title", {title} }
					div { class: "fan-tiles",
						for Tile { value, name, label, picture, used, away, .. } in tiles {
							button {
								key: "{label}", r#type: "button", class: "fan-choice",
								aria_label: "{label}",
								aria_pressed: (Some(&value) == chosen).to_string(),
								"data-used": used.then_some("true"),
								"data-away": away.then_some("true"),
								onclick: move |_| on_choose(value.clone()),
								{picture}
								span { class: "quick-name", "{name}" }
							}
						}
					}
				}
			}
		}
	}
}

/// The title of the sheet, whatever it is choosing for.
const CHOOSE: &str = "Choose button";

/// The sheet around [`tiles`]. What is being chosen for can be taken away with
/// `on_remove`, if it is something that can be, unless it is the only one.
#[component]
pub(crate) fn Sheet(
	#[props(default)] on_remove: Option<Callback<()>>,
	#[props(default)] only: bool,
	on_close: Callback<()>,
	children: Element,
) -> Element {
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			div {
				class: "modal", role: "dialog", aria_modal: "true", aria_label: CHOOSE,
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						on_close.call(());
					}
				},
				div { class: "modal-head",
					h2 { class: "modal-title fan-title", {CHOOSE} }
					if let Some(remove) = on_remove {
						button {
							r#type: "button", class: "btn", disabled: only,
							onclick: move |_| remove.call(()),
							"Remove"
						}
					}
					button {
						r#type: "button", class: "modal-close", title: "Close", aria_label: "Close",
						onmounted: move |mounted| async move { let _ = mounted.set_focus(true).await; },
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body", {children} }
			}
		}
	}
}

/// What the sheet is choosing for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
	Bubble(Place),
	/// Another at the end of this rung, which is there once it is chosen.
	New(usize),
}

/// The + of a tracker with its bubbles around it. Tap one to choose what it does or
/// to take it away, or a dashed + to add one. `tiles` is everything they can do
/// here; a bubble that does something else is not shown, as it is not in the menu.
#[component]
pub(crate) fn PlusMenu<T: Bubble>(
	bubbles: Bubbles<T>,
	tiles: Vec<Tile<T>>,
	categories: Vec<&'static str>,
	on_edit: Callback<Edit<T>>,
) -> Element {
	let mut selected = use_signal(|| None::<Target>);
	// What was last given something to do, which squashes.
	let mut changed = use_signal(|| None::<Place>);
	let before = bubbles.clone();
	let edit = use_callback(move |edit: Edit<T>| {
		// Where the bubble ends up is worked out on a copy; the change itself is
		// made to whatever is stored by now.
		let place = before.clone().edit(edit.clone());
		on_edit.call(edit);
		selected.set(None);
		changed.set(place);
		if place.is_some() {
			crate::motion::cue_on(Cue::Arrange, ".fan-stage [data-changed=\"true\"]");
		}
	});
	let tile = |what: &T| tiles.iter().find(|tile| tile.value == *what);
	let shown: Vec<(Place, Tile<T>)> = bubbles
		.places()
		.filter_map(|(place, what)| Some((place, tile(what)?.clone())))
		.collect();
	let rungs = bubbles.rungs().len();
	let counts: Vec<usize> = (0..rungs)
		.map(|rung| shown.iter().filter(|(place, _)| place.rung == rung).count())
		.collect();
	let across = WIDE / 2.0;
	let spots = menu::fan(&counts);
	let adders: Vec<_> = (0..=rungs)
		.filter(|rung| bubbles.can_add(*rung))
		.map(|rung| {
			let count = counts.get(rung).copied().unwrap_or(0);
			let (size, label) = if rung == rungs {
				(menu::CIRCLE, "Add a rung".to_owned())
			} else {
				(menu::ADDER, format!("Add a bubble to rung {}", rung + 1))
			};
			let style = at(across, FOOT, menu::fan_adder(rung, count), size);
			(rung, style, label)
		})
		.collect();
	rsx! {
		div { class: "fan-frame", style: "--wide:{WIDE};--tall:{TALL};",
			div { class: "fan-stage fan-plus", role: "group", aria_label: "The bubbles of the + button",
				{arcs(across, FOOT, rungs)}
				div { class: "fan-bar" }
				div { class: "fan-plus-button", style: on_button(across, FOOT, BUTTON), {plus()} }
				for ((place, tile), spot) in shown.iter().cloned().zip(spots) {
					button {
						key: "bubble-{place.rung}-{place.bubble}", r#type: "button", class: "fan-circle",
						style: at(across, FOOT, spot, menu::CIRCLE),
						aria_label: "{tile.label}. Rung {place.rung + 1}, bubble {place.bubble + 1}",
						aria_expanded: (selected() == Some(Target::Bubble(place))).to_string(),
						aria_haspopup: "dialog",
						"data-changed": (changed() == Some(place)).then_some("true"),
						onclick: move |_| selected.set(Some(Target::Bubble(place))),
						{tile.picture}
						span { class: "quick-name", "{tile.name}" }
					}
				}
				for (rung, style, label) in adders {
					button {
						key: "add-{rung}", r#type: "button", class: "fan-adder", style,
						title: "{label}", aria_label: "{label}", aria_haspopup: "dialog",
						onclick: move |_| selected.set(Some(Target::New(rung))),
						{plus()}
					}
				}
			}
		}
		if bubbles != Bubbles::default() {
			button {
				r#type: "button", class: "btn fan-reset",
				onclick: move |_| edit.call(Edit::Reset),
				{footer::RESET_NAVIGATION}
			}
		}
		if let Some(target) = selected() {
			{
				let chosen = match target {
					Target::Bubble(place) => bubbles.get(place),
					Target::New(_) => None,
				};
				let note = match target {
					Target::Bubble(_) => "Trades with the bubble that has it",
					Target::New(_) => "Moves here from its place",
				};
				let choices = tiles.iter().cloned().map(|mut tile| {
					if Some(&tile.value) != chosen && bubbles.place(&tile.value).is_some() {
						tile.used = true;
						tile.label = format!("{}. {note}", tile.label);
					}
					tile
				});
				let choose = move |what: T| edit.call(match target {
					Target::Bubble(place) => Edit::Choose(place, what),
					Target::New(rung) => Edit::Add(rung, what),
				});
				let list = self::tiles("bubble", chosen, &categories, choices, choose);
				let remove = Callback::new(move |()| {
					if let Target::Bubble(place) = target {
						edit.call(Edit::Remove(place));
					}
				});
				rsx! {
					Sheet {
						on_remove: matches!(target, Target::Bubble(_)).then_some(remove),
						only: shown.len() < 2,
						on_close: move |()| selected.set(None),
						div { class: "fan-picker fan-plus",
							{list}
							p { class: "hint",
								match target {
									Target::Bubble(_) => "A dot marks what another bubble does. Choosing it trades the two.",
									Target::New(_) => "A dot marks what another bubble does. Choosing it moves that one here.",
								}
							}
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests;

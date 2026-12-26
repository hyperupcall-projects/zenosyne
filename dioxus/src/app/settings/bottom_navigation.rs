//! Settings → Mobile preferences → Bottom Navigation: the footer, with one of its
//! two menus drawn as it fans out. Tap a wide button or a circle, then what it
//! should do. A + on a rung adds a circle to it, and one over the last rung adds
//! another rung. The desktop's settings have the same drawing in the same place.
use super::*;
use crate::app::quick_menu::{button_picture, picture};
use zenosyne_core::footer;
use zenosyne_core::motion::Cue;
use zenosyne_core::quick_menu::{
	self as menu, MobileSettings, Part, Place, Side, Slot, Spot, Wide,
};

/// How wide the phone is that the drawing shows the foot of, and how tall the
/// part of it that is shown, in the pixels the menus are laid out in.
const WIDE: f32 = 320.0;
const TALL: f32 = 346.0;
/// How far up the button's middle is.
const FOOT: f32 = 26.0;
const BUTTON: f32 = 48.0;

/// Where something `size` wide goes in the drawing, about a button's middle.
fn at(side: Side, spot: Spot, size: f32) -> String {
	let (x, y) = spot.middle();
	let x = WIDE * side.across() + x;
	format!("--at-x:{x:.2};--at-y:{:.2};--size:{size};", FOOT + y)
}

fn on_button(side: Side, size: f32) -> String {
	let spot = Spot {
		reach: 0.0,
		x: 0.0,
		y: 0.0,
	};
	at(side, spot, size)
}

/// What a circle does and where it is, to be read out.
fn described(settings: &MobileSettings, place: Place) -> String {
	let choice = settings.choice(place).map_or("", Choice::label);
	format!(
		"{choice}. Rung {}, circle {}",
		place.rung + 1,
		place.circle + 1
	)
}

/// What a wide button that does this shows.
fn wide_picture(wide: Wide, calendar: &CalendarSettings) -> Element {
	match wide {
		Wide::Logs => crate::more::layered_icon("panel-footer-icon", "logs", footer::logs(false)),
		Wide::Toggle => crate::app::navigation::agenda_tasks_picture(
			crate::NavIcon::Calendar,
			crate::NavIcon::Tasks,
		),
		Wide::Add => crate::app::footer_picture("manual", footer::MANUAL),
		Wide::Circle(choice) => picture(choice, calendar),
	}
}

/// One of the things that something could do.
struct Tile<T> {
	value: T,
	name: &'static str,
	label: &'static str,
	picture: Element,
	/// Another one does it.
	used: bool,
}

/// Everything a circle or button, as `what` calls it, could do. `used` says
/// what another one does.
pub(super) fn choices(
	what: &'static str,
	chosen: Choice,
	used: impl Fn(Choice) -> bool,
	calendar: &CalendarSettings,
	on_choose: impl Fn(Choice) + Copy + 'static,
) -> Element {
	let all = Choice::all().map(|choice| Tile {
		value: choice,
		name: choice.name(),
		label: choice.label(),
		picture: picture(choice, calendar),
		used: used(choice),
	});
	tiles(what, chosen, all, on_choose)
}

fn tiles<T: Copy + PartialEq + 'static>(
	what: &'static str,
	chosen: T,
	all: impl Iterator<Item = Tile<T>>,
	on_choose: impl Fn(T) + Copy + 'static,
) -> Element {
	rsx! {
		div { class: "fan-choices", role: "group", aria_label: "What the {what} does",
			for Tile { value, name, label, picture, used } in all {
				button {
					key: "{label}", r#type: "button", class: "fan-choice",
					aria_label: if used {
						format!("{label}. Trades with the {what} that has it")
					} else {
						label.to_owned()
					},
					aria_pressed: (value == chosen).to_string(),
					"data-used": used.to_string(),
					onclick: move |_| on_choose(value),
					{picture}
					span { class: "quick-name", "{name}" }
				}
			}
		}
		p { class: "hint", "A dot marks what another {what} has. Choosing it trades the two." }
	}
}

#[component]
pub(super) fn BottomNavigation(config: Signal<Config>) -> Element {
	let (save, error) = use_preferences(config);
	let mut side = use_signal(|| Side::Left);
	let mut selected = use_signal(|| None::<Part>);
	let edit = use_callback(move |edit: Edit| {
		// Where the circle ends up is worked out on a copy; what is saved is the
		// same change to whatever is stored by now.
		let part = config.peek().mobile.clone().edit(edit);
		save.call(PreferenceChange::BottomNavigation(edit));
		selected.set(part);
		if part.is_some() {
			crate::motion::cue_on(Cue::Arrange, ".fan-stage [aria-pressed=\"true\"]");
		}
	});
	let settings = config.read().mobile.clone();
	let calendar = config.read().calendar.clone();
	let shown = side();
	let picked = match selected() {
		Some(Part::Circle(place)) => settings.choice(place).map(|chosen| (place, chosen)),
		_ => None,
	};
	let wide = match selected() {
		Some(Part::Wide(slot)) => Some(slot),
		_ => None,
	};
	let mut pick = move |part: Part| {
		let again = selected() == Some(part);
		selected.set((!again).then_some(part));
	};
	let fan = settings.fan(shown);
	let counts = fan.counts();
	let circles = fan.rungs().iter().enumerate().flat_map(|(rung, circles)| {
		(0..circles.len()).map(move |circle| Place {
			side: shown,
			rung,
			circle,
		})
	});
	let circles: Vec<_> = circles.zip(menu::spots(shown, &counts)).collect();
	let adders: Vec<_> = (0..=counts.len())
		.filter(|rung| settings.can_add(shown, *rung))
		.map(|rung| {
			let count = counts.get(rung).copied().unwrap_or(0);
			let (size, label) = if count == 0 {
				(menu::CIRCLE, "Add a rung".to_owned())
			} else {
				(menu::ADDER, format!("Add a circle to rung {}", rung + 1))
			};
			(
				rung,
				at(shown, menu::adder(shown, rung, count), size),
				label,
			)
		})
		.collect();
	let arcs = menu::REACH
		.iter()
		.take(counts.len())
		.map(|reach| 2.0 * reach);
	let mut show = move |next: Side| {
		if side() != next {
			side.set(next);
			selected.set(None);
		}
	};
	let usual = *fan == menu::Fan::usual(shown);
	rsx! {
		if picked.is_some() || wide.is_some() {
			crate::back::Back { undo: move |()| selected.set(None) }
		}
		div { class: "fan-sides", role: "group", aria_label: "Which quick menu",
			for option in Side::ALL {
				button {
					key: "{option.slug()}", r#type: "button", class: "btn fan-side",
					aria_label: option.title(),
					aria_pressed: (option == shown).to_string(),
					onclick: move |_| show(option),
					"{option.title()}"
				}
			}
		}
		div { class: "fan-frame",
			div {
				class: "fan-stage", role: "group", aria_label: "{shown.title()}'s circles",
				style: "--wide:{WIDE};--tall:{TALL};",
				for (index, size) in arcs.enumerate() {
					div { key: "arc-{index}", class: "fan-arc", style: on_button(shown, size) }
				}
				div { class: "fan-foot", role: "group", aria_label: "Wide buttons",
					for slot in Slot::ALL {
						button {
							key: "wide-{slot.slug()}", r#type: "button", class: "fan-wide",
							aria_label: "{settings.wide(slot)}. {slot.title()}",
							aria_pressed: (selected() == Some(Part::Wide(slot))).to_string(),
							onclick: move |_| pick(Part::Wide(slot)),
							{wide_picture(settings.wide(slot), &calendar)}
							span { class: "quick-name", "{settings.wide(slot).name()}" }
						}
					}
				}
				for option in Side::ALL {
					button {
						key: "button-{option.slug()}", r#type: "button",
						class: if option == shown { "fan-button shown" } else { "fan-button" },
						style: on_button(option, BUTTON),
						tabindex: "-1", aria_hidden: "true",
						onclick: move |_| show(option),
						{button_picture(option)}
					}
				}
				for (place, spot) in circles {
					button {
						key: "circle-{shown.slug()}-{place.rung}-{place.circle}",
						r#type: "button", class: "fan-circle",
						style: at(shown, spot, menu::CIRCLE),
						aria_label: described(&settings, place),
						aria_pressed: (selected() == Some(Part::Circle(place))).to_string(),
						onclick: move |_| pick(Part::Circle(place)),
						if let Some(choice) = settings.choice(place) {
							{picture(choice, &calendar)}
							span { class: "quick-name", "{choice.name()}" }
						}
					}
				}
				for (rung, style, label) in adders {
					button {
						key: "add-{shown.slug()}-{rung}", r#type: "button", class: "fan-adder", style,
						title: "{label}", aria_label: "{label}",
						onclick: move |_| edit.call(Edit::Add(shown, rung)),
						svg {
							view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.6",
							stroke_linecap: "round", "aria-hidden": "true", "focusable": "false",
							path { d: "M12 5v14M5 12h14" }
						}
					}
				}
			}
		}
		if let Some((place, chosen)) = picked {
			div { class: "fan-picker",
				div { class: "fan-picker-head",
					span { "Rung {place.rung + 1}, circle {place.circle + 1}: " strong { "{chosen.label()}" } }
					button {
						r#type: "button", class: "btn", disabled: !settings.can_remove(shown),
						onclick: move |_| edit.call(Edit::Remove(place)),
						"Remove"
					}
				}
				{choices(
					"circle",
					chosen,
					|choice| settings.place(choice).is_some_and(|other| other != place),
					&calendar,
					move |choice| edit.call(Edit::Choose(place, choice)),
				)}
			}
		} else if let Some(slot) = wide {
			div { class: "fan-picker",
				div { class: "fan-picker-head",
					span { "{slot.title()}: " strong { "{settings.wide(slot)}" } }
				}
				{tiles(
					"wide button",
					settings.wide(slot),
					Wide::all().map(|wide| Tile {
						value: wide,
						name: wide.name(),
						label: wide.label(),
						picture: wide_picture(wide, &calendar),
						used: settings.slot(wide).is_some_and(|other| other != slot),
					}),
					move |wide| edit.call(Edit::ChooseWide(slot, wide)),
				)}
			}
		} else {
			p { class: "hint", "Tap a wide button or a circle to choose what it does, or a + to add a circle." }
		}
		if settings.slot(Wide::Logs).is_none() {
			p { class: "hint", {menu::WITHOUT_LOGS} }
		}
		if !usual {
			button {
				r#type: "button", class: "btn fan-reset",
				onclick: move |_| edit.call(Edit::Reset(shown)),
				"Put the usual circles back"
			}
		}
		if settings.wide != Wide::USUAL {
			button {
				r#type: "button", class: "btn fan-reset",
				onclick: move |_| edit.call(Edit::ResetWide),
				"Put the usual wide buttons back"
			}
		}
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;
	use dioxus::core::{AttributeValue, Mutation, Mutations};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, rc::Rc};

	fn app(settings: MobileSettings) -> Element {
		let config = use_signal(move || Config {
			mobile: settings,
			..Config::default()
		});
		rsx! {
			section { class: "settings-section", BottomNavigation { config } }
		}
	}

	/// The buttons rendered with a label that starts with `label`.
	pub(crate) fn button(edits: &Mutations, label: &str) -> dioxus::core::ElementId {
		let found = edits.edits.iter().find_map(|edit| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(text),
				id,
				..
			} if text.starts_with(label) => Some(*id),
			_ => None,
		});
		found.unwrap_or_else(|| panic!("{label}"))
	}

	pub(crate) fn click(dom: &mut VirtualDom, button: dioxus::core::ElementId) {
		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, button);
		dom.render_immediate_to_vec();
	}

	pub(crate) fn write(name: &str, html: &str) {
		let Ok(directory) = std::env::var("ZENOSYNE_SETTINGS_PREVIEW_DIR") else {
			return;
		};
		for theme in ["light", "dark"] {
			let page = format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><main style=\"padding:10px\">{html}</main></body></html>",
				crate::style::preview_css()
			);
			let path = std::path::Path::new(&directory).join(format!("{name}-{theme}.html"));
			std::fs::write(path, page).unwrap();
		}
	}

	#[test]
	fn a_buttons_circles_are_drawn_with_room_for_more_where_there_is_some() {
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches("class=\"fan-circle\"").count(), 8, "{html}");
		for (label, there) in [
			("Record voice. Rung 1, circle 1", true),
			("Fitness Tracker. Rung 2, circle 4", true),
			// Both of its rungs are full.
			("Add a circle to rung", false),
			("Add a rung", true),
		] {
			assert_eq!(html.contains(label), there, "{label}: {html}");
		}
		assert!(!html.contains("Put the usual circles back"));
		assert!(
			!html.contains("fan-choice"),
			"nothing is picked out: {html}"
		);
		write("fan-left", &html);

		// Every rung of the other has a place, and there can be no fourth.
		let mut right = MobileSettings::default();
		right.edit(Edit::Remove(Place {
			side: Side::Left,
			rung: 0,
			circle: 0,
		}));
		let mut dom = VirtualDom::new_with_props(app, right);
		dom.rebuild_in_place();
		assert!(dioxus_ssr::render(&dom).contains("Put the usual circles back"));
	}

	#[test]
	fn the_other_button_shows_its_three_rungs() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		click(&mut dom, button(&edits, "Right round button"));
		let html = dioxus_ssr::render(&dom);
		for (label, there) in [
			("Multi-day. Rung 1, circle 2", true),
			("Month. Rung 2, circle 2", true),
			("Notes. Rung 3, circle 1", true),
			("Agenda. Rung 3, circle 2", true),
			("Me. Rung 1, circle 3", true),
			("Add a circle to rung 1", true),
			("Add a circle to rung 2", true),
			("Add a circle to rung 3", true),
			("Add a rung", false),
			("Record voice", false),
		] {
			assert_eq!(html.contains(label), there, "{label}: {html}");
		}
		write("fan-right", &html);
	}

	#[test]
	fn a_wide_button_is_tapped_and_then_given_something_else_to_do() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		let html = dioxus_ssr::render(&dom);
		let places = [
			"Logs. Left wide button",
			"Toggle calendar and tasks. Middle wide button",
			"Add. Right wide button",
		]
		.map(|label| html.find(&format!("aria-label=\"{label}\"")).expect(label));
		assert!(places.is_sorted());
		click(&mut dom, button(&edits, "Logs. Left wide button"));
		let html = dioxus_ssr::render(&dom);
		assert!(
			html.contains("Left wide button: <strong>Logs</strong>"),
			"{html}"
		);
		assert_eq!(
			html.matches("class=\"fan-choice\"").count(),
			Wide::all().count()
		);
		// The other two wide buttons have these.
		assert_eq!(html.matches("data-used=\"true\"").count(), 2);
		assert!(!html.contains(menu::WITHOUT_LOGS));
		write("wide-picked", &html);

		let mut chosen = MobileSettings::default();
		chosen.wide[0] = Wide::Circle(Choice::Open(menu::Page::Month));
		let mut dom = VirtualDom::new_with_props(app, chosen);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains(menu::WITHOUT_LOGS), "{html}");
		assert!(html.contains("Put the usual wide buttons back"));
		assert!(!html.contains("Put the usual circles back"));
		write("wide-changed", &html);
	}

	#[test]
	fn tapping_a_circle_offers_everything_it_could_do() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		click(&mut dom, button(&edits, "Take picture. Rung 1, circle 2"));
		let html = dioxus_ssr::render(&dom);
		assert_eq!(
			html.matches("class=\"fan-choice\"").count(),
			Choice::all().count(),
			"{html}"
		);
		assert!(html.contains("<strong>Take picture</strong>"), "{html}");
		// The usual circles use all but these four.
		assert_eq!(html.matches("data-used=\"false\"").count(), 5, "{html}");
		write("fan-picked", &html);

		// A second tap puts the choices away.
		click(&mut dom, button(&edits, "Take picture. Rung 1, circle 2"));
		assert!(!dioxus_ssr::render(&dom).contains("fan-choice"));
	}
}

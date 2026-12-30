//! Settings → Navigation preferences → Bottom Navigation: the footer, with one of
//! its menus drawn as it opens: the circles of a round button, or the boxes that
//! holding a wide one opens. Tap a wide button, a circle or a box, then what it
//! should do in the sheet that opens. A + on a rung adds a circle to it, one over
//! the last rung adds another rung, and one over the boxes adds a box. A pencil
//! under each button draws its menu. The desktop's settings have the same drawing in
//! the same place.
use super::*;
use crate::app::quick_menu::{button_picture, caption, picture};
use crate::back::Back;
use crate::food::widgets::{Icon, icon};
use zenosyne_core::footer;
use zenosyne_core::hold_menu as hold;
use zenosyne_core::motion::Cue;
use zenosyne_core::quick_menu::{
	self as menu, Buttons, Menu, MobileSettings, Pace, Part, Place, Side, Slot, Spot, Wide,
};

/// How wide the phone is that the drawing shows the foot of, and how tall the
/// part of it that is shown, in the pixels the menus are laid out in.
const WIDE: f32 = 320.0;
const TALL: f32 = 346.0;
/// How far up the button's middle is.
const FOOT: f32 = 26.0;
const BUTTON: f32 = 48.0;
/// What the wide buttons leave for a round one, as `--round` in the stylesheet.
const ROUND: f32 = 54.0;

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
		Wide::More => crate::more::layered_icon("panel-footer-icon", "more", footer::more(false)),
		Wide::Add => crate::app::footer_picture("manual", footer::MANUAL),
		Wide::Circle(choice) => picture(choice, calendar),
	}
}

/// One of the things that something could do.
pub(super) struct Tile<T> {
	pub value: T,
	pub name: &'static str,
	/// What it does, to be read out.
	pub label: String,
	pub picture: Element,
	/// Another one does it, and would trade.
	pub used: bool,
	/// Only the desktop has it.
	pub away: bool,
}

impl Tile<Choice> {
	pub(super) fn of(choice: Choice, calendar: &CalendarSettings) -> Self {
		Self {
			value: choice,
			name: choice.name(),
			label: caption(choice),
			picture: picture(choice, calendar),
			used: false,
			away: matches!(choice, Choice::Open(page) if !page.on_phone()),
		}
	}
}

impl Tile<Wide> {
	fn of_wide(wide: Wide, calendar: &CalendarSettings) -> Self {
		let (label, away) = match wide {
			Wide::Circle(choice) => {
				let tile = Tile::of(choice, calendar);
				(tile.label, tile.away)
			}
			_ => (wide.label().to_owned(), false),
		};
		Self {
			value: wide,
			name: wide.name(),
			label,
			picture: wide_picture(wide, calendar),
			used: false,
			away,
		}
	}
}

/// Everything a circle or button, as `what` calls it, could do.
pub(super) fn tiles<T: Copy + PartialEq + 'static>(
	what: &'static str,
	chosen: T,
	all: impl Iterator<Item = Tile<T>>,
	on_choose: impl Fn(T) + Copy + 'static,
) -> Element {
	rsx! {
		div { class: "fan-choices", role: "group", aria_label: "What the {what} does",
			for Tile { value, name, label, picture, used, away } in all {
				button {
					key: "{label}", r#type: "button", class: "fan-choice",
					aria_label: "{label}",
					aria_pressed: (value == chosen).to_string(),
					"data-used": used.then_some("true"),
					"data-away": away.then_some("true"),
					onclick: move |_| on_choose(value),
					{picture}
					span { class: "quick-name", "{name}" }
				}
			}
		}
	}
}

/// The sheet with everything that `part` could do.
#[component]
fn Choices(
	config: Signal<Config>,
	part: Part,
	on_edit: Callback<Edit>,
	on_close: Callback<()>,
) -> Element {
	let config = config.read();
	let (settings, calendar) = (&config.mobile, &config.calendar);
	let (title, removed, choices) = match part {
		Part::Wide(slot) => (
			slot.title().to_owned(),
			None,
			tiles(
				"wide button",
				settings.wide(slot),
				Wide::all().map(|wide| Tile::of_wide(wide, calendar)),
				move |wide| on_edit.call(Edit::ChooseWide(slot, wide)),
			),
		),
		Part::Circle(place) => {
			let Some(chosen) = settings.choice(place) else {
				return rsx! {};
			};
			(
				format!("Rung {}, circle {}", place.rung + 1, place.circle + 1),
				Some((settings.can_remove(place.side), Edit::Remove(place))),
				tiles(
					"circle",
					chosen,
					Choice::all().map(|choice| Tile::of(choice, calendar)),
					move |choice| on_edit.call(Edit::Choose(place, choice)),
				),
			)
		}
		Part::Box(slot, index) => {
			let Some(chosen) = settings.held(slot).choices().get(index).copied() else {
				return rsx! {};
			};
			(
				format!("{}, box {}", Menu::Held(slot).title(), index + 1),
				Some((true, Edit::RemoveBox(slot, index))),
				tiles(
					"box",
					chosen,
					Choice::all().map(|choice| Tile::of(choice, calendar)),
					move |choice| on_edit.call(Edit::ChooseBox(slot, index, choice)),
				),
			)
		}
	};
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			div {
				class: "modal", role: "dialog", aria_modal: "true", aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						on_close.call(());
					}
				},
				div { class: "modal-head",
					h2 { class: "modal-title fan-title", "{title}" }
					if let Some((can, remove)) = removed {
						button {
							r#type: "button", class: "btn", disabled: !can,
							onclick: move |_| on_edit.call(remove),
							"Remove"
						}
					}
					button {
						r#type: "button", class: "modal-close", title: "Close", aria_label: "Close {title}",
						onmounted: move |mounted| async move { let _ = mounted.set_focus(true).await; },
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body", {choices} }
			}
		}
	}
}

/// A dashed line along each rung.
#[component]
fn Arcs(side: Side, rungs: usize) -> Element {
	rsx! {
		for (index, reach) in menu::REACH.iter().take(rungs).enumerate() {
			div { key: "arc-{index}", class: "fan-arc", style: on_button(side, 2.0 * reach) }
		}
	}
}

/// Marks what was just given something to do, which squashes.
fn mark(changed: Option<Part>, part: Part) -> Option<&'static str> {
	(changed == Some(part)).then_some("true")
}

fn plus() -> Element {
	rsx! {
		svg {
			view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.6",
			stroke_linecap: "round", "aria-hidden": "true", "focusable": "false",
			path { d: "M12 5v14M5 12h14" }
		}
	}
}

/// The circles of a round button, and what adds more.
#[component]
fn Circles(
	config: Signal<Config>,
	side: Side,
	selected: Signal<Option<Part>>,
	changed: Option<Part>,
	on_edit: Callback<Edit>,
) -> Element {
	let config = config.read();
	let (settings, calendar) = (&config.mobile, &config.calendar);
	let fan = settings.fan(side);
	let counts = fan.counts();
	let circles = fan.rungs().iter().enumerate().flat_map(|(rung, circles)| {
		(0..circles.len()).map(move |circle| Place { side, rung, circle })
	});
	let circles: Vec<_> = circles.zip(menu::spots(side, &counts)).collect();
	let adders: Vec<_> = (0..=counts.len())
		.filter(|rung| settings.can_add(side, *rung))
		.map(|rung| {
			let count = counts.get(rung).copied().unwrap_or(0);
			let (size, label) = if count == 0 {
				(menu::CIRCLE, "Add a rung".to_owned())
			} else {
				(menu::ADDER, format!("Add a circle to rung {}", rung + 1))
			};
			(rung, at(side, menu::adder(side, rung, count), size), label)
		})
		.collect();
	rsx! {
		for (place, spot) in circles {
			button {
				key: "circle-{side.slug()}-{place.rung}-{place.circle}",
				r#type: "button", class: "fan-circle",
				style: at(side, spot, menu::CIRCLE),
				aria_label: described(settings, place),
				aria_expanded: (selected() == Some(Part::Circle(place))).to_string(),
				aria_haspopup: "dialog",
				"data-changed": mark(changed, Part::Circle(place)),
				onclick: move |_| selected.set(Some(Part::Circle(place))),
				if let Some(choice) = settings.choice(place) {
					{picture(choice, calendar)}
					span { class: "quick-name", "{choice.name()}" }
				}
			}
		}
		for (rung, style, label) in adders {
			button {
				key: "add-{side.slug()}-{rung}", r#type: "button", class: "fan-adder", style,
				title: "{label}", aria_label: "{label}",
				onclick: move |_| on_edit.call(Edit::Add(side, rung)),
				{plus()}
			}
		}
	}
}

/// The boxes that holding a wide button opens, and what adds one on top.
#[component]
fn Boxes(
	config: Signal<Config>,
	slot: Slot,
	selected: Signal<Option<Part>>,
	changed: Option<Part>,
	on_edit: Callback<Edit>,
) -> Element {
	let config = config.read();
	let stack = config.mobile.held(slot);
	let (boxes, neck) = hold::place(slot, WIDE, ROUND);
	let style = format!(
		"--boxes:{:.2};--boxes-wide:{:.2};--neck-from:{:.2};--neck-wide:{:.2};--row:{};--neck:{};",
		boxes.left,
		boxes.width(),
		neck.left - boxes.left,
		neck.width(),
		hold::ROW,
		hold::NECK,
	);
	rsx! {
		div { class: "fan-boxes fan-boxes-{slot.slug()}", style,
			if !stack.is_empty() {
				div { class: "fan-card",
					for (index, choice) in stack.choices().iter().copied().enumerate() {
						button {
							key: "box-{slot.slug()}-{index}", r#type: "button", class: "fan-box",
							aria_label: "{choice.label()}. Box {index + 1}",
							aria_expanded: (selected() == Some(Part::Box(slot, index))).to_string(),
							aria_haspopup: "dialog",
							"data-changed": mark(changed, Part::Box(slot, index)),
							onclick: move |_| selected.set(Some(Part::Box(slot, index))),
							{picture(choice, &config.calendar)}
							span { {hold::name(choice)} }
						}
					}
				}
				div { class: "fan-neck" }
			}
			if stack.has_room() {
				button {
					r#type: "button", class: "fan-box-adder",
					title: "Add a box", aria_label: "Add a box",
					onclick: move |_| on_edit.call(Edit::AddBox(slot)),
					{plus()}
				}
			}
		}
	}
}

#[component]
pub(super) fn BottomNavigation(config: Signal<Config>) -> Element {
	let (save, error) = use_preferences(config);
	let mut menu = use_signal(|| Menu::Round(Side::Left));
	// What the sheet is choosing for, while it is open.
	let mut selected = use_signal(|| None::<Part>);
	// What was last given something to do.
	let mut changed = use_signal(|| None::<Part>);
	let edit = use_callback(move |edit: Edit| {
		// Where the circle ends up is worked out on a copy; what is saved is the
		// same change to whatever is stored by now.
		let part = config.peek().mobile.clone().edit(edit);
		save.call(PreferenceChange::BottomNavigation(edit));
		// A new circle or box is asked about at once.
		let new = matches!(edit, Edit::Add(..) | Edit::AddBox(_));
		selected.set(part.filter(|_| new));
		changed.set(part);
		if part.is_some() {
			crate::motion::cue_on(Cue::Arrange, ".fan-stage [data-changed=\"true\"]");
		}
	});
	let settings = config.read().mobile.clone();
	let calendar = config.read().calendar.clone();
	let shown = menu();
	// As their buttons are, from the left.
	let mut menus = Menu::ALL;
	menus.sort_by(|a, b| a.middle(WIDE, ROUND).total_cmp(&b.middle(WIDE, ROUND)));
	let marked = move |part: Part| (changed() == Some(part)).then_some("true");
	let mut show = move |next: Menu| {
		if menu() != next {
			menu.set(next);
			changed.set(None);
		}
	};
	rsx! {
		div { class: "fan-frame", style: "--wide:{WIDE};--tall:{TALL};",
			div {
				class: "fan-stage", role: "group", aria_label: "{shown.title()}",
				if let Menu::Round(side) = shown {
					Arcs { side, rungs: settings.fan(side).counts().len() }
				}
				div { class: "fan-foot", role: "group", aria_label: "Wide buttons",
					for slot in Slot::ALL {
						button {
							key: "wide-{slot.slug()}", r#type: "button", class: "fan-wide",
							aria_label: "{settings.wide(slot)}. {slot.title()}",
							aria_expanded: (selected() == Some(Part::Wide(slot))).to_string(),
							aria_haspopup: "dialog",
							"data-changed": marked(Part::Wide(slot)),
							onclick: move |_| selected.set(Some(Part::Wide(slot))),
							{wide_picture(settings.wide(slot), &calendar)}
							span { class: "quick-name", "{settings.wide(slot).name()}" }
						}
					}
				}
				for option in Side::ALL {
					button {
						key: "button-{option.slug()}", r#type: "button",
						class: if Menu::Round(option) == shown { "fan-button shown" } else { "fan-button" },
						style: on_button(option, BUTTON),
						tabindex: "-1", aria_hidden: "true",
						onclick: move |_| show(Menu::Round(option)),
						{button_picture(option)}
					}
				}
				match shown {
					Menu::Round(side) => rsx! {
						Circles { config, side, selected, changed: changed(), on_edit: edit }
					},
					Menu::Held(slot) => rsx! {
						Boxes { config, slot, selected, changed: changed(), on_edit: edit }
					},
				}
			}
			// A pencil under each button, which draws what that one opens.
			div { class: "fan-edits", role: "group", aria_label: "Which menu to edit",
				for option in menus {
					button {
						key: "{option.slug()}", r#type: "button", class: "btn fan-edit",
						style: "--at-x:{option.middle(WIDE, ROUND):.2};",
						title: option.edit_label(), aria_label: option.edit_label(),
						aria_pressed: (option == shown).to_string(),
						onclick: move |_| show(option),
						{icon(Icon::Pencil, 20)}
					}
				}
			}
		}
		if !settings.is_usual(shown) {
			button {
				r#type: "button", class: "btn fan-reset",
				onclick: move |_| edit.call(Edit::Reset(shown)),
				{footer::RESET_NAVIGATION}
			}
		}
		for (buttons, id) in Buttons::ALL.into_iter().zip(["settings-round-pace", "settings-wide-pace"]) {
			{
				preference_choice(
					id,
					buttons.pace_title(),
					Pace::ALL,
					settings.pace(buttons),
					move |pace| edit.call(Edit::Pace(buttons, pace)),
				)
			}
		}
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
		if let Some(part) = selected() {
			Choices {
				config, part, on_edit: edit,
				on_close: move |()| selected.set(None),
			}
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
		assert_eq!(html.matches("class=\"fan-circle\"").count(), 10, "{html}");
		for (label, there) in [
			("Record voice. Rung 1, circle 1", true),
			("Cardio. Rung 2, circle 4", true),
			("Strength. Rung 3, circle 1", true),
			("Flow. Rung 3, circle 2", true),
			("Add a circle to rung 1", false),
			("Add a circle to rung 2", false),
			("Add a circle to rung 3", true),
			("Add a rung", false),
		] {
			assert_eq!(html.contains(label), there, "{label}: {html}");
		}
		assert!(!html.contains(footer::RESET_NAVIGATION));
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
		assert!(dioxus_ssr::render(&dom).contains(footer::RESET_NAVIGATION));
	}

	#[test]
	fn a_pencil_under_each_button_opens_what_it_does() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		let pressed = |html: &str| -> Vec<bool> {
			let row = html.split_once("class=\"fan-edits\"").unwrap().1;
			row.split("class=\"btn fan-edit\"")
				.skip(1)
				.map(|button| button.split_once('>').unwrap().0)
				.map(|button| button.contains("aria-pressed=\"true\""))
				.collect()
		};
		let html = dioxus_ssr::render(&dom);
		assert_eq!(pressed(&html), [false, true, false, false, false]);
		// They are after the drawing, in the order of the buttons over them, and have
		// a picture in place of words.
		let places = [
			"class=\"fan-stage\"",
			"aria-label=\"Edit what holding the left button opens\"",
			"aria-label=\"Edit the left round button\"",
			"aria-label=\"Edit what holding the middle button opens\"",
			"aria-label=\"Edit the right round button\"",
			"aria-label=\"Edit what holding the right button opens\"",
		]
		.map(|label| html.find(label).expect(label));
		assert!(places.is_sorted(), "{places:?}");
		assert!(!html.contains(">Hold left<") && !html.contains(">Left round button<"));
		click(&mut dom, button(&edits, "Edit what holding the right"));
		let html = dioxus_ssr::render(&dom);
		assert_eq!(pressed(&html), [false, false, false, false, true]);
		assert!(html.contains("Add a box"), "{html}");
	}

	#[test]
	fn the_other_button_shows_its_three_rungs() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		click(&mut dom, button(&edits, "Edit the right round button"));
		let html = dioxus_ssr::render(&dom);
		for (label, there) in [
			("Multi-day. Rung 1, circle 2", true),
			("Month. Rung 2, circle 2", true),
			("Notes. Rung 3, circle 1", true),
			("Quick Note. Rung 3, circle 2", true),
			("Agenda. Rung 3, circle 3", true),
			("Dashboards. Rung 3, circle 4", true),
			("Me. Rung 1, circle 3", true),
			("Add a circle to rung 1", true),
			("Add a circle to rung 2", true),
			("Add a circle to rung 3", false),
			("Add a rung", false),
			("Record voice", false),
		] {
			assert_eq!(html.contains(label), there, "{label}: {html}");
		}
		write("fan-right", &html);
	}

	#[test]
	fn holding_a_wide_button_has_boxes_that_can_be_changed() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		click(
			&mut dom,
			button(&edits, "Edit what holding the middle button opens"),
		);
		let html = dioxus_ssr::render(&dom);
		let places = ["Multi-day. Box 1", "Month. Box 2", "Agenda. Box 3"]
			.map(|label| html.find(&format!("aria-label=\"{label}\"")).expect(label));
		assert!(places.is_sorted(), "{html}");
		assert!(html.contains("Add a box") && !html.contains("fan-circle"));
		assert!(!html.contains(footer::RESET_NAVIGATION));
		write("hold-middle", &html);

		// The others have none until they are given some.
		click(
			&mut dom,
			button(&edits, "Edit what holding the left button opens"),
		);
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Add a box") && !html.contains("fan-neck"));
		write("hold-left", &html);

		let mut full = MobileSettings::default();
		while full.edit(Edit::AddBox(Slot::Right)).is_some() {}
		let mut dom = VirtualDom::new_with_props(app, full);
		let edits = dom.rebuild_to_vec();
		let hold = button(&edits, "Edit what holding the right button opens");
		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, hold);
		let edits = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches("class=\"fan-box\"").count(), hold::MOST);
		assert!(
			!html.contains("Add a box"),
			"there is no room for a seventh"
		);
		assert!(html.contains(footer::RESET_NAVIGATION));
		write("hold-right", &html);
		let second = settings_label(&html, "Box 2");
		click(&mut dom, button(&edits, &second));
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Hold right, box 2</h2>"), "{html}");
		assert!(html.contains(">Remove<"));
	}

	#[test]
	fn each_kind_of_button_has_its_own_choice_of_how_fast_it_opens() {
		let mut chosen = MobileSettings::default();
		chosen.edit(Edit::Pace(Buttons::Wide, Pace::Slow));
		let mut dom = VirtualDom::new_with_props(app, chosen);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		for (buttons, id, pace) in [
			(Buttons::Round, "settings-round-pace", "Fast"),
			(Buttons::Wide, "settings-wide-pace", "Slow"),
		] {
			assert!(html.contains(buttons.pace_title()), "{html}");
			let select = html.split_once(&format!("id=\"{id}\"")).unwrap().1;
			let select = select.split_once("</select>").unwrap().0;
			assert_eq!(select.matches("<option").count(), 3, "{select}");
			let option = select
				.split("<option")
				.find(|option| option.contains("selected"));
			assert!(option.unwrap().contains(&format!(">{pace}<")), "{select}");
		}
		assert!(
			!html.contains(footer::RESET_NAVIGATION),
			"that is about the menus"
		);
		write("pace", &html);
	}

	/// The whole of the label that ends with `end`.
	fn settings_label(html: &str, end: &str) -> String {
		let before = html.split_once(&format!("{end}\"")).expect(end).0;
		let start = before.rsplit_once('"').unwrap().1;
		format!("{start}{end}")
	}

	#[test]
	fn a_wide_button_is_tapped_and_then_given_something_else_to_do() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(app, MobileSettings::default());
		let edits = dom.rebuild_to_vec();
		let html = dioxus_ssr::render(&dom);
		let places = [
			"Logs. Left wide button",
			"Toggle timeline and tasks. Middle wide button",
			"More. Right wide button",
		]
		.map(|label| html.find(&format!("aria-label=\"{label}\"")).expect(label));
		assert!(places.is_sorted());
		click(&mut dom, button(&edits, "Logs. Left wide button"));
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("role=\"dialog\""), "{html}");
		assert!(html.contains("Left wide button</h2>"), "{html}");
		assert!(!html.contains(">Remove<"), "it cannot be taken away");
		assert_eq!(
			html.matches("class=\"fan-choice\"").count(),
			Wide::all().count()
		);
		write("wide-picked", &html);

		let mut chosen = MobileSettings::default();
		chosen.wide[0] = Wide::Circle(Choice::Open(menu::Page::Month));
		let mut dom = VirtualDom::new_with_props(app, chosen);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches(footer::RESET_NAVIGATION).count(), 1, "{html}");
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
		assert!(html.contains("Rung 1, circle 2</h2>"), "{html}");
		// Nothing says which others do the same, and nothing is explained.
		assert!(!html.contains("data-used") && !html.contains("class=\"hint\""));
		for label in ["Settings", "More", "Logs", "Toggle timeline and tasks"] {
			assert!(html.contains(&format!("aria-label=\"{label}\"")), "{label}");
		}
		assert!(html.contains("Routines is only on the desktop"), "{html}");
		write("fan-picked", &html);
	}

	#[test]
	fn the_sheet_closes_by_its_button_and_with_back() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		fn app(steps: crate::back::Steps) -> Element {
			let config = use_signal(Config::default);
			use_context_provider(|| steps);
			rsx! { BottomNavigation { config } }
		}
		let steps = crate::back::Steps::default();
		let mut dom = VirtualDom::new_with_props(app, steps.clone());
		let edits = dom.rebuild_to_vec();
		let circle = button(&edits, "Take picture. Rung 1, circle 2");
		assert!(steps.is_empty());
		click(&mut dom, circle);
		assert!(dioxus_ssr::render(&dom).contains("role=\"dialog\""));
		assert!(!steps.is_empty());
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		assert!(!dioxus_ssr::render(&dom).contains("role=\"dialog\""));
		assert!(steps.is_empty());

		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, circle);
		let edits = dom.render_immediate_to_vec();
		click(&mut dom, button(&edits, "Close "));
		assert!(!dioxus_ssr::render(&dom).contains("role=\"dialog\""));
	}
}

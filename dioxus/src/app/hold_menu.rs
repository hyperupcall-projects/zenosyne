//! What holding one of the footer's wide buttons opens: boxes stacked over it,
//! joined to it by a neck that passes between the round buttons. Slide to one and
//! let go, or lift and then tap one. While the button is held, a shadow rises
//! inside it, and as they open the rest of the screen darkens at once. Settings →
//! Navigation preferences chooses what they do, `hold_menu.js` follows the finger, and
//! [`zenosyne_core::hold_menu`] has the measures.
use super::quick_menu::{caption, is_disabled, picture, use_choose, use_is_current};
use super::*;
use zenosyne_core::hold_menu as hold;
use zenosyne_core::quick_menu::{Buttons, Choice, Slot};

/// What a button that has boxes says of them to a screen reader.
pub(super) const HINT: &str = "Hold for more";

/// What a wide button's boxes are called in the page.
pub(super) fn id(slot: Slot) -> &'static str {
	match slot {
		Slot::Left => "hold-left",
		Slot::Middle => "hold-middle",
		Slot::Right => "hold-right",
	}
}

/// The boxes of every wide button that has some, over the footer. `can_create` is
/// whether anything can be added yet.
#[component]
pub(super) fn HoldMenus(can_create: bool) -> Element {
	rsx! {
		for slot in Slot::ALL {
			HoldMenu { key: "{slot.slug()}", slot, can_create }
		}
	}
}

#[component]
fn HoldMenu(slot: Slot, can_create: bool) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let choose = use_choose();
	let is_current = use_is_current();
	let stack = use_memo(move || config.read().mobile.held(slot).clone());
	let stack = stack.read();
	if stack.is_empty() {
		return rsx! {};
	}
	let config = config.read();
	let calendar = &config.calendar;
	let hold = config.mobile.hold(Buttons::Wide).as_millis();
	rsx! {
		div {
			id: id(slot), class: "hold-menu",
			style: "--count:{stack.choices().len()};--hold-time:{hold}ms;",
			// The held button shows through it.
			div { class: "hold-shade" }
			div { class: "hold-shadow" }
			div { class: "hold-boxes",
				// From the lowest up, as they are drawn and read out.
				div { class: "hold-card", role: "menu", aria_label: slot.title(),
					for (index, choice) in stack.choices().iter().copied().enumerate() {
						button {
							key: "{index}", r#type: "button", class: "hold-row", role: "menuitem",
							aria_label: caption(choice),
							aria_current: is_current(choice).then_some("page"),
							disabled: is_disabled(choice, can_create),
							onclick: move |_| choose.call(choice),
							span { class: "hold-picture", {picture(choice, calendar)} }
							span { class: "hold-name", {name(choice)} }
						}
					}
				}
				div { class: "hold-neck" }
			}
		}
	}
}

/// What a box says. Only the desktop has some, and those say so on two lines.
fn name(choice: Choice) -> String {
	match choice {
		Choice::Open(page) if !page.on_phone() => caption(choice),
		_ => hold::name(choice).to_owned(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, cell::Cell, rc::Rc};
	use zenosyne_core::config::Config;
	use zenosyne_core::quick_menu::{Edit, MobileSettings, Pace, Page as Target, QuickAction};

	type Handle = Rc<Cell<Option<(Panels, Navigation)>>>;

	fn harness((chosen, can_create, handle): (MobileSettings, bool, Handle)) -> Element {
		let config = use_signal(move || Config {
			mobile: chosen,
			..Config::default()
		});
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let panels = navigation::use_panels();
		use_context_provider(|| panels);
		let navigation = navigation::use_navigation(config);
		use_context_provider(|| navigation);
		handle.set(Some((panels, navigation)));
		let activity = bottom_bar::Activity {
			label: "Logs",
			class: "panel-activity",
		};
		rsx! {
			div { class: "app",
				div { style: "flex:1" }
				bottom_bar::BottomBar { activity, can_create }
				quick_menu::QuickMenus { can_create }
			}
		}
	}

	fn drawn(settings: MobileSettings, can_create: bool) -> String {
		let props = (settings, can_create, Handle::default());
		let mut dom = VirtualDom::new_with_props(harness, props);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	/// Settings with `choices` over the button in `slot`, from the lowest up.
	fn with(slot: Slot, choices: &[Choice]) -> MobileSettings {
		let mut settings = MobileSettings::default();
		while !settings.held(slot).is_empty() {
			settings.edit(Edit::RemoveBox(slot, 0));
		}
		for (index, choice) in choices.iter().enumerate() {
			settings.edit(Edit::AddBox(slot));
			settings.edit(Edit::ChooseBox(slot, index, *choice));
		}
		settings
	}

	/// The boxes of one button, as they are drawn.
	fn boxes(html: &str, slot: Slot) -> Option<&str> {
		let from = html.split_once(&format!("id=\"{}\"", id(slot)))?.1;
		Some(from.split_once("hold-neck").unwrap().0)
	}

	#[test]
	fn the_middle_button_has_the_calendars_views_and_the_others_have_nothing() {
		let html = drawn(MobileSettings::default(), true);
		let middle = boxes(&html, Slot::Middle).unwrap();
		let places = ["Multi-day", "Month", "Agenda"].map(|label| {
			middle
				.find(&format!("aria-label=\"{label}\""))
				.expect(label)
		});
		assert!(places.is_sorted(), "from the lowest up: {middle}");
		assert_eq!(middle.matches("role=\"menuitem\"").count(), 3);
		assert!(boxes(&html, Slot::Left).is_none() && boxes(&html, Slot::Right).is_none());
		// Only the button that has boxes takes a hold, and says so.
		assert_eq!(html.matches("data-hold=").count(), 1);
		let toggle = html.split_once("panel-switch panel-middle").unwrap().1;
		let toggle = toggle.split_once('>').unwrap().0;
		assert!(toggle.contains("data-hold=\"hold-middle\""), "{toggle}");
		assert!(toggle.contains(HINT), "{toggle}");
		assert!(html.contains("aria-label=\"Switch to Tasks\""), "{html}");
	}

	#[test]
	fn the_buttons_at_the_sides_have_what_was_chosen() {
		let notes = Choice::Open(Target::Notes);
		for slot in [Slot::Left, Slot::Right] {
			let html = drawn(with(slot, &[notes, Choice::Add(QuickAction::Voice)]), true);
			let boxes = boxes(&html, slot).unwrap();
			assert!(boxes.contains("--count:2;"), "{boxes}");
			assert!(boxes.contains("Notes") && boxes.contains("Record voice"));
			assert!(html.contains(&format!("data-hold=\"{}\"", id(slot))));
		}
		let none = drawn(with(Slot::Middle, &[]), true);
		assert!(!none.contains("hold-menu") && !none.contains("data-hold"));
	}

	#[test]
	fn each_kind_of_button_says_how_long_it_is_held() {
		let mut settings = MobileSettings::default();
		let html = drawn(settings.clone(), true);
		assert_eq!(html.matches("--quick-hold:0ms;").count(), 2, "{html}");
		assert!(html.contains("--hold-time:400ms;"), "{html}");
		settings.edit(Edit::Pace(Buttons::Round, Pace::Slow));
		settings.edit(Edit::Pace(Buttons::Wide, Pace::Fast));
		let html = drawn(settings, true);
		assert_eq!(html.matches("--quick-hold:300ms;").count(), 2, "{html}");
		assert!(html.contains("--hold-time:250ms;"), "{html}");
	}

	#[test]
	fn what_a_box_cannot_do_for_now_or_on_a_phone_is_disabled() {
		let choices = [
			Choice::Add(QuickAction::Voice),
			Choice::Open(Target::Routines),
			Choice::Open(Target::Month),
		];
		for (can_create, disabled) in [(false, 2), (true, 1)] {
			let html = drawn(with(Slot::Middle, &choices), can_create);
			let boxes = boxes(&html, Slot::Middle).unwrap();
			assert_eq!(boxes.matches("disabled").count(), disabled, "{boxes}");
			assert!(
				boxes.contains(">Routines is only on the desktop<"),
				"{boxes}"
			);
		}
	}

	#[test]
	fn a_box_opens_its_page_and_then_says_that_it_is_the_one_on_show() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for (target, view) in [
			(Target::MultiDay, PlanView::MultiDay),
			(Target::Month, PlanView::Month),
			(Target::Agenda, PlanView::Schedule),
		] {
			let handle = Handle::default();
			let props = (MobileSettings::default(), true, handle.clone());
			let mut dom = VirtualDom::new_with_props(harness, props);
			let edits = dom.rebuild_to_vec().edits;
			// The first with the label is the box: the round menus come after it.
			let row = edits.iter().find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(text),
					id,
					..
				} if text == target.label() => Some(*id),
				_ => None,
			});
			let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
			let event = dioxus::core::Event::new(Rc::new(data) as Rc<dyn Any>, true);
			dom.runtime().handle_event("click", event, row.unwrap());
			dom.render_immediate_to_vec();
			let (_, navigation) = handle.get().unwrap();
			assert!(*navigation.page.peek() == Page::Plan, "{target:?}");
			assert!(*navigation.plan_view.peek() == view, "{target:?}");
			let html = dioxus_ssr::render(&dom);
			let boxes = boxes(&html, Slot::Middle).unwrap();
			assert_eq!(boxes.matches("aria-current=\"page\"").count(), 1);
		}
	}

	/// `ZENOSYNE_HOLD_PREVIEW=<dir>` saves the footer with all its scripts, to try
	/// in a browser.
	#[test]
	fn hold_menu_preview() {
		let Ok(directory) = std::env::var("ZENOSYNE_HOLD_PREVIEW") else {
			return;
		};
		let mut settings = MobileSettings::default();
		for slot in [Slot::Left, Slot::Right] {
			for (index, page) in [Target::Notes, Target::Routines, Target::Food, Target::Me]
				.into_iter()
				.enumerate()
			{
				settings.edit(Edit::AddBox(slot));
				settings.edit(Edit::ChooseBox(slot, index, Choice::Open(page)));
			}
		}
		let html = drawn(settings, true);
		for theme in ["light", "dark"] {
			let page = format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body>{html}</body><script type=\"module\">{}{}</script></html>",
				crate::style::preview_css(),
				include_str!("../quick_menu.js"),
				include_str!("../hold_menu.js"),
			);
			std::fs::write(format!("{directory}/hold-{theme}.html"), page).unwrap();
		}
	}
}

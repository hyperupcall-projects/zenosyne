//! The bar at the foot of every page: three wide buttons, which do what
//! Settings → Navigation preferences → Bottom Navigation chooses, with a [quick
//! menu](quick_menu)'s button standing between each two. Holding a wide button
//! opens its [boxes](hold_menu), if it has any.
use super::*;
use zenosyne_core::footer;
use zenosyne_core::quick_menu::{Slot, Wide};

/// What is happening in the background, for the button that opens the log.
#[derive(Clone, PartialEq)]
pub(super) struct Activity {
	pub label: &'static str,
	pub class: &'static str,
}

/// `can_create` is whether anything can be added yet.
#[component]
pub(super) fn BottomBar(activity: Activity, can_create: bool) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Navigation {
		page,
		mut plan_menu_open,
		..
	} = use_context::<Navigation>();
	let Panels {
		mut show_create,
		mut create_capture,
		show_scratch,
		mut show_more,
		mut show_clock,
		show_travel,
		mut show_log,
		show_about,
		..
	} = use_context::<Panels>();
	let choose = quick_menu::use_choose();
	let is_current = quick_menu::use_is_current();
	let settings = config.read();
	let more_active = show_more()
		|| page() == Page::Measurements
		|| show_travel()
		|| show_about()
		|| show_scratch().is_some_and(|p| p == scratch::Page::BrainDump);
	let buttons = Slot::ALL.map(|slot| {
		// The one in the middle is narrower.
		let middle = slot == Slot::Middle;
		let hold = (!settings.mobile.held(slot).is_empty()).then(|| hold_menu::id(slot));
		let hint = hold.map(|_| hold_menu::HINT);
		let class = |class: &str| {
			if middle {
				format!("{class} panel-middle")
			} else {
				class.to_owned()
			}
		};
		match settings.mobile.wide(slot) {
			Wide::Logs => rsx! {
				button {
					class: class(activity.class),
					"data-hold": hold, "aria-description": hint,
					title: footer::LOGS_TIP,
					aria_label: "{activity.label}. {footer::LOGS_TIP}",
					aria_haspopup: "dialog",
					aria_expanded: show_log().to_string(),
					onclick: move |_| show_log.set(!show_log()),
					{more::layered_icon("panel-footer-icon", "logs", footer::logs(false))}
					span { "{activity.label}" }
				}
			},
			Wide::Toggle => {
				let class = if middle {
					"panel-switch panel-middle"
				} else {
					"panel-switch"
				};
				rsx! { navigation::AgendaTasks { class, hold } }
			}
			Wide::More => {
				let base = if page() == Page::Life {
					"panel-more nav-more life-selected"
				} else {
					"panel-more nav-more"
				};
				rsx! {
					button {
						class: class(base),
						"data-hold": hold, "aria-description": hint,
						title: "More",
						aria_label: "More",
						aria_pressed: more_active.to_string(),
						aria_expanded: show_more().to_string(),
						onclick: move |_| {
							show_clock.set(None);
							plan_menu_open.set(false);
							show_more.set(true);
						},
						{nav_icon(NavIcon::Masonry)}
						span { "More" }
					}
				}
			}
			Wide::Add => rsx! {
				button {
					class: class("panel-add"),
					"data-hold": hold, "aria-description": hint,
					title: footer::ADD_LABEL,
					disabled: !can_create,
					onclick: move |_| {
						create_capture.set(crate::ai_input::Capture::Manual);
						show_create.set(true);
					},
					{footer_picture("manual", footer::MANUAL)}
					span { {footer::ADD_LABEL} }
				}
			},
			Wide::Circle(choice) => {
				let current = is_current(choice);
				rsx! {
					button {
						class: class("panel-wide"),
						"data-hold": hold, "aria-description": hint,
						title: quick_menu::caption(choice),
						aria_label: quick_menu::caption(choice),
						aria_current: current.then_some("page"),
						disabled: quick_menu::is_disabled(choice, can_create),
						onclick: move |_| choose.call(choice),
						span { class: "panel-wide-picture",
							{quick_menu::picture(choice, &settings.calendar)}
						}
						// It goes where there is no room for all of it.
						span { class: "panel-wide-name", "{choice.name()}" }
					}
				}
			}
		}
	});
	let [left, middle, right] = buttons;
	rsx! {
		footer { id: "panel-footer", class: "panel-footer",
			{left}
			// Where the quick menus' buttons stand, either side of the middle.
			span { class: "panel-quick-space" }
			{middle}
			span { class: "panel-quick-space" }
			{right}
		}
		hold_menu::HoldMenus { can_create }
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
	use zenosyne_core::quick_menu::{self as menu, Choice, Edit, MobileSettings, QuickAction};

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
		let activity = Activity {
			label: footer::LOGS_LABEL,
			class: "panel-activity",
		};
		rsx! {
			div { class: "app",
				div { style: "flex:1" }
				BottomBar { activity, can_create }
				quick_menu::QuickMenus { can_create }
			}
		}
	}

	fn with(wide: [Wide; 3]) -> MobileSettings {
		MobileSettings {
			wide,
			..Default::default()
		}
	}

	fn drawn(settings: MobileSettings, can_create: bool) -> String {
		let props = (settings, can_create, Handle::default());
		let mut dom = VirtualDom::new_with_props(harness, props);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	/// The bar alone, without the quick menus over it.
	fn bar(html: &str) -> &str {
		html.split_once("</footer>").unwrap().0
	}

	#[test]
	fn the_usual_buttons_are_logs_the_toggle_and_more() {
		let html = drawn(MobileSettings::default(), true);
		let bar = bar(&html);
		let places = [
			"panel-activity",
			"panel-switch panel-middle",
			"panel-more nav-more",
		]
		.map(|class| bar.find(&format!("class=\"{class}\"")).expect(class));
		assert!(places.is_sorted(), "{bar}");
		assert_eq!(bar.matches("panel-quick-space").count(), 2);
		assert!(!bar.contains("panel-wide"));
		assert_eq!(bar[places[2]..].matches("<rect").count(), 4);
	}

	#[test]
	fn each_button_is_where_it_was_chosen_to_be() {
		let month = Wide::Circle(Choice::Open(menu::Page::Month));
		let html = drawn(with([Wide::Add, Wide::Logs, month]), true);
		let bar = bar(&html);
		let places = ["panel-add", "panel-activity panel-middle", "panel-wide"]
			.map(|class| bar.find(&format!("class=\"{class}\"")).expect(class));
		assert!(places.is_sorted(), "{bar}");
		assert!(!bar.contains("panel-switch"));
		assert!(bar.contains("aria-label=\"Month\""));
		// Only what adds something waits for the calendar.
		let voice = Wide::Circle(Choice::Add(QuickAction::Voice));
		for (wide, disabled) in [(voice, 1), (month, 0), (Wide::Add, 1)] {
			let html = drawn(with([wide, Wide::Logs, Wide::Toggle]), false);
			let count = self::bar(&html).matches("disabled").count();
			assert_eq!(count, disabled, "{wide}");
		}
	}

	#[test]
	fn a_chosen_button_does_what_the_same_circle_does() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for wide in Wide::all() {
			let Wide::Circle(choice) = wide else { continue };
			// The desktop has the rest.
			if matches!(choice, Choice::Open(page) if !page.on_phone()) {
				continue;
			}
			let mut settings = MobileSettings::default();
			settings.edit(Edit::ChooseWide(Slot::Left, wide));
			// So that the label is only on the wide button.
			while let Some(place) = settings.place(choice) {
				settings.edit(Edit::Remove(place));
			}
			let handle = Handle::default();
			let mut dom = VirtualDom::new_with_props(harness, (settings, true, handle.clone()));
			let edits = dom.rebuild_to_vec().edits;
			let button = edits.iter().find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(text),
					id,
					..
				} if text == choice.label() => Some(*id),
				_ => None,
			});
			let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
			let event = dioxus::core::Event::new(Rc::new(data) as Rc<dyn Any>, true);
			dom.runtime().handle_event(
				"click",
				event,
				button.unwrap_or_else(|| panic!("{choice}")),
			);
			let (panels, navigation) = handle.get().unwrap();
			match choice {
				Choice::Add(action) => {
					assert!(*panels.show_create.peek(), "{choice}");
					assert_eq!(*panels.create_capture.peek(), action.capture());
				}
				Choice::Open(menu::Page::Timeline) => {
					assert!(*navigation.page.peek() == Page::Do);
				}
				Choice::Open(_) => {
					let opened = *navigation.page.peek() != Page::Do
						|| *panels.show_me.peek()
						|| *panels.show_more.peek()
						|| *panels.show_travel.peek()
						|| *panels.show_about.peek()
						|| panels.show_scratch.peek().is_some()
						|| panels.show_clock.peek().is_some();
					assert!(opened, "{choice}");
				}
			}
		}
	}

	/// `ZENOSYNE_BAR_PREVIEW=<dir>` saves the bar to look at in a browser.
	#[test]
	fn bottom_bar_preview() {
		let Ok(directory) = std::env::var("ZENOSYNE_BAR_PREVIEW") else {
			return;
		};
		let open = |page| Wide::Circle(Choice::Open(page));
		let add = |action| Wide::Circle(Choice::Add(action));
		for (name, wide) in [
			("usual", Wide::USUAL),
			("moved", [Wide::Toggle, Wide::Logs, Wide::Add]),
			(
				"pages",
				[
					open(menu::Page::MultiDay),
					open(menu::Page::Month),
					open(menu::Page::ScreenTime),
				],
			),
			(
				"mixed",
				[
					add(QuickAction::TimeBlock),
					open(menu::Page::Me),
					add(QuickAction::Voice),
				],
			),
		] {
			let html = drawn(with(wide), true);
			for theme in ["light", "dark"] {
				let page = format!(
					"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body>{html}</body></html>",
					crate::style::preview_css()
				);
				std::fs::write(format!("{directory}/bar-{name}-{theme}.html"), page).unwrap();
			}
		}
	}
}

//! The button in the middle of the footer, and the four circles that fan out
//! of it: press it, slide toward one and let go, or tap it and then tap one.
//! `quick_menu.js` follows the finger. Settings → Mobile preferences chooses
//! what each circle adds.
use super::*;
use crate::ai_input::{Capture, CaptureIcons};
use zenosyne_core::calendar::colors;
use zenosyne_core::footer;
use zenosyne_core::quick_menu::QuickAction;

/// The tab the creation sheet opens on, for an action that names one.
fn kind(action: QuickAction) -> Option<create::Kind> {
	match action {
		QuickAction::Event => Some(create::Kind::Event),
		QuickAction::TimeBlock => Some(create::Kind::Block),
		QuickAction::Habit => Some(create::Kind::Habit),
		_ => None,
	}
}

#[component]
pub(super) fn QuickMenu(disabled: bool) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Panels {
		mut show_create,
		mut create_capture,
		mut create_kind,
		mut create_started,
		..
	} = use_context::<Panels>();
	let actions = use_memo(move || config.read().mobile.quick_menu);
	use_effect(|| {
		let _ = document::eval(include_str!("../quick_menu.js"));
	});
	use_drop(|| {
		let _ = document::eval("window.__quickMenu?.abort();");
	});
	rsx! {
		div { class: "quick-menu",
			div { class: "quick-scrim" }
			div {
				id: "quick-actions",
				class: "quick-actions",
				role: "menu",
				aria_label: footer::QUICK_TIP,
				for (circle, action) in actions().into_iter().enumerate() {
					button {
						key: "{circle}",
						class: "quick-action",
						r#type: "button",
						role: "menuitem",
						aria_label: action.label(),
						onclick: move |_| {
							create_capture.set(action.capture());
							create_kind.set(kind(action));
							create_started.set(true);
							show_create.set(true);
						},
						{picture(action, &config.read().calendar)}
						span { class: "quick-name", {action.name()} }
					}
				}
				// Filled in by the script, while a finger slides.
				div { class: "quick-caption", aria_hidden: "true" }
			}
			button {
				class: "quick-toggle",
				r#type: "button",
				aria_label: footer::QUICK_TIP,
				aria_haspopup: "menu",
				aria_expanded: "false",
				aria_controls: "quick-actions",
				disabled,
				// A plus under four dots, fanned as the circles are over the button.
				svg {
					width: "30", height: "30", view_box: "0 0 24 24", fill: "currentColor",
					"aria-hidden": "true", "focusable": "false",
					path { fill: "none", stroke: "currentColor", stroke_width: "2.6", stroke_linecap: "round", d: "M12 10.5v10M7 15.5h10" }
					circle { cx: "1.9", cy: "11.3", r: "1.7" }
					circle { cx: "7.8", cy: "5.3", r: "1.7" }
					circle { cx: "16.2", cy: "5.3", r: "1.7" }
					circle { cx: "22.1", cy: "11.3", r: "1.7" }
				}
			}
		}
	}
}

/// The capture's own picture, or for a kind of item a disc in its color, as
/// on the launcher's shortcuts.
fn picture(action: QuickAction, settings: &CalendarSettings) -> Element {
	// The launcher shortcuts' glyphs, from Material Icons, and the habits tile's.
	let (color, glyph) = match action {
		QuickAction::Event => (
			colors::DEFAULT_EVENT,
			rsx! { path { fill: "currentColor", d: "M19,3h-1V1h-2v2H8V1H6v2H5C3.89,3 3.01,3.9 3.01,5L3,19c0,1.1 0.89,2 2,2h14c1.1,0 2,-0.9 2,-2V5C21,3.9 20.1,3 19,3zM19,19H5V8h14V19zM7,10h5v5H7z" } },
		),
		QuickAction::TimeBlock => (
			settings.time_block_color(),
			rsx! { path { fill: "currentColor", d: "M11.99,2C6.47,2 2,6.48 2,12s4.47,10 9.99,10C17.52,22 22,17.52 22,12S17.52,2 11.99,2zM12,20c-4.42,0 -8,-3.58 -8,-8s3.58,-8 8,-8 8,3.58 8,8 -3.58,8 -8,8zM12.5,7H11v6l5.25,3.15 0.75,-1.23 -4.5,-2.67z" } },
		),
		QuickAction::Habit => (
			settings.habit_color(),
			rsx! {
				for shape in zenosyne_core::more_menu::Item::Habits.picture() {
					path { fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", d: more::svg_path(*shape) }
				}
			},
		),
		QuickAction::Voice
		| QuickAction::Picture
		| QuickAction::Text
		| QuickAction::Upload
		| QuickAction::Manual => return Capture::colored_icon(action.capture()),
	};
	rsx! {
		svg {
			class: "quick-kind", view_box: "-6 -6 36 36",
			style: "background:{css_color(color)};color:{css_color(colors::on_color(color))};",
			"aria-hidden": "true", "focusable": "false",
			{glyph}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use dioxus::core::Mutation;
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, cell::Cell, rc::Rc};
	use zenosyne_core::config::Config;

	type Handle = Rc<Cell<Option<Panels>>>;

	fn menu((chosen, handle): ([QuickAction; 4], Handle)) -> Element {
		let config = use_signal(move || {
			let mut config = Config::default();
			config.mobile.quick_menu = chosen;
			config
		});
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let panels = navigation::use_panels();
		use_context_provider(|| panels);
		handle.set(Some(panels));
		rsx! { QuickMenu { disabled: false } }
	}

	#[test]
	fn the_circles_show_the_chosen_actions_in_order() {
		let chosen = [
			QuickAction::Habit,
			QuickAction::Manual,
			QuickAction::TimeBlock,
			QuickAction::Voice,
		];
		let mut dom = VirtualDom::new_with_props(menu, (chosen, Handle::default()));
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches("role=\"menuitem\"").count(), 4, "{html}");
		let places: Vec<_> = chosen
			.iter()
			.map(|action| {
				let label = format!("aria-label=\"{}\"", action.label());
				html.find(&label).unwrap_or_else(|| panic!("{label}"))
			})
			.collect();
		assert!(places.is_sorted(), "{html}");
		// The button opens the menu, and says so.
		let toggle = html.split_once("class=\"quick-toggle\"").unwrap().1;
		assert!(toggle.contains("aria-label=\"Quick add\""), "{toggle}");
		assert!(toggle.contains("aria-expanded=\"false\""), "{toggle}");
	}

	#[test]
	fn each_circle_opens_the_sheet_its_way() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for action in QuickAction::ALL {
			let handle = Handle::default();
			let mut dom = VirtualDom::new_with_props(menu, ([action; 4], handle.clone()));
			let buttons: Vec<_> = dom
				.rebuild_to_vec()
				.edits
				.iter()
				.filter_map(|edit| match edit {
					Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
					_ => None,
				})
				.collect();
			assert_eq!(buttons.len(), 4, "only the circles act by themselves");
			let event = dioxus::core::Event::new(
				Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default()))
					as Rc<dyn Any>,
				true,
			);
			dom.runtime().handle_event("click", event, buttons[0]);
			let panels = handle.get().unwrap();
			assert!(*panels.show_create.peek(), "{action}");
			assert!(*panels.create_started.peek(), "{action}");
			assert_eq!(*panels.create_capture.peek(), action.capture());
			assert_eq!(*panels.create_kind.peek(), kind(action));
		}
	}
}

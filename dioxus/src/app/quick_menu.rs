//! The button in the middle of the footer, and the two rings of circles that
//! fan out of it: press it, slide toward one and let go, or tap it and then tap
//! one. The inner ring adds something, as Settings → Mobile preferences
//! chooses, and the outer one opens a page. `quick_menu.js` follows the finger.
use super::*;
use crate::ai_input::{Capture, CaptureIcons};
use zenosyne_core::calendar::colors;
use zenosyne_core::footer;
use zenosyne_core::motion::icon::Icon as Moves;
use zenosyne_core::quick_menu::{self as menu, QuickAction, Spot};

/// The tab the creation sheet opens on, for an action that names one.
fn kind(action: QuickAction) -> Option<create::Kind> {
	match action {
		QuickAction::Event => Some(create::Kind::Event),
		QuickAction::TimeBlock => Some(create::Kind::Block),
		QuickAction::Habit => Some(create::Kind::Habit),
		_ => None,
	}
}

fn opened(page: menu::Page) -> Page {
	match page {
		menu::Page::Habits => Page::Habits,
		menu::Page::Food => Page::Food,
		menu::Page::ScreenTime => Page::ScreenTime,
		menu::Page::Fitness => Page::Fitness,
	}
}

/// Where a circle is, for the stylesheet.
fn place(Spot { reach, x, y }: Spot) -> String {
	format!("--reach:{reach}px;--x:{x:.4};--y:{y:.4};")
}

/// `can_create` is whether anything can be added yet. Pages open before that.
#[component]
pub(super) fn QuickMenu(can_create: bool) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Panels {
		mut show_create,
		mut create_capture,
		mut create_kind,
		mut create_started,
		mut show_clock,
		..
	} = use_context::<Panels>();
	let navigation = use_context::<Navigation>();
	let page = navigation.page;
	let mut plan_menu_open = navigation.plan_menu_open;
	let spots = menu::spots();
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
						style: place(spots[circle]),
						r#type: "button",
						role: "menuitem",
						aria_label: action.label(),
						disabled: !can_create,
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
				for (circle, target) in menu::Page::ALL.into_iter().enumerate() {
					button {
						key: "{target.name()}",
						class: "quick-action quick-page",
						style: place(spots[menu::RING + circle]),
						r#type: "button",
						role: "menuitem",
						aria_label: target.label(),
						aria_current: (page() == opened(target)).then_some("page"),
						onclick: move |_| {
							show_clock.set(false);
							plan_menu_open.set(false);
							navigation.select_page(opened(target));
						},
						{more::moving_icon(
							"quick-picture",
							target.item().slug(),
							target.picture()(false),
							Some(Moves::Page(target)),
						)}
						span { class: "quick-name", {target.name()} }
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
	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, cell::Cell, rc::Rc};
	use zenosyne_core::config::Config;
	use zenosyne_core::quick_menu::MobileSettings;

	type Handle = Rc<Cell<Option<(Panels, Navigation)>>>;

	fn harness((chosen, can_create, handle): ([QuickAction; 4], bool, Handle)) -> Element {
		let config = use_signal(move || {
			let mut config = Config::default();
			config.mobile.quick_menu = chosen;
			config
		});
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let panels = navigation::use_panels();
		use_context_provider(|| panels);
		let navigation = navigation::use_navigation(config);
		use_context_provider(|| navigation);
		handle.set(Some((panels, navigation)));
		rsx! { QuickMenu { can_create } }
	}

	/// Clicks the circle that says `label`, as a slide, a tap and a key all do.
	fn click(dom: &mut VirtualDom, label: &str) {
		let edits = dom.rebuild_to_vec().edits;
		let listeners = edits.iter().filter(
			|edit| matches!(edit, Mutation::NewEventListener { name, .. } if name == "click"),
		);
		assert_eq!(listeners.count(), 8, "only the circles act by themselves");
		let button = edits.iter().find_map(|edit| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(text),
				id,
				..
			} if text == label => Some(*id),
			_ => None,
		});
		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, button.unwrap());
	}

	#[test]
	fn the_circles_show_the_chosen_actions_in_order() {
		let chosen = [
			QuickAction::Habit,
			QuickAction::Manual,
			QuickAction::TimeBlock,
			QuickAction::Voice,
		];
		let mut dom = VirtualDom::new_with_props(harness, (chosen, true, Handle::default()));
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches("role=\"menuitem\"").count(), 8, "{html}");
		let places: Vec<_> = chosen
			.iter()
			.map(|action| action.label())
			.chain(menu::Page::ALL.iter().map(|page| page.label()))
			.map(|label| {
				let label = format!("aria-label=\"{label}\"");
				html.find(&label).unwrap_or_else(|| panic!("{label}"))
			})
			.collect();
		assert!(places.is_sorted(), "{html}");
		// The button opens the menu, and says so.
		let toggle = html.split_once("class=\"quick-toggle\"").unwrap().1;
		assert!(toggle.contains("aria-label=\"Quick menu\""), "{toggle}");
		assert!(toggle.contains("aria-expanded=\"false\""), "{toggle}");
	}

	#[test]
	fn each_inner_circle_opens_the_sheet_its_way() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for action in QuickAction::ALL {
			let handle = Handle::default();
			let mut settings = MobileSettings::default();
			settings.set_quick_action(0, action);
			let props = (settings.quick_menu, true, handle.clone());
			let mut dom = VirtualDom::new_with_props(harness, props);
			click(&mut dom, action.label());
			let (panels, navigation) = handle.get().unwrap();
			assert!(*panels.show_create.peek(), "{action}");
			assert!(*panels.create_started.peek(), "{action}");
			assert_eq!(*panels.create_capture.peek(), action.capture());
			assert_eq!(*panels.create_kind.peek(), kind(action));
			assert!(*navigation.page.peek() == Page::Do, "{action}");
		}
	}

	#[test]
	fn each_outer_circle_opens_its_page_even_before_the_calendar_has_loaded() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for target in menu::Page::ALL {
			let handle = Handle::default();
			let chosen = MobileSettings::default().quick_menu;
			let mut dom = VirtualDom::new_with_props(harness, (chosen, false, handle.clone()));
			click(&mut dom, target.label());
			let (panels, navigation) = handle.get().unwrap();
			assert!(*navigation.page.peek() == opened(target), "{target:?}");
			assert!(!*panels.show_create.peek(), "{target:?}");
			let html = dioxus_ssr::render(&dom);
			// Nothing can be added yet, and every page can be opened.
			assert_eq!(html.matches("disabled").count(), menu::RING, "{html}");
		}
	}

	#[test]
	fn every_layer_of_a_pages_picture_has_a_color() {
		let handle = Handle::default();
		let chosen = MobileSettings::default().quick_menu;
		let mut dom = VirtualDom::new_with_props(harness, (chosen, true, handle));
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let css = crate::style::preview_css();
		for page in menu::Page::ALL {
			for index in 0..page.picture()(false).len() {
				let color = format!("--footer-{}-{index}", page.item().slug());
				assert!(html.contains(&format!("var({color})")), "{color}");
				assert!(css.contains(&format!("{color}:")), "{color}");
			}
		}
		// `ZENOSYNE_QUICK_PREVIEW=<dir>` saves the open menu to look at.
		if let Ok(directory) = std::env::var("ZENOSYNE_QUICK_PREVIEW") {
			let open = html.replacen("class=\"quick-menu\"", "class=\"quick-menu\" data-open", 1);
			for theme in ["light", "dark"] {
				let page = format!(
					"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{css}</style><body><div class=\"app\"><div style=\"flex:1\"></div><footer class=\"panel-footer\"><button class=\"panel-activity\"><span>Logs</span></button><span class=\"panel-quick-space\"></span><button class=\"panel-add\"><span>Add</span></button></footer>{open}</div></body></html>"
				);
				let path = std::path::Path::new(&directory).join(format!("quick-{theme}.html"));
				std::fs::write(path, page).unwrap();
			}
		}
	}
}

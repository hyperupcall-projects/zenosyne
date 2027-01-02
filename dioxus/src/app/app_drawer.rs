//! The app drawers, which spring up over the page: every app, or only those that
//! nothing in the footer opens, under their pictures. What is typed narrows them
//! down, and Enter opens the first.
use super::*;
use crate::back::Back;
use zenosyne_core::app_drawer::{self as drawer, Device, Drawer};
use zenosyne_core::quick_menu::Choice;

/// How many apps are beside each other on most phones.
const COLUMNS: usize = 4;

#[component]
pub(super) fn AppDrawer() -> Element {
	let Panels { show_drawer, .. } = use_context::<Panels>();
	rsx! {
		// Keyed, so that each opens with nothing typed.
		for drawer in show_drawer() {
			Open { key: "{drawer.title()}", drawer }
		}
	}
}

#[component]
fn Open(drawer: Drawer) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Panels {
		mut show_drawer, ..
	} = use_context::<Panels>();
	let choose = quick_menu::use_choose();
	let is_current = quick_menu::use_is_current();
	let mut query = use_signal(String::new);
	let apps = use_memo(move || drawer.apps(&config.read().mobile, Device::Phone));
	let found = use_memo(move || drawer::search(&apps.read(), &query.read()));
	let config = config.read();
	// As tall as with every app in it, so that typing does not make it jump.
	let (_, tall) = drawer::TILE;
	let room = apps.read().len().div_ceil(COLUMNS) as f32 * tall;
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |_| show_drawer.set(None),
			Back { undo: move |()| show_drawer.set(None) }
			div {
				class: "modal", role: "dialog", aria_modal: "true", aria_label: drawer.title(),
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						show_drawer.set(None);
					}
				},
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(drawer.page())} {drawer.title()} }
					button {
						class: "modal-close", r#type: "button", title: "Close", aria_label: "Close",
						onclick: move |_| show_drawer.set(None),
						"×"
					}
				}
				if !apps.read().is_empty() {
					form {
						class: "app-search", role: "search",
						onsubmit: move |event| {
							event.prevent_default();
							let first = found.peek().first().copied();
							if let Some(page) = first.filter(|_| !query.peek().trim().is_empty()) {
								choose.call(Choice::Open(page));
							}
						},
						input {
							class: "client-input", r#type: "search",
							enterkeyhint: "go", autocomplete: "off",
							placeholder: drawer::SEARCH, aria_label: drawer::SEARCH,
							value: "{query}",
							oninput: move |event| query.set(event.value()),
						}
					}
				}
				div { class: "modal-body",
					div { class: "app-grid", style: "min-height:{room}px",
						for page in found.read().iter().copied() {
							button {
								key: "{page.slug()}", class: "app-tile", r#type: "button",
								aria_current: is_current(Choice::Open(page)).then_some("page"),
								onclick: move |_| choose.call(Choice::Open(page)),
								{quick_menu::picture(Choice::Open(page), &config.calendar)}
								span { class: "app-name", {page.label()} }
							}
						}
						if found.read().is_empty() {
							p { class: "app-none", role: "status", {drawer.empty(&query.read())} }
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use dioxus::core::{ElementId, Mutation, Mutations};
	use dioxus::html::{
		PlatformEventData, SerializedFormData, SerializedHtmlEventConverter, SerializedMouseData,
		set_event_converter,
	};
	use std::{any::Any, cell::Cell, rc::Rc};
	use zenosyne_core::config::Config;
	use zenosyne_core::quick_menu::Page as Place;

	#[derive(Clone)]
	struct Setup {
		drawer: Drawer,
		config: Config,
		steps: crate::back::Steps,
		handle: Rc<Cell<Option<(Panels, Navigation)>>>,
	}

	impl Setup {
		fn new(drawer: Drawer) -> Self {
			Self {
				drawer,
				config: Config::default(),
				steps: Default::default(),
				handle: Default::default(),
			}
		}

		fn shown(&self) -> Option<Drawer> {
			*self.handle.get().unwrap().0.show_drawer.peek()
		}
	}

	fn page(setup: Setup) -> Element {
		use_context_provider(|| setup.steps.clone());
		let config = use_signal(|| setup.config.clone());
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let mut panels = navigation::use_panels();
		use_context_provider(|| panels);
		let navigation = navigation::use_navigation(config);
		use_context_provider(|| navigation);
		use_hook(|| panels.show_drawer.set(Some(setup.drawer)));
		setup.handle.set(Some((panels, navigation)));
		rsx! { AppDrawer {} }
	}

	fn open(setup: &Setup) -> (VirtualDom, Mutations) {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(page, setup.clone());
		let edits = dom.rebuild_to_vec();
		(dom, edits)
	}

	/// What listens for `event`, in the order it is drawn.
	fn listening(edits: &Mutations, event: &str) -> Vec<ElementId> {
		let listeners = edits.edits.iter().filter_map(|edit| match edit {
			Mutation::NewEventListener { name, id } if name == event => Some(*id),
			_ => None,
		});
		listeners.collect()
	}

	fn send(dom: &mut VirtualDom, name: &str, data: PlatformEventData, id: ElementId) {
		let event = dioxus::core::Event::new(Rc::new(data) as Rc<dyn Any>, true);
		dom.runtime().handle_event(name, event, id);
		dom.render_immediate_to_vec();
	}

	fn form(text: &str) -> PlatformEventData {
		PlatformEventData::new(Box::new(SerializedFormData::new(text.into(), Vec::new())))
	}

	/// The names of the apps in it, in order.
	fn names(dom: &VirtualDom) -> Vec<String> {
		let html = dioxus_ssr::render(dom);
		let names = html.split("class=\"app-name\">").skip(1);
		names
			.map(|rest| rest.split_once('<').unwrap().0.to_owned())
			.collect()
	}

	#[test]
	fn each_drawer_shows_its_apps_under_its_title() {
		for drawer in Drawer::BOTH {
			let (dom, _) = open(&Setup::new(drawer));
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(&format!("{}</h2>", drawer.title())), "{html}");
			let apps = drawer.apps(&Config::default().mobile, Device::Phone);
			let labels: Vec<_> = apps.iter().map(|page| page.label()).collect();
			assert_eq!(names(&dom), labels);
		}
	}

	#[test]
	fn typing_narrows_it_down_and_enter_opens_the_first() {
		let setup = Setup::new(Drawer::All);
		let (mut dom, edits) = open(&setup);
		let (field, search) = (
			listening(&edits, "input")[0],
			listening(&edits, "submit")[0],
		);
		send(&mut dom, "submit", form(""), search);
		assert_eq!(setup.shown(), Some(Drawer::All), "nothing was typed");
		send(&mut dom, "input", form("zzz"), field);
		assert!(names(&dom).is_empty());
		assert!(dioxus_ssr::render(&dom).contains(drawer::NOTHING_FOUND));
		send(&mut dom, "submit", form(""), search);
		assert_eq!(setup.shown(), Some(Drawer::All), "there is nothing to open");
		send(&mut dom, "input", form("habi"), field);
		assert_eq!(names(&dom), ["Habits"]);
		send(&mut dom, "submit", form(""), search);
		assert_eq!(setup.shown(), None);
		let (_, navigation) = setup.handle.get().unwrap();
		assert!(*navigation.page.peek() == Page::Habits);
	}

	#[test]
	fn pressing_an_app_opens_it_and_closes_the_drawer() {
		let setup = Setup::new(Drawer::Unplaced);
		let (mut dom, edits) = open(&setup);
		let apps = names(&dom);
		let clicks = listening(&edits, "click");
		let travel = apps.iter().position(|name| name == "Travel").unwrap();
		let press = PlatformEventData::new(Box::<SerializedMouseData>::default());
		let tiles = &clicks[clicks.len() - apps.len()..];
		send(&mut dom, "click", press, tiles[travel]);
		let (panels, _) = setup.handle.get().unwrap();
		assert!(*panels.show_travel.peek());
		assert_eq!(setup.shown(), None);
	}

	#[test]
	fn back_closes_it() {
		let setup = Setup::new(Drawer::All);
		let (mut dom, _) = open(&setup);
		dom.render_immediate_to_vec();
		assert!(!setup.steps.is_empty());
		dom.in_runtime(|| setup.steps.press());
		dom.render_immediate_to_vec();
		assert_eq!(setup.shown(), None);
		assert!(setup.steps.is_empty());
	}

	/// With a button for everything there is nothing to search.
	#[test]
	fn an_empty_drawer_says_that_every_app_has_a_button() {
		let mut setup = Setup::new(Drawer::Unplaced);
		let everything: Vec<_> = Place::ALL.into_iter().map(Choice::Open).collect();
		// More than could be put there by hand, to have them all.
		let mut kept = serde_json::to_value(&setup.config.mobile).unwrap();
		let rungs = |choices: &[Choice]| {
			let rungs: Vec<_> = choices.chunks(4).collect();
			serde_json::to_value(rungs).unwrap()
		};
		kept["quick_menu"] = rungs(&everything[..12]);
		kept["quick_menu_right"] = rungs(&everything[12..24]);
		let boxes: Vec<_> = everything[24..].chunks(6).collect();
		let boxes = [boxes[0], boxes[1], &[]];
		kept["hold_menus"] = serde_json::to_value(boxes).unwrap();
		setup.config.mobile = serde_json::from_value(kept).unwrap();
		let (dom, _) = open(&setup);
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains(Drawer::Unplaced.empty("")), "{html}");
		assert!(!html.contains("type=\"search\""), "{html}");
	}

	/// `ZENOSYNE_DRAWER_PREVIEW=<dir>` saves the drawers to look at in a browser.
	#[test]
	fn app_drawer_preview() {
		let Ok(directory) = std::env::var("ZENOSYNE_DRAWER_PREVIEW") else {
			return;
		};
		let css = crate::style::preview_css();
		for (name, drawer, typed) in [
			("all", Drawer::All, ""),
			("other", Drawer::Unplaced, ""),
			("found", Drawer::All, "note"),
			("none", Drawer::All, "zzz"),
		] {
			let (mut dom, edits) = open(&Setup::new(drawer));
			if !typed.is_empty() {
				let field = listening(&edits, "input")[0];
				send(&mut dom, "input", form(typed), field);
			}
			let html = dioxus_ssr::render(&dom);
			for theme in ["light", "dark"] {
				let page = format!(
					"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{css}</style><body>{html}</body></html>"
				);
				let file = format!("phone-drawer-{name}-{theme}.html");
				std::fs::write(std::path::Path::new(&directory).join(file), page).unwrap();
			}
		}
	}
}

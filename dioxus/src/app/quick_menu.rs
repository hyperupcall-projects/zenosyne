//! The two buttons in the footer that each fan out rungs of circles: press one,
//! slide toward a circle and let go, or tap it and then tap one. A circle adds
//! something or opens a page or a view of the calendar, as Settings → Mobile
//! preferences chooses. `quick_menu.js` follows the finger.
use super::*;
use crate::ai_input::{Capture, CaptureIcons};
use crate::fan::{Circle, fan};
use zenosyne_core::calendar::colors;
use zenosyne_core::quick_menu::{self as menu, Choice, QuickAction, Side};
use zenosyne_core::timekeeping::Tab as ClockTab;

/// The tab the creation sheet opens on, for an action that names one.
fn kind(action: QuickAction) -> Option<create::Kind> {
	match action {
		QuickAction::Event => Some(create::Kind::Event),
		QuickAction::TimeBlock => Some(create::Kind::Block),
		QuickAction::Habit => Some(create::Kind::Habit),
		_ => None,
	}
}

/// What opens for a circle.
#[derive(Clone, Copy, PartialEq)]
enum Opens {
	Page(Page),
	Plan(PlanView),
	Clock,
	/// The sheet over the page in view.
	Me,
}

fn opened(page: menu::Page) -> Opens {
	match page {
		menu::Page::MultiDay => Opens::Plan(PlanView::MultiDay),
		menu::Page::Month => Opens::Plan(PlanView::Month),
		menu::Page::Agenda => Opens::Plan(PlanView::Schedule),
		menu::Page::Life => Opens::Page(Page::Life),
		menu::Page::Timer => Opens::Clock,
		menu::Page::Notes => Opens::Page(Page::Notes),
		menu::Page::People => Opens::Page(Page::People),
		menu::Page::Me => Opens::Me,
		menu::Page::Habits => Opens::Page(Page::Habits),
		menu::Page::Food => Opens::Page(Page::Food),
		menu::Page::ScreenTime => Opens::Page(Page::ScreenTime),
		menu::Page::Fitness => Opens::Page(Page::Fitness),
	}
}

/// Does what a circle says, from anywhere in the app.
pub(super) fn use_choose() -> Callback<Choice> {
	let Panels {
		mut show_create,
		mut create_capture,
		mut create_kind,
		mut create_started,
		mut show_clock,
		mut show_me,
		..
	} = use_context::<Panels>();
	let clock = timekeeping::use_tab();
	let navigation = use_context::<Navigation>();
	let mut plan_menu_open = navigation.plan_menu_open;
	use_callback(move |choice| match choice {
		Choice::Add(action) => {
			create_capture.set(action.capture());
			create_kind.set(kind(action));
			create_started.set(true);
			show_create.set(true);
		}
		Choice::Open(page) => {
			show_clock.set(None);
			plan_menu_open.set(false);
			match opened(page) {
				Opens::Page(page) => navigation.select_page(page),
				Opens::Plan(view) => navigation.select_plan(view),
				Opens::Clock => {
					if let Some(mut tab) = clock {
						tab.set(ClockTab::Timer);
					}
					show_clock.set(Some(timekeeping::View::Full));
				}
				Opens::Me => show_me.set(true),
			}
		}
	})
}

/// Whether what a circle or a wide button opens is the page on show.
pub(super) fn use_is_current() -> impl Fn(Choice) -> bool + Copy {
	let Navigation {
		page, plan_view, ..
	} = use_context::<Navigation>();
	move |choice| match choice {
		Choice::Add(_) => false,
		Choice::Open(target) => match opened(target) {
			Opens::Page(target) => page() == target,
			Opens::Plan(view) => page() == Page::Plan && plan_view() == view,
			Opens::Clock | Opens::Me => false,
		},
	}
}

/// Both buttons with their circles, over the footer. `can_create` is whether
/// anything can be added yet. Everything else opens before that.
#[component]
pub(super) fn QuickMenus(can_create: bool) -> Element {
	#[cfg(target_os = "android")]
	{
		use dioxus::mobile::wry::WebViewExtAndroid;

		let webview = dioxus::mobile::window().webview.handle();
		use_future(move || async move {
			// Touch normally activates the WebView on release. Use the native
			// view's feedback on opening, including on the first touch.
			let mut eval = document::eval(concat!(
				"const quickNavHaptic = () => dioxus.send(null);\n",
				include_str!("../quick_menu.js"),
				"\nawait new Promise(resolve => signal.addEventListener('abort', resolve));",
			));
			while eval.recv::<()>().await.is_ok() {
				webview.exec(|env, _, view| {
					// android.view.HapticFeedbackConstants.CONTEXT_CLICK (API 23).
					const CONTEXT_CLICK: i32 = 6;
					let _ = env.call_method(
						view,
						"performHapticFeedback",
						"(I)Z",
						&[CONTEXT_CLICK.into()],
					);
				});
			}
		});
	}
	#[cfg(not(target_os = "android"))]
	use_effect(|| {
		let _ = document::eval(include_str!("../quick_menu.js"));
	});
	use_drop(|| {
		let _ = document::eval("window.__quickMenu?.abort();");
	});
	rsx! {
		for side in Side::ALL {
			QuickMenu { key: "{side.slug()}", side, can_create }
		}
	}
}

#[component]
fn QuickMenu(side: Side, can_create: bool) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let choose = use_choose();
	let is_current = use_is_current();
	let chosen = use_memo(move || config.read().mobile.fan(side).clone());
	let chosen = chosen.read();
	let circles = chosen.choices().map(|choice| {
		let picture = picture(choice, &config.read().calendar);
		Circle {
			disabled: matches!(choice, Choice::Add(_)) && !can_create,
			current: is_current(choice),
			..Circle::new(choice.name(), choice.label(), picture, move || {
				choose.call(choice);
			})
		}
	});
	let (id, class) = match side {
		Side::Left => ("quick-actions-left", "quick-left"),
		Side::Right => ("quick-actions-right", "quick-right"),
	};
	fan(
		id,
		side.label(),
		(class, ""),
		&menu::spots(side, &chosen.counts()),
		circles.collect(),
		button_picture(side),
	)
}

/// The picture on the button itself.
pub(super) fn button_picture(side: Side) -> Element {
	let menu::ButtonPicture {
		lines,
		width,
		dots,
		radius,
	} = side.picture();
	rsx! {
		svg {
			width: "30", height: "30", view_box: "0 0 24 24", fill: "currentColor",
			"aria-hidden": "true", "focusable": "false",
			for shape in lines {
				path {
					fill: "none", stroke: "currentColor", stroke_width: "{width}",
					stroke_linecap: "round", stroke_linejoin: "round",
					d: more::svg_path(*shape),
				}
			}
			for (x, y) in dots {
				circle { cx: *x, cy: *y, r: radius }
			}
		}
	}
}

/// What a circle that does this shows.
pub(super) fn picture(choice: Choice, settings: &CalendarSettings) -> Element {
	match choice {
		Choice::Add(action) => action_picture(action, settings),
		Choice::Open(page) => more::moving_icon(
			"quick-picture",
			page.slug(),
			page.picture()(false),
			Some(page.moves()),
		),
	}
}

/// The capture's own picture, or for a kind of item a disc in its color, as
/// on the launcher's shortcuts.
fn action_picture(action: QuickAction, settings: &CalendarSettings) -> Element {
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
	use zenosyne_core::quick_menu::{Edit, MobileSettings, Place};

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
		rsx! { QuickMenus { can_create } }
	}

	/// The usual circles, with `choice` on the first of them.
	fn starting_with(choice: Choice) -> MobileSettings {
		let mut settings = MobileSettings::default();
		let first = Place {
			side: Side::Left,
			rung: 0,
			circle: 0,
		};
		settings.edit(Edit::Choose(first, choice));
		settings
	}

	/// Clicks the circle that says `label`, as a slide, a tap and a key all do.
	fn click(dom: &mut VirtualDom, label: &str) {
		let edits = dom.rebuild_to_vec().edits;
		let listeners = edits.iter().filter(
			|edit| matches!(edit, Mutation::NewEventListener { name, .. } if name == "click"),
		);
		let usual = MobileSettings::default();
		let circles = usual.left.choices().chain(usual.right.choices()).count();
		assert_eq!(listeners.count(), circles, "only the circles act");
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
	fn each_button_shows_its_chosen_circles_in_order() {
		let mut settings = starting_with(Choice::Add(QuickAction::Habit));
		settings.edit(Edit::Add(Side::Left, 2));
		let props = (settings.clone(), true, Handle::default());
		let mut dom = VirtualDom::new_with_props(harness, props);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let (left, right) = html.split_once("quick-menu quick-right").unwrap();
		for (side, html) in [(Side::Left, left), (Side::Right, right)] {
			let fan = settings.fan(side);
			assert_eq!(
				html.matches("role=\"menuitem\"").count(),
				fan.choices().count(),
				"{html}"
			);
			let places: Vec<_> = fan
				.choices()
				.map(|choice| {
					let label = format!("aria-label=\"{choice}\"");
					html.find(&label).unwrap_or_else(|| panic!("{label}"))
				})
				.collect();
			assert!(places.is_sorted(), "{html}");
			// The button opens the menu, and says so.
			let toggle = html.split_once("class=\"quick-toggle").unwrap().1;
			let label = format!("aria-label=\"{}\"", side.label());
			assert!(toggle.contains(&label), "{toggle}");
			assert!(toggle.contains("aria-expanded=\"false\""), "{toggle}");
		}
	}

	#[test]
	fn each_circle_that_adds_something_opens_the_sheet_its_way() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for action in QuickAction::ALL {
			let handle = Handle::default();
			let props = (starting_with(Choice::Add(action)), true, handle.clone());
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
	fn each_circle_that_goes_somewhere_does_even_before_the_calendar_has_loaded() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		for target in menu::Page::ALL {
			let handle = Handle::default();
			let props = (MobileSettings::default(), false, handle.clone());
			let mut dom = VirtualDom::new_with_props(harness, props);
			click(&mut dom, target.label());
			let (panels, navigation) = handle.get().unwrap();
			let shown = (*navigation.page.peek(), panels.show_clock.peek().is_some());
			let expected = match opened(target) {
				Opens::Page(page) => (page, false),
				Opens::Plan(view) => {
					assert!(*navigation.plan_view.peek() == view, "{target:?}");
					(Page::Plan, false)
				}
				Opens::Clock => (Page::Do, true),
				Opens::Me => (Page::Do, false),
			};
			assert!(shown == expected, "{target:?}");
			let me = opened(target) == Opens::Me;
			assert_eq!(*panels.show_me.peek(), me, "{target:?}");
			assert!(!*panels.show_create.peek(), "{target:?}");
			let html = dioxus_ssr::render(&dom);
			// Nothing can be added yet, and everything else can be opened.
			assert_eq!(html.matches("disabled").count(), 4, "{html}");
		}
	}

	#[test]
	fn every_layer_of_a_pages_picture_has_a_color() {
		let props = (MobileSettings::default(), true, Handle::default());
		let mut dom = VirtualDom::new_with_props(harness, props);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let css = crate::style::preview_css();
		for page in menu::Page::ALL {
			for index in 0..page.picture()(false).len() {
				let color = format!("--footer-{}-{index}", page.slug());
				assert!(html.contains(&format!("var({color})")), "{color}");
				assert!(css.contains(&format!("{color}:")), "{color}");
			}
		}
		// `ZENOSYNE_QUICK_PREVIEW=<dir>` saves the footer and its menus to look at.
		if let Ok(directory) = std::env::var("ZENOSYNE_QUICK_PREVIEW") {
			fn footer((menus, page): (String, Page)) -> Element {
				let config = use_signal(Config::default);
				let panels = navigation::use_panels();
				use_context_provider(|| panels);
				let mut navigation = navigation::use_navigation(config);
				use_hook(|| navigation.page.set(page));
				use_context_provider(|| navigation);
				rsx! {
					div { class: "app",
						div { style: "flex:1" }
						footer { class: "panel-footer",
							button { class: "panel-activity",
								{more::layered_icon("panel-footer-icon", "logs", zenosyne_core::footer::logs(false))}
								span { "Logs" }
							}
							span { class: "panel-quick-space" }
							navigation::AgendaTasks { class: "panel-switch" }
							span { class: "panel-quick-space" }
							button { class: "panel-add",
								{calendar_view::footer_picture("manual", zenosyne_core::footer::MANUAL)}
								span { "Add" }
							}
						}
						div { style: "display:contents", dangerous_inner_html: menus }
					}
				}
			}
			for (theme, page) in [("light", Page::Do), ("dark", Page::Life)] {
				let mut dom = VirtualDom::new_with_props(footer, (html.clone(), page));
				dom.rebuild_in_place();
				let body = dioxus_ssr::render(&dom);
				let page = format!(
					"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{css}</style><body>{body}</body></html>"
				);
				let path = std::path::Path::new(&directory).join(format!("quick-{theme}.html"));
				std::fs::write(path, page).unwrap();
			}
		}
	}
}

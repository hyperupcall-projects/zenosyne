//! Verify the reactive boundary with real navigation and log consumers.
use super::*;
use std::{cell::Cell, rc::Rc};
use zenosyne_core::config::Config;

#[derive(Clone, Default)]
struct Harness {
	root_renders: Rc<Cell<usize>>,
	calendar_renders: Rc<Cell<usize>>,
	navigation: Rc<Cell<Option<Navigation>>>,
	sync: Rc<Cell<Option<SyncState>>>,
}

fn harness(props: Harness) -> Element {
	props.root_renders.set(props.root_renders.get() + 1);
	let config = use_signal(Config::default);
	let revision = use_signal(|| 0);
	use_context_provider(|| Session { config, revision });
	let navigation = navigation::use_navigation(config);
	use_context_provider(|| navigation);
	let panels = navigation::use_panels();
	use_context_provider(|| panels);
	let mut show_log = panels.show_log;
	use_hook(move || show_log.set(true));
	let sync = polling::use_sync_state();
	use_context_provider(|| sync);
	props.navigation.set(Some(navigation));
	props.sync.set(Some(sync));
	use_context_provider(|| props.calendar_renders);
	rsx! { navigation::Topbar {} CalendarProbe {} sheets::LogSheet {} }
}

#[component]
fn CalendarProbe() -> Element {
	let renders = use_context::<Rc<Cell<usize>>>();
	renders.set(renders.get() + 1);
	let Navigation { current_day, .. } = use_context::<Navigation>();
	rsx! { p { "Calendar: {current_day}" } }
}

#[test]
fn sync_logs_update_without_rendering_the_root_or_calendar() {
	let handles = Harness::default();
	let mut dom = VirtualDom::new_with_props(harness, handles.clone());
	dom.rebuild_in_place();
	let root_before = handles.root_renders.get();
	let calendar_before = handles.calendar_renders.get();
	assert!(dioxus_ssr::render(&dom).contains("Nothing has been logged yet."));
	let mut log = handles.sync.get().unwrap().google_log;
	dom.in_runtime(|| {
		log.set(vec![calendar::operations::LogEntry {
			sequence: 1,
			at: chrono::Local::now(),
			text: "Saved without redrawing calendar".into(),
			failed: false,
		}])
	});
	dom.render_immediate_to_vec();
	assert!(dioxus_ssr::render(&dom).contains("Saved without redrawing calendar"));
	assert_eq!(handles.root_renders.get(), root_before);
	assert_eq!(handles.calendar_renders.get(), calendar_before);

	let mut current_day = handles.navigation.get().unwrap().current_day;
	dom.in_runtime(|| current_day.set(current_day().succ_opt().unwrap()));
	dom.render_immediate_to_vec();
	assert_eq!(handles.root_renders.get(), root_before);
	assert_eq!(handles.calendar_renders.get(), calendar_before + 1);
}

#[test]
fn topbar_orders_the_icons_and_opens_clock_life_and_settings() {
	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::any::Any;

	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let _runtime = runtime.enter();

	fn navigation_only(handle: Rc<Cell<Option<(Navigation, Panels)>>>) -> Element {
		let config = use_signal(Config::default);
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let habit_names = use_signal(|| {
			let mut library = zenosyne_core::habits::Library::default();
			library
				.habits
				.push(zenosyne_core::habits::Habit::new("h", "Stretch daily"));
			library
		});
		use_context_provider(|| habits::EventNames(habit_names));
		use_context_provider(|| crate::metrics::Numbers(Signal::default()));
		let navigation = navigation::use_navigation(config);
		let page = navigation.page;
		use_hook(move || navigation.select_page(Page::Tasks));
		use_context_provider(|| navigation);
		let panels = navigation::use_panels();
		use_context_provider(|| panels);
		alarms::use_shared();
		timekeeping::provide();
		handle.set(Some((navigation, panels)));
		rsx! {
			navigation::Topbar {}
			if page() == Page::Life {
				calendar_view::PageContent {}
			}
		}
	}

	fn switch_icons(html: &str) -> &str {
		html.split_once("class=\"nav-agenda-tasks-main\"")
			.unwrap()
			.1
			.split_once("</button>")
			.unwrap()
			.0
	}

	let click = |dom: &mut VirtualDom, button| {
		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, button);
		dom.render_immediate_to_vec();
	};
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	// Exercise each real navigation listener to find the page actions without
	// depending on the renderer's order for static and dynamic button nodes.
	let mut opened_clock = false;
	let mut opened_life = false;
	let mut opened_settings = false;
	for index in 0.. {
		let handle = Rc::new(Cell::new(None));
		let mut dom = VirtualDom::new_with_props(navigation_only, handle.clone());
		let initial = dom.rebuild_to_vec();
		if index == 0 {
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains("aria-label=\"Switch to Agenda\""));
			assert!(html.contains("aria-label=\"Multi-day\""));
			assert!(html.contains("title=\"Switch time interval\""));
			assert!(html.contains("aria-label=\"Switch time interval\""));
			let icons = switch_icons(&html);
			let tasks = icons.find(crate::TASKS_SVG.as_str()).unwrap();
			assert!(tasks < icons.find("nav-agenda-tasks-corner").unwrap());
			let more = html.find("title=\"More\"").unwrap();
			let clock = html.find("title=\"Clock\"").unwrap();
			let life = html.find("title=\"Life\"").unwrap();
			let settings = html.find("title=\"Settings\"").unwrap();
			assert!(more < clock && clock < life && life < settings);
			assert_eq!(html[more..clock].matches("<rect").count(), 4);
			let settings_end = settings + html[settings..].find("</button>").unwrap();
			assert_eq!(html[settings..settings_end].matches("<line").count(), 4);
			assert_eq!(html[settings..settings_end].matches("<circle").count(), 2);
		}
		let buttons: Vec<_> = initial
			.edits
			.iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
				_ => None,
			})
			.collect();
		let Some(&button) = buttons.get(index) else {
			break;
		};
		let switch = initial
			.edits
			.iter()
			.find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(label),
					id,
					..
				} if label.starts_with("Switch to") || label.starts_with("Return to") => Some(*id),
				_ => None,
			})
			.unwrap();
		let tasks_icons = switch_icons(&dioxus_ssr::render(&dom)).to_owned();
		click(&mut dom, button);
		let (mut navigation, panels) = handle.get().unwrap();
		if *panels.show_clock.peek() {
			assert_eq!(*navigation.page.peek(), Page::Tasks);
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains("id=\"clock-popup\""));
			for tool in zenosyne_core::timekeeping::Tab::ALL {
				assert!(html.contains(&format!("aria-label=\"{}\"", tool.label())));
			}
			assert!(html.contains("class=\"clock-status-dial clock-stopwatch\""));
			opened_clock = true;
		}
		if *navigation.page.peek() == Page::Life {
			let html = dioxus_ssr::render(&dom);
			assert!(!html.contains("task-tabs"));
			assert!(html.contains(">Personal</h2>"));
			assert!(html.contains(">Other</h2>"));
			assert!(html.contains("Automatically generated for uncategorized things."));
			assert!(html.contains(">Work</li>"));
			assert!(html.contains(">Stretch daily</li>"));
			assert!(html.contains("<h1>Life</h1>"));
			dom.in_runtime(|| {
				navigation
					.life_page
					.set(zenosyne_core::life::Page::Timeline)
			});
			dom.render_immediate_to_vec();
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains("Nothing scheduled."), "{html}");
			assert!(!html.contains(">Personal</h2>"));
			opened_life = true;
		}
		if opened_clock && opened_life && opened_settings {
			break;
		}
		if *navigation.page.peek() != Page::Settings {
			continue;
		}
		let html = dioxus_ssr::render(&dom);
		let settings = html
			.split_once("title=\"Settings\"")
			.unwrap()
			.1
			.split_once("</button>")
			.unwrap()
			.0;
		assert!(settings.contains("aria-pressed=\"true\""));
		assert!(!html.contains("task-tabs"));
		assert!(!html.contains("modal-backdrop"));
		assert!(html.contains("aria-label=\"Return to Tasks\""));
		assert_eq!(switch_icons(&html), tasks_icons);
		dom.in_runtime(|| navigation.task_tab.set(TaskTab::Inbox));
		click(&mut dom, switch);
		assert_eq!(*navigation.page.peek(), Page::Tasks);
		assert_eq!(*navigation.task_tab.peek(), TaskTab::Inbox);
		let html = dioxus_ssr::render(&dom);
		let tabs = html
			.split_once("page-tabs task-tabs")
			.unwrap()
			.1
			.split_once("</header>")
			.unwrap()
			.0;
		assert!(tabs.contains("<h1>Tasks</h1>"), "{tabs}");
		assert_eq!(tabs.matches("role=\"tab\"").count(), 4, "{tabs}");
		let chosen = tabs.split_once("aria-selected=\"true\"").unwrap().1;
		assert!(
			chosen.split_once("</button>").unwrap().0.contains("Inbox"),
			"{tabs}"
		);
		assert!(tabs.contains("aria-label=\"About Inbox\""), "{tabs}");
		assert!(tabs.contains(TaskTab::Inbox.explanation()), "{tabs}");
		let settings = html
			.split_once("title=\"Settings\"")
			.unwrap()
			.1
			.split_once("</button>")
			.unwrap()
			.0;
		assert!(settings.contains("aria-pressed=\"false\""));
		click(&mut dom, switch);
		assert_eq!(*navigation.page.peek(), Page::Do);
		let html = dioxus_ssr::render(&dom);
		let agenda_icons = switch_icons(&html).to_owned();
		assert_ne!(agenda_icons, tasks_icons);
		dom.in_runtime(|| navigation.select_page(Page::Plan));
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("aria-label=\"Return to Agenda\""));
		assert_eq!(switch_icons(&html), agenda_icons);
		click(&mut dom, switch);
		assert_eq!(*navigation.page.peek(), Page::Do);
		click(&mut dom, switch);
		assert_eq!(*navigation.page.peek(), Page::Tasks);
		assert_eq!(*navigation.task_tab.peek(), TaskTab::Inbox);
		opened_settings = true;
		if opened_clock && opened_life {
			break;
		}
	}
	assert!(opened_clock, "Clock button did not open Time");
	assert!(opened_life, "Life button did not select the Life page");
	assert!(
		opened_settings,
		"Settings button did not select the Settings page"
	);
}

#[test]
fn back_returns_to_the_page_before_and_in_the_end_to_today() {
	type Handles = Rc<Cell<Option<Navigation>>>;

	#[derive(Clone, Default)]
	struct Handle(Handles, Rc<std::cell::RefCell<crate::back::Steps>>);

	fn pages(handle: Handle) -> Element {
		let steps = use_context_provider(crate::back::Steps::default);
		*handle.1.borrow_mut() = steps;
		let config = use_signal(Config::default);
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let navigation = navigation::use_navigation(config);
		use_context_provider(|| navigation);
		let selection = navigation::use_selection();
		use_context_provider(|| selection);
		handle.0.set(Some(navigation));
		rsx! { navigation::PageHistory {} }
	}

	let handle = Handle::default();
	let mut dom = VirtualDom::new_with_props(pages, handle.clone());
	dom.rebuild_in_place();
	dom.render_immediate_to_vec();
	let navigation = handle.0.get().unwrap();
	let mut current_day = navigation.current_day;
	let today = *current_day.peek();
	let act = |dom: &mut VirtualDom, act: &dyn Fn()| {
		dom.in_runtime(act);
		dom.render_immediate_to_vec();
		dom.render_immediate_to_vec();
	};
	let press = |dom: &mut VirtualDom| {
		let steps = handle.1.borrow().clone();
		act(dom, &|| steps.press());
		*navigation.page.peek()
	};

	for page in [Page::Tasks, Page::Habits, Page::Food, Page::Habits] {
		act(&mut dom, &|| navigation.select_page(page));
	}
	// A page that was returned to is not gone through twice.
	assert!(press(&mut dom) == Page::Food);
	assert!(press(&mut dom) == Page::Tasks);
	assert!(press(&mut dom) == Page::Do);
	assert!(handle.1.borrow().is_empty());

	// What led to Agenda is forgotten there.
	act(&mut dom, &|| navigation.select_page(Page::Life));
	act(&mut dom, &|| navigation.select_page(Page::Do));
	act(&mut dom, &|| navigation.select_page(Page::Settings));
	assert!(press(&mut dom) == Page::Do);

	// Another day goes back to today, and only then is Back Android's again.
	dom.in_runtime(|| current_day.set(today.succ_opt().unwrap()));
	act(&mut dom, &|| ());
	assert!(!handle.1.borrow().is_empty());
	assert!(press(&mut dom) == Page::Do);
	assert_eq!(*current_day.peek(), today);
	assert!(handle.1.borrow().is_empty());
}

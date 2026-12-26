use super::running::{Thing, running};
use super::*;
use crate::app::navigation::{self, Navigation, Panels};
use dioxus::core::{AttributeValue, Mutation};
use dioxus::html::{
	PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
};
use std::{any::Any, cell::Cell, rc::Rc};

fn alarm(id: u64, at: DateTime<Local>, label: &str) -> Alarm {
	Alarm {
		id,
		at,
		label: label.into(),
		profile: Default::default(),
	}
}

fn timer(minutes: i64, label: &str, now: DateTime<Utc>) -> Timer {
	Timer::new(minutes * 60_000, label, now)
}

#[test]
fn what_counts_down_or_up_is_running_and_what_only_waits_is_not() {
	let now = Utc::now();
	let local = now.with_timezone(&Local);
	let soon = alarm(1, local + Duration::minutes(20), "Leave");
	let later = alarm(2, local + Duration::hours(3), "Tea");
	assert_eq!(running(&Library::default(), &[], now), []);
	assert_eq!(running(&Library::default(), &[later.clone()], now), []);

	let mut library = Library::default();
	let mut held = timer(5, "Held", now);
	held.toggle(now);
	let over = timer(1, "Over", now - Duration::minutes(2));
	library.timers = vec![held, over.clone()];
	// One that ran out is there until it is stopped, and a paused one is not.
	assert_eq!(running(&library, &[], now), [Thing::Timer(over.id)]);
	library.stopwatch.toggle(now);
	assert_eq!(
		running(&library, &[soon, later], now),
		[Thing::Timer(over.id), Thing::Stopwatch, Thing::Alarm(1)]
	);
	library.stopwatch.toggle(now);
	assert_eq!(running(&library, &[], now), [Thing::Timer(over.id)]);
}

type Handle = Rc<Cell<Option<(Panels, Clock)>>>;

/// The navbar with the clock's sheet, over a library that is kept in memory.
fn page((library, handle): (Library, Handle)) -> Element {
	let config = use_signal(Config::default);
	let revision = use_signal(|| 0);
	use_context_provider(|| Session { config, revision });
	use_context_provider(|| crate::habits::EventNames(Signal::default()));
	let navigation: Navigation = navigation::use_navigation(config);
	use_context_provider(|| navigation);
	let panels = navigation::use_panels();
	use_context_provider(|| panels);
	let selection = navigation::use_selection();
	use_context_provider(|| selection);
	alarms::use_shared();
	provide();
	let mut clock = use_context::<Clock>();
	use_hook(|| clock.library.set(library.clone()));
	handle.set(Some((panels, clock)));
	let mut view = panels.show_clock;
	rsx! {
		navigation::Topbar {}
		if view() == Some(View::Full) {
			Sheet { on_close: move |()| view.set(None) }
		}
	}
}

struct App {
	dom: VirtualDom,
	panels: Panels,
	clock: Clock,
	/// What can be pressed, by its label.
	labels: Vec<(String, dioxus::core::ElementId)>,
	_runtime: tokio::runtime::Runtime,
}

impl App {
	fn new(library: Library) -> Self {
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		let entered = runtime.enter();
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let handle = Handle::default();
		let mut dom = VirtualDom::new_with_props(page, (library, handle.clone()));
		dom.rebuild_in_place();
		drop(entered);
		let (panels, clock) = handle.get().unwrap();
		Self {
			dom,
			panels,
			clock,
			labels: Vec::new(),
			_runtime: runtime,
		}
	}

	fn draw(&mut self) {
		let _entered = self._runtime.enter();
		let drawn = self.dom.render_immediate_to_vec();
		self.labels
			.extend(drawn.edits.into_iter().filter_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(label),
					id,
					..
				} => Some((label, id)),
				_ => None,
			}));
		// What the drawing itself set going, such as closing an empty list.
		self.dom.render_immediate_to_vec();
	}

	fn show(&mut self, shown: Option<View>) {
		let mut view = self.panels.show_clock;
		self.dom.in_runtime(|| view.set(shown));
		self.draw();
	}

	fn press(&mut self, label: &str) {
		let (_, id) = *self
			.labels
			.iter()
			.rev()
			.find(|(found, _)| found.contains(label))
			.as_ref()
			.unwrap_or_else(|| panic!("{label}: {:?}", self.labels));
		let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
		let event = dioxus::core::Event::new(Rc::new(data) as Rc<dyn Any>, true);
		self.dom.runtime().handle_event("click", event, *id);
		self.draw();
	}

	fn view(&self) -> Option<View> {
		*self.panels.show_clock.peek()
	}

	fn html(&self) -> String {
		dioxus_ssr::render(&self.dom)
	}
}

fn busy() -> Library {
	let now = Utc::now();
	let mut library = Library::default();
	library.stopwatch.toggle(now - Duration::seconds(95));
	library.stopwatch.lap(now - Duration::seconds(40));
	let mut held = timer(10, "Held", now);
	held.toggle(now);
	library.timers = vec![
		timer(25, "Pasta", now - Duration::minutes(9)),
		timer(3, "", now),
		held,
	];
	library
}

#[test]
fn the_navbar_has_a_clock_only_while_something_runs() {
	assert!(!App::new(Library::default()).html().contains("nav-clock"));
	let mut paused = Library::default();
	let now = Utc::now();
	let mut held = timer(5, "Held", now);
	held.toggle(now);
	paused.timers.push(held);
	assert!(!App::new(paused).html().contains("nav-clock"));
	let html = App::new(busy()).html();
	assert!(html.contains("nav-clock") && html.contains("aria-label=\"Running now\""));
	assert!(!html.contains("clock-running") && !html.contains("clock-sheet"));
}

#[test]
fn the_running_list_leads_to_the_whole_clock_on_what_was_pressed() {
	let library = busy();
	let (pasta, short) = (library.timers[0].id, library.timers[1].id);
	let mut app = App::new(library);
	app.show(Some(View::Running));
	let html = app.html();
	assert!(html.contains("id=\"clock-running\""));
	assert!(html.contains("Pasta · Ends") && html.contains("Stopwatch · Lap 2"));
	// Only what runs, with none of the tools for starting something.
	for gone in ["Held", "Quick add", "World clock", "clock-status-dial"] {
		assert!(!html.contains(gone), "{gone}: {html}");
	}
	save("running", &html);

	app.press("Pasta");
	assert_eq!(app.view(), Some(View::Full));
	assert_eq!(*app.clock.tab.peek(), Tab::Timer);
	assert_eq!(*app.clock.focus.peek(), Some(pasta));
	let html = app.html();
	assert!(!html.contains("id=\"clock-running\""));
	assert!(html.contains("id=\"clock-sheet\"") && html.contains("Quick add"));
	assert!(html.contains("class=\"clock-status-dial clock-timer\""));
	for tool in Tab::ALL {
		assert!(html.contains(&format!("aria-label=\"{}\"", tool.label())));
	}
	assert_ne!(pasta, short);
	save("timer", &html);

	app.show(Some(View::Running));
	app.press("Stopwatch · Lap 2");
	assert_eq!(app.view(), Some(View::Full));
	assert_eq!(*app.clock.tab.peek(), Tab::Stopwatch);
	save("stopwatch", &app.html());
	for (tab, name) in [(Tab::Alarm, "alarm"), (Tab::World, "world")] {
		let mut shown = app.clock.tab;
		app.dom.in_runtime(|| shown.set(tab));
		app.draw();
		save(name, &app.html());
	}
}

#[test]
fn the_running_list_goes_once_nothing_is_left_on_it() {
	let mut app = App::new(busy());
	app.show(Some(View::Running));
	assert_eq!(app.view(), Some(View::Running));
	let mut library = app.clock.library;
	app.dom.in_runtime(|| library.set(Library::default()));
	app.draw();
	app.draw();
	assert_eq!(app.view(), None);
	assert!(!app.html().contains("nav-clock"));
}

/// `ZENOSYNE_CLOCK_PREVIEW=<dir>` saves the clock to look at in a browser.
fn save(name: &str, html: &str) {
	let Ok(directory) = std::env::var("ZENOSYNE_CLOCK_PREVIEW") else {
		return;
	};
	for theme in ["light", "dark"] {
		let page = format!(
			"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\">{html}</div></body></html>",
			crate::style::preview_css()
		);
		std::fs::write(format!("{directory}/{name}-{theme}.html"), page).unwrap();
	}
}

//! The dashboards page on the desktop. What it does is decided in
//! [`zenosyne_core::dashboards::Page`]; this carries it out in the
//! background and keeps what only a window with a pointer has: what is being
//! dragged and what is pointed at.

use std::path::PathBuf;

use chrono::NaiveDate;
use iced::Task;
use iced::keyboard::{Key, Modifiers, key::Named};
use zenosyne_core::dashboards::chart::Spot;
use zenosyne_core::dashboards::{Act, Effect, Now, Over, Page, WidgetEdit, load};
use zenosyne_core::local_changes::Counters;
use zenosyne_core::motion::Cue;

use crate::app::{Message, Screen, State};
use crate::blocking;

/// The field a dashboard's name is typed in.
pub const NAME_ID: &str = "dashboard-name";
/// The field a value is written down in.
pub const LOG_ID: &str = "dashboard-log";
/// What the preview of a widget being made is called, as it has no ID yet.
pub const PREVIEW: &str = "";

/// A widget on its way to another one's place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drag {
	pub widget: String,
	pub over: Option<String>,
}

#[derive(Default)]
pub struct Store {
	path: Option<PathBuf>,
	pub page: Page,
	/// The note being written, with where the cursor is in it.
	pub note: crate::editor::Content,
	pub drag: Option<Drag>,
	/// The place on a widget's chart that is pointed at.
	pub hover: Option<(String, Box<Spot>)>,
	/// The change counter of the last read, and of the one that is wanted.
	seen: Option<i64>,
	wanted: Option<i64>,
	loading: bool,
	/// The counter and the day of the numbers on show.
	numbers: Option<(i64, NaiveDate)>,
	/// What was last answered with movement, counted so that the same can
	/// happen twice.
	cue: (u64, Option<(Cue, Option<String>)>),
}

impl Store {
	/// Where they are kept. Without it, nothing is read or written.
	pub fn keep_in(&mut self, path: Option<PathBuf>) {
		self.path = path;
	}

	/// How many times something moved.
	pub fn cues(&self) -> u64 {
		self.cue.0
	}

	/// The last thing that moved, and the widget it happened to.
	pub fn cue(&self) -> Option<(Cue, Option<&str>)> {
		let (cue, widget) = self.cue.1.as_ref()?;
		Some((*cue, widget.as_deref()))
	}
}

/// What a widget's card is known by to [`crate::motion`].
pub fn mark(widget: &str) -> String {
	format!("widget:{widget}")
}

/// The list of metrics under the place `place` of the widget being made.
pub fn metric_field(place: usize) -> String {
	format!("dashboard:{place}")
}

#[derive(Debug, Clone)]
pub enum Action {
	Act(Box<Act>),
	/// What a read that `counter` asked for brought, unless it broke off.
	Loaded(i64, Option<Box<Act>>),
	Note(crate::editor::Action),
	Drag(String),
	/// The pointer came over a widget.
	DragOver(String),
	Dropped,
	DragCancelled,
	Hover(String, Option<Box<Spot>>),
}

impl From<Act> for Message {
	fn from(act: Act) -> Self {
		Message::Dashboards(Action::Act(Box::new(act)))
	}
}

fn now(state: &State) -> Now {
	Now {
		at: crate::clock::now().naive_local(),
		first_day: state.config.calendar.first_day_of_week,
	}
}

/// Called when the page is gone to.
pub fn show(state: &mut State) -> Task<Message> {
	let store = &mut state.dashboards;
	store.hover = None;
	store.drag = None;
	store.numbers = None;
	let counter = store.wanted.unwrap_or_default();
	Task::batch([read(state, counter), act(state, Act::Refresh)])
}

/// Reads again what has changed since it was read, while it is on show.
pub fn refresh(state: &mut State, counters: Counters) -> Task<Message> {
	let day = crate::clock::now().date_naive();
	let store = &mut state.dashboards;
	store.wanted = Some(counters.dashboards);
	if state.screen != Screen::Dashboards {
		return Task::none();
	}
	let mut tasks = Vec::new();
	if store.numbers != Some((counters.metrics, day)) {
		store.numbers = Some((counters.metrics, day));
		tasks.push(act(state, Act::Refresh));
	}
	if state.dashboards.seen != Some(counters.dashboards) {
		tasks.push(read(state, counters.dashboards));
	}
	Task::batch(tasks)
}

fn read(state: &mut State, counter: i64) -> Task<Message> {
	let store = &mut state.dashboards;
	let Some(path) = store.path.clone() else {
		return Task::none();
	};
	if store.loading {
		return Task::none();
	}
	store.loading = true;
	let edits = store.page.edits();
	blocking::run(move || Some(Box::new(load(&path, edits))))
		.map(move |act| Message::Dashboards(Action::Loaded(counter, act)))
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let store = &mut state.dashboards;
	match action {
		Action::Act(done) => return act(state, *done),
		Action::Loaded(counter, loaded) => {
			store.loading = false;
			store.seen = Some(counter);
			let again = store.wanted.filter(|wanted| *wanted != counter);
			let shown = loaded.map_or_else(Task::none, |loaded| act(state, *loaded));
			return match again {
				Some(counter) => Task::batch([shown, read(state, counter)]),
				None => shown,
			};
		}
		Action::Note(edit) => {
			if store.note.perform(edit) {
				let text = store.note.text();
				return act(state, Act::Widget(WidgetEdit::Text(text)));
			}
		}
		Action::Drag(widget) => {
			store.hover = None;
			store.drag = Some(Drag { widget, over: None });
		}
		Action::DragOver(widget) => {
			if let Some(drag) = &mut store.drag {
				drag.over = Some(widget).filter(|over| *over != drag.widget);
			}
		}
		Action::Dropped => {
			if let Some(Drag {
				widget,
				over: Some(over),
			}) = store.drag.take()
			{
				return act(state, Act::DropWidget(widget, over));
			}
		}
		Action::DragCancelled => store.drag = None,
		Action::Hover(widget, Some(spot)) => store.hover = Some((widget, spot)),
		Action::Hover(widget, None) => {
			// The next one can be pointed at before the last one is left.
			if store.hover.as_ref().is_some_and(|(id, _)| *id == widget) {
				store.hover = None;
			}
		}
	}
	Task::none()
}

fn act(state: &mut State, act: Act) -> Task<Message> {
	let now = now(state);
	let store = &mut state.dashboards;
	let was = store.page.form().map(|form| form.id.clone());
	let opened = store.page.over.as_ref().map(std::mem::discriminant);
	let effects = store.page.act(act, &state.metrics.current.catalog, now);
	store.hover = None;
	let is = store.page.form().map(|form| form.id.clone());
	if is != was {
		// Another widget is being made, or none.
		state.metrics.picking = None;
		let text = store.page.form().map(|form| form.parts().text.clone());
		store.note = crate::editor::Content::with_text(&text.unwrap_or_default());
	}
	let mut tasks: Vec<_> = effects
		.into_iter()
		.map(|effect| carry_out(store, effect))
		.collect();
	if store.page.over.as_ref().map(std::mem::discriminant) != opened {
		tasks.push(match &store.page.over {
			Some(Over::Name(_)) => iced::widget::operation::focus(NAME_ID),
			Some(Over::Log(_)) => iced::widget::operation::focus(LOG_ID),
			_ => Task::none(),
		});
	}
	Task::batch(tasks)
}

fn carry_out(store: &mut Store, effect: Effect) -> Task<Message> {
	if let Effect::Cue(cue) = effect {
		let widget = store
			.page
			.moved
			.as_ref()
			.filter(|moved| moved.cue == cue)
			.map(|moved| mark(&moved.widget));
		store.cue = (store.cue.0 + 1, Some((cue, widget)));
		return Task::none();
	}
	if let Effect::Reveal(widget) = effect {
		return crate::ui::dashboards::reveal(&widget);
	}
	let Some(path) = store.path.clone() else {
		return Task::none();
	};
	let failed = effect.failed(&blocking::WorkerFailed.to_string());
	// `None` is a worker that broke off, `Some(None)` one with nothing to say.
	blocking::run(move || Some(effect.run(&path))).then(move |done| {
		done.unwrap_or_else(|| failed.clone())
			.map_or_else(Task::none, |act| Task::done(act.into()))
	})
}

/// What a key does on this page. Those typed into a field never get here.
pub fn key(state: &State, key: &Key, modifiers: Modifiers) -> Option<Message> {
	let page = &state.dashboards.page;
	match key.as_ref() {
		Key::Named(Named::Escape) => {
			if let Some(picking) = &state.metrics.picking {
				Some(Message::Metrics(picking.close()))
			} else if state.dashboards.drag.is_some() {
				Some(Message::Dashboards(Action::DragCancelled))
			} else if page.over.is_some() {
				Some(Act::Close.into())
			} else {
				page.editing.then(|| Act::Edit(false).into())
			}
		}
		_ if page.over.is_some() => None,
		Key::Character("z") if modifiers.command() && !modifiers.shift() => {
			page.undo_label().map(|_| Act::Undo.into())
		}
		Key::Named(Named::ArrowLeft) if modifiers.is_empty() => Some(Act::Earlier.into()),
		Key::Named(Named::ArrowRight) if modifiers.is_empty() => Some(Act::Later.into()),
		_ => None,
	}
}

#[cfg(test)]
#[path = "../core/tests/support/sample.rs"]
mod sample;

#[cfg(test)]
mod tests {
	use iced::futures::{StreamExt, executor::block_on};
	use iced_test::Simulator;
	use iced_test::runtime::{Action as Runtime, task};
	use zenosyne_core::dashboards::{Store as Kept, Template, WidgetKind};
	use zenosyne_core::metrics::{MetricKey, Store as Numbers, Unit};

	use super::*;
	use crate::app;

	const SIZE: (f32, f32) = (480.0, 1000.0);

	/// The page over a database of its own, filled with made-up numbers.
	struct Fixture {
		_folder: tempfile::TempDir,
		path: PathBuf,
		state: State,
		counter: i64,
	}

	impl Fixture {
		fn new() -> Self {
			let folder = tempfile::tempdir().unwrap();
			let path = folder.path().join("zenosyne.sqlite3");
			sample::fill(&path, crate::clock::now().date_naive());
			let mut state = State::blank();
			state.screen = Screen::Dashboards;
			state.main_window = Some(iced::window::Id::unique());
			state.metrics.keep_in(Some(path.clone()));
			state.dashboards.keep_in(Some(path.clone()));
			let mut fixture = Self {
				_folder: folder,
				path,
				state,
				counter: 0,
			};
			fixture.poll();
			fixture
		}

		/// Does what a look for changes in the database does.
		fn poll(&mut self) {
			self.counter += 1;
			let counters = Counters {
				metrics: self.counter,
				dashboards: self.counter,
				..Default::default()
			};
			let numbers = crate::metrics::refresh(&mut self.state, self.counter);
			self.finish(numbers);
			let page = refresh(&mut self.state, counters);
			self.finish(page);
		}

		/// Waits for what a task brings, and for what comes of that.
		fn finish(&mut self, task: Task<Message>) {
			let Some(mut stream) = task::into_stream(task) else {
				return;
			};
			while let Some(action) = block_on(stream.next()) {
				if let Runtime::Output(message) = action {
					self.send(message);
				}
			}
		}

		fn send(&mut self, message: impl Into<Message>) {
			let task = app::update(&mut self.state, message.into());
			self.finish(task);
		}

		fn page(&self) -> &Page {
			&self.state.dashboards.page
		}

		fn window(&self) -> Simulator<'_, Message> {
			Simulator::with_size(iced::Settings::default(), SIZE, window(&self.state))
		}

		fn shows(&self, words: &str) -> bool {
			self.window().find(words).is_ok()
		}

		fn click(&mut self, words: &str) {
			let messages: Vec<_> = {
				let mut ui = self.window();
				ui.click(words)
					.unwrap_or_else(|error| panic!("no {words}: {error}"));
				ui.into_messages().collect()
			};
			for message in messages {
				self.send(message);
			}
		}

		fn preview(&mut self, name: &str, size: (f32, f32)) {
			crate::metrics::tests::preview(
				&format!("dashboards-{name}"),
				size,
				window,
				&mut self.state,
			);
		}

		fn saved(&self) -> zenosyne_core::dashboards::store::Library {
			Kept::at(&self.path).load().unwrap()
		}
	}

	/// The page with what opens over it, as the panel puts it together.
	fn window(state: &State) -> iced::Element<'_, Message> {
		iced::widget::responsive(|size| {
			let metrics = crate::ui::layout::Metrics::of(size);
			let page = iced::widget::container(crate::ui::dashboards::view(state, &metrics))
				.width(iced::Fill)
				.height(iced::Fill)
				.style(|theme: &iced::Theme| {
					iced::widget::container::background(theme.palette().background)
				});
			let mut layers = vec![page.into()];
			layers.extend(crate::ui::dashboards::dialog(state, &metrics));
			iced::widget::stack(layers).into()
		})
		.into()
	}

	#[test]
	fn a_dashboard_is_made_changed_and_taken_back() {
		let mut fixture = Fixture::new();
		assert!(
			fixture.shows("Overview"),
			"templates are there to begin with"
		);
		fixture.preview("start", (480.0, 900.0));
		fixture.click("Overview");
		assert_eq!(fixture.saved(), fixture.page().library);
		assert!(fixture.shows("Weight"));
		assert!(fixture.state.dashboards.page.views.len() > 5);
		fixture.preview("overview", (480.0, 1500.0));
		fixture.preview("overview-wide", (1040.0, 900.0));

		fixture.send(Act::ShowMenu);
		fixture.preview("menu", (480.0, 700.0));
		fixture.click("Rename…");
		fixture.send(Act::NameTyped("Mornings".into()));
		fixture.click("Rename");
		assert_eq!(fixture.saved().dashboards[0].name, "Mornings");

		fixture.send(Act::Edit(true));
		fixture.preview("editing", (480.0, 900.0));
		let first = fixture.page().widgets().next().unwrap().id.clone();
		let third = fixture.page().widgets().nth(2).unwrap().id.clone();
		let drag = |action| Message::Dashboards(action);
		fixture.send(drag(Action::Drag(first.clone())));
		fixture.send(drag(Action::DragOver(third)));
		fixture.preview("dragging", (480.0, 700.0));
		fixture.send(drag(Action::Dropped));
		assert_eq!(fixture.page().widgets().nth(2).unwrap().id, first);
		assert!(fixture.state.motion.mark(&mark(&first)).is_some());
		assert!(
			fixture.state.motion.flights().is_empty(),
			"arranging a page lets go of no leaves"
		);
		// Let go over nothing, it stays where it was.
		fixture.send(drag(Action::Drag(first.clone())));
		fixture.send(drag(Action::Dropped));
		assert_eq!(fixture.page().widgets().nth(2).unwrap().id, first);

		fixture.send(Act::RemoveWidget(first.clone()));
		assert!(fixture.page().library.widget(&first).is_none());
		fixture.preview("removed", (480.0, 700.0));
		fixture.click("Undo");
		assert!(fixture.saved().widget(&first).is_some());

		fixture.send(Act::AskDelete);
		assert!(fixture.shows("Delete “Mornings”?"));
		fixture.preview("delete", (480.0, 700.0));
		fixture.click("Delete");
		assert!(fixture.saved().dashboards.is_empty());
		fixture.click("Undo");
		assert_eq!(fixture.saved().dashboards[0].name, "Mornings");
	}

	#[test]
	fn a_widget_is_put_together_from_what_is_recorded() {
		let mut fixture = Fixture::new();
		fixture.send(Act::Create(Template::Blank));
		assert!(fixture.shows("Nothing on it yet"));
		fixture.preview("blank", (480.0, 700.0));
		fixture.click("Line");
		assert!(fixture.shows("Choose a number to show"));
		fixture.click("Choose a measurement…");
		fixture.preview("choose", (480.0, 900.0));
		let query = crate::metrics::Action::Query("protein".into());
		fixture.send(Message::Metrics(query));
		fixture.click("Protein");
		assert!(fixture.page().preview.is_some());

		// Beside grams of protein goes what is also weighed, and nothing else.
		fixture.click("Add another beside it…");
		assert!(fixture.shows("Carbs"));
		assert!(!fixture.shows("Water"));
		fixture.click("Carbs");
		assert!(fixture.state.metrics.picking.is_none());
		fixture.send(Act::Widget(WidgetEdit::Title("Macros".into())));
		fixture.preview("editor", (480.0, 1200.0));
		fixture.click("Add");
		let widget = fixture.page().widgets().next().unwrap().clone();
		assert_eq!(widget.body.title, "Macros");
		assert_eq!(widget.body.metrics.len(), 2);
		assert_eq!(widget.body.kind, WidgetKind::Line);
		assert_eq!(fixture.saved().widget(&widget.id), Some(&widget));

		fixture.send(Act::Edit(false));
		fixture.send(Act::ShowTable(widget.id.clone()));
		assert!(fixture.shows("Protein"));
		fixture.preview("table", (480.0, 700.0));
		fixture.click("Close");
		fixture.send(Act::EditWidget(widget.id.clone()));
		assert!(fixture.shows("Change widget"));
		fixture.click("Cancel");
		assert_eq!(fixture.page().over, None);
	}

	/// How much of a widget can be seen, before and after `task` scrolled the
	/// page to it.
	fn in_sight(state: &State, task: Task<Message>, widget: &str) -> [f32; 2] {
		use iced::advanced::widget::operation::{Operation, Outcome, black_box};
		use iced_test::core::renderer::Headless;
		use iced_test::selector::Selector;

		let mut renderer = block_on(iced::Renderer::new(
			iced::Font::DEFAULT,
			iced::Pixels(16.0),
			Some("tiny-skia"),
		))
		.unwrap();
		let mut ui = iced_runtime::UserInterface::build(
			window(state),
			iced::Size::new(SIZE.0, 500.0),
			iced_runtime::user_interface::Cache::default(),
			&mut renderer,
		);
		let seen = |ui: &mut iced_runtime::UserInterface<'_, _, _, _>| {
			let mut find = iced::widget::Id::from(mark(widget)).find();
			ui.operate(&renderer, &mut black_box(&mut find));
			let Outcome::Some(Some(card)) = find.finish() else {
				panic!("the widget is not on the page");
			};
			card.visible_bounds()
				.map_or(0.0, |seen| seen.height / card.bounds().height)
		};
		let before = seen(&mut ui);
		let mut stream = task::into_stream(task).unwrap();
		while let Some(action) = block_on(stream.next()) {
			if let Runtime::Widget(mut operation) = action {
				loop {
					ui.operate(&renderer, operation.as_mut());
					match operation.finish() {
						Outcome::Chain(next) => operation = next,
						_ => break,
					}
				}
			}
		}
		[before, seen(&mut ui)]
	}

	#[test]
	fn the_page_comes_back_to_the_widget_that_was_made_or_changed() {
		let mut fixture = Fixture::new();
		fixture.send(Act::Create(Template::Overview));
		fixture.send(Act::Edit(true));
		fixture.send(Act::AddWidget(Some(WidgetKind::Note)));
		fixture.send(Act::Widget(WidgetEdit::Text("At the end".into())));
		let task = app::update(&mut fixture.state, Act::SaveWidget.into());
		let added = fixture.page().widgets().last().unwrap().id.clone();
		assert_eq!(in_sight(&fixture.state, task, &added), [0.0, 1.0]);

		fixture.send(Act::EditWidget(added.clone()));
		let task = app::update(&mut fixture.state, Act::Close.into());
		assert_eq!(in_sight(&fixture.state, task, &added), [0.0, 1.0]);
	}

	#[test]
	fn a_note_and_a_goal_are_widgets_too() {
		use iced::widget::text_editor::{Action as Typed, Edit};
		use zenosyne_core::metrics::Edit as Rule;

		let mut fixture = Fixture::new();
		fixture.send(Act::Create(Template::Blank));
		fixture.send(Act::AddWidget(Some(WidgetKind::Note)));
		for letter in "**Eat** more beans".chars() {
			let typed = Typed::Edit(Edit::Insert(letter));
			fixture.send(Message::Dashboards(Action::Note(
				crate::editor::Action::Editor(typed),
			)));
		}
		fixture.click("Add");
		assert_eq!(
			fixture.page().widgets().next().unwrap().body.text.trim(),
			"**Eat** more beans"
		);

		fixture.send(Act::AddWidget(Some(WidgetKind::Goal)));
		let protein = fixture
			.state
			.metrics
			.metric(&MetricKey::from("food.protein"))
			.unwrap()
			.clone();
		fixture.send(Act::Widget(WidgetEdit::Metric(0, Box::new(protein))));
		assert!(fixture.shows("Enter a number"));
		fixture.send(Act::Widget(WidgetEdit::RuleEdit(Rule::Value("100".into()))));
		assert!(!fixture.shows("Enter a number"));
		fixture.preview("goal-editor", (480.0, 1200.0));
		fixture.click("Add");
		fixture.send(Act::Edit(false));
		fixture.preview("note-and-goal", (480.0, 500.0));
	}

	#[test]
	fn a_value_is_written_down_from_its_widget() {
		let mut fixture = Fixture::new();
		fixture.send(Act::Create(Template::Body));
		let weight = fixture
			.state
			.metrics
			.metric(&MetricKey::weight())
			.unwrap()
			.clone();
		fixture.send(Act::StartLog(Box::new(weight)));
		fixture.send(Act::LogUnit(Unit::Pound));
		fixture.preview("log", (480.0, 700.0));
		fixture.click("Save");
		assert!(fixture.shows("Enter a number"));
		fixture.send(Act::LogValue("200".into()));
		fixture.click("Save");
		assert_eq!(fixture.page().over, None);
		let (_, kg) = *Numbers::at(&fixture.path)
			.weights()
			.unwrap()
			.last()
			.unwrap();
		assert!((kg - 90.718).abs() < 0.01, "{kg}");
	}

	#[test]
	fn another_devices_changes_appear_and_none_of_ones_own_are_lost() {
		let mut fixture = Fixture::new();
		fixture.send(Act::Create(Template::Focus));
		// Another process renames it.
		let id = fixture.page().current.clone().unwrap();
		let change = fixture.saved().rename(&id, "Deep work");
		Kept::at(&fixture.path).save(&change).unwrap();
		fixture.poll();
		assert_eq!(fixture.page().dashboard().unwrap().name, "Deep work");
		// A read that began before an edit does not undo it.
		let older = load(&fixture.path, fixture.page().edits());
		fixture.send(Act::StartNaming);
		fixture.send(Act::NameTyped("Work".into()));
		fixture.send(Act::SaveName);
		fixture.send(older);
		assert_eq!(fixture.page().dashboard().unwrap().name, "Work");
		// The one that was open is open again the next time.
		fixture.send(Act::Create(Template::Blank));
		fixture.send(Act::Choose(id.clone()));
		let mut again = State::blank();
		again.dashboards.keep_in(Some(fixture.path.clone()));
		fixture.state = again;
		let shown = show(&mut fixture.state);
		fixture.finish(shown);
		assert_eq!(fixture.page().current, Some(id));
	}

	#[test]
	fn escape_puts_away_one_thing_at_a_time() {
		let mut fixture = Fixture::new();
		fixture.send(Act::Create(Template::Focus));
		fixture.send(Act::Edit(true));
		fixture.send(Act::ShowMenu);
		let escape = |fixture: &Fixture| {
			app::key_message(
				&fixture.state,
				Key::Named(Named::Escape),
				Modifiers::default(),
			)
			.unwrap()
		};
		let first = escape(&fixture);
		fixture.send(first);
		assert_eq!(fixture.page().over, None);
		assert!(fixture.page().editing);
		let second = escape(&fixture);
		fixture.send(second);
		assert!(!fixture.page().editing);
		assert!(matches!(
			escape(&fixture),
			Message::Navigation(app::NavigationMessage::ScreenSelected(Screen::Calendar))
		));
	}
}

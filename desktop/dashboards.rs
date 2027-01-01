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
mod tests;

//! The task lists' own state: what is typed in their field, the tasks picked
//! by holding one down, the cards, and what was done to a task along with how
//! to undo it. What can be picked, what each choice writes and what can be
//! undone are shared with the desktop; see [`zenosyne_core::task_bulk`] and
//! [`zenosyne_core::task_list`].

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::back::Back;
use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use zenosyne_core::calendar::Event;
use zenosyne_core::config::Config;
use zenosyne_core::task_bulk::{
	self as bulk, Action, Edit, EditForm, Field, Pending, Report, Selection, Undo,
};
use zenosyne_core::task_input::{self, QuickTask};
use zenosyne_core::task_list::{self, Deck, Finder, Home};
use zenosyne_core::timeblocking::{self as tb, BacklogSection, Priority};

use crate::day::{self, EditContext};
use crate::editor::worker;
use crate::plan::TaskTab;

/// How many titles the warning lists before summing up the rest.
const TITLES_LISTED: usize = 5;
/// How long the bar at the foot of a list says what was done.
const NOTICE: std::time::Duration = std::time::Duration::from_secs(8);

/// Kept for the whole run, so what a list was doing outlives a look at
/// another page.
pub static LISTS: GlobalSignal<Lists> = Signal::global(Lists::default);

/// The menus of a task list. Those of a task name it by its id.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Menu {
	/// Cards and sorting, beside the field.
	View,
	/// The days to move a task to.
	Day(String),
	/// What else can be done to it.
	More(String),
}

/// The tasks an action is for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
	Task(String),
	Picked,
	/// Those under one heading.
	Tasks(Vec<String>),
}

/// What the bar at the foot of a list says.
#[derive(Clone, Debug)]
pub struct Notice {
	pub text: String,
	pub undo: Option<Undo>,
	id: u64,
}

/// A card on its way off the pile.
#[derive(Clone, PartialEq, Debug)]
pub struct Leaving {
	/// The task as the card showed it.
	pub task: Event,
	/// Whether it goes off to the right rather than the left.
	pub right: bool,
	/// How far a finger had already dragged it, in pixels.
	pub from: f64,
	/// Tells one card on its way off from the next.
	pub id: u64,
}

/// What the lists keep.
#[derive(Default)]
pub struct Lists {
	/// The list the picks were made in. They don't carry over to another.
	tab: Option<TaskTab>,
	selection: Selection,
	/// The last task picked, which carries the actions for all of them.
	anchor: Option<String>,
	pub menu: Option<Menu>,
	pub form: Option<EditForm>,
	pub form_error: Option<String>,
	pub pending: Option<Pending>,
	/// The tasks being written, locked until that is done.
	pub running: Vec<String>,
	/// The tasks taken off a list that hasn't been read again since.
	away: HashMap<TaskTab, HashSet<String>>,
	pub notice: Option<Notice>,
	pub error: Option<String>,
	count: u64,
	/// The tasks finished since the app started, by key.
	pub finished: BTreeSet<String>,
	pub finished_open: bool,
	/// The lists shown a card at a time.
	cards: HashSet<TaskTab>,
	decks: HashMap<TaskTab, Deck>,
	pub leaving: Option<Leaving>,
	/// How far the card on top was dragged when it was let go.
	dragged: f64,
	queries: HashMap<TaskTab, String>,
	pub adding: bool,
}

impl Lists {
	pub fn query(&self, tab: TaskTab) -> &str {
		self.queries.get(&tab).map_or("", String::as_str)
	}

	pub fn type_in(&mut self, tab: TaskTab, text: String) {
		self.on(tab);
		self.menu = None;
		self.queries.insert(tab, text);
	}

	/// Starts the picks over when they were made in another list.
	fn on(&mut self, tab: TaskTab) -> &mut Selection {
		if self.tab != Some(tab) {
			self.tab = Some(tab);
			self.unpick();
			self.menu = None;
			self.leaving = None;
		}
		&mut self.selection
	}

	pub fn unpick(&mut self) {
		self.selection.clear();
		self.anchor = None;
		self.form = None;
		self.form_error = None;
	}

	pub fn picked(&self, tab: TaskTab, id: &str) -> bool {
		self.tab == Some(tab) && self.selection.contains(id)
	}

	/// How many of the tasks `shown` in `tab` are picked.
	pub fn picks(&self, tab: TaskTab, shown: &[&Event]) -> usize {
		if self.tab == Some(tab) {
			self.selection.count(shown)
		} else {
			0
		}
	}

	/// The task that carries the actions for every picked one.
	pub fn anchor(&self, tab: TaskTab) -> Option<&str> {
		(self.tab == Some(tab))
			.then_some(self.anchor.as_deref())
			.flatten()
	}

	/// Picks a task, or puts it back if it was picked.
	pub fn toggle(&mut self, tab: TaskTab, id: &str, shown: &[&Event]) {
		self.on(tab).toggle(id);
		self.menu = None;
		self.anchor = if self.selection.contains(id) {
			Some(id.to_owned())
		} else {
			let last = self.selection.picked(shown).last().map(|task| &task.id);
			last.cloned()
		};
		if self.anchor.is_none() {
			self.unpick();
		}
	}

	/// Opens a menu of `tab`, or closes it.
	pub fn open(&mut self, tab: TaskTab, menu: Option<Menu>) {
		self.on(tab);
		self.menu = menu;
	}

	/// Whether an action could start now: nothing else is being written.
	pub fn idle(&self) -> bool {
		self.running.is_empty()
	}

	/// Whether a task is on its way out of `tab`.
	pub fn leaving(&self, tab: TaskTab, id: &str) -> bool {
		self.running.iter().any(|running| running == id)
			|| self.away.get(&tab).is_some_and(|away| away.contains(id))
	}

	/// Whether the cards were asked for in `tab`.
	pub fn wants_cards(&self, tab: TaskTab) -> bool {
		tab.kind().has_cards() && self.cards.contains(&tab)
	}

	/// Whether `tab` shows its tasks a card at a time. Finding one shows the
	/// tasks found as a list, and the cards again once the field is cleared.
	pub fn on_cards(&self, tab: TaskTab) -> bool {
		self.wants_cards(tab) && self.query(tab).trim().is_empty()
	}

	pub fn show_cards(&mut self, tab: TaskTab, on: bool) {
		self.on(tab);
		self.unpick();
		self.menu = None;
		self.leaving = None;
		if on {
			self.cards.insert(tab);
			self.decks.remove(&tab);
			self.away.remove(&tab);
		} else {
			self.cards.remove(&tab);
		}
	}

	/// The cards left in `tab`, the one on top first.
	pub fn deck<'a>(&self, tab: TaskTab, listed: &'a [Event]) -> Vec<&'a Event> {
		let away = self.away.get(&tab);
		let tasks: Vec<&Event> = listed
			.iter()
			.filter(|task| away.is_none_or(|away| !away.contains(&task.id)))
			.collect();
		match self.decks.get(&tab) {
			Some(deck) => deck.order(&tasks),
			None => tasks,
		}
	}

	fn send_off(&mut self, task: &Event, right: bool) {
		self.count += 1;
		self.leaving = Some(Leaving {
			task: task.clone(),
			right,
			from: std::mem::take(&mut self.dragged),
			id: self.count,
		});
	}

	/// Puts the card on top at the back.
	pub fn skip(&mut self, tab: TaskTab, listed: &[Event]) {
		let top = match self.deck(tab, listed).as_slice() {
			[top, _, ..] => (*top).clone(),
			_ => return,
		};
		self.menu = None;
		self.decks.entry(tab).or_default().skip(&top);
		self.send_off(&top, false);
	}

	/// Forgets the tasks sent off that `listed` no longer holds, so they show
	/// should they come back.
	pub fn settle(&mut self, tab: TaskTab, listed: &[Event]) {
		if let Some(away) = self.away.get_mut(&tab) {
			away.retain(|id| listed.iter().any(|task| task.id == *id));
		}
	}

	/// Whether [`settle`](Self::settle) has anything to do.
	pub fn unsettled(&self, tab: TaskTab, listed: &[Event]) -> bool {
		self.away.get(&tab).is_some_and(|away| {
			away.iter()
				.any(|id| !listed.iter().any(|task| task.id == *id))
		})
	}

	/// Marks `tasks` as being written, and sends the card off if it is one.
	fn start(&mut self, tab: TaskTab, action: Option<&Action>, tasks: &[Event]) {
		self.running = tasks.iter().map(|task| task.id.clone()).collect();
		self.notice = None;
		self.error = None;
		let Some(action) = action else {
			return;
		};
		let on_cards = self.on_cards(tab);
		if !action.moves() {
			if let (true, [task]) = (on_cards, tasks) {
				self.decks.entry(tab).or_default().hold(task);
			}
			return;
		}
		let away = self.away.entry(tab).or_default();
		away.extend(tasks.iter().map(|task| task.id.clone()));
		if let (true, [task]) = (on_cards, tasks) {
			self.decks.entry(tab).or_default().pass(task);
			self.send_off(task, task_list::leaves_right(action));
		}
	}

	/// Unlocks what was being written. The tasks that couldn't be are back in
	/// their list.
	fn finish(&mut self, report: &Result<Report, String>) {
		let running = std::mem::take(&mut self.running);
		let wrote = |id: &String| match report {
			Ok(report) => report.done.iter().any(|(done, _)| done == id),
			Err(_) => false,
		};
		for away in self.away.values_mut() {
			away.retain(|id| !running.contains(id) || wrote(id));
		}
		let Ok(report) = report else {
			return;
		};
		for saved in report
			.done
			.iter()
			.filter_map(|(_, changed)| changed.first())
		{
			let key = tb::task_key(saved);
			if tb::task_status(saved) == tb::TaskStatus::Completed {
				self.finished.insert(key);
			} else {
				self.finished.remove(&key);
			}
		}
	}

	/// Says what was done, and returns the number of the message.
	fn say(&mut self, text: String, undo: Option<Undo>) -> u64 {
		self.count += 1;
		let id = self.count;
		self.notice = Some(Notice { text, undo, id });
		id
	}
}

/// Says what was done, until the next thing is or a while has passed.
fn say(text: String, undo: Option<Undo>) {
	let id = LISTS.write().say(text, undo);
	spawn_forever(async move {
		tokio::time::sleep(NOTICE).await;
		let up = LISTS.peek().notice.as_ref().map(|notice| notice.id);
		if up == Some(id) {
			LISTS.write().notice = None;
		}
	});
}

/// The list on show, as its buttons need it when they are pressed.
#[derive(Clone)]
pub struct World {
	pub tab: TaskTab,
	pub config: Signal<Config>,
	/// Bumped by every write, so the lists are read again.
	pub revision: Signal<u32>,
	pub context: EditContext,
	/// Every task the list holds, in the order it is drawn.
	pub listed: Vec<Event>,
}

/// The [`World`] of the list on show, cheap to hand to every button.
pub type Here = CopyValue<World>;

impl World {
	/// The task the field would add.
	pub fn quick(&self) -> QuickTask {
		task_input::quick_task(
			LISTS.read().query(self.tab),
			day::today(&self.context.settings),
			&self.context.projects,
		)
	}

	pub fn finder(&self) -> Finder {
		Finder::new(LISTS.read().query(self.tab), &self.quick())
	}

	/// The tasks the field finds.
	pub fn shown(&self) -> Vec<&Event> {
		let finder = self.finder();
		self.listed
			.iter()
			.filter(|task| finder.matches(task))
			.collect()
	}

	/// Which of the app's own lists a task is on.
	fn home(&self, task: &Event) -> Home {
		Home::of(
			&task.calendar_id,
			&self.context.settings,
			&self.context.calendars,
		)
	}

	/// What a worker needs to write tasks as acting on each alone would.
	fn writer(&self) -> (bulk::GoogleWriter, Vec<Event>) {
		let settings = self.context.settings.clone();
		let blocks = day::block_events(&self.context.events, &settings);
		let events = self.context.events.clone();
		(bulk::GoogleWriter::new(settings, blocks, &events), events)
	}
}

/// Picks a task, or puts it back if it was picked.
pub fn toggle(here: Here, id: &str) {
	let world = here.peek();
	let shown = world.shown();
	let pickable = shown
		.iter()
		.any(|task| task.id == id && bulk::selectable(task));
	if pickable {
		LISTS.write().toggle(world.tab, id, &shown);
	}
}

/// Starts `action` on `target`, or asks first when it can't be undone.
pub fn act(here: Here, action: Action, target: &Target) {
	let world = here.peek().clone();
	if !LISTS.peek().idle() {
		return;
	}
	let tasks: Vec<Event> = match target {
		Target::Task(id) => world.listed.iter().filter(|task| task.id == *id).collect(),
		Target::Picked => {
			let lists = LISTS.peek();
			let shown = world.shown();
			if lists.picks(world.tab, &shown) == 0 {
				return;
			}
			lists.selection.picked(&shown)
		}
		Target::Tasks(ids) => world
			.listed
			.iter()
			.filter(|task| ids.contains(&task.id))
			.collect(),
	}
	.into_iter()
	.filter(|task| bulk::selectable(task))
	.cloned()
	.collect();
	LISTS.write().menu = None;
	if tasks.is_empty() {
		return;
	}
	let picked: Vec<&Event> = tasks.iter().collect();
	let asks = action == Action::Delete
		|| (tasks.len() > 1 && !Undo::possible(&picked, &action, |task| world.home(task)));
	if asks {
		LISTS.write().pending = Some(Pending::new(action, &picked));
		return;
	}
	write(world, action, tasks);
}

/// Accepts the warning. If the list changed under it, the warning is counted
/// again and stays up, and nothing is written.
pub fn confirm(here: Here) {
	let world = here.peek().clone();
	if !LISTS.peek().idle() {
		return;
	}
	let Some(mut pending) = LISTS.write().pending.take() else {
		return;
	};
	let listed: Vec<&Event> = world.listed.iter().collect();
	let tasks: Option<Vec<Event>> = pending
		.confirm(&listed)
		.map(|tasks| tasks.into_iter().cloned().collect());
	match tasks {
		Some(tasks) => write(world, pending.action, tasks),
		None if pending.count() == 0 => {
			LISTS.write().error = Some("Those tasks are no longer in this list".into());
		}
		None => LISTS.write().pending = Some(pending),
	}
}

/// Applies the form that edits every picked task.
pub fn apply_form(here: Here) {
	let edit = LISTS.peek().form.as_ref().map(EditForm::edit);
	match edit {
		Some(Ok(edit)) => act(here, Action::Edit(edit), &Target::Picked),
		Some(Err(error)) => LISTS.write().form_error = Some(error),
		None => {}
	}
}

/// Records what finishing or reopening a task planned from a habit means for
/// that habit.
fn record_habits(report: &Report) {
	for saved in report
		.done
		.iter()
		.filter_map(|(_, changed)| changed.first())
	{
		crate::habits::record_completion(saved);
	}
}

/// Writes `action` to every task on a worker. The work goes on whatever page
/// is opened meanwhile.
fn write(world: World, action: Action, tasks: Vec<Event>) {
	if action == Action::Complete {
		crate::motion::ticked(true, false);
	}
	LISTS.write().start(world.tab, Some(&action), &tasks);
	let mut revision = world.revision;
	spawn_forever(async move {
		let originals = tasks.clone();
		let ran = action.clone();
		let (mut writer, _) = world.writer();
		let report = worker(move || {
			let report = bulk::run(tasks, &ran, &mut writer);
			if matches!(ran, Action::Complete | Action::Ignore) {
				record_habits(&report);
			}
			Ok(report)
		})
		.await;
		LISTS.write().finish(&report);
		match report {
			Ok(report) => {
				let summary = report.summary(&action, day::today(&world.context.settings));
				if !report.failed.is_empty() {
					LISTS.write().error = Some(summary);
				} else if action.moves() || !LISTS.peek().on_cards(world.tab) {
					let undo = Undo::of(&originals, &action, &report, |task| world.home(task));
					say(summary, undo);
				}
				LISTS.write().unpick();
			}
			Err(message) => LISTS.write().error = Some(message),
		}
		revision += 1;
	});
}

/// Finishes a task that can't be picked, such as a habit's, or opens a
/// finished one again.
pub fn tick(here: Here, task: Event) {
	if !LISTS.peek().idle() || task.details.sending {
		return;
	}
	crate::motion::ticked(!task.completed, task.details.habit);
	let world = here.peek().clone();
	let mut revision = world.revision;
	LISTS
		.write()
		.start(world.tab, None, std::slice::from_ref(&task));
	spawn_forever(async move {
		let title = task.title.clone();
		let report = worker(move || {
			let saved = crate::editor::toggle_completion(&task)?;
			let mut report = Report::default();
			report.titles.push(title);
			report.done.push((task.id, vec![saved]));
			record_habits(&report);
			Ok(report)
		})
		.await;
		LISTS.write().finish(&report);
		if let Err(message) = report {
			LISTS.write().error = Some(message);
		}
		revision += 1;
	});
}

/// Puts back what the last action changed.
pub fn undo(here: Here) {
	if !LISTS.peek().idle() {
		return;
	}
	let Some(undo) = LISTS.write().notice.take().and_then(|notice| notice.undo) else {
		return;
	};
	crate::motion::cue(zenosyne_core::motion::Cue::Undo);
	let world = here.peek().clone();
	let mut revision = world.revision;
	let tasks: Vec<Event> = undo
		.tasks(&world.context.events)
		.into_iter()
		.cloned()
		.collect();
	{
		let mut lists = LISTS.write();
		lists.start(world.tab, None, &tasks);
		// A card put back is dealt again, though its list is yet to be read.
		lists.away.clear();
	}
	spawn_forever(async move {
		let (mut writer, events) = world.writer();
		let report = worker(move || {
			let report = undo.run(&events, &mut writer);
			record_habits(&report);
			Ok(report)
		})
		.await;
		LISTS.write().finish(&report);
		match report {
			Ok(report) if !report.failed.is_empty() => {
				LISTS.write().error = Some(format!("Could not undo {}", report.failures()));
			}
			Ok(_) => {}
			Err(message) => LISTS.write().error = Some(message),
		}
		revision += 1;
	});
}

/// Adds the task typed into the field.
pub fn add(here: Here) {
	let world = here.peek().clone();
	let task = world.quick();
	if task.title.trim().is_empty() || LISTS.peek().adding {
		return;
	}
	{
		let mut lists = LISTS.write();
		lists.adding = true;
		lists.notice = None;
		lists.error = None;
	}
	let settings = world.context.settings.clone();
	let mut revision = world.revision;
	spawn_forever(async move {
		let result = worker(move || task_input::add(&settings, task)).await;
		LISTS.write().adding = false;
		match result {
			Ok(event) => {
				crate::motion::cue(zenosyne_core::motion::Cue::Add);
				LISTS.write().queries.remove(&world.tab);
				let due = task_list::planned_day(&event, 0);
				let today = day::today(&world.context.settings);
				say(
					task_list::added(&event.title, due, today),
					Some(Undo::added(&event)),
				);
			}
			Err(message) => LISTS.write().error = Some(message),
		}
		revision += 1;
	});
}

/// The card on top was dragged off by `dx` pixels: to the right it is done,
/// to the left it is skipped.
pub fn swiped(here: Here, dx: f64) {
	let world = here.peek().clone();
	let top = LISTS
		.peek()
		.deck(world.tab, &world.listed)
		.first()
		.map(|task| task.id.clone());
	let Some(top) = top.filter(|_| LISTS.peek().idle()) else {
		return;
	};
	LISTS.write().dragged = dx;
	if dx > 0.0 {
		act(here, Action::Complete, &Target::Task(top));
	} else {
		LISTS.write().skip(world.tab, &world.listed);
	}
	LISTS.write().dragged = 0.0;
}

/// Sets one detail of the card on top.
pub fn set(here: Here, id: &str, edit: Edit) {
	act(here, Action::Edit(edit), &Target::Task(id.to_owned()));
}

/// What to change on every picked task.
#[component]
pub fn EditFields(
	form: EditForm,
	count: usize,
	busy: bool,
	config: Signal<Config>,
	error: Option<String>,
	on_change: EventHandler<EditForm>,
	on_apply: EventHandler<()>,
	on_cancel: EventHandler<()>,
) -> Element {
	let tasks = bulk::tasks_label(count);
	let projects: Vec<(u64, String)> = config
		.read()
		.projects
		.sorted_paths()
		.into_iter()
		.map(|(project, path)| (project.id, path))
		.collect();
	let changed = form.clone();
	let value = match form.field {
		Field::Project => {
			let values = form.clone();
			rsx! {
				select {
					class: "client-input",
					aria_label: "Project",
					onchange: move |event: FormEvent| {
						let mut values = values.clone();
						values.project = event.value().parse().ok();
						on_change.call(values);
					},
					option { value: "", selected: form.project.is_none(), "No project" }
					for (id, path) in projects {
						option { key: "{id}", value: "{id}", selected: form.project == Some(id), "{path}" }
					}
				}
			}
		}
		Field::Priority => {
			let values = form.clone();
			rsx! {
				select {
					class: "client-input",
					aria_label: "Priority",
					onchange: move |event: FormEvent| {
						let mut values = values.clone();
						if let Some(priority) = Priority::ALL
							.into_iter()
							.find(|priority| priority.label() == event.value())
						{
							values.priority = priority;
						}
						on_change.call(values);
					},
					for priority in Priority::ALL {
						option {
							key: "{priority.label()}",
							value: "{priority.label()}",
							selected: form.priority == priority,
							"{priority.label()}"
						}
					}
				}
			}
		}
		Field::Estimate => {
			let values = form.clone();
			rsx! {
				input {
					class: "client-input",
					r#type: "number",
					inputmode: "numeric",
					min: "1",
					max: "{bulk::MAX_ESTIMATE_MINUTES}",
					placeholder: "Minutes",
					aria_label: "Estimate in minutes",
					value: "{form.estimate}",
					oninput: move |event| {
						let mut values = values.clone();
						values.estimate = event.value();
						on_change.call(values);
					},
				}
			}
		}
		Field::Day => {
			let values = form.clone();
			rsx! {
				input {
					class: "client-input",
					r#type: "date",
					aria_label: "Day",
					value: "{form.day}",
					oninput: move |event| {
						let mut values = values.clone();
						values.day = event.value();
						on_change.call(values);
					},
				}
			}
		}
		Field::Inbox => rsx! { p { class: "hint", "Back to the Inbox, to be triaged again" } },
		Field::Backlog => {
			let values = form.clone();
			rsx! {
				select {
					class: "client-input",
					aria_label: "Plan for",
					onchange: move |event: FormEvent| {
						let mut values = values.clone();
						if let Some(section) = BacklogSection::ALL
							.into_iter()
							.find(|section| section.label() == event.value())
						{
							values.section = section;
						}
						on_change.call(values);
					},
					for section in BacklogSection::ALL {
						option {
							key: "{section.label()}",
							value: "{section.label()}",
							selected: form.section == section,
							"{section.label()}"
						}
					}
				}
			}
		}
	};
	rsx! {
		div { class: "bulk-form",
			Back { undo: on_cancel }
			label { class: "plan-sort",
				span { "Edit {tasks}" }
				select {
					class: "client-input",
					aria_label: "What to change",
					onchange: move |event: FormEvent| {
						if let Some(field) = Field::named(&event.value()) {
							let mut values = changed.clone();
							values.field = field;
							on_change.call(values);
						}
					},
					for field in Field::ALL {
						option {
							key: "{field.label()}",
							value: "{field.label()}",
							selected: form.field == field,
							"{field.label()}"
						}
					}
				}
			}
			{value}
			if let Some(message) = error {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			div { class: "editor-row",
				button {
					class: "btn primary editor-grow",
					disabled: busy,
					onclick: move |_| on_apply.call(()),
					"Apply to {tasks}"
				}
				button { class: "btn editor-grow", onclick: move |_| on_cancel.call(()), "Cancel" }
			}
		}
	}
}

/// The "are you sure" over the list while a bulk action waits to go ahead. It
/// names how many tasks will change, in its title and on its button, and
/// lists them. Tapping outside the card puts it away without changing any.
#[component]
pub fn BulkWarning(
	pending: Pending,
	config: Signal<Config>,
	busy: bool,
	on_cancel: EventHandler<()>,
	on_confirm: EventHandler<()>,
) -> Element {
	let warning = pending.warning(&config.read().projects);
	let count = pending.count();
	let titles: Vec<String> = pending.titles.iter().take(TITLES_LISTED).cloned().collect();
	let more = count.saturating_sub(TITLES_LISTED);
	let confirm_class = if warning.destructive {
		"btn danger editor-grow"
	} else {
		"btn primary editor-grow"
	};
	rsx! {
		div { class: "modal-backdrop bulk-backdrop", onclick: move |_| on_cancel.call(()),
			Back { undo: on_cancel }
			div {
				class: "modal bulk-warning",
				role: "alertdialog",
				aria_modal: "true",
				aria_labelledby: "bulk-warning-title",
				aria_describedby: "bulk-warning-detail",
				onclick: move |event| event.stop_propagation(),
				div { class: "bulk-warning-body",
					h3 { id: "bulk-warning-title", class: "modal-title", "{warning.title}" }
					if pending.recounted {
						p { class: "editor-error", role: "alert",
							"The list changed while this was open, so the count above is new."
						}
					}
					p { id: "bulk-warning-detail", "{warning.detail}" }
					ul { class: "bulk-titles",
						for (index, title) in titles.into_iter().enumerate() {
							li { key: "{index}", "{title}" }
						}
						if more > 0 {
							li { class: "hint", "and {more} more" }
						}
					}
					div { class: "editor-row",
						button { class: "btn editor-grow", onclick: move |_| on_cancel.call(()), "Cancel" }
						button {
							class: "{confirm_class}",
							disabled: busy || count == 0,
							onclick: move |_| on_confirm.call(()),
							"{warning.confirm}"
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
	use zenosyne_core::calendar;

	fn task(id: &str, title: &str) -> Event {
		let start = calendar::at_clock(tb::UNDATED, 0, 0);
		Event {
			all_day: true,
			..Event::new(
				format!("task:{id}"),
				"tasks:inbox",
				title,
				start,
				start + chrono::Duration::days(1),
			)
		}
	}

	fn tasks() -> Vec<Event> {
		["File the receipt", "Call the plumber", "Renew the passport"]
			.iter()
			.enumerate()
			.map(|(index, title)| task(&index.to_string(), title))
			.collect()
	}

	fn titles<'a>(tasks: &[&'a Event]) -> Vec<&'a str> {
		tasks.iter().map(|task| task.title.as_str()).collect()
	}

	fn report(tasks: &[Event], wrote: bool) -> Report {
		let mut report = Report::default();
		for task in tasks {
			if wrote {
				let mut saved = task.clone();
				saved.completed = true;
				report.done.push((task.id.clone(), vec![saved]));
				report.titles.push(task.title.clone());
			} else {
				report.failed.push(bulk::Failure {
					id: task.id.clone(),
					title: task.title.clone(),
					error: "offline".into(),
				});
			}
		}
		report
	}

	fn warning(pending: Pending) -> String {
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			pending: Pending,
		}
		#[allow(non_snake_case)]
		fn Harness(props: Props) -> Element {
			let config = use_signal(Config::default);
			rsx! {
				BulkWarning {
					pending: props.pending.clone(),
					config,
					busy: false,
					on_cancel: |_| {},
					on_confirm: |_| {},
				}
			}
		}
		let mut dom = VirtualDom::new_with_props(Harness, Props { pending });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn picks_stay_with_their_list_and_the_last_one_carries_the_actions() {
		let shown = tasks();
		let refs: Vec<&Event> = shown.iter().collect();
		let mut lists = Lists::default();
		lists.toggle(TaskTab::Inbox, "task:0", &refs);
		lists.toggle(TaskTab::Inbox, "task:2", &refs);
		assert_eq!(lists.picks(TaskTab::Inbox, &refs), 2);
		assert_eq!(lists.anchor(TaskTab::Inbox), Some("task:2"));
		assert_eq!(lists.picks(TaskTab::Today, &refs), 0);
		assert_eq!(lists.anchor(TaskTab::Today), None);

		lists.toggle(TaskTab::Inbox, "task:2", &refs);
		assert_eq!(lists.anchor(TaskTab::Inbox), Some("task:0"));
		lists.toggle(TaskTab::Today, "task:1", &refs);
		assert!(!lists.picked(TaskTab::Inbox, "task:0"));
	}

	#[test]
	fn only_the_inbox_and_unfinished_have_cards_and_a_search_puts_them_away() {
		let mut lists = Lists::default();
		for tab in TaskTab::ALL {
			lists.show_cards(tab, true);
			let has_cards = matches!(tab, TaskTab::Inbox | TaskTab::Overdue);
			assert_eq!(lists.on_cards(tab), has_cards, "{tab:?}");
		}
		lists.type_in(TaskTab::Inbox, "plumber".into());
		assert!(!lists.on_cards(TaskTab::Inbox));
		assert!(lists.wants_cards(TaskTab::Inbox));
		lists.type_in(TaskTab::Inbox, String::new());
		assert!(lists.on_cards(TaskTab::Inbox));
	}

	#[test]
	fn a_finished_card_goes_off_to_the_right_and_stays_away_until_the_list_is_read() {
		let listed = tasks();
		let mut lists = Lists::default();
		lists.show_cards(TaskTab::Inbox, true);
		lists.dragged = 120.0;
		lists.start(TaskTab::Inbox, Some(&Action::Complete), &listed[..1]);
		let leaving = lists.leaving.clone().unwrap();
		assert!(leaving.right);
		assert_eq!(leaving.from, 120.0);
		assert!(!lists.idle());
		lists.finish(&Ok(report(&listed[..1], true)));
		assert!(lists.idle());
		assert_eq!(lists.finished.len(), 1);
		// The list on show still holds it.
		assert_eq!(
			titles(&lists.deck(TaskTab::Inbox, &listed)),
			["Call the plumber", "Renew the passport"]
		);
		assert!(lists.unsettled(TaskTab::Inbox, &listed[1..]));
		lists.settle(TaskTab::Inbox, &listed[1..]);
		// Once it was gone, it shows again should it come back.
		assert_eq!(lists.deck(TaskTab::Inbox, &listed).len(), 3);
	}

	#[test]
	fn a_card_that_could_not_be_written_is_back_on_top() {
		let listed = tasks();
		let mut lists = Lists::default();
		lists.show_cards(TaskTab::Inbox, true);
		lists.skip(TaskTab::Inbox, &listed);
		lists.start(TaskTab::Inbox, Some(&Action::Complete), &listed[1..2]);
		lists.finish(&Ok(report(&listed[1..2], false)));
		assert_eq!(
			titles(&lists.deck(TaskTab::Inbox, &listed)),
			["Call the plumber", "Renew the passport", "File the receipt"]
		);
		assert!(lists.finished.is_empty());
	}

	#[test]
	fn skipping_goes_left_and_the_last_card_cannot_be_skipped() {
		let listed = tasks();
		let mut lists = Lists::default();
		lists.show_cards(TaskTab::Inbox, true);
		lists.skip(TaskTab::Inbox, &listed);
		assert!(!lists.leaving.as_ref().unwrap().right);
		assert_eq!(
			titles(&lists.deck(TaskTab::Inbox, &listed)),
			["Call the plumber", "Renew the passport", "File the receipt"]
		);
		lists.leaving = None;
		lists.skip(TaskTab::Inbox, &listed[..1]);
		assert!(lists.leaving.is_none());
	}

	#[test]
	fn a_detail_set_on_a_card_leaves_it_on_top() {
		let listed = tasks();
		let mut lists = Lists::default();
		lists.show_cards(TaskTab::Inbox, true);
		let edit = Action::Edit(Edit::Estimate(30));
		lists.start(TaskTab::Inbox, Some(&edit), &listed[1..2]);
		assert!(lists.leaving.is_none());
		assert_eq!(
			lists.deck(TaskTab::Inbox, &listed)[0].title,
			"Call the plumber"
		);
	}

	#[test]
	fn the_warning_says_how_many_will_change_and_lists_them() {
		let shown = tasks();
		let refs: Vec<&Event> = shown.iter().collect();
		let html = warning(Pending::new(bulk::Action::Delete, &refs));
		assert!(html.contains("role=\"alertdialog\""), "{html}");
		assert!(html.contains("Delete 3 tasks?"), "{html}");
		assert!(html.contains(">Delete 3 tasks<"), "{html}");
		assert!(html.contains("Call the plumber"), "{html}");
		assert!(html.contains("btn danger"), "{html}");

		let html = warning(Pending::new(bulk::Action::Ignore, &refs[..1]));
		assert!(html.contains("Ignore 1 task?"), "{html}");
		assert!(html.contains(">Ignore 1 task<"), "{html}");
	}

	#[test]
	fn a_long_warning_sums_up_the_titles_it_does_not_list() {
		let many: Vec<Event> = (0..8)
			.map(|index| task(&index.to_string(), &format!("Chore {index}")))
			.collect();
		let refs: Vec<&Event> = many.iter().collect();
		let html = warning(Pending::new(bulk::Action::Edit(bulk::Edit::Inbox), &refs));
		assert!(html.contains("Change 8 tasks?"), "{html}");
		assert!(html.contains("Chore 4"), "{html}");
		assert!(!html.contains("Chore 5"), "{html}");
		assert!(html.contains("and 3 more"), "{html}");
	}

	#[test]
	fn a_recounted_warning_says_the_list_changed() {
		let shown = tasks();
		let refs: Vec<&Event> = shown.iter().collect();
		let mut pending = Pending::new(bulk::Action::Delete, &refs);
		assert!(pending.confirm(&refs[..2]).is_none());
		let html = warning(pending);
		assert!(html.contains("Delete 2 tasks?"), "{html}");
		assert!(
			html.contains("The list changed while this was open"),
			"{html}"
		);
	}
}

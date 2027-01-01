//! The task lists' own state: the field that finds or adds a task, the tasks
//! picked with Ctrl or Shift, the cards, and what was done to a task along
//! with how to undo it. What can be picked, what each choice writes and what
//! can be undone are shared with the phone; see [`zenosyne_core::task_bulk`]
//! and [`zenosyne_core::task_list`].

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use iced::Task;
use iced::keyboard::{Key, Modifiers, key::Named};
use zenosyne_core::task_bulk::{
	self as bulk, Edit, EditForm, Field, Pending, Report, Selection, Undo,
};
use zenosyne_core::task_input::{self, QuickTask, Token};
use zenosyne_core::task_list::{self, Deck, Finder, Home, TaskListKind};
use zenosyne_core::timeblocking::{BacklogSection, Priority};

use crate::app::{Message, Screen, State};
use crate::blocking;
use crate::calendar::Event;
use crate::timeblocking as tb;

/// How long the bar at the foot of a list says what was done.
const NOTICE: Duration = Duration::from_secs(8);

/// The field at the top of a list, for focusing it.
pub const FIELD: &str = "task-list-field";

fn msg(action: Action) -> Message {
	Message::TaskBulk(action)
}

#[derive(Debug, Clone)]
pub enum Action {
	/// A task was clicked with Ctrl held: pick it, or put it back.
	Toggle(String),
	/// A task was clicked with Shift held: pick every task from the last one
	/// picked to it.
	Range(String),
	/// Pick every task the list shows.
	PickAll,
	/// Put every pick back.
	Clear,
	/// A task was clicked while others were picked: put those back, open it.
	Open(String),
	/// Open or close the form that edits the picked tasks.
	EditForm(bool),
	Field(Field),
	Project(ProjectChoice),
	Priority(PriorityChoice),
	Estimate(String),
	Day(String),
	Section(SectionChoice),
	/// Make the change the form describes.
	Apply,
	/// Do this to these tasks, after a warning if it can't be undone.
	Do(bulk::Action, Target),
	/// The warning was put away without doing anything.
	Cancel,
	/// The warning was accepted.
	Confirm,
	/// The writes to these tasks finished, or the worker died partway and
	/// can't say which it made.
	Done(bulk::Action, Vec<Event>, Option<Report>),
	/// Open a menu, or close it.
	Menu(Option<Menu>),
	/// Put back what the last action changed.
	Undo,
	Undone(Option<Report>),
	/// Put the message away. With a number, only if it is still that one.
	Dismiss(Option<u64>),
	/// Show the list a card at a time, or as a list again.
	Cards(bool),
	/// Put the card on top at the back.
	Skip,
	/// The card that was leaving is gone.
	Landed,
	/// Unfold or fold the tasks finished today.
	Finished(bool),
	/// Move this many tasks down the list, picking those passed or not.
	Focus(i32, bool),
	/// Add what was typed. Unless forced, Enter goes to the first task found
	/// when there is one.
	Add {
		force: bool,
	},
	Added(Screen, Result<Event, String>),
	/// Take this word of the field as part of the title.
	DismissToken(Range<usize>),
	/// A day picked for these tasks, as the date picker gives it.
	PickedDay(Target, String),
}

/// The tasks an action is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
	Task(String),
	Picked,
	/// Those under one heading.
	Tasks(Vec<String>),
}

/// The menus of a task list. Those of a task name it by its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Menu {
	/// Cards and sorting, beside the field.
	View,
	/// The days to move a task to.
	Day(String),
	/// What else can be done to it.
	More(String),
}

/// What the bar at the foot of a list says.
#[derive(Debug, Clone)]
pub struct Notice {
	pub text: String,
	pub undo: Option<Undo>,
	id: u64,
}

/// A card on its way off the pile.
#[derive(Debug, Clone)]
pub struct Leaving {
	/// The task as the card showed it.
	pub task: Event,
	/// Whether it goes off to the right rather than the left.
	pub right: bool,
	pub since: Instant,
}

/// The state of the task list on show, and what each list keeps.
#[derive(Debug, Default)]
pub struct Workspace {
	/// The list the picks were made in. They don't carry over to another.
	screen: Option<Screen>,
	selection: Selection,
	/// The last task picked, which carries the actions for all of them and
	/// which Shift picks from.
	anchor: Option<String>,
	/// The task the arrow keys are on.
	focused: Option<String>,
	pub menu: Option<Menu>,
	pub form: Option<EditForm>,
	pub form_error: Option<String>,
	pub pending: Option<Pending>,
	/// The tasks being written, locked until that is done.
	pub running: Vec<String>,
	pub notice: Option<Notice>,
	notices: u64,
	/// The tasks finished since the app started, by key.
	pub finished: BTreeSet<String>,
	pub finished_open: bool,
	/// The lists shown a card at a time.
	cards: HashSet<Screen>,
	decks: HashMap<Screen, Deck>,
	pub leaving: Option<Leaving>,
	/// The cards taken off the pile whose writes haven't come back, by id. A
	/// deleted one is listed until Google confirms, but not dealt again.
	away: HashSet<String>,
	/// The words of each field that are not keywords after all.
	ignored: HashMap<Screen, Vec<Range<usize>>>,
	pub adding: bool,
}

impl Workspace {
	/// The picks for `screen`, which are none unless they were made there.
	pub fn selection(&self, screen: Screen) -> Option<&Selection> {
		(self.screen == Some(screen)).then_some(&self.selection)
	}

	pub fn picked(&self, screen: Screen, id: &str) -> bool {
		self.selection(screen)
			.is_some_and(|selection| selection.contains(id))
	}

	/// The task that carries the actions for every picked one.
	pub fn anchor(&self, screen: Screen) -> Option<&str> {
		self.selection(screen)?;
		self.anchor.as_deref()
	}

	/// The task the arrow keys are on in `screen`.
	pub fn focused(&self, screen: Screen) -> Option<&str> {
		(self.screen == Some(screen))
			.then_some(self.focused.as_deref())
			.flatten()
	}

	/// Starts the picks over when they were made in another list.
	fn on(&mut self, screen: Screen) -> &mut Selection {
		if self.screen != Some(screen) {
			self.screen = Some(screen);
			self.unpick();
			self.focused = None;
			self.menu = None;
		}
		&mut self.selection
	}

	fn unpick(&mut self) {
		self.selection.clear();
		self.anchor = None;
		self.form = None;
		self.form_error = None;
	}

	/// Says what was done, until the next thing is or a while has passed.
	fn say(&mut self, text: String, undo: Option<Undo>) -> Task<Message> {
		self.notices += 1;
		let id = self.notices;
		self.notice = Some(Notice { text, undo, id });
		blocking::run(|| std::thread::sleep(NOTICE)).map(move |()| msg(Action::Dismiss(Some(id))))
	}
}

/// A project to set, or none, as the edit form's picker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectChoice {
	pub id: Option<u64>,
	pub name: String,
}

impl std::fmt::Display for ProjectChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

pub fn project_choices(state: &State) -> Vec<ProjectChoice> {
	let mut choices = vec![ProjectChoice {
		id: None,
		name: "No project".into(),
	}];
	choices.extend(
		state
			.config
			.projects
			.sorted_paths()
			.into_iter()
			.map(|(project, path)| ProjectChoice {
				id: Some(project.id),
				name: path,
			}),
	);
	choices
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriorityChoice(pub Priority);

impl PriorityChoice {
	/// P3, P2 then P1: the most urgent last.
	pub const ALL: [Self; 3] = [
		Self(Priority::ALL[0]),
		Self(Priority::ALL[1]),
		Self(Priority::ALL[2]),
	];
}

impl std::fmt::Display for PriorityChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.0.label())
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionChoice(pub BacklogSection);

impl SectionChoice {
	pub fn all() -> Vec<Self> {
		BacklogSection::ALL.into_iter().map(Self).collect()
	}
}

impl std::fmt::Display for SectionChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.0.label())
	}
}

/// Which of the sorted lists `screen` shows.
pub fn kind(screen: Screen) -> Option<TaskListKind> {
	Some(match screen {
		Screen::Overdue => TaskListKind::Unfinished,
		Screen::Inbox => TaskListKind::Inbox,
		Screen::Today => TaskListKind::Today,
		Screen::Backlog => TaskListKind::Backlog,
		_ => return None,
	})
}

/// Every task a task list holds, before its field narrows it, in the order
/// it is drawn. Screens that aren't task lists hold none.
pub fn listed(state: &State, screen: Screen) -> Vec<&Event> {
	use crate::inbox;
	match screen {
		// Drawn an age at a time.
		Screen::Overdue => task_list::by_age(
			&inbox::unfinished_tasks(state),
			&state.config.calendar,
			crate::clock::now(),
		)
		.into_iter()
		.flat_map(|group| group.tasks)
		.collect(),
		Screen::Inbox => inbox::tasks(state),
		Screen::Today => inbox::today_tasks(state),
		Screen::Triaged => inbox::triaged_tasks(state),
		Screen::Backlog => {
			let mut tasks: Vec<_> = state
				.calendar
				.events
				.iter()
				.filter(|event| {
					event.is_task()
						&& !event.completed
						&& !tb::is_assigned(event)
						&& tb::is_backlog_list(state, &event.calendar_id)
				})
				.collect();
			task_list::sort_backlog(&mut tasks, state.config.calendar.backlog_sort);
			tasks
		}
		_ => Vec::new(),
	}
}

/// The tasks a task list shows: those [`listed`] that its field finds.
pub fn shown(state: &State, screen: Screen) -> Vec<&Event> {
	let finder = finder(state, screen);
	listed(state, screen)
		.into_iter()
		.filter(|task| finder.matches(task))
		.collect()
}

/// The text in a task list's field.
pub fn query(state: &State, screen: Screen) -> &str {
	use crate::inbox::TaskList;
	match screen {
		Screen::Overdue => state.inbox.query(TaskList::Overdue),
		Screen::Inbox => state.inbox.query(TaskList::Inbox),
		Screen::Today => state.inbox.query(TaskList::Today),
		Screen::Triaged => state.inbox.query(TaskList::Triaged),
		Screen::Backlog => &state.timeblocking.backlog_query,
		_ => "",
	}
}

/// The message that a list's field now holds `text`.
pub fn typed(screen: Screen, text: String) -> Message {
	use crate::inbox::{Action, TaskList};
	let list = match screen {
		Screen::Overdue => TaskList::Overdue,
		Screen::Today => TaskList::Today,
		Screen::Triaged => TaskList::Triaged,
		Screen::Backlog => return Message::TimeBlocking(tb::Action::BacklogQuery(text)),
		_ => TaskList::Inbox,
	};
	Message::Inbox(Action::Search(list, text))
}

/// Called before a list's field changes to `text`, so the words that were
/// said not to be keywords keep to their places.
pub(crate) fn retype(state: &mut State, screen: Screen, text: &str) {
	let old = query(state, screen).to_owned();
	let ignored = state.task_bulk.ignored.entry(screen).or_default();
	task_input::remap_ignored(&old, text, ignored);
	state.task_bulk.focused = None;
	state.task_bulk.menu = None;
}

/// The quick-add keywords in a list's field.
pub fn tokens(state: &State, screen: Screen) -> Vec<Token> {
	let ignored = state.task_bulk.ignored.get(&screen);
	task_input::detect(
		query(state, screen),
		crate::inbox::today(),
		&state.config.projects,
	)
	.into_iter()
	.filter(|token| ignored.is_none_or(|ignored| !ignored.contains(&token.range)))
	.collect()
}

/// The task a list's field would add.
pub fn quick(state: &State, screen: Screen) -> QuickTask {
	task_input::quick_task_of(query(state, screen), tokens(state, screen))
}

pub fn finder(state: &State, screen: Screen) -> Finder {
	Finder::new(query(state, screen), &quick(state, screen))
}

/// Whether `screen` shows its tasks a card at a time. Finding one shows the
/// tasks found as a list, and the cards again once the field is cleared.
pub fn cards(state: &State, screen: Screen) -> bool {
	wants_cards(state, screen) && query(state, screen).trim().is_empty()
}

/// Whether the cards were asked for in `screen`.
pub fn wants_cards(state: &State, screen: Screen) -> bool {
	kind(screen).is_some_and(TaskListKind::has_cards) && state.task_bulk.cards.contains(&screen)
}

/// The cards left in `screen`, the one on top first.
pub fn deck(state: &State, screen: Screen) -> Vec<&Event> {
	let tasks: Vec<&Event> = listed(state, screen)
		.into_iter()
		.filter(|task| !state.task_bulk.away.contains(&task.id))
		.collect();
	match state.task_bulk.decks.get(&screen) {
		Some(deck) => deck.order(&tasks),
		None => tasks,
	}
}

/// The tasks finished today, for the end of every list.
pub fn finished(state: &State) -> Vec<&Event> {
	task_list::finished_today(
		&state.calendar.events,
		&state.task_bulk.finished,
		&state.config.calendar,
		crate::clock::now(),
	)
}

/// Which of the app's own lists a task is on.
fn home(state: &State, task: &Event) -> Home {
	if crate::inbox::is_inbox_list(state, &task.calendar_id) {
		return Home::Inbox;
	}
	Home::of(
		&task.calendar_id,
		&state.config.calendar,
		&state.calendar.calendars,
	)
}

/// Whether an action could start now: nothing else is being written.
pub fn idle(state: &State) -> bool {
	state.task_bulk.running.is_empty() && state.task_operations.busy.is_empty()
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let screen = state.screen;
	match action {
		Action::Toggle(id) => {
			let workspace = &mut state.task_bulk;
			workspace.on(screen).toggle(&id);
			workspace.menu = None;
			workspace.focused = Some(id.clone());
			workspace.anchor = Some(id);
			keep_anchor(state, screen);
		}
		Action::Range(id) => range(state, screen, &id),
		Action::PickAll => {
			if cards(state, screen) {
				return Task::none();
			}
			let tasks: Vec<Event> = shown(state, screen).into_iter().cloned().collect();
			state.task_bulk.on(screen).pick_all(&tasks);
			keep_anchor(state, screen);
		}
		Action::Clear => {
			state.task_bulk.on(screen);
			state.task_bulk.unpick();
			state.task_bulk.focused = None;
		}
		Action::Open(id) => {
			state.task_bulk.on(screen);
			state.task_bulk.unpick();
			return Task::done(Message::Event(crate::app::EventMessage::EventOpened(id)));
		}
		Action::EditForm(open) => {
			state.task_bulk.menu = None;
			state.task_bulk.form = open.then(|| state.task_bulk.form.take().unwrap_or_default());
			state.task_bulk.form_error = None;
		}
		Action::Field(field) => form(state, |form| form.field = field),
		Action::Project(choice) => form(state, |form| form.project = choice.id),
		Action::Priority(choice) => form(state, |form| form.priority = choice.0),
		Action::Estimate(value) => form(state, |form| form.estimate = value),
		Action::Day(value) => form(state, |form| form.day = value),
		Action::Section(choice) => form(state, |form| form.section = choice.0),
		Action::Apply => {
			let Some(form) = &state.task_bulk.form else {
				return Task::none();
			};
			match form.edit() {
				Ok(edit) => return act(state, screen, bulk::Action::Edit(edit), Target::Picked),
				Err(error) => state.task_bulk.form_error = Some(error),
			}
		}
		Action::Do(action, target) => return act(state, screen, action, target),
		Action::PickedDay(target, day) => {
			if let Ok(day) = crate::calendar::deadline::parse_date(day.trim()) {
				return act(state, screen, bulk::Action::Edit(Edit::Day(day)), target);
			}
		}
		Action::Cancel => state.task_bulk.pending = None,
		Action::Confirm => {
			if let Some((action, tasks)) = confirm(state, screen) {
				return write(state, screen, action, tasks);
			}
		}
		Action::Done(action, tasks, report) => return done(state, action, &tasks, report),
		Action::Menu(menu) => {
			state.task_bulk.on(screen);
			state.task_bulk.menu = menu;
		}
		Action::Undo => return undo(state),
		Action::Undone(report) => return undone(state, report),
		Action::Dismiss(id) => {
			let notice = &mut state.task_bulk.notice;
			if id.is_none() || notice.as_ref().map(|notice| notice.id) == id {
				*notice = None;
			}
		}
		Action::Cards(on) => {
			state.task_bulk.on(screen);
			state.task_bulk.unpick();
			state.task_bulk.menu = None;
			state.task_bulk.leaving = None;
			if on {
				state.task_bulk.cards.insert(screen);
				state.task_bulk.decks.remove(&screen);
			} else {
				state.task_bulk.cards.remove(&screen);
			}
		}
		Action::Skip => {
			let cards = deck(state, screen);
			if cards.len() > 1 {
				let task = cards[0].clone();
				state.task_bulk.menu = None;
				state.task_bulk.decks.entry(screen).or_default().skip(&task);
				state.task_bulk.leaving = Some(Leaving {
					task,
					right: false,
					since: Instant::now(),
				});
			}
		}
		Action::Landed => state.task_bulk.leaving = None,
		Action::Finished(open) => state.task_bulk.finished_open = open,
		Action::Focus(step, extend) => return focus(state, screen, step, extend),
		Action::Add { force } => return add(state, screen, force),
		Action::Added(screen, result) => return added(state, screen, result),
		Action::DismissToken(range) => {
			state
				.task_bulk
				.ignored
				.entry(screen)
				.or_default()
				.push(range);
		}
	}
	Task::none()
}

fn form(state: &mut State, change: impl FnOnce(&mut EditForm)) {
	if let Some(form) = &mut state.task_bulk.form {
		change(form);
		state.task_bulk.form_error = None;
	}
}

/// Moves the anchor to a task that is still picked, once the one it was on
/// was put back.
fn keep_anchor(state: &mut State, screen: Screen) {
	let workspace = &state.task_bulk;
	let anchored = workspace
		.anchor(screen)
		.is_some_and(|id| workspace.selection.contains(id));
	if anchored {
		return;
	}
	let last = workspace
		.selection
		.picked(&shown(state, screen))
		.last()
		.map(|task| task.id.clone());
	if last.is_none() {
		state.task_bulk.unpick();
	}
	state.task_bulk.anchor = last;
}

/// Picks every task from the anchor to `id`.
fn range(state: &mut State, screen: Screen, id: &str) {
	state.task_bulk.on(screen);
	let from = state
		.task_bulk
		.anchor
		.clone()
		.or_else(|| state.task_bulk.focused.clone())
		.unwrap_or_else(|| id.to_owned());
	let tasks = shown(state, screen);
	let at = |id: &str| tasks.iter().position(|task| task.id == id);
	let Some(to) = at(id) else {
		return;
	};
	let from = at(&from).unwrap_or(to);
	let between: Vec<Event> = tasks[from.min(to)..=from.max(to)]
		.iter()
		.map(|task| (*task).clone())
		.collect();
	let anchor = between
		.iter()
		.find(|task| task.id == id && bulk::selectable(task))
		.map(|task| task.id.clone());
	let workspace = &mut state.task_bulk;
	workspace.selection.pick_all(&between);
	workspace.menu = None;
	workspace.focused = Some(id.to_owned());
	if anchor.is_some() {
		workspace.anchor = anchor;
	}
	keep_anchor(state, screen);
}

/// Moves along the list with the arrow keys.
fn focus(state: &mut State, screen: Screen, step: i32, extend: bool) -> Task<Message> {
	state.task_bulk.on(screen);
	let ids: Vec<String> = shown(state, screen)
		.iter()
		.map(|task| task.id.clone())
		.collect();
	let current = state
		.task_bulk
		.focused
		.as_ref()
		.and_then(|id| ids.iter().position(|other| other == id));
	let next = match current {
		Some(at) => at.saturating_add_signed(step as isize),
		None if step > 0 => 0,
		None => return Task::none(),
	};
	let Some(id) = ids.get(next.min(ids.len().saturating_sub(1))).cloned() else {
		return Task::none();
	};
	// Up from the first task goes back to the field.
	if step < 0 && current == Some(0) {
		state.task_bulk.focused = None;
		return iced::widget::operation::focus(iced::widget::Id::new(FIELD));
	}
	if extend {
		range(state, screen, &id);
	} else {
		state.task_bulk.focused = Some(id.clone());
	}
	Task::batch([
		iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus()),
		crate::ui::reveal_task(&id),
	])
}

/// What a key does in a task list. Keys typed into a field never get here,
/// but for those the field has no use for.
pub fn key(state: &State, key: &Key, modifiers: Modifiers) -> Option<Message> {
	let screen = state.screen;
	if !screen.is_task_list() {
		return None;
	}
	let workspace = &state.task_bulk;
	let picking = workspace
		.selection(screen)
		.is_some_and(|selection| selection.count(&shown(state, screen)) > 0);
	if *key == Key::Named(Named::Escape) {
		return if workspace.menu.is_some() {
			Some(msg(Action::Menu(None)))
		} else if workspace.form.is_some() {
			Some(msg(Action::EditForm(false)))
		} else if picking {
			Some(msg(Action::Clear))
		} else {
			None
		};
	}
	if modifiers.command() {
		return (key.as_ref() == Key::Character("a")).then(|| msg(Action::PickAll));
	}
	if modifiers.alt() || modifiers.logo() {
		return None;
	}
	let on_cards = cards(state, screen);
	let target = if on_cards {
		Target::Task(deck(state, screen).first()?.id.clone())
	} else {
		match key {
			Key::Named(Named::ArrowDown) => {
				return Some(msg(Action::Focus(1, modifiers.shift())));
			}
			Key::Named(Named::ArrowUp) => {
				return Some(msg(Action::Focus(-1, modifiers.shift())));
			}
			_ => {}
		}
		let focused = workspace.focused(screen);
		if picking && focused.is_none_or(|id| workspace.picked(screen, id)) {
			Target::Picked
		} else {
			let id = focused?.to_owned();
			if *key == Key::Named(Named::Enter) {
				return Some(msg(Action::Open(id)));
			}
			Target::Task(id)
		}
	};
	if modifiers.shift() {
		return None;
	}
	let today = crate::inbox::today();
	let action = match key.as_ref() {
		Key::Character("d") => bulk::Action::Complete,
		Key::Character("t") => bulk::Action::Edit(Edit::Day(today)),
		Key::Character("m") => bulk::Action::Edit(Edit::Day(today + chrono::Duration::days(1))),
		Key::Character("b") => bulk::Action::Edit(Edit::Backlog(BacklogSection::Someday)),
		Key::Character("r") if on_cards && screen == Screen::Inbox => {
			bulk::Action::Edit(Edit::Triaged)
		}
		Key::Character("s") | Key::Named(Named::ArrowRight) if on_cards => {
			return Some(msg(Action::Skip));
		}
		_ => return None,
	};
	Some(msg(Action::Do(action, target)))
}

/// Starts `action` on `target`, or asks first when it can't be undone.
fn act(state: &mut State, screen: Screen, action: bulk::Action, target: Target) -> Task<Message> {
	state.task_bulk.menu = None;
	if !idle(state) {
		return Task::none();
	}
	let tasks: Vec<Event> = {
		let listed = listed(state, screen);
		match &target {
			// The card on top takes one change after another without waiting
			// for Google: its writes are sent in the order they were made.
			Target::Task(id) => listed
				.into_iter()
				.filter(|task| task.id == *id && (bulk::selectable(task) || cards(state, screen)))
				.cloned()
				.collect(),
			Target::Picked => {
				let Some(selection) = state.task_bulk.selection(screen) else {
					return Task::none();
				};
				selection
					.picked(&shown(state, screen))
					.into_iter()
					.cloned()
					.collect()
			}
			Target::Tasks(ids) => listed
				.into_iter()
				.filter(|task| ids.contains(&task.id) && bulk::selectable(task))
				.cloned()
				.collect(),
		}
	};
	if tasks.is_empty() {
		return Task::none();
	}
	if action == bulk::Action::Edit(Edit::Triaged)
		&& let Some(error) = tasks
			.iter()
			.find_map(|task| tb::triage_error(state, &task.id))
	{
		return state.task_bulk.say(error, None);
	}
	let picked: Vec<&Event> = tasks.iter().collect();
	let asks = action == bulk::Action::Delete
		|| (tasks.len() > 1 && !Undo::possible(&picked, &action, |task| home(state, task)));
	if asks {
		let pending = Pending::new(action, &picked);
		state.task_bulk.pending = Some(pending);
		return Task::none();
	}
	lock(state, &tasks);
	write(state, screen, action, tasks)
}

/// Marks `tasks` as being written.
fn lock(state: &mut State, tasks: &[Event]) {
	state.task_bulk.running = tasks.iter().map(|task| task.id.clone()).collect();
	state.task_bulk.notice = None;
	state.calendar.error = None;
	state.task_operations.revision += 1;
	for task in tasks {
		state.task_operations.busy.insert(task.id.clone());
	}
}

/// What accepting the warning writes, when the tasks it counted are still
/// exactly those listed. If the list changed under it, the warning is
/// counted again and stays up, and nothing is written.
pub(crate) fn confirm(state: &mut State, screen: Screen) -> Option<(bulk::Action, Vec<Event>)> {
	if !idle(state) {
		return None;
	}
	let mut pending = state.task_bulk.pending.take()?;
	let tasks: Option<Vec<Event>> = pending
		.confirm(&listed(state, screen))
		.map(|tasks| tasks.into_iter().cloned().collect());
	let Some(tasks) = tasks else {
		if pending.count() == 0 {
			state.calendar.error = Some("Those tasks are no longer in this list".into());
		} else {
			state.task_bulk.pending = Some(pending);
		}
		return None;
	};
	lock(state, &tasks);
	Some((pending.action, tasks))
}

/// What a worker needs to write tasks as acting on each alone would.
fn writer(state: &State) -> impl FnOnce() -> (bulk::GoogleWriter, Vec<Event>) + Send + 'static {
	let settings = state.config.calendar.clone();
	let blocks: Vec<Event> = state
		.calendar
		.events
		.iter()
		.filter(|event| tb::is_block(event, &settings))
		.cloned()
		.collect();
	let events = state.calendar.events.clone();
	move || (bulk::GoogleWriter::new(settings, blocks, &events), events)
}

/// Writes `action` to every task on a worker.
fn write(
	state: &mut State,
	screen: Screen,
	action: bulk::Action,
	tasks: Vec<Event>,
) -> Task<Message> {
	if cards(state, screen)
		&& let [task] = tasks.as_slice()
	{
		let deck = state.task_bulk.decks.entry(screen).or_default();
		if action.moves() {
			deck.pass(task);
			state.task_bulk.away.insert(task.id.clone());
			state.task_bulk.leaving = Some(Leaving {
				task: task.clone(),
				right: task_list::leaves_right(&action),
				since: Instant::now(),
			});
		} else {
			deck.hold(task);
		}
	}
	let writer = writer(state);
	let ran = action.clone();
	let originals = tasks.clone();
	blocking::run(move || {
		let (mut writer, _) = writer();
		Some(bulk::run(tasks, &ran, &mut writer))
	})
	.map(move |report| msg(Action::Done(action.clone(), originals.clone(), report)))
}

/// Unlocks what was being written, and says so when the worker died before
/// it could say what it did.
fn unlock(state: &mut State, report: Option<Report>) -> Option<Report> {
	let running = std::mem::take(&mut state.task_bulk.running);
	for id in &running {
		state.task_operations.busy.remove_task(id);
		state.task_bulk.away.remove(id);
	}
	state.task_operations.revision += 1;
	if report.is_none() {
		state.calendar.error = Some(format!(
			"{}. Some of the {} may not have changed.",
			blocking::WorkerFailed,
			bulk::tasks_label(running.len())
		));
		state.task_bulk.unpick();
	}
	report
}

fn done(
	state: &mut State,
	action: bulk::Action,
	originals: &[Event],
	report: Option<Report>,
) -> Task<Message> {
	let Some(report) = unlock(state, report) else {
		return crate::app::refresh_week_after_write(state);
	};
	if action == bulk::Action::Delete && cards(state, state.screen) {
		let deleted = report.done.iter().map(|(id, _)| id.clone());
		state.task_bulk.away.extend(deleted);
	}
	// Tasks are no longer worked on once they are finished, ignored or gone.
	if matches!(
		action,
		bulk::Action::Complete | bulk::Action::Ignore | bulk::Action::Delete
	) {
		let now = crate::clock::utc_now();
		for (id, _) in &report.done {
			if let Some(task) = state.calendar.event(id) {
				let key = tb::task_key(task);
				state.config.task_work.stop(&key, now);
			}
		}
		state.work_tracking.work_now = Some(now);
	}
	// A task that has gone elsewhere takes its details with it.
	if action.moves()
		&& let Some(open) = state.calendar.open_event.as_ref()
		&& report.done.iter().any(|(id, _)| id == open)
	{
		state.calendar.open_event = None;
	}
	let undo = Undo::of(originals, &action, &report, |task| home(state, task));
	let mut tasks = apply(
		state,
		&report,
		!matches!(action, bulk::Action::Edit(_)),
		originals,
	);
	// A deleted task stays in view, locked like an edit on its way, until
	// Google confirms; see `Overlay::apply`.
	let summary = report.summary(&action, crate::inbox::today());
	if report.failed.is_empty() {
		tasks.push(state.task_bulk.say(summary, undo));
	} else {
		log::warn!("{summary}");
		state.calendar.error = Some(summary);
	}
	// Changing a card says enough by itself.
	if !action.moves() && cards(state, state.screen) {
		state.task_bulk.notice = None;
	}
	state.task_bulk.unpick();
	tasks.push(crate::app::queue_save(state));
	tasks.push(crate::app::refresh_week_after_write(state));
	Task::batch(tasks)
}

/// Shows what `report` says was written. `status` is whether the tasks were
/// finished, ignored or opened again, rather than edited.
fn apply(
	state: &mut State,
	report: &Report,
	status: bool,
	originals: &[Event],
) -> Vec<Task<Message>> {
	let mut tasks = Vec::new();
	for (id, changed) in &report.done {
		if status {
			let Some(saved) = changed.first() else {
				continue;
			};
			if let Some(event) = state.calendar.event_mut(id) {
				*event = saved.clone();
			}
			state.calendar.replace_task(id, saved);
			let key = tb::task_key(saved);
			let finished = tb::task_status(saved) == tb::TaskStatus::Completed;
			if finished {
				state.task_bulk.finished.insert(key);
			} else {
				state.task_bulk.finished.remove(&key);
			}
			// A habit planned as a task counts as done that day, or no longer.
			let was = originals
				.iter()
				.find(|task| task.id == *id)
				.is_some_and(|task| tb::task_status(task) == tb::TaskStatus::Completed);
			if was != finished {
				tasks.push(crate::habits::record_occurrence(state, saved));
			}
			continue;
		}
		for (index, event) in changed.iter().enumerate() {
			let key = if index == 0 { id } else { &event.id };
			tasks.push(crate::task_operations::apply_result(
				state,
				key.clone().into(),
				Ok(event.clone()),
				None,
			));
		}
	}
	tasks
}

/// Puts back what the last action changed.
fn undo(state: &mut State) -> Task<Message> {
	if !idle(state) {
		return Task::none();
	}
	let Some(undo) = state.task_bulk.notice.take().and_then(|notice| notice.undo) else {
		return Task::none();
	};
	let tasks: Vec<Event> = undo
		.tasks(&state.calendar.events)
		.into_iter()
		.cloned()
		.collect();
	lock(state, &tasks);
	let writer = writer(state);
	blocking::run(move || {
		let (mut writer, events) = writer();
		Some(undo.run(&events, &mut writer))
	})
	.map(|report| msg(Action::Undone(report)))
}

fn undone(state: &mut State, report: Option<Report>) -> Task<Message> {
	let Some(report) = unlock(state, report) else {
		return crate::app::refresh_week_after_write(state);
	};
	let before: Vec<Event> = report
		.done
		.iter()
		.filter_map(|(id, _)| state.calendar.event(id).cloned())
		.collect();
	// Only a task's status is put back as one; a task keeps the status it had
	// through any other change.
	let status = report.done.iter().all(|(id, changed)| {
		changed.first().is_some_and(|saved| {
			before
				.iter()
				.any(|task| task.id == *id && task.completed != saved.completed)
		})
	});
	let mut tasks = apply(state, &report, status, &before);
	if !report.failed.is_empty() {
		let error = format!("Could not undo {}", report.failures());
		log::warn!("{error}");
		state.calendar.error = Some(error);
	}
	tasks.push(crate::app::refresh_week_after_write(state));
	Task::batch(tasks)
}

/// Adds the task typed into `screen`'s field.
fn add(state: &mut State, screen: Screen, force: bool) -> Task<Message> {
	let text = query(state, screen).trim().to_owned();
	if text.is_empty() || state.task_bulk.adding {
		return Task::none();
	}
	if !force && !finder(state, screen).is_empty() && !shown(state, screen).is_empty() {
		state.task_bulk.on(screen).clear();
		state.task_bulk.focused = None;
		return focus(state, screen, 1, false);
	}
	let task = quick(state, screen);
	if task.title.trim().is_empty() {
		return Task::none();
	}
	// A link is read for its title and details, which the form shows.
	if crate::integrations::recognize(&text).is_some() {
		let clear = crate::app::update(state, typed(screen, String::new()));
		let open = crate::inbox::update(state, crate::inbox::Action::NewTask);
		let title = crate::inbox::update(state, crate::inbox::Action::Title(text));
		return Task::batch([clear, open, title]);
	}
	state.task_bulk.adding = true;
	state.task_bulk.notice = None;
	state.calendar.error = None;
	let settings = state.config.calendar.clone();
	blocking::run(move || task_input::add(&settings, task)).map(move |result| {
		msg(Action::Added(
			screen,
			result.map_err(|error| error.to_string()),
		))
	})
}

fn added(state: &mut State, screen: Screen, result: Result<Event, String>) -> Task<Message> {
	state.task_bulk.adding = false;
	let event = match result {
		Ok(event) => event,
		Err(error) => {
			log::warn!("could not add the task: {error}");
			state.calendar.error = Some(error);
			return Task::none();
		}
	};
	let clear = crate::app::update(state, typed(screen, String::new()));
	state.task_bulk.ignored.remove(&screen);
	crate::inbox::note_list(state, &event);
	state.calendar.replace_task(&event.id, &event);
	let today = crate::inbox::today();
	let due: Option<NaiveDate> = task_list::planned_day(&event, 0);
	let text = task_list::added(&event.title, due, today);
	let say = state.task_bulk.say(text, Some(Undo::added(&event)));
	Task::batch([clear, say, crate::app::refresh_week_after_write(state)])
}

#[cfg(test)]
mod tests;

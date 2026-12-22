//! Picking several tasks in a task list, then editing, ignoring or deleting
//! them together after a warning that says how many will change. What can be
//! picked, what the warning says and what each choice writes are shared with
//! the phone; see [`zenosyne_core::task_bulk`].

use iced::Task;
use zenosyne_core::task_bulk::{self as bulk, EditForm, Field, Pending, Report, Selection};
use zenosyne_core::timeblocking::{BacklogSection, Priority};

use crate::app::{Message, Screen, State};
use crate::blocking;
use crate::calendar::Event;
use crate::calendar::search::TextQuery;
use crate::timeblocking as tb;

fn msg(action: Action) -> Message {
	Message::TaskBulk(action)
}

#[derive(Debug, Clone)]
pub enum Action {
	/// A task's box was ticked or unticked.
	Toggle(String),
	/// Pick every task the list shows.
	PickAll,
	/// Put every pick back.
	Clear,
	/// Open or close the form that edits the picked tasks.
	EditForm(bool),
	Field(Field),
	Project(ProjectChoice),
	Priority(PriorityChoice),
	Estimate(String),
	Day(String),
	Section(SectionChoice),
	/// Show the warning for doing this to the picked tasks.
	Request(Kind),
	/// The warning was put away without doing anything.
	Cancel,
	/// The warning was accepted.
	Confirm,
	/// The writes finished, or the worker died partway and can't say which
	/// it made.
	Done(bulk::Action, Option<Report>),
}

/// What the bar offers to do to the picked tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	/// What the edit form describes.
	Edit,
	Ignore,
	Delete,
}

/// The picks in the task list on show, and the warning or writes under way.
#[derive(Debug, Default)]
pub struct Workspace {
	/// The list the picks were made in. They don't carry over to another.
	screen: Option<Screen>,
	selection: Selection,
	pub form: Option<EditForm>,
	pub form_error: Option<String>,
	pub pending: Option<Pending>,
	/// The tasks the accepted action is writing, locked until it is done.
	pub running: Vec<String>,
	/// What the last action did, shown above the list until the next pick.
	pub notice: Option<String>,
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

	/// Starts the picks over when they were made in another list.
	fn on(&mut self, screen: Screen) -> &mut Selection {
		if self.screen != Some(screen) {
			self.screen = Some(screen);
			self.selection.clear();
			self.form = None;
			self.form_error = None;
		}
		&mut self.selection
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

/// Every task a task list holds, before its search narrows it, in the order
/// it is drawn. Screens that aren't task lists hold none.
pub fn listed(state: &State, screen: Screen) -> Vec<&Event> {
	use crate::inbox;
	match screen {
		Screen::Overdue => inbox::unfinished_tasks(state),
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
			tasks.sort_by_key(|event| tb::backlog_order(event));
			// Drawn a horizon at a time.
			tasks.sort_by_key(|event| {
				let section = tb::metadata(event).backlog_section;
				tb::BacklogSection::ALL
					.iter()
					.position(|other| *other == section)
			});
			tasks
		}
		_ => Vec::new(),
	}
}

/// The tasks a task list shows: those [`listed`] that its search matches.
pub fn shown(state: &State, screen: Screen) -> Vec<&Event> {
	let query = TextQuery::new(query(state, screen));
	listed(state, screen)
		.into_iter()
		.filter(|task| query.matches(task))
		.collect()
}

/// The text in a task list's search box.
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

/// Whether a bulk action could start now: nothing else is being written.
pub fn idle(state: &State) -> bool {
	state.task_bulk.running.is_empty() && state.task_operations.busy.is_empty()
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let screen = state.screen;
	match action {
		Action::Toggle(id) => {
			state.task_bulk.notice = None;
			state.task_bulk.on(screen).toggle(&id);
		}
		Action::PickAll => {
			state.task_bulk.notice = None;
			let ids: Vec<Event> = shown(state, screen).into_iter().cloned().collect();
			state.task_bulk.on(screen).pick_all(&ids);
		}
		Action::Clear => {
			state.task_bulk.on(screen).clear();
			state.task_bulk.form = None;
			state.task_bulk.form_error = None;
		}
		Action::EditForm(open) => {
			state.task_bulk.form = open.then(|| state.task_bulk.form.take().unwrap_or_default());
			state.task_bulk.form_error = None;
		}
		Action::Field(field) => form(state, |form| form.field = field),
		Action::Project(choice) => form(state, |form| form.project = choice.id),
		Action::Priority(choice) => form(state, |form| form.priority = choice.0),
		Action::Estimate(value) => form(state, |form| form.estimate = value),
		Action::Day(value) => form(state, |form| form.day = value),
		Action::Section(choice) => form(state, |form| form.section = choice.0),
		Action::Request(kind) => request(state, screen, kind),
		Action::Cancel => state.task_bulk.pending = None,
		Action::Confirm => {
			if let Some((action, tasks)) = confirm(state, screen) {
				return write(state, action, tasks);
			}
		}
		Action::Done(action, report) => return done(state, action, report),
	}
	Task::none()
}

fn form(state: &mut State, change: impl FnOnce(&mut EditForm)) {
	if let Some(form) = &mut state.task_bulk.form {
		change(form);
		state.task_bulk.form_error = None;
	}
}

/// Opens the warning for `kind` over the picked tasks the list shows.
fn request(state: &mut State, screen: Screen, kind: Kind) {
	if !idle(state) {
		return;
	}
	let action = match kind {
		Kind::Edit => {
			let Some(form) = &state.task_bulk.form else {
				return;
			};
			match form.edit() {
				Ok(edit) => bulk::Action::Edit(edit),
				Err(error) => {
					state.task_bulk.form_error = Some(error);
					return;
				}
			}
		}
		Kind::Ignore => bulk::Action::Ignore,
		Kind::Delete => bulk::Action::Delete,
	};
	let Some(selection) = state.task_bulk.selection(screen) else {
		return;
	};
	let shown = shown(state, screen);
	let picked = selection.picked(&shown);
	if picked.is_empty() {
		return;
	}
	let pending = Pending::new(action, &picked);
	state.task_bulk.pending = Some(pending);
}

/// What accepting the warning writes, when the tasks it counted are still
/// exactly those picked. If the list changed under it, the warning is
/// counted again and stays up, and nothing is written.
pub(crate) fn confirm(state: &mut State, screen: Screen) -> Option<(bulk::Action, Vec<Event>)> {
	if !idle(state) {
		return None;
	}
	let mut pending = state.task_bulk.pending.take()?;
	let tasks: Option<Vec<Event>> = pending
		.confirm(&shown(state, screen))
		.map(|tasks| tasks.into_iter().cloned().collect());
	let Some(tasks) = tasks else {
		if pending.count() == 0 {
			state.task_bulk.notice = Some("The picked tasks are no longer in this list".into());
		} else {
			state.task_bulk.pending = Some(pending);
		}
		return None;
	};
	state.task_bulk.running = tasks.iter().map(|task| task.id.clone()).collect();
	state.task_bulk.notice = None;
	state.calendar.error = None;
	state.task_operations.revision += 1;
	for task in &tasks {
		state.task_operations.busy.insert(task.id.clone());
	}
	Some((pending.action, tasks))
}

/// Writes `action` to every task on a worker, as acting on each alone would.
fn write(state: &mut State, action: bulk::Action, tasks: Vec<Event>) -> Task<Message> {
	let settings = state.config.calendar.clone();
	let blocks: Vec<Event> = state
		.calendar
		.events
		.iter()
		.filter(|event| tb::is_block(event, &settings))
		.cloned()
		.collect();
	let events = state.calendar.events.clone();
	let ran = action.clone();
	blocking::run(move || {
		let mut writer = bulk::GoogleWriter::new(settings, blocks, &events);
		Some(bulk::run(tasks, &ran, &mut writer))
	})
	.map(move |report| msg(Action::Done(action.clone(), report)))
}

fn done(state: &mut State, action: bulk::Action, report: Option<Report>) -> Task<Message> {
	// Every task written is unlocked, even if the worker died partway.
	let running = std::mem::take(&mut state.task_bulk.running);
	for id in &running {
		state.task_operations.busy.remove_task(id);
	}
	state.task_operations.revision += 1;
	let Some(report) = report else {
		state.calendar.error = Some(format!(
			"{}. Some of the {} may not have changed.",
			blocking::WorkerFailed,
			bulk::tasks_label(running.len())
		));
		state.task_bulk.selection.clear();
		state.task_bulk.form = None;
		return crate::app::refresh_week_after_write(state);
	};
	// Tasks no longer worked on once they are ignored or gone.
	if matches!(action, bulk::Action::Ignore | bulk::Action::Delete) {
		let now = crate::clock::utc_now();
		for (id, _) in &report.done {
			if let Some(task) = state.calendar.event(id) {
				let key = tb::task_key(task);
				state.config.task_work.stop(&key, now);
			}
		}
		state.work_tracking.work_now = Some(now);
	}
	let mut tasks = Vec::new();
	for (id, changed) in &report.done {
		match action {
			bulk::Action::Edit(_) => {
				for (index, event) in changed.iter().enumerate() {
					let key = if index == 0 {
						id.clone()
					} else {
						event.id.clone()
					};
					tasks.push(crate::task_operations::apply_result(
						state,
						key.into(),
						Ok(event.clone()),
						None,
					));
				}
			}
			bulk::Action::Ignore => {
				if let Some(saved) = changed.first() {
					if let Some(event) = state.calendar.event_mut(id) {
						*event = saved.clone();
					}
					state.calendar.replace_task(id, saved);
				}
			}
			// A deleted task stays in view, locked like an edit on its way,
			// until Google confirms; see `Overlay::apply`.
			bulk::Action::Delete => {}
		}
	}
	let summary = report.summary(&action);
	if report.failed.is_empty() {
		state.task_bulk.notice = Some(summary);
	} else {
		log::warn!("{summary}");
		state.calendar.error = Some(summary);
	}
	state.task_bulk.selection.clear();
	state.task_bulk.form = None;
	tasks.push(crate::app::queue_save(state));
	tasks.push(crate::app::refresh_week_after_write(state));
	Task::batch(tasks)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar;

	/// Three untriaged tasks in the Inbox. Nothing here writes: the tests
	/// stop at the warning, or where accepting it would start writing.
	fn inbox() -> State {
		let mut state = State::blank();
		let mut snapshot = calendar::sample_snapshot();
		snapshot.events.clear();
		snapshot.calendars.push(calendar::Calendar {
			id: "tasks:inbox".into(),
			name: "Inbox".into(),
			color: calendar::colors::TASK,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		});
		for (id, title) in [
			("one", "File the receipt"),
			("two", "Call the plumber"),
			("three", "Renew the passport"),
		] {
			let start = calendar::at_clock(tb::UNDATED, 0, 0);
			let mut task = Event::new(
				format!("task:{id}"),
				"tasks:inbox",
				title,
				start,
				start + chrono::Duration::days(1),
			);
			task.all_day = true;
			snapshot.events.push(task);
		}
		state.calendar = calendar::Store::with_snapshot(snapshot);
		state.screen = Screen::Inbox;
		state
	}

	fn act(state: &mut State, action: Action) {
		let _ = update(state, action);
	}

	#[test]
	fn the_warning_counts_the_picked_tasks_before_anything_changes() {
		let mut state = inbox();
		act(&mut state, Action::Toggle("task:one".into()));
		act(&mut state, Action::Toggle("task:three".into()));
		act(&mut state, Action::Request(Kind::Delete));

		let pending = state.task_bulk.pending.as_ref().unwrap();
		assert_eq!(pending.count(), 2);
		assert_eq!(pending.titles, ["File the receipt", "Renew the passport"]);
		assert_eq!(
			pending.warning(&state.config.projects).title,
			"Delete 2 tasks?"
		);
		assert!(state.task_operations.busy.is_empty());

		act(&mut state, Action::Cancel);
		assert!(state.task_bulk.pending.is_none());
		// The picks stay for another go.
		assert_eq!(
			state
				.task_bulk
				.selection(Screen::Inbox)
				.unwrap()
				.count(&shown(&state, Screen::Inbox)),
			2
		);
	}

	#[test]
	fn picking_all_takes_only_what_the_search_shows() {
		let mut state = inbox();
		act(
			&mut state,
			Action::Toggle("task:two".into()), // hidden by the search below
		);
		let _ = crate::inbox::update(
			&mut state,
			crate::inbox::Action::Search(crate::inbox::TaskList::Inbox, "re".into()),
		);
		act(&mut state, Action::PickAll);
		act(&mut state, Action::Request(Kind::Ignore));
		let pending = state.task_bulk.pending.as_ref().unwrap();
		assert_eq!(pending.titles, ["File the receipt", "Renew the passport"]);
		assert_eq!(
			pending.warning(&state.config.projects).confirm,
			"Ignore 2 tasks"
		);
	}

	#[test]
	fn picks_do_not_follow_to_another_list() {
		let mut state = inbox();
		act(&mut state, Action::Toggle("task:one".into()));
		state.screen = Screen::Today;
		assert!(state.task_bulk.selection(Screen::Today).is_none());
		act(&mut state, Action::Request(Kind::Delete));
		assert!(state.task_bulk.pending.is_none());
		state.screen = Screen::Inbox;
		act(&mut state, Action::Toggle("task:two".into()));
		state.screen = Screen::Today;
		act(&mut state, Action::Toggle("task:two".into()));
		assert!(!state.task_bulk.picked(Screen::Inbox, "task:one"));
	}

	#[test]
	fn an_edit_is_checked_before_its_warning_shows() {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		act(&mut state, Action::EditForm(true));
		act(&mut state, Action::Field(Field::Estimate));
		act(&mut state, Action::Estimate("soon".into()));
		act(&mut state, Action::Request(Kind::Edit));
		assert!(state.task_bulk.pending.is_none());
		assert!(state.task_bulk.form_error.is_some());

		act(&mut state, Action::Estimate("25".into()));
		act(&mut state, Action::Request(Kind::Edit));
		let warning = state
			.task_bulk
			.pending
			.as_ref()
			.unwrap()
			.warning(&state.config.projects);
		assert_eq!(warning.title, "Change 3 tasks?");
		assert_eq!(warning.detail, "Set the estimate to 25m for all 3 tasks.");
	}

	#[test]
	fn a_task_gone_from_the_list_is_counted_out_and_the_warning_asks_again() {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		act(&mut state, Action::Request(Kind::Delete));
		// A sync took one away while the warning was open.
		state.calendar.events.retain(|event| event.id != "task:two");

		assert!(confirm(&mut state, Screen::Inbox).is_none());
		let pending = state.task_bulk.pending.as_ref().unwrap();
		assert!(pending.recounted);
		assert_eq!(
			pending.warning(&state.config.projects).title,
			"Delete 2 tasks?"
		);
		assert!(state.task_operations.busy.is_empty());
		assert!(state.task_bulk.running.is_empty());

		// Accepting again goes ahead with exactly the two counted.
		let (action, tasks) = confirm(&mut state, Screen::Inbox).unwrap();
		assert_eq!(action, bulk::Action::Delete);
		assert_eq!(
			tasks
				.iter()
				.map(|task| task.id.as_str())
				.collect::<Vec<_>>(),
			["task:one", "task:three"]
		);
		assert_eq!(state.task_bulk.running, ["task:one", "task:three"]);
		assert!(state.task_operations.busy.contains_task("task:one"));
		assert!(state.task_bulk.pending.is_none());
	}

	#[test]
	fn nothing_starts_while_another_write_is_on_its_way() {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		state.task_operations.busy.insert("task:elsewhere");
		act(&mut state, Action::Request(Kind::Ignore));
		assert!(state.task_bulk.pending.is_none());
	}

	#[test]
	fn a_finished_action_clears_the_picks_and_says_what_it_did() {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		act(&mut state, Action::Request(Kind::Delete));
		let (action, tasks) = confirm(&mut state, Screen::Inbox).unwrap();
		let report = Report {
			done: tasks
				.iter()
				.map(|task| (task.id.clone(), Vec::new()))
				.collect(),
			failed: Vec::new(),
		};
		let _ = done(&mut state, action, Some(report));
		assert!(state.task_bulk.running.is_empty());
		assert!(state.task_operations.busy.is_empty());
		assert_eq!(state.task_bulk.notice.as_deref(), Some("Deleted 3 tasks"));
		assert_eq!(
			state
				.task_bulk
				.selection(Screen::Inbox)
				.unwrap()
				.count(&shown(&state, Screen::Inbox)),
			0
		);
	}

	#[test]
	fn tasks_that_failed_are_named_and_every_task_is_unlocked() {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		act(&mut state, Action::Request(Kind::Ignore));
		let (action, tasks) = confirm(&mut state, Screen::Inbox).unwrap();
		let report = Report {
			done: vec![(tasks[0].id.clone(), vec![tasks[0].clone()])],
			failed: tasks[1..]
				.iter()
				.map(|task| bulk::Failure {
					id: task.id.clone(),
					title: task.title.clone(),
					error: "offline".into(),
				})
				.collect(),
		};
		let failed: Vec<String> = tasks[1..].iter().map(|task| task.title.clone()).collect();
		let _ = done(&mut state, action, Some(report));
		assert!(state.task_operations.busy.is_empty());
		let error = state.calendar.error.as_deref().unwrap();
		assert!(error.starts_with("Ignored 1 of 3 tasks."), "{error}");
		for title in failed {
			assert!(error.contains(&format!("“{title}”: offline")), "{error}");
		}
		assert!(state.task_bulk.notice.is_none());
	}

	#[test]
	fn a_worker_that_died_unlocks_the_tasks_and_says_some_may_not_have_changed() {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		act(&mut state, Action::Request(Kind::Delete));
		let (action, _) = confirm(&mut state, Screen::Inbox).unwrap();
		let _ = done(&mut state, action, None);
		assert!(state.task_operations.busy.is_empty());
		assert!(state.task_bulk.running.is_empty());
		let error = state.calendar.error.as_deref().unwrap();
		assert!(
			error.ends_with("Some of the 3 tasks may not have changed."),
			"{error}"
		);
	}

	#[test]
	fn every_task_list_screen_has_its_tasks_to_pick_from() {
		let state = inbox();
		for screen in [
			Screen::Overdue,
			Screen::Inbox,
			Screen::Today,
			Screen::Triaged,
			Screen::Backlog,
		] {
			assert!(screen.is_task_list());
			let _ = shown(&state, screen);
		}
		assert_eq!(shown(&state, Screen::Inbox).len(), 3);
		assert!(shown(&state, Screen::Calendar).is_empty());
	}
}

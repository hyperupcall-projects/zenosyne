//! Acting on the tasks of a list, whether one or several picked together:
//! finishing, moving, editing, ignoring or deleting them in one go. What was
//! done can be undone. What can't be undone waits for a warning that says how
//! many tasks will change.
//!
//! Both apps share this, so they agree on what can be picked, what the
//! warning says, and what each choice writes. The warning counts exactly the
//! tasks that are written: [`Pending::confirm`] refuses to go ahead when the
//! list changed under it, and asks again with the new count instead.

use std::collections::BTreeSet;

use chrono::NaiveDate;

use crate::calendar::{self, Event, SaveScope};
use crate::config::{CalendarSettings, ProjectsSettings};
use crate::task_edit::{self, Change};
use crate::task_list::{Home, duration, lowercase_day, planned_day, relative_day};
use crate::timeblocking::{self as tb, BacklogSection, Priority, TaskStatus};

/// The longest estimate a task takes, as in the single-task editor.
pub const MAX_ESTIMATE_MINUTES: u32 = 10080;

/// Whether a task in a list can be picked. A habit planned on the calendar is
/// only ever marked done from its own actions, and a task whose last write is
/// still on its way is locked until it lands, so neither is picked.
pub fn selectable(task: &Event) -> bool {
	task.is_task() && !task.details.sending && !(task.is_habit() && task.is_calendar_task())
}

/// "1 task" or "3 tasks".
pub fn tasks_label(count: usize) -> String {
	if count == 1 {
		"1 task".to_owned()
	} else {
		format!("{count} tasks")
	}
}

/// The tasks picked in one list. Only the picked tasks the list is showing
/// count, so a task that left the list, or that its search hides, is never
/// counted or changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
	picked: BTreeSet<String>,
}

impl Selection {
	pub fn contains(&self, id: &str) -> bool {
		self.picked.contains(id)
	}

	/// Picks the task, or puts it back if it was picked.
	pub fn toggle(&mut self, id: &str) {
		if !self.picked.remove(id) {
			self.picked.insert(id.to_owned());
		}
	}

	pub fn clear(&mut self) {
		self.picked.clear();
	}

	/// Picks every task shown that can be picked.
	pub fn pick_all<'a>(&mut self, shown: impl IntoIterator<Item = &'a Event>) {
		self.picked.extend(
			shown
				.into_iter()
				.filter(|task| selectable(task))
				.map(|task| task.id.clone()),
		);
	}

	/// The picked tasks among those shown, in the list's order.
	pub fn picked<'a>(&self, shown: &[&'a Event]) -> Vec<&'a Event> {
		shown
			.iter()
			.copied()
			.filter(|task| self.picked.contains(&task.id) && selectable(task))
			.collect()
	}

	pub fn count(&self, shown: &[&Event]) -> usize {
		self.picked(shown).len()
	}

	/// Whether every task shown that can be picked is picked.
	pub fn all_picked(&self, shown: &[&Event]) -> bool {
		let selectable = shown.iter().filter(|task| selectable(task)).count();
		selectable > 0 && self.count(shown) == selectable
	}
}

/// Which part of the tasks an edit changes, as chosen in the edit form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Field {
	#[default]
	Project,
	Priority,
	Estimate,
	Day,
	Inbox,
	Backlog,
}

impl Field {
	pub const ALL: [Self; 6] = [
		Self::Project,
		Self::Priority,
		Self::Estimate,
		Self::Day,
		Self::Inbox,
		Self::Backlog,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Project => "Project",
			Self::Priority => "Priority",
			Self::Estimate => "Estimate",
			Self::Day => "Plan for a day",
			Self::Inbox => "Move to Inbox",
			Self::Backlog => "Move to backlog",
		}
	}

	/// The field whose label this is.
	pub fn named(label: &str) -> Option<Self> {
		Self::ALL.into_iter().find(|field| field.label() == label)
	}
}

impl std::fmt::Display for Field {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// One change made to every picked task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
	/// This project alone, or none.
	Project(Option<u64>),
	Priority(Option<Priority>),
	/// Whole minutes, up to [`MAX_ESTIMATE_MINUTES`]. 0 is no estimate.
	Estimate(u32),
	/// Planned for this day.
	Day(NaiveDate),
	/// Back to the Inbox, to be triaged again.
	Inbox,
	/// Parked on the backlog, in this horizon.
	Backlog(BacklogSection),
	/// Out of the Inbox, ready to be scheduled.
	Triaged,
}

impl Edit {
	/// The same change the single-task editor makes.
	pub fn change(&self) -> Change {
		match self {
			Self::Project(project) => Change::Projects(project.iter().copied().collect()),
			Self::Priority(priority) => Change::Priority(*priority),
			Self::Estimate(minutes) => Change::Estimate(*minutes),
			Self::Day(day) => Change::Day(*day),
			Self::Inbox => Change::Inbox,
			Self::Backlog(section) => Change::Backlog(Some(*section)),
			Self::Triaged => Change::Triaged,
		}
	}

	/// What the edit does, for the warning: "Set the priority to P1".
	pub fn describe(&self, projects: &ProjectsSettings) -> String {
		match self {
			Self::Project(Some(id)) => match projects.get(*id) {
				Some(project) => {
					format!("Set the project to {}, replacing any others", project.name)
				}
				None => "Set the project to one that no longer exists".to_owned(),
			},
			Self::Project(None) => "Remove the project".to_owned(),
			Self::Priority(Some(priority)) => format!("Set the priority to {}", priority.label()),
			Self::Priority(None) => "Remove the priority".to_owned(),
			Self::Estimate(0) => "Remove the estimate".to_owned(),
			Self::Estimate(minutes) => format!("Set the estimate to {}", duration(*minutes)),
			Self::Day(day) => format!("Plan for {}", day.format("%a, %b %-d, %Y")),
			Self::Inbox => "Move to the Inbox to be triaged again".to_owned(),
			Self::Backlog(section) => format!("Move to the backlog under {}", section.label()),
			Self::Triaged => "Mark as triaged".to_owned(),
		}
	}
}

/// The edit form: the field chosen and what is typed or picked for each, kept
/// while switching between fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditForm {
	pub field: Field,
	pub project: Option<u64>,
	pub priority: Priority,
	/// Minutes, as typed.
	pub estimate: String,
	/// `YYYY-MM-DD`, as typed or picked.
	pub day: String,
	pub section: BacklogSection,
}

impl EditForm {
	/// The edit the form describes, or what is missing from it.
	pub fn edit(&self) -> Result<Edit, String> {
		Ok(match self.field {
			Field::Project => Edit::Project(self.project),
			Field::Priority => Edit::Priority(Some(self.priority)),
			Field::Estimate => {
				let minutes = self
					.estimate
					.trim()
					.parse::<u32>()
					.map_err(|_| "Enter an estimate in whole minutes".to_owned())?;
				if minutes == 0 || minutes > MAX_ESTIMATE_MINUTES {
					return Err(format!(
						"Enter an estimate from 1 to {MAX_ESTIMATE_MINUTES} minutes"
					));
				}
				Edit::Estimate(minutes)
			}
			Field::Day => Edit::Day(
				calendar::deadline::parse_date(self.day.trim())
					.map_err(|_| "Choose a day to plan the tasks for".to_owned())?,
			),
			Field::Inbox => Edit::Inbox,
			Field::Backlog => Edit::Backlog(self.section),
		})
	}
}

/// What is done to every picked task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
	Complete,
	Edit(Edit),
	Ignore,
	Delete,
}

impl Action {
	/// Whether the tasks leave the list they are on.
	pub fn moves(&self) -> bool {
		!matches!(
			self,
			Self::Edit(Edit::Project(_) | Edit::Priority(_) | Edit::Estimate(_))
		)
	}

	/// What was done to `tasks`, in the past: "Moved 3 tasks to today".
	fn past(&self, tasks: &str, today: NaiveDate) -> String {
		match self {
			Self::Complete => format!("Finished {tasks}"),
			Self::Ignore => format!("Ignored {tasks}"),
			Self::Delete => format!("Deleted {tasks}"),
			Self::Edit(Edit::Day(day)) => {
				let day = lowercase_day(&relative_day(*day, today));
				format!("Moved {tasks} to {day}")
			}
			Self::Edit(Edit::Inbox) => format!("Moved {tasks} to the Inbox"),
			Self::Edit(Edit::Backlog(_)) => format!("Moved {tasks} to the backlog"),
			Self::Edit(Edit::Triaged) => format!("Triaged {tasks}"),
			Self::Edit(Edit::Project(_) | Edit::Priority(_) | Edit::Estimate(_)) => {
				format!("Changed {tasks}")
			}
		}
	}
}

/// The "are you sure" a bulk action shows first, with the count in its title,
/// its explanation and its button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
	pub title: String,
	pub detail: String,
	/// The button that goes ahead.
	pub confirm: String,
	/// Whether going ahead can't be undone.
	pub destructive: bool,
}

pub fn warning(action: &Action, count: usize, projects: &ProjectsSettings) -> Warning {
	let tasks = tasks_label(count);
	let all = if count == 1 {
		tasks.clone()
	} else {
		format!("all {tasks}")
	};
	match action {
		Action::Complete => Warning {
			title: format!("Finish {tasks}?"),
			detail: format!("This marks {all} as done."),
			confirm: format!("Finish {tasks}"),
			destructive: false,
		},
		Action::Delete => Warning {
			title: format!("Delete {tasks}?"),
			detail: format!(
				"This removes {all} from Google Tasks and {} planned time. A repeating task loses only the occurrence listed here. This can't be undone.",
				if count == 1 { "its" } else { "their" }
			),
			confirm: format!("Delete {tasks}"),
			destructive: true,
		},
		Action::Ignore => Warning {
			title: format!("Ignore {tasks}?"),
			detail: format!(
				"This marks {all} as ignored, so {} leave{} the task lists. Google Tasks shows ignored tasks as completed.",
				if count == 1 { "it" } else { "they" },
				if count == 1 { "s" } else { "" }
			),
			confirm: format!("Ignore {tasks}"),
			destructive: false,
		},
		Action::Edit(edit) => Warning {
			title: format!("Change {tasks}?"),
			detail: format!("{} for {all}.", edit.describe(projects)),
			confirm: format!("Change {tasks}"),
			destructive: false,
		},
	}
}

/// A bulk action waiting on its warning, with the tasks it counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
	pub action: Action,
	/// The tasks the warning counts, in the list's order.
	pub ids: Vec<String>,
	/// The titles of those tasks, for the warning to list.
	pub titles: Vec<String>,
	/// Set once the list changed under the warning, which now shows the
	/// new count and says why.
	pub recounted: bool,
}

impl Pending {
	pub fn new(action: Action, picked: &[&Event]) -> Self {
		Self {
			action,
			ids: picked.iter().map(|task| task.id.clone()).collect(),
			titles: picked.iter().map(|task| task.title.clone()).collect(),
			recounted: false,
		}
	}

	pub fn count(&self) -> usize {
		self.ids.len()
	}

	pub fn warning(&self, projects: &ProjectsSettings) -> Warning {
		warning(&self.action, self.count(), projects)
	}

	/// The tasks to write once the warning is accepted, when they are still
	/// exactly the ones it counted. Otherwise the warning is narrowed to those
	/// still shown, which may be none, and `None` asks for it to be shown
	/// again before anything is written.
	pub fn confirm<'a>(&mut self, shown: &[&'a Event]) -> Option<Vec<&'a Event>> {
		let found: Vec<&Event> = self
			.ids
			.iter()
			.filter_map(|id| {
				shown
					.iter()
					.copied()
					.find(|task| &task.id == id && selectable(task))
			})
			.collect();
		if found.len() == self.ids.len() {
			return Some(found);
		}
		self.ids = found.iter().map(|task| task.id.clone()).collect();
		self.titles = found.iter().map(|task| task.title.clone()).collect();
		self.recounted = true;
		None
	}
}

/// The writes a bulk action makes, one task at a time.
pub trait Writer {
	/// Saves the change and returns what it changed, the task itself first.
	/// A task that is moved goes to `order`, or after every other without one.
	fn edit(
		&mut self,
		task: Event,
		change: Change,
		order: Option<i64>,
	) -> Result<Vec<Event>, String>;
	fn set_status(&mut self, task: &Event, status: TaskStatus) -> Result<Event, String>;
	fn delete(&mut self, task: &Event) -> Result<(), String>;
}

/// A task a bulk action could not change, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
	pub id: String,
	pub title: String,
	pub error: String,
}

/// What a bulk action did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
	/// Each task written, by the id it had, and what the write changed: the
	/// task first. A deleted task changed nothing that remains.
	pub done: Vec<(String, Vec<Event>)>,
	/// The titles of the tasks written.
	pub titles: Vec<String>,
	pub failed: Vec<Failure>,
}

impl Report {
	/// What happened, in a line. A task on its own is named.
	pub fn summary(&self, action: &Action, today: NaiveDate) -> String {
		let done = self.done.len();
		if self.failed.is_empty() {
			return match self.titles.as_slice() {
				[title] => action.past(&format!("“{title}”"), today),
				_ => action.past(&tasks_label(done), today),
			};
		}
		let total = tasks_label(done + self.failed.len());
		let past = action.past(&format!("{done} of {total}"), today);
		format!("{past}. Could not change {}", self.failures())
	}

	/// The tasks that could not be changed, each with why.
	pub fn failures(&self) -> String {
		self.failed
			.iter()
			.map(|failure| format!("“{}”: {}", failure.title, failure.error))
			.collect::<Vec<_>>()
			.join("; ")
	}

	fn push(&mut self, id: String, title: String, result: Result<Vec<Event>, String>) {
		match result {
			Ok(changed) => {
				self.done.push((id, changed));
				self.titles.push(title);
			}
			Err(error) => self.failed.push(Failure { id, title, error }),
		}
	}
}

/// Does `action` to each task in turn. One task failing does not stop the
/// rest: each is written on its own, and the report says which failed.
pub fn run(tasks: Vec<Event>, action: &Action, writer: &mut impl Writer) -> Report {
	let mut report = Report::default();
	for task in tasks {
		let id = task.id.clone();
		let title = task.title.clone();
		let result = match action {
			Action::Complete => writer
				.set_status(&task, TaskStatus::Completed)
				.map(|saved| vec![saved]),
			Action::Edit(edit) => writer.edit(task, edit.change(), None),
			Action::Ignore => writer
				.set_status(&task, TaskStatus::Ignored)
				.map(|saved| vec![saved]),
			Action::Delete => writer.delete(&task).map(|()| Vec::new()),
		};
		report.push(id, title, result);
	}
	report
}

/// What puts one task back as it was.
#[derive(Debug, Clone)]
enum Restore {
	Status(TaskStatus),
	/// These changes, one after the other.
	Changes(Vec<Change>),
	/// It was not there before, so it is deleted.
	Remove,
}

/// How to put `task` back after `action`, or `None` when it can't be: it was
/// deleted, came out of a series, or was on a list nothing moves tasks to.
fn restore(task: &Event, action: &Action, home: Home) -> Option<Restore> {
	let metadata = tb::metadata(task);
	let minutes = metadata.minutes;
	let length = (task.end - task.start).num_minutes();
	let changes = match action {
		Action::Delete => return None,
		Action::Complete | Action::Ignore => return Some(Restore::Status(tb::task_status(task))),
		Action::Edit(Edit::Project(_)) => vec![Change::Projects(metadata.projects)],
		Action::Edit(Edit::Priority(_)) => vec![Change::Priority(metadata.priority)],
		// An estimate also sets when a timed task ends.
		Action::Edit(Edit::Estimate(_)) if task.all_day || length == i64::from(minutes) => {
			vec![Change::Estimate(minutes)]
		}
		Action::Edit(Edit::Estimate(_)) => return None,
		Action::Edit(_) if task.is_recurring() => return None,
		Action::Edit(_) => match (planned_day(task, 0), tb::membership::named_block(task)) {
			(None, _) => match home {
				Home::Inbox => vec![Change::Inbox],
				Home::Triaged => vec![Change::Triaged],
				Home::Backlog => vec![Change::Backlog(Some(metadata.backlog_section))],
				Home::Elsewhere => return None,
			},
			(Some(_), Some(block)) if !task.all_day => {
				vec![Change::Block(block, task.start, task.end)]
			}
			(Some(_), Some(_)) => return None,
			(Some(_), None) if metadata.all_day_combined => return None,
			(Some(day), None) if task.all_day => vec![Change::Day(day)],
			// A time of its own sets the estimate to its length.
			(Some(_), None) if minutes == 0 => {
				vec![Change::Time(task.start, task.end), Change::Estimate(0)]
			}
			(Some(_), None) if length == i64::from(minutes) => {
				vec![Change::Time(task.start, task.end)]
			}
			(Some(_), None) => return None,
		},
	};
	Some(Restore::Changes(changes))
}

#[derive(Debug, Clone)]
struct Step {
	/// Finds the task wherever it is by now; see [`tb::task_key`].
	key: String,
	/// The task as the action left it.
	saved: Event,
	order: i64,
	restore: Restore,
}

/// How to take back what an action did.
#[derive(Debug, Clone)]
pub struct Undo {
	steps: Vec<Step>,
}

impl Undo {
	/// What takes back `action` on the tasks `report` says it was done to.
	/// `originals` are the tasks as they were, and `home` says which list one
	/// was on. `None` when any of them can't be put back, so that Undo never
	/// takes back only a part.
	pub fn of(
		originals: &[Event],
		action: &Action,
		report: &Report,
		home: impl Fn(&Event) -> Home,
	) -> Option<Self> {
		let steps: Option<Vec<Step>> = report
			.done
			.iter()
			.map(|(id, changed)| {
				let original = originals.iter().find(|task| &task.id == id)?;
				let saved = changed.first()?.clone();
				Some(Step {
					key: tb::task_key(&saved),
					saved,
					order: tb::metadata(original).order,
					restore: restore(original, action, home(original))?,
				})
			})
			.collect();
		steps
			.filter(|steps| !steps.is_empty())
			.map(|steps| Self { steps })
	}

	/// What takes back adding `task`.
	pub fn added(task: &Event) -> Self {
		Self {
			steps: vec![Step {
				key: tb::task_key(task),
				saved: task.clone(),
				order: 0,
				restore: Restore::Remove,
			}],
		}
	}

	/// Whether every one of `tasks` could be put back after `action`.
	pub fn possible(tasks: &[&Event], action: &Action, home: impl Fn(&Event) -> Home) -> bool {
		tasks
			.iter()
			.all(|task| restore(task, action, home(task)).is_some())
	}

	pub fn count(&self) -> usize {
		self.steps.len()
	}

	/// The tasks to put back, as `events` has them now.
	pub fn tasks<'a>(&self, events: &'a [Event]) -> Vec<&'a Event> {
		self.steps
			.iter()
			.filter_map(|step| events.iter().find(|event| step.is(event)))
			.collect()
	}

	/// Puts every task back, starting from how `events` has it now.
	pub fn run(self, events: &[Event], writer: &mut impl Writer) -> Report {
		let mut report = Report::default();
		for step in self.steps {
			let task = events
				.iter()
				.find(|event| step.is(event))
				.cloned()
				.unwrap_or(step.saved);
			let id = task.id.clone();
			let title = task.title.clone();
			let result = match step.restore {
				Restore::Status(status) => {
					writer.set_status(&task, status).map(|saved| vec![saved])
				}
				Restore::Remove => writer.delete(&task).map(|()| Vec::new()),
				Restore::Changes(changes) => {
					let mut current = vec![task];
					let mut failure = None;
					for change in changes {
						match writer.edit(current[0].clone(), change, Some(step.order)) {
							Ok(changed) => current = changed,
							Err(error) => {
								failure = Some(error);
								break;
							}
						}
					}
					failure.map_or(Ok(current), Err)
				}
			};
			report.push(id, title, result);
		}
		report
	}
}

impl Step {
	fn is(&self, event: &Event) -> bool {
		event.is_task() && tb::task_key(event) == self.key
	}
}

/// The writes both apps make for a single task, so a bulk action changes each
/// task exactly as acting on it alone would.
pub struct GoogleWriter {
	settings: CalendarSettings,
	/// The blocks a task can be planned in, which an edit lays out again.
	blocks: Vec<Event>,
	/// Every task loaded, kept up to date as each is written so the next
	/// is laid out around it.
	related: Vec<Event>,
	/// The order the last task moved was given. Each one moved goes after
	/// it, so the tasks keep their order wherever they land.
	order: i64,
}

impl GoogleWriter {
	pub fn new(settings: CalendarSettings, blocks: Vec<Event>, events: &[Event]) -> Self {
		let related: Vec<Event> = events
			.iter()
			.filter(|event| event.is_task())
			.cloned()
			.collect();
		let order = related
			.iter()
			.map(|task| tb::metadata(task).order)
			.max()
			.unwrap_or(0);
		Self {
			settings,
			blocks,
			related,
			order,
		}
	}
}

impl Writer for GoogleWriter {
	fn edit(
		&mut self,
		task: Event,
		change: Change,
		order: Option<i64>,
	) -> Result<Vec<Event>, String> {
		let order = order.unwrap_or_else(|| {
			self.order = self.order.saturating_add(1_i64 << 32);
			self.order
		});
		let original = task.id.clone();
		let changed = task_edit::save_and_reflow(
			task,
			self.settings.clone(),
			change,
			order,
			self.blocks.clone(),
			self.related.clone(),
		)?;
		// Moving lists renames a task, so the old copy goes by its old id.
		self.related.retain(|event| event.id != original);
		for event in &changed {
			self.related.retain(|other| other.id != event.id);
			self.related.push(event.clone());
		}
		Ok(changed)
	}

	fn set_status(&mut self, task: &Event, status: TaskStatus) -> Result<Event, String> {
		calendar::set_linked_task_status(task, status)
	}

	fn delete(&mut self, task: &Event) -> Result<(), String> {
		// Only the occurrence listed goes, never the rest of its series.
		if task.is_calendar_task() && task.is_recurring() {
			calendar::delete_event_scope(&task.calendar_id, &task.id, SaveScope::Current, false)
		} else {
			calendar::delete_task(task, self.settings.app_calendar.as_deref())
		}
	}
}

#[cfg(test)]
mod tests;

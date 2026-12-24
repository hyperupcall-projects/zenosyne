//! Acting on many tasks at once. Tasks in a list are picked one by one, or
//! all together, and then edited, ignored or deleted in one go, but only
//! after a warning that says how many will change.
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
	/// Whole minutes, from 1 to [`MAX_ESTIMATE_MINUTES`].
	Estimate(u32),
	/// Planned for this day.
	Day(NaiveDate),
	/// Back to the Inbox, to be triaged again.
	Inbox,
	/// Parked on the backlog, in this horizon.
	Backlog(BacklogSection),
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
			Self::Estimate(minutes) => format!("Set the estimate to {}", duration(*minutes)),
			Self::Day(day) => format!("Plan for {}", day.format("%a, %b %-d, %Y")),
			Self::Inbox => "Move to the Inbox to be triaged again".to_owned(),
			Self::Backlog(section) => format!("Move to the backlog under {}", section.label()),
		}
	}
}

/// "1h 30m", "45m" or "2h".
fn duration(minutes: u32) -> String {
	match (minutes / 60, minutes % 60) {
		(0, minutes) => format!("{minutes}m"),
		(hours, 0) => format!("{hours}h"),
		(hours, minutes) => format!("{hours}h {minutes}m"),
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
	Edit(Edit),
	Ignore,
	Delete,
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
	fn edit(&mut self, task: Event, change: Change) -> Result<Vec<Event>, String>;
	fn ignore(&mut self, task: &Event) -> Result<Event, String>;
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
	pub failed: Vec<Failure>,
}

impl Report {
	/// What happened, in a line.
	pub fn summary(&self, action: &Action) -> String {
		let done = self.done.len();
		let total = done + self.failed.len();
		let verb = match action {
			Action::Delete => "Deleted",
			Action::Ignore => "Ignored",
			Action::Edit(_) => "Changed",
		};
		if self.failed.is_empty() {
			return format!("{verb} {}", tasks_label(done));
		}
		let failures = self
			.failed
			.iter()
			.map(|failure| format!("“{}”: {}", failure.title, failure.error))
			.collect::<Vec<_>>()
			.join("; ");
		format!(
			"{verb} {done} of {}. Could not change {failures}",
			tasks_label(total)
		)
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
			Action::Edit(edit) => writer.edit(task, edit.change()),
			Action::Ignore => writer.ignore(&task).map(|saved| vec![saved]),
			Action::Delete => writer.delete(&task).map(|()| Vec::new()),
		};
		match result {
			Ok(changed) => report.done.push((id, changed)),
			Err(error) => report.failed.push(Failure { id, title, error }),
		}
	}
	report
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
	fn edit(&mut self, task: Event, change: Change) -> Result<Vec<Event>, String> {
		self.order = self.order.saturating_add(1_i64 << 32);
		let original = task.id.clone();
		let changed = task_edit::save_and_reflow(
			task,
			self.settings.clone(),
			change,
			self.order,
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

	fn ignore(&mut self, task: &Event) -> Result<Event, String> {
		calendar::set_linked_task_status(task, TaskStatus::Ignored)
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
mod tests {
	use super::*;
	use crate::config::Project;

	fn task(id: &str, title: &str) -> Event {
		let start = calendar::at_clock(tb::UNDATED, 0, 0);
		let mut task = Event {
			all_day: true,
			..Event::new(
				format!("task:{id}"),
				"tasks:inbox",
				title,
				start,
				start + chrono::Duration::days(1),
			)
		};
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 1,
			metadata: tb::Metadata::default(),
		});
		task
	}

	/// A habit planned on the calendar, which is only ever marked done.
	fn calendar_habit(id: &str) -> Event {
		let mut habit = task(id, "Stretch");
		habit.id = id.to_owned();
		habit.calendar_id = "app-calendar".into();
		habit.details.task_data = Some(crate::task_db::TaskData {
			id: 7,
			metadata: tb::Metadata {
				habit_id: Some("stretch".into()),
				..Default::default()
			},
		});
		habit
	}

	const WORK: u64 = 9001;

	fn projects() -> ProjectsSettings {
		let mut projects = ProjectsSettings::default();
		projects.items.push(Project {
			id: WORK,
			name: "Work".into(),
			summary: String::new(),
			color: None,
			directory: None,
			area: crate::config::OTHER_AREA,
		});
		projects
	}

	#[derive(Default)]
	struct Fake {
		calls: Vec<String>,
		/// Titles whose write fails.
		failing: Vec<&'static str>,
	}

	impl Fake {
		fn fails(&self, task: &Event) -> Result<(), String> {
			if self.failing.contains(&task.title.as_str()) {
				Err("Google said no".to_owned())
			} else {
				Ok(())
			}
		}
	}

	impl Writer for Fake {
		fn edit(&mut self, mut task: Event, change: Change) -> Result<Vec<Event>, String> {
			self.calls.push(format!("edit {} {change:?}", task.id));
			self.fails(&task)?;
			task.title = format!("{} (edited)", task.title);
			Ok(vec![task])
		}

		fn ignore(&mut self, task: &Event) -> Result<Event, String> {
			self.calls.push(format!("ignore {}", task.id));
			self.fails(task)?;
			let mut saved = task.clone();
			tb::apply_status(&mut saved, TaskStatus::Ignored);
			Ok(saved)
		}

		fn delete(&mut self, task: &Event) -> Result<(), String> {
			self.calls.push(format!("delete {}", task.id));
			self.fails(task)
		}
	}

	#[test]
	fn a_selection_counts_only_the_picked_tasks_the_list_shows() {
		let (a, b, c) = (task("a", "A"), task("b", "B"), task("c", "C"));
		let mut selection = Selection::default();
		selection.toggle(&a.id);
		selection.toggle(&c.id);
		assert_eq!(selection.count(&[&a, &b, &c]), 2);
		// A search that hides one leaves it out of the count and the action.
		assert_eq!(selection.picked(&[&a, &b]), vec![&a]);
		selection.toggle(&a.id);
		assert!(!selection.contains(&a.id));
		assert_eq!(selection.count(&[&a, &b, &c]), 1);
	}

	#[test]
	fn picking_all_takes_every_task_shown_in_the_lists_order() {
		let (a, b, c) = (task("a", "A"), task("b", "B"), task("c", "C"));
		let mut selection = Selection::default();
		assert!(!selection.all_picked(&[&a, &b]));
		selection.pick_all([&b, &a]);
		assert!(selection.all_picked(&[&a, &b]));
		assert!(!selection.all_picked(&[&a, &b, &c]));
		assert_eq!(selection.picked(&[&a, &c, &b]), vec![&a, &b]);
		selection.clear();
		assert_eq!(selection.count(&[&a, &b, &c]), 0);
	}

	#[test]
	fn habits_on_the_calendar_and_tasks_still_sending_cannot_be_picked() {
		let habit = calendar_habit("stretch-today");
		let mut sending = task("s", "Sending");
		sending.details.sending = true;
		let plain = task("p", "Plain");
		assert!(!selectable(&habit));
		assert!(!selectable(&sending));
		assert!(selectable(&plain));

		let mut selection = Selection::default();
		selection.pick_all([&habit, &sending, &plain]);
		assert_eq!(selection.picked(&[&habit, &sending, &plain]), vec![&plain]);
		assert!(selection.all_picked(&[&habit, &sending, &plain]));
		// Even picked by id, a task that cannot be picked is not counted.
		selection.toggle(&habit.id);
		assert_eq!(selection.count(&[&habit, &plain]), 1);
	}

	#[test]
	fn every_warning_says_how_many_tasks_will_change() {
		let projects = projects();
		let delete = warning(&Action::Delete, 3, &projects);
		assert_eq!(delete.title, "Delete 3 tasks?");
		assert_eq!(delete.confirm, "Delete 3 tasks");
		assert!(delete.detail.contains("all 3 tasks"), "{}", delete.detail);
		assert!(delete.detail.contains("only the occurrence"));
		assert!(delete.destructive);

		let ignore = warning(&Action::Ignore, 1, &projects);
		assert_eq!(ignore.title, "Ignore 1 task?");
		assert_eq!(ignore.confirm, "Ignore 1 task");
		assert!(
			ignore
				.detail
				.starts_with("This marks 1 task as ignored, so it leaves")
		);
		assert!(!ignore.destructive);

		let edit = warning(
			&Action::Edit(Edit::Priority(Some(Priority::P1))),
			2,
			&projects,
		);
		assert_eq!(edit.title, "Change 2 tasks?");
		assert_eq!(edit.confirm, "Change 2 tasks");
		assert_eq!(edit.detail, "Set the priority to P1 for all 2 tasks.");
	}

	#[test]
	fn an_edit_describes_itself_and_makes_the_single_task_change() {
		let projects = projects();
		let cases = [
			(
				Edit::Project(Some(WORK)),
				"Set the project to Work, replacing any others",
				Change::Projects(vec![WORK]),
			),
			(
				Edit::Project(None),
				"Remove the project",
				Change::Projects(vec![]),
			),
			(
				Edit::Priority(None),
				"Remove the priority",
				Change::Priority(None),
			),
			(
				Edit::Estimate(90),
				"Set the estimate to 1h 30m",
				Change::Estimate(90),
			),
			(
				Edit::Day(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()),
				"Plan for Tue, Dec 15, 2026",
				Change::Day(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()),
			),
			(
				Edit::Inbox,
				"Move to the Inbox to be triaged again",
				Change::Inbox,
			),
			(
				Edit::Backlog(BacklogSection::NextMonth),
				"Move to the backlog under Next month",
				Change::Backlog(Some(BacklogSection::NextMonth)),
			),
		];
		for (edit, description, change) in cases {
			assert_eq!(edit.describe(&projects), description);
			assert_eq!(format!("{:?}", edit.change()), format!("{change:?}"));
		}
	}

	#[test]
	fn the_edit_form_checks_what_was_typed() {
		let mut form = EditForm {
			field: Field::Estimate,
			estimate: "45".into(),
			..Default::default()
		};
		assert_eq!(form.edit(), Ok(Edit::Estimate(45)));
		for bad in ["", "0", "ten", "10081"] {
			form.estimate = bad.into();
			assert!(form.edit().is_err(), "{bad:?}");
		}
		form.field = Field::Day;
		form.day = "2026-12-15".into();
		assert_eq!(
			form.edit(),
			Ok(Edit::Day(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()))
		);
		form.day = "tomorrow".into();
		assert!(form.edit().is_err());
		form.field = Field::Backlog;
		form.section = BacklogSection::NextYear;
		assert_eq!(form.edit(), Ok(Edit::Backlog(BacklogSection::NextYear)));
		assert_eq!(Field::named("Move to Inbox"), Some(Field::Inbox));
	}

	#[test]
	fn confirming_writes_only_the_tasks_the_warning_counted() {
		let (a, b, c) = (task("a", "A"), task("b", "B"), task("c", "C"));
		let mut pending = Pending::new(Action::Delete, &[&a, &c]);
		assert_eq!(pending.count(), 2);
		assert_eq!(pending.titles, ["A", "C"]);
		// The picks stay those counted, whatever else the list shows.
		assert_eq!(pending.confirm(&[&a, &b, &c]), Some(vec![&a, &c]));
		assert!(!pending.recounted);
	}

	#[test]
	fn a_list_that_changed_under_the_warning_is_counted_again_before_writing() {
		let (a, b, c) = (task("a", "A"), task("b", "B"), task("c", "C"));
		let mut pending = Pending::new(Action::Ignore, &[&a, &b, &c]);
		// A sync took one away while the warning was open.
		assert_eq!(pending.confirm(&[&a, &c]), None);
		assert!(pending.recounted);
		assert_eq!(pending.count(), 2);
		assert_eq!(pending.titles, ["A", "C"]);
		assert_eq!(pending.warning(&projects()).title, "Ignore 2 tasks?");
		// Accepting the new count goes ahead with it.
		assert_eq!(pending.confirm(&[&a, &c]), Some(vec![&a, &c]));

		let mut gone = Pending::new(Action::Delete, &[&b]);
		assert_eq!(gone.confirm(&[&a]), None);
		assert_eq!(gone.count(), 0);
	}

	#[test]
	fn running_writes_every_task_and_reports_the_ones_that_failed() {
		let tasks = vec![task("a", "A"), task("b", "B"), task("c", "C")];
		let mut writer = Fake {
			failing: vec!["B"],
			..Default::default()
		};
		let report = run(tasks.clone(), &Action::Delete, &mut writer);
		assert_eq!(
			writer.calls,
			["delete task:a", "delete task:b", "delete task:c"]
		);
		assert_eq!(
			report
				.done
				.iter()
				.map(|(id, _)| id.as_str())
				.collect::<Vec<_>>(),
			["task:a", "task:c"]
		);
		assert_eq!(report.failed.len(), 1);
		assert_eq!(
			report.summary(&Action::Delete),
			"Deleted 2 of 3 tasks. Could not change “B”: Google said no"
		);

		let mut writer = Fake::default();
		let report = run(tasks.clone(), &Action::Ignore, &mut writer);
		assert_eq!(report.summary(&Action::Ignore), "Ignored 3 tasks");
		assert!(
			report
				.done
				.iter()
				.all(|(_, saved)| tb::task_status(&saved[0]) == TaskStatus::Ignored)
		);

		let mut writer = Fake::default();
		let edit = Action::Edit(Edit::Priority(Some(Priority::P2)));
		let report = run(tasks[..1].to_vec(), &edit, &mut writer);
		assert_eq!(writer.calls, ["edit task:a Priority(Some(P2))"]);
		assert_eq!(report.done[0].1[0].title, "A (edited)");
		assert_eq!(report.summary(&edit), "Changed 1 task");
	}
}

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

fn today() -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
}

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
	fn edit(
		&mut self,
		mut task: Event,
		change: Change,
		_: Option<i64>,
	) -> Result<Vec<Event>, String> {
		self.calls.push(format!("edit {} {change:?}", task.id));
		self.fails(&task)?;
		task.title = format!("{} (edited)", task.title);
		Ok(vec![task])
	}

	fn set_status(&mut self, task: &Event, status: TaskStatus) -> Result<Event, String> {
		self.calls.push(format!("{status:?} {}", task.id));
		self.fails(task)?;
		let mut saved = task.clone();
		tb::apply_status(&mut saved, status);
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
		report.summary(&Action::Delete, today()),
		"Deleted 2 of 3 tasks. Could not change “B”: Google said no"
	);

	let mut writer = Fake::default();
	let report = run(tasks.clone(), &Action::Ignore, &mut writer);
	assert_eq!(report.summary(&Action::Ignore, today()), "Ignored 3 tasks");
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
	assert_eq!(report.summary(&edit, today()), "Changed “A”");
}

#[test]
fn a_summary_says_where_the_tasks_went() {
	let tasks = vec![task("a", "A"), task("b", "B")];
	let tomorrow = today() + chrono::Duration::days(1);
	for (action, one, both) in [
		(Action::Complete, "Finished “A”", "Finished 2 tasks"),
		(
			Action::Edit(Edit::Day(today())),
			"Moved “A” to today",
			"Moved 2 tasks to today",
		),
		(
			Action::Edit(Edit::Day(tomorrow)),
			"Moved “A” to tomorrow",
			"Moved 2 tasks to tomorrow",
		),
		(
			Action::Edit(Edit::Backlog(BacklogSection::Someday)),
			"Moved “A” to the backlog",
			"Moved 2 tasks to the backlog",
		),
		(
			Action::Edit(Edit::Triaged),
			"Triaged “A”",
			"Triaged 2 tasks",
		),
	] {
		let report = run(tasks[..1].to_vec(), &action, &mut Fake::default());
		assert_eq!(report.summary(&action, today()), one);
		let report = run(tasks.clone(), &action, &mut Fake::default());
		assert_eq!(report.summary(&action, today()), both);
	}
}

#[test]
fn undo_puts_each_task_back_where_it_was() {
	let mut a = task("a", "A");
	a.details.task_data.as_mut().unwrap().id = 1;
	let mut b = task("b", "B");
	b.details.task_data.as_mut().unwrap().id = 2;
	let at = calendar::at_clock(today() - chrono::Duration::days(2), 0, 0);
	(b.start, b.end) = (at, at + chrono::Duration::days(1));
	let originals = vec![a, b];
	let action = Action::Edit(Edit::Day(today()));
	let report = run(originals.clone(), &action, &mut Fake::default());
	let undo = Undo::of(&originals, &action, &report, |_| Home::Inbox).unwrap();
	assert_eq!(undo.count(), 2);

	// The task has moved to the calendar meanwhile, under another id.
	let mut moved = originals[0].clone();
	moved.id = "tt-a".into();
	let mut writer = Fake::default();
	let report = undo.run(&[moved], &mut writer);
	assert!(report.failed.is_empty());
	assert_eq!(
		writer.calls,
		["edit tt-a Inbox", "edit task:b Day(2026-12-22)"]
	);
}

#[test]
fn undo_reopens_a_finished_task_and_restores_what_an_edit_replaced() {
	let mut original = task("a", "A");
	original
		.details
		.task_data
		.as_mut()
		.unwrap()
		.metadata
		.projects = vec![WORK];
	let originals = [original];
	for (action, call) in [
		(Action::Complete, "Active task:a"),
		(Action::Ignore, "Active task:a"),
		(
			Action::Edit(Edit::Project(None)),
			"edit task:a Projects([9001])",
		),
		(
			Action::Edit(Edit::Priority(None)),
			"edit task:a Priority(None)",
		),
		(Action::Edit(Edit::Estimate(30)), "edit task:a Estimate(0)"),
	] {
		let report = run(originals.to_vec(), &action, &mut Fake::default());
		let undo = Undo::of(&originals, &action, &report, |_| Home::Inbox).unwrap();
		let mut writer = Fake::default();
		undo.run(&originals, &mut writer);
		assert_eq!(writer.calls, [call]);
	}
}

#[test]
fn a_task_with_a_time_goes_back_to_it_with_the_estimate_it_had() {
	let mut timed = task("a", "A");
	timed.all_day = false;
	timed.start = calendar::at_clock(today(), 14, 0);
	timed.end = calendar::at_clock(today(), 14, 45);
	let action = Action::Edit(Edit::Inbox);
	let changes = |task: &Event| match restore(task, &action, Home::Elsewhere) {
		Some(Restore::Changes(changes)) => changes.len(),
		_ => 0,
	};
	// It had no estimate, so the one its time brings is taken off again.
	assert_eq!(changes(&timed), 2);
	let minutes = |timed: &mut Event, minutes| {
		timed.details.task_data.as_mut().unwrap().metadata.minutes = minutes;
	};
	minutes(&mut timed, 45);
	assert_eq!(changes(&timed), 1);
	// Its time and its estimate disagree, which no single change makes.
	minutes(&mut timed, 60);
	assert_eq!(changes(&timed), 0);
}

#[test]
fn what_cannot_be_put_back_offers_no_undo() {
	let plain = task("a", "A");
	let day = Action::Edit(Edit::Day(today()));
	assert!(Undo::possible(&[&plain], &day, |_| Home::Inbox));
	// Nothing moves a task back to a list of the user's own.
	assert!(!Undo::possible(&[&plain], &day, |_| Home::Elsewhere));
	assert!(!Undo::possible(&[&plain], &Action::Delete, |_| Home::Inbox));
	let mut repeating = task("b", "B");
	repeating.details.recurring_event_id = Some("series".into());
	assert!(!Undo::possible(&[&plain, &repeating], &day, |_| {
		Home::Inbox
	}));
	// Its status can still be put back.
	assert!(Undo::possible(&[&repeating], &Action::Complete, |_| {
		Home::Inbox
	}));
}

/// Test runs answer their own writes, so this follows the real path a
/// write takes without reaching Google.
#[test]
fn undoing_a_real_move_puts_the_task_back_on_its_list() {
	let settings = CalendarSettings::default();
	let metadata = tb::Metadata {
		minutes: 25,
		..Default::default()
	};
	let created =
		task_edit::create_inbox_task(&settings, "Undo me", "", None, Some(metadata)).unwrap();
	let mut events = vec![created.clone()];
	let mut writer = GoogleWriter::new(settings.clone(), Vec::new(), &events);
	let home = |task: &Event| Home::of(&task.calendar_id, &settings, &[]);
	for action in [
		Action::Edit(Edit::Day(today())),
		Action::Edit(Edit::Backlog(BacklogSection::NextMonth)),
		Action::Edit(Edit::Priority(Some(Priority::P1))),
		Action::Complete,
		Action::Ignore,
	] {
		let before = events.clone();
		let report = run(before.clone(), &action, &mut writer);
		assert!(
			report.failed.is_empty(),
			"{action:?}: {}",
			report.failures()
		);
		let undo = Undo::of(&before, &action, &report, home).unwrap();
		events = report.done[0].1.clone();
		assert_eq!(undo.tasks(&events).len(), 1);

		let report = undo.run(&events, &mut writer);
		assert!(
			report.failed.is_empty(),
			"{action:?}: {}",
			report.failures()
		);
		events = report.done[0].1.clone();
		let back = &events[0];
		assert_eq!(home(back), Home::Inbox, "{action:?}");
		assert_eq!(back.start.date_naive(), tb::UNDATED, "{action:?}");
		assert_eq!(tb::task_status(back), TaskStatus::Active, "{action:?}");
		assert_eq!(tb::metadata(back).minutes, 25);
		assert_eq!(tb::metadata(back).priority, None);
		assert_eq!(tb::task_key(back), tb::task_key(&created));
	}
}

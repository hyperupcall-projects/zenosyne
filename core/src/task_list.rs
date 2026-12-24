//! How the task lists are laid out, shared by the desktop and the phone: the
//! age groups of the Unfinished list, what a row says about its task, the
//! deck of cards, and which way a card leaves.

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};

use crate::calendar::first_day::FirstDayOfWeek;
use crate::calendar::search::TextQuery;
use crate::calendar::task_sort::{InboxSort, sort_tasks};
use crate::calendar::time_format::{self, TimeFormat};
use crate::calendar::{self, Calendar, Event, deadline, ids};
use crate::config::CalendarSettings;
use crate::task_bulk::{Action, Edit};
use crate::task_input::QuickTask;
use crate::timeblocking::{self as tb, BacklogSection, TaskStatus, UNDATED};

/// The task lists that are sorted by the user's choice, each its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskListKind {
	Unfinished,
	Inbox,
	Today,
	Backlog,
}

impl TaskListKind {
	pub const ALL: [Self; 4] = [Self::Unfinished, Self::Inbox, Self::Today, Self::Backlog];

	/// Whether the list can be worked through a card at a time.
	pub fn has_cards(self) -> bool {
		matches!(self, Self::Unfinished | Self::Inbox)
	}

	/// The heading and explanation of the list while nothing is on it.
	pub fn empty(self) -> (&'static str, &'static str) {
		match self {
			Self::Unfinished => (
				"Nothing unfinished",
				"Tasks land here when their day passes.",
			),
			Self::Inbox => ("Nothing to triage", "New tasks without a day land here."),
			Self::Today => (
				"No tasks left to slot in today",
				"Move a task here from any other list.",
			),
			Self::Backlog => (
				"Nothing on the backlog",
				"Park tasks here to get them out of the way.",
			),
		}
	}
}

impl CalendarSettings {
	pub fn task_sort(&self, list: TaskListKind) -> InboxSort {
		match list {
			TaskListKind::Unfinished => self.overdue_sort,
			TaskListKind::Inbox => self.inbox_sort,
			TaskListKind::Today => self.today_sort,
			TaskListKind::Backlog => self.backlog_sort,
		}
	}

	pub fn set_task_sort(&mut self, list: TaskListKind, sort: InboxSort) {
		*match list {
			TaskListKind::Unfinished => &mut self.overdue_sort,
			TaskListKind::Inbox => &mut self.inbox_sort,
			TaskListKind::Today => &mut self.today_sort,
			TaskListKind::Backlog => &mut self.backlog_sort,
		} = sort;
	}
}

/// How long ago an unfinished task was meant to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
	/// Its deadline passed earlier today.
	Today,
	Yesterday,
	ThisWeek,
	LastWeek,
	Older,
}

impl Age {
	pub const ALL: [Self; 5] = [
		Self::Today,
		Self::Yesterday,
		Self::ThisWeek,
		Self::LastWeek,
		Self::Older,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Today => "Today",
			Self::Yesterday => "Yesterday",
			Self::ThisWeek => "This week",
			Self::LastWeek => "Last week",
			Self::Older => "Older",
		}
	}

	pub fn of(day: NaiveDate, today: NaiveDate, first: FirstDayOfWeek) -> Self {
		let week = first.week_start(today);
		if day >= today {
			Self::Today
		} else if day == today - Duration::days(1) {
			Self::Yesterday
		} else if day >= week {
			Self::ThisWeek
		} else if day >= week - Duration::days(7) {
			Self::LastWeek
		} else {
			Self::Older
		}
	}
}

/// The planning day a task is on, or `None` while it has no date.
pub fn planned_day(task: &Event, day_start_hour: u32) -> Option<NaiveDate> {
	let date = task.start.date_naive();
	if date == UNDATED {
		None
	} else if task.all_day {
		Some(date)
	} else {
		Some(calendar::day_at(task.start, day_start_hour))
	}
}

/// The day an unfinished task was meant to be done: the earlier day it was
/// planned for, or its deadline when it was not planned for one.
pub fn late_day(task: &Event, today: NaiveDate, day_start_hour: u32) -> Option<NaiveDate> {
	planned_day(task, day_start_hour)
		.filter(|day| *day < today)
		.or_else(|| deadline::get(task).map(|deadline| deadline.date))
}

/// A heading in a list, with the tasks under it in the list's order.
#[derive(Debug, Clone, PartialEq)]
pub struct Group<'a> {
	pub label: &'static str,
	pub tasks: Vec<&'a Event>,
	/// The tasks "Move all to today" plans for today. Those already on today
	/// are here for their deadline alone, so moving them would change nothing.
	pub movable: Vec<String>,
}

/// The Unfinished list by age, most recent first. Empty groups are left out.
pub fn by_age<'a>(
	tasks: &[&'a Event],
	settings: &CalendarSettings,
	now: DateTime<Local>,
) -> Vec<Group<'a>> {
	let hour = settings.day_start_hour();
	let today = calendar::day_at(now, hour);
	Age::ALL
		.into_iter()
		.filter_map(|age| {
			let tasks: Vec<_> = tasks
				.iter()
				.copied()
				.filter(|task| {
					let day = late_day(task, today, hour).unwrap_or(today);
					Age::of(day, today, settings.first_day_of_week) == age
				})
				.collect();
			let movable = tasks
				.iter()
				.filter(|task| {
					crate::task_bulk::selectable(task) && planned_day(task, hour) != Some(today)
				})
				.map(|task| task.id.clone())
				.collect();
			(!tasks.is_empty()).then_some(Group {
				label: age.label(),
				tasks,
				movable,
			})
		})
		.collect()
}

/// The backlog's tasks, a planning horizon at a time, each in `sort` order.
pub fn sort_backlog(tasks: &mut [&Event], sort: InboxSort) {
	sort_tasks(tasks, sort);
	tasks.sort_by_key(|task| {
		let section = tb::metadata_ref(task)
			.map_or_else(BacklogSection::default, |metadata| metadata.backlog_section);
		BacklogSection::ALL
			.iter()
			.position(|other| *other == section)
	});
}

/// Tasks finished today, last changed first: those changed today, those
/// planned for today when nothing says when they changed, and those finished
/// in this session, whose keys are `here`.
pub fn finished_today<'a>(
	events: &'a [Event],
	here: &BTreeSet<String>,
	settings: &CalendarSettings,
	now: DateTime<Local>,
) -> Vec<&'a Event> {
	let hour = settings.day_start_hour();
	let today = calendar::day_at(now, hour);
	let mut tasks: Vec<&Event> = events
		.iter()
		.filter(|event| {
			event.is_task()
				&& event.completed
				&& tb::metadata_ref(event)
					.is_none_or(|metadata| !metadata.ignored && metadata.habit_id.is_none())
				&& (here.contains(&tb::task_key(event))
					|| match event.details.task_updated_at {
						Some(at) => calendar::day_at(at.with_timezone(&Local), hour) == today,
						None => planned_day(event, hour) == Some(today),
					})
		})
		.collect();
	tasks.sort_by_key(|task| std::cmp::Reverse(task.details.task_updated_at));
	tasks
}

/// A day as a row says it: "Today", "Yesterday", "3 days ago", "Friday", or
/// "Dec 16" once it is a week or more away.
pub fn relative_day(day: NaiveDate, today: NaiveDate) -> String {
	match (day - today).num_days() {
		0 => "Today".to_owned(),
		1 => "Tomorrow".to_owned(),
		-1 => "Yesterday".to_owned(),
		days @ -6..=-2 => format!("{} days ago", -days),
		2..=6 => day.format("%A").to_string(),
		_ if day.year() == today.year() => day.format("%b %-d").to_string(),
		_ => day.format("%b %-d, %Y").to_string(),
	}
}

/// "1h 30m", "45m" or "2h".
pub fn duration(minutes: u32) -> String {
	match (minutes / 60, minutes % 60) {
		(0, minutes) => format!("{minutes}m"),
		(hours, 0) => format!("{hours}h"),
		(hours, minutes) => format!("{hours}h {minutes}m"),
	}
}

/// The lengths a card offers for a task, in minutes.
pub const ESTIMATES: [u32; 7] = [5, 15, 30, 45, 60, 90, 120];

/// What a row says under a task's title, in the order it is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowMeta {
	/// The day it is planned for, and whether that has passed.
	pub day: Option<(String, bool)>,
	pub time: Option<String>,
	/// Its deadline, and whether that has passed.
	pub deadline: Option<(String, bool)>,
	pub estimate: Option<String>,
	pub projects: Vec<u64>,
	pub labels: Vec<String>,
}

impl RowMeta {
	/// `on_day` leaves the day out when it is the one given, for a list whose
	/// tasks are all planned for it.
	pub fn of(
		task: &Event,
		settings: &CalendarSettings,
		format: TimeFormat,
		now: DateTime<Local>,
		on_day: Option<NaiveDate>,
	) -> Self {
		let hour = settings.day_start_hour();
		let today = calendar::day_at(now, hour);
		let metadata = tb::metadata(task);
		let open = !task.completed;
		let day = planned_day(task, hour);
		Self {
			day: day
				.filter(|day| Some(*day) != on_day)
				.map(|day| (relative_day(day, today), open && day < today)),
			time: day
				.filter(|_| !task.all_day)
				.map(|_| time_format::clock(task.start, format)),
			deadline: deadline::get(task).map(|deadline| {
				let mut label =
					format!("Due {}", lowercase_day(&relative_day(deadline.date, today)));
				if let Some(time) = deadline.time {
					label = format!("{label} {}", time_format::clock(time, format));
				}
				(label, open && deadline.is_past(now.naive_local()))
			}),
			estimate: (metadata.minutes > 0).then(|| duration(metadata.minutes)),
			projects: metadata.projects,
			labels: metadata.labels,
		}
	}

	pub fn is_empty(&self) -> bool {
		*self == Self::default()
	}
}

/// The line under a title whose [`RowMeta`] is empty: the priority, which
/// only the ring shows otherwise, or that there is nothing.
pub fn bare_line(task: &Event) -> &'static str {
	tb::metadata_ref(task)
		.and_then(|metadata| metadata.priority)
		.map_or("No details yet", tb::Priority::label)
}

/// "today" after another word, where "Friday" and "Dec 16" keep their capital.
pub(crate) fn lowercase_day(day: &str) -> String {
	match day {
		"Today" | "Tomorrow" | "Yesterday" => day.to_lowercase(),
		_ => day.to_owned(),
	}
}

/// What is typed into a list's field, as a search. It finds the tasks holding
/// the text, or holding what is left of it without its quick-add keywords, so
/// "call sam tomorrow" finds "Call Sam".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finder {
	text: TextQuery,
	title: TextQuery,
}

impl Finder {
	pub fn new(text: &str, task: &QuickTask) -> Self {
		Self {
			text: TextQuery::new(text),
			title: TextQuery::new(&task.title),
		}
	}

	/// Whether nothing is filtered out: the field is blank, or holds only
	/// keywords so far.
	pub fn is_empty(&self) -> bool {
		self.title.is_empty()
	}

	pub fn matches(&self, event: &Event) -> bool {
		self.title.matches(event) || self.text.matches(event)
	}
}

/// Where a task typed into the field will show up.
pub fn destination(task: &QuickTask, today: NaiveDate) -> String {
	task.due
		.map_or_else(|| "Inbox".to_owned(), |day| relative_day(day, today))
}

/// What the bar says once a typed task was added.
pub fn added(title: &str, due: Option<NaiveDate>, today: NaiveDate) -> String {
	match due {
		Some(day) => format!(
			"Added “{title}” for {}",
			lowercase_day(&relative_day(day, today))
		),
		None => format!("Added “{title}” to the Inbox"),
	}
}

/// The days "Another day" offers before its date picker.
pub fn quick_days(today: NaiveDate) -> [(&'static str, NaiveDate); 3] {
	let ahead = 7 - i64::from(today.weekday().num_days_from_monday());
	[
		("Today", today),
		("Tomorrow", today + Duration::days(1)),
		("Next Monday", today + Duration::days(ahead)),
	]
}

/// The list a Google Task is on, as far as moving it back there goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
	Inbox,
	Triaged,
	Backlog,
	/// A list of the user's own, which nothing here moves tasks to.
	Elsewhere,
}

impl Home {
	pub fn of(calendar_id: &str, settings: &CalendarSettings, calendars: &[Calendar]) -> Self {
		let is = |chosen: &Option<String>, default: &str, local: &str| match chosen {
			Some(chosen) => ids::bare_list(chosen) == ids::bare_list(calendar_id),
			None => {
				ids::bare_list(calendar_id).eq_ignore_ascii_case(default)
					|| ids::bare_list(calendar_id) == ids::bare_list(local)
					|| calendars.iter().any(|calendar| {
						calendar.id == calendar_id
							&& calendar.is_task_list()
							&& calendar.name.trim().eq_ignore_ascii_case(default)
					})
			}
		};
		if is(
			&settings.inbox_list,
			calendar::scheduled::DEFAULT_LIST,
			calendar::scheduled::LOCAL_INBOX,
		) {
			Self::Inbox
		} else if is(
			&settings.backlog_list,
			CalendarSettings::DEFAULT_BACKLOG_LIST,
			"local-backlog",
		) {
			Self::Backlog
		} else if is(
			&settings.triaged_list,
			CalendarSettings::DEFAULT_TRIAGED_LIST,
			"local-triaged",
		) {
			Self::Triaged
		} else {
			Self::Elsewhere
		}
	}
}

/// The order a list's cards come up in. A card that is skipped goes to the
/// back, and the one on top stays there while the list changes around it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Deck {
	/// The task on top, by key, once one was looked at.
	top: Option<String>,
	/// The tasks put to the back, by key, in the order they were.
	skipped: Vec<String>,
}

impl Deck {
	/// The cards left, the one on top first.
	pub fn order<'a>(&self, shown: &[&'a Event]) -> Vec<&'a Event> {
		let mut cards = shown.to_vec();
		// A stable sort: cards not skipped keep the list's order.
		cards.sort_by_cached_key(|task| {
			let key = tb::task_key(task);
			if self.top.as_ref() == Some(&key) {
				return 0;
			}
			self.skipped
				.iter()
				.position(|skipped| *skipped == key)
				.map_or(1, |position| position + 2)
		});
		cards
	}

	/// Keeps `task` on top, whatever changing it does to the list's order.
	pub fn hold(&mut self, task: &Event) {
		self.top = Some(tb::task_key(task));
	}

	/// Puts `task` at the back.
	pub fn skip(&mut self, task: &Event) {
		let key = tb::task_key(task);
		self.skipped.retain(|skipped| *skipped != key);
		self.skipped.push(key);
		self.top = None;
	}

	/// Moves on from `task`, which is leaving the list. Should it come back,
	/// as when that is undone, it comes back on top.
	pub fn pass(&mut self, task: &Event) {
		let key = tb::task_key(task);
		self.skipped.retain(|skipped| *skipped != key);
		self.top = Some(key);
	}
}

/// How long a card takes to leave, in milliseconds.
pub const SWIPE_MILLIS: u64 = 260;
/// How far a finger has to drag a card before letting go sends it off, as a
/// share of the card's width.
pub const SWIPE_SHARE: f64 = 0.3;

/// Which way a card leaves: right when the task was dealt with, and left when
/// it was put off or thrown out.
pub fn leaves_right(action: &Action) -> bool {
	match action {
		Action::Complete => true,
		Action::Edit(Edit::Backlog(_)) => false,
		Action::Edit(_) => true,
		Action::Ignore | Action::Delete => false,
	}
}

/// How far along a card that left `elapsed` ago is, from 0 to 1. It starts
/// slowly and speeds up, like a card pushed off a table.
pub fn swipe_progress(elapsed: std::time::Duration) -> f32 {
	let share = elapsed.as_secs_f32() * 1000.0 / SWIPE_MILLIS as f32;
	share.clamp(0.0, 1.0).powf(1.6)
}

/// Whether a task still needs doing, so its row offers to do something to it.
pub fn open(task: &Event) -> bool {
	tb::task_status(task) == TaskStatus::Active
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::at_clock;
	use crate::timeblocking::Priority;

	fn day(year: i32, month: u32, day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(year, month, day).unwrap()
	}

	fn task(id: i64, on: NaiveDate) -> Event {
		let start = at_clock(on, 0, 0);
		let mut task = Event {
			all_day: true,
			..Event::new(
				format!("task:{id}"),
				"tasks:inbox",
				format!("Task {id}"),
				start,
				start + Duration::days(1),
			)
		};
		task.details.task_data = Some(crate::task_db::TaskData {
			id,
			metadata: tb::Metadata::default(),
		});
		task
	}

	fn metadata(task: &mut Event) -> &mut tb::Metadata {
		&mut task.details.task_data.as_mut().unwrap().metadata
	}

	#[test]
	fn unfinished_tasks_are_grouped_by_how_long_ago_their_day_was() {
		let settings = CalendarSettings {
			first_day_of_week: FirstDayOfWeek::Monday,
			..Default::default()
		};
		// A Thursday.
		let now = at_clock(day(2026, 12, 24), 12, 0);
		let mut past_deadline = task(6, UNDATED);
		metadata(&mut past_deadline).deadline = Some(deadline::parse_input("2026-12-23").unwrap());
		let mut planned_today = task(7, day(2026, 12, 24));
		metadata(&mut planned_today).deadline = Some(deadline::parse_input("2026-12-21").unwrap());
		let tasks = [
			task(1, day(2026, 12, 23)),
			task(2, day(2026, 12, 22)),
			task(3, day(2026, 12, 20)),
			task(4, day(2026, 12, 14)),
			task(5, day(2026, 12, 13)),
			past_deadline,
			planned_today,
		];
		let refs: Vec<_> = tasks.iter().collect();
		let groups: Vec<_> = by_age(&refs, &settings, now)
			.into_iter()
			.map(|group| {
				(
					group.label,
					group.tasks.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
					group.movable.len(),
				)
			})
			.collect();
		let ids = |ids: &[i64]| {
			ids.iter()
				.map(|id| format!("task:{id}"))
				.collect::<Vec<_>>()
		};
		assert_eq!(
			groups,
			[
				("Yesterday", ids(&[1, 6]), 2),
				// On today already, so moving it there would change nothing.
				("This week", ids(&[2, 7]), 1),
				("Last week", ids(&[3, 4]), 2),
				("Older", ids(&[5]), 1),
			]
		);
	}

	#[test]
	fn a_deadline_that_passed_this_morning_is_under_today() {
		let settings = CalendarSettings::default();
		let mut late = task(1, UNDATED);
		metadata(&mut late).deadline = Some(deadline::parse_input("2026-12-24 09:00").unwrap());
		let groups = by_age(&[&late], &settings, at_clock(day(2026, 12, 24), 12, 0));
		assert_eq!(groups.len(), 1);
		assert_eq!(groups[0].label, "Today");
	}

	#[test]
	fn days_near_today_are_named_and_the_rest_are_dated() {
		let today = day(2026, 12, 24);
		for (other, label) in [
			(day(2026, 12, 24), "Today"),
			(day(2026, 12, 25), "Tomorrow"),
			(day(2026, 12, 23), "Yesterday"),
			(day(2026, 12, 18), "6 days ago"),
			(day(2026, 12, 17), "Dec 17"),
			(day(2026, 12, 30), "Wednesday"),
			(day(2026, 12, 31), "Dec 31"),
			(day(2027, 1, 4), "Jan 4, 2027"),
		] {
			assert_eq!(relative_day(other, today), label);
		}
	}

	#[test]
	fn a_row_says_when_a_task_was_due_and_what_it_carries() {
		let settings = CalendarSettings::default();
		let today = day(2026, 12, 24);
		let now = at_clock(today, 12, 0);
		let format = TimeFormat::TwentyFourHour;
		let plain = task(1, UNDATED);
		assert!(RowMeta::of(&plain, &settings, format, now, None).is_empty());

		let mut full = task(2, day(2026, 12, 22));
		full.all_day = false;
		full.start = at_clock(day(2026, 12, 22), 14, 30);
		metadata(&mut full).minutes = 90;
		metadata(&mut full).projects = vec![3];
		metadata(&mut full).labels = vec!["errand".into()];
		metadata(&mut full).deadline = Some(deadline::parse_input("2026-12-25").unwrap());
		let meta = RowMeta::of(&full, &settings, format, now, None);
		assert_eq!(meta.day, Some(("2 days ago".into(), true)));
		assert_eq!(meta.time.as_deref(), Some("14:30"));
		assert_eq!(meta.deadline, Some(("Due tomorrow".into(), false)));
		assert_eq!(meta.estimate.as_deref(), Some("1h 30m"));
		assert_eq!(meta.projects, [3]);
		assert_eq!(meta.labels, ["errand"]);

		// Every task on the Today list is planned for today, so it goes unsaid.
		let on_today = task(3, today);
		assert!(RowMeta::of(&on_today, &settings, format, now, Some(today)).is_empty());
		// A finished task is no longer late.
		full.completed = true;
		let meta = RowMeta::of(&full, &settings, format, now, None);
		assert_eq!(meta.day, Some(("2 days ago".into(), false)));
	}

	#[test]
	fn the_backlog_keeps_its_horizons_whatever_the_order_within_them() {
		let mut soon = task(1, UNDATED);
		metadata(&mut soon).backlog_section = BacklogSection::NextMonth;
		let mut urgent = task(2, UNDATED);
		metadata(&mut urgent).backlog_section = BacklogSection::Someday;
		metadata(&mut urgent).priority = Some(Priority::P1);
		let someday = task(3, UNDATED);
		let mut tasks = [&someday, &urgent, &soon];
		sort_backlog(&mut tasks, InboxSort::Priority);
		assert_eq!(
			tasks.map(|task| task.id.as_str()),
			["task:1", "task:2", "task:3"]
		);
	}

	#[test]
	fn tasks_finished_today_are_listed_but_habits_and_ignored_ones_are_not() {
		let settings = CalendarSettings::default();
		let today = day(2026, 12, 24);
		let now = at_clock(today, 12, 0);
		let done = |id, on, updated: Option<DateTime<Local>>| {
			let mut task = task(id, on);
			task.completed = true;
			task.details.task_updated_at = updated.map(|at| at.to_utc());
			task
		};
		let mut ignored = done(3, UNDATED, Some(now));
		metadata(&mut ignored).ignored = true;
		let mut habit = done(4, today, None);
		metadata(&mut habit).habit_id = Some("stretch".into());
		let events = [
			done(1, UNDATED, Some(at_clock(today, 9, 0))),
			done(2, UNDATED, Some(at_clock(day(2026, 12, 20), 9, 0))),
			ignored,
			habit,
			done(5, today, None),
			done(6, day(2026, 12, 20), None),
			task(7, today),
		];
		let ids = |here: &BTreeSet<String>| {
			finished_today(&events, here, &settings, now)
				.iter()
				.map(|task| task.id.clone())
				.collect::<Vec<_>>()
		};
		assert_eq!(ids(&BTreeSet::new()), ["task:1", "task:5"]);
		// One finished here counts though nothing says when.
		assert_eq!(
			ids(&BTreeSet::from(["6".into()])),
			["task:1", "task:5", "task:6"]
		);
	}

	#[test]
	fn a_skipped_card_goes_to_the_back_and_the_top_one_stays_put() {
		let tasks = [task(1, UNDATED), task(2, UNDATED), task(3, UNDATED)];
		let [a, b, c] = &tasks;
		let order = |deck: &Deck, shown: &[&Event]| {
			deck.order(shown)
				.iter()
				.map(|task| task.title.clone())
				.collect::<Vec<_>>()
		};
		let mut deck = Deck::default();
		assert_eq!(order(&deck, &[a, b, c]), ["Task 1", "Task 2", "Task 3"]);
		deck.skip(a);
		assert_eq!(order(&deck, &[a, b, c]), ["Task 2", "Task 3", "Task 1"]);
		deck.skip(b);
		deck.skip(c);
		assert_eq!(order(&deck, &[a, b, c]), ["Task 1", "Task 2", "Task 3"]);

		// Changing the card on top may reorder the list, but not the deck.
		let mut deck = Deck::default();
		deck.hold(b);
		assert_eq!(order(&deck, &[c, a, b]), ["Task 2", "Task 3", "Task 1"]);

		// One that left and came back, as after Undo, is on top again.
		deck.pass(b);
		assert_eq!(order(&deck, &[a, c]), ["Task 1", "Task 3"]);
		assert_eq!(order(&deck, &[a, b, c]), ["Task 2", "Task 1", "Task 3"]);
	}

	#[test]
	fn cards_leave_right_when_dealt_with_and_left_when_put_off() {
		assert!(leaves_right(&Action::Complete));
		assert!(leaves_right(&Action::Edit(Edit::Triaged)));
		assert!(leaves_right(&Action::Edit(Edit::Day(day(2026, 12, 24)))));
		assert!(!leaves_right(&Action::Edit(Edit::Backlog(
			BacklogSection::Someday
		))));
		assert!(!leaves_right(&Action::Ignore));
		assert!(!leaves_right(&Action::Delete));
		let at = |millis| swipe_progress(std::time::Duration::from_millis(millis));
		assert_eq!(at(0), 0.0);
		assert!(at(100) > 0.0 && at(100) < at(200));
		assert_eq!(at(SWIPE_MILLIS * 2), 1.0);
	}

	#[test]
	fn a_lists_home_is_found_by_choice_by_name_and_by_its_local_stand_in() {
		let mut settings = CalendarSettings::default();
		assert_eq!(Home::of("tasks:Inbox", &settings, &[]), Home::Inbox);
		assert_eq!(
			Home::of(calendar::scheduled::LOCAL_INBOX, &settings, &[]),
			Home::Inbox
		);
		assert_eq!(Home::of("tasks:Backlog", &settings, &[]), Home::Backlog);
		assert_eq!(
			Home::of("tasks:local-triaged", &settings, &[]),
			Home::Triaged
		);
		assert_eq!(Home::of("tasks:shopping", &settings, &[]), Home::Elsewhere);
		settings.backlog_list = Some("tasks:shopping".into());
		assert_eq!(Home::of("tasks:shopping", &settings, &[]), Home::Backlog);
	}

	#[test]
	fn the_field_finds_tasks_with_or_without_its_keywords() {
		let today = day(2026, 12, 24);
		let find = |text: &str| {
			let task = crate::task_input::quick_task(
				text,
				today,
				&crate::config::ProjectsSettings::default(),
			);
			Finder::new(text, &task)
		};
		let mut call = task(1, UNDATED);
		call.title = "Call Sam".into();
		let mut plan = task(2, UNDATED);
		plan.title = "Plan tomorrow".into();
		assert!(find("").is_empty());
		assert!(find("call sam tomorrow").matches(&call));
		assert!(!find("call sam tomorrow").matches(&plan));
		// The keyword itself is still found in a title that holds it.
		assert!(find("plan tomorrow").matches(&plan));
		// Only a keyword: everything stays until there is a word to look for.
		assert!(find("p1").is_empty() && find("p1").matches(&call));
	}
}

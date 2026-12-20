//! What an item's read-only view shows, worked out once for both apps.
//!
//! An item on the calendar opens read-only, with what is needed most of the
//! time; everything else waits behind Edit. What that is depends on the kind:
//!
//! - an event: when, where, who is coming, and its notes (each app puts its
//!   own join and reply buttons beside these);
//! - a time block: when, and the tasks planned in it;
//! - a habit: when, and whether it is done;
//! - a task: when or which block, whether it is done, and its deadline.
//!
//! Settings that are rarely looked at (notifications, availability,
//! visibility, colors, guest permissions) are left to the editor. A fact
//! with no value is left out rather than shown empty. Sleep has its own
//! editor and no summary.

use chrono::{DateTime, Datelike, Local, NaiveDate};

use super::time_format::{self, TimeFormat};
use super::{Calendar, Event, EventKind, deadline, meeting};
use crate::config::{CalendarSettings, ProjectsSettings};
use crate::places::Place;
use crate::recurrence::{self, RepeatMode};
use crate::timeblocking as tb;
use std::collections::BTreeMap;

/// What a summary is worked out against.
pub struct Context<'a> {
	pub settings: &'a CalendarSettings,
	pub calendars: &'a [Calendar],
	pub projects: &'a ProjectsSettings,
	/// The saved places, and which of them each event is at.
	pub places: &'a [Place],
	pub event_places: &'a BTreeMap<String, u64>,
	/// Everything loaded: a time block's tasks and a task's block are found
	/// among these.
	pub events: &'a [Event],
	pub time_format: TimeFormat,
	pub now: DateTime<Local>,
	/// The series' repeat rule once it has loaded. An occurrence does not
	/// carry its own.
	pub rule: Option<&'a recurrence::Rule>,
}

/// One line of the summary: a label over its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
	pub label: &'static str,
	pub value: String,
	/// Drawn as a warning, such as a deadline that has passed.
	pub urgent: bool,
}

/// A task planned in a time block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTask {
	pub id: String,
	pub title: String,
	pub done: bool,
	pub minutes: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
	pub kind: EventKind,
	/// The day or days it falls on, such as "Today, December 18", or
	/// "No date" for an undated task.
	pub date: String,
	/// Its times and length, such as "9 – 10:30a · 1h 30m" or "All day".
	pub time: Option<String>,
	/// How it repeats, such as "Weekly on Monday".
	pub repeats: Option<String>,
	/// Whether a task or habit is done. `None` for what cannot be done.
	pub done: Option<bool>,
	/// The tasks planned in a time block, in the order they are laid out.
	pub tasks: Vec<PlannedTask>,
	/// The other facts, in the order they are shown.
	pub facts: Vec<Fact>,
	/// The notes, trimmed. Empty when there are none.
	pub description: String,
}

impl Summary {
	/// The summary of `event`, or `None` for a night of sleep, which has its
	/// own editor.
	pub fn of(event: &Event, context: &Context<'_>) -> Option<Self> {
		let kind = event.kind(context.settings, context.calendars);
		if kind == EventKind::Sleep {
			return None;
		}
		let task = event.is_task();
		let (date, time) = when(event, context.now, context.time_format);
		let mut facts = Vec::new();
		let mut fact = |label: &'static str, value: Option<String>| {
			if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
				facts.push(Fact {
					label,
					value,
					urgent: false,
				});
			}
		};

		let done = (task || event.details.habit).then_some(event.completed);
		if done.is_some() {
			fact("Status", Some(status(event, context)));
		}
		if task {
			let block = tb::block_of(
				event,
				context
					.events
					.iter()
					.filter(|other| tb::is_block(other, context.settings)),
				context.settings.day_start_hour(),
			);
			fact(
				"Time block",
				block.map(|block| {
					format!(
						"{} · {}",
						block.title,
						time_format::range(block.start, block.end, context.time_format)
					)
				}),
			);
		}
		// Pushed last below, so it can be flagged once the others are in.
		let deadline = task
			.then(|| deadline::get(event))
			.flatten()
			.map(|deadline| {
				(
					deadline_label(deadline, context),
					!event.completed && deadline.is_past(context.now.naive_local()),
				)
			});
		if let Some((value, urgent)) = deadline {
			facts.push(Fact {
				label: "Deadline",
				value,
				urgent,
			});
		}
		let mut fact = |label: &'static str, value: Option<String>| {
			if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
				facts.push(Fact {
					label,
					value,
					urgent: false,
				});
			}
		};
		if task {
			let metadata = tb::metadata(event);
			fact("Priority", metadata.priority.map(|p| p.label().to_owned()));
			fact(
				"Estimate",
				(metadata.minutes > 0).then(|| duration_label(i64::from(metadata.minutes))),
			);
		}
		fact("Location", location(event, context));
		if matches!(kind, EventKind::External | EventKind::AppEvent) {
			fact("Organizer", organizer(event));
			fact("Guests", guests(event));
			fact("Calendar", calendar_name(event, context));
		}
		let (projects, labels) = organization(event);
		fact(
			"Projects",
			Some(
				projects
					.iter()
					.filter_map(|id| context.projects.get(*id))
					.map(|project| project.name.clone())
					.collect::<Vec<_>>()
					.join(", "),
			),
		);
		fact(
			"Labels",
			Some(
				labels
					.iter()
					.map(|label| format!("#{label}"))
					.collect::<Vec<_>>()
					.join(" "),
			),
		);

		let tasks = if kind == EventKind::TimeBlock {
			tb::tasks_in(
				event,
				context.events.iter().filter(|other| other.is_task()),
				context.settings.day_start_hour(),
			)
			.into_iter()
			.map(|task| PlannedTask {
				id: task.id.clone(),
				title: task.title.clone(),
				done: task.completed,
				minutes: tb::membership::task_minutes(task),
			})
			.collect()
		} else {
			Vec::new()
		};

		Some(Self {
			kind,
			date,
			time,
			repeats: repeats(event, context.rule),
			done,
			tasks,
			facts,
			description: event.details.description.trim().to_owned(),
		})
	}

	/// How far through its tasks a time block is, such as "2 of 5 done".
	pub fn progress(&self) -> Option<String> {
		(!self.tasks.is_empty()).then(|| {
			let done = self.tasks.iter().filter(|task| task.done).count();
			format!("{done} of {} done", self.tasks.len())
		})
	}
}

/// The day and the times, in words.
fn when(event: &Event, now: DateTime<Local>, format: TimeFormat) -> (String, Option<String>) {
	let start = event.start.date_naive();
	if event.is_task() && start == tb::UNDATED {
		return ("No date".to_owned(), None);
	}
	let today = now.date_naive();
	if event.all_day {
		// Google's end is the day after the last one covered.
		let last = event
			.end
			.date_naive()
			.pred_opt()
			.unwrap_or(start)
			.max(start);
		if last == start {
			return (day_label(start, today), Some("All day".to_owned()));
		}
		let days = (last - start).num_days() + 1;
		return (
			format!("{} – {}", day_label(start, today), day_label(last, today)),
			Some(format!("All day · {days} days")),
		);
	}
	let minutes = (event.end - event.start).num_minutes();
	let end = event.end.date_naive();
	let times = if end == start {
		time_format::range(event.start, event.end, format)
	} else {
		format!(
			"{} – {} {}",
			time_format::clock(event.start, format),
			event.end.format("%a"),
			time_format::clock(event.end, format)
		)
	};
	(
		day_label(start, today),
		Some(format!("{times} · {}", duration_label(minutes))),
	)
}

/// "Today, December 18", "Friday, December 19", or with the year when it is
/// not this one.
fn day_label(day: NaiveDate, today: NaiveDate) -> String {
	let name = match (day - today).num_days() {
		0 => "Today".to_owned(),
		1 => "Tomorrow".to_owned(),
		-1 => "Yesterday".to_owned(),
		_ => day.format("%A").to_string(),
	};
	if day.year() == today.year() {
		format!("{name}, {}", day.format("%B %-d"))
	} else {
		format!("{name}, {}", day.format("%B %-d, %Y"))
	}
}

/// "45m", "1h" or "1h 30m"; a day or more as "2d 3h".
pub fn duration_label(minutes: i64) -> String {
	let minutes = minutes.max(0);
	let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
	match (days, hours, rest) {
		(0, 0, rest) => format!("{rest}m"),
		(0, hours, 0) => format!("{hours}h"),
		(0, hours, rest) => format!("{hours}h {rest}m"),
		(days, 0, _) => format!("{days}d"),
		(days, hours, _) => format!("{days}d {hours}h"),
	}
}

fn repeats(event: &Event, loaded: Option<&recurrence::Rule>) -> Option<String> {
	let anchor = event.start.date_naive();
	let own = || {
		recurrence::Rule::from_recurrence(
			anchor,
			&recurrence::Recurrence::from_lines(&event.details.recurrence),
		)
	};
	let rule = loaded
		.filter(|rule| rule.repeat != RepeatMode::Never)
		.cloned()
		.or_else(|| Some(own()).filter(|rule| rule.repeat != RepeatMode::Never));
	match rule {
		Some(rule) => Some(rule.summary(anchor)),
		None if event.is_task() && tb::repeats_with_block(event) => {
			Some("Repeats with its time block".to_owned())
		}
		None if event.is_recurring() => Some("Repeats".to_owned()),
		None => None,
	}
}

fn status(event: &Event, context: &Context<'_>) -> String {
	if event.is_task() {
		return match tb::task_status(event) {
			tb::TaskStatus::Active => "Not done",
			tb::TaskStatus::Completed => "Done",
			tb::TaskStatus::Ignored => "Ignored",
		}
		.to_owned();
	}
	if !event.completed {
		return "Not done".to_owned();
	}
	match event.details.habit_completed_at {
		Some(when) if when.date_naive() == event.start.date_naive() => {
			format!("Done at {}", time_format::clock(when, context.time_format))
		}
		Some(when) => format!(
			"Done at {} ({})",
			time_format::clock(when, context.time_format),
			when.format("%b %-d")
		),
		None => "Done".to_owned(),
	}
}

fn deadline_label(deadline: deadline::Deadline, context: &Context<'_>) -> String {
	let today = context.now.date_naive();
	let day = match (deadline.date - today).num_days() {
		0 => "Today".to_owned(),
		1 => "Tomorrow".to_owned(),
		-1 => "Yesterday".to_owned(),
		_ if deadline.date.year() == today.year() => deadline.date.format("%a, %b %-d").to_string(),
		_ => deadline.date.format("%a, %b %-d, %Y").to_string(),
	};
	match deadline.time {
		Some(time) => format!("{day} · {}", time_format::clock(time, context.time_format)),
		None => day,
	}
}

/// A saved place by its name, or the location as Google has it.
fn location(event: &Event, context: &Context<'_>) -> Option<String> {
	crate::places::place_of(context.places, context.event_places, event)
		.and_then(|id| context.places.iter().find(|place| place.id == id))
		.map(|place| place.name.clone())
		.or_else(|| Some(event.details.location.trim().to_owned()))
}

/// Who invited the user, when it was not the user.
fn organizer(event: &Event) -> Option<String> {
	let details = &event.details;
	if details.attendance.organizer || details.attendance.guests.is_empty() {
		return None;
	}
	Some(if details.organizer.trim().is_empty() {
		details.organizer_email.clone()
	} else {
		details.organizer.clone()
	})
}

/// How many are coming, such as "5 guests · 3 yes, 1 maybe, 1 awaiting".
fn guests(event: &Event) -> Option<String> {
	let guests = &event.details.attendance.guests;
	if guests.is_empty() {
		let count = event.details.attendees.len();
		return (count > 0).then(|| plural(count, "guest"));
	}
	let count = |response| {
		guests
			.iter()
			.filter(|guest| guest.response == response)
			.count()
	};
	let replies: Vec<String> = [
		(meeting::Response::Accepted, "yes"),
		(meeting::Response::Declined, "no"),
		(meeting::Response::Tentative, "maybe"),
		(meeting::Response::NeedsAction, "awaiting"),
	]
	.into_iter()
	.filter_map(|(response, word)| {
		let n = count(response);
		(n > 0).then(|| format!("{n} {word}"))
	})
	.collect();
	Some(format!(
		"{} · {}",
		plural(guests.len(), "guest"),
		replies.join(", ")
	))
}

fn plural(count: usize, noun: &str) -> String {
	if count == 1 {
		format!("1 {noun}")
	} else {
		format!("{count} {noun}s")
	}
}

/// The calendar it is on, worth naming only when there is more than one.
fn calendar_name(event: &Event, context: &Context<'_>) -> Option<String> {
	let calendars = context
		.calendars
		.iter()
		.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(context.settings))
		.count();
	if calendars < 2 {
		return None;
	}
	context
		.calendars
		.iter()
		.find(|calendar| calendar.id == event.calendar_id)
		.map(|calendar| calendar.name.clone())
}

/// Its projects and labels, wherever this kind of item keeps them.
fn organization(event: &Event) -> (Vec<u64>, Vec<String>) {
	match tb::metadata_ref(event) {
		Some(metadata) if event.is_task() => (metadata.projects.clone(), metadata.labels.clone()),
		_ => (event.details.projects.clone(), event.details.labels.clone()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{Calendar, colors};
	use chrono::TimeZone;

	fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
		Local
			.with_ymd_and_hms(2026, 12, day, hour, minute, 0)
			.single()
			.unwrap()
	}

	fn calendars() -> Vec<Calendar> {
		["primary", "work"]
			.into_iter()
			.map(|id| Calendar {
				id: id.into(),
				name: format!("{id} calendar"),
				color: colors::TASK,
				primary: id == "primary",
				selected_by_google: true,
				description: String::new(),
				owned: false,
			})
			.collect()
	}

	struct Fixture {
		settings: CalendarSettings,
		calendars: Vec<Calendar>,
		projects: ProjectsSettings,
		events: Vec<Event>,
	}

	impl Fixture {
		fn new(events: Vec<Event>) -> Self {
			let settings = CalendarSettings {
				app_calendar: Some("app".into()),
				..Default::default()
			};
			Self {
				settings,
				calendars: calendars(),
				projects: ProjectsSettings::default(),
				events,
			}
		}

		fn summary(&self, id: &str) -> Option<Summary> {
			let event = self.events.iter().find(|event| event.id == id).unwrap();
			Summary::of(
				event,
				&Context {
					settings: &self.settings,
					calendars: &self.calendars,
					projects: &self.projects,
					places: &[],
					event_places: &BTreeMap::new(),
					events: &self.events,
					time_format: TimeFormat::Compact,
					now: at(18, 8, 0),
					rule: None,
				},
			)
		}
	}

	fn labels(summary: &Summary) -> Vec<&'static str> {
		summary.facts.iter().map(|fact| fact.label).collect()
	}

	#[test]
	fn a_meeting_shows_when_where_who_and_how_to_join() {
		let mut meeting = Event::new("standup", "work", "Standup", at(18, 9, 0), at(18, 10, 30));
		meeting.details.location = "Room 4".into();
		meeting.details.meeting = "https://meet.google.com/abc-defg-hij".into();
		meeting.details.organizer = "Sam".into();
		meeting.details.description = "  Agenda in the doc \n".into();
		meeting.details.attendance.own_email = Some("me@example.com".into());
		for (email, response) in [
			("me@example.com", meeting::Response::Accepted),
			("sam@example.com", meeting::Response::Accepted),
			("kim@example.com", meeting::Response::NeedsAction),
		] {
			meeting.details.attendance.guests.push(meeting::Guest {
				email: email.into(),
				name: String::new(),
				response,
				optional: false,
			});
		}
		let fixture = Fixture::new(vec![meeting]);
		let summary = fixture.summary("standup").unwrap();
		assert_eq!(summary.kind, EventKind::External);
		assert_eq!(summary.date, "Today, December 18");
		assert_eq!(summary.time.as_deref(), Some("9 – 10:30a · 1h 30m"));
		assert_eq!(summary.done, None);
		assert_eq!(
			labels(&summary),
			["Location", "Organizer", "Guests", "Calendar"]
		);
		assert_eq!(summary.facts[2].value, "3 guests · 2 yes, 1 awaiting");
		assert_eq!(summary.facts[3].value, "work calendar");
		assert_eq!(summary.description, "Agenda in the doc");
	}

	#[test]
	fn empty_facts_and_editor_only_settings_are_left_out() {
		let event = Event::new("lunch", "primary", "Lunch", at(19, 12, 0), at(19, 13, 0));
		let mut fixture = Fixture::new(vec![event]);
		fixture.calendars.truncate(1);
		let summary = fixture.summary("lunch").unwrap();
		assert_eq!(summary.date, "Tomorrow, December 19");
		assert_eq!(summary.time.as_deref(), Some("12 – 1p · 1h"));
		assert!(summary.facts.is_empty());
		assert_eq!(summary.repeats, None);
		assert!(summary.description.is_empty());
	}

	#[test]
	fn a_time_block_lists_its_tasks_and_progress() {
		let block = Event::new("deep", "app", "Deep work", at(18, 9, 0), at(18, 11, 0));
		let mut events = Vec::new();
		for (id, done) in [("task:a", true), ("task:b", false)] {
			let mut task = Event::new(id, "tasks:list", id, at(18, 9, 0), at(18, 9, 30));
			task.completed = done;
			task.details.task_data = Some(crate::task_db::TaskData {
				id: 1,
				metadata: tb::Metadata {
					block: Some(tb::block_key(&block)),
					minutes: 30,
					..Default::default()
				},
			});
			events.push(task);
		}
		events.push(block);
		let fixture = Fixture::new(events);
		let summary = fixture.summary("deep").unwrap();
		assert_eq!(summary.kind, EventKind::TimeBlock);
		assert_eq!(
			summary
				.tasks
				.iter()
				.map(|task| (task.id.as_str(), task.done))
				.collect::<Vec<_>>(),
			[("task:a", true), ("task:b", false)]
		);
		assert_eq!(summary.progress().as_deref(), Some("1 of 2 done"));
		let task = fixture.summary("task:b").unwrap();
		assert_eq!(task.done, Some(false));
		assert_eq!(labels(&task), ["Status", "Time block", "Estimate"]);
		assert_eq!(task.facts[1].value, "Deep work · 9 – 11a");
	}

	#[test]
	fn a_task_flags_a_deadline_that_has_passed() {
		let mut task = Event::new(
			"task:late",
			"tasks:list",
			"File taxes",
			at(18, 0, 0),
			at(19, 0, 0),
		);
		task.all_day = true;
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 1,
			metadata: tb::Metadata {
				deadline: Some(deadline::Deadline {
					date: NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
					time: None,
					each: None,
				}),
				priority: Some(tb::Priority::P1),
				labels: vec!["money".into()],
				..Default::default()
			},
		});
		let fixture = Fixture::new(vec![task]);
		let summary = fixture.summary("task:late").unwrap();
		assert_eq!(summary.time.as_deref(), Some("All day"));
		assert_eq!(
			labels(&summary),
			["Status", "Deadline", "Priority", "Labels"]
		);
		let deadline = &summary.facts[1];
		assert_eq!(
			(deadline.value.as_str(), deadline.urgent),
			("Yesterday", true)
		);
		assert_eq!(summary.facts[3].value, "#money");
	}

	#[test]
	fn an_undated_task_says_so() {
		let start = tb::UNDATED
			.and_hms_opt(0, 0, 0)
			.unwrap()
			.and_local_timezone(Local)
			.unwrap();
		let mut task = Event::new("task:someday", "tasks:list", "Someday", start, start);
		task.all_day = true;
		let fixture = Fixture::new(vec![task]);
		let summary = fixture.summary("task:someday").unwrap();
		assert_eq!((summary.date.as_str(), summary.time), ("No date", None));
	}

	#[test]
	fn a_habit_says_when_it_was_done() {
		let mut habit = Event::new("run", "app", "Run", at(18, 7, 0), at(18, 7, 30));
		habit.details.habit = true;
		habit.completed = true;
		habit.details.habit_completed_at = Some(at(18, 7, 40));
		habit.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
		let fixture = Fixture::new(vec![habit]);
		let summary = fixture.summary("run").unwrap();
		assert_eq!(summary.kind, EventKind::Habit);
		assert_eq!(summary.done, Some(true));
		assert_eq!(summary.facts[0].value, "Done at 7:40a");
		assert_eq!(summary.repeats.as_deref(), Some("Daily"));
	}

	#[test]
	fn sleep_has_no_summary() {
		let mut night = Event::new("night", "app", "Sleep", at(17, 23, 0), at(18, 7, 0));
		night.details.sleep = Some(crate::calendar::sleep::Record::planned(
			NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(),
		));
		assert!(Fixture::new(vec![night]).summary("night").is_none());
	}

	#[test]
	fn multi_day_and_overnight_items_name_both_ends() {
		let mut trip = Event::new("trip", "primary", "Trip", at(20, 0, 0), at(23, 0, 0));
		trip.all_day = true;
		let flight = Event::new("flight", "primary", "Flight", at(18, 23, 0), at(19, 1, 15));
		let fixture = Fixture::new(vec![trip, flight]);
		let trip = fixture.summary("trip").unwrap();
		assert_eq!(trip.date, "Sunday, December 20 – Tuesday, December 22");
		assert_eq!(trip.time.as_deref(), Some("All day · 3 days"));
		let flight = fixture.summary("flight").unwrap();
		assert_eq!(flight.time.as_deref(), Some("11p – Sat 1:15a · 2h 15m"));
	}

	#[test]
	fn durations_read_naturally() {
		for (minutes, label) in [
			(45, "45m"),
			(60, "1h"),
			(90, "1h 30m"),
			(1440, "1d"),
			(1440 + 180, "1d 3h"),
		] {
			assert_eq!(duration_label(minutes), label);
		}
	}
}

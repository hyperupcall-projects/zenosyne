//! Planning periods, and which tasks go in the lists under Tasks: Unfinished,
//! Inbox, Today and Backlog. The lists follow the same rules as the desktop's,
//! so a task shows in the same list on both.

use chrono::{DateTime, Local};
use dioxus::prelude::*;
use zenosyne_core::calendar::task_sort::sort_tasks;
use zenosyne_core::calendar::{self, Calendar, Event, ids};
use zenosyne_core::config::CalendarSettings;
use zenosyne_core::task_list::{self, Finder, TaskListKind};
use zenosyne_core::theme::plan_layout::PlanLayout;
use zenosyne_core::theme::tab_icons::TabIcon;
use zenosyne_core::timeblocking as tb;

use crate::day;
use crate::editor::worker;

/// The period the Plan button plans, which it is named after.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlanView {
	MultiDay,
	Month,
	Schedule,
}

impl PlanView {
	pub const ALL: [Self; 3] = [Self::MultiDay, Self::Month, Self::Schedule];

	pub fn layout(self) -> PlanLayout {
		match self {
			Self::MultiDay => PlanLayout::MultiDay,
			Self::Month => PlanLayout::Month,
			Self::Schedule => PlanLayout::AgendaList,
		}
	}
}

/// The lists beneath the Tasks button.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TaskTab {
	Overdue,
	Inbox,
	Today,
	Backlog,
}

impl TaskTab {
	pub const ALL: [Self; 4] = [Self::Overdue, Self::Inbox, Self::Today, Self::Backlog];

	pub fn label(self) -> &'static str {
		match self {
			Self::Overdue => "Unfinished",
			Self::Inbox => "Inbox",
			Self::Today => "Today",
			Self::Backlog => "Backlog",
		}
	}

	pub fn icon(self) -> TabIcon {
		match self {
			Self::Overdue => TabIcon::Unfinished,
			Self::Inbox => TabIcon::Inbox,
			Self::Today => TabIcon::Today,
			Self::Backlog => TabIcon::Backlog,
		}
	}

	pub fn kind(self) -> TaskListKind {
		match self {
			Self::Overdue => TaskListKind::Unfinished,
			Self::Inbox => TaskListKind::Inbox,
			Self::Today => TaskListKind::Today,
			Self::Backlog => TaskListKind::Backlog,
		}
	}

	/// What belongs in the list.
	pub fn explanation(self) -> &'static str {
		match self {
			Self::Overdue => {
				"Tasks on any list or the calendar that are past their deadline or planned for an earlier day, and not done. This should be empty! Move tasks that you plan to do in inbox, schedule them for later, or move them to the backlog."
			}
			Self::Inbox => "Tasks waiting to be triaged",
			Self::Today => "Tasks for today that still need a time slot",
			Self::Backlog => "Google Tasks parked on the backlog list",
		}
	}
}

/// Every task still to be triaged, in the chosen order.
pub fn inbox_tasks<'a>(
	events: &'a [Event],
	settings: &CalendarSettings,
	calendars: &[Calendar],
) -> Vec<&'a Event> {
	let mut tasks: Vec<_> = events
		.iter()
		.filter(|event| event.is_task() && day::untriaged_in(event, settings, calendars))
		.collect();
	sort_tasks(&mut tasks, settings.inbox_sort);
	tasks
}

/// Open date-only tasks for today that have no block or time slot yet.
pub fn today_tasks<'a>(
	events: &'a [Event],
	settings: &CalendarSettings,
	now: DateTime<Local>,
) -> Vec<&'a Event> {
	let mut tasks: Vec<_> = events
		.iter()
		.filter(|event| tb::unslotted_on(event, now.date_naive(), now))
		.collect();
	sort_tasks(&mut tasks, settings.today_sort);
	tasks
}

/// Open tasks on any list or the calendar that are past their deadline or
/// planned for an earlier day. See [`tb::unfinished`].
pub fn unfinished_tasks<'a>(
	events: &'a [Event],
	settings: &CalendarSettings,
	now: DateTime<Local>,
) -> Vec<&'a Event> {
	let mut tasks: Vec<_> = events
		.iter()
		.filter(|event| tb::unfinished(event, now, settings.day_start_hour()))
		.collect();
	sort_tasks(&mut tasks, settings.overdue_sort);
	tasks
}

/// Whether `calendar_id` is the list that holds backlog tasks.
pub fn is_backlog_list(
	settings: &CalendarSettings,
	calendars: &[Calendar],
	calendar_id: &str,
) -> bool {
	if let Some(chosen) = &settings.backlog_list {
		return ids::bare_list(chosen) == ids::bare_list(calendar_id);
	}
	let default = CalendarSettings::DEFAULT_BACKLOG_LIST;
	calendar_id
		.trim_start_matches("tasks:")
		.eq_ignore_ascii_case(default)
		|| calendars.iter().any(|calendar| {
			calendar.id == calendar_id
				&& calendar.is_task_list()
				&& calendar.name.trim().eq_ignore_ascii_case(default)
		})
}

/// The backlog list's name, from its title when it is known.
pub fn backlog_list_name(settings: &CalendarSettings, calendars: &[Calendar]) -> String {
	let id = settings
		.backlog_list
		.clone()
		.unwrap_or_else(|| format!("tasks:{}", CalendarSettings::DEFAULT_BACKLOG_LIST));
	calendars
		.iter()
		.find(|calendar| calendar.id == id)
		.map(|calendar| calendar.name.trim())
		.filter(|name| !name.is_empty())
		.map(str::to_owned)
		.unwrap_or_else(|| {
			id.strip_prefix(ids::TASK_LIST)
				.filter(|id| !id.is_empty())
				.unwrap_or("Tasks")
				.to_owned()
		})
}

/// Open tasks parked on the backlog list, a planning horizon at a time.
pub fn backlog_tasks<'a>(
	events: &'a [Event],
	settings: &CalendarSettings,
	calendars: &[Calendar],
) -> Vec<&'a Event> {
	let mut tasks: Vec<_> = events
		.iter()
		.filter(|event| {
			event.is_task()
				&& !event.completed
				&& !tb::is_assigned(event)
				&& is_backlog_list(settings, calendars, &event.calendar_id)
		})
		.collect();
	task_list::sort_backlog(&mut tasks, settings.backlog_sort);
	tasks
}

/// Invitations waiting for an answer, at the top of the Inbox. Opening one
/// shows its sheet, where it is answered.
#[component]
pub fn Invitations(
	calendars: Vec<Calendar>,
	settings: CalendarSettings,
	/// What the Inbox's field finds, which narrows these too.
	finder: Finder,
	revision: Signal<u32>,
	editing: Signal<Option<Event>>,
) -> Element {
	let mut editing = editing;
	// On a calendar shared with the user, "self" is that calendar's owner, so
	// only the primary calendar's invitations are the user's to answer.
	let primary = calendars
		.iter()
		.find(|calendar| calendar.primary && !calendar.is_task_list())
		.cloned();
	let found = use_resource(move || {
		let _ = revision();
		let primary = primary.clone();
		let settings = settings.clone();
		async move {
			let Some(primary) = primary else {
				return Ok(Vec::new());
			};
			worker(move || {
				calendar::sync_invitations(
					&calendar::GoogleClient::from_settings(&settings),
					&primary,
				)
			})
			.await
		}
	});
	let invitations: Vec<Event> = match &*found.read() {
		Some(Ok(invitations)) => invitations
			.iter()
			.filter(|invitation| finder.matches(invitation))
			.cloned()
			.collect(),
		Some(Err(message)) => {
			return rsx! { p { class: "editor-error", role: "alert", "Could not load invitations: {message}" } };
		}
		None => Vec::new(),
	};
	if invitations.is_empty() {
		return rsx! {};
	}
	rsx! {
		h3 { class: "plan-section-title", "Invitations" }
		div { class: "plan-cards",
			for invitation in invitations {
				{
					let mut when = calendar::event_time_label(&invitation);
					if !invitation.details.recurrence.is_empty() {
						when = format!("Repeats · from {when}");
					}
					let organizer = invitation.details.organizer.clone();
					let opened = invitation.clone();
					rsx! {
						div {
							key: "{invitation.id}",
							class: "plan-card",
							role: "button",
							tabindex: "0",
							onclick: move |_| editing.set(Some(opened.clone())),
							div { class: "plan-card-title", "{invitation.title}" }
							div { class: "hint", "{when}" }
							if !organizer.is_empty() {
								div { class: "hint", "From {organizer}" }
							}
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
	use chrono::{Duration, NaiveDate, TimeZone};
	use zenosyne_core::calendar::deadline;

	fn at(day: NaiveDate) -> DateTime<Local> {
		Local
			.from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
			.unwrap()
	}

	fn task(id: &str, list: &str, title: &str, day: NaiveDate) -> Event {
		Event {
			all_day: true,
			..Event::new(
				format!("task:{id}"),
				list.to_owned(),
				title.to_owned(),
				at(day),
				at(day + Duration::days(1)),
			)
		}
	}

	fn calendars() -> Vec<Calendar> {
		["Inbox", "Backlog", "Work"]
			.into_iter()
			.map(|name| Calendar {
				id: format!("tasks:{}", name.to_lowercase()),
				name: name.to_owned(),
				color: calendar::colors::DEFAULT_EVENT,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			})
			.collect()
	}

	#[test]
	fn each_list_takes_the_same_tasks_as_the_desktop() {
		let now = zenosyne_core::clock::now();
		let today = now.date_naive();
		let events = vec![
			task("waiting", "tasks:inbox", "Waiting", tb::UNDATED),
			task("planned", "tasks:inbox", "Planned", today),
			Event {
				details: calendar::Details {
					task_data: Some(zenosyne_core::task_db::TaskData {
						id: 100,
						metadata: tb::Metadata {
							deadline: Some(deadline::Deadline {
								date: today - Duration::days(3),
								time: None,
								each: None,
							}),
							..Default::default()
						},
					}),
					..Default::default()
				},
				..task("late", "tasks:work", "Late", today - Duration::days(3))
			},
			task("parked", "tasks:backlog", "Parked", tb::UNDATED),
			Event {
				completed: true,
				..task("done", "tasks:backlog", "Done", tb::UNDATED)
			},
		];
		let settings = CalendarSettings::default();
		let calendars = calendars();
		let titles = |tasks: Vec<&Event>| {
			tasks
				.iter()
				.map(|task| task.title.clone())
				.collect::<Vec<_>>()
		};

		assert_eq!(
			titles(inbox_tasks(&events, &settings, &calendars)),
			["Waiting"]
		);
		assert_eq!(titles(today_tasks(&events, &settings, now)), ["Planned"]);
		assert_eq!(titles(unfinished_tasks(&events, &settings, now)), ["Late"]);
		assert_eq!(
			titles(backlog_tasks(&events, &settings, &calendars)),
			["Parked"]
		);
		assert_eq!(backlog_list_name(&settings, &calendars), "Backlog");
	}

	#[test]
	fn the_backlog_puts_the_soonest_due_first() {
		let today = zenosyne_core::clock::now().date_naive();
		let events = vec![
			task("someday", "tasks:backlog", "Someday", tb::UNDATED),
			task("later", "tasks:backlog", "Later", today + Duration::days(9)),
			task("soon", "tasks:backlog", "Soon", today + Duration::days(2)),
		];
		let tasks = backlog_tasks(&events, &CalendarSettings::default(), &calendars());
		let titles: Vec<_> = tasks.iter().map(|task| task.title.as_str()).collect();
		assert_eq!(titles, ["Soon", "Later", "Someday"]);
	}

	#[test]
	fn the_plan_button_names_its_period() {
		assert_eq!(
			PlanView::ALL.map(|view| view.layout().label()),
			["Multi-day", "Month", "Agenda"]
		);
	}
}

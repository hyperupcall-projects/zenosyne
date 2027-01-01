//! Google Tasks: lists, tasks, and changing them.

use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct TaskLists {
	#[serde(default)]
	pub(super) items: Vec<TaskListEntry>,
	#[serde(default, rename = "nextPageToken")]
	pub(super) next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TaskListEntry {
	pub(super) id: String,
	#[serde(default)]
	pub(super) title: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct TaskPage {
	#[serde(default)]
	pub(super) items: Vec<TaskEntry>,
	#[serde(default, rename = "nextPageToken")]
	pub(super) next_page_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub(super) struct TaskEntry {
	#[serde(default)]
	pub(super) updated: Option<DateTime<Utc>>,
	#[serde(default)]
	pub(super) deleted: bool,
	#[serde(default)]
	pub(super) id: String,
	#[serde(default)]
	pub(super) title: String,
	#[serde(default)]
	pub(super) notes: String,
	#[serde(default)]
	pub(super) status: Option<String>,
	#[serde(default)]
	pub(super) due: Option<String>,
	#[serde(default, rename = "webViewLink")]
	pub(super) web_view_link: String,
}

/// A task as the habits migration sees it, without the refresh cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskListItem {
	pub id: String,
	pub title: String,
	pub notes: String,
	pub completed: bool,
	pub due: Option<NaiveDate>,
}

/// Every task in `list_id`, including completed and hidden ones. Deleted
/// tombstones are left out because there is nothing to migrate or remove.
pub fn fetch_task_list(
	access_token: &str,
	list_id: &str,
) -> Result<Vec<TaskListItem>, GoogleError> {
	let mut url = format!(
		"{TASKS}/{}/tasks?showCompleted=true&showHidden=true&maxResults=100",
		urlencoding::encode(list_id)
	);
	let mut items = Vec::new();
	loop {
		let page: TaskPage = get(&url, access_token)?;
		items.extend(
			page.items
				.into_iter()
				.filter(|task| !task.deleted && !task.id.is_empty())
				.map(|task| TaskListItem {
					id: task.id,
					title: task.title,
					notes: task.notes,
					completed: task.status.as_deref() == Some("completed"),
					due: task.due.as_deref().and_then(task_due_date),
				}),
		);
		let Some(token) = page.next_page_token else {
			break;
		};
		url = format!(
			"{TASKS}/{}/tasks?showCompleted=true&showHidden=true&maxResults=100&pageToken={}",
			urlencoding::encode(list_id),
			urlencoding::encode(&token)
		);
	}
	Ok(items)
}

/// Task lists as calendars, their tasks, and a notice if some are unavailable.
pub(super) type FetchedTasks = (Vec<Calendar>, Vec<Event>, Option<String>);

/// The chips for the tasks of one list, with their local metadata. A task
/// with a due date is moved onto the calendar.
pub(super) fn task_events(
	access_token: &str,
	tasks: Vec<TaskEntry>,
	calendar_id: &str,
	color: Color,
	app_calendar: Option<&str>,
) -> Result<Vec<Event>, GoogleError> {
	let mut database = crate::task_db::open()?;
	let mut events = Vec::new();
	for task in tasks {
		let due = task
			.due
			.as_deref()
			.and_then(task_due_date)
			.unwrap_or(crate::timeblocking::UNDATED);
		if let Some(mut event) = parse_task(task, calendar_id, color, due) {
			let data = crate::calendar::task_metadata::load(&mut database, &event, |data| {
				crate::calendar::task_metadata::save(access_token, &event, data)
			})?;
			event.details.description =
				crate::calendar::task_metadata::prose(&event.details.description).to_owned();
			event.details.task_data = Some(data);
			if due != crate::timeblocking::UNDATED {
				event = crate::task_edit::save(
					event,
					&CalendarSettings {
						app_calendar: app_calendar.map(str::to_owned),
						..Default::default()
					},
					crate::task_edit::Change::Day(due),
					0,
				)?;
			}
			events.push(event);
		}
	}

	Ok(events)
}

pub(super) fn parse_task(
	task: TaskEntry,
	calendar_id: &str,
	color: Color,
	day: NaiveDate,
) -> Option<Event> {
	let due = task
		.due
		.as_deref()
		.and_then(task_due_date)
		.unwrap_or(crate::timeblocking::UNDATED);
	if task.deleted || task.id.is_empty() || due != day {
		return None;
	}

	let completed = task.status.as_deref() == Some("completed");
	let link = task_link(&task);
	let title = if task.title.is_empty() {
		"(No title)".to_owned()
	} else {
		task.title
	};
	Some(Event {
		all_day: true,
		color,
		completed,
		details: crate::calendar::Details {
			task_updated_at: task.updated,
			description: task.notes,
			link,
			..crate::calendar::Details::default()
		},
		..Event::new(
			format!("task:{}", task.id),
			calendar_id.to_owned(),
			title,
			date_at(day, 0, 0),
			date_at(day.succ_opt().unwrap_or(day), 0, 0),
		)
	})
}

/// Flips a task between complete and not in Google Tasks.
///
/// Requires the read/write tasks scope. Blocking: call it from
/// the app's `blocking::run`.
pub fn set_task_completed(
	access_token: &str,
	list_id: &str,
	task_id: &str,
	completed: bool,
) -> Result<(), GoogleError> {
	let url = format!(
		"{TASKS}/{}/tasks/{}",
		urlencoding::encode(list_id),
		urlencoding::encode(task_id),
	);
	let body = if completed {
		r#"{"status":"completed"}"#
	} else {
		r#"{"status":"needsAction"}"#
	};

	patch(&url, access_token, body, "Google Tasks")
}

/// Deletes one Google Task.
///
/// `list_id` is where the chip says the task lives. A task that was moved is
/// no longer on that list, and Google answers "Task not found"; the other
/// lists are checked before the chip is treated as already gone.
pub fn delete_task(access_token: &str, list_id: &str, task_id: &str) -> Result<(), GoogleError> {
	if task_id.is_empty() {
		return Err("Invalid task".to_owned().into());
	}
	let lists = task_list_ids(access_token)?;
	let Some(list) = live_list(list_id, &lists, |list| {
		task_presence(access_token, list, task_id)
	})?
	else {
		incremental::forget_task(task_id);
		return Ok(());
	};
	delete(&task_item_url(list, task_id), access_token, "Google Tasks")?;
	incremental::forget_task(task_id);
	Ok(())
}

fn task_item_url(list_id: &str, task_id: &str) -> String {
	format!(
		"{TASKS}/{}/tasks/{}",
		urlencoding::encode(list_id),
		urlencoding::encode(task_id)
	)
}

fn task_list_ids(access_token: &str) -> Result<Vec<String>, GoogleError> {
	let mut url = format!("{TASK_LISTS}?maxResults=100");
	let mut ids = Vec::new();
	loop {
		let page: TaskLists = get(&url, access_token)?;
		ids.extend(page.items.into_iter().map(|list| list.id));
		let Some(token) = page.next_page_token else {
			break;
		};
		url = format!(
			"{TASK_LISTS}?maxResults=100&pageToken={}",
			urlencoding::encode(&token)
		);
	}
	Ok(ids)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskPresence {
	Live,
	Gone,
}

/// The list a delete should use. `preferred` wins when the task is still
/// there; otherwise the first other list that still has it. `None` means the
/// task is already gone from every list.
pub(super) fn live_list<'a>(
	preferred: &'a str,
	lists: &'a [String],
	mut presence: impl FnMut(&str) -> Result<TaskPresence, GoogleError>,
) -> Result<Option<&'a str>, GoogleError> {
	// Cached or locally created tasks can still name a placeholder or a
	// deleted list. Only query IDs belonging to the connected account.
	if lists.iter().any(|list| list == preferred) && presence(preferred)? == TaskPresence::Live {
		return Ok(Some(preferred));
	}
	for list in lists {
		if list == preferred {
			continue;
		}
		if presence(list)? == TaskPresence::Live {
			return Ok(Some(list.as_str()));
		}
	}
	Ok(None)
}

fn task_presence(
	access_token: &str,
	list_id: &str,
	task_id: &str,
) -> Result<TaskPresence, GoogleError> {
	match lookup_task(access_token, list_id, task_id)? {
		Some(task) if !task.deleted => Ok(TaskPresence::Live),
		_ => Ok(TaskPresence::Gone),
	}
}

fn lookup_task(
	access_token: &str,
	list_id: &str,
	task_id: &str,
) -> Result<Option<TaskEntry>, GoogleError> {
	let url = task_item_url(list_id, task_id);
	let request = google::Request::new("Google Tasks", "GET", &url, access_token);
	let result = agent()
		.get(&url)
		.header("Authorization", &format!("Bearer {access_token}"))
		.header("Accept", "application/json")
		.call();
	match request.send(result) {
		Ok(response) => request
			.read_json(response, "Google Tasks response")
			.map(Some),
		Err(error) if error.status == Some(404) => Ok(None),
		Err(error) => Err(error),
	}
}

/// A task Google has just created. The id is what later writes use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedTask {
	pub updated_at: Option<DateTime<Utc>>,
	pub id: String,
	pub title: String,
	pub link: String,
}

/// Everything a task can be created with.
pub struct NewTask<'a> {
	pub title: &'a str,
	/// Empty leaves the task without notes.
	pub notes: &'a str,
	/// The day it is planned for, which is what makes it leave the inbox.
	pub due: Option<NaiveDate>,
}

impl NewTask<'_> {
	fn body(&self) -> serde_json::Value {
		let mut body = serde_json::json!({ "title": self.title });
		if !self.notes.is_empty() {
			body["notes"] = self.notes.into();
		}
		if let Some(day) = self.due {
			// Tasks stores a day as midnight UTC, whatever the time zone.
			body["due"] = format!("{day}T00:00:00.000Z").into();
		}
		body
	}
}

/// Creates a task on `list_id` and returns the identity Google assigned.
///
/// Blocking: call it from the app's `blocking::run`.
pub fn insert_task_with(
	access_token: &str,
	list_id: &str,
	task: &NewTask<'_>,
) -> Result<CreatedTask, String> {
	let url = format!("{TASKS}/{}/tasks", urlencoding::encode(list_id));
	let response = post(&url, access_token, &task.body().to_string(), "Google Tasks")?;
	created_task(&response, task.title)
}

pub(super) fn created_task(response: &str, title: &str) -> Result<CreatedTask, String> {
	let created: TaskEntry = serde_json::from_str(response)
		.map_err(|error| format!("Google Tasks response: {error}"))?;
	if created.id.is_empty() {
		return Err("Google Tasks did not return the new task".to_owned());
	}
	let link = task_link(&created);
	let title = if created.title.is_empty() {
		title.to_owned()
	} else {
		created.title
	};
	Ok(CreatedTask {
		updated_at: created.updated,
		id: created.id,
		title,
		link,
	})
}

/// `webViewLink` opens the task in the Google Tasks UI. The API id is the
/// fallback when that field is missing.
fn task_link(task: &TaskEntry) -> String {
	if !task.web_view_link.is_empty() {
		return task.web_view_link.clone();
	}
	if task.id.is_empty() {
		return String::new();
	}
	format!("https://tasks.google.com/task/{}", task.id)
}

/// Google stores a task due date as midnight UTC. The calendar day is the
/// date in that string, not the date after converting to local time, or a
/// task due on the 1st would land on the 30th in the US.
fn task_due_date(due: &str) -> Option<NaiveDate> {
	let date = due.get(..10)?;
	NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

pub(super) fn tasks_notice(error: &GoogleError) -> String {
	match error.kind {
		Kind::MissingScope => "Reconnect Google so Tasks are included".to_owned(),
		Kind::ApiDisabled => "Enable the Google Tasks API, then sync again".to_owned(),
		_ => format!("Tasks: {error}"),
	}
}

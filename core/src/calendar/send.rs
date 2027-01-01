//! Sending recorded writes directly to Google. Called by `operations`.

use super::*;

pub fn create_habit(
	client: &GoogleClient,
	insert_id: &str,
	draft: &EditDraft,
	color_id: Option<&str>,
	habit_id: &str,
) -> Result<api::HabitEvent, GoogleError> {
	let token = client.access_token()?;
	let mut body = api::habit_body(
		&draft.title,
		&draft.description,
		draft.start,
		draft.end,
		&draft.recurrence_lines()?,
		color_id,
	);
	draft.options.write(&mut body)?;
	projects::write(&mut body, &draft.projects.ids)?;
	body["extendedProperties"]["private"][crate::habits::LINK_PROPERTY] = habit_id.into();
	body["extendedProperties"]["private"]["ttLabels"] = serde_json::to_string(&draft.labels)
		.map_err(|error| error.to_string())?
		.into();
	Ok(api::insert_habit(
		&token,
		Some(insert_id),
		(!draft.calendar_id.is_empty()).then_some(draft.calendar_id.as_str()),
		&body,
	)?)
}

pub fn task_status(
	client: &GoogleClient,
	task: &Event,
	status: crate::timeblocking::TaskStatus,
	local_id: &str,
) -> Result<Event, GoogleError> {
	let token = client.access_token()?;
	let mut database = crate::task_db::open()?;
	save_task_status(&mut database, task, status, local_id, |updated| {
		write_task_status(&token, updated)
	})
}

/// Persist the distinction between ignored and completed only after Google
/// accepts it. A failed remote or local write restores the previous state.
pub(super) fn save_task_status(
	database: &mut crate::task_db::Database,
	task: &Event,
	status: crate::timeblocking::TaskStatus,
	local_id: &str,
	mut write: impl FnMut(&Event) -> Result<(), GoogleError>,
) -> Result<Event, GoogleError> {
	let mut previous = task.clone();
	previous.details.task_data = Some(database.import_remote(task)?);
	let mut updated = previous.clone();
	crate::timeblocking::apply_status(&mut updated, status);
	if let Err(error) = write(&updated).and_then(|()| {
		database
			.record_remote(&updated, local_id)
			.map_err(GoogleError::from)
	}) {
		// The message changes, but the failure keeps the original kind.
		let detail = match write(&previous) {
			Ok(()) => format!("Task status could not be saved; the task was restored: {error}"),
			Err(rollback) => format!(
				"Task status failed: {error}. Restoring the task also failed: {rollback}. Sync before retrying."
			),
		};
		return Err(GoogleError {
			detail,
			context: String::new(),
			..error
		});
	}
	Ok(updated)
}

fn write_task_status(token: &str, task: &Event) -> Result<(), GoogleError> {
	if task.is_calendar_task() {
		return api::patch(
			&calendar_tasks::event_url(task),
			token,
			&calendar_tasks::body(task)?.to_string(),
			"Save task completion",
		);
	}
	let native = task.task_ref().ok_or("Invalid Google Task")?;
	if let Some(data) = &task.details.task_data {
		task_metadata::save(token, task, data)?;
	}
	api::set_task_completed(token, native.list, native.task, task.completed)
		.map_err(describe_task_write_error)?;
	Ok(())
}

/// The chip's list can be stale after the task is moved onto the
/// scheduling list. The Tasks API is asked for the task wherever it still
/// lives. Every calendar event that records this task is removed too,
/// including a second block created for the same task.
pub fn delete_task(
	client: &GoogleClient,
	task: &Event,
	app_calendar: Option<&str>,
) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	if task.is_calendar_task() {
		calendar_tasks::remove(&token, &calendar_tasks::event_url(task))?;
	} else {
		let native = task.task_ref().ok_or("Invalid Google Task")?;
		match api::delete_task(&token, native.list, native.task) {
			Ok(()) => {}
			Err(e) if matches!(e.status, Some(404 | 410)) => {}
			Err(e) => return Err(e),
		}
	}
	let _ = app_calendar;
	Ok(())
}

pub fn habit_completed(client: &GoogleClient, event: &Event) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	api::patch_habit_completed(&token, event).map_err(describe_event_write_error)
}

pub fn event_location(
	client: &GoogleClient,
	calendar_id: &str,
	event_id: &str,
	location: &str,
) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	api::patch_event_location(&token, calendar_id, event_id, location)
		.map_err(describe_event_write_error)
}

pub fn event_time(
	client: &GoogleClient,
	calendar_id: &str,
	event_id: &str,
	start: DateTime<Local>,
	end: DateTime<Local>,
	notify: bool,
) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	api::patch_event_time(&token, calendar_id, event_id, start, end, notify)
		.map_err(describe_event_write_error)
}

#[allow(clippy::too_many_arguments)]
pub fn create_event(
	client: &GoogleClient,
	insert_id: &str,
	calendar_id: &str,
	title: &str,
	description: &str,
	color_id: Option<&str>,
	start: DateTime<Local>,
	end: DateTime<Local>,
	recurrence: &[String],
	projects: &[u64],
	labels: &[String],
	all_day: bool,
	pair: Option<&str>,
	task_data: Option<&crate::task_db::TaskData>,
	options: Option<&event_options::EventOptions>,
	meeting: Option<&meeting::Form>,
) -> Result<api::Inserted, GoogleError> {
	let token = client.access_token()?;
	api::insert_event(
		&token,
		Some(insert_id),
		calendar_id,
		title,
		description,
		color_id,
		start,
		end,
		recurrence,
		projects,
		labels,
		all_day,
		pair,
		task_data,
		options,
		meeting,
	)
	.map_err(describe_event_write_error)
}

pub fn event_scope(
	client: &GoogleClient,
	original: &Event,
	draft: &EditDraft,
	scope: SaveScope,
	description: &str,
	color_id: Option<&str>,
) -> Result<api::Saved, GoogleError> {
	let token = client.access_token()?;
	api::save_event_scope(&token, original, draft, scope, description, color_id)
		.map_err(describe_event_write_error)
}

pub fn reply(
	client: &GoogleClient,
	calendar_id: &str,
	event_id: &str,
	email: &str,
	response: meeting::Response,
) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	api::reply_to_event(&token, calendar_id, event_id, email, response)
		.map_err(describe_event_write_error)
}

pub fn delete_event_scope(
	client: &GoogleClient,
	calendar_id: &str,
	event_id: &str,
	scope: SaveScope,
	notify: bool,
) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	match api::delete_event_scope(&token, calendar_id, event_id, scope, notify) {
		Ok(()) => Ok(()),
		// Already gone is what a delete wants.
		Err(error) if error.status == Some(404) => Ok(()),
		Err(error) => Err(describe_event_write_error(error)),
	}
}

/// Deletes the tasks repeating with a block as far as deleting its
/// occurrence `event_id` with `scope` deletes the block.
pub fn delete_followers(
	client: &GoogleClient,
	settings: &CalendarSettings,
	calendar_id: &str,
	event_id: &str,
	scope: SaveScope,
) -> Result<(), GoogleError> {
	let token = client.access_token()?;
	api::block_sync::delete_followers(&token, settings, calendar_id, event_id, scope)
		.map_err(describe_event_write_error)
}

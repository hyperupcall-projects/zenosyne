//! Changing tasks, events, habits and time blocks. Each change is recorded by
//! [`operations`], which sends it to Google through [`send`].

use super::*;

/// Connects a habit event to a habit, or lets it go when `habit_id` is `None`.
pub fn link_habit_event(
	client: &GoogleClient,
	calendar_id: &str,
	event_id: &str,
	habit_id: Option<&str>,
) -> Result<(), String> {
	let token = client.access_token()?;
	api::link_habit_event(&token, calendar_id, event_id, habit_id)
		.map_err(|error| describe_event_write_error(error).to_string())
}

/// Pulls every habit event series and past completion from the app's calendar.
pub fn sync_habit_listing(
	client: &GoogleClient,
	app_calendar: Option<&str>,
) -> Result<api::HabitListing, String> {
	let token = client.access_token()?;
	api::fetch_habit_listing(&token, app_calendar)
}

/// Load a calendar series repeat schedule without losing the selected occurrence.
/// The Habits list starts at the first occurrence of its representative series.
pub fn habit_edit_draft(
	client: &GoogleClient,
	event: &Event,
) -> Result<(Event, EditDraft), String> {
	let token = client.access_token()?;
	let master = api::fetch_event(
		&token,
		event,
		event
			.details
			.recurring_event_id
			.as_deref()
			.unwrap_or(&event.id),
	)?;
	let occurrence = if event.id == master.id && !master.details.recurrence.is_empty() {
		api::fetch_first_occurrence(&token, &master)?
	} else if event.id == master.id {
		master.clone()
	} else {
		event.clone()
	};
	let draft = EditDraft::from_habit_occurrence(&occurrence, &master);
	Ok((occurrence, draft))
}

// Writes. Each of these saves the change locally and hands it to
// `operations`, which sends it to Google in the background through the
// matching function in `send`; none of them talks to Google itself, so none
// needs a client.

/// Creates a habit event using the shared details editor's fields, counting
/// towards the habit `habit_id`.
pub fn create_habit(
	draft: &EditDraft,
	color_id: Option<&str>,
	habit_id: &str,
) -> Result<api::HabitEvent, String> {
	let id = operations::new_id()?;
	let recurrence = draft.recurrence_lines()?;
	let calendar = if draft.calendar_id.is_empty() {
		crate::config::Config::load()
			.calendar
			.app_calendar
			.ok_or("Sync Google once to discover the Zenosyne calendar")?
	} else {
		draft.calendar_id.clone()
	};
	let event = Event {
		all_day: draft.all_day,
		details: Details {
			description: draft.description.clone(),
			color_id: color_id.map(str::to_owned),
			habit: true,
			recurrence: recurrence.clone(),
			projects: draft.projects.ids.clone(),
			labels: draft.labels.clone(),
			options: draft.options.clone(),
			..Default::default()
		},
		..Event::new(
			id.clone(),
			calendar.clone(),
			draft.title.clone(),
			draft.start,
			draft.end,
		)
	};
	operations::submit(
		operations::Job::CreateHabit {
			id: id.clone(),
			draft: draft.clone(),
			color: color_id.map(str::to_owned),
			habit: habit_id.into(),
		},
		Some(&event),
		&calendar,
		&id,
	)?;
	Ok(api::HabitEvent {
		id,
		calendar_id: calendar,
		title: draft.title.clone(),
		notes: draft.description.clone(),
		start: draft.start,
		end: draft.end,
		recurrence,
		color_id: color_id.map(str::to_owned),
		habit_id: Some(habit_id.into()),
	})
}

/// Deletes a habit master and every occurrence in its series, returning once
/// Google has answered, so the habit can stay on show as deleting until then.
/// Blocking: call it from a worker thread.
pub fn delete_habit(calendar_id: &str, event_id: &str) -> Result<(), String> {
	operations::submit_and_wait(
		operations::Job::Delete {
			calendar: calendar_id.into(),
			id: event_id.into(),
			scope: SaveScope::All,
			notify: false,
			with_tasks: None,
		},
		None,
		calendar_id,
		event_id,
	)
}

/// Ticks a Google Task off, or puts it back.
pub fn set_task_completed(
	calendar_id: &str,
	event_id: &str,
	completed: bool,
) -> Result<(), String> {
	let task = operations::cached_event(calendar_id, event_id)?.ok_or("Task is not cached")?;
	set_linked_task_completed(&task, completed)
}

/// Completion retains the event and updates its visual completion marker.
pub fn set_linked_task_completed(task: &Event, completed: bool) -> Result<(), String> {
	set_linked_task_status(
		task,
		if completed {
			crate::timeblocking::TaskStatus::Completed
		} else {
			crate::timeblocking::TaskStatus::Active
		},
	)
	.map(|_| ())
}

pub fn set_linked_task_status(
	task: &Event,
	status: crate::timeblocking::TaskStatus,
) -> Result<Event, String> {
	let mut event = task.clone();
	let mut db = crate::task_db::open()?;
	event.details.task_data = Some(db.import(task)?);
	crate::timeblocking::apply_status(&mut event, status);
	operations::submit(
		operations::Job::Status {
			task: task.clone(),
			status,
		},
		Some(&event),
		&task.calendar_id,
		&task.id,
	)?;
	Ok(event)
}

/// Deletes a task from Google Tasks, and the calendar blocks that point at it.
pub fn delete_task(task: &Event, app_calendar: Option<&str>) -> Result<(), String> {
	operations::submit(
		operations::Job::DeleteTask {
			task: task.clone(),
			calendar: app_calendar.map(str::to_owned),
		},
		None,
		&task.calendar_id,
		&task.id,
	)
}

/// Store completion on one habit occurrence.
pub fn set_habit_completed(event: &Event) -> Result<(), String> {
	operations::submit(
		operations::Job::HabitCompleted {
			event: event.clone(),
		},
		Some(event),
		&event.calendar_id,
		&event.id,
	)
}

/// Sets only an event's location on Google.
pub fn set_event_location(calendar_id: &str, event_id: &str, location: &str) -> Result<(), String> {
	let mut event =
		operations::cached_event(calendar_id, event_id)?.ok_or("Event is not cached")?;
	event.details.location = location.into();
	operations::submit(
		operations::Job::Location {
			calendar: calendar_id.into(),
			id: event_id.into(),
			location: location.into(),
		},
		Some(&event),
		calendar_id,
		event_id,
	)
}

/// Moves an event's start and end on Google.
pub fn set_event_time(
	calendar_id: &str,
	event_id: &str,
	start: DateTime<Local>,
	end: DateTime<Local>,
	notify: bool,
) -> Result<(), String> {
	let mut event =
		operations::cached_event(calendar_id, event_id)?.ok_or("Event is not cached")?;
	event.start = start;
	event.end = end;
	operations::submit(
		operations::Job::Time {
			calendar: calendar_id.into(),
			id: event_id.into(),
			start,
			end,
			notify,
		},
		Some(&event),
		calendar_id,
		event_id,
	)
}

/// Creates a new event on Google and returns the ID it has until Google
/// assigns one (see `operations`).
#[allow(clippy::too_many_arguments)]
pub fn create_event(
	calendar_id: &str,
	title: &str,
	description: &str,
	color_id: Option<&str>,
	start: DateTime<Local>,
	end: DateTime<Local>,
	recurrence: &[String],
	projects: &[u64],
	all_day: bool,
	options: Option<&event_options::EventOptions>,
	meeting: Option<&meeting::Form>,
) -> Result<api::Inserted, String> {
	submit_new_event(
		calendar_id,
		title,
		description,
		color_id,
		start,
		end,
		recurrence,
		projects,
		&[],
		all_day,
		None,
		options,
		meeting,
		None,
	)
	.map_err(Into::into)
}

#[allow(clippy::too_many_arguments)]
fn submit_new_event(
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
	options: Option<&event_options::EventOptions>,
	meeting: Option<&meeting::Form>,
	confirmation_id: Option<&str>,
) -> Result<api::Inserted, GoogleError> {
	let id = match confirmation_id {
		Some(id) => id.to_owned(),
		None => operations::new_id()?,
	};
	let (job, event) = prepare_new_event(
		id.clone(),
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
		options,
		meeting,
	)?;
	if confirmation_id.is_some() {
		return operations::submit_event_and_wait(job, &event);
	}
	operations::submit(job, Some(&event), calendar_id, &id)?;
	Ok(api::Inserted {
		id,
		..Default::default()
	})
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_new_event(
	id: String,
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
	options: Option<&event_options::EventOptions>,
	meeting: Option<&meeting::Form>,
) -> Result<(operations::Job, Event), String> {
	let mut event = Event {
		all_day,
		details: Details {
			description: description.into(),
			color_id: color_id.map(str::to_owned),
			recurrence: recurrence.to_vec(),
			projects: projects.to_vec(),
			labels: labels.to_vec(),
			options: options.cloned().unwrap_or_default(),
			all_day_pair: pair.map(str::to_owned),
			..Default::default()
		},
		..Event::new(id.clone(), calendar_id, title, start, end)
	};
	if pair.is_some() && !all_day {
		let mut draft = EditDraft::from_event(&event);
		event.details.task_data = draft.new_task_data(&event)?;
	}
	let job = operations::Job::Create {
		id: id.clone(),
		calendar: calendar_id.into(),
		title: title.into(),
		description: description.into(),
		color: color_id.map(str::to_owned),
		start,
		end,
		recurrence: recurrence.to_vec(),
		projects: projects.to_vec(),
		labels: labels.to_vec(),
		all_day,
		pair: pair.map(str::to_owned),
		task_data: event.details.task_data.clone(),
		options: options.cloned(),
		meeting: meeting.cloned(),
	};
	Ok((job, event))
}

/// Creates a time block on the app's single Zenosyne calendar and returns its
/// id together with the calendar it landed on. Blocks do not repeat, so there
/// are no recurrence lines.
#[allow(clippy::too_many_arguments)]
pub fn create_time_block(
	known_calendar: Option<&str>,
	title: &str,
	description: &str,
	color_id: Option<&str>,
	start: DateTime<Local>,
	end: DateTime<Local>,
	projects: &[u64],
) -> Result<(String, String), String> {
	let calendar = known_calendar.ok_or("Sync Google once to discover the Zenosyne calendar")?;
	let inserted = create_event(
		calendar,
		title,
		description,
		color_id,
		start,
		end,
		&[],
		projects,
		false,
		None,
		None,
	)?;
	Ok((inserted.id, calendar.into()))
}

/// Creates an event on `calendar_id` from the draft its form filled in, the same
/// draft that edits it once it exists.
pub fn create_event_from(
	calendar_id: &str,
	draft: &EditDraft,
	description: &str,
	meeting: Option<&meeting::Form>,
) -> Result<api::Inserted, String> {
	submit_event_from(calendar_id, draft, description, meeting, None).map_err(Into::into)
}

pub(super) fn submit_event_from(
	calendar_id: &str,
	draft: &EditDraft,
	description: &str,
	meeting: Option<&meeting::Form>,
	confirmation_id: Option<&str>,
) -> Result<api::Inserted, GoogleError> {
	let color = colors::selection(&draft.color_input)?;
	submit_new_event(
		calendar_id,
		&draft.title,
		description,
		color.as_deref(),
		draft.start,
		draft.end,
		&draft.recurrence_lines()?,
		&draft.projects.ids,
		&draft.labels,
		draft.all_day,
		draft.all_day_pair.as_deref(),
		Some(&draft.options),
		meeting,
		confirmation_id,
	)
}

/// Creates a time block from the draft its form filled in. Returns its id and
/// the calendar it landed on.
pub fn create_time_block_from(
	known_calendar: Option<&str>,
	draft: &EditDraft,
) -> Result<(String, String), String> {
	let calendar = known_calendar.ok_or("Sync Google once to discover the Zenosyne calendar")?;
	let inserted = create_event_from(
		calendar,
		draft,
		&event_description(&draft.description),
		None,
	)?;
	Ok((inserted.id, calendar.into()))
}

/// Save an occurrence or a selected portion of its recurring series.
pub fn save_event_scope(
	original: &Event,
	draft: &EditDraft,
	scope: SaveScope,
	description: &str,
	color_id: Option<&str>,
) -> Result<api::Saved, String> {
	if !draft.changes(original) {
		if let Some(hidden) = draft.hidden {
			hidden::set(&original.calendar_id, &original.id, hidden)?;
		}
		return Ok(api::Saved {
			link: original.details.link.clone(),
			zoom_needed: false,
		});
	}
	let (job, event) = prepare_event_edit(original, draft, scope, description, color_id)?;
	operations::submit(job, Some(&event), &original.calendar_id, &original.id)?;
	Ok(api::Saved {
		link: original.details.link.clone(),
		zoom_needed: false,
	})
}

pub(super) fn prepare_event_edit(
	original: &Event,
	draft: &EditDraft,
	scope: SaveScope,
	description: &str,
	color_id: Option<&str>,
) -> Result<(operations::Job, Event), String> {
	let selected = colors::selection(&draft.color_input)?;
	let color_id = if selected != original.details.color_id {
		Some(selected.as_deref().unwrap_or(""))
	} else {
		color_id
	};

	let event = draft.applied_to(original, scope, description)?;
	Ok((
		operations::Job::Edit {
			original: Box::new(original.clone()),
			draft: draft.clone(),
			scope,
			description: description.into(),
			color: color_id.map(str::to_owned),
		},
		event,
	))
}

/// The invitations on `calendar` waiting for an answer. Blocking: run on a
/// worker thread.
pub fn sync_invitations(client: &GoogleClient, calendar: &Calendar) -> Result<Vec<Event>, String> {
	let token = client.access_token()?;
	api::fetch_invitations(&token, calendar)
}

/// Sends the user's answer to an invitation, and returns once Google has
/// taken it, and, for a whole series, once its occurrences are fetched back:
/// the answer is only shown then. Blocking: run on a worker thread.
///
/// `id` is what was answered: an occurrence or one-off on the timeline, or a
/// series' master from the inbox, which is always answered whole. `to_series`
/// answers the whole series an occurrence belongs to.
pub fn reply_to_event(
	calendar_id: &str,
	id: &str,
	to_series: bool,
	email: &str,
	response: meeting::Response,
) -> Result<(), String> {
	let path = crate::task_db::path().ok_or("Cannot locate database")?;
	let (event, series) = match repository::event(&path, calendar_id, id)? {
		Some(event) => {
			let series = to_series
				.then(|| event.details.recurring_event_id.clone())
				.flatten();
			(event, series)
		}
		// A series' master isn't kept, only its occurrences: one of them
		// stands for it, locked with the rest until the series is back.
		None => match repository::occurrence(&path, calendar_id, id)? {
			Some(occurrence) => (occurrence, Some(id.to_owned())),
			// None of it is on the timeline, so nothing waits on the answer.
			None if crate::config::isolated() => return Ok(()),
			None => {
				let settings = crate::config::Config::load().calendar;
				return send::reply(
					&GoogleClient::from_settings(&settings),
					calendar_id,
					id,
					email,
					response,
				)
				.map_err(|error| error.to_string());
			}
		},
	};
	let mut answered = event.clone();
	answered.details.attendance.set_own_response(response);
	operations::submit_and_wait(
		operations::Job::Reply {
			event: answered.clone(),
			email: email.into(),
			response,
			series,
		},
		Some(&answered),
		&event.calendar_id,
		&event.id,
	)
}

/// Renames a Google calendar the user owns and sets its description, then
/// keeps both in the cached calendar list. A blank name is refused, as
/// Google refuses it. Blocking: run it off the UI thread.
pub fn update_calendar(
	settings: &CalendarSettings,
	id: &str,
	name: &str,
	description: &str,
) -> Result<(), String> {
	let name = name.trim();
	if name.is_empty() {
		return Err("A calendar needs a name".to_owned());
	}
	let description = description.trim();
	let token = GoogleClient::from_settings(settings)
		.access_token()
		.map_err(|error| error.to_string())?;
	api::patch_calendar(&token, id, name, description)
		.map_err(|error| describe_event_write_error(error).to_string())?;
	let path = crate::task_db::path().ok_or("Cannot locate database")?;
	repository::update_calendar(&path, id, name, description)
}

/// Deletes a single event on Google. Tasks are Google Tasks, not calendar
/// events, so callers should guard with [`Event::is_task`] before reaching
/// here.
pub fn delete_event(calendar_id: &str, event_id: &str) -> Result<(), String> {
	delete_event_scope(calendar_id, event_id, SaveScope::Current, false)
}

/// Delete an occurrence or a selected portion of its series.
pub fn delete_event_scope(
	calendar_id: &str,
	event_id: &str,
	scope: SaveScope,
	notify: bool,
) -> Result<(), String> {
	operations::submit(
		operations::Job::Delete {
			calendar: calendar_id.into(),
			id: event_id.into(),
			scope,
			notify,
			with_tasks: None,
		},
		None,
		calendar_id,
		event_id,
	)
}

/// Deletes a time block with `scope`, and the tasks and habits planned in
/// the occurrences it deletes rather than taking them out of the block.
pub fn delete_block_with_tasks(
	block: &Event,
	scope: SaveScope,
	notify: bool,
) -> Result<(), String> {
	operations::submit(
		operations::Job::Delete {
			calendar: block.calendar_id.clone(),
			id: block.id.clone(),
			scope,
			notify,
			with_tasks: Some(Box::new(block.clone())),
		},
		None,
		&block.calendar_id,
		&block.id,
	)
}

/// Where each of a habit's own repeating events next occurs from `from` on,
/// as (calendar, occurrence ID). Deleting "this and following" at each ends
/// the habit's own repeat there, as when it starts repeating with a time
/// block instead. Blocking: call it from a worker thread.
pub fn habit_repeats_from(
	settings: &CalendarSettings,
	habit_id: &str,
	from: DateTime<Local>,
) -> Result<Vec<(String, String)>, String> {
	use crate::timeblocking::reconcile::Remote;
	// Test runs keep everything local: nothing may reach Google.
	if crate::config::isolated() {
		return Ok(Vec::new());
	}
	let token = GoogleClient::from_settings(settings)
		.access_token()
		.map_err(|error| error.to_string())?;
	let mut found = Vec::new();
	for habit in api::fetch_habits(&token, settings.app_calendar.as_deref())? {
		if habit.habit_id.as_deref() != Some(habit_id) || habit.recurrence.is_empty() {
			continue;
		}
		let mut remote =
			api::block_sync::GoogleRemote::new(token.clone(), settings, &habit.calendar_id);
		if let Some(next) = remote.first_occurrence(&habit.calendar_id, &habit.id, from)? {
			found.push((habit.calendar_id, next.id));
		}
	}
	Ok(found)
}

/// Turns a read-only-token rejection into something a user can act on,
/// keeping the error's kind.
pub(super) fn describe_task_write_error(error: GoogleError) -> GoogleError {
	match error.kind {
		google::Kind::MissingScope => GoogleError {
			detail: "Reconnect Google in Settings so Tasks can be ticked off".to_owned(),
			context: String::new(),
			..error
		},
		_ => error,
	}
}

/// Turns a read-only-token rejection into something a user can act on.
pub(super) fn describe_event_write_error(error: GoogleError) -> GoogleError {
	match error.kind {
		google::Kind::MissingScope => GoogleError {
			detail: "Reconnect Google in Settings to save calendar changes".to_owned(),
			context: String::new(),
			..error
		},
		_ => error,
	}
}

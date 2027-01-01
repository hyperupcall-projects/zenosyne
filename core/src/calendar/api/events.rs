//! Adding, changing and deleting events, one occurrence or a whole series.

use super::*;

pub fn patch_event_time(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
	start: DateTime<Local>,
	end: DateTime<Local>,
	notify: bool,
) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}?sendUpdates={}",
		urlencoding::encode(calendar_id),
		urlencoding::encode(event_id),
		if notify { "all" } else { "none" },
	);
	let body = serde_json::json!({
        "start": { "dateTime": start.with_timezone(&Utc).to_rfc3339(), "timeZone": iana_time_zone::get_timezone().map_err(|e|e.to_string())? },
        "end": { "dateTime": end.with_timezone(&Utc).to_rfc3339(), "timeZone": iana_time_zone::get_timezone().map_err(|e|e.to_string())? },
    })
    .to_string();

	patch(&url, access_token, &body, "Google Calendar")
}

/// Sets an event's location on Google and nothing else. An empty location
/// clears it. Blocking: call it from the app's `blocking::run`.
pub fn patch_event_location(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
	location: &str,
) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(calendar_id),
		urlencoding::encode(event_id),
	);
	let body = serde_json::json!({ "location": location }).to_string();

	patch(&url, access_token, &body, "Google Calendar")
}

/// Load an event for the editor, retaining its calendar's default reminders.
/// Blocking: call it from the app's `blocking::run`.
pub fn fetch_event(access_token: &str, original: &Event, id: &str) -> Result<Event, String> {
	let url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(&original.calendar_id),
		urlencoding::encode(id)
	);
	let entry: EventEntry = get(&url, access_token)?;
	editor_event(entry, original)
}

/// Resolve a master opened from Habits to an instance so saving "current"
/// cannot accidentally patch every occurrence in the series.
pub fn fetch_first_occurrence(access_token: &str, master: &Event) -> Result<Event, String> {
	let url = format!(
		"{EVENTS}/{}/events/{}/instances?maxResults=1",
		urlencoding::encode(&master.calendar_id),
		urlencoding::encode(&master.id),
	);
	let page: EventList = get(&url, access_token)?;
	let entry = page
		.items
		.into_iter()
		.next()
		.ok_or("This habit has no occurrences to edit")?;
	editor_event(entry, master)
}

/// Answers an invitation. Only the user's own entry is sent, which is what
/// `attendeesOmitted` is for: a guest may not be able to see the rest of the
/// list, and must not overwrite it. Blocking: call it from `blocking::run`.
pub fn reply_to_event(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
	email: &str,
	response: crate::calendar::meeting::Response,
) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}?sendUpdates=all",
		urlencoding::encode(calendar_id),
		urlencoding::encode(event_id),
	);
	patch(
		&url,
		access_token,
		&reply_body(email, response).to_string(),
		"Google Calendar",
	)
}

pub(super) fn reply_body(
	email: &str,
	response: crate::calendar::meeting::Response,
) -> serde_json::Value {
	serde_json::json!({
		"attendeesOmitted": true,
		"attendees": [{ "email": email, "responseStatus": response.api_value() }],
	})
}

/// What the app needs to know once an edit has reached Google.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved {
	/// The event's page on Google Calendar.
	pub link: String,
	/// The user asked for Zoom and the event still has no Zoom link.
	pub zoom_needed: bool,
}

/// Whether Google should email guests about an edit. Saving a form with nothing
/// of theirs changed, such as the user's own reminders, isn't news; and a Zoom
/// meeting still to be added means the email is better sent with its link, when
/// the user saves on Google Calendar and it offers to.
fn notifies_guests(
	original: &Event,
	draft: &crate::calendar::EditDraft,
	description: &str,
	written: crate::calendar::meeting::Written,
) -> bool {
	let changed = written.guests_changed
		|| written.conference_changed
		|| draft.recurrence_changed
		|| draft.title != original.title
		|| draft.start != original.start
		|| draft.end != original.end
		|| description != original.details.description.as_str();
	// A guest who may only invite others still has to reach those they invite.
	draft.meeting.notify
		&& (draft.meeting.can_manage || written.guests_changed)
		&& written.has_guests
		&& changed
		&& !written.zoom_needed
}

/// Sends an event patch, and reports a conference Google could not create.
fn patch_event_changes(
	url: &str,
	access_token: &str,
	changes: &serde_json::Value,
	notify: bool,
) -> Result<(), GoogleError> {
	let address = format!(
		"{url}{}",
		crate::calendar::meeting::write_query(changes, notify)
	);
	let (address, changes) =
		crate::calendar::event_color::prepare("PATCH", &address, access_token, changes)?;
	#[cfg(test)]
	if let Some(answer) = faked_google("PATCH", &address, Some(&changes.to_string())) {
		let response = serde_json::from_str(&answer?).map_err(|error| error.to_string())?;
		return match crate::calendar::meeting::conference_failure(&response) {
			Some(reason) => Err(reason.to_owned().into()),
			None => Ok(()),
		};
	}
	let request = google::Request::new("Google Calendar", "PATCH", &address, access_token)
		.with_body(&changes);
	let result = agent()
		.patch(&address)
		.header("Authorization", &format!("Bearer {access_token}"))
		.header("Content-Type", "application/json")
		.send(&changes.to_string());
	let response: serde_json::Value =
		request.read_json(request.send(result)?, "Google Calendar response")?;
	match crate::calendar::meeting::conference_failure(&response) {
		Some(reason) => Err(reason.to_owned().into()),
		None => Ok(()),
	}
}

/// The event's page once it has moved, as the link names its calendar.
fn link_after_move(
	access_token: &str,
	destination: &str,
	event_id: &str,
) -> Result<String, GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(destination),
		urlencoding::encode(event_id),
	);
	let moved: EventEntry = get(&url, access_token)?;
	Ok(moved.html_link)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn event_patch_body(
	title: &str,
	description: &str,
	color_id: Option<&str>,
	start: DateTime<Local>,
	end: DateTime<Local>,
	recurrence: Option<&[String]>,
	projects: &[u64],
	all_day: bool,
	labels: &[String],
	options: Option<&crate::calendar::event_options::EventOptions>,
) -> Result<serde_json::Value, String> {
	let mut body = serde_json::json!({
		"summary": title,
		"start": { "dateTime": start.with_timezone(&Utc).to_rfc3339(), "timeZone": iana_time_zone::get_timezone().map_err(|e|e.to_string())? },
		"end": { "dateTime": end.with_timezone(&Utc).to_rfc3339(), "timeZone": iana_time_zone::get_timezone().map_err(|e|e.to_string())? },
	});
	if let Some(options) = options {
		options.write(&mut body)?;
	}
	body["description"] = serde_json::Value::String(description.to_owned());
	crate::calendar::projects::write(&mut body, projects)?;
	body["extendedProperties"]["private"]["ttLabels"] = serde_json::to_string(labels)
		.map_err(|e| e.to_string())?
		.into();
	// Display defaults belong to Zenosyne. Omitting colorId also preserves
	// any explicit Google color when editing an existing event.
	colors::write(&mut body, color_id);
	if all_day {
		body["start"] = serde_json::json!({ "date": start.date_naive().to_string() });
		body["end"] = serde_json::json!({ "date": end.date_naive().to_string() });
	}
	// Always send the array when the caller owns the recurrence, even when
	// empty: omitting it on a PATCH would leave an earlier recurrence in
	// place when the user turned it off. An expanded instance passes `None`
	// so editing one occurrence does not rewrite its series.
	if let Some(recurrence) = recurrence {
		body["recurrence"] = serde_json::Value::Array(
			recurrence
				.iter()
				.map(|line| serde_json::Value::String(line.clone()))
				.collect(),
		);
	}

	Ok(body)
}

pub(super) fn move_event_url(
	source: &str,
	event_id: &str,
	destination: &str,
	send_updates: Option<&str>,
) -> String {
	let mut url = format!(
		"{EVENTS}/{}/events/{}/move?destination={}",
		urlencoding::encode(source),
		urlencoding::encode(event_id),
		urlencoding::encode(destination),
	);
	if let Some(updates) = send_updates {
		url.push_str("&sendUpdates=");
		url.push_str(urlencoding::encode(updates).as_ref());
	}
	url
}

/// Moves an event, or a whole series by its master's id, to another calendar
/// (or another user's primary calendar email to transfer its organizer).
/// Google keeps the event's id. It refuses to move a single occurrence.
fn move_event(
	access_token: &str,
	source: &str,
	event_id: &str,
	destination: &str,
	send_updates: Option<&str>,
) -> Result<(), GoogleError> {
	post(
		&move_event_url(source, event_id, destination, send_updates),
		access_token,
		"",
		"Google Calendar",
	)
	.map(|_| ())
}

/// Puts an event's color back after [`move_event`], which drops its label:
/// labels belong to one calendar. The event has moved by then, so failing to
/// is only logged.
fn restore_color(
	access_token: &str,
	destination: &str,
	event_id: &str,
	picked: Option<&str>,
	before: &serde_json::Value,
) {
	let color = picked
		.or_else(|| before["colorId"].as_str())
		.unwrap_or_default();
	let calendar_url = format!("{EVENTS}/{}", urlencoding::encode(destination));
	if color.is_empty() && !crate::calendar::kind_labels::used_by(&calendar_url) {
		return;
	}
	let url = format!(
		"{calendar_url}/events/{}?sendUpdates=none",
		urlencoding::encode(event_id)
	);
	let body = serde_json::json!({"colorId": color}).to_string();
	if let Err(error) = patch(&url, access_token, &body, "Google Calendar") {
		log::warn!("could not restore a moved event's color: {error}");
	}
}

/// Writes a single occurrence, its whole series, or a new series from here,
/// taking it to `draft.calendar_id` (or transferring ownership to
/// `draft.meeting.new_organizer`) when requested.
///
/// The fields are written before the move, so retrying after a refused move
/// repeats harmless writes rather than looking on the wrong calendar.
pub fn save_event_scope(
	access_token: &str,
	original: &Event,
	draft: &crate::calendar::EditDraft,
	scope: crate::calendar::SaveScope,
	description: &str,
	color_id: Option<&str>,
) -> Result<Saved, GoogleError> {
	use crate::calendar::SaveScope;
	let source = original.calendar_id.as_str();
	let new_organizer = draft.meeting.new_organizer.as_deref().filter(|email| {
		!email.is_empty() && !email.eq_ignore_ascii_case(&original.details.organizer_email)
	});
	let destination = new_organizer.unwrap_or(draft.calendar_id.as_str());
	let moving = source != destination || new_organizer.is_some();
	let move_updates = new_organizer.map(|_| if draft.meeting.notify { "all" } else { "none" });
	let url = format!("{EVENTS}/{}/events", urlencoding::encode(source));
	let instance_url = format!("{url}/{}", urlencoding::encode(&original.id));
	let instance: serde_json::Value = get(&instance_url, access_token)?;
	let series_id = instance["recurringEventId"].as_str();
	if moving && scope == SaveScope::Current && series_id.is_some() {
		return Err(if new_organizer.is_some() {
			"One occurrence can't change organizer. Save all events, or the current and future ones."
		} else {
			"One occurrence can't change calendar. Save all events, or the current and future ones."
		}
		.to_owned()
		.into());
	}
	let recurrence = draft.recurrence_lines()?;
	let mut changes = event_patch_body(
		&draft.title,
		description,
		color_id,
		draft.start,
		draft.end,
		if series_id.is_none() {
			Some(&recurrence)
		} else {
			None
		},
		&draft.projects.ids,
		draft.all_day,
		&draft.labels,
		Some(&draft.options),
	)?;
	// A time edit must not publish an occurrence's unrelated overrides to its
	// whole series, or restore stale metadata over a newer remote edit.
	let fields = changes.as_object_mut().expect("event patch object");
	for (key, unchanged) in [
		("summary", draft.title == original.title),
		("description", description == original.details.description),
		(
			"reminders",
			draft.options.reminders == original.details.options.reminders,
		),
		(
			"transparency",
			draft.options.transparency == original.details.options.transparency,
		),
		(
			"visibility",
			draft.options.visibility == original.details.options.visibility,
		),
	] {
		if unchanged {
			fields.remove(key);
		}
	}
	let private = changes["extendedProperties"]["private"]
		.as_object_mut()
		.expect("event private properties");
	if draft.projects.ids == original.details.projects {
		private.remove("ttProjects");
	}
	if draft.labels == original.details.labels {
		private.remove("ttLabels");
	}
	if draft.options.notification_settings == original.details.options.notification_settings {
		private.remove(crate::calendar::event_options::NOTIFICATIONS_PROPERTY);
	}
	if draft.options.block_streams == original.details.options.block_streams {
		private.remove(crate::timeblocking::planner::PROPERTY);
	}
	if draft.all_day_pair != original.details.all_day_pair {
		private.insert(
			crate::calendar::all_day::PROPERTY.into(),
			draft
				.all_day_pair
				.clone()
				.map_or(serde_json::Value::Null, Into::into),
		);
	}
	if draft.habit_changed {
		let habit = draft.habit_id.clone();
		if series_id.is_some() && scope == SaveScope::Current {
			private.insert(
				crate::habits::OCCURRENCE_LINK_PROPERTY.into(),
				habit.unwrap_or_default().into(),
			);
		} else {
			private.insert(
				crate::habits::LINK_PROPERTY.into(),
				habit.map_or(serde_json::Value::Null, Into::into),
			);
		}
	}
	if let Some(place) = &draft.place {
		changes["location"] = place.location.clone().into();
	}
	if let Some(data) = draft.edited_task_data(original, colors::selection(&draft.color_input)?)? {
		changes["extendedProperties"]["private"]["ttKind"] = "task".into();
		crate::calendar::calendar_tasks::write_data(&mut changes, &data)?;
	}
	let request_id = crate::calendar::meeting::request_id()?;
	let calendars = if moving && new_organizer.is_none() {
		vec![source.to_owned(), destination.to_owned()]
	} else {
		vec![source.to_owned()]
	};
	if scope == SaveScope::Current || series_id.is_none() {
		clear_previous_time_form(&mut changes, original, draft);
		let written = draft
			.meeting
			.write(&mut changes, Some(&instance), &request_id);
		let notify = notifies_guests(original, draft, description, written);
		patch_event_changes(&instance_url, access_token, &changes, notify)?;
		let mut link = instance["htmlLink"].as_str().unwrap_or_default().to_owned();
		if moving {
			move_event(
				access_token,
				source,
				&original.id,
				destination,
				move_updates,
			)?;
			if new_organizer.is_none() {
				restore_color(access_token, destination, &original.id, color_id, &instance);
			}
			if written.zoom_needed && new_organizer.is_none() {
				link = link_after_move(access_token, destination, &original.id)?;
			}
		}
		// The event is itself a series, or has just become or stopped being
		// one: its occurrences on other days changed with it.
		if series_id.is_none()
			&& (!recurrence.is_empty() || !original.details.recurrence.is_empty())
		{
			let owner_cal = if new_organizer.is_some() {
				source
			} else {
				destination
			};
			crate::calendar::series::note(owner_cal, &original.id, calendars);
		}
		return Ok(Saved {
			link,
			zoom_needed: written.zoom_needed,
		});
	}
	let series_id = series_id.unwrap();
	let master_url = format!("{url}/{}", urlencoding::encode(series_id));
	let master: serde_json::Value = get(&master_url, access_token)?;
	let master_start = json_event_start(&master["start"])?;
	let boundary = json_event_start(&instance["originalStartTime"])?;
	let all = scope == SaveScope::All || boundary <= master_start;
	let original_lines: Vec<String> = serde_json::from_value(master["recurrence"].clone())
		.map_err(|error| format!("Could not read series recurrence: {error}"))?;
	let mut future_lines = if draft.recurrence_changed {
		recurrence
	} else {
		original_lines.clone()
	};
	let mut past_lines = Vec::new();
	if !all {
		let prior_count = if original_lines.iter().any(|line| line.contains("COUNT=")) {
			count_prior_instances(access_token, &master_url, boundary)?
		} else {
			0
		};
		let split = split_recurrence(&original_lines, boundary, prior_count, original.all_day)?;
		past_lines = split.0;
		if !draft.recurrence_changed {
			future_lines = split.1;
		}
	}
	changes["recurrence"] = serde_json::json!(future_lines);
	let start = if scope == SaveScope::All {
		Local
			.from_local_datetime(
				&(master_start.naive_local()
					+ (draft.start.naive_local() - original.start.naive_local())),
			)
			.earliest()
			.ok_or("The new series time does not exist in this timezone")?
	} else {
		draft.start
	};
	let end = start + (draft.end - draft.start);
	if draft.all_day {
		changes["start"] = serde_json::json!({"date": start.date_naive().to_string()});
		changes["end"] = serde_json::json!({"date": end.date_naive().to_string()});
	} else {
		// A recurring event needs an IANA zone to keep its wall time over DST.
		let zone = master["start"]["timeZone"]
			.as_str()
			.map(str::to_owned)
			.unwrap_or_else(|| iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into()));
		changes["start"] = serde_json::json!({"dateTime": start.to_rfc3339(), "timeZone": zone});
		changes["end"] = serde_json::json!({"dateTime": end.to_rfc3339(), "timeZone": zone});
	}
	// Preserve private metadata belonging to other features and integrations.
	let mut properties = master["extendedProperties"].clone();
	if !properties.is_object() {
		properties = serde_json::json!({});
	}
	for (key, value) in changes["extendedProperties"]["private"]
		.as_object()
		.into_iter()
		.flatten()
	{
		properties["private"][key] = value.clone();
	}
	changes["extendedProperties"] = properties;
	let written = draft
		.meeting
		.write(&mut changes, Some(&master), &request_id);
	let notify = notifies_guests(original, draft, description, written);
	if all {
		clear_previous_time_form(&mut changes, original, draft);
		patch_event_changes(&master_url, access_token, &changes, notify)?;
		// The habit picked for all events replaces one this occurrence was
		// given on its own, which the series' link would not override.
		if draft.habit_changed
			&& instance["extendedProperties"]["private"][crate::habits::OCCURRENCE_LINK_PROPERTY]
				.is_string()
		{
			let cleared = serde_json::json!({"extendedProperties": {"private": {
				crate::habits::OCCURRENCE_LINK_PROPERTY: null
			}}});
			patch(
				&instance_url,
				access_token,
				&cleared.to_string(),
				"Google Calendar habit",
			)?;
		}
		let mut link = master["htmlLink"].as_str().unwrap_or_default().to_owned();
		if moving {
			move_event(access_token, source, series_id, destination, move_updates)?;
			if new_organizer.is_none() {
				restore_color(access_token, destination, series_id, color_id, &master);
			}
			if written.zoom_needed && new_organizer.is_none() {
				link = link_after_move(access_token, destination, series_id)?;
			}
		}
		let owner_cal = if new_organizer.is_some() {
			source
		} else {
			destination
		};
		crate::calendar::series::note(owner_cal, series_id, calendars);
		return Ok(Saved {
			link,
			zoom_needed: written.zoom_needed,
		});
	}
	// Clone writable fields so guests, location, reminders and conferencing survive.
	let mut replacement = master.clone();
	for key in [
		"id",
		"etag",
		"kind",
		"htmlLink",
		"created",
		"updated",
		"iCalUID",
		"sequence",
		"organizer",
		"creator",
		"recurringEventId",
		"originalStartTime",
		"hangoutLink",
		"status",
	] {
		replacement.as_object_mut().unwrap().remove(key);
	}
	for (key, value) in changes.as_object().unwrap() {
		replacement[key] = value.clone();
	}
	// A null removes a property from an event that exists; a new one simply
	// goes without.
	for visibility in ["private", "shared"] {
		if let Some(properties) = replacement["extendedProperties"][visibility].as_object_mut() {
			properties.retain(|_, value| !value.is_null());
		}
	}
	// Tasks repeating with the old series must find the new one.
	let mut ancestry = split_from(&replacement["extendedProperties"]);
	ancestry.push(format!("{source}/{series_id}"));
	replacement["extendedProperties"]["private"][SPLIT_FROM] = serde_json::to_string(&ancestry)
		.map_err(|e| e.to_string())?
		.into();
	// The new series starts out on the user's calendar (or destination calendar);
	// when transferring ownership to another organizer, create on the user's
	// calendar first and then transfer via events.move.
	let create_calendar = if new_organizer.is_some() {
		draft.calendar_id.as_str()
	} else {
		destination
	};
	let query = crate::calendar::meeting::write_query(&replacement, notify);
	let response = post(
		&format!(
			"{EVENTS}/{}/events{query}",
			urlencoding::encode(create_calendar)
		),
		access_token,
		&replacement.to_string(),
		"Google Calendar",
	)?;
	let created: CreatedEvent =
		serde_json::from_str(&response).map_err(|error| error.to_string())?;
	if created.id.is_empty() {
		return Err("Google Calendar did not return the new series".into());
	}
	let truncated = serde_json::json!({"recurrence": past_lines});
	if let Err(error) = patch(
		&master_url,
		access_token,
		&truncated.to_string(),
		"Google Calendar",
	) {
		if let Err(rollback) = delete_event(access_token, create_calendar, &created.id) {
			return Err(GoogleError {
				detail: format!(
					"{error}. Could not remove the replacement series: {rollback}. Refresh before retrying."
				),
				context: String::new(),
				..error
			});
		}
		return Err(error);
	}
	if let Some(org_email) = new_organizer {
		move_event(
			access_token,
			create_calendar,
			&created.id,
			org_email,
			move_updates,
		)?;
	}
	// The old series now ends before this occurrence; the new one carries on.
	crate::calendar::series::note(source, series_id, vec![source.to_owned()]);
	crate::calendar::series::note(
		create_calendar,
		&created.id,
		vec![create_calendar.to_owned()],
	);
	Ok(Saved {
		link: created.html_link,
		zoom_needed: written.zoom_needed,
	})
}

fn clear_previous_time_form(
	body: &mut serde_json::Value,
	original: &Event,
	draft: &crate::calendar::EditDraft,
) {
	if original.all_day == draft.all_day {
		return;
	}
	for side in ["start", "end"] {
		if draft.all_day {
			body[side]["dateTime"] = serde_json::Value::Null;
			body[side]["timeZone"] = serde_json::Value::Null;
		} else {
			body[side]["date"] = serde_json::Value::Null;
		}
	}
}

pub(super) fn json_event_start(value: &serde_json::Value) -> Result<DateTime<Local>, String> {
	if let Some(time) = value["dateTime"].as_str() {
		return DateTime::parse_from_rfc3339(time)
			.map(|time| time.with_timezone(&Local))
			.map_err(|error| error.to_string());
	}
	let date = value["date"]
		.as_str()
		.ok_or("Google Calendar did not return the original event time")?;
	let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|error| error.to_string())?;
	Local
		.from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
		.earliest()
		.ok_or_else(|| "The event date does not exist in this timezone".into())
}

fn count_prior_instances(
	token: &str,
	master_url: &str,
	boundary: DateTime<Local>,
) -> Result<u64, String> {
	let mut count = 0;
	let mut page = String::new();
	loop {
		let url = format!(
			"{master_url}/instances?showDeleted=true&maxResults=2500&pageToken={}",
			urlencoding::encode(&page)
		);
		let response: serde_json::Value = get(&url, token)?;
		for event in response["items"].as_array().into_iter().flatten() {
			if json_event_start(&event["originalStartTime"])? < boundary {
				count += 1;
			}
		}
		match response["nextPageToken"].as_str() {
			Some(next) => page = next.to_owned(),
			None => return Ok(count),
		}
	}
}

/// The repeat rule of the series `series_id` from its occurrence starting at
/// `from` on, so something joining the series there repeats with its
/// remaining occurrences rather than overrunning a repeat count.
pub fn series_recurrence_from(
	token: &str,
	calendar_id: &str,
	series_id: &str,
	from: DateTime<Local>,
) -> Result<Vec<String>, GoogleError> {
	let master_url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(calendar_id),
		urlencoding::encode(series_id)
	);
	let master: serde_json::Value = get(&master_url, token)?;
	let lines: Vec<String> = serde_json::from_value(master["recurrence"].clone())
		.map_err(|error| format!("Could not read the time block's repeat rule: {error}"))?;
	if from <= json_event_start(&master["start"])?
		|| !lines.iter().any(|line| line.contains("COUNT="))
	{
		return Ok(lines);
	}
	let prior = count_prior_instances(token, &master_url, from)?;
	let (_, future) = split_recurrence(&lines, from, prior, master["start"]["date"].is_string())?;
	Ok(future)
}

/// Trim the old RRULE and retain the remaining COUNT for the replacement.
pub(super) fn split_recurrence(
	lines: &[String],
	boundary: DateTime<Local>,
	prior_count: u64,
	all_day: bool,
) -> Result<(Vec<String>, Vec<String>), String> {
	if lines
		.iter()
		.filter(|line| line.starts_with("RRULE:"))
		.count()
		!= 1
		|| (lines.iter().any(|line| line.contains("COUNT="))
			&& lines.iter().any(|line| line.starts_with("EXDATE")))
	{
		return Err(
			"This custom series cannot be split here. Use Save current event or Save all events."
				.into(),
		);
	}
	let mut past = Vec::new();
	let mut future = Vec::new();
	for line in lines {
		if line.starts_with("EXDATE") {
			// Exclusions outside a series' range have no effect.
			past.push(line.clone());
			future.push(line.clone());
			continue;
		}
		let rule = line.strip_prefix("RRULE:").ok_or(
			"This custom series cannot be split here. Use Save current event or Save all events.",
		)?;
		let mut old = Vec::new();
		let mut new = Vec::new();
		for part in rule.split(';') {
			if let Some(count) = part.strip_prefix("COUNT=") {
				let count: u64 = count.parse().map_err(|_| "Invalid series repeat count")?;
				let remaining = count
					.checked_sub(prior_count)
					.filter(|count| *count > 0)
					.ok_or("Could not determine the remaining series repeat count")?;
				new.push(format!("COUNT={remaining}"));
			} else {
				new.push(part.to_owned());
			}
			if !part.starts_with("COUNT=") && !part.starts_with("UNTIL=") {
				old.push(part.to_owned());
			}
		}
		let until = if all_day {
			boundary
				.date_naive()
				.pred_opt()
				.ok_or("Invalid series date")?
				.format("%Y%m%d")
				.to_string()
		} else {
			(boundary.with_timezone(&Utc) - chrono::Duration::seconds(1))
				.format("%Y%m%dT%H%M%SZ")
				.to_string()
		};
		old.push(format!("UNTIL={until}"));
		past.push(format!("RRULE:{}", old.join(";")));
		future.push(format!("RRULE:{}", new.join(";")));
	}
	Ok((past, future))
}

/// Creates an event on Google and returns its confirmed ID and links.
///
/// Only the fields the add-event popup collects are sent: the title, an
/// optional description, and the two times, as dates when `all_day`. Blocking: call it from
/// the app's `blocking::run`.
#[allow(clippy::too_many_arguments)]
pub fn insert_event(
	access_token: &str,
	insert_id: Option<&str>,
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
	options: Option<&crate::calendar::event_options::EventOptions>,
	meeting: Option<&crate::calendar::meeting::Form>,
) -> Result<Inserted, GoogleError> {
	let url = format!("{EVENTS}/{}/events", urlencoding::encode(calendar_id));
	let mut body = serde_json::json!({ "summary": title });
	write_times(&mut body, start, end, all_day, !recurrence.is_empty())?;
	if let Some(id) = insert_id {
		body["id"] = id.into();
	}
	if let Some(options) = options {
		options.write(&mut body)?;
	}
	body["description"] = serde_json::Value::String(description.to_owned());
	crate::calendar::projects::write(&mut body, projects)?;
	if !labels.is_empty() {
		body["extendedProperties"]["private"]["ttLabels"] = serde_json::to_string(labels)
			.map_err(|error| format!("Could not save the labels: {error}"))?
			.into();
	}
	if let Some(pair) = pair {
		body["extendedProperties"]["private"][crate::calendar::all_day::PROPERTY] = pair.into();
	}
	if let Some(data) = task_data {
		body["extendedProperties"]["private"]["ttKind"] = "task".into();
		crate::calendar::calendar_tasks::write_data(&mut body, data)?;
	}
	// Display defaults belong to Zenosyne. Omitting colorId also preserves
	// any explicit Google color when editing an existing event.
	colors::write(&mut body, color_id);
	if !recurrence.is_empty() {
		body["recurrence"] = serde_json::Value::Array(
			recurrence
				.iter()
				.map(|line| serde_json::Value::String(line.clone()))
				.collect(),
		);
	}

	let mut notify = false;
	if let Some(meeting) = meeting {
		let request_id = crate::calendar::meeting::request_id()?;
		let written = meeting.write(&mut body, None, &request_id);
		// A Zoom meeting still to be added means the invitation is better sent
		// with its link, when the user saves on Google Calendar.
		notify = meeting.notify && written.has_guests && !written.zoom_needed;
	}
	let query = crate::calendar::meeting::write_query(&body, notify);

	let response = match post(
		&format!("{url}{query}"),
		access_token,
		&body.to_string(),
		"Google Calendar",
	) {
		Ok(response) => response,
		Err(error) if error.status == Some(409) && body["id"].is_string() => {
			let item_url = format!("{url}/{}", body["id"].as_str().unwrap());
			patch_event_changes(&item_url, access_token, &body, notify)?;
			get::<serde_json::Value>(&item_url, access_token)?.to_string()
		}
		Err(error) => return Err(error),
	};
	let value: serde_json::Value = serde_json::from_str(&response)
		.map_err(|error| format!("Google Calendar response: {error}"))?;
	// The event exists whatever became of its call. Failing here would invite a
	// second save and a duplicate, so it is left without a link to add later.
	if let Some(reason) = crate::calendar::meeting::conference_failure(&value) {
		log::warn!("{reason}");
	}
	let created: EventEntry = serde_json::from_value(value)
		.map_err(|error| format!("Google Calendar response: {error}"))?;

	if created.id.is_empty() {
		return Err("Google Calendar did not return the new event"
			.to_owned()
			.into());
	}
	// The overlay only shows the new series' first occurrence, and the sync
	// asked for when saving may have reached Google before this did.
	if !recurrence.is_empty() {
		crate::calendar::series::note(calendar_id, &created.id, vec![calendar_id.to_owned()]);
	}
	let details = details_of(&created);
	Ok(Inserted {
		id: created.id,
		link: details.link,
		meeting: details.meeting,
	})
}

/// Writes an event's `start` and `end`: dates for an all-day event, with
/// Google's exclusive end, or instants for a timed one.
fn write_times(
	body: &mut serde_json::Value,
	start: DateTime<Local>,
	end: DateTime<Local>,
	all_day: bool,
	recurring: bool,
) -> Result<(), GoogleError> {
	if all_day {
		body["start"] = serde_json::json!({ "date": start.date_naive().to_string() });
		body["end"] = serde_json::json!({ "date": end.date_naive().to_string() });
	} else {
		// Google rejects a recurring event without a time zone: it needs one
		// to expand the rule across daylight-saving changes.
		let zone = iana_time_zone::get_timezone().ok();
		if recurring && zone.is_none() {
			return Err("A time zone is required for repeating events. Set your system time zone and try again.".into());
		}
		let time = |when: DateTime<Local>| {
			let mut value =
				serde_json::json!({ "dateTime": when.with_timezone(&Utc).to_rfc3339() });
			if let Some(zone) = &zone {
				value["timeZone"] = serde_json::Value::String(zone.clone());
			}
			value
		};
		body["start"] = time(start);
		body["end"] = time(end);
	}
	Ok(())
}

/// What Google reports about an event it has just created.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inserted {
	pub id: String,
	pub link: String,
	pub meeting: String,
}

/// Delete the selected instance, truncate its series, or delete its master.
pub fn delete_event_scope(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
	scope: crate::calendar::SaveScope,
	notify: bool,
) -> Result<(), GoogleError> {
	use crate::calendar::SaveScope;
	let delete_event = |id: &str| delete_event_notifying(access_token, calendar_id, id, notify);
	if scope == SaveScope::Current {
		return delete_event(event_id);
	}
	let base = format!("{EVENTS}/{}/events", urlencoding::encode(calendar_id));
	let instance_url = format!("{base}/{}", urlencoding::encode(event_id));
	let instance: serde_json::Value = get(&instance_url, access_token)?;
	let Some(series_id) = instance["recurringEventId"].as_str() else {
		delete_event(event_id)?;
		// A series deleted by its master (a habit's events) takes every
		// occurrence with it, not only the one the overlay knows about.
		if instance["recurrence"]
			.as_array()
			.is_some_and(|lines| !lines.is_empty())
		{
			crate::calendar::series::note(calendar_id, event_id, vec![calendar_id.to_owned()]);
		}
		return Ok(());
	};
	let deleted_series = || -> Result<(), GoogleError> {
		match delete_event(series_id) {
			// Already gone is what a delete wants; the cache still has to catch up.
			Err(error) if error.status != Some(404) => return Err(error),
			_ => {}
		}
		crate::calendar::series::note(calendar_id, series_id, vec![calendar_id.to_owned()]);
		Ok(())
	};
	if scope == SaveScope::All {
		return deleted_series();
	}
	let master_url = format!("{base}/{}", urlencoding::encode(series_id));
	let master: serde_json::Value = get(&master_url, access_token)?;
	let boundary = json_event_start(&instance["originalStartTime"])?;
	if boundary <= json_event_start(&master["start"])? {
		return deleted_series();
	}
	let lines: Vec<String> = serde_json::from_value(master["recurrence"].clone())
		.map_err(|error| format!("Could not read series recurrence: {error}"))?;
	let prior_count = if lines.iter().any(|line| line.contains("COUNT=")) {
		count_prior_instances(access_token, &master_url, boundary)?
	} else {
		0
	};
	let (past, _) = split_recurrence(
		&lines,
		boundary,
		prior_count,
		master["start"]["date"].is_string(),
	)
	.map_err(|_| "This custom series cannot be split here. Use Delete or Delete all events.")?;
	patch(
		&format!(
			"{master_url}?sendUpdates={}",
			if notify { "all" } else { "none" }
		),
		access_token,
		&serde_json::json!({"recurrence": past}).to_string(),
		"Google Calendar",
	)?;
	crate::calendar::series::note(calendar_id, series_id, vec![calendar_id.to_owned()]);
	Ok(())
}

/// Deletes a single event on Google. A successful call returns `204 No
/// Content` and there is no body to parse. Blocking: call it from
/// the app's `blocking::run`.
pub fn delete_event(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
) -> Result<(), GoogleError> {
	delete_event_notifying(access_token, calendar_id, event_id, false)
}

fn delete_event_notifying(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
	notify: bool,
) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}?sendUpdates={}",
		urlencoding::encode(calendar_id),
		urlencoding::encode(event_id),
		if notify { "all" } else { "none" },
	);

	delete(&url, access_token, "Google Calendar")
}

/// Upcoming invitations on `calendar` the user has yet to answer. A repeating
/// one comes back once, as its series, rather than once per occurrence.
/// Blocking: call it from the app's `blocking::run`.
pub fn fetch_invitations(access_token: &str, calendar: &Calendar) -> Result<Vec<Event>, String> {
	let now = Utc::now();
	let base = format!(
		"{EVENTS}/{}/events?singleEvents=false&maxResults=250&timeMin={}&timeMax={}",
		urlencoding::encode(&calendar.id),
		urlencoding::encode(&now.to_rfc3339()),
		urlencoding::encode(&(now + chrono::Duration::days(INVITATION_DAYS)).to_rfc3339()),
	);
	let mut entries = Vec::new();
	let mut page: Option<String> = None;
	loop {
		let url = match &page {
			Some(token) => format!("{base}&pageToken={}", urlencoding::encode(token)),
			None => base.clone(),
		};
		let list: EventList = get(&url, access_token)?;
		entries.extend(list.items);
		match list.next_page_token {
			Some(next) => page = Some(next),
			None => break,
		}
	}
	let mut events: Vec<Event> = unanswered_invitations(entries)
		.into_iter()
		.filter_map(|entry| parse_event_in_range(entry, calendar, NaiveDate::MIN, NaiveDate::MAX))
		.collect();
	events.sort_by_key(|event| event.start);
	Ok(events)
}

/// The entries the user was invited to and has not answered. An occurrence
/// changed on its own is dropped when its whole series is waiting anyway.
pub(super) fn unanswered_invitations(entries: Vec<EventEntry>) -> Vec<EventEntry> {
	let waiting: Vec<EventEntry> = entries
		.into_iter()
		.filter(|entry| {
			entry.status.as_deref() != Some("cancelled")
				&& !entry.organizer.as_ref().is_some_and(|person| person.own)
				&& entry
					.attendees
					.iter()
					.any(|person| person.own && person.response_status == "needsAction")
		})
		.collect();
	let series: Vec<String> = waiting
		.iter()
		.filter(|entry| !entry.recurrence.is_empty())
		.map(|entry| entry.id.clone())
		.collect();
	waiting
		.into_iter()
		.filter(|entry| {
			entry
				.recurring_event_id
				.as_ref()
				.is_none_or(|id| !series.contains(id))
		})
		.collect()
}

#[derive(Debug, Deserialize)]
struct CreatedEvent {
	#[serde(default)]
	id: String,
	#[serde(default, rename = "htmlLink")]
	html_link: String,
}

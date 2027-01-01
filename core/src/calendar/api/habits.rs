//! Habits on the app's own calendar.

use super::*;

/// A habit event as Google Calendar stores it: the master of a recurring
/// series on the app's Zenosyne calendar.
#[derive(Debug, Clone, PartialEq)]
pub struct HabitEvent {
	pub id: String,
	pub calendar_id: String,
	pub title: String,
	pub notes: String,
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	pub recurrence: Vec<String>,
	pub color_id: Option<String>,
	/// The habit this event counts towards.
	pub habit_id: Option<String>,
}

/// One occurrence that was marked complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HabitCompletion {
	/// The series master, or the event itself when it does not repeat.
	pub series_id: String,
	pub day: NaiveDate,
}

/// Everything the calendar holds about habit events.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HabitListing {
	pub series: Vec<HabitEvent>,
	pub completions: Vec<HabitCompletion>,
}

/// Every habit master on the app's Zenosyne calendar.
///
/// Habits are ordinary Calendar events tagged with `ttKind=habit`, so they
/// keep Google's own recurrence model. `singleEvents=false` returns the master
/// event rather than one expanded instance per occurrence. The Habits tab
/// groups these series and opens them in the shared calendar editor.
pub fn fetch_habits(access_token: &str, calendar: Option<&str>) -> Result<Vec<HabitEvent>, String> {
	fetch_habit_listing(access_token, calendar).map(|listing| listing.series)
}

/// The same masters, along with the occurrences marked complete. Those were
/// patched individually, so Google lists them as exceptions to their series.
pub fn fetch_habit_listing(
	access_token: &str,
	calendar: Option<&str>,
) -> Result<HabitListing, String> {
	let Some(calendar_id) = app_calendar_id(access_token, calendar)? else {
		return Ok(HabitListing::default());
	};
	let mut page_token: Option<String> = None;
	let mut habits = Vec::new();
	let mut completions = Vec::new();
	loop {
		let mut url = format!(
			"{EVENTS}/{}/events?singleEvents=false&maxResults=250&privateExtendedProperty=ttKind%3Dhabit",
			urlencoding::encode(&calendar_id)
		);
		if let Some(token) = &page_token {
			url.push_str("&pageToken=");
			url.push_str(&urlencoding::encode(token));
		}
		let page: EventList = get(&url, access_token)?;
		for mut entry in page.items {
			entry.options.default_reminders = page.default_reminders.clone();

			if entry.status.as_deref() == Some("cancelled") {
				continue;
			}
			if let Some(completion) = habit_completion(&entry) {
				completions.push(completion);
			}
			if entry.recurring_event_id.is_none()
				&& let Some(habit) = parse_habit(entry, &calendar_id)
			{
				habits.push(habit);
			}
		}
		page_token = page.next_page_token;
		if page_token.is_none() {
			break;
		}
	}
	habits.sort_by(|left, right| {
		left.title
			.to_lowercase()
			.cmp(&right.title.to_lowercase())
			.then(left.start.cmp(&right.start))
	});
	Ok(HabitListing {
		series: habits,
		completions,
	})
}

fn habit_completion(entry: &EventEntry) -> Option<HabitCompletion> {
	if entry.extended_properties["private"]["ttCompleted"].as_str() != Some("true") {
		return None;
	}
	let start = parse_date_time(entry.start.as_ref()?.date_time.as_deref()?)?;
	Some(HabitCompletion {
		series_id: entry
			.recurring_event_id
			.clone()
			.unwrap_or_else(|| entry.id.clone()),
		day: start.date_naive(),
	})
}

/// Sets or clears the habit a series counts towards. Google merges private
/// properties on a PATCH, so a null removes only this key.
pub fn link_habit_event(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
	habit_id: Option<&str>,
) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(calendar_id),
		urlencoding::encode(event_id)
	);
	let body = serde_json::json!({
		"extendedProperties": { "private": { crate::habits::LINK_PROPERTY: habit_id } }
	});
	patch(
		&url,
		access_token,
		&body.to_string(),
		"Google Calendar habit",
	)
}

/// The Zenosyne calendar id, or `None` when the calendar does not exist yet.
/// Merely listing habits does not create a calendar.
fn app_calendar_id(access_token: &str, calendar: Option<&str>) -> Result<Option<String>, String> {
	match calendar {
		Some(id) => Ok(Some(id.to_owned())),
		None => crate::calendar::scheduled::find_app_calendar(access_token),
	}
}

/// Creates a habit on the Zenosyne calendar, creating that calendar when this
/// is the first one. Returns the master event Google assigned an id to.
pub fn insert_habit(
	access_token: &str,
	insert_id: Option<&str>,
	calendar: Option<&str>,
	body: &serde_json::Value,
) -> Result<HabitEvent, String> {
	let calendar_id = match calendar {
		Some(id) => id.to_owned(),
		None => crate::calendar::scheduled::app_calendar(access_token)?,
	};
	let url = format!("{EVENTS}/{}/events", urlencoding::encode(&calendar_id));
	let mut body = body.clone();
	if let Some(id) = insert_id {
		body["id"] = id.into();
	}
	let response = match post(
		&url,
		access_token,
		&body.to_string(),
		"Google Calendar habit",
	) {
		Ok(value) => value,
		Err(error) if error.status == Some(409) && body["id"].is_string() => {
			get::<serde_json::Value>(
				&format!("{url}/{}", body["id"].as_str().unwrap()),
				access_token,
			)?
			.to_string()
		}
		Err(error) => return Err(error.into()),
	};
	let created: EventEntry = serde_json::from_str(&response)
		.map_err(|error| format!("Google Calendar habit response: {error}"))?;
	// As for any new series: only its first occurrence is shown until Google
	// is asked for the rest (see `insert_event`).
	if !created.recurrence.is_empty() && !created.id.is_empty() {
		crate::calendar::series::note(&calendar_id, &created.id, vec![calendar_id.clone()]);
	}
	parse_habit(created, &calendar_id)
		.ok_or_else(|| "Google Calendar did not return the new habit".to_owned())
}

/// Deletes a habit master and with it every occurrence in its series.
pub fn delete_habit(
	access_token: &str,
	calendar_id: &str,
	event_id: &str,
) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(calendar_id),
		urlencoding::encode(event_id),
	);
	delete(&url, access_token, "Google Calendar habit")
}

/// The JSON body Google Calendar expects for a habit. `recurrence` is the raw
/// RFC 5545 array: `RRULE:`, `RDATE:` and `EXDATE:` lines.
pub fn habit_body(
	title: &str,
	notes: &str,
	start: DateTime<Local>,
	end: DateTime<Local>,
	recurrence: &[String],
	color_id: Option<&str>,
) -> serde_json::Value {
	let zone = iana_time_zone::get_timezone().ok();
	let time = |when: DateTime<Local>| {
		let mut value = serde_json::json!({
			"dateTime": when.with_timezone(&Local).to_rfc3339(),
		});
		if let Some(zone) = &zone {
			value["timeZone"] = serde_json::Value::String(zone.clone());
		}
		value
	};
	let mut body = serde_json::json!({
		"summary": title,
		"description": crate::calendar::event_description(notes),
		"start": time(start),
		"end": time(end),
		"extendedProperties": { "private": { "ttKind": "habit" } },
	});
	// Always send the array, even when it is empty: a PATCH that omits it
	// would leave an existing recurrence in place.
	body["recurrence"] = serde_json::Value::Array(
		recurrence
			.iter()
			.map(|line| serde_json::Value::String(line.clone()))
			.collect(),
	);
	colors::write(&mut body, color_id);
	body
}

fn parse_habit(entry: EventEntry, calendar_id: &str) -> Option<HabitEvent> {
	let start = parse_date_time(entry.start.as_ref()?.date_time.as_deref()?)?;
	let end = parse_date_time(entry.end.as_ref()?.date_time.as_deref()?)?;
	let notes = plain_text(&entry.description);
	let notes = notes.as_str();
	Some(HabitEvent {
		id: entry.id,
		calendar_id: calendar_id.to_owned(),
		title: if entry.summary.is_empty() {
			"(No title)".to_owned()
		} else {
			entry.summary
		},
		notes: notes.trim_end().to_owned(),
		start,
		end,
		habit_id: entry.extended_properties["private"][crate::habits::LINK_PROPERTY]
			.as_str()
			.map(str::to_owned),
		recurrence: entry.recurrence,
		color_id: entry.extended_properties["private"]["ttColor"]
			.as_str()
			.map(str::to_owned)
			.or(entry.color_id),
	})
}

/// Moves an event's start and end on Google's side.
///
/// Only the two times are sent, so the title, description and guests are left
/// exactly as they were. The times are written as UTC instants, which is what
/// the API expects for a timed event. Blocking: call it from
/// the app's `blocking::run`.
/// Patch only this occurrence; preserve all existing extended properties.
pub fn patch_habit_completed(access_token: &str, event: &Event) -> Result<(), GoogleError> {
	let url = format!(
		"{EVENTS}/{}/events/{}",
		urlencoding::encode(&event.calendar_id),
		urlencoding::encode(&event.id)
	);
	let current: serde_json::Value = get(&url, access_token)?;
	let mut properties = current["extendedProperties"].clone();
	if !properties.is_object() {
		properties = serde_json::json!({});
	}
	if !properties["private"].is_object() {
		properties["private"] = serde_json::json!({});
	}
	properties["private"]["ttCompleted"] = event.completed.to_string().into();
	properties["private"]["ttCompletedAt"] = event
		.details
		.habit_completed_at
		.map(|when| serde_json::Value::String(when.to_rfc3339()))
		.unwrap_or(serde_json::Value::Null);
	patch(
		&url,
		access_token,
		&serde_json::json!({"extendedProperties": properties}).to_string(),
		"Google Calendar",
	)
}

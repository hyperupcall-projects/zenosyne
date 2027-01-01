//! Calendars and events as Google sends them, and reading them into ours.

use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct CalendarList {
	#[serde(default)]
	pub(super) items: Vec<CalendarListEntry>,
	#[serde(default, rename = "nextPageToken")]
	pub(super) next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct CalendarListEntry {
	pub(super) id: String,
	#[serde(default)]
	pub(super) summary: String,
	#[serde(default, rename = "backgroundColor")]
	pub(super) background_color: Option<String>,
	#[serde(default, rename = "colorId")]
	pub(super) color_id: Option<String>,
	#[serde(default)]
	pub(super) selected: Option<bool>,
	#[serde(default)]
	pub(super) primary: Option<bool>,
	#[serde(default)]
	pub(super) description: String,
	/// `owner`, `writer`, `reader` or `freeBusyReader`.
	#[serde(default, rename = "accessRole")]
	pub(super) access_role: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct EventList {
	#[serde(default, rename = "defaultReminders")]
	pub(super) default_reminders: Vec<crate::calendar::event_options::Reminder>,
	#[serde(default)]
	pub(super) items: Vec<EventEntry>,
	#[serde(default, rename = "nextPageToken")]
	pub(super) next_page_token: Option<String>,
	/// On the last page of a full listing or of a list of changes: where the
	/// next incremental sync carries on from.
	#[serde(default, rename = "nextSyncToken")]
	pub(super) next_sync_token: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct EventEntry {
	#[serde(flatten)]
	pub(super) options: crate::calendar::event_options::EventOptions,
	#[serde(default)]
	pub(super) id: String,
	#[serde(default)]
	pub(super) summary: String,
	#[serde(default)]
	pub(super) description: String,
	#[serde(default)]
	pub(super) location: String,
	#[serde(default, rename = "htmlLink")]
	pub(super) html_link: String,
	#[serde(default, rename = "hangoutLink")]
	pub(super) hangout_link: String,
	#[serde(default)]
	pub(super) start: Option<EventTime>,
	#[serde(default)]
	pub(super) end: Option<EventTime>,
	#[serde(default, rename = "colorId")]
	pub(super) color_id: Option<String>,
	#[serde(default)]
	pub(super) status: Option<String>,
	#[serde(default)]
	pub(super) organizer: Option<Person>,
	#[serde(default)]
	pub(super) attendees: Vec<Person>,
	#[serde(default, rename = "conferenceData")]
	pub(super) conference: Option<Conference>,
	#[serde(default, rename = "guestsCanModify")]
	pub(super) guests_can_modify: Option<bool>,
	#[serde(default, rename = "guestsCanInviteOthers")]
	pub(super) guests_can_invite_others: Option<bool>,
	#[serde(default, rename = "guestsCanSeeOtherGuests")]
	pub(super) guests_can_see_other_guests: Option<bool>,
	#[serde(default, rename = "extendedProperties")]
	pub(super) extended_properties: serde_json::Value,
	#[serde(default)]
	pub(super) recurrence: Vec<String>,
	#[serde(default, rename = "recurringEventId")]
	pub(super) recurring_event_id: Option<String>,
	#[serde(default, rename = "originalStartTime")]
	pub(super) original_start_time: Option<EventTime>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct Person {
	#[serde(default)]
	pub(super) email: String,
	#[serde(default, rename = "displayName")]
	pub(super) display_name: String,
	#[serde(default, rename = "responseStatus")]
	pub(super) response_status: String,
	#[serde(default, rename = "self")]
	pub(super) own: bool,
	#[serde(default)]
	pub(super) resource: bool,
	#[serde(default)]
	pub(super) optional: bool,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct Conference {
	#[serde(default, rename = "entryPoints")]
	entry_points: Vec<EntryPoint>,
}

#[derive(Debug, Default, Deserialize)]
struct EntryPoint {
	#[serde(default, rename = "entryPointType")]
	kind: String,
	#[serde(default)]
	uri: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct EventTime {
	#[serde(default, rename = "dateTime")]
	pub(super) date_time: Option<String>,
	#[serde(default)]
	pub(super) date: Option<String>,
}

pub(super) fn editor_event(mut entry: EventEntry, original: &Event) -> Result<Event, String> {
	entry.options.default_reminders = original.details.options.default_reminders.clone();
	let calendar = Calendar {
		id: original.calendar_id.clone(),
		name: String::new(),
		color: original.color,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	};
	// The editor fetched this event by ID. The series can start on a
	// different day from the occurrence being edited.
	parse_event_in_range(entry, &calendar, NaiveDate::MIN, NaiveDate::MAX)
		.ok_or_else(|| "Could not read habit series".into())
}

pub(super) fn parse_event(entry: EventEntry, calendar: &Calendar, day: NaiveDate) -> Option<Event> {
	parse_event_in_range(entry, calendar, day, day)
}

pub(super) fn parse_event_in_range(
	entry: EventEntry,
	calendar: &Calendar,
	first: NaiveDate,
	last: NaiveDate,
) -> Option<Event> {
	let start = entry.start.as_ref()?;
	let end = entry.end.as_ref()?;

	let (start_dt, end_dt, all_day) =
		match (&start.date_time, &start.date, &end.date_time, &end.date) {
			(Some(start), _, Some(end), _) => {
				(parse_date_time(start)?, parse_date_time(end)?, false)
			}
			(_, Some(start), _, Some(end)) => {
				let start_date = NaiveDate::parse_from_str(start, "%Y-%m-%d").ok()?;
				let end_date = NaiveDate::parse_from_str(end, "%Y-%m-%d").ok()?;
				// Google's all-day end is exclusive. An event on `day` is kept if
				// it covers that date.
				if last < start_date || first >= end_date {
					return None;
				}
				(date_at(start_date, 0, 0), date_at(end_date, 0, 0), true)
			}
			_ => return None,
		};

	let color = entry
		.color_id
		.as_deref()
		.and_then(colors::resolve)
		.unwrap_or(calendar.color);
	let mut details = details_of(&entry);
	if entry.extended_properties["private"]["ttKind"].as_str() == Some("task") {
		details.task_data =
			Some(crate::calendar::calendar_tasks::read_data(&entry.extended_properties).ok()?);
		if let Some(data) = &mut details.task_data {
			data.metadata.color = details.color_id.clone();
			data.metadata.projects = details.projects.clone();
			data.metadata.labels = details.labels.clone();
		}
	}
	let completed = entry.extended_properties["private"]["ttCompleted"].as_str() == Some("true");

	Some(Event {
		all_day,
		color,
		completed,
		details,
		..Event::new(
			entry.id,
			calendar.id.clone(),
			if entry.summary.is_empty() {
				"(No title)".to_owned()
			} else {
				entry.summary
			},
			start_dt,
			end_dt,
		)
	})
}

pub(super) fn parse_date_time(value: &str) -> Option<DateTime<Local>> {
	DateTime::parse_from_rfc3339(value)
		.map(|parsed| parsed.with_timezone(&Local))
		.ok()
		.or_else(|| {
			DateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f%z")
				.map(|parsed| parsed.with_timezone(&Local))
				.ok()
		})
}

/// A start or end Google gave as a time, or as a date (taken as midnight).
pub(super) fn event_time(time: &EventTime) -> Option<DateTime<Local>> {
	time.date_time
		.as_deref()
		.and_then(parse_date_time)
		.or_else(|| {
			time.date
				.as_deref()
				.and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
				.map(|date| date_at(date, 0, 0))
		})
}

pub(super) fn date_at(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Local> {
	crate::calendar::at_clock(date, hour, minute)
}

pub(super) fn details_of(entry: &EventEntry) -> crate::calendar::Details {
	let meeting = if !entry.hangout_link.is_empty() {
		entry.hangout_link.clone()
	} else {
		entry
			.conference
			.as_ref()
			.and_then(|conference| {
				conference
					.entry_points
					.iter()
					.find(|point| point.kind == "video" && !point.uri.is_empty())
					.or_else(|| {
						conference
							.entry_points
							.iter()
							.find(|point| !point.uri.is_empty())
					})
					.map(|point| point.uri.clone())
			})
			.unwrap_or_default()
	};

	crate::calendar::Details {
		hidden: false,
		sleep: crate::calendar::sleep::Record::from_properties(&entry.extended_properties),
		options: {
			let mut options = entry.options.clone();
			options.notification_settings = entry.extended_properties["private"]
				[crate::calendar::event_options::NOTIFICATIONS_PROPERTY]
				.as_str()
				.and_then(|value| serde_json::from_str(value).ok());
			options.block_streams = entry.extended_properties["private"]
				[crate::timeblocking::planner::PROPERTY]
				.as_str()
				.and_then(|value| serde_json::from_str(value).ok())
				.unwrap_or_default();
			options
		},
		task_updated_at: None,
		projects: crate::calendar::projects::read(&entry.extended_properties),
		task_data: None,
		sending: false,
		unsynced: false,
		location: entry.location.trim().to_owned(),
		description: plain_text(&entry.description),
		status: match entry.status.as_deref() {
			Some("confirmed") => "Confirmed".to_owned(),
			Some("tentative") => "Tentative".to_owned(),
			Some("cancelled") => "Cancelled".to_owned(),
			Some(other) if !other.is_empty() => other.to_owned(),
			_ => String::new(),
		},
		link: entry.html_link.clone(),
		meeting,
		organizer: person_label(entry.organizer.as_ref(), false),
		organizer_email: entry
			.organizer
			.as_ref()
			.map(|person| person.email.clone())
			.unwrap_or_default(),
		attendees: entry
			.attendees
			.iter()
			.map(|person| person_label(Some(person), true))
			.filter(|label| !label.is_empty())
			.collect(),
		attendance: attendance_of(entry),
		labels: entry.extended_properties["private"]["ttLabels"]
			.as_str()
			.and_then(|value| serde_json::from_str(value).ok())
			.unwrap_or_default(),
		habit_completed_at: entry.extended_properties["private"]["ttCompletedAt"]
			.as_str()
			.and_then(parse_date_time),
		habit: entry.extended_properties["private"]["ttKind"].as_str() == Some("habit"),
		habit_id: entry.extended_properties["private"][crate::habits::LINK_PROPERTY]
			.as_str()
			.map(str::to_owned),
		habit_override: entry.extended_properties["private"]
			[crate::habits::OCCURRENCE_LINK_PROPERTY]
			.as_str()
			.map(str::to_owned),
		all_day_pair: entry.extended_properties["private"][crate::calendar::all_day::PROPERTY]
			.as_str()
			.map(str::to_owned),
		recurring_event_id: entry.recurring_event_id.clone(),
		original_start: entry.original_start_time.as_ref().and_then(event_time),
		recurrence: entry.recurrence.clone(),
		split_from: split_from(&entry.extended_properties),
		color_id: entry.extended_properties["private"]["ttColor"]
			.as_str()
			.map(str::to_owned)
			.or_else(|| entry.color_id.clone()),
	}
}

pub(super) fn split_from(properties: &serde_json::Value) -> Vec<String> {
	properties["private"][SPLIT_FROM]
		.as_str()
		.and_then(|value| serde_json::from_str(value).ok())
		.unwrap_or_default()
}

pub(super) fn attendance_of(entry: &EventEntry) -> crate::calendar::meeting::Attendance {
	use crate::calendar::meeting::{Attendance, Guest, Permissions, Response};
	let defaults = Permissions::default();
	Attendance {
		guests: entry
			.attendees
			.iter()
			.filter(|person| !person.resource && !person.email.is_empty())
			.map(|person| Guest {
				email: person.email.clone(),
				name: person.display_name.clone(),
				response: Response::parse(&person.response_status),
				optional: person.optional,
			})
			.collect(),
		permissions: Permissions {
			modify: entry.guests_can_modify.unwrap_or(defaults.modify),
			invite_others: entry
				.guests_can_invite_others
				.unwrap_or(defaults.invite_others),
			see_guests: entry
				.guests_can_see_other_guests
				.unwrap_or(defaults.see_guests),
		},
		organizer: entry.organizer.as_ref().is_some_and(|person| person.own),
		own_email: entry
			.attendees
			.iter()
			.find(|person| person.own && !person.email.is_empty())
			.map(|person| person.email.clone()),
	}
}

fn person_label(person: Option<&Person>, with_response: bool) -> String {
	let Some(person) = person else {
		return String::new();
	};
	let name = if !person.display_name.is_empty() {
		person.display_name.clone()
	} else {
		person.email.clone()
	};
	if name.is_empty() {
		return String::new();
	}
	if !with_response {
		return name;
	}
	let response = match person.response_status.as_str() {
		"accepted" => "accepted",
		"declined" => "declined",
		"tentative" => "tentative",
		"needsAction" => "no reply",
		_ => "",
	};
	if response.is_empty() {
		name
	} else {
		format!("{name} ({response})")
	}
}

/// Google descriptions are plain text or a small amount of HTML.
/// Keep anchor destinations as text so the shared link renderer can open them.
pub(super) fn plain_text(value: &str) -> String {
	let mut text = String::with_capacity(value.len());
	let mut rest = value;
	let mut anchor: Option<(String, usize)> = None;
	while let Some(start) = rest.find('<') {
		text.push_str(&rest[..start]);
		let Some(end) = rest[start..].find('>').map(|end| start + end) else {
			text.push_str(&rest[start..]);
			rest = "";
			break;
		};
		let tag = rest[start + 1..end].trim();
		let name = tag.split_whitespace().next().unwrap_or("");
		if name.eq_ignore_ascii_case("a") {
			anchor = html_href(&tag[name.len()..]).map(|url| (url, text.len()));
		} else if name.eq_ignore_ascii_case("/a") {
			if let Some((url, label_start)) = anchor.take() {
				let url = decode_entities(&url);
				if decode_entities(text[label_start..].trim()) != url {
					text.push_str(" (");
					text.push_str(&url);
					text.push(')');
				}
			}
		} else if ["br", "br/", "/p", "/div", "/li"]
			.iter()
			.any(|name| tag.eq_ignore_ascii_case(name))
		{
			text.push('\n');
		} else if tag.starts_with("https://") || tag.starts_with("http://") {
			text.push('<');
			text.push_str(tag);
			text.push('>');
		}
		rest = &rest[end + 1..];
	}
	text.push_str(rest);
	decode_entities(&text).trim().to_owned()
}

/// Read quoted or unquoted HTML attributes without confusing data-href or
/// another attribute's value with the actual destination.
fn html_href(mut attributes: &str) -> Option<String> {
	while !attributes.trim_start().is_empty() {
		attributes = attributes.trim_start();
		let end = attributes
			.find(|ch: char| ch.is_whitespace() || ch == '=')
			.unwrap_or(attributes.len());
		let name = &attributes[..end];
		attributes = attributes[end..].trim_start();
		if !attributes.starts_with('=') {
			continue;
		}
		attributes = attributes[1..].trim_start();
		let (value, rest) = if let Some(quote) = attributes
			.chars()
			.next()
			.filter(|ch| *ch == '\'' || *ch == '"')
		{
			let tail = &attributes[1..];
			let end = tail.find(quote).unwrap_or(tail.len());
			(&tail[..end], tail.get(end + 1..).unwrap_or(""))
		} else {
			let end = attributes
				.find(char::is_whitespace)
				.unwrap_or(attributes.len());
			(&attributes[..end], &attributes[end..])
		};
		if name.eq_ignore_ascii_case("href") {
			return Some(value.to_owned());
		}
		attributes = rest;
	}
	None
}

fn decode_entities(text: &str) -> String {
	text.replace("&nbsp;", " ")
		.replace("&lt;", "<")
		.replace("&gt;", ">")
		.replace("&#39;", "'")
		.replace("&quot;", "\"")
		.replace("&amp;", "&")
}

/// Parse a newly written sleep event using the ordinary Google event parser.
pub(in crate::calendar) fn parse_sleep(
	value: serde_json::Value,
	calendar_id: &str,
) -> Result<Event, String> {
	let entry: EventEntry = serde_json::from_value(value).map_err(|e| e.to_string())?;
	let calendar = Calendar {
		id: calendar_id.to_owned(),
		name: "Zenosyne".into(),
		color: crate::calendar::sleep::COLOR,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	};
	// Use the event's own interval: a sleep write need not overlap today's window.
	let day = entry
		.start
		.as_ref()
		.and_then(|start| start.date_time.as_deref())
		.and_then(parse_date_time)
		.map(|dt| dt.date_naive())
		.ok_or("Sleep event has no start time")?;
	parse_event(entry, &calendar, day).ok_or_else(|| "Invalid sleep event".into())
}

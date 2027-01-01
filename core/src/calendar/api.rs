//! Google Calendar HTTP calls.
//!
//! All of this is blocking on purpose: it runs on a worker thread via
//! the app's `blocking::run` so a slow API never stalls a frame.

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use iced_core::Color;
use serde::Deserialize;

use super::colors;
use super::google::{self, GoogleError, Kind};
use super::{Calendar, Event, Snapshot};
use crate::config::CalendarSettings;
use crate::hex;

pub mod block_sync;
mod entries;
mod events;
mod habits;
mod http;
pub mod incremental;
mod tasks;

pub(super) use entries::*;
pub use events::*;
pub use habits::*;
pub use http::*;
pub use tasks::*;

pub use incremental::fetch_range;

/// Stands in for Google in tests: answers a request's method, URL and JSON
/// body with the response body, or with an HTTP status and message.
#[cfg(test)]
pub(crate) type Transport =
	Box<dyn FnMut(&str, &str, Option<&str>) -> Result<String, (u16, String)>>;

#[cfg(test)]
thread_local! {
	static TRANSPORT: std::cell::RefCell<Option<Transport>> = const { std::cell::RefCell::new(None) };
}

/// Runs `body` with this thread's Google Calendar calls answered by
/// `transport` instead of Google.
#[cfg(test)]
pub(crate) fn with_transport<T>(transport: Transport, body: impl FnOnce() -> T) -> T {
	TRANSPORT.with(|slot| *slot.borrow_mut() = Some(transport));
	let result = body();
	TRANSPORT.with(|slot| *slot.borrow_mut() = None);
	result
}

/// The test stand-in's answer, when one is installed on this thread.
#[cfg(test)]
pub(crate) fn faked(
	method: &str,
	url: &str,
	body: Option<&str>,
) -> Option<Result<String, (u16, String)>> {
	TRANSPORT.with(|slot| {
		slot.borrow_mut()
			.as_mut()
			.map(|transport| transport(method, url, body))
	})
}

#[cfg(test)]
fn faked_google(
	method: &str,
	url: &str,
	body: Option<&str>,
) -> Option<Result<String, GoogleError>> {
	faked(method, url, body).map(|answer| {
		answer
			.map_err(|(status, detail)| GoogleError::from_status("Google Calendar", status, detail))
	})
}

const CALENDAR_LIST: &str = "https://www.googleapis.com/calendar/v3/users/me/calendarList";
pub const EVENTS: &str = "https://www.googleapis.com/calendar/v3/calendars";

/// Sends a request whose method is only known at run time, such as `"PATCH"`.
///
/// A `body` of `()` sends none; `""` sends an empty one with `Content-Length: 0`.
pub fn run(
	method: &str,
	url: &str,
	headers: &[(&str, &str)],
	body: impl ureq::AsSendBody,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
	let mut request = ureq::http::Request::builder().method(method).uri(url);
	for &(name, value) in headers {
		request = request.header(name, value);
	}
	agent().run(request.body(body)?)
}

/// Pulls every calendar and the events of `day` into a [`Snapshot`].
///
/// The window is anchored to the boundary rather than to midnight, so a day
/// that ends at 3am still includes the small hours of the next morning.
pub fn fetch_day(
	access_token: &str,
	day: NaiveDate,
	day_end_hour: u32,
	app_calendar: Option<&str>,
) -> Result<Snapshot, String> {
	fetch_range(access_token, day, day, day, day_end_hour, app_calendar)
}

/// The days a fetch was for, and when it began.
struct Range {
	day: NaiveDate,
	first: NaiveDate,
	last: NaiveDate,
	day_end_hour: u32,
	fetched_at: DateTime<Local>,
}

/// What a fetch does with Google's answer: adds the tasks, lays the local
/// edits over the result, records what Google now holds, and sorts it into a
/// [`Snapshot`].
fn finish(
	access_token: &str,
	mut calendars: Vec<Calendar>,
	mut events: Vec<Event>,
	task_result: Result<FetchedTasks, GoogleError>,
	account_warning: Option<String>,
	range: Range,
) -> Result<Snapshot, String> {
	let Range {
		day,
		first,
		last,
		day_end_hour,
		fetched_at: fetch_started,
	} = range;
	let tasks_loaded = task_result.is_ok();
	let (task_calendars, task_events, notice) = match task_result {
		Ok(tasks) => tasks,
		Err(error) => (Vec::new(), Vec::new(), Some(tasks_notice(&error))),
	};
	// The account first: it explains everything else that goes wrong.
	let notice = match (account_warning, notice) {
		(Some(warning), Some(notice)) => Some(format!("{warning}\n{notice}")),
		(warning, notice) => warning.or(notice),
	};
	events.extend(task_events);
	let path = crate::task_db::path().ok_or("Cannot locate database")?;
	reconcile_task_metadata(&path, &mut events, |event, data| {
		super::task_metadata::save(access_token, event, data)
	})?;
	super::operations::observe_range(
		&path,
		&events,
		first,
		last,
		fetch_started,
		day_end_hour,
		tasks_loaded,
	)?;
	super::repository::save_tasks(&path, &events, tasks_loaded)?;
	calendars.extend(task_calendars);
	let mut database = crate::task_db::Database::open(&path)?;
	let tx = database
		.connection()
		.transaction()
		.map_err(|e| e.to_string())?;
	if !tasks_loaded && let Some(previous) = super::repository::state(&tx)? {
		calendars.extend(
			previous
				.calendars
				.into_iter()
				.filter(Calendar::is_task_list),
		);
	}
	super::repository::save_state(
		&tx,
		&super::repository::SyncState {
			calendars,
			fetched_at: fetch_started,
			notice,
		},
	)?;
	tx.commit().map_err(|e| e.to_string())?;
	super::operations::request_reconcile();
	super::operations::send_unsent();
	let dates: Vec<_> = first.iter_days().take_while(|date| *date <= last).collect();
	let mut snapshot = super::repository::read(&path, &dates, day_end_hour)?.snapshot;
	snapshot.day = day;
	Ok(snapshot)
}

/// Publish changes from the remote merge while events still carry Google IDs.
/// The overlay substitutes stable local UI IDs and pending edits; neither may
/// be sent directly to Google by this reconciliation pass.
fn reconcile_task_metadata(
	path: &std::path::Path,
	events: &mut [Event],
	mut publish: impl FnMut(&Event, &crate::task_db::TaskData) -> Result<(), String>,
) -> Result<(), String> {
	let mut database = crate::task_db::Database::open(path)?;
	for event in events.iter().filter(|event| event.is_task()) {
		// A concurrent Calendar response must not publish its older membership
		// over an edit still on its way to Google.
		if database.pending_task_data(event)?.is_some() {
			continue;
		}
		if let Some(data) = &event.details.task_data
			&& database.lookup(event)?.as_ref() != Some(data)
		{
			if !event.is_calendar_task() {
				publish(event, data)?;
			}
			database.save_desired(event, data)?;
		}
	}
	Ok(())
}

/// The id of the app's Zenosyne calendar: the remembered id while it still
/// exists, otherwise the calendar by that name, otherwise a freshly created
/// one. Creation is best-effort so a read-only token still syncs; the calendar
/// is then made on the first scheduling operation instead.
fn resolve_app_calendar(
	access_token: &str,
	calendars: &mut Vec<Calendar>,
	known: Option<&str>,
) -> Option<String> {
	if let Some(id) = known
		&& calendars.iter().any(|calendar| calendar.id == id)
	{
		return Some(id.to_owned());
	}
	if let Some(calendar) = calendars.iter().find(|calendar| {
		!calendar.is_task_list() && CalendarSettings::is_app_calendar_name(&calendar.name)
	}) {
		return Some(calendar.id.clone());
	}
	match super::scheduled::app_calendar(access_token) {
		Ok(id) => {
			calendars.push(Calendar {
				id: id.clone(),
				name: CalendarSettings::APP_CALENDAR_NAME.to_owned(),
				color: colors::TIME_BLOCK,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			});
			Some(id)
		}
		Err(error) => {
			log::warn!("could not create the Zenosyne calendar: {error}");
			None
		}
	}
}

fn fetch_calendars(access_token: &str) -> Result<Vec<Calendar>, String> {
	let mut list: CalendarList = get(CALENDAR_LIST, access_token)?;
	while let Some(token) = list.next_page_token.take() {
		let next: CalendarList = get(
			&format!("{CALENDAR_LIST}?pageToken={}", urlencoding::encode(&token)),
			access_token,
		)?;
		list.items.extend(next.items);
		list.next_page_token = next.next_page_token;
	}

	let mut calendars: Vec<Calendar> = list
		.items
		.into_iter()
		.map(|entry| {
			let color = entry
				.background_color
				.as_deref()
				.and_then(|value| hex::parse(value).ok())
				.or_else(|| entry.color_id.as_deref().and_then(colors::calendar))
				.unwrap_or(colors::DEFAULT_EVENT);

			Calendar {
				id: entry.id,
				name: if entry.summary.is_empty() {
					"Untitled".to_owned()
				} else {
					entry.summary
				},
				color,
				primary: entry.primary.unwrap_or(false),
				selected_by_google: entry.selected.unwrap_or(true),
				description: entry.description,
				owned: entry.access_role == "owner",
			}
		})
		.collect();

	calendars.sort_by(|left, right| {
		right
			.primary
			.cmp(&left.primary)
			.then(left.name.cmp(&right.name))
	});
	Ok(calendars)
}

/// Renames the calendar `calendar_id` and sets its description. Google lets
/// only the calendar's owner. Blocking: call it from `blocking::run`.
pub fn patch_calendar(
	access_token: &str,
	calendar_id: &str,
	name: &str,
	description: &str,
) -> Result<(), GoogleError> {
	let url = format!("{EVENTS}/{}", urlencoding::encode(calendar_id));
	let body = serde_json::json!({ "summary": name, "description": description });
	patch(&url, access_token, &body.to_string(), "Google Calendar")
}

/// Every occurrence of the series `series_id` on `calendar` between the
/// starts of `first` and the end of `last`, as Google now has it. A series
/// that no longer exists has no occurrences. Blocking: run it off the UI
/// thread.
pub fn fetch_series_instances(
	access_token: &str,
	calendar: &Calendar,
	series_id: &str,
	first: NaiveDate,
	last: NaiveDate,
	day_end_hour: u32,
) -> Result<Vec<Event>, GoogleError> {
	let (time_min, _) = day_bounds(first, day_end_hour);
	let (_, time_max) = day_bounds(last, day_end_hour);
	let mut page_token: Option<String> = None;
	let mut events = Vec::new();
	loop {
		let mut url = format!(
			"{EVENTS}/{}/events/{}/instances?maxResults=2500&timeMin={}&timeMax={}",
			urlencoding::encode(&calendar.id),
			urlencoding::encode(series_id),
			urlencoding::encode(&time_min),
			urlencoding::encode(&time_max),
		);
		if let Some(token) = &page_token {
			url.push_str("&pageToken=");
			url.push_str(&urlencoding::encode(token));
		}
		let list: EventList = match get(&url, access_token) {
			Ok(list) => list,
			// Deleted outright: nothing of the series is left to show.
			Err(error) if matches!(error.status, Some(404 | 410)) => return Ok(Vec::new()),
			Err(error) => return Err(error),
		};
		for mut entry in list.items {
			entry.options.default_reminders = list.default_reminders.clone();
			if entry.status.as_deref() == Some("cancelled") {
				continue;
			}
			if let Some(event) = parse_event_in_range(entry, calendar, first, last) {
				events.push(event);
			}
		}
		match list.next_page_token {
			Some(next) => page_token = Some(next),
			None => break,
		}
	}
	Ok(events)
}

pub const TASK_LISTS: &str = "https://tasks.googleapis.com/tasks/v1/users/@me/lists";
pub const TASKS: &str = "https://tasks.googleapis.com/tasks/v1/lists";

/// How far ahead the inbox looks for invitations to answer.
const INVITATION_DAYS: i64 = 180;

/// Private property naming the series a split series continues.
const SPLIT_FROM: &str = "ttSplitFrom";

fn day_bounds(day: NaiveDate, day_end_hour: u32) -> (String, String) {
	let hour = day_end_hour.min(CalendarSettings::MAX_DAY_END_HOUR);
	let start = date_at(day, hour, 0);
	let end = date_at(day.succ_opt().unwrap_or(day), hour, 0);
	(
		start.with_timezone(&Utc).to_rfc3339(),
		end.with_timezone(&Utc).to_rfc3339(),
	)
}

#[cfg(test)]
mod tests {
	#[test]
	fn inserting_an_event_checks_the_google_response() {
		use super::*;
		let event = super::super::sample_snapshot().events.remove(0);
		for all_day in [false, true] {
			for response in [
				Err((400, "Required".to_owned())),
				Ok("{}".to_owned()),
				Ok(r#"{"id":"new00","htmlLink":"https://calendar.google.com/event"}"#.to_owned()),
			] {
				let reply = response.clone();
				let result = with_transport(
					Box::new(move |method, url, body| {
						assert_eq!(method, "POST");
						assert!(url.contains("/calendars/chosen/events"));
						let body: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
						let field = if all_day { "date" } else { "dateTime" };
						assert!(body["start"][field].is_string());
						assert!(body["end"][field].is_string());
						assert_eq!(body["id"], "new00");
						reply.clone()
					}),
					|| {
						insert_event(
							"token",
							Some("new00"),
							"chosen",
							&event.title,
							"",
							None,
							event.start,
							event.end,
							&[],
							&[],
							&[],
							all_day,
							None,
							None,
							Some(&event.details.options),
							None,
						)
					},
				);
				match response {
					Err(_) => assert_eq!(result.unwrap_err().status, Some(400)),
					Ok(json) if json == "{}" => {
						assert!(result.unwrap_err().detail.contains("did not return"))
					}
					Ok(_) => {
						let inserted = result.unwrap();
						assert_eq!(inserted.id, "new00");
						assert_eq!(inserted.link, "https://calendar.google.com/event");
					}
				}
			}
		}
	}

	#[test]
	fn time_edits_only_write_times() {
		use super::*;
		let event = super::super::sample_snapshot().events.remove(0);
		let start = event.start + chrono::Duration::minutes(20);
		let end = event.end + chrono::Duration::minutes(50);
		with_transport(
			Box::new(move |method, _, body| {
				assert_eq!(method, "PATCH");
				let body: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
				assert_eq!(body.as_object().unwrap().len(), 2);
				assert_eq!(json_event_start(&body["start"]).unwrap(), start);
				assert_eq!(json_event_start(&body["end"]).unwrap(), end);
				Ok("{}".into())
			}),
			|| patch_event_time("token", "app", &event.id, start, end, false).unwrap(),
		);
	}

	#[test]
	fn scoped_time_edits_preserve_unedited_metadata_and_explicit_edits_still_apply() {
		use super::super::{EditDraft, SaveScope, at_clock};
		use super::*;
		use serde_json::json;
		use std::sync::{Arc, Mutex};
		let day = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
		let mut original = super::super::sample_snapshot().events.remove(0);
		original.id = "instance".into();
		original.calendar_id = "app".into();
		original.all_day = false;
		original.start = at_clock(day, 9, 0);
		original.end = at_clock(day, 10, 0);
		original.details = Default::default();
		original.details.recurring_event_id = Some("series".into());
		original.details.description = "Only this occurrence's description".into();
		original.details.projects = vec![7];
		original.details.labels = vec!["occurrence".into()];
		for scope in [
			SaveScope::Current,
			SaveScope::All,
			SaveScope::CurrentAndFuture,
		] {
			for edit_metadata in [false, true] {
				let mut draft = EditDraft::from_event(&original);
				draft.start += chrono::Duration::minutes(30);
				draft.end += chrono::Duration::hours(1);
				if edit_metadata {
					draft.description.clear();
					draft.projects.ids.clear();
					draft.labels.clear();
					draft.options.visibility = super::super::event_options::Visibility::Private;
				}
				let writes = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
				let capture = writes.clone();
				let instance_start = original.start.to_rfc3339();
				with_transport(
					Box::new(move |method, url, body| {
						match method {
						"GET" if url.contains("/events/instance") => Ok(json!({
							"recurringEventId":"series", "originalStartTime":{"dateTime":instance_start},
							"description":"Newer remote description"
						}).to_string()),
						"GET" => Ok(json!({
							"start":{"dateTime":at_clock(day.pred_opt().unwrap(),9,0).to_rfc3339()},
							"recurrence":["RRULE:FREQ=DAILY"],
							"description":"Series description", "summary":"Series title", "location":"Office",
							"reminders":{"useDefault":false,"overrides":[{"method":"popup","minutes":15}]},
							"visibility":"public", "transparency":"transparent",
							"extendedProperties":{"private":{"ttProjects":"[3]","ttLabels":"[\"series\"]","other":"keep"},"shared":{"integration":"keep"}}
						}).to_string()),
						"PATCH" | "POST" => {
							let body: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
							capture.lock().unwrap().push(body);
							Ok(json!({"id":"replacement"}).to_string())
						},
						_ => panic!("Unexpected {method} {url}"),
					}
					}),
					|| {
						save_event_scope(
							"token",
							&original,
							&draft,
							scope,
							&draft.description,
							None,
						)
						.unwrap()
					},
				);
				let writes = writes.lock().unwrap();
				let body = &writes[0];
				if scope == SaveScope::CurrentAndFuture {
					assert_eq!(body["location"], "Office");
					assert_eq!(body["summary"], "Series title");
					assert_eq!(body["reminders"]["overrides"][0]["minutes"], 15);
				} else {
					for key in ["summary", "reminders", "transparency", "location"] {
						assert!(body.get(key).is_none(), "{scope:?}: {key}: {body}");
					}
				}
				if edit_metadata {
					assert_eq!(body["description"], "");
					assert_eq!(body["extendedProperties"]["private"]["ttProjects"], "[]");
					assert_eq!(body["extendedProperties"]["private"]["ttLabels"], "[]");
					assert_eq!(body["visibility"], "private");
				} else if scope == SaveScope::CurrentAndFuture {
					assert_eq!(body["description"], "Series description");
					assert_eq!(body["visibility"], "public");
				} else {
					assert!(body.get("description").is_none(), "{scope:?}: {body}");
					assert!(body.get("visibility").is_none());
				}
				if scope != SaveScope::Current {
					let properties = &body["extendedProperties"];
					assert_eq!(properties["private"]["other"], "keep");
					assert_eq!(properties["shared"]["integration"], "keep");
					if !edit_metadata {
						assert_eq!(properties["private"]["ttProjects"], "[3]");
						assert_eq!(properties["private"]["ttLabels"], "[\"series\"]");
					}
				}
			}
		}
	}

	#[test]
	fn a_picked_place_and_habit_follow_the_save_scope() {
		use super::super::{EditDraft, PlacePick, SaveScope, at_clock};
		use super::*;
		use crate::habits::{LINK_PROPERTY, OCCURRENCE_LINK_PROPERTY};
		use serde_json::json;
		use std::sync::{Arc, Mutex};
		let day = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
		let mut original = super::super::sample_snapshot().events.remove(0);
		original.id = "instance".into();
		original.calendar_id = "app".into();
		original.all_day = false;
		original.start = at_clock(day, 9, 0);
		original.end = at_clock(day, 10, 0);
		original.details = Default::default();
		original.details.habit = true;
		original.details.recurring_event_id = Some("series".into());
		for scope in [
			SaveScope::Current,
			SaveScope::CurrentAndFuture,
			SaveScope::All,
		] {
			for unlink in [false, true] {
				let mut draft = EditDraft::from_event(&original);
				draft.place = Some(PlacePick {
					id: Some(1),
					location: "Gym, 1 Main St".into(),
				});
				draft.habit_changed = true;
				draft.habit_id = (!unlink).then(|| "run".to_owned());
				let writes =
					Arc::new(Mutex::new(Vec::<(String, String, serde_json::Value)>::new()));
				let capture = writes.clone();
				let instance_start = original.start.to_rfc3339();
				with_transport(
					Box::new(move |method, url, body| match method {
						"GET" if url.contains("/events/instance") => Ok(json!({
							"recurringEventId": "series",
							"originalStartTime": {"dateTime": instance_start},
							"extendedProperties": {"private": {OCCURRENCE_LINK_PROPERTY: "read"}}
						})
						.to_string()),
						"GET" => Ok(json!({
							"start": {"dateTime": at_clock(day.pred_opt().unwrap(), 9, 0).to_rfc3339()},
							"recurrence": ["RRULE:FREQ=DAILY"],
							"location": "Office",
							"extendedProperties": {"private": {"ttKind": "habit", LINK_PROPERTY: "walk"}}
						})
						.to_string()),
						"PATCH" | "POST" => {
							let body = serde_json::from_str(body.unwrap()).unwrap();
							capture
								.lock()
								.unwrap()
								.push((method.to_owned(), url.to_owned(), body));
							Ok(json!({"id": "replacement"}).to_string())
						}
						_ => panic!("Unexpected {method} {url}"),
					}),
					|| {
						save_event_scope("token", &original, &draft, scope, "", None).unwrap();
					},
				);
				let writes = writes.lock().unwrap();
				let (method, url, body) = &writes[0];
				let private = &body["extendedProperties"]["private"];
				assert_eq!(body["location"], "Gym, 1 Main St", "{scope:?}");
				let habit = if unlink { json!(null) } else { json!("run") };
				match scope {
					// Only this occurrence counts towards the habit picked.
					SaveScope::Current => {
						assert_eq!(method, "PATCH");
						assert!(url.contains("/events/instance"), "{url}");
						let own = if unlink { "" } else { "run" };
						assert_eq!(private[OCCURRENCE_LINK_PROPERTY], own);
						assert!(private.get(LINK_PROPERTY).is_none(), "{body}");
						assert_eq!(writes.len(), 1);
					}
					// The new series starts out with them; the old one ends.
					SaveScope::CurrentAndFuture => {
						assert_eq!(method, "POST");
						assert_eq!(private["ttKind"], "habit");
						assert!(private.get(OCCURRENCE_LINK_PROPERTY).is_none());
						if unlink {
							assert!(private.get(LINK_PROPERTY).is_none(), "{body}");
						} else {
							assert_eq!(private[LINK_PROPERTY], habit);
						}
					}
					// The whole series, and this occurrence's own choice goes.
					SaveScope::All => {
						assert_eq!(method, "PATCH");
						assert!(url.contains("/events/series"), "{url}");
						assert_eq!(private[LINK_PROPERTY], habit);
						let (_, cleared, body) = &writes[1];
						assert!(cleared.contains("/events/instance"), "{cleared}");
						assert_eq!(
							body["extendedProperties"]["private"][OCCURRENCE_LINK_PROPERTY],
							json!(null)
						);
					}
				}
			}
		}
	}

	/// `calendar::save_event_scope` sends nothing for a draft that does not
	/// change the event: on a series, "this and following" would split it.
	#[test]
	fn a_draft_that_only_connects_notes_changes_nothing_on_google() {
		use super::super::{EditDraft, PlacePick};
		let original = super::super::sample_snapshot().events.remove(0);
		let mut draft = EditDraft::from_event(&original);
		draft.stage_note("note", true);
		assert!(!draft.changes(&original));
		let mut changed = draft.clone();
		changed.place = Some(PlacePick {
			id: None,
			location: String::new(),
		});
		assert!(changed.changes(&original));
		let mut changed = draft.clone();
		changed.habit_changed = true;
		assert!(changed.changes(&original));
		let mut changed = draft.clone();
		changed.title.push('!');
		assert!(changed.changes(&original));
	}

	#[test]
	fn empty_event_pages_remain_valid_after_color_resolution() {
		// Google omits items when a calendar has no events or no changes.
		// Mutable JSON indexing used to insert items:null during color lookup.
		for page in [
			serde_json::json!({"kind":"calendar#events", "nextSyncToken":"next"}),
			serde_json::json!({"items":[], "nextSyncToken":"next"}),
		] {
			with_transport(Box::new(move |_, _, _| Ok(page.to_string())), || {
				let events: EventList = get(&format!("{EVENTS}/work/events"), "token").unwrap();
				assert!(events.items.is_empty());
				assert!(events.default_reminders.is_empty());
				assert_eq!(events.next_sync_token.as_deref(), Some("next"));
			});
		}
	}

	fn mapped_task() -> (tempfile::TempDir, std::path::PathBuf, super::Event) {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("zenosyne.sqlite3");
		let mut db = crate::task_db::Database::open(&path).unwrap();
		let mut event = super::super::sample_snapshot().events.remove(0);
		event.id = "task:google-id".into();
		event.calendar_id = "tasks:google-list".into();
		event.details = Default::default();
		let data = db.import(&event).unwrap();
		event.details.task_data = Some(data);
		db.connection().execute(
            "INSERT INTO google_id_map(local,remote,calendar) VALUES('local-id','google-id','tasks:google-list')",
            [],
        ).unwrap();
		(dir, path, event)
	}

	#[test]
	fn unchanged_remote_task_is_not_saved_under_its_local_ui_id() {
		let (_dir, path, task) = mapped_task();
		let mut events = vec![task];
		super::reconcile_task_metadata(&path, &mut events, |_, _| {
			panic!("unchanged remote metadata must not be published")
		})
		.unwrap();
		super::super::operations::overlay(&path, &mut events, None).unwrap();
		assert_eq!(events[0].id, "task:local-id");
		// The UI identity has no database alias; checking it after overlay was
		// what triggered a spurious save to an invalid Google task ID.
		assert!(
			crate::task_db::Database::open(&path)
				.unwrap()
				.lookup(&events[0])
				.unwrap()
				.is_none()
		);
	}

	#[test]
	fn remote_merge_is_saved_with_google_identity_before_pending_edits_are_overlaid() {
		let (_dir, path, mut task) = mapped_task();
		task.details.task_data.as_mut().unwrap().metadata.minutes = 45;
		let mut pending = task.clone();
		pending.id = "task:local-id".into();
		pending.details.task_data.as_mut().unwrap().metadata.minutes = 90;
		let mut db = crate::task_db::Database::open(&path).unwrap();
		db.connection()
			.execute(
				"INSERT INTO google_entities(calendar_id,event_id,event) VALUES(?1,?2,?3)",
				rusqlite::params![
					"tasks:google-list",
					"task:local-id",
					serde_json::to_string(&pending).unwrap()
				],
			)
			.unwrap();
		let mut events = vec![task.clone()];
		let mut sent = Vec::new();
		super::reconcile_task_metadata(&path, &mut events, |event, data| {
			sent.push((
				event.id.clone(),
				event.calendar_id.clone(),
				data.metadata.minutes,
			));
			Ok(())
		})
		.unwrap();
		assert_eq!(
			sent,
			[("task:google-id".into(), "tasks:google-list".into(), 45)]
		);
		assert_eq!(db.lookup(&task).unwrap(), task.details.task_data);
		super::super::operations::overlay(&path, &mut events, None).unwrap();
		assert_eq!(events[0], pending);
	}

	#[test]
	fn refresh_cannot_publish_stale_metadata_while_an_edit_is_sending() {
		let (_dir, path, mut remote) = mapped_task();
		let mut pending = remote.clone();
		pending.id = "task:local-id".into();
		pending.details.task_data.as_mut().unwrap().metadata.block = Some("app/new-block".into());
		let mut db = crate::task_db::Database::open(&path).unwrap();
		db.connection()
			.execute(
				"INSERT INTO google_entities(calendar_id,event_id,event) VALUES(?1,?2,?3)",
				rusqlite::params![
					"tasks:google-list",
					"task:local-id",
					serde_json::to_string(&pending).unwrap()
				],
			)
			.unwrap();
		db.connection()
			.execute(
				"UPDATE google_entities SET sending_since=?3 WHERE calendar_id=?1 AND event_id=?2",
				rusqlite::params![
					"tasks:google-list",
					"task:local-id",
					crate::clock::utc_now().to_rfc3339()
				],
			)
			.unwrap();
		remote.details.task_data.as_mut().unwrap().metadata.minutes = 45;
		let mut events = vec![remote];
		super::reconcile_task_metadata(&path, &mut events, |_, _| {
			panic!("pending edits must not be overwritten by reconciliation")
		})
		.unwrap();
		assert!(crate::timeblocking::metadata(&events[0]).block.is_none());
		super::super::operations::overlay(&path, &mut events, None).unwrap();
		assert_eq!(
			crate::timeblocking::metadata(&events[0]).block.as_deref(),
			Some("app/new-block")
		);
	}

	#[test]
	fn failed_remote_metadata_save_leaves_cache_and_identity_retryable() {
		let (_dir, path, mut task) = mapped_task();
		let db = crate::task_db::Database::open(&path).unwrap();
		let before = db.lookup(&task).unwrap();
		task.details.task_data.as_mut().unwrap().metadata.minutes = 45;
		let mut events = vec![task];
		assert_eq!(
			super::reconcile_task_metadata(&path, &mut events, |event, _| {
				assert_eq!(event.id, "task:google-id");
				Err("offline".into())
			}),
			Err("offline".into())
		);
		assert_eq!(events[0].id, "task:google-id");
		assert_eq!(db.lookup(&events[0]).unwrap(), before);
	}

	#[test]
	fn queued_event_edits_export_explicit_colors_and_preserve_untouched_colors() {
		let event = super::super::sample_snapshot().events.remove(0);
		for color in [None, Some("5")] {
			let body = event_patch_body(
				&event.title,
				"Notes",
				color,
				event.start,
				event.end,
				None,
				&[],
				false,
				&[],
				None,
			)
			.unwrap();
			assert_eq!(
				body.get("colorId").and_then(serde_json::Value::as_str),
				color
			);
		}
	}

	#[test]
	fn moving_an_event_names_both_calendars_encoded() {
		assert_eq!(
			super::move_event_url(
				"me@example.com",
				"abc",
				"team#x@group.calendar.google.com",
				None
			),
			format!(
				"{}/me%40example.com/events/abc/move?destination=team%23x%40group.calendar.google.com",
				super::EVENTS
			)
		);
		assert_eq!(
			super::move_event_url("me@example.com", "abc", "bob@example.com", Some("all")),
			format!(
				"{}/me%40example.com/events/abc/move?destination=bob%40example.com&sendUpdates=all",
				super::EVENTS
			)
		);
	}

	#[test]
	fn an_event_moved_to_another_calendar_gets_its_color_back() {
		let mut original = super::super::sample_snapshot().events.remove(0);
		original.calendar_id = "work".into();
		for color in [None, Some("#123456")] {
			let mut draft = super::super::EditDraft::from_event(&original);
			draft.calendar_id = "home".into();
			let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
			let recorded = calls.clone();
			super::with_transport(
				Box::new(move |method, url, body| {
					recorded.borrow_mut().push((
						method.to_owned(),
						url.to_owned(),
						body.unwrap_or_default().to_owned(),
					));
					let labels = serde_json::json!([
						{"id": "at-work", "backgroundColor": "#123456"}
					]);
					Ok(if url.contains("/events") {
						serde_json::json!({"id": "a", "eventLabelId": color.map(|_| "at-work")})
					} else if url.contains("/work") {
						serde_json::json!({"labelProperties": {"eventLabels": labels}})
					} else {
						serde_json::json!({"id": "home"})
					}
					.to_string())
				}),
				|| {
					super::save_event_scope(
						"token",
						&original,
						&draft,
						super::super::SaveScope::Current,
						&draft.description,
						None,
					)
					.unwrap();
				},
			);
			let calls = calls.borrow();
			let moved = calls
				.iter()
				.position(|(_, url, _)| url.contains("/move?"))
				.unwrap();
			let after = &calls[moved + 1..];
			if color.is_none() {
				assert!(after.is_empty(), "{after:?}");
				continue;
			}
			// The new calendar gets a label of that color, then the event does.
			let (method, url, body) = after.last().unwrap();
			assert_eq!(method, "PATCH");
			assert!(url.contains("/home/events/"), "{url}");
			let body: serde_json::Value = serde_json::from_str(body).unwrap();
			let (_, _, labels) = after.iter().find(|(method, ..)| method == "PUT").unwrap();
			let labels: serde_json::Value = serde_json::from_str(labels).unwrap();
			let label = &labels["labelProperties"]["eventLabels"][0];
			assert_eq!(label["backgroundColor"], "#123456");
			assert_eq!(body["eventLabelId"], label["id"]);
		}
	}

	#[test]
	fn changing_organizer_calls_google_events_move_api() {
		let mut original = super::super::sample_snapshot().events.remove(0);
		original.calendar_id = "alice@example.com".into();
		original.details.organizer = "Alice".into();
		original.details.organizer_email = "alice@example.com".into();
		original.details.attendance.organizer = true;
		let mut draft = super::super::EditDraft::from_event(&original);
		draft
			.meeting
			.update(super::super::meeting::Action::OrganizerSelect {
				email: "bob@example.com".into(),
				name: "Bob".into(),
			});
		let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, String)>::new()));
		let recorded = calls.clone();
		super::with_transport(
			Box::new(move |method, url, _body| {
				recorded
					.borrow_mut()
					.push((method.to_owned(), url.to_owned()));
				Ok(
					r#"{"id":"standup","htmlLink":"https://calendar.google.com/event?eid=1"}"#
						.into(),
				)
			}),
			|| {
				super::save_event_scope(
					"token",
					&original,
					&draft,
					super::super::SaveScope::Current,
					&draft.description,
					None,
				)
				.unwrap();
			},
		);
		let calls = calls.borrow();
		assert!(calls.iter().any(|(method, url)| {
			method == "POST"
				&& url.contains("/events/")
				&& url.contains("/move?destination=bob%40example.com&sendUpdates=all")
		}));
	}

	#[test]
	fn splitting_a_series_keeps_past_dates_and_the_remaining_count() {
		let boundary = DateTime::parse_from_rfc3339("2026-10-30T09:00:00-07:00")
			.unwrap()
			.with_timezone(&Local);
		let (past, future) =
			super::split_recurrence(&["RRULE:FREQ=DAILY;COUNT=10".into()], boundary, 4, false)
				.unwrap();
		assert_eq!(past, ["RRULE:FREQ=DAILY;UNTIL=20261030T155959Z"]);
		assert_eq!(future, ["RRULE:FREQ=DAILY;COUNT=6"]);
	}

	#[test]
	fn splitting_an_all_day_series_uses_a_date_until_and_preserves_the_end() {
		let boundary = super::json_event_start(&serde_json::json!({"date": "2026-10-30"})).unwrap();
		let lines = vec![
			"RRULE:FREQ=WEEKLY;UNTIL=20261231".into(),
			"EXDATE;VALUE=DATE:20261106".into(),
		];
		let (past, future) = super::split_recurrence(&lines, boundary, 0, true).unwrap();
		assert_eq!(past[0], "RRULE:FREQ=WEEKLY;UNTIL=20261029");
		assert_eq!(future, lines);
		assert_eq!(past[1], lines[1]);
	}

	#[test]
	fn unsupported_custom_splits_fail_before_writing() {
		let boundary = crate::clock::now();
		assert!(
			super::split_recurrence(&["RDATE:20261101T090000Z".into()], boundary, 0, false)
				.is_err()
		);
		assert!(
			super::split_recurrence(&["RRULE:FREQ=DAILY;COUNT=3".into()], boundary, 3, false)
				.is_err()
		);
	}

	use super::*;

	#[test]
	fn descriptions_keep_html_link_targets_and_line_breaks() {
		assert_eq!(
			plain_text(
				"<p>Join <a href=\"https://example.org/?a=1&amp;b=2\">the meeting</a></p><br>Bring notes"
			),
			"Join the meeting (https://example.org/?a=1&b=2)\n\nBring notes"
		);
		assert_eq!(
			plain_text("<A title='more info' HREF='https://example.org'>https://example.org</A>"),
			"https://example.org"
		);
		assert_eq!(
			plain_text("<a href=https://example.org>Visit</a>"),
			"Visit (https://example.org)"
		);
		assert_eq!(
			plain_text("See <https://example.org>"),
			"See <https://example.org>"
		);
	}

	#[test]
	fn all_day_events_use_exclusive_ends() {
		let calendar = Calendar {
			id: "primary".into(),
			name: "Personal".into(),
			color: colors::DEFAULT_EVENT,
			primary: true,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		};
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let entry = EventEntry {
			id: "1".into(),
			summary: "Holiday".into(),
			start: Some(EventTime {
				date_time: None,
				date: Some("2026-10-01".into()),
			}),
			end: Some(EventTime {
				date_time: None,
				date: Some("2026-10-02".into()),
			}),
			color_id: None,
			status: None,
			..EventEntry::default()
		};

		let event = parse_event(entry, &calendar, day).unwrap();
		assert!(event.all_day);
		assert_eq!(event.title, "Holiday");
	}

	#[test]
	fn a_linked_scheduled_task_keeps_its_kind_and_pair_through_google() {
		let sample = super::super::sample_snapshot();
		let calendar = &sample.calendars[0];
		let event = &sample.events[0];
		let day = event.start.date_naive();
		let data = crate::task_db::TaskData {
			id: 123,
			metadata: Default::default(),
		};
		let source = calendar.clone();
		super::with_transport(
			Box::new(move |method, _, body| {
				assert_eq!(method, "POST");
				let value: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
				let dated = super::parse_event(
					serde_json::from_value(value.clone()).unwrap(),
					&source,
					day,
				)
				.unwrap();
				assert!(dated.is_calendar_task());
				assert_eq!(dated.details.all_day_pair.as_deref(), Some("combined-key"));
				assert_eq!(dated.details.task_data.unwrap().id, 123);
				Ok(value.to_string())
			}),
			|| {
				super::insert_event(
					"token",
					Some("test00"),
					&calendar.id,
					&event.title,
					"",
					None,
					event.start,
					event.end,
					&[],
					&[],
					&[],
					false,
					Some("combined-key"),
					Some(&data),
					None,
					None,
				)
				.unwrap();
			},
		);
	}

	#[test]
	fn range_parser_keeps_all_day_events_anywhere_in_the_range() {
		let calendar = Calendar {
			id: "primary".into(),
			name: "Personal".into(),
			color: colors::DEFAULT_EVENT,
			primary: true,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		};
		let entry = || EventEntry {
			id: "holiday".into(),
			start: Some(EventTime {
				date_time: None,
				date: Some("2026-10-20".into()),
			}),
			end: Some(EventTime {
				date_time: None,
				date: Some("2026-10-22".into()),
			}),
			..EventEntry::default()
		};
		let day = |day| NaiveDate::from_ymd_opt(2026, 10, day).unwrap();
		assert!(parse_event_in_range(entry(), &calendar, day(14), day(22)).is_some());
		assert!(parse_event_in_range(entry(), &calendar, day(14), day(19)).is_none());
		assert!(parse_event_in_range(entry(), &calendar, day(22), day(25)).is_none());
	}

	#[test]
	fn the_editor_loads_an_all_day_series_that_started_before_the_clicked_occurrence() {
		use super::*;
		use crate::calendar::EditDraft;
		use serde_json::json;

		let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
		let mut occurrence = Event::new(
			"series_20261217",
			"work",
			"Stand Up (rescheduled)",
			date_at(day, 9, 0),
			date_at(day, 9, 30),
		);
		occurrence.details.recurring_event_id = Some("series".into());
		let master = with_transport(
			Box::new(|method, url, body| {
				assert_eq!(method, "GET");
				assert!(url.contains("/work/events/series?"));
				assert!(body.is_none());
				Ok(json!({
					"id": "series",
					"summary": "Stand Up",
					"start": { "date": "2026-12-10" },
					"end": { "date": "2026-12-11" },
					"recurrence": ["RRULE:FREQ=WEEKLY"]
				})
				.to_string())
			}),
			|| fetch_event("fake-token", &occurrence, "series"),
		)
		.unwrap();

		assert!(master.all_day);
		assert_eq!(master.start.date_naive(), day - chrono::Days::new(7));
		let draft = EditDraft::from_habit_occurrence(&occurrence, &master);
		assert_eq!(draft.series_id.as_deref(), Some("series"));
		assert_eq!(draft.rule.repeat, crate::recurrence::RepeatMode::Weekly);
		assert_eq!(draft.id, occurrence.id);
		assert_eq!(draft.title, occurrence.title);
		assert_eq!(draft.start, occurrence.start);
		assert_eq!(draft.end, occurrence.end);
	}

	#[test]
	fn cancelled_events_are_not_parsed_by_the_status_guard() {
		// parse_event itself does not look at status; its callers drop them.
		// This keeps the parser focused on times.
		let calendar = Calendar {
			id: "primary".into(),
			name: "Personal".into(),
			color: colors::DEFAULT_EVENT,
			primary: true,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		};
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let entry = EventEntry {
			id: "1".into(),
			summary: "Gone".into(),
			start: Some(EventTime {
				date_time: Some("2026-10-01T09:00:00-07:00".into()),
				date: None,
			}),
			end: Some(EventTime {
				date_time: Some("2026-10-01T10:00:00-07:00".into()),
				date: None,
			}),
			color_id: Some("11".into()),
			status: Some("cancelled".into()),
			..EventEntry::default()
		};

		let event = parse_event(entry, &calendar, day).unwrap();
		assert!(!event.all_day);
		assert_eq!(event.color, colors::event("11").unwrap());
	}

	#[test]
	fn event_options_keep_inherited_notifications_when_customizing() {
		use super::super::event_options::Action;
		let list: EventList = serde_json::from_value(serde_json::json!({
			"defaultReminders": [{"method":"popup", "minutes":30}, {"method":"email", "minutes":1440}],
			"items": [{"reminders":{"useDefault":true}}]
		}))
		.unwrap();
		let mut options = list.items.into_iter().next().unwrap().options;
		options.default_reminders = list.default_reminders;
		options.update(Action::Add);
		assert_eq!(options.reminders.overrides.len(), 3);
		let mut body = serde_json::json!({});
		options.write(&mut body).unwrap();
		assert_eq!(body["reminders"]["overrides"][0]["minutes"], 30);
		assert_eq!(body["reminders"]["useDefault"], false);
		assert!(body.get("default_reminders").is_none());
		let entry: EventEntry = serde_json::from_value(body).unwrap();
		let cached = serde_json::to_string(&details_of(&entry)).unwrap();
		let details: crate::calendar::Details = serde_json::from_str(&cached).unwrap();
		assert!(details.options.notifications().calendar);
		assert!(details.options.notifications().category);
		assert_eq!(details.options.additional_reminders().len(), 1);
		assert_eq!(details.options.additional_reminders()[0].minutes, 10);
	}

	#[test]
	fn event_options_survive_google_sync_cache_edit_and_patch() {
		use super::super::event_options::{Action, Availability, Visibility};
		let entry: EventEntry = serde_json::from_value(serde_json::json!({
			"reminders": {"useDefault": false, "overrides": [
				{"method": "popup", "minutes": 10},
				{"method": "email", "minutes": 1440}
			]},
			"transparency": "transparent", "visibility": "private"
		}))
		.unwrap();
		let cached = serde_json::to_string(&details_of(&entry)).unwrap();
		let mut event = super::super::sample_snapshot().events.remove(0);
		event.details = serde_json::from_str(&cached).unwrap();
		let mut draft = super::super::EditDraft::from_event(&event);
		assert_eq!(draft.options.transparency, Availability::Free);
		assert_eq!(draft.options.visibility, Visibility::Private);
		assert_eq!(draft.options.reminders.overrides.len(), 2);
		let body = event_patch_body(
			&draft.title,
			&draft.description,
			None,
			draft.start,
			draft.end,
			None,
			&[],
			false,
			&[],
			Some(&draft.options),
		)
		.unwrap();
		assert_eq!(body["reminders"]["overrides"][1]["minutes"], 1440);
		assert_eq!(body["reminders"]["overrides"][1]["method"], "email");
		assert_eq!(body["transparency"], "transparent");
		assert_eq!(body["visibility"], "private");
		draft.options.update(Action::Remove(1));
		draft.options.update(Action::Remove(0));
		let mut body = serde_json::json!({});
		draft.options.write(&mut body).unwrap();
		assert_eq!(
			body["reminders"],
			serde_json::json!({"useDefault": false, "overrides": []})
		);
		draft.options.update(Action::Defaults(true));
		draft
			.options
			.update(Action::Availability(Availability::Busy));
		draft
			.options
			.update(Action::Visibility(Visibility::Default));
		draft.options.write(&mut body).unwrap();
		assert_eq!(body["reminders"], serde_json::json!({"useDefault": true}));
		assert_eq!(body["transparency"], "opaque");
		assert_eq!(body["visibility"], "default");
		let old: super::super::Details = serde_json::from_str("{}").unwrap();
		assert!(old.options.reminders.use_default);
	}

	#[test]
	fn event_projects_survive_sync_cache_and_reopening_the_editor() {
		let entry: EventEntry = serde_json::from_value(serde_json::json!({
            "extendedProperties": { "private": { "ttProjects": "[7,3]", "ttKind": "habit", "ttLabels": "[\"work\",\"meeting\"]" } }
        }))
        .unwrap();
		let details = details_of(&entry);
		assert_eq!(details.projects, vec![3, 7]);
		assert!(details.habit);
		let cached = serde_json::to_string(&details).unwrap();
		let mut event = super::super::sample_snapshot().events.remove(0);
		event.details = serde_json::from_str(&cached).unwrap();
		let draft = super::super::EditDraft::from_event(&event);
		assert_eq!(draft.projects.ids, vec![3, 7]);
		assert_eq!(draft.labels, ["work", "meeting"]);
		let old: super::super::Details = serde_json::from_str("{}").unwrap();
		assert!(old.projects.is_empty());
	}

	#[test]
	fn event_details_keep_the_fields_worth_reading() {
		let calendar = Calendar {
			id: "primary".into(),
			name: "Personal".into(),
			color: colors::DEFAULT_EVENT,
			primary: true,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		};
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let entry = EventEntry {
			id: "1".into(),
			summary: "Sync".into(),
			description: "<b>Bring notes</b> &amp; coffee".into(),
			location: "Room 4".into(),
			html_link: "https://calendar.google.com/event?eid=1".into(),
			hangout_link: "https://meet.google.com/abc-defg-hij".into(),
			start: Some(EventTime {
				date_time: Some("2026-10-01T09:00:00-07:00".into()),
				date: None,
			}),
			end: Some(EventTime {
				date_time: Some("2026-10-01T10:00:00-07:00".into()),
				date: None,
			}),
			status: Some("confirmed".into()),
			organizer: Some(Person {
				email: "ada@example.com".into(),
				display_name: "Ada".into(),
				response_status: String::new(),
				own: true,
				resource: false,
				optional: false,
			}),
			attendees: vec![Person {
				email: "grace@example.com".into(),
				display_name: "Grace".into(),
				response_status: "accepted".into(),
				own: false,
				resource: false,
				optional: false,
			}],
			..EventEntry::default()
		};

		let event = parse_event(entry, &calendar, day).unwrap();
		assert_eq!(event.details.location, "Room 4");
		assert_eq!(event.details.description, "Bring notes & coffee");
		assert_eq!(event.details.status, "Confirmed");
		assert_eq!(event.details.organizer, "Ada");
		assert_eq!(event.details.attendees, vec!["Grace (accepted)".to_owned()]);
		assert!(event.details.attendance.organizer);
		assert_eq!(event.details.attendance.own_email, None);
		assert_eq!(
			event.details.attendance.guests[0].email,
			"grace@example.com"
		);
		assert_eq!(
			event.details.meeting,
			"https://meet.google.com/abc-defg-hij"
		);
		assert!(event.details.link.contains("calendar.google.com"));
	}

	#[test]
	fn task_updated_timestamp_is_parsed_and_retained() {
		let task: TaskEntry =
			serde_json::from_str(r#"{"id":"abc","updated":"2026-10-29T12:30:45.123-07:00"}"#)
				.unwrap();
		let event = parse_task(
			task,
			"tasks:list",
			colors::DEFAULT_EVENT,
			crate::timeblocking::UNDATED,
		)
		.unwrap();
		assert_eq!(
			event.details.task_updated_at.unwrap().to_rfc3339(),
			"2026-10-29T19:30:45.123+00:00"
		);
		let old: TaskEntry = serde_json::from_str(r#"{"id":"old"}"#).unwrap();
		assert_eq!(old.updated, None);
	}

	#[test]
	fn a_task_due_at_utc_midnight_stays_on_that_calendar_day() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let task = TaskEntry {
			updated: None,
			deleted: false,
			id: "abc".into(),
			title: "File taxes".into(),
			notes: String::new(),
			status: Some("needsAction".into()),
			due: Some("2026-10-01T00:00:00.000Z".into()),
			web_view_link: "https://tasks.google.com/task/abc".into(),
		};

		let event = parse_task(task, "tasks:list", colors::DEFAULT_EVENT, day).unwrap();
		assert!(event.all_day);
		assert!(!event.completed);
		assert_eq!(event.title, "File taxes");
		assert_eq!(event.calendar_id, "tasks:list");
		assert!(event.details.status.is_empty());
		assert_eq!(event.details.link, "https://tasks.google.com/task/abc");
	}

	#[test]
	fn a_task_for_another_day_is_left_out() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let task = TaskEntry {
			updated: None,
			deleted: false,
			id: "abc".into(),
			title: "Tomorrow".into(),
			notes: String::new(),
			status: Some("needsAction".into()),
			due: Some("2026-10-02T00:00:00.000Z".into()),
			web_view_link: String::new(),
		};

		assert!(parse_task(task, "tasks:list", colors::DEFAULT_EVENT, day).is_none());
	}

	#[test]
	fn a_created_task_keeps_its_id_title_and_link() {
		let created = created_task(
			r#"{"id":"abc","title":"Call the client","webViewLink":"https://tasks.google.com/task/abc"}"#,
			"ignored",
		)
		.unwrap();
		assert_eq!(
			created,
			CreatedTask {
				updated_at: None,
				id: "abc".into(),
				title: "Call the client".into(),
				link: "https://tasks.google.com/task/abc".into(),
			}
		);
	}

	#[test]
	fn a_created_task_without_a_title_or_link_uses_what_was_typed() {
		let created = created_task(r#"{"id":"abc"}"#, "Buy milk").unwrap();
		assert_eq!(created.title, "Buy milk");
		assert_eq!(created.link, "https://tasks.google.com/task/abc");
	}

	#[test]
	fn a_created_task_without_an_id_is_refused() {
		let error = created_task(r#"{"title":"Buy milk"}"#, "Buy milk").unwrap_err();
		assert!(error.contains("did not return"));
	}

	#[test]
	fn a_missing_tasks_scope_asks_for_a_reconnect() {
		let notice = tasks_notice(&GoogleError::from_status(
			"Google Tasks",
			403,
			"Request had insufficient authentication scopes.",
		));
		assert_eq!(notice, "Reconnect Google so Tasks are included");
	}

	#[test]
	fn deletion_skips_a_placeholder_or_deleted_list() {
		let lists = vec!["real-list".to_owned()];
		for preferred in ["inbox", "deleted-list"] {
			let found = live_list(preferred, &lists, |list| {
				assert_eq!(list, "real-list");
				Ok(TaskPresence::Live)
			})
			.unwrap();
			assert_eq!(found, Some("real-list"));
		}
		assert_eq!(
			live_list("inbox", &[], |_| panic!("no valid lists")).unwrap(),
			None
		);
	}

	#[test]
	fn deletion_lookup_preserves_google_error_classification() {
		let error = GoogleError::from_status("Google Tasks", 400, "Invalid task list ID");
		let actual =
			live_list("real-list", &["real-list".into()], |_| Err(error.clone())).unwrap_err();
		assert_eq!(actual, error);
	}

	#[test]
	fn delete_uses_the_list_that_still_has_the_task() {
		let lists = vec!["time-blocked".to_owned(), "low-priority".to_owned()];
		let mut checked = Vec::new();
		let found = live_list("low-priority", &lists, |list| {
			checked.push(list.to_owned());
			Ok(if list == "time-blocked" {
				TaskPresence::Live
			} else {
				TaskPresence::Gone
			})
		})
		.unwrap();
		assert_eq!(found, Some("time-blocked"));
		assert_eq!(
			checked,
			vec!["low-priority".to_owned(), "time-blocked".to_owned()]
		);

		let mut checked = Vec::new();
		let found = live_list("time-blocked", &lists, |list| {
			checked.push(list.to_owned());
			Ok(TaskPresence::Live)
		})
		.unwrap();
		assert_eq!(found, Some("time-blocked"));
		assert_eq!(checked, vec!["time-blocked".to_owned()]);

		let found = live_list("low-priority", &lists, |_| Ok(TaskPresence::Gone)).unwrap();
		assert_eq!(found, None);
	}

	#[test]
	fn a_habit_write_sends_its_whole_rule_and_can_clear_it() {
		let start = Local
			.with_ymd_and_hms(2026, 10, 28, 9, 0, 0)
			.single()
			.unwrap();
		let end = start + chrono::Duration::minutes(30);

		let body = habit_body(
			"Stretch",
			"After coffee",
			start,
			end,
			&["RRULE:FREQ=DAILY".into(), "EXDATE:20261101T090000".into()],
			Some("3"),
		);
		assert_eq!(body["summary"], "Stretch");
		assert_eq!(body["extendedProperties"]["private"]["ttKind"], "habit");
		assert_eq!(
			body["recurrence"],
			serde_json::json!(["RRULE:FREQ=DAILY", "EXDATE:20261101T090000"])
		);
		assert_eq!(body["colorId"], "3");

		// A PATCH has to say the rule and color are gone; omitting them would
		// leave Google's copy of the habit repeating.
		let cleared = habit_body("Stretch", "After coffee", start, end, &[], None);
		assert_eq!(cleared["recurrence"], serde_json::json!([]));
		assert!(cleared.get("colorId").is_none());
	}

	#[test]
	fn a_reply_sends_only_the_users_own_answer() {
		assert_eq!(
			reply_body(
				"me@example.com",
				crate::calendar::meeting::Response::Tentative
			),
			serde_json::json!({
				"attendeesOmitted": true,
				"attendees": [{"email": "me@example.com", "responseStatus": "tentative"}],
			})
		);
	}

	#[test]
	fn an_invitation_is_read_with_its_permissions_and_without_its_rooms() {
		use crate::calendar::meeting::Response;
		let entry: EventEntry = serde_json::from_value(serde_json::json!({
			"organizer": {"email": "boss@example.com"},
			"guestsCanInviteOthers": false,
			"attendees": [
				{"email": "me@example.com", "self": true, "responseStatus": "needsAction"},
				{"email": "boss@example.com", "responseStatus": "accepted"},
				{"email": "room@resource.calendar.google.com", "resource": true},
			],
		}))
		.unwrap();
		let attendance = attendance_of(&entry);
		assert_eq!(attendance.guests.len(), 2);
		assert!(attendance.can_reply() && !attendance.can_manage() && !attendance.can_invite());
		assert_eq!(attendance.own_response(), Some(Response::NeedsAction));
		assert!(attendance.permissions.see_guests);
	}

	#[test]
	fn only_unanswered_invitations_reach_the_inbox_once_each() {
		let entries: Vec<EventEntry> = serde_json::from_value(serde_json::json!([
            {"id": "waiting", "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "needsAction"}]},
            {"id": "answered", "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "accepted"}]},
            {"id": "mine", "organizer": {"self": true}, "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "needsAction"}]},
            {"id": "cancelled", "status": "cancelled", "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "needsAction"}]},
            {"id": "other-person", "attendees": [{"email": "a@x.y", "responseStatus": "needsAction"}]},
            {"id": "series", "recurrence": ["RRULE:FREQ=WEEKLY"], "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "needsAction"}]},
            {"id": "series_1", "recurringEventId": "series", "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "needsAction"}]},
            {"id": "lone_1", "recurringEventId": "answered-series", "attendees": [{"email": "me@x.y", "self": true, "responseStatus": "needsAction"}]},
        ]))
        .unwrap();
		let ids: Vec<String> = unanswered_invitations(entries)
			.into_iter()
			.map(|entry| entry.id)
			.collect();
		assert_eq!(ids, ["waiting", "series", "lone_1"]);
	}

	/// The series noted by `body`, which runs with Google answered by
	/// `answer` (method, URL, body).
	fn noted_by(
		answer: impl FnMut(&str, &str, Option<&str>) -> Result<String, (u16, String)> + 'static,
		body: impl FnOnce(),
	) -> Vec<(String, String)> {
		super::super::series::take_noted();
		super::with_transport(Box::new(answer), body);
		super::super::series::take_noted()
			.into_iter()
			.map(|series| (series.calendar, series.id))
			.collect()
	}

	/// Echoes a created event back with `id`.
	fn created(
		id: &'static str,
	) -> impl FnMut(&str, &str, Option<&str>) -> Result<String, (u16, String)> {
		move |_, _, body| {
			let mut event: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
			event["id"] = id.into();
			Ok(event.to_string())
		}
	}

	// The sync asked for when saving can reach Google before the new series
	// does, so its other occurrences are fetched once Google has it.
	#[test]
	fn a_new_series_is_noted_for_refresh_but_a_one_off_is_not() {
		let start = chrono::Local::now();
		let insert = |recurrence: &[String]| {
			super::insert_event(
				"token",
				None,
				"cal",
				"Title",
				"",
				None,
				start,
				start + chrono::Duration::hours(1),
				recurrence,
				&[],
				&[],
				false,
				None,
				None,
				None,
				None,
			)
			.unwrap();
		};
		let series = vec!["RRULE:FREQ=DAILY".to_owned()];
		assert_eq!(
			noted_by(created("new-series"), || insert(&series)),
			[("cal".to_owned(), "new-series".to_owned())]
		);
		assert!(noted_by(created("one-off"), || insert(&[])).is_empty());
	}

	#[test]
	fn creating_a_series_with_a_palette_or_default_color_omits_color_resets() {
		let start = chrono::Local::now();
		let recurrence = ["RRULE:FREQ=WEEKLY".to_owned()];
		for (choice, expected_color) in [("2", Some("2")), ("", None)] {
			super::with_transport(
				Box::new(move |method, _, body| {
					assert_eq!(method, "POST");
					let mut event: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
					assert_eq!(
						event.get("colorId"),
						expected_color.map(serde_json::Value::from).as_ref()
					);
					let private = &event["extendedProperties"]["private"];
					assert!(private.get("ttColor").is_none());
					assert_eq!(private["ttProjects"], "[7]");
					event["id"] = "new-series".into();
					Ok(event.to_string())
				}),
				|| {
					super::insert_event(
						"token",
						None,
						"cal",
						"Title",
						"",
						Some(choice),
						start,
						start + chrono::Duration::hours(1),
						&recurrence,
						&[7],
						&[],
						false,
						None,
						None,
						None,
						None,
					)
					.unwrap();
				},
			);
		}
	}

	#[test]
	fn a_new_habit_series_is_noted_for_refresh() {
		let start = chrono::Local::now();
		let body = super::habit_body(
			"Stretch",
			"",
			start,
			start + chrono::Duration::minutes(10),
			&["RRULE:FREQ=DAILY".to_owned()],
			None,
		);
		assert_eq!(
			noted_by(created("habit"), || {
				super::insert_habit("token", None, Some("cal"), &body).unwrap();
			}),
			[("cal".to_owned(), "habit".to_owned())]
		);
	}

	#[test]
	fn requested_creation_ids_apply_only_to_the_explicit_insert() {
		let start = chrono::Local::now();
		let body = super::habit_body(
			"Stretch",
			"",
			start,
			start + chrono::Duration::minutes(10),
			&[],
			None,
		);
		let mut calls = 0;
		super::with_transport(
			Box::new(move |method, _, body| {
				assert_eq!(method, "POST");
				let mut body: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
				if calls == 0 {
					assert_eq!(body["id"], "requested-id");
				} else {
					assert!(body.get("id").is_none());
					body["id"] = "server-id".into();
				}
				calls += 1;
				Ok(body.to_string())
			}),
			|| {
				let first =
					super::insert_habit("token", Some("requested-id"), Some("cal"), &body).unwrap();
				assert_eq!(first.id, "requested-id");
				let second = super::insert_habit("token", None, Some("cal"), &body).unwrap();
				assert_eq!(second.id, "server-id");
			},
		);
	}

	#[test]
	fn deleting_a_series_by_its_master_is_noted_for_refresh() {
		let answer = |method: &str, _: &str, _: Option<&str>| {
			Ok(match method {
				"GET" => serde_json::json!({"id": "habit", "recurrence": ["RRULE:FREQ=DAILY"]})
					.to_string(),
				_ => String::new(),
			})
		};
		assert_eq!(
			noted_by(answer, || {
				super::delete_event_scope(
					"token",
					"cal",
					"habit",
					super::super::SaveScope::All,
					false,
				)
				.unwrap();
			}),
			[("cal".to_owned(), "habit".to_owned())]
		);
		// A one-off deleted the same way changes nothing else.
		let one_off = |method: &str, _: &str, _: Option<&str>| {
			Ok(match method {
				"GET" => serde_json::json!({"id": "lone"}).to_string(),
				_ => String::new(),
			})
		};
		assert!(
			noted_by(one_off, || {
				super::delete_event_scope(
					"token",
					"cal",
					"lone",
					super::super::SaveScope::All,
					false,
				)
				.unwrap();
			})
			.is_empty()
		);
	}

	#[test]
	fn a_calendar_s_list_entry_says_whether_it_is_owned_and_a_rename_patches_it() {
		let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
		let seen = sent.clone();
		let calendars = with_transport(
			Box::new(move |method, url, body| {
				seen.borrow_mut().push((
					method.to_owned(),
					url.to_owned(),
					body.map(str::to_owned),
				));
				Ok(if method == "GET" {
					serde_json::json!({ "items": [
						{ "id": "mine", "summary": "Work", "description": "Day job",
						  "accessRole": "owner" },
						{ "id": "shared", "summary": "Holidays", "accessRole": "reader" },
					]})
					.to_string()
				} else {
					"{}".to_owned()
				})
			}),
			|| {
				patch_calendar("token", "a b@group", "Home", "Evenings").unwrap();
				fetch_calendars("token").unwrap()
			},
		);
		let mine = calendars
			.iter()
			.find(|calendar| calendar.id == "mine")
			.unwrap();
		assert!(mine.owned);
		assert_eq!(mine.description, "Day job");
		let shared = calendars
			.iter()
			.find(|calendar| calendar.id == "shared")
			.unwrap();
		assert!(!shared.owned);
		assert_eq!(shared.description, "");

		let sent = sent.borrow();
		let (method, url, body) = &sent[0];
		assert_eq!(method, "PATCH");
		assert_eq!(
			url,
			"https://www.googleapis.com/calendar/v3/calendars/a%20b%40group"
		);
		let body: serde_json::Value = serde_json::from_str(body.as_deref().unwrap()).unwrap();
		assert_eq!(
			body,
			serde_json::json!({ "summary": "Home", "description": "Evenings" })
		);
	}
}

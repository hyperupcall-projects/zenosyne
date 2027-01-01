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
mod tests;

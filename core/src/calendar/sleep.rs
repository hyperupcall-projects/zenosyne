//! Sleep is an ordinary Google event with private metadata and a separate UI source.
use super::google::GoogleError;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike, Utc};
use iced_core::Color;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Event, Snapshot, api, scheduled, time_format};
use crate::config::CalendarSettings;

pub(super) mod store;

pub const SOURCE_ID: &str = "zenosyne:sleep";
pub const NEW_ID: &str = "new-sleep";
/// Sleep shares the travel box's gray by default: both are time away from
/// the day's events rather than events of their own.
pub const COLOR: Color = super::colors::TRAVEL;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
	/// Stable identity of a night, even after its times are edited.
	pub wake_date: NaiveDate,
	pub automatic: bool,
	pub estimated_start: bool,
	pub estimated_end: bool,
	/// Go to bed was pressed, moving the night's start to that moment.
	#[serde(default)]
	pub went_to_bed: bool,
	/// A wake-up alarm was stopped, moving the night's end to that moment.
	#[serde(default)]
	pub woke_by_alarm: bool,
}
impl Record {
	pub fn planned(wake_date: NaiveDate) -> Self {
		Self {
			wake_date,
			automatic: true,
			estimated_start: true,
			estimated_end: true,
			went_to_bed: false,
			woke_by_alarm: false,
		}
	}
	pub fn from_properties(properties: &Value) -> Option<Self> {
		if properties["private"]["ttKind"].as_str() != Some("sleep") {
			return None;
		}
		serde_json::from_str(properties["private"]["ttSleep"].as_str()?).ok()
	}
}

pub fn duration(event: &Event) -> String {
	minutes_label((event.end - event.start).num_minutes())
}
/// "8h" or "7h 45m".
pub fn minutes_label(minutes: i64) -> String {
	let minutes = minutes.max(0);
	if minutes % 60 == 0 {
		format!("{}h", minutes / 60)
	} else {
		format!("{}h {}m", minutes / 60, minutes % 60)
	}
}
pub fn title(_event: &Event) -> String {
	"Sleep".into()
}
/// The times written on a night and how long it is ("11p – 8a\n9h").
pub fn time_label(event: &Event, format: time_format::TimeFormat) -> String {
	format!(
		"{}\n{}",
		time_format::range(event.start, event.end, format),
		duration(event)
	)
}

/// What the button on a night that is about to begin says.
pub const GO_TO_BED: &str = "Go to bed";

/// How far ahead of a planned bedtime the Go to bed button is offered.
const GO_TO_BED_WINDOW_HOURS: i64 = 12;

/// Whether a night offers Go to bed: only the night about to begin or
/// underway, so the four weeks of planned nights do not all carry a button,
/// and only until it has been pressed.
pub fn can_go_to_bed(event: &Event, now: DateTime<Local>) -> bool {
	event.details.sleep.as_ref().is_some_and(|record| {
		!record.went_to_bed
			&& now < event.end
			&& now >= event.start - Duration::hours(GO_TO_BED_WINDOW_HOURS)
	})
}

/// Whether the night is underway after Go to bed: until its wake-up, or an
/// alarm stopped before then.
pub fn sleeping(event: &Event, now: DateTime<Local>) -> bool {
	event.details.sleep.as_ref().is_some_and(|record| {
		record.went_to_bed && !record.woke_by_alarm && event.start <= now && now < event.end
	})
}

/// The fixed amounts of sleep wake-up times are predicted for.
pub const PREDICTED_HOURS: [i64; 4] = [6, 7, 8, 9];

/// Wake-up times for 6, 7, 8 and 9 hours of sleep from bedtime, then the
/// night's own wake-up (the target), each as (amount label, wake-up time).
pub fn wake_predictions(event: &Event) -> Vec<(String, DateTime<Local>)> {
	let target = event.end - event.start;
	PREDICTED_HOURS
		.iter()
		.map(|&hours| (format!("{hours}h"), event.start + Duration::hours(hours)))
		.chain(std::iter::once((
			format!("Target {}", minutes_label(target.num_minutes())),
			event.end,
		)))
		.collect()
}

/// The predictions on one line, e.g. "6h 5:12a · 7h 6:12a · … · Target 8h 7:12a".
pub fn predictions_line(event: &Event, format: time_format::TimeFormat) -> String {
	wake_predictions(event)
		.into_iter()
		.map(|(label, at)| format!("{label} {}", time_format::clock(at, format)))
		.collect::<Vec<_>>()
		.join(" · ")
}

/// "45m", "8h" or "7h 45m": [`minutes_label`] without a "0h" under an hour.
pub fn span_label(minutes: i64) -> String {
	if minutes < 60 {
		format!("{}m", minutes.max(0))
	} else {
		minutes_label(minutes)
	}
}

/// One wake-up time in a running night's details: after how much sleep,
/// when, and whether it is the night's target.
#[derive(Debug, Clone, PartialEq)]
pub struct WakeOption {
	pub amount: String,
	pub at: DateTime<Local>,
	pub target: bool,
}

/// The wake-up times for 6 to 9 hours in order, the night's wake-up (the
/// target) among them; a target of a whole number of those hours marks its
/// row rather than repeating it.
pub fn wake_options(event: &Event) -> Vec<WakeOption> {
	let start = event.start;
	let target = event.end;
	let mut options: Vec<WakeOption> = PREDICTED_HOURS
		.iter()
		.map(|&hours| {
			let at = start + Duration::hours(hours);
			WakeOption {
				amount: format!("{hours}h"),
				at,
				target: at == target,
			}
		})
		.collect();
	if !options.iter().any(|option| option.target) {
		options.push(WakeOption {
			amount: minutes_label((target - start).num_minutes()),
			at: target,
			target: true,
		});
		options.sort_by_key(|option| option.at);
	}
	options
}

/// How far off a wake-up time is: "in 45m", or "Passed".
pub fn wake_relative(at: DateTime<Local>, now: DateTime<Local>) -> String {
	if at <= now {
		"Passed".to_owned()
	} else {
		format!("in {}", span_label((at - now).num_minutes().max(1)))
	}
}

/// What the strip over a running night says: until its wake-up.
pub fn sleeping_title(event: &Event, format: time_format::TimeFormat) -> String {
	format!("Sleeping until {}", time_format::clock(event.end, format))
}

/// "Since 23:10 on Monday": when the running night began.
pub fn since_line(start: DateTime<Local>, format: time_format::TimeFormat) -> String {
	format!(
		"Since {} on {}",
		time_format::clock(start, format),
		start.format("%A")
	)
}

/// How a running night stands against its target, as its details show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
	/// Minutes asleep so far.
	pub slept: i64,
	/// The night's length, in minutes.
	pub target: i64,
}
impl Progress {
	/// `None` unless Go to bed was pressed for the night.
	pub fn of(event: &Event, now: DateTime<Local>) -> Option<Self> {
		if !event.details.sleep.as_ref()?.went_to_bed {
			return None;
		}
		Some(Self {
			slept: (now - event.start).num_minutes().max(0),
			target: (event.end - event.start).num_minutes().max(0),
		})
	}
	/// How much of the target has been slept, from 0 to 1.
	pub fn fraction(&self) -> f32 {
		if self.target == 0 {
			1.0
		} else {
			(self.slept as f32 / self.target as f32).min(1.0)
		}
	}
	/// "1h 30m to go of your 8h target", or how far past it.
	pub fn goal(&self) -> String {
		let target = minutes_label(self.target);
		let remaining = self.target - self.slept;
		if remaining > 0 {
			format!("{} to go of your {target} target", span_label(remaining))
		} else {
			format!("{} past your {target} target", span_label(-remaining))
		}
	}
}

/// What the ongoing notification says after Go to bed, as (summary, body):
/// since when, and the wake-up times.
pub fn sleeping_notification(event: &Event, format: time_format::TimeFormat) -> (String, String) {
	(
		format!("Sleeping since {}", time_format::clock(event.start, format)),
		format!("Wake up for {}", predictions_line(event, format)),
	)
}

/// What the notification says once an alarm ended the night, as (summary,
/// body): how long was slept, and from when to when.
pub fn slept_notification(event: &Event, format: time_format::TimeFormat) -> (String, String) {
	(
		format!("Slept {}", duration(event)),
		time_format::range(event.start, event.end, format),
	)
}

/// The first night on or after `today` that wakes on `weekday`: where a
/// change to that weekday's schedule in Settings takes effect.
pub fn next_night(today: NaiveDate, weekday: chrono::Weekday) -> NaiveDate {
	today + Duration::days(i64::from(weekday.days_since(today.weekday())))
}

/// Where "this and future" nights start when one night's times are edited.
/// A past night moves the schedule from its next occurrence, since history
/// is never re-planned.
pub fn change_from(wake_date: NaiveDate, today: NaiveDate) -> NaiveDate {
	if wake_date < today {
		next_night(today, wake_date.weekday())
	} else {
		wake_date
	}
}

/// Clock times for the night ending on this weekday.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Times {
	pub bedtime: NaiveTime,
	pub wakeup: NaiveTime,
}
impl Default for Times {
	fn default() -> Self {
		Self {
			bedtime: NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
			wakeup: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
		}
	}
}

/// A weekday schedule change effective from a particular night.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleChange {
	pub from: NaiveDate,
	pub previous: Times,
	pub times: Times,
}

pub fn times_for(settings: &CalendarSettings, day: NaiveDate) -> Times {
	let changes = || {
		settings
			.sleep_schedule_changes
			.iter()
			.filter(|change| change.from.weekday() == day.weekday())
	};
	changes()
		.filter(|change| change.from <= day)
		.max_by_key(|change| change.from)
		.map(|change| change.times)
		.or_else(|| {
			changes()
				.min_by_key(|change| change.from)
				.map(|change| change.previous)
		})
		.unwrap_or(settings.sleep_schedule[day.weekday().num_days_from_monday() as usize])
}

/// Share changes made from the grid with Settings while retaining the schedule
/// before the selected occurrence. A later edit replaces following changes.
pub fn set_weekday_times(settings: &mut CalendarSettings, from: NaiveDate, times: Times) {
	let previous = settings
		.sleep_schedule_changes
		.iter()
		.find(|change| change.from == from)
		.map(|change| change.previous)
		.unwrap_or_else(|| times_for(settings, from));
	settings
		.sleep_schedule_changes
		.retain(|change| change.from.weekday() != from.weekday() || change.from < from);
	settings.sleep_schedule_changes.push(ScheduleChange {
		from,
		previous,
		times,
	});
	settings.sleep_schedule[from.weekday().num_days_from_monday() as usize] = times;
}

/// Apply the same times to every weekday from this night onward, retaining
/// the schedule before it and replacing any later changes.
pub fn set_all_times(settings: &mut CalendarSettings, from: NaiveDate, times: Times) {
	for offset in 0..7 {
		set_weekday_times(settings, from + Duration::days(offset), times);
	}
}

pub fn weekday_label(day: NaiveDate) -> String {
	day.format("%A").to_string().to_lowercase()
}

/// Use local clock times, including across daylight-saving changes.
pub fn plan(wake_date: NaiveDate, schedule: &[Times; 7]) -> (DateTime<Local>, DateTime<Local>) {
	let times = schedule[wake_date.weekday().num_days_from_monday() as usize];
	let bedtime_date = if times.bedtime >= times.wakeup {
		wake_date.pred_opt().unwrap_or(wake_date)
	} else {
		wake_date
	};
	(
		super::at_clock(bedtime_date, times.bedtime.hour(), times.bedtime.minute()),
		super::at_clock(wake_date, times.wakeup.hour(), times.wakeup.minute()),
	)
}

/// Today and the next four weeks, independent of the date being viewed.
fn planning_dates(today: NaiveDate) -> impl Iterator<Item = NaiveDate> {
	(0..=28).filter_map(move |offset| today.checked_add_signed(Duration::days(offset)))
}

/// Description kept on the Google event, regenerated whenever the times change.
pub fn description(event: &Event) -> String {
	time_label(event, time_format::TimeFormat::TwelveHour)
}

/// `at` without its seconds, as nights are kept to the minute.
fn minute(at: DateTime<Local>) -> DateTime<Local> {
	at.with_second(0)
		.and_then(|t| t.with_nanosecond(0))
		.unwrap_or(at)
}

/// Go to bed: the night now starts at `now`.
pub fn go_to_bed(event: &mut Event, now: DateTime<Local>) -> Result<(), String> {
	if !can_go_to_bed(event, now) {
		return Err("This night's Go to bed is not available now".into());
	}
	let record = event
		.details
		.sleep
		.as_mut()
		.ok_or("Missing sleep metadata")?;
	record.went_to_bed = true;
	record.estimated_start = false;
	event.start = minute(now);
	event.details.description = description(event);
	Ok(())
}

/// Records an alarm's explicit Stop as the night's wake-up. Only the first
/// Stop counts, so a retry or a later alarm cannot move it again.
fn apply_alarm_wake(event: &mut Event, at: DateTime<Local>) -> Result<bool, String> {
	let record = event
		.details
		.sleep
		.as_mut()
		.ok_or("Missing sleep metadata")?;
	if record.woke_by_alarm {
		return Ok(false);
	}
	let at = minute(at);
	// An alarm offset can put it before this night even began.
	if at <= event.start {
		return Ok(false);
	}
	record.woke_by_alarm = true;
	record.estimated_end = false;
	event.end = at;
	event.details.description = description(event);
	Ok(true)
}

/// Applies a phone's saved Stop timestamp to its night as its wake-up, even
/// after midnight or an offline period. Blocking; acknowledge the receipt only
/// after Google confirms the write. Read Google first to preserve a Stop
/// already recorded from another device.
pub fn record_alarm_wake(
	settings: &CalendarSettings,
	wake_date: NaiveDate,
	at: DateTime<Local>,
) -> Result<Option<Event>, String> {
	let calendar_id = settings
		.app_calendar
		.as_deref()
		.ok_or("Sleep calendar is not configured")?;
	let path = crate::task_db::path().ok_or("Cannot locate database")?;
	let local = super::repository::all_events(&path)?
		.into_iter()
		.find(|event| {
			event.calendar_id == calendar_id
				&& event
					.details
					.sleep
					.as_ref()
					.is_some_and(|record| record.wake_date == wake_date)
		});
	if local.as_ref().is_some_and(|event| event.details.sending) {
		return Err("A sleep edit is still being saved".into());
	}
	if local
		.as_ref()
		.and_then(|event| event.details.sleep.as_ref())
		.is_some_and(|record| record.woke_by_alarm)
	{
		return Ok(None);
	}
	let token = super::GoogleClient::from_settings(settings).access_token()?;
	let remote = get(&token, calendar_id, wake_date)?;
	let new = remote.is_none();
	let mut event = remote.or(local).unwrap_or_else(|| {
		let (start, end) = plan(wake_date, &[times_for(settings, wake_date); 7]);
		Event {
			color: COLOR,
			details: super::Details {
				sleep: Some(Record::planned(wake_date)),
				..Default::default()
			},
			..Event::new(event_id(wake_date), calendar_id, "Sleep", start, end)
		}
	});
	if !apply_alarm_wake(&mut event, at)? {
		// Also refresh the local copy when another device already recorded it.
		remember(&event);
		return Ok(None);
	}
	super::operations::submit_and_wait(
		super::operations::Job::Sleep {
			event: event.clone(),
			new,
		},
		Some(&event),
		&event.calendar_id,
		&event.id,
	)?;
	Ok(Some(event))
}

fn collection(calendar_id: &str) -> String {
	format!(
		"{}/{}/events",
		api::EVENTS,
		urlencoding::encode(calendar_id)
	)
}
fn event_url(calendar_id: &str, id: &str) -> String {
	format!("{}/{}", collection(calendar_id), urlencoding::encode(id))
}
fn event_id(day: NaiveDate) -> String {
	// Google IDs accept base32hex characters; this is stable across devices.
	format!("51ee9{}", day.format("%Y%m%d"))
}
fn body(event: &Event) -> Result<Value, String> {
	let record = event
		.details
		.sleep
		.as_ref()
		.ok_or("Missing sleep metadata")?;
	Ok(json!({
		"summary": title(event), "description": description(event), "colorId": null,
		"start": {"dateTime": event.start.with_timezone(&Utc).to_rfc3339()},
		"end": {"dateTime": event.end.with_timezone(&Utc).to_rfc3339()},
		"extendedProperties": {"private": {
			"ttKind": "sleep", "ttSleepDate": record.wake_date.to_string(),
			"ttSleep": serde_json::to_string(record).map_err(|e| e.to_string())?
		}},
		"reminders": {"useDefault": false}
	}))
}
fn get(token: &str, calendar_id: &str, day: NaiveDate) -> Result<Option<Event>, String> {
	// No time limits: a recorded night may have been moved outside the viewed range.
	let url = format!(
		"{}?privateExtendedProperty=ttSleepDate%3D{}&showDeleted=false",
		collection(calendar_id),
		day
	);
	let value = scheduled::request("GET", &url, token, None).map_err(|e| e.message)?;
	value["items"]
		.as_array()
		.and_then(|items| items.first())
		.cloned()
		.map(|value| api::parse_sleep(value, calendar_id))
		.transpose()
}
/// The span a planning pass needs nights for: from two days before `today`
/// (a night waking today starts the evening before) to two days past the
/// rolling four-week horizon.
fn nights_window(today: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
	let at = |offset| super::at_clock(today + Duration::days(offset), 0, 0).with_timezone(&Utc);
	(at(-2), at(30))
}

/// Every night on the app calendar overlapping `from..to`, in one paged list
/// request instead of one lookup per day.
fn fetch_nights(
	token: &str,
	calendar_id: &str,
	from: DateTime<Utc>,
	to: DateTime<Utc>,
) -> Result<Vec<Event>, String> {
	let mut nights = Vec::new();
	let mut page: Option<String> = None;
	loop {
		let url = format!(
			"{}?privateExtendedProperty=ttKind%3Dsleep&showDeleted=false&maxResults=250&timeMin={}&timeMax={}{}",
			collection(calendar_id),
			urlencoding::encode(&from.to_rfc3339()),
			urlencoding::encode(&to.to_rfc3339()),
			page.as_ref()
				.map(|p| format!("&pageToken={}", urlencoding::encode(p)))
				.unwrap_or_default()
		);
		let value = scheduled::request("GET", &url, token, None).map_err(|e| e.message)?;
		for item in value["items"].as_array().into_iter().flatten() {
			// Skip anything unreadable rather than failing the whole night list.
			if let Ok(event) = api::parse_sleep(item.clone(), calendar_id)
				&& event.details.sleep.is_some()
			{
				nights.push(event);
			}
		}
		page = value["nextPageToken"].as_str().map(str::to_owned);
		if page.is_none() {
			return Ok(nights);
		}
	}
}

/// Records a night as Google now has it in the local store.
fn remember(event: &Event) {
	if let Some(path) = crate::task_db::path()
		&& let Err(error) = store::put(&path, event)
	{
		log::warn!("could not store sleep: {error}");
	}
}

/// Drops a deleted event from the stored nights. Anything that is not a
/// night matches nothing, so every deletion can call this.
pub(crate) fn forget(calendar_id: &str, id: &str) {
	if let Some(path) = crate::task_db::path()
		&& let Err(error) = store::remove(&path, calendar_id, id)
	{
		log::warn!("could not forget stored sleep: {error}");
	}
}

fn write(token: &str, event: &Event, new: bool) -> Result<Event, GoogleError> {
	let mut body = body(event)?;
	let url = if new {
		body["id"] = json!(event.id);
		collection(&event.calendar_id)
	} else {
		event_url(&event.calendar_id, &event.id)
	};
	let value =
		match scheduled::request(if new { "POST" } else { "PATCH" }, &url, token, Some(&body)) {
			Ok(value) => value,
			Err(error) if new && error.status == Some(409) => {
				// Another device may have created this night, or its original ID
				// may be a deleted Google tombstone. Never overwrite a recorded night.
				if let Some(existing) = get(
					token,
					&event.calendar_id,
					event.details.sleep.as_ref().unwrap().wake_date,
				)? {
					return if event.details.sleep.as_ref().unwrap().automatic {
						remember(&existing);
						Ok(existing)
					} else {
						let mut event = event.clone();
						event.id = existing.id;
						write(token, &event, false)
					};
				}
				body.as_object_mut().unwrap().remove("id");
				scheduled::request("POST", &url, token, Some(&body))?
			}
			Err(error) => return Err(error.into()),
		};
	let saved = api::parse_sleep(value, &event.calendar_id)?;
	remember(&saved);
	Ok(saved)
}

/// Reconcile the weekly schedule for today and four weeks ahead, then return
/// the requested view. Browsing past or distant dates never extends planning.
pub fn sync(
	settings: &CalendarSettings,
	anchor: NaiveDate,
	dates: &[NaiveDate],
) -> Result<Snapshot, GoogleError> {
	let first = *dates.first().ok_or("Calendar range is empty")?;
	let last = dates
		.last()
		.unwrap()
		.succ_opt()
		.ok_or("Invalid calendar date")?;
	let token = super::GoogleClient::from_settings(settings).access_token()?;
	let now = crate::clock::now();
	let window = nights_window(now.date_naive());
	// The nights are listed alongside the calendar fetch whenever the app
	// calendar is already known, so planning adds no round trip of its own.
	let sync_colors = |id: &str| {
		if let Err(error) = super::kind_labels::sync(&token, id) {
			log::warn!("could not sync the block colors: {error}");
		}
	};
	let (snapshot, listed) = std::thread::scope(|scope| {
		if let Some(id) = settings.app_calendar.as_deref() {
			scope.spawn(move || sync_colors(id));
		}
		let listing = settings.app_calendar.as_deref().map(|id| {
			let token = &token;
			(
				id,
				scope.spawn(move || fetch_nights(token, id, window.0, window.1)),
			)
		});
		let snapshot = api::fetch_range(
			&token,
			anchor,
			first.pred_opt().unwrap_or(first),
			last,
			0,
			settings.app_calendar.as_deref(),
		);
		let listed = listing.map(|(id, worker)| {
			let nights = worker
				.join()
				.unwrap_or_else(|_| Err("Sleep worker failed".into()));
			(id.to_owned(), nights)
		});
		(snapshot, listed)
	});
	let mut snapshot = snapshot?;
	let calendar_id = settings
		.app_calendar
		.as_ref()
		.filter(|id| snapshot.calendars.iter().any(|c| &c.id == *id))
		.cloned()
		.or_else(|| {
			snapshot
				.calendars
				.iter()
				.find(|c| CalendarSettings::is_app_calendar_name(&c.name))
				.map(|c| c.id.clone())
		});
	if let Some(calendar_id) = calendar_id {
		// Before planning, so that new nights get their label.
		if settings.app_calendar.as_ref() != Some(&calendar_id) {
			sync_colors(&calendar_id);
		}
		super::kind_labels::label_existing(&token, &calendar_id);
		let nights = match listed {
			Some((id, nights)) if id == calendar_id => nights,
			_ => fetch_nights(&token, &calendar_id, window.0, window.1),
		};
		let planned = nights.and_then(|nights| {
			plan_nights(
				settings,
				&token,
				&calendar_id,
				&mut snapshot.events,
				nights,
				window,
				now,
			)
		});
		if let Err(error) = planned {
			let notice = format!("Could not update Sleep: {error}");
			snapshot.notice = Some(match snapshot.notice.take() {
				Some(old) => format!("{old}\n{notice}"),
				None => notice,
			});
		}
	}
	let path = crate::task_db::path().ok_or("Cannot locate database")?;
	let notice = snapshot.notice;
	let mut snapshot = super::repository::read(&path, dates, settings.day_start_hour())?.snapshot;
	snapshot.day = anchor;
	snapshot.notice = notice;
	Ok(snapshot)
}

/// Stores the nights Google listed for `window`, then brings today and the
/// next four weeks in line with the schedule. Planning looks nights up in
/// that list, never with a request per day.
fn plan_nights(
	settings: &CalendarSettings,
	token: &str,
	calendar_id: &str,
	events: &mut Vec<Event>,
	nights: Vec<Event>,
	window: (DateTime<Utc>, DateTime<Utc>),
	now: DateTime<Local>,
) -> Result<(), String> {
	// Google is the source of truth: what it listed replaces the window. The
	// calendar fetch's own copies are not stored, as they carry unsent edits.
	if let Some(path) = crate::task_db::path()
		&& let Err(error) = store::replace(&path, calendar_id, window.0, window.1, &nights)
	{
		log::warn!("could not store sleep: {error}");
	}
	for day in planning_dates(now.date_naive()) {
		let mut schedule = settings.sleep_schedule;
		schedule[day.weekday().num_days_from_monday() as usize] = times_for(settings, day);
		// A permission/network failure stops here rather than repeating per day.
		reconcile_with(
			calendar_id,
			events,
			day,
			&schedule,
			now,
			|day| {
				Ok(nights
					.iter()
					.find(|e| e.details.sleep.as_ref().is_some_and(|s| s.wake_date == day))
					.cloned())
			},
			|event, new| write(token, event, new).map_err(String::from),
		)?;
	}
	Ok(())
}

fn reconcile_with(
	calendar_id: &str,
	events: &mut Vec<Event>,
	day: NaiveDate,
	schedule: &[Times; 7],
	now: DateTime<Local>,
	mut load: impl FnMut(NaiveDate) -> Result<Option<Event>, String>,
	mut save: impl FnMut(&Event, bool) -> Result<Event, String>,
) -> Result<(), String> {
	// Guard before loading or writing: settings never change historical days,
	// and no caller can create sleep beyond the rolling four-week horizon.
	if day < now.date_naive() || day > now.date_naive() + Duration::days(28) {
		return Ok(());
	}
	let (planned_start, planned_end) = plan(day, schedule);
	let mut existing = events
		.iter()
		.find(|e| {
			e.calendar_id == calendar_id
				&& e.details.sleep.as_ref().is_some_and(|s| s.wake_date == day)
		})
		.cloned();
	if existing.is_none() {
		existing = load(day)?;
	}
	if existing
		.as_ref()
		.is_some_and(|e| e.details.sleep.as_ref().is_none_or(|s| !s.automatic))
	{
		return Ok(());
	}
	// A schedule change must not move a bedtime or wake-up that already
	// happened: Go to bed and an alarm's Stop keep theirs.
	let recorded = existing
		.as_ref()
		.and_then(|e| Some((e, e.details.sleep.as_ref()?)));
	let went_to_bed = recorded.is_some_and(|(_, s)| s.went_to_bed);
	let woke_by_alarm = recorded.is_some_and(|(_, s)| s.woke_by_alarm);
	let start = match recorded {
		Some((e, _)) if went_to_bed => e.start,
		_ => planned_start,
	};
	let end = match recorded {
		Some((e, _)) if woke_by_alarm || (went_to_bed && planned_end <= start) => e.end,
		_ => planned_end,
	};
	let mut event = Event {
		color: COLOR,
		details: super::Details {
			sleep: Some(Record {
				went_to_bed,
				woke_by_alarm,
				estimated_start: !went_to_bed,
				estimated_end: !woke_by_alarm,
				..Record::planned(day)
			}),
			..Default::default()
		},
		..Event::new(
			existing
				.as_ref()
				.map_or_else(|| event_id(day), |e| e.id.clone()),
			calendar_id,
			String::new(),
			start,
			end,
		)
	};
	event.title = title(&event);
	event.details.description = description(&event);
	// Also repairs title/description of nights written by older versions.
	if existing.as_ref().is_some_and(|e| {
		e.start == start
			&& e.end == end
			&& e.title == event.title
			&& e.details.description == event.details.description
	}) {
		return Ok(());
	}
	let saved = save(&event, existing.is_none())?;
	events.retain(|e| e.id != saved.id || e.calendar_id != calendar_id);
	events.push(saved);
	Ok(())
}

/// Save user-entered times and confidence flags as a recorded night. Recorded
/// nights are preserved during subsequent weekly schedule changes.
/// Saves a night locally and sends it to Google.
pub fn save(settings: &CalendarSettings, mut event: Event, new: bool) -> Result<Event, String> {
	if event.end <= event.start {
		return Err("Wake-up time must be after sleep start".into());
	}
	event.details.description = description(&event);
	if new {
		event.calendar_id = settings
			.app_calendar
			.clone()
			.ok_or("Sync Google once to discover the Zenosyne calendar")?;
		event.id = event_id(
			event
				.details
				.sleep
				.as_ref()
				.ok_or("Missing sleep metadata")?
				.wake_date,
		);
	}
	super::operations::submit(
		super::operations::Job::Sleep {
			event: event.clone(),
			new,
		},
		Some(&event),
		&event.calendar_id,
		&event.id,
	)?;
	Ok(event)
}

/// Sends a night saved by [`save`] to Google. Only `operations` calls this.
pub(crate) fn send(
	client: &super::GoogleClient,
	mut event: Event,
	new: bool,
) -> Result<Event, GoogleError> {
	if event.end <= event.start {
		return Err("Wake-up time must be after sleep start".into());
	}
	let token = client.access_token()?;
	if new {
		event.calendar_id = scheduled::app_calendar(&token)?;
		event.id = event_id(
			event
				.details
				.sleep
				.as_ref()
				.ok_or("Missing sleep metadata")?
				.wake_date,
		);
		// Opening a manually added night must not create a second copy.
		if let Some(existing) = get(
			&token,
			&event.calendar_id,
			event.details.sleep.as_ref().unwrap().wake_date,
		)? {
			event.id = existing.id;
			return write(&token, &event, false);
		}
	}
	write(&token, &event, new)
}

#[cfg(test)]
mod tests;

//! Google Calendar: calendars, today's events, and the bits of OAuth the UI
//! should not have to know about.

pub mod all_day;
pub mod api;
pub mod calendar_tasks;
pub mod client;
pub mod colors;
pub mod conversion;
pub mod date_button;
mod dates;
pub mod deadline;
mod draft;
pub mod edits;
mod event;
mod event_color;
pub mod event_options;
pub mod first_day;
pub mod google;
pub mod hidden;
pub mod holidays;
pub mod identity;
pub mod ids;
pub mod kind_labels;
pub mod layout;
pub mod meeting;
pub mod oauth;
pub mod operations;
pub mod preview;
pub mod projects;
pub mod repository;
mod sample;
pub mod schedule;
pub mod scheduled;
pub mod search;
pub(crate) mod send;
pub mod series;
pub mod shared_sign_in;
pub mod sleep;
pub mod sources;
pub mod span;
mod store;
pub mod summary;
pub mod task_metadata;
pub mod task_sort;
pub mod time_format;
pub mod timeline_actions;
mod visibility;
mod writes;

pub use dates::*;
pub use draft::*;
pub use event::*;
pub use sample::*;
pub use store::*;
pub use visibility::*;
pub use writes::*;

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Datelike, Local, Months, NaiveDate, Offset, TimeZone, Timelike, Utc};
use iced_core::Color;
use serde::{Deserialize, Serialize};

use crate::config::CalendarSettings;
pub use client::{GoogleClient, connect};
use google::GoogleError;

/// Google Calendar in the browser, opened on the day view.
pub const WEB_URL: &str = "https://calendar.google.com/calendar/r/day";

/// The settings page of the calendar `id` on Google Calendar in the browser,
/// signed in as the account that holds `calendars`.
pub fn settings_url(id: &str, calendars: &[Calendar]) -> String {
	use base64::Engine;
	let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(id);
	let mut url = format!("https://calendar.google.com/calendar/r/settings/calendar/{id}");
	if let Some(account) = calendars
		.iter()
		.find(|calendar| calendar.primary && !calendar.is_task_list())
	{
		url.push_str("?authuser=");
		url.push_str(&urlencoding::encode(&account.id));
	}
	url
}

/// Signs this device out of Google. The sign-in the devices share stays, for
/// the others; this one leaves it alone until it signs in again.
pub fn disconnect() {
	shared_sign_in::signed_out();
	oauth::clear_tokens();
}

/// Forgets everything incremental sync has stored (sync tokens, the copy of
/// the events and tasks), so the next sync fetches everything again. Blocking:
/// waits for a sync in progress.
pub fn forget_sync_state() -> Result<(), String> {
	api::incremental::reset()
}

#[cfg(test)]
mod tests {
	use super::first_day::FirstDayOfWeek;

	#[test]
	fn moving_a_source_onto_another_preserves_absent_entries() {
		let calendars = sample_snapshot().calendars;
		let mut settings = CalendarSettings {
			source_order: vec!["temporarily-unavailable".into()],
			..Default::default()
		};
		let ids = |settings: &CalendarSettings| -> Vec<String> {
			display_sources(&calendars, settings)
				.into_iter()
				.map(|source| source.id)
				.collect()
		};
		let original = ids(&settings);
		assert!(original.len() >= 3, "{original:?}");
		let first = original[0].clone();
		let third = original[2].clone();
		assert!(move_source(&mut settings, &calendars, &first, &third));
		let mut expected = original.clone();
		let moved = expected.remove(0);
		expected.insert(2, moved);
		assert_eq!(ids(&settings), expected);
		assert_eq!(
			settings.source_order.last().map(String::as_str),
			Some("temporarily-unavailable")
		);
		assert!(
			!move_source(&mut settings, &calendars, &third, &third),
			"moving a source onto itself reports no change"
		);
		let unchanged = settings.source_order.clone();
		assert!(!move_source(&mut settings, &calendars, "missing", &first));
		assert!(!move_source(&mut settings, &calendars, &first, "missing"));
		assert_eq!(settings.source_order, unchanged);
	}

	#[test]
	fn a_calendar_s_settings_page_opens_on_the_right_account() {
		let account = Calendar {
			id: "me@example.com".into(),
			name: "Me".into(),
			color: colors::DEFAULT_EVENT,
			primary: true,
			selected_by_google: true,
			description: String::new(),
			owned: true,
		};
		assert_eq!(
			settings_url("me@example.com", &[account]),
			"https://calendar.google.com/calendar/r/settings/calendar/bWVAZXhhbXBsZS5jb20?authuser=me%40example.com"
		);
		assert_eq!(
			settings_url("me@example.com", &[]),
			"https://calendar.google.com/calendar/r/settings/calendar/bWVAZXhhbXBsZS5jb20"
		);
	}

	#[test]
	fn only_plain_events_can_move_and_never_onto_the_app_calendar() {
		let mut snapshot = sample_snapshot();
		snapshot.calendars.push(Calendar {
			id: "app".into(),
			name: "Zenosyne".into(),
			color: colors::DEFAULT_EVENT,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		});
		snapshot.calendars.push(Calendar {
			id: "tasks:list".into(),
			name: "My Tasks".into(),
			color: colors::DEFAULT_EVENT,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		});
		let plain = snapshot
			.events
			.iter()
			.find(|event| !event.is_task() && !event.details.habit)
			.unwrap()
			.clone();
		let store = Store::with_snapshot(snapshot);
		let settings = CalendarSettings::default();

		let targets = store.move_targets(&plain, &settings);
		assert!(targets.iter().any(|c| c.id == plain.calendar_id));
		assert!(targets.iter().all(|c| c.id != "app" && !c.is_task_list()));

		let mut on_app = plain.clone();
		on_app.calendar_id = "app".into();
		assert!(store.move_targets(&on_app, &settings).is_empty());

		let mut habit = plain.clone();
		habit.details.habit = true;
		assert!(store.move_targets(&habit, &settings).is_empty());

		let mut unknown = plain;
		unknown.calendar_id = "gone".into();
		assert!(store.move_targets(&unknown, &settings).is_empty());
	}

	/// Only says anything where these dates are clock changes, which CI makes
	/// sure of by running with `TZ=America/Los_Angeles`.
	#[test]
	fn a_clock_reading_resolves_across_daylight_saving() {
		let reading = |year, month, day, hour, minute| {
			NaiveDate::from_ymd_opt(year, month, day)
				.unwrap()
				.and_hms_opt(hour, minute, 0)
				.unwrap()
		};
		let gap_reading = reading(2027, 3, 14, 2, 30);
		if Local.from_local_datetime(&gap_reading).single().is_none()
			&& Local.from_local_datetime(&gap_reading).earliest().is_none()
		{
			let gap = local_time(gap_reading);
			assert_eq!(gap.naive_local(), reading(2027, 3, 14, 3, 30));
			assert_eq!(gap.date_naive(), gap_reading.date());
		} else {
			return;
		}

		let twice = local_time(reading(2026, 11, 1, 1, 30));
		assert_eq!(twice.naive_local(), reading(2026, 11, 1, 1, 30));
		assert_eq!(
			Some(twice),
			Local
				.from_local_datetime(&reading(2026, 11, 1, 1, 30))
				.earliest()
		);
	}

	use super::*;

	/// The form's draft of a timed event spanning `start` to `end`.
	fn timed_draft(start: DateTime<Local>, end: DateTime<Local>) -> EditDraft {
		let mut event = sample_snapshot().events.remove(1);
		(event.start, event.end, event.all_day) = (start, end, false);
		event.details.recurrence.clear();
		EditDraft::from_event(&event)
	}

	#[test]
	fn a_new_draft_can_cover_several_whole_days_and_go_back_to_its_times() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut draft = timed_draft(at_clock(day(6), 9, 30), at_clock(day(6), 11, 0));
		assert_eq!(draft.end_date_text, "2026-11-06");

		draft.set_all_day(true);
		// One whole day ends at the next midnight, as Google stores it, but
		// the field shows the last day covered.
		assert_eq!(
			(draft.start, draft.end),
			(at_clock(day(6), 0, 0), at_clock(day(7), 0, 0))
		);
		assert_eq!(draft.end_date_text, "2026-11-06");

		draft.set_end_date_text("2026-11-08".into());
		assert_eq!(draft.end, at_clock(day(9), 0, 0));
		// Moving the start keeps the three days.
		draft.set_date_text("2026-11-10".into());
		assert_eq!(
			(draft.start, draft.end),
			(at_clock(day(10), 0, 0), at_clock(day(13), 0, 0))
		);
		assert_eq!(draft.end_date_text, "2026-11-12");

		// Back to timed: the typed clock times return on the first and last days.
		draft.set_all_day(false);
		assert_eq!(
			(draft.start, draft.end),
			(at_clock(day(10), 9, 30), at_clock(day(12), 11, 0))
		);
		assert_eq!(draft.end_date_text, "2026-11-12");
	}

	#[test]
	fn setting_a_drafts_length_moves_its_end_past_midnight() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut draft = timed_draft(at_clock(day(6), 23, 0), at_clock(day(6), 23, 30));
		draft.set_duration(90);
		assert_eq!(draft.end, at_clock(day(7), 0, 30));
		assert_eq!(draft.end_text, "00:30");
		assert_eq!(draft.end_date_text, "2026-11-07");
		// Whole days have no clock length to set.
		draft.set_all_day(true);
		let end = draft.end;
		draft.set_duration(30);
		assert_eq!(draft.end, end);
	}

	#[test]
	fn a_timed_draft_ending_at_midnight_becomes_one_whole_day() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut draft = timed_draft(at_clock(day(6), 22, 0), at_clock(day(7), 0, 0));
		draft.set_all_day(true);
		assert_eq!(
			(draft.start, draft.end),
			(at_clock(day(6), 0, 0), at_clock(day(7), 0, 0))
		);
	}

	#[test]
	fn all_day_drafts_repeat_with_dates_rather_than_instants() {
		let day = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
		let mut draft = timed_draft(at_clock(day, 9, 0), at_clock(day, 10, 0));
		draft.set_all_day(true);
		draft.rule.repeat = crate::recurrence::RepeatMode::Daily;
		draft.rule.ends = crate::recurrence::EndKind::OnDate;
		draft.rule.until = "2026-11-20".into();
		draft.rule.skips = vec![NaiveDate::from_ymd_opt(2026, 11, 8).unwrap()];
		let lines = draft.recurrence_lines().unwrap();
		assert!(lines[0].ends_with(";UNTIL=20261120"), "{lines:?}");
		assert_eq!(lines[1], "EXDATE;VALUE=DATE:20261108");
	}

	#[test]
	fn editing_an_all_day_event_shows_its_last_day_as_the_end() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut event = sample_snapshot().events[0].clone();
		event.all_day = true;
		event.start = at_clock(day(6), 0, 0);
		event.end = at_clock(day(9), 0, 0);
		let mut draft = EditDraft::from_event(&event);
		assert_eq!(draft.end_date_text, "2026-11-08");
		draft.set_end_date_text("2026-11-10".into());
		assert_eq!(draft.end, at_clock(day(11), 0, 0));
		draft.set_all_day(false);
		assert!(!draft.all_day);
		assert_eq!(
			(draft.start, draft.end),
			(at_clock(day(6), 9, 0), at_clock(day(10), 10, 0))
		);
	}

	#[test]
	fn habit_drafts_keep_the_selected_occurrence_and_load_only_the_series_schedule() {
		let mut master = sample_snapshot().events[1].clone();
		master.id = "habit-series".into();
		master.details.habit = true;
		master.details.recurrence = vec!["RRULE:FREQ=DAILY;COUNT=10".into()];
		let mut occurrence = master.clone();
		occurrence.id = "habit-instance".into();
		occurrence.details.recurring_event_id = Some(master.id.clone());
		occurrence.details.recurrence.clear();
		occurrence.start += chrono::Duration::days(4);
		occurrence.end += chrono::Duration::days(4);
		// An individual occurrence can have its own title, notes and options.
		occurrence.title = "Stretch gently".into();
		occurrence.details.description = "After the run".into();
		occurrence.details.projects = vec![7];
		occurrence.details.options.transparency = event_options::Availability::Free;
		let draft = EditDraft::from_habit_occurrence(&occurrence, &master);
		assert_eq!(draft.id, occurrence.id);
		assert_eq!(draft.series_id.as_deref(), Some("habit-series"));
		assert_eq!(draft.start, occurrence.start);
		assert_eq!(draft.end, occurrence.end);
		assert_eq!(draft.date_text, occurrence.start.date_naive().to_string());
		assert_eq!(draft.title, occurrence.title);
		assert_eq!(draft.description, occurrence.details.description);
		assert_eq!(draft.projects.ids, [7]);
		assert_eq!(draft.options, occurrence.details.options);
		assert_eq!(draft.rule.repeat, crate::recurrence::RepeatMode::Daily);
		assert_eq!(draft.rule.count, "10");
		assert_eq!(draft.rule.ends, crate::recurrence::EndKind::After);
		assert!(!draft.recurrence_changed);
		assert!(!draft.loading);
	}

	#[test]
	fn recent_sync_time_and_calendar_sources_survive_restart() {
		let temporary = tempfile::tempdir().unwrap();
		let path = temporary.path().join("calendar.sqlite3");
		let mut snapshot = sample_snapshot();
		snapshot.fetched_at = crate::clock::now();
		let mut previous = Store::new(0);
		previous.restore(Some(path.clone()));
		repository::seed(&path, &snapshot, &[snapshot.day], 0);
		previous.apply_snapshot(snapshot.clone());
		let mut restarted = Store::new(0);
		restarted.restore(Some(path.clone()));
		assert_eq!(restarted.last_sync, Some(snapshot.fetched_at));
		assert_eq!(restarted.calendars, snapshot.calendars);
		assert!(!restarted.sync_due(
			std::time::Duration::from_secs(3600),
			snapshot.fetched_at + chrono::Duration::minutes(59)
		));
		assert!(restarted.sync_due(
			std::time::Duration::from_secs(3600),
			snapshot.fetched_at + chrono::Duration::minutes(60)
		));
	}

	#[test]
	fn a_range_result_after_navigation_is_cached_without_changing_the_active_view() {
		let snapshot = sample_snapshot();
		let fetched_day = snapshot.day;
		let mut store = Store::with_snapshot(snapshot.clone());
		let current = fetched_day + chrono::Duration::days(10);
		store.set_day(current, fetched_day);
		let visible = week_dates(current, 7);
		store.select_range(&visible);
		store.sync = SyncState::Syncing;
		store.accept_snapshot(snapshot.clone(), &[fetched_day]);
		assert_eq!(store.day, current);
		assert!(store.events.is_empty());
		assert_eq!(store.visible_days, visible);
		assert_eq!(store.sync, SyncState::Idle);
		assert!(store.events_on(fetched_day).is_empty());
	}

	#[test]
	fn upcoming_keeps_unfinished_things_in_time_order() {
		fn make(
			id: &str,
			calendar_id: &str,
			start: DateTime<Local>,
			end: DateTime<Local>,
			all_day: bool,
			completed: bool,
		) -> Event {
			Event {
				all_day,
				completed,
				..Event::new(id, calendar_id, id, start, end)
			}
		}

		let now = crate::clock::now();
		let at = |minutes: i64| now + chrono::Duration::minutes(minutes);

		let events = [
			make("later", "work", at(60), at(90), false, false),
			make("task:done", "tasks:list", at(10), at(20), false, true),
			make("past", "work", at(-60), at(-30), false, false),
			make("soon", "work", at(5), at(15), false, false),
			make("task:today", "tasks:list", at(0), at(0), true, false),
		];

		let ids: Vec<&str> = upcoming(events.iter(), now, 5)
			.iter()
			.map(|event| event.id.as_str())
			.collect();

		// The finished task and the event that is already over are dropped; an
		// all-day task is kept even though it has no hour of its own.
		assert_eq!(ids, vec!["task:today", "soon", "later"]);
	}

	#[test]
	fn upcoming_is_capped_at_the_limit() {
		fn make(id: &str, start: DateTime<Local>) -> Event {
			Event::new(id, "work", id, start, start + chrono::Duration::minutes(30))
		}

		let now = crate::clock::now();
		let at = |minutes: i64| now + chrono::Duration::minutes(minutes);
		let events = [make("a", at(10)), make("b", at(20)), make("c", at(30))];

		assert_eq!(upcoming(events.iter(), now, 2).len(), 2);
	}

	#[test]
	fn disabling_a_calendar_hides_its_events() {
		let mut settings = CalendarSettings::default();
		let store = Store::with_snapshot(sample_snapshot());

		assert_eq!(store.visible_events(&settings).count(), 5);

		settings.disabled.push("work".into());
		let remaining: Vec<_> = store
			.visible_events(&settings)
			.map(|event| event.title.as_str())
			.collect();

		assert!(!remaining.contains(&"Standup"));
		assert!(remaining.contains(&"Lunch"));
	}

	#[test]
	fn disabling_tasks_hides_both_all_day_and_timed_tasks() {
		let mut snapshot = sample_snapshot();
		let day = snapshot.day;
		snapshot.events.push(Event {
			all_day: true,
			..Event::new(
				"task:abc",
				"tasks:list",
				"File taxes",
				day.and_hms_opt(0, 0, 0)
					.unwrap()
					.and_local_timezone(Local)
					.unwrap(),
				day.and_hms_opt(0, 0, 0)
					.unwrap()
					.and_local_timezone(Local)
					.unwrap(),
			)
		});
		// A task with a time follows the same aggregate toggle.
		snapshot.events.push(Event::new(
			"task:def",
			"tasks:list",
			"Stand-up",
			day.and_hms_opt(9, 30, 0)
				.unwrap()
				.and_local_timezone(Local)
				.unwrap(),
			day.and_hms_opt(10, 0, 0)
				.unwrap()
				.and_local_timezone(Local)
				.unwrap(),
		));

		let store = Store::with_snapshot(snapshot);
		let mut settings = CalendarSettings::default();
		assert_eq!(
			store
				.visible_events(&settings)
				.filter(|e| e.is_task())
				.count(),
			2
		);

		settings.show_tasks = false;
		let tasks: Vec<_> = store
			.visible_events(&settings)
			.filter(|e| e.is_task())
			.map(|e| e.title.as_str())
			.collect();
		assert!(tasks.is_empty());
	}

	#[test]
	fn a_saved_task_color_is_put_back_on_the_list_and_its_events() {
		let mut snapshot = sample_snapshot();
		snapshot.calendars[2].id = "tasks:list".into();
		snapshot.calendars[2].color = colors::TASK;
		for event in &mut snapshot.events {
			if event.calendar_id == "tasks" {
				event.calendar_id = "tasks:list".into();
			}
		}

		let mut store = Store::with_snapshot(snapshot);
		let mut settings = CalendarSettings::default();
		let red = crate::hex::parse("#DC2127").unwrap();
		settings.set_task_color("tasks:list", Some(red));

		store.apply_task_colors(&settings);

		let list = store
			.calendars
			.iter()
			.find(|c| c.id == "tasks:list")
			.unwrap();
		assert_eq!(list.color, red);
		for event in store
			.events
			.iter()
			.filter(|e| e.calendar_id == "tasks:list")
		{
			assert_eq!(event.display_color(&settings, &store.calendars), red);
		}
	}

	#[test]
	fn a_task_list_without_a_saved_color_goes_back_to_google_blue() {
		let mut snapshot = sample_snapshot();
		snapshot.calendars[2].id = "tasks:list".into();
		snapshot.calendars[2].color = crate::hex::parse("#123456").unwrap();

		let mut store = Store::with_snapshot(snapshot);
		store.apply_task_colors(&CalendarSettings::default());

		let list = store
			.calendars
			.iter()
			.find(|c| c.id == "tasks:list")
			.unwrap();
		assert_eq!(list.color, colors::TASK);
	}

	#[test]
	fn habit_colors_stay_the_same_across_disk_cache_and_sync() {
		let temporary = tempfile::tempdir().unwrap();
		let path = temporary.path().join("calendar.sqlite3");
		let mut snapshot = sample_snapshot();
		let day = snapshot.day;
		let settings = CalendarSettings::default();
		snapshot.events.truncate(1);
		let habit = &mut snapshot.events[0];
		habit.details.habit = true;
		habit.details.color_id = None;
		// Google supplies the inherited calendar red; an older cache may
		// instead contain the purple already applied by the desktop app.
		habit.color = colors::HABIT;
		let id = habit.id.clone();
		let mut previous = Store::with_snapshot(empty_snapshot(day));
		previous.restore(Some(path.clone()));
		repository::seed(&path, &snapshot, &[snapshot.day], 0);
		previous.apply_snapshot(snapshot.clone());
		let mut store = Store::with_snapshot(empty_snapshot(day));
		store.apply_task_colors(&settings);
		store.restore(Some(path.clone()));
		assert_eq!(
			store
				.event(&id)
				.unwrap()
				.display_color(&settings, &store.calendars),
			colors::HABIT
		);
		snapshot.events[0].color = colors::event("4").unwrap();
		store.apply_snapshot(snapshot);
		// Render correctly even before any caller reapplies display settings.
		assert_eq!(
			store
				.event(&id)
				.unwrap()
				.display_color(&settings, &store.calendars),
			colors::HABIT
		);
	}

	#[test]
	fn habits_use_local_defaults_unless_google_has_an_explicit_color() {
		let mut event = sample_snapshot().events.remove(0);
		event.details.habit = true;
		let mut settings = CalendarSettings::default();
		event.color = colors::event("4").unwrap();
		event.details.color_id = None;
		assert_eq!(event.display_color(&settings, &[]), colors::HABIT);
		// The raw color stays as Google supplied it; only drawing follows
		// settings.
		assert_eq!(event.color, colors::event("4").unwrap());
		settings.set_habit_color(Some(colors::TASK));
		assert_eq!(event.display_color(&settings, &[]), colors::TASK);
		event.details.color_id = Some("4".into());
		// Even a stale cached rendered color cannot hide the Google override.
		assert_eq!(
			event.display_color(&settings, &[]),
			colors::event("4").unwrap()
		);
	}

	#[test]
	fn app_owned_colors_are_resolved_at_display_time() {
		let mut settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..CalendarSettings::default()
		};
		// The color Google gives an event on the Zenosyne calendar. It is what
		// an overlay reload puts back, and it must never be drawn for an
		// app-owned item.
		let calendar_red = colors::calendar("2").unwrap();

		let mut task = sample_snapshot().events.remove(0);
		task.calendar_id = "app".into();
		task.id = "scheduled-task".into();
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 0,
			metadata: Default::default(),
		});
		task.color = calendar_red;
		assert!(task.is_calendar_task());
		assert_eq!(
			task.display_color(&settings, &[]),
			settings.task_event_color()
		);

		let mut block = task.clone();
		block.details.task_data = None;
		block.all_day = false;
		block.color = calendar_red;
		assert_eq!(
			block.display_color(&settings, &[]),
			settings.time_block_color()
		);

		// An all-day event on the app's calendar is a plain event, drawn in
		// that calendar's color rather than the built-in event color.
		let mut all_day = block.clone();
		all_day.all_day = true;
		all_day.color = colors::DEFAULT_EVENT;
		let app = Calendar {
			id: "app".into(),
			name: CalendarSettings::APP_CALENDAR_NAME.into(),
			color: calendar_red,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		};
		assert_eq!(
			all_day.display_color(&settings, std::slice::from_ref(&app)),
			calendar_red
		);

		settings.set_task_event_color(Some(colors::HABIT));
		assert_eq!(task.display_color(&settings, &[]), colors::HABIT);
	}

	#[test]
	fn habit_names_follow_the_library_across_cached_days_and_stale_refreshes() {
		let mut library = crate::habits::Library::default();
		library
			.habits
			.push(crate::habits::Habit::new("read", "Read"));
		let mut snapshot = sample_snapshot();
		let mut occurrence = snapshot.events[1].clone();
		occurrence.details.habit = true;
		occurrence.details.habit_id = Some("read".into());
		occurrence.title = "Stale Google title".into();
		let mut planned = occurrence.clone();
		planned.details = Details::default();
		planned.details.task_data = Some(crate::task_db::TaskData {
			id: 42,
			metadata: crate::timeblocking::Metadata {
				habit_id: Some("read".into()),
				..Default::default()
			},
		});
		planned.completed = true;
		planned.details.recurring_event_id = Some("planned-series".into());
		snapshot.events = vec![occurrence.clone(), planned.clone()];
		let mut store = Store::with_snapshot(snapshot.clone());

		library.habit_mut("read").unwrap().name = "Read a book 📖".into();
		store.apply_habit_names(&library);
		for event in store.events.iter() {
			assert_eq!(event.title, "Read a book 📖");
		}
		// A refresh with Google's old copied summary must not restore that name.
		store.apply_snapshot(snapshot);
		store.apply_habit_names(&library);
		assert!(
			store
				.events
				.iter()
				.all(|event| event.title == "Read a book 📖")
		);
		let mut missing = occurrence;
		missing.details.habit_id = Some("missing".into());
		library.name_event(&mut missing);
		assert_eq!(missing.title, "Stale Google title");
	}

	#[test]
	fn a_planned_habit_keeps_its_identity_and_storage_type() {
		let settings = CalendarSettings::default();
		let mut planned = sample_snapshot().events.remove(0);
		planned.details = Details::default();
		planned.details.task_data = Some(crate::task_db::TaskData {
			id: 42,
			metadata: crate::timeblocking::Metadata {
				habit_id: Some("read".into()),
				..Default::default()
			},
		});
		assert!(planned.is_calendar_task());
		assert!(planned.is_habit());
		assert_eq!(planned.linked_habit_id(), Some("read"));
		assert_eq!(planned.kind(&settings, &[]), EventKind::Habit);
		assert_eq!(
			planned.display_color(&settings, &[]),
			settings.habit_color()
		);
		planned
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.habit_id = None;
		assert!(!planned.is_habit());
		assert_eq!(planned.kind(&settings, &[]), EventKind::ScheduledTask);
	}

	#[test]
	fn a_color_picked_for_an_event_beats_its_kinds_color() {
		let settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..CalendarSettings::default()
		};
		let banana = colors::event("5").unwrap();
		let mut base = sample_snapshot().events.remove(0);
		base.calendar_id = "app".into();
		base.all_day = false;
		base.details.color_id = Some("5".into());

		let mut scheduled_task = base.clone();
		scheduled_task.details.task_data = Some(crate::task_db::TaskData {
			id: 0,
			metadata: Default::default(),
		});
		assert!(scheduled_task.is_calendar_task());

		let mut habit = base.clone();
		habit.details.habit = true;

		let block = base.clone();

		for event in [&scheduled_task, &habit, &block] {
			assert_eq!(event.display_color(&settings, &[]), banana);
		}

		// Sleep is the one kind that keeps its own color.
		let mut night = base;
		night.details.sleep = Some(sleep::Record {
			wake_date: night.end.date_naive(),
			automatic: false,
			estimated_start: false,
			estimated_end: false,
			went_to_bed: false,
			woke_by_alarm: false,
		});
		assert_eq!(night.display_color(&settings, &[]), settings.sleep_color());
	}

	#[test]
	fn plain_events_always_take_their_calendars_color() {
		let mut settings = CalendarSettings::default();
		let green = colors::calendar("8").unwrap();
		let work = Calendar {
			id: "work".into(),
			name: "Work".into(),
			color: green,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		};
		let mut event = sample_snapshot().events.remove(0);
		event.calendar_id = "work".into();
		event.details.color_id = None;
		// A placeholder written before the calendar was known, as a freshly
		// created or refreshed event can carry.
		event.color = colors::DEFAULT_EVENT;
		let calendars = std::slice::from_ref(&work);
		assert_eq!(event.display_color(&settings, calendars), green);
		assert_eq!(
			EventKind::External.chip(&event, &settings, calendars).1,
			green
		);

		// A local override of the calendar's color wins over Google's.
		let red = colors::calendar("2").unwrap();
		settings
			.calendar_colors
			.insert("work".into(), crate::hex::HexColor(red));
		assert_eq!(event.display_color(&settings, calendars), red);

		// A Google color set on the event itself still wins.
		event.details.color_id = Some("5".into());
		assert_eq!(
			event.display_color(&settings, calendars),
			colors::event("5").unwrap()
		);
	}

	#[test]
	fn real_calendars_keep_the_color_google_gave_them() {
		let mut store = Store::with_snapshot(sample_snapshot());
		let before = store.calendars[0].color;

		store.apply_task_colors(&CalendarSettings::default());

		assert_eq!(store.calendars[0].color, before);
	}

	#[test]
	fn a_read_only_token_is_explained_as_a_reconnect() {
		let scope = describe_task_write_error(google::GoogleError::from_status(
			"Google Tasks",
			403,
			"Request had insufficient authentication scopes.",
		));
		assert!(scope.to_string().contains("Reconnect"));
		// The friendlier message keeps the original kind.
		assert_eq!(scope.kind, google::Kind::MissingScope);
		assert_eq!(
			describe_task_write_error(google::GoogleError::transport("", "Network down"))
				.to_string(),
			"Network down"
		);
	}

	#[test]
	fn today_heading_says_today() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		assert!(day_heading(day, day).starts_with("Today"));
		assert!(!day_heading(day, day.succ_opt().unwrap()).contains("Today"));
	}

	#[test]
	fn the_day_boundary_follows_the_end_of_day_setting() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
		let at = |hour, minute| {
			day.and_hms_opt(hour, minute, 0)
				.unwrap()
				.and_local_timezone(Local)
				.single()
				.unwrap()
		};

		// Midnight: the date is simply today's, all day long.
		assert_eq!(day_at(at(0, 30), 0), day);
		assert_eq!(day_at(at(23, 30), 0), day);

		// A 3am boundary keeps the small hours on the day that is ending.
		assert_eq!(day_at(at(1, 0), 3), day.pred_opt().unwrap());
		assert_eq!(day_at(at(2, 59), 3), day.pred_opt().unwrap());
		assert_eq!(day_at(at(3, 0), 3), day);
		assert_eq!(day_at(at(23, 0), 3), day);
	}

	#[test]
	fn zoom_stays_inside_the_readable_range() {
		let mut store = Store::new(0);
		store.zoom(100.0);
		assert_eq!(store.hour_height, MAX_HOUR_HEIGHT);
		store.zoom(0.001);
		assert_eq!(store.hour_height, MIN_HOUR_HEIGHT);
		store.zoom(0.0);
		assert_eq!(store.hour_height, MIN_HOUR_HEIGHT);
	}

	#[test]
	fn stepping_in_and_back_out_lands_exactly_on_the_default() {
		let mut store = Store::new(0);
		for _ in 0..3 {
			store.zoom(ZOOM_STEP);
		}
		for _ in 0..3 {
			store.zoom(1.0 / ZOOM_STEP);
		}
		assert_eq!(store.hour_height, DEFAULT_HOUR_HEIGHT);
	}

	#[test]
	fn reset_zoom_returns_to_the_default() {
		let mut store = Store::new(0);
		store.zoom(2.0);
		assert_eq!(store.zoom_ratio(), 2.0);
		store.reset_zoom();
		assert_eq!(store.hour_height, DEFAULT_HOUR_HEIGHT);
		assert_eq!(store.zoom_ratio(), 1.0);
	}

	#[test]
	fn the_month_grid_starts_on_a_monday_and_covers_the_whole_month() {
		// October 2026 starts on a Thursday and has 31 days.
		let month = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let grid = month_grid(month, FirstDayOfWeek::Monday);

		assert_eq!(grid.len() % 7, 0, "the grid has to be whole weeks");
		assert_eq!(grid[0].weekday(), chrono::Weekday::Mon);
		assert_eq!(grid[0], NaiveDate::from_ymd_opt(2026, 9, 28).unwrap());
		assert_eq!(
			grid.last().unwrap(),
			&NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
		);

		// Every day of the month is present exactly once.
		for day in 1..=31 {
			let date = NaiveDate::from_ymd_opt(2026, 10, day).unwrap();
			assert_eq!(grid.iter().filter(|d| **d == date).count(), 1);
		}
	}

	#[test]
	fn the_month_grid_is_only_as_tall_as_it_has_to_be() {
		// February 2027 starts on a Monday and has 28 days: exactly four weeks.
		let month = NaiveDate::from_ymd_opt(2027, 2, 1).unwrap();
		assert_eq!(month_grid(month, FirstDayOfWeek::Monday).len(), 28);

		// August 2026 starts on a Saturday and has 31 days, so it needs six.
		let month = NaiveDate::from_ymd_opt(2026, 8, 1).unwrap();
		assert_eq!(month_grid(month, FirstDayOfWeek::Monday).len(), 42);
		// With Saturday first that same month opens on its first cell.
		assert_eq!(month_grid(month, FirstDayOfWeek::Saturday).len(), 35);
	}

	#[test]
	fn the_month_grid_and_labels_follow_the_first_day_of_the_week() {
		// October 2026 starts on a Thursday.
		let month = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		for (first_day, weekday, start, labels) in [
			(
				FirstDayOfWeek::Sunday,
				chrono::Weekday::Sun,
				(9, 27),
				["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
			),
			(
				FirstDayOfWeek::Monday,
				chrono::Weekday::Mon,
				(9, 28),
				["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
			),
			(
				FirstDayOfWeek::Saturday,
				chrono::Weekday::Sat,
				(9, 26),
				["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"],
			),
		] {
			let grid = month_grid(month, first_day);
			assert_eq!(grid.len() % 7, 0);
			assert_eq!(grid[0].weekday(), weekday);
			assert_eq!(
				grid[0],
				NaiveDate::from_ymd_opt(2026, start.0, start.1).unwrap()
			);
			assert_eq!(first_day.short_labels(), labels);
			assert_eq!(first_day.initials()[0], &labels[0][..1]);
			for day in 1..=31 {
				let date = NaiveDate::from_ymd_opt(2026, 10, day).unwrap();
				assert_eq!(grid.iter().filter(|d| **d == date).count(), 1);
			}
		}
	}

	#[test]
	fn two_weeks_start_with_the_week_holding_the_anchor() {
		let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
		for (anchor, first_day, start) in [
			// A Thursday.
			(date(10, 29), FirstDayOfWeek::Sunday, date(10, 25)),
			(date(10, 29), FirstDayOfWeek::Monday, date(10, 26)),
			(date(10, 29), FirstDayOfWeek::Saturday, date(10, 24)),
			// The first day itself stays put.
			(date(10, 25), FirstDayOfWeek::Sunday, date(10, 25)),
			(date(10, 26), FirstDayOfWeek::Monday, date(10, 26)),
			(date(10, 24), FirstDayOfWeek::Saturday, date(10, 24)),
			// The last day of the week still belongs to it.
			(date(10, 31), FirstDayOfWeek::Sunday, date(10, 25)),
			(date(11, 1), FirstDayOfWeek::Monday, date(10, 26)),
			(date(10, 30), FirstDayOfWeek::Saturday, date(10, 24)),
		] {
			let days = two_week_dates(anchor, first_day);
			assert_eq!(days.len(), 14);
			assert_eq!(days[0], start, "{anchor} with {first_day}");
			assert_eq!(days[13], start + chrono::Duration::days(13));
		}
	}

	#[test]
	fn the_first_day_of_the_week_defaults_to_sunday_and_round_trips() {
		let settings: crate::config::Config = toml::from_str("[calendar]\n").unwrap();
		assert_eq!(settings.calendar.first_day_of_week, FirstDayOfWeek::Sunday);
		for first_day in FirstDayOfWeek::ALL {
			let parsed: crate::config::Config = toml::from_str(&format!(
				"[calendar]\nfirst_day_of_week = '{}'\n",
				first_day.name()
			))
			.unwrap();
			assert_eq!(parsed.calendar.first_day_of_week, first_day);
			assert_eq!(FirstDayOfWeek::parse(first_day.name()), Some(first_day));
		}
	}

	#[test]
	fn the_month_heading_spells_the_month_and_year() {
		let month = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		assert_eq!(month_heading(month), "October 2026");
		assert_eq!(
			first_of_month(NaiveDate::from_ymd_opt(2026, 10, 17).unwrap()),
			month
		);
	}

	#[test]
	fn moving_the_day_drops_the_events_that_belonged_to_the_old_one() {
		let mut store = Store::with_snapshot(sample_snapshot());
		let today = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		assert!(!store.events.is_empty());

		let next = today.succ_opt().unwrap();
		store.set_day(next, today);

		assert_eq!(store.day, next);
		assert!(
			store.events.is_empty(),
			"the old day's events must not linger"
		);
		assert!(!store.follow_today, "a moved day no longer follows today");

		store.set_day(today, today);
		assert!(
			store.follow_today,
			"back on today, the view follows it again"
		);
	}

	#[test]
	fn stepping_back_to_a_day_reads_its_confirmed_events() {
		let temporary = tempfile::tempdir().unwrap();
		let path = temporary.path().join("calendar.sqlite3");
		let snapshot = sample_snapshot();
		repository::seed(&path, &snapshot, &[snapshot.day], 0);
		let mut store = Store::with_snapshot(snapshot);
		store.restore(Some(path));
		let today = store.day;
		let parked = store.events.len();
		assert!(parked > 0);

		store.set_day(today.succ_opt().unwrap(), today);
		assert!(store.events.is_empty());

		store.set_day(today, today);
		assert_eq!(
			store.events.len(),
			parked,
			"the cached day should come back"
		);
	}

	/// A snapshot with nothing in it, standing in for a run that has not
	/// synced yet.
	fn empty_snapshot(day: NaiveDate) -> Snapshot {
		Snapshot {
			revision: 0,
			calendars: Vec::new(),
			events: Vec::new(),
			day,
			fetched_at: crate::clock::now(),
			notice: None,
		}
	}

	/// The standup in the sample day, and a time an hour later.
	fn standup_and_later() -> (Store, DateTime<Local>, DateTime<Local>) {
		let store = Store::with_snapshot(sample_snapshot());
		let event = store.event("standup").unwrap();
		let start = event.start + chrono::Duration::hours(1);
		let end = event.end + chrono::Duration::hours(1);
		(store, start, end)
	}

	#[test]
	fn a_dragged_time_moves_the_chip_and_marks_it_pending() {
		let (mut store, start, end) = standup_and_later();

		assert!(store.begin_time_change("standup", start, end));

		let event = store.event("standup").unwrap();
		assert_eq!(event.start, start);
		assert_eq!(event.end, end);
		assert_eq!(store.pending_time("standup").map(|p| p.start), Some(start));
	}

	#[test]
	fn confirming_a_drag_makes_the_chip_final() {
		let (mut store, start, end) = standup_and_later();
		store.begin_time_change("standup", start, end);

		store.confirm_time_change("standup");

		assert!(store.pending_time("standup").is_none());
		assert_eq!(store.event("standup").unwrap().start, start);
	}

	#[test]
	fn a_refused_drag_puts_the_old_time_back() {
		let (mut store, start, end) = standup_and_later();
		let before = store.event("standup").unwrap().start;
		store.begin_time_change("standup", start, end);

		store.fail_time_change("standup");

		assert!(store.pending_time("standup").is_none());
		assert_eq!(store.event("standup").unwrap().start, before);
	}

	#[test]
	fn a_second_drag_on_a_pending_event_is_refused() {
		let (mut store, start, end) = standup_and_later();
		assert!(store.begin_time_change("standup", start, end));

		// A second drag would race the first write, so it is turned away.
		assert!(!store.begin_time_change("standup", start, end));
		assert!(store.begin_time_change("lunch", start, end));
	}

	#[test]
	fn a_sync_does_not_snap_a_pending_chip_back() {
		let (mut store, start, end) = standup_and_later();
		store.begin_time_change("standup", start, end);

		// Google has not processed the write yet, so the snapshot still carries
		// the old time. The pending time has to win.
		store.apply_snapshot(sample_snapshot());

		assert_eq!(store.event("standup").unwrap().start, start);
		assert_eq!(store.event("standup").unwrap().end, end);
	}

	#[test]
	fn a_new_draft_starts_as_an_event() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
		let start = day
			.and_hms_opt(9, 0, 0)
			.unwrap()
			.and_local_timezone(Local)
			.unwrap();
		let draft = Draft::new("personal".into(), start, start + chrono::Duration::hours(1));
		assert_eq!(draft.kind, DraftKind::Event);
	}

	#[test]
	fn a_drag_on_an_unknown_event_is_refused() {
		let (mut store, start, end) = standup_and_later();
		assert!(!store.begin_time_change("nobody", start, end));
	}

	#[test]
	fn a_refused_drag_restores_confirmed_data_after_navigation() {
		let temporary = tempfile::tempdir().unwrap();
		let path = temporary.path().join("calendar.sqlite3");
		let (mut store, start, end) = standup_and_later();
		repository::seed(&path, &store.snapshot().unwrap(), &[store.day], 0);
		store.restore(Some(path));
		let day = store.day;
		store.begin_time_change("standup", start, end);

		// The user steps to another day while the write is in flight.
		store.set_day(day.succ_opt().unwrap(), day);
		store.fail_time_change("standup");

		// Coming back paints the old time, not the one Google refused.
		store.set_day(day, day);
		assert_ne!(store.event("standup").unwrap().start, start);
	}
	#[test]
	fn the_end_only_moves_when_the_start_date_goes_past_it() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let (start, end) = (at_clock(day(10), 9, 0), at_clock(day(12), 10, 30));
		let mut draft = timed_draft(start, end);

		// Earlier, or later but still before the end: the end stays put.
		for date in ["2026-11-08", "2026-11-12"] {
			draft.set_date_text(date.into());
			assert_eq!(draft.end, end, "{date}");
			assert_eq!(draft.end_date_text, "2026-11-12");
		}

		// Past the end: the end follows, and the event keeps its length.
		let mut draft = timed_draft(start, end);
		draft.set_date_text("2026-11-15".into());
		assert_eq!(draft.start, at_clock(day(15), 9, 0));
		assert_eq!(draft.end, at_clock(day(17), 10, 30));
		assert_eq!(draft.end_date_text, "2026-11-17");
	}

	#[test]
	fn a_later_clock_on_the_end_day_counts_as_going_past_the_end() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut draft = timed_draft(at_clock(day(10), 14, 0), at_clock(day(12), 13, 0));
		draft.set_date_text("2026-11-12".into());
		assert_eq!(draft.start, at_clock(day(12), 14, 0));
		assert_eq!(draft.end, at_clock(day(14), 13, 0));
	}

	#[test]
	fn starting_now_moves_the_end_only_once_the_start_has_gone_past_it() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut draft = timed_draft(at_clock(day(6), 9, 0), at_clock(day(6), 9, 45));
		draft.start_at("09:20".into());
		assert_eq!(draft.start, at_clock(day(6), 9, 20));
		assert_eq!(draft.end, at_clock(day(6), 9, 45));
		draft.start_at("23:50".into());
		assert_eq!(draft.start, at_clock(day(6), 23, 50));
		assert_eq!(draft.end, at_clock(day(7), 0, 15));
		assert_eq!(draft.start_text, "23:50");
		assert_eq!(draft.end_text, "00:15");
		assert_eq!(draft.end_date_text, "2026-11-07");
	}

	#[test]
	fn an_all_day_event_may_start_on_its_last_day_without_moving_the_end() {
		let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
		let mut draft = timed_draft(at_clock(day(6), 9, 0), at_clock(day(6), 10, 0));
		draft.set_all_day(true);
		draft.set_end_date_text("2026-11-08".into());
		draft.set_date_text("2026-11-08".into());
		assert_eq!(draft.end, at_clock(day(9), 0, 0));
		assert_eq!(draft.end_date_text, "2026-11-08");
	}

	#[test]
	fn editing_event_dates_keeps_the_other_endpoint_and_clock_times() {
		let mut event = sample_snapshot().events.remove(1);
		event.start = at_clock(NaiveDate::from_ymd_opt(2026, 10, 29).unwrap(), 22, 0);
		event.end = at_clock(NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(), 7, 30);
		let mut draft = EditDraft::from_event(&event);
		assert_eq!(draft.end_date_text, "2026-10-30");
		draft.set_date_text("2026-10-28".into());
		assert_eq!(draft.end, event.end);
		assert_eq!(draft.start.time(), event.start.time());
		let start = draft.start;
		draft.set_end_date_text("2026-11-01".into());
		assert_eq!(draft.start, start);
		assert_eq!(draft.end.date_naive().to_string(), "2026-11-01");
		assert_eq!(draft.end.time(), event.end.time());
	}

	#[test]
	fn an_events_recurrence_is_loaded_into_the_shared_editor_and_written_back() {
		let mut event = sample_snapshot().events.remove(1);
		event.details.recurrence = vec!["RRULE:FREQ=WEEKLY;BYDAY=MO,WE".into()];
		let draft = EditDraft::from_event(&event);
		assert_eq!(
			draft.rule.summary(event.start.date_naive()),
			"Weekly on Mon, Wed"
		);
		assert_eq!(
			draft.recurrence_lines().unwrap(),
			vec!["RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE".to_owned()]
		);
	}

	#[test]
	fn a_new_event_defaults_to_not_repeating_and_can_turn_repeating_on() {
		let start = at_clock(NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
		let mut draft = timed_draft(start, start + chrono::Duration::minutes(30));
		assert!(draft.recurrence_lines().unwrap().is_empty());
		draft.rule.apply_action(
			crate::recurrence::Action::Repeat(crate::recurrence::RepeatMode::Daily),
			start.date_naive(),
		);
		assert_eq!(
			draft.recurrence_lines().unwrap(),
			vec!["RRULE:FREQ=DAILY;INTERVAL=1".to_owned()]
		);
	}

	#[test]
	fn a_task_repeating_with_its_block_is_drawn_in_the_block_only() {
		let mut snapshot = sample_snapshot();
		let mut block = snapshot
			.events
			.iter()
			.find(|event| event.id == "standup")
			.unwrap()
			.clone();
		block.id = "standup_1".into();
		block.details.recurring_event_id = Some("standup".into());
		let mut task = block.clone();
		task.id = "routine_1".into();
		task.title = "Routine".into();
		task.details.recurring_event_id = Some("routine".into());
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 100,
			metadata: crate::timeblocking::Metadata {
				// Google copies the first day's key to every occurrence.
				block: Some(format!("{}/standup_0", block.calendar_id)),
				block_series: Some(format!("{}/standup", block.calendar_id)),
				minutes: 15,
				..Default::default()
			},
		});
		let settings = CalendarSettings {
			app_calendar: Some(block.calendar_id.clone()),
			..Default::default()
		};
		snapshot.events.retain(|event| event.id != "standup");
		snapshot.events.push(block);
		snapshot.events.push(task);
		let store = Store::with_snapshot(snapshot);
		let timed: Vec<&str> = store
			.timed_events(&settings)
			.map(|event| event.id.as_str())
			.collect();
		assert!(timed.contains(&"standup_1"));
		assert!(!timed.contains(&"routine_1"), "{timed:?}");
	}

	#[test]
	fn a_range_of_timed_events_matches_asking_day_by_day() {
		let snapshot = sample_snapshot();
		let day = snapshot.day;
		let store = Store::with_snapshot(snapshot);
		// Makes the work events time blocks, so the block check runs too.
		let settings = CalendarSettings {
			app_calendar: Some("work".into()),
			..Default::default()
		};
		let days: Vec<NaiveDate> = (-1..=2)
			.map(|offset| day + chrono::Duration::days(offset))
			.collect();
		let ids = |events: &[&Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
		let batched = store.timed_events_on_days(&days, &settings);
		assert_eq!(batched.len(), days.len());
		for (&day, events) in days.iter().zip(&batched) {
			assert_eq!(ids(events), ids(&store.timed_events_on(day, &settings)));
		}
		assert!(batched.iter().any(|events| !events.is_empty()));
	}

	#[test]
	fn deadline_markers_for_a_range_are_each_days_markers_together() {
		let mut snapshot = sample_snapshot();
		let day = snapshot.day;
		let mut task = snapshot.events[0].clone();
		task.id = "task-with-deadline".into();
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 1,
			metadata: crate::timeblocking::Metadata {
				deadline: Some(deadline::Deadline {
					date: day + chrono::Duration::days(1),
					time: None,
					each: None,
				}),
				..Default::default()
			},
		});
		assert!(task.is_task());
		snapshot.events.push(task);
		let task = snapshot.events.len() - 1;
		// A second copy of the task under the same id is not marked twice.
		snapshot.events.push(snapshot.events[task].clone());
		let store = Store::with_snapshot(snapshot);
		let settings = CalendarSettings::default();
		let all = store.deadline_markers(&settings);
		assert_eq!(all.len(), 1);
		let days: Vec<NaiveDate> = (0..3)
			.map(|offset| day + chrono::Duration::days(offset))
			.collect();
		let per_day: Vec<String> = days
			.iter()
			.flat_map(|&day| store.deadline_markers_on(day, &settings))
			.map(|marker| marker.id)
			.collect();
		assert_eq!(per_day, vec![all[0].id.clone()]);
		assert!(store.deadline_markers_on(day, &settings).is_empty());
	}
}

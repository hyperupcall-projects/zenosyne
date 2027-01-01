//! Reading the calendar again, and asking Google for what is missing from it.

use super::*;

/// Re-syncs when the day in view has rolled over at the configured boundary.
///
/// The day ends at the configured hour, not at midnight, so a 3am boundary
/// keeps the small hours on the day that is ending. When the boundary passes,
/// the events in hand are for the wrong day and have to be pulled again.
///
/// Only the day that is following today rolls over; once the user has navigated
/// to another day, the boundary passing must not pull them back to today.
pub(super) fn refresh_day(state: &mut State) -> Task<Message> {
	if !state.calendar.follow_today {
		return Task::none();
	}

	let day = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	let displayed = if state.range_view_active() {
		state.week_anchor
	} else {
		state.day_dates()[0]
	};
	if day != displayed {
		state.calendar.set_day(day, day);
		if state.range_view_active() {
			state.week_anchor = day;
		} else {
			state.day_columns_start = day;
		}
		return show_calendar(state);
	}
	Task::none()
}

pub(crate) fn refresh_week_after_write(state: &mut State) -> Task<Message> {
	let overlay = crate::local_poll::refresh_calendar(state);
	state.task_operations.revision += 1;
	Task::batch([
		overlay,
		Task::done(Message::Calendar(CalendarMessage::CalendarSyncRequested)),
	])
}

pub(super) fn reconcile_completed_task(state: &mut State) -> Task<Message> {
	let completed_key = state.config.task_work.active().and_then(|session| {
		state
			.calendar
			.events
			.iter()
			.any(|event| {
				event.is_task()
					&& event.completed
					&& crate::timeblocking::task_key(event) == session.task_key
			})
			.then(|| session.task_key.clone())
	});
	if let Some(key) = completed_key {
		let now = crate::clock::utc_now();
		state.config.task_work.stop(&key, now);
		state.work_tracking.work_now = Some(now);
		queue_save(state)
	} else {
		Task::none()
	}
}

/// Remembers the id of the app-owned Zenosyne calendar from a fresh calendar
/// list, so time blocks and scheduled tasks are recognized even after the id
/// changes (a re-created calendar, or a different account). Returns whether the
/// id changed and needs saving.
pub(super) fn remember_app_calendar(state: &mut State, snapshot: &calendar::Snapshot) -> bool {
	let app = |calendar: &&calendar::Calendar| {
		!calendar.is_task_list()
			&& crate::config::CalendarSettings::is_app_calendar_name(&calendar.name)
	};
	let found = snapshot.calendars.iter().find(app);
	match found {
		Some(app) if state.config.calendar.app_calendar.as_deref() != Some(app.id.as_str()) => {
			state.config.calendar.app_calendar = Some(app.id.clone());
			true
		}
		_ => false,
	}
}

fn read_calendar_range(state: &mut State) {
	if state.range_view_active() {
		let days = state.calendar_dates();
		state.calendar.select_range(&days);
	} else {
		state.calendar.select_range(&state.day_dates());
	}
}

fn uncovered_calendar_days(state: &State) -> Vec<chrono::NaiveDate> {
	let days = if state.range_view_active() {
		state.calendar_dates()
	} else {
		state.day_dates()
	};
	days.into_iter()
		.filter(|&day| !state.calendar.is_covered(day))
		.collect()
}

pub(super) fn show_calendar(state: &mut State) -> Task<Message> {
	read_calendar_range(state);
	if !state.calendar.is_signed_in() {
		return Task::none();
	}
	let missing = uncovered_calendar_days(state);
	if missing.is_empty() {
		state.calendar_fetch_pending.clear();
		return Task::none();
	}
	state.calendar_fetch_pending = missing;
	sync_calendar(state)
}

pub(super) fn fetch_pending_calendar_days(
	state: &mut State,
	fetched: &[chrono::NaiveDate],
) -> Task<Message> {
	if state.panel_day_wanted {
		return sync_calendar(state);
	}
	let pending = std::mem::take(&mut state.calendar_fetch_pending);
	// Only navigation to dates outside the completed request needs a follow-up.
	// A successful, genuinely empty day must not start an endless fetch loop.
	if pending.iter().any(|day| !fetched.contains(day)) {
		show_calendar(state)
	} else {
		Task::none()
	}
}

pub(super) fn auto_sync_calendar(state: &mut State) -> Task<Message> {
	if state
		.calendar
		.sync_due(config::CalendarSettings::REFRESH_EVERY, crate::clock::now())
	{
		sync_calendar(state)
	} else {
		show_calendar(state)
	}
}

pub(super) fn sync_calendar(state: &mut State) -> Task<Message> {
	read_calendar_range(state);
	if !state.calendar.is_signed_in()
		|| state.calendar.is_busy()
		|| state.calendar.pending_move.is_some()
		|| state.calendar.events.iter().any(|event| {
			event.details.sleep.is_some() && state.calendar.pending_time(&event.id).is_some()
		})
		|| !state.task_operations.busy.is_empty()
		|| state
			.calendar
			.edit_draft
			.as_ref()
			.is_some_and(|d| d.sleep.is_some() && d.saving)
	{
		return Task::none();
	}

	// The range's own pending days wait for the panel's day, not the other way.
	let panel_day = std::mem::take(&mut state.panel_day_wanted);
	if !panel_day {
		state.calendar_fetch_pending.clear();
	}
	state.calendar.sync = SyncState::Syncing;
	state.calendar.error = None;

	let settings = state.config.calendar.clone();
	let day = state.calendar.day;
	let revision = state.task_operations.revision;
	if state.range_view_active() && !panel_day {
		let anchor = state.week_anchor;
		let dates = state.calendar_dates();
		let fetched_dates = dates.clone();
		return blocking::run(move || calendar::sleep::sync(&settings, anchor, &fetched_dates))
			.map(move |result| {
				Message::Calendar(CalendarMessage::CalendarRangeSynced(
					revision,
					dates.clone(),
					result,
				))
			});
	}
	// The day view's other columns come along in the same fetch.
	let dates = if state.range_view_active() {
		vec![day]
	} else {
		state.day_dates()
	};
	blocking::run(move || calendar::sleep::sync(&settings, day, &dates))
		.map(move |result| Message::Calendar(CalendarMessage::CalendarSyncedAt(revision, result)))
}

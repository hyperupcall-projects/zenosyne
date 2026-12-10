//! Per-event visibility in Zenosyne's calendar views.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;

use super::{Event, event_overlaps_day, range_bounds};

pub const HELP: &str = "Hide this event from the calendar until you unhide it in View → Other.";

pub fn set(calendar: &str, id: &str, hidden: bool) -> Result<(), String> {
	let path = crate::task_db::path().ok_or("Cannot locate local data directory")?;
	set_at(&path, calendar, id, hidden)
}

pub fn set_at(
	path: &std::path::Path,
	calendar: &str,
	id: &str,
	hidden: bool,
) -> Result<(), String> {
	let mut db = crate::task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|error| error.to_string())?;
	write(&tx, calendar, id, hidden).map_err(|error| error.to_string())?;
	tx.commit().map_err(|error| error.to_string())
}

pub(super) fn write(
	db: &Connection,
	calendar: &str,
	id: &str,
	hidden: bool,
) -> rusqlite::Result<()> {
	// A pending move is displayed on the destination calendar, while its
	// metadata stays on the source until Google confirms the move.
	let source = db
		.query_row(
			"SELECT calendar_id FROM google_entities
		 WHERE event_id=?2 AND sending_since IS NOT NULL
		   AND json_extract(event,'$.calendar_id')=?1 AND calendar_id<>?1",
			params![calendar, id],
			|row| row.get::<_, String>(0),
		)
		.optional()?;
	let calendar = source.as_deref().unwrap_or(calendar);
	if hidden {
		db.execute(
			"INSERT INTO event_metadata(calendar_id,event_id,hidden) VALUES(?1,?2,'true')
			 ON CONFLICT(calendar_id,event_id) DO UPDATE SET hidden='true' WHERE hidden<>'true'",
			params![calendar, id],
		)?;
	} else {
		db.execute(
			"DELETE FROM event_metadata WHERE calendar_id=?1 AND event_id=?2",
			params![calendar, id],
		)?;
	}
	Ok(())
}

pub(super) fn move_metadata(
	db: &Connection,
	source: &str,
	destination: &str,
	id: &str,
) -> rusqlite::Result<()> {
	db.execute(
		"INSERT INTO event_metadata(calendar_id,event_id,hidden)
		 SELECT ?2,event_id,hidden FROM event_metadata WHERE calendar_id=?1 AND event_id=?3
		 ON CONFLICT(calendar_id,event_id) DO UPDATE SET hidden=excluded.hidden",
		params![source, destination, id],
	)?;
	db.execute(
		"DELETE FROM event_metadata WHERE calendar_id=?1 AND event_id=?2",
		params![source, id],
	)?;
	Ok(())
}

pub(super) fn apply(db: &Connection, events: &mut [Event]) -> rusqlite::Result<()> {
	let mut query = db.prepare(
		"SELECT calendar_id,event_id FROM event_metadata WHERE hidden='true'
		 UNION ALL
		 SELECT json_extract(e.event,'$.calendar_id'),m.event_id
		 FROM event_metadata m JOIN google_entities e USING(calendar_id,event_id)
		 WHERE m.hidden='true' AND e.sending_since IS NOT NULL AND e.event IS NOT NULL",
	)?;
	let mut hidden = HashMap::<String, HashSet<String>>::new();
	for row in query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))? {
		let (calendar, id) = row?;
		hidden.entry(calendar).or_default().insert(id);
	}
	for event in events {
		event.details.hidden = hidden
			.get(&event.calendar_id)
			.is_some_and(|ids| ids.contains(&event.id));
	}
	Ok(())
}

/// Hidden events overlapping the dates shown, regardless of source or search filters.
pub fn in_view<'a>(
	events: &'a [Event],
	dates: &[NaiveDate],
	day_start_hour: u32,
) -> Vec<&'a Event> {
	let bounds = range_bounds(dates, day_start_hour);
	let mut hidden: Vec<_> = events
		.iter()
		.filter(|event| event.details.hidden)
		.filter(|event| {
			bounds
				.iter()
				.any(|&(day, times)| event_overlaps_day(event, day, || times))
		})
		.collect();
	hidden.sort_by_key(|event| event.start);
	hidden
}

pub(crate) fn migrate(db: &Connection) -> rusqlite::Result<()> {
	#[derive(Deserialize)]
	struct LegacyHide {
		calendar_id: String,
		id: String,
		hidden_on: NaiveDate,
	}

	let tx = rusqlite::Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
	let legacy: Option<String> = tx
		.query_row(
			"SELECT value FROM settings WHERE key='calendar.hidden_events'",
			[],
			|row| row.get(0),
		)
		.optional()?;
	let Some(legacy) = legacy else {
		return Ok(());
	};
	let today = crate::clock::now().date_naive();
	if let Ok(entries) = serde_json::from_str::<Vec<LegacyHide>>(&legacy) {
		for entry in entries.into_iter().filter(|entry| entry.hidden_on == today) {
			write(&tx, &entry.calendar_id, &entry.id, true)?;
		}
	}
	tx.execute(
		"DELETE FROM settings WHERE key='calendar.hidden_events'",
		[],
	)?;
	tx.commit()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{self, Store, at_clock, repository};
	use crate::config::CalendarSettings;

	#[test]
	fn hidden_metadata_survives_midnight_and_source_refresh_and_can_be_cleared() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("events.sqlite3");
		let mut snapshot = calendar::sample_snapshot();
		let day = snapshot.day;
		let mut target = snapshot
			.events
			.iter()
			.find(|event| !event.is_task())
			.unwrap()
			.clone();
		target.start = at_clock(day, 9, 0);
		target.end = at_clock(day, 10, 0);
		let mut other_calendar = target.clone();
		other_calendar.calendar_id.push_str("-another");
		let mut other_occurrence = target.clone();
		other_occurrence.id.push_str("-another");
		snapshot.events = vec![target.clone(), other_calendar, other_occurrence];
		repository::seed(&path, &snapshot, &[day], 0);
		let _clock = crate::clock::freeze(at_clock(day, 23, 59).to_utc());
		let before = crate::local_changes::read(&path).unwrap().calendar;
		set_at(&path, &target.calendar_id, &target.id, true).unwrap();
		assert!(crate::local_changes::read(&path).unwrap().calendar > before);

		let _midnight = crate::clock::freeze(at_clock(day.succ_opt().unwrap(), 0, 0).to_utc());
		snapshot.events[0].title = "Refreshed title".into();
		repository::seed(&path, &snapshot, &[], 0);
		let read = || repository::read(&path, &[day], 0).unwrap().snapshot;
		let saved = read();
		let hidden = in_view(&saved.events, &[day], 0);
		assert_eq!(hidden.len(), 1);
		assert_eq!(hidden[0].title, "Refreshed title");
		assert_eq!(hidden[0].calendar_id, target.calendar_id);
		assert_eq!(hidden[0].id, target.id);

		set_at(&path, &target.calendar_id, &target.id, false).unwrap();
		assert!(in_view(&read().events, &[day], 0).is_empty());
	}

	#[test]
	fn upgrading_keeps_only_previous_hides_active_on_the_upgrade_date() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("events.sqlite3");
		let day = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
		let _clock = crate::clock::freeze(at_clock(day, 23, 59).to_utc());
		let old = serde_json::json!([
			{"calendar_id": "work", "id": "active", "hidden_on": day},
			{"calendar_id": "work", "id": "expired", "hidden_on": day.pred_opt().unwrap()}
		]);
		let mut db = crate::task_db::Database::open(&path).unwrap();
		db.connection()
			.execute(
				"INSERT INTO settings(key,value) VALUES('calendar.hidden_events',?1)",
				[old.to_string()],
			)
			.unwrap();
		db.connection()
			.execute_batch("PRAGMA user_version=22")
			.unwrap();
		drop(db);

		let mut db = crate::task_db::Database::open(&path).unwrap();
		let tx = db.connection();
		let rows = crate::settings::schema::EVENT_METADATA
			.select_all(tx)
			.unwrap();
		assert_eq!(
			rows,
			vec![
				serde_json::json!({
					"calendar_id": "work", "event_id": "active", "hidden": true
				})
				.as_object()
				.unwrap()
				.clone()
			]
		);
		assert!(
			!tx.query_row(
				"SELECT EXISTS(SELECT 1 FROM settings WHERE key='calendar.hidden_events')",
				[],
				|row| row.get::<_, bool>(0),
			)
			.unwrap()
		);
	}

	#[test]
	fn the_hidden_list_uses_the_visible_dates_and_includes_overlapping_events_once() {
		let snapshot = calendar::sample_snapshot();
		let start = snapshot.day;
		let day = |offset| start + chrono::Duration::days(offset);
		let timed = |id: &str, start, end| {
			let mut event = snapshot.events[0].clone();
			event.id = id.into();
			event.start = start;
			event.end = end;
			event.all_day = false;
			event.details.hidden = true;
			event
		};
		let overnight = timed(
			"overnight",
			at_clock(day(-1), 22, 0),
			at_clock(day(0), 4, 0),
		);
		let boundary = timed("boundary", at_clock(day(2), 1, 0), at_clock(day(2), 2, 0));
		let outside = timed("outside", at_clock(day(2), 3, 0), at_clock(day(2), 4, 0));
		let mut all_day = timed("all-day", at_clock(day(-1), 0, 0), at_clock(day(2), 0, 0));
		all_day.all_day = true;
		let events = [boundary, outside, overnight, all_day];
		let ids = |days: &[NaiveDate]| {
			in_view(&events, days, 3)
				.into_iter()
				.map(|event| event.id.as_str())
				.collect::<Vec<_>>()
		};
		assert_eq!(ids(&[day(0)]), ["all-day", "overnight"]);
		assert_eq!(ids(&[day(0), day(1)]), ["all-day", "overnight", "boundary"]);
		assert_eq!(ids(&[day(2)]), ["outside"]);
	}

	#[test]
	fn hiding_removes_timed_and_all_day_events_from_every_store_projection() {
		let mut snapshot = calendar::sample_snapshot();
		let event = snapshot
			.events
			.iter_mut()
			.find(|event| !event.all_day && !event.is_task())
			.unwrap();
		event.details.hidden = true;
		let event = event.clone();
		let mut all_day = event.clone();
		all_day.id.push_str("-all-day");
		all_day.all_day = true;
		snapshot.events.push(all_day.clone());
		let store = Store::with_snapshot(snapshot);
		let settings = CalendarSettings::default();
		let shown = |candidate: &Event| candidate.id == event.id || candidate.id == all_day.id;
		assert!(!store.visible_events(&settings).any(shown));
		assert!(!store.timed_events(&settings).any(shown));
		assert!(!store.all_day_events(&settings).any(shown));
		assert!(
			!store
				.timed_events_on(store.day, &settings)
				.into_iter()
				.any(shown)
		);
		assert!(
			!store.timed_events_on_days(&[store.day], &settings)[0]
				.iter()
				.any(|event| shown(event))
		);
		assert!(!store.all_day_events_on(store.day, &settings).any(shown));
		assert!(
			!store
				.task_list_events_on(store.day, &settings)
				.into_iter()
				.any(shown)
		);
		let mut draft = calendar::EditDraft::from_event(&event);
		draft.hidden = Some(false);
		assert!(!draft.changes(&event));
	}
}

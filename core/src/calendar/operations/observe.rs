//! Noticing when fetched data already holds a write, so its local copy can go.

use super::*;

/// What Google now holds for the item a `google_entities` row is about:
/// the event with the row's ID or, when Google has renamed it, the same item
/// under its new ID (see [`same_item`](crate::timeblocking::membership::same_item)).
///
/// Recording only that the old ID is gone would make the row delete the item
/// from any fetch that began before the rename (which has the old ID and not
/// the new one). The row carries the renamed item instead.
pub(super) fn observed<'a>(
	calendar: &str,
	id: &str,
	old: Option<&Event>,
	events: &'a [Event],
	day_start_hour: u32,
) -> Option<&'a Event> {
	let calendar = old.map_or(calendar, |e| e.calendar_id.as_str());
	if let Some(current) = events.iter().find(|e| {
		(e.id == id && e.calendar_id == calendar)
			|| (ids::is_stand_in(calendar) && old.map_or(id, |old| old.id.as_str()) == e.id)
	}) {
		return Some(current);
	}
	let old = old?;
	events
		.iter()
		.find(|e| crate::timeblocking::membership::same_item(old, e, day_start_hour))
		.or_else(|| {
			events
				.iter()
				.find(|e| first_occurrence(old, e, day_start_hour))
		})
}

/// Whether `event` is the occurrence a series' master `master` is shown as:
/// a write that made something a series is seen again as occurrences, none
/// of which has the master's ID.
fn first_occurrence(master: &Event, event: &Event, day_start_hour: u32) -> bool {
	use crate::timeblocking::membership::{original_start, planning_day};
	master.details.recurring_event_id.is_none()
		&& !master.details.recurrence.is_empty()
		&& event.calendar_id == master.calendar_id
		&& event.details.recurring_event_id.as_deref() == Some(master.id.as_str())
		&& planning_day(original_start(event), day_start_hour)
			== planning_day(master.start, day_start_hour)
}

/// Advance acknowledged projections only from a fetch that began after the
/// acknowledgement. Older concurrent fetches continue to see the newer row.
pub(in crate::calendar) fn observe_range(
	path: &std::path::Path,
	events: &[Event],
	first: NaiveDate,
	last: NaiveDate,
	fetched: DateTime<Local>,
	day_start_hour: u32,
	tasks_loaded: bool,
) -> Result<(), String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let aliases = read_overlay(&tx)?;
	let mut observations = events.to_vec();
	for event in &mut observations {
		if let Some(local) = aliases.local_id(&event.calendar_id, &event.id) {
			event.id = local;
		}
	}
	let events = observations.as_slice();
	let records = {
		let mut q = tx
			.prepare(
				"SELECT calendar_id,event_id,event,acknowledged_at FROM google_entities WHERE acknowledged_at IS NOT NULL",
			)
			.map_err(|e| e.to_string())?;
		q.query_map([], |r| {
			Ok((
				r.get::<_, String>(0)?,
				r.get::<_, String>(1)?,
				r.get::<_, Option<String>>(2)?,
				r.get::<_, String>(3)?,
			))
		})
		.map_err(|e| e.to_string())?
		.collect::<Result<Vec<_>, _>>()
		.map_err(|e| e.to_string())?
	};
	for (calendar, id, json, ack) in records {
		if !DateTime::parse_from_rfc3339(&ack).is_ok_and(|a| fetched > a) {
			continue;
		}
		let (calendar, id) = (calendar.as_str(), id.as_str());
		let old = json
			.as_ref()
			.map(|j| serde_json::from_str::<Event>(j))
			.transpose()
			.map_err(|e| e.to_string())?;
		if !tasks_loaded
			&& old
				.as_ref()
				.is_some_and(|e| e.is_task() && !e.is_calendar_task())
		{
			continue;
		}
		let current = observed(calendar, id, old.as_ref(), events, day_start_hour);
		let covered = current.is_some()
			|| old.as_ref().is_some_and(|e| {
				e.is_task()
					|| (e.start.date_naive() <= last && e.end.date_naive() >= first)
					|| crate::calendar::api::incremental::covers(
						&tx,
						crate::calendar::at_clock(
							crate::calendar::day_at(e.start, day_start_hour),
							day_start_hour,
							0,
						)
						.to_utc(),
						crate::calendar::at_clock(
							crate::calendar::day_at(e.start, day_start_hour)
								.succ_opt()
								.unwrap(),
							day_start_hour,
							0,
						)
						.to_utc(),
					)
					.unwrap_or(false)
			});
		if covered {
			let json = current
				.map(serde_json::to_string)
				.transpose()
				.map_err(|e| e.to_string())?;
			tx.execute("UPDATE google_entities SET event=?3,acknowledged_at=?4,observed_at=COALESCE(observed_at,?4) WHERE calendar_id=?1 AND event_id=?2 AND acknowledged_at=?5",params![calendar,id,json,fetched.to_utc().to_rfc3339(),ack]).map_err(|e|e.to_string())?;
		}
	}
	prune_observed(&tx, fetched).map_err(|e| e.to_string())?;
	release_stale(&tx).map_err(|e| e.to_string())?;
	tx.commit().map_err(|e| e.to_string())
}

/// [`observe_range`] for a fetch of some series' occurrences between `first`
/// and `last`: the item `entity` and every item on those series (`on_series`).
/// Items elsewhere may simply not have been asked for, so they are left alone.
///
/// Every row on the series is brought up to date, not only the write's own.
/// A write to the whole series changes occurrences other edits were made to
/// before, and their rows would otherwise go on showing them as they were.
#[allow(clippy::too_many_arguments)]
pub(in crate::calendar) fn observe_series(
	path: &std::path::Path,
	entity: &str,
	on_series: impl Fn(&Event) -> bool,
	events: &[Event],
	first: NaiveDate,
	last: NaiveDate,
	fetched: DateTime<Local>,
	day_start_hour: u32,
) -> Result<(), String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let rows = {
		let mut q = tx
            .prepare("SELECT calendar_id,event_id,event,acknowledged_at FROM google_entities WHERE acknowledged_at IS NOT NULL AND sending_since IS NULL")
            .map_err(|e| e.to_string())?;
		q.query_map([], |r| {
			Ok((
				r.get::<_, String>(0)?,
				r.get::<_, String>(1)?,
				r.get::<_, Option<String>>(2)?,
				r.get::<_, String>(3)?,
			))
		})
		.map_err(|e| e.to_string())?
		.collect::<Result<Vec<_>, _>>()
		.map_err(|e| e.to_string())?
	};
	for (calendar, id, json, ack) in rows {
		if !DateTime::parse_from_rfc3339(&ack).is_ok_and(|a| fetched > a) {
			continue;
		}
		let key = key(&calendar, &id);
		let (calendar, id) = (calendar.as_str(), id.as_str());
		let old = json
			.as_ref()
			.map(|j| serde_json::from_str::<Event>(j))
			.transpose()
			.map_err(|e| e.to_string())?;
		if key != entity && !old.as_ref().is_some_and(&on_series) {
			continue;
		}
		let current = observed(calendar, id, old.as_ref(), events, day_start_hour);
		let covered = current.is_some()
			|| old
				.as_ref()
				.is_some_and(|e| e.start.date_naive() <= last && e.end.date_naive() >= first);
		if covered {
			let json = current
				.map(serde_json::to_string)
				.transpose()
				.map_err(|e| e.to_string())?;
			tx.execute("UPDATE google_entities SET event=?3,acknowledged_at=?4,observed_at=COALESCE(observed_at,?4) WHERE calendar_id=?1 AND event_id=?2 AND acknowledged_at=?5",params![calendar,id,json,fetched.to_utc().to_rfc3339(),ack]).map_err(|e|e.to_string())?;
		}
	}
	tx.commit().map_err(|e| e.to_string())
}

/// Forgets local snapshots that a fetch has since shown Google agrees with.
/// Without this every item ever edited kept a row that every poll re-read.
fn prune_observed(tx: &rusqlite::Connection, now: DateTime<Local>) -> rusqlite::Result<usize> {
	let cutoff = (now - OBSERVED_RETENTION).with_timezone(&Utc).to_rfc3339();
	tx.execute(
        "DELETE FROM google_entities WHERE observed_at IS NOT NULL AND observed_at < ?1 AND sending_since IS NULL",
        [cutoff],
    )
}

//! Deletes and edits that reach beyond the item they name, to other occurrences of
//! a series and the tasks planned in them.

use super::*;

/// What a delete on its way to Google takes away besides the item it names,
/// so everything it deletes is shown deleting (locked, as an edit on its way
/// is) and leaves together once Google confirms it. Kept per
/// `google_entities` row in the local-only document [`DELETES`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Deleting {
	/// An event deleted with `scope`: with "this and following" or "all",
	/// the other occurrences of its series that go too. `block` is the block
	/// as shown when the tasks planned in the occurrences deleted go too.
	Event {
		scope: SaveScope,
		block: Option<Box<Event>>,
	},
	/// A task, which can also show on the list it was moved from.
	Task,
}

impl Deleting {
	pub(super) fn of(job: &Job) -> Option<Self> {
		match job {
			Job::Delete {
				scope, with_tasks, ..
			} => Some(Self::Event {
				scope: *scope,
				block: with_tasks.clone(),
			}),
			Job::DeleteTask { .. } => Some(Self::Task),
			_ => None,
		}
	}

	/// Whether deleting the item `id` on `calendar` this way also deletes
	/// `event`, another item.
	pub(super) fn takes(
		&self,
		calendar: &str,
		id: &str,
		event: &Event,
		day_start_hour: u32,
	) -> bool {
		match self {
			Self::Task => event.id == id,
			Self::Event { scope, block } => {
				let target = block
					.as_deref()
					.cloned()
					.unwrap_or_else(|| deleted_block(calendar, id));
				occurrence_in_scope(event, &target, *scope)
					|| (block.is_some() && task_in_scope(event, &target, *scope, day_start_hour))
			}
		}
	}
}

/// Whether deleting or editing `target` with `scope` takes `event` along as
/// another occurrence of its series, as [`api::delete_event_scope`] does.
pub(super) fn occurrence_in_scope(event: &Event, target: &Event, scope: SaveScope) -> bool {
	if scope == SaveScope::Current || event.calendar_id != target.calendar_id {
		return false;
	}
	// Something that is not an occurrence, such as a habit's series deleted
	// by its master, goes whole.
	let (series, from) = match &target.details.recurring_event_id {
		Some(series) => (
			series.as_str(),
			(scope == SaveScope::CurrentAndFuture)
				.then(|| crate::timeblocking::membership::original_start(target)),
		),
		None => (target.id.as_str(), None),
	};
	let on_series =
		event.details.recurring_event_id.as_deref() == Some(series) || event.id == series;
	on_series
		&& from.is_none_or(|from| crate::timeblocking::membership::original_start(event) >= from)
}

/// Whether deleting the block `block` with `scope`, tasks included, deletes
/// the task `event`, or editing it moves the task along: a one-off in an
/// occurrence in scope, or an occurrence of a task repeating with the block
/// on a day in scope (see `send::delete_followers`).
fn task_in_scope(event: &Event, block: &Event, scope: SaveScope, day_start_hour: u32) -> bool {
	use crate::timeblocking::membership::{deleted_with, original_start, planning_day};
	if !event.is_task() {
		return false;
	}
	if !crate::timeblocking::is_follower(event) {
		return deleted_with(event, block, scope, day_start_hour);
	}
	let Some(series) = &block.details.recurring_event_id else {
		return false;
	};
	let name = format!("{}/{series}", block.calendar_id);
	if crate::timeblocking::metadata(event).block_series.as_deref() != Some(name.as_str()) {
		return false;
	}
	let day = |e: &Event| planning_day(original_start(e), day_start_hour);
	match scope {
		SaveScope::All => true,
		SaveScope::CurrentAndFuture => day(event) >= day(block),
		SaveScope::Current => day(event) == day(block),
	}
}

/// Every pending delete's [`Deleting`], by `google_entities` row.
pub(super) fn read_deletes(tx: &rusqlite::Connection) -> Result<HashMap<String, Deleting>, String> {
	read_records(tx, DELETES)
}

/// Records how the write to row `entity` deletes (`None`: it does not), and
/// forgets the records of rows that are gone or long confirmed.
pub(super) fn write_delete(
	tx: &rusqlite::Connection,
	entity: &str,
	deleting: Option<Deleting>,
) -> Result<(), String> {
	let mut deletes = read_deletes(tx)?;
	let had = !deletes.is_empty();
	match deleting {
		Some(deleting) => {
			deletes.insert(entity.to_owned(), deleting);
		}
		None => {
			deletes.remove(entity);
		}
	}
	if deletes.is_empty() && !had {
		return Ok(());
	}
	// Compared as instants: rows confirmed by older builds carry a local
	// offset, and text only orders times written in the same one.
	let settled = (crate::clock::utc_now() - DELETE_SETTLING).to_rfc3339();
	let mut live = HashMap::new();
	for (key, deleting) in deletes {
		let current = tx
            .query_row(
                "SELECT 1 FROM google_entities WHERE calendar_id=?1 AND event_id=?2 AND event IS NULL AND (sending_since IS NOT NULL OR julianday(acknowledged_at) > julianday(?3))",
                params![columns(&key).0, columns(&key).1, settled],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .is_some();
		if current || key == entity {
			live.insert(key, deleting);
		}
	}
	write_records(tx, DELETES, &live)
}

/// An edit to "this and following" or "all" occurrences of a series, which
/// changes occurrences besides the one it names: those, and the tasks
/// planned in them when the series is a time block's, are shown locked with
/// it until Google's copy of the changed series is back (see
/// [`settle_series`]). Kept per `google_entities` row in the local-only
/// document [`SERIES_EDITS`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct SeriesEdit {
	pub(super) scope: SaveScope,
	/// The occurrence edited, as it was before the edit.
	pub(super) original: Box<Event>,
}

impl SeriesEdit {
	pub(super) fn of(job: &Job) -> Option<Self> {
		match job {
			Job::Edit {
				original, scope, ..
			} if *scope != SaveScope::Current && original.is_recurring() => Some(Self {
				scope: *scope,
				original: original.clone(),
			}),
			// An answer for a whole series locks every occurrence, which
			// keeps its old answer until Google's copy of the series is back.
			Job::Reply {
				event,
				series: Some(_),
				..
			} if event.is_recurring() => Some(Self {
				scope: SaveScope::All,
				original: Box::new(event.clone()),
			}),
			_ => None,
		}
	}

	/// Whether the edit changes `event` too: another occurrence in its
	/// scope, or a task planned in one of those.
	pub(super) fn takes(&self, event: &Event, day_start_hour: u32) -> bool {
		occurrence_in_scope(event, &self.original, self.scope)
			|| task_in_scope(event, &self.original, self.scope, day_start_hour)
	}
}

/// Records the series edit the write to row `entity` makes, and forgets the
/// records of rows that are gone or long confirmed.
pub(super) fn write_series_edit(
	tx: &rusqlite::Connection,
	entity: &str,
	edit: SeriesEdit,
) -> Result<(), String> {
	let mut edits: HashMap<String, SeriesEdit> = read_records(tx, SERIES_EDITS)?;
	let settled = (crate::clock::utc_now() - SERIES_SETTLING).to_rfc3339();
	let mut live = HashMap::new();
	for (key, edit) in edits.drain() {
		let current = tx
            .query_row(
                "SELECT 1 FROM google_entities WHERE calendar_id=?1 AND event_id=?2 AND (sending_since IS NOT NULL OR julianday(acknowledged_at) > julianday(?3))",
                params![columns(&key).0, columns(&key).1, settled],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .is_some();
		if current {
			live.insert(key, edit);
		}
	}
	live.insert(entity.to_owned(), edit);
	write_records(tx, SERIES_EDITS, &live)
}

/// Unlocks what the series edit to row `entity` locked, once Google's copy
/// of the series is back and every write for the row has been answered.
/// Called after each write is sent; a no-op for rows without a series edit.
pub(super) fn settle_series(path: &Path, entity: &str) -> Result<(), String> {
	if in_flight(path, entity) {
		return Ok(());
	}
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let mut edits: HashMap<String, SeriesEdit> = read_records(&tx, SERIES_EDITS)?;
	if edits.remove(entity).is_none() {
		return Ok(());
	}
	write_records(&tx, SERIES_EDITS, &edits)?;
	tx.commit().map_err(|e| e.to_string())
}

//! Local edits still on their way to Google, laid over what Google last said.

use super::*;

/// Desired operations and stable IDs, read by the repository in its source
/// transaction and applied exactly once while assembling a view.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::calendar) struct Overlay {
	/// Remote ID to the local ID it was created under, so an item keeps the
	/// ID the interface already knows it by.
	pub(super) aliases: HashMap<(String, String), String>,
	pub(super) entities: Vec<OverlayEntity>,
	/// Decides which planning day an occurrence is on, and so which renamed
	/// occurrence is the same item (see [`apply`](Self::apply)).
	pub(super) day_start_hour: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct OverlayEntity {
	calendar: String,
	id: String,
	/// `None` for an item deleted locally.
	event: Option<Event>,
	acknowledged_at: Option<DateTime<chrono::FixedOffset>>,
	/// Its write is on its way to Google, so the item is shown locked.
	sending: bool,
	/// A new task Google does not have, with no write for it on its way,
	/// though this device does sync with Google.
	unsynced: bool,
	/// A fetch begun after Google confirmed the write has shown the item.
	observed: bool,
	/// For a delete, what else it deletes.
	deleting: Option<Deleting>,
	/// For a series edit not yet settled, what else it changes.
	series: Option<SeriesEdit>,
}

/// Reads the local snapshots of edited items and the ID map.
#[cfg(test)]
fn load_overlay(database: &std::path::Path) -> Result<Overlay, String> {
	let mut db = task_db::Database::open(database)?;
	let tx = db.connection().transaction().map_err(|e| e.to_string())?;
	read_overlay(&tx)
}

pub(in crate::calendar) fn read_overlay(tx: &rusqlite::Connection) -> Result<Overlay, String> {
	let mut aliases = HashMap::new();
	{
		let mut q = tx
			.prepare("SELECT local,remote,calendar FROM google_id_map")
			.map_err(|e| e.to_string())?;
		for row in q
			.query_map([], |r| {
				Ok((
					r.get::<_, String>(0)?,
					r.get::<_, String>(1)?,
					r.get::<_, String>(2)?,
				))
			})
			.map_err(|e| e.to_string())?
		{
			let (local, remote, calendar) = row.map_err(|e| e.to_string())?;
			if local != remote {
				aliases.entry((calendar, remote)).or_insert(local);
			}
		}
	}
	let mut entities = Vec::new();
	let mut deletes = read_deletes(tx)?;
	let mut series_edits: HashMap<String, SeriesEdit> = read_records(tx, SERIES_EDITS)?;
	let unsent = read_unsent(tx)?;
	// Without Google, a task saved here is saved everywhere it will be.
	let syncs = super::super::repository::state(tx)?.is_some();
	let settled = crate::clock::now() - SERIES_SETTLING;
	{
		let mut q = tx
			.prepare(
				"SELECT calendar_id,event_id,event,acknowledged_at,sending_since,observed_at IS NOT NULL FROM google_entities",
			)
			.map_err(|e| e.to_string())?;
		let cutoff = stale_cutoff();
		for row in q
			.query_map([], |r| {
				Ok((
					r.get::<_, String>(0)?,
					r.get::<_, String>(1)?,
					r.get::<_, Option<String>>(2)?,
					r.get::<_, Option<String>>(3)?,
					r.get::<_, Option<String>>(4)?,
					r.get::<_, bool>(5)?,
				))
			})
			.map_err(|e| e.to_string())?
		{
			let (calendar, id, json, ack, sending_since, observed) =
				row.map_err(|e| e.to_string())?;
			let key = key(&calendar, &id);
			let new = json.is_some() && unsent.contains_key(&key);
			// A write cut off long ago no longer counts: the item is unlocked
			// and shows what Google has, or, for a new task, what is here.
			let cut_off = sending_since.as_ref().is_some_and(|since| *since < cutoff);
			if cut_off && !new {
				continue;
			}
			let sending = sending_since.is_some() && !cut_off;
			let deleting = deletes.remove(&key).filter(|_| json.is_none());
			let acknowledged_at = ack.and_then(|ack| DateTime::parse_from_rfc3339(&ack).ok());
			// Settled once Google's copy of the series is back; one left by
			// a process that stopped before that only holds a moment.
			let series = series_edits.remove(&key).filter(|_| {
				json.is_some()
					&& (sending_since.is_some() || acknowledged_at.is_some_and(|ack| ack > settled))
			});
			entities.push(OverlayEntity {
				calendar: calendar.to_owned(),
				id: id.to_owned(),
				event: json
					.map(|json| serde_json::from_str(&json))
					.transpose()
					.map_err(|e| e.to_string())?,
				acknowledged_at,
				sending,
				unsynced: new && !sending && syncs,
				observed,
				deleting,
				series,
			});
		}
	}
	Ok(Overlay {
		aliases,
		entities,
		day_start_hour: crate::config::CalendarSettings::stored_day_start_hour(tx),
	})
}

impl Overlay {
	/// The ID the interface knows `id` by: the local ID it was created under,
	/// following moves that changed it more than once. Task IDs are mapped
	/// without their `task:` prefix.
	pub(super) fn local_id(&self, calendar: &str, id: &str) -> Option<String> {
		if let Some(local) = self.follow(calendar, id) {
			return Some(local);
		}
		let bare = id.strip_prefix(ids::TASK)?;
		self.follow(calendar, bare)
			.map(|local| ids::event_id(&local))
	}

	fn follow(&self, calendar: &str, id: &str) -> Option<String> {
		let mut current = self.aliases.get(&(calendar.to_owned(), id.to_owned()))?;
		// A chain is at most as long as the map; a cycle stops there too.
		for _ in 0..self.aliases.len() {
			// Intermediate moves may have used a different calendar. Only
			// follow an unambiguous predecessor once the first hop is scoped.
			let mut predecessors = self
				.aliases
				.iter()
				.filter(|((_, remote), _)| remote == current)
				.map(|(_, local)| local);
			match (predecessors.next(), predecessors.next()) {
				(Some(next), None) if next != current => current = next,
				_ => break,
			}
		}
		Some(current.clone())
	}

	/// Puts the database's desired state over `events`.
	///
	/// Synchronization observes acknowledged writes before any view is assembled.
	/// The repository always projects the remaining desired state over source rows.
	///
	/// Items are matched with [`same_item`](crate::timeblocking::membership::same_item),
	/// so an occurrence Google renamed is replaced rather than shown twice.
	pub(in crate::calendar) fn apply(&self, events: &mut Vec<Event>) {
		let mut remapped = std::collections::HashSet::new();
		if !self.aliases.is_empty() {
			for event in events.iter_mut() {
				if let Some(local) = self.local_id(&event.calendar_id, &event.id) {
					event.id = local;
					let candidates: Vec<_> = self
						.entities
						.iter()
						.filter(|entity| entity.id == event.id)
						.collect();
					let origin = candidates
						.iter()
						.copied()
						.find(|entity| {
							entity.calendar == event.calendar_id
								|| entity
									.event
									.as_ref()
									.is_some_and(|saved| saved.calendar_id == event.calendar_id)
						})
						.or_else(|| (candidates.len() == 1).then(|| candidates[0]));
					if let Some(origin) = origin {
						remapped.insert((
							origin.calendar.clone(),
							event.calendar_id.clone(),
							event.id.clone(),
						));
					}
				}
			}
		}

		// There is one row per item (see `record_tx`), but rows written
		// before that held may still overlap. The most current goes last so
		// it is the one left standing: an edit on its way, then one Google
		// confirmed, then what a fetch showed.
		let mut entities: Vec<&OverlayEntity> = self.entities.iter().collect();
		entities.sort_by_key(|entity| (!entity.observed, entity.sending));
		let hour = self.day_start_hour;
		let by_id = |entity: &OverlayEntity, e: &Event| {
			e.id == entity.id
				&& (e.calendar_id == entity.calendar
					|| ids::is_stand_in(&entity.calendar)
					|| entity
						.event
						.as_ref()
						.is_some_and(|saved| saved.calendar_id == e.calendar_id)
					|| remapped.contains(&(
						entity.calendar.clone(),
						e.calendar_id.clone(),
						e.id.clone(),
					)))
		};
		// Whether the delete `entity` takes `e` along besides its own item.
		let takes = |entity: &OverlayEntity, e: &Event| {
			entity
				.deleting
				.as_ref()
				.is_some_and(|deleting| deleting.takes(&entity.calendar, &entity.id, e, hour))
		};
		// Being locked is the overlay's to say: an item it no longer covers
		// (its write answered or given up on) is unlocked.
		for event in events.iter_mut() {
			event.details.sending = false;
		}
		let now = crate::clock::now();
		let mut deleting = Vec::new();
		let mut deleted = Vec::new();
		let mut series = Vec::new();
		// Items with an edit of their own that no fetch has shown yet, which
		// a series edit does not move again.
		let mut own = std::collections::HashSet::new();
		for entity in entities {
			if let Some(edit) = &entity.series {
				series.push((entity, edit));
			}
			if !entity.observed {
				own.insert((entity.calendar.as_str(), entity.id.as_str()));
				if let Some(saved) = &entity.event {
					own.insert((saved.calendar_id.as_str(), saved.id.as_str()));
				}
			}
			if entity.event.is_none() {
				// A delete on its way leaves the item showing, locked, until
				// Google answers, as an edit on its way is shown.
				if entity.sending {
					deleting.push(entity);
					continue;
				}
				if entity
					.acknowledged_at
					.is_some_and(|ack| now - ack.with_timezone(&Local) < DELETE_SETTLING)
				{
					deleted.push(entity);
				}
			}
			events.retain(|e| {
				let same = entity.event.as_ref().is_some_and(|saved| {
					crate::timeblocking::membership::same_item(saved, e, hour)
						|| (ids::is_stand_in(&saved.calendar_id) && saved.id == e.id)
						|| (saved.calendar_id == e.calendar_id
							&& saved
								.details
								.sleep
								.as_ref()
								.zip(e.details.sleep.as_ref())
								.is_some_and(|(a, b)| a.wake_date == b.wake_date))
				});
				!by_id(entity, e) && !same
			});
			if let Some(event) = &entity.event {
				let mut event = event.clone();
				event.details.sending = entity.sending;
				event.details.unsynced = entity.unsynced;
				events.push(event);
			}
		}
		// Once every edit is in place, so none of them brings back an item a
		// delete takes along: what a confirmed delete took leaves with it,
		// and what one on its way takes is locked with it.
		for entity in deleted {
			events.retain(|e| !takes(entity, e));
		}
		for entity in deleting {
			for e in events.iter_mut() {
				if by_id(entity, e) || takes(entity, e) {
					e.details.sending = true;
				}
			}
		}
		// What a series edit changes besides its own item stays locked
		// until Google's copy of the series is back, as the item itself is
		// until Google answers. The other occurrences it retimes are shown
		// at their new times meanwhile, moved as far as the one edited, so
		// the whole series in view moves together. Once a fetch has shown
		// the edit, the occurrences fetched with it already have them.
		for (entity, edit) in series {
			let shift = entity
				.event
				.as_ref()
				.filter(|_| !entity.observed)
				.and_then(|saved| Shift::between(&edit.original, saved));
			for e in events.iter_mut() {
				if !edit.takes(e, hour) {
					continue;
				}
				e.details.sending = true;
				if let Some(shift) = &shift
					&& !e.is_task()
					&& !own.contains(&(e.calendar_id.as_str(), e.id.as_str()))
					&& occurrence_in_scope(e, &edit.original, edit.scope)
				{
					shift.apply(e);
				}
			}
		}
	}
}

/// How far a time edit moved an occurrence's start and end, in wall-clock
/// time, so the rest of its series can be moved as far: Google keeps a
/// series at the same local time across daylight saving changes.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shift {
	start: chrono::TimeDelta,
	end: chrono::TimeDelta,
}

impl Shift {
	/// The move from `before` to `after`; `None` when the times stayed, or
	/// when either is all-day, which no other occurrence's times follow.
	fn between(before: &Event, after: &Event) -> Option<Self> {
		if before.all_day || after.all_day {
			return None;
		}
		let shift = Self {
			start: after.start.naive_local() - before.start.naive_local(),
			end: after.end.naive_local() - before.end.naive_local(),
		};
		(shift.start != chrono::TimeDelta::zero() || shift.end != chrono::TimeDelta::zero())
			.then_some(shift)
	}

	/// Moves `event` as far, unless it is all-day or the new times do not
	/// exist or would not leave it lasting.
	fn apply(&self, event: &mut Event) {
		if event.all_day {
			return;
		}
		let local = |time: chrono::NaiveDateTime| time.and_local_timezone(Local).earliest();
		let start = event
			.start
			.naive_local()
			.checked_add_signed(self.start)
			.and_then(local);
		let end = event
			.end
			.naive_local()
			.checked_add_signed(self.end)
			.and_then(local);
		if let (Some(start), Some(end)) = (start, end)
			&& start < end
		{
			event.start = start;
			event.end = end;
		}
	}
}

/// Apply the database's desired state after every cache read and Google fetch.
/// Confirmed writes remain protected against fetches that began before the ack.
#[cfg(test)]
pub(in crate::calendar) fn overlay(
	database: &std::path::Path,
	events: &mut Vec<Event>,
	fetched_at: Option<DateTime<Local>>,
) -> Result<(), String> {
	// Exercise the same observe-then-project lifecycle as a real refresh.
	if let Some(fetched) = fetched_at {
		let first = events
			.iter()
			.map(|event| event.start.date_naive())
			.min()
			.unwrap_or_else(|| crate::clock::now().date_naive());
		let last = events
			.iter()
			.map(|event| event.end.date_naive())
			.max()
			.unwrap_or(first);
		observe_range(database, events, first, last, fetched, 0, true)?;
	}
	load_overlay(database)?.apply(events);
	Ok(())
}

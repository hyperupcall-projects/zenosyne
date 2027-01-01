//! Recording a write in the database before it is sent.

use super::*;

/// Records the wanted state locally, marked as sending, in one transaction,
/// and returns the writes that carry it to Google.
pub(super) fn record_in(
	path: &Path,
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<Vec<Write>, String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let writes = record_with_dependents(&tx, job, event, calendar, id)?;
	tx.commit().map_err(|e| e.to_string())?;
	for write in &writes {
		begin(path, &write.entity);
	}
	Ok(writes)
}

pub(super) fn record_with_dependents(
	tx: &rusqlite::Transaction<'_>,
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<Vec<Write>, String> {
	let mut writes = vec![record_tx(tx, job.clone(), event, calendar, id)?];
	if let Job::Delete {
		calendar,
		id,
		scope,
		with_tasks,
		..
	} = &job
	{
		// Removing a container releases its children; deleting the container
		// and recording all child edits is one local transaction. Which tasks
		// are its one-offs is decided as everywhere else, so one placed
		// before its series was retimed still counts. Tasks repeating with
		// it are not released: the reconciler deletes that day of them.
		let block = with_tasks
			.as_deref()
			.cloned()
			.unwrap_or_else(|| deleted_block(calendar, id));
		let hour = crate::config::Config::load().calendar.day_start_hour();
		let children = crate::calendar::repository::events(tx, None)?;

		if with_tasks.is_some() {
			// The one-offs in every occurrence deleted go with them. Tasks
			// repeating with the block are their own series, which sending
			// the delete ends (see `send::delete_followers`).
			for task in children.iter().filter(|child| {
				!crate::timeblocking::is_follower(child)
					&& crate::timeblocking::membership::deleted_with(child, &block, *scope, hour)
			}) {
				writes.push(record_tx(
					tx,
					Job::DeleteTask {
						task: task.clone(),
						calendar: None,
					},
					None,
					&task.calendar_id,
					&task.id,
				)?);
			}
		}
		for original in children.into_iter().filter(|child| {
			with_tasks.is_none()
				&& !crate::timeblocking::is_follower(child)
				&& crate::timeblocking::in_block(child, &block, hour)
		}) {
			let mut released = original.clone();
			let data = released
				.details
				.task_data
				.as_mut()
				.ok_or("Assigned task has no metadata")?;
			data.metadata.block = None;
			data.metadata.repeat_source = None;
			released.all_day = true;
			released.start = at_clock(original.start.date_naive(), 0, 0);
			released.end = released.start + chrono::Duration::days(1);
			writes.push(record_tx(
				tx,
				Job::TaskEdit {
					task: original.clone(),
					change: task_edit::Change::Unassign,
					order: 0,
					scheduled_as: None,
				},
				Some(&released),
				&original.calendar_id,
				&original.id,
			)?);
		}
	}
	Ok(writes)
}

/// Enough of a deleted event, known only by its ID, to tell which tasks
/// were in it: for an occurrence, its series and original start, which its
/// ID holds.
pub(super) fn deleted_block(calendar: &str, id: &str) -> Event {
	let instance = crate::timeblocking::membership::parse_instance_id(id);
	let start = instance.map_or_else(crate::clock::now, |(_, start)| start);
	Event {
		details: Details {
			recurring_event_id: instance.map(|(series, _)| series.to_owned()),
			original_start: instance.map(|(_, start)| start),
			..Default::default()
		},
		..Event::new(
			id.to_owned(),
			calendar.to_owned(),
			String::new(),
			start,
			start,
		)
	}
}

/// What a job does, as the log says it.
pub(super) fn describe(job: &Job, event: Option<&Event>) -> String {
	let kind = match job {
		Job::Edit { .. } => "Edit event",
		Job::Time { .. } => "Change time",
		Job::Location { .. } => "Change location",
		Job::Status { .. } => "Task status",
		Job::TaskEdit { .. } => "Edit task",
		Job::Delete { .. } => "Delete event",
		Job::DeleteTask { .. } => "Delete task",
		Job::Create { .. } => "Create event",
		Job::CreateTask { .. } | Job::CreateCalendarTask { .. } | Job::NewTask { .. } => {
			"Create task"
		}
		Job::Sleep { .. } => "Save sleep",
		Job::HabitCompleted { .. } => "Habit completion",
		Job::Reply { .. } => "Reply to invitation",
		Job::CreateHabit { .. } => "Create habit",
	};
	let lane = match job {
		Job::TaskEdit { change, .. } => serde_json::to_value(change)
			.ok()
			.and_then(|value| {
				value
					.as_object()
					.and_then(|o| o.keys().next().cloned())
					.or_else(|| value.as_str().map(str::to_owned))
			})
			.unwrap_or_default(),
		Job::Edit { scope, .. } => format!("{scope:?}"),
		_ => String::new(),
	};
	let title = match job {
		Job::DeleteTask { task, .. } | Job::Status { task, .. } => Some(task.title.as_str()),
		Job::Create { title, .. } => Some(title.as_str()),
		_ => event.map(|event| event.title.as_str()),
	}
	.filter(|title| !title.trim().is_empty());
	let mut label = format!("{kind} {lane}").trim().to_owned();
	if let Some(title) = title {
		label.push_str(&format!(" “{}”", title.trim()));
	}
	label
}

pub(super) fn record_tx(
	tx: &rusqlite::Connection,
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<Write, String> {
	let mut entity = key(calendar, id);
	let label = describe(&job, event);
	let saved = event
		.map(serde_json::to_string)
		.transpose()
		.map_err(|e| e.to_string())?;
	if let Some(existing) = tx
        .query_row(
            "SELECT calendar_id,event_id FROM google_entities WHERE json_extract(event,'$.id')=?1 AND ((calendar_id=?2 AND event_id=?1) OR json_extract(event,'$.calendar_id')=?2) LIMIT 1",
            params![id, calendar],
            |r| Ok(key(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    {
        entity = existing;
    }
	// One row per item. A row recorded for this item under an ID Google has
	// since renamed it from is the same item: this write takes that row over,
	// and any others are dropped, so no older copy can be shown beside it.
	if let Some(wanted) = event {
		let hour = crate::config::CalendarSettings::stored_day_start_hour(tx);
		let rows = {
			let mut q = tx
				.prepare(
					"SELECT calendar_id,event_id,event FROM google_entities WHERE event IS NOT NULL",
				)
				.map_err(|e| e.to_string())?;
			q.query_map([], |r| {
				Ok((
					key(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?),
					r.get::<_, String>(2)?,
				))
			})
			.map_err(|e| e.to_string())?
			.collect::<Result<Vec<_>, _>>()
			.map_err(|e| e.to_string())?
		};
		let mut same: Vec<String> = rows
			.into_iter()
			.filter(|(key, json)| {
				*key != entity
					&& serde_json::from_str::<Event>(json).is_ok_and(|saved| {
						crate::timeblocking::membership::same_item(&saved, wanted, hour)
					})
			})
			.map(|(key, _)| key)
			.collect();
		let own_row = tx
			.query_row(
				"SELECT 1 FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(&entity).0, columns(&entity).1],
				|_| Ok(()),
			)
			.optional()
			.map_err(|e| e.to_string())?
			.is_some();
		if !own_row && !same.is_empty() {
			entity = same.remove(0);
		}
		for other in same {
			tx.execute(
				"DELETE FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(&other).0, columns(&other).1],
			)
			.map_err(|e| e.to_string())?;
		}
	}

	(|| -> rusqlite::Result<()> {
        tx.execute(
            "INSERT INTO google_entities(calendar_id,event_id,event,acknowledged_at,observed_at,sending_since) VALUES(?1,?2,?3,NULL,NULL,?4) ON CONFLICT(calendar_id,event_id) DO UPDATE SET event=excluded.event,acknowledged_at=NULL,observed_at=NULL,sending_since=excluded.sending_since",
            params![columns(&entity).0, columns(&entity).1, saved, crate::clock::utc_now().to_rfc3339()],
        )?;
        if let Some(event) = event
            && let Some(data) = &event.details.task_data {
                tx.execute(
                    "INSERT INTO tasks(id,metadata) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET metadata=excluded.metadata",
                    params![data.id, serde_json::to_string(&data.metadata).unwrap()],
                )?;
                tx.execute(
                    task_db::ALIAS,
                    params![event.calendar_id, event.id, data.id],
                )?;
            }
        Ok(())
    })()
    .map_err(|e| e.to_string())?;
	if let Job::Edit { draft, .. } = &job
		&& let Some(hidden) = draft.hidden
	{
		crate::calendar::hidden::write(tx, calendar, id, hidden).map_err(|e| e.to_string())?;
	}
	write_delete(tx, &entity, Deleting::of(&job))?;
	// A write that is not a series edit leaves a pending one's record be: it
	// is settled once every write for the row is answered.
	if let Some(edit) = SeriesEdit::of(&job) {
		write_series_edit(tx, &entity, edit)?;
	}
	if let Some(new) = Unsent::of(&job) {
		let mut unsent = read_unsent(tx)?;
		unsent.insert(entity.clone(), new);
		write_records(tx, UNSENT, &unsent)?;
	}
	Ok(Write {
		entity,
		label,
		job,
		done: None,
		submitted_at: None,
		sequence: WRITE_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
	})
}

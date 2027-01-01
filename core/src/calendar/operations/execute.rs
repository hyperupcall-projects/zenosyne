//! Sending one recorded write to Google and noting how it went.

use super::*;

/// The Google identity assigned by a write.
pub(super) enum Mapping {
	Identity(String, String, String),
	Inserted {
		local: String,
		calendar: String,
		event: api::Inserted,
	},
}

impl Mapping {
	fn identity(&self) -> (&str, &str, &str) {
		match self {
			Self::Identity(local, remote, calendar) => (local, remote, calendar),
			Self::Inserted {
				local,
				calendar,
				event,
			} => (local, &event.id, calendar),
		}
	}
}

/// Sends one recorded write and records Google's answer: on success the item
/// is unlocked, on failure its local copy is dropped so it shows what Google
/// has. Either way the outcome is logged.
pub(super) fn send_in(
	path: &Path,
	write: Write,
	run: impl FnOnce(Job) -> Result<Option<Mapping>, google::GoogleError>,
) -> Result<(), String> {
	let sending = if covered(path, &write) {
		Ok(Sending::Nothing)
	} else {
		sending_for(path, &write)
	};
	let Write {
		entity,
		label,
		job,
		done,
		submitted_at,
		sequence: _,
	} = write;
	let deletes = matches!(job, Job::Delete { .. } | Job::DeleteTask { .. });
	let destination = match &job {
		Job::Edit {
			original,
			draft,
			scope,
			..
		} if draft.calendar_id != original.calendar_id
			&& (!original.is_occurrence() || *scope != SaveScope::CurrentAndFuture) =>
		{
			Some(draft.calendar_id.clone())
		}
		_ => None,
	};
	let mut included = None;
	let outcome = sending
		.map(|sending| match sending {
			Sending::AsMade => Some(job),
			Sending::NewTask(task, last) => {
				included = Some(last);
				Some(Job::NewTask { task })
			}
			Sending::Nothing => None,
		})
		.and_then(|job| job.map(|job| remapped(path, job)).transpose())
		.map_err(google::GoogleError::from)
		.and_then(|job| job.map_or(Ok(None), run))
		.map_err(|mut error| {
			error.submitted_at = submitted_at;
			error
		});
	let last = end(path, &entity);
	if let Ok(mut map) = COVERED.lock() {
		let map = map.get_or_insert_with(HashMap::new);
		let key = (path.to_owned(), entity.clone());
		if last {
			map.remove(&key);
		} else if let Some(included) = included.filter(|_| outcome.is_ok()) {
			map.insert(key, included);
		}
	}
	let recorded = finish(
		path,
		&entity,
		&outcome,
		last,
		deletes,
		destination.as_deref(),
		// A caller waiting for the answer is told, and shows, that it failed.
		done.is_none(),
	);
	match &outcome {
		Ok(_) => log_write(format!("Saved to Google: {label}"), false),
		Err(error) => {
			crate::logging::diagnostic(
				"google.write",
				log::Level::Warn,
				"Calendar or task write failed",
				|| {
					serde_json::json!({"operation": label, "entity": entity, "kind": format!("{:?}", error.kind),
					"status": error.status, "diagnostics": error.diagnostics()})
				},
			);
			let kept = if recorded == Ok(true) {
				". It is kept on this device and sent again after a sync"
			} else {
				""
			};
			log_write(
				format!("Could not save to Google: {label}: {error}{kept}"),
				true,
			);
		}
	}
	if let Err(error) = &recorded {
		log::error!("Could not record the result of {label} for {entity}: {error}");
	}
	if let Some(done) = done {
		let answer = match (outcome, &recorded) {
			(Err(error), _) => Err(error),
			(Ok(_), Err(error)) => Err(error.clone().into()),
			(Ok(mapping), Ok(_)) => Ok(mapping),
		};
		// The caller may have stopped waiting; nothing is lost.
		let _ = done.send(answer);
	}
	recorded.map(|_| ())
}

/// Whether the item of row `entity` has been deleted here.
fn deleted_row(tx: &rusqlite::Connection, entity: &str) -> Result<bool, String> {
	tx.query_row(
		"SELECT event IS NULL FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
		[columns(entity).0, columns(entity).1],
		|r| r.get(0),
	)
	.optional()
	.map(|deleted| deleted.unwrap_or(true))
	.map_err(|e| e.to_string())
}

/// Records Google's answer. With `keep_new`, a new task that failed stays, to
/// be sent again; returns whether it did.
fn finish(
	path: &Path,
	entity: &str,
	outcome: &Result<Option<Mapping>, google::GoogleError>,
	last: bool,
	deletes: bool,
	destination: Option<&str>,
	keep_new: bool,
) -> Result<bool, String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let mut unsent = read_unsent(&tx)?;
	let mut kept = false;
	let mut never_sent = false;
	if let Some(record) = unsent.get_mut(entity) {
		if outcome.is_err() && keep_new {
			record.failed = true;
			kept = true;
		} else if last || !deleted_row(&tx, entity)? {
			unsent.remove(entity);
			never_sent = deletes;
		}
		// Otherwise a delete still to come needs to know Google never had it.
		write_records(&tx, UNSENT, &unsent)?;
	}
	match outcome {
		// Nothing on Google is left to disappear from a later fetch.
		Ok(_) if never_sent => {
			tx.execute(
				"DELETE FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(entity).0, columns(entity).1],
			)
			.map_err(|e| e.to_string())?;
		}
		Ok(mapping) => {
			let (calendar, id) = columns(entity);
			if let Some(destination) = destination.filter(|destination| *destination != calendar) {
				crate::calendar::hidden::move_metadata(&tx, calendar, destination, id)
					.map_err(|e| e.to_string())?;
			}
			if let Some(mapping) = mapping {
				let (local, remote, calendar) = mapping.identity();
				tx.execute("INSERT INTO google_id_map(local,remote,calendar) VALUES(?1,?2,?3) ON CONFLICT(local) DO UPDATE SET remote=excluded.remote,calendar=excluded.calendar",params![local,remote,calendar]).map_err(|e|e.to_string())?;
			}
			if deletes {
				let (calendar, id) = columns(entity);
				tx.execute("DELETE FROM google_task_records WHERE id=?1", [id])
					.map_err(|e| e.to_string())?;
				tx.execute(
					"DELETE FROM google_sync_events WHERE calendar_id=?1 AND id=?2",
					params![calendar, id],
				)
				.map_err(|e| e.to_string())?;
			}

			// A later write for the same item is still on its way, and its
			// wanted state is the one to keep showing, locked.
			if last {
				tx.execute(
					"UPDATE google_entities SET acknowledged_at=?3,sending_since=NULL WHERE calendar_id=?1 AND event_id=?2",
					params![columns(entity).0, columns(entity).1, crate::clock::utc_now().to_rfc3339()],
				)
				.map_err(|e| e.to_string())?;
			}
		}
		Err(_) if last && kept => {
			tx.execute(
				"UPDATE google_entities SET sending_since=NULL WHERE calendar_id=?1 AND event_id=?2",
				[columns(entity).0, columns(entity).1],
			)
			.map_err(|e| e.to_string())?;
		}
		Err(_) if last => {
			tx.execute(
				"DELETE FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(entity).0, columns(entity).1],
			)
			.map_err(|e| e.to_string())?;
		}
		Err(_) => {}
	}
	tx.commit().map_err(|e| e.to_string())?;
	Ok(kept)
}

/// The job with any local IDs replaced by the IDs Google has given those
/// items since it was made (an edit made just after a creation names the
/// item by the ID it was created under).
pub(super) fn remapped(path: &Path, job: Job) -> Result<Job, String> {
	let mut db = task_db::Database::open(path)?;
	resolve::job(job, &id_map(db.connection())?)
}

/// Every `(local, remote, calendar)` row of `google_id_map`.
pub(super) fn id_map(db: &rusqlite::Connection) -> Result<Vec<(String, String, String)>, String> {
	let mut q = db
		.prepare("SELECT local,remote,calendar FROM google_id_map")
		.map_err(|e| e.to_string())?;
	q.query_map([], |r| {
		Ok((
			r.get::<_, String>(0)?,
			r.get::<_, String>(1)?,
			r.get::<_, String>(2)?,
		))
	})
	.map_err(|e| e.to_string())?
	.collect::<Result<Vec<_>, _>>()
	.map_err(|e| e.to_string())
}

pub(super) fn execute(
	client: &GoogleClient,
	s: &CalendarSettings,
	job: Job,
	local_id: &str,
) -> Result<Option<Mapping>, google::GoogleError> {
	match job {
		Job::Edit {
			original,
			draft,
			scope,
			description,
			color,
		} => {
			send::event_scope(
				client,
				&original,
				&draft,
				scope,
				&description,
				color.as_deref(),
			)?;
		}
		Job::Time {
			calendar,
			id,
			start,
			end,
			notify,
		} => send::event_time(client, &calendar, &id, start, end, notify)?,
		Job::Location {
			calendar,
			id,
			location,
		} => send::event_location(client, &calendar, &id, &location)?,
		Job::Status { task, status } => {
			send::task_status(client, &task, status, local_id)?;
		}
		Job::TaskEdit {
			task,
			change,
			order,
			scheduled_as,
		} => {
			let old = ids::bare_task(&task.id).to_owned();
			let token = client.access_token()?;
			let saved = task_edit::send_from(
				task,
				s,
				change,
				order,
				&token,
				local_id,
				scheduled_as.as_deref(),
			)?;
			if ids::bare_task(&saved.id) != old {
				return Ok(Some(Mapping::Identity(
					old,
					ids::bare_task(&saved.id).into(),
					saved.calendar_id,
				)));
			}
		}
		Job::Delete {
			calendar,
			id,
			scope,
			notify,
			with_tasks,
		} => {
			send::delete_event_scope(client, &calendar, &id, scope, notify)?;
			crate::calendar::sleep::forget(&calendar, &id);
			if with_tasks.is_some() {
				send::delete_followers(client, s, &calendar, &id, scope)?;
			}
		}
		Job::DeleteTask { mut task, calendar } => {
			let mut db = task_db::open()?;
			let data = db.import_remote(&task)?;
			task.details.task_data = Some(data);
			send::delete_task(client, &task, calendar.as_deref())?
		}
		Job::Create {
			id,
			calendar,
			title,
			description,
			color,
			start,
			end,
			recurrence,
			projects,
			labels,
			all_day,
			pair,
			task_data,
			options,
			meeting,
		} => {
			let event = send::create_event(
				client,
				&id,
				&calendar,
				&title,
				&description,
				color.as_deref(),
				start,
				end,
				&recurrence,
				&projects,
				&labels,
				all_day,
				pair.as_deref(),
				task_data.as_ref(),
				options.as_ref(),
				meeting.as_ref(),
			)?;
			return Ok(Some(Mapping::Inserted {
				local: id,
				calendar,
				event,
			}));
		}
		Job::CreateHabit {
			id,
			draft,
			color,
			habit,
		} => {
			let result = send::create_habit(client, &id, &draft, color.as_deref(), &habit);
			let saved = result?;
			return Ok(Some(Mapping::Identity(id, saved.id, saved.calendar_id)));
		}
		Job::Sleep { event, new } => {
			crate::calendar::sleep::send(client, event, new)?;
		}
		Job::HabitCompleted { event } => send::habit_completed(client, &event)?,
		Job::Reply {
			event,
			email,
			response,
			series,
		} => {
			let target = series.as_deref().unwrap_or(&event.id);
			send::reply(client, &event.calendar_id, target, &email, response)?;
			// Google's answer is the series' master alone, so its occurrences
			// are fetched again before what they locked is unlocked.
			if let Some(series) = &series {
				crate::calendar::series::note(
					&event.calendar_id,
					series,
					vec![event.calendar_id.clone()],
				);
			}
		}
		Job::CreateCalendarTask { mut task } => {
			let old = task.id.clone();
			let token = client.access_token()?;
			crate::calendar::calendar_tasks::create(&token, &mut task, s)?;
			return Ok(Some(Mapping::Identity(old, task.id, task.calendar_id)));
		}
		Job::NewTask { mut task } => {
			let old = ids::bare_task(&task.id).to_owned();
			let token = client.access_token()?;
			crate::calendar::calendar_tasks::create_current(&token, &mut task, s)?;
			return Ok(Some(Mapping::Identity(
				old,
				ids::bare_task(&task.id).into(),
				task.calendar_id,
			)));
		}
		Job::CreateTask {
			task,
			notes,
			due,
			metadata: _,
		} => {
			let token = client.access_token()?;
			let list = scheduled::inbox_destination(&token, s.inbox_list.as_deref())?;
			let data = task
				.details
				.task_data
				.as_ref()
				.ok_or("Missing task metadata")?;
			let existing = api::fetch_task_list(&token, &list)?
				.into_iter()
				.find(|entry| {
					task_metadata::read(&entry.notes)
						.ok()
						.flatten()
						.is_some_and(|d| d.id == data.id)
				});
			if let Some(existing) = existing {
				return Ok(Some(Mapping::Identity(
					ids::bare_task(&task.id).into(),
					existing.id,
					ids::calendar_id(&list),
				)));
			}
			let notes = task_metadata::write(&notes, data)?;
			let saved = task_edit::send_inbox_task(
				s,
				&token,
				&task.title,
				&notes,
				due,
				// As it is shown already, when it was made included, so it
				// keeps its place in the list.
				Some(data.metadata.clone()),
				local_id,
			)?;
			return Ok(Some(Mapping::Identity(
				ids::bare_task(&task.id).into(),
				ids::bare_task(&saved.id).into(),
				saved.calendar_id,
			)));
		}
	}
	Ok(None)
}

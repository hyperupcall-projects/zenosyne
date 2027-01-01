//! Writes to Google, sent as soon as they are made.
//!
//! An edit is recorded locally first (the item's wanted state in
//! `google_entities`, marked as sending) so the interface can show it, greyed
//! out and locked, straight away. A worker thread then sends it to Google.
//! Success clears the mark; failure drops the local copy so the item falls
//! back to what Google has. Every write is logged (see [`log_since`]).
//!
//! A new task is the exception, as its local copy is the only one: it is kept
//! until Google has it, can be changed meanwhile, and is sent again after a
//! later sync (see [`Unsent`]). Nothing else is retried.
use super::*;
use crate::{config::CalendarSettings, task_db, task_edit};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use std::{
	backtrace::Backtrace,
	collections::HashMap,
	path::{Path, PathBuf},
	sync::{
		Arc, Mutex, OnceLock,
		atomic::{AtomicU64, Ordering},
		mpsc,
	},
};

mod execute;
mod observe;
mod overlay;
mod record;
mod resolve;
mod scope;
mod worker;
mod write_log;

use execute::*;
pub(super) use observe::*;
pub(super) use overlay::*;
use record::*;
use scope::*;
pub use worker::*;
pub use write_log::*;

#[derive(Clone, Serialize, Deserialize)]
pub enum Job {
	Edit {
		original: Box<Event>,
		draft: EditDraft,
		scope: SaveScope,
		description: String,
		color: Option<String>,
	},
	Time {
		calendar: String,
		id: String,
		start: DateTime<Local>,
		end: DateTime<Local>,
		notify: bool,
	},
	Location {
		calendar: String,
		id: String,
		location: String,
	},
	Status {
		task: Event,
		status: crate::timeblocking::TaskStatus,
	},
	TaskEdit {
		task: Event,
		change: task_edit::Change,
		order: i64,
		/// The event a task leaving Google Tasks becomes, named when the
		/// edit was recorded: the one shown since, so the one Google gets.
		#[serde(default)]
		scheduled_as: Option<String>,
	},
	Delete {
		calendar: String,
		id: String,
		scope: SaveScope,
		notify: bool,
		/// The block as shown, when the tasks planned in the occurrences
		/// deleted go too rather than being taken out of the block.
		#[serde(default)]
		with_tasks: Option<Box<Event>>,
	},
	DeleteTask {
		task: Event,
		calendar: Option<String>,
	},
	Create {
		id: String,
		calendar: String,
		title: String,
		description: String,
		color: Option<String>,
		start: DateTime<Local>,
		end: DateTime<Local>,
		recurrence: Vec<String>,
		projects: Vec<u64>,
		// Jobs queued before labels were sent have none.
		#[serde(default)]
		labels: Vec<String>,
		all_day: bool,
		/// The key shared with the other half of an All-day combined pair.
		#[serde(default)]
		pair: Option<String>,
		#[serde(default)]
		task_data: Option<task_db::TaskData>,
		options: Option<event_options::EventOptions>,
		meeting: Option<meeting::Form>,
	},
	Sleep {
		event: Event,
		new: bool,
	},
	HabitCompleted {
		event: Event,
	},
	Reply {
		/// The occurrence or one-off answered, as it will show once answered.
		event: Event,
		email: String,
		response: meeting::Response,
		/// The series answered along with it: its master is what is sent,
		/// and its occurrences are fetched again once Google takes the
		/// answer, as the answer only holds the master. Replies queued
		/// before series could be answered have none.
		#[serde(default)]
		series: Option<String>,
	},
	CreateHabit {
		id: String,
		draft: EditDraft,
		color: Option<String>,
		habit: String,
	},
	CreateCalendarTask {
		task: Box<Event>,
	},
	CreateTask {
		task: Box<Event>,
		notes: String,
		due: Option<NaiveDate>,
		metadata: Option<crate::timeblocking::Metadata>,
	},
	/// A new task an earlier try did not get to Google, as it is by now: on
	/// any list or day, finished or not (see [`Unsent`]).
	NewTask {
		task: Box<Event>,
	},
}
/// A write that has been recorded locally and is on its way to Google.
#[derive(Clone)]
struct Write {
	/// `google_entities.id` of the item it changes.
	entity: String,
	/// What it does, for the log: "Edit task Title “Buy milk”".
	label: String,
	job: Job,
	/// Told Google's answer, for a caller waiting on it (see [`submit_and_wait`]).
	done: Option<Answer>,
	/// The caller's stack before an event insert crosses to the Google worker.
	submitted_at: Option<Arc<Backtrace>>,
	/// Its place among the writes recorded by this process.
	sequence: u64,
}

/// A new task Google does not have yet, kept per `google_entities` row in the
/// local-only document [`UNSENT`] from when it is made until Google has it.
/// Its row is the only copy there is, so a failed write does not drop it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Unsent {
	/// A try to send it failed. From then on it is sent as its row has it,
	/// since the edits made meanwhile have nothing on Google to change.
	failed: bool,
	/// How many syncs have sent it again, and when the last one did.
	retries: u32,
	tried_at: Option<DateTime<Utc>>,
}

/// The `device_state` key holding each new task's [`Unsent`].
const UNSENT: &str = task_db::keys::GOOGLE_NEW_TASKS;

impl Unsent {
	fn of(job: &Job) -> Option<Self> {
		matches!(
			job,
			Job::CreateTask { .. } | Job::CreateCalendarTask { .. } | Job::NewTask { .. }
		)
		.then(Self::default)
	}

	/// Whether a sync may send it again. The first may at once, as the network
	/// is likely back; a task Google keeps refusing is tried ever less often.
	fn due(&self, now: DateTime<Utc>) -> bool {
		self.tried_at
			.is_none_or(|tried| now - tried >= chrono::Duration::minutes(1 << self.retries.min(6)))
	}
}

fn read_unsent(tx: &rusqlite::Connection) -> Result<HashMap<String, Unsent>, String> {
	read_records(tx, UNSENT)
}

/// Numbers writes as they are recorded, inside their transaction.
static WRITE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Per database and item, the last write already part of a new task when it
/// was sent as its row had it. Those still waiting their turn have nothing
/// left to do.
static COVERED: Mutex<Option<HashMap<(PathBuf, String), u64>>> = Mutex::new(None);

fn covered(path: &Path, write: &Write) -> bool {
	COVERED.lock().is_ok_and(|map| {
		map.as_ref()
			.and_then(|map| map.get(&(path.to_owned(), write.entity.clone())))
			.is_some_and(|last| *last >= write.sequence)
	})
}

/// What to send for `write`, given that its item may not be on Google yet.
enum Sending {
	/// The write as it was made.
	AsMade,
	/// The new task as its row has it, with every write up to this one.
	NewTask(Box<Event>, u64),
	/// Nothing: Google never had what this deletes.
	Nothing,
}

fn sending_for(path: &Path, write: &Write) -> Result<Sending, String> {
	let mut db = task_db::Database::open(path)?;
	// Immediate, so no write is recorded between reading the row and the count.
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let Some(unsent) = read_unsent(&tx)?.remove(&write.entity) else {
		return Ok(Sending::AsMade);
	};
	if matches!(write.job, Job::Delete { .. } | Job::DeleteTask { .. }) {
		return Ok(Sending::Nothing);
	}
	if !unsent.failed {
		return Ok(Sending::AsMade);
	}
	let (calendar, id) = columns(&write.entity);
	let json: Option<String> = tx
		.query_row(
			"SELECT event FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
			[calendar, id],
			|r| r.get(0),
		)
		.optional()
		.map_err(|e| e.to_string())?
		.flatten();
	match json {
		// Deleted since, by a write still to come.
		None => Ok(Sending::Nothing),
		Some(json) => Ok(Sending::NewTask(
			serde_json::from_str(&json).map_err(|e| e.to_string())?,
			WRITE_SEQUENCE.load(Ordering::Relaxed),
		)),
	}
}

/// Marks the new tasks due another try as sending, and returns their writes.
fn claim_unsent(path: &Path, now: DateTime<Utc>) -> Result<Vec<Write>, String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let mut unsent = read_unsent(&tx)?;
	if unsent.is_empty() {
		return Ok(Vec::new());
	}
	let cutoff = stale_cutoff();
	let mut writes = Vec::new();
	for entity in unsent.keys().cloned().collect::<Vec<_>>() {
		let (calendar, id) = columns(&entity);
		let row = tx
			.query_row(
				"SELECT event,sending_since FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[calendar, id],
				|r| {
					Ok((
						r.get::<_, Option<String>>(0)?,
						r.get::<_, Option<String>>(1)?,
					))
				},
			)
			.optional()
			.map_err(|e| e.to_string())?;
		let Some((json, sending_since)) = row else {
			unsent.remove(&entity);
			continue;
		};
		// Another process may be sending it.
		if in_flight(path, &entity) || sending_since.is_some_and(|since| since >= cutoff) {
			continue;
		}
		let (Some(json), Some(record)) = (json, unsent.get_mut(&entity)) else {
			continue;
		};
		if !record.due(now) {
			continue;
		}
		let task: Event = serde_json::from_str(&json).map_err(|e| e.to_string())?;
		record.failed = true;
		record.retries += 1;
		record.tried_at = Some(now);
		tx.execute(
			"UPDATE google_entities SET sending_since=?3 WHERE calendar_id=?1 AND event_id=?2",
			params![calendar, id, crate::clock::utc_now().to_rfc3339()],
		)
		.map_err(|e| e.to_string())?;
		let job = Job::NewTask {
			task: Box::new(task.clone()),
		};
		writes.push(Write {
			label: describe(&job, Some(&task)),
			entity,
			job,
			done: None,
			submitted_at: None,
			sequence: WRITE_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
		});
	}
	write_records(&tx, UNSENT, &unsent)?;
	tx.commit().map_err(|e| e.to_string())?;
	for write in &writes {
		begin(path, &write.entity);
	}
	Ok(writes)
}

/// Sends the tasks made here that Google does not have yet, as after a sync,
/// which shows that Google can be reached.
pub(super) fn send_unsent() {
	if crate::config::isolated() {
		return;
	}
	let Some(path) = task_db::path() else {
		return;
	};
	if let Err(error) =
		claim_unsent(&path, crate::clock::utc_now()).and_then(|writes| dispatch(&path, writes))
	{
		log::warn!("could not send new tasks again: {error}");
	}
}

/// The `documents` key holding each pending delete's [`Deleting`], by
/// `google_entities` row. Not shared with other devices.
const DELETES: &str = task_db::keys::GOOGLE_DELETES;

/// How long after Google confirmed a delete the other items it took along
/// are still kept out of view. A fetch made since shows them gone anyway;
/// this only covers the moment before one has.
const DELETE_SETTLING: chrono::Duration = chrono::Duration::minutes(2);

/// The records kept by `google_entities` row in the document `key`.
fn read_records<T: serde::de::DeserializeOwned>(
	tx: &rusqlite::Connection,
	key: &str,
) -> Result<HashMap<String, T>, String> {
	let json: Option<String> = tx
		.query_row("SELECT value FROM device_state WHERE key=?1", [key], |r| {
			r.get(0)
		})
		.optional()
		.map_err(|e| e.to_string())?;
	// An unreadable record only costs the other items' locked look.
	Ok(json
		.and_then(|json| serde_json::from_str(&json).ok())
		.unwrap_or_default())
}

fn write_records<T: Serialize>(
	tx: &rusqlite::Connection,
	key: &str,
	records: &HashMap<String, T>,
) -> Result<(), String> {
	let json = serde_json::to_string(records).map_err(|e| e.to_string())?;
	tx.execute(
        "INSERT INTO device_state(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, json],
    )
    .map_err(|e| e.to_string())?;
	Ok(())
}

/// The `documents` key holding each pending series edit's [`SeriesEdit`],
/// by `google_entities` row. Not shared with other devices. Its counter
/// counts towards the overlay's (see [`crate::local_changes`]), so settling
/// an edit unlocks what it locked.
pub const SERIES_EDITS: &str = task_db::keys::GOOGLE_SERIES_EDITS;

/// How long after Google confirmed a series edit what it changed may stay
/// locked, should the process that sent it stop before settling it.
const SERIES_SETTLING: chrono::Duration = chrono::Duration::minutes(2);

/// How many entries [`LOG`] keeps.
const LOG_LIMIT: usize = 200;

/// A write still marked as sending after this long was cut off (the process
/// that sent it quit or crashed). Its item is unlocked and falls back to what
/// Google has.
const STALE_SENDING: chrono::Duration = chrono::Duration::minutes(10);

fn stale_cutoff() -> String {
	(crate::clock::utc_now() - STALE_SENDING).to_rfc3339()
}

/// Forgets local copies whose write was cut off before Google answered, but
/// for new tasks, which are nowhere else.
fn release_stale(tx: &rusqlite::Connection) -> rusqlite::Result<usize> {
	tx.execute(
		"DELETE FROM google_entities WHERE sending_since IS NOT NULL AND sending_since < ?1
		 AND (event IS NULL OR calendar_id||char(10)||event_id NOT IN
		   (SELECT key FROM json_each(COALESCE((SELECT value FROM device_state WHERE key=?2),'{}'))))",
		[stale_cutoff().as_str(), UNSENT],
	)
}

pub fn new_id() -> Result<String, String> {
	let mut b = [0u8; 16];
	getrandom::fill(&mut b).map_err(|e| e.to_string())?;
	Ok(b.iter().map(|v| format!("{v:02x}")).collect())
}
/// An item's identity in memory: the calendar and ID its `google_entities`
/// row is keyed by, joined. It names writes and keys the local-only
/// documents [`DELETES`] and [`SERIES_EDITS`]; [`columns`] splits it for SQL.
fn key(calendar: &str, id: &str) -> String {
	format!("{calendar}\n{id}")
}

/// The `(calendar_id, event_id)` of an identity from [`key`].
fn columns(entity: &str) -> (&str, &str) {
	entity.split_once('\n').unwrap_or((entity, ""))
}

/// Shows `event` (or, for `None`, the item's removal) locally at once, locked
/// until Google answers, and sends `job` to Google in the background.
pub fn submit(job: Job, event: Option<&Event>, calendar: &str, id: &str) -> Result<(), String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	let writes = record_in(&path, job, event, calendar, id)?;
	dispatch(&path, writes)
}

/// Publish both halves of a combined edit in one local revision.
pub(super) fn submit_pair(
	edits: Vec<(Job, Event)>,
	removed: Option<Event>,
	scope: SaveScope,
) -> Result<(), String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	let mut db = task_db::Database::open(&path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|error| error.to_string())?;
	let mut writes = Vec::new();
	for (job, event) in edits {
		let source = match &job {
			Job::Edit { original, .. } => original.as_ref(),
			_ => &event,
		};
		let (calendar, id) = (source.calendar_id.clone(), source.id.clone());
		writes.push(record_tx(&tx, job, Some(&event), &calendar, &id)?);
	}
	if let Some(event) = removed {
		let job = Job::Delete {
			calendar: event.calendar_id.clone(),
			id: event.id.clone(),
			scope,
			notify: false,
			with_tasks: None,
		};
		writes.extend(record_with_dependents(
			&tx,
			job,
			None,
			&event.calendar_id,
			&event.id,
		)?);
	}
	tx.commit().map_err(|error| error.to_string())?;
	for write in &writes {
		begin(&path, &write.entity);
	}
	dispatch(&path, writes)
}

/// [`submit`], then waits for Google's answer to the write itself (not to
/// the edits it brings along), for a caller with nothing to show until then.
/// Blocking: call it from a worker thread.
pub fn submit_and_wait(
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<(), String> {
	submit_for_answer(job, event, calendar, id)
		.map(|_| ())
		.map_err(Into::into)
}

/// Waits for the event insert to return its identity and links.
pub(super) fn submit_event_and_wait(
	job: Job,
	event: &Event,
) -> Result<api::Inserted, google::GoogleError> {
	match submit_for_answer(job, Some(event), &event.calendar_id, &event.id)? {
		Some(Mapping::Inserted { event, .. }) => Ok(event),
		_ => Err("Google Calendar did not confirm the new event".into()),
	}
}

fn submit_for_answer(job: Job, event: Option<&Event>, calendar: &str, id: &str) -> WriteResult {
	let path = task_db::path().ok_or("Cannot locate database")?;
	let mut writes = record_in(&path, job, event, calendar, id)?;
	let (sender, answer) = mpsc::channel();
	writes[0].done = Some(sender);
	dispatch(&path, writes)?;
	answer
		.recv()
		.map_err(|_| "The Google worker stopped before answering")?
}

fn dispatch(path: &Path, writes: Vec<Write>) -> Result<(), String> {
	for mut write in writes {
		if matches!(write.job, Job::Create { .. }) {
			write.submitted_at = Some(Arc::new(Backtrace::force_capture()));
		}
		log_write(format!("Saving to Google: {}", write.label), false);
		// Test runs keep everything local: nothing may reach Google.
		if crate::config::isolated() {
			let entity = write.entity.clone();
			send_in(path, write, |job| match job {
				Job::Create { id, calendar, .. } => Ok(Some(Mapping::Inserted {
					event: api::Inserted {
						id: id.clone(),
						..Default::default()
					},
					local: id,
					calendar,
				})),
				_ => Ok(None),
			})?;
			settle_series(path, &entity)?;
		} else {
			worker(path).send(Work::Write(Box::new(write)));
		}
	}
	Ok(())
}

/// How far ahead time blocks are kept in step. Further days are put right
/// once they come this close.
const RECONCILE_DAYS: i64 = 56;

pub fn cached_event(calendar: &str, id: &str) -> Result<Option<Event>, String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	super::repository::event(&path, calendar, id)
}

pub fn edit_task(
	task: Event,
	settings: &CalendarSettings,
	change: task_edit::Change,
	order: i64,
) -> Result<Event, String> {
	if leaves_series(&task, &change) {
		return detach(task, settings, change, order);
	}
	if matches!(change, task_edit::Change::JoinBlockSeries { .. })
		&& task.details.recurring_event_id.is_some()
	{
		return Err("A task that already repeats cannot also repeat with a time block".into());
	}
	let (calendar, id) = (task.calendar_id.clone(), task.id.clone());
	let (shown, job) = task_edit_job(task, settings, change, order)?;
	submit(job, Some(&shown), &calendar, &id)?;
	Ok(shown)
}

/// A stream edit can change several tasks. Publish the whole local plan in
/// one transaction before dispatching its calendar writes in order.
pub(crate) fn save_block_plan(
	block: &Event,
	streams: Option<Vec<crate::timeblocking::planner::Stream>>,
	placements: Vec<(Event, crate::timeblocking::planner::Placement)>,
	settings: &CalendarSettings,
) -> Result<Vec<Event>, String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	let mut edits = Vec::new();
	for (task, placement) in placements {
		let source = (task.calendar_id.clone(), task.id.clone());
		let (shown, job) =
			task_edit_job(task, settings, task_edit::Change::BlockPlan(placement), 0)?;
		edits.push((shown, job, source));
	}
	if let Some(streams) = streams {
		let mut draft = EditDraft::from_event(block);
		draft.options.block_streams = streams;
		let mut shown = block.clone();
		shown.details.options = draft.options.clone();
		let job = Job::Edit {
			original: Box::new(block.clone()),
			description: block.details.description.clone(),
			draft,
			scope: SaveScope::Current,
			color: None,
		};
		edits.push((shown, job, (block.calendar_id.clone(), block.id.clone())));
	}
	let mut db = task_db::Database::open(&path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|error| error.to_string())?;
	let mut writes = Vec::new();
	let mut shown = Vec::new();
	for (mut event, job, (calendar, id)) in edits {
		writes.push(record_tx(&tx, job, Some(&event), &calendar, &id)?);
		event.details.sending = true;
		shown.push(event);
	}
	tx.commit().map_err(|error| error.to_string())?;
	for write in &writes {
		begin(&path, &write.entity);
	}
	dispatch(&path, writes)?;
	Ok(shown)
}

/// The task as `change` leaves it, to show until Google answers, and the job
/// that sends the change.
///
/// A task leaving Google Tasks becomes a new event, named after the Google
/// Task it leaves (see [`calendar_tasks::scheduled_id`]). The task shown may
/// still carry an ID it had before, such as the one it was created under,
/// so the name is worked out from the ID Google knows it by now, and the job
/// carries it. Named again once sent, it could differ from the one shown,
/// which a later edit would then create as a second copy of the task.
///
/// [`calendar_tasks::scheduled_id`]: super::calendar_tasks::scheduled_id
fn task_edit_job(
	mut task: Event,
	settings: &CalendarSettings,
	change: task_edit::Change,
	order: i64,
) -> Result<(Event, Job), String> {
	let mut db = task_db::open()?;
	if task.details.task_data.is_none() {
		task.details.task_data = Some(db.import(&task)?);
	}
	let original = task.clone();
	task = super::calendar_tasks::apply(task, settings, &change, order)?;
	let scheduled_as = if original.task_ref().is_some() && task.task_ref().is_none() {
		let (mut calendar, mut id) = (original.calendar_id.clone(), original.id.clone());
		resolve::identity(&id_map(db.connection())?, &mut calendar, &mut id)?;
		if calendar.starts_with(ids::TASK_LIST) && id.starts_with(ids::TASK) {
			let data = task
				.details
				.task_data
				.as_ref()
				.ok_or("Missing task metadata")?;
			task.id = super::calendar_tasks::scheduled_id(data.id, &id);
		} else {
			// It has left Google Tasks already, so this changes that event.
			task.id = id;
			task.calendar_id = calendar;
		}
		Some(task.id.clone())
	} else {
		None
	};
	let job = Job::TaskEdit {
		task: original,
		change,
		order,
		scheduled_as,
	};
	Ok((task, job))
}
/// Whether `change` takes one occurrence of a repeating task out of its
/// series. An item in a time block either repeats with the block or is a
/// one-off, so:
///
/// - an occurrence of a task repeating with a block that leaves the block
///   (for another block, another day, a time of its own, or the task lists)
///   leaves its series too, and
/// - an occurrence of a task with a repeat of its own goes into a block only
///   as a one-off, and goes back to the task lists as a task of its own,
///   leaving the rest of its series where it is.
fn leaves_series(task: &Event, change: &task_edit::Change) -> bool {
	use task_edit::Change;
	if !task.is_task() || task.details.recurring_event_id.is_none() {
		return false;
	}
	let block = matches!(change, Change::Block(..));
	if crate::timeblocking::is_follower(task) {
		block
			|| matches!(
				change,
				Change::Unassign
					| Change::Day(_)
					| Change::Time(..)
					| Change::Timed { .. }
					| Change::ClearSchedule
					| Change::Backlog(_)
					| Change::Inbox
					| Change::Triaged
			)
	} else {
		block
			|| matches!(
				change,
				Change::ClearSchedule | Change::Backlog(_) | Change::Inbox | Change::Triaged
			)
	}
}

/// Takes one occurrence out of its series: a task standing on its own takes
/// its place, with `change` made, and the occurrence is deleted.
fn detach(
	task: Event,
	settings: &CalendarSettings,
	change: task_edit::Change,
	order: i64,
) -> Result<Event, String> {
	let mut metadata = crate::timeblocking::metadata(&task);
	metadata.block = None;
	metadata.block_series = None;
	metadata.repeat_source = None;
	metadata.created_at = None;
	let notes = super::task_metadata::prose(&task.details.description).to_owned();
	let created = create_task(
		settings,
		&task.title,
		&notes,
		Some(task.start.date_naive()),
		Some(metadata),
	)?;
	submit(
		Job::Delete {
			calendar: task.calendar_id.clone(),
			id: task.id.clone(),
			scope: SaveScope::Current,
			notify: false,
			with_tasks: None,
		},
		None,
		&task.calendar_id,
		&task.id,
	)?;
	if matches!(change, task_edit::Change::Unassign) {
		return Ok(created);
	}
	edit_task(created, settings, change, order)
}

pub fn create_task(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
) -> Result<Event, String> {
	create_task_at(settings, title, notes, due, metadata, None)
}

/// Like [`create_task`], but returns only after Google has answered. Blocking:
/// call it from a short-lived process that exits as soon as it is done, such as
/// the browser extension's native host.
pub fn create_task_blocking(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
) -> Result<Event, String> {
	create_task_at_with(
		settings,
		title,
		notes,
		metadata,
		TaskSchedule {
			due,
			..Default::default()
		},
		true,
	)
}

/// Creates the complete reviewed draft in one write, including an optional clock time.
pub fn create_task_at(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
	schedule: Option<(DateTime<Local>, DateTime<Local>)>,
) -> Result<Event, String> {
	create_task_with_schedule(
		settings,
		title,
		notes,
		metadata,
		TaskSchedule {
			due,
			time: schedule,
			repeat: None,
		},
	)
}

#[derive(Default)]
pub struct TaskSchedule {
	pub due: Option<NaiveDate>,
	pub time: Option<(DateTime<Local>, DateTime<Local>)>,
	pub repeat: Option<crate::recurrence::Rule>,
}

/// Creates a task with its clock times and repeat rule in the initial write.
pub fn create_task_with_schedule(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	metadata: Option<crate::timeblocking::Metadata>,
	schedule: TaskSchedule,
) -> Result<Event, String> {
	create_task_at_with(settings, title, notes, metadata, schedule, false)
}

fn create_task_at_with(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	mut metadata: Option<crate::timeblocking::Metadata>,
	TaskSchedule { due, time, repeat }: TaskSchedule,
	wait: bool,
) -> Result<Event, String> {
	let due = if let Some((start, end)) = time {
		if end <= start {
			return Err("The task must end after it starts".into());
		}
		Some(start.date_naive())
	} else {
		due
	};
	let recurrence = if let Some(rule) =
		repeat.filter(|rule| rule.repeat != crate::recurrence::RepeatMode::Never)
	{
		let anchor = due
			.filter(|day| *day != crate::timeblocking::UNDATED)
			.ok_or("Give a repeating task a due date to start on")?;
		super::calendar_tasks::repeat_lines(
			&rule,
			anchor,
			time.map(|(start, _)| start.time()),
			metadata.get_or_insert_with(Default::default),
		)?
	} else {
		Vec::new()
	};

	let list = settings
		.inbox_list
		.as_deref()
		.unwrap_or(scheduled::LOCAL_INBOX);
	let start = at_clock(due.unwrap_or(crate::timeblocking::UNDATED), 0, 0);
	let mut task = Event {
		all_day: true,
		color: colors::TASK,
		details: Details {
			description: notes.into(),
			recurrence,
			sending: !wait,
			..Default::default()
		},
		..Event::new(
			format!("task:{}", new_id()?),
			ids::calendar_id(list),
			title,
			start,
			start + chrono::Duration::days(1),
		)
	};
	let mut db = task_db::open()?;
	let mut data = db.import(&task)?;
	if let Some(metadata) = &metadata {
		data.metadata = metadata.clone();
	}
	data.metadata.created_at = Some(crate::clock::utc_now());
	task.details.task_data = Some(data);
	let submit_job = |job: Job, event: Option<&Event>, calendar: &str, id: &str| {
		if wait {
			submit_and_wait(job, event, calendar, id)
		} else {
			submit(job, event, calendar, id)
		}
	};
	if let Some(day) = due {
		let change = time.map_or(task_edit::Change::Day(day), |(start, end)| {
			task_edit::Change::Time(start, end)
		});
		task = super::calendar_tasks::apply(task, settings, &change, 0)?;
		submit_job(
			Job::CreateCalendarTask {
				task: Box::new(task.clone()),
			},
			Some(&task),
			&task.calendar_id,
			&task.id,
		)?;
		return Ok(task);
	}
	submit_job(
		Job::CreateTask {
			task: Box::new(task.clone()),
			notes: notes.into(),
			due,
			metadata,
		},
		Some(&task),
		&task.calendar_id,
		&task.id,
	)?;
	Ok(task)
}

/// How long a local snapshot is kept after a Google fetch showed the item as
/// Google has it. It only guards against a fetch that started before the edit
/// was confirmed finishing after it, and no request takes anywhere near this.
const OBSERVED_RETENTION: chrono::Duration = chrono::Duration::hours(1);

#[cfg(test)]
mod tests {
	use super::*;
	fn db() -> (tempfile::TempDir, std::path::PathBuf) {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("zenosyne.sqlite3");
		task_db::Database::open(&path).unwrap();
		(dir, path)
	}
	fn edit_job(event: &Event) -> Job {
		Job::Edit {
			original: Box::new(event.clone()),
			draft: EditDraft::from_event(event),
			scope: SaveScope::Current,
			description: String::new(),
			color: None,
		}
	}
	/// Records an edit of the sample event, returning it and its write.
	fn edit(path: &Path, title: &str) -> (Event, Write) {
		edit_other(path, &super::super::sample_snapshot().events[0].id, title)
	}
	fn edit_other(path: &Path, id: &str, title: &str) -> (Event, Write) {
		let mut event = super::super::sample_snapshot().events.remove(0);
		event.id = id.into();
		event.title = title.into();
		let mut writes = record_in(
			path,
			edit_job(&event),
			Some(&event),
			&event.calendar_id,
			&event.id,
		)
		.unwrap();
		(event, writes.remove(0))
	}
	fn entities(path: &Path) -> i64 {
		task_db::Database::open(path)
			.unwrap()
			.connection()
			.query_row("SELECT count(*) FROM google_entities", [], |r| r.get(0))
			.unwrap()
	}
	/// The events as they would be without the sending marks, for comparing
	/// with the events they were made from.
	fn settled(mut events: Vec<Event>) -> Vec<Event> {
		for event in &mut events {
			event.details.sending = false;
		}
		events
	}

	#[test]
	fn new_tasks_return_pending_and_the_repository_clears_it_on_confirmation() {
		let settings = CalendarSettings::default();
		let day = crate::clock::now().date_naive();
		let start = at_clock(day, 10, 0);
		let created = [
			create_task(&settings, "Undated task", "", None, None).unwrap(),
			create_task(&settings, "Dated task", "", Some(day), None).unwrap(),
			create_task_at(
				&settings,
				"Timed task",
				"",
				None,
				None,
				Some((start, start + chrono::Duration::minutes(30))),
			)
			.unwrap(),
		];
		assert!(created.iter().all(|task| task.details.sending));
		let blocking = create_task_blocking(&settings, "Confirmed task", "", None, None).unwrap();
		assert!(!blocking.details.sending);

		// In isolated tests the worker settles each write with a simulated
		// Google acknowledgement, which the repository projects on read.
		let path = task_db::path().unwrap();
		let read = super::super::repository::read(&path, &[day], 0).unwrap();
		for task in created {
			let confirmed = read
				.snapshot
				.events
				.iter()
				.find(|event| event.id == task.id);
			assert!(
				confirmed.is_some_and(|event| !event.details.sending),
				"{}",
				task.title
			);
		}
	}

	#[test]
	fn an_edit_is_shown_locked_at_once_and_unlocked_when_google_accepts_it() {
		let (_dir, path) = db();
		let (event, write) = edit(&path, "locked");
		let mut shown = Vec::new();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown[0].title, "locked");
		assert!(shown[0].details.sending);
		send_in(&path, write, |_| Ok(None)).unwrap();
		let mut shown = vec![event.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown, [event]);
		assert!(!shown[0].details.sending);
	}
	#[test]
	fn a_refused_write_drops_the_local_copy_so_google_shows_through() {
		let (_dir, path) = db();
		let (_, mut write) = edit(&path, "refused");
		let (done, answer) = mpsc::channel();
		write.done = Some(done);
		let submitted_at = Arc::new(Backtrace::force_capture());
		write.submitted_at = Some(submitted_at.clone());
		let origin = std::thread::scope(|scope| {
			scope
				.spawn(|| {
					let mut captured = None;
					send_in(&path, write, |_| {
						let error =
							google::GoogleError::from_status("Google Calendar", 404, "Not Found");
						captured = Some(error.backtrace.clone());
						Err(error)
					})
					.unwrap();
					captured.unwrap()
				})
				.join()
				.unwrap()
		});
		let error = answer.recv().unwrap().err().unwrap();
		assert!(Arc::ptr_eq(&error.backtrace, &origin));
		assert!(Arc::ptr_eq(
			error.submitted_at.as_ref().unwrap(),
			&submitted_at
		));
		assert!(error.diagnostics().contains("Write submission stack trace"));
		assert_eq!(entities(&path), 0);
		let mut fetched = Vec::new();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
	}
	/// A new Inbox task as [`create_task`] records it, in the database at `path`.
	fn new_task(path: &Path, title: &str) -> (Event, Write) {
		let start = at_clock(crate::timeblocking::UNDATED, 0, 0);
		let mut task = Event {
			all_day: true,
			color: colors::TASK,
			..Event::new(
				format!("task:{}", new_id().unwrap()),
				scheduled::LOCAL_INBOX,
				title,
				start,
				start + chrono::Duration::days(1),
			)
		};
		let data = task_db::Database::open(path)
			.unwrap()
			.import(&task)
			.unwrap();
		task.details.task_data = Some(data);
		let job = Job::CreateTask {
			task: Box::new(task.clone()),
			notes: String::new(),
			due: None,
			metadata: None,
		};
		let mut writes = record_in(path, job, Some(&task), &task.calendar_id, &task.id).unwrap();
		(task, writes.remove(0))
	}
	/// The items a view shows without fetching anything.
	fn shown(path: &Path) -> Vec<Event> {
		super::super::repository::all_events(path).unwrap()
	}

	#[test]
	fn a_new_task_google_never_got_stays_in_the_list() {
		let (_dir, path) = db();
		let (task, write) = new_task(&path, "Buy milk");
		send_in(&path, write, |_| Err("offline".into())).unwrap();
		let events = shown(&path);
		assert_eq!(events.len(), 1, "the only copy of the task is kept");
		assert_eq!(events[0].id, task.id);
		assert!(events[0].details.unsynced, "and shown as not synced");
		assert!(!events[0].details.sending, "but it can still be changed");
		// A sync that does not have it leaves it alone, however often.
		for _ in 0..2 {
			let mut fetched = Vec::new();
			overlay(&path, &mut fetched, Some(crate::clock::now())).unwrap();
			assert_eq!(fetched.len(), 1);
		}
	}

	/// Renames `task` as an editor does, in the database at `path`.
	fn rename(path: &Path, task: &Event, title: &str) -> (Event, Write) {
		let mut renamed = task.clone();
		renamed.title = title.into();
		let job = Job::TaskEdit {
			task: task.clone(),
			change: task_edit::Change::Title(title.into()),
			order: 0,
			scheduled_as: None,
		};
		let mut writes = record_in(path, job, Some(&renamed), &task.calendar_id, &task.id).unwrap();
		(renamed, writes.remove(0))
	}
	/// Google takes the new task `job`, which has to be titled `title`.
	fn accept(job: Job, title: &str) -> Result<Option<Mapping>, google::GoogleError> {
		let Job::NewTask { task } = job else {
			panic!("the task is not on Google, so it has to be created");
		};
		assert_eq!(task.title, title);
		Ok(Some(Mapping::Identity(
			ids::bare_task(&task.id).into(),
			"google".into(),
			"tasks:list".into(),
		)))
	}

	#[test]
	fn a_later_sync_sends_a_kept_task_as_it_is_by_then() {
		let (_dir, path) = db();
		let (task, write) = new_task(&path, "Buy milk");
		send_in(&path, write, |_| Err("offline".into())).unwrap();
		let (_, edit) = rename(&path, &task, "Buy oat milk");
		send_in(&path, edit, |job| {
			accept(job, "Buy oat milk")?;
			Err("still offline".into())
		})
		.unwrap();
		assert_eq!(shown(&path)[0].title, "Buy oat milk");
		assert!(shown(&path)[0].details.unsynced);

		let now = crate::clock::utc_now();
		let mut writes = claim_unsent(&path, now).unwrap();
		assert_eq!(writes.len(), 1);
		assert!(shown(&path)[0].details.sending, "locked while it is sent");
		assert!(claim_unsent(&path, now).unwrap().is_empty(), "sent once");
		send_in(&path, writes.remove(0), |job| accept(job, "Buy oat milk")).unwrap();
		let events = shown(&path);
		assert_eq!(events.len(), 1);
		assert!(!events[0].details.unconfirmed());
		assert!(claim_unsent(&path, now).unwrap().is_empty());
	}

	#[test]
	fn a_task_google_keeps_refusing_is_tried_ever_less_often() {
		let (_dir, path) = db();
		let (_, write) = new_task(&path, "Buy milk");
		send_in(&path, write, |_| Err("refused".into())).unwrap();
		let now = crate::clock::utc_now();
		let mut retry = |minutes| {
			let writes = claim_unsent(&path, now + chrono::Duration::minutes(minutes)).unwrap();
			let tried = !writes.is_empty();
			for write in writes {
				send_in(&path, write, |_| Err("refused".into())).unwrap();
			}
			tried
		};
		assert_eq!(
			[0, 1, 2, 5, 6].map(&mut retry),
			[true, false, true, false, true]
		);
		assert!(shown(&path)[0].details.unsynced);
	}

	#[test]
	fn edits_made_while_a_task_is_created_go_with_it_when_that_failed() {
		let (_dir, path) = db();
		let (task, create) = new_task(&path, "one");
		let (task, second) = rename(&path, &task, "two");
		let (task, third) = rename(&path, &task, "three");
		send_in(&path, create, |_| Err("timed out".into())).unwrap();
		send_in(&path, second, |job| accept(job, "three")).unwrap();
		send_in(&path, third, |_| panic!("already part of the new task")).unwrap();
		assert!(!shown(&path)[0].details.unconfirmed());
		// From here on it is a task like any other.
		let (_, fourth) = rename(&path, &task, "four");
		send_in(&path, fourth, |job| {
			assert!(matches!(job, Job::TaskEdit { .. }));
			Ok(None)
		})
		.unwrap();
		assert_eq!(shown(&path)[0].title, "four");
	}

	#[test]
	fn deleting_a_task_google_never_got_only_forgets_it() {
		let (_dir, path) = db();
		let (task, write) = new_task(&path, "Buy milk");
		send_in(&path, write, |_| Err("offline".into())).unwrap();
		// An edit still waiting its turn does not bring it back either.
		let (task, edit) = rename(&path, &task, "Buy oat milk");
		let job = Job::DeleteTask {
			task: task.clone(),
			calendar: None,
		};
		let mut delete = record_in(&path, job, None, &task.calendar_id, &task.id).unwrap();
		send_in(&path, edit, |_| panic!("it has been deleted")).unwrap();
		send_in(&path, delete.remove(0), |_| panic!("Google never had it")).unwrap();
		assert!(shown(&path).is_empty());
		assert_eq!(entities(&path), 0);
		assert!(
			claim_unsent(&path, crate::clock::utc_now())
				.unwrap()
				.is_empty()
		);
	}

	#[test]
	fn a_new_task_survives_the_app_quitting_before_google_answered() {
		let (_dir, path) = db();
		let (_, write) = new_task(&path, "Buy milk");
		// As after a restart: this process has nothing on its way.
		end(&path, &write.entity);
		assert!(
			claim_unsent(&path, crate::clock::utc_now())
				.unwrap()
				.is_empty()
		);
		task_db::Database::open(&path)
			.unwrap()
			.connection()
			.execute(
				"UPDATE google_entities SET sending_since='2000-01-01T00:00:00+00:00'",
				[],
			)
			.unwrap();
		let day = crate::clock::now().date_naive();
		observe_range(&path, &[], day, day, crate::clock::now(), 0, true).unwrap();
		assert!(shown(&path)[0].details.unsynced);
		assert_eq!(
			claim_unsent(&path, crate::clock::utc_now()).unwrap().len(),
			1
		);
	}

	#[test]
	fn a_caller_waiting_for_the_answer_is_told_and_nothing_is_kept() {
		let (_dir, path) = db();
		let (_, mut write) = new_task(&path, "From the browser");
		let (done, answer) = mpsc::channel();
		write.done = Some(done);
		send_in(&path, write, |_| Err("offline".into())).unwrap();
		assert!(answer.recv().unwrap().is_err());
		assert!(shown(&path).is_empty());
		assert!(
			claim_unsent(&path, crate::clock::utc_now())
				.unwrap()
				.is_empty()
		);
	}

	#[test]
	fn a_new_task_stays_in_the_list_when_google_puts_it_on_a_list_of_its_own() {
		let (_dir, path) = db();
		let (task, write) = new_task(&path, "Buy milk");
		send_in(&path, write, |_| {
			Ok(Some(Mapping::Identity(
				ids::bare_task(&task.id).into(),
				"google".into(),
				"tasks:list".into(),
			)))
		})
		.unwrap();
		// The next sync finds it on the list Google calls Inbox.
		let mut fetched = task.clone();
		fetched.id = "task:google".into();
		fetched.calendar_id = "tasks:list".into();
		let mut events = vec![fetched];
		overlay(&path, &mut events, Some(crate::clock::now())).unwrap();
		assert_eq!(events.len(), 1, "shown once, not hidden or doubled");
		assert_eq!(events[0].id, task.id);
		assert_eq!(events[0].calendar_id, "tasks:list");
	}

	#[test]
	fn a_refused_task_write_restores_the_cached_task() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:cached".into();
		task.calendar_id = "tasks:list".into();
		super::super::repository::save_tasks(&path, std::slice::from_ref(&task), true).unwrap();
		let mut edited = task.clone();
		edited.title = "never reached Google".into();
		let mut writes = record_in(
			&path,
			Job::Status {
				task: task.clone(),
				status: crate::timeblocking::TaskStatus::Active,
			},
			Some(&edited),
			&task.calendar_id,
			&task.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Err("offline".into())).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		let restored = restored.iter().find(|e| e.id == task.id).unwrap();
		assert_eq!(restored.title, task.title);
		assert!(!restored.details.sending);
	}
	#[test]
	fn an_item_stays_locked_until_its_last_write_is_answered() {
		let (_dir, path) = db();
		let (_, first) = edit(&path, "first");
		let (_, second) = edit(&path, "second");
		// The first is refused, but the second still carries what is wanted.
		send_in(&path, first, |_| Err("refused".into())).unwrap();
		let mut shown = Vec::new();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown[0].title, "second");
		assert!(shown[0].details.sending);
		send_in(&path, second, |_| Ok(None)).unwrap();
		let mut shown = Vec::new();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown[0].title, "second");
		assert!(!shown[0].details.sending);
	}
	#[test]
	fn edit_while_sending_survives_the_older_acknowledgement() {
		let (_dir, path) = db();
		let (first, write) = edit(&path, "first");
		let mut later = None;
		send_in(&path, write, |_| {
			later = Some(edit(&path, "edited during network request").1);
			Ok(None)
		})
		.unwrap();
		let mut fetched = vec![first];
		overlay(&path, &mut fetched, Some(crate::clock::now())).unwrap();
		assert_eq!(fetched[0].title, "edited during network request");
		assert!(fetched[0].details.sending);
		send_in(&path, later.unwrap(), |_| Ok(None)).unwrap();
		let mut fetched = Vec::new();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(!fetched[0].details.sending);
	}
	#[test]
	fn a_write_cut_off_long_ago_unlocks_its_item() {
		let (_dir, path) = db();
		let (event, _write) = edit(&path, "the app quit before Google answered");
		task_db::Database::open(&path)
			.unwrap()
			.connection()
			.execute(
				"UPDATE google_entities SET sending_since='2000-01-01T00:00:00+00:00'",
				[],
			)
			.unwrap();
		let mut fetched = Vec::new();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
		let day = event.start.date_naive();
		observe_range(&path, &[], day, day, crate::clock::now(), 0, true).unwrap();
		assert_eq!(entities(&path), 0);
	}
	#[test]
	fn writes_are_labelled_with_what_they_do() {
		let (_dir, path) = db();
		let (_, write) = edit_other(&path, "a", "Standup");
		assert_eq!(write.label, "Edit event Current “Standup”");
		let task = super::super::sample_snapshot().events.remove(0);
		assert_eq!(
			describe(
				&Job::DeleteTask {
					task: task.clone(),
					calendar: None
				},
				None
			),
			format!("Delete task “{}”", task.title)
		);
	}
	#[test]
	fn ids_follow_chains_of_moves_only_from_the_matching_calendar() {
		let overlay = Overlay {
			aliases: [("b", "a"), ("c", "b"), ("x", "x")]
				.into_iter()
				.map(|(remote, local)| {
					(("calendar".to_owned(), remote.to_owned()), local.to_owned())
				})
				.collect(),
			entities: Vec::new(),
			day_start_hour: 0,
		};
		assert_eq!(overlay.local_id("calendar", "c").as_deref(), Some("a"));
		assert_eq!(
			overlay.local_id("calendar", "task:c").as_deref(),
			Some("task:a")
		);
		assert_eq!(overlay.local_id("calendar", "b").as_deref(), Some("a"));
		assert_eq!(overlay.local_id("calendar", "unknown"), None);
		assert_eq!(overlay.local_id("other", "c"), None);
		// A self-mapping cannot loop.
		assert_eq!(overlay.local_id("calendar", "x").as_deref(), Some("x"));
	}
	#[test]
	fn hidden_metadata_follows_a_calendar_move_and_stays_at_the_source_on_failure() {
		for success in [true, false] {
			let (_dir, path) = db();
			let mut snapshot = super::super::sample_snapshot();
			let original = snapshot.events[0].clone();
			snapshot.events = vec![original.clone()];
			super::super::repository::seed(&path, &snapshot, &[snapshot.day], 0);
			let mut moved = original.clone();
			moved.calendar_id = "destination".into();
			let mut job = edit_job(&original);
			let Job::Edit { draft, .. } = &mut job else {
				unreachable!()
			};
			draft.hidden = Some(true);
			draft.calendar_id.clone_from(&moved.calendar_id);
			let write = record_in(
				&path,
				job,
				Some(&moved),
				&original.calendar_id,
				&original.id,
			)
			.unwrap()
			.remove(0);
			let read = || super::super::repository::all_events(&path).unwrap();
			let pending = read();
			assert_eq!(pending[0].calendar_id, moved.calendar_id);
			assert!(pending[0].details.hidden);
			send_in(&path, write, |_| {
				if success {
					Ok(None)
				} else {
					Err("Move refused".into())
				}
			})
			.unwrap();
			let saved = read();
			let calendar = if success {
				&moved.calendar_id
			} else {
				&original.calendar_id
			};
			assert_eq!(&saved[0].calendar_id, calendar);
			assert!(saved[0].details.hidden);
			super::super::hidden::set_at(&path, calendar, &original.id, false).unwrap();
			assert!(!read()[0].details.hidden);
		}
	}

	#[test]
	fn edits_and_deletions_preserve_matching_ids_on_other_calendars() {
		let (_dir, path) = db();
		let (a, a_edit) = edit(&path, "calendar A edit");
		let mut b = a.clone();
		b.calendar_id = "other-calendar".into();
		b.title = "calendar B edit".into();
		record_in(&path, edit_job(&b), Some(&b), &b.calendar_id, &b.id).unwrap();
		let mut events = vec![a.clone(), b.clone()];
		overlay(&path, &mut events, None).unwrap();
		let events = settled(events);
		assert_eq!(events.len(), 2);
		assert!(events.contains(&a));
		assert!(events.contains(&b));
		let mut writes = record_in(
			&path,
			Job::Delete {
				calendar: a.calendar_id.clone(),
				id: a.id.clone(),
				scope: SaveScope::Current,
				notify: false,
				with_tasks: None,
			},
			None,
			&a.calendar_id,
			&a.id,
		)
		.unwrap();
		let mut events = events;
		overlay(&path, &mut events, None).unwrap();
		assert_eq!(settled(events.clone()).len(), 2);
		send_in(&path, a_edit, |_| Ok(None)).unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		overlay(&path, &mut events, None).unwrap();
		assert_eq!(settled(events), [b]);
	}

	#[test]
	fn moved_ids_on_other_calendars_are_not_remapped_or_removed() {
		let (_dir, path) = db();
		let (local, write) = edit(&path, "local");
		send_in(&path, write, |_| {
			Ok(Some(Mapping::Identity(
				local.id.clone(),
				"remote".into(),
				"destination".into(),
			)))
		})
		.unwrap();
		let mut moved = local.clone();
		moved.id = "remote".into();
		moved.calendar_id = "destination".into();
		let mut other = moved.clone();
		other.calendar_id = "unrelated".into();
		let mut events = vec![moved, other.clone()];
		overlay(&path, &mut events, None).unwrap();
		assert_eq!(events.len(), 2);
		assert!(events.contains(&local));
		assert!(events.contains(&other));
	}
	#[test]
	fn a_moved_overlay_does_not_consume_another_calendars_local_id() {
		let (_dir, path) = db();
		let (original, _) = edit(&path, "original");
		let mut moved = original.clone();
		moved.calendar_id = "destination".into();
		record_in(
			&path,
			Job::Edit {
				original: Box::new(original.clone()),
				draft: EditDraft::from_event(&moved),
				scope: SaveScope::Current,
				description: String::new(),
				color: None,
			},
			Some(&moved),
			&original.calendar_id,
			&original.id,
		)
		.unwrap();
		let mut other = original.clone();
		other.calendar_id = "unrelated".into();
		record_in(
			&path,
			edit_job(&other),
			Some(&other),
			&other.calendar_id,
			&other.id,
		)
		.unwrap();
		task_db::Database::open(&path)
			.unwrap()
			.connection()
			.execute(
				"INSERT INTO google_id_map(local,remote,calendar) VALUES(?1,'remote','destination')",
				[&original.id],
			)
			.unwrap();
		let mut remote = moved.clone();
		remote.id = "remote".into();
		let mut events = vec![remote, other.clone()];
		overlay(&path, &mut events, None).unwrap();
		let events = settled(events);
		assert_eq!(events.len(), 2);
		assert!(events.contains(&moved));
		assert!(events.contains(&other));
	}

	/// An occurrence of `series` first scheduled at `hour:minute` on 12 Nov,
	/// named the way Google names it.
	fn occurrence_at(series: &str, hour: u32, minute: u32) -> Event {
		let mut event = super::super::sample_snapshot().events.remove(0);
		let day = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
		event.start = at_clock(day, hour, minute);
		event.end = event.start + chrono::Duration::minutes(45);
		event.all_day = false;
		event.details.recurring_event_id = Some(series.into());
		event.details.original_start = Some(event.start);
		event.id = format!(
			"{series}_{}",
			event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
		);
		event
	}

	/// Moving every occurrence of a series renames them all on Google. The
	/// moved occurrence must stay on screen throughout: it used to vanish
	/// once Google confirmed, until the renamed occurrence arrived by
	/// another route, which left a time block's tasks drawn on their own.
	#[test]
	fn an_occurrence_renamed_by_retiming_its_series_never_disappears() {
		let (_dir, path) = db();
		let before = occurrence_at("block", 20, 45);
		let mut moved = before.clone();
		moved.start += chrono::Duration::minutes(30);
		moved.end += chrono::Duration::minutes(30);
		let mut writes = record_in(
			&path,
			Job::Edit {
				original: Box::new(before.clone()),
				draft: EditDraft::from_event(&moved),
				scope: SaveScope::All,
				description: String::new(),
				color: None,
			},
			Some(&moved),
			&before.calendar_id,
			&before.id,
		)
		.unwrap();
		let entity = writes[0].entity.clone();
		// A sync asked for when the move was saved starts before Google has it.
		let stale_fetch = crate::clock::now() - chrono::Duration::seconds(1);
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let renamed = occurrence_at("block", 21, 15);
		assert_ne!(renamed.id, before.id);
		let refreshed = crate::clock::now() + chrono::Duration::seconds(1);
		let day = renamed.start.date_naive();
		observe_series(
			&path,
			&entity,
			|_| false,
			std::slice::from_ref(&renamed),
			day,
			day,
			refreshed,
			0,
		)
		.unwrap();

		settle_series(&path, &entity).unwrap();
		// The confirmed series worker has installed and settled the occurrences.
		// The interface still holds the moved occurrence under its old ID.
		let mut shown = vec![moved.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));
		// The renamed occurrence already arrived: it is not doubled.
		let mut shown = vec![moved.clone(), renamed.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));
		// The stale fetch lands: Google still had the old ID at the old time.
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, Some(stale_fetch)).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));
		// A fetch from after the rename shows it as it is.
		let mut shown = vec![renamed.clone()];
		overlay(
			&path,
			&mut shown,
			Some(refreshed + chrono::Duration::seconds(1)),
		)
		.unwrap();
		assert_eq!(shown, std::slice::from_ref(&renamed));

		// A full sync from after the rename observes the row too, and keeps
		// carrying the renamed occurrence for fetches still on their way.
		observe_range(
			&path,
			std::slice::from_ref(&renamed),
			day,
			day,
			refreshed + chrono::Duration::seconds(2),
			0,
			true,
		)
		.unwrap();
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, Some(stale_fetch)).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));

		// Editing the renamed occurrence records a newer row for it, which
		// the carried copy defers to rather than putting the old time back.
		let mut edited = renamed.clone();
		edited.title = "edited".into();
		record_in(
			&path,
			edit_job(&edited),
			Some(&edited),
			&edited.calendar_id,
			&edited.id,
		)
		.unwrap();
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [edited]);
	}

	/// Deleting an occurrence is not a rename: the next one of its series is
	/// on another day and is never put in its place.
	#[test]
	fn a_deleted_occurrence_is_not_replaced_by_another_day() {
		let (_dir, path) = db();
		let gone = occurrence_at("block", 20, 45);
		let mut next = gone.clone();
		next.start += chrono::Duration::days(1);
		next.end += chrono::Duration::days(1);
		next.details.original_start = Some(next.start);
		next.id = format!(
			"block_{}",
			next.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
		);
		let mut writes = record_in(
			&path,
			edit_job(&gone),
			Some(&gone),
			&gone.calendar_id,
			&gone.id,
		)
		.unwrap();
		let entity = writes[0].entity.clone();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		let first = gone.start.date_naive();
		observe_series(
			&path,
			&entity,
			|_| false,
			std::slice::from_ref(&next),
			first,
			next.start.date_naive(),
			fetched,
			0,
		)
		.unwrap();
		let mut shown = vec![gone.clone(), next.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [next]);
	}

	fn moved_by(event: &Event, minutes: i64) -> Event {
		let mut moved = event.clone();
		moved.start += chrono::Duration::minutes(minutes);
		moved.end += chrono::Duration::minutes(minutes);
		moved
	}

	fn rows(path: &Path) -> Vec<String> {
		let mut db = task_db::Database::open(path).unwrap();
		let mut q = db
			.connection()
			.prepare("SELECT calendar_id||char(10)||event_id FROM google_entities")
			.unwrap();
		q.query_map([], |r| r.get(0))
			.unwrap()
			.collect::<Result<_, _>>()
			.unwrap()
	}

	/// Moved again before any fetch has shown the first move, the block is
	/// already shown under the ID Google renamed it to. The second move takes
	/// over the first one's row: two rows would each put their own copy of
	/// the block on screen, at two different times.
	#[test]
	fn a_renamed_occurrence_moved_again_keeps_one_row() {
		let (_dir, path) = db();
		let before = occurrence_at("block", 20, 45);
		let first = moved_by(&before, 30);
		let mut writes = record_in(
			&path,
			edit_job(&first),
			Some(&first),
			&before.calendar_id,
			&before.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let renamed = occurrence_at("block", 21, 15);
		let second = moved_by(&renamed, -15);
		record_in(
			&path,
			edit_job(&second),
			Some(&second),
			&renamed.calendar_id,
			&renamed.id,
		)
		.unwrap();
		assert_eq!(rows(&path).len(), 1);
		let mut shown = vec![renamed.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [second]);
	}

	/// A series-wide write made from one occurrence renames the occurrences
	/// other edits were made to before. Their rows follow, or they would put
	/// those occurrences back as they were beside the renamed ones.
	#[test]
	fn a_write_to_the_whole_series_brings_its_other_rows_up_to_date() {
		let (_dir, path) = db();
		let earlier = occurrence_at("block", 20, 45);
		let mut retitled = earlier.clone();
		retitled.title = "retitled".into();
		let mut writes = record_in(
			&path,
			edit_job(&retitled),
			Some(&retitled),
			&earlier.calendar_id,
			&earlier.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let day = earlier.start.date_naive();
		observe_range(
			&path,
			std::slice::from_ref(&retitled),
			day,
			day,
			crate::clock::now() + chrono::Duration::seconds(1),
			0,
			true,
		)
		.unwrap();
		// Another occurrence moves the whole series half an hour later.
		let mut renamed = occurrence_at("block", 21, 15);
		renamed.title = "retitled".into();
		let series = super::super::series::SeriesRef {
			calendar: renamed.calendar_id.clone(),
			id: "block".into(),
			calendars: vec![renamed.calendar_id.clone()],
		};
		observe_series(
			&path,
			"another occurrence's row",
			|event| {
				event.calendar_id == series.calendar
					&& event.details.recurring_event_id.as_deref() == Some(series.id.as_str())
			},
			std::slice::from_ref(&renamed),
			day,
			day,
			crate::clock::now() + chrono::Duration::seconds(2),
			0,
		)
		.unwrap();
		let mut shown = vec![renamed.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [renamed]);
	}

	/// Rows for one item written before there was one row per item: an item
	/// is still shown once, as the write on its way to Google has it.
	#[test]
	fn overlapping_rows_show_their_item_once_as_the_newest_write_has_it() {
		let (_dir, path) = db();
		let before = occurrence_at("block", 20, 45);
		let confirmed = moved_by(&before, 30);
		let renamed = occurrence_at("block", 21, 15);
		let sending = moved_by(&renamed, -15);
		let mut db = task_db::Database::open(&path).unwrap();
		for (event, ack, since) in [
			(&confirmed, Some(crate::clock::now().to_rfc3339()), None),
			(&sending, None, Some(crate::clock::utc_now().to_rfc3339())),
		] {
			db.connection()
				.execute(
					"INSERT INTO google_entities(calendar_id,event_id,event,acknowledged_at,sending_since) VALUES(?1,?2,?3,?4,?5)",
					params![
						event.calendar_id,
						event.id,
						serde_json::to_string(event).unwrap(),
						ack,
						since
					],
				)
				.unwrap();
		}
		drop(db);
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [sending]);
	}

	// A write that made something a series (a task joining a block's series,
	// say) is seen again only as occurrences, none with the item's own ID.
	// The row takes the first of them rather than hiding the item until the
	// next sync.
	#[test]
	fn a_write_that_made_a_series_is_observed_as_its_first_occurrence() {
		let (_dir, path) = db();
		let mut one_off = super::super::sample_snapshot().events.remove(0);
		one_off.id = "series".into();
		let mut master = one_off.clone();
		master.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
		let mut writes = record_in(
			&path,
			edit_job(&master),
			Some(&master),
			&master.calendar_id,
			&master.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let occurrence = |id: &str, days: i64| {
			let mut event = one_off.clone();
			event.id = id.into();
			event.start += chrono::Duration::days(days);
			event.end += chrono::Duration::days(days);
			event.details.recurring_event_id = Some("series".into());
			event.details.original_start = Some(event.start);
			event
		};
		let first = occurrence("series_1", 0);
		let next = occurrence("series_2", 1);
		let day = master.start.date_naive();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		observe_range(
			&path,
			&[first.clone(), next],
			day,
			day + chrono::Duration::days(1),
			fetched,
			0,
			true,
		)
		.unwrap();
		// What was shown before, the one-off, gives way to the occurrence.
		let mut shown = vec![one_off];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [first]);
	}

	#[test]
	fn snapshots_google_has_since_confirmed_are_pruned_after_an_hour() {
		let (_dir, path) = db();
		let (event, write) = edit(&path, "confirmed");
		send_in(&path, write, |_| Ok(None)).unwrap();
		assert_eq!(entities(&path), 1);
		let day = event.start.date_naive();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		observe_range(
			&path,
			std::slice::from_ref(&event),
			day,
			day,
			fetched,
			0,
			true,
		)
		.unwrap();
		assert_eq!(
			entities(&path),
			1,
			"kept while an older fetch may still land"
		);
		// Fetches keep confirming it; the first confirmation starts the clock.
		observe_range(
			&path,
			std::slice::from_ref(&event),
			day,
			day,
			fetched + chrono::Duration::minutes(30),
			0,
			true,
		)
		.unwrap();
		assert_eq!(entities(&path), 1);
		observe_range(
			&path,
			std::slice::from_ref(&event),
			day,
			day,
			fetched + chrono::Duration::hours(2),
			0,
			true,
		)
		.unwrap();
		assert_eq!(entities(&path), 0);
	}
	#[test]
	fn creation_requires_an_explicit_all_day_flag() {
		let event = super::super::sample_snapshot().events.remove(0);
		let job = Job::Create {
			id: event.id,
			calendar: event.calendar_id,
			title: event.title,
			description: String::new(),
			color: None,
			start: event.start,
			end: event.end,
			recurrence: vec![],
			projects: vec![],
			labels: vec![],
			all_day: true,
			pair: None,
			task_data: None,
			options: None,
			meeting: None,
		};
		let mut value = serde_json::to_value(job).unwrap();
		let restored: Job = serde_json::from_value(value.clone()).unwrap();
		assert!(matches!(restored, Job::Create { all_day: true, .. }));

		value["Create"].as_object_mut().unwrap().remove("all_day");
		assert!(serde_json::from_value::<Job>(value).is_err());
	}
	#[test]
	fn stale_google_data_does_not_hide_the_latest_local_edit() {
		let (_dir, path) = db();
		let (old, _) = edit(&path, "first");
		let (latest, _) = edit(&path, "second");
		let mut fetched = vec![old];
		overlay(&path, &mut fetched, Some(crate::clock::now())).unwrap();
		assert_eq!(fetched.len(), 1);
		assert_eq!(fetched[0].title, latest.title);
	}
	#[test]
	fn deleting_a_block_releases_children_atomically() {
		let (_dir, path) = db();
		let block = super::super::sample_snapshot().events.remove(0);
		let mut child = block.clone();
		child.id = "task:child".into();
		child.calendar_id = "tasks:list".into();
		let mut database = task_db::Database::open(&path).unwrap();
		let mut data = database.import(&child).unwrap();
		data.metadata.block = Some(crate::timeblocking::block_key(&block));
		child.details.task_data = Some(data);
		super::super::repository::save_tasks(&path, &[child.clone()], true).unwrap();
		let delete = Job::Delete {
			calendar: block.calendar_id.clone(),
			id: block.id.clone(),
			scope: SaveScope::Current,
			notify: false,
			with_tasks: None,
		};
		database.connection().execute_batch("CREATE TRIGGER reject_child BEFORE INSERT ON google_entities WHEN instr(NEW.event_id,'task:child')>0 BEGIN SELECT RAISE(ABORT,'disk failure'); END;").unwrap();
		assert!(record_in(&path, delete.clone(), None, &block.calendar_id, &block.id).is_err());
		assert_eq!(entities(&path), 0);
		database
			.connection()
			.execute_batch("DROP TRIGGER reject_child")
			.unwrap();
		let writes = record_in(&path, delete, None, &block.calendar_id, &block.id).unwrap();
		assert_eq!(writes.len(), 2);
		assert!(writes[1].label.starts_with("Edit task Unassign"));
		let mut restored = vec![block.clone(), child];
		overlay(&path, &mut restored, None).unwrap();
		assert_eq!(restored.len(), 2);
		assert!(restored.iter().all(|e| e.details.sending));
		let released = restored.iter().find(|e| e.id == "task:child").unwrap();
		assert!(released.all_day);
		assert!(crate::timeblocking::metadata(released).block.is_none());
		assert_eq!(released.start.date_naive(), block.start.date_naive());
	}

	#[test]
	fn deleting_a_block_with_its_tasks_deletes_the_one_offs_in_what_it_deletes() {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let stamp = |d| {
			at_clock(day(d), 9, 0)
				.with_timezone(&Utc)
				.format("%Y%m%dT%H%M%SZ")
				.to_string()
		};
		let template = super::super::sample_snapshot().events.remove(0);
		let mut block = template.clone();
		block.id = format!("blockseries_{}", stamp(5));
		block.calendar_id = "app".into();
		block.start = at_clock(day(5), 9, 0);
		block.end = block.start + chrono::Duration::hours(1);
		block.details.recurring_event_id = Some("blockseries".into());
		block.details.original_start = Some(block.start);
		// Deletes the occurrence on the 5th with `scope`, with one-offs
		// planned on the 4th, the 5th and the 6th, and returns the one-offs
		// deleted and those still shown.
		let run = |scope| {
			let (_dir, path) = db();
			let mut database = task_db::Database::open(&path).unwrap();
			let children: Vec<Event> = [4, 5, 6]
				.into_iter()
				.map(|d| {
					let mut child = template.clone();
					child.id = format!("task:child{d}");
					child.calendar_id = "tasks:list".into();
					let mut data = database.import(&child).unwrap();
					data.metadata.block = Some(format!("app/blockseries_{}", stamp(d)));
					child.details.task_data = Some(data);
					child
				})
				.collect();
			super::super::repository::save_tasks(&path, &children, true).unwrap();
			let delete = Job::Delete {
				calendar: "app".into(),
				id: block.id.clone(),
				scope,
				notify: false,
				with_tasks: Some(Box::new(block.clone())),
			};
			let writes = record_in(&path, delete, None, "app", &block.id).unwrap();
			assert!(
				writes
					.iter()
					.all(|write| !write.label.starts_with("Edit task Unassign")),
				"nothing is taken out of the block instead"
			);
			let deleted: Vec<String> = writes
				.iter()
				.filter_map(|write| match &write.job {
					Job::DeleteTask { task, .. } => Some(task.id.clone()),
					_ => None,
				})
				.collect();
			let mut shown = children;
			overlay(&path, &mut shown, None).unwrap();
			let (all, locked) = shown_and_locked(&shown);
			assert_eq!(all.len(), 3, "nothing leaves before Google confirms");
			assert_eq!(locked, deleted, "what goes is locked until then");
			// Once Google has the block's delete, its tasks go with it, even
			// before their own deletes are answered.
			let mut writes = writes.into_iter();
			send_in(&path, writes.next().unwrap(), |_| Ok(None)).unwrap();
			let mut early = shown.clone();
			overlay(&path, &mut early, None).unwrap();
			for write in writes {
				send_in(&path, write, |_| Ok(None)).unwrap();
			}
			overlay(&path, &mut shown, None).unwrap();
			assert_eq!(early, shown);
			let shown: Vec<String> = shown.into_iter().map(|e| e.id).collect();
			(deleted, shown)
		};
		let (deleted, shown) = run(SaveScope::CurrentAndFuture);
		assert_eq!(deleted, ["task:child5", "task:child6"]);
		assert_eq!(shown, ["task:child4"]);
		let (deleted, shown) = run(SaveScope::All);
		assert_eq!(deleted, ["task:child4", "task:child5", "task:child6"]);
		assert!(shown.is_empty());
		let (deleted, _) = run(SaveScope::Current);
		assert_eq!(deleted, ["task:child5"]);
	}

	/// A time block on November 5, 2030, in the series `blockseries`, and the
	/// occurrences of a task repeating with it on the 4th to the 6th.
	fn block_with_followers() -> (Event, Vec<Event>) {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let occurrence = |series: &str, d| {
			let mut event = super::super::sample_snapshot().events.remove(0);
			event.calendar_id = "app".into();
			event.all_day = false;
			event.start = at_clock(day(d), 9, 0);
			event.end = event.start + chrono::Duration::hours(1);
			event.details.recurring_event_id = Some(series.into());
			event.details.original_start = Some(event.start);
			event.id = format!(
				"{series}_{}",
				event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
			);
			event
		};
		let block = occurrence("blockseries", 5);
		let followers: Vec<Event> = [4, 5, 6]
			.into_iter()
			.map(|d| {
				let mut task = occurrence("followseries", d);
				task.details.task_data = Some(task_db::TaskData {
					id: 7,
					metadata: crate::timeblocking::Metadata {
						block_series: Some("app/blockseries".into()),
						..Default::default()
					},
				});
				task
			})
			.collect();
		(block, followers)
	}

	#[test]
	fn deleting_a_block_with_its_tasks_locks_the_tasks_repeating_with_it() {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let (block, followers) = block_with_followers();
		assert!(followers.iter().all(crate::timeblocking::is_follower));
		let locked = |scope| {
			let (_dir, path) = db();
			let delete = Job::Delete {
				calendar: "app".into(),
				id: block.id.clone(),
				scope,
				notify: false,
				with_tasks: Some(Box::new(block.clone())),
			};
			record_in(&path, delete, None, "app", &block.id).unwrap();
			let mut shown = followers.clone();
			overlay(&path, &mut shown, None).unwrap();
			assert_eq!(shown.len(), 3);
			shown
				.iter()
				.filter(|e| e.details.sending)
				.map(|e| e.start.date_naive())
				.collect::<Vec<_>>()
		};
		assert_eq!(locked(SaveScope::Current), [day(5)]);
		assert_eq!(locked(SaveScope::CurrentAndFuture), [day(5), day(6)]);
		assert_eq!(locked(SaveScope::All), [day(4), day(5), day(6)]);
	}

	#[test]
	fn deleting_a_retimed_occurrence_releases_the_one_offs_placed_before() {
		let (_dir, path) = db();
		let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let stamp = |hour| {
			at_clock(day, hour, 0)
				.with_timezone(&Utc)
				.format("%Y%m%dT%H%M%SZ")
				.to_string()
		};
		let mut child = super::super::sample_snapshot().events.remove(0);
		child.id = "task:placed".into();
		child.calendar_id = "tasks:list".into();
		let mut database = task_db::Database::open(&path).unwrap();
		let mut data = database.import(&child).unwrap();
		// Placed when the series ran at 9; it runs at 10 now.
		data.metadata.block = Some(format!("app/blockseries_{}", stamp(9)));
		child.details.task_data = Some(data);
		super::super::repository::save_tasks(&path, &[child.clone()], true).unwrap();
		let retimed = format!("blockseries_{}", stamp(10));
		let delete = Job::Delete {
			calendar: "app".into(),
			id: retimed.clone(),
			scope: SaveScope::Current,
			notify: false,
			with_tasks: None,
		};
		let writes = record_in(&path, delete, None, "app", &retimed).unwrap();
		assert_eq!(writes.len(), 2, "the one-off is released");
	}

	#[test]
	fn complete_task_cache_keeps_times_and_cannot_overwrite_edits_or_deletions() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:cached".into();
		task.calendar_id = "tasks:list".into();
		task.all_day = false;
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		// A stale fetch finishes after an edit has already committed.
		let mut edited = task.clone();
		edited.title = "new local title".into();
		let status = record_in(
			&path,
			Job::Status {
				task: task.clone(),
				status: crate::timeblocking::TaskStatus::Active,
			},
			Some(&edited),
			&task.calendar_id,
			&task.id,
		)
		.unwrap();
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		let restored = restored.iter().find(|e| e.id == task.id).unwrap();
		assert_eq!(restored.title, edited.title);
		assert!(!restored.all_day);
		let writes = record_in(
			&path,
			Job::DeleteTask {
				task: task.clone(),
				calendar: None,
			},
			None,
			&task.calendar_id,
			&task.id,
		)
		.unwrap();
		// Until Google confirms the delete, the task shows, locked.
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		assert!(
			restored
				.iter()
				.any(|e| e.id == task.id && e.details.sending)
		);
		for write in status.into_iter().chain(writes) {
			send_in(&path, write, |_| Ok(None)).unwrap();
		}
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		assert!(!restored.iter().any(|e| e.id == task.id));
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		assert!(!restored.iter().any(|e| e.id == task.id));
	}

	#[test]
	fn complete_task_snapshot_supersedes_task_copies_in_old_months() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:deleted-remotely".into();
		task.calendar_id = "tasks:list".into();
		let day = task.start.date_naive();
		let mut snapshot = super::super::sample_snapshot();
		snapshot.events = vec![task.clone()];
		super::super::repository::seed(&path, &snapshot, &[day], 0);
		super::super::repository::save_tasks(&path, &[], true).unwrap();
		assert!(
			!super::super::repository::read(&path, &[day], 0)
				.unwrap()
				.snapshot
				.events
				.iter()
				.any(Event::is_task)
		);
	}

	/// A task made here is known by the ID it was created under long after
	/// Google has given it its own. Scheduled, it must become the event shown:
	/// otherwise the next edit of what is shown (laying out its block, say)
	/// creates that event too, a second copy of the task.
	#[test]
	fn a_task_leaving_google_tasks_becomes_the_event_shown() {
		use std::{cell::RefCell, rc::Rc};
		let settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..Default::default()
		};
		let path = task_db::path().unwrap();
		let name = |local: &str, remote: &str| {
			task_db::open()
				.unwrap()
				.connection()
				.execute(
					"INSERT INTO google_id_map(local,remote,calendar) VALUES(?1,?2,'tasks:inbox')",
					params![local, remote],
				)
				.unwrap();
		};
		let undated = at_clock(crate::timeblocking::UNDATED, 0, 0);
		let day = NaiveDate::from_ymd_opt(2030, 11, 20).unwrap();
		// Google named the task long ago, or only once the edit was
		// recorded, before it is sent.
		for (n, named_before) in [(1, true), (2, false)] {
			let local = format!("created-here-{n}");
			let remote = format!("named-by-google-{n}");
			let task = Event {
				all_day: true,
				color: colors::TASK,
				details: Details {
					task_data: Some(task_db::TaskData {
						id: 917_000 + n,
						metadata: Default::default(),
					}),
					..Default::default()
				},
				..Event::new(
					ids::event_id(&local),
					"tasks:inbox",
					"Fix phone alarms",
					undated,
					undated + chrono::Duration::days(1),
				)
			};
			if named_before {
				name(&local, &remote);
			}
			let (shown, job) =
				task_edit_job(task, &settings, task_edit::Change::Day(day), 0).unwrap();
			if !named_before {
				name(&local, &remote);
			}
			// Named after the ID Google knows it by when there is one, so
			// each move from the task lists makes an event of its own.
			let named_after = if named_before { &remote } else { &local };
			assert_eq!(
				shown.id,
				super::super::calendar_tasks::scheduled_id(
					917_000 + n,
					&ids::event_id(named_after)
				)
			);

			let Job::TaskEdit {
				task,
				change,
				order,
				scheduled_as,
			} = remapped(&path, job).unwrap()
			else {
				unreachable!()
			};
			assert_eq!(task.id, ids::event_id(&remote), "sent as Google knows it");
			let created = Rc::new(RefCell::new(Vec::new()));
			let (seen, expected) = (created.clone(), shown.id.clone());
			let sent = api::with_transport(
				Box::new(move |method, url, body| match method {
					"PATCH" => {
						assert!(url.ends_with(&format!("/app/events/{expected}")), "{url}");
						Err((404, "Not Found".into()))
					}
					"POST" => {
						let body: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
						seen.borrow_mut()
							.push(body["id"].as_str().unwrap().to_owned());
						Ok("{}".into())
					}
					"DELETE" => {
						assert!(
							url.ends_with(&format!("/tasks/named-by-google-{n}")),
							"{url}"
						);
						Ok(String::new())
					}
					_ => panic!("unexpected {method} {url}"),
				}),
				|| {
					task_edit::send_from(
						task,
						&settings,
						change,
						order,
						"token",
						&ids::event_id(&local),
						scheduled_as.as_deref(),
					)
				},
			)
			.unwrap();
			assert_eq!(sent.id, shown.id);
			assert_eq!(*created.borrow(), std::slice::from_ref(&shown.id));
		}
	}

	#[test]
	fn a_repeating_occurrence_leaving_its_block_becomes_a_task_of_its_own() {
		let settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..Default::default()
		};
		let start = at_clock(NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
		let occurrence = |n: u32, block_series: Option<&str>| Event {
			color: colors::TASK,
			details: Details {
				recurring_event_id: Some(format!("ttrepeat{n}")),
				task_data: Some(task_db::TaskData {
					id: 424_200 + i64::from(n),
					metadata: crate::timeblocking::Metadata {
						block_series: block_series.map(str::to_owned),
						block: Some("app/block_x".into()),
						minutes: 30,
						order: 7,
						..Default::default()
					},
				}),
				..Default::default()
			},
			..Event::new(
				format!("ttrepeat{n}_20301104T170000Z"),
				"app",
				"Inbox zero",
				start,
				start + chrono::Duration::minutes(30),
			)
		};
		let path = task_db::path().unwrap();
		let gone = |event: &Event| {
			let mut fetched = vec![event.clone()];
			overlay(&path, &mut fetched, None).unwrap();
			!fetched.iter().any(|shown| shown.id == event.id)
		};

		// Out of its block: a task of its own that day.
		let first = occurrence(1, Some("app/block"));
		let alone = edit_task(first.clone(), &settings, task_edit::Change::Unassign, 0).unwrap();
		assert_ne!(alone.id, first.id);
		assert!(alone.details.recurring_event_id.is_none());
		assert!(alone.all_day && alone.start.date_naive() == start.date_naive());
		let meta = crate::timeblocking::metadata(&alone);
		assert!(meta.block.is_none() && meta.block_series.is_none());
		assert_eq!((meta.minutes, alone.title.as_str()), (30, "Inbox zero"));
		assert!(gone(&first), "the occurrence is deleted");

		// Into another block: a one-off there.
		let second = occurrence(2, Some("app/block"));
		let later = start + chrono::Duration::hours(3);
		let change = task_edit::Change::Block("app/other".into(), later, later);
		let placed = edit_task(second.clone(), &settings, change, 0).unwrap();
		assert!(placed.details.recurring_event_id.is_none());
		assert_eq!(
			crate::timeblocking::metadata(&placed).block.as_deref(),
			Some("app/other")
		);
		assert!(gone(&second));

		// A task with a repeat of its own goes into a block as a one-off.
		let own = occurrence(3, None);
		let change = task_edit::Change::Block("app/other".into(), later, later);
		let placed = edit_task(own.clone(), &settings, change, 0).unwrap();
		assert!(placed.details.recurring_event_id.is_none());
		assert!(gone(&own));

		// Laid out again inside its block, it keeps repeating with it.
		let fourth = occurrence(4, Some("app/block"));
		let change = task_edit::Change::Reflow(later, later + chrono::Duration::minutes(30));
		let kept = edit_task(fourth.clone(), &settings, change, 0).unwrap();
		assert_eq!(kept.id, fourth.id);
		assert!(crate::timeblocking::is_follower(&kept));

		// Something that repeats already cannot also repeat with a block.
		let join = task_edit::Change::JoinBlockSeries {
			calendar: "app".into(),
			series: "block".into(),
			from: start,
		};
		assert!(edit_task(occurrence(5, None), &settings, join, 0).is_err());
	}

	fn delete_job(event: &Event, scope: SaveScope) -> Job {
		Job::Delete {
			calendar: event.calendar_id.clone(),
			id: event.id.clone(),
			scope,
			notify: false,
			with_tasks: None,
		}
	}
	/// The IDs shown, and of those the ones shown locked.
	fn shown_and_locked(events: &[Event]) -> (Vec<&str>, Vec<&str>) {
		let ids = |locked: bool| {
			events
				.iter()
				.filter(|e| !locked || e.details.sending)
				.map(|e| e.id.as_str())
				.collect()
		};
		(ids(false), ids(true))
	}
	#[test]
	fn a_deletion_shows_the_item_locked_until_google_confirms_it() {
		let (_dir, path) = db();
		let event = super::super::sample_snapshot().events.remove(0);
		let delete = delete_job(&event, SaveScope::Current);
		let mut writes = record_in(&path, delete, None, &event.calendar_id, &event.id).unwrap();
		let mut fetched = vec![event.clone()];
		overlay(&path, &mut fetched, None).unwrap();
		assert_eq!(fetched.len(), 1);
		assert!(fetched[0].details.sending);
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
		let mut fetched = vec![event];
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
	}
	#[test]
	fn google_confirmations_are_stored_in_utc() {
		let (_dir, path) = db();
		let event = super::super::sample_snapshot().events.remove(0);
		let delete = delete_job(&event, SaveScope::Current);
		let mut writes = record_in(&path, delete, None, &event.calendar_id, &event.id).unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let acknowledged: String = task_db::Database::open(&path)
			.unwrap()
			.connection()
			.query_row("SELECT acknowledged_at FROM google_entities", [], |r| {
				r.get(0)
			})
			.unwrap();
		let offset = DateTime::parse_from_rfc3339(&acknowledged)
			.unwrap()
			.offset()
			.local_minus_utc();
		assert_eq!(offset, 0, "{acknowledged}");
	}
	#[test]
	fn delete_and_series_records_settle_by_instant_whatever_the_offset() {
		let (_dir, path) = db();
		let mut db = task_db::Database::open(&path).unwrap();
		let tx = db.connection().transaction().unwrap();
		let event = super::super::sample_snapshot().events.remove(0);
		let series_edit = || SeriesEdit {
			scope: SaveScope::All,
			original: Box::new(event.clone()),
		};
		let now = crate::clock::utc_now();
		let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
		let east = chrono::FixedOffset::east_opt(10 * 3600).unwrap();
		// Confirmed moments ago, written west of UTC, so still settling; and
		// confirmed long ago, written east of it, so settled.
		let recent = key("primary", "recent");
		let old = key("primary", "old");
		for (entity, at) in [
			(
				&recent,
				(now - chrono::Duration::seconds(30)).with_timezone(&west),
			),
			(
				&old,
				(now - chrono::Duration::minutes(10)).with_timezone(&east),
			),
		] {
			tx.execute(
				"INSERT INTO google_entities(calendar_id,event_id,event,acknowledged_at) VALUES(?1,?2,NULL,?3)",
				params![columns(entity).0, columns(entity).1, at.to_rfc3339()],
			)
			.unwrap();
			write_delete(&tx, entity, Some(Deleting::Task)).unwrap();
			write_series_edit(&tx, entity, series_edit()).unwrap();
		}
		// The next write forgets the records of rows that have settled.
		let next = key("primary", "next");
		write_delete(&tx, &next, Some(Deleting::Task)).unwrap();
		write_series_edit(&tx, &next, series_edit()).unwrap();
		let sorted = |mut keys: Vec<String>| {
			keys.sort();
			keys
		};
		let expected = sorted(vec![recent, next]);
		let deletes = sorted(read_deletes(&tx).unwrap().into_keys().collect());
		assert_eq!(deletes, expected);
		let edits = read_records::<SeriesEdit>(&tx, SERIES_EDITS).unwrap();
		assert_eq!(sorted(edits.into_keys().collect()), expected);
	}
	#[test]
	fn a_refused_deletion_unlocks_the_item() {
		let (_dir, path) = db();
		let event = super::super::sample_snapshot().events.remove(0);
		let delete = delete_job(&event, SaveScope::Current);
		let mut writes = record_in(&path, delete, None, &event.calendar_id, &event.id).unwrap();
		let mut shown = vec![event.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown[0].details.sending);
		send_in(&path, writes.remove(0), |_| {
			Err(google::GoogleError::from_status(
				"Google Calendar",
				500,
				"Server Error",
			))
		})
		.unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown, [event]);
	}
	#[test]
	fn deleting_part_of_a_series_locks_every_occurrence_it_deletes() {
		let occurrences = |series: &str| -> Vec<Event> {
			(0..3)
				.map(|day| {
					let mut event = occurrence_at(series, 9, 0);
					event.start += chrono::Duration::days(day);
					event.end += chrono::Duration::days(day);
					event.details.original_start = Some(event.start);
					event.id = format!(
						"{series}_{}",
						event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
					);
					event
				})
				.collect()
		};
		// Deletes the middle occurrence with `scope`, alongside an unrelated
		// series, and returns what is shown and locked while it is sent,
		// then what is shown once Google confirms it.
		let run = |scope| {
			let (_dir, path) = db();
			let series = occurrences("series");
			let mut shown: Vec<Event> =
				series.iter().cloned().chain(occurrences("other")).collect();
			let middle = &series[1];
			let mut writes = record_in(
				&path,
				delete_job(middle, scope),
				None,
				&middle.calendar_id,
				&middle.id,
			)
			.unwrap();
			overlay(&path, &mut shown, None).unwrap();
			let (all, locked) = shown_and_locked(&shown);
			assert_eq!(all.len(), 6, "nothing leaves before Google confirms");
			let locked: Vec<String> = locked.into_iter().map(str::to_owned).collect();
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			overlay(&path, &mut shown, None).unwrap();
			let (left, still_locked) = shown_and_locked(&shown);
			assert!(still_locked.is_empty());
			let left: Vec<String> = left.into_iter().map(str::to_owned).collect();
			(series, locked, left)
		};
		let ids = |events: &[Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
		let (series, locked, left) = run(SaveScope::Current);
		assert_eq!(locked, [series[1].id.clone()]);
		assert_eq!(left.len(), 5);
		let (series, locked, left) = run(SaveScope::CurrentAndFuture);
		assert_eq!(locked, ids(&series[1..]));
		assert_eq!(left.len(), 4);
		assert!(left.contains(&series[0].id));
		let (series, locked, left) = run(SaveScope::All);
		assert_eq!(locked, ids(&series));
		assert!(left.iter().all(|id| id.starts_with("other_")));
	}
	/// Three daily occurrences of `series`, from 2026-11-12 at 9:00.
	fn daily_occurrences(series: &str) -> Vec<Event> {
		(0..3)
			.map(|day| {
				let mut event = occurrence_at(series, 9, 0);
				event.start += chrono::Duration::days(day);
				event.end += chrono::Duration::days(day);
				event.details.original_start = Some(event.start);
				event.id = format!(
					"{series}_{}",
					event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
				);
				event
			})
			.collect()
	}
	fn retime_job(original: &Event, moved: &Event, scope: SaveScope) -> Job {
		Job::Edit {
			original: Box::new(original.clone()),
			draft: EditDraft::from_event(moved),
			scope,
			description: String::new(),
			color: None,
		}
	}
	#[test]
	fn editing_part_of_a_series_locks_every_occurrence_it_changes_until_settled() {
		// Retimes the middle occurrence with `scope`, alongside an unrelated
		// series, and returns the IDs locked while it is sent, once Google
		// has answered but the series is not yet back, and once it is.
		let run = |scope| {
			let (_dir, path) = db();
			let series = daily_occurrences("series");
			let mut shown: Vec<Event> = series
				.iter()
				.cloned()
				.chain(daily_occurrences("other"))
				.collect();
			let middle = &series[1];
			let mut moved = middle.clone();
			moved.start += chrono::Duration::hours(1);
			moved.end += chrono::Duration::hours(1);
			let mut writes = record_in(
				&path,
				retime_job(middle, &moved, scope),
				Some(&moved),
				&middle.calendar_id,
				&middle.id,
			)
			.unwrap();
			let locked = |shown: &mut Vec<Event>| {
				overlay(&path, shown, None).unwrap();
				assert_eq!(shown.len(), 6);
				let mut ids: Vec<String> = shown_and_locked(shown)
					.1
					.into_iter()
					.map(str::to_owned)
					.collect();
				ids.sort();
				ids
			};
			let sending = locked(&mut shown);
			let entity = writes[0].entity.clone();
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			let answered = locked(&mut shown);
			settle_series(&path, &entity).unwrap();
			let settled = locked(&mut shown);
			(series, sending, answered, settled)
		};
		let ids = |events: &[Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();

		let (series, sending, answered, settled) = run(SaveScope::Current);
		assert_eq!(sending, [series[1].id.clone()]);
		assert!(answered.is_empty());
		assert!(settled.is_empty());

		let (series, sending, answered, settled) = run(SaveScope::CurrentAndFuture);
		assert_eq!(sending, ids(&series[1..]));
		// Google has the edit, but the occurrences shown are still the old
		// ones (or, for the one edited, under its old ID) until the series
		// is fetched again.
		assert_eq!(answered, sending);
		assert!(settled.is_empty());

		let (series, sending, answered, settled) = run(SaveScope::All);
		assert_eq!(sending, ids(&series));
		assert_eq!(answered, sending);
		assert!(settled.is_empty());
	}
	#[test]
	fn retiming_part_of_a_series_moves_the_occurrences_it_changes_in_view() {
		// Moves the middle occurrence an hour later and makes it half an
		// hour longer with `scope`, alongside an unrelated series, and
		// returns how far each item shown moved (start and end, in minutes)
		// while it is sent, once Google has answered, and once a fetch has
		// brought Google's copy of the series back.
		let run = |scope| {
			let (_dir, path) = db();
			let series = daily_occurrences("series");
			let cached: Vec<Event> = series
				.iter()
				.cloned()
				.chain(daily_occurrences("other"))
				.collect();
			let middle = &series[1];
			let mut moved = middle.clone();
			moved.start += chrono::Duration::hours(1);
			moved.end += chrono::Duration::minutes(90);
			let mut writes = record_in(
				&path,
				retime_job(middle, &moved, scope),
				Some(&moved),
				&middle.calendar_id,
				&middle.id,
			)
			.unwrap();
			let moves = |from: &[Event], fetched| {
				let mut shown = from.to_vec();
				overlay(&path, &mut shown, fetched).unwrap();
				assert_eq!(shown.len(), from.len());
				from.iter()
					.map(|before| {
						let after = shown.iter().find(|e| e.id == before.id).unwrap();
						(
							(after.start - before.start).num_minutes(),
							(after.end - before.end).num_minutes(),
						)
					})
					.collect::<Vec<_>>()
			};
			let sending = moves(&cached, None);
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			let answered = moves(&cached, None);
			// Google's copy, with the occurrences in scope at their new
			// times, fetched after it answered: not moved a second time.
			let google: Vec<Event> = cached
				.iter()
				.map(|event| {
					let mut event = event.clone();
					if event.id == middle.id || occurrence_in_scope(&event, middle, scope) {
						event.start += chrono::Duration::hours(1);
						event.end += chrono::Duration::minutes(90);
					}
					event
				})
				.collect();
			let fetched = moves(
				&google,
				Some(crate::clock::now() + chrono::Duration::seconds(1)),
			);
			(sending, answered, fetched)
		};
		let still = (0, 0);
		let retimed = (60, 90);

		let (sending, answered, fetched) = run(SaveScope::Current);
		let expected = [still, retimed, still, still, still, still];
		assert_eq!(sending, expected);
		assert_eq!(answered, expected);
		assert_eq!(fetched, [still; 6]);

		let (sending, answered, fetched) = run(SaveScope::CurrentAndFuture);
		let expected = [still, retimed, retimed, still, still, still];
		assert_eq!(sending, expected);
		assert_eq!(answered, expected);
		assert_eq!(fetched, [still; 6]);

		let (sending, answered, fetched) = run(SaveScope::All);
		let expected = [retimed, retimed, retimed, still, still, still];
		assert_eq!(sending, expected);
		assert_eq!(answered, expected);
		assert_eq!(fetched, [still; 6]);
	}
	#[test]
	fn answering_a_whole_series_locks_every_occurrence_until_it_is_back() {
		// Answers the first occurrence, for its series or on its own, and
		// returns the IDs locked while it is sent, once Google has answered
		// but the series is not yet back, and once it is.
		let run = |series_id: Option<&str>| {
			let (_dir, path) = db();
			let series = daily_occurrences("series");
			let mut shown: Vec<Event> = series
				.iter()
				.cloned()
				.chain(daily_occurrences("other"))
				.collect();
			let mut answered = series[0].clone();
			answered.details.attendance.own_email = Some("me@example.com".into());
			let job = Job::Reply {
				event: answered.clone(),
				email: "me@example.com".into(),
				response: meeting::Response::Accepted,
				series: series_id.map(str::to_owned),
			};
			let mut writes = record_in(
				&path,
				job,
				Some(&answered),
				&answered.calendar_id,
				&answered.id,
			)
			.unwrap();
			let locked = |shown: &mut Vec<Event>| {
				overlay(&path, shown, None).unwrap();
				let mut ids: Vec<String> = shown_and_locked(shown)
					.1
					.into_iter()
					.map(str::to_owned)
					.collect();
				ids.sort();
				ids
			};
			let sending = locked(&mut shown);
			let entity = writes[0].entity.clone();
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			let confirmed = locked(&mut shown);
			settle_series(&path, &entity).unwrap();
			let settled = locked(&mut shown);
			(series, sending, confirmed, settled)
		};
		let ids = |events: &[Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();

		let (series, sending, confirmed, settled) = run(None);
		assert_eq!(sending, [series[0].id.clone()]);
		assert!(confirmed.is_empty());
		assert!(settled.is_empty());

		// Google's answer is the master alone: every occurrence stays locked
		// until the series is fetched back, not only until Google answers.
		let (series, sending, confirmed, settled) = run(Some("series"));
		assert_eq!(sending, ids(&series));
		assert_eq!(confirmed, sending);
		assert!(settled.is_empty());
	}
	#[test]
	fn only_a_series_answer_is_told_after_the_series_is_back() {
		let reply = |series: Option<&str>| Write {
			entity: "calendar/event".into(),
			label: String::new(),
			job: Job::Reply {
				event: super::super::sample_snapshot().events.remove(0),
				email: "me@example.com".into(),
				response: meeting::Response::Accepted,
				series: series.map(str::to_owned),
			},
			done: Some(mpsc::channel().0),
			submitted_at: None,
			sequence: 0,
		};
		let mut one = reply(None);
		assert!(deferred_answer(&mut one).is_none());
		let mut whole = reply(Some("series"));
		let (_caller, answer) = deferred_answer(&mut whole).expect("deferred");
		// The write now answers the worker, which tells the caller later.
		whole.done.unwrap().send(Ok(None)).unwrap();
		assert!(matches!(answer.try_recv(), Ok(Ok(None))));
	}
	#[test]
	fn a_series_unlocks_when_its_confirmed_occurrences_are_installed() {
		let (_dir, path) = db();
		let series = daily_occurrences("series");
		let mut moved = series[0].clone();
		moved.start += chrono::Duration::hours(1);
		moved.end += chrono::Duration::hours(1);
		let mut writes = record_in(
			&path,
			retime_job(&series[0], &moved, SaveScope::All),
			Some(&moved),
			&moved.calendar_id,
			&moved.id,
		)
		.unwrap();
		let entity = writes[0].entity.clone();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		// A fetch begun since shows the series as Google has it now.
		let mut fetched = series[1..].to_vec();
		let after = crate::clock::now() + chrono::Duration::seconds(1);
		overlay(&path, &mut fetched, Some(after)).unwrap();
		assert!(fetched.iter().any(|event| event.details.sending));
		settle_series(&path, &entity).unwrap();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.iter().all(|e| !e.details.sending));
	}
	#[test]
	fn a_refused_series_edit_unlocks_its_occurrences() {
		let (_dir, path) = db();
		let series = daily_occurrences("series");
		let mut moved = series[0].clone();
		moved.title = "renamed".into();
		let mut writes = record_in(
			&path,
			retime_job(&series[0], &moved, SaveScope::All),
			Some(&moved),
			&moved.calendar_id,
			&moved.id,
		)
		.unwrap();
		let mut shown = series.clone();
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown.iter().all(|e| e.details.sending));
		send_in(&path, writes.remove(0), |_| {
			Err(google::GoogleError::from_status(
				"Google Calendar",
				500,
				"Server Error",
			))
		})
		.unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown.len(), 3);
		assert!(shown.iter().all(|e| !e.details.sending));
	}
	#[test]
	fn editing_a_block_series_locks_the_tasks_repeating_with_it() {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let (block, followers) = block_with_followers();
		let locked = |scope| {
			let (_dir, path) = db();
			let mut moved = block.clone();
			moved.start += chrono::Duration::hours(1);
			moved.end += chrono::Duration::hours(1);
			record_in(
				&path,
				retime_job(&block, &moved, scope),
				Some(&moved),
				"app",
				&block.id,
			)
			.unwrap();
			let mut shown = followers.clone();
			overlay(&path, &mut shown, None).unwrap();
			let mut days: Vec<NaiveDate> = shown
				.iter()
				.filter(|e| e.details.task_data.is_some() && e.details.sending)
				.map(|e| e.start.date_naive())
				.collect();
			days.sort();
			days
		};
		assert!(locked(SaveScope::Current).is_empty());
		assert_eq!(locked(SaveScope::CurrentAndFuture), [day(5), day(6)]);
		assert_eq!(locked(SaveScope::All), [day(4), day(5), day(6)]);
	}
	#[test]
	fn deleting_a_series_by_its_master_locks_its_occurrences() {
		let (_dir, path) = db();
		let occurrence = occurrence_at("habit", 9, 0);
		let mut master = occurrence.clone();
		master.id = "habit".into();
		master.details.recurring_event_id = None;
		let other = occurrence_at("other", 9, 0);
		let mut shown = vec![occurrence.clone(), other.clone()];
		record_in(
			&path,
			delete_job(&master, SaveScope::All),
			None,
			&master.calendar_id,
			&master.id,
		)
		.unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown_and_locked(&shown).1, [occurrence.id.as_str()]);
	}
	#[test]
	fn a_deleted_task_is_locked_wherever_it_shows() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:gone".into();
		task.calendar_id = "tasks:list".into();
		let mut stale = task.clone();
		stale.calendar_id = "tasks:old-list".into();
		let job = Job::DeleteTask {
			task: task.clone(),
			calendar: None,
		};
		let mut writes = record_in(&path, job, None, &task.calendar_id, &task.id).unwrap();
		let mut shown = vec![task, stale];
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown.iter().all(|e| e.details.sending));
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown.is_empty());
	}
	#[test]
	fn task_id_changes_are_resolved_through_multiple_moves() {
		let (_dir, path) = db();
		let (local, write) = edit(&path, "first");
		let local_id = local.id.clone();
		send_in(&path, write, |_| {
			Ok(Some(Mapping::Identity(
				local_id.clone(),
				"remote-one".into(),
				"first-list".into(),
			)))
		})
		.unwrap();
		let (_, write) = edit(&path, "second");
		send_in(&path, write, |job| {
			let Job::Edit { original, .. } = job else {
				panic!("expected edit")
			};
			assert_eq!(original.id, "remote-one");
			assert_eq!(original.calendar_id, "first-list");
			Ok(Some(Mapping::Identity(
				"remote-one".into(),
				"remote-two".into(),
				"second-list".into(),
			)))
		})
		.unwrap();
		let (_, write) = edit(&path, "third");
		send_in(&path, write, |job| {
			let Job::Edit { original, .. } = job else {
				panic!("expected edit")
			};
			assert_eq!(original.id, "remote-two");
			assert_eq!(original.calendar_id, "second-list");
			Ok(None)
		})
		.unwrap();
		let mut remote = local.clone();
		remote.id = "remote-two".into();
		remote.calendar_id = "second-list".into();
		let mut fetched = vec![remote];
		overlay(&path, &mut fetched, None).unwrap();
		assert_eq!(fetched.len(), 1);
		assert_eq!(fetched[0].id, local_id);
		assert_eq!(fetched[0].title, "third");
	}
	#[test]
	fn confirmed_remote_changes_update_the_disk_projection_and_reject_older_fetches() {
		let (_dir, path) = db();
		let (mut remote, write) = edit(&path, "local edit");
		send_in(&path, write, |_| Ok(None)).unwrap();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		remote.title = "later Google edit".into();
		let mut events = vec![remote.clone()];
		overlay(&path, &mut events, Some(fetched)).unwrap();
		observe_range(
			&path,
			&events,
			remote.start.date_naive(),
			remote.end.date_naive(),
			fetched,
			0,
			true,
		)
		.unwrap();
		let mut old = vec![remote.clone()];
		old[0].title = "stale response".into();
		overlay(
			&path,
			&mut old,
			Some(fetched - chrono::Duration::seconds(2)),
		)
		.unwrap();
		assert_eq!(old[0].title, "later Google edit");
		let mut offline = Vec::new();
		overlay(&path, &mut offline, None).unwrap();
		assert_eq!(offline[0].title, "later Google edit");
	}
	#[test]
	fn committed_edits_are_visible_without_a_google_refresh() {
		let (_dir, path) = db();
		let snapshot = super::super::sample_snapshot();
		let mut store = Store::with_snapshot(snapshot);
		store.restore(Some(path.clone()));
		let (latest, _) = edit(&path, "immediate edit");
		store.select_range(&[store.day]);
		let shown = store.event(&latest.id).unwrap();
		assert_eq!(shown.title, "immediate edit");
		assert!(shown.details.sending);
	}
}

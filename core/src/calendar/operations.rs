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
mod held;
mod observe;
mod overlay;
mod record;
mod resolve;
mod scope;
mod worker;
mod write_log;

use execute::*;
#[doc(hidden)]
pub use held::{Held, hold};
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
			let Some(write) = held::keep(write) else {
				continue;
			};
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
	let now = crate::clock::utc_now();
	data.metadata.created_at = Some(now);
	task.details.task_data = Some(data);
	// Google says when its tasks were last changed. Until it does for this
	// one, it is as new as it is, so it doesn't move once Google answers.
	if due.is_none() {
		task.details.task_updated_at = Some(now);
	}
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
mod tests;

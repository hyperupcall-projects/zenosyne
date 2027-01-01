//! Shares the user's data between their devices through the Zenosyne sync
//! server (`sync-server`).
//!
//! The apps read and write ordinary SQLite tables and never wait for sync.
//! One worker, in whichever process holds the lock, does the rest as things
//! happen ([`live`]):
//!
//! 1. Triggers have noted which rows changed. [`store::capture`] compares each
//!    with what was last known of it and stamps the fields that differ.
//! 2. New fields from other devices are read from the server and merged, field
//!    by field, the latest edit winning ([`cells`]).
//! 3. The result is written back to the tables ([`store`]), and this device's
//!    new fields are sent.
//!
//! What is shared is listed in [`tables`]. Credentials, Google caches and
//! device settings are not. [`legacy`] upgrades databases from before schema
//! 24.
mod cells;
pub(crate) mod legacy;
mod live;
pub(crate) mod projection;
pub(crate) mod store;
pub(crate) mod tables;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod tree;

use rusqlite::Connection;
use std::{
	collections::BTreeSet,
	fs, io,
	sync::{
		Condvar, Mutex, OnceLock,
		atomic::{AtomicU64, Ordering},
	},
	time::Duration,
};
use store::{Row, other};
use tables::Synced;

use crate::config::{DatabaseSyncSettings, SyncServer};

static STARTED: OnceLock<()> = OnceLock::new();
static STATUS: Mutex<String> = Mutex::new(String::new());
/// How many sync cycles have finished, and the server the last one used.
static SYNCED: Mutex<(u64, String)> = Mutex::new((0, String::new()));
/// Woken whenever [`SYNCED`] changes.
static SYNCED_CHANGED: Condvar = Condvar::new();
/// What sync did, at the level a person cares about, newest last.
static LOG: Mutex<Vec<LogEntry>> = Mutex::new(Vec::new());
static LOG_SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// How many entries [`LOG`] keeps.
const LOG_LIMIT: usize = 100;

/// One thing sync did, such as sending three edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
	/// Increases with every entry, so a reader can ask for what is new.
	pub sequence: u64,
	pub at: chrono::DateTime<chrono::Local>,
	pub text: String,
}

/// Entries written after `sequence`, oldest first.
pub fn log_since(sequence: u64) -> Vec<LogEntry> {
	LOG.lock()
		.map(|log| {
			log.iter()
				.filter(|entry| entry.sequence > sequence)
				.cloned()
				.collect()
		})
		.unwrap_or_default()
}

fn log_activity(text: String) {
	log::info!("{text}");
	remember_activity(text);
}

fn remember_activity(text: String) {
	if let Ok(mut log) = LOG.lock() {
		let sequence = LOG_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
		log.push(LogEntry {
			sequence,
			at: crate::clock::now(),
			text,
		});
		let excess = log.len().saturating_sub(LOG_LIMIT);
		log.drain(..excess);
	}
}

/// How many rows have local edits not yet sent to the sync server. Any
/// process can ask, not only the one running sync.
pub fn unsent_edits() -> usize {
	crate::task_db::path()
		.and_then(|path| {
			Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()
		})
		.and_then(|db| store::unsent(&db).ok())
		.map_or(0, |count| usize::try_from(count).unwrap_or(0))
}

/// Whether sync is currently stuck: offline or waiting to retry. Edits are
/// kept locally meanwhile; a normal connect is still syncing, not retrying.
pub fn waiting() -> bool {
	waiting_status(&status())
}

/// Whether `status` says sync is offline or waiting to retry.
pub fn waiting_status(status: &str) -> bool {
	status.starts_with("Database sync waiting") || status.starts_with("Database sync offline")
}

/// "3 habit and note edits": how many rows, and what they are.
fn describe(rows: &BTreeSet<Row>) -> String {
	let mut kinds: Vec<&str> = Vec::new();
	for (table, key) in rows {
		let kind = Synced::find(table).map_or("data", |table| table.noun(key));
		if !kinds.contains(&kind) {
			kinds.push(kind);
		}
	}
	let what = match kinds.as_slice() {
		[] => String::new(),
		[one] => format!("{one} "),
		[rest @ .., last] => format!("{} and {last} ", rest.join(", ")),
	};
	let plural = if rows.len() == 1 { "" } else { "s" };
	format!("{} {what}edit{plural}", rows.len())
}

pub fn status() -> String {
	STATUS
		.lock()
		.map(|s| s.clone())
		.unwrap_or_else(|_| "Database sync unavailable".into())
}
/// Returns whether the status changed.
fn set_status(message: String) -> bool {
	if replace_status(&message) {
		log::info!("{message}");
		return true;
	}
	false
}

fn replace_status(message: &str) -> bool {
	if let Ok(mut status) = STATUS.lock()
		&& *status != message
	{
		*status = message.to_owned();
		return true;
	}
	false
}
/// Keep every failed attempt in diagnostic history and one summary in the UI.
fn set_failure(message: String) {
	log::warn!("{message}");
	if replace_status(&message) {
		remember_activity(message);
	}
}
pub fn start() {
	// Test runs must never push their fixtures to the user's sync server.
	if crate::config::isolated() {
		return;
	}
	STARTED.get_or_init(|| {
		set_status("Database sync starting…".into());
		if let Err(e) = std::thread::Builder::new()
			.name("zenosyne-database-sync".into())
			.spawn(run)
		{
			set_failure(format!("Database sync could not start: {e}"));
		}
	});
}
/// Tells how an exchange with the server at `url` went.
fn report(result: io::Result<&Exchanged>, url: &str) {
	match result {
		Ok(exchanged) => {
			exchanged.log();
			if set_status("Database synced".into()) {
				remember_activity("Database synced".into());
			}
			note_synced(url);
		}
		Err(error) => set_failure(format!(
			"Database sync offline; edits saved locally: {error}"
		)),
	}
}

fn note_synced(url: &str) {
	if let Ok(mut synced) = SYNCED.lock() {
		synced.0 += 1;
		url.clone_into(&mut synced.1);
		SYNCED_CHANGED.notify_all();
	}
}

/// How many sync cycles have finished so far. Read it before saving a new
/// URL, and give it to [`wait_for_sync`].
pub fn synced_cycles() -> u64 {
	SYNCED.lock().map(|synced| synced.0).unwrap_or_default()
}

/// Waits until a sync cycle with the server at `url` finishes, after the
/// first `after` cycles: that is, until everything on the server has been
/// received and applied here. Blocking. Fails with the latest status if
/// that takes longer than `timeout`.
pub fn wait_for_sync(url: &str, after: u64, timeout: Duration) -> Result<(), String> {
	let url = url.trim();
	let synced = SYNCED
		.lock()
		.map_err(|_| "Database sync is unavailable".to_owned())?;
	let (_synced, waited) = SYNCED_CHANGED
		.wait_timeout_while(synced, timeout, |(cycles, last)| {
			*cycles <= after || last != url
		})
		.map_err(|_| "Database sync is unavailable".to_owned())?;
	if waited.timed_out() {
		return Err(format!(
			"Still not synced after {} seconds. {}",
			timeout.as_secs(),
			status()
		));
	}
	Ok(())
}

/// What Settings says about the sync server.
pub const SERVER_INFO: &str = "Sends an edit to your other devices as soon as you make it. The setup guide says how to run the server. Devices sync only with those on the same server, so enter the same one on every device.";

/// Tests the sync server at `url` and, if it answers, has this device
/// use it from now on. A blank `password` stands for the one saved before.
/// Blocking, for up to half a minute.
pub fn use_server(url: &str, password: &str) -> Result<DatabaseSyncSettings, String> {
	let url = crate::config::zenosyne_server_url(url)?;
	let password = match password.trim() {
		"" => crate::config::sync_server_password().unwrap_or_default(),
		password => password.to_owned(),
	};
	if password.is_empty() {
		return Err("Enter the server's password".into());
	}
	live::Client::new(&url, &password)
		.devices()
		.map_err(|error| format!("Could not connect: {error}"))?;
	crate::config::save_zenosyne_sync_server(&url, &password)
		.map_err(|error| format!("Connected, but could not save it: {error}"))?;
	Ok(DatabaseSyncSettings::load())
}

/// The server this device is to sync with, or `None` until one is entered.
fn chosen() -> Option<SyncServer> {
	DatabaseSyncSettings::load().server()
}

fn run() {
	let Some(path) = crate::task_db::path() else {
		set_status("Database sync: no data directory".into());
		return;
	};
	let lock_path = path.with_file_name("zenosyne-sync.owner");
	loop {
		let Some(server) = chosen() else {
			set_status("Database sync not connected; enter the sync server in Settings".into());
			std::thread::sleep(Duration::from_secs(5));
			continue;
		};
		let attempt = (|| -> io::Result<()> {
			let lock = fs::OpenOptions::new()
				.write(true)
				.create(true)
				.truncate(false)
				.open(&lock_path)?;
			crate::fsutil::make_private(&lock_path)?;
			// Unlike fsutil::locked, failure must never permit two owners.
			if let Err(error) = lock.try_lock() {
				set_status("Database sync running in another Zenosyne process".into());
				return Err(other(error));
			}
			set_status("Database sync connecting…".into());
			// Brings the database up to date if nothing else has yet.
			drop(crate::task_db::Database::open(&path).map_err(other)?);
			let SyncServer { url, password } = &server;
			let still = || chosen().as_ref() == Some(&server);
			live::run(&path, url, password, still, |result| report(result, url))
		})();
		if let Err(e) = attempt
			&& status() != "Database sync running in another Zenosyne process"
		{
			set_failure(format!("Database sync waiting; local data saved: {e}"));
		}
		std::thread::sleep(Duration::from_secs(5));
	}
}

/// What one exchange with the server moved.
struct Exchanged {
	received: store::Received,
	sent: BTreeSet<Row>,
}

impl Exchanged {
	fn log(&self) {
		if !self.received.rows.is_empty() {
			log_activity(format!(
				"Received {} from the cloud",
				describe(&self.received.rows)
			));
		}
		for text in &self.received.both_kept {
			log_activity(format!(
				"Kept what two devices wrote in the {text} at the same time"
			));
		}
		if !self.sent.is_empty() {
			log_activity(format!("Sent {} to the cloud", describe(&self.sent)));
		}
	}
}

//! Shares the user's data between their devices through a server: Turso, or
//! where that is chosen, the Zenosyne sync server ([`live`]).
//!
//! The apps read and write ordinary SQLite tables and never wait for sync.
//! One worker, in whichever process holds the lock, does the rest: every few
//! seconds with Turso, and as things happen with the other.
//!
//! 1. Triggers have noted which rows changed. [`store::capture`] compares each
//!    with what was last known of it and stamps the fields that differ.
//! 2. New fields from other devices are read from the server and merged, field
//!    by field, the latest edit winning ([`cells`]).
//! 3. The result is written back to the tables ([`store`]), and this device's
//!    new fields are sent ([`remote`], or [`live`]).
//!
//! What is shared is listed in [`tables`]. Credentials, Google caches and
//! device settings are not. [`legacy`] moves data over from the formats used
//! before schema 24.
mod cells;
pub(crate) mod legacy;
mod live;
pub(crate) mod projection;
mod remote;
pub(crate) mod store;
pub(crate) mod tables;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod tree;

use rusqlite::Connection;
use std::{
	collections::BTreeSet,
	fs, io,
	path::Path,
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

/// Connects to the sync server at `url` the way sync does, with a scratch
/// replica that is thrown away afterwards, so the real one is never touched.
/// Blocking: it runs on a thread of its own and waits up to 30 seconds.
pub fn test_connection(url: &str) -> Result<(), String> {
	let url = url.trim().to_owned();
	if url.is_empty() {
		return Err("Enter the sync server URL first".into());
	}
	crate::config::validate_database_sync_url(&url)?;
	let parent = crate::task_db::path()
		.and_then(|path| path.parent().map(Path::to_path_buf))
		.ok_or("No data directory to test the connection from")?;
	let scratch = parent.join(format!(
		"turso-test-{}-{}",
		std::process::id(),
		chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
	));
	let worker_scratch = scratch.clone();
	let result = std::thread::Builder::new()
		.name("zenosyne-sync-test".into())
		.spawn(move || -> io::Result<()> {
			fs::create_dir_all(&worker_scratch)?;
			crate::fsutil::make_private(&worker_scratch)?;
			let replica_path = worker_scratch.join("replica.db");
			let _ = rustls::crypto::ring::default_provider().install_default();
			let runtime = tokio::runtime::Builder::new_current_thread()
				.enable_all()
				.build()?;
			runtime.block_on(async {
				let attempt = async {
					let replica = turso::sync::Builder::new_remote(
						replica_path
							.to_str()
							.ok_or_else(|| other("invalid database path"))?,
					)
					.with_remote_url(&url)
					.build()
					.await
					.map_err(other)?;
					let conn = replica.connect().await.map_err(other)?;
					let mut rows = conn.query("SELECT 1", ()).await.map_err(other)?;
					rows.next().await.map_err(other)?;
					drop(rows);
					replica.pull().await.map_err(other)?;
					Ok::<_, io::Error>(())
				};
				tokio::time::timeout(Duration::from_secs(30), attempt)
					.await
					.map_err(|_| other("timed out after 30 seconds"))?
			})
		})
		.map_err(|error| format!("Could not start the connection test: {error}"))?
		.join()
		.map_err(|_| "The connection test stopped unexpectedly".to_owned())
		.and_then(|result| result.map_err(|error| error.to_string()));
	let _ = fs::remove_dir_all(&scratch);
	result.map_err(|error| format!("Could not connect: {error}"))
}

/// What Settings says about the Zenosyne sync server.
pub const ZENOSYNE_SERVER_INFO: &str = "Takes the place of Turso, and sends an edit to your other devices as soon as you make it. The setup guide says how to run one. Devices sync only with those on the same server, so switch every device.";
/// What it says by the address of the Turso server while the other is used.
pub const TURSO_NOT_USED: &str =
	"Not used while the Zenosyne sync server is turned on, under Application.";

/// Tests the Zenosyne sync server at `url` and, if it answers, has this device
/// use it from now on. A blank `password` stands for the one saved before.
/// Blocking, for up to half a minute.
pub fn use_zenosyne_server(url: &str, password: &str) -> Result<DatabaseSyncSettings, String> {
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

/// Has this device use the Turso server again.
pub fn use_turso() -> Result<DatabaseSyncSettings, String> {
	crate::config::stop_zenosyne_sync_server()
		.map_err(|error| format!("Could not save it: {error}"))?;
	Ok(DatabaseSyncSettings::load())
}

/// The server this device is to sync with, or `None` when sync is off.
fn chosen() -> Option<SyncServer> {
	DatabaseSyncSettings::load().server()
}

fn run() {
	let Some(path) = crate::task_db::path() else {
		set_status("Database sync: no data directory".into());
		return;
	};
	let parent = path.parent().expect("database directory");
	let lock_path = parent.join("zenosyne-sync.owner");
	loop {
		let Some(server) = chosen() else {
			set_status("Database sync disabled; configure a server URL in Settings".into());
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
			let url = match &server {
				SyncServer::Turso { url } => url,
				SyncServer::Zenosyne { url, password } => {
					// Only repeats what the Turso server has.
					remove_replicas(parent, None);
					let still = || chosen().as_ref() == Some(&server);
					live::run(&path, url, password, still, |result| report(result, url))?;
					drop(lock);
					return Ok(());
				}
			};
			let _ = rustls::crypto::ring::default_provider().install_default();
			let runtime = tokio::runtime::Builder::new_current_thread()
				.enable_all()
				.build()?;
			// The replica only repeats what the server has. Whatever is wrong
			// with it, a new one is the way on, not this thread ending.
			let work = std::panic::AssertUnwindSafe(|| runtime.block_on(transport(&path, url)));
			std::panic::catch_unwind(work).unwrap_or_else(|_| {
				remove_replicas(parent, None);
				Err(other("the sync engine stopped unexpectedly"))
			})?;
			drop(lock);
			Ok(())
		})();
		if let Err(e) = attempt
			&& status() != "Database sync running in another Zenosyne process"
		{
			set_failure(format!("Database sync waiting; local data saved: {e}"));
		}
		std::thread::sleep(Duration::from_secs(5));
	}
}

/// How long one exchange with the server may take, and the first one, which
/// can carry everything.
const PATIENCE: Duration = Duration::from_secs(45);
const FIRST_PATIENCE: Duration = Duration::from_secs(600);

/// How many exchanges pass before the server is asked again whether it is
/// still the one the replica is of. A failed one has it asked right away.
const CHECK_EVERY: u32 = 60;

/// The folder of the replicas, next to the database.
const REPLICAS: &str = "turso";

/// Each server has a replica of its own. One that met another server would
/// mix the pages of both.
fn replica_name(url: &str) -> String {
	use sha2::Digest;
	let digest = sha2::Sha256::digest(url.as_bytes());
	let hex: String = digest[..8]
		.iter()
		.map(|byte| format!("{byte:02x}"))
		.collect();
	format!("replica-{hex}.db")
}

/// Deletes the replicas in `parent`'s folder of them, with the files that
/// belong to each, except the one named `keep`.
fn remove_replicas(parent: &Path, keep: Option<&str>) {
	let Ok(entries) = fs::read_dir(parent.join(REPLICAS)) else {
		return;
	};
	for entry in entries.flatten() {
		let name = entry.file_name();
		let name = name.to_string_lossy();
		if name.starts_with("replica")
			&& keep.is_none_or(|keep| !name.starts_with(keep))
			&& let Err(error) = fs::remove_file(entry.path())
		{
			log::warn!("could not remove an old sync replica: {error}");
		}
	}
}

async fn transport(path: &Path, url: &str) -> io::Result<()> {
	// Before the server is asked anything: started without a network, this gets
	// no further, and each edit keeps the time it had.
	store::capture_local(path)?;
	let parent = path
		.parent()
		.ok_or_else(|| other("missing database directory"))?;
	let replica_directory = parent.join(REPLICAS);
	fs::create_dir_all(&replica_directory)?;
	crate::fsutil::make_private(&replica_directory)?;
	let name = replica_name(url);
	if store::replaced(path, url, remote::ask(url)?.as_ref())? {
		log_activity("The sync server lost data; sending it what is here".into());
		remove_replicas(parent, None);
	} else {
		remove_replicas(parent, Some(&name));
	}
	let replica_path = replica_directory.join(name);
	let future = turso::sync::Builder::new_remote(
		replica_path
			.to_str()
			.ok_or_else(|| other("invalid database path"))?,
	)
	.with_remote_url(url)
	.build();
	let replica = tokio::time::timeout(Duration::from_secs(30), future)
		.await
		.map_err(other)?
		.map_err(other)?;
	crate::fsutil::make_private(&replica_path)?;
	let conn = replica.connect().await.map_err(other)?;
	let mut patience = FIRST_PATIENCE;
	let mut checked = Some(0);
	loop {
		if chosen() != Some(SyncServer::Turso { url: url.into() }) {
			return Ok(());
		}
		// Whether or not the server answers, edits keep the time they had.
		store::capture_local(path)?;
		let exchange = async {
			if checked.is_none_or(|cycles| cycles >= CHECK_EVERY) {
				if store::replaced(path, url, remote::ask(url)?.as_ref())? {
					return Ok(None);
				}
				checked = Some(0);
			}
			cycle(&conn, &replica, path, url).await.map(Some)
		};
		match tokio::time::timeout(patience, exchange).await {
			// Connecting again starts a new replica.
			Ok(Ok(None)) => return Ok(()),
			Ok(Ok(Some(exchanged))) => {
				patience = PATIENCE;
				checked = checked.map(|cycles| cycles + 1);
				report(Ok(&exchanged), url);
			}
			Ok(Err(e)) => {
				checked = None;
				report(Err(e), url);
			}
			Err(e) => return Err(other(e)),
		}
		tokio::time::sleep(Duration::from_secs(5)).await;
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

/// One exchange with the server: reads what is new, merges it, and sends what
/// the server does not have. Interrupted anywhere, the next one carries on.
async fn cycle(
	conn: &turso::Connection,
	replica: &turso::sync::Database,
	path: &Path,
	url: &str,
) -> io::Result<Exchanged> {
	replica.pull().await.map_err(other)?;
	remote::install(conn).await?;
	let server = remote::devices(conn).await?;
	let plan = store::plan(path, url, &server)?;
	let incoming = remote::fetch(conn, server, &plan).await?;
	let received = store::receive(path, url, &plan, incoming)?;
	let outgoing = store::outgoing(path)?;
	if plan.join || !outgoing.is_empty() {
		remote::publish(conn, &outgoing).await?;
		replica.push().await.map_err(other)?;
		store::sent(path, &outgoing)?;
	}
	replica.checkpoint().await.map_err(other)?;
	Ok(Exchanged {
		received,
		sent: outgoing.rows(),
	})
}

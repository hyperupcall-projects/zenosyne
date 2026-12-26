//! Cheap change detection for the local database.
//!
//! The apps poll the database every couple of seconds for edits made by other
//! Zenosyne processes, the sync worker and writes to Google. Reading and
//! parsing every document on every poll is what made that poll expensive, so
//! triggers bump a counter whenever a watched table changes, and a poll reads
//! the counters first. Only the parts whose counter moved are read again.
//!
//! The counters live in the database rather than in memory, so a change made
//! by any process (or by an older build without these triggers' knowledge,
//! since the triggers belong to the file) is seen by every other process.
//!
//! [`Watch`] tells when to look at them, so that a change shows at once and
//! not at the next poll.

use rusqlite::{Connection, OptionalExtension};
use std::path::Path;
use std::time::Duration;

/// Counter for one document of the `documents` table.
fn document(key: &str) -> String {
	format!("doc:{key}")
}

/// Bumped when local Google operations or stable ID mappings change.
const OVERLAY: &str = "google.overlay";

/// Bumped by changes to any settings table (see [`crate::settings`]).
const SETTINGS: &str = "settings";

/// Bumped by changes to the stored nights of sleep (see
/// `calendar::sleep::store`).
const SLEEP: &str = "sleep";

/// The counters a poll compares against what it last applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counters {
	/// Any input to the shared calendar reader changed.
	pub calendar: i64,
	pub habits: i64,
	pub alarms: i64,
	/// The stopwatch, timers and world clocks.
	pub clock: i64,
	pub overlay: i64,
	/// Moves whenever anything the apps' `Config` holds changes: a setting,
	/// or one of the shared documents laid into it.
	pub config: i64,
	/// Moves whenever a stored night of sleep changes.
	pub sleep: i64,
	/// Moves whenever note metadata changes, including changes from sync.
	pub notes: i64,
	/// Moves whenever something eaten, or anything else the Food Tracker
	/// shares, changes, weights and recorded workouts included.
	pub food: i64,
	/// Moves whenever a workout, a day's steps or anything else the Fitness
	/// Tracker shares changes.
	pub fitness: i64,
	/// Moves whenever a number any metric reads may have changed, whichever
	/// table it is in (see [`crate::metrics`]).
	pub metrics: i64,
	/// Moves whenever a dashboard or one of its widgets changes.
	pub dashboards: i64,
}

const CREATE: &str = "CREATE TABLE IF NOT EXISTS zenosyne_change_counters(name TEXT PRIMARY KEY, value INTEGER NOT NULL);";

/// A trigger body that adds one to the counter `name` (an SQL expression).
fn bump(name: &str) -> String {
	// Neither UPSERT nor `OR IGNORE` can be relied on in a trigger body: the
	// outer statement's conflict policy replaces the trigger's own, so the
	// row is created with an explicit existence check instead.
	format!(
		"INSERT INTO zenosyne_change_counters SELECT {name},0 WHERE NOT EXISTS (SELECT 1 FROM zenosyne_change_counters WHERE name={name}); \
         UPDATE zenosyne_change_counters SET value=value+1 WHERE name={name};"
	)
}

/// Makes every insert, update and delete on `table` bump `counter`.
pub(crate) fn watch(db: &Connection, table: &str, counter: &str) -> rusqlite::Result<()> {
	for operation in ["INSERT", "UPDATE", "DELETE"] {
		db.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS zenosyne_change_{table}_{op} AFTER {operation} ON {table} BEGIN {body} END;",
            op = operation.to_ascii_lowercase(),
            body = bump(&format!("'{counter}'")),
        ))?;
	}
	Ok(())
}

/// The triggers on the data tables, installed during versioned setup and sync
/// enrollment (see `settings::schema::create_data`).
/// Idempotent, and expects the tables to exist.
pub(crate) fn install_data(db: &Connection) -> rusqlite::Result<()> {
	db.execute_batch(CREATE)?;
	watch(db, "sleep_nights", SLEEP)?;
	watch(db, crate::settings::schema::EVENT_METADATA.name, "calendar")?;
	watch(db, crate::settings::schema::NOTES.name, "notes")?;
	// Looking a food up is no news to the screens.
	for table in crate::settings::schema::FOOD_TABLES
		.iter()
		.filter(|table| table.synced)
	{
		watch(db, table.name, "food")?;
	}
	for table in crate::settings::schema::FITNESS_TABLES
		.iter()
		.filter(|table| table.synced)
	{
		watch(db, table.name, "fitness")?;
	}
	use crate::settings::schema as tables;
	for (table, counter) in [
		(&tables::MEASUREMENTS, "readings"),
		(&tables::MEASUREMENT_READINGS, "readings"),
		(&tables::MEASUREMENT_RULES, "measurement_rules"),
		(&tables::MEASUREMENT_MILESTONES, "measurement_rules"),
		(&tables::HABIT_RULES, "habit_rules"),
		(&tables::SCREEN_TIME_USAGE, "screen_time"),
		(&tables::DASHBOARDS, "dashboards"),
		(&tables::DASHBOARD_WIDGETS, "dashboards"),
	] {
		watch(db, table.name, counter)?;
	}
	Ok(())
}

pub(crate) fn install_calendar(db: &Connection) -> rusqlite::Result<()> {
	for table in [
		"google_sync_events",
		"google_sync_windows",
		"google_task_records",
	] {
		watch(db, table, "calendar")?;
	}
	Ok(())
}

/// Creates the counter table and the triggers that maintain it. Idempotent.
pub(crate) fn install(db: &Connection) -> rusqlite::Result<()> {
	db.execute_batch(CREATE)?;
	// A document's counter is named after its key, whichever table keeps it.
	for table in ["documents", "caches", "device_state"] {
		for (operation, key) in [
			("INSERT", "NEW.key"),
			("UPDATE", "NEW.key"),
			("DELETE", "OLD.key"),
		] {
			let name = format!("'doc:'||{key}");
			db.execute_batch(&format!(
                "CREATE TRIGGER IF NOT EXISTS zenosyne_change_{table}_{op} AFTER {operation} ON {table} BEGIN {body} END;",
                op = operation.to_ascii_lowercase(),
                body = bump(&name),
            ))?;
		}
	}
	let settings = crate::settings::schema::TABLES.map(|table| (table.name, SETTINGS));
	for (table, counter) in [("google_entities", OVERLAY), ("google_id_map", OVERLAY)]
		.into_iter()
		.chain(settings)
	{
		watch(db, table, counter)?;
	}
	Ok(())
}

/// Reads every counter in one query. A counter that has never been bumped
/// reads as zero.
pub fn read(path: &Path) -> Result<Counters, String> {
	let mut database = crate::task_db::Database::open(path)?;
	read_from(database.connection()).map_err(|e| e.to_string())
}

pub(crate) fn read_from(db: &Connection) -> rusqlite::Result<Counters> {
	let value = |name: &str| -> rusqlite::Result<i64> {
		Ok(db
			.query_row(
				"SELECT value FROM zenosyne_change_counters WHERE name=?1",
				[name],
				|row| row.get(0),
			)
			.optional()?
			.unwrap_or(0))
	};
	let mut config = value(SETTINGS)?;
	for section in crate::shared_data::SECTIONS {
		config += value(&document(&format!("shared.{section}")))?;
	}
	let habits = value(&document(crate::task_db::keys::HABITS))? + value("habit_rules")?;
	let readings = value("readings")?;
	let fitness = value("fitness")?;
	let food = value("food")? + readings + fitness;
	let sleep = value(SLEEP)?;
	let metrics =
		food + value("screen_time")? + sleep + habits + config + value("measurement_rules")?;
	// A rule can mark a habit's days from any metric, so while there is one,
	// anything measured is news to the habits.
	let ruled: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM habit_rules)", [], |row| {
		row.get(0)
	})?;
	Ok(Counters {
		calendar: value("calendar")?
			+ value(OVERLAY)?
			+ value(SLEEP)?
			+ value(&document(crate::task_db::keys::SYNC_STATE))?
			+ value(&document(crate::calendar::operations::SERIES_EDITS))?
			+ value(&document(crate::task_db::keys::GOOGLE_DELETES))?,
		alarms: value(&document(crate::task_db::keys::ALARMS))?,
		clock: value(&document(crate::task_db::keys::CLOCK))?,
		habits: if ruled { metrics } else { habits },
		// Settling a series edit unlocks the occurrences it locked, which
		// only its record in the documents tells.
		overlay: value(OVERLAY)? + value(&document(crate::calendar::operations::SERIES_EDITS))?,
		config,
		sleep,
		notes: value("notes")?,
		food,
		fitness,
		metrics,
		dashboards: value("dashboards")?,
	})
}

/// How often each of the parts of the app that `counters` names has changed,
/// for telling whether what was worked out from them still holds. The names
/// are those [`install`] and [`install_data`] bump.
pub(crate) fn stamp(db: &Connection, counters: &[&str]) -> rusqlite::Result<String> {
	let mut query =
		db.prepare_cached("SELECT value FROM zenosyne_change_counters WHERE name=?1")?;
	let mut stamp = String::new();
	for name in counters {
		let value: i64 = query
			.query_row([name], |row| row.get(0))
			.optional()?
			.unwrap_or(0);
		stamp.push_str(&format!("/{value}"));
	}
	Ok(stamp)
}

/// Reads the counters again and again over one connection, for a watcher
/// that looks often.
pub struct Reader(crate::task_db::Database);

impl Reader {
	pub fn open(path: &Path) -> Result<Self, String> {
		crate::task_db::Database::open(path).map(Self)
	}

	pub fn read(&mut self) -> Result<Counters, String> {
		read_from(self.0.connection()).map_err(|e| e.to_string())
	}
}

/// Tells when any process writes to the database, without reading it.
///
/// It says that something was written, not what, and may say so once too
/// often. Where files cannot be watched, only the time passes.
pub struct Watch {
	#[cfg(any(target_os = "linux", target_os = "android"))]
	inotify: Option<inotify::Inotify>,
}

impl Watch {
	pub fn new(database: &Path) -> Self {
		#[cfg(any(target_os = "linux", target_os = "android"))]
		return Self {
			inotify: inotify::Inotify::new(database)
				.map_err(|error| log::warn!("could not watch the database: {error}"))
				.ok(),
		};
		#[cfg(not(any(target_os = "linux", target_os = "android")))]
		{
			let _ = database;
			Self {}
		}
	}

	/// Waits until the database is written to, for up to `at_most`, and
	/// returns whether it was. Writes since the last call count.
	pub fn wait(&mut self, at_most: Duration) -> bool {
		#[cfg(any(target_os = "linux", target_os = "android"))]
		if let Some(inotify) = &mut self.inotify {
			match inotify.wait(at_most) {
				Ok(written) => return written,
				Err(error) => {
					log::warn!("could not watch the database any longer: {error}");
					self.inotify = None;
				}
			}
		}
		std::thread::sleep(at_most);
		false
	}
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod inotify {
	use std::ffi::OsString;
	use std::io;
	use std::mem::MaybeUninit;
	use std::os::fd::OwnedFd;
	use std::path::Path;
	use std::time::{Duration, Instant};

	use rustix::event::{PollFd, PollFlags, Timespec};
	use rustix::fs::inotify::{CreateFlags, Reader, WatchFlags};
	use rustix::io::Errno;

	pub(super) struct Inotify {
		file: OwnedFd,
		/// The database and the files SQLite writes a commit to first.
		names: [OsString; 3],
	}

	impl Inotify {
		pub(super) fn new(database: &Path) -> io::Result<Self> {
			let missing = || io::Error::from(io::ErrorKind::NotFound);
			let name = database.file_name().ok_or_else(missing)?;
			let directory = database.parent().ok_or_else(missing)?;
			let file = rustix::fs::inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
			// The directory, as SQLite deletes and makes the other two anew.
			rustix::fs::inotify::add_watch(&file, directory, WatchFlags::MODIFY)?;
			let with = |end: &str| {
				let mut name = name.to_owned();
				name.push(end);
				name
			};
			Ok(Self {
				file,
				names: [name.to_owned(), with("-wal"), with("-journal")],
			})
		}

		pub(super) fn wait(&mut self, at_most: Duration) -> io::Result<bool> {
			let until = Instant::now() + at_most;
			loop {
				if self.read()? {
					return Ok(true);
				}
				let left = until.saturating_duration_since(Instant::now());
				if left.is_zero() {
					return Ok(false);
				}
				let left = Timespec::try_from(left).map_err(io::Error::other)?;
				let mut files = [PollFd::new(&self.file, PollFlags::IN)];
				match rustix::event::poll(&mut files, Some(&left)) {
					Ok(_) | Err(Errno::INTR) => {}
					Err(error) => return Err(error.into()),
				}
			}
		}

		/// Takes in what has happened, and returns whether any of it was a
		/// write to the database.
		fn read(&self) -> io::Result<bool> {
			let mut buffer = [MaybeUninit::uninit(); 4096];
			let mut reader = Reader::new(&self.file, &mut buffer);
			let mut written = false;
			loop {
				match reader.next() {
					Ok(event) => {
						use std::os::unix::ffi::OsStrExt;
						// Without a name: so much happened that some was dropped.
						written |= event.file_name().is_none_or(|name| {
							self.names
								.iter()
								.any(|known| known.as_bytes() == name.to_bytes())
						});
					}
					Err(Errno::AGAIN) => return Ok(written),
					Err(Errno::INTR) => {}
					Err(error) => return Err(error.into()),
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	#[cfg(any(target_os = "linux", target_os = "android"))]
	fn a_write_by_another_connection_ends_the_wait() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("zenosyne.sqlite3");
		read(&path).unwrap();
		let mut watch = Watch::new(&path);
		assert!(watch.inotify.is_some());
		// Looking is not writing, or a poll would set off the next.
		read(&path).unwrap();
		std::fs::write(dir.path().join("something-else"), "x").unwrap();
		assert!(!watch.wait(Duration::from_millis(200)));

		let long = Duration::from_secs(20);
		let writer = path.clone();
		let writing = std::thread::spawn(move || {
			std::thread::sleep(Duration::from_millis(200));
			crate::task_db::write_document_json(&writer, "routes", "[1]").unwrap();
			std::time::Instant::now()
		});
		assert!(watch.wait(long));
		let woken = std::time::Instant::now();
		let written = writing.join().unwrap();
		assert!(woken.saturating_duration_since(written) < Duration::from_secs(5));

		// One made while nobody was waiting is not missed.
		while watch.wait(Duration::from_millis(100)) {}
		crate::task_db::write_document_json(&path, "routes", "[2]").unwrap();
		assert!(watch.wait(long));
	}

	#[test]
	fn each_watched_change_moves_only_its_own_counter() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("zenosyne.sqlite3");
		let start = read(&path).unwrap();

		crate::task_db::write_document_json(&path, crate::task_db::keys::HABITS, "{}").unwrap();
		let after_habits = read(&path).unwrap();
		assert!(after_habits.habits > start.habits);
		assert_eq!(after_habits.overlay, start.overlay);

		// Unrelated documents do not wake the habits reader.
		crate::task_db::write_document_json(&path, "routes", "[]").unwrap();
		let after_routes = read(&path).unwrap();
		assert_eq!(after_routes.habits, after_habits.habits);

		let mut database = crate::task_db::Database::open(&path).unwrap();
		database
			.connection()
			.execute(
				"INSERT INTO google_id_map(local,remote,calendar) VALUES('a','b','c')",
				[],
			)
			.unwrap();
		let after_map = read(&path).unwrap();
		assert!(after_map.overlay > after_routes.overlay);
		assert_eq!(after_map.habits, after_routes.habits);
		assert_eq!(after_map.config, after_routes.config);

		// Settings, and the documents the config holds, move the config's.
		let mut reader = Reader::open(&path).unwrap();
		crate::settings::update(&path, |config: &mut crate::config::Config| {
			config.calendar.weekly_day_width = 200;
		})
		.unwrap();
		let after_setting = reader.read().unwrap();
		assert!(after_setting.config > after_map.config);
		assert_eq!(after_setting.overlay, after_map.overlay);
		let notepad = crate::config::NotepadText {
			text: "milk".into(),
		};
		crate::shared_data::save_section(&path, "notepad", &notepad).unwrap();
		let after_notepad = reader.read().unwrap();
		assert!(after_notepad.config > after_setting.config);
		assert_eq!(after_notepad.sleep, after_setting.sleep);

		// Stored nights move only theirs.
		let mut database = crate::task_db::Database::open(&path).unwrap();
		crate::settings::schema::create_data(database.connection()).unwrap();
		database
			.connection()
			.execute(
				"INSERT INTO sleep_nights VALUES('app','n','2030-11-04','a','b','{}')",
				[],
			)
			.unwrap();
		let after_night = reader.read().unwrap();
		assert!(after_night.sleep > after_notepad.sleep);
		assert_eq!(
			(after_night.config, after_night.overlay, after_night.habits),
			(
				after_notepad.config,
				after_notepad.overlay,
				after_notepad.habits
			)
		);
	}
}

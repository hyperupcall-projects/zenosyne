//! Daily backups of this device's database, thinned as they age. Only the
//! desktop app offers them; the switch is in its desktop preferences.
//!
//! While [`Settings::enabled`], a worker started by [`start`] checks every
//! few minutes whether today's backup exists and makes it if not, so a day
//! the app was closed is caught up the next time it runs. A backup is taken
//! with SQLite's backup API, so it is consistent while the app writes and
//! includes committed WAL data. It is checked with `PRAGMA integrity_check`,
//! gzipped, and appears under its final name only once it is complete.
//!
//! After each new backup, the oldest are deleted until what is left is the
//! newest backup of each of the last [`KEEP_DAILY`] days, [`KEEP_WEEKLY`]
//! weeks and [`KEEP_MONTHLY`] months that have one. Only files named like a
//! backup are ever deleted. See `docs/backups.md` for restoring one.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};

/// How many of the newest days, weeks and months keep a backup each.
pub const KEEP_DAILY: usize = 7;
pub const KEEP_WEEKLY: usize = 4;
pub const KEEP_MONTHLY: usize = 12;

/// How long after start the first check waits, so it stays out of the way of
/// the app opening the database.
const FIRST_CHECK: Duration = Duration::from_secs(60);
/// How often the worker looks for a missing backup. A check is one settings
/// read and one file lookup.
const CHECK_EVERY: Duration = Duration::from_secs(10 * 60);
/// Unfinished files from an attempt that was cut short are removed once they
/// are this old, so they never belong to an attempt still running.
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

const PREFIX: &str = "zenosyne-";
const SUFFIX: &str = ".sqlite3.gz";
const PARTIAL_PREFIX: &str = ".zenosyne-backup-";

/// Whether this device backs up its database. It describes this device, so it
/// stays on it, in the desktop's settings only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	pub enabled: bool,
}

impl Settings {
	/// Reads only this setting, without the rest. Off when it cannot be read.
	pub fn load() -> Self {
		let Some(database) = crate::task_db::path() else {
			return Self::default();
		};
		match crate::settings::device_value(&database, "backups.enabled") {
			Ok(value) => Self {
				enabled: value
					.as_ref()
					.and_then(serde_json::Value::as_bool)
					.unwrap_or_default(),
			},
			Err(error) => {
				log::warn!("could not read the backup setting: {error}");
				Self::default()
			}
		}
	}
}

/// Where backups are kept: a `backups` folder next to the database.
pub fn directory() -> Option<PathBuf> {
	Some(crate::task_db::path()?.parent()?.join("backups"))
}

/// [`directory`] as it is shown to a person, with the home directory as `~`.
pub fn shown_directory() -> String {
	let Some(directory) = directory() else {
		return "a backups folder next to the database".to_owned();
	};
	if let Some(home) = directories::BaseDirs::new()
		&& let Ok(rest) = directory.strip_prefix(home.home_dir())
	{
		return format!("~/{}", rest.display());
	}
	directory.display().to_string()
}

/// What the info symbol beside the switch says.
pub fn info() -> String {
	format!(
		"Once a day, saves a compressed copy of this device's database to {}. Keeps one for each of the last {KEEP_DAILY} days, {KEEP_WEEKLY} weeks and {KEEP_MONTHLY} months. To restore one, see the Backups page of the documentation.",
		shown_directory()
	)
}

/// The name of the backup made on `day`.
pub fn file_name(day: NaiveDate) -> String {
	format!("{PREFIX}{}{SUFFIX}", day.format("%Y-%m-%d"))
}

/// The day a backup was made, or `None` for a file that is not a backup.
fn day_of(name: &str) -> Option<NaiveDate> {
	let day = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
	NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// Makes `day`'s backup of `database` in `directory` unless it already
/// exists, then deletes backups that are no longer kept. Returns the new
/// backup, or `None` when `day` already had one.
pub fn run(database: &Path, directory: &Path, day: NaiveDate) -> io::Result<Option<PathBuf>> {
	let destination = directory.join(file_name(day));
	if destination.exists() {
		return Ok(None);
	}
	fs::create_dir_all(directory)?;
	crate::fsutil::make_private(directory)?;
	remove_stale(directory);

	let staging = tempfile::Builder::new()
		.prefix(PARTIAL_PREFIX)
		.tempdir_in(directory)?;
	let copy = staging.path().join("zenosyne.sqlite3");
	crate::database_migration::copy(database, &copy)?;

	let mut compressed = tempfile::Builder::new()
		.prefix(PARTIAL_PREFIX)
		.tempfile_in(directory)?;
	{
		let mut encoder =
			flate2::write::GzEncoder::new(compressed.as_file_mut(), flate2::Compression::best());
		io::copy(&mut fs::File::open(&copy)?, &mut encoder)?;
		encoder.finish()?.flush()?;
	}
	compressed.as_file().sync_all()?;
	crate::fsutil::make_private(compressed.path())?;
	drop(staging);
	match compressed.persist_noclobber(&destination) {
		Ok(_) => {}
		// Another process made the same day's backup first.
		Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
		Err(error) => return Err(error.error),
	}
	if let Ok(parent) = fs::File::open(directory) {
		let _ = parent.sync_all();
	}
	prune(directory)?;
	Ok(Some(destination))
}

/// Deletes the backups in `directory` that [`kept`] does not keep.
fn prune(directory: &Path) -> io::Result<()> {
	let backups: Vec<(NaiveDate, PathBuf)> = fs::read_dir(directory)?
		.filter_map(Result::ok)
		.filter_map(|entry| {
			let day = day_of(entry.file_name().to_str()?)?;
			Some((day, entry.path()))
		})
		.collect();
	let keep = kept(backups.iter().map(|(day, _)| *day));
	for (day, path) in backups {
		if !keep.contains(&day) {
			fs::remove_file(&path)?;
		}
	}
	Ok(())
}

/// Removes what an attempt cut short left behind.
fn remove_stale(directory: &Path) {
	let Ok(entries) = fs::read_dir(directory) else {
		return;
	};
	for entry in entries.filter_map(Result::ok) {
		let partial = entry
			.file_name()
			.to_str()
			.is_some_and(|name| name.starts_with(PARTIAL_PREFIX));
		let stale = entry
			.metadata()
			.and_then(|metadata| metadata.modified())
			.ok()
			.and_then(|modified| SystemTime::now().duration_since(modified).ok())
			.is_some_and(|age| age > STALE_AFTER);
		if partial && stale {
			let path = entry.path();
			let _ = fs::remove_dir_all(&path).or_else(|_| fs::remove_file(&path));
		}
	}
}

/// Which day, week or month a day falls in, as two numbers.
type Period = fn(&NaiveDate) -> (i32, u32);

/// Of backups made on `days`, those to keep: the newest of each of the last
/// [`KEEP_DAILY`] days, [`KEEP_WEEKLY`] ISO weeks and [`KEEP_MONTHLY`] months
/// that have one. It counts the days that have backups rather than calendar
/// days, so a long gap never deletes everything.
fn kept(days: impl IntoIterator<Item = NaiveDate>) -> BTreeSet<NaiveDate> {
	let mut newest_first: Vec<NaiveDate> = days.into_iter().collect();
	newest_first.sort_unstable_by(|a, b| b.cmp(a));
	newest_first.dedup();
	let rules: [(usize, Period); 3] = [
		(KEEP_DAILY, |day| (day.year(), day.ordinal())),
		(KEEP_WEEKLY, |day| {
			(day.iso_week().year(), day.iso_week().week())
		}),
		(KEEP_MONTHLY, |day| (day.year(), day.month())),
	];
	let mut keep = BTreeSet::new();
	for (count, period) in rules {
		let mut periods = Vec::with_capacity(count);
		for day in &newest_first {
			let current = period(day);
			if periods.last() == Some(&current) {
				continue;
			}
			if periods.len() == count {
				break;
			}
			periods.push(current);
			keep.insert(*day);
		}
	}
	keep
}

static STARTED: OnceLock<()> = OnceLock::new();

/// Starts the worker that makes the daily backup while backups are on. Only
/// the first call starts one; test runs never do.
pub fn start() {
	if crate::config::isolated() {
		return;
	}
	STARTED.get_or_init(|| {
		if let Err(error) = std::thread::Builder::new()
			.name("zenosyne-backups".into())
			.spawn(work)
		{
			log::warn!("backups could not start: {error}");
		}
	});
}

fn work() {
	std::thread::sleep(FIRST_CHECK);
	// Logged once per distinct failure, not once per check.
	let mut last_error = None;
	loop {
		match check() {
			Ok(Some(path)) => {
				log::info!("backed up the database to {}", path.display());
				last_error = None;
			}
			Ok(None) => last_error = None,
			Err(error) => {
				let error = error.to_string();
				if last_error.as_ref() != Some(&error) {
					log::warn!("could not back up the database: {error}");
					last_error = Some(error);
				}
			}
		}
		std::thread::sleep(CHECK_EVERY);
	}
}

fn check() -> io::Result<Option<PathBuf>> {
	if !Settings::load().enabled {
		return Ok(None);
	}
	let (Some(database), Some(directory)) = (crate::task_db::path(), directory()) else {
		return Ok(None);
	};
	run(&database, &directory, Local::now().date_naive())
}

#[cfg(test)]
mod tests {
	use super::*;
	use rusqlite::Connection;
	use std::io::Read;

	fn day(text: &str) -> NaiveDate {
		NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
	}

	/// A database whose row is only in its WAL while the connection is open.
	fn live_database(directory: &Path) -> (PathBuf, Connection) {
		let path = directory.join("zenosyne.sqlite3");
		let db = Connection::open(&path).unwrap();
		db.execute_batch(
			"PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
			 CREATE TABLE tasks(title TEXT); INSERT INTO tasks VALUES('Water the plants');",
		)
		.unwrap();
		(path, db)
	}

	fn restore(backup: &Path, to: &Path) {
		let mut bytes = Vec::new();
		flate2::read::GzDecoder::new(fs::File::open(backup).unwrap())
			.read_to_end(&mut bytes)
			.unwrap();
		fs::write(to, bytes).unwrap();
	}

	#[test]
	fn a_backup_restores_to_the_database_including_its_wal() {
		let directory = tempfile::tempdir().unwrap();
		let (database, _open) = live_database(directory.path());
		let backups = directory.path().join("backups");

		let made = run(&database, &backups, day("2026-12-11"))
			.unwrap()
			.unwrap();
		assert_eq!(made, backups.join("zenosyne-2026-12-11.sqlite3.gz"));

		let restored = directory.path().join("restored.sqlite3");
		restore(&made, &restored);
		let title: String = Connection::open(&restored)
			.unwrap()
			.query_row("SELECT title FROM tasks", [], |row| row.get(0))
			.unwrap();
		assert_eq!(title, "Water the plants");
		let leftovers: Vec<_> = fs::read_dir(&backups)
			.unwrap()
			.map(|entry| entry.unwrap().file_name())
			.collect();
		assert_eq!(leftovers, ["zenosyne-2026-12-11.sqlite3.gz"]);
	}

	#[test]
	fn a_day_is_backed_up_once() {
		let directory = tempfile::tempdir().unwrap();
		let (database, _open) = live_database(directory.path());
		let backups = directory.path().join("backups");
		let today = day("2026-12-11");
		assert!(run(&database, &backups, today).unwrap().is_some());
		let first = fs::read(backups.join(file_name(today))).unwrap();
		assert_eq!(run(&database, &backups, today).unwrap(), None);
		assert_eq!(fs::read(backups.join(file_name(today))).unwrap(), first);
	}

	#[test]
	fn a_missing_database_is_neither_created_nor_backed_up() {
		let directory = tempfile::tempdir().unwrap();
		let database = directory.path().join("absent.sqlite3");
		let backups = directory.path().join("backups");
		assert!(run(&database, &backups, day("2026-12-11")).is_err());
		assert!(!database.exists());
		assert!(!backups.join(file_name(day("2026-12-11"))).exists());
	}

	#[test]
	fn old_backups_are_thinned_and_other_files_are_left_alone() {
		let directory = tempfile::tempdir().unwrap();
		let (database, _open) = live_database(directory.path());
		let backups = directory.path().join("backups");
		fs::create_dir_all(&backups).unwrap();
		let mut first = day("2025-01-01");
		while first < day("2026-12-11") {
			fs::write(backups.join(file_name(first)), b"old").unwrap();
			first = first.succ_opt().unwrap();
		}
		fs::write(backups.join("notes.txt"), b"mine").unwrap();
		fs::write(backups.join("zenosyne-someday.sqlite3.gz"), b"mine").unwrap();

		run(&database, &backups, day("2026-12-11")).unwrap();

		let mut days: Vec<_> = fs::read_dir(&backups)
			.unwrap()
			.filter_map(|entry| day_of(entry.unwrap().file_name().to_str()?))
			.collect();
		days.sort();
		assert_eq!(days, Vec::from_iter(kept(days.iter().copied())));
		assert_eq!(days.len(), 7 + 2 + 11);
		assert!(backups.join("notes.txt").exists());
		assert!(backups.join("zenosyne-someday.sqlite3.gz").exists());
	}

	#[test]
	fn kept_is_the_newest_of_each_day_week_and_month() {
		let days: Vec<_> = (0..400)
			.map(|back| day("2026-12-11") - chrono::Days::new(back))
			.collect();
		let keep: Vec<_> = kept(days).into_iter().rev().collect();
		let mut expected: Vec<_> = [
			// The last seven days. They are also the newest of this week
			// (Friday the 11th) and of last week (Sunday the 6th).
			"2026-12-11",
			"2026-12-10",
			"2026-12-09",
			"2026-12-08",
			"2026-12-07",
			"2026-12-06",
			"2026-12-05",
			// The Sundays ending the two weeks before those.
			"2026-11-29",
			"2026-11-22",
			// The last day of each of the eleven months before this one.
			"2026-11-30",
			"2026-10-31",
			"2026-09-30",
			"2026-08-31",
			"2026-07-31",
			"2026-06-30",
			"2026-05-31",
			"2026-04-30",
			"2026-03-31",
			"2026-02-28",
			"2026-01-31",
		]
		.into_iter()
		.map(day)
		.collect();
		expected.sort_unstable_by(|a, b| b.cmp(a));
		assert_eq!(keep, expected);
	}

	#[test]
	fn a_long_gap_keeps_the_backups_before_it() {
		let keep = kept([day("2024-03-01"), day("2024-02-01"), day("2026-12-11")]);
		assert_eq!(keep.len(), 3);
	}

	#[test]
	fn the_switch_stays_on_this_device() {
		/// The part of the desktop's settings that holds the switch.
		#[derive(Default, Serialize, Deserialize)]
		struct Desktop {
			backups: Settings,
		}

		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("zenosyne.sqlite3");
		crate::settings::update(&path, |config: &mut Desktop| {
			config.backups.enabled = true;
		})
		.unwrap();
		assert_eq!(
			crate::settings::device_value(&path, "backups.enabled").unwrap(),
			Some(serde_json::Value::Bool(true))
		);
		assert_eq!(
			crate::settings::shared_value(&path, "backups.enabled").unwrap(),
			None
		);
		let loaded = crate::settings::load::<Desktop>(&path, |_| {}).unwrap();
		assert!(loaded.value.backups.enabled);
	}

	#[test]
	fn names_round_trip() {
		assert_eq!(
			file_name(day("2026-01-02")),
			"zenosyne-2026-01-02.sqlite3.gz"
		);
		assert_eq!(
			day_of("zenosyne-2026-01-02.sqlite3.gz"),
			Some(day("2026-01-02"))
		);
		assert_eq!(day_of("zenosyne-2026-01-02.sqlite3"), None);
		assert_eq!(day_of(".zenosyne-backup-abc"), None);
	}
}

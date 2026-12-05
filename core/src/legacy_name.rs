//! Moving stored state off the project's old names, TimeSlay and then
//! TimeParagon.
//!
//! The directories and the database file are moved by
//! `config::migrate_legacy_dirs`. This renames what lives inside the
//! database (the tables and triggers prefixed `timeslay_` or `timeparagon_`,
//! and the built-in calendar sources' `timeslay:` or `timeparagon:` IDs) and
//! the sync server's table.
use rusqlite::{Connection, params};

/// The prefixes of the tables, indexes and triggers the app created under
/// its old names.
const OLD_PREFIXES: [&str; 2] = ["timeparagon_", "timeslay_"];
const NEW_PREFIX: &str = "zenosyne_";

/// The sync server's table under the old names.
pub(crate) const OLD_REVISIONS_TABLES: [&str; 2] =
	["timeparagon_revisions_v1", "timeslay_revisions_v1"];

/// Renames the app's own tables. Their triggers and indexes are dropped
/// rather than renamed: the callers recreate them under the new names right
/// after, and a renamed trigger would be a duplicate of the new one.
///
/// Run inside the transaction that then creates the schema, so a second
/// process either finds nothing to do or waits. Idempotent.
pub(crate) fn rename_schema(tx: &Connection) -> rusqlite::Result<()> {
	for old_prefix in OLD_PREFIXES {
		let objects = tx
			.prepare(
				"SELECT type, name FROM sqlite_master
				 WHERE type IN ('table', 'index', 'trigger')
				 AND substr(name, 1, length(?1)) = ?1
				 ORDER BY type = 'table'",
			)?
			.query_map([old_prefix], |row| {
				Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
			})?
			.collect::<rusqlite::Result<Vec<_>>>()?;
		for (kind, name) in objects {
			match kind.as_str() {
				"trigger" => tx.execute_batch(&format!("DROP TRIGGER IF EXISTS \"{name}\";"))?,
				"index" => tx.execute_batch(&format!("DROP INDEX IF EXISTS \"{name}\";"))?,
				_ => {
					let renamed = format!("{NEW_PREFIX}{}", &name[old_prefix.len()..]);
					tx.execute_batch(&format!("ALTER TABLE \"{name}\" RENAME TO \"{renamed}\";"))?;
					log::info!("renamed table {name} to {renamed}");
				}
			}
		}
	}
	Ok(())
}

/// The built-in calendar sources, by old and new ID.
const SOURCE_IDS: [(&str, &str); 8] = [
	(
		"timeparagon:tasks",
		crate::calendar::sources::ZenosyneSource::Tasks.id(),
	),
	(
		"timeparagon:time-blocks",
		crate::calendar::sources::ZenosyneSource::TimeBlocks.id(),
	),
	(
		"timeparagon:habits",
		crate::calendar::sources::ZenosyneSource::Habits.id(),
	),
	("timeparagon:sleep", crate::calendar::sleep::SOURCE_ID),
	(
		"timeslay:tasks",
		crate::calendar::sources::ZenosyneSource::Tasks.id(),
	),
	(
		"timeslay:time-blocks",
		crate::calendar::sources::ZenosyneSource::TimeBlocks.id(),
	),
	(
		"timeslay:habits",
		crate::calendar::sources::ZenosyneSource::Habits.id(),
	),
	("timeslay:sleep", crate::calendar::sleep::SOURCE_ID),
];

/// Moves each built-in source's settings (hidden, position and color) to its
/// new ID. Runs after sync enrollment, so other devices receive the change.
/// Idempotent.
pub(crate) fn rename_source_ids(db: &Connection) -> rusqlite::Result<()> {
	use crate::settings::mapping::SOURCES;
	let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
	for (old, new) in SOURCE_IDS {
		let (old, new) = (format!("{SOURCES}/{old}"), format!("{SOURCES}/{new}"));
		// Settings already made under the new ID win.
		tx.execute(
			"DELETE FROM settings WHERE key=?1 AND EXISTS (SELECT 1 FROM settings WHERE key=?2)",
			params![old, new],
		)?;
		tx.execute("UPDATE settings SET key=?2 WHERE key=?1", params![old, new])?;
	}
	tx.commit()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn renames_tables_and_drops_their_triggers() {
		let db = Connection::open_in_memory().unwrap();
		db.execute_batch(
			"CREATE TABLE documents(key TEXT PRIMARY KEY, value TEXT);
			 CREATE TABLE timeslay_sync_edits(id TEXT PRIMARY KEY, clock INTEGER);
			 CREATE INDEX timeslay_sync_edits_clock ON timeslay_sync_edits(clock);
			 CREATE TRIGGER timeslay_sync_insert AFTER INSERT ON documents
			 BEGIN INSERT INTO timeslay_sync_edits VALUES(NEW.key, 1); END;
			 INSERT INTO timeslay_sync_edits VALUES('kept', 7);
			 CREATE TABLE timeparagon_change_counters(name TEXT PRIMARY KEY, value INTEGER);
			 CREATE TRIGGER timeparagon_change_insert AFTER INSERT ON documents
			 BEGIN SELECT 1; END;
			 INSERT INTO timeparagon_change_counters VALUES('kept', 3);",
		)
		.unwrap();
		rename_schema(&db).unwrap();
		rename_schema(&db).unwrap();
		let names: Vec<String> = db
			.prepare("SELECT name FROM sqlite_master ORDER BY name")
			.unwrap()
			.query_map([], |row| row.get(0))
			.unwrap()
			.collect::<Result<_, _>>()
			.unwrap();
		assert!(
			names
				.iter()
				.all(|name| !name.starts_with("timeslay") && !name.starts_with("timeparagon")),
			"{names:?}"
		);
		assert!(names.contains(&"zenosyne_sync_edits".to_owned()));
		let clock: i64 = db
			.query_row(
				"SELECT clock FROM zenosyne_sync_edits WHERE id='kept'",
				[],
				|r| r.get(0),
			)
			.unwrap();
		assert_eq!(clock, 7);
		let counter: i64 = db
			.query_row(
				"SELECT value FROM zenosyne_change_counters WHERE name='kept'",
				[],
				|r| r.get(0),
			)
			.unwrap();
		assert_eq!(counter, 3);
	}

	#[test]
	fn moves_source_settings_to_the_new_ids() {
		let db = Connection::open_in_memory().unwrap();
		db.execute_batch(
			"CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
			 INSERT INTO settings VALUES('calendar.sources/timeslay:habits', '{\"hidden\":true,\"position\":2}');
			 INSERT INTO settings VALUES('calendar.sources/timeslay:sleep', '{\"hidden\":true,\"position\":3}');
			 INSERT INTO settings VALUES('calendar.sources/timeparagon:tasks', '{\"hidden\":true,\"position\":5}');
			 INSERT INTO settings VALUES('calendar.sources/zenosyne:sleep', '{\"hidden\":false,\"position\":4}');
			 INSERT INTO settings VALUES('calendar.sources/work', '{\"hidden\":false,\"position\":1}');",
		)
		.unwrap();
		rename_source_ids(&db).unwrap();
		let rows: Vec<(String, String)> = db
			.prepare("SELECT key, value FROM settings ORDER BY json_extract(value,'$.position')")
			.unwrap()
			.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
			.unwrap()
			.collect::<Result<_, _>>()
			.unwrap();
		assert_eq!(
			rows,
			[
				(
					"calendar.sources/work".to_owned(),
					r#"{"hidden":false,"position":1}"#.to_owned()
				),
				(
					"calendar.sources/zenosyne:habits".to_owned(),
					r#"{"hidden":true,"position":2}"#.to_owned()
				),
				(
					"calendar.sources/zenosyne:sleep".to_owned(),
					r#"{"hidden":false,"position":4}"#.to_owned()
				),
				(
					"calendar.sources/zenosyne:tasks".to_owned(),
					r#"{"hidden":true,"position":5}"#.to_owned()
				),
			]
		);
	}
}

//! Normalized storage for habits, work logs and brain dumps. JSON is only an
//! interchange format at the UI boundary; no collection is persisted as JSON.
//! `database_sync` watches these tables and shares their rows field by field.
mod codec;

pub(crate) use codec::encode;

use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::Value;
use std::{
	collections::{BTreeMap, BTreeSet},
	io,
	path::{Path, PathBuf},
	sync::{Mutex, OnceLock},
};

pub(crate) type Rows = BTreeMap<(usize, String), Vec<Value>>;
pub(crate) fn error(e: impl std::fmt::Display) -> io::Error {
	io::Error::other(e.to_string())
}
pub(crate) fn invalid(e: impl std::fmt::Display) -> io::Error {
	io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

pub(crate) struct Table {
	pub name: &'static str,
	pub columns: &'static [(&'static str, &'static str)],
	pub keys: usize,
	constraints: &'static str,
	pub document: &'static str,
}
macro_rules! table {
    ($name:literal, $doc:literal, $keys:literal, $constraints:literal, $($col:literal => $ty:literal),+ $(,)?) => {
        Table { name: $name, document: $doc, keys: $keys, constraints: $constraints, columns: &[$(($col,$ty)),+] }
    };
}
// Parents precede children. Deletions run in reverse order.
pub(crate) const TABLES: &[Table] = &[
	table!("habit_sections", "habits", 1, "", "id"=>"TEXT", "name"=>"TEXT NOT NULL", "collapsed"=>"BOOLEAN NOT NULL", "position"=>"INTEGER NOT NULL"),
	// Each frequency kind has exactly its own numbers, and a habit has all of a
	// measure's fields or none.
	table!("habits", "habits", 1, ", FOREIGN KEY(section_id) REFERENCES habit_sections(id) ON DELETE SET NULL DEFERRABLE INITIALLY DEFERRED,
        CHECK(CASE frequency_kind WHEN 'interval' THEN frequency_times IS NOT NULL AND frequency_days IS NOT NULL
            WHEN 'times_per_day' THEN frequency_times IS NOT NULL AND frequency_days IS NULL
            ELSE frequency_times IS NULL AND frequency_days IS NULL END),
        CHECK(CASE WHEN measure_present THEN measure_unit IS NOT NULL AND measure_days IS NOT NULL
            ELSE measure_unit IS NULL AND measure_target IS NULL AND measure_days IS NULL END)",
        "id"=>"TEXT", "name"=>"TEXT NOT NULL", "kind"=>"TEXT NOT NULL CHECK(kind IN ('yes','no'))", "created"=>"TEXT", "question"=>"TEXT NOT NULL", "notes"=>"TEXT NOT NULL", "color"=>"INTEGER NOT NULL",
        "frequency_kind"=>"TEXT NOT NULL CHECK(frequency_kind IN ('interval','times_per_day','weekdays'))", "frequency_times"=>"INTEGER", "frequency_days"=>"INTEGER",
        "archived"=>"BOOLEAN NOT NULL", "skip_days"=>"BOOLEAN NOT NULL", "question_marks"=>"BOOLEAN NOT NULL", "icons"=>"TEXT NOT NULL", "section_id"=>"TEXT",
        "measure_present"=>"BOOLEAN NOT NULL", "measure_unit"=>"TEXT", "measure_target"=>"REAL", "measure_days"=>"INTEGER", "area_id"=>"TEXT NOT NULL", "distraction"=>"BOOLEAN NOT NULL", "position"=>"INTEGER NOT NULL"),
	table!("habit_weekdays", "habits", 2, ", FOREIGN KEY(habit_id) REFERENCES habits(id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED", "habit_id"=>"TEXT", "weekday"=>"INTEGER CHECK(weekday BETWEEN 0 AND 6)"),
	// A count of repetitions belongs to a `reps` mark, and only to one.
	table!("habit_days", "habits", 2, ", FOREIGN KEY(habit_id) REFERENCES habits(id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
        CHECK((mark IS 'reps') = (repetitions IS NOT NULL))",
        "habit_id"=>"TEXT", "date"=>"TEXT", "mark"=>"TEXT CHECK(mark IN ('yes','no','skip','reps'))", "repetitions"=>"INTEGER", "resisted"=>"INTEGER", "value"=>"INTEGER", "has_log"=>"BOOLEAN NOT NULL"),
	// Keyed by a content-derived ID (see `codec::log_entry_id`), not by position,
	// so entries logged on two devices at once are both kept.
	table!("habit_entries", "habits", 3, ", FOREIGN KEY(habit_id,date) REFERENCES habit_days(habit_id,date) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED",
        "habit_id"=>"TEXT", "date"=>"TEXT", "id"=>"TEXT", "kind"=>"TEXT NOT NULL CHECK(kind IN ('happened','resisted'))", "position"=>"INTEGER NOT NULL", "at"=>"TEXT", "amount"=>"INTEGER", "note"=>"TEXT NOT NULL"),
	table!("habit_preferences", "habits", 1, "", "id"=>"INTEGER CHECK(id=1)", "sort"=>"TEXT NOT NULL", "reversed"=>"BOOLEAN NOT NULL", "hide_archived"=>"BOOLEAN NOT NULL", "hide_completed"=>"BOOLEAN NOT NULL", "score_bucket"=>"TEXT NOT NULL", "history_bucket"=>"TEXT NOT NULL"),
	table!("brain_dump_entries", "shared.brain_dump", 1, "", "date"=>"TEXT", "text"=>"TEXT NOT NULL", "position"=>"INTEGER NOT NULL"),
	// A session's task is its Zenosyne ID, with the event ID of the one
	// occurrence worked on when the task is a recurring dated one; or, for a
	// task that had no ID then, its Google identity instead. A block is its
	// Google identity. See `codec::task_columns`.
	table!("work_sessions", "shared.task_work", 1, ",
        CHECK((task_id IS NULL) = (task_calendar_id IS NOT NULL)),
        CHECK((task_calendar_id IS NULL) = (task_event_id IS NULL)),
        CHECK(occurrence_id IS NULL OR task_id IS NOT NULL),
        CHECK((block_calendar_id IS NULL) = (block_event_id IS NULL))",
        "id"=>"TEXT", "task_id"=>"INTEGER", "occurrence_id"=>"TEXT", "task_calendar_id"=>"TEXT", "task_event_id"=>"TEXT", "task_title"=>"TEXT NOT NULL",
        "block_calendar_id"=>"TEXT", "block_event_id"=>"TEXT", "started_at"=>"TEXT NOT NULL", "stopped_at"=>"TEXT", "position"=>"INTEGER NOT NULL"),
	table!("work_distractions", "shared.task_work", 1, "", "id"=>"TEXT", "block_calendar_id"=>"TEXT NOT NULL", "block_event_id"=>"TEXT NOT NULL", "minutes"=>"INTEGER NOT NULL CHECK(minutes>=0)", "recorded_at"=>"TEXT NOT NULL", "position"=>"INTEGER NOT NULL"),
];

impl Table {
	pub fn names(&self) -> String {
		self.columns
			.iter()
			.map(|c| c.0)
			.collect::<Vec<_>>()
			.join(",")
	}
	pub fn key_sql(&self, prefix: &str) -> String {
		format!(
			"json_array({})",
			self.columns[..self.keys]
				.iter()
				.map(|c| format!("{prefix}{}", c.0))
				.collect::<Vec<_>>()
				.join(",")
		)
	}
	pub fn create(&self) -> String {
		self.create_as(self.name)
	}
	/// The table is `STRICT`, so a value of the wrong type is refused rather
	/// than stored. `STRICT` has no `BOOLEAN`: such a column is an `INTEGER`
	/// holding 0 or 1, and decodes as a boolean by its listed type.
	fn create_as(&self, name: &str) -> String {
		let columns = self
			.columns
			.iter()
			.enumerate()
			.map(|(i, (column, ty))| {
				let key = if i < self.keys { " NOT NULL" } else { "" };
				if let Some(rest) = ty.strip_prefix("BOOLEAN") {
					format!("{column} INTEGER{rest}{key} CHECK({column} IN (0,1))")
				} else {
					format!("{column} {ty}{key}")
				}
			})
			.collect::<Vec<_>>()
			.join(",");
		let keys = self.columns[..self.keys]
			.iter()
			.map(|c| c.0)
			.collect::<Vec<_>>()
			.join(",");
		format!(
			"CREATE TABLE IF NOT EXISTS {name}({columns},PRIMARY KEY({keys}){}) STRICT",
			self.constraints
		)
	}
	pub fn upsert_sql(&self) -> String {
		let keys = self.columns[..self.keys]
			.iter()
			.map(|c| c.0)
			.collect::<Vec<_>>()
			.join(",");
		let updates = self.columns[self.keys..]
			.iter()
			.map(|c| format!("{}=excluded.{}", c.0, c.0))
			.collect::<Vec<_>>()
			.join(",");
		format!(
			"INSERT INTO {}({}) VALUES({}) ON CONFLICT({keys}) DO {}",
			self.name,
			self.names(),
			vec!["?"; self.columns.len()].join(","),
			if updates.is_empty() {
				"NOTHING".to_owned()
			} else {
				format!("UPDATE SET {updates}")
			}
		)
	}
	pub fn delete(&self, db: &Connection, key: &str) -> io::Result<()> {
		db.execute(
			&format!("DELETE FROM {} WHERE {}", self.name, self.where_key()),
			[key],
		)
		.map_err(error)?;
		Ok(())
	}
	pub fn where_key(&self) -> String {
		self.columns[..self.keys]
			.iter()
			.enumerate()
			.map(|(i, c)| format!("{}=json_extract(?1,'$[{i}]')", c.0))
			.collect::<Vec<_>>()
			.join(" AND ")
	}
	pub fn read_one(&self, db: &Connection, key: &str) -> io::Result<Option<Vec<Value>>> {
		let mut statement = db
			.prepare(&format!(
				"SELECT {} FROM {} WHERE {}",
				self.names(),
				self.name,
				self.where_key()
			))
			.map_err(error)?;
		let mut rows = statement.query([key]).map_err(error)?;
		rows.next()
			.map_err(error)?
			.map(|row| self.read_row(row))
			.transpose()
	}
	fn read_row(&self, row: &rusqlite::Row<'_>) -> io::Result<Vec<Value>> {
		self.columns
			.iter()
			.enumerate()
			.map(|(j, (_, ty))| {
				use rusqlite::types::ValueRef as S;
				Ok(match row.get_ref(j).map_err(error)? {
					S::Null => Value::Null,
					S::Integer(n) if ty.starts_with("BOOLEAN") => Value::Bool(n != 0),
					S::Integer(n) => n.into(),
					S::Real(n) => serde_json::json!(n),
					S::Text(s) => std::str::from_utf8(s).map_err(invalid)?.into(),
					S::Blob(_) => return Err(invalid("unexpected blob in relational data")),
				})
			})
			.collect()
	}
	pub fn upsert(&self, db: &Connection, row: &[Value]) -> io::Result<()> {
		let values = row.iter().map(sql_value).collect::<io::Result<Vec<_>>>()?;
		db.execute(&self.upsert_sql(), params_from_iter(values))
			.map_err(error)?;
		Ok(())
	}
}
pub(crate) fn sql_value(value: &Value) -> io::Result<rusqlite::types::Value> {
	use rusqlite::types::Value as S;
	Ok(match value {
		Value::Null => S::Null,
		Value::String(v) => S::Text(v.clone()),
		Value::Bool(v) => S::Integer(i64::from(*v)),
		Value::Number(v) => {
			if let Some(n) = v.as_i64() {
				S::Integer(n)
			} else {
				S::Real(v.as_f64().ok_or_else(|| invalid("number out of range"))?)
			}
		}
		_ => return Err(invalid("relational columns must be scalar")),
	})
}
pub(crate) fn insert(rows: &mut Rows, table: usize, values: Vec<Value>) -> io::Result<()> {
	let key = key_for(table, &values);
	if rows.insert((table, key.clone()), values).is_some() {
		return Err(invalid(format!(
			"duplicate {} key {key}",
			TABLES[table].name
		)));
	}
	Ok(())
}
pub(crate) fn key_for(table: usize, values: &[Value]) -> String {
	Value::Array(values[..TABLES[table].keys].to_vec()).to_string()
}

pub(crate) fn install(db: &Connection) -> io::Result<()> {
	db.execute_batch(
		"CREATE TABLE IF NOT EXISTS zenosyne_relational_legacy(key TEXT PRIMARY KEY,value TEXT NOT NULL);
		 CREATE TABLE IF NOT EXISTS zenosyne_relational_initialized(key TEXT PRIMARY KEY);",
	)
	.map_err(error)?;
	for table in TABLES {
		db.execute_batch(&table.create()).map_err(error)?;
		crate::local_changes::watch(
			db,
			table.name,
			if table.document == "habits" {
				"doc:habits"
			} else {
				"settings"
			},
		)
		.map_err(error)?;
	}
	db.execute_batch("CREATE INDEX IF NOT EXISTS habit_days_date ON habit_days(date,habit_id);
        CREATE INDEX IF NOT EXISTS habits_section ON habits(section_id);
        CREATE INDEX IF NOT EXISTS work_sessions_task ON work_sessions(task_id,started_at);
        CREATE INDEX IF NOT EXISTS work_sessions_block ON work_sessions(block_calendar_id,block_event_id,started_at);
        CREATE INDEX IF NOT EXISTS work_distractions_block ON work_distractions(block_calendar_id,block_event_id,recorded_at);").map_err(error)?;
	migrate_log_entries(db)?;
	for key in ["habits", "shared.brain_dump", "shared.task_work"] {
		let legacy: Option<String> = db
			.query_row("SELECT value FROM documents WHERE key=?1", [key], |r| {
				r.get(0)
			})
			.optional()
			.map_err(error)?;
		if let Some(text) = legacy {
			let value: Value = serde_json::from_str(&text).map_err(invalid)?;
			let rows = codec::encode(key, &value)?;
			if !initialized(db, key)? {
				for ((i, _), row) in rows {
					TABLES[i].upsert(db, &row)?;
				}
			}
			db.execute(
				"INSERT OR IGNORE INTO zenosyne_relational_legacy VALUES(?1,?2)",
				params![key, text],
			)
			.map_err(error)?;
			mark_initialized(db, key)?;
			db.execute("DELETE FROM documents WHERE key=?1", [key])
				.map_err(error)?;
		}
	}
	Ok(())
}
/// Schema 12: `habit_log_entries`, keyed by `(habit_id, date, kind, position)`,
/// becomes `habit_entries`, keyed by `(habit_id, date, id)`. Each entry keeps
/// whether it still has to be sent, under its new key. An unsent deletion
/// cannot be carried over (the deleted entry's content, which its new ID comes
/// from, is gone) and is dropped. Idempotent: does nothing once the old table
/// is gone.
fn migrate_log_entries(db: &Connection) -> io::Result<()> {
	const OLD: &str = "habit_log_entries";
	let exists: bool = db
		.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
			[OLD],
			|r| r.get(0),
		)
		.map_err(error)?;
	if !exists {
		return Ok(());
	}
	let table = TABLES
		.iter()
		.find(|t| t.name == "habit_entries")
		.expect("habit_entries is a relational table");
	let mut renamed = BTreeMap::<String, String>::new();
	let mut rows = Vec::new();
	{
		let mut query = db
			.prepare(&format!(
				"SELECT habit_id,date,kind,position,at,amount,note FROM {OLD} ORDER BY habit_id,date,kind,position"
			))
			.map_err(error)?;
		let mut result = query.query([]).map_err(error)?;
		let mut counts = BTreeMap::<(String, String), BTreeMap<String, usize>>::new();
		while let Some(row) = result.next().map_err(error)? {
			let habit: String = row.get(0).map_err(error)?;
			let date: String = row.get(1).map_err(error)?;
			let kind: String = row.get(2).map_err(error)?;
			let position: i64 = row.get(3).map_err(error)?;
			let at: Value = row.get::<_, Option<String>>(4).map_err(error)?.into();
			let amount: Value = row.get::<_, Option<i64>>(5).map_err(error)?.into();
			let note: String = row.get(6).map_err(error)?;
			let id = codec::log_entry_id(
				&kind,
				&at,
				&amount,
				&note,
				counts.entry((habit.clone(), date.clone())).or_default(),
			);
			let old_key = serde_json::json!([habit, date, kind, position]).to_string();
			renamed.insert(old_key, serde_json::json!([habit, date, id]).to_string());
			rows.push(vec![
				habit.into(),
				date.into(),
				id.into(),
				kind.into(),
				position.into(),
				at,
				amount,
				note.into(),
			]);
		}
	}
	for row in &rows {
		table.upsert(db, row)?;
	}
	// The copies are not edits: what of them was still to be sent moves along.
	if has_table(db, STATE)? {
		let unsent = db
			.prepare(
				"SELECT row_key FROM zenosyne_relational_state WHERE table_name=?1 AND deleted=0 AND dirty=1",
			)
			.and_then(|mut q| {
				q.query_map([OLD], |r| r.get::<_, String>(0))?
					.collect::<rusqlite::Result<Vec<_>>>()
			})
			.map_err(error)?;
		for key in unsent.iter().filter_map(|key| renamed.get(key)) {
			crate::database_sync::legacy::note_row(db, table.name, key, false)?;
		}
	}
	// Also drops its triggers.
	db.execute_batch(&format!("DROP TABLE {OLD};"))
		.map_err(error)
}

/// Schema 18: work started on a Google Task before the task had its
/// Zenosyne ID was kept under the task's Google identity (see
/// `timeblocking::task_key`), which changes when the task moves. Each such
/// session whose identity is an alias of a task moves to that task's ID,
/// where the task's later work is. The moved session is a new row, with the
/// ID a session from before sessions had one would have under the task's ID
/// (see [`codec::session_id`]), so devices that move the same session agree on
/// it. A session another device already moved, and sent here, is kept, and the
/// copy under the Google identity goes. A session whose identity is no task's
/// alias keeps it. Runs after [`move_work_tables`]. Idempotent.
pub(crate) fn rekey_work_sessions(db: &Connection) -> io::Result<()> {
	const TABLE: &str = "work_sessions";
	let note = |db, table, id: &str, deleted| {
		let key = serde_json::json!([id]).to_string();
		crate::database_sync::legacy::note_row(db, table, &key, deleted)
	};
	let sessions = db
		.prepare(
			"SELECT s.id,a.task_id,s.started_at FROM work_sessions s
             JOIN task_aliases a ON a.calendar_id=s.task_calendar_id AND a.event_id=s.task_event_id
             WHERE s.task_id IS NULL",
		)
		.and_then(|mut q| {
			q.query_map([], |r| {
				Ok((
					r.get::<_, String>(0)?,
					r.get::<_, i64>(1)?,
					r.get::<_, String>(2)?,
				))
			})?
			.collect::<rusqlite::Result<Vec<_>>>()
		})
		.map_err(error)?;
	for (old, task, started_at) in sessions {
		let new = codec::session_id(&task.to_string(), &Value::String(started_at), 0);
		let moved: bool = db
			.query_row(
				"SELECT EXISTS(SELECT 1 FROM work_sessions WHERE id=?1)",
				[&new],
				|r| r.get(0),
			)
			.map_err(error)?;
		if moved {
			db.execute("DELETE FROM work_sessions WHERE id=?1", [&old])
				.map_err(error)?;
			note(db, TABLE, &old, true)?;
			continue;
		}
		db.execute(
			"UPDATE work_sessions SET id=?2,task_id=?3,task_calendar_id=NULL,task_event_id=NULL WHERE id=?1",
			params![old, new, task],
		)
		.map_err(error)?;
		note(db, TABLE, &old, true)?;
		note(db, TABLE, &new, false)?;
	}
	Ok(())
}

/// Schema 19: `task_work_sessions` and `task_work_distractions` kept a task
/// or block as one string (`timeblocking::task_key`, `block_key`). Their rows
/// move to `work_sessions` and `work_distractions`, which keep its parts in
/// columns of their own ([`codec::session_row`]). Each row keeps its ID and
/// whether it is still to be sent. A row whose task or block fits no shape
/// fails the upgrade, leaving the file as it was. Idempotent: does nothing once
/// the old tables are gone.
pub(crate) fn move_work_tables(db: &Connection) -> io::Result<()> {
	let exists = |name: &str| has_table(db, name);
	let moves: [(&str, &str, &str); 2] = [
		(
			"task_work_sessions",
			"work_sessions",
			"SELECT id,task_key,task_title,block_key,started_at,stopped_at,position FROM task_work_sessions",
		),
		(
			"task_work_distractions",
			"work_distractions",
			"SELECT id,block_key,minutes,recorded_at,position FROM task_work_distractions",
		),
	];
	let mut rows = Vec::new();
	let mut found = false;
	for (old, new, query) in moves {
		if !exists(old)? {
			continue;
		}
		found = true;
		let table = TABLES
			.iter()
			.find(|t| t.name == new)
			.expect("the work tables are relational tables");
		let mut statement = db.prepare(query).map_err(error)?;
		let mut result = statement.query([]).map_err(error)?;
		while let Some(r) = result.next().map_err(error)? {
			let id: String = r.get(0).map_err(error)?;
			let row = if new == "work_sessions" {
				codec::session_row(
					&id,
					&r.get::<_, String>(1).map_err(error)?,
					&r.get::<_, String>(2).map_err(error)?,
					r.get::<_, Option<String>>(3).map_err(error)?.as_deref(),
					r.get::<_, String>(4).map_err(error)?.into(),
					r.get::<_, Option<String>>(5).map_err(error)?.into(),
					r.get::<_, i64>(6).map_err(error)?,
				)
			} else {
				codec::distraction_row(
					&id,
					&r.get::<_, String>(1).map_err(error)?,
					r.get::<_, i64>(2).map_err(error)?.into(),
					r.get::<_, String>(3).map_err(error)?.into(),
					r.get::<_, i64>(4).map_err(error)?,
				)
			}
			.map_err(|e| invalid(format!("{old} row {id}: {e}")))?;
			rows.push((table, row));
		}
	}
	if !found {
		return Ok(());
	}
	for (table, row) in &rows {
		table.upsert(db, row)?;
	}
	for (old, new, _) in moves {
		if !exists(old)? {
			continue;
		}
		if has_table(db, STATE)? {
			db.execute(
				"UPDATE OR REPLACE zenosyne_relational_state SET table_name=?2 WHERE table_name=?1",
				[old, new],
			)
			.map_err(error)?;
		}
		// Also drops its triggers and indexes.
		db.execute_batch(&format!("DROP TABLE {old};"))
			.map_err(error)?;
	}
	Ok(())
}

/// Schema 15: rebuilds each table of [`TABLES`] made before it was `STRICT` and
/// had its `CHECK`s, the way SQLite documents changing a table's definition:
/// with foreign keys off, so rebuilding a parent leaves its children alone, and
/// checked before committing. Indexes and change counters go with the old
/// tables, and [`install`] puts them back. Must run outside a transaction,
/// since the foreign key pragma cannot change inside one. A row that does not
/// fit fails the whole rebuild, leaving every table as it was, and the error is
/// returned.
///
/// Schema 20 rebuilds the same way a table with a column that has since become
/// `NOT NULL`: `habits.area_id`, now that every habit is in a life area. Those
/// without one are marked unassigned first, as every device does.
pub(crate) fn make_strict(db: &Connection) -> io::Result<()> {
	let loose = |db: &Connection| -> io::Result<Vec<&'static Table>> {
		let mut loose = Vec::new();
		for table in TABLES {
			let strict: Option<bool> = db
				.query_row(
					"SELECT strict FROM pragma_table_list WHERE schema='main' AND name=?1",
					[table.name],
					|r| r.get(0),
				)
				.optional()
				.map_err(error)?;
			if strict == Some(false) || nullable(db, table)? {
				loose.push(table);
			}
		}
		Ok(loose)
	};
	if loose(db)?.is_empty() {
		return Ok(());
	}
	db.execute_batch("PRAGMA foreign_keys=OFF").map_err(error)?;
	let result = (|| {
		let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
			.map_err(error)?;
		// Another process may have done it while this one waited.
		let loose = loose(&tx)?;
		if loose.iter().any(|table| table.name == "habits") {
			tx.execute(
				"UPDATE habits SET area_id=?1 WHERE area_id IS NULL",
				[crate::config::OTHER_AREA.to_string()],
			)
			.map_err(error)?;
		}
		for table in loose {
			let names = table.names();
			tx.execute_batch(&format!(
				"{}; INSERT INTO zenosyne_strict_new({names}) SELECT {names} FROM {table};
                 DROP TABLE {table}; ALTER TABLE zenosyne_strict_new RENAME TO {table};",
				table.create_as("zenosyne_strict_new"),
				table = table.name,
			))
			.map_err(error)?;
		}
		let broken = tx
			.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
			.optional()
			.map_err(error)?
			.is_some();
		if broken {
			return Err(invalid("a relational row refers to a missing parent"));
		}
		install(&tx)?;
		tx.commit().map_err(error)
	})();
	db.execute_batch("PRAGMA foreign_keys=ON").map_err(error)?;
	result
}

/// Whether an existing `table` lets a column be null that [`TABLES`] says
/// cannot be.
fn nullable(db: &Connection, table: &Table) -> io::Result<bool> {
	for (i, (column, ty)) in table.columns.iter().enumerate() {
		let not_null = i < table.keys || ty.contains("NOT NULL");
		let existing: Option<bool> = db
			.query_row(
				&format!(
					"SELECT \"notnull\" FROM pragma_table_info('{}') WHERE name=?1",
					table.name
				),
				[column],
				|r| r.get(0),
			)
			.optional()
			.map_err(error)?;
		if not_null && existing == Some(false) {
			return Ok(true);
		}
	}
	Ok(false)
}

/// Where the row-by-row sync of older builds kept what it had to send.
const STATE: &str = "zenosyne_relational_state";

fn has_table(db: &Connection, name: &str) -> io::Result<bool> {
	db.query_row(
		"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
		[name],
		|r| r.get(0),
	)
	.map_err(error)
}

/// Fails unless everything stored for `key` can be read back, as the apps do.
pub(crate) fn check(db: &Connection, key: &str) -> io::Result<()> {
	codec::decode(key, &all(db, Some(key))?).map(|_| ())
}

pub(crate) fn initialized(db: &Connection, key: &str) -> io::Result<bool> {
	db.query_row(
		"SELECT EXISTS(SELECT 1 FROM zenosyne_relational_initialized WHERE key=?1)",
		[key],
		|r| r.get(0),
	)
	.map_err(error)
}
pub(crate) fn mark_initialized(db: &Connection, key: &str) -> io::Result<()> {
	db.execute(
		"INSERT OR IGNORE INTO zenosyne_relational_initialized VALUES(?1)",
		[key],
	)
	.map_err(error)?;
	Ok(())
}
pub(crate) fn all(db: &Connection, document: Option<&str>) -> io::Result<Rows> {
	let mut result = Rows::new();
	for (i, table) in TABLES
		.iter()
		.enumerate()
		.filter(|(_, t)| document.is_none_or(|d| t.document == d))
	{
		let mut query = db
			.prepare(&format!("SELECT {} FROM {}", table.names(), table.name))
			.map_err(error)?;
		let mut rows = query.query([]).map_err(error)?;
		while let Some(row) = rows.next().map_err(error)? {
			insert(&mut result, i, table.read_row(row)?)?;
		}
	}
	Ok(result)
}

// Config's existing API saves snapshots. Compare rows against the last read
// view so an unseen row from sync is never mistaken for a local deletion.
type Seen = BTreeMap<(PathBuf, String), Rows>;
static SEEN: OnceLock<Mutex<Seen>> = OnceLock::new();
pub(crate) fn remember(path: &Path, key: &str, rows: Rows) -> io::Result<()> {
	SEEN.get_or_init(Default::default)
		.lock()
		.map_err(error)?
		.insert((path.to_owned(), key.to_owned()), rows);
	Ok(())
}
pub(crate) fn read(db: &Connection, path: &Path, key: &str) -> io::Result<Option<Value>> {
	let rows = all(db, Some(key))?;
	if rows.is_empty() && !initialized(db, key)? {
		remember(path, key, rows)?;
		return Ok(None);
	}
	let value = codec::decode(key, &rows)?;
	remember(path, key, rows)?;
	Ok(Some(value))
}
pub(crate) fn save(db: &Connection, path: &Path, key: &str, value: &Value) -> io::Result<Rows> {
	let desired = codec::encode(key, value)?;
	let baseline = SEEN
		.get_or_init(Default::default)
		.lock()
		.map_err(error)?
		.get(&(path.to_owned(), key.to_owned()))
		.cloned();
	let baseline = match baseline {
		Some(rows) => rows,
		None => all(db, Some(key))?,
	};
	write_diff(db, &baseline, &desired)?;
	mark_initialized(db, key)?;
	Ok(desired)
}
pub(crate) fn save_from(
	db: &Connection,
	key: &str,
	before: &Value,
	after: &Value,
) -> io::Result<()> {
	write_diff(
		db,
		&codec::encode(key, before)?,
		&codec::encode(key, after)?,
	)?;
	mark_initialized(db, key)
}
/// Stores what changed between `baseline`, the view a save was made from, and
/// `desired`. What the view did not touch stays as it is stored now, down to
/// the other fields of a row that did change: sync may have brought them in
/// the meantime.
pub(crate) fn write_diff(db: &Connection, baseline: &Rows, desired: &Rows) -> io::Result<()> {
	if baseline == desired {
		return Ok(());
	}
	let document = desired
		.keys()
		.chain(baseline.keys())
		.next()
		.map(|(i, _)| TABLES[*i].document);
	let current = all(db, document)?;
	let (mut baseline, mut desired) = (baseline.clone(), desired.clone());
	for (table, column) in POSITIONS {
		settle_positions(table, column, &mut baseline, &mut desired, &current);
	}
	for ((i, key), row) in &desired {
		let id = (*i, key.clone());
		if baseline.get(&id) == Some(row) || current.get(&id) == Some(row) {
			continue;
		}
		if *i <= 1 && baseline.contains_key(&id) && !current.contains_key(&id) {
			continue;
		}
		// A stale day/log save cannot resurrect a habit deleted elsewhere.
		if (2..=4).contains(i) {
			let parent = serde_json::json!([row[0]]).to_string();
			if !desired.contains_key(&(1, parent.clone()))
				|| (baseline.contains_key(&(1, parent.clone()))
					&& !current.contains_key(&(1, parent)))
			{
				continue;
			}
		}
		let mut row = match (baseline.get(&id), current.get(&id)) {
			(Some(before), Some(now)) => {
				crate::database_sync::tables::rebase_row(*i, before, now, row)
			}
			_ => row.clone(),
		};
		if *i == 1 && !row[14].is_null() {
			let exists: bool = db
				.query_row(
					"SELECT EXISTS(SELECT 1 FROM habit_sections WHERE id=?1)",
					[row[14]
						.as_str()
						.ok_or_else(|| invalid("invalid section id"))?],
					|r| r.get(0),
				)
				.map_err(error)?;
			if !exists {
				row[14] = Value::Null;
			}
		}
		TABLES[*i].upsert(db, &row)?;
	}
	for ((i, key), _) in baseline.iter().rev() {
		if !desired.contains_key(&(*i, key.clone())) {
			TABLES[*i].delete(db, key)?;
		}
	}
	Ok(())
}

/// The tables whose rows are kept in an order of the user's, and the column
/// that says where each goes.
const POSITIONS: [(usize, usize); 5] = [(0, 3), (1, 21), (6, 2), (7, 10), (8, 5)];

/// The room left between two rows, so another can go there later.
const GAP: i64 = 1024;

/// Replaces the positions in `desired`, which only count the rows of a view,
/// by the stored ones, changing as few of those as the new order allows.
///
/// Were every row numbered again, moving one habit would be an edit to all of
/// those after it. `baseline` gets the stored positions too, so that only rows
/// that moved differ in them.
fn settle_positions(
	table: usize,
	column: usize,
	baseline: &mut Rows,
	desired: &mut Rows,
	current: &Rows,
) {
	let in_order = |rows: &Rows| -> Vec<String> {
		let mut keys: Vec<(i64, &String)> = rows
			.range((table, String::new())..(table + 1, String::new()))
			.map(|((_, key), row)| (row[column].as_i64().unwrap_or(0), key))
			.collect();
		keys.sort();
		keys.into_iter().map(|(_, key)| key.clone()).collect()
	};
	let stored = |key: &String| {
		current
			.get(&(table, key.clone()))
			.and_then(|row| row[column].as_i64())
	};
	let order = in_order(desired);
	let before: BTreeMap<String, usize> = in_order(baseline)
		.into_iter()
		.enumerate()
		.map(|(rank, key)| (key, rank))
		.collect();
	let ranked: Vec<(&String, usize)> = order
		.iter()
		.filter_map(|key| Some((key, *before.get(key)?)))
		.collect();
	let ranks: Vec<usize> = ranked.iter().map(|(_, rank)| *rank).collect();
	let kept: BTreeMap<&String, i64> = longest_rising(&ranks)
		.into_iter()
		.filter_map(|index| Some((ranked[index].0, stored(ranked[index].0)?)))
		.collect();

	let last = current
		.range((table, String::new())..(table + 1, String::new()))
		.filter_map(|(_, row)| row[column].as_i64())
		.max();
	let mut positions = Vec::<i64>::with_capacity(order.len());
	let mut crowded = false;
	let mut index = 0;
	while index < order.len() {
		if let Some(position) = kept.get(&order[index]) {
			positions.push(*position);
			index += 1;
			continue;
		}
		let run = order[index..]
			.iter()
			.take_while(|key| !kept.contains_key(key))
			.count();
		let previous = positions.last().copied();
		let next = order.get(index + run).map(|key| kept[key]);
		let count = run as i64;
		match (previous, next) {
			// At the end, after rows this view has not seen as well.
			(previous, None) => {
				let from = previous.max(last).map_or(0, |position| position + GAP);
				positions.extend((0..count).map(|n| from + n * GAP));
			}
			(None, Some(next)) => positions.extend((0..count).map(|n| next - (count - n) * GAP)),
			(Some(previous), Some(next)) => {
				crowded |= next - previous <= count;
				positions
					.extend((1..=count).map(|n| previous + (next - previous) * n / (count + 1)));
			}
		}
		index += run;
	}
	if crowded {
		positions = (0..order.len() as i64).map(|n| n * GAP).collect();
	}
	for (key, position) in order.iter().zip(positions) {
		if let Some(row) = desired.get_mut(&(table, key.clone())) {
			row[column] = position.into();
		}
	}
	for ((_, key), row) in baseline.range_mut((table, String::new())..(table + 1, String::new())) {
		if let Some(position) = stored(key) {
			row[column] = position.into();
		}
	}
}

/// The indexes of a longest run of rising values, not necessarily adjacent.
fn longest_rising(values: &[usize]) -> BTreeSet<usize> {
	// `ends[n]` is where the lowest-ending run of n + 1 values ends.
	let mut ends = Vec::<usize>::new();
	let mut previous = vec![None; values.len()];
	for (index, value) in values.iter().enumerate() {
		let length = ends.partition_point(|end| values[*end] < *value);
		previous[index] = length.checked_sub(1).map(|shorter| ends[shorter]);
		if length == ends.len() {
			ends.push(index);
		} else {
			ends[length] = index;
		}
	}
	let mut result = BTreeSet::new();
	let mut at = ends.last().copied();
	while let Some(index) = at {
		result.insert(index);
		at = previous[index];
	}
	result
}
pub(crate) fn handles(key: &str) -> bool {
	matches!(key, "habits" | "shared.brain_dump" | "shared.task_work")
}
pub(crate) fn remember_value(path: &Path, key: &str, value: &Value) -> io::Result<()> {
	remember(path, key, codec::encode(key, value)?)
}

#[cfg(test)]
mod tests;

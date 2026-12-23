//! What is shared between devices, and how each kind of row is read, written
//! and watched.
//!
//! Data is stored in three ways: whole JSON documents, tables with JSON
//! columns (`settings::schema`), and typed rows (`relational`). Here they all
//! look alike: a named table of rows, each with a key and [`Fields`].
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};
use std::io;

use super::cells;
use super::tree::{self, Node, Nodes, Part, Path};
use crate::relational::{self, TABLES};
use crate::settings::schema;

/// The rows of `documents` that devices share. The rest of that table is
/// left over from older builds.
pub(crate) const DOCUMENTS: [&str; 4] = [
	"alarms",
	"shared.notepad",
	"shared.projects",
	"shared.routines",
];

/// A row without its key: the values that merge on their own, by name.
pub(crate) type Fields = Map<String, Value>;

/// The indexes in [`TABLES`] of the tables named in this module.
const SECTIONS: usize = 0;
const HABITS: usize = 1;
const WEEKDAYS: usize = 2;
const DAYS: usize = 3;
const ENTRIES: usize = 4;
const BRAIN_DUMPS: usize = 6;

/// Columns that only make sense together, as one field: `(table, field,
/// columns)`. The tables' `CHECK`s tie them, so taking one from each of two
/// devices could make a row that cannot be stored.
const GROUPS: [(usize, &str, &[&str]); 6] = [
	// Followed by the days of a weekly frequency, which have their own table.
	(
		HABITS,
		"frequency",
		&["frequency_kind", "frequency_times", "frequency_days"],
	),
	(
		HABITS,
		"measure",
		&[
			"measure_present",
			"measure_unit",
			"measure_target",
			"measure_days",
		],
	),
	(DAYS, "mark", &["mark", "repetitions"]),
	(
		7,
		"task",
		&[
			"task_id",
			"occurrence_id",
			"task_calendar_id",
			"task_event_id",
		],
	),
	(7, "block", &["block_calendar_id", "block_event_id"]),
	(8, "block", &["block_calendar_id", "block_event_id"]),
];

fn group_of(
	table: usize,
	column: &str,
) -> Option<&'static (usize, &'static str, &'static [&'static str])> {
	GROUPS
		.iter()
		.find(|(t, _, columns)| *t == table && columns.contains(&column))
}

/// A kind of row devices share.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Synced {
	Documents,
	Json(&'static schema::Table),
	/// An index into [`TABLES`].
	Rows(usize),
}

fn other(error: impl std::fmt::Display) -> io::Error {
	io::Error::other(error.to_string())
}

fn parse_key(key: &str) -> io::Result<Vec<Value>> {
	serde_json::from_str(key).map_err(relational::invalid)
}

/// The one way a row key is written, however SQLite or a peer spelled it.
pub(crate) fn canonical_key(key: &str) -> Option<String> {
	match serde_json::from_str(key).ok()? {
		Value::Array(key) if !key.is_empty() => Some(Value::Array(key).to_string()),
		_ => None,
	}
}

/// Null and false are what a missing field means, so they are left out.
fn blank(value: &Value) -> bool {
	matches!(value, Value::Null | Value::Bool(false))
}

/// What a column holds when no device has said. Only a row that arrived in
/// part, from a build that did not have the column, needs one.
fn default_value(column: &str, ty: &str) -> Value {
	if column == "area_id" {
		crate::config::OTHER_AREA.to_string().into()
	} else if ty.starts_with("BOOLEAN") {
		false.into()
	} else if !ty.contains("NOT NULL") {
		Value::Null
	} else if ty.starts_with("TEXT") {
		"".into()
	} else {
		0.into()
	}
}

impl Synced {
	/// Everything shared, parents before the rows that refer to them.
	pub(crate) fn all() -> impl Iterator<Item = Self> {
		(0..TABLES.len())
			.filter(|table| *table != WEEKDAYS)
			.map(Self::Rows)
			.chain(schema::synced().map(Self::Json))
			.chain([Self::Documents])
	}

	/// The table called `name`, unless this build does not have it.
	pub(crate) fn find(name: &str) -> Option<Self> {
		Self::all().find(|table| table.name() == name)
	}

	pub(crate) fn name(self) -> &'static str {
		match self {
			Self::Documents => "documents",
			Self::Json(table) => table.name,
			Self::Rows(table) => TABLES[table].name,
		}
	}

	/// Whether this build keeps the row `key`: any row, except of documents.
	pub(crate) fn has(self, key: &str) -> bool {
		!matches!(self, Self::Documents)
			|| parse_key(key).is_ok_and(
				|key| matches!(key.as_slice(), [Value::String(name)] if DOCUMENTS.contains(&name.as_str())),
			)
	}

	/// What a row is called in the sync log, as in "3 habit edits".
	pub(crate) fn noun(self, key: &str) -> &'static str {
		match self {
			Self::Json(table) => table.noun,
			Self::Rows(table) => match TABLES[table].document {
				"habits" => "habit",
				"shared.brain_dump" => "brain dump",
				_ => "task work",
			},
			Self::Documents => match key {
				r#"["alarms"]"# => "alarm",
				r#"["shared.notepad"]"# => "notepad",
				r#"["shared.projects"]"# => "project",
				r#"["shared.routines"]"# => "routine",
				_ => "data",
			},
		}
	}

	/// Where a row holds free text that is worth keeping both versions of
	/// when two devices write it at once.
	pub(crate) fn text(self, key: &str) -> Option<Path> {
		let path: &[&str] = match self {
			Self::Documents if key == r#"["shared.notepad"]"# => &["value", "text"],
			Self::Rows(BRAIN_DUMPS) => &["text"],
			_ => return None,
		};
		Some(
			path.iter()
				.map(|name| Part::Field((*name).to_owned()))
				.collect(),
		)
	}

	/// Whether this build has the field a path starts with. One it lacks
	/// came from a newer build, and missing here does not mean removed.
	pub(crate) fn has_field(self, path: &Path) -> bool {
		let Some(Part::Field(name)) = path.first() else {
			return false;
		};
		match self {
			Self::Documents => name == "value",
			Self::Json(table) => {
				table.columns.iter().any(|column| column.name == name)
					&& !table.key.contains(&name.as_str())
			}
			Self::Rows(table) => TABLES[table].columns[TABLES[table].keys..].iter().any(
				|(column, _)| match group_of(table, column) {
					Some((_, group, _)) => group == name,
					None => column == name,
				},
			),
		}
	}

	/// The keys of every shared row stored here.
	pub(crate) fn keys(self, db: &Connection) -> io::Result<Vec<String>> {
		let sql = match self {
			Self::Documents => format!(
				"SELECT json_array(key) FROM documents WHERE key IN ({})",
				documents_sql()
			),
			Self::Json(table) => format!("SELECT {} FROM {}", table.key_sql(""), table.name),
			Self::Rows(table) => format!(
				"SELECT {} FROM {}",
				TABLES[table].key_sql(""),
				TABLES[table].name
			),
		};
		let mut query = db.prepare(&sql).map_err(other)?;
		query
			.query_map([], |row| row.get::<_, String>(0))
			.map_err(other)?
			.map(|key| canonical_key(&key.map_err(other)?).ok_or_else(|| other("a row has no key")))
			.collect()
	}

	/// The row `key` as it is stored here. Contents that cannot be read are
	/// an error, never an absent row.
	pub(crate) fn read(self, db: &Connection, key: &str) -> io::Result<Option<Fields>> {
		match self {
			Self::Documents => {
				let text: Option<String> = db
					.query_row(
						"SELECT value FROM documents WHERE key=json_extract(?1,'$[0]')",
						[key],
						|row| row.get(0),
					)
					.optional()
					.map_err(other)?;
				text.map(|text| {
					let mut fields = Fields::new();
					fields.insert(
						"value".to_owned(),
						serde_json::from_str(&text).map_err(relational::invalid)?,
					);
					Ok(fields)
				})
				.transpose()
			}
			Self::Json(table) => {
				let Some(text) = table.row(db, &parse_key(key)?).map_err(other)? else {
					return Ok(None);
				};
				let mut fields: Fields =
					serde_json::from_str(&text).map_err(relational::invalid)?;
				fields.retain(|name, _| !table.key.contains(&name.as_str()));
				Ok(Some(fields))
			}
			Self::Rows(table) => {
				let Some(row) = TABLES[table].read_one(db, key)? else {
					return Ok(None);
				};
				let weekdays = if table == HABITS {
					weekdays(db, key)?
				} else {
					Vec::new()
				};
				Ok(Some(row_fields(table, &row, weekdays)))
			}
		}
	}

	/// Stores the row `key`, unless it already is what is wanted. Returns
	/// whether anything changed.
	pub(crate) fn write(self, db: &Connection, key: &str, fields: &Fields) -> io::Result<bool> {
		match self {
			Self::Documents => {
				if self.read(db, key).ok().flatten().as_ref() == Some(fields) {
					return Ok(false);
				}
				let value = fields
					.get("value")
					.ok_or_else(|| relational::invalid("a document without contents"))?;
				db.execute(
					"INSERT INTO documents(key,value) VALUES(json_extract(?1,'$[0]'),?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
					params![key, value.to_string()],
				)
				.map_err(other)?;
			}
			Self::Json(table) => {
				let current = self.read(db, key).ok().flatten();
				let mut row: Fields = table
					.columns
					.iter()
					.filter_map(|column| {
						Some((column.name.to_owned(), fields.get(column.name)?.clone()))
					})
					.collect();
				if current.is_some_and(|current| {
					row.iter()
						.all(|(name, value)| current.get(name) == Some(value))
				}) {
					return Ok(false);
				}
				for (column, value) in table.key.iter().zip(parse_key(key)?) {
					row.insert((*column).to_owned(), value);
				}
				table.upsert(db, &row).map_err(other)?;
			}
			Self::Rows(table) => {
				let (row, days) = row_values(table, key, fields)?;
				let mut row = row;
				if !has_parent(db, table, &row)? {
					return self.delete(db, key);
				}
				let section = TABLES[HABITS]
					.columns
					.iter()
					.position(|(c, _)| *c == "section_id");
				if table == HABITS
					&& let Some(section) = section
					&& !row[section].is_null()
					&& !exists(db, SECTIONS, &row[section..=section])?
				{
					row[section] = Value::Null;
				}
				if self.read(db, key)?.as_ref() == Some(&row_fields(table, &row, days.clone())) {
					return Ok(false);
				}
				TABLES[table].upsert(db, &row)?;
				if table == HABITS && weekdays(db, key)? != days {
					db.execute(
						"DELETE FROM habit_weekdays WHERE habit_id=json_extract(?1,'$[0]')",
						[key],
					)
					.map_err(other)?;
					for day in days {
						TABLES[WEEKDAYS].upsert(db, &[row[0].clone(), day])?;
					}
				}
			}
		}
		Ok(true)
	}

	/// Removes the row `key`. Returns whether it was there.
	pub(crate) fn delete(self, db: &Connection, key: &str) -> io::Result<bool> {
		let table = match self {
			Self::Documents => {
				let deleted = db
					.execute(
						"DELETE FROM documents WHERE key=json_extract(?1,'$[0]')",
						[key],
					)
					.map_err(other)?;
				return Ok(deleted > 0);
			}
			Self::Json(table) => {
				table.delete(db, &parse_key(key)?).map_err(other)?;
				return Ok(db.changes() > 0);
			}
			Self::Rows(table) => table,
		};
		let there = TABLES[table].read_one(db, key)?.is_some();
		if there {
			TABLES[table].delete(db, key)?;
		}
		Ok(there)
	}

	/// A row's fields as the pieces that merge.
	pub(crate) fn pieces(self, fields: &Fields) -> Nodes {
		let mut nodes = Nodes::new();
		for (name, value) in fields {
			let path = vec![Part::Field(name.clone())];
			match (self, value) {
				(Self::Rows(_), Value::Array(_) | Value::Object(_)) => {
					nodes.insert(path, Node::Whole(value.clone()));
				}
				_ => tree::flatten(value, path, &mut nodes),
			}
		}
		nodes
	}

	/// The fields that `nodes` make up.
	pub(crate) fn assemble(nodes: &Nodes) -> Fields {
		nodes
			.keys()
			.filter_map(|path| match path.as_slice() {
				[Part::Field(name)] => Some((name.clone(), tree::expand(path, nodes)?)),
				_ => None,
			})
			.collect()
	}

	/// The rows that refer to the row `key`, by their cells. They are kept
	/// back while it is missing, in whole or in part, and show once it is
	/// there: a mark another device made on a habit since deleted, say, if the
	/// deletion is taken back.
	pub(crate) fn dependents(
		self,
		db: &Connection,
		key: &str,
	) -> io::Result<Vec<(String, String)>> {
		let mut rows = Vec::new();
		let mut find = |table: usize, condition: &str, value: &str| {
			let name = TABLES[table].name;
			db.prepare_cached(&format!(
				"SELECT DISTINCT row_key FROM zenosyne_sync_cells WHERE table_name=?1 AND {condition}"
			))
			.and_then(|mut query| {
				for row in query.query_map([name, value], |row| row.get(0))? {
					rows.push((name.to_owned(), row?));
				}
				Ok(())
			})
			.map_err(other)
		};
		// A key that starts with the parent's sorts right after it.
		const UNDER: &str = "row_key>=?2 AND row_key<?2||char(1114111)";
		let under = format!("{},", key.trim_end_matches(']'));
		match self {
			Self::Rows(SECTIONS) => {
				let id = parse_key(key)?.swap_remove(0).to_string();
				find(HABITS, "field='[\"section_id\"]' AND value=?2", &id)?;
			}
			Self::Rows(HABITS) => {
				find(DAYS, UNDER, &under)?;
				find(ENTRIES, UNDER, &under)?;
			}
			Self::Rows(DAYS) => find(ENTRIES, UNDER, &under)?,
			_ => {}
		}
		Ok(rows)
	}

	/// The relational view this row is part of, which must stay readable.
	pub(crate) fn view(self) -> Option<&'static str> {
		match self {
			Self::Rows(table) => Some(TABLES[table].document),
			_ => None,
		}
	}

	/// The triggers that note which rows an app changed, by name.
	fn triggers(self) -> Vec<(String, String)> {
		match self {
			Self::Documents => {
				let shared = documents_sql();
				watch(
					"documents",
					"documents",
					|prefix| format!("json_array({prefix}key)"),
					&["key", "value"],
					&[],
					|prefix| format!(" AND {prefix}key IN ({shared})"),
				)
			}
			Self::Json(table) => {
				let columns: Vec<&str> = table.columns.iter().map(|column| column.name).collect();
				let json: Vec<&str> = table
					.columns
					.iter()
					.filter(|column| column.kind == schema::Kind::Json)
					.map(|column| column.name)
					.collect();
				watch(
					table.name,
					table.name,
					|prefix| table.key_sql(prefix),
					&columns,
					&json,
					|_| String::new(),
				)
			}
			Self::Rows(index) => {
				let columns = |index: usize| -> Vec<&str> {
					TABLES[index]
						.columns
						.iter()
						.map(|(name, _)| *name)
						.collect()
				};
				let table = &TABLES[index];
				let mut triggers = watch(
					table.name,
					table.name,
					|prefix| table.key_sql(prefix),
					&columns(index),
					&[],
					|_| String::new(),
				);
				if index == HABITS {
					// A habit's days are part of its frequency.
					triggers.extend(watch(
						TABLES[WEEKDAYS].name,
						table.name,
						|prefix| format!("json_array({prefix}habit_id)"),
						&columns(WEEKDAYS),
						&[],
						|_| String::new(),
					));
				}
				triggers
			}
		}
	}
}

/// The names of [`DOCUMENTS`] as an SQL list.
fn documents_sql() -> String {
	DOCUMENTS.map(|name| format!("'{name}'")).join(",")
}

/// Triggers on `table` that mark the row of `shared` named by `key` as
/// changed, unless it is sync that is writing. They keep no copy of the row:
/// [`super::store::capture`] works out what changed in it.
fn watch(
	table: &str,
	shared: &str,
	key: impl Fn(&str) -> String,
	columns: &[&str],
	json: &[&str],
	only: impl Fn(&str) -> String,
) -> Vec<(String, String)> {
	const MODE: &str = "(SELECT mode FROM zenosyne_sync_state WHERE singleton=1)";
	// Neither UPSERT nor `OR IGNORE` can be relied on in a trigger body: the
	// outer statement's conflict policy replaces the trigger's own.
	let mark = |key: String| {
		let row = format!("table_name='{shared}' AND row_key={key}");
		let at =
			format!("CASE {MODE} WHEN 2 THEN 0 ELSE CAST(unixepoch('subsec')*1000 AS INTEGER) END");
		format!(
			"UPDATE zenosyne_sync_dirty SET at={at} WHERE {row} AND {MODE}<>2; \
			 INSERT INTO zenosyne_sync_dirty(table_name,row_key,at) SELECT '{shared}',{key},{at} \
			 WHERE NOT EXISTS (SELECT 1 FROM zenosyne_sync_dirty WHERE {row});"
		)
	};
	// JSON that does not parse could never be sent, so it is refused here.
	let check: String = json
		.iter()
		.map(|column| {
			format!("SELECT RAISE(ABORT,'malformed JSON') WHERE NOT json_valid(NEW.{column}); ")
		})
		.collect();
	let changed = columns
		.iter()
		.map(|column| format!("OLD.{column} IS NOT NEW.{column}"))
		.collect::<Vec<_>>()
		.join(" OR ");
	[
		(
			"insert",
			only("NEW."),
			format!("{check}{}", mark(key("NEW."))),
		),
		(
			"update",
			format!("{} AND ({changed})", only("NEW.")),
			// A changed key is a different row: the old one is gone.
			format!("{check}{} {}", mark(key("OLD.")), mark(key("NEW."))),
		),
		("delete", only("OLD."), mark(key("OLD."))),
	]
	.into_iter()
	.map(|(event, condition, body)| {
		let name = format!("zenosyne_sync_{table}_{event}");
		let sql = format!(
			"CREATE TRIGGER {name} AFTER {} ON {table} WHEN {MODE}<>1{condition} BEGIN {body} END",
			event.to_ascii_uppercase()
		);
		(name, sql)
	})
	.collect()
}

/// Makes the triggers the ones this build wants, removing those of the old
/// sync formats and any that an older build made differently.
pub(crate) fn install_triggers(db: &Connection) -> rusqlite::Result<()> {
	let wanted: Vec<(String, String)> = Synced::all().flat_map(Synced::triggers).collect();
	let existing: Vec<(String, String)> = db
		.prepare(
			"SELECT name,sql FROM sqlite_master WHERE type='trigger'
			 AND (name GLOB 'zenosyne_sync_*' OR name GLOB 'zenosyne_relational_*')",
		)?
		.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
		.collect::<Result<_, _>>()?;
	for (name, _) in existing.iter().filter(|trigger| !wanted.contains(trigger)) {
		db.execute_batch(&format!("DROP TRIGGER \"{name}\";"))?;
	}
	for (_, sql) in wanted.iter().filter(|trigger| !existing.contains(trigger)) {
		db.execute_batch(sql)?;
	}
	Ok(())
}

/// The days of a habit's weekly frequency.
fn weekdays(db: &Connection, key: &str) -> io::Result<Vec<Value>> {
	let mut query = db
		.prepare_cached(
			"SELECT weekday FROM habit_weekdays WHERE habit_id=json_extract(?1,'$[0]') ORDER BY weekday",
		)
		.map_err(other)?;
	query
		.query_map([key], |row| row.get::<_, i64>(0))
		.map_err(other)?
		.map(|day| Ok(day.map_err(other)?.into()))
		.collect()
}

/// A typed row, given as all of its columns, as fields.
pub(super) fn row_fields(table: usize, row: &[Value], weekdays: Vec<Value>) -> Fields {
	let columns = TABLES[table].columns;
	let value = |name: &str| {
		columns
			.iter()
			.position(|(column, _)| *column == name)
			.map_or(Value::Null, |index| row[index].clone())
	};
	let mut fields = Fields::new();
	for (column, _) in &columns[TABLES[table].keys..] {
		match group_of(table, column) {
			Some((_, group, members)) => {
				let mut values: Vec<Value> = members.iter().map(|name| value(name)).collect();
				if *group == "frequency" {
					// Days left over from another kind of frequency mean nothing.
					let weekly = values[0] == "weekdays";
					values.push(Value::Array(if weekly {
						weekdays.clone()
					} else {
						Vec::new()
					}));
				}
				if !values.iter().all(blank) {
					fields.insert((*group).to_owned(), Value::Array(values));
				}
			}
			None => {
				let value = value(column);
				if !blank(&value) {
					fields.insert((*column).to_owned(), value);
				}
			}
		}
	}
	fields
}

/// All of a typed row's columns, and its weekdays, from its key and fields.
fn row_values(table: usize, key: &str, fields: &Fields) -> io::Result<(Vec<Value>, Vec<Value>)> {
	let described = &TABLES[table];
	let mut row = parse_key(key)?;
	if row.len() != described.keys {
		return Err(relational::invalid(
			"a row's key has the wrong number of parts",
		));
	}
	let mut weekdays = Vec::new();
	for (column, ty) in &described.columns[described.keys..] {
		let value = match group_of(table, column) {
			Some((_, group, members)) => match fields.get(*group) {
				Some(Value::Array(values)) if values.len() >= members.len() => {
					if *group == "frequency"
						&& let Some(Value::Array(days)) = values.get(members.len())
					{
						weekdays.clone_from(days);
					}
					let index = members.iter().position(|name| name == column).unwrap_or(0);
					Some(values[index].clone())
				}
				Some(_) => return Err(relational::invalid(format!("{group} is not complete"))),
				None => None,
			},
			None => fields.get(*column).cloned(),
		};
		row.push(
			value
				.filter(|value| !value.is_null())
				.unwrap_or_else(|| default_value(column, ty)),
		);
	}
	Ok((row, weekdays))
}

fn exists(db: &Connection, table: usize, key: &[Value]) -> io::Result<bool> {
	db.prepare_cached(&format!(
		"SELECT EXISTS(SELECT 1 FROM {} WHERE {})",
		TABLES[table].name,
		TABLES[table].where_key()
	))
	.and_then(|mut query| {
		query.query_row([Value::from(key.to_vec()).to_string()], |row| row.get(0))
	})
	.map_err(other)
}

/// Whether what a typed row belongs to is there. Without it the row cannot be
/// stored: a mark of a habit that was deleted elsewhere, say.
fn has_parent(db: &Connection, table: usize, row: &[Value]) -> io::Result<bool> {
	match table {
		DAYS => exists(db, HABITS, &row[..1]),
		ENTRIES => exists(db, DAYS, &row[..2]),
		_ => Ok(true),
	}
}

/// `now`, a stored typed row, with the changes from `before` to `after` made
/// to it. Columns that belong together change together.
pub(crate) fn rebase_row(
	table: usize,
	before: &[Value],
	now: &[Value],
	after: &[Value],
) -> Vec<Value> {
	let columns = TABLES[table].columns;
	let changed = |index: usize| match group_of(table, columns[index].0) {
		Some((_, _, members)) => columns
			.iter()
			.enumerate()
			.any(|(other, (name, _))| members.contains(name) && before[other] != after[other]),
		None => before[index] != after[index],
	};
	let mut row: Vec<Value> = (0..columns.len())
		.map(|index| {
			if changed(index) {
				&after[index]
			} else {
				&now[index]
			}
		})
		.cloned()
		.collect();
	if table == BRAIN_DUMPS
		&& let [_, Value::String(before), ..] = before
		&& let [_, Value::String(now), ..] = now
		&& let [_, Value::String(after), ..] = after
	{
		row[1] = cells::rebase_text(before, now, after).into();
	}
	row
}

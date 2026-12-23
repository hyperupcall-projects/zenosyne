//! Moving to field-by-field sync (schema 24) from the two formats before it.
//!
//! Habits, brain dumps and work logs used to be copied row by row, with a
//! token per row; everything else was a history of whole documents. Each
//! device took a few steps to leave them:
//!
//! 1. When the database is upgraded, [`adopt_unsent`] marks what this device
//!    had changed but not sent, and drops the old bookkeeping.
//! 2. The first upgraded device to reach a server reads all it holds in the
//!    old formats ([`cells`]), publishes that in the new one, and then stops
//!    older builds from using the server ([`super::remote::retire`]).
//! 3. Later devices find the new format there.
//!
//! Nothing else depends on this module: once no database older than schema 24
//! and no server in the old format is left, it can be deleted.
pub(crate) mod journal;
mod settings;

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

use super::cells::{Cell, EXISTS, Key, SEED, Seen, UNSENT};
use super::store::{self, other};
use super::tables::{self, DOCUMENTS, Fields, Synced};
use super::tree::{self, Node, Nodes};
use crate::relational::{self, TABLES};
use journal::Edit;

/// Bookkeeping of the old formats in this device's database.
const TABLES_GONE: [&str; 8] = [
	"zenosyne_sync_control",
	"zenosyne_sync_edits",
	"zenosyne_sync_snapshots",
	"zenosyne_sync_folded",
	"zenosyne_relational_state",
	"zenosyne_relational_control",
	"zenosyne_relational_servers",
	"zenosyne_relational_ignored",
];

fn exists(db: &Connection, table: &str) -> io::Result<bool> {
	db.query_row(
		"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
		[table],
		|row| row.get(0),
	)
	.map_err(other)
}

/// The copy of the database [`keep_copy`] makes, in the same folder.
pub const COPY_NAME: &str = "zenosyne-before-sync-v2.sqlite3";

/// Copies a database that is about to leave the old formats, once and before
/// anything in it is changed. It is the way back if the move goes wrong, and
/// has the history of edits that the new format does not keep.
pub(crate) fn keep_copy(db: &Connection, path: &Path) -> io::Result<()> {
	let old = exists(db, "zenosyne_sync_edits")? || exists(db, "zenosyne_relational_state")?;
	let target = path.with_file_name(COPY_NAME);
	if !old || target.exists() {
		return Ok(());
	}
	let directory = path
		.parent()
		.filter(|parent| !parent.as_os_str().is_empty())
		.unwrap_or(Path::new("."));
	let staging = tempfile::Builder::new()
		.prefix(".zenosyne-copy-")
		.tempdir_in(directory)?;
	let copy = staging.path().join(COPY_NAME);
	crate::database_migration::copy(path, &copy)?;
	// Another process may have done the upgrade while this one was copying.
	if !exists(&store::open(&copy)?, "zenosyne_sync_state")? {
		crate::fsutil::make_private(&copy)?;
		fs::File::open(&copy)?.sync_all()?;
		fs::rename(&copy, &target)?;
		log::info!("kept a copy of the database as {}", target.display());
	}
	Ok(())
}

/// Prepares a database for the upgrade steps before [`store::enroll`]: stops
/// the old formats' triggers, which would record those steps as edits, and
/// moves settings out of tables retired long ago.
pub(crate) fn begin(tx: &Connection) -> io::Result<()> {
	if exists(tx, "zenosyne_sync_state")? {
		return Ok(());
	}
	let triggers: Vec<String> = tx
		.prepare(
			"SELECT name FROM sqlite_master WHERE type='trigger'
			 AND (name GLOB 'zenosyne_sync_*' OR name GLOB 'zenosyne_relational_*')",
		)
		.and_then(|mut query| query.query_map([], |row| row.get(0))?.collect())
		.map_err(other)?;
	for trigger in triggers {
		tx.execute_batch(&format!("DROP TRIGGER \"{trigger}\";"))
			.map_err(other)?;
	}
	tx.execute_batch(crate::settings::schema::CREATE)
		.map_err(other)?;
	settings::move_tables(tx)
}

/// Notes in the old bookkeeping, if there is any, that an upgrade step
/// changed or deleted a typed row, for [`adopt_unsent`] to find.
pub(crate) fn note_row(tx: &Connection, table: &str, key: &str, deleted: bool) -> io::Result<()> {
	if exists(tx, "zenosyne_relational_state")? {
		tx.execute(
			"INSERT INTO zenosyne_relational_state(table_name,row_key,revision,deleted,dirty) VALUES(?1,?2,'upgrade',?3,1)
			 ON CONFLICT(table_name,row_key) DO UPDATE SET deleted=excluded.deleted,dirty=1",
			params![table, key, deleted],
		)
		.map_err(other)?;
	}
	Ok(())
}

/// Marks what this device had changed but not yet sent in the old formats, so
/// it wins over what the server has, then drops the old bookkeeping, of which
/// [`keep_copy`] has made a copy. The rows themselves are already kept as they
/// are now (`store::take_stock`).
pub(super) fn adopt_unsent(tx: &Connection) -> io::Result<()> {
	let device = store::state(tx)?.device;
	if exists(tx, "zenosyne_relational_state")? {
		adopt_rows(tx, &device)?;
	}
	if exists(tx, "zenosyne_sync_edits")? {
		adopt_edits(tx, &device)?;
	}
	// Without the copy, this is the only place the history of edits is left.
	let copied = tx
		.path()
		.is_none_or(|path| path.is_empty() || Path::new(path).with_file_name(COPY_NAME).exists());
	if copied {
		for table in TABLES_GONE {
			tx.execute_batch(&format!("DROP TABLE IF EXISTS {table};"))
				.map_err(other)?;
		}
	}
	Ok(())
}

/// Keeps an older build's sync worker that is still running, or is started
/// again, out of an upgraded database. It does not look at the schema version,
/// and would put its tables and triggers back. It fails on this view instead:
/// it cannot make its index on one.
pub(super) fn bar(tx: &Connection) -> io::Result<()> {
	tx.execute_batch(
		"CREATE VIEW IF NOT EXISTS zenosyne_sync_edits AS SELECT 'Replaced by zenosyne_sync_cells in schema 24' AS note;",
	)
	.map_err(other)
}

/// Whether this device has the row now.
fn here(tx: &Connection, table: Synced, key: &str) -> io::Result<bool> {
	store::known(tx, table.name(), key)
}

/// Marks a field of a row that is here as changed and not sent.
fn mark(tx: &Connection, device: &str, table: Synced, key: &str, field: &str) -> io::Result<bool> {
	let seen = table
		.text(key)
		.filter(|path| tree::path_text(path) == field)
		.map(|_| json!({device: UNSENT}).to_string());
	let marked = tx
		.execute(
			"UPDATE zenosyne_sync_cells SET hlc=?4,seen=?5 WHERE table_name=?1 AND row_key=?2 AND field=?3",
			params![table.name(), key, field, UNSENT, seen],
		)
		.map_err(other)?;
	Ok(marked > 0)
}

fn gone(tx: &Connection, table: Synced, key: &str, field: &str, life: i64) -> io::Result<()> {
	let cell = Cell {
		life,
		hlc: UNSENT,
		value: None,
		seen: Seen::new(),
	};
	store::store(tx, table.name(), key, field, &cell, None)
}

/// Rows the row-by-row format still had to send.
fn adopt_rows(tx: &Connection, device: &str) -> io::Result<()> {
	let rows: Vec<(String, String)> = tx
		.prepare("SELECT table_name,row_key FROM zenosyne_relational_state WHERE dirty=1")
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
				.collect()
		})
		.map_err(other)?;
	for (name, key) in rows {
		let Some(key) = tables::canonical_key(&key) else {
			continue;
		};
		// A habit's days are now part of its frequency.
		if name == "habit_weekdays" {
			let habit = json!([serde_json::from_str::<Value>(&key).map_err(other)?[0]]).to_string();
			if let Some(habits) = Synced::find("habits") {
				mark(tx, device, habits, &habit, r#"["frequency"]"#)?;
			}
			continue;
		}
		let Some(table) = Synced::find(&name) else {
			continue;
		};
		// The old format did not say which fields changed.
		adopt_row(tx, device, table, &key)?;
	}
	Ok(())
}

/// Marks a whole row, or its deletion, as not sent.
fn adopt_row(tx: &Connection, device: &str, table: Synced, key: &str) -> io::Result<()> {
	if !here(tx, table, key)? {
		return gone(tx, table, key, EXISTS, 2);
	}
	let fields: Vec<String> = tx
		.prepare("SELECT field FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2")
		.and_then(|mut query| {
			query
				.query_map([table.name(), key], |row| row.get(0))?
				.collect()
		})
		.map_err(other)?;
	for field in fields {
		mark(tx, device, table, key, &field)?;
	}
	Ok(())
}

/// Edits the history format still had to send.
fn adopt_edits(tx: &Connection, device: &str) -> io::Result<()> {
	let edits: Vec<Edit> = tx
		.prepare(
			"SELECT id,document,before_json,after_json,clock FROM zenosyne_sync_edits WHERE uploaded=0 ORDER BY clock,id",
		)
		.and_then(|mut query| {
			query
				.query_map([], |row| {
					Ok(Edit {
						id: row.get(0)?,
						document: row.get(1)?,
						before: row.get(2)?,
						after: row.get(3)?,
						clock: row.get(4)?,
						..Default::default()
					})
				})?
				.collect()
		})
		.map_err(other)?;
	for edit in edits {
		// A damaged edit was never sent and cannot be now. What it saved is
		// still in the row itself.
		if let Err(error) = adopt_edit(tx, device, &edit) {
			log::warn!(
				"an unsent edit of {} cannot be read: {error}",
				edit.document
			);
		}
	}
	Ok(())
}

fn adopt_edit(tx: &Connection, device: &str, edit: &Edit) -> io::Result<()> {
	let translated = settings::translate(edit);
	let edit = translated.as_ref().unwrap_or(edit);
	if relational::handles(&edit.document) {
		let rows = |text: &Option<String>| -> io::Result<relational::Rows> {
			text.as_deref().map_or_else(
				|| Ok(relational::Rows::new()),
				|text| {
					let value = serde_json::from_str(text).map_err(other)?;
					relational::encode(&edit.document, &value)
				},
			)
		};
		let (before, after) = (rows(&edit.before)?, rows(&edit.after)?);
		for (index, key) in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
			let id = (*index, key.clone());
			if before.get(&id) != after.get(&id)
				&& let Some(table) = Synced::find(TABLES[*index].name)
			{
				adopt_row(tx, device, table, key)?;
			}
		}
		return Ok(());
	}
	let Some((table, key)) = target(&edit.document) else {
		return Ok(());
	};
	let (before, after) = (
		pieces(table, edit.before.as_deref())?,
		pieces(table, edit.after.as_deref())?,
	);
	if !here(tx, table, &key)? {
		return if edit.after.is_none() {
			gone(tx, table, &key, EXISTS, 2)
		} else {
			// Deleted by a later edit.
			Ok(())
		};
	}
	if edit.before.is_none() {
		mark(tx, device, table, &key, EXISTS)?;
	}
	for path in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
		if before.get(path) == after.get(path) {
			continue;
		}
		let field = tree::path_text(path);
		let marked = mark(tx, device, table, &key, &field)?;
		if !marked && !after.contains_key(path) {
			gone(tx, table, &key, &field, 1)?;
		}
		if marked
			&& table.text(&key).as_ref() == Some(path)
			&& let Some(Node::Scalar(Value::String(text))) = before.get(path)
		{
			// What it was before is what the other devices had.
			store::save_version(tx, table.name(), &key, SEED, "", text)?;
		}
	}
	Ok(())
}

/// The row a document of the old history is now.
fn target(document: &str) -> Option<(Synced, String)> {
	if DOCUMENTS.contains(&document) {
		return Some((Synced::Documents, json!([document]).to_string()));
	}
	let (name, key) = document.split_once(':')?;
	let table = Synced::find(name).filter(|table| matches!(table, Synced::Json(_)))?;
	Some((table, tables::canonical_key(key)?))
}

/// What the old history had for a row, as fields.
fn fields(table: Synced, text: &str) -> io::Result<Fields> {
	let value: Value = serde_json::from_str(text).map_err(other)?;
	Ok(match (table, value) {
		(Synced::Json(table), Value::Object(mut row)) => {
			row.retain(|name, _| !table.key.contains(&name.as_str()));
			row
		}
		(Synced::Json(_), _) => return Err(other("a row that is not an object")),
		(_, value) => {
			let mut fields = Map::new();
			fields.insert("value".to_owned(), value);
			fields
		}
	})
}

fn pieces(table: Synced, text: Option<&str>) -> io::Result<Nodes> {
	text.map_or_else(
		|| Ok(Nodes::new()),
		|text| Ok(table.pieces(&fields(table, text)?)),
	)
}

/// A typed row on a server in the row-by-row format: its table in [`TABLES`],
/// all of its columns (only the key once deleted) and whether it is deleted.
pub(crate) type NativeRow = (usize, Vec<Value>, bool);

/// All that a server in the old formats holds, in the new one.
///
/// `native` is `None` for a server from before the row-by-row format, whose
/// habits and logs are part of the history. Every device works out the same
/// cells from the same server.
pub(crate) fn cells(
	history: Vec<Edit>,
	native: Option<Vec<NativeRow>>,
) -> io::Result<Vec<(Key, Cell)>> {
	let history: Vec<Edit> = history
		.into_iter()
		.map(|edit| settings::translate(&edit).unwrap_or(edit))
		.filter(|edit| target(&edit.document).is_some() || relational::handles(&edit.document))
		.filter(|edit| {
			let readable = [&edit.before, &edit.after]
				.into_iter()
				.flatten()
				.all(|text| serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok());
			if !readable {
				log::warn!("a damaged edit of {} was left out", edit.document);
			}
			readable
		})
		.collect();
	let mut result = Vec::new();
	let mut typed = native.clone().unwrap_or_default();
	for (document, text) in journal::project(&history).map_err(other)? {
		if relational::handles(&document) {
			if native.is_none()
				&& let Some(text) = text
			{
				let value = serde_json::from_str(&text).map_err(other)?;
				let rows = relational::encode(&document, &value)?;
				typed.extend(
					rows.into_iter()
						.map(|((index, _), row)| (index, row, false)),
				);
			}
			continue;
		}
		let Some((table, key)) = target(&document) else {
			continue;
		};
		add(
			&mut result,
			table,
			&key,
			text.map(|text| fields(table, &text)).transpose()?.as_ref(),
		);
	}
	let mut weekdays = BTreeMap::<String, Vec<Value>>::new();
	for (index, row, deleted) in &typed {
		if TABLES[*index].name == "habit_weekdays" && !deleted {
			weekdays
				.entry(row[0].to_string())
				.or_default()
				.push(row[1].clone());
		}
	}
	for days in weekdays.values_mut() {
		days.sort_by_key(Value::as_i64);
	}
	for (index, row, deleted) in typed {
		let Some(table) = Synced::find(TABLES[index].name) else {
			continue;
		};
		let key = relational::key_for(index, &row);
		let days = weekdays
			.get(&row[0].to_string())
			.cloned()
			.unwrap_or_default();
		let fields = (!deleted).then(|| tables::row_fields(index, &row, days));
		add(&mut result, table, &key, fields.as_ref());
	}
	Ok(result)
}

fn add(result: &mut Vec<(Key, Cell)>, table: Synced, key: &str, fields: Option<&Fields>) {
	let id = |field: String| (table.name().to_owned(), key.to_owned(), field);
	match fields {
		Some(fields) => result.extend(
			store::starting(table, fields, SEED)
				.into_iter()
				.map(|(field, cell)| (id(field), cell)),
		),
		None => result.push((
			id(EXISTS.to_owned()),
			Cell {
				life: 2,
				hlc: SEED,
				value: None,
				seen: Seen::new(),
			},
		)),
	}
}

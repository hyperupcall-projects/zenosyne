//! The local side of sync: noticing what the apps changed, merging what other
//! devices changed, and writing the result where the apps read it.
//!
//! # Tables
//!
//! `zenosyne_sync_cells` holds the latest version of every field this device
//! knows ([`super::cells`]). The apps never read it; they read the ordinary
//! tables, which [`project`] keeps in step. A cell this device publishes has a
//! `seq`, the order it was published in; the rest came from other devices.
//! `zenosyne_sync_dirty` names the rows an app has changed since [`capture`]
//! last looked, `zenosyne_sync_peers` how much of each device's cells has been
//! read, and `zenosyne_sync_retired` cells this device published that have
//! since been replaced and can be deleted from the server.
//!
//! Every step runs in one `IMMEDIATE` transaction that first captures what the
//! apps changed, so a save made during a network request is merged with what
//! the request brought rather than overwritten by it.
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::Duration;

use super::cells::{self, BASELINE, Cell, EXISTS, Key, Seen, UNSENT, alive, stamp};
use super::tables::{self, Fields, Synced};
use super::tree::{self, Node, Nodes};

/// How many earlier versions of a text are kept to tell which lines two
/// devices added at once.
const VERSIONS: i64 = 20;

/// A row: its table's name and its key.
pub(crate) type Row = (String, String);

pub(super) fn other(error: impl std::fmt::Display) -> io::Error {
	io::Error::other(error.to_string())
}

pub(super) fn open(path: &Path) -> io::Result<Connection> {
	let db = Connection::open(path).map_err(other)?;
	db.busy_timeout(Duration::from_secs(10)).map_err(other)?;
	db.execute_batch("PRAGMA foreign_keys=ON").map_err(other)?;
	Ok(db)
}

/// What this device knows about itself and the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct State {
	/// Names this database on the server, where it alone writes under it.
	pub device: String,
	/// The last `seq` given out.
	pub seq: i64,
	/// The last `seq` known to have reached the server.
	pub pushed: i64,
	/// The server that `pushed` and the peers' positions are about.
	pub server: Option<String>,
}

fn new_device() -> io::Result<String> {
	crate::calendar::operations::new_id().map_err(other)
}

/// What a save by an app means to the triggers.
#[derive(Clone, Copy)]
enum Mode {
	/// An edit, made now.
	Edit = 0,
	/// Sync writing what it merged, which is not an edit.
	Projecting = 1,
	/// An import, older than any edit.
	Seeding = 2,
}

fn set_mode(tx: &Connection, mode: Mode) -> io::Result<()> {
	tx.execute(
		"UPDATE zenosyne_sync_state SET mode=?1 WHERE singleton=1",
		[mode as i64],
	)
	.map_err(other)?;
	Ok(())
}

/// Runs `import`, whose changes to shared rows count as older than any edit
/// on any device.
pub(crate) fn seeding<T>(tx: &Connection, import: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
	set_mode(tx, Mode::Seeding)?;
	let result = import()?;
	set_mode(tx, Mode::Edit)?;
	Ok(result)
}

/// Whether any device has ever had the row `key` of `table`, deleted or not.
pub(crate) fn known(tx: &Connection, table: &str, key: &str) -> io::Result<bool> {
	tx.query_row(
		"SELECT EXISTS(SELECT 1 FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2)",
		[table, key],
		|row| row.get(0),
	)
	.map_err(other)
}

/// Creates sync's own tables. Idempotent.
pub(crate) fn install(tx: &Connection) -> io::Result<()> {
	tx.execute_batch(
		"CREATE TABLE IF NOT EXISTS zenosyne_sync_state(singleton INTEGER PRIMARY KEY CHECK(singleton=1), mode INTEGER NOT NULL DEFAULT 0, device TEXT NOT NULL, seq INTEGER NOT NULL DEFAULT 0, pushed INTEGER NOT NULL DEFAULT 0, server TEXT);
		 CREATE TABLE IF NOT EXISTS zenosyne_sync_cells(table_name TEXT NOT NULL, row_key TEXT NOT NULL, field TEXT NOT NULL, life INTEGER NOT NULL, hlc INTEGER NOT NULL, value TEXT, seen TEXT, seq INTEGER, PRIMARY KEY(table_name,row_key,field)) WITHOUT ROWID;
		 CREATE INDEX IF NOT EXISTS zenosyne_sync_cells_seq ON zenosyne_sync_cells(seq) WHERE seq IS NOT NULL;
		 CREATE TABLE IF NOT EXISTS zenosyne_sync_dirty(table_name TEXT NOT NULL, row_key TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(table_name,row_key)) WITHOUT ROWID;
		 CREATE TABLE IF NOT EXISTS zenosyne_sync_peers(device TEXT PRIMARY KEY, seq INTEGER NOT NULL) WITHOUT ROWID;
		 CREATE TABLE IF NOT EXISTS zenosyne_sync_retired(table_name TEXT NOT NULL, row_key TEXT NOT NULL, field TEXT NOT NULL, PRIMARY KEY(table_name,row_key,field)) WITHOUT ROWID;
		 CREATE TABLE IF NOT EXISTS zenosyne_sync_texts(table_name TEXT NOT NULL, row_key TEXT NOT NULL, hlc INTEGER NOT NULL, device TEXT NOT NULL, text TEXT NOT NULL, PRIMARY KEY(table_name,row_key,hlc)) WITHOUT ROWID;",
	)
	.map_err(other)
}

/// Prepares a database for sync, inside the transaction that sets up its
/// schema: creates sync's tables, takes stock of the shared rows already
/// there, and watches them from then on. Idempotent.
///
/// Running it again, as every schema upgrade does, also writes out fields and
/// tables that arrived from a newer build before this one had them.
pub(crate) fn enroll(tx: &Connection) -> io::Result<()> {
	install(tx)?;
	let enrolled: bool = tx
		.query_row(
			"SELECT EXISTS(SELECT 1 FROM zenosyne_sync_state)",
			[],
			|row| row.get(0),
		)
		.map_err(other)?;
	if enrolled {
		tables::install_triggers(tx).map_err(other)?;
		capture(tx)?;
		let rows = rows_of_cells(tx)?;
		project(tx, &rows)?;
		return Ok(());
	}
	tx.execute(
		"INSERT INTO zenosyne_sync_state(singleton,device) VALUES(1,?1)",
		[new_device()?],
	)
	.map_err(other)?;
	take_stock(tx)?;
	super::legacy::adopt_unsent(tx)?;
	super::legacy::bar(tx)?;
	tables::install_triggers(tx).map_err(other)
}

/// Keeps every shared row as it is now as this device's starting point.
fn take_stock(tx: &Connection) -> io::Result<()> {
	for table in Synced::all() {
		for key in table.keys(tx)? {
			// A damaged row stays as it is and is not sent anywhere.
			let fields = match table.read(tx, &key) {
				Ok(Some(fields)) => fields,
				Ok(None) => continue,
				Err(error) => {
					log::warn!("Database sync: {} {key} is damaged: {error}", table.name());
					continue;
				}
			};
			for (field, cell) in starting(table, &fields, BASELINE) {
				store(tx, table.name(), &key, &field, &cell, None)?;
			}
		}
	}
	Ok(())
}

/// The cells of a row that has just come to be, all set at `hlc`.
pub(super) fn starting(table: Synced, fields: &Fields, hlc: i64) -> Vec<(String, Cell)> {
	let cell = |value| Cell {
		life: 1,
		hlc,
		value,
		seen: Seen::new(),
	};
	std::iter::once((EXISTS.to_owned(), cell(None)))
		.chain(
			table
				.pieces(fields)
				.iter()
				.map(|(path, node)| (tree::path_text(path), cell(Some(node.text())))),
		)
		.collect()
}

pub(crate) fn state(db: &Connection) -> io::Result<State> {
	db.query_row(
		"SELECT device,seq,pushed,server FROM zenosyne_sync_state WHERE singleton=1",
		[],
		|row| {
			Ok(State {
				device: row.get(0)?,
				seq: row.get(1)?,
				pushed: row.get(2)?,
				server: row.get(3)?,
			})
		},
	)
	.map_err(other)
}

fn save_state(tx: &Connection, state: &State) -> io::Result<()> {
	tx.execute(
		"UPDATE zenosyne_sync_state SET device=?1,seq=?2,pushed=?3,server=?4 WHERE singleton=1",
		params![state.device, state.seq, state.pushed, state.server],
	)
	.map_err(other)?;
	Ok(())
}

/// A stored cell, with its `seq` when this device publishes it.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
	cell: Cell,
	seq: Option<i64>,
}

fn seen_text(seen: &Seen) -> Option<String> {
	(!seen.is_empty()).then(|| serde_json::json!(seen).to_string())
}

pub(super) fn parse_seen(text: Option<&str>) -> Seen {
	text.and_then(|text| serde_json::from_str(text).ok())
		.unwrap_or_default()
}

fn row_cells(db: &Connection, table: &str, key: &str) -> io::Result<BTreeMap<String, Kept>> {
	let mut query = db
		.prepare_cached(
			"SELECT field,life,hlc,value,seen,seq FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2",
		)
		.map_err(other)?;
	query
		.query_map([table, key], |row| {
			Ok((
				row.get(0)?,
				Kept {
					cell: Cell {
						life: row.get(1)?,
						hlc: row.get(2)?,
						value: row.get(3)?,
						seen: parse_seen(row.get::<_, Option<String>>(4)?.as_deref()),
					},
					seq: row.get(5)?,
				},
			))
		})
		.map_err(other)?
		.collect::<Result<_, _>>()
		.map_err(other)
}

pub(super) fn store(
	tx: &Connection,
	table: &str,
	key: &str,
	field: &str,
	cell: &Cell,
	seq: Option<i64>,
) -> io::Result<()> {
	tx.prepare_cached(
		"INSERT INTO zenosyne_sync_cells(table_name,row_key,field,life,hlc,value,seen,seq) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
		 ON CONFLICT(table_name,row_key,field) DO UPDATE SET life=excluded.life,hlc=excluded.hlc,value=excluded.value,seen=excluded.seen,seq=excluded.seq",
	)
	.and_then(|mut statement| {
		statement.execute(params![
			table,
			key,
			field,
			cell.life,
			cell.hlc,
			cell.value,
			seen_text(&cell.seen),
			seq
		])
	})
	.map_err(other)?;
	Ok(())
}

/// Forgets a cell. If this device published it, the server's copy goes too.
fn forget(tx: &Connection, table: &str, key: &str, field: &str, kept: &Kept) -> io::Result<()> {
	tx.prepare_cached(
		"DELETE FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2 AND field=?3",
	)
	.and_then(|mut statement| statement.execute([table, key, field]))
	.map_err(other)?;
	if kept.seq.is_some() {
		retire(tx, table, key, field)?;
	}
	Ok(())
}

fn retire(tx: &Connection, table: &str, key: &str, field: &str) -> io::Result<()> {
	tx.prepare_cached("INSERT OR IGNORE INTO zenosyne_sync_retired VALUES(?1,?2,?3)")
		.and_then(|mut statement| statement.execute([table, key, field]))
		.map_err(other)?;
	Ok(())
}

/// The life a row is in, by its cells.
fn life_of(row: &BTreeMap<String, Kept>) -> i64 {
	row.values().map(|kept| kept.cell.life).max().unwrap_or(0)
}

// ---------------------------------------------------------------- capture

/// Turns what the apps changed since the last time into cells, and returns
/// how many rows that was. Must run before anything is merged or written out.
pub(crate) fn capture(tx: &Connection) -> io::Result<usize> {
	let dirty: Vec<(String, String, i64)> = tx
		.prepare("SELECT table_name,row_key,at FROM zenosyne_sync_dirty")
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
				.collect()
		})
		.map_err(other)?;
	if dirty.is_empty() {
		return Ok(0);
	}
	let mut state = state(tx)?;
	let before = state.seq;
	let mut rows = 0;
	let mut revealed = BTreeSet::new();
	for (name, raw_key, at) in dirty {
		tx.execute(
			"DELETE FROM zenosyne_sync_dirty WHERE table_name=?1 AND row_key=?2",
			[&name, &raw_key],
		)
		.map_err(other)?;
		let (Some(table), Some(key)) = (Synced::find(&name), tables::canonical_key(&raw_key))
		else {
			continue;
		};
		match table.read(tx, &key) {
			Ok(fields) => {
				let seq = state.seq;
				if record(tx, &mut state, table, &key, fields.as_ref(), at)? {
					revealed.extend(table.dependents(tx, &key)?);
				}
				rows += usize::from(state.seq != seq);
			}
			// It stays as it is here, and other devices keep what they have.
			Err(error) => log::warn!("Database sync: {name} {key} cannot be sent: {error}"),
		}
	}
	if state.seq != before {
		save_state(tx, &state)?;
	}
	project(tx, &revealed)?;
	Ok(rows)
}

/// Stamps what differs between the row as it is stored (`fields`) and as its
/// cells have it as an edit made at `at_ms`. Returns whether the row is new,
/// or back after a deletion.
fn record(
	tx: &Connection,
	state: &mut State,
	table: Synced,
	key: &str,
	fields: Option<&Fields>,
	at_ms: i64,
) -> io::Result<bool> {
	let name = table.name();
	let old = row_cells(tx, name, key)?;
	let life = life_of(&old);
	let text = table.text(key).map(|path| tree::path_text(&path));
	let set = |state: &mut State, field: &str, life: i64, value: Option<String>| {
		let previous = old.get(field);
		let mut cell = Cell {
			life,
			hlc: stamp(at_ms, previous.map(|kept| kept.cell.hlc)),
			value,
			seen: Seen::new(),
		};
		// A text says which edits it includes, and so does its deletion.
		if let Some(text) = &text
			&& (field == text || (field == EXISTS && !alive(life)))
		{
			for kept in [old.get(text), old.get(EXISTS)].into_iter().flatten() {
				for (device, hlc) in &kept.cell.seen {
					let latest = cell.seen.entry(device.clone()).or_default();
					*latest = (*latest).max(*hlc);
				}
			}
			cell.seen.insert(state.device.clone(), cell.hlc);
		}
		state.seq += 1;
		store(tx, name, key, field, &cell, Some(state.seq))
	};

	let Some(fields) = fields else {
		if alive(life) {
			set(state, EXISTS, life + 1, None)?;
			for (field, kept) in old.iter().filter(|(field, _)| *field != EXISTS) {
				forget(tx, name, key, field, kept)?;
			}
			forget_versions(tx, name, key)?;
		}
		return Ok(false);
	};
	let existed = alive(life);
	let life = if existed { life } else { life + 1 };
	if !existed {
		set(state, EXISTS, life, None)?;
	}
	let pieces = table.pieces(fields);
	let mut wanted = BTreeSet::new();
	for (path, node) in &pieces {
		let field = tree::path_text(path);
		let value = node.text();
		let current = old.get(&field).filter(|_| existed);
		if current.and_then(|kept| kept.cell.value.as_deref()) != Some(&value) {
			if text.as_ref() == Some(&field)
				&& let Some(kept) = current
			{
				keep_version(tx, name, key, &kept.cell)?;
			}
			set(state, &field, life, Some(value))?;
		}
		wanted.insert(field);
	}
	if existed {
		for (field, kept) in &old {
			if field != EXISTS
				&& kept.cell.value.is_some()
				&& !wanted.contains(field)
				&& tree::parse_path(field).is_some_and(|path| table.has_field(&path))
			{
				set(state, field, life, None)?;
			}
		}
	}
	Ok(!existed)
}

// ------------------------------------------------------------------ texts

/// The device whose edit a version of a text is, unless it was imported.
fn author(cell: &Cell) -> Option<&str> {
	cell.seen
		.iter()
		.find(|(_, hlc)| **hlc == cell.hlc)
		.map(|(device, _)| device.as_str())
}

/// Remembers a version of a text that is about to be replaced here, to
/// compare with if another device turns out to have been writing too.
fn keep_version(tx: &Connection, table: &str, key: &str, cell: &Cell) -> io::Result<()> {
	let Some(Node::Scalar(Value::String(text))) = cell.value.as_deref().and_then(Node::parse)
	else {
		return Ok(());
	};
	save_version(
		tx,
		table,
		key,
		cell.hlc,
		author(cell).unwrap_or_default(),
		&text,
	)
}

pub(super) fn save_version(
	tx: &Connection,
	table: &str,
	key: &str,
	hlc: i64,
	device: &str,
	text: &str,
) -> io::Result<()> {
	tx.execute(
		"INSERT INTO zenosyne_sync_texts VALUES(?1,?2,?3,?4,?5) ON CONFLICT(table_name,row_key,hlc) DO UPDATE SET device=excluded.device,text=excluded.text",
		params![table, key, hlc, device, text],
	)
	.map_err(other)?;
	// The oldest is the one most likely to be known everywhere, so it is the
	// second oldest that goes.
	tx.execute(
		"DELETE FROM zenosyne_sync_texts WHERE table_name=?1 AND row_key=?2
		 AND (SELECT count(*) FROM zenosyne_sync_texts WHERE table_name=?1 AND row_key=?2) > ?3
		 AND hlc=(SELECT hlc FROM zenosyne_sync_texts WHERE table_name=?1 AND row_key=?2 ORDER BY hlc LIMIT 1 OFFSET 1)",
		params![table, key, VERSIONS],
	)
	.map_err(other)?;
	Ok(())
}

fn forget_versions(tx: &Connection, table: &str, key: &str) -> io::Result<()> {
	tx.execute(
		"DELETE FROM zenosyne_sync_texts WHERE table_name=?1 AND row_key=?2",
		[table, key],
	)
	.map_err(other)?;
	Ok(())
}

/// The newest version kept here that whoever wrote `winner` had also seen.
fn ancestor(tx: &Connection, table: &str, key: &str, winner: &Cell) -> io::Result<String> {
	let versions: Vec<(i64, String, String)> = tx
		.prepare(
			"SELECT hlc,device,text FROM zenosyne_sync_texts WHERE table_name=?1 AND row_key=?2 ORDER BY hlc DESC",
		)
		.and_then(|mut query| {
			query
				.query_map([table, key], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
				.collect()
		})
		.map_err(other)?;
	Ok(versions
		.into_iter()
		.find(|(hlc, device, _)| winner.has_seen(device, *hlc))
		.map(|(_, _, text)| text)
		.unwrap_or_default())
}

/// A text written here that lost to one written elsewhere at the same time.
#[derive(Debug)]
struct Lost {
	row: Row,
	mine: String,
	ancestor: String,
}

// ------------------------------------------------------------------ merge

/// What [`merge`] did.
#[derive(Default)]
struct Merged {
	/// Rows with a new version of any cell.
	rows: BTreeSet<Row>,
	lost: Vec<Lost>,
}

/// Takes in versions from elsewhere, keeping of each cell the one that ranks
/// highest. In any order, and any number of times, the result is the same.
fn merge(tx: &Connection, device: &str, incoming: Vec<(Key, Cell)>) -> io::Result<Merged> {
	let mut by_row = BTreeMap::<Row, Vec<(String, Cell)>>::new();
	for ((table, key, field), cell) in incoming {
		// What cannot be read is left out rather than stopping everything
		// else. The device that wrote it still has it.
		let readable = cell.life > 0
			&& (field == EXISTS || tree::parse_path(&field).is_some())
			&& cell
				.value
				.as_deref()
				.is_none_or(|value| Node::parse(value).is_some());
		let Some(key) = tables::canonical_key(&key).filter(|_| readable) else {
			log::warn!("Database sync: ignoring an unreadable field of {table} {key}");
			continue;
		};
		by_row.entry((table, key)).or_default().push((field, cell));
	}
	let mut merged = Merged::default();
	for ((table, key), incoming) in by_row {
		let old = row_cells(tx, &table, &key)?;
		let life = incoming
			.iter()
			.map(|(_, cell)| cell.life)
			.fold(life_of(&old), i64::max);
		let text = Synced::find(&table)
			.and_then(|table| table.text(&key))
			.map(|path| tree::path_text(&path));
		// This device's own latest edit to the text, if it is the one shown.
		let mine = text.as_ref().and_then(|text| {
			let kept = old.get(text)?;
			(author(&kept.cell) == Some(device)).then(|| kept.cell.clone())
		});
		let mut new = BTreeMap::<String, Cell>::new();
		for (field, cell) in incoming {
			if field != EXISTS && (cell.life < life || !alive(life)) {
				continue;
			}
			let current = new
				.get(&field)
				.or_else(|| old.get(&field).map(|kept| &kept.cell));
			if current.is_none_or(|current| cell.rank() > current.rank()) {
				new.insert(field, cell);
			}
		}
		let gone: Vec<_> = old
			.iter()
			.filter(|(field, kept)| {
				*field != EXISTS
					&& !new.contains_key(*field)
					&& (kept.cell.life < life || !alive(life))
			})
			.collect();
		if new.is_empty() && gone.is_empty() {
			continue;
		}
		if let (Some(text), Some(mine)) = (&text, mine)
			&& let Some(winner) = new.get(text).or_else(|| new.get(EXISTS))
			&& !winner.has_seen(device, mine.hlc)
			&& let Some(Node::Scalar(Value::String(mine))) =
				mine.value.as_deref().and_then(Node::parse)
			&& (new.contains_key(text) || !alive(life))
		{
			merged.lost.push(Lost {
				row: (table.clone(), key.clone()),
				ancestor: ancestor(tx, &table, &key, winner)?,
				mine,
			});
		}
		for (field, kept) in gone {
			forget(tx, &table, &key, field, kept)?;
		}
		for (field, cell) in &new {
			store(tx, &table, &key, field, cell, None)?;
			if old.get(field).is_some_and(|kept| kept.seq.is_some()) {
				retire(tx, &table, &key, field)?;
			}
		}
		merged.rows.insert((table, key));
	}
	Ok(merged)
}

/// Adds the lines that would be lost back to each text, as an ordinary edit
/// that every device then receives. Returns what the texts are called.
fn restore(tx: &Connection, lost: Vec<Lost>) -> io::Result<Vec<&'static str>> {
	let mut restored = Vec::new();
	for Lost {
		row: (name, key),
		mine,
		ancestor,
	} in lost
	{
		let Some(table) = Synced::find(&name) else {
			continue;
		};
		let Some(path) = table.text(&key) else {
			continue;
		};
		let mut pieces = table.read(tx, &key)?.map_or_else(
			// Deleted meanwhile: only what the text itself needs is made again.
			|| {
				(1..path.len())
					.map(|end| (path[..end].to_vec(), Node::Object))
					.collect()
			},
			|fields| table.pieces(&fields),
		);
		let winner = match pieces.get(&path) {
			Some(Node::Scalar(Value::String(text))) => text.clone(),
			_ => String::new(),
		};
		if let Some(both) = cells::with_lost_lines(&mine, &winner, &ancestor) {
			pieces.insert(path, Node::Scalar(both.into()));
			table.write(tx, &key, &Synced::assemble(&pieces))?;
			restored.push(table.noun(&key));
		}
		if winner.is_empty() {
			forget_versions(tx, &name, &key)?;
		}
	}
	Ok(restored)
}

// ---------------------------------------------------------------- project

/// Every row there are cells of.
fn rows_of_cells(db: &Connection) -> io::Result<BTreeSet<Row>> {
	db.prepare("SELECT DISTINCT table_name,row_key FROM zenosyne_sync_cells")
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
				.collect()
		})
		.map_err(other)
}

/// The row its cells make up, or `None` once it is deleted.
fn assembled(db: &Connection, table: &str, key: &str) -> io::Result<Option<Fields>> {
	let row = row_cells(db, table, key)?;
	let life = life_of(&row);
	if !alive(life) {
		return Ok(None);
	}
	let nodes: Nodes = row
		.iter()
		.filter(|(_, kept)| kept.cell.life == life)
		.filter_map(|(field, kept)| {
			Some((
				tree::parse_path(field)?,
				Node::parse(kept.cell.value.as_deref()?)?,
			))
		})
		.collect();
	Ok(Some(Synced::assemble(&nodes)))
}

/// Writes `rows` to the tables the apps read, as their cells have them.
/// Returns whether that changed anything.
///
/// Rows of tables this build does not have stay cells until one that does
/// opens the database. A row that cannot be stored is logged and left as it
/// was, without holding up the others.
fn project(tx: &Connection, rows: &BTreeSet<Row>) -> io::Result<bool> {
	let mut wanted = Vec::<(usize, Synced, String, Option<Fields>)>::new();
	let mut queued = BTreeSet::<Row>::new();
	let mut queue: Vec<Row> = rows.iter().cloned().collect();
	let order: HashMap<&str, usize> = Synced::all()
		.enumerate()
		.map(|(index, table)| (table.name(), index))
		.collect();
	while let Some((name, key)) = queue.pop() {
		let Some(table) = Synced::find(&name).filter(|table| table.has(&key)) else {
			continue;
		};
		if !queued.insert((name.clone(), key.clone())) {
			continue;
		}
		let fields = assembled(tx, &name, &key)?;
		// What was kept back while this row was missing can show with it.
		if fields.is_some() && matches!(table.read(tx, &key), Ok(None)) {
			queue.extend(table.dependents(tx, &key)?);
		}
		wanted.push((order[table.name()], table, key, fields));
	}
	if wanted.is_empty() {
		return Ok(false);
	}
	wanted.sort_by(|a, b| (a.0, &a.2).cmp(&(b.0, &b.2)));
	set_mode(tx, Mode::Projecting)?;
	let mut changed = false;
	// Deletions go first and in reverse, so nothing refers to a missing row.
	for (_, table, key, fields) in wanted.iter().rev() {
		if fields.is_none() {
			changed |= table.delete(tx, key)?;
		}
	}
	let writes: Vec<Write> = wanted
		.into_iter()
		.filter_map(|(_, table, key, fields)| Some((table, key, fields?)))
		.collect();
	// Typed rows are checked together, since what they show is read whole.
	let (typed, json): (Vec<_>, Vec<_>) = writes
		.into_iter()
		.partition(|(table, ..)| table.view().is_some());
	// From now on an empty view means everything in it was deleted.
	for view in typed
		.iter()
		.filter_map(|(table, ..)| table.view())
		.collect::<BTreeSet<_>>()
	{
		crate::relational::mark_initialized(tx, view)?;
	}
	changed |= write_checked(tx, &typed)?;
	for row in &json {
		changed |= write_checked(tx, std::slice::from_ref(row))?;
	}
	set_mode(tx, Mode::Edit)?;
	Ok(changed)
}

type Write = (Synced, String, Fields);

/// Writes `rows`. If they cannot all be stored and read back, finds those at
/// fault by halves, and leaves only them out.
fn write_checked(tx: &Connection, rows: &[Write]) -> io::Result<bool> {
	if rows.is_empty() {
		return Ok(false);
	}
	tx.execute_batch("SAVEPOINT zenosyne_write")
		.map_err(other)?;
	let result = (|| {
		let mut changed = false;
		let mut views = BTreeSet::new();
		for (table, key, fields) in rows {
			if table.write(tx, key, fields)? {
				changed = true;
				views.extend(table.view());
			}
		}
		for view in views {
			crate::relational::check(tx, view)?;
		}
		Ok::<_, io::Error>(changed)
	})();
	match result {
		Ok(changed) => {
			tx.execute_batch("RELEASE zenosyne_write").map_err(other)?;
			Ok(changed)
		}
		Err(error) => {
			tx.execute_batch("ROLLBACK TO zenosyne_write; RELEASE zenosyne_write")
				.map_err(other)?;
			if let [(table, key, _)] = rows {
				log::warn!(
					"Database sync: {} {key} from another device cannot be shown here: {error}",
					table.name()
				);
				return Ok(false);
			}
			let (first, second) = rows.split_at(rows.len() / 2);
			Ok(write_checked(tx, first)? | write_checked(tx, second)?)
		}
	}
}

// ----------------------------------------------------------------- server

/// A cell as a device published it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Published {
	pub device: String,
	pub seq: i64,
	pub key: Key,
	pub cell: Cell,
}

/// The last `seq` each device on the server has published.
pub(crate) type Devices = BTreeMap<String, i64>;

/// What to read from the server.
#[derive(Debug, PartialEq)]
pub(crate) struct Plan {
	/// Everything is read, and compared with everything here.
	pub join: bool,
	/// Devices with something new, and the `seq` to read after.
	pub after: Vec<(String, i64)>,
}

/// Decides what has to be read, given what the server at `url` holds.
///
/// Usually that is what each device published since last time. Everything is
/// read on the first contact with a server, when it no longer has what it had
/// ([`replaced`]), and when it has more from this device than this device ever
/// sent: then this database is an older copy that was put back.
pub(crate) fn plan(path: &Path, url: &str, server: &Devices) -> io::Result<Plan> {
	let db = open(path)?;
	let state = state(&db)?;
	let known = peers(&db)?;
	if state.server.as_deref() != Some(url)
		|| server
			.get(&state.device)
			.is_some_and(|published| *published > state.seq)
		|| lost(&state, &known, server)
	{
		return Ok(Plan {
			join: true,
			after: server.keys().map(|device| (device.clone(), 0)).collect(),
		});
	}
	let after = server
		.iter()
		.filter(|(device, _)| **device != state.device)
		.filter_map(|(device, seq)| {
			let read = known.get(device).copied().unwrap_or(0);
			(read != *seq).then(|| (device.clone(), read))
		})
		.collect();
	Ok(Plan { join: false, after })
}

/// How much of each other device's cells has been read.
fn peers(db: &Connection) -> io::Result<Devices> {
	db.prepare("SELECT device,seq FROM zenosyne_sync_peers")
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
				.collect()
		})
		.map_err(other)
}

/// Whether `server` has less than it is known to have had.
fn lost(state: &State, known: &Devices, server: &Devices) -> bool {
	server
		.get(&state.device)
		.is_none_or(|published| *published < state.pushed)
		|| known
			.iter()
			.any(|(device, seq)| server.get(device).is_none_or(|published| published < seq))
}

/// Whether the server at `url` is not the one this device last synced with
/// there, but one that was emptied or put back from a backup. `server` is
/// what it says it has, if it says.
///
/// The replica cannot tell: it only asks for what is newer than the point it
/// has reached, so it would see nothing new, or pages that do not fit its own.
pub(crate) fn replaced(path: &Path, url: &str, server: Option<&Devices>) -> io::Result<bool> {
	let db = open(path)?;
	let state = state(&db)?;
	let Some(server) = server.filter(|_| state.server.as_deref() == Some(url)) else {
		return Ok(false);
	};
	Ok(lost(&state, &peers(&db)?, server))
}

/// What was read from the server.
#[derive(Debug, Default)]
pub(crate) struct Incoming {
	pub server: Devices,
	pub published: Vec<Published>,
	/// The contents of a server still in the old format.
	pub legacy: Vec<(Key, Cell)>,
}

/// What taking in [`Incoming`] did here.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Received {
	/// Whether any table the apps read changed.
	pub changed: bool,
	/// The rows that had news.
	pub rows: BTreeSet<Row>,
	/// Texts written on two devices at once, of which both were kept.
	pub both_kept: Vec<&'static str>,
}

/// Whether any app has changed a shared row since the last [`capture`].
/// Whether an app has changed anything shared since [`capture`] last looked.
pub(crate) fn edited(path: &Path) -> io::Result<bool> {
	dirty(&open(path)?)
}

fn dirty(db: &Connection) -> io::Result<bool> {
	db.query_row(
		"SELECT EXISTS(SELECT 1 FROM zenosyne_sync_dirty)",
		[],
		|row| row.get(0),
	)
	.map_err(other)
}

/// Captures local edits on their own, for when the server cannot be reached,
/// so each keeps the time it was made. Returns how many rows changed.
pub(crate) fn capture_local(path: &Path) -> io::Result<usize> {
	let db = open(path)?;
	if !dirty(&db)? {
		return Ok(0);
	}
	let tx = Transaction::new_unchecked(&db, TransactionBehavior::Immediate).map_err(other)?;
	let rows = capture(&tx)?;
	tx.commit().map_err(other)?;
	Ok(rows)
}

/// Takes in what `plan` asked for. Costs one small read when there is nothing.
pub(crate) fn receive(
	path: &Path,
	url: &str,
	plan: &Plan,
	incoming: Incoming,
) -> io::Result<Received> {
	let db = open(path)?;
	if !plan.join && plan.after.is_empty() && !dirty(&db)? {
		return Ok(Received::default());
	}
	let tx = Transaction::new_unchecked(&db, TransactionBehavior::Immediate).map_err(other)?;
	capture(&tx)?;
	let mut state = state(&tx)?;
	let Incoming {
		server,
		published,
		legacy,
	} = incoming;
	let merged = if plan.join {
		join(&tx, &mut state, url, &server, published, legacy)?
	} else {
		let cells = published
			.into_iter()
			.map(|published| (published.key, published.cell))
			.collect();
		merge(&tx, &state.device, cells)?
	};
	let mut changed = project(&tx, &merged.rows)?;
	let both_kept = restore(&tx, merged.lost)?;
	if !both_kept.is_empty() {
		changed = true;
		capture(&tx)?;
	}
	for (device, seq) in server.iter().filter(|(device, _)| **device != state.device) {
		tx.execute(
			"INSERT INTO zenosyne_sync_peers VALUES(?1,?2) ON CONFLICT(device) DO UPDATE SET seq=excluded.seq",
			params![device, seq],
		)
		.map_err(other)?;
	}
	tx.commit().map_err(other)?;
	Ok(Received {
		changed,
		rows: merged.rows,
		both_kept,
	})
}

/// Meets a server: merges all it has, then works out what it lacks.
///
/// What this device had before it ever kept cells ([`BASELINE`]) may be out of
/// date, so where the server knows a row, its fields that the server does not
/// have are taken as removed elsewhere. Rows the server does not know are new
/// to it, and are published.
fn join(
	tx: &Connection,
	state: &mut State,
	url: &str,
	server: &Devices,
	published: Vec<Published>,
	legacy: Vec<(Key, Cell)>,
) -> io::Result<Merged> {
	if server
		.get(&state.device)
		.is_some_and(|published| *published > state.seq)
	{
		// The server has edits made under this name that are not here, so
		// this is a copy from before them. Under the old name they would
		// look like this device's own, already known.
		log::info!("Database sync: this database is an older copy; it gets a new device ID");
		state.device = new_device()?;
	}
	let mut best = HashMap::<Key, Cell>::new();
	let mut mine = HashMap::<Key, (Cell, i64)>::new();
	for Published {
		device,
		seq,
		key,
		cell,
	} in published
	{
		if device == state.device {
			mine.insert(key.clone(), (cell.clone(), seq));
		}
		match best.get(&key) {
			Some(current) if current.rank() >= cell.rank() => {}
			_ => {
				best.insert(key, cell);
			}
		}
	}

	// An edit not sent before the upgrade wins over a deletion from before it.
	for ((table, key, field), cell) in &legacy {
		if field == EXISTS && !alive(cell.life) {
			tx.execute(
				"UPDATE zenosyne_sync_cells SET life=?3+1,hlc=max(hlc,?4) WHERE table_name=?1 AND row_key=?2 AND life<?3
				 AND (SELECT hlc FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2 AND field='')=?4
				 AND (SELECT life FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2 AND field='')%2=1",
				params![table, key, cell.life, UNSENT],
			)
			.map_err(other)?;
		}
	}

	let known: HashSet<Key> = best
		.keys()
		.cloned()
		.chain(legacy.iter().map(|(key, _)| key.clone()))
		.collect();
	let known_rows: HashSet<(&str, &str)> = known
		.iter()
		.map(|(table, key, _)| (table.as_str(), key.as_str()))
		.collect();
	let mut dropped = BTreeSet::<Row>::new();
	for (key, cell, _) in all_cells(tx)? {
		if cell.hlc == BASELINE
			&& known_rows.contains(&(key.0.as_str(), key.1.as_str()))
			&& !known.contains(&key)
		{
			tx.execute(
				"DELETE FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2 AND field=?3",
				[&key.0, &key.1, &key.2],
			)
			.map_err(other)?;
			dropped.insert((key.0, key.1));
		}
	}

	let incoming = legacy
		.into_iter()
		.chain(best.iter().map(|(key, cell)| (key.clone(), cell.clone())))
		.collect();
	let mut merged = merge(tx, &state.device, incoming)?;
	merged.rows.append(&mut dropped);

	// From here on `seq` is about this server.
	let sent = server.get(&state.device).copied().unwrap_or(0);
	state.seq = state.seq.max(sent);
	state.pushed = sent;
	state.server = Some(url.to_owned());
	tx.execute_batch("DELETE FROM zenosyne_sync_retired; DELETE FROM zenosyne_sync_peers;")
		.map_err(other)?;
	for (key, cell, old) in all_cells(tx)? {
		let seq = match mine.remove(&key) {
			Some((published, seq)) if published.rank() == cell.rank() => Some(seq),
			published => {
				let there = best
					.get(&key)
					.is_some_and(|best| best.rank() >= cell.rank());
				if there && published.is_some() {
					retire(tx, &key.0, &key.1, &key.2)?;
				}
				(!there).then(|| {
					state.seq += 1;
					state.seq
				})
			}
		};
		if seq != old {
			tx.prepare_cached(
				"UPDATE zenosyne_sync_cells SET seq=?4 WHERE table_name=?1 AND row_key=?2 AND field=?3",
			)
			.and_then(|mut statement| statement.execute(params![key.0, key.1, key.2, seq]))
			.map_err(other)?;
		}
	}
	// Published once, but not even kept here any more.
	for (table, key, field) in mine.into_keys() {
		retire(tx, &table, &key, &field)?;
	}
	save_state(tx, state)?;
	Ok(merged)
}

fn cells_where(
	db: &Connection,
	condition: &str,
	parameters: impl rusqlite::Params,
) -> io::Result<Vec<(Key, Cell, Option<i64>)>> {
	db.prepare(&format!(
		"SELECT table_name,row_key,field,life,hlc,value,seen,seq FROM zenosyne_sync_cells {condition}"
	))
	.and_then(|mut query| {
		query
			.query_map(parameters, |row| {
				Ok((
					(row.get(0)?, row.get(1)?, row.get(2)?),
					Cell {
						life: row.get(3)?,
						hlc: row.get(4)?,
						value: row.get(5)?,
						seen: parse_seen(row.get::<_, Option<String>>(6)?.as_deref()),
					},
					row.get(7)?,
				))
			})?
			.collect()
	})
	.map_err(other)
}

fn all_cells(db: &Connection) -> io::Result<Vec<(Key, Cell, Option<i64>)>> {
	cells_where(db, "", [])
}

/// What the server does not have yet.
#[derive(Debug, Default)]
pub(crate) struct Outgoing {
	pub device: String,
	/// The last `seq` in `cells`, or the last one sent before.
	pub seq: i64,
	pub cells: Vec<(Key, Cell, i64)>,
	/// Cells to delete, replaced by another device's.
	pub retired: Vec<Key>,
}

impl Outgoing {
	pub(crate) fn is_empty(&self) -> bool {
		self.cells.is_empty() && self.retired.is_empty()
	}

	/// The rows being sent.
	pub(crate) fn rows(&self) -> BTreeSet<Row> {
		self.cells
			.iter()
			.map(|((table, key, _), ..)| (table.clone(), key.clone()))
			.collect()
	}
}

pub(crate) fn outgoing(path: &Path) -> io::Result<Outgoing> {
	let db = open(path)?;
	let state = state(&db)?;
	let cells: Vec<_> = cells_where(&db, "WHERE seq>?1 ORDER BY seq", [state.pushed])?
		.into_iter()
		.filter_map(|(key, cell, seq)| Some((key, cell, seq?)))
		.collect();
	let retired = db
		.prepare(
			"SELECT table_name,row_key,field FROM zenosyne_sync_retired r WHERE NOT EXISTS
			 (SELECT 1 FROM zenosyne_sync_cells c WHERE c.table_name=r.table_name AND c.row_key=r.row_key AND c.field=r.field AND c.seq IS NOT NULL)",
		)
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
				.collect()
		})
		.map_err(other)?;
	Ok(Outgoing {
		device: state.device,
		seq: state.seq,
		cells,
		retired,
	})
}

/// Records that `sent` reached the server.
pub(crate) fn sent(path: &Path, sent: &Outgoing) -> io::Result<()> {
	let db = open(path)?;
	let tx = Transaction::new_unchecked(&db, TransactionBehavior::Immediate).map_err(other)?;
	tx.execute(
		"UPDATE zenosyne_sync_state SET pushed=?1 WHERE singleton=1 AND device=?2",
		params![sent.seq, sent.device],
	)
	.map_err(other)?;
	for (table, key, field) in &sent.retired {
		tx.execute(
			"DELETE FROM zenosyne_sync_retired WHERE table_name=?1 AND row_key=?2 AND field=?3",
			[table, key, field],
		)
		.map_err(other)?;
	}
	// Retired and then published again before it was deleted: nothing to do.
	tx.execute(
		"DELETE FROM zenosyne_sync_retired WHERE EXISTS
		 (SELECT 1 FROM zenosyne_sync_cells c WHERE c.table_name=zenosyne_sync_retired.table_name
		  AND c.row_key=zenosyne_sync_retired.row_key AND c.field=zenosyne_sync_retired.field AND c.seq IS NOT NULL)",
		[],
	)
	.map_err(other)?;
	tx.commit().map_err(other)
}

/// How many rows have changes the server does not have.
pub(crate) fn unsent(db: &Connection) -> rusqlite::Result<i64> {
	db.query_row(
		"SELECT count(*) FROM (SELECT table_name,row_key FROM zenosyne_sync_dirty UNION
		 SELECT table_name,row_key FROM zenosyne_sync_cells WHERE seq>(SELECT pushed FROM zenosyne_sync_state WHERE singleton=1))",
		[],
		|row| row.get(0),
	)
}

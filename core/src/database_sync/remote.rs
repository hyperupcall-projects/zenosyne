//! The server side of sync: two tables, reached through a local Turso replica.
//!
//! `zenosyne_changes_v2` holds every device's cells, `zenosyne_devices_v2` the
//! last `seq` each device published. Both are keyed by device, and a device
//! only ever writes its own rows. Turso settles two pushes of one row by
//! keeping the last, so sharing rows would let a device that was offline
//! overwrite newer data; this way there is never anything to settle.
use std::io;

use super::cells::{Cell, Key};
use super::legacy::{self, NativeRow, journal::Edit};
use super::store::{Devices, Incoming, Outgoing, Plan, Published, other, parse_seen};
use crate::relational::TABLES;

const CHANGES: &str = "zenosyne_changes_v2";
const DEVICES: &str = "zenosyne_devices_v2";

/// The history of the old format, under the project's names over time.
const HISTORY: [&str; 3] = [
	"zenosyne_revisions_v1",
	"timeparagon_revisions_v1",
	"timeslay_revisions_v1",
];
/// Marks a server whose habits and logs are in tables of their own.
const CUTOVER: [&str; 2] = [
	"zenosyne_relational_cutover",
	"timeparagon_relational_cutover",
];

/// A record in the old history that older builds cannot read. They stop
/// there, reporting a sync error and keeping their edits, instead of carrying
/// on in tables nobody else reads any more.
const STOP_ID: &str = "zenosyne-upgrade-required";
const STOP: &str = "This sync server moved to a newer format. Update Zenosyne on this device.";

async fn execute(
	conn: &turso::Connection,
	sql: &str,
	values: Vec<turso::Value>,
) -> io::Result<u64> {
	conn.execute(sql, values).await.map_err(other)
}

fn text(value: impl Into<String>) -> turso::Value {
	turso::Value::Text(value.into())
}

fn optional(value: Option<String>) -> turso::Value {
	value.map_or(turso::Value::Null, turso::Value::Text)
}

/// Creates the tables. Idempotent.
pub(super) async fn install(conn: &turso::Connection) -> io::Result<()> {
	for sql in [
		format!(
			"CREATE TABLE IF NOT EXISTS {CHANGES}(device TEXT NOT NULL,table_name TEXT NOT NULL,row_key TEXT NOT NULL,field TEXT NOT NULL,life INTEGER NOT NULL,hlc INTEGER NOT NULL,value TEXT,seen TEXT,seq INTEGER NOT NULL,PRIMARY KEY(device,table_name,row_key,field))"
		),
		format!("CREATE INDEX IF NOT EXISTS {CHANGES}_seq ON {CHANGES}(device,seq)"),
		format!(
			"CREATE TABLE IF NOT EXISTS {DEVICES}(device TEXT PRIMARY KEY,seq INTEGER NOT NULL)"
		),
	] {
		execute(conn, &sql, Vec::new()).await?;
	}
	Ok(())
}

async fn has_table(conn: &turso::Connection, name: &str) -> io::Result<bool> {
	let mut rows = conn
		.query(
			"SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1",
			[name],
		)
		.await
		.map_err(other)?;
	Ok(rows.next().await.map_err(other)?.is_some())
}

/// How far each device has published, asked of the server at `url` itself
/// rather than of the replica. `None` when its answer cannot be understood.
pub(super) fn ask(url: &str) -> io::Result<Option<Devices>> {
	let base = match url.split_once("://") {
		Some(("libsql" | "turso", rest)) => format!("https://{rest}"),
		_ => url.to_owned(),
	};
	let agent: ureq::Agent = ureq::Agent::config_builder()
		.timeout_global(Some(std::time::Duration::from_secs(15)))
		.http_status_as_error(false)
		.build()
		.into();
	let question = serde_json::json!({"requests": [{"type": "execute", "stmt": {
		"sql": format!("SELECT device,seq FROM {DEVICES}"), "want_rows": true,
	}}]});
	let answer: serde_json::Value = agent
		.post(format!("{}/v2/pipeline", base.trim_end_matches('/')))
		.send_json(question)
		.map_err(other)?
		.body_mut()
		.read_json()
		.unwrap_or_default();
	Ok(read_answer(&answer))
}

fn read_answer(answer: &serde_json::Value) -> Option<Devices> {
	let error = answer.pointer("/results/0/error/message");
	if error.is_some_and(|message| message.to_string().contains("no such table")) {
		return Some(Devices::new());
	}
	answer
		.pointer("/results/0/response/result/rows")?
		.as_array()?
		.iter()
		.map(|row| {
			let device = row.pointer("/0/value")?.as_str()?.to_owned();
			// Integers are sent as text, for readers that only have doubles.
			let seq = row.pointer("/1/value")?;
			let seq = seq.as_i64().or_else(|| seq.as_str()?.parse().ok())?;
			Some((device, seq))
		})
		.collect()
}

/// How far each device has published.
pub(super) async fn devices(conn: &turso::Connection) -> io::Result<Devices> {
	let mut rows = conn
		.query(&format!("SELECT device,seq FROM {DEVICES}"), ())
		.await
		.map_err(other)?;
	let mut devices = Devices::new();
	while let Some(row) = rows.next().await.map_err(other)? {
		devices.insert(row.get(0).map_err(other)?, row.get(1).map_err(other)?);
	}
	Ok(devices)
}

/// Reads what `plan` asks for, and the old formats when nothing has been
/// published in this one yet.
pub(super) async fn fetch(
	conn: &turso::Connection,
	server: Devices,
	plan: &Plan,
) -> io::Result<Incoming> {
	let mut published = Vec::new();
	for (device, after) in &plan.after {
		let up_to = server.get(device).copied().unwrap_or(0);
		let mut rows = conn
			.query(
				&format!(
					"SELECT table_name,row_key,field,life,hlc,value,seen,seq FROM {CHANGES} WHERE device=?1 AND seq>?2 AND seq<=?3"
				),
				(device.clone(), *after, up_to),
			)
			.await
			.map_err(other)?;
		while let Some(row) = rows.next().await.map_err(other)? {
			let get = |index| row.get::<String>(index).map_err(other);
			let key: Key = (get(0)?, get(1)?, get(2)?);
			let seen: Option<String> = row.get(6).map_err(other)?;
			published.push(Published {
				device: device.clone(),
				seq: row.get(7).map_err(other)?,
				key,
				cell: Cell {
					life: row.get(3).map_err(other)?,
					hlc: row.get(4).map_err(other)?,
					value: row.get(5).map_err(other)?,
					seen: parse_seen(seen.as_deref()),
				},
			});
		}
	}
	let legacy = if plan.join && server.is_empty() {
		legacy(conn).await?
	} else {
		Vec::new()
	};
	Ok(Incoming {
		server,
		published,
		legacy,
	})
}

/// Publishes `outgoing` in the local replica. One transaction, so that no
/// device ever sees part of it.
pub(super) async fn publish(conn: &turso::Connection, outgoing: &Outgoing) -> io::Result<()> {
	execute(conn, "BEGIN IMMEDIATE", Vec::new()).await?;
	match write(conn, outgoing).await {
		Ok(()) => execute(conn, "COMMIT", Vec::new()).await.map(|_| ()),
		Err(error) => {
			let _ = execute(conn, "ROLLBACK", Vec::new()).await;
			Err(error)
		}
	}
}

async fn write(conn: &turso::Connection, outgoing: &Outgoing) -> io::Result<()> {
	let device = || text(outgoing.device.as_str());
	for (table, key, field) in &outgoing.retired {
		execute(
			conn,
			&format!(
				"DELETE FROM {CHANGES} WHERE device=?1 AND table_name=?2 AND row_key=?3 AND field=?4"
			),
			vec![
				device(),
				text(table.as_str()),
				text(key.as_str()),
				text(field.as_str()),
			],
		)
		.await?;
	}
	let first = !devices(conn).await?.contains_key(&outgoing.device);
	// Not upserts: with change capture on, as the sync engine sets it, turso
	// 0.8.3 misread a row that ON CONFLICT DO UPDATE changed the size of.
	let mut update = conn
		.prepare(&format!(
			"UPDATE {CHANGES} SET life=?5,hlc=?6,value=?7,seen=?8,seq=?9 WHERE device=?1 AND table_name=?2 AND row_key=?3 AND field=?4"
		))
		.await
		.map_err(other)?;
	let mut insert = conn
		.prepare(&format!(
			"INSERT INTO {CHANGES}(device,table_name,row_key,field,life,hlc,value,seen,seq) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)"
		))
		.await
		.map_err(other)?;
	for ((table, key, field), cell, seq) in &outgoing.cells {
		let values = || {
			vec![
				device(),
				text(table.as_str()),
				text(key.as_str()),
				text(field.as_str()),
				turso::Value::Integer(cell.life),
				turso::Value::Integer(cell.hlc),
				optional(cell.value.clone()),
				optional((!cell.seen.is_empty()).then(|| serde_json::json!(cell.seen).to_string())),
				turso::Value::Integer(*seq),
			]
		};
		if first || update.execute(values()).await.map_err(other)? == 0 {
			insert.execute(values()).await.map_err(other)?;
		}
	}
	// Last, so that whoever sees it sees everything before it.
	let seq = turso::Value::Integer(outgoing.seq);
	let sql = if first {
		format!("INSERT INTO {DEVICES}(device,seq) VALUES(?1,?2)")
	} else {
		format!("UPDATE {DEVICES} SET seq=?2 WHERE device=?1")
	};
	execute(conn, &sql, vec![device(), seq]).await?;
	retire(conn).await
}

/// Reads all that a server in the old formats holds.
async fn legacy(conn: &turso::Connection) -> io::Result<Vec<(Key, Cell)>> {
	let mut history = Vec::<Edit>::new();
	let mut known = std::collections::HashSet::new();
	for table in HISTORY {
		if !has_table(conn, table).await? {
			continue;
		}
		let mut rows = conn
			.query(&format!("SELECT id,payload FROM {table}"), ())
			.await
			.map_err(other)?;
		while let Some(row) = rows.next().await.map_err(other)? {
			let id: String = row.get(0).map_err(other)?;
			let payload: String = row.get(1).map_err(other)?;
			match serde_json::from_str::<Edit>(&payload) {
				Ok(edit) => {
					if known.insert(edit.id.clone()) {
						history.push(edit);
					}
				}
				Err(_) if id == STOP_ID => {}
				Err(error) => {
					log::warn!("a damaged record of the old history was left out: {error}")
				}
			}
		}
	}
	let mut cutover = false;
	for table in CUTOVER {
		if has_table(conn, table).await? {
			let mut rows = conn
				.query(&format!("SELECT 1 FROM {table}"), ())
				.await
				.map_err(other)?;
			cutover |= rows.next().await.map_err(other)?.is_some();
		}
	}
	let native = if cutover {
		Some(native_rows(conn).await?)
	} else {
		None
	};
	legacy::cells(history, native)
}

/// The rows of the row-by-row format.
async fn native_rows(conn: &turso::Connection) -> io::Result<Vec<NativeRow>> {
	let mut result = Vec::new();
	for (index, table) in TABLES.iter().enumerate() {
		if !has_table(conn, table.name).await? {
			continue;
		}
		let mut rows = conn
			.query(
				&format!("SELECT {},sync_deleted FROM {}", table.names(), table.name),
				(),
			)
			.await
			.map_err(other)?;
		while let Some(row) = rows.next().await.map_err(other)? {
			let values = table
				.columns
				.iter()
				.enumerate()
				.map(|(column, (_, ty))| {
					Ok(match row.get_value(column).map_err(other)? {
						turso::Value::Null => serde_json::Value::Null,
						turso::Value::Integer(n) if ty.starts_with("BOOLEAN") => (n != 0).into(),
						turso::Value::Integer(n) => n.into(),
						turso::Value::Real(n) => serde_json::json!(n),
						turso::Value::Text(text) => text.into(),
						turso::Value::Blob(_) => {
							return Err(other("unexpected blob in a typed row"));
						}
					})
				})
				.collect::<io::Result<Vec<_>>>()?;
			let deleted = row.get::<i64>(table.columns.len()).map_err(other)? != 0;
			result.push((index, values, deleted));
		}
	}
	Ok(result)
}

/// Stops builds that only know the old formats from using a server that has
/// moved on. Its old tables are kept, as they were at the move.
///
/// Such a build reads the whole history when the cutover marker is missing,
/// and fails on a record it cannot parse before it sends anything.
async fn retire(conn: &turso::Connection) -> io::Result<()> {
	if !has_table(conn, HISTORY[0]).await? {
		return Ok(());
	}
	let mut rows = conn
		.query(
			&format!("SELECT 1 FROM {} WHERE id=?1", HISTORY[0]),
			[STOP_ID],
		)
		.await
		.map_err(other)?;
	let done = rows.next().await.map_err(other)?.is_some();
	drop(rows);
	if done {
		return Ok(());
	}
	execute(
		conn,
		&format!("INSERT INTO {}(id,payload) VALUES(?1,?2)", HISTORY[0]),
		vec![text(STOP_ID), text(STOP)],
	)
	.await?;
	for table in CUTOVER {
		if has_table(conn, table).await? {
			execute(conn, &format!("DELETE FROM {table}"), Vec::new()).await?;
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	#[test]
	fn the_servers_answer_is_read_and_anything_else_is_no_answer() {
		let rows = |rows: serde_json::Value| {
			json!({"baton": null, "results": [{"type": "ok", "response": {"type": "execute",
				"result": {"cols": [], "rows": rows}}}]})
		};
		let some = rows(json!([
			[{"type": "text", "value": "a"}, {"type": "integer", "value": "12"}],
			[{"type": "text", "value": "b"}, {"type": "integer", "value": 0}],
		]));
		let devices: Devices = [("a".to_owned(), 12), ("b".to_owned(), 0)].into();
		assert_eq!(read_answer(&some), Some(devices));
		assert_eq!(read_answer(&rows(json!([]))), Some(Devices::new()));
		let error =
			|message: &str| json!({"results": [{"type": "error", "error": {"message": message}}]});
		let empty = error("Parse error: no such table: zenosyne_devices_v2");
		assert_eq!(read_answer(&empty), Some(Devices::new()));
		for answer in [error("busy"), json!(null), rows(json!([[{"value": 1}]]))] {
			assert_eq!(read_answer(&answer), None);
		}
	}
}

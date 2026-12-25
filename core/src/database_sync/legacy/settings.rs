//! The settings tables that held one collection each, retired at schema 10.
//!
//! Each of their rows is now a `settings` row, named the way
//! `settings::mapping` names that item (`places:[17]` became
//! `travel.places/17`). Edits not sent yet can still use the old names.

use std::io;

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::Edit;
use crate::database_sync::store::other;
use crate::settings::mapping::item_name;

/// A retired table: its primary key, and what its rows are named now.
struct Retired {
	table: &'static str,
	key: &'static [&'static str],
	/// The name of a row is this followed by its key, as `item_name` joins it.
	prefix: &'static str,
}

const RETIRED: [Retired; 9] = [
	Retired {
		table: "calendar_sources",
		key: &["id"],
		prefix: "calendar.sources/",
	},
	Retired {
		table: "sleep_schedule",
		key: &["weekday"],
		prefix: "calendar.sleep_schedule/",
	},
	Retired {
		table: "sleep_schedule_changes",
		key: &["from_date"],
		prefix: "calendar.sleep_schedule_changes/",
	},
	Retired {
		table: "weekly_task_order",
		key: &["day"],
		prefix: "calendar.weekly_task_order/",
	},
	Retired {
		table: "places",
		key: &["id"],
		prefix: "travel.places/",
	},
	Retired {
		table: "event_places",
		key: &["event_id"],
		prefix: "travel.event_places/",
	},
	Retired {
		table: "travel_modes",
		key: &["from_place", "to_place"],
		prefix: "travel.modes/",
	},
	Retired {
		table: "travel_routes",
		key: &["from_place", "to_place", "mode"],
		prefix: "travel.routes/",
	},
	// Each kind of reminder is an ordinary setting.
	Retired {
		table: "reminders",
		key: &["category"],
		prefix: "reminders.",
	},
];

/// Columns of the retired tables that held JSON.
const JSON_COLUMNS: [&str; 2] = ["cards", "sound"];

/// A retired row, as the journal holds it, in the shape `settings::mapping`
/// gives the same item. Integers stood for flags.
fn value(table: &str, row: &Map<String, Value>) -> Value {
	let get = |name: &str| row.get(name).cloned().unwrap_or(Value::Null);
	let flag = |name: &str| {
		row.get(name).is_some_and(|value| {
			value
				.as_i64()
				.map_or(value == &Value::Bool(true), |n| n != 0)
		})
	};
	let renamed = |fields: &[(&str, &str)]| -> Value {
		let fields = fields
			.iter()
			.filter_map(|(name, column)| Some(((*name).to_owned(), row.get(*column)?.clone())));
		Value::Object(fields.collect())
	};
	match table {
		"calendar_sources" => {
			json!({"hidden": flag("hidden"), "position": get("position"), "color": get("color")})
		}
		"sleep_schedule" => renamed(&[("bedtime", "bedtime"), ("wakeup", "wakeup")]),
		"sleep_schedule_changes" => json!({
			"from": get("from_date"),
			"previous": {"bedtime": get("previous_bedtime"), "wakeup": get("previous_wakeup")},
			"times": {"bedtime": get("bedtime"), "wakeup": get("wakeup")},
		}),
		"weekly_task_order" => get("cards"),
		"places" => {
			let mut place = renamed(&[
				("id", "id"),
				("name", "name"),
				("address", "address"),
				("place_id", "provider_id"),
				("lat", "lat"),
				("lng", "lng"),
			]);
			if flag("favorite") {
				place["favorite"] = true.into();
			}
			place
		}
		"event_places" => get("place_id"),
		"travel_modes" => renamed(&[("from", "from_place"), ("to", "to_place"), ("mode", "mode")]),
		"travel_routes" => renamed(&[
			("from", "from_place"),
			("to", "to_place"),
			("mode", "mode"),
			("seconds", "seconds"),
			("meters", "meters"),
		]),
		"reminders" => json!({"enabled": flag("enabled"),
            "minutes_before": get("minutes_before"), "sound": get("sound")}),
		_ => unreachable!("only retired tables are translated"),
	}
}

impl Retired {
	fn name(&self, key: &[Value]) -> String {
		format!("{}{}", self.prefix, item_name(key))
	}

	/// A journaled row of this table as the `settings` row `name`. Text that
	/// is not a row is kept as it is, for sync to report as it always has.
	fn row(&self, name: &str, text: &str) -> String {
		match serde_json::from_str::<Map<String, Value>>(text) {
			Ok(row) => json!({"key": name, "value": value(self.table, &row)}).to_string(),
			Err(_) => text.to_owned(),
		}
	}
}

/// `edit` renamed and reshaped for `settings`, when it is an edit to a row
/// of a retired table.
pub(super) fn translate(edit: &Edit) -> Option<Edit> {
	let (table, key) = edit.document.split_once(':')?;
	let retired = RETIRED.iter().find(|retired| retired.table == table)?;
	let key: Vec<Value> = serde_json::from_str(key).ok()?;
	if key.len() != retired.key.len() {
		return None;
	}
	let name = retired.name(&key);
	let row = |text: &Option<String>| text.as_deref().map(|text| retired.row(&name, text));
	Some(Edit {
		document: format!("settings:{}", json!([name])),
		before: row(&edit.before),
		after: row(&edit.after),
	})
}

/// Moves the rows of `retired` into `settings` and drops the table.
fn move_rows(tx: &Connection, retired: &Retired) -> io::Result<()> {
	let columns: Vec<String> = tx
		.prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
		.and_then(|mut query| {
			query
				.query_map([retired.table], |row| row.get(0))?
				.collect()
		})
		.map_err(other)?;
	let object = columns
		.iter()
		.map(|column| {
			if JSON_COLUMNS.contains(&column.as_str()) {
				// Refuse a damaged cell rather than dropping its only original
				// when the retired table is removed. The transaction can retry
				// after the data has been repaired.
				format!("'{column}',json({column})")
			} else {
				format!("'{column}',{column}")
			}
		})
		.collect::<Vec<_>>()
		.join(",");
	let rows: Vec<(String, String)> = tx
		.prepare(&format!(
			"SELECT json_array({}), json_object({object}) FROM {}",
			retired.key.join(","),
			retired.table
		))
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
				.collect()
		})
		.map_err(other)?;
	for (key, row) in rows {
		let key: Vec<Value> = serde_json::from_str(&key).map_err(other)?;
		let row: Map<String, Value> = serde_json::from_str(&row).map_err(other)?;
		tx.execute(
			"INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
			params![retired.name(&key), value(retired.table, &row).to_string()],
		)
		.map_err(other)?;
	}
	tx.execute_batch(&format!("DROP TABLE {};", retired.table))
		.map_err(other)
}

/// Moves any retired table's rows into `settings`, inside the caller's
/// transaction and before the rows there are watched. Idempotent.
pub(super) fn move_tables(tx: &Connection) -> io::Result<()> {
	for retired in &RETIRED {
		if super::exists(tx, retired.table)? {
			move_rows(tx, retired)?;
			log::info!("moved the settings table {} into settings", retired.table);
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::database_sync::store::open;
	use crate::database_sync::tests::{Server, as_old_format, database};
	use std::path::Path;

	/// The rows of the retired tables, as their journals held them, that hold
	/// the settings of `settings::mapping`'s sample.
	fn old_rows() -> Vec<(&'static str, Value, Value)> {
		vec![
			(
				"calendar_sources",
				json!(["work"]),
				json!({"id": "work", "hidden": 1, "position": 1, "color": null}),
			),
			(
				"calendar_sources",
				json!(["tasks:abc"]),
				json!({"id": "tasks:abc", "hidden": 1, "position": null, "color": "#112233"}),
			),
			(
				"calendar_sources",
				json!(["b"]),
				json!({"id": "b", "hidden": 0, "position": 0, "color": null}),
			),
			(
				"calendar_sources",
				json!(["cal@group.calendar.google.com"]),
				json!({"id": "cal@group.calendar.google.com", "hidden": 0, "position": null,
					"color": "#445566"}),
			),
			(
				"sleep_schedule",
				json!([0]),
				json!({"weekday": 0, "bedtime": "23:00:00", "wakeup": "07:00:00"}),
			),
			(
				"sleep_schedule_changes",
				json!(["2026-11-10"]),
				json!({"from_date": "2026-11-10", "previous_bedtime": "00:00:00",
					"previous_wakeup": "08:00:00", "bedtime": "23:00:00", "wakeup": "07:00:00"}),
			),
			(
				"weekly_task_order",
				json!(["2026-11-10"]),
				json!({"day": "2026-11-10", "cards": ["x", "y"]}),
			),
			(
				"places",
				json!([1730000000000_u64]),
				json!({"id": 1730000000000_u64, "name": "Home", "address": "1 Main St",
					"provider_id": "mapbox-1", "lat": 1.5, "lng": 2.5, "favorite": 1}),
			),
			(
				"event_places",
				json!(["standup_20261110T090000Z"]),
				json!({"event_id": "standup_20261110T090000Z", "place_id": 1730000000000_u64}),
			),
			(
				"travel_modes",
				json!([1, 2]),
				json!({"from_place": 1, "to_place": 2, "mode": "car"}),
			),
			(
				"travel_routes",
				json!([1, 2, "car"]),
				json!({"from_place": 1, "to_place": 2, "mode": "car", "seconds": 600,
					"meters": 5000}),
			),
			(
				"reminders",
				json!(["events"]),
				json!({"category": "events", "enabled": 0, "minutes_before": 15,
					"sound": {"kind": "tone", "tone": "bell"}}),
			),
		]
	}
	fn old_edit(table: &str, key: &Value, row: &Value) -> Edit {
		Edit {
			document: format!("{table}:{key}"),
			before: None,
			after: Some(row.to_string()),
		}
	}
	#[test]
	fn translated_rows_are_what_saving_the_same_settings_stores() {
		let translated: std::collections::BTreeMap<String, Value> = old_rows()
			.iter()
			.map(|(table, key, row)| {
				let edit = translate(&old_edit(table, key, row)).unwrap();
				let row: Value = serde_json::from_str(edit.after.as_ref().unwrap()).unwrap();
				let name = row["key"].as_str().unwrap().to_owned();
				assert_eq!(edit.document, format!("settings:{}", json!([name])));
				(name, row["value"].clone())
			})
			.collect();
		let saved: std::collections::BTreeMap<String, Value> =
			crate::settings::mapping::rows(&crate::settings::mapping::tests::sample())
				.into_iter()
				.filter(|((_, key), _)| key.contains('/') || key == "reminders.events")
				.map(|((_, key), value)| (key, value))
				.collect();
		assert_eq!(translated, saved);
	}
	const OLD_TABLES: &str = "
		CREATE TABLE calendar_sources (id TEXT PRIMARY KEY, hidden INTEGER NOT NULL DEFAULT 0, position INTEGER, color TEXT);
		CREATE TABLE sleep_schedule (weekday INTEGER PRIMARY KEY CHECK (weekday BETWEEN 0 AND 6), bedtime TEXT NOT NULL, wakeup TEXT NOT NULL);
		CREATE TABLE sleep_schedule_changes (from_date TEXT PRIMARY KEY, previous_bedtime TEXT NOT NULL, previous_wakeup TEXT NOT NULL, bedtime TEXT NOT NULL, wakeup TEXT NOT NULL);
		CREATE TABLE weekly_task_order (day TEXT PRIMARY KEY, cards TEXT NOT NULL);
		CREATE TABLE places (id INTEGER PRIMARY KEY, name TEXT NOT NULL, address TEXT NOT NULL DEFAULT '', provider_id TEXT NOT NULL DEFAULT '', lat REAL NOT NULL, lng REAL NOT NULL, favorite INTEGER NOT NULL DEFAULT 0);
		CREATE TABLE event_places (event_id TEXT PRIMARY KEY, place_id INTEGER NOT NULL);
		CREATE TABLE travel_modes (from_place INTEGER NOT NULL, to_place INTEGER NOT NULL, mode TEXT NOT NULL, PRIMARY KEY (from_place, to_place));
		CREATE TABLE travel_routes (from_place INTEGER NOT NULL, to_place INTEGER NOT NULL, mode TEXT NOT NULL, seconds INTEGER NOT NULL, meters INTEGER NOT NULL, PRIMARY KEY (from_place, to_place, mode));
		CREATE TABLE reminders (category TEXT PRIMARY KEY, enabled INTEGER NOT NULL, minutes_before INTEGER NOT NULL, sound TEXT NOT NULL);";

	/// A schema 9 file: the retired tables with their rows, every row
	/// journaled and on the server already.
	fn old_file(path: &Path) {
		let db = open(path).unwrap();
		as_old_format(&db);
		db.execute_batch(OLD_TABLES).unwrap();
		for (index, (table, key, row)) in old_rows().into_iter().enumerate() {
			let row = row.as_object().unwrap();
			let names: Vec<&str> = row.keys().map(String::as_str).collect();
			let values: Vec<rusqlite::types::Value> = row
				.values()
				.map(|value| match value {
					Value::Null => rusqlite::types::Value::Null,
					Value::String(text) => rusqlite::types::Value::Text(text.clone()),
					Value::Number(number) if number.is_f64() => {
						rusqlite::types::Value::Real(number.as_f64().unwrap())
					}
					Value::Number(number) => {
						rusqlite::types::Value::Integer(number.as_i64().unwrap())
					}
					other => rusqlite::types::Value::Text(other.to_string()),
				})
				.collect();
			let placeholders: Vec<String> = (1..=names.len()).map(|n| format!("?{n}")).collect();
			db.execute(
				&format!(
					"INSERT INTO {table}({}) VALUES({})",
					names.join(","),
					placeholders.join(",")
				),
				rusqlite::params_from_iter(values),
			)
			.unwrap();
			let edit = old_edit(table, &key, &Value::Object(row.clone()));
			db.execute(
				"INSERT INTO zenosyne_sync_edits VALUES(?1,?2,NULL,?3,2,1)",
				params![format!("old-{index}"), edit.document, edit.after],
			)
			.unwrap();
		}
		db.execute_batch("PRAGMA user_version=9;").unwrap();
	}
	#[test]
	fn a_damaged_legacy_cell_rolls_back_the_migration_and_can_be_repaired() {
		use crate::task_db::{Database, SCHEMA_VERSION};
		let (_directory, path) = database();
		old_file(&path);
		let connection = open(&path).unwrap();
		connection
			.execute("UPDATE reminders SET sound='damaged JSON'", [])
			.unwrap();
		assert!(Database::open(&path).is_err());
		for retired in &RETIRED {
			assert!(
				super::super::exists(&connection, retired.table).unwrap(),
				"{}",
				retired.table
			);
		}
		let raw: String = connection
			.query_row("SELECT sound FROM reminders", [], |r| r.get(0))
			.unwrap();
		assert_eq!(raw, "damaged JSON");
		let document: String = connection
			.query_row(
				"SELECT document FROM zenosyne_sync_edits WHERE id='old-7'",
				[],
				|r| r.get(0),
			)
			.unwrap();
		assert!(document.starts_with("places:"));
		let version: i64 = connection
			.query_row("PRAGMA user_version", [], |r| r.get(0))
			.unwrap();
		assert_eq!(version, 9);
		let copied: i64 = connection
			.query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
			.unwrap();
		assert_eq!(copied, 0);
		connection
			.execute(
				"UPDATE reminders SET sound=?1",
				[json!({"kind":"tone","tone":"bell"}).to_string()],
			)
			.unwrap();
		drop(Database::open(&path).unwrap());
		let version: i64 = connection
			.query_row("PRAGMA user_version", [], |r| r.get(0))
			.unwrap();
		assert_eq!(version, SCHEMA_VERSION);
		assert!(!super::super::exists(&connection, "reminders").unwrap());
	}
	#[test]
	fn the_retired_tables_move_into_settings_with_what_was_not_sent() {
		use crate::config::Config;
		let (_d, path) = database();
		old_file(&path);
		let db = open(&path).unwrap();
		// The place was renamed, under the old name of its row, and not sent.
		let (table, key, row) = &old_rows()[7];
		let mut before = row.clone();
		before["name"] = "House".into();
		db.execute(
			"INSERT INTO zenosyne_sync_edits VALUES('unsent',?1,?2,?3,3,0)",
			params![
				format!("{table}:{key}"),
				before.to_string(),
				row.to_string()
			],
		)
		.unwrap();
		drop(crate::task_db::Database::open(&path).unwrap());

		for retired in &RETIRED {
			assert!(
				!super::super::exists(&db, retired.table).unwrap(),
				"{}",
				retired.table
			);
		}
		let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
		let place = &config.travel.places[0];
		assert_eq!(
			(place.name.as_str(), place.place_id.as_str()),
			("Home", "mapbox-1")
		);
		assert!(place.favorite);
		assert_eq!(
			config.travel.event_places["standup_20261110T090000Z"],
			place.id
		);
		assert_eq!(config.travel.modes.len(), 1);
		assert_eq!(config.travel.routes[0].meters, 5000);
		assert_eq!(config.calendar.disabled, ["tasks:abc", "work"]);
		assert_eq!(config.calendar.source_order, ["b", "work"]);
		assert_eq!(config.calendar.task_colors.len(), 1);
		assert_eq!(config.calendar.calendar_colors.len(), 1);
		assert_eq!(
			config.calendar.sleep_schedule[0].bedtime.to_string(),
			"23:00:00"
		);
		assert_eq!(config.calendar.sleep_schedule_changes.len(), 1);
		assert_eq!(config.calendar.weekly_task_order["2026-11-10"], ["x", "y"]);
		assert_eq!(config.reminders.events.alarms[0].minutes_before, 15);
		assert!(!config.reminders.events.enabled);

		// The server has another name for it, and an address that is newer
		// than what this device had.
		let mut theirs = place.clone();
		theirs.name = "Campus".into();
		theirs.address = "2 Side St".into();
		let mut server = Server::with(|path| {
			crate::settings::update(path, |config: &mut Config| {
				config.travel.places = vec![theirs];
			})
			.unwrap();
		});
		server.settle(&[&path]);
		let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
		assert_eq!(config.travel.places.len(), 1);
		assert_eq!(config.travel.places[0].name, "Home");
		assert_eq!(config.travel.places[0].address, "2 Side St");
		assert!(config.travel.places[0].favorite);
	}
}

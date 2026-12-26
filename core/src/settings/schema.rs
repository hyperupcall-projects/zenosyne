//! The tables that hold the settings and the other synced rows, described once
//! for the code that reads and writes them and for database sync, which
//! replicates their rows.

use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, OptionalExtension, params_from_iter};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// How a column is kept, and how it appears in a row as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
	Text,
	/// Text holding JSON. Sync merges inside it field by field, as it does
	/// for documents.
	Json,
}

#[derive(Debug)]
pub(crate) struct Column {
	pub name: &'static str,
	pub kind: Kind,
}

#[derive(Debug)]
pub(crate) struct Table {
	pub name: &'static str,
	/// The primary key's columns, in order.
	pub key: &'static [&'static str],
	/// Every column, the key's first.
	pub columns: &'static [Column],
	/// Rows are shared between devices by database sync.
	pub synced: bool,
	/// What one row is called in the sync log, as in "3 setting edits".
	pub noun: &'static str,
}

const fn column(name: &'static str, kind: Kind) -> Column {
	Column { name, kind }
}

use Kind::{Json, Text};

/// Preferences, named `section.field`, and the items of collections, named
/// `section.field/item` (see `settings::mapping`). Only values that differ
/// from the built-in default are stored.
pub(crate) const SETTINGS: Table = Table {
	name: "settings",
	key: &["key"],
	columns: &[column("key", Text), column("value", Json)],
	synced: true,
	noun: "setting",
};

/// The same, for preferences that describe this device and stay on it.
pub(crate) const DEVICE_SETTINGS: Table = Table {
	name: "device_settings",
	key: &["key"],
	columns: &[column("key", Text), column("value", Json)],
	synced: false,
	noun: "device setting",
};

/// Every settings table.
pub(crate) const TABLES: [&Table; 2] = [&SETTINGS, &DEVICE_SETTINGS];

/// Creates the tables. Idempotent.
pub(crate) const CREATE: &str = "
    CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS device_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);";

/// Metadata for Markdown notes, keyed by the ID in their front matter.
pub(crate) const NOTES: Table = Table {
	name: "notes",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("color", Text),
		column("links", Json),
	],
	synced: true,
	noun: "note",
};

/// Zenosyne metadata for an individual calendar event or occurrence.
pub(crate) const EVENT_METADATA: Table = Table {
	name: "event_metadata",
	key: &["calendar_id", "event_id"],
	columns: &[
		column("calendar_id", Text),
		column("event_id", Text),
		column("hidden", Json),
	],
	synced: true,
	noun: "event metadata",
};

/// Something eaten. `food` is the food as it was then, as JSON, kept as text
/// so that sync treats it as one value: half of one device's record and half
/// of another's would be neither food (see `food::store`).
pub(crate) const FOOD_ENTRIES: Table = Table {
	name: "food_entries",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("date", Text),
		column("time", Text),
		column("meal", Text),
		column("food", Text),
		column("amount", Json),
		column("unit", Text),
	],
	synced: true,
	noun: "food entry",
};

/// An activity that burned energy.
pub(crate) const FOOD_WORKOUTS: Table = Table {
	name: "food_workouts",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("date", Text),
		column("time", Text),
		column("code", Text),
		column("name", Text),
		column("minutes", Json),
		column("kcal", Json),
	],
	synced: true,
	noun: "activity",
};

/// A drink of water.
pub(crate) const FOOD_DRINKS: Table = Table {
	name: "food_drinks",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("date", Text),
		column("time", Text),
		column("ml", Json),
	],
	synced: true,
	noun: "drink",
};

/// A timed fast. One without `ended_at` is running.
pub(crate) const FOOD_FASTS: Table = Table {
	name: "food_fasts",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("started_at", Text),
		column("minutes", Json),
		column("ended_at", Text),
	],
	synced: true,
	noun: "fast",
};

/// The person's own foods and recipes. `body` is JSON kept as text, like
/// `food_entries.food`.
pub(crate) const FOOD_LIBRARY: Table = Table {
	name: "food_library",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("kind", Text),
		column("body", Text),
	],
	synced: true,
	noun: "saved food",
};

/// The goals each recorded day had, so that a later change to the profile
/// leaves the past as it was.
pub(crate) const FOOD_DAYS: Table = Table {
	name: "food_days",
	key: &["date"],
	columns: &[column("date", Text), column("goals", Text)],
	synced: true,
	noun: "food goal",
};

/// Foods looked up on this device, so they are found again offline.
pub(crate) const FOOD_PRODUCTS: Table = Table {
	name: "food_products",
	key: &["code"],
	columns: &[
		column("code", Text),
		column("food", Text),
		column("used_at", Text),
	],
	synced: false,
	noun: "looked-up food",
};

/// What the Food Tracker keeps, `food_products` on this device only. Weights
/// are readings (see [`MEASUREMENT_READINGS`]).
pub(crate) const FOOD_TABLES: [&Table; 7] = [
	&FOOD_ENTRIES,
	&FOOD_WORKOUTS,
	&FOOD_DRINKS,
	&FOOD_FASTS,
	&FOOD_LIBRARY,
	&FOOD_DAYS,
	&FOOD_PRODUCTS,
];

/// A workout (see `fitness::store`). Its route is in [`FITNESS_TRACKS`].
pub(crate) const FITNESS_WORKOUTS: Table = Table {
	name: "fitness_workouts",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("activity", Text),
		column("started_at", Text),
		column("ended_at", Text),
		column("date", Text),
		column("active_ms", Json),
		column("distance_m", Json),
		column("energy_kcal", Json),
		column("ascent_m", Json),
		column("descent_m", Json),
		column("top_speed", Json),
		column("heart_mean", Json),
		column("heart_max", Json),
		column("repetitions", Json),
		column("comment", Text),
		column("origin", Text),
	],
	synced: true,
	noun: "workout",
};

/// Everything measured along a workout's way, as lists in JSON kept as text:
/// each is one value to sync.
pub(crate) const FITNESS_TRACKS: Table = Table {
	name: "fitness_tracks",
	key: &["workout"],
	columns: &[
		column("workout", Text),
		column("samples", Text),
		column("beats", Text),
		column("counts", Text),
		column("pauses", Text),
		column("marks", Text),
	],
	synced: true,
	noun: "route",
};

/// The person's own kinds of workout.
pub(crate) const FITNESS_ACTIVITIES: Table = Table {
	name: "fitness_activities",
	key: &["id"],
	columns: &[column("id", Text), column("body", Json)],
	synced: true,
	noun: "kind of workout",
};

/// Interval sets. `intervals` is JSON kept as text, as their order matters.
pub(crate) const FITNESS_INTERVALS: Table = Table {
	name: "fitness_intervals",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("name", Text),
		column("intervals", Text),
	],
	synced: true,
	noun: "interval set",
};

/// The steps a phone counted in a day, which only it writes.
pub(crate) const FITNESS_STEPS: Table = Table {
	name: "fitness_steps",
	key: &["device", "date"],
	columns: &[
		column("device", Text),
		column("date", Text),
		column("steps", Json),
		column("active_minutes", Json),
		column("windows", Text),
	],
	synced: true,
	noun: "step count",
};

/// Where this device sends copies of workouts by itself, and what is still to
/// be sent (see `fitness::export`).
pub(crate) const FITNESS_EXPORTS: Table = Table {
	name: "fitness_exports",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("target", Json),
		column("state", Json),
	],
	synced: false,
	noun: "automatic export",
};

/// What the Fitness Tracker keeps, `fitness_exports` on this device only.
pub(crate) const FITNESS_TABLES: [&Table; 6] = [
	&FITNESS_WORKOUTS,
	&FITNESS_TRACKS,
	&FITNESS_ACTIVITIES,
	&FITNESS_INTERVALS,
	&FITNESS_STEPS,
	&FITNESS_EXPORTS,
];

/// A measurement being followed: one series of numbers, whichever part of the
/// app they come from (see `metrics::followed`). `id` is the series' key, such
/// as `body.weight`, `fitness.distance` or `custom:<id>`. What it is called is
/// kept here too, so that a series outlives the habit or screen-time group it
/// was read from.
pub(crate) const MEASUREMENTS: Table = Table {
	name: "measurements",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("name", Text),
		column("unit", Text),
		column("kind", Text),
		column("better", Text),
	],
	synced: true,
	noun: "measurement",
};

/// A number written down at a moment, for a measurement that nothing else
/// records: a weight, a waist, a mood (see `metrics::store`). `value` is in
/// the measurement's own unit.
pub(crate) const MEASUREMENT_READINGS: Table = Table {
	name: "measurement_readings",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("measurement", Text),
		column("at", Text),
		column("value", Json),
		column("source", Text),
		column("note", Text),
	],
	synced: true,
	noun: "reading",
};

/// A rule a measurement is held against, whatever it is for (see
/// `metrics::rules`). An objective only names the rule it uses. The numbers to
/// reach are its [`MEASUREMENT_MILESTONES`].
pub(crate) const MEASUREMENT_RULES: Table = Table {
	name: "measurement_rules",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("measurement", Text),
		column("comparison", Text),
		column("unit", Text),
		column("period", Json),
		column("aggregate", Text),
		column("success", Json),
		column("started_at", Json),
	],
	synced: true,
	noun: "rule",
};

/// One number of a rule to reach, such as 200, then 190, then 180. Rows of
/// their own, so that two devices can each add one. Whether one is reached is
/// worked out from the measurement and never stored.
pub(crate) const MEASUREMENT_MILESTONES: Table = Table {
	name: "measurement_milestones",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("rule", Text),
		column("value", Json),
		column("other", Json),
		column("position", Json),
		column("added", Text),
	],
	synced: true,
	noun: "milestone",
};

/// The rule that marks a habit's days (see `metrics::habits`). Kept beside
/// the habits rather than in them, as most have none.
pub(crate) const HABIT_RULES: Table = Table {
	name: "habit_rules",
	key: &["habit"],
	columns: &[column("habit", Text), column("rule", Json)],
	synced: true,
	noun: "habit rule",
};

/// What a phone measured in a day, one row for the day, each app, website,
/// group and so on (see `screen_time::store`). `detail` is JSON kept as text:
/// only the phone that measured it writes it, always whole.
pub(crate) const SCREEN_TIME_USAGE: Table = Table {
	name: "screen_time_usage",
	key: &["device", "date", "kind", "subject"],
	columns: &[
		column("device", Text),
		column("date", Text),
		column("kind", Text),
		column("subject", Text),
		column("ms", Json),
		column("count", Json),
		column("detail", Text),
	],
	synced: true,
	noun: "screen time",
};

/// What the apps in [`SCREEN_TIME_USAGE`] are called, for devices that do not
/// have them.
pub(crate) const SCREEN_TIME_APPS: Table = Table {
	name: "screen_time_apps",
	key: &["package"],
	columns: &[column("package", Text), column("label", Text)],
	synced: true,
	noun: "app name",
};

/// A dashboard (see `dashboards`). `position` orders them.
pub(crate) const DASHBOARDS: Table = Table {
	name: "dashboards",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("name", Text),
		column("range", Text),
		column("position", Json),
	],
	synced: true,
	noun: "dashboard",
};

/// One widget of a dashboard. `body` holds what it shows and merges field by
/// field.
pub(crate) const DASHBOARD_WIDGETS: Table = Table {
	name: "dashboard_widgets",
	key: &["id"],
	columns: &[
		column("id", Text),
		column("dashboard", Text),
		column("position", Json),
		column("body", Json),
	],
	synced: true,
	noun: "dashboard widget",
};

/// Tables of app data rather than preferences: database sync replicates the
/// rows of the synced ones like the settings', but they are not part of
/// `Config`, so nothing that reads or saves settings looks at them.
pub(crate) const DATA_TABLES: [&Table; 24] = {
	let [a, b, c, d, e, f, g] = FOOD_TABLES;
	let [h, i, j, k, l, m] = FITNESS_TABLES;
	[
		&NOTES,
		&EVENT_METADATA,
		a,
		b,
		c,
		d,
		e,
		f,
		g,
		&MEASUREMENTS,
		&MEASUREMENT_READINGS,
		&MEASUREMENT_RULES,
		&MEASUREMENT_MILESTONES,
		&HABIT_RULES,
		&SCREEN_TIME_USAGE,
		&SCREEN_TIME_APPS,
		&DASHBOARDS,
		&DASHBOARD_WIDGETS,
		h,
		i,
		j,
		k,
		l,
		m,
	]
};

/// Creates [`DATA_TABLES`], and `sleep_nights`, the nights of sleep as Google
/// Calendar last had them (see `calendar::sleep::store`). Those stay on the
/// device: each one gets them from Google. So do `measurement_days`, the value
/// each day has of every measurement another part of the app records, and
/// `measurement_updates`, what those were last worked out from: each device
/// works them out from the records it shares (see `metrics::followed`).
/// Installed during versioned database
/// setup and sync enrollment. Idempotent to preserve rows from earlier lazy
/// setup.
pub(crate) const CREATE_DATA: &str = "
    CREATE TABLE IF NOT EXISTS notes (id TEXT PRIMARY KEY, color TEXT NOT NULL DEFAULT 'butter', links TEXT NOT NULL DEFAULT '[]');
    CREATE TABLE IF NOT EXISTS event_metadata (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, hidden TEXT NOT NULL DEFAULT 'false', PRIMARY KEY (calendar_id, event_id));
    CREATE TABLE IF NOT EXISTS sleep_nights (calendar_id TEXT NOT NULL, id TEXT NOT NULL, wake_date TEXT NOT NULL, start_at TEXT NOT NULL, end_at TEXT NOT NULL, event TEXT NOT NULL, PRIMARY KEY (calendar_id, id));
    CREATE TABLE IF NOT EXISTS food_entries (id TEXT PRIMARY KEY, date TEXT NOT NULL DEFAULT '', time TEXT NOT NULL DEFAULT '00:00:00', meal TEXT NOT NULL DEFAULT 'snack', food TEXT NOT NULL DEFAULT '{}', amount TEXT NOT NULL DEFAULT '0', unit TEXT NOT NULL DEFAULT 'g');
    CREATE INDEX IF NOT EXISTS food_entries_by_date ON food_entries (date);
    CREATE TABLE IF NOT EXISTS food_workouts (id TEXT PRIMARY KEY, date TEXT NOT NULL DEFAULT '', time TEXT NOT NULL DEFAULT '00:00:00', code TEXT NOT NULL DEFAULT '', name TEXT NOT NULL DEFAULT '', minutes TEXT NOT NULL DEFAULT '0', kcal TEXT NOT NULL DEFAULT '0');
    CREATE INDEX IF NOT EXISTS food_workouts_by_date ON food_workouts (date);
    CREATE TABLE IF NOT EXISTS food_drinks (id TEXT PRIMARY KEY, date TEXT NOT NULL DEFAULT '', time TEXT NOT NULL DEFAULT '00:00:00', ml TEXT NOT NULL DEFAULT '0');
    CREATE INDEX IF NOT EXISTS food_drinks_by_date ON food_drinks (date);
    CREATE TABLE IF NOT EXISTS food_fasts (id TEXT PRIMARY KEY, started_at TEXT NOT NULL DEFAULT '', minutes TEXT NOT NULL DEFAULT '0', ended_at TEXT);
    CREATE TABLE IF NOT EXISTS food_library (id TEXT PRIMARY KEY, kind TEXT NOT NULL DEFAULT 'food', body TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE IF NOT EXISTS food_days (date TEXT PRIMARY KEY, goals TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE IF NOT EXISTS food_products (code TEXT PRIMARY KEY, food TEXT NOT NULL DEFAULT '{}', used_at TEXT NOT NULL DEFAULT '');
    CREATE TABLE IF NOT EXISTS measurements (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', unit TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'level', better TEXT NOT NULL DEFAULT '');
    CREATE TABLE IF NOT EXISTS measurement_readings (id TEXT PRIMARY KEY, measurement TEXT NOT NULL DEFAULT '', at TEXT NOT NULL DEFAULT '', value TEXT NOT NULL DEFAULT '0', source TEXT NOT NULL DEFAULT 'manual', note TEXT NOT NULL DEFAULT '');
    CREATE INDEX IF NOT EXISTS measurement_readings_by_measurement ON measurement_readings (measurement, at);
    CREATE TABLE IF NOT EXISTS measurement_days (measurement TEXT NOT NULL, date TEXT NOT NULL, value REAL NOT NULL, partial INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (measurement, date)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS measurement_updates (measurement TEXT PRIMARY KEY, stamp TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS measurement_rules (id TEXT PRIMARY KEY, measurement TEXT NOT NULL DEFAULT '', comparison TEXT NOT NULL DEFAULT 'at_least', unit TEXT NOT NULL DEFAULT '', period TEXT NOT NULL DEFAULT '\"day\"', aggregate TEXT NOT NULL DEFAULT 'latest', success TEXT NOT NULL DEFAULT '{}', started_at TEXT);
    CREATE TABLE IF NOT EXISTS measurement_milestones (id TEXT PRIMARY KEY, rule TEXT NOT NULL DEFAULT '', value TEXT NOT NULL DEFAULT '0', other TEXT NOT NULL DEFAULT '0', position TEXT NOT NULL DEFAULT '0', added TEXT NOT NULL DEFAULT '');
    CREATE INDEX IF NOT EXISTS measurement_milestones_by_rule ON measurement_milestones (rule);
    CREATE TABLE IF NOT EXISTS habit_rules (habit TEXT PRIMARY KEY, rule TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE IF NOT EXISTS screen_time_usage (device TEXT NOT NULL, date TEXT NOT NULL, kind TEXT NOT NULL, subject TEXT NOT NULL, ms TEXT NOT NULL DEFAULT '0', count TEXT NOT NULL DEFAULT '0', detail TEXT NOT NULL DEFAULT '', PRIMARY KEY (device, date, kind, subject));
    CREATE INDEX IF NOT EXISTS screen_time_usage_by_subject ON screen_time_usage (kind, subject, date);
    CREATE TABLE IF NOT EXISTS screen_time_apps (package TEXT PRIMARY KEY, label TEXT NOT NULL DEFAULT '');
    CREATE TABLE IF NOT EXISTS dashboards (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', range TEXT NOT NULL DEFAULT '', position TEXT NOT NULL DEFAULT '0');
    CREATE TABLE IF NOT EXISTS dashboard_widgets (id TEXT PRIMARY KEY, dashboard TEXT NOT NULL DEFAULT '', position TEXT NOT NULL DEFAULT '0', body TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE IF NOT EXISTS fitness_workouts (id TEXT PRIMARY KEY, activity TEXT NOT NULL DEFAULT 'other', started_at TEXT NOT NULL DEFAULT '', ended_at TEXT NOT NULL DEFAULT '', date TEXT NOT NULL DEFAULT '', active_ms TEXT NOT NULL DEFAULT '0', distance_m TEXT NOT NULL DEFAULT '0', energy_kcal TEXT NOT NULL DEFAULT '0', ascent_m TEXT NOT NULL DEFAULT '0', descent_m TEXT NOT NULL DEFAULT '0', top_speed TEXT NOT NULL DEFAULT '0', heart_mean TEXT NOT NULL DEFAULT '0', heart_max TEXT NOT NULL DEFAULT '0', repetitions TEXT NOT NULL DEFAULT '0', comment TEXT NOT NULL DEFAULT '', origin TEXT NOT NULL DEFAULT 'recorded');
    CREATE INDEX IF NOT EXISTS fitness_workouts_by_date ON fitness_workouts (date);
    CREATE TABLE IF NOT EXISTS fitness_tracks (workout TEXT PRIMARY KEY, samples TEXT NOT NULL DEFAULT '', beats TEXT NOT NULL DEFAULT '', counts TEXT NOT NULL DEFAULT '', pauses TEXT NOT NULL DEFAULT '', marks TEXT NOT NULL DEFAULT '');
    CREATE TABLE IF NOT EXISTS fitness_activities (id TEXT PRIMARY KEY, body TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE IF NOT EXISTS fitness_intervals (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', intervals TEXT NOT NULL DEFAULT '[]');
    CREATE TABLE IF NOT EXISTS fitness_steps (device TEXT NOT NULL, date TEXT NOT NULL, steps TEXT NOT NULL DEFAULT '0', active_minutes TEXT NOT NULL DEFAULT '0', windows TEXT NOT NULL DEFAULT '', PRIMARY KEY (device, date));
    CREATE INDEX IF NOT EXISTS fitness_steps_by_date ON fitness_steps (date);
    CREATE TABLE IF NOT EXISTS fitness_exports (id TEXT PRIMARY KEY, target TEXT NOT NULL DEFAULT '{}', state TEXT NOT NULL DEFAULT '{}');";

/// Creates [`CREATE_DATA`]'s tables and the change counters' triggers on
/// them. Idempotent and cheap once done.
pub(crate) fn create_data(db: &Connection) -> rusqlite::Result<()> {
	db.execute_batch(CREATE_DATA)?;
	crate::local_changes::install_data(db)
}

pub(crate) fn table(name: &str) -> Option<&'static Table> {
	TABLES.into_iter().find(|table| table.name == name)
}

/// The tables whose rows database sync replicates.
pub(crate) fn synced() -> impl Iterator<Item = &'static Table> {
	TABLES
		.into_iter()
		.chain(DATA_TABLES)
		.filter(|table| table.synced)
}

fn invalid(error: impl std::fmt::Display) -> rusqlite::Error {
	rusqlite::Error::ToSqlConversionFailure(error.to_string().into())
}

/// A JSON value as the column stores it.
fn to_sql(kind: Kind, value: &Value) -> rusqlite::Result<Sql> {
	Ok(match (kind, value) {
		(_, Value::Null) => Sql::Null,
		(Json, value) => Sql::Text(value.to_string()),
		(Text, Value::String(text)) => Sql::Text(text.clone()),
		(Text, value) => return Err(invalid(format!("{value} cannot be stored as text"))),
	})
}

/// A column's value as JSON. JSON that does not parse reads as null, which
/// every reader takes as "use the default", rather than hiding every other
/// setting behind one damaged cell. Nothing writes the null back: saves only
/// touch what they changed.
fn from_sql(kind: Kind, value: ValueRef<'_>) -> rusqlite::Result<Value> {
	Ok(match (kind, value) {
		(_, ValueRef::Null) => Value::Null,
		(Json, ValueRef::Text(text)) => serde_json::from_slice(text).unwrap_or_else(|error| {
			log::warn!("ignoring a setting that is not JSON: {error}");
			Value::Null
		}),
		(_, ValueRef::Integer(number)) => number.into(),
		(_, ValueRef::Real(number)) => serde_json::Number::from_f64(number)
			.map(Value::Number)
			.unwrap_or(Value::Null),
		(_, ValueRef::Text(text)) => Value::String(String::from_utf8_lossy(text).into_owned()),
		(_, ValueRef::Blob(_)) => Value::Null,
	})
}

impl Table {
	fn kind(&self, name: &str) -> Kind {
		self.columns
			.iter()
			.find(|column| column.name == name)
			.map_or(Text, |column| column.kind)
	}

	/// The row as JSON: `json_object(…)` over its columns.
	fn object_sql(&self) -> String {
		let fields: Vec<String> = self
			.columns
			.iter()
			.map(|column| match column.kind {
				Json => format!("'{0}',json({0})", column.name),
				Text => format!("'{0}',{0}", column.name),
			})
			.collect();
		format!("json_object({})", fields.join(","))
	}

	/// The primary key as a JSON array, which names the row in sync. The
	/// columns are those of `prefix` (`NEW.`, `OLD.` or nothing).
	pub(crate) fn key_sql(&self, prefix: &str) -> String {
		let columns: Vec<String> = self
			.key
			.iter()
			.map(|column| format!("{prefix}{column}"))
			.collect();
		format!("json_array({})", columns.join(","))
	}

	fn where_key(&self) -> String {
		self.key
			.iter()
			.enumerate()
			.map(|(index, column)| format!("{column}=?{}", index + 1))
			.collect::<Vec<_>>()
			.join(" AND ")
	}

	fn key_params(&self, key: &[Value]) -> rusqlite::Result<Vec<Sql>> {
		if key.len() != self.key.len() {
			return Err(invalid(format!(
				"{} needs a key of {}",
				self.name,
				self.key.len()
			)));
		}
		self.key
			.iter()
			.zip(key)
			.map(|(column, value)| to_sql(self.kind(column), value))
			.collect()
	}

	/// Stores a row given as JSON, replacing the columns it has. Columns it
	/// lacks keep the table's defaults (or their values, for a row already
	/// there); fields that are not columns are ignored.
	pub(crate) fn upsert(&self, db: &Connection, row: &Map<String, Value>) -> rusqlite::Result<()> {
		let present: Vec<&Column> = self
			.columns
			.iter()
			.filter(|column| row.contains_key(column.name))
			.collect();
		let values = present
			.iter()
			.map(|column| to_sql(column.kind, &row[column.name]))
			.collect::<rusqlite::Result<Vec<_>>>()?;
		let names: Vec<&str> = present.iter().map(|column| column.name).collect();
		let placeholders: Vec<String> = (1..=names.len()).map(|n| format!("?{n}")).collect();
		let updates: Vec<String> = names
			.iter()
			.filter(|name| !self.key.contains(name))
			.map(|name| format!("{name}=excluded.{name}"))
			.collect();
		let conflict = if updates.is_empty() {
			"DO NOTHING".to_owned()
		} else {
			format!("DO UPDATE SET {}", updates.join(","))
		};
		db.execute(
			&format!(
				"INSERT INTO {} ({}) VALUES ({}) ON CONFLICT({}) {conflict}",
				self.name,
				names.join(","),
				placeholders.join(","),
				self.key.join(",")
			),
			params_from_iter(values),
		)?;
		Ok(())
	}

	pub(crate) fn delete(&self, db: &Connection, key: &[Value]) -> rusqlite::Result<()> {
		db.execute(
			&format!("DELETE FROM {} WHERE {}", self.name, self.where_key()),
			params_from_iter(self.key_params(key)?),
		)?;
		Ok(())
	}

	/// Every row, each column as JSON of its kind.
	pub(crate) fn select_all(&self, db: &Connection) -> rusqlite::Result<Vec<Map<String, Value>>> {
		self.select(db, "", [])
	}

	/// The rows that `condition` (`WHERE …`, or nothing) picks, by key unless
	/// it says otherwise.
	pub(crate) fn select(
		&self,
		db: &Connection,
		condition: &str,
		params: impl rusqlite::Params,
	) -> rusqlite::Result<Vec<Map<String, Value>>> {
		let order = if condition.contains("ORDER BY") {
			String::new()
		} else {
			format!("ORDER BY {}", self.key.join(","))
		};
		let names: Vec<&str> = self.columns.iter().map(|column| column.name).collect();
		let mut query = db.prepare(&format!(
			"SELECT {} FROM {} {condition} {order}",
			names.join(","),
			self.name,
		))?;
		query
			.query_map(params, |row| {
				let mut object = Map::new();
				for (index, column) in self.columns.iter().enumerate() {
					object.insert(
						column.name.to_owned(),
						from_sql(column.kind, row.get_ref(index)?)?,
					);
				}
				Ok(object)
			})?
			.collect()
	}

	/// [`Self::select`], each row read as `T`. A damaged one is logged and
	/// left where it is, so it does not hide the others.
	pub(crate) fn parsed<T: DeserializeOwned>(
		&self,
		db: &Connection,
		condition: &str,
		params: impl rusqlite::Params,
	) -> Result<Vec<T>, String> {
		Ok(self
			.select(db, condition, params)
			.map_err(|error| error.to_string())?
			.into_iter()
			.filter_map(|row| {
				serde_json::from_value(Value::Object(row))
					.inspect_err(|error| {
						log::warn!("ignoring a damaged {} row: {error}", self.noun);
					})
					.ok()
			})
			.collect())
	}

	/// [`Self::upsert`] of anything that serializes as a row.
	pub(crate) fn put(&self, db: &Connection, row: impl Serialize) -> Result<(), String> {
		match serde_json::to_value(row).map_err(|error| error.to_string())? {
			Value::Object(row) => self.upsert(db, &row).map_err(|error| error.to_string()),
			_ => Err(format!("a {} row must be an object", self.noun)),
		}
	}

	/// One row as a JSON object, or `None` when it is absent. Damaged JSON in
	/// it is an error.
	pub(crate) fn row(&self, db: &Connection, key: &[Value]) -> rusqlite::Result<Option<String>> {
		db.query_row(
			&format!(
				"SELECT {} FROM {} WHERE {}",
				self.object_sql(),
				self.name,
				self.where_key()
			),
			params_from_iter(self.key_params(key)?),
			|row| row.get(0),
		)
		.optional()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_descriptions_match_the_tables_created() {
		let db = Connection::open_in_memory().unwrap();
		db.execute_batch(CREATE).unwrap();
		db.execute_batch(CREATE_DATA).unwrap();
		for table in TABLES.into_iter().chain(DATA_TABLES) {
			let columns: Vec<(String, i64)> = db
				.prepare(&format!(
					"SELECT name, pk FROM pragma_table_info('{}') ORDER BY cid",
					table.name
				))
				.unwrap()
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
				.unwrap()
				.collect::<Result<_, _>>()
				.unwrap();
			let names: Vec<&str> = columns.iter().map(|(name, _)| name.as_str()).collect();
			let described: Vec<&str> = table.columns.iter().map(|column| column.name).collect();
			assert_eq!(names, described, "{}", table.name);
			let mut key: Vec<(i64, &str)> = columns
				.iter()
				.filter(|(_, pk)| *pk > 0)
				.map(|(name, pk)| (*pk, name.as_str()))
				.collect();
			key.sort();
			let key: Vec<&str> = key.into_iter().map(|(_, name)| name).collect();
			assert_eq!(key, table.key, "{}", table.name);
			assert_eq!(
				&described[..table.key.len()],
				table.key,
				"{} lists its key first",
				table.name
			);
		}
	}

	#[test]
	fn rows_round_trip_and_upserts_keep_the_columns_they_lack() {
		let db = Connection::open_in_memory().unwrap();
		db.execute_batch(CREATE_DATA).unwrap();
		let note = serde_json::json!({"id": "n1", "color": "rose", "links": [{"id": "h1"}]});
		let note = note.as_object().unwrap();
		NOTES.upsert(&db, note).unwrap();
		assert_eq!(NOTES.select_all(&db).unwrap(), vec![note.clone()]);

		let recolored = serde_json::json!({"id": "n1", "color": "mint"});
		NOTES.upsert(&db, recolored.as_object().unwrap()).unwrap();
		let stored = &NOTES.select_all(&db).unwrap()[0];
		assert_eq!(stored["color"], "mint");
		assert_eq!(
			stored["links"], note["links"],
			"only the given columns change"
		);

		let row: Value =
			serde_json::from_str(&NOTES.row(&db, &["n1".into()]).unwrap().unwrap()).unwrap();
		assert_eq!(row["links"][0]["id"], "h1");
		NOTES.delete(&db, &["n1".into()]).unwrap();
		assert!(NOTES.row(&db, &["n1".into()]).unwrap().is_none());

		db.execute_batch(CREATE).unwrap();
		let setting = serde_json::json!({"key": "alarm.sound", "value": {"volume": 25}});
		SETTINGS.upsert(&db, setting.as_object().unwrap()).unwrap();
		assert_eq!(SETTINGS.select_all(&db).unwrap()[0]["value"]["volume"], 25);
	}
}

//! Numbers with no other home, and what the person made up to measure.
//!
//! A reading is one row, written alone, so devices merge them one by one. A
//! weight has one row a day, named after the day: weighing again, on this
//! device or another, replaces it.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::habits::HabitRule;
use super::{Better, Group, Kind, Metric, MetricKey, Result, Unit, followed};
use crate::settings::schema::{HABIT_RULES, MEASUREMENT_READINGS, MEASUREMENTS, Table};
use crate::task_db::{self, Database};

const AT: &str = "%Y-%m-%dT%H:%M:%S";
/// Who wrote a reading down, for the ones typed in.
pub const MANUAL: &str = "manual";

/// One number, read at a moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
	pub id: String,
	/// Which measurement it is of.
	#[serde(rename = "measurement")]
	pub metric: MetricKey,
	#[serde(with = "moment")]
	pub at: NaiveDateTime,
	/// In the metric's own unit.
	pub value: f64,
	#[serde(default)]
	pub source: String,
	#[serde(default)]
	pub note: String,
}

impl Reading {
	pub fn new(metric: MetricKey, at: NaiveDateTime, value: f64) -> Self {
		let mut reading = Self {
			id: crate::food::new_id(),
			metric,
			at: at.with_nanosecond(0).unwrap_or(at),
			value,
			source: MANUAL.into(),
			note: String::new(),
		};
		reading.rename();
		reading
	}

	/// Names a weight after its day, so that there is one a day.
	fn rename(&mut self) {
		if self.metric == MetricKey::weight() {
			self.id = weight_id(self.at.date());
		}
	}
}

fn weight_id(date: NaiveDate) -> String {
	format!("body.weight/{date}")
}

mod moment {
	use super::{AT, NaiveDateTime};
	use serde::{Deserialize, Deserializer, Serializer, de::Error};

	pub fn serialize<S: Serializer>(at: &NaiveDateTime, to: S) -> Result<S::Ok, S::Error> {
		to.collect_str(&at.format(AT))
	}

	pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<NaiveDateTime, D::Error> {
		let text = String::deserialize(from)?;
		NaiveDateTime::parse_from_str(&text, AT).map_err(D::Error::custom)
	}
}

/// A metric the person made up.
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
	pub id: String,
	pub name: String,
	pub unit: Unit,
	pub kind: Kind,
	pub better: Better,
}

impl Definition {
	pub fn new(name: &str, unit: Unit, kind: Kind, better: Better) -> Self {
		Self {
			id: crate::food::new_id(),
			name: name.trim().to_owned(),
			unit,
			kind,
			better,
		}
	}

	pub fn key(&self) -> MetricKey {
		MetricKey::new(format!("custom:{}", self.id))
	}

	pub fn metric(&self) -> Metric {
		Metric::new(
			self.key(),
			self.name.clone(),
			Group::Custom,
			self.unit.clone(),
			self.kind,
		)
		.better(self.better)
		.manual()
	}
}

/// The database readings are kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
	path: PathBuf,
}

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

/// The ones among the followed measurements that the person made up, by name.
pub(super) fn definitions(known: &BTreeMap<MetricKey, followed::Row>) -> Vec<Definition> {
	let mut found: Vec<Definition> = known
		.values()
		.filter_map(|row| {
			Some(Definition {
				id: row.id.as_str().strip_prefix("custom:")?.to_owned(),
				name: row.name.clone(),
				unit: row.unit.clone(),
				kind: Kind::from_key(&row.kind),
				better: Better::from_key(&row.better),
			})
		})
		.collect();
	found.sort_by_cached_key(|definition| definition.name.to_lowercase());
	found
}

/// Every reading of `metric`, oldest first.
pub(super) fn readings(db: &Connection, metric: &MetricKey) -> Result<Vec<Reading>> {
	MEASUREMENT_READINGS.parsed(
		db,
		"WHERE measurement=?1 AND at != '' ORDER BY at, id",
		[metric.as_str()],
	)
}

pub(super) fn habit_rules(db: &Connection) -> Result<BTreeMap<String, HabitRule>> {
	#[derive(Deserialize)]
	struct Row {
		habit: String,
		rule: HabitRule,
	}
	Ok(HABIT_RULES
		.parsed::<Row>(db, "", [])?
		.into_iter()
		.filter(|row| !row.rule.target.metric.is_empty())
		.map(|row| (row.habit, row.rule))
		.collect())
}

impl Store {
	/// This device's database.
	pub fn open() -> Result<Self> {
		task_db::path()
			.map(Self::at)
			.ok_or_else(|| "There is nowhere to keep measurements on this device.".into())
	}

	pub fn at(path: impl Into<PathBuf>) -> Self {
		Self { path: path.into() }
	}

	pub fn path(&self) -> &Path {
		&self.path
	}

	pub(super) fn read<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
		let mut database = Database::open(&self.path)?;
		read(database.connection())
	}

	pub(super) fn write(&self, write: impl FnOnce(&Connection) -> Result<()>) -> Result<()> {
		let mut database = Database::open(&self.path)?;
		let tx = database
			.connection()
			.transaction_with_behavior(TransactionBehavior::Immediate)
			.map_err(text)?;
		write(&tx)?;
		tx.commit().map_err(text)
	}

	/// Every reading of `metric`, oldest first.
	pub fn readings(&self, metric: &MetricKey) -> Result<Vec<Reading>> {
		self.read(|db| readings(db, metric))
	}

	/// Adds a reading, or replaces the one with its ID.
	pub fn put_reading(&self, reading: &Reading) -> Result<()> {
		if !reading.value.is_finite() {
			return Err("Enter a number".into());
		}
		let mut reading = reading.clone();
		let before = reading.id.clone();
		reading.rename();
		self.write(|db| {
			if before != reading.id {
				delete(db, &MEASUREMENT_READINGS, &before)?;
			}
			MEASUREMENT_READINGS.put(db, &reading)
		})
	}

	pub fn delete_reading(&self, id: &str) -> Result<()> {
		self.write(|db| delete(db, &MEASUREMENT_READINGS, id))
	}

	/// The weight of each day it was measured on, in kilograms, oldest first.
	pub fn weights(&self) -> Result<Vec<(NaiveDate, f64)>> {
		let days: BTreeMap<NaiveDate, f64> = self
			.readings(&MetricKey::weight())?
			.into_iter()
			.map(|reading| (reading.at.date(), reading.value))
			.collect();
		Ok(days.into_iter().collect())
	}

	/// Records the weight of a day, replacing any other of it.
	pub fn put_weight(&self, date: NaiveDate, kg: f64) -> Result<()> {
		self.put_reading(&Reading::new(
			MetricKey::weight(),
			date.and_time(NaiveTime::MIN),
			kg,
		))
	}

	pub fn delete_weight(&self, date: NaiveDate) -> Result<()> {
		self.delete_reading(&weight_id(date))
	}

	/// The metrics the person made up, by name.
	pub fn definitions(&self) -> Result<Vec<Definition>> {
		self.read(|db| Ok(definitions(&followed::rows(db)?)))
	}

	pub fn put_definition(&self, definition: &Definition) -> Result<()> {
		self.write(|db| define(db, definition))
	}

	/// Deletes a metric of the person's own and all of its readings.
	pub fn delete_definition(&self, id: &str) -> Result<()> {
		self.delete_measurement(&MetricKey::new(format!("custom:{id}")))
	}

	/// Stops following a measurement and forgets the numbers kept for it. What
	/// a part of the app recorded stays with that part, so following it again
	/// has them back. What was written down by hand is gone.
	pub fn delete_measurement(&self, key: &MetricKey) -> Result<()> {
		self.write(|db| {
			followed::forget(db, key)?;
			db.execute(
				"DELETE FROM measurement_readings WHERE measurement=?1",
				[key.as_str()],
			)
			.map(|_| ())
			.map_err(text)
		})
	}

	/// The rules that mark habits, by habit.
	pub fn habit_rules(&self) -> Result<BTreeMap<String, HabitRule>> {
		self.read(habit_rules)
	}

	/// Has `rule` mark `habit`'s days from now on, or nothing.
	pub fn set_habit_rule(&self, habit: &str, rule: Option<&HabitRule>) -> Result<()> {
		self.write(|db| set_habit_rule(db, habit, rule))
	}
}

pub(super) fn define(db: &Connection, definition: &Definition) -> Result<()> {
	if definition.name.trim().is_empty() {
		return Err("Give it a name".into());
	}
	let mut row = followed::Row::of(&definition.metric());
	row.name = row.name.trim().to_owned();
	MEASUREMENTS.put(db, &row)
}

pub(crate) fn set_habit_rule(db: &Connection, habit: &str, rule: Option<&HabitRule>) -> Result<()> {
	match rule {
		Some(rule) => HABIT_RULES.put(db, json!({"habit": habit, "rule": rule})),
		None => delete(db, &HABIT_RULES, habit),
	}
}

pub(super) fn delete(db: &Connection, table: &Table, key: &str) -> Result<()> {
	table.delete(db, &[Value::from(key)]).map_err(text)
}

/// Schema 26: weights, which had a table of their own, become readings. They
/// count as older than any edit, so a weight another device has since changed
/// or deleted stays as it left it.
pub(crate) fn adopt_weights(tx: &Connection) -> io::Result<()> {
	let old: bool = tx
		.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='food_weights')",
			[],
			|row| row.get(0),
		)
		.map_err(io::Error::other)?;
	if !old {
		return Ok(());
	}
	let weights: Vec<(String, String)> = tx
		.prepare("SELECT date, kg FROM food_weights WHERE date != ''")
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
				.collect()
		})
		.map_err(io::Error::other)?;
	crate::database_sync::store::seeding(tx, || {
		for (date, kg) in weights {
			let (Ok(date), Ok(kg)) = (date.parse::<NaiveDate>(), kg.parse::<f64>()) else {
				log::warn!("leaving out a damaged weight of {date:?}");
				continue;
			};
			let reading = Reading::new(MetricKey::weight(), date.and_time(NaiveTime::MIN), kg);
			let key = json!([reading.id]).to_string();
			if crate::database_sync::store::known(tx, MEASUREMENT_READINGS.name, &key)? {
				continue;
			}
			MEASUREMENT_READINGS
				.put(tx, &reading)
				.map_err(io::Error::other)?;
		}
		tx.execute_batch("DROP TABLE food_weights;")
			.map_err(io::Error::other)
	})
}

/// Moves the rows of `old` to `new` and drops `old`, if it is there. They
/// count as older than any edit, and a row some device has already moved is
/// left as it has since become.
fn adopt(tx: &Connection, old: &str, columns: &str, new: &Table) -> io::Result<()> {
	let there: bool = tx
		.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
			[old],
			|row| row.get(0),
		)
		.map_err(io::Error::other)?;
	if !there {
		return Ok(());
	}
	let into: Vec<&str> = new.columns.iter().map(|column| column.name).collect();
	let ids: Vec<(String, String)> = tx
		.prepare(&format!(
			"SELECT id, {} FROM {old}",
			columns.split(',').next().unwrap_or("id")
		))
		.and_then(|mut query| {
			query
				.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
				.collect()
		})
		.map_err(io::Error::other)?;
	crate::database_sync::store::seeding(tx, || {
		for (id, new_id) in ids {
			let key = json!([new_id]).to_string();
			if crate::database_sync::store::known(tx, new.name, &key)? {
				continue;
			}
			tx.execute(
				&format!(
					"INSERT OR IGNORE INTO {} ({}) SELECT {columns} FROM {old} WHERE id=?1",
					new.name,
					into.join(",")
				),
				[id],
			)
			.map_err(io::Error::other)?;
		}
		tx.execute_batch(&format!("DROP TABLE {old};"))
			.map_err(io::Error::other)
	})
}

/// Schema 29: readings, and the measurements a person made up, move to the
/// tables every measurement shares.
pub(crate) fn adopt_readings(tx: &Connection) -> io::Result<()> {
	adopt(
		tx,
		"metric_readings",
		"id,metric,at,value,source,note",
		&MEASUREMENT_READINGS,
	)?;
	adopt(
		tx,
		"metric_definitions",
		"'custom:'||id,name,unit,kind,better",
		&MEASUREMENTS,
	)
}

#[cfg(test)]
mod tests {
	use super::super::{Comparison, Rule, Target};
	use super::*;

	fn store() -> (tempfile::TempDir, Store) {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("tasks.db"));
		(directory, store)
	}
	fn at(day: u32, hour: u32) -> NaiveDateTime {
		date(day).and_hms_opt(hour, 30, 0).unwrap()
	}
	fn date(day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, day).unwrap()
	}

	#[test]
	fn readings_come_back_in_order_and_whole() {
		let (_directory, store) = store();
		let pulse = MetricKey::new("body.heart_rate");
		let mut late = Reading::new(pulse.clone(), at(2, 20), 61.0);
		late.note = "After a run".into();
		let early = Reading::new(pulse.clone(), at(2, 7), 54.0);
		store.put_reading(&late).unwrap();
		store.put_reading(&early).unwrap();
		assert_eq!(
			store.readings(&pulse).unwrap(),
			[early.clone(), late.clone()]
		);
		late.value = 60.0;
		store.put_reading(&late).unwrap();
		store.delete_reading(&early.id).unwrap();
		assert_eq!(store.readings(&pulse).unwrap(), [late]);
		assert!(
			store
				.put_reading(&Reading::new(pulse, at(3, 7), f64::NAN))
				.is_err()
		);
	}

	#[test]
	fn a_day_has_one_weight() {
		let (_directory, store) = store();
		let weight = MetricKey::weight();
		store.put_weight(date(1), 80.0).unwrap();
		store
			.put_reading(&Reading::new(weight.clone(), at(1, 21), 80.6))
			.unwrap();
		store.put_weight(date(2), 79.8).unwrap();
		assert_eq!(store.weights().unwrap(), [(date(1), 80.6), (date(2), 79.8)]);
		// Moved to another day, it leaves its own.
		let mut moved = store.readings(&weight).unwrap()[0].clone();
		moved.at = at(2, 6);
		store.put_reading(&moved).unwrap();
		assert_eq!(store.weights().unwrap(), [(date(2), 80.6)]);
		store.delete_weight(date(2)).unwrap();
		assert!(store.weights().unwrap().is_empty());
	}

	#[test]
	fn a_made_up_metric_takes_its_readings_with_it() {
		let (_directory, store) = store();
		let mut pages = Definition::new(
			" Pages read ",
			"pages".to_owned().into(),
			Kind::Flow,
			Better::Higher,
		);
		store.put_definition(&pages).unwrap();
		assert_eq!(pages.name, "Pages read");
		store
			.put_reading(&Reading::new(pages.key(), at(1, 7), 12.0))
			.unwrap();
		pages.name = "Pages".into();
		store.put_definition(&pages).unwrap();
		assert_eq!(store.definitions().unwrap(), [pages.clone()]);
		assert_eq!(store.readings(&pages.key()).unwrap().len(), 1);
		store.delete_definition(&pages.id).unwrap();
		assert!(store.definitions().unwrap().is_empty());
		assert!(store.readings(&pages.key()).unwrap().is_empty());
	}

	#[test]
	fn a_habits_rule_is_kept_until_it_is_taken_away() {
		let (_directory, store) = store();
		let rule = HabitRule {
			target: Target {
				metric: "food.protein".into(),
				rule: Rule::new(Comparison::AtLeast, 150.0),
				unit: Unit::Gram,
				..Target::default()
			},
			since: Some(date(3)),
		};
		store.set_habit_rule("lift", Some(&rule)).unwrap();
		assert_eq!(store.habit_rules().unwrap()["lift"], rule);
		store.set_habit_rule("lift", None).unwrap();
		assert!(store.habit_rules().unwrap().is_empty());
	}

	#[test]
	fn weights_from_their_old_table_become_readings_once() {
		let (_directory, store) = store();
		store.put_weight(date(3), 75.0).unwrap();
		store
			.write(|db| {
				db.execute_batch(
					"CREATE TABLE food_weights (date TEXT PRIMARY KEY, kg TEXT NOT NULL DEFAULT '0');
					 INSERT INTO food_weights VALUES ('2030-05-01','72.5'),('2030-05-02','oops'),
						('2030-05-03','99');
					 PRAGMA user_version=25;",
				)
				.map_err(text)
			})
			.unwrap();
		let expected = [(date(1), 72.5), (date(3), 75.0)];
		assert_eq!(store.weights().unwrap(), expected, "what is known is kept");
		let left: bool = store
			.read(|db| {
				db.query_row(
					"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='food_weights')",
					[],
					|row| row.get(0),
				)
				.map_err(text)
			})
			.unwrap();
		assert!(!left);
	}
}

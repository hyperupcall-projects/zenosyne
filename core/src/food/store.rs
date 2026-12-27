//! Food data in the local database.
//!
//! Every entry, drink and measurement is a row of its own, written alone, so
//! devices merge them one by one and a year of them costs no more to add to
//! than a day. See `settings::schema` for the tables.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, SecondsFormat, Timelike, Utc};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::diary::{Day, Drink, Entry, Fast, Weight, Workout};
use super::item::{Food, Source, Unit};
use super::meals::{self, Meal, PastMeal};
use super::methods::{Body, Method, RECORD_DAYS, Records};
use super::nutrients::Nutrient;
use super::profile::{Goals, Settings};
use super::recipe::Recipe;
use super::trends::Summary;
use crate::fitness::Activities;
use crate::settings::schema::{
	FOOD_DAYS, FOOD_DRINKS, FOOD_ENTRIES, FOOD_FASTS, FOOD_LIBRARY, FOOD_PRODUCTS, Table,
};
use crate::task_db::{self, Database};

/// The foods looked up that are kept, the ones used longest ago going first.
const MAX_PRODUCTS: i64 = 2000;
/// How many different foods Recently added lists.
pub const MAX_RECENT: usize = 40;
/// How far back past meals are looked for, and how many of them are listed.
const PAST_MEAL_DAYS: i64 = 90;
const MAX_PAST_MEALS: usize = 60;

type Result<T> = std::result::Result<T, String>;

/// The database food is kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
	path: PathBuf,
}

/// A food or recipe of the person's own.
#[derive(Debug, Clone, PartialEq)]
pub enum Saved {
	Food(Food),
	Recipe(Recipe),
}

impl Saved {
	pub fn id(&self) -> &str {
		match self {
			Self::Food(food) => &food.code,
			Self::Recipe(recipe) => &recipe.id,
		}
	}

	pub fn food(&self) -> Food {
		match self {
			Self::Food(food) => food.clone(),
			Self::Recipe(recipe) => recipe.food(),
		}
	}
}

/// An [`Entry`] as its row has it.
#[derive(Serialize, Deserialize)]
struct EntryRow {
	id: String,
	date: NaiveDate,
	time: NaiveTime,
	meal: Meal,
	food: String,
	amount: f64,
	unit: String,
}

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

fn object(value: impl Serialize) -> Result<Map<String, Value>> {
	match serde_json::to_value(value).map_err(text)? {
		Value::Object(map) => Ok(map),
		_ => Err("a food record must be an object".into()),
	}
}

fn entry(row: EntryRow) -> Option<Entry> {
	let food = serde_json::from_str(&row.food)
		.inspect_err(|error| log::warn!("ignoring a food entry without its food: {error}"))
		.ok()?;
	Some(Entry {
		id: row.id,
		date: row.date,
		time: row.time,
		meal: row.meal,
		food,
		amount: row.amount,
		unit: Unit::from_key(&row.unit).unwrap_or_default(),
	})
}

/// The Fitness Tracker's workouts of these days.
fn workouts(db: &Connection, from: NaiveDate, to: NaiveDate) -> Result<Vec<Workout>> {
	let found = crate::fitness::store::between(db, from, to)?;
	if found.is_empty() {
		return Ok(Vec::new());
	}
	let activities = Activities::with(crate::fitness::store::own_activities(db)?);
	Ok(found
		.into_iter()
		.map(|workout| Workout {
			date: workout.date,
			name: activities.get(&workout.activity).name.clone(),
			minutes: workout.active_ms as f64 / 60_000.0,
			kcal: workout.energy_kcal,
		})
		.collect())
}

fn write_entries(db: &Connection, entries: &[Entry], goals: Option<Goals>) -> Result<()> {
	for entry in entries {
		let row = object(EntryRow {
			id: entry.id.clone(),
			date: entry.date,
			time: entry.time,
			meal: entry.meal,
			food: serde_json::to_string(&entry.food).map_err(text)?,
			amount: entry.amount,
			unit: entry.unit.key(),
		})?;
		FOOD_ENTRIES.upsert(db, &row).map_err(text)?;
		settle(db, entry.date, goals)?;
	}
	Ok(())
}

const IN_RANGE: &str = "WHERE date >= ?1 AND date <= ?2 ORDER BY date, time, id";

fn stamp(at: DateTime<Utc>) -> String {
	at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Now, as the date and time an entry is recorded at.
pub fn now() -> (NaiveDate, NaiveTime) {
	let now: DateTime<Local> = crate::clock::now();
	let time = now.time().with_nanosecond(0).unwrap_or_default();
	(now.date_naive(), time)
}

impl Store {
	/// This device's database.
	pub fn open() -> Result<Self> {
		task_db::path()
			.map(Self::at)
			.ok_or_else(|| "There is nowhere to keep food on this device.".into())
	}

	pub fn at(path: impl Into<PathBuf>) -> Self {
		Self { path: path.into() }
	}

	pub fn path(&self) -> &Path {
		&self.path
	}

	fn read<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
		let mut database = Database::open(&self.path)?;
		read(database.connection())
	}

	fn write<T>(&self, write: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
		let mut database = Database::open(&self.path)?;
		let tx = database
			.connection()
			.transaction_with_behavior(TransactionBehavior::Immediate)
			.map_err(text)?;
		let result = write(&tx)?;
		tx.commit().map_err(text)?;
		Ok(result)
	}

	fn put(&self, table: &Table, row: impl Serialize) -> Result<()> {
		self.write(|db| table.put(db, row))
	}

	fn remove(&self, table: &Table, key: &str) -> Result<()> {
		self.write(|db| table.delete(db, &[json!(key)]).map_err(text))
	}

	/// The days from `from` to `to`, both included, in order, with a day for
	/// every date. A day without goals of its own gets `fallback`.
	pub fn days(
		&self,
		from: NaiveDate,
		to: NaiveDate,
		fallback: Option<Goals>,
	) -> Result<Vec<(NaiveDate, Day)>> {
		self.read(|db| {
			let mut days: BTreeMap<NaiveDate, Day> = from
				.iter_days()
				.take_while(|date| *date <= to)
				.map(|date| {
					let day = Day {
						goals: fallback,
						..Day::default()
					};
					(date, day)
				})
				.collect();
			let range = params![from.to_string(), to.to_string()];
			for found in FOOD_ENTRIES
				.parsed::<EntryRow>(db, IN_RANGE, range)?
				.into_iter()
				.filter_map(entry)
			{
				if let Some(day) = days.get_mut(&found.date) {
					day.entries.push(found);
				}
			}
			for found in workouts(db, from, to)? {
				if let Some(day) = days.get_mut(&found.date) {
					day.workouts.push(found);
				}
			}
			for found in FOOD_DRINKS.parsed::<Drink>(db, IN_RANGE, range)? {
				if let Some(day) = days.get_mut(&found.date) {
					day.drinks.push(found);
				}
			}
			for (date, goals) in goals_between(db, from, to)? {
				if let Some(day) = days.get_mut(&date) {
					day.goals = Some(goals);
				}
			}
			Ok(days.into_iter().collect())
		})
	}

	pub fn day(&self, date: NaiveDate, fallback: Option<Goals>) -> Result<Day> {
		Ok(self
			.days(date, date, fallback)?
			.pop()
			.map(|(_, day)| day)
			.unwrap_or_default())
	}

	/// What the charts need of each day from `from` to `to`.
	pub fn summaries(
		&self,
		from: NaiveDate,
		to: NaiveDate,
		fallback: Option<Goals>,
	) -> Result<Vec<Summary>> {
		Ok(self
			.days(from, to, fallback)?
			.into_iter()
			.map(|(date, day)| {
				let of = |nutrient| day.total(nutrient).value.unwrap_or(0.0);
				Summary {
					date,
					logged: !day.entries.is_empty(),
					kcal: day.eaten_kcal(),
					carbs: of(Nutrient::Carbs),
					fat: of(Nutrient::Fat),
					protein: of(Nutrient::Protein),
					burned: day.burned_kcal(),
					water_ml: day.water_ml(),
					goals: day.goals,
				}
			})
			.collect())
	}

	/// The meals had in the weeks up to `today`, the latest first (see
	/// [`meals::past`]).
	pub fn past_meals(&self, today: NaiveDate) -> Result<Vec<PastMeal>> {
		let from = today - Duration::days(PAST_MEAL_DAYS);
		let entries = self.read(|db| {
			let range = params![from.to_string(), today.to_string()];
			FOOD_ENTRIES.parsed::<EntryRow>(db, IN_RANGE, range)
		})?;
		let mut found = meals::past(entries.into_iter().filter_map(entry).collect());
		found.truncate(MAX_PAST_MEALS);
		Ok(found)
	}

	/// The days from `from` to `to` that had `goal_ml` of water or more. The
	/// Life tree grows by them.
	pub fn watered_days(
		&self,
		from: NaiveDate,
		to: NaiveDate,
		goal_ml: f64,
	) -> Result<Vec<NaiveDate>> {
		self.read(|db| {
			let range = params![from.to_string(), to.to_string()];
			let mut days: BTreeMap<NaiveDate, f64> = BTreeMap::new();
			for drink in FOOD_DRINKS.parsed::<Drink>(db, IN_RANGE, range)? {
				*days.entry(drink.date).or_default() += drink.ml;
			}
			days.retain(|_, ml| super::diary::is_enough_water(*ml, goal_ml));
			Ok(days.into_keys().collect())
		})
	}

	/// The first day anything was recorded on.
	pub fn first_day(&self) -> Result<Option<NaiveDate>> {
		self.read(|db| {
			let first: Option<String> = db
				.query_row(
					"SELECT min(date) FROM (SELECT date FROM food_entries UNION SELECT date FROM food_drinks UNION SELECT substr(at,1,10) FROM measurement_readings WHERE measurement='body.weight') WHERE date != ''",
					[],
					|row| row.get(0),
				)
				.map_err(text)?;
			Ok(first.and_then(|date| date.parse().ok()))
		})
	}

	/// Adds entries, or replaces those with the same ID, and settles the
	/// goals of their days (see [`Self::settle_goals`]).
	pub fn put_entries(&self, entries: &[Entry], goals: Option<Goals>) -> Result<()> {
		self.write(|db| write_entries(db, entries, goals))
	}

	pub fn delete_entries(&self, ids: &[String]) -> Result<()> {
		self.write(|db| {
			for id in ids {
				FOOD_ENTRIES.delete(db, &[json!(id)]).map_err(text)?;
			}
			Ok(())
		})
	}

	pub fn put_drink(&self, drink: &Drink) -> Result<()> {
		self.put(&FOOD_DRINKS, drink)
	}

	/// Records what was eaten and drunk at once.
	pub fn put_log(&self, entries: &[Entry], drinks: &[Drink], goals: Option<Goals>) -> Result<()> {
		self.write(|db| {
			write_entries(db, entries, goals)?;
			for drink in drinks {
				FOOD_DRINKS.upsert(db, &object(drink)?).map_err(text)?;
			}
			Ok(())
		})
	}

	pub fn delete_drinks(&self, ids: &[String]) -> Result<()> {
		self.write(|db| {
			for id in ids {
				FOOD_DRINKS.delete(db, &[json!(id)]).map_err(text)?;
			}
			Ok(())
		})
	}

	/// The weight of each day it was measured on, oldest first. Weights are
	/// readings, which goals and dashboards read as well (see
	/// [`crate::metrics`]).
	pub fn weights(&self) -> Result<Vec<Weight>> {
		Ok(self
			.metrics()
			.weights()?
			.into_iter()
			.map(|(date, kg)| Weight { date, kg })
			.collect())
	}

	/// Records a weight, replacing any other of the same day.
	pub fn put_weight(&self, weight: Weight) -> Result<()> {
		self.metrics().put_weight(weight.date, weight.kg)
	}

	pub fn delete_weight(&self, date: NaiveDate) -> Result<()> {
		self.metrics().delete_weight(date)
	}

	fn metrics(&self) -> crate::metrics::Store {
		crate::metrics::Store::at(&self.path)
	}

	/// Makes `goals` those of `date`, whatever it had. For today, after the
	/// profile or weight changed.
	pub fn set_goals(&self, date: NaiveDate, goals: Goals) -> Result<()> {
		self.write(|db| put_goals(db, date, goals))
	}

	/// What the energy of `date` is worked out from: the last weight by then,
	/// and what was eaten, burned and weighed in the weeks before. `None`
	/// before there is a weight.
	pub fn body(&self, date: NaiveDate) -> Result<Option<Body>> {
		let weights = self.weights()?;
		let until = weights.partition_point(|weight| weight.date <= date);
		// Before the first weight, that is the closest there is.
		let known = weights[..until].last().or(weights.first());
		let Some(weight_kg) = known.map(|weight| weight.kg) else {
			return Ok(None);
		};
		let weights = &weights[..until];
		let first = date - Duration::days(RECORD_DAYS);
		let recent = weights.partition_point(|weight| weight.date < first);
		// The day itself is not over.
		let days = self.summaries(first, date - Duration::days(1), None)?;
		Ok(Some(Body {
			weight_kg,
			records: Records::of(&days, &weights[recent..]),
		}))
	}

	/// The goals of `today`, once there is a profile and a weight.
	pub fn goals(&self, settings: &Settings, today: NaiveDate) -> Result<Option<Goals>> {
		let body = if settings.method == Method::Records {
			self.body(today)?
		} else {
			latest_weight(&self.weights()?).map(Body::from)
		};
		Ok(body.and_then(|body| settings.goals(body, today)))
	}

	/// Works out the goals of `today` again, after the profile or the weight
	/// changed. Without enough to go by, the day keeps those it had.
	pub fn refresh_goals(&self, settings: &Settings, today: NaiveDate) -> Result<()> {
		match self.goals(settings, today)? {
			Some(goals) => self.set_goals(today, goals),
			None => Ok(()),
		}
	}

	/// The fast that is running, the latest if two devices started one.
	pub fn running_fast(&self) -> Result<Option<Fast>> {
		self.read(|db| {
			Ok(FOOD_FASTS
				.parsed::<Fast>(
					db,
					"WHERE ended_at IS NULL AND started_at != '' ORDER BY started_at DESC LIMIT 1",
					[],
				)?
				.pop())
		})
	}

	/// The last fasts that ended, newest first.
	pub fn past_fasts(&self, count: u32) -> Result<Vec<Fast>> {
		self.read(|db| {
			FOOD_FASTS.parsed(
				db,
				"WHERE ended_at IS NOT NULL ORDER BY started_at DESC LIMIT ?1",
				[count],
			)
		})
	}

	pub fn start_fast(&self, minutes: i64, now: DateTime<Utc>) -> Result<Fast> {
		let fast = Fast {
			id: super::new_id(),
			started_at: now,
			minutes,
			ended_at: None,
		};
		self.write(|db| {
			end_fasts(db, now)?;
			FOOD_FASTS.upsert(db, &object(&fast)?).map_err(text)
		})?;
		Ok(fast)
	}

	pub fn end_fast(&self, now: DateTime<Utc>) -> Result<()> {
		self.write(|db| end_fasts(db, now))
	}

	pub fn delete_fast(&self, id: &str) -> Result<()> {
		self.remove(&FOOD_FASTS, id)
	}

	/// The person's own foods and recipes, by name.
	pub fn library(&self) -> Result<Vec<Saved>> {
		#[derive(Deserialize)]
		struct Row {
			id: String,
			kind: String,
			body: String,
		}
		self.read(|db| {
			let mut saved: Vec<Saved> = FOOD_LIBRARY
				.parsed::<Row>(db, "", [])?
				.into_iter()
				.filter_map(|row| {
					let read = match row.kind.as_str() {
						"recipe" => serde_json::from_str(&row.body).map(Saved::Recipe),
						_ => serde_json::from_str(&row.body).map(Saved::Food),
					};
					read.inspect_err(|error| {
						log::warn!("ignoring the saved food {}: {error}", row.id);
					})
					.ok()
				})
				.collect();
			saved.sort_by_cached_key(|saved| match saved {
				Saved::Food(food) => food.name.to_lowercase(),
				Saved::Recipe(recipe) => recipe.name.to_lowercase(),
			});
			Ok(saved)
		})
	}

	pub fn save(&self, saved: &Saved) -> Result<()> {
		let (kind, body) = match saved {
			Saved::Food(food) => ("food", serde_json::to_string(food)),
			Saved::Recipe(recipe) => ("recipe", serde_json::to_string(recipe)),
		};
		self.put(
			&FOOD_LIBRARY,
			json!({"id": saved.id(), "kind": kind, "body": body.map_err(text)?}),
		)
	}

	pub fn delete_saved(&self, id: &str) -> Result<()> {
		self.remove(&FOOD_LIBRARY, id)
	}

	/// The foods eaten last, newest first, each once, with how much of it
	/// was eaten then.
	pub fn recent(&self) -> Result<Vec<Entry>> {
		self.read(|db| {
			// Enough rows to find that many different foods among the
			// repeats, without reading years of them.
			let rows = FOOD_ENTRIES.parsed::<EntryRow>(
				db,
				"ORDER BY date DESC, time DESC, id LIMIT ?1",
				[(MAX_RECENT * 10) as i64],
			)?;
			let mut seen = std::collections::HashSet::new();
			Ok(rows
				.into_iter()
				.filter_map(entry)
				.filter(|entry| seen.insert(product_key(&entry.food)))
				.take(MAX_RECENT)
				.collect())
		})
	}

	/// Remembers foods that were looked up.
	pub fn remember(&self, foods: &[Food], now: DateTime<Utc>) -> Result<()> {
		if foods.is_empty() {
			return Ok(());
		}
		self.write(|db| {
			for food in foods.iter().filter(|food| !food.source.is_own()) {
				let code = product_key(food);
				// A search result knows less than the full record.
				if food.partial
					&& looked_up(db, &code)?.is_some_and(|known| !known.partial)
				{
					continue;
				}
				let row = object(json!({
					"code": code,
					"food": serde_json::to_string(food).map_err(text)?,
					"used_at": stamp(now),
				}))?;
				FOOD_PRODUCTS.upsert(db, &row).map_err(text)?;
			}
			db.execute(
				"DELETE FROM food_products WHERE code NOT IN (SELECT code FROM food_products ORDER BY used_at DESC LIMIT ?1)",
				[MAX_PRODUCTS],
			)
			.map_err(text)?;
			Ok(())
		})
	}

	/// A food looked up before.
	pub fn remembered(&self, source: Source, code: &str) -> Result<Option<Food>> {
		self.read(|db| looked_up(db, &key(source, code)))
	}

	/// Foods looked up before whose name or brand has every word of `query`.
	pub fn search_remembered(&self, query: &str) -> Result<Vec<Food>> {
		self.read(|db| {
			#[derive(Deserialize)]
			struct Row {
				food: String,
			}
			Ok(FOOD_PRODUCTS
				.parsed::<Row>(db, "ORDER BY used_at DESC", [])?
				.into_iter()
				.filter_map(|row| serde_json::from_str::<Food>(&row.food).ok())
				.filter(|food| has_words(food, query))
				.collect())
		})
	}
}

/// Whether a food's name or brand has every word of `query`.
pub(super) fn has_words(food: &Food, query: &str) -> bool {
	let text = format!("{} {}", food.name, food.brand).to_lowercase();
	query
		.to_lowercase()
		.split_whitespace()
		.all(|word| text.contains(word))
}

fn key(source: Source, code: &str) -> String {
	let source = match source {
		Source::OpenFoodFacts => "off",
		Source::Usda => "usda",
		Source::Custom => "custom",
		Source::Recipe => "recipe",
	};
	format!("{source}:{code}")
}

fn product_key(food: &Food) -> String {
	if food.code.is_empty() {
		key(food.source, &food.name)
	} else {
		key(food.source, &food.code)
	}
}

fn looked_up(db: &Connection, code: &str) -> Result<Option<Food>> {
	let row = FOOD_PRODUCTS.row(db, &[json!(code)]).map_err(text)?;
	Ok(row
		.and_then(|row| serde_json::from_str::<Value>(&row).ok())
		.and_then(|row| serde_json::from_str(row["food"].as_str()?).ok()))
}

fn end_fasts(db: &Connection, now: DateTime<Utc>) -> Result<()> {
	db.execute(
		"UPDATE food_fasts SET ended_at=?1 WHERE ended_at IS NULL",
		[stamp(now)],
	)
	.map(|_| ())
	.map_err(text)
}

fn goals_between(
	db: &Connection,
	from: NaiveDate,
	to: NaiveDate,
) -> Result<Vec<(NaiveDate, Goals)>> {
	#[derive(Deserialize)]
	struct Row {
		date: NaiveDate,
		goals: String,
	}
	Ok(FOOD_DAYS
		.parsed::<Row>(
			db,
			"WHERE date >= ?1 AND date <= ?2",
			params![from.to_string(), to.to_string()],
		)?
		.into_iter()
		.filter_map(|row| Some((row.date, serde_json::from_str(&row.goals).ok()?)))
		.collect())
}

fn put_goals(db: &Connection, date: NaiveDate, goals: Goals) -> Result<()> {
	let row = object(json!({
		"date": date,
		"goals": serde_json::to_string(&goals).map_err(text)?,
	}))?;
	FOOD_DAYS.upsert(db, &row).map_err(text)
}

/// Gives a day the present goals, unless it has its own.
fn settle(db: &Connection, date: NaiveDate, goals: Option<Goals>) -> Result<()> {
	match goals {
		Some(goals) if goals_between(db, date, date)?.is_empty() => put_goals(db, date, goals),
		_ => Ok(()),
	}
}

/// The weight goals are worked out from: the last one measured.
pub fn latest_weight(weights: &[Weight]) -> Option<f64> {
	weights.last().map(|weight| weight.kg)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::food::nutrients::Nutrients;
	use crate::food::recipe::Ingredient;

	fn store() -> (tempfile::TempDir, Store) {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("tasks.db"));
		(directory, store)
	}
	fn date(day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, day).unwrap()
	}
	fn time(hour: u32) -> NaiveTime {
		NaiveTime::from_hms_opt(hour, 0, 0).unwrap()
	}
	fn food(name: &str, kcal: f64) -> Food {
		Food {
			code: name.into(),
			name: name.into(),
			source: Source::OpenFoodFacts,
			per_100: Nutrients {
				kcal: Some(kcal),
				..Default::default()
			},
			..Default::default()
		}
	}
	fn entry(day: u32, hour: u32, name: &str, kcal: f64) -> Entry {
		Entry::new((date(day), time(hour)), food(name, kcal), 150.0, Unit::Gram)
	}
	fn goals(kcal: f64) -> Goals {
		Goals {
			kcal,
			..Default::default()
		}
	}

	#[test]
	fn a_day_reads_back_as_it_was_written() {
		let (_directory, store) = store();
		let late = entry(2, 20, "Soup", 50.0);
		let mut early = entry(2, 8, "Bread", 200.0);
		early.unit = Unit::Portion(1);
		store
			.put_entries(&[late.clone(), early.clone()], Some(goals(2000.0)))
			.unwrap();
		store
			.put_entries(&[entry(3, 8, "Egg", 150.0)], None)
			.unwrap();
		let drink = Drink {
			id: "d".into(),
			date: date(2),
			time: time(9),
			ml: 250.5,
		};
		store.put_drink(&drink).unwrap();
		let start = chrono::TimeZone::from_local_datetime(&Local, &date(2).and_time(time(18)))
			.unwrap()
			.to_utc();
		let mut ride =
			crate::fitness::Workout::new("cycling", start, chrono::Duration::minutes(30));
		ride.energy_kcal = 300.0;
		crate::fitness::Store::at(store.path())
			.put(&ride, None)
			.unwrap();
		let workout = Workout {
			date: date(2),
			name: "Cycling".into(),
			minutes: 30.0,
			kcal: 300.0,
		};

		let day = store.day(date(2), None).unwrap();
		assert_eq!(day.entries, [early.clone(), late.clone()]);
		assert_eq!(day.drinks, [drink]);
		assert_eq!(day.workouts, [workout]);
		assert_eq!(day.goal_kcal(), Some(2300.0));

		let mut changed = early.clone();
		changed.amount = 3.0;
		store.put_entries(&[changed.clone()], None).unwrap();
		assert_eq!(store.day(date(2), None).unwrap().entries[0], changed);
		store.delete_entries(&[early.id, late.id]).unwrap();
		assert!(store.day(date(2), None).unwrap().entries.is_empty());
		assert_eq!(store.first_day().unwrap(), Some(date(2)));
	}

	#[test]
	fn what_was_logged_at_once_is_all_there() {
		let (_directory, store) = store();
		let drink = |id: &str, day, ml| Drink {
			id: id.into(),
			date: date(day),
			time: time(9),
			ml,
		};
		store
			.put_log(
				&[entry(2, 8, "Egg", 100.0), entry(2, 8, "Toast", 50.0)],
				&[drink("a", 2, 500.0), drink("b", 2, 499.8)],
				None,
			)
			.unwrap();
		store.put_drink(&drink("c", 3, 500.0)).unwrap();
		let day = store.day(date(2), None).unwrap();
		assert_eq!((day.entries.len(), day.drinks.len()), (2, 2));
		assert_eq!(
			store.watered_days(date(1), date(4), 1000.0).unwrap(),
			[date(2)]
		);
		let meals = store.past_meals(date(4)).unwrap();
		assert_eq!(meals.len(), 1);
		assert_eq!(meals[0].entries.len(), 2);
		assert!(store.past_meals(date(1)).unwrap().is_empty());
	}

	#[test]
	fn a_past_day_keeps_the_goals_it_had() {
		let (_directory, store) = store();
		store
			.put_entries(&[entry(1, 8, "Egg", 100.0)], Some(goals(2000.0)))
			.unwrap();
		store
			.put_entries(&[entry(1, 9, "Egg", 100.0)], Some(goals(1500.0)))
			.unwrap();
		let summaries = store
			.summaries(date(1), date(3), Some(goals(1500.0)))
			.unwrap();
		assert_eq!(summaries.len(), 3);
		assert_eq!(summaries[0].goal_kcal(), Some(2000.0));
		assert_eq!(summaries[0].kcal, 300.0);
		assert_eq!(summaries[1].goal_kcal(), Some(1500.0));
		assert!(!summaries[1].logged);
		store.set_goals(date(1), goals(1800.0)).unwrap();
		assert_eq!(store.day(date(1), None).unwrap().goals, Some(goals(1800.0)));
	}

	#[test]
	fn weights_are_one_a_day_in_order() {
		let (_directory, store) = store();
		for (day, kg) in [(3, 81.0), (1, 82.0), (3, 80.5)] {
			store
				.put_weight(Weight {
					date: date(day),
					kg,
				})
				.unwrap();
		}
		let weights = store.weights().unwrap();
		assert_eq!(weights.len(), 2);
		assert_eq!(latest_weight(&weights), Some(80.5));
		store.delete_weight(date(3)).unwrap();
		assert_eq!(latest_weight(&store.weights().unwrap()), Some(82.0));
	}

	#[test]
	fn one_fast_runs_at_a_time() {
		let (_directory, store) = store();
		let start = DateTime::from_timestamp(1_900_000_000, 0).unwrap();
		assert_eq!(store.running_fast().unwrap(), None);
		let first = store.start_fast(960, start).unwrap();
		assert_eq!(store.running_fast().unwrap(), Some(first.clone()));
		let later = start + chrono::Duration::hours(2);
		let second = store.start_fast(780, later).unwrap();
		assert_eq!(store.running_fast().unwrap().unwrap().id, second.id);
		assert_eq!(store.past_fasts(5).unwrap()[0].ended_at, Some(later));
		store.end_fast(later).unwrap();
		assert_eq!(store.running_fast().unwrap(), None);
		assert_eq!(store.past_fasts(5).unwrap().len(), 2);
	}

	#[test]
	fn own_foods_and_recipes_are_kept_by_name() {
		let (_directory, store) = store();
		let recipe = Recipe {
			id: "r".into(),
			name: "Aubergine stew".into(),
			ingredients: vec![Ingredient::new(food("Aubergine", 25.0), 200.0, Unit::Gram)],
			..Default::default()
		};
		let own = Food {
			code: "f".into(),
			source: Source::Custom,
			..food("Zucchini cake", 300.0)
		};
		store.save(&Saved::Food(own.clone())).unwrap();
		store.save(&Saved::Recipe(recipe.clone())).unwrap();
		assert_eq!(
			store.library().unwrap(),
			[Saved::Recipe(recipe), Saved::Food(own)]
		);
		store.delete_saved("r").unwrap();
		assert_eq!(store.library().unwrap().len(), 1);
	}

	#[test]
	fn recent_foods_are_listed_once_with_their_last_amount() {
		let (_directory, store) = store();
		let mut again = entry(3, 8, "Egg", 150.0);
		again.amount = 60.0;
		store
			.put_entries(
				&[entry(1, 8, "Egg", 150.0), entry(2, 8, "Soup", 50.0), again],
				None,
			)
			.unwrap();
		let recent = store.recent().unwrap();
		let names: Vec<&str> = recent
			.iter()
			.map(|entry| entry.food.name.as_str())
			.collect();
		assert_eq!(names, ["Egg", "Soup"]);
		assert_eq!(recent[0].amount, 60.0);
	}

	#[test]
	fn a_full_record_is_not_replaced_by_a_search_result() {
		let (_directory, store) = store();
		let now = DateTime::from_timestamp(1_900_000_000, 0).unwrap();
		let full = food("Oat drink", 46.0);
		let result = Food {
			partial: true,
			..full.clone()
		};
		let found = || {
			store
				.remembered(Source::OpenFoodFacts, "Oat drink")
				.unwrap()
		};
		store.remember(&[result.clone()], now).unwrap();
		assert_eq!(found(), Some(result.clone()));
		store.remember(&[full.clone()], now).unwrap();
		store.remember(&[result], now).unwrap();
		assert_eq!(found(), Some(full));
		assert_eq!(store.search_remembered("drink OAT").unwrap().len(), 1);
		assert!(store.search_remembered("oat milk").unwrap().is_empty());
	}

	#[test]
	fn a_damaged_row_does_not_hide_the_others() {
		let (_directory, store) = store();
		store
			.put_entries(&[entry(1, 8, "Egg", 150.0)], None)
			.unwrap();
		store
			.write(|db| {
				db.execute_batch(
					"INSERT INTO food_entries (id,date,food) VALUES ('bad','2030-05-01','{'),('odd','2030-05-01','{}');
					 UPDATE food_entries SET meal='brunch' WHERE id='odd';",
				)
				.map_err(text)
			})
			.unwrap();
		assert_eq!(store.day(date(1), None).unwrap().entries.len(), 1);
	}

	#[test]
	fn only_shared_food_tells_the_screens_to_look_again() {
		let (_directory, store) = store();
		let counter = || crate::local_changes::read(store.path()).unwrap().food;
		store
			.remember(&[food("Oat drink", 46.0)], Utc::now())
			.unwrap();
		assert_eq!(counter(), 0);
		store
			.put_entries(&[entry(1, 8, "Egg", 150.0)], None)
			.unwrap();
		assert_eq!(counter(), 1);
	}

	#[test]
	fn a_body_is_the_last_weight_and_the_four_weeks_before() {
		let (_directory, store) = store();
		assert_eq!(store.body(date(30)).unwrap(), None);
		let day = date(30);
		for back in 0..40i64 {
			let date = day - Duration::days(back);
			let of = |kcal| Entry::new((date, time(8)), food("Egg", kcal), 100.0, Unit::Gram);
			// The day itself is not over, and the weeks before are too old.
			let kcal = if (1..=28).contains(&back) {
				2500.0
			} else {
				9000.0
			};
			store.put_entries(&[of(kcal)], None).unwrap();
			store
				.put_weight(Weight {
					date,
					kg: if back > 28 { 95.0 } else { 80.0 },
				})
				.unwrap();
		}
		let body = store.body(day).unwrap().unwrap();
		assert_eq!(body.weight_kg, 80.0);
		assert_eq!((body.records.logged, body.records.weighings), (28, 29));
		assert!((body.records.eaten - 2500.0).abs() < 0.01);
		assert!(body.records.gained_kg.abs() < 1e-9);
		assert_eq!(
			store.body(day - Duration::days(90)).unwrap().unwrap(),
			Body::from(95.0)
		);
	}

	#[test]
	fn a_database_from_before_food_gains_its_tables_and_keeps_its_data() {
		let (_directory, store) = store();
		store
			.write(|db| {
				db.execute_batch(
					"INSERT INTO notes (id,color) VALUES ('n','mint');
					 DROP TABLE food_entries; DROP TABLE food_drinks;
					 DROP TABLE measurement_readings; DROP TABLE food_fasts; DROP TABLE food_library;
					 DROP TABLE food_days; DROP TABLE food_products;
					 PRAGMA user_version=24;",
				)
				.map_err(text)
			})
			.unwrap();
		store
			.put_entries(&[entry(1, 8, "Egg", 150.0)], None)
			.unwrap();
		assert_eq!(store.day(date(1), None).unwrap().entries.len(), 1);
		let color: String = store
			.read(|db| {
				db.query_row("SELECT color FROM notes", [], |row| row.get(0))
					.map_err(text)
			})
			.unwrap();
		assert_eq!(color, "mint");
	}
}

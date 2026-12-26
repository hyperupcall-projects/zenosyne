//! The measurements being followed, and what each came to every day.
//!
//! The parts of the app keep their own records: a workout with its route, an
//! app's hours, what was eaten. What such records come to on a day is a
//! number of its own, and once something follows it (an objective's rule, a
//! habit's rule, a dashboard) it is kept apart from them, in
//! `measurement_days`. Objectives, habits and dashboards read only that. A
//! habit or a screen-time group can then be deleted without taking along the
//! numbers an objective was held against, and a part of the app can keep its
//! records however it likes.
//!
//! [`refresh`] brings the days up to date. It compares how often a part of the
//! app has changed with what the days were last worked out from, so it costs
//! next to nothing when nothing has. The days stay on this device: the records
//! they come from are shared, so every device works out the same ones. What is
//! followed (`measurements`) is shared, with its name.
//!
//! What is written down by hand has no other home, and is read from
//! `measurement_readings` instead (see [`super::store`]).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use super::catalog::{Better, Group, Kind, Metric};
use super::series::{Bucket, Period, Point, Sample};
use super::store::{self, Reading};
use super::{MetricKey, Reader, Result, Unit, parse_number};
use crate::config::ProjectsSettings;
use crate::dashboards::view::{Chart, Content, Series};
use crate::settings::schema::{DASHBOARD_WIDGETS, DASHBOARDS, MEASUREMENT_RULES, MEASUREMENTS};
use crate::task_db::Database;

/// Raised when a series is worked out differently, so that every day is
/// worked out again.
const VERSION: u32 = 1;

/// The day the records are read from: all of them.
const EVER: NaiveDate = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();

/// The last day a date is written with four digits for the year, which the
/// stored days are ordered by.
const LAST: NaiveDate = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

/// A row of `measurements`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Row {
	pub id: MetricKey,
	pub name: String,
	pub unit: Unit,
	pub kind: String,
	pub better: String,
}

impl Row {
	pub(super) fn of(metric: &Metric) -> Self {
		Self {
			id: metric.key.clone(),
			name: metric.name.clone(),
			unit: metric.unit.clone(),
			kind: metric.kind.key().into(),
			better: metric.better.key().into(),
		}
	}

	/// The measurement by its own row alone, for one whose source is gone.
	pub(super) fn metric(&self) -> Metric {
		let metric = Metric::new(
			self.id.clone(),
			self.name.clone(),
			Group::of(&self.id),
			self.unit.clone(),
			Kind::from_key(&self.kind),
		)
		.better(Better::from_key(&self.better));
		if written_by_hand(&self.id) {
			metric.manual()
		} else {
			metric
		}
	}
}

/// Whether its values are readings, rather than worked out from what another
/// part of the app records.
pub(super) fn written_by_hand(key: &MetricKey) -> bool {
	key.as_str().starts_with("custom:") || key.as_str().starts_with("body.")
}

pub(super) fn rows(db: &Connection) -> Result<BTreeMap<MetricKey, Row>> {
	Ok(MEASUREMENTS
		.parsed::<Row>(db, "", [])?
		.into_iter()
		.filter(|row| !row.id.is_empty())
		.map(|row| (row.id.clone(), row))
		.collect())
}

/// What `key` is worked out from: the change counters of the parts of the app
/// that record it, and whether it also changes by the minute.
fn sources(key: &MetricKey) -> (&'static [&'static str], bool) {
	let name = key.parts().0;
	match name.split(['.', '_']).next().unwrap_or(name) {
		// Workouts count towards the energy burned.
		"food" => (&["food", "fitness"], false),
		"fitness" => (&["fitness"], false),
		// The groups are settings.
		"screen" => (&["screen_time", "settings"], false),
		"habit" => (&["doc:habits"], false),
		// The work log is kept with the settings. A session that is running
		// grows, and a night counts once it is over.
		"work" => (&["settings"], true),
		"sleep" => (&["sleep"], true),
		_ => (&[], false),
	}
}

/// What the days of `key` depend on, as of now. While it stays the same, so
/// do they.
fn stamp(db: &Connection, key: &MetricKey, today: NaiveDate) -> Result<String> {
	let (counters, by_minute) = sources(key);
	let now = crate::clock::now();
	let mut stamp = format!("{VERSION}/{today}/{}", now.offset());
	if by_minute {
		stamp.push_str(&format!("/{}:{}", now.hour(), now.minute()));
	}
	stamp.push_str(&crate::local_changes::stamp(db, counters).map_err(text)?);
	Ok(stamp)
}

/// What a part of the app follows measurements for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Follower {
	/// The rule with this ID.
	Rule(String),
	/// The rule of the habit with this ID.
	Habit(String),
	/// The dashboard with this ID.
	Dashboard(String),
}

/// Every measurement something follows, and what does.
pub(super) fn followers(db: &Connection) -> Result<BTreeMap<MetricKey, BTreeSet<Follower>>> {
	#[derive(Deserialize)]
	struct RuleRow {
		id: String,
		measurement: MetricKey,
	}
	let mut found: BTreeMap<MetricKey, BTreeSet<Follower>> = BTreeMap::new();
	let mut add = |key: MetricKey, follower| {
		if !key.is_empty() {
			found.entry(key).or_default().insert(follower);
		}
	};
	for row in MEASUREMENT_RULES.parsed::<RuleRow>(db, "", [])? {
		add(row.measurement, Follower::Rule(row.id));
	}
	for (habit, rule) in store::habit_rules(db)? {
		add(rule.target.metric, Follower::Habit(habit));
	}
	for widget in DASHBOARD_WIDGETS.parsed::<crate::dashboards::Widget>(db, "", [])? {
		let target = widget.body.target.map(|target| target.metric);
		for key in widget.body.metrics.into_iter().chain(target) {
			add(key, Follower::Dashboard(widget.dashboard.clone()));
		}
	}
	Ok(found)
}

/// What the days of every measurement were last worked out from. One that is
/// not here has none.
pub(super) fn stamps(db: &Connection) -> Result<BTreeMap<MetricKey, String>> {
	db.prepare_cached("SELECT measurement, stamp FROM measurement_updates")
		.and_then(|mut query| {
			query
				.query_map([], |row| {
					Ok((MetricKey::new(row.get::<_, String>(0)?), row.get(1)?))
				})?
				.collect()
		})
		.map_err(text)
}

/// The stored days of `key` from `since` to `today`, oldest first.
pub(super) fn days(
	db: &Connection,
	key: &MetricKey,
	since: NaiveDate,
	today: NaiveDate,
) -> Result<Vec<Sample>> {
	let rows: Vec<(String, f64, bool)> = db
		.prepare_cached(
			"SELECT date, value, partial FROM measurement_days
			 WHERE measurement=?1 AND date>=?2 AND date<=?3 ORDER BY date",
		)
		.and_then(|mut query| {
			query
				.query_map(
					params![key.as_str(), since.to_string(), today.to_string()],
					|row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
				)?
				.collect()
		})
		.map_err(text)?;
	Ok(rows
		.into_iter()
		.filter_map(|(date, value, open)| {
			Some(Sample {
				open,
				..Sample::day(date.parse().ok()?, value)
			})
		})
		.collect())
}

/// Writes the days of `key` that differ from what is stored.
fn put_days(db: &Connection, key: &MetricKey, samples: &[Sample]) -> Result<()> {
	let mut old: BTreeMap<NaiveDate, Sample> = days(db, key, EVER, LAST)?
		.into_iter()
		.map(|sample| (sample.date, sample))
		.collect();
	for sample in samples {
		let kept = old.remove(&sample.date);
		if kept.is_none_or(|kept| (kept.value, kept.open) != (sample.value, sample.open)) {
			db.execute(
				"INSERT OR REPLACE INTO measurement_days VALUES (?1,?2,?3,?4)",
				params![
					key.as_str(),
					sample.date.to_string(),
					sample.value,
					sample.open
				],
			)
			.map_err(text)?;
		}
	}
	for date in old.into_keys() {
		db.execute(
			"DELETE FROM measurement_days WHERE measurement=?1 AND date=?2",
			params![key.as_str(), date.to_string()],
		)
		.map_err(text)?;
	}
	Ok(())
}

/// Forgets `key` and its days. What they were worked out from stays.
pub(super) fn forget(db: &Connection, key: &MetricKey) -> Result<()> {
	for sql in [
		"DELETE FROM measurements WHERE id=?1",
		"DELETE FROM measurement_days WHERE measurement=?1",
		"DELETE FROM measurement_updates WHERE measurement=?1",
	] {
		db.execute(sql, [key.as_str()]).map_err(text)?;
	}
	Ok(())
}

/// Starts following whatever something uses, and brings every followed
/// measurement's days up to date. One whose source is gone keeps the days and
/// the name it had.
pub fn refresh(path: &Path, today: NaiveDate) -> Result<()> {
	let mut database = Database::open(path)?;
	let db = database.connection();
	let known = rows(db)?;
	let mut wanted: BTreeSet<MetricKey> = known.keys().cloned().collect();
	wanted.extend(followers(db)?.into_keys());
	wanted.extend(
		db.prepare_cached("SELECT DISTINCT measurement FROM measurement_readings")
			.and_then(|mut query| {
				query
					.query_map([], |row| row.get::<_, String>(0))?
					.collect::<rusqlite::Result<Vec<_>>>()
			})
			.map_err(text)?
			.into_iter()
			.map(MetricKey::new)
			// Its row is what a made up one is, so without it there is none.
			.filter(|key| key.as_str().starts_with("body.")),
	);
	let stored = stamps(db)?;
	let mut behind: Vec<(MetricKey, String)> = Vec::new();
	for key in wanted {
		if key.as_str().starts_with("custom:") {
			continue;
		}
		// Taken before the records are read, so that a change made meanwhile
		// has them read again.
		let stamp = stamp(db, &key, today)?;
		if !known.contains_key(&key) || stored.get(&key) != Some(&stamp) {
			behind.push((key, stamp));
		}
	}
	if behind.is_empty() {
		return Ok(());
	}
	let records = Reader::records(path, EVER, today)?;
	let mut updates = Vec::new();
	for (key, stamp) in behind {
		let metric = records.source(&key)?;
		let samples = match &metric {
			Some(_) if !written_by_hand(&key) => Some(records.samples(&key)?),
			_ => None,
		};
		updates.push((key, metric.as_ref().map(Row::of), samples, stamp));
	}
	let tx = database
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(text)?;
	for (key, row, samples, stamp) in &updates {
		if let Some(row) = row
			&& known.get(key) != Some(row)
		{
			MEASUREMENTS.put(&tx, row)?;
		}
		if let Some(samples) = samples {
			put_days(&tx, key, samples)?;
		}
		tx.execute(
			"INSERT OR REPLACE INTO measurement_updates VALUES (?1,?2)",
			params![key.as_str(), stamp],
		)
		.map_err(text)?;
	}
	tx.commit().map_err(text)
}

/// The measurements whose values are read from `measurement_days`.
pub(super) fn recorded(db: &Connection) -> Result<HashSet<MetricKey>> {
	Ok(stamps(db)?
		.into_keys()
		.filter(|key| !written_by_hand(key))
		.collect())
}

/// What uses a measurement.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Use {
	/// With the objective's ID.
	Objective(u64, String),
	Habit(String),
	Dashboard(String),
}

impl Use {
	/// "Objective: Be under 200 lb".
	pub fn label(&self) -> String {
		match self {
			Self::Objective(_, name) => format!("Objective: {name}"),
			Self::Habit(name) => format!("Habit: {name}"),
			Self::Dashboard(name) => format!("Dashboard: {name}"),
		}
	}
}

/// What the page that lists them says it is for.
pub const DESCRIPTION: &str =
	"The numbers your objectives, habits and dashboards go by, wherever they come from.";
/// What it says while there are none.
pub const NONE_YET: &str = "Nothing is being measured yet. A measurement shows up here once an objective, a habit or a dashboard uses it, or when you make up your own.";
/// What removing one of the person's own takes along.
pub const REMOVES_READINGS: &str = "Everything written down for it goes with it.";

/// How far back the values kept with a [`Measurement`] go.
const RECENT: chrono::Days = chrono::Days::new(89);

/// A measurement being followed, for a list of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
	pub metric: Metric,
	/// Whether what it was measured by is gone, so that no more will come.
	pub ended: bool,
	pub used_by: Vec<Use>,
	/// Its last value and the day it is of, in the unit it is shown in.
	pub latest: Option<(NaiveDate, f64)>,
	/// Its values over the last while, one for each day there is one.
	pub recent: Vec<(NaiveDate, f64)>,
}

impl Measurement {
	/// Whether anything uses it, or numbers for it are written down by hand.
	pub fn in_use(&self) -> bool {
		!self.used_by.is_empty() || (self.metric.manual && self.latest.is_some())
	}

	/// Whether it can be taken off the list: nothing uses it, and it is not one
	/// that another part of the app also reads and writes.
	pub fn can_be_removed(&self) -> bool {
		self.used_by.is_empty() && self.metric.group != Group::Body
	}

	/// Where it comes from: "Body, written down by hand".
	pub fn source(&self) -> String {
		if self.ended {
			format!("{}, no longer recorded", self.metric.group.label())
		} else if self.metric.manual {
			format!("{}, written down by hand", self.metric.group.label())
		} else {
			self.metric.group.label().into()
		}
	}

	/// Its last value: "198.6 lb".
	pub fn value(&self) -> Option<String> {
		self.latest.map(|(_, value)| self.metric.shown.show(value))
	}

	/// The day that value is of: "Dec 3".
	pub fn when(&self, today: NaiveDate) -> Option<String> {
		self.latest.map(|(date, _)| Period::day(date).label(today))
	}

	/// The last few values with their days, the newest first.
	pub fn last(&self, most: usize, today: NaiveDate) -> Vec<(String, String)> {
		(self.recent.iter().rev().take(most))
			.map(|(date, value)| {
				(
					Period::day(*date).label(today),
					self.metric.shown.show(*value),
				)
			})
			.collect()
	}

	/// Whether removing it takes numbers along that are kept nowhere else.
	pub fn is_own(&self) -> bool {
		self.metric.group == Group::Custom
	}

	/// How it went lately, as a dashboard draws it. Nothing for a single value.
	pub fn chart(&self, today: NaiveDate) -> Option<Content> {
		let (first, _) = *self.recent.first()?;
		if self.recent.len() < 2 {
			return None;
		}
		let values: BTreeMap<_, _> = self.recent.iter().copied().collect();
		let points = first
			.iter_days()
			.take_while(|day| *day <= today)
			.map(|day| {
				let value = values.get(&day).copied();
				Point {
					period: Period::day(day),
					value,
					known: value.is_some().into(),
					open: day == today,
				}
			})
			.collect();
		let level = self.metric.kind == Kind::Level;
		Some(Content::Chart(Chart {
			bars: !level,
			series: vec![Series {
				name: self.metric.name.clone(),
				points,
				connects: level,
			}],
			average: None,
			unit: self.metric.shown.clone(),
			bucket: Bucket::Day,
			from_zero: !level,
			rule: None,
			today,
		}))
	}

	/// What is typed, in the unit it is shown in, as a reading of it.
	pub fn reading(&self, typed: &str, at: NaiveDateTime) -> Result<Reading> {
		let value = parse_number(typed).ok_or("Enter a number")?;
		let value = (self.metric.shown)
			.convert(value, &self.metric.unit)
			.unwrap_or(value);
		Ok(Reading::new(self.metric.key.clone(), at, value))
	}
}

/// Every measurement followed, the ones in use first, by name.
pub(super) fn list(reader: &Reader, projects: &ProjectsSettings) -> Result<Vec<Measurement>> {
	let followers = reader.with(followers)?;
	let dashboards: BTreeMap<String, String> = reader
		.with(|db| DASHBOARDS.parsed::<crate::dashboards::Dashboard>(db, "", []))?
		.into_iter()
		.map(|dashboard| (dashboard.id, dashboard.name))
		.collect();
	let today = reader.today();
	let mut found = Vec::new();
	for key in reader.followed() {
		let Some(metric) = reader.metric(key)? else {
			continue;
		};
		let mut used_by: Vec<Use> = Vec::new();
		for follower in followers.get(key).into_iter().flatten() {
			match follower {
				Follower::Rule(rule) => used_by.extend(
					projects
						.all_objectives()
						.filter(|(_, objective)| objective.measured_by() == Some(rule))
						.map(|(_, objective)| Use::Objective(objective.id, objective.name.clone())),
				),
				Follower::Habit(habit) => {
					used_by.extend(reader.habit_name(habit)?.map(Use::Habit));
				}
				Follower::Dashboard(dashboard) => {
					used_by.extend(dashboards.get(dashboard).cloned().map(Use::Dashboard));
				}
			}
		}
		let samples = reader.samples(key)?;
		let shown = |sample: &Sample| (sample.date, metric.value_in(sample.value, &metric.shown));
		let from = samples.partition_point(|sample| sample.date < today - RECENT);
		let recent: BTreeMap<NaiveDate, f64> = samples[from..].iter().map(shown).collect();
		found.push(Measurement {
			ended: reader.source(key)?.is_none(),
			used_by,
			latest: samples.last().map(shown),
			recent: recent.into_iter().collect(),
			metric,
		});
	}
	found.sort_by_cached_key(|one| (!one.in_use(), one.metric.name.to_lowercase()));
	Ok(found)
}

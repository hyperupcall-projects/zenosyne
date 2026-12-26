//! Rules measurements are held against, and the milestones on the way.
//!
//! A rule stands by itself: which measurement, how it is compared, over what
//! stretch, where it started. An objective only names the one it uses
//! ([`crate::config::Objective::rule`]), so what an objective is about and what
//! is counted can each change without the other.
//!
//! The numbers to reach are the rule's **milestones**. "Be under 200 lb" has
//! one. Adding 190 and 180 later makes them the next ones, and 200 stays as
//! what was reached first. They share the rule's comparison and unit, and are
//! gone through from the nearest to the furthest.
//!
//! A milestone is reached once the rule has held for it at some point since
//! the start, and stays reached if it later does not hold any more. That is
//! worked out from the values and never stored, so putting a mistyped reading
//! right puts the milestones right.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
	Agg, Comparison, Definition, Kind, Metric, MetricKey, Period, Reader, Reading, Result, Results,
	Rule, Store, Success, Target, Unit, Window,
};
use crate::config::ProjectsSettings;
use crate::settings::schema::{MEASUREMENT_MILESTONES, MEASUREMENT_READINGS, MEASUREMENT_RULES};

/// One number of a rule to reach.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Milestone {
	pub id: String,
	/// In the rule's unit, as it was typed.
	pub value: f64,
	/// The second number, for a comparison that has one.
	pub other: f64,
	/// When it was set.
	pub added: Option<NaiveDate>,
}

impl Milestone {
	pub fn new(value: f64, other: f64, today: NaiveDate) -> Self {
		Self {
			id: crate::food::new_id(),
			value,
			other,
			added: Some(today),
		}
	}
}

/// A rule for one measurement, with the numbers to reach.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasurementRule {
	pub id: String,
	/// The measurement, and how it is held against each milestone. The numbers
	/// in it are those of the first one.
	target: Target,
	/// Where it started, in the rule's unit, which progress is measured from.
	/// Without it, the first value since then.
	pub started_at: Option<f64>,
	/// From the nearest to the furthest. There is always one.
	milestones: Vec<Milestone>,
}

impl MeasurementRule {
	/// A new rule whose only milestone is the number in `target`.
	pub fn new(target: Target, started_at: Option<f64>, today: NaiveDate) -> Self {
		let milestone = Milestone::new(target.rule.value, target.rule.other, today);
		Self {
			id: crate::food::new_id(),
			target,
			started_at,
			milestones: vec![milestone],
		}
	}

	/// The rule with the ID it had, or a new one, and these milestones.
	/// Nothing without any.
	pub(super) fn with(
		id: Option<String>,
		target: Target,
		started_at: Option<f64>,
		milestones: Vec<Milestone>,
	) -> Option<Self> {
		let mut rule = Self {
			id: id.unwrap_or_else(crate::food::new_id),
			target,
			started_at,
			milestones,
		};
		rule.arrange();
		(!rule.milestones.is_empty()).then_some(rule)
	}

	pub fn measurement(&self) -> &MetricKey {
		&self.target.metric
	}

	/// What the first milestone asks for.
	pub fn first_target(&self) -> &Target {
		&self.target
	}

	pub fn unit(&self) -> &Unit {
		&self.target.unit
	}

	pub fn milestones(&self) -> &[Milestone] {
		&self.milestones
	}

	/// What `milestone` asks for.
	pub fn target(&self, milestone: &Milestone) -> Target {
		Target {
			rule: Rule {
				is: self.target.rule.is,
				value: milestone.value,
				other: milestone.other,
			},
			..self.target.clone()
		}
	}

	/// The rule with everything but its milestones' numbers as in `target`.
	pub fn set_target(&mut self, target: &Target) {
		self.target = target.clone();
		self.arrange();
	}

	/// Another number to reach.
	pub fn add(&mut self, milestone: Milestone) {
		self.milestones.push(milestone);
		self.arrange();
	}

	/// Changes the number of the milestone with `id`.
	pub fn set_value(&mut self, id: &str, value: f64, other: f64) {
		if let Some(milestone) = self.milestones.iter_mut().find(|each| each.id == id) {
			(milestone.value, milestone.other) = (value, other);
		}
		self.arrange();
	}

	/// Takes a milestone away. The last one stays, as a rule without a number
	/// is none.
	pub fn remove(&mut self, id: &str) {
		if self.milestones.len() > 1 {
			self.milestones.retain(|milestone| milestone.id != id);
			self.arrange();
		}
	}

	/// Puts the milestones in the order they are gone through: downwards when
	/// less is asked for, upwards when more is. Ranges keep the order they were
	/// added in.
	fn arrange(&mut self) {
		let by_value = |a: &Milestone, b: &Milestone| a.value.total_cmp(&b.value);
		match self.target.rule.is {
			Comparison::Below | Comparison::AtMost => {
				self.milestones.sort_by(|a, b| by_value(b, a));
			}
			Comparison::AtLeast | Comparison::Above => self.milestones.sort_by(by_value),
			Comparison::Between | Comparison::Near => {}
		}
		if let Some(first) = self.milestones.first() {
			self.target.rule.value = first.value;
			self.target.rule.other = first.other;
		}
	}

	/// Holds the measurement against every milestone since `start`. Nothing
	/// when the measurement is gone.
	pub fn measure(&self, reader: &Reader, start: Option<NaiveDate>) -> Result<Option<Measured>> {
		let Some(metric) = reader.metric(self.measurement())? else {
			return Ok(None);
		};
		let mut steps: Vec<Step> = Vec::new();
		let mut current: Option<(usize, Results)> = None;
		let mut from = self.started_at;
		for (index, milestone) in self.milestones.iter().enumerate() {
			let target = self.target(milestone);
			let Some(results) = reader.results(&target, start, from)? else {
				return Ok(None);
			};
			steps.push(Step {
				milestone: milestone.clone(),
				reached: results.reached_in,
			});
			let done = results.reached_in.is_some();
			if current
				.as_ref()
				.is_none_or(|(at, _)| steps[*at].reached.is_some())
			{
				current = Some((index, results));
			}
			// The way to the next one begins where this one was.
			if done && metric.kind == Kind::Level {
				from = Some(milestone.value);
			}
		}
		let Some((current, results)) = current else {
			return Ok(None);
		};
		let done = steps.iter().filter(|step| step.reached.is_some()).count();
		let progress = if done == steps.len() {
			Some(1.0)
		} else {
			// Without a value there is nothing to say of the one under way.
			match results.progress {
				None if done == 0 => None,
				partly => {
					let partly = partly.unwrap_or_default().min(1.0);
					Some((done as f64 + partly) / steps.len() as f64)
				}
			}
		};
		Ok(Some(Measured {
			metric,
			target: self.target(&self.milestones[current]),
			results,
			steps,
			current,
			progress,
		}))
	}
}

/// How one milestone stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
	pub milestone: Milestone,
	/// When it was reached first.
	pub reached: Option<Period>,
}

/// What an objective has come to by its rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
	pub metric: Metric,
	/// What the milestone under way asks for, or the last one once all are
	/// reached.
	pub target: Target,
	/// The measurement held against it.
	pub results: Results,
	/// Every milestone, in order.
	pub steps: Vec<Step>,
	/// Which of them `target` is.
	pub current: usize,
	/// How far along all of them are, from 0 to 1.
	pub progress: Option<f64>,
}

impl Measured {
	/// How many milestones are reached.
	pub fn done(&self) -> usize {
		self.steps
			.iter()
			.filter(|step| step.reached.is_some())
			.count()
	}

	/// Whether every milestone is.
	pub fn reached(&self) -> bool {
		self.done() == self.steps.len()
	}

	/// Each milestone and how it stands, for a list: "under 190 lb" and
	/// "Reached Dec 3".
	pub fn milestones(&self, today: NaiveDate) -> Vec<(String, String)> {
		(self.steps.iter().enumerate())
			.map(|(place, step)| {
				let mut rule = self.target.rule;
				(rule.value, rule.other) = (step.milestone.value, step.milestone.other);
				let stands = match &step.reached {
					Some(reached) => format!("Reached {}", reached.label(today)),
					None if place == self.current => "Under way".into(),
					None => "Ahead".into(),
				};
				(rule.label(&self.target.unit), stands)
			})
			.collect()
	}

	/// "205 lb · at most 200 lb", and with more than one milestone how many of
	/// them are reached.
	pub fn label(&self) -> String {
		let mut label = format!(
			"{} · {}",
			self.results.summary(&self.target),
			self.target.label(self.metric.kind)
		);
		if self.steps.len() > 1 {
			label.push_str(&format!(
				" · {} of {} milestones",
				self.done(),
				self.steps.len()
			));
		}
		label
	}
}

#[derive(Serialize, Deserialize)]
struct RuleRow {
	id: String,
	measurement: MetricKey,
	comparison: Comparison,
	unit: Unit,
	period: Window,
	aggregate: Agg,
	success: Success,
	started_at: Option<f64>,
}

#[derive(Serialize, Deserialize)]
struct MilestoneRow {
	id: String,
	rule: String,
	value: f64,
	other: f64,
	position: f64,
	added: String,
}

/// Every rule, by its ID. One that has lost its milestones or its measurement
/// is left out.
pub(super) fn read(db: &Connection) -> Result<BTreeMap<String, MeasurementRule>> {
	let mut milestones: BTreeMap<String, Vec<MilestoneRow>> = BTreeMap::new();
	for row in MEASUREMENT_MILESTONES.parsed::<MilestoneRow>(db, "", [])? {
		milestones.entry(row.rule.clone()).or_default().push(row);
	}
	Ok(MEASUREMENT_RULES
		.parsed::<RuleRow>(db, "", [])?
		.into_iter()
		.filter(|row| !row.measurement.is_empty())
		.filter_map(|row| {
			let mut steps = milestones.remove(&row.id)?;
			steps.sort_by(|a, b| a.position.total_cmp(&b.position).then(a.id.cmp(&b.id)));
			let mut rule = MeasurementRule {
				target: Target {
					metric: row.measurement,
					window: row.period,
					agg: row.aggregate,
					rule: Rule {
						is: row.comparison,
						..Rule::default()
					},
					unit: row.unit,
					success: row.success,
				},
				started_at: row.started_at,
				milestones: steps
					.into_iter()
					.map(|step| Milestone {
						id: step.id,
						value: step.value,
						other: step.other,
						added: step.added.parse().ok(),
					})
					.collect(),
				id: row.id,
			};
			rule.arrange();
			Some((rule.id.clone(), rule))
		})
		.collect())
}

/// Writes `rule` and its milestones, and deletes those it no longer has.
pub(super) fn put(db: &Connection, rule: &MeasurementRule) -> Result<()> {
	MEASUREMENT_RULES.put(
		db,
		RuleRow {
			id: rule.id.clone(),
			measurement: rule.target.metric.clone(),
			comparison: rule.target.rule.is,
			unit: rule.target.unit.clone(),
			period: rule.target.window,
			aggregate: rule.target.agg,
			success: rule.target.success,
			started_at: rule.started_at,
		},
	)?;
	let mut gone: BTreeSet<String> = MEASUREMENT_MILESTONES
		.parsed::<MilestoneRow>(db, "WHERE rule=?1", [&rule.id])?
		.into_iter()
		.map(|row| row.id)
		.collect();
	for (position, milestone) in rule.milestones.iter().enumerate() {
		gone.remove(&milestone.id);
		MEASUREMENT_MILESTONES.put(
			db,
			MilestoneRow {
				id: milestone.id.clone(),
				rule: rule.id.clone(),
				value: milestone.value,
				other: milestone.other,
				position: position as f64,
				added: milestone
					.added
					.map_or_else(String::new, |day| day.to_string()),
			},
		)?;
	}
	for id in gone {
		super::store::delete(db, &MEASUREMENT_MILESTONES, &id)?;
	}
	Ok(())
}

pub(super) fn delete(db: &Connection, id: &str) -> Result<()> {
	super::store::delete(db, &MEASUREMENT_RULES, id)?;
	db.execute("DELETE FROM measurement_milestones WHERE rule=?1", [id])
		.map(|_| ())
		.map_err(|error| error.to_string())
}

/// The rules the objectives in `projects` use.
pub fn used(projects: &ProjectsSettings) -> BTreeSet<&str> {
	projects
		.all_objectives()
		.filter_map(|(_, objective)| objective.rule.as_deref())
		.collect()
}

/// How a rule was kept inside an objective until schema 29.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Inside {
	#[serde(flatten)]
	target: Target,
	baseline: Option<f64>,
}

/// Schema 29: the rules objectives held become rows of their own, each with
/// the one milestone it had. Their IDs come from the objective's, so that
/// devices upgraded apart make the same rows. The rows count as older than any
/// edit; the objective naming its rule is an edit like any other.
pub(crate) fn adopt_objectives(tx: &Connection) -> io::Result<()> {
	use rusqlite::OptionalExtension;
	const KEY: &str = "shared.projects";
	let text: Option<String> = tx
		.query_row("SELECT value FROM documents WHERE key=?1", [KEY], |row| {
			row.get(0)
		})
		.optional()
		.map_err(io::Error::other)?;
	let Some(mut document) = text.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
		return Ok(());
	};
	let mut rules = Vec::new();
	let areas = document
		.get_mut("areas")
		.and_then(Value::as_array_mut)
		.into_iter()
		.flatten();
	for objective in areas
		.filter_map(|area| area.get_mut("objectives").and_then(Value::as_array_mut))
		.flatten()
	{
		let Some(fields) = objective.as_object_mut() else {
			continue;
		};
		let (Some(id), Some(inside)) = (
			fields.get("id").and_then(Value::as_u64),
			fields.remove("metric"),
		) else {
			continue;
		};
		if fields.contains_key("rule") {
			continue;
		}
		let inside: Inside = match serde_json::from_value(inside) {
			Ok(inside) => inside,
			Err(error) => {
				log::warn!("leaving out the damaged rule of an objective: {error}");
				continue;
			}
		};
		let id = format!("objective-{id}");
		if inside.target.metric.is_empty() {
			continue;
		}
		fields.insert("rule".into(), id.clone().into());
		let added = fields.get("start").and_then(Value::as_str);
		rules.push(MeasurementRule {
			milestones: vec![Milestone {
				id: format!("{id}/1"),
				value: inside.target.rule.value,
				other: inside.target.rule.other,
				added: added.and_then(|day| day.parse().ok()),
			}],
			id,
			target: inside.target,
			started_at: inside.baseline,
		});
	}
	if rules.is_empty() {
		return Ok(());
	}
	crate::database_sync::store::seeding(tx, || {
		for rule in &rules {
			let key = json!([rule.id]).to_string();
			if !crate::database_sync::store::known(tx, MEASUREMENT_RULES.name, &key)? {
				put(tx, rule).map_err(io::Error::other)?;
			}
		}
		Ok(())
	})?;
	tx.execute(
		"UPDATE documents SET value=?2 WHERE key=?1",
		[KEY, &document.to_string()],
	)
	.map_err(io::Error::other)?;
	Ok(())
}

impl Store {
	/// Every rule, by its ID.
	pub fn rules(&self) -> Result<BTreeMap<String, MeasurementRule>> {
		self.read(read)
	}

	/// Keeps `rule` as it is now, with its milestones.
	pub fn put_rule(&self, rule: &MeasurementRule) -> Result<()> {
		self.write(|db| put(db, rule))
	}

	/// Keeps a new measurement with what is known of it and a rule for it, all
	/// at once.
	pub fn put_measurement(
		&self,
		definition: &Definition,
		readings: &[Reading],
		rule: &MeasurementRule,
	) -> Result<()> {
		self.write(|db| {
			super::store::define(db, definition)?;
			for reading in readings {
				MEASUREMENT_READINGS.put(db, reading)?;
			}
			put(db, rule)
		})
	}

	/// Deletes a rule and its milestones. What it measured stays.
	pub fn delete_rule(&self, id: &str) -> Result<()> {
		self.write(|db| delete(db, id))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn day(number: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, number).unwrap()
	}

	fn store() -> (tempfile::TempDir, Store) {
		let folder = tempfile::tempdir().unwrap();
		let store = Store::at(folder.path().join("zenosyne.sqlite3"));
		(folder, store)
	}

	fn under(value: f64) -> MeasurementRule {
		let target = Target {
			metric: MetricKey::weight(),
			rule: Rule::new(Comparison::Below, value),
			unit: Unit::Pound,
			..Target::default()
		};
		MeasurementRule::new(target, Some(220.0), day(1))
	}

	fn values(rule: &MeasurementRule) -> Vec<f64> {
		rule.milestones().iter().map(|each| each.value).collect()
	}

	fn weigh(store: &Store, date: u32, lb: f64) {
		let kg = Unit::Pound.convert(lb, &Unit::Kilogram).unwrap();
		store.put_weight(day(date), kg).unwrap();
	}

	#[test]
	fn milestones_are_gone_through_from_the_nearest_on() {
		let mut rule = under(200.0);
		rule.add(Milestone::new(180.0, 0.0, day(2)));
		rule.add(Milestone::new(190.0, 0.0, day(3)));
		assert_eq!(values(&rule), [200.0, 190.0, 180.0]);
		let middle = rule.milestones()[1].id.clone();
		rule.set_value(&middle, 175.0, 0.0);
		assert_eq!(values(&rule), [200.0, 180.0, 175.0]);
		rule.remove(&middle);
		let last = rule.milestones()[1].id.clone();
		rule.remove(&last);
		let only = rule.milestones()[0].id.clone();
		rule.remove(&only);
		assert_eq!(values(&rule), [200.0], "one always stays");

		let mut more = under(10.0);
		more.set_target(&Target {
			rule: Rule::new(Comparison::AtLeast, 0.0),
			..more.first_target().clone()
		});
		more.add(Milestone::new(5.0, 0.0, day(2)));
		assert_eq!(values(&more), [5.0, 10.0]);
	}

	#[test]
	fn a_rule_is_kept_with_every_milestone() {
		let (_folder, store) = store();
		let mut rule = under(200.0);
		rule.add(Milestone::new(190.0, 0.0, day(2)));
		store.put_rule(&rule).unwrap();
		assert_eq!(store.rules().unwrap()[&rule.id], rule);
		let first = rule.milestones()[0].id.clone();
		rule.remove(&first);
		rule.started_at = None;
		store.put_rule(&rule).unwrap();
		assert_eq!(store.rules().unwrap()[&rule.id], rule);
		store.delete_rule(&rule.id).unwrap();
		assert!(store.rules().unwrap().is_empty());
		let left: i64 = store
			.read(|db| {
				db.query_row("SELECT count(*) FROM measurement_milestones", [], |row| {
					row.get(0)
				})
				.map_err(|error| error.to_string())
			})
			.unwrap();
		assert_eq!(left, 0);
	}

	#[test]
	fn a_milestone_once_reached_stays_reached_and_the_next_begins_there() {
		let (_folder, store) = store();
		let mut rule = under(200.0);
		rule.add(Milestone::new(190.0, 0.0, day(1)));
		rule.add(Milestone::new(180.0, 0.0, day(1)));
		let measured = |today: u32| {
			let reader = Reader::recent(store.path(), day(today)).unwrap();
			rule.measure(&reader, Some(day(1))).unwrap().unwrap()
		};
		assert_eq!(measured(1).progress, None, "nothing was weighed");
		weigh(&store, 2, 210.0);
		let half = measured(2);
		assert_eq!((half.done(), half.current), (0, 0));
		assert!((half.progress.unwrap() - 0.5 / 3.0).abs() < 1e-9);

		weigh(&store, 3, 199.0);
		weigh(&store, 5, 203.0);
		weigh(&store, 7, 195.0);
		let next = measured(7);
		assert_eq!((next.done(), next.current), (1, 1));
		assert_eq!(next.steps[0].reached, Some(Period::day(day(3))));
		assert_eq!(next.label(), "195 lb · under 190 lb · 1 of 3 milestones");
		// Halfway from the last milestone, not from where it all started.
		assert!((next.progress.unwrap() - 1.5 / 3.0).abs() < 1e-9);
		assert!(!next.reached());

		weigh(&store, 9, 179.0);
		weigh(&store, 11, 185.0);
		let all = measured(11);
		assert!(all.reached());
		assert_eq!(all.progress, Some(1.0));
		assert_eq!(all.current, 2);
	}

	#[test]
	fn what_has_to_hold_often_is_reached_on_the_day_it_first_did() {
		let (_folder, store) = store();
		let pages = Definition::new(
			"Pages",
			Unit::default(),
			Kind::Flow,
			super::super::Better::Higher,
		);
		store.put_definition(&pages).unwrap();
		for (date, count) in [
			(1, 20.0),
			(2, 5.0),
			(3, 25.0),
			(4, 30.0),
			(5, 0.0),
			(6, 0.0),
		] {
			let at = day(date).and_hms_opt(9, 0, 0).unwrap();
			store
				.put_reading(&Reading::new(pages.key(), at, count))
				.unwrap();
		}
		let reached = |success| {
			let target = Target {
				metric: pages.key(),
				agg: Agg::Sum,
				rule: Rule::new(Comparison::AtLeast, 20.0),
				success,
				..Target::default()
			};
			let reader = Reader::recent(store.path(), day(7)).unwrap();
			let rule = MeasurementRule::new(target, None, day(1));
			rule.measure(&reader, Some(day(1))).unwrap().unwrap().steps[0].reached
		};
		assert_eq!(reached(Success::often(2, 3)), Some(Period::day(day(3))));
		assert_eq!(reached(Success::in_a_row(2)), Some(Period::day(day(4))));
		assert_eq!(reached(Success::in_a_row(3)), None);
	}

	/// Until schema 29 an objective held its own rule, and readings and made up
	/// measurements had tables of other names.
	#[test]
	fn what_an_objective_held_becomes_a_rule_of_its_own() {
		let (_folder, store) = store();
		let projects = json!({"items": [], "areas": [{"id": 1, "name": "Personal",
		"goals": [{"id": 5, "name": "Health"}],
		"objectives": [
			{"id": 7, "name": "Be under 200 lb", "goal": 5, "measure": "metric",
			 "start": "2030-05-02", "metric": {"metric": "body.weight", "window": "day",
				"agg": "latest", "rule": {"is": "below", "value": 200.0}, "unit": "lb",
				"success": {"kind": "now", "met": 1, "of": 1}, "baseline": 220.0}},
			{"id": 8, "name": "Tidy up", "goal": 5},
			{"id": 9, "name": "Not chosen yet", "goal": 5, "measure": "metric", "metric": {}}
		]}, {"id": 2, "name": "Work"}]});
		store
			.write(|db| {
				db.execute_batch(
					"DROP TABLE measurements; DROP TABLE measurement_readings;
					 DROP TABLE measurement_rules; DROP TABLE measurement_milestones;
					 DROP TABLE measurement_days; DROP TABLE measurement_updates;
					 CREATE TABLE metric_readings (id TEXT PRIMARY KEY, metric TEXT NOT NULL DEFAULT '', at TEXT NOT NULL DEFAULT '', value TEXT NOT NULL DEFAULT '0', source TEXT NOT NULL DEFAULT 'manual', note TEXT NOT NULL DEFAULT '');
					 CREATE TABLE metric_definitions (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', unit TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'level', better TEXT NOT NULL DEFAULT '');
					 INSERT INTO metric_readings VALUES ('body.weight/2030-05-03','body.weight','2030-05-03T00:00:00','90','manual','');
					 INSERT INTO metric_readings VALUES ('r1','custom:d1','2030-05-03T09:00:00','12','manual','On the train');
					 INSERT INTO metric_definitions VALUES ('d1','Pages','pages','flow','higher');
					 PRAGMA user_version=28;",
				)
				.and_then(|()| {
					db.execute(
						"INSERT INTO documents VALUES ('shared.projects',?1)",
						[projects.to_string()],
					)
				})
				.map(|_| ())
				.map_err(|error| error.to_string())
			})
			.unwrap();

		let rules = store.rules().unwrap();
		assert_eq!(rules.keys().collect::<Vec<_>>(), ["objective-7"]);
		let rule = &rules["objective-7"];
		assert_eq!(rule.first_target().label(Kind::Level), "under 200 lb");
		assert_eq!(rule.started_at, Some(220.0));
		assert_eq!(rule.milestones()[0].added, Some(day(2)));
		let loaded: crate::settings::Loaded<crate::config::Config> =
			crate::settings::load(store.path(), |_| {}).unwrap();
		assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
		let config = loaded.value;
		let work = config.projects.area(2).unwrap();
		assert!(work.objectives.is_empty());
		let projects: Value = crate::task_db::read_document(store.path(), "shared.projects")
			.unwrap()
			.unwrap();
		assert!(projects["areas"][1].get("objectives").is_none());
		let held: Vec<_> = config
			.projects
			.all_objectives()
			.map(|(_, objective)| (objective.id, objective.rule.as_deref()))
			.collect();
		assert_eq!(held, [(7, Some("objective-7")), (8, None), (9, None)]);
		assert_eq!(store.weights().unwrap(), [(day(3), 90.0)]);
		let pages = &store.definitions().unwrap()[0];
		assert_eq!((pages.id.as_str(), pages.name.as_str()), ("d1", "Pages"));
		assert_eq!(
			store.readings(&pages.key()).unwrap()[0].note,
			"On the train"
		);
		let measured =
			super::super::objectives::measure(store.path(), &config.projects, day(4)).unwrap();
		assert_eq!(measured[&7].done(), 1);
		let old: i64 = store
			.read(|db| {
				db.query_row(
					"SELECT count(*) FROM sqlite_master WHERE name LIKE 'metric!_%' ESCAPE '!'",
					[],
					|row| row.get(0),
				)
				.map_err(|error| error.to_string())
			})
			.unwrap();
		assert_eq!(old, 0);
	}
}

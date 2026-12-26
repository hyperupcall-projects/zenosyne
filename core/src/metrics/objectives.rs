//! Objectives measured by a metric: "be under 200 lb", "0 minutes of
//! Instagram a week", "150 g of protein a day, give or take 15".

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;

use super::{
	Better, Comparison, Definition, Edit, Kind, Measured, MeasurementRule, Metric, Reader, Reading,
	Result, Rule, Store, Target, TargetForm, Unit,
};
use crate::config::{Objective, ProjectsSettings};
use crate::life::Measure;

/// What an objective's progress is worked out from that is not kept with it.
pub trait Evidence {
	/// A habit's strength, from 0 to 1.
	fn habit(&self, habit: &str) -> Option<f64>;
	/// How an objective measured by a metric has done, once it is known.
	fn measured(&self, objective: u64) -> Option<&Measured>;
}

/// No evidence of anything.
impl Evidence for () {
	fn habit(&self, _: &str) -> Option<f64> {
		None
	}

	fn measured(&self, _: u64) -> Option<&Measured> {
		None
	}
}

/// How every objective measured by a metric has done, by its ID. One whose
/// metric is gone is left out. Costs nothing when there is none.
pub fn measure(
	path: &Path,
	projects: &ProjectsSettings,
	today: NaiveDate,
) -> Result<BTreeMap<u64, Measured>> {
	let mut measured = BTreeMap::new();
	let named: Vec<(&Objective, &str)> = projects
		.all_objectives()
		.filter_map(|(_, objective)| Some((objective, objective.measured_by()?)))
		.collect();
	if named.is_empty() {
		return Ok(measured);
	}
	let rules = Store::at(path).rules()?;
	let ruled: Vec<(&Objective, &MeasurementRule)> = named
		.into_iter()
		.filter_map(|(objective, rule)| Some((objective, rules.get(rule)?)))
		.collect();
	if ruled.is_empty() {
		return Ok(measured);
	}
	let earliest = today - super::HISTORY;
	let since = ruled
		.iter()
		.map(|(objective, _)| objective.start.unwrap_or(earliest))
		.min()
		.unwrap_or(earliest);
	// A rolling window looks back from its first day.
	let reader = Reader::open(path, since - chrono::Days::new(31), today)?;
	for (objective, rule) in ruled {
		if let Some(found) = rule.measure(&reader, objective.start)? {
			measured.insert(objective.id, found);
		}
	}
	Ok(measured)
}

/// Where a rule for `metric` begins, in the unit of `target`, when the last
/// value was `latest`: a reading starts from where it is now, and an amount
/// from nothing.
pub fn started_at(metric: &Metric, latest: Option<f64>, target: &Target) -> Option<f64> {
	latest
		.filter(|_| metric.kind == Kind::Level)
		.map(|value| metric.value_in(value, &target.unit))
}

impl Objective {
	/// The rule it is measured by, if a measurement is what measures it.
	pub fn measured_by(&self) -> Option<&str> {
		self.rule
			.as_deref()
			.filter(|_| self.measure == Measure::Metric)
	}

	/// What to fill in for it to be measured by `metric`, whose last value is
	/// `latest` (in the metric's own unit): the rule and where it starts. That
	/// is the `rule` it has, for the same measurement. A number it already
	/// aims for becomes the rule if it can be one of this metric.
	pub fn propose(
		&self,
		rule: Option<&MeasurementRule>,
		metric: &Metric,
		latest: Option<f64>,
	) -> (TargetForm, Option<f64>) {
		if let Some(rule) = rule {
			let target = rule.first_target();
			let mut form = TargetForm::edit(target, None);
			form.apply(Edit::Metric(Box::new(metric.clone())));
			if target.metric == metric.key {
				return (TargetForm::edit(target, Some(metric)), rule.started_at);
			}
			let started_at = started_at(metric, latest, form.target());
			return (form, started_at);
		}
		let mut target = Target::for_metric(metric);
		let typed = Unit::parse(&self.unit);
		let unit = if self.unit.trim().is_empty() {
			&metric.shown
		} else {
			&typed
		};
		let Some(wanted) = self
			.target
			.filter(|_| self.measure != Measure::None && unit.converts_to(&metric.unit))
		else {
			return (TargetForm::new(metric), started_at(metric, latest, &target));
		};
		target.unit = unit.clone();
		target.rule.value = wanted;
		if let Some(baseline) = self.baseline {
			target.rule.is = if baseline > wanted {
				Comparison::AtMost
			} else {
				Comparison::AtLeast
			};
		}
		let baseline = self
			.baseline
			.filter(|_| metric.kind == Kind::Level)
			.or_else(|| started_at(metric, latest, &target));
		(TargetForm::edit(&target, Some(metric)), baseline)
	}

	/// What an objective whose number was checked in by hand becomes as a
	/// measurement of its own: the measurement, what was checked in, and the
	/// rule. Nothing without a number to reach.
	pub fn as_measurement(
		&self,
		today: NaiveDate,
	) -> Option<(Definition, Vec<Reading>, MeasurementRule)> {
		let wanted = self.target.filter(|_| self.measure == Measure::Number)?;
		let from = self
			.baseline
			.or_else(|| self.check_ins.first().map(|check_in| check_in.value));
		let less = from.is_some_and(|from| from > wanted);
		let definition = Definition::new(
			&self.name,
			Unit::parse(&self.unit),
			Kind::Level,
			if less { Better::Lower } else { Better::Higher },
		);
		let readings = self
			.check_ins
			.iter()
			.map(|check_in| Reading {
				note: check_in.note.clone(),
				..Reading::new(
					definition.key(),
					check_in.date.and_time(chrono::NaiveTime::MIN),
					check_in.value,
				)
			})
			.collect();
		let mut target = Target::for_metric(&definition.metric());
		target.rule = Rule::new(
			if less {
				Comparison::AtMost
			} else {
				Comparison::AtLeast
			},
			wanted,
		);
		let rule = MeasurementRule::new(target, from, today);
		Some((definition, readings, rule))
	}

	/// Measures it by `rule` from now on. What was checked in by hand stays,
	/// for if it ever is again.
	pub fn measure_by(&mut self, rule: &MeasurementRule, today: NaiveDate) {
		self.start.get_or_insert_with(|| {
			self.check_ins
				.first()
				.map_or(today, |check_in| check_in.date.min(today))
		});
		self.measure = Measure::Metric;
		self.rule = Some(rule.id.clone());
	}
}

#[cfg(test)]
mod tests {
	use super::super::{Success, Window};
	use super::*;
	use crate::config::{PERSONAL_AREA, Pace};

	fn day(number: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, number).unwrap()
	}

	fn objective(projects: &mut ProjectsSettings, name: &str) -> u64 {
		let goal = projects.add_goal(PERSONAL_AREA, name.into()).unwrap();
		projects
			.add_objective(PERSONAL_AREA, goal, name.into())
			.unwrap()
	}

	struct Known(BTreeMap<u64, Measured>);
	impl Evidence for Known {
		fn habit(&self, _: &str) -> Option<f64> {
			None
		}
		fn measured(&self, objective: u64) -> Option<&Measured> {
			self.0.get(&objective)
		}
	}

	#[test]
	fn a_weight_goal_is_measured_by_what_was_weighed() {
		let folder = tempfile::tempdir().unwrap();
		let store = Store::at(folder.path().join("zenosyne.sqlite3"));
		let kg = |lb: f64| Unit::Pound.convert(lb, &Unit::Kilogram).unwrap();
		store.put_weight(day(1), kg(220.0)).unwrap();
		store.put_weight(day(10), kg(205.0)).unwrap();

		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "Be under 200 lb");
		// Checked in by hand until now.
		let edited = projects.objective_mut(id).unwrap();
		edited.measure = Measure::Number;
		edited.unit = "lbs".into();
		edited.baseline = Some(220.0);
		edited.target = Some(200.0);
		edited.check_in(day(2), 219.0, "first".into());
		assert!(
			measure(store.path(), &projects, day(10))
				.unwrap()
				.is_empty()
		);

		let metric = Reader::recent(store.path(), day(10))
			.unwrap()
			.metric(&super::super::MetricKey::weight())
			.unwrap()
			.unwrap();
		let edited = projects.objective_mut(id).unwrap();
		let (form, started_at) = edited.propose(None, &metric, Some(kg(205.0)));
		let rule = MeasurementRule::new(form.finish().unwrap(), started_at, day(10));
		store.put_rule(&rule).unwrap();
		edited.measure_by(&rule, day(10));
		assert_eq!(edited.rule.as_ref(), Some(&rule.id));
		assert_eq!(
			rule.first_target().rule,
			Rule::new(Comparison::AtMost, 200.0)
		);
		assert_eq!(rule.unit(), &Unit::Pound);
		assert_eq!(rule.started_at, Some(220.0));
		assert_eq!(edited.start, Some(day(2)), "when it was first checked in");
		assert_eq!(edited.check_ins.len(), 1, "what was typed is kept");
		assert_eq!((edited.baseline, edited.target), (Some(220.0), Some(200.0)));

		let known = Known(measure(store.path(), &projects, day(10)).unwrap());
		let edited = projects.objective_mut(id).unwrap();
		assert!((edited.progress(&known).unwrap() - 0.75).abs() < 1e-9);
		assert_eq!(
			edited.measure_detail(&known).unwrap(),
			"205 lb · at most 200 lb"
		);
		assert_eq!(edited.pace(day(10), &known), Pace::Open);

		store.put_weight(day(12), kg(199.0)).unwrap();
		let known = Known(measure(store.path(), &projects, day(12)).unwrap());
		let edited = projects.objective_mut(id).unwrap();
		assert_eq!(edited.progress(&known), Some(1.0));
		assert_eq!(edited.pace(day(12), &known), Pace::Reached);
		edited.status = crate::life::Status::Done;
		assert_eq!(edited.pace(day(12), &known), Pace::Done);

		// Having been under it once is what counts, not staying there.
		edited.status = crate::life::Status::Active;
		store.put_weight(day(14), kg(203.0)).unwrap();
		let known = Known(measure(store.path(), &projects, day(14)).unwrap());
		let edited = projects.objective_mut(id).unwrap();
		assert_eq!(edited.pace(day(14), &known), Pace::Reached);
		// A mistyped reading put right was never under it.
		store.put_weight(day(12), kg(209.0)).unwrap();
		let known = Known(measure(store.path(), &projects, day(14)).unwrap());
		let edited = projects.objective_mut(id).unwrap();
		assert_eq!(edited.pace(day(14), &known), Pace::Open);
	}

	#[test]
	fn a_new_goal_starts_from_the_last_reading_and_asks_for_the_number() {
		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "Get lighter");
		let edited = projects.objective_mut(id).unwrap();
		let weight = Metric::new(
			"body.weight",
			"Weight",
			super::super::Group::Body,
			Unit::Kilogram,
			Kind::Level,
		)
		.shown_in(Unit::Pound);
		let (mut form, baseline) = edited.propose(None, &weight, Some(100.0));
		assert!((baseline.unwrap() - 220.462).abs() < 1e-3);
		assert_eq!(form.finish(), Err("Enter a number"));
		form.apply(Edit::Value("200".into()));
		let rule = MeasurementRule::new(form.finish().unwrap(), baseline, day(3));
		edited.measure_by(&rule, day(3));
		assert_eq!(edited.start, Some(day(3)));

		// Choosing it again changes nothing, and another starts over.
		let (same, kept) = edited.propose(Some(&rule), &weight, Some(90.0));
		assert_eq!((same.value.as_str(), kept), ("200", baseline));
		let sleep = Metric::new(
			"sleep.duration",
			"Sleep",
			super::super::Group::Sleep,
			Unit::Minute,
			Kind::Flow,
		);
		let (other, none) = edited.propose(Some(&rule), &sleep, Some(400.0));
		assert_eq!((other.value.as_str(), none), ("", None));
	}

	#[test]
	fn a_number_checked_in_by_hand_can_become_a_measurement() {
		let folder = tempfile::tempdir().unwrap();
		let store = Store::at(folder.path().join("zenosyne.sqlite3"));
		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "Run further");
		let edited = projects.objective_mut(id).unwrap();
		edited.measure = Measure::Number;
		assert_eq!(edited.as_measurement(day(4)), None, "nothing to reach yet");
		edited.unit = "km".into();
		edited.baseline = Some(10.0);
		edited.target = Some(30.0);
		edited.check_in(day(2), 15.0, "windy".into());
		edited.check_in(day(3), 20.0, String::new());
		let before = edited.progress(&());

		let (definition, readings, rule) = edited.as_measurement(day(4)).unwrap();
		store
			.put_measurement(&definition, &readings, &rule)
			.unwrap();
		edited.measure_by(&rule, day(4));
		let known = Known(measure(store.path(), &projects, day(4)).unwrap());
		let edited = projects.objective_mut(id).unwrap();
		assert_eq!(edited.progress(&known), before);
		assert_eq!(
			edited.measure_detail(&known).unwrap(),
			"20 km · at least 30 km"
		);
		assert_eq!(store.readings(&definition.key()).unwrap()[0].note, "windy");
	}

	#[test]
	fn an_objective_keeps_only_the_name_of_its_rule() {
		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "No Instagram");
		let rule = MeasurementRule::new(
			Target {
				metric: "screen.app:com.instagram.android".into(),
				window: Window::Week,
				agg: super::super::Agg::Sum,
				rule: Rule::new(Comparison::AtMost, 0.0),
				unit: Unit::Minute,
				success: Success::in_a_row(4),
			},
			None,
			day(1),
		);
		let folder = tempfile::tempdir().unwrap();
		let store = Store::at(folder.path().join("zenosyne.sqlite3"));
		store.put_rule(&rule).unwrap();
		assert_eq!(store.rules().unwrap()[&rule.id], rule);

		let edited = projects.objective_mut(id).unwrap();
		edited.measure_by(&rule, day(1));
		let json = serde_json::to_value(&projects).unwrap();
		let saved = json["areas"][0]["objectives"][0].as_object().unwrap();
		assert_eq!(
			saved.keys().map(String::as_str).collect::<Vec<_>>(),
			["goal", "id", "measure", "name", "rule", "start"]
		);
		assert_eq!(
			serde_json::from_value::<ProjectsSettings>(json).unwrap(),
			projects
		);
	}

	#[test]
	fn an_objective_whose_measurement_is_gone_has_nothing_to_show() {
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("zenosyne.sqlite3");
		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "Read more");
		let edited = projects.objective_mut(id).unwrap();
		edited.measure = Measure::Metric;
		assert_eq!(edited.measure_detail(&()).unwrap(), "Choose a measurement");
		let rule = MeasurementRule::new(
			Target {
				metric: "custom:gone".into(),
				..Target::default()
			},
			None,
			day(1),
		);
		Store::at(&path).put_rule(&rule).unwrap();
		edited.measure_by(&rule, day(1));
		assert!(measure(&path, &projects, day(1)).unwrap().is_empty());
		let edited = projects.objective_mut(id).unwrap();
		assert_eq!(edited.progress(&()), None);
		assert_eq!(edited.measure_detail(&()).unwrap(), "Nothing recorded yet");
	}
}

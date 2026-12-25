//! Objectives measured by a metric: "be under 200 lb", "0 minutes of
//! Instagram a week", "150 g of protein a day, give or take 15".

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{Comparison, Edit, Kind, Metric, Reader, Result, Results, Target, TargetForm, Unit};
use crate::config::{Objective, ProjectsSettings};
use crate::life::Measure;

/// What an objective is measured by.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ObjectiveRule {
	#[serde(flatten)]
	pub target: Target,
	/// Where it started, in the target's unit, which progress is measured
	/// from. Without it, the first value since the objective began.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub baseline: Option<f64>,
}

/// What an objective has come to by its metric.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
	pub metric: Metric,
	pub results: Results,
}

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
	let ruled: Vec<(&Objective, &ObjectiveRule)> = projects
		.all_objectives()
		.filter(|(_, objective)| objective.measure == Measure::Metric)
		.filter_map(|(_, objective)| Some((objective, objective.metric.as_ref()?)))
		.filter(|(_, rule)| !rule.target.metric.is_empty())
		.collect();
	let mut measured = BTreeMap::new();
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
		let Some(metric) = reader.metric(&rule.target.metric)? else {
			continue;
		};
		if let Some(results) = reader.results(&rule.target, objective.start, rule.baseline)? {
			measured.insert(objective.id, Measured { metric, results });
		}
	}
	Ok(measured)
}

impl Objective {
	/// What to fill in for it to be measured by `metric`, whose last value is
	/// `latest` (in the metric's own unit): the rule and where it starts. A
	/// number it already aims for becomes the rule if it can be one of this
	/// metric.
	pub fn propose(&self, metric: &Metric, latest: Option<f64>) -> (TargetForm, Option<f64>) {
		if let Some(rule) = &self.metric {
			let mut form = TargetForm::edit(&rule.target, None);
			form.apply(Edit::Metric(Box::new(metric.clone())));
			if form.target().metric == rule.target.metric {
				return (TargetForm::edit(&rule.target, Some(metric)), rule.baseline);
			}
			return (form.clone(), self.started_at(metric, latest, form.target()));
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
			return (
				TargetForm::new(metric),
				self.started_at(metric, latest, &target),
			);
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
			.or_else(|| self.started_at(metric, latest, &target));
		(TargetForm::edit(&target, Some(metric)), baseline)
	}

	/// A reading starts from where it is now, and an amount from nothing.
	fn started_at(&self, metric: &Metric, latest: Option<f64>, target: &Target) -> Option<f64> {
		latest
			.filter(|_| metric.kind == Kind::Level)
			.map(|value| metric.value_in(value, &target.unit))
	}

	/// Measures it by `rule` from now on. What was checked in by hand stays,
	/// for if it ever is again.
	pub fn measure_by(&mut self, rule: ObjectiveRule, today: NaiveDate) {
		self.start.get_or_insert_with(|| {
			self.check_ins
				.first()
				.map_or(today, |check_in| check_in.date.min(today))
		});
		self.measure = Measure::Metric;
		self.metric = Some(rule);
	}
}

#[cfg(test)]
mod tests {
	use super::super::{Rule, Store, Success, Window};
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
		let (form, baseline) = edited.propose(&metric, Some(kg(205.0)));
		let target = form.finish().unwrap();
		edited.measure_by(ObjectiveRule { target, baseline }, day(10));
		let rule = edited.metric.clone().unwrap();
		assert_eq!(rule.target.rule, Rule::new(Comparison::AtMost, 200.0));
		assert_eq!(rule.target.unit, Unit::Pound);
		assert_eq!(rule.baseline, Some(220.0));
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
		let (mut form, baseline) = edited.propose(&weight, Some(100.0));
		assert!((baseline.unwrap() - 220.462).abs() < 1e-3);
		assert_eq!(form.finish(), Err("Enter a number"));
		form.apply(Edit::Value("200".into()));
		let target = form.finish().unwrap();
		edited.measure_by(ObjectiveRule { target, baseline }, day(3));
		assert_eq!(edited.start, Some(day(3)));

		// Choosing it again changes nothing, and another starts over.
		let (same, kept) = edited.propose(&weight, Some(90.0));
		assert_eq!((same.value.as_str(), kept), ("200", baseline));
		let sleep = Metric::new(
			"sleep.duration",
			"Sleep",
			super::super::Group::Sleep,
			Unit::Minute,
			Kind::Flow,
		);
		let (other, none) = edited.propose(&sleep, Some(400.0));
		assert_eq!((other.value.as_str(), none), ("", None));
	}

	#[test]
	fn a_goal_is_saved_with_every_part_of_its_rule() {
		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "No Instagram");
		let edited = projects.objective_mut(id).unwrap();
		edited.measure = Measure::Metric;
		edited.metric = Some(ObjectiveRule {
			target: Target {
				metric: "screen.app:com.instagram.android".into(),
				window: Window::Week,
				agg: super::super::Agg::Sum,
				rule: Rule::new(Comparison::AtMost, 0.0),
				unit: Unit::Minute,
				success: Success::in_a_row(4),
			},
			baseline: None,
		});
		let json = serde_json::to_value(&projects).unwrap();
		let saved = &json["areas"][0]["objectives"][0];
		assert_eq!(saved["measure"], "metric");
		assert_eq!(
			saved["metric"],
			serde_json::json!({
				"metric": "screen.app:com.instagram.android",
				"window": "week",
				"agg": "sum",
				"rule": {"is": "at_most", "value": 0.0},
				"unit": "min",
				"success": {"kind": "in_a_row", "met": 4, "of": 4},
			})
		);
		assert_eq!(
			serde_json::from_value::<ProjectsSettings>(json).unwrap(),
			projects
		);
		// Half of a rule, as a merge can leave it for a moment, is still one.
		let half: ObjectiveRule =
			serde_json::from_value(serde_json::json!({"metric": "body.weight"})).unwrap();
		assert_eq!(half.target.metric, super::super::MetricKey::weight());
	}

	#[test]
	fn an_objective_whose_metric_is_gone_has_nothing_to_show() {
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("zenosyne.sqlite3");
		let mut projects = ProjectsSettings::default();
		let id = objective(&mut projects, "Read more");
		let edited = projects.objective_mut(id).unwrap();
		edited.measure = Measure::Metric;
		assert_eq!(
			edited.measure_detail(&()).unwrap(),
			"Choose a number to track"
		);
		edited.metric = Some(ObjectiveRule {
			target: Target {
				metric: "custom:gone".into(),
				..Target::default()
			},
			baseline: None,
		});
		assert!(measure(&path, &projects, day(1)).unwrap().is_empty());
		let edited = projects.objective_mut(id).unwrap();
		assert_eq!(edited.progress(&()), None);
		assert_eq!(edited.measure_detail(&()).unwrap(), "Nothing recorded yet");
	}
}

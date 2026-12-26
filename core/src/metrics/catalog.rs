//! What can be measured: every metric's name, unit and nature.

use serde::{Deserialize, Serialize};

use super::{Agg, MetricKey, Unit};
use crate::food::Nutrient;
use crate::units::{EnergyUnit, Units};

/// Whether a metric's values add up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
	/// Read at a moment, like a weight. Over a time, the latest or the average
	/// says something, and a sum does not.
	#[default]
	Level,
	/// Adds up over a day, like protein or minutes in an app.
	Flow,
}

impl Kind {
	pub const ALL: [Self; 2] = [Self::Level, Self::Flow];

	pub fn label(self) -> &'static str {
		match self {
			Self::Level => "A reading, like a weight",
			Self::Flow => "An amount that adds up, like pages read",
		}
	}

	pub(crate) fn key(self) -> &'static str {
		match self {
			Self::Level => "level",
			Self::Flow => "flow",
		}
	}

	pub(crate) fn from_key(key: &str) -> Self {
		if key == "flow" {
			Self::Flow
		} else {
			Self::Level
		}
	}
}

/// Which way is good, which only colors a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Better {
	/// It depends, so a change is neither good nor bad.
	#[default]
	Neither,
	Higher,
	Lower,
}

impl Better {
	pub const ALL: [Self; 3] = [Self::Neither, Self::Higher, Self::Lower];

	pub fn label(self) -> &'static str {
		match self {
			Self::Neither => "Neither",
			Self::Higher => "Higher",
			Self::Lower => "Lower",
		}
	}

	pub(crate) fn key(self) -> &'static str {
		match self {
			Self::Neither => "",
			Self::Higher => "higher",
			Self::Lower => "lower",
		}
	}

	pub(crate) fn from_key(key: &str) -> Self {
		match key {
			"higher" => Self::Higher,
			"lower" => Self::Lower,
			_ => Self::Neither,
		}
	}

	/// Whether `change` is a good one, when that can be said.
	pub fn is_good(self, change: f64) -> Option<bool> {
		match self {
			_ if change == 0.0 => None,
			Self::Neither => None,
			Self::Higher => Some(change > 0.0),
			Self::Lower => Some(change < 0.0),
		}
	}
}

/// Where a metric comes from, which is how lists of them are divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
	Body,
	Food,
	ScreenTime,
	Habits,
	Work,
	Sleep,
	Fitness,
	Custom,
}

impl Group {
	pub const ALL: [Self; 8] = [
		Self::Custom,
		Self::Body,
		Self::Fitness,
		Self::Food,
		Self::ScreenTime,
		Self::Habits,
		Self::Work,
		Self::Sleep,
	];

	/// The one a key belongs to, when nothing but the key is left.
	pub(super) fn of(key: &MetricKey) -> Self {
		let name = key.parts().0;
		match name.split(['.', '_']).next().unwrap_or(name) {
			"body" => Self::Body,
			"food" => Self::Food,
			"screen" => Self::ScreenTime,
			"habit" => Self::Habits,
			"work" => Self::Work,
			"sleep" => Self::Sleep,
			"fitness" => Self::Fitness,
			_ => Self::Custom,
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Body => "Body",
			Self::Food => "Food",
			Self::ScreenTime => "Screen time",
			Self::Habits => "Habits",
			Self::Work => "Work",
			Self::Sleep => "Sleep",
			Self::Fitness => "Fitness",
			Self::Custom => "Your own",
		}
	}
}

/// Something that is measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
	pub key: MetricKey,
	pub name: String,
	pub group: Group,
	/// The unit its values are in as they are read.
	pub unit: Unit,
	/// The unit it is shown in unless another is chosen.
	pub shown: Unit,
	pub kind: Kind,
	/// What says most about a time longer than a day.
	pub agg: Agg,
	pub better: Better,
	/// Whether it is written down by hand, so that a screen can offer to.
	pub manual: bool,
}

impl Metric {
	pub(super) fn new(
		key: impl Into<MetricKey>,
		name: impl Into<String>,
		group: Group,
		unit: Unit,
		kind: Kind,
	) -> Self {
		Self {
			key: key.into(),
			name: name.into(),
			group,
			shown: unit.clone(),
			unit,
			kind,
			agg: Agg::usual(kind),
			better: Better::Neither,
			manual: false,
		}
	}

	pub(super) fn better(mut self, better: Better) -> Self {
		self.better = better;
		self
	}

	pub(super) fn averaged(mut self) -> Self {
		self.agg = Agg::Mean;
		self
	}

	pub(super) fn manual(mut self) -> Self {
		self.manual = true;
		self
	}

	pub(super) fn shown_in(mut self, unit: Unit) -> Self {
		self.shown = unit;
		self
	}

	/// A value as it is read, in `unit`. The metric's own when they do not
	/// convert.
	pub fn value_in(&self, value: f64, unit: &Unit) -> f64 {
		self.unit.convert(value, unit).unwrap_or(value)
	}

	/// Whether its name has every word of `query`.
	pub fn matches(&self, query: &str) -> bool {
		let text = format!("{} {}", self.name, self.group.label()).to_lowercase();
		query
			.to_lowercase()
			.split_whitespace()
			.all(|word| text.contains(word))
	}
}

impl From<String> for MetricKey {
	fn from(key: String) -> Self {
		Self::new(key)
	}
}

pub(super) const FOOD_WATER: &str = "food.water";
pub(super) const FOOD_EXERCISE: &str = "food.exercise";
pub(super) const FOOD_BURNED: &str = "food.burned";
pub(super) const FOOD_FASTING: &str = "food.fasting";
pub(super) const FITNESS_DISTANCE: &str = "fitness.distance";
pub(super) const FITNESS_DURATION: &str = "fitness.duration";
pub(super) const FITNESS_WORKOUTS: &str = "fitness.workouts";
pub(super) const FITNESS_ENERGY: &str = "fitness.energy";
pub(super) const FITNESS_ASCENT: &str = "fitness.ascent";
pub(super) const FITNESS_STEPS: &str = "fitness.steps";
pub(super) const FITNESS_ACTIVE: &str = "fitness.active_minutes";
pub(super) const WORK_TRACKED: &str = "work.tracked";
pub(super) const WORK_DISTRACTED: &str = "work.distracted";
pub(super) const SLEEP_DURATION: &str = "sleep.duration";

fn energy(units: Units) -> Unit {
	match units.energy {
		EnergyUnit::Kilocalories => Unit::Kilocalorie,
		EnergyUnit::Kilojoules => Unit::Kilojoule,
	}
}

/// The metrics written down by hand that come with the app.
fn readings(units: Units) -> Vec<Metric> {
	let level = |key: &str, name: &str, unit| {
		Metric::new(key, name, Group::Body, unit, Kind::Level).manual()
	};
	vec![
		level("body.weight", "Weight", Unit::Kilogram).shown_in(if units.in_pounds() {
			Unit::Pound
		} else {
			Unit::Kilogram
		}),
		level("body.fat", "Body fat", Unit::Percent),
		level("body.waist", "Waist", Unit::Centimeter).shown_in(if units.in_miles() {
			Unit::Inch
		} else {
			Unit::Centimeter
		}),
		level(
			"body.heart_rate",
			"Resting heart rate",
			Unit::BeatsPerMinute,
		)
		.better(Better::Lower),
		level(
			"body.systolic",
			"Blood pressure (systolic)",
			Unit::MillimeterOfMercury,
		)
		.better(Better::Lower),
		level(
			"body.diastolic",
			"Blood pressure (diastolic)",
			Unit::MillimeterOfMercury,
		)
		.better(Better::Lower),
		level("body.mood", "Mood (1 to 10)", Unit::default())
			.averaged()
			.better(Better::Higher),
	]
}

/// What the Fitness Tracker measures, and with an `activity` (its ID and
/// name) what it measures of that one alone.
pub(super) fn fitness(units: Units, activity: Option<(&str, &str)>) -> Vec<Metric> {
	let flow = |key: &str, name: &str, unit| {
		let (key, name) = match activity {
			Some((id, activity)) => (
				format!("{key}:{id}"),
				format!("{activity} ({})", name.to_lowercase()),
			),
			None => (key.to_owned(), name.to_owned()),
		};
		Metric::new(key, name, Group::Fitness, unit, Kind::Flow).better(Better::Higher)
	};
	let (far, near) = if units.in_miles() {
		(Unit::Mile, Unit::Foot)
	} else {
		(Unit::Kilometer, Unit::Meter)
	};
	let mut metrics = vec![
		flow(FITNESS_DISTANCE, "Distance", Unit::Kilometer).shown_in(far),
		flow(FITNESS_DURATION, "Time active", Unit::Minute),
		flow(FITNESS_WORKOUTS, "Workouts", Unit::default()),
		flow(FITNESS_ENERGY, "Workout energy", Unit::Kilocalorie).shown_in(energy(units)),
		flow(FITNESS_ASCENT, "Ascent", Unit::Meter).shown_in(near),
	];
	if activity.is_none() {
		metrics.extend([
			flow(FITNESS_STEPS, "Steps", Unit::default()).averaged(),
			flow(FITNESS_ACTIVE, "Active minutes", Unit::Minute).averaged(),
		]);
	}
	metrics
}

/// The metrics that are always there, whatever has been recorded.
pub(super) fn built_in(units: Units) -> Vec<Metric> {
	let flow = |key: &str, name: &str, group, unit| Metric::new(key, name, group, unit, Kind::Flow);
	let mut metrics = readings(units);
	metrics.extend(Nutrient::ALL.iter().map(|nutrient| {
		let unit = Unit::parse(nutrient.unit());
		let shown = match unit {
			Unit::Kilocalorie => energy(units),
			_ => unit.clone(),
		};
		flow(
			&format!("food.{}", nutrient.key()),
			nutrient.label(),
			Group::Food,
			unit,
		)
		.averaged()
		.shown_in(shown)
	}));
	metrics.extend([
		flow(FOOD_WATER, "Water", Group::Food, Unit::Milliliter)
			.averaged()
			.better(Better::Higher)
			.shown_in(if units.in_pounds() {
				Unit::FluidOunce
			} else {
				Unit::Milliliter
			}),
		flow(FOOD_EXERCISE, "Exercise", Group::Body, Unit::Minute).better(Better::Higher),
		flow(FOOD_BURNED, "Energy burned", Group::Body, Unit::Kilocalorie)
			.better(Better::Higher)
			.shown_in(energy(units)),
		flow(FOOD_FASTING, "Fasting", Group::Food, Unit::Minute),
		flow(WORK_TRACKED, "Tracked work", Group::Work, Unit::Minute).better(Better::Higher),
		flow(WORK_DISTRACTED, "Distractions", Group::Work, Unit::Minute).better(Better::Lower),
		flow(SLEEP_DURATION, "Sleep", Group::Sleep, Unit::Minute).averaged(),
		flow(
			"screen.total",
			"Screen time",
			Group::ScreenTime,
			Unit::Minute,
		)
		.averaged()
		.better(Better::Lower),
		flow(
			"screen.unlocks",
			"Unlocks",
			Group::ScreenTime,
			Unit::default(),
		)
		.averaged()
		.better(Better::Lower),
		flow(
			"screen.opens",
			"App opens",
			Group::ScreenTime,
			Unit::default(),
		)
		.averaged()
		.better(Better::Lower),
		flow(
			"screen.videos",
			"Short videos",
			Group::ScreenTime,
			Unit::default(),
		)
		.averaged()
		.better(Better::Lower),
		flow(
			"screen.focus",
			"Focus sessions",
			Group::ScreenTime,
			Unit::Minute,
		)
		.better(Better::Higher),
		flow(
			"screen.blocked",
			"Blocked opens",
			Group::ScreenTime,
			Unit::default(),
		),
	]);
	metrics
}

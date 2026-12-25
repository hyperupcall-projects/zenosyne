//! Habits whose days are marked by a number: "at least 150 g of protein" is
//! done on a day with that much, and "no Instagram" kept on a day without it.
//!
//! The marks are worked out as the habits are read and never saved. What is
//! marked by hand always wins.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{Metric, Reader, Result, State, Store, Target, Window};
use crate::habits::{Habit, Kind, Library, Mark};

/// What marks a habit's days.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HabitRule {
	/// Its window is a day, or the days up to each day.
	#[serde(flatten)]
	pub target: Target,
	/// Days before it are left alone. Without one, every day with a number is
	/// marked.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub since: Option<NaiveDate>,
}

impl HabitRule {
	/// "Protein at least 150 g a day".
	pub fn label(&self, metric: &Metric) -> String {
		format!("{} {}", metric.name, self.target.label(metric.kind))
	}
}

/// The windows a rule can have, as a habit is marked day by day.
pub const WINDOWS: [Window; 2] = [Window::Day, Window::Rolling(7)];

/// A habit's days as its rule marks them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Measured {
	/// What it is measured by, unless that is gone.
	pub metric: Option<Metric>,
	pub marks: BTreeMap<NaiveDate, Mark>,
	/// How the day still going on will be marked if nothing more happens.
	pub if_over: Option<(NaiveDate, Mark)>,
}

impl Measured {
	/// The mark of `day` that stands on `today`.
	pub fn mark(&self, day: NaiveDate, today: NaiveDate) -> Option<Mark> {
		self.marks.get(&day).copied().or_else(|| {
			self.if_over
				.filter(|(over, _)| *over == day && day < today)
				.map(|(_, mark)| mark)
		})
	}

	/// Every mark that stands on `today`.
	pub fn on(&self, today: NaiveDate) -> impl Iterator<Item = (NaiveDate, Mark)> {
		self.marks
			.iter()
			.map(|(day, mark)| (*day, *mark))
			.chain(self.if_over.filter(|(day, _)| *day < today))
	}
}

fn mark(kind: Kind, met: bool) -> Mark {
	match (kind, met) {
		(Kind::Yes, true) => Mark::Yes,
		(Kind::Yes, false) | (Kind::No, true) => Mark::No,
		// Doing it is what a habit to avoid counts.
		(Kind::No, false) => Mark::Reps(1),
	}
}

/// The days `rule` marks of `habit`.
pub fn marks(reader: &Reader, habit: &Habit, rule: &HabitRule) -> Result<Measured> {
	let mut target = rule.target.clone();
	if !matches!(target.window, Window::Day | Window::Rolling(_)) {
		target.window = Window::Day;
	}
	let mut measured = Measured {
		metric: reader.metric(&target.metric)?,
		..Measured::default()
	};
	let Some(results) = reader.results(&target, rule.since, None)? else {
		return Ok(measured);
	};
	for one in &results.periods {
		match one.state {
			State::Met => {
				measured
					.marks
					.insert(one.period.end, mark(habit.kind, true));
			}
			State::Missed => {
				measured
					.marks
					.insert(one.period.end, mark(habit.kind, false));
			}
			State::InProgress => {
				measured.if_over = one
					.value
					.map(|value| (one.period.end, mark(habit.kind, target.rule.holds(value))));
			}
			State::Unknown => {}
		}
	}
	Ok(measured)
}

/// Gives every habit that has one its rule, and the marks that go with it.
/// Costs one small read when none has one.
pub fn apply(path: &Path, library: &mut Library, today: NaiveDate) -> Result<()> {
	let mut rules = Store::at(path).habit_rules()?;
	for habit in &mut library.habits {
		habit.measured = None;
		habit.rule = rules.get(&habit.id).cloned();
	}
	if !library
		.habits
		.iter()
		.any(|habit| rules.contains_key(&habit.id))
	{
		return Ok(());
	}
	let earliest = today - super::HISTORY;
	rules.retain(|id, _| library.habit(id).is_some());
	let since = rules
		.values()
		.map(|rule| rule.since.unwrap_or(earliest))
		.min()
		.unwrap_or(earliest);
	// A rolling window looks back from its first day.
	let reader = Reader::open(path, (since - chrono::Days::new(31)).max(earliest), today)?;
	for habit in &mut library.habits {
		if let Some(rule) = rules.get(&habit.id) {
			habit.measured = Some(marks(&reader, habit, rule)?);
		}
	}
	Ok(())
}

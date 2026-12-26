//! How a metric has done against its rule, worked out from its values each
//! time and never stored.

use chrono::NaiveDate;

use super::series::{Sample, total};
use super::{Agg, Kind, Metric, Period, SuccessKind, Target};

/// How one period went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
	Met,
	Missed,
	/// Nothing was recorded, which counts neither for nor against.
	Unknown,
	/// It is not over, and could still go either way.
	InProgress,
}

impl State {
	pub fn label(self) -> &'static str {
		match self {
			Self::Met => "Met",
			Self::Missed => "Missed",
			Self::Unknown => "No data",
			Self::InProgress => "In progress",
		}
	}

	pub fn is_decided(self) -> bool {
		matches!(self, Self::Met | Self::Missed)
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeriodResult {
	pub period: Period,
	/// In the target's unit.
	pub value: Option<f64>,
	/// How many of the period's days were recorded.
	pub known: u32,
	pub state: State,
}

/// The rule beginning or ceasing to hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crossing {
	pub period: Period,
	/// It holds from here on; otherwise it no longer does.
	pub met: bool,
	pub value: f64,
}

impl Crossing {
	/// "Met at 199 lb", "No longer met at 201 lb".
	pub fn label(&self, target: &Target) -> String {
		format!(
			"{} at {}",
			if self.met { "Met" } else { "No longer met" },
			target.unit.show(self.value)
		)
	}
}

/// A target's whole record.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Results {
	/// Oldest first, up to the one holding today.
	pub periods: Vec<PeriodResult>,
	/// The first period the rule held in.
	pub first_met: Option<Period>,
	/// Every time it began or ceased to hold after that, newest first.
	pub crossings: Vec<Crossing>,
	/// Periods it has held in, in a row, up to now. One with nothing recorded
	/// is passed over.
	pub streak: u32,
	pub best_streak: u32,
	/// How many of the last periods that [`super::Success`] looks at were met,
	/// and how many of those it knows nothing about.
	pub recent_met: u32,
	pub recent_unknown: u32,
	/// Whether the target as a whole is reached.
	pub reached: bool,
	/// The first period by whose end it was, even if it no longer is.
	pub reached_in: Option<Period>,
	/// The last reading from before it began, in the target's unit. It shows
	/// where things stand until there is a newer one, and counts for nothing.
	pub before: Option<f64>,
	/// How far along it is, from 0 to 1, when that can be told.
	pub progress: Option<f64>,
}

impl Results {
	/// The last period with a value, and that value.
	pub fn latest(&self) -> Option<&PeriodResult> {
		self.periods.iter().rev().find(|one| one.value.is_some())
	}

	/// Where it stands: its last value, even one from before it began.
	pub fn now(&self) -> Option<f64> {
		self.latest().and_then(|one| one.value).or(self.before)
	}

	pub fn current(&self) -> Option<&PeriodResult> {
		self.periods.last()
	}

	/// Whether the rule holds, going by the last period that settled it.
	pub fn holds(&self) -> Option<bool> {
		self.periods
			.iter()
			.rev()
			.find(|one| one.state.is_decided())
			.map(|one| one.state == State::Met)
	}

	/// The last period in which the rule began or ceased to hold as it does
	/// now: since when it has been met, or missed.
	pub fn since(&self) -> Option<Period> {
		match self.crossings.first() {
			Some(crossing) => Some(crossing.period),
			None if self.holds() == Some(true) => self.first_met,
			None => None,
		}
	}

	pub fn count(&self, state: State) -> u32 {
		self.periods.iter().filter(|one| one.state == state).count() as u32
	}

	/// The record in lines of a name and what it is, for a list.
	pub fn facts(&self, target: &Target, today: NaiveDate) -> Vec<(&'static str, String)> {
		let nouns = |count: u32| {
			crate::life::plural(
				count as usize,
				target.window.noun(),
				&format!("{}s", target.window.noun()),
			)
		};
		let mut facts = Vec::new();
		if let Some(first) = self.first_met {
			facts.push(("First met", first.label(today)));
		}
		if let (Some(since), Some(holds)) = (self.since(), self.holds())
			&& Some(since) != self.first_met
		{
			let name = if holds { "Met since" } else { "Missed since" };
			facts.push((name, since.label(today)));
		}
		let (met, missed) = (self.count(State::Met), self.count(State::Missed));
		if met + missed > 0 {
			facts.push(("Met", format!("{met} of {}", nouns(met + missed))));
			let best = if self.best_streak > self.streak {
				format!(" (best {})", self.best_streak)
			} else {
				String::new()
			};
			facts.push(("Streak", format!("{}{best}", nouns(self.streak))));
		}
		let unknown = self.count(State::Unknown);
		if unknown > 0 {
			facts.push(("Without data", nouns(unknown)));
		}
		facts
	}

	/// How it stands, in a few words: "198.6 lb", "5 of the last 7 days",
	/// "2 of 4 weeks in a row".
	pub fn summary(&self, target: &Target) -> String {
		let (met, of) = target.success.counts();
		let nouns = |count: u32| {
			let noun = target.window.noun();
			if count == 1 {
				noun.to_owned()
			} else {
				format!("{noun}s")
			}
		};
		match target.success.kind {
			SuccessKind::Now => match self.now() {
				Some(value) => target.unit.show(value),
				None => "Nothing recorded yet".into(),
			},
			SuccessKind::Often => {
				let unknown = match self.recent_unknown {
					0 => String::new(),
					count => format!(", {count} without data"),
				};
				format!(
					"{} of the last {of} {}{unknown} (goal {met})",
					self.recent_met,
					nouns(of)
				)
			}
			SuccessKind::InARow => format!("{} of {met} {} in a row", self.streak, nouns(met)),
		}
	}
}

impl Target {
	/// Holds `samples` (oldest first, in the metric's unit) against the rule,
	/// from `start` or the first of them to `today`. `baseline` is where a
	/// reading started, in the target's unit; without one its first value is
	/// taken.
	pub(super) fn evaluate(
		&self,
		metric: &Metric,
		samples: &[Sample],
		start: Option<NaiveDate>,
		baseline: Option<f64>,
		today: NaiveDate,
	) -> Results {
		let first = samples.first().map(|sample| sample.date);
		let Some(from) = start.or(first).filter(|from| *from <= today) else {
			return Results::default();
		};
		let periods: Vec<PeriodResult> = self
			.window
			.periods(start, from, today)
			.into_iter()
			.map(|period| {
				let point = total(samples, period, self.agg);
				let value = point.value.map(|value| metric.value_in(value, &self.unit));
				PeriodResult {
					period,
					value,
					known: point.known,
					state: match self.state(metric.kind, value, period.end >= today, point.open) {
						// It ended without anyone seeing how.
						State::InProgress if period.end < today => State::Unknown,
						state => state,
					},
				}
			})
			.collect();
		let before = samples
			.iter()
			.rev()
			.find(|sample| sample.date < from)
			.filter(|_| metric.kind == Kind::Level)
			.map(|sample| metric.value_in(sample.value, &self.unit));
		let mut results = Results {
			periods,
			before,
			..Results::default()
		};
		self.tally(&mut results);
		results.reached = match self.success.kind {
			SuccessKind::Now => results.holds() == Some(true),
			SuccessKind::Often => results.recent_met >= self.success.counts().0,
			SuccessKind::InARow => results.best_streak >= self.success.counts().0,
		};
		results.reached_in = self.reached_in(&results);
		results.progress = self.progress(metric.kind, &results, baseline);
		results
	}

	/// The first period by whose end the target as a whole was reached.
	fn reached_in(&self, results: &Results) -> Option<Period> {
		let (met, of) = self.success.counts();
		let periods = &results.periods;
		match self.success.kind {
			SuccessKind::Now => results.first_met,
			SuccessKind::InARow => {
				let mut streak = 0;
				periods.iter().find_map(|one| {
					match one.state {
						State::Met => streak += 1,
						State::Missed => streak = 0,
						State::Unknown | State::InProgress => {}
					}
					(streak >= met).then_some(one.period)
				})
			}
			SuccessKind::Often => periods.iter().enumerate().find_map(|(last, one)| {
				let first = (last + 1).saturating_sub(of as usize);
				let held = periods[first..=last]
					.iter()
					.filter(|one| one.state == State::Met)
					.count();
				(held >= met as usize).then_some(one.period)
			}),
		}
	}

	/// How a period went with `value`, which can still grow if it is
	/// `running` or was not measured to its end (`open`).
	fn state(&self, kind: Kind, value: Option<f64>, running: bool, open: bool) -> State {
		let decide = |met| if met { State::Met } else { State::Missed };
		let running = running || open;
		match value {
			None if running => State::InProgress,
			None => State::Unknown,
			Some(value) if !running || kind == Kind::Level => decide(self.rule.holds(value)),
			// Only a total and a highest day can do nothing but grow.
			Some(value) if matches!(self.agg, Agg::Sum | Agg::Max) => {
				self.rule.settled(value).map_or(State::InProgress, decide)
			}
			Some(_) => State::InProgress,
		}
	}

	fn tally(&self, results: &mut Results) {
		let mut before = None;
		for one in &results.periods {
			let (State::Met | State::Missed, Some(value)) = (one.state, one.value) else {
				continue;
			};
			let met = one.state == State::Met;
			if met {
				results.streak += 1;
				results.best_streak = results.best_streak.max(results.streak);
			} else {
				results.streak = 0;
			}
			let crossed = before.is_some_and(|before| before != met);
			if met && results.first_met.is_none() {
				results.first_met = Some(one.period);
			} else if crossed {
				results.crossings.push(Crossing {
					period: one.period,
					met,
					value,
				});
			}
			before = Some(met);
		}
		results.crossings.reverse();
		let (_, of) = self.success.counts();
		// The one still running is only looked at once it is settled.
		let recent = results
			.periods
			.iter()
			.rev()
			.skip_while(|one| one.state == State::InProgress)
			.take(of as usize);
		for one in recent {
			match one.state {
				State::Met => results.recent_met += 1,
				State::Unknown => results.recent_unknown += 1,
				_ => {}
			}
		}
	}

	fn progress(&self, kind: Kind, results: &Results, baseline: Option<f64>) -> Option<f64> {
		if results.reached {
			return Some(1.0);
		}
		let share = |done: u32, of: u32| Some((f64::from(done) / f64::from(of)).min(1.0));
		let (met, _) = self.success.counts();
		match self.success.kind {
			SuccessKind::Often => share(results.recent_met, met),
			SuccessKind::InARow => share(results.streak, met),
			SuccessKind::Now => {
				let now = results.now()?;
				let first = || {
					results
						.periods
						.iter()
						.find_map(|one| one.value)
						.unwrap_or(now)
				};
				let from = match kind {
					Kind::Level => baseline.unwrap_or_else(first),
					Kind::Flow => baseline.unwrap_or(0.0),
				};
				let (low, high) = self.rule.band();
				// The nearer side of what is fine, coming from where it began.
				let edge = match (low, high) {
					(Some(low), _) if from < low => low,
					(_, Some(high)) if from > high => high,
					// It began where it should be and has left since.
					_ => return Some(0.0),
				};
				crate::life::number_progress(from, edge, now)
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::super::{Better, Comparison, Group, Rule, Success, Unit, Window};
	use super::*;

	fn day(number: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, number).unwrap()
	}
	fn samples(values: &[(u32, f64)]) -> Vec<Sample> {
		values
			.iter()
			.map(|(date, value)| Sample::day(day(*date), *value))
			.collect()
	}
	fn metric(unit: Unit, kind: Kind) -> Metric {
		Metric::new("a", "A", Group::Custom, unit, kind).better(Better::Lower)
	}
	fn target(unit: Unit, agg: Agg, window: Window, rule: Rule, success: Success) -> Target {
		Target {
			metric: "a".into(),
			window,
			agg,
			rule,
			unit,
			success,
		}
	}
	fn states(results: &Results) -> Vec<State> {
		results.periods.iter().map(|one| one.state).collect()
	}
	use State::{InProgress, Met, Missed, Unknown};

	/// "Be under 200 lb", weighed in kilograms.
	#[test]
	fn a_weight_is_under_its_limit_from_the_day_it_is() {
		let weight = metric(Unit::Kilogram, Kind::Level);
		let goal = target(
			Unit::Pound,
			Agg::Latest,
			Window::Day,
			Rule::new(Comparison::Below, 200.0),
			Success::default(),
		);
		let kg = |lb: f64| Unit::Pound.convert(lb, &Unit::Kilogram).unwrap();
		let weighed = samples(&[
			(1, kg(210.0)),
			(3, kg(200.0)),
			(5, kg(199.0)),
			(6, kg(201.0)),
			(9, kg(198.0)),
		]);
		let at = |today| goal.evaluate(&weight, &weighed[..], None, None, day(today));
		let results = at(9);
		assert_eq!(
			states(&results),
			[
				Missed, Unknown, Missed, Unknown, Met, Missed, Unknown, Unknown, Met
			]
		);
		assert_eq!(results.first_met, Some(Period::day(day(5))));
		let crossings: Vec<_> = results
			.crossings
			.iter()
			.map(|one| (one.period.start, one.met))
			.collect();
		assert_eq!(crossings, [(day(9), true), (day(6), false)]);
		assert_eq!(results.since(), Some(Period::day(day(9))));
		assert!(results.reached);
		assert_eq!(results.progress, Some(1.0));
		assert_eq!(results.summary(&goal), "198 lb");
		let facts: Vec<_> = results
			.facts(&goal, day(9))
			.into_iter()
			.map(|(name, value)| format!("{name}: {value}"))
			.collect();
		assert_eq!(
			facts,
			[
				"First met: May 5",
				"Met since: May 9",
				"Met: 2 of 5 days",
				"Streak: 1 day",
				"Without data: 4 days",
			]
		);
		assert_eq!(results.crossings[1].label(&goal), "No longer met at 201 lb");
		// Days without weighing do not undo it.
		assert!(at(12).reached);

		let halfway = goal.evaluate(&weight, &weighed[..2], None, Some(220.0), day(4));
		assert!(!halfway.reached, "200 lb is not under 200 lb");
		assert!((halfway.progress.unwrap() - 1.0).abs() < 1e-9);
		let first = goal.evaluate(&weight, &weighed[..1], None, Some(220.0), day(1));
		assert!((first.progress.unwrap() - 0.5).abs() < 1e-9);
	}

	/// "0 minutes of an app a week".
	#[test]
	fn a_week_without_an_app_is_only_met_once_it_is_over() {
		let app = metric(Unit::Minute, Kind::Flow);
		let goal = target(
			Unit::Minute,
			Agg::Sum,
			Window::Week,
			Rule::new(Comparison::AtMost, 0.0),
			Success::in_a_row(2),
		);
		// Measured every day: used on the 3rd only.
		let used: Vec<_> = (1..=24)
			.map(|date| (date, if date == 3 { 4.0 } else { 0.0 }))
			.collect();
		let at = |today: u32| {
			goal.evaluate(
				&app,
				&samples(&used[..today as usize]),
				Some(day(1)),
				None,
				day(today),
			)
		};
		assert_eq!(states(&at(2)), [InProgress]);
		assert_eq!(states(&at(3)), [Missed], "already missed");
		assert_eq!(
			states(&at(14)),
			[Missed, InProgress],
			"today can still go wrong"
		);
		assert_eq!(states(&at(15)), [Missed, Met, InProgress]);
		assert_eq!(at(15).streak, 1);
		assert!(!at(15).reached);
		assert_eq!(at(15).progress, Some(0.5));
		assert_eq!(at(15).summary(&goal), "1 of 2 weeks in a row");
		assert!(at(22).reached);
	}

	/// "150 g of protein a day, give or take 15".
	#[test]
	fn a_day_without_a_record_is_unknown_and_not_a_miss() {
		let protein = metric(Unit::Gram, Kind::Flow);
		let goal = target(
			Unit::Gram,
			Agg::Sum,
			Window::Day,
			Rule::near(150.0, 15.0),
			Success::often(3, 5),
		);
		let eaten = samples(&[(1, 140.0), (2, 100.0), (4, 165.0), (5, 150.0), (6, 60.0)]);
		let results = goal.evaluate(&protein, &eaten, None, None, day(6));
		assert_eq!(
			states(&results),
			[Met, Missed, Unknown, Met, Met, InProgress]
		);
		assert_eq!((results.recent_met, results.recent_unknown), (3, 1));
		assert!(results.reached);
		assert_eq!(results.streak, 2, "an unknown day does not end a streak");
		assert_eq!(
			results.summary(&goal),
			"3 of the last 5 days, 1 without data (goal 3)"
		);
	}

	#[test]
	fn a_day_the_phone_did_not_see_the_end_of_only_counts_against() {
		let app = metric(Unit::Minute, Kind::Flow);
		let goal = target(
			Unit::Minute,
			Agg::Sum,
			Window::Day,
			Rule::new(Comparison::AtMost, 10.0),
			Success::often(1, 7),
		);
		let mut used = samples(&[(1, 5.0), (2, 5.0), (3, 50.0), (4, 5.0)]);
		for sample in &mut used[1..] {
			sample.open = true;
		}
		let results = goal.evaluate(&app, &used, None, None, day(4));
		assert_eq!(states(&results), [Met, Unknown, Missed, InProgress]);
	}

	#[test]
	fn an_amount_to_reach_is_met_the_moment_it_is_reached() {
		let exercise = metric(Unit::Minute, Kind::Flow);
		let goal = target(
			Unit::Hour,
			Agg::Sum,
			Window::Week,
			Rule::new(Comparison::AtLeast, 2.0),
			Success::default(),
		);
		let done = samples(&[(6, 60.0), (7, 0.0), (8, 60.0)]);
		let at = |today| {
			goal.evaluate(
				&exercise,
				&samples(&[(6, 60.0), (7, 0.0)]),
				None,
				None,
				day(today),
			)
		};
		assert_eq!(states(&at(7)), [InProgress]);
		assert_eq!(at(7).progress, Some(0.5));
		let results = goal.evaluate(&exercise, &done, None, None, day(8));
		assert_eq!(states(&results), [Met]);
	}

	#[test]
	fn a_rolling_average_smooths_the_readings() {
		let weight = metric(Unit::Kilogram, Kind::Level);
		let goal = target(
			Unit::Kilogram,
			Agg::Mean,
			Window::Rolling(3),
			Rule::new(Comparison::Below, 80.0),
			Success::default(),
		);
		let weighed = samples(&[(1, 82.0), (2, 79.0), (3, 78.5), (4, 80.5)]);
		let results = goal.evaluate(&weight, &weighed, None, None, day(4));
		assert_eq!(states(&results), [Missed, Missed, Met, Met]);
	}

	#[test]
	fn a_reading_from_before_it_began_says_where_it_starts_and_settles_nothing() {
		let weight = metric(Unit::Kilogram, Kind::Level);
		let mut goal = Target::for_metric(&weight);
		goal.rule = Rule::new(Comparison::Below, 80.0);
		let weighed = samples(&[(1, 90.0), (3, 85.0)]);
		let at = |baseline| goal.evaluate(&weight, &weighed, Some(day(4)), baseline, day(5));
		let results = at(Some(90.0));
		assert_eq!(states(&results), [Unknown, InProgress]);
		assert_eq!(results.summary(&goal), "85 kg");
		assert_eq!(results.progress, Some(0.5));
		assert_eq!(at(None).progress, Some(0.0));
		assert!(!results.reached);
	}

	#[test]
	fn nothing_recorded_gives_nothing_to_judge() {
		let weight = metric(Unit::Kilogram, Kind::Level);
		let goal = Target::for_metric(&weight);
		let none = goal.evaluate(&weight, &[], None, None, day(4));
		assert_eq!(none, Results::default());
		assert_eq!(none.summary(&goal), "Nothing recorded yet");
		let begun = goal.evaluate(&weight, &[], Some(day(2)), None, day(4));
		assert_eq!(states(&begun), [Unknown, Unknown, InProgress]);
		assert_eq!(begun.progress, None);
		// It has not begun.
		let later = goal.evaluate(&weight, &[], Some(day(9)), None, day(4));
		assert!(later.periods.is_empty());
	}
}

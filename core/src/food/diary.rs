// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `intake_entity.dart`,
// `tracked_day_entity.dart`, `user_activity_entity.dart`,
// `water_intake_entity.dart`, `weight_log_entity.dart`,
// `fasting_session_entity.dart` and `daily_nutrient_panel.dart`.

//! What was eaten, drunk, done and weighed, and what a day adds up to.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

use super::activities;
use super::item::{Food, Unit};
use super::meals::Meal;
use super::nutrients::{Nutrient, Nutrients, Total, total};
use super::profile::{Goals, Target};

/// How far over or under the goal a day still counts as on track.
const OVER_KCAL: f64 = 500.0;
const UNDER_KCAL: f64 = 1000.0;

/// Something eaten.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
	pub id: String,
	pub date: NaiveDate,
	/// By the clock on the wall, so travelling does not move a meal.
	pub time: NaiveTime,
	/// Follows from the time, see [`Meal`].
	pub meal: Meal,
	/// The food as it was then.
	pub food: Food,
	pub amount: f64,
	pub unit: Unit,
}

impl Entry {
	pub fn new(at: (NaiveDate, NaiveTime), food: Food, amount: f64, unit: Unit) -> Self {
		Self {
			id: super::new_id(),
			date: at.0,
			time: at.1,
			meal: Meal::at(at.1),
			food,
			amount,
			unit,
		}
	}

	/// The same, eaten at another time of its day.
	pub fn eaten_at(self, time: NaiveTime) -> Self {
		Self {
			time,
			meal: Meal::at(time),
			..self
		}
	}

	/// The same food again, as an entry of its own.
	pub fn again(&self, at: (NaiveDate, NaiveTime)) -> Self {
		Self::new(at, self.food.clone(), self.amount, self.unit)
	}

	pub fn nutrients(&self) -> Nutrients {
		self.food.nutrients(self.amount, self.unit)
	}

	/// Its energy, or zero when the food does not say.
	pub fn kcal(&self) -> f64 {
		self.nutrients().kcal.unwrap_or(0.0)
	}

	pub fn amount_label(&self) -> String {
		self.food.amount_label(self.amount, self.unit)
	}
}

/// An activity that burned energy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workout {
	pub id: String,
	pub date: NaiveDate,
	pub time: NaiveTime,
	/// See [`activities::by_code`]; [`activities::CUSTOM_CODE`] for one typed
	/// in.
	pub code: String,
	pub name: String,
	pub minutes: f64,
	pub kcal: f64,
}

impl Workout {
	pub fn kind(&self) -> activities::Kind {
		activities::by_code(&self.code).map_or(activities::Kind::Custom, |activity| activity.kind)
	}
}

/// A drink of water.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drink {
	pub id: String,
	pub date: NaiveDate,
	pub time: NaiveTime,
	pub ml: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Weight {
	pub date: NaiveDate,
	pub kg: f64,
}

/// A timed fast. It runs until it is completed or cancelled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fast {
	pub id: String,
	pub started_at: DateTime<Utc>,
	pub minutes: i64,
	pub ended_at: Option<DateTime<Utc>>,
}

/// The lengths of a fast one tap away, in hours.
pub const FAST_HOURS: [i64; 5] = [13, 16, 18, 20, 36];
pub const MAX_FAST_HOURS: i64 = 96;

impl Fast {
	pub fn is_running(&self) -> bool {
		self.ended_at.is_none()
	}

	pub fn target(&self) -> DateTime<Utc> {
		self.started_at + chrono::Duration::minutes(self.minutes)
	}

	pub fn elapsed(&self, now: DateTime<Utc>) -> chrono::Duration {
		(self.ended_at.unwrap_or(now) - self.started_at).max(chrono::Duration::zero())
	}

	/// What is left until the target, or `None` once it is reached.
	pub fn left(&self, now: DateTime<Utc>) -> Option<chrono::Duration> {
		let left = self.target() - now;
		(left > chrono::Duration::zero()).then_some(left)
	}

	pub fn progress(&self, now: DateTime<Utc>) -> f64 {
		let seconds = (self.minutes * 60) as f64;
		if seconds <= 0.0 {
			return 1.0;
		}
		(self.elapsed(now).num_seconds() as f64 / seconds).clamp(0.0, 1.0)
	}
}

/// How the entries of a day are ordered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
	#[default]
	Time,
	Energy,
	Protein,
	Carbs,
	Fat,
}

impl Order {
	pub const ALL: [Self; 5] = [
		Self::Time,
		Self::Energy,
		Self::Protein,
		Self::Carbs,
		Self::Fat,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Time => "Time",
			Self::Energy => "Energy",
			Self::Protein => "Protein",
			Self::Carbs => "Carbs",
			Self::Fat => "Fat",
		}
	}

	pub fn sort(self, entries: &mut [&Entry]) {
		let nutrient = match self {
			Self::Time => {
				entries.sort_by(|a, b| (a.time, &a.id).cmp(&(b.time, &b.id)));
				return;
			}
			Self::Energy => Nutrient::Energy,
			Self::Protein => Nutrient::Protein,
			Self::Carbs => Nutrient::Carbs,
			Self::Fat => Nutrient::Fat,
		};
		let amount = |entry: &Entry| entry.nutrients().get(nutrient).unwrap_or(0.0);
		entries.sort_by(|a, b| amount(b).total_cmp(&amount(a)));
	}
}

/// How a day went against its goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
	OnTrack,
	OffTrack,
}

/// Everything recorded on one day.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Day {
	pub entries: Vec<Entry>,
	pub workouts: Vec<Workout>,
	/// The workouts the Fitness Tracker has. They count like the others, and
	/// are changed there.
	pub recorded: Vec<Workout>,
	pub drinks: Vec<Drink>,
	/// The goals of that day, or today's for a day without its own. `None`
	/// before there is a profile.
	pub goals: Option<Goals>,
}

impl Day {
	pub fn is_empty(&self) -> bool {
		self.entries.is_empty() && self.exercise().next().is_none() && self.drinks.is_empty()
	}

	pub fn nutrients(&self) -> Vec<Nutrients> {
		self.entries.iter().map(Entry::nutrients).collect()
	}

	pub fn total(&self, nutrient: Nutrient) -> Total {
		total(&self.nutrients(), nutrient)
	}

	pub fn eaten_kcal(&self) -> f64 {
		self.entries.iter().map(Entry::kcal).sum()
	}

	/// Every workout, wherever it was recorded.
	pub fn exercise(&self) -> impl Iterator<Item = &Workout> {
		self.workouts.iter().chain(&self.recorded)
	}

	pub fn burned_kcal(&self) -> f64 {
		self.exercise().map(|workout| workout.kcal).sum()
	}

	/// The day's goal, with what activity earned.
	pub fn goal_kcal(&self) -> Option<f64> {
		self.goals.map(|goals| goals.kcal_with(self.burned_kcal()))
	}

	/// Grams of a macro eaten, and its goal.
	pub fn macro_progress(&self, nutrient: Nutrient) -> (f64, Option<f64>) {
		(
			self.total(nutrient).value.unwrap_or(0.0),
			self.goals
				.map(|goals| goals.grams(nutrient, self.burned_kcal())),
		)
	}

	pub fn water_ml(&self) -> f64 {
		self.drinks.iter().map(|drink| drink.ml).sum()
	}

	pub fn ordered(&self, order: Order) -> Vec<&Entry> {
		let mut entries: Vec<&Entry> = self.entries.iter().collect();
		order.sort(&mut entries);
		entries
	}

	/// `None` for a day with nothing eaten, which says nothing.
	pub fn rating(&self) -> Option<Rating> {
		if self.entries.is_empty() {
			return None;
		}
		rate(self.eaten_kcal(), self.goal_kcal()?)
	}
}

pub(super) fn rate(eaten: f64, goal: f64) -> Option<Rating> {
	let over = eaten - goal;
	Some(if over < OVER_KCAL && over > -UNDER_KCAL {
		Rating::OnTrack
	} else {
		Rating::OffTrack
	})
}

/// One line of the nutrients panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLine {
	pub target: Target,
	/// What was eaten, or the average of the days it covers.
	pub total: Total,
}

impl PanelLine {
	/// How much of the reference was reached; above 1 is beyond it.
	pub fn part(&self) -> f64 {
		self.total.value.unwrap_or(0.0) / self.target.amount
	}

	/// Beyond a limit, which is worth a warning. Beyond an amount to reach
	/// is not.
	pub fn is_excess(&self) -> bool {
		self.target.limit && self.part() > 1.0
	}
}

/// The nutrients panel for a day, or the average of the days with food in a
/// week.
pub fn panel(days: &[&Day], targets: &[Target]) -> Vec<PanelLine> {
	let days: Vec<Vec<Nutrients>> = days
		.iter()
		.filter(|day| !day.entries.is_empty())
		.map(|day| day.nutrients())
		.collect();
	let count = days.len().max(1) as f64;
	targets
		.iter()
		.map(|target| {
			let mut sum = total(days.iter().flatten(), target.nutrient);
			sum.value = sum.value.map(|value| value / count);
			PanelLine {
				target: *target,
				total: sum,
			}
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::food::profile::{Macros, Settings};

	fn entry(kcal: f64, protein: Option<f64>, minute: u32) -> Entry {
		let food = Food {
			name: "Food".into(),
			per_100: Nutrients {
				kcal: Some(kcal),
				protein,
				..Default::default()
			},
			..Default::default()
		};
		Entry::new(
			(
				NaiveDate::from_ymd_opt(2030, 5, 1).unwrap(),
				NaiveTime::from_hms_opt(12, minute, 0).unwrap(),
			),
			food,
			100.0,
			Unit::Gram,
		)
	}

	fn day(kcal: f64) -> Day {
		Day {
			entries: vec![entry(kcal, None, 0)],
			goals: Some(Goals {
				kcal: 2000.0,
				macros: Macros::default(),
			}),
			..Default::default()
		}
	}

	#[test]
	fn a_day_is_on_track_within_a_range_around_its_goal() {
		assert_eq!(day(2000.0).rating(), Some(Rating::OnTrack));
		assert_eq!(day(2499.0).rating(), Some(Rating::OnTrack));
		assert_eq!(day(2500.0).rating(), Some(Rating::OffTrack));
		assert_eq!(day(1001.0).rating(), Some(Rating::OnTrack));
		assert_eq!(day(1000.0).rating(), Some(Rating::OffTrack));
		let mut empty = day(0.0);
		empty.entries.clear();
		assert_eq!(empty.rating(), None);
	}

	#[test]
	fn activity_raises_the_goal() {
		let mut day = day(2600.0);
		assert_eq!(day.rating(), Some(Rating::OffTrack));
		day.workouts.push(Workout {
			id: "w".into(),
			date: day.entries[0].date,
			time: day.entries[0].time,
			code: "01015".into(),
			name: "Bicycling".into(),
			minutes: 40.0,
			kcal: 400.0,
		});
		assert_eq!(day.goal_kcal(), Some(2400.0));
		assert_eq!(day.rating(), Some(Rating::OnTrack));
		assert_eq!(day.workouts[0].kind(), activities::Kind::Bicycling);
	}

	#[test]
	fn entries_sort_by_what_they_hold() {
		let first = entry(100.0, Some(1.0), 1);
		let second = entry(300.0, None, 2);
		let third = entry(200.0, Some(9.0), 3);
		let day = Day {
			entries: vec![third.clone(), first.clone(), second.clone()],
			..Default::default()
		};
		let ids = |order| -> Vec<&str> {
			day.ordered(order)
				.into_iter()
				.map(|entry| entry.id.as_str())
				.collect()
		};
		assert_eq!(ids(Order::Time), [&first.id, &second.id, &third.id]);
		assert_eq!(ids(Order::Energy), [&second.id, &third.id, &first.id]);
		assert_eq!(ids(Order::Protein), [&third.id, &first.id, &second.id]);
	}

	#[test]
	fn a_weeks_panel_averages_only_the_days_with_food() {
		let targets = Settings::default().targets(NaiveDate::from_ymd_opt(2030, 5, 1).unwrap());
		let mut salty = day(100.0);
		salty.entries[0].food.per_100.sodium = Some(5000.0);
		let mut mild = day(100.0);
		mild.entries[0].food.per_100.sodium = Some(1000.0);
		let empty = Day::default();
		let lines = panel(&[&salty, &mild, &empty], &targets);
		let sodium = lines
			.iter()
			.find(|line| line.target.nutrient == Nutrient::Sodium)
			.unwrap();
		assert_eq!(sodium.total.value, Some(3000.0));
		assert!(sodium.is_excess());
		let iron = lines
			.iter()
			.find(|line| line.target.nutrient == Nutrient::Iron)
			.unwrap();
		assert_eq!(iron.total.value, None);
		assert!(iron.total.partial && !iron.is_excess());
	}

	#[test]
	fn a_fast_counts_down_to_its_target() {
		let start = DateTime::from_timestamp(1_900_000_000, 0).unwrap();
		let mut fast = Fast {
			id: "f".into(),
			started_at: start,
			minutes: 16 * 60,
			ended_at: None,
		};
		let later = start + chrono::Duration::hours(4);
		assert!(fast.is_running());
		assert_eq!(fast.left(later), Some(chrono::Duration::hours(12)));
		assert_eq!(fast.progress(later), 0.25);
		assert_eq!(fast.left(start + chrono::Duration::hours(17)), None);
		fast.ended_at = Some(later);
		assert_eq!(
			fast.elapsed(start + chrono::Duration::hours(30)),
			chrono::Duration::hours(4)
		);
	}
}

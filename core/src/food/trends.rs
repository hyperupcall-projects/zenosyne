// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `trends_calc.dart` and
// `weight_moving_average.dart`.

//! How the last weeks went.

use chrono::{Duration, NaiveDate};

use super::diary::{Rating, Weight, rate};
use super::profile::Goals;

/// What the charts need of one day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
	pub date: NaiveDate,
	/// Whether anything was eaten. A day without an entry was not recorded,
	/// which is not a day of eating nothing.
	pub logged: bool,
	pub kcal: f64,
	pub carbs: f64,
	pub fat: f64,
	pub protein: f64,
	pub burned: f64,
	pub water_ml: f64,
	pub goals: Option<Goals>,
}

impl Summary {
	pub fn empty(date: NaiveDate) -> Self {
		Self {
			date,
			logged: false,
			kcal: 0.0,
			carbs: 0.0,
			fat: 0.0,
			protein: 0.0,
			burned: 0.0,
			water_ml: 0.0,
			goals: None,
		}
	}

	pub fn goal_kcal(&self) -> Option<f64> {
		self.goals.map(|goals| goals.kcal_with(self.burned))
	}

	pub fn rating(&self) -> Option<Rating> {
		self.logged
			.then(|| self.goal_kcal())
			.flatten()
			.and_then(|goal| rate(self.kcal, goal))
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Streaks {
	pub current: u32,
	pub best: u32,
	/// Days on track in the last seven, and in the seven before.
	pub this_week: u32,
	pub last_week: u32,
}

/// Runs of days on track. Today only counts once it is on track: a day that
/// has just begun does not end a streak.
pub fn streaks(days: &[Summary], today: NaiveDate) -> Streaks {
	let on_track: std::collections::BTreeSet<NaiveDate> = days
		.iter()
		.filter(|day| day.date <= today && day.rating() == Some(Rating::OnTrack))
		.map(|day| day.date)
		.collect();
	let mut streaks = Streaks::default();
	let mut run = 0;
	let mut last = None;
	for date in &on_track {
		run = if last.and_then(|last: NaiveDate| last.succ_opt()) == Some(*date) {
			run + 1
		} else {
			1
		};
		streaks.best = streaks.best.max(run);
		last = Some(*date);
	}
	let mut date = if on_track.contains(&today) {
		Some(today)
	} else {
		today.pred_opt()
	};
	while let Some(day) = date.filter(|day| on_track.contains(day)) {
		streaks.current += 1;
		date = day.pred_opt();
	}
	let within = |from: i64, to: i64| {
		on_track
			.range(today - Duration::days(from)..=today - Duration::days(to))
			.count() as u32
	};
	streaks.this_week = within(6, 0);
	streaks.last_week = within(13, 7);
	streaks
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
	pub kg_per_week: f64,
	pub weeks_to_target: Option<i64>,
}

/// Where the weight is going: a straight line through the measurements.
pub fn projection(weights: &[Weight], target_kg: Option<f64>) -> Option<Projection> {
	let (first, last) = (weights.first()?, weights.last()?);
	if weights.len() < 2 {
		return None;
	}
	let points: Vec<(f64, f64)> = weights
		.iter()
		.map(|weight| {
			let days = weight.date.signed_duration_since(first.date).num_days();
			(days as f64, weight.kg)
		})
		.collect();
	let count = points.len() as f64;
	let mean_day = points.iter().map(|(day, _)| day).sum::<f64>() / count;
	let mean_kg = points.iter().map(|(_, kg)| kg).sum::<f64>() / count;
	let spread: f64 = points.iter().map(|(day, _)| (day - mean_day).powi(2)).sum();
	let slope = if spread == 0.0 {
		0.0
	} else {
		points
			.iter()
			.map(|(day, kg)| (day - mean_day) * (kg - mean_kg))
			.sum::<f64>()
			/ spread
	};
	let weeks_to_target = target_kg
		.filter(|_| slope.abs() > 1e-6)
		.map(|target| (target - last.kg) / slope)
		.filter(|days| *days > 0.0 && *days < 3650.0)
		.map(|days| (days / 7.0).ceil() as i64);
	Some(Projection {
		kg_per_week: slope * 7.0,
		weeks_to_target,
	})
}

/// The average of each week up to a measurement, which evens out the daily
/// ups and downs. A measurement alone in its week has none.
pub fn moving_average(weights: &[Weight]) -> Vec<Weight> {
	weights
		.iter()
		.enumerate()
		.filter_map(|(index, weight)| {
			let from = weight.date - Duration::days(6);
			let week: Vec<f64> = weights[..=index]
				.iter()
				.filter(|earlier| earlier.date >= from)
				.map(|earlier| earlier.kg)
				.collect();
			(week.len() >= 2).then(|| Weight {
				date: weight.date,
				kg: week.iter().sum::<f64>() / week.len() as f64,
			})
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::food::profile::Macros;

	fn date(day: i64) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, 1).unwrap() + Duration::days(day)
	}
	fn day(number: i64, kcal: f64) -> Summary {
		Summary {
			logged: true,
			kcal,
			goals: Some(Goals {
				kcal: 2000.0,
				macros: Macros::default(),
			}),
			..Summary::empty(date(number))
		}
	}
	fn weight(day: i64, kg: f64) -> Weight {
		Weight {
			date: date(day),
			kg,
		}
	}

	#[test]
	fn a_streak_ends_with_a_missed_day_but_not_with_a_new_one() {
		let mut days: Vec<Summary> = [0, 1, 2, 3, 6, 7].map(|number| day(number, 2000.0)).into();
		let at = |days: &[Summary], today| streaks(days, date(today));
		assert_eq!((at(&days, 7).current, at(&days, 7).best), (2, 4));
		assert_eq!(at(&days, 8).current, 2, "today has only begun");
		assert_eq!(at(&days, 9).current, 0);
		days.push(day(8, 5000.0));
		assert_eq!(at(&days, 9).current, 0);
		assert_eq!((at(&days, 7).this_week, at(&days, 7).last_week), (5, 1));
	}

	#[test]
	fn a_day_without_food_is_not_rated() {
		assert_eq!(Summary::empty(date(0)).rating(), None);
		assert_eq!(day(0, 2000.0).rating(), Some(Rating::OnTrack));
		let no_profile = Summary {
			goals: None,
			..day(0, 2000.0)
		};
		assert_eq!(no_profile.rating(), None);
	}

	#[test]
	fn the_projection_follows_the_measurements() {
		assert_eq!(projection(&[weight(0, 80.0)], None), None);
		let losing = [weight(0, 80.0), weight(7, 79.5), weight(14, 79.0)];
		let found = projection(&losing, Some(77.0)).unwrap();
		assert!((found.kg_per_week + 0.5).abs() < 1e-9);
		assert_eq!(found.weeks_to_target, Some(4));
		assert_eq!(
			projection(&losing, Some(85.0)).unwrap().weeks_to_target,
			None,
			"away from the target"
		);
		let same_day = [weight(0, 80.0), weight(0, 81.0)];
		assert_eq!(projection(&same_day, Some(70.0)).unwrap().kg_per_week, 0.0);
	}

	#[test]
	fn the_average_needs_two_measurements_in_a_week() {
		let averages = moving_average(&[weight(0, 80.0), weight(2, 82.0), weight(20, 90.0)]);
		assert_eq!(averages, [weight(2, 81.0)]);
	}
}

// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `ui/workout/diagram/*Converter` and
// `map/WorkoutLayer`.

//! The numbers along a workout, as its charts and the colors of its route
//! need them.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use super::profile::RouteStyle;
use super::units::Units;
use super::workout::Track;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chart {
	#[default]
	Speed,
	Height,
	Heart,
	Cadence,
}

impl Chart {
	pub const ALL: [Self; 4] = [Self::Speed, Self::Height, Self::Heart, Self::Cadence];

	pub fn label(self) -> &'static str {
		match self {
			Self::Speed => "Speed",
			Self::Height => "Height",
			Self::Heart => "Heart rate",
			Self::Cadence => "Cadence",
		}
	}

	/// The value in the unit it is shown in.
	pub fn in_units(self, value: f64, units: Units) -> f64 {
		match self {
			Self::Speed => units.speed_value(value),
			Self::Height => units.short(value),
			Self::Heart | Self::Cadence => value,
		}
	}

	pub fn unit(self, units: Units) -> &'static str {
		match self {
			Self::Speed => units.speed_unit(),
			Self::Height => units.short_unit(),
			Self::Heart => "bpm",
			Self::Cadence => "/min",
		}
	}

	pub fn shown(self, value: f64, units: Units) -> String {
		match self {
			Self::Speed => units.speed(value),
			Self::Height => units.elevation(value),
			Self::Heart => format!("{value:.0} bpm"),
			Self::Cadence => format!("{value:.0} /min"),
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
	/// Milliseconds since the workout began.
	pub t: i64,
	pub value: f64,
}

/// The values of `chart` along the workout. Empty when it was not measured.
pub fn points(track: &Track, chart: Chart) -> Vec<Point> {
	match chart {
		Chart::Speed => {
			let mut track = Cow::Borrowed(track);
			if track.samples.iter().all(|sample| sample.speed <= 0.0) {
				// Nobody measured it, but the way and the time are known.
				track.to_mut().fill_speeds();
			}
			let speeds: Vec<f64> = track.samples.iter().map(|sample| sample.speed).collect();
			if speeds.iter().all(|speed| *speed <= 0.0) {
				return Vec::new();
			}
			// A single reading of the speed wavers.
			(0..speeds.len())
				.map(|index| {
					let near = &speeds[index.saturating_sub(2)..(index + 3).min(speeds.len())];
					Point {
						t: track.samples[index].t,
						value: near.iter().sum::<f64>() / near.len() as f64,
					}
				})
				.collect()
		}
		Chart::Height => track
			.samples
			.iter()
			.filter_map(|sample| sample.height.map(|value| Point { t: sample.t, value }))
			.collect(),
		Chart::Heart => track
			.beats
			.iter()
			.map(|beat| Point {
				t: beat.t,
				value: f64::from(beat.bpm),
			})
			.collect(),
		Chart::Cadence => track
			.counts
			.iter()
			.map(|count| Point {
				t: count.t,
				value: count.per_minute,
			})
			.collect(),
	}
}

/// The charts `track` has enough for.
pub fn charts(track: &Track) -> Vec<Chart> {
	Chart::ALL
		.into_iter()
		.filter(|chart| points(track, *chart).len() >= 2)
		.collect()
}

/// At most about `count` points, each the mean of those it stands for.
pub fn thinned(points: &[Point], count: usize) -> Vec<Point> {
	if points.len() <= count || count == 0 {
		return points.to_vec();
	}
	let size = points.len().div_ceil(count);
	points
		.chunks(size)
		.map(|chunk| Point {
			t: chunk.iter().map(|point| point.t).sum::<i64>() / chunk.len() as i64,
			value: chunk.iter().map(|point| point.value).sum::<f64>() / chunk.len() as f64,
		})
		.collect()
}

/// The lowest and the highest value.
pub fn range(points: &[Point]) -> Option<(f64, f64)> {
	let first = points.first()?.value;
	Some(points.iter().fold((first, first), |(low, high), point| {
		(low.min(point.value), high.max(point.value))
	}))
}

/// The value at `t`, between the two points around it.
pub fn at(points: &[Point], t: i64) -> Option<f64> {
	let after = points.partition_point(|point| point.t < t);
	match (
		after.checked_sub(1).map(|before| points[before]),
		points.get(after),
	) {
		(Some(before), Some(after)) if after.t > before.t => {
			let share = (t - before.t) as f64 / (after.t - before.t) as f64;
			Some(before.value + (after.value - before.value) * share)
		}
		(_, Some(after)) => Some(after.value),
		(Some(before), None) => Some(before.value),
		(None, None) => None,
	}
}

/// The color of the route at each of its points, by `chart`. `None` when it
/// is to have one color.
pub fn colors(track: &Track, chart: Chart, style: RouteStyle) -> Option<Vec<u32>> {
	style.color(0.0)?;
	let points = points(track, chart);
	let (low, high) = range(&points)?;
	let span = if high > low { high - low } else { 1.0 };
	track
		.samples
		.iter()
		.map(|sample| {
			let value = at(&points, sample.t)?;
			style.color((value - low) / span)
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::workout::Beat;
	use crate::fitness::workout::tests::straight;

	#[test]
	fn only_what_was_measured_has_a_chart() {
		let mut track = straight(100, 3.0);
		assert_eq!(charts(&track), [Chart::Speed, Chart::Height]);
		track.beats = (0..100)
			.map(|t| Beat {
				t: t * 1000,
				bpm: 120,
			})
			.collect();
		for sample in &mut track.samples {
			sample.height = None;
		}
		assert_eq!(charts(&track), [Chart::Speed, Chart::Heart]);
		assert!(charts(&Track::default()).is_empty());
	}

	#[test]
	fn a_speed_nobody_measured_is_worked_out_from_the_way() {
		let mut track = straight(100, 3.0);
		for sample in &mut track.samples {
			sample.speed = 0.0;
		}
		let points = points(&track, Chart::Speed);
		assert_eq!(points.len(), 101);
		assert!(points.iter().all(|point| (point.value - 3.0).abs() < 0.02));
		// Somebody who never moved had no speed.
		assert!(super::points(&straight(100, 0.0), Chart::Speed).is_empty());
	}

	#[test]
	fn thinning_keeps_the_mean() {
		let points: Vec<Point> = (0..1000).map(|t| Point { t, value: t as f64 }).collect();
		let thin = thinned(&points, 100);
		assert_eq!(thin.len(), 100);
		assert!((thin[0].value - 4.5).abs() < 1e-9);
		assert_eq!(thinned(&points[..5], 100).len(), 5);
	}

	#[test]
	fn values_are_found_between_points() {
		let points = [Point { t: 0, value: 1.0 }, Point { t: 100, value: 3.0 }];
		assert_eq!(at(&points, 50), Some(2.0));
		assert_eq!(at(&points, -5), Some(1.0));
		assert_eq!(at(&points, 500), Some(3.0));
		assert_eq!(at(&[], 5), None);
	}

	#[test]
	fn a_route_is_colored_from_slow_to_fast() {
		let mut track = straight(100, 3.0);
		for (index, sample) in track.samples.iter_mut().enumerate() {
			sample.speed = index as f64;
		}
		let colors = colors(&track, Chart::Speed, RouteStyle::PurpleRain).unwrap();
		assert_eq!(colors.len(), track.samples.len());
		assert_eq!((colors[0], colors[100]), (0xf7fcfd, 0x4d004b));
		assert_eq!(super::colors(&track, Chart::Speed, RouteStyle::Plain), None);
		assert_eq!(
			super::colors(&track, Chart::Heart, RouteStyle::PinkMist),
			None
		);
	}
}

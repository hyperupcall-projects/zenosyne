// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// Translated from FitoTrack (see `super`): the elevation steps of
// `WorkoutFinalizer.kt` and `CalculatedValues.kt`.

//! Heights along a route, and how much it went up and down.

use super::geo;

/// How many points to each side a recorded height is averaged with.
const SMOOTHING: usize = 7;
/// How many points to each side are averaged before climbing is added up.
const ROUNDING: usize = 5;
/// Heights within this many meters of each other are the same height.
const BAND: f64 = 2.0;

/// What a phone says about one point's height.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reading {
	/// Meters above the ellipsoid, from GPS.
	pub altitude: Option<f64>,
	/// Air pressure in hPa, which follows small climbs better than GPS does.
	pub pressure: Option<f64>,
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
	let (sum, count) = values.fold((0.0, 0u32), |(sum, count), value| (sum + value, count + 1));
	(count > 0).then(|| sum / f64::from(count))
}

/// Each value averaged with up to `reach` on either side of it.
fn averaged(values: &[f64], reach: usize) -> Vec<f64> {
	(0..values.len())
		.map(|index| {
			let window =
				&values[index.saturating_sub(reach)..(index + reach + 1).min(values.len())];
			window.iter().sum::<f64>() / window.len() as f64
		})
		.collect()
}

/// Meters above the sea at each point, smoothed. `None` when the phone said
/// nothing about height. `places` are the points' (latitude, longitude).
pub fn above_sea(readings: &[Reading], places: &[(f64, f64)]) -> Option<Vec<f64>> {
	let altitude = mean(readings.iter().filter_map(|reading| reading.altitude));
	let pressure = |reading: &Reading| reading.pressure.map(geo::pressure_height);
	let mut heights: Vec<Option<f64>> = if readings.iter().all(|r| r.pressure.is_some()) {
		// The barometer has the shape of the route, and GPS how high it is.
		let level = mean(readings.iter().filter_map(pressure))?;
		let shift = altitude.map_or(0.0, |altitude| altitude - level);
		readings
			.iter()
			.map(|r| pressure(r).map(|height| height + shift))
			.collect()
	} else {
		readings.iter().map(|reading| reading.altitude).collect()
	};
	// A point without a height is as high as the one before it.
	let mut last = heights.iter().copied().flatten().next()?;
	for height in &mut heights {
		last = height.unwrap_or(last);
		*height = Some(last);
	}
	let heights: Vec<f64> = heights.into_iter().flatten().collect();
	Some(
		averaged(&heights, SMOOTHING)
			.into_iter()
			.zip(places)
			.map(|(height, (lat, lon))| height - geo::sea_level(*lat, *lon))
			.collect(),
	)
}

/// How far a route went up and down, in meters, each at least 0.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Climb {
	pub ascent: f64,
	pub descent: f64,
}

/// Adds up only what leaves a band of a few meters, which slides along, so
/// that a height that jitters on flat ground is no climb.
pub fn climb(heights: &[f64]) -> Climb {
	let rounded = averaged(heights, ROUNDING);
	let mut climb = Climb::default();
	let Some(mut level) = rounded.first().copied() else {
		return climb;
	};
	for height in rounded {
		if height > level + BAND {
			climb.ascent += height - (level + BAND);
			level = height - BAND;
		} else if height < level - BAND {
			climb.descent += level - BAND - height;
			level = height + BAND;
		}
	}
	climb
}

#[cfg(test)]
mod tests {
	use super::*;

	const BERLIN: (f64, f64) = (52.0, 13.0);

	#[test]
	fn flat_ground_with_jitter_is_no_climb() {
		let heights: Vec<f64> = (0..200).map(|i| 50.0 + f64::from(i % 3) - 1.0).collect();
		assert_eq!(climb(&heights), Climb::default());
		assert_eq!(climb(&[]), Climb::default());
	}

	#[test]
	fn a_hill_goes_up_and_down() {
		let up = (0..100).map(f64::from);
		let heights: Vec<f64> = up.clone().chain(up.rev()).collect();
		let climb = climb(&heights);
		assert!((90.0..100.0).contains(&climb.ascent), "{climb:?}");
		assert!((90.0..100.0).contains(&climb.descent), "{climb:?}");
	}

	#[test]
	fn heights_are_above_the_sea_and_not_the_ellipsoid() {
		let readings = [Reading {
			altitude: Some(100.0),
			pressure: None,
		}; 3];
		let heights = above_sea(&readings, &[BERLIN; 3]).unwrap();
		assert!((heights[0] - 58.19).abs() < 0.01, "{heights:?}");
	}

	#[test]
	fn the_barometer_gives_the_shape_and_gps_the_level() {
		// GPS wanders by ten meters while the pressure rises steadily.
		let readings: Vec<Reading> = (0..60)
			.map(|i| Reading {
				altitude: Some(500.0 + if i % 2 == 0 { 10.0 } else { -10.0 }),
				pressure: Some(950.0 - f64::from(i) * 0.1),
			})
			.collect();
		let heights = above_sea(&readings, &vec![BERLIN; 60]).unwrap();
		assert!(heights.is_sorted());
		let middle = heights.iter().sum::<f64>() / 60.0;
		assert!((middle - (500.0 - 41.81)).abs() < 1.0, "{middle}");
	}

	#[test]
	fn a_phone_without_heights_gives_none() {
		assert_eq!(above_sea(&[Reading::default(); 4], &[BERLIN; 4]), None);
		assert_eq!(above_sea(&[], &[]), None);
		let gap = [
			Reading {
				altitude: None,
				pressure: None,
			},
			Reading {
				altitude: Some(60.0),
				pressure: None,
			},
		];
		assert_eq!(above_sea(&gap, &[BERLIN; 2]).unwrap().len(), 2);
	}
}

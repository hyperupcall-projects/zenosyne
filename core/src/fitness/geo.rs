// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `AltitudeCorrection.java` and mapsforge's
// `LatLongUtils`. The grid in `assets/fitness/geoid.bin` is packed from
// FitoTrack's `geoids.csv`, which is from
// <https://github.com/vectorstofinal/geoid_heights> under the MIT License.

//! Distances on the globe, and how far its sea level is from the ellipsoid
//! that GPS measures from.

/// Meters around which two points are taken for the same.
const SAME: f64 = 1e-9;

const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;
const B: f64 = A * (1.0 - F);

/// Meters between two points given as (latitude, longitude) in degrees, by
/// Vincenty's formula.
pub fn distance(from: (f64, f64), to: (f64, f64)) -> f64 {
	if (from.0 - to.0).abs() < SAME && (from.1 - to.1).abs() < SAME {
		return 0.0;
	}
	let l = (to.1 - from.1).to_radians();
	let u1 = ((1.0 - F) * from.0.to_radians().tan()).atan();
	let u2 = ((1.0 - F) * to.0.to_radians().tan()).atan();
	let (sin_u1, cos_u1) = u1.sin_cos();
	let (sin_u2, cos_u2) = u2.sin_cos();
	let mut lambda = l;
	for _ in 0..100 {
		let (sin_lambda, cos_lambda) = lambda.sin_cos();
		let sin_sigma = ((cos_u2 * sin_lambda).powi(2)
			+ (cos_u1 * sin_u2 - sin_u1 * cos_u2 * cos_lambda).powi(2))
		.sqrt();
		if sin_sigma == 0.0 {
			return 0.0;
		}
		let cos_sigma = sin_u1 * sin_u2 + cos_u1 * cos_u2 * cos_lambda;
		let sigma = sin_sigma.atan2(cos_sigma);
		let sin_alpha = cos_u1 * cos_u2 * sin_lambda / sin_sigma;
		let cos2_alpha = 1.0 - sin_alpha * sin_alpha;
		let cos_2sm = if cos2_alpha == 0.0 {
			0.0
		} else {
			cos_sigma - 2.0 * sin_u1 * sin_u2 / cos2_alpha
		};
		let c = F / 16.0 * cos2_alpha * (4.0 + F * (4.0 - 3.0 * cos2_alpha));
		let before = lambda;
		lambda = l
			+ (1.0 - c)
				* F
				* sin_alpha
				* (sigma
					+ c * sin_sigma * (cos_2sm + c * cos_sigma * (-1.0 + 2.0 * cos_2sm * cos_2sm)));
		if (lambda - before).abs() < 1e-12 {
			let u_sq = cos2_alpha * (A * A - B * B) / (B * B);
			let big_a =
				1.0 + u_sq / 16384.0 * (4096.0 + u_sq * (-768.0 + u_sq * (320.0 - 175.0 * u_sq)));
			let big_b = u_sq / 1024.0 * (256.0 + u_sq * (-128.0 + u_sq * (74.0 - 47.0 * u_sq)));
			let delta = big_b
				* sin_sigma
				* (cos_2sm
					+ big_b / 4.0
						* (cos_sigma * (-1.0 + 2.0 * cos_2sm * cos_2sm)
							- big_b / 6.0
								* cos_2sm
								* (-3.0 + 4.0 * sin_sigma * sin_sigma)
								* (-3.0 + 4.0 * cos_2sm * cos_2sm)));
			return B * big_a * (sigma - delta);
		}
	}
	// Nearly opposite points, where it does not settle: take a sphere.
	haversine(from, to)
}

/// The same on a sphere, which is quicker and good to half a percent.
pub fn haversine(from: (f64, f64), to: (f64, f64)) -> f64 {
	let (lat1, lat2) = (from.0.to_radians(), to.0.to_radians());
	let h = ((lat2 - lat1) / 2.0).sin().powi(2)
		+ lat1.cos() * lat2.cos() * ((to.1 - from.1).to_radians() / 2.0).sin().powi(2);
	2.0 * 6_371_008.8 * h.sqrt().min(1.0).asin()
}

/// One height per whole degree, in centimeters: 181 rows from the south pole
/// up, each of 360 columns from 180° west.
static GEOID: &[u8] = include_bytes!("../../assets/fitness/geoid.bin");

/// How far sea level is above the ellipsoid here, in meters. A height from
/// GPS minus this is the height above the sea.
pub fn sea_level(lat: f64, lon: f64) -> f64 {
	if !lat.is_finite() || !lon.is_finite() {
		return 0.0;
	}
	let at = |row: usize, column: usize| {
		let index = 2 * (row.min(180) * 360 + column % 360);
		f64::from(i16::from_le_bytes([GEOID[index], GEOID[index + 1]])) / 100.0
	};
	let y = (lat.clamp(-90.0, 90.0) + 90.0).max(0.0);
	let x = (lon + 180.0).rem_euclid(360.0);
	let (row, column) = (y.floor() as usize, x.floor() as usize);
	let (down, across) = (y.fract(), x.fract());
	let between = |a: f64, b: f64, share: f64| a + (b - a) * share;
	between(
		between(at(row, column), at(row, column + 1), across),
		between(at(row + 1, column), at(row + 1, column + 1), across),
		down,
	)
}

/// The height in the standard atmosphere at which the air has this pressure,
/// in meters. Only differences between two of them mean something.
pub fn pressure_height(hpa: f64) -> f64 {
	44_330.0 * (1.0 - (hpa / 1013.25).powf(1.0 / 5.255))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn distances_match_known_ones() {
		// Flinders Peak to Buninyong, Vincenty's own example (on WGS 84).
		let from = (-37.951_033_41, 144.424_867_88);
		let to = (-37.652_821_13, 143.926_495_52);
		assert!((distance(from, to) - 54_972.271).abs() < 0.05);
		assert_eq!(distance(from, from), 0.0);
		// A few steps, as between two points of a route.
		let near = distance((52.52, 13.405), (52.520_05, 13.405));
		assert!((near - 5.563).abs() < 0.01, "{near}");
		assert!((haversine(from, to) - distance(from, to)).abs() < 300.0);
	}

	#[test]
	fn nearly_opposite_points_still_have_a_distance() {
		let far = distance((0.0, 0.0), (0.5, 179.7));
		assert!((19_900_000.0..20_040_000.0).contains(&far), "{far}");
	}

	#[test]
	fn sea_level_is_known_everywhere() {
		assert_eq!(GEOID.len(), 2 * 181 * 360);
		assert!((sea_level(52.0, 13.0) - 41.81).abs() < 0.01);
		assert!((sea_level(0.0, 79.0) + 102.89).abs() < 0.01);
		// Between two degrees it is between their heights.
		let between = sea_level(52.5, 13.0);
		assert!((37.0..42.0).contains(&between), "{between}");
		for (lat, lon) in [(90.0, 180.0), (-90.0, -180.0), (10.0, 179.9), (91.0, 540.0)] {
			assert!(sea_level(lat, lon).abs() < 110.0);
		}
	}

	#[test]
	fn less_pressure_is_higher_up() {
		assert!(pressure_height(1013.25).abs() < 1e-9);
		let rise = pressure_height(1000.0) - pressure_height(1012.0);
		assert!((95.0..105.0).contains(&rise), "{rise}");
	}
}

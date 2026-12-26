// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `data/sections/SectionListModel` and
// `ui/workout/show/SpeedHistogram.kt`.

//! A route in pieces: every kilometer, every five minutes, every so many
//! meters up or down.

use serde::{Deserialize, Serialize};

use super::workout::Track;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
	#[default]
	Distance,
	Time,
	Ascent,
	Descent,
}

impl By {
	pub const ALL: [Self; 4] = [Self::Distance, Self::Time, Self::Ascent, Self::Descent];

	pub fn label(self) -> &'static str {
		match self {
			Self::Distance => "Distance",
			Self::Time => "Time",
			Self::Ascent => "Ascent",
			Self::Descent => "Descent",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Section {
	pub distance_m: f64,
	pub active_ms: f64,
	pub ascent_m: f64,
	pub descent_m: f64,
	/// When it began and ended, in milliseconds since the workout did.
	pub from: f64,
	pub to: f64,
}

impl Section {
	pub fn speed(&self) -> f64 {
		if self.active_ms > 0.0 {
			self.distance_m / (self.active_ms / 1000.0)
		} else {
			0.0
		}
	}

	fn amount(&self, by: By) -> f64 {
		match by {
			By::Distance => self.distance_m,
			By::Time => self.active_ms,
			By::Ascent => self.ascent_m,
			By::Descent => self.descent_m,
		}
	}

	fn add(&mut self, step: &Self, share: f64) {
		self.distance_m += step.distance_m * share;
		self.active_ms += step.active_ms * share;
		self.ascent_m += step.ascent_m * share;
		self.descent_m += step.descent_m * share;
	}
}

/// Cuts the route each time `by` has grown by `length` (meters, or
/// milliseconds), in the middle between two points if need be. What is left
/// at the end is a shorter section.
pub fn split(track: &Track, by: By, length: f64) -> Vec<Section> {
	let samples = &track.samples;
	let Some(first) = samples.first() else {
		return Vec::new();
	};
	if length.is_nan() || length <= 0.0 {
		return Vec::new();
	}
	let distances = track.distances();
	let heights = track.heights();
	let start = |t: f64| Section {
		from: t,
		to: t,
		..Section::default()
	};
	let mut sections = Vec::new();
	let mut section = start(first.t as f64);
	for index in 1..samples.len() {
		let (before, now) = (samples[index - 1], samples[index]);
		let rise = heights.as_ref().map_or(0.0, |h| h[index] - h[index - 1]);
		let step = Section {
			distance_m: distances[index] - distances[index - 1],
			active_ms: (track.active(now.t) - track.active(before.t)) as f64,
			ascent_m: rise.max(0.0),
			descent_m: (-rise).max(0.0),
			from: before.t as f64,
			to: now.t as f64,
		};
		let whole = step.amount(by);
		let mut done = 0.0;
		while whole > 0.0 && section.amount(by) + whole * (1.0 - done) >= length {
			let share = ((length - section.amount(by)) / whole).clamp(0.0, 1.0 - done);
			section.add(&step, share);
			done += share;
			section.to = step.from + (step.to - step.from) * done;
			let next = start(section.to);
			sections.push(std::mem::replace(&mut section, next));
		}
		section.add(&step, 1.0 - done);
		section.to = step.to;
	}
	// The last meter or second is the rounding of the rest.
	if section.distance_m > 1.0 && section.active_ms > 1000.0 {
		sections.push(section);
	}
	sections
}

/// The indexes of the fastest and the slowest section, when there are enough
/// to compare. A shorter one at the end does not take part.
pub fn extremes(sections: &[Section], by: By, length: f64) -> Option<(usize, usize)> {
	let whole: Vec<(usize, f64)> = sections
		.iter()
		.enumerate()
		.filter(|(_, section)| section.amount(by) >= length * 0.999)
		.map(|(index, section)| (index, section.speed()))
		.collect();
	if whole.len() < 2 {
		return None;
	}
	let fastest = whole.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
	let slowest = whole.iter().min_by(|a, b| a.1.total_cmp(&b.1))?.0;
	(fastest != slowest).then_some((fastest, slowest))
}

/// How long the speed was within each of some ranges.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Histogram {
	/// Meters per second where the first range begins.
	pub from: f64,
	pub width: f64,
	/// Milliseconds in each range.
	pub ms: Vec<f64>,
}

const RANGES: usize = 15;
/// No range is narrower than this, in meters per second: GPS does not tell
/// such speeds apart.
const NARROWEST: f64 = 0.05;
/// How long the pieces are that a speed is taken over. Odd, so that it does
/// not run in step with the samples.
const PIECE_MS: f64 = 9213.0;
/// A short workout is cut into at least this many, as long as each has a few
/// samples.
const PIECES: f64 = 20.0;
const SHORTEST_MS: f64 = 2213.0;

/// `None` when there is no route to take speeds from.
pub fn speeds(track: &Track) -> Option<Histogram> {
	let (first, last) = (track.samples.first()?, track.samples.last()?);
	let active = (track.active(last.t) - track.active(first.t)) as f64;
	let pieces = split(
		track,
		By::Time,
		(active / PIECES).clamp(SHORTEST_MS, PIECE_MS),
	);
	if pieces.is_empty() {
		return None;
	}
	let speeds: Vec<f64> = pieces.iter().map(Section::speed).collect();
	let from = speeds.iter().copied().fold(f64::INFINITY, f64::min);
	let to = speeds.iter().copied().fold(0.0, f64::max);
	let ranges = (((to - from) / NARROWEST) as usize).clamp(1, RANGES);
	let width = ((to - from) / ranges as f64).max(NARROWEST);
	let mut ms = vec![0.0; ranges];
	for (piece, speed) in pieces.iter().zip(speeds) {
		let range = (((speed - from) / width) as usize).min(ranges - 1);
		ms[range] += piece.active_ms;
	}
	Some(Histogram { from, width, ms })
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::workout::Pause;
	use crate::fitness::workout::tests::straight;

	#[test]
	fn kilometers_are_cut_between_points() {
		let track = straight(1000, 3.3);
		let sections = split(&track, By::Distance, 1000.0);
		assert_eq!(sections.len(), 4);
		for section in &sections[..3] {
			assert!((section.distance_m - 1000.0).abs() < 1e-6);
			assert!(
				(section.active_ms - 303_000.0).abs() < 1000.0,
				"{section:?}"
			);
		}
		let sum: f64 = sections.iter().map(|section| section.distance_m).sum();
		assert!((sum - track.length()).abs() < 1.5);
		assert_eq!(sections[1].from, sections[0].to);
	}

	#[test]
	fn a_long_gap_can_hold_several_sections() {
		let mut track = straight(1000, 3.0);
		track
			.samples
			.retain(|sample| sample.t == 0 || sample.t == 1_000_000);
		assert_eq!(split(&track, By::Distance, 500.0).len(), 6);
	}

	#[test]
	fn time_leaves_pauses_out() {
		let mut track = straight(700, 3.0);
		track.pauses = vec![Pause {
			from: 100_000,
			to: 200_000,
			by_hand: false,
		}];
		let sections = split(&track, By::Time, 300_000.0);
		assert_eq!(sections.len(), 2);
		assert!(
			(sections[0].to - 400_000.0).abs() < 1.0,
			"{:?}",
			sections[0]
		);
	}

	#[test]
	fn climbs_are_sections_too() {
		let mut track = straight(300, 3.0);
		for (index, sample) in track.samples.iter_mut().enumerate() {
			sample.height = Some(index as f64);
		}
		assert_eq!(split(&track, By::Ascent, 100.0).len(), 3);
		// With no way down it is all one section.
		assert_eq!(split(&track, By::Descent, 100.0).len(), 1);
	}

	#[test]
	fn the_fastest_and_the_slowest_are_found_among_whole_ones() {
		let mut track = straight(600, 3.0);
		// The second kilometer takes longer.
		for sample in &mut track.samples {
			if sample.t > 340_000 {
				sample.t += (sample.t - 340_000) / 2;
			}
		}
		let sections = split(&track, By::Distance, 500.0);
		let (fastest, slowest) = extremes(&sections, By::Distance, 500.0).unwrap();
		assert!(fastest < 2 && slowest == 2, "{fastest} {slowest}");
		assert_eq!(extremes(&sections[..1], By::Distance, 500.0), None);
	}

	#[test]
	fn odd_input_gives_no_sections() {
		assert!(split(&Track::default(), By::Distance, 1000.0).is_empty());
		assert!(split(&straight(10, 3.0), By::Distance, 0.0).is_empty());
		assert!(split(&straight(10, 3.0), By::Distance, f64::NAN).is_empty());
	}

	#[test]
	fn the_histogram_holds_all_of_the_time() {
		let mut track = straight(600, 2.0);
		for (index, sample) in track.samples.iter_mut().enumerate() {
			sample.lat += (index as f64 / 40.0).sin() * 4e-4;
		}
		let histogram = speeds(&track).unwrap();
		let sum: f64 = histogram.ms.iter().sum();
		assert!((590_000.0..=600_000.0).contains(&sum), "{sum}");
	}

	#[test]
	fn short_and_steady_workouts_have_a_histogram_too() {
		// All at one speed is one bar.
		let steady = speeds(&straight(600, 2.0)).unwrap();
		assert_eq!(steady.ms.len(), 1);
		assert!((steady.from - 2.0).abs() < 0.02 && steady.width > 0.0);
		let mut short = straight(25, 1.0);
		for sample in short.samples.iter_mut().skip(12) {
			sample.lat += (sample.t as f64 / 1000.0 - 12.0) / 111_270.0;
		}
		let histogram = speeds(&short).unwrap();
		assert_eq!(histogram.ms.len(), RANGES);
		assert!(histogram.ms.iter().sum::<f64>() > 23_000.0);
		assert_eq!(speeds(&Track::default()), None);
		assert_eq!(speeds(&straight(0, 1.0)), None);
	}
}

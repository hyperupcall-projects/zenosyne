// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `data/Workout.kt`, `WorkoutData.kt`,
// `CalculatedValues.kt` and `WorkoutCutter`. How a track is packed for the
// database is Zenosyne's own.

//! A workout, and the route it took.

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::activity::Activity;
use super::{calories, compendium, elevation, geo};

/// Where a workout came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
	#[default]
	Recorded,
	/// Recorded without anybody pressing start.
	Automatic,
	/// Typed in.
	Entered,
	Imported,
}

/// A finished workout, as lists and charts need it. Its route is a [`Track`],
/// which is read only when it is looked at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workout {
	pub id: String,
	/// An [`Activity`]'s ID.
	pub activity: String,
	pub started_at: DateTime<Utc>,
	pub ended_at: DateTime<Utc>,
	/// The day it began, by the clock where it was.
	pub date: NaiveDate,
	/// Its length without the pauses.
	pub active_ms: i64,
	pub distance_m: f64,
	pub energy_kcal: f64,
	pub ascent_m: f64,
	pub descent_m: f64,
	/// In meters per second.
	pub top_speed: f64,
	/// Beats per minute; 0 when no sensor was there.
	pub heart_mean: f64,
	pub heart_max: f64,
	/// Steps, or whatever its activity counts.
	pub repetitions: i64,
	pub comment: String,
	pub origin: Origin,
}

impl Default for Workout {
	fn default() -> Self {
		Self {
			id: String::new(),
			activity: super::activity::OTHER.into(),
			started_at: DateTime::UNIX_EPOCH,
			ended_at: DateTime::UNIX_EPOCH,
			date: NaiveDate::default(),
			active_ms: 0,
			distance_m: 0.0,
			energy_kcal: 0.0,
			ascent_m: 0.0,
			descent_m: 0.0,
			top_speed: 0.0,
			heart_mean: 0.0,
			heart_max: 0.0,
			repetitions: 0,
			comment: String::new(),
			origin: Origin::Recorded,
		}
	}
}

fn over(amount: f64, ms: i64) -> f64 {
	if ms > 0 {
		amount / (ms as f64 / 1000.0)
	} else {
		0.0
	}
}

impl Workout {
	pub fn new(activity: &str, started_at: DateTime<Utc>, length: Duration) -> Self {
		Self {
			id: super::new_id(),
			activity: activity.into(),
			started_at,
			ended_at: started_at + length,
			date: started_at.with_timezone(&Local).date_naive(),
			active_ms: length.num_milliseconds().max(0),
			..Self::default()
		}
	}

	/// How long it took with its pauses.
	pub fn total_ms(&self) -> i64 {
		(self.ended_at - self.started_at).num_milliseconds().max(0)
	}

	pub fn pause_ms(&self) -> i64 {
		(self.total_ms() - self.active_ms).max(0)
	}

	/// Meters per second while moving.
	pub fn speed(&self) -> f64 {
		over(self.distance_m, self.active_ms)
	}

	/// Meters per second, pauses included.
	pub fn speed_total(&self) -> f64 {
		over(self.distance_m, self.total_ms())
	}

	/// Steps, or whatever is counted, a minute.
	pub fn cadence(&self) -> f64 {
		over(self.repetitions as f64, self.active_ms) * 60.0
	}

	pub fn kcal_per_minute(&self) -> f64 {
		over(self.energy_kcal, self.active_ms) * 60.0
	}

	/// Moves it to another start, keeping how long it took.
	pub fn move_to(&mut self, started_at: DateTime<Utc>) {
		let total = self.ended_at - self.started_at;
		self.started_at = started_at;
		self.ended_at = started_at + total;
		self.date = started_at.with_timezone(&Local).date_naive();
	}

	/// Works out again what follows from the activity, the weight, the
	/// distance and the times.
	pub fn burn(&mut self, activity: &Activity, weight_kg: f64) {
		// Typed in without a distance, its speed is not zero but unknown.
		let usual = (self.origin == Origin::Entered && self.distance_m <= 0.0)
			.then(|| compendium::usual_effort(&activity.id))
			.flatten()
			.map(|met| Activity {
				id: String::new(),
				met,
				..activity.clone()
			});
		self.energy_kcal = calories::burned(
			usual.as_ref().unwrap_or(activity),
			weight_kg,
			self.active_ms,
			self.ascent_m,
			self.speed(),
		);
	}

	/// Takes every number that can be measured from `track`.
	pub fn measure(&mut self, track: &Track, activity: &Activity, weight_kg: f64) {
		let total = self.total_ms();
		self.active_ms = track.active(total);
		self.distance_m = track.length();
		let climb = track.climb();
		self.ascent_m = climb.ascent;
		self.descent_m = climb.descent;
		self.top_speed = track.samples.iter().map(|s| s.speed).fold(0.0, f64::max);
		let beats = track.beats.len().max(1) as f64;
		self.heart_mean = track.beats.iter().map(|b| f64::from(b.bpm)).sum::<f64>() / beats;
		self.heart_max = track
			.beats
			.iter()
			.map(|b| f64::from(b.bpm))
			.fold(0.0, f64::max);
		if !track.counts.is_empty() {
			self.repetitions = track.counts.iter().map(|c| i64::from(c.count)).sum();
		}
		self.burn(activity, weight_kg);
	}
}

/// A point of the route. Times are milliseconds since the workout began.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Sample {
	pub t: i64,
	pub lat: f64,
	pub lon: f64,
	/// Meters above the sea, when known.
	pub height: Option<f64>,
	/// Meters per second.
	pub speed: f64,
}

impl Sample {
	pub fn place(&self) -> (f64, f64) {
		(self.lat, self.lon)
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Beat {
	pub t: i64,
	pub bpm: u16,
}

/// Steps, or whatever is counted, up to `t` since the last one.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Count {
	pub t: i64,
	pub count: u32,
	pub per_minute: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Pause {
	pub from: i64,
	pub to: i64,
	/// Whether the person asked for it. Any way made meanwhile does not count.
	#[serde(default)]
	pub by_hand: bool,
}

/// Where an interval began.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Mark {
	pub t: i64,
	pub name: String,
}

/// Everything measured along the way.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
	pub samples: Vec<Sample>,
	pub beats: Vec<Beat>,
	pub counts: Vec<Count>,
	pub pauses: Vec<Pause>,
	pub marks: Vec<Mark>,
}

/// A gap this long in an imported track was a pause.
pub const GAP_MS: i64 = 20_000;

impl Track {
	pub fn is_empty(&self) -> bool {
		*self == Self::default()
	}

	/// How much of the time up to `t` was no pause.
	pub fn active(&self, t: i64) -> i64 {
		let paused: i64 = self
			.pauses
			.iter()
			.map(|pause| (pause.to.min(t) - pause.from.min(t)).max(0))
			.sum();
		(t - paused).max(0)
	}

	/// Whether the way to the sample at `index` was made during the workout,
	/// and not while the person had it paused.
	pub fn joins(&self, index: usize) -> bool {
		let Some(before) = index.checked_sub(1) else {
			return false;
		};
		let (from, to) = (self.samples[before].t, self.samples[index].t);
		!self
			.pauses
			.iter()
			.any(|pause| pause.by_hand && pause.from >= from && pause.from < to)
	}

	/// Meters from the start at each sample.
	pub fn distances(&self) -> Vec<f64> {
		let mut sum = 0.0;
		(0..self.samples.len())
			.map(|index| {
				if self.joins(index) {
					sum +=
						geo::distance(self.samples[index - 1].place(), self.samples[index].place());
				}
				sum
			})
			.collect()
	}

	pub fn length(&self) -> f64 {
		self.distances().last().copied().unwrap_or(0.0)
	}

	/// The height of each sample, when the route has heights.
	pub fn heights(&self) -> Option<Vec<f64>> {
		self.samples
			.iter()
			.map(|sample| sample.height)
			.collect::<Option<Vec<f64>>>()
			.filter(|heights| !heights.is_empty())
	}

	pub fn climb(&self) -> elevation::Climb {
		self.heights()
			.map(|heights| elevation::climb(&heights))
			.unwrap_or_default()
	}

	/// Works out speeds nobody measured from the way and the time between
	/// samples.
	pub fn fill_speeds(&mut self) {
		if self.samples.iter().any(|sample| sample.speed > 0.0) {
			return;
		}
		for index in 1..self.samples.len() {
			if !self.joins(index) {
				continue;
			}
			let (before, now) = (self.samples[index - 1], self.samples[index]);
			let seconds = (now.t - before.t) as f64 / 1000.0;
			if seconds > 0.0 {
				self.samples[index].speed = geo::distance(before.place(), now.place()) / seconds;
			}
		}
		if let [first, second, ..] = self.samples.as_mut_slice() {
			first.speed = second.speed;
		}
	}

	/// Takes every long gap for a pause. A device that notes a point only
	/// once in a while has long gaps throughout, so a pause also has to be
	/// several times as long as most of them.
	pub fn pause_at_gaps(&mut self) {
		let mut gaps: Vec<i64> = self
			.samples
			.windows(2)
			.map(|pair| pair[1].t - pair[0].t)
			.collect();
		gaps.sort_unstable();
		let usual = gaps
			.get(gaps.len().saturating_sub(1) / 2)
			.copied()
			.unwrap_or(0);
		let long = GAP_MS.max(usual * 4);
		self.pauses = self
			.samples
			.windows(2)
			.filter(|pair| pair[1].t - pair[0].t > long)
			.map(|pair| Pause {
				from: pair[0].t,
				to: pair[1].t,
				by_hand: false,
			})
			.collect();
	}

	/// Only what is between `from` and `to`, with its times counted from
	/// `from`.
	pub fn cut(&self, from: i64, to: i64) -> Self {
		let within = |t: i64| t >= from && t <= to;
		Self {
			samples: self
				.samples
				.iter()
				.filter(|sample| within(sample.t))
				.map(|sample| Sample {
					t: sample.t - from,
					..*sample
				})
				.collect(),
			beats: self
				.beats
				.iter()
				.filter(|beat| within(beat.t))
				.map(|beat| Beat {
					t: beat.t - from,
					..*beat
				})
				.collect(),
			counts: self
				.counts
				.iter()
				.filter(|count| within(count.t))
				.map(|count| Count {
					t: count.t - from,
					..*count
				})
				.collect(),
			pauses: self
				.pauses
				.iter()
				.map(|pause| Pause {
					from: pause.from.max(from) - from,
					to: pause.to.min(to) - from,
					..*pause
				})
				.filter(|pause| pause.to > pause.from)
				.collect(),
			marks: self
				.marks
				.iter()
				.filter(|mark| within(mark.t))
				.map(|mark| Mark {
					t: mark.t - from,
					name: mark.name.clone(),
				})
				.collect(),
		}
	}

	/// Drops the first and the last `meters` of the route, so that it does
	/// not show where someone lives.
	pub fn without_ends(&self, meters: f64) -> Self {
		let distances = self.distances();
		let length = distances.last().copied().unwrap_or(0.0);
		let samples = self
			.samples
			.iter()
			.zip(&distances)
			.filter(|(_, at)| **at >= meters && **at <= length - meters)
			.map(|(sample, _)| *sample)
			.collect();
		Self {
			samples,
			..self.clone()
		}
	}
}

/// Cuts a workout to the time between two moments, given in milliseconds
/// since it began.
pub fn cut(
	workout: &Workout,
	track: &Track,
	from: i64,
	to: i64,
	activity: &Activity,
	weight_kg: f64,
) -> (Workout, Track) {
	let to = to.min(workout.total_ms());
	let from = from.clamp(0, to);
	let short = track.cut(from, to);
	let mut cut = workout.clone();
	cut.started_at = workout.started_at + Duration::milliseconds(from);
	cut.ended_at = workout.started_at + Duration::milliseconds(to);
	cut.date = cut.started_at.with_timezone(&Local).date_naive();
	cut.measure(&short, activity, weight_kg);
	(cut, short)
}

// ------------------------------------------------------------------ storage

/// Samples as columns of whole numbers, each the step from the one before
/// it. An hour's run is some 25 KB like this, instead of 200.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Columns {
	t: Vec<i64>,
	/// Millionths of a degree, about 10 cm.
	lat: Vec<i64>,
	lon: Vec<i64>,
	/// Decimeters.
	h: Vec<Option<i64>>,
	/// Centimeters per second.
	v: Vec<i64>,
}

fn steps(values: impl Iterator<Item = i64>) -> Vec<i64> {
	let mut last = 0;
	values
		.map(|value| value - std::mem::replace(&mut last, value))
		.collect()
}

fn sums(steps: &[i64]) -> impl Iterator<Item = i64> + '_ {
	steps.iter().scan(0_i64, |sum, step| {
		*sum = sum.saturating_add(*step);
		Some(*sum)
	})
}

const PLACE: f64 = 1e6;

fn whole(value: f64, scale: f64) -> i64 {
	(value * scale).round() as i64
}

/// The route as its database column.
pub(crate) fn pack_samples(samples: &[Sample]) -> String {
	if samples.is_empty() {
		return String::new();
	}
	let mut last = 0;
	let columns = Columns {
		t: steps(samples.iter().map(|s| s.t)),
		lat: steps(samples.iter().map(|s| whole(s.lat, PLACE))),
		lon: steps(samples.iter().map(|s| whole(s.lon, PLACE))),
		h: samples
			.iter()
			.map(|s| {
				s.height.map(|height| {
					let height = whole(height, 10.0);
					height - std::mem::replace(&mut last, height)
				})
			})
			.collect(),
		v: steps(samples.iter().map(|s| whole(s.speed, 100.0))),
	};
	serde_json::to_string(&columns).unwrap_or_default()
}

pub(crate) fn unpack_samples(text: &str) -> Result<Vec<Sample>, String> {
	if text.is_empty() {
		return Ok(Vec::new());
	}
	let columns: Columns = serde_json::from_str(text).map_err(|error| error.to_string())?;
	let count = columns.t.len();
	if [
		columns.lat.len(),
		columns.lon.len(),
		columns.v.len(),
		columns.h.len(),
	] != [count; 4]
	{
		return Err("the route's columns differ in length".into());
	}
	let mut height = 0;
	Ok(sums(&columns.t)
		.zip(sums(&columns.lat))
		.zip(sums(&columns.lon))
		.zip(sums(&columns.v))
		.zip(&columns.h)
		.map(|((((t, lat), lon), speed), step)| Sample {
			t,
			lat: lat as f64 / PLACE,
			lon: lon as f64 / PLACE,
			height: step.map(|step| {
				height += step;
				height as f64 / 10.0
			}),
			speed: speed as f64 / 100.0,
		})
		.collect())
}

/// Beats as steps: time, rate, time, rate, …
pub(crate) fn pack_beats(beats: &[Beat]) -> String {
	if beats.is_empty() {
		return String::new();
	}
	let t = steps(beats.iter().map(|beat| beat.t));
	let bpm = steps(beats.iter().map(|beat| i64::from(beat.bpm)));
	serde_json::to_string(&[t, bpm]).unwrap_or_default()
}

pub(crate) fn unpack_beats(text: &str) -> Result<Vec<Beat>, String> {
	if text.is_empty() {
		return Ok(Vec::new());
	}
	let [t, bpm]: [Vec<i64>; 2] = serde_json::from_str(text).map_err(|error| error.to_string())?;
	Ok(sums(&t)
		.zip(sums(&bpm))
		.map(|(t, bpm)| Beat {
			t,
			bpm: bpm.clamp(0, 999) as u16,
		})
		.collect())
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;
	use crate::fitness::activity::Activities;

	/// Runs north from Berlin at `mps`, a sample a second.
	pub(crate) fn straight(seconds: i64, mps: f64) -> Track {
		Track {
			samples: (0..=seconds)
				.map(|second| Sample {
					t: second * 1000,
					lat: 52.5 + second as f64 * mps / 111_270.0,
					lon: 13.4,
					height: Some(40.0),
					speed: mps,
				})
				.collect(),
			..Track::default()
		}
	}

	pub(crate) fn run(seconds: i64, mps: f64) -> (Workout, Track) {
		let track = straight(seconds, mps);
		let start = "2030-05-04T08:00:00Z".parse().unwrap();
		let mut workout = Workout::new("running", start, Duration::seconds(seconds));
		workout.measure(&track, Activities::default().get("running"), 80.0);
		(workout, track)
	}

	#[test]
	fn a_run_is_measured_from_its_track() {
		let (workout, _) = run(600, 3.0);
		assert!(
			(workout.distance_m - 1800.0).abs() < 5.0,
			"{}",
			workout.distance_m
		);
		assert!((workout.speed() - 3.0).abs() < 0.01);
		assert_eq!(workout.active_ms, 600_000);
		assert_eq!(workout.pause_ms(), 0);
		assert!(workout.energy_kcal > 50.0);
		assert_eq!((workout.ascent_m, workout.heart_mean), (0.0, 0.0));
	}

	#[test]
	fn pauses_are_left_out_of_the_time_and_only_ones_by_hand_of_the_way() {
		let mut track = straight(600, 3.0);
		// A bus ride of a hundred seconds.
		track
			.samples
			.retain(|sample| sample.t <= 200_000 || sample.t >= 300_000);
		let whole = track.length();
		track.pauses = vec![Pause {
			from: 200_000,
			to: 299_000,
			by_hand: false,
		}];
		assert_eq!(track.active(600_000), 501_000);
		assert_eq!(track.active(250_000), 200_000);
		assert_eq!(track.length(), whole);
		track.pauses[0].by_hand = true;
		assert!((whole - track.length() - 300.0).abs() < 1.0);
	}

	#[test]
	fn a_track_survives_being_packed() {
		let mut track = straight(3600, 2.8);
		for (index, sample) in track.samples.iter_mut().enumerate() {
			sample.height = (index % 7 != 0).then_some(40.0 + (index % 90) as f64 / 10.0);
		}
		let packed = pack_samples(&track.samples);
		assert!(packed.len() < 70_000, "{}", packed.len());
		let read = unpack_samples(&packed).unwrap();
		assert_eq!(read.len(), track.samples.len());
		for (a, b) in read.iter().zip(&track.samples) {
			assert_eq!(a.t, b.t);
			assert!((a.lat - b.lat).abs() < 1e-6 && (a.lon - b.lon).abs() < 1e-6);
			assert!((a.speed - b.speed).abs() < 0.006);
			assert_eq!(a.height.is_some(), b.height.is_some());
			assert!((a.height.unwrap_or(0.0) - b.height.unwrap_or(0.0)).abs() < 0.06);
		}
		// What was read packs to the same text again.
		assert_eq!(pack_samples(&read), packed);
		let beats = [Beat { t: 5, bpm: 90 }, Beat { t: 1005, bpm: 88 }];
		assert_eq!(unpack_beats(&pack_beats(&beats)).unwrap(), beats);
	}

	#[test]
	fn a_damaged_track_is_an_error_and_no_panic() {
		assert!(unpack_samples("{\"t\":[1,2],\"lat\":[1]}").is_err());
		assert!(unpack_samples("nonsense").is_err());
		assert_eq!(unpack_samples("").unwrap(), []);
		assert!(unpack_beats("[[1]]").is_err());
	}

	#[test]
	fn cutting_moves_the_start_and_measures_again() {
		let (workout, mut track) = run(600, 3.0);
		track.pauses = vec![Pause {
			from: 100_000,
			to: 160_000,
			by_hand: false,
		}];
		let activities = Activities::default();
		let (short, kept) = cut(
			&workout,
			&track,
			120_000,
			420_000,
			activities.get("running"),
			80.0,
		);
		assert_eq!(short.total_ms(), 300_000);
		assert_eq!(short.active_ms, 260_000);
		assert_eq!(
			short.started_at,
			workout.started_at + Duration::seconds(120)
		);
		assert!((short.distance_m - 900.0).abs() < 5.0);
		assert_eq!(kept.samples[0].t, 0);
		assert_eq!(
			kept.pauses[0],
			Pause {
				from: 0,
				to: 40_000,
				by_hand: false
			}
		);
	}

	#[test]
	fn the_ends_of_a_route_can_be_left_out() {
		let track = straight(600, 3.0);
		let private = track.without_ends(300.0);
		assert!(
			(private.length() - 1200.0).abs() < 10.0,
			"{}",
			private.length()
		);
		assert!(straight(60, 3.0).without_ends(300.0).samples.is_empty());
	}

	#[test]
	fn missing_speeds_and_pauses_are_worked_out() {
		let mut track = straight(100, 4.0);
		for sample in &mut track.samples {
			sample.speed = 0.0;
		}
		track
			.samples
			.retain(|sample| sample.t < 40_000 || sample.t > 70_000);
		track.fill_speeds();
		assert!((track.samples[0].speed - 4.0).abs() < 0.02);
		track.pause_at_gaps();
		assert_eq!(track.pauses.len(), 1);
		assert_eq!(track.pauses[0].from, 39_000);
	}

	#[test]
	fn a_device_that_notes_few_points_was_not_paused_all_along() {
		let sample = |t: i64| Sample {
			t: t * 1000,
			lat: 50.0 + t as f64 * 0.000_03,
			lon: 13.0,
			height: None,
			speed: 0.0,
		};
		let mut track = Track {
			samples: [0, 30, 60, 95, 120, 600, 630].map(sample).to_vec(),
			..Track::default()
		};
		track.pause_at_gaps();
		assert_eq!(track.pauses.len(), 1);
		assert_eq!(
			(track.pauses[0].from, track.pauses[0].to),
			(120_000, 600_000)
		);
	}

	#[test]
	fn a_run_typed_in_without_a_distance_burns_what_a_usual_one_does() {
		let activities = Activities::default();
		let start = "2030-05-04T08:00:00Z".parse().unwrap();
		let mut run = Workout::new("running", start, Duration::minutes(60));
		run.origin = Origin::Entered;
		run.burn(activities.get("running"), 80.0);
		// 8.3 times resting.
		assert!((690.0..705.0).contains(&run.energy_kcal), "{run:?}");
		// A phone that lay still did not run.
		run.origin = Origin::Recorded;
		run.burn(activities.get("running"), 80.0);
		assert!(run.energy_kcal < 400.0, "{run:?}");
		let mut tennis = Workout::new("15675", start, Duration::minutes(60));
		tennis.burn(activities.get("15675"), 80.0);
		assert!((600.0..620.0).contains(&tennis.energy_kcal), "{tennis:?}");
	}
}

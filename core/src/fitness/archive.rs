// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// The reading of FitoTrack's backups is after `data/backup/*.kt` (see
// `super`). The other format is Zenosyne's own.

//! Everything in one file, for safekeeping or another device, and the files
//! of FitoTrack itself.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::activity::{Activities, Activity, Counts, Picture};
use super::intervals::{Interval, IntervalSet};
use super::steps::{StepDay, WINDOWS};
use super::store::{Everything, Store};
use super::workout::{Beat, Count, Mark, Pause, Sample, Track, Workout};
use super::zip::{Archive, Writer, is_archive};
use super::{geo, gpx};

const VERSION: u32 = 1;
const ABOUT: &str = "zenosyne-fitness.json";
const WORKOUTS: &str = "workouts/";
/// The device the steps of a FitoTrack backup are kept under.
const FITOTRACK: &str = "fitotrack";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct About {
	version: u32,
	activities: Vec<Activity>,
	intervals: Vec<IntervalSet>,
	steps: Vec<(String, StepDay)>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
	workout: Workout,
	#[serde(default)]
	track: Track,
}

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

/// All of the Fitness Tracker's data as one file.
pub fn write(all: &Everything) -> Result<Vec<u8>, String> {
	let mut zip = Writer::default();
	let about = About {
		version: VERSION,
		activities: all.activities.clone(),
		intervals: all.intervals.clone(),
		steps: all.steps.clone(),
	};
	zip.add(ABOUT, &serde_json::to_vec(&about).map_err(text)?)?;
	for (index, (workout, track)) in all.workouts.iter().enumerate() {
		let entry = Entry {
			workout: workout.clone(),
			track: track.clone(),
		};
		zip.add(
			&format!("{WORKOUTS}{index}.json"),
			&serde_json::to_vec(&entry).map_err(text)?,
		)?;
	}
	zip.finish()
}

/// Every workout with a route as a GPX file, all in one archive.
pub fn routes(store: &Store) -> Result<Vec<u8>, String> {
	let activities = store.activities()?;
	let mut zip = Writer::default();
	let mut names: BTreeMap<String, u32> = BTreeMap::new();
	for workout in store.workouts()? {
		let track = store.track(&workout.id)?;
		if track.samples.is_empty() {
			continue;
		}
		let name = gpx::file_name(&workout, &activities);
		let count = names.entry(name.clone()).or_default();
		*count += 1;
		let name = if *count > 1 {
			format!("{name}-{count}.gpx")
		} else {
			format!("{name}.gpx")
		};
		zip.add(&name, gpx::write(&workout, &track, &activities).as_bytes())?;
	}
	if names.is_empty() {
		return Err("There is no workout with a route yet.".into());
	}
	zip.finish()
}

/// Reads a backup of this app or of FitoTrack.
pub fn read(bytes: &[u8]) -> Result<Everything, String> {
	if !is_archive(bytes) {
		return Err("This is no backup of workouts.".into());
	}
	let archive = Archive::open(bytes)?;
	if archive.has(ABOUT) {
		let about: About = serde_json::from_slice(&archive.read(ABOUT)?).map_err(text)?;
		if about.version > VERSION {
			return Err("This backup is from a newer version of the app.".into());
		}
		let workouts = archive
			.names()
			.filter(|name| name.starts_with(WORKOUTS))
			.map(|name| {
				let entry: Entry = serde_json::from_slice(&archive.read(name)?)
					.map_err(|error| format!("{name}: {error}"))?;
				Ok((entry.workout, entry.track))
			})
			.collect::<Result<_, String>>()?;
		return Ok(Everything {
			workouts,
			activities: about.activities,
			intervals: about.intervals,
			steps: about.steps,
		});
	}
	if archive.has("version.txt") && archive.has("data.json") {
		return fitotrack(&archive);
	}
	Err("This is no backup of workouts.".into())
}

// --------------------------------------------------------------- FitoTrack

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldWorkout {
	uuid: String,
	start: i64,
	end: i64,
	active_duration: i64,
	comment: Option<String>,
	distance: f64,
	repetitions: i64,
	energy: f64,
	workout_type_id: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldSample {
	timestamp: i64,
	latitude: f64,
	longitude: f64,
	elevation: f64,
	#[serde(rename = "elevationMSL", alias = "elevationMsl")]
	elevation_msl: f64,
	speed: f64,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldBeat {
	timestamp: i64,
	heart_rate: i64,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldCount {
	timestamp: i64,
	timestamp_end: i64,
	repetitions: i64,
	/// Hertz.
	frequency: f64,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldPause {
	start_date: i64,
	end_date: i64,
	user_initiated: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldEvent {
	timestamp: i64,
	type_id: String,
	data: Option<String>,
	name: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldEntry {
	workout: OldWorkout,
	samples: Vec<OldSample>,
	pauses: Vec<OldPause>,
	events: Vec<OldEvent>,
	repetition_samples: Vec<OldCount>,
	heart_rate_samples: Vec<OldBeat>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldType {
	id: String,
	title: String,
	min_distance: f64,
	color: i64,
	icon: String,
	#[serde(rename = "MET", alias = "met")]
	met: f64,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldInterval {
	name: String,
	delay_millis: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OldSet {
	set: OldSetHead,
	intervals: Vec<OldInterval>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OldSetHead {
	id: Value,
	name: String,
	state: i64,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldData {
	interval_sets: Vec<OldSet>,
	workout_types: Vec<OldType>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldSteps {
	window_start: i64,
	steps: u32,
	active_minutes: u32,
}

impl OldType {
	fn activity(self) -> Activity {
		let picture = match self.icon.as_str() {
			"running" => Picture::Running,
			"walking" => Picture::Walking,
			"hiking" => Picture::Hiking,
			"cycling" | "bike_scooter" | "moped" => Picture::Cycling,
			"inline_skating" => Picture::Skating,
			"skateboarding" => Picture::Skateboarding,
			"rowing" => Picture::Rowing,
			"pool" => Picture::Swimming,
			"golf" => Picture::Golf,
			"riding" => Picture::Riding,
			"downhill_ski" | "cross_country_ski" => Picture::Skiing,
			_ => Picture::Other,
		};
		Activity {
			id: self.id,
			name: self.title,
			min_distance: self.min_distance.max(1.0),
			color: format!("#{:06x}", self.color & 0xff_ffff),
			picture,
			met: self.met.max(0.0),
			counts: Counts::Nothing,
		}
	}
}

impl OldEntry {
	fn workout(self, activities: &Activities) -> Option<(Workout, Track)> {
		let old = self.workout;
		let start = DateTime::<Utc>::from_timestamp_millis(old.start)?;
		let since = |at: i64| (at - old.start).max(0);
		// Older versions did not have the height above the sea.
		let above_sea = self
			.samples
			.iter()
			.any(|sample| sample.elevation_msl != 0.0);
		let heights = above_sea || self.samples.iter().any(|sample| sample.elevation != 0.0);
		let track = Track {
			samples: self
				.samples
				.iter()
				.filter(|sample| sample.latitude.abs() <= 90.0 && sample.longitude.abs() <= 180.0)
				.map(|sample| Sample {
					t: since(sample.timestamp),
					lat: sample.latitude,
					lon: sample.longitude,
					height: heights.then(|| {
						if above_sea {
							sample.elevation_msl
						} else {
							sample.elevation - geo::sea_level(sample.latitude, sample.longitude)
						}
					}),
					speed: sample.speed.max(0.0),
				})
				.collect(),
			beats: self
				.heart_rate_samples
				.iter()
				.filter(|beat| beat.heart_rate > 0)
				.map(|beat| Beat {
					t: since(beat.timestamp),
					bpm: beat.heart_rate.min(999) as u16,
				})
				.collect(),
			counts: self
				.repetition_samples
				.iter()
				.filter(|count| count.repetitions > 0)
				.map(|count| Count {
					t: since(count.timestamp.max(count.timestamp_end)),
					count: count.repetitions.min(1_000_000) as u32,
					per_minute: (count.frequency * 60.0).max(0.0),
				})
				.collect(),
			pauses: self
				.pauses
				.iter()
				.filter(|pause| pause.end_date > pause.start_date)
				.map(|pause| Pause {
					from: since(pause.start_date),
					to: since(pause.end_date),
					by_hand: pause.user_initiated,
				})
				.collect(),
			marks: self
				.events
				.into_iter()
				.filter(|event| event.type_id == "interval")
				.map(|event| Mark {
					t: since(event.timestamp),
					name: event.name.or(event.data).unwrap_or_default(),
				})
				.collect(),
		};
		let mut workout = Workout::new(
			&old.workout_type_id,
			start,
			Duration::milliseconds((old.end - old.start).max(0)),
		);
		if !old.uuid.is_empty() {
			workout.id = old.uuid;
		}
		workout.comment = old.comment.unwrap_or_default();
		workout.measure(
			&track,
			activities.get(&workout.activity),
			super::calories::USUAL_WEIGHT_KG,
		);
		// FitoTrack knew the weight then, and what was typed in.
		workout.active_ms = old.active_duration.clamp(0, workout.total_ms());
		workout.distance_m = old.distance.max(0.0);
		workout.energy_kcal = old.energy.max(0.0);
		workout.repetitions = old.repetitions.max(0);
		workout.origin = if track.is_empty() {
			super::workout::Origin::Entered
		} else {
			super::workout::Origin::Imported
		};
		Some((workout, track))
	}
}

fn fitotrack(archive: &Archive<'_>) -> Result<Everything, String> {
	let read = |name: &str| archive.read(name);
	let data: OldData = serde_json::from_slice(&read("data.json")?).map_err(text)?;
	let own: Vec<Activity> = data
		.workout_types
		.into_iter()
		.map(OldType::activity)
		.collect();
	let activities = Activities::with(own);
	let mut everything = Everything {
		activities: activities.own().to_vec(),
		..Everything::default()
	};
	for (index, set) in data.interval_sets.into_iter().enumerate() {
		// Deleted ones are kept there for the workouts that used them.
		if set.set.state != 0 || set.intervals.is_empty() {
			continue;
		}
		everything.intervals.push(IntervalSet {
			id: format!("{FITOTRACK}-{index}-{}", set.set.id),
			name: set.set.name,
			intervals: set
				.intervals
				.into_iter()
				.map(|interval| Interval {
					name: interval.name,
					seconds: (interval.delay_millis / 1000).clamp(0, 86_400) as u32,
				})
				.collect(),
		});
	}
	let mut days: BTreeMap<chrono::NaiveDate, StepDay> = BTreeMap::new();
	for name in archive.names() {
		if name.starts_with("workout_") {
			let entry: OldEntry =
				serde_json::from_slice(&read(name)?).map_err(|error| format!("{name}: {error}"))?;
			everything.workouts.extend(entry.workout(&activities));
		} else if name.starts_with("steps_") {
			let windows: Vec<OldSteps> =
				serde_json::from_slice(&read(name)?).map_err(|error| format!("{name}: {error}"))?;
			for window in windows {
				let Some(at) = DateTime::<Utc>::from_timestamp_millis(window.window_start) else {
					continue;
				};
				let local = at.with_timezone(&Local);
				let date = local.date_naive();
				let day = days.entry(date).or_insert_with(|| StepDay::new(date));
				day.steps = day.steps.saturating_add(window.steps);
				day.active_minutes = day.active_minutes.saturating_add(window.active_minutes);
				let quarter = (local.num_seconds_from_midnight() / 900) as usize;
				let slot = &mut day.windows[quarter.min(WINDOWS - 1)];
				*slot = slot.saturating_add(window.steps);
			}
		}
	}
	everything.steps = days
		.into_values()
		.map(|day| (FITOTRACK.to_owned(), day))
		.collect();
	Ok(everything)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::intervals::tests::fast_and_slow;
	use crate::fitness::store::Restored;
	use crate::fitness::store::tests::store;
	use crate::fitness::workout::Origin;
	use crate::fitness::workout::tests::run;

	#[test]
	fn a_backup_brings_everything_back() {
		let (_a, here) = store();
		let (workout, track) = run(120, 3.0);
		here.put(&workout, Some(&track)).unwrap();
		here.put_interval_set(&fast_and_slow()).unwrap();
		here.put_activity(&Activity {
			name: "Kayak".into(),
			..Activity::blank()
		})
		.unwrap();
		let mut day = StepDay::new(workout.date);
		day.steps = 500;
		here.put_steps("pixel", &[day]).unwrap();
		let all = here.everything().unwrap();
		let backup = read(&write(&all).unwrap()).unwrap();

		let (_b, there) = store();
		let (other, _) = run(60, 2.0);
		there.put(&other, None).unwrap();
		let restored = there.restore(&backup, false).unwrap();
		assert_eq!(
			restored,
			Restored {
				workouts: 1,
				known: 0
			}
		);
		assert_eq!(there.workouts().unwrap().len(), 2);
		assert_eq!(there.restore(&backup, false).unwrap().known, 1);
		there.restore(&backup, true).unwrap();
		assert_eq!(there.everything().unwrap(), all);
	}

	#[test]
	fn what_is_here_is_not_overwritten_by_an_old_backup() {
		let (_a, here) = store();
		let (mut workout, track) = run(120, 3.0);
		here.put(&workout, Some(&track)).unwrap();
		let backup = write(&here.everything().unwrap()).unwrap();
		workout.comment = "Written since".into();
		here.put(&workout, None).unwrap();
		here.restore(&read(&backup).unwrap(), false).unwrap();
		assert_eq!(here.workouts().unwrap()[0].comment, "Written since");
	}

	#[test]
	fn fitotracks_backups_are_read() {
		let mut zip = Writer::default();
		zip.add("version.txt", b"5").unwrap();
		zip.add(
			"data.json",
			br#"{"intervalSets":[{"set":{"id":1,"name":"Sprints","state":0},"intervals":[{"id":1,"setId":1,"name":"Fast","delayMillis":30000}]},
				{"set":{"id":2,"name":"Gone","state":1},"intervals":[{"name":"x","delayMillis":1000}]}],
				"workoutTypes":[{"id":"t1","title":"Kayak","minDistance":6,"color":-16746312,"icon":"rowing","MET":5}]}"#,
		)
		.unwrap();
		let start = 1_900_000_000_000_i64;
		let samples: Vec<String> = (0..60)
			.map(|second| {
				format!(
					r#"{{"workoutId":3,"id":{second},"timestamp":{},"relativeTime":0,"latitude":{},"longitude":13.4,"elevation":80,"elevationMSL":40,"speed":3,"pressure":1000}}"#,
					start + second * 1000,
					52.5 + second as f64 * 3.0 / 111_270.0
				)
			})
			.collect();
		let workout = format!(
			r#"{{"workout":{{"id":3,"uuid":"u-1","start":{start},"end":{},"activeDuration":50000,"comment":null,"distance":177.5,"repetitions":150,"energy":12.5,"workoutTypeId":"t1","intervalSetUsedId":1,"dateString":"x"}},
				"samples":[{}],"pauses":[{{"workoutId":3,"id":1,"startDate":{},"endDate":{},"userInitiated":true}}],
				"events":[{{"timestamp":{start},"typeId":"interval"}}],"repetitionSamples":[{{"timestamp":{start},"timestampEnd":{},"repetitions":150,"frequency":2.5}}],
				"heartRateSamples":[{{"timestamp":{start},"heartRate":130}}],"hasRouteData":true}}"#,
			start + 60_000,
			samples.join(","),
			start + 20_000,
			start + 30_000,
			start + 60_000
		);
		zip.add("workout_0.json", workout.as_bytes()).unwrap();
		zip.add(
			"steps_2030.json",
			format!(
				r#"[{{"windowStart":{start},"steps":700,"activeMinutes":4}},{{"windowStart":{},"steps":50}}]"#,
				start + 1
			)
			.as_bytes(),
		)
		.unwrap();
		let backup = read(&zip.finish().unwrap()).unwrap();
		assert_eq!(backup.activities[0].name, "Kayak");
		assert_eq!(backup.activities[0].color, "#0078b8");
		assert_eq!(backup.intervals.len(), 1);
		assert_eq!(backup.intervals[0].intervals[0].seconds, 30);
		let (workout, track) = &backup.workouts[0];
		assert_eq!(
			(workout.id.as_str(), workout.activity.as_str()),
			("u-1", "t1")
		);
		assert_eq!((workout.active_ms, workout.distance_m), (50_000, 177.5));
		assert_eq!((workout.energy_kcal, workout.heart_mean), (12.5, 130.0));
		assert_eq!(
			(workout.repetitions, workout.origin),
			(150, Origin::Imported)
		);
		assert_eq!(track.samples[59].height, Some(40.0));
		assert_eq!(track.counts[0].per_minute, 150.0);
		assert_eq!(track.pauses.len(), 1);
		assert_eq!(
			(backup.steps[0].1.steps, backup.steps[0].1.active_minutes),
			(750, 4)
		);
		let (_directory, store) = store();
		assert_eq!(store.restore(&backup, true).unwrap().workouts, 1);
	}

	#[test]
	fn other_files_are_refused() {
		assert!(read(b"hello").is_err());
		let mut zip = Writer::default();
		zip.add("holiday.jpg", b"x").unwrap();
		assert!(
			read(&zip.finish().unwrap())
				.unwrap_err()
				.contains("no backup")
		);
		let mut zip = Writer::default();
		zip.add(ABOUT, br#"{"version":99}"#).unwrap();
		assert!(read(&zip.finish().unwrap()).unwrap_err().contains("newer"));
	}

	#[test]
	fn all_routes_go_into_one_archive() {
		let (_directory, store) = store();
		assert!(routes(&store).is_err());
		for _ in 0..2 {
			let (workout, track) = run(60, 3.0);
			store.put(&workout, Some(&track)).unwrap();
		}
		let bytes = routes(&store).unwrap();
		let archive = Archive::open(&bytes).unwrap();
		let names: Vec<&str> = archive.names().collect();
		assert_eq!(names.len(), 2);
		assert!(names[1].ends_with("-2.gpx"), "{names:?}");
	}
}

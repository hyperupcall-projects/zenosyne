// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `util/export/gpx/*.kt`.

//! Routes as GPX files, which nearly every other program reads and writes.

use std::fmt::Write;

use chrono::{DateTime, Duration, NaiveDateTime, SecondsFormat, Utc};

use super::activity::{self, Activities};
use super::workout::{Beat, Origin, Sample, Track, Workout};

/// Longer comments are cut in a file's name.
const NAME_COMMENT: usize = 50;

fn escape(text: &str) -> String {
	let mut escaped = String::with_capacity(text.len());
	for letter in text.chars() {
		match letter {
			'&' => escaped.push_str("&amp;"),
			'<' => escaped.push_str("&lt;"),
			'>' => escaped.push_str("&gt;"),
			'"' => escaped.push_str("&quot;"),
			'\t' | '\n' | '\r' => escaped.push(letter),
			// XML has no way to write the other control characters.
			letter if letter.is_control() => {}
			letter => escaped.push(letter),
		}
	}
	escaped
}

fn time(at: DateTime<Utc>) -> String {
	at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The workout as a GPX 1.1 file.
pub fn write(workout: &Workout, track: &Track, activities: &Activities) -> String {
	let name = &activities.get(&workout.activity).name;
	let title = if workout.comment.trim().is_empty() {
		name
	} else {
		&workout.comment
	};
	let mut gpx = String::with_capacity(400 + track.samples.len() * 200);
	gpx.push_str(concat!(
		"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
		"<gpx version=\"1.1\" creator=\"Zenosyne\" xmlns=\"http://www.topografix.com/GPX/1/1\"",
		" xmlns:gpxtpx=\"http://www.garmin.com/xmlschemas/TrackPointExtension/v1\">\n",
	));
	let _ = write!(
		gpx,
		"<metadata><name>{}</name><desc>{}</desc><time>{}</time></metadata>\n<trk><name>{}</name><desc>{}</desc><src>Zenosyne</src><type>{}</type>\n<trkseg>\n",
		escape(title),
		escape(name),
		time(workout.started_at),
		escape(title),
		escape(name),
		escape(&workout.activity),
	);
	let mut beats = track.beats.iter().peekable();
	let mut beat: Option<&Beat> = None;
	for sample in &track.samples {
		while let Some(next) = beats.next_if(|next| next.t <= sample.t) {
			beat = Some(next);
		}
		let _ = write!(
			gpx,
			"<trkpt lat=\"{:.7}\" lon=\"{:.7}\">",
			sample.lat, sample.lon
		);
		if let Some(height) = sample.height {
			let _ = write!(gpx, "<ele>{height:.1}</ele>");
		}
		let at = workout.started_at + Duration::milliseconds(sample.t);
		let _ = write!(
			gpx,
			"<time>{}</time><extensions><speed>{:.2}</speed>",
			time(at),
			sample.speed
		);
		if let Some(beat) = beat.filter(|beat| sample.t - beat.t < 10_000) {
			let _ = write!(
				gpx,
				"<gpxtpx:TrackPointExtension><gpxtpx:hr>{}</gpxtpx:hr></gpxtpx:TrackPointExtension>",
				beat.bpm
			);
		}
		gpx.push_str("</extensions></trkpt>\n");
	}
	gpx.push_str("</trkseg></trk></gpx>\n");
	gpx
}

/// A name for the workout's file, without its ending: when, what, and what
/// was said about it.
pub fn file_name(workout: &Workout, activities: &Activities) -> String {
	let when = workout
		.started_at
		.with_timezone(&chrono::Local)
		.format("%Y-%m-%d_%H-%M");
	let mut name = format!("workout-{when}-{}", activities.get(&workout.activity).name);
	let comment: String = workout.comment.trim().chars().take(NAME_COMMENT).collect();
	if !comment.is_empty() {
		name.push('-');
		name.push_str(&comment);
	}
	name.chars()
		.map(|letter| {
			if letter.is_alphanumeric() || matches!(letter, '-' | '_' | '.') {
				letter
			} else {
				'_'
			}
		})
		.collect()
}

fn read_time(text: &str) -> Option<DateTime<Utc>> {
	let text = text.trim();
	DateTime::parse_from_rfc3339(text)
		.map(|at| at.with_timezone(&Utc))
		.ok()
		.or_else(|| {
			// Some leave the time zone out. The standard says it is UTC.
			["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"]
				.iter()
				.find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
				.map(|at| at.and_utc())
		})
}

struct Read {
	at: DateTime<Utc>,
	sample: Sample,
	bpm: u16,
}

fn child<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
	node.children()
		.find(|child| child.tag_name().name() == name)
		.and_then(|child| child.text())
		.map(str::trim)
		.filter(|text| !text.is_empty())
}

fn read_point(point: roxmltree::Node<'_, '_>) -> Result<Read, String> {
	let degrees = |name: &str, most: f64| {
		point
			.attribute(name)
			.and_then(|value| value.trim().parse::<f64>().ok())
			.filter(|value| value.abs() <= most)
			.ok_or("A point of the track has no position.")
	};
	let at = child(point, "time")
		.ok_or("The track has no times, so it cannot be a workout.")
		.and_then(|text| read_time(text).ok_or("A time in the track could not be read."))?;
	let deep = |name: &str| {
		point
			.descendants()
			.find(|node| node.tag_name().name() == name)
			.and_then(|node| node.text())
			.and_then(|text| text.trim().parse::<f64>().ok())
			.filter(|value| value.is_finite() && *value >= 0.0)
	};
	Ok(Read {
		at,
		sample: Sample {
			t: 0,
			lat: degrees("lat", 90.0)?,
			lon: degrees("lon", 180.0)?,
			height: child(point, "ele")
				.and_then(|text| text.parse::<f64>().ok())
				.filter(|height| height.is_finite()),
			speed: deep("speed").unwrap_or(0.0),
		},
		bpm: deep("hr").unwrap_or(0.0).round().min(999.0) as u16,
	})
}

/// Every track of a GPX file as a workout. The workouts have their times and
/// what the file says of them; measuring them is up to the caller.
pub fn read(text: &str, activities: &Activities) -> Result<Vec<(Workout, Track)>, String> {
	let text = text.trim_start_matches('\u{feff}');
	let document = roxmltree::Document::parse(text)
		.map_err(|error| format!("This is no GPX file: {error}"))?;
	let root = document.root_element();
	if root.tag_name().name() != "gpx" {
		return Err("This is no GPX file.".into());
	}
	let metadata = root
		.children()
		.find(|node| node.tag_name().name() == "metadata");
	let of_file = |name: &str| {
		metadata
			.and_then(|node| child(node, name))
			.or_else(|| child(root, name))
	};
	let mut workouts = Vec::new();
	for node in root
		.children()
		.filter(|node| node.tag_name().name() == "trk")
	{
		let mut points = node
			.descendants()
			.filter(|point| point.tag_name().name() == "trkpt")
			.map(read_point)
			.collect::<Result<Vec<_>, _>>()?;
		points.sort_by_key(|point| point.at);
		points.dedup_by_key(|point| point.at);
		let (Some(first), Some(last)) = (points.first(), points.last()) else {
			continue;
		};
		let start = first.at;
		let known = match child(node, "type")
			.unwrap_or_default()
			.to_lowercase()
			.as_str()
		{
			"1" => activity::RUNNING.to_owned(),
			"2" | "biking" => activity::CYCLING.to_owned(),
			"11" => activity::WALKING.to_owned(),
			other => other.to_owned(),
		};
		let mut workout = Workout::new(
			if activities.knows(&known) {
				&known
			} else {
				activity::OTHER
			},
			start,
			last.at - start,
		);
		workout.origin = Origin::Imported;
		let title = child(node, "name")
			.or_else(|| child(node, "desc"))
			.or_else(|| of_file("name"))
			.or_else(|| of_file("desc"));
		// The activity's own name says nothing new.
		let name = &activities.get(&workout.activity).name;
		workout.comment = title
			.filter(|title| title != name)
			.unwrap_or_default()
			.to_owned();
		let mut track = Track::default();
		for mut point in points {
			point.sample.t = (point.at - start).num_milliseconds();
			track.samples.push(point.sample);
			if point.bpm > 0 {
				track.beats.push(Beat {
					t: point.sample.t,
					bpm: point.bpm,
				});
			}
		}
		track.fill_speeds();
		track.pause_at_gaps();
		workouts.push((workout, track));
	}
	if workouts.is_empty() {
		return Err("There is no track in this file.".into());
	}
	Ok(workouts)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::workout::tests::run;

	#[test]
	fn a_workout_comes_back_from_its_file() {
		let activities = Activities::default();
		let (mut workout, mut track) = run(300, 3.0);
		workout.comment = "River & <woods>\u{7}".into();
		track.beats = (0..300)
			.map(|s| Beat {
				t: s * 1000,
				bpm: 140,
			})
			.collect();
		let text = write(&workout, &track, &activities);
		let read = read(&text, &activities).unwrap();
		assert_eq!(read.len(), 1);
		let (mut again, route) = read.into_iter().next().unwrap();
		assert_eq!(again.comment, "River & <woods>");
		assert_eq!(
			(again.started_at, again.ended_at),
			(workout.started_at, workout.ended_at)
		);
		assert_eq!(
			(again.activity.as_str(), again.origin),
			("running", Origin::Imported)
		);
		again.measure(&route, activities.get("running"), 80.0);
		assert!((again.distance_m - workout.distance_m).abs() < 1.0);
		assert_eq!(again.heart_mean, 140.0);
		assert_eq!(route.samples[10].height, Some(40.0));
	}

	#[test]
	fn files_of_other_programs_are_read() {
		let text = r#"<?xml version="1.0"?>
<gpx version="1.0" creator="x" xmlns="http://www.topografix.com/GPX/1/0"><name>Sunday</name>
<trk><type>2</type><trkseg>
<trkpt lat="52.5" lon="13.4"><time>2030-05-04T08:00:00+02:00</time></trkpt>
<trkpt lat="52.501" lon="13.4"><time>2030-05-04T06:00:20Z</time></trkpt></trkseg><trkseg>
<trkpt lat="52.502" lon="13.4"><time>2030-05-04T06:05:00</time></trkpt>
</trkseg></trk>
<trk><trkseg/></trk></gpx>"#;
		let workouts = read(text, &Activities::default()).unwrap();
		assert_eq!(workouts.len(), 1);
		let (workout, track) = &workouts[0];
		assert_eq!(
			(workout.activity.as_str(), workout.comment.as_str()),
			("cycling", "Sunday")
		);
		assert_eq!(workout.total_ms(), 300_000);
		assert!((track.samples[1].speed - 5.56).abs() < 0.02);
		assert_eq!(track.active(300_000), 20_000);
	}

	#[test]
	fn what_is_no_workout_is_refused_in_words() {
		let activities = Activities::default();
		assert!(read("PK\u{3}", &activities).is_err());
		assert!(read("<kml/>", &activities).unwrap_err().contains("no GPX"));
		assert!(
			read("<gpx></gpx>", &activities)
				.unwrap_err()
				.contains("no track")
		);
		let timeless = r#"<gpx><trk><trkseg><trkpt lat="1" lon="2"/></trkseg></trk></gpx>"#;
		assert!(
			read(timeless, &activities)
				.unwrap_err()
				.contains("no times")
		);
		let nowhere = r#"<gpx><trk><trkseg><trkpt lat="100" lon="2"><time>2030-05-04T06:05:00Z</time></trkpt></trkseg></trk></gpx>"#;
		assert!(
			read(nowhere, &activities)
				.unwrap_err()
				.contains("no position")
		);
		// Entities could blow a small file up without end.
		let bomb = r#"<!DOCTYPE g [<!ENTITY a "aaaa">]><gpx><trk><name>&a;</name></trk></gpx>"#;
		assert!(read(bomb, &activities).is_err());
	}

	#[test]
	fn a_file_name_has_no_letters_a_folder_minds() {
		let (mut workout, _) = run(60, 3.0);
		workout.comment = "a/b: c?".repeat(20);
		let name = file_name(&workout, &Activities::default());
		assert!(name.starts_with("workout-2030-05-04_"), "{name}");
		assert!(name.contains("-Running-a_b__c_"), "{name}");
		assert!(name.chars().count() < 100 && !name.contains('/'));
	}
}

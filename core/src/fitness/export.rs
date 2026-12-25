// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `data/autoexport/*.kt`.

//! Copies made without anybody asking: each new workout as a GPX file, and
//! now and then a backup, to a folder or a server of the person's own.
//!
//! What a target still has to get is in the database, so a workout recorded
//! where there is no connection goes out once there is one.

use std::collections::BTreeMap;
use std::sync::Mutex;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::store::Store;
use super::{Workout, archive, gpx, http};
use crate::secrets::{self, keys};

/// What goes to a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
	/// Each new workout.
	#[default]
	Workouts,
	/// Everything, every few days.
	Backups,
}

/// Where it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
	/// A folder on the phone, by the address Android gave it.
	Folder { uri: String, name: String },
	/// A server that takes files by HTTP POST.
	Server { url: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
	pub id: String,
	pub what: What,
	pub place: Place,
	/// Days between backups.
	pub every_days: u32,
}

/// The days between backups there are to choose from.
pub const EVERY_DAYS: [u32; 5] = [1, 2, 3, 7, 14];

impl Target {
	pub fn new(what: What, place: Place) -> Self {
		Self {
			id: super::new_id(),
			what,
			place,
			every_days: 7,
		}
	}

	/// What it is called in a list.
	pub fn name(&self) -> &str {
		match &self.place {
			Place::Folder { name, .. } => name,
			Place::Server { url } => http::host(url),
		}
	}
}

/// How a target is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
	/// The workouts it has yet to get.
	pub waiting: Vec<String>,
	pub last: Option<DateTime<Utc>>,
	/// Why the last attempt failed.
	pub error: Option<String>,
}

/// A file on its way.
struct File {
	name: String,
	bytes: Vec<u8>,
	kind: &'static str,
	about: Vec<(&'static str, String)>,
}

/// Checks an address somebody typed in.
pub fn check_address(url: &str) -> Result<String, String> {
	let url = url.trim();
	let rest = url
		.strip_prefix("https://")
		.or_else(|| url.strip_prefix("http://"));
	match rest {
		Some(rest)
			if !rest.is_empty() && !rest.starts_with('/') && !url.contains(char::is_whitespace) =>
		{
			Ok(url.to_owned())
		}
		_ => Err("Enter an address that begins with https:// or http://.".into()),
	}
}

fn tokens() -> BTreeMap<String, String> {
	secrets::path()
		.and_then(|path| {
			secrets::read(&path, keys::FITNESS_EXPORT_TOKENS)
				.inspect_err(|error| log::warn!("could not read the export tokens: {error}"))
				.ok()?
		})
		.unwrap_or_default()
}

fn set_token(id: &str, token: Option<&str>) -> Result<(), String> {
	let mut all = tokens();
	let changed = match token.map(str::trim).filter(|token| !token.is_empty()) {
		Some(token) => all.insert(id.into(), token.into()).as_deref() != Some(token),
		None => all.remove(id).is_some(),
	};
	if !changed {
		return Ok(());
	}
	let path = secrets::path().ok_or("There is nowhere to keep the token.")?;
	secrets::write(&path, keys::FITNESS_EXPORT_TOKENS, &all).map_err(|error| error.to_string())
}

impl Store {
	pub fn export_targets(&self) -> Result<Vec<(Target, State)>, String> {
		self.exports()
	}

	/// Adds a target, or changes one. A server's token is kept apart, with
	/// this device's other secrets.
	pub fn put_export_target(&self, target: &Target, token: Option<&str>) -> Result<(), String> {
		if let Some(token) = token {
			set_token(&target.id, Some(token))?;
		}
		self.put_export(target, |state| state.error = None)
	}

	pub fn delete_export_target(&self, id: &str) -> Result<(), String> {
		self.delete_export(id)?;
		set_token(id, None)
	}

	/// Notes that a workout is new, for every target that wants them.
	pub fn queue_export(&self, workout: &str) -> Result<(), String> {
		for (target, _) in self.exports()? {
			if target.what == What::Workouts {
				self.put_export(&target, |state| {
					if !state.waiting.iter().any(|id| id == workout) {
						state.waiting.push(workout.into());
					}
				})?;
			}
		}
		Ok(())
	}
}

fn is_due(target: &Target, state: &State, now: DateTime<Utc>) -> bool {
	match target.what {
		What::Workouts => !state.waiting.is_empty(),
		What::Backups => state
			.last
			.is_none_or(|last| now - last >= Duration::days(i64::from(target.every_days.max(1)))),
	}
}

/// Whether any target is to get something now.
pub fn anything_due(store: &Store, now: DateTime<Utc>) -> Result<bool, String> {
	Ok(store
		.exports()?
		.iter()
		.any(|(target, state)| is_due(target, state, now)))
}

/// Sends what is due. `folder` writes a file (its name and type, then what is
/// in it) to a folder on the phone. Blocks, and does nothing while another
/// thread is at it.
pub fn run(
	store: &Store,
	now: DateTime<Utc>,
	folder: &dyn Fn(&str, &str, &str, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
	static RUNNING: Mutex<()> = Mutex::new(());
	let Ok(_running) = RUNNING.try_lock() else {
		return Ok(());
	};
	send_due(store, now, folder)
}

fn send_due(
	store: &Store,
	now: DateTime<Utc>,
	folder: &dyn Fn(&str, &str, &str, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
	for (target, state) in store.exports()? {
		if !is_due(&target, &state, now) {
			continue;
		}
		let send = |file: &File| match &target.place {
			Place::Folder { uri, .. } => folder(uri, &file.name, file.kind, &file.bytes),
			Place::Server { url } => post(url, tokens().get(&target.id), file),
		};
		let result = match target.what {
			What::Workouts => send_workouts(store, &target, &state, now, &send),
			What::Backups => {
				let name = format!("zenosyne-fitness-{}.zip", now.format("%Y-%m-%d"));
				let sent = store
					.everything()
					.and_then(|all| archive::write(&all))
					.and_then(|bytes| {
						send(&File {
							name,
							bytes,
							kind: "application/zip",
							about: vec![("Zenosyne-Type", "backup".into())],
						})
					});
				sent.and_then(|()| {
					store.put_export(&target, |state| {
						state.last = Some(now);
						state.error = None;
					})
				})
			}
		};
		if let Err(error) = result {
			log::warn!("an automatic export failed: {error}");
			store.put_export(&target, |state| state.error = Some(error))?;
		}
	}
	Ok(())
}

fn send_workouts(
	store: &Store,
	target: &Target,
	state: &State,
	now: DateTime<Utc>,
	send: &dyn Fn(&File) -> Result<(), String>,
) -> Result<(), String> {
	let activities = store.activities()?;
	for id in &state.waiting {
		// One deleted since has nothing to send, and one without a route
		// would be an empty file.
		if let Some(workout) = store.workout(id)? {
			let track = store.track(id)?;
			if !track.samples.is_empty() {
				send(&File {
					name: format!("{}.gpx", gpx::file_name(&workout, &activities)),
					bytes: gpx::write(&workout, &track, &activities).into_bytes(),
					kind: "application/gpx+xml",
					about: about(&workout),
				})?;
			}
		}
		store.put_export(target, |state| {
			state.waiting.retain(|waiting| waiting != id);
			state.last = Some(now);
			state.error = None;
		})?;
	}
	Ok(())
}

fn about(workout: &Workout) -> Vec<(&'static str, String)> {
	vec![
		("Zenosyne-Type", "workout-gpx".into()),
		(
			"Zenosyne-Timestamp",
			workout.started_at.timestamp().to_string(),
		),
		(
			"Zenosyne-Workout-Type",
			urlencoding::encode(&workout.activity).into_owned(),
		),
		(
			"Zenosyne-Comment",
			urlencoding::encode(&workout.comment).into_owned(),
		),
	]
}

fn post(url: &str, token: Option<&String>, file: &File) -> Result<(), String> {
	let mut request = http::agent(120).post(url).header("Content-Type", file.kind);
	for (name, value) in &file.about {
		request = request.header(*name, value);
	}
	if let Some(token) = token {
		request = request.header("Authorization", format!("Bearer {token}"));
	}
	let host = http::host(url);
	let response = request.send(&file.bytes[..]).map_err(|error| {
		log::warn!("{host}: {}", crate::places::transport_kind(&error));
		format!("{host} could not be reached.")
	})?;
	let status = response.status();
	// A server elsewhere would get the token too, so none is followed.
	if status.is_success() {
		Ok(())
	} else {
		Err(format!("{host} answered HTTP {}.", status.as_u16()))
	}
}

#[cfg(test)]
mod tests {
	use std::cell::RefCell;

	use super::*;
	use crate::fitness::store::tests::store;
	use crate::fitness::workout::tests::run as jog;

	fn nowhere(_: &str, _: &str, _: &str, _: &[u8]) -> Result<(), String> {
		panic!("nothing goes to a folder here")
	}

	#[test]
	fn a_new_workout_waits_until_the_server_has_it() {
		crate::init_test_storage!();
		let (_directory, store) = store();
		let (url, requests) = http::serve(vec![(500, Vec::new()), (200, Vec::new())]);
		let target = Target::new(
			What::Workouts,
			Place::Server {
				url: format!("{url}/in"),
			},
		);
		store.put_export_target(&target, Some("secret")).unwrap();
		let (mut workout, track) = jog(60, 3.0);
		workout.comment = "Früh".into();
		store.put(&workout, Some(&track)).unwrap();
		let now = workout.ended_at;
		assert!(!anything_due(&store, now).unwrap());
		store.queue_export(&workout.id).unwrap();
		store.queue_export(&workout.id).unwrap();
		assert!(anything_due(&store, now).unwrap());

		send_due(&store, now, &nowhere).unwrap();
		let state = store.export_targets().unwrap().remove(0).1;
		assert_eq!(state.waiting.len(), 1);
		assert!(state.error.unwrap().contains("500"));
		send_due(&store, now, &nowhere).unwrap();
		let state = store.export_targets().unwrap().remove(0).1;
		assert_eq!(
			(state.waiting.len(), state.last, state.error),
			(0, Some(now), None)
		);

		let (head, body) = requests.join().unwrap().remove(1);
		let head = head.to_lowercase();
		assert!(head.starts_with("post /in "));
		assert!(head.contains("authorization: bearer secret"));
		assert!(head.contains("zenosyne-comment: fr%c3%bch"));
		assert!(String::from_utf8(body).unwrap().contains("<trkpt"));
		store.delete_export_target(&target.id).unwrap();
		assert!(!tokens().contains_key(&target.id));
	}

	#[test]
	fn a_backup_goes_to_its_folder_every_few_days() {
		let (_directory, store) = store();
		let (workout, track) = jog(60, 3.0);
		store.put(&workout, Some(&track)).unwrap();
		let place = Place::Folder {
			uri: "content://docs/1".into(),
			name: "Backups".into(),
		};
		store
			.put_export_target(&Target::new(What::Backups, place), None)
			.unwrap();
		let files = RefCell::new(Vec::new());
		let folder = |uri: &str, name: &str, _: &str, bytes: &[u8]| {
			assert_eq!(uri, "content://docs/1");
			files.borrow_mut().push((name.to_owned(), bytes.to_vec()));
			Ok(())
		};
		let start = workout.ended_at;
		for day in 0..15 {
			send_due(&store, start + Duration::days(day), &folder).unwrap();
		}
		let files = files.into_inner();
		assert_eq!(files.len(), 3);
		assert_eq!(files[0].0, "zenosyne-fitness-2030-05-04.zip");
		assert_eq!(archive::read(&files[0].1).unwrap().workouts.len(), 1);
	}

	#[test]
	fn an_address_has_to_be_one() {
		assert_eq!(
			check_address(" https://a.example/x ").unwrap(),
			"https://a.example/x"
		);
		assert!(check_address("http://192.168.0.2:8080").is_ok());
		for wrong in [
			"",
			"a.example",
			"ftp://a",
			"https://",
			"https:///x",
			"https://a b",
		] {
			assert!(check_address(wrong).is_err(), "{wrong}");
		}
	}
}

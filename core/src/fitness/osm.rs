// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `util/osm/*.kt`. Signing in is Zenosyne's
// own: it uses an application the person registered, and no secret.

//! Giving a route to OpenStreetMap, whose mappers trace paths from them.

use std::net::TcpListener;

use serde::Deserialize;

use super::http;
use super::profile::{Settings, TraceVisibility};
use super::workout::{Track, Workout};
use super::{Activities, gpx};
use crate::calendar::oauth;
use crate::secrets::{self, keys};

const SITE: &str = "https://www.openstreetmap.org";
const API: &str = "https://api.openstreetmap.org";
/// Where a person registers an application of their own.
pub const REGISTER: &str = "https://www.openstreetmap.org/oauth2/applications/new";
/// What to enter there as its redirect address.
pub const REDIRECT: &str = "http://127.0.0.1/";
const SCOPE: &str = "read_gpx write_gpx";
/// How much of each end of a route is left out on request, in meters.
pub const CUT_M: f64 = 300.0;
const MAX_ANSWER: u64 = 64 * 1024;

/// Whether this device is signed in.
pub fn is_signed_in() -> bool {
	token().is_some()
}

fn token() -> Option<String> {
	secrets::read(&secrets::path()?, keys::OSM_TOKEN)
		.inspect_err(|error| log::warn!("could not read the OpenStreetMap sign-in: {error}"))
		.ok()?
}

pub fn sign_out() -> Result<(), String> {
	let path = secrets::path().ok_or("There is nowhere to keep a sign-in.")?;
	secrets::remove(&path, keys::OSM_TOKEN).map_err(|error| error.to_string())
}

/// Opens OpenStreetMap in the browser and waits until the person agreed
/// there. Blocks.
pub fn sign_in(client: &str) -> Result<(), String> {
	let client = client.trim();
	if client.is_empty() {
		return Err("Enter the client ID of your OpenStreetMap application first.".into());
	}
	let path = secrets::path().ok_or("There is nowhere to keep a sign-in.")?;
	let token = authorize(SITE, client, oauth::open_in_browser)?;
	secrets::write(&path, keys::OSM_TOKEN, &token).map_err(|error| error.to_string())
}

fn authorize(
	site: &str,
	client: &str,
	open: impl FnOnce(&str) -> Result<(), String>,
) -> Result<String, String> {
	#[derive(Deserialize)]
	struct Answer {
		access_token: String,
	}
	let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
	let port = listener
		.local_addr()
		.map_err(|error| error.to_string())?
		.port();
	let redirect = format!("http://127.0.0.1:{port}/");
	let verifier = oauth::random_token(32)?;
	let state = oauth::random_token(16)?;
	let encode = |text: &str| urlencoding::encode(text).into_owned();
	open(&format!(
		"{site}/oauth2/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
		encode(client),
		encode(&redirect),
		encode(SCOPE),
		encode(&oauth::code_challenge(&verifier)),
		encode(&state),
	))?;
	let code = oauth::wait_for_code(&listener, &state, "OpenStreetMap")?;
	let form = oauth::form(&[
		("grant_type", "authorization_code"),
		("client_id", client),
		("code", &code),
		("redirect_uri", &redirect),
		("code_verifier", &verifier),
	]);
	let response = http::agent(30)
		.post(format!("{site}/oauth2/token"))
		.header("Content-Type", "application/x-www-form-urlencoded")
		.send(form)
		.map_err(|error| unreachable(&error))?;
	let status = response.status();
	if !status.is_success() {
		return Err(format!(
			"OpenStreetMap refused the sign-in (HTTP {}). Check the client ID and that its redirect address is {REDIRECT}.",
			status.as_u16()
		));
	}
	let answer: Answer = serde_json::from_slice(&http::body(response, MAX_ANSWER)?)
		.map_err(|_| "OpenStreetMap's answer made no sense.")?;
	Ok(answer.access_token)
}

fn unreachable(error: &ureq::Error) -> String {
	log::warn!("OpenStreetMap: {}", crate::places::transport_kind(error));
	"OpenStreetMap could not be reached. Check your connection and try again.".into()
}

/// What to give away of a workout.
#[derive(Debug, Clone, PartialEq)]
pub struct Upload {
	pub description: String,
	pub visibility: TraceVisibility,
	pub cut_ends: bool,
}

impl Upload {
	pub fn of(workout: &Workout, activities: &Activities, settings: &Settings) -> Self {
		Self {
			description: if workout.comment.trim().is_empty() {
				activities.get(&workout.activity).name.clone()
			} else {
				workout.comment.clone()
			},
			visibility: settings.osm_visibility,
			cut_ends: settings.osm_cut_ends,
		}
	}
}

/// Uploads the route, and returns the ID it got.
pub fn upload(
	workout: &Workout,
	track: &Track,
	activities: &Activities,
	upload: &Upload,
) -> Result<String, String> {
	let token = token().ok_or("Sign in to OpenStreetMap first.")?;
	upload_to(API, &token, workout, track, activities, upload)
}

fn upload_to(
	api: &str,
	token: &str,
	workout: &Workout,
	track: &Track,
	activities: &Activities,
	upload: &Upload,
) -> Result<String, String> {
	let mut route = if upload.cut_ends {
		track.without_ends(CUT_M)
	} else {
		track.clone()
	};
	if route.samples.len() < 2 {
		return Err("The route is too short to be uploaded.".into());
	}
	// A heart rate is nothing for a map.
	route.beats.clear();
	let mut described = workout.clone();
	described.comment.clone_from(&upload.description);
	let file = gpx::write(&described, &route, activities);
	let tag = activities.get(&workout.activity).name.replace(',', " ");
	let boundary = format!("zenosyne-{}", oauth::random_token(16)?);
	let mut body = Vec::with_capacity(file.len() + 1024);
	let description = if upload.description.trim().is_empty() {
		&tag
	} else {
		&upload.description
	};
	for (name, value) in [
		("description", description.as_str()),
		("tags", tag.as_str()),
		("visibility", upload.visibility.key()),
	] {
		body.extend_from_slice(
			format!(
				"--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
			)
			.as_bytes(),
		);
	}
	body.extend_from_slice(
		format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"route.gpx\"\r\nContent-Type: application/gpx+xml\r\n\r\n{file}\r\n--{boundary}--\r\n")
			.as_bytes(),
	);
	let response = http::agent(90)
		.post(format!("{api}/api/0.6/gpx"))
		.header("Authorization", format!("Bearer {token}"))
		.header(
			"Content-Type",
			format!("multipart/form-data; boundary={boundary}"),
		)
		.send(body)
		.map_err(|error| unreachable(&error))?;
	match response.status().as_u16() {
		200..=299 => Ok(String::from_utf8_lossy(&http::body(response, MAX_ANSWER)?)
			.trim()
			.into()),
		401 | 403 => Err("OpenStreetMap no longer accepts the sign-in. Sign in again.".into()),
		status => Err(format!("OpenStreetMap refused the route (HTTP {status}).")),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::workout::tests::run;

	#[test]
	fn signing_in_proves_who_asked() {
		let (site, requests) = http::serve(vec![(200, br#"{"access_token":"t1"}"#.to_vec())]);
		let token = authorize(&site, "client", |url| {
			// The browser, which is sent back with a code.
			let query = |name: &str| {
				let value = url
					.split(&format!("{name}="))
					.nth(1)
					.unwrap()
					.split('&')
					.next();
				urlencoding::decode(value.unwrap()).unwrap().into_owned()
			};
			assert!(url.contains("code_challenge_method=S256"));
			assert_eq!(query("scope"), SCOPE);
			let (redirect, state) = (query("redirect_uri"), query("state"));
			assert!(redirect.starts_with("http://127.0.0.1:") && redirect.ends_with('/'));
			std::thread::spawn(move || {
				let agent = http::agent(10);
				// Somebody else on the phone tries first.
				let _ = agent.get(format!("{redirect}?code=evil&state=x")).call();
				let _ = agent
					.get(format!("{redirect}?code=c1&state={state}"))
					.call();
			});
			Ok(())
		});
		assert_eq!(token.unwrap(), "t1");
		let (head, body) = requests.join().unwrap().remove(0);
		let body = String::from_utf8(body).unwrap();
		assert!(head.starts_with("POST /oauth2/token "));
		assert!(body.contains("code=c1&") && body.contains("code_verifier="));
		assert!(!body.contains("client_secret"));
	}

	#[test]
	fn a_route_goes_without_its_ends_and_its_heartbeat() {
		let (api, requests) = http::serve(vec![(200, b"4711".to_vec()), (401, Vec::new())]);
		let (workout, mut track) = run(600, 3.0);
		track.beats = vec![crate::fitness::workout::Beat {
			t: 300_000,
			bpm: 150,
		}];
		let activities = Activities::default();
		let what = Upload {
			description: "River path".into(),
			visibility: TraceVisibility::Private,
			cut_ends: true,
		};
		let send = |track| upload_to(&api, "t1", &workout, track, &activities, &what);
		assert_eq!(send(&track).unwrap(), "4711");
		assert!(send(&track).unwrap_err().contains("Sign in again"));
		let short = crate::fitness::workout::tests::straight(60, 3.0);
		assert!(send(&short).unwrap_err().contains("too short"));
		let (head, body) = requests.join().unwrap().remove(0);
		let body = String::from_utf8(body).unwrap();
		assert!(head.starts_with("POST /api/0.6/gpx "));
		assert!(head.contains("Bearer t1"));
		for part in [
			"name=\"visibility\"\r\n\r\nprivate",
			"River path",
			"filename=\"route.gpx\"",
		] {
			assert!(body.contains(part), "{part}");
		}
		assert!(!body.contains("gpxtpx:hr"));
		let points = body.matches("<trkpt").count();
		assert!((395..=405).contains(&points), "{points}");
	}
}

//! The squares the map is made of, from OpenStreetMap's servers or Mapbox's and
//! from the copies kept of them.
//!
//! The servers are run by volunteers, who ask apps to say who they are, to
//! keep what they got for at least a week, and to fetch only what somebody is
//! looking at (<https://operations.osmfoundation.org/policies/tiles/>).
//!
//! Mapbox asks for a token, counts every square, and wants its logo and links on
//! the map (<https://docs.mapbox.com/api/maps/static-tiles/>). Its copies are kept
//! for only as long as its server says they are good.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use super::http;
use super::profile::MapStyle;
use crate::fsutil::{Kind, write_atomic};

/// How long a copy is as good as new.
const FRESH: Duration = Duration::from_secs(14 * 24 * 3600);
/// The same for one of Mapbox's, which is what its server says.
const FRESH_MAPBOX: Duration = Duration::from_secs(12 * 3600);
/// What the copies may take up. The oldest go first.
const ROOM: u64 = 150 * 1024 * 1024;
/// How many new copies are made before looking whether there is room.
const LOOK_EVERY: u32 = 200;
/// How many squares are fetched at once.
const AT_ONCE: u32 = 4;
/// How long no server is asked after none could be reached.
const RETRY: Duration = Duration::from_secs(15);
const MAX_BYTES: u64 = 4 * 1024 * 1024;

impl MapStyle {
	/// The closest it can be looked at.
	pub fn max_zoom(self) -> u32 {
		match self {
			Self::Standard => 19,
			Self::Humanitarian => 18,
			// Its squares are twice as wide, so this is as close as 20.
			Self::Mapbox => 19,
			Self::Offline | Self::Blank => 20,
		}
	}

	/// How wide a square is meant to be shown, in pixels of the page. Mapbox
	/// counts each one, and four small ones cover what one large one does.
	pub fn square(self) -> u32 {
		match self {
			Self::Mapbox => 512,
			_ => 256,
		}
	}

	/// Who made it, which has to be said beside it.
	pub fn credit(self) -> &'static str {
		match self {
			Self::Standard | Self::Offline => "© OpenStreetMap contributors",
			Self::Humanitarian => {
				"© OpenStreetMap contributors, tiles by HOT, hosted by OSM France"
			}
			Self::Mapbox => "© Mapbox © OpenStreetMap",
			Self::Blank => "",
		}
	}

	fn fresh(self) -> Duration {
		match self {
			Self::Mapbox => FRESH_MAPBOX,
			_ => FRESH,
		}
	}

	fn server(self) -> Option<&'static str> {
		match self {
			Self::Standard => Some("https://tile.openstreetmap.org"),
			Self::Humanitarian => Some("https://a.tile.openstreetmap.fr/hot"),
			Self::Mapbox => Some("https://api.mapbox.com/styles/v1/mapbox/outdoors-v12/tiles/512"),
			Self::Offline | Self::Blank => None,
		}
	}

	/// Where a square is on `server`. The token is Mapbox's, and goes nowhere else.
	fn address(self, server: &str, Tile { z, x, y }: Tile, token: &str) -> Result<String, String> {
		if self != Self::Mapbox {
			return Ok(format!("{server}/{z}/{x}/{y}.png"));
		}
		let token = token.trim();
		if token.is_empty() {
			return Err("Mapbox needs an access token.".into());
		}
		let token = urlencoding::encode(token);
		// Twice as fine, for the screens of phones.
		Ok(format!("{server}/{z}/{x}/{y}@2x?access_token={token}"))
	}

	fn folder(self) -> &'static str {
		match self {
			Self::Humanitarian => "humanitarian",
			Self::Mapbox => "mapbox",
			_ => "standard",
		}
	}
}

/// Which square: how close, and which column and row of the world at that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
	pub z: u32,
	pub x: u32,
	pub y: u32,
}

impl Tile {
	pub fn is_on_the_map(self, style: MapStyle) -> bool {
		self.z <= style.max_zoom() && self.x < 1 << self.z && self.y < 1 << self.z
	}

	/// The square (as fractions) that a place is in, for drawing it.
	pub fn position(lat: f64, lon: f64, z: u32) -> (f64, f64) {
		let size = f64::from(1_u32 << z.min(30));
		let lat = lat.clamp(-85.051_128, 85.051_128).to_radians();
		(
			(lon + 180.0) / 360.0 * size,
			(1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * size,
		)
	}
}

/// Where the copies are.
pub fn directory() -> Option<PathBuf> {
	Some(crate::config::project_dirs()?.cache_dir().join("map-tiles"))
}

/// How many are being fetched, and until when nobody is to try.
static FETCHING: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));
static FETCHED: Condvar = Condvar::new();

struct Turn;

impl Turn {
	fn take() -> Result<Self, String> {
		let mut state = FETCHING.lock().unwrap_or_else(PoisonError::into_inner);
		loop {
			if state.1.is_some_and(|until| Instant::now() < until) {
				return Err("The map server cannot be reached.".into());
			}
			if state.0 < AT_ONCE {
				state.0 += 1;
				return Ok(Self);
			}
			state = FETCHED.wait(state).unwrap_or_else(PoisonError::into_inner);
		}
	}
}

impl Drop for Turn {
	fn drop(&mut self) {
		FETCHING.lock().unwrap_or_else(PoisonError::into_inner).0 -= 1;
		FETCHED.notify_all();
	}
}

/// Where the copy of a square is.
fn copy_path(directory: &Path, style: MapStyle, Tile { z, x, y }: Tile) -> PathBuf {
	directory
		.join(style.folder())
		.join(format!("{z}/{x}/{y}.png"))
}

/// The copy of a square, if that is still as good as new. This asks no server.
pub fn kept(directory: &Path, style: MapStyle, tile: Tile) -> Option<Vec<u8>> {
	style.server()?;
	let path = copy_path(directory, style, tile);
	let modified = fs::metadata(&path).and_then(|metadata| metadata.modified());
	let age = SystemTime::now().duration_since(modified.ok()?).ok()?;
	(age < style.fresh()).then(|| fs::read(&path).ok())?
}

/// The square as a PNG or JPEG picture. This waits for the server. `token` is only for Mapbox.
pub fn get(directory: &Path, style: MapStyle, tile: Tile, token: &str) -> Result<Vec<u8>, String> {
	let server = style.server().ok_or("This map is not on a server.")?;
	get_from(server, directory, style, tile, token)
}

fn get_from(
	server: &str,
	directory: &Path,
	style: MapStyle,
	tile: Tile,
	token: &str,
) -> Result<Vec<u8>, String> {
	if !tile.is_on_the_map(style) {
		return Err("There is no such place.".into());
	}
	if let Some(bytes) = kept(directory, style, tile) {
		return Ok(bytes);
	}
	let path = copy_path(directory, style, tile);
	match fetch(&style.address(server, tile, token)?) {
		Ok(bytes) => {
			if let Some(folder) = path.parent()
				&& let Err(error) = fs::create_dir_all(folder)
					.and_then(|()| write_atomic(&path, &bytes, Kind::Cache))
			{
				log::warn!("could not keep a square of the map: {error}");
			}
			static NEW: AtomicU32 = AtomicU32::new(0);
			let new = NEW.fetch_add(1, Ordering::Relaxed);
			if new % LOOK_EVERY == LOOK_EVERY - 1 {
				make_room(directory, ROOM);
			}
			if new % LOOK_EVERY == 0 {
				forget_old(&directory.join(MapStyle::Mapbox.folder()), FRESH_MAPBOX);
			}
			Ok(bytes)
		}
		// An old map is better than none, but Mapbox's are not kept that long.
		Err(error) => (style != MapStyle::Mapbox)
			.then(|| fs::read(&path).ok())
			.flatten()
			.ok_or(error),
	}
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
	// One for all of them, so that a server is not greeted anew for each square.
	static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| http::agent(20));
	let _turn = Turn::take()?;
	let response = AGENT.get(url).call().map_err(|error| {
		log::warn!(
			"{}: {}",
			http::host(url),
			crate::places::transport_kind(&error)
		);
		FETCHING.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(Instant::now() + RETRY);
		"The map server cannot be reached.".to_owned()
	})?;
	let status = response.status();
	if matches!(status.as_u16(), 401 | 403) {
		return Err("The map server does not accept the access token.".into());
	}
	if !status.is_success() {
		return Err(format!("The map server answered HTTP {}.", status.as_u16()));
	}
	let bytes = http::body(response, MAX_BYTES)?;
	if !bytes.starts_with(b"\x89PNG") && !bytes.starts_with(b"\xff\xd8") {
		return Err("The map server answered with something other than a map.".into());
	}
	Ok(bytes)
}

fn files(directory: &Path, found: &mut Vec<(SystemTime, u64, PathBuf)>) {
	for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
		let Ok(metadata) = entry.metadata() else {
			continue;
		};
		if metadata.is_dir() {
			files(&entry.path(), found);
		} else if let Ok(modified) = metadata.modified() {
			found.push((modified, metadata.len(), entry.path()));
		}
	}
}

/// Removes the oldest copies until the rest take up three quarters of `room`,
/// if they take up more than all of it.
fn make_room(directory: &Path, room: u64) {
	let mut found = Vec::new();
	files(directory, &mut found);
	let mut size: u64 = found.iter().map(|(_, size, _)| size).sum();
	if size <= room {
		return;
	}
	found.sort();
	for (_, length, path) in found {
		if size <= room / 4 * 3 {
			break;
		}
		if fs::remove_file(&path).is_ok() {
			size -= length;
		}
	}
}

/// Removes the copies in `directory` that are older than `age`.
fn forget_old(directory: &Path, age: Duration) {
	let mut found = Vec::new();
	files(directory, &mut found);
	let now = SystemTime::now();
	for (modified, _, path) in found {
		if now.duration_since(modified).is_ok_and(|old| old >= age)
			&& let Err(error) = fs::remove_file(&path)
		{
			log::warn!("could not remove an old square of the map: {error}");
		}
	}
}

/// What the copies take up, in bytes.
pub fn size(directory: &Path) -> u64 {
	let mut found = Vec::new();
	files(directory, &mut found);
	found.iter().map(|(_, size, _)| size).sum()
}

/// Forgets all copies, and with them where somebody looked.
pub fn clear(directory: &Path) -> std::io::Result<()> {
	match fs::remove_dir_all(directory) {
		Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
		_ => Ok(()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The turns are the process's, so tests that fetch take theirs in one.
	#[test]
	fn squares_are_fetched_once_and_kept() {
		let picture = b"\x89PNG and so on".to_vec();
		let (server, requests) = http::serve(vec![
			(200, picture.clone()),
			(200, b"<html>".to_vec()),
			(429, Vec::new()),
		]);
		let directory = tempfile::tempdir().unwrap();
		let get = |x| {
			let tile = Tile { z: 3, x, y: 2 };
			get_from(
				&server,
				directory.path(),
				MapStyle::Standard,
				tile,
				"pk.secret",
			)
		};
		assert_eq!(get(1).unwrap(), picture);
		assert_eq!(get(1).unwrap(), picture);
		assert!(get(2).is_err());
		assert!(get(2).unwrap_err().contains("429"));
		let requests = requests.join().unwrap();
		assert_eq!(requests.len(), 3);
		assert!(requests[0].0.starts_with("GET /3/1/2.png "));
		// Mapbox's token is nobody else's business.
		assert!(requests.iter().all(|(head, _)| !head.contains("secret")));
		let agent = format!("user-agent: {}\r\n", http::USER_AGENT).to_lowercase();
		assert!(requests[0].0.to_lowercase().contains(&agent));
		assert_eq!(size(directory.path()), picture.len() as u64);

		// The server is gone now. An old copy is still shown, and nobody
		// waits for the rest.
		let path = directory.path().join("standard/3/1/2.png");
		let old = SystemTime::now() - FRESH * 2;
		fs::File::options()
			.write(true)
			.open(&path)
			.unwrap()
			.set_modified(old)
			.unwrap();
		let first = Tile { z: 3, x: 1, y: 2 };
		assert_eq!(kept(directory.path(), MapStyle::Standard, first), None);
		assert_eq!(get(1).unwrap(), picture);
		assert!(get(4).unwrap_err().contains("cannot be reached"));
		FETCHING.lock().unwrap().1 = None;

		clear(directory.path()).unwrap();
		assert_eq!(size(directory.path()), 0);
		mapbox_is_asked_with_the_token_and_not_kept_for_long();
	}

	fn mapbox_is_asked_with_the_token_and_not_kept_for_long() {
		let picture = b"\x89PNG and so on".to_vec();
		let (server, requests) = http::serve(vec![
			(200, picture.clone()),
			(401, b"{}".to_vec()),
			(500, Vec::new()),
		]);
		let directory = tempfile::tempdir().unwrap();
		let get = |x, token: &str| {
			let tile = Tile { z: 3, x, y: 2 };
			get_from(&server, directory.path(), MapStyle::Mapbox, tile, token)
		};
		// Without a token nobody is asked.
		assert!(get(1, " ").unwrap_err().contains("token"));
		assert_eq!(get(1, " pk.a&b ").unwrap(), picture);
		assert_eq!(get(1, "pk.a&b").unwrap(), picture);
		let refused = get(2, "pk.bad").unwrap_err();
		assert!(refused.contains("does not accept") && !refused.contains("pk.bad"));

		// After half a day the copy is no longer shown.
		let path = directory.path().join("mapbox/3/1/2.png");
		fs::File::options()
			.write(true)
			.open(&path)
			.unwrap()
			.set_modified(SystemTime::now() - FRESH_MAPBOX)
			.unwrap();
		assert!(get(1, "pk.a&b").is_err());
		forget_old(&directory.path().join("mapbox"), FRESH_MAPBOX);
		assert!(!path.exists());

		let requests = requests.join().unwrap();
		assert_eq!(requests.len(), 3);
		let first = "GET /3/1/2@2x?access_token=pk.a%26b ";
		assert!(requests[0].0.starts_with(first), "{}", requests[0].0);
	}

	#[test]
	fn nothing_is_asked_for_that_is_not_on_the_map() {
		let directory = tempfile::tempdir().unwrap();
		let get = |z, x, y, style| get(directory.path(), style, Tile { z, x, y }, "");
		assert!(get(2, 4, 0, MapStyle::Standard).is_err());
		assert!(get(25, 0, 0, MapStyle::Standard).is_err());
		assert!(get(1, 0, 0, MapStyle::Blank).is_err());
	}

	#[test]
	fn the_oldest_copies_make_room() {
		let directory = tempfile::tempdir().unwrap();
		for index in 0..10_u64 {
			let path = directory.path().join(format!("{index}.png"));
			fs::write(&path, [0; 100]).unwrap();
			let at = SystemTime::UNIX_EPOCH + Duration::from_secs(index);
			fs::File::options()
				.write(true)
				.open(&path)
				.unwrap()
				.set_modified(at)
				.unwrap();
		}
		make_room(directory.path(), 1000);
		assert_eq!(size(directory.path()), 1000);
		make_room(directory.path(), 400);
		assert_eq!(size(directory.path()), 300);
		assert!(directory.path().join("9.png").exists());
	}

	#[test]
	fn places_are_found_on_the_map() {
		let (x, y) = Tile::position(0.0, 0.0, 1);
		assert!((x - 1.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
		let (x, y) = Tile::position(52.52, 13.405, 10);
		assert_eq!((x as u32, y as u32), (550, 335));
	}
}

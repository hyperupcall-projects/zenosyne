//! The Fitness Tracker's link to the phone: its position and other sensors,
//! permissions, files and the parts of a map that are drawn there.
//!
//! The Kotlin half is in `android/kotlin/dev/kofler/zenosyne/fitness`. Its
//! service feeds the recording in [`zenosyne_core::fitness::live`] by itself,
//! so nothing of a workout passes through here. On a computer there are no
//! sensors: workouts can be entered, brought in and looked at, not recorded.

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Value, json};
use zenosyne_core::config::Config;
use zenosyne_core::fitness::service::{self, Plan};
use zenosyne_core::fitness::{Store, export};

/// Whether this device can record a workout.
pub const RECORDS: bool = cfg!(target_os = "android");

/// The app's private files, where the service looks for its [`Plan`].
pub fn files() -> Option<PathBuf> {
	#[cfg(target_os = "android")]
	{
		// `prepare_android_storage` points HOME at `Context.getFilesDir()`.
		Some(PathBuf::from(std::env::var_os("HOME")?))
	}
	#[cfg(not(target_os = "android"))]
	Some(zenosyne_core::config::project_dirs()?.data_dir().to_owned())
}

/// Where a recording has its journal.
pub fn journal() -> Option<PathBuf> {
	files().map(|files| service::directory(&files))
}

fn call(request: Value) -> Result<Value, String> {
	#[cfg(target_os = "android")]
	{
		zenosyne_core::android::run(
			"dev.kofler.zenosyne.fitness.Fitness",
			&request,
			"Android fitness",
		)
		.map_err(|error| error.to_string())
	}
	#[cfg(not(target_os = "android"))]
	{
		let _ = request;
		Err("Only the Android app can do this.".into())
	}
}

/// Tells the phone something it need not answer.
fn tell(request: Value) {
	if let Err(error) = call(request)
		&& RECORDS
	{
		log::warn!("the phone's part of the Fitness Tracker failed: {error}");
	}
}

/// What the phone has, and what it lets the app use.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Status {
	pub location: bool,
	pub steps: bool,
	pub background: bool,
	pub bluetooth: bool,
	pub notifications: bool,
	pub gps_on: bool,
	pub bluetooth_on: bool,
	pub has_steps: bool,
	pub has_bluetooth: bool,
	/// Android does not end the app to save power.
	pub unrestricted: bool,
}

pub fn status() -> Status {
	call(json!({"op": "status"}))
		.ok()
		.and_then(|answer| serde_json::from_value(answer).ok())
		.unwrap_or_default()
}

/// Whether the phone has a step sensor. That never changes, and setup wants
/// to know on every page, so the phone is only asked once.
pub fn has_step_sensor() -> bool {
	static SENSOR: OnceLock<bool> = OnceLock::new();
	*SENSOR.get_or_init(|| status().has_steps)
}

// ---------------------------------------------------------------- recording

/// Starts the service, which looks for a position from now on.
pub fn record() -> Result<(), String> {
	call(json!({"op": "record"})).map(|_| ())
}

/// Goes on with a recording that was cut short.
pub fn recover() {
	tell(json!({"op": "recover"}));
}

/// The recording was changed by one of the page's buttons.
pub fn poke() {
	tell(json!({"op": "poke"}));
}

/// Lets the recording page be seen while the phone is locked, and the volume
/// buttons zoom its map.
pub fn screen(lock: bool, volume: bool) {
	if RECORDS {
		tell(json!({"op": "screen", "lock": lock, "volume": volume}));
	}
}

// ------------------------------------------------------------------ settings

/// Hands the service what it goes by, and starts or ends what it does all
/// day. Blocks. `first` is for the app's start, when nothing may have changed
/// and the service may still have to be started.
pub fn publish(config: &Config, first: bool) {
	let (Some(files), Some(database)) = (files(), zenosyne_core::task_db::path()) else {
		return;
	};
	let store = Store::at(database);
	let today = zenosyne_core::clock::now().date_naive();
	let plan = Plan {
		settings: config.fitness.clone(),
		device: config.fitness_device.clone(),
		units: config.appearance.units(),
		weight_kg: store.weight(today).unwrap_or_default(),
	};
	match plan.publish(&files) {
		Ok(changed) if (changed || first) && RECORDS => tell(json!({"op": "steps"})),
		Ok(_) => {}
		Err(error) => log::warn!("could not hand over the fitness settings: {error}"),
	}
}

/// Has the phone make the automatic copies from time to time, if there are
/// any to make, and makes those that are due now. Blocks on a computer.
pub fn export(store: &Store) {
	let wanted = store
		.export_targets()
		.is_ok_and(|targets| !targets.is_empty());
	if RECORDS {
		tell(json!({"op": "exports", "wanted": wanted}));
		if wanted {
			tell(json!({"op": "export_soon"}));
		}
	} else if wanted {
		export_due(store);
	}
}

/// Makes the automatic copies that are due. Blocks.
pub fn export_due(store: &Store) {
	let now = zenosyne_core::clock::utc_now();
	match export::anything_due(store, now) {
		Ok(false) => {}
		Ok(true) => {
			if let Err(error) = export::run(store, now, &write_to_folder) {
				log::warn!("the automatic copies of workouts failed: {error}");
			}
		}
		Err(error) => log::warn!("could not read where workouts are copied to: {error}"),
	}
}

fn write_to_folder(folder: &str, name: &str, mime: &str, bytes: &[u8]) -> Result<(), String> {
	if !RECORDS {
		return std::fs::write(PathBuf::from(folder).join(name), bytes)
			.map_err(|error| error.to_string());
	}
	let file = tempfile(bytes)?;
	let result = call(json!({
		"op": "write", "folder": folder, "name": name, "mime": mime, "path": file,
	}));
	let _ = std::fs::remove_file(&file);
	result.map(|_| ())
}

fn cache() -> Result<PathBuf, String> {
	zenosyne_core::config::project_dirs()
		.map(|dirs| dirs.cache_dir().to_owned())
		.ok_or_else(|| "There is nowhere to put the file.".into())
}

/// The bytes in a file for Kotlin to copy from.
fn tempfile(bytes: &[u8]) -> Result<PathBuf, String> {
	let directory = cache()?;
	std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
	let path = directory.join(format!("fitness-{}", zenosyne_core::fitness::new_id()));
	std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
	Ok(path)
}

// ------------------------------------------------------------------- asking

/// What came of asking the person something.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Answer {
	pub granted: bool,
	/// Android will not ask again; only its settings can change it.
	pub for_good: bool,
	pub cancelled: bool,
	pub files: Vec<Picked>,
	/// A folder that was chosen.
	pub uri: String,
	pub name: String,
	waiting: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Picked {
	pub name: String,
	pub path: PathBuf,
}

/// Opens one of the system's own screens and waits until it is closed.
async fn ask(mut request: Value) -> Result<Answer, String> {
	let token = zenosyne_core::fitness::new_id();
	request["op"] = "ask".into();
	request["token"] = token.clone().into();
	call(request)?;
	loop {
		tokio::time::sleep(std::time::Duration::from_millis(100)).await;
		let answer = call(json!({"op": "poll", "token": token}))?;
		let answer: Answer = serde_json::from_value(answer).map_err(|error| error.to_string())?;
		if !answer.waiting {
			return Ok(answer);
		}
	}
}

/// Asks for a permission: "location", "steps", "background" or "bluetooth".
/// Also opens a page of the system's settings: "gps", "battery",
/// "app_settings" or "turn_on_bluetooth".
pub async fn allow(what: &str) -> Result<Answer, String> {
	ask(json!({"what": what})).await
}

/// Lets the person choose files. Whoever reads them deletes them.
pub async fn open_files() -> Result<Vec<Picked>, String> {
	Ok(ask(json!({"what": "open"})).await?.files)
}

/// Lets the person choose a folder to keep: its address and its name.
pub async fn choose_folder() -> Result<Option<(String, String)>, String> {
	let answer = ask(json!({"what": "folder"})).await?;
	Ok((!answer.uri.is_empty()).then_some((answer.uri, answer.name)))
}

/// Puts a file where the person wants it. Returns whether they did.
pub async fn save_file(name: &str, mime: &str, bytes: Vec<u8>) -> Result<bool, String> {
	if !RECORDS {
		return save_on_computer(name, &bytes).map(|()| true);
	}
	let path = tempfile(&bytes)?;
	let answer = ask(json!({"what": "save", "name": name, "mime": mime, "path": path})).await;
	let _ = std::fs::remove_file(&path);
	Ok(!answer?.cancelled)
}

/// On a computer, files go to the folder for downloads.
fn save_on_computer(name: &str, bytes: &[u8]) -> Result<(), String> {
	let home = std::env::var_os("HOME").ok_or("There is nowhere to put the file.")?;
	let downloads = PathBuf::from(home).join("Downloads");
	std::fs::create_dir_all(&downloads).map_err(|error| error.to_string())?;
	std::fs::write(downloads.join(name), bytes).map_err(|error| error.to_string())
}

/// Hands a file to another app of the person's choice.
pub async fn share_file(name: &str, mime: &str, bytes: Vec<u8>) -> Result<(), String> {
	if !RECORDS {
		return save_on_computer(name, &bytes);
	}
	// `SharedFiles.kt` hands out what is in here. What was shared before has
	// been read by now.
	let directory = cache()?.join("fitness-share");
	let _ = std::fs::remove_dir_all(&directory);
	std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
	let path = directory.join(name.replace(['/', '\\'], "-"));
	std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
	ask(json!({"what": "share", "name": name, "mime": mime, "path": path})).await?;
	Ok(())
}

// -------------------------------------------------------------- heart sensor

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Scan {
	pub scanning: bool,
	pub failure: String,
	pub found: Vec<HeartSensor>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct HeartSensor {
	pub address: String,
	pub name: String,
}

pub fn scan() -> Result<(), String> {
	call(json!({"op": "scan"})).map(|_| ())
}

pub fn scanned() -> Scan {
	call(json!({"op": "scanned"}))
		.ok()
		.and_then(|answer| serde_json::from_value(answer).ok())
		.unwrap_or_default()
}

pub fn stop_scan() {
	tell(json!({"op": "stop_scan"}));
}

/// Uses this sensor from now on, or none.
pub fn pair(address: &str) {
	tell(json!({"op": "pair", "address": address}));
}

// -------------------------------------------------------------- offline maps

/// The names of the maps in the folder, which is read again.
pub fn maps(folder: &str) -> Result<Vec<String>, String> {
	let answer = call(json!({"op": "maps", "folder": folder}))?;
	serde_json::from_value(answer["maps"].clone()).map_err(|error| error.to_string())
}

/// A tile drawn from the maps in the folder, as a PNG, or `None` where they
/// have nothing.
pub fn offline_tile(folder: &str, z: u32, x: u32, y: u32) -> Result<Option<Vec<u8>>, String> {
	use base64::Engine as _;
	let answer = call(json!({"op": "tile", "folder": folder, "z": z, "x": x, "y": y}))?;
	answer["png"]
		.as_str()
		.map(|png| {
			base64::engine::general_purpose::STANDARD
				.decode(png)
				.map_err(|error| error.to_string())
		})
		.transpose()
}

// ------------------------------------------------------------------- service

/// `Engine.nativeAnswer`: what the service heard, and what it is to do. It
/// runs whether or not the app is open.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_zenosyne_fitness_Engine_nativeAnswer<'local>(
	mut env: jni::EnvUnowned<'local>,
	_engine: jni::objects::JObject<'local>,
	files: jni::objects::JString<'local>,
	request: jni::objects::JString<'local>,
) -> jni::objects::JString<'local> {
	env.with_env(|env| -> jni::errors::Result<_> {
		let files = PathBuf::from(files.try_to_string(env)?);
		let request = request.try_to_string(env)?;
		zenosyne_core::logging::init_android(&files, "android");
		let answer =
			service::answer(&files, &request).unwrap_or_else(|error| json!({"error": error}));
		env.new_string(answer.to_string())
	})
	.resolve::<jni::errors::LogErrorAndDefault>()
}

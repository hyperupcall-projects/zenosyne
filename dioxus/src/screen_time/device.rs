//! Screen time's link to the phone: the plan handed to the Android service,
//! what it measured and reports back, and the system pages it needs opened.
//!
//! Like reminders, the plan and the report go through files in the app's
//! private storage (`files/screen-time/`) and a broadcast to
//! `ScreenTimeReceiver`. The days it measured go into the database, by way of
//! [`store::hand_over`]. On a computer there is no service, so nothing is measured
//! or enforced there, but the rules, which are shared settings, can still be
//! edited.

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::PathBuf;

use chrono::NaiveDate;
use zenosyne_core::config::Config;
use zenosyne_core::screen_time::report::{Day, Report};
use zenosyne_core::screen_time::store;

/// The receiver's actions; see `screentime/ScreenTimeReceiver.kt`.
const SYNC: &str = "dev.kofler.zenosyne.screentime.SYNC";
const REPORT: &str = "dev.kofler.zenosyne.screentime.REPORT";
const FOCUS_START: &str = "dev.kofler.zenosyne.screentime.FOCUS_START";
const FOCUS_STOP: &str = "dev.kofler.zenosyne.screentime.FOCUS_STOP";
const RELEASE: &str = "dev.kofler.zenosyne.screentime.RELEASE";
const GRANT_SECURE: &str = "dev.kofler.zenosyne.screentime.GRANT_SECURE";
const ACCESS_ACTIVITY: &str = "dev.kofler.zenosyne.screentime.AccessActivity";

/// Whether this device measures and enforces screen time.
pub const SUPPORTED: bool = cfg!(target_os = "android");

/// `files/screen-time`, where the plan, report and icons are.
fn directory() -> Option<PathBuf> {
	#[cfg(target_os = "android")]
	{
		// `prepare_android_storage` points HOME at `Context.getFilesDir()`.
		Some(PathBuf::from(std::env::var_os("HOME")?).join("screen-time"))
	}
	#[cfg(not(target_os = "android"))]
	None
}

/// The plan as the service reads it.
pub fn plan_json(config: &Config) -> serde_json::Result<Vec<u8>> {
	serde_json::to_vec(&zenosyne_core::screen_time::plan::build(
		&config.screen_time,
		&config.calendar.timetables,
		config.appearance.time_format.is_24_hour(),
	))
}

/// Writes the plan and tells the service, when it changed (and always the
/// first time in a process, in case the service lost it).
pub fn publish(config: &Config) {
	#[cfg(target_os = "android")]
	{
		use std::sync::atomic::{AtomicBool, Ordering};
		use zenosyne_core::fsutil::{Kind, write_atomic};
		static SENT: AtomicBool = AtomicBool::new(false);
		static PUBLISH: std::sync::Mutex<()> = std::sync::Mutex::new(());
		let _publishing = PUBLISH.lock().unwrap_or_else(|error| error.into_inner());
		let Some(directory) = directory() else {
			return;
		};
		let _ = std::fs::create_dir_all(&directory);
		let path = directory.join("plan.json");
		let Ok(json) = plan_json(config) else {
			return;
		};
		let unchanged = std::fs::read(&path).is_ok_and(|current| current == json);
		if unchanged && SENT.load(Ordering::Relaxed) {
			return;
		}
		if !unchanged && write_atomic(&path, &json, Kind::Private).is_err() {
			log::warn!("could not write the screen time plan");
			return;
		}
		SENT.store(true, Ordering::Relaxed);
		crate::reminders::send(Some(SYNC), &[], None);
	}
	#[cfg(not(target_os = "android"))]
	let _ = config;
}

/// [`publish`] on a worker thread, after a change.
pub fn republish(config: &Config) {
	#[cfg(target_os = "android")]
	{
		let config = config.clone();
		std::thread::spawn(move || publish(&config));
	}
	#[cfg(not(target_os = "android"))]
	let _ = config;
}

/// Asks the service for a fresh report.
pub fn request_report() {
	#[cfg(target_os = "android")]
	crate::reminders::send(Some(REPORT), &[], None);
}

/// How many days before today a report has. Older ones are read when they are
/// asked for, see [`days`].
pub const DAYS: chrono::Days = chrono::Days::new(29);

/// Called by the service (`screentime/Report.kt`) with the days it measured,
/// whether or not the app is open. Returns whether they were kept.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_zenosyne_screentime_Report_nativeRecord<'local>(
	mut env: jni::EnvUnowned<'local>,
	_report: jni::objects::JObject<'local>,
	files_dir: jni::objects::JString<'local>,
	delivery: jni::objects::JString<'local>,
) -> jni::sys::jboolean {
	env.with_env(|env| -> jni::errors::Result<jni::sys::jboolean> {
		let files_dir = PathBuf::from(files_dir.try_to_string(env)?);
		let delivery = delivery.try_to_string(env)?;
		zenosyne_core::logging::init_android(&files_dir, "android");
		Ok(store::hand_over(&files_dir, &delivery)
			.inspect_err(|error| log::warn!("could not keep the screen time measured: {error}"))
			.unwrap_or_default())
	})
	.resolve::<jni::errors::LogErrorAndDefault>()
}

/// The last report, if there is one, with this phone's days from the
/// database, where the service put them.
pub fn read_report() -> Option<Report> {
	let path = directory()?.join("report.json");
	let mut report: Report = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
	let today = zenosyne_core::clock::now().date_naive();
	let database = zenosyne_core::task_db::path()?;
	report.days = store::days(&database, &report.device_id, today - DAYS, today)
		.inspect_err(|error| log::warn!("could not read the screen time measured: {error}"))
		.unwrap_or_default();
	Some(report)
}

/// What this phone measured on some days, from the database.
pub fn days(report_device: &str, from: NaiveDate, to: NaiveDate) -> Result<Vec<Day>, String> {
	let database = zenosyne_core::task_db::path().ok_or("There is no database")?;
	store::days(&database, report_device, from, to).map_err(|error| error.to_string())
}

/// When the report was last written, to notice a new one cheaply.
pub fn report_modified() -> Option<std::time::SystemTime> {
	std::fs::metadata(directory()?.join("report.json"))
		.and_then(|meta| meta.modified())
		.ok()
}

pub fn start_focus(minutes: u16) {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		Some(FOCUS_START),
		&[("minutes", &minutes.to_string())],
		None,
	);
	#[cfg(not(target_os = "android"))]
	let _ = minutes;
}

pub fn stop_focus() {
	#[cfg(target_os = "android")]
	crate::reminders::send(Some(FOCUS_STOP), &[], None);
}

/// Lets every app this app paused open again.
pub fn release_paused() {
	#[cfg(target_os = "android")]
	crate::reminders::send(Some(RELEASE), &[], None);
}

/// Grants grayscale's permission through Shizuku.
pub fn grant_secure_settings() {
	#[cfg(target_os = "android")]
	crate::reminders::send(Some(GRANT_SECURE), &[], None);
}

/// What the service needs, and the system page granting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
	Accessibility,
	Usage,
	Notifications,
	Listener,
	Dnd,
	Shizuku,
	Alarms,
}

impl Access {
	fn id(self) -> &'static str {
		match self {
			Self::Accessibility => "accessibility",
			Self::Usage => "usage",
			Self::Notifications => "notifications",
			Self::Listener => "listener",
			Self::Dnd => "dnd",
			Self::Shizuku => "shizuku",
			Self::Alarms => "alarms",
		}
	}
}

/// Opens the system page that grants `access`.
pub fn open_access(access: Access) {
	#[cfg(target_os = "android")]
	crate::reminders::send(None, &[("open", access.id())], Some(ACCESS_ACTIVITY));
	#[cfg(not(target_os = "android"))]
	let _ = access.id();
}

/// An app's icon as a data URI, read once per change of its file.
pub fn icon(package: &str) -> Option<String> {
	use base64::Engine;
	use std::collections::HashMap;
	use std::sync::{LazyLock, Mutex};
	static ICONS: LazyLock<Mutex<HashMap<String, (std::time::SystemTime, String)>>> =
		LazyLock::new(Default::default);
	// Package names are letters, digits, dots and underscores.
	if package.is_empty()
		|| !package
			.chars()
			.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
	{
		return None;
	}
	let path = directory()?.join("icons").join(format!("{package}.png"));
	let modified = std::fs::metadata(&path)
		.and_then(|meta| meta.modified())
		.ok()?;
	let mut icons = ICONS.lock().unwrap_or_else(|error| error.into_inner());
	if let Some((when, uri)) = icons.get(package)
		&& *when == modified
	{
		return Some(uri.clone());
	}
	let bytes = std::fs::read(&path).ok()?;
	let uri = format!(
		"data:image/png;base64,{}",
		base64::engine::general_purpose::STANDARD.encode(bytes)
	);
	icons.insert(package.to_owned(), (modified, uri.clone()));
	Some(uri)
}

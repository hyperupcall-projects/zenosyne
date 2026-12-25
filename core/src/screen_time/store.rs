//! What phones measured, in the database, so that it is kept for good and
//! shared with the other devices.
//!
//! A day is some rows of `screen_time_usage`: one for the day itself, and one
//! for each app, website, short-video viewer and group in it. Each belongs to
//! the device that measured it, which is the only one to write it, so nothing
//! ever has to be merged. A day is written over and over while it lasts, and
//! only what changed is written.
//!
//! The Android service hands its days over in a [`Delivery`]. It does not open
//! the database itself: two copies of SQLite in one process do not see each
//! other's locks, which can damage the file.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::report::{AppDay, Day, FocusDay, GroupDay, Videos};
use crate::settings::schema::{SCREEN_TIME_APPS, SCREEN_TIME_USAGE};
use crate::task_db::Database;

type Result<T> = std::result::Result<T, String>;

/// The kinds of rows a day has.
const DAY: &str = "day";
const APP: &str = "app";
const SITE: &str = "site";
const VIDEO: &str = "video";
const GROUP: &str = "group";
const BLOCKED: &str = "blocked";
const FOCUS: &str = "focus";

/// What the Android service hands over.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Delivery {
	/// Names the phone among the devices sharing the database.
	pub device: String,
	/// The phone's own date, which is the day still going on.
	pub today: NaiveDate,
	pub days: Vec<Day>,
	/// The names of the apps in them.
	pub labels: BTreeMap<String, String>,
}

/// A day as one device measured it.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
	pub device: String,
	pub day: Day,
	/// Whether it was measured to its end. If not, the numbers are only what
	/// they were when the phone last said.
	pub whole: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Row {
	device: String,
	date: NaiveDate,
	kind: String,
	subject: String,
	#[serde(default)]
	ms: u64,
	#[serde(default)]
	count: u32,
	#[serde(default)]
	detail: String,
}

/// What a day has besides its numbers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct DayDetail {
	hours: Vec<u64>,
	#[serde(skip_serializing_if = "is_zero")]
	nudges: u32,
	#[serde(skip_serializing_if = "is_zero")]
	breaks: u32,
	#[serde(skip_serializing_if = "is_zero")]
	urges: u32,
	#[serde(skip_serializing_if = "is_zero")]
	held: u32,
	counted: bool,
	whole: bool,
}

#[allow(
	clippy::trivially_copy_pass_by_ref,
	reason = "serde passes a reference"
)]
fn is_zero(count: &u32) -> bool {
	*count == 0
}

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

fn detail(value: impl Serialize) -> String {
	serde_json::to_string(&value).unwrap_or_default()
}

fn rows(device: &str, day: &Day, whole: bool) -> Vec<Row> {
	let row = |kind: &str, subject: &str, ms, count, detail| Row {
		device: device.into(),
		date: day.date,
		kind: kind.into(),
		subject: subject.into(),
		ms,
		count,
		detail,
	};
	let mut rows = vec![row(
		DAY,
		"",
		day.screen_ms(),
		day.unlocks,
		detail(DayDetail {
			hours: day.hours.clone(),
			nudges: day.nudges,
			breaks: day.breaks,
			urges: day.urges,
			held: day.held,
			counted: day.counted,
			whole,
		}),
	)];
	rows.extend(day.apps.iter().map(|(package, app)| {
		let hours = if app.hours.iter().any(|ms| *ms > 0) {
			detail(json!({"hours": app.hours}))
		} else {
			String::new()
		};
		row(APP, package, app.ms, app.opens, hours)
	}));
	rows.extend(
		day.sites
			.iter()
			.map(|(host, ms)| row(SITE, host, *ms, 0, String::new())),
	);
	rows.extend(
		day.videos
			.iter()
			.map(|(package, videos)| row(VIDEO, package, videos.ms, videos.count, String::new())),
	);
	rows.extend(day.groups.iter().map(|(id, group)| {
		let extensions = match group.extensions {
			0 => String::new(),
			extensions => detail(json!({"extensions": extensions})),
		};
		row(GROUP, id, group.ms, group.opens, extensions)
	}));
	rows.extend(
		day.blocked
			.iter()
			.map(|(what, count)| row(BLOCKED, what, 0, *count, String::new())),
	);
	let focus = &day.focus;
	rows.push(row(
		FOCUS,
		"",
		focus.ms,
		focus.completed,
		if focus.sessions + focus.blocked == 0 {
			String::new()
		} else {
			detail(json!({"sessions": focus.sessions, "blocked": focus.blocked}))
		},
	));
	rows.retain(|row| row.kind == DAY || row.ms > 0 || row.count > 0 || !row.detail.is_empty());
	rows
}

/// Puts a row back into the day it is of.
fn add(measured: &mut Measured, row: Row) {
	let detail: serde_json::Value = serde_json::from_str(&row.detail).unwrap_or_default();
	let number = |name: &str| detail[name].as_u64().unwrap_or(0) as u32;
	let day = &mut measured.day;
	match row.kind.as_str() {
		DAY => {
			let detail: DayDetail = serde_json::from_value(detail).unwrap_or_default();
			day.unlocks = row.count;
			day.hours = detail.hours;
			day.nudges = detail.nudges;
			day.breaks = detail.breaks;
			day.urges = detail.urges;
			day.held = detail.held;
			day.counted = detail.counted;
			measured.whole = detail.whole;
		}
		APP => {
			let hours = serde_json::from_value(detail["hours"].clone()).unwrap_or_default();
			let app = AppDay {
				ms: row.ms,
				opens: row.count,
				hours,
			};
			day.apps.insert(row.subject, app);
		}
		SITE => {
			day.sites.insert(row.subject, row.ms);
		}
		VIDEO => {
			let videos = Videos {
				count: row.count,
				ms: row.ms,
			};
			day.videos.insert(row.subject, videos);
		}
		GROUP => {
			let group = GroupDay {
				ms: row.ms,
				opens: row.count,
				extensions: number("extensions"),
			};
			day.groups.insert(row.subject, group);
		}
		BLOCKED => {
			day.blocked.insert(row.subject, row.count);
		}
		FOCUS => {
			day.focus = FocusDay {
				sessions: number("sessions"),
				completed: row.count,
				ms: row.ms,
				blocked: number("blocked"),
			};
		}
		// Something a newer build measures.
		_ => {}
	}
}

/// Keeps a [`Delivery`], as JSON, from Android's service, which can run while
/// the app does not. `files` is the app's private files directory. `false` if
/// the app has yet to set its database up, or to upgrade it: it does so with
/// more at hand than a service has, so the service is to try again later.
pub fn hand_over(files: &Path, delivery: &str) -> Result<bool> {
	// As `config::project_dirs` has it on Android.
	let path = files.join("data/zenosyne/zenosyne.sqlite3");
	if !crate::task_db::is_current(&path) {
		return Ok(false);
	}
	record(&path, &serde_json::from_str(delivery).map_err(text)?)?;
	Ok(true)
}

/// Keeps what a phone handed over.
pub fn record(path: &Path, delivery: &Delivery) -> Result<()> {
	if delivery.device.is_empty() {
		return Err("the phone did not say which one it is".into());
	}
	let mut database = Database::open(path)?;
	let tx = database
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(text)?;
	for day in &delivery.days {
		if day.date > delivery.today {
			continue;
		}
		record_day(&tx, &delivery.device, day, day.date < delivery.today)?;
	}
	for (package, label) in &delivery.labels {
		// Phones in two languages would otherwise keep renaming it.
		tx.execute(
			"INSERT INTO screen_time_apps (package,label) VALUES (?1,?2) ON CONFLICT(package) DO UPDATE SET label=excluded.label WHERE label=''",
			params![package, label.trim()],
		)
		.map_err(text)?;
	}
	tx.commit().map_err(text)
}

fn record_day(db: &Connection, device: &str, day: &Day, whole: bool) -> Result<()> {
	let old: BTreeMap<(String, String), Row> = SCREEN_TIME_USAGE
		.parsed::<Row>(
			db,
			"WHERE device=?1 AND date=?2",
			params![device, day.date.to_string()],
		)?
		.into_iter()
		.map(|row| ((row.kind.clone(), row.subject.clone()), row))
		.collect();
	let finished = old
		.get(&(DAY.to_owned(), String::new()))
		.and_then(|row| serde_json::from_str::<DayDetail>(&row.detail).ok())
		.is_some_and(|detail| detail.whole);
	let mut gone = old.clone();
	for mut row in rows(device, day, whole) {
		let key = (row.kind.clone(), row.subject.clone());
		gone.remove(&key);
		if let Some(before) = old.get(&key) {
			// Android forgets a day piece by piece after a week or so, so once
			// one is finished it can only be read as less than it was. The
			// hours of each app are the first to go.
			if finished && before.ms >= row.ms && before.count >= row.count {
				continue;
			}
			if row.detail.is_empty() {
				row.detail.clone_from(&before.detail);
			}
			if *before == row {
				continue;
			}
		}
		SCREEN_TIME_USAGE.put(db, &row)?;
	}
	if finished {
		return Ok(());
	}
	for (kind, subject) in gone.into_keys() {
		SCREEN_TIME_USAGE
			.delete(
				db,
				&[
					json!(device),
					json!(day.date.to_string()),
					json!(kind),
					json!(subject),
				],
			)
			.map_err(text)?;
	}
	Ok(())
}

/// The days `device` measured from `from` to `to`, oldest first.
pub fn days(path: &Path, device: &str, from: NaiveDate, to: NaiveDate) -> Result<Vec<Day>> {
	let mut database = Database::open(path)?;
	let rows = SCREEN_TIME_USAGE.parsed(
		database.connection(),
		"WHERE device=?1 AND date>=?2 AND date<=?3",
		params![device, from.to_string(), to.to_string()],
	)?;
	Ok(assembled(rows)
		.into_iter()
		.map(|measured| measured.day)
		.collect())
}

/// Every device's days from `from` on, oldest first.
pub(crate) fn measured(db: &Connection, from: NaiveDate) -> Result<Vec<Measured>> {
	Ok(assembled(SCREEN_TIME_USAGE.parsed(
		db,
		"WHERE date>=?1",
		[from.to_string()],
	)?))
}

fn assembled(rows: Vec<Row>) -> Vec<Measured> {
	let mut days: BTreeMap<(NaiveDate, String), Measured> = BTreeMap::new();
	for row in rows {
		let measured = days
			.entry((row.date, row.device.clone()))
			.or_insert_with(|| Measured {
				device: row.device.clone(),
				day: Day {
					date: row.date,
					..Day::default()
				},
				whole: false,
			});
		add(measured, row);
	}
	days.into_values().collect()
}

/// The apps and websites that were ever used, with the apps' names, the most
/// used first.
pub(crate) fn used(db: &Connection) -> Result<Vec<(String, String, String)>> {
	db.prepare(
		"SELECT u.kind, u.subject, coalesce(a.label,'') FROM screen_time_usage u
		 LEFT JOIN screen_time_apps a ON u.kind='app' AND a.package=u.subject
		 WHERE u.kind IN ('app','site') GROUP BY u.kind, u.subject
		 ORDER BY sum(CAST(u.ms AS INTEGER)) DESC, u.subject",
	)
	.and_then(|mut query| {
		query
			.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
			.collect()
	})
	.map_err(text)
}

/// The name an app was given, if any device said.
pub(crate) fn label(db: &Connection, package: &str) -> Result<Option<String>> {
	Ok(SCREEN_TIME_APPS
		.parsed::<BTreeMap<String, String>>(db, "WHERE package=?1", [package])?
		.pop()
		.and_then(|mut row| row.remove("label"))
		.filter(|label| !label.is_empty()))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn path() -> (tempfile::TempDir, std::path::PathBuf) {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("tasks.db");
		(directory, path)
	}
	fn date(day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2030, 5, day).unwrap()
	}
	fn day(number: u32, apps: &[(&str, u64)]) -> Day {
		Day {
			date: date(number),
			apps: apps
				.iter()
				.map(|(package, minutes)| {
					let app = AppDay {
						ms: minutes * 60_000,
						opens: 3,
						hours: vec![0, minutes * 60_000],
					};
					((*package).to_owned(), app)
				})
				.collect(),
			hours: vec![0; 24],
			unlocks: 40,
			..Day::default()
		}
	}
	fn deliver(path: &Path, today: u32, days: Vec<Day>) {
		let delivery = Delivery {
			device: "pixel".into(),
			today: date(today),
			days,
			labels: [("com.video".to_owned(), "Video".to_owned())].into(),
		};
		record(path, &delivery).unwrap();
	}
	fn read(path: &Path) -> Vec<Day> {
		days(path, "pixel", date(1), date(31)).unwrap()
	}

	#[test]
	fn a_day_comes_back_as_it_was_measured() {
		let (_directory, path) = path();
		let mut whole = day(1, &[("com.video", 30), ("com.mail", 5)]);
		whole.counted = true;
		whole.sites.insert("example.com".into(), 90_000);
		whole.videos.insert(
			"com.video".into(),
			Videos {
				count: 12,
				ms: 60_000,
			},
		);
		whole.groups.insert(
			"7".into(),
			GroupDay {
				ms: 1_800_000,
				opens: 3,
				extensions: 1,
			},
		);
		whole.blocked.insert("com.video".into(), 2);
		whole.focus = FocusDay {
			sessions: 2,
			completed: 1,
			ms: 1_500_000,
			blocked: 4,
		};
		whole.nudges = 1;
		deliver(&path, 1, vec![whole.clone()]);
		assert_eq!(read(&path), [whole]);
		assert!(days(&path, "other", date(1), date(31)).unwrap().is_empty());
	}

	#[test]
	fn a_running_day_is_replaced_and_a_finished_one_never_shrinks() {
		let (_directory, path) = path();
		deliver(
			&path,
			1,
			vec![day(1, &[("com.video", 30), ("com.gone", 1)])],
		);
		deliver(&path, 1, vec![day(1, &[("com.video", 31)])]);
		assert_eq!(read(&path)[0].apps.len(), 1);
		let whole = |path: &Path| {
			let mut database = Database::open(path).unwrap();
			measured(database.connection(), date(1)).unwrap()[0].whole
		};
		assert!(!whole(&path), "it was still going on");
		deliver(
			&path,
			2,
			vec![day(1, &[("com.video", 45), ("com.mail", 5)])],
		);
		assert!(whole(&path));
		// Android has forgotten most of it since.
		let mut less = day(1, &[("com.video", 10)]);
		less.apps.get_mut("com.video").unwrap().hours.clear();
		deliver(&path, 9, vec![less]);
		assert_eq!(read(&path), [day(1, &[("com.video", 45), ("com.mail", 5)])]);
	}

	#[test]
	fn an_unchanged_day_writes_nothing() {
		let (_directory, path) = path();
		let today = || vec![day(1, &[("com.video", 30)])];
		deliver(&path, 1, today());
		let counter = || crate::local_changes::read(&path).unwrap().metrics;
		let before = counter();
		assert!(before > 0);
		deliver(&path, 1, today());
		assert_eq!(counter(), before);
	}

	#[test]
	fn an_apps_name_is_kept_from_the_first_phone_that_gave_it() {
		let (_directory, path) = path();
		deliver(
			&path,
			1,
			vec![day(1, &[("com.video", 30), ("com.mail", 60)])],
		);
		let delivery = Delivery {
			device: "tablet".into(),
			today: date(1),
			days: Vec::new(),
			labels: [("com.video".to_owned(), "Vidéo".to_owned())].into(),
		};
		record(&path, &delivery).unwrap();
		let mut database = Database::open(&path).unwrap();
		let db = database.connection();
		assert_eq!(label(db, "com.video").unwrap().as_deref(), Some("Video"));
		assert_eq!(label(db, "com.mail").unwrap(), None);
		let used: Vec<_> = used(db).unwrap().into_iter().map(|app| app.1).collect();
		assert_eq!(used, ["com.mail", "com.video"]);
	}

	#[test]
	fn the_service_waits_until_the_app_has_set_its_database_up() {
		let files = tempfile::tempdir().unwrap();
		let path = files.path().join("data/zenosyne/zenosyne.sqlite3");
		let delivery = r#"{"device":"a1","today":"2030-05-01","days":[{"date":"2030-05-01"}]}"#;
		assert_eq!(hand_over(files.path(), delivery), Ok(false));
		assert!(!path.exists(), "it does not make one either");
		drop(Database::open(&path).unwrap());
		assert_eq!(hand_over(files.path(), delivery), Ok(true));
		assert_eq!(days(&path, "a1", date(1), date(1)).unwrap().len(), 1);
		rusqlite::Connection::open(&path)
			.unwrap()
			.execute_batch("PRAGMA user_version=25;")
			.unwrap();
		assert_eq!(hand_over(files.path(), delivery), Ok(false));
		assert!(hand_over(files.path(), "{").is_ok_and(|stored| !stored));
	}

	#[test]
	fn a_delivery_reads_as_the_phone_writes_it() {
		let delivery: Delivery = serde_json::from_str(
			r#"{"device":"a1","today":"2030-05-02","labels":{"com.video":"Video"},
				"days":[{"date":"2030-05-01","apps":{"com.video":{"ms":5000,"opens":1}},
				"hours":[],"unlocks":3,"counted":true,"sites":{},"focus":{"sessions":1}}]}"#,
		)
		.unwrap();
		assert_eq!(delivery.today, date(2));
		assert!(delivery.days[0].counted);
		assert_eq!(delivery.days[0].screen_ms(), 5000);
	}
}

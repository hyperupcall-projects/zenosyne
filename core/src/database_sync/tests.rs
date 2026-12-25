use super::cells::{BASELINE, Cell, Key, SEED, Seen, UNSENT};
use super::legacy::journal::Edit;
use super::store::*;
use super::*;
use crate::config::Config;
use crate::settings::{load, update};
use crate::task_db::{Database, read_document, write_document, write_document_json};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The server, in memory: what [`remote`] keeps in its two tables.
#[derive(Clone, Default)]
pub(crate) struct Server {
	devices: Devices,
	changes: BTreeMap<(String, Key), (Cell, i64)>,
	/// What a server in the old formats holds, as [`legacy::cells`] reads it.
	pub legacy: Vec<(Key, Cell)>,
}

const URL: &str = "https://server.example";

impl Server {
	/// One [`cycle`] of the device whose database is at `path`.
	pub(crate) fn exchange(&mut self, path: &Path) -> Received {
		self.exchange_at(path, URL, true)
	}

	/// The same, where `answered` is whether the device hears that what it
	/// sent has arrived.
	fn exchange_at(&mut self, path: &Path, url: &str, answered: bool) -> Received {
		let plan = plan(path, url, &self.devices).unwrap();
		let received = receive(path, url, &plan, self.fetch(&plan)).unwrap();
		let outgoing = outgoing(path).unwrap();
		if plan.join || !outgoing.is_empty() {
			self.publish(&outgoing);
			if answered {
				sent(path, &outgoing).unwrap();
			}
		}
		received
	}

	fn fetch(&self, plan: &Plan) -> Incoming {
		let published = plan
			.after
			.iter()
			.flat_map(|(device, after)| {
				self.changes
					.iter()
					.filter(move |((d, _), (_, seq))| d == device && seq > after)
					.map(|((device, key), (cell, seq))| Published {
						device: device.clone(),
						seq: *seq,
						key: key.clone(),
						cell: cell.clone(),
					})
			})
			.collect();
		Incoming {
			server: self.devices.clone(),
			published,
			legacy: if plan.join && self.devices.is_empty() {
				self.legacy.clone()
			} else {
				Vec::new()
			},
		}
	}

	fn publish(&mut self, outgoing: &Outgoing) {
		for key in &outgoing.retired {
			self.changes.remove(&(outgoing.device.clone(), key.clone()));
		}
		for (key, cell, seq) in &outgoing.cells {
			self.changes
				.insert((outgoing.device.clone(), key.clone()), (cell.clone(), *seq));
		}
		self.devices.insert(outgoing.device.clone(), outgoing.seq);
	}

	/// Exchanges until every device has everything.
	pub(crate) fn settle(&mut self, paths: &[&Path]) {
		for _ in 0..3 {
			for path in paths {
				self.exchange(path);
			}
		}
		for path in paths {
			assert_eq!(self.exchange(path), Received::default(), "it settles");
			assert!(outgoing(path).unwrap().is_empty());
		}
	}
}

pub(crate) fn database() -> (tempfile::TempDir, PathBuf) {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("test.sqlite3");
	Database::open(&path).unwrap();
	(directory, path)
}

/// The rows that would be sent now, as "table key".
pub(crate) fn pending(path: &Path) -> Vec<String> {
	capture_local(path).unwrap();
	outgoing(path)
		.unwrap()
		.rows()
		.into_iter()
		.map(|(table, key)| format!("{table} {key}"))
		.collect()
}

/// Takes everything pending as having reached the server.
pub(crate) fn acknowledge(path: &Path) {
	capture_local(path).unwrap();
	sent(path, &outgoing(path).unwrap()).unwrap();
}

/// When a row was last changed, by the highest `hlc` of its fields.
pub(crate) fn changed_at(path: &Path, table: &str, key: &str) -> Option<i64> {
	open(path)
		.unwrap()
		.query_row(
			"SELECT max(hlc) FROM zenosyne_sync_cells WHERE table_name=?1 AND row_key=?2",
			[table, key],
			|row| row.get(0),
		)
		.unwrap()
}

/// Turns a database into one from before schema 24 that has not been upgraded:
/// without this format's tables, and with the empty bookkeeping of the old.
pub(crate) fn as_old_format(db: &Connection) {
	let triggers: Vec<String> = db
		.prepare(
			"SELECT name FROM sqlite_master WHERE type='trigger' AND name GLOB 'zenosyne_sync_*'",
		)
		.unwrap()
		.query_map([], |row| row.get(0))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	for trigger in triggers {
		db.execute_batch(&format!("DROP TRIGGER {trigger}"))
			.unwrap();
	}
	for table in ["state", "cells", "dirty", "peers", "retired", "texts"] {
		db.execute_batch(&format!("DROP TABLE zenosyne_sync_{table}"))
			.unwrap();
	}
	db.execute_batch(
		"DROP VIEW zenosyne_sync_edits;
		 CREATE TABLE zenosyne_sync_control(singleton INTEGER PRIMARY KEY CHECK(singleton=1), projecting INTEGER NOT NULL DEFAULT 0, generation INTEGER NOT NULL DEFAULT 0);
		 INSERT INTO zenosyne_sync_control VALUES(1,0,0);
		 CREATE TABLE zenosyne_sync_edits(id TEXT PRIMARY KEY, document TEXT NOT NULL, before_json TEXT, after_json TEXT, clock INTEGER NOT NULL, uploaded INTEGER NOT NULL DEFAULT 0);
		 CREATE TABLE zenosyne_sync_snapshots(id TEXT PRIMARY KEY, document TEXT NOT NULL, after_json TEXT, clock INTEGER NOT NULL, folds TEXT NOT NULL, uploaded INTEGER NOT NULL DEFAULT 0, seen_at INTEGER NOT NULL);
		 CREATE TABLE zenosyne_sync_folded(id TEXT PRIMARY KEY, remote_deleted INTEGER NOT NULL DEFAULT 0, folded_at INTEGER NOT NULL);
		 CREATE TABLE zenosyne_relational_control(id INTEGER PRIMARY KEY CHECK(id=1),projecting INTEGER NOT NULL DEFAULT 0);
		 INSERT INTO zenosyne_relational_control VALUES(1,0);
		 CREATE TABLE zenosyne_relational_state(table_name TEXT NOT NULL,row_key TEXT NOT NULL,revision TEXT NOT NULL,deleted INTEGER NOT NULL,dirty INTEGER NOT NULL,PRIMARY KEY(table_name,row_key));
		 CREATE TABLE zenosyne_relational_ignored(id TEXT PRIMARY KEY);
		 CREATE TABLE zenosyne_relational_servers(url TEXT PRIMARY KEY);
		 PRAGMA user_version=23;",
	)
	.unwrap();
}

fn config(path: &Path) -> Config {
	load::<Config>(path, |_| {}).unwrap().value
}

pub(super) fn notepad(path: &Path) -> String {
	read_document::<Value>(path, "shared.notepad")
		.unwrap()
		.map_or_else(String::new, |value| {
			value["text"].as_str().unwrap().to_owned()
		})
}

pub(super) fn write_notepad(path: &Path, text: &str) {
	// Read first, as the editor does, so this replaces what it showed.
	notepad(path);
	write_document(path, "shared.notepad", &json!({"text": text})).unwrap();
}

// ------------------------------------------------------------- the worker

#[test]
fn only_offline_or_waiting_counts_as_retrying() {
	assert!(waiting_status(
		"Database sync offline; edits saved locally: connection refused"
	));
	assert!(waiting_status(
		"Database sync waiting; local data saved: connection refused"
	));
	assert!(!waiting_status("Database sync connecting…"));
	assert!(!waiting_status("Database sync starting…"));
	assert!(!waiting_status("Database synced"));
}

#[test]
fn waiting_for_sync_ends_only_with_a_new_cycle_on_the_same_server() {
	let after = synced_cycles();
	note_synced("https://old.example");
	let error = wait_for_sync("https://new.example", after, Duration::from_millis(50));
	assert!(error.unwrap_err().starts_with("Still not synced"));
	let waiter = std::thread::spawn(move || {
		wait_for_sync(" https://new.example ", after, Duration::from_secs(10))
	});
	std::thread::sleep(Duration::from_millis(50));
	note_synced("https://new.example");
	assert_eq!(waiter.join().unwrap(), Ok(()));
}

#[test]
fn testing_a_connection_fails_cleanly_and_leaves_no_scratch_replica() {
	assert!(test_connection("  ").is_err());
	assert!(test_connection("ftp://example.com").is_err());
	// Nothing listens on port 1, so this is refused at once.
	let error = test_connection("http://127.0.0.1:1").unwrap_err();
	assert!(error.starts_with("Could not connect"), "{error}");
	let parent = crate::task_db::path().unwrap();
	let leftovers = fs::read_dir(parent.parent().unwrap())
		.map(|entries| {
			entries
				.flatten()
				.filter(|entry| {
					entry
						.file_name()
						.to_string_lossy()
						.starts_with("turso-test-")
				})
				.count()
		})
		.unwrap_or(0);
	assert_eq!(leftovers, 0);
}

#[test]
fn the_log_says_how_many_rows_of_what() {
	let rows = |rows: &[(&str, &str)]| {
		rows.iter()
			.map(|(table, key)| ((*table).to_owned(), (*key).to_owned()))
			.collect()
	};
	assert_eq!(describe(&rows(&[("notes", "[\"n\"]")])), "1 note edit");
	assert_eq!(
		describe(&rows(&[
			("documents", "[\"alarms\"]"),
			("habit_days", "[\"h\",\"d\"]"),
			("habits", "[\"h\"]"),
			("settings", "[\"s\"]"),
		])),
		"4 alarm, habit and setting edits"
	);
}

// ---------------------------------------------------------------- merging

#[test]
fn settings_merge_field_by_field_and_deletions_win() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let id = update(&desktop, |config: &mut Config| {
		config.calendar.weekly_day_width = 200;
		crate::places::add_place(
			&mut config.travel.places,
			"Library",
			"1 Main St",
			"m-1",
			1.5,
			2.5,
		)
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(config(&phone).calendar.weekly_day_width, 200);
	assert_eq!(config(&phone).travel.places[0].id, id);

	// Offline, the desktop renames the place while the phone stars it.
	update(&desktop, |config: &mut Config| {
		config.travel.places[0].name = "Campus".into()
	})
	.unwrap();
	update(&phone, |config: &mut Config| {
		config.travel.places[0].favorite = true;
		config.reminders.enabled = true;
		config.notes.directory = "content://phone/notes".into();
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		let config = config(path);
		assert_eq!(config.travel.places[0].name, "Campus");
		assert!(config.travel.places[0].favorite);
		assert!(config.reminders.enabled);
	}
	assert!(
		config(&desktop).notes.directory.is_empty(),
		"device settings stay put"
	);

	// A deletion wins over an edit to the same row made meanwhile, and a
	// setting put back to its default, which deletes it, can be set again.
	update(&desktop, |config: &mut Config| {
		config.travel.places.clear();
		config.calendar.weekly_day_width = Config::default().calendar.weekly_day_width;
	})
	.unwrap();
	update(&phone, |config: &mut Config| {
		config.travel.places[0].address = "2 Main St".into()
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		assert!(config(path).travel.places.is_empty());
		assert_eq!(config(path).calendar.weekly_day_width, 150);
	}
	update(&phone, |config: &mut Config| {
		config.calendar.weekly_day_width = 175
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(config(&desktop).calendar.weekly_day_width, 175);
}

#[test]
fn an_edit_made_long_ago_offline_does_not_undo_a_newer_one() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let set = |path: &Path, width| {
		update(path, |config: &mut Config| {
			config.calendar.weekly_day_width = width
		})
		.unwrap();
	};
	set(&desktop, 200);
	server.settle(&[&desktop, &phone]);
	set(&phone, 210);
	capture_local(&phone).unwrap();
	std::thread::sleep(Duration::from_millis(5));
	set(&desktop, 220);
	server.exchange(&desktop);
	// The phone comes back last. Its edit is the older one all the same.
	server.settle(&[&phone, &desktop]);
	for path in [&desktop, &phone] {
		assert_eq!(config(path).calendar.weekly_day_width, 220);
	}
}

#[test]
fn alarms_merge_offline_additions_edits_and_deletions_between_devices() {
	use crate::alarms::{self, Alarm, AlarmProfile, Library};
	let (_a, first) = database();
	let (_b, second) = database();
	let at = crate::clock::now() + chrono::Duration::hours(1);
	let make = |label: &str| Alarm {
		id: alarms::new_id(),
		at,
		label: label.into(),
		profile: AlarmProfile::default(),
	};
	let (a, b) = (make("Desktop"), make("Phone"));
	for (path, alarm) in [(&first, &a), (&second, &b)] {
		let library = Library {
			alarms: vec![alarm.clone()],
		};
		alarms::write(path, &library).unwrap();
	}
	let mut server = Server::default();
	server.settle(&[&first, &second]);
	assert_eq!(alarms::read(&first).unwrap().alarms.len(), 2);
	let mut desktop = alarms::read(&first).unwrap();
	desktop.alarms.retain(|item| item.id != a.id);
	let mut phone = alarms::read(&second).unwrap();
	for item in &mut phone.alarms {
		item.label = format!("{} edited", item.label);
	}
	alarms::write(&first, &desktop).unwrap();
	alarms::write(&second, &phone).unwrap();
	server.settle(&[&first, &second]);
	for path in [&first, &second] {
		let result = alarms::read(path).unwrap();
		assert_eq!(result.alarms.len(), 1);
		assert_eq!(result.alarms[0].id, b.id);
		assert_eq!(result.alarms[0].label, "Phone edited");
	}
}

#[test]
fn sleep_alarms_sync_to_the_phone_and_merge_edits_and_deletions() {
	use crate::reminders::Sound;
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let id = update(&desktop, |config: &mut Config| config.sleep_alarms.add()).unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(config(&phone).sleep_alarms.alarms[0].id, id);
	update(&desktop, |config: &mut Config| {
		config.sleep_alarms.alarms[0].offset_minutes = -20;
		config.sleep_alarms.alarms[0].volume = 25;
	})
	.unwrap();
	update(&phone, |config: &mut Config| {
		config.sleep_alarms.alarms[0].sound = Sound::Device {
			name: "Morning".into(),
			uri: "content://morning".into(),
		};
		config.sleep_alarms.add();
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		let settings = config(path).sleep_alarms;
		assert_eq!(settings.alarms.len(), 2);
		let alarm = settings.alarms.iter().find(|alarm| alarm.id == id).unwrap();
		assert_eq!((alarm.offset_minutes, alarm.volume), (-20, 25));
		assert_eq!(alarm.sound.label(), "Morning");
	}
}

#[test]
fn different_days_of_one_timetable_can_be_changed_at_once() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let key = "calendar.timetables/7";
	let set = |path: &Path, days: &Value| {
		let value = json!({"id": 7, "name": "Library", "color": "#2B6CB0", "description": "", "days": days});
		open(path)
			.unwrap()
			.execute(
				"INSERT INTO settings VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
				[key, &value.to_string()],
			)
			.unwrap();
	};
	let mut days = json!([[], [], [], [], [], [], []]);
	set(&desktop, &days);
	server.settle(&[&desktop, &phone]);
	days[0] = json!([{"start": 60, "end": 120}]);
	set(&desktop, &days);
	days[0] = json!([]);
	days[1] = json!([{"start": 30, "end": 90}]);
	set(&phone, &days);
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		let timetables = config(path).calendar.timetables;
		assert_eq!(timetables.len(), 1, "it can still be read");
		assert_eq!(timetables[0].days[0].len(), 1);
		assert_eq!(timetables[0].days[1].len(), 1);
	}
}

#[test]
fn note_metadata_replicates_updates_and_deletions() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let read = |path: &Path| -> Option<(String, Value)> {
		open(path)
			.unwrap()
			.query_row("SELECT color,links FROM notes WHERE id='n1'", [], |r| {
				Ok((
					r.get(0)?,
					serde_json::from_str(&r.get::<_, String>(1)?).unwrap(),
				))
			})
			.optional()
			.unwrap()
	};
	let run = |path: &Path, sql: &str| open(path).unwrap().execute_batch(sql).unwrap();
	run(
		&desktop,
		"INSERT INTO notes VALUES('n1','rose','[{\"kind\":\"habit\",\"id\":\"h1\",\"title\":\"Read\"}]');",
	);
	server.settle(&[&desktop, &phone]);
	assert!(read(&phone).is_some());
	assert_eq!(read(&phone), read(&desktop));
	run(
		&phone,
		"UPDATE notes SET color='mint',links='[]' WHERE id='n1';",
	);
	server.settle(&[&desktop, &phone]);
	assert_eq!(read(&desktop), Some(("mint".into(), json!([]))));
	run(&desktop, "DELETE FROM notes WHERE id='n1';");
	server.settle(&[&desktop, &phone]);
	assert_eq!(read(&phone), None);
}

/// A device that synced before there was food shares it once upgraded, and
/// keeps what it had.
#[test]
fn a_synced_device_from_before_food_shares_it_after_the_upgrade() {
	use crate::food::{Store, Weight};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&phone, "Kept");
	server.settle(&[&desktop, &phone]);
	open(&phone)
		.unwrap()
		.execute_batch(
			"DROP TABLE food_entries; DROP TABLE food_workouts; DROP TABLE food_drinks;
			 DROP TABLE metric_readings; DROP TABLE food_fasts; DROP TABLE food_library;
			 DROP TABLE food_days; DROP TABLE food_products;
			 PRAGMA user_version=24;",
		)
		.unwrap();
	let weight = Weight {
		date: chrono::NaiveDate::from_ymd_opt(2030, 5, 1).unwrap(),
		kg: 71.5,
	};
	Store::at(&phone).put_weight(weight).unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(Store::at(&desktop).weights().unwrap(), [weight]);
	assert_eq!(notepad(&phone), "Kept");
	assert_eq!(notepad(&desktop), "Kept");
}

/// The same for the Fitness Tracker, which came a version later. A route
/// arrives whole, and what a device sends by itself stays its own.
#[test]
fn a_workout_reaches_the_other_device_after_the_upgrade() {
	use crate::fitness::export::{Place, Target, What};
	use crate::fitness::steps::StepDay;
	use crate::fitness::workout::{Beat, Sample};
	use crate::fitness::{Activity, Store, Track, Workout};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&phone, "Kept");
	server.settle(&[&desktop, &phone]);
	open(&phone)
		.unwrap()
		.execute_batch(
			"DROP TABLE fitness_workouts; DROP TABLE fitness_tracks;
			 DROP TABLE fitness_activities; DROP TABLE fitness_intervals;
			 DROP TABLE fitness_steps; DROP TABLE fitness_exports;
			 PRAGMA user_version=26;",
		)
		.unwrap();
	let (here, there) = (Store::at(&phone), Store::at(&desktop));
	let start = "2030-05-04T08:00:00Z".parse().unwrap();
	let mut workout = Workout::new("running", start, chrono::Duration::minutes(5));
	let track = Track {
		samples: (0..300)
			.map(|second| Sample {
				t: second * 1000,
				lat: 52.5 + second as f64 / 40_000.0,
				lon: 13.4,
				height: Some(40.0),
				speed: 2.8,
			})
			.collect(),
		beats: vec![Beat { t: 900, bpm: 120 }],
		..Track::default()
	};
	here.put(&workout, Some(&track)).unwrap();
	let kayak = Activity {
		name: "Kayak".into(),
		..Activity::blank()
	};
	here.put_activity(&kayak).unwrap();
	let mut day = StepDay::new(workout.date);
	day.steps = 4000;
	here.put_steps("pixel", &[day.clone()]).unwrap();
	let place = Place::Server {
		url: "http://127.0.0.1:1/".into(),
	};
	here.put_export_target(&Target::new(What::Backups, place), None)
		.unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(there.workouts().unwrap(), [workout.clone()]);
	assert_eq!(
		there.track(&workout.id).unwrap(),
		here.track(&workout.id).unwrap()
	);
	assert_eq!(there.activities().unwrap().get(&kayak.id), &kayak);
	assert_eq!(there.steps(day.date, day.date).unwrap(), [day]);
	assert!(there.export_targets().unwrap().is_empty());
	assert_eq!(notepad(&phone), "Kept");

	// A comment on one device and another activity on the other both stay.
	workout.comment = "Windy".into();
	there.put(&workout, None).unwrap();
	let mut other = here.workout(&workout.id).unwrap().unwrap();
	other.activity = "hiking".into();
	here.put(&other, None).unwrap();
	server.settle(&[&desktop, &phone]);
	for store in [&here, &there] {
		let merged = store.workout(&workout.id).unwrap().unwrap();
		assert_eq!((&*merged.comment, &*merged.activity), ("Windy", "hiking"));
	}
	there.delete(&workout.id).unwrap();
	server.settle(&[&desktop, &phone]);
	assert!(here.workouts().unwrap().is_empty());
	assert!(here.track(&workout.id).unwrap().is_empty());
}

/// Weights had a table of their own until schema 26. Each device moves its
/// copy when it is upgraded, whenever that is, and an edit made since wins.
#[test]
fn weights_moved_on_each_device_become_the_same_readings() {
	use crate::food::{Store, Weight};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	server.settle(&[&desktop, &phone]);
	let day = |day| chrono::NaiveDate::from_ymd_opt(2030, 5, day).unwrap();
	let old = "CREATE TABLE food_weights (date TEXT PRIMARY KEY, kg TEXT NOT NULL DEFAULT '0');
		INSERT INTO food_weights VALUES ('2030-05-01','80'),('2030-05-02','79.5'),('2030-05-03','79');
		PRAGMA user_version=25;";
	open(&desktop).unwrap().execute_batch(old).unwrap();
	let weights = |path: &Path| -> Vec<(u32, f64)> {
		use chrono::Datelike;
		Store::at(path)
			.weights()
			.unwrap()
			.into_iter()
			.map(|weight| (weight.date.day(), weight.kg))
			.collect()
	};
	assert_eq!(weights(&desktop), [(1, 80.0), (2, 79.5), (3, 79.0)]);
	server.settle(&[&desktop, &phone]);
	assert_eq!(weights(&phone), weights(&desktop));
	// Changed and deleted on the desktop before the phone is upgraded.
	Store::at(&desktop)
		.put_weight(Weight {
			date: day(1),
			kg: 81.0,
		})
		.unwrap();
	Store::at(&desktop).delete_weight(day(2)).unwrap();
	server.settle(&[&desktop, &phone]);
	open(&phone).unwrap().execute_batch(old).unwrap();
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		assert_eq!(weights(path), [(1, 81.0), (3, 79.0)]);
	}
}

/// What a phone measured arrives on the desktop whole, apps' names included.
#[test]
fn screen_time_reaches_the_desktop() {
	use crate::screen_time::report::{AppDay, Day};
	use crate::screen_time::store::{Delivery, days, record};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let date = chrono::NaiveDate::from_ymd_opt(2030, 5, 1).unwrap();
	let mut day = Day {
		date,
		unlocks: 12,
		..Day::default()
	};
	let app = AppDay {
		ms: 90_000,
		opens: 2,
		hours: vec![0, 90_000],
	};
	day.apps.insert("com.feed".into(), app);
	let delivery = Delivery {
		device: "pixel".into(),
		today: date,
		days: vec![day.clone()],
		labels: [("com.feed".to_owned(), "Feed".to_owned())].into(),
	};
	record(&phone, &delivery).unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(days(&desktop, "pixel", date, date).unwrap(), [day]);
	let reader = crate::metrics::Reader::recent(&desktop, date).unwrap();
	let metric = reader
		.metric(&"screen.app:com.feed".into())
		.unwrap()
		.unwrap();
	assert_eq!(metric.name, "Feed");
}

/// Two devices changing one dashboard, and even one widget of it, keep both
/// changes.
#[test]
fn a_dashboard_changed_on_two_devices_has_both_changes() {
	use crate::dashboards::{Body, Height, Store, Template};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let (here, there) = (Store::at(&desktop), Store::at(&phone));
	let (id, change) = here.load().unwrap().create(Template::Body, &[]);
	here.save(&change).unwrap();
	server.settle(&[&desktop, &phone]);
	let shared = here.load().unwrap();
	assert_eq!(there.load().unwrap(), shared);

	let first = &shared.widgets[0];
	let titled = Body {
		title: "Mine".into(),
		..first.body.clone()
	};
	here.save(&shared.set_body(&first.id, titled)).unwrap();
	here.save(&shared.remove_widget(&shared.widgets[1].id))
		.unwrap();
	let tall = Body {
		height: Height::Tall,
		..first.body.clone()
	};
	there.save(&shared.set_body(&first.id, tall)).unwrap();
	let last = &shared.widgets[shared.widgets.len() - 1];
	there
		.save(&shared.drop_widget(&last.id, &first.id))
		.unwrap();
	there.save(&shared.rename(&id, "Health")).unwrap();
	server.settle(&[&desktop, &phone]);
	for store in [&here, &there] {
		let library = store.load().unwrap();
		assert_eq!(library.dashboards[0].name, "Health");
		assert_eq!(library.widgets.len(), shared.widgets.len() - 1);
		assert_eq!(library.widgets[0].id, last.id, "it was moved to the front");
		let body = &library.widget(&first.id).unwrap().body;
		assert_eq!((&*body.title, body.height), ("Mine", Height::Tall));
	}
}

/// Food reaches the other device whole, two devices' meals both stay, and
/// what a device only looked up is not shared.
#[test]
fn food_recorded_on_two_devices_ends_up_on_both() {
	use crate::food::{Drink, Entry, Food, Meal, Nutrients, Store, Unit};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let date = chrono::NaiveDate::from_ymd_opt(2030, 5, 1).unwrap();
	let at = |hour| (date, chrono::NaiveTime::from_hms_opt(hour, 0, 0).unwrap());
	let entry = |hour, name: &str| {
		let food = Food {
			code: name.into(),
			name: name.into(),
			source: crate::food::Source::Usda,
			per_100: Nutrients {
				kcal: Some(52.0),
				iron: Some(0.1),
				..Default::default()
			},
			..Default::default()
		};
		Entry::new(at(hour), Meal::Snack, food, 150.0, Unit::Gram)
	};
	let (apple, pear) = (entry(9, "Apple"), entry(10, "Pear"));
	let (here, there) = (Store::at(&desktop), Store::at(&phone));
	here.put_entries(std::slice::from_ref(&apple), None)
		.unwrap();
	here.remember(&[apple.food.clone()], chrono::Utc::now())
		.unwrap();
	there
		.put_entries(std::slice::from_ref(&pear), None)
		.unwrap();
	let drink = Drink {
		id: "d".into(),
		date,
		time: at(11).1,
		ml: 250.0,
	};
	there.put_drink(&drink).unwrap();
	server.settle(&[&desktop, &phone]);
	for store in [&here, &there] {
		let day = store.day(date, None).unwrap();
		assert_eq!(day.entries, [apple.clone(), pear.clone()]);
		assert_eq!(day.drinks, [drink.clone()]);
	}
	assert!(there.search_remembered("apple").unwrap().is_empty());

	// Each device changes another part of one entry: both changes stay.
	let mut heavier = apple.clone();
	heavier.amount = 200.0;
	here.put_entries(&[heavier], None).unwrap();
	open(&phone)
		.unwrap()
		.execute(
			"UPDATE food_entries SET meal='lunch' WHERE id=?1",
			[&apple.id],
		)
		.unwrap();
	server.settle(&[&desktop, &phone]);
	for store in [&here, &there] {
		let entries = store.day(date, None).unwrap().entries;
		assert_eq!((entries[0].amount, entries[0].meal), (200.0, Meal::Lunch));
		assert_eq!(entries[0].food, apple.food);
	}
	here.delete_entries(&[pear.id]).unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(there.day(date, None).unwrap().entries.len(), 1);
}

#[test]
fn what_is_not_shared_never_leaves_the_device() {
	let (_a, desktop) = database();
	for key in [
		"google_tokens",
		"gmail_accounts",
		"calendar_sync_state",
		"contacts",
		"dioxus_theme",
		"shared.todos",
	] {
		write_document_json(&desktop, key, "{}").unwrap();
	}
	open(&desktop)
		.unwrap()
		.execute_batch(
			"INSERT INTO sleep_nights VALUES('app','n1','2030-11-04','a','b','{}');
			 UPDATE sleep_nights SET end_at='c'; DELETE FROM sleep_nights;
			 INSERT INTO device_settings VALUES('notes.directory','\"x\"');",
		)
		.unwrap();
	assert!(pending(&desktop).is_empty());
}

#[test]
fn an_unsent_setting_cannot_bring_back_a_model_id_cleared_elsewhere() {
	use crate::ai_input::ModelId;
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	// The desktop is from before model IDs were shared.
	let raw = open(&desktop).unwrap();
	for id in ModelId::ALL {
		raw.execute(
			"INSERT INTO device_settings VALUES(?1, ?2)",
			params![format!("voice.{}", id.key()), json!(id.key()).to_string()],
		)
		.unwrap();
	}
	raw.execute(
		"INSERT INTO device_settings VALUES('voice.ollama_url', '\"http://desktop:11434\"')",
		[],
	)
	.unwrap();
	raw.execute_batch("PRAGMA user_version=21").unwrap();
	drop(raw);
	let set = |id: ModelId, value: &str| {
		update(&phone, |config: &mut Config| {
			id.set(&mut config.voice, value.into())
		})
		.unwrap();
		capture_local(&phone).unwrap();
	};
	set(ModelId::VoiceOpenRouter, "owner/new-model");
	set(ModelId::ImageOpenRouter, "owner/old-model");
	set(ModelId::ImageOpenRouter, "");
	server.exchange(&phone);
	drop(Database::open(&desktop).unwrap());
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		let voice = config(path).voice;
		for id in ModelId::ALL {
			let expected = match id {
				ModelId::VoiceOpenRouter => "owner/new-model",
				ModelId::ImageOpenRouter => "",
				_ => id.key(),
			};
			assert_eq!(id.value(&voice), expected);
		}
	}
	assert_eq!(config(&desktop).voice.ollama_url, "http://desktop:11434");
	assert_eq!(config(&phone).voice.ollama_url, "http://localhost:11434");
}

// ------------------------------------------------------------------ texts

#[test]
fn both_versions_of_a_text_written_at_once_are_kept_on_every_device() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let (_c, tablet) = database();
	let mut server = Server::default();
	let all: [&Path; 3] = [&desktop, &phone, &tablet];
	write_notepad(&desktop, "milk\neggs");
	server.settle(&all);
	write_notepad(&desktop, "milk\neggs\nbread");
	write_notepad(&phone, "eggs\nbutter");
	server.settle(&all);
	let text = notepad(&desktop);
	assert!(all.iter().all(|path| notepad(path) == text));
	for line in ["eggs", "bread", "butter"] {
		assert_eq!(text.matches(line).count(), 1, "{text}");
	}
	// Whichever won, what the phone deleted is not taken for an addition.
	assert!(text.matches("milk").count() <= 1);
	// One device writing after having seen the other's text replaces it.
	write_notepad(&phone, "done");
	server.settle(&all);
	assert!(all.iter().all(|path| notepad(path) == "done"));
	crate::task_db::remove_document(&desktop, "shared.notepad").unwrap();
	server.settle(&all);
	assert!(all.iter().all(|path| notepad(path).is_empty()));
	write_notepad(&phone, "again");
	server.settle(&all);
	assert!(all.iter().all(|path| notepad(path) == "again"));
}

#[test]
fn a_text_cleared_on_one_device_keeps_what_was_added_on_another() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&desktop, "milk");
	server.settle(&[&desktop, &phone]);
	// The apps delete a document that has become empty.
	crate::task_db::remove_document(&desktop, "shared.notepad").unwrap();
	write_notepad(&phone, "milk\nbread");
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		assert_eq!(notepad(path), "bread");
	}
}

#[test]
fn saving_a_text_from_an_old_view_keeps_what_arrived_meanwhile() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&desktop, "milk");
	server.settle(&[&desktop, &phone]);
	assert_eq!(notepad(&desktop), "milk");
	write_notepad(&phone, "milk\nbread");
	server.settle(&[&phone]);
	// It arrives while the desktop's editor still shows the old text.
	server.exchange(&desktop);
	write_document(&desktop, "shared.notepad", &json!({"text": "milk\neggs"})).unwrap();
	server.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		assert_eq!(
			notepad(path),
			"milk\neggs\n\nAlso written on another device:\nbread"
		);
	}
}

// --------------------------------------------------------------- failures

#[test]
fn a_lost_answer_or_repeated_exchange_changes_nothing() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&desktop, "one");
	server.exchange_at(&desktop, URL, false);
	assert!(!pending(&desktop).is_empty());
	write_notepad(&desktop, "two");
	server.exchange_at(&desktop, URL, false);
	server.settle(&[&desktop, &phone]);
	assert_eq!(notepad(&phone), "two");
	assert!(pending(&desktop).is_empty() && pending(&phone).is_empty());
}

#[test]
fn an_edit_made_while_sending_is_sent_next() {
	let (_a, path) = database();
	write_notepad(&path, "one");
	capture_local(&path).unwrap();
	let sending = outgoing(&path).unwrap();
	write_notepad(&path, "two");
	sent(&path, &sending).unwrap();
	assert_eq!(pending(&path), ["documents [\"shared.notepad\"]"]);
	assert_eq!(unsent(&open(&path).unwrap()).unwrap(), 1);
	acknowledge(&path);
	assert_eq!(unsent(&open(&path).unwrap()).unwrap(), 0);
}

#[test]
fn a_new_server_gets_everything_even_what_came_from_other_devices() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&desktop, "from the desktop");
	update(&phone, |config: &mut Config| {
		config.calendar.weekly_day_width = 200
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	// Only the desktop moves to a new server, and a new device joins there.
	let mut other = Server::default();
	other.exchange_at(&desktop, "https://other.example", true);
	let (_c, tablet) = database();
	other.exchange_at(&tablet, "https://other.example", true);
	assert_eq!(notepad(&tablet), "from the desktop");
	assert_eq!(config(&tablet).calendar.weekly_day_width, 200);
	// And back again.
	write_notepad(&desktop, "later");
	server.settle(&[&desktop, &phone]);
	assert_eq!(notepad(&phone), "later");
}

#[test]
fn a_server_that_lost_its_data_is_filled_again() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	write_notepad(&desktop, "one");
	server.settle(&[&desktop, &phone]);
	let old = server.clone();
	write_notepad(&desktop, "two");
	write_notepad(&phone, "two");
	server.settle(&[&desktop, &phone]);
	// Put back from a backup, then wiped.
	for mut server in [old, Server::default()] {
		server.settle(&[&desktop, &phone]);
		assert_eq!(notepad(&desktop), "two");
		let (_c, tablet) = database();
		server.settle(&[&desktop, &phone, &tablet]);
		assert_eq!(notepad(&tablet), "two");
	}
}

#[test]
fn a_server_is_recognized_as_replaced_only_when_it_has_less_than_before() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	let replaced = |path: &Path, server: Option<&Server>| {
		replaced(path, URL, server.map(|server| &server.devices)).unwrap()
	};
	// Never met: whatever it has is fine.
	assert!(!replaced(&phone, Some(&server)));
	server.settle(&[&phone, &desktop]);
	let old = server.clone();
	assert!(!replaced(&phone, Some(&server)));
	write_notepad(&desktop, "one");
	server.settle(&[&desktop]);
	assert!(!replaced(&phone, Some(&server)), "it has more");
	server.settle(&[&phone, &desktop]);
	// The phone never sent anything, and still notices both.
	assert!(replaced(&phone, Some(&Server::default())));
	assert!(replaced(&phone, Some(&old)));
	assert!(!replaced(&phone, None), "it did not say");
	let empty = Devices::new();
	assert!(!super::store::replaced(&phone, "https://other.example", Some(&empty)).unwrap());
	// An edit waiting to be sent is no reason to think so.
	write_notepad(&phone, "two");
	capture_local(&phone).unwrap();
	assert!(!replaced(&phone, Some(&server)));
}

#[test]
fn each_server_has_a_replica_of_its_own() {
	let directory = tempfile::tempdir().unwrap();
	let replicas = directory.path().join(REPLICAS);
	fs::create_dir(&replicas).unwrap();
	let (here, there) = (replica_name(URL), replica_name("https://other.example"));
	assert_ne!(here, there);
	for name in [
		"replica.db",
		"replica.db-wal",
		"notes.txt",
		&there,
		&here,
		&format!("{here}-info"),
	] {
		fs::write(replicas.join(name), "").unwrap();
	}
	let left = || -> Vec<String> {
		let mut names: Vec<String> = fs::read_dir(&replicas)
			.unwrap()
			.map(|entry| entry.unwrap().file_name().into_string().unwrap())
			.collect();
		names.sort();
		names
	};
	remove_replicas(directory.path(), Some(&here));
	assert_eq!(
		left(),
		["notes.txt".to_owned(), here.clone(), format!("{here}-info")]
	);
	remove_replicas(directory.path(), None);
	assert_eq!(left(), ["notes.txt"]);
}

#[test]
fn a_database_put_back_from_a_backup_catches_up_and_can_still_send() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	update(&desktop, |config: &mut Config| {
		config.calendar.weekly_day_width = 200
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	let backup = desktop.with_file_name("backup.sqlite3");
	crate::database_migration::copy(&desktop, &backup).unwrap();
	let device = state(&open(&desktop).unwrap()).unwrap().device;
	update(&desktop, |config: &mut Config| {
		config.calendar.weekly_day_width = 210
	})
	.unwrap();
	write_notepad(&desktop, "after the backup");
	server.settle(&[&desktop, &phone]);

	server.settle(&[&backup, &phone]);
	assert_eq!(notepad(&backup), "after the backup");
	assert_eq!(config(&backup).calendar.weekly_day_width, 210);
	assert_ne!(state(&open(&backup).unwrap()).unwrap().device, device);
	write_notepad(&backup, "and on");
	server.settle(&[&backup, &phone]);
	assert_eq!(notepad(&phone), "and on");
}

#[test]
fn a_row_that_cannot_be_stored_is_left_out_without_holding_up_the_rest() {
	let (_a, path) = database();
	let device = "other".to_owned();
	let cell = |value: Option<&str>| Cell {
		life: 1,
		hlc: 1 << 40,
		value: value.map(str::to_owned),
		seen: Seen::new(),
	};
	let key = |table: &str, row: &str, field: &str| (table.into(), row.into(), field.into());
	let good = r#"["2026-11-18"]"#;
	let bad = r#"["not a date"]"#;
	let cells = [
		(key("brain_dump_entries", good, ""), cell(None)),
		(
			key("brain_dump_entries", good, r#"["text"]"#),
			cell(Some("\"text\"")),
		),
		(key("brain_dump_entries", bad, ""), cell(None)),
		(
			key("brain_dump_entries", bad, r#"["text"]"#),
			cell(Some("\"text\"")),
		),
		(key("habits", r#"["h"]"#, ""), cell(None)),
		(
			key("habits", r#"["h"]"#, r#"["kind"]"#),
			cell(Some("\"maybe\"")),
		),
		(key("notes", "nonsense", ""), cell(None)),
		(
			key("notes", r#"["n"]"#, r#"["color"]"#),
			cell(Some("not json")),
		),
		(
			key("notes", r#"["m"]"#, r#"["color"]"#),
			cell(Some("\"mint\"")),
		),
		// From a newer build: a table, and a field, this one does not have.
		(key("moods", r#"["1"]"#, r#"["score"]"#), cell(Some("5"))),
		(
			key("notes", r#"["m"]"#, r#"["pinned"]"#),
			cell(Some("true")),
		),
	];
	let mut server = Server::default();
	server.devices.insert(device.clone(), cells.len() as i64);
	for (index, (key, cell)) in cells.into_iter().enumerate() {
		server
			.changes
			.insert((device.clone(), key), (cell, index as i64 + 1));
	}
	assert!(server.exchange(&path).changed);
	let dumps: crate::brain_dump::Dumps =
		read_document(&path, "shared.brain_dump").unwrap().unwrap();
	assert_eq!(dumps.entries.len(), 1);
	let db = open(&path).unwrap();
	let color: String = db
		.query_row("SELECT color FROM notes WHERE id='m'", [], |row| row.get(0))
		.unwrap();
	assert_eq!(color, "mint");
	assert_eq!(server.exchange(&path), Received::default());

	// What this build does not know survives an edit beside it, and reaches
	// a device that does.
	db.execute("UPDATE notes SET color='rose' WHERE id='m'", [])
		.unwrap();
	server.settle(&[&path]);
	let (_b, newer) = database();
	server.settle(&[&path, &newer]);
	let kept: Vec<(String, String)> = open(&newer)
		.unwrap()
		.prepare("SELECT table_name,value FROM zenosyne_sync_cells WHERE field IN ('[\"score\"]','[\"pinned\"]') ORDER BY 1")
		.unwrap()
		.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	assert_eq!(
		kept,
		[
			("moods".to_owned(), "5".to_owned()),
			("notes".to_owned(), "true".to_owned())
		]
	);
}

#[test]
fn a_damaged_row_stays_here_and_is_not_sent() {
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let mut server = Server::default();
	update(&desktop, |config: &mut Config| {
		config.calendar.weekly_day_width = 200
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	let db = open(&desktop).unwrap();
	assert!(
		db.execute("UPDATE settings SET value='not json'", [])
			.is_err(),
		"an app cannot store it"
	);
	db.execute_batch(
		"UPDATE zenosyne_sync_state SET mode=1; UPDATE settings SET value='not json';
		 UPDATE zenosyne_sync_state SET mode=0;
		 INSERT INTO zenosyne_sync_dirty VALUES('settings','[\"calendar.weekly_day_width\"]',5);",
	)
	.unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(config(&phone).calendar.weekly_day_width, 200);
	// The next edit from elsewhere repairs it.
	update(&phone, |config: &mut Config| {
		config.calendar.weekly_day_width = 210
	})
	.unwrap();
	server.settle(&[&desktop, &phone]);
	assert_eq!(config(&desktop).calendar.weekly_day_width, 210);
}

#[test]
fn opening_again_changes_nothing_and_old_versions_of_triggers_are_replaced() {
	let (_a, path) = database();
	write_notepad(&path, "text");
	acknowledge(&path);
	let db = open(&path).unwrap();
	let triggers = |db: &Connection| -> Vec<String> {
		db.prepare("SELECT sql FROM sqlite_master WHERE type='trigger' ORDER BY name")
			.unwrap()
			.query_map([], |row| row.get(0))
			.unwrap()
			.collect::<Result<_, _>>()
			.unwrap()
	};
	let before = triggers(&db);
	db.execute_batch(
		"DROP TRIGGER zenosyne_sync_documents_update;
		 CREATE TRIGGER zenosyne_sync_documents_update AFTER UPDATE ON documents BEGIN SELECT 1; END;
		 CREATE TRIGGER zenosyne_sync_gone AFTER UPDATE ON documents BEGIN SELECT 1; END;
		 PRAGMA user_version=23;",
	)
	.unwrap();
	drop(Database::open(&path).unwrap());
	assert_eq!(triggers(&db), before);
	assert!(pending(&path).is_empty());
	assert_eq!(notepad(&path), "text");
}

// ------------------------------------------------------------ convergence

/// A small random number generator, so a failure can be repeated.
struct Random(u64);

impl Random {
	fn below(&mut self, limit: u64) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0 % limit
	}
}

/// Everything shared that the apps can see.
fn visible(path: &Path) -> Vec<(String, String)> {
	let db = open(path).unwrap();
	Synced::all()
		.flat_map(|table| {
			let mut keys = table.keys(&db).unwrap();
			keys.sort();
			keys.into_iter()
				.map(|key| {
					let fields = table.read(&db, &key).unwrap().unwrap();
					(format!("{} {key}", table.name()), json!(fields).to_string())
				})
				.collect::<Vec<_>>()
		})
		.collect()
}

#[test]
fn devices_agree_after_any_edits_in_any_order() {
	use crate::habits::{Frequency, Habit, Mark, store::Storage};
	for seed in 1..=4_u64 {
		let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
		let devices: Vec<_> = (0..3).map(|_| database()).collect();
		let mut server = Server::default();
		for step in 0..60 {
			let path = &devices[random.below(3) as usize].1;
			match random.below(12) {
				0..=3 => {
					let answered = random.below(4) != 0;
					server.exchange_at(path, URL, answered);
				}
				4 => {
					capture_local(path).unwrap();
				}
				5 => write_notepad(path, &format!("{}\nline {step}", notepad(path))),
				6 => {
					update(path, |config: &mut Config| {
						if random.below(3) == 0 {
							config.travel.places.clear();
						} else {
							crate::places::add_place(
								&mut config.travel.places,
								&format!("Place {step}"),
								"",
								&format!("m-{}", random.below(3)),
								1.0,
								2.0,
							);
						}
						config.calendar.weekly_day_width = 150 + random.below(3) as u32 * 10;
					})
					.unwrap();
				}
				_ => {
					let (storage, mut library) = Storage::load(Some(path.clone())).unwrap();
					let count = library.habits.len() as u64;
					let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 1 + random.below(4) as u32)
						.unwrap();
					if count == 0 || random.below(5) == 0 {
						let id = format!("h{}", random.below(4));
						if library.habits.iter().all(|habit| habit.id != id) {
							library
								.habits
								.push(Habit::new(&id, format!("Habit {step}")));
						}
					} else {
						let index = random.below(count) as usize;
						match random.below(7) {
							0 => {
								library.habits.remove(index);
							}
							1 => library.habits.rotate_left(index),
							2 => library.habits[index].name = format!("Renamed {step}"),
							3 => {
								library.habits[index].frequency = if random.below(2) == 0 {
									let mut days = [false; 7];
									days[random.below(7) as usize] = true;
									Frequency::Weekdays { days }
								} else {
									Frequency::Interval {
										times: 1 + random.below(3) as u32,
										days: 7,
									}
								};
							}
							4 => {
								library.habits[index].marks.remove(&day);
							}
							5 => {
								library.habits[index].marks.insert(day, Mark::Reps(3));
							}
							_ => {
								library.habits[index].marks.insert(day, Mark::Yes);
							}
						}
					}
					storage.save(&library).unwrap();
				}
			}
		}
		let paths: Vec<&Path> = devices.iter().map(|(_, path)| path.as_path()).collect();
		for _ in 0..3 {
			for path in &paths {
				server.exchange(path);
			}
		}
		server.settle(&paths);
		let expected = visible(paths[0]);
		for path in &paths {
			assert_eq!(visible(path), expected, "seed {seed}");
			assert!(Storage::load(Some(path.to_path_buf())).is_ok());
		}
		// Every line anyone wrote in the notepad is still there.
		let text = notepad(paths[0]);
		let mut lines: Vec<&str> = text.lines().filter(|l| l.starts_with("line")).collect();
		let count = lines.len();
		lines.sort_unstable();
		lines.dedup();
		assert_eq!(lines.len(), count, "seed {seed}: no line is there twice");
		// A device that joins now gets the same.
		let (_new, new) = database();
		server.exchange(&new);
		assert_eq!(visible(&new), expected, "seed {seed}");
		// And nothing replaced is left on the server.
		let best: std::collections::BTreeSet<_> =
			server.changes.keys().map(|(_, key)| key.clone()).collect();
		assert_eq!(best.len(), server.changes.len(), "seed {seed}");
	}
}

#[test]
fn edits_are_captured_when_the_server_cannot_be_reached_from_the_start() {
	let (_a, path) = database();
	open(&path)
		.unwrap()
		.execute("INSERT INTO notes VALUES('n','rose','[]')", [])
		.unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap();
	// Nothing listens on this port.
	let offline = runtime.block_on(super::transport(&path, "http://127.0.0.1:1"));
	assert!(offline.is_err());
	let waiting: i64 = open(&path)
		.unwrap()
		.query_row("SELECT count(*) FROM zenosyne_sync_dirty", [], |row| {
			row.get(0)
		})
		.unwrap();
	assert_eq!(waiting, 0);
	assert!(changed_at(&path, "notes", r#"["n"]"#).is_some_and(|at| at > SEED));
}

// ------------------------------------------------------------ old formats

#[test]
fn an_older_builds_worker_cannot_put_its_tables_back() {
	let (_a, path) = database();
	let db = open(&path).unwrap();
	// What it runs first, in one transaction, whatever the schema version is.
	let error = db
		.execute_batch(
			"BEGIN IMMEDIATE;
			 CREATE TABLE IF NOT EXISTS zenosyne_sync_control(singleton INTEGER PRIMARY KEY CHECK(singleton=1), projecting INTEGER NOT NULL DEFAULT 0, generation INTEGER NOT NULL DEFAULT 0);
			 CREATE TABLE IF NOT EXISTS zenosyne_sync_edits(id TEXT PRIMARY KEY, document TEXT NOT NULL, before_json TEXT, after_json TEXT, clock INTEGER NOT NULL, uploaded INTEGER NOT NULL DEFAULT 0);
			 CREATE INDEX IF NOT EXISTS zenosyne_sync_edits_clock ON zenosyne_sync_edits(clock);",
		)
		.unwrap_err();
	assert!(
		error.to_string().contains("views may not be indexed"),
		"{error}"
	);
}

fn edit(
	id: &str,
	document: &str,
	before: Option<&Value>,
	after: Option<&Value>,
	clock: i64,
) -> Edit {
	Edit {
		id: id.into(),
		document: document.into(),
		before: before.map(Value::to_string),
		after: after.map(Value::to_string),
		clock,
		..Default::default()
	}
}

fn journal(db: &Connection, edit: &Edit, uploaded: bool) {
	db.execute(
		"INSERT INTO zenosyne_sync_edits VALUES(?1,?2,?3,?4,?5,?6)",
		params![
			edit.id,
			edit.document,
			edit.before,
			edit.after,
			edit.clock,
			uploaded
		],
	)
	.unwrap();
}

/// A device from before schema 24 with `documents`, all of it synced.
fn old_device(documents: &[(&str, Value)]) -> (tempfile::TempDir, PathBuf) {
	let (directory, path) = database();
	let db = open(&path).unwrap();
	as_old_format(&db);
	for (key, value) in documents {
		db.execute(
			"INSERT INTO documents VALUES(?1,?2)",
			[*key, &value.to_string()],
		)
		.unwrap();
	}
	(directory, path)
}

#[test]
fn unsent_edits_from_the_old_format_survive_on_both_devices() {
	let base = json!({"items": [{"id": 1, "name": "A", "color": "red"}, {"id": 2, "name": "B"}, {"id": 3, "name": "C"}], "areas": []});
	let first = edit("seed", "shared.projects", None, Some(&base), 1);
	// The server also has an edit neither device has received yet.
	let mut newer = base.clone();
	newer["items"][2]["name"] = json!("C from the server");
	let history = vec![
		first.clone(),
		edit("newer", "shared.projects", Some(&base), Some(&newer), 2),
		edit(
			"pad",
			"shared.notepad",
			None,
			Some(&json!({"text": "milk"})),
			1,
		),
	];
	let mut server = Server {
		legacy: legacy::cells(history, Some(Vec::new())).unwrap(),
		..Default::default()
	};
	let mut devices = Vec::new();
	let mut renamed = base.clone();
	renamed["items"][0]["name"] = json!("Renamed");
	let mut colored = base.clone();
	colored["items"][0]["color"] = json!("blue");
	colored["items"].as_array_mut().unwrap().remove(1);
	for (after, text) in [(&renamed, "milk\nbread"), (&colored, "milk\neggs")] {
		let pad = json!({"text": text});
		let (directory, path) = old_device(&[
			("shared.projects", after.clone()),
			("shared.notepad", pad.clone()),
		]);
		let db = open(&path).unwrap();
		journal(&db, &first, true);
		journal(
			&db,
			&edit("unsent", "shared.projects", Some(&base), Some(after), 2),
			false,
		);
		journal(
			&db,
			&edit(
				"unsent-pad",
				"shared.notepad",
				Some(&json!({"text": "milk"})),
				Some(&pad),
				3,
			),
			false,
		);
		drop(db);
		drop(Database::open(&path).unwrap());
		devices.push((directory, path));
	}
	let paths = [devices[0].1.as_path(), devices[1].1.as_path()];
	server.settle(&paths);
	for path in paths {
		let projects: Value = read_document(path, "shared.projects").unwrap().unwrap();
		assert_eq!(
			projects["items"],
			json!([{"id": 1, "name": "Renamed", "color": "blue"}, {"id": 3, "name": "C from the server"}])
		);
		let text = notepad(path);
		for line in ["milk", "bread", "eggs"] {
			assert_eq!(text.matches(line).count(), 1, "{text}");
		}
	}
}

#[test]
fn what_was_deleted_before_the_upgrade_does_not_come_back_from_a_late_device() {
	let both = json!({"items": [{"id": 1, "name": "A"}, {"id": 2, "name": "B"}], "areas": []});
	let one = json!({"items": [{"id": 1, "name": "A"}], "areas": []});
	let place = json!({"key": "travel.places/7", "value": {"id": 7, "name": "Home", "lat": 1.0, "lng": 2.0}});
	let row = r#"settings:["travel.places/7"]"#;
	let history = vec![
		edit("a", "shared.projects", None, Some(&both), 1),
		edit("b", "shared.projects", Some(&both), Some(&one), 2),
		edit("c", row, None, Some(&place), 1),
		edit("d", row, Some(&place), None, 2),
	];
	let day = |text: &str| vec![json!("2026-11-18"), json!(text), json!(0)];
	let native = vec![
		(6, day("kept"), false),
		(6, vec![json!("2026-11-19"), Value::Null, Value::Null], true),
	];
	let mut server = Server {
		legacy: legacy::cells(history, Some(native)).unwrap(),
		..Default::default()
	};
	// This device has not synced since before any of that was deleted.
	let (_a, late) = old_device(&[("shared.projects", both)]);
	let db = open(&late).unwrap();
	db.execute(
		"INSERT INTO settings VALUES('travel.places/7',?1)",
		[place["value"].to_string()],
	)
	.unwrap();
	db.execute_batch(
		"INSERT INTO brain_dump_entries VALUES('2026-11-18','old',0),('2026-11-19','deleted',1);",
	)
	.unwrap();
	drop(db);
	drop(Database::open(&late).unwrap());
	let (_b, first) = database();
	server.exchange(&first);
	server.legacy.clear();
	server.settle(&[&late, &first]);
	for path in [&late, &first] {
		let projects: Value = read_document(path, "shared.projects").unwrap().unwrap();
		assert_eq!(projects, one);
		assert!(config(path).travel.places.is_empty());
		let dumps: crate::brain_dump::Dumps =
			read_document(path, "shared.brain_dump").unwrap().unwrap();
		assert_eq!(dumps.entries.len(), 1);
		assert_eq!(dumps.entries[0].text, "kept");
	}
}

#[test]
fn unsent_typed_rows_deletions_and_habit_days_survive_the_upgrade() {
	use crate::habits::{Frequency, Habit, Library, Mark, store::Storage};
	let day = |n| chrono::NaiveDate::from_ymd_opt(2026, 11, n).unwrap();
	let mut library = Library::default();
	let mut habit = Habit::new("a", "Read");
	habit.frequency = Frequency::Weekdays {
		days: [true, false, false, false, false, false, false],
	};
	habit.marks.insert(day(1), Mark::Yes);
	habit.marks.insert(day(2), Mark::Yes);
	library.habits.push(habit);
	library.habits.push(Habit::new("b", "Run"));
	let rows: Vec<legacy::NativeRow> = crate::relational::encode("habits", &json!(library))
		.unwrap()
		.into_iter()
		.map(|((table, _), row)| (table, row, false))
		.collect();
	let mut server = Server {
		legacy: legacy::cells(Vec::new(), Some(rows)).unwrap(),
		..Default::default()
	};
	let (_a, phone) = database();
	let (storage, _) = Storage::load(Some(phone.clone())).unwrap();
	// What the phone did since it last sent anything.
	let mut changed = library.clone();
	changed.habits[0].name = "Read more".into();
	changed.habits[0].frequency = Frequency::Weekdays {
		days: [false, true, false, false, false, false, false],
	};
	changed.habits[0].marks.remove(&day(1));
	changed.habits[0].marks.insert(day(3), Mark::Reps(2));
	storage.save(&changed).unwrap();
	let db = open(&phone).unwrap();
	as_old_format(&db);
	db.execute_batch(
		r#"INSERT INTO zenosyne_relational_state VALUES
		 ('habits','["a"]','r1',0,1),('habits','["b"]','r2',0,0),
		 ('habit_weekdays','["a",0]','r3',1,1),('habit_weekdays','["a",1]','r4',0,1),
		 ('habit_days','["a","2026-11-01"]','r5',1,1),('habit_days','["a","2026-11-03"]','r6',0,1);"#,
	)
	.unwrap();
	drop(db);
	drop(Database::open(&phone).unwrap());
	let (_b, laptop) = database();
	server.exchange(&laptop);
	server.settle(&[&phone, &laptop]);
	for path in [&phone, &laptop] {
		let habits = Storage::load(Some(path.clone())).unwrap().1.habits;
		assert_eq!(habits, changed.habits);
	}
}

#[test]
fn a_copy_of_the_database_is_kept_and_the_old_bookkeeping_goes() {
	let (_a, path) = old_device(&[("shared.notepad", json!({"text": "milk"}))]);
	let db = open(&path).unwrap();
	journal(
		&db,
		&edit(
			"e",
			"shared.notepad",
			None,
			Some(&json!({"text": "milk"})),
			1,
		),
		true,
	);
	drop(Database::open(&path).unwrap());
	let tables = |db: &Connection| -> i64 {
		db.query_row(
			"SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('zenosyne_sync_edits','zenosyne_relational_state','zenosyne_sync_control')",
			[],
			|row| row.get(0),
		)
		.unwrap()
	};
	assert_eq!(tables(&db), 0);
	let copy = open(&path.with_file_name(legacy::COPY_NAME)).unwrap();
	assert_eq!(tables(&copy), 3);
	let (version, history): (i64, i64) = (
		copy.query_row("PRAGMA user_version", [], |row| row.get(0))
			.unwrap(),
		copy.query_row("SELECT count(*) FROM zenosyne_sync_edits", [], |row| {
			row.get(0)
		})
		.unwrap(),
	);
	assert_eq!((version, history), (23, 1));
}

#[test]
fn devices_that_import_the_same_server_at_once_agree() {
	let history = vec![
		edit(
			"a",
			"shared.notepad",
			None,
			Some(&json!({"text": "milk"})),
			1,
		),
		edit(
			"b",
			r#"places:[17]"#,
			None,
			Some(
				&json!({"id": 17, "name": "Home", "address": "", "provider_id": "m", "lat": 1.5, "lng": 2.5, "favorite": 1}),
			),
			1,
		),
		edit(
			"n",
			r#"sleep_nights:["app","n"]"#,
			None,
			Some(&json!({})),
			1,
		),
		Edit {
			after: Some("not json".into()),
			..edit("broken", "alarms", None, None, 1)
		},
	];
	let cells = legacy::cells(history, None).unwrap();
	assert!(cells.iter().all(|(_, cell)| cell.hlc == SEED));
	let empty = Server {
		legacy: cells,
		..Default::default()
	};
	let (_a, desktop) = database();
	let (_b, phone) = database();
	let (mut first, mut second) = (empty.clone(), empty);
	first.exchange(&desktop);
	second.exchange(&phone);
	// Both pushes arrive.
	first.changes.append(&mut second.changes);
	first.devices.append(&mut second.devices);
	first.settle(&[&desktop, &phone]);
	for path in [&desktop, &phone] {
		assert_eq!(notepad(path), "milk");
		let places = config(path).travel.places;
		assert_eq!((places.len(), places[0].favorite), (1, true));
	}
}

#[test]
fn the_import_constants_are_older_than_any_edit() {
	assert!(BASELINE < SEED && SEED < UNSENT && UNSENT < super::cells::stamp(1, None));
}

// -------------------------------------------------------------- the server

fn runtime() -> tokio::runtime::Runtime {
	tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap()
}

/// A Turso database that records changes, as the sync engine's replica does.
async fn replica(path: &Path) -> (turso::Database, turso::Connection) {
	let db = turso::Builder::new_local(path.to_str().unwrap())
		.build()
		.await
		.unwrap();
	let conn = db.connect().unwrap();
	conn.execute("PRAGMA capture_data_changes_conn('full,turso_cdc')", ())
		.await
		.unwrap();
	(db, conn)
}

async fn exchange(conn: &turso::Connection, path: &Path) -> Received {
	remote::install(conn).await.unwrap();
	let server = remote::devices(conn).await.unwrap();
	let plan = plan(path, URL, &server).unwrap();
	let incoming = remote::fetch(conn, server, &plan).await.unwrap();
	let received = receive(path, URL, &plan, incoming).unwrap();
	let outgoing = outgoing(path).unwrap();
	if plan.join || !outgoing.is_empty() {
		// A retry after a lost answer sends the same again.
		remote::publish(conn, &outgoing).await.unwrap();
		remote::publish(conn, &outgoing).await.unwrap();
		sent(path, &outgoing).unwrap();
	}
	received
}

#[test]
fn turso_keeps_what_the_devices_exchange() {
	runtime().block_on(async {
		let (directory, desktop) = database();
		let (_b, phone) = database();
		let (_db, conn) = replica(&directory.path().join("replica.db")).await;
		write_notepad(&desktop, "short");
		exchange(&conn, &desktop).await;
		exchange(&conn, &phone).await;
		assert_eq!(notepad(&phone), "short");
		// Rows that grow and shrink beside others, and one that is retired.
		for text in ["a much longer text than before ".repeat(40), "s".into()] {
			write_notepad(&phone, &text);
			update(&desktop, |config: &mut Config| {
				config.calendar.weekly_day_width += 10
			})
			.unwrap();
			exchange(&conn, &phone).await;
			exchange(&conn, &desktop).await;
			exchange(&conn, &phone).await;
			assert_eq!(notepad(&desktop), text);
		}
		assert_eq!(config(&phone).calendar.weekly_day_width, 170);
		assert_eq!(exchange(&conn, &desktop).await, Received::default());
		let mut rows = conn
			.query(
				"SELECT count(*) FROM zenosyne_changes_v2 WHERE field='[\"value\",\"text\"]'",
				(),
			)
			.await
			.unwrap();
		assert_eq!(
			rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
			1,
			"the desktop's version is gone"
		);
	});
}

#[test]
fn a_server_in_the_old_formats_is_imported_and_then_closed_to_older_builds() {
	runtime().block_on(async {
		let (directory, path) = database();
		let (_db, conn) = replica(&directory.path().join("replica.db")).await;
		for sql in [
			"CREATE TABLE zenosyne_revisions_v1(id TEXT PRIMARY KEY,payload TEXT NOT NULL)",
			"CREATE TABLE zenosyne_relational_cutover(id INTEGER PRIMARY KEY)",
			"INSERT INTO zenosyne_relational_cutover VALUES(1)",
			"CREATE TABLE brain_dump_entries(date TEXT NOT NULL,text TEXT,position INTEGER,sync_revision TEXT NOT NULL,sync_deleted INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(date))",
			"INSERT INTO brain_dump_entries VALUES('2026-11-18','from a row',0,'r',0),('2026-11-19',NULL,NULL,'s',1)",
		] {
			conn.execute(sql, ()).await.unwrap();
		}
		for edit in [
			edit("a", "shared.notepad", None, Some(&json!({"text": "milk"})), 1),
			// Superseded by the row above when habits and logs got tables.
			edit("b", "shared.brain_dump", None, Some(&json!({"entries": [{"date": "2026-11-01", "text": "old"}]})), 1),
		] {
			conn.execute(
				"INSERT INTO zenosyne_revisions_v1 VALUES(?1,?2)",
				(edit.id.clone(), serde_json::to_string(&edit).unwrap()),
			)
			.await
			.unwrap();
		}
		assert!(exchange(&conn, &path).await.changed);
		assert_eq!(notepad(&path), "milk");
		let dumps: crate::brain_dump::Dumps =
			read_document(&path, "shared.brain_dump").unwrap().unwrap();
		assert_eq!(dumps.entries.len(), 1);
		assert_eq!(dumps.entries[0].text, "from a row");

		// An older build reads the whole history when the cutover marker is
		// missing, and fails on a payload that is not an edit.
		let mut rows = conn
			.query("SELECT count(*) FROM zenosyne_relational_cutover", ())
			.await
			.unwrap();
		assert_eq!(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(), 0);
		let mut rows = conn
			.query("SELECT payload FROM zenosyne_revisions_v1", ())
			.await
			.unwrap();
		let mut unreadable = 0;
		while let Some(row) = rows.next().await.unwrap() {
			let payload: String = row.get(0).unwrap();
			unreadable += usize::from(serde_json::from_str::<Edit>(&payload).is_err());
		}
		assert_eq!(unreadable, 1);

		// The next device finds the new format, and the old is not read again.
		write_notepad(&path, "bread");
		exchange(&conn, &path).await;
		let (_b, other) = database();
		exchange(&conn, &other).await;
		assert_eq!(notepad(&other), "bread");
	});
}

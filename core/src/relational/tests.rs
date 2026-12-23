use super::*;
use crate::database_sync::tests::{Server, acknowledge, as_old_format, changed_at, pending};
use crate::habits::{self, DayLog, Frequency, Habit, Library, LogEntry, Mark, Measure, Section};
use crate::task_db;
use chrono::{DateTime, NaiveDate, NaiveTime};
use serde_json::json;

fn day(n: u32) -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 11, n).unwrap()
}
fn database() -> (tempfile::TempDir, PathBuf) {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("test.db");
	task_db::Database::open(&path).unwrap();
	(dir, path)
}
fn db(path: &Path) -> Connection {
	let db = Connection::open(path).unwrap();
	db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
	db
}
/// `l` without the IDs its log entries have, which storage gives the ones
/// that had none: to compare what was read with what was written.
fn without_ids(mut l: Library) -> Library {
	for log in l.habits.iter_mut().flat_map(|h| h.log.values_mut()) {
		for entry in log.happened.iter_mut().chain(&mut log.resisted) {
			entry.id.clear();
		}
	}
	l
}
/// [`without_ids`] for a work log's sessions and distractions.
fn work_without_ids(mut w: crate::task_work::WorkLog) -> crate::task_work::WorkLog {
	w.sessions.iter_mut().for_each(|s| s.id.clear());
	w.distractions.iter_mut().for_each(|d| d.id.clear());
	w
}
fn library() -> Library {
	let mut a = Habit::new("a", "Run 🏃");
	a.frequency = Frequency::Weekdays {
		days: [true, false, true, false, true, false, true],
	};
	a.created = Some(day(1));
	a.kind = habits::Kind::No;
	a.icons = habits::Icons::Faces;
	a.section = Some("group".into());
	a.measure = Some(Measure {
		unit: "miles".into(),
		target: Some(1.25),
		days: 7,
	});
	a.area = u64::MAX;
	a.distraction = true;
	a.archived = true;
	a.skip_days = true;
	a.question_marks = true;
	a.question = "Did you?".into();
	a.notes = "a note".into();
	a.marks.insert(day(1), Mark::Yes);
	a.marks.insert(day(2), Mark::No);
	a.marks.insert(day(3), Mark::Skip);
	a.marks.insert(day(4), Mark::Reps(3));
	a.values.insert(day(5), 0);
	a.resisted.insert(day(5), 0);
	a.values.insert(day(1), 1250);
	a.log.insert(
		day(1),
		DayLog {
			// In order of time, as `Habit::set_log` keeps them.
			happened: vec![
				LogEntry::default(),
				LogEntry {
					id: String::new(),
					at: Some(NaiveTime::from_hms_opt(10, 20, 30).unwrap()),
					amount: Some(1250),
					note: "hello".into(),
				},
			],
			resisted: vec![LogEntry::new(None, Some(2.0))],
		},
	);
	a.log.insert(day(6), DayLog::default());
	let mut b = Habit::new("b", "Read");
	b.frequency = Frequency::TimesPerDay { times: 3 };
	Library {
		habits: vec![b, a],
		sections: vec![Section {
			id: "group".into(),
			name: "Health".into(),
			collapsed: true,
		}],
		reversed: true,
		hide_completed: true,
		sort: habits::SortKey::Score,
		score_bucket: habits::Bucket::Year,
		history_bucket: habits::Bucket::Quarter,
		..Library::default()
	}
}
fn work() -> crate::task_work::WorkLog {
	let mut w = crate::task_work::WorkLog::default();
	let at = DateTime::from_timestamp(1000, 123456789).unwrap();
	w.start("123".into(), "Title".into(), Some("work/block".into()), at);
	for _ in 0..2 {
		w.distractions.push(crate::task_work::Distraction {
			id: String::new(),
			block_key: "work/block".into(),
			minutes: 5,
			recorded_at: at,
		});
	}
	w
}
#[test]
fn schema_10_documents_migrate_atomically_and_are_not_edits() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("old.db");
	let raw = db(&path);
	raw.execute_batch(
		"CREATE TABLE documents(key TEXT PRIMARY KEY,value TEXT NOT NULL); PRAGMA user_version=10;",
	)
	.unwrap();
	let l = library();
	let w = work();
	let brain = json!({"entries":[{"date":"2026-11-18","text":""},{"date":"2026-11-01","text":"hello\nworld"}]});
	for (key, v) in [
		("habits", json!(l)),
		("shared.task_work", json!(w)),
		("shared.brain_dump", brain.clone()),
	] {
		raw.execute(
			"INSERT INTO documents VALUES(?1,?2)",
			params![key, v.to_string()],
		)
		.unwrap();
	}
	drop(raw);
	task_db::Database::open(&path).unwrap();
	let actual: Library = task_db::read_document(&path, "habits").unwrap().unwrap();
	assert_eq!(without_ids(actual), l);
	let actual: crate::task_work::WorkLog = task_db::read_document(&path, "shared.task_work")
		.unwrap()
		.unwrap();
	assert_eq!(work_without_ids(actual), work_without_ids(w));
	let actual: Value = task_db::read_document(&path, "shared.brain_dump")
		.unwrap()
		.unwrap();
	assert_eq!(actual, brain);
	let raw = db(&path);
	assert_eq!(
		raw.query_row("SELECT count(*) FROM zenosyne_relational_legacy", [], |r| r
			.get::<_, i64>(0))
			.unwrap(),
		3
	);
	assert_eq!(
		raw.query_row(
			"SELECT count(*) FROM documents WHERE key IN ('habits','shared.task_work','shared.brain_dump')",
			[],
			|r| r.get::<_, i64>(0)
		)
		.unwrap(),
		0
	);
	assert_eq!(
		raw.query_row("SELECT count(*) FROM habit_entries", [], |r| r
			.get::<_, i64>(0))
			.unwrap(),
		3
	);
	assert!(
		raw.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
			.optional()
			.unwrap()
			.is_none()
	);
	// The upgrade itself is not an edit, and neither is opening again.
	assert!(pending(&path).is_empty());
	task_db::Database::open(&path).unwrap();
	assert!(pending(&path).is_empty());
}
#[test]
fn invalid_or_duplicate_legacy_records_leave_the_original_and_schema_intact() {
	for value in [
		"not json",
		r#"{"habits":[{"id":"x","name":"a"},{"id":"x","name":"b"}]}"#,
	] {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("old.db");
		let raw = db(&path);
		raw.execute_batch(
			"CREATE TABLE documents(key TEXT PRIMARY KEY,value TEXT NOT NULL); PRAGMA user_version=10;",
		)
		.unwrap();
		raw.execute("INSERT INTO documents VALUES('habits',?1)", [value])
			.unwrap();
		assert!(task_db::Database::open(&path).is_err());
		assert_eq!(
			raw.query_row("SELECT value FROM documents", [], |r| r.get::<_, String>(0))
				.unwrap(),
			value
		);
		assert_eq!(
			raw.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
				.unwrap(),
			10
		);
		assert!(
			!raw.query_row(
				"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='habit_days')",
				[],
				|r| r.get::<_, bool>(0)
			)
			.unwrap()
		);
	}
}
#[test]
fn ticking_one_day_sends_one_row_and_repeated_ticks_coalesce() {
	let (_dir, path) = database();
	let (storage, mut l) = habits::store::Storage::load(Some(path.clone())).unwrap();
	let mut h = Habit::new("a", "A");
	for n in 0..2000 {
		h.marks
			.insert(day(1) - chrono::Duration::days(n), Mark::Yes);
	}
	l.habits.push(h);
	storage.save(&l).unwrap();
	acknowledge(&path);
	let counters = crate::local_changes::read(&path).unwrap();
	for mark in [Mark::No, Mark::Yes, Mark::Skip] {
		l.habits[0].marks.insert(day(2), mark);
		storage.save(&l).unwrap();
	}
	assert_eq!(pending(&path), [r#"habit_days ["a","2026-11-02"]"#]);
	assert!(crate::local_changes::read(&path).unwrap().habits > counters.habits);
	let at = || changed_at(&path, "habit_days", r#"["a","2026-11-02"]"#);
	let before = at();
	storage.save(&l).unwrap();
	assert_eq!(pending(&path).len(), 1);
	assert_eq!(at(), before, "saving the same again is not an edit");
}
#[test]
fn independent_habit_views_preserve_unseen_habits_and_dates() {
	let (_dir, path) = database();
	let (first, mut a) = habits::store::Storage::load(Some(path.clone())).unwrap();
	a.habits.push(Habit::new("a", "A"));
	first.save(&a).unwrap();
	let (second, mut b) = habits::store::Storage::load(Some(path.clone())).unwrap();
	b.habits[0].marks.insert(day(1), Mark::Yes);
	b.habits.push(Habit::new("b", "B"));
	second.save(&b).unwrap();
	a.habits[0].marks.insert(day(2), Mark::No);
	first.save(&a).unwrap();
	let actual = habits::store::Storage::load(Some(path)).unwrap().1;
	assert_eq!(actual.habits.len(), 2);
	assert_eq!(actual.habits[0].marks.len(), 2);
}
#[test]
fn stale_habit_or_day_changes_do_not_resurrect_a_deleted_habit() {
	let (_dir, path) = database();
	let (first, mut a) = habits::store::Storage::load(Some(path.clone())).unwrap();
	a.habits.push(Habit::new("a", "A"));
	first.save(&a).unwrap();
	let (second, mut b) = habits::store::Storage::load(Some(path.clone())).unwrap();
	b.habits.clear();
	second.save(&b).unwrap();
	a.habits[0].name = "Renamed".into();
	a.habits[0].marks.insert(day(1), Mark::Yes);
	first.save(&a).unwrap();
	assert!(
		habits::store::Storage::load(Some(path))
			.unwrap()
			.1
			.habits
			.is_empty()
	);
}
#[test]
fn primary_key_changes_record_the_old_deletion_and_new_identity() {
	let (_dir, path) = database();
	task_db::write_document(
		&path,
		"shared.brain_dump",
		&json!({"entries":[{"date":"2026-11-18","text":"one"}]}),
	)
	.unwrap();
	acknowledge(&path);
	db(&path)
		.execute("UPDATE brain_dump_entries SET date='2026-11-19'", [])
		.unwrap();
	assert_eq!(
		pending(&path),
		[
			r#"brain_dump_entries ["2026-11-18"]"#,
			r#"brain_dump_entries ["2026-11-19"]"#
		]
	);
	let (_dir, other) = database();
	Server::default().settle(&[&path, &other]);
	let dates: String = db(&other)
		.query_row(
			"SELECT group_concat(date) FROM brain_dump_entries",
			[],
			|r| r.get(0),
		)
		.unwrap();
	assert_eq!(dates, "2026-11-19");
}
#[test]
fn typed_rows_round_trip_offline_edits_deletions_and_all_scalar_types() {
	let (_d1, p1) = database();
	let (_d2, p2) = database();
	let mut server = Server::default();
	let l = library();
	task_db::write_document(&p1, "habits", &l).unwrap();
	task_db::write_document(&p1, "shared.task_work", &work()).unwrap();
	task_db::write_document(
		&p1,
		"shared.brain_dump",
		&json!({"entries":[{"date":"2026-11-18","text":"hello"}]}),
	)
	.unwrap();
	server.settle(&[&p1, &p2]);
	let habits = |path: &Path| habits::store::Storage::load(Some(path.to_owned())).unwrap();
	assert_eq!(without_ids(habits(&p2).1), l);
	assert_eq!(work_without_ids(work_log(&p2)), work_without_ids(work()));
	assert!(pending(&p2).is_empty());
	let (s1, mut a) = habits(&p1);
	let (s2, mut b) = habits(&p2);
	a.habits[0].marks.insert(day(10), Mark::Yes);
	b.habits[1].marks.insert(day(11), Mark::No);
	s1.save(&a).unwrap();
	s2.save(&b).unwrap();
	task_db::remove_document(&p1, "shared.brain_dump").unwrap();
	server.settle(&[&p1, &p2]);
	let (a, b) = (habits(&p1).1, habits(&p2).1);
	assert_eq!(a, b);
	assert_eq!(a.habits[0].marks.get(&day(10)), Some(&Mark::Yes));
	assert_eq!(a.habits[1].marks.get(&day(11)), Some(&Mark::No));
	assert!(
		task_db::read_document::<crate::brain_dump::Dumps>(&p2, "shared.brain_dump")
			.unwrap()
			.unwrap()
			.is_empty()
	);
}

fn areas(raw: &Connection) -> Vec<Option<String>> {
	raw.prepare("SELECT area_id FROM habits ORDER BY id")
		.unwrap()
		.query_map([], |r| r.get(0))
		.unwrap()
		.collect::<rusqlite::Result<_>>()
		.unwrap()
}
#[test]
fn schema_19_habits_without_an_area_are_put_in_other() {
	let (_dir, path) = database();
	task_db::write_document(&path, "habits", &library()).unwrap();
	let raw = db(&path);
	// As schema 19 made it: `area_id` could be null.
	raw.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
	let names = TABLES[1].names();
	raw.execute_batch(&format!(
		"{}; INSERT INTO old({names}) SELECT {names} FROM habits; DROP TABLE habits;
		 ALTER TABLE old RENAME TO habits;",
		TABLES[1]
			.create_as("old")
			.replace("area_id TEXT NOT NULL", "area_id TEXT")
	))
	.unwrap();
	raw.execute_batch("PRAGMA foreign_keys=ON").unwrap();
	install(&raw).unwrap();
	as_old_format(&raw);
	raw.execute("UPDATE habits SET area_id=NULL", []).unwrap();
	raw.execute_batch("PRAGMA user_version=19").unwrap();
	let rows = all(&raw, None).unwrap().len();
	drop(raw);

	task_db::Database::open(&path).unwrap();
	let raw = db(&path);
	assert!(areas(&raw).iter().all(|a| a.as_deref() == Some("0")));
	assert!(raw.execute("UPDATE habits SET area_id=NULL", []).is_err());
	assert_eq!(all(&raw, None).unwrap().len(), rows);
	// Every device does the same, so it is not an edit.
	assert!(pending(&path).is_empty());
	let library = task_db::read_document::<Library>(&path, "habits")
		.unwrap()
		.unwrap();
	assert!(
		library
			.habits
			.iter()
			.all(|h| h.area == crate::config::OTHER_AREA)
	);
}
#[test]
fn a_habit_received_without_an_area_is_put_in_other() {
	let mut rows = codec::encode("habits", &json!(library())).unwrap();
	let mut row = rows.remove(&(1, r#"["b"]"#.to_owned())).unwrap();
	row[19] = Value::Null;
	let mut server = Server::default();
	server.legacy =
		crate::database_sync::legacy::cells(Vec::new(), Some(vec![(1, row, false)])).unwrap();
	let (_dir, path) = database();
	server.settle(&[&path]);
	assert_eq!(areas(&db(&path)), [Some("0".to_owned())]);
}
#[test]
fn both_texts_written_for_one_day_at_once_are_kept() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let mut server = Server::default();
	let text = |path: &Path| {
		task_db::read_document::<crate::brain_dump::Dumps>(path, "shared.brain_dump")
			.unwrap()
			.unwrap()
			.get(day(18))
			.unwrap()
			.to_owned()
	};
	let write = |path: &Path, text: &str| {
		let dump = json!({"entries":[{"date":"2026-11-18","text":text}]});
		task_db::write_document(path, "shared.brain_dump", &dump).unwrap();
	};
	write(&a, "original");
	server.settle(&[&a, &b]);
	assert_eq!(text(&a), text(&b));
	write(&a, "original\nfrom A");
	write(&b, "original\nfrom B");
	server.settle(&[&a, &b]);
	assert_eq!(text(&a), text(&b));
	for line in ["original", "from A", "from B"] {
		assert_eq!(text(&a).matches(line).count(), 1, "{}", text(&a));
	}
}
#[test]
fn edits_to_different_fields_of_one_habit_or_day_both_survive() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let mut server = Server::default();
	let load = |path: &Path| habits::store::Storage::load(Some(path.to_owned())).unwrap();
	let (storage, mut l) = load(&a);
	l.habits.push(Habit::new("a", "Read"));
	l.habits.push(Habit::new("b", "Run"));
	l.habits.push(Habit::new("c", "Rest"));
	storage.save(&l).unwrap();
	server.settle(&[&a, &b]);
	let (sa, mut la) = load(&a);
	let (sb, mut lb) = load(&b);
	la.habits[0].name = "Read more".into();
	la.habits[0].marks.insert(day(1), Mark::Reps(2));
	la.habits[2].name = "Rest well".into();
	lb.habits[0].color = 3;
	lb.habits[0].values.insert(day(1), 1250);
	// Moving one habit does not touch what the others say.
	lb.habits.rotate_right(1);
	sa.save(&la).unwrap();
	sb.save(&lb).unwrap();
	server.settle(&[&a, &b]);
	let merged = load(&a).1;
	assert_eq!(merged, load(&b).1);
	let ids: Vec<&str> = merged.habits.iter().map(|h| h.id.as_str()).collect();
	assert_eq!(ids, ["c", "a", "b"]);
	assert_eq!(merged.habits[0].name, "Rest well");
	let habit = &merged.habits[1];
	assert_eq!((habit.name.as_str(), habit.color), ("Read more", 3));
	assert_eq!(habit.marks[&day(1)], Mark::Reps(2));
	assert_eq!(habit.values[&day(1)], 1250);
}
#[test]
fn frequencies_and_measures_changed_at_once_stay_whole() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let mut server = Server::default();
	let load = |path: &Path| habits::store::Storage::load(Some(path.to_owned())).unwrap();
	let (storage, mut l) = load(&a);
	l.habits.push(Habit::new("a", "Read"));
	storage.save(&l).unwrap();
	server.settle(&[&a, &b]);
	let weekly = |day: usize| {
		let mut days = [false; 7];
		days[day] = true;
		Frequency::Weekdays { days }
	};
	for (first, second) in [
		(weekly(0), weekly(3)),
		(Frequency::TimesPerDay { times: 2 }, weekly(1)),
		(
			Frequency::Interval { times: 3, days: 7 },
			Frequency::TimesPerDay { times: 4 },
		),
	] {
		for (path, frequency) in [(&a, first), (&b, second)] {
			let (storage, mut l) = load(path);
			l.habits[0].frequency = frequency;
			storage.save(&l).unwrap();
		}
		server.settle(&[&a, &b]);
		let merged = load(&a).1;
		assert_eq!(merged, load(&b).1);
		assert!([first, second].contains(&merged.habits[0].frequency));
	}
}
#[test]
fn a_save_from_an_old_view_keeps_the_other_fields_that_changed_meanwhile() {
	let (_dir, path) = database();
	let load = || habits::store::Storage::load(Some(path.clone())).unwrap();
	let (first, mut a) = load();
	a.habits.push(Habit::new("a", "Read"));
	first.save(&a).unwrap();
	let (second, mut b) = load();
	b.habits[0].color = 3;
	second.save(&b).unwrap();
	a.habits[0].name = "Read more".into();
	first.save(&a).unwrap();
	let habit = &load().1.habits[0];
	assert_eq!((habit.name.as_str(), habit.color), ("Read more", 3));
}
#[test]
fn moving_a_row_changes_only_its_own_position() {
	let (_dir, path) = database();
	let load = || habits::store::Storage::load(Some(path.clone())).unwrap();
	let ids =
		|library: &Library| -> String { library.habits.iter().map(|h| h.id.as_str()).collect() };
	let (storage, mut l) = load();
	for id in ["a", "b", "c", "d", "e"] {
		l.habits.push(Habit::new(id, id));
	}
	storage.save(&l).unwrap();
	acknowledge(&path);
	let mut move_habit = |from: usize, to: usize, expected: &str| {
		let habit = l.habits.remove(from);
		l.habits.insert(to, habit);
		storage.save(&l).unwrap();
		assert_eq!(ids(&load().1), expected);
		let changed = pending(&path);
		acknowledge(&path);
		changed
	};
	assert_eq!(move_habit(0, 2, "bcade"), [r#"habits ["a"]"#]);
	assert_eq!(move_habit(4, 0, "ebcad"), [r#"habits ["e"]"#]);
	assert_eq!(move_habit(1, 4, "ecadb"), [r#"habits ["b"]"#]);
	// Between the same two rows until there is no room left.
	for _ in 0..15 {
		let changed = pending(&path);
		assert!(changed.is_empty());
		let habit = l.habits.pop().unwrap();
		l.habits.insert(1, habit);
		storage.save(&l).unwrap();
		assert_eq!(ids(&load().1), ids(&l));
		acknowledge(&path);
	}
	// Removing one leaves the others alone.
	let gone = l.habits.remove(2).id;
	storage.save(&l).unwrap();
	assert_eq!(pending(&path), [format!(r#"habits ["{gone}"]"#)]);
}
#[test]
fn an_order_set_in_an_old_view_leaves_rows_it_has_not_seen() {
	let (_dir, path) = database();
	let load = || habits::store::Storage::load(Some(path.clone())).unwrap();
	let (first, mut a) = load();
	for id in ["a", "b"] {
		a.habits.push(Habit::new(id, id));
	}
	first.save(&a).unwrap();
	let (second, mut b) = load();
	b.habits.push(Habit::new("c", "c"));
	second.save(&b).unwrap();
	a.habits.push(Habit::new("d", "d"));
	a.habits.swap(0, 1);
	first.save(&a).unwrap();
	let ids: String = load().1.habits.iter().map(|h| h.id.as_str()).collect();
	assert_eq!(ids, "bacd");
}
#[test]
fn a_received_habit_deletion_wins_over_unseen_child_rows() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let mut server = Server::default();
	let load = |path: &Path| habits::store::Storage::load(Some(path.to_owned())).unwrap();
	let mut l = Library::default();
	l.habits.push(Habit::new("a", "A"));
	task_db::write_document(&a, "habits", &l).unwrap();
	server.settle(&[&a, &b]);
	let (sa, mut la) = load(&a);
	let (sb, mut lb) = load(&b);
	let deleted = la.clone();
	la.habits.clear();
	sa.save(&la).unwrap();
	lb.habits[0].marks.insert(day(18), Mark::Yes);
	sb.save(&lb).unwrap();
	server.settle(&[&a, &b]);
	for path in [&a, &b] {
		assert!(load(path).1.habits.is_empty());
	}
	// Taking the deletion back shows the mark made meanwhile as well.
	sa.save(&deleted).unwrap();
	server.settle(&[&a, &b]);
	for path in [&a, &b] {
		assert_eq!(load(path).1.habits[0].marks[&day(18)], Mark::Yes);
	}
}

fn strict(raw: &Connection, table: &str) -> bool {
	raw.query_row(
		"SELECT strict FROM pragma_table_list WHERE schema='main' AND name=?1",
		[table],
		|r| r.get(0),
	)
	.unwrap()
}
/// Rebuilds every relational table as schema 14 made it: not `STRICT`, with
/// `BOOLEAN` columns and without the newer `CHECK`s.
fn loosen(raw: &Connection) {
	raw.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
	for table in TABLES {
		let columns = table
			.columns
			.iter()
			.enumerate()
			.map(|(i, (name, ty))| {
				let ty = ty.split(" CHECK").next().unwrap();
				format!(
					"{name} {ty}{}",
					if i < table.keys { " NOT NULL" } else { "" }
				)
			})
			.collect::<Vec<_>>()
			.join(",");
		let keys = table.columns[..table.keys]
			.iter()
			.map(|c| c.0)
			.collect::<Vec<_>>()
			.join(",");
		let names = table.names();
		raw.execute_batch(&format!(
			"CREATE TABLE loose({columns},PRIMARY KEY({keys}));
			 INSERT INTO loose SELECT {names} FROM {name}; DROP TABLE {name};
			 ALTER TABLE loose RENAME TO {name};",
			name = table.name
		))
		.unwrap();
		assert!(!strict(raw, table.name));
	}
	raw.execute_batch("PRAGMA foreign_keys=ON; PRAGMA user_version=14;")
		.unwrap();
}
#[test]
fn the_tables_refuse_values_of_the_wrong_type_or_shape() {
	let (_dir, path) = database();
	task_db::write_document(&path, "habits", &library()).unwrap();
	let raw = db(&path);
	for table in TABLES {
		assert!(strict(&raw, table.name), "{}", table.name);
	}
	for (statement, why) in [
		("UPDATE habits SET color='red'", "a color is a number"),
		("UPDATE habits SET archived=2", "a boolean is 0 or 1"),
		(
			"UPDATE habits SET measure_unit=NULL WHERE measure_present",
			"a measure has a unit",
		),
		(
			"UPDATE habits SET measure_days=7 WHERE NOT measure_present",
			"no measure, no days",
		),
		(
			"UPDATE habits SET frequency_days=2 WHERE frequency_kind='times_per_day'",
			"times a day has no days",
		),
		(
			"UPDATE habits SET frequency_kind='interval' WHERE frequency_kind='times_per_day'",
			"an interval has its days",
		),
		(
			"UPDATE habit_days SET repetitions=NULL WHERE mark='reps'",
			"reps have a count",
		),
		(
			"UPDATE habit_days SET repetitions=2 WHERE mark='yes'",
			"only reps have a count",
		),
	] {
		assert!(raw.execute(statement, []).is_err(), "{why}");
	}
	assert_eq!(
		without_ids(
			task_db::read_document::<Library>(&path, "habits")
				.unwrap()
				.unwrap()
		),
		library()
	);
}
#[test]
fn schema_14_tables_are_rebuilt_strict_with_their_rows_and_triggers() {
	let (_dir, path) = database();
	task_db::write_document(&path, "habits", &library()).unwrap();
	task_db::write_document(&path, "shared.task_work", &work()).unwrap();
	let raw = db(&path);
	let objects = |raw: &Connection| -> i64 {
		raw.query_row(
			"SELECT count(*) FROM sqlite_master WHERE type IN ('trigger','index') AND sql IS NOT NULL",
			[],
			|r| r.get(0),
		)
		.unwrap()
	};
	let (rows, triggers) = (all(&raw, None).unwrap(), objects(&raw));
	as_old_format(&raw);
	loosen(&raw);
	assert!(objects(&raw) < triggers);
	drop(raw);
	task_db::Database::open(&path).unwrap();
	let raw = db(&path);
	for table in TABLES {
		assert!(strict(&raw, table.name), "{}", table.name);
	}
	assert_eq!(all(&raw, None).unwrap(), rows);
	assert!(pending(&path).is_empty());
	assert_eq!(objects(&raw), triggers);
	assert!(
		raw.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
			.optional()
			.unwrap()
			.is_none()
	);
	// The triggers are back: a change is recorded for sync.
	raw.execute("UPDATE habits SET name='renamed' WHERE id='b'", [])
		.unwrap();
	assert_eq!(pending(&path), [r#"habits ["b"]"#]);
}
#[test]
fn a_value_that_does_not_fit_leaves_the_tables_loose_and_the_file_opening() {
	let (_dir, path) = database();
	task_db::write_document(&path, "habits", &library()).unwrap();
	let raw = db(&path);
	as_old_format(&raw);
	loosen(&raw);
	raw.execute("UPDATE habits SET archived=7 WHERE id='b'", [])
		.unwrap();
	drop(raw);
	task_db::Database::open(&path).unwrap();
	let raw = db(&path);
	for table in TABLES {
		assert!(!strict(&raw, table.name), "{}", table.name);
	}
	assert_eq!(
		raw.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
			.unwrap(),
		task_db::SCHEMA_VERSION
	);
}
/// A day with one logged entry, as each device saves it.
fn logged(path: &Path, at: (u32, u32), note: &str) {
	let (storage, mut library) = habits::store::Storage::load(Some(path.to_owned())).unwrap();
	let habit = library.habits.iter_mut().find(|h| h.id == "a").unwrap();
	let mut entries = habit
		.log
		.get(&day(18))
		.cloned()
		.unwrap_or_default()
		.happened;
	entries.push(LogEntry::new(NaiveTime::from_hms_opt(at.0, at.1, 0), None).with_note(note));
	habit
		.marks
		.insert(day(18), Mark::Reps(entries.len() as u32));
	habit.set_log(day(18), &entries, &[]);
	storage.save(&library).unwrap();
}
fn notes(path: &Path) -> Vec<String> {
	let library = habits::store::Storage::load(Some(path.to_owned()))
		.unwrap()
		.1;
	let habit = library.habits.iter().find(|h| h.id == "a").unwrap();
	habit.log[&day(18)]
		.happened
		.iter()
		.map(|e| e.note.clone())
		.collect()
}
#[test]
fn log_entries_added_on_two_devices_at_once_are_both_kept() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let mut server = Server::default();
	let mut l = Library::default();
	l.habits.push(Habit::new("a", "Water"));
	task_db::write_document(&a, "habits", &l).unwrap();
	logged(&a, (8, 0), "breakfast");
	server.settle(&[&a, &b]);
	// Both append the second entry of the day while offline.
	logged(&a, (12, 0), "lunch on A");
	logged(&b, (13, 0), "lunch on B");
	server.settle(&[&a, &b]);
	for path in [&a, &b] {
		assert_eq!(notes(path), ["breakfast", "lunch on A", "lunch on B"]);
	}
	// Removing the first entry leaves the others' rows alone.
	let (storage, mut library) = habits::store::Storage::load(Some(a.clone())).unwrap();
	let habit = &mut library.habits[0];
	let rest = habit.log[&day(18)].happened[1..].to_vec();
	habit.set_log(day(18), &rest, &[]);
	storage.save(&library).unwrap();
	let changed = pending(&a);
	let entries = changed
		.iter()
		.filter(|row| row.starts_with("habit_entries"));
	assert_eq!(entries.count(), 1);
	server.settle(&[&a, &b]);
	assert_eq!(notes(&b), ["lunch on A", "lunch on B"]);
}
#[test]
fn an_edited_log_entry_or_work_session_stays_the_same_row() {
	let (_dir, path) = database();
	let mut l = Library::default();
	l.habits.push(Habit::new("a", "Water"));
	task_db::write_document(&path, "habits", &l).unwrap();
	logged(&path, (8, 0), "breakfast");
	let start = DateTime::from_timestamp(1_000_000, 0).unwrap();
	let mut w = crate::task_work::WorkLog::default();
	w.start("2875".into(), "Write report".into(), None, start);
	w.stop("2875", start + chrono::Duration::minutes(30));
	task_db::write_document(&path, "shared.task_work", &w).unwrap();
	acknowledge(&path);
	// What the entry records changes, as the day's dialog changes it.
	let (storage, mut library) = habits::store::Storage::load(Some(path.clone())).unwrap();
	let habit = &mut library.habits[0];
	let mut dialog = crate::habit_edit::DayDialog::new(
		habit,
		day(18),
		crate::calendar::time_format::TimeFormat::TwentyFourHour,
	);
	dialog.edit(crate::habit_edit::Log::Happened, 0, |row| {
		row.time = "8:30".into();
		row.note = "a late breakfast".into();
	});
	dialog.record(&mut library).unwrap();
	storage.save(&library).unwrap();
	// And the session's start, as editing it in focus mode does.
	let mut w: crate::task_work::WorkLog = task_db::read_document(&path, "shared.task_work")
		.unwrap()
		.unwrap();
	w.sessions[0].started_at -= chrono::Duration::minutes(10);
	task_db::write_document(&path, "shared.task_work", &w).unwrap();
	let changed: Vec<String> = pending(&path)
		.into_iter()
		.filter(|row| row.starts_with("habit_entries") || row.starts_with("work_sessions"))
		.collect();
	assert_eq!(changed.len(), 2, "{changed:?}");
	let entries: i64 = db(&path)
		.query_row("SELECT count(*) FROM habit_entries", [], |r| r.get(0))
		.unwrap();
	assert_eq!(entries, 1);
	assert_eq!(notes(&path), ["a late breakfast"]);
}
#[test]
fn identical_entries_logged_on_two_devices_are_both_kept() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let mut server = Server::default();
	let mut l = Library::default();
	l.habits.push(Habit::new("a", "Water"));
	task_db::write_document(&a, "habits", &l).unwrap();
	server.settle(&[&a, &b]);
	logged(&a, (8, 0), "a glass");
	logged(&b, (8, 0), "a glass");
	server.settle(&[&a, &b]);
	for path in [&a, &b] {
		assert_eq!(notes(path), ["a glass", "a glass"]);
	}
}
#[test]
fn schema_11_log_entries_move_to_their_new_keys_and_unsent_ones_are_still_sent() {
	let (_dir, path) = database();
	task_db::write_document(&path, "habits", &library()).unwrap();
	let raw = db(&path);
	let expected = all(&raw, Some("habits")).unwrap();
	as_old_format(&raw);
	// Rebuild the schema 11 table from the current rows, as an old build left
	// it. One entry was edited and another deleted before the upgrade, unsent.
	raw.execute_batch(
		"CREATE TABLE habit_log_entries(habit_id TEXT NOT NULL,date TEXT NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('happened','resisted')),position INTEGER NOT NULL,at TEXT,amount INTEGER,note TEXT NOT NULL,PRIMARY KEY(habit_id,date,kind,position),FOREIGN KEY(habit_id,date) REFERENCES habit_days(habit_id,date) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED);
		 INSERT INTO habit_log_entries SELECT habit_id,date,kind,row_number() OVER (PARTITION BY habit_id,date,kind ORDER BY at,position) - 1,at,amount,note FROM habit_entries;
		 INSERT INTO zenosyne_relational_state SELECT 'habit_log_entries',json_array(habit_id,date,kind,position),'synced',0,0 FROM habit_log_entries;
		 DELETE FROM habit_entries;
		 UPDATE habit_log_entries SET note='edited' WHERE kind='resisted';
		 UPDATE zenosyne_relational_state SET dirty=1 WHERE row_key LIKE '%\"resisted\",0]';
		 INSERT INTO zenosyne_relational_state VALUES('habit_log_entries','[\"a\",\"2026-11-01\",\"happened\",9]','gone',1,1);
		 PRAGMA user_version=11;",
	)
	.unwrap();
	task_db::Database::open(&path).unwrap();
	assert!(!has_table(&raw, "habit_log_entries").unwrap());
	let entries = |rows: &Rows| -> Vec<(String, String)> {
		rows.iter()
			.filter(|((i, _), _)| TABLES[*i].name == "habit_entries")
			.map(|((_, key), row)| (key.clone(), row[7].as_str().unwrap().to_owned()))
			.collect()
	};
	let (before, after) = (
		entries(&expected),
		entries(&all(&raw, Some("habits")).unwrap()),
	);
	assert_eq!(after.len(), before.len());
	// The edited entry's content, and so its key, changed; the others kept theirs.
	let edited: Vec<_> = after
		.iter()
		.filter(|entry| !before.contains(entry))
		.collect();
	assert_eq!(edited.len(), 1);
	assert_eq!(edited[0].1, "edited");
	for (key, _) in &after {
		let unsent = changed_at(&path, "habit_entries", key) > Some(0);
		assert_eq!(unsent, *key == edited[0].0, "{key}");
	}
	// Reading and saving the migrated habits changes nothing.
	let (storage, library) = habits::store::Storage::load(Some(path.clone())).unwrap();
	storage.save(&library).unwrap();
	assert!(pending(&path).is_empty());
}

#[test]
fn config_saves_use_the_supplied_baseline_even_after_another_reader_refreshes() {
	let (_dir, path) = database();
	let mut initial = crate::config::Config::default();
	initial.brain_dump.set(day(1), "one".into());
	crate::settings::save(&path, &crate::config::Config::default(), &initial).unwrap();
	let stale = crate::settings::load::<crate::config::Config>(&path, |_| {})
		.unwrap()
		.value;
	let mut other = stale.clone();
	other.brain_dump.set(day(2), "two".into());
	crate::settings::save(&path, &stale, &other).unwrap();
	let _refreshed = crate::settings::load::<crate::config::Config>(&path, |_| {}).unwrap();
	let mut desired = stale.clone();
	desired.brain_dump.set(day(1), "edited".into());
	crate::settings::save(&path, &stale, &desired).unwrap();
	let actual = crate::settings::load::<crate::config::Config>(&path, |_| {})
		.unwrap()
		.value;
	assert_eq!(actual.brain_dump.get(day(1)), Some("edited"));
	assert_eq!(actual.brain_dump.get(day(2)), Some("two"));
}

#[test]
fn merged_work_rows_choose_the_latest_session_and_distraction_by_time() {
	let mut w = work();
	let mut later = w.sessions[0].clone();
	later.id = crate::task_work::new_id();
	later.started_at += chrono::Duration::seconds(10);
	later.task_key = "2876".into();
	w.sessions.insert(0, later);
	let mut later = w.distractions[0].clone();
	later.recorded_at += chrono::Duration::seconds(10);
	later.minutes = 30;
	w.distractions.insert(0, later);
	let rows = codec::encode("shared.task_work", &json!(w)).unwrap();
	let mut actual: crate::task_work::WorkLog =
		serde_json::from_value(codec::decode("shared.task_work", &rows).unwrap()).unwrap();
	assert_eq!(actual.active().unwrap().task_key, "2876");
	actual.undo_distraction("work/block");
	assert!(actual.distractions.iter().all(|d| d.minutes == 5));
}

#[test]
fn retiring_documents_with_old_triggers_is_not_taken_for_a_deletion() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("old.db");
	let raw = db(&path);
	raw.execute_batch(
		"CREATE TABLE documents(key TEXT PRIMARY KEY,value TEXT NOT NULL);
		 CREATE TABLE zenosyne_sync_control(singleton INTEGER PRIMARY KEY,projecting INTEGER NOT NULL,generation INTEGER NOT NULL);
		 INSERT INTO zenosyne_sync_control VALUES(1,0,0);
		 CREATE TABLE zenosyne_sync_edits(id TEXT PRIMARY KEY,document TEXT NOT NULL,before_json TEXT,after_json TEXT,clock INTEGER NOT NULL,uploaded INTEGER NOT NULL DEFAULT 0);
		 CREATE TRIGGER zenosyne_sync_delete AFTER DELETE ON documents WHEN OLD.key='habits' AND (SELECT projecting FROM zenosyne_sync_control)=0 BEGIN
		 INSERT INTO zenosyne_sync_edits VALUES('must-not-delete',OLD.key,OLD.value,NULL,2,0); END;
		 PRAGMA user_version=10;",
	)
	.unwrap();
	let l = library();
	let text = json!(l).to_string();
	raw.execute("INSERT INTO documents VALUES('habits',?1)", [&text])
		.unwrap();
	// One habit was renamed since the last time anything was sent.
	let mut sent = l.clone();
	sent.habits[0].name = "Before".into();
	raw.execute(
		"INSERT INTO zenosyne_sync_edits VALUES('original','habits',NULL,?1,1,1),('unsent','habits',?1,?2,2,0)",
		[json!(sent).to_string(), text],
	)
	.unwrap();
	drop(raw);
	task_db::Database::open(&path).unwrap();
	let mut server = Server::default();
	let history = vec![crate::database_sync::legacy::journal::Edit {
		id: "original".into(),
		document: "habits".into(),
		after: Some(json!(sent).to_string()),
		clock: 1,
		..Default::default()
	}];
	server.legacy = crate::database_sync::legacy::cells(history, None).unwrap();
	let (_dir, other) = database();
	server.settle(&[&path, &other]);
	for path in [&path, &other] {
		let habits = habits::store::Storage::load(Some(path.clone())).unwrap().1;
		assert_eq!(without_ids(habits), l);
	}
}

const TASK: &str = "2875093487120931";
const GOOGLE: &str = "tasks:one/task:abc";
/// Makes `GOOGLE` an alias of `TASK`, and the file schema 17 again, with
/// its work tables as they were.
fn as_schema_17_knowing_the_task(path: &Path) {
	let raw = db(path);
	as_old_format(&raw);
	old_work_tables(&raw);
	raw.execute_batch(&format!(
		"INSERT INTO tasks VALUES({TASK},'{{}}');
         INSERT INTO task_aliases VALUES('tasks:one','task:abc',{TASK});
         PRAGMA user_version=17;"
	))
	.unwrap();
}
/// Puts the work back in the tables schemas 11 to 18 kept it in, which kept
/// a task or block as one string, with its sync state.
fn old_work_tables(raw: &Connection) {
	raw.execute_batch(
		"CREATE TABLE task_work_sessions(id TEXT NOT NULL,task_key TEXT NOT NULL,task_title TEXT NOT NULL,block_key TEXT,started_at TEXT NOT NULL,stopped_at TEXT,position INTEGER NOT NULL,PRIMARY KEY(id)) STRICT;
         CREATE TABLE task_work_distractions(id TEXT NOT NULL,block_key TEXT NOT NULL,minutes INTEGER NOT NULL CHECK(minutes>=0),recorded_at TEXT NOT NULL,position INTEGER NOT NULL,PRIMARY KEY(id)) STRICT;
         INSERT INTO task_work_sessions SELECT id,coalesce(task_id||coalesce('/'||occurrence_id,''),task_calendar_id||'/'||task_event_id),task_title,block_calendar_id||'/'||block_event_id,started_at,stopped_at,position FROM work_sessions;
         INSERT INTO task_work_distractions SELECT id,block_calendar_id||'/'||block_event_id,minutes,recorded_at,position FROM work_distractions;
         DROP TABLE work_sessions; DROP TABLE work_distractions;
         UPDATE zenosyne_relational_state SET table_name='task_work_sessions' WHERE table_name='work_sessions';
         UPDATE zenosyne_relational_state SET table_name='task_work_distractions' WHERE table_name='work_distractions';",
	)
	.unwrap();
}
/// Which of `table`'s rows wait to be sent since before the upgrade, and which
/// of those are deleted.
fn unsent(path: &Path, table: &str) -> BTreeMap<String, bool> {
	db(path)
		.prepare(
			"SELECT row_key,max(life)%2=0 FROM zenosyne_sync_cells WHERE table_name=?1 GROUP BY row_key HAVING max(hlc)=2",
		)
		.unwrap()
		.query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))
		.unwrap()
		.collect::<rusqlite::Result<_>>()
		.unwrap()
}
/// Work on each shape of task and block a session can have, all of it done.
fn shapes() -> crate::task_work::WorkLog {
	let at = |minutes: i64| DateTime::from_timestamp(1_000_000 + minutes * 60, 0).unwrap();
	let mut w = crate::task_work::WorkLog::default();
	for (minutes, task, block) in [
		(0, "2875", Some("work/block")),
		(30, "2875/series_20261109T090000Z", None),
		// A task that had no ID, and is no task's alias.
		(60, "tasks:one/task:other", Some("work/block")),
	] {
		w.start(
			task.into(),
			"Write report".into(),
			block.map(Into::into),
			at(minutes),
		);
		w.stop_all(at(minutes + 20));
	}
	w.distractions.push(crate::task_work::Distraction::new(
		"work/block".into(),
		5,
		at(10),
	));
	w
}
#[test]
fn work_tasks_and_blocks_are_kept_in_their_parts() {
	let (_dir, path) = database();
	let log = shapes();
	task_db::write_document(&path, "shared.task_work", &log).unwrap();
	assert_eq!(work_log(&path), log);
	let raw = db(&path);
	type Parts = (
		Option<i64>,
		Option<String>,
		Option<String>,
		Option<String>,
		Option<String>,
		Option<String>,
	);
	let parts: Vec<Parts> = raw
		.prepare("SELECT task_id,occurrence_id,task_calendar_id,task_event_id,block_calendar_id,block_event_id FROM work_sessions ORDER BY started_at")
		.unwrap()
		.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
		.unwrap()
		.collect::<rusqlite::Result<_>>()
		.unwrap();
	let some = |text: &str| Some(text.to_owned());
	assert_eq!(
		parts,
		[
			(Some(2875), None, None, None, some("work"), some("block")),
			(
				Some(2875),
				some("series_20261109T090000Z"),
				None,
				None,
				None,
				None
			),
			(
				None,
				None,
				some("tasks:one"),
				some("task:other"),
				some("work"),
				some("block")
			),
		]
	);
	// A task or block in another shape is refused rather than stored.
	let at = DateTime::from_timestamp(2_000_000, 0).unwrap();
	let mut bad_task = log.clone();
	bad_task.start("task:deep".into(), "Deep work".into(), None, at);
	let mut bad_block = log.clone();
	bad_block.start("2875".into(), "Deep work".into(), Some("block".into()), at);
	let mut bad_distraction = log.clone();
	bad_distraction
		.distractions
		.push(crate::task_work::Distraction::new("block".into(), 5, at));
	for bad in [bad_task, bad_block, bad_distraction] {
		assert!(task_db::write_document(&path, "shared.task_work", &bad).is_err());
	}
	// So is a row whose parts disagree.
	for (statement, why) in [
		(
			"UPDATE work_sessions SET task_calendar_id='tasks:one',task_event_id='task:x' WHERE task_id IS NOT NULL",
			"a task ID and a Google identity",
		),
		(
			"UPDATE work_sessions SET task_event_id=NULL WHERE task_id IS NULL",
			"half a Google identity",
		),
		(
			"UPDATE work_sessions SET occurrence_id='x' WHERE task_id IS NULL",
			"an occurrence of no task",
		),
		(
			"UPDATE work_sessions SET block_event_id=NULL WHERE block_calendar_id IS NOT NULL",
			"half a block",
		),
	] {
		assert!(raw.execute(statement, []).is_err(), "{why}");
	}
	assert_eq!(work_log(&path), log);
}
#[test]
fn schema_18_work_moves_to_tables_that_keep_tasks_and_blocks_in_parts() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let log = shapes();
	task_db::write_document(&a, "shared.task_work", &log).unwrap();
	let raw = db(&a);
	as_old_format(&raw);
	// One session and a taken-back distraction were still to be sent.
	let first = json!([log.sessions[0].id]).to_string();
	raw.execute_batch(
		"INSERT INTO zenosyne_relational_state SELECT 'work_sessions',json_array(id),'t',0,0 FROM work_sessions;
		 INSERT INTO zenosyne_relational_state SELECT 'work_distractions',json_array(id),'t',0,0 FROM work_distractions;
		 INSERT INTO zenosyne_relational_state VALUES('work_distractions','[\"taken back\"]','t',1,1);",
	)
	.unwrap();
	raw.execute(
		"UPDATE zenosyne_relational_state SET dirty=1 WHERE row_key=?1",
		[&first],
	)
	.unwrap();
	old_work_tables(&raw);
	raw.execute_batch("PRAGMA user_version=18").unwrap();
	task_db::Database::open(&a).unwrap();
	assert_eq!(work_log(&a), log);
	assert_eq!(unsent(&a, "work_sessions"), [(first, false)].into());
	assert_eq!(
		unsent(&a, "work_distractions"),
		[(r#"["taken back"]"#.to_owned(), true)].into()
	);
	for old in ["task_work_sessions", "task_work_distractions"] {
		let left: i64 = raw
			.query_row(
				"SELECT count(*) FROM sqlite_master WHERE tbl_name=?1",
				[old],
				|r| r.get(0),
			)
			.unwrap();
		assert_eq!(left, 0, "{old} and its triggers are gone");
	}
	Server::default().settle(&[&a, &b]);
	assert_eq!(work_log(&b), log);
}
#[test]
fn a_work_row_that_fits_no_shape_fails_the_upgrade_and_leaves_the_file() {
	let (_dir, path) = database();
	task_db::write_document(&path, "shared.task_work", &shapes()).unwrap();
	let raw = db(&path);
	as_old_format(&raw);
	old_work_tables(&raw);
	raw.execute_batch(
		"UPDATE task_work_sessions SET task_key='task:deep' WHERE started_at=(SELECT min(started_at) FROM task_work_sessions);
         PRAGMA user_version=18;",
	)
	.unwrap();
	let Err(error) = task_db::Database::open(&path) else {
		panic!("the upgrade went ahead");
	};
	assert!(error.contains("task:deep"), "{error}");
	let version: i64 = raw
		.query_row("PRAGMA user_version", [], |r| r.get(0))
		.unwrap();
	assert_eq!(version, 18);
	let kept: i64 = raw
		.query_row("SELECT count(*) FROM task_work_sessions", [], |r| r.get(0))
		.unwrap();
	assert_eq!(kept, 3);
}
fn worked(key: &str, from: i64, to: i64) -> crate::task_work::Session {
	let at = |minutes: i64| DateTime::from_timestamp(1_000_000 + minutes * 60, 0).unwrap();
	crate::task_work::Session {
		id: String::new(),
		task_key: key.into(),
		task_title: "Write report".into(),
		block_key: Some("work/block".into()),
		started_at: at(from),
		stopped_at: Some(at(to)),
	}
}
fn work_log(path: &Path) -> crate::task_work::WorkLog {
	task_db::read_document(path, "shared.task_work")
		.unwrap()
		.unwrap()
}
#[test]
fn schema_17_work_under_a_google_identity_moves_to_the_task_id() {
	let (_dir, path) = database();
	let log = crate::task_work::WorkLog {
		sessions: vec![
			worked(TASK, 0, 10),
			// Before the task had its ID.
			worked(GOOGLE, 20, 50),
			// Moved by another device, which sent it here.
			worked(GOOGLE, 60, 65),
			worked(TASK, 60, 65),
			// No task has this identity.
			worked("tasks:one/task:other", 70, 80),
		],
		..Default::default()
	};
	task_db::write_document(&path, "shared.task_work", &log).unwrap();
	let raw = db(&path);
	let row = |s: &crate::task_work::Session| {
		json!([codec::session_id(&s.task_key, &json!(s.started_at), 0)]).to_string()
	};
	as_schema_17_knowing_the_task(&path);
	task_db::Database::open(&path).unwrap();
	let moved = work_log(&path);
	let mut expected = log.clone();
	expected.sessions.remove(2);
	for session in &mut expected.sessions[..3] {
		session.task_key = TASK.into();
	}
	assert_eq!(work_without_ids(moved.clone()), expected);
	assert_eq!(moved.seconds(TASK, chrono::Utc::now()), (10 + 30 + 5) * 60);
	// Both copies under the Google identity are deleted, to be sent, and so is
	// the session that moved.
	assert_eq!(
		unsent(&path, "work_sessions"),
		[
			(row(&log.sessions[1]), true),
			(row(&log.sessions[2]), true),
			(row(&expected.sessions[1]), false),
		]
		.into()
	);
	// The moved rows have the IDs that saving the work would give them.
	let keys = |rows: Rows| rows.into_keys().collect::<Vec<_>>();
	assert_eq!(
		keys(all(&raw, Some("shared.task_work")).unwrap()),
		keys(codec::encode("shared.task_work", &json!(moved)).unwrap())
	);
}
#[test]
fn devices_that_move_the_same_work_agree_and_others_receive_the_move() {
	let (_d1, a) = database();
	let (_d2, b) = database();
	let (_d3, c) = database();
	let log = crate::task_work::WorkLog {
		sessions: vec![worked(GOOGLE, 0, 30)],
		..Default::default()
	};
	let rows = codec::encode("shared.task_work", &json!(log)).unwrap();
	let rows = rows
		.into_iter()
		.map(|((i, _), row)| (i, row, false))
		.collect();
	let mut server = Server::default();
	server.legacy = crate::database_sync::legacy::cells(Vec::new(), Some(rows)).unwrap();
	// `a` and `b` have it from the server and upgrade; `c` is new, and does
	// not know the task.
	for path in [&a, &b] {
		task_db::write_document(path, "shared.task_work", &log).unwrap();
		as_schema_17_knowing_the_task(path);
		task_db::Database::open(path).unwrap();
	}
	server.settle(&[&a, &b, &c]);
	let mut expected = log.clone();
	expected.sessions[0].task_key = TASK.into();
	for path in [&a, &b, &c] {
		assert_eq!(work_without_ids(work_log(path)), expected);
	}
}

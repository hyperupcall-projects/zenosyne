use super::*;

#[test]
fn schema_8_retires_rendered_caches_and_preserves_sources_and_pending_edits() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("calendar.sqlite3");
	let mut db = Database::open(&path).unwrap();
	let mut snapshot = crate::calendar::sample_snapshot();
	snapshot.events.truncate(1);
	let confirmed = &snapshot.events[0];
	let mut old = serde_json::to_value(confirmed).unwrap();
	old["color"] = serde_json::json!([
		confirmed.color.r,
		confirmed.color.g,
		confirmed.color.b,
		confirmed.color.a
	]);
	let mut desired = confirmed.clone();
	desired.title = "Keep this pending edit".into();
	db.connection().execute_batch("CREATE TABLE calendar_months(month TEXT PRIMARY KEY,events TEXT NOT NULL); INSERT INTO calendar_months VALUES('2026-10','{\"events\":[]}'); INSERT INTO documents VALUES('calendar_task_snapshot','true'); INSERT INTO google_sync_calendars VALUES('primary','keep-token'); PRAGMA user_version=8;").unwrap();
	db.connection()
		.execute(
			"INSERT INTO google_sync_events VALUES(?1,?2,NULL,'a','b',0,?3)",
			params![confirmed.calendar_id, confirmed.id, old.to_string()],
		)
		.unwrap();
	db.connection()
		.execute(
			"INSERT INTO google_entities(calendar_id,event_id,event) VALUES(?1,?2,?3)",
			params![
				desired.calendar_id,
				desired.id,
				serde_json::to_string(&desired).unwrap()
			],
		)
		.unwrap();
	db.connection()
		.execute(
			"INSERT INTO google_sync_tasks VALUES('list','task',?1)",
			[
				serde_json::json!({"id":"task","title":"Confirmed task","status":"needsAction"})
					.to_string(),
			],
		)
		.unwrap();
	db.connection()
		.execute(
			"INSERT INTO google_id_map VALUES('local','remote','primary')",
			[],
		)
		.unwrap();
	drop(db);
	let mut upgraded = Database::open(&path).unwrap();
	let tx = upgraded.connection();
	assert_eq!(schema_version(tx).unwrap(), SCHEMA_VERSION);
	assert!(
		!tx.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='calendar_months')",
			[],
			|r| r.get::<_, bool>(0)
		)
		.unwrap()
	);
	assert_eq!(
		tx.query_row("SELECT sync_token FROM google_sync_calendars", [], |r| {
			r.get::<_, String>(0)
		})
		.unwrap(),
		"keep-token"
	);
	let json: String = tx
		.query_row("SELECT event FROM google_sync_events", [], |r| r.get(0))
		.unwrap();
	assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), *confirmed);
	let task: String = tx
		.query_row("SELECT event FROM google_task_records", [], |r| r.get(0))
		.unwrap();
	assert_eq!(
		serde_json::from_str::<Event>(&task).unwrap().title,
		"Confirmed task"
	);
	assert_eq!(
		tx.query_row("SELECT count(*) FROM google_id_map", [], |r| r
			.get::<_, i64>(0))
			.unwrap(),
		1
	);
	assert_eq!(
		crate::calendar::repository::event(&path, &desired.calendar_id, &desired.id)
			.unwrap()
			.unwrap()
			.title,
		desired.title
	);
}

#[test]
fn a_failed_calendar_upgrade_rolls_back_the_schema_and_source_rows() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("calendar.sqlite3");
	drop(Database::open(&path).unwrap());
	let db = Connection::open(&path).unwrap();
	db.execute_batch("CREATE TABLE calendar_months(month TEXT PRIMARY KEY,events TEXT NOT NULL);
            INSERT INTO google_sync_events VALUES('c','e',NULL,'a','b',0,'{\"color\":[1,0,0,1]}');
            CREATE TRIGGER fail_calendar_upgrade BEFORE UPDATE ON google_sync_events BEGIN SELECT RAISE(ABORT,'test failure'); END;
            PRAGMA user_version=8;").unwrap();
	drop(db);
	assert!(Database::open(&path).is_err());
	let db = Connection::open(&path).unwrap();
	assert_eq!(schema_version(&db).unwrap(), 8);
	assert!(
		db.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='calendar_months')",
			[],
			|r| r.get::<_, bool>(0)
		)
		.unwrap()
	);
	assert_eq!(
		db.query_row(
			"SELECT json_type(event,'$.color') FROM google_sync_events",
			[],
			|r| r.get::<_, String>(0)
		)
		.unwrap(),
		"array"
	);
}

#[test]
fn concurrent_opens_share_one_schema_setup() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("zenosyne.sqlite3");
	let threads: Vec<_> = (0..16)
		.map(|_| {
			let path = path.clone();
			std::thread::spawn(move || Database::open(&path).map(|_| ()))
		})
		.collect();
	for thread in threads {
		thread.join().unwrap().unwrap();
	}
	let db = Connection::open(&path).unwrap();
	assert_eq!(schema_version(&db).unwrap(), SCHEMA_VERSION);
	let mode: String = db
		.query_row("PRAGMA journal_mode", [], |r| r.get(0))
		.unwrap();
	assert_eq!(mode, "wal");
}

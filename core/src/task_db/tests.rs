use super::*;
fn path(label: &str) -> std::path::PathBuf {
	std::env::temp_dir()
		.join(format!(
			"tt-db-{label}-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		))
		.join("zenosyne.sqlite3")
}
fn event(id: &str) -> Event {
	let mut event = crate::calendar::sample_snapshot().events.remove(0);
	event.id = ids::event_id(id);
	event.calendar_id = "tasks:test".into();
	event.details = Default::default();
	event
}

#[test]
fn remote_confirmation_keeps_newer_desired_metadata_and_maps_the_local_identity() {
	let mut db = Database::open(Path::new(":memory:")).unwrap();
	let local = event("original-local");
	let mut wanted = TaskData {
		id: 123,
		metadata: Metadata::default(),
	};
	wanted.metadata.minutes = 45;
	db.save_desired(&local, &wanted).unwrap();
	let mut confirmed = wanted.clone();
	confirmed.metadata.minutes = 15;
	let mut remote = event("latest-remote");
	remote.details.description = crate::calendar::task_metadata::write("", &confirmed).unwrap();
	// Reading an older write's metadata must not adopt it as a new edit.
	assert_eq!(db.import_remote(&remote).unwrap(), confirmed);
	db.record_remote(&remote, &local.id).unwrap();
	assert_eq!(db.lookup(&local).unwrap(), Some(wanted));
	let mapping: (String, String) =
		db.0.query_row(
			"SELECT remote,calendar FROM google_id_map WHERE local='original-local'",
			[],
			|r| Ok((r.get(0)?, r.get(1)?)),
		)
		.unwrap();
	assert_eq!(mapping, ("latest-remote".into(), "tasks:test".into()));
	// Returning to the original ID retires the earlier mapping.
	db.record_remote(&local, &local.id).unwrap();
	let remote: String =
		db.0.query_row(
			"SELECT remote FROM google_id_map WHERE local='original-local'",
			[],
			|r| r.get(0),
		)
		.unwrap();
	assert_eq!(remote, "original-local");
}

#[test]
fn schema_6_adds_notes_metadata_and_sync_triggers() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("db.sqlite3");
	drop(Database::open(&path).unwrap());
	let db = Connection::open(&path).unwrap();
	db.execute_batch("DROP TABLE notes; PRAGMA user_version=6;")
		.unwrap();
	drop(db);
	let mut db = Database::open(&path).unwrap();
	let connection = db.connection();
	assert_eq!(schema_version(connection).unwrap(), SCHEMA_VERSION);
	connection
		.execute("INSERT INTO notes(id) VALUES('n1')", [])
		.unwrap();
	let pending = crate::database_sync::tests::pending(&path);
	assert_eq!(pending, ["notes [\"n1\"]"]);
	assert_eq!(
		crate::local_changes::read_from(connection).unwrap().notes,
		1
	);
}

#[test]
fn schema_7_installs_lazy_tables_and_triggers_on_open() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("db.sqlite3");
	drop(Database::open(&path).unwrap());
	let db = Connection::open(&path).unwrap();
	let objects = |db: &Connection| -> Vec<(String, String, Option<String>)> {
		db.prepare("SELECT type,name,sql FROM sqlite_master ORDER BY type,name")
			.unwrap()
			.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
			.unwrap()
			.collect::<Result<_, _>>()
			.unwrap()
	};
	let fresh_schema = objects(&db);
	// A version 7 device that has never used incremental sync or stored
	// sleep. Keep notes, which version 7 already created.
	db.execute_batch(
		"DROP TABLE google_sync_meta; DROP TABLE google_sync_calendars;
            DROP TABLE google_sync_windows; DROP TABLE google_sync_events;
            DROP TABLE google_sync_task_lists; DROP TABLE google_sync_tasks;
            DROP TABLE sleep_nights; PRAGMA user_version=7;",
	)
	.unwrap();
	drop(db);
	let mut database = Database::open(&path).unwrap();
	let db = database.connection();
	assert_eq!(schema_version(db).unwrap(), SCHEMA_VERSION);
	assert_eq!(objects(db), fresh_schema);
	db.execute(
		"INSERT INTO sleep_nights VALUES('app','n','2030-11-04','a','b','{}')",
		[],
	)
	.unwrap();
	assert_eq!(crate::local_changes::read_from(db).unwrap().sleep, 1);
	assert!(
		crate::database_sync::tests::pending(&path).is_empty(),
		"nights stay on the device"
	);
}

#[test]
fn schema_7_keeps_existing_lazy_data_and_reopening_is_a_noop() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("db.sqlite3");
	drop(Database::open(&path).unwrap());
	let db = Connection::open(&path).unwrap();
	db.execute_batch(
		"INSERT INTO google_sync_meta VALUES('account','me');
            INSERT INTO google_sync_calendars VALUES('app','token');
            INSERT INTO google_sync_windows VALUES('a','b');
            INSERT INTO google_sync_events VALUES('app','event',NULL,'a','b',0,'{}');
            INSERT INTO google_sync_task_lists VALUES('list','watermark');
            INSERT INTO google_sync_tasks VALUES('list','task','{}');
            INSERT INTO sleep_nights VALUES('app','night','2030-11-04','a','b','{}');
            INSERT INTO notes VALUES('note','rose','[]','[]');
            INSERT INTO documents VALUES('unknown','preserve me');
            PRAGMA user_version=7;",
	)
	.unwrap();
	drop(db);
	let pending = crate::database_sync::tests::pending(&path);
	let before = crate::database_migration::inspect(&path).unwrap();
	for _ in 0..2 {
		let mut database = Database::open(&path).unwrap();
		assert_eq!(
			schema_version(database.connection()).unwrap(),
			SCHEMA_VERSION
		);
		assert_eq!(crate::database_migration::inspect(&path).unwrap(), before);
		assert_eq!(crate::database_sync::tests::pending(&path), pending);
		let db = database.connection();
		let token: String = db
			.query_row("SELECT sync_token FROM google_sync_calendars", [], |r| {
				r.get(0)
			})
			.unwrap();
		assert_eq!(token, "token");
		let color: String = db
			.query_row("SELECT color FROM notes", [], |r| r.get(0))
			.unwrap();
		assert_eq!(color, "rose");
	}
}

#[test]
fn schema_8_failure_rolls_back_and_can_be_retried() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("db.sqlite3");
	drop(Database::open(&path).unwrap());
	let db = Connection::open(&path).unwrap();
	// A conflicting object makes index creation fail after setup has
	// already tried to create another table. Neither change may stick.
	db.execute_batch(
		"DROP TABLE google_sync_meta; DROP TABLE google_sync_events;
            CREATE VIEW google_sync_events AS SELECT 1;
            PRAGMA user_version=7;",
	)
	.unwrap();
	assert!(Database::open(&path).is_err());
	assert_eq!(schema_version(&db).unwrap(), 7);
	let created: bool = db
		.query_row(
			"SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='google_sync_meta')",
			[],
			|r| r.get(0),
		)
		.unwrap();
	assert!(!created);
	db.execute_batch("DROP VIEW google_sync_events").unwrap();
	drop(db);
	let mut database = Database::open(&path).unwrap();
	assert_eq!(
		schema_version(database.connection()).unwrap(),
		SCHEMA_VERSION
	);
}

#[test]
fn documents_round_trip_and_bad_contents_are_an_error() {
	let path = path("documents");
	assert_eq!(read_document::<String>(&path, "a").unwrap(), None);
	write_document(&path, "a", "first").unwrap();
	write_document(&path, "a", "second").unwrap();
	assert_eq!(
		read_document::<String>(&path, "a").unwrap().as_deref(),
		Some("second")
	);
	write_document_json(&path, "a", "not json").unwrap();
	assert_eq!(
		read_document::<String>(&path, "a").unwrap_err().kind(),
		io::ErrorKind::InvalidData
	);
	remove_document(&path, "a").unwrap();
	assert_eq!(read_document::<String>(&path, "a").unwrap(), None);
	std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
#[test]
fn schema_2_is_upgraded_keeping_its_tasks() {
	let path = path("schema-2-upgrade");
	Database::open(&path).unwrap();
	{
		// Put the file back as schema 2 left it: `tasks` with a unique
		// `legacy_key`, an alias pointing at it, and the old write queue.
		let db = Connection::open(&path).unwrap();
		db.execute_batch(
                "DROP TABLE task_aliases; DROP TABLE tasks; DROP TABLE google_entities;
                 CREATE TABLE tasks (id INTEGER PRIMARY KEY, metadata TEXT NOT NULL, legacy_key TEXT UNIQUE);
                 CREATE TABLE task_aliases (source TEXT PRIMARY KEY, task_id INTEGER NOT NULL REFERENCES tasks(id));
                 CREATE TABLE google_entities (id TEXT PRIMARY KEY, event TEXT, acknowledged_at TEXT, observed_at TEXT);
                 INSERT INTO tasks VALUES (100,'{}','old'),(101,'{}',NULL);
                 INSERT INTO task_aliases VALUES ('tasks:list/task:a',100),('cal/b',101),('no separator',101);
                 CREATE TABLE google_operations (id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, payload TEXT NOT NULL, entity TEXT NOT NULL, created_at TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, error TEXT, lease_until INTEGER NOT NULL DEFAULT 0, version INTEGER NOT NULL DEFAULT 1, dead_at TEXT);
                 CREATE TABLE google_operation_progress (operation_id INTEGER PRIMARY KEY REFERENCES google_operations(id) ON DELETE CASCADE, data TEXT NOT NULL);
                 PRAGMA user_version = 2;",
            )
            .unwrap();
	}
	let mut db = Database::open(&path).unwrap();
	let connection = db.connection();
	assert_eq!(schema_version(connection).unwrap(), SCHEMA_VERSION);
	let columns: Vec<String> = connection
		.prepare("SELECT name FROM pragma_table_info('tasks')")
		.unwrap()
		.query_map([], |r| r.get(0))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	assert_eq!(columns, ["id", "metadata"]);
	let aliases: Vec<(String, String, i64)> = connection
		.prepare(
			"SELECT a.calendar_id,a.event_id,t.id FROM task_aliases a JOIN tasks t ON t.id=a.task_id ORDER BY a.calendar_id",
		)
		.unwrap()
		.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	// Split at the separator; one without it could never be looked up.
	assert_eq!(
		aliases,
		[
			("cal".into(), "b".into(), 101),
			("tasks:list".into(), "task:a".into(), 100)
		]
	);
	let foreign_keys: bool = connection
		.query_row("PRAGMA foreign_keys", [], |r| r.get(0))
		.unwrap();
	assert!(foreign_keys);
	drop(db);
	std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
#[test]
fn upgrading_drops_the_old_write_queue_and_its_unsent_edits() {
	let path = path("queue-upgrade");
	Database::open(&path).unwrap();
	{
		// Put the file back as schema 3 left it: a queue holding one
		// unsent edit, and an edit Google had already confirmed.
		let db = Connection::open(&path).unwrap();
		db.execute_batch(
                "DROP TABLE google_entities;
                 CREATE TABLE google_entities (id TEXT PRIMARY KEY, event TEXT, acknowledged_at TEXT, observed_at TEXT);
                 CREATE TABLE google_operations (id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, payload TEXT NOT NULL, entity TEXT NOT NULL, created_at TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, error TEXT, lease_until INTEGER NOT NULL DEFAULT 0, version INTEGER NOT NULL DEFAULT 1, dead_at TEXT);
                 CREATE TABLE google_operation_progress (operation_id INTEGER PRIMARY KEY REFERENCES google_operations(id) ON DELETE CASCADE, data TEXT NOT NULL);
                 CREATE TRIGGER zenosyne_change_google_operations_insert AFTER INSERT ON google_operations BEGIN SELECT 1; END;
                 INSERT INTO google_operations(kind,payload,entity,created_at) VALUES('Edit event','{}','cal
unsent','now');
                 INSERT INTO google_entities(id,event,acknowledged_at) VALUES('cal
unsent','{}',NULL);
                 INSERT INTO google_entities(id,event,acknowledged_at) VALUES('cal
confirmed','{}','2026-01-01T00:00:00+00:00');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
	}
	let mut db = Database::open(&path).unwrap();
	let connection = db.connection();
	assert_eq!(schema_version(connection).unwrap(), SCHEMA_VERSION);
	let tables: i64 = connection
		.query_row(
			"SELECT count(*) FROM sqlite_master WHERE name LIKE 'google_operation%'",
			[],
			|r| r.get(0),
		)
		.unwrap();
	assert_eq!(tables, 0);
	let kept: Vec<String> = connection
		.prepare(
			"SELECT calendar_id||'/'||event_id FROM google_entities WHERE sending_since IS NULL",
		)
		.unwrap()
		.query_map([], |r| r.get(0))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	assert_eq!(kept, ["cal/confirmed"]);
	// The overlay's change triggers were rebuilt with its table.
	let triggers: i64 = connection
		.query_row(
			"SELECT count(*) FROM sqlite_master WHERE type='trigger' AND tbl_name='google_entities'",
			[],
			|r| r.get(0),
		)
		.unwrap();
	assert_eq!(triggers, 3);
	std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
#[cfg(unix)]
#[test]
fn the_database_is_readable_only_by_this_user() {
	use std::os::unix::fs::PermissionsExt;
	let path = path("private");
	std::fs::create_dir_all(path.parent().unwrap()).unwrap();
	std::fs::write(&path, b"").unwrap();
	std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
	Database::open(&path).unwrap();
	let mode = std::fs::metadata(&path).unwrap().permissions().mode();
	assert_eq!(mode & 0o777, 0o600);
	std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
#[test]
fn allocator_process() {
	let Some(path) = std::env::var_os("TT_TEST_DATABASE") else {
		return;
	};
	let worker = std::env::var("TT_TEST_WORKER").unwrap();
	let mut db = Database::open(Path::new(&path)).unwrap();
	for i in 0..20 {
		db.import(&event(&format!("{worker}-{i}"))).unwrap();
		db.import(&event("shared-task")).unwrap();
	}
}
#[test]
fn concurrent_processes_get_unique_ids_and_one_shared_mapping() {
	let path = path("concurrent");
	let children: Vec<_> = (0..4)
		.map(|worker| {
			std::process::Command::new(std::env::current_exe().unwrap())
				.args([
					"--exact",
					"task_db::tests::allocator_process",
					"--nocapture",
				])
				.env("TT_TEST_DATABASE", &path)
				.env("TT_TEST_WORKER", worker.to_string())
				.stdout(std::process::Stdio::null())
				.spawn()
				.unwrap()
		})
		.collect();
	for mut child in children {
		assert!(child.wait().unwrap().success());
	}
	let db = Database::open(&path).unwrap();
	let (count, min, max): (i64, i64, i64) =
		db.0.query_row("SELECT count(*),min(id),max(id) FROM tasks", [], |row| {
			Ok((row.get(0)?, row.get(1)?, row.get(2)?))
		})
		.unwrap();
	assert_eq!(count, 81);
	assert!(min >= 100 && max < (1_i64 << 62));
	let aliases: i64 =
		db.0.query_row("SELECT count(*) FROM task_aliases", [], |r| r.get(0))
			.unwrap();
	assert_eq!(aliases, 81, "all processes reuse the same shared task");
	std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

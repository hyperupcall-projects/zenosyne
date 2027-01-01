use super::*;

#[test]
fn schema_16_drops_what_nothing_reads() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("test.sqlite3");
	Database::open(&path).unwrap();
	{
		let db = Connection::open(&path).unwrap();
		db.execute_batch(
			"CREATE TABLE counter (value INTEGER);
                 CREATE TABLE google_task_backend_state (task_id INTEGER PRIMARY KEY, data TEXT NOT NULL);
                 INSERT INTO google_task_backend_state VALUES (123, '{}');
                 INSERT INTO caches VALUES ('routes', '[]');
                 INSERT INTO caches VALUES ('contacts', '{}');
                 PRAGMA user_version=16;",
		)
		.unwrap();
	}
	Database::open(&path).unwrap();
	let db = Connection::open(&path).unwrap();
	let tables: i64 = db
		.query_row(
			"SELECT count(*) FROM sqlite_master WHERE name IN ('counter','google_task_backend_state')",
			[],
			|r| r.get(0),
		)
		.unwrap();
	assert_eq!(tables, 0);
	let cached: Vec<String> = db
		.prepare("SELECT key FROM caches")
		.unwrap()
		.query_map([], |r| r.get(0))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	assert_eq!(cached, ["contacts"]);
}

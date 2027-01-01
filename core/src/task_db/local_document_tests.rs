use super::*;

#[test]
fn schema_15_moves_caches_and_device_state_out_of_the_shared_documents() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("test.sqlite3");
	Database::open(&path).unwrap();
	let moved = keys::CACHED
		.iter()
		.chain(&keys::DEVICE)
		.copied()
		.collect::<Vec<_>>();
	{
		// Put the rows back where schema 15 kept them.
		let db = Connection::open(&path).unwrap();
		for key in &moved {
			db.execute(
				"INSERT INTO documents VALUES(?1,?2)",
				params![key, format!("{{\"was\":\"{key}\"}}")],
			)
			.unwrap();
		}
		db.execute(
			"INSERT INTO documents VALUES('alarms','{\"alarms\":[]}')",
			[],
		)
		.unwrap();
		db.execute_batch("PRAGMA user_version=15;").unwrap();
	}
	Database::open(&path).unwrap();
	for key in &moved {
		let value: serde_json::Value = read_document(&path, key).unwrap().unwrap();
		assert_eq!(value["was"], *key);
	}
	let db = Connection::open(&path).unwrap();
	let left: Vec<String> = db
		.prepare("SELECT key FROM documents ORDER BY key")
		.unwrap()
		.query_map([], |r| r.get(0))
		.unwrap()
		.collect::<Result<_, _>>()
		.unwrap();
	assert_eq!(left, ["alarms"]);
	let count = |table: &str| -> i64 {
		db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
			.unwrap()
	};
	assert_eq!(count("caches"), keys::CACHED.len() as i64);
	assert_eq!(count("device_state"), keys::DEVICE.len() as i64);
	// Watchers see a change to a moved document as before.
	let before = crate::local_changes::read(&path).unwrap();
	write_document_json(&path, keys::SYNC_STATE, "{}").unwrap();
	remove_document(&path, keys::GOOGLE_DELETES).unwrap();
	let after = crate::local_changes::read(&path).unwrap();
	assert_eq!(after.calendar, before.calendar + 2);
	assert!(
		read_document::<serde_json::Value>(&path, keys::GOOGLE_DELETES)
			.unwrap()
			.is_none()
	);
}

//! This links core as an ordinary dependency, without cfg(test) or opt-in features.
zenosyne_core::init_test_storage!();

use zenosyne_core::{calendar, config, secrets, task_db};

#[cfg(target_os = "linux")]
#[path = "support/isolation.rs"]
mod fixture;

#[test]
fn default_storage_is_temporary() {
	assert!(
		config::isolated(),
		"integration tests must always be isolated"
	);
	let dirs = config::project_dirs().unwrap();
	let root = dirs.config_dir().parent().unwrap();
	assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
	assert!(
		root.file_name()
			.unwrap()
			.to_str()
			.unwrap()
			.starts_with("zenosyne-test-")
	);
	for path in [
		dirs.config_dir(),
		dirs.data_dir(),
		dirs.data_local_dir(),
		dirs.cache_dir(),
		dirs.state_dir().unwrap(),
	] {
		assert!(path.starts_with(root));
	}
	let database = task_db::path().unwrap();
	assert!(database.starts_with(root));
	assert!(config::config_path().unwrap().starts_with(root));
	assert!(secrets::path().unwrap().starts_with(root));
	assert_eq!(
		zenosyne_core::test_storage::runtime_dir().unwrap(),
		root.join("runtime")
	);
	task_db::write_document(&database, "isolation_probe", &"temporary").unwrap();
	assert_eq!(
		task_db::read_document::<String>(&database, "isolation_probe")
			.unwrap()
			.as_deref(),
		Some("temporary")
	);
	let title = "Inspect the synthetic Inbox";
	let task = calendar::operations::create_task(
		&config::CalendarSettings::default(),
		title,
		"",
		None,
		None,
	)
	.unwrap();
	assert_eq!(task.calendar_id, calendar::scheduled::LOCAL_INBOX);
	let db = rusqlite::Connection::open_with_flags(
		&database,
		rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
	)
	.unwrap();
	// The harness acknowledges writes locally and clears the sending marker.
	let saved: String = db
		.query_row(
			"SELECT event FROM google_entities WHERE calendar_id = ?1 AND event_id = ?2
			 AND acknowledged_at IS NOT NULL AND sending_since IS NULL",
			[&task.calendar_id, &task.id],
			|row| row.get(0),
		)
		.unwrap();
	let event: calendar::Event = serde_json::from_str(&saved).unwrap();
	assert_eq!(event.title, title);
	assert_eq!(calendar::operations::sending(), 0);
}

#[test]
#[cfg(target_os = "linux")]
fn default_writes_leave_existing_user_storage_untouched() {
	let profile = fixture::FakeProfile::new();
	let before = profile.snapshot();
	let binary = profile.path().join("relocated-core-test");
	let executable = std::env::current_exe().unwrap();
	if std::fs::hard_link(&executable, &binary).is_err() {
		std::fs::copy(executable, &binary).unwrap();
	}
	let output = profile
		.command(binary)
		.args(["--exact", "default_storage_is_temporary", "--nocapture"])
		.output()
		.unwrap();
	assert!(
		output.status.success(),
		"{}\n{}",
		String::from_utf8_lossy(&output.stdout),
		String::from_utf8_lossy(&output.stderr)
	);
	assert!(before == profile.snapshot(), "fake user profile changed");
}

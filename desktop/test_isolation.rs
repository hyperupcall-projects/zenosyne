#[path = "../core/tests/support/isolation.rs"]
mod fixture;

#[test]
fn relocated_inbox_tests_write_only_to_their_disposable_databases() {
	for (test, title) in [
		(
			"inbox::tests::a_manually_created_task_joins_the_inbox_pending_and_closes_the_popup",
			"File the receipt",
		),
		(
			"ui::inbox::tests::a_webextension_task_is_visible_in_the_inbox_on_ipc_delivery",
			"Read the release notes",
		),
	] {
		let profile = fixture::FakeProfile::new();
		let before = profile.snapshot();
		let binary = profile.path().join("relocated-desktop-test");
		let executable = std::env::current_exe().unwrap();
		if std::fs::hard_link(&executable, &binary).is_err() {
			std::fs::copy(executable, &binary).unwrap();
		}
		let output = profile
			.command(binary)
			.args(["--exact", test, "--nocapture"])
			.output()
			.unwrap();
		assert!(
			output.status.success(),
			"{test}: {}\n{}",
			String::from_utf8_lossy(&output.stdout),
			String::from_utf8_lossy(&output.stderr)
		);
		assert!(
			before == profile.snapshot(),
			"{test} changed the fake profile"
		);

		let roots: Vec<_> = std::fs::read_dir(profile.path().join("scratch"))
			.unwrap()
			.map(|entry| entry.unwrap().path())
			.filter(|path| path.join("data-local/zenosyne.sqlite3").is_file())
			.collect();
		assert_eq!(roots.len(), 1, "{test} must write to a disposable database");
		let db = rusqlite::Connection::open_with_flags(
			roots[0].join("data-local/zenosyne.sqlite3"),
			rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
		)
		.unwrap();
		let stored: String = db
			.query_row(
				"SELECT event FROM google_entities WHERE calendar_id = ?1
				 AND acknowledged_at IS NOT NULL AND sending_since IS NULL",
				[crate::calendar::scheduled::LOCAL_INBOX],
				|row| row.get(0),
			)
			.unwrap();
		let event: crate::calendar::Event = serde_json::from_str(&stored).unwrap();
		assert_eq!(event.title, title);
	}
}

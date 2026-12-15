# Test database isolation

Every automated test and manual smoke test must use disposable storage. Keep the
user's database, SQLite sidecars, legacy app directories, settings, and credentials
outside the test process's data paths. Keep Google and Turso sync off and use a
private runtime directory or socket for IPC so a test cannot send writes to the
running app. If isolation cannot be established, stop before opening or migrating
any app storage. Reproduce storage bugs with a fake profile populated with
synthetic data. Leave any existing fixture-looking tasks in the user's Inbox
alone unless the user explicitly authorizes cleanup.

## Fix the Inbox test leak

- Start with `a_webextension_task_is_visible_in_the_inbox_on_ipc_delivery` in
  `desktop/ui/inbox.rs` (`Read the release notes`) and
  `a_manually_created_task_joins_the_inbox_pending_and_closes_the_popup` in
  `desktop/inbox.rs` (`File the receipt`). Both call the real Inbox creation code,
  which reaches `task_db::open()` in `core/src/calendar/operations.rs`.
- Trace the failing launch through `task_db::path()` and `config::project_dirs()`.
  `core/src/config.rs` currently uses `cfg(test)` or the executable's Cargo build
  directory to select scratch storage. `cfg(test)` is scoped to the crate under
  test, so desktop, Dioxus, and integration tests can link core without it. Commit
  `ca6f8f2` repaired an earlier Cargo layout break. Reproduce the current escape
  against a fake profile before attributing it to that same cause.
- Make isolation explicit before the first config or database lookup. Pass a
  test-owned path where the code already supports one. For tests that exercise
  default paths, initialize a shared test storage mode from the harness and pass
  it to any child app process. Ensure it works under ordinary `cargo test`, on
  direct execution of a test binary, and when tests launch an app or native host.
  Test safety must not depend solely on the executable's location or a shell
  wrapper. Keep scratch directories alive until workers and children exit. Avoid
  changing process-wide environment variables from parallel test threads.
- Extend `core/tests/test_isolation.rs` and cover both desktop Inbox write paths.
  Use a fake user profile containing an existing SQLite database, settings, and
  any relevant legacy files. Assert that the expected records appear in the
  disposable database, the fake profile's files and directory entries remain
  unchanged, and tests use local responses or mocks for external writes. Run the
  focused regressions and the workspace tests with a disposable profile. Verify
  that a normal app launch still resolves its normal paths using a fake profile.

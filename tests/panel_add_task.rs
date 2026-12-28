zenosyne_core::init_test_storage!();

#[path = "../core/tests/support/isolation.rs"]
mod isolation_fixture;

use iced::{Size, widget::Id};
use iced_test::{Simulator, core::Settings};
use zenosyne::app::{EventMessage, SystemMessage};
use zenosyne::{
	app::{self, Message, Sidebar, State},
	calendar, inbox, panel,
};

fn native_reply(
	command: &mut std::process::Command,
	request: serde_json::Value,
) -> zenosyne::webextension::Reply {
	use std::io::{Cursor, Read, Write};
	use std::process::Stdio;

	let mut child = command
		.arg("webextension")
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.spawn()
		.unwrap();
	let request = serde_json::to_vec(&request).unwrap();
	let mut input = child.stdin.take().unwrap();
	input
		.write_all(&(request.len() as u32).to_ne_bytes())
		.unwrap();
	input.write_all(&request).unwrap();
	drop(input);
	let output = child.wait_with_output().unwrap();
	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let mut reader = Cursor::new(output.stdout);
	let mut length = [0; 4];
	reader.read_exact(&mut length).unwrap();
	assert_eq!(
		u32::from_ne_bytes(length) as usize,
		reader.get_ref().len() - 4
	);
	serde_json::from_reader(reader).unwrap()
}

#[test]
fn a_native_host_started_by_a_test_uses_disposable_storage() {
	let profile = isolation_fixture::FakeProfile::new();
	let before = profile.snapshot();
	let mut command = profile.command(env!("CARGO_BIN_EXE_zenosyne"));
	let title = "A native host fixture";
	let reply = native_reply(
		zenosyne_core::test_storage::inherit(&mut command),
		serde_json::json!({"command": "add-to-inbox", "title": title, "fetch": false}),
	);
	assert_eq!(reply.via.as_deref(), Some("direct"), "{reply:?}");
	let task = reply.task.unwrap();
	assert_eq!(task.title, title);
	let database = zenosyne::task_db::path().unwrap();
	let db =
		rusqlite::Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
			.unwrap();
	let stored: String = db
		.query_row(
			"SELECT event FROM google_entities WHERE event_id = ?1 AND acknowledged_at IS NOT NULL",
			[task.id],
			|row| row.get(0),
		)
		.unwrap();
	assert_eq!(
		serde_json::from_str::<calendar::Event>(&stored)
			.unwrap()
			.title,
		title
	);
	assert!(
		before == profile.snapshot(),
		"the native host changed the fake profile"
	);
}

#[test]
fn a_normal_native_host_launch_reads_the_profiles_settings() {
	let profile = isolation_fixture::FakeProfile::new();
	let reply = native_reply(
		&mut profile.command(env!("CARGO_BIN_EXE_zenosyne")),
		serde_json::json!({"command": "theme"}),
	);
	assert!(reply.ok, "{reply:?}");
	assert_eq!(reply.theme.unwrap().name, "Dark");
	assert!(
		profile
			.path()
			.join("profile/config/zenosyne/config.toml.imported")
			.is_file()
	);
}

#[test]
fn a_native_host_with_missing_test_storage_exits_before_opening_the_profile() {
	let profile = isolation_fixture::FakeProfile::new();
	let before = profile.snapshot();
	let output = profile
		.command(env!("CARGO_BIN_EXE_zenosyne"))
		.env("ZENOSYNE_TEST_STORAGE", profile.path().join("missing"))
		.arg("webextension")
		.output()
		.unwrap();
	assert!(!output.status.success());
	assert!(String::from_utf8_lossy(&output.stderr).contains("must point to storage"));
	assert!(
		before == profile.snapshot(),
		"the native host opened the fake profile"
	);
}

fn state(side: panel::Side, width: f32) -> State {
	let mut state = State::blank();
	state.sidebar = Some(Sidebar { width, side });
	state.main_window = Some(iced::window::Id::unique());
	state.main_size = Size::new(width + state.screen_margin_width(), 700.0);
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state
}

#[test]
fn panel_add_task_stays_at_the_bottom_and_keeps_its_size_when_panes_open() {
	for side in [panel::Side::Left, panel::Side::Right] {
		for width in [180.0, 200.0, 260.0] {
			let mut state = state(side, width);
			let mut ui = Simulator::with_size(
				Settings::default(),
				state.main_size,
				zenosyne::ui::view(&state),
			);
			let original = ui.find(Id::new("nav-more")).unwrap().bounds();
			let body = ui.find(Id::new("sidebar-body")).unwrap().bounds();
			assert!((original.y + original.height - (body.y + body.height)).abs() <= 2.0);
			drop(ui);

			// Task details, the block editor, then details beside the editor.
			for event in ["all-day", "standup", "lunch"] {
				let _ = app::update(
					&mut state,
					Message::Event(EventMessage::EventOpened(event.into())),
				);
				let mut ui = Simulator::with_size(
					Settings::default(),
					state.main_size,
					zenosyne::ui::view(&state),
				);
				assert_eq!(ui.find(Id::new("nav-more")).unwrap().bounds(), original);
			}
		}
	}
}

#[test]
fn panel_plus_opens_the_inbox_task_form() {
	let mut state = state(panel::Side::Left, 260.0);
	state
		.config
		.mobile
		.edit(zenosyne_core::quick_menu::Edit::ChooseWide(
			zenosyne_core::quick_menu::Slot::Right,
			zenosyne_core::quick_menu::Wide::Add,
		));
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.main_size,
		zenosyne::ui::view(&state),
	);
	ui.click(Id::new("panel-add-task")).unwrap();
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(
		messages
			.iter()
			.any(|message| matches!(message, Message::Inbox(inbox::Action::NewTask)))
	);
	for message in messages {
		let _ = app::update(&mut state, message);
	}
	assert!(state.inbox.draft.is_some());
}

#[test]
fn dock_editor_window_omits_the_application_body() {
	let mut state = State::blank();
	state.task_creation_window = true;
	let _ = app::update(&mut state, Message::Inbox(inbox::Action::NewTask));
	for width in [240.0, 480.0] {
		let mut ui = Simulator::with_size(
			Settings::default(),
			Size::new(width, 700.0),
			zenosyne::ui::view(&state),
		);
		assert!(ui.find(Id::new("application-body")).is_err());
	}
}

#[test]
fn dock_task_card_bottom_matches_the_dock_surface_at_short_and_tall_heights() {
	let mut state = State::blank();
	state.task_creation_window = true;
	let _ = app::update(&mut state, Message::Inbox(inbox::Action::NewTask));
	for height in [700.0, 1600.0] {
		let mut ui = Simulator::with_size(
			Settings::default(),
			Size::new(440.0, height),
			zenosyne::ui::view(&state),
		);
		let card = ui.find(Id::new("dock-task-card")).unwrap().bounds();
		assert!((card.y + card.height - height).abs() < 1.0, "{card:?}");
		if height == 1600.0 {
			assert!(card.y > 0.0);
		}
	}
}

#[test]
fn dock_map_input_region_covers_the_surface_and_returns_to_the_task_card() {
	let mut state = State::blank();
	state.task_creation_window = true;
	let _ = app::update(&mut state, Message::Inbox(inbox::Action::NewTask));
	for height in [700.0, 1600.0] {
		let size = Size::new(440.0, height);
		for map_open in [false, true, false] {
			// No browser is needed: this tests the Wayland input region
			// reported by the actual popover view, before events reach CEF.
			state.travel.map.active = map_open;
			let mut ui =
				Simulator::with_size(Settings::default(), size, zenosyne::ui::view(&state));
			let expected = if map_open {
				iced::Rectangle::with_size(size)
			} else {
				ui.find(Id::new("dock-task-card")).unwrap().bounds()
			};
			ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
				iced::time::Instant::now(),
			))]);
			assert!(
				ui.into_messages().any(|message| matches!(
					message, Message::System(SystemMessage::TaskPopoverBounds(bounds)) if bounds == expected
				)),
				"missing input bounds {expected:?} (map open: {map_open})"
			);
		}
	}
}

#[test]
fn panel_footer_shows_logs_beside_the_plus_and_opens_the_log() {
	let mut state = state(panel::Side::Left, 260.0);
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.main_size,
		zenosyne::ui::view(&state),
	);
	let status = ui.find(Id::new("activity-status")).unwrap().bounds();
	let more = ui.find(Id::new("nav-more")).unwrap().bounds();
	assert!(status.x + status.width <= more.x, "{status:?} {more:?}");
	assert!((status.y - more.y).abs() < 1.0);
	ui.click(Id::new("activity-status")).unwrap();
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert!(state.activity.open);

	state
		.activity
		.record("Synced 3 events and 24 tasks from Google", false);
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.main_size,
		zenosyne::ui::view(&state),
	);
	assert!(ui.find(Id::new("activity-log")).is_ok());
	assert!(ui.find("Synced 3 events and 24 tasks from Google").is_ok());
}

#[test]
fn loading_shows_in_the_footer_without_moving_the_view() {
	let mut state = state(panel::Side::Left, 340.0);
	let footer = |state: &State| {
		let mut ui = Simulator::with_size(
			Settings::default(),
			state.main_size,
			zenosyne::ui::view(state),
		);
		ui.find(Id::new("panel-footer")).unwrap().bounds()
	};
	let idle = footer(&state);
	state.calendar.sync = calendar::SyncState::Syncing;
	let _ = app::update(&mut state, Message::System(SystemMessage::ActivityTick));
	assert_eq!(state.activity.label(), "Loading...");
	assert_eq!(footer(&state), idle);
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.main_size,
		zenosyne::ui::view(&state),
	);
	assert!(ui.find("Loading...").is_ok());
}

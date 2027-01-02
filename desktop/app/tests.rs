use super::*;
use iced::futures::{StreamExt, executor::block_on};

#[derive(Debug)]
enum GeometryAction {
	Resize(Size),
	Min(Option<Size>),
	Max(Option<Size>),
	Open(window::Settings),
}

fn geometry_actions(task: Task<Message>) -> Vec<GeometryAction> {
	use iced_test::runtime::{Action, task, window::Action as WindowAction};
	block_on(async {
		let Some(mut stream) = task::into_stream(task) else {
			return Vec::new();
		};
		let mut actions = Vec::new();
		while let Some(action) = stream.next().await {
			match action {
				Action::Window(WindowAction::Resize(_, size)) => {
					actions.push(GeometryAction::Resize(size));
				}
				Action::Window(WindowAction::SetMinSize(_, size)) => {
					actions.push(GeometryAction::Min(size));
				}
				Action::Window(WindowAction::SetMaxSize(_, size)) => {
					actions.push(GeometryAction::Max(size));
				}
				Action::Window(WindowAction::GetMonitorSize(_, sender)) => {
					let _ = sender.send(None);
				}
				Action::Window(WindowAction::Open(id, settings, sender)) => {
					actions.push(GeometryAction::Open(settings));
					let _ = sender.send(id);
				}
				_ => {}
			}
		}
		actions
	})
}

fn flash(settings: config::Flash) -> Flash {
	Flash {
		window: window::Id::unique(),
		started: Instant::now(),
		settings,
	}
}

#[test]
fn choosing_an_event_opens_the_creation_pane_without_saving() {
	let mut state = State::blank();
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	let end = start + chrono::Duration::minutes(45);
	state.calendar.begin_draft("primary".into(), start, end);
	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			calendar::DraftKind::Event,
		)),
	);
	// The chooser hands over to the form that edits events.
	assert!(state.calendar.draft.is_none());
	assert!(state.details_pane_open);
	assert_eq!(
		state.calendar.open_event.as_deref(),
		Some(crate::inbox::NEW_EVENT_ID)
	);
	let draft = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!(draft.title, "");
	assert_eq!((draft.start, draft.end), (start, end));
	assert_eq!(draft.calendar_id, "primary");
	assert!(draft.editing_title && draft.meeting.can_manage);
	let _ = update(&mut state, Message::Event(EventMessage::EventClosed));
	assert!(state.calendar.edit_draft.is_none());
	assert!(state.calendar.detail_event.is_none());
	assert!(!state.details_pane_open);
}

#[test]
fn a_new_event_from_the_calendar_saves_through_the_edit_form() {
	let mut state = State::blank();
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	let end = start + chrono::Duration::minutes(45);
	state.calendar.begin_draft("primary".into(), start, end);
	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			calendar::DraftKind::Event,
		)),
	);

	// Checked the same way as an event that already exists.
	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditSaveRequested),
	);
	assert_eq!(state.calendar.error.as_deref(), Some("Enter a title"));
	assert!(!state.calendar.edit_draft.as_ref().unwrap().saving);

	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditTitleChanged("Planning".into())),
	);
	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditSaveRequested),
	);
	assert!(state.calendar.edit_draft.as_ref().unwrap().saving);

	// A refusal leaves the half-filled event open.
	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditCreated(Err("Offline".into()))),
	);
	assert_eq!(state.calendar.error.as_deref(), Some("Offline"));
	assert!(!state.calendar.edit_draft.as_ref().unwrap().saving);

	let event = calendar::Event::new("created", "primary", "Planning", start, end);
	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditCreated(Ok(Box::new(event)))),
	);
	assert!(state.calendar.open_event.is_none());
	assert!(state.calendar.edit_draft.is_none());
	assert!(state.calendar.detail_event.is_none());
	assert!(state.calendar.event("created").is_some());
}

#[test]
fn choosing_a_time_block_starts_the_block_write_instead_of_the_event_form() {
	let mut state = State::blank();
	state.config.calendar.app_calendar = Some("zenosyne".into());
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	let end = start + chrono::Duration::minutes(45);
	state.calendar.begin_draft("primary".into(), start, end);
	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			calendar::DraftKind::TimeBlock,
		)),
	);
	let draft = state.calendar.draft.as_ref().unwrap();
	assert_eq!(draft.kind, calendar::DraftKind::TimeBlock);
	assert_eq!(draft.calendar_id, "zenosyne");
	assert!(draft.saving, "the block write is already in flight");
	assert!(
		state.calendar.open_event.is_none(),
		"a time block is filled in after it is saved, not on the creation form"
	);
}

#[test]
fn a_saved_time_block_opens_its_details() {
	let mut state = State::blank();
	state.config.calendar.app_calendar = Some("zenosyne".into());
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	let end = start + chrono::Duration::minutes(45);
	let mut draft = calendar::Draft::new("zenosyne".into(), start, end);
	draft.kind = calendar::DraftKind::TimeBlock;
	draft.saving = true;
	state.calendar.draft = Some(draft);
	let block = calendar::Event {
		color: calendar::colors::TIME_BLOCK,
		..calendar::Event::new("block-1", "zenosyne", "Deep work", start, end)
	};
	let task = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftSaved(Ok(block))),
	);
	assert!(state.calendar.draft.is_none());
	let queued = messages(task);
	assert!(
		queued.iter().any(|message| matches!(
			message,
			Message::Event(EventMessage::EventOpened(id)) if id == "block-1"
		)),
		"a new block opens on its details"
	);
	assert!(
		!queued.iter().any(|message| matches!(
			message,
			Message::TimeBlocking(crate::timeblocking::Action::Plan(_))
		)),
		"a new block does not open the plan panel"
	);

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened("block-1".into())),
	);
	assert_eq!(state.calendar.open_event.as_deref(), Some("block-1"));
	assert!(state.calendar.edit_draft.is_some());
	assert!(state.timeblocking.block.is_none());
}

/// The messages a task resolves to, for asserting on what an update queued.
fn messages(task: Task<Message>) -> Vec<Message> {
	use iced_test::runtime::{Action, task};
	block_on(async {
		let Some(mut stream) = task::into_stream(task) else {
			return Vec::new();
		};
		let mut out = Vec::new();
		while let Some(action) = stream.next().await {
			if let Action::Output(value) = action {
				out.push(value);
			}
		}
		out
	})
}

#[test]
fn external_config_updates_live_state_and_cancels_pending_save() {
	let mut state = State::blank();
	state.save_queued = true;
	let mut external = state.config.clone();
	external.notepad.text = "edited outside the app".into();
	external.appearance.theme = "Ocean".into();
	external.calendar.day_end_hour = 3;
	let _ = update(
		&mut state,
		Message::System(SystemMessage::ConfigReloaded(external.clone())),
	);
	assert_eq!(state.config, external);
	assert_eq!(state.notepad.text(), "edited outside the app");
	assert!(!state.save_queued);
}

#[test]
fn own_save_echo_does_not_undo_newer_unsaved_edits() {
	let mut state = State::blank();
	let saved = state.disk_config.clone();
	state.config.notepad.text = "new unsaved text".into();
	state.save_queued = true;
	let _ = update(
		&mut state,
		Message::System(SystemMessage::ConfigReloaded(saved)),
	);
	assert_eq!(state.config.notepad.text, "new unsaved text");
	assert!(state.save_queued);
}

#[test]
fn a_synced_model_does_not_discard_a_pending_voice_provider_selection() {
	use crate::voice::{Action, InputSection, Provider};
	let mut state = State::blank();
	let _ = update(
		&mut state,
		Message::Inbox(crate::inbox::Action::Voice(Action::ProviderTab(
			InputSection::Voice,
			Provider::OpenRouter,
		))),
	);
	let mut incoming = state.disk_config.clone();
	incoming.voice.voice_openrouter_model = "owner/audio-model".into();
	let _ = update(
		&mut state,
		Message::System(SystemMessage::ConfigReloaded(incoming)),
	);
	assert_eq!(state.config.voice.voice_provider, Provider::OpenRouter);
	assert_eq!(
		state.config.voice.voice_openrouter_model,
		"owner/audio-model"
	);
	assert!(state.save_queued);

	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("settings.sqlite3");
	zenosyne_core::settings::save(&path, &state.disk_config, &state.config).unwrap();
	let saved = zenosyne_core::settings::load::<Config>(&path, |_| {})
		.unwrap()
		.value;
	assert_eq!(saved.voice.voice_provider, Provider::OpenRouter);
}

#[test]
fn the_window_icon_decodes() {
	assert!(window_icon().is_some(), "the embedded icon should decode");
}

#[test]
fn the_flash_fades_in_and_out_within_a_pulse() {
	let flash = flash(config::Flash {
		pulses: 1,
		pulse_ms: 1_000,
		peak_opacity: 1.0,
		..config::Flash::default()
	});

	let at = |millis| flash.alpha(flash.started + Duration::from_millis(millis));

	assert_eq!(at(0), Some(0.0));
	assert!(at(500).unwrap() > 0.99, "should peak mid-pulse");
	assert!(at(950).unwrap() < 0.05, "should fade back out");
}

#[test]
fn the_flash_reports_when_it_is_over() {
	let flash = flash(config::Flash {
		pulses: 2,
		pulse_ms: 500,
		..config::Flash::default()
	});

	let total = flash.settings.total_duration();
	assert_eq!(total, Duration::from_millis(1_000));

	assert!(
		flash
			.alpha(flash.started + total - Duration::from_millis(1))
			.is_some()
	);
	assert!(flash.alpha(flash.started + total).is_none());
}

#[test]
fn a_flash_configured_faster_than_the_safety_cap_is_slowed_down() {
	let flash = flash(config::Flash {
		pulses: 2,
		pulse_ms: 20,
		..config::Flash::default()
	});

	// The config asked for 50 pulses a second; it gets three.
	assert_eq!(
		flash.settings.total_duration(),
		config::Flash::MIN_PULSE * 2
	);
}

#[test]
fn the_flash_never_exceeds_the_configured_peak() {
	let flash = flash(config::Flash {
		pulses: 3,
		peak_opacity: 0.35,
		..config::Flash::default()
	});

	for millis in (0..3_000).step_by(7) {
		if let Some(alpha) = flash.alpha(flash.started + Duration::from_millis(millis)) {
			assert!((0.0..=0.35).contains(&alpha), "alpha {alpha} out of range");
		}
	}
}

#[test]
fn a_zero_opacity_flash_draws_nothing() {
	let flash = flash(config::Flash {
		peak_opacity: 0.0,
		..config::Flash::default()
	});

	assert_eq!(
		flash.alpha(flash.started + Duration::from_millis(100)),
		Some(0.0)
	);
}

#[test]
fn showing_tasks_is_remembered() {
	let mut state = State::blank();
	assert!(state.config.calendar.show_tasks);

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::ShowTasksToggled(false)),
	);

	assert!(!state.config.calendar.show_tasks);
	assert!(state.save_queued);
}

#[test]
fn the_notepad_keeps_what_was_written() {
	let mut state = State::blank();

	for letter in "milk".chars() {
		let _ = update(
			&mut state,
			Message::Notepad(NotepadMessage::NotepadEdited(editor::Action::Editor(
				text_editor::Action::Edit(text_editor::Edit::Insert(letter)),
			))),
		);
	}

	assert_eq!(state.config.notepad.text, "milk");
	assert!(state.save_queued);
}

#[test]
fn the_notepad_reads_its_markdown_on_the_view_tab() {
	let mut state = State::blank();
	state.set_notepad("# Groceries\n\n- **milk**");
	assert_eq!(state.notepad_tab, crate::notes::Tab::Edit);

	let edit_metrics = crate::ui::layout::Metrics::of(iced::Size::new(900.0, 700.0));
	let mut edit_ui = iced_test::Simulator::with_settings(
		iced_test::core::Settings::default(),
		iced::widget::container(crate::ui::notepad::view(&state, &edit_metrics))
			.width(900)
			.height(700),
	);
	assert!(edit_ui.find("View").is_ok());
	assert!(edit_ui.find("Edit").is_err());
	drop(edit_ui);

	let _ = update(
		&mut state,
		Message::Notepad(NotepadMessage::NotepadTab(crate::notes::Tab::View)),
	);
	assert_eq!(state.notepad_tab, crate::notes::Tab::View);

	let size = iced::Size::new(900.0, 700.0);
	let metrics = crate::ui::layout::Metrics::of(size);
	let mut ui = iced_test::Simulator::with_settings(
		iced_test::core::Settings::default(),
		iced::widget::container(crate::ui::notepad::view(&state, &metrics))
			.width(size.width)
			.height(size.height),
	);
	// Rich text has no selector, but a list item's marker does.
	ui.find("•").unwrap();
	assert!(ui.find("Edit").is_ok());
	assert!(ui.find("View").is_err());
	ui.click("Edit").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Notepad(NotepadMessage::NotepadTab(crate::notes::Tab::Edit))
	)));
}

#[test]
fn the_notepad_opens_on_what_was_written_last_time() {
	let mut config = Config::default();
	config.notepad.text = "remember the milk".to_owned();

	let state = State::new(config, Catalog::built_in());

	assert_eq!(state.notepad.text(), "remember the milk");
}

#[test]
fn a_bad_or_repeated_shortcut_is_refused_without_touching_the_desktop() {
	let mut state = State::blank();
	let action = panel::Action::ToggleVisibility;

	for input in ["nonsense", "super + f"] {
		let _ = update(
			&mut state,
			Message::Settings(SettingsMessage::ShortcutInputChanged(action, input.into())),
		);
		let _ = update(
			&mut state,
			Message::Settings(SettingsMessage::ShortcutAdded(action)),
		);

		let editor = &state.shortcut_editors[action.index()];
		assert!(!editor.busy, "{input:?} was sent to the desktop");
		assert!(matches!(editor.result, Some(Err(_))), "{input:?}");
	}
	assert_eq!(state.config.panel.toggle_visibility, ["Super+F"]);
}

#[test]
fn an_action_keeps_every_shortcut_that_was_applied() {
	let mut state = State::blank();
	let action = panel::Action::ToggleVisibility;
	let both = vec!["Super+J".to_owned(), "Super+F".to_owned()];

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::ShortcutsApplied(action, Ok(both.clone()))),
	);

	assert_eq!(state.config.panel.toggle_visibility, both);
	assert_eq!(
		state.config.panel.toggle_shape,
		panel::PanelConfig::default().toggle_shape
	);
	assert!(state.save_queued);

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::ShortcutsApplied(
			action,
			Err("taken".into()),
		)),
	);
	assert_eq!(state.config.panel.toggle_visibility, both);
}

#[test]
fn the_notepad_text_size_is_remembered() {
	let mut state = State::blank();
	assert_eq!(state.config.notepad.font_size, 100);

	let _ = update(
		&mut state,
		Message::Notepad(NotepadMessage::NotepadFontSizeChanged(10)),
	);
	assert_eq!(state.config.notepad.font_size, 110);

	let _ = update(
		&mut state,
		Message::Notepad(NotepadMessage::NotepadFontSizeChanged(-20)),
	);
	assert_eq!(state.config.notepad.font_size, 90);
	assert!(state.save_queued);
}

#[test]
fn the_notepad_text_size_stops_at_the_ends_of_its_range() {
	let mut state = State::blank();

	for _ in 0..40 {
		let _ = update(
			&mut state,
			Message::Notepad(NotepadMessage::NotepadFontSizeChanged(10)),
		);
	}
	assert_eq!(
		state.config.notepad.font_size,
		config::Notepad::MAX_FONT_SIZE
	);

	for _ in 0..40 {
		let _ = update(
			&mut state,
			Message::Notepad(NotepadMessage::NotepadFontSizeChanged(-10)),
		);
	}
	assert_eq!(
		state.config.notepad.font_size,
		config::Notepad::MIN_FONT_SIZE
	);
}

#[test]
fn the_notepad_is_a_tab_of_its_own() {
	let mut state = State::blank();

	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Notepad)),
	);
	assert_eq!(state.screen, Screen::Notepad);

	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Calendar)),
	);
	assert_eq!(state.screen, Screen::Calendar);
}

#[test]
fn the_clock_shortcuts_are_left_off_while_writing() {
	let mut state = State::blank();
	state.screen = Screen::Notepad;

	let space = key_message(
		&state,
		Key::Named(keyboard::key::Named::Space),
		keyboard::Modifiers::default(),
	);
	let reset = key_message(
		&state,
		Key::Character("r".into()),
		keyboard::Modifiers::default(),
	);

	assert!(space.is_none(), "a space would start the clock mid-word");
	assert!(reset.is_none(), "an r would reset the clock mid-word");

	// Escape still leaves the page.
	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);
	assert!(
		matches!(
			escape,
			Some(Message::Navigation(NavigationMessage::ScreenSelected(
				Screen::Calendar
			)))
		),
		"escape should leave the notepad"
	);
}

#[test]
fn a_space_on_the_calendar_only_silences_a_ringing_alarm() {
	let mut state = State::blank();
	let space = |state: &mut State| {
		key_message(
			state,
			Key::Named(keyboard::key::Named::Space),
			keyboard::Modifiers::default(),
		)
	};

	assert!(
		space(&mut state).is_none(),
		"there is no clock on the calendar for a space to start"
	);

	state.alarm_active = true;

	assert!(matches!(
		space(&mut state),
		Some(Message::System(SystemMessage::Dismiss))
	));
}

#[test]
fn changing_the_end_of_day_moves_the_day_in_view() {
	let mut state = State::blank();
	assert_eq!(state.config.calendar.day_end_hour, 0);

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::CalendarDayEndChanged(3)),
	);

	assert_eq!(state.config.calendar.day_end_hour, 3);
	assert!(state.save_queued);
	// The day in view is recomputed from the new boundary, not left on the
	// date the old one produced.
	assert_eq!(state.calendar.day, calendar::day_at(crate::clock::now(), 3));
}

#[test]
fn an_out_of_range_end_of_day_is_clamped() {
	let mut state = State::blank();

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::CalendarDayEndChanged(99)),
	);

	assert_eq!(
		state.config.calendar.day_end_hour,
		config::CalendarSettings::MAX_DAY_END_HOUR
	);
}

#[test]
fn picking_a_task_color_recolors_the_list_and_its_events() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());

	// The sample uses a shortened id; a real task list is `tasks:<list>`.
	state.calendar.calendars[2].id = "tasks:list".into();
	let deep = state
		.calendar
		.events
		.iter_mut()
		.find(|event| event.id == "deep")
		.unwrap();
	deep.calendar_id = "tasks:list".into();

	let red = iced::Color::from_rgb8(0xDC, 0x21, 0x27);
	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::TaskColorPicked(
			"tasks:list".into(),
			Some(red),
		)),
	);

	assert_eq!(state.config.calendar.task_color("tasks:list"), Some(red));
	assert!(state.save_queued);
	assert_eq!(state.calendar.calendars[2].color, red);
	assert_eq!(
		state
			.calendar
			.event("deep")
			.unwrap()
			.display_color(&state.config.calendar, &state.calendar.calendars),
		red,
		"the task's own chip should follow the list color"
	);

	// Resetting has to repaint the chip, not just forget the override.
	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::TaskColorPicked("tasks:list".into(), None)),
	);
	assert_eq!(state.config.calendar.task_color("tasks:list"), None);
	assert_eq!(
		state
			.calendar
			.event("deep")
			.unwrap()
			.display_color(&state.config.calendar, &state.calendar.calendars),
		calendar::colors::TASK
	);
}

#[test]
fn the_task_color_editor_opens_and_closes() {
	let mut state = State::blank();

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::SourceColorEditorToggled(
			"tasks:list".into(),
		)),
	);
	assert_eq!(state.calendar.color_editor.as_deref(), Some("tasks:list"));

	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::SourceColorEditorToggled(
			"tasks:list".into(),
		)),
	);
	assert_eq!(state.calendar.color_editor, None);
}

#[test]
fn the_window_opens_at_two_thirds_of_the_monitor() {
	assert_eq!(launch_width(1920.0), 1280.0);
	assert_eq!(launch_width(3840.0), 2560.0);
	// A tiny monitor must not fold the layout below its minimum.
	assert_eq!(launch_width(120.0), MIN_SIZE.width);
}

#[test]
fn the_panel_window_is_pinned_to_its_width() {
	let panel = panel::PanelConfig {
		width: 200,
		..Default::default()
	};
	let settings = sidebar_settings(&panel, &config::ViewSettings::default());

	// The width is fixed from both sides, so the compositor cannot stretch
	// the strip, but the height is free to fill the screen.
	assert_eq!(settings.min_size.unwrap().width, 216.0);
	assert_eq!(settings.max_size.unwrap().width, 216.0);
	assert!(settings.min_size.unwrap().height < settings.max_size.unwrap().height);
	assert!(!settings.decorations);
	assert!(settings.transparent);
	assert_eq!(settings.level, window::Level::AlwaysOnTop);
	assert_eq!(settings.platform_specific.application_id, APPLICATION_ID);
}

#[test]
fn range_width_fits_beside_the_day_panel() {
	let mut state = State::blank();
	state.config.calendar.weekly_days = 7;
	state.config.calendar.weekly_day_width = 100;
	assert_eq!(state.weekly_window_width(), 716.0);
	state.config.calendar.weekly_days = 8;
	state.config.calendar.weekly_day_width = 220;
	assert_eq!(state.weekly_window_width(), 1776.0);
	state.sidebar = Some(Sidebar {
		width: 200.0,
		side: panel::Side::Left,
	});
	assert_eq!(state.weekly_window_width(), 1792.0);
	state.monitor_size = Some(Size::new(1200.0, 900.0));
	assert_eq!(state.weekly_window_width(), 984.0);
	state.monitor_size = Some(Size::new(f32::NAN, 900.0));
	assert_eq!(state.weekly_window_width(), 1792.0);
	state.sidebar = None;
	state.monitor_size = None;
	state.config.window.width = 3000.0;
	assert_eq!(state.weekly_window_width(), 3000.0);
}

#[test]
fn explicit_range_widths_are_independent_of_day_width() {
	let mut state = State::blank();
	state.config.views.calendar_width = Some(1500.0);
	state.config.views.calendar_week_width = Some(900.0);
	state.config.views.calendar_month_width = Some(1100.0);
	state.view = CalendarView::Week;
	assert_eq!(state.weekly_window_width(), 900.0);
	state.view = CalendarView::Month;
	assert_eq!(state.weekly_window_width(), 1100.0);
	assert_eq!(state.calendar_width(), 1500.0);
}

#[test]
fn day_width_changes_keep_fixed_panel_constraints_with_a_range_open() {
	let mut state = State::blank();
	state.main_window = Some(window::Id::unique());
	state.sidebar = Some(Sidebar {
		width: 200.0,
		side: panel::Side::Left,
	});
	state.main_size = Size::new(216.0, 900.0);
	let _ = geometry_actions(update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
	));
	let actions = geometry_actions(update(
		&mut state,
		Message::Settings(SettingsMessage::CalendarWidthChanged(300.0)),
	));
	assert!(matches!(actions.as_slice(), [GeometryAction::Max(None),
        GeometryAction::Min(Some(min)), GeometryAction::Resize(size), GeometryAction::Max(Some(max))]
        if min.width == 316.0 && size.width == 316.0 && max.width == 316.0));
}

#[test]
fn plan_day_floats_and_returns_to_do_without_resizing_the_panel() {
	let mut state = State::blank();
	let main = window::Id::unique();
	state.main_window = Some(main);
	state.main_size = Size::new(328.0, 900.0);
	let actions = geometry_actions(update(
		&mut state,
		Message::Navigation(NavigationMessage::PlanDaySelected),
	));
	assert!(
		matches!(actions.as_slice(), [GeometryAction::Open(settings)]
        if !settings.decorations && settings.size.width == state.calendar_width())
	);
	let floating = state.editor_window.expect("day calendar window");
	assert_ne!(floating, main);
	assert_eq!(state.main_size, Size::new(328.0, 900.0));
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::PlanTabSelected(PlanTab::Inbox)),
	);
	assert_eq!(state.editor_window, Some(floating));
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Calendar)),
	);
	assert!(!state.day_plan_active());
	assert!(state.editor_window.is_none());
	assert_eq!(state.main_size, Size::new(328.0, 900.0));
}

#[test]
fn range_views_float_without_resizing_the_day_panel() {
	for monthly in [false, true] {
		let mut state = State::blank();
		let main = window::Id::unique();
		state.main_window = Some(main);
		state.sidebar = Some(Sidebar {
			width: 200.0,
			side: panel::Side::Left,
		});
		state.main_size = Size::new(216.0, 900.0);
		let day = state.calendar.day;
		let actions = geometry_actions(update(
			&mut state,
			if monthly {
				Message::Calendar(CalendarMessage::CalendarMonthViewSelected)
			} else {
				Message::Calendar(CalendarMessage::CalendarModeSelected(true))
			},
		));
		assert!(
			matches!(actions.as_slice(), [GeometryAction::Open(settings)]
            if !settings.decorations && settings.size.width > 216.0)
		);
		let floating = state.editor_window.unwrap();
		assert_ne!(floating, main);
		assert_eq!(state.main_size, Size::new(216.0, 900.0));
		assert_eq!(state.calendar.day, day);
		let saved_width = state.config.window.width;
		let _ = update(
			&mut state,
			Message::System(SystemMessage::WindowResized(
				floating,
				Size::new(1000.0, 800.0),
			)),
		);
		assert_eq!(state.config.window.width, saved_width);
		let actions = geometry_actions(update(
			&mut state,
			Message::Calendar(CalendarMessage::CalendarModeSelected(false)),
		));
		assert!(actions.is_empty());
		assert!(state.editor_window.is_none());
		assert_eq!(state.main_window, Some(main));
		assert_eq!(state.main_size, Size::new(216.0, 900.0));
	}
}

#[test]
fn range_surface_survives_escape_and_hides_with_the_panel() {
	let mut state = State::blank();
	state.main_window = Some(window::Id::unique());
	let _ = geometry_actions(update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
	));
	let floating = state.editor_window.unwrap();
	let _ = geometry_actions(update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthViewSelected),
	));
	assert_eq!(state.editor_window, Some(floating));
	assert!(state.monthly());
	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);
	assert!(escape.is_none());
	assert!(state.range_view_active());
	assert_eq!(state.editor_window, Some(floating));
	state.panel_expected_close = true;
	let _ = update(&mut state, Message::Calendar(CalendarMessage::CalendarTick));
	assert!(state.editor_window.is_none());
}

#[test]
fn overview_refreshes_and_follows_today_on_other_panel_tabs() {
	for screen in [
		Screen::Inbox,
		Screen::Overdue,
		Screen::Life,
		Screen::Notepad,
		Screen::Travel,
		Screen::Habits,
		Screen::Notes,
		Screen::BrainDump,
		Screen::Settings,
	] {
		for monthly in [false, true] {
			let mut state = State::blank();
			state.screen = screen;
			state.view = if monthly {
				CalendarView::Month
			} else {
				CalendarView::Week
			};
			let today =
				calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
			state.week_anchor = today - chrono::Duration::days(1);
			state.calendar.follow_today = true;
			let _ = update(&mut state, Message::Calendar(CalendarMessage::CalendarTick));
			assert_eq!(state.week_anchor, today);
			assert_eq!(state.screen, screen);
			state.calendar.connection = Connection::SignedIn;
			let _ = update(
				&mut state,
				Message::Calendar(CalendarMessage::CalendarSyncRequested),
			);
			assert_eq!(state.calendar.sync, SyncState::Syncing);
			assert!(state.range_view_active());
		}
	}
}

#[test]
fn closing_the_range_surface_keeps_the_overview_toggle_enabled() {
	let mut state = State::blank();
	let main = window::Id::unique();
	state.main_window = Some(main);
	let _ = geometry_actions(update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthViewSelected),
	));
	let floating = state.editor_window.unwrap();
	let _ = update(
		&mut state,
		Message::System(SystemMessage::WindowClosed(floating)),
	);
	assert!(state.range_view_active());
	assert!(state.monthly());
	assert!(state.editor_window.is_some());
	assert_ne!(state.editor_window, Some(floating));
	assert_eq!(state.main_window, Some(main));
}

#[test]
fn the_panel_does_not_widen_to_the_default_fraction() {
	let mut state = State::blank();
	let id = window::Id::unique();
	state.main_window = Some(id);
	state.sidebar = Some(Sidebar {
		width: 200.0,
		side: panel::Side::Left,
	});

	let before = state.config.window.width;
	let _ = update(
		&mut state,
		Message::System(SystemMessage::MonitorSized(
			id,
			Some(Size::new(1920.0, 1080.0)),
		)),
	);

	// The main window would have adopted `launch_width` (1280px) here; the
	// panel keeps the width it was told to.
	assert_eq!(state.config.window.width, before);
}

#[test]
fn the_panel_does_not_write_its_geometry_over_the_window() {
	let mut state = State::blank();
	let id = window::Id::unique();
	state.main_window = Some(id);
	state.sidebar = Some(Sidebar {
		width: 200.0,
		side: panel::Side::Left,
	});

	let before = state.config.window.clone();
	let _ = update(
		&mut state,
		Message::System(SystemMessage::WindowResized(id, Size::new(200.0, 1080.0))),
	);

	assert_eq!(
		state.config.window, before,
		"the panel must leave the saved window alone"
	);
}

#[test]
fn a_main_window_still_remembers_its_own_size() {
	let mut state = State::blank();
	let id = window::Id::unique();
	state.main_window = Some(id);

	let _ = update(
		&mut state,
		Message::System(SystemMessage::WindowResized(id, Size::new(640.0, 480.0))),
	);

	assert_eq!(state.config.window.width, 640.0);
	assert_eq!(state.config.window.height, 480.0);
}

#[test]
fn opening_an_event_in_the_top_half_puts_the_details_below() {
	let mut state = State::blank();
	ui::calendar::record_pointer(20.0, 500.0);

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);

	assert_eq!(state.calendar.open_event.as_deref(), Some("standup"));
	assert!(state.calendar.details_below);
}

#[test]
fn opening_an_event_seeds_the_inline_editor() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);

	let draft = state
		.calendar
		.edit_draft
		.as_ref()
		.expect("the details pane edits the event in place");
	assert_eq!(draft.id, "standup");
	assert_eq!(draft.title, "Standup");
	assert_eq!(draft.rule.repeat, crate::recurrence::RepeatMode::Never);
}

#[test]
fn event_project_changes_are_staged_and_cancelled_without_changing_the_event() {
	use calendar::projects::Action;
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let ids: Vec<_> = state
		.config
		.projects
		.items
		.iter()
		.take(2)
		.map(|p| p.id)
		.collect();
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);
	for id in [ids[0], ids[1], ids[0], u64::MAX] {
		let _ = update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditProjects(Action::Add(id))),
		);
	}
	let mut expected = ids.clone();
	expected.sort_unstable();
	assert_eq!(
		state.calendar.edit_draft.as_ref().unwrap().projects.ids,
		expected
	);
	assert!(
		state
			.calendar
			.event("standup")
			.unwrap()
			.details
			.projects
			.is_empty()
	);
	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditProjects(Action::Remove(ids[0]))),
	);
	assert_eq!(
		state.calendar.edit_draft.as_ref().unwrap().projects.ids,
		vec![ids[1]]
	);
	let _ = update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditCancelled),
	);
	assert!(state.calendar.edit_draft.is_none());
	assert!(
		state
			.calendar
			.event("standup")
			.unwrap()
			.details
			.projects
			.is_empty()
	);
}

#[test]
fn opening_an_event_in_the_bottom_half_keeps_the_details_on_top() {
	let mut state = State::blank();
	ui::calendar::record_pointer(480.0, 500.0);

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened("lunch".into())),
	);

	assert_eq!(state.calendar.open_event.as_deref(), Some("lunch"));
	assert!(!state.calendar.details_below);
}

#[test]
fn editors_leave_the_main_window_geometry_unchanged_on_every_destination() {
	for screen in [
		Screen::Calendar,
		Screen::Inbox,
		Screen::Overdue,
		Screen::Triaged,
		Screen::Backlog,
		Screen::Habits,
	] {
		for sidebar in [false, true] {
			for block in [false, true] {
				let mut state = State::blank();
				state.screen = screen;
				state.sidebar = sidebar.then_some(Sidebar {
					width: 200.0,
					side: panel::Side::Left,
				});
				let main = window::Id::unique();
				state.main_window = Some(main);
				state.main_size = Size::new(216.0, 900.0);
				state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
				let task = if block {
					assert!(
						geometry_actions(crate::timeblocking::open(&mut state, "standup".into()))
							.is_empty()
					);
					update(&mut state, Message::Calendar(CalendarMessage::CalendarTick))
				} else {
					update(
						&mut state,
						Message::Event(EventMessage::EventOpened("standup".into())),
					)
				};
				let actions = geometry_actions(task);
				assert!(
					matches!(actions.as_slice(), [GeometryAction::Open(settings)]
            if settings.level == window::Level::AlwaysOnTop && !settings.decorations)
				);
				let editor = state.editor_window.expect("an independent editor window");
				assert_ne!(editor, main);
				assert_eq!(state.main_window, Some(main));
				assert_eq!(state.main_size, Size::new(216.0, 900.0));
				let escape = key_message(
					&state,
					Key::Named(keyboard::key::Named::Escape),
					keyboard::Modifiers::default(),
				)
				.unwrap();
				let actions = geometry_actions(update(&mut state, escape));
				if state.day_plan_active() {
					assert!(matches!(actions.as_slice(), [GeometryAction::Resize(size)]
                        if size.width == state.calendar_width()));
					assert_eq!(state.editor_window, Some(editor));
				} else {
					assert!(actions.is_empty());
					assert!(state.editor_window.is_none());
				}
				assert!(state.calendar.open_event.is_none());
				assert!(state.timeblocking.block.is_none());
				// A delayed opened notification cannot replace the main window.
				let _ = update(
					&mut state,
					Message::System(SystemMessage::EditorWindowOpened(editor)),
				);
				assert_eq!(state.main_window, Some(main));
			}
		}
	}
}

#[test]
fn escape_closes_an_open_contact_before_leaving_people() {
	let mut state = State::blank();
	state.screen = Screen::People;
	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);
	assert!(matches!(
		escape,
		Some(Message::Navigation(NavigationMessage::ScreenSelected(
			Screen::Calendar
		)))
	));
}

#[test]
fn escape_closes_the_event_details_pane() {
	let mut state = State::blank();
	state.calendar.open_event = Some("standup".into());

	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);

	assert!(
		matches!(escape, Some(Message::Event(EventMessage::EventClosed))),
		"escape should close the details pane, got {escape:?}"
	);
}

#[test]
fn populated_day_navigation_retains_cached_events_until_scheduled_sync() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.connection = Connection::SignedIn;
	state.calendar.last_sync = Some(crate::clock::now() - chrono::Duration::hours(3));
	let day = state.calendar.day;
	let count = state.calendar.events.len();
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDaySelected(day)),
	);
	assert_eq!(state.calendar.sync, SyncState::Idle);
	assert_eq!(state.calendar.events.len(), count);
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarAutoSyncRequested),
	);
	assert_eq!(state.calendar.sync, SyncState::Syncing);
}

#[test]
fn switching_to_uncached_views_fetches_despite_a_recent_sync() {
	for message in [
		Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
		Message::Calendar(CalendarMessage::CalendarMonthViewSelected),
		Message::Calendar(CalendarMessage::CalendarDayShift(1)),
	] {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		state.calendar.connection = Connection::SignedIn;
		state.calendar.last_sync = Some(crate::clock::now());
		let _ = update(&mut state, message);
		assert_eq!(state.calendar.sync, SyncState::Syncing);
	}
}

#[test]
fn empty_covered_days_are_not_fetched_again_on_navigation() {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.events.clear();
	let day = snapshot.day;
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.calendar.connection = Connection::SignedIn;
	state.calendar.last_sync = Some(crate::clock::now());
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDaySelected(day)),
	);
	assert_eq!(state.calendar.sync, SyncState::Idle);
}

#[test]
fn navigation_during_a_fetch_loads_the_new_view_after_completion() {
	let mut state = State::blank();
	let snapshot = calendar::sample_snapshot();
	state.calendar = calendar::Store::with_snapshot(snapshot.clone());
	state.calendar.connection = Connection::SignedIn;
	state.calendar.sync = SyncState::Syncing;
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
	);
	assert!(!state.calendar_fetch_pending.is_empty());
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSynced(Ok(snapshot))),
	);
	assert_eq!(state.calendar.sync, SyncState::Syncing);
	assert!(state.calendar_fetch_pending.is_empty());
}

#[test]
fn an_empty_range_result_does_not_fetch_forever() {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	state.calendar = calendar::Store::with_snapshot(snapshot.clone());
	state.calendar.connection = Connection::SignedIn;
	state.calendar.sync = SyncState::Syncing;
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
	);
	let dates = state.calendar_dates();
	snapshot.events.clear();
	let revision = state.task_operations.revision;
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarRangeSynced(
			revision,
			dates,
			Ok(snapshot),
		)),
	);
	assert_eq!(state.calendar.sync, SyncState::Idle);
	assert!(state.calendar_fetch_pending.is_empty());
}

#[test]
fn the_footer_returns_to_logs_as_soon_as_a_day_sync_result_arrives() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.connection = Connection::SignedIn;
	state.calendar.last_sync = Some(crate::clock::now());
	state.calendar.sync = SyncState::Syncing;
	let _ = update(&mut state, Message::System(SystemMessage::ActivityTick));
	assert_eq!(state.activity.label(), "Loading...");

	// The result has landed: the data is in, so the label must say Logs in
	// this very update, not one deferred message later.
	let revision = state.task_operations.revision;
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSyncedAt(
			revision,
			Ok(calendar::sample_snapshot()),
		)),
	);
	assert_eq!(state.calendar.sync, SyncState::Idle);
	// Tests running alongside may have their own writes in flight, which the
	// footer counts process-wide, so only check that loading is gone.
	assert!(!loading(&state));
	assert_ne!(state.activity.label(), "Loading...");
}

/// Whether the footer counts a calendar fetch among its activities.
fn loading(state: &State) -> bool {
	state
		.current_activities()
		.iter()
		.any(|current| current.kind == crate::activity::Kind::LoadingFromCloud)
}

#[test]
fn a_queued_fetch_does_not_keep_the_footer_on_loading() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.connection = Connection::SignedIn;
	state.calendar.sync = SyncState::Idle;
	// Days waiting for a free moment are not a request in flight.
	state.calendar_fetch_pending = vec![state.calendar.day];

	assert!(!loading(&state), "a queued fetch is not loading yet");
	state
		.activity
		.observe(state.current_activities(), Instant::now());
	assert_ne!(state.activity.label(), "Loading...");
}

#[test]
fn calendar_sync_refreshes_habit_links_for_a_new_series_without_opening_habits() {
	use crate::habits::{Action, Habit, Mark};

	for range in [false, true] {
		let mut state = State::blank();
		state.screen = Screen::Calendar;
		let mut snapshot = calendar::sample_snapshot();
		snapshot.calendars.clear();
		let day = snapshot.day;
		let yesterday = day.pred_opt().unwrap();
		let mut habit = Habit::new("breakfast", "Breakfast");
		habit.marks.insert(yesterday, Mark::Yes);
		state.habits.library.habits.push(habit);
		let mut event = snapshot.events[0].clone();
		event.id = "new-breakfast-series_today".into();
		event.title = "Breakfast".into();
		event.details = calendar::Details {
			habit: true,
			recurring_event_id: Some("new-breakfast-series".into()),
			..Default::default()
		};
		snapshot.events = vec![event.clone()];
		state.calendar.day = day;
		assert_eq!(state.habits.habit_of(&event), None);

		let message = if range {
			CalendarMessage::CalendarRangeSynced(
				state.task_operations.revision,
				vec![day, day.succ_opt().unwrap()],
				Ok(snapshot),
			)
		} else {
			CalendarMessage::CalendarSynced(Ok(snapshot))
		};
		let task = update(&mut state, Message::Calendar(message));
		let refreshes = messages(task)
			.iter()
			.filter(|message| matches!(message, Message::Habits(Action::Refresh)))
			.count();
		assert_eq!(refreshes, 1, "range sync: {range}");

		// Simulate the listing returned by the scheduled refresh, without
		// contacting Google or changing the screen.
		let _ = update(
			&mut state,
			Message::Habits(Action::Loaded(Ok(calendar::api::HabitListing {
				series: vec![calendar::api::HabitEvent {
					id: "new-breakfast-series".into(),
					calendar_id: event.calendar_id.clone(),
					title: event.title.clone(),
					notes: String::new(),
					start: event.start,
					end: event.end,
					recurrence: vec!["RRULE:FREQ=DAILY".into()],
					color_id: None,
					habit_id: Some("breakfast".into()),
				}],
				completions: vec![],
			}))),
		);
		let synced = state.calendar.event(&event.id).unwrap();
		assert_eq!(state.habits.habit_of(synced), Some("breakfast"));
		assert_eq!(state.habits.library.habits.len(), 1);
		assert_eq!(state.habits.library.habits[0].marks[&yesterday], Mark::Yes);
		assert_eq!(state.screen, Screen::Calendar);
	}
}

#[test]
fn a_recent_sync_prevents_an_automatic_fetch_but_manual_sync_still_works() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let template = state.calendar.events[1].clone();
	for wake_date in [state.calendar.day, state.calendar.day.succ_opt().unwrap()] {
		let mut night = template.clone();
		night.id = format!("sleep-{wake_date}");
		night.details.sleep = Some(calendar::sleep::Record::planned(wake_date));
		state.calendar.events.push(night);
	}
	state.calendar.connection = Connection::SignedIn;
	state.calendar.last_sync = Some(crate::clock::now());
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarAutoSyncRequested),
	);
	assert_eq!(state.calendar.sync, SyncState::Idle);
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSyncRequested),
	);
	assert_eq!(state.calendar.sync, SyncState::Syncing);
}

#[test]
fn stepping_the_day_moves_the_view_and_drops_the_old_events() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let start = state.calendar.day;

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayShift(1)),
	);

	assert_eq!(state.calendar.day, start.succ_opt().unwrap());
	assert!(
		state.calendar.events.is_empty(),
		"the old day's events must not paint onto the new day"
	);
	assert!(!state.calendar.follow_today);
}

#[test]
fn stepping_back_to_a_day_paints_its_cached_events_at_once() {
	let mut state = State::blank();
	let snapshot = calendar::sample_snapshot();
	let temporary = tempfile::tempdir().unwrap();
	let path = temporary.path().join("calendar.sqlite3");
	let _ = crate::task_db::Database::open(&path).unwrap();
	let db = rusqlite::Connection::open(&path).unwrap();
	for event in &snapshot.events {
		db.execute(
			"INSERT INTO google_sync_events VALUES(?1,?2,NULL,?3,?4,0,?5)",
			rusqlite::params![
				event.calendar_id,
				event.id,
				event.start.to_utc().to_rfc3339(),
				event.end.to_utc().to_rfc3339(),
				serde_json::to_string(event).unwrap()
			],
		)
		.unwrap();
	}
	db.execute("INSERT INTO caches VALUES('calendar_sync_state',?1)",[serde_json::json!({"fetched_at":snapshot.fetched_at,"calendars":snapshot.calendars,"notice":null}).to_string()]).unwrap();
	db.execute(
		"INSERT INTO google_sync_windows VALUES(?1,?2)",
		[
			calendar::at_clock(snapshot.day, 0, 0)
				.to_utc()
				.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
			calendar::at_clock(snapshot.day.succ_opt().unwrap(), 0, 0)
				.to_utc()
				.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
		],
	)
	.unwrap();
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.calendar.restore(Some(path));
	let start = state.calendar.day;
	let cached = state.calendar.events.len();
	assert!(cached > 0);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayShift(1)),
	);
	assert!(
		state.calendar.events.is_empty(),
		"a day not seen yet starts empty"
	);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayShift(-1)),
	);

	assert_eq!(state.calendar.day, start);
	assert_eq!(
		state.calendar.events.len(),
		cached,
		"the day we came back to should paint from the cache"
	);
}

#[test]
fn selecting_today_makes_the_view_follow_it_again() {
	let mut state = State::blank();
	let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	state.calendar.day = today;
	state.calendar.follow_today = false;

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDaySelected(today)),
	);

	assert!(state.calendar.follow_today);
}

#[test]
fn the_header_arrows_step_by_what_each_view_shows() {
	let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();
	let step = |view: CalendarView, steps: i32| {
		let mut state = State::blank();
		state.view = view;
		state.calendar.day = start;
		state.week_anchor = start;
		let _ = update(
			&mut state,
			Message::Calendar(CalendarMessage::CalendarStep(steps)),
		);
		if view == CalendarView::Day {
			state.calendar.day
		} else {
			state.week_anchor
		}
	};
	let days = |n: i64| start + chrono::Duration::days(n);
	let week = i64::from(State::blank().config.calendar.weekly_step());

	assert_eq!(step(CalendarView::Day, 1), days(1));
	assert_eq!(step(CalendarView::Day, -1), days(-1));
	assert_eq!(step(CalendarView::Week, 1), days(week));
	assert_eq!(step(CalendarView::Week, -1), days(-week));
	assert_eq!(step(CalendarView::TwoWeek, 1), days(14));
	assert_eq!(step(CalendarView::TwoWeek, -1), days(-14));
	assert_eq!(
		step(CalendarView::Month, 1),
		chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
	);
	assert_eq!(
		step(CalendarView::Month, -1),
		chrono::NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
	);
	assert_eq!(
		step(CalendarView::Schedule, 1),
		days(calendar::schedule::DAYS)
	);
}

#[test]
fn the_day_view_shows_the_chosen_number_of_days_from_the_selected_day() {
	let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();
	let days = |n: i64| start + chrono::Duration::days(n);
	let mut state = State::blank();
	state.calendar.day = start;
	assert_eq!(state.day_dates(), vec![start]);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayColumns(3)),
	);
	assert_eq!(state.config.calendar.day_columns, 3);
	assert_eq!(state.day_dates(), vec![days(0), days(1), days(2)]);

	// Out of range choices are held to what the view supports.
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayColumns(9)),
	);
	assert_eq!(state.config.calendar.day_columns(), 3);
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayColumns(2)),
	);
	assert_eq!(state.day_dates(), vec![days(0), days(1)]);
}

#[test]
fn picking_something_in_another_day_column_keeps_the_columns_still() {
	let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();
	let days = |n: i64| start + chrono::Duration::days(n);
	let mut state = State::blank();
	state.calendar.day = start;
	state.day_columns_start = start;
	state.config.calendar.day_columns = 3;

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::WeekDayAction(
			days(2),
			Box::new(Message::Event(EventMessage::EventOpened(
				"elsewhere".into(),
			))),
		)),
	);

	assert_eq!(state.calendar.day, days(2));
	assert_eq!(state.day_dates(), vec![days(0), days(1), days(2)]);
}

#[test]
fn the_day_columns_step_a_day_and_a_picked_day_leads_them() {
	let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();
	let days = |n: i64| start + chrono::Duration::days(n);
	let mut state = State::blank();
	state.calendar.day = days(1);
	state.day_columns_start = start;
	state.config.calendar.day_columns = 3;

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarStep(1)),
	);
	// The selected day keeps its place in the columns.
	assert_eq!(state.calendar.day, days(2));
	assert_eq!(state.day_dates(), vec![days(1), days(2), days(3)]);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDaySelected(days(2))),
	);
	assert_eq!(state.day_dates(), vec![days(2), days(3), days(4)]);

	// A day moved to from anywhere else, outside the columns, leads them.
	state.calendar.day = days(30);
	let _ = update(&mut state, Message::Ignored);
	assert_eq!(state.day_columns_start, days(30));
	assert_eq!(state.day_dates(), vec![days(30), days(31), days(32)]);
}

#[test]
fn the_header_today_button_returns_every_view_to_today() {
	for view in [
		CalendarView::Day,
		CalendarView::Week,
		CalendarView::TwoWeek,
		CalendarView::Month,
		CalendarView::Schedule,
	] {
		let mut state = State::blank();
		let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
		state.view = view;
		state.calendar.day = today - chrono::Duration::days(40);
		state.week_anchor = state.calendar.day;
		state.calendar.follow_today = false;

		let _ = update(
			&mut state,
			Message::Calendar(CalendarMessage::CalendarToday),
		);

		assert_eq!(state.calendar.day, today, "{view:?}");
		if view != CalendarView::Day {
			assert_eq!(state.week_anchor, today, "{view:?}");
		}
	}
}

#[test]
fn the_month_picker_opens_on_the_month_of_the_day_in_view() {
	let mut state = State::blank();
	state.calendar.day = chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthToggled(MonthPicker::Panel)),
	);

	assert!(state.calendar.month_open);
	assert_eq!(
		state.calendar.month,
		chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()
	);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthToggled(MonthPicker::Panel)),
	);
	assert!(!state.calendar.month_open);
}

#[test]
fn stepping_the_month_crosses_the_year_boundary() {
	let mut state = State::blank();
	state.calendar.month = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthShift(MonthPicker::Panel, 1)),
	);
	assert_eq!(
		state.calendar.month,
		chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
	);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthShift(MonthPicker::Panel, -2)),
	);
	assert_eq!(
		state.calendar.month,
		chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
	);
}

#[test]
fn picking_a_day_closes_the_month_picker_and_moves_the_view() {
	let mut state = State::blank();
	state.calendar.month_open = true;
	let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
			MonthPicker::Panel,
			day,
		)),
	);

	assert_eq!(state.calendar.day, day);
	assert!(!state.calendar.month_open);
}

#[test]
fn the_panel_and_overview_month_pickers_open_independently() {
	let mut state = State::blank();
	state.view = CalendarView::Week;
	let toggle = |picker| Message::Calendar(CalendarMessage::CalendarMonthToggled(picker));

	let _ = update(&mut state, toggle(MonthPicker::Panel));
	assert!(state.calendar.month_open);
	assert!(!state.overview_month_open);

	let _ = update(&mut state, toggle(MonthPicker::Overview));
	assert!(state.calendar.month_open);
	assert!(state.overview_month_open);

	let _ = update(&mut state, toggle(MonthPicker::Panel));
	assert!(!state.calendar.month_open);
	assert!(state.overview_month_open);
}

#[test]
fn the_panel_and_overview_month_pickers_step_independently() {
	let mut state = State::blank();
	state.view = CalendarView::Week;
	let panel = state.calendar.month;
	let overview = state.overview_month;

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthShift(
			MonthPicker::Overview,
			2,
		)),
	);
	assert_eq!(state.calendar.month, panel);
	assert_ne!(state.overview_month, overview);
}

#[test]
fn a_day_picked_in_one_month_picker_leaves_the_other_side_alone() {
	let mut state = State::blank();
	state.view = CalendarView::Week;
	state.calendar.month_open = true;
	state.overview_month_open = true;
	let anchor = state.week_anchor;
	let far = |days| anchor + chrono::Duration::days(days);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
			MonthPicker::Panel,
			far(60),
		)),
	);
	assert_eq!(state.calendar.day, far(60));
	assert_eq!(state.week_anchor, anchor);
	assert!(!state.calendar.month_open);
	assert!(state.overview_month_open);

	state.calendar.month_open = true;
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
			MonthPicker::Overview,
			far(90),
		)),
	);
	assert_eq!(state.week_anchor, far(90));
	assert_eq!(state.calendar.day, far(60));
	assert!(!state.overview_month_open);
	assert!(state.calendar.month_open);
}

#[test]
fn a_month_picked_in_the_overview_stays_when_the_clock_ticks() {
	for view in [CalendarView::Week, CalendarView::Month] {
		let mut state = State::blank();
		state.view = view;
		let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
		state.calendar.set_day(today, today);
		state.week_anchor = today;
		let future = today + chrono::Duration::days(60);

		let _ = update(
			&mut state,
			Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
				MonthPicker::Overview,
				future,
			)),
		);
		let _ = update(&mut state, Message::Calendar(CalendarMessage::CalendarTick));
		assert_eq!(state.week_anchor, future);
		assert_eq!(state.calendar.day, today);

		// Putting the panel back on today leaves the overview where it is too.
		let _ = update(
			&mut state,
			Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
				MonthPicker::Panel,
				today,
			)),
		);
		let _ = update(&mut state, Message::Calendar(CalendarMessage::CalendarTick));
		assert_eq!(state.week_anchor, future);
	}
}

#[test]
fn a_panel_day_outside_the_range_is_fetched_on_its_own() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.connection = Connection::SignedIn;
	state.view = CalendarView::Week;
	let day = state.week_anchor + chrono::Duration::days(60);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
			MonthPicker::Panel,
			day,
		)),
	);

	assert_eq!(state.calendar.sync, SyncState::Syncing);
	assert!(!state.panel_day_wanted);
}

#[test]
fn a_panel_day_picked_during_a_sync_is_fetched_when_it_finishes() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.connection = Connection::SignedIn;
	state.calendar.sync = SyncState::Syncing;
	state.view = CalendarView::Week;
	let day = state.week_anchor + chrono::Duration::days(60);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
			MonthPicker::Panel,
			day,
		)),
	);
	assert!(state.panel_day_wanted);

	state.calendar.sync = SyncState::Idle;
	let _ = fetch_pending_calendar_days(&mut state, &[]);
	assert!(!state.panel_day_wanted);
	assert_eq!(state.calendar.sync, SyncState::Syncing);
}

#[test]
fn a_snapshot_for_a_day_we_left_does_not_snap_the_view_back() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let moved_to = state.calendar.day.succ_opt().unwrap();
	state.calendar.day = moved_to;
	state.calendar.sync = SyncState::Syncing;

	// The sample snapshot is for the day we navigated away from.
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSynced(Ok(
			calendar::sample_snapshot(),
		))),
	);

	assert_eq!(state.calendar.day, moved_to);
	assert_eq!(state.calendar.sync, SyncState::Idle);
	state
		.calendar
		.set_day(moved_to.pred_opt().unwrap(), moved_to);
	assert!(
		!state.calendar.events.is_empty(),
		"late results should remain cached"
	);
}

#[test]
fn resync_forgets_cached_days() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	// Stay signed out so the fetch is not started against a real account.
	// The cache drop still has to happen; a signed-in store would also
	// move into Syncing, which `sync_calendar` owns.
	state.calendar.connection = Connection::SignedOut;
	let today = state.calendar.day;
	let tomorrow = today.succ_opt().unwrap();
	state.calendar.set_day(tomorrow, today);

	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarResyncRequested),
	);

	state.calendar.set_day(today, today);
	assert!(
		state.calendar.events.is_empty(),
		"a resync should forget days that were only cached"
	);
	assert_eq!(state.calendar.sync, SyncState::Idle);
}

#[test]
fn a_sync_that_cannot_reach_google_retries_without_an_error() {
	use crate::calendar::google::GoogleError;
	let mut state = State::blank();
	state.calendar.connection = Connection::SignedIn;
	let unreachable = || {
		Message::Calendar(CalendarMessage::CalendarSynced(Err(
			GoogleError::transport("Google token refresh failed", "dns failed"),
		)))
	};
	let _ = update(&mut state, unreachable());
	assert!(state.calendar.error.is_none());
	assert!(!state.errors.is_open());
	assert!(!state.activity.unseen_failure);
	assert!(
		state
			.current_activities()
			.iter()
			.any(|item| item.label == zenosyne_core::footer::RETRYING_LABEL)
	);
	assert!(state.activity.log().next().unwrap().failed);

	// Still out of reach ten minutes on: now it is worth a look, though
	// not a dialog.
	let later = crate::clock::now() + chrono::Duration::minutes(10);
	{
		let _clock = crate::clock::freeze(later.to_utc());
		let _ = update(&mut state, unreachable());
	}
	assert!(state.activity.unseen_failure);
	assert!(!state.errors.is_open());

	// Something retrying cannot fix is shown, and ends the retries.
	let retry = state.activity.google.pending().unwrap();
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSynced(Err(
			GoogleError::from_status(
				"Google Calendar",
				403,
				"Request had insufficient authentication scopes.",
			),
		))),
	);
	assert!(state.errors.is_open());
	assert!(!state.activity.google.ongoing());
	assert!(!state.activity.google.clone().take_retry(retry));
	assert!(
		state
			.current_activities()
			.iter()
			.all(|item| item.label != zenosyne_core::footer::RETRYING_LABEL)
	);
}

fn at_in(minutes: i64) -> DateTime<Local> {
	alarms::minute_of(crate::clock::now()) + chrono::Duration::minutes(minutes)
}

fn place(state: &mut State, minutes: i64) {
	let _ = update(
		state,
		Message::Alarms(alarms::Action::Place(at_in(minutes))),
	);
}

#[test]
fn set_alarm_enters_and_leaves_alarm_mode() {
	let mut state = State::blank();
	state.popup = Some(Popup::CalendarMenu);

	let _ = update(&mut state, Message::Alarms(alarms::Action::ModeToggled));

	assert!(state.alarms.mode);
	assert_ne!(
		state.popup,
		Some(Popup::CalendarMenu),
		"the menu gets out of the way"
	);

	let _ = update(&mut state, Message::Alarms(alarms::Action::ModeToggled));

	assert!(!state.alarms.mode);
}

#[test]
fn escape_leaves_alarm_mode() {
	let mut state = State::blank();
	state.alarms.mode = true;

	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);

	assert!(matches!(
		escape,
		Some(Message::Alarms(alarms::Action::ModeToggled))
	));
}

#[test]
fn clicking_a_future_time_sets_the_alarm_and_opens_its_options() {
	// Both this test and the app read the clock; it must not tick between them.
	let _clock = crate::clock::freeze(crate::clock::utc_now());
	let mut state = State::blank();
	state.alarms.mode = true;

	place(&mut state, 45);

	assert_eq!(state.alarms.items().len(), 1);
	assert!(!state.alarms.mode, "placing an alarm ends the mode");

	let editor = state.alarms.editor.as_ref().expect("the popup opens");
	assert_eq!(editor.id, state.alarms.items()[0].id);
	assert_eq!(
		alarms::minutes_between(crate::clock::now(), state.alarms.items()[0].at),
		45
	);
}

#[test]
fn an_alarm_cannot_be_set_in_the_past() {
	let mut state = State::blank();
	state.alarms.mode = true;

	place(&mut state, -30);
	place(&mut state, 0);

	assert!(state.alarms.is_empty());
	assert!(state.alarms.editor.is_none());
}

#[test]
fn a_new_alarm_starts_from_the_alarm_profile_without_the_timer_wording() {
	let mut state = State::blank();
	state.config.alarm.sound.volume = 33;

	place(&mut state, 10);

	let alarm = &state.alarms.items()[0];
	assert_eq!(alarm.profile.sound.volume, 33);
	assert_eq!(alarm.profile.notification.summary, "Alarm");
}

#[test]
fn opening_an_alarm_shows_its_time_and_closing_puts_it_away() {
	let mut state = State::blank();
	place(&mut state, 90);
	let id = state.alarms.items()[0].id;

	let _ = update(&mut state, Message::Alarms(alarms::Action::CloseEditor));
	assert!(state.alarms.editor.is_none());

	let _ = update(&mut state, Message::Alarms(alarms::Action::Open(id)));
	assert_eq!(
		state.alarms.editor.as_ref().map(|e| e.time_text.clone()),
		Some(state.alarms.items()[0].at.format("%H:%M").to_string())
	);
}

#[test]
fn an_alarm_can_be_removed_before_it_goes_off() {
	let mut state = State::blank();
	place(&mut state, 60);
	place(&mut state, 120);
	let id = state
		.alarms
		.editor
		.as_ref()
		.expect("the last one is open")
		.id;

	let _ = update(&mut state, Message::Alarms(alarms::Action::Delete(id)));

	assert_eq!(state.alarms.items().len(), 1);
	assert!(state.alarms.get(id).is_none());
	assert!(state.alarms.editor.is_none(), "its popup goes with it");
}

#[test]
fn editing_an_alarm_changes_what_it_does_and_nothing_else() {
	let mut state = State::blank();
	place(&mut state, 60);
	let before = state.alarms.items()[0].at;

	for edit in [
		alarms::Edit::Label("Tea".into()),
		alarms::Edit::Sound(false),
		alarms::Edit::Volume(12),
		alarms::Edit::Flash(false),
	] {
		let _ = update(&mut state, Message::Alarms(alarms::Action::Edit(edit)));
	}

	let alarm = &state.alarms.items()[0];
	assert_eq!(alarm.label, "Tea");
	assert!(!alarm.profile.sound.enabled);
	assert_eq!(alarm.profile.sound.volume, 12);
	assert!(!alarm.profile.flash.enabled);
	assert_eq!(alarm.at, before);
	assert_eq!(
		state.config.alarm,
		Config::default().alarm,
		"defaults stay put"
	);
}

#[test]
fn an_alarm_time_can_be_edited_but_not_into_the_past() {
	let mut state = State::blank();
	place(&mut state, 24 * 60 + 30);
	let alarm = state.alarms.items()[0].clone();

	// The same time of day, tomorrow, is still ahead.
	let later = (alarm.at + chrono::Duration::minutes(5))
		.format("%H:%M")
		.to_string();
	let _ = update(
		&mut state,
		Message::Alarms(alarms::Action::Edit(alarms::Edit::Time(later.clone()))),
	);
	assert_eq!(
		state.alarms.items()[0].at.format("%H:%M").to_string(),
		later
	);
	assert!(state.alarms.editor.as_ref().unwrap().time_error.is_none());

	// Nonsense is refused and the alarm stays where it was.
	let kept = state.alarms.items()[0].at;
	let _ = update(
		&mut state,
		Message::Alarms(alarms::Action::Edit(alarms::Edit::Time("soon".into()))),
	);
	assert_eq!(state.alarms.items()[0].at, kept);
	assert!(state.alarms.editor.as_ref().unwrap().time_error.is_some());
}

#[test]
fn an_alarm_for_today_cannot_be_edited_into_the_past() {
	let mut state = State::blank();
	place(&mut state, 2);
	let alarm = state.alarms.items()[0].clone();
	if alarm.at.date_naive() != crate::clock::now().date_naive() {
		return; // set a hair before midnight, so it landed on tomorrow
	}

	// Midnight has always passed by the time today has an alarm in it.
	let _ = update(
		&mut state,
		Message::Alarms(alarms::Action::Edit(alarms::Edit::Time("00:00".into()))),
	);

	assert_eq!(
		state.alarms.items()[0].at,
		alarm.at,
		"the alarm did not move"
	);
	assert!(state.alarms.editor.as_ref().unwrap().time_error.is_some());
}

#[test]
fn leaving_the_calendar_ends_alarm_setting() {
	let mut state = State::blank();
	state.alarms.mode = true;

	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Notepad)),
	);

	assert!(!state.alarms.mode);
}

#[test]
fn the_alarm_poll_only_runs_while_an_alarm_is_waiting() {
	let mut state = State::blank();
	assert!(!alarms::needs_poll(&state.alarms));

	place(&mut state, 5);

	assert!(alarms::needs_poll(&state.alarms));
}

/// A state with the standup already dragged an hour later and pending.
fn state_with_a_pending_drag() -> (State, DateTime<Local>, DateTime<Local>) {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());

	let event = state.calendar.event("standup").unwrap();
	let start = event.start + chrono::Duration::hours(1);
	let end = event.end + chrono::Duration::hours(1);
	state.calendar.begin_time_change("standup", start, end);
	(state, start, end)
}

#[test]
fn a_confirmed_drag_makes_the_chip_final() {
	let (mut state, start, _) = state_with_a_pending_drag();

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventTimeSaved("standup".into(), Ok(()))),
	);

	assert!(state.calendar.pending_time("standup").is_none());
	assert_eq!(state.calendar.event("standup").unwrap().start, start);
}

#[test]
fn a_refused_drag_puts_the_old_time_back_and_says_so() {
	let (mut state, start, _) = state_with_a_pending_drag();
	let before = calendar::sample_snapshot()
		.events
		.into_iter()
		.find(|event| event.id == "standup")
		.unwrap()
		.start;

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventTimeSaved(
			"standup".into(),
			Err("Google Calendar: nope".into()),
		)),
	);

	assert!(state.calendar.pending_time("standup").is_none());
	assert_eq!(state.calendar.event("standup").unwrap().start, before);
	assert_ne!(state.calendar.event("standup").unwrap().start, start);
	assert_eq!(
		state.calendar.error.as_deref(),
		Some("Google Calendar: nope")
	);
}

#[test]
fn a_task_time_change_uses_task_scheduling_instead_of_a_calendar_event_write() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());

	// The sample's `deep` event stands in for a Google Task.
	let deep = state.calendar.event_mut("deep").unwrap();
	deep.id = "task:deep".into();
	deep.calendar_id = "tasks:list".into();
	let start = deep.start + chrono::Duration::hours(1);
	let end = deep.end + chrono::Duration::hours(1);

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventTimeChanged {
			id: "task:deep".into(),
			start,
			end,
		}),
	);

	assert!(state.calendar.pending_time("task:deep").is_none());
	assert!(state.task_operations.busy.contains_task("task:deep"));
	assert_ne!(state.calendar.event("task:deep").unwrap().start, start);
}
#[test]
fn estimate_popup_takes_keyboard_priority_over_the_time_block_view() {
	let mut state = State::blank();
	state.timeblocking.focus = Some("standup".into());
	state.task_editor_mut().estimate_task = Some("task:deep".into());
	assert!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Space),
			keyboard::Modifiers::default()
		)
		.is_none()
	);
	assert!(matches!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default()
		),
		Some(Message::TaskEditor(
			crate::task_editor::Action::CloseEstimate
		))
	));
}

#[test]
fn escape_closes_the_distraction_choice_before_the_time_block_view() {
	let mut state = State::blank();
	state.timeblocking.focus = Some("standup".into());
	state.work_tracking.distraction_open = true;
	assert!(matches!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default()
		),
		Some(Message::WorkTracking(
			crate::focus::Action::CloseDistraction
		))
	));
}

#[test]
fn escape_puts_away_the_question_of_which_occurrences_go_into_a_block() {
	let mut state = State::blank();
	state.timeblocking.pending_into = Some(crate::timeblocking::PendingInto {
		item: "deep".into(),
		block: "standup".into(),
	});
	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);
	assert!(matches!(
		escape,
		Some(Message::TimeBlocking(
			crate::timeblocking::Action::CancelIntoBlock
		))
	));
	let _ = update(&mut state, escape.unwrap());
	assert!(state.timeblocking.pending_into.is_none());
}

#[test]
fn dragging_a_task_can_be_cancelled_with_escape() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();

	let position = iced::Point::new(120.0, 240.0);
	let _ = update(
		&mut state,
		Message::TimeBlocking(crate::timeblocking::Action::Drag(
			"task:deep".into(),
			position,
		)),
	);
	assert_eq!(state.timeblocking.dragging.as_deref(), Some("task:deep"));
	assert_eq!(state.timeblocking.drag_pointer, Some(position));

	// While a task is in the air, Escape cancels the drag instead of
	// closing whatever is underneath it, and other keys are ignored.
	state.calendar.open_event = Some("deep".into());
	assert!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Space),
			keyboard::Modifiers::default()
		)
		.is_none()
	);
	let message = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);
	assert!(matches!(
		message,
		Some(Message::TimeBlocking(
			crate::timeblocking::Action::CancelDrag
		))
	));
	let _ = update(&mut state, message.unwrap());
	assert!(state.timeblocking.dragging.is_none());
	assert!(state.timeblocking.drag_pointer.is_none());
}

#[test]
fn dragging_a_calendar_block_can_be_cancelled_with_escape() {
	let mut state = State::blank();
	state.calendar_dragging = true;

	// While a block is in the air, Escape cancels the drag before anything
	// else looks at the key.
	assert!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Space),
			keyboard::Modifiers::default()
		)
		.is_none()
	);
	let message = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	);
	assert!(matches!(
		message,
		Some(Message::Calendar(CalendarMessage::CalendarDragCancelled))
	));
	let _ = update(&mut state, message.unwrap());
	assert!(!state.calendar_dragging);
	assert_eq!(state.drag_cancel, 1);
}

#[test]
fn dropping_a_calendar_block_ends_the_drag_before_escape_is_pressed() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let event = state.calendar.events.iter().find(|e| !e.is_task()).unwrap();
	let (id, start, end) = (event.id.clone(), event.start, event.end);
	state.calendar_dragging = true;
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventTimeChanged {
			id,
			start: start + chrono::Duration::hours(1),
			end: end + chrono::Duration::hours(1),
		}),
	);
	assert!(!state.calendar_dragging);
}

#[test]
fn the_floating_card_follows_the_pointer_only_while_dragging() {
	let mut state = State::blank();
	let _ = update(
		&mut state,
		Message::TimeBlocking(crate::timeblocking::Action::DragMoved(iced::Point::new(
			10.0, 20.0,
		))),
	);
	assert!(state.timeblocking.drag_pointer.is_none());

	state.timeblocking.dragging = Some("task:deep".into());
	let _ = update(
		&mut state,
		Message::TimeBlocking(crate::timeblocking::Action::DragMoved(iced::Point::new(
			30.0, 40.0,
		))),
	);
	assert_eq!(
		state.timeblocking.drag_pointer,
		Some(iced::Point::new(30.0, 40.0))
	);
}

#[test]
fn notes_typing_does_not_trigger_timer_shortcuts() {
	let mut state = State::blank();
	state.screen = Screen::Notes;
	assert!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Space),
			keyboard::Modifiers::default()
		)
		.is_none()
	);
	assert!(matches!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default()
		),
		Some(Message::Navigation(NavigationMessage::ScreenSelected(
			Screen::Calendar
		)))
	));
}

#[test]
fn choosing_habit_opens_the_shared_details_editor() {
	let mut state = State::blank();
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	let mut draft = calendar::Draft::new(
		"primary".into(),
		start,
		start + chrono::Duration::minutes(45),
	);
	draft.title = "Stretch".into();
	state.calendar.draft = Some(draft);

	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			calendar::DraftKind::Habit,
		)),
	);

	assert!(state.calendar.draft.is_none());
	assert!(state.details_pane_open);
	let habit = state
		.calendar
		.edit_draft
		.as_ref()
		.expect("the shared editor opens");
	assert_eq!(habit.title, "Stretch");
	assert_eq!(habit.date_text, "2026-10-28");
	assert_eq!(habit.start_text, "09:00");
	assert_eq!(habit.end_text, "09:45");
	assert_eq!(habit.rule.repeat, crate::habits::RepeatMode::Weekly);
	assert!(habit.rule.weekdays[2], "Wednesday is preselected");
}

#[test]
fn the_system_themes_follow_the_system_tone() {
	use iced::theme::Mode;

	let mut state = State::blank();
	let id = window::Id::unique();

	state.config.appearance.theme = crate::theme::SYSTEM.into();
	state.config.appearance.hue = zenosyne_core::theme::calendar::Hue::Blue;
	state.system_theme = Mode::Dark;
	assert_eq!(active_theme(&state, id).unwrap().to_string(), "Dark");
	assert_eq!(
		active_theme(&state, id).unwrap().palette().background,
		iced::Color::from_rgb8(0x17, 0x1e, 0x27),
	);

	state.config.appearance.theme = crate::theme::SYSTEM_HIGH_CONTRAST.into();
	state.system_theme = Mode::Dark;
	assert_eq!(
		active_theme(&state, id).unwrap().to_string(),
		"Dark high contrast"
	);
	state.system_theme = Mode::Light;
	assert_eq!(
		active_theme(&state, id).unwrap().to_string(),
		"Light high contrast"
	);

	state.config.appearance.theme = "Dark".into();
	assert_eq!(active_theme(&state, id).unwrap().to_string(), "Dark");
}

fn command_key(state: &mut State, character: &str) -> Option<Message> {
	key_message(
		state,
		Key::Character(character.into()),
		keyboard::Modifiers::COMMAND,
	)
}

fn arrow_key(state: &State, named: keyboard::key::Named) -> Option<Message> {
	key_message(state, Key::Named(named), keyboard::Modifiers::empty())
}

#[test]
fn the_arrow_keys_step_the_hour_grid_an_hour_at_a_time() {
	use keyboard::key::Named;
	for view in [CalendarView::Day, CalendarView::Week] {
		let mut state = State::blank();
		state.screen = Screen::Calendar;
		state.view = view;
		assert!(
			matches!(
				arrow_key(&state, Named::ArrowUp),
				Some(Message::Calendar(CalendarMessage::CalendarGridStepped(-1)))
			),
			"{view:?}"
		);
		assert!(
			matches!(
				arrow_key(&state, Named::ArrowDown),
				Some(Message::Calendar(CalendarMessage::CalendarGridStepped(1)))
			),
			"{view:?}"
		);
	}
}

#[test]
fn the_arrow_keys_leave_grids_without_hours_alone() {
	use keyboard::key::Named;
	for view in [
		CalendarView::TwoWeek,
		CalendarView::Month,
		CalendarView::Schedule,
	] {
		let mut state = State::blank();
		state.screen = Screen::Calendar;
		state.view = view;
		assert!(arrow_key(&state, Named::ArrowDown).is_none(), "{view:?}");
	}

	let mut state = State::blank();
	state.screen = Screen::Notepad;
	assert!(arrow_key(&state, Named::ArrowDown).is_none());
}

#[test]
fn the_zoom_keys_step_in_and_out_and_reset() {
	let mut state = State::blank();
	state.screen = Screen::Calendar;
	let default = state.calendar.hour_height;

	// Plain `=` is the key `+` is on, so it counts without Shift held.
	for character in ["+", "="] {
		let message = command_key(&mut state, character).expect("zooms in");
		let _ = update(&mut state, message);
	}
	assert!(state.calendar.hour_height > default);

	let grown = state.calendar.hour_height;
	let message = command_key(&mut state, "-").expect("zooms out");
	let _ = update(&mut state, message);
	assert!(state.calendar.hour_height < grown);

	let message = command_key(&mut state, "0").expect("resets");
	let _ = update(&mut state, message);
	assert_eq!(state.calendar.hour_height, default);
}

#[test]
fn the_hour_grid_tells_the_dock_which_hours_it_shows() {
	use crate::dock::model::DayWindow;

	let mut state = State::blank();
	state.screen = Screen::Calendar;
	let per_minute = state.calendar.hour_height / 60.0;
	let shown = |state: &State| *state.panel_day_window.lock().unwrap();
	let scrolled = |top_min: f32, length_min: f32| {
		Message::Calendar(CalendarMessage::CalendarGridScrolled(
			top_min * per_minute,
			length_min * per_minute,
		))
	};
	assert_eq!(shown(&state), None);

	// Scrolled to 02:00 with ten hours in view.
	let _ = update(&mut state, scrolled(120.0, 600.0));
	let window = shown(&state).unwrap();
	assert!((window.start_min - 120.0).abs() < 0.01);
	assert!((window.end_min - 720.0).abs() < 0.01);

	// The month grid is not laid out by the hour, so it changes nothing.
	state.view = CalendarView::Month;
	let _ = update(&mut state, scrolled(0.0, 1440.0));
	assert_eq!(shown(&state), Some(window));

	// The week's hour grid counts like the day's.
	state.view = CalendarView::Week;
	let _ = update(&mut state, scrolled(0.0, 1440.0));
	assert_eq!(shown(&state), Some(DayWindow::WHOLE_DAY));
}

#[test]
fn the_zoom_keys_work_on_every_calendar_view() {
	for view in [
		CalendarView::Day,
		CalendarView::Week,
		CalendarView::TwoWeek,
		CalendarView::Month,
	] {
		let mut state = State::blank();
		state.screen = Screen::Calendar;
		state.view = view;
		assert!(command_key(&mut state, "+").is_some(), "{view:?}");
	}
}

#[test]
fn the_zoom_keys_leave_a_screen_without_the_grid_alone() {
	let mut state = State::blank();
	state.screen = Screen::Notepad;

	assert!(command_key(&mut state, "+").is_none());
	assert!(command_key(&mut state, "-").is_none());
	assert!(command_key(&mut state, "0").is_none());
}

#[test]
fn the_zoom_keys_need_the_modifier() {
	let mut state = State::blank();
	state.screen = Screen::Calendar;

	for character in ["+", "-", "0"] {
		let pressed = key_message(
			&state,
			Key::Character(character.into()),
			keyboard::Modifiers::default(),
		);
		assert!(pressed.is_none(), "{character} alone must not zoom");
	}
}

/// The sample calendars plus the app's own, with the "standup" event open.
fn event_open_with_app_calendar() -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.calendars.push(calendar::Calendar {
		id: "app".into(),
		name: "Zenosyne".into(),
		color: calendar::colors::DEFAULT_EVENT,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	state.calendar = calendar::Store::with_snapshot(snapshot);
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);
	state
}

#[test]
fn an_event_can_be_staged_onto_another_calendar_but_not_zenosyne() {
	let mut state = event_open_with_app_calendar();
	let original = state.calendar.event("standup").unwrap().calendar_id.clone();
	let other = state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.id != original && calendar.id != "app")
		.unwrap()
		.id
		.clone();

	let select =
		|id: &str| Message::EventEdit(EventEditMessage::EventEditCalendarSelected(id.to_owned()));
	let _ = update(&mut state, select("app"));
	assert_eq!(
		state.calendar.edit_draft.as_ref().unwrap().calendar_id,
		original
	);

	let _ = update(&mut state, select(&other));
	assert_eq!(
		state.calendar.edit_draft.as_ref().unwrap().calendar_id,
		other
	);
	// Staged only: the event itself has not moved until Google says so.
	assert_eq!(
		state.calendar.event("standup").unwrap().calendar_id,
		original
	);
}

#[test]
fn a_saved_move_updates_the_event_only_for_the_draft_being_saved() {
	let mut state = event_open_with_app_calendar();
	let original = state.calendar.event("standup").unwrap().calendar_id.clone();
	let other = state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.id != original && calendar.id != "app")
		.unwrap()
		.id
		.clone();
	let saved = Message::EventEdit(EventEditMessage::EventEditSaved(Ok(Default::default())));

	let draft = state.calendar.edit_draft.as_mut().unwrap();
	draft.calendar_id = other.clone();
	draft.saving = false;
	let _ = update(&mut state, saved.clone());
	assert_eq!(
		state.calendar.event("standup").unwrap().calendar_id,
		original
	);

	state.calendar.edit_draft.as_mut().unwrap().saving = true;
	let _ = update(&mut state, saved);
	let event = state.calendar.event("standup").unwrap();
	assert_eq!(event.calendar_id, other);
	assert_eq!(event.color, state.calendar.calendar_color(&other));
}

/// The sample calendar with its first event made an unanswered invitation,
/// one occurrence of the series "series" along with a second occurrence.
fn invited_state() -> (State, String, String) {
	use calendar::meeting::{Attendance, Guest, Response};
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let event = state
		.calendar
		.events
		.iter_mut()
		.find(|e| !e.is_task())
		.unwrap();
	event.details.recurring_event_id = Some("series".into());
	event.details.attendance = Attendance {
		guests: vec![Guest {
			email: "me@example.com".into(),
			name: String::new(),
			response: Response::NeedsAction,
			optional: false,
		}],
		own_email: Some("me@example.com".into()),
		..Default::default()
	};
	let mut next = event.clone();
	next.id = "series_next".into();
	next.start += chrono::Duration::days(7);
	next.end += chrono::Duration::days(7);
	let id = event.id.clone();
	state.calendar.events.push(next);
	(state, id, "series_next".into())
}

fn own_answer(state: &State, id: &str) -> Option<calendar::meeting::Response> {
	state
		.calendar
		.event(id)
		.unwrap()
		.details
		.attendance
		.own_response()
}

#[test]
fn a_reply_keeps_the_old_answer_until_google_refuses_it() {
	use calendar::meeting::Response;
	let (mut state, id, _) = invited_state();
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReply(id.clone(), Response::Accepted)),
	);
	// On its way: still an invitation, locked, with the old answer.
	let event = state.calendar.event(&id).unwrap();
	assert_eq!(own_answer(&state, &id), Some(Response::NeedsAction));
	assert!(state.calendar.shows_invitation(event));
	assert_eq!(
		state
			.calendar
			.reply_pending(event)
			.map(|reply| reply.response),
		Some(Response::Accepted)
	);
	// A second answer waits for the first.
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReply(id.clone(), Response::Declined)),
	);
	assert_eq!(
		state
			.calendar
			.reply_pending(state.calendar.event(&id).unwrap())
			.map(|reply| reply.response),
		Some(Response::Accepted)
	);

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReplied(
			id.clone(),
			Err("offline".into()),
		)),
	);
	let event = state.calendar.event(&id).unwrap();
	assert!(state.calendar.reply_pending(event).is_none());
	assert!(state.calendar.shows_invitation(event));
	assert_eq!(own_answer(&state, &id), Some(Response::NeedsAction));
	assert_eq!(state.calendar.error.as_deref(), Some("offline"));
}

#[test]
fn a_reply_for_the_series_shows_on_every_occurrence_once_google_takes_it() {
	use calendar::meeting::Response;
	let (mut state, id, next) = invited_state();
	let mut draft = calendar::EditDraft::from_event(state.calendar.event(&id).unwrap());
	draft.meeting.reply_to_series = true;
	state.calendar.edit_draft = Some(draft);
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReply(id.clone(), Response::Accepted)),
	);
	// Every occurrence waits, locked, looking as it did.
	for occurrence in [&id, &next] {
		let event = state.calendar.event(occurrence).unwrap();
		assert!(
			state.calendar.reply_pending(event).is_some(),
			"{occurrence}"
		);
		assert!(state.calendar.shows_invitation(event), "{occurrence}");
		assert_eq!(own_answer(&state, occurrence), Some(Response::NeedsAction));
	}

	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReplied(id.clone(), Ok(()))),
	);
	for occurrence in [&id, &next] {
		let event = state.calendar.event(occurrence).unwrap();
		assert!(
			state.calendar.reply_pending(event).is_none(),
			"{occurrence}"
		);
		assert!(!state.calendar.shows_invitation(event), "{occurrence}");
		assert_eq!(own_answer(&state, occurrence), Some(Response::Accepted));
	}
}

#[test]
fn a_reply_for_one_occurrence_leaves_the_rest_of_the_series_waiting() {
	use calendar::meeting::Response;
	let (mut state, id, next) = invited_state();
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReply(id.clone(), Response::Tentative)),
	);
	assert!(
		state
			.calendar
			.reply_pending(state.calendar.event(&next).unwrap())
			.is_none()
	);
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventReplied(id.clone(), Ok(()))),
	);
	assert_eq!(own_answer(&state, &id), Some(Response::Tentative));
	assert_eq!(own_answer(&state, &next), Some(Response::NeedsAction));
}

#[test]
fn dragging_an_event_without_guests_does_not_ask() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let event = state.calendar.events.iter().find(|e| !e.is_task()).unwrap();
	let (id, start, end) = (event.id.clone(), event.start, event.end);
	let hour = chrono::Duration::hours(1);
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventTimeChanged {
			id,
			start: start + hour,
			end: end + hour,
		}),
	);
	assert!(state.calendar.pending_move.is_none());
}

#[test]
fn recurring_moves_and_both_resize_edges_require_scope_and_cancel_restores_times() {
	for kind in ["event", "block", "habit"] {
		for edge in ["move", "start", "end"] {
			for has_master in [false, true] {
				let mut state = State::blank();
				state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
				let event = state
					.calendar
					.events
					.iter_mut()
					.find(|e| !e.is_task() && !e.all_day)
					.unwrap();
				event.details.attendance = Default::default();
				event.details.habit = kind == "habit";
				if kind == "block" {
					state.config.calendar.app_calendar = Some(event.calendar_id.clone());
				}
				event.details.recurring_event_id = has_master.then(|| "series".into());
				event.details.recurrence = if has_master {
					vec![]
				} else {
					vec!["RRULE:FREQ=DAILY".into()]
				};
				let original = event.clone();
				let step = chrono::Duration::minutes(15);
				let start = original.start
					+ if edge == "end" {
						chrono::Duration::zero()
					} else {
						step
					};
				let end = original.end
					+ if edge == "start" {
						chrono::Duration::zero()
					} else {
						step
					};
				let _ = update(
					&mut state,
					Message::Event(EventMessage::EventTimeChanged {
						id: original.id.clone(),
						start,
						end,
					}),
				);
				let pending = state
					.calendar
					.pending_move
					.as_ref()
					.expect("recurring timing changes need a scope");
				assert_eq!(pending.scope, None);
				assert_eq!(pending.original, original);
				assert_eq!(state.calendar.event(&original.id).unwrap().start, start);
				assert!(matches!(
					key_message(
						&state,
						Key::Named(keyboard::key::Named::Escape),
						keyboard::Modifiers::default()
					),
					Some(Message::Event(EventMessage::EventMoveCancelled))
				));
				// A stale notification answer cannot bypass scope selection.
				let _ = update(
					&mut state,
					Message::Event(EventMessage::EventMoveConfirmed(false)),
				);
				assert!(state.calendar.pending_move.is_some());
				let _ = update(&mut state, Message::Event(EventMessage::EventMoveCancelled));
				assert_eq!(state.calendar.event(&original.id).unwrap(), &original);
				assert!(state.calendar.pending_time(&original.id).is_none());
			}
		}
	}
}

#[test]
fn recurring_meetings_choose_scope_before_guest_notifications() {
	for scope in [
		calendar::SaveScope::Current,
		calendar::SaveScope::CurrentAndFuture,
		calendar::SaveScope::All,
	] {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let event = state
			.calendar
			.events
			.iter_mut()
			.find(|e| !e.is_task() && !e.all_day)
			.unwrap();
		event.details.recurring_event_id = Some("series".into());
		event.details.attendance.organizer = true;
		event
			.details
			.attendance
			.guests
			.push(calendar::meeting::Guest {
				email: "ada@example.com".into(),
				..Default::default()
			});
		let original = event.clone();
		let step = chrono::Duration::minutes(15);
		let _ = update(
			&mut state,
			Message::Event(EventMessage::EventTimeChanged {
				id: original.id.clone(),
				start: original.start + step,
				end: original.end + step,
			}),
		);
		let _ = update(
			&mut state,
			Message::Event(EventMessage::EventMoveScoped(scope)),
		);
		let pending = state.calendar.pending_move.as_ref().unwrap();
		assert_eq!(pending.scope, Some(scope));
		assert_eq!(pending.original, original);
		let _ = update(&mut state, Message::Event(EventMessage::EventMoveCancelled));
		assert_eq!(state.calendar.event(&original.id).unwrap(), &original);
	}
}

#[test]
fn draft_block_adjusts_and_confirms_into_the_creation_form() {
	let mut state = State::blank();
	let start = calendar::at_clock(state.calendar.day, 9, 0);
	let end = start + chrono::Duration::hours(1);
	state.calendar.begin_draft("primary".into(), start, end);

	// Adjusting updates the draft range and clears the dragging flag.
	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftDragging(true)),
	);
	assert!(state.draft_dragging);
	let adjusted_start = calendar::at_clock(state.calendar.day, 10, 30);
	let adjusted_end = calendar::at_clock(state.calendar.day, 12, 30);
	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftAdjusted {
			start: adjusted_start,
			end: adjusted_end,
		}),
	);
	assert!(!state.draft_dragging);
	let draft = state.calendar.draft.as_ref().unwrap();
	assert_eq!((draft.start, draft.end), (adjusted_start, adjusted_end));

	// Enter confirms; Escape dismisses.
	assert!(matches!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Enter),
			keyboard::Modifiers::default()
		),
		Some(Message::EventDraft(EventDraftMessage::EventDraftConfirmed))
	));
	assert!(matches!(
		key_message(
			&state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default()
		),
		Some(Message::EventDraft(EventDraftMessage::EventDraftCancelled))
	));

	// Confirming opens the unified creation form on Event with the full range,
	// and switching types preserves that range.
	let _ = update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftConfirmed),
	);
	assert!(state.calendar.draft.is_none());
	let inbox = state.inbox.draft.as_ref().unwrap();
	assert_eq!(inbox.kind, Some(calendar::DraftKind::Event));
	let edit = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!((edit.start, edit.end), (adjusted_start, adjusted_end));

	let _ = crate::inbox::creation::select(&mut state, calendar::DraftKind::TimeBlock);
	let block = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!((block.start, block.end), (adjusted_start, adjusted_end));

	let _ = crate::inbox::creation::select(&mut state, calendar::DraftKind::Task);
	let task = state.inbox.draft.as_ref().unwrap().event.as_ref().unwrap();
	assert_eq!((task.start, task.end), (adjusted_start, adjusted_end));

	// Starting a new draft and pressing Escape cancels it cleanly.
	state.inbox.draft = None;
	state.calendar.begin_draft("primary".into(), start, end);
	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	)
	.unwrap();
	let _ = update(&mut state, escape);
	assert!(state.calendar.draft.is_none());
}

#[test]
fn entering_life_migrates_legacy_objectives_once() {
	let mut state = State::blank();
	state.config.projects = serde_json::from_value(serde_json::json!({
		"items": [],
		"areas": [{"id": 1, "name": "Personal", "objectives": [{"id": 10, "name": "Read"}]}]
	}))
	.unwrap();
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life)),
	);
	let area = &state.config.projects.areas[0];
	assert_eq!(area.goals.len(), 1);
	assert_eq!(area.goals[0].name, "General");
	assert_eq!(area.objectives[0].goal, area.goals[0].id);
	assert!(state.save_queued, "migration must be saved");
	let migrated = state.config.projects.clone();
	state.save_queued = false;
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Calendar)),
	);
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life)),
	);
	assert_eq!(state.config.projects, migrated);
	assert!(!state.save_queued);
}

#[test]
fn a_life_area_takes_the_place_of_the_list_until_it_is_gone_back_from() {
	use crate::life::Action;
	use iced::Settings;
	use iced_test::Simulator;

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let _ = update(
		&mut state,
		Message::Life(Action::Open(crate::life::Selection::Area(
			config::PERSONAL_AREA,
		))),
	);
	assert!(state.life_area_open() && !state.life_panel_open());
	assert!(state.editor_window.is_none());

	let size = Size::new(560.0, 900.0);
	{
		// The tabs stay, and the one it is under leads back to the list.
		let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
		for tab in ["Timeline", "Review"] {
			assert!(page.find(tab).is_ok());
		}
		assert!(page.find("Add area").is_err());
		for back in ["Areas", "‹ Back"] {
			let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
			page.click(back).unwrap();
			assert!(
				page.into_messages()
					.any(|message| matches!(message, Message::Life(Action::Close))),
				"{back}"
			);
		}
	}
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		let tab = panel.find("Areas").unwrap().bounds();
		let back = panel.find("‹ Back").unwrap().bounds();
		let title = panel.find("Personal").unwrap().bounds();
		let summary = panel
			.find(iced::widget::Id::new(ui::life::AREA_SUMMARY_ID))
			.unwrap()
			.bounds();
		let vision = panel.find("Vision").unwrap().bounds();
		let goals = panel.find("Goals").unwrap().bounds();
		assert!(tab.y < back.y && back.y < title.y);
		assert!(title.y < summary.y && summary.y < vision.y && vision.y < goals.y);
		assert!(panel.find("Personal").is_ok());
		assert!(panel.find("Objectives without a goal").is_err());
		assert!(panel.find("Add objective").is_err());
		panel.click("Add goal").unwrap();
		assert!(panel.into_messages().any(|message| matches!(
			message,
			Message::Life(Action::ToggleAdd(crate::life::Adding::Goal))
		)));
	}
	state.save_queued = false;
	let _ = update(
		&mut state,
		Message::Life(Action::SummaryEdited(text_editor::Action::Move(
			text_editor::Motion::DocumentEnd,
		))),
	);
	assert!(!state.save_queued);
	let messages = {
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		panel
			.click(iced::widget::Id::new(ui::life::AREA_SUMMARY_ID))
			.unwrap();
		panel.typewrite("A balanced life");
		panel.into_messages().collect::<Vec<_>>()
	};
	assert!(!messages.is_empty());
	for message in messages {
		let _ = update(&mut state, message);
	}
	assert!(state.save_queued);
	let area = state
		.config
		.projects
		.area_mut(config::PERSONAL_AREA)
		.unwrap();
	assert_eq!(area.summary, "A balanced life");
	assert!(area.vision.is_empty());
	area.vision = "# A calm future".into();
	let _ = update(
		&mut state,
		Message::Life(Action::SummaryEdited(text_editor::Action::SelectAll)),
	);
	let _ = update(
		&mut state,
		Message::Life(Action::SummaryEdited(text_editor::Action::Edit(
			text_editor::Edit::Backspace,
		))),
	);
	assert!(
		state
			.config
			.projects
			.area(config::PERSONAL_AREA)
			.unwrap()
			.summary
			.trim()
			.is_empty()
	);
	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	)
	.unwrap();
	let _ = update(&mut state, escape);
	assert!(state.life.open.is_none());
	assert_eq!(state.screen, Screen::Life);

	// Back on the list, its card says only what it is about.
	state
		.config
		.projects
		.area_mut(config::PERSONAL_AREA)
		.unwrap()
		.summary = "A balanced life".into();
	{
		let mut list = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(list.find("A balanced life").is_ok());
		assert!(list.find("A calm future").is_err());
		assert!(list.find("‹ Back").is_err());
	}

	// Another page leaves the area, while returning to this one does not.
	for (page, open) in [
		(crate::life::Page::Areas, true),
		(crate::life::Page::Timeline, false),
	] {
		let _ = update(
			&mut state,
			Message::Life(Action::Open(crate::life::Selection::Area(
				config::PERSONAL_AREA,
			))),
		);
		let _ = update(&mut state, Message::Life(Action::ShowPage(page)));
		assert_eq!(state.life_area_open(), open);
	}
	// It opens under Areas from wherever it is opened.
	let _ = update(
		&mut state,
		Message::Life(Action::Open(crate::life::Selection::Area(
			config::PERSONAL_AREA,
		))),
	);
	assert_eq!(state.life.page, crate::life::Page::Areas);
}

#[test]
fn other_area_shows_only_unassigned_items_and_has_no_editors() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let project = state.config.projects.add("Unassigned project".into());
	let assigned = state.config.projects.add("Assigned project".into());
	let mut habit = crate::habits::Habit::new("assigned", "Assigned habit");
	habit.area = config::PERSONAL_AREA;
	state.habits.library.habits.push(habit);
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("loose", "Unassigned habit"));
	let _ = update(
		&mut state,
		Message::Life(Action::MoveProject(assigned, config::PERSONAL_AREA)),
	);
	let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
	let messages = {
		let mut list = Simulator::with_size(Settings::default(), size, ui::view(&state));
		list.click("Other").unwrap();
		list.into_messages().collect::<Vec<_>>()
	};
	for message in messages {
		let _ = update(&mut state, message);
	}
	assert_eq!(
		state.life.open.as_ref().unwrap().selection,
		Selection::Area(config::OTHER_AREA)
	);
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(
			panel
				.find(iced::widget::Id::new(ui::life::AREA_SUMMARY_ID))
				.is_err()
		);
	}
	let _ = update(
		&mut state,
		Message::Life(Action::MoveProject(project, config::PERSONAL_AREA)),
	);
	let _ = update(
		&mut state,
		Message::Life(Action::MoveHabit("loose".into(), config::PERSONAL_AREA)),
	);
	let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
	assert!(panel.find("Unassigned project").is_err());
	assert!(panel.find("Unassigned habit").is_err());
}

#[test]
fn other_area_is_listed_only_while_something_is_unassigned() {
	use crate::life::Action;
	use iced::Settings;
	use iced_test::Simulator;

	fn listed(state: &State) -> bool {
		let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
		let mut list = Simulator::with_size(Settings::default(), size, ui::view(state));
		assert!(list.find("Personal").is_ok());
		list.find("Other").is_ok()
	}

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	state.config.projects.items.clear();
	state.habits.library.habits.clear();
	assert!(!listed(&state));

	let project = state.config.projects.add("Trail plan".into());
	assert!(listed(&state));
	let _ = update(
		&mut state,
		Message::Life(Action::MoveProject(project, config::PERSONAL_AREA)),
	);
	assert!(!listed(&state));

	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("walk", "Walk"));
	assert!(listed(&state));
	let _ = update(
		&mut state,
		Message::Life(Action::MoveHabit("walk".into(), config::PERSONAL_AREA)),
	);
	assert!(!listed(&state));
}

#[test]
fn an_area_lists_items_under_their_goals_without_opening_a_goal() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let projects = &mut state.config.projects;
	let goal = projects
		.add_goal(config::PERSONAL_AREA, "Get fit".into())
		.unwrap();
	let second = projects
		.add_goal(config::PERSONAL_AREA, "Explore".into())
		.unwrap();
	let project = projects.add("Trail plan".into());
	projects
		.items
		.iter_mut()
		.find(|p| p.id == project)
		.unwrap()
		.area = config::PERSONAL_AREA;
	projects.set_project_goal(project, Some(second));
	let mut habit = crate::habits::Habit::new("walk", "Walk every morning");
	habit.area = config::PERSONAL_AREA;
	state.habits.library.habits.push(habit);

	let _ = update(
		&mut state,
		Message::Life(Action::Open(Selection::Area(config::PERSONAL_AREA))),
	);
	let size = Size::new(ui::life::PANEL_WIDTH, 1200.0);
	let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
	let fit = panel.find("Get fit").unwrap().bounds();
	let walk = panel.find("Walk every morning").unwrap().bounds();
	let explore = panel.find("Explore").unwrap().bounds();
	let plan = panel.find("Trail plan").unwrap().bounds();
	assert!(fit.y < walk.y && walk.y < explore.y && explore.y < plan.y);
	assert!(state.life.beside.is_none());
	assert_eq!(
		state
			.config
			.projects
			.habit_goal(state.habits.library.habit("walk").unwrap()),
		Some(goal)
	);
}

/// An area with a goal reached by two objectives, one of them carried out by a
/// habit and a project, and a goal with none.
fn life_area_with_objectives() -> (State, [u64; 2], [u64; 2]) {
	use crate::life::{Action, Selection};

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let area = config::PERSONAL_AREA;
	let projects = &mut state.config.projects;
	let goals = ["Get fit", "Relax more"].map(|name| projects.add_goal(area, name.into()).unwrap());
	projects.goal_mut(goals[0]).unwrap().description = "Feel better".into();
	let objectives = ["Weigh 80 kg", "Buy shoes"]
		.map(|name| projects.add_objective(area, goals[0], name.into()).unwrap());
	let project = projects.add("Trail plan".into());
	let habit = |id: &str, name: &str| {
		let mut habit = crate::habits::Habit::new(id, name);
		habit.area = area;
		habit
	};
	state
		.habits
		.library
		.habits
		.push(habit("walk", "Walk daily"));
	state.habits.library.habits.push(habit("read", "Read"));
	for action in [
		Action::Open(Selection::Objective(objectives[0])),
		Action::Measure(objectives[0], config::Measure::Number),
		Action::Baseline("90".into()),
		Action::Target("80".into()),
		Action::CheckInValue("85".into()),
		Action::CheckIn,
		Action::Focus(objectives[0], true),
		Action::AddHabit(objectives[0], "walk".into()),
		Action::LinkProject(objectives[0], project),
		Action::Close,
		Action::Open(Selection::Area(area)),
	] {
		let _ = update(&mut state, Message::Life(action));
	}
	(state, goals, objectives)
}

#[test]
fn a_goal_card_lists_its_objectives_and_opens_them_beside_the_area() {
	use crate::life::{Action, Adding, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let (mut state, goals, objectives) = life_area_with_objectives();
	let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
	let messages = {
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		let fit = panel.find("Get fit").unwrap().bounds();
		let about = panel.find("Feel better").unwrap().bounds();
		let weigh = panel.find("Weigh 80 kg").unwrap().bounds();
		let shoes = panel.find("Buy shoes").unwrap().bounds();
		let relax = panel.find("Relax more").unwrap().bounds();
		assert!(fit.y < about.y && about.y < weigh.y && weigh.y < shoes.y && shoes.y < relax.y);
		assert!(panel.find("50% · No due date").is_ok());
		// Only the goal with no objective says what it is missing.
		let missing = panel.find("+ Objective").unwrap().bounds();
		assert!(missing.y > shoes.y);
		panel.click("Weigh 80 kg").unwrap();
		panel.into_messages().collect::<Vec<_>>()
	};
	assert!(messages.iter().any(|message| matches!(
		message,
		Message::Life(Action::OpenBeside(Selection::Objective(id))) if *id == objectives[0]
	)));
	for message in messages {
		let _ = update(&mut state, message);
	}
	assert_eq!(
		state.life.beside.as_ref().unwrap().selection,
		Selection::Objective(objectives[0])
	);

	// An objective is added under its goal's card, and opens to be filled in.
	let life = |state: &mut State, action| {
		let _ = update(state, Message::Life(action));
	};
	life(&mut state, Action::ToggleAdd(Adding::ObjectiveOf(goals[1])));
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(
			panel
				.find(iced::widget::Id::new(
					Adding::ObjectiveOf(goals[1]).input_id()
				))
				.is_ok()
		);
	}
	life(&mut state, Action::NewObjective("Nap on Sundays".into()));
	life(&mut state, Action::AddObjective);
	let area = state.config.projects.area(config::PERSONAL_AREA).unwrap();
	let added = area.objectives_of(goals[1]).next().unwrap();
	assert_eq!(added.name, "Nap on Sundays");
	assert!(added.start.is_some());
	assert_eq!(
		state.life.beside.as_ref().unwrap().selection,
		Selection::Objective(added.id)
	);
	assert!(
		state
			.life
			.open
			.as_ref()
			.unwrap()
			.adding_objective_to
			.is_none()
	);
}

#[test]
fn an_objective_keeps_its_habits_and_projects_apart() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let (mut state, _, objectives) = life_area_with_objectives();
	let life = |state: &mut State, action| {
		let _ = update(state, Message::Life(action));
	};
	life(&mut state, Action::Close);
	life(
		&mut state,
		Action::Open(Selection::Objective(objectives[0])),
	);
	let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		let mut y = |caption: &str| panel.find(caption).unwrap().bounds().y;
		let order = [
			"Check in",
			"Status",
			"Goal",
			"Dates",
			"Progress",
			"Carried out by",
			"Habits",
			"Walk daily",
			"Projects",
			"Other/Trail plan",
		]
		.map(&mut y);
		assert!(order.is_sorted(), "{order:?}");
		// A project says how much is left to do, which a habit has none of.
		assert!((y("0 open tasks") - y("Other/Trail plan")).abs() < 4.0);
		assert!(panel.find("Focus this week").is_ok());
		assert!(panel.find("Remove objective").is_err());
	}

	// Removing it is in the menu, and still waits for a yes.
	life(&mut state, Action::MoreMenu);
	assert!(state.life.open.as_ref().unwrap().more_menu);
	life(&mut state, Action::Remove);
	let open = state.life.open.as_ref().unwrap();
	assert!(open.confirm_remove && !open.more_menu);
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		assert!(panel.find("Keep").is_ok());
	}
	life(&mut state, Action::CancelRemove);

	// Without a measure, it is marked done on its page.
	life(
		&mut state,
		Action::Open(Selection::Objective(objectives[1])),
	);
	let messages = {
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		panel.click("Mark as done").unwrap();
		panel.into_messages().collect::<Vec<_>>()
	};
	for message in messages {
		let _ = update(&mut state, message);
	}
	let (_, shoes) = state.config.projects.find_objective(objectives[1]).unwrap();
	assert_eq!(shoes.status, config::Status::Done);
	let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
	assert!(panel.find("Reopen").is_ok());
}

#[test]
fn a_goals_status_is_beside_removing_it() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let (mut state, goals, _) = life_area_with_objectives();
	let size = Size::new(ui::life::PANEL_WIDTH, 1200.0);
	// A goal with objectives says why it can not be removed instead.
	for (goal, beside) in [
		(
			goals[0],
			"Move or remove this goal's objectives before removing the goal.",
		),
		(goals[1], "Remove goal"),
	] {
		let _ = update(
			&mut state,
			Message::Life(Action::OpenBeside(Selection::Goal(goal))),
		);
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		assert!(panel.find("Progress").is_err());
		assert!(panel.find("Worked out from its objectives.").is_err());
		let remove = panel.find(beside).unwrap().bounds();
		// A dropdown has no text to be found by. Ctrl and the wheel over it
		// choose the status after Active.
		panel.point_at(iced::Point::new(remove.x - 32.0, remove.center_y()));
		let _ = panel.simulate([
			iced::Event::Keyboard(keyboard::Event::ModifiersChanged(
				keyboard::Modifiers::COMMAND,
			)),
			iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
				delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
			}),
		]);
		for message in panel.into_messages().collect::<Vec<_>>() {
			let _ = update(&mut state, message);
		}
		let (_, goal) = state.config.projects.find_goal(goal).unwrap();
		assert_eq!(goal.status, config::Status::Paused);
	}
}

/// Habits and projects hang under the objectives they carry out, set in from
/// them, and those with no objective follow in line with the objectives.
#[test]
fn shown_items_sit_under_the_objectives_they_carry_out() {
	use crate::life::{Action, Adding, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let (mut state, goals, objectives) = life_area_with_objectives();
	let life = |state: &mut State, action| {
		let _ = update(state, Message::Life(action));
	};
	let projects = &mut state.config.projects;
	let trail = projects.items.iter().find(|p| p.name == "Trail plan");
	let trail = trail.unwrap().id;
	projects
		.items
		.iter_mut()
		.for_each(|p| p.area = config::PERSONAL_AREA);
	projects.set_project_goal(trail, Some(goals[1]));

	let size = Size::new(ui::life::PANEL_WIDTH, 1200.0);
	{
		let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
		let mut at = |caption: &str| page.find(caption).unwrap().bounds();
		let (weigh, walk, plan) = (at("Weigh 80 kg"), at("Walk daily"), at("Trail plan"));
		let (shoes, read, relax) = (at("Buy shoes"), at("Read"), at("Relax more"));
		// Its objective decides where a project goes, whatever goal it has.
		assert!(weigh.y < walk.y && walk.y < plan.y && plan.y < shoes.y);
		assert!(shoes.y < read.y && read.y < relax.y);
		assert!(walk.x > weigh.x && (walk.x - plan.x).abs() < 1.0);
		assert!((read.x - shoes.x).abs() < 1.0);
		assert!(page.find("Habits").is_err());
		page.click("Trail plan").unwrap();
		assert!(page.into_messages().any(|message| matches!(
			message,
			Message::Life(Action::OpenBeside(Selection::Project(id))) if id == trail
		)));
	}

	// Done, its objective still has them.
	life(
		&mut state,
		Action::ObjectiveStatus(objectives[0], config::Status::Done),
	);
	// A project is added to the goal from the end of its card.
	life(&mut state, Action::ToggleAdd(Adding::ProjectOf(goals[1])));
	{
		let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(page.find("Walk daily").is_ok());
		let input = iced::widget::Id::new(Adding::ProjectOf(goals[1]).input_id());
		assert!(page.find(input).is_ok());
	}
	life(&mut state, Action::AddProject(goals[1]));
	let open = state.life.open.as_ref().unwrap();
	assert!(open.new_projects[&goals[1]].error.is_some());
	life(&mut state, Action::NewProject(goals[1], "Hammock".into()));
	life(&mut state, Action::AddProject(goals[1]));
	assert!(
		state
			.life
			.open
			.as_ref()
			.unwrap()
			.adding_project_to
			.is_none()
	);
	let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
	let relax = page.find("Relax more").unwrap().bounds();
	assert!(page.find("Hammock").unwrap().bounds().y > relax.y);
}

/// Writes the Life pages as images to `ZENOSYNE_LIFE_PREVIEW`, to look over.
#[test]
fn life_preview() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let Some(folder) = std::env::var_os("ZENOSYNE_LIFE_PREVIEW") else {
		return;
	};
	let (mut state, goals, objectives) = life_area_with_objectives();
	let life = |state: &mut State, action| {
		let _ = update(state, Message::Life(action));
	};
	let today = crate::life::today();
	let day = |days: i64| (today + chrono::Duration::days(days)).to_string();
	state
		.config
		.projects
		.area_mut(config::PERSONAL_AREA)
		.unwrap()
		.vision = "To **do well** means doing things that are not always glamorous.\n\nThat takes consistency.".into();
	life(&mut state, Action::Start(objectives[0], day(-20)));
	life(&mut state, Action::Due(objectives[0], day(10)));
	life(
		&mut state,
		Action::OpenBeside(Selection::Objective(objectives[0])),
	);
	let area = config::PERSONAL_AREA;
	let loose = state.config.projects.add("Buy a bike".into());
	life(&mut state, Action::MoveProject(loose, area));
	state
		.config
		.projects
		.set_project_goal(loose, Some(goals[0]));
	life(&mut state, Action::AddHabit(objectives[1], "read".into()));
	let save = |state: &State, name: String, width: f32, window: bool| {
		let theme = crate::theme::Catalog::built_in()
			.resolve(&state.config.appearance.theme)
			.theme
			.clone();
		let page = if window {
			ui::editor_window(state)
		} else {
			ui::view(state)
		};
		let mut page = Simulator::with_size(Settings::default(), Size::new(width, 760.0), page);
		let image = page.snapshot(&theme).unwrap();
		let path = std::path::Path::new(&folder).join(name);
		assert!(image.matches_image(path).unwrap());
	};
	for scheme in ["Light", "Dark"] {
		state.config.appearance.theme = scheme.into();
		life(&mut state, Action::Close);
		life(&mut state, Action::Open(Selection::Area(area)));
		save(&state, format!("area-{scheme}"), 480.0, false);
		for (name, beside) in [
			("number", Selection::Objective(objectives[0])),
			("undated", Selection::Objective(objectives[1])),
			("goal", Selection::Goal(goals[0])),
			("goal-empty", Selection::Goal(goals[1])),
		] {
			life(&mut state, Action::OpenBeside(beside));
			save(
				&state,
				format!("{name}-{scheme}"),
				ui::life::PANEL_WIDTH,
				true,
			);
		}
		save(&state, format!("items-{scheme}"), 480.0, false);
		life(&mut state, Action::OpenHabit("walk".into()));
		save(&state, format!("items-habit-{scheme}"), 480.0, false);
		life(&mut state, Action::CloseHabit);
		let adding = crate::life::Adding::ProjectOf(goals[0]);
		life(&mut state, Action::ToggleAdd(adding));
		save(&state, format!("items-narrow-{scheme}"), 300.0, false);
		life(
			&mut state,
			Action::Open(Selection::Area(config::OTHER_AREA)),
		);
		save(&state, format!("other-{scheme}"), 480.0, false);
	}
}

#[test]
fn a_goal_picked_from_an_area_opens_in_a_panel_beside_it() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;
	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let _ = update(
		&mut state,
		Message::Life(Action::Open(Selection::Area(config::PERSONAL_AREA))),
	);
	let _ = update(&mut state, Message::Life(Action::NewGoal("Get fit".into())));
	let _ = update(&mut state, Message::Life(Action::AddGoal));
	let goal = state
		.config
		.projects
		.area(config::PERSONAL_AREA)
		.unwrap()
		.goals[0]
		.id;

	// Clicking the goal's card opens it beside the area.
	let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
	let messages = {
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		panel.click("Get fit").unwrap();
		panel.into_messages().collect::<Vec<_>>()
	};
	assert!(messages.iter().any(|message| matches!(
		message,
		Message::Life(Action::OpenBeside(Selection::Goal(id))) if *id == goal
	)));
	for message in messages {
		let _ = update(&mut state, message);
	}
	assert_eq!(state.editor_window_size.width, ui::life::PANEL_WIDTH);

	// The area's page stays, and what is done on the goal's is sent to it.
	{
		let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(page.find("Vision").is_ok());
		assert!(page.find("Get fit").is_ok());
	}
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		assert!(panel.find("Vision").is_err());
		assert!(panel.find("Add objective").is_ok());
		panel.click("Add objective").unwrap();
		assert!(panel.into_messages().any(|message| matches!(
			message,
			Message::Life(Action::Beside(action))
				if matches!(*action, Action::ToggleAdd(crate::life::Adding::Objective))
		)));
	}

	// Escape closes the goal first, then the area.
	for open in [true, false] {
		let escape = key_message(
			&state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default(),
		)
		.unwrap();
		let _ = update(&mut state, escape);
		assert!(state.life.beside.is_none());
		assert_eq!(state.life.open.is_some(), open);
	}
	assert!(state.editor_window.is_none());
}

#[test]
fn life_lists_show_names_and_summaries_with_add_beside_their_headings() {
	use crate::life::{Action, Adding, Selection};
	use iced::Settings;
	use iced::widget::Id;
	use iced_test::Simulator;

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let life = |state: &mut State, action| {
		let _ = update(state, Message::Life(action));
	};
	let area = config::PERSONAL_AREA;
	state.config.projects.area_mut(area).unwrap().summary = "Looking after myself".into();
	life(&mut state, Action::Open(Selection::Area(area)));
	for name in ["Get fit", "Learn piano"] {
		life(&mut state, Action::NewGoal(name.into()));
		life(&mut state, Action::AddGoal);
	}
	let goals: Vec<u64> = state
		.config
		.projects
		.area(area)
		.unwrap()
		.goals
		.iter()
		.map(|goal| goal.id)
		.collect();
	let (fit, piano) = (goals[0], goals[1]);
	let goal = state.config.projects.goal_mut(fit).unwrap();
	goal.description = "Run three times a week".into();
	goal.why = "To keep up with the kids".into();
	life(&mut state, Action::GoalStatus(piano, config::Status::Done));
	state
		.config
		.projects
		.add_objective(area, fit, "Run 5 km".into())
		.unwrap();
	life(&mut state, Action::NewProject(fit, "Garden".into()));
	life(&mut state, Action::AddProject(fit));
	let mut habit = crate::habits::Habit::new("walk", "Walk");
	habit.area = area;
	state.habits.library.habits.push(habit);
	life(&mut state, Action::Close);

	// The area's card has its name and summary, with nothing counted.
	let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
	let messages = {
		let mut list = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(list.find("Looking after myself").is_ok());
		assert!(
			list.find("1 goal · 1 objective · 1 project · 1 habit")
				.is_err()
		);
		// Add sits beside the page's tabs, above the list, with its box put away.
		let tab = list.find("Areas").unwrap().bounds();
		let add = list.find("Add area").unwrap().bounds();
		let card = list.find("Personal").unwrap().bounds();
		assert!(add.x > tab.x + tab.width);
		assert!((add.center_y() - tab.center_y()).abs() < add.height);
		assert!(add.y + add.height < card.y);
		assert!(list.find(Id::new(Adding::Area.input_id())).is_err());
		list.click("Add area").unwrap();
		list.into_messages().collect::<Vec<_>>()
	};
	assert!(
		messages
			.iter()
			.any(|message| matches!(message, Message::Life(Action::ToggleAdd(Adding::Area))))
	);
	for message in messages {
		let _ = update(&mut state, message);
	}
	{
		let mut list = Simulator::with_size(Settings::default(), size, ui::view(&state));
		let input = list
			.find(Id::new(Adding::Area.input_id()))
			.unwrap()
			.bounds();
		let card = list.find("Personal").unwrap().bounds();
		assert!(input.y < card.y);
		assert!(list.find("Cancel").is_ok());
		assert!(list.find("Add area").is_err());
	}

	life(&mut state, Action::Open(Selection::Area(area)));
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		let metrics = ui::layout::Metrics::of(size);
		// Bigger title and headings than before.
		let title = panel.find("Personal").unwrap().bounds();
		assert!(title.height >= metrics.label() + 13.0);
		let heading = panel.find("Goals").unwrap().bounds();
		assert!(heading.height >= metrics.label() + 7.0);
		let add = panel.find("Add goal").unwrap().bounds();
		assert!(add.x > heading.x);
		assert!((add.center_y() - heading.center_y()).abs() < add.height);
		assert!(panel.find(Id::new(Adding::Goal.input_id())).is_err());
		// With goals, projects and habits are listed under them, a project as
		// only its name.
		assert!(panel.find("Add project").is_err());
		assert!(panel.find("Garden").is_ok());
		assert!(panel.find("0 open tasks").is_err());
		assert!(panel.find("Walk").is_ok());
		// An active goal shows its summary and objectives, and nothing of
		// why or its status. The done one is not listed.
		assert!(panel.find("Get fit").is_ok());
		assert!(panel.find("Run three times a week").is_ok());
		assert!(panel.find("To keep up with the kids").is_err());
		assert!(panel.find("Run 5 km").is_ok());
		assert!(panel.find("Learn piano").is_err());
	}

	// Choosing another progress lists the goals with it.
	life(&mut state, Action::GoalFilter(config::Status::Done));
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(panel.find("Learn piano").is_ok());
		assert!(panel.find("Get fit").is_err());
	}
	life(&mut state, Action::GoalFilter(config::Status::Paused));
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(panel.find("No paused goals.").is_ok());
	}

	// Add shows the box under the heading, which goes once the goal is added.
	life(&mut state, Action::ToggleAdd(Adding::Goal));
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		let heading = panel.find("Goals").unwrap().bounds();
		let input = panel
			.find(Id::new(Adding::Goal.input_id()))
			.unwrap()
			.bounds();
		assert!(input.y > heading.y);
		assert!(panel.find("Add goal").is_err());
	}
	life(&mut state, Action::NewGoal("Sleep well".into()));
	life(&mut state, Action::AddGoal);
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(panel.find("Sleep well").is_ok());
		assert!(panel.find(Id::new(Adding::Goal.input_id())).is_err());
	}
}

#[test]
fn a_habit_picked_from_an_area_opens_its_page_beside_it() {
	use crate::life::{Action, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let mut habit = crate::habits::Habit::new("walk", "Walk");
	habit.area = config::PERSONAL_AREA;
	state.habits.library.habits.push(habit);
	let _ = update(
		&mut state,
		Message::Life(Action::Open(Selection::Area(config::PERSONAL_AREA))),
	);

	// The habit's row opens it, and has no area picker of its own.
	let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
	let messages = {
		let mut panel = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(panel.find("Life area").is_err());
		panel.click("Walk").unwrap();
		panel.into_messages().collect::<Vec<_>>()
	};
	assert!(messages.iter().any(|message| matches!(
		message,
		Message::Life(Action::OpenHabit(id)) if id == "walk"
	)));
	for message in messages {
		let _ = update(&mut state, message);
	}
	assert!(state.life_habit_open());
	assert_eq!(state.habits.selected.as_deref(), Some("walk"));
	assert_eq!(state.overlay_panes(), [Pane::Life]);
	assert_eq!(state.editor_window_size.width, ui::life::PANEL_WIDTH);

	// Both pages show, the habit's with the area it is in.
	{
		let mut page = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(page.find("Goals").is_ok());
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		assert!(panel.find("Goals").is_err());
		assert!(panel.find("Overview").is_ok());
		assert!(panel.find("Life area").is_ok());
	}
	// It is the habit's page from the Habits tab, which has the picker too.
	{
		let size = Size::new(ui::habits::PANEL_WIDTH, 900.0);
		let metrics = ui::layout::Metrics::of(size);
		let mut page = Simulator::with_size(
			Settings::default(),
			size,
			ui::habits::panel(&state, &metrics),
		);
		assert!(page.find("Life area").is_ok());
	}
	// Close dismisses the habit while its Life area stays open.
	{
		let size = Size::new(ui::life::PANEL_WIDTH, 900.0);
		let metrics = ui::layout::Metrics::of(size);
		let mut page = Simulator::with_size(
			Settings::default(),
			size,
			ui::life::habit_panel(&state, &metrics),
		);
		page.click("Close").unwrap();
		let messages: Vec<_> = page.into_messages().collect();
		assert!(
			messages
				.iter()
				.any(|message| matches!(message, Message::Life(Action::CloseHabit))),
			"{messages:?}"
		);
		assert!(
			!messages
				.iter()
				.any(|message| matches!(message, Message::Habits(_)))
		);
	}

	// An event opened from it goes beside it, and Escape closes that first.
	state.calendar.open_event = Some("event".into());
	assert_eq!(state.overlay_panes(), [Pane::Life, Pane::Detail]);
	let escape = |state: &State| {
		key_message(
			state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default(),
		)
		.unwrap()
	};
	assert!(matches!(
		escape(&state),
		Message::Event(EventMessage::EventClosed)
	));
	state.calendar.open_event = None;

	// Escape closes the habit, leaving the area open.
	let message = escape(&state);
	assert!(matches!(message, Message::Life(Action::CloseHabit)));
	let _ = update(&mut state, message);
	assert!(!state.life_habit_open());
	assert!(state.habits.selected.is_none());
	assert!(state.life_area_open() && !state.life_panel_open());
	assert!(state.overlay_panes().is_empty());

	// Opening a goal beside the area takes the habit's place.
	let _ = update(&mut state, Message::Life(Action::OpenHabit("walk".into())));
	assert!(state.life_habit_open());
	let _ = update(&mut state, Message::Life(Action::NewGoal("Rest".into())));
	let _ = update(&mut state, Message::Life(Action::AddGoal));
	let goal = state
		.config
		.projects
		.area(config::PERSONAL_AREA)
		.unwrap()
		.goals[0]
		.id;
	let _ = update(
		&mut state,
		Message::Life(Action::OpenBeside(Selection::Goal(goal))),
	);
	assert!(!state.life_habit_open());
	assert!(state.life_beside_open());
	assert!(state.habits.selected.is_none());
}

#[test]
fn closing_the_life_side_window_leaves_the_area_open() {
	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let _ = update(
		&mut state,
		Message::Life(crate::life::Action::Open(crate::life::Selection::Area(
			config::PERSONAL_AREA,
		))),
	);
	let goal = state
		.config
		.projects
		.add_goal(config::PERSONAL_AREA, "Rest".into())
		.unwrap();
	let _ = update(
		&mut state,
		Message::Life(crate::life::Action::OpenBeside(
			crate::life::Selection::Goal(goal),
		)),
	);
	let editor = state.editor_window.unwrap();
	let _ = update(
		&mut state,
		Message::System(SystemMessage::WindowClosed(editor)),
	);
	assert!(state.life.beside.is_none());
	assert!(state.life_area_open());
	assert!(state.editor_window.is_none());
}

#[test]
fn an_opened_occurrence_shows_its_series_repeat_rule_unless_it_was_already_changed() {
	for already_changed in [false, true] {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let event = state
			.calendar
			.events
			.iter_mut()
			.find(|e| !e.is_task() && !e.all_day)
			.unwrap();
		event.details.habit = false;
		event.details.recurring_event_id = Some("series".into());
		event.details.recurrence.clear();
		let event = event.clone();
		let mut draft = calendar::EditDraft::from_event(&event);
		draft.recurrence_changed = already_changed;
		let before = draft.rule.clone();
		state.calendar.open_event = Some(event.id.clone());
		state.calendar.edit_draft = Some(draft);

		let mut master = event.clone();
		master.id = "series".into();
		master.details.recurring_event_id = None;
		master.details.recurrence = vec!["RRULE:FREQ=WEEKLY;BYDAY=MO,WE".into()];
		let loaded = calendar::EditDraft::from_habit_occurrence(&event, &master);
		let _ = update(
			&mut state,
			Message::Event(EventMessage::SeriesRuleLoaded(
				event.id.clone(),
				Ok((event.clone(), loaded.clone())),
			)),
		);

		let draft = state.calendar.edit_draft.as_ref().unwrap();
		assert!(!draft.loading);
		if already_changed {
			assert_eq!(draft.rule, before);
			assert_eq!(draft.series_id, None);
		} else {
			assert_eq!(draft.rule, loaded.rule);
			assert_eq!(draft.series_id.as_deref(), Some("series"));
		}
	}
}

#[test]
fn every_life_page_and_panel_renders_with_goals_objectives_and_reviews() {
	use crate::life::{Action, Page, Selection};
	use iced::Settings;
	use iced_test::Simulator;

	let mut state = State::blank();
	state.screen = Screen::Life;
	state.main_window = Some(window::Id::unique());
	let life = |state: &mut State, action| {
		let _ = update(state, Message::Life(action));
	};
	life(&mut state, Action::NewName("Health".into()));
	life(&mut state, Action::Add);
	let health = state.config.projects.areas[1].id;
	life(&mut state, Action::NewGoal("Run a marathon".into()));
	life(&mut state, Action::AddGoal);
	let goal = state.config.projects.areas[1].goals[0].id;
	life(&mut state, Action::Open(Selection::Goal(goal)));
	for name in ["Run 30 km a week", "Finish a half", "Stretch daily"] {
		life(&mut state, Action::NewObjective(name.into()));
		life(&mut state, Action::AddObjective);
	}
	let ids: Vec<u64> = state.config.projects.areas[1]
		.objectives
		.iter()
		.map(|o| o.id)
		.collect();
	life(&mut state, Action::Measure(ids[0], config::Measure::Number));
	life(&mut state, Action::Open(Selection::Objective(ids[0])));
	life(&mut state, Action::Baseline("0".into()));
	life(&mut state, Action::Target("30".into()));
	life(&mut state, Action::CheckInValue("12".into()));
	life(&mut state, Action::CheckIn);
	life(&mut state, Action::Focus(ids[0], true));
	life(
		&mut state,
		Action::DueBy(ids[0], crate::life::Horizon::Month),
	);
	life(
		&mut state,
		Action::Measure(ids[1], config::Measure::Milestones),
	);
	life(&mut state, Action::Open(Selection::Objective(ids[1])));
	life(&mut state, Action::NewMilestone("10k".into()));
	life(&mut state, Action::AddMilestone);
	life(&mut state, Action::Due(ids[1], "2020-01-01".into()));
	life(&mut state, Action::Measure(ids[2], config::Measure::Habits));
	let size = Size::new(560.0, 900.0);
	life(&mut state, Action::ShowPage(Page::Timeline));
	{
		let mut view = Simulator::with_size(Settings::default(), size, ui::view(&state));
		assert!(view.find("Run 30 km a week").is_ok());
	}

	let project = state.config.projects.items[0].id;
	life(&mut state, Action::LinkProject(ids[0], project));
	for selection in [
		Selection::Area(health),
		Selection::Goal(goal),
		Selection::Objective(ids[0]),
		Selection::Objective(ids[1]),
		Selection::Objective(ids[2]),
		Selection::Project(project),
	] {
		life(&mut state, Action::Open(selection));
		let page = match selection {
			Selection::Area(_) => ui::view(&state),
			_ => ui::editor_window(&state),
		};
		let mut panel = Simulator::with_size(Settings::default(), size, page);
		let kind = match selection {
			Selection::Area(_) => "Area",
			Selection::Goal(_) => "Goal",
			Selection::Objective(_) => "Objective",
			Selection::Project(_) => "Project",
		};
		assert!(panel.find(kind).is_ok(), "{kind} chip");
	}
	// The project page starts with its summary and ends with its tasks, and
	// links an objective without leaving for the objective's page.
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		let mut top = |caption: &str| panel.find(caption).unwrap().bounds().y;
		let tops = [
			top("Summary"),
			top("Related objectives"),
			top("Details"),
			top("Open tasks"),
		];
		assert!(tops.is_sorted(), "{tops:?}");
		// A dropdown draws its own text, so it is found by its place above
		// Details, and its first choice by its place under it.
		let details = panel.find("Details").unwrap().bounds();
		for y in [details.y - 34.0, details.y - 6.0] {
			let position = iced::Point::new(details.x + 20.0, y);
			panel.point_at(position);
			let _ = panel.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
				position,
			})]);
			let _ = panel.simulate(iced_test::simulator::click());
		}
		let linked: Vec<_> = panel
			.into_messages()
			.filter_map(|message| match message {
				Message::Life(Action::LinkProject(objective, to)) => Some((objective, to)),
				_ => None,
			})
			.collect();
		assert_eq!(linked, [(ids[1], project)]);
	}
	life(&mut state, Action::Rename("Thesis".into()));
	{
		let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		panel.click("Thesis").unwrap();
		assert!(
			panel
				.into_messages()
				.any(|message| matches!(message, Message::Life(Action::EditTitle)))
		);
	}
	let mut panel = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
	panel.click("‹ Back").unwrap();
	assert!(
		panel
			.into_messages()
			.any(|message| matches!(message, Message::Life(Action::Back)))
	);
}

#[test]
fn opening_a_popup_replaces_the_one_on_show() {
	let mut state = State::blank();
	let toggles = [
		(
			Message::Navigation(NavigationMessage::ViewMenuToggled),
			Popup::ViewMenu,
		),
		(
			Message::Navigation(NavigationMessage::MoreMenuToggled),
			Popup::MoreMenu,
		),
		(
			Message::Calendar(CalendarMessage::CalendarMenuToggled),
			Popup::CalendarMenu,
		),
		(
			Message::Calendar(CalendarMessage::CalendarSearchToggled),
			Popup::CalendarSearch,
		),
		(
			Message::Calendar(CalendarMessage::CalendarOtherToggled),
			Popup::CalendarOther,
		),
		(
			Message::Navigation(NavigationMessage::ClockToggled),
			Popup::Clock,
		),
	];
	for (message, popup) in toggles {
		let _ = update(&mut state, message.clone());
		assert_eq!(state.popup, Some(popup));
		let _ = update(&mut state, message.clone());
		assert_eq!(state.popup, None, "{popup:?} closes itself");
		let _ = update(&mut state, message);
	}
}

#[test]
fn escape_puts_away_the_popup_on_show() {
	for popup in [
		Popup::ViewMenu,
		Popup::MoreMenu,
		Popup::AppDrawer(zenosyne_core::app_drawer::Drawer::All),
		Popup::CalendarMenu,
		Popup::CalendarSearch,
		Popup::CalendarOther,
		Popup::Clock,
	] {
		let mut state = State::blank();
		state.popup = Some(popup);
		let escape = key_message(
			&state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default(),
		)
		.expect("Escape has a popup to close");
		assert_eq!(state.popup, Some(popup), "reading a key changes nothing");
		let _ = update(&mut state, escape);
		assert_eq!(state.popup, None, "{popup:?} is put away");
	}
}

#[test]
fn an_open_event_closes_before_a_calendar_popup_but_not_before_a_menu() {
	let mut state = State::blank();
	state.calendar.open_event = Some("event".into());
	let escape = |state: &State| {
		key_message(
			state,
			Key::Named(keyboard::key::Named::Escape),
			keyboard::Modifiers::default(),
		)
	};

	state.popup = Some(Popup::CalendarMenu);
	assert!(matches!(
		escape(&state),
		Some(Message::Event(EventMessage::EventClosed))
	));

	state.popup = Some(Popup::MoreMenu);
	assert!(matches!(
		escape(&state),
		Some(Message::Navigation(NavigationMessage::PopupDismissed))
	));

	state.popup = Some(Popup::MediaMenu);
	assert!(matches!(
		escape(&state),
		Some(Message::Navigation(NavigationMessage::PopupDismissed))
	));
}

#[test]
fn the_log_opens_alongside_a_calendar_popup_and_escape_closes_it_first() {
	let mut state = State::blank();
	let logs = || Message::Navigation(NavigationMessage::ActivityLogToggled);

	state.popup = Some(Popup::CalendarOther);
	let _ = update(&mut state, logs());
	assert!(state.activity.open);
	assert_eq!(state.popup, Some(Popup::CalendarOther));

	let escape = key_message(
		&state,
		Key::Named(keyboard::key::Named::Escape),
		keyboard::Modifiers::default(),
	)
	.expect("Escape closes the log");
	let _ = update(&mut state, escape);
	assert!(!state.activity.open);
	assert_eq!(state.popup, Some(Popup::CalendarOther));

	// A calendar popup opening leaves the log where it is.
	state.popup = None;
	let _ = update(&mut state, logs());
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMenuToggled),
	);
	assert!(state.activity.open);
	assert_eq!(state.popup, Some(Popup::CalendarMenu));
}

#[test]
fn the_log_and_the_navigation_menus_keep_their_own_rules() {
	let mut state = State::blank();
	let logs = || Message::Navigation(NavigationMessage::ActivityLogToggled);

	// The log puts the menus away.
	for popup in [
		Popup::ViewMenu,
		Popup::MoreMenu,
		Popup::MediaMenu,
		Popup::Clock,
	] {
		state.popup = Some(popup);
		state.activity.open = false;
		let _ = update(&mut state, logs());
		assert!(state.activity.open);
		assert_eq!(state.popup, None, "{popup:?} makes way for the log");
	}

	// More and the From media list put the log away, and Plan leaves it open.
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::MoreMenuToggled),
	);
	assert!(!state.activity.open);

	state.popup = None;
	state.activity.open = true;
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::MediaMenuToggled),
	);
	assert!(!state.activity.open);
	assert_eq!(state.popup, Some(Popup::MediaMenu));

	state.popup = None;
	state.activity.open = true;
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ViewMenuToggled),
	);
	assert!(state.activity.open);
	assert_eq!(state.popup, Some(Popup::ViewMenu));

	// Choosing a screen puts everything away.
	let _ = update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Calendar)),
	);
	assert!(!state.activity.open);
	assert_eq!(state.popup, None);
}

#[test]
fn calendar_work_leaves_the_navigation_menus_open() {
	let mut state = State::blank();
	state.popup = Some(Popup::MoreMenu);
	state.close_calendar_popup();
	assert_eq!(state.popup, Some(Popup::MoreMenu));

	state.popup = Some(Popup::Clock);
	state.close_calendar_popup();
	assert_eq!(state.popup, Some(Popup::Clock));

	state.popup = Some(Popup::CalendarOther);
	state.close_calendar_popup();
	assert_eq!(state.popup, None);
}

#[test]
fn moving_a_day_puts_the_calendars_tab_away_but_keeps_the_filter_open() {
	let mut state = State::blank();
	state.popup = Some(Popup::CalendarSearch);
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayShift(1)),
	);
	assert_eq!(state.popup, Some(Popup::CalendarSearch));

	state.popup = Some(Popup::CalendarMenu);
	let _ = update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDayShift(1)),
	);
	assert_eq!(state.popup, None);
}

/// Occurrences of a weekly series on the app calendar, a week apart.
fn weekly(series: &str, weeks: i64, habit: bool) -> Vec<calendar::Event> {
	let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
	(0..weeks)
		.map(|week| {
			let start = calendar::at_clock(day, 9, 0) + chrono::Duration::weeks(week);
			calendar::Event {
				color: iced::Color::BLACK,
				details: calendar::Details {
					recurring_event_id: Some(series.into()),
					original_start: Some(start),
					habit,
					habit_id: habit.then(|| "run".to_owned()),
					..Default::default()
				},
				..calendar::Event::new(
					format!("{series}_{}", start.to_utc().format("%Y%m%dT%H%M%SZ")),
					"app",
					"Deep work",
					start,
					start + chrono::Duration::hours(1),
				)
			}
		})
		.collect()
}

fn save_with(state: &mut State, scope: calendar::SaveScope) {
	let _ = update(
		state,
		Message::EventEdit(match scope {
			calendar::SaveScope::Current => EventEditMessage::EventEditSaveRequested,
			scope => EventEditMessage::EventEditSaveScoped(scope),
		}),
	);
}

/// Notes and a place picked in an event's editor wait for Save, then go as
/// far along the series as Save's scope, like the editor's other fields.
#[test]
fn an_editors_notes_and_place_follow_the_save_scope() {
	use crate::travel::{Action as Travel, PickTarget};
	for scope in [
		calendar::SaveScope::Current,
		calendar::SaveScope::CurrentAndFuture,
		calendar::SaveScope::All,
	] {
		let mut state = State::blank();
		state.config.calendar.app_calendar = Some("app".into());
		let occurrences = weekly("series", 3, false);
		state.calendar.events = occurrences.clone();
		let gym = state
			.config
			.travel
			.add_place("Gym", "1 Main St", "g-gym", 1.0, 2.0);
		let note = state.notes.library.create("Plan", Vec::new());
		let middle = occurrences[1].id.clone();
		let _ = update(
			&mut state,
			Message::Event(EventMessage::EventOpened(middle.clone())),
		);
		let _ = update(
			&mut state,
			Message::Notes(crate::notes::Action::Stage(note.clone(), true)),
		);
		let _ = update(
			&mut state,
			Message::Travel(Travel::OpenPicker(PickTarget::Event(middle.clone()))),
		);
		let _ = update(&mut state, Message::Travel(Travel::ChooseSaved(gym)));
		let noted = |state: &State, event: &calendar::Event| {
			let target = crate::notes::target_of(state, event).unwrap();
			!state.notes.library.linked(&target).is_empty()
		};
		// Nothing is applied before Save.
		assert!(!noted(&state, &occurrences[1]));
		assert!(state.config.travel.event_places.is_empty());
		assert_eq!(state.calendar.event(&middle).unwrap().details.location, "");
		let draft = state.calendar.edit_draft.as_ref().unwrap();
		assert_eq!(draft.place.as_ref().unwrap().id, Some(gym));
		assert_eq!(
			crate::travel::shown_place(&state, &occurrences[1]),
			Some(gym)
		);

		save_with(&mut state, scope);
		assert_eq!(
			noted(&state, &occurrences[0]),
			scope == calendar::SaveScope::All,
			"{scope:?}"
		);
		assert!(noted(&state, &occurrences[1]), "{scope:?}");
		assert_eq!(
			noted(&state, &occurrences[2]),
			scope != calendar::SaveScope::Current,
			"{scope:?}"
		);
		assert_eq!(state.config.travel.event_places.get(&middle), Some(&gym));
		assert_eq!(
			state.calendar.event(&middle).unwrap().details.location,
			"Gym, 1 Main St"
		);
		assert!(state.calendar.edit_draft.as_ref().unwrap().notes.is_empty());
	}
}

/// "New note" in an editor is on the occurrence at once, and Save widens it.
#[test]
fn a_new_note_from_an_editor_is_widened_by_a_scoped_save() {
	let mut state = State::blank();
	state.config.calendar.app_calendar = Some("app".into());
	let occurrences = weekly("series", 2, false);
	state.calendar.events = occurrences.clone();
	let _ = update(
		&mut state,
		Message::Event(EventMessage::EventOpened(occurrences[0].id.clone())),
	);
	let target = crate::notes::target_of(&state, &occurrences[0]).unwrap();
	let _ = update(
		&mut state,
		Message::Notes(crate::notes::Action::NewFromEditor(target)),
	);
	let later = crate::notes::target_of(&state, &occurrences[1]).unwrap();
	assert_eq!(state.notes.library.linked(&later).len(), 0);
	let id = state.notes.open.clone().unwrap();
	// Writing the note on the Notes screen and coming back keeps the editor.
	for screen in [Screen::Notes, Screen::Calendar] {
		let _ = update(
			&mut state,
			Message::Navigation(NavigationMessage::ScreenSelected(screen)),
		);
	}
	assert_eq!(
		state.calendar.edit_draft.as_ref().unwrap().staged_note(&id),
		Some(true)
	);
	save_with(&mut state, calendar::SaveScope::CurrentAndFuture);
	assert_eq!(state.notes.library.linked(&later).len(), 1);
	assert_eq!(state.notes.library.note(&id).unwrap().links.len(), 1);
}

/// A habit picked in an existing habit event's editor waits for Save: "this
/// event" gives the one occurrence a habit of its own, "all events" changes
/// the series.
#[test]
fn an_editors_habit_follows_the_save_scope() {
	for scope in [calendar::SaveScope::Current, calendar::SaveScope::All] {
		let mut state = State::blank();
		state.habits.library.habits = vec![
			zenosyne_core::habits::Habit::new("run", "Run"),
			zenosyne_core::habits::Habit::new("read", "Read"),
		];
		let occurrences = weekly("habit", 2, true);
		state.habits.series = vec![crate::habits::Series {
			id: "habit".into(),
			calendar_id: "app".into(),
			title: "Run".into(),
			notes: String::new(),
			start: occurrences[0].start,
			end: occurrences[0].end,
			recurrence: Default::default(),
			color_id: None,
			habit_id: Some("run".into()),
		}];
		state.calendar.events = occurrences.clone();
		let first = occurrences[0].id.clone();
		let _ = update(
			&mut state,
			Message::Event(EventMessage::EventOpened(first.clone())),
		);
		// A habit event's draft waits for its series to load.
		state.calendar.edit_draft.as_mut().unwrap().loading = false;
		let _ = update(
			&mut state,
			Message::Habits(crate::habits::Action::EventHabitChosen(Some("read".into()))),
		);
		let habit = |state: &State, id: &str| {
			state
				.habits
				.habit_of(state.calendar.event(id).unwrap())
				.map(str::to_owned)
		};
		assert_eq!(
			habit(&state, &first).as_deref(),
			Some("run"),
			"not before Save"
		);
		assert!(state.calendar.edit_draft.as_ref().unwrap().habit_changed);
		save_with(&mut state, scope);
		assert_eq!(habit(&state, &first).as_deref(), Some("read"), "{scope:?}");
		let other = if scope == calendar::SaveScope::All {
			"read"
		} else {
			"run"
		};
		assert_eq!(
			habit(&state, &occurrences[1].id).as_deref(),
			Some(other),
			"{scope:?}"
		);
	}
}

#[test]
fn the_sidebar_ipc_wake_hands_over_its_messages_once() {
	let (wake, wakes) = iced::futures::channel::mpsc::unbounded();
	let ipc = IpcWake::new(wakes);
	wake.unbounded_send(Message::System(SystemMessage::PanelCommandPolled))
		.unwrap();
	wake.unbounded_send(Message::System(SystemMessage::InboxAddedPolled))
		.unwrap();
	drop(wake);
	let messages: Vec<Message> = block_on(ipc.messages().collect());
	assert!(matches!(
		messages.as_slice(),
		[
			Message::System(SystemMessage::PanelCommandPolled),
			Message::System(SystemMessage::InboxAddedPolled),
		]
	));
	// A restarted subscription finds the receiver already taken.
	assert!(block_on(ipc.clone().messages().collect::<Vec<_>>()).is_empty());
}

#[test]
fn the_sidebar_says_whether_it_has_the_keyboard_and_takes_it_when_asked() {
	let name = format!("zenosyne-test-focus-{}.sock", std::process::id());
	let listener = crate::ipc::bind(&name).unwrap();
	let (tx, rx) = mpsc::channel();
	let visible = Arc::new(AtomicBool::new(true));
	let focused = Arc::new(AtomicBool::new(false));
	let flags = PanelFlags {
		visible: Arc::clone(&visible),
		focused: Arc::clone(&focused),
	};
	let (inbox, _inbox) = mpsc::channel();
	let (wake, _wakes) = iced::futures::channel::mpsc::unbounded();
	std::thread::spawn(move || {
		panel_ipc_listener(listener, tx, flags, Arc::default(), inbox, wake)
	});

	assert!(!crate::ipc::is_focused(&name));
	focused.store(true, Ordering::Relaxed);
	assert!(crate::ipc::is_focused(&name));
	// Hidden, it does not have the keyboard, whatever its window said last.
	visible.store(false, Ordering::Relaxed);
	assert!(!crate::ipc::is_focused(&name));

	assert_eq!(
		crate::ipc::request(&name, crate::ipc::FOCUS).unwrap(),
		crate::ipc::OK
	);
	assert_eq!(
		rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
		PanelCommand::Focus
	);
	crate::ipc::unbind(&name);
}

#[test]
fn the_panel_asks_for_the_keyboard_only_while_its_window_is_open() {
	use iced_test::runtime::{Action, task};
	fn requested(task: Task<Message>) -> Vec<window::Id> {
		block_on(async {
			let Some(stream) = task::into_stream(task) else {
				return Vec::new();
			};
			stream
				.filter_map(|action| async move {
					match action {
						Action::Output(Message::System(SystemMessage::PanelFocusRequested(id))) => {
							Some(id)
						}
						_ => None,
					}
				})
				.collect()
				.await
		})
	}
	let mut state = State::blank();
	let (tx, rx) = mpsc::channel();
	state.panel_command_rx = Some(rx);
	let polled = Message::System(SystemMessage::PanelCommandPolled);

	// The daemon shows a hidden panel first, which takes the keyboard as
	// it opens.
	tx.send(PanelCommand::Focus).unwrap();
	assert!(requested(update(&mut state, polled.clone())).is_empty());

	let id = window::Id::unique();
	state.main_window = Some(id);
	tx.send(PanelCommand::Focus).unwrap();
	assert_eq!(requested(update(&mut state, polled)), [id]);
}

#[test]
fn the_window_border_is_whole_device_pixels_on_every_side() {
	let mut state = State::blank();
	let id = window::Id::unique();
	state.config.views.border_width = 1.0;
	// Unknown windows keep the configured logical width.
	assert_eq!(state.frame_border_width(Some(id)), 1.0);
	for (scale, pixels) in [(1.0, 1.0), (1.25, 1.0), (1.5, 2.0), (1.75, 2.0), (2.0, 2.0)] {
		state.scale_factors.insert(id, scale);
		let width = state.frame_border_width(Some(id));
		assert_eq!(width * scale, pixels, "scale {scale}");
	}
	// A border never disappears through rounding, but can be turned off.
	state.config.views.border_width = 0.2;
	assert_eq!(state.frame_border_width(Some(id)) * 2.0, 1.0);
	state.config.views.border_width = 0.0;
	assert_eq!(state.frame_border_width(Some(id)), 0.0);
}

#[test]
fn a_monitor_plugged_in_keeps_the_multimonitor_choices_until_others_are_made() {
	use crate::config::MonitorChoice::{All, Named};
	use crate::monitors::Monitor;
	let laptop = vec![Monitor {
		name: "eDP-1".into(),
		description: String::new(),
		primary: true,
	}];
	let mut desk = laptop.clone();
	desk.push(Monitor {
		name: "DP-1".into(),
		description: "Dell U2720Q".into(),
		primary: false,
	});
	let connect = |state: &mut State, monitors: &[Monitor]| {
		let _ = update(
			state,
			Message::System(SystemMessage::MonitorsChanged(monitors.to_vec())),
		);
	};

	let mut state = State::blank();
	connect(&mut state, &laptop);
	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::DockMonitorSelected(All)),
	);
	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::PanelMonitorSelected(Named("eDP-1".into()))),
	);
	let on_laptop = state.monitor_choices();
	assert_eq!(on_laptop.dock, All);
	assert_eq!(on_laptop.panel, Named("eDP-1".into()));

	state.save_queued = false;
	connect(&mut state, &desk);
	assert_eq!(state.monitor_choices(), on_laptop, "not reset");
	assert!(state.save_queued, "the new set is saved with them");
	let _ = update(
		&mut state,
		Message::Settings(SettingsMessage::PanelMonitorSelected(Named("DP-1".into()))),
	);

	connect(&mut state, &laptop);
	assert_eq!(state.monitor_choices(), on_laptop);
	connect(&mut state, &desk);
	assert_eq!(state.monitor_choices().dock, All);
	assert_eq!(state.monitor_choices().panel, Named("DP-1".into()));

	// The same monitors again change nothing.
	state.save_queued = false;
	connect(&mut state, &desk);
	assert!(!state.save_queued);
}

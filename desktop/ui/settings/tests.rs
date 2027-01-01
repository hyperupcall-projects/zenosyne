use super::*;

#[test]
fn a_saved_google_sign_in_can_be_renewed_directly() {
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	state.calendar.connection = calendar::Connection::SignedIn;
	let size = iced::Size::new(420.0, 600.0);
	let metrics = Metrics::of(size);
	let mut ui = Simulator::with_size(Settings::default(), size, google_calendar(&state, &metrics));
	ui.click("Reconnect").unwrap();
	assert!(matches!(
		ui.into_messages().next(),
		Some(Message::Settings(SettingsMessage::GoogleConnectRequested))
	));

	state.calendar.sync = calendar::SyncState::Connecting;
	let _ = crate::app::update(
		&mut state,
		Message::Settings(SettingsMessage::GoogleConnected(Err(
			"Google sign-in was cancelled".into(),
		))),
	);
	assert!(state.calendar.is_signed_in());
	assert!(!state.calendar.is_busy());
}

#[test]
fn task_list_defaults_are_selected_once_and_keep_automatic_creation() {
	for default_name in [
		config::CalendarSettings::DEFAULT_BACKLOG_LIST,
		config::CalendarSettings::DEFAULT_TRIAGED_LIST,
		crate::inbox::DEFAULT_LIST,
	] {
		let custom = CalendarOption {
			id: "tasks:custom".into(),
			name: "Personal".into(),
		};
		// The named default remains selectable before Google has created it.
		let (options, selected) =
			task_list_options(std::slice::from_ref(&custom), default_name, None);
		assert_eq!(options.len(), 2);
		let selected = selected.unwrap();
		assert_eq!(selected.name, default_name);
		assert!(selected.id.is_empty(), "default must use find-or-create");

		let lists = vec![
			CalendarOption {
				id: "tasks:default".into(),
				name: default_name.into(),
			},
			custom,
		];
		for configured in [None, Some(""), Some("tasks:default")] {
			let (options, selected) = task_list_options(&lists, default_name, configured);
			assert_eq!(options.len(), 2);
			assert_eq!(
				options
					.iter()
					.filter(|list| list.name == default_name)
					.count(),
				1
			);
			let selected = selected.unwrap();
			assert_eq!(selected.name, default_name);
			assert!(selected.id.is_empty());
		}
		let (_, selected) = task_list_options(&lists, default_name, Some("tasks:custom"));
		assert_eq!(selected.unwrap().id, "tasks:custom");
	}
}

#[test]
fn slack_moments_are_independent_and_status_defaults_can_be_reset() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};
	use zenosyne_core::slack::{DEFAULT_STATUS_TEXT, StatusEmoji};

	let mut state = State::blank();
	let size = iced::Size::new(420.0, 1200.0);
	let metrics = Metrics::of(size);
	{
		let mut ui = Simulator::with_size(Settings::default(), size, slack(&state, &metrics));
		let message = ui.find("Change Slack message when").unwrap().bounds();
		let pause = ui.find("Pause Slack notifications when").unwrap().bounds();
		assert!(message.y < pause.y);
		assert!(
			ui.find("Customize status text and emoji").is_err(),
			"emoji and text stay visible without a customize switch"
		);
		for emoji in StatusEmoji::ALL {
			ui.find(emoji.glyph()).unwrap();
		}
		ui.find(DEFAULT_STATUS_TEXT).unwrap();
		let emoji = ui.find("Emoji").unwrap().bounds();
		let text = ui.find("Text").unwrap().bounds();
		let reset = ui.find("Reset").unwrap().bounds();
		assert!(emoji.y < text.y && text.y < reset.y);
	}

	let send = |state: &mut State, message: SettingsMessage| {
		let _ = app::update(state, Message::Settings(message));
	};
	send(
		&mut state,
		SettingsMessage::SlackStatusWhenToggled(SlackMoment::Routine, true),
	);
	send(
		&mut state,
		SettingsMessage::SlackPauseNotificationsWhenToggled(SlackMoment::TimeBlock, true),
	);
	send(
		&mut state,
		SettingsMessage::SlackPauseNotificationsWhenToggled(SlackMoment::Routine, true),
	);
	let slack_settings = &state.config.slack;
	assert!(!slack_settings.status_when.time_block && slack_settings.status_when.routine);
	assert!(
		slack_settings.pause_notifications_when.time_block
			&& slack_settings.pause_notifications_when.routine
	);
	assert_eq!(
		state.config.slack.status(),
		(StatusEmoji::PersonInLotusPosition, DEFAULT_STATUS_TEXT)
	);

	let mut ui = Simulator::with_size(Settings::default(), size, slack(&state, &metrics));
	ui.click("📚").unwrap();
	let messages: Vec<_> = ui.into_messages().collect();
	for message in messages {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(state.config.slack.status_emoji, StatusEmoji::Books);

	send(
		&mut state,
		SettingsMessage::SlackStatusTextChanged("Heads down".into()),
	);
	assert_eq!(
		state.config.slack.status(),
		(StatusEmoji::Books, "Heads down")
	);
	let mut ui = Simulator::with_size(Settings::default(), size, slack(&state, &metrics));
	ui.click("Reset").unwrap();
	let messages: Vec<_> = ui.into_messages().collect();
	for message in messages {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(
		state.config.slack.status(),
		(StatusEmoji::PersonInLotusPosition, DEFAULT_STATUS_TEXT)
	);
	assert_eq!(state.config.slack.status_emoji, StatusEmoji::default());
	assert_eq!(state.config.slack.status_text, DEFAULT_STATUS_TEXT);
}

#[test]
fn sleep_settings_live_in_their_own_section() {
	use iced_test::{Simulator, core::Settings};

	let state = State::blank();
	let size = iced::Size::new(420.0, 1200.0);
	let metrics = Metrics::of(size);
	let mut ui = Simulator::with_size(Settings::default(), size, sleep(&state, &metrics));
	// Each night is one line: the weekday, its bedtime and its wake-up.
	let monday = ui.find("Mon").unwrap().bounds();
	let tuesday = ui.find("Tue").unwrap().bounds();
	assert!(monday.y + monday.height <= tuesday.y);
	let alarms = ui.find("Sleep alarms").unwrap().bounds();
	let saturday = ui.find("Sat").unwrap().bounds();
	assert!(
		saturday.y < alarms.y,
		"Sleep alarms comes after the schedule"
	);
	let automations = ui.find("Sleep automations").unwrap().bounds();
	let bedtime = ui.find("Go to bed").unwrap().bounds();
	let wake = ui.find("Wake up").unwrap().bounds();
	assert!(alarms.y < automations.y && automations.y < bedtime.y && bedtime.y < wake.y);
}

#[test]
fn sleep_weekdays_follow_the_preferred_week_start() {
	use iced_test::{Simulator, core::Settings};
	let mut state = State::blank();
	let size = iced::Size::new(420.0, 1400.0);
	let metrics = Metrics::of(size);
	for first in FirstDayOfWeek::ALL {
		state.config.calendar.first_day_of_week = first;
		let mut ui = Simulator::with_size(Settings::default(), size, sleep(&state, &metrics));
		let positions: Vec<_> = first
			.short_labels()
			.into_iter()
			.map(|label| ui.find(label).unwrap().bounds().y)
			.collect();
		assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
	}
}

#[test]
fn settings_sections_keep_calendar_reminders_and_tasks_together() {
	use iced_test::{Simulator, core::Settings};

	let state = State::blank();
	let size = iced::Size::new(420.0, 6000.0);
	let metrics = Metrics::of(size);
	let mut ui = Simulator::with_size(Settings::default(), size, view(&state, &metrics));
	let positions: Vec<_> = [
		"Preferences",
		"Desktop preferences",
		"Navigation preferences",
		"Google Calendar",
		"Reminders",
		"Google Tasks",
		"Database sync",
	]
	.into_iter()
	.map(|label| ui.find(label).unwrap().bounds().y)
	.collect();
	assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
	assert!(ui.find("Distracting habits").is_err());
}

#[test]
fn calendar_section_nests_google_calendar_before_calendar_view_order() {
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let size = iced::Size::new(420.0, 2400.0);
	let metrics = Metrics::of(size);

	let mut ui = Simulator::with_size(Settings::default(), size, calendar(&state, &metrics));
	let positions: Vec<_> = [
		"Google Calendar",
		"OAuth client ID",
		"Default calendar for new events",
		"Calendar view order",
		"Personal",
	]
	.into_iter()
	.map(|label| ui.find(label).unwrap().bounds().y)
	.collect();
	assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
	assert!(ui.find("Up").is_err(), "no Up button");
	assert!(ui.find("Down").is_err(), "no Down button");
	let grip = ui.find("⠿").unwrap().bounds();
	let personal = ui.find("Personal").unwrap().bounds();
	assert!(grip.x < personal.x, "the grip is on the left");
}

#[test]
fn task_controls_live_in_their_sections() {
	use iced_test::{Simulator, core::Settings};

	let state = State::blank();
	let size = iced::Size::new(420.0, 2400.0);
	let metrics = Metrics::of(size);

	// The default Google Tasks lists are a subsection of Tasks, below the
	// triage requirements.
	let mut ui = Simulator::with_size(Settings::default(), size, tasks(&state, &metrics));
	let positions: Vec<_> = ["Google Tasks", "List for backlog tasks"]
		.into_iter()
		.map(|label| ui.find(label).unwrap().bounds().y)
		.collect();
	assert!(positions[0] > 0.0, "the triage switches come first");
	assert!(positions[0] < positions[1]);
	assert!(ui.find("Default duration").unwrap().bounds().y < positions[0]);

	// The dropdown opens onto every duration, also in a narrow panel.
	for width in [200.0, 420.0] {
		let size = iced::Size::new(width, 2400.0);
		let metrics = Metrics::of(size);
		let mut chosen = Vec::new();
		// Its options are drawn rather than found by their text, so click
		// down the open menu.
		for offset in (12..260).step_by(6) {
			let mut ui = Simulator::with_size(Settings::default(), size, tasks(&state, &metrics));
			let label = ui.find("Default duration").unwrap().bounds();
			let y = if metrics.breakpoint.is_compact() {
				label.y + label.height + 14.0
			} else {
				label.center_y()
			};
			for y in [y, y + offset as f32] {
				let position = iced::Point::new(width - 50.0, y);
				ui.point_at(position);
				let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
					position,
				})]);
				let _ = ui.simulate(iced_test::simulator::click());
			}
			for message in ui.into_messages() {
				if let Message::TimeBlocking(crate::timeblocking::Action::DefaultTaskMinutes(
					minutes,
				)) = message
				{
					chosen.push(minutes);
				}
			}
		}
		chosen.dedup();
		assert_eq!(
			chosen,
			config::CalendarSettings::TASK_MINUTES,
			"at {width}px"
		);
	}
}

#[test]
fn week_day_choices_show_the_start_day_and_switch_in_a_narrow_panel() {
	use crate::config::WeekRange;
	use iced_test::{Simulator, core::Settings};

	let size = iced::Size::new(200.0, 400.0);
	let metrics = Metrics::of(size);
	for (range, next) in [
		(WeekRange::Seven, WeekRange::Eight),
		(WeekRange::Eight, WeekRange::EightAndYesterday),
		(WeekRange::EightAndYesterday, WeekRange::Seven),
	] {
		let mut state = State::blank();
		state.config.calendar.set_week_range(range);
		let label = range.to_string();
		let mut ui = Simulator::with_size(Settings::default(), size, days_shown(&state, &metrics));
		ui.click(label.as_str()).unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message, Message::Settings(SettingsMessage::CalendarWeekRangeChanged(value)) if value == next
		)));
	}
}

#[test]
fn reservation_switches_are_reachable_and_independent_at_narrow_widths() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};

	for width in [180.0, 420.0] {
		let mut state = State::blank();
		let size = iced::Size::new(width, 400.0);
		let metrics = Metrics::of(size);
		let mut ui =
			Simulator::with_size(Settings::default(), size, reserve_space(&state, &metrics));
		ui.click(iced::widget::Id::from("dock-reservation"))
			.unwrap();
		for message in ui.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert!(state.config.views.dock_reserve_space);
		assert!(!state.config.views.panel_reserve_space);

		let mut ui =
			Simulator::with_size(Settings::default(), size, reserve_space(&state, &metrics));
		ui.click(iced::widget::Id::from("panel-reservation"))
			.unwrap();
		for message in ui.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert!(state.config.views.dock_reserve_space);
		assert!(state.config.views.panel_reserve_space);
	}
}

#[test]
fn the_end_of_day_says_what_it_is_for() {
	use iced_test::{Simulator, core::Settings};

	let state = State::blank();
	let size = iced::Size::new(620.0, 800.0);
	let metrics = Metrics::of(size);
	let theme = crate::theme::Catalog::built_in()
		.resolve("Light")
		.theme
		.clone();
	let folder = tempfile::tempdir().unwrap();
	let picture = std::env::var_os("ZENOSYNE_METRICS_PREVIEW").map_or_else(
		|| folder.path().join("settings"),
		|folder| std::path::PathBuf::from(folder).join("settings-day-end"),
	);
	let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
	let closed = folder.path().join("closed");
	assert!(ui.snapshot(&theme).unwrap().matches_hash(&closed).unwrap());
	let label = ui.find("End of day").unwrap().bounds();
	// The symbol is at the end of the label's side of the row.
	ui.point_at(iced::Point::new(
		label.x + label.width + 4.0 + metrics.label() / 2.0,
		label.center_y(),
	));
	let _ = ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
		std::time::Instant::now(),
	))]);
	let opened = ui.snapshot(&theme).unwrap();
	assert!(opened.matches_image(&picture).unwrap());
	assert!(!opened.matches_hash(&closed).unwrap(), "nothing opened");
}

#[test]
fn dock_hour_lines_live_in_preferences() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	let size = iced::Size::new(420.0, 800.0);
	let metrics = Metrics::of(size);

	let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
	ui.click(iced::widget::Id::from("dock-hour-lines")).unwrap();
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert!(!state.config.views.dock_hour_lines);

	let mut ui = Simulator::with_size(
		Settings::default(),
		size,
		desktop_preferences(&state, &metrics),
	);
	assert!(ui.find(iced::widget::Id::from("dock-hour-lines")).is_err());
}

#[test]
fn color_tuning_names_its_stop_and_turning_it_off_keeps_the_strength() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};
	use zenosyne_core::theme::calendar::TuneStrength;

	let mut state = State::blank();
	let size = iced::Size::new(420.0, 800.0);
	let metrics = Metrics::of(size);
	let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
	assert!(ui.find("Color tuning").is_ok());
	assert!(ui.find("Medium").is_ok());
	assert!(ui.find("Tune colors").is_err());
	drop(ui);

	for (tuning, shown) in [
		(Some(TuneStrength::Medium), "Medium"),
		(None, "Off"),
		(Some(TuneStrength::Low), "Low"),
	] {
		let before = state.config.appearance.tune_strength;
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::ColorTuningSelected(tuning)),
		);
		assert_eq!(state.config.appearance.calendar_tuning(), tuning);
		assert_eq!(
			state.config.appearance.tune_strength,
			tuning.unwrap_or(before)
		);
		let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
		assert!(ui.find(shown).is_ok(), "{shown}");
	}
}

#[test]
fn matching_the_side_panel_is_a_dock_setting() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	let size = iced::Size::new(420.0, 800.0);
	let metrics = Metrics::of(size);
	assert!(!state.config.views.dock_follows_panel);

	let mut ui = Simulator::with_size(Settings::default(), size, dock(&state, &metrics));
	ui.click(iced::widget::Id::from("dock-follows-panel"))
		.unwrap();
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert!(state.config.views.dock_follows_panel);
}

fn two_monitors() -> Vec<crate::monitors::Monitor> {
	use crate::monitors::Monitor;
	vec![
		Monitor {
			name: "eDP-1".into(),
			description: String::new(),
			primary: false,
		},
		Monitor {
			name: "DP-1".into(),
			description: "Dell U2720Q".into(),
			primary: true,
		},
	]
}

#[test]
fn the_dock_and_the_panel_offer_the_same_monitors() {
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	state.monitors = two_monitors();
	let choices = state.monitor_choices();
	for chosen in [choices.dock, choices.panel] {
		let labels: Vec<_> = monitor_options(&state, &chosen)
			.into_iter()
			.map(|option| option.label)
			.collect();
		assert_eq!(
			labels,
			[
				"All displays",
				"Active display",
				"Primary display",
				"eDP-1",
				"DP-1 (Dell U2720Q)"
			]
		);
	}

	let size = iced::Size::new(420.0, 800.0);
	let metrics = Metrics::of(size);
	let mut ui = Simulator::with_size(Settings::default(), size, multimonitor(&state, &metrics));
	for label in ["Show dock on", "Show panel on"] {
		assert!(ui.find(label).is_ok(), "missing {label}");
	}
}

#[test]
fn the_dock_and_the_panel_are_each_put_on_a_monitor() {
	use crate::app;
	use crate::config::MonitorChoice::{Active, All, Named, Primary};
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	state.monitors = two_monitors();
	let setup = state.monitor_setup().unwrap();
	// Narrow, each choice is a button that steps through the options.
	let size = iced::Size::new(200.0, 400.0);
	let metrics = Metrics::of(size);
	for (label, on_select) in [
		(
			"Show dock on",
			SettingsMessage::DockMonitorSelected as fn(_) -> _,
		),
		("Show panel on", SettingsMessage::PanelMonitorSelected),
	] {
		for (shown, next) in [
			("Active display", Primary),
			("Primary display", Named("eDP-1".into())),
			("eDP-1", Named("DP-1".into())),
			("DP-1 (Dell U2720Q)", All),
			("All displays", Active),
		] {
			let chosen = if label == "Show dock on" {
				state.monitor_choices().dock
			} else {
				state.monitor_choices().panel
			};
			let control = monitor_choice(label, chosen, &state, on_select, &metrics);
			let mut ui = Simulator::with_size(Settings::default(), size, control);
			ui.click(shown).unwrap();
			for message in ui.into_messages() {
				let _ = app::update(&mut state, message);
			}
			let choices = state.monitor_choices();
			let (changed, other) = if label == "Show dock on" {
				(choices.dock, choices.panel)
			} else {
				(choices.panel, choices.dock)
			};
			assert_eq!(changed, next, "{label} after {shown}");
			// The other stays as it is: at the default for the panel,
			// and back there for the dock once it has been round.
			assert_eq!(other, Active, "{label} after {shown}");
			// Saved for these monitors.
			assert_eq!(
				state.config.views.monitor_setups.get(&setup),
				Some(&state.monitor_choices())
			);
		}
	}
}

#[test]
fn a_chosen_monitor_that_is_unplugged_still_shows() {
	let state = State::blank();
	let labels: Vec<_> = monitor_options(&state, &config::MonitorChoice::Named("DP-3".into()))
		.into_iter()
		.map(|option| option.label)
		.collect();
	assert_eq!(
		labels,
		[
			"All displays",
			"Active display",
			"Primary display",
			"DP-3 (not connected)"
		]
	);
}

#[test]
fn backups_are_turned_on_in_desktop_preferences() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	let size = iced::Size::new(420.0, 800.0);
	let metrics = Metrics::of(size);
	assert!(!state.config.backups.enabled);

	let mut ui = Simulator::with_size(Settings::default(), size, backups(&state, &metrics));
	ui.click(iced::widget::Id::from("backups-enabled")).unwrap();
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert!(state.config.backups.enabled);
}

#[test]
fn a_shortcut_is_removed_from_its_pill() {
	use crate::panel::Action;
	use iced_test::{Simulator, core::Settings};

	let state = State::blank();
	for width in [180.0, 420.0] {
		let size = iced::Size::new(width, 300.0);
		let metrics = Metrics::of(size);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			shortcut_action(&state, Action::ToggleVisibility, &metrics),
		);
		ui.click("×").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Settings(SettingsMessage::ShortcutRemoved(
				Action::ToggleVisibility,
				0
			))
		)));
	}
}

#[test]
fn desktop_preferences_keeps_subsections_in_order() {
	use iced_test::{Simulator, core::Settings};

	let state = State::blank();
	let size = iced::Size::new(420.0, 2400.0);
	let metrics = Metrics::of(size);
	let mut ui = Simulator::with_size(
		Settings::default(),
		size,
		desktop_preferences(&state, &metrics),
	);

	let positions: Vec<_> = [
		"Reserve space",
		"Desktop transition",
		"Borders",
		"Dock",
		"Side panel",
		"Keyboard shortcuts",
		"Multimonitor",
		"Backups",
	]
	.into_iter()
	.map(|label| ui.find(label).unwrap().bounds().y)
	.collect();
	assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

	for id in ["dock-reservation", "panel-reservation", "backups-enabled"] {
		assert!(ui.find(iced::widget::Id::from(id)).is_ok(), "missing {id}");
	}
}

#[test]
fn layout_number_buttons_step_and_stop_at_the_limits() {
	use crate::app;
	use iced_test::{Simulator, core::Settings};

	let mut state = State::blank();
	state.config.views.dock_left_margin = Some(10.0);
	state.config.views.dock_right_margin = Some(20.0);
	for (kind, step) in [
		(LayoutField::CalendarWidth, 10.0),
		(LayoutField::CalendarWeekWidth, 10.0),
		(LayoutField::CalendarMonthWidth, 10.0),
		(LayoutField::TimeBlockWidth, 10.0),
		(LayoutField::DetailWidth, 10.0),
		(LayoutField::ScreenMargin, 1.0),
		(LayoutField::DockWidth, 1.0),
		(LayoutField::DockLeftMargin, 1.0),
		(LayoutField::DockRightMargin, 1.0),
		(LayoutField::BorderWidth, 1.0),
	] {
		for width in [180.0, 260.0, 420.0] {
			let size = iced::Size::new(width, 100.0);
			let metrics = Metrics::of(size);
			for delta in [-step, step] {
				let before = kind.value(&state);
				let mut ui = Simulator::with_size(
					Settings::default(),
					size,
					layout_number("Size (px)", kind, &state, &metrics),
				);
				let input = ui
					.find(iced::widget::Id::from(format!("layout-{kind:?}")))
					.unwrap()
					.bounds();
				assert!(
					input.width >= 30.0,
					"number must remain editable at {width}px"
				);
				assert!(input.x >= 0.0 && input.x + input.width <= width);
				let minus = ui.find("−").unwrap().bounds();
				let plus = ui.find("+").unwrap().bounds();
				assert!(minus.x + minus.width <= input.x);
				assert!(input.x + input.width <= plus.x);
				ui.click(if delta > 0.0 { "+" } else { "−" }).unwrap();
				for message in ui.into_messages() {
					let _ = app::update(&mut state, message);
				}
				assert_eq!(kind.value(&state), before + delta);
			}
		}
	}
	for (value, label) in [(0.0, "−"), (30.0, "+")] {
		state.config.views.margin = value;
		let size = iced::Size::new(180.0, 100.0);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			layout_number(
				"Margin",
				LayoutField::ScreenMargin,
				&state,
				&Metrics::of(size),
			),
		);
		ui.click(label).unwrap();
		assert_eq!(ui.into_messages().count(), 0);
	}
}

#[test]
fn the_first_day_of_the_week_defaults_to_sunday_and_persists() {
	use crate::{app, config::Config, theme::Catalog};
	use iced_test::{Simulator, core::Settings};

	let old: Config = toml::from_str("[calendar]\nweekly_day_width = 150\n").unwrap();
	assert_eq!(old.calendar.first_day_of_week, FirstDayOfWeek::Sunday);
	let mut state = State::new(old, Catalog::built_in());
	for expected in FirstDayOfWeek::ALL {
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::FirstDayOfWeekSelected(expected)),
		);
		let saved = toml::to_string(&state.config).unwrap();
		let restored: Config = toml::from_str(&saved).unwrap();
		assert_eq!(restored.calendar.first_day_of_week, expected);
	}

	// In a narrow panel the choice is a button that moves to the next day.
	let size = iced::Size::new(180.0, 400.0);
	state.config.calendar.first_day_of_week = FirstDayOfWeek::Sunday;
	let mut ui = Simulator::with_size(
		Settings::default(),
		size,
		preferences(&state, &Metrics::of(size)),
	);
	ui.click("Sunday").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Settings(SettingsMessage::FirstDayOfWeekSelected(
			FirstDayOfWeek::Monday
		))
	)));
}

#[test]
fn distance_unit_choices_persist_without_changing_cached_routes() {
	use crate::{
		app,
		config::{Config, DistanceUnit, SavedRoute, TravelMode},
	};
	use iced_test::{Simulator, core::Settings};

	let old: Config = toml::from_str("[appearance]\ntheme = 'Sakura'\n").unwrap();
	assert_eq!(old.appearance.distance_unit, DistanceUnit::Kilometers);
	let mut state = State::blank();
	state.config.travel.routes.push(SavedRoute {
		from: 1,
		to: 2,
		mode: TravelMode::Walk,
		seconds: 600,
		meters: 1609,
	});
	let cached = state.config.travel.routes.clone();
	for unit in [DistanceUnit::Miles, DistanceUnit::Kilometers] {
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::DistanceUnitSelected(unit)),
		);
		let saved = toml::to_string(&state.config).unwrap();
		let restored: Config = toml::from_str(&saved).unwrap();
		assert_eq!(restored.appearance.distance_unit, unit);
		assert_eq!(restored.travel.routes, cached);
		let shared: zenosyne_core::config::Config = toml::from_str(&saved).unwrap();
		assert_eq!(shared.appearance.distance_unit, unit);
		assert_eq!(shared.travel.routes, cached);
	}
	let size = iced::Size::new(180.0, 600.0);
	let mut ui = Simulator::with_size(
		Settings::default(),
		size,
		preferences(&state, &Metrics::of(size)),
	);
	ui.click("Kilometers").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Settings(SettingsMessage::DistanceUnitSelected(DistanceUnit::Miles))
	)));
}

#[test]
fn the_units_follow_each_other_and_are_kept() {
	use crate::{app, config::Config};
	use iced_test::{Simulator, core::Settings};
	use zenosyne_core::units::{EnergyUnit, SpeedUnit, TemperatureUnit, WeightUnit};

	let mut state = State::blank();
	let size = iced::Size::new(420.0, 1200.0);
	let mut ui = Simulator::with_size(
		Settings::default(),
		size,
		preferences(&state, &Metrics::of(size)),
	);
	let tops = [
		"Distance unit",
		"Weight unit",
		"Temperature unit",
		"Energy unit",
		"Speed unit",
		"Theme",
	]
	.map(|label| ui.find(label).expect(label).bounds().y);
	assert!(tops.is_sorted(), "{tops:?}");
	drop(ui);

	for message in [
		SettingsMessage::WeightUnitSelected(WeightUnit::Pounds),
		SettingsMessage::TemperatureUnitSelected(TemperatureUnit::Fahrenheit),
		SettingsMessage::EnergyUnitSelected(EnergyUnit::Kilojoules),
		SettingsMessage::SpeedUnitSelected(SpeedUnit::MilesPerHour),
	] {
		let _ = app::update(&mut state, Message::Settings(message));
	}
	let saved = toml::to_string(&state.config).unwrap();
	let shared: zenosyne_core::config::Config = toml::from_str(&saved).unwrap();
	assert_eq!(shared.appearance.units(), state.config.appearance.units());
	assert_eq!(shared.appearance.weight_unit, WeightUnit::Pounds);
	assert_eq!(
		shared.appearance.temperature_unit,
		TemperatureUnit::Fahrenheit
	);
	assert_eq!(shared.appearance.energy_unit, EnergyUnit::Kilojoules);
	assert_eq!(shared.appearance.speed_unit, SpeedUnit::MilesPerHour);
	let restored: Config = toml::from_str(&saved).unwrap();
	assert_eq!(restored.appearance, state.config.appearance);
}

#[test]
fn time_format_choices_update_and_persist_the_preference() {
	use crate::{app, calendar::time_format::TimeFormat, config::Config, theme::Catalog};
	use iced_test::{Simulator, core::Settings};

	let old: Config = toml::from_str("[appearance]\ntheme = 'Sakura'\n").unwrap();
	assert_eq!(old.appearance.time_format, TimeFormat::TwentyFourHour);
	let mut state = State::new(old, Catalog::built_in());
	for expected in TimeFormat::ALL {
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::TimeFormatSelected(expected)),
		);
		assert_eq!(state.config.appearance.time_format, expected);
		let saved = toml::to_string(&state.config).unwrap();
		let restored: Config = toml::from_str(&saved).unwrap();
		assert_eq!(restored.appearance.time_format, expected);
	}
	for width in [180.0, 420.0] {
		let size = iced::Size::new(width, 400.0);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			preferences(&state, &Metrics::of(size)),
		);
		if width < 200.0 {
			ui.click("24 hr").unwrap();
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::Settings(SettingsMessage::TimeFormatSelected(TimeFormat::TwelveHour))
			)));
		} else {
			// Pick lists draw their labels directly, so operate the control by position.
			ui.point_at(iced::Point::new(width - 30.0, 15.0));
			ui.simulate([
				iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
					iced::keyboard::Modifiers::CTRL,
				)),
				iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
					delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
				}),
			]);
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::Settings(SettingsMessage::TimeFormatSelected(TimeFormat::Compact))
			)));
		}
	}
}

#[test]
fn calendar_widths_are_independent_and_persist() {
	use crate::{app, config::Config};
	let mut state = State::blank();
	for (field, value) in [
		(LayoutField::CalendarWidth, 300.0),
		(LayoutField::CalendarWeekWidth, 900.0),
		(LayoutField::CalendarMonthWidth, 1100.0),
	] {
		let _ = app::update(&mut state, field.changed(value));
	}
	let restored: Config = toml::from_str(&toml::to_string(&state.config).unwrap()).unwrap();
	assert_eq!(restored.views.calendar_width(200.0), 300.0);
	assert_eq!(restored.views.calendar_week_width(200.0), 900.0);
	assert_eq!(restored.views.calendar_month_width(), 1100.0);
}

#[test]
fn appearance_border_edits_are_shared_with_the_dock() {
	use crate::app;
	let mut state = State::blank();
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::BorderWidthChanged(2.0)),
	);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::BorderColorInput("#ABCDEF".into())),
	);
	let dock = crate::dock::config::DockConfig::load(&state.config.views);
	assert_eq!(dock.border_width, 2.0);
	assert_eq!(dock.border_color.to_string(), "#ABCDEF");
}

#[test]
fn cycling_wraps_around_the_options() {
	let options = vec!["a", "b", "c"];

	assert_eq!(next_option(&options, Some(&"a")), Some("b"));
	assert_eq!(next_option(&options, Some(&"c")), Some("a"));
}

#[test]
fn cycling_from_nothing_selects_the_first_option() {
	let options = vec!["a", "b"];

	assert_eq!(next_option(&options, None), Some("a"));
}

#[test]
fn cycling_an_empty_list_selects_nothing() {
	assert_eq!(next_option::<&str>(&[], None), None);
}

#[test]
fn repeat_labels_read_naturally() {
	assert_eq!(repeat_label(0), "Repeat until dismissed");
	assert_eq!(repeat_label(1), "Play once");
	assert_eq!(repeat_label(3), "Play 3 times");
}

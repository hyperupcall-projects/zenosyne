fn database() -> (tempfile::TempDir, PathBuf) {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	(directory, path)
}

fn read(path: &Path) -> Config {
	Config::read(path).unwrap().value
}

#[test]
fn a_save_writes_only_what_changed_since_its_baseline() {
	let (_directory, path) = database();
	let baseline = read(&path);
	// Another process changes something meanwhile.
	zenosyne_core::settings::update(&path, |config: &mut Config| {
		config.views.dock_width = 20.0;
	})
	.unwrap();

	let mut config = baseline.clone();
	config.appearance.theme = "Ocean".into();
	config.save_at(&path, &baseline).unwrap();

	let saved = read(&path);
	assert_eq!(saved.appearance.theme, "Ocean");
	assert_eq!(
		saved.views.dock_width, 20.0,
		"not put back to what this one saw"
	);
}

#[test]
fn concurrent_updates_do_not_lose_each_others_changes() {
	let (_directory, path) = database();
	std::thread::scope(|scope| {
		for _ in 0..4 {
			scope.spawn(|| {
				for _ in 0..5 {
					zenosyne_core::settings::update(&path, |config: &mut Config| {
						config.notepad.text.push('x');
					})
					.unwrap();
				}
			});
		}
	});
	assert_eq!(read(&path).notepad.text.len(), 20);
}

#[test]
fn the_desktops_settings_survive_the_phones_saves() {
	let (_directory, path) = database();
	let baseline = read(&path);
	let mut config = baseline.clone();
	config.views.dock_side = DockSide::Bottom;
	config.panel.width = 240;
	config.voice.binary = "/opt/whisper".into();
	config.travel.map_app = MapApp::GoogleMaps;
	config.save_at(&path, &baseline).unwrap();

	// The phone's smaller config knows none of these.
	zenosyne_core::settings::update(&path, |phone: &mut zenosyne_core::config::Config| {
		phone.calendar.weekly_day_width = 200;
		phone.travel.show = true;
	})
	.unwrap();

	let saved = read(&path);
	assert_eq!(saved.views.dock_side, DockSide::Bottom);
	assert_eq!(saved.panel.width, 240);
	assert_eq!(saved.voice.binary, "/opt/whisper");
	assert_eq!(saved.travel.map_app, MapApp::GoogleMaps);
	assert!(saved.travel.show);
	assert_eq!(saved.calendar.weekly_day_width, 200);
}

#[test]
fn shared_data_is_saved_to_the_database_and_read_back_with_the_config() {
	let (_directory, path) = database();
	let baseline = read(&path);
	let mut config = baseline.clone();
	config.notepad.text = "milk".into();
	config.notepad.font_size = 120;
	config.brain_dump.set(
		chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap(),
		"idea".into(),
	);
	config.save_at(&path, &baseline).unwrap();
	assert_eq!(read(&path), config);
	assert!(read(&path).stored_same(&config));
}

#[test]
fn unknown_settings_warn_without_discarding_known_settings() {
	let (_directory, path) = database();
	zenosyne_core::settings::update(&path, |config: &mut Config| {
		config.appearance.theme = "Ocean".into();
		config.alarm.sound.volume = 25;
	})
	.unwrap();
	// As a newer version would store them.
	let mut phone = zenosyne_core::settings::load::<serde_json::Value>(&path, |_| {})
		.unwrap()
		.value;
	phone["future_section"] = serde_json::json!({"setting": true});
	phone["appearance"]["future_theme_setting"] = 42.into();
	zenosyne_core::settings::save(&path, &serde_json::json!({}), &phone).unwrap();

	let mut ignored = Vec::new();
	let config = zenosyne_core::settings::load::<Config>(&path, |path| ignored.push(path))
		.unwrap()
		.value;
	assert_eq!(config.appearance.theme, "Ocean");
	assert_eq!(config.alarm.sound.volume, 25);
	assert_eq!(ignored.len(), 2, "{ignored:?}");
	assert!(ignored.contains(&"future_section".to_owned()));
	assert!(ignored.contains(&"appearance.future_theme_setting".to_owned()));

	// A save of something else leaves them stored.
	let baseline = read(&path);
	let mut changed = baseline.clone();
	changed.window.width = 500.0;
	changed.save_at(&path, &baseline).unwrap();
	let mut ignored = Vec::new();
	zenosyne_core::settings::load::<Config>(&path, |path| ignored.push(path)).unwrap();
	assert_eq!(ignored.len(), 2);
}

#[test]
fn the_watcher_sends_the_settings_and_then_each_change() {
	use iced::futures::StreamExt;
	let (_directory, path) = database();
	zenosyne_core::settings::update(&path, |config: &mut Config| config.alarm.sound.volume = 25)
		.unwrap();
	let (sender, receiver) = std::sync::mpsc::channel();
	let watched = path.clone();
	let worker = std::thread::spawn(move || {
		iced::futures::executor::block_on(async move {
			let changes = config_changes_at(Some(watched));
			iced::futures::pin_mut!(changes);
			while let Some(config) = changes.next().await {
				let done = config.alarm.sound.volume == 60;
				if sender.send(config).is_err() || done {
					break;
				}
			}
		});
	});
	let wait_for_volume = |volume| {
		let deadline = std::time::Instant::now() + Duration::from_secs(5);
		loop {
			let config = receiver
				.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
				.unwrap();
			if config.alarm.sound.volume == volume {
				break;
			}
		}
	};
	wait_for_volume(25);
	for volume in [40, 60] {
		zenosyne_core::settings::update(&path, |config: &mut Config| {
			config.alarm.sound.volume = volume;
		})
		.unwrap();
		wait_for_volume(volume);
	}
	worker.join().unwrap();
}

use super::*;

#[test]
fn the_managed_task_lists_are_inbox_triaged_and_backlog() {
	assert_eq!(crate::inbox::DEFAULT_LIST, "Inbox");
	assert_eq!(CalendarSettings::DEFAULT_TRIAGED_LIST, "Triaged");
	assert_eq!(CalendarSettings::DEFAULT_BACKLOG_LIST, "Backlog");
	assert_eq!(
		TriageRequirements::default(),
		TriageRequirements {
			estimate: true,
			project: true,
			priority: true
		}
	);
}

#[test]
fn view_settings_round_trip_custom_sizes() {
	let config: Config = toml::from_str("[window]\nwidth = 320.0").unwrap();
	assert_eq!(config.views.calendar_width(config.window.width), 320.0);
	assert_eq!(config.views.time_block_width(), 400.0);
	assert_eq!(config.views.detail_width(), 360.0);
	assert_eq!(config.views.margin(), 8.0);

	let config: Config = toml::from_str(
		"[views]\ncalendar_width = 280.0\ntime_block_width = 360.0\ndetail_width = 320.0\nmargin = 12.0",
	)
	.unwrap();
	let restored: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
	assert_eq!(restored, config);
	assert_eq!(restored.views.calendar_width(200.0), 280.0);
	assert_eq!(restored.views.time_block_width(), 360.0);
	assert_eq!(restored.views.detail_width(), 320.0);
	assert_eq!(restored.views.margin(), 12.0);
}

#[test]
fn hand_edited_view_sizes_cannot_break_the_layout() {
	let views: ViewSettings = toml::from_str(
		"calendar_width = nan\ntime_block_width = -1.0\ndetail_width = inf\nmargin = inf",
	)
	.unwrap();
	assert_eq!(views.calendar_width(260.0), 260.0);
	assert_eq!(views.time_block_width(), ViewSettings::MIN_WIDTH);
	assert_eq!(views.detail_width(), 360.0);
	assert_eq!(views.margin(), 8.0);
}

#[test]
fn the_panel_settings_live_in_the_main_config() {
	let config: Config = toml::from_str("[panel]\nside = \"right\"\nwidth = 240").unwrap();
	assert_eq!(config.panel.side, crate::panel::Side::Right);
	assert_eq!(config.panel.width, 240);
	assert_eq!(config.panel.toggle_visibility, ["Super+F"]);

	let restored: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
	assert_eq!(restored.panel, config.panel);

	let config: Config = toml::from_str("").unwrap();
	assert_eq!(config.panel, crate::panel::PanelConfig::default());
}

#[test]
fn window_options_default_to_the_desktop_and_round_trip() {
	let views = ViewSettings::default();
	assert_eq!(views.window_animation, WindowAnimation::DesktopDefault);
	assert_eq!(views.fade_duration_ms(), 150);
	assert!(views.dock_hour_lines);
	assert!(!views.dock_follows_panel);

	let views: ViewSettings =
		toml::from_str("window_animation = \"fade_in\"\nfade_duration_ms = 99999").unwrap();
	assert_eq!(views.window_animation, WindowAnimation::FadeIn);
	assert_eq!(views.fade_duration_ms(), ViewSettings::MAX_FADE_DURATION_MS);
	let back: ViewSettings = toml::from_str(&toml::to_string(&views).unwrap()).unwrap();
	assert_eq!(back, views);
}

#[test]
fn the_dock_edge_and_margins_round_trip() {
	let views: ViewSettings =
		toml::from_str("dock_side = \"bottom\"\ndock_left_margin = 18.0\ndock_right_margin = 18.0")
			.unwrap();
	assert_eq!(views.dock_side, DockSide::Bottom);
	assert_eq!(views.dock_left_margin(), 18.0);
	assert_eq!(views.dock_right_margin(), 18.0);
	let back: ViewSettings = toml::from_str(&toml::to_string(&views).unwrap()).unwrap();
	assert_eq!(back, views);
}

#[test]
fn the_shared_border_round_trips_and_clamps() {
	let views = ViewSettings::default();
	assert_eq!(views.border_width(), 1.0);
	let views: ViewSettings =
		toml::from_str("panel_border_inner_width = 4.0\npanel_border_inner_color = \"#445566\"")
			.unwrap();
	assert_eq!(views.border_width(), 4.0);
	assert_eq!(views.border_color.to_string(), "#445566");
	let back: ViewSettings = toml::from_str(&toml::to_string(&views).unwrap()).unwrap();
	assert_eq!(back, views);
	let views: ViewSettings = toml::from_str("panel_border_inner_width = 99.0").unwrap();
	assert_eq!(views.border_width(), ViewSettings::MAX_BORDER_WIDTH);
	let views: ViewSettings = toml::from_str("panel_border_inner_width = nan").unwrap();
	assert_eq!(views.border_width(), 1.0);
}

#[test]
fn legacy_inner_border_settings_are_preserved_without_the_outer_border() {
	let views: ViewSettings = toml::from_str("panel_border_inner_width = 4.0\npanel_border_inner_color = \"#445566\"\npanel_border_outer_width = 2.0\npanel_border_outer_color = \"#112233\"").unwrap();
	assert_eq!(views.border_width(), 4.0);
	assert_eq!(views.border_color.to_string(), "#445566");
	let saved = toml::to_string(&views).unwrap();
	assert!(saved.contains("panel_border_inner_width"));
	assert!(!saved.contains("border_outer"));
}

#[test]
fn each_set_of_monitors_keeps_its_own_choices() {
	use MonitorChoice::{Active, All, Named};
	let laptop = "eDP-1";
	let desk = "DP-1 (Dell U2720Q), eDP-1";
	let mut views = ViewSettings::default();
	assert!(views.monitors_connected(laptop));
	let on_laptop = MonitorPlacement {
		dock: All,
		panel: Named("eDP-1".into()),
	};
	views.set_monitors(Some(laptop), on_laptop.clone());

	// Plugging a monitor in keeps the choices in effect, until others
	// are made for that set of monitors.
	assert!(views.monitors_connected(desk));
	assert_eq!(views.monitors(Some(desk)), on_laptop);
	let at_desk = MonitorPlacement {
		dock: Active,
		panel: Named("DP-1".into()),
	};
	views.set_monitors(Some(desk), at_desk.clone());

	// Unplugged, the laptop's come back; plugged in again, the desk's.
	views.monitors_connected(laptop);
	assert_eq!(views.monitors(Some(laptop)), on_laptop);
	views.monitors_connected(desk);
	assert_eq!(views.monitors(Some(desk)), at_desk);

	// Another monitor starts with those in effect as it is plugged in,
	// not with whichever were chosen last.
	views.monitors_connected(laptop);
	let office = "HDMI-A-1, eDP-1";
	assert!(views.monitors_connected(office));
	assert_eq!(views.monitors(Some(office)), on_laptop);
	assert!(!views.monitors_connected(office), "nothing new to note");
	// Monitors that cannot be listed get the current choices.
	assert_eq!(views.monitors(None), on_laptop);
}

#[test]
fn the_earlier_multimonitor_settings_carry_over() {
	use MonitorChoice::{Active, All, Named};
	let views = ViewSettings {
		panel_monitor: Some("DP-2".into()),
		..ViewSettings::default()
	};
	// The dock was with the panel unless on every monitor.
	assert_eq!(
		views.monitors(Some("DP-2, eDP-1")),
		MonitorPlacement {
			dock: Named("DP-2".into()),
			panel: Named("DP-2".into()),
		}
	);
	let mut views = ViewSettings {
		dock_all_monitors: true,
		..views
	};
	let carried = MonitorPlacement {
		dock: All,
		panel: Named("DP-2".into()),
	};
	assert_eq!(views.monitors(None), carried);
	assert_eq!(
		ViewSettings::default().monitors(None),
		MonitorPlacement {
			dock: Active,
			panel: Active,
		}
	);

	assert!(views.monitors_connected("DP-2, eDP-1"));
	assert!(!views.dock_all_monitors);
	assert_eq!(views.panel_monitor, None);
	assert_eq!(views.monitors(Some("DP-2, eDP-1")), carried);
}

#[test]
fn the_multimonitor_choices_are_stored() {
	let (_directory, path) = database();
	zenosyne_core::settings::update(&path, |config: &mut Config| {
		config.views.dock_all_monitors = true;
	})
	.unwrap();
	let baseline = read(&path);
	let mut config = baseline.clone();
	config.views.set_monitors(
		Some("DP-1 (Dell U2720Q), eDP-1"),
		MonitorPlacement {
			dock: MonitorChoice::All,
			panel: MonitorChoice::Named("DP-1".into()),
		},
	);
	config.save_at(&path, &baseline).unwrap();

	let saved = read(&path);
	assert_eq!(saved.views, config.views);
	assert!(!saved.views.dock_all_monitors, "replaced");
}

#[test]
fn the_dock_width_defaults_and_stays_within_bounds() {
	let views: ViewSettings = toml::from_str("").unwrap();
	assert_eq!(views.dock_width(), 10.0);

	let views: ViewSettings = toml::from_str("dock_width = 400.0").unwrap();
	assert_eq!(views.dock_width(), ViewSettings::MAX_DOCK_WIDTH);

	let views: ViewSettings = toml::from_str("dock_width = nan").unwrap();
	assert_eq!(views.dock_width(), 10.0);
}

#[test]
fn defaults_round_trip_through_toml() {
	let original = Config::default();
	let text = toml::to_string_pretty(&original).unwrap();
	let parsed: Config = toml::from_str(&text).unwrap();

	assert_eq!(original, parsed);
}

#[test]
fn a_partial_config_keeps_defaults_for_everything_else() {
	let parsed: Config = toml::from_str(
		r#"
            [alarm.sound]
            volume = 25
            "#,
	)
	.unwrap();

	assert_eq!(parsed.alarm.sound.volume, 25);
	assert_eq!(parsed.alarm.sound.repeats, Sound::default().repeats);
	assert_eq!(parsed.appearance, Appearance::default());
}

#[test]
fn builtin_and_custom_sounds_both_parse() {
	let builtin: Config = toml::from_str("[alarm.sound]\nchoice = \"bell\"").unwrap();
	assert_eq!(builtin.alarm.sound.choice, SoundChoice::Builtin(Tone::Bell));

	let custom: Config = toml::from_str("[alarm.sound.choice]\nfile = \"/tmp/alarm.ogg\"").unwrap();
	assert_eq!(
		custom.alarm.sound.choice,
		SoundChoice::Custom {
			file: PathBuf::from("/tmp/alarm.ogg")
		}
	);
}

#[test]
fn flash_rate_is_capped_regardless_of_config() {
	let flash = Flash {
		pulse_ms: 10,
		..Flash::default()
	};

	assert_eq!(flash.pulse_period(), Flash::MIN_PULSE);
}

#[test]
fn dock_margins_can_be_saved_independently() {
	let mut views: ViewSettings =
		toml::from_str("dock_left_margin = 18.0\ndock_right_margin = 18.0").unwrap();
	assert_eq!(
		(views.dock_left_margin(), views.dock_right_margin()),
		(18.0, 18.0)
	);
	views.dock_left_margin = Some(0.0);
	views.dock_right_margin = Some(32.0);
	let restored: ViewSettings = toml::from_str(&toml::to_string(&views).unwrap()).unwrap();
	assert_eq!(
		(restored.dock_left_margin(), restored.dock_right_margin()),
		(0.0, 32.0)
	);
}

#[test]
fn the_day_ends_at_midnight_by_default() {
	let parsed: Config = toml::from_str("").unwrap();
	assert_eq!(parsed.calendar.day_end_hour, 0);
	assert_eq!(parsed.calendar.day_start_hour(), 0);
	assert_eq!(parsed.calendar.day_end_minutes(), 0);
}

#[test]
fn an_out_of_range_day_end_hour_is_clamped() {
	let settings = CalendarSettings {
		day_end_hour: 99,
		..CalendarSettings::default()
	};

	assert_eq!(
		settings.day_start_hour(),
		CalendarSettings::MAX_DAY_END_HOUR
	);
	assert_eq!(settings.day_end_minutes(), 5 * 60);
}

#[test]
fn a_custom_task_color_survives_a_round_trip() {
	let mut settings = CalendarSettings::default();
	let red = Color::from_rgb8(0xDC, 0x21, 0x27);
	settings.set_task_color("tasks:list", Some(red));

	let text = toml::to_string_pretty(&settings).unwrap();
	let parsed: CalendarSettings = toml::from_str(&text).unwrap();

	assert_eq!(parsed.task_color("tasks:list"), Some(red));
	assert_eq!(parsed.task_color("tasks:other"), None);
}

#[test]
fn clearing_a_task_color_forgets_it() {
	let mut settings = CalendarSettings::default();
	settings.set_task_color("tasks:list", Some(Color::WHITE));
	settings.set_task_color("tasks:list", None);

	assert_eq!(settings.task_color("tasks:list"), None);
	assert!(settings.task_colors.is_empty());
}

#[test]
fn an_empty_task_color_map_is_left_out_of_the_config_file() {
	let text = toml::to_string_pretty(&CalendarSettings::default()).unwrap();
	assert!(!text.contains("task_colors"), "got {text:?}");
}

#[test]
fn a_notepad_survives_a_round_trip() {
	let mut config = Config::default();
	config.notepad.text = "remember the milk\nand the bread".to_owned();
	config.notepad.font_size = 150;

	let text = toml::to_string_pretty(&config).unwrap();
	let parsed: Config = toml::from_str(&text).unwrap();

	assert_eq!(parsed.notepad.text, config.notepad.text);
	assert_eq!(parsed.notepad.font_size, 150);
}

#[test]
fn a_blank_notepad_is_left_out_of_the_config_file() {
	let text = toml::to_string_pretty(&Config::default()).unwrap();
	assert!(!text.contains("notepad"), "got {text:?}");
}

#[test]
fn a_notepad_with_a_size_of_its_own_is_kept() {
	let mut config = Config::default();
	config.notepad.font_size = 150;

	let text = toml::to_string_pretty(&config).unwrap();
	let parsed: Config = toml::from_str(&text).unwrap();

	assert_eq!(parsed.notepad.font_size, 150);
}

#[test]
fn the_notepad_text_size_is_clamped_to_what_fits() {
	let tiny = Notepad {
		font_size: 10,
		..Notepad::default()
	};
	let huge = Notepad {
		font_size: 250,
		..Notepad::default()
	};

	assert_eq!(tiny.font_scale(), f32::from(Notepad::MIN_FONT_SIZE) / 100.0);
	assert_eq!(huge.font_scale(), f32::from(Notepad::MAX_FONT_SIZE) / 100.0);
}

#[test]
fn toggling_a_calendar_off_and_on_round_trips() {
	let mut settings = CalendarSettings::default();
	settings.set_calendar_enabled("work", false);
	assert_eq!(settings.disabled, vec!["work".to_owned()]);
	settings.set_calendar_enabled("work", false);
	assert_eq!(settings.disabled.len(), 1);
	settings.set_calendar_enabled("work", true);
	assert!(settings.disabled.is_empty());
}

#[test]
fn volume_curve_spans_silence_to_unity() {
	let silent = Sound {
		volume: 0,
		..Sound::default()
	};
	let loud = Sound {
		volume: 100,
		..Sound::default()
	};
	let over = Sound {
		volume: 250,
		..Sound::default()
	};

	assert_eq!(silent.gain(), 0.0);
	assert_eq!(loud.gain(), 1.0);
	assert_eq!(over.gain(), 1.0);
}

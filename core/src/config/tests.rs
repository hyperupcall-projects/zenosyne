use super::*;

#[test]
fn an_estimate_wins_over_the_default_task_duration() {
	let mut settings: CalendarSettings = serde_json::from_str("{}").unwrap();
	assert_eq!(settings.task_minutes(0), 30);
	settings.default_task_minutes = 5;
	assert_eq!(settings.task_minutes(0), 5);
	assert_eq!(settings.task_minutes(45), 45);
	// Not offered, so not from this app's Settings.
	settings.default_task_minutes = 0;
	assert_eq!(settings.task_minutes(0), 30);
}

#[test]
fn projects_and_habits_saved_without_an_area_are_read_as_unassigned() {
	for json in [
		r#"{"id":7,"name":"Old"}"#,
		r#"{"id":7,"name":"Old","area":null}"#,
	] {
		let project: Project = serde_json::from_str(json).unwrap();
		assert_eq!(project.area, OTHER_AREA, "{json}");
	}
	let habit: crate::habits::Habit = serde_json::from_value(
		serde_json::to_value(crate::habits::Habit::new("h", "Read"))
			.map(|mut v| {
				v.as_object_mut().unwrap().remove("area");
				v
			})
			.unwrap(),
	)
	.unwrap();
	assert_eq!(habit.area, OTHER_AREA);
	// From now on the area is always written.
	let written = serde_json::to_value(&habit).unwrap();
	assert_eq!(written["area"], OTHER_AREA);
}

#[test]
fn legacy_items_keep_their_inferred_goals_after_reordering() {
	let mut projects = ProjectsSettings::default();
	let first = projects.add_goal(PERSONAL_AREA, "First".into()).unwrap();
	let second = projects.add_goal(PERSONAL_AREA, "Second".into()).unwrap();
	let objective = projects
		.add_objective(PERSONAL_AREA, second, "Existing link".into())
		.unwrap();
	let project = projects.add("Legacy project".into());
	projects
		.items
		.iter_mut()
		.find(|p| p.id == project)
		.unwrap()
		.area = PERSONAL_AREA;
	let mut habit = crate::habits::Habit::new("legacy", "Legacy habit");
	habit.area = PERSONAL_AREA;
	projects
		.objective_mut(objective)
		.unwrap()
		.habits
		.push(habit.id.clone());
	assert!(projects.migrate_item_goals(std::slice::from_ref(&habit)));
	assert!(!projects.migrate_item_goals(std::slice::from_ref(&habit)));

	let mut restored: ProjectsSettings =
		toml::from_str(&toml::to_string(&projects).unwrap()).unwrap();
	restored.area_mut(PERSONAL_AREA).unwrap().goals.swap(0, 1);
	assert_eq!(
		restored.project_goal(restored.get(project).unwrap()),
		Some(first)
	);
	assert_eq!(restored.habit_goal(&habit), Some(second));
	assert!(restored.remove_goal(first));
	assert_eq!(
		restored.project_goal(restored.get(project).unwrap()),
		Some(second)
	);
}

#[test]
fn other_is_generated_and_displays_unassigned_projects() {
	let mut projects = ProjectsSettings::default();
	let other = projects.area(OTHER_AREA).unwrap();
	assert_eq!(other.name, "Other");
	assert_eq!(
		other.summary,
		"Automatically generated for uncategorized things."
	);
	assert!(other.vision.is_empty());
	assert!(projects.area_mut(OTHER_AREA).is_none());
	assert!(projects.add_goal(OTHER_AREA, "Fit".into()).is_none());
	assert!(projects.clean_area_name(" other ", None).is_err());
	assert_eq!(projects.life_areas().last().unwrap().id, OTHER_AREA);
	assert!(
		serde_json::to_value(&projects).unwrap()["areas"]
			.as_array()
			.unwrap()
			.iter()
			.all(|area| area["id"] != OTHER_AREA)
	);

	let area = projects.add_area("Health".into());
	projects.items[0].area = area;
	projects.remove_area(area);
	assert!(projects.items.iter().all(|p| p.area == OTHER_AREA));
	// Display missing areas in Other and preserve the stored assignment.
	projects.items[1].area = PERSONAL_AREA;
	projects.items[0].area = u64::MAX;
	projects.ensure_personal_area();
	assert_eq!(projects.resolve_area(projects.items[0].area), OTHER_AREA);
	assert_eq!(projects.items[0].area, u64::MAX);
	assert_eq!(projects.resolve_area(projects.items[1].area), PERSONAL_AREA);
}

#[test]
fn other_has_something_in_it_only_with_unassigned_projects_or_habits() {
	let mut projects = ProjectsSettings::default();
	projects.items.clear();
	assert!(!projects.has_unassigned(&[]));

	let id = projects.add("Trail plan".into());
	assert!(projects.has_unassigned(&[]));
	projects.items[0].area = PERSONAL_AREA;
	assert!(!projects.has_unassigned(&[]));
	// An area that is gone counts as unassigned.
	projects.items[0].area = u64::MAX;
	assert!(projects.has_unassigned(&[]));
	projects.remove(id);

	let mut habit = crate::habits::Habit::new("h1", "Stretch");
	assert!(projects.has_unassigned(std::slice::from_ref(&habit)));
	habit.area = PERSONAL_AREA;
	assert!(!projects.has_unassigned(std::slice::from_ref(&habit)));
}

#[test]
fn projects_from_all_areas_sort_by_their_path() {
	let mut projects = ProjectsSettings::default();
	let health = projects.add_area("Health".into());
	let zoo = projects.add_area("zoo".into());
	let gym = projects.add("Gym".into());
	let animals = projects.add("Animals".into());
	for (id, area) in [(gym, health), (animals, zoo)] {
		projects.items.iter_mut().find(|p| p.id == id).unwrap().area = area;
	}
	let paths: Vec<_> = projects
		.sorted_paths()
		.into_iter()
		.map(|(_, path)| path)
		.collect();
	assert_eq!(
		paths,
		[
			"Health/Gym",
			"Other/Personal",
			"Other/Personal/Chores",
			"Other/School/Calculus",
			"Other/School/Homework",
			"Other/Work",
			"zoo/Animals",
		]
	);
}

#[test]
fn objectives_require_an_existing_goal_in_their_area() {
	let mut projects = ProjectsSettings::default();
	let health = projects.add_area("Health".into());
	let goal = projects.add_goal(PERSONAL_AREA, "Fit".into()).unwrap();
	let elsewhere = projects.add_goal(health, "Sleep well".into()).unwrap();
	for invalid in [0, elsewhere] {
		assert!(
			projects
				.add_objective(PERSONAL_AREA, invalid, "Run".into())
				.is_none()
		);
	}
	let objective = projects
		.add_objective(PERSONAL_AREA, goal, "Run".into())
		.unwrap();
	assert_eq!(projects.find_objective(objective).unwrap().1.goal, goal);
	assert!(!projects.remove_goal(goal));
	assert!(projects.find_goal(goal).is_some());
	assert!(projects.remove_goal(elsewhere));
}

#[test]
fn legacy_objectives_are_preserved_under_general_goals_only_once() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	let legacy = serde_json::json!({
		"items": [],
		"areas": [
			{
				"id": 1, "name": "Personal",
				"goals": [{"id": 10, "name": "Fit"}],
				"objectives": [
					{"id": 100, "name": "Run", "goal": 10},
					{"id": 101, "name": "Read", "habits": ["h1"], "projects": [7],
					 "focus": true, "measure": "number", "target": 12,
					 "check_ins": [{"date": "2026-11-09", "value": 3}]},
					{"id": 102, "name": "Walk", "goal": null},
					{"id": 103, "name": "Plan", "goal": 20},
					{"id": 104, "name": "Travel", "goal": 999}
				]
			},
			{
				"id": 2, "name": "Health",
				"goals": [{"id": 20, "name": "Sleep well"}],
				"objectives": [{"id": 200, "name": "Sleep", "goal": null}]
			},
			{"id": 3, "name": "Work"}
		]
	});
	crate::shared_data::save_section(&path, "projects", &legacy).unwrap();
	let before = Config::load_from(&path);
	let mut after = before.clone();
	assert!(after.projects.migrate_objective_goals());
	assert!(!after.projects.migrate_objective_goals());

	for (old_area, area) in before.projects.areas.iter().zip(&after.projects.areas) {
		if area.id == 3 {
			assert!(
				area.goals.is_empty(),
				"areas without orphaned objectives stay as they were"
			);
			continue;
		}
		let general = area.goals.last().unwrap();
		assert_eq!(general.name, "General");
		for (old, objective) in old_area.objectives.iter().zip(&area.objectives) {
			let mut expected = old.clone();
			if old_area.goal(old.goal).is_none() {
				expected.goal = general.id;
			}
			assert_eq!(*objective, expected, "only the missing goal is changed");
		}
	}
	assert_ne!(
		after.projects.areas[0].goals[1].id,
		after.projects.areas[1].goals[1].id
	);
	crate::settings::save(&path, &before, &after).unwrap();
	let mut reloaded = Config::load_from(&path);
	assert_eq!(reloaded.projects, after.projects);
	assert!(
		!reloaded.projects.migrate_objective_goals(),
		"the saved flag survives a restart"
	);

	// Moving the objectives and removing General does not recreate it.
	let baseline = reloaded.clone();
	for area in &mut reloaded.projects.areas {
		if let Some(goal) = area.goals.first() {
			let goal = goal.id;
			for objective in &mut area.objectives {
				objective.goal = goal;
			}
			area.goals.truncate(1);
		}
	}
	crate::settings::save(&path, &baseline, &reloaded).unwrap();
	let mut again = Config::load_from(&path);
	assert!(!again.projects.migrate_objective_goals());
	assert_eq!(again.projects, reloaded.projects);
	assert!(
		again
			.projects
			.areas
			.iter()
			.flat_map(|a| &a.goals)
			.all(|g| g.name != "General")
	);
}

#[test]
fn legacy_directories_and_database_are_moved_once() {
	use std::fs;
	let root = tempfile::tempdir().unwrap();
	let legacy = ProjectDirs::under(&root.path().join("old"));
	let current = ProjectDirs::under(&root.path().join("new"));
	fs::create_dir_all(&legacy.data_local).unwrap();
	fs::write(legacy.data_local.join("timeparagon.sqlite3"), "pages").unwrap();
	fs::write(legacy.data_local.join("timeparagon.sqlite3-wal"), "wal").unwrap();
	fs::write(legacy.data_local.join("timeparagon-sync.owner"), "").unwrap();
	fs::create_dir_all(&legacy.config).unwrap();
	fs::write(legacy.config.join("config.toml.imported"), "old").unwrap();
	// A directory the new name already has is left alone, both copies intact.
	fs::create_dir_all(legacy.state.as_ref().unwrap()).unwrap();
	fs::write(legacy.state.as_ref().unwrap().join("secrets.json"), "old").unwrap();
	fs::create_dir_all(current.state.as_ref().unwrap()).unwrap();

	migrate_legacy_dirs(&legacy, &current, "timeparagon");

	let local = &current.data_local;
	assert_eq!(
		fs::read_to_string(local.join("zenosyne.sqlite3")).unwrap(),
		"pages"
	);
	assert_eq!(
		fs::read_to_string(local.join("zenosyne.sqlite3-wal")).unwrap(),
		"wal"
	);
	assert!(!local.join("timeparagon.sqlite3").exists());
	assert!(!local.join("timeparagon-sync.owner").exists());
	assert!(!legacy.data_local.exists());
	assert!(current.config.join("config.toml.imported").exists());
	assert!(legacy.state.as_ref().unwrap().join("secrets.json").exists());
	assert!(
		!current
			.state
			.as_ref()
			.unwrap()
			.join("secrets.json")
			.exists()
	);

	// Running again, as every process does, changes nothing.
	fs::write(local.join("zenosyne.sqlite3"), "newer").unwrap();
	migrate_legacy_dirs(&legacy, &current, "timeparagon");
	assert_eq!(
		fs::read_to_string(local.join("zenosyne.sqlite3")).unwrap(),
		"newer"
	);
}

fn database() -> (tempfile::TempDir, PathBuf) {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	(directory, path)
}

/// A desktop setting this type knows nothing about, to check it survives.
fn desktop_setting(path: &Path) -> Option<String> {
	let mut db = crate::task_db::Database::open(path).unwrap();
	let connection = db.connection();
	connection
		.execute(
			"INSERT INTO device_settings VALUES('window.width','321') ON CONFLICT DO NOTHING",
			[],
		)
		.unwrap();
	connection
		.query_row(
			"SELECT value FROM device_settings WHERE key='window.width'",
			[],
			|row| row.get(0),
		)
		.ok()
}

#[test]
fn notes_folder_setting_preserves_desktop_settings() {
	let (_directory, path) = database();
	desktop_setting(&path);
	save_notes_directory_at(&path, "  ~/Documents/Shared Notes  ").unwrap();
	assert_eq!(
		Config::load_from(&path).notes.directory,
		"~/Documents/Shared Notes"
	);
	assert_eq!(desktop_setting(&path).as_deref(), Some("321"));
	save_notes_directory_at(&path, " ").unwrap();
	assert!(Config::load_from(&path).notes.path().is_none());
}

#[test]
fn the_sync_server_is_used_once_it_is_entered() {
	let (directory, path) = database();
	let secrets = directory.path().join("secrets.json");
	desktop_setting(&path);
	let load = || Config::load_from(&path).database_sync;
	assert!(load().server().is_none());

	let save = |url: &str| save_zenosyne_sync_server_at(&path, &secrets, url, " word ");
	save(" https://sync.example.com/ ").unwrap();
	let url = || load().server().map(|server| server.url);
	assert_eq!(url().as_deref(), Some("https://sync.example.com"));
	// The password is with the secrets, not in the database.
	assert_eq!(
		crate::secrets::read::<String>(&secrets, SYNC_SERVER_PASSWORD).unwrap(),
		Some("word".into())
	);
	let stored = std::fs::read(&path).unwrap();
	assert!(!stored.windows(6).any(|bytes| bytes == b"\"word\""));

	let error = save("sync.example.com").unwrap_err();
	assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
	assert_eq!(url().as_deref(), Some("https://sync.example.com"));
	assert_eq!(desktop_setting(&path).as_deref(), Some("321"));
}

#[test]
fn a_server_saved_by_an_older_version_is_still_used() {
	let (_directory, path) = database();
	crate::settings::update(&path, |config: &mut serde_json::Value| {
		*config = serde_json::json!({"database_sync": {
			"url": "https://old.example.com",
			"zenosyne_server": true,
			"zenosyne_server_url": "https://sync.example.com",
		}});
	})
	.unwrap();
	let server = Config::load_from(&path).database_sync.server();
	assert_eq!(
		server.map(|server| server.url).as_deref(),
		Some("https://sync.example.com")
	);
}

#[test]
fn addresses_of_the_zenosyne_sync_server_are_checked() {
	for (typed, saved) in [
		("https://sync.example.com", "https://sync.example.com"),
		(" http://10.0.0.2:8090/ ", "http://10.0.0.2:8090"),
	] {
		assert_eq!(zenosyne_server_url(typed).as_deref(), Ok(saved));
	}
	for typed in [
		"",
		"sync.example.com",
		"ftp://sync.example.com",
		"https://",
		"https://:word@sync.example.com",
		"https://a b.com",
	] {
		assert!(zenosyne_server_url(typed).is_err(), "{typed}");
	}
}

#[test]
fn shared_documents_come_back_with_the_settings() {
	let (_directory, path) = database();
	let mut dumps = crate::brain_dump::Dumps::default();
	dumps.set(
		chrono::NaiveDate::from_ymd_opt(2026, 11, 4).unwrap(),
		"idea".into(),
	);
	crate::shared_data::save_section(&path, "brain_dump", &dumps).unwrap();
	let notepad = NotepadText { text: "new".into() };
	crate::shared_data::save_section(&path, "notepad", &notepad).unwrap();

	let read = Config::load_from(&path);
	assert_eq!(read.brain_dump, dumps);
	assert_eq!(read.notepad.text, "new");
}

#[test]
fn the_time_format_is_read_from_the_shared_appearance_table() {
	let config: Config =
		toml::from_str("[appearance]\ntheme = \"Dark\"\ntime_format = \"compact\"").unwrap();
	assert_eq!(
		config.appearance.time_format,
		crate::calendar::time_format::TimeFormat::Compact
	);
	assert_eq!(
		Config::default().appearance.time_format,
		crate::calendar::time_format::TimeFormat::TwentyFourHour
	);
}

#[test]
fn distance_unit_defaults_and_round_trips_in_shared_config() {
	use crate::places::DistanceUnit;
	let old: Config = toml::from_str("[appearance]\ntime_format = 'compact'").unwrap();
	assert_eq!(old.appearance.distance_unit, DistanceUnit::Kilometers);
	for unit in DistanceUnit::ALL {
		let mut config = old.clone();
		config.appearance.distance_unit = unit;
		let saved = toml::to_string(&config).unwrap();
		let restored: Config = toml::from_str(&saved).unwrap();
		assert_eq!(restored.appearance.distance_unit, unit);
	}
}

#[test]
fn saving_the_client_keeps_other_settings() {
	let (_directory, path) = database();
	save_task_sort_at(
		&path,
		crate::task_list::TaskListKind::Inbox,
		crate::calendar::task_sort::InboxSort::ALL[1],
	)
	.unwrap();
	save_google_client_at(&path, " id ", " secret ").unwrap();
	save_google_client_at(&path, "id2", "secret2").unwrap();
	let config = Config::load_from(&path);
	assert_eq!(config.calendar.client_id, "id2");
	assert_eq!(config.calendar.client_secret, "secret2");
	assert_eq!(
		config.calendar.inbox_sort,
		crate::calendar::task_sort::InboxSort::ALL[1]
	);
}

#[test]
fn travel_color_is_saved_and_stays_opaque() {
	let (_directory, path) = database();
	assert_eq!(
		Config::load_from(&path).calendar.travel_color(),
		colors::TRAVEL
	);
	let custom = Color::from_rgba8(0x18, 0x62, 0x40, 0.5);
	update_at(&path, |config| {
		config.calendar.travel_color = Some(HexColor(custom))
	})
	.unwrap();
	assert_eq!(
		Config::load_from(&path).calendar.travel_color(),
		Color::from_rgb8(0x18, 0x62, 0x40)
	);
	update_at(&path, |config| config.calendar.travel_color = None).unwrap();
	assert_eq!(
		Config::load_from(&path).calendar.travel_color(),
		colors::TRAVEL
	);
}

#[test]
fn saving_the_sleep_schedule_reads_back_and_keeps_other_settings() {
	use crate::calendar::sleep;

	let (_directory, path) = database();
	save_travel_show_at(&path, true).unwrap();
	let mut settings = CalendarSettings::default();
	let from = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	sleep::set_weekday_times(
		&mut settings,
		from,
		sleep::Times {
			bedtime: chrono::NaiveTime::from_hms_opt(23, 15, 0).unwrap(),
			wakeup: chrono::NaiveTime::from_hms_opt(7, 30, 0).unwrap(),
		},
	);

	save_sleep_schedule_at(&path, &settings).unwrap();

	let config = Config::load_from(&path);
	assert!(config.travel.show);
	assert_eq!(config.calendar.sleep_schedule, settings.sleep_schedule);
	assert_eq!(
		config.calendar.sleep_schedule_changes,
		settings.sleep_schedule_changes
	);
}

#[test]
fn saving_a_task_sort_reads_back_and_leaves_the_other_lists_alone() {
	use crate::calendar::task_sort::InboxSort;
	use crate::task_list::TaskListKind;

	let (_directory, path) = database();
	assert_eq!(
		Config::load_from(&path).calendar.backlog_sort,
		InboxSort::Due
	);
	let mut wanted = CalendarSettings::default();
	for sort in InboxSort::ALL {
		assert_eq!(InboxSort::parse(sort.name()), Some(sort));
		for list in TaskListKind::ALL {
			save_task_sort_at(&path, list, sort).unwrap();
			wanted.set_task_sort(list, sort);
			let saved = Config::load_from(&path).calendar;
			for list in TaskListKind::ALL {
				assert_eq!(saved.task_sort(list), wanted.task_sort(list));
			}
		}
	}
}

#[test]
fn saving_reminders_reads_back_and_keeps_other_settings() {
	use crate::reminders::{ReminderSettings, Sound};
	use crate::sounds::Tone;

	let (_directory, path) = database();
	save_travel_show_at(&path, true).unwrap();
	let mut settings = ReminderSettings {
		enabled: true,
		..ReminderSettings::default()
	};
	settings.travel.alarms[0].sound = Sound::Tone { tone: Tone::Bell };
	settings.events.alarms[0].minutes_before = 25;
	settings.events.alarms.push(crate::reminders::Alarm {
		enabled: false,
		minutes_before: -15,
		sound: Sound::Tone { tone: Tone::Knock },
	});

	save_reminders_at(&path, &settings).unwrap();

	let config = Config::load_from(&path);
	assert_eq!(config.reminders, settings);
	assert!(config.travel.show);
	save_reminders_at(&path, &ReminderSettings::default()).unwrap();
	assert_eq!(
		Config::load_from(&path).reminders,
		ReminderSettings::default()
	);
}

#[test]
fn saving_places_reuses_a_saved_place_and_links_events() {
	let (_directory, path) = database();
	let found = crate::places::Found {
		place_id: "mapbox-1".into(),
		name: "Library".into(),
		address: "1 Main St".into(),
		lat: 1.5,
		lng: 2.5,
	};

	let id = save_found_place_at(&path, &found).unwrap();
	assert_eq!(save_found_place_at(&path, &found).unwrap(), id);
	save_event_place_at(&path, "standup", Some(id)).unwrap();
	save_event_place_at(&path, "other", Some(id)).unwrap();
	save_event_place_at(&path, "other", None).unwrap();

	let saved = Config::load_from(&path);
	assert_eq!(saved.travel.places.len(), 1);
	assert_eq!(saved.travel.places[0].address, "1 Main St");
	assert_eq!(saved.travel.event_places.len(), 1);
	assert_eq!(saved.travel.event_places["standup"], id);
}

#[test]
fn renaming_a_place_keeps_where_it_is() {
	let (_directory, path) = database();
	let found = crate::places::Found {
		place_id: "mapbox-1".into(),
		name: "Starbucks".into(),
		address: "1 Main St".into(),
		lat: 1.5,
		lng: 2.5,
	};
	let id = save_found_place_at(&path, &found).unwrap();

	save_place_name_at(&path, id, "  Study spot ").unwrap();
	save_place_name_at(&path, id + 1, "Gone").unwrap();

	let saved = Config::load_from(&path);
	assert_eq!(saved.travel.places.len(), 1);
	let place = &saved.travel.places[0];
	assert_eq!(place.name, "Study spot");
	assert_eq!(place.address, "1 Main St");
	assert_eq!(place.place_id, "mapbox-1");
	assert_eq!((place.lat, place.lng), (1.5, 2.5));
}

#[test]
fn travel_choices_and_home_save_without_touching_other_settings() {
	use crate::places::{Found, MapApp, TravelMode};

	let (_directory, path) = database();
	crate::settings::update(&path, |config: &mut serde_json::Value| {
		*config = serde_json::json!({
			"appearance": {"theme": "Dark"},
			"calendar": {"client_id": "keep-client"}
		});
	})
	.unwrap();

	let found = Found {
		place_id: "mapbox-home".into(),
		name: "Apartment".into(),
		address: "9 Oak St".into(),
		lat: 3.0,
		lng: 4.0,
	};
	let id = save_found_place_at(&path, &found).unwrap();
	save_default_travel_mode_at(&path, TravelMode::Car).unwrap();
	save_map_app_at(&path, MapApp::GoogleMaps).unwrap();
	save_home_at(&path, Some(id)).unwrap();

	let saved = Config::load_from(&path);
	assert_eq!(saved.travel.default_mode, TravelMode::Car);
	assert_eq!(saved.travel.map_app, MapApp::GoogleMaps);
	assert_eq!(saved.travel.home, Some(id));
	assert_eq!(saved.travel.place(id).unwrap().address, "9 Oak St");
	assert_eq!(saved.calendar.client_id, "keep-client");

	save_home_at(&path, None).unwrap();
	let cleared = Config::load_from(&path);
	assert_eq!(cleared.travel.home, None);
	assert_eq!(cleared.travel.default_mode, TravelMode::Car);
	assert_eq!(cleared.travel.map_app, MapApp::GoogleMaps);
	assert_eq!(cleared.travel.place(id).unwrap().name, "Apartment");

	let all = crate::settings::load::<serde_json::Value>(&path, |_| {})
		.unwrap()
		.value;
	assert_eq!(all["appearance"]["theme"], "Dark");
}

#[test]
fn a_trips_method_and_times_read_back_and_replace_older_ones() {
	use crate::places::{Leg, Route, SavedRoute, TravelMode};

	let (_directory, path) = database();
	let leg = Leg { from: 1, to: 2 };
	let route = |seconds| SavedRoute {
		from: 1,
		to: 2,
		mode: TravelMode::Car,
		seconds,
		meters: 5000,
	};

	save_travel_mode_at(&path, leg, TravelMode::Bike).unwrap();
	save_travel_mode_at(&path, leg, TravelMode::Car).unwrap();
	save_travel_route_at(&path, route(600)).unwrap();
	save_travel_route_at(&path, route(660)).unwrap();

	let saved = Config::load_from(&path).travel;
	assert_eq!(saved.modes.len(), 1);
	assert_eq!(saved.mode_for(1, 2), TravelMode::Car);
	assert_eq!(saved.routes.len(), 1);
	assert_eq!(
		saved.route(leg),
		Some(Route {
			seconds: 660,
			meters: 5000
		})
	);
}

#[test]
fn saving_visibility_keeps_other_settings() {
	let (_directory, path) = database();
	save_google_client_at(&path, "id", "").unwrap();
	let settings = CalendarSettings {
		disabled: vec!["work".into(), "zenosyne:habits".into()],
		show_tasks: false,
		..CalendarSettings::default()
	};
	save_calendar_visibility_at(&path, &settings).unwrap();

	let saved = Config::load_from(&path);
	assert_eq!(saved.calendar.disabled, settings.disabled);
	assert!(!saved.calendar.show_tasks);
	assert_eq!(saved.calendar.client_id, "id");
}

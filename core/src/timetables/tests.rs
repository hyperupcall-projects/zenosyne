use super::*;
use crate::calendar::{Calendar, Snapshot, at_clock};
use crate::timekeeping::{Library, Window, Zone};
use chrono::Duration;

fn los_angeles() -> TimeZone {
	TimeZone::get("America/Los_Angeles").unwrap()
}

fn date(text: &str) -> NaiveDate {
	NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
}

fn hm(hour: u16, minute: u16) -> u16 {
	hour * 60 + minute
}

fn time(hour: u32, minute: u32) -> NaiveTime {
	NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
}

/// A local-time timetable with `blocks` on every day.
fn every_day(blocks: &[(u16, u16)]) -> Timetable {
	let mut table = Timetable::new("Library Hours", &[]);
	table.days = std::array::from_fn(|_| {
		blocks
			.iter()
			.map(|&(start, end)| Block { start, end })
			.collect()
	});
	table
}

#[test]
fn a_block_keeps_its_length_and_an_early_end_is_the_next_day() {
	let block = Block::new(hm(22, 0), 120);
	assert_eq!(block.end, hm(24, 0));
	assert!(!block.ends_next_day());
	let late = block.ending(hm(2, 0));
	assert_eq!(
		late,
		Block {
			start: hm(22, 0),
			end: hm(26, 0)
		}
	);
	assert!(late.ends_next_day());
	// Moving the start keeps the four hours.
	assert_eq!(
		late.starting(hm(8, 0)),
		Block {
			start: hm(8, 0),
			end: hm(12, 0)
		}
	);
	// An end at the start is a whole day, never nothing.
	assert_eq!(block.ending(hm(22, 0)).length(), DAY);
	assert_eq!(
		next_block(&[]),
		Block {
			start: hm(9, 0),
			end: hm(17, 0)
		}
	);
	assert_eq!(
		next_block(&[Block::new(hm(9, 0), 60)]),
		Block {
			start: hm(11, 0),
			end: hm(12, 0)
		}
	);
}

#[test]
fn each_weekday_has_its_own_blocks_in_local_time() {
	let mut table = Timetable::new("Library Hours", &[]);
	// Monday 8a to 11p, with a lunch break; Saturday 10a to 5p.
	table.days[0] = vec![
		Block {
			start: hm(8, 0),
			end: hm(12, 0),
		},
		Block {
			start: hm(13, 0),
			end: hm(23, 0),
		},
	];
	table.days[5] = vec![Block {
		start: hm(10, 0),
		end: hm(17, 0),
	}];
	let zone = los_angeles();
	// 2026-12-21 is a Monday.
	let monday = table.runs(date("2026-12-21"), 0, &zone);
	assert_eq!(
		monday
			.iter()
			.map(|run| (run.from, run.to))
			.collect::<Vec<_>>(),
		vec![(480, 720), (780, 1380)]
	);
	assert_eq!(monday[0].opens, Some(time(8, 0)));
	assert_eq!(monday[1].closes, Some(time(23, 0)));
	let saturday = table.runs(date("2026-12-19"), 0, &zone);
	assert_eq!(
		saturday
			.iter()
			.map(|run| (run.from, run.to))
			.collect::<Vec<_>>(),
		vec![(600, 1020)]
	);
	assert!(table.runs(date("2026-12-20"), 0, &zone).is_empty());
}

#[test]
fn a_block_past_midnight_shows_on_both_days_without_the_cut_ends_labelled() {
	let table = every_day(&[(hm(22, 0), hm(26, 0))]);
	let zone = los_angeles();
	let runs = table.runs(date("2026-12-19"), 0, &zone);
	// Yesterday's block until 2a, then tonight's from 10p.
	assert_eq!(
		runs.iter()
			.map(|run| (run.from, run.to))
			.collect::<Vec<_>>(),
		vec![(0, 120), (1320, 1440)]
	);
	assert_eq!(runs[0].opens, None);
	assert_eq!(runs[0].closes, Some(time(2, 0)));
	assert_eq!(runs[1].opens, Some(time(22, 0)));
	assert_eq!(runs[1].closes, None);
	// A day that ends at 3a keeps the night whole, from 10p to 2a.
	let late = table.runs(date("2026-12-19"), 3, &zone);
	assert_eq!(
		late.iter()
			.map(|run| (run.from, run.to))
			.collect::<Vec<_>>(),
		vec![(1140, 1380)]
	);
	assert_eq!(late[0].opens, Some(time(22, 0)));
	assert_eq!(late[0].closes, Some(time(2, 0)));
}

#[test]
fn a_timetable_in_another_zone_moves_into_local_time() {
	// DeepSeek's peak hours: 1a to 4a and 6p to 10p, UTC.
	let mut table = every_day(&[(hm(1, 0), hm(4, 0)), (hm(18, 0), hm(22, 0))]);
	table.tz = Some("UTC".into());
	let zone = los_angeles();
	// In December Los Angeles is UTC-8: 10a to 2p, and 5p to 8p from the
	// next UTC day.
	let winter = table.runs(date("2026-12-19"), 0, &zone);
	assert_eq!(
		winter
			.iter()
			.map(|run| (run.from, run.to))
			.collect::<Vec<_>>(),
		vec![(600, 840), (1020, 1200)]
	);
	assert_eq!(winter[1].opens, Some(time(17, 0)));
	// In July it is UTC-7, an hour later.
	let summer = table.runs(date("2026-07-15"), 0, &zone);
	assert_eq!(
		summer
			.iter()
			.map(|run| (run.from, run.to))
			.collect::<Vec<_>>(),
		vec![(660, 900), (1080, 1260)]
	);
}

#[test]
fn local_blocks_keep_their_clock_times_when_the_clocks_change() {
	let table = every_day(&[(hm(8, 0), hm(23, 0))]);
	// Clocks went forward on 2026-03-08 in Los Angeles, and back on 11-01.
	for day in ["2026-03-08", "2026-11-01"] {
		let runs = table.runs(date(day), 0, &los_angeles());
		assert_eq!(
			runs.iter()
				.map(|run| (run.from, run.to))
				.collect::<Vec<_>>(),
			vec![(480, 1380)],
			"{day}"
		);
	}
}

#[test]
fn marks_name_each_end_with_its_time_apart() {
	let table = every_day(&[(hm(9, 0), hm(20, 0))]);
	let runs = table.runs(date("2026-12-19"), 0, &los_angeles());
	let marks = marks(&table.name, &runs, TimeFormat::Compact);
	assert_eq!(marks.len(), 2);
	assert_eq!(marks[0].name, "Library Hours, ");
	assert_eq!(marks[0].time, "9a");
	assert!(marks[0].opens);
	assert_eq!((marks[1].minutes, marks[1].time.as_str()), (1200, "8p"));
}

#[test]
fn switching_and_removing_a_timetable_uses_its_source_id() {
	let mut settings = CalendarSettings::default();
	let table = Timetable::new("Gym", &[]);
	let id = table.id;
	save(&mut settings, table.clone());
	assert!(shown(&settings.timetables[0], &settings));
	crate::calendar::set_source_enabled(&mut settings, &[], &source_id(id), false);
	assert_eq!(shown_in(&settings).count(), 0);
	// A second one gets a colour of its own and a later id.
	let other = Timetable::new("Pool", &settings.timetables);
	assert_ne!(other.color, table.color);
	assert!(other.id > id);
	remove(&mut settings, id);
	assert!(settings.timetables.is_empty());
	assert!(settings.disabled.is_empty());
	assert_eq!(rails_width(0), 0.0);
	assert_eq!(rails_width(2), 2.0 * (RAIL_WIDTH + RAIL_GAP) + RAIL_GAP);
}

#[test]
fn timetables_are_stored_one_setting_row_each_and_read_back() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	let mut table = every_day(&[(hm(8, 0), hm(23, 0))]);
	table.tz = Some("UTC".into());
	table.description = "Opening hours".into();
	crate::settings::update(&path, |config: &mut Config| {
		save(&mut config.calendar, table.clone());
	})
	.unwrap();
	let key = format!("calendar.timetables/{}", table.id);
	let row = crate::settings::shared_value(&path, &key)
		.unwrap()
		.expect("a row for the timetable");
	assert_eq!(row["name"], "Library Hours");
	let loaded: Config = crate::settings::load(&path, |_| {}).unwrap().value;
	assert_eq!(loaded.calendar.timetables, vec![table]);
}

fn window(id: u64, label: &str, start: u16, end: u16, weekdays_only: bool) -> Window {
	Window {
		id,
		label: label.into(),
		description: "https://api-docs.deepseek.com/quick_start/pricing/".into(),
		start_min: start,
		end_min: end,
		weekdays_only,
		color: 0,
	}
}

#[test]
fn world_clock_regions_become_timetables_in_their_city_time() {
	let mut utc = Zone::new("UTC", "UTC");
	utc.windows = vec![
		window(1, "DeepSeek Peak Hours", hm(1, 0), hm(4, 0), false),
		window(2, "DeepSeek Peak Hours", hm(18, 0), hm(22, 0), false),
	];
	let mut tokyo = Zone::new("Tokyo", "Asia/Tokyo");
	tokyo.windows = vec![window(3, "Late office", hm(22, 0), hm(2, 0), true)];
	let tables = from_clock_windows(&[utc.clone(), tokyo]);
	assert_eq!(tables.len(), 2);
	let deepseek = &tables[0];
	assert_eq!(deepseek.name, "DeepSeek Peak Hours");
	assert_eq!(deepseek.tz.as_deref(), Some("UTC"));
	assert!(deepseek.description.contains("deepseek.com"));
	for day in &deepseek.days {
		assert_eq!(
			day,
			&vec![
				Block {
					start: hm(1, 0),
					end: hm(4, 0)
				},
				Block {
					start: hm(18, 0),
					end: hm(22, 0)
				}
			]
		);
	}
	// Over midnight, and only Monday to Friday.
	let office = &tables[1];
	assert_eq!(
		office.days[0],
		vec![Block {
			start: hm(22, 0),
			end: hm(26, 0)
		}]
	);
	assert!(office.days[5].is_empty() && office.days[6].is_empty());
	// The same region always makes the same timetable.
	assert_eq!(from_clock_windows(&[utc])[0].id, deepseek.id);
}

#[test]
fn moving_the_clock_regions_keeps_the_rest_of_the_clock_and_happens_once() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	let mut zone = Zone::new("UTC", "UTC");
	zone.windows = vec![window(1, "DeepSeek Peak Hours", hm(1, 0), hm(4, 0), false)];
	let zone_id = zone.id;
	let library = Library {
		zones: vec![zone],
		pinned: true,
		..Library::default()
	};
	crate::timekeeping::write(&path, &library).unwrap();

	assert!(migrate_clock_windows(&path).unwrap());
	let clock = crate::timekeeping::read(&path).unwrap();
	assert!(clock.pinned);
	assert_eq!(clock.zones.len(), 1);
	assert_eq!(clock.zones[0].id, zone_id);
	assert!(clock.zones[0].windows.is_empty());
	let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
	assert_eq!(config.calendar.timetables.len(), 1);
	assert!(shown(&config.calendar.timetables[0], &config.calendar));

	// Nothing is left to move, and a timetable removed since stays removed.
	crate::settings::update(&path, |config: &mut Config| {
		config.calendar.timetables.clear();
	})
	.unwrap();
	assert!(!migrate_clock_windows(&path).unwrap());
	let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
	assert!(config.calendar.timetables.is_empty());
}

fn hours(calendar: &str, title: &str, day: NaiveDate, start: (u32, u32), end: (u32, u32)) -> Event {
	let id = format!("{title}-{day}");
	Event::new(
		id.clone(),
		calendar,
		title,
		at_clock(day, start.0, start.1),
		at_clock(day, end.0, end.1),
	)
}

/// A few weeks of a library's hours, a set of office hours that ended, and
/// an all-day note.
fn invisible_events(calendar: &str, today: NaiveDate) -> Vec<Event> {
	let mut events = Vec::new();
	// The Monday before `today`, then three weeks.
	let monday = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
	for week in 0..3 {
		for offset in 0..7 {
			let day = monday + Duration::days(week * 7 + offset);
			let (start, end) = match offset {
				0..=3 => ((8, 0), (23, 0)),
				4 => ((8, 0), (17, 0)),
				5 => ((10, 0), (17, 0)),
				_ => ((14, 0), (23, 0)),
			};
			events.push(hours(calendar, "Library Hours", day, start, end));
		}
	}
	// The library used to close at 9p on Fridays.
	events.push(hours(
		calendar,
		"Library Hours",
		monday - Duration::days(3),
		(8, 0),
		(21, 0),
	));
	// Twice on Thursdays, long ago.
	let thursday = monday - Duration::days(4 * 7 - 3);
	events.push(hours(calendar, "Office Hours", thursday, (11, 0), (12, 0)));
	events.push(hours(calendar, "Office Hours", thursday, (17, 0), (19, 0)));
	let mut note = hours(calendar, "Holiday", monday, (0, 0), (0, 0));
	note.all_day = true;
	note.end = note.start + Duration::days(1);
	events.push(note);
	events
}

#[test]
fn a_calendar_becomes_one_timetable_per_title_with_its_weekly_shape() {
	let today = date("2026-12-19");
	let tables = from_events(&invisible_events("invisible", today), today);
	assert_eq!(tables.len(), 2);
	let (library, current) = &tables[0];
	assert!(*current);
	assert_eq!(library.name, "Library Hours");
	assert_eq!(library.tz, None);
	let day = |start: u16, end: u16| vec![Block { start, end }];
	assert_eq!(library.days[0], day(hm(8, 0), hm(23, 0)));
	assert_eq!(library.days[3], day(hm(8, 0), hm(23, 0)));
	// Only what is still to come counts, so Friday is 8a to 5p.
	assert_eq!(library.days[4], day(hm(8, 0), hm(17, 0)));
	assert_eq!(library.days[5], day(hm(10, 0), hm(17, 0)));
	assert_eq!(library.days[6], day(hm(14, 0), hm(23, 0)));
	// Office hours ended, so they keep their last shape, both blocks of it.
	let (office, current) = &tables[1];
	assert!(!*current);
	assert_eq!(
		office.days[3],
		vec![
			Block {
				start: hm(11, 0),
				end: hm(12, 0)
			},
			Block {
				start: hm(17, 0),
				end: hm(19, 0)
			}
		]
	);
	assert!(office.days[0].is_empty());
	assert_ne!(office.color, library.color);
}

/// Stores a calendar list and events as a refresh leaves them.
fn store_calendar(path: &Path, calendars: Vec<Calendar>, events: Vec<Event>, today: NaiveDate) {
	let snapshot = Snapshot {
		revision: 0,
		calendars,
		events,
		day: today,
		fetched_at: at_clock(today, 9, 0),
		notice: None,
	};
	crate::calendar::repository::seed(path, &snapshot, &[today], 0);
}

fn calendar(id: &str, name: &str) -> Calendar {
	Calendar {
		id: id.into(),
		name: name.into(),
		color: Color::from_rgb8(0xDE, 0xD5, 0xCC),
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	}
}

#[test]
fn the_invisible_calendar_is_copied_once_and_stays_hidden_like_the_calendar() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	let today = date("2026-12-19");
	// Before the first refresh there is nothing to copy yet.
	assert!(!import_invisible_calendar(&path, today).unwrap());

	let mut events = invisible_events("invisible@group", today);
	events.push(hours("personal", "Dentist", today, (9, 0), (10, 0)));
	store_calendar(
		&path,
		vec![
			calendar("personal", "Personal"),
			calendar("invisible@group", "Invisible"),
		],
		events,
		today,
	);
	crate::settings::update(&path, |config: &mut Config| {
		config.calendar.disabled.push("invisible@group".into());
	})
	.unwrap();

	assert!(import_invisible_calendar(&path, today).unwrap());
	let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
	let names: Vec<&str> = config
		.calendar
		.timetables
		.iter()
		.map(|table| table.name.as_str())
		.collect();
	assert_eq!(names, ["Library Hours", "Office Hours"]);
	assert!(config.calendar.invisible_imported);
	// The calendar was hidden, so its copies start hidden too.
	assert_eq!(shown_in(&config.calendar).count(), 0);
	// The events themselves stay where they were.
	let left = crate::calendar::repository::all_events(&path).unwrap();
	assert!(
		left.iter()
			.any(|event| event.calendar_id == "invisible@group")
	);

	// Once only: removing one does not bring it back.
	crate::settings::update(&path, |config: &mut Config| {
		config.calendar.timetables.remove(0);
	})
	.unwrap();
	assert!(!import_invisible_calendar(&path, today).unwrap());
	let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
	assert_eq!(config.calendar.timetables.len(), 1);
}

#[test]
fn copies_of_a_shown_calendar_are_shown_while_their_events_continue() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	let today = date("2026-12-19");
	store_calendar(
		&path,
		vec![calendar("invisible@group", "Invisible")],
		invisible_events("invisible@group", today),
		today,
	);
	assert!(import_invisible_calendar(&path, today).unwrap());
	let config: Config = crate::settings::load(&path, |_| {}).unwrap().value;
	let shown: Vec<&str> = shown_in(&config.calendar)
		.map(|table| table.name.as_str())
		.collect();
	// The office hours ended, so only the library shows.
	assert_eq!(shown, ["Library Hours"]);
}

#[test]
fn timetables_are_listed_and_railed_by_name() {
	let mut settings = CalendarSettings::default();
	for name in ["game room", "DeepSeek", "Library"] {
		let table = Timetable::new(name, &settings.timetables);
		save(&mut settings, table);
	}
	let names = |tables: Vec<&Timetable>| tables.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
	assert_eq!(
		names(ordered(&settings)),
		["DeepSeek", "game room", "Library"]
	);
	let deep = settings.timetables[1].id;
	crate::calendar::set_source_enabled(&mut settings, &[], &source_id(deep), false);
	assert_eq!(
		names(shown_in(&settings).collect()),
		["game room", "Library"]
	);
}

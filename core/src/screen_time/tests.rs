use std::collections::BTreeMap;

use chrono::NaiveDate;
use jiff::tz::TimeZone;

use super::plan::{self, Blocked, Used};
use super::report::{AppDay, Day, FocusDay, GroupDay, Report, Videos, package_label};
use super::*;
use crate::config::Config;
use crate::settings;
use crate::timetables::{Block, Timetable};

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
	NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

/// Milliseconds since the epoch at a UTC wall time.
fn utc_ms(text: &str) -> i64 {
	text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn social() -> Group {
	Group {
		id: 7,
		name: "Social".into(),
		enabled: true,
		apps: vec![
			"com.instagram.android".into(),
			"com.reddit.frontpage".into(),
		],
		sites: vec!["reddit.com".into(), "youtube.com/shorts".into()],
		warnings: vec![5],
		extensions: 1,
		..Group::default()
	}
}

fn work_hours() -> Timetable {
	let mut table = Timetable::new("Work", &[]);
	table.id = 42;
	table.tz = Some("UTC".into());
	for day in &mut table.days[..5] {
		day.push(Block::new(9 * 60, 8 * 60));
	}
	table
}

// ------------------------------------------------------------------ sites

#[test]
fn sites_are_kept_without_scheme_www_port_query_or_trailing_slash() {
	assert_eq!(
		sites::normalize("https://www.Reddit.com/").as_deref(),
		Some("reddit.com")
	);
	assert_eq!(
		sites::normalize("http://m.youtube.com:443/shorts/?feature=x").as_deref(),
		Some("m.youtube.com/shorts")
	);
	assert_eq!(
		sites::normalize("  news.ycombinator.com  ").as_deref(),
		Some("news.ycombinator.com")
	);
	assert_eq!(
		sites::normalize("localhost:8080/admin").as_deref(),
		Some("localhost/admin")
	);
	for nonsense in ["", "reddit", "search for cats", "https://", ".com", "a..b"] {
		assert_eq!(sites::normalize(nonsense), None, "{nonsense:?}");
	}
}

#[test]
fn a_site_covers_its_subdomains_and_the_paths_beneath_it() {
	assert!(sites::matches("reddit.com", "reddit.com", ""));
	assert!(sites::matches("reddit.com", "old.reddit.com", "r/rust"));
	assert!(!sites::matches("reddit.com", "notreddit.com", ""));
	assert!(!sites::matches("old.reddit.com", "reddit.com", ""));
	assert!(sites::matches(
		"youtube.com/shorts",
		"m.youtube.com",
		"shorts/abc"
	));
	assert!(sites::matches(
		"youtube.com/shorts",
		"youtube.com",
		"shorts"
	));
	assert!(!sites::matches(
		"youtube.com/shorts",
		"youtube.com",
		"shortsabc"
	));
	assert!(!sites::matches(
		"youtube.com/shorts",
		"youtube.com",
		"watch"
	));
	let (host, path) = sites::split("www.youtube.com/shorts/xyz?x=1").unwrap();
	assert!(social().has_site(&host, &path));
}

#[test]
fn usage_lists_count_subdomains_under_their_domain() {
	assert_eq!(sites::domain("old.reddit.com"), "reddit.com");
	assert_eq!(sites::domain("reddit.com"), "reddit.com");
	assert_eq!(sites::domain("news.bbc.co.uk"), "bbc.co.uk");
	assert_eq!(sites::domain("localhost"), "localhost");
}

// ----------------------------------------------------------------- groups

#[test]
fn a_new_group_takes_an_unused_color_and_a_later_id() {
	let mut settings = Settings::default();
	let first = settings.add_group("Social", 1_000);
	let second = settings.add_group("Games", 1_000);
	assert!(second > first);
	assert_ne!(
		settings.group(first).unwrap().color,
		settings.group(second).unwrap().color
	);
	let group = settings.group(first).unwrap();
	assert!(group.enabled);
	assert_eq!(group.warnings, vec![5]);
	assert_eq!(group.extensions, 1);
	assert_eq!(group.created_ms, 1_000);
}

#[test]
fn limits_follow_the_weekday() {
	let mut group = social();
	assert!(!group.has_limit());
	assert_eq!(group.same_limit(), Some(None));
	group.limits = [Some(30); 7];
	group.limits[5] = Some(90);
	// 2026-12-19 is a Saturday.
	assert_eq!(group.limit_on(date(2026, 12, 19)), Some(90));
	assert_eq!(group.limit_on(date(2026, 12, 21)), Some(30));
	assert_eq!(group.same_limit(), None);
	assert_eq!(group.summary(date(2026, 12, 21), |_| None), "30m today");
	group.limits = [Some(90); 7];
	group.open_limit = Some(10);
	group.schedule = Schedule {
		mode: ScheduleMode::During,
		timetables: vec![42],
	};
	assert_eq!(
		group.summary(date(2026, 12, 21), |id| (id == 42)
			.then(|| "Work".to_owned())),
		"1h 30m a day · 10 opens · Blocked during Work"
	);
}

#[test]
fn removed_apps_do_not_rejoin_but_can_be_added_back() {
	let mut settings = Settings::default();
	let mut group = social();
	group.new_apps.categories.push(AppCategory::Social);
	settings.groups.push(group);
	settings
		.group_mut(7)
		.unwrap()
		.remove_app("com.reddit.frontpage");
	let caught = BTreeMap::from([(
		"7".to_owned(),
		vec![
			"com.reddit.frontpage".to_owned(),
			"com.bereal.ft".to_owned(),
		],
	)]);
	assert!(settings.absorb_caught(&caught));
	let group = settings.group(7).unwrap();
	assert!(group.apps.contains(&"com.bereal.ft".to_owned()));
	assert!(!group.apps.contains(&"com.reddit.frontpage".to_owned()));
	assert!(
		!settings.absorb_caught(&caught),
		"nothing new the second time"
	);
	settings
		.group_mut(7)
		.unwrap()
		.add_app("com.reddit.frontpage");
	assert!(settings.group(7).unwrap().excluded.is_empty());
}

#[test]
fn a_group_without_new_apps_ignores_what_was_caught() {
	let mut settings = Settings::default();
	settings.groups.push(social());
	let caught = BTreeMap::from([("7".to_owned(), vec!["com.bereal.ft".to_owned()])]);
	assert!(!settings.absorb_caught(&caught));
	assert_eq!(NewApps::default().label(), "Off");
	assert_eq!(
		NewApps {
			any: false,
			categories: vec![AppCategory::Game, AppCategory::Social]
		}
		.label(),
		"New games, social apps"
	);
}

#[test]
fn removing_a_group_or_timetable_takes_it_out_of_every_rule() {
	let mut settings = Settings::default();
	settings.groups.push(social());
	settings.groups[0].schedule.timetables.push(42);
	settings.mindful.targets.groups.push(7);
	settings.grayscale.targets.groups.push(7);
	settings.focus.groups.push(7);
	settings.dnd.timetables.push(42);
	settings.notifications.timetables.push(42);
	settings.forget_timetable(42);
	assert!(settings.groups[0].schedule.timetables.is_empty());
	assert!(settings.dnd.timetables.is_empty());
	assert!(settings.notifications.timetables.is_empty());
	settings.remove_group(7);
	assert!(settings.groups.is_empty());
	assert!(settings.mindful.targets.groups.is_empty());
	assert!(settings.grayscale.targets.groups.is_empty());
	assert!(settings.focus.groups.is_empty());
}

#[test]
fn targets_cover_their_apps_and_their_groups_apps() {
	let mut settings = Settings::default();
	settings.groups.push(social());
	let targets = Targets {
		all: false,
		groups: vec![7],
		apps: vec!["com.king.candycrushsaga".into()],
	};
	assert!(targets.covers("com.instagram.android", &settings));
	assert!(targets.covers("com.king.candycrushsaga", &settings));
	assert!(!targets.covers("com.whatsapp", &settings));
	assert_eq!(
		targets.summary(&settings, package_label),
		"Social, Candycrushsaga"
	);
	assert_eq!(
		Targets::default().summary(&settings, package_label),
		"No apps chosen"
	);
}

#[test]
fn deliveries_come_in_order_and_wrap_to_tomorrow() {
	let mut schedule = NotificationSchedule {
		deliveries: vec![18 * 60, 8 * 60, 18 * 60, 1_500],
		..NotificationSchedule::default()
	};
	schedule.tidy();
	assert_eq!(schedule.deliveries, vec![60, 8 * 60, 18 * 60]);
	assert_eq!(schedule.next_delivery(9 * 60), Some((18 * 60, false)));
	assert_eq!(schedule.next_delivery(18 * 60), Some((60, true)));
	assert_eq!(
		NotificationSchedule {
			deliveries: vec![],
			..schedule
		}
		.next_delivery(0),
		None
	);
}

#[test]
fn durations_read_as_hours_and_minutes() {
	assert_eq!(duration_label(0), "0m");
	assert_eq!(duration_label(20_000), "<1m");
	assert_eq!(duration_label(45 * 60_000), "45m");
	assert_eq!(duration_label(134 * 60_000), "2h 14m");
	assert_eq!(duration_label(120 * 60_000), "2h");
	assert_eq!(duration_label(90 * 13 * 3_600_000), "1170h");
	assert_eq!(seconds_label(12_400), "12s");
	assert_eq!(seconds_label(65_000), "1:05");
}

#[test]
fn short_video_apps_are_found_by_package() {
	assert_eq!(
		ShortVideoApp::of_package("com.google.android.youtube"),
		Some(ShortVideoApp::YouTube)
	);
	assert_eq!(ShortVideoApp::of_package("com.whatsapp"), None);
	assert!(ShortVideoApp::TikTok.is_whole_app());
	assert!(!ShortVideoApp::Instagram.is_whole_app());
}

// ------------------------------------------------------------------- plan

#[test]
fn the_plan_hands_over_only_the_timetables_the_rules_use() {
	let mut settings = Settings::default();
	let mut group = social();
	group.schedule = Schedule {
		mode: ScheduleMode::During,
		timetables: vec![42],
	};
	settings.groups.push(group);
	let mut other = Timetable::new("Library", &[]);
	other.id = 43;
	let plan = plan::build(&settings, &[work_hours(), other], true);
	assert_eq!(plan.timetables.len(), 1);
	assert_eq!(plan.timetables[0].days[0], vec![[540, 1_020]]);
	// A schedule switched off does not need its timetables.
	settings.groups[0].schedule.mode = ScheduleMode::Off;
	assert!(plan::referenced(&settings).is_empty());
	settings.dnd.timetables.push(43);
	assert_eq!(plan::referenced(&settings), vec![43]);
}

/// `screentime/Plan.kt` reads these names; renaming one breaks the phone.
#[test]
fn the_plan_has_the_shape_the_service_reads() {
	let mut settings = Settings::default();
	let mut group = social();
	group.limits[0] = Some(30);
	group.paused_until = Some(5);
	group.new_apps.categories.push(AppCategory::Game);
	settings.groups.push(group);
	settings.notifications.deliveries = vec![480];
	let json = serde_json::to_value(plan::build(&settings, &[work_hours()], false)).unwrap();
	assert_eq!(json["version"], 1);
	assert_eq!(json["twenty_four_hour"], false);
	let group = &json["settings"]["groups"][0];
	for key in [
		"id",
		"name",
		"enabled",
		"apps",
		"sites",
		"new_apps",
		"excluded",
		"created_ms",
		"limits",
		"open_limit",
		"warnings",
		"blocked",
		"paused_until",
		"schedule",
		"extensions",
	] {
		assert!(group.get(key).is_some(), "group.{key}: {group}");
	}
	assert_eq!(group["limits"][0], 30);
	assert!(group["limits"][1].is_null());
	assert_eq!(group["new_apps"]["categories"][0], "game");
	assert_eq!(group["schedule"]["mode"], "off");
	let settings = &json["settings"];
	for (section, keys) in [
		(
			"focus",
			&["minutes", "allowlist", "groups", "allowed", "dnd"][..],
		),
		(
			"mindful",
			&[
				"enabled", "targets", "session", "today", "videos", "messages", "position",
			],
		),
		(
			"short_videos",
			&["enabled", "overlay", "apps", "block", "daily_limit"],
		),
		("grayscale", &["enabled", "targets"]),
		("dnd", &["enabled", "timetables", "focus", "mode"]),
		(
			"nudges",
			&[
				"enabled",
				"targets",
				"session_minutes",
				"opens",
				"opens_window",
				"videos",
			],
		),
		(
			"breaks",
			&[
				"enabled",
				"targets",
				"after_minutes",
				"break_seconds",
				"skippable",
			],
		),
		(
			"urges",
			&[
				"surfing",
				"seconds",
				"pause_before_open",
				"pause_seconds",
				"pause_targets",
				"grace_minutes",
			],
		),
		(
			"notifications",
			&["enabled", "deliveries", "hold_all", "apps", "timetables"],
		),
	] {
		for key in keys {
			assert!(settings[section].get(*key).is_some(), "{section}.{key}");
		}
	}
	assert!(settings.get("pause_apps").is_some());
	assert_eq!(settings["mindful"]["targets"]["all"], false);
	assert_eq!(settings["short_videos"]["apps"][1], "youtube");
	assert_eq!(settings["short_videos"]["apps"][2], "tiktok");
	assert_eq!(settings["dnd"]["mode"], "priority");
	assert_eq!(settings["mindful"]["position"], "top");
}

#[test]
fn a_timetable_is_open_in_its_own_zone_and_past_midnight() {
	let utc = TimeZone::UTC;
	let work = work_hours();
	// Monday 2026-12-21.
	let at = |text: &str| text.parse::<jiff::Timestamp>().unwrap();
	assert!(plan::is_open(&work, at("2026-12-21T09:00:00Z"), &utc));
	assert!(!plan::is_open(&work, at("2026-12-21T17:00:00Z"), &utc));
	assert!(
		!plan::is_open(&work, at("2026-12-20T10:00:00Z"), &utc),
		"Sunday"
	);
	// The zone of the timetable wins over the device's.
	let berlin = TimeZone::get("Europe/Berlin").unwrap();
	assert!(plan::is_open(&work, at("2026-12-21T16:30:00Z"), &berlin));
	let mut night = Timetable::new("Night", &[]);
	night.days[6].push(Block::new(22 * 60, 9 * 60));
	assert!(
		plan::is_open(&night, at("2026-12-20T23:00:00Z"), &utc),
		"Sunday night"
	);
	assert!(
		plan::is_open(&night, at("2026-12-21T06:59:00Z"), &utc),
		"into Monday"
	);
	assert!(!plan::is_open(&night, at("2026-12-21T07:00:00Z"), &utc));
	assert!(
		!plan::is_open(&night, at("2026-12-21T23:00:00Z"), &utc),
		"only Sundays"
	);
}

#[test]
fn a_group_is_blocked_for_the_strongest_reason_it_has() {
	let utc = TimeZone::UTC;
	let monday = date(2026, 12, 21);
	let morning = utc_ms("2026-12-21T10:00:00Z");
	let evening = utc_ms("2026-12-21T19:00:00Z");
	let tables = [work_hours()];
	let used = |minutes: u64| Used {
		ms: minutes * 60_000,
		..Used::default()
	};
	let check =
		|group: &Group, used: Used, now| plan::blocked(group, &tables, monday, used, now, &utc);

	let mut group = social();
	assert_eq!(check(&group, used(500), morning), None);
	group.limits = [Some(30); 7];
	assert_eq!(check(&group, used(29), morning), None);
	assert_eq!(check(&group, used(30), morning), Some(Blocked::Limit));
	let extended = Used {
		extensions: 1,
		..used(30)
	};
	assert_eq!(check(&group, extended, morning), None, "five more minutes");
	assert_eq!(
		check(
			&group,
			Used {
				extensions: 1,
				..used(35)
			},
			morning
		),
		Some(Blocked::Limit)
	);

	group.open_limit = Some(3);
	let opened = Used {
		opens: 3,
		..used(0)
	};
	assert_eq!(check(&group, opened, morning), Some(Blocked::Opens));

	group.schedule = Schedule {
		mode: ScheduleMode::During,
		timetables: vec![42],
	};
	assert_eq!(
		check(&group, used(0), morning),
		Some(Blocked::Schedule("Work".into()))
	);
	assert_eq!(check(&group, used(0), evening), None);
	group.schedule.mode = ScheduleMode::Outside;
	assert_eq!(check(&group, used(0), morning), None);
	assert_eq!(
		check(&group, used(0), evening),
		Some(Blocked::Schedule(String::new()))
	);

	group.paused_until = Some(evening + 1);
	assert_eq!(
		check(&group, used(0), evening),
		Some(Blocked::Paused(evening + 1))
	);
	group.blocked = true;
	assert_eq!(check(&group, used(0), evening), Some(Blocked::Always));
	group.enabled = false;
	assert_eq!(check(&group, used(999), evening), None);
}

// ----------------------------------------------------------------- report

fn day(on: NaiveDate) -> Day {
	Day {
		date: on,
		..Day::default()
	}
}

/// What `screentime/Report.kt` writes.
#[test]
fn the_services_report_reads_back() {
	let json = serde_json::json!({
		"generated": 1_766_300_000_000_i64,
		"device": {
			"sdk": 34, "usage_access": true, "accessibility": true, "notification_listener": false,
			"dnd_access": true, "secure_settings": false, "shizuku": "denied",
			"notifications": true, "exact_alarms": true
		},
		"apps": [{
			"package": "com.instagram.android", "label": "Instagram", "category": "social",
			"system": false, "browser": false, "installed": 1, "icon": "icons/com.instagram.android.png"
		}],
		"days": [{
			"date": "2026-12-21",
			"apps": {"com.instagram.android": {"ms": 600000, "opens": 4, "hours": [0, 600000]}},
			"hours": [0, 600000],
			"unlocks": 12,
			"sites": {"old.reddit.com": 120000},
			"videos": {"com.instagram.android": {"count": 20, "ms": 240000}},
			"groups": {"7": {"ms": 700000, "opens": 5, "extensions": 1}},
			"blocked": {"com.instagram.android": 2},
			"focus": {"sessions": 2, "completed": 1, "ms": 1500000, "blocked": 3},
			"nudges": 1, "breaks": 1, "urges": 2, "held": 9,
			"future_field": "ignored"
		}],
		"focus": {"started": 1, "until": 2},
		"break_until": null,
		"held": [{"package": "com.whatsapp", "title": "Mum", "at": 1, "release": 2}],
		"caught": {"7": ["com.bereal.ft"]},
		"suspended": ["com.instagram.android"]
	});
	let report: Report = serde_json::from_value(json).unwrap();
	assert_eq!(report.device.shizuku, report::Shizuku::Denied);
	let today = report.day(date(2026, 12, 21)).unwrap();
	assert_eq!(today.screen_ms(), 600_000);
	assert_eq!(today.videos_total().attention_ms(), Some(12_000));
	assert_eq!(today.videos_of(ShortVideoApp::Instagram).count, 20);
	assert_eq!(today.top_sites(), vec![("reddit.com".to_owned(), 120_000)]);
	assert_eq!(today.hourly()[1], 600_000);
	assert_eq!(today.blocked_total(), 2);
	assert_eq!(report.label("com.instagram.android"), "Instagram");
	assert_eq!(report.label("com.zhiliaoapp.musically"), "Musically");
	// The service's count of the group wins over adding up its members.
	assert_eq!(
		today.group_used(&social()),
		Used {
			ms: 700_000,
			opens: 5,
			extensions: 1
		}
	);
	assert_eq!(report.focus.unwrap().until, 2);
	assert_eq!(report.held[0].title, "Mum");
}

#[test]
fn without_the_services_count_a_group_adds_up_its_apps_and_sites() {
	let mut today = day(date(2026, 12, 21));
	today.apps.insert(
		"com.instagram.android".into(),
		AppDay {
			ms: 60_000,
			opens: 2,
			hours: vec![],
		},
	);
	today.apps.insert(
		"com.whatsapp".into(),
		AppDay {
			ms: 99_000,
			opens: 9,
			hours: vec![],
		},
	);
	today.sites.insert("old.reddit.com".into(), 30_000);
	today.sites.insert("news.ycombinator.com".into(), 50_000);
	assert_eq!(
		today.group_used(&social()),
		Used {
			ms: 90_000,
			opens: 2,
			extensions: 0
		}
	);
	today.groups.insert("8".into(), GroupDay::default());
	assert_eq!(
		today.group_used(&social()).ms,
		90_000,
		"another group's count"
	);
}

#[test]
fn streaks_and_averages_skip_days_without_data() {
	let today = date(2026, 12, 21);
	let mut report = Report {
		generated: 1,
		..Report::default()
	};
	for (back, completed, minutes) in [(3, 1, 60), (2, 1, 0), (1, 1, 120), (0, 0, 30)] {
		let mut entry = day(today - chrono::Duration::days(back));
		entry.focus = FocusDay {
			completed,
			..FocusDay::default()
		};
		if minutes > 0 {
			entry.apps.insert(
				"a".into(),
				AppDay {
					ms: minutes * 60_000,
					..AppDay::default()
				},
			);
		}
		report.days.push(entry);
	}
	assert_eq!(report.focus_streak(today), 3, "today has none yet");
	report.days.last_mut().unwrap().focus.completed = 1;
	assert_eq!(report.focus_streak(today), 4);
	assert_eq!(report.average_before(today, 7), Some(90 * 60_000));
	assert_eq!(Report::default().average_before(today, 7), None);
	let span = report.span(today, 7);
	assert_eq!(span.len(), 7);
	assert_eq!(span[6].0, today);
	assert!(span[0].1.is_none());
	assert_eq!(Videos::default().attention_ms(), None);
}

#[test]
fn package_names_make_readable_fallback_labels() {
	assert_eq!(package_label("com.instagram.android"), "Instagram");
	assert_eq!(package_label("com.reddit.frontpage"), "Frontpage");
	assert_eq!(package_label("org.mozilla.firefox"), "Firefox");
}

// --------------------------------------------------------------- settings

#[test]
fn groups_are_kept_one_row_each_and_merge_between_devices() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("settings.sqlite3");
	let mut phone = Config::default();
	phone.screen_time.groups.push(social());
	phone.screen_time.focus.minutes = 45;
	settings::save(&path, &Config::default(), &phone).unwrap();
	let baseline = phone.clone();
	// Another device adds a group meanwhile …
	settings::update(&path, |other: &mut Config| {
		other.screen_time.add_group("Games", 2_000);
	})
	.unwrap();
	// … while this one changes its own.
	phone.screen_time.groups[0].limits = [Some(45); 7];
	settings::save(&path, &baseline, &phone).unwrap();
	let read = settings::load::<Config>(&path, |_| {}).unwrap().value;
	assert_eq!(read.screen_time.groups.len(), 2);
	assert_eq!(read.screen_time.group(7).unwrap().limits[3], Some(45));
	assert_eq!(read.screen_time.focus.minutes, 45);
	let db = rusqlite::Connection::open(&path).unwrap();
	let rows: i64 = db
		.query_row(
			"SELECT count(*) FROM settings WHERE key LIKE 'screen_time.groups/%'",
			[],
			|row| row.get(0),
		)
		.unwrap();
	assert_eq!(rows, 2, "one synced row per group");
	let device: i64 = db
		.query_row(
			"SELECT count(*) FROM device_settings WHERE key LIKE 'screen_time%'",
			[],
			|row| row.get(0),
		)
		.unwrap();
	assert_eq!(device, 0, "the rules are shared");
}

#[test]
fn settings_saved_before_a_field_existed_read_with_its_default() {
	let group: Group = serde_json::from_value(serde_json::json!({"id": 3, "name": "Old"})).unwrap();
	assert!(group.enabled);
	assert_eq!(group.warnings, vec![5]);
	assert_eq!(group.extensions, 1);
	let settings: Settings =
		serde_json::from_value(serde_json::json!({"focus": {"minutes": 50}})).unwrap();
	assert_eq!(settings.focus.minutes, 50);
	assert!(!settings.focus.dnd);
	assert!(settings.short_videos.enabled);
	assert_eq!(settings.short_videos.apps.len(), ShortVideoApp::ALL.len());
}

#[test]
fn time_in_browsers_without_a_website_is_known_where_websites_are_counted() {
	let report: Report = serde_json::from_value(serde_json::json!({
		"apps": [
			{"package": "com.brave.browser", "browser": true},
			{"package": "com.instagram.android"}
		]
	}))
	.unwrap();
	let mut day: report::Day = serde_json::from_value(serde_json::json!({
		"apps": {"com.brave.browser": {"ms": 600000}, "com.instagram.android": {"ms": 900000}},
		"sites": {"old.reddit.com": 120000, "example.com": 60000},
		"counted": true
	}))
	.unwrap();
	assert_eq!(report.without_site_ms(&day), 420_000);
	// The two are measured apart, so websites can come out a little ahead.
	day.sites.insert("example.org".into(), 500_000);
	assert_eq!(report.without_site_ms(&day), 0);
	day.sites.clear();
	day.counted = false;
	assert_eq!(report.without_site_ms(&day), 0);
}

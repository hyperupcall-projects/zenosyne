//! Screen time's page, rendered with a made-up phone report. Nothing here
//! opens the settings database: the page's parts read the rules from the
//! signal they are given, and saving is only reached by a tap.

use chrono::Duration;
use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::screen_time::report::{
	AppDay, AppInfo, Day, Device, FocusDay, GroupDay, Report, Shizuku, Videos,
};
use zenosyne_core::screen_time::{Group, Schedule, ScheduleMode};
use zenosyne_core::timetables::{Block, Timetable};

use super::*;

const MINUTE: u64 = 60_000;

fn config() -> Config {
	let mut config = Config::default();
	let mut work = Timetable::new("Work", &[]);
	work.id = 42;
	for day in &mut work.days {
		day.push(Block::new(0, 24 * 60));
	}
	config.calendar.timetables.push(work);
	config.screen_time.groups.push(Group {
		id: 7,
		name: "Social".into(),
		apps: vec!["com.instagram.android".into()],
		sites: vec!["reddit.com".into()],
		limits: [Some(60); 7],
		..Group::default()
	});
	config.screen_time.groups.push(Group {
		id: 8,
		name: "Games".into(),
		color: 1,
		apps: vec!["com.game".into()],
		schedule: Schedule {
			mode: ScheduleMode::During,
			timetables: vec![42],
		},
		..Group::default()
	});
	config
}

fn report() -> Report {
	let today = zenosyne_core::clock::now().date_naive();
	let mut days = Vec::new();
	for back in (0..7).rev() {
		let mut day = Day {
			date: today - Duration::days(back),
			unlocks: 30 + back as u32,
			..Day::default()
		};
		day.apps.insert(
			"com.instagram.android".into(),
			AppDay {
				ms: (40 + back as u64) * MINUTE,
				opens: 12,
				hours: vec![0; 24],
			},
		);
		day.apps.insert(
			"com.whatsapp".into(),
			AppDay {
				ms: 20 * MINUTE,
				opens: 30,
				hours: vec![],
			},
		);
		day.hours = vec![0; 24];
		day.hours[9] = 60 * MINUTE;
		day.sites.insert("old.reddit.com".into(), 15 * MINUTE);
		day.videos.insert(
			"com.instagram.android".into(),
			Videos {
				count: 40,
				ms: 400_000,
			},
		);
		day.groups.insert(
			"7".into(),
			GroupDay {
				ms: 70 * MINUTE,
				opens: 9,
				extensions: 0,
			},
		);
		day.blocked.insert("com.game".into(), 3);
		day.focus = FocusDay {
			sessions: 1,
			completed: 1,
			ms: 25 * MINUTE,
			blocked: 2,
		};
		days.push(day);
	}
	Report {
		generated: 1,
		device: Device {
			sdk: 34,
			accessibility: true,
			usage_access: true,
			notifications: true,
			exact_alarms: true,
			..Device::default()
		},
		apps: vec![
			AppInfo {
				package: "com.instagram.android".into(),
				label: "Instagram".into(),
				category: Some("social".into()),
				..AppInfo::default()
			},
			AppInfo {
				package: "com.whatsapp".into(),
				label: "WhatsApp".into(),
				..AppInfo::default()
			},
		],
		days,
		..Report::default()
	}
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
	Home,
	App,
	Limits,
	Focus,
	Settings,
}

#[component]
fn Harness(part: Part, ago: Option<i64>) -> Element {
	let config = use_signal(config);
	let report = use_signal(|| Some(report()));
	let app = use_signal(|| (part == Part::App).then(|| "com.instagram.android".to_owned()));
	let tab = use_signal(|| match part {
		Part::Home | Part::App => Tab::Home,
		Part::Limits => Tab::Limits,
		Part::Focus => Tab::Focus,
		Part::Settings => Tab::Settings,
	});
	let state = use_screen_time(config, report, tab, app);
	use_hook(|| {
		let mut past = state.past;
		if let Some(ago) = ago {
			state.pick(state.today() - Duration::days(ago));
			// As if it had been read from the database.
			past.set(Some(Past {
				date: state.shown_day(),
				days: older(state.shown_day()),
			}));
		}
	});
	rsx! { Shell {} }
}

/// The day itself and the one before it, with less of everything than now.
fn older(date: NaiveDate) -> Vec<Day> {
	[1, 0]
		.map(|back| {
			let mut day = Day {
				date: date - Duration::days(back),
				unlocks: 11,
				..Day::default()
			};
			day.apps.insert(
				"com.whatsapp".into(),
				AppDay {
					ms: 25 * MINUTE,
					opens: 4,
					hours: vec![],
				},
			);
			day
		})
		.into()
}

fn render(part: Part) -> String {
	render_on(part, None)
}

/// A part as it is on the day that many days `ago`.
fn render_on(part: Part, ago: Option<i64>) -> String {
	let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { part, ago });
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	// Text meant to be formatted, left as written.
	assert!(
		!html.contains("{label}") && !html.contains("{name}"),
		"{html}"
	);
	// `ZENOSYNE_SCREEN_TIME_PREVIEW=<dir>` saves each part as a page to look at.
	if let Ok(directory) = std::env::var("ZENOSYNE_SCREEN_TIME_PREVIEW") {
		let name = match part {
			Part::Home => "home",
			Part::App => "app",
			Part::Limits => "limits",
			Part::Focus => "focus",
			Part::Settings => "settings",
		};
		let name = ago.map_or(name.to_owned(), |ago| format!("{name}-{ago}"));
		for theme in ["light", "dark"] {
			std::fs::write(
				std::path::Path::new(&directory).join(format!("{name}-{theme}.html")),
				format!(
					"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\">{html}</div></body></html>",
					crate::style::preview_css()
				),
			)
			.unwrap();
		}
	}
	html
}

#[test]
fn today_leads_with_the_days_total_and_breaks_it_down() {
	let html = render(Part::Home);
	// Instagram's 40 minutes and WhatsApp's 20.
	assert!(html.contains(">1h<"), "{html}");
	for label in [
		"Unlocks",
		"Opens",
		"Short videos",
		"Blocked",
		"By hour",
		"Apps",
		"Websites",
		"Groups",
	] {
		assert!(html.contains(label), "{label}: {html}");
	}
	// Apps come largest first.
	let instagram = html.find(">Instagram<").expect("Instagram");
	let whatsapp = html.find(">WhatsApp<").expect("WhatsApp");
	assert!(instagram < whatsapp);
	// Websites are counted under their domain.
	assert!(html.contains(">reddit.com<"), "{html}");
	// A group against its limit, over it, and the reason it is blocked.
	assert!(html.contains("1h 10m of 1h"), "{html}");
	assert!(html.contains("screen-meter over"), "{html}");
	assert!(html.contains("Daily limit reached"), "{html}");
	assert!(html.contains("Blocked · Work"), "{html}");
	// Short videos with their attention span: 400 s over 40 videos.
	assert!(html.contains("Instagram Reels"), "{html}");
	assert!(html.contains("10s each"), "{html}");
	// The week's chart picks today, with the average as a dashed line.
	assert!(html.contains("screen-chart-bar picked"), "{html}");
	assert!(html.contains("screen-chart-reference"), "{html}");
	assert!(html.contains("Show as a table"), "{html}");
}

#[test]
fn home_shows_the_day_that_is_picked() {
	let today = zenosyne_core::clock::now().date_naive();
	let named = |ago: i64| home::day_name(today - Duration::days(ago));
	let picked = |html: &str, ago: i64| {
		let label = (today - Duration::days(ago)).format("%A, %B %-d");
		html.contains(&format!(r#"aria-pressed="true" aria-label="{label}""#))
	};
	// Three days ago Instagram took 43 minutes.
	let html = render_on(Part::Home, Some(3));
	assert!(picked(&html, 3) && html.contains(&named(3)), "{html}");
	assert!(html.contains(">1h 3m<") && html.contains(">33<"), "{html}");
	assert!(!html.contains("Blocked · Work"), "only true now: {html}");
	// Older days than the report has come from the database.
	let html = render_on(Part::Home, Some(100));
	assert!(picked(&html, 100) && html.contains(&named(100)), "{html}");
	assert!(html.contains(">25m<") && html.contains(">11<"), "{html}");
	assert!(html.contains("screen-chart-bar picked"), "{html}");
	// Before the phone measured anything, nothing is not the same as none.
	let html = render_on(Part::Home, Some(20));
	assert!(html.contains("Nothing was measured on"), "{html}");
	assert!(!html.contains("Unlocks"), "{html}");
	// An app's page is about the same day, without the picker.
	let html = render_on(Part::App, Some(3));
	assert!(html.contains(">43m<") && html.contains(&named(3)), "{html}");
	assert!(!html.contains("day-picker"), "{html}");
}

#[test]
fn home_opens_on_today_whatever_was_picked() {
	#[component]
	fn Root() -> Element {
		let config = use_signal(config);
		let report = use_signal(|| Some(report()));
		let state = use_screen_time(
			config,
			report,
			use_signal(|| Tab::Home),
			use_signal(|| None),
		);
		use_hook(|| {
			let yesterday = state.today() - Duration::days(1);
			state.pick(yesterday);
			state.go(Tab::Limits);
			assert_eq!(state.shown_day(), yesterday);
			state.go(Tab::Home);
			assert_eq!(state.shown_day(), state.today());
			state.pick(state.today());
			assert_eq!(*state.day.peek(), None, "so that it goes on to tomorrow");
		});
		rsx! {}
	}
	VirtualDom::new(Root).rebuild_in_place();
}

#[test]
fn the_days_a_chart_needs_are_read_once_they_leave_the_report() {
	let today = NaiveDate::from_ymd_opt(2030, 6, 30).unwrap();
	let ago = |days: i64| today - Duration::days(days);
	assert_eq!(missing(today, today), None);
	assert_eq!(missing(ago(22), today), None);
	// The week before it goes back further than the report.
	assert_eq!(missing(ago(23), today), Some((ago(30), ago(30))));
	assert_eq!(missing(ago(29), today), Some((ago(36), ago(30))));
	// The thirty days that it is among.
	assert_eq!(missing(ago(100), today), Some((ago(119), ago(90))));
}

#[test]
fn an_apps_page_offers_its_limit_blocking_and_nudges() {
	let html = render(Part::App);
	for label in [
		"Instagram",
		"Daily limit",
		"Always block",
		"Pause 15 min",
		"Pause until tomorrow",
		"Grayscale",
		"Mindful messages",
		"Pause before opening",
		"In groups",
	] {
		assert!(html.contains(label), "{label}: {html}");
	}
	// It belongs to Social already.
	assert!(html.contains(r#"aria-pressed="true""#), "{html}");
	assert!(html.contains("Shows Instagram in gray"), "{html}");
}

#[test]
fn limits_list_the_groups_with_their_rules() {
	let html = render(Part::Limits);
	assert!(
		html.contains(">Social<") && html.contains(">Games<"),
		"{html}"
	);
	assert!(html.contains("1h a day"), "{html}");
	assert!(html.contains("Blocked during Work"), "{html}");
	assert!(html.contains("Pause blocked apps"), "{html}");
	assert!(html.contains("New group"), "{html}");
}

#[test]
fn focus_shows_its_stats_and_session_lengths() {
	let html = render(Part::Focus);
	for label in [
		"Focus stats",
		"Streak",
		"7 days",
		"Distractions blocked",
		"Allow only some apps",
		"Silence the phone",
		"Urge surfing",
		"Ride an urge now",
	] {
		assert!(html.contains(label), "{label}: {html}");
	}
	// A week of finished sessions: 7 × 25 minutes.
	assert!(html.contains("2h 55m"), "{html}");
}

#[test]
fn every_nudge_has_its_switch() {
	let html = render(Part::Settings);
	for label in [
		"Mindful messages",
		"Short video counter",
		"Grayscale",
		"Auto Do Not Disturb",
		"Nudges",
		"Sip and Stretch",
		"Urge surfing",
		"Pause before opening",
		"Scheduled notifications",
	] {
		assert!(html.contains(label), "{label}: {html}");
	}
}

#[test]
fn the_tabs_are_along_the_bottom_under_a_title_with_a_picture() {
	use zenosyne_core::motion::icon::Icon;
	for (part, title) in [
		(Part::Home, "Screen Time"),
		(Part::Limits, "Limits"),
		(Part::Focus, "Focus"),
		(Part::Settings, "Settings"),
	] {
		let html = render(part);
		let (_, rest) = html.split_once("<h2 class=\"food-title\">").unwrap();
		let (head, rest) = rest.split_once("</h2>").unwrap();
		assert!(head.starts_with("<svg") && head.ends_with(title), "{head}");
		// The tabs come after everything else on the page.
		let (_, nav) = rest.split_once("<nav class=\"food-nav").unwrap();
		let mut from = 0;
		for (label, picture) in [
			("Home", TabIcon::Home),
			("Limits", TabIcon::Limits),
			("Focus", TabIcon::Focus),
			("Settings", TabIcon::Sliders),
		] {
			let item = nav[from..].find(&Icon::Tab(picture).class(0)).unwrap();
			let name = nav[from..].find(&format!("<span>{label}</span>")).unwrap();
			assert!(item < name, "{label}: {nav}");
			from += name;
		}
		assert_eq!(nav.matches("aria-current=\"page\"").count(), 1, "{nav}");
		assert!(!html.contains(">Nudges</span></button>"), "{html}");
	}
	// An app's own page is under Home, with the app's name at its top.
	let html = render(Part::App);
	assert!(!html.contains("food-title"), "{html}");
	assert!(html.contains("<h2>Instagram</h2>"), "{html}");
	assert!(html.contains("aria-label=\"Back\""), "{html}");
}

#[test]
fn the_phone_is_asked_only_for_what_the_rules_need() {
	let mut settings = config().screen_time;
	let mut device = report().device;
	assert!(needs(&settings, &device).is_empty());
	settings.notifications.enabled = true;
	settings.dnd.enabled = true;
	settings.pause_apps = true;
	device.shizuku = Shizuku::Missing;
	device.accessibility = false;
	let asked: Vec<&str> = needs(&settings, &device)
		.into_iter()
		.map(|(_, title, _)| title)
		.collect();
	assert_eq!(
		asked,
		[
			"Accessibility service",
			"Notification access",
			"Do Not Disturb access",
			"Shizuku"
		]
	);
}

#[test]
fn the_plan_carries_the_timetables_its_groups_use() {
	let json: serde_json::Value =
		serde_json::from_slice(&device::plan_json(&config()).unwrap()).unwrap();
	assert_eq!(json["timetables"][0]["id"], 42);
	assert_eq!(json["settings"]["groups"].as_array().unwrap().len(), 2);
}

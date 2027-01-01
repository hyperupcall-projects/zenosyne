use super::*;
use chrono::TimeZone;
use zenosyne_core::calendar::{self, Snapshot};

#[test]
fn selection_uses_wall_clock_minutes_and_the_calendar_day_boundary() {
	let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
	assert_eq!(placement_time(day, 3, 0), day.and_hms_opt(3, 0, 0));
	assert_eq!(
		placement_time(day, 3, 1290),
		day.succ_opt().unwrap().and_hms_opt(0, 30, 0)
	);
	assert_eq!(placement_time(day, 0, 1439), day.and_hms_opt(23, 59, 0));
	assert!(placement_time(day, 0, 1440).is_none());
	assert!(placement_time(day, 24, 0).is_none());
}

#[test]
fn confirmation_requires_at_least_the_next_clock_minute() {
	let autumn = ["2026-11-01T08:30:45Z", "2026-11-01T09:30:45Z"].map(|at| {
		DateTime::parse_from_rfc3339(at)
			.unwrap()
			.with_timezone(&Local)
	});
	for now in [Local::now(), autumn[0], autumn[1]] {
		let minute = now
			.naive_local()
			.with_second(0)
			.unwrap()
			.with_nanosecond(0)
			.unwrap();
		assert!(future_time(minute, now).is_err(), "current minute at {now}");
		assert!(future_time(minute - Duration::minutes(1), now).is_err());
		let later = now + Duration::hours(24);
		assert!(future_time(later.naive_local(), now).is_ok());
	}
}

fn preview() -> Element {
	let day = NaiveDate::from_ymd_opt(2099, 11, 17).unwrap();
	let at = day.and_hms_opt(10, 30, 0).unwrap();
	let placement = use_signal(|| Some(at));
	use_context_provider(|| Placement(placement));
	use_shared();
	let config = use_signal(Config::default);
	let zoom = use_signal(|| 1.0);
	let open_block = use_signal(|| None::<String>);
	let editing = use_signal(|| None::<calendar::Event>);
	let snapshot = Snapshot {
		revision: 0,
		day,
		calendars: vec![],
		events: vec![],
		fetched_at: Local::now(),
		notice: None,
	};
	let settings = config.read().calendar.clone();
	let model = crate::day::build_model(&snapshot, &settings);
	let context = crate::day::EditContext::new(&config.read(), &snapshot);
	rsx! {
		div { class: "app",
			header { class: "nav-card", div { class: "nav-row", "Zenosyne" } }
			div { class: "day-header", "Tuesday, November 17" }
			div { class: "day-body",
				{crate::timeline(&model, &[], &settings, &Default::default(), crate::Marks { notes: &Default::default(), habits: &Default::default(), travel: &Default::default() }, TimeFormat::TwelveHour, open_block, editing, crate::SleepTimer { busy: false, press: Callback::new(|_| {}) }, 1.0, &calendar::search::Search::default(), false)}
				crate::calendar_gestures::Gestures { context, zoom, on_saved: |_| {} }
			}
			PlacementControls { config }
		}
	}
}

#[test]
fn alarm_placement_keeps_the_calendar_and_explicit_confirmation_available() {
	let mut dom = VirtualDom::new(preview);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("alarm-needle"));
	assert!(html.contains("role=\"slider\""));
	assert!(html.contains("aria-valuenow=\"630\""));
	assert!(html.contains("timeline-scroll"));
	assert!(!html.contains("modal-backdrop"));
	if let Ok(path) = std::env::var("ZENOSYNE_ALARM_PREVIEW") {
		std::fs::write(path, format!("<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}", crate::style::preview_css())).unwrap();
	}
}

fn saved(id: u64, at: DateTime<Local>, label: &str) -> Alarm {
	Alarm {
		id,
		at,
		label: label.into(),
		profile: alarms::AlarmProfile::default(),
	}
}

fn local(day: NaiveDate, hour: u32, minute: u32) -> DateTime<Local> {
	Local
		.from_local_datetime(&day.and_hms_opt(hour, minute, 0).unwrap())
		.earliest()
		.unwrap()
}

#[test]
fn needles_sit_on_the_day_whose_window_holds_them_until_they_go_off() {
	let day = NaiveDate::from_ymd_opt(2099, 11, 17).unwrap();
	let next = day.succ_opt().unwrap();
	let library = Library {
		alarms: vec![
			saved(1, local(day, 2, 59), "Before the window"),
			saved(2, local(day, 10, 30), "Morning"),
			saved(3, local(next, 2, 59), "After midnight"),
			saved(4, local(next, 3, 0), "Next day"),
		],
	};
	let now = local(day, 0, 0);
	let shown: Vec<_> = needles_on(&library, day, 3, now)
		.into_iter()
		.map(|(minute, alarm)| (minute, alarm.id))
		.collect();
	assert_eq!(shown, [(450, 2), (1439, 3)]);
	let later = needles_on(&library, day, 3, local(day, 10, 30));
	assert_eq!(later.len(), 1, "an alarm leaves the grid as it goes off");
	assert_eq!(later[0].1.id, 3);
}

#[test]
fn an_edit_keeps_what_another_device_changed_meanwhile() {
	let at = Local::now() + Duration::hours(1);
	let before = saved(1, at, "Tea");
	let mut desired = before.clone();
	desired.profile.sound.volume = 20;
	desired.profile.sound.repeats = 5;
	desired.profile.notification.urgency = Urgency::Low;
	desired.profile.flash.pulses = 4;
	desired.profile.flash.peak_opacity = 0.5;
	desired.profile.flash.passthrough = true;
	desired.profile.raise_window = true;
	let mut current = before.clone();
	current.label = "Renamed elsewhere".into();
	merge_edit(&mut current, &desired, &before);
	assert_eq!(current.label, "Renamed elsewhere");
	assert_eq!(current.profile, desired.profile);
}

fn grid_with_a_saved_alarm() -> Element {
	let day = NaiveDate::from_ymd_opt(2099, 11, 17).unwrap();
	let mut shared = use_shared();
	let placement = use_signal(|| None);
	use_context_provider(|| Placement(placement));
	let alarm = saved(7, local(day, 10, 30), "Tea");
	use_hook(|| {
		shared.library.set(Library {
			alarms: vec![alarm.clone()],
		});
		shared.editing.set(Some(alarm));
	});
	let config = use_signal(Config::default);
	rsx! {
		AlarmLines { day, hour_start: 0 }
		AlarmMarks { day, hour_start: 0, time_format: TimeFormat::TwentyFourHour }
		PlacementControls { config }
		AlarmEditor { config }
	}
}

#[test]
fn a_saved_alarm_is_a_needle_that_opens_the_desktop_settings() {
	let mut dom = VirtualDom::new(grid_with_a_saved_alarm);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("alarm-mark-pill"), "{html}");
	assert!(html.contains("10:30 Tea"), "{html}");
}

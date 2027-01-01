use super::*;
fn date(year: i32, month: u32, day: u32) -> NaiveDate {
	NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn preview<const MODE: usize>() -> Element {
	use_context_provider(crate::calendar_data::Loader::default);
	let names = use_signal(zenosyne_core::habits::Library::default);
	use_context_provider(|| crate::habits::EventNames(names));
	let changes = use_signal(|| 0);
	use_context_provider(|| crate::calendar_data::Changes(changes));
	let outage = use_signal(zenosyne_core::outage::Outage::default);
	use_context_provider(|| crate::calendar_data::GoogleOutage(outage));
	let day = date(2026, 11, 8);
	let view = use_signal(|| PlanView::ALL[MODE]);
	let anchor = use_signal(move || day);
	let revision = use_signal(|| 0);
	let zoom = use_signal(|| 1.0f32);
	let config = use_signal(Config::default);
	let count = use_signal(|| 3);
	let scrolled_for = use_signal(|| None);
	rsx! { Planner {
		config, zoom, settings: CalendarSettings::default(), view, count, anchor, scrolled_for, today: day,
		revision, time_format: TimeFormat::TwelveHour, search: Search::default(),
		header_actions: rsx! {
			button { class: "btn", "View" }
			div { class: "month-anchor", button { class: "btn", "Actions" } }
		},
		on_day: |_| {}, on_open: |_| {}, on_block: |_| {},
	} }
}

#[test]
fn calendar_controls_and_full_month_render_without_calendar_data() {
	for (mode, app) in [
		("multi", preview::<0> as fn() -> Element),
		("month", preview::<1>),
		("schedule", preview::<2>),
	] {
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let toolbar = html
			.split_once("class=\"day-controls compact-controls planner-controls\">")
			.unwrap()
			.1;
		let actions = "</div><button class=\"btn\">View</button><div class=\"month-anchor\"><button class=\"btn\">Actions</button></div>";
		assert!(toolbar.contains(actions), "{mode}: {toolbar}");
		assert_eq!(html.matches("class=\"day-controls").count(), 1);
		if mode == "multi" {
			assert!(toolbar.contains("Sun, Nov 8"));
			assert!(toolbar.contains("Previous day"));
			assert!(toolbar.contains("Next day"));
		} else {
			assert!(html.contains("November 2026"));
			assert!(html.contains("Previous month"));
			assert!(html.contains("Next month"));
		}
		if mode == "month" {
			assert!(html.contains("Sunday, November 8, 2026"));
			assert!(html.contains("November 1, 2026"));
			assert!(html.contains("November 30, 2026"));
			assert!(!html.contains("Expand to month"));
		} else {
			assert!(!html.contains("planner-weekdays"));
			assert!(!html.contains("planner-dates"));
		}
		if mode == "multi" {
			assert!(html.contains("1 day"));
			assert!(html.contains("2 days"));
			assert!(html.contains("3 days"));
			assert!(!html.contains("Expand month"));
			assert!(!html.contains(">Month<"));
		}
		if mode == "schedule" {
			assert!(html.contains("aria-label=\"Jump to date\""));
		}
		if let Ok(directory) = std::env::var("ZENOSYNE_PLANNER_PREVIEW_DIR") {
			let day = date(2026, 11, 8);
			let snapshot = Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![],
				day,
				fetched_at: zenosyne_core::clock::now(),
				notice: None,
			};
			let settings = CalendarSettings::default();
			let dates = schedule_dates(PlanView::MultiDay, day, 3, settings.first_day_of_week);
			let mut grid_dom =
				VirtualDom::new_with_props(grid_preview, (snapshot, dates, settings));
			grid_dom.rebuild_in_place();
			let grid = dioxus_ssr::render(&grid_dom);
			let html = if mode == "multi" {
				html.replace("</section>", &format!("{grid}</section>"))
			} else {
				html
			};
			let page = format!(
				"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><div class=\"app\">{html}</div>",
				crate::style::preview_css()
			);
			std::fs::write(format!("{directory}/{mode}.html"), page).unwrap();
		}
	}
}

#[test]
fn clock_state_changes_only_at_an_event_boundary_or_midnight() {
	let mut snapshot = calendar::sample_snapshot();
	snapshot.events.truncate(1);
	let event = &mut snapshot.events[0];
	event.all_day = false;
	event.start = calendar::at_clock(snapshot.day, 10, 0);
	event.end = calendar::at_clock(snapshot.day, 11, 0);
	let rows = vec![day::AgendaRow {
		event: event.clone(),
		time: String::new(),
		color: event.color,
	}];
	let now = calendar::at_clock(snapshot.day, 9, 0);
	assert!(
		schedule_time(snapshot.day, &rows, now)
			== schedule_time(snapshot.day, &rows, now + Duration::seconds(30))
	);
	assert!(
		schedule_time(snapshot.day, &rows, now) != schedule_time(snapshot.day, &rows, event.start)
	);
	assert!(
		schedule_time(snapshot.day, &rows, event.start)
			!= schedule_time(snapshot.day, &rows, event.end)
	);
	assert!(
		schedule_time(snapshot.day, &rows, event.end)
			!= schedule_time(snapshot.day, &rows, now + Duration::days(1))
	);
}

#[derive(Props, Clone, PartialEq)]
struct ClockHarnessProps {
	clock: std::rc::Rc<std::cell::Cell<Option<Signal<chrono::DateTime<chrono::Local>>>>>,
}

fn clock_harness(props: ClockHarnessProps) -> Element {
	let date = date(2026, 11, 8);
	let clock = use_signal(move || calendar::at_clock(date, 9, 0));
	props.clock.set(Some(clock));
	let anchor = use_signal(move || date);
	let rows = use_hook(move || {
		let mut event = calendar::sample_snapshot().events.remove(0);
		event.title = "Clock test meeting".into();
		event.all_day = false;
		event.start = calendar::at_clock(date, 10, 0);
		event.end = calendar::at_clock(date, 11, 0);
		vec![day::AgendaRow {
			color: event.color,
			event,
			time: String::new(),
		}]
	});
	rsx! { ScheduleDay { date, rows, clock, format: TimeFormat::TwentyFourHour, search: Search::default(), on_open: |_| {}, anchor } }
}

#[test]
fn schedule_day_keeps_rows_until_the_clock_crosses_their_boundary() {
	let clock = std::rc::Rc::new(std::cell::Cell::new(None));
	let mut dom = VirtualDom::new_with_props(
		clock_harness,
		ClockHarnessProps {
			clock: clock.clone(),
		},
	);
	dom.rebuild_in_place();
	let before = dioxus_ssr::render(&dom);
	assert!(before.contains("Clock test meeting"));
	assert!(!before.contains("schedule-row past"));
	let mut signal = clock.get().unwrap();
	dom.in_runtime(|| signal.set(signal() + Duration::seconds(30)));
	dom.render_immediate_to_vec();
	assert_eq!(dioxus_ssr::render(&dom), before);
	dom.in_runtime(|| signal.set(calendar::at_clock(date(2026, 11, 8), 11, 0)));
	dom.render_immediate_to_vec();
	assert!(dioxus_ssr::render(&dom).contains("schedule-row past"));
}

fn grid_preview(
	(snapshot, dates, settings): (Snapshot, Vec<NaiveDate>, CalendarSettings),
) -> Element {
	schedule_grid(
		&snapshot,
		&dates,
		&settings,
		&crate::style::EventPalette::default(),
		crate::Marks {
			notes: &Default::default(),
			habits: &Default::default(),
			travel: &Default::default(),
		},
		TimeFormat::TwelveHour,
		1.0,
		dates.len() as u8,
		EventHandler::new(|_| {}),
		EventHandler::new(|_| {}),
		None,
		&Search::default(),
		None,
	)
}

#[test]
fn shared_grid_places_events_in_their_own_days_and_clips_overnight_events() {
	use chrono::{Local, TimeZone};
	let first = date(2026, 11, 8);
	let at = |day: NaiveDate, hour| {
		Local
			.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
			.single()
			.unwrap()
	};
	let event = |title: &str, start, end, all_day| Event {
		all_day,
		..Event::new(title, "work", title, start, end)
	};
	let second = first + Duration::days(1);
	let third = second + Duration::days(1);
	let all_day_task = Event {
		id: "task:notes".into(),
		..event("Write notes", at(second, 0), at(third, 0), true)
	};
	let snapshot = Snapshot {
		revision: 0,
		calendars: vec![calendar::Calendar {
			id: "work".into(),
			name: "Work".into(),
			color: calendar::colors::DEFAULT_EVENT,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		}],
		events: vec![
			event("Sunday meeting", at(first, 9), at(first, 10), false),
			event("Monday meeting", at(second, 9), at(second, 10), false),
			event("Overnight", at(first, 23), at(second, 1), false),
			event("Sunday holiday", at(first, 0), at(second, 0), true),
			event("Monday holiday", at(second, 0), at(third, 0), true),
			event("Two-day holiday", at(first, 0), at(third, 0), true),
			event(
				"Tuesday holiday",
				at(third, 0),
				at(third + Duration::days(1), 0),
				true,
			),
			all_day_task,
		],
		day: first,
		fetched_at: at(first, 12),
		notice: None,
	};
	let mut dom = VirtualDom::new_with_props(
		grid_preview,
		(
			snapshot,
			vec![first, second, third],
			CalendarSettings::default(),
		),
	);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	let heads = html
		.split("class=\"planner-column-head\"")
		.skip(1)
		.collect::<Vec<_>>();
	assert_eq!(heads.len(), 3);
	for (head, label) in heads.iter().zip(["Sun Nov 8", "Mon Nov 9", "Tue Nov 10"]) {
		assert!(head.contains(&format!(">{label}</span>")));
	}
	for (head, expected, absent) in [
		(
			heads[0],
			vec!["Sunday holiday", "Two-day holiday"],
			vec!["Monday holiday", "Tuesday holiday", "Write notes"],
		),
		(
			heads[1],
			vec!["Monday holiday", "Two-day holiday", "Write notes"],
			vec!["Sunday holiday", "Tuesday holiday"],
		),
		(
			heads[2].split("class=\"timeline-scroll\"").next().unwrap(),
			vec!["Tuesday holiday"],
			vec![
				"Sunday holiday",
				"Monday holiday",
				"Two-day holiday",
				"Write notes",
			],
		),
	] {
		for title in expected {
			assert!(head.contains(title), "{title} missing from its column");
		}
		for title in absent {
			assert!(!head.contains(title), "{title} repeated in another column");
		}
	}
	assert!(heads[1].contains("aria-label=\"Mark complete\""));
	assert_eq!(html.matches("class=\"gutter\"").count(), 1);
	let sunday = html
		.split("aria-label=\"2026-11-08\"")
		.nth(1)
		.unwrap()
		.split("aria-label=\"2026-11-09\"")
		.next()
		.unwrap();
	let monday = html
		.split("aria-label=\"2026-11-09\"")
		.nth(1)
		.unwrap()
		.split("aria-label=\"2026-11-10\"")
		.next()
		.unwrap();
	let tuesday = html.split("aria-label=\"2026-11-10\"").nth(1).unwrap();
	assert!(sunday.contains("Sunday meeting") && sunday.contains("Overnight"));
	assert!(!sunday.contains("Monday meeting"));
	assert!(monday.contains("Monday meeting") && monday.contains("Overnight"));
	assert!(!monday.contains("Sunday meeting") && !monday.contains("Write notes"));
	assert!(!tuesday.contains("meeting") && !tuesday.contains("Overnight"));
}

#[test]
fn a_long_event_repeats_its_vertical_title_only_on_substantial_days() {
	use chrono::{Local, TimeZone};
	let first = date(2026, 2, 10);
	let second = first.succ_opt().unwrap();
	let third = second.succ_opt().unwrap();
	let at = |day: NaiveDate, hour| {
		Local
			.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
			.single()
			.unwrap()
	};
	let snapshot = Snapshot {
		revision: 0,
		calendars: vec![],
		events: vec![
			Event::new(
				"retreat",
				"work",
				"Forest retreat",
				at(first, 15),
				at(third, 3),
			),
			Event::new("meeting", "work", "Stand-up", at(second, 9), at(second, 10)),
		],
		day: first,
		fetched_at: at(first, 12),
		notice: None,
	};
	let mut dom = VirtualDom::new_with_props(
		grid_preview,
		(
			snapshot,
			vec![first, second, third],
			CalendarSettings::default(),
		),
	);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	let events: Vec<_> = html
		.split("class=\"grid-event timeline-block\"")
		.skip(1)
		.collect();
	let is_rail = |event: &str| {
		event
			.split('>')
			.next()
			.unwrap()
			.contains("data-event-rail=\"true\"")
	};
	let retreats: Vec<_> = events
		.iter()
		.filter(|event| {
			event
				.split('>')
				.next()
				.unwrap()
				.contains("data-calendar-event=\"retreat\"")
		})
		.collect();
	assert_eq!(retreats.len(), 3, "{html}");
	for slice in &retreats[..2] {
		assert!(is_rail(slice));
		assert!(slice.contains("aria-label=\"Forest retreat\""));
		assert!(
			slice
				.matches("aria-hidden=\"true\">Forest retreat</span>")
				.count()
				>= 2
		);
	}
	assert!(!is_rail(retreats[2]));
	assert!(retreats[2].contains("class=\"event-title\""));
	let meeting = events
		.into_iter()
		.find(|event| {
			event
				.split('>')
				.next()
				.unwrap()
				.contains("data-calendar-event=\"meeting\"")
		})
		.unwrap();
	assert!(!is_rail(meeting));
	assert!(meeting.contains("left:calc(0.000000% + min(28px,"));
}

#[test]
fn schedule_list_renders_all_day_first_with_overnight_rows_and_current_time() {
	fn app() -> Element {
		use chrono::{Local, TimeZone};
		let first = date(2026, 11, 8);
		let second = date(2026, 11, 9);
		let at = |day: NaiveDate, hour| {
			Local
				.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
				.single()
				.unwrap()
		};
		let event = |title: &str, start, end, all_day| Event {
			all_day,
			..Event::new(title, "work", title, start, end)
		};
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![],
			events: vec![
				event("Evening work", at(first, 18), at(first, 19), false),
				event("All-day work", at(first, 0), at(second, 0), true),
				event("Morning work", at(first, 9), at(first, 10), false),
				event("Sleep", at(first, 22), at(second, 6), false),
			],
			day: first,
			fetched_at: at(first, 12),
			notice: None,
		};
		let anchor = use_signal(move || first);
		schedule_list(
			&snapshot,
			&[first, second],
			&CalendarSettings::default(),
			TimeFormat::TwentyFourHour,
			&Search::default(),
			at(first, 12),
			EventHandler::new(|_| {}),
			anchor,
		)
	}
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	assert!(html.find("All-day work").unwrap() < html.find("Morning work").unwrap());
	assert!(html.find("Morning work").unwrap() < html.find("Current time").unwrap());
	assert!(html.find("Current time").unwrap() < html.find("Evening work").unwrap());
	assert!(html.contains("Sleep (Day 1/2)"));
	assert!(html.contains("Sleep (Day 2/2)"));
	assert!(html.contains("schedule-row past"));
	assert!(html.contains("22:00 – 06:00"));
}

#[test]
fn multi_day_selection_continues_across_month_and_year() {
	let first = CalendarSettings::default().first_day_of_week;
	let anchor = date(2026, 12, 31);
	assert_eq!(
		schedule_dates(PlanView::MultiDay, anchor, 1, first),
		vec![anchor]
	);
	assert_eq!(
		schedule_dates(PlanView::MultiDay, anchor, 2, first),
		vec![anchor, date(2027, 1, 1)]
	);
	assert_eq!(
		schedule_dates(PlanView::MultiDay, anchor, 3, first),
		vec![anchor, date(2027, 1, 1), date(2027, 1, 2)]
	);
	let month = schedule_dates(PlanView::Month, anchor, 3, first);
	assert!(month.contains(&date(2026, 12, 1)));
	assert!(month.contains(&date(2026, 12, 31)));
}

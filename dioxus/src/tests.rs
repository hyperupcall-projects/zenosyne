use super::*;
use chrono::TimeZone;

#[test]
fn month_picker_shows_one_icon_for_a_date_with_two_holidays() {
	fn picker() -> Element {
		let today = NaiveDate::from_ymd_opt(2033, 6, 19).unwrap();
		let shown = use_signal(|| calendar::first_of_month(today));
		let open = use_signal(|| true);
		let selected = use_signal(|| today);
		month_picker(
			"Choose a day".into(),
			today,
			Vec::new(),
			true,
			today,
			FirstDayOfWeek::Sunday,
			open,
			shown,
			Pick::Anchor(selected),
		)
	}
	let mut dom = VirtualDom::new(picker);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	let (_, cell) = html.split_once("aria-label=\"19, ").unwrap();
	let (cell, _) = cell.split_once("</button>").unwrap();
	assert_eq!(cell.matches("class=\"month-holiday-icon\"").count(), 1);
	assert!(cell.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
	assert!(cell.contains("<strong>Juneteenth National Independence Day</strong>"));
	assert!(cell.contains("<strong>Father’s Day</strong>"));
	assert!(cell.contains("<small>Federal holiday</small>"));
	assert!(cell.contains("<small>Cultural holiday</small>"));
}

#[test]
fn separated_events_explicitly_reset_every_corner() {
	let joined = joined_corners(calendar::layout::Joined {
		top_left: true,
		bottom_right: true,
		..Default::default()
	});
	assert_eq!(
		joined,
		format!(
			"--event-corners:0px {}px 0px {}px;",
			look::EVENT_RADIUS,
			look::EVENT_RADIUS
		)
	);
	let separated = joined_corners(calendar::layout::Joined::default());
	let radius = format!("{}px", look::EVENT_RADIUS);
	assert_eq!(
		separated,
		format!("--event-corners:{};", [radius.as_str(); 4].join(" "))
	);
}

#[test]
fn a_short_trip_keeps_its_corners_but_drops_its_words() {
	let trip = day::TravelBox {
		block: 0,
		event_id: "standup".into(),
		label: "2 min walk".into(),
		minutes: 2,
		anchor_min: 9 * 60,
		time_block: false,
	};
	assert_eq!(travel_height(&trip, 1.0), look::TRAVEL_MIN_HEIGHT);
	assert!(travel_height(&trip, 1.0) < look::TRAVEL_LABEL_HEIGHT);
	let placed = calendar::layout::Stacked::beside(calendar::layout::Packed {
		column: 0,
		columns: 1,
		column_span: 1,
	});
	let style = travel_style(
		&trip,
		placed,
		calendar::layout::Joined::default(),
		calendar::colors::TRAVEL,
	);
	assert!(
		style.contains(&format!("height:min(max({}px, ", look::TRAVEL_MIN_HEIGHT)),
		"{style}"
	);

	// Zoomed in far enough, the same trip has room for its words.
	assert!(travel_height(&trip, 8.0) >= look::TRAVEL_LABEL_HEIGHT);
	// Without a time yet it keeps the height its words need.
	let unknown = day::TravelBox { minutes: 0, ..trip };
	assert_eq!(travel_height(&unknown, 1.0), look::TRAVEL_LABEL_HEIGHT);
}

#[test]
fn the_log_sheet_merges_sync_and_google_entries_newest_first() {
	let at = chrono::Local
		.with_ymd_and_hms(2026, 11, 18, 9, 0, 0)
		.unwrap();
	let sync = zenosyne_core::database_sync::LogEntry {
		sequence: 7,
		at,
		text: "Database synced".into(),
	};
	let google = calendar::operations::LogEntry {
		sequence: 3,
		at: at + chrono::Duration::seconds(10),
		text: "Saved task".into(),
		failed: false,
	};
	let entries = merged_log(vec![sync], vec![google]);
	assert_eq!(entries.len(), 2);
	assert_eq!((&*entries[0].1, &*entries[0].3), ("Saved task", "google-3"));
	assert_eq!(
		(&*entries[1].1, &*entries[1].3),
		("Database synced", "sync-7")
	);
}

#[test]
fn event_links_and_deadline_chips_open_the_original_task() {
	let mut snapshot = calendar::sample_snapshot();
	let mut task = snapshot.events.remove(0);
	task.id = "task:linked".into();
	task.details.task_data = Some(zenosyne_core::task_db::TaskData {
		id: 42,
		metadata: tb::Metadata {
			deadline: Some(calendar::deadline::Deadline {
				date: snapshot.day.succ_opt().unwrap(),
				time: None,
				each: None,
			}),
			..Default::default()
		},
	});
	snapshot.events = vec![task.clone()];
	let marker = calendar::deadline::marker(&task).unwrap();
	for id in [&task.id, "42", &marker.id] {
		assert_eq!(linked_event(snapshot.clone(), id), Some(task.clone()));
	}
	assert_eq!(linked_event(snapshot, "deleted"), None);
}

fn fit(height: f32, when: &str) -> day_layout::Label {
	day_layout::label(
		"Title".into(),
		when,
		None,
		day_layout::EventKind::Plain,
		height,
		None,
	)
}

#[test]
fn a_short_event_has_room_for_its_title_only() {
	let text = fit(15.0, "9 – 9:15");
	assert_eq!((text.top, text.title_lines), (0.0, 1));
	assert!(text.times.is_empty());
	assert!(fit(30.0, "9 – 9:30").times.is_empty());
}

#[test]
fn a_tall_event_gives_what_its_time_leaves_to_the_title() {
	let text = fit(60.0, "9 – 10");
	assert_eq!(text.times.len(), 1);
	assert_eq!(text.title_lines, 2);
}

#[test]
fn a_sleep_block_keeps_both_of_its_time_lines_when_they_fit() {
	assert_eq!(fit(64.0, "Bed 23:00\nUp 7:00").times.len(), 2);
	assert_eq!(fit(40.0, "Bed 23:00\nUp 7:00").times.len(), 1);
}

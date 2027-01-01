use super::*;
fn date() -> NaiveDate {
	NaiveDate::from_ymd_opt(2030, 11, 4).unwrap()
}
fn at(hour: u32) -> DateTime<Local> {
	super::super::at_clock(date(), hour, 0)
}
fn appointment(hour: u32) -> Event {
	Event {
		color: COLOR,
		..Event::new(
			format!("meeting-{hour}"),
			"work",
			"Meeting",
			at(hour),
			at(hour) + Duration::hours(1),
		)
	}
}
#[test]
fn confidence_times_and_type_round_trip_through_google_and_cache() {
	let mut event = appointment(1);
	event.calendar_id = "app".into();
	event.end = at(9) + Duration::minutes(30);
	let mut record = Record::planned(date());
	record.automatic = false;
	record.estimated_end = false;
	event.details.sleep = Some(record.clone());
	let mut value = body(&event).unwrap();
	assert_eq!(value.get("colorId"), Some(&Value::Null));
	value["id"] = json!("sleep-id");
	let parsed = api::parse_sleep(value, "app").unwrap();
	assert_eq!(parsed.details.sleep, Some(record));
	assert_eq!((parsed.start, parsed.end), (event.start, event.end));
	assert_eq!(title(&parsed), "Sleep");
	let cached = serde_json::to_string(&parsed.details).unwrap();
	let details: super::super::Details = serde_json::from_str(&cached).unwrap();
	assert_eq!(details, parsed.details);
	assert!(super::super::EditDraft::from_event(&parsed).sleep.is_some());
	assert!(!crate::timeblocking::is_block(
		&parsed,
		&CalendarSettings {
			app_calendar: Some("app".into()),
			..Default::default()
		}
	));
}
#[test]
fn weekly_times_ignore_appointments_and_preserve_minutes() {
	let mut schedule = [Times::default(); 7];
	schedule[date().weekday().num_days_from_monday() as usize] = Times {
		bedtime: NaiveTime::from_hms_opt(22, 45, 0).unwrap(),
		wakeup: NaiveTime::from_hms_opt(7, 15, 0).unwrap(),
	};
	let mut events = vec![appointment(5)];
	reconcile_with(
		"app",
		&mut events,
		date(),
		&schedule,
		at(12),
		|_| Ok(None),
		|event, _| Ok(event.clone()),
	)
	.unwrap();
	let night = events.last().unwrap();
	assert_eq!(night.end, at(7) + Duration::minutes(15));
	assert_eq!(
		night.start,
		super::super::at_clock(date().pred_opt().unwrap(), 22, 45)
	);
	assert_eq!(
		plan(date().succ_opt().unwrap(), &schedule).1,
		super::super::at_clock(date().succ_opt().unwrap(), 8, 0)
	);
}

#[test]
fn reconciliation_is_bounded_and_preserves_recorded_nights() {
	let schedule = [Times::default(); 7];
	let now = at(12);
	for day in [date() - Duration::days(1), date() + Duration::days(29)] {
		reconcile_with(
			"app",
			&mut vec![],
			day,
			&schedule,
			now,
			|_| panic!("must not load outside horizon"),
			|_, _| panic!("must not write outside horizon"),
		)
		.unwrap();
	}
	for offset in [0, 28] {
		let mut events = vec![];
		let day = date() + Duration::days(offset);
		reconcile_with(
			"app",
			&mut events,
			day,
			&schedule,
			now,
			|_| Ok(None),
			|event, new| {
				assert!(new);
				Ok(event.clone())
			},
		)
		.unwrap();
		assert_eq!(events.len(), 1);
		events[0].details.sleep.as_mut().unwrap().automatic = false;
		reconcile_with(
			"app",
			&mut events,
			day,
			&schedule,
			now,
			|_| panic!(),
			|_, _| panic!("recorded night must survive"),
		)
		.unwrap();
	}
	let dates: Vec<_> = planning_dates(date()).collect();
	assert_eq!(dates.len(), 29);
	assert_eq!(dates[0], date());
	assert_eq!(dates[28], date() + Duration::days(28));
}

#[test]
fn schedule_changes_update_existing_nights_without_duplicates() {
	let mut events = vec![];
	let mut schedule = [Times::default(); 7];
	for hour in [8, 9] {
		schedule[date().weekday().num_days_from_monday() as usize].wakeup =
			NaiveTime::from_hms_opt(hour, 30, 0).unwrap();
		reconcile_with(
			"app",
			&mut events,
			date(),
			&schedule,
			at(12),
			|_| Ok(None),
			|event, new| {
				assert_eq!(new, hour == 8);
				Ok(event.clone())
			},
		)
		.unwrap();
		assert_eq!(events.len(), 1);
		assert_eq!(events[0].end, at(hour) + Duration::minutes(30));
	}
	reconcile_with(
		"app",
		&mut events,
		date(),
		&schedule,
		at(12),
		|_| panic!(),
		|_, _| panic!("unchanged schedule must not write"),
	)
	.unwrap();
}
#[test]
fn failed_writes_preserve_the_existing_event() {
	let mut event = appointment(7);
	event.calendar_id = "app".into();
	event.details.sleep = Some(Record::planned(date()));
	let mut events = vec![event];
	let original = events.clone();
	let result = reconcile_with(
		"app",
		&mut events,
		date(),
		&[Times::default(); 7],
		at(12),
		|_| panic!(),
		|_, _| Err("offline".into()),
	);
	assert_eq!(result, Err("offline".into()));
	assert_eq!(events, original);
}
#[test]
fn dated_weekday_changes_preserve_earlier_nights_and_later_edits_replace_following_changes() {
	let mut settings = CalendarSettings::default();
	let first = date();
	let second = first + Duration::days(14);
	let times = |hour| Times {
		bedtime: NaiveTime::from_hms_opt(23, 30, 0).unwrap(),
		wakeup: NaiveTime::from_hms_opt(hour, 15, 0).unwrap(),
	};
	set_weekday_times(&mut settings, first, times(7));
	set_weekday_times(&mut settings, second, times(9));
	assert_eq!(
		times_for(&settings, first - Duration::days(7)),
		Times::default()
	);
	assert_eq!(times_for(&settings, first + Duration::days(7)), times(7));
	assert_eq!(times_for(&settings, second + Duration::days(7)), times(9));
	assert_eq!(settings.sleep_schedule[0], times(9));
	set_weekday_times(&mut settings, first + Duration::days(7), times(8));
	assert_eq!(times_for(&settings, first), times(7));
	assert_eq!(times_for(&settings, second), times(8));
	assert_eq!(
		times_for(&settings, first + Duration::days(1)),
		Times::default()
	);
}

#[test]
fn all_days_changes_replace_future_plans_and_preserve_each_weekdays_history() {
	let mut settings = CalendarSettings::default();
	let from = date() + Duration::days(3);
	for offset in 0..7 {
		let day = from + Duration::days(offset);
		let times = Times {
			bedtime: NaiveTime::from_hms_opt(22, 0, 0).unwrap(),
			wakeup: NaiveTime::from_hms_opt(6 + offset as u32, 0, 0).unwrap(),
		};
		set_weekday_times(&mut settings, day - Duration::days(7), times);
		set_weekday_times(&mut settings, day, Times::default());
		set_weekday_times(&mut settings, day + Duration::days(14), times);
	}
	let before = settings.clone();
	// Replacing the same effective date twice must still keep its history.
	for hour in [7, 8] {
		let times = Times {
			bedtime: NaiveTime::from_hms_opt(23, 30, 0).unwrap(),
			wakeup: NaiveTime::from_hms_opt(hour, 15, 0).unwrap(),
		};
		set_all_times(&mut settings, from, times);
		assert_eq!(settings.sleep_schedule, [times; 7]);
		for offset in -14..35 {
			let day = from + Duration::days(offset);
			assert_eq!(
				times_for(&settings, day),
				if day < from {
					times_for(&before, day)
				} else {
					times
				},
				"wrong times for {day}"
			);
		}
	}
}

fn night() -> Event {
	let mut event = appointment(1);
	event.calendar_id = "app".into();
	event.end = at(9);
	event.details.sleep = Some(Record::planned(date()));
	event
}

#[test]
fn old_records_still_parse_and_the_occurrence_flags_round_trip() {
	let old = r#"{"wake_date":"2030-11-04","automatic":true,"estimated_start":true,"estimated_end":true,"actual_start":"2030-11-04T00:40:00+00:00"}"#;
	let record: Record = serde_json::from_str(old).unwrap();
	assert_eq!(record, Record::planned(date()));

	let mut event = night();
	go_to_bed(&mut event, at(1) - Duration::minutes(20)).unwrap();
	assert!(apply_alarm_wake(&mut event, at(8) + Duration::minutes(5)).unwrap());
	let value = body(&event).unwrap();
	let stored = value["extendedProperties"]["private"]["ttSleep"]
		.as_str()
		.unwrap();
	assert!(stored.contains(r#""went_to_bed":true"#), "{stored}");
	assert!(stored.contains(r#""woke_by_alarm":true"#), "{stored}");
	assert!(!stored.contains("actual"), "{stored}");
	let mut value = value;
	value["id"] = json!("sleep-id");
	let parsed = api::parse_sleep(value, "app").unwrap();
	let record = parsed.details.sleep.as_ref().unwrap();
	assert!(record.went_to_bed && record.woke_by_alarm);
	assert_eq!(
		(parsed.start, parsed.end),
		(at(1) - Duration::minutes(20), at(8) + Duration::minutes(5))
	);
	assert_eq!(parsed.details.description, "12:40 – 8:05AM\n7h 25m");
	assert_eq!(title(&parsed), "Sleep");
}

#[test]
fn go_to_bed_moves_the_bedtime_to_the_minute_it_was_pressed() {
	let mut event = night();
	let pressed = at(1) - Duration::minutes(20) + Duration::seconds(42);
	go_to_bed(&mut event, pressed).unwrap();
	let record = event.details.sleep.as_ref().unwrap();
	assert!(record.went_to_bed && !record.estimated_start);
	assert!(!record.woke_by_alarm);
	assert_eq!(event.start, at(1) - Duration::minutes(20));
	assert_eq!(event.end, at(9));
	assert_eq!(event.details.description, "12:40 – 9:00AM\n8h 20m");
	// Pressed once, it is not offered again.
	assert!(go_to_bed(&mut event, at(2)).is_err());
}

#[test]
fn alarm_stop_moves_the_wake_up_to_the_captured_minute_once() {
	let mut event = night();
	go_to_bed(&mut event, at(2)).unwrap();
	let stop = at(8) + Duration::minutes(7) + Duration::seconds(49);
	assert!(apply_alarm_wake(&mut event, stop).unwrap());
	let record = event.details.sleep.as_ref().unwrap();
	assert!(record.woke_by_alarm && !record.estimated_end);
	assert!(record.went_to_bed);
	assert_eq!(record.wake_date, date());
	assert_eq!(
		(event.start, event.end),
		(at(2), at(8) + Duration::minutes(7))
	);
	assert!(!sleeping(&event, at(8) + Duration::minutes(5)));
	let woken = event.clone();
	assert!(!apply_alarm_wake(&mut event, at(10)).unwrap());
	assert_eq!(event, woken); // A retry or another Stop cannot change it.
}

#[test]
fn alarm_stop_without_go_to_bed_keeps_the_bedtime_and_rejects_early_offsets() {
	let mut event = night();
	let planned = event.clone();
	assert!(!apply_alarm_wake(&mut event, at(0)).unwrap());
	assert_eq!(event, planned);
	assert!(apply_alarm_wake(&mut event, at(8)).unwrap());
	let record = event.details.sleep.as_ref().unwrap();
	assert!(!record.went_to_bed && record.estimated_start);
	assert!(record.woke_by_alarm);
	assert_eq!((event.start, event.end), (planned.start, at(8)));
}

#[test]
fn go_to_bed_is_offered_only_near_the_night_and_sleeping_lasts_until_wake_up() {
	let event = night();
	assert!(!can_go_to_bed(&event, at(1) - Duration::hours(13)));
	assert!(can_go_to_bed(&event, at(1) - Duration::hours(3)));
	assert!(can_go_to_bed(&event, at(5)));
	assert!(!can_go_to_bed(&event, at(9)));
	assert!(!sleeping(&event, at(5)));

	let mut sleeping_night = event.clone();
	go_to_bed(&mut sleeping_night, at(2)).unwrap();
	assert!(!can_go_to_bed(&sleeping_night, at(3)));
	assert!(sleeping(&sleeping_night, at(3)));
	assert!(!sleeping(&sleeping_night, at(9)));
}

#[test]
fn wake_predictions_count_from_the_bedtime() {
	let mut event = night();
	let times = |event: &Event| {
		wake_predictions(event)
			.into_iter()
			.map(|(label, at)| (label, at.time().to_string()))
			.collect::<Vec<_>>()
	};
	assert_eq!(
		times(&event),
		[
			("6h".into(), "07:00:00".into()),
			("7h".into(), "08:00:00".into()),
			("8h".into(), "09:00:00".into()),
			("9h".into(), "10:00:00".into()),
			("Target 8h".into(), "09:00:00".into()),
		]
	);
	go_to_bed(&mut event, at(2) + Duration::minutes(30)).unwrap();
	assert_eq!(times(&event)[0].1, "08:30:00");
	assert_eq!(
		times(&event)[4],
		("Target 6h 30m".into(), "09:00:00".into())
	);
}

#[test]
fn notifications_say_since_when_then_how_long() {
	let format = time_format::TimeFormat::TwentyFourHour;
	let mut event = night();
	go_to_bed(&mut event, at(1) - Duration::minutes(20)).unwrap();
	let (summary, body) = sleeping_notification(&event, format);
	assert_eq!(summary, "Sleeping since 00:40");
	assert!(body.starts_with("Wake up for 6h 06:40"), "{body}");
	apply_alarm_wake(&mut event, at(8)).unwrap();
	assert_eq!(
		slept_notification(&event, format),
		("Slept 7h 20m".to_owned(), "00:40 – 08:00".to_owned())
	);
}

#[test]
fn schedule_changes_start_on_the_next_matching_night() {
	// 2030-11-04 is a Monday.
	let monday = date();
	assert_eq!(next_night(monday, chrono::Weekday::Mon), monday);
	assert_eq!(
		next_night(monday, chrono::Weekday::Sun),
		monday + Duration::days(6)
	);
	assert_eq!(
		change_from(monday + Duration::days(1), monday),
		monday + Duration::days(1)
	);
	assert_eq!(
		change_from(monday - Duration::days(6), monday),
		monday + Duration::days(1)
	);
}

#[test]
fn planning_lists_nights_once_and_keeps_the_database_in_step_with_google() {
	use std::{cell::RefCell, rc::Rc};
	let calendar = "planning-store-test";
	let settings = CalendarSettings::default();
	let now = at(12);
	let window = nights_window(date());
	let night_on = |offset| {
		let day = date() + Duration::days(offset);
		let (start, end) = plan(day, &settings.sleep_schedule);
		let mut night = night();
		night.id = event_id(day);
		night.calendar_id = calendar.into();
		(night.start, night.end) = (start, end);
		night.details.sleep = Some(Record::planned(day));
		night.details.description = description(&night);
		let mut value = body(&night).unwrap();
		value["id"] = json!(night.id);
		value
	};
	let stored = || {
		let path = crate::task_db::path().unwrap();
		let mut database = crate::task_db::Database::open(&path).unwrap();
		let mut ids: Vec<_> = store::overlapping(database.connection(), window.0, window.1)
			.into_iter()
			.filter(|n| n.calendar_id == calendar)
			.map(|n| n.id)
			.collect();
		ids.sort();
		ids
	};
	let requests = Rc::new(RefCell::new(Vec::<(String, String)>::new()));
	// Google lists `listed` across two pages; writes echo their body.
	let sync = |listed: Vec<Value>| {
		let seen = requests.clone();
		let (first, second) = listed.split_at(listed.len() / 2);
		let (first, second) = (first.to_vec(), second.to_vec());
		api::with_transport(
			Box::new(move |method, url, body| {
				seen.borrow_mut().push((method.into(), url.into()));
				Ok(match (method, url.contains("pageToken=next")) {
					("GET", false) => json!({"items": first, "nextPageToken": "next"}),
					("GET", true) => json!({"items": second}),
					_ => serde_json::from_str(body.unwrap()).unwrap(),
				}
				.to_string())
			}),
			|| {
				let nights = fetch_nights("token", calendar, window.0, window.1)?;
				plan_nights(
					&settings,
					"token",
					calendar,
					&mut vec![],
					nights,
					window,
					now,
				)
			},
		)
	};
	let writes = |method: &str| {
		requests
			.borrow()
			.iter()
			.filter(|(m, _)| m == method)
			.count()
	};

	// Every planned night exists except the last, which is created.
	sync((0..28).map(night_on).collect()).unwrap();
	let made = requests.take();
	let lists: Vec<_> = made.iter().filter(|(m, _)| m == "GET").collect();
	assert_eq!(lists.len(), 2, "{made:?}");
	assert!(
		lists[0]
			.1
			.contains("privateExtendedProperty=ttKind%3Dsleep")
	);
	assert!(lists[0].1.contains("timeMin=") && lists[0].1.contains("timeMax="));
	assert!(!made.iter().any(|(_, url)| url.contains("ttSleepDate")));
	assert_eq!(made.iter().filter(|(m, _)| m == "POST").count(), 1);
	assert_eq!(made.iter().filter(|(m, _)| m == "PATCH").count(), 0);
	let all: Vec<_> = {
		let mut ids: Vec<_> = (0..=28)
			.map(|offset| event_id(date() + Duration::days(offset)))
			.collect();
		ids.sort();
		ids
	};
	assert_eq!(stored(), all);

	// A deleted event leaves the database.
	forget(calendar, &event_id(date() + Duration::days(28)));
	assert_eq!(stored().len(), 28);

	// Google wins: a night deleted there goes from the database, and is
	// planned again along with the one deleted here.
	let gone = event_id(date() + Duration::days(5));
	sync(
		(0..28)
			.filter(|&offset| offset != 5)
			.map(night_on)
			.collect(),
	)
	.unwrap();
	assert_eq!(writes("POST"), 2);
	assert!(stored().contains(&gone));
	assert_eq!(stored(), all);
}

#[test]
fn schedule_changes_keep_a_bedtime_and_wake_up_that_already_happened() {
	let mut event = night();
	event.end = at(8);
	go_to_bed(&mut event, at(1) - Duration::minutes(10)).unwrap();
	let mut events = vec![event];
	let mut schedule = [Times::default(); 7];
	schedule[date().weekday().num_days_from_monday() as usize].wakeup =
		NaiveTime::from_hms_opt(7, 0, 0).unwrap();
	reconcile_with(
		"app",
		&mut events,
		date(),
		&schedule,
		at(0),
		|_| panic!(),
		|event, _| Ok(event.clone()),
	)
	.unwrap();
	assert_eq!(events.len(), 1);
	// The bedtime stays where Go to bed put it; the wake-up follows the plan.
	assert_eq!(
		(events[0].start, events[0].end),
		(at(1) - Duration::minutes(10), at(7))
	);
	assert!(events[0].details.sleep.as_ref().unwrap().went_to_bed);

	apply_alarm_wake(&mut events[0], at(6) + Duration::minutes(50)).unwrap();
	reconcile_with(
		"app",
		&mut events,
		date(),
		&[Times::default(); 7],
		at(0),
		|_| panic!(),
		|_, _| panic!("a night that already happened must not be rewritten"),
	)
	.unwrap();
	assert_eq!(events[0].end, at(6) + Duration::minutes(50));
}

/// Night planned 01:00–08:40, after Go to bed at 00:40: 8h.
fn running_night() -> Event {
	let mut event = appointment(1);
	event.end = at(9) - Duration::minutes(20);
	event.details.sleep = Some(Record::planned(date()));
	go_to_bed(&mut event, at(1) - Duration::minutes(20)).unwrap();
	event
}

#[test]
fn a_whole_hour_target_marks_its_row() {
	let options = wake_options(&running_night());
	let amounts: Vec<_> = options.iter().map(|o| o.amount.as_str()).collect();
	assert_eq!(amounts, ["6h", "7h", "8h", "9h"]);
	let target: Vec<_> = options.iter().filter(|o| o.target).collect();
	assert_eq!(target.len(), 1);
	assert_eq!(target[0].amount, "8h");
	assert_eq!(target[0].at, at(8) + Duration::minutes(40));
}

#[test]
fn any_other_target_gets_its_own_row_in_order() {
	let mut event = running_night();
	event.end -= Duration::minutes(30);
	let options = wake_options(&event);
	let amounts: Vec<_> = options.iter().map(|o| o.amount.as_str()).collect();
	assert_eq!(amounts, ["6h", "7h", "7h 30m", "8h", "9h"]);
	assert!(options[2].target);
	assert_eq!(options.iter().filter(|o| o.target).count(), 1);
}

#[test]
fn the_strip_says_until_when() {
	let event = running_night();
	let format = time_format::TimeFormat::TwentyFourHour;
	assert_eq!(sleeping_title(&event, format), "Sleeping until 08:40");
}

#[test]
fn progress_counts_down_to_the_target_then_past_it() {
	let event = running_night();
	let progress = Progress::of(&event, at(7) + Duration::minutes(10)).unwrap();
	assert_eq!(progress.goal(), "1h 30m to go of your 8h target");
	assert!((progress.fraction() - 390.0 / 480.0).abs() < 1e-6);
	let progress = Progress::of(&event, at(9)).unwrap();
	assert_eq!(progress.goal(), "20m past your 8h target");
	assert_eq!(progress.fraction(), 1.0);
	assert_eq!(wake_relative(at(9), at(9)), "Passed");
	assert_eq!(
		wake_relative(at(9), at(8) + Duration::minutes(15)),
		"in 45m"
	);
}

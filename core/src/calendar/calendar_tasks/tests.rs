use super::*;
#[test]
fn a_kept_task_is_created_as_it_is_now_and_found_again_after_a_lost_answer() {
	use std::{cell::RefCell, rc::Rc};
	let settings = CalendarSettings {
		backlog_list: Some("tasks:backlog".into()),
		..Default::default()
	};
	let mut kept = apply(task(), &settings, &Change::Backlog(None), 0).unwrap();
	kept.completed = true;
	let notes = super::super::task_metadata::write(
		&kept.details.description,
		kept.details.task_data.as_ref().unwrap(),
	)
	.unwrap();
	for existing in [false, true] {
		let calls = Rc::new(RefCell::new(Vec::new()));
		let seen = calls.clone();
		let notes = notes.clone();
		let mut sent = kept.clone();
		api::with_transport(
			Box::new(move |method, url, body| {
				assert!(url.contains("/backlog/tasks"), "{url}");
				seen.borrow_mut().push(method.to_owned());
				if method == "GET" {
					let items = if existing {
						json!([{"id": "google", "title": "Old", "notes": notes}])
					} else {
						json!([])
					};
					return Ok(json!({ "items": items }).to_string());
				}
				let body: Value = serde_json::from_str(body.unwrap()).unwrap();
				assert_eq!(body["status"], "completed");
				assert_eq!(body["notes"], notes);
				Ok(json!({"id": "google"}).to_string())
			}),
			|| create_current("token", &mut sent, &settings).unwrap(),
		);
		assert_eq!(sent.id, "task:google");
		assert_eq!(sent.calendar_id, "tasks:backlog");
		let second = if existing { "PATCH" } else { "POST" };
		assert_eq!(*calls.borrow(), ["GET", second]);
	}
}

#[test]
fn scheduled_event_ids_keep_their_existing_hash() {
	assert_eq!(
		scheduled_id(42, "google-task"),
		"tt9766e69eebd29333b0988250eed80bb0"
	);
}

fn task() -> Event {
	let mut task = super::super::sample_snapshot().events.remove(0);
	task.id = "task:original".into();
	task.calendar_id = "tasks:inbox".into();
	task.all_day = true;
	task.start = super::super::at_clock(tb::UNDATED, 0, 0);
	task.end = task.start + Duration::days(1);
	task.details = Default::default();
	task.details.description = "Human notes".into();
	task.details
		.task_data
		.get_or_insert_with(|| crate::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline = Some(crate::calendar::deadline::parse_input("2030-11-04 17:00").unwrap());
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 123,
		metadata: tb::Metadata {
			deadline: Some(super::super::deadline::parse_input("2030-11-04 17:00").unwrap()),
			minutes: 45,
			projects: vec![7],
			labels: vec!["work".into()],
			..Default::default()
		},
	});
	task
}
#[test]
fn task_colors_survive_scheduling_and_clear_explicitly() {
	let settings = CalendarSettings::default();
	let colored = apply(task(), &settings, &Change::Color(Some("#123456".into())), 0).unwrap();
	// The same metadata is used in Google Tasks notes and Calendar events.
	let scheduled = apply(
		colored,
		&settings,
		&Change::Day(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap()),
		0,
	)
	.unwrap();
	let written = body(&scheduled).unwrap();
	assert_eq!(written["colorId"], "#123456");
	assert_eq!(
		read_data(&written["extendedProperties"])
			.unwrap()
			.metadata
			.color
			.as_deref(),
		Some("#123456")
	);
	let cleared = apply(scheduled, &settings, &Change::Color(None), 0).unwrap();
	assert_eq!(body(&cleared).unwrap()["colorId"], "");
	assert_eq!(
		cleared.display_color(&settings, &[]),
		settings.task_event_color()
	);
}

#[test]
fn a_patch_body_clears_the_other_time_form() {
	// An all-day task put into a time block is PATCHed to a timed event;
	// Google merges `start`, so a leftover `date` must be cleared.
	let mut timed = task();
	timed.start = super::super::at_clock(tb::UNDATED + Duration::days(1), 9, 0);
	timed.end = timed.start + Duration::minutes(30);
	timed.all_day = false;
	let timed = body(&timed).unwrap();
	for side in ["start", "end"] {
		assert!(timed[side]["dateTime"].is_string());
		assert!(timed[side].get("date").is_some_and(Value::is_null));
	}
	let all_day = body(&task()).unwrap();
	for side in ["start", "end"] {
		assert!(all_day[side]["date"].is_string());
		assert!(all_day[side].get("dateTime").is_some_and(Value::is_null));
		assert!(all_day[side].get("timeZone").is_some_and(Value::is_null));
	}
}

fn settings() -> CalendarSettings {
	CalendarSettings {
		app_calendar: Some("app".into()),
		inbox_list: Some("tasks:inbox".into()),
		..Default::default()
	}
}
#[test]
fn deadline_and_description_are_independent_and_round_trip_in_event_metadata() {
	let original = task();
	let expected = original
		.details
		.task_data
		.as_ref()
		.unwrap()
		.metadata
		.deadline;
	let prose = "DEADLINE: this is user text\nDUE: also user text\nPRIORITY: my notes";
	let edited = apply(original, &settings(), &Change::Description(prose.into()), 0).unwrap();
	assert_eq!(edited.details.description, prose);
	assert_eq!(super::super::deadline::get(&edited), expected);
	let body = body(&edited).unwrap();
	assert_eq!(body["description"], prose);
	let data = read_data(&body["extendedProperties"]).unwrap();
	assert_eq!(data.metadata.deadline, expected);
	let changed = apply(edited, &settings(), &Change::Deadline(None), 0).unwrap();
	assert_eq!(changed.details.description, prose);
	assert_eq!(super::super::deadline::get(&changed), None);
}

#[test]
fn assigning_any_day_creates_a_calendar_task_with_all_metadata() {
	let task = task();
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let saved = apply(task.clone(), &settings(), &Change::Day(day), 0).unwrap();
	assert!(saved.is_calendar_task());
	assert!(saved.task_ref().is_none());
	assert!(saved.all_day);
	assert_eq!(saved.calendar_id, "app");
	assert_eq!(saved.start.date_naive(), day);
	assert_eq!(saved.details.description, task.details.description);
	assert_eq!(saved.details.projects, [7]);
	assert_eq!(saved.details.labels, ["work"]);
	assert_eq!(saved.details.task_data.as_ref().unwrap().id, 123);
	assert_eq!(
		apply(task, &settings(), &Change::Day(day), 0).unwrap().id,
		saved.id
	);
}
#[test]
fn a_task_on_all_day_combined_stays_timed_and_shows_all_day_too() {
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let start = super::super::at_clock(day, 9, 0);
	let end = start + Duration::minutes(45);
	let combined = apply(
		task(),
		&settings(),
		&Change::Timed {
			start,
			end,
			all_day_combined: true,
		},
		0,
	)
	.unwrap();
	assert!(!combined.all_day);
	assert_eq!((combined.start, combined.end), (start, end));
	assert!(combined.all_day_combined() && combined.in_all_day_row());

	// A drag to another time keeps it combined.
	let later = start + Duration::hours(2);
	let dragged = apply(
		combined.clone(),
		&settings(),
		&Change::Time(later, later + Duration::minutes(45)),
		0,
	)
	.unwrap();
	assert!(dragged.all_day_combined());

	// Intraday turns it off; All-day leaves nothing to combine.
	let intraday = apply(
		combined.clone(),
		&settings(),
		&Change::Timed {
			start,
			end,
			all_day_combined: false,
		},
		0,
	)
	.unwrap();
	assert!(!intraday.all_day_combined() && !intraday.in_all_day_row());
	let only = apply(combined, &settings(), &Change::Day(day), 0).unwrap();
	assert!(only.all_day && !only.all_day_combined());
	assert!(!crate::timeblocking::metadata(&only).all_day_combined);
}

// Joining a block's series (or leaving a repeat behind) changes the task
// on other days, which the sync asked for when saving may not show yet.
#[test]
fn a_task_that_becomes_or_stops_being_a_series_is_noted_for_refresh() {
	let start = super::super::at_clock(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
	let one_off = apply(
		task(),
		&settings(),
		&Change::Time(start, start + Duration::minutes(45)),
		0,
	)
	.unwrap();
	let mut series = one_off.clone();
	series.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
	let noted = |original: &Event, saved: &Event| {
		super::super::series::take_noted();
		let mut saved = saved.clone();
		api::with_transport(Box::new(|_, _, _| Ok("{}".into())), || {
			persist("token", original, &mut saved, &settings()).unwrap()
		});
		super::super::series::take_noted()
			.into_iter()
			.map(|series| series.id)
			.collect::<Vec<_>>()
	};
	assert_eq!(noted(&one_off, &series), [series.id.clone()]);
	assert_eq!(noted(&series, &one_off), [series.id.clone()]);
	assert!(noted(&one_off, &one_off).is_empty());
}

#[test]
fn timed_tasks_write_native_recurrence_and_plain_notes() {
	let start = super::super::at_clock(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
	let mut saved = apply(
		task(),
		&settings(),
		&Change::Time(start, start + Duration::minutes(45)),
		0,
	)
	.unwrap();
	saved.details.recurrence = vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".into()];
	let body = body(&saved).unwrap();
	assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=MO");
	assert!(body["start"]["timeZone"].is_string());
	assert_eq!(body["summary"], saved.title);
	assert_eq!(body["description"], saved.details.description);
	assert_eq!(body["extendedProperties"]["private"]["ttProjects"], "[7]");
	assert!(
		body["extendedProperties"]["private"]
			.get("ttTask")
			.is_none()
	);
	assert_eq!(
		read_data(&body["extendedProperties"]).unwrap(),
		saved.details.task_data.unwrap()
	);
}
#[test]
fn a_task_repeats_from_its_own_day_or_from_today_when_it_has_none() {
	use crate::recurrence::{RepeatMode, Rule};
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let start = super::super::at_clock(day, 9, 0);
	let timed = apply(
		task(),
		&settings(),
		&Change::Time(start, start + Duration::minutes(45)),
		0,
	)
	.unwrap();
	let repeating = apply(timed, &settings(), &Change::Repeat(Rule::weekly(day)), 0).unwrap();
	assert_eq!(repeating.start, start);
	assert_eq!(
		repeating.details.recurrence,
		["RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO"]
	);
	assert_eq!(
		body(&repeating).unwrap()["recurrence"][0],
		"RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO"
	);
	let stopped = apply(repeating, &settings(), &Change::Repeat(Rule::never(day)), 0).unwrap();
	assert!(stopped.details.recurrence.is_empty());
	assert!(!stopped.is_recurring());

	let _now = crate::clock::freeze(super::super::at_clock(day, 12, 0).to_utc());
	let mut daily = Rule::never(day);
	daily.apply_action(crate::recurrence::Action::Repeat(RepeatMode::Daily), day);
	let undated = apply(task(), &settings(), &Change::Repeat(daily), 0).unwrap();
	assert!(undated.is_calendar_task() && undated.all_day);
	assert_eq!(undated.start.date_naive(), day);
	assert_eq!(undated.details.recurrence, ["RRULE:FREQ=DAILY;INTERVAL=1"]);
}

#[test]
fn a_task_without_an_estimate_takes_the_default_duration_into_a_block() {
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let start = super::super::at_clock(day, 9, 0);
	let mut settings = settings();
	settings.default_task_minutes = 15;
	for (estimate, expected) in [(0, 15), (45, 45)] {
		let mut task = task();
		task.details.task_data.as_mut().unwrap().metadata.minutes = estimate;
		let change = Change::Block("app/block".into(), start, start + Duration::hours(1));
		let placed = apply(task, &settings, &change, 0).unwrap();
		assert_eq!((placed.end - placed.start).num_minutes(), expected);
		// It is laid out that long without being given an estimate.
		assert_eq!(tb::membership::task_minutes(&placed), expected);
		assert_eq!(tb::metadata(&placed).minutes, estimate);
	}
}

#[test]
fn an_occurrence_or_a_task_in_a_block_takes_no_repeat_of_its_own() {
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let rule = crate::recurrence::Rule::weekly(day);
	let mut occurrence = apply(task(), &settings(), &Change::Day(day), 0).unwrap();
	occurrence.details.recurring_event_id = Some("series".into());
	assert!(apply(occurrence, &settings(), &Change::Repeat(rule.clone()), 0).is_err());
	let start = super::super::at_clock(day, 9, 0);
	let planned = apply(
		task(),
		&settings(),
		&Change::Block("app/block".into(), start, start + Duration::hours(1)),
		0,
	)
	.unwrap();
	assert!(apply(planned, &settings(), &Change::Repeat(rule), 0).is_err());
}

#[test]
fn joining_after_midnight_anchors_the_repeat_rule_to_the_blocks_start() {
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let from = super::super::at_clock(day, 23, 0);
	let start = from + Duration::minutes(90);
	let placed = apply(
		task(),
		&settings(),
		&Change::Time(start, start + Duration::minutes(45)),
		0,
	)
	.unwrap();
	let joined = apply(
		placed,
		&settings(),
		&Change::JoinBlockSeries {
			calendar: "app".into(),
			series: "block".into(),
			from,
		},
		0,
	)
	.unwrap();
	assert_eq!(joined.start, from);
	assert_eq!(joined.end, from + Duration::minutes(45));
	assert_eq!(tb::metadata(&joined).minutes, 45);
}

#[test]
fn joining_a_block_series_links_the_task_until_it_leaves_the_block() {
	let start = super::super::at_clock(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
	let end = start + Duration::minutes(45);
	let placed = apply(
		task(),
		&settings(),
		&Change::Block("app/b_1".into(), start, end),
		0,
	)
	.unwrap();
	let join = Change::JoinBlockSeries {
		calendar: "app".into(),
		series: "b".into(),
		from: start,
	};
	let joined = apply(placed, &settings(), &join, 0).unwrap();
	let meta = tb::metadata(&joined);
	assert_eq!(meta.block_series.as_deref(), Some("app/b"));
	assert_eq!(meta.block.as_deref(), Some("app/b_1"));
	// Google's rule is read while sending, so a queued edit sent before
	// then must not clear it with the empty local copy.
	assert!(body(&joined).unwrap().get("recurrence").is_none());
	let reflowed = apply(joined.clone(), &settings(), &Change::Reflow(start, end), 0).unwrap();
	assert_eq!(
		tb::metadata(&reflowed).block_series.as_deref(),
		Some("app/b")
	);
	let mut repeating = joined.clone();
	repeating.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
	assert_eq!(
		body(&repeating).unwrap()["recurrence"][0],
		"RRULE:FREQ=DAILY"
	);
	for change in [
		Change::Unassign,
		Change::Time(start, end),
		Change::Block("app/other".into(), start, end),
	] {
		let moved = apply(joined.clone(), &settings(), &change, 0).unwrap();
		assert_eq!(tb::metadata(&moved).block_series, None, "{change:?}");
	}
}
#[test]
fn occurrence_updates_do_not_rewrite_series_rules() {
	let mut saved = task();
	saved.details.recurring_event_id = Some("series".into());
	saved.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
	assert!(body(&saved).unwrap().get("recurrence").is_none());
}
#[test]
fn metadata_chunks_preserve_large_unicode_and_reject_missing_chunks() {
	let mut saved = task();
	saved.details.task_data.as_mut().unwrap().metadata.labels = vec!["🌈".repeat(1500)];
	let body = body(&saved).unwrap();
	let mut p = body["extendedProperties"].clone();
	assert_eq!(read_data(&p).unwrap(), saved.details.task_data.unwrap());
	for (key, value) in p["private"].as_object().unwrap() {
		if key.starts_with("ttData") {
			assert!(value.as_str().unwrap().len() <= 900);
		}
	}
	p["private"].as_object_mut().unwrap().remove("ttData1");
	assert!(read_data(&p).is_err());
}
#[test]
fn unslotting_retains_calendar_ownership_and_only_clearing_the_day_returns_to_tasks() {
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let start = super::super::at_clock(day, 9, 0);
	let scheduled = apply(
		task(),
		&settings(),
		&Change::Time(start, start + Duration::minutes(45)),
		0,
	)
	.unwrap();
	let day_only = apply(scheduled.clone(), &settings(), &Change::Unassign, 0).unwrap();
	assert!(day_only.is_calendar_task());
	assert!(day_only.all_day);
	assert_eq!(day_only.id, scheduled.id);
	let inbox = apply(scheduled, &settings(), &Change::Inbox, 0).unwrap();
	assert!(inbox.task_ref().is_some());
	assert_eq!(inbox.start.date_naive(), tb::UNDATED);
	assert_eq!(inbox.details.task_data.unwrap().id, 123);
}
#[test]
fn calendar_task_labels_projects_and_notes_share_one_calendar_body() {
	let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let mut task = apply(task(), &settings(), &Change::Day(day), 0).unwrap();
	for change in [
		Change::Projects(vec![42]),
		Change::Labels(vec!["new".into()]),
		Change::Description("Updated notes".into()),
	] {
		task = apply(task, &settings(), &change, 0).unwrap();
	}
	let body = body(&task).unwrap();
	assert_eq!(body["extendedProperties"]["private"]["ttProjects"], "[42]");
	assert_eq!(
		body["extendedProperties"]["private"]["ttLabels"],
		"[\"new\"]"
	);
	assert!(
		body["description"]
			.as_str()
			.unwrap()
			.contains("Updated notes")
	);
	assert!(super::super::deadline::get(&task).is_some());
}

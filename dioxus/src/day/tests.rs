use super::*;
use chrono::TimeZone;
use zenosyne_core::calendar::Calendar;
use zenosyne_core::task_db::TaskData;
use zenosyne_core::task_input;
use zenosyne_core::timeblocking::Metadata;

fn day() -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()
}

fn at(hour: u32, minute: u32) -> DateTime<Local> {
	Local
		.from_local_datetime(&day().and_hms_opt(hour, minute, 0).unwrap())
		.single()
		.unwrap()
}

fn calendar(id: &str, name: &str) -> Calendar {
	Calendar {
		id: id.to_owned(),
		name: name.to_owned(),
		color: calendar::colors::DEFAULT_EVENT,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	}
}

fn event(
	id: &str,
	calendar_id: &str,
	title: &str,
	start: DateTime<Local>,
	end: DateTime<Local>,
) -> Event {
	Event::new(
		id.to_owned(),
		calendar_id.to_owned(),
		title.to_owned(),
		start,
		end,
	)
}

fn task(
	id: &str,
	title: &str,
	block: Option<&str>,
	order: i64,
	minutes: u32,
	completed: bool,
) -> Event {
	let mut event = event(
		&ids::event_id(id),
		"tasks:work",
		title,
		at(0, 0),
		at(0, 0) + Duration::days(1),
	);
	event.all_day = true;
	event.completed = completed;
	event.details.task_data = Some(TaskData {
		id: order,
		metadata: Metadata {
			block: block.map(str::to_owned),
			minutes,
			order,
			ignored: false,
			projects: Vec::new(),
			labels: Vec::new(),
			priority: None,
			location: None,
			..Metadata::default()
		},
	});
	event
}

fn settings() -> CalendarSettings {
	CalendarSettings {
		app_calendar: Some("blocks".into()),
		..CalendarSettings::default()
	}
}

fn snapshot(events: Vec<Event>) -> Snapshot {
	Snapshot {
		revision: 0,
		calendars: vec![calendar("blocks", "Focus"), calendar("tasks:work", "Work")],
		events,
		day: day(),
		fetched_at: at(10, 0),
		notice: None,
	}
}

#[test]
fn a_search_narrows_what_is_drawn_and_keeps_a_block_for_its_matching_task() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let inside = task("a", "Write report", Some("blocks/b1"), 1, 45, false);
	let lunch = event("l", "blocks", "Lunch", at(12, 0), at(13, 0));
	let snapshot = snapshot(vec![block, inside, lunch]);
	let search = Search {
		query: "report".to_owned(),
		..Search::default()
	};

	let filtered = filter_snapshot(&snapshot, &search, &settings());

	let titles: Vec<&str> = filtered.events.iter().map(|e| e.title.as_str()).collect();
	assert_eq!(titles, ["Deep work", "Write report"]);
	// The search being off changes nothing.
	let everything = filter_snapshot(&snapshot, &Search::default(), &settings());
	assert_eq!(everything.events.len(), 3);
}

#[test]
fn quick_add_takes_the_keywords_out_of_the_title() {
	let today = day();
	let task = task_input::quick_task(
		"Pay rent tomorrow p1 @bills ~30m",
		today,
		&ProjectsSettings::default(),
	);
	assert_eq!(task.due, today.succ_opt());
	assert_eq!(task.metadata.priority, Some(tb::Priority::P1));
	assert_eq!(task.metadata.minutes, 30);
	assert_eq!(task.metadata.labels, ["bills"]);
	assert_eq!(task.title.trim(), "Pay rent");
}

#[test]
fn a_new_event_needs_a_title_and_to_end_after_it_starts() {
	let new = |title: &str, start: &str, end: &str| NewEvent {
		color_input: String::new(),
		title: title.to_owned(),
		description: String::new(),
		date: "2026-11-04".to_owned(),
		end_date: String::new(),
		start: start.to_owned(),
		end: end.to_owned(),
		all_day: false,
		combined: false,
		extras: Extras::default(),
	};
	assert!(new(" ", "09:00", "10:00").range().is_err());
	assert!(new("Call", "10:00", "10:00").range().is_err());
	let (start, end) = new("Call", "09:00", "10:30").range().unwrap();
	assert_eq!((end - start).num_minutes(), 90);
	// An end before the start runs past midnight, as it does for tasks.
	let (start, end) = new("Late", "23:00", "01:00").range().unwrap();
	assert_eq!((end - start).num_minutes(), 120);
}

#[test]
fn a_new_event_can_cover_whole_days_or_run_over_several() {
	let new = |end_date: &str, all_day: bool| NewEvent {
		color_input: String::new(),
		title: "Trip".to_owned(),
		description: String::new(),
		date: "2026-11-04".to_owned(),
		end_date: end_date.to_owned(),
		start: "09:00".to_owned(),
		end: "17:00".to_owned(),
		all_day,
		combined: false,
		extras: Extras::default(),
	};
	let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
	// One day: Google's end is the following midnight.
	let (start, end) = new("", true).range().unwrap();
	assert_eq!((start.date_naive(), end.date_naive()), (day(4), day(5)));
	assert_eq!((start.hour(), end.hour()), (0, 0));
	// The end date is the last day covered.
	let (start, end) = new("2026-11-06", true).range().unwrap();
	assert_eq!((start.date_naive(), end.date_naive()), (day(4), day(7)));
	// A timed event can end on a later day.
	let (start, end) = new("2026-11-06", false).range().unwrap();
	assert_eq!(
		(start.hour(), end.date_naive(), end.hour()),
		(9, day(6), 17)
	);
	assert!(new("2026-11-03", true).range().is_err());
}

#[test]
fn the_agenda_lists_each_day_and_leaves_block_tasks_to_their_block() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let inside = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let loose = task("b", "Review", None, 2, 20, false);
	let snapshot = snapshot(vec![block, inside, loose]);
	let next = day().succ_opt().unwrap();

	let days = agenda(&snapshot, &[day(), next], &settings());

	assert_eq!(days.len(), 2);
	let titles: Vec<&str> = days[0]
		.1
		.iter()
		.map(|row| row.event.title.as_str())
		.collect();
	// All-day items come first.
	assert_eq!(titles, ["Review", "Deep work"]);
	assert_eq!(days[0].1[0].time, "All-day");
	assert!(days[1].1.is_empty());
}

#[test]
fn a_task_row_knows_when_it_is_overdue() {
	let mut late = task("d", "Late", None, 4, 30, false);
	late.start = at(0, 0) - Duration::days(400);
	late.end = late.start + Duration::days(1);
	late.details.description = "".into();
	late.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline = Some(
		zenosyne_core::calendar::deadline::parse_input(&format!("{}", late.start.date_naive()))
			.unwrap(),
	);
	let model = build_model(&snapshot(vec![late]), &settings());
	assert!(model.task_groups[0].tasks[0].overdue);
	assert!(!model.task_groups[0].tasks[0].inbox);
}

#[test]
fn every_theme_survives_being_saved_and_anything_else_follows_the_system() {
	for theme in Theme::ALL {
		assert_eq!(Theme::parse(&format!("{}\n", theme.name())), theme);
	}
	assert_eq!(Theme::parse("sakura"), Theme::System);
}

#[test]
fn the_summary_counts_unfinished_tasks_and_those_without_a_slot() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let slotted = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let unslotted = task("b", "Review", None, 2, 30, false);
	let finished = task("c", "Filed", None, 3, 30, true);
	let mut late = task("d", "Late", None, 4, 30, false);
	late.start = at(0, 0) - Duration::days(400);
	late.end = late.start + Duration::days(1);
	late.details.description = "".into();
	late.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline = Some(
		zenosyne_core::calendar::deadline::parse_input(&format!("{}", late.start.date_naive()))
			.unwrap(),
	);
	let snapshot = snapshot(vec![block, slotted, unslotted, finished, late]);

	let summary = build_model(&snapshot, &settings()).summary;

	// The fixture day has gone by, so its two open tasks are unfinished,
	// as is the one past its deadline. The finished one is not.
	assert_eq!(summary.unfinished, 3);
	assert_eq!(summary.inbox, 0);
	// The date-only open task still needs a slot on the fixture day.
	assert_eq!(summary.unslotted, 1);
	assert!(summary.needs_attention());
}

#[test]
fn the_summary_separates_today_unslotted_tasks_from_unfinished_tasks() {
	let today = zenosyne_core::clock::now().date_naive();
	let mut open = task("open", "Open", None, 1, 30, false);
	open.start = calendar::at_clock(today, 0, 0);
	open.end = open.start + Duration::days(1);
	let mut late = open.clone();
	late.id = "task:late".into();
	late.details.description = "".into();
	late.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline = Some(
		zenosyne_core::calendar::deadline::parse_input(&format!(
			"{} 00:00",
			today.pred_opt().unwrap()
		))
		.unwrap(),
	);
	let mut finished = open.clone();
	finished.id = "task:finished".into();
	finished.completed = true;
	let mut snapshot = snapshot(vec![open, late, finished]);
	snapshot.day = today;

	let summary = day_summary(&snapshot, &snapshot.events, &settings());

	assert_eq!(summary.unslotted, 1);
	assert_eq!(summary.unfinished, 1);
}

#[test]
fn an_event_is_drawn_in_its_calendars_custom_color() {
	let custom = zenosyne_core::hex::parse("#123456").unwrap();
	let mut settings = settings();
	settings
		.calendar_colors
		.insert("cal".to_owned(), custom.into());
	let snapshot = snapshot(vec![event("e", "cal", "Lunch", at(12, 0), at(13, 0))]);

	assert_eq!(build_model(&snapshot, &settings).timed[0].color, custom);
}

#[test]
fn a_block_lists_every_assigned_task_in_planned_order() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let first = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let second = task("b", "Review", Some("blocks/b1"), 2, 70, true);
	let loose = task("c", "Inbox zero", None, 3, 20, false);
	let snapshot = snapshot(vec![block, first, second, loose]);
	let model = build_model(&snapshot, &settings());

	assert_eq!(model.blocks.len(), 1);
	let block = &model.blocks[0];
	assert_eq!(block.tasks.len(), 2);
	assert_eq!(
		block
			.tasks
			.iter()
			.map(|task| task.event.title.as_str())
			.collect::<Vec<_>>(),
		vec!["Write", "Review"]
	);
	assert_eq!(block.planned_minutes, 115);
	assert_eq!(block.capacity_minutes, 120);
	assert_eq!(block.tasks[0].list_name, "Work");
	assert!(!model.tasks_hidden);
}

#[test]
fn month_previews_count_every_entry_but_only_build_two_rows() {
	let block = event("block", "blocks", "Focus", at(9, 0), at(11, 0));
	let assigned = task("assigned", "In block", Some("blocks/block"), 1, 30, false);
	let mut events = vec![block, assigned];
	for hour in 12..16 {
		events.push(event(
			&format!("meeting-{hour}"),
			"work",
			"Meeting",
			at(hour, 0),
			at(hour + 1, 0),
		));
	}
	let snapshot = snapshot(events);
	let dates = [day(), day() + Duration::days(1)];
	let preview = month_previews(&snapshot, &dates, &settings());
	let full = agenda(&snapshot, &dates, &settings());
	assert_eq!(preview[0].1.total, 5);
	assert_eq!(preview[0].1.rows.len(), 2);
	for (shown, expected) in preview[0].1.rows.iter().zip(&full[0].1) {
		assert_eq!(shown.event, expected.event);
		assert_eq!(shown.color, expected.color);
		assert!(shown.time.is_empty());
	}
	assert_eq!(preview[1].1.total, 0);
	assert!(preview[1].1.rows.is_empty());
}

#[test]
fn a_task_repeating_with_a_block_sits_in_that_days_occurrence() {
	let mut block = event("b_1", "blocks", "Deep work", at(9, 0), at(11, 0));
	block.details.recurring_event_id = Some("b".into());
	// Moved from the day before: its tasks of that day come with it.
	block.details.original_start = Some(at(9, 0) - Duration::days(1));
	let repeating = |id: &str, original| {
		let mut task = event(id, "blocks", "Inbox zero", at(9, 0), at(9, 30));
		task.details.recurring_event_id = Some("t".into());
		task.details.original_start = Some(original);
		task.details.task_data = Some(TaskData {
			id: 100,
			metadata: Metadata {
				block_series: Some("blocks/b".into()),
				// Google copies the first day's key to every occurrence.
				block: Some("blocks/elsewhere".into()),
				minutes: 30,
				..Metadata::default()
			},
		});
		task
	};
	let yesterdays = repeating("t_1", at(9, 0) - Duration::days(1));
	let todays = repeating("t_2", at(9, 0));
	let snapshot = snapshot(vec![block, yesterdays, todays.clone()]);
	let model = build_model(&snapshot, &settings());
	let ids: Vec<_> = model.blocks[0]
		.tasks
		.iter()
		.map(|task| task.event.id.as_str())
		.collect();
	assert_eq!(ids, ["t_1"]);
	assert!(!model.timed.iter().any(|timed| timed.event.id == "t_1"));
	// Neither is offered to a block again.
	assert!(assignable_tasks(&snapshot.events).is_empty());
	assert!(tb::is_follower(&todays));
}

#[test]
fn every_task_is_listed_but_block_tasks_are_not_drawn_twice() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let assigned = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let standalone = task("b", "Inbox zero", None, 2, 20, false);
	let snapshot = snapshot(vec![block, assigned, standalone]);
	let model = build_model(&snapshot, &settings());

	let titles: Vec<_> = model
		.task_groups
		.iter()
		.flat_map(|group| group.tasks.iter().map(|task| task.event.title.as_str()))
		.collect();
	assert!(titles.contains(&"Write"));
	assert!(titles.contains(&"Inbox zero"));

	let grid_titles: Vec<_> = model
		.timed
		.iter()
		.map(|event| event.title.as_str())
		.collect();
	assert!(grid_titles.contains(&"Deep work"));
	assert!(!grid_titles.contains(&"Write"));
}

#[test]
fn all_day_events_and_tasks_stay_out_of_the_timed_grid() {
	let mut all_day = event(
		"offsite",
		"work",
		"Offsite",
		at(0, 0),
		at(0, 0) + Duration::days(1),
	);
	all_day.all_day = true;
	let task = task("a", "Write", None, 1, 45, false);
	let snapshot = Snapshot {
		revision: 0,
		calendars: vec![
			calendar("work", "Work"),
			calendar("tasks:work", "Work tasks"),
		],
		events: vec![all_day, task],
		day: day(),
		fetched_at: at(10, 0),
		notice: None,
	};
	let model = build_model(&snapshot, &settings());

	let titles: Vec<_> = model
		.all_day
		.iter()
		.map(|event| event.title.as_str())
		.collect();
	assert_eq!(titles, ["Offsite", "Write"]);
	assert!(model.timed.is_empty());
	assert_eq!(model.task_groups[0].tasks[0].event.title, "Write");
}

#[test]
fn combined_task_appears_all_day_and_at_its_scheduled_time() {
	let mut task = task("a", "Write", None, 1, 45, false);
	task.all_day = false;
	task.start = at(9, 0);
	task.end = at(9, 45);
	let metadata = &mut task.details.task_data.as_mut().unwrap().metadata;
	metadata.all_day_combined = true;
	metadata.deadline = Some(calendar::deadline::parse_input("2026-10-26 12:00").unwrap());
	let snapshot = snapshot(vec![task]);
	let model = build_model(&snapshot, &settings());
	assert_eq!(model.all_day.len(), 1);
	assert_eq!(model.all_day[0].id, snapshot.events[0].id);
	assert_eq!(model.timed.len(), 2);
	assert_eq!(model.timed[0].event.id, snapshot.events[0].id);
	assert!(calendar::deadline::is_marker(&model.timed[1].event));
}

#[test]
fn opening_all_day_events_keeps_their_date_with_a_later_day_boundary() {
	let settings = CalendarSettings {
		day_end_hour: 3,
		..settings()
	};
	let mut event = event(
		"offsite",
		"work",
		"Offsite",
		at(0, 0),
		at(0, 0) + Duration::days(1),
	);
	event.all_day = true;
	assert_eq!(event_day(&event, &settings), day());
	event.all_day = false;
	assert_eq!(event_day(&event, &settings), day().pred_opt().unwrap());
	event.start = at(3, 0);
	assert_eq!(event_day(&event, &settings), day());
}

#[test]
fn hidden_events_leave_mobile_grids_agendas_and_month_previews() {
	let timed = event("hidden-timed", "work", "Hidden timed", at(9, 0), at(10, 0));
	let all_day = Event {
		all_day: true,
		..event(
			"hidden-all-day",
			"work",
			"Hidden all day",
			at(0, 0),
			at(0, 0) + Duration::days(1),
		)
	};
	let mut snapshot = snapshot(vec![timed, all_day]);
	let settings = settings();
	let before = build_model(&snapshot, &settings);
	assert_eq!(before.timed.len(), 1);
	assert_eq!(before.all_day.len(), 1);
	for event in &mut snapshot.events {
		event.details.hidden = true;
	}
	let hidden = build_model(&snapshot, &settings);
	assert!(hidden.timed.is_empty());
	assert!(hidden.all_day.is_empty());
	assert!(
		agenda(&snapshot, &[snapshot.day], &settings)[0]
			.1
			.is_empty()
	);
	assert_eq!(
		month_previews(&snapshot, &[snapshot.day], &settings)[0]
			.1
			.total,
		0
	);
}

#[test]
fn all_day_events_in_a_shared_snapshot_belong_only_to_their_calendar_dates() {
	let first = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
	let at = |offset, hour| calendar::at_clock(first + Duration::days(offset), hour, 0);
	let all_day = |id, start, end| Event {
		all_day: true,
		..event(id, "work", id, at(start, 0), at(end, 0))
	};
	let mut snapshot = snapshot(vec![
		all_day("17th only", 0, 1),
		all_day("18th only", 1, 2),
		all_day("19th only", 2, 3),
		all_day("Spanning", -1, 2),
		all_day("Already ended", -1, 0),
		all_day("Hidden", 0, 3),
		task("task", "Untimed task", None, 1, 30, false),
	]);
	snapshot.events[5].calendar_id = "hidden".into();
	for hour in [0, 3] {
		let settings = CalendarSettings {
			day_end_hour: hour,
			disabled: vec!["hidden".into()],
			..settings()
		};
		for (offset, expected) in [
			(0, vec!["17th only", "Spanning"]),
			(1, vec!["18th only", "Spanning"]),
			(2, vec!["19th only"]),
			(3, vec![]),
		] {
			snapshot.day = first + Duration::days(offset);
			let model = build_model(&snapshot, &settings);
			let mut titles: Vec<_> = model
				.all_day
				.iter()
				.map(|event| event.title.as_str())
				.collect();
			titles.sort();
			assert_eq!(titles, expected, "date={}, boundary={hour}", snapshot.day);
		}
	}
}

#[test]
fn day_grid_bounds_follow_local_clock_boundaries_across_daylight_saving() {
	// Run in a DST-observing TZ as well as UTC. Each endpoint must use
	// that date's offset, including a non-midnight planning boundary.
	for (year, month, day) in [(2026, 11, 1), (2027, 3, 14)] {
		let transition = NaiveDate::from_ymd_opt(year, month, day).unwrap();
		for day in [transition.pred_opt().unwrap(), transition] {
			for hour in [0, 3] {
				let (start, end) = view_bounds(day, hour);
				assert_eq!(start, calendar::at_clock(day, hour, 0));
				assert_eq!(end, calendar::at_clock(day.succ_opt().unwrap(), hour, 0));
				let snapshot = Snapshot {
					day,
					..snapshot(vec![event(
						"last half hour",
						"work",
						"Last half hour",
						calendar::at_clock(day.succ_opt().unwrap(), hour, 0)
							- Duration::minutes(30),
						calendar::at_clock(day.succ_opt().unwrap(), hour, 0),
					)])
				};
				let model = build_model(
					&snapshot,
					&CalendarSettings {
						day_end_hour: hour,
						..settings()
					},
				);
				assert_eq!(
					model.timed.len(),
					1,
					"last event missing on {day}, boundary={hour}"
				);
			}
		}
	}
}

#[test]
fn hidden_calendars_are_left_out_but_assigned_tasks_still_reach_the_block() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let assigned = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let snapshot = snapshot(vec![block, assigned]);
	let mut settings = settings();
	settings.disabled.push("blocks".into());
	let model = build_model(&snapshot, &settings);

	assert!(model.blocks.is_empty());
	assert!(model.timed.is_empty());
	// Tasks remain because the Google Tasks source itself is still on.
	assert_eq!(model.task_groups[0].tasks.len(), 1);
	assert!(model.task_groups[0].tasks[0].block.is_none());
}

#[test]
fn overnight_events_keep_their_full_interval_for_gestures_on_both_days() {
	for hour in [0, 3] {
		let settings = CalendarSettings {
			day_end_hour: hour,
			..settings()
		};
		let next = day().succ_opt().unwrap();
		let boundary = calendar::at_clock(next, hour, 0);
		let event = event(
			"overnight",
			"work",
			"Overnight",
			boundary - Duration::hours(1),
			boundary + Duration::hours(1),
		);
		for (on, shown, scheduled) in [
			(day(), (1380, 1440), (1380, 1500)),
			(next, (0, 60), (-60, 60)),
		] {
			let mut snapshot = snapshot(vec![event.clone()]);
			snapshot.day = on;
			let model = build_model(&snapshot, &settings);
			let timed = &model.timed[0];
			assert_eq!((timed.start_min, timed.end_min), shown);
			assert_eq!(
				(timed.scheduled_start_min, timed.scheduled_end_min),
				scheduled
			);
		}
	}
}

#[test]
fn a_task_spilling_into_the_next_day_is_not_hidden_by_an_off_day_block() {
	for hour in [0, 3] {
		for calendar_task in [false, true] {
			let settings = CalendarSettings {
				day_end_hour: hour,
				..settings()
			};
			let next = day().succ_opt().unwrap();
			let boundary = calendar::at_clock(next, hour, 0);
			let block = event(
				"b1",
				"blocks",
				"Deep work",
				boundary - Duration::minutes(30),
				boundary,
			);
			let mut assigned = task("a", "Write", Some("blocks/b1"), 1, 60, false);
			assigned.all_day = false;
			assigned.start = boundary - Duration::minutes(15);
			assigned.end = boundary + Duration::minutes(45);
			if calendar_task {
				assigned.id = "calendar-task".into();
				assigned.calendar_id = "blocks".into();
			}
			let mut snapshot = snapshot(vec![block.clone(), assigned.clone()]);
			assert_eq!(
				build_model(&snapshot, &settings)
					.timed
					.iter()
					.map(|e| e.event.id.as_str())
					.collect::<Vec<_>>(),
				[block.id.as_str()]
			);
			snapshot.day = next;
			let model = build_model(&snapshot, &settings);
			assert_eq!(
				model
					.timed
					.iter()
					.map(|e| e.event.id.as_str())
					.collect::<Vec<_>>(),
				[assigned.id.as_str()]
			);
			assert_eq!((model.timed[0].start_min, model.timed[0].end_min), (0, 45));
		}
	}
}

#[test]
fn a_hidden_block_does_not_swallow_its_timed_task() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let mut assigned = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	assigned.all_day = false;
	assigned.start = at(9, 0);
	assigned.end = at(9, 45);
	let snapshot = snapshot(vec![block, assigned]);
	let mut settings = settings();
	settings.disabled.push("blocks".into());
	let model = build_model(&snapshot, &settings);

	assert!(model.blocks.is_empty());
	assert_eq!(model.timed.len(), 1);
	assert_eq!(model.timed[0].event.title, "Write");
}

#[test]
fn hiding_tasks_keeps_the_tasks_inside_a_block_popup() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let assigned = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let snapshot = snapshot(vec![block, assigned]);
	let mut settings = settings();
	settings.show_tasks = false;
	let model = build_model(&snapshot, &settings);

	assert!(model.tasks_hidden);
	assert!(model.task_groups.is_empty());
	assert_eq!(model.blocks[0].tasks.len(), 1);
	assert_eq!(model.blocks[0].tasks[0].event.title, "Write");
}

#[test]
fn hiding_a_task_list_removes_only_that_list_from_the_rail() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let assigned = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let list = assigned.calendar_id.clone();
	let mut other = task("b", "Call", None, 2, 10, false);
	other.calendar_id = "tasks:home".into();
	let snapshot = snapshot(vec![block, assigned, other]);
	let mut settings = settings();
	settings.disabled.push(list);
	let model = build_model(&snapshot, &settings);

	assert!(!model.tasks_hidden);
	assert_eq!(model.task_groups.len(), 1);
	assert_eq!(model.task_groups[0].list_id, "tasks:home");
	assert_eq!(model.blocks[0].tasks.len(), 1);
}

#[test]
fn hiding_a_zenosyne_kind_leaves_the_calendar_alone() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let meeting = event("m1", "work", "Standup", at(12, 0), at(12, 30));
	let snapshot = snapshot(vec![block, meeting]);
	let mut settings = settings();
	settings
		.disabled
		.push(ZenosyneSource::TimeBlocks.id().into());
	let model = build_model(&snapshot, &settings);

	assert!(model.blocks.is_empty());
	assert_eq!(model.timed.len(), 1);
	assert_eq!(model.timed[0].event.title, "Standup");
}

#[test]
fn source_sections_match_the_calendars_menu() {
	let sources = vec![
		calendar("work", "Work"),
		calendar("blocks", "Focus"),
		calendar("tasks:home", "Home"),
		calendar(calendar::sleep::SOURCE_ID, "Sleep"),
	];
	let mut settings = settings();
	settings.disabled.push("work".into());
	settings.disabled.push(ZenosyneSource::Habits.id().into());
	let sections = source_sections(&sources, &settings);

	let names =
		|rows: &[SourceRow]| -> Vec<String> { rows.iter().map(|row| row.name.clone()).collect() };
	assert_eq!(sections[0].0, "Google Calendars");
	assert_eq!(names(&sections[0].1), ["Work"]);
	assert!(!sections[0].1[0].enabled);
	assert_eq!(sections[1].0, "Google Task Lists");
	assert_eq!(names(&sections[1].1), ["Home"]);
	assert!(sections[1].1[0].enabled);
	assert_eq!(sections[2].0, "Zenosyne");
	assert_eq!(
		names(&sections[2].1),
		["Tasks", "Time Blocks", "Habits", "Sleep"]
	);
	assert!(!sections[2].1[2].enabled);
	assert!(sections[2].1[3].enabled);
}

#[test]
fn a_plain_event_on_the_app_calendar_is_drawn_as_a_time_block() {
	let block = event("b1", "scheduled", "Write", at(9, 0), at(9, 45));
	let snapshot = Snapshot {
		revision: 0,
		calendars: vec![
			calendar("scheduled", "Zenosyne"),
			calendar("tasks:work", "Work"),
		],
		events: vec![block],
		day: day(),
		fetched_at: at(10, 0),
		notice: None,
	};
	let settings = CalendarSettings {
		app_calendar: Some("scheduled".into()),
		..CalendarSettings::default()
	};
	let model = build_model(&snapshot, &settings);
	assert_eq!(model.blocks.len(), 1);
	assert_eq!(model.blocks[0].event.title, "Write");
}

#[test]
fn habits_on_the_app_calendar_are_not_time_blocks() {
	for linked in [false, true] {
		let mut habit = event("run", "scheduled", "Run", at(9, 0), at(10, 0));
		habit.details.habit = !linked;
		habit.details.habit_id = linked.then(|| "run".into());
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![calendar("scheduled", "Zenosyne")],
			events: vec![habit],
			day: day(),
			fetched_at: at(10, 0),
			notice: None,
		};
		let settings = CalendarSettings {
			app_calendar: Some("scheduled".into()),
			..CalendarSettings::default()
		};
		let model = build_model(&snapshot, &settings);
		assert!(model.blocks.is_empty());
		assert_eq!(model.timed.len(), 1);
		assert!(!model.timed[0].time_block);
	}
}

#[test]
fn minutes_follow_the_end_of_day_boundary() {
	assert_eq!(minutes_into_day(at(9, 30), day(), 0), 570);
	assert_eq!(minutes_into_day(at(9, 30), day(), 3 * 60), 390);
	// 1am on the next calendar date is still late night on this day.
	let late = at(1, 0) + Duration::days(1);
	assert_eq!(minutes_into_day(late, day(), 3 * 60), 22 * 60);
	assert_eq!(hour_at(3, 0), 3);
	assert_eq!(hour_at(3, 23), 2);
}

#[test]
fn overlapping_events_share_columns() {
	let a = event("a", "work", "A", at(9, 0), at(10, 0));
	let b = event("b", "work", "B", at(9, 30), at(10, 30));
	let snapshot = Snapshot {
		revision: 0,
		calendars: vec![calendar("work", "Work")],
		events: vec![a, b],
		day: day(),
		fetched_at: at(10, 0),
		notice: None,
	};
	let model = build_model(&snapshot, &settings());
	assert_eq!(model.timed.len(), 2);
	assert_eq!(model.timed[0].columns, 2);
	assert_eq!(model.timed[1].columns, 2);
	assert_ne!(model.timed[0].column, model.timed[1].column);
}

#[test]
fn calendar_order_controls_the_left_to_right_overlap_columns() {
	let mut snapshot = Snapshot {
		revision: 0,
		calendars: vec![calendar("work", "Work"), calendar("personal", "Personal")],
		events: vec![
			event("a", "work", "A", at(9, 0), at(10, 0)),
			event("b", "personal", "B", at(9, 0), at(10, 0)),
		],
		day: day(),
		fetched_at: at(10, 0),
		notice: None,
	};
	let mut settings = settings();
	for (first, second) in [("work", "personal"), ("personal", "work")] {
		settings.source_order = vec![first.into(), second.into()];
		let model = build_model(&snapshot, &settings);
		let left = model
			.timed
			.iter()
			.find(|item| item.event.calendar_id == first)
			.unwrap();
		let right = model
			.timed
			.iter()
			.find(|item| item.event.calendar_id == second)
			.unwrap();
		assert!(left.column < right.column);
	}
	// Task lists and Sleep must use the same source IDs as the settings page.
	snapshot
		.calendars
		.push(calendar("tasks:custom", "Custom tasks"));
	settings.source_order = vec![calendar::sleep::SOURCE_ID.into(), "tasks:custom".into()];
	let order = source_order(&snapshot, &settings);
	assert_eq!(&order[..2], &[calendar::sleep::SOURCE_ID, "tasks:custom"]);
}

#[test]
fn task_fields_start_from_the_task_and_turn_into_changes() {
	let mut timed = task("a", "Write", None, 1, 45, false);
	timed.all_day = false;
	timed.start = at(9, 0);
	timed.end = at(9, 45);
	timed.details.description = "Notes".into();
	timed
		.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline =
		Some(zenosyne_core::calendar::deadline::parse_input("2026-11-05 17:30").unwrap());
	let mut fields = TaskFields::new(&timed, &CalendarSettings::default());
	assert_eq!(fields.description, "Notes");
	assert_eq!(fields.date, "2026-10-26");
	assert_eq!(
		(fields.start.as_str(), fields.end.as_str()),
		("09:00", "09:45")
	);
	assert_eq!(fields.deadline, "2026-11-05");
	assert_eq!(fields.deadline_time, "17:30");

	assert!(matches!(fields.day_change(), Ok(Change::Day(day)) if day == day_of(&timed)));
	assert!(matches!(
		fields.time_change(),
		Ok(Change::Time(start, end)) if start == at(9, 0) && end == at(9, 45)
	));
	fields.end = "11:00".into();
	assert!(matches!(
		fields.time_change(),
		Ok(Change::Time(_, end)) if end == at(11, 0)
	));
	assert!(matches!(
		fields.time_change_with_length(90),
		Ok(Change::Time(_, end)) if end == at(10, 30)
	));
	// A day-only save drops the time; a timed one keeps it.
	let Ok(Change::Deadline(Some(deadline))) = fields.deadline_change(false) else {
		panic!("expected a deadline");
	};
	assert_eq!(deadline.value(), "2026-11-05");
	let Ok(Change::Deadline(Some(deadline))) = fields.deadline_change(true) else {
		panic!("expected a deadline");
	};
	assert_eq!(deadline.value(), "2026-11-05 17:30");

	fields.date.clear();
	fields.deadline.clear();
	assert!(matches!(fields.day_change(), Ok(Change::ClearSchedule)));
	assert!(matches!(
		fields.deadline_change(true),
		Ok(Change::Deadline(None))
	));
}

fn day_of(event: &Event) -> NaiveDate {
	event.start.date_naive()
}

#[test]
fn task_fields_refuse_what_google_would_not_keep() {
	let mut fields = TaskFields::new(
		&task("a", "Write", None, 1, 45, false),
		&CalendarSettings::default(),
	);
	fields.title = "   ".into();
	assert!(fields.title_change().is_err());
	fields.title = " Write ".into();
	assert_eq!(fields.title_change().unwrap(), "Write");
}

#[test]
fn labels_are_cleaned_deduplicated_and_suggested_from_other_tasks() {
	let mut first = task("a", "Write", None, 1, 45, false);
	first.details.task_data.as_mut().unwrap().metadata.labels = vec!["Deep work".into()];
	let mut second = task("b", "Review", None, 2, 10, false);
	second.details.task_data.as_mut().unwrap().metadata.labels =
		vec!["deep WORK".into(), "Urgent".into()];

	assert_eq!(with_label(&first, " deep   work "), Ok(None));
	assert_eq!(
		with_label(&first, "  new  label "),
		Ok(Some(vec!["Deep work".to_owned(), "new label".to_owned()]))
	);
	assert!(with_label(&first, "   ").is_err());

	let events = [first, second];
	assert_eq!(
		label_suggestions(&events, &[], "deep"),
		vec!["Deep work".to_owned()]
	);
	assert!(label_suggestions(&events, &["DEEP WORK".to_owned()], "deep").is_empty());
	assert!(label_suggestions(&events, &[], "  ").is_empty());
}

#[test]
fn only_open_unassigned_tasks_can_join_a_block() {
	let tasks = assignable_tasks(&[
		event("m1", "work", "Standup", at(9, 0), at(10, 0)),
		task("late", "Second", None, 2, 10, false),
		task("early", "First", None, 1, 10, false),
		task("done", "Done", None, 3, 10, true),
		task("taken", "Taken", Some("blocks/b1"), 4, 10, false),
	]);
	let titles: Vec<_> = tasks.iter().map(|task| task.title.as_str()).collect();
	assert_eq!(titles, ["First", "Second"]);
}

#[test]
fn untriaged_follows_the_inbox_list_and_the_missing_date() {
	let mut waiting = task("a", "Write", None, 1, 45, false);
	waiting.calendar_id = "tasks:inbox".into();
	waiting.start = calendar::at_clock(tb::UNDATED, 0, 0);
	waiting.end = waiting.start + Duration::days(1);
	let mut context = EditContext {
		settings: settings(),
		projects: ProjectsSettings::default(),
		places: PlaceSettings::default(),
		calendars: vec![
			calendar("tasks:inbox", "Inbox"),
			calendar("tasks:work", "Work"),
		],
		events: Vec::new(),
		time_format: TimeFormat::TwelveHour,
	};
	assert!(untriaged(&waiting, &context));
	let mut local = waiting.clone();
	local.calendar_id = calendar::scheduled::LOCAL_INBOX.into();
	local.details.sending = true;
	assert!(untriaged(&local, &context));

	let mut dated = waiting.clone();
	dated.start = at(0, 0);
	assert!(!untriaged(&dated, &context));

	context.settings.inbox_list = Some("tasks:work".into());
	assert!(!untriaged(&waiting, &context));
}

#[test]
fn the_source_label_names_the_kind() {
	let context = EditContext {
		settings: settings(),
		projects: ProjectsSettings::default(),
		places: PlaceSettings::default(),
		calendars: vec![calendar("blocks", "Focus"), calendar("work", "Work")],
		events: Vec::new(),
		time_format: TimeFormat::TwelveHour,
	};
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let kind = |event: &Event| source_label(event, &context).name;
	assert_eq!(kind(&block), "Time Block");
	assert_eq!(
		source_label(&block, &context),
		Source {
			name: "Time Block".into(),
			color: context.settings.time_block_color()
		}
	);
	let meeting = event("m1", "work", "Standup", at(12, 0), at(12, 30));
	assert_eq!(
		source_label(&meeting, &context),
		Source {
			name: "Event".into(),
			color: meeting.display_color(&context.settings, &context.calendars)
		}
	);
	let mut habit = meeting.clone();
	habit.details.habit = true;
	assert_eq!(kind(&habit), "Habit");
	let write = task("a", "Write", None, 1, 45, false);
	assert_eq!(kind(&write), "Task");
}

#[test]
fn a_habit_opens_as_its_own_series_with_a_readable_schedule() {
	let habit = calendar::api::HabitEvent {
		id: "h1".into(),
		calendar_id: "blocks".into(),
		title: "Stretch".into(),
		notes: "Ten minutes".into(),
		start: at(7, 0),
		end: at(7, 15),
		recurrence: vec!["RRULE:FREQ=DAILY".into()],
		color_id: None,
		habit_id: None,
	};
	let row = habit_row(habit, &settings());
	assert_eq!(row.title, "Stretch");
	assert_eq!(row.time, "07:00 – 07:15");
	assert_ne!(row.schedule, "Does not repeat");
	assert!(row.event.details.habit);
	assert_eq!(row.event.details.recurring_event_id.as_deref(), Some("h1"));
	assert_eq!(row.event.details.description, "Ten minutes");
	assert_eq!(row.color, settings().habit_color());
}

fn travel_settings() -> PlaceSettings {
	let place = |id: u64, name: &str| Place {
		id,
		name: name.to_owned(),
		address: String::new(),
		place_id: String::new(),
		lat: 0.0,
		lng: 0.0,
		favorite: false,
	};
	PlaceSettings {
		home: Some(1),
		places: vec![place(1, "Home"), place(2, "Campus"), place(3, "Gym")],
		default_mode: places::TravelMode::Bike,
		show: true,
		routes: vec![
			places::SavedRoute {
				from: 1,
				to: 2,
				mode: places::TravelMode::Bike,
				seconds: 1190,
				meters: 5300,
			},
			places::SavedRoute {
				from: 2,
				to: 3,
				mode: places::TravelMode::Car,
				seconds: 300,
				meters: 2000,
			},
		],
		..PlaceSettings::default()
	}
}

fn located(id: &str, place: &str, hour: u32) -> Event {
	let mut event = event(id, "work", id, at(hour, 0), at(hour + 1, 0));
	event.details.location = place.to_owned();
	event
}

#[test]
fn a_trip_shows_the_synced_time_above_the_event_it_leads_to() {
	let snapshot = snapshot(vec![located("lecture", "Campus", 9)]);
	let model = build_model(&snapshot, &settings());
	let boxes = travel_boxes(&model, &travel_settings());

	assert_eq!(boxes.len(), 1);
	assert_eq!(boxes[0].event_id, "lecture");
	assert_eq!(boxes[0].label, "20 min bike ride");
	assert_eq!(boxes[0].minutes, 20);
	assert_eq!(boxes[0].anchor_min, 9 * 60);
}

#[test]
fn trips_join_the_events_they_run_between() {
	// A ride to a 9:00 lecture, then a trip from it to the gym at 10:00
	// with no time yet, drawn over the lecture's end so not joined to it.
	let snapshot = snapshot(vec![
		located("lecture", "Campus", 9),
		located("gym", "Gym", 10),
	]);
	let model = build_model(&snapshot, &settings());
	let trips = travel_boxes(&model, &travel_settings());
	let arranged = crate::day_layout::arrange(&model.timed, &trips, 1.0, None);
	for (trip, placed) in trips.iter().zip(&arranged.trips) {
		assert_eq!(*placed, arranged.events[trip.block]);
		assert_eq!(placed.slot.columns, 2);
	}
	assert_ne!(
		arranged.events[0].slot.column,
		arranged.events[1].slot.column
	);
	let events = arranged.event_joins;
	let trip_joins = arranged.trip_joins;
	let joined = |list: &[layout::Joined], index: usize| {
		let joined = list[index];
		(
			joined.top_left && joined.top_right,
			joined.bottom_left && joined.bottom_right,
		)
	};
	let event = |id: &str| model.timed.iter().position(|t| t.event.id == id).unwrap();
	let trip = |id: &str| trips.iter().position(|t| t.event_id == id).unwrap();

	assert_eq!(joined(&events, event("lecture")), (true, false));
	assert_eq!(joined(&events, event("gym")), (true, false));
	// The first ride has nothing above it.
	assert_eq!(joined(&trip_joins, trip("lecture")), (false, true));
	assert_eq!(joined(&trip_joins, trip("gym")), (false, true));
}

#[test]
fn a_trip_with_no_synced_time_for_its_method_says_so() {
	// Only the car time from Campus to the gym is known, and this goes by bike.
	let snapshot = snapshot(vec![
		located("lecture", "Campus", 9),
		located("gym", "Gym", 11),
	]);
	let model = build_model(&snapshot, &settings());
	let boxes = travel_boxes(&model, &travel_settings());

	assert_eq!(boxes.len(), 2);
	assert_eq!(boxes[1].event_id, "gym");
	assert_eq!(boxes[1].label, "Bike · no time yet");
	assert_eq!(boxes[1].minutes, 0);
}

/// Tasks and habits planned in a time block are drawn inside it, not on
/// their own, but are reached like any event: the trip to each hangs on
/// the block, ending where the task starts in it.
#[test]
fn a_trip_to_a_task_or_habit_in_a_block_ends_where_it_starts_in_the_block() {
	let planned = |id: &str, minute: u32, order: i64, place: u64| {
		let start = at(9, minute);
		let mut task = event(id, "blocks", id, start, start + Duration::minutes(30));
		task.details.task_data = Some(TaskData {
			id: order,
			metadata: Metadata {
				block: Some("blocks/b1".into()),
				minutes: 30,
				order,
				location: Some(place),
				..Metadata::default()
			},
		});
		task
	};
	let mut habit = planned("run", 30, 2, 3);
	habit.details.task_data.as_mut().unwrap().metadata.habit_id = Some("run".into());
	let snapshot = snapshot(vec![
		event("b1", "blocks", "Errands", at(9, 0), at(11, 0)),
		planned("lecture", 0, 1, 2),
		habit,
	]);
	let model = build_model(&snapshot, &settings());
	let drawn: Vec<&str> = model.timed.iter().map(|t| t.event.id.as_str()).collect();
	assert_eq!(drawn, ["b1"]);

	let boxes = travel_boxes(&model, &travel_settings());
	let trips: Vec<(&str, i32, bool)> = boxes
		.iter()
		.map(|trip| (trip.event_id.as_str(), trip.anchor_min, trip.time_block))
		.collect();
	assert_eq!(
		trips,
		[("lecture", 9 * 60, true), ("run", 9 * 60 + 30, true)]
	);
	assert_eq!(boxes[0].label, "20 min bike ride");
}

#[test]
fn travel_stays_off_until_it_is_switched_on() {
	let snapshot = snapshot(vec![located("lecture", "Campus", 9)]);
	let model = build_model(&snapshot, &settings());
	let travel = PlaceSettings {
		show: false,
		..travel_settings()
	};
	assert!(travel_boxes(&model, &travel).is_empty());
}

#[test]
fn a_blocks_assigned_tasks_are_found_without_a_configured_block_calendar() {
	let block = event("b1", "blocks", "Deep work", at(9, 0), at(11, 0));
	let assigned = task("a", "Write", Some("blocks/b1"), 1, 45, false);
	let snapshot = snapshot(vec![block, assigned]);
	let model = build_model(&snapshot, &CalendarSettings::default());

	assert_eq!(model.blocks.len(), 1);
	assert_eq!(model.blocks[0].tasks.len(), 1);
	assert!(model.timed[0].time_block);
}

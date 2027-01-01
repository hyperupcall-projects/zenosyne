use super::*;
use chrono::TimeZone;

#[test]
fn save_feedback_reaches_its_editor_while_creation_owns_another_form() {
	for success in [false, true] {
		let mut state = estimate_state();
		let id = "task:deep";
		state.calendar.open_event = Some(id.into());
		state.task_editor.title = "Edited title".into();
		state.task_editor.editing_title = true;
		state.task_editor.renaming = Some(id.into());
		state.task_editor.keep_open = Some(id.into());
		crate::task_operations::begin(&mut state, id);
		let _ = crate::inbox::update(&mut state, crate::inbox::Action::NewTask);
		state.task_editor_mut().date = "2026-12-01".into();
		state.task_editor_mut().title = "Creation title".into();
		let creation_id = state.task_editor().id;
		let revision = state.task_operations.revision;
		let mut saved = state.calendar.event(id).unwrap().clone();
		saved.title = "Edited title".into();
		let result = if success {
			Ok(vec![saved])
		} else {
			Err("Offline".into())
		};
		let _ = crate::task_operations::saved_many(&mut state, id.into(), result);
		assert!(state.inbox.draft.is_some());
		assert_eq!(state.task_editor().id, creation_id);
		assert_eq!(state.task_editor().title, "Creation title");
		assert_eq!(state.task_editor().date, "2026-12-01");
		assert!(state.task_editor().title_error.is_none());
		assert!(state.task_operations.busy.is_empty());
		assert_eq!(state.task_operations.revision, revision + 1);
		assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
		assert_eq!(state.calendar.open_event.as_deref(), Some(id));
		assert!(state.task_editor.renaming.is_none());
		if success {
			assert_eq!(state.calendar.event(id).unwrap().title, "Edited title");
			assert!(!state.task_editor.editing_title);
		} else {
			assert_eq!(state.task_editor.title_error.as_deref(), Some("Offline"));
		}
		let _ = crate::inbox::update(&mut state, crate::inbox::Action::Cancel);
		assert_eq!(state.task_editor().title, "Edited title");
	}
}

#[test]
fn a_late_save_updates_data_without_changing_a_newer_editor() {
	let mut state = estimate_state();
	let id = "task:deep";
	crate::task_operations::begin(&mut state, id);
	let mut saved = state.calendar.event(id).unwrap().clone();
	saved.title = "Saved in background".into();
	// Reopening even the same task creates a distinct editor instance.
	let _ = crate::app::update(
		&mut state,
		Message::Event(crate::app::EventMessage::EventOpened(id.into())),
	);
	state.task_editor.title = "New unsaved title".into();
	state.task_editor.editing_title = true;
	let _ = crate::task_operations::saved(&mut state, id.into(), Ok(saved));
	assert_eq!(
		state.calendar.event(id).unwrap().title,
		"Saved in background"
	);
	assert_eq!(state.calendar.open_event.as_deref(), Some(id));
	assert_eq!(state.task_editor.title, "New unsaved title");
	assert!(state.task_editor.editing_title);
	assert!(state.task_operations.busy.is_empty());
}

#[test]
fn reflow_results_do_not_close_an_unrelated_details_pane() {
	let mut state = estimate_state();
	state.calendar.open_event = Some("standup".into());
	let saved = state.calendar.event("task:deep").unwrap().clone();
	let related = state.calendar.event("lunch").unwrap().clone();
	crate::task_operations::begin(&mut state, "task:deep");
	let _ = crate::task_operations::saved_many(
		&mut state,
		"task:deep".into(),
		Ok(vec![saved, related]),
	);
	assert_eq!(state.calendar.open_event.as_deref(), Some("standup"));
}

#[test]
fn creation_does_not_suspend_the_focused_block_or_work_clock() {
	let mut state = estimate_state();
	state.timeblocking.block = Some("standup".into());
	state.timeblocking.dragging = Some("task:deep".into());
	let _ = crate::inbox::update(&mut state, crate::inbox::Action::NewTask);
	let _ = crate::focus::update(&mut state, crate::focus::Action::WorkTick);
	let tick = state.work_tracking.work_now;
	assert!(tick.is_some());
	assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
	assert_eq!(state.timeblocking.block.as_deref(), Some("standup"));
	let _ = crate::inbox::update(&mut state, crate::inbox::Action::Cancel);
	assert_eq!(state.work_tracking.work_now, tick);
	assert_eq!(state.timeblocking.dragging.as_deref(), Some("task:deep"));
}

#[test]
fn week_list_moves_keep_clock_duration_and_the_planning_day_boundary() {
	use chrono::Timelike;
	let mut state = estimate_state();
	let task = state.calendar.event_mut("task:deep").unwrap();
	let source = NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
	let destination = source + chrono::Duration::days(3);
	task.all_day = false;
	task.start = calendar::at_clock(source, 23, 30);
	task.end = task.start + chrono::Duration::minutes(90);
	let (start, end) = week_drop_times(task, destination, &CalendarSettings::default()).unwrap();
	assert_eq!(start.date_naive(), destination);
	assert_eq!(start.time(), task.start.time());
	assert_eq!(end - start, task.end - task.start);
	task.start = calendar::at_clock(source.succ_opt().unwrap(), 1, 30);
	task.end = task.start + chrono::Duration::minutes(90);
	let late = CalendarSettings {
		day_end_hour: 3,
		..Default::default()
	};
	let (start, end) = week_drop_times(task, destination, &late).unwrap();
	assert_eq!(calendar::day_at(start, 3), destination);
	assert_eq!(start.hour(), 1);
	assert_eq!(end - start, task.end - task.start);
	// Tasks dragged from the inbox become timed cards rather than disappearing.
	task.all_day = true;
	let (start, end) = week_drop_times(task, destination, &CalendarSettings::default()).unwrap();
	assert_eq!(start, calendar::at_clock(destination, 9, 0));
	assert_eq!((end - start).num_minutes(), 35);
}

#[test]
fn week_list_cross_day_placement_commits_only_after_a_successful_save() {
	for success in [false, true] {
		let mut state = estimate_state();
		let source = state.calendar.day;
		let destination = source.succ_opt().unwrap();
		let id = "task:deep".to_owned();
		let original = state.calendar.event(&id).unwrap().clone();
		state
			.config
			.calendar
			.weekly_task_order
			.insert(source.to_string(), vec![id.clone()]);
		state.task_operations.pending_week_drop = Some(WeekListPlacement {
			task: id.clone(),
			day: destination,
			target: None,
			after: true,
		});
		let result = if success {
			let mut moved = original.clone();
			let (start, end) =
				week_drop_times(&moved, destination, &CalendarSettings::default()).unwrap();
			moved.id = "task:new-list-id".into();
			moved.start = start;
			moved.end = end;
			moved.all_day = false;
			Ok(moved)
		} else {
			Err("Could not save".to_owned())
		};
		let _ = update(&mut state, Action::Saved(id.clone().into(), result));
		assert!(state.task_operations.pending_week_drop.is_none());
		if success {
			assert_eq!(
				state.config.calendar.weekly_task_order[&destination.to_string()],
				vec!["task:new-list-id"]
			);
			assert!(!state.config.calendar.weekly_task_order[&source.to_string()].contains(&id));
		} else {
			assert!(
				!state
					.config
					.calendar
					.weekly_task_order
					.contains_key(&destination.to_string())
			);
			assert_eq!(state.calendar.event(&id), Some(&original));
			assert_eq!(state.calendar.error.as_deref(), Some("Could not save"));
		}
	}
}

#[test]
fn backlog_destination_setting_can_be_customized_and_reset() {
	let mut state = estimate_state();
	assert_eq!(state.config.calendar.backlog_list, None);
	let _ = update(
		&mut state,
		Action::BacklogDestination(Some("tasks:custom".into())),
	);
	let serialized = toml::to_string(&state.config).unwrap();
	let restored: crate::config::Config = toml::from_str(&serialized).unwrap();
	assert_eq!(
		restored.calendar.backlog_list.as_deref(),
		Some("tasks:custom")
	);
	let _ = update(&mut state, Action::BacklogDestination(None));
	assert_eq!(state.config.calendar.backlog_list, None);
}

#[test]
fn the_triaged_list_and_required_fields_round_trip() {
	let mut state = estimate_state();
	let _ = update(
		&mut state,
		Action::TriagedDestination(Some("tasks:custom".into())),
	);
	let _ = update(&mut state, Action::RequireEstimate(false));
	let _ = update(&mut state, Action::RequireProject(false));
	let _ = update(&mut state, Action::RequirePriority(false));
	let serialized = toml::to_string(&state.config).unwrap();
	let restored: crate::config::Config = toml::from_str(&serialized).unwrap();
	assert_eq!(
		restored.calendar.triaged_list.as_deref(),
		Some("tasks:custom")
	);
	assert!(!restored.calendar.triage.estimate);
	assert!(!restored.calendar.triage.project);
	assert!(!restored.calendar.triage.priority);
}

#[test]
fn triaging_lists_every_missing_required_field_and_keeps_the_task_in_the_inbox() {
	let mut state = estimate_state();
	// The fixture has an estimate but neither a project nor a priority.
	let _ = update(&mut state, Action::Triage("task:deep".into()));
	assert!(state.task_operations.busy.is_empty());
	let error = state.inbox.error.as_deref().unwrap();
	assert!(error.contains("a project"), "{error}");
	assert!(error.contains("a priority"), "{error}");
	assert!(!error.contains("an estimate"), "{error}");

	// Relaxing the requirements lets it through.
	let _ = update(&mut state, Action::RequireProject(false));
	let _ = update(&mut state, Action::RequirePriority(false));
	let _ = update(&mut state, Action::RequireEstimate(false));
	let _ = update(&mut state, Action::Triage("task:deep".into()));
	assert!(state.inbox.error.is_none());
	assert!(state.task_operations.busy.contains_task("task:deep"));
}

#[test]
fn backlog_and_triaged_lists_match_their_default_names_or_a_chosen_list() {
	let mut state = estimate_state();
	assert!(is_backlog_list(&state, "tasks:Backlog"));
	assert!(!is_backlog_list(&state, "tasks:Inbox"));
	state.config.calendar.backlog_list = Some("tasks:park".into());
	assert!(is_backlog_list(&state, "tasks:park"));
	assert!(!is_backlog_list(&state, "tasks:Backlog"));
}

#[test]
fn a_changed_deadline_is_saved_and_keeps_the_task_open() {
	let mut state = estimate_state();
	let _ = update(
		&mut state,
		Action::Deadline("task:deep".into(), "2026-10-29 14:45".into()),
	);
	assert_eq!(state.task_editor().deadline, "2026-10-29 14:45");
	assert!(state.task_operations.busy.contains_task("task:deep"));
	assert_eq!(state.task_editor().keep_open.as_deref(), Some("task:deep"));
}

#[test]
fn the_due_fields_save_a_day_or_a_time_as_they_change() {
	let mut state = estimate_state();
	let task = state.calendar.event("task:deep").unwrap().clone();
	state.task_editor_mut().seed_schedule(&task);
	let _ = update(
		&mut state,
		Action::DueDate("task:deep".into(), "2026-10-29".into()),
	);
	assert!(state.calendar.error.is_none());
	assert!(state.task_operations.busy.contains_task("task:deep"));
	assert_eq!(state.task_editor().keep_open.as_deref(), Some("task:deep"));

	// A second change waits for the first, and does not claim to have happened.
	let _ = update(
		&mut state,
		Action::DueDate("task:deep".into(), "2026-11-01".into()),
	);
	assert_eq!(state.task_editor().date, "2026-10-29");

	let mut state = estimate_state();
	state.task_editor_mut().date = "2026-10-29".into();
	state.task_editor_mut().start_time = String::new();
	let _ = update(
		&mut state,
		Action::DueAllDay("task:deep".into(), crate::calendar::all_day::Mode::Intraday),
	);
	assert_eq!(state.task_editor().start_time, "09:00");
	// As long as its estimate.
	assert_eq!(state.task_editor().end_time, "09:35");
	assert!(state.task_operations.busy.contains_task("task:deep"));
}

#[test]
fn a_task_without_an_estimate_is_scheduled_for_the_default_duration() {
	let mut state = estimate_state();
	let _ = update(&mut state, Action::DefaultTaskMinutes(15));
	let serialized = toml::to_string(&state.config).unwrap();
	let restored: crate::config::Config = toml::from_str(&serialized).unwrap();
	assert_eq!(restored.calendar.default_task_minutes(), 15);

	let day = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap();
	let task = state.calendar.event_mut("task:deep").unwrap();
	task.all_day = true;
	task.details.task_data.as_mut().unwrap().metadata.minutes = 0;
	let task = task.clone();
	let (start, end) = week_drop_times(&task, day, &state.config.calendar).unwrap();
	assert_eq!((end - start).num_minutes(), 15);

	state.task_editor_mut().seed_schedule(&task);
	state.task_editor_mut().date = day.to_string();
	let _ = update(
		&mut state,
		Action::DueAllDay("task:deep".into(), crate::calendar::all_day::Mode::Intraday),
	);
	assert_eq!(state.task_editor().start_time, "09:00");
	assert_eq!(state.task_editor().end_time, "09:15");
}

#[test]
fn moving_a_due_start_keeps_the_tasks_length() {
	assert_eq!(
		end_keeping_length("09:00", "09:45", "14:30").as_deref(),
		Some("15:15")
	);
	assert_eq!(
		end_keeping_length("09:00", "10:00", "23:30").as_deref(),
		Some("00:30")
	);
	assert_eq!(end_keeping_length("", "10:00", "11:00"), None);
}

#[test]
fn clearing_a_due_date_keeps_the_editor_and_the_task_list() {
	let mut state = estimate_state();
	let _ = update(
		&mut state,
		Action::DueDate("task:deep".into(), String::new()),
	);
	assert!(state.calendar.error.is_none());
	assert!(state.task_operations.busy.contains_task("task:deep"));
	assert_eq!(state.task_editor().keep_open.as_deref(), Some("task:deep"));
}

#[test]
fn invalid_deadline_input_leaves_the_task_untouched() {
	let mut state = estimate_state();
	state.task_editor_mut().deadline = "2026-02-30".into();
	let before = state.calendar.event("task:deep").unwrap().clone();
	let _ = update(&mut state, Action::SaveDeadline("task:deep".into()));
	assert_eq!(state.calendar.event("task:deep"), Some(&before));
	assert!(state.task_operations.busy.is_empty());
	assert!(
		state
			.calendar
			.error
			.as_deref()
			.unwrap()
			.contains("YYYY-MM-DD")
	);
}

#[test]
fn overdue_uses_metadata_deadline_independently_of_scheduling() {
	let mut task = calendar::sample_snapshot().events.remove(0);
	task.id = "task:deadline".into();
	task.calendar_id = "tasks:list".into();
	task.start = crate::clock::now() + chrono::Duration::days(5);
	let yesterday = (crate::clock::now() - chrono::Duration::days(1)).date_naive();
	task.details.description = "Notes".into();
	task.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline =
		Some(zenosyne_core::calendar::deadline::parse_input(&format!("{yesterday}")).unwrap());
	assert!(overdue(&task));
	task.details.task_data.as_mut().unwrap().metadata.deadline = None;
	task.start = crate::clock::now() - chrono::Duration::days(5);
	assert!(!overdue(&task));
}

fn estimate_state() -> State {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	task.details.description = "Notes".into();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: Metadata {
			minutes: 35,
			..Default::default()
		},
	});
	state.timeblocking.focus = Some("standup".into());
	state
}

/// "standup" as a time block, with "deep" as today's occurrence of a
/// recurring calendar task and "deep_next" as tomorrow's.
fn recurring_state() -> State {
	let mut state = estimate_state();
	let block = state.calendar.event("standup").unwrap().clone();
	state.config.calendar.app_calendar = Some(block.calendar_id.clone());
	let task = state.calendar.event_mut("task:deep").unwrap();
	task.id = "deep".into();
	task.calendar_id = block.calendar_id.clone();
	task.details.recurring_event_id = Some("deep-series".into());
	let mut next = task.clone();
	next.id = "deep_next".into();
	next.start += chrono::Duration::days(1);
	next.end += chrono::Duration::days(1);
	state.calendar.events.push(next);
	state
}

fn habit_occurrence(state: &State, id: &str, days: i64) -> Event {
	let mut habit = state.calendar.event("standup").unwrap().clone();
	habit.id = id.into();
	habit.start += chrono::Duration::days(days);
	habit.end += chrono::Duration::days(days);
	habit.details.habit = true;
	habit.details.habit_id = Some("read".into());
	habit.details.recurring_event_id = Some("read-series".into());
	habit
}

#[test]
fn a_recurring_task_asks_before_moving_into_a_block_and_cancel_keeps_it() {
	let mut state = recurring_state();
	let _ = update(&mut state, Action::Assign("deep".into(), "standup".into()));
	assert_eq!(
		state.timeblocking.pending_recurring,
		Some(PendingRecurring {
			item: RecurringItem::Task("deep".into()),
			block: "standup".into(),
		})
	);
	assert!(state.task_operations.busy.is_empty());
	let _ = update(&mut state, Action::CancelRecurring);
	assert!(state.timeblocking.pending_recurring.is_none());
	assert!(state.calendar.event("deep").is_some());
	assert!(state.calendar.event("deep_next").is_some());
	assert!(
		metadata(state.calendar.event("deep").unwrap())
			.block
			.is_none()
	);
}

/// `recurring_state`, with the block repeating and "deep" repeating with
/// it: one occurrence today in the block, one tomorrow.
fn following_state() -> State {
	let mut state = recurring_state();
	let block = state.calendar.event_mut("standup").unwrap();
	block.details.recurring_event_id = Some("standup-series".into());
	let calendar = block.calendar_id.clone();
	for id in ["deep", "deep_next"] {
		let task = state.calendar.event_mut(id).unwrap();
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 100,
			metadata: Metadata {
				block_series: Some(format!("{calendar}/standup-series")),
				minutes: 30,
				..Default::default()
			},
		});
	}
	state
}

#[test]
fn a_task_repeating_with_its_block_is_in_that_days_occurrence_only() {
	let state = following_state();
	let block = state.calendar.event("standup").unwrap();
	let ids: Vec<_> = assigned(&state, block)
		.into_iter()
		.map(|task| task.id.as_str())
		.collect();
	assert_eq!(ids, ["deep"]);
	assert_eq!(
		block_key_of(&state, state.calendar.event("deep").unwrap()),
		Some(block_key(block))
	);
}

#[test]
fn assigning_a_task_to_the_block_it_is_in_does_nothing() {
	let mut state = following_state();
	let _ = update(&mut state, Action::Assign("deep".into(), "standup".into()));
	assert!(state.timeblocking.pending_recurring.is_none());
	assert!(state.task_operations.busy.is_empty());
}

#[test]
fn stopping_a_repeating_task_deletes_this_and_later_occurrences() {
	let mut state = following_state();
	let _ = update(&mut state, Action::StopRepeating("deep".into()));
	assert!(state.task_operations.busy.contains_task("deep"));
	// They stay in view, locked by the local edits, until Google
	// confirms the delete.
	assert!(state.calendar.event("deep").is_some());
	assert!(state.calendar.event("deep_next").is_some());
	// Only a task repeating with a block can be stopped this way.
	let mut state = recurring_state();
	let _ = update(&mut state, Action::StopRepeating("deep".into()));
	assert!(state.task_operations.busy.is_empty());
}

/// `recurring_state`, with the block repeating and "deep" a one-off in
/// today's occurrence of it.
fn one_off_state() -> State {
	let mut state = recurring_state();
	state
		.calendar
		.events
		.retain(|event| event.id != "deep_next");
	let block = state.calendar.event_mut("standup").unwrap();
	block.details.recurring_event_id = Some("standup-series".into());
	let key = block_key(state.calendar.event("standup").unwrap());
	let task = state.calendar.event_mut("deep").unwrap();
	task.details.recurring_event_id = None;
	task.details.task_data.as_mut().unwrap().metadata.block = Some(key);
	state
}

fn repeat_deep(state: &mut State) {
	let _ = update(
		state,
		Action::RepeatWithBlock("deep".into(), "standup".into()),
	);
}

#[test]
fn a_one_off_in_a_repeating_block_can_start_repeating_with_it() {
	let mut state = one_off_state();
	repeat_deep(&mut state);
	assert!(state.timeblocking.pending_join.is_none());
	assert!(state.task_operations.busy.contains_task("deep"));

	// Not a task repeating with the block already, nor one in a block
	// that does not repeat.
	let mut following = following_state();
	repeat_deep(&mut following);
	let mut single = one_off_state();
	single
		.calendar
		.event_mut("standup")
		.unwrap()
		.details
		.recurring_event_id = None;
	repeat_deep(&mut single);
	for state in [following, single] {
		assert!(state.task_operations.busy.is_empty());
		assert!(state.timeblocking.pending_join.is_none());
	}
}

#[test]
fn a_habit_repeating_on_its_own_asks_before_repeating_with_the_block() {
	let habit_one_off = || {
		let mut state = one_off_state();
		let task = state.calendar.event_mut("deep").unwrap();
		task.details.task_data.as_mut().unwrap().metadata.habit_id = Some("read".into());
		state
	};
	// Without a repeating event of its own, it goes ahead at once.
	let mut plain = habit_one_off();
	repeat_deep(&mut plain);
	assert!(plain.timeblocking.pending_join.is_none());
	assert!(plain.task_operations.busy.contains_task("deep"));

	let mut state = habit_one_off();
	let occurrence = habit_occurrence(&state, "read_1", 1);
	state.habits.series.push(crate::habits::Series {
		id: "read-series".into(),
		calendar_id: occurrence.calendar_id.clone(),
		title: "Read".into(),
		notes: String::new(),
		start: occurrence.start,
		end: occurrence.end,
		recurrence: crate::habits::Recurrence::from_lines(&["RRULE:FREQ=DAILY".into()]),
		color_id: None,
		habit_id: Some("read".into()),
	});
	repeat_deep(&mut state);
	let pending = Some(PendingJoin {
		task: "deep".into(),
		block: "standup".into(),
	});
	assert_eq!(state.timeblocking.pending_join, pending);
	assert!(state.task_operations.busy.is_empty());
	let _ = update(&mut state, Action::CancelRepeatWithBlock);
	assert!(state.timeblocking.pending_join.is_none());
	assert!(state.task_operations.busy.is_empty());

	repeat_deep(&mut state);
	let _ = update(&mut state, Action::ConfirmRepeatWithBlock);
	assert!(state.timeblocking.pending_join.is_none());
	assert!(state.task_operations.busy.contains_task("deep"));
}

#[test]
fn the_repeat_choice_is_remembered() {
	let mut state = recurring_state();
	assert!(!state.timeblocking.one_off);
	let _ = update(&mut state, Action::OneOff(true));
	assert!(state.timeblocking.one_off);
}

#[test]
fn a_task_that_does_not_repeat_moves_without_asking() {
	let mut state = recurring_state();
	let task = state.calendar.event_mut("deep").unwrap();
	task.details.recurring_event_id = None;
	let _ = update(&mut state, Action::Assign("deep".into(), "standup".into()));
	assert!(state.timeblocking.pending_recurring.is_none());
	assert!(state.task_operations.busy.contains_task("deep"));
}

#[test]
fn moving_a_recurring_task_only_drops_just_that_occurrence() {
	let mut state = recurring_state();
	let _ = update(&mut state, Action::Assign("deep".into(), "standup".into()));
	let _ = update(&mut state, Action::MoveRecurring(false));
	assert!(state.timeblocking.pending_recurring.is_none());
	assert!(state.calendar.event("deep").is_none());
	assert!(state.calendar.event("deep_next").is_some());
	assert!(!state.task_operations.busy.is_empty());
}

#[test]
fn moving_a_recurring_task_and_deleting_future_drops_the_later_occurrences() {
	let mut state = recurring_state();
	let _ = update(&mut state, Action::Assign("deep".into(), "standup".into()));
	let _ = update(&mut state, Action::MoveRecurring(true));
	assert!(state.calendar.event("deep").is_none());
	assert!(state.calendar.event("deep_next").is_none());
}

/// `recurring_state` with a "read" habit whose repeating event has
/// occurrences yesterday, on the block's day, and in two days.
fn habit_state() -> State {
	let mut state = recurring_state();
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("read", "Read a book"));
	let earlier = habit_occurrence(&state, "read_earlier", -1);
	let today = habit_occurrence(&state, "read_today", 0);
	let later = habit_occurrence(&state, "read_later", 2);
	state.calendar.events.extend([earlier, today, later]);
	state
}

#[test]
fn a_habit_with_a_repeating_event_asks_and_replaces_its_occurrences() {
	let mut only = habit_state();
	let _ = update(&mut only, Action::AddHabit("read".into(), "standup".into()));
	assert_eq!(
		only.timeblocking.pending_recurring,
		Some(PendingRecurring {
			item: RecurringItem::Habit("read".into()),
			block: "standup".into(),
		})
	);
	assert!(only.task_operations.busy.is_empty());
	let _ = update(&mut only, Action::MoveRecurring(false));
	assert!(only.calendar.event("read_today").is_none());
	assert!(only.calendar.event("read_earlier").is_some());
	assert!(only.calendar.event("read_later").is_some());
	assert!(only.task_operations.busy.adding_habit());

	let mut future = habit_state();
	let _ = update(
		&mut future,
		Action::AddHabit("read".into(), "standup".into()),
	);
	let _ = update(&mut future, Action::MoveRecurring(true));
	assert!(future.calendar.event("read_today").is_none());
	assert!(future.calendar.event("read_later").is_none());
	assert!(future.calendar.event("read_earlier").is_some());
}

#[test]
fn a_habit_without_a_repeating_event_is_added_without_asking() {
	let mut state = recurring_state();
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("read", "Read a book"));
	let _ = update(
		&mut state,
		Action::AddHabit("read".into(), "standup".into()),
	);
	assert!(state.timeblocking.pending_recurring.is_none());
	assert!(state.task_operations.busy.adding_habit());
}

#[test]
fn only_open_tasks_and_habits_can_be_dragged_into_a_block() {
	let state = habit_state();
	let event = |id: &str| state.calendar.event(id).unwrap().clone();
	assert_eq!(minutes_in_block(&state, &event("deep")), Some(35));
	// A habit's own event keeps its length in the block.
	assert_eq!(minutes_in_block(&state, &event("read_today")), Some(30));
	// The block itself, finished items and plain events move in time.
	assert_eq!(minutes_in_block(&state, &event("standup")), None);
	let mut done = event("deep");
	done.completed = true;
	assert_eq!(minutes_in_block(&state, &done), None);
	let mut done = event("read_today");
	done.completed = true;
	assert_eq!(minutes_in_block(&state, &done), None);
	let mut plain = event("standup");
	plain.calendar_id = "someone-else".into();
	assert_eq!(minutes_in_block(&state, &plain), None);
	// A habit event the library does not know is not a habit to plan.
	let mut unknown = event("read_today");
	unknown.details.habit_id = Some("gone".into());
	assert_eq!(minutes_in_block(&state, &unknown), None);
}

#[test]
fn a_task_dragged_into_a_repeating_block_goes_into_that_occurrence_without_asking() {
	let mut state = following_state();
	for id in ["deep", "deep_next"] {
		let task = state.calendar.event_mut(id).unwrap();
		task.details.recurring_event_id = None;
		task.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.block_series = None;
	}
	state.calendar_dragging = true;
	let _ = update(
		&mut state,
		Action::IntoBlock("deep".into(), "standup".into()),
	);
	// The grid's drag is over, and nothing is asked.
	assert!(!state.calendar_dragging);
	assert!(state.timeblocking.pending_into.is_none());
	assert!(state.task_operations.busy.contains_task("deep"));
	assert!(state.calendar.event("deep_next").is_some());
}

#[test]
fn dragging_into_what_is_not_a_block_or_what_cannot_go_in_does_nothing() {
	let mut state = recurring_state();
	state
		.calendar
		.event_mut("deep")
		.unwrap()
		.details
		.recurring_event_id = None;
	let _ = update(&mut state, Action::IntoBlock("deep".into(), "lunch".into()));
	let _ = update(
		&mut state,
		Action::IntoBlock("lunch".into(), "standup".into()),
	);
	assert!(state.timeblocking.pending_into.is_none());
	assert!(state.task_operations.busy.is_empty());
}

/// `recurring_state`, with an occurrence of "deep" the day before too.
fn three_day_state() -> State {
	let mut state = recurring_state();
	let mut earlier = state.calendar.event("deep").unwrap().clone();
	earlier.id = "deep_earlier".into();
	earlier.start -= chrono::Duration::days(1);
	earlier.end -= chrono::Duration::days(1);
	state.calendar.events.push(earlier);
	state
}

#[test]
fn a_repeating_task_dragged_into_a_block_asks_and_cancel_keeps_it() {
	let mut state = three_day_state();
	let _ = update(
		&mut state,
		Action::IntoBlock("deep".into(), "standup".into()),
	);
	assert_eq!(
		state.timeblocking.pending_into,
		Some(PendingInto {
			item: "deep".into(),
			block: "standup".into(),
		})
	);
	// The panel's own question is not asked as well.
	assert!(state.timeblocking.pending_recurring.is_none());
	assert!(state.task_operations.busy.is_empty());
	let _ = update(&mut state, Action::CancelIntoBlock);
	assert!(state.timeblocking.pending_into.is_none());
	for id in ["deep_earlier", "deep", "deep_next"] {
		assert!(state.calendar.event(id).is_some(), "{id}");
	}
	assert!(state.task_operations.busy.is_empty());
}

#[test]
fn a_repeating_task_goes_into_a_block_for_this_the_following_or_all_occurrences() {
	use calendar::SaveScope;
	for (scope, earlier, later) in [
		(SaveScope::Current, true, true),
		(SaveScope::CurrentAndFuture, true, false),
		(SaveScope::All, false, false),
	] {
		let mut state = three_day_state();
		let _ = update(
			&mut state,
			Action::IntoBlock("deep".into(), "standup".into()),
		);
		let _ = update(&mut state, Action::IntoBlockScoped(scope));
		assert!(state.timeblocking.pending_into.is_none());
		assert!(state.calendar.event("deep").is_none(), "{scope:?}");
		assert_eq!(
			state.calendar.event("deep_earlier").is_some(),
			earlier,
			"{scope:?}"
		);
		assert_eq!(
			state.calendar.event("deep_next").is_some(),
			later,
			"{scope:?}"
		);
		// A copy of the task is made in the block.
		assert!(state.task_operations.busy.adding_todo(), "{scope:?}");
	}
}

#[test]
fn a_habit_dragged_into_a_block_is_planned_there_in_place_of_its_event() {
	// A single habit event goes straight in.
	let mut state = habit_state();
	let mut once = habit_occurrence(&state, "read_once", 0);
	once.details.recurring_event_id = None;
	state.calendar.events.push(once);
	let _ = update(
		&mut state,
		Action::IntoBlock("read_once".into(), "standup".into()),
	);
	assert!(state.timeblocking.pending_into.is_none());
	assert!(state.calendar.event("read_once").is_none());
	assert!(state.calendar.event("read_today").is_some());
	assert!(state.task_operations.busy.adding_habit());

	// A repeating one asks, then takes the occurrences chosen.
	let mut state = habit_state();
	let _ = update(
		&mut state,
		Action::IntoBlock("read_today".into(), "standup".into()),
	);
	assert_eq!(
		state.timeblocking.pending_into,
		Some(PendingInto {
			item: "read_today".into(),
			block: "standup".into(),
		})
	);
	assert!(state.task_operations.busy.is_empty());
	let _ = update(
		&mut state,
		Action::IntoBlockScoped(calendar::SaveScope::CurrentAndFuture),
	);
	assert!(state.calendar.event("read_earlier").is_some());
	assert!(state.calendar.event("read_today").is_none());
	assert!(state.calendar.event("read_later").is_none());
	assert!(state.task_operations.busy.adding_habit());
}

#[test]
fn a_distraction_is_recorded_against_the_focused_block_and_can_be_undone() {
	let mut state = estimate_state();
	let key = block_key(state.calendar.event("standup").unwrap());
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	assert!(state.work_tracking.distraction_open);
	let _ = crate::focus::update(&mut state, crate::focus::Action::CloseDistraction);
	assert!(!state.work_tracking.distraction_open);
	assert!(state.config.task_work.distractions.is_empty());

	for minutes in [5, 10] {
		let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
		let _ = crate::focus::update(&mut state, crate::focus::Action::AddDistraction(minutes));
		assert!(!state.work_tracking.distraction_open);
	}
	assert_eq!(state.config.task_work.distracted(&key), (2, 15));

	let _ = crate::focus::update(&mut state, crate::focus::Action::UndoDistraction);
	assert_eq!(state.config.task_work.distracted(&key), (1, 5));
}

/// A focused block with one distraction habit, "phone".
fn distraction_habit_state() -> State {
	let mut state = estimate_state();
	let mut habit = crate::habits::Habit::new("phone", "Check phone");
	habit.kind = crate::habits::Kind::No;
	habit.distraction = true;
	state.habits.library.habits.push(habit);
	state
}

#[test]
fn a_distraction_habit_is_chosen_timed_and_then_filled_out() {
	let mut state = distraction_habit_state();
	let key = block_key(state.calendar.event("standup").unwrap());
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::ChooseDistraction(DistractionCause::Habit("phone".into())),
	);
	assert!(state.work_tracking.distraction_open);
	assert!(state.habits.day_dialog.is_none());

	let _ = crate::focus::update(&mut state, crate::focus::Action::AddDistraction(10));
	assert!(!state.work_tracking.distraction_open);
	assert_eq!(state.config.task_work.distracted(&key), (1, 10));
	let dialog = state.habits.day_dialog.as_ref().unwrap();
	assert_eq!(dialog.habit_id, "phone");
	assert_eq!(dialog.happened.len(), 1, "an entry for now is ready");
	assert!(dialog.shows_happened());
	let today = crate::clock::now().date_naive();
	assert_eq!(
		state.habits.library.habit("phone").unwrap().times_on(today),
		0,
		"nothing reaches the habit until the dialog is saved"
	);

	let _ = crate::habits::update(&mut state, crate::habits::Action::SaveDay);
	assert!(state.habits.day_dialog.is_none());
	assert_eq!(
		state.habits.library.habit("phone").unwrap().times_on(today),
		1
	);
}

#[test]
fn a_distraction_no_habit_covers_is_only_timed() {
	let mut state = distraction_habit_state();
	let key = block_key(state.calendar.event("standup").unwrap());
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::ChooseDistraction(DistractionCause::Other),
	);
	let _ = crate::focus::update(&mut state, crate::focus::Action::AddDistraction(5));
	assert_eq!(state.config.task_work.distracted(&key), (1, 5));
	assert!(state.habits.day_dialog.is_none());
}

#[test]
fn reopening_the_distraction_questions_starts_from_the_first() {
	let mut state = distraction_habit_state();
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::ChooseDistraction(DistractionCause::Habit("phone".into())),
	);
	let _ = crate::focus::update(&mut state, crate::focus::Action::CloseDistraction);
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	assert_eq!(state.work_tracking.distraction_cause, None);
}

#[test]
fn leaving_the_block_closes_the_distraction_choice() {
	let mut state = estimate_state();
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	let _ = update(&mut state, Action::CloseView);
	assert!(!state.work_tracking.distraction_open);
	// Without a focused block there is nothing to ask about or record against.
	let _ = crate::focus::update(&mut state, crate::focus::Action::OpenDistraction);
	assert!(!state.work_tracking.distraction_open);
	let _ = crate::focus::update(&mut state, crate::focus::Action::AddDistraction(5));
	assert!(state.config.task_work.distractions.is_empty());
}

#[test]
fn pomodoro_runs_with_work_and_selects_tasks_on_break() {
	let mut state = estimate_state();
	let _ = crate::focus::update(&mut state, crate::focus::Action::PomodoroMinutes(true, -24));
	assert_eq!(state.config.pomodoro.remaining, 60);
	// Starting work starts the clock; stopping it pauses the clock.
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StartWork("task:deep".into()),
	);
	assert!(state.config.task_work.active().is_some());
	assert!(state.config.pomodoro.running());
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StopWork("task:deep".into()),
	);
	assert!(!state.config.pomodoro.running());
	assert!(state.config.pomodoro.paused_at.is_some());
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StartWork("task:deep".into()),
	);
	assert!(state.config.pomodoro.running());
	let now = crate::clock::utc_now();
	state.config.pomodoro.running_since = Some(now);
	state.config.pomodoro.remaining = 60;
	assert!(advance_pomodoro(
		&mut state,
		now + chrono::Duration::seconds(60)
	));
	assert!(state.config.task_work.active().is_none());
	assert_eq!(state.config.pomodoro.phase, crate::pomodoro::Phase::Break);
	// The break runs by itself, with no work under way.
	assert!(!crate::focus::sync_pomodoro(
		&mut state,
		now + chrono::Duration::seconds(61)
	));
	assert!(state.config.pomodoro.running());
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StartWork("task:deep".into()),
	);
	assert!(state.config.task_work.active().is_none());
	assert_eq!(
		state.config.pomodoro.target.as_ref().unwrap().task_key,
		"100"
	);
	assert!(advance_pomodoro(
		&mut state,
		now + chrono::Duration::seconds(360)
	));
	assert!(state.config.task_work.active().is_some());
	let _ = update(&mut state, Action::CloseView);
	assert!(state.config.pomodoro.running());
}

#[test]
fn work_stopped_elsewhere_pauses_the_pomodoro_and_a_break_can_be_skipped() {
	let mut state = estimate_state();
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StartWork("task:deep".into()),
	);
	let now = crate::clock::utc_now();
	state.config.task_work.stop_all(now);
	let _ = crate::focus::update(&mut state, crate::focus::Action::WorkTick);
	assert!(!state.config.pomodoro.running());

	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StartWork("task:deep".into()),
	);
	let timer = &mut state.config.pomodoro;
	timer.running_since = Some(now);
	timer.remaining = 1;
	advance_pomodoro(&mut state, now + chrono::Duration::seconds(1));
	assert_eq!(state.config.pomodoro.phase, crate::pomodoro::Phase::Break);
	let _ = crate::focus::update(&mut state, crate::focus::Action::SkipBreak);
	assert_eq!(state.config.pomodoro.phase, crate::pomodoro::Phase::Work);
	assert!(state.config.pomodoro.running());
	assert!(state.config.task_work.active().is_some());

	// Restarting keeps work going on a full interval.
	state.config.pomodoro.remaining = 30;
	let _ = crate::focus::update(&mut state, crate::focus::Action::PomodoroMenu(true));
	let _ = crate::focus::update(&mut state, crate::focus::Action::PomodoroReset);
	assert!(!state.work_tracking.pomodoro_menu);
	assert!(state.config.pomodoro.running());
	assert_eq!(state.config.pomodoro.remaining, 25 * 60);
	assert!(state.config.task_work.active().is_some());
}

#[test]
fn work_on_a_task_without_an_id_waits_for_one_and_is_recorded_under_it() {
	let mut state = estimate_state();
	state
		.calendar
		.event_mut("task:deep")
		.unwrap()
		.details
		.task_data = None;
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::StartWork("task:deep".into()),
	);
	// Nothing is recorded under its Google identity meanwhile.
	assert!(state.config.task_work.sessions.is_empty());
	let data = crate::task_db::TaskData {
		id: 2875,
		metadata: Default::default(),
	};
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::Identified("task:deep".into(), Ok(Box::new(data.clone()))),
	);
	let task = state.calendar.event("task:deep").unwrap();
	assert_eq!(task.details.task_data, Some(data));
	assert_eq!(state.config.task_work.active().unwrap().task_key, "2875");
	assert!(state.config.task_work.running(&task_key(task)));
	// Nothing starts if the ID could not be given, or the task has gone
	// by the time it has one.
	state.config.task_work = Default::default();
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::Identified("task:deep".into(), Err("database is locked".into())),
	);
	assert_eq!(state.calendar.error.as_deref(), Some("database is locked"));
	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::Identified(
			"task:gone".into(),
			Ok(Box::new(crate::task_db::TaskData {
				id: 2876,
				metadata: Default::default(),
			})),
		),
	);
	assert!(state.config.task_work.sessions.is_empty());
}

#[test]
fn a_work_session_can_have_its_start_and_end_edited_or_removed() {
	let mut state = State::blank();
	let day = NaiveDate::from_ymd_opt(2026, 10, 28).unwrap();
	let start = Local.with_ymd_and_hms(2026, 10, 28, 9, 0, 0).unwrap();
	let end = Local.with_ymd_and_hms(2026, 10, 28, 10, 0, 0).unwrap();
	state
		.config
		.task_work
		.sessions
		.push(crate::task_work::Session {
			id: "session".into(),
			task_key: "2875".into(),
			task_title: "Deep work".into(),
			block_key: Some("work/block".into()),
			started_at: start.with_timezone(&chrono::Utc),
			stopped_at: Some(end.with_timezone(&chrono::Utc)),
		});

	let _ = crate::focus::update(&mut state, crate::focus::Action::EditSession(0));
	assert_eq!(state.work_tracking.session_start, "09:00");
	assert_eq!(state.work_tracking.session_end, "10:00");
	assert_eq!(state.work_tracking.session_date, Some(day));

	let _ = crate::focus::update(
		&mut state,
		crate::focus::Action::SessionStart("08:30".into()),
	);
	let _ = crate::focus::update(&mut state, crate::focus::Action::SessionEnd("09:15".into()));
	let _ = crate::focus::update(&mut state, crate::focus::Action::SaveSession);
	assert!(state.work_tracking.session_edit.is_none());
	let session = &state.config.task_work.sessions[0];
	assert_eq!(
		session
			.started_at
			.with_timezone(&Local)
			.format("%H:%M")
			.to_string(),
		"08:30"
	);
	assert_eq!(
		session
			.stopped_at
			.unwrap()
			.with_timezone(&Local)
			.format("%H:%M")
			.to_string(),
		"09:15"
	);

	let _ = crate::focus::update(&mut state, crate::focus::Action::EditSession(0));
	let _ = crate::focus::update(&mut state, crate::focus::Action::DeleteSession);
	assert!(state.config.task_work.sessions.is_empty());
}

#[test]
fn estimate_dialog_prefills_and_cancel_preserves_the_view_and_task() {
	let mut state = estimate_state();
	let _ = update(&mut state, Action::EditEstimate("task:deep".into()));
	assert_eq!(state.task_editor().estimate, "35");
	let _ = update(&mut state, Action::Estimate("90".into()));
	let _ = update(&mut state, Action::CloseEstimate);
	assert!(state.task_editor().estimate_task.is_none());
	assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
	assert_eq!(
		metadata(state.calendar.event("task:deep").unwrap()).minutes,
		35
	);
}

#[test]
fn estimate_errors_stay_in_the_dialog_and_a_successful_retry_closes_it() {
	let mut state = estimate_state();
	state.calendar.open_event = Some("task:deep".into());
	let _ = update(&mut state, Action::EditEstimate("task:deep".into()));
	for invalid in ["abc", "-1", "10081"] {
		let _ = update(&mut state, Action::Estimate(invalid.into()));
		let _ = update(&mut state, Action::SaveEstimate("task:deep".into()));
		assert!(state.task_editor().estimate_error.is_some());
		assert!(state.task_editor().estimate_task.is_some());
		assert!(!state.task_operations.busy.contains_task("task:deep"));
		assert!(state.calendar.error.is_none());
	}
	let _ = update(&mut state, Action::Estimate("60".into()));
	let _ = update(
		&mut state,
		Action::Saved("task:deep".into(), Err("Could not save".into())),
	);
	assert_eq!(
		state.task_editor().estimate_error.as_deref(),
		Some("Could not save")
	);
	let mut saved = state.calendar.event("task:deep").unwrap().clone();
	let mut meta = metadata(&saved);
	meta.minutes = 60;
	saved.details.task_data.as_mut().unwrap().metadata = meta;
	let _ = update(&mut state, Action::Saved("task:deep".into(), Ok(saved)));
	assert!(state.task_editor().estimate_task.is_none());
	assert!(state.task_editor().estimate_error.is_none());
	assert_eq!(state.calendar.open_event.as_deref(), Some("task:deep"));
	assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
	assert_eq!(
		metadata(state.calendar.event("task:deep").unwrap()).minutes,
		60
	);
}

#[test]
fn a_blank_todo_is_not_added_and_a_long_one_is_refused() {
	let mut state = estimate_state();
	state.timeblocking.todo_draft = "   ".into();
	let _ = update(&mut state, Action::AddTodo("standup".into()));
	assert!(state.task_operations.busy.is_empty());
	assert!(state.timeblocking.todo_error.is_none());

	state.timeblocking.todo_draft = "x".repeat(MAX_TODO_CHARS + 1);
	let _ = update(&mut state, Action::AddTodo("standup".into()));
	assert!(state.task_operations.busy.is_empty());
	assert!(state.timeblocking.todo_error.is_some());
	assert_eq!(
		state.timeblocking.todo_draft.chars().count(),
		MAX_TODO_CHARS + 1
	);
}

#[test]
fn typing_a_todo_clears_the_previous_error() {
	let mut state = estimate_state();
	state.timeblocking.todo_error = Some("Could not save".into());
	let _ = update(&mut state, Action::TodoDraft("Call the client".into()));
	assert_eq!(state.timeblocking.todo_draft, "Call the client");
	assert!(state.timeblocking.todo_error.is_none());
}

#[test]
fn a_task_can_be_renamed_after_it_is_created() {
	let mut state = estimate_state();
	let original = state.calendar.event("task:deep").unwrap().title.clone();
	state.calendar.open_event = Some("task:deep".into());
	state.task_editor_mut().title = "   ".into();
	let _ = update(&mut state, Action::SaveTitle("task:deep".into()));
	assert_eq!(
		state.task_editor().title_error.as_deref(),
		Some("A task needs a name")
	);
	assert!(state.task_operations.busy.is_empty());
	assert_eq!(state.calendar.event("task:deep").unwrap().title, original);

	state.task_editor_mut().title = "x".repeat(MAX_TODO_CHARS + 1);
	let _ = update(&mut state, Action::SaveTitle("task:deep".into()));
	assert!(state.task_editor().title_error.is_some());
	assert!(state.task_operations.busy.is_empty());
	assert_eq!(state.calendar.event("task:deep").unwrap().title, original);

	let _ = update(&mut state, Action::Title(original.clone()));
	assert!(state.task_editor().title_error.is_none());
	let _ = update(&mut state, Action::SaveTitle("task:deep".into()));
	assert!(state.task_editor().renaming.is_none());
	assert!(state.task_operations.busy.is_empty());

	state.task_editor_mut().title = format!("  {original} revised  ");
	state.task_editor_mut().renaming = Some("task:deep".into());
	crate::task_operations::begin(&mut state, "task:deep");
	let _ = update(
		&mut state,
		Action::Saved("task:deep".into(), Err("Not connected to Google".into())),
	);
	assert_eq!(state.calendar.event("task:deep").unwrap().title, original);
	assert_eq!(
		state.task_editor().title_error.as_deref(),
		Some("Not connected to Google")
	);
	assert!(state.calendar.error.is_none());
	assert_eq!(state.calendar.open_event.as_deref(), Some("task:deep"));
	assert!(state.task_editor().renaming.is_none());

	let mut saved = state.calendar.event("task:deep").unwrap().clone();
	saved.title = format!("{original} revised");
	state.task_editor_mut().renaming = Some("task:deep".into());
	let _ = update(&mut state, Action::Saved("task:deep".into(), Ok(saved)));
	assert_eq!(
		state.calendar.event("task:deep").unwrap().title,
		format!("{original} revised")
	);
	assert!(state.task_editor().title_error.is_none());
	assert!(state.task_editor().renaming.is_none());
}

#[test]
fn a_saved_todo_replaces_the_draft_and_a_failure_keeps_it() {
	let mut state = estimate_state();
	state.timeblocking.todo_draft = "Call the client".into();
	state.timeblocking.planner.gap = Some((0, 15, 45));
	crate::task_operations::begin(&mut state, BusyKey::AddingTodo);
	let event = new_todo_event(
		"has-time",
		&calendar::api::CreatedTask {
			updated_at: None,
			id: "fresh".into(),
			title: "Call the client".into(),
			link: "https://tasks.google.com/task/fresh".into(),
		},
		crate::clock::now(),
	);
	assert!(event.is_task());
	let _ = update(&mut state, Action::Saved(BusyKey::AddingTodo, Ok(event)));
	assert!(state.timeblocking.todo_draft.is_empty());
	// The free time it went into is taken now.
	assert!(state.timeblocking.planner.gap.is_none());
	assert!(state.task_operations.busy.is_empty());
	assert_eq!(
		state.calendar.event("task:fresh").unwrap().title,
		"Call the client"
	);

	state.timeblocking.todo_draft = "Call the client".into();
	state.timeblocking.planner.gap = Some((0, 15, 45));
	crate::task_operations::begin(&mut state, BusyKey::AddingTodo);
	let _ = update(
		&mut state,
		Action::Saved(BusyKey::AddingTodo, Err("Not connected to Google".into())),
	);
	assert_eq!(state.timeblocking.planner.gap, Some((0, 15, 45)));
	assert_eq!(state.timeblocking.todo_draft, "Call the client");
	assert_eq!(
		state.timeblocking.todo_error.as_deref(),
		Some("Not connected to Google")
	);
	assert!(state.calendar.error.is_none());
}

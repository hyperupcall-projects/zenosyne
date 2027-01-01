use super::*;
use crate::calendar::Calendar;

const THREAD: &str = "https://mail.google.com/mail/u/0/#inbox/FMfcgzQgLjNPlfJCVRfnNkPGkLhWClCW";

fn state() -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.events.clear();
	snapshot.calendars.push(Calendar {
		id: "tasks:inbox".into(),
		name: "Inbox".into(),
		color: calendar::colors::TASK,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state
}

fn task(id: &str, list: &str, day: NaiveDate) -> Event {
	let mut task = calendar::sample_snapshot().events.remove(0);
	task.id = ids::event_id(id);
	task.calendar_id = ids::calendar_id(list);
	task.title = id.into();
	task.all_day = true;
	task.completed = false;
	task.start = calendar::at_clock(day, 0, 0);
	task.end = task.start + Duration::days(1);
	task.details = Default::default();
	task
}

fn day(text: &str) -> NaiveDate {
	deadline::parse_date(text).unwrap()
}

#[test]
fn braced_dates_set_deadlines_and_plain_dates_set_due_dates() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("Call tomorrow {oct 8}".into()));
	assert_eq!(
		state.task_editor().date,
		(crate::clock::now().date_naive() + Duration::days(1)).to_string()
	);
	assert!(state.task_editor().deadline.ends_with("-10-08"));
	let title = &state.inbox.draft.as_ref().unwrap().title;
	let range = crate::task_input::detect(
		title,
		crate::clock::now().date_naive(),
		&state.config.projects,
	)
	.pop()
	.unwrap()
	.range;
	let _ = update(&mut state, Action::AcceptToken(range));
	let _ = update(&mut state, Action::Title("Call".into()));
	assert!(state.task_editor().date.is_empty());
	assert!(state.task_editor().deadline.ends_with("-10-08"));
	let mut draft = state.inbox.draft.as_ref().unwrap().clone();
	draft.due = "tomorrow".into();
	assert_eq!(
		validate(&draft).unwrap().due,
		Some(crate::clock::now().date_naive() + Duration::days(1))
	);
}

#[test]
fn quick_add_previews_roll_back_and_tab_commits_only_its_token() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("Plan @home !1 tomorrow".into()));
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(tb::metadata(draft.event.as_ref().unwrap()).labels, ["home"]);
	assert!(!state.task_editor().date.is_empty());
	let _ = update(&mut state, Action::AcceptToken(5..10));
	assert_eq!(
		state.inbox.draft.as_ref().unwrap().title,
		"Plan  !1 tomorrow"
	);
	let _ = update(&mut state, Action::Title("Plan".into()));
	let draft = state.inbox.draft.as_ref().unwrap();
	let metadata = tb::metadata(draft.event.as_ref().unwrap());
	assert_eq!(metadata.labels, ["home"]);
	assert_eq!(metadata.priority, Some(tb::Priority::P3));
	assert!(state.task_editor().date.is_empty());
	let _ = update(&mut state, Action::Title("Plan !2".into()));
	let _ = update(&mut state, Action::Title("Plan !1".into()));
	assert_eq!(
		tb::metadata(state.inbox.draft.as_ref().unwrap().event.as_ref().unwrap()).priority,
		Some(tb::Priority::P1)
	);
	let _ = update(&mut state, Action::Title("Plan".into()));
	assert_eq!(
		tb::metadata(state.inbox.draft.as_ref().unwrap().event.as_ref().unwrap()).priority,
		Some(tb::Priority::P3)
	);
}

#[test]
fn dismissed_quick_add_words_survive_edits_tab_and_save_without_metadata() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("Café @home tomorrow !1".into()));
	let _ = update(&mut state, Action::DismissToken(6..11));
	let _ = update(&mut state, Action::DismissToken(12..20));
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.title, "Café @home tomorrow !1");
	assert!(
		tb::metadata(draft.event.as_ref().unwrap())
			.labels
			.is_empty()
	);
	assert!(state.task_editor().date.is_empty());
	assert_eq!(draft.quick_tokens(&state.config.projects).len(), 1);

	let _ = update(
		&mut state,
		Action::Title("Plan Café @home tomorrow !1".into()),
	);
	let _ = update(
		&mut state,
		Action::Title("Plan Café @home tomorrow !1 @home".into()),
	);
	// The second occurrence still applies; accepting it must preserve the
	// dismissal on the first occurrence as its byte position changes.
	let _ = update(&mut state, Action::AcceptToken(0..4)); // stale/invalid: ignored
	let draft = state.inbox.draft.as_ref().unwrap();
	let tokens = draft.quick_tokens(&state.config.projects);
	assert_eq!(tokens.len(), 2);
	let _ = update(&mut state, Action::AcceptToken(tokens[0].range.clone()));
	// Not `Action::Create`: that would write a real task to Google.
	assert!(prepare_create(&mut state).is_some());
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.title, "Plan Café @home tomorrow");
	let metadata = tb::metadata(draft.event.as_ref().unwrap());
	assert_eq!(metadata.labels, ["home"]); // from the second occurrence
	assert_eq!(metadata.priority, Some(tb::Priority::P1));
	assert!(draft.due.is_empty());
}

#[test]
fn editing_a_dismissed_occurrence_allows_detection_again() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("Plan tomorrow tomorrow".into()));
	let _ = update(&mut state, Action::DismissToken(5..13));
	assert_eq!(
		state
			.inbox
			.draft
			.as_ref()
			.unwrap()
			.quick_tokens(&state.config.projects)
			.len(),
		1
	);
	let _ = update(&mut state, Action::DismissToken(14..22));
	assert!(state.task_editor().date.is_empty());
	let _ = update(&mut state, Action::Title("Plan today tomorrow".into()));
	let draft = state.inbox.draft.as_ref().unwrap();
	let tokens = draft.quick_tokens(&state.config.projects);
	assert_eq!(tokens.len(), 1);
	assert_eq!(&draft.title[tokens[0].range.clone()], "today");
	assert_eq!(
		state.task_editor().date,
		crate::clock::now().date_naive().to_string()
	);
}

#[test]
fn saving_cleans_syntax_and_trailing_whitespace_before_validation() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("  @home tomorrow !1  ".into()));
	// Metadata alone cannot accidentally create a nameless task.
	let _ = update(&mut state, Action::Create);
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.title, "");
	assert_eq!(draft.error.as_ref().unwrap().message, "A task needs a name");
	assert_eq!(tb::metadata(draft.event.as_ref().unwrap()).labels, ["home"]);
	let _ = update(&mut state, Action::Title("Call bank   ".into()));
	assert_eq!(
		validate(state.inbox.draft.as_ref().unwrap()).unwrap().title,
		"Call bank"
	);
}

#[test]
fn a_new_task_repeats_from_its_due_date_or_from_today() {
	use crate::recurrence::{Action as Repeat, RepeatMode};
	let mut state = state();
	let original = state.calendar.events.clone();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("Water the plants".into()));
	let repeat = |state: &mut State, action| {
		crate::task_editor::update(
			state,
			crate::task_editor::Action::Repeat(DRAFT_ID.into(), action),
		)
	};
	// With no due date yet, repeating starts today.
	let _ = repeat(&mut state, Repeat::Repeat(RepeatMode::Daily));
	let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	assert_eq!(state.task_editor().date, today.to_string());
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.repeat.as_ref().unwrap().repeat, RepeatMode::Daily);
	assert_eq!(draft.event.as_ref().unwrap().start.date_naive(), today);
	let _ = repeat(&mut state, Repeat::Interval("2".into()));
	let mut ready = state.inbox.draft.as_ref().unwrap().clone();
	ready.due = state.task_editor().date.clone();
	let rule = validate(&ready).unwrap().repeat.unwrap();
	assert_eq!(rule.interval, "2");
	// Nothing is written before the task is added.
	assert_eq!(state.calendar.events, original);

	// Clearing the due date clears the repeat that started on it.
	let _ = tb::update(
		&mut state,
		tb::Action::DueDate(DRAFT_ID.into(), String::new()),
	);
	let draft = state.inbox.draft.as_ref().unwrap();
	assert!(draft.repeat.is_none());
	let mut ready = draft.clone();
	ready.due = state.task_editor().date.clone();
	assert!(validate(&ready).unwrap().repeat.is_none());

	// A repeat turned off is no repeat.
	let _ = repeat(&mut state, Repeat::Repeat(RepeatMode::Weekly));
	let _ = repeat(&mut state, Repeat::Repeat(RepeatMode::Never));
	let mut ready = state.inbox.draft.as_ref().unwrap().clone();
	ready.due = state.task_editor().date.clone();
	assert!(validate(&ready).unwrap().repeat.is_none());
}

#[test]
fn full_editor_stages_metadata_and_times_without_touching_calendar_tasks() {
	let mut state = state();
	let original = state.calendar.events.clone();
	state.task_editor_mut().date = "2026-10-01".into();
	state.task_operations.busy.insert("task:previous");
	let project = state.config.projects.add("Work".into());
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("Prepare exam".into()));
	use tb::Action as T;
	for action in [
		T::ProjectAdd(DRAFT_ID.into(), project),
		T::AddLabel(DRAFT_ID.into(), "study".into()),
		T::Priority(DRAFT_ID.into(), Some(tb::Priority::P1)),
		T::Location(DRAFT_ID.into(), Some(7)),
		T::DueDate(DRAFT_ID.into(), "2026-11-03".into()),
		T::DueAllDay(DRAFT_ID.into(), calendar::all_day::Mode::Intraday),
		T::DueStart(DRAFT_ID.into(), "10:00".into()),
		T::DueEnd(DRAFT_ID.into(), "11:00".into()),
		T::Deadline(DRAFT_ID.into(), "2026-11-04 14:00".into()),
	] {
		let _ = tb::update(&mut state, action);
	}
	let _ = update(
		&mut state,
		Action::Description(crate::editor::Action::Editor(
			iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert('!')),
		)),
	);
	let task = state.inbox.draft.as_ref().unwrap().event.as_ref().unwrap();
	let metadata = tb::metadata(task);
	assert_eq!(metadata.projects, vec![project]);
	assert_eq!(metadata.minutes, 60);
	assert_eq!(metadata.labels, vec!["study"]);
	assert_eq!(metadata.priority, Some(tb::Priority::P1));
	assert_eq!(metadata.location, Some(7));
	assert_eq!(task.details.description, "!");
	let mut ready = state.inbox.draft.as_ref().unwrap().clone();
	ready.due = state.task_editor().date.clone();
	ready.deadline = state.task_editor().deadline.clone();
	let ready = validate(&ready).unwrap();
	assert_eq!(tb::metadata(ready.event.as_ref().unwrap()), metadata);
	assert_eq!(ready.deadline.unwrap().value(), "2026-11-04 14:00");
	assert!(!task.all_day);
	assert_eq!(task.end - task.start, Duration::hours(1));
	assert_eq!(state.task_editor().deadline, "2026-11-04 14:00");
	assert_eq!(state.calendar.events, original);
	assert!(state.task_operations.busy.contains_task("task:previous"));
	let _ = tb::update(
		&mut state,
		tb::Action::SavedMany("task:previous".into(), Err("Offline".into())),
	);
	let _ = update(&mut state, Action::Cancel);
	assert!(state.inbox.draft.is_none());
	assert!(state.task_operations.busy.is_empty());
	assert_eq!(state.task_editor().date, "2026-10-01");
	assert_eq!(state.calendar.events, original);
}

#[test]
fn inbox_sorts_both_timestamps_in_both_directions_with_unknowns_last() {
	let mut state = state();
	let early = chrono::DateTime::parse_from_rfc3339("2026-10-29T12:00:00-07:00")
		.unwrap()
		.to_utc();
	let late = early + Duration::seconds(1);
	let mut a = task("a", "inbox", UNDATED);
	let mut b = task("b", "inbox", UNDATED);
	for (event, created_at, updated_at) in [(&mut a, early, late), (&mut b, late, early)] {
		event.details.task_data = Some(task_db::TaskData {
			id: 100,
			metadata: tb::Metadata {
				created_at: Some(created_at),
				..Default::default()
			},
		});
		event.details.task_updated_at = Some(updated_at);
	}
	state.calendar.events = vec![task("unknown", "inbox", UNDATED), b, a];
	for (sort, expected) in [
		(InboxSort::CreatedAscending, ["a", "b", "unknown"]),
		(InboxSort::CreatedDescending, ["b", "a", "unknown"]),
		(InboxSort::ModifiedAscending, ["b", "a", "unknown"]),
		(InboxSort::ModifiedDescending, ["a", "b", "unknown"]),
	] {
		state.config.calendar.inbox_sort = sort;
		assert_eq!(
			tasks(&state)
				.iter()
				.map(|e| e.title.as_str())
				.collect::<Vec<_>>(),
			expected
		);
		let saved = toml::to_string(&state.config.calendar).unwrap();
		let restored: crate::config::CalendarSettings = toml::from_str(&saved).unwrap();
		assert_eq!(restored.inbox_sort, sort);
	}
	// Equal timestamps use title then identity, independent of fetch order.
	state.calendar.events[1].details.task_updated_at = Some(late);
	state.config.calendar.inbox_sort = InboxSort::ModifiedDescending;
	assert_eq!(tasks(&state)[0].title, "a");
	state.calendar.events.reverse();
	assert_eq!(tasks(&state)[0].title, "a");
}

#[test]
fn today_only_lists_active_tasks_without_a_slot_across_lists() {
	let mut state = state();
	let today = crate::clock::now().date_naive();
	let mut done = task("done", "inbox", today);
	done.completed = true;
	let mut timed = task("timed", "projects", today);
	timed.all_day = false;
	let mut blocked = task("blocked", "projects", today);
	blocked.details.task_data = Some(task_db::TaskData {
		id: 101,
		metadata: tb::Metadata {
			block: Some("block".into()),
			..Default::default()
		},
	});
	let mut scheduled = task("scheduled", "inbox", today);
	scheduled.id = "scheduled".into();
	scheduled.calendar_id = "calendar".into();
	scheduled.all_day = false;
	scheduled.details.task_data = Some(task_db::TaskData {
		id: 102,
		metadata: tb::Metadata {
			..Default::default()
		},
	});
	let mut ignored = task("ignored", "inbox", today);
	ignored.details.task_data = Some(task_db::TaskData {
		id: 103,
		metadata: tb::Metadata {
			ignored: true,
			..Default::default()
		},
	});
	let mut overdue = task("overdue", "inbox", today);
	overdue.details.description = "".into();
	overdue
		.details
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
	let mut event = task("event", "calendar", today);
	event.id = "event".into();
	event.calendar_id = "calendar".into();
	state.calendar.events = vec![
		task("b", "projects", today),
		task("a", "inbox", today),
		task("yesterday", "inbox", today.pred_opt().unwrap()),
		task("tomorrow", "inbox", today.succ_opt().unwrap()),
		task("undated", "inbox", UNDATED),
		done,
		timed,
		blocked,
		scheduled,
		ignored,
		overdue,
		event,
	];
	assert_eq!(
		today_tasks(&state)
			.iter()
			.map(|task| task.title.as_str())
			.collect::<Vec<_>>(),
		["a", "b"]
	);
	assert!(
		unfinished_tasks(&state)
			.iter()
			.any(|task| task.title == "overdue")
	);
}

#[test]
fn unfinished_is_past_a_deadline_or_an_earlier_day_across_lists() {
	let mut state = state();
	let today = day("2026-10-30");
	let now = calendar::at_clock(today, 12, 0);
	let mut timed = task("timed", "triaged", today);
	timed.all_day = false;
	timed.start = now - Duration::minutes(1);
	let mut at_now = timed.clone();
	at_now.id = "task:now".into();
	at_now.start = now;
	let mut future = timed.clone();
	future.id = "task:future".into();
	future.start = now + Duration::minutes(1);
	let mut deadline = task("deadline", "inbox", UNDATED);
	deadline.details.description = "".into();
	deadline
		.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline =
		Some(zenosyne_core::calendar::deadline::parse_input("2026-10-30 11:59").unwrap());
	let mut later_deadline = deadline.clone();
	later_deadline.id = "task:later".into();
	later_deadline.details.description = "".into();
	later_deadline
		.details
		.task_data
		.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline =
		Some(zenosyne_core::calendar::deadline::parse_input("2026-10-30 12:01").unwrap());
	let mut done = task("done", "inbox", today.pred_opt().unwrap());
	done.completed = true;
	let mut ignored = task("ignored", "inbox", today.pred_opt().unwrap());
	ignored.details.task_data = Some(task_db::TaskData {
		id: 101,
		metadata: tb::Metadata {
			ignored: true,
			..Default::default()
		},
	});
	let mut event = task("event", "calendar", today.pred_opt().unwrap());
	event.id = "event".into();
	event.calendar_id = "calendar".into();
	// A task on the calendar rather than in Google Tasks.
	let mut on_calendar = event.clone();
	on_calendar.id = "on-calendar".into();
	on_calendar.title = "on calendar".into();
	on_calendar.details.task_data = Some(task_db::TaskData {
		id: 102,
		metadata: Default::default(),
	});
	state.calendar.events = vec![
		task("yesterday", "projects", today.pred_opt().unwrap()),
		task("today", "inbox", today),
		task("tomorrow", "backlog", today.succ_opt().unwrap()),
		task("undated", "inbox", UNDATED),
		timed,
		at_now,
		future,
		deadline,
		later_deadline,
		done,
		ignored,
		event,
		on_calendar,
	];
	assert_eq!(
		unfinished_tasks_at(&state, now)
			.iter()
			.map(|t| t.title.as_str())
			.collect::<Vec<_>>(),
		["deadline", "on calendar", "yesterday"]
	);
	// Once the planning day is over, what was planned for it is unfinished.
	let tomorrow = today.succ_opt().unwrap();
	let hour = state.config.calendar.day_start_hour();
	assert!(
		unfinished_tasks_at(&state, calendar::at_clock(tomorrow, hour, 0))
			.iter()
			.any(|task| task.title == "today")
	);
}

#[test]
fn only_undated_tasks_on_the_inbox_list_are_untriaged() {
	let mut state = state();
	let mut done = task("done", "inbox", UNDATED);
	done.completed = true;
	state.calendar.events = vec![
		task("fresh", "inbox", UNDATED),
		task("planned", "inbox", day("2026-11-02")),
		task("elsewhere", "projects", UNDATED),
		done,
	];
	let titles: Vec<_> = tasks(&state).iter().map(|t| t.title.as_str()).collect();
	assert_eq!(titles, ["fresh"]);
}

#[test]
fn a_task_given_a_block_or_a_schedule_is_triaged() {
	let mut state = state();
	let mut blocked = task("blocked", "inbox", UNDATED);
	let mut data = crate::task_db::TaskData {
		id: 100,
		metadata: Default::default(),
	};
	data.metadata.block = Some("work/block".into());
	blocked.details.task_data = Some(data);
	state.calendar.events = vec![blocked];
	assert!(tasks(&state).is_empty());
}

#[test]
fn triaged_tasks_are_the_ones_on_the_triaged_list() {
	let mut state = state();
	state.calendar.calendars.push(Calendar {
		id: "tasks:triaged".into(),
		name: "Triaged".into(),
		color: calendar::colors::TASK,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	let mut ready = task("ready", "triaged", UNDATED);
	ready.title = "Research outline".into();
	state.calendar.events = vec![task("fresh", "inbox", UNDATED), ready];
	assert_eq!(
		triaged_tasks(&state)
			.iter()
			.map(|task| task.title.as_str())
			.collect::<Vec<_>>(),
		["Research outline"]
	);

	// A chosen list replaces the one named Triaged.
	state.config.calendar.triaged_list = Some("tasks:mine".into());
	state.calendar.events.push(task("mine", "mine", UNDATED));
	assert_eq!(triaged_tasks(&state).len(), 1);
}

#[test]
fn a_chosen_list_replaces_the_one_named_inbox() {
	let mut state = state();
	state.calendar.events = vec![task("a", "inbox", UNDATED), task("b", "mine", UNDATED)];
	state.config.calendar.inbox_list = Some("tasks:mine".into());
	let titles: Vec<_> = tasks(&state).iter().map(|t| t.title.clone()).collect();
	assert_eq!(titles, ["b"]);
	state.config.calendar.inbox_list = Some("mine".into());
	assert_eq!(tasks(&state).len(), 1);
}

#[test]
fn the_list_a_task_was_just_created_on_counts_before_a_sync() {
	let mut state = state();
	state.calendar.calendars.clear();
	state.calendar.events = vec![task("a", "new-list", UNDATED)];
	assert!(tasks(&state).is_empty());
	let event = task("b", "new-list", UNDATED);
	let _ = created(&mut state, Ok(event));
	assert_eq!(tasks(&state).len(), 2);
}

#[test]
fn the_new_something_popup_opens_and_closes() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	assert!(state.inbox.draft.is_some());
	let _ = update(&mut state, Action::Title("Call the bank".into()));
	let _ = update(&mut state, Action::Cancel);
	assert!(state.inbox.draft.is_none());
	let _ = update(&mut state, Action::NewTask);
	assert_eq!(state.inbox.draft.as_ref().unwrap().title, "");
}

#[test]
fn a_pasted_link_is_read_and_a_typed_one_waits() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title(THREAD.into()));
	let draft = state.inbox.draft.as_ref().unwrap();
	assert!(draft.fetching);
	assert_eq!(draft.source.as_ref().unwrap().url, THREAD);

	let mut state = self::state();
	let _ = update(&mut state, Action::NewTask);
	// One more character at a time is typing, not pasting.
	state.inbox.draft.as_mut().unwrap().title = THREAD[..THREAD.len() - 1].into();
	let _ = update(&mut state, Action::Title(THREAD.into()));
	let draft = state.inbox.draft.as_ref().unwrap();
	assert!(!draft.fetching);
	assert!(draft.source.is_some());
}

fn details(title: &str) -> integrations::Details {
	integrations::Details {
		title: title.into(),
		deadline: None,
		due: None,
	}
}

#[test]
fn what_an_integration_finds_fills_only_what_was_left_empty() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title(THREAD.into()));
	let _ = update(&mut state, Action::Due("2026-11-03".into()));
	let lookup = state.inbox.lookups;
	let found = integrations::Details {
		title: "Quarterly report".into(),
		deadline: Some(deadline::parse_input("2026-11-10 17:00").unwrap()),
		due: Some(day("2026-11-04")),
	};
	let _ = update(&mut state, Action::Fetched(lookup, Ok(found)));
	let draft = state.inbox.draft.as_ref().unwrap();
	assert!(!draft.fetching);
	assert_eq!(draft.title, "Quarterly report");
	assert_eq!(draft.deadline, "2026-11-10 17:00");
	assert_eq!(draft.due, "2026-11-03");
	assert!(draft.source.is_some());
}

#[test]
fn a_title_the_person_wrote_is_not_replaced_by_a_late_answer() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title(THREAD.into()));
	let lookup = state.inbox.lookups;
	let _ = update(&mut state, Action::Title("My own words".into()));
	let _ = update(
		&mut state,
		Action::Fetched(lookup, Ok(details("Subject line"))),
	);
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.title, "My own words");
	assert!(draft.source.is_some());
}

#[test]
fn an_answer_for_an_older_link_or_a_closed_popup_is_ignored() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title(THREAD.into()));
	let stale = state.inbox.lookups;
	let _ = update(&mut state, Action::Cancel);
	let _ = update(&mut state, Action::Fetched(stale, Ok(details("Old"))));
	assert!(state.inbox.draft.is_none());
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Fetched(stale, Ok(details("Old"))));
	assert_eq!(state.inbox.draft.as_ref().unwrap().title, "");
}

#[test]
fn a_failed_read_keeps_the_link_and_says_why() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title(THREAD.into()));
	let lookup = state.inbox.lookups;
	let _ = update(
		&mut state,
		Action::Fetched(lookup, Err("Reconnect Google".into())),
	);
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.title, THREAD);
	assert_eq!(draft.error.as_ref().unwrap().message, "Reconnect Google");
	assert!(!draft.fetching);
}

#[test]
fn the_popup_checks_its_fields_before_anything_is_sent() {
	let mut draft = Draft::default();
	assert_eq!(
		validate(&draft).err().as_deref(),
		Some("A task needs a name")
	);
	draft.title = "Pay rent".into();
	assert!(validate(&draft).is_ok());
	draft.deadline = "soon".into();
	assert!(validate(&draft).unwrap_err().contains("YYYY-MM-DD"));
	draft.deadline = "2026-11-01 09:00".into();
	draft.due = "nonsense".into();
	assert_eq!(
		validate(&draft).err().as_deref(),
		Some("Enter a due date as YYYY-MM-DD or a date like tomorrow")
	);
	draft.due = "2026-10-30".into();
	let task = validate(&draft).unwrap();
	assert_eq!(task.due, Some(day("2026-10-30")));
	assert_eq!(task.deadline.unwrap().value(), "2026-11-01 09:00");
	assert!(task.source.is_none());
	draft.title = format!("  {THREAD} ");
	assert_eq!(validate(&draft).unwrap().source.unwrap().url, THREAD);
	draft.title = "x".repeat(MAX_TITLE_CHARS + 1);
	assert!(validate(&draft).unwrap_err().contains("at most"));
}

#[test]
fn an_invalid_task_stays_in_the_popup_with_its_error() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Create);
	let draft = state.inbox.draft.as_ref().unwrap();
	assert!(!draft.saving);
	assert_eq!(draft.error.as_ref().unwrap().message, "A task needs a name");
}

#[test]
fn a_manually_created_task_joins_the_inbox_pending_and_closes_the_popup() {
	let mut state = state();
	let _ = update(&mut state, Action::NewTask);
	let _ = update(&mut state, Action::Title("File the receipt".into()));
	let (settings, task) = prepare_create(&mut state).unwrap();
	let saved = write(&settings, task);
	let revision = state.task_operations.revision;
	let _ = created(&mut state, saved.map_err(Into::into));
	assert!(state.inbox.draft.is_none());
	assert_eq!(state.task_operations.revision, revision + 1);
	let shown = tasks(&state);
	assert_eq!(shown.len(), 1);
	assert_eq!(shown[0].title, "File the receipt");
	assert!(shown[0].details.sending);

	let _ = update(&mut state, Action::NewTask);
	let _ = created(&mut state, Err("Google: nope".into()));
	let draft = state.inbox.draft.as_ref().unwrap();
	assert_eq!(draft.error.as_ref().unwrap().message, "Google: nope");
	assert!(!draft.saving);
}

#[test]
fn the_day_chooser_opens_per_task_and_rejects_bad_days() {
	let mut state = state();
	let _ = update(&mut state, Action::ChooseDay("task:a".into()));
	assert_eq!(state.inbox.scheduling.as_deref(), Some("task:a"));
	let _ = update(&mut state, Action::ChooseDay("task:b".into()));
	assert_eq!(state.inbox.scheduling.as_deref(), Some("task:b"));
	let _ = update(&mut state, Action::ChooseDay("task:b".into()));
	assert_eq!(state.inbox.scheduling, None);

	let _ = update(&mut state, Action::ChooseDay("task:a".into()));
	let _ = update(&mut state, Action::Date("next week".into()));
	let _ = update(&mut state, Action::ScheduleTyped("task:a".into()));
	assert_eq!(state.inbox.scheduling.as_deref(), Some("task:a"));
	assert!(state.inbox.error.as_deref().unwrap().contains("YYYY-MM-DD"));
}

#[test]
fn choosing_a_day_hands_the_task_to_scheduling() {
	let mut state = state();
	state.calendar.events = vec![task("a", "inbox", UNDATED)];
	let _ = update(&mut state, Action::ChooseDay("task:a".into()));
	let _ = update(
		&mut state,
		Action::ScheduleOn("task:a".into(), day("2026-11-03")),
	);
	assert_eq!(state.inbox.scheduling, None);
	// The write is in flight, so the task is held until Google answers.
	assert!(state.task_operations.busy.contains_task("task:a"));
}

#[test]
fn the_quick_days_are_today_tomorrow_and_the_next_monday() {
	// A Monday, a Wednesday and a Sunday.
	for (today, monday) in [
		("2026-10-26", "2026-11-02"),
		("2026-10-28", "2026-11-02"),
		("2026-11-01", "2026-11-02"),
	] {
		let days = quick_days(day(today));
		assert_eq!(days[0].1, day(today));
		assert_eq!(days[1].1, day(today) + Duration::days(1));
		assert_eq!(days[2].1, day(monday));
	}
}

#[test]
fn the_month_picker_opens_on_this_month_and_steps_through_the_others() {
	let mut state = state();
	let this_month = calendar::first_of_month(calendar::day_at(
		crate::clock::now(),
		state.config.calendar.day_start_hour(),
	));
	let _ = update(&mut state, Action::TogglePicker("task:a".into()));
	assert_eq!(state.inbox.picker, Some(("task:a".into(), this_month)));
	let _ = update(&mut state, Action::PickerShift(1));
	let _ = update(&mut state, Action::PickerShift(1));
	let _ = update(&mut state, Action::PickerShift(-3));
	let last_month = this_month - chrono::Months::new(1);
	assert_eq!(state.inbox.picker, Some(("task:a".into(), last_month)));
	// Another task starts again from this month; the same one closes it.
	let _ = update(&mut state, Action::TogglePicker("task:b".into()));
	assert_eq!(state.inbox.picker, Some(("task:b".into(), this_month)));
	let _ = update(&mut state, Action::TogglePicker("task:b".into()));
	assert_eq!(state.inbox.picker, None);
	// Nothing to step while it is closed.
	let _ = update(&mut state, Action::PickerShift(1));
	assert_eq!(state.inbox.picker, None);
}

#[test]
fn a_day_picked_in_the_month_plans_the_task_and_closes_the_picker() {
	let mut state = state();
	state.calendar.events = vec![task("a", "inbox", UNDATED)];
	let _ = update(&mut state, Action::TogglePicker("task:a".into()));
	let _ = update(
		&mut state,
		Action::ScheduleOn("task:a".into(), day("2026-11-12")),
	);
	assert_eq!(state.inbox.picker, None);
	assert!(state.task_operations.busy.contains_task("task:a"));
}

#[test]
fn the_list_choice_is_remembered() {
	let mut state = state();
	let _ = update(&mut state, Action::List(Some("tasks:mine".into())));
	assert_eq!(
		state.config.calendar.inbox_list.as_deref(),
		Some("tasks:mine")
	);
	let _ = update(&mut state, Action::List(None));
	assert_eq!(state.config.calendar.inbox_list, None);
}

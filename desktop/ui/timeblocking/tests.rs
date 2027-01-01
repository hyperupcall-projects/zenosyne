use super::*;
use crate::calendar;
use iced::{Point, Size, mouse};

#[test]
fn the_recurring_prompt_offers_both_moves_and_cancel() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("read", "Read a book"));
	state.timeblocking.pending_recurring = Some(tb::PendingRecurring {
		item: tb::RecurringItem::Habit("read".into()),
		block: "standup".into(),
	});
	for (label, expected) in [
		("Just this day", Some(false)),
		("Move this habit and delete later occurrences", Some(true)),
		("Cancel", None),
	] {
		let size = Size::new(360.0, 900.0);
		let metrics = Metrics::of(size);
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			recurring_confirmation(&state, &metrics),
		);
		let _ = ui.click(label).unwrap();
		let message = ui.into_messages().next();
		match expected {
			Some(future) => assert!(matches!(
				message,
				Some(Message::TimeBlocking(Action::MoveRecurring(f))) if f == future
			)),
			None => assert!(matches!(
				message,
				Some(Message::TimeBlocking(Action::CancelRecurring))
			)),
		}
	}
}

#[test]
fn the_drag_into_block_prompt_offers_this_following_all_and_cancel() {
	use calendar::SaveScope;
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let habit = state.calendar.event_mut("lunch").unwrap();
	habit.details.habit = true;
	habit.details.recurring_event_id = Some("lunch-series".into());
	state.timeblocking.pending_into = Some(tb::PendingInto {
		item: "lunch".into(),
		block: "standup".into(),
	});
	for (label, expected) in [
		("This habit", Some(SaveScope::Current)),
		(
			"This and following habits",
			Some(SaveScope::CurrentAndFuture),
		),
		("All habits", Some(SaveScope::All)),
		("Cancel", None),
	] {
		let size = Size::new(360.0, 900.0);
		let metrics = Metrics::of(size);
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			into_confirmation(&state, &metrics),
		);
		assert!(ui.find("Move repeating habit into the time block?").is_ok());
		let _ = ui.click(label).unwrap();
		let message = ui.into_messages().next();
		match expected {
			Some(scope) => assert!(
				matches!(
					message,
					Some(Message::TimeBlocking(Action::IntoBlockScoped(s))) if s == scope
				),
				"{label}: {message:?}"
			),
			None => assert!(matches!(
				message,
				Some(Message::TimeBlocking(Action::CancelIntoBlock))
			)),
		}
	}
	// Taken away by a sync meanwhile, it can still be put away.
	state.calendar.events.retain(|event| event.id != "lunch");
	let size = Size::new(360.0, 900.0);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		into_confirmation(&state, &Metrics::of(size)),
	);
	let _ = ui.click("Cancel").unwrap();
	assert!(matches!(
		ui.into_messages().next(),
		Some(Message::TimeBlocking(Action::CancelIntoBlock))
	));
}

#[test]
fn a_repeating_block_asks_whether_new_tasks_repeat_and_marks_those_that_do() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let block = state.calendar.event("standup").unwrap().clone();
	state.config.calendar.app_calendar = Some(block.calendar_id.clone());
	let size = Size::new(360.0, 1200.0);
	let metrics = Metrics::of(size);
	state.timeblocking.block = Some("standup".into());
	{
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			panel(&state, &metrics),
		);
		assert!(ui.find("Link task frequency with time block").is_err());
	}
	state
		.calendar
		.event_mut("standup")
		.unwrap()
		.details
		.recurring_event_id = Some("standup-series".into());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "deep_1".into();
	task.calendar_id = block.calendar_id.clone();
	task.details.recurring_event_id = Some("deep".into());
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: tb::Metadata {
			block_series: Some(format!("{}/standup-series", block.calendar_id)),
			minutes: 30,
			..Default::default()
		},
	});
	let title = task.title.clone();
	let mut rail = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		panel(&state, &metrics),
	);
	let _ = rail.click(title.as_str()).unwrap();
	let action = rail
		.into_messages()
		.find_map(|message| match message {
			Message::TimeBlocking(
				action @ Action::ClockRail(crate::timeblocking::clock_rail::Action::Item(_)),
			) => Some(action),
			_ => None,
		})
		.expect("task opens inline on the rail");
	let _ = tb::update(&mut state, action);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		panel(&state, &metrics),
	);
	assert!(ui.find("Link task frequency with time block").is_ok());
	assert!(ui.find("↻ Repeats with this block").is_ok());
	assert!(ui.find("↑ Move earlier").is_ok());
	assert!(ui.find("↓ Move later").is_ok());
	let _ = ui.click("Stop from this day").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::StopRepeating(id)) if id == "deep_1"
	)));

	// A one-off in it offers to repeat with it instead.
	let key = tb::block_key(state.calendar.event("standup").unwrap());
	let task = state.calendar.event_mut("deep_1").unwrap();
	task.details.recurring_event_id = None;
	let meta = &mut task.details.task_data.as_mut().unwrap().metadata;
	meta.block_series = None;
	meta.block = Some(key);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		panel(&state, &metrics),
	);
	assert!(ui.find("↻ Repeats with this block").is_err());
	assert!(ui.find("This day only").is_ok());
	let _ = ui.click("Repeat from this day").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::RepeatWithBlock(task, block))
			if task == "deep_1" && block == "standup"
	)));
}

#[test]
fn repeating_a_habit_with_its_block_is_confirmed_or_cancelled() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.timeblocking.pending_join = Some(tb::PendingJoin {
		task: "deep".into(),
		block: "standup".into(),
	});
	for (label, confirm) in [("Repeat with this block", true), ("Cancel", false)] {
		let size = Size::new(360.0, 900.0);
		let metrics = Metrics::of(size);
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			join_confirmation(&state, &metrics),
		);
		let _ = ui.click(label).unwrap();
		let message = ui.into_messages().next();
		assert!(match message {
			Some(Message::TimeBlocking(Action::ConfirmRepeatWithBlock)) => confirm,
			Some(Message::TimeBlocking(Action::CancelRepeatWithBlock)) => !confirm,
			_ => false,
		});
	}
}

#[test]
fn a_task_offers_the_repeat_controls_unless_its_block_or_series_owns_them() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: Default::default(),
	});
	let size = Size::new(450.0, 1400.0);
	let metrics = Metrics::of(size);
	let render = |state: &State| {
		let task = state.calendar.event("task:deep").unwrap();
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			fields(state, task, &metrics),
		);
		let found = ui.find("Repeat").is_ok();
		let message = ui
			.click("Repeat")
			.ok()
			.and_then(|_| ui.into_messages().next());
		(found, message)
	};
	let (found, message) = render(&state);
	assert!(found);
	assert!(matches!(
		message,
		Some(Message::TaskEditor(crate::task_editor::Action::Repeat(id, crate::recurrence::Action::Repeat(crate::recurrence::RepeatMode::Weekly))))
			if id == "task:deep"
	));

	let task = state.calendar.event_mut("task:deep").unwrap();
	task.details.task_data.as_mut().unwrap().metadata.block = Some("app/standup".into());
	assert!(!render(&state).0);
	let task = state.calendar.event_mut("task:deep").unwrap();
	task.details.task_data.as_mut().unwrap().metadata.block = None;
	task.details.recurring_event_id = Some("series".into());
	assert!(!render(&state).0);
}

#[test]
fn a_task_in_a_block_shows_its_scheduling_grayed_out() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: tb::Metadata {
			minutes: 30,
			..Default::default()
		},
	});
	state.task_editor_mut().date = "2026-10-29".into();
	let reason = "Scheduled by its time block. Change it from the time block.";
	let size = Size::new(450.0, 1400.0);
	let metrics = Metrics::of(size);
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		fields(&state, task, &metrics),
	);
	assert!(ui.find(reason).is_err());
	let day =
		crate::ui::controls::day_caption(chrono::NaiveDate::from_ymd_opt(2026, 10, 29).unwrap());
	let _ = ui.click(day.as_str()).unwrap();
	assert!(ui.into_messages().next().is_some());

	let task = state.calendar.event_mut("task:deep").unwrap();
	task.details.task_data.as_mut().unwrap().metadata.block = Some("work/standup".into());
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		fields(&state, task, &metrics),
	);
	assert!(ui.find(reason).is_ok());
	assert!(ui.find("Repeat from this day").is_err());
	let _ = ui.click(day.as_str());
	assert!(
		ui.into_messages()
			.all(|message| matches!(message, Message::Ignored))
	);

	// A calendar task in a repeating block can start repeating with it.
	let block = state.calendar.event_mut("standup").unwrap();
	block.details.recurring_event_id = Some("standup-series".into());
	let (key, calendar_id) = (tb::block_key(block), block.calendar_id.clone());
	let task = state.calendar.event_mut("task:deep").unwrap();
	task.id = "deep".into();
	task.calendar_id = calendar_id;
	task.details.task_data.as_mut().unwrap().metadata.block = Some(key);
	let task = state.calendar.event("deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		fields(&state, task, &metrics),
	);
	assert!(ui.find(reason).is_ok());
	let _ = ui.click("Repeat from this day").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::RepeatWithBlock(task, block))
			if task == "deep" && block == "standup"
	)));
}

#[test]
fn available_habits_browses_library_and_adds_selected_habit() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	// A library habit is available without any calendar series, even if
	// hidden by the Habits tab's filters.
	state.habits.library.hide_completed = true;
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("read", "Read a book"));
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("walk", "Take a walk"));
	let size = Size::new(450.0, 900.0);
	let metrics = Metrics::of(size);
	let block = state.calendar.event("standup").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		available_habits(&state, block, "", &metrics),
	);
	assert!(ui.find("Read a book").is_ok());
	assert!(ui.find("Take a walk").is_ok());
	drop(ui);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		available_habits(&state, block, "book", &metrics),
	);
	assert!(ui.find("Take a walk").is_err());
	ui.click("+").unwrap();
	assert!(ui.into_messages().any(|message| matches!(message, Message::TimeBlocking(Action::AddHabit(id, block)) if id == "read" && block == "standup")));
	let block_key = tb::block_key(state.calendar.event("standup").unwrap());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:read".into();
	task.calendar_id = "tasks:list".into();
	task.details.task_data = Some(zenosyne_core::task_db::TaskData {
		id: 1,
		metadata: tb::Metadata {
			habit_id: Some("read".into()),
			block: Some(block_key),
			..Default::default()
		},
	});
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		available_habits(
			&state,
			state.calendar.event("standup").unwrap(),
			"book",
			&metrics,
		),
	);
	assert!(ui.find("Read a book").is_err());
	assert!(ui.find("No matching habits").is_ok());
}

#[test]
fn all_tasks_offers_every_open_task_but_not_completed_ignored_or_already_here() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	task.title = "hh".into();
	task.all_day = false;
	let task = state.calendar.event("task:deep").unwrap().clone();
	let offers = |event: &Event, query| {
		let here = tb::metadata(event).block.as_deref() == Some("cal/here");
		offers_available(event, here, query, true, false)
	};
	assert!(offers(&task, ""));
	assert!(offers(&task, "hh"));
	assert!(!offers(&task, "zz"));

	let with_block = |block: &str| {
		let mut planned = task.clone();
		let mut meta = tb::metadata(&planned);
		meta.block = Some(block.into());
		planned.details.task_data = Some(zenosyne_core::task_db::TaskData {
			id: 1,
			metadata: meta,
		});
		planned
	};
	// Planned in another block, or against a block that no longer
	// resolves (such as a recurring series rather than one occurrence).
	assert!(offers(&with_block("cal/series"), "hh"));
	assert!(!offers(&with_block("cal/here"), "hh"));

	let mut done = task.clone();
	done.completed = true;
	assert!(!offers(&done, "hh"));
	let mut ignored = task.clone();
	let mut meta = tb::metadata(&ignored);
	meta.ignored = true;
	ignored.details.task_data = Some(zenosyne_core::task_db::TaskData {
		id: 1,
		metadata: meta,
	});
	assert!(!offers(&ignored, "hh"));
}

#[test]
fn inbox_button_moves_the_selected_task() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	let size = Size::new(320.0, 900.0);
	let metrics = Metrics::of(size);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		task_actions(&state, state.calendar.event("task:deep").unwrap(), &metrics),
	);
	ui.click("Move to inbox").unwrap();
	assert!(ui.into_messages().any(|message| matches!(message,
            Message::TimeBlocking(Action::MoveToInbox(id)) if id == "task:deep")));
}

#[test]
fn backlog_picker_offers_every_group_and_selects_the_task_destination() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	let size = Size::new(320.0, 900.0);
	let metrics = Metrics::of(size);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		task_actions(&state, state.calendar.event("task:deep").unwrap(), &metrics),
	);
	assert!(ui.find("Next week or two").is_err());
	ui.click("Move to backlog").unwrap();
	let message = ui.into_messages().next().unwrap();
	assert!(
		matches!(&message, Message::TimeBlocking(Action::BacklogPicker(id)) if id == "task:deep")
	);
	let _ = crate::app::update(&mut state, message);
	assert!(state.task_operations.busy.is_empty());
	for section in tb::BacklogSection::ALL {
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			task_actions(&state, state.calendar.event("task:deep").unwrap(), &metrics),
		);
		for group in tb::BacklogSection::ALL {
			assert!(ui.find(group.label()).is_ok(), "{}", group.label());
		}
		ui.click(section.label()).unwrap();
		assert!(ui.into_messages().any(|message| matches!(message,
                Message::TimeBlocking(Action::MoveToBacklog(id, choice))
                    if id == "task:deep" && choice == section)));
	}
	let _ = tb::update(&mut state, Action::BacklogPicker("task:deep".into()));
	assert!(state.task_editor().backlog_picker.is_none());
}

#[test]
fn task_title_click_starts_inline_editing() {
	let mut state = State::blank();
	state.calendar = crate::calendar::Store::with_snapshot(crate::calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	let metrics = Metrics::of(Size::new(450.0, 900.0));
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(450.0, 900.0),
		editable_title(&state, task, &metrics),
	);
	ui.click(task.title.as_str()).unwrap();
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::TaskEditor(crate::task_editor::Action::EditTitle)
	)));
}

fn dated_task_state() -> State {
	let mut state = State::blank();
	state.calendar = crate::calendar::Store::with_snapshot(crate::calendar::sample_snapshot());
	let task = state.calendar.event_mut("deep").unwrap();
	task.id = "task:deep".into();
	task.calendar_id = "tasks:list".into();
	state.task_editor_mut().date = "2026-10-29".into();
	state.task_editor_mut().deadline = "2026-10-30".into();
	state.task_editor_mut().start_time = "09:00".into();
	state.task_editor_mut().end_time = "09:30".into();
	state
}

#[test]
fn a_repeating_task_previews_its_repeat_and_chooses_a_deadline_for_each_occurrence() {
	use crate::calendar::deadline::{Deadline, Each};
	use crate::recurrence::{Action as Repeat, RepeatMode, Rule};
	use crate::task_editor::{Action, Preview};
	let size = Size::new(450.0, 900.0);
	let metrics = Metrics::of(size);
	let mut state = dated_task_state();
	// 2026-10-29 is a Thursday, and its deadline the Friday after.
	let day = chrono::NaiveDate::from_ymd_opt(2026, 10, 29).unwrap();
	state.calendar.event_mut("task:deep").unwrap().start = crate::calendar::at_clock(day, 9, 0);
	let mut rule = Rule::weekly(day);
	state.task_editor_mut().repeat = Some(rule.clone());
	let october = chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
	let sent = |ui: iced_test::Simulator<'_, Message>| {
		ui.into_messages()
			.filter_map(|m| match m {
				Message::TaskEditor(action) => Some(action),
				_ => None,
			})
			.collect::<Vec<_>>()
	};

	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		size,
		repeat_field(&state, task, &metrics),
	);
	ui.click("Preview").unwrap();
	assert!(sent(ui).iter().any(|a| matches!(
		a,
		Action::Preview(Some((Preview::Repeat, month))) if *month == october
	)));

	// Weekly: by a weekday.
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		size,
		deadline_field(&state, task, &metrics),
	);
	// Dropdowns draw their choice themselves, so the first deadline says it.
	for shown in [
		"Due by",
		"The first is due Fri, Oct 30.",
		"Set time",
		"Preview",
	] {
		assert!(ui.find(shown).is_ok(), "{shown}");
	}
	ui.click("Preview").unwrap();
	ui.click("Remove deadline").unwrap();
	let actions = sent(ui);
	assert!(actions.iter().any(|a| matches!(
		a,
		Action::Preview(Some((Preview::Deadline, month))) if *month == october
	)));
	assert!(actions.iter().any(|a| matches!(
		a,
		Action::RepeatDeadline(id, None) if id == "task:deep"
	)));

	// Daily, monthly and yearly each in their own terms, all keeping
	// the first deadline.
	for (mode, shown, not) in [
		(RepeatMode::Daily, "Due", Some("Due by")),
		(RepeatMode::Monthly, "of the month", None),
		(RepeatMode::Yearly, "Due by", Some("of the month")),
	] {
		rule.apply_action(Repeat::Repeat(mode), day);
		state.task_editor_mut().repeat = Some(rule.clone());
		let task = state.calendar.event("task:deep").unwrap();
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			size,
			deadline_field(&state, task, &metrics),
		);
		assert!(ui.find(shown).is_ok(), "{mode:?}: {shown}");
		assert!(
			not.is_none_or(|not| ui.find(not).is_err()),
			"{mode:?}: {not:?}"
		);
		assert!(ui.find("The first is due Fri, Oct 30.").is_ok(), "{mode:?}");
		assert!(ui.find("Set time").is_ok(), "{mode:?}");
	}

	// Without one, a deadline is added on the occurrence's own day.
	state.task_editor_mut().deadline.clear();
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		size,
		deadline_field(&state, task, &metrics),
	);
	assert!(ui.find("Preview").is_err());
	ui.click("Add deadline").unwrap();
	assert!(sent(ui).iter().any(|a| matches!(
		a,
		Action::RepeatDeadline(_, Some(Deadline { date, time: None, each: Some(Each::YearDay { month: 10, day: 29 }) }))
			if *date == day
	)));
}

#[test]
fn a_task_is_scheduled_with_regular_date_and_time_fields() {
	let mut state = dated_task_state();
	state.calendar.event_mut("task:deep").unwrap().all_day = false;
	let metrics = Metrics::of(Size::new(450.0, 900.0));
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(450.0, 900.0),
		due_fields(&state, task, &metrics),
	);
	assert!(ui.find("30 min").is_ok(), "30 min");
	use super::super::clock_dial::now_id;
	assert!(ui.find(now_id()).is_ok());
	use crate::calendar::all_day::Mode;
	assert!(ui.find("Intraday").is_ok());
	for mode in Mode::ALL {
		assert!(ui.find(super::super::time_span::mode_id(mode)).is_ok());
	}
	ui.click(super::super::time_span::mode_id(Mode::Only))
		.unwrap();
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::TaskEditor(crate::task_editor::Action::DueAllDay(id, Mode::Only)) if id == "task:deep"
	)));

	// A task for the whole day has no clock times to set.
	state.calendar.event_mut("task:deep").unwrap().all_day = true;
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(450.0, 900.0),
		due_fields(&state, task, &metrics),
	);
	// It still has a duration without any start or end clock times.
	assert!(ui.find("Start").is_ok());
	assert!(ui.find("Duration").is_ok());
	assert!(ui.find("30 min").is_ok());
	for gone in ["End", "09:00", "09:30"] {
		assert!(ui.find(gone).is_err(), "{gone}");
	}
	assert!(ui.find(now_id()).is_err());
	drop(ui);

	// Nor does one without a day.
	state.task_editor_mut().date.clear();
	let task = state.calendar.event("task:deep").unwrap();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(450.0, 900.0),
		due_fields(&state, task, &metrics),
	);
	assert!(ui.find("Intraday").is_err());
	assert!(ui.find("Choose date").is_ok());
	ui.click("+").unwrap();
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::TaskEditor(crate::task_editor::Action::DueLength(id, 45)) if id == "task:deep"
	)));
}

#[test]
fn both_date_fields_can_be_cleared_and_only_the_deadline_picks_a_time() {
	let state = dated_task_state();
	let metrics = Metrics::of(Size::new(450.0, 900.0));
	let task = state.calendar.event("task:deep").unwrap();
	// The timed task's day is the compact chip beside its start.
	let due =
		crate::ui::controls::day_caption(chrono::NaiveDate::from_ymd_opt(2026, 10, 29).unwrap());
	for (field, day, with_time) in [
		(due_fields(&state, task, &metrics), due.as_str(), false),
		(deadline_field(&state, task, &metrics), "Oct 30, 2026", true),
	] {
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(450.0, 900.0),
			field,
		);
		ui.click(day).unwrap();
		assert!(ui.into_messages().any(|m| matches!(
			m,
			Message::Picker(super::super::controls::Action::Open(p))
				if p.optional && p.with_time == with_time
		)));
	}
}

#[test]
fn estimate_popup_covers_the_time_block_view_at_narrow_and_wide_widths() {
	for width in [200.0, 800.0] {
		let mut state = State::blank();
		state.calendar = crate::calendar::Store::with_snapshot(crate::calendar::sample_snapshot());
		let task = state.calendar.event_mut("deep").unwrap();
		task.id = "task:deep".into();
		task.calendar_id = "tasks:list".into();
		state.timeblocking.focus = Some("standup".into());
		let _ = tb::update(&mut state, Action::EditEstimate("task:deep".into()));
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(width, 600.0),
			super::super::view(&state),
		);
		ui.point_at(Point::new(2.0, 2.0));
		ui.simulate([
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(messages.iter().any(|m| matches!(
			m,
			Message::TaskEditor(crate::task_editor::Action::CloseEstimate)
		)));
		assert!(
			!messages
				.iter()
				.any(|m| matches!(m, Message::TimeBlocking(Action::CloseView)))
		);
	}
}

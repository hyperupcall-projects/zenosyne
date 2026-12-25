zenosyne_core::init_test_storage!();

use chrono::{Duration, Local, TimeZone};
use iced::Size;
use iced_test::{Simulator, core::Settings};
use zenosyne::{
	app::{self, CalendarMessage, CalendarView, Message, NavigationMessage, Screen, State},
	calendar, ui,
};

#[test]
fn day_view_summarizes_untimed_tasks_and_keeps_all_day_events() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.day = Local::now().date_naive();
	let start = Local
		.from_local_datetime(&state.calendar.day.and_hms_opt(0, 0, 0).unwrap())
		.earliest()
		.unwrap();
	let mut all_day = state.calendar.events[0].clone();
	all_day.id = "offsite".into();
	all_day.title = "Team offsite".into();
	all_day.all_day = true;
	all_day.start = start;
	all_day.end = start + Duration::days(1);
	state.calendar.events = vec![all_day.clone()];

	for count in [0, 1, 3] {
		state.calendar.events.truncate(1);
		for index in 0..count {
			let mut task = all_day.clone();
			task.id = format!("task:unslotted-{index}");
			task.calendar_id = "tasks:work".into();
			task.title = format!("Unslotted task {index}");
			state.calendar.events.push(task);
		}
		let mut view: Simulator<'_, zenosyne::app::Message> = Simulator::with_size(
			Settings::default(),
			Size::new(720.0, 700.0),
			ui::view(&state),
		);
		let headline = zenosyne_core::unresolved::Unresolved {
			unslotted: count,
			..Default::default()
		}
		.headline();
		assert!(view.find(headline).is_ok());
		assert!(view.find("Team offsite").is_ok());
		// The tasks are counted in the bar and also listed in the All day row,
		// where they can be opened and completed.
		for index in 0..count {
			assert!(view.find(format!("Unslotted task {index}")).is_ok());
		}
	}

	state.view = zenosyne::app::CalendarView::Week;
	state.week_anchor = state.calendar.day;
	let mut week: Simulator<'_, zenosyne::app::Message> = Simulator::with_size(
		Settings::default(),
		Size::new(1200.0, 700.0),
		ui::editor_window(&state),
	);
	assert!(week.find("Unslotted task 0").is_ok());
	assert!(week.find("3 unresolved tasks").is_err());
	drop(week);

	state.view = zenosyne::app::CalendarView::Day;
	state.config.calendar.inbox_list = Some("tasks:inbox".into());
	for (id, day) in [
		("inbox", zenosyne::timeblocking::UNDATED),
		("overdue-1", state.calendar.day - Duration::days(1)),
		("overdue-2", state.calendar.day - Duration::days(2)),
	] {
		let mut task = all_day.clone();
		task.id = format!("task:{id}");
		task.calendar_id = "tasks:inbox".into();
		task.start = Local
			.from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
			.earliest()
			.unwrap();
		task.end = task.start + Duration::days(1);
		if id.starts_with("overdue-") {
			task.details.description = "".into();
			task.details
				.task_data
				.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
					id: 100,
					metadata: Default::default(),
				})
				.metadata
				.deadline =
				Some(zenosyne_core::calendar::deadline::parse_input(&format!("{day}")).unwrap());
		}
		state.calendar.events.push(task);
	}
	let mut day = Simulator::with_size(
		Settings::default(),
		Size::new(720.0, 700.0),
		ui::view(&state),
	);
	assert!(day.find("6 unresolved tasks").is_ok());
	assert!(day.find("Resolve").is_err());
	drop(day);

	// Opened, the bar has a row per kind, each with a way to resolve it.
	state.unresolved_open = true;
	let mut day = Simulator::with_size(
		Settings::default(),
		Size::new(720.0, 700.0),
		ui::view(&state),
	);
	for label in ["Unfinished", "In inbox", "Not slotted in", "Resolve"] {
		assert!(day.find(label).is_ok(), "{label}");
	}
}

#[test]
fn range_views_keep_the_day_panel_visible_and_render_in_the_floating_host() {
	for monthly in [false, true] {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		state.calendar.events.clear();
		state.week_anchor = state.calendar.day;
		state.view = if monthly {
			zenosyne::app::CalendarView::Month
		} else {
			zenosyne::app::CalendarView::Week
		};
		let mut day = Simulator::with_size(
			Settings::default(),
			Size::new(400.0, 900.0),
			ui::view(&state),
		);
		assert!(day.find("No unresolved tasks").is_ok());
		assert!(day.find("Close view").is_err());
		let mut floating = Simulator::with_size(
			Settings::default(),
			Size::new(1200.0, 900.0),
			ui::editor_window(&state),
		);
		assert!(
			floating
				.find(if monthly { "Month" } else { "Week" })
				.is_ok()
		);
		assert!(floating.find("Close view").is_ok());
		assert!(floating.find("No unresolved tasks").is_err());
	}
}

#[test]
fn the_calendar_panes_offer_actions_and_close_without_leaving_tasks() {
	for (view, board) in [
		(CalendarView::Day, false),
		(CalendarView::Week, false),
		(CalendarView::Week, true),
		(CalendarView::TwoWeek, false),
		(CalendarView::Month, false),
		(CalendarView::Schedule, false),
	] {
		let mut state = State::blank();
		state.main_window = Some(iced::window::Id::unique());
		state.editor_window = Some(iced::window::Id::unique());
		state.screen = Screen::Inbox;
		state.view = view;
		state.plan_view = view;
		state.config.calendar.weekly_task_list = board;
		let size = Size::new(240.0, 700.0);
		let actions = iced::widget::Id::new("calendar-pane-actions");

		let mut pane = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		pane.click(actions).unwrap();
		let open = pane
			.into_messages()
			.find(|message| {
				matches!(
					message,
					Message::Calendar(CalendarMessage::CalendarMenuToggled)
				)
			})
			.unwrap();
		let _ = app::update(&mut state, open);
		let mut pane = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		assert!(pane.find("Other").is_ok(), "{view:?}, board={board}");
		drop(pane);
		state.clear_calendar_overlays();

		let mut pane = Simulator::with_size(Settings::default(), size, ui::editor_window(&state));
		pane.click("Close view").unwrap();
		let close = pane
			.into_messages()
			.find(|message| matches!(message, Message::Navigation(NavigationMessage::PlanClosed)))
			.unwrap();
		let _ = app::update(&mut state, close);
		assert_eq!(state.screen, Screen::Inbox);
		assert_eq!(state.plan_view, view);
		assert_eq!(state.view, CalendarView::Day);
		assert!(state.editor_window.is_none(), "{view:?}, board={board}");
		assert!(!state.day_plan_active());
	}
}

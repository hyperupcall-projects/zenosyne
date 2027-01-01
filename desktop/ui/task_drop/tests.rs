use super::*;
use crate::app::EventMessage;
use crate::{
	app::{self, Screen, Sidebar},
	calendar::{self, Store},
	panel::Side,
	timeblocking::{self, Action},
};
use chrono::{Datelike, Timelike};
use iced::{Size, Vector};
use iced_test::{Simulator, core::Settings};

fn state(screen: Screen, monthly: bool) -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	let mut task = snapshot.events.remove(2);
	task.id = "task:drag".into();
	task.calendar_id = "tasks:inbox".into();
	task.title = "Drag this task".into();
	task.all_day = true;
	task.start = calendar::at_clock(timeblocking::UNDATED, 0, 0);
	task.end = task.start + chrono::Duration::days(1);
	snapshot.events = vec![task];
	state.config.calendar.inbox_list = Some("tasks:inbox".into());
	state.config.calendar.backlog_list = Some("tasks:inbox".into());
	state.week_anchor = snapshot.day;
	state.calendar = Store::with_snapshot(snapshot);
	state.screen = screen;
	state.view = if monthly {
		crate::app::CalendarView::Month
	} else {
		crate::app::CalendarView::Week
	};
	state.main_window = Some(iced::window::Id::unique());
	state.editor_window = Some(iced::window::Id::unique());
	state.main_size = Size::new(300.0, 900.0);
	state.editor_window_size = Size::new(1200.0, 880.0);
	state.sidebar = Some(Sidebar {
		width: 300.0,
		side: Side::Left,
	});
	state
}

/// Exercise the same operation used by the multi-window runtime, including
/// the host's normal scrollable and canvas event dispatch.
fn drop_at(state: &mut State, position: Point) -> Message {
	drop_scrolled(state, position, 0.0, 0.0)
}

fn drop_scrolled(state: &mut State, position: Point, x: f32, y: f32) -> Message {
	let main = state.main_window.unwrap();
	let source = Point::new(
		position.x + state.main_size.width,
		position.y + state.screen_margin(),
	);
	let _ = app::update(
		state,
		Message::Task(TaskMessage::TaskDragMoved(main, source)),
	);
	let task = app::update(state, Message::Task(TaskMessage::TaskDragReleased(main)));
	run_operations(state, task, x, y, |message| {
		matches!(message, Message::Task(TaskMessage::TaskDragDropped(..)))
	})
	.expect("drop operation did not complete")
}

/// Move the pointer over the plan view and apply the drop it previews.
fn hover_at(state: &mut State, position: Point) {
	let main = state.main_window.unwrap();
	let source = Point::new(
		position.x + state.main_size.width,
		position.y + state.screen_margin(),
	);
	let task = app::update(
		state,
		Message::Task(TaskMessage::TaskDragMoved(main, source)),
	);
	if let Some(message) = run_operations(state, task, 0.0, 0.0, |message| {
		matches!(message, Message::Task(TaskMessage::TaskDragHovered(..)))
	}) {
		let _ = app::update(state, message);
	}
}

/// Run a task's widget operations against the editor window, scrolled by
/// `x` and `y`, and return the first message `wanted` accepts.
fn run_operations(
	state: &State,
	task: iced::Task<Message>,
	x: f32,
	y: f32,
	wanted: impl Fn(&Message) -> bool,
) -> Option<Message> {
	use iced::futures::{StreamExt, executor::block_on};
	use iced_test::core::renderer::Headless;
	let mut renderer = block_on(Renderer::new(
		iced::Font::DEFAULT,
		iced::Pixels(16.0),
		Some("tiny-skia"),
	))
	.unwrap();
	let mut ui = iced_runtime::UserInterface::build(
		super::super::editor_window(state),
		state.editor_window_size,
		iced_runtime::user_interface::Cache::default(),
		&mut renderer,
	);
	if x != 0.0 {
		ui.operate(
			&renderer,
			&mut widget::operation::scrollable::scroll_to(
				widget::Id::new("cal-week"),
				widget::operation::scrollable::AbsoluteOffset {
					x: Some(x),
					y: None,
				},
			),
		);
	}
	if y != 0.0 {
		ui.operate(
			&renderer,
			&mut widget::operation::scrollable::scroll_to(
				widget::Id::new(if state.config.calendar.weekly_task_list {
					"cal-week"
				} else {
					"cal-week-day"
				}),
				widget::operation::scrollable::AbsoluteOffset {
					x: None,
					y: Some(y),
				},
			),
		);
	}
	block_on(async {
		let mut stream = iced_runtime::task::into_stream(task)?;
		while let Some(action) = stream.next().await {
			match action {
				iced_runtime::Action::Widget(mut operation) => {
					ui.operate(&renderer, operation.as_mut());
					let _ = operation.finish();
				}
				iced_runtime::Action::Output(message) if wanted(&message) => {
					return Some(message);
				}
				_ => {}
			}
		}
		None
	})
}

fn start_drag(state: &mut State) {
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.main_size,
		super::super::view(state),
	);
	let bounds = ui.find("Drag this task").unwrap().bounds();
	let origin = bounds.center();
	ui.point_at(origin);
	ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
		mouse::Button::Left,
	))]);
	let position = origin + Vector::new(10.0, 0.0);
	ui.point_at(position);
	ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(
		!messages
			.iter()
			.any(|message| matches!(message, Message::Event(EventMessage::EventOpened(_))))
	);
	assert!(
		messages
			.iter()
			.any(|message| matches!(message, Message::TimeBlocking(Action::Drag(_, _))))
	);
	for message in messages {
		let _ = app::update(state, message);
	}
	assert_eq!(state.timeblocking.dragging.as_deref(), Some("task:drag"));
}

#[test]
fn inbox_and_backlog_drag_into_month_dates_and_empty_week_list_columns() {
	for screen in [Screen::Inbox, Screen::Backlog] {
		for monthly in [false, true] {
			let mut state = state(screen, monthly);
			state.config.calendar.weekly_task_list = true;
			start_drag(&mut state);
			let anchor = state.week_anchor;
			let day = if monthly {
				calendar::month_grid(anchor, state.config.calendar.first_day_of_week)[10]
			} else {
				state.calendar_dates()[3]
			};
			let mut ui = Simulator::with_size(
				Settings::default(),
				state.editor_window_size,
				super::super::editor_window(&state),
			);
			let label = if monthly {
				day.day().to_string()
			} else {
				day.format("%B %-d").to_string()
			};
			let bounds = ui.find(label.as_str()).unwrap().bounds();
			let point = bounds.center() + Vector::new(0.0, 45.0);
			drop(ui);
			let main = state.main_window.unwrap();
			let source = Point::new(
				point.x + state.main_size.width,
				point.y + state.screen_margin(),
			);
			let _ = app::update(
				&mut state,
				Message::Task(TaskMessage::TaskDragMoved(main, source)),
			);
			assert!(
				range_position(&state, main, source)
					.unwrap()
					.distance(point)
					< 0.001
			);
			let message = drop_at(&mut state, point);
			assert!(
				matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
                    if matches!(&**message, Message::Calendar(CalendarMessage::WeekDayAction(date, inner))
                        if *date == day && matches!(&**inner, Message::TimeBlocking(Action::DropDay | Action::DropWeekList { .. })))),
				"{screen:?}, monthly={monthly}, point={point:?}: {message:?}"
			);
			// Block the save path: test only UI routing, never remote writes.
			state.task_operations.busy.insert("test-no-remote-write");
			let _ = app::update(&mut state, message);
			assert_eq!(state.calendar.day, day);
			assert_eq!(state.week_anchor, anchor);
			assert_eq!(state.screen, screen);
			assert_eq!(state.monthly(), monthly);
			assert_eq!(state.weekly(), !monthly);
			assert!(state.timeblocking.dragging.is_none());
			assert!(state.timeblocking.drag_pointer.is_none());
			assert_eq!(state.task_operations.busy.len(), 1);
		}
	}
}

#[test]
fn week_grid_drop_uses_destination_day_and_snapped_time() {
	let mut state = state(Screen::Inbox, false);
	start_drag(&mut state);
	let day = state.calendar_dates()[3];
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(&state),
	);
	let bounds = ui
		.find(day.format("%a %b %-d").to_string().as_str())
		.unwrap()
		.bounds();
	let point = Point::new(bounds.center_x(), 300.0);
	drop(ui);
	let message = drop_at(&mut state, point);
	assert!(
		matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
            if matches!(&**message, Message::Calendar(CalendarMessage::WeekDayAction(date, message))
                if *date == day && matches!(&**message, Message::TimeBlocking(Action::DropTime(time))
                    if time.date_naive() == day && time.minute() % 15 == 0)))
	);
}

#[test]
fn week_grid_drop_honors_horizontal_and_vertical_scroll() {
	let mut state = state(Screen::Backlog, false);
	state.config.calendar.weekly_day_width = 200;
	state.config.views.calendar_week_width = Some(800.0);
	start_drag(&mut state);
	let day = state.calendar_dates()[2];
	// A column and an hour scrolled off-screen must affect hit testing.
	let message = drop_scrolled(&mut state, Point::new(250.0, 300.0), 200.0, 60.0);
	assert!(
		matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
            if matches!(&**message, Message::Calendar(CalendarMessage::WeekDayAction(date, message))
                if *date == day && matches!(&**message, Message::TimeBlocking(Action::DropTime(time))
                    if time.date_naive() == day && time.minute() % 15 == 0))),
		"{message:?}"
	);
}

#[test]
fn week_board_drop_honors_scroll_offsets_and_precise_card_placement() {
	let mut state = state(Screen::Backlog, false);
	state.config.calendar.weekly_task_list = true;
	state.config.views.calendar_week_width = Some(1200.0);
	start_drag(&mut state);
	let days = state.calendar_dates();
	let destination = days[3];
	let mut snapshot = state.calendar.snapshot().unwrap();
	let template = snapshot.events[0].clone();
	for index in 0..20 {
		let mut task = template.clone();
		task.id = format!("task:destination-{index}");
		task.title = format!("Destination row {index}");
		task.all_day = false;
		task.start = calendar::at_clock(destination, 6, 0) + chrono::Duration::minutes(30 * index);
		task.end = task.start + chrono::Duration::minutes(30);
		snapshot.events.push(task);
	}
	state.calendar.accept_snapshot(snapshot, &days);
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(&state),
	);
	let title = ui.find("Destination row 4").unwrap().bounds();
	let point = title.center() - Vector::new(240.0, 250.0);
	drop(ui);
	let message = drop_scrolled(&mut state, point, 240.0, 250.0);
	assert!(
		matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
            if matches!(&**message, Message::Calendar(CalendarMessage::WeekDayAction(day, inner))
                if *day == destination && matches!(&**inner, Message::TimeBlocking(Action::DropWeekList { target: Some(id), .. })
                    if id == "task:destination-4"))),
		"{point:?}: {message:?}"
	);
}

#[test]
fn bridge_cancels_outside_calendar_and_ignores_results_after_escape() {
	let mut state = state(Screen::Inbox, true);
	start_drag(&mut state);
	let main = state.main_window.unwrap();
	assert!(range_position(&state, main, Point::new(20.0, 200.0)).is_none());
	let no_target = drop_at(&mut state, Point::new(5.0, 5.0));
	assert!(matches!(
		&no_target,
		Message::Task(TaskMessage::TaskDragDropped(_, None))
	));
	let _ = app::update(&mut state, no_target);
	assert!(state.timeblocking.dragging.is_none());
	assert!(state.task_operations.busy.is_empty());
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskDragDropped(
			"task:drag".into(),
			Some(Box::new(Message::TimeBlocking(Action::DropDay))),
		)),
	);
	assert!(state.task_operations.busy.is_empty());
}

#[test]
fn coordinates_handle_both_panel_sides_and_exclude_other_windows() {
	let mut state = state(Screen::Inbox, true);
	let main = state.main_window.unwrap();
	let editor = state.editor_window.unwrap();
	let point = Point::new(150.0, 250.0);
	let top = state.screen_margin();
	assert_eq!(
		range_position(&state, main, Point::new(450.0, 250.0 + top)),
		Some(point)
	);
	state.sidebar.as_mut().unwrap().side = Side::Right;
	assert_eq!(
		range_position(&state, main, Point::new(-1050.0, 250.0 + top)),
		Some(point)
	);
	assert_eq!(range_position(&state, editor, point), Some(point));
	assert!(range_position(&state, iced::window::Id::unique(), point).is_none());
	// Plan Day shows its day grid in the same window, so it is a target too.
	state.view = crate::app::CalendarView::Day;
	assert_eq!(range_position(&state, editor, point), Some(point));
	// The Do screen keeps its day in the panel itself.
	state.screen = Screen::Calendar;
	assert!(range_position(&state, editor, point).is_none());
}

/// The preview a hover shows is the drop the release then makes.
#[test]
fn week_grid_hover_previews_the_task_at_the_snapped_time() {
	let mut state = state(Screen::Inbox, false);
	start_drag(&mut state);
	let day = state.calendar_dates()[3];
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(&state),
	);
	let bounds = ui
		.find(day.format("%a %b %-d").to_string().as_str())
		.unwrap()
		.bounds();
	let point = Point::new(bounds.center_x(), 300.0);
	drop(ui);
	hover_at(&mut state, point);
	let preview = crate::ui::drop_preview::timed(&state).expect("a timed preview");
	assert_eq!(preview.start.date_naive(), day);
	assert_eq!(preview.start.minute() % 15, 0);
	assert!(!preview.all_day);
	let minutes = match timeblocking::metadata(&preview).minutes {
		0 => 30,
		minutes => i64::from(minutes),
	};
	assert_eq!((preview.end - preview.start).num_minutes(), minutes);
	assert!(crate::ui::drop_preview::hides_ghost(&state));
	// The preview is drawn on the grid without breaking the view.
	let _ = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(&state),
	);
	let message = drop_at(&mut state, point);
	assert!(
		matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
            if matches!(&**message, Message::Calendar(CalendarMessage::WeekDayAction(_, message))
                if matches!(&**message, Message::TimeBlocking(Action::DropTime(time))
                    if *time == preview.start))),
		"{message:?}"
	);
}

#[test]
fn plan_day_hover_previews_and_drops_on_the_day_grid() {
	let mut state = state(Screen::Inbox, false);
	state.view = crate::app::CalendarView::Day;
	assert!(state.day_plan_active());
	start_drag(&mut state);
	// The floating card follows the pointer into the day grid.
	hover_at(&mut state, Point::new(150.0, 400.0));
	let preview = crate::ui::drop_preview::timed(&state).expect("a timed preview");
	assert_eq!(preview.start.minute() % 15, 0);
	let message = drop_at(&mut state, Point::new(150.0, 400.0));
	assert!(
		matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
            if matches!(&**message, Message::TimeBlocking(Action::DropTime(time))
                if *time == preview.start)),
		"{message:?}"
	);
}

#[test]
fn month_hover_previews_the_task_on_the_day_under_the_pointer() {
	let mut state = state(Screen::Inbox, true);
	start_drag(&mut state);
	let day = calendar::month_grid(state.week_anchor, state.config.calendar.first_day_of_week)[10];
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(&state),
	);
	let point = ui
		.find(day.day().to_string().as_str())
		.unwrap()
		.bounds()
		.center()
		+ Vector::new(0.0, 45.0);
	drop(ui);
	hover_at(&mut state, point);
	let preview = crate::ui::drop_preview::on_day(&state, day).expect("a day preview");
	assert!(preview.all_day);
	assert_eq!(preview.start.date_naive(), day);
	assert!(crate::ui::drop_preview::on_day(&state, day.succ_opt().unwrap()).is_none());
	assert!(!crate::ui::drop_preview::hides_ghost(&state));
	// Leaving the plan view forgets the preview.
	hover_at(&mut state, Point::new(-500.0, 5.0));
	assert!(state.timeblocking.drop_hover.is_none());
}

#[test]
fn week_board_hover_previews_a_card_that_holds_its_place() {
	let mut state = state(Screen::Backlog, false);
	state.config.calendar.weekly_task_list = true;
	start_drag(&mut state);
	let day = state.calendar_dates()[3];
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(&state),
	);
	let point = ui
		.find(day.format("%B %-d").to_string().as_str())
		.unwrap()
		.bounds()
		.center()
		+ Vector::new(0.0, 45.0);
	drop(ui);
	hover_at(&mut state, point);
	let (target, after, preview) =
		crate::ui::drop_preview::week_list(&state, day).expect("a board preview");
	assert_eq!(preview.start.date_naive(), day);
	// With the preview card now in the column, the same spot keeps
	// previewing the same drop.
	hover_at(&mut state, point);
	let (again, again_after, _) =
		crate::ui::drop_preview::week_list(&state, day).expect("a board preview");
	assert_eq!((again, again_after), (target, after));
}

/// Two timed meetings on `day`, 10–11 and 14–15, to drop between.
fn with_meetings(state: &mut State, day: chrono::NaiveDate) {
	let mut snapshot = state.calendar.snapshot().unwrap();
	let template = calendar::sample_snapshot().events[0].clone();
	for (id, title, hour) in [
		("morning", "Morning meeting", 10),
		("afternoon", "Afternoon meeting", 14),
	] {
		let mut event = template.clone();
		event.id = id.into();
		event.title = title.into();
		event.all_day = false;
		event.start = calendar::at_clock(day, hour, 0);
		event.end = event.start + chrono::Duration::hours(1);
		snapshot.events.push(event);
	}
	let days = state.calendar_dates();
	state.calendar.accept_snapshot(snapshot, &days);
}

fn row_bounds(state: &State, label: &str) -> Rectangle {
	let mut ui = Simulator::with_size(
		Settings::default(),
		state.editor_window_size,
		super::super::editor_window(state),
	);
	ui.find(label)
		.unwrap_or_else(|_| panic!("no {label:?}"))
		.bounds()
}

fn dropped_at(
	message: &Message,
) -> Option<(
	chrono::NaiveDate,
	Option<String>,
	Option<chrono::DateTime<chrono::Local>>,
)> {
	let Message::Task(TaskMessage::TaskDragDropped(_, Some(message))) = message else {
		return None;
	};
	let Message::Calendar(CalendarMessage::WeekDayAction(day, message)) = &**message else {
		return None;
	};
	let Message::TimeBlocking(Action::DropAt { after, start }) = &**message else {
		return None;
	};
	Some((*day, after.clone(), *start))
}

#[test]
fn two_week_drop_between_rows_starts_when_the_row_above_ends() {
	let mut state = state(Screen::Inbox, false);
	state.view = crate::app::CalendarView::TwoWeek;
	let day = state.calendar_dates()[3];
	with_meetings(&mut state, day);
	start_drag(&mut state);
	let clock = |hour| {
		calendar::time_format::clock(
			calendar::at_clock(day, hour, 0),
			state.config.appearance.time_format,
		)
	};
	let label = format!("{} Morning meeting", clock(10));
	let bounds = row_bounds(&state, &label);
	// The bottom half of the morning meeting: just after it.
	let point = Point::new(bounds.center_x(), bounds.y + bounds.height * 0.8);
	hover_at(&mut state, point);
	assert!(
		matches!(&state.timeblocking.drop_hover, Some(hover)
                if matches!(&hover.action, Action::DropAt { after: Some(after), start: Some(start) }
                    if after == "morning" && *start == calendar::at_clock(day, 11, 0))),
		"{:?}",
		state.timeblocking.drop_hover
	);
	// The preview row sits in the gap and holds it.
	hover_at(&mut state, point);
	let message = drop_at(&mut state, point);
	assert_eq!(
		dropped_at(&message),
		Some((
			day,
			Some("morning".into()),
			Some(calendar::at_clock(day, 11, 0))
		)),
		"{message:?}"
	);
}

#[test]
fn month_drop_above_the_first_timed_row_ends_as_it_starts() {
	let mut state = state(Screen::Inbox, true);
	let day = calendar::month_grid(state.week_anchor, state.config.calendar.first_day_of_week)[10];
	with_meetings(&mut state, day);
	start_drag(&mut state);
	let label = format!(
		"{} Morning meeting",
		calendar::time_format::clock(
			calendar::at_clock(day, 10, 0),
			state.config.appearance.time_format,
		)
	);
	let bounds = row_bounds(&state, &label);
	let point = Point::new(bounds.center_x(), bounds.y + bounds.height * 0.2);
	let message = drop_at(&mut state, point);
	let task = state.calendar.event("task:drag").unwrap();
	let minutes = match timeblocking::metadata(task).minutes {
		0 => 30,
		minutes => i64::from(minutes),
	};
	assert_eq!(
		dropped_at(&message),
		Some((
			day,
			None,
			Some(calendar::at_clock(day, 10, 0) - chrono::Duration::minutes(minutes))
		)),
		"{message:?}"
	);
}

#[test]
fn schedule_takes_drops_between_rows_and_on_the_whole_day() {
	let mut state = state(Screen::Inbox, false);
	state.view = crate::app::CalendarView::Schedule;
	let day = state.calendar_dates()[1];
	with_meetings(&mut state, day);
	start_drag(&mut state);
	let bounds = row_bounds(&state, "Afternoon meeting");
	let point = Point::new(bounds.center_x(), bounds.y + bounds.height * 0.8);
	hover_at(&mut state, point);
	assert!(
		matches!(&state.timeblocking.drop_hover, Some(hover)
                if hover.day == Some(day)
                    && matches!(&hover.action, Action::DropAt { after: Some(after), start: Some(start) }
                        if after == "afternoon" && *start == calendar::at_clock(day, 15, 0))),
		"{:?}",
		state.timeblocking.drop_hover
	);
	// Building the view with the preview in it works.
	let _ = row_bounds(&state, "Afternoon meeting");
	let message = drop_at(&mut state, point);
	assert_eq!(
		dropped_at(&message),
		Some((
			day,
			Some("afternoon".into()),
			Some(calendar::at_clock(day, 15, 0))
		)),
		"{message:?}"
	);

	// The date beside the rows takes the task for the day as a whole.
	let mut state = self::state(Screen::Inbox, false);
	state.view = crate::app::CalendarView::Schedule;
	with_meetings(&mut state, day);
	start_drag(&mut state);
	let date = row_bounds(
		&state,
		day.format("%b, %a").to_string().to_uppercase().as_str(),
	);
	let message = drop_at(&mut state, date.center());
	assert!(
		matches!(&message, Message::Task(TaskMessage::TaskDragDropped(_, Some(message)))
                if matches!(&**message, Message::Calendar(CalendarMessage::WeekDayAction(d, inner))
                    if *d == day && matches!(&**inner, Message::TimeBlocking(Action::DropDay)))),
		"{message:?}"
	);
}

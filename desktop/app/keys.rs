//! What each key does.

use super::*;

pub(super) fn map_key(event: keyboard::Event) -> Message {
	match event {
		keyboard::Event::KeyPressed { key, modifiers, .. } => {
			Message::System(SystemMessage::KeyPressed(key, modifiers))
		}
		_ => Message::Ignored,
	}
}

pub(super) fn on_key(state: &mut State, key: Key, modifiers: keyboard::Modifiers) -> Task<Message> {
	if state.errors.is_open() {
		if key == Key::Named(keyboard::key::Named::Escape) {
			state.errors.close();
		}
		return Task::none();
	}
	if state.description_popup.is_some() {
		return if key == keyboard::Key::Named(keyboard::key::Named::Escape) {
			update(state, Message::Event(EventMessage::DescriptionClose))
		} else {
			Task::none()
		};
	}
	match key_message(state, key, modifiers) {
		Some(message) => Task::done(message),
		None => Task::none(),
	}
}

/// Keys on the Routines screen. Escape steps back out; while the daily
/// refresh shows a task, single letters decide it. Keys typed into a field
/// never get here.
fn routine_key(state: &State, key: Key) -> Option<Message> {
	use crate::routines::{Action, Decision, Step};
	use keyboard::key::Named;
	let routine = |action| Some(Message::Routines(action));
	if key == Key::Named(Named::Escape) {
		return if state.calendar.open_event.is_some() {
			Some(Message::Event(EventMessage::EventClosed))
		} else if state.routines.confirm_delete.is_some() {
			routine(Action::CancelDelete)
		} else if state.routines.flow.is_some() {
			routine(Action::Close)
		} else {
			Some(Message::Navigation(NavigationMessage::ScreenSelected(
				Screen::Calendar,
			)))
		};
	}
	let flow = state.routines.flow.as_ref()?;
	if flow.current() != Step::Triage || state.routines.confirm_delete.is_some() {
		return None;
	}
	let today = crate::routines::today(state);
	match key.as_ref() {
		Key::Character("t") => routine(Action::Decide(Decision::Day(today))),
		Key::Character("m") => routine(Action::Decide(Decision::Day(
			today + chrono::Duration::days(1),
		))),
		Key::Character("b") => routine(Action::Decide(Decision::Backlog(
			timeblocking::BacklogSection::Someday,
		))),
		Key::Character("d") => routine(Action::Decide(Decision::Done)),
		Key::Character("s") | Key::Named(Named::ArrowRight) => {
			routine(Action::Decide(Decision::Skip))
		}
		Key::Named(Named::ArrowLeft) => routine(Action::Back),
		_ => None,
	}
}

/// What a key press means, if anything.
///
/// Kept apart from the task it turns into, so that what a key does can be
/// looked at without running anything.
pub(crate) fn key_message(
	state: &State,
	key: Key,
	modifiers: keyboard::Modifiers,
) -> Option<Message> {
	use keyboard::key::Named;
	// Most of what can be open takes every key, and answers only to Escape.
	let escape_pressed = key == Key::Named(Named::Escape);
	let escape = |message: Message| escape_pressed.then_some(message);
	// The dock's clock popup goes first, unless the plus opened its list over
	// it.
	if state.task_creation_window
		&& state.timekeeping.dock.popup
		&& state.popup != Some(Popup::NewMenu)
		&& state.inbox.draft.is_none()
	{
		return escape(Message::Timekeeping(crate::timekeeping::Action::Close));
	}
	// The dock's list of ways to add is all its popover shows before a form.
	if state.task_creation_window && state.inbox.draft.is_none() {
		return escape(Message::Navigation(NavigationMessage::PopupDismissed));
	}
	if state.screen == Screen::Settings && state.reminders.editor.is_some() {
		return escape(Message::Reminders(crate::reminders::Action::Close));
	}
	if state.notes.attach_target.is_some() {
		return escape(Message::Notes(crate::notes::Action::AttachPicker(None)));
	}

	if state.calendar.pending_move.is_some() {
		return escape(Message::Event(EventMessage::EventMoveCancelled));
	}
	if state.task_bulk.pending.is_some() {
		return escape(Message::TaskBulk(crate::task_bulk::Action::Cancel));
	}
	if state.timeblocking.pending_into.is_some() {
		return escape(Message::TimeBlocking(
			crate::timeblocking::Action::CancelIntoBlock,
		));
	}
	if state.calendar.draft.is_some() {
		return match key.as_ref() {
			Key::Named(Named::Escape) => {
				Some(Message::EventDraft(EventDraftMessage::EventDraftCancelled))
			}
			Key::Named(Named::Enter) => {
				Some(Message::EventDraft(EventDraftMessage::EventDraftConfirmed))
			}
			_ => None,
		};
	}
	if state.screen == Screen::Settings && state.sleep_alarm_editor.is_some() {
		return escape(Message::SleepAlarms(crate::sleep_alarms::Action::Close));
	}
	if state.screen == Screen::Settings && state.bottom_navigation.selected.is_some() {
		use crate::ui::bottom_navigation::Action;
		return escape(Message::Settings(SettingsMessage::BottomNavigation(
			Action::Close,
		)));
	}
	if state.open_sleep_details().is_some() {
		return escape(Message::Settings(SettingsMessage::SleepDetailsClosed));
	}
	if state.travel.map.active {
		return escape(Message::Travel(crate::travel::Action::Map(
			crate::travel::map::Action::Close,
		)));
	}
	if state.inbox.voice.debug_open {
		return escape(Message::Inbox(crate::inbox::Action::Voice(
			crate::voice::Action::Debug(false),
		)));
	}
	if let Some(picker) = &state.picker {
		use crate::ui::controls::Action;
		return match key {
			Key::Named(Named::Escape) => Some(Message::Picker(Action::Close)),
			Key::Named(Named::ArrowLeft) => Some(Message::Picker(Action::Move(-1))),
			Key::Named(Named::ArrowRight) => Some(Message::Picker(Action::Move(1))),
			Key::Named(Named::ArrowUp) => Some(Message::Picker(Action::Move(-7))),
			Key::Named(Named::ArrowDown) => Some(Message::Picker(Action::Move(7))),
			Key::Named(Named::Enter) => Some(Message::Picker(Action::Select(picker.focus))),
			_ => None,
		};
	}
	if state.task_editor().preview.is_some() {
		return escape(Message::TaskEditor(crate::task_editor::Action::Preview(
			None,
		)));
	}
	if state
		.calendar
		.edit_draft
		.as_ref()
		.is_some_and(|draft| draft.repeat_preview.is_some())
	{
		return escape(Message::EventEdit(
			EventEditMessage::EventEditRepeatPreview(None),
		));
	}

	// An event or time block dragged on a calendar grid is put back where it
	// started before anything else looks at the key, so Escape cancels the
	// drag instead of closing the view underneath it.
	if state.calendar_dragging {
		return escape(Message::Calendar(CalendarMessage::CalendarDragCancelled));
	}
	if escape_pressed && !state.calendar_selection.ids.is_empty() {
		return Some(Message::Calendar(CalendarMessage::SelectionCleared));
	}

	// A task that is in the air is put back where it started before anything
	// else looks at the key, so Escape cancels the drag instead of closing the
	// view underneath it.
	if state.timeblocking.dragging.is_some() {
		return escape(Message::TimeBlocking(
			crate::timeblocking::Action::CancelDrag,
		));
	}
	if state.timeblocking.planner.renaming.is_some() {
		// A stream name being typed is cancelled before the view closes.
		return escape(Message::TimeBlocking(
			crate::timeblocking::Action::ClockRail(
				crate::timeblocking::clock_rail::Action::CancelRename,
			),
		));
	}

	// The alarm popup and alarm setting mode are put away with Escape before
	// anything behind them is.
	if state.alarms.editor.is_some() {
		return escape(Message::Alarms(alarms::Action::CloseEditor));
	}
	if state.alarms.mode {
		return escape(Message::Alarms(alarms::Action::ModeToggled));
	}
	// The calendar's own popups wait their turn further down.
	if state.popup.is_some_and(|popup| !popup.is_calendar()) {
		return escape(Message::Navigation(NavigationMessage::PopupDismissed));
	}
	if state.activity.open {
		return escape(Message::Navigation(NavigationMessage::ActivityLogToggled));
	}

	// A menu, form or pick in a task list goes before what is open beside it.
	if escape_pressed && let Some(message) = crate::task_bulk::key(state, &key, modifiers) {
		return Some(message);
	}

	if state.task_editor().estimate_task.is_some() {
		return escape(Message::TaskEditor(
			crate::task_editor::Action::CloseEstimate,
		));
	}
	if state.travel.open.is_some() {
		return escape(Message::Travel(crate::travel::Action::CloseLeg));
	}
	if state.habits.day_dialog.is_some() {
		return escape(Message::Habits(crate::habits::Action::CloseDay));
	}
	if state.habits.confirm_delete.is_some() {
		return escape(Message::Habits(crate::habits::Action::DeleteCancelled));
	}
	if state.habits.form.is_some() {
		// Typing into the habit form must not reach the clock shortcuts.
		return escape(Message::Habits(crate::habits::Action::CancelEdit));
	}
	if state.inbox.draft.is_some() {
		// Typing into the popup must not reach the clock shortcuts. Escape
		// leaves the calendar preview first, back to the form it came from.
		return escape(Message::Inbox(if state.inbox.preview.is_some() {
			crate::inbox::Action::Preview(crate::inbox::preview::PreviewAction::Close)
		} else {
			crate::inbox::Action::Cancel
		}));
	}
	if state.brain_dump.open.is_some() {
		// The page is an editor: only Escape leaves it, and no shortcut may
		// steal a space while it is being written.
		return escape(Message::BrainDump(crate::brain_dump::Action::Close));
	}
	if state.work_tracking.distraction_open {
		return escape(Message::WorkTracking(
			crate::focus::Action::CloseDistraction,
		));
	}
	if state.work_tracking.session_edit.is_some() {
		return escape(Message::WorkTracking(crate::focus::Action::CloseSession));
	}
	if state.timeblocking.focus.is_some() && state.work_tracking.pomodoro_menu {
		return escape(Message::WorkTracking(crate::focus::Action::PomodoroMenu(
			false,
		)));
	}
	if state.timeblocking.focus.is_some() && state.work_tracking.end_menu {
		return escape(Message::WorkTracking(crate::focus::Action::EndMenu(false)));
	}
	if state.timeblocking.focus.is_some() && state.work_tracking.distraction_menu.is_some() {
		return escape(Message::WorkTracking(
			crate::focus::Action::DistractionMenu(None),
		));
	}
	if state.timeblocking.focus.is_some() {
		// A task opened from the view closes before the view does.
		return escape(if state.calendar.open_event.is_some() {
			Message::Event(EventMessage::EventClosed)
		} else {
			Message::TimeBlocking(crate::timeblocking::Action::CloseView)
		});
	}
	if state.floating_editors()
		&& state.calendar.open_event.is_none()
		&& state.timeblocking.block.is_some()
		&& escape_pressed
	{
		return Some(Message::TimeBlocking(crate::timeblocking::Action::Close));
	}
	if state.calendar.edit_draft.is_some() {
		return escape(Message::Event(EventMessage::EventClosed));
	}
	if state.screen == Screen::Dashboards
		&& let Some(message) = crate::dashboards::key(state, &key, modifiers)
	{
		return Some(message);
	}
	if state.two_week_more.is_some() && state.calendar.open_event.is_none() && escape_pressed {
		return Some(Message::Calendar(CalendarMessage::CalendarTwoWeekMore(
			None,
		)));
	}
	// The lists have no use for the hour grid's arrow keys.
	if let Some(message) = crate::task_bulk::key(state, &key, modifiers) {
		return Some(message);
	}
	if modifiers.command() {
		// A range view stands in for whichever screen is selected, so the grid
		// is on show in those as well as on the Calendar screen itself.
		let grid_showing = state.range_view_active()
			|| state.day_plan_active()
			|| state.screen == Screen::Calendar;
		let zoom = |factor| {
			Some(Message::Calendar(CalendarMessage::CalendarZoomed {
				factor,
				anchor: None,
			}))
		};
		return match key.as_ref() {
			Key::Character(",") => Some(Message::Navigation(NavigationMessage::ScreenSelected(
				Screen::Settings,
			))),
			// `=` and `_` are the same keys as `+` and `-`, with Shift the other
			// way round, so nobody has to hold Shift to zoom in.
			Key::Character("+" | "=") if grid_showing => zoom(calendar::ZOOM_STEP),
			Key::Character("-" | "_") if grid_showing => zoom(1.0 / calendar::ZOOM_STEP),
			Key::Character("0") if grid_showing => {
				Some(Message::Calendar(CalendarMessage::CalendarZoomReset))
			}
			_ => None,
		};
	}

	// Routines are written in, so they keep to their own keys.
	if state.screen == Screen::Routines {
		return routine_key(state, key);
	}

	// The notepad is for writing, so the shortcuts are left off while it is on
	// show: a space would otherwise silence an alarm halfway through a word.
	if matches!(
		state.screen,
		Screen::Notepad
			| Screen::BrainDump
			| Screen::Notes
			| Screen::Me
			| Screen::Measurements
			| Screen::People
			| Screen::Overdue
			| Screen::Inbox
			| Screen::Today
			| Screen::Triaged
	) {
		return match key.as_ref() {
			// An open note comes away first; a second press leaves the screen.
			Key::Named(Named::Escape)
				if state.screen == Screen::Notes && state.notes.open.is_some() =>
			{
				Some(Message::Notes(crate::notes::Action::Back))
			}
			// An open contact comes away first, the same as a task's details.
			Key::Named(Named::Escape) if state.people_panel_open() => {
				Some(Message::People(crate::people::Action::Close))
			}
			// A task's details come away first; a second press leaves.
			Key::Named(Named::Escape)
				if matches!(
					state.screen,
					Screen::Overdue | Screen::Inbox | Screen::Today | Screen::Triaged
				) && state.calendar.open_event.is_some() =>
			{
				Some(Message::Event(EventMessage::EventClosed))
			}
			Key::Named(Named::Escape) => Some(Message::Navigation(
				NavigationMessage::ScreenSelected(Screen::Calendar),
			)),
			_ => None,
		};
	}

	// The hour grid of the day and week views moves an hour at a time under
	// the arrow keys. The month and two-week grids are not laid out by the
	// hour, so they are left alone.
	let hour_grid_showing = match state.view {
		CalendarView::Week => true,
		CalendarView::Day => state.screen == Screen::Calendar || state.day_plan_active(),
		CalendarView::TwoWeek | CalendarView::Month | CalendarView::Schedule => false,
	};
	let step = |hours| {
		Some(Message::Calendar(CalendarMessage::CalendarGridStepped(
			hours,
		)))
	};

	match key.as_ref() {
		Key::Named(Named::ArrowUp) if hour_grid_showing => step(-1),
		Key::Named(Named::ArrowDown) if hour_grid_showing => step(1),
		// The clock no longer has a place on the calendar, so a space only
		// has something to do while an alarm is ringing.
		Key::Named(Named::Space) if state.alarm_active => {
			Some(Message::System(SystemMessage::Dismiss))
		}
		Key::Named(Named::Escape) => {
			// An event opened from the habit's page closes before the habit.
			if state.life_habit_open() && state.calendar.open_event.is_some() {
				Some(Message::Event(EventMessage::EventClosed))
			} else if state.life_habit_open() {
				Some(Message::Life(crate::life::Action::CloseHabit))
			} else if state.life_beside_open() {
				Some(Message::Life(crate::life::Action::Beside(Box::new(
					crate::life::Action::Close,
				))))
			} else if state.life_panel_open() || state.life_area_open() {
				Some(Message::Life(crate::life::Action::Close))
			} else if state.calendar.open_event.is_some() {
				Some(Message::Event(EventMessage::EventClosed))
			} else if state.timeblocking.block.is_some() {
				Some(Message::TimeBlocking(crate::timeblocking::Action::Close))
			} else if state.popup.is_some() {
				Some(Message::Navigation(NavigationMessage::PopupDismissed))
			} else if state.alarm_active {
				Some(Message::System(SystemMessage::Dismiss))
			} else if state.screen != Screen::Calendar {
				Some(Message::Navigation(NavigationMessage::ScreenSelected(
					Screen::Calendar,
				)))
			} else {
				None
			}
		}
		_ => None,
	}
}

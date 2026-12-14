//! Moving between screens.

use super::*;

pub(super) fn update(state: &mut State, message: NavigationMessage) -> Task<Message> {
	match message {
		NavigationMessage::TaskListsSelected => {
			let screen = if state.screen.is_task_list() {
				state.screen
			} else {
				Screen::Overdue
			};
			open_task_lists(state, screen)
		}
		NavigationMessage::TaskListOpened(kind) => {
			use zenosyne_core::unresolved::Kind;
			let screen = match kind {
				Kind::Unfinished => Screen::Overdue,
				Kind::Inbox => Screen::Inbox,
				Kind::Unslotted => Screen::Today,
			};
			open_task_lists(state, screen)
		}
		NavigationMessage::PlanTabSelected(tab) => {
			if tab == PlanTab::Schedule && !state.range_view_active() {
				return Task::none();
			}
			select_screen(
				state,
				match tab {
					PlanTab::Schedule => Screen::Calendar,
					PlanTab::Overdue => Screen::Overdue,
					PlanTab::Inbox => Screen::Inbox,
					PlanTab::Today => Screen::Today,
					PlanTab::Backlog => Screen::Backlog,
				},
			)
		}
		NavigationMessage::PlanDaySelected => {
			state.standalone_tasks = false;
			state.plan_view = CalendarView::Day;
			let was_planning = state.range_view_active();
			state.view = CalendarView::Day;
			let close = range_view_transition(state, was_planning, Task::none());
			let screen = match state.screen {
				Screen::Overdue | Screen::Inbox | Screen::Today | Screen::Backlog => state.screen,
				_ => Screen::Overdue,
			};
			Task::batch([
				close,
				select_screen(state, screen),
				show_calendar(state),
				ui::calendar::scroll_to_now(
					state.calendar.hour_height,
					state.config.calendar.day_end_minutes(),
				),
			])
		}
		NavigationMessage::ViewMenuToggled => {
			state.toggle_popup(Popup::ViewMenu);
			Task::none()
		}
		NavigationMessage::DoPlanMenuToggled => {
			state.toggle_popup(Popup::DoPlanMenu);
			Task::none()
		}
		NavigationMessage::MoreMenuToggled => {
			if state.toggle_popup(Popup::MoreMenu) {
				state.activity.open = false;
			}
			Task::none()
		}
		NavigationMessage::ClockToggled => {
			if state.toggle_popup(Popup::Clock) {
				state.activity.open = false;
			}
			Task::none()
		}
		NavigationMessage::ActivityLogToggled => {
			state.activity.toggle_log();
			if state.activity.open {
				state.close_plan_menus();
				state.close_popup(Popup::MoreMenu);
				state.close_popup(Popup::Clock);
				state.close_popup(Popup::NewMenu);
			}
			Task::none()
		}
		NavigationMessage::ActivityLogEntryCopied(text) => iced::clipboard::write(text),
		NavigationMessage::ActivityLogTraceToggled(error) => {
			state.activity.toggle_trace(error);
			Task::none()
		}
		NavigationMessage::NewMenuToggled => {
			// The list and the log rise from the same place.
			if state.toggle_popup(Popup::NewMenu) {
				state.activity.open = false;
			}
			Task::none()
		}
		NavigationMessage::PopupDismissed => {
			state.popup = None;
			Task::none()
		}
		NavigationMessage::ScreenSelected(screen) => select_top_level_screen(state, screen),
	}
}

/// The Tasks lists on their own, the way the Tasks button opens them, at
/// `screen`.
fn open_task_lists(state: &mut State, screen: Screen) -> Task<Message> {
	if !state.standalone_tasks {
		state.calendar.open_event = None;
		state.travel.open = None;
	}
	state.standalone_tasks = true;
	select_top_level_screen(state, screen)
}

fn select_top_level_screen(state: &mut State, screen: Screen) -> Task<Message> {
	let was_planning = state.range_view_active();
	state.view = CalendarView::Day;
	let close = range_view_transition(state, was_planning, Task::none());
	Task::batch([close, select_screen(state, screen)])
}

/// Change sidebar content without changing the planning range.
pub(super) fn select_screen(state: &mut State, screen: Screen) -> Task<Message> {
	state.notes.attach_target = None;
	state.view_layout_input = None;
	// Choosing a destination puts any popup away.
	state.popup = None;
	state.activity.open = false;
	// Alarm setting belongs to the day view, so leaving it ends both.
	state.alarms.mode = false;
	state.alarms.editor = None;
	// Each task list opens its own selection in the details pane.
	let tasks_screen = |screen: Screen| screen.is_task_list() || screen == Screen::Routines;
	if screen != state.screen && (tasks_screen(screen) || tasks_screen(state.screen)) {
		state.calendar.open_event = None;
		state.travel.open = None;
		state.inbox.picker = None;
	}
	if screen == Screen::Habits {
		state.calendar.open_event = None;
		state.travel.open = None;
		state.habits.confirm_delete = None;
	} else {
		state.habits.menu = None;
		state.habits.section_edit = None;
	}
	if screen != Screen::Habits {
		state.habits.calendar_habit = None;
	}
	let left_notes = if state.screen == Screen::Notes && screen != Screen::Notes {
		crate::notes::leave(state)
	} else {
		Task::none()
	};
	state.screen = screen;
	if !screen.is_task_list() {
		state.standalone_tasks = false;
	}
	if screen != Screen::BrainDump {
		state.brain_dump.open = None;
	}
	let close = crate::timeblocking::close(state);
	let close = Task::batch([close, left_notes]);
	if screen == Screen::Notes {
		Task::batch([close, crate::notes::refresh(state)])
	} else if screen == Screen::People {
		Task::batch([close, crate::people::refresh(state)])
	} else if screen == Screen::Habits {
		Task::batch([
			close,
			Task::done(Message::Habits(crate::habits::Action::Refresh)),
		])
	} else if screen == Screen::Life {
		let page = state.life.page;
		Task::batch([
			close,
			crate::life::update(state, crate::life::Action::ShowPage(page)),
		])
	} else if screen == Screen::Settings {
		// Settings says whether the tokens work, as of now.
		state.inbox.voice.recheck_token();
		state.travel.mapbox.0.recheck();
		// The monitors offered under "Multimonitor" are the ones connected now.
		let monitors =
			crate::blocking::run(|| crate::monitors::list().map_err(|error| format!("{error:#}")))
				.map(|listed| Message::Settings(SettingsMessage::MonitorsListed(listed)));
		Task::batch([close, super::on_settings::check_tokens(state), monitors])
	} else {
		close
	}
}

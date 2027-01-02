//! Moving between screens.

use super::*;

pub(super) fn update(state: &mut State, message: NavigationMessage) -> Task<Message> {
	match message {
		NavigationMessage::AgendaTasksPressed => {
			let target = match state.current_agenda_or_tasks() {
				Some(Screen::Calendar) => state.last_task_list,
				Some(_) => Screen::Calendar,
				None => state.last_agenda_or_tasks,
			};
			if target.is_task_list() {
				open_task_lists(state, target)
			} else {
				select_top_level_screen(state, target)
			}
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
		NavigationMessage::PlanClosed => {
			let range = state.range_view_active();
			if !range && !state.day_plan_active() {
				return Task::none();
			}
			state.clear_calendar_overlays();
			state.alarms.mode = false;
			if state.routine_timeboxing()
				&& let Some(flow) = &mut state.routines.flow
			{
				flow.calendar_hidden = true;
			}
			if state.screen.is_task_list() {
				state.standalone_tasks = true;
			}
			state.view = CalendarView::Day;
			state.habits.calendar_habit = None;
			state.two_week_more = None;
			state.week_hover = None;
			let close = if range {
				state.calendar.draft = None;
				let event = super::on_event::update(state, EventMessage::EventClosed);
				Task::batch([event, crate::timeblocking::close(state)])
			} else {
				Task::none()
			};
			range_view_transition(state, range, close)
		}
		NavigationMessage::PaneMenuToggled(menu) => {
			state.toggle_popup(Popup::PaneActions(menu));
			Task::none()
		}
		NavigationMessage::PaneAction(action) => {
			if matches!(state.popup, Some(Popup::PaneActions(_))) {
				state.popup = None;
			}
			dispatch(state, *action)
		}
		NavigationMessage::TextCopied(text) => iced::clipboard::write(text),
		NavigationMessage::ViewMenuToggled => {
			state.toggle_popup(Popup::ViewMenu);
			Task::none()
		}
		NavigationMessage::MoreMenuToggled => {
			if state.toggle_popup(Popup::MoreMenu) {
				state.activity.open = false;
			}
			Task::none()
		}
		NavigationMessage::QuickMenu(side, open) => {
			if open {
				state.popup = Some(Popup::QuickMenu(side));
				state.activity.open = false;
			} else {
				state.close_popup(Popup::QuickMenu(side));
			}
			Task::none()
		}
		NavigationMessage::HoldMenu(slot, open) => {
			if open {
				state.popup = Some(Popup::HoldMenu(slot));
				state.activity.open = false;
			} else {
				state.close_popup(Popup::HoldMenu(slot));
			}
			Task::none()
		}
		NavigationMessage::QuickPage(page) => {
			use zenosyne_core::app_drawer::Drawer;
			use zenosyne_core::quick_menu::Page;
			use zenosyne_core::timekeeping::Tab;
			let before = state.popup;
			state.close_quick_menus();
			let screen = match page {
				Page::MultiDay => return dispatch(state, ui::plan_view_message(CalendarView::Day)),
				Page::Month => return dispatch(state, ui::plan_view_message(CalendarView::Month)),
				Page::Agenda => {
					return dispatch(state, ui::plan_view_message(CalendarView::Schedule));
				}
				Page::Week => return dispatch(state, ui::plan_view_message(CalendarView::Week)),
				Page::TwoWeeks => {
					return dispatch(state, ui::plan_view_message(CalendarView::TwoWeek));
				}
				Page::Toggle => {
					let press = NavigationMessage::AgendaTasksPressed;
					return dispatch(state, Message::Navigation(press));
				}
				Page::Tasks => return open_task_lists(state, state.last_task_list),
				Page::Timer => return open_clock(state, Some(Tab::Timer)),
				Page::Alarms => return open_clock(state, Some(Tab::Alarm)),
				Page::Clock => return open_clock(state, None),
				Page::More => {
					if state.toggle_popup(Popup::MoreMenu) {
						state.activity.open = false;
					}
					return Task::none();
				}
				Page::AllApps | Page::OtherApps => {
					let popup = Drawer::of(page).map(Popup::AppDrawer);
					if popup == before {
						return Task::none();
					}
					state.popup = popup;
					state.activity.open = false;
					state.app_search.clear();
					return iced::widget::operation::focus(iced::widget::Id::new(
						ui::app_drawer::SEARCH_INPUT,
					));
				}
				Page::Logs => {
					let log = NavigationMessage::ActivityLogToggled;
					return dispatch(state, Message::Navigation(log));
				}
				Page::Timeline => Screen::Calendar,
				Page::Routines => Screen::Routines,
				Page::Notepad => Screen::Notepad,
				Page::BrainDump => Screen::BrainDump,
				Page::Dashboards => Screen::Dashboards,
				Page::Measurements => Screen::Measurements,
				Page::Travel => Screen::Travel,
				Page::Settings => Screen::Settings,
				Page::About => Screen::About,
				Page::Life => Screen::Life,
				Page::Notes => Screen::Notes,
				Page::People => Screen::People,
				Page::Me => Screen::Me,
				Page::Habits => Screen::Habits,
				Page::Strength => Screen::Strength,
				Page::Flow => Screen::Flow,
				// Only the phone has these.
				Page::Food | Page::ScreenTime | Page::Fitness => return Task::none(),
			};
			select_top_level_screen(state, screen)
		}
		NavigationMessage::AppSearched(typed) => {
			state.app_search = typed;
			Task::none()
		}
		NavigationMessage::AppSearchEntered => {
			let Some(Popup::AppDrawer(drawer)) = state.popup else {
				return Task::none();
			};
			if state.app_search.trim().is_empty() {
				return Task::none();
			}
			let first = ui::app_drawer::found(state, drawer).first().copied();
			first.map_or_else(Task::none, |page| {
				dispatch(
					state,
					Message::Navigation(NavigationMessage::QuickPage(page)),
				)
			})
		}
		NavigationMessage::QuickAction(action) => {
			use crate::calendar::DraftKind;
			use crate::inbox::Action;
			use zenosyne_core::ai_input::Capture;
			use zenosyne_core::quick_menu::QuickAction;
			state.close_quick_menus();
			let kind = match action {
				QuickAction::Task => Some(DraftKind::Task),
				QuickAction::Event => Some(DraftKind::Event),
				QuickAction::TimeBlock => Some(DraftKind::TimeBlock),
				QuickAction::Habit => Some(DraftKind::Habit),
				_ => None,
			};
			let form = match action.capture() {
				Capture::Manual => Action::NewTask,
				capture => Action::NewMultimedia(capture),
			};
			let form = dispatch(state, Message::Inbox(form));
			let Some(kind) = kind else {
				return form;
			};
			let kind = dispatch(state, Message::Inbox(Action::KindSelected(kind)));
			Task::batch([form, kind])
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
				state.close_quick_menus();
				state.close_popup(Popup::Clock);
				state.close_popup(Popup::MediaMenu);
			}
			Task::none()
		}
		NavigationMessage::ActivityLogEntryCopied(text) => iced::clipboard::write(text),
		NavigationMessage::MediaMenuToggled => {
			if state.toggle_popup(Popup::MediaMenu) {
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

/// The clock's popup, on one of its tabs or the one it was last on.
fn open_clock(state: &mut State, tab: Option<zenosyne_core::timekeeping::Tab>) -> Task<Message> {
	state.popup = Some(Popup::Clock);
	state.activity.open = false;
	tab.map_or_else(Task::none, |tab| {
		dispatch(
			state,
			Message::Timekeeping(crate::timekeeping::Action::Tab(tab)),
		)
	})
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
	state.bottom_navigation.selected = None;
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
	} else if screen == Screen::Me {
		Task::batch([close, crate::me::show(state)])
	} else if screen == Screen::People {
		Task::batch([close, crate::people::refresh(state)])
	} else if screen == Screen::Habits {
		Task::batch([
			close,
			Task::done(Message::Habits(crate::habits::Action::Refresh)),
		])
	} else if screen == Screen::Dashboards {
		Task::batch([close, crate::dashboards::show(state)])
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
		Task::batch([close, super::on_settings::check_tokens(state)])
	} else {
		close
	}
}

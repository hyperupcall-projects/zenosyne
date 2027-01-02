//! The interface.
//!
//! The root is wrapped in `responsive`, so the layout is chosen from the
//! space the window actually has rather than from a guess made at startup.
//! That is what lets the same code look deliberate at 180px and at 900px.

mod about;
pub mod alarms;
mod anchored_menu;
pub(crate) mod app_drawer;
pub mod bottom_navigation;
pub mod brain_dump;
pub mod button;
pub mod calendar;
mod chart;
pub(crate) mod clock_dial;
mod clock_rail;
mod color_picker;
pub mod controls;
pub mod dashboards;
pub(crate) mod delegate;
mod description;
mod drop_preview;
pub(crate) mod error_dialog;
pub mod flash;
pub mod habits;
mod hold_menu;
pub mod inbox;
pub mod layout;
pub mod life;
pub mod links;
pub mod me;
pub mod measurements;
pub(crate) mod meetings;
mod more_menu;
pub(crate) mod motion;
mod nav_icon;
mod navigation;
pub mod notepad;
pub mod notes;
mod page_tabs;
pub(crate) mod pane_actions;
mod panel_footer;
pub mod people;
mod pick_area;
mod quick_menu;
pub mod recurrence;
pub mod reminders;
mod resize_handle;
mod rounded_clip;
pub mod routines;
mod section_icon;
pub mod settings;
pub mod sleep;
pub mod sleep_alarms;
pub mod source_icon;
mod step_icon;
mod swipe;
mod target_editor;
mod task_bulk;
mod task_drag;
pub(crate) mod task_drop;
mod task_input;
mod task_list;
pub mod time_span;
pub mod timeblocking;
pub mod timekeeping;
pub mod travel;
mod weekly_task_list;

pub use navigation::*;
pub use panel_footer::*;

pub use button::button;
use iced::widget::{Space, column, container, mouse_area, responsive, row, text, tooltip};
use iced::{Alignment, Center, Element, Fill, Length, Padding, Size};
pub(crate) use task_list::reveal_task;

use crate::app::{
	CalendarMessage, CalendarView, NavigationMessage, Pane, PlanTab, ResizeEdge, SystemMessage,
};
use crate::app::{Message, Popup, Screen, State};
use crate::motion::Nav;
use zenosyne_core::footer;
use zenosyne_core::more_menu::Item;
use zenosyne_core::quick_menu::{Choice, Page, Slot, Wide};
use zenosyne_core::theme as look;
use zenosyne_core::theme::plan_layout::{PlanLayout, SWITCH_INTERVAL_LABEL};

use layout::Metrics;

/// Align the floating editor with the panel's visible top edge.
pub fn editor_window_top(state: &State) -> f32 {
	state.screen_margin()
}

pub fn editor_window(state: &State) -> Element<'_, Message> {
	let content = responsive(move |size| {
		if state.travel.map.active {
			return crate::travel::map::view(state);
		}
		// Checked before the range views: a contact opened while the week is
		// on show takes this window over until it is closed.
		if state.people_panel_open() {
			let metrics = Metrics::of(size);
			return container(people::panel(state, &metrics))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		if state.life_panel_open() {
			// An event opened from a habit's page goes beside it, as on the
			// Habits tab.
			let page = if state.life_habit_open() && state.calendar_details_open() {
				let width = state.pane_width(Pane::Life).min(size.width);
				let habit = Metrics::of(Size::new(width, size.height));
				let rest = (size.width - width).max(1.0);
				let detail = Metrics::of(Size::new(rest, size.height));
				row![
					container(life::panel(state, &habit)).width(width),
					container(calendar::details_pane(state, &detail)).width(Fill),
				]
				.height(Fill)
				.into()
			} else {
				life::panel(state, &Metrics::of(size))
			};
			let metrics = Metrics::of(size);
			// Date pickers opened from the panel belong to this window.
			let mut layers = vec![page];
			push_editor_dialogs(&mut layers, state, &metrics);
			return container(iced::widget::stack(layers))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		// Checked before the range views for the same reason. An event opened
		// from the habit's page goes beside it.
		if state.habit_panel_open() {
			let width = state.pane_width(Pane::Habit).min(size.width);
			let metrics = Metrics::of(Size::new(width, size.height));
			let mut panes = row![container(habits::panel(state, &metrics)).width(width)];
			if state.calendar_details_open() {
				let width = state
					.config
					.views
					.detail_width()
					.min((size.width - width).max(1.0));
				let metrics = Metrics::of(Size::new(width, size.height));
				panes = panes.push(container(calendar::details_pane(state, &metrics)).width(width));
			}
			let metrics = Metrics::of(size);
			let mut layers = vec![panes.height(Fill).into()];
			push_editor_dialogs(&mut layers, state, &metrics);
			return container(iced::widget::stack(layers))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		if state.range_view_active() {
			let metrics = Metrics::of(size);
			let (content, name) = if state.view == CalendarView::Schedule {
				(calendar::schedule_view(state, &metrics), "Schedule")
			} else if state.monthly() {
				(calendar::monthly_view(state, &metrics), "Month")
			} else if state.two_weekly() {
				(calendar::two_week_view(state, &metrics), "2 Weeks")
			} else {
				(calendar::weekly_view(state, &metrics), "Week")
			};
			let mut view_header = row![text(name).size(metrics.label()),]
				.spacing(12)
				.align_y(Alignment::Center);
			if state.weekly() && !state.monthly() {
				view_header = view_header.push(
					crate::ui::controls::toggler(state.config.calendar.weekly_task_list)
						.label("Show task list")
						.text_size(metrics.label())
						.on_toggle(|v0| {
							Message::Calendar(CalendarMessage::CalendarTaskListToggled(v0))
						}),
				);
			}
			let body: Element<'_, Message> =
				if state.weekly() && state.config.calendar.weekly_task_list {
					content
				} else {
					column![view_header.padding([4, 8]), content]
						.height(Fill)
						.into()
				};
			let mut layers = vec![body];
			if state.timeblocking.focus.is_some() && !state.calendar_details_open() {
				layers.push(timeblocking::focus_page(state, &metrics));
			}
			push_editor_dialogs(&mut layers, state, &metrics);
			if let Some((task, pointer)) = range_drag_ghost(state) {
				layers.push(drag_ghost(state, task, &metrics, pointer, size));
			}
			return container(iced::widget::stack(layers))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		let mut panes = row![];
		let plan_width = if state.day_plan_active() {
			state.pane_width(Pane::PlanCalendar)
		} else {
			0.0
		};
		if state.day_plan_active() {
			let width = plan_width.min(size.width);
			let metrics = Metrics::of(Size::new(width, size.height));
			// Focus replaces the day timeline; Plan gets its own pane beside it.
			let pane = if state.timeblocking.focus.is_some() {
				timeblocking::focus_page(state, &metrics)
			} else {
				calendar::view(state, &metrics)
			};
			panes = panes.push(container(pane).width(width));
		}
		if state.timeblocking.block.is_some() {
			let width = state.config.views.time_block_width().min(size.width);
			let metrics = Metrics::of(Size::new(width, size.height));
			panes = panes.push(container(timeblocking::panel(state, &metrics)).width(width));
		}
		if state.calendar_details_open() {
			let block = if state.timeblocking.block.is_some() {
				state.config.views.time_block_width()
			} else {
				0.0
			};
			let width = state
				.config
				.views
				.detail_width()
				.min((size.width - block - plan_width).max(1.0));
			let metrics = Metrics::of(Size::new(width, size.height));
			panes = panes.push(container(calendar::details_pane(state, &metrics)).width(width));
		}
		let metrics = Metrics::of(size);
		let mut layers = vec![panes.height(Fill).into()];
		push_editor_dialogs(&mut layers, state, &metrics);
		if let Some((task, pointer)) = range_drag_ghost(state) {
			layers.push(drag_ghost(state, task, &metrics, pointer, size));
		}
		container(iced::widget::stack(layers))
			.width(Fill)
			.height(Fill)
			.style(controls::surface)
			.into()
	});
	let framed = window_frame(
		state,
		calendar::track_window(content),
		"editor-body",
		state.editor_window,
	);
	let framed = motion::leaves(framed, state.motion.flights(), false, panel_side(state));
	let Some(sidebar) = &state.sidebar else {
		return task_drop::host(framed);
	};
	task_drop::host(iced::widget::stack![
		framed,
		resize_handle::handle(
			ResizeEdge::Overlay,
			sidebar.side,
			resize_handle::Place::FromFar(0.0),
		)
	])
}

/// Add task dialogs belong to the main sidebar even while a planning window
/// is open. Keep the form's auxiliary dialogs (pickers, estimates, etc.) with it.
fn push_editor_dialogs<'a>(
	layers: &mut Vec<Element<'a, Message>>,
	state: &'a State,
	metrics: &Metrics,
) {
	if state.inbox.draft.is_none() {
		push_dialogs(layers, state, metrics);
	}
}

/// The calendar preview of the edited item's repeat, while it is open.
fn repeat_preview<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let draft = state.calendar.edit_draft.as_ref()?;
	Some(recurrence::preview(
		&draft.rule,
		draft.start.date_naive(),
		draft.repeat_preview?,
		state.config.calendar.first_day_of_week,
		None,
		metrics,
		|month| Message::EventEdit(crate::app::EventEditMessage::EventEditRepeatPreview(month)),
	))
}

/// The calendar preview of the open task's repeat, or of its deadlines.
fn task_preview<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	use crate::task_editor::{Action, Preview};
	let (kind, month) = state.task_editor().preview?;
	let task = crate::task_editor::open_task(state)?;
	let rule = crate::task_editor::simple_repeat(state, task)?;
	let (anchor, _) = crate::task_editor::repeat_rule(state, task);
	let deadline = match kind {
		Preview::Repeat => None,
		Preview::Deadline => Some(crate::task_editor::repeat_deadline(
			state,
			task,
			rule.repeat,
			anchor,
		)?),
	};
	Some(recurrence::preview(
		rule,
		anchor,
		month,
		state.config.calendar.first_day_of_week,
		deadline,
		metrics,
		move |month| Message::TaskEditor(Action::Preview(month.map(|month| (kind, month)))),
	))
}

/// Whether the question after a drag belongs in the main panel though a second
/// window is open and has the other dialogs: the event is in the panel's day,
/// and the second window has no time grid to show it on.
fn move_asked_in_panel(state: &State) -> bool {
	let Some(pending) = &state.calendar.pending_move else {
		return false;
	};
	// A night's times can also be typed, in its own form in that window.
	let typed = state
		.calendar
		.edit_draft
		.as_ref()
		.is_some_and(|draft| draft.sleep.is_some() && draft.id == pending.id);
	state.editor_window.is_some()
		&& state.inbox.draft.is_none()
		&& state.screen == Screen::Calendar
		&& !state.range_view_active()
		&& !state.day_plan_active()
		&& !typed
}

/// Keep the dialog list shared so each host renders the same supporting dialogs.
fn push_dialogs<'a>(layers: &mut Vec<Element<'a, Message>>, state: &'a State, metrics: &Metrics) {
	if state.screen == Screen::Settings && state.reminders.editor.is_some() {
		layers.push(reminders::editor_overlay(state, metrics));
	}
	if state.screen == Screen::Settings && state.sleep_alarm_editor.is_some() {
		layers.push(sleep_alarms::editor_overlay(state, metrics));
	}
	if state.timeblocking.pending_recurring.is_some() {
		layers.push(timeblocking::recurring_confirmation(state, metrics));
	}
	if state.timeblocking.pending_join.is_some() {
		layers.push(timeblocking::join_confirmation(state, metrics));
	}
	if state.timeblocking.pending_into.is_some() {
		layers.push(timeblocking::into_confirmation(state, metrics));
	}
	if state.work_tracking.session_edit.is_some() {
		layers.push(timeblocking::session_editor(state, metrics));
	}
	if state.work_tracking.distraction_open {
		layers.push(timeblocking::distraction_overlay(state, metrics));
	}
	if state.brain_dump.open.is_some() {
		layers.push(brain_dump::editor_overlay(state, metrics));
	}
	if state.inbox.draft.is_some() {
		layers.push(inbox::add_something_overlay(state, metrics));
	}
	if state.task_editor().estimate_task.is_some() {
		layers.push(timeblocking::estimate_overlay(state, metrics));
	}
	if state.calendar.pending_delete.is_some() {
		layers.push(calendar::delete_confirmation(state, metrics));
	}
	if state.calendar.pending_move.is_some() && !move_asked_in_panel(state) {
		layers.push(calendar::move_confirmation(state, metrics));
	}
	if state.task_bulk.pending.is_some() {
		layers.push(task_bulk::confirmation(state, metrics));
	}
	if state.description_popup.is_some() {
		layers.push(description::overlay(state, metrics));
	}
	if state.habits.confirm_delete.is_some() {
		layers.push(habits::delete_confirmation(state, metrics));
	}
	if state.habits.day_dialog.is_some() {
		layers.push(habits::day_dialog(state, metrics));
	}
	if state.screen == Screen::Dashboards {
		layers.extend(dashboards::dialog(state, metrics));
	}
	layers.extend(repeat_preview(state, metrics));
	layers.extend(task_preview(state, metrics));
	if let Some(picker) = &state.picker {
		layers.push(controls::overlay(
			picker,
			metrics,
			state.config.appearance.time_format,
			state.config.calendar.first_day_of_week,
			controls::clock_state(state, "date-picker:time"),
		));
	}
	if state.inbox.voice.debug_open {
		layers.push(crate::voice::debug_overlay(state, metrics));
	}
}

pub fn view(state: &State) -> Element<'_, Message> {
	let content = responsive(move |size| {
		// When the map belongs to the floating window the panel keeps showing
		// what it was: drawing the map in both would make the windows fight
		// over the browser's size and show each other's frames.
		if state.travel.map.active && !state.map_in_editor_window() {
			let map = crate::travel::map::view(state);
			if state.task_creation_window {
				// The dock normally accepts input only over its bottom-aligned
				// task card. The map replaces it and fills the entire surface.
				let bounds = |size: Size| {
					Message::System(SystemMessage::TaskPopoverBounds(
						iced::Rectangle::with_size(size),
					))
				};
				return iced::widget::sensor(map)
					.on_show(bounds)
					.on_resize(bounds)
					.into();
			}
			return map;
		}
		let metrics = Metrics::of(size);

		if state.task_creation_window {
			// The clock's popup or condensed view sits at the end of the dock
			// where its button is, apart from whatever the plus opened.
			let clock = timekeeping::dock(state, &metrics);
			// The dock's plus offers the ways to add before any form opens.
			if state.inbox.draft.is_none() && state.popup == Some(Popup::NewMenu) {
				return iced::widget::stack![inbox::dock_add_menu(state, &metrics), clock].into();
			}
			// A stack is as big as its first layer, and the form is nothing
			// while it is closed, so the whole surface goes first.
			let mut layers = vec![
				Space::new().width(Fill).height(Fill).into(),
				inbox::add_something_overlay(state, &metrics),
				clock,
			];
			if state.task_editor().estimate_task.is_some() {
				layers.push(timeblocking::estimate_overlay(state, &metrics));
			}
			if state.description_popup.is_some() {
				layers.push(description::overlay(state, &metrics));
			}
			layers.extend(repeat_preview(state, &metrics));
			if let Some(picker) = &state.picker {
				layers.push(controls::overlay(
					picker,
					&metrics,
					state.config.appearance.time_format,
					state.config.calendar.first_day_of_week,
					controls::clock_state(state, "date-picker:time"),
				));
			}
			if state.inbox.voice.debug_open {
				layers.push(crate::voice::debug_overlay(state, &metrics));
			}
			return iced::widget::stack(layers).into();
		}

		if state.sidebar.is_some() && state.inbox.draft.is_some() {
			// Task creation replaces the whole sidebar, including navigation
			// and the add-task footer. Supporting dialogs stay above the form.
			let mut layers = Vec::new();
			push_dialogs(&mut layers, state, &metrics);
			return iced::widget::stack(layers).into();
		}

		let main_metrics = metrics;
		let nav_width = size.width;
		let nav_metrics = Metrics::of(size);

		let content: Element<'_, Message> = match (state.screen, metrics.breakpoint) {
			(Screen::Settings, _) => settings::view(state, &metrics),
			// The notepad takes the whole window for the same reason: it is
			// somewhere to write, not somewhere to watch the clock from.
			(Screen::Notes, _) => notes::view(state, &metrics),
			(Screen::Me, _) => me::view(state, &metrics),
			(Screen::People, _) => people::view(state, &metrics),
			(Screen::About, _) => about::view(&metrics),
			(Screen::Notepad, _) => notepad::view(state, &metrics),
			(Screen::BrainDump, _) => brain_dump::view(state, &metrics),
			(Screen::Overdue, _) => inbox::overdue(state, &main_metrics),
			(Screen::Inbox, _) => inbox::view(state, &main_metrics),
			(Screen::Today, _) => inbox::today(state, &main_metrics),
			(Screen::Triaged, _) => inbox::triaged(state, &main_metrics),
			(Screen::Backlog, _) => timeblocking::backlog(state, &main_metrics),
			(Screen::Routines, _) => routines::view(state, &main_metrics),
			(Screen::Life, _) => life::view(state, &metrics),
			(Screen::Travel, _) => travel::view(state, &main_metrics),
			(Screen::Habits, _) => habits::view(state, &main_metrics),
			(Screen::Strength, _) => unfinished(Page::Strength, &main_metrics),
			(Screen::Flow, _) => unfinished(Page::Flow, &main_metrics),
			(Screen::Dashboards, _) => dashboards::view(state, &main_metrics),
			(Screen::Measurements, _) => measurements::view(state, &metrics),
			(Screen::Calendar, _) => {
				row![container(calendar::view(state, &main_metrics)).width(Fill)].into()
			}
		};

		// The sleep strip, when sleep is being timed, sits under the
		// navigation as on the phone. Its slot is always there, so the
		// content below keeps its state when the strip comes and goes.
		let mut base = column![
			container(tabs(state, &nav_metrics)).width(Length::Fixed(nav_width)),
			sleep::strip(state).unwrap_or_else(|| Space::new().into()),
			motion::page(
				content,
				page_key(state.screen),
				crate::motion::page_order(state.screen)
			),
		]
		.width(Fill)
		.height(Fill);
		// The bottom bar belongs to the main panel; floating editors never
		// participate in its layout.
		let footer_width = if state.sidebar.is_some() {
			let borders = 2.0 * state.frame_border_width(state.main_window);
			(state.calendar_width() - borders).max(1.0).min(size.width)
		} else {
			size.width
		};
		if state.sidebar.is_some() {
			base = base.push(panel_footer(
				state,
				&nav_metrics,
				Length::Fixed(footer_width),
				footer_width,
			));
		} else {
			base = base.push(panel_footer(state, &nav_metrics, Fill, size.width));
		}
		// Adding/removing a wrapper resets the state of all its descendants.
		// Keep one stack with the calendar first, and append active dialogs.
		// The footer's menus are always there, so a press that opens one goes on.
		let mut layers = vec![
			base.into(),
			quick_menu::view(state, size, footer_width),
			hold_menu::view(state, size, footer_width, PANEL_ACTION_HEIGHT),
		];
		match state.popup {
			Some(Popup::ViewMenu) => layers.push(view_menu(state, &nav_metrics)),
			Some(Popup::MoreMenu) => layers.push(more_menu::view(state, &nav_metrics)),
			Some(Popup::Clock) => layers.push(timekeeping::popup(state, &nav_metrics)),
			Some(Popup::AppDrawer(drawer)) => {
				layers.push(app_drawer::view(state, drawer, &nav_metrics));
			}
			_ => {}
		}
		if state.activity.open {
			layers.push(activity_log(state, &nav_metrics, footer_width));
		}
		layers.extend(sleep::details(state, &metrics));
		// The day timeline lives in the main panel unless planning puts it
		// in the editor. Keep Focus in that same pane when a task opens beside it.
		if state.timeblocking.focus.is_some()
			&& (state.editor_window.is_none()
				|| (!state.day_plan_active() && !state.range_view_active()))
		{
			layers.push(timeblocking::focus_page(state, &metrics));
		}
		// Shared state is visible to both windows, but dialogs have one owner.
		// Add task creation stays in the sidebar, including its supporting dialogs.
		if state.editor_window.is_none() || state.inbox.draft.is_some() {
			push_dialogs(&mut layers, state, &metrics);
		}
		// Settings is in this panel, whatever is open beside it.
		if state.screen == Screen::Settings {
			layers.extend(bottom_navigation::popup(state, &metrics));
		}
		if move_asked_in_panel(state) {
			layers.push(calendar::move_confirmation(state, &metrics));
		}
		if state.popup == Some(Popup::Clock) && state.alarms.editor.is_some() {
			layers.push(alarms::editor_overlay(state, &nav_metrics));
		}
		// The floating task card is drawn last so it is never hidden, and it is
		// only added while a task is actually in the air.
		if let Some(task) = state
			.timeblocking
			.dragging
			.as_deref()
			.and_then(|id| state.calendar.event(id))
			.filter(|_| {
				state.timeblocking.drag_pointer.is_some_and(|point| {
					state.timeblocking.drag_window.or(state.main_window) == state.main_window
						&& iced::Rectangle::with_size(state.main_size).contains(point)
				})
			}) {
			let pointer = state.timeblocking.drag_pointer.unwrap_or_default();
			// The sidebar body is inset from the window, and the pointer is in
			// window coordinates, so shift it into the view's own space.
			let inset = if state.sidebar.is_some() {
				let margin = state.screen_margin();
				iced::Point::new(margin, margin)
			} else {
				iced::Point::ORIGIN
			};
			layers.push(drag_ghost(
				state,
				task,
				&metrics,
				iced::Point::new(pointer.x - inset.x, pointer.y - inset.y),
				size,
			));
		}
		iced::widget::stack(layers).into()
	});
	if state.task_creation_window {
		return content.into();
	}
	let content = calendar::track_window(content);
	let body = window_frame(
		state,
		content,
		if state.sidebar.is_some() {
			"sidebar-body"
		} else {
			"application-body"
		},
		state.main_window,
	);
	let framed: Element<'_, Message> = if let Some(sidebar) = &state.sidebar {
		let margin = state.screen_margin();
		let framed = container(body).padding(margin).width(Fill).height(Fill);
		// The handle straddles the panel's inner edge, without spilling past
		// the window when the margin is too thin to hold half of it.
		let edge = margin + state.calendar_width();
		let grab = (edge - resize_handle::WIDTH / 2.0).min(edge + margin - resize_handle::WIDTH);
		iced::widget::stack![
			framed,
			resize_handle::handle(
				state.panel_edge(),
				sidebar.side,
				resize_handle::Place::FromAnchor(grab),
			)
		]
		.into()
	} else {
		body
	};
	motion::leaves(framed, state.motion.flights(), true, panel_side(state))
}

/// The side of the screen the panel is on, which is where leaves let go of in
/// another window head for.
fn panel_side(state: &State) -> crate::panel::Side {
	state
		.sidebar
		.as_ref()
		.map_or(crate::panel::Side::Right, |sidebar| sidebar.side)
}

/// Tells one page from another, for sliding a new one in. The task lists are
/// one page: their tabs switch between them in place.
fn page_key(screen: Screen) -> u64 {
	use std::hash::{DefaultHasher, Hash, Hasher};
	let mut hasher = DefaultHasher::new();
	if screen.is_task_list() {
		Screen::Inbox.hash(&mut hasher);
	} else {
		screen.hash(&mut hasher);
	}
	hasher.finish()
}

/// The shared border keeps the panel and every floating editor in sync.
fn window_frame<'a>(
	state: &State,
	content: Element<'a, Message>,
	id: &'static str,
	window: Option<iced::window::Id>,
) -> Element<'a, Message> {
	let radius = if state.sidebar.is_some() {
		state.config.views.panel_border_radius()
	} else {
		state.config.views.border_radius()
	};
	let content = container(content).width(Fill).height(Fill).clip(true);
	let body: Element<'_, Message> = {
		let border_width = state.frame_border_width(window);
		let border_color = state.config.views.border_color.0;
		let body_radius = (radius - border_width).max(0.0);

		let body = container(rounded_clip::rounded_clip(content, body_radius))
			.width(Fill)
			.height(Fill)
			.clip(true)
			.style(move |theme: &iced::Theme| container::Style {
				background: Some(theme.palette().background.into()),
				border: iced::Border {
					radius: body_radius.into(),
					..Default::default()
				},
				..Default::default()
			});
		container(body)
			.id(id)
			.width(Fill)
			.height(Fill)
			.clip(true)
			.padding(border_width)
			.style(move |_: &iced::Theme| container::Style {
				background: Some(border_color.into()),
				border: iced::Border {
					radius: radius.into(),
					..Default::default()
				},
				..Default::default()
			})
			.into()
	};
	body
}

fn range_drag_ghost(state: &State) -> Option<(&crate::calendar::Event, iced::Point)> {
	if drop_preview::hides_ghost(state) {
		return None;
	}
	let task = state
		.calendar
		.event(state.timeblocking.dragging.as_deref()?)?;
	let point = task_drop::range_position(
		state,
		state.timeblocking.drag_window.or(state.main_window)?,
		state.timeblocking.drag_pointer?,
	)?;
	Some((task, point))
}

/// Places the floating task card just under the pointer, clamped to the window
/// so it stays fully on screen.
fn drag_ghost<'a>(
	state: &'a State,
	task: &'a crate::calendar::Event,
	metrics: &Metrics,
	pointer: iced::Point,
	size: Size,
) -> Element<'a, Message> {
	/// How far the card trails the pointer, so the pointer reads as holding it.
	const OFFSET: f32 = 12.0;
	let width = (size.width - 24.0).clamp(160.0, 320.0);
	let left = (pointer.x + OFFSET)
		.min((size.width - width - 4.0).max(0.0))
		.max(0.0);
	let top = (pointer.y + OFFSET)
		.min((size.height - 80.0).max(0.0))
		.max(0.0);
	container(timeblocking::drag_ghost(state, task, metrics, width))
		.width(Fill)
		.height(Fill)
		.padding(Padding {
			top,
			left,
			..Padding::default()
		})
		.into()
}

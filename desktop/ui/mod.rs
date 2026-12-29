//! The interface.
//!
//! The root is wrapped in `responsive`, so the layout is chosen from the
//! space the window actually has rather than from a guess made at startup.
//! That is what lets the same code look deliberate at 180px and at 900px.

mod about;
pub mod alarms;
mod anchored_menu;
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
mod habits_charts;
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
pub mod notepad;
pub mod notes;
mod page_tabs;
pub(crate) mod pane_actions;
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
mod timeblocking_focus;
pub mod timekeeping;
pub mod travel;
mod weekly_task_list;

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

/// Height of the bottom footer bar.
const PANEL_ACTION_HEIGHT: f32 = 26.0;
/// The footer's pictures, and the smallest the From media list's may be.
pub(super) const FOOTER_ICON: f32 = 23.0;
/// The space around the Logs card, between it and the footer and window edges.
const ACTIVITY_LOG_GAP: f32 = 4.0;

/// The Plan button names the overview currently selected.
pub fn plan_view_label(state: &State) -> &'static str {
	planning_layout(state.plan_view).label()
}

const PLANNING_VIEWS: [CalendarView; 5] = [
	CalendarView::Day,
	CalendarView::Week,
	CalendarView::TwoWeek,
	CalendarView::Month,
	CalendarView::Schedule,
];

fn planning_layout(view: CalendarView) -> PlanLayout {
	match view {
		CalendarView::Day => PlanLayout::MultiDay,
		CalendarView::Week => PlanLayout::Week,
		CalendarView::TwoWeek => PlanLayout::TwoWeeks,
		CalendarView::Month => PlanLayout::Month,
		CalendarView::Schedule => PlanLayout::AgendaList,
	}
}

/// The tabs of the task lists.
pub const TASKS_LABELS: [&str; 4] = ["Unfinished", "Inbox", "Today", "Backlog"];

/// The destinations kept inside the More menu.
pub const MORE_LABELS: [&str; 5] = ["Measurements", "Travel", "Brain dump", "Routines", "About"];

/// A little breathing room between the menu and the top of the window.
const TAB_TOP_MARGIN: f32 = 4.0;
/// Inset from the left and right edges of the navigation card.
const TAB_SIDE_MARGIN: f32 = 6.0;

/// The least space between the left and right groups of the bar.
const TAB_GROUP_GAP: f32 = 8.0;

const NAV_LABEL: f32 = 13.0;
const NAV_TAB_HEIGHT: f32 = 30.0;
const NAV_ICON: f32 = 22.0;
const AGENDA_TASKS_WIDTH: f32 = 36.0;
const NAV_CAPTION_GAP: f32 = 4.0;
const PLAN_MENU_GAP: f32 = NAV_CAPTION_GAP + 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct CalendarNavSize {
	icon: f32,
	arrow: f32,
	gap: f32,
}

impl CalendarNavSize {
	const STANDARD: Self = Self {
		icon: NAV_TAB_HEIGHT,
		arrow: 24.0,
		gap: 3.0,
	};
	const TIGHT: Self = Self {
		icon: 24.0,
		arrow: 18.0,
		gap: 1.0,
	};

	fn icon_row_width(self) -> f32 {
		AGENDA_TASKS_WIDTH + self.icon + self.gap + self.arrow + 1.0
	}

	fn button_width(self, label: &str, show_label: bool, metrics: &Metrics) -> f32 {
		if show_label {
			NAV_ICON + NAV_CAPTION_GAP + tab_width(label, metrics)
		} else {
			self.icon
		}
	}
}

/// Drops Plan's label before moving tools into More. At the tightest widths
/// Plan opens its menu directly instead of using a split button.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NavFit {
	plan_label: bool,
	clock_in_more: bool,
	life_in_more: bool,
	folded: bool,
	calendar_size: CalendarNavSize,
}

fn nav_fit(metrics: &Metrics) -> NavFit {
	let side = tab_height(metrics);
	let gap = icon_gap(metrics);
	let right = 3.0 * side + 2.0 * gap;
	let chrome = TAB_GROUP_GAP + 2.0 * TAB_SIDE_MARGIN;
	let standard = CalendarNavSize::STANDARD;
	let room = metrics.size.width - (standard.icon_row_width() + chrome + right);
	let plan_width = PlanLayout::ALL
		.map(|view| standard.button_width(view.label(), true, metrics))
		.into_iter()
		.fold(side, f32::max)
		- side;
	let room_with_one_tool = metrics.size.width - (chrome + side);
	let calendar_size = if room_with_one_tool < standard.icon_row_width() {
		CalendarNavSize::TIGHT
	} else {
		standard
	};
	NavFit {
		plan_label: room >= plan_width,
		clock_in_more: room < 0.0,
		life_in_more: room < -(side + gap),
		folded: room_with_one_tool < calendar_size.icon_row_width(),
		calendar_size,
	}
}

/// Space to each side of a tab's label.
fn tab_pad(_metrics: &Metrics) -> f32 {
	4.0
}

/// Space between neighbouring tabs.
fn tab_gap(_metrics: &Metrics) -> f32 {
	3.0
}

/// Space between the icons at the right of the bar.
fn icon_gap(metrics: &Metrics) -> f32 {
	if metrics.size.width < 200.0 {
		1.0
	} else {
		tab_gap(metrics)
	}
}

/// The width a tab labelled `label` takes.
fn tab_width(label: &str, metrics: &Metrics) -> f32 {
	calendar::text_width_of(label, NAV_LABEL) + 2.0 * tab_pad(metrics)
}

/// The tabs of the task lists, shown beneath the bar. In a planning overview
/// they lead with the schedule that the lists plan for.
fn task_tabs(state: &State) -> Option<Vec<page_tabs::Tab>> {
	use page_tabs::Icon;

	let planning = state.range_view_active();
	if !planning && !state.screen.is_task_list() {
		return None;
	}
	let schedule = planning.then_some((
		"Schedule",
		Icon::Schedule,
		PlanTab::Schedule,
		Screen::Calendar,
	));
	let [unfinished, inbox, today, backlog] = TASKS_LABELS;
	let lists = [
		(
			unfinished,
			Icon::Unfinished,
			PlanTab::Overdue,
			Screen::Overdue,
		),
		(inbox, Icon::Inbox, PlanTab::Inbox, Screen::Inbox),
		(today, Icon::Today, PlanTab::Today, Screen::Today),
		(backlog, Icon::Backlog, PlanTab::Backlog, Screen::Backlog),
	];
	Some(
		schedule
			.into_iter()
			.chain(lists)
			.map(|(label, icon, target, screen)| page_tabs::Tab {
				label,
				icon,
				active: state.screen == screen,
				dot: false,
				message: Some(Message::Navigation(NavigationMessage::PlanTabSelected(
					target,
				))),
			})
			.collect(),
	)
}

/// The info symbol after the task tabs, explaining the list on show.
fn task_tabs_info(state: &State) -> page_tabs::Trailing<'static> {
	inbox::explanation(state.screen)
		.filter(|_| state.screen != Screen::Triaged)
		.map_or(page_tabs::Trailing::Nothing, page_tabs::Trailing::Info)
}

const TASKS_TITLE: &str = "Tasks";

/// The Agenda/Tasks switch and Plan on the left, with the tools on the right.
///
/// The task lists show their title and tabs beneath the main row.
pub(crate) fn tabs<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let fit = nav_fit(metrics);

	let left = row![
		agenda_tasks_switch(state, metrics),
		plan_button(state, metrics, fit)
	]
	.spacing(fit.calendar_size.gap)
	.align_y(Center);
	let mut tools = row![].spacing(icon_gap(metrics));
	if !fit.clock_in_more {
		tools = tools.push(icon_tab(
			nav_icon::Icon::Clock(timekeeping::sweep(state)),
			Item::Clock.label(),
			"nav-clock",
			state.motion.pressed(Nav::Clock),
			state.popup == Some(Popup::Clock),
			Message::Navigation(NavigationMessage::ClockToggled),
			tab_height(metrics),
		));
	}
	if !fit.life_in_more {
		tools = tools.push(icon_tab(
			nav_icon::Icon::Tree(state.motion.tree),
			"Life",
			"nav-life",
			state.motion.pressed(Nav::Life),
			state.screen == Screen::Life,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life)),
			tab_height(metrics),
		));
	}
	let settings = icon_tab(
		nav_icon::Icon::Settings,
		"Settings",
		"nav-settings",
		state.motion.pressed(Nav::Settings),
		state.screen == Screen::Settings,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Settings)),
		tab_height(metrics),
	);

	let bar = container(
		row![container(left).width(Fill), tools.push(settings),]
			.spacing(TAB_GROUP_GAP)
			.align_y(Center),
	)
	.padding(Padding {
		left: TAB_SIDE_MARGIN,
		right: TAB_SIDE_MARGIN,
		top: TAB_TOP_MARGIN,
		bottom: 0.0,
	})
	.width(Fill);

	// The navigation is one card pinned to the top of the window, with a
	// dark rule directly beneath it. The planning submenus sit below that
	// rule, on the page rather than in the bar.
	let card = container(bar)
		.padding(Padding {
			bottom: TAB_TOP_MARGIN,
			..Padding::ZERO
		})
		.width(Fill)
		.style(|theme: &iced::Theme| container::Style {
			border: iced::Border::default(),
			shadow: controls::elevated(theme, look::BAR),
			..controls::card_surface(theme)
		});
	let navigation = column![
		card,
		container(iced::widget::rule::horizontal(1).style(footer_divider))
			.id("nav-divider")
			.width(Fill)
	]
	.width(Fill);
	let Some(tabs) = task_tabs(state) else {
		return navigation.into();
	};

	navigation
		.push(
			container(page_tabs::view(
				TASKS_TITLE,
				tabs,
				task_tabs_info(state),
				metrics,
			))
			.id("plan-tabs")
			.width(Fill)
			.padding(Padding {
				left: metrics.padding,
				right: metrics.padding,
				top: TAB_TOP_MARGIN,
				bottom: 0.0,
			}),
		)
		.into()
}

/// Whether Plan is lit: its menu is open, or a planning view is on show.
fn plan_active(state: &State) -> bool {
	state.popup == Some(Popup::ViewMenu)
		|| state.range_view_active()
		|| (state.day_plan_active() && state.screen.is_task_list())
}

/// The picture and the name of the switch between the task lists and the
/// timeline, which is at the top left and usually in the footer: the one it
/// was last on, `size` tall, with the other in its corner.
fn agenda_tasks_face<'a>(
	state: &'a State,
	size: f32,
	padding: Padding,
) -> (Element<'a, Message>, &'static str) {
	let active = state.current_agenda_or_tasks().is_some();
	let pressed = state.motion.pressed(Nav::AgendaTasks);
	let tasks = state.remembered_agenda_or_tasks().is_task_list();
	let (main, alternate) = if tasks {
		(nav_icon::Icon::Tasks, nav_icon::Icon::Calendar)
	} else {
		(nav_icon::Icon::Calendar, nav_icon::Icon::Tasks)
	};
	let label = match (active, tasks) {
		(true, true) => "Switch to Agenda",
		(true, false) => "Switch to Tasks",
		(false, true) => "Return to Tasks",
		(false, false) => "Return to Agenda",
	};
	let main = container(nav_icon::pressed_view(main, size, false, pressed))
		.width(Fill)
		.height(Fill)
		.padding(padding);
	let badge = container(nav_icon::pressed_view(alternate, 12.0, false, pressed))
		.padding(1)
		.style(|theme| container::Style {
			background: Some(controls::card_color(theme).color.into()),
			border: iced::Border {
				color: controls::nav_edge_color(theme),
				width: 1.0,
				radius: controls::RADIUS_SMALL.into(),
			},
			..Default::default()
		});
	let badge = container(badge)
		.width(Fill)
		.height(Fill)
		.align_x(Alignment::End)
		.align_y(Alignment::End)
		.padding(1);
	(iced::widget::stack![main, badge].into(), label)
}

fn agenda_tasks_switch<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let padding = Padding {
		top: 2.0,
		left: 4.0,
		..Padding::ZERO
	};
	let (face, label) = agenda_tasks_face(state, NAV_ICON, padding);
	let switch = button(face)
		.width(AGENDA_TASKS_WIDTH)
		.height(tab_height(metrics))
		.padding(0)
		.on_press(Message::Navigation(NavigationMessage::AgendaTasksPressed))
		.style(controls::nav_box(state.current_agenda_or_tasks().is_some()));
	nav_target(switch, label, "nav-agenda-tasks", true)
}

/// The same switch as a wide button of the footer.
fn footer_switch<'a>(state: &'a State, room: WideRoom) -> Element<'a, Message> {
	let active = state.current_agenda_or_tasks().is_some();
	let padding = Padding {
		top: 1.0,
		left: 1.0,
		..Padding::ZERO
	};
	let (face, label) = agenda_tasks_face(state, FOOTER_ICON - 1.0, padding);
	let face = container(face).width(AGENDA_TASKS_WIDTH - 4.0).height(Fill);
	let switch = button(container(face).center_x(Fill).height(Fill))
		.width(Fill)
		.height(Fill)
		.padding(0)
		.on_press(Message::Navigation(NavigationMessage::AgendaTasksPressed))
		.style(move |theme: &iced::Theme, status| {
			let mut style = controls::footer_neutral(theme, status);
			if active && status == button::Status::Active {
				let weak = theme.extended_palette().primary.weak;
				style.background = Some(weak.color.into());
				style.text_color = weak.text;
			}
			room.style(theme, style)
		});
	container(
		tooltip(switch, text(label).size(12), tooltip::Position::Top).style(controls::surface),
	)
	.id("panel-agenda-tasks")
	.width(Fill)
	.height(Fill)
	.into()
}

/// The Plan control retains the last planning period.
fn plan_button<'a>(state: &'a State, metrics: &Metrics, fit: NavFit) -> Element<'a, Message> {
	let size = fit.calendar_size;
	let show_plan = fit.plan_label;
	let active = plan_active(state);
	let icon = nav_icon::Icon::Plan(planning_layout(state.plan_view));
	if fit.folded {
		return container(icon_tab(
			icon,
			SWITCH_INTERVAL_LABEL,
			"plan-menu-toggle",
			state.motion.pressed(Nav::Plan),
			active,
			Message::Navigation(NavigationMessage::ViewMenuToggled),
			tab_height(metrics),
		))
		.id("plan-switch")
		.into();
	}
	let label = plan_view_label(state);
	let period = button(nav_caption(
		icon,
		state.motion.pressed(Nav::Plan),
		label,
		show_plan,
		active,
	))
	.width(size.button_width(label, show_plan, metrics))
	.height(tab_height(metrics))
	.padding(Padding::from([
		0.0,
		if show_plan { tab_pad(metrics) } else { 0.0 },
	]))
	.on_press(plan_view_message(state.plan_view))
	.style(view_half_style(active));
	container(
		row![
			nav_target(period, label, "nav-plan", !show_plan),
			iced::widget::rule::vertical(1).style(|theme| iced::widget::rule::Style {
				color: controls::nav_edge_color(theme),
				..iced::widget::rule::default(theme)
			}),
			nav_target(
				button(text("▾").size(NAV_LABEL).center())
					.width(size.arrow)
					.height(tab_height(metrics))
					.padding(0)
					.on_press(Message::Navigation(NavigationMessage::ViewMenuToggled))
					.style(view_half_style(active)),
				SWITCH_INTERVAL_LABEL,
				"plan-menu-toggle",
				state.popup != Some(Popup::ViewMenu),
			),
		]
		.height(tab_height(metrics))
		.align_y(Center),
	)
	.id("plan-switch")
	.style(view_button_style(active))
	.into()
}

fn nav_caption<'a>(
	icon: nav_icon::Icon,
	pressed: Option<std::time::Instant>,
	label: &'static str,
	show_label: bool,
	active: bool,
) -> Element<'a, Message> {
	let mut content = row![nav_icon::pressed_view(icon, NAV_ICON, active, pressed)].align_y(Center);
	if show_label {
		content = content
			.spacing(NAV_CAPTION_GAP)
			.push(text(label).size(NAV_LABEL).wrapping(text::Wrapping::None));
	}
	container(content).center_x(Fill).center_y(Fill).into()
}

/// The height of the navigation bar alone, down to and including the rule
/// beneath it.
fn nav_bar_height(metrics: &Metrics) -> f32 {
	TAB_TOP_MARGIN + tab_height(metrics) + TAB_TOP_MARGIN + 1.0
}

/// The height `tabs` takes, including the task lists' title and tabs when
/// they are shown.
fn tabs_height(state: &State, metrics: &Metrics) -> f32 {
	let tasks = task_tabs(state).map_or(0.0, |tabs| {
		TAB_TOP_MARGIN + page_tabs::height(TASKS_TITLE, &tabs, &task_tabs_info(state), metrics)
	});
	nav_bar_height(metrics) + tasks
}

fn tab_height(_metrics: &Metrics) -> f32 {
	NAV_TAB_HEIGHT
}

/// An icon destination with the same hit area and active style as the tabs.
fn icon_tab<'a>(
	icon: nav_icon::Icon,
	label: &'static str,
	id: &'static str,
	pressed: Option<std::time::Instant>,
	active: bool,
	message: Message,
	width: f32,
) -> Element<'a, Message> {
	let button = button(nav_caption(icon, pressed, label, false, active))
		.width(width)
		.height(NAV_TAB_HEIGHT)
		.padding(0)
		.on_press(message)
		.style(controls::nav_box(active));
	nav_target(button, label, id, true)
}

fn nav_target<'a>(
	button: button::Button<'a, Message>,
	label: &'static str,
	id: &'static str,
	show_tooltip: bool,
) -> Element<'a, Message> {
	let content: Element<'a, Message> = if show_tooltip {
		tooltip(button, text(label).size(12), tooltip::Position::Bottom)
			.style(controls::surface)
			.into()
	} else {
		button.into()
	};
	container(content).id(id).into()
}

/// The shared background, border and shadow behind both halves of the switcher.
fn view_button_style(active: bool) -> impl Fn(&iced::Theme) -> container::Style {
	move |theme: &iced::Theme| {
		let palette = theme.extended_palette();
		let base = if active {
			palette.primary.weak
		} else {
			palette.background.weakest
		};

		container::Style {
			background: Some(base.color.into()),
			text_color: Some(base.text),
			border: iced::Border {
				color: controls::nav_edge_color(theme),
				width: 1.0,
				radius: controls::RADIUS_CONTROL.into(),
			},
			shadow: controls::elevated(
				theme,
				if active {
					look::NAV_ACTIVE
				} else {
					look::BUTTON
				},
			),
			..Default::default()
		}
	}
}

/// A transparent button half that tints when hovered or pressed, so each side
/// of the switcher responds on its own without breaking the shared shape.
fn view_half_style(active: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
	move |theme: &iced::Theme, status: button::Status| {
		let palette = theme.extended_palette();
		let base = if active {
			palette.primary.weak
		} else {
			palette.background.weakest
		};
		let background = match status {
			button::Status::Hovered if active => Some(iced::Color::WHITE.scale_alpha(0.08).into()),
			button::Status::Hovered => Some(iced::Color::BLACK.scale_alpha(0.05).into()),
			button::Status::Pressed => Some(iced::Color::BLACK.scale_alpha(0.10).into()),
			_ => None,
		};

		button::Style {
			background,
			text_color: base.text,
			..Default::default()
		}
	}
}

/// Both halves use the same action for the remembered planning period.
pub(crate) fn plan_view_message(view: CalendarView) -> Message {
	match view {
		CalendarView::Day => Message::Navigation(NavigationMessage::PlanDaySelected),
		CalendarView::Week => Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
		CalendarView::TwoWeek => Message::Calendar(CalendarMessage::CalendarTwoWeekViewSelected),
		CalendarView::Month => Message::Calendar(CalendarMessage::CalendarMonthViewSelected),
		CalendarView::Schedule => Message::Calendar(CalendarMessage::CalendarScheduleViewSelected),
	}
}

/// The Plan menu selects a planning range without toggling it off.
fn view_menu<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ViewMenuToggled));

	let mut panel = column![].spacing(2.0).width(Fill);
	for view in PLANNING_VIEWS {
		let selected = state.plan_view == view;
		let layout = planning_layout(view);
		panel = panel.push(
			button(
				row![
					nav_icon::view(nav_icon::Icon::Plan(layout), NAV_ICON, selected),
					text(layout.label())
						.size(metrics.label())
						.wrapping(text::Wrapping::None),
				]
				.spacing(PLAN_MENU_GAP)
				.align_y(Center),
			)
			.width(Fill)
			.padding(button::DEFAULT_PADDING.horizontal(tab_pad(metrics)))
			.on_press(plan_view_message(view))
			.style(controls::top_nav(selected)),
		);
	}

	let fit = nav_fit(metrics);
	let left = TAB_SIDE_MARGIN + AGENDA_TASKS_WIDTH + fit.calendar_size.gap;
	let width = plan_menu_width(metrics).min((metrics.size.width - left).max(1.0));
	let card = container(panel)
		.id("plan-menu")
		.width(Length::Fixed(width))
		.padding(POPUP_PAD)
		.style(crate::ui::controls::surface);

	let top = TAB_TOP_MARGIN + tab_height(metrics);
	let layers: Vec<Element<'a, Message>> = vec![dismiss.into(), below_nav(top, left, card.into())];
	iced::widget::stack(layers).into()
}

/// Width of the Plan menu, including the pictures and padding.
fn plan_menu_width(metrics: &Metrics) -> f32 {
	let longest = PlanLayout::ALL
		.into_iter()
		.map(|view| calendar::text_width_of(view.label(), metrics.label()))
		.fold(0.0_f32, f32::max);
	longest + NAV_ICON + PLAN_MENU_GAP + 2.0 * (POPUP_PAD + tab_pad(metrics))
}

/// Padding inside a navigation popup card.
const POPUP_PAD: f32 = 6.0;

/// Places a popup card `left` pixels from the window edge, `top` pixels down.
fn below_nav<'a>(top: f32, left: f32, card: Element<'a, Message>) -> Element<'a, Message> {
	column![
		Space::new().height(top),
		container(row![iced::widget::opaque(card), Space::new().width(Fill)])
			.padding(Padding {
				left,
				..Default::default()
			})
			.width(Fill),
	]
	.width(Fill)
	.align_x(Alignment::Start)
	.into()
}

/// The footer's pictures: the logs and the multimedia picture painted in
/// layers of color, and the hand filled in, the way an emoji's is.
#[derive(Clone, Copy)]
enum FooterIcon {
	Logs,
	Multimedia,
	Manual,
}

/// The hand of the New button.
struct Hand;

impl iced::widget::canvas::Program<Message> for Hand {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &iced::Theme,
		bounds: iced::Rectangle,
		_cursor: iced::mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		paint_hand(&mut frame, scale, theme.extended_palette().is_dark);
		vec![frame.into_geometry()]
	}
}

/// Draws the hand with its square's top left corner at the frame's origin.
fn paint_hand(frame: &mut iced::widget::canvas::Frame, scale: f32, dark: bool) {
	use iced::widget::canvas::{self, LineCap, LineJoin, Path, Stroke};
	let palm = Path::new(|builder| {
		for (index, (x, y)) in footer::outline(footer::MANUAL_PALM).into_iter().enumerate() {
			let point = iced::Point::new(x * scale, y * scale);
			if index == 0 {
				builder.move_to(point);
			} else {
				builder.line_to(point);
			}
		}
		builder.close();
	});
	frame.fill(&palm, footer::MANUAL_FILL);
	let ink = Stroke {
		style: canvas::Style::Solid(footer::manual_color(dark)),
		width: 2.0 * scale,
		line_cap: LineCap::Round,
		line_join: LineJoin::Round,
		..Default::default()
	};
	for shape in footer::MANUAL {
		frame.stroke(&more_menu::path(*shape, scale), ink);
	}
}

/// Draws a picture's layers back to front, each moved as `part` says.
fn paint_layers(
	frame: &mut iced::widget::canvas::Frame,
	scale: f32,
	layers: Vec<footer::Layer>,
	part: impl Fn(usize) -> zenosyne_core::motion::icon::Part,
) {
	use iced::widget::canvas::{self, LineCap, LineJoin, Stroke};
	for (index, layer) in layers.into_iter().enumerate() {
		let path = more_menu::path(layer.shape, scale);
		motion::posed(frame, scale, part(index), |frame| match layer.paint {
			footer::Paint::Fill(color) => frame.fill(&path, color),
			footer::Paint::Stroke { color, width } => frame.stroke(
				&path,
				Stroke {
					style: canvas::Style::Solid(color),
					width: width * scale,
					line_cap: LineCap::Round,
					line_join: LineJoin::Round,
					..Default::default()
				},
			),
		});
	}
}

/// A picture painted in layers of color, back to front, in the theme's
/// light or dark colors.
#[derive(Clone, Copy)]
pub(super) struct Layered(pub footer::Picture);

impl iced::widget::canvas::Program<Message> for Layered {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &iced::Theme,
		bounds: iced::Rectangle,
		_cursor: iced::mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let layers = (self.0)(theme.extended_palette().is_dark);
		paint_layers(&mut frame, scale, layers, |_| {
			zenosyne_core::motion::icon::Part::REST
		});
		vec![frame.into_geometry()]
	}
}

/// A layered picture drawn `size` pixels square.
pub(super) fn layered_icon<'a>(picture: footer::Picture, size: f32) -> Element<'a, Message> {
	iced::widget::canvas(Layered(picture))
		.width(size)
		.height(size)
		.into()
}

fn footer_icon<'a>(icon: FooterIcon, size: f32) -> Element<'a, Message> {
	match icon {
		FooterIcon::Logs => layered_icon(footer::logs, size),
		FooterIcon::Multimedia => layered_icon(footer::multimedia, size),
		FooterIcon::Manual => iced::widget::canvas(Hand).width(size).height(size).into(),
	}
}

fn footer_divider(theme: &iced::Theme) -> iced::widget::rule::Style {
	iced::widget::rule::Style {
		color: theme.extended_palette().background.strong.color,
		radius: 0.0.into(),
		fill_mode: iced::widget::rule::FillMode::Full,
		snap: true,
	}
}

/// How much room a wide button of the footer has for what it says.
#[derive(Clone, Copy)]
struct WideRoom {
	width: f32,
	/// A picture and "Logs" need this much. In less, the labels go and only the
	/// pictures are left.
	labels: bool,
	gap: f32,
	pad: f32,
	/// Its [boxes](hold_menu) are open.
	held: bool,
}

impl WideRoom {
	fn new(width: f32) -> Self {
		let compact = width < 90.0;
		Self {
			width,
			labels: width >= 62.0,
			gap: if compact { 4.0 } else { 6.0 },
			pad: if compact { 4.0 } else { 6.0 },
			held: false,
		}
	}

	/// How the button looks. While its boxes stand on it, it is as plain as they
	/// are.
	fn style(self, theme: &iced::Theme, style: button::Style) -> button::Style {
		if self.held {
			controls::footer_neutral(theme, button::Status::Active)
		} else {
			style
		}
	}

	/// Whether a picture and `name` fit beside each other.
	fn fits(self, name: &str) -> bool {
		let letters = name.chars().count() as f32 * NAV_LABEL * 0.62;
		self.labels && FOOTER_ICON + self.gap + letters + 2.0 * self.pad <= self.width
	}
}

/// One of the footer's wide buttons, which does what Settings chose for it.
fn wide_button<'a>(
	state: &'a State,
	nav_metrics: &Metrics,
	slot: Slot,
	width: f32,
) -> Element<'a, Message> {
	let room = WideRoom {
		held: state.popup == Some(Popup::HoldMenu(slot)),
		..WideRoom::new(width)
	};
	match state.config.mobile.wide(slot) {
		Wide::Logs => activity_button(state, room),
		Wide::Toggle => footer_switch(state, room),
		Wide::More => more_button(state, nav_metrics, room),
		Wide::Add => add_button(room),
		Wide::Circle(choice) => choice_button(state, slot, choice, room),
	}
}

fn more_active(state: &State, metrics: &Metrics) -> bool {
	let fit = nav_fit(metrics);
	state.popup == Some(Popup::MoreMenu)
		|| (fit.clock_in_more && state.popup == Some(Popup::Clock))
		|| (fit.life_in_more && state.screen == Screen::Life)
		|| matches!(
			state.screen,
			Screen::Travel
				| Screen::Measurements
				| Screen::BrainDump
				| Screen::Routines
				| Screen::About
		)
}

/// Opens the More drawer of the remaining places in the app.
fn more_button<'a>(state: &'a State, metrics: &Metrics, room: WideRoom) -> Element<'a, Message> {
	let active = more_active(state, metrics);
	let open = state.popup == Some(Popup::MoreMenu);
	let label = room
		.labels
		.then(|| text("More").size(NAV_LABEL).wrapping(text::Wrapping::None));
	let icon = nav_icon::pressed_view(
		nav_icon::Icon::Masonry,
		FOOTER_ICON,
		active,
		state.motion.pressed(Nav::More),
	);
	let content = row![icon]
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			let status = footer_status(status, open);
			let mut style = controls::footer_neutral(theme, status);
			if active && !open && status == button::Status::Active {
				let weak = theme.extended_palette().primary.weak;
				style.background = Some(weak.color.into());
				style.text_color = weak.text;
			}
			room.style(theme, style)
		})
		.on_press(Message::Navigation(NavigationMessage::MoreMenuToggled));
	wide_tip(button, "More".to_owned()).id("nav-more").into()
}

/// Opens the add form.
fn add_button<'a>(room: WideRoom) -> Element<'a, Message> {
	let label = room.labels.then(|| {
		text(footer::ADD_LABEL)
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
	});
	let content = row![footer_icon(FooterIcon::Manual, FOOTER_ICON)]
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			room.style(theme, controls::footer_neutral(theme, status))
		})
		.on_press(Message::Inbox(crate::inbox::Action::NewTask));
	wide_tip(button, footer::ADD_LABEL.to_owned())
		.id("panel-add-task")
		.into()
}

/// A page that has nothing on it yet but its title.
fn unfinished<'a>(page: Page, metrics: &Metrics) -> Element<'a, Message> {
	// It has no days yet, so what it shows is always today's.
	let today = crate::clock::now().date_naive();
	column![
		quick_menu::title(page, page.day_title(today, today), metrics),
		container(text("placeholder")).center(Fill),
	]
	.padding(metrics.padding)
	.into()
}

/// Does what a circle of the quick menus could. A page that is only on the phone
/// is dimmed.
fn choice_button<'a>(
	state: &State,
	slot: Slot,
	choice: Choice,
	room: WideRoom,
) -> Element<'a, Message> {
	let pressed = match choice {
		Choice::Open(page) => state.motion.pressed(Nav::of(page)),
		Choice::Add(_) => None,
	};
	let face = quick_menu::Face::of(choice, &state.config.calendar).pressed(pressed);
	let picture = iced::widget::canvas(face)
		.width(FOOTER_ICON)
		.height(FOOTER_ICON);
	let label = room.fits(choice.name()).then(|| {
		text(choice.name())
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
	});
	let content = row![picture]
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let current = quick_menu::is_current(state, choice);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			let mut style = controls::footer_neutral(theme, status);
			if current && status == button::Status::Active {
				let weak = theme.extended_palette().primary.weak;
				style.background = Some(weak.color.into());
				style.text_color = weak.text;
			}
			room.style(theme, style)
		})
		.on_press_maybe(quick_menu::message(choice).map(Message::Navigation));
	wide_tip(button, quick_menu::caption(choice))
		.id(format!("panel-wide-{}", slot.slug()))
		.into()
}

fn wide_face<'a>(
	content: impl Into<Element<'a, Message>>,
	room: WideRoom,
) -> button::Button<'a, Message> {
	button(
		container(content)
			.clip(true)
			.width(Fill)
			.height(Fill)
			.center_x(Fill)
			.center_y(Fill),
	)
	.width(Fill)
	.height(Fill)
	.padding(Padding::from([0.0, room.pad]))
}

fn wide_tip<'a>(
	button: button::Button<'a, Message>,
	tip: String,
) -> iced::widget::Container<'a, Message> {
	container(tooltip(button, text(tip).size(12), tooltip::Position::Top).style(controls::surface))
		.width(Fill)
		.height(Fill)
}

/// The bottom action bar, laid out as the phone's is, in thirds: three wide
/// buttons, usually background activity / Logs, the switch between the task lists
/// and the timeline, and More. A [quick menu](quick_menu)'s
/// button stands where each two meet. Its words are the size of the navigation's,
/// and its pictures nearly fill the bar's height.
fn panel_footer<'a>(
	state: &'a State,
	nav_metrics: &Metrics,
	width: Length,
	available_width: f32,
) -> Element<'a, Message> {
	let space = quick_menu::space(available_width);
	// What is left of an outer third beside half a button, and of the middle one
	// between two halves.
	let third = available_width / 3.0 - space / 2.0;
	let [left, middle, right] = Slot::ALL.map(|slot| {
		let room = match slot {
			Slot::Middle => third - space / 2.0,
			Slot::Left | Slot::Right => third,
		};
		wide_button(state, nav_metrics, slot, room)
	});
	// Where a quick menu's button stands.
	let standing = || {
		container(Space::new())
			.width(space)
			.height(Fill)
			.style(|theme: &iced::Theme| container::Style {
				background: Some(controls::card_color(theme).color.into()),
				..Default::default()
			})
	};
	let buttons = row![
		container(left).width(third).height(Fill),
		standing(),
		middle,
		standing(),
		container(right).width(third).height(Fill),
	]
	.spacing(0)
	.width(Fill)
	.height(Fill)
	.align_y(Alignment::Center);

	let footer = container(
		column![
			iced::widget::rule::horizontal(1).style(footer_divider),
			buttons,
		]
		.spacing(0)
		.width(Fill)
		.height(Fill),
	)
	.id("panel-footer")
	.width(width)
	.height(PANEL_ACTION_HEIGHT)
	.style(|theme: &iced::Theme| container::Style {
		shadow: controls::elevated(theme, look::BAR.upward()),
		..Default::default()
	});
	// A stack draws what is not at its bottom over everything before it. The
	// page scrolls in a layer of its own, which would cover the shadow.
	iced::widget::stack![
		Space::new().width(width).height(PANEL_ACTION_HEIGHT),
		footer
	]
	.into()
}

/// A footer button whose popup is open stays drawn pressed, so it is plain
/// which button the card above belongs to.
fn footer_status(status: crate::ui::button::Status, open: bool) -> crate::ui::button::Status {
	use crate::ui::button::Status;
	if open && status != Status::Disabled {
		Status::Pressed
	} else {
		status
	}
}

/// Usually the foot of the panel's left side: what is happening in the
/// background, or "Logs" when nothing is. It opens the log either way, as its tooltip
/// says. A failure left unread tints the button until that press.
/// Without room for both, a label that says more than "Logs" stands alone.
fn activity_button<'a>(state: &State, room: WideRoom) -> Element<'a, Message> {
	let unseen = state.activity.unseen_failure;
	let open = state.activity.open;
	// The longest thing it says, "Retrying...", with its picture.
	let roomy = room.width >= 97.0;
	let label = room.labels.then(|| {
		text(state.activity.label().to_owned())
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
	});
	let picture = roomy || !room.labels || state.activity.label() == footer::LOGS_LABEL;
	let content = row![]
		.push(picture.then(|| footer_icon(FooterIcon::Logs, FOOTER_ICON)))
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			let status = footer_status(status, open);
			let style = if unseen {
				controls::footer_alert(theme, status)
			} else {
				controls::footer_neutral(theme, status)
			};
			room.style(theme, style)
		})
		.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	wide_tip(button, footer::LOGS_TIP.to_owned())
		.id("activity-status")
		.into()
}

/// The space either side of a log entry's time, inside its copy button.
const LOG_TIME_PAD: f32 = 3.0;

/// The log of background work, in a card floating just above the foot of the
/// panel, inset from its edges, so its rounded corners and border never land
/// on the footer's rule or the window's edge.
fn activity_log<'a>(
	state: &'a State,
	metrics: &Metrics,
	footer_width: f32,
) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	let time_format = state.config.appearance.time_format;
	let time_size = metrics.label() - 1.0;
	let times: Vec<String> = state
		.activity
		.log()
		.map(|entry| crate::calendar::time_format::clock(entry.at, time_format))
		.collect();
	// The times are right-aligned in a column as wide as the widest, so
	// "4p" and "10:46p" end at the same place and every entry's text starts
	// at the same place.
	let time_width = times
		.iter()
		.collect::<std::collections::BTreeSet<_>>()
		.into_iter()
		.map(|time| calendar::text_width_of(time, time_size).ceil())
		.fold(0.0, f32::max);

	let mut entries = column![].spacing(6.0).width(Fill);
	let mut empty = true;
	for (entry, time) in state.activity.log().zip(times) {
		empty = false;
		let what = if entry.repeats > 1 {
			format!("{} (×{})", entry.text, entry.repeats)
		} else {
			entry.text.clone()
		};
		let what = text(what).size(metrics.label()).width(Fill);
		let what = if entry.failed {
			what.style(text::danger)
		} else {
			what
		};
		// The time fills in under the pointer and copies the entry, so an
		// error can be pasted into a report.
		let time = button(
			text(time)
				.size(time_size)
				.style(text::secondary)
				.wrapping(text::Wrapping::None)
				.align_x(iced::alignment::Horizontal::Right)
				.width(Fill),
		)
		.width(time_width + 2.0 * LOG_TIME_PAD)
		.padding([0.0, LOG_TIME_PAD])
		.style(crate::ui::controls::bare)
		.on_press(Message::Navigation(
			NavigationMessage::ActivityLogEntryCopied(entry.text.clone()),
		));
		entries = entries.push(row![time, what].spacing(5.0));
	}
	if empty {
		entries = entries.push(
			text("Nothing has happened yet.")
				.size(metrics.label())
				.style(text::secondary),
		);
	}

	let inset = 10.0;
	let panel = column![
		crate::ui::controls::inset_right(
			text("Logs").size(metrics.label() + 2.0).font(iced::Font {
				weight: iced::font::Weight::Bold,
				..iced::Font::DEFAULT
			}),
			inset
		),
		container(
			crate::ui::controls::scroll_pane(entries, Padding::ZERO.right(inset)).width(Fill)
		)
		.max_height((metrics.size.height * 0.6).max(120.0)),
	]
	.spacing(8.0)
	.width(Fill);

	let card = container(panel)
		.id("activity-log")
		.width(Fill)
		.padding(crate::ui::controls::edge_padding(inset))
		.style(crate::ui::controls::surface);

	let aligned = column![
		Space::new().height(Fill),
		container(iced::widget::opaque(card))
			.padding(Padding {
				bottom: PANEL_ACTION_HEIGHT + ACTIVITY_LOG_GAP,
				left: ACTIVITY_LOG_GAP,
				right: ACTIVITY_LOG_GAP,
				..Default::default()
			})
			.width(footer_width),
	]
	.width(Fill)
	.height(Fill);

	let layers: Vec<Element<'a, Message>> = vec![dismiss.into(), aligned.into()];
	iced::widget::stack(layers).into()
}

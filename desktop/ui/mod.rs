//! The interface.
//!
//! The root is wrapped in `responsive`, so the layout is chosen from the
//! space the window actually has rather than from a guess made at startup.
//! That is what lets the same code look deliberate at 180px and at 900px.

mod about;
pub mod alarms;
mod anchored_menu;
pub mod brain_dump;
pub mod calendar;
pub(crate) mod clock_dial;
mod clock_rail;
mod color_picker;
pub mod controls;
pub(crate) mod delegate;
mod description;
mod drop_preview;
pub(crate) mod error_dialog;
pub mod flash;
pub mod habits;
mod habits_charts;
pub mod inbox;
pub mod layout;
pub mod life;
pub mod links;
pub(crate) mod meetings;
mod more_menu;
mod nav_icon;
pub mod notepad;
pub mod notes;
pub mod people;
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
mod task_bulk;
mod task_drag;
pub(crate) mod task_drop;
mod task_input;
pub mod time_span;
pub mod timeblocking;
mod timeblocking_focus;
pub mod timekeeping;
pub mod travel;
mod weekly_task_list;

use iced::widget::{Space, button, column, container, mouse_area, responsive, row, text, tooltip};
use iced::{Alignment, Center, Element, Fill, Length, Padding, Size};

use crate::app::{
	CalendarMessage, CalendarView, NavigationMessage, Pane, PlanTab, ResizeEdge, SystemMessage,
};
use crate::app::{Message, Popup, Screen, State};
use zenosyne_core::footer;
use zenosyne_core::more_menu::Item;
use zenosyne_core::theme::plan_layout::{AGENDA_LABEL, PlanLayout, SWITCH_INTERVAL_LABEL};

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
			// A goal, project or habit picked from an area's page goes beside it.
			let habit = state.life_habit_open();
			let page = if habit || state.life_beside_open() {
				let width = state.pane_width(Pane::Life).min(size.width);
				let area = Metrics::of(Size::new(width, size.height));
				let mut rest = (size.width - width).max(1.0);
				// An event opened from the habit's page goes beside it, as on
				// the Habits tab.
				let detail = (habit && state.calendar_details_open()).then(|| {
					let detail = state.config.views.detail_width().min(rest);
					rest = (rest - detail).max(1.0);
					detail
				});
				let rest = Metrics::of(Size::new(rest, size.height));
				let beside = if habit {
					life::habit_panel(state, &rest)
				} else {
					life::beside_panel(state, &rest)
				};
				let mut panes = row![
					container(life::panel(state, &area)).width(width),
					iced::widget::rule::vertical(1),
					container(beside).width(Fill),
				];
				if let Some(detail) = detail {
					let metrics = Metrics::of(Size::new(detail, size.height));
					panes = panes
						.push(container(calendar::details_pane(state, &metrics)).width(detail));
				}
				panes.height(Fill).into()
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
	let framed = window_frame(state, content.into(), "editor-body", state.editor_window);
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
	if state.calendar.pending_move.is_some() {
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
			content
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
				Length::Fixed(footer_width),
				footer_width,
			));
		} else {
			base = base.push(panel_footer(state, Fill, size.width));
		}
		// Adding/removing a wrapper resets the state of all its descendants.
		// Keep one stack with the calendar first, and append active dialogs.
		let mut layers = vec![base.into()];
		let nav_folded = nav_fit(&nav_metrics).folded;
		match state.popup {
			// The menu hangs off the Plan button. On a narrow bar that button
			// lives in the Do/Plan popup, so the popup stays up underneath it.
			Some(Popup::ViewMenu) if nav_folded => {
				layers.push(do_plan_menu(state, &nav_metrics));
				layers.push(view_menu(state, &nav_metrics));
			}
			Some(Popup::ViewMenu) => layers.push(view_menu(state, &nav_metrics)),
			// The bar may have widened enough to show Agenda and Plan.
			Some(Popup::DoPlanMenu) if nav_folded => {
				layers.push(do_plan_menu(state, &nav_metrics));
			}
			Some(Popup::MoreMenu) => layers.push(more_menu::view(state, &nav_metrics)),
			Some(Popup::Clock) => layers.push(timekeeping::popup(state, &nav_metrics)),
			Some(Popup::NewMenu) => layers.push(inbox::new_menu(&nav_metrics, footer_width)),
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
	let content = content.into();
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
	if let Some(sidebar) = &state.sidebar {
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
	}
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
/// The footer's pictures, and the smallest the New list's may be.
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

/// Task lists available beneath each planning period.
pub const TASKS_LABELS: [&str; 4] = ["Unfinished", "Inbox", "Today", "Backlog"];

/// The destinations kept inside the More menu.
pub const MORE_LABELS: [&str; 8] = [
	"Notepad",
	"Habits",
	"Notes",
	"People",
	"Travel",
	"Brain dump",
	"Routines",
	"About",
];

/// A little breathing room between the menu and the top of the window.
const TAB_TOP_MARGIN: f32 = 4.0;
/// Inset from the left and right edges of the navigation card.
const TAB_SIDE_MARGIN: f32 = 6.0;
/// The gap between the top menu and the planning submenus.
const TASKS_ROW_GAP: f32 = 2.0;

/// The least space between the left and right groups of the bar.
const TAB_GROUP_GAP: f32 = 8.0;

const NAV_LABEL: f32 = 13.0;
const NAV_TAB_HEIGHT: f32 = 30.0;
const NAV_ICON: f32 = 22.0;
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
		3.0 * self.icon + 2.0 * self.gap + self.arrow + 1.0
	}

	fn button_width(self, label: &str, show_label: bool, metrics: &Metrics) -> f32 {
		if show_label {
			NAV_ICON + NAV_CAPTION_GAP + tab_width(label, metrics)
		} else {
			self.icon
		}
	}
}

/// Drops Agenda's label first, then Plan's. The remaining destinations move
/// into More in order, before resorting to a single calendar button.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NavFit {
	agenda_label: bool,
	plan_label: bool,
	clock_in_more: bool,
	life_in_more: bool,
	folded: bool,
	calendar_size: CalendarNavSize,
}

fn nav_fit(metrics: &Metrics) -> NavFit {
	let side = tab_height(metrics);
	let gap = icon_gap(metrics);
	let right = 4.0 * side + 3.0 * gap;
	let chrome = TAB_GROUP_GAP + 2.0 * TAB_SIDE_MARGIN;
	let standard = CalendarNavSize::STANDARD;
	let room = metrics.size.width - (standard.icon_row_width() + chrome + right);
	let plan_width = PlanLayout::ALL
		.map(|view| standard.button_width(view.label(), true, metrics))
		.into_iter()
		.fold(side, f32::max)
		- side;
	let agenda_width = standard.button_width(AGENDA_LABEL, true, metrics) - side;
	let room_with_two_tools = metrics.size.width - (chrome + 2.0 * side + gap);
	let calendar_size = if room_with_two_tools < standard.icon_row_width() {
		CalendarNavSize::TIGHT
	} else {
		standard
	};
	NavFit {
		agenda_label: room >= plan_width + agenda_width,
		plan_label: room >= plan_width,
		clock_in_more: room < 0.0,
		life_in_more: room < -(side + gap),
		folded: room_with_two_tools < calendar_size.icon_row_width(),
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

/// The planning submenus on show beneath the bar, if any.
fn plan_subtabs(state: &State) -> Vec<(&'static str, PlanTab, Screen)> {
	let planning = state.range_view_active();
	if !planning && !state.screen.is_task_list() {
		return Vec::new();
	}
	[
		("Schedule", PlanTab::Schedule, Screen::Calendar),
		("Unfinished", PlanTab::Overdue, Screen::Overdue),
		("Inbox", PlanTab::Inbox, Screen::Inbox),
		("Today", PlanTab::Today, Screen::Today),
		("Backlog", PlanTab::Backlog, Screen::Backlog),
	]
	.into_iter()
	.filter(|(_, target, _)| planning || *target != PlanTab::Schedule)
	.collect()
}

fn subtab_labels(state: &State) -> Vec<&'static str> {
	plan_subtabs(state)
		.into_iter()
		.map(|(label, _, _)| label)
		.collect()
}

/// How many submenus go on each row, so none runs past the window.
fn subtab_rows(labels: &[&str], metrics: &Metrics) -> Vec<usize> {
	let available = metrics.size.width - 2.0 * TAB_SIDE_MARGIN;
	let gap = tab_gap(metrics);
	let mut rows: Vec<usize> = Vec::new();
	let mut used = f32::INFINITY;
	for label in labels {
		let width = tab_width(label, metrics);
		match rows.last_mut() {
			Some(count) if used + gap + width <= available => {
				*count += 1;
				used += gap + width;
			}
			_ => {
				rows.push(1);
				used = width;
			}
		}
	}
	rows
}

/// Agenda, Plan and task lists on the left, with the tools on the right.
///
/// Planning destinations show their submenus beneath the main row.
pub(crate) fn tabs<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let fit = nav_fit(metrics);
	let gap = tab_gap(metrics);
	let more_active = state.popup == Some(Popup::MoreMenu)
		|| (fit.clock_in_more && state.popup == Some(Popup::Clock))
		|| (fit.life_in_more && state.screen == Screen::Life)
		|| matches!(
			state.screen,
			Screen::Notepad
				| Screen::Travel
				| Screen::Habits
				| Screen::Notes
				| Screen::People
				| Screen::BrainDump
				| Screen::Routines
				| Screen::About
		);

	let left: Element<'a, Message> = if fit.folded {
		let planning = state.range_view_active();
		let active = state.popup == Some(Popup::DoPlanMenu)
			|| (!planning && state.screen == Screen::Calendar)
			|| state.standalone_tasks
			|| plan_active(state);
		icon_tab(
			nav_icon::Icon::Calendar,
			"Calendars and tasks",
			"nav-do-plan",
			active,
			Message::Navigation(NavigationMessage::DoPlanMenuToggled),
			tab_height(metrics),
		)
	} else {
		do_and_plan(state, metrics, fit, false)
	};
	let more = icon_tab(
		nav_icon::Icon::Masonry,
		"More",
		"nav-more",
		more_active,
		Message::Navigation(NavigationMessage::MoreMenuToggled),
		tab_height(metrics),
	);
	let mut tools = row![more].spacing(icon_gap(metrics));
	if !fit.clock_in_more {
		tools = tools.push(icon_tab(
			nav_icon::Icon::Clock(timekeeping::sweep(state)),
			Item::Clock.label(),
			"nav-clock",
			state.popup == Some(Popup::Clock),
			Message::Navigation(NavigationMessage::ClockToggled),
			tab_height(metrics),
		));
	}
	if !fit.life_in_more {
		tools = tools.push(icon_tab(
			nav_icon::Icon::Tree,
			"Life",
			"nav-life",
			state.screen == Screen::Life,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life)),
			tab_height(metrics),
		));
	}
	let settings = icon_tab(
		nav_icon::Icon::Settings,
		"Settings",
		"nav-settings",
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
			..controls::card_surface(theme)
		});
	let navigation = column![
		card,
		container(iced::widget::rule::horizontal(1).style(footer_divider))
			.id("nav-divider")
			.width(Fill)
	]
	.width(Fill);
	let subtabs = plan_subtabs(state);
	if subtabs.is_empty() {
		return navigation.into();
	}

	let labels: Vec<&str> = subtabs.iter().map(|(label, _, _)| *label).collect();
	let mut rows = column![].spacing(TASKS_ROW_GAP);
	let mut items = subtabs.into_iter();
	for count in subtab_rows(&labels, metrics) {
		rows = rows.push(
			row(items.by_ref().take(count).map(|(label, target, screen)| {
				tab(
					label,
					state.screen == screen,
					Message::Navigation(NavigationMessage::PlanTabSelected(target)),
					metrics,
				)
			}))
			.spacing(gap),
		);
	}

	navigation
		.push(
			container(rows)
				.id("plan-tabs")
				.width(Fill)
				.padding(Padding {
					left: TAB_SIDE_MARGIN,
					right: TAB_SIDE_MARGIN,
					top: TAB_TOP_MARGIN,
					bottom: TAB_TOP_MARGIN,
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

/// Agenda, the split Plan button and the task shortcut. The fallback popup
/// stacks Agenda above the other two controls.
fn do_and_plan<'a>(
	state: &'a State,
	metrics: &Metrics,
	fit: NavFit,
	stacked: bool,
) -> Element<'a, Message> {
	let size = fit.calendar_size;
	let show_agenda = fit.agenda_label || stacked;
	let show_plan = fit.plan_label;
	let caption_padding = |show_label| if show_label { tab_pad(metrics) } else { 0.0 };
	let agenda_active = !state.range_view_active() && state.screen == Screen::Calendar;
	let agenda = button(nav_caption(
		nav_icon::Icon::Calendar,
		AGENDA_LABEL,
		show_agenda,
		agenda_active,
	))
	.width(size.button_width(AGENDA_LABEL, show_agenda, metrics))
	.height(tab_height(metrics))
	.padding(Padding::from([0.0, caption_padding(show_agenda)]))
	.on_press(Message::Navigation(NavigationMessage::ScreenSelected(
		Screen::Calendar,
	)))
	.style(controls::top_nav(agenda_active));
	let agenda = nav_target(agenda, AGENDA_LABEL, "nav-agenda", !show_agenda);

	let active = plan_active(state);
	let label = plan_view_label(state);
	let period = button(nav_caption(
		nav_icon::Icon::Plan(planning_layout(state.plan_view)),
		label,
		show_plan,
		active,
	))
	.width(size.button_width(label, show_plan, metrics))
	.height(tab_height(metrics))
	.padding(Padding::from([0.0, caption_padding(show_plan)]))
	.on_press(plan_view_message(state.plan_view))
	.style(view_half_style(active));
	let plan = container(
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
	.style(view_button_style(active));
	let tasks = icon_tab(
		nav_icon::Icon::Tasks,
		"Tasks",
		"nav-tasks",
		state.standalone_tasks,
		Message::Navigation(NavigationMessage::TaskListsSelected),
		size.icon,
	);
	let plan_and_tasks = row![plan, tasks].spacing(size.gap).align_y(Center);
	if stacked {
		column![agenda, plan_and_tasks]
			.spacing(tab_gap(metrics))
			.into()
	} else {
		row![agenda, plan_and_tasks]
			.spacing(size.gap)
			.align_y(Center)
			.into()
	}
}

fn nav_caption<'a>(
	icon: nav_icon::Icon,
	label: &'static str,
	show_label: bool,
	active: bool,
) -> Element<'a, Message> {
	let mut content = row![nav_icon::view(icon, NAV_ICON, active)].align_y(Center);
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

/// The height `tabs` takes, including planning submenus when shown.
fn tabs_height(state: &State, metrics: &Metrics) -> f32 {
	let rows = subtab_rows(&subtab_labels(state), metrics).len() as f32;
	let submenus = if rows > 0.0 {
		2.0 * TAB_TOP_MARGIN + rows * tab_height(metrics) + (rows - 1.0) * TASKS_ROW_GAP
	} else {
		0.0
	};
	nav_bar_height(metrics) + submenus
}

fn tab_height(_metrics: &Metrics) -> f32 {
	NAV_TAB_HEIGHT
}

/// An icon destination with the same hit area and active style as the tabs.
fn icon_tab<'a>(
	icon: nav_icon::Icon,
	label: &'static str,
	id: &'static str,
	active: bool,
	message: Message,
	width: f32,
) -> Element<'a, Message> {
	let button = button(nav_caption(icon, label, false, active))
		.width(width)
		.height(NAV_TAB_HEIGHT)
		.padding(0)
		.on_press(message)
		.style(controls::top_nav(active));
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

/// One tab, lit when it is the page on show.
fn tab<'a>(
	label: &'a str,
	active: bool,
	message: Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	button(
		text(label)
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
			.center(),
	)
	.height(tab_height(metrics))
	.padding(Padding::from([0.0, tab_pad(metrics)]))
	.on_press(message)
	.style(controls::top_nav(active))
	.into()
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
			shadow: controls::shadow(theme, 0.1, 1.0, 3.0),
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
fn plan_view_message(view: CalendarView) -> Message {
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
	let left = plan_button_x(metrics, fit);
	let width = plan_menu_width(metrics).min((metrics.size.width - left).max(1.0));
	let card = container(panel)
		.id("plan-menu")
		.width(Length::Fixed(width))
		.padding(POPUP_PAD)
		.style(crate::ui::controls::surface);

	let top = if fit.folded {
		// The split button sits on the second row of the calendar popup.
		do_plan_menu_top(state, metrics) + POPUP_PAD + 2.0 * tab_height(metrics) + tab_gap(metrics)
	} else {
		TAB_TOP_MARGIN + tab_height(metrics)
	};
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

fn do_plan_menu_top(state: &State, metrics: &Metrics) -> f32 {
	tabs_height(state, metrics) + metrics.spacing
}

/// Agenda and Plan, shown from the calendar icon at extremely small widths.
fn do_plan_menu<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::DoPlanMenuToggled));
	let card = container(do_and_plan(state, metrics, nav_fit(metrics), true))
		.id("do-plan-menu")
		.padding(POPUP_PAD)
		.style(crate::ui::controls::surface);
	let layers: Vec<Element<'a, Message>> = vec![
		dismiss.into(),
		below_nav(
			do_plan_menu_top(state, metrics),
			TAB_SIDE_MARGIN,
			card.into(),
		),
	];
	iced::widget::stack(layers).into()
}

/// Padding inside a navigation popup card.
const POPUP_PAD: f32 = 6.0;

/// The Plan button's left edge, beside or beneath Agenda.
fn plan_button_x(metrics: &Metrics, fit: NavFit) -> f32 {
	if fit.folded {
		TAB_SIDE_MARGIN + POPUP_PAD
	} else {
		TAB_SIDE_MARGIN
			+ fit
				.calendar_size
				.button_width(AGENDA_LABEL, fit.agenda_label, metrics)
			+ fit.calendar_size.gap
	}
}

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

/// The hand of the manual New button.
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
		use iced::widget::canvas::{self, Frame, LineCap, LineJoin, Path, Stroke};
		let mut frame = Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let dark = theme.extended_palette().is_dark;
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
		vec![frame.into_geometry()]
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
		use iced::widget::canvas::{self, Frame, LineCap, LineJoin, Stroke};
		let mut frame = Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		for layer in (self.0)(theme.extended_palette().is_dark) {
			let path = more_menu::path(layer.shape, scale);
			match layer.paint {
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
			}
		}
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

/// The bottom action bar: background activity / Logs on the left, beside
/// the two New buttons, a picture for multimedia entry and a hand for manual
/// entry. The picture opens a list of the ways to add, rising from the footer.
/// Its words are the size of the navigation's, and its pictures nearly fill
/// the bar's height.
fn panel_footer<'a>(state: &State, width: Length, available_width: f32) -> Element<'a, Message> {
	let compact = available_width < 320.0;
	// Each button gets a third of the bar. In the compact layout one needs
	// about 97px for its picture and its widest label ("Retrying..."), so on
	// a narrower bar the labels go and only the pictures are left.
	let labels = available_width >= 300.0;
	let font_size = NAV_LABEL;
	let icon_size = FOOTER_ICON;
	let gap = if compact { 4.0 } else { 6.0 };
	let pad = if compact { [0, 4] } else { [0, 6] };

	let new_menu_open = state.popup == Some(Popup::NewMenu);
	let entry_button = |id: &'static str, icon, tip: &'static str, message, open: bool| {
		let content = row![footer_icon(icon, icon_size)]
			.push(labels.then(|| {
				text(footer::NEW_LABEL)
					.size(font_size)
					.wrapping(text::Wrapping::None)
			}))
			.spacing(gap)
			.align_y(Alignment::Center);
		container(
			tooltip(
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
				.padding(pad)
				.style(move |theme: &iced::Theme, status| {
					crate::ui::controls::footer_neutral(theme, footer_status(status, open))
				})
				.on_press(message),
				text(tip).size(12),
				tooltip::Position::Top,
			)
			.style(crate::ui::controls::surface),
		)
		.id(id)
		.width(Fill)
		.height(Fill)
	};

	let buttons = row![
		activity_button(state, labels, font_size, icon_size, gap, pad),
		Space::new().width(1),
		entry_button(
			"panel-add-multimedia",
			FooterIcon::Multimedia,
			footer::MULTIMEDIA_TIP,
			Message::Navigation(NavigationMessage::NewMenuToggled),
			new_menu_open,
		),
		Space::new().width(1),
		entry_button(
			"panel-add-task",
			FooterIcon::Manual,
			footer::MANUAL_TIP,
			Message::Inbox(crate::inbox::Action::NewTask),
			false,
		),
	]
	.spacing(0)
	.width(Fill)
	.height(Fill)
	.align_y(Alignment::Center);
	// The dividers lie over the buttons, in a row of the same widths. Drawn
	// between them, one could vanish under the next button's fill when the
	// thirds fall between pixels.
	let segment = || Space::new().width(Fill).height(Fill);
	let divider = || iced::widget::rule::vertical(1).style(footer_divider);
	let dividers = row![segment(), divider(), segment(), divider(), segment()]
		.width(Fill)
		.height(Fill);

	container(
		column![
			iced::widget::rule::horizontal(1).style(footer_divider),
			iced::widget::stack![buttons, dividers],
		]
		.spacing(0)
		.width(Fill)
		.height(Fill),
	)
	.id("panel-footer")
	.width(width)
	.height(PANEL_ACTION_HEIGHT)
	.into()
}

/// A footer button whose popup is open stays drawn pressed, so it is plain
/// which button the card above belongs to.
fn footer_status(status: iced::widget::button::Status, open: bool) -> iced::widget::button::Status {
	use iced::widget::button::Status;
	if open && status != Status::Disabled {
		Status::Pressed
	} else {
		status
	}
}

/// The foot of the panel's left side: what is happening in the background,
/// or "Logs" when nothing is. It opens the log either way, as its tooltip
/// says. A failure left unread tints the button until that press.
fn activity_button<'a>(
	state: &State,
	labels: bool,
	font_size: f32,
	icon_size: f32,
	gap: f32,
	pad: [u16; 2],
) -> Element<'a, Message> {
	let unseen = state.activity.unseen_failure;
	let open = state.activity.open;
	let label = labels.then(|| {
		text(state.activity.label().to_owned())
			.size(font_size)
			.wrapping(text::Wrapping::None)
	});
	let content = row![footer_icon(FooterIcon::Logs, icon_size)]
		.push(label)
		.spacing(gap)
		.align_y(Alignment::Center);
	let button = button(
		container(content)
			.clip(true)
			.width(Fill)
			.height(Fill)
			.center_x(Fill)
			.center_y(Fill),
	)
	.width(Fill)
	.height(Fill)
	.padding(pad)
	.style(move |theme: &iced::Theme, status| {
		let status = footer_status(status, open);
		if unseen {
			crate::ui::controls::footer_alert(theme, status)
		} else {
			crate::ui::controls::footer_neutral(theme, status)
		}
	})
	.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	container(
		tooltip(
			button,
			text(footer::LOGS_TIP).size(12),
			tooltip::Position::Top,
		)
		.style(crate::ui::controls::surface),
	)
	.id("activity-status")
	.width(Fill)
	.height(Fill)
	.into()
}

/// The space either side of a log entry's time, inside its copy button.
const LOG_TIME_PAD: f32 = 3.0;

/// The log of background work, in a card floating just above the foot of the
/// panel, inset from its edges the way the New list is, so its rounded
/// corners and border never land on the footer's rule or the window's edge.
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

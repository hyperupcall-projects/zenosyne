//! Deliver an internal task drop across the panel's two Wayland surfaces.
//!
//! Wayland keeps pointer events on the surface where the button was pressed.
//! Run the destination's normal release handling through a widget operation,
//! so its scroll offsets, clipping, day mapping and block hit testing all apply.
use crate::app::{CalendarMessage, TaskMessage};
use crate::app::{Message, State};
use iced::advanced::{Layout, Shell, Widget, clipboard, widget};
use iced::{Element, Event, Point, Rectangle, Renderer, Theme, mouse};

const HOST: &str = "calendar-task-drop";

/// Convert coordinates from the sidebar's surface to the adjacent range view.
/// Both layer surfaces share the same output and vertical anchors.
pub(crate) fn range_position(
	state: &State,
	window: iced::window::Id,
	point: Point,
) -> Option<Point> {
	if !state.range_view_active() && !state.day_plan_active() {
		return None;
	}
	let editor = state.editor_window?;
	let point = if window == editor {
		point
	} else if state.main_window == Some(window) {
		let sidebar = state.sidebar.as_ref()?;
		Point::new(
			match sidebar.side {
				crate::panel::Side::Left => point.x - state.main_size.width,
				crate::panel::Side::Right => point.x + state.editor_window_size.width,
			},
			point.y - super::editor_window_top(state),
		)
	} else {
		return None;
	};
	Rectangle::with_size(state.editor_window_size)
		.contains(point)
		.then_some(point)
}

pub(super) fn host<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	Element::new(DropHost(content.into()))
}

pub(crate) fn release(task: String, position: Point) -> iced::Task<Message> {
	iced_runtime::task::widget(DropOperation {
		task,
		position,
		result: None,
		probe: false,
	})
}

/// Ask the plan view what a release at `position` would do, without doing it,
/// so the view can preview the drop. It goes through the same hit testing as
/// [`release`], so the preview and the real drop cannot disagree.
pub(crate) fn probe(task: String, position: Point) -> iced::Task<Message> {
	iced_runtime::task::widget(DropOperation {
		task,
		position,
		result: None,
		probe: true,
	})
}

/// Probe the drop under the pointer of the task in the air, or forget the
/// last one when the pointer is not over a plan view.
pub(crate) fn probe_drag(state: &mut State) -> iced::Task<Message> {
	let target = state.timeblocking.dragging.clone().and_then(|id| {
		let window = state.timeblocking.drag_window.or(state.main_window)?;
		let point = range_position(state, window, state.timeblocking.drag_pointer?)?;
		Some((id, point))
	});
	match target {
		Some((id, point)) => probe(id, point),
		None => {
			state.timeblocking.drop_hover = None;
			iced::Task::none()
		}
	}
}

/// The drop a release message makes, with the day of the column it came from.
pub(crate) fn hover_of(message: &Message) -> Option<crate::timeblocking::DropHover> {
	fn find(
		message: &Message,
		day: Option<chrono::NaiveDate>,
	) -> Option<crate::timeblocking::DropHover> {
		match message {
			Message::Calendar(CalendarMessage::WeekDayAction(day, message)) => {
				find(message, Some(*day))
			}
			Message::TimeBlocking(action) => Some(crate::timeblocking::DropHover {
				day,
				action: action.clone(),
			}),
			_ => None,
		}
	}
	find(message, None)
}

#[derive(Default)]
struct Request {
	position: Option<Point>,
	messages: Option<Vec<Message>>,
}

struct DropOperation {
	task: String,
	position: Point,
	result: Option<Message>,
	/// Only report what the drop would be, as a hover.
	probe: bool,
}

impl widget::Operation<Message> for DropOperation {
	fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation<Message>)) {
		operate(self);
	}

	fn custom(&mut self, id: Option<&widget::Id>, _: Rectangle, state: &mut dyn std::any::Any) {
		if id != Some(&widget::Id::new(HOST)) {
			return;
		}
		let Some(request) = state.downcast_mut::<Request>() else {
			return;
		};
		if let Some(messages) = request.messages.take() {
			self.result = messages.into_iter().find(is_drop);
		} else {
			request.position = Some(self.position);
		}
	}

	fn finish(&self) -> widget::operation::Outcome<Message> {
		if self.probe {
			return widget::operation::Outcome::Some(Message::Task(TaskMessage::TaskDragHovered(
				self.task.clone(),
				self.position,
				self.result.clone().map(Box::new),
			)));
		}
		widget::operation::Outcome::Some(Message::Task(TaskMessage::TaskDragDropped(
			self.task.clone(),
			self.result.clone().map(Box::new),
		)))
	}
}

fn is_drop(message: &Message) -> bool {
	match message {
		Message::Calendar(CalendarMessage::WeekDayAction(_, message)) => is_drop(message),
		Message::TimeBlocking(action) => matches!(
			action,
			crate::timeblocking::Action::DropDay
				| crate::timeblocking::Action::DropAt { .. }
				| crate::timeblocking::Action::DropWeekList { .. }
				| crate::timeblocking::Action::DropTime(_)
				| crate::timeblocking::Action::DropBlock(_)
				| crate::timeblocking::Action::DropTask(_)
		),
		_ => false,
	}
}

struct DropHost<'a>(Element<'a, Message>);

impl Widget<Message, Theme, Renderer> for DropHost<'_> {
	crate::ui::delegate::delegate!(Message, 0, child;
		children, diff, size, layout, update, draw, mouse_interaction, overlay);

	fn operate(
		&mut self,
		tree: &mut widget::Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn widget::Operation,
	) {
		let id = widget::Id::new(HOST);
		let mut request = Request::default();
		operation.custom(Some(&id), layout.bounds(), &mut request);
		if let Some(position) = request.position {
			let mut messages = Vec::new();
			self.0.as_widget_mut().update(
				&mut tree.children[0],
				&Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
				layout,
				mouse::Cursor::Available(position),
				renderer,
				&mut clipboard::Null,
				&mut Shell::new(&mut messages),
				&layout.bounds(),
			);
			request.messages = Some(messages);
			operation.custom(Some(&id), layout.bounds(), &mut request);
		} else {
			operation.traverse(&mut |operation| {
				self.0
					.as_widget_mut()
					.operate(&mut tree.children[0], layout, renderer, operation);
			});
		}
	}
}

#[cfg(test)]
mod tests;

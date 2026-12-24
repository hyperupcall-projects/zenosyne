//! Preserve the actual scroll widget state while opening time block panels.
zenosyne_core::init_test_storage!();

use iced::advanced::widget::{Id, Operation, operation::scrollable};
use iced::{Font, Pixels, Rectangle, Size, Vector};
use iced_test::core::renderer::Headless;
use iced_test::runtime::{UserInterface, user_interface};
use zenosyne::app::{EventEditMessage, EventMessage};
use zenosyne::{
	app::{self, Message, State},
	calendar,
	timeblocking::Action,
};

#[derive(Default)]
struct DayOffset(Option<f32>);

impl Operation for DayOffset {
	fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
		operate(self);
	}

	fn scrollable(
		&mut self,
		id: Option<&Id>,
		_bounds: Rectangle,
		_content_bounds: Rectangle,
		translation: Vector,
		_state: &mut dyn scrollable::Scrollable,
	) {
		if id == Some(&Id::new("cal-day")) {
			self.0 = Some(translation.y);
		}
	}
}

#[test]
fn time_block_edit_and_view_preserve_calendar_scroll() {
	let mut renderer = iced_test::futures::futures::executor::block_on(
		<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia")),
	)
	.expect("headless renderer");

	for width in [200.0, 800.0] {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		state.config.calendar.app_calendar =
			Some(state.calendar.event("standup").unwrap().calendar_id.clone());
		let mut ui = UserInterface::build(
			zenosyne::ui::view(&state),
			Size::new(width, 600.0),
			user_interface::Cache::default(),
			&mut renderer,
		);
		ui.operate(
			&renderer,
			&mut scrollable::scroll_to::<()>(
				Id::new("cal-day"),
				scrollable::AbsoluteOffset {
					x: Some(0.0),
					y: Some(600.0),
				},
			),
		);
		let mut offset = DayOffset::default();
		ui.operate(&renderer, &mut offset);
		let expected = offset.0.expect("calendar scroll widget");
		assert!(expected.abs() > 100.0, "test must start scrolled");
		let mut cache = ui.into_cache();

		for (message, panel_open) in [
			(
				Message::Event(EventMessage::EventOpened("standup".into())),
				true,
			),
			(
				Message::EventEdit(EventEditMessage::EventEditRequested("standup".into())),
				true,
			),
			(
				Message::EventEdit(EventEditMessage::EventEditCancelled),
				true,
			),
			(Message::Event(EventMessage::EventClosed), false),
			(Message::TimeBlocking(Action::Plan("standup".into())), true),
			(Message::TimeBlocking(Action::Close), false),
			(Message::TimeBlocking(Action::View("standup".into())), false),
			(Message::TimeBlocking(Action::CloseView), false),
			(Message::TimeBlocking(Action::Plan("standup".into())), true),
			(Message::TimeBlocking(Action::View("standup".into())), false),
			(Message::TimeBlocking(Action::CloseView), false),
			(
				Message::TaskEditor(zenosyne::task_editor::Action::EditEstimate(
					"standup".into(),
				)),
				false,
			),
			(
				Message::TaskEditor(zenosyne::task_editor::Action::CloseEstimate),
				false,
			),
		] {
			let step = format!("{message:?}");
			let _ = app::update(&mut state, message);
			let size = Size::new(width + if panel_open { 400.0 } else { 0.0 }, 600.0);
			let mut ui =
				UserInterface::build(zenosyne::ui::view(&state), size, cache, &mut renderer);
			let mut offset = DayOffset::default();
			ui.operate(&renderer, &mut offset);
			assert_eq!(
				offset.0,
				Some(expected),
				"scroll changed after {step} at {width}px"
			);
			cache = ui.into_cache();
		}
	}
}

/// The app with its interface, fed its own messages the way the runtime does.
struct Panel {
	state: State,
	renderer: iced::Renderer,
	cache: Option<user_interface::Cache>,
}

impl Panel {
	const SIZE: Size = Size::new(420.0, 600.0);

	fn new() -> Self {
		let renderer = iced_test::futures::futures::executor::block_on(
			<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia")),
		)
		.expect("headless renderer");
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let mut panel = Self {
			state,
			renderer,
			cache: Some(user_interface::Cache::default()),
		};
		panel.redraw();
		panel
	}

	fn with_ui<T>(
		&mut self,
		run: impl FnOnce(
			&mut UserInterface<'_, Message, iced::Theme, iced::Renderer>,
			&mut iced::Renderer,
		) -> T,
	) -> T {
		let mut ui = UserInterface::build(
			zenosyne::ui::view(&self.state),
			Self::SIZE,
			self.cache.take().unwrap(),
			&mut self.renderer,
		);
		let result = run(&mut ui, &mut self.renderer);
		self.cache = Some(ui.into_cache());
		result
	}

	/// Draws a frame, which is when a scroller reports where it is.
	fn redraw(&mut self) {
		let mut messages = Vec::new();
		self.with_ui(|ui, renderer| {
			let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(
				std::time::Instant::now(),
			));
			let _ = ui.update(
				&[redraw],
				iced::mouse::Cursor::Unavailable,
				renderer,
				&mut iced::advanced::clipboard::Null,
				&mut messages,
			);
		});
		for message in messages {
			if matches!(message, Message::Calendar(_)) {
				let _ = app::update(&mut self.state, message);
			}
		}
	}

	/// Handles a message, draws the new view, then runs the scrolling it asked for.
	fn send(&mut self, message: Message) {
		use iced_test::futures::futures::{FutureExt, StreamExt};
		use iced_test::runtime::{Action, task};
		let task = app::update(&mut self.state, message);
		self.redraw();
		if let Some(mut actions) = task::into_stream(task) {
			while let Some(Some(action)) = actions.next().now_or_never() {
				if let Action::Widget(mut operation) = action {
					self.with_ui(|ui, renderer| ui.operate(renderer, operation.as_mut()));
				}
			}
		}
		self.redraw();
	}

	fn scroll_to(&mut self, y: f32) {
		self.with_ui(|ui, renderer| {
			ui.operate(
				renderer,
				&mut scrollable::scroll_to::<()>(
					Id::new("cal-day"),
					scrollable::AbsoluteOffset {
						x: Some(0.0),
						y: Some(y),
					},
				),
			);
		});
		self.redraw();
	}

	fn offset(&mut self) -> Option<f32> {
		self.with_ui(|ui, renderer| {
			let mut offset = DayOffset::default();
			ui.operate(renderer, &mut offset);
			offset.0
		})
	}
}

#[test]
fn the_agenda_returns_to_where_it_was_scrolled() {
	use zenosyne::app::{CalendarMessage, NavigationMessage, Screen};
	let mut panel = Panel::new();
	panel.scroll_to(500.0);
	assert_eq!(panel.offset(), Some(500.0));

	// The Tasks button goes there and back.
	panel.send(Message::Navigation(NavigationMessage::AgendaTasksPressed));
	assert_eq!(panel.offset(), None, "Tasks replaces the timeline");
	panel.send(Message::Navigation(NavigationMessage::AgendaTasksPressed));
	assert_eq!(panel.offset(), Some(500.0));

	for screen in [Screen::Settings, Screen::Habits, Screen::Life] {
		panel.send(Message::Navigation(NavigationMessage::ScreenSelected(
			screen,
		)));
		assert_eq!(panel.offset(), None, "{screen:?} replaces the timeline");
		panel.send(Message::Navigation(NavigationMessage::ScreenSelected(
			Screen::Calendar,
		)));
		assert_eq!(panel.offset(), Some(500.0), "after {screen:?}");
	}

	// Zooming while another screen is open keeps the hour at the top.
	let hour = panel.state.calendar.hour_height;
	panel.send(Message::Navigation(NavigationMessage::ScreenSelected(
		Screen::Settings,
	)));
	panel.send(Message::Calendar(CalendarMessage::CalendarZoomed {
		factor: 1.5,
		anchor: None,
	}));
	let zoomed = panel.state.calendar.hour_height;
	assert!(zoomed > hour);
	panel.send(Message::Navigation(NavigationMessage::ScreenSelected(
		Screen::Calendar,
	)));
	let offset = panel.offset().unwrap();
	assert!((offset - 500.0 * zoomed / hour).abs() < 0.1, "{offset}");
}

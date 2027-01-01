use super::*;
use iced::futures::{StreamExt, executor::block_on};

fn outputs(task: Task<Message>) -> Vec<Message> {
	block_on(async {
		let Some(stream) = iced_runtime::task::into_stream(task) else {
			return Vec::new();
		};
		stream
			.filter_map(|action| async move {
				match action {
					Action::Output(message) => Some(message),
					_ => None,
				}
			})
			.collect()
			.await
	})
}

fn panel() -> Panel {
	let mut app = State::blank();
	app.sidebar = Some(app::Sidebar {
		width: 200.0,
		side: Side::Left,
	});
	let id = window::Id::unique();
	app.main_window = Some(id);
	Panel {
		app,
		id: Some(id),
		width: 216,
		probe: None,
		opening: BTreeMap::new(),
		commands: None,
		created: None,
		pressed_at: None,
		blurred: None,
		status: None,
		last_status: None,
		task_bounds: None,
		clock_bounds: None,
		output: None,
		moving: None,
		focused: None,
		placed_on: None,
		mirrors: Vec::new(),
		wanted: vec![None],
		in_use: None,
	}
}

/// A press of the dock's plus long enough ago not to be mistaken for the
/// click that is taking the keyboard now.
fn earlier() -> Instant {
	Instant::now() - CLICK_GRACE * 2
}

fn resident() -> Panel {
	let mut panel = panel();
	panel.app.task_creation_window = true;
	let (_tx, rx) = std::sync::mpsc::channel();
	panel.commands = Some(rx);
	panel
}

/// Presses the plus, then picks manual entry from its list.
fn open_form(panel: &mut Panel, at: Instant) -> Vec<Message> {
	let mut messages = outputs(plus_pressed(panel, at));
	assert_eq!(showing(&panel.app), Showing::Menu);
	messages.extend(outputs(update_app(
		panel,
		app::Message::Inbox(crate::inbox::Action::NewTask),
	)));
	assert_eq!(showing(&panel.app), Showing::Form);
	messages
}

fn hides(messages: &[Message], id: window::Id) -> bool {
	messages.iter().any(|m| matches!(m,
		Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SetInputRegion(_))) if *target == id))
}

fn keyboard_changes(messages: &[Message]) -> Vec<(window::Id, KeyboardInteractivity)> {
	messages
		.iter()
		.filter_map(|message| match message {
			Message::Layer(LayerShellCustomActionWithId(
				Some(id),
				LayerAction::KeyboardInteractivityChange(interactivity),
			)) => Some((*id, *interactivity)),
			_ => None,
		})
		.collect()
}

#[test]
fn the_panel_takes_the_keyboard_by_accepting_it_anew() {
	let mut panel = panel();
	let id = panel.id.unwrap();
	let asked = |id| {
		Message::App(app::Message::System(
			app::SystemMessage::PanelFocusRequested(id),
		))
	};

	// KWin activates a layer surface as it starts to accept the keyboard.
	let messages = outputs(update(&mut panel, asked(id)));
	assert_eq!(
		keyboard_changes(&messages),
		[
			(id, KeyboardInteractivity::None),
			(id, KeyboardInteractivity::OnDemand)
		]
	);

	// Not for a surface that has since closed, nor in the dock's popover.
	assert!(outputs(update(&mut panel, asked(window::Id::unique()))).is_empty());
	let mut popover = resident();
	let id = popover.id.unwrap();
	assert!(keyboard_changes(&outputs(update(&mut popover, asked(id)))).is_empty());
}

#[test]
fn the_panel_reports_whether_it_or_its_editor_has_the_keyboard() {
	use std::sync::atomic::Ordering;
	let mut panel = panel();
	let id = panel.id.unwrap();
	let editor = window::Id::unique();
	panel.app.editor_window = Some(editor);
	let focused = std::sync::Arc::clone(&panel.app.panel_focused);

	let _ = update(&mut panel, Message::Focused(id));
	assert!(focused.load(Ordering::Relaxed));
	// Moving to the editor beside it keeps the keyboard in Zenosyne.
	let _ = update(&mut panel, Message::Unfocused(id));
	assert!(!focused.load(Ordering::Relaxed));
	let _ = update(&mut panel, Message::Focused(editor));
	assert!(focused.load(Ordering::Relaxed));
	// A late word from the surface it left changes nothing.
	let _ = update(&mut panel, Message::Unfocused(id));
	assert!(focused.load(Ordering::Relaxed));
	let _ = update(&mut panel, Message::Unfocused(editor));
	assert!(!focused.load(Ordering::Relaxed));

	// A hidden panel has no keyboard, even when its surface went unannounced.
	let _ = update(&mut panel, Message::Focused(id));
	panel.app.panel_expected_close = true;
	let _ = update(
		&mut panel,
		Message::App(app::Message::System(app::SystemMessage::WindowClosed(id))),
	);
	assert!(!focused.load(Ordering::Relaxed));
}

#[test]
fn resident_editor_reuses_its_surface_when_shown_hidden_and_reopened() {
	let mut panel = resident();
	let id = panel.id.unwrap();
	for _ in 0..2 {
		let messages = open_form(&mut panel, Instant::now());
		assert_eq!(panel.id, Some(id));
		assert!(messages.iter().any(|m| matches!(m,
                Message::Layer(LayerShellCustomActionWithId(Some(target),
                    LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive))) if *target == id)));
		assert!(
			!hides(&messages, id),
			"going from the list to a form keeps the surface"
		);
		assert!(!messages.iter().any(|m| matches!(
			m,
			Message::Layer(LayerShellCustomActionWithId(
				_,
				LayerAction::NewLayerShell { .. }
			))
		)));
		let messages = outputs(update_app(
			&mut panel,
			app::Message::Inbox(crate::inbox::Action::Cancel),
		));
		assert!(panel.app.inbox.draft.is_none());
		assert_eq!(panel.id, Some(id));
		assert!(hides(&messages, id));
	}
}

#[test]
fn the_plus_opens_its_list_first_and_closes_it_when_pressed_again() {
	for blur_first in [false, true] {
		let mut panel = resident();
		let id = panel.id.unwrap();
		let messages = outputs(plus_pressed(&mut panel, earlier()));
		assert_eq!(showing(&panel.app), Showing::Menu);
		assert!(!hides(&messages, id));

		// The second click takes the keyboard from the popover too, and
		// that may be heard before or after the press itself.
		let now = Instant::now();
		let mut messages = Vec::new();
		if blur_first {
			messages.extend(outputs(blurred(&mut panel, now)));
		}
		messages.extend(outputs(plus_pressed(&mut panel, now)));
		if !blur_first {
			messages.extend(outputs(blurred(&mut panel, now)));
		}
		assert_eq!(
			showing(&panel.app),
			Showing::Nothing,
			"blur first: {blur_first}"
		);
		assert!(hides(&messages, id));
	}
}

#[test]
fn the_plus_over_a_form_goes_back_to_its_list() {
	for capture in [None, Some(crate::inbox::Capture::Voice)] {
		for blur_first in [false, true] {
			let mut panel = resident();
			let id = panel.id.unwrap();
			let _ = outputs(plus_pressed(&mut panel, earlier()));
			let action = match capture {
				Some(capture) => crate::inbox::Action::NewMultimedia(capture),
				None => crate::inbox::Action::NewTask,
			};
			let _ = outputs(update_app(&mut panel, app::Message::Inbox(action)));
			assert_eq!(showing(&panel.app), Showing::Form);
			panel.pressed_at = Some(earlier());

			let now = Instant::now();
			let mut messages = Vec::new();
			if blur_first {
				messages.extend(outputs(blurred(&mut panel, now)));
			}
			messages.extend(outputs(plus_pressed(&mut panel, now)));
			if !blur_first {
				messages.extend(outputs(blurred(&mut panel, now)));
			}
			assert_eq!(
				showing(&panel.app),
				Showing::Menu,
				"{capture:?}, blur first: {blur_first}"
			);
			assert!(panel.app.inbox.draft.is_none());
			// Losing the keyboard first hid the surface; the press shows it
			// again and asks for the keyboard back.
			assert!(messages.iter().any(|m| matches!(m,
				Message::Layer(LayerShellCustomActionWithId(Some(target),
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive))) if *target == id)));
			let bounds =
				iced::Rectangle::new(iced::Point::new(0.0, 600.0), iced::Size::new(260.0, 200.0));
			let message = app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds));
			assert!(!outputs(update(&mut panel, Message::App(message))).is_empty());
		}
	}
}

#[test]
fn clicking_elsewhere_or_escape_puts_the_list_away() {
	let mut panel = resident();
	let id = panel.id.unwrap();
	let _ = outputs(plus_pressed(&mut panel, earlier()));
	let messages = outputs(update(&mut panel, Message::Unfocused(id)));
	assert_eq!(showing(&panel.app), Showing::Nothing);
	assert!(hides(&messages, id));

	// Long enough after that for the press to be a click of its own.
	let _ = outputs(plus_pressed(&mut panel, Instant::now() + CLICK_GRACE * 2));
	assert_eq!(showing(&panel.app), Showing::Menu);
	let escape = app::key_message(
		&panel.app,
		iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
		iced::keyboard::Modifiers::default(),
	)
	.expect("Escape closes the list");
	let messages = outputs(update_app(&mut panel, escape));
	assert_eq!(showing(&panel.app), Showing::Nothing);
	assert!(hides(&messages, id));
}

#[test]
fn the_dock_button_toggles_pinning_in_both_clock_views() {
	use crate::timekeeping::{self, Action};
	let mut panel = resident();
	let (tx, rx) = std::sync::mpsc::channel();
	panel.commands = Some(rx);
	let press = |panel: &mut Panel| {
		tx.send(PopoverCommand::Clock(ClockCommand::TogglePin))
			.unwrap();
		let _ = outputs(update(panel, Message::PopoverPolled));
	};

	press(&mut panel);
	assert!(panel.app.timekeeping.condensed(false));
	assert!(panel.last_status.unwrap().pinned);
	press(&mut panel);
	assert!(!timekeeping::showing(&panel.app));
	assert!(!panel.last_status.unwrap().pinned);

	// Losing focus can arrive before the press that pins the expanded view.
	let _ = outputs(update_app(
		&mut panel,
		app::Message::Timekeeping(Action::Expand(None)),
	));
	let _ = outputs(blurred(&mut panel, earlier()));
	press(&mut panel);
	assert_eq!(showing(&panel.app), Showing::Clock);
	assert!(!panel.app.timekeeping.condensed(false));
	assert!(panel.last_status.unwrap().pinned);
	press(&mut panel);
	assert!(!timekeeping::showing(&panel.app));
}

#[test]
fn hidden_editor_ignores_late_card_and_map_bounds_after_losing_focus() {
	let mut panel = resident();
	let id = panel.id.unwrap();
	let card = iced::Rectangle::new(iced::Point::new(0.0, 180.0), iced::Size::new(440.0, 720.0));
	let map = iced::Rectangle::with_size(iced::Size::new(440.0, 900.0));
	for _ in 0..2 {
		let _ = open_form(&mut panel, earlier());
		for bounds in [card, map] {
			let message = app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds));
			assert!(!outputs(update(&mut panel, Message::App(message))).is_empty());
		}
		let messages = outputs(update(&mut panel, Message::Unfocused(id)));
		assert!(panel.app.inbox.draft.is_none());
		assert!(messages.iter().any(|m| matches!(m,
                Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SetInputRegion(_))) if *target == id)));
		for bounds in [card, map] {
			let message = app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds));
			assert!(outputs(update(&mut panel, Message::App(message.clone()))).is_empty());
			assert!(
				outputs(update(
					&mut panel,
					Message::Runtime(Action::Output(message))
				))
				.is_empty()
			);
		}
		let messages = outputs(update(&mut panel, Message::Focused(id)));
		assert!(matches!(messages.as_slice(),
                [Message::Layer(LayerShellCustomActionWithId(Some(target),
                    LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None)))]
                if *target == id));
	}
}

#[test]
fn warm_hidden_editor_has_valid_geometry_with_screen_margins() {
	let mut panel = panel();
	panel.app.task_creation_window = true;
	panel.app.config.views.window_animation = crate::config::WindowAnimation::Instant;
	let (_tx, rx) = std::sync::mpsc::channel();
	panel.commands = Some(rx);
	let id = window::Id::unique();
	let (sender, _receiver) = oneshot::channel();
	let messages = outputs(update(
		&mut panel,
		Message::Runtime(Action::Window(WindowAction::Open(
			id,
			window::Settings::default(),
			sender,
		))),
	));
	assert!(
		matches!(&messages[..], [Message::Layer(LayerShellCustomActionWithId(None,
            LayerAction::NewLayerShell { settings, .. }))]
            if settings.size == Some((440, 0)) && settings.keyboard_interactivity == KeyboardInteractivity::None
                && settings.events_transparent && settings.namespace.as_deref() == Some("dock"))
	);
	let messages = outputs(update(
		&mut panel,
		Message::Opened(id, iced::Size::new(440.0, 900.0)),
	));
	assert!(
		matches!(&messages[..], [Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SetInputRegion(_)))] if *target == id)
	);
	for _ in 0..2 {
		let _ = outputs(plus_pressed(&mut panel, Instant::now()));
		let messages = outputs(plus_pressed(&mut panel, Instant::now()));
		assert!(!messages.iter().any(|m| matches!(
			m,
			Message::Layer(LayerShellCustomActionWithId(_, LayerAction::SizeChange(_)))
		)));
	}
}

#[test]
fn popover_offsets_account_for_the_docks_own_reserved_area() {
	for side in [
		crate::config::DockSide::Left,
		crate::config::DockSide::Right,
	] {
		let mut views = ViewSettings {
			dock_side: side,
			dock_left_margin: Some(12.0),
			dock_right_margin: Some(18.0),
			..Default::default()
		};
		let (_, _, unreserved) = task_popover(&views);
		views.dock_reserve_space = true;
		let (_, _, reserved) = task_popover(&views);
		let dock = crate::dock::config::DockConfig::load(&views);
		let occupied = dock.width as i32 + dock.left_margin as i32 + dock.right_margin as i32;
		assert_eq!(reserved.0, unreserved.0);
		assert_eq!(reserved.2, unreserved.2);
		if side == crate::config::DockSide::Left {
			assert_eq!(reserved.3 + occupied, unreserved.3);
		} else {
			assert_eq!(reserved.1 + occupied, unreserved.1);
		}
	}
}

#[test]
fn dock_task_editor_is_an_anchored_overlay_without_a_reservation() {
	for side in [
		crate::config::DockSide::Left,
		crate::config::DockSide::Right,
		crate::config::DockSide::Top,
		crate::config::DockSide::Bottom,
	] {
		let mut panel = panel();
		panel.app.task_creation_window = true;
		panel.app.config.views.dock_side = side;
		panel.app.config.views.panel_reserve_space = true;
		let id = window::Id::unique();
		let (sender, _receiver) = oneshot::channel();
		let expected = task_popover(&panel.app.config.views);
		let messages = outputs(update(
			&mut panel,
			Message::Runtime(Action::Window(WindowAction::Open(
				id,
				window::Settings::default(),
				sender,
			))),
		));
		assert!(matches!(&messages[..],
                [Message::Layer(LayerShellCustomActionWithId(None,
                    LayerAction::NewLayerShell { id: target, settings }))]
                if *target == id && settings.anchor == expected.0
                    && settings.size == Some(expected.1) && settings.margin == Some(expected.2)
                    && settings.exclusive_zone == Some(0) && settings.layer == Layer::Overlay
                    && settings.events_transparent
                    && settings.namespace.as_deref() == Some("zenosyne-task-popover")));
		assert!(
			outputs(update(
				&mut panel,
				Message::Opened(id, iced::Size::new(440.0, 800.0))
			))
			.is_empty()
		);
		if side == crate::config::DockSide::Left {
			assert!(expected.0.contains(Anchor::Left));
			assert!(expected.2.3 > panel.app.config.views.dock_width() as i32);
		}
	}
}

#[test]
fn editor_window_yields_keyboard_focus_like_the_dock_popover() {
	let mut panel = panel();
	let main = panel.id;
	let editor = window::Id::unique();
	panel.app.editor_window = Some(editor);
	for _ in 0..2 {
		let messages = outputs(update(&mut panel, Message::Focused(editor)));
		assert!(matches!(messages.as_slice(),
                [Message::Layer(LayerShellCustomActionWithId(Some(target),
                    LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::OnDemand)))]
                if *target == editor));
		// Switching to another app or the screenshot tool leaves the
		// editor open, without taking focus back or changing geometry.
		assert!(outputs(update(&mut panel, Message::Unfocused(editor))).is_empty());
		assert_eq!(panel.app.editor_window, Some(editor));
		assert_eq!(panel.id, main);
		assert_eq!(panel.width, 216);
	}
	assert!(outputs(update(&mut panel, Message::Focused(main.unwrap()))).is_empty());
	panel.app.editor_window = None;
	assert!(outputs(update(&mut panel, Message::Focused(editor))).is_empty());
}

#[test]
fn editor_window_floats_beside_the_panel_without_changing_its_reservation() {
	for side in [Side::Left, Side::Right] {
		for reserved in [false, true] {
			{
				let mut panel = panel();
				panel.app.sidebar.as_mut().unwrap().side = side;
				panel.app.config.views.panel_reserve_space = reserved;
				let main = panel.id;
				let id = window::Id::unique();
				panel.app.editor_window = Some(id);
				let (sender, _receiver) = oneshot::channel();
				let messages = outputs(update(
					&mut panel,
					Message::Runtime(Action::Window(WindowAction::Open(
						id,
						window::Settings {
							size: iced::Size::new(360.0, 800.0),
							..Default::default()
						},
						sender,
					))),
				));
				assert_eq!(panel.id, main);
				assert_eq!(panel.width, 216);
				assert!(matches!(messages.as_slice(),
					[Message::Layer(LayerShellCustomActionWithId(None, LayerAction::NewLayerShell { id: target, settings }))]
					if *target == id && settings.layer == Layer::Top
						&& settings.namespace.as_deref() == Some("zenosyne-editor")
						&& settings.exclusive_zone == Some(0)
						&& settings.anchor == anchor(side)
						&& settings.size == Some((360, 0))
						&& settings.keyboard_interactivity == KeyboardInteractivity::Exclusive
						&& settings.margin.is_some_and(|m| match side {
							Side::Left => m.3 == (if reserved { 0 } else { 216 }) && m.1 == 0
								&& m.0 == 8 && m.2 == 8,
							Side::Right => m.1 == (if reserved { 0 } else { 216 }) && m.3 == 0
								&& m.0 == 8 && m.2 == 8,
						})
				));
			}
		}
	}
}

#[test]
fn panel_reservation_changes_live_without_changing_the_dock_setting() {
	let mut panel = panel();
	let id = panel.id.unwrap();
	for (enabled, expected) in [(true, 216), (false, 0)] {
		let messages = outputs(update_app(
			&mut panel,
			app::Message::Settings(app::SettingsMessage::PanelReserveSpaceToggled(enabled)),
		));
		assert!(messages.iter().any(|message| matches!(message,
                Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::ExclusiveZoneChange(zone)))
                if *target == id && *zone == expected)));
		assert!(!panel.app.config.views.dock_reserve_space);
	}
}

#[test]
fn margin_changes_resize_and_reserve_both_gutters_in_both_directions() {
	for side in [Side::Left, Side::Right] {
		let mut panel = panel();
		panel.app.sidebar.as_mut().unwrap().side = side;
		panel.app.config.views.panel_reserve_space = true;
		for margin in [20.0, 3.0, 0.0, 30.0, 8.0] {
			let expected = 200 + (margin * 2.0) as u32;
			let mut pending = std::collections::VecDeque::from(outputs(update_app(
				&mut panel,
				app::Message::Settings(app::SettingsMessage::ScreenMarginChanged(margin)),
			)));
			let mut reserved = None;
			let mut resized = None;
			while let Some(message) = pending.pop_front() {
				match message {
					Message::Layer(LayerShellCustomActionWithId(
						_,
						LayerAction::ExclusiveZoneChange(zone),
					)) => reserved = Some(zone),
					Message::Layer(LayerShellCustomActionWithId(
						_,
						LayerAction::SizeChange((width, 0)),
					)) => resized = Some(width),
					message => pending.extend(outputs(update(&mut panel, message))),
				}
			}
			assert_eq!(resized, Some(expected));
			assert_eq!(reserved, Some(expected as i32));
			assert_eq!(panel.width, expected);
		}
	}
}

#[test]
fn new_panel_is_not_addressed_to_a_surface_that_does_not_exist_yet() {
	let mut panel = panel();
	panel.app.config.views.panel_reserve_space = true;
	let id = window::Id::unique();
	let (sender, _receiver) = oneshot::channel();
	let messages = outputs(update(
		&mut panel,
		Message::Runtime(Action::Window(WindowAction::Open(
			id,
			window::Settings {
				size: iced::Size::new(216.0, 10_000.0),
				..Default::default()
			},
			sender,
		))),
	));
	assert!(
		matches!(messages.as_slice(), [Message::Layer(LayerShellCustomActionWithId(None,
            LayerAction::NewLayerShell { id: created, settings }))]
            if *created == id && settings.size == Some((216, 0)) && settings.exclusive_zone == Some(216))
	);
}

/// Asks the runtime to open `id`, and returns the output it was put on.
fn opened_on(panel: &mut Panel, id: window::Id) -> OutputOption {
	let (sender, _receiver) = oneshot::channel();
	let messages = outputs(update(
		panel,
		Message::Runtime(Action::Window(WindowAction::Open(
			id,
			window::Settings {
				size: iced::Size::new(216.0, 10_000.0),
				..Default::default()
			},
			sender,
		))),
	));
	messages
		.into_iter()
		.find_map(|message| match message {
			Message::Layer(LayerShellCustomActionWithId(
				None,
				LayerAction::NewLayerShell { settings, .. },
			)) => Some(settings.output_option),
			_ => None,
		})
		.expect("a surface is opened")
}

fn monitors(names: &[&str]) -> Vec<crate::monitors::Monitor> {
	names
		.iter()
		.map(|name| crate::monitors::Monitor {
			name: (*name).into(),
			description: String::new(),
			primary: false,
		})
		.collect()
}

/// Puts the side panel on `choice` for the monitors connected.
fn choose(panel: &mut Panel, choice: crate::config::MonitorChoice) {
	let setup = panel.app.monitor_setup();
	let mut choices = panel.app.monitor_choices();
	choices.panel = choice;
	panel
		.app
		.config
		.views
		.set_monitors(setup.as_deref(), choices);
}

/// Asks the runtime to open the side panel as `id`, which the app then
/// knows as its main window.
fn show(panel: &mut Panel, id: window::Id) -> Vec<Message> {
	let (sender, _receiver) = oneshot::channel();
	let messages = outputs(update(
		panel,
		Message::Runtime(Action::Window(WindowAction::Open(
			id,
			window::Settings {
				size: iced::Size::new(216.0, 10_000.0),
				..Default::default()
			},
			sender,
		))),
	));
	panel.app.main_window = Some(id);
	messages
}

/// The surfaces opened, and on which monitors.
fn opened(messages: Vec<Message>) -> Vec<(window::Id, OutputOption)> {
	messages
		.into_iter()
		.filter_map(|message| match message {
			Message::Layer(LayerShellCustomActionWithId(
				None,
				LayerAction::NewLayerShell { id, settings },
			)) => Some((id, settings.output_option)),
			_ => None,
		})
		.collect()
}

fn removed(messages: &[Message]) -> Vec<window::Id> {
	messages
		.iter()
		.filter_map(|message| match message {
			Message::Layer(LayerShellCustomActionWithId(Some(id), LayerAction::RemoveWindow)) => {
				Some(*id)
			}
			_ => None,
		})
		.collect()
}

fn closes(messages: &[Message], id: window::Id) -> bool {
	messages.iter().any(|message| {
		matches!(message, Message::Runtime(Action::Window(WindowAction::Close(target))) if *target == id)
	})
}

fn connect(panel: &mut Panel, names: &[&str]) -> Vec<Message> {
	outputs(update_app(
		panel,
		app::Message::System(app::SystemMessage::MonitorsChanged(monitors(names))),
	))
}

fn select(panel: &mut Panel, choice: crate::config::MonitorChoice) -> Vec<Message> {
	outputs(update_app(
		panel,
		app::Message::Settings(app::SettingsMessage::PanelMonitorSelected(choice)),
	))
}

#[test]
fn the_panel_opens_on_its_chosen_monitor_or_the_active_one() {
	use crate::config::MonitorChoice::Named;
	let mut panel = panel();
	panel.app.monitors = monitors(&["eDP-1", "DP-2"]);
	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::Active
	);

	choose(&mut panel, Named("DP-2".into()));
	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::OutputName("DP-2".into())
	);

	// One that is not connected leaves it to the compositor.
	choose(&mut panel, Named("HDMI-A-1".into()));
	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::Active
	);
}

#[test]
fn the_panel_opens_on_the_primary_display_and_follows_it() {
	let mut panel = panel();
	panel.app.monitors = monitors(&["eDP-1", "DP-1"]);
	panel.app.monitors[1].primary = true;
	choose(&mut panel, crate::config::MonitorChoice::Primary);
	let id = window::Id::unique();
	assert_eq!(
		opened(show(&mut panel, id)),
		[(id, OutputOption::OutputName("DP-1".into()))]
	);

	// Another made primary in the display settings: the panel moves.
	let mut monitors = panel.app.monitors.clone();
	monitors[0].primary = true;
	monitors[1].primary = false;
	let messages = outputs(update_app(
		&mut panel,
		app::Message::System(app::SystemMessage::MonitorsChanged(monitors)),
	));
	assert!(closes(&messages, id));
	assert_eq!(
		panel.app.monitor_choices().panel,
		crate::config::MonitorChoice::Primary
	);
	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::OutputName("eDP-1".into())
	);
}

#[test]
fn on_all_monitors_the_panel_opens_on_each_and_hides_from_each() {
	let mut panel = panel();
	panel.app.monitors = monitors(&["eDP-1", "DP-1"]);
	choose(&mut panel, crate::config::MonitorChoice::All);
	let id = window::Id::unique();
	let opened = opened(show(&mut panel, id));
	assert_eq!(opened.len(), 2);
	assert_eq!(opened[0], (id, OutputOption::OutputName("eDP-1".into())));
	let (mirror, ref output) = opened[1];
	assert_eq!(*output, OutputOption::OutputName("DP-1".into()));

	// Resized together.
	let messages = outputs(update(
		&mut panel,
		Message::Runtime(Action::Window(WindowAction::Resize(
			id,
			iced::Size::new(300.0, 800.0),
		))),
	));
	for surface in [id, mirror] {
		assert!(messages.iter().any(|message| matches!(message,
			Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SizeChange((300, 0))))
				if *target == surface)));
	}

	// Hidden together.
	let messages = outputs(update(
		&mut panel,
		Message::Runtime(Action::Window(WindowAction::Close(id))),
	));
	assert_eq!(removed(&messages), [mirror]);
	assert!(panel.mirrors.is_empty());
}

#[test]
fn on_all_monitors_the_panel_follows_them_as_they_are_plugged_in_and_out() {
	let mut panel = panel();
	panel.app.monitors = monitors(&["eDP-1"]);
	choose(&mut panel, crate::config::MonitorChoice::All);
	let id = window::Id::unique();
	assert_eq!(opened(show(&mut panel, id)).len(), 1);

	// The new set of monitors keeps "All displays", so the new one gets
	// the panel too, and the one already showing it stays.
	let opened = opened(connect(&mut panel, &["eDP-1", "DP-1"]));
	let [(mirror, ref output)] = opened[..] else {
		panic!("one more surface: {opened:?}");
	};
	assert_eq!(*output, OutputOption::OutputName("DP-1".into()));
	assert_eq!(panel.id, Some(id));
	assert!(!panel.app.panel_expected_close);

	let messages = connect(&mut panel, &["eDP-1"]);
	assert_eq!(removed(&messages), [mirror]);
	assert!(panel.mirrors.is_empty());
	assert!(connect(&mut panel, &["eDP-1"]).is_empty());
}

#[test]
fn when_the_main_panels_monitor_goes_another_takes_its_place() {
	let mut panel = panel();
	panel.app.monitors = monitors(&["eDP-1", "DP-1"]);
	choose(&mut panel, crate::config::MonitorChoice::All);
	let id = window::Id::unique();
	let mirror = opened(show(&mut panel, id))[1].0;

	// The compositor closes the surface on the monitor unplugged.
	let messages = outputs(update_app(
		&mut panel,
		app::Message::System(app::SystemMessage::WindowClosed(id)),
	));
	assert!(
		!messages
			.iter()
			.any(|message| matches!(message, Message::Runtime(Action::Exit))),
		"the panel does not quit"
	);
	assert_eq!(panel.id, Some(mirror));
	assert_eq!(panel.app.main_window, Some(mirror));
	assert!(panel.mirrors.is_empty());

	// Then the monitors are listed without it: nothing more to do.
	assert!(connect(&mut panel, &["DP-1"]).is_empty());
	assert_eq!(panel.id, Some(mirror));
}

#[test]
fn choosing_another_monitor_moves_a_visible_panel_there() {
	use crate::config::MonitorChoice::{All, Named};
	let mut panel = panel();
	panel.app.panel_config = Some(crate::panel::PanelConfig::default());
	panel.app.monitors = monitors(&["eDP-1", "DP-1"]);
	choose(&mut panel, Named("eDP-1".into()));
	let id = window::Id::unique();
	let _ = show(&mut panel, id);

	// Onto every monitor: the one it is on keeps it.
	let opened = opened(select(&mut panel, All));
	let [(mirror, ref output)] = opened[..] else {
		panic!("one more surface: {opened:?}");
	};
	assert_eq!(*output, OutputOption::OutputName("DP-1".into()));
	assert!(!panel.app.panel_expected_close);

	// Onto the other monitor alone: it closes everywhere to open there.
	let messages = select(&mut panel, Named("DP-1".into()));
	assert!(closes(&messages, id));
	assert!(panel.app.panel_expected_close);
	assert!(panel.app.panel_reopen);
	let messages = outputs(update(
		&mut panel,
		Message::Runtime(Action::Window(WindowAction::Close(id))),
	));
	assert_eq!(removed(&messages), [mirror]);

	// Closing does not quit: it opens again, on DP-1.
	let reopen = update_app(
		&mut panel,
		app::Message::System(app::SystemMessage::WindowClosed(id)),
	);
	assert!(panel.app.main_window.is_none());
	assert!(!panel.app.panel_expected_close);
	assert!(block_on(async {
		let mut stream = iced_runtime::task::into_stream(reopen).unwrap();
		let mut opens = false;
		while let Some(action) = stream.next().await {
			if let Action::Output(Message::Runtime(Action::Window(WindowAction::Open(
				id,
				_,
				sender,
			)))) = action
			{
				opens = true;
				let _ = sender.send(id);
			}
		}
		opens
	}));
	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::OutputName("DP-1".into())
	);
}

#[test]
fn choosing_a_monitor_for_a_hidden_panel_waits_for_it_to_be_shown() {
	let mut panel = panel();
	panel.id = None;
	panel.app.main_window = None;
	panel.app.monitors = monitors(&["eDP-1", "DP-1"]);
	let messages = select(
		&mut panel,
		crate::config::MonitorChoice::Named("DP-1".into()),
	);
	assert!(messages.is_empty());
	assert!(!panel.app.panel_expected_close);
	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::OutputName("DP-1".into())
	);
}

#[test]
fn what_opens_beside_the_panel_goes_to_the_monitor_in_use() {
	let mut panel = panel();
	panel.app.monitors = monitors(&["eDP-1", "DP-1"]);
	choose(&mut panel, crate::config::MonitorChoice::All);
	let id = window::Id::unique();
	let mirror = opened(show(&mut panel, id))[1].0;

	let _ = update(&mut panel, Message::Entered(mirror));
	let editor = window::Id::unique();
	panel.app.editor_window = Some(editor);
	assert_eq!(
		opened_on(&mut panel, editor),
		OutputOption::OutputName("DP-1".into())
	);
	// The keyboard comes to the panel there, and counts as the panel's.
	let messages = outputs(update(
		&mut panel,
		Message::App(app::Message::System(
			app::SystemMessage::PanelFocusRequested(id),
		)),
	));
	assert_eq!(
		keyboard_changes(&messages),
		[
			(mirror, KeyboardInteractivity::None),
			(mirror, KeyboardInteractivity::OnDemand)
		]
	);
	let _ = update(&mut panel, Message::Focused(mirror));
	assert!(
		panel
			.app
			.panel_focused
			.load(std::sync::atomic::Ordering::Relaxed)
	);
	// A task dropped there lands as it would on the main surface.
	assert!(matches!(
		as_main(
			&panel,
			Message::App(app::Message::Task(app::TaskMessage::TaskDragReleased(mirror)))
		),
		Message::App(app::Message::Task(app::TaskMessage::TaskDragReleased(target))) if target == id
	));
}

#[test]
fn the_dock_popover_moves_to_the_monitor_of_the_strip_used() {
	let mut panel = resident();
	let old = panel.id.unwrap();
	let messages = outputs(relocate(&mut panel, "HDMI-A-1".into()));
	assert!(matches!(
		messages.as_slice(),
		[Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::RemoveWindow))]
			if *target == old
	));
	assert!(panel.id.is_none());
	assert!(panel.app.panel_expected_close);

	// Asking again while it moves, or once it is there, does nothing more.
	assert!(outputs(relocate(&mut panel, "HDMI-A-1".into())).is_empty());

	// Its old surface going does not quit the popover, and it opens again.
	let reopen = update_app(
		&mut panel,
		app::Message::System(app::SystemMessage::WindowClosed(old)),
	);
	assert!(panel.moving.is_none());
	assert!(!panel.app.panel_expected_close);
	let opens = block_on(async {
		let mut stream = iced_runtime::task::into_stream(reopen).unwrap();
		let mut opens = 0;
		while let Some(action) = stream.next().await {
			if let Action::Output(Message::Runtime(Action::Window(WindowAction::Open(
				id,
				_,
				sender,
			)))) = action
			{
				opens += 1;
				// Answered, as the runtime would, so the task can finish.
				let _ = sender.send(id);
			}
		}
		opens
	});
	assert_eq!(opens, 1);

	assert_eq!(
		opened_on(&mut panel, window::Id::unique()),
		OutputOption::OutputName("HDMI-A-1".into())
	);
}

#[test]
fn compositor_size_is_used_and_hiding_forgets_the_surface() {
	let mut panel = panel();
	panel.app.config.views.panel_reserve_space = true;
	let id = panel.id.unwrap();
	let messages = outputs(update(
		&mut panel,
		Message::Opened(id, iced::Size::new(190.0, 800.0)),
	));
	assert_eq!(panel.width, 190);
	assert!(
		matches!(messages.as_slice(), [Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::ExclusiveZoneChange(190))), Message::Layer(LayerShellCustomActionWithId(None, LayerAction::NewLayerShell { .. }))] if *target == id)
	);
	// The screen-wide probe reports the screen's width, then goes away.
	let probe = panel.probe.unwrap();
	let messages = outputs(update(
		&mut panel,
		Message::Opened(probe, iced::Size::new(2560.0, 1.0)),
	));
	assert_eq!(panel.app.monitor_size.map(|size| size.width), Some(2560.0));
	assert!(panel.probe.is_none());
	assert!(
		matches!(messages.as_slice(), [Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::RemoveWindow))] if *target == probe)
	);
	panel.app.panel_expected_close = true;
	let _ = update_app(
		&mut panel,
		app::Message::System(app::SystemMessage::WindowClosed(id)),
	);
	assert!(panel.id.is_none());
	assert!(panel.app.main_window.is_none());
	assert!(panel.app.config.views.panel_reserve_space);
}

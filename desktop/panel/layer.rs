//! The Wayland side panel is itself a layer surface, not a normal window
//! paired with a reservation helper. Translate the app's window tasks at this
//! boundary so its UI, IPC lifecycle, and background work remain shared.
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::time::{Duration, Instant};

use iced::{Element, Subscription, Task, window};
use iced_layershell::actions::{
	LayerShellCustomAction as LayerAction, LayerShellCustomActionWithId,
};
use iced_layershell::reexport::{
	Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_runtime::futures::futures::channel::oneshot;
use iced_runtime::{Action, window::Action as WindowAction};

use super::Side;
use crate::app::{self, State};
use crate::config::ViewSettings;

#[derive(Debug)]
enum Message {
	App(app::Message),
	Runtime(Action<app::Message>),
	Layer(LayerShellCustomActionWithId),
	Opened(window::Id, iced::Size),
	Focused(window::Id),
	Unfocused(window::Id),
	/// The pointer came onto a surface.
	Entered(window::Id),
	PopoverPolled,
}

impl TryFrom<Message> for LayerShellCustomActionWithId {
	type Error = Message;

	fn try_from(message: Message) -> Result<Self, Self::Error> {
		match message {
			Message::Layer(action) => Ok(action),
			message => Err(message),
		}
	}
}

struct Panel {
	app: State,
	id: Option<window::Id>,
	width: u32,
	/// A throwaway surface stretched across the screen to learn its width,
	/// which Wayland does not otherwise tell a client.
	probe: Option<window::Id>,
	opening: BTreeMap<window::Id, oneshot::Sender<window::Id>>,
	commands: Option<std::sync::mpsc::Receiver<PopoverCommand>>,
	created: Option<
		smithay_client_toolkit::reexports::calloop::channel::Sender<
			Result<crate::calendar::Event, String>,
		>,
	>,
	/// When the dock's plus was last pressed.
	pressed_at: Option<Instant>,
	/// When the popover last lost the keyboard, and what it was showing then.
	blurred: Option<(Instant, Showing)>,
	/// Tells the dock what its clock button should show.
	status: Option<ClockSignal>,
	last_status: Option<ClockStatus>,
	/// Where the plus's list or form is, and where the clock's popup or
	/// condensed view is: the only parts of the popover that take clicks.
	task_bounds: Option<iced::Rectangle>,
	clock_bounds: Option<iced::Rectangle>,
	/// The monitor the dock's popover is to be on: the one with the strip
	/// last clicked or hovered. `None` until the dock says.
	output: Option<String>,
	/// The popover's surface while it is closed to be opened again on
	/// another monitor.
	moving: Option<window::Id>,
	/// The surface of this process that has the keyboard, if any.
	focused: Option<window::Id>,
	/// The output name of the monitor the side panel's main surface, `id`,
	/// was put on, or `None` when that was left to the compositor.
	placed_on: Option<String>,
	/// The side panel's surfaces on the other monitors, with "All displays",
	/// each with its monitor's output name. They show the same as `id`.
	mirrors: Vec<(window::Id, String)>,
	/// The monitors the side panel was last put on, as
	/// [`State::panel_outputs`] named them.
	wanted: Vec<Option<String>>,
	/// The side panel surface the pointer or the keyboard was last on.
	in_use: Option<window::Id>,
}

impl Panel {
	/// The output name of the monitor of `id`, if it is one of the side
	/// panel's other surfaces.
	fn mirror(&self, id: window::Id) -> Option<&str> {
		self.mirrors
			.iter()
			.find(|(mirror, _)| *mirror == id)
			.map(|(_, output)| output.as_str())
	}

	/// Whether `id` is one of the side panel's surfaces.
	fn is_panel(&self, id: window::Id) -> bool {
		Some(id) == self.id || self.mirror(id).is_some()
	}

	/// The side panel's surfaces: the main one, then the others.
	fn surfaces(&self) -> impl Iterator<Item = window::Id> + '_ {
		self.id
			.into_iter()
			.chain(self.mirrors.iter().map(|(id, _)| *id))
	}

	/// The side panel surface on the monitor in use.
	fn in_use(&self) -> Option<window::Id> {
		self.in_use.filter(|&id| self.is_panel(id)).or(self.id)
	}
}

type ClockSignal = smithay_client_toolkit::reexports::calloop::channel::Sender<ClockStatus>;

/// What the dock's clock button shows: lit when pinned, with a dot while
/// anything is going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClockStatus {
	pub pinned: bool,
	pub active: bool,
	pub ringing: bool,
}

/// What the dock's clock button asks of the popover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockCommand {
	/// Keeps the clock visible when the pointer or keyboard leaves.
	TogglePin,
	/// The pointer came onto the button, or left it.
	Hover(bool),
}

/// What the dock's popover is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Showing {
	Nothing,
	/// The list of ways to add that the dock's plus opens.
	Menu,
	/// The form for adding something.
	Form,
	/// The clock's full popup. Its condensed view takes no keyboard and is
	/// not counted here.
	Clock,
}

fn showing(app: &State) -> Showing {
	if app.inbox.draft.is_some() {
		Showing::Form
	} else if app.popup == Some(app::Popup::NewMenu) {
		Showing::Menu
	} else if app.timekeeping.dock.popup {
		Showing::Clock
	} else {
		Showing::Nothing
	}
}

/// Clicking a dock button gives the dock the keyboard. The two messages
/// arrive from different connections in either order, so allow time for
/// both before settling what the popover should show.
const CLICK_GRACE: Duration = Duration::from_millis(400);

enum PopoverCommand {
	Toggle,
	Clock(ClockCommand),
	/// Show beside the dock's strip on the monitor with this output name.
	Output(String),
	Stop,
}

/// A warm editor runtime owned by the dock, with no child process or per-click startup.
pub struct TaskPopover(std::sync::mpsc::Sender<PopoverCommand>);
impl TaskPopover {
	/// The dock's plus was pressed on the strip on `monitor`: the list of
	/// ways to add opens there, in place of any form that was open, or
	/// closes if it was already open.
	pub fn toggle(&self, monitor: Option<String>) {
		self.send_monitor(monitor);
		self.send(PopoverCommand::Toggle);
	}

	/// The dock's clock button on `monitor` was pressed, or hovered.
	pub fn clock(&self, command: ClockCommand, monitor: Option<String>) {
		self.send_monitor(monitor);
		self.send(PopoverCommand::Clock(command));
	}

	fn send_monitor(&self, monitor: Option<String>) {
		if let Some(monitor) = monitor {
			self.send(PopoverCommand::Output(monitor));
		}
	}

	fn send(&self, command: PopoverCommand) {
		if self.0.send(command).is_err() {
			log::error!("dock task editor runtime is no longer running");
		}
	}
}
impl Drop for TaskPopover {
	fn drop(&mut self) {
		let _ = self.0.send(PopoverCommand::Stop);
	}
}

pub fn spawn_task_popover(
	created: smithay_client_toolkit::reexports::calloop::channel::Sender<
		Result<crate::calendar::Event, String>,
	>,
	status: ClockSignal,
) -> std::io::Result<TaskPopover> {
	let (tx, rx) = std::sync::mpsc::channel();
	std::thread::Builder::new()
		.name("dock-task-editor".into())
		.spawn(move || {
			if let Err(error) = run_surface(true, Some((rx, created, status))) {
				log::error!("dock task editor stopped: {error}");
			}
		})?;
	Ok(TaskPopover(tx))
}

// Keep the compositor-provided geometry while hidden. A 1px height with
// top/bottom anchors and margins is invalid on KWin and closes the surface.
fn clear_input(id: window::Id) -> Task<Message> {
	layer(
		id,
		LayerAction::SetInputRegion(iced_layershell::actions::ActionCallback::new(|_| {})),
	)
}

/// Answers a press of the dock's plus. Over nothing it opens the list of
/// ways to add, over a form it goes back to that list, and over the list it
/// puts it away.
fn plus_pressed(panel: &mut Panel, now: Instant) -> Task<Message> {
	panel.pressed_at = Some(now);
	// What was showing before the click itself took it away.
	let before = match panel.blurred.take() {
		Some((at, before)) if now.saturating_duration_since(at) < CLICK_GRACE => before,
		_ => showing(&panel.app),
	};
	log::debug!(
		"dock plus pressed (surface={:?}, showing={before:?})",
		panel.id
	);
	match before {
		Showing::Menu => close(panel),
		// A task being saved stays up to show whether the save worked.
		_ if panel
			.app
			.inbox
			.draft
			.as_ref()
			.is_some_and(|draft| draft.saving) =>
		{
			Task::none()
		}
		Showing::Form | Showing::Nothing | Showing::Clock => {
			// Opened first, so the form closing does not hide the surface.
			panel.app.popup = Some(app::Popup::NewMenu);
			let cancel = if panel.app.inbox.draft.is_some() {
				update_app(panel, app::Message::Inbox(crate::inbox::Action::Cancel))
			} else if panel.app.timekeeping.dock.popup {
				update_app(
					panel,
					app::Message::Timekeeping(crate::timekeeping::Action::Close),
				)
			} else {
				Task::none()
			};
			// Layout will report the visible menu's bounds. Keep the rest of
			// the surface click-through, including while it is opening.
			let focus = panel
				.id
				.map(|id| {
					layer(
						id,
						LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive),
					)
				})
				.unwrap_or_else(Task::none);
			Task::batch([cancel, focus])
		}
	}
}

/// The plus's list or form, if either is up, whatever the clock shows.
fn showing_task(app: &State) -> Showing {
	if app.inbox.draft.is_some() {
		Showing::Form
	} else if app.popup == Some(app::Popup::NewMenu) {
		Showing::Menu
	} else {
		Showing::Nothing
	}
}

/// The parts of the popover that take clicks: the plus's list or form and
/// the clock, whichever are up. Nothing takes clicks when neither is.
fn apply_region(panel: &Panel) -> Task<Message> {
	let Some(id) = panel.id else {
		return Task::none();
	};
	let task = panel
		.task_bounds
		.filter(|_| showing_task(&panel.app) != Showing::Nothing);
	let clock = panel
		.clock_bounds
		.filter(|_| crate::timekeeping::showing(&panel.app));
	let rects: Vec<_> = task
		.into_iter()
		.chain(clock)
		.map(|bounds| {
			(
				bounds.x.floor() as i32,
				bounds.y.floor() as i32,
				bounds.width.ceil() as i32,
				bounds.height.ceil() as i32,
			)
		})
		.collect();
	if rects.is_empty() {
		return clear_input(id);
	}
	layer(
		id,
		LayerAction::SetInputRegion(iced_layershell::actions::ActionCallback::new(
			move |region| {
				for &(x, y, width, height) in &rects {
					region.add(x, y, width, height);
				}
			},
		)),
	)
}

/// Tells the dock what its clock button shows, and forgets where the clock
/// was once it has gone.
fn sync_clock(panel: &mut Panel) -> Task<Message> {
	if panel.commands.is_none() {
		return Task::none();
	}
	let visible = crate::timekeeping::showing(&panel.app);
	let status = ClockStatus {
		pinned: panel.app.timekeeping.library.pinned,
		active: crate::timekeeping::active(&panel.app),
		ringing: crate::timekeeping::ringing(&panel.app),
	};
	if panel.last_status != Some(status) {
		panel.last_status = Some(status);
		if let Some(signal) = &panel.status {
			let _ = signal.send(status);
		}
	}
	if !visible && panel.clock_bounds.take().is_some() {
		return apply_region(panel);
	}
	Task::none()
}

/// Puts away whatever the popover is showing.
fn close(panel: &mut Panel) -> Task<Message> {
	match showing(&panel.app) {
		Showing::Nothing => Task::none(),
		Showing::Clock => update_app(
			panel,
			app::Message::Timekeeping(crate::timekeeping::Action::Close),
		),
		Showing::Menu => update_app(
			panel,
			app::Message::Navigation(app::NavigationMessage::PopupDismissed),
		),
		Showing::Form => update_app(panel, app::Message::Inbox(crate::inbox::Action::Cancel)),
	}
}

/// The popover lost the keyboard. Give a clock-button press time to arrive
/// before dismissing the expanded clock.
fn blurred(panel: &mut Panel, now: Instant) -> Task<Message> {
	let before = showing(&panel.app);
	if panel.commands.is_some() && before == Showing::Clock {
		panel.blurred = Some((now, before));
		return Task::none();
	}
	if panel
		.pressed_at
		.is_some_and(|at| now.saturating_duration_since(at) < CLICK_GRACE)
	{
		return Task::none();
	}
	if before == Showing::Nothing {
		return Task::none();
	}
	panel.blurred = Some((now, before));
	close(panel)
}

/// Moves the dock's popover beside the strip on the monitor named `output`.
/// A surface cannot change monitors, so it is closed here and opened again
/// there once it has gone (see [`update_app`]); what it shows is kept.
fn relocate(panel: &mut Panel, output: String) -> Task<Message> {
	if panel.output.as_deref() == Some(output.as_str()) {
		return Task::none();
	}
	panel.output = Some(output);
	// Not open yet, or already moving: it opens on the new monitor anyway.
	let Some(id) = panel.id.take() else {
		return Task::none();
	};
	panel.moving = Some(id);
	panel.task_bounds = None;
	panel.clock_bounds = None;
	panel.blurred = None;
	// Closing the app's only window would otherwise quit it.
	panel.app.panel_expected_close = true;
	layer(id, LayerAction::RemoveWindow)
}

/// The monitor for the panel's main surface, or for the dock's popover.
fn output_option(panel: &Panel) -> OutputOption {
	if panel.commands.is_some() {
		// The popover stays where it always was until the dock says.
		return panel
			.output
			.clone()
			.map_or(OutputOption::LastOutput, OutputOption::OutputName);
	}
	if panel.app.task_creation_window {
		// `zenosyne add` goes with a panel kept on one monitor.
		return match panel.app.monitor_choices().panel {
			crate::config::MonitorChoice::Named(name) => OutputOption::OutputName(name),
			_ => OutputOption::Active,
		};
	}
	// The compositor puts it on the active monitor when none is named.
	panel
		.placed_on
		.clone()
		.map_or(OutputOption::Active, OutputOption::OutputName)
}

/// The monitor for what opens beside the side panel: that of its surface
/// in use.
fn beside_panel(panel: &Panel) -> OutputOption {
	match panel.in_use.and_then(|id| panel.mirror(id)) {
		Some(output) => OutputOption::OutputName(output.to_owned()),
		None => output_option(panel),
	}
}

/// Opens another surface of the side panel, like its main one, on the
/// monitor named `output`.
fn open_mirror(panel: &mut Panel, output: String) -> Task<Message> {
	let id = window::Id::unique();
	panel.mirrors.push((id, output.clone()));
	let side = panel
		.app
		.sidebar
		.as_ref()
		.map_or(Side::Left, |sidebar| sidebar.side);
	layer(
		id,
		LayerAction::NewLayerShell {
			id,
			settings: NewLayerShellSettings {
				size: Some((panel.width, 0)),
				layer: Layer::Top,
				anchor: anchor(side),
				exclusive_zone: Some(exclusive_zone(&panel.app.config.views, panel.width)),
				margin: Some((0, 0, 0, 0)),
				keyboard_interactivity: KeyboardInteractivity::OnDemand,
				output_option: OutputOption::OutputName(output),
				events_transparent: false,
				namespace: Some("zenosyne-panel".to_owned()),
			},
		},
	)
}

/// Keeps a visible side panel on the monitors its settings name, as they or
/// the monitors connected change. With "All displays" a surface opens on
/// each monitor plugged in and closes on each taken away. When the main
/// surface's monitor is no longer one of them, the panel opens again where
/// it should be.
fn follow_monitors(panel: &mut Panel) -> Task<Message> {
	if panel.commands.is_some() || panel.app.task_creation_window || panel.app.sidebar.is_none() {
		return Task::none();
	}
	let wanted = panel.app.panel_outputs();
	// Hidden, still opening, or closing to open again: it opens where they
	// say anyway.
	if wanted == panel.wanted
		|| panel.id.is_none()
		|| panel.app.main_window != panel.id
		|| panel.app.panel_expected_close
	{
		return Task::none();
	}
	panel.wanted = wanted.clone();
	if !wanted.contains(&panel.placed_on) {
		return adapt(app::move_panel(&mut panel.app));
	}
	let others: Vec<String> = wanted
		.into_iter()
		.flatten()
		.filter(|output| Some(output) != panel.placed_on.as_ref())
		.collect();
	let mut tasks = Vec::new();
	panel.mirrors.retain(|(id, output)| {
		let keep = others.contains(output);
		if !keep {
			tasks.push(layer(*id, LayerAction::RemoveWindow));
		}
		keep
	});
	for output in others {
		if panel.mirrors.iter().all(|(_, mirror)| *mirror != output) {
			tasks.push(open_mirror(panel, output));
		}
	}
	Task::batch(tasks)
}

/// One of the side panel's surfaces closed. When the compositor closes the
/// main one, as its monitor has gone, another takes its place, so the panel
/// stays on the monitors left.
fn surface_closed(panel: &mut Panel, id: window::Id) {
	panel.mirrors.retain(|(mirror, _)| *mirror != id);
	if Some(id) == panel.id
		&& panel.commands.is_none()
		&& !panel.app.panel_expected_close
		&& !panel.mirrors.is_empty()
	{
		let (next, output) = panel.mirrors.remove(0);
		panel.id = Some(next);
		panel.placed_on = Some(output);
		panel.app.main_window = Some(next);
	}
}

/// Where the pointer is over another of the side panel's surfaces, it is
/// over the same place on the main one, the only one the app knows.
fn as_main(panel: &Panel, message: Message) -> Message {
	use app::{Message as App, TaskMessage};
	let main = |id| match panel.id {
		Some(main) if panel.mirror(id).is_some() => main,
		_ => id,
	};
	match message {
		Message::App(App::Task(TaskMessage::TaskDragMoved(id, position))) => {
			Message::App(App::Task(TaskMessage::TaskDragMoved(main(id), position)))
		}
		Message::App(App::Task(TaskMessage::TaskDragReleased(id))) => {
			Message::App(App::Task(TaskMessage::TaskDragReleased(main(id))))
		}
		message => message,
	}
}

fn anchor(side: Side) -> Anchor {
	Anchor::Top
		| Anchor::Bottom
		| match side {
			Side::Left => Anchor::Left,
			Side::Right => Anchor::Right,
		}
}

/// Place the shared task editor against the inner edge of the dock.
fn task_popover(views: &ViewSettings) -> (Anchor, (u32, u32), (i32, i32, i32, i32)) {
	use crate::config::DockSide;
	let dock = crate::dock::config::DockConfig::load(views);
	let gap = dock.popup_gap as i32;
	let inset = dock.screen_margin as i32;
	let thickness = dock.width as i32 + gap;
	// With zone 0 the compositor excludes desktop panels and the dock's own
	// reservation. Only add the remaining gap; adding its width again would
	// move the card away from the strip.
	let left = if dock.reserve_space {
		gap - dock.right_margin as i32
	} else {
		dock.left_margin as i32 + thickness
	};
	let right = if dock.reserve_space {
		gap - dock.left_margin as i32
	} else {
		dock.right_margin as i32 + thickness
	};
	let horizontal_edge = if dock.reserve_space { gap } else { thickness };
	match dock.side {
		DockSide::Left => (
			Anchor::Top | Anchor::Bottom | Anchor::Left,
			(440, 0),
			(inset, 0, inset, left),
		),
		DockSide::Right => (
			Anchor::Top | Anchor::Bottom | Anchor::Right,
			(440, 0),
			(inset, right, inset, 0),
		),
		DockSide::Top => (
			Anchor::Top | Anchor::Bottom | Anchor::Right,
			(440, 0),
			(horizontal_edge, dock.right_margin as i32, inset, 0),
		),
		DockSide::Bottom => (
			Anchor::Top | Anchor::Bottom | Anchor::Right,
			(440, 0),
			(inset, dock.right_margin as i32, horizontal_edge, 0),
		),
	}
}

fn editor_window_margin(panel: &Panel) -> (i32, i32, i32, i32) {
	let inset = panel.app.screen_margin().round() as i32;
	let top = crate::ui::editor_window_top(&panel.app).round() as i32;
	// The panel already contains a trailing gutter equal to `inset`.
	// Start at the surface edge to keep that same gap beside the editor.
	// Zone 0 already accounts for the panel when it reserves space.
	let offset = if panel.app.config.views.panel_reserve_space {
		0
	} else {
		panel.width as i32
	};
	match panel.app.sidebar.as_ref().map_or(Side::Left, |s| s.side) {
		Side::Left => (top, 0, inset, offset),
		Side::Right => (top, offset, inset, 0),
	}
}

/// Opens [`Panel::probe`]: one pixel tall, on the panel's output, beneath
/// everything and ignoring other surfaces' reserved space, so the width the
/// compositor gives it is the whole screen's.
fn measure_screen(panel: &mut Panel) -> Task<Message> {
	if panel.probe.is_some() {
		return Task::none();
	}
	let id = window::Id::unique();
	panel.probe = Some(id);
	layer(
		id,
		LayerAction::NewLayerShell {
			id,
			settings: NewLayerShellSettings {
				size: Some((0, 1)),
				layer: Layer::Background,
				anchor: Anchor::Top | Anchor::Left | Anchor::Right,
				exclusive_zone: Some(-1),
				margin: Some((0, 0, 0, 0)),
				keyboard_interactivity: KeyboardInteractivity::None,
				output_option: output_option(panel),
				events_transparent: true,
				namespace: Some("zenosyne-measure".to_owned()),
			},
		},
	)
}

fn exclusive_zone(views: &ViewSettings, width: u32) -> i32 {
	if views.panel_reserve_space {
		width.min(i32::MAX as u32) as i32
	} else {
		0
	}
}

fn layer(id: window::Id, action: LayerAction) -> Task<Message> {
	// New surfaces do not yet have a runtime window to address. Their new
	// iced ID belongs inside the action, not in its target-window field.
	let target = if matches!(action, LayerAction::NewLayerShell { .. }) {
		None
	} else {
		Some(id)
	};
	Task::done(Message::Layer(LayerShellCustomActionWithId::new(
		target, action,
	)))
}

/// Keep all async outputs and side effects, including chained tasks and their
/// response channels. The layer backend does not implement iced's Open/Resize
/// window actions, so these are handled here instead of silently dropped.
fn adapt(task: Task<app::Message>) -> Task<Message> {
	match iced_runtime::task::into_stream(task) {
		Some(stream) => Task::run(stream, Message::Runtime),
		None => Task::none(),
	}
}

fn update_app(panel: &mut Panel, message: app::Message) -> Task<Message> {
	let previous = panel.app.config.views.panel_reserve_space;
	let previous_width = panel.width;
	let previous_top = crate::ui::editor_window_top(&panel.app);
	if let app::Message::System(app::SystemMessage::WindowResized(id, size)) = &message
		&& Some(*id) == panel.id
	{
		panel.width = size.width.round().max(1.0) as u32;
	}
	let closed = match &message {
		app::Message::System(app::SystemMessage::WindowClosed(id)) => Some(*id),
		_ => None,
	};
	if let Some(id) = closed {
		surface_closed(panel, id);
	}
	let before = showing(&panel.app);
	let task = if panel.commands.is_some() {
		if let app::Message::Inbox(action) = message {
			if let crate::inbox::Action::Created(Ok(event)) = &action
				&& let Some(created) = &panel.created
			{
				let _ = created.send(Ok(event.clone()));
			}
			crate::inbox::update(&mut panel.app, action)
		} else {
			app::update(&mut panel.app, message)
		}
	} else {
		app::update(&mut panel.app, message)
	};
	app::errors::capture(&mut panel.app);
	let now_showing = showing(&panel.app);
	if before == Showing::Clock && now_showing != Showing::Clock {
		panel.blurred = None;
	}
	let was_open = before != Showing::Nothing;
	let hide = if panel.commands.is_some() && was_open && now_showing == Showing::Nothing {
		panel.task_bounds = None;
		panel
			.id
			.map(|id| {
				layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None),
				)
				.chain(apply_region(panel))
			})
			.unwrap_or_else(Task::none)
	} else if panel.commands.is_some() && !was_open && now_showing == Showing::Clock {
		// The clock's popup has text to type into, so it takes the keyboard
		// the way the plus's list does.
		panel
			.id
			.map(|id| {
				layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive),
				)
			})
			.unwrap_or_else(Task::none)
	} else {
		Task::none()
	};
	if closed == panel.id {
		panel.id = None;
	}
	// The popover's old surface has gone, so open it on its new monitor.
	let reopen = if closed.is_some() && closed == panel.moving {
		panel.moving = None;
		adapt(app::reopen_add_something(&panel.app))
	} else {
		Task::none()
	};
	let reservation = if !panel.app.task_creation_window
		&& (previous != panel.app.config.views.panel_reserve_space || previous_width != panel.width)
	{
		let zone = exclusive_zone(&panel.app.config.views, panel.width);
		Task::batch(
			panel
				.surfaces()
				.map(|id| layer(id, LayerAction::ExclusiveZoneChange(zone))),
		)
	} else {
		Task::none()
	};
	let placement = if previous != panel.app.config.views.panel_reserve_space
		|| previous_width != panel.width
		|| previous_top != crate::ui::editor_window_top(&panel.app)
	{
		panel
			.app
			.editor_window
			.map(|id| layer(id, LayerAction::MarginChange(editor_window_margin(panel))))
			.unwrap_or_else(Task::none)
	} else {
		Task::none()
	};
	let follow = follow_monitors(panel);
	Task::batch([adapt(task), reservation, hide, placement, reopen, follow])
}

fn update(panel: &mut Panel, message: Message) -> Task<Message> {
	match message {
		Message::Focused(id) => {
			panel.focused = Some(id);
			if panel.is_panel(id) {
				panel.in_use = Some(id);
			}
		}
		Message::Unfocused(id) if panel.focused == Some(id) => panel.focused = None,
		Message::Entered(id) if panel.is_panel(id) => panel.in_use = Some(id),
		_ => {}
	}
	let message = as_main(panel, message);
	let task = handle(panel, message);
	report_focus(panel);
	Task::batch([task, sync_clock(panel)])
}

/// Tells the shortcut daemon whether the panel, or the editor beside it,
/// has the keyboard. A closed surface no longer counts.
fn report_focus(panel: &Panel) {
	let focused = panel
		.focused
		.is_some_and(|id| panel.is_panel(id) || panel.app.editor_window == Some(id));
	panel
		.app
		.panel_focused
		.store(focused, std::sync::atomic::Ordering::Relaxed);
}

/// Gives the panel the keyboard. KWin activates a layer surface when it
/// starts to accept the keyboard, so it stops for a moment, then accepts it
/// again. On demand, not exclusive, so a click elsewhere still takes it away.
fn take_keyboard(id: window::Id) -> Task<Message> {
	layer(
		id,
		LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None),
	)
	.chain(layer(
		id,
		LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::OnDemand),
	))
}

fn handle(panel: &mut Panel, message: Message) -> Task<Message> {
	match message {
		Message::App(app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds)))
		| Message::Runtime(Action::Output(app::Message::System(
			app::SystemMessage::TaskPopoverBounds(bounds),
		))) => {
			// A sensor callback may still be queued when Cancel, Escape, a
			// save, or loss of focus hides the editor. It must not make the
			// now-invisible surface intercept clicks again.
			if panel.id.is_some()
				&& panel.app.task_creation_window
				&& showing_task(&panel.app) != Showing::Nothing
			{
				panel.task_bounds = Some(bounds);
				apply_region(panel)
			} else {
				Task::none()
			}
		}
		Message::App(app::Message::System(app::SystemMessage::ClockPopoverBounds(bounds)))
		| Message::Runtime(Action::Output(app::Message::System(
			app::SystemMessage::ClockPopoverBounds(bounds),
		))) => {
			if panel.commands.is_none() || panel.id.is_none() {
				return Task::none();
			}
			// Empty when it has gone out of sight.
			let bounds = (bounds.width > 0.0 && bounds.height > 0.0)
				.then_some(bounds)
				.filter(|_| crate::timekeeping::showing(&panel.app));
			if panel.clock_bounds == bounds {
				return Task::none();
			}
			panel.clock_bounds = bounds;
			apply_region(panel)
		}
		Message::PopoverPolled => {
			let commands: Vec<_> = panel
				.commands
				.as_ref()
				.map(|rx| rx.try_iter().collect())
				.unwrap_or_default();
			let mut tasks = Vec::new();
			for command in commands {
				match command {
					PopoverCommand::Toggle => tasks.push(plus_pressed(panel, Instant::now())),
					PopoverCommand::Clock(ClockCommand::TogglePin) => tasks.push(update_app(
						panel,
						app::Message::Timekeeping(crate::timekeeping::Action::TogglePin),
					)),
					PopoverCommand::Clock(ClockCommand::Hover(on)) => {
						crate::timekeeping::button_hovered(&mut panel.app, on);
					}
					PopoverCommand::Output(output) => tasks.push(relocate(panel, output)),
					PopoverCommand::Stop => return iced::exit(),
				}
			}
			let now = Instant::now();
			crate::timekeeping::expire_hover(&mut panel.app, now);
			if let Some((at, Showing::Clock)) = panel.blurred
				&& now.saturating_duration_since(at) >= CLICK_GRACE
				&& !panel.app.timekeeping.library.pinned
				&& showing(&panel.app) == Showing::Clock
			{
				tasks.push(close(panel));
			}
			Task::batch(tasks)
		}
		Message::Focused(id) => {
			if Some(id) == panel.id && matches!(panel.blurred, Some((_, Showing::Clock))) {
				panel.blurred = None;
			}
			if panel.app.task_creation_window
				&& Some(id) == panel.id
				&& showing(&panel.app) == Showing::Nothing
			{
				return layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None),
				);
			}
			// Use Exclusive only to acquire initial focus. Keeping the grab
			// prevents other windows (including the screenshot UI) from taking
			// focus. Match the dock editor by yielding once focus arrives.
			if (panel.app.task_creation_window && Some(id) == panel.id)
				|| panel.app.editor_window == Some(id)
			{
				layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::OnDemand),
				)
			} else {
				Task::none()
			}
		}
		Message::Entered(_) => Task::none(),
		Message::Unfocused(id) => {
			if panel.app.task_creation_window && Some(id) == panel.id {
				blurred(panel, Instant::now())
			} else {
				Task::none()
			}
		}
		Message::App(app::Message::System(app::SystemMessage::PanelFocusRequested(id)))
		| Message::Runtime(Action::Output(app::Message::System(
			app::SystemMessage::PanelFocusRequested(id),
		))) => {
			if Some(id) == panel.id && !panel.app.task_creation_window {
				// The surface on the monitor in use takes it.
				take_keyboard(panel.in_use().unwrap_or(id))
			} else {
				Task::none()
			}
		}
		Message::App(message) | Message::Runtime(Action::Output(message)) => {
			update_app(panel, message)
		}
		Message::Opened(id, size) if panel.probe == Some(id) => {
			panel.probe = None;
			if size.width.is_finite() && size.width > 0.0 {
				panel.app.monitor_size =
					Some(iced::Size::new(size.width, panel.app.main_size.height));
			}
			layer(id, LayerAction::RemoveWindow)
		}
		Message::Opened(id, size) => {
			if panel.app.task_creation_window {
				log::debug!("dock task editor configured: {size:?}");
			}
			if Some(id) == panel.id {
				panel.app.main_size = size;
				panel.width = size.width.round().max(1.0) as u32;
			}
			if let Some(sender) = panel.opening.remove(&id) {
				let _ = sender.send(id);
			}
			if Some(id) == panel.id
				&& panel.commands.is_some()
				&& showing(&panel.app) == Showing::Nothing
			{
				return clear_input(id);
			}
			if Some(id) == panel.id && !panel.app.task_creation_window {
				layer(
					id,
					LayerAction::ExclusiveZoneChange(exclusive_zone(
						&panel.app.config.views,
						panel.width,
					)),
				)
				.chain(measure_screen(panel))
			} else {
				Task::none()
			}
		}
		Message::Runtime(Action::Window(action)) => match action {
			WindowAction::Open(id, settings, sender) => {
				// The dock's resident popover never maps or unmaps, and the
				// effect would otherwise reach the dock's own surface.
				if panel.commands.is_none() {
					crate::window_effect::prepare(&panel.app.config.views);
				}
				let flash = settings.fullscreen;
				let width = settings.size.width.round().max(1.0) as u32;
				let popover = panel.app.task_creation_window && !flash;
				let editor_window = panel.app.editor_window == Some(id);
				let mut margin = (0, 0, 0, 0);
				let mut stale = Vec::new();
				let (anchor, size, zone, namespace) = if editor_window {
					let side = panel.app.sidebar.as_ref().map_or(Side::Left, |s| s.side);
					margin = editor_window_margin(panel);
					(anchor(side), (width, 0), 0, "zenosyne-editor".to_owned())
				} else if popover {
					panel.id = Some(id);
					let (anchor, size, margins) = task_popover(&panel.app.config.views);
					margin = margins;
					panel.width = size.0;
					// The dock owns its animation. Its Time and task surface must
					// use the same compositor policy as the strip on show and hide.
					let namespace = "zenosyne-task-popover";
					let namespace = if panel.commands.is_some() {
						panel.app.config.views.window_animation.namespace(namespace)
					} else {
						namespace
					};
					(anchor, size, 0, namespace.to_owned())
				} else if flash {
					(
						Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
						(0, 0),
						-1,
						"zenosyne-flash".to_owned(),
					)
				} else {
					panel.id = Some(id);
					panel.width = width;
					// With "All displays" this is the surface on the first,
					// and the others open alongside it.
					panel.wanted = panel.app.panel_outputs();
					panel.placed_on = panel.wanted.first().cloned().flatten();
					stale = std::mem::take(&mut panel.mirrors);
					panel.in_use = None;
					let side = panel
						.app
						.sidebar
						.as_ref()
						.map_or(Side::Left, |sidebar| sidebar.side);
					(
						anchor(side),
						(width, 0),
						exclusive_zone(&panel.app.config.views, width),
						"zenosyne-panel".to_owned(),
					)
				};
				panel.opening.insert(id, sender);
				let main = Some(id) == panel.id && !popover;
				let mirrors = if main {
					// Any left from before are closed rather than left behind.
					let stale = stale
						.into_iter()
						.map(|(mirror, _)| layer(mirror, LayerAction::RemoveWindow));
					let others: Vec<_> = panel.wanted.iter().skip(1).flatten().cloned().collect();
					let opened: Vec<_> = others
						.into_iter()
						.map(|output| open_mirror(panel, output))
						.collect();
					Task::batch(stale.chain(opened))
				} else {
					Task::none()
				};
				let open = layer(
					id,
					LayerAction::NewLayerShell {
						id,
						settings: NewLayerShellSettings {
							size: Some(size),
							// Ordinary editors stay above apps, below system UI
							// such as the screenshot selector and its dimming.
							layer: if flash || popover {
								Layer::Overlay
							} else {
								Layer::Top
							},
							anchor,
							exclusive_zone: Some(zone),
							margin: Some(margin),
							keyboard_interactivity: if flash {
								KeyboardInteractivity::None
							} else if editor_window
								|| (popover && showing(&panel.app) != Showing::Nothing)
							{
								KeyboardInteractivity::Exclusive
							} else {
								if popover {
									KeyboardInteractivity::None
								} else {
									KeyboardInteractivity::OnDemand
								}
							},
							// A flash covers the monitor in use. An editor goes
							// beside the panel surface in use, and everything
							// else with the panel, or beside the dock's strip.
							output_option: if flash {
								OutputOption::LastOutput
							} else if editor_window {
								beside_panel(panel)
							} else {
								output_option(panel)
							},
							// Popovers start with no input region, even before
							// their first configure/layout callback arrives.
							events_transparent: popover
								|| (flash
									&& panel
										.app
										.flash
										.as_ref()
										.is_some_and(|f| f.settings.passthrough)),
							namespace: Some(namespace),
						},
					},
				);
				open.chain(mirrors)
			}
			WindowAction::Close(id) if Some(id) == panel.id && !panel.mirrors.is_empty() => {
				// The panel's other surfaces go with it.
				let others: Vec<_> = panel
					.mirrors
					.drain(..)
					.map(|(mirror, _)| layer(mirror, LayerAction::RemoveWindow))
					.collect();
				let close = Action::<Infallible>::Window(WindowAction::Close(id));
				Task::batch(others).chain(iced_runtime::task::effect(close))
			}
			WindowAction::Resize(id, size) if panel.app.editor_window == Some(id) => {
				let margin = editor_window_margin(panel);
				layer(id, LayerAction::SizeChange((size.width.ceil() as u32, 0)))
					.chain(layer(id, LayerAction::MarginChange(margin)))
			}
			WindowAction::Resize(id, size) if Some(id) == panel.id => {
				if panel.app.task_creation_window {
					return Task::none();
				}
				let previous_width = panel.width;
				panel.width = size.width.round().max(1.0) as u32;
				// Height stays compositor-controlled between the top/bottom
				// anchors. Iced's transparent screen gutter is already part
				// of this width. Widget overlays never change it.
				let width = panel.width;
				let zone = exclusive_zone(&panel.app.config.views, width);
				// Its surfaces on other monitors are resized with it.
				let surfaces: Vec<_> = panel
					.surfaces()
					.map(|id| {
						let resize = layer(id, LayerAction::SizeChange((width, 0)));
						let reserve = layer(id, LayerAction::ExclusiveZoneChange(zone));
						// Release the old work area before shrinking the
						// surface. When growing, establish the larger surface
						// before reserving it.
						if width < previous_width {
							reserve.chain(resize)
						} else {
							resize.chain(reserve)
						}
					})
					.collect();
				// The overlay starts where the panel ends, so it moves with it.
				let follow = panel
					.app
					.editor_window
					.map(|id| layer(id, LayerAction::MarginChange(editor_window_margin(panel))))
					.unwrap_or_else(Task::none);
				Task::batch(surfaces).chain(follow)
			}
			WindowAction::GetMonitorSize(_, sender) => {
				// Like winit on Wayland: there is no global monitor geometry.
				let _ = sender.send(None);
				Task::none()
			}
			WindowAction::SetMinSize(..)
			| WindowAction::SetMaxSize(..)
			| WindowAction::SetLevel(..)
			| WindowAction::GainFocus(..)
			| WindowAction::EnableMousePassthrough(..) => Task::none(),
			action => iced_runtime::task::effect(Action::<Infallible>::Window(action)),
		},
		Message::Runtime(action) => forward(action),
		Message::Layer(_) => unreachable!("layer actions are consumed by the runtime"),
	}
}

fn forward(action: Action<app::Message>) -> Task<Message> {
	let action = match action {
		Action::Output(_) | Action::Window(_) => unreachable!(),
		Action::LoadFont { bytes, channel } => Action::LoadFont { bytes, channel },
		Action::Widget(operation) => Action::Widget(operation),
		Action::Clipboard(action) => Action::Clipboard(action),
		Action::System(action) => Action::System(action),
		Action::Image(action) => Action::Image(action),
		Action::Reload => Action::Reload,
		Action::Exit => Action::Exit,
	};
	iced_runtime::task::effect(action)
}

fn boot() -> (Panel, Task<Message>) {
	boot_surface(false)
}

fn boot_task_popover() -> (Panel, Task<Message>) {
	boot_surface(true)
}

fn boot_surface(popover: bool) -> (Panel, Task<Message>) {
	let (app, task) = if popover {
		app::boot_add_something()
	} else {
		app::boot_sidebar()
	};
	(
		Panel {
			app,
			id: None,
			width: 0,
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
			wanted: Vec::new(),
			in_use: None,
		},
		adapt(task),
	)
}

fn view(panel: &Panel, id: window::Id) -> Element<'_, Message> {
	if panel.probe == Some(id) {
		return iced::widget::Space::new().into();
	}
	crate::ui::controls::arrow_when_idle(app::view(&panel.app, id).map(Message::App))
}

fn subscription(panel: &Panel) -> Subscription<Message> {
	let poll = if panel.commands.is_some() {
		iced::time::every(std::time::Duration::from_millis(16)).map(|_| Message::PopoverPolled)
	} else {
		Subscription::none()
	};
	Subscription::batch([
		poll,
		app::subscription(&panel.app).map(Message::App),
		iced::event::listen_with(|event, _, id| match event {
			iced::Event::Window(window::Event::Opened { size, .. }) => {
				Some(Message::Opened(id, size))
			}
			iced::Event::Window(window::Event::Focused) => Some(Message::Focused(id)),
			iced::Event::Window(window::Event::Unfocused) => Some(Message::Unfocused(id)),
			iced::Event::Mouse(iced::mouse::Event::CursorEntered) => Some(Message::Entered(id)),
			_ => None,
		}),
	])
}

pub fn run() -> iced_layershell::Result {
	run_surface(false, None)
}

pub fn run_task_popover() -> iced_layershell::Result {
	run_surface(true, None)
}

type PopoverChannels = (
	std::sync::mpsc::Receiver<PopoverCommand>,
	smithay_client_toolkit::reexports::calloop::channel::Sender<
		Result<crate::calendar::Event, String>,
	>,
	ClockSignal,
);
fn run_surface(popover: bool, channels: Option<PopoverChannels>) -> iced_layershell::Result {
	let channels = std::sync::Mutex::new(channels);
	crate::fonts::install();
	iced_layershell::daemon(
		move || {
			let (mut panel, task) = if popover { boot_task_popover() } else { boot() };
			if let Some((rx, created, status)) = channels.lock().unwrap().take() {
				let _ = crate::inbox::update(&mut panel.app, crate::inbox::Action::Cancel);
				panel.commands = Some(rx);
				panel.created = Some(created);
				panel.status = Some(status);
			}
			(panel, task)
		},
		if popover {
			"zenosyne-task-popover"
		} else {
			"zenosyne-panel"
		},
		update,
		view,
	)
	.theme(|panel: &Panel, id| app::active_theme(&panel.app, id))
	.style(|_panel: &Panel, theme: &iced::Theme| {
		let mut style = iced::theme::default(theme);
		style.background_color = iced::Color::TRANSPARENT;
		style
	})
	.subscription(subscription)
	.settings(Settings {
		antialiasing: true,
		layer_settings: LayerShellSettings {
			start_mode: StartMode::Background,
			..Default::default()
		},
		..Default::default()
	})
	.run()
}

#[cfg(test)]
mod tests {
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
				let bounds = iced::Rectangle::new(
					iced::Point::new(0.0, 600.0),
					iced::Size::new(260.0, 200.0),
				);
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
		let card =
			iced::Rectangle::new(iced::Point::new(0.0, 180.0), iced::Size::new(440.0, 720.0));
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
				Message::Layer(LayerShellCustomActionWithId(
					Some(id),
					LayerAction::RemoveWindow,
				)) => Some(*id),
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
}

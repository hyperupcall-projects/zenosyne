//! The app's first state, its windows, and the socket other processes reach it by.

use super::*;

/// Opens the task editor as a layer-shell popover.
pub fn boot_add_something() -> (State, Task<Message>) {
	let mut state = boot_state();
	state.task_creation_window = true;
	state.errors.close();
	state.main_size = Size::new(480.0, 800.0);
	let edit = crate::inbox::update(&mut state, crate::inbox::Action::NewTask);
	let open = reopen_add_something(&state);
	(state, Task::batch([open, edit, system_theme_task()]))
}

/// Opens the dock's popover window, at boot and again whenever it moves to
/// the monitor of another of the dock's strips.
pub fn reopen_add_something(state: &State) -> Task<Message> {
	let (_id, open) = window::open(window::Settings {
		size: state.main_size,
		transparent: true,
		min_size: Some(MIN_SIZE),
		exit_on_close_request: true,
		..Default::default()
	});
	open.map(|v0| Message::System(SystemMessage::WindowOpened(v0)))
}

/// Opens the clock as the side panel: a separate, narrow instance pinned to one
/// screen edge and kept above other windows.
///
/// The width and edge come from the `panel.*` settings, and the width is also fixed by
/// the window's minimum and maximum so the compositor cannot stretch it. The
/// height is filled in once the monitor size is known, in [`Message::MonitorSized`].
///
/// Where the window lands is the compositor's call on Wayland, where a client
/// cannot dictate its own position; see scripts/README.md.
pub fn boot_sidebar() -> (State, Task<Message>) {
	let panel = panel::PanelConfig::load();

	let mut state = boot_state();
	state.sidebar = Some(Sidebar {
		width: panel.width as f32,
		side: panel.side,
	});

	state.panel_config = Some(panel.clone());
	// Known before the panel first opens, so it opens where its settings
	// say for these monitors.
	state.monitors = crate::monitors::list().unwrap_or_else(|error| {
		log::warn!("could not list the monitors: {error:#}");
		Vec::new()
	});
	state.reminders.active = true;
	state.slack.active = true;

	let (tx, rx) = mpsc::channel();
	state.panel_command_rx = Some(rx);
	let (inbox_tx, inbox_rx) = mpsc::channel();
	state.inbox_added_rx = Some(inbox_rx);
	let (wake, wakes) = iced::futures::channel::mpsc::unbounded();
	state.ipc_wake = Some(IpcWake::new(wakes));

	match crate::ipc::bind(crate::ipc::SIDEBAR) {
		Ok(listener) => {
			let visible = Arc::clone(&state.panel_visible);
			let focused = Arc::clone(&state.panel_focused);
			let day_window = Arc::clone(&state.panel_day_window);
			std::thread::Builder::new()
				.name("panel-ipc".into())
				.spawn(move || {
					let flags = PanelFlags { visible, focused };
					if let Err(error) =
						panel_ipc_listener(listener, tx, flags, day_window, inbox_tx, wake)
					{
						log::error!("panel IPC listener stopped: {error:#}");
					}
				})
				.expect("failed to spawn the panel IPC listener");
		}
		Err(error) => log::error!("panel IPC is unavailable: {error:#}"),
	}

	state.main_size = Size::new(
		state.calendar_width() + state.screen_margin_width(),
		PANEL_FILL,
	);
	let (_id, open) = window::open(sidebar_settings(&panel, &state.config.views));

	(
		state,
		Task::batch([
			open.map(|v0| Message::System(SystemMessage::WindowOpened(v0))),
			system_theme_task(),
		]),
	)
}

/// The height a panel asks for before the compositor clamps it.
///
/// A Wayland client cannot learn how tall the output is (iced's
/// `window::monitor_size` reports `None` here), so the panel asks for a strip
/// taller than any screen and lets the compositor fit it — KWin clamps a window
/// to the screen. Weekly also permits the compositor to clamp the width.
const PANEL_FILL: f32 = 10_000.0;

/// The window a panel instance opens with.
pub(super) fn sidebar_settings(
	panel: &panel::PanelConfig,
	views: &config::ViewSettings,
) -> window::Settings {
	let width = views.calendar_width(panel.width as f32) + views.margin() * 2.0;
	window::Settings {
		size: Size::new(width, PANEL_FILL),
		min_size: Some(Size::new(width, MIN_SIZE.height)),
		max_size: Some(Size::new(width, 100_000.0)),
		decorations: false,
		// Transparent gutters provide the screen margin even on Wayland,
		// where clients cannot position their own windows.
		transparent: true,
		level: window::Level::AlwaysOnTop,
		exit_on_close_request: true,
		icon: window_icon(),
		platform_specific: window_platform(),
		..Default::default()
	}
}

/// Builds the state that is read from disk at startup.
///
/// Shared by the task popover and the side panel, so both open on the same
/// config, the same cached days and the same running track. It deliberately
/// opens no window: the two callers want different ones.
fn boot_state() -> State {
	// The world clock's old time regions, and the Invisible calendar, become
	// timetables once. Before the settings and the clock are read, so both
	// come up already moved.
	if let Some(database) = crate::task_db::path() {
		zenosyne_core::timetables::migrate(&database);
	}
	let (config, problem) = Config::load_checked();
	let mut state = State::new(config, Catalog::load());
	state.config_error = problem;

	// Start sync only for the running app; hand-built test states stay offline.
	crate::database_sync::start();
	zenosyne_core::backups::start();

	// Days are kept under the XDG cache directory as well as in memory, so a
	// restart opens on what the last run saw rather than an empty grid. This
	// is deliberately not part of `State::new`: a state built by hand in a
	// test must not read or rewrite the user's cache.
	state.calendar.apply_task_colors(&state.config.calendar);
	let database = crate::task_db::path();
	state.calendar.restore(database.clone());
	state.notes.go_live(zenosyne_core::notes::directory());
	state.people.go_live(database.clone());
	state
		.people
		.keep_photos_in(zenosyne_core::people::photo::directory());
	let routes = state.config.travel.routes.clone();
	state.travel.seed(&routes);

	state.alarms.keep_in(database.clone());
	state.timekeeping.keep_in(database.clone());
	state.metrics.keep_in(database.clone());
	state.dashboards.keep_in(database.clone());
	state.me.keep_in(database.clone());
	state.habits.keep_in(database);
	errors::capture(&mut state);

	state
}

/// The desktop-file basename, `zenosyne.desktop`.
///
/// On Wayland the title-bar icon is not the pixmap passed to `set_window_icon`
/// (winit ignores that). KWin looks up this id, finds the desktop entry, and
/// paints `Icon=zenosyne`. An empty id leaves the generic Wayland logo, the
/// yellow W, in the corner while the dock still shows the hourglass.
pub(super) const APPLICATION_ID: &str = "zenosyne";

pub(super) fn window_platform() -> window::settings::PlatformSpecific {
	window::settings::PlatformSpecific {
		application_id: APPLICATION_ID.to_owned(),
		..Default::default()
	}
}

/// The window icon, embedded so it survives being installed anywhere.
///
/// A missing or unreadable icon is not worth failing a start over, so it is
/// logged and the window opens without one.
pub(super) fn window_icon() -> Option<window::Icon> {
	let data = include_bytes!("../../assets/noto-hourglass-done.png");

	match window::icon::from_file_data(data, None) {
		Ok(icon) => Some(icon),
		Err(error) => {
			log::warn!("could not load the window icon: {error}");
			None
		}
	}
}

pub(super) fn level(always_on_top: bool) -> window::Level {
	if always_on_top {
		window::Level::AlwaysOnTop
	} else {
		window::Level::Normal
	}
}

/// The width the clock opens at: two thirds of the monitor, but never so
/// narrow that the layout folds below the minimum it supports.
pub(super) fn launch_width(monitor_width: f32) -> f32 {
	(monitor_width * 2.0 / 3.0).max(MIN_SIZE.width)
}

/// What the panel IPC thread answers `status` and `focus-status` from.
pub(super) struct PanelFlags {
	pub(super) visible: Arc<AtomicBool>,
	pub(super) focused: Arc<AtomicBool>,
}

/// Listens on the panel IPC socket and forwards show/hide commands to the
/// main thread via `tx`. Runs in a background thread spawned by `boot_sidebar`.
/// Each thing it forwards is followed by a message on `wake`, which is what
/// gets the UI thread to read it.
pub(super) fn panel_ipc_listener(
	listener: UnixListener,
	tx: mpsc::Sender<PanelCommand>,
	PanelFlags { visible, focused }: PanelFlags,
	day_window: Arc<std::sync::Mutex<Option<crate::dock::model::DayWindow>>>,
	inbox: mpsc::Sender<calendar::Event>,
	wake: iced::futures::channel::mpsc::UnboundedSender<Message>,
) -> AnyhowResult<()> {
	log::info!("panel IPC socket listening");

	let command_for_ui = |command: PanelCommand| {
		if tx.send(command).is_ok() {
			let _ = wake.unbounded_send(Message::System(SystemMessage::PanelCommandPolled));
		}
	};
	crate::ipc::serve(listener, |command| {
		if command.starts_with('{') {
			let handled = crate::webextension::handle_ipc(command);
			if let Some(event) = handled.event
				&& inbox.send(event).is_ok()
			{
				let _ = wake.unbounded_send(Message::System(SystemMessage::InboxAddedPolled));
			}
			return handled.reply;
		}
		match command {
			"toggle-reservation" => {
				command_for_ui(PanelCommand::ToggleReservation);
				crate::ipc::OK.to_owned()
			}
			"show" => {
				// Answered from here rather than from the window, so that a
				// `status` straight afterwards is already right.
				visible.store(true, Ordering::Relaxed);
				command_for_ui(PanelCommand::Show);
				crate::ipc::OK.to_owned()
			}
			"hide" => {
				visible.store(false, Ordering::Relaxed);
				command_for_ui(PanelCommand::Hide);
				crate::ipc::OK.to_owned()
			}
			"status" if visible.load(Ordering::Relaxed) => crate::ipc::VISIBLE.to_owned(),
			"status" => crate::ipc::HIDDEN.to_owned(),
			crate::ipc::FOCUS => {
				command_for_ui(PanelCommand::Focus);
				crate::ipc::OK.to_owned()
			}
			crate::ipc::FOCUS_STATUS
				if visible.load(Ordering::Relaxed) && focused.load(Ordering::Relaxed) =>
			{
				crate::ipc::FOCUSED.to_owned()
			}
			crate::ipc::FOCUS_STATUS => crate::ipc::UNFOCUSED.to_owned(),
			crate::ipc::DAY_WINDOW => day_window
				.lock()
				.ok()
				.and_then(|window| *window)
				.map(crate::dock::model::DayWindow::to_reply)
				.unwrap_or_default(),
			other => {
				log::warn!("unknown panel IPC command: {other:?}");
				String::new()
			}
		}
	})
}

/// The receiving end of the sidebar's IPC wake-ups, as a subscription.
///
/// It hashes by identity, so the subscription made from it lives as long as
/// the panel and its receiver is taken once, when that subscription starts.
#[derive(Clone)]
pub struct IpcWake(
	Arc<std::sync::Mutex<Option<iced::futures::channel::mpsc::UnboundedReceiver<Message>>>>,
);

impl IpcWake {
	pub fn new(receiver: iced::futures::channel::mpsc::UnboundedReceiver<Message>) -> Self {
		Self(Arc::new(std::sync::Mutex::new(Some(receiver))))
	}

	pub(super) fn messages(&self) -> impl iced::futures::Stream<Item = Message> + use<> {
		use iced::futures::StreamExt;
		let receiver = self.0.lock().ok().and_then(|mut receiver| receiver.take());
		iced::futures::stream::iter(receiver).flatten()
	}
}

impl std::hash::Hash for IpcWake {
	fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
		std::ptr::hash(Arc::as_ptr(&self.0), state);
	}
}

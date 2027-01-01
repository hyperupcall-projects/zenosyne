//! The dock: a thin always-visible strip of today, pinned to a screen edge.
//!
//! The strip is a `zwlr_layer_shell_v1` surface, which is what lets it hug the
//! edge with no left margin, stay above other windows, and be exactly as wide
//! as asked. It shows only the first column of the day view (the highest
//! priority thing at each moment) as coloured spans on the day view's own
//! background, with a red line for "right now". Hovering a span opens a card
//! beside the strip, level with the span.
//!
//! A small button at the start of the strip brings back the window the dock
//! replaced (see [`launch`]). Under it is the clock's button: hovering it shows
//! the clock's condensed view beside the strip, which can be pinned to stay,
//! and clicking it opens the clock's popup (see [`crate::timekeeping`]). Both
//! are drawn by the same popover the plus uses. The plus at the opposite end
//! opens a list beside
//! the strip of the ways to add, manually or from multimedia, and choosing one
//! opens the shared task editor there. Each button is ruled off from the day.
//!
//! Between the two buttons the strip shows the whole day, or, with "Match the
//! side panel's hours" on, only the hours the side panel's grid was showing at
//! its zoom and scroll (see [`model::DayWindow`]).
//!
//! The surface is wider than the strip, to leave room for that card. Only the
//! strip accepts input; hover cards leave the rest of the surface click-through.
//!
//! Where events overlap, the strip shows all of them as diagonal stripes.
//! Hovering there outlines the event on top and the overlap, and the card
//! names every event in it; clicking pins the card, whose tabs (or, for many
//! events, dropdown) then switch between them.
//!
//! The wheel scrolls the strip through the day, and with Ctrl held zooms it.
//! A surface is only told about Ctrl while it has the keyboard, which the dock
//! takes when it is clicked.
//!
//! Layer shell is supported by KDE Plasma, Sway, Hyprland, niri and COSMIC. It
//! is not available on GNOME.

pub mod animation;
pub mod config;
pub mod launch;
pub mod model;
pub mod render;

use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A rectangle of the input region, in whole logical pixels.
type RegionRect = (i32, i32, i32, i32);

use anyhow::{Context, Result, anyhow};
use chrono::NaiveDate;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{
	EventLoop, LoopHandle, RegistrationToken, channel,
};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
	wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{
	KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::pointer::{
	AxisScroll, PointerEvent, PointerEventKind, PointerHandler,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
	Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
	LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};

use crate::calendar::{self, Snapshot, Store};
use crate::config::{CalendarSettings, Config, DockSide};
use crate::ipc;
use crate::theme::Catalog;

use crate::panel::layer::{ClockCommand, ClockStatus};
use render::{ClockButton, Control, Layout, Palette, PixelRect, Renderer, Scene};
use tiny_skia::Pixmap;

/// Linux evdev code of the left mouse button, which is what Wayland reports.
const BTN_LEFT: u32 = 0x110;

/// How often the fade-in is redrawn, about 60 frames a second.
const FADE_STEP: Duration = Duration::from_millis(16);

/// How often the "now" line moves and the day rolls over.
const TICK: Duration = Duration::from_secs(30);

/// How much closer one notch of Ctrl+wheel zooms.
const ZOOM_PER_NOTCH: f32 = 1.2;

/// How much of the window one notch of the wheel scrolls by.
const PAN_PER_NOTCH: f32 = 0.1;

/// How far a touchpad travels for the equivalent of one notch, in logical
/// pixels: what compositors report for a notch of a wheel.
const PIXELS_PER_NOTCH: f32 = 15.0;

/// Runs the dock until its surface is closed or it is told to hide.
pub fn run() -> Result<()> {
	crate::database_sync::start();

	anyhow::ensure!(!ipc::is_visible(ipc::DOCK), "the dock is already running");

	let app_config = Config::load();
	let dock_config = config::DockConfig::load(&app_config.views);
	log::info!(
		"dock starting (side={:?}, width={}px)",
		dock_config.side,
		dock_config.width
	);

	let connection = Connection::connect_to_env().context("no Wayland compositor to connect to")?;
	let (globals, event_queue) = registry_queue_init(&connection)?;
	let qh = event_queue.handle();

	let compositor = CompositorState::bind(&globals, &qh).context("wl_compositor is missing")?;
	let layer_shell = LayerShell::bind(&globals, &qh)
		.context("this compositor has no wlr-layer-shell, so it cannot host the dock (GNOME?)")?;
	let shm = Shm::bind(&globals, &qh).context("wl_shm is missing")?;

	let theme = Catalog::load()
		.resolve_hue(&app_config.appearance.theme, app_config.appearance.hue)
		.theme
		.clone();

	let day_start_hour = app_config.calendar.day_start_hour();
	let mut store = Store::new(day_start_hour);
	store.apply_task_colors(&app_config.calendar);
	store.restore(crate::task_db::path());
	let today = calendar::day_at(crate::clock::now(), day_start_hour);
	store.set_day(today, today);

	let mut event_loop: EventLoop<Dock> = EventLoop::try_new()?;
	let handle = event_loop.handle();

	// Settings can be edited in the regular app, or on another device, while
	// the dock is visible.
	let (config_tx, config_rx) = channel::channel::<Config>();
	if let Err(error) = crate::config::spawn_watcher(move |config| config_tx.send(config).is_ok()) {
		log::warn!("live dock settings unavailable: {error}");
	}
	handle
		.insert_source(config_rx, |event, _, dock| {
			if let channel::Event::Msg(config) = event {
				let updated = dock.config.clone().with_views(&config.views);
				if updated != dock.config {
					let follow_changed = updated.follows_panel != dock.config.follows_panel;
					dock.config = updated;
					for strip in &mut dock.strips {
						configure_layer(&strip.layer, &dock.config);
						strip.regions_for = None;
					}
					if follow_changed {
						dock.window = day_window(&dock.config);
						dock.refresh_segments();
					}
					dock.draw();
				}
				let monitors = dock.app_config.views.monitors(dock.setup().as_deref());
				dock.app_config.views = config.views;
				if dock.app_config.views.monitors(dock.setup().as_deref()).dock != monitors.dock {
					dock.place_strips(None);
				}
				if dock.app_config.appearance.time_format != config.appearance.time_format {
					dock.app_config.appearance.time_format = config.appearance.time_format;
					dock.refresh_segments();
					dock.draw();
				}
			}
		})
		.map_err(|error| anyhow!("could not watch dock reservation settings: {error}"))?;

	// Tasks added over IPC appear without waiting for the next sync.
	let (created_tx, created_rx) = channel::channel::<Result<calendar::Event, String>>();

	// Listening only now means the shortcut daemon can take an answer to mean
	// the strip is really going to appear.
	let (hide_tx, hide_rx) = channel::channel::<()>();
	spawn_ipc(hide_tx, created_tx.clone())?;
	handle
		.insert_source(hide_rx, |event, _, dock| {
			if let channel::Event::Msg(()) = event {
				dock.request_exit();
			}
		})
		.map_err(|error| anyhow!("could not listen for the hide command: {error}"))?;

	let (snapshots_tx, snapshots_rx) = channel::channel::<Result<Snapshot, String>>();
	let wake = store
		.is_signed_in()
		.then(|| spawn_sync(&app_config, snapshots_tx));

	handle
		.insert_source(created_rx, |event, _, dock| {
			if let channel::Event::Msg(result) = event {
				match result {
					Ok(event) => {
						dock.store.add_event(event);
						if let Some(wake) = &dock.wake {
							let _ = wake.send(());
						}
					}
					Err(error) => log::warn!("could not create task: {error}"),
				}
				dock.draw();
			}
		})
		.map_err(|error| anyhow!("could not listen for new tasks: {error}"))?;

	// The popover says what the clock button should show.
	let (clock_tx, clock_rx) = channel::channel::<ClockStatus>();
	handle
		.insert_source(clock_rx, |event, _, dock| {
			if let channel::Event::Msg(status) = event
				&& status != dock.clock_status
			{
				dock.clock_status = status;
				dock.draw();
			}
		})
		.map_err(|error| anyhow!("could not listen to the clock: {error}"))?;

	let pool = SlotPool::new(4096, &shm).context("could not allocate shared memory")?;
	let mut event_queue = event_queue;
	let mut dock = Dock {
		loop_handle: handle.clone(),
		registry_state: RegistryState::new(&globals),
		seat_state: SeatState::new(&globals, &qh),
		output_state: OutputState::new(&globals, &qh),
		shm,
		compositor,
		layer_shell,
		qh: qh.clone(),
		strips: Vec::new(),
		placing: false,
		pool,
		pointer: None,
		keyboard: None,
		task_editor: crate::panel::layer::spawn_task_popover(created_tx.clone(), clock_tx)?,
		clock_status: ClockStatus::default(),
		window: day_window(&dock_config),
		config: dock_config,
		app_config,
		palette: Palette::from_theme(&theme),
		store,
		segments: Vec::new(),
		overlaps: Vec::new(),
		day: today,
		fonts: Renderer::with_warmup(render::warm_up_text()),
		ctrl: false,
		wake,
		closing: false,
		exit: false,
		noting: None,
		output_order: crate::monitors::OutputOrder::bind(&globals, &qh),
	};
	dock.refresh_segments();

	// The monitors are announced, then described, before a strip is put on
	// any of them.
	event_queue.roundtrip(&mut dock)?;
	event_queue.roundtrip(&mut dock)?;
	dock.placing = true;
	dock.place_strips(None);
	dock.note_setup();

	WaylandSource::new(connection, event_queue)
		.insert(handle.clone())
		.map_err(|error| anyhow!("could not watch the Wayland socket: {error}"))?;
	handle
		.insert_source(Timer::from_duration(TICK), |_, _, dock| {
			dock.tick();
			TimeoutAction::ToDuration(TICK)
		})
		.map_err(|error| anyhow!("could not start the clock: {error}"))?;
	handle
		.insert_source(snapshots_rx, |event, _, dock| {
			if let channel::Event::Msg(result) = event {
				dock.synced(result);
			}
		})
		.map_err(|error| anyhow!("could not listen for syncs: {error}"))?;

	// The socket file is left behind on purpose: a dock started straight
	// after this one was hidden has already replaced it, and an unanswered
	// socket reads as "not running".
	while !dock.exit {
		// The fade has no frame callback to pace it, so the loop wakes itself.
		let fading = dock.strips.iter().any(|strip| strip.fading);
		event_loop.dispatch(fading.then_some(FADE_STEP), &mut dock)?;
		for index in 0..dock.strips.len() {
			if dock.strips[index].fading {
				dock.draw_strip(index);
			}
		}
		// Quitting waits for every strip to have faded out.
		if dock.closing && !dock.strips.iter().any(|strip| strip.fading) {
			dock.exit = true;
		}
	}

	Ok(())
}

fn configure_layer(layer: &LayerSurface, config: &config::DockConfig) {
	let (anchor, margins) = match config.side {
		DockSide::Left => (
			Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
			(
				config.screen_margin as i32,
				0,
				config.screen_margin as i32,
				config.left_margin as i32,
			),
		),
		DockSide::Right => (
			Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
			(
				config.screen_margin as i32,
				config.right_margin as i32,
				config.screen_margin as i32,
				0,
			),
		),
		DockSide::Top => (
			Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
			(0, config.right_margin as i32, 0, config.left_margin as i32),
		),
		DockSide::Bottom => (
			Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
			(0, config.right_margin as i32, 0, config.left_margin as i32),
		),
	};
	layer.set_anchor(anchor);
	layer.set_margin(margins.0, margins.1, margins.2, margins.3);
	layer.set_exclusive_zone(config.exclusive_zone());
	// A zero asks the compositor to stretch between the anchors along that
	// axis, so only the strip's fixed size is set.
	if config.side.is_vertical() {
		layer.set_size(config.surface_width(), 0);
	} else {
		layer.set_size(0, config.surface_height());
	}
	layer.commit();
}

/// The stretch of the day the strip shows: the hours the side panel's grid
/// shows when the dock is set to match it, and otherwise the whole day.
///
/// A panel that is hidden keeps running, so it can still be asked. With no
/// panel to ask, or none that has laid out its grid, the whole day shows.
fn day_window(config: &config::DockConfig) -> model::DayWindow {
	if !config.follows_panel {
		return model::DayWindow::WHOLE_DAY;
	}
	match ipc::request(ipc::SIDEBAR, ipc::DAY_WINDOW) {
		Ok(reply) => model::DayWindow::parse(&reply).unwrap_or_else(|| {
			log::info!("the side panel has no hours to match yet; showing the whole day");
			model::DayWindow::WHOLE_DAY
		}),
		Err(error) => {
			log::info!("no side panel to match ({error:#}); showing the whole day");
			model::DayWindow::WHOLE_DAY
		}
	}
}

/// Answers the shortcut daemon (`status`, `hide`) and the browser extension or
/// Slack app (a JSON inbox request).
fn spawn_ipc(
	hide: channel::Sender<()>,
	created: channel::Sender<Result<calendar::Event, String>>,
) -> Result<()> {
	let listener = ipc::bind(ipc::DOCK)?;
	let closing = std::sync::atomic::AtomicBool::new(false);

	std::thread::Builder::new()
		.name("dock-ipc".into())
		.spawn(move || {
			let result = ipc::serve(listener, |command| {
				if command.starts_with('{') {
					let handled = crate::webextension::handle_ipc(command);
					if let Some(event) = handled.event {
						let _ = created.send(Ok(event));
					}
					return handled.reply;
				}
				match command {
					"toggle-reservation" => {
						match Config::update_stored(|config| {
							config.views.dock_reserve_space = !config.views.dock_reserve_space;
						}) {
							Ok(()) => ipc::OK.to_owned(),
							Err(error) => {
								log::error!("could not save dock reservation: {error}");
								"error".to_owned()
							}
						}
					}
					"hide" => {
						closing.store(true, std::sync::atomic::Ordering::Relaxed);
						let _ = hide.send(());
						ipc::OK.to_owned()
					}
					"status" if closing.load(std::sync::atomic::Ordering::Relaxed) => {
						ipc::HIDDEN.to_owned()
					}
					"status" => ipc::VISIBLE.to_owned(),
					other => {
						log::warn!("unknown dock command: {other:?}");
						String::new()
					}
				}
			});
			if let Err(error) = result {
				log::error!("dock IPC listener stopped: {error:#}");
			}
		})
		.context("failed to spawn the dock IPC listener")?;
	Ok(())
}

/// Syncs today in the background, on the app's own cadence, and again whenever
/// woken (the day rolled over). The returned sender is that wake-up.
fn spawn_sync(
	config: &Config,
	results: channel::Sender<Result<Snapshot, String>>,
) -> mpsc::Sender<()> {
	let (wake, woken) = mpsc::channel::<()>();
	let calendar = config.calendar.clone();

	std::thread::Builder::new()
		.name("dock-sync".into())
		.spawn(move || {
			let hour = calendar.day_start_hour();

			loop {
				let day = calendar::day_at(crate::clock::now(), hour);
				let result = calendar::sync_day(
					&calendar::GoogleClient::from_settings(&calendar),
					day,
					hour,
					calendar.app_calendar.as_deref(),
				);
				if results.send(result).is_err() {
					break;
				}
				if let Err(mpsc::RecvTimeoutError::Disconnected) =
					woken.recv_timeout(CalendarSettings::REFRESH_EVERY)
				{
					break;
				}
			}
		})
		.expect("failed to spawn the dock sync thread");

	wake
}

/// A shared-memory buffer, and the parts of the pixmap it has yet to be given.
struct Frame {
	buffer: Buffer,
	stale: Vec<PixelRect>,
}

/// How many pending patches a frame keeps before it just takes everything.
const MAX_STALE_PATCHES: usize = 16;

/// Wheel or touchpad movement over the strip, positive toward the end of the
/// day.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scroll {
	/// Notches of a wheel.
	notches: f32,
	/// Travel of a touchpad, in logical pixels.
	pixels: f32,
	/// Where the pointer was, last.
	position: (f64, f64),
}

impl Scroll {
	/// The movement along whichever axis moved most.
	fn new(horizontal: &AxisScroll, vertical: &AxisScroll, position: (f64, f64)) -> Option<Self> {
		let axis = if horizontal.absolute.abs() > vertical.absolute.abs() {
			horizontal
		} else {
			vertical
		};
		let (notches, pixels) = if axis.value120 != 0 {
			(axis.value120 as f32 / 120.0, 0.0)
		} else if axis.discrete != 0 {
			(axis.discrete as f32, 0.0)
		} else {
			(0.0, axis.absolute as f32)
		};
		(notches != 0.0 || pixels != 0.0).then_some(Self {
			notches,
			pixels,
			position,
		})
	}

	/// How the strip's window changes: zoomed about the pointer with
	/// `zoom`, scrolled otherwise.
	fn applied_to(self, window: model::DayWindow, layout: &Layout, zoom: bool) -> model::DayWindow {
		if zoom {
			// Turning the wheel away zooms in, as in the side panel.
			let notches = self.notches + self.pixels / PIXELS_PER_NOTCH;
			let anchor = layout
				.minute_at(self.position.0, self.position.1)
				.unwrap_or((window.start_min + window.end_min) / 2.0);
			window.zoomed(ZOOM_PER_NOTCH.powf(-notches), anchor)
		} else {
			let minutes = self.notches * PAN_PER_NOTCH * window.length()
				+ self.pixels * layout.minutes_per_pixel();
			window.panned(minutes)
		}
	}
}

/// The strip on one monitor, and what the pointer is doing over it.
struct Strip {
	layer: LayerSurface,
	/// The monitor it was put on, or `None` when that was left to the
	/// compositor.
	output: Option<wl_output::WlOutput>,
	/// The monitor the compositor last said it is on.
	entered: Option<wl_output::WlOutput>,
	/// The configured logical size, once the compositor has sent one.
	size: Option<(u32, u32)>,
	scale: i32,
	renderer: Renderer,
	/// Kept between frames, so each one only repaints what changed.
	pixmap: Option<Pixmap>,
	/// Shared-memory buffers the pixmap is copied into. The compositor holds
	/// one while the next is filled, so there are normally two.
	frames: Vec<Frame>,
	/// The layout and card controls the input region was last set for.
	regions_for: Option<(Layout, Vec<RegionRect>)>,
	opening: animation::Opening,
	/// Whether a fade is still running, so the loop keeps drawing.
	fading: bool,

	hovered: Option<usize>,
	/// The overlap under the pointer, if it is over one.
	hovered_overlap: Option<usize>,
	/// The segment whose full card a click left open.
	pinned: Option<usize>,
	/// The overlap that click landed in, whose events the card switches
	/// between.
	pinned_overlap: Option<usize>,
	button_hovered: bool,
	add_hovered: bool,
	/// Whether the pointer is on the clock button.
	clock_hovered: bool,
	/// The pinned card's control under the pointer.
	hovered_control: Option<Control>,
	pointer_position: Option<(f64, f64)>,
}

impl Strip {
	fn layout(&self, config: &config::DockConfig, window: model::DayWindow) -> Option<Layout> {
		let (width, height) = self.size?;
		Some(Layout::new(config, width, height, self.scale as u32).with_window(window))
	}
}

struct Dock {
	loop_handle: LoopHandle<'static, Dock>,
	registry_state: RegistryState,
	seat_state: SeatState,
	output_state: OutputState,
	shm: Shm,
	compositor: CompositorState,
	layer_shell: LayerShell,
	qh: QueueHandle<Dock>,
	/// One per monitor the dock is on.
	strips: Vec<Strip>,
	/// Whether the monitors are known, so strips can be put on them.
	placing: bool,
	pool: SlotPool,
	pointer: Option<wl_pointer::WlPointer>,
	keyboard: Option<wl_keyboard::WlKeyboard>,
	task_editor: crate::panel::layer::TaskPopover,
	/// What the popover last said about the clock.
	clock_status: ClockStatus,

	config: config::DockConfig,
	app_config: Config,
	palette: Palette,
	store: Store,
	segments: Vec<model::Segment>,
	/// Where the segments overlap.
	overlaps: Vec<model::Overlap>,
	day: NaiveDate,
	/// The stretch of the day laid out along every strip.
	window: model::DayWindow,

	/// Draws nothing itself: the strips' renderers share its fonts.
	fonts: Renderer,
	/// Whether Ctrl is held, as last told while the dock had the keyboard.
	ctrl: bool,
	wake: Option<mpsc::Sender<()>>,
	/// Whether the strips are fading out so the dock can quit.
	closing: bool,
	exit: bool,
	/// Waits for the monitors to settle after a change, to note them then.
	noting: Option<RegistrationToken>,
	/// Which monitor is the primary display.
	output_order: crate::monitors::OutputOrder,
}

impl Dock {
	fn layout(&self, index: usize) -> Option<Layout> {
		self.strips.get(index)?.layout(&self.config, self.window)
	}

	fn strip_on(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
		self.strips
			.iter()
			.position(|strip| strip.layer.wl_surface() == surface)
	}

	/// The monitors connected, but for `gone`, a monitor being disconnected,
	/// which is still listed while that is announced.
	fn outputs(
		&self,
		gone: Option<&wl_output::WlOutput>,
	) -> Vec<(wl_output::WlOutput, Option<crate::monitors::Monitor>)> {
		self.output_state
			.outputs()
			.filter(|output| Some(output) != gone)
			.map(|output| {
				let monitor = self.output_state.info(&output).and_then(|info| {
					let name = info.name.clone()?;
					Some(crate::monitors::monitor(name, &info))
				});
				(output, monitor)
			})
			.collect()
	}

	/// What the "Multimonitor" choices for the monitors connected now are
	/// saved under.
	fn setup(&self) -> Option<String> {
		let monitors: Vec<_> = self
			.outputs(None)
			.into_iter()
			.filter_map(|(_, monitor)| monitor)
			.collect();
		crate::monitors::setup(&monitors)
	}

	/// Puts a strip on every monitor that should have one, and takes it off
	/// those that should not. `gone` is a monitor being disconnected, which
	/// is still listed while that is announced.
	fn place_strips(&mut self, gone: Option<&wl_output::WlOutput>) {
		if !self.placing || self.closing {
			return;
		}
		let outputs = self.outputs(gone);
		let monitors: Vec<_> = outputs
			.iter()
			.filter_map(|(_, monitor)| monitor.clone())
			.collect();
		let setup = crate::monitors::setup(&monitors);
		let choice = self.app_config.views.monitors(setup.as_deref()).dock;
		let named: Vec<_> = outputs
			.into_iter()
			.map(|(output, monitor)| (output, monitor.map(|monitor| monitor.name)))
			.collect();
		let wanted = crate::monitors::placements(&choice, &named, self.output_order.primary());
		self.strips.retain(|strip| wanted.contains(&strip.output));
		for output in wanted {
			if !self.strips.iter().any(|strip| strip.output == output) {
				self.add_strip(output);
			}
		}
	}

	fn add_strip(&mut self, output: Option<wl_output::WlOutput>) {
		let surface = self.compositor.create_surface(&self.qh);
		let layer = self.layer_shell.create_layer_surface(
			&self.qh,
			surface,
			Layer::Top,
			Some(self.config.animation.namespace("zenosyne-dock")),
			output.as_ref(),
		);
		// Clicking the dock gives it the keyboard, which is how it hears
		// whether Ctrl is held for zooming with the wheel.
		layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
		configure_layer(&layer, &self.config);
		self.strips.push(Strip {
			layer,
			output,
			entered: None,
			size: None,
			scale: 1,
			renderer: self.fonts.sibling(),
			pixmap: None,
			frames: Vec::new(),
			regions_for: None,
			opening: animation::Opening::new(self.config.animation, self.config.fade_duration_ms),
			fading: false,
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			button_hovered: false,
			add_hovered: false,
			clock_hovered: false,
			hovered_control: None,
			pointer_position: None,
		});
	}

	/// Notes the monitors connected once they have settled, so the
	/// "Multimonitor" choices are kept for each set of them (see
	/// [`crate::config::ViewSettings::monitors_connected`]).
	fn note_setup_soon(&mut self) {
		if let Some(token) = self.noting.take() {
			self.loop_handle.remove(token);
		}
		let settled = Timer::from_duration(crate::monitors::SETTLE);
		match self.loop_handle.insert_source(settled, |_, _, dock| {
			dock.noting = None;
			dock.note_setup();
			TimeoutAction::Drop
		}) {
			Ok(token) => self.noting = Some(token),
			Err(error) => log::warn!("could not wait for the monitors to settle: {error}"),
		}
	}

	fn note_setup(&mut self) {
		let Some(setup) = self.setup() else {
			return;
		};
		// Noted here as well, so a set is saved once even before the saved
		// settings come back.
		if !self.app_config.views.monitors_connected(&setup) {
			return;
		}
		let saving = std::thread::Builder::new()
			.name("dock-monitors".into())
			.spawn(move || {
				if let Err(error) = Config::update_stored(|config| {
					config.views.monitors_connected(&setup);
				}) {
					log::warn!("could not save the monitors connected: {error}");
				}
			});
		if let Err(error) = saving {
			log::warn!("could not save the monitors connected: {error}");
		}
	}

	/// The name of the monitor a strip is on, so the popover can open beside
	/// it. With one monitor there is nowhere else for it to be, so nothing.
	fn monitor_of(&self, index: usize) -> Option<String> {
		self.output_state.outputs().nth(1)?;
		let strip = self.strips.get(index)?;
		let output = strip.entered.as_ref().or(strip.output.as_ref())?;
		self.output_state.info(output)?.name
	}

	fn refresh_segments(&mut self) {
		// A pinned card follows its segment, or goes if the segment is gone,
		// and keeps its tabs while the overlap it came from is still there.
		let pins: Vec<_> = self
			.strips
			.iter()
			.map(|strip| {
				let pinned = strip
					.pinned
					.and_then(|index| self.segments.get(index))
					.map(|segment| segment.id.clone());
				let overlap = strip
					.pinned_overlap
					.and_then(|index| self.overlaps.get(index))
					.map(|overlap| (overlap.start_min, overlap.end_min));
				(pinned, overlap)
			})
			.collect();
		self.segments = model::segments(
			&self.store,
			&self.app_config.calendar,
			self.day,
			self.app_config.appearance.time_format,
		);
		self.overlaps = model::overlaps(&self.segments);
		for (index, (pinned, pinned_overlap)) in pins.into_iter().enumerate() {
			let pinned =
				pinned.and_then(|id| self.segments.iter().position(|segment| segment.id == id));
			let pinned_overlap = match (pinned, pinned_overlap) {
				(Some(pinned), Some((start, end))) => self.overlaps.iter().position(|overlap| {
					(overlap.start_min, overlap.end_min) == (start, end)
						&& overlap.members.contains(&pinned)
				}),
				_ => None,
			};
			let hovered = match (self.layout(index), self.strips[index].pointer_position) {
				(Some(layout), Some((x, y))) => self.hover_at(&layout, x, y),
				_ => (None, None),
			};
			let strip = &mut self.strips[index];
			strip.pinned = pinned;
			strip.pinned_overlap = pinned_overlap;
			(strip.hovered, strip.hovered_overlap) = hovered;
		}
	}

	/// The segment and overlap under a pointer position. Over an overlap the
	/// segment is the one on top there.
	fn hover_at(&self, layout: &Layout, x: f64, y: f64) -> (Option<usize>, Option<usize>) {
		let hovered = layout.hit(&self.segments, x, y);
		let overlap = hovered.and_then(|_| layout.hit_overlap(&self.overlaps, x, y));
		match overlap.and_then(|index| self.overlaps.get(index)?.members.first()) {
			Some(&top) => (Some(top), overlap),
			None => (hovered, None),
		}
	}

	/// Quits, fading every strip out first when the dock fades in.
	fn request_exit(&mut self) {
		let now = Instant::now();
		let mut fading = false;
		for strip in &mut self.strips {
			if strip.size.is_some() && strip.opening.begin_close(now) {
				strip.fading = true;
				fading = true;
			}
		}
		if fading {
			self.closing = true;
		} else {
			self.exit = true;
		}
	}

	/// Shows the side panel, then quits.
	fn go_back(&mut self) {
		match launch::close_dock() {
			Ok(()) => self.request_exit(),
			Err(error) => log::error!("could not leave the dock: {error:#}"),
		}
	}

	/// Moves the "now" line, and follows the clock into a new day.
	fn tick(&mut self) {
		let today = calendar::day_at(
			crate::clock::now(),
			self.app_config.calendar.day_start_hour(),
		);
		if today != self.day {
			self.store.set_day(today, today);
			self.day = today;
			if let Some(wake) = &self.wake {
				let _ = wake.send(());
			}
			self.refresh_segments();
		}
		self.draw();
	}

	fn synced(&mut self, result: Result<Snapshot, String>) {
		match result {
			Ok(snapshot) if snapshot.day == self.day => {
				self.store.apply_snapshot(snapshot);
				self.store.apply_task_colors(&self.app_config.calendar);
				self.refresh_segments();
				self.draw();
			}
			Ok(_) => {}
			Err(error) => log::warn!("dock sync failed: {error}"),
		}
	}

	/// Draws every strip.
	fn draw(&mut self) {
		for index in 0..self.strips.len() {
			self.draw_strip(index);
		}
	}

	fn draw_strip(&mut self, index: usize) {
		let Some(layout) = self.layout(index) else {
			return;
		};
		let Self {
			strips,
			pool,
			compositor,
			segments,
			overlaps,
			config,
			app_config,
			palette,
			clock_status,
			day,
			..
		} = self;
		let strip = &mut strips[index];
		let (width, height) = layout.pixel_size();
		let resized =
			!matches!(&strip.pixmap, Some(p) if p.width() == width && p.height() == height);
		if resized {
			strip.pixmap = Pixmap::new(width, height);
		}
		let Some(pixmap) = strip.pixmap.as_mut() else {
			return;
		};

		let now = model::now_minute(crate::clock::now(), *day, &app_config.calendar);
		let scene = Scene {
			segments,
			overlaps,
			now_minute: now,
			hovered: strip.hovered,
			hovered_overlap: strip.hovered_overlap,
			pinned: strip.pinned,
			pinned_overlap: strip.pinned_overlap,
			day_offset_min: app_config.calendar.day_end_minutes(),
			hour_lines: config.hour_lines,
			button_hovered: strip.button_hovered,
			add_hovered: strip.add_hovered,
			clock: ClockButton {
				hovered: strip.clock_hovered,
				pinned: clock_status.pinned,
				active: clock_status.active || clock_status.ringing,
			},
			hovered_control: strip.hovered_control,
			back_label: "Open the side panel",
			side: config.side,
			palette: *palette,
		};
		let damage = strip.renderer.paint(&layout, &scene, pixmap);

		let whole = PixelRect {
			x: 0,
			y: 0,
			width: width as i32,
			height: height as i32,
		};
		if resized {
			strip.frames.clear();
		}
		for frame in &mut strip.frames {
			frame.stale.extend_from_slice(&damage);
			if frame.stale.len() > MAX_STALE_PATCHES {
				frame.stale = vec![whole];
			}
		}

		let free = strip
			.frames
			.iter()
			.position(|frame| frame.buffer.canvas(pool).is_some());
		let frame_index = match free {
			Some(index) => index,
			None => {
				let Ok((buffer, _)) = pool.create_buffer(
					width as i32,
					height as i32,
					width as i32 * 4,
					wl_shm::Format::Argb8888,
				) else {
					log::warn!("could not allocate a frame");
					return;
				};
				strip.frames.push(Frame {
					buffer,
					stale: vec![whole],
				});
				strip.frames.len() - 1
			}
		};

		let (opacity, fading) = strip.opening.sample(Instant::now());
		let was_fading = std::mem::replace(&mut strip.fading, fading);

		let frame = &mut strip.frames[frame_index];
		let Some(canvas) = frame.buffer.canvas(pool) else {
			return;
		};
		if fading {
			// A faded buffer can't be patched later, so it is rewritten whole
			// now and again on its next use.
			render::copy_patch(pixmap, canvas, whole);
			animation::apply_opacity(canvas, opacity);
			frame.stale = vec![whole];
		} else {
			for patch in frame.stale.drain(..) {
				render::copy_patch(pixmap, canvas, patch);
			}
		}
		let buffer = &frame.buffer;

		let surface = strip.layer.wl_surface();
		surface.set_buffer_scale(strip.scale);
		if resized || fading || was_fading {
			surface.damage_buffer(0, 0, whole.width, whole.height);
		} else {
			for patch in &damage {
				surface.damage_buffer(patch.x, patch.y, patch.width, patch.height);
			}
		}

		// A pinned card's controls take clicks too. They are rounded outward
		// so their edges are never click-through.
		let control_keys: Vec<RegionRect> = strip
			.renderer
			.controls()
			.iter()
			.map(|&(_, (cx, cy, cw, ch))| {
				let (left, top) = (cx.floor() as i32, cy.floor() as i32);
				(
					left,
					top,
					(cx + cw).ceil() as i32 - left,
					(cy + ch).ceil() as i32 - top,
				)
			})
			.collect();
		// The strip and the card's controls accept input. Scrolling the day
		// does not move them.
		let regions = (
			layout.with_window(model::DayWindow::WHOLE_DAY),
			control_keys,
		);
		if strip.regions_for.as_ref() != Some(&regions) {
			let (x, y, w, h) = layout.strip_rect();
			if let Ok(region) = Region::new(&*compositor) {
				region.add(x as i32, y as i32, w as i32, h as i32);
				for &(cx, cy, cw, ch) in &regions.1 {
					region.add(cx, cy, cw, ch);
				}
				strip.layer.set_input_region(Some(region.wl_region()));
				if let Ok(opaque) = Region::new(&*compositor) {
					opaque.add(x as i32, y as i32, w as i32, h as i32);
					strip
						.layer
						.set_opaque_region(if layout.border_radius > 0.0 {
							None
						} else {
							Some(opaque.wl_region())
						});
				}
				strip.regions_for = Some(regions);
			}
		}

		if buffer.attach_to(surface).is_err() {
			return;
		}
		strip.layer.commit();
	}

	fn open_task_editor(&mut self, index: usize) {
		self.task_editor.toggle(self.monitor_of(index));
	}

	/// Opens the pinned event's call in the browser or its app.
	fn join(&self, index: usize) {
		let join = self.strips[index]
			.pinned
			.and_then(|pinned| self.segments.get(pinned))
			.and_then(|segment| segment.join.as_ref());
		if let Some(join) = join
			&& let Err(error) = calendar::oauth::open_in_browser(&join.url)
		{
			log::error!("could not open the meeting: {error}");
		}
	}

	/// Clicks a control on a strip's pinned card.
	fn press(&mut self, index: usize, control: Control) -> bool {
		match control {
			Control::Join => {
				self.join(index);
				false
			}
			Control::Tab(_) | Control::Prev | Control::Next => {
				let strip = &mut self.strips[index];
				let Some(overlap) = strip
					.pinned_overlap
					.and_then(|overlap| self.overlaps.get(overlap))
				else {
					return false;
				};
				let members = &overlap.members;
				let at = strip
					.pinned
					.and_then(|pinned| members.iter().position(|&member| member == pinned))
					.unwrap_or(0);
				let place = match control {
					Control::Tab(place) => place,
					Control::Prev => (at + members.len() - 1) % members.len().max(1),
					_ => (at + 1) % members.len().max(1),
				};
				if let Some(&chosen) = members.get(place) {
					strip.pinned = Some(chosen);
				}
				true
			}
		}
	}

	/// Pins the full card of the hovered segment, with tabs for everything
	/// overlapping where it was clicked, or unpins it when it is already
	/// what is pinned.
	fn pin(&mut self, index: usize, hovered: usize) {
		let strip = &mut self.strips[index];
		let again = render::over_pinned(
			(Some(hovered), strip.hovered_overlap),
			(strip.pinned, strip.pinned_overlap),
		);
		(strip.pinned, strip.pinned_overlap) = if again {
			(None, None)
		} else {
			(Some(hovered), strip.hovered_overlap)
		};
	}

	/// Zooms the day with Ctrl held, scrolls it otherwise, and says whether
	/// it moved. Every strip shows the same stretch of the day.
	fn scrolled(&mut self, index: usize, scroll: Scroll) -> bool {
		let Some(layout) = self.layout(index) else {
			return false;
		};
		let window = scroll.applied_to(self.window, &layout, self.ctrl);
		if window == self.window {
			return false;
		}
		self.window = window;
		// What is under the pointer has moved.
		for index in 0..self.strips.len() {
			let position = self.strips[index].pointer_position;
			self.pointer_moved(index, position);
		}
		true
	}

	/// Follows the pointer over a strip, and says whether that changed what
	/// is drawn.
	fn pointer_moved(&mut self, index: usize, position: Option<(f64, f64)>) -> bool {
		let (hovered, button_hovered, add_hovered, clock_hovered, hovered_control) =
			match (self.layout(index), position) {
				(Some(layout), Some((x, y))) => (
					self.hover_at(&layout, x, y),
					layout.hit_button(x, y),
					layout.hit_add(x, y),
					layout.hit_clock(x, y),
					self.strips[index].renderer.hit_control(x, y),
				),
				_ => ((None, None), false, false, false, None),
			};
		self.strips[index].pointer_position = position;
		if clock_hovered != self.strips[index].clock_hovered {
			self.strips[index].clock_hovered = clock_hovered;
			let monitor = self.monitor_of(index);
			self.task_editor
				.clock(ClockCommand::Hover(clock_hovered), monitor);
			// Show hover immediately, without waiting for the popover.
			self.draw_strip(index);
		}
		let strip = &mut self.strips[index];
		let changed = hovered != (strip.hovered, strip.hovered_overlap)
			|| button_hovered != strip.button_hovered
			|| add_hovered != strip.add_hovered
			|| hovered_control != strip.hovered_control;
		(strip.hovered, strip.hovered_overlap) = hovered;
		strip.button_hovered = button_hovered;
		strip.add_hovered = add_hovered;
		strip.hovered_control = hovered_control;
		changed
	}
}

impl CompositorHandler for Dock {
	fn scale_factor_changed(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		surface: &wl_surface::WlSurface,
		new_factor: i32,
	) {
		let Some(index) = self.strip_on(surface) else {
			return;
		};
		if new_factor != self.strips[index].scale {
			self.strips[index].scale = new_factor.max(1);
			self.draw_strip(index);
		}
	}

	fn transform_changed(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_surface::WlSurface,
		_: wl_output::Transform,
	) {
	}

	fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

	fn surface_enter(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		surface: &wl_surface::WlSurface,
		output: &wl_output::WlOutput,
	) {
		if let Some(index) = self.strip_on(surface) {
			self.strips[index].entered = Some(output.clone());
		}
	}

	fn surface_leave(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		surface: &wl_surface::WlSurface,
		output: &wl_output::WlOutput,
	) {
		if let Some(index) = self.strip_on(surface)
			&& self.strips[index].entered.as_ref() == Some(output)
		{
			self.strips[index].entered = None;
		}
	}
}

/// Another monitor becoming the primary display moves a strip kept there.
impl crate::monitors::OrdersOutputs for Dock {
	fn output_order(&mut self) -> &mut crate::monitors::OutputOrder {
		&mut self.output_order
	}

	fn output_order_changed(&mut self) {
		self.place_strips(None);
	}
}

/// Monitors coming and going, or being renamed, move the strips.
impl OutputHandler for Dock {
	fn output_state(&mut self) -> &mut OutputState {
		&mut self.output_state
	}

	fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
		self.place_strips(None);
		self.note_setup_soon();
	}

	fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
		self.place_strips(None);
		self.note_setup_soon();
	}

	fn output_destroyed(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		output: wl_output::WlOutput,
	) {
		self.place_strips(Some(&output));
		self.note_setup_soon();
	}
}

impl LayerShellHandler for Dock {
	fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
		self.strips.retain(|strip| &strip.layer != layer);
		if self.strips.is_empty() {
			self.exit = true;
		}
	}

	fn configure(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		layer: &LayerSurface,
		configure: LayerSurfaceConfigure,
		_: u32,
	) {
		let Some(index) = self.strips.iter().position(|strip| &strip.layer == layer) else {
			return;
		};
		let (width, height) = configure.new_size;
		let vertical = self.config.side.is_vertical();
		let width = if width == 0 {
			if vertical {
				self.config.surface_width()
			} else {
				return;
			}
		} else {
			width
		};
		let height = if height == 0 {
			if vertical {
				return;
			}
			self.config.surface_height()
		} else {
			height
		};

		self.strips[index].size = Some((width, height));
		self.refresh_segments();
		self.draw_strip(index);
	}
}

impl SeatHandler for Dock {
	fn seat_state(&mut self) -> &mut SeatState {
		&mut self.seat_state
	}

	fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

	fn new_capability(
		&mut self,
		_: &Connection,
		qh: &QueueHandle<Self>,
		seat: wl_seat::WlSeat,
		capability: Capability,
	) {
		if capability == Capability::Keyboard && self.keyboard.is_none() {
			match self.seat_state.get_keyboard_with_repeat(
				qh,
				&seat,
				None,
				self.loop_handle.clone(),
				Box::new(|_, _, _| {}),
			) {
				Ok(keyboard) => self.keyboard = Some(keyboard),
				Err(error) => log::warn!("could not use the keyboard: {error}"),
			}
		}
		if capability == Capability::Pointer && self.pointer.is_none() {
			match self.seat_state.get_pointer(qh, &seat) {
				Ok(pointer) => self.pointer = Some(pointer),
				Err(error) => log::warn!("could not use the pointer: {error}"),
			}
		}
	}

	fn remove_capability(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: wl_seat::WlSeat,
		capability: Capability,
	) {
		if capability == Capability::Keyboard
			&& let Some(keyboard) = self.keyboard.take()
		{
			keyboard.release();
		}
		if capability == Capability::Pointer
			&& let Some(pointer) = self.pointer.take()
		{
			pointer.release();
		}
	}

	fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for Dock {
	fn pointer_frame(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_pointer::WlPointer,
		events: &[PointerEvent],
	) {
		// Motion arrives in bursts; draw once for the whole burst.
		let mut changed = Vec::new();
		for event in events {
			let Some(index) = self.strip_on(&event.surface) else {
				continue;
			};
			let strip = &self.strips[index];
			match event.kind {
				PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
					if self.pointer_moved(index, Some(event.position)) {
						changed.push(index);
					}
				}
				PointerEventKind::Leave { .. } => {
					if self.pointer_moved(index, None) {
						changed.push(index);
					}
				}
				PointerEventKind::Axis {
					horizontal,
					vertical,
					..
				} => {
					let on_strip = self
						.layout(index)
						.is_some_and(|layout| layout.on_strip(event.position.0, event.position.1));
					if on_strip
						&& let Some(scroll) = Scroll::new(&horizontal, &vertical, event.position)
						&& self.scrolled(index, scroll)
					{
						changed.extend(0..self.strips.len());
					}
				}
				PointerEventKind::Press { button, .. }
					if button == BTN_LEFT && strip.button_hovered =>
				{
					self.go_back();
				}
				PointerEventKind::Press { button, .. }
					if button == BTN_LEFT && strip.clock_hovered =>
				{
					let monitor = self.monitor_of(index);
					self.task_editor.clock(ClockCommand::TogglePin, monitor);
				}
				PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
					if let Some(control) = strip.hovered_control {
						if self.press(index, control) {
							changed.push(index);
						}
					} else if strip.add_hovered {
						self.open_task_editor(index);
						changed.push(index);
					} else if let Some(hovered) = strip.hovered {
						self.pin(index, hovered);
						changed.push(index);
					}
				}
				_ => {}
			}
		}
		changed.sort_unstable();
		changed.dedup();
		for index in changed {
			self.draw_strip(index);
		}
		// The frame may have moved, opened or closed the card's controls under
		// a pointer that stayed still.
		for index in 0..self.strips.len() {
			let strip = &mut self.strips[index];
			if let Some((x, y)) = strip.pointer_position {
				let control = strip.renderer.hit_control(x, y);
				if control != strip.hovered_control {
					strip.hovered_control = control;
					self.draw_strip(index);
				}
			}
		}
	}
}

impl ShmHandler for Dock {
	fn shm_state(&mut self) -> &mut Shm {
		&mut self.shm
	}
}

delegate_dispatch2!(Dock);
delegate_registry!(Dock);
smithay_client_toolkit::reexports::client::delegate_dispatch!(Dock: [
	wayland_protocols_plasma::output_order::v1::client::kde_output_order_v1::KdeOutputOrderV1: ()
] => crate::monitors::OutputOrder);

impl ProvidesRegistryState for Dock {
	fn registry(&mut self) -> &mut RegistryState {
		&mut self.registry_state
	}
	registry_handlers![OutputState, SeatState];
}

/// The dock has the keyboard once it is clicked, and listens only for
/// whether Ctrl is held.
impl KeyboardHandler for Dock {
	fn enter(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_keyboard::WlKeyboard,
		_: &wl_surface::WlSurface,
		_: u32,
		_: &[u32],
		_: &[Keysym],
	) {
	}
	fn leave(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_keyboard::WlKeyboard,
		_: &wl_surface::WlSurface,
		_: u32,
	) {
		// Without the keyboard, the dock is no longer told about Ctrl.
		self.ctrl = false;
	}
	fn press_key(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_keyboard::WlKeyboard,
		_: u32,
		event: KeyEvent,
	) {
		let _ = event;
	}
	fn repeat_key(
		&mut self,
		conn: &Connection,
		qh: &QueueHandle<Self>,
		keyboard: &wl_keyboard::WlKeyboard,
		serial: u32,
		event: KeyEvent,
	) {
		self.press_key(conn, qh, keyboard, serial, event);
	}
	fn release_key(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_keyboard::WlKeyboard,
		_: u32,
		_: KeyEvent,
	) {
	}
	fn update_modifiers(
		&mut self,
		_: &Connection,
		_: &QueueHandle<Self>,
		_: &wl_keyboard::WlKeyboard,
		_: u32,
		modifiers: Modifiers,
		_: RawModifiers,
		_: u32,
	) {
		self.ctrl = modifiers.ctrl;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn axis(absolute: f64, value120: i32) -> AxisScroll {
		AxisScroll {
			absolute,
			value120,
			..AxisScroll::default()
		}
	}

	#[test]
	fn a_wheel_counts_notches_and_a_touchpad_counts_pixels() {
		let still = AxisScroll::default();

		let wheel = Scroll::new(&still, &axis(15.0, 120), (5.0, 300.0)).unwrap();
		assert_eq!((wheel.notches, wheel.pixels), (1.0, 0.0));

		// The axis that moved most wins.
		let pad = Scroll::new(&axis(-7.5, 0), &axis(2.0, 0), (5.0, 300.0)).unwrap();
		assert_eq!((pad.notches, pad.pixels), (0.0, -7.5));

		assert_eq!(Scroll::new(&still, &still, (5.0, 300.0)), None);
	}

	#[test]
	fn ctrl_and_the_wheel_zoom_about_the_pointer() {
		let layout = Layout::new(&config::DockConfig::default(), 316, 1440, 1);
		let at_ten = (5.0, layout.along_of(600.0) as f64);
		let away = Scroll {
			notches: -2.0,
			pixels: 0.0,
			position: at_ten,
		};

		let closer = away.applied_to(model::DayWindow::WHOLE_DAY, &layout, true);

		assert!(closer.length() < model::DAY_MINUTES as f32);
		// Ten o'clock stays under the pointer.
		let zoomed = layout.with_window(closer);
		assert!((zoomed.along_of(600.0) - layout.along_of(600.0)).abs() < 0.01);
		// Turning it back zooms out again.
		let back = Scroll {
			notches: 2.0,
			..away
		};
		let restored = back.applied_to(closer, &zoomed, true);
		assert!((restored.length() - model::DAY_MINUTES as f32).abs() < 0.1);
	}

	#[test]
	fn the_wheel_alone_scrolls_toward_the_end_of_the_day() {
		let window = model::DayWindow::new(600.0, 720.0).unwrap();
		let layout = Layout::new(&config::DockConfig::default(), 316, 1440, 1).with_window(window);
		let down = Scroll {
			notches: 1.0,
			pixels: 0.0,
			position: (5.0, 300.0),
		};

		let later = down.applied_to(window, &layout, false);
		assert_eq!((later.start_min, later.end_min), (612.0, 732.0));

		// A touchpad moves the day with the fingers.
		let pad = Scroll {
			notches: 0.0,
			pixels: -10.0,
			..down
		};
		let earlier = pad.applied_to(window, &layout, false);
		let moved = 10.0 * layout.minutes_per_pixel();
		assert!((earlier.start_min - (600.0 - moved)).abs() < 0.01);
	}
}

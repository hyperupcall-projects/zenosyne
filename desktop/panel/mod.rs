//! The shortcut daemon (`zenosyne daemon`): global shortcuts that show,
//! hide and reshape Zenosyne **itself**.
//!
//! Two mechanisms (documented in `IMPLEMENTATION.md`):
//!
//! 1. global shortcuts registered through KGlobalAccel (see [`hotkey`]), and
//! 2. a long-running daemon that owns them, so pressing one never pays for a
//!    process to be registered first.
//!
//! Zenosyne has two shapes, both started from the one binary: the **panel**
//! (`zenosyne sidebar`, the full app in a wide edge strip) and the
//! **dock** (`zenosyne dock`, a very thin strip of today). The daemon
//! draws neither. It has four actions, each of which can have several
//! shortcuts:
//!
//! * **Toggle Visibility** hides whichever shape is on screen, and when
//!   nothing is, brings back the shape that was last shown.
//! * **Toggle Focus** gives the panel the keyboard, showing it in place of
//!   the dock or of nothing if need be. Pressed while the panel has the
//!   keyboard, it gives the keyboard back to the window it came from (see
//!   [`kwin`]) and puts back what it found on screen.
//! * **Toggle Shape** swaps the panel for the dock and the dock for the panel.
//! * **Toggle Space Reservation** changes only the visible shape; hidden is a no-op.
//!
//! The daemon keeps no record of what is on screen. It asks, over the sockets
//! in [`crate::ipc`], so the answer is right even when a shape was changed
//! with the buttons in the app rather than with a shortcut. All it remembers
//! is which shape was shown last, and what Toggle Focus found on screen.
//!
//! The panel process is kept alive while hidden, so it comes back exactly as it
//! was (its tab, any open details pane, its width) and nearly instantly. The
//! dock holds no state worth keeping: hiding it ends the process.
//!
//! On Wayland, [`layer`] anchors the panel directly and optionally reserves
//! its width. The standard-window fallback uses a KWin position rule.
//! [`config`] records the requested edge and width.

mod config;
mod hotkey;
mod kwin;
pub mod layer;

pub use config::{Action, PanelConfig, Side};
pub use hotkey::{rebind, same_shortcut, validate};

use std::process::Child;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};

use crate::dock::launch;
use crate::ipc;

/// How long a freshly started shape gets to announce itself.
const START_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the panel gets to take the keyboard before it is asked again.
const FOCUS_TIMEOUT: Duration = Duration::from_millis(500);

/// The two forms Zenosyne takes on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
	Panel,
	Dock,
}

impl Shape {
	fn other(self) -> Self {
		match self {
			Self::Panel => Self::Dock,
			Self::Dock => Self::Panel,
		}
	}

	fn socket(self) -> &'static str {
		match self {
			Self::Panel => ipc::SIDEBAR,
			Self::Dock => ipc::DOCK,
		}
	}

	fn is_visible(self) -> bool {
		ipc::is_visible(self.socket())
	}

	fn hide(self) -> Result<()> {
		ipc::request(self.socket(), "hide").map(drop)
	}

	/// Brings the shape on screen, starting its process if there is none.
	fn show(self) -> Result<()> {
		match self {
			// A hidden panel is still running, and only has to be asked.
			Self::Panel if ipc::request(ipc::SIDEBAR, "show").is_ok() => Ok(()),
			Self::Panel => start(launch::open_sidebar()?, self),
			Self::Dock => start(launch::open_dock()?, self),
		}
	}
}

/// Waits for a freshly started `shape` to be on screen. Gives up early if its
/// process exits first, as the dock does where there is no layer shell.
fn start(mut child: Child, shape: Shape) -> Result<()> {
	let mut exited = None;
	let appeared = ipc::wait_until(START_TIMEOUT, || {
		if shape.is_visible() {
			return true;
		}
		exited = child.try_wait().ok().flatten();
		exited.is_some()
	});

	// Something has to collect the exit status whenever the process ends.
	std::thread::spawn(move || {
		let _ = child.wait();
	});

	match exited {
		Some(status) => Err(anyhow!("the {shape:?} exited right away ({status})")),
		None if appeared => Ok(()),
		None => Err(anyhow!("the {shape:?} did not appear in time")),
	}
}

/// Gives the panel, which must be on screen, the keyboard. A panel that
/// has only just been shown takes it as it opens, unless KWin holds a new
/// surface back to stop it stealing focus; so if it has not arrived after a
/// moment, the panel is asked again, now that it is surely open.
fn focus_panel() -> Result<()> {
	ipc::request(ipc::SIDEBAR, ipc::FOCUS)?;
	if !ipc::wait_until(FOCUS_TIMEOUT, || ipc::is_focused(ipc::SIDEBAR)) {
		ipc::request(ipc::SIDEBAR, ipc::FOCUS)?;
	}
	Ok(())
}

/// What Toggle Focus found on screen as it gave the panel the keyboard,
/// which it puts back when it gives the keyboard away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
	Nothing,
	Panel,
	Dock,
}

/// Reacts to the shortcuts.
struct Controller {
	/// The shape on screen last, which Toggle Visibility brings back.
	last: Shape,
	/// What Toggle Focus found, until it gives the keyboard away or another
	/// shortcut rearranges the screen. `None` when the panel got the
	/// keyboard some other way, such as a click.
	found: Option<Found>,
	/// The way to KWin, connected on first use.
	kwin: Option<kwin::Kwin>,
}

impl Controller {
	fn new() -> Self {
		Self {
			last: Shape::Panel,
			found: None,
			kwin: None,
		}
	}

	fn handle(&mut self, action: Action) {
		if action != Action::ToggleFocus {
			self.found = None;
		}
		match action {
			Action::ToggleVisibility => self.toggle_visibility(),
			Action::ToggleFocus => self.toggle_focus(),
			Action::ToggleShape => self.toggle_shape(),
			Action::ToggleReservation => {
				if let Some(shape) = self.visible().first()
					&& let Err(error) = ipc::request(shape.socket(), "toggle-reservation")
				{
					log::warn!("could not toggle reservation: {error}");
				}
			}
		}
	}

	/// The shapes on screen right now. More than one is not expected, but
	/// both are reported so that neither is left behind.
	fn visible(&self) -> Vec<Shape> {
		[Shape::Panel, Shape::Dock]
			.into_iter()
			.filter(|shape| shape.is_visible())
			.collect()
	}

	fn hide_all(&self, shapes: &[Shape]) {
		for shape in shapes {
			if let Err(error) = shape.hide() {
				log::warn!("could not hide the {shape:?}: {error:#}");
			}
		}
	}

	fn toggle_visibility(&mut self) {
		let visible = self.visible();
		if let Some(&shape) = visible.first() {
			self.last = shape;
			self.hide_all(&visible);
			return;
		}

		if let Err(error) = self.last.show() {
			log::error!("could not show the {:?}: {error:#}", self.last);
		}
	}

	fn kwin(&mut self) -> Result<&kwin::Kwin> {
		if self.kwin.is_none() {
			self.kwin = Some(kwin::Kwin::connect()?);
		}
		Ok(self.kwin.as_ref().expect("connected above"))
	}

	/// Starts KWin remembering which windows have the keyboard, so Toggle
	/// Focus knows where to give it back.
	fn track_focus(&mut self) {
		if let Err(error) = self.kwin().and_then(|kwin| kwin.install()) {
			log::warn!("Toggle Focus will not give the keyboard back: {error:#}");
		}
	}

	fn toggle_focus(&mut self) {
		if ipc::is_focused(ipc::SIDEBAR) {
			self.give_focus_back();
		} else {
			self.take_focus();
		}
	}

	/// Brings the panel on screen, in place of the dock if that is up, and
	/// gives it the keyboard.
	fn take_focus(&mut self) {
		let visible = self.visible();
		let found = if visible.contains(&Shape::Panel) {
			Found::Panel
		} else if visible.contains(&Shape::Dock) {
			Found::Dock
		} else {
			Found::Nothing
		};

		if found != Found::Panel {
			self.hide_all(&visible);
			if let Err(error) = Shape::Panel.show() {
				log::error!("could not show the Panel: {error:#}");
				// Do not leave the screen empty because the panel failed.
				if found == Found::Dock
					&& let Err(error) = Shape::Dock.show()
				{
					log::error!("could not restore the Dock: {error:#}");
				}
				return;
			}
		}

		// A panel still up from an earlier press, whose keyboard was taken by
		// a click elsewhere, still puts back what that press found.
		if found != Found::Panel || self.found.is_none() {
			self.found = Some(found);
		}
		if let Err(error) = focus_panel() {
			log::error!("could not give the Panel the keyboard: {error:#}");
		}
	}

	/// Gives the keyboard back to the window it came from, then puts back
	/// what Toggle Focus found on screen.
	fn give_focus_back(&mut self) {
		if let Err(error) = self.kwin().and_then(|kwin| kwin.focus_previous()) {
			log::warn!("could not give the keyboard back: {error:#}");
		}

		match self.found.take() {
			None | Some(Found::Panel) => {}
			Some(Found::Nothing) => self.hide_all(&[Shape::Panel]),
			Some(Found::Dock) => {
				self.hide_all(&[Shape::Panel]);
				if let Err(error) = Shape::Dock.show() {
					log::error!("could not restore the Dock: {error:#}");
				}
			}
		}
	}

	fn toggle_shape(&mut self) {
		let visible = self.visible();
		// Hidden, it comes back in the shape it was not last shown in.
		let from = visible.first().copied().unwrap_or(self.last);
		let to = from.other();

		self.hide_all(&visible);
		match to.show() {
			Ok(()) => self.last = to,
			Err(error) => {
				log::error!("could not switch to the {to:?}: {error:#}");
				// Do not leave the screen empty because the other shape failed.
				if !visible.is_empty()
					&& let Err(error) = from.show()
				{
					log::error!("could not restore the {from:?}: {error:#}");
				}
			}
		}
	}
}

/// Runs the daemon: register the shortcuts, then act on every press.
pub fn run() -> Result<()> {
	env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("zenosyne=info"))
		.init();

	let config = PanelConfig::load();
	log::info!(
		"shortcut daemon starting (side={:?}, width={}px)",
		config.side,
		config.width
	);

	let (tx, rx) = std::sync::mpsc::channel();
	hotkey::spawn(tx, config).context("failed to start the global-shortcut listener")?;

	let mut controller = Controller::new();
	controller.track_focus();
	while let Ok(action) = rx.recv() {
		controller.handle(action);
	}

	Ok(())
}

/// Asks a running panel to show its window again. Fails when no panel is
/// running, so the caller can start one.
pub fn show_panel() -> Result<()> {
	ipc::request(ipc::SIDEBAR, "show").map(drop)
}

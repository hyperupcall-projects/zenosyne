//! The monitors connected right now, as Wayland reports them, for the
//! "Multimonitor" settings.
//!
//! Monitors are told apart by their output name (`DP-1`, `HDMI-A-1`, …), the
//! same name the layer shell is given to put the dock or side panel on one of
//! them.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use smithay_client_toolkit::output::{OutputHandler, OutputInfo, OutputState};
use smithay_client_toolkit::reexports::calloop::EventLoop;
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_output;
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};

use crate::config::MonitorChoice;

/// How long the monitors have to stay as they are before a change is
/// reported. Plugging a monitor in announces it in several steps, and a dock
/// station brings several monitors at once.
pub(crate) const SETTLE: Duration = Duration::from_millis(500);

/// A connected monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
	/// The output name, e.g. `DP-1`. This is what settings store.
	pub name: String,
	/// The make and model, or whatever else the compositor calls it. Empty
	/// when it says nothing more than the name.
	pub description: String,
}

impl Monitor {
	/// The name, followed by what the monitor is when that is known.
	pub fn label(&self) -> String {
		if self.description.is_empty() {
			self.name.clone()
		} else {
			format!("{} ({})", self.name, self.description)
		}
	}
}

/// What the "Multimonitor" choices for `monitors` are saved under: which
/// monitors they are, and on which outputs. `None` when none are known.
pub fn setup(monitors: &[Monitor]) -> Option<String> {
	let mut labels: Vec<_> = monitors.iter().map(Monitor::label).collect();
	labels.sort();
	labels.dedup();
	(!labels.is_empty()).then(|| labels.join(", "))
}

/// Where whatever `choice` is for goes, given the outputs connected and their
/// names: on each of them for "All monitors", otherwise on the one named.
/// `None` leaves the monitor to the compositor, which picks the active one;
/// so does a named monitor that is not connected, or "All monitors" before
/// any monitor is known.
pub fn placements<T: Clone>(
	choice: &MonitorChoice,
	outputs: &[(T, Option<String>)],
) -> Vec<Option<T>> {
	match choice {
		MonitorChoice::All if !outputs.is_empty() => outputs
			.iter()
			.map(|(output, _)| Some(output.clone()))
			.collect(),
		MonitorChoice::Named(monitor) => vec![
			outputs
				.iter()
				.find(|(_, name)| name.as_deref() == Some(monitor))
				.map(|(output, _)| output.clone()),
		],
		MonitorChoice::All | MonitorChoice::Active => vec![None],
	}
}

/// The monitors connected now, left to right and then top to bottom. Outputs
/// the compositor gives no name are left out, as there would be nothing to
/// store to find them again.
pub fn list() -> Result<Vec<Monitor>> {
	let connection = Connection::connect_to_env().context("no Wayland compositor to connect to")?;
	let (globals, mut queue) = registry_queue_init(&connection)?;
	let qh = queue.handle();
	let mut lister = Lister::new(&globals, &qh);
	// The first round trip announces the outputs, the second their details.
	queue.roundtrip(&mut lister)?;
	queue.roundtrip(&mut lister)?;
	Ok(lister.monitors())
}

/// The monitors connected, at once and then each time they change, for as
/// long as the app runs.
pub fn watch() -> iced::Subscription<Vec<Monitor>> {
	iced::Subscription::run(changes)
}

fn changes() -> impl iced::futures::Stream<Item = Vec<Monitor>> {
	iced::stream::channel(4, async move |mut output| {
		use iced::futures::{SinkExt, StreamExt};
		let (sender, mut receiver) = iced::futures::channel::mpsc::unbounded();
		let watcher = std::thread::Builder::new()
			.name("zenosyne-monitors".into())
			.spawn(move || {
				if let Err(error) =
					watch_outputs(|monitors| sender.unbounded_send(monitors).is_ok())
				{
					log::warn!("could not watch the monitors: {error:#}");
				}
			});
		if let Err(error) = watcher {
			log::warn!("could not watch the monitors: {error}");
			return;
		}
		while let Some(monitors) = receiver.next().await {
			if output.send(monitors).await.is_err() {
				break;
			}
		}
	})
}

/// Calls `changed` with the monitors connected, at once and then whenever
/// they have changed and settled, until it returns `false`.
fn watch_outputs(mut changed: impl FnMut(Vec<Monitor>) -> bool) -> Result<()> {
	let connection = Connection::connect_to_env().context("no Wayland compositor to connect to")?;
	let (globals, mut queue) = registry_queue_init(&connection)?;
	let qh = queue.handle();
	let mut lister = Lister::new(&globals, &qh);
	queue.roundtrip(&mut lister)?;
	queue.roundtrip(&mut lister)?;

	let mut event_loop: EventLoop<Lister> = EventLoop::try_new()?;
	WaylandSource::new(connection, queue)
		.insert(event_loop.handle())
		.map_err(|error| anyhow!("could not watch the Wayland socket: {error}"))?;
	let mut reported = None;
	loop {
		let monitors = lister.monitors();
		if reported.as_ref() != Some(&monitors) {
			if !changed(monitors.clone()) {
				return Ok(());
			}
			reported = Some(monitors);
		}
		// Waits for a change, then for the monitors to settle.
		let seen = lister.changes;
		while lister.changes == seen {
			event_loop.dispatch(None, &mut lister)?;
		}
		loop {
			let seen = lister.changes;
			event_loop.dispatch(Some(SETTLE), &mut lister)?;
			if lister.changes == seen {
				break;
			}
		}
	}
}

/// A monitor as the compositor describes `info`, under the output name
/// `name`.
pub(crate) fn monitor(name: String, info: &OutputInfo) -> Monitor {
	let make_model = [info.make.trim(), info.model.trim()]
		.into_iter()
		.filter(|part| !part.is_empty() && !part.eq_ignore_ascii_case("unknown"))
		.collect::<Vec<_>>()
		.join(" ");
	let description = if make_model.is_empty() {
		info.description.clone().unwrap_or_default()
	} else {
		make_model
	};
	let description = if description.trim() == name {
		String::new()
	} else {
		description.trim().to_owned()
	};
	Monitor { name, description }
}

struct Lister {
	registry: RegistryState,
	outputs: OutputState,
	/// Counts the outputs coming, changing and going.
	changes: u64,
}

impl Lister {
	fn new(
		globals: &smithay_client_toolkit::reexports::client::globals::GlobalList,
		qh: &QueueHandle<Self>,
	) -> Self {
		Self {
			registry: RegistryState::new(globals),
			outputs: OutputState::new(globals, qh),
			changes: 0,
		}
	}

	/// The named outputs, left to right and then top to bottom.
	fn monitors(&self) -> Vec<Monitor> {
		let mut found: Vec<_> = self
			.outputs
			.outputs()
			.filter_map(|output| self.outputs.info(&output))
			.filter_map(|info| {
				let name = info.name.clone()?;
				let position = info.logical_position.unwrap_or(info.location);
				Some((position, monitor(name, &info)))
			})
			.collect();
		found.sort_by_key(|&((x, y), _)| (x, y));
		found.into_iter().map(|(_, monitor)| monitor).collect()
	}
}

impl OutputHandler for Lister {
	fn output_state(&mut self) -> &mut OutputState {
		&mut self.outputs
	}

	fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
		self.changes += 1;
	}

	fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
		self.changes += 1;
	}

	fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
		self.changes += 1;
	}
}

impl ProvidesRegistryState for Lister {
	fn registry(&mut self) -> &mut RegistryState {
		&mut self.registry
	}
	registry_handlers![OutputState];
}

delegate_dispatch2!(Lister);
delegate_registry!(Lister);

#[cfg(test)]
mod tests {
	use super::*;

	fn monitor(name: &str, description: &str) -> Monitor {
		Monitor {
			name: name.into(),
			description: description.into(),
		}
	}

	#[test]
	fn a_monitor_is_labelled_by_its_name_and_what_it_is() {
		assert_eq!(monitor("DP-1", "Dell U2720Q").label(), "DP-1 (Dell U2720Q)");
		assert_eq!(monitor("eDP-1", "").label(), "eDP-1");
	}

	#[test]
	fn a_set_of_monitors_is_known_by_which_they_are_wherever_they_stand() {
		let desk = [monitor("eDP-1", ""), monitor("DP-1", "Dell U2720Q")];
		let moved = [monitor("DP-1", "Dell U2720Q"), monitor("eDP-1", "")];
		assert_eq!(setup(&desk).as_deref(), Some("DP-1 (Dell U2720Q), eDP-1"));
		assert_eq!(setup(&desk), setup(&moved));
		// Another monitor on the same output is another set.
		let other = [monitor("eDP-1", ""), monitor("DP-1", "LG 27UL850")];
		assert_ne!(setup(&desk), setup(&other));
		assert_eq!(setup(&[]), None);
	}

	fn outputs() -> Vec<(u32, Option<String>)> {
		vec![
			(1, Some("eDP-1".into())),
			(2, Some("DP-1".into())),
			(3, None),
		]
	}

	#[test]
	fn on_all_monitors_every_monitor_gets_one() {
		assert_eq!(
			placements(&MonitorChoice::All, &outputs()),
			[Some(1), Some(2), Some(3)]
		);
	}

	#[test]
	fn otherwise_one_goes_on_the_named_monitor() {
		assert_eq!(
			placements(&MonitorChoice::Named("DP-1".into()), &outputs()),
			[Some(2)]
		);
	}

	#[test]
	fn the_compositor_picks_the_active_monitor_or_for_a_missing_one() {
		assert_eq!(placements(&MonitorChoice::Active, &outputs()), [None]);
		assert_eq!(
			placements(&MonitorChoice::Named("HDMI-A-1".into()), &outputs()),
			[None]
		);
		// Before any monitor is known there is still one.
		assert_eq!(placements::<u32>(&MonitorChoice::All, &[]), [None]);
	}
}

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
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_output;
use smithay_client_toolkit::reexports::client::{
	Connection, Dispatch, QueueHandle, delegate_dispatch,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_protocols_plasma::output_order::v1::client::kde_output_order_v1::{
	self, KdeOutputOrderV1,
};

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
	/// Whether it is the primary display, as KWin's display settings have
	/// it. No monitor is where the compositor does not say.
	pub primary: bool,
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
/// names, and the name of the primary one: on each of them for "All
/// displays", otherwise on the primary one or the one named. `None` leaves
/// the monitor to the compositor, which picks the active one; so does a
/// monitor that is not connected or not known, or "All displays" before any
/// monitor is known.
pub fn placements<T: Clone>(
	choice: &MonitorChoice,
	outputs: &[(T, Option<String>)],
	primary: Option<&str>,
) -> Vec<Option<T>> {
	let named = |monitor: Option<&str>| {
		vec![monitor.and_then(|monitor| {
			outputs
				.iter()
				.find(|(_, name)| name.as_deref() == Some(monitor))
				.map(|(output, _)| output.clone())
		})]
	};
	match choice {
		MonitorChoice::All if !outputs.is_empty() => outputs
			.iter()
			.map(|(output, _)| Some(output.clone()))
			.collect(),
		MonitorChoice::Named(monitor) => named(Some(monitor)),
		MonitorChoice::Primary => named(primary),
		MonitorChoice::All | MonitorChoice::Active => vec![None],
	}
}

/// The order KWin ranks the monitors in, from `kde_output_order_v1`: the
/// first is the primary display. Other compositors say nothing, and then
/// none is primary.
#[derive(Default)]
pub(crate) struct OutputOrder {
	/// Kept so the compositor goes on sending changes.
	_order: Option<KdeOutputOrderV1>,
	/// The output names, the primary one first.
	names: Vec<String>,
	/// The list being announced, until it is done.
	pending: Vec<String>,
}

impl OutputOrder {
	pub(crate) fn bind<D>(globals: &GlobalList, qh: &QueueHandle<D>) -> Self
	where
		D: Dispatch<KdeOutputOrderV1, ()> + 'static,
	{
		Self {
			_order: globals.bind(qh, 1..=1, ()).ok(),
			..Self::default()
		}
	}

	/// The output name of the primary display, once the compositor has said.
	pub(crate) fn primary(&self) -> Option<&str> {
		self.names.first().map(String::as_str)
	}
}

/// What keeps an [`OutputOrder`] and hears when it changes.
pub(crate) trait OrdersOutputs {
	fn output_order(&mut self) -> &mut OutputOrder;
	fn output_order_changed(&mut self);
}

impl<D> Dispatch<KdeOutputOrderV1, (), D> for OutputOrder
where
	D: Dispatch<KdeOutputOrderV1, ()> + OrdersOutputs,
{
	fn event(
		state: &mut D,
		_: &KdeOutputOrderV1,
		event: kde_output_order_v1::Event,
		_: &(),
		_: &Connection,
		_: &QueueHandle<D>,
	) {
		let order = state.output_order();
		match event {
			kde_output_order_v1::Event::Output { output_name } => order.pending.push(output_name),
			kde_output_order_v1::Event::Done => {
				let names = std::mem::take(&mut order.pending);
				if names != order.names {
					order.names = names;
					state.output_order_changed();
				}
			}
			_ => {}
		}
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
	Monitor {
		name,
		description,
		primary: false,
	}
}

struct Lister {
	registry: RegistryState,
	outputs: OutputState,
	order: OutputOrder,
	/// Counts the outputs coming, changing and going, and their order
	/// changing.
	changes: u64,
}

impl Lister {
	fn new(globals: &GlobalList, qh: &QueueHandle<Self>) -> Self {
		Self {
			registry: RegistryState::new(globals),
			outputs: OutputState::new(globals, qh),
			order: OutputOrder::bind(globals, qh),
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
				let mut monitor = monitor(name, &info);
				monitor.primary = self.order.primary() == Some(monitor.name.as_str());
				Some((position, monitor))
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

impl OrdersOutputs for Lister {
	fn output_order(&mut self) -> &mut OutputOrder {
		&mut self.order
	}

	fn output_order_changed(&mut self) {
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
delegate_dispatch!(Lister: [KdeOutputOrderV1: ()] => OutputOrder);

#[cfg(test)]
mod tests {
	use super::*;

	fn monitor(name: &str, description: &str) -> Monitor {
		Monitor {
			name: name.into(),
			description: description.into(),
			primary: false,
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
		// Which one is primary is a setting of the set, not another set.
		let mut primary = desk.clone();
		primary[1].primary = true;
		assert_eq!(setup(&desk), setup(&primary));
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
			placements(&MonitorChoice::All, &outputs(), None),
			[Some(1), Some(2), Some(3)]
		);
	}

	#[test]
	fn otherwise_one_goes_on_the_named_monitor() {
		assert_eq!(
			placements(&MonitorChoice::Named("DP-1".into()), &outputs(), None),
			[Some(2)]
		);
	}

	#[test]
	fn the_compositor_picks_the_active_monitor_or_for_a_missing_one() {
		assert_eq!(placements(&MonitorChoice::Active, &outputs(), None), [None]);
		assert_eq!(
			placements(&MonitorChoice::Named("HDMI-A-1".into()), &outputs(), None),
			[None]
		);
		// Before any monitor is known there is still one.
		assert_eq!(placements::<u32>(&MonitorChoice::All, &[], None), [None]);
	}

	#[test]
	fn the_primary_display_is_the_one_the_compositor_ranks_first() {
		assert_eq!(
			placements(&MonitorChoice::Primary, &outputs(), Some("DP-1")),
			[Some(2)]
		);
		// Where the compositor does not say, it picks the active one.
		assert_eq!(
			placements(&MonitorChoice::Primary, &outputs(), None),
			[None]
		);
	}
}

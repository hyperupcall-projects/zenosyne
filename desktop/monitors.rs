//! The monitors connected right now, as Wayland reports them, for the
//! "Multimonitor" settings.
//!
//! Monitors are told apart by their output name (`DP-1`, `HDMI-A-1`, …), the
//! same name the layer shell is given to put the side panel on one of them.

use anyhow::{Context, Result};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_output;
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};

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

/// The monitors connected now, left to right and then top to bottom. Outputs
/// the compositor gives no name are left out, as there would be nothing to
/// store to find them again.
pub fn list() -> Result<Vec<Monitor>> {
	let connection = Connection::connect_to_env().context("no Wayland compositor to connect to")?;
	let (globals, mut queue) = registry_queue_init(&connection)?;
	let qh = queue.handle();
	let mut lister = Lister {
		registry: RegistryState::new(&globals),
		outputs: OutputState::new(&globals, &qh),
	};
	// The first round trip announces the outputs, the second their details.
	queue.roundtrip(&mut lister)?;
	queue.roundtrip(&mut lister)?;

	let mut found: Vec<_> = lister
		.outputs
		.outputs()
		.filter_map(|output| lister.outputs.info(&output))
		.filter_map(|info| {
			let name = info.name.clone()?;
			let position = info.logical_position.unwrap_or(info.location);
			Some((position, monitor(name, &info)))
		})
		.collect();
	found.sort_by_key(|&((x, y), _)| (x, y));
	Ok(found.into_iter().map(|(_, monitor)| monitor).collect())
}

fn monitor(name: String, info: &smithay_client_toolkit::output::OutputInfo) -> Monitor {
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
}

impl OutputHandler for Lister {
	fn output_state(&mut self) -> &mut OutputState {
		&mut self.outputs
	}

	fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

	fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

	fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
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

	#[test]
	fn a_monitor_is_labelled_by_its_name_and_what_it_is() {
		let monitor = Monitor {
			name: "DP-1".into(),
			description: "Dell U2720Q".into(),
		};
		assert_eq!(monitor.label(), "DP-1 (Dell U2720Q)");

		let bare = Monitor {
			name: "eDP-1".into(),
			description: String::new(),
		};
		assert_eq!(bare.label(), "eDP-1");
	}
}

//! Settings for the side-panel companion: the `panel.*` settings, which stay
//! on this device (see `zenosyne_core::settings`).
//!
//! Every field is optional; a missing table or field falls back to the
//! defaults below, so the panel runs out of the box.

use serde::{Deserialize, Serialize};

/// Which screen edge the strip is anchored to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
	#[default]
	Left,
	Right,
}

/// What a global shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
	/// Hides Zenosyne in whatever shape it is in, or brings it back in the
	/// same shape.
	ToggleVisibility,
	/// Gives the side panel the keyboard, or, pressed in the panel, hands it
	/// back to the window it came from.
	ToggleFocus,
	/// Switches between the side panel and the dock.
	ToggleShape,
	ToggleReservation,
}

impl Action {
	pub const ALL: [Self; 4] = [
		Self::ToggleVisibility,
		Self::ToggleFocus,
		Self::ToggleShape,
		Self::ToggleReservation,
	];

	/// The id KGlobalAccel knows the action by.
	pub fn id(self) -> &'static str {
		match self {
			Self::ToggleVisibility => "toggle-visibility",
			Self::ToggleFocus => "toggle-focus",
			Self::ToggleShape => "toggle-shape",
			Self::ToggleReservation => "toggle-reservation",
		}
	}

	/// The name shown to people, including in KDE's System Settings.
	pub fn label(self) -> &'static str {
		match self {
			Self::ToggleVisibility => "Toggle Visibility",
			Self::ToggleFocus => "Toggle Focus",
			Self::ToggleShape => "Toggle Shape",
			Self::ToggleReservation => "Toggle Space Reservation",
		}
	}

	pub fn from_id(id: &str) -> Option<Self> {
		Self::ALL.into_iter().find(|action| action.id() == id)
	}

	pub fn index(self) -> usize {
		match self {
			Self::ToggleVisibility => 0,
			Self::ToggleFocus => 1,
			Self::ToggleShape => 2,
			Self::ToggleReservation => 3,
		}
	}

	pub fn description(self) -> &'static str {
		match self {
			Self::ToggleVisibility => {
				"Hides Zenosyne, as the side panel or the dock, or shows it again exactly as it was."
			}
			Self::ToggleFocus => {
				"Moves the keyboard to the side panel, showing it if needed. Pressed in the panel, gives the keyboard back to the window you were in and puts Zenosyne back as it was."
			}
			Self::ToggleShape => "Switches between the side panel and the dock.",
			Self::ToggleReservation => {
				"Toggles reserved space for the visible panel or dock only. Does nothing when hidden."
			}
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
	/// Screen edge to anchor the strip to. The README ships `left`.
	pub side: Side,
	/// Strip width in logical pixels. Height always fills the screen.
	pub width: u32,
	/// Global shortcuts for [`Action::ToggleVisibility`], each in
	/// `Modifier+Key` form, e.g. `"Super+F"`. Any of them triggers the action.
	pub toggle_visibility: Vec<String>,
	/// Global shortcuts for [`Action::ToggleFocus`].
	pub toggle_focus: Vec<String>,
	/// Global shortcuts for [`Action::ToggleShape`].
	pub toggle_shape: Vec<String>,
	pub toggle_reservation: Vec<String>,
}

impl Default for PanelConfig {
	fn default() -> Self {
		Self {
			side: Side::Left,
			width: 200,
			toggle_visibility: vec!["Super+F".to_owned()],
			toggle_focus: vec!["Super+J".to_owned()],
			toggle_shape: vec!["Super+Shift+U".to_owned()],
			toggle_reservation: Vec::new(),
		}
	}
}

impl PanelConfig {
	/// The shortcuts that trigger `action`.
	pub fn shortcuts(&self, action: Action) -> &[String] {
		match action {
			Action::ToggleVisibility => &self.toggle_visibility,
			Action::ToggleFocus => &self.toggle_focus,
			Action::ToggleShape => &self.toggle_shape,
			Action::ToggleReservation => &self.toggle_reservation,
		}
	}

	pub fn set_shortcuts(&mut self, action: Action, shortcuts: Vec<String>) {
		match action {
			Action::ToggleVisibility => self.toggle_visibility = shortcuts,
			Action::ToggleFocus => self.toggle_focus = shortcuts,
			Action::ToggleShape => self.toggle_shape = shortcuts,
			Action::ToggleReservation => self.toggle_reservation = shortcuts,
		}
	}

	/// The `panel.*` settings, falling back to defaults.
	pub fn load() -> Self {
		crate::config::Config::load().panel
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_panel_defaults_to_the_left_edge_at_two_hundred() {
		let config = PanelConfig::default();

		assert_eq!(config.side, Side::Left);
		assert_eq!(config.width, 200);
		assert_eq!(config.toggle_visibility, ["Super+F"]);
		assert_eq!(config.toggle_focus, ["Super+J"]);
		assert_eq!(config.toggle_shape, ["Super+Shift+U"]);
	}

	#[test]
	fn a_partial_panel_config_keeps_the_other_defaults() {
		let config: PanelConfig = toml::from_str("width = 240").unwrap();

		assert_eq!(config.width, 240);
		assert_eq!(config.side, Side::Left);
		assert_eq!(config.toggle_visibility, ["Super+F"]);
		assert_eq!(config.toggle_focus, ["Super+J"]);
	}

	#[test]
	fn an_action_can_have_several_shortcuts() {
		let config: PanelConfig =
			toml::from_str("toggle_visibility = [\"Meta+J\", \"Meta+F\"]\ntoggle_shape = []")
				.unwrap();

		assert_eq!(config.toggle_visibility, ["Meta+J", "Meta+F"]);
		assert!(config.toggle_shape.is_empty());

		let restored: PanelConfig = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
		assert_eq!(restored, config);
	}

	#[test]
	fn actions_are_found_by_their_ids() {
		for (index, action) in Action::ALL.into_iter().enumerate() {
			assert_eq!(Action::from_id(action.id()), Some(action));
			assert_eq!(action.index(), index);
		}
		assert_eq!(Action::from_id("panel"), None);
	}

	#[test]
	fn the_side_parses_lowercase() {
		assert_eq!(
			toml::from_str::<PanelConfig>("side = \"right\"")
				.unwrap()
				.side,
			Side::Right
		);
		assert_eq!(
			toml::from_str::<PanelConfig>("side = \"left\"")
				.unwrap()
				.side,
			Side::Left
		);
	}
}

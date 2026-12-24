//! The phone's quick menu: four circles that fan out from the middle of the
//! footer, and what each of them adds.

use serde::{Deserialize, Serialize};

use crate::ai_input::Capture;

/// What one circle opens.
///
/// There is no separate "New task": adding manually starts on a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickAction {
	Voice,
	Picture,
	Text,
	Upload,
	Manual,
	Event,
	TimeBlock,
	Habit,
}

impl QuickAction {
	pub const ALL: [Self; 8] = [
		Self::Voice,
		Self::Picture,
		Self::Text,
		Self::Upload,
		Self::Manual,
		Self::Event,
		Self::TimeBlock,
		Self::Habit,
	];

	/// How the item is taken in.
	pub fn capture(self) -> Capture {
		match self {
			Self::Voice => Capture::Voice,
			Self::Picture => Capture::Picture,
			Self::Text => Capture::Text,
			Self::Upload => Capture::Upload,
			Self::Manual | Self::Event | Self::TimeBlock | Self::Habit => Capture::Manual,
		}
	}

	/// The word inside the circle. [`Self::label`] always contains it, so
	/// that what is read out matches what is seen.
	pub fn name(self) -> &'static str {
		match self {
			Self::Voice => "Voice",
			Self::Picture => "Picture",
			Self::Text => "Text",
			Self::Upload => "Upload",
			Self::Manual => "Manual",
			Self::Event => "Event",
			Self::TimeBlock => "Block",
			Self::Habit => "Habit",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Event => "New event",
			Self::TimeBlock => "New time block",
			Self::Habit => "New habit",
			_ => self.capture().label(),
		}
	}
}

impl std::fmt::Display for QuickAction {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// Preferences only the phone has a use for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MobileSettings {
	/// The circles, from the left of the fan to the right.
	pub quick_menu: [QuickAction; 4],
}

impl Default for MobileSettings {
	fn default() -> Self {
		Self {
			quick_menu: [
				QuickAction::Voice,
				QuickAction::Picture,
				QuickAction::Text,
				QuickAction::Upload,
			],
		}
	}
}

impl MobileSettings {
	/// Gives a circle an action. If another circle has it, the two trade, so
	/// no action is ever on two circles.
	pub fn set_quick_action(&mut self, circle: usize, action: QuickAction) {
		if circle >= self.quick_menu.len() {
			return;
		}
		match self.quick_menu.iter().position(|other| *other == action) {
			Some(other) => self.quick_menu.swap(circle, other),
			None => self.quick_menu[circle] = action,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use QuickAction::{Event, Picture, Text, Upload, Voice};

	#[test]
	fn an_action_moves_between_circles_instead_of_being_doubled() {
		let mut settings = MobileSettings::default();
		settings.set_quick_action(3, Event);
		assert_eq!(settings.quick_menu, [Voice, Picture, Text, Event]);
		settings.set_quick_action(0, Event);
		assert_eq!(settings.quick_menu, [Event, Picture, Text, Voice]);
		settings.set_quick_action(0, Event);
		assert_eq!(settings.quick_menu, [Event, Picture, Text, Voice]);
		settings.set_quick_action(4, Upload);
		assert_eq!(settings.quick_menu, [Event, Picture, Text, Voice]);
	}

	#[test]
	fn every_label_contains_the_word_in_its_circle() {
		for action in QuickAction::ALL {
			let (label, name) = (action.label().to_lowercase(), action.name().to_lowercase());
			assert!(label.contains(&name), "{label}: {name}");
		}
	}

	#[test]
	fn the_circles_are_kept_in_the_database() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		crate::settings::update(&path, |config: &mut crate::config::Config| {
			assert_eq!(config.mobile, MobileSettings::default());
			config.mobile.set_quick_action(1, Event);
		})
		.unwrap();
		let loaded = crate::settings::load::<crate::config::Config>(&path, |_| {}).unwrap();
		assert_eq!(loaded.value.mobile.quick_menu, [Voice, Event, Text, Upload]);

		// A circle a newer version stored puts the usual four back, and
		// leaves every other setting alone.
		crate::settings::save(
			&path,
			&serde_json::json!({}),
			&serde_json::json!({
				"mobile": {"quick_menu": ["voice", "hologram", "text", "upload"]},
				"calendar": {"day_end_hour": 3},
			}),
		)
		.unwrap();
		let loaded = crate::settings::load::<crate::config::Config>(&path, |_| {}).unwrap();
		assert_eq!(loaded.value.mobile, MobileSettings::default());
		assert_eq!(loaded.value.calendar.day_end_hour, 3);
		assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
	}
}

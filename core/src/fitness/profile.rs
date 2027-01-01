// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `UserPreferences.kt` and `TrackStyles.kt`.

//! The Fitness Tracker's settings: those shared by every device, and those of
//! the phone that records.

use serde::{Deserialize, Serialize};

use crate::plus_menu::{Bubbles, CardioBubble};

use super::info::{Fact, Info};
use super::steps::Threshold;

/// When a recording begins once the countdown is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartMode {
	#[default]
	Instant,
	/// As soon as the position is good.
	Gps,
	/// As soon as the phone moves.
	Move,
}

impl StartMode {
	pub const ALL: [Self; 3] = [Self::Instant, Self::Gps, Self::Move];

	pub fn label(self) -> &'static str {
		match self {
			Self::Instant => "At once",
			Self::Gps => "Wait for GPS",
			Self::Move => "When I move",
		}
	}
}

/// When announcements are spoken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aloud {
	Never,
	#[default]
	Headphones,
	Always,
}

impl Aloud {
	pub const ALL: [Self; 3] = [Self::Never, Self::Headphones, Self::Always];

	pub fn label(self) -> &'static str {
		match self {
			Self::Never => "Never",
			Self::Headphones => "With headphones",
			Self::Always => "Always",
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
	pub aloud: Aloud,
	/// Says nothing during a call.
	pub quiet_in_calls: bool,
	/// Minutes between announcements; 0 for none by time.
	pub every_minutes: u32,
	/// Kilometers or miles between them; 0 for none by distance.
	pub every_distance: f64,
	/// What they say.
	pub say: Vec<Info>,
	/// Whether durations have their seconds.
	pub seconds: bool,
	/// Started, paused, resumed, stopped.
	pub actions: bool,
	/// The signal was lost or found.
	pub gps: bool,
	pub countdown: bool,
	/// Warns below and above these speeds, in meters per second.
	pub warn_slow: bool,
	pub slow: f64,
	pub warn_fast: bool,
	pub fast: f64,
}

impl Default for Voice {
	fn default() -> Self {
		Self {
			aloud: Aloud::Headphones,
			quiet_in_calls: true,
			every_minutes: 0,
			every_distance: 0.0,
			say: vec![
				Info::Duration,
				Info::Distance,
				Info::Speed,
				Info::Repetitions,
			],
			seconds: false,
			actions: true,
			gps: true,
			countdown: true,
			warn_slow: false,
			slow: 2.0,
			warn_fast: false,
			fast: 3.0,
		}
	}
}

/// Which map is under a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapStyle {
	#[default]
	Standard,
	Humanitarian,
	/// Mapbox Outdoors, with the token that searches for places too.
	Mapbox,
	/// Drawn on the phone from files in its map folder.
	Offline,
	/// The route alone, asking no server for anything.
	Blank,
}

impl MapStyle {
	pub const ALL: [Self; 5] = [
		Self::Standard,
		Self::Humanitarian,
		Self::Mapbox,
		Self::Offline,
		Self::Blank,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Standard => "OpenStreetMap",
			Self::Humanitarian => "Humanitarian",
			Self::Mapbox => "Mapbox",
			Self::Offline => "Offline maps",
			Self::Blank => "No map",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapTheme {
	Light,
	Dark,
	/// As the app is.
	#[default]
	Auto,
}

impl MapTheme {
	pub const ALL: [Self; 3] = [Self::Auto, Self::Light, Self::Dark];

	pub fn label(self) -> &'static str {
		match self {
			Self::Light => "Light",
			Self::Dark => "Dark",
			Self::Auto => "Like the app",
		}
	}
}

/// How a route is colored by a number along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteStyle {
	/// The activity's own color.
	Plain,
	#[default]
	PurpleRain,
	PinkMist,
	RainbowWarrior,
	HeightMap,
	BrightNight,
	Mondriaan,
}

impl RouteStyle {
	pub const ALL: [Self; 7] = [
		Self::Plain,
		Self::PurpleRain,
		Self::PinkMist,
		Self::RainbowWarrior,
		Self::HeightMap,
		Self::BrightNight,
		Self::Mondriaan,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Plain => "One color",
			Self::PurpleRain => "Purple rain",
			Self::PinkMist => "Pink mist",
			Self::RainbowWarrior => "Rainbow warrior",
			Self::HeightMap => "Height map",
			Self::BrightNight => "Bright night",
			Self::Mondriaan => "Mondriaan",
		}
	}

	/// The colors from the lowest value to the highest, and whether they run
	/// into each other. Without that, the first color is not used.
	fn palette(self) -> (&'static [u32], bool) {
		match self {
			Self::Plain => (&[], false),
			Self::PurpleRain => (
				&[
					0xf7fcfd, 0xe0ecf4, 0xbfd3e6, 0x9ebcda, 0x8c96c6, 0x8c6bb1, 0x88419d, 0x810f7c,
					0x4d004b,
				],
				true,
			),
			Self::PinkMist => (
				&[
					0xf7f4f9, 0xe7e1ef, 0xd4b9da, 0xc994c7, 0xdf65b0, 0xe7298a, 0xce1256, 0x980043,
					0x67001f,
				],
				false,
			),
			Self::RainbowWarrior => (&[0xed5f53, 0xede553, 0x53ede5, 0x1a1ee0, 0xe01a2e], true),
			Self::HeightMap => (
				&[
					0x000080, 0xc1ffff, 0xc8ffed, 0xc8ff9a, 0xc8ff14, 0x9dff14, 0x60ff14, 0x00f200,
					0x00dc00, 0xc5f300, 0xfff85d, 0xffe857, 0xffc84b, 0xffa83f, 0xff8833, 0xff6827,
					0xf2481b, 0xe2280f, 0xd20803, 0xbc0000, 0xa40000, 0x8c0000, 0x740000, 0x5c0000,
					0x440000, 0x2c0000, 0x200000,
				],
				true,
			),
			Self::BrightNight => (
				&[
					0xf0f2cd, 0xc9f28c, 0xa4f4ef, 0xcfd6f7, 0xe4cbf4, 0xf4c1e7, 0xddb8c2,
				],
				false,
			),
			Self::Mondriaan => (&[0xf2f215, 0xf2f215, 0x800000, 0x000080], false),
		}
	}

	/// The color at `share` (0 to 1) of the way from the lowest value to the
	/// highest, or `None` for a style of one color.
	pub fn color(self, share: f64) -> Option<u32> {
		let (colors, blend) = self.palette();
		if colors.len() < 2 {
			return None;
		}
		let share = if share.is_finite() {
			share.clamp(0.0, 1.0)
		} else {
			0.0
		};
		let along = share * (colors.len() - 1) as f64;
		let index = (along as usize).min(colors.len() - 2);
		if !blend {
			return Some(colors[index + 1]);
		}
		let part = along - index as f64;
		let channel = |shift: u32| {
			let at = |color: u32| f64::from((color >> shift) & 0xff);
			let value = at(colors[index]) + (at(colors[index + 1]) - at(colors[index])) * part;
			(value.round() as u32) << shift
		};
		Some(channel(16) | channel(8) | channel(0))
	}
}

/// Where a route is colored by a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteStyleUse {
	Always,
	/// Only beside its chart.
	#[default]
	Chart,
	Never,
}

impl RouteStyleUse {
	pub const ALL: [Self; 3] = [Self::Always, Self::Chart, Self::Never];

	pub fn label(self) -> &'static str {
		match self {
			Self::Always => "Always",
			Self::Chart => "Beside charts",
			Self::Never => "Never",
		}
	}
}

/// How far a route may be seen on OpenStreetMap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceVisibility {
	Identifiable,
	Trackable,
	#[default]
	Private,
}

impl TraceVisibility {
	pub const ALL: [Self; 3] = [Self::Private, Self::Trackable, Self::Identifiable];

	pub fn label(self) -> &'static str {
		match self {
			Self::Identifiable => "Identifiable",
			Self::Trackable => "Trackable",
			Self::Private => "Private",
		}
	}

	pub fn note(self) -> &'static str {
		match self {
			Self::Identifiable => "Listed publicly under your name, with times",
			Self::Trackable => "Points are public with their times, but not your name",
			Self::Private => "Points are public without order, times or your name",
		}
	}

	pub fn key(self) -> &'static str {
		match self {
			Self::Identifiable => "identifiable",
			Self::Trackable => "trackable",
			Self::Private => "private",
		}
	}
}

/// What every device shares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	pub step_length_m: f64,
	/// Whether the hint about the weight was answered.
	pub welcomed: bool,

	pub start: StartMode,
	pub countdown_seconds: u32,
	pub auto_pause: bool,
	/// Minutes of standing still that end a workout; 0 for never.
	pub auto_stop_minutes: u32,
	/// Averages the current speed over `speed_seconds`.
	pub smooth_speed: bool,
	pub speed_seconds: u32,
	/// Whether intervals go on while a workout is paused.
	pub intervals_in_pauses: bool,
	pub ask_for_comment: bool,
	/// The numbers under the time while recording.
	pub slots: [Info; 4],
	pub voice: Voice,

	pub map: MapStyle,
	pub map_theme: MapTheme,
	pub route: RouteStyle,
	pub route_use: RouteStyleUse,

	/// The numbers on a shared picture.
	pub share: [Fact; 3],

	/// Steps a day to reach, or 0 for no goal.
	pub step_goal: u32,
	/// Registered with OpenStreetMap by whoever uses it; see the docs.
	pub osm_client: String,
	pub osm_visibility: TraceVisibility,
	pub osm_cut_ends: bool,
	/// What the + between the tabs fans out.
	pub plus_menu: Bubbles<CardioBubble>,
}

impl Settings {
	/// The goal to begin with.
	pub const STEP_GOAL: u32 = 10_000;
	const GLANCE: [Info; 4] = [Info::Distance, Info::Elevation, Info::Speed, Info::Energy];

	/// Adopt the current layout for the old factory preset, but keep custom slots.
	pub fn recording_slots(&self) -> [Info; 4] {
		const OLD: [Info; 4] = [Info::Distance, Info::Energy, Info::MeanSpeed, Info::Pause];
		if self.slots == OLD {
			Self::GLANCE
		} else {
			self.slots
		}
	}

	pub fn set_recording_slot(&mut self, index: usize, info: Info) {
		self.slots = self.recording_slots();
		self.slots[index] = info;
	}
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			step_length_m: 0.79,
			welcomed: false,
			start: StartMode::Instant,
			countdown_seconds: 0,
			auto_pause: true,
			auto_stop_minutes: 20,
			smooth_speed: false,
			speed_seconds: 15,
			intervals_in_pauses: true,
			ask_for_comment: true,
			slots: Self::GLANCE,
			voice: Voice::default(),
			map: MapStyle::Standard,
			map_theme: MapTheme::Auto,
			route: RouteStyle::PurpleRain,
			route_use: RouteStyleUse::Chart,
			share: [Fact::Distance, Fact::Pace, Fact::Duration],
			step_goal: Self::STEP_GOAL,
			osm_client: String::new(),
			osm_visibility: TraceVisibility::Private,
			osm_cut_ends: true,
			plus_menu: Bubbles::default(),
		}
	}
}

/// What is this phone's alone: its sensors and folders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
	/// Counts steps all day.
	pub count_steps: bool,
	/// Records by itself when steps come fast for a while.
	pub record_alone: bool,
	pub threshold: Threshold,
	pub on_lock_screen: bool,
	pub volume_zoom: bool,
	/// The heart rate sensor used last.
	pub heart_sensor: String,
	pub heart_sensor_name: String,
	/// The folder with offline maps, as the phone names it.
	pub map_folder: String,
	pub map_folder_name: String,
}

impl Default for DeviceSettings {
	fn default() -> Self {
		Self {
			count_steps: false,
			record_alone: false,
			threshold: Threshold::Medium,
			on_lock_screen: false,
			volume_zoom: true,
			heart_sensor: String::new(),
			heart_sensor_name: String::new(),
			map_folder: String::new(),
			map_folder_name: String::new(),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn settings_of_an_older_build_get_what_they_lack() {
		let read: Settings =
			serde_json::from_str("{\"units\":\"imperial\",\"step_goal\":8000}").unwrap();
		assert_eq!(read.step_goal, 8000);
		assert!(read.auto_pause && read.osm_cut_ends);
		assert_eq!(read.slots, Settings::default().slots);
		let device: DeviceSettings = serde_json::from_str("{}").unwrap();
		assert_eq!(device, DeviceSettings::default());
		assert!(!device.count_steps && !device.record_alone);
	}

	#[test]
	fn the_glance_layout_upgrades_the_old_preset_but_not_custom_slots() {
		let old = [Info::Distance, Info::Energy, Info::MeanSpeed, Info::Pause];
		let mut settings = Settings {
			slots: old,
			..Settings::default()
		};
		assert_eq!(settings.recording_slots(), Settings::GLANCE);
		settings.set_recording_slot(1, Info::Heart);
		assert_eq!(
			settings.recording_slots(),
			[Info::Distance, Info::Heart, Info::Speed, Info::Energy]
		);
		let mut custom = old;
		custom[3] = Info::Ascent;
		settings.slots = custom;
		assert_eq!(settings.recording_slots(), custom);
	}

	#[test]
	fn a_route_takes_its_colors_from_low_to_high() {
		assert_eq!(RouteStyle::Plain.color(0.5), None);
		assert_eq!(RouteStyle::PurpleRain.color(0.0), Some(0xf7fcfd));
		assert_eq!(RouteStyle::PurpleRain.color(1.0), Some(0x4d004b));
		assert_eq!(RouteStyle::Mondriaan.color(0.0), Some(0xf2f215));
		assert_eq!(RouteStyle::Mondriaan.color(1.0), Some(0x000080));
		for style in RouteStyle::ALL {
			for share in [-1.0, 0.33, 2.0, f64::NAN] {
				assert_eq!(style.color(share).is_none(), style == RouteStyle::Plain);
			}
		}
	}
}

//! Shared wake-up alarm settings. Android handles scheduling and ringing.

use serde::{Deserialize, Serialize};

use crate::reminders::Sound;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
	pub id: u64,
	pub enabled: bool,
	/// Negative before wake-up, zero on time, positive afterwards.
	pub offset_minutes: i32,
	pub sound: Sound,
	pub volume: u8,
	/// Vibrate the phone while the alarm rings.
	pub vibrate: bool,
	/// How hard to vibrate. Kept while vibration is off, so turning it back on
	/// restores the last choice.
	pub vibration: Vibration,
	/// Start the sound silent and raise it to `volume` over `fade_in_ms`.
	pub fade_in: bool,
	/// How long the fade-in takes. Read it through [`fade_in_ms`], which keeps
	/// it within the slider's range and steps.
	pub fade_in_ms: u32,
}

impl Default for Alarm {
	fn default() -> Self {
		Self {
			id: 1,
			enabled: true,
			offset_minutes: 0,
			sound: Sound::Default,
			volume: 80,
			vibrate: false,
			vibration: Vibration::default(),
			fade_in: false,
			fade_in_ms: 5_000,
		}
	}
}

/// How hard the phone vibrates while an alarm rings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Vibration {
	Less,
	#[default]
	Standard,
	More,
}

impl Vibration {
	pub const ALL: [Self; 3] = [Self::Less, Self::Standard, Self::More];

	pub fn label(self) -> &'static str {
		match self {
			Self::Less => "Less",
			Self::Standard => "Standard",
			Self::More => "More",
		}
	}
}

impl std::fmt::Display for Vibration {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// The shortest and longest fade-in, and the step between choices.
pub const FADE_IN_MIN_MS: u32 = 1_000;
pub const FADE_IN_MAX_MS: u32 = 10_000;
pub const FADE_IN_STEP_MS: u32 = 500;

/// A fade-in length moved into 1–10 seconds and onto the nearest half second,
/// so a hand-edited or out-of-date setting still rings sensibly.
pub fn fade_in_ms(ms: u32) -> u32 {
	let clamped = ms.clamp(FADE_IN_MIN_MS, FADE_IN_MAX_MS);
	(clamped + FADE_IN_STEP_MS / 2) / FADE_IN_STEP_MS * FADE_IN_STEP_MS
}

/// The fade-in slider's label, such as `Fade-in · 2.5 s`.
pub fn fade_in_label(ms: u32) -> String {
	format!("Fade-in · {} s", fade_in_ms(ms) as f32 / 1000.0)
}

impl Alarm {
	/// How the phone should vibrate while this alarm rings, if at all.
	pub fn ringing_vibration(&self) -> Option<Vibration> {
		self.vibrate.then_some(self.vibration)
	}

	/// How long the phone should take to fade the sound in; zero for no fade.
	pub fn ringing_fade_in_ms(&self) -> u32 {
		if self.fade_in {
			fade_in_ms(self.fade_in_ms)
		} else {
			0
		}
	}

	/// Time relative to wake-up (T), e.g. "T-20m", "T-0" or "T+5m".
	pub fn timing_label(&self) -> String {
		timing_label(self.offset_minutes)
	}

	pub fn summary(&self) -> String {
		format!("At {}, play {}", self.timing_label(), self.sound.label())
	}
}

fn timing_label(offset_minutes: i32) -> String {
	match offset_minutes {
		0 => "T-0".to_owned(),
		minutes if minutes < 0 => format!("T-{}m", minutes.unsigned_abs()),
		minutes => format!("T+{minutes}m"),
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SleepAnchor {
	Bedtime,
	WakeUp,
}

impl SleepAnchor {
	pub const ALL: [Self; 2] = [Self::Bedtime, Self::WakeUp];

	pub fn label(self) -> &'static str {
		match self {
			Self::Bedtime => "Go to bed",
			Self::WakeUp => "Wake up",
		}
	}

	pub fn on_time_label(self) -> &'static str {
		match self {
			Self::Bedtime => "At bedtime",
			Self::WakeUp => "On wake up",
		}
	}

	pub fn relative_label(self) -> &'static str {
		match self {
			Self::Bedtime => "Relative to bedtime",
			Self::WakeUp => "Relative to wake up",
		}
	}

	pub fn minutes_label(self) -> &'static str {
		match self {
			Self::Bedtime => "Minutes from bedtime",
			Self::WakeUp => "Minutes from wake up",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneMode {
	Bedtime,
	AlarmsOnly,
	Off,
}

impl PhoneMode {
	pub const ALL: [Self; 3] = [Self::Bedtime, Self::AlarmsOnly, Self::Off];

	pub fn label(self) -> &'static str {
		match self {
			Self::Bedtime => "Zenosyne Bedtime",
			Self::AlarmsOnly => "Alarms only",
			Self::Off => "Off",
		}
	}
}

impl std::fmt::Display for PhoneMode {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

pub const AUTOMATIONS_INFO: &str = "Choose a mode for Go to bed or Wake up. Timing follows your sleep schedule and recorded sleep times. Off clears Zenosyne’s modes. Android’s built-in Bedtime mode belongs to Digital Wellbeing. These settings sync and run on Android 10 or later with Modes access.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Automation {
	pub id: u64,
	pub enabled: bool,
	pub anchor: SleepAnchor,
	pub offset_minutes: i32,
	pub mode: PhoneMode,
}

impl Automation {
	pub fn timing_label(&self) -> String {
		timing_label(self.offset_minutes)
	}
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Automations {
	pub rules: Vec<Automation>,
}

impl Automations {
	pub fn add(&mut self, anchor: SleepAnchor) -> u64 {
		let id = next_id(self.rules.iter().map(|rule| rule.id));
		self.rules.push(Automation {
			id,
			enabled: true,
			anchor,
			offset_minutes: 0,
			mode: match anchor {
				SleepAnchor::Bedtime => PhoneMode::Bedtime,
				SleepAnchor::WakeUp => PhoneMode::Off,
			},
		});
		id
	}
}

fn next_id(ids: impl Iterator<Item = u64>) -> u64 {
	let now = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.unwrap_or_default()
		.as_micros() as u64;
	now.max(ids.max().unwrap_or(0).saturating_add(1))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	pub alarms: Vec<Alarm>,
	/// Keep ringing the night's later alarms after one is stopped or the
	/// sleep is ended, instead of cancelling them.
	pub always_play_all: bool,
}

pub const ALWAYS_PLAY_ALL_LABEL: &str = "Always play all sleep alarms";

pub const ALWAYS_PLAY_ALL_INFO: &str = "Normally, stopping a morning alarm or ending your sleep records your wake-up time and cancels the rest of that night’s alarms. Turn this on to keep every enabled alarm ringing at its planned time anyway, for example as backups in case you fall back asleep. Only the first Stop records your wake-up time.";

impl Settings {
	pub fn any_enabled(&self) -> bool {
		self.alarms.iter().any(|alarm| alarm.enabled)
	}

	pub fn add(&mut self) -> u64 {
		let id = next_id(self.alarms.iter().map(|alarm| alarm.id));
		self.alarms.push(Alarm {
			id,
			..Alarm::default()
		});
		id
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{config::Config, settings};

	#[test]
	fn summary_is_relative_to_wake_up() {
		let at = |offset_minutes| Alarm {
			offset_minutes,
			..Alarm::default()
		};
		assert_eq!(at(-20).timing_label(), "T-20m");
		assert_eq!(at(0).timing_label(), "T-0");
		assert_eq!(at(5).timing_label(), "T+5m");
		assert_eq!(
			at(5).summary(),
			format!("At T+5m, play {}", Sound::Default.label())
		);
	}

	#[test]
	fn alarms_saved_before_vibration_and_fade_in_ring_as_they_did() {
		let old: Alarm = serde_json::from_value(serde_json::json!({
			"id": 7, "enabled": true, "offset_minutes": -10, "sound": {"kind": "default"}, "volume": 40,
		}))
		.unwrap();
		assert_eq!(old.ringing_vibration(), None);
		assert_eq!(old.ringing_fade_in_ms(), 0);
		assert_eq!(old.volume, 40);
	}

	#[test]
	fn vibration_and_fade_in_only_apply_while_switched_on() {
		let mut alarm = Alarm {
			vibration: Vibration::More,
			fade_in_ms: 2_500,
			..Alarm::default()
		};
		assert_eq!(alarm.ringing_vibration(), None);
		assert_eq!(alarm.ringing_fade_in_ms(), 0);
		alarm.vibrate = true;
		alarm.fade_in = true;
		assert_eq!(alarm.ringing_vibration(), Some(Vibration::More));
		assert_eq!(alarm.ringing_fade_in_ms(), 2_500);
		let json = serde_json::to_value(&alarm).unwrap();
		assert_eq!(json["vibration"], "more");
		assert_eq!(serde_json::from_value::<Alarm>(json).unwrap(), alarm);
	}

	#[test]
	fn fade_in_stays_between_one_and_ten_seconds_in_half_seconds() {
		assert_eq!(fade_in_ms(0), 1_000);
		assert_eq!(fade_in_ms(1_000), 1_000);
		assert_eq!(fade_in_ms(1_240), 1_000);
		assert_eq!(fade_in_ms(1_250), 1_500);
		assert_eq!(fade_in_ms(9_800), 10_000);
		assert_eq!(fade_in_ms(60_000), 10_000);
		assert_eq!(fade_in_label(1_000), "Fade-in · 1 s");
		assert_eq!(fade_in_label(2_500), "Fade-in · 2.5 s");
		assert_eq!(fade_in_label(10_000), "Fade-in · 10 s");
	}

	#[test]
	fn sleep_alarm_rows_preserve_other_alarms_and_concurrent_field_edits() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut desktop = Config::default();
		desktop.sleep_alarms.alarms.push(Alarm {
			id: 12,
			..Alarm::default()
		});
		settings::save(&path, &Config::default(), &desktop).unwrap();
		let baseline = desktop.clone();
		settings::update(&path, |phone: &mut Config| {
			phone.sleep_alarms.alarms[0].sound = Sound::Device {
				name: "Morning".into(),
				uri: "content://morning".into(),
			};
			phone.sleep_alarms.alarms.push(Alarm {
				id: 13,
				..Alarm::default()
			});
		})
		.unwrap();
		desktop.sleep_alarms.alarms[0].volume = 25;
		settings::save(&path, &baseline, &desktop).unwrap();
		let read = settings::load::<Config>(&path, |_| {}).unwrap().value;
		assert_eq!(read.sleep_alarms.alarms.len(), 2);
		assert_eq!(read.sleep_alarms.alarms[0].volume, 25);
		assert_eq!(read.sleep_alarms.alarms[0].sound.label(), "Morning");
		let db = rusqlite::Connection::open(&path).unwrap();
		let rows: i64 = db
			.query_row(
				"SELECT count(*) FROM settings WHERE key LIKE 'sleep_alarms.alarms/%'",
				[],
				|row| row.get(0),
			)
			.unwrap();
		assert_eq!(rows, 2, "one synced row per alarm");
		settings::update(&path, |phone: &mut Config| {
			phone.sleep_alarms.alarms.remove(0)
		})
		.unwrap();
		assert_eq!(
			settings::load::<Config>(&path, |_| {})
				.unwrap()
				.value
				.sleep_alarms
				.alarms[0]
				.id,
			13
		);
	}

	#[test]
	fn sleep_alarm_import_preserves_existing_edits_and_never_restores_deleted_alarms() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let legacy = directory.path().join("sleep-alarm-settings.json");
		let old = Settings {
			always_play_all: false,
			alarms: vec![
				Alarm {
					id: 12,
					offset_minutes: -20,
					volume: 25,
					..Alarm::default()
				},
				Alarm {
					id: 13,
					..Alarm::default()
				},
			],
		};
		let bytes = serde_json::to_vec(&old).unwrap();
		std::fs::write(&legacy, &bytes).unwrap();
		settings::update(&path, |config: &mut Config| {
			config.sleep_alarms.alarms.push(Alarm {
				id: 12,
				volume: 50,
				..Alarm::default()
			})
		})
		.unwrap();
		settings::import_sleep_alarms(&path, &legacy).unwrap();
		let read = settings::load::<Config>(&path, |_| {}).unwrap().value;
		assert_eq!(read.sleep_alarms.alarms.len(), 2);
		assert_eq!(read.sleep_alarms.alarms[0].volume, 50);
		assert!(legacy.with_extension("json.imported").exists());
		settings::update(&path, |config: &mut Config| {
			config.sleep_alarms.alarms.clear()
		})
		.unwrap();
		std::fs::write(&legacy, bytes).unwrap();
		settings::import_sleep_alarms(&path, &legacy).unwrap();
		assert!(
			settings::load::<Config>(&path, |_| {})
				.unwrap()
				.value
				.sleep_alarms
				.alarms
				.is_empty()
		);
	}
}

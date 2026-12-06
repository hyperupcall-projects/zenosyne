//! The shared `slack.*` settings: when Zenosyne changes the Slack status, what
//! it changes it to, and when it pauses Slack notifications.
//!
//! The desktop works out what Slack should show from these settings and from
//! what is happening now ([`Focus`]), and sends the result ([`Wanted`]) to the
//! Slack bridge (`slack/src/focus.ts`), which holds the Slack tokens. Every
//! change it asks for carries an end time, so Slack clears it by itself if
//! Zenosyne or the bridge stops.

use std::path::Path;

use chrono::{DateTime, Duration, Local, Timelike};
use serde::{Deserialize, Serialize};

use crate::calendar;
use crate::config::CalendarSettings;

/// The socket the Slack bridge listens on, in the runtime directory.
pub const SOCKET: &str = "zenosyne-slack.sock";

/// A routine has no end time, so its status is held for this long at a time
/// and renewed while it lasts. Rounded up to [`LEASE_STEP`], so the bridge
/// sees a new end time (and calls Slack) only once per step.
const LEASE_MINUTES: i64 = 15;
const LEASE_STEP_MINUTES: u32 = 10;

/// The status text used unless a custom one is chosen.
pub const DEFAULT_STATUS_TEXT: &str = "Focusing with Zenosyne";

/// The moments a Slack change applies in. Either, both or neither.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct When {
	pub time_block: bool,
	pub routine: bool,
}

impl When {
	/// Whether the change applies at all.
	pub fn any(self) -> bool {
		self.time_block || self.routine
	}
}

/// The emoji a custom status can show, stored as Slack's name for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusEmoji {
	Rocket,
	Book,
	Books,
	Dart,
	#[default]
	PersonInLotusPosition,
	NerdFace,
	Technologist,
}

impl StatusEmoji {
	pub const ALL: [Self; 7] = [
		Self::Rocket,
		Self::Book,
		Self::Books,
		Self::Dart,
		Self::PersonInLotusPosition,
		Self::NerdFace,
		Self::Technologist,
	];

	/// The emoji itself, as it is shown.
	pub fn glyph(self) -> &'static str {
		match self {
			Self::Rocket => "🚀",
			Self::Book => "📖",
			Self::Books => "📚",
			Self::Dart => "🎯",
			Self::PersonInLotusPosition => "🧘",
			Self::NerdFace => "🤓",
			Self::Technologist => "🧑‍💻",
		}
	}

	/// Slack's `status_emoji`, as in `:rocket:`.
	pub fn shortcode(self) -> &'static str {
		match self {
			Self::Rocket => ":rocket:",
			Self::Book => ":book:",
			Self::Books => ":books:",
			Self::Dart => ":dart:",
			Self::PersonInLotusPosition => ":person_in_lotus_position:",
			Self::NerdFace => ":nerd_face:",
			Self::Technologist => ":technologist:",
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlackSettings {
	/// When the Slack status is changed.
	pub status_when: When,
	/// Whether the status uses [`Self::status_text`] and
	/// [`Self::status_emoji`] rather than the defaults.
	pub custom_status: bool,
	pub status_emoji: StatusEmoji,
	pub status_text: String,
	/// When Slack notifications are paused.
	pub pause_notifications_when: When,
}

impl Default for SlackSettings {
	fn default() -> Self {
		Self {
			status_when: When::default(),
			custom_status: false,
			status_emoji: StatusEmoji::default(),
			status_text: DEFAULT_STATUS_TEXT.to_owned(),
			pause_notifications_when: When::default(),
		}
	}
}

impl SlackSettings {
	pub fn is_default(&self) -> bool {
		*self == Self::default()
	}

	/// The status to set: the custom one when chosen, otherwise the default.
	/// Blank custom text falls back to the default text.
	pub fn status(&self) -> (StatusEmoji, &str) {
		if !self.custom_status {
			return (StatusEmoji::default(), DEFAULT_STATUS_TEXT);
		}
		let text = self.status_text.trim();
		let text = if text.is_empty() {
			DEFAULT_STATUS_TEXT
		} else {
			text
		};
		(self.status_emoji, text)
	}
}

/// What is happening now, as far as Slack is concerned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Focus {
	/// When the time block under way ends, if one is.
	pub time_block_until: Option<DateTime<Local>>,
	/// Whether a routine is in progress.
	pub routine: bool,
}

/// The status Zenosyne wants Slack to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
	pub text: String,
	/// Slack's name for the emoji, as in `:rocket:`.
	pub emoji: String,
	/// When Slack should clear it, in Unix seconds.
	pub until: i64,
}

/// What Zenosyne wants Slack to do now: the message the bridge receives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
	pub status: Option<Status>,
	/// Pause notifications until then, in Unix seconds.
	pub pause_until: Option<i64>,
}

impl Wanted {
	pub fn is_empty(&self) -> bool {
		self.status.is_none() && self.pause_until.is_none()
	}
}

/// How long a routine's changes are held from `now`: [`LEASE_MINUTES`],
/// rounded up to the next [`LEASE_STEP_MINUTES`].
pub fn routine_lease(now: DateTime<Local>) -> DateTime<Local> {
	let later = now + Duration::minutes(LEASE_MINUTES);
	let past_step = later.minute() % LEASE_STEP_MINUTES;
	let rounded = later
		.with_second(0)
		.and_then(|t| t.with_nanosecond(0))
		.unwrap_or(later);
	if past_step == 0 && later == rounded {
		later
	} else {
		rounded + Duration::minutes(i64::from(LEASE_STEP_MINUTES - past_step))
	}
}

impl When {
	/// When a change for these moments ends, given what is happening now.
	fn until(self, focus: Focus, now: DateTime<Local>) -> Option<DateTime<Local>> {
		let block = focus
			.time_block_until
			.filter(|end| self.time_block && *end > now);
		let routine = (self.routine && focus.routine).then(|| routine_lease(now));
		block.max(routine)
	}
}

impl SlackSettings {
	/// What Slack should do now.
	pub fn wanted(&self, focus: Focus, now: DateTime<Local>) -> Wanted {
		let status = self.status_when.until(focus, now).map(|until| {
			let (emoji, text) = self.status();
			Status {
				text: text.to_owned(),
				emoji: emoji.shortcode().to_owned(),
				until: until.timestamp(),
			}
		});
		Wanted {
			status,
			pause_until: self
				.pause_notifications_when
				.until(focus, now)
				.map(|until| until.timestamp()),
		}
	}
}

/// When the time block under way at `now` ends, read from the day cache.
/// Back-to-back blocks are found one at a time, as each begins.
pub fn time_block_until(
	database: &Path,
	settings: &CalendarSettings,
	now: DateTime<Local>,
) -> Result<Option<DateTime<Local>>, String> {
	let day_end_hour = settings.day_start_hour();
	let today = calendar::day_at(now, day_end_hour);
	let dates: Vec<_> = [today.pred_opt(), Some(today), today.succ_opt()]
		.into_iter()
		.flatten()
		.collect();
	let read = calendar::repository::read(database, &dates, day_end_hour)?;
	let calendars = read.snapshot.calendars;
	let mut settings = settings.clone();
	if settings.app_calendar.is_none() {
		settings.app_calendar = calendars
			.iter()
			.find(|calendar| calendar.is_app_calendar(&settings))
			.map(|calendar| calendar.id.clone());
	}
	Ok(read
		.snapshot
		.events
		.iter()
		.filter(|event| calendar::event_enabled(&calendars, event, &settings))
		.filter(|event| crate::timeblocking::is_block(event, &settings))
		.filter(|event| event.start <= now && now < event.end)
		.map(|event| event.end)
		.max())
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::TimeZone;

	fn at(hour: u32, minute: u32, second: u32) -> DateTime<Local> {
		Local
			.with_ymd_and_hms(2026, 12, 5, hour, minute, second)
			.single()
			.unwrap()
	}

	#[test]
	fn a_routine_is_held_in_steps_so_slack_is_not_called_every_poll() {
		assert_eq!(routine_lease(at(9, 0, 0)), at(9, 20, 0));
		assert_eq!(routine_lease(at(9, 0, 1)), at(9, 20, 0));
		assert_eq!(routine_lease(at(9, 4, 59)), at(9, 20, 0));
		assert_eq!(routine_lease(at(9, 5, 0)), at(9, 20, 0));
		assert_eq!(routine_lease(at(9, 5, 1)), at(9, 30, 0));
		for second in (0..3600).step_by(7) {
			let now = at(9, 0, 0) + Duration::seconds(second);
			let lease = routine_lease(now);
			assert!(lease >= now + Duration::minutes(15), "{now}");
			assert!(lease < now + Duration::minutes(25), "{now}");
		}
	}

	#[test]
	fn each_change_follows_its_own_moments() {
		let now = at(10, 0, 0);
		let block_end = at(11, 0, 0);
		let settings = SlackSettings {
			status_when: When {
				time_block: true,
				routine: false,
			},
			pause_notifications_when: When {
				time_block: false,
				routine: true,
			},
			..SlackSettings::default()
		};
		assert!(settings.wanted(Focus::default(), now).is_empty());

		let in_block = Focus {
			time_block_until: Some(block_end),
			routine: false,
		};
		let wanted = settings.wanted(in_block, now);
		assert_eq!(
			wanted.status,
			Some(Status {
				text: DEFAULT_STATUS_TEXT.into(),
				emoji: ":person_in_lotus_position:".into(),
				until: block_end.timestamp(),
			})
		);
		assert_eq!(wanted.pause_until, None);

		let in_routine = Focus {
			time_block_until: None,
			routine: true,
		};
		let wanted = settings.wanted(in_routine, now);
		assert_eq!(wanted.status, None);
		assert_eq!(wanted.pause_until, Some(at(10, 20, 0).timestamp()));

		let both = SlackSettings {
			status_when: When {
				time_block: true,
				routine: true,
			},
			..settings
		};
		let wanted = both.wanted(
			Focus {
				time_block_until: Some(at(10, 5, 0)),
				routine: true,
			},
			now,
		);
		assert_eq!(
			wanted.status.unwrap().until,
			at(10, 20, 0).timestamp(),
			"the later end wins"
		);
		let ended = Focus {
			time_block_until: Some(now),
			routine: false,
		};
		assert!(both.wanted(ended, now).is_empty());
	}

	#[test]
	fn the_bridge_reads_the_message_it_is_sent() {
		let wanted = Wanted {
			status: Some(Status {
				text: "Heads down".into(),
				emoji: ":books:".into(),
				until: 1_800_000_000,
			}),
			pause_until: None,
		};
		assert_eq!(
			serde_json::to_value(&wanted).unwrap(),
			serde_json::json!({
				"status": {"text": "Heads down", "emoji": ":books:", "until": 1_800_000_000},
				"pause_until": null,
			})
		);
	}

	#[test]
	fn the_default_status_is_used_until_customized() {
		let mut settings = SlackSettings {
			status_emoji: StatusEmoji::Books,
			status_text: "Deep work".into(),
			..SlackSettings::default()
		};
		assert_eq!(
			settings.status(),
			(StatusEmoji::PersonInLotusPosition, DEFAULT_STATUS_TEXT)
		);
		settings.custom_status = true;
		assert_eq!(settings.status(), (StatusEmoji::Books, "Deep work"));
		settings.status_text = "  ".into();
		assert_eq!(settings.status(), (StatusEmoji::Books, DEFAULT_STATUS_TEXT));
	}

	#[test]
	fn settings_round_trip_with_readable_names() {
		let settings = SlackSettings {
			status_when: When {
				time_block: true,
				routine: false,
			},
			custom_status: true,
			status_emoji: StatusEmoji::PersonInLotusPosition,
			status_text: "Heads down".into(),
			pause_notifications_when: When {
				time_block: true,
				routine: true,
			},
		};
		let json = serde_json::to_value(&settings).unwrap();
		assert_eq!(json["status_emoji"], "person_in_lotus_position");
		assert_eq!(json["status_when"]["time_block"], true);
		assert_eq!(
			serde_json::from_value::<SlackSettings>(json).unwrap(),
			settings
		);
		assert!(SlackSettings::default().is_default());
	}
}

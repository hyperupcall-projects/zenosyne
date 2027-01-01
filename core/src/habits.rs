//! Habits, modelled on Loop Habit Tracker.
//!
//! A [`Habit`] is a goal ("every Monday", "2 times a week") with a day-by-day
//! record of whether it happened. It is independent of the calendar: any number
//! of habit events can point at one through their `ttHabit` property, and a
//! habit needs no event at all.
//!
//! Interval snapping, scores and streaks follow Loop's `EntryList`, `ScoreList`
//! and `StreakList`, so a record scores the same here as in Loop. Added to that:
//! a times-per-day goal, a goal on chosen weekdays, an "Avoided it" habit that is
//! a success on every day it is not done, recording how many times a day it was
//! done, and skip days and question marks being set per habit.
//!
//! A habit's [`Kind`] alone decides what counts as success. Any habit can also
//! record a number each day, with a target ([`Measure`]). That is kept for the
//! Value chart and never changes the score.
//!
//! A habit can also have a rule that marks its days from a number recorded
//! elsewhere, such as protein from the food diary (see
//! [`crate::metrics::habits`]). What is marked by hand wins over it.

pub mod day_mark;
mod events;
pub mod store;
pub mod tracker;

use std::borrow::Cow;
use std::collections::BTreeMap;

use chrono::{Datelike, Duration, Months, NaiveDate, NaiveTime, Timelike, Weekday};
use serde::{Deserialize, Serialize};

use crate::metrics::habits::{HabitRule, Measured};

/// The Google extended property naming the habit an event belongs to.
pub const LINK_PROPERTY: &str = "ttHabit";

/// The habit one occurrence counts towards instead of its series', set by
/// saving the habit for "this event" only. Empty is no habit. It is separate
/// from [`LINK_PROPERTY`] because a completed occurrence keeps a stale copy
/// of that, so only this one can be taken as the occurrence's own choice.
pub const OCCURRENCE_LINK_PROPERTY: &str = "ttHabitOccurrence";

/// What counts as success.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
	/// Doing it is the goal. Doing it again on the same day is noted, but the
	/// day counts the same.
	#[default]
	Yes,
	/// Never doing it is the goal, so every day it is not done is a success.
	No,
}

impl Kind {
	pub fn label(self) -> &'static str {
		match self {
			Self::Yes => "Did it",
			Self::No => "Avoided it",
		}
	}
}

/// A number recorded alongside a habit, such as miles run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measure {
	#[serde(default)]
	pub unit: String,
	#[serde(default)]
	pub target: Option<f64>,
	/// The period the target covers, and the Value chart adds up: 1, 7 or 30 days.
	#[serde(default = "one_day")]
	pub days: u32,
}

fn one_day() -> u32 {
	1
}

impl Measure {
	/// The period of the Value chart.
	pub fn bucket(&self) -> Bucket {
		match self.days {
			0 | 1 => Bucket::Day,
			2..=7 => Bucket::Week,
			_ => Bucket::Month,
		}
	}

	/// The target in words. Doing more of what is wanted is better, and doing
	/// more of what is being avoided is worse, so the side follows from the kind.
	pub fn label(&self, kind: Kind) -> String {
		let unit = if self.unit.is_empty() {
			String::new()
		} else {
			format!(" {}", self.unit)
		};
		let Some(target) = self.target else {
			return if self.unit.is_empty() {
				"Tracking a value".to_owned()
			} else {
				format!("Tracking{unit}")
			};
		};
		let side = match kind {
			Kind::Yes => "At least",
			Kind::No => "At most",
		};
		let period = match self.bucket() {
			Bucket::Day => "day",
			Bucket::Week => "week",
			_ => "month",
		};
		format!("{side} {}{unit} per {period}", format_amount(target))
	}
}

/// How a habit's days are drawn in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icons {
	/// A check, a cross and a question mark.
	#[default]
	Symbols,
	/// A happy face, a disappointed face and a questioning face.
	Faces,
}

/// How often a habit is meant to happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
	/// `times` in every `days` days. Covers every day, every X days, X times
	/// per week (`days` 7), X times per month (`days` 30) and X times in Y days.
	Interval { times: u32, days: u32 },
	/// More than once on each day.
	TimesPerDay { times: u32 },
	/// On these weekdays, Monday first.
	Weekdays { days: [bool; 7] },
}

impl Default for Frequency {
	fn default() -> Self {
		Self::DAILY
	}
}

impl Frequency {
	pub const DAILY: Self = Self::Interval { times: 1, days: 1 };

	/// The goal as repetitions over days, which is what scores are based on.
	pub fn fraction(self) -> (u32, u32) {
		match self {
			Self::Interval { times, days } if times >= days => (1, 1),
			Self::Interval { times, days } => (times.max(1), days.max(1)),
			Self::TimesPerDay { .. } => (1, 1),
			Self::Weekdays { days } => {
				let count = days.iter().filter(|on| **on).count() as u32;
				if count >= 7 {
					(1, 1)
				} else {
					(count.max(1), 7)
				}
			}
		}
	}

	pub fn as_f64(self) -> f64 {
		let (times, days) = self.fraction();
		f64::from(times) / f64::from(days)
	}

	/// How many repetitions make one day complete.
	pub fn per_day(self) -> u32 {
		match self {
			Self::TimesPerDay { times } => times.max(1),
			_ => 1,
		}
	}

	/// The goal in the words Loop's habit screen uses.
	pub fn label(self) -> String {
		match self {
			Self::Interval { times, days } if times >= days => "Every day".to_owned(),
			Self::Interval { times: 1, days: 7 } => "Every week".to_owned(),
			Self::Interval { times: 1, days: 30 } => "Every month".to_owned(),
			Self::Interval { times: 1, days } => format!("Every {days} days"),
			Self::Interval { times, days: 7 } => format!("{times} times per week"),
			Self::Interval { times, days: 30 } => format!("{times} times per month"),
			Self::Interval { times, days } => format!("{times} times in {days} days"),
			Self::TimesPerDay { times } => format!("{times} times per day"),
			Self::Weekdays { days } => {
				const NAMES: [&str; 7] = [
					"Monday",
					"Tuesday",
					"Wednesday",
					"Thursday",
					"Friday",
					"Saturday",
					"Sunday",
				];
				let picked: Vec<&str> = NAMES
					.iter()
					.zip(days)
					.filter(|(_, on)| *on)
					.map(|(name, _)| *name)
					.collect();
				match picked.as_slice() {
					[] => "No days chosen".to_owned(),
					[_, _, _, _, _, _, _] => "Every day".to_owned(),
					[one] => format!("Every {one}"),
					many => {
						let short: Vec<&str> = many.iter().map(|name| &name[..3]).collect();
						format!("Every {}", short.join(", "))
					}
				}
			}
		}
	}

	/// Why this goal cannot be saved, if it cannot.
	pub fn validate(self) -> Result<(), String> {
		match self {
			Self::Interval { times: 0, .. } | Self::Interval { days: 0, .. } => {
				Err("A frequency needs numbers above zero".to_owned())
			}
			Self::TimesPerDay { times: 0 } => {
				Err("A frequency needs numbers above zero".to_owned())
			}
			Self::Weekdays { days } if !days.contains(&true) => {
				Err("Choose at least one day of the week".to_owned())
			}
			_ => Ok(()),
		}
	}
}

/// What was recorded for one day. A day with no record is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
	Yes,
	/// How many times it was done that day.
	Reps(u32),
	No,
	Skip,
}

/// What a day works out to, once the goal has been applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
	/// Done, by hand.
	Yes,
	/// Not done, but not expected either, as an earlier repetition covers it.
	Auto,
	/// Some but not all of a times-per-day goal.
	Partial(u32),
	/// Expected and not done.
	No,
	Skip,
	Unknown,
	/// On a "No" habit: not done, which is the goal.
	Clean,
	/// On a "No" habit: done this many times.
	Slipped(u32),
}

impl Status {
	/// What the day adds to the totals and charts.
	pub fn counted(self) -> f64 {
		match self {
			Self::Yes | Self::Clean => 1.0,
			_ => 0.0,
		}
	}

	/// Whether the day keeps a streak going.
	pub fn completed(self) -> bool {
		match self {
			Self::Yes | Self::Auto | Self::Skip | Self::Clean => true,
			Self::No | Self::Unknown | Self::Partial(_) | Self::Slipped(_) => false,
		}
	}
}

/// One Loop palette color, by index, so sorting by color matches Loop.
pub const PALETTE_SIZE: u8 = 20;
pub const DEFAULT_COLOR: u8 = 8;

/// Loop's light and dark palettes, as 0xRRGGBB.
const PALETTE: [(u32, u32); PALETTE_SIZE as usize] = [
	(0xD32F2F, 0xEF9A9A),
	(0xE64A19, 0xFFAB91),
	(0xF57C00, 0xFFCC80),
	(0xFF8F00, 0xFFECB3),
	(0xF9A825, 0xFFF59D),
	(0xAFB42B, 0xE6EE9C),
	(0x7CB342, 0xC5E1A5),
	(0x388E3C, 0x69F0AE),
	(0x00897B, 0x80CBC4),
	(0x00ACC1, 0x80DEEA),
	(0x039BE5, 0x81D4FA),
	(0x1976D2, 0x64B5F6),
	(0x303F9F, 0x9FA8DA),
	(0x5E35B1, 0xB39DDB),
	(0x8E24AA, 0xCE93D8),
	(0xD81B60, 0xF48FB1),
	(0x5D4037, 0xBCAAA4),
	(0x424242, 0xF5F5F5),
	(0x757575, 0xE0E0E0),
	(0x9E9E9E, 0x9E9E9E),
];

/// A palette color for a light or dark background.
pub fn palette_color(index: u8, dark: bool) -> crate::Color {
	let (light, night) = PALETTE[usize::from(index) % PALETTE.len()];
	let rgb = if dark { night } else { light };
	crate::Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn default_color() -> u8 {
	DEFAULT_COLOR
}

/// What was answered about a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
	/// It happened: a success on "Did it", a slip on "Avoided it".
	Done,
	/// It did not happen.
	NotDone,
	Skipped,
	/// Nothing is known, on a habit that shows question marks.
	Unanswered,
}

/// Everything that can be recorded for one day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayEntry {
	pub outcome: Outcome,
	/// How many times it happened, when it did.
	pub times: u32,
	/// How many times it was resisted, on an "Avoided it" habit.
	pub resisted: u32,
	pub value: Option<f64>,
}

/// One logged occurrence: when it happened and, on a habit that records a
/// number, how much (such as how many minutes it went on for), with a comment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
	/// Given when the entry is first logged ([`Habit::set_log`]) and kept
	/// through edits, so a changed entry stays the same stored row. Blank on
	/// an entry not logged yet, and on one from before entries had one:
	/// storage then works one out from what it records.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub id: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub at: Option<NaiveTime>,
	/// In the habit's unit, in thousandths, as `values` are.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub amount: Option<i64>,
	/// Blank for no comment.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub note: String,
}

impl LogEntry {
	pub fn new(at: Option<NaiveTime>, amount: Option<f64>) -> Self {
		Self {
			id: String::new(),
			at,
			amount: amount.map(|amount| (amount.max(0.0) * 1000.0).round() as i64),
			note: String::new(),
		}
	}

	/// The entry with a comment.
	pub fn with_note(mut self, note: impl Into<String>) -> Self {
		self.note = note.into();
		self
	}

	pub fn amount(&self) -> Option<f64> {
		self.amount.map(|amount| amount as f64 / 1000.0)
	}

	fn is_blank(&self) -> bool {
		self.at.is_none() && self.amount.is_none() && self.note.is_empty()
	}
}

/// A day's log: each time it happened (done, or slipped on a "No" habit) and
/// each time it was resisted. The counts in `marks` and `resisted` stay the
/// record; the log says when and how much. Counts from before entries were
/// logged have fewer entries than the count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayLog {
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub happened: Vec<LogEntry>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub resisted: Vec<LogEntry>,
}

impl DayLog {
	fn is_empty(&self) -> bool {
		self.happened.is_empty() && self.resisted.is_empty()
	}
}

/// A day's `count` entries in order of time, blank ones (from before entries
/// were logged) first. More entries than the count keeps the latest.
fn log_entries(count: u32, logged: &[LogEntry]) -> Vec<LogEntry> {
	let count = count as usize;
	let mut logged = logged.to_vec();
	logged.sort_by_key(|entry| entry.at);
	let kept = logged.len().min(count);
	let mut entries = vec![LogEntry::default(); count - kept];
	entries.extend_from_slice(&logged[logged.len() - kept..]);
	entries
}

/// Entries as they are stored: in order of time, blank ones left out, each
/// newly logged one given its ID.
fn stored_entries(entries: &[LogEntry]) -> Vec<LogEntry> {
	let mut entries: Vec<LogEntry> = entries
		.iter()
		.filter(|entry| !entry.is_blank())
		.cloned()
		.map(|mut entry| {
			if entry.id.is_empty() {
				entry.id = crate::habit_edit::new_id();
			}
			entry
		})
		.collect();
	entries.sort_by_key(|entry| entry.at);
	entries
}

/// Reads a time of day the way people type one: `20:05`, `8:05pm`, `8.05p`,
/// `11p`, `2 PM`, `805p`.
pub fn parse_log_time(text: &str) -> Option<NaiveTime> {
	let text: String = text
		.chars()
		.filter(|c| !c.is_whitespace())
		.collect::<String>()
		.to_ascii_lowercase();
	let (clock, pm) = if let Some(rest) = text.strip_suffix("pm").or(text.strip_suffix('p')) {
		(rest, Some(true))
	} else if let Some(rest) = text.strip_suffix("am").or(text.strip_suffix('a')) {
		(rest, Some(false))
	} else {
		(text.as_str(), None)
	};
	let (hour, minute) = match clock.split_once([':', '.']) {
		Some((hour, minute)) if minute.len() == 2 => (hour, minute),
		Some(_) => return None,
		None if clock.len() > 2 => clock.split_at(clock.len() - 2),
		None => (clock, "0"),
	};
	if hour.is_empty() || !(hour.chars().chain(minute.chars())).all(|c| c.is_ascii_digit()) {
		return None;
	}
	let mut hour: u32 = hour.parse().ok()?;
	let minute: u32 = minute.parse().ok()?;
	match pm {
		Some(_) if !(1..=12).contains(&hour) => return None,
		Some(true) if hour != 12 => hour += 12,
		Some(false) if hour == 12 => hour = 0,
		_ => {}
	}
	NaiveTime::from_hms_opt(hour, minute, 0)
}

/// Reads an amount, allowing a unit after it: `6`, `2.5`, `12m`, `20 mins`.
pub fn parse_log_amount(text: &str) -> Option<f64> {
	let text = text.trim();
	let split = text
		.find(|c: char| !(c.is_ascii_digit() || c == '.'))
		.unwrap_or(text.len());
	let (number, rest) = text.split_at(split);
	if !rest.chars().all(|c| c.is_alphabetic() || c.is_whitespace()) {
		return None;
	}
	number
		.parse::<f64>()
		.ok()
		.filter(|value| value.is_finite() && *value >= 0.0)
}

/// A time of day to the second, for logging something as it happens.
pub fn log_time(time: NaiveTime) -> NaiveTime {
	time.with_nanosecond(0).unwrap_or(time)
}

/// One habit: its goal, its settings and everything recorded for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Habit {
	pub id: String,
	pub name: String,
	#[serde(default)]
	pub kind: Kind,
	/// The day it was added, from which a "No" habit starts counting.
	#[serde(default)]
	pub created: Option<NaiveDate>,
	#[serde(default)]
	pub question: String,
	#[serde(default)]
	pub notes: String,
	#[serde(default = "default_color")]
	pub color: u8,
	#[serde(default)]
	pub frequency: Frequency,
	#[serde(default)]
	pub archived: bool,
	/// Clicking a done day offers "skipped" before "not done".
	#[serde(default)]
	pub skip_days: bool,
	/// Days with no record show a question mark rather than a cross.
	#[serde(default)]
	pub question_marks: bool,
	#[serde(default)]
	pub icons: Icons,
	#[serde(default)]
	pub marks: BTreeMap<NaiveDate, Mark>,
	/// On a "No" habit: how many times it came to mind on a day without being
	/// done. It is kept apart from `marks` so that it never changes the score.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub resisted: BTreeMap<NaiveDate, u32>,
	/// On a "No" habit: when each slip and resisted urge was logged.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub log: BTreeMap<NaiveDate, DayLog>,
	/// The [`Section`] it is listed under, by id.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub section: Option<String>,
	/// The number recorded each day, if this habit records one.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub measure: Option<Measure>,
	/// Each day's number in thousandths. It outlives `measure` being turned off.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub values: BTreeMap<NaiveDate, i64>,
	/// The life area it belongs to, or the generated Other area when unassigned.
	#[serde(
		default = "crate::config::other_area_id",
		deserialize_with = "crate::config::area_or_other"
	)]
	pub area: u64,
	/// Offered as the cause when a time block's focus is broken.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub distraction: bool,
	/// What marks its days by itself, if anything does (see
	/// [`crate::metrics::habits`]). [`store::Storage`] keeps it, in a table of
	/// its own.
	#[serde(skip)]
	pub rule: Option<HabitRule>,
	/// The days the rule marks, worked out when the habits are read and never
	/// saved. `marks` holds what was marked by hand, which wins.
	#[serde(skip)]
	pub measured: Option<Measured>,
}

impl Habit {
	pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
		Self {
			id: id.into(),
			name: name.into(),
			kind: Kind::Yes,
			created: None,
			question: String::new(),
			notes: String::new(),
			color: DEFAULT_COLOR,
			frequency: Frequency::DAILY,
			archived: false,
			skip_days: false,
			question_marks: false,
			icons: Icons::Symbols,
			marks: BTreeMap::new(),
			resisted: BTreeMap::new(),
			log: BTreeMap::new(),
			section: None,
			measure: None,
			values: BTreeMap::new(),
			area: crate::config::OTHER_AREA,
			distraction: false,
			rule: None,
			measured: None,
		}
	}

	/// Every mark, those of its rule included, as of `today`.
	fn all_marks(&self, today: NaiveDate) -> Cow<'_, BTreeMap<NaiveDate, Mark>> {
		match &self.measured {
			None => Cow::Borrowed(&self.marks),
			Some(measured) => {
				let mut marks: BTreeMap<NaiveDate, Mark> = measured.on(today).collect();
				marks.extend(&self.marks);
				Cow::Owned(marks)
			}
		}
	}

	/// The mark that stands for a day: the one made by hand, or its rule's.
	pub fn mark_on(&self, day: NaiveDate) -> Option<Mark> {
		self.marks.get(&day).copied().or_else(|| {
			let today = crate::clock::now().date_naive();
			self.measured.as_ref()?.mark(day, today)
		})
	}

	/// What marks its days by itself: "Protein at least 150 g a day".
	pub fn rule_label(&self) -> Option<String> {
		let rule = self.rule.as_ref()?;
		let metric = self.measured.as_ref()?.metric.as_ref()?;
		Some(rule.label(metric))
	}

	/// What to say about its rule where `day` is answered. An answer given by
	/// hand goes before the rule's.
	pub fn rule_note(&self, day: NaiveDate) -> Option<String> {
		let rule = self.rule_label()?;
		let by_rule = !self.marks.contains_key(&day) && self.mark_on(day).is_some();
		Some(if by_rule {
			format!("Marked by itself: {rule}. A different answer here goes before it.")
		} else {
			format!("Marks itself: {rule}")
		})
	}

	/// Whether a day that was not answered is a question rather than a "no". A
	/// rule without a number for a day cannot tell either.
	pub fn asks(&self) -> bool {
		self.question_marks || self.measured.is_some()
	}

	/// Every day's status, its score and its streaks, as of `today`.
	pub fn compute(&self, today: NaiveDate) -> Computed {
		let (statuses, frequency) = match self.kind {
			Kind::Yes => (
				statuses(self.frequency, &self.all_marks(today)),
				self.frequency,
			),
			Kind::No => (abstain_statuses(self, today), Frequency::DAILY),
		};
		let from = first_day(&statuses, today).min(self.first_value().unwrap_or(today));
		let scores = scores(frequency, &statuses, from, today);
		let streaks = streaks(&statuses, today);
		let total = statuses.values().map(|status| status.counted()).sum();
		Computed {
			statuses,
			scores,
			from,
			streaks,
			total,
		}
	}

	/// How many times it was recorded as done on a day.
	pub fn times_on(&self, day: NaiveDate) -> u32 {
		self.mark_on(day)
			.map_or(0, |mark| reps(mark, self.frequency.per_day()))
	}

	/// How many times it was thought about but not done on a day.
	pub fn resisted_on(&self, day: NaiveDate) -> u32 {
		self.resisted.get(&day).copied().unwrap_or(0)
	}

	/// Records how many times it was thought about but not done on a day.
	pub fn set_resisted(&mut self, day: NaiveDate, times: u32) {
		if times == 0 {
			self.resisted.remove(&day);
		} else {
			self.resisted.insert(day, times);
		}
	}

	/// Each time it happened on a day (each slip, on a "No" habit), with when
	/// and how much if that was logged.
	pub fn happened_log_on(&self, day: NaiveDate) -> Vec<LogEntry> {
		let logged = self.log.get(&day).map_or(&[][..], |log| &log.happened[..]);
		log_entries(self.times_on(day), logged)
	}

	/// Each time it was resisted on a day, with when if that was logged.
	pub fn resisted_log_on(&self, day: NaiveDate) -> Vec<LogEntry> {
		let logged = self.log.get(&day).map_or(&[][..], |log| &log.resisted[..]);
		log_entries(self.resisted_on(day), logged)
	}

	/// Records a day's log. The counts are set by [`Habit::set_entry`]; blank
	/// entries are left out.
	pub fn set_log(&mut self, day: NaiveDate, happened: &[LogEntry], resisted: &[LogEntry]) {
		let log = DayLog {
			happened: stored_entries(happened),
			resisted: stored_entries(resisted),
		};
		if log.is_empty() {
			self.log.remove(&day);
		} else {
			self.log.insert(day, log);
		}
	}

	/// The number recorded on a day.
	pub fn value_on(&self, day: NaiveDate) -> Option<f64> {
		self.values.get(&day).map(|value| *value as f64 / 1000.0)
	}

	/// Records the number for a day, or removes it.
	pub fn set_value(&mut self, day: NaiveDate, value: Option<f64>) {
		match value {
			Some(value) => {
				self.values
					.insert(day, (value.max(0.0) * 1000.0).round() as i64);
			}
			None => {
				self.values.remove(&day);
			}
		}
	}

	fn first_value(&self) -> Option<NaiveDate> {
		self.values.keys().next().copied()
	}

	/// Everything recorded for a day. With no answer on record, a day has not
	/// happened unless the habit asks for days to be answered.
	pub fn entry(&self, day: NaiveDate) -> DayEntry {
		let times = self.times_on(day);
		let resisted = self.resisted_on(day);
		DayEntry {
			outcome: match self.mark_on(day) {
				Some(Mark::Skip) => Outcome::Skipped,
				_ if times > 0 => Outcome::Done,
				None if self.asks() && resisted == 0 => Outcome::Unanswered,
				_ => Outcome::NotDone,
			},
			times,
			resisted,
			value: self.value_on(day),
		}
	}

	/// Replaces everything recorded for a day.
	pub fn set_entry(&mut self, day: NaiveDate, entry: DayEntry) {
		let as_ruled = self.measured.is_some()
			&& !self.marks.contains_key(&day)
			&& (entry.outcome, entry.times) == (self.entry(day).outcome, self.times_on(day));
		match entry.outcome {
			// Saving a day as the rule already has it leaves it to the rule.
			_ if as_ruled => {}
			Outcome::Done => {
				self.marks.insert(day, Mark::Reps(entry.times.max(1)));
			}
			Outcome::Skipped => {
				self.marks.insert(day, Mark::Skip);
			}
			// Only a habit with question marks tells this apart from no answer.
			Outcome::NotDone if self.asks() => {
				self.marks.insert(day, Mark::No);
			}
			Outcome::NotDone | Outcome::Unanswered => {
				self.marks.remove(&day);
			}
		}
		let resisted = if self.kind == Kind::No {
			entry.resisted
		} else {
			0
		};
		self.set_resisted(day, resisted);
		self.set_value(day, entry.value);
	}

	/// The goal, in words.
	pub fn goal_label(&self) -> String {
		match self.kind {
			Kind::Yes => self.frequency.label(),
			Kind::No => "Never".to_owned(),
		}
	}

	/// Loop's click cycle, with partial days added for a times-per-day goal,
	/// and turned around for a "No" habit.
	pub fn toggled(&self, status: Status) -> Option<Mark> {
		if self.kind == Kind::No {
			return match status {
				Status::Unknown if self.asks() => Some(Mark::No),
				Status::Slipped(_) if self.skip_days => Some(Mark::Skip),
				Status::Slipped(_) | Status::Skip => None,
				_ => Some(Mark::Reps(1)),
			};
		}
		let goal = self.frequency.per_day();
		if goal > 1 {
			return match status {
				Status::No if self.asks() => None,
				Status::Partial(reps) if reps + 1 >= goal => Some(Mark::Reps(goal)),
				Status::Partial(reps) => Some(Mark::Reps(reps + 1)),
				Status::Yes if self.skip_days => Some(Mark::Skip),
				Status::Yes | Status::Skip => Some(Mark::No),
				_ => Some(Mark::Reps(1)),
			};
		}
		match status {
			Status::Yes if self.skip_days => Some(Mark::Skip),
			Status::Yes | Status::Skip => Some(Mark::No),
			Status::No if self.asks() => None,
			_ => Some(Mark::Yes),
		}
	}

	/// Advances a day one step through the click cycle.
	pub fn toggle(&mut self, day: NaiveDate, status: Status) {
		let next = match (self.kind, status) {
			// The rule's "no" is not an answer to take back, so a click says
			// otherwise.
			(Kind::Yes, Status::No)
				if self.measured.is_some() && !self.marks.contains_key(&day) =>
			{
				Some(Mark::Yes)
			}
			_ => self.toggled(status),
		};
		match next {
			Some(mark) => {
				self.marks.insert(day, mark);
			}
			None => {
				self.marks.remove(&day);
			}
		}
	}

	/// Records one repetition from a completed calendar occurrence.
	pub fn add_rep(&mut self, day: NaiveDate) {
		let done = self.times_on(day);
		self.marks.insert(day, Mark::Reps(done + 1));
	}

	/// Takes back a repetition when a calendar occurrence is marked incomplete.
	pub fn remove_rep(&mut self, day: NaiveDate) {
		match self.times_on(day) {
			0 => {}
			1 => {
				self.marks.remove(&day);
			}
			done => {
				self.marks.insert(day, Mark::Reps(done - 1));
			}
		}
	}
}

fn first_day(statuses: &BTreeMap<NaiveDate, Status>, today: NaiveDate) -> NaiveDate {
	statuses.keys().next().copied().unwrap_or(today).min(today)
}

/// A number without the noise: `2.5`, `10`, `0.25`. Values are kept in thousandths,
/// so this shows all of what is stored.
pub fn format_amount(value: f64) -> String {
	let text = format!("{value:.3}");
	text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn reps(mark: Mark, goal: u32) -> u32 {
	match mark {
		Mark::Yes => goal,
		Mark::Reps(reps) => reps,
		Mark::No | Mark::Skip => 0,
	}
}

/// A run of completed days, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Streak {
	pub start: NaiveDate,
	pub end: NaiveDate,
}

impl Streak {
	pub fn length(self) -> i64 {
		(self.end - self.start).num_days() + 1
	}
}

/// A habit's record worked out for display.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Computed {
	statuses: BTreeMap<NaiveDate, Status>,
	/// One score per day, oldest first, starting at `from`.
	scores: Vec<f64>,
	from: NaiveDate,
	/// Newest first.
	streaks: Vec<Streak>,
	total: f64,
}

impl Computed {
	pub fn status(&self, day: NaiveDate) -> Status {
		self.statuses.get(&day).copied().unwrap_or(Status::Unknown)
	}

	/// Zero before the first record, as in Loop.
	pub fn score(&self, day: NaiveDate) -> f64 {
		let offset = (day - self.from).num_days();
		usize::try_from(offset)
			.ok()
			.and_then(|offset| self.scores.get(offset))
			.copied()
			.unwrap_or(0.0)
	}

	/// The oldest day with anything to show.
	pub fn first_day(&self) -> NaiveDate {
		self.from
	}

	/// The successful days, or the sum of a measurable habit's amounts. Doing
	/// it several times in one day still counts as one day.
	pub fn total(&self) -> f64 {
		self.total
	}

	/// The longest `limit` streaks, newest first.
	pub fn best_streaks(&self, limit: usize) -> Vec<Streak> {
		let mut best = self.streaks.clone();
		best.sort_by_key(|streak| {
			(
				std::cmp::Reverse(streak.length()),
				std::cmp::Reverse(streak.end),
			)
		});
		best.truncate(limit);
		best.sort_by_key(|streak| std::cmp::Reverse(streak.end));
		best
	}
}

/// Loop's period of grouping for the score and history cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
	Day,
	#[default]
	Week,
	Month,
	Quarter,
	Year,
}

impl Bucket {
	/// Loop's score card offers every period; its history card drops days.
	pub const SCORE: [Self; 5] = [
		Self::Day,
		Self::Week,
		Self::Month,
		Self::Quarter,
		Self::Year,
	];
	pub const HISTORY: [Self; 4] = [Self::Week, Self::Month, Self::Quarter, Self::Year];

	/// The first day of the period holding `day`.
	pub fn start(self, day: NaiveDate, first_weekday: Weekday) -> NaiveDate {
		match self {
			Self::Day => day,
			Self::Week => {
				let back = (7 + day.weekday().num_days_from_monday()
					- first_weekday.num_days_from_monday())
					% 7;
				day - Duration::days(i64::from(back))
			}
			Self::Month => day.with_day(1).unwrap_or(day),
			Self::Quarter => {
				let month = (day.month0() / 3) * 3 + 1;
				NaiveDate::from_ymd_opt(day.year(), month, 1).unwrap_or(day)
			}
			Self::Year => NaiveDate::from_ymd_opt(day.year(), 1, 1).unwrap_or(day),
		}
	}

	/// The period before the one starting on `start`.
	pub fn previous(self, start: NaiveDate) -> NaiveDate {
		match self {
			Self::Day => start - Duration::days(1),
			Self::Week => start - Duration::days(7),
			Self::Month => start.checked_sub_months(Months::new(1)).unwrap_or(start),
			Self::Quarter => start.checked_sub_months(Months::new(3)).unwrap_or(start),
			Self::Year => start.checked_sub_months(Months::new(12)).unwrap_or(start),
		}
	}
}

impl std::fmt::Display for Bucket {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Day => "Day",
			Self::Week => "Week",
			Self::Month => "Month",
			Self::Quarter => "Quarter",
			Self::Year => "Year",
		})
	}
}

/// Whatever was recorded in each period, newest first, with empty periods kept.
fn fill_periods(
	grouped: &BTreeMap<NaiveDate, f64>,
	bucket: Bucket,
	first_weekday: Weekday,
	today: NaiveDate,
) -> Vec<(NaiveDate, f64)> {
	let Some(oldest) = grouped.keys().next().copied() else {
		return Vec::new();
	};
	let mut series = Vec::new();
	let mut start = bucket.start(today, first_weekday);
	while start >= oldest {
		series.push((start, grouped.get(&start).copied().unwrap_or(0.0)));
		let previous = bucket.previous(start);
		if previous == start {
			break;
		}
		start = previous;
	}
	series
}

/// The values added up over each of the target's periods, newest first, for the
/// Value chart.
pub fn value_series(
	habit: &Habit,
	first_weekday: Weekday,
	today: NaiveDate,
) -> Vec<(NaiveDate, f64)> {
	let bucket = habit.measure.as_ref().map_or(Bucket::Day, Measure::bucket);
	let mut grouped: BTreeMap<NaiveDate, f64> = BTreeMap::new();
	for (day, value) in &habit.values {
		if *day <= today {
			*grouped
				.entry(bucket.start(*day, first_weekday))
				.or_default() += *value as f64 / 1000.0;
		}
	}
	fill_periods(&grouped, bucket, first_weekday, today)
}

/// The average score of each period, newest first, as Loop's score card shows.
pub fn score_series(
	computed: &Computed,
	bucket: Bucket,
	first_weekday: Weekday,
	today: NaiveDate,
) -> Vec<(NaiveDate, f64)> {
	let mut grouped: BTreeMap<NaiveDate, (f64, u32)> = BTreeMap::new();
	let mut day = computed.first_day();
	while day <= today {
		let slot = grouped.entry(bucket.start(day, first_weekday)).or_default();
		slot.0 += computed.score(day);
		slot.1 += 1;
		day += Duration::days(1);
	}
	grouped
		.into_iter()
		.rev()
		.map(|(start, (sum, count))| (start, sum / f64::from(count)))
		.collect()
}

/// What was counted in each period, newest first, as Loop's history card shows.
/// Periods with nothing in them still appear, so gaps read as gaps.
pub fn history_series(
	computed: &Computed,
	bucket: Bucket,
	first_weekday: Weekday,
	today: NaiveDate,
) -> Vec<(NaiveDate, f64)> {
	let mut grouped: BTreeMap<NaiveDate, f64> = BTreeMap::new();
	for (day, status) in &computed.statuses {
		if *day <= today {
			*grouped
				.entry(bucket.start(*day, first_weekday))
				.or_default() += status.counted();
		}
	}
	fill_periods(&grouped, bucket, first_weekday, today)
}

/// What was counted per weekday (Monday first) of each month, for the frequency
/// card.
pub fn weekday_frequency(computed: &Computed) -> BTreeMap<NaiveDate, [f64; 7]> {
	let mut months: BTreeMap<NaiveDate, [f64; 7]> = BTreeMap::new();
	for (day, status) in &computed.statuses {
		let month = day.with_day(1).unwrap_or(*day);
		let slot = day.weekday().num_days_from_monday() as usize;
		months.entry(month).or_default()[slot] += status.counted();
	}
	months
}

/// How many of each weekday (Monday first) a month has.
pub fn weekdays_in_month(month: NaiveDate) -> [u32; 7] {
	let mut counts = [0; 7];
	let mut day = month.with_day(1).unwrap_or(month);
	while day.month() == month.month() {
		counts[day.weekday().num_days_from_monday() as usize] += 1;
		day += Duration::days(1);
	}
	counts
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Interval {
	begin: NaiveDate,
	center: NaiveDate,
	end: NaiveDate,
}

fn month_length(day: NaiveDate) -> i64 {
	let first = day.with_day(1).unwrap_or(day);
	let next = first.checked_add_months(Months::new(1)).unwrap_or(first);
	(next - first).num_days()
}

/// Loop's `buildIntervals`. `done` is newest first.
fn build_intervals(times: u32, days: u32, done: &[NaiveDate]) -> Vec<Interval> {
	let times = times as usize;
	let mut intervals = Vec::new();
	for index in (times - 1)..done.len() {
		let begin = done[index];
		let center = done[index + 1 - times];
		let mut size = i64::from(days);
		if days == 30 || days == 31 {
			size = if begin.day() as i64 == month_length(begin) {
				month_length(begin + Duration::days(1))
			} else {
				month_length(begin)
			};
		}
		if (center - begin).num_days() < size {
			intervals.push(Interval {
				begin,
				center,
				end: begin + Duration::days(size - 1),
			});
		}
	}
	intervals
}

/// Loop's `snapIntervalsTogether`. `intervals` is newest first.
fn snap_intervals(intervals: &mut [Interval]) {
	for index in 1..intervals.len() {
		let current = intervals[index];
		let next = intervals[index - 1];
		let gap_next_to_current = (current.end - next.begin).num_days();
		let gap_center_to_end = (current.end - current.center).num_days();
		if gap_next_to_current >= 0 {
			let shift = Duration::days(gap_center_to_end.min(gap_next_to_current + 1));
			intervals[index] = Interval {
				begin: current.begin - shift,
				center: current.center,
				end: current.end - shift,
			};
		}
	}
}

/// A chosen-weekdays goal has no slack to slide: a repetition covers the days up
/// to the next chosen weekday, and a missed one is plainly missed.
fn weekday_intervals(chosen: [bool; 7], done: &[NaiveDate]) -> Vec<Interval> {
	done.iter()
		.map(|begin| {
			let mut end = *begin;
			for _ in 0..6 {
				let next = end + Duration::days(1);
				if chosen[next.weekday().num_days_from_monday() as usize] {
					break;
				}
				end = next;
			}
			Interval {
				begin: *begin,
				center: *begin,
				end,
			}
		})
		.collect()
}

/// Loop's `recomputeFrom` and `buildEntriesFromInterval`.
fn statuses(
	frequency: Frequency,
	marks: &BTreeMap<NaiveDate, Mark>,
) -> BTreeMap<NaiveDate, Status> {
	let goal = frequency.per_day();
	let mut result = BTreeMap::new();

	if goal > 1 {
		for (day, mark) in marks {
			result.insert(
				*day,
				match *mark {
					Mark::Yes => Status::Yes,
					Mark::Reps(reps) if reps >= goal => Status::Yes,
					Mark::Reps(reps) => Status::Partial(reps),
					Mark::No => Status::No,
					Mark::Skip => Status::Skip,
				},
			);
		}
		return result;
	}

	let done: Vec<NaiveDate> = marks
		.iter()
		.rev()
		.filter(|(_, mark)| matches!(mark, Mark::Yes | Mark::Reps(1..)))
		.map(|(day, _)| *day)
		.collect();
	let mut intervals = match frequency {
		Frequency::Weekdays { days } if frequency.fraction() != (1, 1) => {
			weekday_intervals(days, &done)
		}
		_ => {
			let (times, days) = frequency.fraction();
			let mut intervals = build_intervals(times, days, &done);
			snap_intervals(&mut intervals);
			intervals
		}
	};
	intervals.sort_by_key(|interval| std::cmp::Reverse(interval.begin));

	for interval in &intervals {
		let mut day = interval.begin;
		while day <= interval.end {
			result.insert(day, Status::Auto);
			day += Duration::days(1);
		}
	}
	for (day, mark) in marks {
		match *mark {
			Mark::Skip => {
				result.insert(*day, Status::Skip);
			}
			Mark::Yes | Mark::Reps(1..) => {
				result.insert(*day, Status::Yes);
			}
			Mark::No | Mark::Reps(0) => {
				// A "no" inside a covered stretch stays covered, as in Loop.
				result.entry(*day).or_insert(Status::No);
			}
		}
	}
	result
}

/// A "No" habit: every day since it began is a success unless it was done. With
/// question marks on, only a day said to be clean counts, which having resisted
/// it does say.
fn abstain_statuses(habit: &Habit, today: NaiveDate) -> BTreeMap<NaiveDate, Status> {
	let marks = habit.all_marks(today);
	let oldest = [
		marks.keys().next(),
		habit.resisted.keys().next(),
		habit.values.keys().next(),
	]
	.into_iter()
	.flatten()
	.min()
	.copied();
	let from = match (habit.created, oldest) {
		(Some(created), Some(oldest)) => created.min(oldest),
		(Some(day), None) | (None, Some(day)) => day,
		(None, None) => today,
	};
	let mut result = BTreeMap::new();
	let mut day = from;
	while day <= today {
		let status = match marks.get(&day) {
			Some(Mark::Skip) => Status::Skip,
			Some(Mark::Yes) => Status::Slipped(1),
			Some(Mark::Reps(times @ 1..)) => Status::Slipped(*times),
			Some(_) => Status::Clean,
			None if habit.asks() && habit.resisted_on(day) == 0 => Status::Unknown,
			None => Status::Clean,
		};
		if status != Status::Unknown {
			result.insert(day, status);
		}
		day += Duration::days(1);
	}
	result
}

/// Loop's `Score.compute`.
pub fn compute_score(frequency: f64, previous: f64, value: f64) -> f64 {
	let multiplier = 0.5_f64.powf(frequency.sqrt() / 13.0);
	previous * multiplier + value * (1.0 - multiplier)
}

/// Loop's `ScoreList.recompute`, where a day's credit may be a fraction for a
/// partly met times-per-day goal.
fn scores(
	frequency: Frequency,
	statuses: &BTreeMap<NaiveDate, Status>,
	from: NaiveDate,
	today: NaiveDate,
) -> Vec<f64> {
	let (mut numerator, mut denominator) = frequency.fraction();
	let freq = frequency.as_f64();
	// Doubling smooths out irregular schedules, such as a weekly habit done on
	// a different day each week.
	if freq < 1.0 {
		numerator *= 2;
		denominator *= 2;
	}
	let goal = f64::from(frequency.per_day());

	let mut scores = Vec::new();
	let mut window = std::collections::VecDeque::new();
	let mut rolling = 0.0;
	let mut previous = 0.0;
	let mut day = from;
	while day <= today {
		let status = statuses.get(&day).copied().unwrap_or(Status::Unknown);
		if status != Status::Skip {
			let credit = match status {
				Status::Yes | Status::Clean => 1.0,
				Status::Partial(reps) => f64::from(reps) / goal,
				_ => 0.0,
			};
			window.push_back(credit);
			rolling += credit;
			if window.len() > denominator as usize {
				rolling -= window.pop_front().unwrap_or(0.0);
			}
			let completed = (rolling / f64::from(numerator)).min(1.0);
			previous = compute_score(freq, previous, completed);
		}
		scores.push(previous);
		day += Duration::days(1);
	}
	scores
}

/// Loop's `StreakList.recompute`, newest first.
fn streaks(statuses: &BTreeMap<NaiveDate, Status>, today: NaiveDate) -> Vec<Streak> {
	let mut list: Vec<Streak> = Vec::new();
	for (day, status) in statuses.iter().rev() {
		if *day > today || !status.completed() {
			continue;
		}
		match list.last_mut() {
			Some(streak) if streak.start - Duration::days(1) == *day => streak.start = *day,
			_ => list.push(Streak {
				start: *day,
				end: *day,
			}),
		}
	}
	list
}

/// How the habit list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
	#[default]
	Manual,
	Name,
	Color,
	Score,
	Status,
}

impl SortKey {
	pub const ALL: [Self; 5] = [
		Self::Manual,
		Self::Name,
		Self::Color,
		Self::Score,
		Self::Status,
	];
}

impl std::fmt::Display for SortKey {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Manual => "Saved order",
			Self::Name => "By name",
			Self::Color => "By color",
			Self::Score => "By score",
			Self::Status => "By status",
		})
	}
}

/// A group from older versions, retained in the stored library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
	pub id: String,
	pub name: String,
	#[serde(default)]
	pub collapsed: bool,
}

/// Everything saved between runs. The order of `habits` is the manual order, and
/// the order of `sections` is the order they are listed in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
	pub habits: Vec<Habit>,
	pub sections: Vec<Section>,
	pub sort: SortKey,
	/// Choosing the current sort again reverses it, as in Loop.
	pub reversed: bool,
	pub hide_archived: bool,
	pub hide_completed: bool,
	pub score_bucket: Bucket,
	pub history_bucket: Bucket,
}

impl Default for Library {
	fn default() -> Self {
		Self {
			habits: Vec::new(),
			sections: Vec::new(),
			sort: SortKey::Manual,
			reversed: false,
			hide_archived: true,
			hide_completed: false,
			score_bucket: Bucket::Week,
			history_bucket: Bucket::Month,
		}
	}
}

impl Library {
	pub fn habit(&self, id: &str) -> Option<&Habit> {
		self.habits.iter().find(|habit| habit.id == id)
	}

	/// Linked occurrences take their names from the library, including tasks
	/// planned inside blocks. Missing links retain their last known title.
	pub fn name_event(&self, event: &mut crate::calendar::Event) {
		if let Some(habit) = event.linked_habit_id().and_then(|id| self.habit(id))
			&& event.title != habit.name
		{
			event.title.clone_from(&habit.name);
		}
	}

	pub fn habit_mut(&mut self, id: &str) -> Option<&mut Habit> {
		self.habits.iter_mut().find(|habit| habit.id == id)
	}

	/// The habits to choose from when a time block's focus is broken.
	pub fn distraction_habits(&self) -> Vec<&Habit> {
		self.habits
			.iter()
			.filter(|habit| habit.distraction && !habit.archived)
			.collect()
	}

	/// Selects a sort. The current one reverses instead, except the manual order.
	pub fn choose_sort(&mut self, key: SortKey) {
		if key != SortKey::Manual && self.sort == key {
			self.reversed = !self.reversed;
		} else {
			self.sort = key;
			self.reversed = false;
		}
	}

	/// Moves a habit to where another one is in the manual order, and so into
	/// that one's section.
	pub fn move_habit(&mut self, id: &str, onto: &str) {
		let from = self.habits.iter().position(|habit| habit.id == id);
		let to = self.habits.iter().position(|habit| habit.id == onto);
		if let (Some(from), Some(to)) = (from, to)
			&& from != to
		{
			let section = self.habits[to].section.clone();
			let mut habit = self.habits.remove(from);
			habit.section = section;
			self.habits.insert(to, habit);
		}
	}

	/// Moves a habit to the top of a section.
	pub fn move_to_section(&mut self, id: &str, section: &str) {
		let Some(from) = self.habits.iter().position(|habit| habit.id == id) else {
			return;
		};
		let mut habit = self.habits.remove(from);
		habit.section = Some(section.to_owned());
		let to = self
			.habits
			.iter()
			.position(|other| other.section.as_deref() == Some(section))
			.unwrap_or(from);
		self.habits.insert(to, habit);
	}

	pub fn section_mut(&mut self, id: &str) -> Option<&mut Section> {
		self.sections.iter_mut().find(|section| section.id == id)
	}

	/// Moves a section one place up or down the list.
	pub fn shift_section(&mut self, id: &str, up: bool) {
		let Some(index) = self.sections.iter().position(|section| section.id == id) else {
			return;
		};
		let other = if up {
			index.checked_sub(1)
		} else {
			Some(index + 1).filter(|next| *next < self.sections.len())
		};
		if let Some(other) = other {
			self.sections.swap(index, other);
		}
	}

	/// Deletes a section. Its habits stay, outside of any section.
	pub fn remove_section(&mut self, id: &str) {
		self.sections.retain(|section| section.id != id);
		for habit in &mut self.habits {
			if habit.section.as_deref() == Some(id) {
				habit.section = None;
			}
		}
	}

	/// Lays habits from [`Self::visible`] out under their sections, keeping their
	/// order. Those in no section come first, without a heading, as do any whose
	/// section is gone. A section whose habits are all filtered out is left out,
	/// while one with no habits at all stays, so that it can be filled.
	pub fn grouped<'a>(
		&'a self,
		visible: Vec<&'a Habit>,
	) -> Vec<(Option<&'a Section>, Vec<&'a Habit>)> {
		let known = |habit: &Habit| {
			habit
				.section
				.as_deref()
				.filter(|id| self.sections.iter().any(|section| section.id == *id))
				.map(str::to_owned)
		};
		let (outside, inside): (Vec<&Habit>, Vec<&Habit>) = visible
			.into_iter()
			.partition(|habit| known(habit).is_none());
		let mut groups = Vec::new();
		if !outside.is_empty() {
			groups.push((None, outside));
		}
		for section in &self.sections {
			let listed: Vec<&Habit> = inside
				.iter()
				.copied()
				.filter(|habit| habit.section.as_deref() == Some(section.id.as_str()))
				.collect();
			let empty = !self
				.habits
				.iter()
				.any(|habit| habit.section.as_deref() == Some(section.id.as_str()));
			if !listed.is_empty() || empty {
				groups.push((Some(section), listed));
			}
		}
		groups
	}

	/// The habit that uses a name, ignoring case and surrounding spaces.
	pub fn named(&self, name: &str) -> Option<&Habit> {
		let name = name.trim().to_lowercase();
		self.habits
			.iter()
			.find(|habit| habit.name.trim().to_lowercase() == name)
	}

	/// The visible habits in display order, given each one's computed record.
	pub fn visible<'a>(
		&'a self,
		computed: &impl Fn(&str) -> Option<&'a Computed>,
		today: NaiveDate,
	) -> Vec<&'a Habit> {
		self.ordered(computed, today, self.hide_completed)
	}

	fn ordered<'a>(
		&'a self,
		computed: &impl Fn(&str) -> Option<&'a Computed>,
		today: NaiveDate,
		hide_completed: bool,
	) -> Vec<&'a Habit> {
		let status = |habit: &Habit| tracker::status(computed(&habit.id), today);
		let score =
			|habit: &Habit| computed(&habit.id).map_or(0.0, |computed| computed.score(today));
		let mut habits: Vec<&Habit> = self
			.habits
			.iter()
			.filter(|habit| !(self.hide_archived && habit.archived))
			.filter(|habit| !(hide_completed && status(habit).completed()))
			.collect();
		match self.sort {
			SortKey::Manual => {}
			SortKey::Name => {
				habits.sort_by_key(|habit| habit.name.to_lowercase());
			}
			SortKey::Color => habits.sort_by_key(|habit| habit.color),
			// Best first, as Loop's descending default.
			SortKey::Score => habits.sort_by(|a, b| score(b).total_cmp(&score(a))),
			SortKey::Status => habits.sort_by_key(|habit| status_rank(status(habit))),
		}
		if self.reversed && self.sort != SortKey::Manual {
			habits.reverse();
		}
		habits
	}
}

/// Done first, then whatever is still open, as Loop's status order.
fn status_rank(status: Status) -> u8 {
	match status {
		Status::Yes | Status::Clean => 0,
		Status::Auto => 1,
		Status::Skip => 2,
		Status::Partial(_) => 3,
		Status::No | Status::Slipped(_) => 4,
		Status::Unknown => 5,
	}
}

// ------------------------------------------------------------------- export

fn csv_line(fields: &[&str]) -> String {
	let quoted: Vec<String> = fields
		.iter()
		.map(|field| {
			if field.contains([',', '"', '\n', '\r']) {
				format!("\"{}\"", field.replace('"', "\"\""))
			} else {
				(*field).to_owned()
			}
		})
		.collect();
	format!("{}\n", quoted.join(","))
}

fn status_text(status: Status) -> String {
	match status {
		Status::Yes => "YES_MANUAL".to_owned(),
		Status::Auto => "YES_AUTO".to_owned(),
		Status::Partial(reps) => reps.to_string(),
		Status::Clean => "CLEAN".to_owned(),
		Status::Slipped(_) => "SLIPPED".to_owned(),
		Status::No => "NO".to_owned(),
		Status::Skip => "SKIP".to_owned(),
		Status::Unknown => "UNKNOWN".to_owned(),
	}
}

/// The folder name Loop gives a habit: its position, then its name made safe.
fn folder_name(position: usize, name: &str) -> String {
	let safe: String = name
		.chars()
		.filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
		.take(100)
		.collect();
	format!("{:03} {}/", position + 1, safe.trim())
}

fn habit_list_csv(habits: &[&Habit], sections: &[Section]) -> String {
	let mut out = csv_line(&[
		"Position",
		"Name",
		"Type",
		"Section",
		"Unit",
		"Target Type",
		"Target Value",
		"Target Days",
		"Question",
		"Description",
		"FrequencyNumerator",
		"FrequencyDenominator",
		"Frequency",
		"Color",
		"Skip days?",
		"Question marks?",
		"Archived?",
	]);
	for (position, habit) in habits.iter().enumerate() {
		let (numerator, denominator) = habit.frequency.fraction();
		let section = sections
			.iter()
			.find(|section| Some(section.id.as_str()) == habit.section.as_deref())
			.map_or("", |section| section.name.as_str());
		let measure = habit.measure.as_ref();
		let target = measure.and_then(|measure| measure.target);
		out += &csv_line(&[
			&format!("{:03}", position + 1),
			&habit.name,
			match habit.kind {
				Kind::Yes => "DID_IT",
				Kind::No => "AVOIDED_IT",
			},
			section,
			measure.map_or("", |measure| measure.unit.as_str()),
			match (target, habit.kind) {
				(None, _) => "",
				(Some(_), Kind::Yes) => "AT_LEAST",
				(Some(_), Kind::No) => "AT_MOST",
			},
			&target.map_or(String::new(), format_amount),
			&measure.map_or(String::new(), |measure| measure.days.to_string()),
			&habit.question,
			&habit.notes,
			&numerator.to_string(),
			&denominator.to_string(),
			&habit.frequency.label(),
			&habit.color.to_string(),
			&habit.skip_days.to_string(),
			&habit.question_marks.to_string(),
			&habit.archived.to_string(),
		]);
	}
	out
}

/// One row per day and one column per habit, newest day first.
fn day_grid(
	habits: &[&Habit],
	oldest: NaiveDate,
	today: NaiveDate,
	cell: impl Fn(usize, &Habit, NaiveDate) -> String,
) -> String {
	let mut header = vec!["Date"];
	header.extend(habits.iter().map(|habit| habit.name.as_str()));
	let mut out = csv_line(&header);
	let mut day = today;
	while day >= oldest {
		let date = day.to_string();
		let cells: Vec<String> = habits
			.iter()
			.enumerate()
			.map(|(index, habit)| cell(index, habit, day))
			.collect();
		let mut fields = vec![date.as_str()];
		fields.extend(cells.iter().map(String::as_str));
		out += &csv_line(&fields);
		day -= Duration::days(1);
	}
	out
}

fn value_cell(habit: &Habit, day: NaiveDate) -> String {
	habit.value_on(day).map_or(String::new(), format_amount)
}

/// A CSV archive laid out as Loop's export is: a `Habits.csv` list, a folder per
/// habit, and `Scores.csv` and `Checkmarks.csv` with a column per habit. Added to
/// that are `Values.csv` and `Resisted.csv`, for the habits that have any.
pub fn export_archive(habits: &[&Habit], sections: &[Section], today: NaiveDate) -> Vec<u8> {
	let computed: Vec<Computed> = habits.iter().map(|habit| habit.compute(today)).collect();
	let mut files = vec![("Habits.csv".to_owned(), habit_list_csv(habits, sections))];

	for (position, (habit, computed)) in habits.iter().zip(&computed).enumerate() {
		let folder = folder_name(position, &habit.name);
		let mut scores = csv_line(&["Date", "Score"]);
		let mut checks = csv_line(&["Date", "Status", "Times", "Resisted", "Value"]);
		let mut day = today;
		while day >= computed.first_day() {
			let date = day.to_string();
			scores += &csv_line(&[&date, &format!("{:.4}", computed.score(day))]);
			checks += &csv_line(&[
				&date,
				&status_text(computed.status(day)),
				&habit.times_on(day).to_string(),
				&habit.resisted_on(day).to_string(),
				&value_cell(habit, day),
			]);
			day -= Duration::days(1);
		}
		files.push((format!("{folder}Scores.csv"), scores));
		files.push((format!("{folder}Checkmarks.csv"), checks));
	}

	let oldest = computed
		.iter()
		.map(Computed::first_day)
		.min()
		.unwrap_or(today);
	files.push((
		"Scores.csv".to_owned(),
		day_grid(habits, oldest, today, |index, _, day| {
			format!("{:.4}", computed[index].score(day))
		}),
	));
	files.push((
		"Checkmarks.csv".to_owned(),
		day_grid(habits, oldest, today, |index, _, day| {
			status_text(computed[index].status(day))
		}),
	));
	let measured: Vec<&Habit> = habits
		.iter()
		.copied()
		.filter(|habit| habit.measure.is_some() || !habit.values.is_empty())
		.collect();
	if !measured.is_empty() {
		files.push((
			"Values.csv".to_owned(),
			day_grid(&measured, oldest, today, |_, habit, day| {
				value_cell(habit, day)
			}),
		));
	}
	let resisting: Vec<&Habit> = habits
		.iter()
		.copied()
		.filter(|habit| !habit.resisted.is_empty())
		.collect();
	if !resisting.is_empty() {
		files.push((
			"Resisted.csv".to_owned(),
			day_grid(&resisting, oldest, today, |_, habit, day| {
				habit.resisted_on(day).to_string()
			}),
		));
	}
	zip(&files)
}

fn crc32(bytes: &[u8]) -> u32 {
	let mut crc = !0_u32;
	for byte in bytes {
		crc ^= u32::from(*byte);
		for _ in 0..8 {
			crc = (crc >> 1) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
		}
	}
	!crc
}

/// A ZIP archive of uncompressed files. CSVs this size do not need compressing,
/// which saves a dependency.
fn zip(files: &[(String, String)]) -> Vec<u8> {
	let mut out = Vec::new();
	let mut directory = Vec::new();
	for (name, contents) in files {
		let offset = out.len() as u32;
		let crc = crc32(contents.as_bytes());
		let size = contents.len() as u32;
		let mut shared = Vec::new();
		shared.extend(20_u16.to_le_bytes()); // version needed
		shared.extend(0x0800_u16.to_le_bytes()); // names are UTF-8
		shared.extend(0_u16.to_le_bytes()); // stored
		shared.extend(0_u16.to_le_bytes()); // time
		shared.extend(0x21_u16.to_le_bytes()); // date: 1980-01-01
		shared.extend(crc.to_le_bytes());
		shared.extend(size.to_le_bytes());
		shared.extend(size.to_le_bytes());
		shared.extend((name.len() as u16).to_le_bytes());
		shared.extend(0_u16.to_le_bytes()); // extra length

		out.extend(0x0403_4b50_u32.to_le_bytes());
		out.extend(&shared);
		out.extend(name.as_bytes());
		out.extend(contents.as_bytes());

		directory.extend(0x0201_4b50_u32.to_le_bytes());
		directory.extend(20_u16.to_le_bytes()); // version made by
		directory.extend(&shared);
		directory.extend([0; 10]); // comment, disk, attributes
		directory.extend(offset.to_le_bytes());
		directory.extend(name.as_bytes());
	}
	let start = out.len() as u32;
	let length = directory.len() as u32;
	out.extend(directory);
	out.extend(0x0605_4b50_u32.to_le_bytes());
	out.extend([0; 4]); // disk numbers
	out.extend((files.len() as u16).to_le_bytes());
	out.extend((files.len() as u16).to_le_bytes());
	out.extend(length.to_le_bytes());
	out.extend(start.to_le_bytes());
	out.extend(0_u16.to_le_bytes()); // comment length
	out
}

#[cfg(test)]
mod tests;

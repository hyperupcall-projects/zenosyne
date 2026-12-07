//! The stopwatch, countdown timers and world clocks.
//!
//! Everything is kept as moments rather than running counters: a stopwatch
//! is when it started and what it had counted before, and a timer is how long
//! it runs, when it was last started and how much it had used up by then. A
//! timer therefore keeps counting while no Zenosyne process is running, and
//! every process reading the document agrees on how much time is left.
//!
//! The document belongs to this device: two computers sharing it would both
//! ring the same timer.
//!
//! World clocks name an IANA time zone, read from the system's tz database,
//! and may carry time windows: stretches of that city's day worth
//! remembering, like a service's peak hours, given in the city's own time.

use std::io;
use std::path::Path;

use chrono::{DateTime, Local, NaiveDate, Offset, Utc};
use serde::{Deserialize, Serialize};

/// The four tools, in the order of the clock's rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
	#[default]
	Stopwatch,
	Timer,
	Alarm,
	World,
}

impl Tab {
	pub const ALL: [Self; 4] = [Self::Stopwatch, Self::Timer, Self::Alarm, Self::World];

	pub fn label(self) -> &'static str {
		match self {
			Self::Stopwatch => "Stopwatch",
			Self::Timer => "Timer",
			Self::Alarm => "Alarm",
			Self::World => "World clock",
		}
	}
}

/// Everything the clock keeps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
	pub stopwatch: Stopwatch,
	pub timers: Vec<Timer>,
	pub zones: Vec<Zone>,
	/// Whether the dock keeps the clock visible when the pointer or keyboard leaves.
	pub pinned: bool,
	/// The world clock whose hours the day view shows beside its own.
	pub gutter_zone: Option<u64>,
}

impl Library {
	pub fn timer(&self, id: u64) -> Option<&Timer> {
		self.timers.iter().find(|timer| timer.id == id)
	}

	pub fn timer_mut(&mut self, id: u64) -> Option<&mut Timer> {
		self.timers.iter_mut().find(|timer| timer.id == id)
	}

	pub fn zone(&self, id: u64) -> Option<&Zone> {
		self.zones.iter().find(|zone| zone.id == id)
	}

	pub fn zone_mut(&mut self, id: u64) -> Option<&mut Zone> {
		self.zones.iter_mut().find(|zone| zone.id == id)
	}

	/// Whether a timer or the stopwatch is counting.
	pub fn counting(&self) -> bool {
		self.stopwatch.running() || self.timers.iter().any(Timer::running)
	}

	/// The progress shown in the navbar when a timer or stopwatch is running.
	pub fn sweep(&self, now: DateTime<Utc>) -> Option<f32> {
		let soonest = self
			.timers
			.iter()
			.filter(|timer| timer.running())
			.min_by_key(|timer| timer.remaining_ms(now));
		soonest.map(|timer| timer.left(now)).or_else(|| {
			self.stopwatch
				.running()
				.then(|| (self.stopwatch.elapsed_ms(now) % 60_000) as f32 / 60_000.0)
		})
	}
}

/// A stopwatch that counts up, with laps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stopwatch {
	/// When it was last started. `None` while it is stopped.
	pub started_at: Option<DateTime<Utc>>,
	/// Milliseconds counted before `started_at`.
	pub accumulated_ms: i64,
	/// The total at the end of each lap, in milliseconds.
	pub laps: Vec<i64>,
}

impl Stopwatch {
	pub fn running(&self) -> bool {
		self.started_at.is_some()
	}

	/// Whether it has nothing to show: stopped at zero.
	pub fn is_reset(&self) -> bool {
		!self.running() && self.accumulated_ms == 0 && self.laps.is_empty()
	}

	pub fn elapsed_ms(&self, now: DateTime<Utc>) -> i64 {
		self.accumulated_ms + since(self.started_at, now)
	}

	/// Starts it, or stops it where it is.
	pub fn toggle(&mut self, now: DateTime<Utc>) {
		if self.running() {
			self.accumulated_ms = self.elapsed_ms(now);
			self.started_at = None;
		} else {
			self.started_at = Some(now);
		}
	}

	/// Ends the current lap. Only a running stopwatch takes laps.
	pub fn lap(&mut self, now: DateTime<Utc>) {
		if self.running() {
			self.laps.push(self.elapsed_ms(now));
		}
	}

	pub fn reset(&mut self) {
		*self = Self::default();
	}

	/// How long the lap still running has taken so far.
	pub fn current_lap_ms(&self, now: DateTime<Utc>) -> i64 {
		self.elapsed_ms(now) - self.laps.last().copied().unwrap_or(0)
	}

	/// Each finished lap's own length, first to last.
	pub fn lap_lengths(&self) -> Vec<i64> {
		lengths(&self.laps)
	}
}

/// A countdown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timer {
	pub id: u64,
	#[serde(default)]
	pub label: String,
	/// How long it runs for, in all.
	pub duration_ms: i64,
	/// Milliseconds used up before `started_at`.
	#[serde(default)]
	pub accumulated_ms: i64,
	/// When it was last started or resumed. `None` while paused.
	#[serde(default)]
	pub started_at: Option<DateTime<Utc>>,
	/// How much had been used up at each lap, in milliseconds.
	#[serde(default)]
	pub laps: Vec<i64>,
}

impl Timer {
	/// A timer of `duration_ms`, started at `now`.
	pub fn new(duration_ms: i64, label: impl Into<String>, now: DateTime<Utc>) -> Self {
		Self {
			id: new_id(),
			label: label.into(),
			duration_ms: duration_ms.max(1_000),
			accumulated_ms: 0,
			started_at: Some(now),
			laps: Vec::new(),
		}
	}

	pub fn running(&self) -> bool {
		self.started_at.is_some()
	}

	pub fn elapsed_ms(&self, now: DateTime<Utc>) -> i64 {
		(self.accumulated_ms + since(self.started_at, now)).min(self.duration_ms)
	}

	pub fn remaining_ms(&self, now: DateTime<Utc>) -> i64 {
		self.duration_ms - self.elapsed_ms(now)
	}

	/// What is left of it, from 1 when it starts to 0 when it is done.
	pub fn left(&self, now: DateTime<Utc>) -> f32 {
		(self.remaining_ms(now) as f32 / self.duration_ms.max(1) as f32).clamp(0.0, 1.0)
	}

	/// Whether it has counted all the way down.
	pub fn is_done(&self, now: DateTime<Utc>) -> bool {
		self.remaining_ms(now) <= 0
	}

	/// When it reaches zero, if it is running.
	pub fn ends_at(&self) -> Option<DateTime<Utc>> {
		let started = self.started_at?;
		Some(started + chrono::Duration::milliseconds(self.duration_ms - self.accumulated_ms))
	}

	/// Pauses it, or resumes it. A finished timer stays finished.
	pub fn toggle(&mut self, now: DateTime<Utc>) {
		if self.is_done(now) {
			return;
		}
		if self.running() {
			self.accumulated_ms = self.elapsed_ms(now);
			self.started_at = None;
		} else {
			self.started_at = Some(now);
		}
	}

	/// Gives it `ms` more. A timer that has already finished starts again
	/// with just that much.
	pub fn extend(&mut self, ms: i64, now: DateTime<Utc>) {
		if self.is_done(now) {
			self.duration_ms = ms.max(1_000);
			self.accumulated_ms = 0;
			self.started_at = Some(now);
			self.laps.clear();
		} else {
			self.duration_ms += ms;
		}
	}

	/// Marks how much has been used up so far.
	pub fn lap(&mut self, now: DateTime<Utc>) {
		if self.running() && !self.is_done(now) {
			self.laps.push(self.elapsed_ms(now));
		}
	}

	/// Each lap's own length, first to last.
	pub fn lap_lengths(&self) -> Vec<i64> {
		lengths(&self.laps)
	}
}

/// A clock for another city.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
	pub id: u64,
	pub city: String,
	/// The IANA name of its time zone, like `Asia/Tokyo`.
	pub tz: String,
	#[serde(default)]
	pub windows: Vec<Window>,
}

impl Zone {
	pub fn new(city: impl Into<String>, tz: impl Into<String>) -> Self {
		Self {
			id: new_id(),
			city: city.into(),
			tz: tz.into(),
			windows: Vec::new(),
		}
	}

	pub fn window(&self, id: u64) -> Option<&Window> {
		self.windows.iter().find(|window| window.id == id)
	}
}

/// A stretch of a city's day worth remembering, in that city's own time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
	pub id: u64,
	pub label: String,
	#[serde(default)]
	pub description: String,
	/// Minutes into the city's day it opens and closes. A window that closes
	/// before it opens runs over midnight.
	pub start_min: u16,
	pub end_min: u16,
	/// Only Monday to Friday, in the city.
	#[serde(default)]
	pub weekdays_only: bool,
	/// Which of [`WINDOW_COLORS`] it is drawn in.
	#[serde(default)]
	pub color: u8,
}

/// The colours a window can be drawn in, deep on a light theme and bright on
/// a dark one.
pub const WINDOW_COLORS: [(u32, u32); 6] = [
	(0xC0_56_21, 0xF6_AD_55),
	(0xB8_32_80, 0xF6_87_B3),
	(0x2B_6C_B0, 0x63_B3_ED),
	(0x2F_85_5A, 0x68_D3_91),
	(0x6B_46_C1, 0xB7_94_F4),
	(0x0F_76_6E, 0x4F_D1_C5),
];

impl Window {
	/// How long it lasts, in minutes. A window that opens and closes at the
	/// same time lasts the whole day.
	pub fn length(&self) -> i32 {
		let length = (i32::from(self.end_min) - i32::from(self.start_min)).rem_euclid(DAY);
		if length == 0 { DAY } else { length }
	}

	/// Whether it runs on a day of the week, Monday being 0.
	pub fn runs_on(&self, weekday: u32) -> bool {
		!self.weekdays_only || weekday < 5
	}
}

const DAY: i32 = 1_440;

/// Where a window stands at some moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
	/// In it, with this many minutes left.
	Open { left: u32 },
	/// It next opens in this many minutes.
	Closed { opens_in: u32 },
}

impl WindowState {
	pub fn is_open(self) -> bool {
		matches!(self, Self::Open { .. })
	}

	/// The minutes until it next changes.
	pub fn minutes(self) -> u32 {
		match self {
			Self::Open { left } => left,
			Self::Closed { opens_in } => opens_in,
		}
	}
}

/// A moment as a city sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneTime {
	pub hour: u32,
	pub minute: u32,
	pub second: u32,
	/// Monday is 0.
	pub weekday: u32,
	pub date: NaiveDate,
	/// Seconds the city is ahead of UTC.
	pub offset_secs: i32,
}

impl ZoneTime {
	/// Minutes into the city's day, with the seconds as a fraction.
	pub fn minute_of_day(&self) -> f32 {
		(self.hour * 60 + self.minute) as f32 + self.second as f32 / 60.0
	}
}

/// What time it is in the time zone `tz` at `at`. `None` for a zone the
/// system does not know.
pub fn zone_time(tz: &str, at: DateTime<Utc>) -> Option<ZoneTime> {
	let zone = jiff::tz::TimeZone::get(tz).ok()?;
	let stamp = jiff::Timestamp::from_millisecond(at.timestamp_millis()).ok()?;
	let zoned = stamp.to_zoned_datetime(zone);
	let date = NaiveDate::from_ymd_opt(
		i32::from(zoned.year()),
		zoned.month() as u32,
		zoned.day() as u32,
	)?;
	Some(ZoneTime {
		hour: zoned.hour() as u32,
		minute: zoned.minute() as u32,
		second: zoned.second() as u32,
		weekday: zoned.weekday().to_monday_zero_offset() as u32,
		date,
		offset_secs: zoned.offset().seconds(),
	})
}

/// How the city's clock compares with this computer's at `at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Difference {
	/// Minutes the city is ahead; negative when it is behind.
	pub minutes: i32,
	/// Days the city's date is ahead of the local one: -1, 0 or 1.
	pub days: i64,
}

impl Difference {
	/// `+8h`, `−3h30`, or `Same time`.
	pub fn offset_label(self) -> String {
		if self.minutes == 0 {
			return "Same time".to_owned();
		}
		let sign = if self.minutes > 0 { '+' } else { '−' };
		let minutes = self.minutes.unsigned_abs();
		match minutes % 60 {
			0 => format!("{sign}{}h", minutes / 60),
			rest => format!("{sign}{}h{rest:02}", minutes / 60),
		}
	}

	/// `Today`, `Tomorrow` or `Yesterday`.
	pub fn day_label(self) -> &'static str {
		match self.days {
			0 => "Today",
			days if days > 0 => "Tomorrow",
			_ => "Yesterday",
		}
	}
}

/// How the city `tz` differs from this computer's clock at `at`.
pub fn difference(tz: &str, at: DateTime<Utc>) -> Option<Difference> {
	let city = zone_time(tz, at)?;
	let local = at.with_timezone(&Local);
	let here = local.offset().fix().local_minus_utc();
	Some(Difference {
		minutes: (city.offset_secs - here) / 60,
		days: (city.date - local.date_naive()).num_days(),
	})
}

/// Where `window` stands at `now` in the city it belongs to.
pub fn window_state(window: &Window, now: &ZoneTime) -> WindowState {
	let minute = now.minute_of_day();
	let (start, length) = (i32::from(window.start_min), window.length());
	// The window that opened yesterday may still be open, as may today's.
	for days_ago in [1, 0] {
		let opened = start - days_ago * DAY;
		if (opened as f32) <= minute
			&& minute < (opened + length) as f32
			&& window.runs_on((now.weekday + 7 - days_ago as u32) % 7)
		{
			let left = (opened + length) as f32 - minute;
			return WindowState::Open {
				left: left.ceil() as u32,
			};
		}
	}
	for days_ahead in 0..=7 {
		let opens = start + days_ahead * DAY;
		if (opens as f32) > minute && window.runs_on((now.weekday + days_ahead as u32) % 7) {
			return WindowState::Closed {
				opens_in: (opens as f32 - minute).ceil() as u32,
			};
		}
	}
	// Only a weekdays-only window can get here, and it always opens within a
	// week, so this is never reached.
	WindowState::Closed { opens_in: 0 }
}

/// Where a window falls on `weekday` (Monday is 0) in its city's own time.
pub fn zone_runs(window: &Window, weekday: u32) -> Vec<(u16, u16)> {
	day_runs(window, weekday, 0)
}

/// Where a window of the city `tz` falls in the local day that begins at
/// `local_midnight`, as `[start, end)` minutes into that day.
///
/// The city's offset is taken at the start of the day, so on the day either
/// side changes its clocks a window can be drawn an hour off.
pub fn local_runs(tz: &str, window: &Window, local_midnight: DateTime<Utc>) -> Vec<(u16, u16)> {
	let Some(city) = zone_time(tz, local_midnight) else {
		return Vec::new();
	};
	let at_midnight = (city.hour * 60 + city.minute) as i32;
	day_runs(window, city.weekday, at_midnight)
}

fn day_runs(window: &Window, weekday: u32, at_midnight: i32) -> Vec<(u16, u16)> {
	let (start, length) = (i32::from(window.start_min), window.length());
	let mut runs = Vec::new();
	// The city's day at midnight on the dial, and the ones either side of
	// it, can each hold part of the displayed day.
	for days in -1..=1 {
		if !window.runs_on((weekday as i32 + 7 + days) as u32 % 7) {
			continue;
		}
		let opens = days * DAY + start - at_midnight;
		let (from, to) = (opens.max(0), (opens + length).min(DAY));
		if from < to {
			runs.push((from as u16, to as u16));
		}
	}
	runs.sort_unstable();
	// Two runs that touch, as a whole-day window does, are one.
	let mut merged: Vec<(u16, u16)> = Vec::new();
	for run in runs {
		match merged.last_mut() {
			Some(last) if last.1 >= run.0 => last.1 = last.1.max(run.1),
			_ => merged.push(run),
		}
	}
	merged
}

/// A stopwatch reading with only as many places as it needs: `07.3` under a
/// minute, `4:07.3` under ten, `14:07.3` under an hour, then `1:14:07.3`.
pub fn stopwatch_label(ms: i64) -> String {
	let ms = ms.max(0);
	let tenths = ms / 100 % 10;
	let seconds = ms / 1_000 % 60;
	let minutes = ms / 60_000 % 60;
	let hours = ms / 3_600_000;
	if hours > 0 {
		format!("{hours}:{minutes:02}:{seconds:02}.{tenths}")
	} else if minutes > 0 {
		format!("{minutes}:{seconds:02}.{tenths}")
	} else {
		format!("{seconds:02}.{tenths}")
	}
}

/// A countdown reading, rounded up to the second: `4:05`, or `1:04:05`.
pub fn timer_label(ms: i64) -> String {
	let total = (ms.max(0) + 999) / 1_000;
	let (hours, minutes, seconds) = (total / 3_600, total / 60 % 60, total % 60);
	if hours > 0 {
		format!("{hours}:{minutes:02}:{seconds:02}")
	} else {
		format!("{minutes}:{seconds:02}")
	}
}

/// Cities a world clock can be added for, with their IANA time zones.
pub const CITIES: &[(&str, &str)] = &[
	("Amsterdam", "Europe/Amsterdam"),
	("Anchorage", "America/Anchorage"),
	("Athens", "Europe/Athens"),
	("Auckland", "Pacific/Auckland"),
	("Bangkok", "Asia/Bangkok"),
	("Beijing", "Asia/Shanghai"),
	("Berlin", "Europe/Berlin"),
	("Bogotá", "America/Bogota"),
	("Buenos Aires", "America/Argentina/Buenos_Aires"),
	("Cairo", "Africa/Cairo"),
	("Chicago", "America/Chicago"),
	("Denver", "America/Denver"),
	("Dubai", "Asia/Dubai"),
	("Dublin", "Europe/Dublin"),
	("Hong Kong", "Asia/Hong_Kong"),
	("Honolulu", "Pacific/Honolulu"),
	("Istanbul", "Europe/Istanbul"),
	("Jakarta", "Asia/Jakarta"),
	("Johannesburg", "Africa/Johannesburg"),
	("Karachi", "Asia/Karachi"),
	("Kolkata", "Asia/Kolkata"),
	("Lagos", "Africa/Lagos"),
	("Lima", "America/Lima"),
	("Lisbon", "Europe/Lisbon"),
	("London", "Europe/London"),
	("Los Angeles", "America/Los_Angeles"),
	("Madrid", "Europe/Madrid"),
	("Manila", "Asia/Manila"),
	("Mexico City", "America/Mexico_City"),
	("Moscow", "Europe/Moscow"),
	("Nairobi", "Africa/Nairobi"),
	("New York", "America/New_York"),
	("Paris", "Europe/Paris"),
	("Rome", "Europe/Rome"),
	("São Paulo", "America/Sao_Paulo"),
	("Seoul", "Asia/Seoul"),
	("Singapore", "Asia/Singapore"),
	("Stockholm", "Europe/Stockholm"),
	("Sydney", "Australia/Sydney"),
	("Taipei", "Asia/Taipei"),
	("Tehran", "Asia/Tehran"),
	("Tokyo", "Asia/Tokyo"),
	("Toronto", "America/Toronto"),
	("UTC", "UTC"),
	("Vancouver", "America/Vancouver"),
	("Zurich", "Europe/Zurich"),
];

/// Random IDs, as alarms have.
pub fn new_id() -> u64 {
	crate::alarms::new_id()
}

pub fn read(path: &Path) -> io::Result<Library> {
	Ok(crate::task_db::read_document(path, crate::task_db::keys::CLOCK)?.unwrap_or_default())
}

pub fn write(path: &Path, library: &Library) -> io::Result<()> {
	crate::task_db::write_document(path, crate::task_db::keys::CLOCK, library)
}

fn since(started: Option<DateTime<Utc>>, now: DateTime<Utc>) -> i64 {
	started.map_or(0, |started| (now - started).num_milliseconds().max(0))
}

/// The length of each lap from the running totals at their ends.
fn lengths(totals: &[i64]) -> Vec<i64> {
	let mut before = 0;
	totals
		.iter()
		.map(|&total| {
			let length = total - before;
			before = total;
			length
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn at(text: &str) -> DateTime<Utc> {
		DateTime::parse_from_rfc3339(text).unwrap().to_utc()
	}

	fn seconds(start: DateTime<Utc>, seconds: i64) -> DateTime<Utc> {
		start + chrono::Duration::seconds(seconds)
	}

	fn window(start: u16, end: u16, weekdays_only: bool) -> Window {
		Window {
			id: 1,
			label: "Peak".into(),
			description: String::new(),
			start_min: start,
			end_min: end,
			weekdays_only,
			color: 0,
		}
	}

	#[test]
	fn the_stopwatch_reading_grows_its_places_as_it_needs_them() {
		assert_eq!(stopwatch_label(0), "00.0");
		assert_eq!(stopwatch_label(7_340), "07.3");
		assert_eq!(stopwatch_label(59_990), "59.9");
		assert_eq!(stopwatch_label(60_000), "1:00.0");
		assert_eq!(stopwatch_label(247_300), "4:07.3");
		assert_eq!(stopwatch_label(847_300), "14:07.3");
		assert_eq!(stopwatch_label(4_447_300), "1:14:07.3");
	}

	#[test]
	fn a_countdown_rounds_up_to_the_second() {
		assert_eq!(timer_label(300_000), "5:00");
		assert_eq!(timer_label(299_001), "5:00");
		assert_eq!(timer_label(1), "0:01");
		assert_eq!(timer_label(0), "0:00");
		assert_eq!(timer_label(3_845_000), "1:04:05");
	}

	#[test]
	fn the_stopwatch_counts_only_while_running_and_keeps_laps() {
		let start = at("2026-12-06T10:00:00Z");
		let mut watch = Stopwatch::default();
		watch.toggle(start);
		watch.lap(seconds(start, 30));
		watch.lap(seconds(start, 75));
		watch.toggle(seconds(start, 90));
		assert_eq!(watch.elapsed_ms(seconds(start, 500)), 90_000);
		assert_eq!(watch.lap_lengths(), [30_000, 45_000]);
		assert_eq!(watch.current_lap_ms(seconds(start, 500)), 15_000);
		// A stopped stopwatch takes no laps.
		watch.lap(seconds(start, 600));
		assert_eq!(watch.laps.len(), 2);
		watch.reset();
		assert!(watch.is_reset());
	}

	#[test]
	fn a_timer_pauses_resumes_and_finishes() {
		let start = at("2026-12-06T10:00:00Z");
		let mut timer = Timer::new(300_000, "Tea", start);
		assert_eq!(timer.ends_at(), Some(seconds(start, 300)));
		timer.toggle(seconds(start, 60));
		assert_eq!(timer.remaining_ms(seconds(start, 1_000)), 240_000);
		timer.toggle(seconds(start, 1_000));
		assert_eq!(timer.ends_at(), Some(seconds(start, 1_240)));
		assert!(!timer.is_done(seconds(start, 1_239)));
		assert!(timer.is_done(seconds(start, 1_240)));
		// A finished timer cannot be paused, but more time restarts it.
		timer.toggle(seconds(start, 1_300));
		assert!(timer.running());
		timer.extend(60_000, seconds(start, 1_300));
		assert_eq!(timer.remaining_ms(seconds(start, 1_300)), 60_000);
	}

	#[test]
	fn more_time_on_a_running_timer_moves_its_end() {
		let start = at("2026-12-06T10:00:00Z");
		let mut timer = Timer::new(60_000, "", start);
		timer.lap(seconds(start, 20));
		timer.extend(60_000, seconds(start, 30));
		assert_eq!(timer.ends_at(), Some(seconds(start, 120)));
		timer.lap(seconds(start, 50));
		assert_eq!(timer.lap_lengths(), [20_000, 30_000]);
	}

	#[test]
	fn other_cities_are_read_from_the_tz_database() {
		// 10:00 UTC on a December Sunday.
		let now = at("2026-12-06T10:00:00Z");
		let tokyo = zone_time("Asia/Tokyo", now).unwrap();
		assert_eq!((tokyo.hour, tokyo.minute), (19, 0));
		assert_eq!(tokyo.weekday, 6);
		let kolkata = zone_time("Asia/Kolkata", now).unwrap();
		assert_eq!((kolkata.hour, kolkata.minute), (15, 30));
		let new_york = zone_time("America/New_York", now).unwrap();
		assert_eq!((new_york.hour, new_york.offset_secs), (5, -5 * 3_600));
		assert!(zone_time("Nowhere/Atlantis", now).is_none());
	}

	#[test]
	fn every_listed_city_is_known() {
		let now = at("2026-12-06T10:00:00Z");
		for (city, tz) in CITIES {
			assert!(zone_time(tz, now).is_some(), "{city} ({tz})");
		}
	}

	#[test]
	fn differences_read_the_way_they_are_spoken() {
		let label = |minutes| Difference { minutes, days: 0 }.offset_label();
		assert_eq!(label(480), "+8h");
		assert_eq!(label(-210), "−3h30");
		assert_eq!(label(0), "Same time");
		assert_eq!(
			Difference {
				minutes: 0,
				days: 1
			}
			.day_label(),
			"Tomorrow"
		);
	}

	#[test]
	fn a_window_says_how_long_is_left_or_how_long_until_it_opens() {
		let peak = window(8 * 60 + 30, 30, false);
		let morning = ZoneTime {
			hour: 7,
			minute: 0,
			second: 0,
			weekday: 2,
			date: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
			offset_secs: 0,
		};
		assert_eq!(
			window_state(&peak, &morning),
			WindowState::Closed { opens_in: 90 }
		);
		let evening = ZoneTime {
			hour: 23,
			..morning
		};
		assert_eq!(
			window_state(&peak, &evening),
			WindowState::Open { left: 90 }
		);
		// Just after midnight it is still yesterday's window.
		let late = ZoneTime {
			hour: 0,
			minute: 10,
			..morning
		};
		assert_eq!(window_state(&peak, &late), WindowState::Open { left: 20 });
	}

	#[test]
	fn a_weekdays_only_window_skips_the_weekend() {
		let core = window(10 * 60, 16 * 60, true);
		let saturday = ZoneTime {
			hour: 12,
			minute: 0,
			second: 0,
			weekday: 5,
			date: NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
			offset_secs: 0,
		};
		// Closed all weekend: next open Monday at 10:00, 46 hours away.
		assert_eq!(
			window_state(&core, &saturday),
			WindowState::Closed { opens_in: 46 * 60 }
		);
		let monday = ZoneTime {
			weekday: 0,
			..saturday
		};
		assert_eq!(
			window_state(&core, &monday),
			WindowState::Open { left: 240 }
		);
		// A window over midnight belongs to the day it opened.
		let night = window(22 * 60, 2 * 60, true);
		let saturday_small_hours = ZoneTime {
			hour: 1,
			..saturday
		};
		assert!(window_state(&night, &saturday_small_hours).is_open());
		assert_eq!(zone_runs(&night, 5), [(0, 120)]);
		let sunday_small_hours = ZoneTime {
			hour: 1,
			weekday: 6,
			..saturday
		};
		assert!(!window_state(&night, &sunday_small_hours).is_open());
		assert!(zone_runs(&night, 6).is_empty());
		assert_eq!(zone_runs(&night, 0), [(1_320, 1_440)]);
	}

	#[test]
	fn a_window_is_moved_into_the_local_day() {
		// Midnight in UTC: Tokyo is at 09:00 on a Sunday.
		let midnight = at("2026-12-06T00:00:00Z");
		let evening = window(18 * 60, 22 * 60, false);
		assert_eq!(
			local_runs("Asia/Tokyo", &evening, midnight),
			[(9 * 60, 13 * 60)]
		);
		// One over the city's midnight lands as one run in the local day.
		let late = window(22 * 60, 2 * 60, false);
		assert_eq!(
			local_runs("Asia/Tokyo", &late, midnight),
			[(13 * 60, 17 * 60)]
		);
		// One that runs into the local day from the city's day before.
		let early = window(5 * 60, 10 * 60, false);
		assert_eq!(
			local_runs("Asia/Tokyo", &early, midnight),
			[(0, 60), (20 * 60, DAY as u16)]
		);
		// A whole day is one run.
		let always = window(0, 0, false);
		assert_eq!(
			local_runs("Asia/Tokyo", &always, midnight),
			[(0, DAY as u16)]
		);
		// A weekdays-only window leaves out the weekend: this local day runs
		// from Sunday 09:00 to Monday 09:00 in Tokyo, so the office is shut
		// all of it, and opens at the very start of the next one.
		let office = window(9 * 60, 17 * 60, true);
		assert_eq!(local_runs("Asia/Tokyo", &office, midnight), []);
		let next_midnight = at("2026-12-07T00:00:00Z");
		assert_eq!(
			local_runs("Asia/Tokyo", &office, next_midnight),
			[(0, 8 * 60)]
		);
	}

	#[test]
	fn the_library_survives_a_round_trip() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("clock.sqlite3");
		let now = at("2026-12-06T10:00:00Z");
		let mut zone = Zone::new("Tokyo", "Asia/Tokyo");
		zone.windows.push(window(60, 120, true));
		let library = Library {
			stopwatch: Stopwatch {
				started_at: Some(now),
				accumulated_ms: 5,
				laps: vec![3],
			},
			timers: vec![Timer::new(60_000, "Tea", now)],
			zones: vec![zone],
			pinned: true,
			gutter_zone: None,
		};
		write(&path, &library).unwrap();
		assert_eq!(read(&path).unwrap(), library);
	}
}

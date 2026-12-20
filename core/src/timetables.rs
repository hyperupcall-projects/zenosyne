//! Timetables: when a place is open, someone's office hours, a service's
//! peak hours. They are shown as narrow coloured rails beside the day view's
//! hours rather than as events, so a block that lasts most of the day never
//! squeezes the events beside it.
//!
//! A timetable is a name, a colour and, for each day of the week, any number
//! of blocks. A block can run past midnight into the next day. Blocks are in
//! the timetable's own time zone when it has one (DeepSeek's peak hours are
//! set in UTC), else in the local time of whichever device shows them.
//!
//! Timetables are shared settings, one row each (`calendar.timetables/<id>`).
//! Whether one is shown is a calendar source switch like any other, under the
//! id `timetable:<id>` (see [`source_id`]).

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use chrono::{Datelike, Local, NaiveDate, NaiveTime};
use iced_core::Color;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::calendar::{self, Event, time_format::TimeFormat};
use crate::config::{CalendarSettings, Config};
use crate::hex::HexColor;

/// Minutes in a day.
pub const DAY: u16 = 1_440;

/// The days of the week, Monday first, as blocks are kept.
pub const WEEKDAYS: [&str; 7] = [
	"Monday",
	"Tuesday",
	"Wednesday",
	"Thursday",
	"Friday",
	"Saturday",
	"Sunday",
];

/// How a timetable's calendar source switch is named: `timetable:<id>`.
pub const SOURCE_PREFIX: &str = "timetable:";

/// The width of one timetable's rail beside the hours, in pixels.
pub const RAIL_WIDTH: f32 = 5.0;
/// The room between two rails, and after the last.
pub const RAIL_GAP: f32 = 2.0;

/// The colours a timetable can be drawn in. They are deep enough to read as
/// a rail a few pixels wide on the light and dark themes alike.
pub const COLORS: [u32; 10] = [
	0x2B_6C_B0, // blue
	0x2F_85_5A, // green
	0xC0_56_21, // orange
	0x6B_46_C1, // purple
	0xB8_32_80, // pink
	0x0F_76_6E, // teal
	0xB7_79_1F, // amber
	0xC5_30_30, // red
	0x2C_7A_9B, // cyan
	0x5A_67_78, // slate
];

/// One of [`COLORS`].
pub fn color(index: usize) -> HexColor {
	let rgb = COLORS[index % COLORS.len()];
	HexColor(Color::from_rgb8(
		(rgb >> 16) as u8,
		(rgb >> 8) as u8,
		rgb as u8,
	))
}

/// A stretch of one day, in minutes after that day's midnight. `end` is
/// after `start`, and can pass midnight (`1_440`) by up to a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Block {
	pub start: u16,
	pub end: u16,
}

impl Block {
	/// A block from `start` lasting `length` minutes, at least one and at most
	/// a day.
	pub fn new(start: u16, length: u16) -> Self {
		let start = start % DAY;
		Self {
			start,
			end: start + length.clamp(1, DAY),
		}
	}

	pub fn length(self) -> u16 {
		self.end.saturating_sub(self.start).max(1)
	}

	/// Whether it ends on the next day.
	pub fn ends_next_day(self) -> bool {
		self.end > DAY
	}

	/// The same block with its start moved, keeping its length.
	pub fn starting(self, start: u16) -> Self {
		Self::new(start, self.length())
	}

	/// The same block ending at `end` minutes past its day's midnight. An end
	/// at or before the start is taken to be on the next day.
	pub fn ending(self, end: u16) -> Self {
		let end = end % DAY;
		let length = (i32::from(end) - i32::from(self.start)).rem_euclid(i32::from(DAY));
		Self::new(self.start, if length == 0 { DAY } else { length as u16 })
	}
}

/// Somewhere to add another block to `blocks`: an hour after the last one
/// ends, or 9 to 5 on an empty day.
pub fn next_block(blocks: &[Block]) -> Block {
	match blocks.iter().map(|block| block.end).max() {
		Some(end) if end + 60 < DAY => Block::new(end + 60, 60.min(DAY - end - 60)),
		Some(_) => Block::new(DAY - 60, 60),
		None => Block::new(9 * 60, 8 * 60),
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timetable {
	pub id: u64,
	pub name: String,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub description: String,
	pub color: HexColor,
	/// The IANA time zone its blocks are set in, like `UTC`. `None` means the
	/// local time of whichever device shows it.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub tz: Option<String>,
	/// The blocks of each day of the week, Monday first.
	#[serde(default)]
	pub days: [Vec<Block>; 7],
}

impl Timetable {
	/// An empty timetable with an id of its own, in the first colour none of
	/// `others` uses.
	pub fn new(name: impl Into<String>, others: &[Timetable]) -> Self {
		let used: Vec<HexColor> = others.iter().map(|table| table.color).collect();
		let color = (0..COLORS.len())
			.map(color)
			.find(|color| !used.contains(color))
			.unwrap_or_else(|| color(others.len()));
		Self {
			id: new_id(others),
			name: name.into(),
			description: String::new(),
			color,
			tz: None,
			days: Default::default(),
		}
	}

	pub fn source_id(&self) -> String {
		source_id(self.id)
	}

	/// Whether no day has a block.
	pub fn is_empty(&self) -> bool {
		self.days.iter().all(Vec::is_empty)
	}

	/// Sorts each day's blocks by when they start.
	pub fn tidy(&mut self) {
		for day in &mut self.days {
			day.sort_unstable();
			day.dedup();
		}
	}

	/// Where its blocks fall in the day the grid shows for `day`, which
	/// starts `day_start_hour` hours past its midnight, in local time read in
	/// `local`. Minutes are counted on the local clock, as the grid places
	/// events, so they line up on the days the clocks change too.
	pub fn runs(&self, day: NaiveDate, day_start_hour: u32, local: &TimeZone) -> Vec<Run> {
		let zone = self
			.tz
			.as_deref()
			.and_then(|tz| TimeZone::get(tz).ok())
			.unwrap_or_else(|| local.clone());
		let Some(top) =
			civil(day).and_then(|date| at(local, date, (day_start_hour.min(23) * 60) as u16))
		else {
			return Vec::new();
		};
		let bottom = top + jiff::SignedDuration::from_hours(25);
		let offset = (day_start_hour.min(23) * 60) as i32;
		// Minutes from the top of the grid on the local clock, and the time
		// it reads.
		let minutes = |at: jiff::Timestamp| {
			let local = at.to_zoned_datetime(local.clone());
			let date = local.date();
			let days = NaiveDate::from_ymd_opt(
				i32::from(date.year()),
				date.month() as u32,
				date.day() as u32,
			)
			.map_or(0, |date| (date - day).num_days()) as i32;
			let (hour, minute) = (i32::from(local.hour()), i32::from(local.minute()));
			(
				days * i32::from(DAY) + hour * 60 + minute - offset,
				NaiveTime::from_hms_opt(hour as u32, minute as u32, 0).unwrap_or_default(),
			)
		};
		let day_length = i32::from(DAY);
		let mut runs: Vec<Run> = Vec::new();
		// A block can run a day past its own date, so start a day early.
		let Ok(mut date) = top.to_zoned_datetime(zone.clone()).date().yesterday() else {
			return Vec::new();
		};
		let last = bottom.to_zoned_datetime(zone.clone()).date();
		while date <= last {
			let weekday = date.weekday().to_monday_zero_offset() as usize;
			for block in &self.days[weekday] {
				let (Some(opens), Some(closes)) =
					(at(&zone, date, block.start), at(&zone, date, block.end))
				else {
					continue;
				};
				let ((from, opens), (to, closes)) = (minutes(opens), minutes(closes));
				if to <= 0 || from >= day_length || to <= from {
					continue;
				}
				runs.push(Run {
					from: from.max(0),
					to: to.min(day_length),
					opens: (from >= 0).then_some(opens),
					closes: (to <= day_length).then_some(closes),
				});
			}
			let Ok(next) = date.tomorrow() else { break };
			date = next;
		}
		runs.sort_by_key(|run| (run.from, run.to));
		// Blocks that touch or overlap, as today's and yesterday's might, are
		// one stretch.
		let mut merged: Vec<Run> = Vec::new();
		for run in runs {
			match merged.last_mut() {
				Some(last) if last.to >= run.from => {
					if run.to > last.to {
						last.to = run.to;
						last.closes = run.closes;
					}
				}
				_ => merged.push(run),
			}
		}
		merged
	}

	/// [`Self::runs`] in this device's time zone.
	pub fn runs_on(&self, day: NaiveDate, day_start_hour: u32) -> Vec<Run> {
		self.runs(day, day_start_hour, &TimeZone::system())
	}
}

/// Where a timetable's block falls in a displayed day, in minutes from the
/// top of the day's grid, cut to that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
	pub from: i32,
	pub to: i32,
	/// When it opens and closes on the local clock, unless that is outside
	/// the day shown.
	pub opens: Option<NaiveTime>,
	pub closes: Option<NaiveTime>,
}

/// One end of a run, as the day view labels it: "Library Hours, **9a**".
/// The time is set apart so it can be drawn bold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
	/// Minutes from the top of the day's grid.
	pub minutes: i32,
	/// The name and its comma: `Library Hours, `.
	pub name: String,
	/// The local time: `9a`.
	pub time: String,
	pub opens: bool,
}

/// The labelled ends of a timetable's runs, in local time.
pub fn marks(name: &str, runs: &[Run], format: TimeFormat) -> Vec<Mark> {
	let name = format!("{}, ", name.trim());
	let mark = |minutes, at: NaiveTime, opens| Mark {
		minutes,
		name: name.clone(),
		time: calendar::time_format::clock(at, format),
		opens,
	};
	runs.iter()
		.flat_map(|run| {
			[
				run.opens.map(|at| mark(run.from, at, true)),
				run.closes.map(|at| mark(run.to, at, false)),
			]
		})
		.flatten()
		.collect()
}

/// `minutes` after the start of `date` in `zone`. Clocks that skip an hour
/// move the time past the gap, as Google Calendar does.
fn at(zone: &TimeZone, date: jiff::civil::Date, minutes: u16) -> Option<jiff::Timestamp> {
	let date = date
		.checked_add(jiff::Span::new().days(i64::from(minutes / DAY)))
		.ok()?;
	let minute = minutes % DAY;
	let civil = date.at((minute / 60) as i8, (minute % 60) as i8, 0, 0);
	zone.to_ambiguous_timestamp(civil).compatible().ok()
}

fn civil(day: NaiveDate) -> Option<jiff::civil::Date> {
	jiff::civil::Date::new(
		i16::try_from(day.year()).ok()?,
		day.month() as i8,
		day.day() as i8,
	)
	.ok()
}

/// A timetable's calendar source id.
pub fn source_id(id: u64) -> String {
	format!("{SOURCE_PREFIX}{id}")
}

/// Whether a timetable is switched on in View → Calendars.
pub fn shown(table: &Timetable, settings: &CalendarSettings) -> bool {
	calendar::calendar_enabled(&table.source_id(), settings)
}

/// Every timetable, by name. Stored one row each, they come back in no
/// order that means anything, so lists and rails go by name.
pub fn ordered(settings: &CalendarSettings) -> Vec<&Timetable> {
	let mut tables: Vec<_> = settings.timetables.iter().collect();
	tables.sort_by_cached_key(|table| (table.name.to_lowercase(), table.id));
	tables
}

/// The timetables switched on, by name.
pub fn shown_in(settings: &CalendarSettings) -> impl Iterator<Item = &Timetable> {
	ordered(settings)
		.into_iter()
		.filter(|table| shown(table, settings))
}

/// The room the rails of `count` timetables take beside the hours.
pub fn rails_width(count: usize) -> f32 {
	if count == 0 {
		0.0
	} else {
		count as f32 * (RAIL_WIDTH + RAIL_GAP) + RAIL_GAP
	}
}

/// Puts `table` in the settings in place of the one with its id, or adds it.
pub fn save(settings: &mut CalendarSettings, mut table: Timetable) {
	table.tidy();
	match settings
		.timetables
		.iter_mut()
		.find(|other| other.id == table.id)
	{
		Some(other) => *other = table,
		None => settings.timetables.push(table),
	}
}

/// Takes a timetable out of the settings, with its switch.
pub fn remove(settings: &mut CalendarSettings, id: u64) {
	settings.timetables.retain(|table| table.id != id);
	let source = source_id(id);
	settings.disabled.retain(|hidden| hidden != &source);
	settings.source_order.retain(|other| other != &source);
}

/// An id above every one in `others`, from the clock so that two devices
/// adding one at once do not collide.
fn new_id(others: &[Timetable]) -> u64 {
	let now = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.map_or(0, |elapsed| elapsed.as_millis() as u64);
	let highest = others.iter().map(|table| table.id).max().unwrap_or(0);
	now.max(highest + 1)
}

/// An id made from `parts`, the same on every device. Migrations use it, so
/// two devices moving the same thing over make the same timetable. It stays
/// within 2⁵² so it survives JSON readers that use doubles.
fn stable_id(parts: &[&str]) -> u64 {
	let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
	for (index, part) in parts.iter().enumerate() {
		if index > 0 {
			hash = (hash ^ 0x1f).wrapping_mul(0x0100_0000_01b3);
		}
		for byte in part.bytes() {
			hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
		}
	}
	(hash & ((1 << 52) - 1)).max(1_000)
}

/// Adds the timetables whose ids are not there yet. Ones already there,
/// perhaps changed since, are left alone. Returns how many were added.
fn add_missing(settings: &mut CalendarSettings, tables: Vec<(Timetable, bool)>) -> usize {
	let mut added = 0;
	for (table, show) in tables {
		if settings.timetables.iter().any(|other| other.id == table.id) {
			continue;
		}
		if !show {
			let source = table.source_id();
			if !settings.disabled.contains(&source) {
				settings.disabled.push(source);
			}
		}
		settings.timetables.push(table);
		added += 1;
	}
	added
}

// ---------------------------------------------------------------------------
// One-time moves into timetables.

/// The world clock's old time regions as timetables: one per city and name,
/// with a block on each day the region ran. They keep the city's time zone.
pub fn from_clock_windows(zones: &[crate::timekeeping::Zone]) -> Vec<Timetable> {
	let mut tables: Vec<Timetable> = Vec::new();
	for zone in zones {
		for window in &zone.windows {
			let name = match window.label.trim() {
				"" => format!("{} time region", zone.city),
				label => label.to_owned(),
			};
			let id = stable_id(&["clock", &zone.tz, &name]);
			let index = tables.iter().position(|table| table.id == id);
			let table = match index {
				Some(index) => &mut tables[index],
				None => {
					let (light, _) = crate::timekeeping::WINDOW_COLORS
						[usize::from(window.color) % crate::timekeeping::WINDOW_COLORS.len()];
					tables.push(Timetable {
						id,
						name,
						description: String::new(),
						color: HexColor(Color::from_rgb8(
							(light >> 16) as u8,
							(light >> 8) as u8,
							light as u8,
						)),
						tz: Some(zone.tz.clone()),
						days: Default::default(),
					});
					tables.last_mut().expect("just pushed")
				}
			};
			if table.description.is_empty() {
				table.description = window.description.trim().to_owned();
			}
			let block = Block::new(window.start_min, window.length() as u16);
			for (weekday, day) in table.days.iter_mut().enumerate() {
				if window.runs_on(weekday as u32) {
					day.push(block);
				}
			}
		}
	}
	for table in &mut tables {
		table.tidy();
	}
	tables
}

/// The name of the calendar whose events are copied into timetables.
pub const INVISIBLE_CALENDAR: &str = "Invisible";

/// Timetables from a calendar's timed events: one per title, with each day
/// of the week holding the blocks that day most often had. Only events from
/// `today` on are read when a title has any, so a schedule that changed
/// takes its current shape. The flag says whether the title still has
/// events from `today` on.
pub fn from_events(events: &[Event], today: NaiveDate) -> Vec<(Timetable, bool)> {
	let mut titles: BTreeMap<String, Vec<&Event>> = BTreeMap::new();
	for event in events.iter().filter(|event| !event.all_day) {
		let title = event.title.trim();
		if !title.is_empty() && event.end > event.start {
			titles.entry(title.to_owned()).or_default().push(event);
		}
	}
	titles
		.into_iter()
		.enumerate()
		.map(|(index, (title, events))| {
			let upcoming: Vec<&Event> = events
				.iter()
				.copied()
				.filter(|event| event.start.date_naive() >= today)
				.collect();
			let current = !upcoming.is_empty();
			let read = if current { upcoming } else { events };
			let mut dates: BTreeMap<NaiveDate, Vec<Block>> = BTreeMap::new();
			for event in &read {
				let start = calendar::minutes_from_midnight(event.start).clamp(0, 1_439) as u16;
				let length = (event.end - event.start)
					.num_minutes()
					.clamp(1, i64::from(DAY));
				dates
					.entry(event.start.date_naive())
					.or_default()
					.push(Block::new(start, length as u16));
			}
			// Each weekday takes the day plan it had most often; on a tie,
			// the latest.
			let mut seen: [BTreeMap<Vec<Block>, (usize, NaiveDate)>; 7] = Default::default();
			for (date, mut blocks) in dates {
				blocks.sort_unstable();
				blocks.dedup();
				let entry = seen[date.weekday().num_days_from_monday() as usize]
					.entry(blocks)
					.or_insert((0, date));
				entry.0 += 1;
				entry.1 = entry.1.max(date);
			}
			let days = seen.map(|plans| {
				plans
					.into_iter()
					.max_by_key(|(_, (count, last))| (*count, *last))
					.map(|(blocks, _)| blocks)
					.unwrap_or_default()
			});
			let description = read
				.iter()
				.map(|event| event.details.description.trim())
				.find(|text| !text.is_empty())
				.unwrap_or_default()
				.to_owned();
			(
				Timetable {
					id: stable_id(&["calendar", INVISIBLE_CALENDAR, &title]),
					name: title,
					description,
					color: color(index),
					tz: None,
					days,
				},
				current,
			)
		})
		.collect()
}

/// Moves this device's world clock time regions into timetables, then takes
/// them off the clock. Shown, as the clock showed them. Returns whether there
/// were any.
pub fn migrate_clock_windows(database: &Path) -> io::Result<bool> {
	let library = crate::timekeeping::read(database)?;
	if library.zones.iter().all(|zone| zone.windows.is_empty()) {
		return Ok(false);
	}
	let tables = from_clock_windows(&library.zones)
		.into_iter()
		.map(|table| (table, true))
		.collect();
	let added = crate::settings::update(database, |config: &mut Config| {
		add_missing(&mut config.calendar, tables)
	})?;
	// Read again so the clock's other changes since are kept.
	let mut library = crate::timekeeping::read(database)?;
	for zone in &mut library.zones {
		zone.windows.clear();
	}
	crate::timekeeping::write(database, &library)?;
	log::info!("moved the world clock's time regions into {added} timetable(s)");
	Ok(true)
}

/// Copies the events of the calendar named [`INVISIBLE_CALENDAR`] into
/// timetables, once for every device. The events stay where they are. A
/// copy is shown only when the calendar was, and its title still has events
/// to come. Waits, returning `false`, until the calendar and some of its
/// events have been fetched.
pub fn import_invisible_calendar(database: &Path, today: NaiveDate) -> io::Result<bool> {
	let config: Config = crate::settings::load(database, |_| {})?.value;
	if config.calendar.invisible_imported {
		return Ok(false);
	}
	let calendars = calendar::repository::calendars(database).map_err(io::Error::other)?;
	let Some(source) = calendars
		.iter()
		.find(|source| source.name.trim().eq_ignore_ascii_case(INVISIBLE_CALENDAR))
	else {
		return Ok(false);
	};
	let events: Vec<Event> = calendar::repository::all_events(database)
		.map_err(io::Error::other)?
		.into_iter()
		.filter(|event| event.calendar_id == source.id)
		.collect();
	if events.iter().all(|event| event.all_day) {
		return Ok(false);
	}
	let visible = calendar::calendar_enabled(&source.id, &config.calendar);
	let tables: Vec<(Timetable, bool)> = from_events(&events, today)
		.into_iter()
		.map(|(table, current)| (table, visible && current))
		.collect();
	let added = crate::settings::update(database, |config: &mut Config| {
		if config.calendar.invisible_imported {
			return None;
		}
		config.calendar.invisible_imported = true;
		Some(add_missing(&mut config.calendar, tables))
	})?;
	if let Some(added) = added {
		log::info!("copied the {INVISIBLE_CALENDAR} calendar into {added} timetable(s)");
	}
	Ok(added.is_some())
}

/// Both moves, logging rather than failing: neither must stop the app.
pub fn migrate(database: &Path) {
	if let Err(error) = migrate_clock_windows(database) {
		log::warn!("could not move the world clock's time regions into timetables: {error}");
	}
	let today = Local::now().date_naive();
	if let Err(error) = import_invisible_calendar(database, today) {
		log::warn!("could not copy the {INVISIBLE_CALENDAR} calendar into timetables: {error}");
	}
}

#[cfg(test)]
mod tests;

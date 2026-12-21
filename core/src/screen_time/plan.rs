//! What the Android service enforces, and what a group's state is right now.
//!
//! The app writes [`Plan`] as `files/screen-time/plan.json` whenever the
//! rules or the timetables they use change. The service
//! (`android/kotlin/dev/kofler/zenosyne/screentime`) reads it and keeps
//! enforcing it with the app closed, so a timetable is handed over as its
//! weekly blocks rather than as times worked out ahead: the service checks
//! them against its own clock, in the timetable's time zone.

use chrono::NaiveDate;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::{Group, ScheduleMode, Settings};
use crate::timetables::{DAY, Timetable};

/// Bumped when the service must not read an older shape.
pub const VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct Plan<'a> {
	pub version: u32,
	pub settings: &'a Settings,
	/// The timetables the rules name.
	pub timetables: Vec<PlanTimetable>,
	/// The app's clock style, for the times on overlays.
	pub twenty_four_hour: bool,
}

/// A timetable as the service reads it: `[start, end]` minutes after each
/// weekday's midnight, Monday first. An end past 1440 runs into the next day.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanTimetable {
	pub id: u64,
	pub name: String,
	pub tz: Option<String>,
	pub days: [Vec<[u16; 2]>; 7],
}

impl From<&Timetable> for PlanTimetable {
	fn from(table: &Timetable) -> Self {
		Self {
			id: table.id,
			name: table.name.clone(),
			tz: table.tz.clone(),
			days: table.days.clone().map(|blocks| {
				blocks
					.iter()
					.map(|block| [block.start, block.end])
					.collect()
			}),
		}
	}
}

/// Every timetable id the rules refer to.
pub fn referenced(settings: &Settings) -> Vec<u64> {
	let mut ids: Vec<u64> = settings
		.groups
		.iter()
		.filter(|group| group.schedule.mode != ScheduleMode::Off)
		.flat_map(|group| group.schedule.timetables.iter().copied())
		.chain(settings.dnd.timetables.iter().copied())
		.chain(settings.notifications.timetables.iter().copied())
		.collect();
	ids.sort_unstable();
	ids.dedup();
	ids
}

pub fn build<'a>(
	settings: &'a Settings,
	timetables: &[Timetable],
	twenty_four_hour: bool,
) -> Plan<'a> {
	let wanted = referenced(settings);
	Plan {
		version: VERSION,
		settings,
		timetables: timetables
			.iter()
			.filter(|table| wanted.contains(&table.id))
			.map(PlanTimetable::from)
			.collect(),
		twenty_four_hour,
	}
}

/// Whether `table` is open at `at`: whether one of its blocks covers that
/// moment on the timetable's clock (its own zone, or `local`).
pub fn is_open(table: &Timetable, at: jiff::Timestamp, local: &TimeZone) -> bool {
	let zone = table
		.tz
		.as_deref()
		.and_then(|tz| TimeZone::get(tz).ok())
		.unwrap_or_else(|| local.clone());
	let zoned = at.to_zoned_datetime(zone);
	let weekday = zoned.weekday().to_monday_zero_offset() as usize;
	let minute = u16::from(zoned.hour() as u8) * 60 + u16::from(zoned.minute() as u8);
	let yesterday = (weekday + 6) % 7;
	table.days[weekday]
		.iter()
		.any(|block| block.start <= minute && minute < block.end)
		|| table.days[yesterday]
			.iter()
			.any(|block| block.end > DAY && minute < block.end - DAY)
}

/// Why a group is blocked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
	Always,
	/// Paused until then, in milliseconds since the epoch.
	Paused(i64),
	/// During, or outside, the named timetable.
	Schedule(String),
	Limit,
	Opens,
}

impl Blocked {
	pub fn label(&self) -> String {
		match self {
			Self::Always => "Blocked".to_owned(),
			Self::Paused(_) => "Paused".to_owned(),
			Self::Schedule(name) if name.is_empty() => "Blocked by its schedule".to_owned(),
			Self::Schedule(name) => format!("Blocked · {name}"),
			Self::Limit => "Daily limit reached".to_owned(),
			Self::Opens => "Out of opens for today".to_owned(),
		}
	}
}

/// How much of a day a group has used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Used {
	pub ms: u64,
	/// Opens let through today. Once they reach the group's open limit, the
	/// next one is blocked.
	pub opens: u32,
	/// "5 more minutes" taken today.
	pub extensions: u32,
}

/// [`blocked`] in this device's time zone.
pub fn blocked_here(
	group: &Group,
	timetables: &[Timetable],
	date: NaiveDate,
	used: Used,
	now_ms: i64,
) -> Option<Blocked> {
	blocked(group, timetables, date, used, now_ms, &TimeZone::system())
}

/// Whether `group` is blocked at `now_ms` on `date`, having used `used`.
/// The service decides this for itself; the app shows it.
pub fn blocked(
	group: &Group,
	timetables: &[Timetable],
	date: NaiveDate,
	used: Used,
	now_ms: i64,
	local: &TimeZone,
) -> Option<Blocked> {
	if !group.enabled {
		return None;
	}
	if group.blocked {
		return Some(Blocked::Always);
	}
	if let Some(until) = group.paused_until.filter(|until| *until > now_ms) {
		return Some(Blocked::Paused(until));
	}
	if group.schedule.mode != ScheduleMode::Off {
		let at = jiff::Timestamp::from_millisecond(now_ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
		let tables: Vec<&Timetable> = group
			.schedule
			.timetables
			.iter()
			.filter_map(|id| timetables.iter().find(|table| table.id == *id))
			.collect();
		let open = tables.iter().find(|table| is_open(table, at, local));
		match (group.schedule.mode, open) {
			(ScheduleMode::During, Some(table)) => {
				return Some(Blocked::Schedule(table.name.clone()));
			}
			// With no timetable left, "only during" has nothing to allow by.
			(ScheduleMode::Outside, None) if !tables.is_empty() => {
				return Some(Blocked::Schedule(String::new()));
			}
			_ => {}
		}
	}
	if let Some(limit) = group.limit_on(date) {
		let allowed =
			u64::from(limit) + u64::from(used.extensions) * u64::from(super::EXTENSION_MINUTES);
		if used.ms >= allowed * 60_000 {
			return Some(Blocked::Limit);
		}
	}
	if group
		.open_limit
		.is_some_and(|opens| used.opens >= u32::from(opens))
	{
		return Some(Blocked::Opens);
	}
	None
}

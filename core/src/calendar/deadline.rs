//! Typed task deadlines stored in task metadata. Descriptions are user text.
use std::fmt;

use chrono::{Datelike, Months, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

use crate::recurrence::RepeatMode;

const DATE_ERROR: &str = "Enter a deadline as YYYY-MM-DD";
const DATE_TIME_ERROR: &str = "Enter a deadline as YYYY-MM-DD HH:MM";
const INPUT_ERROR: &str = "Enter a deadline as YYYY-MM-DD or YYYY-MM-DD HH:MM";
const TIME_ERROR: &str = "Enter a time as HH:MM";

/// When a task must be finished. Without a time the whole day counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Deadline {
	pub date: NaiveDate,
	pub time: Option<NaiveTime>,
	/// On a repeating task, how each occurrence's deadline follows its day.
	/// `date` is then the first occurrence's, and [`get`] works out the
	/// others'. Older versions ignore it and see the first deadline.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub each: Option<Each>,
}

/// How a repeating task's deadline follows each occurrence, in the terms its
/// repeat is chosen in. Each lands on or after the occurrence's day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Each {
	/// This many days after the occurrence's day; 0 is the same day.
	DaysAfter(u16),
	/// The first of this weekday, counted from Monday as 0.
	Weekday(u8),
	/// The first of this day of the month. A month too short for it ends
	/// on its last day.
	MonthDay(u8),
	/// The first of this day of the year. February 29 is February 28 in a
	/// year without one.
	YearDay { month: u8, day: u8 },
}

impl Each {
	/// The deadline day of an occurrence on `day`.
	pub fn resolve(self, day: NaiveDate) -> NaiveDate {
		match self {
			Self::DaysAfter(days) => day + chrono::Duration::days(i64::from(days)),
			Self::Weekday(weekday) => {
				let ahead = (i64::from(weekday.min(6))
					- i64::from(day.weekday().num_days_from_monday()))
				.rem_euclid(7);
				day + chrono::Duration::days(ahead)
			}
			Self::MonthDay(wanted) => {
				let first = day.with_day(1).unwrap_or(day);
				let this = clamp_day(first, wanted);
				if this >= day {
					this
				} else {
					first
						.checked_add_months(Months::new(1))
						.map_or(this, |next| clamp_day(next, wanted))
				}
			}
			Self::YearDay { month, day: wanted } => {
				let in_year = |year: i32| {
					NaiveDate::from_ymd_opt(year, u32::from(month.clamp(1, 12)), 1)
						.map(|first| clamp_day(first, wanted))
				};
				match in_year(day.year()) {
					Some(this) if this >= day => this,
					_ => in_year(day.year() + 1).unwrap_or(day),
				}
			}
		}
	}

	/// The kind a repeat of `mode` chooses its deadline with, landing on
	/// `date` for an occurrence on `anchor`.
	pub fn natural(mode: RepeatMode, anchor: NaiveDate, date: NaiveDate) -> Self {
		match mode {
			RepeatMode::Weekly | RepeatMode::Weekdays => {
				Self::Weekday(date.weekday().num_days_from_monday() as u8)
			}
			RepeatMode::Monthly => Self::MonthDay(date.day() as u8),
			RepeatMode::Yearly => Self::YearDay {
				month: date.month() as u8,
				day: date.day() as u8,
			},
			RepeatMode::Daily | RepeatMode::Custom | RepeatMode::Never => {
				Self::DaysAfter((date - anchor).num_days().clamp(0, i64::from(u16::MAX)) as u16)
			}
		}
	}

	/// Whether a repeat of `mode` chooses its deadline this way.
	pub fn suits(self, mode: RepeatMode) -> bool {
		matches!(
			(self, mode),
			(
				Self::DaysAfter(_),
				RepeatMode::Daily | RepeatMode::Custom | RepeatMode::Never
			) | (Self::Weekday(_), RepeatMode::Weekly | RepeatMode::Weekdays)
				| (Self::MonthDay(_), RepeatMode::Monthly)
				| (Self::YearDay { .. }, RepeatMode::Yearly)
		)
	}

	/// This deadline in the terms a repeat of `mode` chooses it, for a
	/// series starting on `anchor`.
	pub fn for_mode(self, mode: RepeatMode, anchor: NaiveDate) -> Self {
		if self.suits(mode) {
			self
		} else {
			Self::natural(mode, anchor, self.resolve(anchor))
		}
	}

	/// "the same day", "2 days later", "Friday", "the 15th", "April 15".
	pub fn describe(self) -> String {
		match self {
			Self::DaysAfter(0) => "the same day".into(),
			Self::DaysAfter(1) => "the next day".into(),
			Self::DaysAfter(days) => format!("{days} days later"),
			Self::Weekday(weekday) => weekday_name(weekday).into(),
			Self::MonthDay(day) => format!("the {} of the month", ordinal(u32::from(day))),
			Self::YearDay { month, day } => NaiveDate::from_ymd_opt(2024, u32::from(month), 1)
				.map_or_else(String::new, |first| format!("{} {day}", first.format("%B"))),
		}
	}
}

/// `wanted` day of `first`'s month, or its last day when it has fewer.
fn clamp_day(first: NaiveDate, wanted: u8) -> NaiveDate {
	let mut day = u32::from(wanted.max(1));
	loop {
		if let Some(date) = first.with_day(day) {
			return date;
		}
		day -= 1;
	}
}

pub fn weekday_name(weekday: u8) -> &'static str {
	match Weekday::try_from(weekday.min(6)).unwrap_or(Weekday::Mon) {
		Weekday::Mon => "Monday",
		Weekday::Tue => "Tuesday",
		Weekday::Wed => "Wednesday",
		Weekday::Thu => "Thursday",
		Weekday::Fri => "Friday",
		Weekday::Sat => "Saturday",
		Weekday::Sun => "Sunday",
	}
}

/// "1st", "2nd", "23rd", "11th".
pub fn ordinal(n: u32) -> String {
	let suffix = match (n % 10, n % 100) {
		(_, 11..=13) => "th",
		(1, _) => "st",
		(2, _) => "nd",
		(3, _) => "rd",
		_ => "th",
	};
	format!("{n}{suffix}")
}

impl Deadline {
	/// The text a person types: `YYYY-MM-DD` or `YYYY-MM-DD HH:MM`.
	pub fn value(&self) -> String {
		match self.time {
			Some(time) => format!("{} {}", self.date, time.format("%H:%M")),
			None => self.date.to_string(),
		}
	}

	/// Whether the deadline has passed. A day-only deadline lapses once the
	/// day is over; one with a time lapses at that minute.
	pub fn is_past(&self, now: NaiveDateTime) -> bool {
		match self.time {
			Some(time) => self.date.and_time(time) < now,
			None => self.date < now.date(),
		}
	}
}

impl fmt::Display for Deadline {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.value())
	}
}

/// Read the typed deadline from task metadata, never from the description.
/// An occurrence of a repeating task gets its own, from the day it was
/// scheduled for.
pub fn get(event: &super::Event) -> Option<Deadline> {
	let deadline = stored(event)?;
	Some(match deadline.each {
		Some(each) if event.is_recurring() => Deadline {
			date: each.resolve(
				event
					.details
					.original_start
					.unwrap_or(event.start)
					.date_naive(),
			),
			..deadline
		},
		_ => deadline,
	})
}

/// The deadline as stored, before it is worked out for an occurrence.
pub fn stored(event: &super::Event) -> Option<Deadline> {
	crate::timeblocking::metadata_ref(event).and_then(|metadata| metadata.deadline)
}

/// The deadline to store once the deadline field reads `typed`. A field
/// still showing the occurrence's own deadline keeps the stored one, so a
/// repeating task's deadline goes on following each occurrence.
pub fn edited(event: &super::Event, typed: Option<Deadline>) -> Option<Deadline> {
	let same = |a: Deadline, b: Deadline| a.date == b.date && a.time == b.time;
	match (typed, get(event)) {
		(Some(typed), Some(shown)) if same(typed, shown) => stored(event),
		_ => typed,
	}
}

/// The deadline of a task starting to repeat by `mode` from `anchor`, or no
/// longer repeating. A repeating one follows each occurrence, in the terms
/// the repeat is chosen in; a one-off keeps its first deadline.
pub fn for_repeat(deadline: Deadline, mode: RepeatMode, anchor: NaiveDate) -> Deadline {
	if matches!(mode, RepeatMode::Never) {
		return Deadline {
			each: None,
			..deadline
		};
	}
	let each = deadline.each.map_or_else(
		|| Each::natural(mode, anchor, deadline.date.max(anchor)),
		|each| each.for_mode(mode, anchor),
	);
	Deadline {
		date: each.resolve(anchor),
		time: deadline.time,
		each: Some(each),
	}
}

pub fn input_text(event: &super::Event) -> String {
	get(event)
		.map(|deadline| deadline.value())
		.unwrap_or_default()
}

pub fn parse_date(value: &str) -> Result<NaiveDate, String> {
	let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| DATE_ERROR.to_owned())?;
	if date.to_string() != value {
		return Err(DATE_ERROR.into());
	}
	Ok(date)
}

pub fn parse_time(value: &str) -> Result<NaiveTime, String> {
	let time = NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| TIME_ERROR.to_owned())?;
	if time.format("%H:%M").to_string() != value {
		return Err(TIME_ERROR.into());
	}
	Ok(time)
}

fn parse_date_time(value: &str) -> Result<Deadline, String> {
	let (date, time) = value
		.split_once(' ')
		.ok_or_else(|| DATE_TIME_ERROR.to_owned())?;
	match (parse_date(date.trim()), parse_time(time.trim())) {
		(Ok(date), Ok(time)) => Ok(Deadline {
			date,
			time: Some(time),
			each: None,
		}),
		_ => Err(DATE_TIME_ERROR.into()),
	}
}

/// What the deadline field accepts: a day, or a day and a time.
pub fn parse_input(input: &str) -> Result<Deadline, String> {
	let input = input.trim();
	if input.contains(char::is_whitespace) {
		parse_date_time(input).map_err(|_| INPUT_ERROR.to_owned())
	} else {
		parse_date(input)
			.map(|date| Deadline {
				date,
				time: None,
				each: None,
			})
			.map_err(|_| INPUT_ERROR.to_owned())
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	fn date(text: &str) -> NaiveDate {
		parse_date(text).unwrap()
	}
	fn at(text: &str) -> Deadline {
		parse_input(text).unwrap()
	}

	#[test]
	fn typed_input_accepts_a_day_or_a_day_and_time() {
		assert_eq!(at("2026-10-30").time, None);
		assert_eq!(at(" 2026-10-30 17:00 ").value(), "2026-10-30 17:00");
		assert_eq!(at("2026-10-30").to_string(), "2026-10-30");
		assert_eq!(at("2026-10-30 17:00").to_string(), "2026-10-30 17:00");
		for bad in ["2026-02-30", "2026-10-30 25:00", "soon", "2026-10-30 1700"] {
			assert!(parse_input(bad).unwrap_err().contains("YYYY-MM-DD"));
		}
	}

	#[test]
	fn each_occurrence_is_due_on_or_after_its_day_in_the_terms_of_its_repeat() {
		// 2026-12-07 is a Monday.
		let monday = date("2026-12-07");
		assert_eq!(Each::DaysAfter(0).resolve(monday), monday);
		assert_eq!(Each::DaysAfter(2).resolve(monday), date("2026-12-09"));
		assert_eq!(Each::Weekday(4).resolve(monday), date("2026-12-11"));
		assert_eq!(Each::Weekday(0).resolve(monday), monday);
		assert_eq!(
			Each::Weekday(6).resolve(date("2026-12-08")),
			date("2026-12-13")
		);
		assert_eq!(Each::MonthDay(15).resolve(monday), date("2026-12-15"));
		assert_eq!(Each::MonthDay(3).resolve(monday), date("2027-01-03"));
		assert_eq!(
			Each::MonthDay(31).resolve(date("2027-02-03")),
			date("2027-02-28")
		);
		let april = Each::YearDay { month: 4, day: 15 };
		assert_eq!(april.resolve(monday), date("2027-04-15"));
		assert_eq!(april.resolve(date("2027-01-01")), date("2027-04-15"));
		let leap = Each::YearDay { month: 2, day: 29 };
		assert_eq!(leap.resolve(date("2027-01-01")), date("2027-02-28"));
		assert_eq!(leap.resolve(date("2028-01-01")), date("2028-02-29"));
	}

	#[test]
	fn starting_to_repeat_keeps_the_first_deadline_and_follows_each_occurrence() {
		let monday = date("2026-12-07");
		let friday = Deadline {
			date: date("2026-12-11"),
			time: parse_time("17:00").ok(),
			each: None,
		};
		let weekly = for_repeat(friday, RepeatMode::Weekly, monday);
		assert_eq!(weekly.each, Some(Each::Weekday(4)));
		assert_eq!((weekly.date, weekly.time), (friday.date, friday.time));
		let daily = for_repeat(friday, RepeatMode::Daily, monday);
		assert_eq!(daily.each, Some(Each::DaysAfter(4)));
		// A chosen kind that suits the new repeat is kept as it is.
		let late = Deadline {
			each: Some(Each::MonthDay(31)),
			..friday
		};
		assert_eq!(
			for_repeat(late, RepeatMode::Monthly, date("2027-02-03")).each,
			Some(Each::MonthDay(31))
		);
		// Another kind is put in the new repeat's terms.
		let monthly = for_repeat(weekly, RepeatMode::Monthly, monday);
		assert_eq!(monthly.each, Some(Each::MonthDay(11)));
		assert_eq!(for_repeat(weekly, RepeatMode::Never, monday).each, None);
		assert_eq!(
			serde_json::to_string(&weekly).unwrap(),
			r#"{"date":"2026-12-11","time":"17:00:00","each":{"weekday":4}}"#
		);
		// Written by a version without it, it reads as a one-off deadline.
		let old: Deadline = serde_json::from_str(r#"{"date":"2026-12-11","time":null}"#).unwrap();
		assert_eq!(old.each, None);
	}

	#[test]
	fn a_timed_deadline_lapses_at_its_minute_and_a_dated_one_at_midnight() {
		let now = date("2026-10-30").and_hms_opt(17, 30, 0).unwrap();
		assert!(at("2026-10-30 17:00").is_past(now));
		assert!(!at("2026-10-30 18:00").is_past(now));
		assert!(!at("2026-10-30").is_past(now));
		assert!(at("2026-10-29").is_past(now));
	}
}

const MARKER_PREFIX: &str = "deadline:";

pub fn source_id(id: &str) -> &str {
	id.strip_prefix(MARKER_PREFIX).unwrap_or(id)
}
pub fn is_marker(event: &super::Event) -> bool {
	event.id.starts_with(MARKER_PREFIX)
}

/// A second, display-only entry for a task's deadline. A timed deadline is a
/// point represented by a short chip; a date-only deadline belongs above the grid.
pub fn marker(task: &super::Event) -> Option<super::Event> {
	use chrono::{Duration, Local, TimeZone};
	if !task.is_task() || is_marker(task) {
		return None;
	}
	let deadline = get(task)?;
	let start = Local
		.from_local_datetime(
			&deadline
				.date
				.and_time(deadline.time.unwrap_or(NaiveTime::MIN)),
		)
		.earliest()?;
	let mut marker = task.clone();
	marker.id = format!("{MARKER_PREFIX}{}", task.id);
	marker.title = format!("Deadline · {}", task.title);
	marker.start = start;
	marker.all_day = deadline.time.is_none();
	marker.end = if marker.all_day {
		super::at_clock(deadline.date.succ_opt()?, 0, 0)
	} else {
		start + Duration::minutes(15)
	};
	Some(marker)
}

/// The calendar cell holding the marker; date-only deadlines use calendar dates.
pub fn on_day(marker: &super::Event, day: NaiveDate, day_start_hour: u32) -> bool {
	if marker.all_day {
		marker.start.date_naive() == day
	} else {
		super::day_at(marker.start, day_start_hour) == day
	}
}

#[cfg(test)]
mod marker_tests {
	use super::*;
	fn task() -> super::super::Event {
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 42,
			metadata: Default::default(),
		});
		task
	}
	#[test]
	fn deadlines_project_to_their_own_day_and_leave_the_schedule_intact() {
		let mut task = task();
		let schedule = (task.start, task.end);
		let day = task.start.date_naive().succ_opt().unwrap();
		task.details.task_data.as_mut().unwrap().metadata.deadline =
			Some(parse_input(&format!("{day} 17:30")).unwrap());
		let timed = marker(&task).unwrap();
		assert!(is_marker(&timed));
		assert_eq!(source_id(&timed.id), task.id);
		assert_eq!(timed.start.date_naive(), day);
		assert_eq!(timed.start.time(), parse_time("17:30").unwrap());
		assert!(!timed.all_day);
		assert!(on_day(&timed, day, 0));
		assert!(!on_day(&timed, task.start.date_naive(), 0));
		assert_eq!((task.start, task.end), schedule);
		assert!(marker(&timed).is_none());
		let mut draft = super::super::EditDraft::from_event(&task);
		assert_eq!(draft.deadline().unwrap(), get(&task));
		draft.deadline_text = day.to_string();
		assert_eq!(draft.deadline().unwrap().unwrap().time, None);
		draft.deadline_text.clear();
		assert_eq!(draft.deadline().unwrap(), None);
		draft.deadline_text = "2026-02-30".into();
		assert!(draft.deadline().is_err());
		task.details.task_data.as_mut().unwrap().metadata.deadline = Some(Deadline {
			date: day,
			time: None,
			each: None,
		});
		let dated = marker(&task).unwrap();
		assert!(dated.all_day);
		assert!(on_day(&dated, day, 4));
		assert!(!on_day(&dated, day.pred_opt().unwrap(), 4));
	}

	#[test]
	fn an_occurrence_of_a_repeating_task_has_its_own_deadline() {
		use chrono::Duration;
		let mut occurrence = task();
		let first = occurrence.start.date_naive();
		let deadline = Deadline {
			date: first + Duration::days(1),
			time: None,
			each: Some(Each::DaysAfter(1)),
		};
		occurrence
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.deadline = Some(deadline);
		occurrence.details.recurring_event_id = Some("series".into());
		occurrence.details.original_start = Some(occurrence.start + Duration::days(7));
		// Moved to another day, it is still due after the day it was for.
		occurrence.start += Duration::days(9);
		let own = get(&occurrence).unwrap();
		assert_eq!(own.date, first + Duration::days(8));
		assert_eq!(stored(&occurrence), Some(deadline));
		let marker = marker(&occurrence).unwrap();
		assert_eq!(marker.start.date_naive(), own.date);
		// The field still showing it keeps how it follows each occurrence;
		// another day typed in is that occurrence's alone.
		assert_eq!(
			edited(&occurrence, Some(Deadline { each: None, ..own })),
			Some(deadline)
		);
		let other = Deadline {
			date: own.date + Duration::days(1),
			time: None,
			each: None,
		};
		assert_eq!(edited(&occurrence, Some(other)), Some(other));
		assert_eq!(edited(&occurrence, None), None);
	}
}

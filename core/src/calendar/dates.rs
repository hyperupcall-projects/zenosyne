//! Days, weeks and months: when a day starts and ends, what falls on it, and how
//! dates are written.

use super::*;

/// The day an editor's end date field shows. An all-day end is Google's
/// exclusive midnight, so the field shows the day before it: the last day the
/// event covers. A timed end shows the day it falls on.
pub fn last_day(start: DateTime<Local>, end: DateTime<Local>, all_day: bool) -> NaiveDate {
	if !all_day {
		return end.date_naive();
	}
	let day = end.date_naive();
	day.pred_opt().unwrap_or(day).max(start.date_naive())
}

/// Moves a span to start on `day`, keeping its clock times and its length in
/// days.
/// Moves an event's start to `day`. The end stays where it is, unless the start
/// has gone past it: then the end follows, so the event keeps its length.
pub fn start_on_day(
	start: DateTime<Local>,
	end: DateTime<Local>,
	day: NaiveDate,
	all_day: bool,
) -> (DateTime<Local>, DateTime<Local>) {
	let (moved, followed) = move_start_day(start, end, day, all_day);
	(moved, if moved < end { end } else { followed })
}

pub fn move_start_day(
	start: DateTime<Local>,
	end: DateTime<Local>,
	day: NaiveDate,
	all_day: bool,
) -> (DateTime<Local>, DateTime<Local>) {
	let shift = day - start.date_naive();
	let end_day = end.date_naive() + shift;
	if all_day {
		(at_clock(day, 0, 0), at_clock(end_day, 0, 0))
	} else {
		(
			at_clock(day, start.hour(), start.minute()),
			at_clock(end_day, end.hour(), end.minute()),
		)
	}
}

/// The end for an end date field reading `day`: the midnight after it for an
/// all-day event, or the same clock time on that day for a timed one.
pub fn end_on_day(end: DateTime<Local>, day: NaiveDate, all_day: bool) -> DateTime<Local> {
	if all_day {
		at_clock(day.succ_opt().unwrap_or(day), 0, 0)
	} else {
		at_clock(day, end.hour(), end.minute())
	}
}

/// The span after switching between all-day and timed, covering the same
/// days.
///
/// Going all-day, a timed end exactly at midnight does not count its day.
/// Going back, the clock texts the user last typed are put back on the first
/// and last days, falling back to an hour from the start when they do not
/// make a valid span.
pub fn switch_all_day(
	start: DateTime<Local>,
	end: DateTime<Local>,
	all_day: bool,
	start_text: &str,
	end_text: &str,
) -> (DateTime<Local>, DateTime<Local>) {
	let first = start.date_naive();
	if all_day {
		let mut last = end.date_naive();
		if end > start && end.time() == chrono::NaiveTime::MIN {
			last = last.pred_opt().unwrap_or(last);
		}
		let last = last.max(first);
		return (
			at_clock(first, 0, 0),
			at_clock(last.succ_opt().unwrap_or(last), 0, 0),
		);
	}
	let last = last_day(start, end, true);
	let (start_hour, start_minute) = parse_clock(start_text).unwrap_or((9, 0));
	let start = at_clock(first, start_hour, start_minute);
	let end = parse_clock(end_text)
		.map(|(hour, minute)| at_clock(last, hour, minute))
		.filter(|end| *end > start)
		.unwrap_or(start + chrono::Duration::hours(1));
	(start, end)
}

/// Parses an `HH:MM` (or `H:MM`) clock time. Anything else is rejected.
pub fn parse_clock(text: &str) -> Option<(u32, u32)> {
	let (hour, minute) = text.trim().split_once(':')?;
	let hour: u32 = hour.trim().parse().ok()?;
	let minute: u32 = minute.trim().parse().ok()?;
	if hour > 23 || minute > 59 {
		return None;
	}
	Some((hour, minute))
}

/// The instant a local clock reading means.
///
/// A reading that happens twice, when the clocks go back, is the first of the
/// two. One that never happens, when they go forward, moves ahead by the size
/// of the jump: 2:30am becomes 3:30am. That is how calendars generally treat
/// it, and it keeps the event on the day it was meant for.
pub fn local_time(naive: chrono::NaiveDateTime) -> DateTime<Local> {
	match Local.from_local_datetime(&naive) {
		chrono::offset::LocalResult::Single(when)
		| chrono::offset::LocalResult::Ambiguous(when, _) => when,
		chrono::offset::LocalResult::None => {
			// Read it with the offset in force before the jump.
			let before = naive - chrono::Duration::days(1);
			let offset = Local.offset_from_local_datetime(&before).earliest();
			let utc = offset.map_or(naive, |offset| naive - offset.fix());
			utc.and_utc().with_timezone(&Local)
		}
	}
}

/// A local instant at a clock time on a given date, resolving daylight saving
/// through [`local_time`].
pub fn at_clock(day: NaiveDate, hour: u32, minute: u32) -> DateTime<Local> {
	local_time(day.and_hms_opt(hour, minute, 0).unwrap_or_default())
}

/// Membership rule used by the repository and range selectors.
pub(super) fn event_on_day(event: &Event, day: NaiveDate, day_end_hour: u32) -> bool {
	event_on_day_within(event, day, || day_bounds(day, day_end_hour))
}

/// Where `day` begins and ends, given the hour the day turns over.
pub fn day_bounds(day: NaiveDate, day_end_hour: u32) -> (DateTime<Local>, DateTime<Local>) {
	(
		at_clock(day, day_end_hour, 0),
		at_clock(day.succ_opt().unwrap_or(day), day_end_hour, 0),
	)
}

/// [`event_on_day`] for loops over many events: the caller works out the
/// day's bounds once, since turning a local clock reading into an instant is
/// far dearer than the comparisons themselves.
pub(super) fn event_on_day_within(
	event: &Event,
	day: NaiveDate,
	bounds: impl FnOnce() -> (DateTime<Local>, DateTime<Local>),
) -> bool {
	if event.is_task() {
		return true;
	}
	event_overlaps_day(event, day, bounds)
}

/// Whether an event takes up part of `day`, or a task is planned for it.
pub fn happens_on(event: &Event, day: NaiveDate, day_end_hour: u32) -> bool {
	event_overlaps_day(event, day, || day_bounds(day, day_end_hour))
}

pub(super) fn event_overlaps_day(
	event: &Event,
	day: NaiveDate,
	bounds: impl FnOnce() -> (DateTime<Local>, DateTime<Local>),
) -> bool {
	if event.all_day {
		return event.start.date_naive() == day
			|| (event.start.date_naive() < day && event.end.date_naive() > day);
	}
	let (start, end) = bounds();
	event.start < end && event.end > start
}

/// The days of a range, each with its bounds.
pub(super) type RangeBounds = Vec<(NaiveDate, (DateTime<Local>, DateTime<Local>))>;

pub(super) fn range_bounds(days: &[NaiveDate], day_end_hour: u32) -> RangeBounds {
	days.iter()
		.map(|&day| (day, day_bounds(day, day_end_hour)))
		.collect()
}

/// Whether `event` is on any day of a range from [`range_bounds`].
pub(super) fn on_any_day(event: &Event, days: &RangeBounds) -> bool {
	days.iter()
		.any(|&(day, bounds)| event_on_day_within(event, day, || bounds))
}

/// The calendar day `now` belongs to, given the hour the day ends.
///
/// With the default midnight boundary this is simply today's date. With a later
/// boundary the small hours still belong to the day that is ending, so a 3am
/// end of day keeps 1am on the previous date. The date an event is stored under
/// never changes; this only decides which day's view it lands in.
pub fn day_at(now: DateTime<Local>, day_end_hour: u32) -> NaiveDate {
	let date = now.date_naive();
	if now.hour() < day_end_hour.min(24) {
		date.pred_opt().unwrap_or(date)
	} else {
		date
	}
}

/// Minutes from local midnight, used to place events and the needle.
pub fn minutes_from_midnight(when: DateTime<Local>) -> i32 {
	when.hour() as i32 * 60 + when.minute() as i32
}

pub fn clock_label(when: DateTime<Local>) -> String {
	format!("{:02}:{:02}", when.hour(), when.minute())
}

/// An hour of the day as the grid's gutter spells it, matching Google
/// Calendar: "12 AM", "9 AM", "12 PM", "1 PM".
pub fn hour_label(hour: u32) -> String {
	match hour % 24 {
		0 => "12 AM".to_owned(),
		12 => "12 PM".to_owned(),
		1..=11 => format!("{} AM", hour % 24),
		hour => format!("{} PM", hour - 12),
	}
}

/// Pulls the calendars and the events of `day`, refreshing the access token if
/// needed. The day's window ends at `day_end_hour`, so a day that ends at 3am
/// still includes the small hours of the next morning.
pub fn sync_day(
	client: &GoogleClient,
	day: NaiveDate,
	day_end_hour: u32,
	app_calendar: Option<&str>,
) -> Result<Snapshot, String> {
	let token = client.access_token()?;
	api::fetch_day(&token, day, day_end_hour, app_calendar)
}

/// Seven or eight days starting at the selected day, or for nine, eight
/// starting at the selected day with the day before it in front.
pub fn week_dates(anchor: NaiveDate, days: u32) -> Vec<NaiveDate> {
	let (start, end) = match days.clamp(7, 9) {
		7 => (0, 7),
		8 => (0, 8),
		_ => (-1, 8),
	};
	(start..end)
		.filter_map(|offset| anchor.checked_add_signed(chrono::Duration::days(offset)))
		.collect()
}

pub fn day_heading(day: NaiveDate, today: NaiveDate) -> String {
	let weekday = weekday_short(day);
	let month = month_short(day.month());
	if day == today {
		format!("Today · {weekday} {month} {}", day.day())
	} else {
		format!("{weekday} {month} {}", day.day())
	}
}

fn weekday_short(day: NaiveDate) -> &'static str {
	match day.weekday().number_from_monday() {
		1 => "Mon",
		2 => "Tue",
		3 => "Wed",
		4 => "Thu",
		5 => "Fri",
		6 => "Sat",
		_ => "Sun",
	}
}

pub fn month_short(month: u32) -> &'static str {
	match month {
		1 => "Jan",
		2 => "Feb",
		3 => "Mar",
		4 => "Apr",
		5 => "May",
		6 => "Jun",
		7 => "Jul",
		8 => "Aug",
		9 => "Sep",
		10 => "Oct",
		11 => "Nov",
		_ => "Dec",
	}
}

/// A compact date for calendar navigation, e.g. "Nov 5" or "May 5".
pub fn month_day_label(day: NaiveDate) -> String {
	let month = month_short(day.month());
	format!("{month} {}", day.day())
}

/// A single day for calendar navigation, e.g. "Wed, Dec 1".
pub fn weekday_month_day_label(day: NaiveDate) -> String {
	format!("{}, {}", weekday_short(day), month_day_label(day))
}

pub(super) fn month_long(month: u32) -> &'static str {
	match month {
		1 => "January",
		2 => "February",
		3 => "March",
		4 => "April",
		5 => "May",
		6 => "June",
		7 => "July",
		8 => "August",
		9 => "September",
		10 => "October",
		11 => "November",
		_ => "December",
	}
}

/// The month a date belongs to, as its first day.
pub fn first_of_month(day: NaiveDate) -> NaiveDate {
	day.with_day(1).unwrap_or(day)
}

/// The month picker's title, e.g. "October 2026".
pub fn month_heading(month: NaiveDate) -> String {
	format!("{} {}", month_long(month.month()), month.year())
}

/// The days laid out in a month grid, padded to whole weeks.
///
/// The leading and trailing days belong to the neighbouring months so every
/// row is full; the caller dims them.
pub fn month_grid(month: NaiveDate, first_day: first_day::FirstDayOfWeek) -> Vec<NaiveDate> {
	let first = first_of_month(month);
	let lead = first_day.days_into_week(first.weekday());
	let start = first - chrono::Duration::days(lead);
	let cells = lead + days_in_month(first) as i64;
	let weeks = (cells + 6) / 7;

	(0..weeks * 7)
		.map(|offset| start + chrono::Duration::days(offset))
		.collect()
}

/// Two whole weeks, starting with the week that holds `anchor`.
pub fn two_week_dates(anchor: NaiveDate, first_day: first_day::FirstDayOfWeek) -> Vec<NaiveDate> {
	let start = first_day.week_start(anchor);
	(0..14)
		.map(|offset| start + chrono::Duration::days(offset))
		.collect()
}

/// How many days the month containing `month` has.
fn days_in_month(month: NaiveDate) -> u32 {
	let first = first_of_month(month);
	let next = first.checked_add_months(Months::new(1)).unwrap_or(first);
	(next - first).num_days() as u32
}

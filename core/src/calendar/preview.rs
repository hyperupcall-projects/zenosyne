//! "View in calendar": the items about to be created, laid over the day or
//! week they land in, before anything is written. Each app draws it its own way.
//!
//! The preview holds a list of [`Proposal`]s rather than reading a form
//! directly, so anything that comes up with several items at once can show them
//! all.

use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveDate, NaiveTime};
use iced_core::Color;

use super::{DraftKind, day_at, minutes_from_midnight, time_format};
use crate::calendar;
use crate::config::CalendarSettings;
use crate::recurrence::{RepeatMode, Rule};

/// What opens the preview.
pub const LABEL: &str = "View in calendar";
/// What tells the new items from the others.
pub const KEY: &str = "Dashed outlines are new. Faded items are already on your calendar.";

/// The span of time the preview shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Span {
	#[default]
	Day,
	Week,
}

/// Something that would be created, as the preview draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
	pub kind: DraftKind,
	pub title: String,
	/// None for an item with no date yet, such as a task without a due date.
	pub when: Option<When>,
	pub color: Color,
}

/// When a proposal happens. A repeating one is its first occurrence plus the
/// rule that produces the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct When {
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	pub all_day: bool,
	pub repeat: Option<Rule>,
}

/// The open preview.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
	pub proposals: Vec<Proposal>,
	pub span: Span,
	/// The day in view, or a day of the week in view.
	pub anchor: NaiveDate,
	/// The proposal picked from the list, drawn with a ring.
	pub focus: Option<usize>,
	/// Whether the proposals came from the form, so its Add button applies.
	pub from_form: bool,
}

impl Proposal {
	pub fn kind_label(&self) -> &'static str {
		kind_label(self.kind)
	}

	/// The occurrences that touch `day`, as start and end instants.
	///
	/// The day's window opens `day_end_minutes` after midnight, as on the
	/// calendar, so an item at 1am with a 3am end of day belongs to the
	/// evening before. A repeating item is tried on the neighbouring dates too,
	/// so an occurrence that runs past midnight still shows where it spills.
	pub fn occurrences_on(
		&self,
		day: NaiveDate,
		day_end_minutes: i32,
	) -> Vec<(DateTime<Local>, DateTime<Local>)> {
		let Some(when) = &self.when else {
			return Vec::new();
		};
		let length = when.end - when.start;
		let starts: Vec<DateTime<Local>> = match &when.repeat {
			Some(rule) if rule.repeats() => {
				let anchor = when.start.date_naive();
				let time = when.start.time();
				// An all-day item covers whole days: look back far enough to
				// catch one that started earlier and runs on.
				let back = if when.all_day {
					length.num_days().max(1) - 1
				} else {
					1
				};
				(-back..=1)
					.filter_map(|offset| day.checked_add_signed(Duration::days(offset)))
					.filter(|date| repeats_on(rule, anchor, *date))
					.filter_map(|date| at_time(date, time))
					.collect()
			}
			_ => vec![when.start],
		};
		let opens = calendar::at_clock(day, 0, 0) + Duration::minutes(i64::from(day_end_minutes));
		let closes = opens + Duration::days(1);
		starts
			.into_iter()
			.map(|start| (start, start + length))
			.filter(|(start, end)| {
				if when.all_day {
					let first = start.date_naive();
					first <= day && day < end.date_naive().max(first + Days::new(1))
				} else {
					*start < closes && *end > opens
				}
			})
			.collect()
	}

	/// The first day the proposal shows on, if it has a date.
	pub fn first_day(&self) -> Option<NaiveDate> {
		self.when.as_ref().map(|when| when.start.date_naive())
	}
}

pub fn kind_label(kind: DraftKind) -> &'static str {
	match kind {
		DraftKind::Task => "Task",
		DraftKind::Event => "Event",
		DraftKind::TimeBlock => "Time block",
		DraftKind::Habit => "Habit",
		DraftKind::Sleep => "Sleep",
	}
}

fn at_time(date: NaiveDate, time: NaiveTime) -> Option<DateTime<Local>> {
	date.and_time(time).and_local_timezone(Local).earliest()
}

/// Whether a simple repeat rule anchored on `anchor` falls on `day`. Custom
/// rules are not expanded: they only show their first occurrence.
pub(crate) fn repeats_on(rule: &Rule, anchor: NaiveDate, day: NaiveDate) -> bool {
	if day < anchor {
		return false;
	}
	if rule.skips.contains(&day) {
		return false;
	}
	if let Ok(Some(last)) = rule.last_day()
		&& day > last
	{
		return false;
	}
	let every = rule.interval.trim().parse::<i64>().unwrap_or(1).max(1);
	let days = (day - anchor).num_days();
	let first = rule.week_start.unwrap_or(chrono::Weekday::Mon);
	let weeks = (week_start(day, first) - week_start(anchor, first)).num_days() / 7;
	let months = i64::from(day.year() - anchor.year()) * 12 + i64::from(day.month())
		- i64::from(anchor.month());
	let hit = match rule.repeat {
		RepeatMode::Never | RepeatMode::Custom => day == anchor,
		RepeatMode::Daily => days % every == 0,
		RepeatMode::Weekdays => day.weekday().number_from_monday() <= 5 && weeks % every == 0,
		RepeatMode::Weekly => {
			rule.weekdays[day.weekday().num_days_from_monday() as usize] && weeks % every == 0
		}
		RepeatMode::Monthly => months % every == 0 && day.day() == anchor.day(),
		RepeatMode::Yearly => {
			(day.year() - anchor.year()) as i64 % every == 0
				&& day.month() == anchor.month()
				&& day.day() == anchor.day()
		}
	};
	hit || (rule.extra.contains(&day))
}

fn week_start(day: NaiveDate, first: chrono::Weekday) -> NaiveDate {
	let offset = (day.weekday().num_days_from_monday() + 7 - first.num_days_from_monday()) % 7;
	day - Duration::days(i64::from(offset))
}

impl Proposal {
	/// Its title, or what it is while it has none.
	pub fn shown_title(&self) -> String {
		if self.title.is_empty() {
			format!("(New {})", self.kind_label().to_lowercase())
		} else {
			self.title.clone()
		}
	}

	/// What it is and when it happens, in words.
	pub fn detail(&self, format: time_format::TimeFormat) -> String {
		let kind = self.kind_label();
		let Some(when) = &self.when else {
			return format!("{kind} · No date yet, so it won't show on the calendar");
		};
		let day = when.start.format("%a, %b %-d");
		let mut detail = if when.all_day {
			let last = (when.end - Duration::days(1)).date_naive();
			if last > when.start.date_naive() {
				format!("{kind} · {day} – {} · All-day", last.format("%a, %b %-d"))
			} else {
				format!("{kind} · {day} · All-day")
			}
		} else {
			let range = time_format::range(when.start, when.end, format);
			format!("{kind} · {day} · {range}")
		};
		if let Some(rule) = &when.repeat {
			detail.push_str(" · ");
			detail.push_str(&rule.summary(when.start.date_naive()));
		}
		detail
	}
}

impl Preview {
	/// A preview of these. The first one with a date is brought into view; the
	/// week is shown when they fall on different days.
	pub fn new(proposals: Vec<Proposal>, from_form: bool, settings: &CalendarSettings) -> Self {
		let days: Vec<NaiveDate> = proposals.iter().filter_map(Proposal::first_day).collect();
		let today = day_at(crate::clock::now(), settings.day_start_hour());
		let anchor = days.iter().min().copied().unwrap_or(today);
		let span = if days.iter().any(|day| *day != anchor) {
			Span::Week
		} else {
			Span::Day
		};
		let focus = proposals.iter().position(|p| p.when.is_some());
		Self {
			proposals,
			span,
			anchor,
			focus,
			from_form,
		}
	}

	/// The days it is showing.
	pub fn days(&self, settings: &CalendarSettings) -> Vec<NaiveDate> {
		match self.span {
			Span::Day => vec![self.anchor],
			Span::Week => settings.week_dates(self.anchor),
		}
	}

	/// Moves by this many days or weeks, depending on the span.
	pub fn shift(&mut self, steps: i32) {
		let days = match self.span {
			Span::Day => i64::from(steps),
			Span::Week => i64::from(steps) * 7,
		};
		self.anchor += Duration::days(days);
	}

	/// Rings a proposal and brings its day into view. Says whether there is one.
	pub fn pick(&mut self, index: usize, settings: &CalendarSettings) -> bool {
		let Some(proposal) = self.proposals.get(index) else {
			return false;
		};
		let day = proposal.first_day();
		self.focus = Some(index);
		if let Some(day) = day.filter(|day| !self.days(settings).contains(day)) {
			self.anchor = day;
		}
		true
	}

	/// The day view on this day, from a week column's heading.
	pub fn show_day(&mut self, day: NaiveDate) {
		self.span = Span::Day;
		self.anchor = day;
	}

	/// How far down the day's window the hours should start, in minutes, for
	/// the ringed proposal to be a little below the top. None for one without a
	/// time.
	pub fn top_minute(&self, settings: &CalendarSettings) -> Option<i32> {
		let when = self.proposals.get(self.focus?)?.when.as_ref()?;
		let minutes = minutes_from_midnight(when.start) - settings.day_end_minutes();
		(!when.all_day).then(|| (minutes.rem_euclid(24 * 60) - 60).max(0))
	}

	/// How many new items there are, in words.
	pub fn count_label(&self) -> String {
		match self.proposals.len() {
			0 => "Nothing to preview".to_owned(),
			1 => "1 new item".to_owned(),
			count => format!("{count} new items"),
		}
	}

	/// The day or the week in view, in words.
	pub fn range_label(&self, settings: &CalendarSettings) -> String {
		let days = self.days(settings);
		let (first, last) = (days[0], days[days.len() - 1]);
		if self.span == Span::Day {
			first.format("%A, %B %-d").to_string()
		} else if first.month() == last.month() {
			format!("{} – {}", first.format("%b %-d"), last.format("%-d, %Y"))
		} else {
			format!("{} – {}", first.format("%b %-d"), last.format("%b %-d, %Y"))
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn timed(title: &str, day: NaiveDate, hour: u32, hours: i64) -> Proposal {
		let start = calendar::at_clock(day, hour, 0);
		Proposal {
			kind: DraftKind::Event,
			title: title.into(),
			when: Some(When {
				start,
				end: start + Duration::hours(hours),
				all_day: false,
				repeat: None,
			}),
			color: Color::from_rgb(0.2, 0.4, 0.8),
		}
	}

	fn day(text: &str) -> NaiveDate {
		NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
	}

	#[test]
	fn a_weekly_rule_lands_on_its_weekdays_only() {
		let monday = day("2026-11-02");
		let mut rule = Rule::weekly(monday);
		rule.weekdays =
			crate::recurrence::weekday_flags(&[chrono::Weekday::Mon, chrono::Weekday::Thu]);
		assert!(repeats_on(&rule, monday, monday));
		assert!(!repeats_on(&rule, monday, day("2026-11-03")));
		assert!(repeats_on(&rule, monday, day("2026-11-05")));
		assert!(repeats_on(&rule, monday, day("2026-11-09")));
		assert!(
			!repeats_on(&rule, monday, day("2026-10-26")),
			"not before it starts"
		);
		rule.interval = "2".into();
		assert!(!repeats_on(&rule, monday, day("2026-11-09")));
		assert!(repeats_on(&rule, monday, day("2026-11-16")));
	}

	#[test]
	fn imported_week_start_keeps_biweekly_preview_dates_in_the_same_week() {
		let anchor = day("2026-11-08");
		let rule = Rule::from_recurrence(
			anchor,
			&crate::recurrence::Recurrence::from_lines(&[
				"RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO;WKST=SU".into(),
			]),
		);
		for date in ["2026-11-08", "2026-11-09", "2026-11-22", "2026-11-23"] {
			assert!(repeats_on(&rule, anchor, day(date)), "{date}");
		}
		for date in ["2026-11-15", "2026-11-16"] {
			assert!(!repeats_on(&rule, anchor, day(date)), "{date}");
		}
	}

	#[test]
	fn a_repeating_proposal_shows_on_each_matching_day() {
		let monday = day("2026-11-02");
		let mut habit = timed("Run", monday, 7, 1);
		habit.kind = DraftKind::Habit;
		let mut rule = Rule::weekly(monday);
		rule.repeat = RepeatMode::Daily;
		habit.when.as_mut().unwrap().repeat = Some(rule);
		for offset in 0..7 {
			let date = monday + Duration::days(offset);
			let hits = habit.occurrences_on(date, 0);
			assert_eq!(hits.len(), 1, "{date}");
			assert_eq!(hits[0].0.date_naive(), date);
		}
	}

	#[test]
	fn a_late_item_belongs_to_the_evening_before_a_late_day_end() {
		let late = timed("Gig", day("2026-11-03"), 1, 1);
		assert_eq!(late.occurrences_on(day("2026-11-03"), 0).len(), 1);
		// With the day ending at 3am, 1am belongs to the 2nd.
		assert!(late.occurrences_on(day("2026-11-03"), 180).is_empty());
		assert_eq!(late.occurrences_on(day("2026-11-02"), 180).len(), 1);
	}

	#[test]
	fn a_multi_day_all_day_proposal_covers_each_day_it_spans() {
		let start = calendar::at_clock(day("2026-11-02"), 0, 0);
		let trip = Proposal {
			when: Some(When {
				start,
				end: start + Duration::days(3),
				all_day: true,
				repeat: None,
			}),
			..timed("Trip", day("2026-11-02"), 0, 1)
		};
		assert!(!trip.occurrences_on(day("2026-11-02"), 0).is_empty());
		assert!(!trip.occurrences_on(day("2026-11-04"), 0).is_empty());
		assert!(trip.occurrences_on(day("2026-11-05"), 0).is_empty());
	}

	#[test]
	fn a_preview_says_what_is_new_and_when() {
		let format = time_format::TimeFormat::TwentyFourHour;
		let settings = CalendarSettings::default();
		let mut call = timed("", day("2026-11-10"), 9, 1);
		assert_eq!(call.shown_title(), "(New event)");
		assert!(
			call.detail(format)
				.starts_with("Event · Tue, Nov 10 · 09:00")
		);
		let mut preview = Preview::new(vec![call.clone()], true, &settings);
		assert_eq!(preview.count_label(), "1 new item");
		assert_eq!(preview.range_label(&settings), "Tuesday, November 10");
		assert_eq!(preview.top_minute(&settings), Some(8 * 60));
		preview.span = Span::Week;
		assert_eq!(preview.range_label(&settings), "Nov 10 – 17, 2026");
		preview.anchor = day("2026-11-28");
		assert_eq!(preview.range_label(&settings), "Nov 28 – Dec 5, 2026");
		// Picking it brings its day back into view, and a missing one does nothing.
		assert!(preview.pick(0, &settings) && !preview.pick(1, &settings));
		assert_eq!(
			(preview.anchor, preview.focus),
			(day("2026-11-10"), Some(0))
		);

		call.when.as_mut().unwrap().all_day = true;
		assert_eq!(
			Preview::new(vec![call.clone()], true, &settings).top_minute(&settings),
			None
		);
		call.when = None;
		call.kind = DraftKind::Task;
		assert_eq!(
			call.detail(format),
			"Task · No date yet, so it won't show on the calendar"
		);
	}
}

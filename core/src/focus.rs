//! The arithmetic behind a time block's focus page, shared by the desktop and
//! the phone so the two draw the same thing: the stretch of time the page
//! shows, which task is current and what its button does, the work and
//! distractions to draw beside the plan, what comes after the block, and how
//! far the block can be extended before it runs into that.

use chrono::{DateTime, Duration, Local, Timelike, Utc};

use crate::calendar::{self, Calendar, Event};
use crate::config::CalendarSettings;
use crate::pomodoro::{Phase, Pomodoro};
use crate::task_work::WorkLog;
use crate::timeblocking::{self as tb, TaskStatus};

/// The amounts, in minutes, a block can be extended by from its end.
pub const EXTENSIONS: [i64; 3] = [15, 30, 60];

/// The longest gap before the next event that is offered as a way to extend
/// the block up to it.
const UNTIL_NEXT_LIMIT: i64 = 3 * 60;

/// How far after a block the page looks for what comes next.
const FOLLOWING_HORIZON: i64 = 12;

/// What comes after `block`: the timed events still to come when it ends,
/// soonest first. Tasks are left out, as they belong in blocks, and so is
/// anything that covers the whole block, such as working hours.
pub fn following<'a>(
	block: &Event,
	events: impl IntoIterator<Item = &'a Event>,
	calendars: &[Calendar],
	settings: &CalendarSettings,
) -> Vec<&'a Event> {
	let horizon = block.end + Duration::hours(FOLLOWING_HORIZON);
	let mut after: Vec<&Event> = events
		.into_iter()
		.filter(|event| {
			event.id != block.id
				&& !event.all_day
				&& !event.is_task()
				&& event.end > block.end
				&& event.start < horizon
				&& !(event.start <= block.start && event.end >= block.end)
				&& calendar::event_enabled(calendars, event, settings)
		})
		.collect();
	after.sort_by(|a, b| (a.start, a.end, &a.id).cmp(&(b.start, b.end, &b.id)));
	after.dedup_by(|a, b| a.id == b.id && a.calendar_id == b.calendar_id);
	after
}

/// The latest `block` can end without running into what follows it, or
/// `None` when nothing does.
pub fn extend_limit(block: &Event, following: &[&Event]) -> Option<DateTime<Local>> {
	following
		.iter()
		.map(|event| event.start.max(block.end))
		.min()
}

/// One way to make a block longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extension {
	pub minutes: i64,
	/// Where the block would end.
	pub end: DateTime<Local>,
	/// Whether the block can end there without running into what follows.
	pub fits: bool,
	/// Whether this runs the block up to the start of what follows.
	pub until_next: bool,
}

/// The ways `block` can be extended: by each of [`EXTENSIONS`], and up to the
/// next event when that is a different, not too distant amount.
pub fn extensions(block: &Event, following: &[&Event]) -> Vec<Extension> {
	let limit = extend_limit(block, following);
	let mut options: Vec<Extension> = EXTENSIONS
		.iter()
		.map(|&minutes| {
			let end = block.end + Duration::minutes(minutes);
			Extension {
				minutes,
				end,
				fits: limit.is_none_or(|limit| end <= limit),
				until_next: false,
			}
		})
		.collect();
	if let Some(limit) = limit {
		let gap = (limit - block.end).num_minutes();
		if gap > 0 && gap <= UNTIL_NEXT_LIMIT && !EXTENSIONS.contains(&gap) {
			options.push(Extension {
				minutes: gap,
				end: limit,
				fits: true,
				until_next: true,
			});
			options.sort_by_key(|option| option.minutes);
		}
	}
	options
}

/// Whether `block` can be made longer at all.
pub fn can_extend(block: &Event, following: &[&Event]) -> bool {
	extensions(block, following)
		.iter()
		.any(|option| option.fits)
}

/// The task a block is on: the one being worked on, else the one the
/// Pomodoro goes back to after its break, else the first still to do.
/// `tasks` are the block's, in order.
pub fn current<'a>(tasks: &[&'a Event], log: &WorkLog, timer: &Pomodoro) -> Option<&'a Event> {
	let open: Vec<&Event> = tasks
		.iter()
		.copied()
		.filter(|task| tb::task_status(task) == TaskStatus::Active)
		.collect();
	let find = |key: &str| open.iter().copied().find(|task| tb::task_key(task) == key);
	log.active()
		.and_then(|session| find(&session.task_key))
		.or_else(|| find(&timer.target.as_ref()?.task_key))
		.or_else(|| open.first().copied())
}

/// What a task's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
	Start,
	/// On a break: choose this task to go back to when the break ends.
	Next,
	Stop,
}

impl Control {
	pub fn label(self) -> &'static str {
		match self {
			Self::Start => "Start",
			Self::Next => "Next",
			Self::Stop => "Stop",
		}
	}
}

/// What the button of the task with this work log key does. On a break, the
/// task the break interrupted is still the one under way: stopping it keeps
/// the break from going back to it.
pub fn control(key: &str, log: &WorkLog, timer: &Pomodoro) -> Control {
	let on_break = timer.running() && timer.phase == Phase::Break;
	let queued = on_break
		&& timer
			.target
			.as_ref()
			.is_some_and(|target| target.task_key == key);
	if log.running(key) || queued {
		Control::Stop
	} else if on_break {
		Control::Next
	} else {
		Control::Start
	}
}

/// How much of its estimate a task has used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
	/// Seconds worked on it.
	pub worked: u64,
	/// Its estimate in minutes, or 0 without one.
	pub planned: u32,
}

impl Progress {
	pub fn of(task: &Event, log: &WorkLog, now: DateTime<Utc>) -> Self {
		Self {
			worked: log.seconds(&tb::task_key(task), now),
			planned: tb::metadata(task).minutes,
		}
	}
	/// How much of the estimate has gone, from 0 to 1.
	pub fn fill(self) -> f32 {
		if self.planned == 0 {
			return 0.0;
		}
		(self.worked as f32 / (self.planned as f32 * 60.0)).clamp(0.0, 1.0)
	}
	/// Whether the task has taken longer than its estimate.
	pub fn over(self) -> bool {
		self.planned > 0 && self.worked > u64::from(self.planned) * 60
	}
	/// Worked against planned, as "12m of 30m", with any time over.
	pub fn label(self) -> String {
		let worked = minutes(self.worked / 60);
		if self.planned == 0 {
			return format!("{worked} worked");
		}
		let planned = minutes(u64::from(self.planned));
		if self.over() {
			let over = minutes((self.worked / 60).saturating_sub(u64::from(self.planned)));
			format!("{worked} of {planned} · {over} over")
		} else {
			format!("{worked} of {planned}")
		}
	}
}

/// A length of time as "45m", "1h" or "1h 30m".
pub fn minutes(minutes: u64) -> String {
	match (minutes / 60, minutes % 60) {
		(0, minutes) => format!("{minutes}m"),
		(hours, 0) => format!("{hours}h"),
		(hours, minutes) => format!("{hours}h {minutes}m"),
	}
}

/// The stretch of time the page shows: the block, anything planned past its
/// end, and a little after, where what follows the block shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
	pub start: DateTime<Local>,
	/// Where the block ends.
	pub end: DateTime<Local>,
	/// The bottom of the page.
	pub until: DateTime<Local>,
}

impl Span {
	/// `planned_until` is where the last planned task ends.
	pub fn new(block: &Event, planned_until: DateTime<Local>) -> Self {
		let content = block.end.max(planned_until);
		let length = (content - block.start).num_minutes().max(15);
		let tail = (length / 5).clamp(15, 45);
		Self {
			start: block.start,
			end: block.end,
			until: content + Duration::minutes(tail),
		}
	}
	pub fn seconds(&self) -> f32 {
		(self.until - self.start).num_seconds().max(60) as f32
	}
	/// Where `at` falls, from 0 at the block's start to 1 at the bottom of
	/// the page. Times outside the span fall outside that range.
	pub fn at(&self, at: DateTime<Local>) -> f32 {
		(at - self.start).num_seconds() as f32 / self.seconds()
	}
	pub fn at_utc(&self, at: DateTime<Utc>) -> f32 {
		self.at(at.with_timezone(&Local))
	}
	/// The lines across the page: every quarter hour, with the major ones
	/// on the half hour, or on the hour for a long span, and the block's
	/// start among them.
	pub fn marks(&self) -> Vec<Mark> {
		let step = if self.until - self.start > Duration::hours(3) {
			60
		} else {
			30
		};
		let mut marks = vec![Mark {
			at: self.start,
			major: true,
		}];
		let start = self
			.start
			.with_second(0)
			.and_then(|at| at.with_nanosecond(0));
		let Some(start) = start else {
			return marks;
		};
		let past = i64::from(start.minute() % 15);
		let mut at = if past == 0 && start == self.start {
			start + Duration::minutes(15)
		} else {
			start + Duration::minutes(15 - past)
		};
		while at <= self.until {
			marks.push(Mark {
				at,
				major: at.minute() % step == 0,
			});
			at += Duration::minutes(15);
		}
		marks
	}
}

/// A line across the page, named in the gutter when it is major.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
	pub at: DateTime<Local>,
	pub major: bool,
}

/// A stretch of work on the block, for the Actual lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worked {
	/// Its place in the work log, so it can be opened for editing.
	pub index: usize,
	pub title: String,
	pub start: DateTime<Utc>,
	pub end: DateTime<Utc>,
	pub running: bool,
}

impl Worked {
	pub fn minutes(&self) -> i64 {
		(self.end - self.start).num_minutes().max(1)
	}
}

/// The work recorded against `block` that falls within `span`.
pub fn worked(log: &WorkLog, block: &Event, span: &Span, now: DateTime<Utc>) -> Vec<Worked> {
	let key = tb::block_key(block);
	let (from, until) = (
		span.start.with_timezone(&Utc),
		span.until.with_timezone(&Utc),
	);
	log.sessions
		.iter()
		.enumerate()
		.filter(|(_, session)| session.block_key.as_deref() == Some(key.as_str()))
		.filter_map(|(index, session)| {
			let end = session.stopped_at.unwrap_or(now).max(session.started_at);
			(end > from && session.started_at < until).then(|| Worked {
				index,
				title: session.task_title.clone(),
				start: session.started_at,
				end,
				running: session.stopped_at.is_none(),
			})
		})
		.collect()
}

/// Time lost to a distraction during the block, ending when it was recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lost {
	/// Its place among the work log's distractions.
	pub index: usize,
	pub minutes: u32,
	pub start: DateTime<Utc>,
	pub end: DateTime<Utc>,
}

/// The distractions recorded against `block`.
pub fn lost(log: &WorkLog, block: &Event) -> Vec<Lost> {
	let key = tb::block_key(block);
	log.distractions
		.iter()
		.enumerate()
		.filter(|(_, distraction)| distraction.block_key == key)
		.map(|(index, distraction)| Lost {
			index,
			minutes: distraction.minutes,
			start: distraction.recorded_at - Duration::minutes(i64::from(distraction.minutes)),
			end: distraction.recorded_at,
		})
		.collect()
}

/// Where the block's plan ends: the end of its last planned task, or the
/// block's start when nothing is planned.
pub fn planned_until(block: &Event, lanes: &[tb::planner::Lane<'_>]) -> DateTime<Local> {
	let minutes = lanes
		.iter()
		.flat_map(|lane| &lane.items)
		.map(|item| item.end)
		.max()
		.unwrap_or(0);
	block.start + Duration::minutes(minutes)
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::TimeZone;

	fn at(hour: u32, minute: u32) -> DateTime<Local> {
		Local
			.with_ymd_and_hms(2026, 12, 7, hour, minute, 0)
			.unwrap()
	}

	fn event(id: &str, start: DateTime<Local>, end: DateTime<Local>) -> Event {
		let mut event = calendar::sample_snapshot().events.remove(0);
		event.details = Default::default();
		event.id = id.into();
		event.title = id.into();
		event.calendar_id = "primary".into();
		event.start = start;
		event.end = end;
		event.all_day = false;
		event.completed = false;
		event
	}

	#[test]
	fn what_follows_a_block_is_what_is_still_to_come_when_it_ends() {
		let block = event("block", at(16, 0), at(18, 0));
		let events = [
			event("gym", at(18, 30), at(19, 30)),
			event("overlapping", at(17, 45), at(18, 15)),
			event("earlier", at(14, 0), at(15, 0)),
			event("office", at(9, 0), at(19, 0)),
			event(
				"tomorrow",
				at(18, 0) + Duration::hours(20),
				at(19, 0) + Duration::hours(20),
			),
			block.clone(),
		];
		let settings = CalendarSettings::default();
		let after = following(&block, &events, &[], &settings);
		let ids: Vec<_> = after.iter().map(|event| event.id.as_str()).collect();
		assert_eq!(ids, ["overlapping", "gym"]);
		// Something already running past the end leaves no room to extend.
		assert_eq!(extend_limit(&block, &after), Some(at(18, 0)));
		assert!(!can_extend(&block, &after));
	}

	#[test]
	fn a_block_extends_up_to_whatever_comes_next() {
		let block = event("block", at(16, 0), at(18, 0));
		let gym = event("gym", at(18, 20), at(19, 30));
		let options = extensions(&block, &[&gym]);
		let summary: Vec<_> = options
			.iter()
			.map(|option| (option.minutes, option.fits, option.until_next))
			.collect();
		assert_eq!(
			summary,
			[
				(15, true, false),
				(20, true, true),
				(30, false, false),
				(60, false, false)
			]
		);
		assert_eq!(options[1].end, at(18, 20));
		// Nothing after: every amount fits and there is no "until next".
		let free = extensions(&block, &[]);
		assert!(free.iter().all(|option| option.fits && !option.until_next));
		assert_eq!(free.len(), EXTENSIONS.len());
	}

	#[test]
	fn the_page_shows_the_block_its_overrun_and_a_tail_after_it() {
		let block = event("block", at(16, 0), at(18, 0));
		let span = Span::new(&block, at(17, 0));
		assert_eq!(span.until, at(18, 24));
		let overrun = Span::new(&block, at(18, 30));
		assert_eq!(overrun.until, at(18, 30) + Duration::minutes(30));
		assert_eq!(span.at(at(16, 0)), 0.0);
		assert!((span.at(span.until) - 1.0).abs() < 1e-6);
		let marks = span.marks();
		assert_eq!(marks[0].at, at(16, 0));
		assert_eq!(marks[1].at, at(16, 15));
		assert!(!marks[1].major && marks[2].major);
		assert_eq!(marks.last().unwrap().at, at(18, 15));
		// A block starting off the quarter is still named where it starts.
		let odd = Span::new(&event("odd", at(16, 5), at(16, 50)), at(16, 5));
		let marks = odd.marks();
		assert_eq!((marks[0].at, marks[1].at), (at(16, 5), at(16, 15)));
	}

	#[test]
	fn progress_reads_as_worked_of_planned_with_any_time_over() {
		let progress = Progress {
			worked: 12 * 60 + 30,
			planned: 30,
		};
		assert_eq!(progress.label(), "12m of 30m");
		assert!((progress.fill() - 0.4166).abs() < 0.01);
		let over = Progress {
			worked: 95 * 60,
			planned: 60,
		};
		assert!(over.over());
		assert_eq!(over.label(), "1h 35m of 1h · 35m over");
		assert_eq!(over.fill(), 1.0);
		let none = Progress {
			worked: 0,
			planned: 0,
		};
		assert_eq!(none.label(), "0m worked");
	}

	#[test]
	fn work_and_distractions_on_the_block_are_placed_on_the_page() {
		let block = event("block", at(16, 0), at(18, 0));
		let key = tb::block_key(&block);
		let now = at(17, 0).with_timezone(&Utc);
		let mut log = WorkLog::default();
		log.start(
			"a".into(),
			"Write".into(),
			Some(key.clone()),
			at(16, 10).with_timezone(&Utc),
		);
		log.stop("a", at(16, 40).with_timezone(&Utc));
		log.start(
			"b".into(),
			"Other block".into(),
			Some("elsewhere".into()),
			at(16, 45).with_timezone(&Utc),
		);
		log.stop("b", at(16, 50).with_timezone(&Utc));
		log.start(
			"c".into(),
			"Edit".into(),
			Some(key.clone()),
			at(16, 50).with_timezone(&Utc),
		);
		log.distractions.push(crate::task_work::Distraction::new(
			key,
			5,
			at(16, 30).with_timezone(&Utc),
		));
		let span = Span::new(&block, at(17, 0));
		let work = worked(&log, &block, &span, now);
		assert_eq!(work.len(), 2);
		assert_eq!(work[0].minutes(), 30);
		assert!(!work[0].running && work[1].running);
		assert_eq!(work[1].end, now);
		let lost = lost(&log, &block);
		assert_eq!(lost.len(), 1);
		assert_eq!(lost[0].start, at(16, 25).with_timezone(&Utc));
	}

	#[test]
	fn the_current_task_is_the_one_under_way_else_the_first_still_to_do() {
		let block = event("block", at(16, 0), at(18, 0));
		let mut tasks: Vec<Event> = ["first", "second"]
			.into_iter()
			.enumerate()
			.map(|(index, id)| {
				let mut task = event(id, block.start, block.end);
				task.calendar_id = "tasks:list".into();
				task.details.task_data = Some(crate::task_db::TaskData {
					id: index as i64 + 1,
					metadata: Default::default(),
				});
				task
			})
			.collect();
		tasks[0].completed = true;
		let refs: Vec<&Event> = tasks.iter().collect();
		let mut log = WorkLog::default();
		let mut timer = Pomodoro::default();
		assert_eq!(current(&refs, &log, &timer).unwrap().id, "second");
		let key = tb::task_key(&tasks[1]);
		assert_eq!(control(&key, &log, &timer), Control::Start);
		log.start(key.clone(), "second".into(), None, Utc::now());
		assert_eq!(control(&key, &log, &timer), Control::Stop);
		log.stop_all(Utc::now());
		timer.phase = Phase::Break;
		timer.running_since = Some(Utc::now());
		assert_eq!(control(&key, &log, &timer), Control::Next);
	}
}

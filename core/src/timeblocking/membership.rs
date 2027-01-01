//! Which time block a task is in.
//!
//! This is the one place that answers it. Everything else (the day views on
//! both apps, the dock, search, layout, and the reconciler that keeps Google
//! in step) asks here rather than comparing stored keys itself.
//!
//! A task in a block is one of two kinds:
//!
//! - **One-off**: its metadata names one block occurrence by key,
//!   `calendar/event`. For an occurrence of a recurring block that event ID
//!   is Google's instance ID, `series_YYYYMMDDTHHMMSSZ`, which Google changes
//!   when the series' time is edited or the series is split. So a key that no
//!   longer matches exactly still matches the occurrence of the same series
//!   (or a series continuing it) on the same planning day.
//! - **Repeating with the block**: the task is its own Google series with the
//!   block's repeat rule, and its metadata names the block's series in
//!   `block_series`. Each of its occurrences belongs to the block occurrence
//!   on the same planning day. The `block` key Google copies onto every
//!   occurrence is ignored.
//!
//! Days are compared by when each occurrence was first scheduled (Google's
//! `originalStartTime`). Repeating tasks anchor that original start to the
//! block and get their actual times from layout, so crossing midnight or
//! moving a block occurrence to another day keeps its tasks attached.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};

use super::{block_key, metadata, metadata_ref};
use crate::calendar::{self, Event};

/// Google's ID for one occurrence: the series ID, `_`, then the original
/// start as `YYYYMMDD` (all-day) or `YYYYMMDDTHHMMSSZ` (UTC).
pub fn parse_instance_id(id: &str) -> Option<(&str, DateTime<Local>)> {
	let (series, stamp) = id.rsplit_once('_')?;
	if series.is_empty() {
		return None;
	}
	let start = if stamp.len() == 8 && stamp.bytes().all(|b| b.is_ascii_digit()) {
		let date = NaiveDate::parse_from_str(stamp, "%Y%m%d").ok()?;
		calendar::at_clock(date, 0, 0)
	} else if stamp.len() == 16 && stamp.ends_with('Z') {
		let naive = NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ").ok()?;
		Utc.from_utc_datetime(&naive).with_timezone(&Local)
	} else {
		return None;
	};
	Some((series, start))
}

/// When this occurrence was first scheduled: Google's `originalStartTime`,
/// else what its instance ID says, else its start.
pub fn original_start(event: &Event) -> DateTime<Local> {
	event
		.details
		.original_start
		.or_else(|| {
			event
				.details
				.recurring_event_id
				.as_ref()
				.and_then(|_| parse_instance_id(&event.id))
				.map(|(_, start)| start)
		})
		.unwrap_or(event.start)
}

/// The planning day an instant falls on: before `day_start_hour` it still
/// counts as the day before.
pub fn planning_day(when: DateTime<Local>, day_start_hour: u32) -> NaiveDate {
	calendar::day_at(when, day_start_hour)
}

/// An original start for a task's repeat rule that stays on its block's
/// calendar and planning day. If layout crosses either boundary, anchor the
/// rule to the block and move each occurrence to its actual work time.
pub fn repeat_start(
	block_start: DateTime<Local>,
	task_start: DateTime<Local>,
	day_start_hour: u32,
) -> DateTime<Local> {
	if task_start.date_naive() == block_start.date_naive()
		&& planning_day(task_start, day_start_hour) == planning_day(block_start, day_start_hour)
	{
		task_start
	} else {
		block_start
	}
}

/// A series that Google Calendar split off ("this and following" edited on
/// Google's site) is named `base_RYYYYMMDD…`. Returns `base`.
fn google_split_base(series: &str) -> Option<&str> {
	let (base, stamp) = series.rsplit_once("_R")?;
	let digits = stamp.trim_end_matches('Z');
	let valid = match digits.len() {
		8 => digits.bytes().all(|b| b.is_ascii_digit()),
		15 => {
			digits.as_bytes()[8] == b'T'
				&& digits
					.bytes()
					.enumerate()
					.all(|(i, b)| i == 8 || b.is_ascii_digit())
		}
		_ => false,
	};
	(valid && !base.is_empty()).then_some(base)
}

/// The series `series` (on `calendar`) is, and every series it continues,
/// as `calendar/series`: a split recorded by this app in `split_from`, and
/// one Google made, whose ID says which series it came from.
pub fn series_lineage(calendar: &str, series: &str, split_from: &[String]) -> Vec<String> {
	let mut names: Vec<String> = split_from.to_vec();
	let mut current = series;
	loop {
		let name = format!("{calendar}/{current}");
		if !names.contains(&name) {
			names.push(name);
		}
		match google_split_base(current) {
			Some(base) => current = base,
			None => break,
		}
	}
	names
}

/// For an occurrence of a recurring block: its series and every series it
/// continues. Empty for a block that does not repeat.
pub fn lineage(block: &Event) -> Vec<String> {
	block
		.details
		.recurring_event_id
		.as_deref()
		.map(|series| series_lineage(&block.calendar_id, series, &block.details.split_from))
		.unwrap_or_default()
}

/// An occurrence of a task that repeats with a block series.
pub fn is_follower(task: &Event) -> bool {
	task.is_task()
		&& task.details.recurring_event_id.is_some()
		&& metadata(task).block_series.is_some()
}

/// Repeats with a block, or is about to once Google has the block's rule.
pub fn repeats_with_block(task: &Event) -> bool {
	task.is_task() && metadata(task).block_series.is_some()
}

/// Whether `task`, a one-off in `block`, can be made to repeat with it: the
/// block repeats, and the task is an open calendar task with no repeat of
/// its own that is not repeating with a block already.
pub fn can_repeat_with(task: &Event, block: &Event, day_start_hour: u32) -> bool {
	block.details.recurring_event_id.is_some()
		&& task.is_calendar_task()
		&& !task.completed
		&& !task.is_recurring()
		&& !repeats_with_block(task)
		&& in_block(task, block, day_start_hour)
}

/// The task belongs in some block, whether or not that block is loaded.
pub fn is_assigned(task: &Event) -> bool {
	task.is_task() && (metadata(task).block.is_some() || is_follower(task))
}

/// Whether a task names a time block to be in, read without copying its
/// metadata, for checks that run over every task. The block need not be
/// loaded; [`block_of`] says which one it is.
pub fn names_block(event: &Event) -> bool {
	event.is_task()
		&& metadata_ref(event)
			.is_some_and(|metadata| metadata.block.is_some() || metadata.block_series.is_some())
}

/// Whether the stored key names `block` exactly.
fn exact(task: &Event, block: &Event) -> bool {
	!is_follower(task) && metadata(task).block.as_deref() == Some(block_key(block).as_str())
}

/// Whether `task` belongs in `block`.
pub fn in_block(task: &Event, block: &Event, day_start_hour: u32) -> bool {
	if !task.is_task() || block.is_task() {
		return false;
	}
	let meta = metadata(task);
	if is_follower(task) {
		let series = meta.block_series.as_deref().unwrap_or_default();
		return lineage(block).iter().any(|name| name == series)
			&& planning_day(original_start(task), day_start_hour)
				== planning_day(original_start(block), day_start_hour);
	}
	let Some(key) = meta.block else {
		return false;
	};
	if key == block_key(block) {
		return true;
	}
	// The occurrence's ID has changed since the task was put in it: its
	// series was retimed or split, or the block has started repeating since.
	// Match the same series on the same day.
	let Some((calendar_id, series, day)) = placement(task, &key, day_start_hour) else {
		return false;
	};
	block.calendar_id == calendar_id
		&& lineage(block).contains(&format!("{calendar_id}/{series}"))
		&& day == planning_day(original_start(block), day_start_hour)
}

/// Where a one-off's stored key `key` puts it: the block's calendar, the
/// series (or single event) it names, and the planning day.
///
/// A key naming one occurrence of a series has the day in its ID. A key
/// naming a single event is also the series that event becomes when it is
/// made to repeat, which keeps the event's ID and start; the task stays in
/// that first occurrence, on the task's own day.
fn placement<'a>(
	task: &Event,
	key: &'a str,
	day_start_hour: u32,
) -> Option<(&'a str, &'a str, NaiveDate)> {
	let (calendar_id, id) = key.rsplit_once('/')?;
	Some(match parse_instance_id(id) {
		Some((series, start)) => (calendar_id, series, planning_day(start, day_start_hour)),
		None => (calendar_id, id, task_day(task, day_start_hour)),
	})
}

/// The planning day a one-off task is on. An all-day task (one put in a
/// block from a day's list keeps its date) is on its date.
pub fn task_day(task: &Event, day_start_hour: u32) -> NaiveDate {
	if task.all_day {
		task.start.date_naive()
	} else {
		planning_day(original_start(task), day_start_hour)
	}
}

/// Whether `task`, a one-off, is in an occurrence that deleting `block` with
/// `scope` removes: `block` itself, and for a recurring block, every
/// occurrence of its series ("all") or those from its day on ("current and
/// future").
///
/// A task placed in a series this one continues counts only from `block`'s
/// day on, since that series' earlier occurrences are not deleted with it.
pub fn deleted_with(
	task: &Event,
	block: &Event,
	scope: calendar::SaveScope,
	day_start_hour: u32,
) -> bool {
	if in_block(task, block, day_start_hour) {
		return true;
	}
	if scope == calendar::SaveScope::Current || !task.is_task() || is_follower(task) {
		return false;
	}
	let Some(series) = block.details.recurring_event_id.as_deref() else {
		return false;
	};
	let Some(key) = metadata(task).block else {
		return false;
	};
	let Some((calendar_id, placed_series, day)) = placement(task, &key, day_start_hour) else {
		return false;
	};
	if calendar_id != block.calendar_id {
		return false;
	}
	if scope == calendar::SaveScope::All && placed_series == series {
		return true;
	}
	lineage(block).contains(&format!("{calendar_id}/{placed_series}"))
		&& day >= planning_day(original_start(block), day_start_hour)
}

/// Whether `a` and `b` are the same item, even under different IDs.
///
/// Google names an occurrence after its series and original start, so
/// retiming a series renames every occurrence, and splitting one ("this and
/// following") moves the rest to a new series. The occurrence is still the
/// same item: the one of the same series, or of one continuing it, on the
/// same planning day. Anything that merges what Google sent with what was
/// edited here must match items this way, or one item shows twice (under
/// both IDs) or not at all (its old ID removed and its new one unknown).
pub fn same_item(a: &Event, b: &Event, day_start_hour: u32) -> bool {
	if a.calendar_id != b.calendar_id || a.is_task() != b.is_task() {
		return false;
	}
	if a.id == b.id {
		return true;
	}
	if a.details.recurring_event_id.is_none() || b.details.recurring_event_id.is_none() {
		return false;
	}
	let theirs = lineage(b);
	lineage(a).iter().any(|series| theirs.contains(series))
		&& planning_day(original_start(a), day_start_hour)
			== planning_day(original_start(b), day_start_hour)
}

/// The block `task` is in, among `events`. An exact key match wins over a
/// block that only matches by series and day.
pub fn block_of<'a>(
	task: &Event,
	events: impl IntoIterator<Item = &'a Event>,
	day_start_hour: u32,
) -> Option<&'a Event> {
	let mut found = None;
	for block in events {
		if exact(task, block) {
			return Some(block);
		}
		if found.is_none() && in_block(task, block, day_start_hour) {
			found = Some(block);
		}
	}
	found
}

/// A range view resolves the same tasks against many block occurrences. Index
/// both exact IDs and series/planning-day fallbacks once, retaining input order
/// so an exact match and the first fallback win just as in `block_of`.
pub struct BlockIndex<'a> {
	blocks: Vec<&'a Event>,
	exact: std::collections::HashMap<String, Vec<usize>>,
	series: std::collections::HashMap<(String, NaiveDate), Vec<usize>>,
	hour: u32,
}

impl<'a> BlockIndex<'a> {
	pub fn new(events: impl IntoIterator<Item = &'a Event>, hour: u32) -> Self {
		let mut index = Self {
			blocks: events
				.into_iter()
				.filter(|event| !event.is_task())
				.collect(),
			exact: Default::default(),
			series: Default::default(),
			hour,
		};
		for (position, block) in index.blocks.iter().enumerate() {
			index
				.exact
				.entry(block_key(block))
				.or_default()
				.push(position);
			let day = planning_day(original_start(block), hour);
			for name in lineage(block) {
				index.series.entry((name, day)).or_default().push(position);
			}
		}
		index
	}

	fn candidates(&self, task: &Event) -> (&[usize], &[usize]) {
		if !task.is_task() {
			return (&[], &[]);
		}
		let meta = metadata(task);
		if task.details.recurring_event_id.is_some()
			&& let Some(series) = meta.block_series
		{
			let day = planning_day(original_start(task), self.hour);
			return (
				&[],
				self.series
					.get(&(series, day))
					.map(Vec::as_slice)
					.unwrap_or(&[]),
			);
		}
		let Some(key) = meta.block else {
			return (&[], &[]);
		};
		let exact = self.exact.get(&key).map(Vec::as_slice).unwrap_or(&[]);
		let fallback = placement(task, &key, self.hour)
			.and_then(|(calendar, series, day)| {
				self.series.get(&(format!("{calendar}/{series}"), day))
			})
			.map(Vec::as_slice)
			.unwrap_or(&[]);
		(exact, fallback)
	}

	pub fn block_of(&self, task: &Event) -> Option<&'a Event> {
		let (exact, fallback) = self.candidates(task);
		exact
			.first()
			.or_else(|| fallback.first())
			.map(|&i| self.blocks[i])
	}
}

/// The order tasks sit in a block: those repeating with it first, so a
/// one-off added on one day never pushes them later, then each by its
/// order. Ties go by series, so every day of a block lays its repeating
/// tasks out alike.
pub fn sort_key(task: &Event) -> (bool, i64, String) {
	let id = if is_follower(task) {
		task.details.recurring_event_id.clone().unwrap_or_default()
	} else {
		task.id.clone()
	};
	(!repeats_with_block(task), metadata(task).order, id)
}

/// The tasks in `block`, in the order they are laid out.
pub fn tasks_in<'a>(
	block: &Event,
	events: impl IntoIterator<Item = &'a Event>,
	day_start_hour: u32,
) -> Vec<&'a Event> {
	let mut tasks: Vec<&Event> = events
		.into_iter()
		.filter(|task| in_block(task, block, day_start_hour))
		.collect();
	tasks.sort_by_key(|task| sort_key(task));
	tasks
}

/// How long a task takes in a block: its estimate, or without one the length
/// it was scheduled for, so choosing another default duration in Settings
/// does not move what is already planned. Half an hour if it has neither.
pub fn task_minutes(task: &Event) -> i64 {
	match metadata(task).minutes {
		0 if !task.all_day => match (task.end - task.start).num_minutes() {
			minutes @ 1..=1440 => minutes,
			_ => 30,
		},
		0 => 30,
		minutes => i64::from(minutes),
	}
}

/// Where each of `tasks` (already in block order) goes: end to end from the
/// block's start.
pub fn layout(block: &Event, tasks: &[&Event]) -> Vec<(DateTime<Local>, DateTime<Local>)> {
	let mut ends = [block.start; super::planner::MAX_STREAMS as usize];
	tasks
		.iter()
		.map(|task| {
			let meta = metadata(task);
			let next = &mut ends[super::planner::block_stream(block, meta.block_stream) as usize];
			let start = *next + chrono::Duration::minutes(i64::from(meta.block_gap));
			let end = start + chrono::Duration::minutes(task_minutes(task));
			let slot = (start, end);
			*next = end;
			slot
		})
		.collect()
}

/// Keys of the events in `events` that some task is in, so an event on
/// another calendar that holds tasks still shows as a block.
pub fn holding_blocks(events: &[Event], day_start_hour: u32) -> std::collections::HashSet<String> {
	let index = BlockIndex::new(events, day_start_hour);
	events
		.iter()
		.flat_map(|task| {
			let (exact, fallback) = index.candidates(task);
			exact
				.iter()
				.chain(fallback)
				.map(|&i| block_key(index.blocks[i]))
		})
		.collect()
}

/// The block a task's own metadata names, for writing it back unchanged when
/// a move is undone. It does not say which block the task is in: that is
/// [`in_block`]'s to decide.
pub fn named_block(task: &Event) -> Option<String> {
	metadata(task).block
}

#[cfg(test)]
mod tests;

//! The shared clock and placement rules for the time-block planners.
use chrono::{DateTime, Duration, Local};
use serde::{Deserialize, Serialize};

use super::{block_key, layout, membership, metadata, tasks_in};
use crate::{
	calendar::{self, Event},
	config::CalendarSettings,
};

pub const MAX_STREAMS: u8 = 4;
pub const PROPERTY: &str = "ttBlockStreams";

pub(super) fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
	*value == T::default()
}

pub fn stream(id: u8) -> u8 {
	if id < MAX_STREAMS { id } else { 0 }
}

pub(super) fn block_stream(block: &Event, id: u8) -> u8 {
	let id = stream(id);
	let streams = &block.details.options.block_streams;
	if streams.iter().any(|stream| stream.id == id) {
		id
	} else {
		streams
			.iter()
			.map(|stream| stream.id)
			.filter(|&id| id < MAX_STREAMS)
			.min()
			.unwrap_or(id)
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stream {
	pub id: u8,
	pub name: String,
}

impl Stream {
	fn numbered(id: u8) -> Self {
		Self {
			id,
			name: format!("Stream {}", id + 1),
		}
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Placement {
	pub block: Option<String>,
	pub stream: u8,
	pub gap: u32,
	pub order: i64,
	pub minutes: u32,
	pub start: DateTime<Local>,
}

#[derive(Debug, Clone)]
pub enum Edit {
	AddStream,
	RemoveStream(u8),
	NameStream(u8, String),
	/// Move the item at the indicated clock offset, optionally across streams.
	Move {
		id: String,
		stream: u8,
		offset: i64,
	},
	Resize {
		id: String,
		start_edge: bool,
		offset: i64,
	},
	/// Change one item's clock fields without displacing the preceding item.
	Timing {
		id: String,
		start: DateTime<Local>,
		minutes: i64,
	},
	Step {
		id: String,
		earlier: bool,
	},
	/// Assign a one-off from the task picker, lasting `minutes`.
	Insert {
		task: Box<Event>,
		stream: u8,
		offset: i64,
		minutes: u32,
	},
}

#[derive(Debug, Clone)]
pub struct Entry<'a> {
	pub task: &'a Event,
	pub start: i64,
	pub end: i64,
}

#[derive(Debug, Clone)]
pub struct Lane<'a> {
	pub id: u8,
	pub name: String,
	pub items: Vec<Entry<'a>>,
}

pub fn lanes<'a>(block: &Event, tasks: &[&'a Event]) -> Vec<Lane<'a>> {
	let mut ids = block
		.details
		.options
		.block_streams
		.iter()
		.map(|stream| stream.id)
		.filter(|id| *id < MAX_STREAMS)
		.collect::<Vec<_>>();
	if ids.is_empty() {
		ids.push(0);
		// Legacy or other occurrences can already have tasks in parallel.
		ids.extend(tasks.iter().map(|task| stream(metadata(task).block_stream)));
	}
	ids.sort_unstable();
	ids.dedup();
	let mut lanes: Vec<_> = ids
		.into_iter()
		.map(|id| Lane {
			id,
			name: block
				.details
				.options
				.block_streams
				.iter()
				.find(|stream| stream.id == id)
				.map_or_else(|| Stream::numbered(id).name, |stream| stream.name.clone()),
			items: Vec::new(),
		})
		.collect();
	for (task, (start, end)) in tasks.iter().zip(layout(block, tasks)) {
		let id = block_stream(block, metadata(task).block_stream);
		lanes
			.iter_mut()
			.find(|lane| lane.id == id)
			.unwrap()
			.items
			.push(Entry {
				task,
				start: (start - block.start).num_minutes(),
				end: (end - block.start).num_minutes(),
			});
	}
	lanes
}

/// Where free time starts: the current minute while the block is running, so
/// time that has already passed is not offered for planning. Past and future
/// blocks offer their whole length.
pub fn earliest(duration: i64, now: i64) -> i64 {
	if (0..duration).contains(&now) { now } else { 0 }
}

/// Where to insert into a free slot that was picked earlier. The clock may have
/// moved on while a task was chosen, so a slot already under way starts at the
/// current minute. An exact point, such as a drop, is kept as it is.
pub fn slot_start(block: &Event, (start, end): (i64, i64), now: DateTime<Local>) -> i64 {
	if start == end {
		return start;
	}
	let duration = (block.end - block.start).num_minutes().max(1);
	start.max(earliest(duration, (now - block.start).num_minutes()))
}

/// Free stretches of a lane, in minutes from the block start, from `now` on.
pub fn gaps(lane: &Lane<'_>, duration: i64, now: i64) -> Vec<(i64, i64)> {
	let mut gaps = Vec::new();
	let mut end = earliest(duration, now);
	for task in &lane.items {
		let until = task.start.min(duration);
		if until > end {
			gaps.push((end, until));
		}
		end = end.max(task.end);
	}
	if duration > end {
		gaps.push((end, duration));
	}
	gaps
}

/// An exhausted stream can still accept items after its last task.
pub fn insertion_slots(lane: &Lane<'_>, duration: i64, now: i64) -> Vec<(i64, i64)> {
	let mut slots = gaps(lane, duration, now);
	if let Some(end) = lane
		.items
		.last()
		.map(|item| item.end)
		.filter(|&end| end >= duration)
	{
		slots.push((end, end + 10));
	}
	slots
}

/// The shared regular scale keeps short cards clickable and compresses long stretches.
#[derive(Clone, Debug)]
pub struct Rail {
	points: Vec<(i64, f32)>,
	pub extent: i64,
}

fn regular(minute: i64) -> f32 {
	let minute = minute as f32;
	0.96 * minute + 101.0 * (minute / 42.0).ln_1p()
}

impl Rail {
	pub fn new(duration: i64, lanes: &[Lane<'_>], now: i64) -> Self {
		let slots = lanes
			.iter()
			.flat_map(|lane| {
				insertion_slots(lane, duration, now)
					.into_iter()
					.chain(lane.items.iter().map(|item| (item.start, item.end)))
			})
			.collect::<Vec<_>>();
		let mut boundaries = vec![0, duration];
		boundaries.extend(slots.iter().flat_map(|&(start, end)| [start, end]));
		boundaries.sort_unstable();
		boundaries.dedup();
		let mut points = vec![(0, 0.0)];
		for &minute in boundaries.iter().skip(1) {
			let (last, y) = points[points.len() - 1];
			let mut y = y + regular(minute) - regular(last);
			for &(start, end) in &slots {
				if end == minute
					&& let Ok(index) = points.binary_search_by_key(&start, |&(minute, _)| minute)
				{
					y = y.max(points[index].1 + 27.0);
				}
			}
			points.push((minute, y));
		}
		Self {
			extent: *boundaries.last().unwrap(),
			points,
		}
	}

	pub fn y(&self, minute: i64) -> f32 {
		match self.points.binary_search_by_key(&minute, |&(t, _)| t) {
			Ok(index) => self.points[index].1,
			Err(0) => 0.0,
			Err(index) if index == self.points.len() => {
				let (last, y) = self.points[index - 1];
				y + regular(minute) - regular(last)
			}
			Err(index) => {
				let (before, top) = self.points[index - 1];
				let (after, bottom) = self.points[index];
				top + (bottom - top) * (regular(minute) - regular(before))
					/ (regular(after) - regular(before))
			}
		}
	}

	pub fn minute_at(&self, y: f32) -> i64 {
		let (mut first, mut last) = (0, self.extent.max((y / 0.96).ceil() as i64) / 5 + 1);
		while first < last {
			let mid = first + (last - first) / 2;
			if (self.y(mid * 5) + self.y(mid * 5 + 5)) / 2.0 < y {
				first = mid + 1;
			} else {
				last = mid;
			}
		}
		first * 5
	}

	pub fn ticks(&self, duration: i64) -> Vec<i64> {
		let step = (self.extent / 360).max(1) * 30;
		let mut result = vec![0, duration];
		result.extend(
			(step..self.extent)
				.step_by(step as usize)
				.filter(|t| (t - duration).abs() >= 15),
		);
		result.sort_unstable();
		result.dedup();
		result
	}
}

#[derive(Clone)]
struct Row {
	task: Event,
	offset: i64,
	minutes: u32,
	gap: u32,
	follower: bool,
}

impl From<&Entry<'_>> for Row {
	fn from(entry: &Entry<'_>) -> Self {
		Self {
			task: entry.task.clone(),
			offset: entry.start,
			minutes: (entry.end - entry.start) as u32,
			gap: metadata(entry.task).block_gap,
			follower: membership::repeats_with_block(entry.task),
		}
	}
}

fn insert(rows: &mut Vec<Row>, row: Row) {
	let index = rows
		.iter()
		.position(|other| (!other.follower, other.offset) >= (!row.follower, row.offset))
		.unwrap_or(rows.len());
	rows.insert(index, row);
}

fn locate(rows: &[(u8, Vec<Row>)], id: &str) -> Result<(usize, usize), String> {
	rows.iter()
		.enumerate()
		.find_map(|(lane, (_, rows))| {
			rows.iter()
				.position(|row| row.task.id == id)
				.map(|index| (lane, index))
		})
		.ok_or_else(|| "The item is no longer in this block".into())
}

type Changes = (Option<Vec<Stream>>, Vec<(Event, Placement)>);

/// The streams after an edit, before anything is saved.
struct Rearranged {
	streams: Option<Vec<Stream>>,
	rows: Vec<(u8, Vec<Row>)>,
	/// Streams whose items are saved again.
	affected: Vec<u8>,
	/// Streams whose gaps are worked out again from each item's offset.
	repack: Vec<u8>,
}

impl Rearranged {
	/// Each saved item with its gap and its start in minutes from the block
	/// start, stream by stream in order.
	fn laid_out(self) -> impl Iterator<Item = (u8, usize, Row, u32, i64)> {
		let Self {
			rows,
			affected,
			repack,
			..
		} = self;
		rows.into_iter()
			.filter(move |(id, _)| affected.contains(id))
			.flat_map(move |(stream, entries)| {
				let repack = repack.contains(&stream);
				let mut next = 0i64;
				entries.into_iter().enumerate().map(move |(index, row)| {
					let gap = if repack {
						(row.offset - next).clamp(0, i64::from(u32::MAX)) as u32
					} else {
						row.gap
					};
					let start = next + i64::from(gap);
					next = start + i64::from(row.minutes);
					(stream, index, row, gap, start)
				})
			})
	}
}

/// Where the items in the streams an edit touches would sit once it is saved,
/// as `(id, start, end)` in minutes from the block start. A drag shows this
/// while the pointer is still down, so it lands where it was shown.
pub fn preview(
	block: &Event,
	tasks: &[&Event],
	edit: Edit,
) -> Result<Vec<(String, i64, i64)>, String> {
	Ok(rearrange(block, tasks, edit)?
		.laid_out()
		.map(|(_, _, row, _, start)| (row.task.id, start, start + i64::from(row.minutes)))
		.collect())
}

fn changes(block: &Event, tasks: &[&Event], edit: Edit) -> Result<Changes, String> {
	let rearranged = rearrange(block, tasks, edit)?;
	let streams = rearranged.streams.clone();
	let mut placements = Vec::new();
	for (stream, index, row, gap, offset) in rearranged.laid_out() {
		let start = block
			.start
			.checked_add_signed(Duration::minutes(offset))
			.ok_or("This time is outside the calendar")?;
		let end = start
			.checked_add_signed(Duration::minutes(i64::from(row.minutes)))
			.ok_or("This time is outside the calendar")?;
		let order = (index as i64) << 32;
		let old = metadata(&row.task);
		let assigned = !tasks.iter().any(|task| task.id == row.task.id);
		if assigned
			|| stream != old.block_stream
			|| gap != old.block_gap
			|| order != old.order
			|| row.minutes != membership::task_minutes(&row.task) as u32
			|| (!row.task.completed && (start != row.task.start || end != row.task.end))
		{
			// The picker can create a task and immediately assign it.
			// The calendar worker resolves its ID after creation.
			if row.task.details.sending && !assigned {
				return Err("Wait for the current calendar change to finish".into());
			}
			placements.push((
				row.task,
				Placement {
					block: assigned.then(|| block_key(block)),
					stream,
					gap,
					order,
					minutes: row.minutes,
					start,
				},
			));
		}
	}
	placements.sort_by_key(|(_, placement)| placement.block.is_none());
	Ok((streams, placements))
}

fn rearrange(block: &Event, tasks: &[&Event], edit: Edit) -> Result<Rearranged, String> {
	let lanes = lanes(block, tasks);
	let mut names: Vec<_> = lanes
		.iter()
		.map(|lane| Stream {
			id: lane.id,
			name: lane.name.clone(),
		})
		.collect();
	let mut rows: Vec<_> = lanes
		.into_iter()
		.map(|lane| (lane.id, lane.items.iter().map(Row::from).collect()))
		.collect();
	let mut streams = None;
	let mut repack = Vec::new();
	let mut affected = Vec::new();
	let edit = if let Edit::Resize {
		id,
		start_edge,
		offset,
	} = edit
	{
		let (lane, index) = locate(&rows, &id)?;
		let entries = &rows[lane].1;
		let row = &entries[index];
		let original_end = row.offset + i64::from(row.minutes);
		let previous_end = index
			.checked_sub(1)
			.map_or(0, |i| entries[i].offset + i64::from(entries[i].minutes));
		let start = if start_edge {
			offset.clamp(previous_end, original_end - 1)
		} else {
			row.offset
		};
		let end = if start_edge {
			original_end
		} else {
			offset.max(start + 1)
		};
		let start_at = block
			.start
			.checked_add_signed(Duration::minutes(start))
			.ok_or("This time is outside the calendar")?;
		Edit::Timing {
			id,
			start: start_at,
			minutes: end - start,
		}
	} else {
		edit
	};
	match edit {
		Edit::Resize { .. } => unreachable!("normalized before saving"),
		Edit::AddStream => {
			let id = (0..MAX_STREAMS)
				.find(|id| rows.iter().all(|(stream, _)| stream != id))
				.ok_or("A block can have up to four work streams")?;
			rows.push((id, Vec::new()));
			rows.sort_by_key(|row| row.0);
			names.push(Stream::numbered(id));
			names.sort_by_key(|stream| stream.id);
			streams = Some(names);
		}
		Edit::RemoveStream(id) => {
			if rows.len() <= 1 {
				return Err("Keep at least one work stream".into());
			}
			let lane = rows
				.iter()
				.position(|row| row.0 == id)
				.ok_or("Work stream unavailable")?;
			let (_, mut removed) = rows.remove(lane);
			rows[0].1.append(&mut removed);
			rows[0].1.sort_by_key(|row| !row.follower);
			affected.push(rows[0].0);
			names.retain(|stream| stream.id != id);
			streams = Some(names);
		}
		Edit::NameStream(id, name) => {
			let name = name.trim();
			if name.is_empty() || name.chars().count() > 45 {
				return Err("Enter a work stream name of up to 45 characters".into());
			}
			let stream = names
				.iter_mut()
				.find(|stream| stream.id == id)
				.ok_or("Work stream unavailable")?;
			stream.name = name.to_owned();
			streams = Some(names);
		}
		Edit::Timing { id, start, minutes } => {
			let (lane, index) = locate(&rows, &id)?;
			let (stream, entries) = &mut rows[lane];
			let minutes = u32::try_from(minutes)
				.ok()
				.filter(|minutes| *minutes > 0)
				.ok_or("End must be after start")?;
			let previous_end = entries
				.get(index.wrapping_sub(1))
				.map(|row| row.offset + i64::from(row.minutes))
				.unwrap_or(0);
			let row = &mut entries[index];
			let increased = minutes > row.minutes;
			row.gap = ((start - block.start).num_minutes() - previous_end)
				.clamp(0, i64::from(u32::MAX)) as u32;
			row.minutes = minutes;
			if increased {
				for later in &mut entries[index + 1..] {
					later.gap = 0;
				}
			}
			affected.push(*stream);
		}
		Edit::Step { id, earlier } => {
			let (lane, index) = locate(&rows, &id)?;
			let (stream, entries) = &mut rows[lane];
			let neighbor = if earlier {
				index.checked_sub(1)
			} else {
				Some(index + 1)
			};
			if let Some(other) = neighbor.filter(|&other| {
				entries
					.get(other)
					.is_some_and(|row| row.follower == entries[index].follower)
			}) {
				let other_gap = entries[other].gap;
				entries[other].gap = entries[index].gap;
				entries[index].gap = other_gap;
				entries.swap(index, other);
				affected.push(*stream);
			}
		}
		Edit::Move { id, stream, offset } => {
			let (old_lane, index) = locate(&rows, &id)?;
			let mut row = rows[old_lane].1.remove(index);
			affected.push(rows[old_lane].0);
			repack.push(rows[old_lane].0);
			row.offset = offset.max(0);
			let (_, destination) = rows
				.iter_mut()
				.find(|row| row.0 == stream)
				.ok_or("Work stream unavailable")?;
			insert(destination, row);
			affected.push(stream);
			repack.push(stream);
		}
		Edit::Insert {
			task,
			stream,
			offset,
			minutes,
		} => {
			if task.is_recurring() || tasks.iter().any(|existing| existing.id == task.id) {
				return Err("Choose how the existing plan repeats first".into());
			}
			let (_, destination) = rows
				.iter_mut()
				.find(|row| row.0 == stream)
				.ok_or("Work stream unavailable")?;
			insert(
				destination,
				Row {
					task: *task,
					offset: offset.max(0),
					minutes,
					gap: 0,
					follower: false,
				},
			);
			affected.push(stream);
			repack.push(stream);
		}
	}
	Ok(Rearranged {
		streams,
		rows,
		affected,
		repack,
	})
}

pub fn save(
	block: &Event,
	events: &[Event],
	settings: &CalendarSettings,
	edit: Edit,
) -> Result<Vec<Event>, String> {
	if block.details.sending {
		return Err("Wait for the block to finish saving".into());
	}
	let tasks = tasks_in(block, events, settings.day_start_hour());
	let (streams, placements) = changes(block, &tasks, edit)?;
	calendar::operations::save_block_plan(block, streams, placements, settings)
}

#[derive(Debug, Clone)]
pub enum Field {
	StartDate(String),
	StartTime(String),
	EndDate(String),
	EndTime(String),
	Length(i64),
}

pub fn draft(block: &Event, entry: &Entry<'_>) -> calendar::EditDraft {
	let mut task = entry.task.clone();
	task.start = block.start + Duration::minutes(entry.start);
	task.end = block.start + Duration::minutes(entry.end);
	task.all_day = false;
	calendar::EditDraft::from_event(&task)
}

pub fn change_field(draft: &mut calendar::EditDraft, field: Field, block_start: DateTime<Local>) {
	let length = (draft.end - draft.start).num_minutes().max(1);
	let moving_start = matches!(field, Field::StartDate(_) | Field::StartTime(_));
	match field {
		Field::StartDate(value) => draft.set_date_text(value),
		Field::StartTime(value) => draft.set_start_text(value),
		Field::EndDate(value) => draft.set_end_date_text(value),
		Field::EndTime(value) => draft.set_end_text(value),
		Field::Length(minutes) => draft.set_duration(minutes),
	}
	if moving_start {
		draft.start = draft.start.max(block_start);
		draft.date_text = draft.start.date_naive().to_string();
		draft.start_text = draft.start.format("%H:%M").to_string();
		draft.set_duration(length);
	}
}

pub fn can_step(lane: &Lane<'_>, index: usize, earlier: bool) -> bool {
	let neighbor = if earlier {
		index.checked_sub(1)
	} else {
		Some(index + 1)
	};
	neighbor
		.and_then(|index| lane.items.get(index))
		.is_some_and(|other| {
			membership::repeats_with_block(other.task)
				== membership::repeats_with_block(lane.items[index].task)
		})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn fixture() -> (Event, Vec<Event>) {
		let mut block = calendar::sample_snapshot().events.remove(0);
		block.details = Default::default();
		block.calendar_id = "blocks".into();
		block.id = "block".into();
		block.end = block.start + Duration::minutes(60);
		let tasks = [
			("first", 0, 0, 0),
			("second", 0, 1, 10),
			("parallel", 1, 0, 0),
		]
		.into_iter()
		.enumerate()
		.map(|(index, (id, stream, order, gap))| {
			let mut task = block.clone();
			task.id = id.into();
			task.details.task_data = Some(crate::task_db::TaskData {
				id: index as i64 + 1,
				metadata: super::super::Metadata {
					block: Some(block_key(&block)),
					block_stream: stream,
					block_gap: gap,
					order: order << 32,
					minutes: 20,
					..Default::default()
				},
			});
			task
		})
		.collect::<Vec<_>>();
		(block, tasks)
	}

	#[test]
	fn increasing_an_estimate_packs_following_tasks_in_that_stream_even_past_the_block() {
		let (block, mut tasks) = fixture();
		let refs = tasks.iter().collect::<Vec<_>>();
		let slots = layout(&block, &refs);
		for (task, (start, end)) in tasks.iter_mut().zip(slots) {
			task.start = start;
			task.end = end;
		}
		let refs = tasks.iter().collect::<Vec<_>>();
		let original = lanes(&block, &refs);
		assert_eq!(original[0].items[1].start, 30);
		assert_eq!(original[1].items[0].start, 0);
		let (_, placements) = changes(
			&block,
			&refs,
			Edit::Timing {
				id: "first".into(),
				start: block.start,
				minutes: 55,
			},
		)
		.unwrap();
		assert_eq!(placements.len(), 2);
		let second = &placements
			.iter()
			.find(|(task, _)| task.id == "second")
			.unwrap()
			.1;
		assert_eq!(second.start, block.start + Duration::minutes(55));
		assert_eq!(second.gap, 0);
		assert!(second.start + Duration::minutes(i64::from(second.minutes)) > block.end);
	}

	#[test]
	fn moving_between_streams_can_start_at_the_block_boundary_and_retains_both_tasks() {
		let (block, tasks) = fixture();
		let refs = tasks.iter().collect::<Vec<_>>();
		let (_, changes) = changes(
			&block,
			&refs,
			Edit::Move {
				id: "second".into(),
				stream: 1,
				offset: -40,
			},
		)
		.unwrap();
		let moved = &changes
			.iter()
			.find(|(task, _)| task.id == "second")
			.unwrap()
			.1;
		let next = &changes
			.iter()
			.find(|(task, _)| task.id == "parallel")
			.unwrap()
			.1;
		assert_eq!(moved.stream, 1);
		assert_eq!(moved.start, block.start);
		assert_eq!(next.start, block.start + Duration::minutes(20));
	}

	#[test]
	fn free_time_in_a_running_block_starts_at_the_current_minute() {
		let (block, tasks) = fixture();
		let refs = tasks.iter().collect::<Vec<_>>();
		let lanes = lanes(&block, &refs);
		let (first, parallel) = (&lanes[0], &lanes[1]);
		assert_eq!(gaps(first, 60, -5), [(20, 30), (50, 60)]);
		assert_eq!(gaps(first, 60, 60), [(20, 30), (50, 60)]);
		assert_eq!(gaps(first, 60, 25), [(25, 30), (50, 60)]);
		assert_eq!(gaps(first, 60, 40), [(50, 60)]);
		assert_eq!(gaps(parallel, 60, 5), [(20, 60)]);
		assert_eq!(gaps(parallel, 60, 25), [(25, 60)]);
		let (_, edits) = changes(
			&block,
			&refs,
			Edit::Insert {
				task: Box::new(Event {
					id: "new".into(),
					..tasks[0].clone()
				}),
				stream: parallel.id,
				offset: gaps(parallel, 60, 25)[0].0,
				minutes: metadata(&tasks[0]).minutes,
			},
		)
		.unwrap();
		let inserted = &edits.iter().find(|(task, _)| task.id == "new").unwrap().1;
		assert_eq!(inserted.start, block.start + Duration::minutes(25));
		let at = |minutes| block.start + Duration::minutes(minutes);
		assert_eq!(slot_start(&block, (25, 60), at(28)), 28);
		assert_eq!(slot_start(&block, (40, 60), at(28)), 40);
		assert_eq!(slot_start(&block, (25, 25), at(28)), 25);
		assert_eq!(slot_start(&block, (20, 60), at(90)), 20);
		assert_eq!(slot_start(&block, (60, 70), at(28)), 60);
	}

	#[test]
	fn a_resize_preview_shows_the_stream_as_it_will_be_saved() {
		let (block, tasks) = fixture();
		let refs = tasks.iter().collect::<Vec<_>>();
		let at = |offset| block.start + Duration::minutes(offset);
		for (start_edge, offset) in [(false, 45), (false, 10), (true, 5)] {
			let edit = || Edit::Resize {
				id: "first".into(),
				start_edge,
				offset,
			};
			let shown = preview(&block, &refs, edit()).unwrap();
			// Only the stream being resized moves.
			assert!(shown.iter().all(|(id, ..)| id != "parallel"));
			let (_, saved) = changes(&block, &refs, edit()).unwrap();
			for (task, placement) in saved {
				let (_, start, end) = shown.iter().find(|(id, ..)| *id == task.id).unwrap();
				assert_eq!(at(*start), placement.start, "{start_edge} {offset}");
				assert_eq!(end - start, i64::from(placement.minutes));
			}
		}
		// Lengthening packs what follows; shortening keeps its gap.
		let end_of = |offset| {
			let shown = preview(
				&block,
				&refs,
				Edit::Resize {
					id: "first".into(),
					start_edge: false,
					offset,
				},
			)
			.unwrap();
			shown
				.into_iter()
				.map(|(id, start, end)| (id, (start, end)))
				.collect::<std::collections::HashMap<_, _>>()
		};
		let longer = end_of(45);
		assert_eq!(longer["first"], (0, 45));
		assert_eq!(longer["second"], (45, 65));
		let shorter = end_of(10);
		assert_eq!(shorter["first"], (0, 10));
		assert_eq!(shorter["second"], (20, 40));
	}

	#[test]
	fn shortening_the_start_is_clamped_and_the_shared_axis_round_trips() {
		let (block, tasks) = fixture();
		let refs = tasks.iter().collect::<Vec<_>>();
		let (_, edits) = changes(
			&block,
			&refs,
			Edit::Resize {
				id: "first".into(),
				start_edge: true,
				offset: -20,
			},
		)
		.unwrap();
		assert!(edits.iter().all(|(_, plan)| plan.start >= block.start));
		let lanes = lanes(&block, &refs);
		let rail = Rail::new(120, &lanes, -1);
		assert_eq!(rail.minute_at(rail.y(75)), 75);
		assert!(rail.y(120) < 2.0 * rail.y(60));
	}
}

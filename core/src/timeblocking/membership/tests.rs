use super::*;
use crate::calendar::Details;
use crate::task_db::TaskData;
use crate::timeblocking::Metadata;

fn day(d: u32) -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
}

fn stamp(when: DateTime<Local>) -> String {
	when.with_timezone(&Utc)
		.format("%Y%m%dT%H%M%SZ")
		.to_string()
}

fn occurrence(series: &str, d: u32, hour: u32) -> Event {
	let start = calendar::at_clock(day(d), hour, 0);
	Event {
		color: calendar::colors::TASK,
		details: Details {
			recurring_event_id: Some(series.into()),
			original_start: Some(start),
			..Default::default()
		},
		..Event::new(
			format!("{series}_{}", stamp(start)),
			"app",
			series,
			start,
			start + chrono::Duration::hours(1),
		)
	}
}

fn task(meta: Metadata) -> Event {
	let mut event = occurrence("task", 9, 9);
	event.details.recurring_event_id = None;
	event.details.original_start = None;
	event.id = "task".into();
	event.details.task_data = Some(TaskData {
		id: 100,
		metadata: meta,
	});
	event
}

#[test]
fn indexed_membership_preserves_exact_matches_splits_and_planning_days() {
	let original = occurrence("block", 9, 1);
	let mut moved = occurrence("later", 10, 10);
	moved.details.original_start = original.details.original_start;
	moved.details.split_from = vec!["app/block".into()];
	let mut other_calendar = original.clone();
	other_calendar.calendar_id = "other".into();
	let blocks = vec![
		moved,
		occurrence("block", 10, 1),
		original.clone(),
		other_calendar,
	];
	let mut follower = occurrence("task-series", 9, 1);
	follower.details.task_data = Some(TaskData {
		id: 101,
		metadata: Metadata {
			block: Some(block_key(&blocks[1])),
			block_series: Some("app/block".into()),
			..Default::default()
		},
	});
	let tasks = vec![
		task(Metadata {
			block: Some(block_key(&original)),
			..Default::default()
		}),
		task(Metadata {
			block: Some("app/block_20261109T010000Z".into()),
			..Default::default()
		}),
		task(Metadata {
			block: Some("missing/block".into()),
			..Default::default()
		}),
		task(Metadata::default()),
		follower,
	];
	for hour in [0, 3] {
		let index = BlockIndex::new(&blocks, hour);
		for task in &tasks {
			assert_eq!(index.block_of(task), block_of(task, &blocks, hour));
		}
		let expected: std::collections::HashSet<_> = blocks
			.iter()
			.filter(|block| tasks.iter().any(|task| in_block(task, block, hour)))
			.map(block_key)
			.collect();
		let events: Vec<_> = blocks.iter().chain(&tasks).cloned().collect();
		assert_eq!(holding_blocks(&events, hour), expected);
	}
}

#[test]
fn only_an_open_one_off_in_a_repeating_block_can_start_repeating_with_it() {
	let block = occurrence("block", 9, 9);
	let one_off = task(Metadata {
		block: Some(block_key(&block)),
		..Default::default()
	});
	assert!(can_repeat_with(&one_off, &block, 0));
	// Not in a block that does not repeat, nor in another block.
	let mut single = block.clone();
	single.details.recurring_event_id = None;
	assert!(!can_repeat_with(&one_off, &single, 0));
	assert!(!can_repeat_with(&one_off, &occurrence("other", 9, 9), 0));
	// Not when done, when it repeats already, or once it is joining.
	let mut done = one_off.clone();
	done.completed = true;
	assert!(!can_repeat_with(&done, &block, 0));
	let mut own = one_off.clone();
	own.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
	assert!(!can_repeat_with(&own, &block, 0));
	let mut joining = one_off.clone();
	joining
		.details
		.task_data
		.as_mut()
		.unwrap()
		.metadata
		.block_series = Some("app/block".into());
	assert!(!can_repeat_with(&joining, &block, 0));
	// Nor a Google Tasks list item, which is no calendar event.
	let mut listed = one_off.clone();
	listed.calendar_id = format!("{}list", crate::calendar::ids::TASK_LIST);
	assert!(!can_repeat_with(&listed, &block, 0));
}

#[test]
fn deleting_a_block_takes_the_one_offs_in_the_occurrences_it_deletes() {
	use calendar::SaveScope::{All, Current, CurrentAndFuture};
	let clicked = occurrence("block", 9, 9);
	let placed = |block: &Event| {
		task(Metadata {
			block: Some(block_key(block)),
			..Default::default()
		})
	};
	let today = placed(&clicked);
	let earlier = placed(&occurrence("block", 8, 9));
	let later = placed(&occurrence("block", 10, 9));
	let elsewhere = placed(&occurrence("other", 10, 9));
	for scope in [Current, CurrentAndFuture, All] {
		assert!(deleted_with(&today, &clicked, scope, 0));
		assert!(!deleted_with(&elsewhere, &clicked, scope, 0));
	}
	assert!(!deleted_with(&later, &clicked, Current, 0));
	assert!(deleted_with(&later, &clicked, CurrentAndFuture, 0));
	assert!(!deleted_with(&earlier, &clicked, CurrentAndFuture, 0));
	assert!(deleted_with(&earlier, &clicked, All, 0));
	// A series this one was split from keeps its own earlier days.
	let mut split = occurrence("later", 9, 11);
	split.details.split_from = vec!["app/block".into()];
	assert!(deleted_with(&later, &split, All, 0));
	assert!(!deleted_with(&earlier, &split, All, 0));
	// A task repeating with the block is its own series, deleted apart.
	let mut follower = placed(&clicked);
	follower.details.recurring_event_id = Some("taskseries".into());
	follower
		.details
		.task_data
		.as_mut()
		.unwrap()
		.metadata
		.block_series = Some("app/block".into());
	assert!(!deleted_with(&follower, &occurrence("block", 8, 9), All, 0));
}

#[test]
fn instance_ids_name_their_series_and_original_start() {
	let start = calendar::at_clock(day(9), 9, 0);
	let id = format!("abc_{}", stamp(start));
	assert_eq!(parse_instance_id(&id), Some(("abc", start)));
	assert_eq!(
		parse_instance_id("abc_20261109"),
		Some(("abc", calendar::at_clock(day(9), 0, 0)))
	);
	assert_eq!(parse_instance_id("plain"), None);
	assert_eq!(parse_instance_id("abc_notastamp"), None);
}

#[test]
fn a_split_series_continues_the_one_it_came_from() {
	assert_eq!(
		series_lineage("app", "abc_R20261109T170000", &[]),
		["app/abc_R20261109T170000", "app/abc"]
	);
	assert_eq!(
		series_lineage("app", "new", &["app/old".into()]),
		["app/old", "app/new"]
	);
	assert_eq!(series_lineage("app", "abc_Rxyz", &[]), ["app/abc_Rxyz"]);
}

#[test]
fn a_one_off_follows_its_occurrence_through_a_retimed_or_split_series() {
	let placed = occurrence("block", 9, 9);
	let task = task(Metadata {
		block: Some(block_key(&placed)),
		..Default::default()
	});
	assert!(in_block(&task, &placed, 0));
	// The series moved to 10am: every occurrence has a new ID.
	let retimed = occurrence("block", 9, 10);
	assert_ne!(block_key(&retimed), block_key(&placed));
	assert!(in_block(&task, &retimed, 0));
	// Not the next day's occurrence, nor another series that day.
	assert!(!in_block(&task, &occurrence("block", 10, 9), 0));
	assert!(!in_block(&task, &occurrence("other", 9, 9), 0));
	// Edited "this and following" here, by this app or on Google's site.
	let mut split = occurrence("later", 9, 11);
	split.details.split_from = vec!["app/block".into()];
	assert!(in_block(&task, &split, 0));
	assert!(in_block(
		&task,
		&occurrence("block_R20261109T090000", 9, 11),
		0
	));
	// Moving just that occurrence to another day takes the task along.
	let mut moved = placed.clone();
	moved.start = calendar::at_clock(day(11), 15, 0);
	moved.end = moved.start + chrono::Duration::hours(1);
	assert!(in_block(&task, &moved, 0));
	// The exact match wins when two blocks could take it.
	let events = [retimed.clone(), placed.clone()];
	assert_eq!(block_of(&task, &events, 0).unwrap().id, placed.id);
}

#[test]
fn a_one_off_stays_in_the_first_occurrence_once_its_block_starts_repeating() {
	// Put in a single block "block" on the 9th at 9am.
	let task = task(Metadata {
		block: Some("app/block".into()),
		..Default::default()
	});
	// The block now repeats daily; Google renames it per occurrence.
	let first = occurrence("block", 9, 9);
	assert!(in_block(&task, &first, 0));
	assert!(!in_block(&task, &occurrence("block", 10, 9), 0));
	assert!(!in_block(&task, &occurrence("other", 9, 9), 0));
	// Retimed or split later, it is still that day's occurrence.
	assert!(in_block(&task, &occurrence("block", 9, 11), 0));
	let mut split = occurrence("later", 9, 11);
	split.details.split_from = vec!["app/block".into()];
	assert!(in_block(&task, &split, 0));
	// An all-day task put in it from the day's list is on its date.
	let mut listed = task.clone();
	listed.all_day = true;
	listed.start = calendar::at_clock(day(9), 0, 0);
	assert!(in_block(&listed, &first, 4));
	// Deleting the series from a later day takes it only for "all".
	use calendar::SaveScope::{All, CurrentAndFuture};
	let later = occurrence("block", 11, 9);
	assert!(deleted_with(&task, &later, All, 0));
	assert!(!deleted_with(&task, &later, CurrentAndFuture, 0));
	assert!(deleted_with(
		&task,
		&occurrence("block", 8, 9),
		CurrentAndFuture,
		0
	));
}

#[test]
fn a_repeating_task_belongs_to_the_block_occurrence_of_its_own_day() {
	let mut task = occurrence("task", 10, 9);
	task.details.task_data = Some(TaskData {
		id: 100,
		metadata: Metadata {
			block_series: Some("app/block".into()),
			// Copied from the series to every occurrence; ignored.
			block: Some("app/block_x".into()),
			..Default::default()
		},
	});
	assert!(is_follower(&task) && is_assigned(&task));
	assert!(in_block(&task, &occurrence("block", 10, 8), 0));
	assert!(!in_block(&task, &occurrence("block", 9, 8), 0));
	assert!(!in_block(&task, &occurrence("other", 10, 8), 0));
	// The block occurrence was moved to the next day: the task follows.
	let mut moved = occurrence("block", 10, 8);
	moved.start += chrono::Duration::days(1);
	assert!(in_block(&task, &moved, 0));
	// Layout can put the actual work past midnight or a custom day
	// boundary; the original start stays anchored to the block.
	for (hour, boundary) in [(23, 0), (23, 4), (3, 4)] {
		let evening = occurrence("block", 10, hour);
		let mut late = occurrence("task", 10, hour);
		late.start += chrono::Duration::minutes(90);
		late.end = late.start + chrono::Duration::minutes(30);
		late.details.task_data = task.details.task_data.clone();
		assert!(in_block(&late, &evening, boundary));
		assert!(!in_block(&late, &occurrence("block", 11, hour), boundary));
	}
}

#[test]
fn repeating_tasks_come_first_and_are_laid_end_to_end() {
	let block = occurrence("block", 9, 9);
	let one_off = task(Metadata {
		block: Some(block_key(&block)),
		order: 1,
		minutes: 15,
		..Default::default()
	});
	let mut repeating = occurrence("task", 9, 9);
	repeating.id = "repeating".into();
	// Without an estimate, it keeps the length it was scheduled for.
	repeating.end = repeating.start + chrono::Duration::minutes(30);
	repeating.details.task_data = Some(TaskData {
		id: 101,
		metadata: Metadata {
			block_series: Some("app/block".into()),
			order: 5,
			..Default::default()
		},
	});
	let events = [one_off.clone(), repeating.clone()];
	let tasks = tasks_in(&block, &events, 0);
	assert_eq!(
		tasks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
		["repeating", "task"]
	);
	let slots = layout(&block, &tasks);
	assert_eq!(
		slots[0],
		(block.start, block.start + chrono::Duration::minutes(30))
	);
	assert_eq!(slots[1].1, block.start + chrono::Duration::minutes(45));
	assert_eq!(
		holding_blocks(&[block.clone(), one_off], 0),
		[block_key(&block)].into()
	);
}

/// Every bug this module replaced came from code reading a task's stored
/// block key itself, which goes stale when Google renames an occurrence
/// and is meaningless on a task repeating with its block. So nothing
/// outside these files reads it: ask [`in_block`], [`block_of`],
/// [`tasks_in`] or [`is_assigned`] instead. Writing it is fine.
#[test]
fn nothing_else_reads_the_stored_block_key() {
	// Each allowed file, and why it may.
	const ALLOWED: [&str; 4] = [
		// The rule itself.
		"core/src/timeblocking/membership.rs",
		// Reports tasks that break the rule, and checks a deleted
		// block by the key a one-off names.
		"core/src/timeblocking/reconcile.rs",
		// Whether a change moves a task to another block than the one
		// it names.
		"core/src/task_edit.rs",
		// Translate a stored Google reference before sending a write;
		// this never decides which block a task belongs to.
		"core/src/calendar/operations/resolve.rs",
	];
	let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
	let mut found = Vec::new();
	let mut files = Vec::new();
	for dir in ["core/src", "desktop", "dioxus/src"] {
		let mut stack = vec![root.join(dir)];
		while let Some(path) = stack.pop() {
			for entry in std::fs::read_dir(&path).unwrap() {
				let path = entry.unwrap().path();
				if path.is_dir() {
					stack.push(path);
				} else if path.extension().is_some_and(|e| e == "rs") {
					files.push(path);
				}
			}
		}
	}
	assert!(files.len() > 50, "the source was not found");
	for path in files {
		let name = path
			.strip_prefix(&root)
			.unwrap()
			.to_string_lossy()
			.replace('\\', "/");
		if ALLOWED.contains(&name.as_str())
			|| name.ends_with("/tests.rs")
			|| name.contains("/reconcile/")
		{
			continue;
		}
		let text = std::fs::read_to_string(&path).unwrap();
		let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
		let code: String = text
			.lines()
			.map(|line| line.split("//").next().unwrap())
			.collect::<Vec<_>>()
			.join("\n");
		for (at, _) in code.match_indices(".block") {
			let rest = &code[at + ".block".len()..];
			if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
				continue;
			}
			let next = rest.trim_start();
			if next.starts_with('=') && !next.starts_with("==") {
				continue;
			}
			if is_metadata(code[..at].trim_end()) {
				let line = code[..at].lines().count();
				found.push(format!("{name}:{line}"));
			}
		}
	}
	assert!(
		found.is_empty(),
		"These read a task's stored block key; ask timeblocking::membership instead:\n{}",
		found.join("\n")
	);
}

/// Whether the expression ending `before` is a task's metadata:
/// `metadata(…)`, or a binding named `metadata`, `meta` or `m`.
fn is_metadata(before: &str) -> bool {
	if let Some(open) = before.strip_suffix(')') {
		let mut depth = 1;
		for (i, c) in open.char_indices().rev() {
			match c {
				')' => depth += 1,
				'(' => {
					depth -= 1;
					if depth == 0 {
						return open[..i].ends_with("metadata");
					}
				}
				_ => {}
			}
		}
		return false;
	}
	let name: String = before
		.chars()
		.rev()
		.take_while(|c| c.is_alphanumeric() || *c == '_')
		.collect::<Vec<_>>()
		.into_iter()
		.rev()
		.collect();
	matches!(name.as_str(), "metadata" | "meta" | "m")
}

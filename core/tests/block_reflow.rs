zenosyne_core::init_test_storage!();

use chrono::Duration;
use zenosyne_core::{calendar, config::CalendarSettings, task_edit, timeblocking};

#[test]
fn unestimated_tasks_keep_the_default_duration_they_were_planned_with() {
	let mut settings = CalendarSettings {
		default_task_minutes: 15,
		..Default::default()
	};
	let mut block = calendar::sample_snapshot().events.remove(0);
	block.id = "default-duration-block".into();
	block.calendar_id = "app".into();
	block.all_day = false;
	block.end = block.start + Duration::hours(2);
	let key = timeblocking::block_key(&block);
	let day = block.start.date_naive();
	let mut tasks: Vec<calendar::Event> = Vec::new();
	for (order, change) in [
		task_edit::Change::Block(key.clone(), block.start, block.end),
		task_edit::Change::Reorder(Some(key.clone()), 1, day),
		task_edit::Change::Block(key.clone(), block.start, block.end),
	]
	.into_iter()
	.enumerate()
	{
		// Another default applies only to what is planned after it.
		if order == 2 {
			settings.default_task_minutes = 60;
		}
		let title = format!("default duration {order}");
		let task =
			calendar::operations::create_task(&settings, &title, "", Some(day), None).unwrap();
		for task in task_edit::save_and_reflow(
			task,
			settings.clone(),
			change,
			order as i64,
			vec![block.clone()],
			tasks.clone(),
		)
		.unwrap()
		{
			tasks.retain(|previous| previous.id != task.id);
			tasks.push(task);
		}
	}
	tasks.sort_by_key(|task| timeblocking::metadata(task).order);
	let lengths: Vec<_> = tasks
		.iter()
		.map(|task| (task.end - task.start).num_minutes())
		.collect();
	assert_eq!(lengths, [15, 15, 60]);
	assert_eq!(tasks[2].start, block.start + Duration::minutes(30));
	assert!(
		tasks
			.iter()
			.all(|task| timeblocking::metadata(task).minutes == 0)
	);
}

#[test]
fn adding_four_tasks_keeps_all_four_assigned_after_automatic_layout() {
	let settings = CalendarSettings::default();
	let mut block = calendar::sample_snapshot().events.remove(0);
	block.id = "maintenance-block".into();
	block.calendar_id = "app".into();
	block.all_day = false;
	block.end = block.start + Duration::hours(2);
	let key = timeblocking::block_key(&block);
	let mut tasks = Vec::new();

	for (order, minutes) in [8, 0, 5, 0].into_iter().enumerate() {
		let task = calendar::operations::create_task(
			&settings,
			&format!("maintenance task {order}"),
			"",
			Some(block.start.date_naive()),
			Some(timeblocking::Metadata {
				minutes,
				..Default::default()
			}),
		)
		.unwrap();
		let changed = task_edit::save_and_reflow(
			task,
			settings.clone(),
			task_edit::Change::Block(key.clone(), block.start, block.end),
			order as i64,
			vec![block.clone()],
			tasks.clone(),
		)
		.unwrap();
		for task in changed {
			tasks.retain(|previous: &calendar::Event| previous.id != task.id);
			tasks.push(task);
		}
		assert_eq!(tasks.len(), order + 1);
		assert!(
			tasks.iter().all(|task| {
				timeblocking::metadata(task).block.as_deref() == Some(key.as_str())
			})
		);
	}

	tasks.sort_by_key(|task| timeblocking::metadata(task).order);
	let mut next_start = block.start;
	for (task, minutes) in tasks.iter().zip([8, 0, 5, 0]) {
		assert_eq!(timeblocking::metadata(task).minutes, minutes);
		assert_eq!(task.start, next_start);
		next_start += Duration::minutes(if minutes == 0 { 30 } else { minutes.into() });
		assert_eq!(task.end, next_start);
	}

	// The write sent to Google must keep this distinction.
	assert!(
		calendar::operations::log_since(0)
			.iter()
			.any(|entry| entry.text.contains("Edit task Reflow"))
	);

	// A deliberate manual move still removes a task from its time block.
	let moved = task_edit::save(
		tasks[1].clone(),
		&settings,
		task_edit::Change::Time(block.end, block.end + Duration::minutes(30)),
		0,
	)
	.unwrap();
	assert!(timeblocking::metadata(&moved).block.is_none());
}

#[test]
fn planned_task_survives_reload_moves_with_its_block_and_is_released_on_delete() {
	let settings = CalendarSettings::default();
	let mut block = calendar::sample_snapshot().events.remove(0);
	block.id = "reload-lifecycle-block".into();
	block.calendar_id = "app".into();
	block.all_day = false;
	let key = timeblocking::block_key(&block);
	// These are the same shared calls used by the Planned Tasks plus button.
	let task = task_edit::create_inbox_task(
		&settings,
		"Lifecycle task",
		"",
		Some(block.start.date_naive()),
		None,
	)
	.unwrap();
	let id = task.id.clone();
	task_edit::save_and_reflow(
		task,
		settings.clone(),
		task_edit::Change::Block(key.clone(), block.start, block.end),
		1,
		vec![block.clone()],
		vec![],
	)
	.unwrap();

	let path = zenosyne_core::task_db::path().unwrap();
	let day = block.start.date_naive();
	let reload = || {
		calendar::repository::read(&path, &[day], 1)
			.unwrap()
			.snapshot
			.events
			.into_iter()
			.find(|event| event.id == id)
	};
	let restored = reload().expect("task survives reopening the database");
	assert_eq!(
		timeblocking::metadata(&restored).block.as_deref(),
		Some(key.as_str())
	);
	assert!(!restored.all_day);
	assert_eq!(restored.start, block.start);

	block.start += Duration::hours(2);
	block.end += Duration::hours(2);
	task_edit::reflow(&block, &[restored], &settings, true).unwrap();
	let moved = reload().unwrap();
	assert_eq!(moved.start, block.start);
	assert_eq!(
		timeblocking::metadata(&moved).block.as_deref(),
		Some(key.as_str())
	);
	assert!(!timeblocking::overdue(&moved));

	calendar::delete_event(&block.calendar_id, &block.id).unwrap();
	let released = reload().expect("deleting the container preserves its task");
	assert!(released.all_day);
	assert_eq!(released.start.date_naive(), block.start.date_naive());
	assert!(timeblocking::metadata(&released).block.is_none());
	calendar::delete_task(&released, None).unwrap();
	assert!(
		reload().is_none(),
		"task deletion survives reopening the database"
	);
}

#[test]
fn planned_habit_keeps_its_link_through_duration_edits_reload_and_unassign() {
	let settings = CalendarSettings::default();
	let mut block = calendar::sample_snapshot().events.remove(0);
	block.id = "habit-planning-block".into();
	block.calendar_id = "app".into();
	block.all_day = false;
	let task = task_edit::create_inbox_task(
		&settings,
		"Read",
		"Read a chapter",
		Some(block.start.date_naive()),
		Some(timeblocking::Metadata {
			habit_id: Some("reading-library-habit".into()),
			minutes: 30,
			..Default::default()
		}),
	)
	.unwrap();
	let id = task.id.clone();
	let changed = task_edit::save_and_reflow(
		task,
		settings.clone(),
		task_edit::Change::Block(timeblocking::block_key(&block), block.start, block.end),
		1,
		vec![block.clone()],
		vec![],
	)
	.unwrap();
	let task = changed.into_iter().find(|task| task.id == id).unwrap();
	let changed = task_edit::save_and_reflow(
		task,
		settings.clone(),
		task_edit::Change::Estimate(45),
		1,
		vec![block],
		vec![],
	)
	.unwrap();
	let task = changed.into_iter().find(|task| task.id == id).unwrap();
	assert_eq!((task.end - task.start).num_minutes(), 45);
	assert_eq!(
		timeblocking::metadata(&task).habit_id.as_deref(),
		Some("reading-library-habit")
	);
	let restored = calendar::repository::read(
		&zenosyne_core::task_db::path().unwrap(),
		&[task.start.date_naive()],
		1,
	)
	.unwrap()
	.snapshot
	.events;
	let restored = restored.into_iter().find(|task| task.id == id).unwrap();
	assert_eq!(
		timeblocking::metadata(&restored),
		timeblocking::metadata(&task)
	);
	let released = task_edit::save(restored, &settings, task_edit::Change::Unassign, 0).unwrap();
	assert!(timeblocking::metadata(&released).block.is_none());
	assert_eq!(
		timeblocking::metadata(&released).habit_id.as_deref(),
		Some("reading-library-habit")
	);
}

#[test]
fn parallel_stream_names_and_item_times_survive_reloading() {
	use timeblocking::planner::{self, Edit};

	let settings = CalendarSettings::default();
	let mut block = calendar::sample_snapshot().events.remove(0);
	block.id = "parallel-reload-block".into();
	block.calendar_id = "app".into();
	block.details = Default::default();
	block.all_day = false;
	block.start = calendar::at_clock(block.start.date_naive(), 12, 0);
	block.end = block.start + Duration::minutes(30);

	let path = zenosyne_core::task_db::path().unwrap();
	let day = block.start.date_naive();
	let read = || {
		calendar::repository::read(&path, &[day], 1)
			.unwrap()
			.snapshot
			.events
	};
	planner::save(&block, &[], &settings, Edit::AddStream).unwrap();
	block = read()
		.into_iter()
		.find(|event| event.id == block.id)
		.unwrap();
	planner::save(
		&block,
		&[],
		&settings,
		Edit::NameStream(1, "House reset".into()),
	)
	.unwrap();
	block = read()
		.into_iter()
		.find(|event| event.id == block.id)
		.unwrap();
	for (stream, name, offset) in [(0, "Laundry", 0), (1, "Counters", 5)] {
		let task = task_edit::create_inbox_task(
			&settings,
			name,
			"",
			Some(day),
			Some(timeblocking::Metadata {
				minutes: 45,
				..Default::default()
			}),
		)
		.unwrap();
		planner::save(
			&block,
			&read(),
			&settings,
			Edit::Insert {
				task: Box::new(task),
				stream,
				offset,
				minutes: 45,
			},
		)
		.unwrap();
	}
	let all = read();
	let block = all.iter().find(|event| event.id == block.id).unwrap();
	let items = timeblocking::tasks_in(block, &all, settings.day_start_hour());
	let lanes = planner::lanes(block, &items);
	assert_eq!(lanes.len(), 2);
	assert_eq!(lanes[1].name, "House reset");
	assert_eq!((lanes[0].items[0].start, lanes[0].items[0].end), (0, 45));
	assert_eq!((lanes[1].items[0].start, lanes[1].items[0].end), (5, 50));
	assert_eq!(
		lanes[1].items[0].task.start,
		block.start + Duration::minutes(5)
	);
}

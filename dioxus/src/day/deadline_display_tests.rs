use super::*;
#[test]
fn calendar_keeps_the_scheduled_task_and_adds_its_deadline() {
	let mut snapshot = calendar::sample_snapshot();
	let mut task = snapshot
		.events
		.into_iter()
		.find(|event| event.id == "standup")
		.unwrap();
	task.details.task_data = Some(zenosyne_core::task_db::TaskData {
		id: 73,
		metadata: Default::default(),
	});
	snapshot.day = task.start.date_naive();
	let deadline_day = snapshot.day.succ_opt().unwrap();
	task.details.task_data.as_mut().unwrap().metadata.deadline =
		Some(calendar::deadline::parse_input(&format!("{deadline_day} 17:00")).unwrap());
	let id = task.id.clone();
	let start = task.start;
	snapshot.events = vec![task.clone()];
	let settings = CalendarSettings::default();
	let scheduled = build_model(&snapshot, &settings);
	assert!(
		scheduled
			.timed
			.iter()
			.any(|entry| entry.event.id == id && entry.event.start == start)
	);
	assert!(
		!scheduled
			.timed
			.iter()
			.any(|entry| calendar::deadline::is_marker(&entry.event))
	);
	snapshot.day = deadline_day;
	let deadline = build_model(&snapshot, &settings);
	assert_eq!(
		deadline
			.timed
			.iter()
			.filter(|entry| calendar::deadline::is_marker(&entry.event))
			.count(),
		1
	);
	snapshot.events[0]
		.details
		.task_data
		.as_mut()
		.unwrap()
		.metadata
		.deadline
		.as_mut()
		.unwrap()
		.time = None;
	let dated = build_model(&snapshot, &settings);
	assert!(dated.all_day.iter().any(calendar::deadline::is_marker));
	let rows = schedule_agenda(&snapshot, &[deadline_day], &settings);
	assert!(
		rows[0]
			.1
			.iter()
			.any(|row| calendar::deadline::is_marker(&row.event))
	);
	assert_eq!(snapshot.events[0].start, start);
}

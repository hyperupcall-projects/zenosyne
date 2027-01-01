use super::*;
use crate::calendar;

/// Three untriaged tasks in the Inbox. Nothing here writes: the tests
/// stop at the warning, or where accepting it would start writing.
fn inbox() -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.events.clear();
	snapshot.calendars.push(calendar::Calendar {
		id: "tasks:inbox".into(),
		name: "Inbox".into(),
		color: calendar::colors::TASK,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	for (id, title) in [
		("one", "File the receipt"),
		("two", "Call the plumber"),
		("three", "Renew the passport"),
	] {
		let start = calendar::at_clock(tb::UNDATED, 0, 0);
		let mut task = Event::new(
			format!("task:{id}"),
			"tasks:inbox",
			title,
			start,
			start + chrono::Duration::days(1),
		);
		task.all_day = true;
		snapshot.events.push(task);
	}
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.screen = Screen::Inbox;
	state
}

fn act(state: &mut State, action: Action) {
	let _ = update(state, action);
}

fn picks(state: &State) -> usize {
	state
		.task_bulk
		.selection(state.screen)
		.map_or(0, |selection| selection.count(&shown(state, state.screen)))
}

fn delete_picked() -> Action {
	Action::Do(bulk::Action::Delete, Target::Picked)
}

/// What a worker says after doing its part to every one of `tasks`.
fn all_done(tasks: &[Event], changed: impl Fn(&Event) -> Vec<Event>) -> Report {
	Report {
		done: tasks
			.iter()
			.map(|task| (task.id.clone(), changed(task)))
			.collect(),
		titles: tasks.iter().map(|task| task.title.clone()).collect(),
		failed: Vec::new(),
	}
}

fn finished_copy(task: &Event) -> Event {
	let mut saved = task.clone();
	saved.completed = true;
	saved
}

fn press(state: &State, name: &str) -> Option<Message> {
	key(state, &Key::Character(name.into()), Modifiers::empty())
}

fn top(state: &State) -> Option<&str> {
	deck(state, state.screen)
		.first()
		.map(|task| task.title.as_str())
}

#[test]
fn the_warning_counts_the_picked_tasks_before_anything_changes() {
	let mut state = inbox();
	act(&mut state, Action::Toggle("task:one".into()));
	act(&mut state, Action::Toggle("task:three".into()));
	act(&mut state, delete_picked());

	let pending = state.task_bulk.pending.as_ref().unwrap();
	assert_eq!(pending.count(), 2);
	assert_eq!(
		pending.warning(&state.config.projects).title,
		"Delete 2 tasks?"
	);
	assert!(state.task_operations.busy.is_empty());

	act(&mut state, Action::Cancel);
	assert!(state.task_bulk.pending.is_none());
	// The picks stay for another go.
	assert_eq!(picks(&state), 2);
}

#[test]
fn what_undo_can_take_back_starts_without_a_warning() {
	for action in [
		bulk::Action::Complete,
		bulk::Action::Ignore,
		bulk::Action::Edit(Edit::Day(crate::inbox::today())),
		bulk::Action::Edit(Edit::Backlog(BacklogSection::Someday)),
	] {
		let mut state = inbox();
		act(&mut state, Action::PickAll);
		act(&mut state, Action::Do(action.clone(), Target::Picked));
		assert!(state.task_bulk.pending.is_none(), "{action:?}");
		assert_eq!(state.task_bulk.running.len(), 3, "{action:?}");
	}
}

#[test]
fn picking_all_takes_only_what_the_field_finds() {
	let mut state = inbox();
	act(
		&mut state,
		Action::Toggle("task:two".into()), // hidden by the search below
	);
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "re".into()));
	act(&mut state, Action::PickAll);
	act(&mut state, delete_picked());
	let mut titles = state.task_bulk.pending.as_ref().unwrap().titles.clone();
	titles.sort();
	assert_eq!(titles, ["File the receipt", "Renew the passport"]);
}

#[test]
fn shift_picks_from_the_last_task_picked_to_the_one_clicked() {
	let mut state = inbox();
	let ids: Vec<String> = shown(&state, Screen::Inbox)
		.iter()
		.map(|task| task.id.clone())
		.collect();
	act(&mut state, Action::Toggle(ids[0].clone()));
	assert_eq!(state.task_bulk.anchor(Screen::Inbox), Some(ids[0].as_str()));
	act(&mut state, Action::Range(ids[2].clone()));
	assert_eq!(picks(&state), 3);
	// The icons are on the task clicked last.
	assert_eq!(state.task_bulk.anchor(Screen::Inbox), Some(ids[2].as_str()));
	// Putting that one back leaves them on one still picked.
	act(&mut state, Action::Toggle(ids[2].clone()));
	assert_eq!(state.task_bulk.anchor(Screen::Inbox), Some(ids[1].as_str()));

	assert!(matches!(
		key(&state, &Key::Named(Named::Escape), Modifiers::empty()),
		Some(Message::TaskBulk(Action::Clear))
	));
	act(&mut state, Action::Clear);
	assert_eq!(picks(&state), 0);
	assert!(key(&state, &Key::Named(Named::Escape), Modifiers::empty()).is_none());
}

#[test]
fn picks_do_not_follow_to_another_list() {
	let mut state = inbox();
	act(&mut state, Action::Toggle("task:one".into()));
	state.screen = Screen::Today;
	assert!(state.task_bulk.selection(Screen::Today).is_none());
	act(&mut state, delete_picked());
	assert!(state.task_bulk.pending.is_none());
	state.screen = Screen::Inbox;
	act(&mut state, Action::Toggle("task:two".into()));
	state.screen = Screen::Today;
	act(&mut state, Action::Toggle("task:two".into()));
	assert!(!state.task_bulk.picked(Screen::Inbox, "task:one"));
}

#[test]
fn an_edit_is_checked_before_it_starts() {
	let mut state = inbox();
	act(&mut state, Action::PickAll);
	act(&mut state, Action::EditForm(true));
	act(&mut state, Action::Field(Field::Estimate));
	act(&mut state, Action::Estimate("soon".into()));
	act(&mut state, Action::Apply);
	assert!(state.task_bulk.running.is_empty());
	assert!(state.task_bulk.form_error.is_some());

	act(&mut state, Action::Estimate("25".into()));
	assert!(state.task_bulk.form_error.is_none());
	act(&mut state, Action::Apply);
	assert_eq!(state.task_bulk.running.len(), 3);
}

#[test]
fn a_task_gone_from_the_list_is_counted_out_and_the_warning_asks_again() {
	let mut state = inbox();
	act(&mut state, Action::PickAll);
	act(&mut state, delete_picked());
	// A sync took one away while the warning was open.
	state.calendar.events.retain(|event| event.id != "task:two");

	assert!(confirm(&mut state, Screen::Inbox).is_none());
	let pending = state.task_bulk.pending.as_ref().unwrap();
	assert!(pending.recounted);
	assert_eq!(
		pending.warning(&state.config.projects).title,
		"Delete 2 tasks?"
	);
	assert!(state.task_operations.busy.is_empty());
	assert!(state.task_bulk.running.is_empty());

	// Accepting again goes ahead with exactly the two counted.
	let (action, tasks) = confirm(&mut state, Screen::Inbox).unwrap();
	assert_eq!(action, bulk::Action::Delete);
	let mut ids: Vec<_> = tasks.iter().map(|task| task.id.as_str()).collect();
	ids.sort_unstable();
	assert_eq!(ids, ["task:one", "task:three"]);
	assert_eq!(state.task_bulk.running.len(), 2);
	assert!(state.task_operations.busy.contains_task("task:one"));
	assert!(state.task_bulk.pending.is_none());
}

#[test]
fn nothing_starts_while_another_write_is_on_its_way() {
	let mut state = inbox();
	act(&mut state, Action::PickAll);
	state.task_operations.busy.insert("task:elsewhere");
	act(&mut state, delete_picked());
	act(
		&mut state,
		Action::Do(bulk::Action::Complete, Target::Task("task:one".into())),
	);
	assert!(state.task_bulk.pending.is_none());
	assert!(state.task_bulk.running.is_empty());
}

#[test]
fn a_finished_action_clears_the_picks_and_says_what_it_did() {
	let mut state = inbox();
	act(&mut state, Action::PickAll);
	act(&mut state, delete_picked());
	let (action, tasks) = confirm(&mut state, Screen::Inbox).unwrap();
	let report = all_done(&tasks, |_| Vec::new());
	let _ = done(&mut state, action, &tasks, Some(report));
	assert!(state.task_bulk.running.is_empty());
	assert!(state.task_operations.busy.is_empty());
	let notice = state.task_bulk.notice.as_ref().unwrap();
	assert_eq!(notice.text, "Deleted 3 tasks");
	assert!(notice.undo.is_none());
	assert_eq!(picks(&state), 0);
}

#[test]
fn a_finished_task_leaves_the_list_and_undo_brings_it_back() {
	let mut state = inbox();
	let task = state.calendar.event("task:one").unwrap().clone();
	act(
		&mut state,
		Action::Do(bulk::Action::Complete, Target::Task("task:one".into())),
	);
	assert_eq!(state.task_bulk.running, ["task:one"]);
	let originals = vec![task.clone()];
	let report = all_done(&originals, |task| vec![finished_copy(task)]);
	let _ = done(&mut state, bulk::Action::Complete, &originals, Some(report));
	assert_eq!(shown(&state, Screen::Inbox).len(), 2);
	assert_eq!(finished(&state).len(), 1);
	let notice = state.task_bulk.notice.as_ref().unwrap();
	assert!(notice.text.contains("File the receipt"), "{}", notice.text);
	assert!(notice.undo.is_some());

	act(&mut state, Action::Undo);
	assert!(state.task_bulk.notice.is_none());
	assert_eq!(state.task_bulk.running, ["task:one"]);
	act(
		&mut state,
		Action::Undone(Some(all_done(&originals, |task| vec![task.clone()]))),
	);
	assert_eq!(shown(&state, Screen::Inbox).len(), 3);
	assert!(finished(&state).is_empty());
	assert!(idle(&state));
}

#[test]
fn only_the_message_that_was_up_for_a_while_goes_away_by_itself() {
	let mut state = inbox();
	let _ = state.task_bulk.say("First".into(), None);
	let first = state.task_bulk.notice.as_ref().unwrap().id;
	let _ = state.task_bulk.say("Second".into(), None);
	act(&mut state, Action::Dismiss(Some(first)));
	assert_eq!(state.task_bulk.notice.as_ref().unwrap().text, "Second");
	act(&mut state, Action::Dismiss(None));
	assert!(state.task_bulk.notice.is_none());
}

#[test]
fn tasks_that_failed_are_named_and_every_task_is_unlocked() {
	let mut state = inbox();
	act(&mut state, Action::PickAll);
	act(&mut state, Action::Do(bulk::Action::Ignore, Target::Picked));
	let tasks: Vec<Event> = state.calendar.events.clone();
	let mut report = all_done(&tasks[..1], |task| vec![finished_copy(task)]);
	report.failed = tasks[1..]
		.iter()
		.map(|task| bulk::Failure {
			id: task.id.clone(),
			title: task.title.clone(),
			error: "offline".into(),
		})
		.collect();
	let _ = done(&mut state, bulk::Action::Ignore, &tasks, Some(report));
	assert!(state.task_operations.busy.is_empty());
	let error = state.calendar.error.as_deref().unwrap();
	assert!(error.starts_with("Ignored 1 of 3 tasks."), "{error}");
	for task in &tasks[1..] {
		let named = format!("“{}”: offline", task.title);
		assert!(error.contains(&named), "{error}");
	}
	assert!(state.task_bulk.notice.is_none());
}

#[test]
fn a_worker_that_died_unlocks_the_tasks_and_says_some_may_not_have_changed() {
	let mut state = inbox();
	act(&mut state, Action::PickAll);
	act(&mut state, delete_picked());
	let (action, tasks) = confirm(&mut state, Screen::Inbox).unwrap();
	let _ = done(&mut state, action, &tasks, None);
	assert!(state.task_operations.busy.is_empty());
	assert!(state.task_bulk.running.is_empty());
	let error = state.calendar.error.as_deref().unwrap();
	assert!(
		error.ends_with("Some of the 3 tasks may not have changed."),
		"{error}"
	);
}

#[test]
fn cards_are_for_the_inbox_and_unfinished_and_give_way_to_a_search() {
	let mut state = inbox();
	act(&mut state, Action::Cards(true));
	assert!(cards(&state, Screen::Inbox));
	// Each list keeps its own choice.
	assert!(!cards(&state, Screen::Overdue));
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "plumber".into()));
	assert!(!cards(&state, Screen::Inbox));
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, String::new()));
	assert!(cards(&state, Screen::Inbox));

	for screen in [Screen::Today, Screen::Backlog, Screen::Triaged] {
		state.screen = screen;
		act(&mut state, Action::Cards(true));
		assert!(!cards(&state, screen), "{screen:?}");
	}
}

#[test]
fn a_card_slides_off_and_is_not_dealt_again_while_it_is_being_written() {
	let mut state = inbox();
	act(&mut state, Action::Cards(true));
	let first = deck(&state, Screen::Inbox)[0].clone();
	act(
		&mut state,
		Action::Do(bulk::Action::Delete, Target::Task(first.id.clone())),
	);
	// Deleting asks first, and the card stays until then.
	assert_eq!(top(&state), Some(first.title.as_str()));
	act(&mut state, Action::Confirm);
	let leaving = state.task_bulk.leaving.as_ref().unwrap();
	assert_eq!(leaving.task.id, first.id);
	assert!(!leaving.right);
	assert_ne!(top(&state), Some(first.title.as_str()));
	act(&mut state, Action::Landed);
	assert!(state.task_bulk.leaving.is_none());
	assert_eq!(deck(&state, Screen::Inbox).len(), 2);

	// The list keeps a deleted task until Google confirms. The pile does
	// not.
	let originals = vec![first.clone()];
	let report = all_done(&originals, |_| Vec::new());
	let _ = done(&mut state, bulk::Action::Delete, &originals, Some(report));
	assert_eq!(deck(&state, Screen::Inbox).len(), 2);
}

#[test]
fn a_card_that_could_not_be_written_comes_back_on_top() {
	let mut state = inbox();
	act(&mut state, Action::Cards(true));
	act(&mut state, Action::Skip);
	let first = deck(&state, Screen::Inbox)[0].clone();
	act(
		&mut state,
		Action::Do(bulk::Action::Complete, Target::Task(first.id.clone())),
	);
	assert!(state.task_bulk.leaving.as_ref().unwrap().right);
	let report = Report {
		failed: vec![bulk::Failure {
			id: first.id.clone(),
			title: first.title.clone(),
			error: "offline".into(),
		}],
		..Report::default()
	};
	let originals = vec![first.clone()];
	let _ = done(&mut state, bulk::Action::Complete, &originals, Some(report));
	assert_eq!(top(&state), Some(first.title.as_str()));
}

#[test]
fn a_skipped_card_goes_to_the_back() {
	let mut state = inbox();
	act(&mut state, Action::Cards(true));
	let order: Vec<String> = deck(&state, Screen::Inbox)
		.iter()
		.map(|task| task.id.clone())
		.collect();
	act(&mut state, Action::Skip);
	let now: Vec<String> = deck(&state, Screen::Inbox)
		.iter()
		.map(|task| task.id.clone())
		.collect();
	assert_eq!(now, [&*order[1], &*order[2], &*order[0]]);
	assert!(!state.task_bulk.leaving.as_ref().unwrap().right);
}

#[test]
fn a_change_made_on_a_card_keeps_it_on_top() {
	let mut state = inbox();
	act(&mut state, Action::Cards(true));
	let first = deck(&state, Screen::Inbox)[0].clone();
	act(
		&mut state,
		Action::Do(
			bulk::Action::Edit(Edit::Estimate(30)),
			Target::Task(first.id.clone()),
		),
	);
	assert!(state.task_bulk.leaving.is_none());
	assert_eq!(top(&state), Some(first.title.as_str()));
	assert_eq!(state.task_bulk.running, [first.id.clone()]);
}

#[test]
fn a_card_is_not_triaged_until_its_details_are_filled_in() {
	let mut state = inbox();
	act(&mut state, Action::Cards(true));
	let message = press(&state, "r").unwrap();
	let _ = crate::app::update(&mut state, message);
	assert!(state.task_bulk.running.is_empty());
	assert!(state.task_bulk.notice.is_some());
	assert_eq!(deck(&state, Screen::Inbox).len(), 3);
}

#[test]
fn letters_act_on_the_card_or_the_task_the_arrows_are_on() {
	let mut state = inbox();
	// Nothing is meant until a task is.
	assert!(press(&state, "d").is_none());
	act(&mut state, Action::Focus(1, false));
	let first = shown(&state, Screen::Inbox)[0].id.clone();
	assert!(matches!(
		press(&state, "d"),
		Some(Message::TaskBulk(Action::Do(bulk::Action::Complete, Target::Task(id))))
			if id == first
	));
	// Triage is for cards only.
	assert!(press(&state, "r").is_none());
	act(&mut state, Action::Focus(1, true));
	assert_eq!(picks(&state), 2);
	assert!(matches!(
		press(&state, "t"),
		Some(Message::TaskBulk(Action::Do(
			bulk::Action::Edit(Edit::Day(day)),
			Target::Picked
		))) if day == crate::inbox::today()
	));

	act(&mut state, Action::Cards(true));
	assert!(matches!(
		press(&state, "b"),
		Some(Message::TaskBulk(Action::Do(
			bulk::Action::Edit(Edit::Backlog(_)),
			Target::Task(_)
		)))
	));
	state.screen = Screen::Calendar;
	assert!(press(&state, "d").is_none());
}

#[test]
fn enter_goes_to_the_task_found_and_adds_only_when_there_is_none() {
	let mut state = inbox();
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "plumber".into()));
	act(&mut state, Action::Add { force: false });
	assert!(!state.task_bulk.adding);
	assert_eq!(state.task_bulk.focused(Screen::Inbox), Some("task:two"));

	act(&mut state, Action::Add { force: true });
	assert!(state.task_bulk.adding);

	let mut state = inbox();
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "Buy stamps".into()));
	act(&mut state, Action::Add { force: false });
	assert!(state.task_bulk.adding);
}

#[test]
fn an_added_task_clears_the_field_and_can_be_taken_back() {
	let mut state = inbox();
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "Buy stamps".into()));
	act(&mut state, Action::Add { force: false });
	let mut event = state.calendar.event("task:one").unwrap().clone();
	event.id = "task:stamps".into();
	event.title = "Buy stamps".into();
	act(&mut state, Action::Added(Screen::Inbox, Ok(event)));
	assert_eq!(query(&state, Screen::Inbox), "");
	assert_eq!(shown(&state, Screen::Inbox).len(), 4);
	let notice = state.task_bulk.notice.as_ref().unwrap();
	assert!(notice.text.contains("Buy stamps"), "{}", notice.text);
	assert!(notice.undo.is_some());
}

#[test]
fn a_task_that_could_not_be_added_stays_in_the_field() {
	let mut state = inbox();
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "Buy stamps".into()));
	act(&mut state, Action::Add { force: false });
	act(
		&mut state,
		Action::Added(Screen::Inbox, Err("offline".into())),
	);
	assert_eq!(query(&state, Screen::Inbox), "Buy stamps");
	assert_eq!(state.calendar.error.as_deref(), Some("offline"));
	assert!(!state.task_bulk.adding);
}

#[test]
fn a_keyword_can_be_kept_as_part_of_the_title() {
	let mut state = inbox();
	let _ = crate::app::update(&mut state, typed(Screen::Inbox, "Read ~30m essay".into()));
	assert_eq!(quick(&state, Screen::Inbox).metadata.minutes, 30);
	let range = tokens(&state, Screen::Inbox)[0].range.clone();
	act(&mut state, Action::DismissToken(range));
	let task = quick(&state, Screen::Inbox);
	assert_eq!(task.metadata.minutes, 0);
	assert_eq!(task.title, "Read ~30m essay");
}

#[test]
fn every_task_list_screen_has_its_tasks_to_pick_from() {
	let state = inbox();
	for screen in [
		Screen::Overdue,
		Screen::Inbox,
		Screen::Today,
		Screen::Triaged,
		Screen::Backlog,
	] {
		assert!(screen.is_task_list());
		let _ = shown(&state, screen);
	}
	assert_eq!(shown(&state, Screen::Inbox).len(), 3);
	assert!(shown(&state, Screen::Calendar).is_empty());
}

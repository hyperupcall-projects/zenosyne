//! A new task in the desktop app, over a database and with Google's answer held
//! back: it is in its list at once, in italics, and turns regular in its place
//! once Google has it.
use super::*;
use crate::app::{Screen, SystemMessage};
use crate::local_poll;
use calendar::operations::{self, TaskSchedule};
use calendar::repository;

/// The app over the test's database, which has synced with Google before.
fn state(screen: Screen) -> State {
	assert!(zenosyne_core::config::isolated());
	let path = task_db::path().unwrap();
	repository::read(&path, &[today()], 0).unwrap();
	let synced = serde_json::json!({
		"fetched_at": crate::clock::now(), "calendars": [], "notice": null,
	});
	rusqlite::Connection::open(&path)
		.unwrap()
		.execute(
			"INSERT OR IGNORE INTO caches VALUES('calendar_sync_state',?1)",
			[synced.to_string()],
		)
		.unwrap();
	let mut state = State::blank();
	state.screen = screen;
	state.calendar.set_day(today(), today());
	state.calendar.restore(Some(path));
	state
}

/// The first thing `task` has to say, without what it does after that, such as
/// a sync with Google.
fn first(task: Task<Message>) -> Message {
	use iced::futures::{StreamExt, executor::block_on};
	use iced_test::runtime::{Action as Runtime, task};
	let mut stream = task::into_stream(task).expect("there is something to do");
	loop {
		match block_on(stream.next()).expect("it says something") {
			Runtime::Output(message) => return message,
			_ => continue,
		}
	}
}

/// Takes up what has been written to the database, as the app does after every
/// write. The read each write asked for was not run here, so it is given up on.
fn poll(state: &mut State) {
	let _ = local_poll::apply(state, None);
	let read = local_poll::start(state);
	let message = first(read);
	assert!(matches!(
		message,
		Message::System(SystemMessage::DatabasePolled(Some(_)))
	));
	let _ = crate::app::update(state, message);
}

/// The titles of `mine` in the order the open list has them, each as often as
/// it is there.
fn listed(state: &State, mine: &[&str]) -> Vec<String> {
	crate::task_bulk::shown(state, state.screen)
		.iter()
		.map(|task| task.title.clone())
		.filter(|title| mine.contains(&title.as_str()))
		.collect()
}

fn details<'a>(state: &'a State, title: &str) -> &'a calendar::Details {
	let mut found = state.calendar.events.iter().filter(|e| e.title == title);
	let event = found.next().expect("it is there");
	assert!(found.next().is_none(), "{title} is there once");
	&event.details
}

/// Adds `title` from the popup, as pressing Add does.
fn add_from_popup(state: &mut State, title: &str) {
	let _ = update(state, Action::NewTask);
	let _ = update(state, Action::Title(title.into()));
	let (settings, task) = prepare_create(state).unwrap();
	let saved = write(&settings, task).map_err(Into::into);
	let _ = update(state, Action::Created(saved));
}

/// Adds `title` from the field over a list, as pressing Enter does.
fn add_from_list(state: &mut State, title: &str) {
	let screen = state.screen;
	let _ = crate::app::update(state, crate::task_bulk::typed(screen, title.into()));
	let settings = state.config.calendar.clone();
	let saved = crate::task_input::add(&settings, crate::task_bulk::quick(state, screen));
	let _ = crate::task_bulk::update(
		state,
		crate::task_bulk::Action::Added(screen, saved.map_err(|error| error.to_string())),
	);
}

/// The life of a new task on `screen`, added with `add`.
fn shows_a_new_task_at_once(screen: Screen, name: &str, add: fn(&mut State, &str)) {
	let titles = ["before", "new", "after"].map(|order| format!("{name} {order}"));
	let mine = titles.each_ref().map(String::as_str);
	let new = mine[1];
	let held = operations::hold(new);
	let mut state = state(screen);
	// A read from before the task is still under way as it is added.
	let early = first(local_poll::start(&mut state));
	for title in mine {
		add(&mut state, title);
		assert!(details(&state, title).sending, "in italics as it is added");
		assert_eq!(listed(&state, &[title]), [title], "and in its list");
	}
	let _ = crate::app::update(&mut state, early);
	assert_eq!(listed(&state, &mine).len(), 3, "the older read hides none");
	poll(&mut state);
	let placed = listed(&state, &mine);
	assert_eq!(placed.len(), 3);
	assert!(details(&state, new).sending, "for as long as Google takes");
	assert!(!details(&state, mine[0]).unconfirmed());

	assert_eq!(held.answer(Ok(())), 1, "all of it is one write");
	poll(&mut state);
	assert!(
		!details(&state, new).unconfirmed(),
		"regular once confirmed"
	);
	assert_eq!(listed(&state, &mine), placed, "in the same place, once");

	// One that can't be sent stays, still in italics.
	let failing = format!("{name} failing");
	let held = operations::hold(&failing);
	add(&mut state, &failing);
	assert_eq!(held.answer(Err("offline")), 1);
	poll(&mut state);
	assert_eq!(listed(&state, &[&failing]), [failing.as_str()]);
	assert!(details(&state, &failing).unsynced);
	assert!(!details(&state, &failing).sending, "and can be changed");
}

#[test]
fn a_task_added_in_the_popup_is_in_the_inbox_at_once() {
	shows_a_new_task_at_once(Screen::Inbox, "Popup", add_from_popup);
}

#[test]
fn a_task_added_over_a_list_is_in_it_at_once() {
	shows_a_new_task_at_once(Screen::Inbox, "Field", add_from_list);
}

#[test]
fn a_task_for_today_is_in_todays_list_at_once() {
	shows_a_new_task_at_once(Screen::Today, "Today", |state, title| {
		let settings = state.config.calendar.clone();
		let schedule = TaskSchedule {
			due: Some(today()),
			..Default::default()
		};
		let saved =
			operations::create_task_with_schedule(&settings, title, "", None, schedule).unwrap();
		let _ = update(state, Action::Created(Ok(saved)));
	});
}

#[test]
fn a_task_with_a_time_and_a_repeat_is_recorded_whole() {
	let title = "Water the ferns";
	let held = operations::hold(title);
	let start = calendar::at_clock(today(), 10, 0);
	let task = NewTask {
		title: title.into(),
		deadline: None,
		due: Some(today()),
		source: None,
		event: Some(Event::new(
			"new",
			String::new(),
			title,
			start,
			start + Duration::minutes(45),
		)),
		repeat: Some(crate::recurrence::Rule::weekly(today())),
	};
	let saved = write(&Default::default(), task).unwrap();
	assert_eq!((saved.start, saved.all_day), (start, false));
	assert_eq!(saved.end, start + Duration::minutes(45));
	assert!(!saved.details.recurrence.is_empty());
	assert_eq!(held.answer(Ok(())), 1, "never half made in between");
}

#[test]
fn a_typed_link_is_added_at_once_and_named_afterwards() {
	let link = "https://github.com/example/project/issues/1";
	let mut state = state(Screen::Inbox);
	let mut draft = Draft::default();
	draft.title = link.into();
	let settings = state.config.calendar.clone();
	// Nothing is read from the network for it to be there.
	let saved = write(&settings, validate(&draft).unwrap()).unwrap();
	assert_eq!(saved.title, link);
	let _ = update(&mut state, Action::Created(Ok(saved.clone())));
	assert_eq!(listed(&state, &[link]), [link]);

	// A page that can't be read leaves the task as it is.
	assert!(rename_link(&settings, &saved.id, link, || Err("offline".into())).is_err());
	poll(&mut state);
	assert_eq!(listed(&state, &[link]), [link]);

	let name = "Crash when opening a file";
	let named = rename_link(&settings, &saved.id, link, || Ok(name.into()));
	assert_eq!(named.as_ref().unwrap().as_ref().unwrap().id, saved.id);
	let _ = update(&mut state, Action::Named(named));
	assert_eq!(
		listed(&state, &[link, name]),
		[name],
		"renamed, not doubled"
	);

	// What the user has named it since is left alone.
	let late = rename_link(&settings, &saved.id, link, || Ok("Too late".into()));
	assert!(late.unwrap().is_none());
}

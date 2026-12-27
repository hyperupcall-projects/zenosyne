//! Pick up database changes made by Google sync, write workers and other devices.
//! A worker checks revision counters and rereads the selected calendar range
//! through the shared repository. The UI installs that snapshot directly.
//! Reads overtaken by navigation or another local write are retried.

use std::path::PathBuf;

use iced::Task;
use zenosyne_core::calendar::repository;
use zenosyne_core::local_changes::Counters;

use crate::app::{Message, State, SystemMessage};
use crate::blocking;

/// What the poll has already applied, and whether a read is in flight.
#[derive(Debug, Default)]
pub struct Poll {
	in_flight: bool,
	/// The counters each part was last read at. `None` until the first read,
	/// so everything is read once at start.
	calendar: Option<i64>,
	habits: Option<i64>,
	alarms: Option<i64>,
	clock: Option<i64>,
	/// See [`good_days_counter`].
	good_days: Option<i64>,
	/// The notes directory's [`zenosyne_core::notes::fingerprint`].
	notes: Option<u64>,
	/// Read the local edits again even though their counter has not moved,
	/// because this process just wrote some and wants them shown at once.
	force_calendar: bool,
}

/// One poll's reads. Each part is `None` when it was not reread.
#[derive(Debug, Clone)]
pub struct Polled {
	counters: Counters,
	alarms: Option<Result<zenosyne_core::alarms::Snapshot, String>>,
	alarms_before: Vec<crate::alarms::Alarm>,
	clock: Option<Result<zenosyne_core::timekeeping::Library, String>>,
	/// The clock as it was when the read started.
	clock_before: zenosyne_core::timekeeping::Library,
	calendar: Option<Result<repository::Read, String>>,
	calendar_dates: Vec<chrono::NaiveDate>,
	habits: Option<Result<Option<zenosyne_core::habits::Library>, String>>,
	/// The habits' and notes' local revisions when the read started.
	habits_revision: u64,
	notes_revision: u64,
	notes: Option<Result<zenosyne_core::notes::Library, String>>,
	notes_fingerprint: u64,
	/// What the days around today have of workouts, and of goals reached.
	good_days: Option<Result<Vec<chrono::NaiveDate>, String>>,
	/// Local edits database sync has not sent yet.
	database_unsent: usize,
}

/// How soon after one write the next is told of.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

/// Tells each time any process, also this one, has written to the database.
pub fn written() -> iced::Subscription<()> {
	iced::Subscription::run(writes)
}

fn writes() -> impl iced::futures::Stream<Item = ()> {
	iced::stream::channel(1, async move |mut output| {
		use iced::futures::{SinkExt, StreamExt};
		let Some(database) = zenosyne_core::task_db::path() else {
			return;
		};
		let (sender, mut receiver) = iced::futures::channel::mpsc::unbounded();
		let watching = std::thread::Builder::new()
			.name("zenosyne-database-watch".into())
			.spawn(move || {
				let mut watch = zenosyne_core::local_changes::Watch::new(&database);
				while !sender.is_closed() {
					if watch.wait(std::time::Duration::from_secs(5)) {
						let _ = sender.unbounded_send(());
						std::thread::sleep(PAUSE);
					}
				}
			});
		if let Err(error) = watching {
			log::warn!("could not watch the database: {error}");
			return;
		}
		while let Some(()) = receiver.next().await {
			if output.send(()).await.is_err() {
				break;
			}
		}
	})
}

/// Starts a poll unless one is already running.
pub fn start(state: &mut State) -> Task<Message> {
	if state.poll.in_flight {
		return Task::none();
	}
	let Some(database) = zenosyne_core::task_db::path() else {
		return Task::none();
	};
	let calendar_path: Option<PathBuf> = state.calendar.local_database().map(Into::into);
	let habits_path = state.habits.path().map(PathBuf::from);
	let notes_path = state
		.notes
		.directory()
		.filter(|_| state.notes.accepts_shared())
		.map(PathBuf::from);
	let previous = (state.poll.calendar, state.poll.habits, state.poll.notes);
	let previous_alarms = state.poll.alarms;
	let previous_clock = state.poll.clock;
	let previous_good_days = state.poll.good_days;
	let clock_path = state.timekeeping.path().map(PathBuf::from);
	let clock_before = state.timekeeping.library.clone();
	let calendar_dates = state.calendar.loaded_days();
	let hour = state.calendar.day_end_hour();
	let alarms_before = state.alarms.items().to_vec();
	let force_calendar = std::mem::take(&mut state.poll.force_calendar);
	let habits_revision = state.habits.revision();
	let notes_revision = state.notes.revision();
	state.poll.in_flight = true;

	blocking::run(move || {
		let counters = match zenosyne_core::local_changes::read(&database) {
			Ok(counters) => counters,
			Err(error) => {
				log::warn!("could not read local changes: {error}");
				return None;
			}
		};
		let (calendar, habits, notes) = previous;
		let moved = |seen: Option<i64>, now: i64| seen != Some(now);
		let notes_fingerprint = notes_path
			.as_deref()
			.map_or(0, zenosyne_core::notes::fingerprint);
		Some(Polled {
			counters,
			alarms: moved(previous_alarms, counters.alarms)
				.then(|| zenosyne_core::alarms::poll(&database).map_err(|e| e.to_string())),
			alarms_before,
			clock: clock_path
				.filter(|_| moved(previous_clock, counters.clock))
				.map(|path| zenosyne_core::timekeeping::read(&path).map_err(|e| e.to_string())),
			clock_before,
			calendar: calendar_path
				.filter(|_| force_calendar || moved(calendar, counters.calendar))
				.map(|path| repository::read(&path, &calendar_dates, hour)),
			calendar_dates,
			habits: habits_path
				.filter(|_| moved(habits, counters.habits))
				.map(|path| zenosyne_core::habits::store::read(&path)),
			habits_revision,
			notes_revision,
			notes: notes_path
				.filter(|_| notes != Some(notes_fingerprint))
				.map(|path| {
					zenosyne_core::notes::Library::read(&path).map_err(|error| error.to_string())
				}),
			notes_fingerprint,
			good_days: moved(previous_good_days, good_days_counter(&counters))
				.then(|| good_days(&database)),
			database_unsent: zenosyne_core::database_sync::unsent_edits(),
		})
	})
	.map(|polled| Message::System(SystemMessage::DatabasePolled(polled.map(Box::new))))
}

/// Moves whenever [`good_days`] may have changed. Both only ever go up.
fn good_days_counter(counters: &Counters) -> i64 {
	counters.fitness + counters.food
}

/// The days around today, once for each workout and for each step goal and
/// water goal reached. The Life tree grows with them. No later day needs a read of its own: they are only
/// ever there after a write, which moves the counter.
fn good_days(database: &std::path::Path) -> Result<Vec<chrono::NaiveDate>, String> {
	let today = crate::clock::now().date_naive();
	// The desktop has no page for workouts or food, and so not their settings
	// either.
	let shared: zenosyne_core::config::Config = zenosyne_core::settings::load(database, |_| {})
		.map_err(|error| error.to_string())?
		.value;
	let (from, to) = (
		today - chrono::Duration::days(1),
		today + chrono::Duration::days(1),
	);
	let mut days = zenosyne_core::fitness::Store::at(database).good_days(
		from,
		to,
		shared.fitness.step_goal,
	)?;
	if !shared.food.hide_water {
		let store = zenosyne_core::food::Store::at(database);
		days.extend(store.watered_days(from, to, shared.food.water_goal())?);
	}
	Ok(days)
}

/// Applies a finished poll on the UI thread. Touches no files.
pub fn apply(state: &mut State, polled: Option<Box<Polled>>) -> Task<Message> {
	state.poll.in_flight = false;
	let Some(polled) = polled else {
		return Task::none();
	};
	let Polled {
		counters,
		alarms,
		alarms_before,
		clock,
		clock_before,
		calendar,
		calendar_dates,
		habits,
		habits_revision,
		notes_revision,
		notes,
		notes_fingerprint,
		good_days,
		database_unsent,
	} = *polled;
	state.database_unsent = database_unsent;
	state.activity.pull_database_log();
	// A write Google refused has had its local copy dropped; fetch what
	// Google has so the item shows that again.
	let refused = if state.activity.pull_google_log() {
		Task::done(Message::Calendar(
			crate::app::CalendarMessage::CalendarSyncRequested,
		))
	} else {
		Task::none()
	};

	match calendar {
		Some(Ok(read))
			if !state.poll.force_calendar && state.calendar.loaded_days() == calendar_dates =>
		{
			state.calendar.install(read, &calendar_dates);
			state.poll.calendar = Some(counters.calendar);
		}
		Some(Err(error)) => log::warn!("Could not read calendar: {error}"),
		_ => {}
	}

	if state.alarms.accepts_shared() && state.alarms.items() == alarms_before {
		match alarms {
			Some(Ok(snapshot)) => {
				if let Some(path) = zenosyne_core::task_db::path() {
					snapshot.observe(&path);
				}
				state.alarms.adopt_shared(snapshot.library.alarms);
				state.poll.alarms = Some(counters.alarms);
			}
			Some(Err(error)) => log::warn!("could not reload alarms: {error}"),
			None => {}
		}
	}

	// The side panel and the dock both keep the clock; an edit here since
	// the read started waits for the next tick.
	if state.timekeeping.accepts_shared() && state.timekeeping.library == clock_before {
		match clock {
			Some(Ok(library)) => {
				state.timekeeping.adopt_shared(library);
				state.poll.clock = Some(counters.clock);
			}
			Some(Err(error)) => log::warn!("could not reload the clock: {error}"),
			None => {}
		}
	}

	match habits {
		// A habit changed here since the read started, or is still being
		// saved: the read may predate it, so it waits for the next tick.
		Some(_) if state.habits.revision() != habits_revision || state.habits.saving() => {}
		Some(Ok(library)) => {
			if let Some(library) = library {
				state.habits.adopt_shared(library);
			}
			state.poll.habits = Some(counters.habits);
		}
		Some(Err(error)) => log::warn!("could not reload habits: {error}"),
		None => {}
	}

	match notes {
		Some(_) if !state.notes.accepts_shared() || state.notes.revision() != notes_revision => {}
		Some(Ok(library)) => {
			state.notes.adopt_shared(library);
			state.poll.notes = Some(notes_fingerprint);
		}
		Some(Err(error)) => log::warn!("could not reload notes: {error}"),
		None => {}
	}
	match good_days {
		Some(Ok(days)) => {
			state.motion.set_good_days(days);
			state.poll.good_days = Some(good_days_counter(&counters));
		}
		Some(Err(error)) => log::warn!("could not read the good days: {error}"),
		None => {}
	}
	let measured = Task::batch([
		crate::metrics::refresh(state, counters.metrics),
		crate::dashboards::refresh(state, counters),
	]);
	// A write asked for its edits while this read was already under way.
	if state.poll.force_calendar {
		return Task::batch([refused, measured, start(state)]);
	}
	Task::batch([refused, measured])
}

/// Shows this process's own local edits straight away, rather than at the
/// next tick.
pub fn refresh_calendar(state: &mut State) -> Task<Message> {
	state.poll.force_calendar = true;
	start(state)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn polled(state: &State, habits: zenosyne_core::habits::Library, revision: u64) -> Box<Polled> {
		Box::new(Polled {
			counters: Counters {
				habits: 7,
				..Default::default()
			},
			alarms: None,
			alarms_before: state.alarms.items().to_vec(),
			clock: None,
			clock_before: state.timekeeping.library.clone(),
			calendar: None,
			calendar_dates: state.calendar.loaded_days(),
			habits: Some(Ok(Some(habits))),
			habits_revision: revision,
			notes_revision: state.notes.revision(),
			notes: None,
			notes_fingerprint: 0,
			good_days: None,
			database_unsent: 0,
		})
	}

	fn renamed(state: &State) -> zenosyne_core::habits::Library {
		let mut library = state.habits.library.clone();
		library.score_bucket = match library.score_bucket {
			zenosyne_core::habits::Bucket::Day => zenosyne_core::habits::Bucket::Week,
			_ => zenosyne_core::habits::Bucket::Day,
		};
		library
	}

	#[test]
	fn a_read_from_before_a_local_change_is_dropped_and_read_again() {
		let mut state = State::blank();
		let read_at = state.habits.revision();
		let remote = renamed(&state);
		// The user changes a habit while the read is in flight, and the save
		// even finishes before the read arrives.
		state.habits.begin_save_for_test();
		let _ = crate::habits::update(&mut state, crate::habits::Action::Persisted(Ok(())));
		assert!(!state.habits.saving());
		let local = state.habits.library.clone();
		state.poll.in_flight = true;
		let read = polled(&state, remote.clone(), read_at);
		let _ = apply(&mut state, Some(read));
		assert!(!state.poll.in_flight);
		assert_eq!(state.habits.library, local, "the newer local change stays");
		assert_eq!(state.poll.habits, None, "so the next tick reads again");
	}

	#[test]
	fn a_current_read_is_applied_and_remembered() {
		let mut state = State::blank();
		let remote = renamed(&state);
		let revision = state.habits.revision();
		let read = polled(&state, remote.clone(), revision);
		let _ = apply(&mut state, Some(read));
		assert_eq!(state.habits.library, remote);
		assert_eq!(state.poll.habits, Some(7));
	}

	#[test]
	fn the_good_days_around_today_are_read() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("zenosyne.sqlite3");
		let store = zenosyne_core::fitness::Store::at(&path);
		for days in [0, 9] {
			let start = zenosyne_core::clock::utc_now() - chrono::Duration::days(days);
			let ride = zenosyne_core::fitness::Workout::new(
				"cycling",
				start,
				chrono::Duration::minutes(30),
			);
			store.put(&ride, None).unwrap();
		}
		let today = crate::clock::now().date_naive();
		assert_eq!(good_days(&path), Ok(vec![today]));
		// A phone's steps, with the goal as it is to begin with.
		let walked = zenosyne_core::fitness::steps::StepDay {
			steps: 10_000,
			..zenosyne_core::fitness::steps::StepDay::new(today)
		};
		store.put_steps("a phone", &[walked]).unwrap();
		assert_eq!(good_days(&path), Ok(vec![today, today]));
		// And enough water, a little at a time.
		let food = zenosyne_core::food::Store::at(&path);
		for (glasses, days) in [(2, 2), (6, 3)] {
			for _ in 0..glasses {
				let (date, time) = zenosyne_core::food::store::now();
				let glass = zenosyne_core::food::Drink {
					id: zenosyne_core::food::new_id(),
					date,
					time,
					ml: 250.0,
				};
				food.put_drink(&glass).unwrap();
			}
			assert_eq!(good_days(&path).unwrap().len(), days);
		}
	}

	#[test]
	fn a_failed_read_still_lets_the_next_tick_start() {
		let mut state = State::blank();
		state.poll.in_flight = true;
		let _ = apply(&mut state, None);
		assert!(!state.poll.in_flight);
	}
}

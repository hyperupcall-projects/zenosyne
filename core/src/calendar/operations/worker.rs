//! The thread that sends writes one at a time, and brings time blocks back in step
//! once it is done.

use super::*;

/// Writes recorded by this process and not yet answered, per database and
/// item. An item's mark is only cleared when its last write is answered.
static IN_FLIGHT: Mutex<Option<HashMap<(PathBuf, String), usize>>> = Mutex::new(None);

pub(super) fn begin(path: &Path, entity: &str) {
	if let Ok(mut map) = IN_FLIGHT.lock() {
		*map.get_or_insert_with(HashMap::new)
			.entry((path.to_owned(), entity.to_owned()))
			.or_default() += 1;
	}
}

/// Counts one write for `entity` as answered. True when it was the last.
pub(super) fn end(path: &Path, entity: &str) -> bool {
	let Ok(mut map) = IN_FLIGHT.lock() else {
		return true;
	};
	let map = map.get_or_insert_with(HashMap::new);
	let key = (path.to_owned(), entity.to_owned());
	match map.get_mut(&key) {
		Some(count) if *count > 1 => {
			*count -= 1;
			false
		}
		_ => {
			map.remove(&key);
			true
		}
	}
}

/// Whether a write for `entity` is still waiting on Google.
pub(super) fn in_flight(path: &Path, entity: &str) -> bool {
	IN_FLIGHT.lock().is_ok_and(|map| {
		map.as_ref()
			.is_some_and(|map| map.contains_key(&(path.to_owned(), entity.to_owned())))
	})
}

/// How many writes this process is still waiting on Google for.
pub fn sending() -> usize {
	IN_FLIGHT
		.lock()
		.ok()
		.and_then(|map| map.as_ref().map(|map| map.values().sum()))
		.unwrap_or(0)
}

/// What the worker thread is asked to do.
pub(super) enum Work {
	Write(Box<Write>),
	/// Bring time blocks back in step with Google once the writes are sent.
	Reconcile,
}

/// The thread that sends this process's writes, one at a time and in the
/// order they were made, so an edit cannot overtake its item's creation.
/// Once it has sent everything it was given, and a write touched the app's
/// calendar or a sync asked for it, it brings time blocks back in step (see
/// [`crate::timeblocking::reconcile`]).
pub(super) struct Worker(Mutex<mpsc::Sender<Work>>);

impl Worker {
	pub(super) fn send(&self, work: Work) {
		let sent = self.0.lock().is_ok_and(|sender| sender.send(work).is_ok());
		if !sent {
			log_write("Could not hand a write to the Google worker".into(), true);
		}
	}
}

/// Where a caller waiting on a write is told Google's answer.
pub(super) type WriteResult = Result<Option<Mapping>, google::GoogleError>;

pub(super) type Answer = mpsc::Sender<WriteResult>;

/// For an answer to a whole series, takes the caller's wait out of `write`,
/// handing back where its answer will arrive instead: Google's reply holds
/// only the series' master, so the caller is told only once the occurrences
/// are fetched again and unlocked, and shows the answer on all of them at once.
pub(super) fn deferred_answer(write: &mut Write) -> Option<(Answer, mpsc::Receiver<WriteResult>)> {
	if !matches!(
		write.job,
		Job::Reply {
			series: Some(_),
			..
		}
	) {
		return None;
	}
	let done = write.done.take()?;
	let (sender, answer) = mpsc::channel();
	write.done = Some(sender);
	Some((done, answer))
}

pub(super) fn worker(path: &Path) -> &'static Worker {
	static WORKER: OnceLock<Worker> = OnceLock::new();
	WORKER.get_or_init(|| {
		let (sender, receiver) = mpsc::channel::<Work>();
		let path = path.to_owned();
		std::thread::spawn(move || {
			let mut stale = false;
			// Rows whose series edits are settled once this batch is done.
			let mut settling: Vec<String> = Vec::new();
			// Callers told Google's answer only once the series their write
			// changed is back and unlocked (see `deferred_answer`).
			let mut deferred: Vec<(Answer, WriteResult)> = Vec::new();
			while let Ok(mut work) = receiver.recv() {
				loop {
					match work {
						Work::Write(mut write) => {
							let waiting = deferred_answer(&mut write);
							let app = crate::config::Config::load().calendar.app_calendar;
							stale |= touches_blocks(&write.job, app.as_deref());
							let entity = write.entity.clone();
							if !settling.contains(&entity) {
								settling.push(entity.clone());
							}
							crate::calendar::series::take_noted();
							let local_id = columns(&write.entity).1.to_owned();
							let result = send_in(&path, *write, |job| {
								let settings = crate::config::Config::load().calendar;
								execute(
									&GoogleClient::from_settings(&settings),
									&settings,
									job,
									&local_id,
								)
							});
							if let Err(error) = result {
								log_write(
									format!("Could not record a Google answer: {error}"),
									true,
								);
							}
							// A write that changed a whole series has been
							// acknowledged by now, so a fetch from here on
							// shows it on every day.
							crate::calendar::series::refresh(
								&path,
								&entity,
								crate::calendar::series::take_noted(),
							);
							if let Some((done, answer)) = waiting {
								let answer = answer.try_recv().unwrap_or_else(|_| {
									Err("The Google worker stopped before answering".into())
								});
								deferred.push((done, answer));
							}
						}
						Work::Reconcile => stale = true,
					}
					match receiver.try_recv() {
						Ok(next) => work = next,
						Err(_) => break,
					}
				}
				if std::mem::take(&mut stale) {
					reconcile_blocks(&path);
				}
				// Only now are the series these writes changed back from
				// Google, along with the tasks repeating with a block moved
				// with it (by the reconcile above), so what they locked is
				// unlocked showing what they should.
				for entity in settling.drain(..) {
					if let Err(error) = settle_series(&path, &entity) {
						log::warn!("could not unlock a series edit: {error}");
					}
				}
				for (done, answer) in deferred.drain(..) {
					// The caller may have stopped waiting; nothing is lost.
					let _ = done.send(answer);
				}
			}
		});
		Worker(Mutex::new(sender))
	})
}

/// Whether a write can leave time blocks out of step: anything on the app's
/// calendar (`app`), where blocks and the tasks repeating with them live,
/// and any task edit.
fn touches_blocks(job: &Job, app: Option<&str>) -> bool {
	let on_app = |calendar: &str| app == Some(calendar);
	match job {
		Job::Edit { original, .. } => on_app(&original.calendar_id),
		Job::Time { calendar, .. }
		| Job::Delete { calendar, .. }
		| Job::Create { calendar, .. } => on_app(calendar),
		Job::TaskEdit { .. }
		| Job::CreateCalendarTask { .. }
		| Job::NewTask { .. }
		| Job::DeleteTask { .. } => true,
		Job::Location { .. }
		| Job::Status { .. }
		| Job::Sleep { .. }
		| Job::HabitCompleted { .. }
		| Job::Reply { .. }
		| Job::CreateHabit { .. }
		| Job::CreateTask { .. } => false,
	}
}

/// When a sync last asked for time blocks to be brought in step, so a fast
/// sync interval does not reconcile every time.
static LAST_REQUEST: Mutex<Option<DateTime<Local>>> = Mutex::new(None);

/// Asks the worker to bring time blocks back in step with Google, as after a
/// sync, which may have brought changes made elsewhere. At most every few
/// minutes; writes from this app always do it.
pub fn request_reconcile() {
	if crate::config::isolated() {
		return;
	}
	let now = crate::clock::now();
	{
		let Ok(mut last) = LAST_REQUEST.lock() else {
			return;
		};
		if last.is_some_and(|last| now - last < chrono::Duration::minutes(5)) {
			return;
		}
		*last = Some(now);
	}
	if let Some(path) = task_db::path() {
		worker(&path).send(Work::Reconcile);
	}
}

/// Brings the app calendar's time blocks back in step with Google from
/// today on, then fetches the series it changed again for the caches.
/// Failure only means waiting for the next try, so it is logged.
fn reconcile_blocks(path: &Path) {
	let settings = crate::config::Config::load().calendar;
	let Some(calendar) = settings.app_calendar.clone() else {
		return;
	};
	let hour = settings.day_start_hour();
	let today = day_at(crate::clock::now(), hour);
	let first = at_clock(today, hour, 0);
	let last = first + chrono::Duration::days(RECONCILE_DAYS);
	let token = match GoogleClient::from_settings(&settings).access_token() {
		Ok(token) => token,
		Err(error) => {
			log::warn!("time blocks not reconciled: {error}");
			return;
		}
	};
	let mut remote = api::block_sync::GoogleRemote::new(token, &settings, &calendar);
	let result =
		crate::timeblocking::reconcile::reconcile(&mut remote, &calendar, first, last, hour, today);
	match result {
		Ok(fixes) if fixes.is_empty() => {}
		Ok(fixes) => log_write(
			format!("Kept {} time block change(s) in step", fixes.len()),
			false,
		),
		Err(error) => log_write(format!("Could not keep time blocks in step: {error}"), true),
	}
	let changed: Vec<crate::calendar::series::SeriesRef> = remote
		.changed
		.iter()
		.map(|id| crate::calendar::series::SeriesRef {
			calendar: calendar.clone(),
			id: id.clone(),
			calendars: vec![calendar.clone()],
		})
		.collect();
	crate::calendar::series::refresh(path, "", changed);
}

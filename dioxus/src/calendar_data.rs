//! One database-first loader shared by Do, Plan and agenda sheets. A navigation
//! reads covered dates; a refresh generation catches up with Google's change
//! stream once, even when several mounted views request that generation.

use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::calendar::google::GoogleError;
use zenosyne_core::calendar::{Snapshot, repository, sleep};
use zenosyne_core::config::CalendarSettings;
use zenosyne_core::outage::Outage;

#[derive(Clone, Default)]
pub struct Loader {
	refresh: Arc<Mutex<Refresh>>,
	/// Stands in for Google in tests.
	#[cfg(test)]
	google: Option<Google>,
}

#[cfg(test)]
type Google = Arc<dyn Fn(&[NaiveDate]) -> Result<Snapshot, LoadError> + Send + Sync>;

#[derive(Clone, Copy)]
pub struct Changes(pub Signal<u64>);

/// Google out of reach of the calendar's refreshes, shared by every view
/// that loads the calendar, the footer that says Retrying..., and the timer
/// that tries again.
#[derive(Clone, Copy)]
pub struct GoogleOutage(pub Signal<Outage>);

/// A calendar load that failed, and whether to say so.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadError {
	pub message: String,
	/// Google could not be reached, and not for long: most often the network
	/// is not back yet. The footer says Retrying... and another try is on its
	/// way, so the views leave it unsaid.
	pub quiet: bool,
}

impl LoadError {
	/// The message to show, unless the failure is a quiet one.
	pub fn shown(&self) -> Option<String> {
		(!self.quiet).then(|| self.message.clone())
	}
}

impl std::fmt::Display for LoadError {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.message)
	}
}

impl From<String> for LoadError {
	fn from(message: String) -> Self {
		Self {
			message,
			quiet: false,
		}
	}
}

impl From<&str> for LoadError {
	fn from(message: &str) -> Self {
		message.to_owned().into()
	}
}

impl From<GoogleError> for LoadError {
	fn from(error: GoogleError) -> Self {
		Self {
			message: error.to_string(),
			quiet: error.is_transient(),
		}
	}
}

/// Answers to invitations on their way to Google, shared by the sheet that
/// sends them and the views that draw the events.
#[derive(Clone, Copy)]
pub struct Replies(pub Signal<Vec<zenosyne_core::calendar::meeting::PendingReply>>);

/// How an event is drawn given the answers on their way: whether it is an
/// invitation waiting for an answer, and whether it is locked. An answer on its
/// way leaves the event looking as it did, locked, until Google takes it.
/// Not a hook, so any view can ask it while drawing.
pub fn reply_look(event: &zenosyne_core::calendar::Event) -> (bool, bool) {
	let pending = try_consume_context::<Replies>().and_then(|Replies(replies)| {
		replies
			.read()
			.iter()
			.find(|reply| reply.covers(event))
			.map(|reply| reply.was_waiting)
	});
	match pending {
		Some(was_waiting) => (was_waiting, true),
		None => (event.details.attendance.awaits_reply(), false),
	}
}

#[cfg(test)]
impl Loader {
	/// A loader that asks `google` rather than Google.
	pub fn asking(
		google: impl Fn(&[NaiveDate]) -> Result<Snapshot, LoadError> + Send + Sync + 'static,
	) -> Self {
		Self {
			google: Some(Arc::new(google)),
			..Self::default()
		}
	}
}

#[derive(Default)]
struct Refresh {
	completed: Option<(u32, CalendarSettings)>,
}

impl Loader {
	fn load(
		&self,
		dates: &[NaiveDate],
		settings: &CalendarSettings,
		revision: u32,
	) -> Result<(Snapshot, bool), LoadError> {
		let path = zenosyne_core::task_db::path().ok_or("Cannot locate the local database")?;
		#[cfg(test)]
		if let Some(google) = &self.google {
			return self.load_with(&path, dates, settings, revision, || google(dates));
		}
		self.load_with(&path, dates, settings, revision, || {
			if !crate::day::signed_in() {
				return Err(
					"Not connected to Google Calendar. Connect an account to load your day.".into(),
				);
			}
			sleep::sync(settings, dates[0], dates).map_err(Into::into)
		})
	}

	fn load_with(
		&self,
		path: &Path,
		dates: &[NaiveDate],
		settings: &CalendarSettings,
		revision: u32,
		fetch: impl FnOnce() -> Result<Snapshot, LoadError>,
	) -> Result<(Snapshot, bool), LoadError> {
		// Hold the lock through persistence, so a request from another view
		// observes both the new records and the completed refresh generation.
		let mut refresh = self
			.refresh
			.lock()
			.map_err(|_| "The calendar worker stopped")?;
		let cached = repository::read(path, dates, settings.day_start_hour());
		let forced = match &refresh.completed {
			Some((seen, previous)) => *seen != revision || previous != settings,
			None => revision != 0,
		};
		let due = cached.as_ref().map_or(true, |read| {
			!read.complete(dates)
				|| (zenosyne_core::clock::now() - read.snapshot.fetched_at)
					.to_std()
					.is_ok_and(|elapsed| elapsed >= CalendarSettings::REFRESH_EVERY)
		});
		if !forced && !due {
			refresh.completed = Some((revision, settings.clone()));
			return Ok((cached?.snapshot, false));
		}

		let snapshot = fetch()?;
		refresh.completed = Some((revision, settings.clone()));
		Ok((snapshot, true))
	}
}

/// What a view shows for `dates`: what was last loaded, or the copy read from
/// the database since then if that is newer. A load keeps its last result
/// until the next one has been to Google and back, so going by it alone would
/// hide what was added here for as long as Google takes.
pub fn newest<'a>(
	loaded: Option<&'a Result<(Vec<NaiveDate>, Snapshot), LoadError>>,
	disk: Option<&'a (Vec<NaiveDate>, Snapshot)>,
	dates: &[NaiveDate],
) -> Option<&'a Snapshot> {
	let of =
		|(wanted, snapshot): &'a (Vec<NaiveDate>, Snapshot)| (wanted == dates).then_some(snapshot);
	let loaded = loaded.and_then(|loaded| loaded.as_ref().ok()).and_then(of);
	let disk = disk.and_then(of);
	match (loaded, disk) {
		(Some(loaded), Some(disk)) if disk.revision > loaded.revision => Some(disk),
		(loaded, disk) => loaded.or(disk),
	}
}

pub type CachedView = Signal<Option<(Vec<NaiveDate>, Snapshot)>>;
pub type CalendarResource = Resource<Result<(Vec<NaiveDate>, Snapshot), LoadError>>;

/// Read the local events on either side of the view ahead of a swipe. The
/// regular loader still owns network sync for the dates the user has opened.
pub fn use_swipe_cache(
	dates: Vec<NaiveDate>,
	hour: u32,
	revision: Signal<u32>,
) -> Resource<Option<(Vec<NaiveDate>, Snapshot)>> {
	let Changes(changes) = use_context::<Changes>();
	use_resource(use_reactive!(|(dates, hour)| {
		revision();
		changes();
		async move {
			if dates.is_empty() {
				return None;
			}
			crate::editor::worker(move || {
				let path =
					zenosyne_core::task_db::path().ok_or("Cannot locate the local database")?;
				let snapshot = repository::read(&path, &dates, hour)?.snapshot;
				Ok((dates, snapshot))
			})
			.await
			.ok()
		}
	}))
}

/// A swipe can land before the regular loader has read the new selection.
pub fn swipe_snapshot<'a>(
	cache: Option<&'a (Vec<NaiveDate>, Snapshot)>,
	dates: &[NaiveDate],
) -> Option<&'a Snapshot> {
	cache
		.filter(|(cached, _)| dates.iter().all(|date| cached.binary_search(date).is_ok()))
		.map(|(_, snapshot)| snapshot)
}

/// Publish the disk copy before waiting for the network. Retain it through a
/// refresh failure, and key it by the requested dates to prevent stale headings.
pub fn use_calendar(
	dates: Vec<NaiveDate>,
	settings: CalendarSettings,
	revision: Signal<u32>,
	active: bool,
) -> (CalendarResource, CachedView) {
	let loader = use_context::<Loader>();
	let Changes(mut changes) = use_context::<Changes>();
	let GoogleOutage(outage) = use_context::<GoogleOutage>();
	let mut cached = use_signal(|| None);
	let loaded = use_resource(use_reactive!(|(dates, settings, active)| {
		let revision = revision();
		let _ = changes();
		let loader = loader.clone();
		async move {
			let imported = settings.invisible_imported;
			let wanted = dates.clone();
			let options = settings.clone();
			let saved = crate::editor::worker(move || {
				let path =
					zenosyne_core::task_db::path().ok_or("Cannot locate the local database")?;
				repository::read(&path, &wanted, options.day_start_hour()).map(|read| read.snapshot)
			})
			.await;
			if let Ok(snapshot) = &saved {
				cached.set(Some((dates.clone(), snapshot.clone())));
			}
			if !active {
				return saved
					.map(|snapshot| (dates, snapshot))
					.map_err(LoadError::from);
			}

			let wanted = dates.clone();
			let loaded =
				crate::editor::worker(move || Ok(loader.load(&wanted, &settings, revision)))
					.await
					.map_err(LoadError::from)
					.and_then(|loaded| loaded);
			let (snapshot, fetched) = follow_outage(outage, loaded, zenosyne_core::clock::now())?;
			if fetched {
				let next = *changes.peek() + 1;
				changes.set(next);
				// Once the Invisible calendar has been fetched, it is copied
				// into timetables, once. The settings poll brings them in.
				if !imported {
					let today = zenosyne_core::clock::now().date_naive();
					let copied = crate::editor::worker(move || {
						let path = zenosyne_core::task_db::path()
							.ok_or("Cannot locate the local database")?;
						zenosyne_core::timetables::import_invisible_calendar(&path, today)
							.map_err(|error| error.to_string())
					})
					.await;
					if let Err(error) = copied {
						log::warn!(
							"could not copy the Invisible calendar into timetables: {error}"
						);
					}
				}
			}
			Ok((dates, snapshot))
		}
	}));
	(loaded, cached)
}

/// Notes in `outage` what a load says about reaching Google. A quiet failure
/// stops being quiet once Google has been out of reach for long.
fn follow_outage<T>(
	mut outage: Signal<Outage>,
	loaded: Result<(T, bool), LoadError>,
	now: chrono::DateTime<chrono::Local>,
) -> Result<(T, bool), LoadError> {
	match loaded {
		Err(mut error) if error.quiet => {
			outage.write().failed(now);
			error.quiet = !outage.peek().reportable(now);
			Err(error)
		}
		// Only a fetch reached Google; a cached read says nothing about it.
		Ok((_, false)) => loaded,
		// Google answered, or the failure was not a connection's.
		_ => {
			if outage.peek().ongoing() {
				outage.write().recovered();
			}
			loaded
		}
	}
}

/// Leaves the database as a sync of `dates` does.
#[cfg(test)]
pub fn record_sync(path: &Path, snapshot: &Snapshot, dates: &[NaiveDate]) {
	use zenosyne_core::calendar::at_clock;
	repository::read(path, dates, 0).unwrap();
	let mut db = rusqlite::Connection::open(path).unwrap();
	db.busy_timeout(std::time::Duration::from_secs(10)).unwrap();
	let tx = db
		.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
		.unwrap();
	tx.execute(
		"INSERT OR REPLACE INTO caches VALUES('calendar_sync_state',?1)",
		[serde_json::json!({
			"fetched_at":snapshot.fetched_at, "calendars":snapshot.calendars, "notice":snapshot.notice,
		})
		.to_string()],
	)
	.unwrap();
	for day in dates {
		tx.execute(
			"INSERT OR REPLACE INTO google_sync_windows VALUES(?1,?2)",
			[
				at_clock(*day, 0, 0)
					.to_utc()
					.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
				at_clock(day.succ_opt().unwrap(), 0, 0)
					.to_utc()
					.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
			],
		)
		.unwrap();
	}
	tx.commit().unwrap();
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::calendar::sample_snapshot;

	#[test]
	fn navigation_uses_the_requested_days_cache_while_the_resource_retains_another_day() {
		let previous = sample_snapshot();
		let mut next = previous.clone();
		next.day = previous.day.succ_opt().unwrap();
		next.events.clear();
		let (before, after) = (previous.day, next.day);
		let loaded = Ok((vec![before], previous.clone()));
		let disk = (vec![after], next.clone());
		assert_eq!(newest(Some(&loaded), Some(&disk), &[after]), Some(&next));
		assert_eq!(newest(Some(&loaded), None, &[after]), None);
		assert_eq!(
			newest(None, Some(&(vec![before], previous)), &[after]),
			None
		);
	}

	#[test]
	fn whichever_was_read_last_is_shown_and_a_failed_load_keeps_what_there_is() {
		let day = sample_snapshot().day;
		let at = |revision| {
			let mut snapshot = sample_snapshot();
			snapshot.revision = revision;
			(vec![day], snapshot)
		};
		let (older, newer) = (at(1), at(2));
		let loaded = |view: &(Vec<NaiveDate>, Snapshot)| Ok(view.clone());
		// Added here since the last load, and then loaded along with it.
		assert_eq!(
			newest(Some(&loaded(&older)), Some(&newer), &[day]),
			Some(&newer.1)
		);
		assert_eq!(
			newest(Some(&loaded(&newer)), Some(&older), &[day]),
			Some(&newer.1)
		);
		// As loaded, a sync may say more than what it stored.
		let mut noted = loaded(&newer);
		if let Ok((_, snapshot)) = &mut noted {
			snapshot.notice = Some("Could not update Sleep".into());
		}
		assert!(
			newest(Some(&noted), Some(&newer), &[day])
				.unwrap()
				.notice
				.is_some()
		);
		assert_eq!(
			newest(Some(&Err("offline".into())), Some(&older), &[day]),
			Some(&older.1)
		);
	}

	#[test]
	fn a_load_that_cannot_reach_google_stays_quiet_until_it_has_gone_on_for_long() {
		let mut dom = VirtualDom::new(|| rsx! {});
		dom.rebuild_in_place();
		dom.in_runtime(|| {
			let outage = Signal::new_in_scope(Outage::default(), ScopeId::ROOT);
			let start = zenosyne_core::clock::now();
			let unreachable = || {
				Err::<((), bool), _>(LoadError::from(GoogleError::transport(
					"Google token refresh failed",
					"dns failed",
				)))
			};
			let error = follow_outage(outage, unreachable(), start).unwrap_err();
			assert!(error.quiet);
			assert_eq!(error.shown(), None);
			assert!(outage.peek().ongoing());
			assert!(outage.peek().pending().is_some());
			// A read from the cache did not reach Google.
			follow_outage(outage, Ok(((), false)), start).unwrap();
			assert!(outage.peek().ongoing());

			let later = start + chrono::Duration::minutes(10);
			let error = follow_outage(outage, unreachable(), later).unwrap_err();
			assert_eq!(
				error.shown().as_deref(),
				Some("Google token refresh failed: dns failed")
			);
			follow_outage(outage, Ok(((), true)), later).unwrap();
			assert!(!outage.peek().ongoing());

			// What retrying cannot fix is shown at once.
			let refused = Err::<((), bool), _>(LoadError::from(GoogleError::from_status(
				"Google Calendar",
				401,
				"Invalid Credentials",
			)));
			follow_outage(outage, unreachable(), later).unwrap_err();
			assert!(
				follow_outage(outage, refused, later)
					.unwrap_err()
					.shown()
					.is_some()
			);
			assert!(!outage.peek().ongoing());
		});
	}

	#[test]
	fn empty_covered_dates_survive_restart_and_refresh_once_per_generation() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("calendar.sqlite3");
		let mut snapshot = sample_snapshot();
		snapshot.events.clear();
		snapshot.fetched_at = zenosyne_core::clock::now();
		let day = snapshot.day;
		record_sync(&path, &snapshot, &[day]);
		let loader = Loader::default();
		loader
			.load_with(&path, &[day], &CalendarSettings::default(), 0, || {
				panic!("covered navigation fetched")
			})
			.unwrap();
		loader
			.load_with(&path, &[day], &CalendarSettings::default(), 1, || {
				Ok(snapshot.clone())
			})
			.unwrap();
		loader
			.load_with(&path, &[day], &CalendarSettings::default(), 1, || {
				panic!("same refresh repeated")
			})
			.unwrap();
		let next = day.succ_opt().unwrap();
		let mut fetched = false;
		loader
			.load_with(&path, &[next], &CalendarSettings::default(), 1, || {
				fetched = true;
				Ok(snapshot.clone())
			})
			.unwrap();
		assert!(
			fetched,
			"an uncovered range fetches even in the same generation"
		);
	}

	#[test]
	fn a_failed_refresh_preserves_confirmed_data_and_can_retry() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("calendar.sqlite3");
		let mut snapshot = sample_snapshot();
		snapshot.events.clear();
		snapshot.fetched_at = zenosyne_core::clock::now() - chrono::Duration::days(1);
		let dates = [snapshot.day];
		record_sync(&path, &snapshot, &dates);
		let before = repository::read(&path, &dates, 0).unwrap();
		let loader = Loader::default();
		assert!(
			loader
				.load_with(&path, &dates, &CalendarSettings::default(), 2, || Err(
					"offline".into()
				))
				.is_err()
		);
		let after = repository::read(&path, &dates, 0).unwrap();
		assert_eq!(before.snapshot.events, after.snapshot.events);
		assert_eq!(before.snapshot.fetched_at, after.snapshot.fetched_at);
		snapshot.fetched_at = zenosyne_core::clock::now();
		loader
			.load_with(&path, &dates, &CalendarSettings::default(), 2, || {
				record_sync(&path, &snapshot, &dates);
				Ok(snapshot.clone())
			})
			.unwrap();
		assert_eq!(
			repository::read(&path, &dates, 0)
				.unwrap()
				.snapshot
				.fetched_at,
			snapshot.fetched_at
		);
	}
}

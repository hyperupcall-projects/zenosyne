//! The recording that is running.
//!
//! The phone's service and the app's page are in one process and share it
//! here: the service feeds it, and the page looks at it and presses its
//! buttons. Everything that shapes the workout is also added to a file, the
//! journal, before anything is done with it. Android may close the app at any
//! moment, and [`recover`] then plays the journal back.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::activity::{Activities, Activity};
use super::recorder::{Event, Output, Phase, Recorder, Setup, State};
use super::units::Units;
use super::workout::{Track, Workout};

/// The journal's name in the folder it is given.
const JOURNAL: &str = "recording.jsonl";

/// A line of the journal.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
	Setup { at: i64, setup: Box<Setup> },
	Event(i64, Event),
}

struct Session {
	recorder: Recorder,
	directory: PathBuf,
	journal: Option<File>,
	/// The last position, which a journal has to begin with.
	fix: Option<(i64, Event)>,
	/// When the last event came in, by a clock nobody sets.
	seen: Instant,
	/// Things said by the page's buttons, for the service to read out.
	said: Vec<Output>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn session() -> MutexGuard<'static, Option<Session>> {
	SESSION.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the service is to do now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reply {
	pub phase: Phase,
	pub title: String,
	pub text: String,
	pub out: Vec<Output>,
}

impl Session {
	fn new(directory: &Path, setup: Setup, at: i64) -> Self {
		Self {
			recorder: Recorder::new(setup, at),
			directory: directory.into(),
			journal: None,
			fix: None,
			seen: Instant::now(),
			said: Vec::new(),
		}
	}

	/// The time in the recorder, which only the service's clock moves.
	fn now(&self) -> i64 {
		self.recorder.now() + i64::try_from(self.seen.elapsed().as_millis()).unwrap_or(0)
	}

	fn feed(&mut self, at: i64, event: Event) {
		if matches!(event, Event::Fix(_)) {
			self.fix = Some((at, event.clone()));
		}
		let was = self.recorder.phase();
		if was.is_underway() {
			self.note(at, &event);
		}
		self.recorder.feed(at, event);
		self.seen = Instant::now();
		if !was.is_underway() && self.recorder.phase().is_underway() {
			if let Err(error) = self.begin_journal() {
				log::warn!("a recording has no journal: {error}");
			}
		}
	}

	fn note(&mut self, at: i64, event: &Event) {
		if !event.matters() {
			return;
		}
		if let Some(journal) = &mut self.journal
			&& let Err(error) = append(journal, &Line::Event(at, event.clone()))
		{
			log::warn!("could not add to a recording's journal: {error}");
		}
	}

	fn begin_journal(&mut self) -> std::io::Result<()> {
		std::fs::create_dir_all(&self.directory)?;
		let mut journal = File::create(self.directory.join(JOURNAL))?;
		let at = self.recorder.now();
		append(
			&mut journal,
			&Line::Setup {
				at,
				setup: Box::new(self.recorder.setup().clone()),
			},
		)?;
		if let Some((fixed, fix)) = &self.fix {
			append(&mut journal, &Line::Event(*fixed, fix.clone()))?;
		}
		append(&mut journal, &Line::Event(at, Event::Begin))?;
		self.journal = Some(journal);
		Ok(())
	}

	fn reply(&mut self) -> Reply {
		let (title, text) = self.recorder.notice(self.now());
		let mut out = std::mem::take(&mut self.said);
		out.extend(self.recorder.take_output());
		Reply {
			phase: self.recorder.phase(),
			title,
			text,
			out,
		}
	}
}

/// Adds one line in one write, so that a line is there whole or not at all.
fn append(journal: &mut File, line: &Line) -> std::io::Result<()> {
	let mut text = serde_json::to_vec(line)?;
	text.push(b'\n');
	journal.write_all(&text)
}

/// Gets ready to record. `directory` is where its journal will be. Does
/// nothing to a workout that is under way.
pub fn open(directory: &Path, setup: Setup, at: i64) {
	let mut session = session();
	if session
		.as_ref()
		.is_some_and(|session| session.recorder.phase().is_underway())
	{
		return;
	}
	*session = Some(Session::new(directory, setup, at));
}

/// Changes what is about to be recorded.
pub fn choose(activity: Activity) {
	if let Some(session) = session().as_mut() {
		session.recorder.choose(activity);
	}
}

/// What the service measured, each with when. `None` when nothing is being
/// recorded.
pub fn feed(events: impl IntoIterator<Item = (i64, Event)>) -> Option<Reply> {
	let mut session = session();
	let session = session.as_mut()?;
	for (at, event) in events {
		session.feed(at, event);
	}
	Some(session.reply())
}

/// A button of the page was pressed. The service reads out what comes of it
/// the next time it asks.
pub fn press(event: Event) -> Option<Phase> {
	let mut session = session();
	let session = session.as_mut()?;
	let now = session.now();
	session.feed(now, event);
	let out = session.recorder.take_output();
	session.said.extend(out);
	Some(session.recorder.phase())
}

/// How things stand, for a screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
	/// The workout's, once it is saved.
	pub id: String,
	pub state: State,
	pub activity: Activity,
	/// How many points the route has.
	pub points: usize,
	pub resumed: bool,
	pub intervals: Option<String>,
}

pub fn look() -> Option<Live> {
	let session = session();
	let session = session.as_ref()?;
	let recorder = &session.recorder;
	Some(Live {
		id: recorder.setup().id.clone(),
		state: recorder.state(session.now()),
		activity: recorder.setup().activity.clone(),
		points: recorder.track().samples.len(),
		resumed: recorder.setup().resumed.is_some(),
		intervals: recorder
			.setup()
			.intervals
			.as_ref()
			.map(|set| set.id.clone()),
	})
}

/// What the recording is shown in.
pub fn units() -> Option<Units> {
	Some(session().as_ref()?.recorder.setup().options.units)
}

/// The route from its point `from` on, as (latitude, longitude, whether the
/// way there was made).
pub fn route(from: usize) -> Vec<(f64, f64, bool)> {
	let session = session();
	let Some(session) = session.as_ref() else {
		return Vec::new();
	};
	let track = session.recorder.track();
	(from..track.samples.len())
		.map(|index| {
			let sample = track.samples[index];
			(sample.lat, sample.lon, track.joins(index))
		})
		.collect()
}

/// The workout that was stopped, if it is worth keeping. It stays here, and
/// in the journal, until [`close`].
pub fn finished(activities: &Activities) -> Option<(Workout, Track)> {
	session().as_ref()?.recorder.finish(activities)
}

/// Forgets the recording and its journal, once it is in the database or
/// nobody wants it.
pub fn close() {
	if let Some(session) = session().take()
		&& session.journal.is_some()
	{
		forget(&session.directory);
	}
}

fn forget(directory: &Path) {
	if let Err(error) = std::fs::remove_file(directory.join(JOURNAL))
		&& error.kind() != std::io::ErrorKind::NotFound
	{
		log::warn!("could not remove a recording's journal: {error}");
	}
}

/// Whether a recording was cut short and waits to be recovered.
pub fn was_cut_short(directory: &Path) -> bool {
	session().is_none() && directory.join(JOURNAL).exists()
}

/// Brings back a recording that Android cut short, paused at the last moment
/// anything is known of. Returns where that leaves it: it may have ended
/// since, by the rules it had.
pub fn recover(directory: &Path, now: i64) -> Option<Phase> {
	let mut session = session();
	if let Some(session) = session.as_ref() {
		return Some(session.recorder.phase());
	}
	let path = directory.join(JOURNAL);
	let lines = BufReader::new(File::open(&path).ok()?).lines();
	let mut recovered: Option<Session> = None;
	for line in lines.map_while(Result::ok) {
		match (serde_json::from_str::<Line>(&line), &mut recovered) {
			(Ok(Line::Setup { at, setup }), None) => {
				recovered = Some(Session::new(directory, *setup, at));
			}
			(Ok(Line::Event(at, event)), Some(session)) => session.recorder.feed(at, event),
			// The last line may be torn. Anything else is no use either.
			_ => log::warn!("skipping a line of a recording's journal"),
		}
	}
	let Some(mut found) = recovered.filter(|found| found.recorder.phase() != Phase::Ready) else {
		drop(session);
		forget(directory);
		return None;
	};
	found.journal = OpenOptions::new().append(true).open(&path).ok();
	let last = found.recorder.now();
	found.feed(last, Event::Back);
	found.recorder.feed(now, Event::Tick);
	// All of it was said before.
	found.recorder.take_output();
	found.seen = Instant::now();
	let phase = found.recorder.phase();
	*session = Some(found);
	Some(phase)
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;
	use crate::fitness::activity::RUNNING;
	use crate::fitness::recorder::{Fix, Options};

	/// The session is the process's, so its tests take turns.
	pub(in crate::fitness) fn turn() -> MutexGuard<'static, ()> {
		static TURN: Mutex<()> = Mutex::new(());
		let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
		close();
		turn
	}

	const START: i64 = 1_900_000_000_000;

	fn setup() -> Setup {
		Setup {
			id: "w1".into(),
			activity: Activities::default().get(RUNNING).clone(),
			options: Options::default(),
			..Setup::default()
		}
	}

	fn fix(second: i64) -> (i64, Event) {
		let fix = Fix {
			lat: 52.5 + second as f64 * 3.0 / 111_270.0,
			lon: 13.4,
			alt: Some(80.0),
			acc: Some(5.0),
			speed: Some(3.0),
			hpa: None,
		};
		(START + second * 1000, Event::Fix(fix))
	}

	#[test]
	fn a_recording_survives_the_app_being_closed() {
		let _turn = turn();
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path();
		open(path, setup(), START - 5000);
		feed([fix(-1)]);
		assert!(!was_cut_short(path));
		feed([(START, Event::Begin)]);
		feed((1..=60).map(fix));
		feed([(START + 60_000, Event::Heart { bpm: 140 })]);
		let before = session().as_ref().unwrap().recorder.track().clone();

		// Android ends the process in the middle of a line.
		*session() = None;
		let mut journal = OpenOptions::new()
			.append(true)
			.open(path.join(JOURNAL))
			.unwrap();
		journal.write_all(b"{\"event\":[19000").unwrap();
		assert!(was_cut_short(path));
		let phase = recover(path, START + 90_000);
		assert_eq!(phase, Some(Phase::AutoPaused));
		let after = session().as_ref().unwrap().recorder.track().clone();
		assert_eq!(after.samples.len(), before.samples.len());
		for (after, before) in after.samples.iter().zip(&before.samples) {
			assert_eq!(after.t, before.t);
			assert!((after.lat - before.lat).abs() < 1e-9);
		}
		assert_eq!(look().unwrap().points, before.samples.len());

		// It goes on, and the time it was away is a pause.
		let reply = feed((100..=160).map(fix)).unwrap();
		assert_eq!(reply.phase, Phase::Running);
		press(Event::Stop);
		let (workout, track) = finished(&Activities::default()).unwrap();
		assert_eq!(workout.id, "w1");
		assert_eq!(track.pauses.len(), 1);
		assert!((workout.pause_ms() - 40_000).abs() <= 1000, "{workout:?}");
		assert_eq!(track.beats.len(), 1);
		assert!(path.join(JOURNAL).exists());
		close();
		assert!(!path.join(JOURNAL).exists());
		assert_eq!(look(), None);
	}

	#[test]
	fn one_that_was_away_for_long_has_ended() {
		let _turn = turn();
		let directory = tempfile::tempdir().unwrap();
		open(directory.path(), setup(), START);
		feed([(START, Event::Begin)]);
		feed((0..=60).map(fix));
		*session() = None;
		let phase = recover(directory.path(), START + 8 * 3_600_000);
		assert_eq!(phase, Some(Phase::Stopped));
		let (workout, _) = finished(&Activities::default()).unwrap();
		assert_eq!(workout.total_ms(), 60_000);
		close();
	}

	#[test]
	fn a_journal_with_nothing_in_it_is_thrown_away() {
		let _turn = turn();
		let directory = tempfile::tempdir().unwrap();
		assert_eq!(recover(directory.path(), START), None);
		std::fs::write(directory.path().join(JOURNAL), "nonsense\n").unwrap();
		assert_eq!(recover(directory.path(), START), None);
		assert!(!directory.path().join(JOURNAL).exists());
	}

	#[test]
	fn opening_again_leaves_a_workout_under_way_alone() {
		let _turn = turn();
		let directory = tempfile::tempdir().unwrap();
		open(directory.path(), setup(), START);
		choose(Activities::default().get("cycling").clone());
		assert_eq!(look().unwrap().activity.id, "cycling");
		feed([(START, Event::Begin)]);
		choose(Activities::default().get("hiking").clone());
		open(directory.path(), setup(), START + 1000);
		assert_eq!(look().unwrap().activity.id, "cycling");
		assert_eq!(press(Event::Pause), Some(Phase::Paused));
		// The service says so when it next asks.
		let reply = feed([(START + 2000, Event::Tick)]).unwrap();
		assert_eq!(reply.out, [Output::Say("Workout paused.".into())]);
		close();
	}
}

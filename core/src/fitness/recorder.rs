// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack (see `super`): `recording/RecorderService.kt`,
// `RecordingStateHolder.kt`, `component/*.kt`, `autostart/*.kt`,
// `announcement/*.kt`, `WorkoutFinalizer.kt` and
// `WorkoutTypeClassifier.kt`, made into one state machine without a clock or
// sensors of its own.

//! Recording a workout.
//!
//! A [`Recorder`] is told what happened and when ([`Event`]), and answers with
//! what to say ([`Output`]) and where things stand. Everything it does by
//! itself, such as pausing, happens at the moment it was due and not at the
//! moment somebody asks. So the same events always give the same workout,
//! which is how a recording is brought back after the phone closed the app
//! (see [`super::live`]).

use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};

use super::activity::{self, Activities, Activity};
use super::elevation::{self, Reading};
use super::info::{Info, Numbers};
use super::intervals::IntervalSet;
use super::profile::{StartMode, Voice};
use super::units::{self, Units};
use super::workout::{Beat, Count, Mark, Origin, Pause, Sample, Track, Workout};
use super::{calories, geo};

/// Standing still for this long pauses the workout.
const AUTO_PAUSE_MS: i64 = 10_000;
/// Without a position for this long, the signal is lost.
const SIGNAL_LOST_MS: i64 = 10_000;
/// A position this good is good enough to begin with, in meters.
const GOOD_ACCURACY: f64 = 30.0;
/// One worse than this says nothing about a route.
const USELESS_ACCURACY: f64 = 100.0;
/// Two points of a route are at least this far apart.
const SAMPLE_GAP_MS: i64 = 500;
/// A position this recent is where the phone is.
const ANCHOR_MS: i64 = 2000;
/// How far to move for a recording that waits for it, in meters.
const MOVED_M: f64 = 20.0;
/// How many steps make a count.
const COUNT_STEPS: u32 = 10;
const WARNING_GAP_MS: i64 = 10_000;
/// How strongly a new height counts in the height shown.
const HEIGHT_SHARE: f64 = 0.1;

/// The rules for a recording nobody started: it ends by itself, and is only
/// kept if there is something in it.
mod alone {
	pub const PAUSE_MS: i64 = 7 * 60_000;
	pub const LOST_MS: i64 = 60_000;
	pub const TRIAL_MS: i64 = 60_000;
	pub const SAMPLES: usize = 10;
}

/// What a recording goes by, as it was when it began.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
	pub units: Units,
	pub weight_kg: f64,
	pub auto_pause: bool,
	pub auto_stop_minutes: u32,
	/// Averages the speed over so many seconds; 0 for the phone's own.
	pub speed_seconds: u32,
	pub intervals_in_pauses: bool,
	pub voice: Voice,
	/// Nobody pressed start.
	pub alone: bool,
}

impl Default for Options {
	fn default() -> Self {
		Self {
			units: Units::default(),
			weight_kg: calories::USUAL_WEIGHT_KG,
			auto_pause: true,
			auto_stop_minutes: 20,
			speed_seconds: 0,
			intervals_in_pauses: true,
			voice: Voice::default(),
			alone: false,
		}
	}
}

impl Options {
	pub fn new(settings: &super::Settings, units: Units, weight_kg: Option<f64>) -> Self {
		Self {
			units,
			weight_kg: weight_kg.unwrap_or(calories::USUAL_WEIGHT_KG),
			auto_pause: settings.auto_pause,
			auto_stop_minutes: settings.auto_stop_minutes,
			speed_seconds: if settings.smooth_speed {
				settings.speed_seconds
			} else {
				0
			},
			intervals_in_pauses: settings.intervals_in_pauses,
			voice: settings.voice.clone(),
			alone: false,
		}
	}
}

/// What is about to be recorded.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
	pub id: String,
	pub activity: Activity,
	pub options: Options,
	pub intervals: Option<IntervalSet>,
	/// A finished workout to go on with.
	pub resumed: Option<Box<(Workout, Track)>>,
}

/// A position. Speeds are in meters per second.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Fix {
	pub lat: f64,
	pub lon: f64,
	/// Above the ellipsoid, in meters.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub alt: Option<f64>,
	/// How far off it may be, in meters.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub acc: Option<f64>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub speed: Option<f64>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub hpa: Option<f64>,
}

impl Fix {
	fn is_good(&self) -> bool {
		self.acc.is_none_or(|meters| meters <= GOOD_ACCURACY)
	}

	fn is_possible(&self) -> bool {
		self.lat.is_finite()
			&& self.lon.is_finite()
			&& self.lat.abs() <= 90.0
			&& self.lon.abs() <= 180.0
	}
}

/// How a heart rate sensor is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensor {
	#[default]
	None,
	Connecting,
	Connected,
	/// It was there and is not now.
	Away,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Event {
	/// Time went by.
	Tick,
	Fix(Fix),
	/// How many satellites there are to go by.
	Satellites {
		used: u32,
	},
	Steps {
		n: u32,
	},
	Heart {
		bpm: u16,
	},
	HeartSensor {
		state: Sensor,
	},
	/// Begin after a countdown, or once something happens.
	Wait {
		mode: StartMode,
		seconds: u32,
	},
	/// Do not, after all.
	Unwait,
	Begin,
	Pause,
	Resume,
	Stop,
	Intervals {
		set: Option<IntervalSet>,
	},
	/// The app was closed by the phone and is back.
	Back,
}

impl Event {
	/// Whether it changes the workout, and not only what is shown.
	pub fn matters(&self) -> bool {
		!matches!(
			self,
			Self::Tick
				| Self::Satellites { .. }
				| Self::HeartSensor { .. }
				| Self::Wait { .. }
				| Self::Unwait
		)
	}
}

/// Something for the phone to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
	/// Read this out, if it may.
	Say(String),
	/// A step of the countdown: read out and felt, or heard as a beep.
	Count(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
	/// Looking for a position, before anything is recorded.
	#[default]
	Ready,
	/// Counting down, or waiting for a position or a movement.
	Waiting,
	Running,
	/// Standing still.
	AutoPaused,
	Paused,
	Stopped,
}

impl Phase {
	pub fn is_pause(self) -> bool {
		matches!(self, Self::AutoPaused | Self::Paused)
	}

	/// Whether a workout is under way.
	pub fn is_underway(self) -> bool {
		self == Self::Running || self.is_pause()
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Ready => "Ready to start",
			Self::Waiting => "Starting soon",
			Self::Running => "Recording",
			Self::AutoPaused => "Paused while you stand still",
			Self::Paused => "Paused",
			Self::Stopped => "Stopped",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Signal {
	#[default]
	Searching,
	Lost,
	Weak,
	Good,
}

/// What a recording that has yet to begin is waiting for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Waiting {
	mode: StartMode,
	until: i64,
	/// The last second of the countdown that was said.
	said: i64,
	from: Option<(f64, f64)>,
}

/// Where a recording stands, for a screen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
	pub phase: Phase,
	pub signal: Signal,
	pub accuracy: Option<f64>,
	pub satellites: u32,
	pub sensor: Sensor,
	pub numbers: Numbers,
	pub place: Option<(f64, f64)>,
	/// Seconds left of the countdown.
	pub countdown: Option<i64>,
	pub waiting_for: Option<StartMode>,
	/// The interval running, and the milliseconds left of it.
	pub interval: Option<(String, i64)>,
	pub alone: bool,
}

#[derive(Debug)]
pub struct Recorder {
	setup: Setup,
	phase: Phase,
	/// When the workout began, in milliseconds since 1970, as all of the
	/// recorder's times are. Those in `track` count from it.
	begun: i64,
	/// The latest moment it was told about. Time never goes back.
	now: i64,
	ended: i64,
	track: Track,
	/// What the phone said about height at each sample after the first
	/// `settled`, which a resumed workout already has heights for.
	readings: Vec<Reading>,
	settled: usize,
	paused_from: Option<i64>,
	waiting: Option<Waiting>,
	/// When the phone last moved by more than its position wanders.
	moved: i64,
	fix: Option<(i64, Fix)>,
	satellites: u32,
	sensor: Sensor,
	heart: Option<u16>,
	/// Steps not yet in a count, and when the last count ended.
	steps: u32,
	counted: i64,
	cadence: f64,
	distance: f64,
	climb: elevation::Climb,
	height: Option<f64>,
	energy: f64,
	/// When the intervals began, and up to where they were announced, on the
	/// clock they go by.
	intervals_from: i64,
	intervals_to: i64,
	said_ms: i64,
	said_m: f64,
	warned: i64,
	lost: bool,
	out: Vec<Output>,
}

impl Recorder {
	pub fn new(setup: Setup, now: i64) -> Self {
		Self {
			setup,
			phase: Phase::Ready,
			begun: now,
			now,
			ended: now,
			track: Track::default(),
			readings: Vec::new(),
			settled: 0,
			paused_from: None,
			waiting: None,
			moved: now,
			fix: None,
			satellites: 0,
			sensor: Sensor::None,
			heart: None,
			steps: 0,
			counted: now,
			cadence: 0.0,
			distance: 0.0,
			climb: elevation::Climb::default(),
			height: None,
			energy: 0.0,
			intervals_from: 0,
			intervals_to: -1,
			said_ms: 0,
			said_m: 0.0,
			warned: 0,
			lost: false,
			out: Vec::new(),
		}
	}

	pub fn setup(&self) -> &Setup {
		&self.setup
	}

	pub fn phase(&self) -> Phase {
		self.phase
	}

	pub fn track(&self) -> &Track {
		&self.track
	}

	/// The latest moment it knows of.
	pub fn now(&self) -> i64 {
		self.now
	}

	/// Changes what to record, before it has begun.
	pub fn choose(&mut self, activity: Activity) {
		if !self.phase.is_underway() && self.setup.resumed.is_none() {
			self.setup.activity = activity;
		}
	}

	/// What to say since the last time this was asked.
	pub fn take_output(&mut self) -> Vec<Output> {
		std::mem::take(&mut self.out)
	}

	/// Tells it that `event` happened at `at`.
	pub fn feed(&mut self, at: i64, event: Event) {
		let at = at.max(self.now);
		self.settle(at);
		self.now = at;
		match event {
			Event::Tick => {}
			Event::Fix(fix) => self.on_fix(at, fix),
			Event::Satellites { used } => self.satellites = used,
			Event::Steps { n } => self.on_steps(at, n),
			Event::Heart { bpm } => self.on_heart(at, bpm),
			Event::HeartSensor { state } => {
				self.sensor = state;
				if state != Sensor::Connected {
					self.heart = None;
				}
			}
			Event::Wait { mode, seconds } => self.wait(at, mode, seconds),
			Event::Unwait => {
				if self.phase == Phase::Waiting {
					self.phase = Phase::Ready;
					self.waiting = None;
				}
			}
			Event::Begin => self.begin(at),
			Event::Pause => {
				if matches!(self.phase, Phase::Running | Phase::AutoPaused) {
					self.pause(at, true);
				}
			}
			Event::Resume => {
				if self.phase.is_pause() {
					self.resume(at);
				}
			}
			Event::Stop => self.stop(at),
			Event::Intervals { set } => {
				self.setup.intervals = set.filter(IntervalSet::is_usable);
				self.intervals_from = self.interval_clock(at);
				self.intervals_to = -1;
			}
			Event::Back => {
				if self.phase == Phase::Running {
					self.pause(at, false);
				}
			}
		}
		self.settle(at);
	}

	// ------------------------------------------------------------ by itself

	/// Does everything that was due by `now`, each at its time.
	fn settle(&mut self, now: i64) {
		if self.phase == Phase::Waiting {
			self.count_down(now);
		}
		while let Some((at, pauses)) = self.due(now) {
			self.announce(at);
			self.now = self.now.max(at);
			if pauses {
				self.pause(at, false);
			} else {
				self.stop(at);
			}
		}
		if self.phase.is_underway() {
			self.announce(now);
		}
	}

	/// The next thing it does by itself up to `now`: pausing (`true`) or
	/// stopping.
	fn due(&self, now: i64) -> Option<(i64, bool)> {
		let options = &self.setup.options;
		let fixed = self.fix.map(|(at, _)| at);
		let mut due: Vec<(i64, bool)> = Vec::new();
		match self.phase {
			Phase::Running => {
				// Only a position can tell that it stands still. In a tunnel
				// there is none, and it may well be moving.
				if options.auto_pause
					&& let Some(fixed) = fixed
					&& fixed >= self.moved + AUTO_PAUSE_MS
				{
					due.push((fixed.max(self.now), true));
				}
				if options.alone {
					due.push((
						fixed.unwrap_or(self.begun).max(self.begun) + alone::LOST_MS,
						false,
					));
					if !options.auto_pause {
						due.push((self.moved + alone::PAUSE_MS, false));
					}
				}
			}
			Phase::AutoPaused => {
				let minutes = i64::from(options.auto_stop_minutes);
				let limit = if options.alone {
					alone::PAUSE_MS
				} else {
					minutes * 60_000
				};
				if limit > 0
					&& let Some(from) = self.paused_from
				{
					due.push((from + limit, false));
				}
			}
			_ => return None,
		}
		if options.alone && self.track.samples.len() < alone::SAMPLES {
			due.push((self.begun + alone::TRIAL_MS, false));
		}
		due.into_iter()
			.filter(|(at, _)| *at <= now)
			.min_by_key(|(at, _)| *at)
	}

	fn count_down(&mut self, now: i64) {
		let Some(mut waiting) = self.waiting else {
			return;
		};
		let left = (waiting.until - now + 999).div_euclid(1000).max(0);
		if left > 0 && left < waiting.said && is_said(left) {
			waiting.said = left;
			self.out.push(Output::Count(countdown(left)));
		}
		self.waiting = Some(waiting);
		if now < waiting.until {
			return;
		}
		let ready = match waiting.mode {
			StartMode::Instant => true,
			StartMode::Gps => self.signal(now) == Signal::Good,
			StartMode::Move => match (waiting.from, self.fix) {
				(Some(from), Some((_, fix))) => geo::haversine(from, (fix.lat, fix.lon)) >= MOVED_M,
				_ => false,
			},
		};
		if ready {
			self.begin(now);
		} else if waiting.from.is_none() && self.signal(now) == Signal::Good {
			// Moving is measured from where it was once it was sure of that.
			waiting.from = self.fix.map(|(_, fix)| (fix.lat, fix.lon));
			self.waiting = Some(waiting);
		}
	}

	// --------------------------------------------------------------- phases

	fn wait(&mut self, at: i64, mode: StartMode, seconds: u32) {
		if !matches!(self.phase, Phase::Ready | Phase::Waiting) {
			return;
		}
		self.phase = Phase::Waiting;
		self.waiting = Some(Waiting {
			mode,
			until: at + i64::from(seconds) * 1000,
			said: i64::MAX,
			from: None,
		});
	}

	fn begin(&mut self, at: i64) {
		if !matches!(self.phase, Phase::Ready | Phase::Waiting) {
			return;
		}
		self.waiting = None;
		self.phase = Phase::Running;
		self.begun = at;
		self.moved = at;
		self.counted = at;
		self.intervals_from = 0;
		self.setup.intervals = self.setup.intervals.take().filter(IntervalSet::is_usable);
		if let Some(resumed) = self.setup.resumed.as_deref() {
			let (workout, track) = resumed.clone();
			self.begun = workout.started_at.timestamp_millis().min(at);
			self.track = track;
			self.track.pauses.push(Pause {
				from: workout.total_ms(),
				to: at - self.begun,
				by_hand: true,
			});
			self.settled = self.track.samples.len();
			self.distance = workout.distance_m;
			self.energy = workout.energy_kcal;
			self.climb = elevation::Climb {
				ascent: workout.ascent_m,
				descent: workout.descent_m,
			};
			self.said_ms = workout.active_ms;
			self.said_m = workout.distance_m;
			self.warned = workout.active_ms;
			self.intervals_from = self.interval_clock(at);
		}
		self.act(if self.setup.resumed.is_some() {
			"Workout resumed."
		} else {
			"Workout started."
		});
		// Where it already knows to be is where the route begins.
		if let Some((fixed, fix)) = self.fix
			&& at - fixed <= SIGNAL_LOST_MS
			&& self.setup.resumed.is_none()
			&& fix.is_good()
		{
			self.add(at, fix);
		}
	}

	/// Ends or begins a stretch of the route where the phone is, and not at
	/// the last point that was far enough from the one before.
	fn anchor(&mut self, at: i64) {
		let Some((fixed, fix)) = self.fix else {
			return;
		};
		let Some(last) = self.track.samples.last() else {
			return;
		};
		if at - fixed <= ANCHOR_MS
			&& at - self.begun > last.t
			&& fix.is_good()
			&& geo::haversine(last.place(), (fix.lat, fix.lon)) >= 1.0
		{
			self.add(at, fix);
		}
	}

	fn pause(&mut self, at: i64, by_hand: bool) {
		if by_hand && self.phase == Phase::Running {
			self.anchor(at);
		}
		self.finish_count(at);
		let was_paused = self.phase == Phase::AutoPaused;
		if was_paused {
			// The time standing still stays what it was.
			self.end_pause(at, false);
		}
		self.paused_from = Some(at);
		self.phase = if by_hand {
			Phase::Paused
		} else {
			Phase::AutoPaused
		};
		self.cadence = 0.0;
		if !was_paused {
			self.act("Workout paused.");
		}
	}

	fn end_pause(&mut self, at: i64, by_hand: bool) {
		if let Some(from) = self.paused_from.take()
			&& at > from
		{
			self.track.pauses.push(Pause {
				from: from - self.begun,
				to: at - self.begun,
				by_hand,
			});
		}
	}

	fn resume(&mut self, at: i64) {
		let by_hand = self.phase == Phase::Paused;
		self.end_pause(at, by_hand);
		self.phase = Phase::Running;
		if by_hand {
			self.anchor(at);
		}
		self.moved = at;
		self.counted = at;
		self.act("Workout resumed.");
	}

	fn stop(&mut self, at: i64) {
		if !self.phase.is_underway() {
			self.phase = Phase::Stopped;
			self.waiting = None;
			return;
		}
		if self.phase == Phase::Running {
			self.anchor(at);
		}
		// A pause at the end is no part of the workout.
		self.ended = self.paused_from.take().unwrap_or(at);
		self.finish_count(self.ended);
		self.phase = Phase::Stopped;
		self.act("Workout stopped.");
	}

	fn act(&mut self, text: &str) {
		if self.setup.options.voice.actions {
			self.out.push(Output::Say(text.into()));
		}
	}

	// -------------------------------------------------------------- sensors

	fn on_fix(&mut self, at: i64, fix: Fix) {
		if !fix.is_possible() {
			return;
		}
		self.fix = Some((at, fix));
		if self.lost {
			self.lost = false;
			self.tell_signal("GPS signal found.");
		}
		if !matches!(self.phase, Phase::Running | Phase::AutoPaused)
			|| fix.acc.is_some_and(|meters| meters > USELESS_ACCURACY)
		{
			return;
		}
		if let Some(last) = self.track.samples.last() {
			let far = geo::haversine(last.place(), (fix.lat, fix.lon));
			let long = at - self.begun - last.t;
			if far < self.setup.activity.min_distance || long < SAMPLE_GAP_MS {
				return;
			}
		}
		if self.phase == Phase::AutoPaused {
			self.resume(at);
		}
		self.add(at, fix);
	}

	fn add(&mut self, at: i64, fix: Fix) {
		let mut sample = Sample {
			t: at - self.begun,
			lat: fix.lat,
			lon: fix.lon,
			height: None,
			speed: fix.speed.unwrap_or(0.0).max(0.0),
		};
		let before = self.track.samples.last().copied();
		self.track.samples.push(sample);
		self.readings.push(Reading {
			altitude: fix.alt,
			pressure: fix.hpa,
		});
		self.moved = at;
		if let Some(before) = before
			&& self.track.joins(self.track.samples.len() - 1)
		{
			let way = geo::distance(before.place(), sample.place());
			self.distance += way;
			if fix.speed.is_none() {
				sample.speed = way / ((sample.t - before.t) as f64 / 1000.0);
				if let Some(last) = self.track.samples.last_mut() {
					last.speed = sample.speed;
				}
			}
		}
		let height = fix.hpa.map(geo::pressure_height).or(fix.alt);
		if let Some(height) = height {
			let smooth = self.height.map_or(height, |old| {
				height * HEIGHT_SHARE + old * (1.0 - HEIGHT_SHARE)
			});
			let rise = smooth - self.height.unwrap_or(smooth);
			self.climb.ascent += rise.max(0.0);
			self.climb.descent += (-rise).max(0.0);
			self.height = Some(smooth);
		}
	}

	fn on_steps(&mut self, at: i64, n: u32) {
		if self.phase != Phase::Running || self.setup.activity.counts == activity::Counts::Nothing {
			return;
		}
		self.steps += n;
		if self.steps >= COUNT_STEPS {
			self.finish_count(at);
		}
	}

	fn finish_count(&mut self, at: i64) {
		let count = std::mem::take(&mut self.steps);
		let ms = at - self.counted;
		self.counted = at;
		if count == 0 || ms <= 0 {
			return;
		}
		self.cadence = f64::from(count) / (ms as f64 / 60_000.0);
		self.track.counts.push(Count {
			t: at - self.begun,
			count,
			per_minute: (self.cadence * 10.0).round() / 10.0,
		});
	}

	fn on_heart(&mut self, at: i64, bpm: u16) {
		self.sensor = Sensor::Connected;
		self.heart = (bpm > 0).then_some(bpm);
		if self.phase != Phase::Running || bpm == 0 {
			return;
		}
		let t = at - self.begun;
		if self
			.track
			.beats
			.last()
			.is_none_or(|last| t - last.t >= 1000)
		{
			self.track.beats.push(Beat { t, bpm });
		}
	}

	// ------------------------------------------------------------- speaking

	fn tell_signal(&mut self, text: &str) {
		if self.phase == Phase::Running && self.setup.options.voice.gps {
			self.out.push(Output::Say(text.into()));
		}
	}

	/// The clock intervals go by at `at`.
	fn interval_clock(&self, at: i64) -> i64 {
		if self.setup.options.intervals_in_pauses {
			at - self.begun
		} else {
			self.active(at)
		}
	}

	fn announce(&mut self, now: i64) {
		self.announce_intervals(now);
		if self.phase != Phase::Running {
			return;
		}
		if !self.lost && self.signal(now) == Signal::Lost {
			self.lost = true;
			self.tell_signal("GPS signal lost.");
		}
		let voice = self.setup.options.voice.clone();
		let units = self.setup.options.units;
		let numbers = self.numbers(now);
		if self.warned + WARNING_GAP_MS < numbers.active_ms && numbers.speed > 0.0 {
			let warning = if voice.warn_slow && numbers.speed < voice.slow {
				Some("Too slow.")
			} else if voice.warn_fast && numbers.speed > voice.fast {
				Some("Too fast.")
			} else {
				None
			};
			if let Some(warning) = warning {
				self.warned = numbers.active_ms;
				let speed = Info::Speed.spoken(&numbers, units, local(now), false);
				self.out.push(Output::Say(format!("{warning} {speed}")));
			}
		}
		let every_ms = i64::from(voice.every_minutes) * 60_000;
		let every_m = units.from_long(voice.every_distance.max(0.0));
		let by_time = every_ms > 0 && numbers.active_ms >= self.said_ms + every_ms;
		let by_way = every_m >= 1.0 && numbers.distance_m >= self.said_m + every_m;
		if !by_time && !by_way {
			return;
		}
		// From the mark that was passed, so that announcements do not drift.
		if by_time {
			self.said_ms += (numbers.active_ms - self.said_ms) / every_ms * every_ms;
		}
		if by_way {
			self.said_m += ((numbers.distance_m - self.said_m) / every_m).floor() * every_m;
		}
		let text: Vec<String> = Info::ALL
			.into_iter()
			.filter(|info| voice.say.contains(info))
			.filter(|info| *info != Info::Repetitions || numbers.repetitions > 0)
			.map(|info| info.spoken(&numbers, units, local(now), voice.seconds))
			.collect();
		if !text.is_empty() {
			self.out.push(Output::Say(text.join(" ")));
		}
	}

	fn announce_intervals(&mut self, now: i64) {
		if self.setup.intervals.is_none() {
			return;
		}
		if self.phase.is_pause() && !self.setup.options.intervals_in_pauses {
			return;
		}
		let clock = self.interval_clock(now);
		let since = clock - self.intervals_from;
		let begun: Vec<(i64, String)> = self
			.setup
			.intervals
			.iter()
			.flat_map(|set| set.begun(self.intervals_to, since))
			.map(|(at, interval)| (at, interval.name.clone()))
			.collect();
		self.intervals_to = self.intervals_to.max(since);
		// Someone who was away does not want to hear all they missed.
		if let Some((_, name)) = begun.last()
			&& !name.trim().is_empty()
		{
			self.out.push(Output::Say(format!("{name}.")));
		}
		for (at, name) in begun {
			self.track.marks.push(Mark {
				t: now - self.begun - (since - at),
				name,
			});
		}
	}

	// -------------------------------------------------------------- reading

	fn active(&self, at: i64) -> i64 {
		let until = self.paused_from.unwrap_or(at).min(at);
		self.track.active(until - self.begun)
	}

	fn signal(&self, now: i64) -> Signal {
		match self.fix {
			None => Signal::Searching,
			Some((at, _)) if now - at > SIGNAL_LOST_MS => Signal::Lost,
			Some((_, fix)) if fix.is_good() => Signal::Good,
			Some(_) => Signal::Weak,
		}
	}

	fn speed(&self, now: i64) -> f64 {
		if self.phase != Phase::Running || self.signal(now) == Signal::Lost {
			return 0.0;
		}
		let window = i64::from(self.setup.options.speed_seconds) * 1000;
		let recent = self
			.track
			.samples
			.iter()
			.rposition(|sample| now - self.begun - sample.t > window);
		let recent = &self.track.samples[recent.map_or(0, |index| index + 1)..];
		if window > 0
			&& let [first, .., last] = recent
			&& last.t > first.t
		{
			let way: f64 = recent
				.windows(2)
				.map(|pair| geo::distance(pair[0].place(), pair[1].place()))
				.sum();
			return way / ((last.t - first.t) as f64 / 1000.0);
		}
		self.fix
			.and_then(|(_, fix)| fix.speed)
			.or_else(|| self.track.samples.last().map(|sample| sample.speed))
			.unwrap_or(0.0)
	}

	pub fn numbers(&self, now: i64) -> Numbers {
		if matches!(self.phase, Phase::Ready | Phase::Waiting) {
			return Numbers {
				heart: self.heart,
				..Numbers::default()
			};
		}
		let now = if self.phase == Phase::Stopped {
			self.ended
		} else {
			now.max(self.now)
		};
		let active_ms = self.active(now);
		let counted: i64 = self
			.track
			.counts
			.iter()
			.map(|count| i64::from(count.count))
			.sum();
		let mean = if active_ms > 0 {
			self.distance / (active_ms as f64 / 1000.0)
		} else {
			0.0
		};
		// Until the end, it is what it looks like so far.
		let guess = (self.setup.activity.id == activity::AUTO).then(|| {
			let far = Workout {
				active_ms,
				distance_m: self.distance,
				repetitions: counted,
				ascent_m: self.climb.ascent,
				descent_m: self.climb.descent,
				..Workout::default()
			};
			Activities::default().get(classify(&far)).clone()
		});
		let burned = calories::burned(
			guess.as_ref().unwrap_or(&self.setup.activity),
			self.setup.options.weight_kg,
			active_ms,
			self.climb.ascent,
			mean,
		);
		Numbers {
			active_ms,
			total_ms: now - self.begun,
			distance_m: self.distance,
			energy_kcal: burned.max(self.energy),
			elevation_m: self.fix.and_then(|(_, fix)| {
				let alt = fix.alt.filter(|meters| meters.is_finite())?;
				Some(alt - geo::sea_level(fix.lat, fix.lon))
			}),
			ascent_m: self.climb.ascent,
			descent_m: self.climb.descent,
			speed: self.speed(now),
			heart: self.heart,
			cadence: self.cadence,
			repetitions: counted + i64::from(self.steps),
		}
	}

	pub fn state(&self, now: i64) -> State {
		let now = now.max(self.now);
		let interval = self
			.setup
			.intervals
			.as_ref()
			.filter(|_| self.phase.is_underway());
		State {
			phase: self.phase,
			signal: self.signal(now),
			accuracy: self.fix.and_then(|(_, fix)| fix.acc),
			satellites: self.satellites,
			sensor: self.sensor,
			numbers: self.numbers(now),
			place: self.fix.map(|(_, fix)| (fix.lat, fix.lon)),
			countdown: self
				.waiting
				.map(|waiting| (waiting.until - now + 999).div_euclid(1000).max(0)),
			waiting_for: self.waiting.map(|waiting| waiting.mode),
			interval: interval
				.and_then(|set| set.at(self.interval_clock(now) - self.intervals_from))
				.map(|(interval, left)| (interval.name.clone(), left)),
			alone: self.setup.options.alone,
		}
	}

	/// A title and a line for the phone's notification.
	pub fn notice(&self, now: i64) -> (String, String) {
		let state = self.state(now);
		let units = self.setup.options.units;
		let name = &self.setup.activity.name;
		let numbers = state.numbers;
		if !self.phase.is_underway() {
			return (name.clone(), state.phase.label().into());
		}
		let title = format!("{name} · {}", units::clock(numbers.active_ms));
		let mut line = units.distance(numbers.distance_m);
		line.push_str(" · ");
		if self.phase == Phase::Running {
			line.push_str(&match state.signal {
				Signal::Lost | Signal::Searching => "looking for GPS".into(),
				_ => units.speed(numbers.speed),
			});
		} else {
			line.push_str(state.phase.label());
		}
		(title, line)
	}

	// ------------------------------------------------------------ finishing

	/// The workout, once it was stopped. `None` when there is nothing in it
	/// worth keeping.
	pub fn finish(&self, activities: &Activities) -> Option<(Workout, Track)> {
		let new = self.track.samples.len() - self.settled;
		if self.phase != Phase::Stopped
			|| self.ended <= self.begun
			|| (new == 0 && self.track.counts.is_empty())
			|| (self.setup.options.alone && new < alone::SAMPLES)
		{
			return None;
		}
		let mut track = self.track.clone();
		let total = self.ended - self.begun;
		track.pauses.retain(|pause| pause.from < total);
		// Some phones say that they stand still all along.
		track.fill_speeds();
		let places: Vec<(f64, f64)> = track.samples[self.settled..]
			.iter()
			.map(Sample::place)
			.collect();
		if let Some(heights) = elevation::above_sea(&self.readings, &places) {
			for (sample, height) in track.samples[self.settled..].iter_mut().zip(heights) {
				sample.height = Some(height);
			}
		}
		let began = DateTime::<Utc>::from_timestamp_millis(self.begun)?;
		let mut workout = match self.setup.resumed.as_deref() {
			Some((workout, _)) => workout.clone(),
			None => Workout {
				id: self.setup.id.clone(),
				activity: self.setup.activity.id.clone(),
				..Workout::new(&self.setup.activity.id, began, Duration::zero())
			},
		};
		if workout.id.is_empty() {
			workout.id = super::new_id();
		}
		workout.ended_at = workout.started_at + Duration::milliseconds(total);
		if self.setup.options.alone {
			workout.origin = Origin::Automatic;
		}
		let weight = self.setup.options.weight_kg;
		workout.measure(&track, &self.setup.activity, weight);
		if workout.activity == activity::AUTO {
			workout.activity = classify(&workout).into();
			workout.burn(activities.get(&workout.activity), weight);
		}
		Some((workout, track))
	}
}

/// What somebody was doing, by how fast, how steep and with how many steps.
fn classify(workout: &Workout) -> &'static str {
	const RUNNING_FROM: f64 = 7.0 / 3.6;
	const RUNNING_STEPS: f64 = 120.0;
	const HIKING_FROM_M: f64 = 1000.0;
	const HIKING_PER_KM: f64 = 25.0;
	if workout.speed() >= RUNNING_FROM {
		if workout.cadence() >= RUNNING_STEPS {
			activity::RUNNING
		} else {
			activity::CYCLING
		}
	} else if workout.distance_m >= HIKING_FROM_M
		&& (workout.ascent_m + workout.descent_m) / (workout.distance_m / 1000.0) > HIKING_PER_KM
	{
		activity::HIKING
	} else {
		activity::WALKING
	}
}

fn local(ms: i64) -> DateTime<Local> {
	DateTime::<Utc>::from_timestamp_millis(ms)
		.unwrap_or_default()
		.with_timezone(&Local)
}

/// Whether the countdown says this many seconds: every one at the end, and
/// fewer the longer it still is.
fn is_said(left: i64) -> bool {
	match left {
		1..=10 => true,
		11..=60 => left % 5 == 0,
		61..=600 => left % 15 == 0,
		_ => left % 30 == 0,
	}
}

fn countdown(left: i64) -> String {
	if left <= 10 {
		left.to_string()
	} else {
		units::spoken_time(left * 1000, true)
	}
}

#[cfg(test)]
mod tests;

//! A persistent work/break clock that follows task work: a work interval runs
//! while a task is being worked on, and a break runs by itself. Task work
//! remains in WorkLog.
use crate::task_work::{Session, WorkLog};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
	#[default]
	Work,
	Break,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pomodoro {
	pub work_minutes: u32,
	pub break_minutes: u32,
	pub phase: Phase,
	pub remaining: u64,
	pub work_seconds: u64,
	pub break_seconds: u64,
	pub running_since: Option<DateTime<Utc>>,
	/// When work last stopped mid-interval. Work that starts again after a
	/// break's worth of time begins a fresh interval rather than finishing a
	/// stale one.
	pub paused_at: Option<DateTime<Utc>>,
	/// The task to resume after a break; never itself an active work session.
	pub target: Option<Session>,
}
impl Default for Pomodoro {
	fn default() -> Self {
		Self {
			work_minutes: 25,
			break_minutes: 5,
			phase: Phase::Work,
			remaining: 25 * 60,
			work_seconds: 0,
			break_seconds: 0,
			running_since: None,
			paused_at: None,
			target: None,
		}
	}
}
impl Pomodoro {
	pub fn running(&self) -> bool {
		self.running_since.is_some()
	}
	pub fn fresh(&self) -> bool {
		!self.running() && self.work_seconds == 0 && self.break_seconds == 0
	}
	pub fn duration(&self) -> u64 {
		u64::from(
			match self.phase {
				Phase::Work => self.work_minutes,
				Phase::Break => self.break_minutes,
			}
			.clamp(1, 180),
		) * 60
	}
	/// Consume actual elapsed time, splitting the task log at exact boundaries
	/// even when ticks are late or the application was closed for a while.
	pub fn advance(
		&mut self,
		log: &mut WorkLog,
		now: DateTime<Utc>,
		eligible: impl Fn(&str) -> bool,
	) -> bool {
		let Some(mut cursor) = self.running_since else {
			return false;
		};
		let mut elapsed = (now - cursor).num_seconds().max(0) as u64;
		let mut transitioned = false;
		self.remaining = self.remaining.clamp(1, self.duration());
		while elapsed > 0 {
			let seconds = elapsed.min(self.remaining);
			match self.phase {
				Phase::Work => self.work_seconds = self.work_seconds.saturating_add(seconds),
				Phase::Break => self.break_seconds = self.break_seconds.saturating_add(seconds),
			}
			self.remaining -= seconds;
			elapsed -= seconds;
			cursor += Duration::seconds(seconds as i64);
			if self.remaining == 0 {
				transitioned = true;
				match self.phase {
					Phase::Work => {
						self.target = log.active().cloned();
						log.stop_all(cursor);
						self.phase = Phase::Break;
					}
					Phase::Break => {
						self.phase = Phase::Work;
						self.resume_task(log, cursor, &eligible);
					}
				}
				self.remaining = self.duration();
			}
		}
		self.running_since = Some(cursor);
		transitioned
	}
	pub fn resume_task(
		&mut self,
		log: &mut WorkLog,
		now: DateTime<Utc>,
		eligible: impl Fn(&str) -> bool,
	) {
		if let Some(target) = &self.target {
			if eligible(&target.task_key) {
				log.start(
					target.task_key.clone(),
					target.task_title.clone(),
					target.block_key.clone(),
					now,
				);
			} else {
				self.target = None;
			}
		}
	}
	/// Run the clock because work has started. A break gives way to work, and
	/// a work interval left alone for a break's length starts over.
	pub fn start(&mut self, now: DateTime<Utc>) {
		if self.running() {
			return;
		}
		if self.phase == Phase::Break || self.stale(now) {
			self.phase = Phase::Work;
			self.remaining = self.duration();
		}
		self.running_since = Some(now);
		self.paused_at = None;
	}
	/// Whether work has been stopped long enough that the next work starts a
	/// fresh interval.
	pub fn stale(&self, now: DateTime<Utc>) -> bool {
		!self.running()
			&& self.paused_at.is_some_and(|paused| {
				(now - paused).num_seconds() >= i64::from(self.break_minutes.clamp(1, 180)) * 60
			})
	}
	/// What the next work starts from: the paused interval, or a fresh one.
	pub fn resumes_fresh(&self, now: DateTime<Utc>) -> bool {
		!self.running() && (self.phase == Phase::Break || self.stale(now) || self.fresh())
	}
	/// Hold the clock because work has stopped.
	pub fn pause(&mut self, now: DateTime<Utc>) {
		if self.running() {
			self.running_since = None;
			self.paused_at = Some(now);
		}
	}
	/// End a break early and go back to the task it interrupted, if any.
	pub fn skip_break(
		&mut self,
		log: &mut WorkLog,
		now: DateTime<Utc>,
		eligible: impl Fn(&str) -> bool,
	) {
		if self.phase != Phase::Break {
			return;
		}
		self.phase = Phase::Work;
		self.remaining = self.duration();
		self.resume_task(log, now, eligible);
		self.running_since = log.active().is_some().then_some(now);
		self.paused_at = None;
	}
	/// Lengthen or shorten work or breaks. The interval under way keeps the
	/// time already spent in it.
	pub fn change_minutes(&mut self, work: bool, delta: i32) {
		let current = (self.phase == Phase::Work) == work;
		let spent = self.duration().saturating_sub(self.remaining);
		let minutes = if work {
			&mut self.work_minutes
		} else {
			&mut self.break_minutes
		};
		*minutes = (i64::from(*minutes) + i64::from(delta)).clamp(1, 180) as u32;
		if current {
			self.remaining = self.duration().saturating_sub(spent).max(1);
		}
	}
	pub fn reset(&mut self) {
		*self = Self {
			work_minutes: self.work_minutes,
			break_minutes: self.break_minutes,
			..Self::default()
		};
		self.remaining = self.duration();
	}
	/// Bring the clock up to `now`, then keep it in step with work: a work
	/// interval runs exactly while a task is being worked on, and work started
	/// during a break ends the break. Whether anything worth saving changed.
	pub fn follow_work(
		&mut self,
		log: &mut WorkLog,
		now: DateTime<Utc>,
		eligible: impl Fn(&str) -> bool,
	) -> bool {
		let mut changed = self.advance(log, now, &eligible);
		let working = log.active().is_some();
		let on_break = self.phase == Phase::Break;
		if working && (!self.running() || on_break) {
			if on_break {
				self.running_since = None;
			}
			self.start(now);
			changed = true;
		} else if !working && self.running() && !on_break {
			self.pause(now);
			changed = true;
		}
		changed
	}
	/// What the clock shows: which part of the cycle it is in and how long
	/// that part has left. Work that has started but not yet been seen by the
	/// clock already counts as work.
	pub fn status(&self, working: bool, now: DateTime<Utc>) -> Status {
		let work = u64::from(self.work_minutes.clamp(1, 180)) * 60;
		let (mode, remaining, total) = if self.running() && self.phase == Phase::Break {
			(Mode::Break, self.remaining, self.duration())
		} else if working || self.running() {
			if self.resumes_fresh(now) {
				(Mode::Work, work, work)
			} else {
				(Mode::Work, self.remaining, work)
			}
		} else if self.resumes_fresh(now) {
			(Mode::Fresh, work, work)
		} else {
			(Mode::Paused, self.remaining, self.duration())
		};
		Status {
			mode,
			remaining: remaining.min(total),
			total,
		}
	}
}

/// Which part of its cycle the clock is in, as it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
	/// Nothing under way: the next task starts a full work interval.
	Fresh,
	/// Work stopped part way through an interval.
	Paused,
	Work,
	Break,
}

/// The clock as it is shown: the part of the cycle and the time it has left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
	pub mode: Mode,
	/// Seconds left in this part of the cycle.
	pub remaining: u64,
	/// Seconds this part of the cycle lasts.
	pub total: u64,
}

impl Status {
	pub fn label(self) -> &'static str {
		match self.mode {
			Mode::Fresh => "Pomodoro",
			Mode::Paused => "Paused",
			Mode::Work => "Work",
			Mode::Break => "Break",
		}
	}
	/// The time left as `m:ss`.
	pub fn clock(self) -> String {
		format!("{}:{:02}", self.remaining / 60, self.remaining % 60)
	}
	/// How much of this part of the cycle has gone, from 0 to 1.
	pub fn spent(self) -> f32 {
		if self.mode == Mode::Fresh {
			return 0.0;
		}
		(1.0 - self.remaining as f32 / self.total.max(1) as f32).clamp(0.0, 1.0)
	}
	/// Whether the clock is counting down.
	pub fn active(self) -> bool {
		matches!(self.mode, Mode::Work | Mode::Break)
	}
	/// What the clock will do from `now`: the work left before the break, and
	/// the break itself. Nothing while it is not running.
	pub fn forecast(self, timer: &Pomodoro, now: DateTime<Utc>) -> Option<Forecast> {
		let left = Duration::seconds(self.remaining as i64);
		match self.mode {
			Mode::Work => {
				let pause = now + left;
				let length = Duration::minutes(i64::from(timer.break_minutes.clamp(1, 180)));
				Some(Forecast {
					work: Some((now, pause)),
					rest: (pause, pause + length),
				})
			}
			Mode::Break => Some(Forecast {
				work: None,
				rest: (now, now + left),
			}),
			Mode::Fresh | Mode::Paused => None,
		}
	}
}

/// The clock's next stretch of work and its break, as spans of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forecast {
	/// The work left before the break, while working.
	pub work: Option<(DateTime<Utc>, DateTime<Utc>)>,
	/// The coming break, or the one under way.
	pub rest: (DateTime<Utc>, DateTime<Utc>),
}

#[cfg(test)]
mod tests {
	use super::*;
	fn start() -> DateTime<Utc> {
		DateTime::from_timestamp(1000, 0).unwrap()
	}
	#[test]
	fn late_tick_splits_work_at_boundaries_and_counts_both_totals() {
		let now = start();
		let mut timer = Pomodoro {
			work_minutes: 1,
			break_minutes: 1,
			remaining: 60,
			running_since: Some(now),
			..Pomodoro::default()
		};
		let mut log = WorkLog::default();
		log.start("a".into(), "Task".into(), None, now);
		assert!(timer.advance(&mut log, now + Duration::seconds(150), |_| true));
		assert_eq!(
			(timer.work_seconds, timer.break_seconds, timer.remaining),
			(90, 60, 30)
		);
		assert_eq!(log.seconds("a", now + Duration::seconds(150)), 90);
		assert_eq!(
			log.sessions[0].stopped_at,
			Some(now + Duration::seconds(60))
		);
		assert_eq!(
			log.active().unwrap().started_at,
			now + Duration::seconds(120)
		);
	}
	#[test]
	fn completed_task_is_not_resumed_and_paused_time_is_excluded() {
		let now = start();
		let mut timer = Pomodoro {
			work_minutes: 1,
			break_minutes: 1,
			remaining: 60,
			running_since: Some(now),
			..Pomodoro::default()
		};
		let mut log = WorkLog::default();
		log.start("a".into(), "Task".into(), None, now);
		timer.advance(&mut log, now + Duration::seconds(60), |_| true);
		assert!(log.active().is_none());
		timer.running_since = None;
		timer.advance(&mut log, now + Duration::seconds(600), |_| true);
		assert_eq!(timer.break_seconds, 0);
		timer.running_since = Some(now + Duration::seconds(600));
		timer.advance(&mut log, now + Duration::seconds(660), |_| false);
		assert!(log.active().is_none());
		assert!(timer.target.is_none());
	}
	#[test]
	fn work_resumes_a_paused_interval_unless_it_has_gone_stale() {
		let now = start();
		let mut timer = Pomodoro {
			remaining: 600,
			..Pomodoro::default()
		};
		timer.start(now);
		timer.pause(now + Duration::seconds(10));
		timer.start(now + Duration::seconds(60));
		assert_eq!(timer.remaining, 600);
		timer.pause(now + Duration::seconds(70));
		// A break's length away from work is a break of its own.
		timer.start(now + Duration::seconds(70 + 5 * 60));
		assert_eq!(timer.remaining, 25 * 60);
		assert!(timer.running());
	}
	#[test]
	fn skipping_a_break_resumes_its_task_and_lengths_keep_time_spent() {
		let now = start();
		let mut log = WorkLog::default();
		let mut timer = Pomodoro {
			phase: Phase::Break,
			remaining: 120,
			running_since: Some(now),
			target: Some(Session {
				id: String::new(),
				task_key: "a".into(),
				task_title: "Task".into(),
				block_key: None,
				started_at: now,
				stopped_at: Some(now),
			}),
			..Pomodoro::default()
		};
		timer.skip_break(&mut log, now, |_| true);
		assert_eq!((timer.phase, timer.remaining), (Phase::Work, 25 * 60));
		assert!(timer.running() && log.running("a"));
		timer.remaining = 20 * 60;
		timer.change_minutes(true, 5);
		assert_eq!(timer.remaining, 25 * 60);
		timer.change_minutes(false, 2);
		assert_eq!((timer.break_minutes, timer.remaining), (7, 25 * 60));
		// Nothing to go back to: the clock waits for work.
		timer.phase = Phase::Break;
		timer.target = None;
		log.stop_all(now);
		timer.skip_break(&mut log, now, |_| true);
		assert!(!timer.running());
	}
	#[test]
	fn persistence_and_reset_preserve_settings() {
		let mut timer = Pomodoro {
			work_minutes: 10,
			break_minutes: 2,
			running_since: Some(start()),
			..Pomodoro::default()
		};
		timer.remaining = timer.duration();
		let restored: Pomodoro = toml::from_str(&toml::to_string(&timer).unwrap()).unwrap();
		assert_eq!(restored, timer);
		timer.reset();
		assert_eq!(
			(timer.remaining, timer.work_seconds, timer.break_seconds),
			(600, 0, 0)
		);
		assert!(!timer.running());
	}
}

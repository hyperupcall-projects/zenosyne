//! Riding out a lost connection quietly.
//!
//! Background syncs fail every time the computer wakes from sleep or the
//! phone changes networks, until the connection comes back a few seconds
//! later. Nothing is lost meanwhile: what was loaded stays on screen, and
//! edits wait locally. So failing to reach a server is not an error straight
//! away. The app says it is retrying, tries again soon and then less often,
//! and only reports the outage once it has gone on for [`REPORT_AFTER`].

use std::time::Duration;

use chrono::{DateTime, Local};

/// How long a server can stay out of reach before it is worth a look.
pub const REPORT_AFTER: Duration = Duration::from_secs(10 * 60);
/// The wait before the first retry, long enough for the network to return.
const FIRST_RETRY: Duration = Duration::from_secs(5);
/// The longest wait between retries.
const LONGEST_RETRY: Duration = Duration::from_secs(60);

/// A retry to make after a wait. Only the newest one is made: see
/// [`Outage::take_retry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
	pub after: Duration,
	attempt: u64,
}

/// A run of failures to reach one server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outage {
	/// When the first failure of the current run happened.
	since: Option<DateTime<Local>>,
	/// Counts every failure ever, so a timer set for an earlier one, even in
	/// an earlier outage, cannot pass for the newest.
	attempts: u64,
	/// The retry waiting to be made.
	pending: Option<Retry>,
	/// The outage has already been reported by [`Self::report_due`].
	reported: bool,
}

impl Outage {
	/// The server could not be reached at `now`. The next try waits half as
	/// long as the server has been out of reach, from [`FIRST_RETRY`] up to
	/// [`LONGEST_RETRY`]: several failures at once ask for the same wait.
	pub fn failed(&mut self, now: DateTime<Local>) -> Retry {
		let since = *self.since.get_or_insert(now);
		let out = (now - since).to_std().unwrap_or_default();
		self.attempts += 1;
		let retry = Retry {
			after: (out / 2).clamp(FIRST_RETRY, LONGEST_RETRY),
			attempt: self.attempts,
		};
		self.pending = Some(retry);
		retry
	}

	/// The server answered: any outage is over.
	pub fn recovered(&mut self) {
		self.since = None;
		self.pending = None;
		self.reported = false;
	}

	/// The server is out of reach, as far as is known.
	pub fn ongoing(&self) -> bool {
		self.since.is_some()
	}

	/// The retry waiting to be made, if any.
	pub fn pending(&self) -> Option<Retry> {
		self.pending
	}

	/// Whether `retry`'s wait is over and it is still the one to make. Takes
	/// it, so the timers set for one outage make one attempt between them.
	pub fn take_retry(&mut self, retry: Retry) -> bool {
		if self.pending == Some(retry) {
			self.pending = None;
			true
		} else {
			false
		}
	}

	/// The outage has gone on for [`REPORT_AFTER`] by `now`.
	pub fn reportable(&self, now: DateTime<Local>) -> bool {
		self.since
			.is_some_and(|since| (now - since).to_std().is_ok_and(|out| out >= REPORT_AFTER))
	}

	/// True once per outage, when it first becomes [`Self::reportable`]: for
	/// a server that writes nothing new while it stays out of reach.
	pub fn report_due(&mut self, now: DateTime<Local>) -> bool {
		if self.reported || !self.reportable(now) {
			return false;
		}
		self.reported = true;
		true
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn at(seconds: i64) -> DateTime<Local> {
		DateTime::parse_from_rfc3339("2026-12-14T08:00:00-08:00")
			.unwrap()
			.with_timezone(&Local)
			+ chrono::Duration::seconds(seconds)
	}

	#[test]
	fn retries_come_soon_and_then_less_often() {
		let mut outage = Outage::default();
		let waits: Vec<u64> = [0, 5, 10, 20, 40, 80, 160, 300]
			.into_iter()
			.map(|second| outage.failed(at(second)).after.as_secs())
			.collect();
		assert_eq!(waits, [5, 5, 5, 10, 20, 40, 60, 60]);
	}

	#[test]
	fn several_failures_at_once_ask_for_one_retry() {
		let mut outage = Outage::default();
		let first = outage.failed(at(0));
		let second = outage.failed(at(0));
		assert_eq!(first.after, second.after);
		assert!(!outage.take_retry(first));
		assert!(outage.take_retry(second));
		assert!(!outage.take_retry(second));
	}

	#[test]
	fn an_answer_ends_the_outage_and_its_retries() {
		let mut outage = Outage::default();
		let retry = outage.failed(at(0));
		assert!(outage.ongoing());
		outage.recovered();
		assert!(!outage.ongoing());
		assert!(!outage.take_retry(retry));
		// A timer left from the last outage is not the next one's retry.
		let next = outage.failed(at(100));
		assert!(!outage.take_retry(retry));
		assert!(outage.take_retry(next));
	}

	#[test]
	fn an_outage_is_reported_once_it_has_gone_on_for_long() {
		let mut outage = Outage::default();
		assert!(!outage.reportable(at(0)));
		outage.failed(at(0));
		assert!(!outage.reportable(at(599)));
		assert!(!outage.report_due(at(599)));
		assert!(outage.reportable(at(600)));
		assert!(outage.report_due(at(600)));
		assert!(!outage.report_due(at(700)));
		assert!(outage.reportable(at(700)));

		outage.recovered();
		outage.failed(at(1000));
		assert!(!outage.report_due(at(1599)));
		assert!(outage.report_due(at(1600)));
	}
}

//! The list of writes sent and failed, for the activity log.

use super::*;

/// One write the log mentions: being sent, saved, or refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
	/// Increases with every entry, so a reader can ask for what is new.
	pub sequence: u64,
	pub at: DateTime<Local>,
	pub text: String,
	pub failed: bool,
}

pub(super) static LOG: Mutex<Vec<LogEntry>> = Mutex::new(Vec::new());

static LOG_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Log entries written after `sequence`, oldest first.
pub fn log_since(sequence: u64) -> Vec<LogEntry> {
	LOG.lock()
		.map(|log| {
			log.iter()
				.filter(|entry| entry.sequence > sequence)
				.cloned()
				.collect()
		})
		.unwrap_or_default()
}

pub(super) fn log_write(text: String, failed: bool) {
	if failed {
		log::warn!("Google: {text}");
	} else {
		log::info!("Google: {text}");
	}
	if let Ok(mut log) = LOG.lock() {
		log.push(LogEntry {
			sequence: LOG_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
			at: crate::clock::now(),
			text,
			failed,
		});
		let excess = log.len().saturating_sub(LOG_LIMIT);
		log.drain(..excess);
	}
}

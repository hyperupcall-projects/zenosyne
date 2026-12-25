//! Global errors retain their source state, but are announced only when changed.
use super::State;
use crate::calendar::google::{GoogleError, Kind};

#[derive(Debug)]
pub(crate) struct Entry {
	pub message: String,
	pub sign_in_again: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Errors {
	seen: [Option<String>; 9],
	pub entries: Vec<Entry>,
	pending_sign_in: Option<String>,
}

impl Errors {
	pub fn is_open(&self) -> bool {
		!self.entries.is_empty()
	}

	pub fn close(&mut self) {
		self.entries.clear();
	}

	pub fn dismiss_sign_in_errors(&mut self) {
		self.entries.retain(|entry| !entry.sign_in_again);
	}
}

pub(super) fn google_failure(state: &mut State, error: GoogleError) {
	let message = error.to_string();
	state.errors.pending_sign_in = (error.kind == Kind::InvalidGrant).then(|| message.clone());
	state.calendar.error = Some(message);
}

pub(crate) fn capture(state: &mut State) {
	// The dock keeps its task editor alive while hidden. Background failures
	// belong in the log, not in a modal on that otherwise invisible surface.
	let show_dialog = !state.task_creation_window;
	if !show_dialog {
		state.errors.close();
	}
	let sources = [
		&state.config_error,
		&state.calendar.error,
		&state.inbox.error,
		&state.routines.error,
		&state.habits.error,
		&state.notes.error,
		&state.accounts.error,
		&state.metrics.error,
		&state.dashboards.page.error,
	];
	let pending_sign_in = state.errors.pending_sign_in.take();
	let mut announced = Vec::new();
	for (seen, source) in state.errors.seen.iter_mut().zip(sources) {
		if seen == source {
			continue;
		}
		seen.clone_from(source);
		if let Some(message) = source {
			if !announced.contains(message) {
				log::error!("{message}");
				announced.push(message.clone());
			}
			if show_dialog {
				let sign_in_again = pending_sign_in.as_ref() == Some(message);
				if let Some(entry) = state
					.errors
					.entries
					.iter_mut()
					.find(|entry| &entry.message == message)
				{
					entry.sign_in_again |= sign_in_again;
				} else {
					state.errors.entries.push(Entry {
						message: message.clone(),
						sign_in_again,
					});
				}
			}
		}
	}
}

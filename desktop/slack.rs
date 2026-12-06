//! Tells the Slack bridge what Slack should show while a time block or a
//! routine is under way (see `zenosyne_core::slack`).
//!
//! The side panel, the one long-running instance, checks every few seconds
//! and sends what it wants over the bridge's socket whenever that changes,
//! and again every [`HEARTBEAT`] while it wants anything. The bridge undoes
//! its changes once it stops hearing from Zenosyne, so a closed or crashed app
//! does not leave the status set.

use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use iced::Task;

use crate::app::{Message, Screen, State};
use crate::blocking;
pub use zenosyne_core::slack::{Focus, Wanted};

/// How often what is happening is checked.
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// How often an unchanged request is repeated, to show the bridge Zenosyne is
/// still running. The bridge gives up after a minute without one.
const HEARTBEAT: Duration = Duration::from_secs(20);

/// How long the bridge gets to answer.
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub struct Presence {
	/// Set in the side panel. The task popover is its own short-lived
	/// process and must not report.
	pub active: bool,
	checking: bool,
	sending: bool,
	/// What the bridge last accepted, and when.
	sent: Option<(Wanted, Instant)>,
	/// Whether the bridge being unreachable has been logged since it last
	/// answered.
	unreachable_logged: bool,
}

#[derive(Debug, Clone)]
pub enum Action {
	Poll,
	/// When the time block under way ends, read from the day cache.
	Checked(Result<Option<DateTime<Local>>, String>),
	Sent(Wanted, Result<(), String>),
}

fn msg(action: Action) -> Message {
	Message::Slack(action)
}

/// Whether the poll subscription should run: while a change is wanted, or
/// one the bridge accepted still has to be undone.
pub fn needs_poll(state: &State) -> bool {
	let settings = &state.config.slack;
	state.slack.active
		&& (settings.status_when.any()
			|| settings.pause_notifications_when.any()
			|| state
				.slack
				.sent
				.as_ref()
				.is_some_and(|(wanted, _)| !wanted.is_empty()))
}

/// Whether a routine is in progress on screen.
pub fn in_routine(state: &State) -> bool {
	state.screen == Screen::Routines && state.routines.flow.is_some()
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Poll => {
			if state.slack.checking || !needs_poll(state) {
				return Task::none();
			}
			let Some(database) = zenosyne_core::task_db::path() else {
				return Task::none();
			};
			state.slack.checking = true;
			let settings = state.config.calendar.clone();
			blocking::run(move || {
				zenosyne_core::slack::time_block_until(&database, &settings, crate::clock::now())
			})
			.map(|result| msg(Action::Checked(result)))
		}
		Action::Checked(result) => {
			state.slack.checking = false;
			let time_block_until = match result {
				Ok(until) => until,
				Err(error) => {
					// Better to keep what Slack shows than to clear it
					// because one read failed.
					log::warn!("could not read the time blocks for Slack: {error}");
					return Task::none();
				}
			};
			let focus = Focus {
				time_block_until,
				routine: in_routine(state),
			};
			let wanted = state.config.slack.wanted(focus, crate::clock::now());
			send_if_due(state, wanted)
		}
		Action::Sent(wanted, result) => {
			state.slack.sending = false;
			match result {
				Ok(()) => {
					state.slack.sent = Some((wanted, Instant::now()));
					state.slack.unreachable_logged = false;
				}
				Err(error) => {
					if !state.slack.unreachable_logged {
						state.slack.unreachable_logged = true;
						log::warn!("could not reach the Slack bridge: {error}");
					}
				}
			}
			Task::none()
		}
	}
}

/// Whether `wanted` should be sent, given what the bridge last accepted.
fn due(sent: Option<&(Wanted, Instant)>, wanted: &Wanted, now: Instant) -> bool {
	match sent {
		None => !wanted.is_empty(),
		Some((last, at)) => {
			last != wanted || (!wanted.is_empty() && now.duration_since(*at) >= HEARTBEAT)
		}
	}
}

fn send_if_due(state: &mut State, wanted: Wanted) -> Task<Message> {
	if state.slack.sending || !due(state.slack.sent.as_ref(), &wanted, Instant::now()) {
		return Task::none();
	}
	state.slack.sending = true;
	let request = match serde_json::to_string(&wanted) {
		Ok(request) => request,
		Err(error) => {
			state.slack.sending = false;
			log::warn!("could not encode the Slack request: {error}");
			return Task::none();
		}
	};
	blocking::run(move || {
		let reply =
			crate::ipc::request_with_timeout(zenosyne_core::slack::SOCKET, &request, TIMEOUT)
				.map_err(|error| format!("{error:#}"))?;
		if reply.trim() == crate::ipc::OK {
			Ok(())
		} else {
			Err(format!("the Slack bridge answered {reply:?}"))
		}
	})
	.map(move |result: Result<(), String>| msg(Action::Sent(wanted.clone(), result)))
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::slack::Status;

	fn status(until: i64) -> Wanted {
		Wanted {
			status: Some(Status {
				text: "Focusing with Zenosyne".into(),
				emoji: ":person_in_lotus_position:".into(),
				until,
			}),
			pause_until: None,
		}
	}

	#[test]
	fn requests_are_sent_on_change_and_repeated_only_while_something_is_wanted() {
		let now = Instant::now();
		assert!(!due(None, &Wanted::default(), now), "nothing to undo");
		assert!(due(None, &status(1), now));

		let sent = (status(1), now);
		assert!(!due(Some(&sent), &status(1), now + Duration::from_secs(5)));
		assert!(due(Some(&sent), &status(2), now + Duration::from_secs(5)));
		assert!(due(Some(&sent), &status(1), now + HEARTBEAT));
		assert!(due(Some(&sent), &Wanted::default(), now), "undo at once");

		let cleared = (Wanted::default(), now);
		assert!(!due(
			Some(&cleared),
			&Wanted::default(),
			now + HEARTBEAT * 3
		));
	}

	#[test]
	fn the_poll_runs_until_the_last_change_is_undone() {
		let mut state = State::blank();
		state.slack.active = true;
		assert!(!needs_poll(&state));
		state.config.slack.pause_notifications_when.routine = true;
		assert!(needs_poll(&state));
		state.config.slack.pause_notifications_when.routine = false;
		state.slack.sent = Some((status(1), Instant::now()));
		assert!(needs_poll(&state), "the status still has to be cleared");
		state.slack.sent = Some((Wanted::default(), Instant::now()));
		assert!(!needs_poll(&state));
		state.config.slack.status_when.time_block = true;
		state.slack.active = false;
		assert!(!needs_poll(&state), "only the side panel reports");
	}
}

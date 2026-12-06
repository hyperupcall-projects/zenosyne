//! Picking out several events on the day grid with Ctrl or Shift and a
//! click, and moving them together.
use std::collections::VecDeque;

use chrono::{DateTime, Duration, Local};

use super::{EventMessage, State};
use crate::app::Message;
use crate::calendar::{self, Event};
use iced::Task;

/// How a click adds to the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
	/// Ctrl and a click: add the event, or take it out again.
	Toggle,
	/// Shift and a click: every event from the one clicked before to this
	/// one, by start time, the way a spreadsheet selects a range of cells.
	Range,
}

/// The events picked out on the day grid.
#[derive(Debug, Default)]
pub struct Selection {
	/// The selected events, in the order they were picked.
	pub ids: Vec<String>,
	/// The event clicked last, where a Shift-click range starts.
	pub anchor: Option<String>,
	/// How many minutes the selection is being dragged, while it is.
	pub shift: Option<i32>,
	/// Moved tasks waiting their turn: a task is saved one at a time.
	queue: VecDeque<(String, DateTime<Local>, DateTime<Local>)>,
}

impl Selection {
	/// Lets go of the selection and of where a range would start.
	pub fn clear(&mut self) {
		self.ids.clear();
		self.anchor = None;
		self.shift = None;
	}
}

/// Whether an event can be picked out to move: a timed event the grid lets
/// you drag on its own.
fn movable(state: &State, event: &Event) -> bool {
	!event.all_day
		&& !event.details.sending
		&& !calendar::deadline::is_marker(event)
		&& !state.calendar.search.hides_details(event)
		&& (!event.is_task() || event.is_calendar_task())
}

fn movable_id(state: &State, id: &str) -> bool {
	state
		.calendar
		.event(id)
		.is_some_and(|event| movable(state, event))
}

/// The events the grid shows from `from` to `to`, both included, in order of
/// their start. Tasks drawn inside a time block move with it, so they are
/// left out.
fn range(state: &State, from: &str, to: &str) -> Vec<String> {
	let (Some(from), Some(to)) = (state.calendar.event(from), state.calendar.event(to)) else {
		return Vec::new();
	};
	let (low, high) = if from.start <= to.start {
		(from.start, to.start)
	} else {
		(to.start, from.start)
	};
	let settings = &state.config.calendar;
	let hour = settings.day_start_hour();
	let (first, last) = (calendar::day_at(low, hour), calendar::day_at(high, hour));
	let mut found: Vec<&Event> = first
		.iter_days()
		.take_while(|day| *day <= last)
		.flat_map(|day| {
			state
				.calendar
				.timed_events_on(day, settings)
				.into_iter()
				.filter(move |event| state.calendar.search_shows(event, day, settings))
		})
		.filter(|event| (low..=high).contains(&event.start) && movable(state, event))
		.collect();
	found.sort_by(|a, b| (a.start, a.end, &a.id).cmp(&(b.start, b.end, &b.id)));
	found.dedup_by(|a, b| a.id == b.id);
	found.into_iter().map(|event| event.id.clone()).collect()
}

/// Ctrl or Shift and a click on `id`. Its details card, if open, closes: the
/// event it showed counts as clicked before, so Ctrl-clicking a second event
/// selects both.
pub(super) fn select(state: &mut State, id: String, mode: SelectMode) -> Task<Message> {
	if !movable_id(state, &id) {
		return Task::none();
	}
	let mut selection = std::mem::take(&mut state.calendar_selection);
	let open = state
		.calendar
		.open_event
		.clone()
		.filter(|open| movable_id(state, open));
	let close = if state.calendar_details_open() {
		super::on_event::update(state, EventMessage::EventClosed)
	} else {
		Task::none()
	};
	match mode {
		SelectMode::Toggle => {
			if selection.ids.is_empty()
				&& let Some(open) = open.filter(|open| *open != id)
			{
				selection.ids.push(open);
			}
			match selection.ids.iter().position(|other| *other == id) {
				Some(index) => {
					selection.ids.remove(index);
				}
				None => selection.ids.push(id.clone()),
			}
			selection.anchor = Some(id);
		}
		SelectMode::Range => {
			let from = selection
				.anchor
				.clone()
				.or(open)
				.filter(|from| movable_id(state, from));
			match from {
				Some(from) => {
					selection.ids = range(state, &from, &id);
					selection.anchor = Some(from);
				}
				None => {
					selection.ids = vec![id.clone()];
					selection.anchor = Some(id);
				}
			}
		}
	}
	selection.shift = None;
	state.calendar_selection = selection;
	close
}

/// The selection is being dragged `minutes` from where it was.
pub(super) fn dragged(state: &mut State, minutes: Option<i32>) -> Task<Message> {
	state.calendar_dragging = minutes.is_some();
	state.calendar_selection.shift = minutes;
	Task::none()
}

/// The selection was let go `minutes` from where it was. Each event keeps
/// its length, and only these occurrences move, without asking about the
/// rest of a series, an All-day pair's other half or emailing guests: those
/// are asked of one event at a time.
pub(super) fn moved(state: &mut State, minutes: i32) -> Task<Message> {
	state.calendar_dragging = false;
	state.calendar_selection.shift = None;
	if minutes == 0 || state.calendar.pending_move.is_some() {
		return Task::none();
	}
	let delta = Duration::minutes(i64::from(minutes));
	let mut tasks = Vec::new();
	for id in state.calendar_selection.ids.clone() {
		let Some(event) = state
			.calendar
			.event(&id)
			.filter(|event| movable(state, event))
			.cloned()
		else {
			continue;
		};
		let (start, end) = (event.start + delta, event.end + delta);
		if event.task_ref().is_some() {
			state.calendar_selection.queue.push_back((id, start, end));
			continue;
		}
		if !state.calendar.begin_time_change(&id, start, end) {
			continue;
		}
		tasks.push(super::on_event::write_event_time(
			state,
			event,
			start,
			end,
			calendar::SaveScope::Current,
			false,
		));
	}
	tasks.push(pump(state));
	Task::batch(tasks)
}

/// Saves the next moved task once nothing else is being saved.
pub(super) fn pump(state: &mut State) -> Task<Message> {
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	while let Some((id, start, end)) = state.calendar_selection.queue.pop_front() {
		if state.calendar.event(&id).is_some() {
			return crate::timeblocking::update(
				state,
				crate::timeblocking::Action::Schedule(id, start, end),
			);
		}
	}
	Task::none()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn state() -> State {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		state
	}

	fn select_all(state: &mut State, clicks: &[(&str, SelectMode)]) -> Vec<String> {
		for (id, mode) in clicks {
			let _ = select(state, (*id).into(), *mode);
		}
		state.calendar_selection.ids.clone()
	}

	#[test]
	fn ctrl_clicks_add_and_take_out_events() {
		let mut state = state();
		use SelectMode::Toggle;
		assert_eq!(
			select_all(&mut state, &[("standup", Toggle), ("review", Toggle)]),
			["standup", "review"]
		);
		assert_eq!(select_all(&mut state, &[("standup", Toggle)]), ["review"]);
		// An all-day event is not on the grid to drag.
		assert_eq!(select_all(&mut state, &[("all-day", Toggle)]), ["review"]);
	}

	#[test]
	fn a_ctrl_click_while_a_card_is_open_selects_its_event_too() {
		let mut state = state();
		state.calendar.open_event = Some("lunch".into());
		assert_eq!(
			select_all(&mut state, &[("review", SelectMode::Toggle)]),
			["lunch", "review"]
		);
		assert!(state.calendar.open_event.is_none(), "the card closes");
	}

	#[test]
	fn a_shift_click_selects_everything_between_by_start_time() {
		let mut state = state();
		assert_eq!(
			select_all(
				&mut state,
				&[
					("review", SelectMode::Toggle),
					("standup", SelectMode::Range)
				]
			),
			["standup", "deep", "lunch", "review"]
		);
		// The range starts from the same place on a second Shift-click.
		assert_eq!(
			select_all(&mut state, &[("lunch", SelectMode::Range)]),
			["lunch", "review"]
		);
	}

	#[test]
	fn a_shift_click_after_opening_an_event_starts_from_it() {
		let mut state = state();
		let _ =
			super::super::on_event::update(&mut state, EventMessage::EventOpened("deep".into()));
		assert_eq!(
			select_all(&mut state, &[("lunch", SelectMode::Range)]),
			["deep", "lunch"]
		);
	}

	#[test]
	fn letting_go_moves_every_selected_event_by_the_same_amount() {
		let mut state = state();
		let before: Vec<_> = ["standup", "lunch"]
			.map(|id| {
				let event = state.calendar.event(id).unwrap();
				(event.start, event.end)
			})
			.into();
		let _ = select_all(
			&mut state,
			&[
				("standup", SelectMode::Toggle),
				("lunch", SelectMode::Toggle),
			],
		);
		let _ = dragged(&mut state, Some(30));
		assert!(state.calendar_dragging);
		let _ = moved(&mut state, 30);
		assert!(!state.calendar_dragging);
		assert_eq!(state.calendar_selection.shift, None);
		for (id, (start, end)) in ["standup", "lunch"].into_iter().zip(before) {
			let event = state.calendar.event(id).unwrap();
			assert_eq!(event.start, start + Duration::minutes(30), "{id}");
			assert_eq!(event.end, end + Duration::minutes(30), "{id}");
		}
		let review = state.calendar.event("review").unwrap();
		assert_eq!(review.start.format("%H:%M").to_string(), "14:00");
		// They stay selected, to be moved again.
		assert_eq!(state.calendar_selection.ids, ["standup", "lunch"]);
	}

	#[test]
	fn opening_or_closing_an_event_lets_go_of_the_selection() {
		let mut state = state();
		let _ = select_all(
			&mut state,
			&[
				("standup", SelectMode::Toggle),
				("lunch", SelectMode::Toggle),
			],
		);
		let _ =
			super::super::on_event::update(&mut state, EventMessage::EventOpened("review".into()));
		assert!(state.calendar_selection.ids.is_empty());
		assert_eq!(state.calendar_selection.anchor.as_deref(), Some("review"));
		let _ = super::super::on_event::update(&mut state, EventMessage::EventClosed);
		assert_eq!(state.calendar_selection.anchor, None);
	}
}

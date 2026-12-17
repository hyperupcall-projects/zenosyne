//! Clock rail controller for the desktop planning panel.
use crate::{
	app::{CalendarMessage, Message, State},
	blocking,
	calendar::{EditDraft, Event},
};
use iced::Task;
use zenosyne_core::timeblocking::planner as plan;

#[derive(Default)]
pub struct Workspace {
	pub gap: Option<(u8, i64, i64)>,
	pub item: Option<String>,
	pub menu: Option<u8>,
	/// The stream whose name is being typed, with `name` holding the draft.
	pub renaming: Option<u8>,
	pub name: String,
	pub draft: Option<EditDraft>,
	pub saving: bool,
	pub resize: Option<Resize>,
	pub error: Option<String>,
}

/// An item's edge being dragged on the rail. The stream is drawn as it will
/// be saved while the pointer is down, and saved once it is let go.
#[derive(Clone, Debug, PartialEq)]
pub struct Resize {
	pub id: String,
	/// The top edge, which moves the start and keeps the end.
	pub start_edge: bool,
	/// How far the pointer was from the edge when it took hold, in pixels,
	/// so the edge does not jump to the pointer.
	pub grab: f32,
	/// Where the edge was before the drag, in minutes from the block start.
	pub from: i64,
	/// Where the edge is now.
	pub to: i64,
	/// Let go and being saved: the preview stays until the save lands.
	pub released: bool,
}

/// The shortest an item can be dragged to, in minutes.
pub const MIN_MINUTES: i64 = 5;

#[derive(Debug, Clone)]
pub enum Action {
	Gap(u8, i64, i64),
	Item(String),
	Menu(u8),
	Rename(u8),
	CancelRename,
	Name(String),
	CloseInline,
	Field(plan::Field),
	SaveTime,
	Apply(plan::Edit),
	/// Take hold of an item's edge: `(id, start_edge, grab)`.
	StartResize(String, bool, f32),
	/// The dragged edge is under this minute now.
	ResizeTo(i64),
	EndResize,
	CancelResize,
	Drop(u8, i64),
	Saved {
		block: String,
		inserted: Option<String>,
		timed_item: Option<String>,
		result: Result<Vec<Event>, String>,
	},
}

fn message(action: Action) -> Message {
	Message::TimeBlocking(super::Action::ClockRail(action))
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let action = match action {
		Action::Saved {
			block,
			inserted,
			timed_item,
			result,
		} => return finish(state, &block, inserted, timed_item, result),
		action => action,
	};
	let Some(block_id) = state.timeblocking.block.clone() else {
		return Task::none();
	};
	let Some(block) = super::event(state, &block_id).cloned() else {
		return Task::none();
	};
	match action {
		Action::Gap(stream, start, end) => {
			let rail = &mut state.timeblocking.planner;
			rail.gap = (rail.gap != Some((stream, start, end))).then_some((stream, start, end));
			rail.item = None;
			rail.draft = None;
			rail.menu = None;
			// Picking where something goes is the first step of adding it.
			if rail.gap.is_some() {
				return iced::widget::operation::focus(iced::widget::Id::new(super::TODO_INPUT));
			}
		}
		Action::Item(id) => {
			if state.timeblocking.planner.item.as_deref() == Some(&id) {
				return update(state, Action::CloseInline);
			}
			let draft = item_draft(state, &block, &id);
			let rail = &mut state.timeblocking.planner;
			rail.gap = None;
			rail.item = draft.as_ref().map(|_| id);
			rail.draft = draft;
			rail.menu = None;
		}
		Action::Menu(stream) => {
			let rail = &mut state.timeblocking.planner;
			rail.menu = (rail.menu != Some(stream)).then_some(stream);
		}
		Action::Rename(stream) => {
			let tasks = super::assigned_all(state, &block);
			let name = plan::lanes(&block, &tasks)
				.into_iter()
				.find(|lane| lane.id == stream)
				.map(|lane| lane.name);
			let rail = &mut state.timeblocking.planner;
			if let Some(name) = name {
				rail.renaming = Some(stream);
				rail.name = name;
				rail.menu = None;
			}
		}
		Action::CancelRename => state.timeblocking.planner.renaming = None,
		Action::Name(name) => state.timeblocking.planner.name = name,
		Action::CloseInline => {
			let rail = &mut state.timeblocking.planner;
			rail.gap = None;
			rail.item = None;
			rail.draft = None;
		}
		Action::Field(field) => {
			if let Some(draft) = &mut state.timeblocking.planner.draft {
				plan::change_field(draft, field, block.start);
			}
		}
		Action::SaveTime => {
			let Some(draft) = &state.timeblocking.planner.draft else {
				return Task::none();
			};
			return update(
				state,
				Action::Apply(plan::Edit::Timing {
					id: draft.id.clone(),
					start: draft.start,
					minutes: (draft.end - draft.start).num_minutes(),
				}),
			);
		}
		Action::StartResize(id, start_edge, grab) => {
			let rail = &state.timeblocking.planner;
			if rail.saving || rail.resize.is_some() || !state.task_operations.busy.is_empty() {
				return Task::none();
			}
			let tasks = super::assigned_all(state, &block);
			let Some(entry) = plan::lanes(&block, &tasks)
				.into_iter()
				.flat_map(|lane| lane.items)
				.find(|entry| entry.task.id == id && !entry.task.details.sending)
			else {
				return Task::none();
			};
			let from = if start_edge { entry.start } else { entry.end };
			let rail = &mut state.timeblocking.planner;
			rail.menu = None;
			rail.error = None;
			rail.resize = Some(Resize {
				id,
				start_edge,
				grab,
				from,
				to: from,
				released: false,
			});
		}
		Action::ResizeTo(minute) => {
			let Some(resize) = state
				.timeblocking
				.planner
				.resize
				.as_ref()
				.filter(|resize| !resize.released)
			else {
				return Task::none();
			};
			let tasks = super::assigned_all(state, &block);
			let to = edge_limit(&plan::lanes(&block, &tasks), resize, minute);
			if let Some(resize) = &mut state.timeblocking.planner.resize {
				resize.to = to;
			}
		}
		Action::EndResize => {
			let Some(resize) = state
				.timeblocking
				.planner
				.resize
				.take_if(|resize| !resize.released)
			else {
				return Task::none();
			};
			if resize.to == resize.from {
				return Task::none();
			}
			let task = update(
				state,
				Action::Apply(plan::Edit::Resize {
					id: resize.id.clone(),
					start_edge: resize.start_edge,
					offset: resize.to,
				}),
			);
			// Keep showing the new length until the saved plan replaces it.
			let rail = &mut state.timeblocking.planner;
			if rail.saving {
				rail.resize = Some(Resize {
					released: true,
					..resize
				});
			}
			return task;
		}
		Action::CancelResize => {
			state
				.timeblocking
				.planner
				.resize
				.take_if(|resize| !resize.released);
		}
		Action::Drop(stream, offset) => {
			let Some(id) = super::drag::take_drag(state) else {
				return Task::none();
			};
			let tasks = super::assigned_all(state, &block);
			if !tasks.iter().any(|task| task.id == id) {
				state.timeblocking.planner.gap = Some((stream, offset, offset));
				let task = super::update(state, super::Action::Assign(id, block_id));
				if state.timeblocking.pending_recurring.is_none() {
					state.timeblocking.planner.gap = None;
				}
				return task;
			}
			return update(
				state,
				Action::Apply(plan::Edit::Move { id, stream, offset }),
			);
		}
		Action::Apply(edit) => {
			let rail = &mut state.timeblocking.planner;
			if rail.saving || !state.task_operations.busy.is_empty() {
				return Task::none();
			}
			rail.saving = true;
			rail.error = None;
			rail.menu = None;
			state.task_operations.busy.insert(block_id.clone());
			state.task_operations.revision += 1;
			let settings = state.config.calendar.clone();
			let events = state.calendar.events.clone();
			let (inserted, timed_item) = match &edit {
				plan::Edit::Insert { task, .. } => (Some(task.id.clone()), None),
				// The item editor, if open on it, shows the times it is saved with.
				plan::Edit::Timing { id, .. } | plan::Edit::Resize { id, .. } => {
					(None, Some(id.clone()))
				}
				_ => (None, None),
			};
			let join = if inserted.is_some() && !state.timeblocking.one_off {
				zenosyne_core::task_edit::Change::join_block_series(&block)
			} else {
				None
			};
			return blocking::run(move || {
				let changed = plan::save(&block, &events, &settings, edit)?;
				super::join_series(changed, &settings, join)
			})
			.map(move |result| {
				message(Action::Saved {
					block: block_id.clone(),
					inserted: inserted.clone(),
					timed_item: timed_item.clone(),
					result,
				})
			});
		}
		Action::Saved { .. } => unreachable!("handled before looking up the block"),
	}
	Task::none()
}

/// Keeps a dragged edge where the planner can put it: the start no earlier
/// than the item before it ends, and every item at least [`MIN_MINUTES`] long
/// unless it already was shorter.
fn edge_limit(lanes: &[plan::Lane<'_>], resize: &Resize, minute: i64) -> i64 {
	let Some((lane, index)) = lanes.iter().find_map(|lane| {
		lane.items
			.iter()
			.position(|entry| entry.task.id == resize.id)
			.map(|index| (lane, index))
	}) else {
		return resize.from;
	};
	let entry = &lane.items[index];
	let shortest = MIN_MINUTES.min(entry.end - entry.start).max(1);
	if resize.start_edge {
		let earliest = index.checked_sub(1).map_or(0, |i| lane.items[i].end);
		minute
			.min(entry.end - shortest)
			.max(earliest.min(entry.start))
	} else {
		minute.max(entry.start + shortest)
	}
}

/// The rail's items with a dragged edge applied, placed as saving it would
/// place them. Without a drag in progress the lanes are as saved.
pub fn previewed<'a>(
	block: &Event,
	tasks: &[&'a Event],
	resize: Option<&Resize>,
) -> Vec<plan::Lane<'a>> {
	let mut lanes = plan::lanes(block, tasks);
	let Some(resize) = resize.filter(|resize| resize.to != resize.from) else {
		return lanes;
	};
	let Ok(placed) = plan::preview(
		block,
		tasks,
		plan::Edit::Resize {
			id: resize.id.clone(),
			start_edge: resize.start_edge,
			offset: resize.to,
		},
	) else {
		return lanes;
	};
	for entry in lanes.iter_mut().flat_map(|lane| &mut lane.items) {
		if let Some((_, start, end)) = placed.iter().find(|(id, ..)| *id == entry.task.id) {
			entry.start = *start;
			entry.end = *end;
		}
	}
	lanes
}

fn item_draft(state: &State, block: &Event, id: &str) -> Option<EditDraft> {
	let tasks = super::assigned_all(state, block);
	plan::lanes(block, &tasks)
		.iter()
		.flat_map(|lane| &lane.items)
		.find(|entry| entry.task.id == id)
		.map(|entry| plan::draft(block, entry))
}

fn finish(
	state: &mut State,
	block: &str,
	mut inserted: Option<String>,
	timed_item: Option<String>,
	result: Result<Vec<Event>, String>,
) -> Task<Message> {
	state.task_operations.busy.remove_task(block);
	if let Ok(changed) = &result {
		for event in changed {
			if event.is_task() {
				let old = inserted.take().unwrap_or_else(|| event.id.clone());
				state.calendar.replace_task(&old, event);
			} else {
				state.calendar.replace_event(event);
				if let Some(draft) = &mut state.calendar.edit_draft
					&& draft.id == event.id
				{
					draft
						.options
						.block_streams
						.clone_from(&event.details.options.block_streams);
				}
			}
		}
	}
	if state.timeblocking.block.as_deref() == Some(block) {
		let saved_draft = timed_item
			.as_deref()
			.filter(|id| result.is_ok() && state.timeblocking.planner.item.as_deref() == Some(*id))
			.and_then(|id| item_draft(state, super::event(state, block)?, id));
		let rail = &mut state.timeblocking.planner;
		rail.saving = false;
		rail.resize = None;
		match result {
			Ok(_) => {
				rail.item = saved_draft.as_ref().map(|draft| draft.id.clone());
				rail.draft = saved_draft;
				rail.gap = None;
				rail.renaming = None;
			}
			Err(error) => rail.error = Some(error),
		}
	}
	Task::batch([
		crate::local_poll::refresh_calendar(state),
		Task::done(Message::Calendar(CalendarMessage::CalendarSyncRequested)),
	])
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{calendar, task_db::TaskData, timeblocking as tb};

	/// The sample block with two tasks end to end: "deep" for 30 minutes,
	/// then "other" for 20.
	fn two_planned() -> (State, Event) {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let block = state.calendar.event("standup").unwrap().clone();
		let mut other = state.calendar.event("deep").unwrap().clone();
		other.id = "other".into();
		state.calendar.add_event(other);
		for (index, (id, minutes)) in [("deep", 30), ("other", 20)].into_iter().enumerate() {
			let task = state.calendar.event_mut(id).unwrap();
			task.calendar_id = block.calendar_id.clone();
			task.details.task_data = Some(TaskData {
				id: 100 + index as i64,
				metadata: tb::Metadata {
					block: Some(tb::block_key(&block)),
					minutes,
					order: (index as i64) << 32,
					..Default::default()
				},
			});
		}
		let _ = tb::open(&mut state, block.id.clone());
		(state, block)
	}

	fn shown(state: &State, block: &Event) -> Vec<(String, i64, i64)> {
		let tasks = tb::assigned_all(state, block);
		previewed(block, &tasks, state.timeblocking.planner.resize.as_ref())
			.into_iter()
			.flat_map(|lane| lane.items)
			.map(|entry| (entry.task.id.clone(), entry.start, entry.end))
			.collect()
	}

	#[test]
	fn dragging_an_edge_moves_what_follows_before_anything_is_saved() {
		let (mut state, block) = two_planned();
		let saved = shown(&state, &block);
		assert_eq!(saved, [("deep".into(), 0, 30), ("other".into(), 30, 50)]);

		let _ = update(&mut state, Action::StartResize("deep".into(), false, 0.0));
		let resize = state.timeblocking.planner.resize.clone().unwrap();
		assert_eq!((resize.from, resize.to), (30, 30));
		let _ = update(&mut state, Action::ResizeTo(45));
		// The longer item pushes the next one along, as saving it would.
		assert_eq!(
			shown(&state, &block),
			[("deep".into(), 0, 45), ("other".into(), 45, 65)]
		);
		// An item is never dragged shorter than five minutes.
		let _ = update(&mut state, Action::ResizeTo(-20));
		assert_eq!(state.timeblocking.planner.resize.as_ref().unwrap().to, 5);
		// Escape puts everything back without saving.
		let _ = update(&mut state, Action::CancelResize);
		assert!(state.timeblocking.planner.resize.is_none());
		assert!(!state.timeblocking.planner.saving);
		assert_eq!(shown(&state, &block), saved);

		// The top edge stops where the item before it ends.
		let _ = update(&mut state, Action::StartResize("other".into(), true, 0.0));
		let _ = update(&mut state, Action::ResizeTo(10));
		assert_eq!(state.timeblocking.planner.resize.as_ref().unwrap().to, 30);
		// Letting go where it started saves nothing.
		let _ = update(&mut state, Action::EndResize);
		assert!(state.timeblocking.planner.resize.is_none());
		assert!(!state.timeblocking.planner.saving);
	}

	#[test]
	fn a_let_go_edge_keeps_its_preview_while_it_saves() {
		let (mut state, block) = two_planned();
		// The worker refuses a block that is still saving before it reaches
		// any storage, so nothing is written.
		state.calendar.event_mut(&block.id).unwrap().details.sending = true;
		let _ = update(&mut state, Action::StartResize("deep".into(), false, 0.0));
		let _ = update(&mut state, Action::ResizeTo(45));
		let _ = update(&mut state, Action::EndResize);
		let rail = &state.timeblocking.planner;
		assert!(rail.saving);
		assert!(rail.resize.as_ref().unwrap().released);
		// Nothing can take hold of an edge or move it until it lands.
		let _ = update(&mut state, Action::ResizeTo(60));
		let _ = update(&mut state, Action::StartResize("other".into(), false, 0.0));
		let _ = update(&mut state, Action::CancelResize);
		let resize = state.timeblocking.planner.resize.as_ref().unwrap();
		assert_eq!((resize.id.as_str(), resize.to), ("deep", 45));
		assert_eq!(
			shown(&state, &block),
			[("deep".into(), 0, 45), ("other".into(), 45, 65)]
		);
	}

	#[test]
	fn saving_timing_keeps_the_item_editor_open_with_the_saved_times() {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let block = state.calendar.event("standup").unwrap().clone();
		let task = state.calendar.event_mut("deep").unwrap();
		task.calendar_id = block.calendar_id.clone();
		task.details.task_data = Some(TaskData {
			id: 100,
			metadata: tb::Metadata {
				block: Some(tb::block_key(&block)),
				minutes: 30,
				..Default::default()
			},
		});
		let mut saved = task.clone();
		let metadata = &mut saved.details.task_data.as_mut().unwrap().metadata;
		metadata.block_gap = 15;
		metadata.minutes = 45;
		let _ = tb::open(&mut state, block.id.clone());
		let _ = update(&mut state, Action::Item(saved.id.clone()));
		assert_eq!(
			state.timeblocking.planner.draft.as_ref().unwrap().start,
			block.start
		);

		state.timeblocking.planner.saving = true;
		state.task_operations.busy.insert(block.id.clone());
		let _ = update(
			&mut state,
			Action::Saved {
				block: block.id.clone(),
				inserted: None,
				timed_item: Some(saved.id.clone()),
				result: Ok(vec![saved.clone()]),
			},
		);
		let rail = &state.timeblocking.planner;
		assert!(!rail.saving);
		assert_eq!(state.timeblocking.block.as_deref(), Some(block.id.as_str()));
		assert_eq!(rail.item.as_deref(), Some(saved.id.as_str()));
		let draft = rail.draft.as_ref().unwrap();
		assert_eq!(draft.start, block.start + chrono::Duration::minutes(15));
		assert_eq!(draft.end, block.start + chrono::Duration::minutes(60));
	}
}

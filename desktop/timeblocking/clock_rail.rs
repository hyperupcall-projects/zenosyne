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
	pub resizing: Option<ResizeGrip>,
	pub error: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct ResizeGrip {
	pub start: bool,
	pub point: iced::Point,
	pub offset: f32,
}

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
	StartResize(String, ResizeGrip),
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
		Action::StartResize(id, grip) => {
			state.timeblocking.planner.resizing = Some(grip);
			return super::update(state, super::Action::Drag(id, grip.point));
		}
		Action::Drop(stream, offset) => {
			let resizing = state.timeblocking.planner.resizing.take();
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
			let edit = match resizing {
				None => plan::Edit::Move { id, stream, offset },
				Some(grip) => plan::Edit::Resize {
					id,
					start_edge: grip.start,
					offset,
				},
			};
			return update(state, Action::Apply(edit));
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
				plan::Edit::Timing { id, .. } => (None, Some(id.clone())),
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

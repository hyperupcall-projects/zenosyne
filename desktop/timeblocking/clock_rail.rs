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
			result,
		} => return finish(state, &block, inserted, result),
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
			let tasks = super::assigned_all(state, &block);
			let lanes = plan::lanes(&block, &tasks);
			let draft = lanes
				.iter()
				.flat_map(|lane| &lane.items)
				.find(|entry| entry.task.id == id)
				.map(|entry| plan::draft(&block, entry));
			let rail = &mut state.timeblocking.planner;
			rail.gap = None;
			rail.item = draft.as_ref().map(|_| id);
			rail.draft = draft;
			rail.menu = None;
		}
		Action::Menu(stream) => {
			let tasks = super::assigned_all(state, &block);
			let name = plan::lanes(&block, &tasks)
				.into_iter()
				.find(|lane| lane.id == stream)
				.map(|lane| lane.name);
			let rail = &mut state.timeblocking.planner;
			rail.menu = (rail.menu != Some(stream)).then_some(stream);
			rail.name = name.unwrap_or_default();
		}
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
			let inserted = match &edit {
				plan::Edit::Insert { task, .. } => Some(task.id.clone()),
				_ => None,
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
					result,
				})
			});
		}
		Action::Saved { .. } => unreachable!("handled before looking up the block"),
	}
	Task::none()
}

fn finish(
	state: &mut State,
	block: &str,
	mut inserted: Option<String>,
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
		let rail = &mut state.timeblocking.planner;
		rail.saving = false;
		match result {
			Ok(_) => {
				rail.draft = None;
				rail.item = None;
				rail.gap = None;
			}
			Err(error) => rail.error = Some(error),
		}
	}
	Task::batch([
		crate::local_poll::refresh_calendar(state),
		Task::done(Message::Calendar(CalendarMessage::CalendarSyncRequested)),
	])
}

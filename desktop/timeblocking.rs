//! Desktop block planning and a compatibility router for planning UI actions.
//! Task forms, pending writes, and work tracking own their state separately.
use crate::calendar::ids;
use crate::{
	app::{Message, State},
	blocking,
	calendar::{self, Event},
	config::CalendarSettings,
};
use chrono::{DateTime, Local, NaiveDate, NaiveTime};
use iced::Task;
use zenosyne_core::calendar::google::GoogleError;
use zenosyne_core::task_edit::{self, Change};

pub use zenosyne_core::timeblocking::*;

pub(crate) mod clock_rail;
mod drag;
mod recurring;
#[cfg(test)]
use crate::focus::advance_pomodoro;
pub use crate::focus::current_task;
#[cfg(test)]
use crate::task_editor::end_keeping_length;
pub(crate) use drag::place_week_card;
pub(crate) use drag::week_drop_times;
use recurring::*;
pub use recurring::{minutes_in_block, repeats_on_its_own};

pub const PANEL_WIDTH: f32 = 400.0;
pub use crate::task_operations::{Busy, BusyKey};
use zenosyne_core::task_edit::MAX_TITLE_CHARS as MAX_TODO_CHARS;
/// The planning panel's field for typing a new task into the block.
pub const TODO_INPUT: &str = "time-block-todo";
/// What a recurring item being added to a time block is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurringItem {
	/// An occurrence of a recurring task, by event id.
	Task(String),
	/// A habit from the library, by id, with a repeating habit event.
	Habit(String),
}

/// A recurring task or habit waiting on whether its future occurrences stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRecurring {
	pub item: RecurringItem,
	pub block: String,
}

/// A one-off habit in a repeating block, waiting on whether it repeats with
/// the block, which ends the habit's own repeat from that day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingJoin {
	pub task: String,
	pub block: String,
}

/// A repeating task or habit dragged onto a time block on the calendar grid,
/// waiting on which of its occurrences go into the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingInto {
	/// The occurrence that was dragged, by event id.
	pub item: String,
	pub block: String,
}

pub use crate::focus::DistractionCause;

#[derive(Default)]
pub struct Workspace {
	pub planner: clock_rail::Workspace,
	/// The recurring item whose move into a block is being confirmed.
	pub pending_recurring: Option<PendingRecurring>,
	/// The repeating item dragged onto a block whose scope is being chosen.
	pub pending_into: Option<PendingInto>,
	/// The one-off habit whose repeating with its block is being confirmed.
	pub pending_join: Option<PendingJoin>,
	/// What is added to a repeating block goes in this occurrence only,
	/// rather than repeating with the block.
	pub one_off: bool,
	pub block: Option<String>,
	pub focus: Option<String>,
	/// The line being typed into the open time block, before it is saved.
	pub todo_draft: String,
	pub todo_error: Option<String>,
	/// Text that narrows the available tasks and habits in the block picker.
	pub available_query: String,
	/// Limit the available tasks to the current day.
	pub available_today_only: bool,
	/// Include tasks that already have a due time or calendar schedule.
	pub available_planned: bool,
	pub dragging: Option<String>,
	/// Where the pointer is while a task is being dragged, so the floating
	/// card can follow it. Only meaningful while `dragging` is set.
	pub drag_pointer: Option<iced::Point>,
	/// The surface whose coordinates `drag_pointer` uses.
	pub drag_window: Option<iced::window::Id>,
	/// What letting go of the task in the air would do right now, as found by
	/// asking the plan view under the pointer. It drives the drop preview, so
	/// the preview always agrees with where the task actually lands.
	pub drop_hover: Option<DropHover>,
	/// Text that narrows the backlog by task title or description.
	pub backlog_query: String,
	/// When set, the backlog shows only tasks from this Google Tasks list.
	pub backlog_list: Option<String>,
}
#[derive(Debug, Clone)]
pub struct WeekListPlacement {
	pub task: String,
	pub day: NaiveDate,
	pub target: Option<String>,
	pub after: bool,
}

/// The drop a plan view would make if the task in the air were let go now.
#[derive(Debug, Clone)]
pub struct DropHover {
	/// The day of the range view column or cell under the pointer. `None`
	/// when the view under it is the single day being planned.
	pub day: Option<NaiveDate>,
	pub action: Action,
}

/// Planning actions, including compatibility entry points for existing callers.
/// New task forms and work controls send their typed messages directly to the app.
// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Action {
	ClockRail(clock_rail::Action),
	ColorInput(String, String),
	SaveColor(String, String),
	/// Move the recurring item being confirmed into its block. `true` also
	/// deletes the item's future occurrences.
	MoveRecurring(bool),
	CancelRecurring,
	/// Add to a repeating block's occurrence only (`true`), or repeat with
	/// the block (`false`).
	OneOff(bool),
	/// Take a task repeating with its block out of it from this occurrence
	/// on: this occurrence and the later ones are deleted.
	StopRepeating(String),
	/// Have a one-off task or habit (first) in a repeating block (second)
	/// repeat with the block from this occurrence on.
	RepeatWithBlock(String, String),
	/// Go ahead with the habit waiting in [`Workspace::pending_join`].
	ConfirmRepeatWithBlock,
	CancelRepeatWithBlock,
	/// Put a task or habit dragged on the calendar grid (first) into a time
	/// block (second). One that repeats asks which occurrences go in first.
	IntoBlock(String, String),
	/// Put these occurrences of the item waiting in
	/// [`Workspace::pending_into`] into its block.
	IntoBlockScoped(calendar::SaveScope),
	CancelIntoBlock,
	View(String),
	Plan(String),
	CloseView,
	HideOverdue(bool),
	/// This task's due date field changed. Empty clears it.
	DueDate(String, String),
	/// This task's All-day control moved.
	DueAllDay(String, crate::calendar::all_day::Mode),
	/// This task's start time field changed.
	DueStart(String, String),
	/// This task's end time field changed.
	DueEnd(String, String),
	/// This task's deadline field changed. Empty clears it.
	Deadline(String, String),
	SaveDeadline(String),
	EditTitle,
	Schedule(String, DateTime<Local>, DateTime<Local>),
	DropTime(DateTime<Local>),
	RefreshBlock(String),
	BacklogDestination(Option<String>),
	/// The Google Tasks list triaged tasks are moved to, or `None` for the
	/// default.
	TriagedDestination(Option<String>),
	/// Require an estimate before a task can be triaged.
	RequireEstimate(bool),
	DefaultTaskMinutes(u32),
	/// Require a project before a task can be triaged.
	RequireProject(bool),
	/// Require a priority before a task can be triaged.
	RequirePriority(bool),
	Close,
	Details(String),
	CancelDrag,
	EditEstimate(String),
	CloseEstimate,
	Estimate(String),
	SaveEstimate(String),
	/// Give this task an estimate in minutes, without the estimate popup.
	SetEstimate(String, u32),
	/// Set or clear this task's deadline, without the deadline field.
	SetDeadline(String, Option<calendar::deadline::Deadline>),
	Backlog(String),
	BacklogPicker(String),
	MoveToBacklog(String, BacklogSection),
	/// Return a task to the inbox for review, clearing its schedule.
	MoveToInbox(String),
	/// Drop the dragged task into a backlog planning horizon.
	DropBacklogSection(BacklogSection),
	SetBacklogSection(String, BacklogSection),
	/// Confirm a task out of the Inbox and onto the triaged list.
	Triage(String),
	/// Remove a task from its block without deleting it or moving lists.
	Unassign(String),
	/// The backlog search box changed.
	BacklogQuery(String),
	/// Restrict the backlog to one task list, or all lists when `None`.
	BacklogList(Option<String>),
	/// Plan the task for this day, keeping its list.
	ScheduleDay(String, NaiveDate),
	Assign(String, String),
	/// The name being typed for an existing task changed.
	Title(String),
	/// Save the edited name of this task.
	SaveTitle(String),
	SaveDescription(String, String),
	/// Add a project to this task.
	ProjectAdd(String, u64),
	/// Remove a project from this task.
	ProjectRemove(String, u64),
	/// The project search box changed.
	ProjectQuery(String),
	/// Open or close the project picker for this task.
	ProjectPicker(String, bool),
	/// The label being typed for this task changed.
	LabelDraft(String),
	/// Add this label to the task.
	AddLabel(String, String),
	/// Remove a label from this task.
	RemoveLabel(String, String),
	/// Give this task a priority, or clear it.
	Priority(String, Option<Priority>),
	/// Set where this task happens, by `config::Place::id`, or clear it.
	Location(String, Option<u64>),
	/// The free-text todo being typed into a time block changed.
	TodoDraft(String),
	/// Save the typed line as a Google Task in this time block.
	AddTodo(String),
	/// The block picker's search box changed.
	AvailableQuery(String),
	AddHabit(String, String),
	/// Include available tasks from all dates, or only tasks dated today.
	AvailableAll(bool),
	/// Include planned tasks in the available-tasks list.
	AvailablePlanned(bool),
	Drag(String, iced::Point),
	/// The pointer moved while a task is being dragged, so the floating card
	/// can follow it.
	DragMoved(iced::Point),
	DropBlock(String),
	DropTask(String),
	/// A task row in the calendar, independent of the selected sidebar tab.
	DropCalendarTask(String),
	DropDay,
	/// Drop between two rows of a day's list. `after` names the row the gap
	/// follows (none for the top of the list), so the preview can show there.
	/// `start` is when the task would then begin: right after the timed row
	/// above, or ending as the timed row below starts. With no timed row on
	/// either side it goes on the day as a whole, as by [`Action::DropDay`].
	DropAt {
		after: Option<String>,
		start: Option<DateTime<Local>>,
	},
	/// Insert before/after a board card, or at the end of an empty/day column.
	DropWeekList {
		target: Option<String>,
		after: bool,
	},
	NewWeekTask,
	Saved(BusyKey, Result<Event, String>),
	SavedMany(BusyKey, Result<Vec<Event>, String>),
}
/// The tasks in `block`, in the order they are laid out (see
/// [`zenosyne_core::timeblocking::membership`]).
pub fn assigned_all<'a>(state: &'a State, block: &Event) -> Vec<&'a Event> {
	tasks_in(block, &state.calendar.events, day_start_hour(state))
}

/// The hour the planning day starts at, which decides which day an
/// occurrence counts towards.
pub fn day_start_hour(state: &State) -> u32 {
	state.config.calendar.day_start_hour()
}

/// The key of the loaded block `task` is in.
pub fn block_key_of(state: &State, task: &Event) -> Option<String> {
	block_of(task, &state.calendar.events, day_start_hour(state)).map(block_key)
}

/// Whether `block` repeats, so what goes in it is asked to repeat with it
/// or stay a one-off.
pub fn block_repeats(block: &Event) -> bool {
	block.details.recurring_event_id.is_some()
}
pub fn assigned<'a>(state: &'a State, block: &Event) -> Vec<&'a Event> {
	assigned_all(state, block)
}
/// The Google Tasks list a task belongs to, using the list title when it is known.
pub fn task_list_name(state: &State, calendar_id: &str) -> String {
	state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.id == calendar_id)
		.map(|calendar| calendar.name.trim())
		.filter(|name| !name.is_empty())
		.map(str::to_owned)
		.unwrap_or_else(|| {
			calendar_id
				.strip_prefix(ids::TASK_LIST)
				.filter(|id| !id.is_empty())
				.unwrap_or("Tasks")
				.to_owned()
		})
}

/// Whether `calendar_id` is the list that holds backlog tasks.
pub fn is_backlog_list(state: &State, calendar_id: &str) -> bool {
	if let Some(chosen) = &state.config.calendar.backlog_list {
		return ids::bare_list(chosen) == ids::bare_list(calendar_id);
	}
	let default = CalendarSettings::DEFAULT_BACKLOG_LIST;
	calendar_id
		.trim_start_matches("tasks:")
		.eq_ignore_ascii_case(default)
		|| state.calendar.calendars.iter().any(|calendar| {
			calendar.id == calendar_id
				&& calendar.is_task_list()
				&& calendar.name.trim().eq_ignore_ascii_case(default)
		})
}

/// Backlog order: soonest due first, then later ones, then tasks with no due
/// date. Ties keep the manual order.
pub fn backlog_order(event: &Event) -> (bool, Option<NaiveDate>, Option<NaiveTime>, i64) {
	let due = calendar::task_sort::due(event);
	(
		due.is_none(),
		due.map(|due| due.date),
		due.and_then(|due| due.time),
		metadata(event).order,
	)
}

pub fn close(state: &mut State) -> Task<Message> {
	// Closing the block's panel drops its inline draft with it.
	let block = state.timeblocking.block.clone();
	if state
		.calendar
		.edit_draft
		.as_ref()
		.zip(block.as_deref())
		.is_some_and(|(draft, block)| draft.id == block)
	{
		state.calendar.edit_draft = None;
	}
	state.timeblocking.block = None;
	state.timeblocking.planner = Default::default();
	state.timeblocking.focus = None;
	state.work_tracking.distraction_open = false;
	state.work_tracking.pomodoro_menu = false;
	state.work_tracking.end_menu = false;
	state.work_tracking.distraction_menu = None;
	state.work_tracking.session_edit = None;
	state.work_tracking.session_error = None;
	state.timeblocking.dragging = None;
	state.timeblocking.drag_pointer = None;
	state.timeblocking.available_query.clear();
	state.timeblocking.available_today_only = false;
	state.timeblocking.available_planned = false;
	// A save still in flight keeps the draft so its result can land on the same field.
	if !state.task_operations.busy.adding_todo() {
		state.timeblocking.todo_draft.clear();
		state.timeblocking.todo_error = None;
	}
	Task::none()
}
pub fn open(state: &mut State, id: String) -> Task<Message> {
	if state.timeblocking.block.as_deref() != Some(id.as_str()) {
		state.timeblocking.planner = Default::default();
		state.timeblocking.available_query.clear();
		state.timeblocking.available_today_only = false;
		state.timeblocking.available_planned = false;
		if !state.task_operations.busy.adding_todo() {
			state.timeblocking.todo_draft.clear();
			state.timeblocking.todo_error = None;
		}
	}
	state.timeblocking.focus = None;
	state.work_tracking.distraction_open = false;
	state.work_tracking.pomodoro_menu = false;
	state.work_tracking.end_menu = false;
	state.work_tracking.distraction_menu = None;
	// The panel edits the block in place, so it always opens with a live
	// draft of the block's own fields.
	state.calendar.edit_draft = event(state, &id).map(crate::calendar::EditDraft::from_event);
	state.timeblocking.block = Some(id);
	Task::none()
}

/// Resolve staged tasks without adding them to calendar snapshots or caches.
pub fn event<'a>(state: &'a State, id: &str) -> Option<&'a Event> {
	state
		.inbox
		.draft
		.as_ref()
		.and_then(|d| d.event.as_ref())
		.filter(|e| e.id == id)
		.or_else(|| state.calendar.event(id))
}

pub(crate) fn schedule_created(
	task: Event,
	settings: &CalendarSettings,
	start: DateTime<Local>,
	end: DateTime<Local>,
) -> Result<Event, String> {
	save(task, settings, Change::Time(start, end), 0)
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	// Triaging is a review step: the task cannot leave the Inbox until every
	// required field is filled in. Nothing is sent to Google when it is not.
	if let Action::Triage(id) = &action
		&& let Some(error) = triage_error(state, id)
	{
		state.inbox.error = Some(error);
		return Task::none();
	}
	state.inbox.error = None;
	// Set when the change puts a task in a recurring block, to repeat with it.
	let mut join = None;
	let (id, change) = match action {
		Action::View(id) => {
			if !event(state, &id).is_some_and(|e| is_block(e, &state.config.calendar)) {
				return Task::none();
			}
			let resize = close(state);
			// The block's fields are edited in place in the panel, so seed the
			// draft as the panel opens rather than behind an Edit button.
			state.calendar.edit_draft =
				event(state, &id).map(crate::calendar::EditDraft::from_event);
			state.timeblocking.focus = Some(id);
			state.work_tracking.work_now = Some(crate::clock::utc_now());
			state.calendar.open_event = None;
			state.travel.open = None;
			state.clear_calendar_overlays();
			let unfocus = iced::advanced::widget::operate(
				iced::advanced::widget::operation::focusable::unfocus(),
			);
			return Task::batch([resize, unfocus]);
		}
		Action::Plan(id) => {
			if !event(state, &id).is_some_and(|e| is_block(e, &state.config.calendar)) {
				return Task::none();
			}
			state.calendar.open_event = None;
			state.travel.open = None;
			state.calendar.detail_event = None;
			state.close_calendar_popup();
			return open(state, id);
		}
		Action::CloseView => {
			state.timeblocking.focus = None;
			state.work_tracking.distraction_open = false;
			state.work_tracking.pomodoro_menu = false;
			state.work_tracking.end_menu = false;
			state.work_tracking.distraction_menu = None;
			return Task::none();
		}
		Action::HideOverdue(hide) => {
			state.config.calendar.hide_overdue_tasks = hide;
			return crate::app::queue_save(state);
		}
		Action::DueDate(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::DueDate(id, value),
			);
		}
		Action::DueAllDay(id, mode) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::DueAllDay(id, mode),
			);
		}
		Action::DueStart(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::DueStart(id, value),
			);
		}
		Action::DueEnd(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::DueEnd(id, value),
			);
		}
		Action::EditTitle => {
			return crate::task_editor::update(state, crate::task_editor::Action::EditTitle);
		}
		Action::Deadline(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::Deadline(id, value),
			);
		}
		Action::SaveDeadline(id) => {
			return crate::task_editor::update(state, crate::task_editor::Action::SaveDeadline(id));
		}
		Action::NewWeekTask => {
			let day = state.calendar.day;
			let open = crate::inbox::update(state, crate::inbox::Action::NewTask);
			let start = calendar::at_clock(day, 9, 0);
			let due = crate::inbox::update(state, crate::inbox::Action::Due(day.to_string()));
			let schedule = update(
				state,
				Action::Schedule(
					crate::inbox::DRAFT_ID.into(),
					start,
					start + chrono::Duration::minutes(30),
				),
			);
			return Task::batch([open, due, schedule]);
		}
		Action::DropWeekList { target, after } => {
			return drag::update(state, drag::Action::DropWeekList { target, after });
		}
		Action::DropAt { start, .. } => return drag::update(state, drag::Action::DropAt { start }),
		Action::DropTime(start) => return drag::update(state, drag::Action::DropTime(start)),
		Action::Schedule(id, start, end) => {
			if end <= start {
				state.calendar.error = Some("The task must end after it starts".into());
				return Task::none();
			}
			(id, Change::Time(start, end))
		}
		Action::RefreshBlock(id) => return refresh_block(state, &id),
		Action::BacklogDestination(id) => {
			state.config.calendar.backlog_list = id;
			return crate::app::queue_save(state);
		}
		Action::TriagedDestination(id) => {
			state.config.calendar.triaged_list = id;
			return crate::app::queue_save(state);
		}
		Action::RequireEstimate(required) => {
			state.config.calendar.triage.estimate = required;
			return crate::app::queue_save(state);
		}
		Action::DefaultTaskMinutes(minutes) => {
			state.config.calendar.default_task_minutes = minutes;
			return crate::app::queue_save(state);
		}
		Action::RequireProject(required) => {
			state.config.calendar.triage.project = required;
			return crate::app::queue_save(state);
		}
		Action::RequirePriority(required) => {
			state.config.calendar.triage.priority = required;
			return crate::app::queue_save(state);
		}
		Action::Close => return close(state),
		Action::ClockRail(action) => return clock_rail::update(state, action),
		Action::CancelDrag => return drag::update(state, drag::Action::CancelDrag),
		Action::Details(id) => {
			state.calendar.open_event = Some(id);
			return Task::none();
		}
		Action::BacklogQuery(query) => {
			crate::task_bulk::retype(state, crate::app::Screen::Backlog, &query);
			state.timeblocking.backlog_query = query;
			return Task::none();
		}
		Action::BacklogList(list) => {
			state.timeblocking.backlog_list = list;
			return Task::none();
		}
		Action::EditEstimate(id) => {
			return crate::task_editor::update(state, crate::task_editor::Action::EditEstimate(id));
		}
		Action::CloseEstimate => {
			return crate::task_editor::update(state, crate::task_editor::Action::CloseEstimate);
		}
		Action::Estimate(value) => {
			return crate::task_editor::update(state, crate::task_editor::Action::Estimate(value));
		}
		Action::Drag(id, position) => return drag::update(state, drag::Action::Drag(id, position)),
		Action::DragMoved(position) => {
			return drag::update(state, drag::Action::DragMoved(position));
		}
		Action::DropBlock(block) => return drag::update(state, drag::Action::DropBlock(block)),
		Action::DropBacklogSection(section) => {
			return drag::update(state, drag::Action::DropBacklogSection(section));
		}
		Action::SetBacklogSection(id, section) => {
			let Some(task) = event(state, &id).filter(|task| {
				task.is_task()
					&& !task.completed
					&& !is_assigned(task)
					&& is_backlog_list(state, &task.calendar_id)
			}) else {
				return Task::none();
			};
			if metadata(task).backlog_section == section {
				return Task::none();
			}
			(id, Change::BacklogSection(section))
		}
		Action::DropCalendarTask(target) => {
			return drag::update(state, drag::Action::DropCalendarTask(target));
		}
		Action::DropTask(target) => return drag::update(state, drag::Action::DropTask(target)),
		Action::DropDay => return drag::update(state, drag::Action::DropDay),
		Action::SavedMany(key, result) => {
			return crate::task_operations::saved_many(state, key, result);
		}
		Action::Saved(key, result) => return crate::task_operations::saved(state, key, result),
		Action::SaveEstimate(id) => {
			return crate::task_editor::update(state, crate::task_editor::Action::SaveEstimate(id));
		}
		Action::SetEstimate(id, minutes) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::SetEstimate(id, minutes),
			);
		}
		Action::SetDeadline(id, deadline) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::SetDeadline(id, deadline),
			);
		}
		Action::BacklogPicker(id) => {
			if !state.task_operations.busy.is_empty()
				|| !event(state, &id).is_some_and(|task| task.is_task())
			{
				return Task::none();
			}
			state.task_editor_mut().backlog_picker =
				(state.task_editor().backlog_picker.as_deref() != Some(id.as_str())).then_some(id);
			return Task::none();
		}
		Action::Backlog(id) => (id, Change::Backlog(None)),
		Action::MoveToBacklog(id, section) => {
			if !state.task_operations.busy.is_empty() {
				return Task::none();
			}
			state.task_editor_mut().backlog_picker = None;
			(id, Change::Backlog(Some(section)))
		}
		Action::MoveToInbox(id) => {
			if !state.task_operations.busy.is_empty() {
				return Task::none();
			}
			state.task_editor_mut().backlog_picker = None;
			(id, Change::Inbox)
		}
		Action::Triage(id) => (id, Change::Triaged),
		Action::Unassign(id) => (id, Change::Unassign),
		Action::ScheduleDay(id, day) => (id, Change::Day(day)),
		Action::Assign(id, block) => {
			let Some(event) = event(state, &block).filter(|e| is_block(e, &state.config.calendar))
			else {
				return Task::none();
			};
			let key = block_key(event);
			let hour = day_start_hour(state);
			if self::event(state, &id).is_some_and(|task| in_block(task, event, hour)) {
				return Task::none();
			}
			// Something that repeats is asked about: just this occurrence,
			// or this one and the later ones.
			if self::event(state, &id).is_some_and(|task| task.is_task() && task.is_recurring()) {
				if !state.task_operations.busy.is_empty() {
					return Task::none();
				}
				state.timeblocking.pending_recurring = Some(PendingRecurring {
					item: RecurringItem::Task(id),
					block,
				});
				return Task::none();
			}
			if state.timeblocking.block.as_deref() == Some(&block)
				&& let Some((stream, start, end)) = state.timeblocking.planner.gap
				&& let Some(task) = self::event(state, &id)
					.filter(|task| task.is_task())
					.cloned()
			{
				let offset = zenosyne_core::timeblocking::planner::slot_start(
					event,
					(start, end),
					crate::clock::now(),
				);
				let minutes = state.config.calendar.task_minutes(metadata(&task).minutes);
				return clock_rail::update(
					state,
					clock_rail::Action::Apply(zenosyne_core::timeblocking::planner::Edit::Insert {
						task: Box::new(task),
						stream,
						offset,
						minutes,
					}),
				);
			}
			if block_repeats(event) && !state.timeblocking.one_off {
				join = Change::join_block_series(event);
			}
			(id, Change::Block(key, event.start, event.end))
		}
		Action::CancelRecurring => {
			if state
				.timeblocking
				.planner
				.gap
				.is_some_and(|(_, start, end)| start == end)
			{
				state.timeblocking.planner.gap = None;
			}
			return recurring::update(state, recurring::Action::CancelRecurring);
		}
		Action::OneOff(one_off) => {
			return recurring::update(state, recurring::Action::OneOff(one_off));
		}
		Action::StopRepeating(id) => {
			return recurring::update(state, recurring::Action::StopRepeating(id));
		}
		Action::RepeatWithBlock(task, block) => {
			return recurring::update(state, recurring::Action::RepeatWithBlock(task, block));
		}
		Action::ConfirmRepeatWithBlock => {
			return recurring::update(state, recurring::Action::ConfirmRepeatWithBlock);
		}
		Action::CancelRepeatWithBlock => {
			return recurring::update(state, recurring::Action::CancelRepeatWithBlock);
		}
		Action::IntoBlock(item, block) => {
			return recurring::update(state, recurring::Action::IntoBlock(item, block));
		}
		Action::IntoBlockScoped(scope) => {
			return recurring::update(state, recurring::Action::IntoBlockScoped(scope));
		}
		Action::CancelIntoBlock => {
			return recurring::update(state, recurring::Action::CancelIntoBlock);
		}
		Action::MoveRecurring(future) => {
			return recurring::update(state, recurring::Action::MoveRecurring(future));
		}
		Action::Title(value) => {
			return crate::task_editor::update(state, crate::task_editor::Action::Title(value));
		}
		Action::ColorInput(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::ColorInput(id, value),
			);
		}
		Action::SaveColor(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::SaveColor(id, value),
			);
		}
		Action::SaveDescription(id, value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::SaveDescription(id, value),
			);
		}
		Action::SaveTitle(id) => {
			return crate::task_editor::update(state, crate::task_editor::Action::SaveTitle(id));
		}
		Action::ProjectAdd(id, project) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::ProjectAdd(id, project),
			);
		}
		Action::ProjectRemove(id, project) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::ProjectRemove(id, project),
			);
		}
		Action::ProjectQuery(value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::ProjectQuery(value),
			);
		}
		Action::ProjectPicker(id, open) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::ProjectPicker(id, open),
			);
		}
		Action::LabelDraft(value) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::LabelDraft(value),
			);
		}
		Action::AddLabel(id, label) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::AddLabel(id, label),
			);
		}
		Action::RemoveLabel(id, label) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::RemoveLabel(id, label),
			);
		}
		Action::Priority(id, priority) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::Priority(id, priority),
			);
		}
		Action::Location(id, location) => {
			return crate::task_editor::update(
				state,
				crate::task_editor::Action::Location(id, location),
			);
		}
		Action::TodoDraft(value) => {
			state.timeblocking.todo_draft = value;
			state.timeblocking.todo_error = None;
			return Task::none();
		}
		Action::AddTodo(block_id) => return add_todo(state, &block_id),
		Action::AddHabit(habit_id, block_id) => {
			let Some(habit) = state.habits.library.habit(&habit_id).cloned() else {
				return Task::none();
			};
			let Some(block) = event(state, &block_id) else {
				return Task::none();
			};
			if assigned_all(state, block)
				.iter()
				.any(|task| metadata(task).habit_id.as_deref() == Some(&habit_id))
			{
				return Task::none();
			}
			if state.calendar.events.iter().any(|event| {
				event.details.habit
					&& event.details.recurring_event_id.is_some()
					&& event.details.habit_id.as_deref() == Some(&habit_id)
			}) {
				if state.task_operations.busy.is_empty() {
					state.timeblocking.pending_recurring = Some(PendingRecurring {
						item: RecurringItem::Habit(habit_id),
						block: block_id,
					});
				}
				return Task::none();
			}
			let repeat = !state.timeblocking.one_off && block_repeats(block);
			return add_block_item(
				state,
				&block_id,
				habit.name,
				habit.notes,
				Some(Metadata {
					habit_id: Some(habit_id),
					minutes: 30,
					..Default::default()
				}),
				Vec::new(),
				repeat,
			);
		}
		Action::AvailableQuery(query) => {
			state.timeblocking.available_query = query;
			return Task::none();
		}
		Action::AvailableAll(all) => {
			state.timeblocking.available_today_only = !all;
			return Task::none();
		}
		Action::AvailablePlanned(show) => {
			state.timeblocking.available_planned = show;
			return Task::none();
		}
	};
	crate::task_operations::edit(state, id, change, join)
}

/// Timed tasks and calendar events, with locally saved board placement applied.
/// This ordering belongs to the board; it never changes time-block membership.
pub fn weekly_list_events(state: &State, day: NaiveDate) -> Vec<&Event> {
	let mut events = state
		.calendar
		.task_list_events_on(day, &state.config.calendar);
	events.retain(|event| !event.is_task() || !event.all_day);
	if let Some(order) = state
		.config
		.calendar
		.weekly_task_order
		.get(&day.to_string())
	{
		events.sort_by_key(|event| {
			order
				.iter()
				.position(|id| id == &event.id)
				.unwrap_or(usize::MAX)
		});
	}
	events
}

/// Saves the typed line as a Google Task and assigns it to the open block.
///
/// Time-block items are tasks, so a free-text todo is a task whose title is
/// whatever was typed. The write happens off the UI thread.
fn add_todo(state: &mut State, block_id: &str) -> Task<Message> {
	let title = state.timeblocking.todo_draft.trim().to_owned();
	if title.is_empty() {
		return Task::none();
	}
	if title.chars().count() > MAX_TODO_CHARS {
		state.timeblocking.todo_error =
			Some(format!("A todo can be at most {MAX_TODO_CHARS} characters"));
		return Task::none();
	}
	let repeat = !state.timeblocking.one_off && event(state, block_id).is_some_and(block_repeats);
	add_block_item(
		state,
		block_id,
		title,
		String::new(),
		None,
		Vec::new(),
		repeat,
	)
}

/// An occurrence to delete, and whether the ones after it go too.
type Deletion = (String, String, calendar::SaveScope);

/// Creates a task in the block, repeating with it when `repeat` and the
/// block repeats, then deletes `deletions`: the recurring occurrences it
/// replaces.
pub(crate) fn add_block_item(
	state: &mut State,
	block_id: &str,
	title: String,
	notes: String,
	initial_metadata: Option<Metadata>,
	deletions: Vec<Deletion>,
	repeat: bool,
) -> Task<Message> {
	let busy_key = if initial_metadata
		.as_ref()
		.is_some_and(|meta| meta.habit_id.is_some())
	{
		BusyKey::AddingHabit
	} else {
		BusyKey::AddingTodo
	};
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	let Some(block) = event(state, block_id)
		.filter(|event| is_block(event, &state.config.calendar))
		.cloned()
	else {
		return Task::none();
	};
	let key = block_key(&block);
	let now = crate::clock::now();
	let gap = state
		.timeblocking
		.planner
		.gap
		.filter(|_| state.timeblocking.block.as_deref() == Some(block_id))
		.map(|(stream, start, end)| {
			(
				stream,
				zenosyne_core::timeblocking::planner::slot_start(&block, (start, end), now),
			)
		});
	let start = block.start;
	let end = block.end;
	let join = repeat.then(|| Change::join_block_series(&block)).flatten();
	let settings = state.config.calendar.clone();
	let order = state
		.calendar
		.events
		.iter()
		.filter(|event| event.is_task())
		.map(|event| metadata(event).order)
		.max()
		.unwrap_or(0)
		.saturating_add(1_i64 << 32);
	let blocks: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| is_block(event, &settings))
		.cloned()
		.collect();
	let related: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| event.is_task())
		.cloned()
		.collect();
	state.timeblocking.todo_error = None;
	state.task_operations.revision += 1;
	crate::task_operations::begin(state, busy_key.clone());
	for (calendar_id, id, scope) in &deletions {
		forget_occurrences(state, calendar_id, id, *scope);
	}
	blocking::run(move || {
		let changed = if let Some((stream, offset)) = gap {
			let task = task_edit::create_inbox_task(
				&settings,
				&title,
				&notes,
				Some(start.date_naive()),
				initial_metadata,
			)?;
			let minutes = settings.task_minutes(metadata(&task).minutes);
			zenosyne_core::timeblocking::planner::save(
				&block,
				&related,
				&settings,
				zenosyne_core::timeblocking::planner::Edit::Insert {
					task: Box::new(task),
					stream,
					offset,
					minutes,
				},
			)?
		} else {
			create_and_assign(
				title,
				notes,
				initial_metadata,
				settings.clone(),
				key,
				start,
				end,
				order,
				blocks,
				related,
			)?
		};
		let changed = join_series(changed, &settings, join)?;
		for (calendar_id, id, scope) in deletions {
			calendar::delete_event_scope(&calendar_id, &id, scope, false)?;
		}
		Ok(changed)
	})
	.map(move |result| {
		Message::TaskOperations(crate::task_operations::Action::SavedMany(
			busy_key.clone(),
			result,
		))
	})
}

#[allow(clippy::too_many_arguments)]
fn create_and_assign(
	title: String,
	notes: String,
	metadata: Option<Metadata>,
	settings: CalendarSettings,
	key: String,
	start: DateTime<Local>,
	end: DateTime<Local>,
	order: i64,
	blocks: Vec<Event>,
	related: Vec<Event>,
) -> Result<Vec<Event>, String> {
	let task = zenosyne_core::task_edit::create_inbox_task(
		&settings,
		&title,
		&notes,
		Some(start.date_naive()),
		metadata,
	)?;
	save_and_reflow(
		task,
		settings,
		Change::Block(key, start, end),
		order,
		blocks,
		related,
	)
}

#[cfg(test)]
fn new_todo_event(
	list_id: &str,
	created: &calendar::api::CreatedTask,
	when: DateTime<Local>,
) -> Event {
	Event {
		all_day: true,
		color: calendar::colors::TASK,
		details: calendar::Details {
			task_updated_at: created.updated_at,
			link: created.link.clone(),
			..Default::default()
		},
		..Event::new(
			format!("task:{}", created.id),
			ids::calendar_id(list_id),
			created.title.clone(),
			when,
			when + chrono::Duration::minutes(30),
		)
	}
}

/// Why a task cannot be triaged yet, from the Inbox's required-field settings,
/// or `None` when it is ready to leave the Inbox.
pub(crate) fn triage_error(state: &State, id: &str) -> Option<String> {
	let task = event(state, id).filter(|event| event.is_task())?;
	task_edit::triage_error(task, &state.config.calendar.triage)
}

pub(crate) fn access(settings: &CalendarSettings) -> Result<String, GoogleError> {
	// Unit tests must never reach the user's real Google account.
	#[cfg(test)]
	{
		let _ = settings;
		Err(GoogleError::auth("Google access is disabled in tests"))
	}
	#[cfg(not(test))]
	access_google(settings)
}

#[cfg(not(test))]
fn access_google(settings: &CalendarSettings) -> Result<String, GoogleError> {
	task_edit::google_access(settings)
}

fn refresh_block(state: &mut State, id: &str) -> Task<Message> {
	let Some(block) = event(state, id)
		.filter(|e| is_block(e, &state.config.calendar))
		.cloned()
	else {
		return Task::none();
	};
	let tasks: Vec<_> = assigned_all(state, &block).into_iter().cloned().collect();
	// Tasks repeating with the block are moved after it by the reconciler
	// (see `task_edit::reflow`); only the one-offs are written here.
	let Some(first) = tasks
		.iter()
		.find(|task| !is_follower(task))
		.map(|task| task.id.clone())
	else {
		return Task::none();
	};
	let settings = state.config.calendar.clone();
	state.task_operations.revision += 1;
	crate::task_operations::begin(state, first.clone());
	blocking::run(move || reflow(&block, &tasks, &settings)).map(move |result| {
		Message::TaskOperations(crate::task_operations::Action::SavedMany(
			first.clone().into(),
			result,
		))
	})
}

/// Record task edits locally; only the operations worker sends them to Google.
fn save(
	task: Event,
	settings: &CalendarSettings,
	change: Change,
	order: i64,
) -> Result<Event, String> {
	Ok(task_edit::save(task, settings, change, order)?)
}

pub(crate) fn save_and_reflow(
	task: Event,
	settings: CalendarSettings,
	change: Change,
	order: i64,
	blocks: Vec<Event>,
	related: Vec<Event>,
) -> Result<Vec<Event>, String> {
	task_edit::save_and_reflow(task, settings, change, order, blocks, related)
}

/// Has the task saved first in `changed` repeat with its block's series.
pub(crate) fn join_series(
	mut changed: Vec<Event>,
	settings: &CalendarSettings,
	join: Option<Change>,
) -> Result<Vec<Event>, String> {
	if let Some(join) = join
		&& let Some(task) = changed.first_mut()
	{
		let order = metadata(task).order;
		*task = save(task.clone(), settings, join, order)?;
	}
	Ok(changed)
}

fn reflow(
	block: &Event,
	tasks: &[Event],
	settings: &CalendarSettings,
) -> Result<Vec<Event>, String> {
	task_edit::reflow(block, tasks, settings, false)
}

impl From<Action> for Message {
	fn from(action: Action) -> Self {
		Self::TimeBlocking(action)
	}
}

#[cfg(test)]
mod tests;

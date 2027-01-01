//! The inbox: tasks that have not been triaged yet.
//!
//! New tasks land on a Google Tasks list called Inbox. A task stays in the
//! inbox until it is triaged, which here means being given a day: scheduling
//! it, timeblocking it, or finishing it all take it out of the inbox, as does
//! moving it to another list (the closest thing Google Tasks has to a project).
pub(crate) mod creation;
pub mod preview;

use crate::calendar::ids;
use chrono::{Duration, Local, NaiveDate};
use iced::Task;
use iced::widget::{Id, operation};

use crate::app::{Message, State};
use crate::calendar::deadline::{self, Deadline};
use crate::calendar::{self, Event};
use crate::integrations::{self, Auth, Source};
use crate::timeblocking::{self as tb, UNDATED};
use crate::{blocking, task_db};

pub use crate::calendar::scheduled::DEFAULT_LIST;
pub use crate::calendar::task_sort::InboxSort;
use crate::calendar::task_sort::sort_tasks;
pub use zenosyne_core::task_list::{TaskListKind, quick_days};
/// Widget id of the add task text box, so it can be focused when it opens.
pub const TITLE_FIELD: &str = "inbox-title";
const MAX_TITLE_CHARS: usize = 1024;

/// The task lists drawn from the inbox's rules, each with a search box of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskList {
	Overdue,
	Inbox,
	Today,
	Triaged,
}

impl TaskList {
	pub fn screen(self) -> crate::app::Screen {
		use crate::app::Screen;
		match self {
			Self::Overdue => Screen::Overdue,
			Self::Inbox => Screen::Inbox,
			Self::Today => Screen::Today,
			Self::Triaged => Screen::Triaged,
		}
	}
}

#[derive(Default)]
pub struct Inbox {
	pub voice: crate::voice::Session,
	pub image: crate::image_input::Session,
	/// Inactive creation forms, retained while another type is selected.
	pub(crate) entry_drafts: Vec<calendar::EditDraft>,
	previous_calendar_draft: Option<calendar::Draft>,
	/// The draft of whatever was open behind the form. A new event, time block
	/// or habit borrows its place, because each is filled in by the form that
	/// edits it.
	pub(crate) outer_edit_draft: Option<calendar::EditDraft>,
	/// The add something popup, while it is open.
	pub draft: Option<Draft>,
	/// "View in calendar": what is about to be created, over its day or week.
	pub preview: Option<preview::Preview>,
	/// The task whose day chooser is open.
	pub scheduling: Option<String>,
	/// The day typed into the open chooser.
	pub date: String,
	/// The month calendar open in the details pane: the task it schedules, and
	/// the first day of the month on show.
	pub picker: Option<(String, NaiveDate)>,
	pub error: Option<String>,
	/// Invitations waiting for an answer, soonest first. They sit here rather
	/// than as tasks, and leave as soon as they are answered.
	pub invitations: Vec<Event>,
	invitation_requests: u64,
	/// The list a task was last created on, for the time before a sync has
	/// brought that list's name back.
	created_list: Option<String>,
	lookups: u64,
	/// What each list's search box holds, kept while switching between them.
	queries: std::collections::HashMap<TaskList, String>,
}

impl Inbox {
	/// The text in a list's search box.
	pub fn query(&self, list: TaskList) -> &str {
		self.queries.get(&list).map_or("", String::as_str)
	}
}

pub use zenosyne_core::ai_input::Capture;

/// A task being written in the popup.
#[derive(Debug, Clone, Default)]
pub struct Draft {
	/// None is the default Task tab.
	pub kind: Option<calendar::DraftKind>,
	/// How the item is being captured.
	pub capture: Capture,
	pub editor: crate::task_editor::Editor,
	pub title: String,
	pub event: Option<Event>,
	/// The event, time block or habit being created, as the form that edits
	/// them reads it.
	pub entry: Option<Event>,
	/// The habit picked for a new habit event, if it is not to match the title.
	pub chosen_habit: Option<String>,
	pub deadline: String,
	pub due: String,
	/// How the task is to repeat once it is created, when it is to.
	pub repeat: Option<crate::recurrence::Rule>,
	/// Where the task came from, once a link has been recognized.
	pub source: Option<Source>,
	/// An integration is reading the link.
	pub fetching: bool,
	pub saving: bool,
	pub error: Option<DraftError>,
	lookup: u64,
	pub syntax_help: bool,
	quick_ignored: Vec<std::ops::Range<usize>>,
	quick_base: Option<(tb::Metadata, String, String)>,
	quick_applied: Option<(tb::Metadata, String, String)>,
}

#[derive(Debug, Clone)]
pub struct DraftError {
	pub message: String,
}

impl From<String> for DraftError {
	fn from(message: String) -> Self {
		Self { message }
	}
}

impl From<&str> for DraftError {
	fn from(message: &str) -> Self {
		message.to_owned().into()
	}
}

impl From<calendar::google::GoogleError> for DraftError {
	fn from(error: calendar::google::GoogleError) -> Self {
		error.to_string().into()
	}
}

impl Draft {
	pub(crate) fn quick_tokens(
		&self,
		projects: &crate::config::ProjectsSettings,
	) -> Vec<crate::task_input::Token> {
		crate::task_input::detect(&self.title, crate::clock::now().date_naive(), projects)
			.into_iter()
			.filter(|token| !self.quick_ignored.contains(&token.range))
			.collect()
	}

	fn set_title(&mut self, title: String) {
		crate::task_input::remap_ignored(&self.title, &title, &mut self.quick_ignored);
		self.title = title;
	}
}

// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Action {
	Voice(crate::voice::Action),
	Image(crate::image_input::Action),
	Sort(TaskListKind, InboxSort),
	/// A list's search box changed.
	Search(TaskList, String),
	/// Open the add something popup for manual entry.
	NewTask,
	/// Start taking the item in this way, within the add something popup,
	/// which opens if it is not up yet.
	NewMultimedia(Capture),
	/// Put the popup's recording, text or picture away, calling off whatever
	/// is still being recorded or read.
	CloseMedia,
	KindSelected(calendar::DraftKind),
	/// The "View in calendar" preview.
	Preview(preview::PreviewAction),
	Cancel,
	Title(String),
	SyntaxHelp(bool),
	AcceptToken(std::ops::Range<usize>),
	DismissToken(std::ops::Range<usize>),
	Description(crate::editor::Action),
	Deadline(String),
	Due(String),
	/// Forget the recognized link without touching the title.
	ClearSource,
	/// An integration's answer to the link with this lookup number.
	Fetched(u64, Result<integrations::Details, String>),
	Create,
	Created(Result<Event, DraftError>),
	/// A new task's link was read for its title: the renamed task, or `None`
	/// where there was nothing left to rename.
	Named(Result<Option<Event>, String>),
	/// Open or close the day chooser under a task.
	ChooseDay(String),
	/// The day typed into the chooser changed.
	Date(String),
	/// Plan the task for this day.
	ScheduleOn(String, NaiveDate),
	/// Plan the task for the day typed into the chooser.
	ScheduleTyped(String),
	/// The list that collects new tasks was chosen in Settings.
	List(Option<String>),
	/// Open or close the month calendar in a task's details pane.
	TogglePicker(String),
	/// Show the month this many months after (or before) the one on show.
	PickerShift(i32),
	/// Google's answer to the request with this number.
	InvitationsFetched(u64, Result<Vec<Event>, String>),
	/// Open an invitation in the details pane.
	OpenInvitation(String),
}

/// Asks Google which invitations are waiting. They are only looked for on the
/// primary calendar: on a calendar shared with the user, the guest Google calls
/// "self" is that calendar's owner, whose invitations aren't the user's to answer.
pub fn refresh_invitations(state: &mut State) -> Task<Message> {
	let Some(calendar) = state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.primary && !calendar.is_task_list())
		.cloned()
	else {
		return Task::none();
	};
	state.inbox.invitation_requests += 1;
	let request = state.inbox.invitation_requests;
	let settings = state.config.calendar.clone();
	blocking::run(move || {
		calendar::sync_invitations(&calendar::GoogleClient::from_settings(&settings), &calendar)
	})
	.map(move |result| Message::Inbox(Action::InvitationsFetched(request, result)))
}

/// Whether `calendar_id` is the list that collects new tasks.
pub fn is_inbox_list(state: &State, calendar_id: &str) -> bool {
	if let Some(chosen) = &state.config.calendar.inbox_list {
		return ids::bare_list(chosen) == ids::bare_list(calendar_id);
	}
	calendar_id == calendar::scheduled::LOCAL_INBOX
		|| state.inbox.created_list.as_deref() == Some(calendar_id)
		|| state.calendar.calendars.iter().any(|calendar| {
			calendar.id == calendar_id
				&& calendar.is_task_list()
				&& calendar.name.trim().eq_ignore_ascii_case(DEFAULT_LIST)
		})
}

/// A task waiting on the inbox list with nothing to say when it will be done.
pub fn untriaged(state: &State, event: &Event) -> bool {
	event.start.date_naive() == UNDATED
		&& tb::in_backlog(event)
		&& is_inbox_list(state, &event.calendar_id)
}

/// Every task still to be triaged, in the selected order. Unknown times sort last.
pub fn tasks(state: &State) -> Vec<&Event> {
	let mut tasks: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| untriaged(state, event))
		.collect();
	sort_tasks(&mut tasks, state.config.calendar.inbox_sort);
	tasks
}

/// Incomplete date-only tasks for today that have no assigned block or time slot.
pub fn today_tasks(state: &State) -> Vec<&Event> {
	let now = crate::clock::now();
	let mut tasks: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| tb::unslotted_on(event, now.date_naive(), now))
		.collect();
	sort_tasks(&mut tasks, state.config.calendar.today_sort);
	tasks
}

/// Unfinished tasks across every list and the calendar: open, and past their
/// deadline or planned for an earlier day. See [`tb::unfinished`].
pub fn unfinished_tasks(state: &State) -> Vec<&Event> {
	unfinished_tasks_at(state, crate::clock::now())
}

fn unfinished_tasks_at(state: &State, now: chrono::DateTime<Local>) -> Vec<&Event> {
	let hour = state.config.calendar.day_start_hour();
	let mut tasks: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| tb::unfinished(event, now, hour))
		.collect();
	sort_tasks(&mut tasks, state.config.calendar.overdue_sort);
	tasks
}

/// Whether `calendar_id` is the list that collects triaged tasks.
pub fn is_triaged_list(state: &State, calendar_id: &str) -> bool {
	if let Some(chosen) = &state.config.calendar.triaged_list {
		return ids::bare_list(chosen) == ids::bare_list(calendar_id);
	}
	let default = crate::config::CalendarSettings::DEFAULT_TRIAGED_LIST;
	calendar_id
		.trim_start_matches("tasks:")
		.eq_ignore_ascii_case(default)
		|| state.calendar.calendars.iter().any(|calendar| {
			calendar.id == calendar_id
				&& calendar.is_task_list()
				&& calendar.name.trim().eq_ignore_ascii_case(default)
		})
}

/// Every task that has been triaged, in the order they were put in order.
pub fn triaged_tasks(state: &State) -> Vec<&Event> {
	let mut tasks: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| {
			event.is_task() && !event.completed && is_triaged_list(state, &event.calendar_id)
		})
		.collect();
	tasks.sort_by_cached_key(|event| (tb::metadata(event).order, event.title.to_lowercase()));
	tasks
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::InvitationsFetched(request, result) => {
			// Only the latest request can know about the latest reply.
			if request == state.inbox.invitation_requests {
				match result {
					Ok(invitations) => state.inbox.invitations = invitations,
					Err(error) => log::warn!("could not look for invitations: {error}"),
				}
			}
			Task::none()
		}
		Action::OpenInvitation(id) => {
			// A series, or an event far ahead, needn't be in the range on show.
			if let Some(event) = state.inbox.invitations.iter().find(|e| e.id == id) {
				state.calendar.detail_event = Some(event.clone());
			}
			Task::done(Message::Event(crate::app::EventMessage::EventOpened(id)))
		}
		Action::Voice(action) => crate::voice::update(state, action),
		Action::Image(action) => crate::image_input::update(state, action),
		Action::Sort(list, sort) => {
			state.task_bulk.menu = None;
			state.config.calendar.set_task_sort(list, sort);
			crate::app::queue_save(state)
		}
		Action::Search(list, query) => {
			crate::task_bulk::retype(state, list.screen(), &query);
			state.inbox.queries.insert(list, query);
			Task::none()
		}
		Action::NewTask => {
			state.close_popup(crate::app::Popup::NewMenu);
			open_draft(state);
			operation::focus(Id::new(TITLE_FIELD))
		}
		Action::NewMultimedia(capture) => {
			state.close_popup(crate::app::Popup::NewMenu);
			state.close_popup(crate::app::Popup::MediaMenu);
			open_draft(state);
			creation::capture(state, capture)
		}
		Action::KindSelected(kind) => creation::select(state, kind),
		Action::CloseMedia => {
			creation::close_media(state);
			Task::none()
		}
		Action::Preview(action) => preview::update(state, action),
		Action::Cancel => {
			// A task being saved cannot be taken back, so keep its popup up
			// to show whether the save worked.
			if state.inbox.draft.as_ref().is_some_and(|draft| draft.saving) {
				return Task::none();
			}
			close_draft(state);
			// A reply that is still on its way must not land in the next popup.
			state.inbox.lookups += 1;
			Task::none()
		}
		Action::Title(value) => title_changed(state, value),
		Action::SyntaxHelp(open) => edit(state, |draft| draft.syntax_help = open),
		Action::AcceptToken(range) => {
			if let Some(draft) = state.inbox.draft.as_mut().filter(|d| !d.saving) {
				let tokens = draft.quick_tokens(&state.config.projects);
				if let Some(token) = tokens.into_iter().find(|t| t.range == range) {
					preview(draft, &state.config.projects);
					if let Some((metadata, due, deadline)) = draft.quick_base.as_mut() {
						apply_value(metadata, due, deadline, token.value);
					}
					draft.set_title(crate::task_input::remove(&draft.title, [range]));
					preview(draft, &state.config.projects);
				}
			}
			Task::none()
		}
		Action::DismissToken(range) => {
			if let Some(draft) = state.inbox.draft.as_mut().filter(|d| !d.saving)
				&& draft
					.quick_tokens(&state.config.projects)
					.iter()
					.any(|t| t.range == range)
			{
				draft.quick_ignored.push(range);
				preview(draft, &state.config.projects);
			}
			Task::none()
		}
		Action::Description(action) => {
			if state.inbox.draft.as_ref().is_some_and(|d| !d.saving)
				&& state.task_description.perform(action)
			{
				let value = state.task_description.text();
				if let Some(event) = state.inbox.draft.as_mut().and_then(|d| d.event.as_mut()) {
					event.details.description = value;
				}
			}
			Task::none()
		}
		Action::Deadline(value) => {
			state.task_editor_mut().deadline = value.clone();
			edit(state, |draft| draft.deadline = value)
		}
		Action::Due(value) => {
			state.task_editor_mut().date = value.clone();
			edit(state, |draft| draft.due = value)
		}
		Action::ClearSource => edit(state, |draft| draft.source = None),
		Action::Fetched(lookup, result) => {
			fetched(state, lookup, result);
			Task::none()
		}
		Action::Create if state.inbox.image.busy || state.inbox.voice.active() => Task::none(),
		Action::Create => {
			if state.inbox.draft.as_ref().and_then(|d| d.kind).is_some() {
				creation::create(state)
			} else {
				create(state)
			}
		}
		Action::Created(result) => created(state, result),
		Action::Named(result) => match result {
			Ok(Some(event)) => {
				state.calendar.replace_task(&event.id, &event);
				crate::app::refresh_week_after_write(state)
			}
			Ok(None) => Task::none(),
			Err(error) => {
				log::warn!("could not read the title of a new task's link: {error}");
				Task::none()
			}
		},
		Action::ChooseDay(id) => {
			state.inbox.error = None;
			if state.inbox.scheduling.as_deref() == Some(id.as_str()) {
				state.inbox.scheduling = None;
			} else {
				state.inbox.scheduling = Some(id);
				state.inbox.date.clear();
			}
			Task::none()
		}
		Action::Date(value) => {
			state.inbox.date = value;
			state.inbox.error = None;
			Task::none()
		}
		Action::ScheduleOn(id, day) => schedule(state, id, day),
		Action::ScheduleTyped(id) => match deadline::parse_date(state.inbox.date.trim()) {
			Ok(day) => schedule(state, id, day),
			Err(error) => {
				state.inbox.error = Some(error.replace("a deadline", "a day"));
				Task::none()
			}
		},
		Action::List(list) => {
			state.config.calendar.inbox_list = list;
			crate::app::queue_save(state)
		}
		Action::TogglePicker(id) => {
			state.inbox.error = None;
			state.inbox.picker = match state.inbox.picker {
				Some((ref open, _)) if *open == id => None,
				_ => {
					let today = calendar::day_at(
						crate::clock::now(),
						state.config.calendar.day_start_hour(),
					);
					Some((id, calendar::first_of_month(today)))
				}
			};
			Task::none()
		}
		Action::PickerShift(months) => {
			if let Some((_, month)) = state.inbox.picker.as_mut() {
				let step = chrono::Months::new(months.unsigned_abs());
				let shifted = if months >= 0 {
					month.checked_add_months(step)
				} else {
					month.checked_sub_months(step)
				};
				if let Some(shifted) = shifted {
					*month = shifted;
				}
			}
			Task::none()
		}
	}
}

pub const DRAFT_ID: &str = "task:new-draft";
/// What is still being filled in. None of these ever enter the calendar.
pub const ENTRY_EVENT_ID: &str = "zenosyne:add-event";
pub const ENTRY_BLOCK_ID: &str = "zenosyne:add-time-block";
pub const ENTRY_HABIT_ID: &str = "zenosyne:add-habit";
/// An event being filled in from a range chosen on the calendar.
pub const NEW_EVENT_ID: &str = "zenosyne:new-event";

fn blank_event() -> Event {
	let start = calendar::at_clock(UNDATED, 0, 0);
	Event {
		all_day: true,
		color: calendar::colors::TASK,
		details: calendar::Details {
			task_data: Some(task_db::TaskData {
				id: 0,
				metadata: tb::Metadata::for_new_task(),
			}),
			..Default::default()
		},
		..Event::new(
			DRAFT_ID,
			"tasks:inbox",
			String::new(),
			start,
			start + Duration::days(1),
		)
	}
}

fn open_draft(state: &mut State) {
	state.inbox.error = None;
	if state.inbox.draft.is_none() {
		state.inbox.previous_calendar_draft = state.calendar.draft.take();
		let editor = crate::task_editor::Editor::new(&mut state.task_operations);
		state.inbox.draft = Some(Draft {
			event: Some(blank_event()),
			editor,
			..Draft::default()
		});
		state.calendar.error = None;
		state.task_description = crate::editor::Content::new();
	}
}

fn close_draft(state: &mut State) {
	state.inbox.voice.cancel();
	state.inbox.image = Default::default();
	state.inbox.preview = None;
	state.close_popup(crate::app::Popup::MediaMenu);
	state.calendar.draft = state.inbox.previous_calendar_draft.take();
	state.inbox.entry_drafts.clear();
	creation::release_edit_draft(state);
	state.inbox.draft = None;
	state.travel.picker = None;
	state.picker = None;
}

fn edit(state: &mut State, change: impl FnOnce(&mut Draft)) -> Task<Message> {
	if let Some(draft) = state.inbox.draft.as_mut().filter(|draft| !draft.saving) {
		change(draft);
		draft.error = None;
	}
	Task::none()
}

/// A link pasted in becomes the task's source, and is read straight away. A
/// link typed in a character at a time is only recognized, because every
/// prefix of it is not worth a request; creating the task reads it then.
fn title_changed(state: &mut State, value: String) -> Task<Message> {
	let Some(draft) = state.inbox.draft.as_mut().filter(|draft| !draft.saving) else {
		return Task::none();
	};
	let pasted = value.len() >= draft.title.len() + 2;
	draft.set_title(value);
	draft.error = None;
	preview(draft, &state.config.projects);
	let Some(source) = integrations::recognize(&draft.title) else {
		return Task::none();
	};
	draft.source = Some(source.clone());
	if !pasted {
		return Task::none();
	}

	state.inbox.lookups += 1;
	let lookup = state.inbox.lookups;
	draft.lookup = lookup;
	draft.fetching = true;
	let auth = Auth {
		settings: state.config.calendar.clone(),
	};
	blocking::run(move || integrations::fetch(&source, &auth))
		.map(move |result| Message::Inbox(Action::Fetched(lookup, result)))
}

fn preview(draft: &mut Draft, projects: &crate::config::ProjectsSettings) {
	let tokens = draft.quick_tokens(projects);
	let Some(data) = draft
		.event
		.as_mut()
		.and_then(|e| e.details.task_data.as_mut())
	else {
		return;
	};
	let due = &mut draft.editor.date;
	let deadline = &mut draft.editor.deadline;
	let current = (data.metadata.clone(), due.clone(), deadline.clone());
	let mut base = draft.quick_base.take().unwrap_or_else(|| current.clone());
	if let Some(applied) = draft.quick_applied.take() {
		// Keep changes made through the ordinary form controls during a preview.
		if current.0.priority != applied.0.priority {
			base.0.priority = current.0.priority;
		}
		if current.0.minutes != applied.0.minutes {
			base.0.minutes = current.0.minutes;
		}
		if current.0.projects != applied.0.projects {
			base.0.projects = current.0.projects;
		}
		if current.0.labels != applied.0.labels {
			base.0.labels = current.0.labels;
		}
		if current.1 != applied.1 {
			base.1 = current.1;
		}
		if current.2 != applied.2 {
			base.2 = current.2;
		}
	}
	data.metadata.priority = base.0.priority;
	data.metadata.minutes = base.0.minutes;
	data.metadata.projects = base.0.projects.clone();
	data.metadata.labels = base.0.labels.clone();
	*due = base.1.clone();
	*deadline = base.2.clone();
	for token in tokens {
		apply_value(&mut data.metadata, due, deadline, token.value);
	}
	draft.due = due.clone();
	draft.deadline = deadline.clone();
	draft.quick_base = Some(base);
	draft.quick_applied = Some((data.metadata.clone(), due.clone(), deadline.clone()));
}

fn apply_value(
	metadata: &mut tb::Metadata,
	due: &mut String,
	deadline: &mut String,
	value: crate::task_input::Value,
) {
	use crate::task_input::Value;
	match value {
		Value::Due(day) => *due = day.to_string(),
		Value::Deadline(day) => *deadline = day.to_string(),
		Value::Priority(p) => metadata.priority = Some(p),
		Value::Minutes(n) => metadata.minutes = n,
		Value::Label(label) => {
			if !metadata.labels.contains(&label) {
				metadata.labels.push(label);
			}
		}
		Value::Project(id) => {
			if !metadata.projects.contains(&id) {
				metadata.projects.push(id);
			}
		}
	}
}

fn fetched(state: &mut State, lookup: u64, result: Result<integrations::Details, String>) {
	let Some(draft) = state
		.inbox
		.draft
		.as_mut()
		.filter(|draft| draft.lookup == lookup && draft.fetching)
	else {
		return;
	};
	draft.fetching = false;
	match result {
		Ok(details) => {
			// Only the box still holding the bare link is replaced: if the
			// person has started writing their own title, theirs stays.
			let still_the_link = draft.title.trim().is_empty()
				|| draft
					.source
					.as_ref()
					.is_some_and(|source| source.url == draft.title.trim());
			if still_the_link {
				draft.set_title(details.title);
			}
			if let Some(deadline) = details
				.deadline
				.filter(|_| draft.editor.deadline.trim().is_empty())
			{
				draft.deadline = deadline.value();
				draft.editor.deadline = draft.deadline.clone();
			}
			if let Some(due) = details.due.filter(|_| draft.editor.date.trim().is_empty()) {
				draft.due = due.to_string();
				draft.editor.date = draft.due.clone();
			}
		}
		Err(error) => draft.error = Some(error.into()),
	}
}

/// What the popup asks for, checked and ready to send.
#[derive(Debug)]
pub(crate) struct NewTask {
	title: String,
	deadline: Option<Deadline>,
	due: Option<NaiveDate>,
	source: Option<Source>,
	event: Option<Event>,
	repeat: Option<crate::recurrence::Rule>,
}

pub(crate) fn validate(draft: &Draft) -> Result<NewTask, String> {
	let title = draft.title.trim().to_owned();
	if title.is_empty() {
		return Err("A task needs a name".into());
	}
	if title.chars().count() > MAX_TITLE_CHARS {
		return Err(format!(
			"A task name can be at most {MAX_TITLE_CHARS} characters"
		));
	}
	let deadline = match draft.deadline.trim() {
		"" => None,
		text => Some(deadline::parse_input(text)?),
	};
	// A deadline chosen for each occurrence of a repeat keeps how it follows
	// them, while the field still shows it.
	let deadline = match &draft.event {
		Some(event) => deadline::edited(event, deadline),
		None => deadline,
	};
	let due = match draft.due.trim() {
		"" => None,
		text => Some(
			crate::task_input::date(text, crate::clock::now().date_naive()).ok_or_else(|| {
				"Enter a due date as YYYY-MM-DD or a date like tomorrow".to_owned()
			})?,
		),
	};
	// A link typed out in full is a source too, even if it was never pasted.
	let source = draft
		.source
		.clone()
		.or_else(|| integrations::recognize(&title));
	// A time chosen before the title named another day lands on that day.
	let mut event = draft.event.clone();
	if let (Some(day), Some(event)) = (due, event.as_mut().filter(|event| !event.all_day)) {
		let shift = day - event.start.date_naive();
		event.start += shift;
		event.end += shift;
	}
	// A repeat starts on the task's day, so it needs one.
	let repeat = draft
		.repeat
		.clone()
		.filter(|rule| rule.repeat != crate::recurrence::RepeatMode::Never);
	if repeat.is_some() && due.is_none() {
		return Err("Give a repeating task a due date to start on".into());
	}
	Ok(NewTask {
		title,
		deadline,
		due,
		source,
		event,
		repeat,
	})
}

fn create(state: &mut State) -> Task<Message> {
	let Some((settings, task)) = prepare_create(state) else {
		return Task::none();
	};
	blocking::run(move || write(&settings, task))
		.map(|result| Message::Inbox(Action::Created(result.map_err(Into::into))))
}

/// Validates the draft and marks it saving, without touching Google.
fn prepare_create(state: &mut State) -> Option<(crate::config::CalendarSettings, NewTask)> {
	if state.inbox.voice.active() {
		return None;
	}
	if let Some(draft) = state
		.inbox
		.draft
		.as_mut()
		.filter(|d| !d.saving && !d.fetching)
	{
		let tokens = draft.quick_tokens(&state.config.projects);
		draft.set_title(crate::task_input::remove(
			&draft.title,
			tokens.into_iter().map(|t| t.range),
		));
		draft.quick_base = None;
		draft.quick_applied = None;
	}
	let deadline = state.task_editor().deadline.clone();
	let due = state.task_editor().date.clone();
	let draft = state.inbox.draft.as_mut()?;
	draft.deadline = deadline;
	draft.due = due;
	if draft.saving || draft.fetching {
		return None;
	}
	let task = match validate(draft) {
		Ok(task) => task,
		Err(error) => {
			draft.error = Some(error.into());
			return None;
		}
	};
	draft.saving = true;
	draft.error = None;
	let settings = state.config.calendar.clone();
	Some((settings, task))
}

/// Records the task for Google, all of it in one write, so that it never shows
/// half made. Nothing here waits for a network: [`name_link`] reads the title of
/// a link that is still unread.
pub(crate) fn write(
	settings: &crate::config::CalendarSettings,
	task: NewTask,
) -> Result<Event, String> {
	let mut prose = task
		.event
		.as_ref()
		.map(|e| e.details.description.clone())
		.unwrap_or_default();
	if let Some(source) = &task.source
		&& !prose.contains(&source.url)
	{
		if !prose.is_empty() {
			prose.push_str("\n\n");
		}
		prose.push_str(&source.url);
	}
	let mut metadata = task.event.as_ref().map(tb::metadata).unwrap_or_default();
	metadata.deadline = task.deadline;
	calendar::operations::create_task_with_schedule(
		settings,
		&task.title,
		&prose,
		Some(metadata),
		calendar::operations::TaskSchedule {
			due: task.due,
			time: task
				.event
				.filter(|draft| !draft.all_day)
				.map(|draft| (draft.start, draft.end)),
			repeat: task.repeat,
		},
	)
}

/// Names a new task after the page its title links to, when nothing read that
/// before it was added: the task is in its list by then, under its link.
fn name_link(state: &State, event: &Event) -> Task<Message> {
	let Some(source) =
		integrations::recognize(&event.title).filter(|source| source.url == event.title)
	else {
		return Task::none();
	};
	let settings = state.config.calendar.clone();
	let id = event.id.clone();
	blocking::run(move || {
		let auth = Auth {
			settings: settings.clone(),
		};
		rename_link(&settings, &id, &source.url, || {
			integrations::fetch(&source, &auth).map(|details| details.title)
		})
	})
	.map(|result| Message::Inbox(Action::Named(result)))
}

/// Gives the task `id` the title `read` finds, unless it has been renamed or
/// removed by then. A page that can't be read leaves the link as the title.
fn rename_link(
	settings: &crate::config::CalendarSettings,
	id: &str,
	link: &str,
	read: impl FnOnce() -> Result<String, String>,
) -> Result<Option<Event>, String> {
	let title = read()?;
	let path = task_db::path().ok_or("Cannot locate the local database")?;
	let Some(task) = calendar::repository::all_events(&path)?
		.into_iter()
		.find(|event| event.id == id && event.title == link)
	else {
		return Ok(None);
	};
	let order = tb::metadata(&task).order;
	zenosyne_core::task_edit::save(
		task,
		settings,
		zenosyne_core::task_edit::Change::Title(title),
		order,
	)
	.map(Some)
	.map_err(|error| error.to_string())
}

/// Adds a task that already has its title and notes, for callers outside the
/// add something popup: the browser extension and the Slack app. The notes keep the
/// link that lets the task show its source later.
pub fn add(
	settings: &crate::config::CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	deadline: Option<Deadline>,
) -> Result<Event, String> {
	create_event_with_metadata(
		settings,
		title,
		notes,
		due,
		Some(tb::Metadata {
			deadline,
			..Default::default()
		}),
	)
}

/// Like [`add`], but waits for Google's answer. Blocking: for a short-lived
/// process that exits immediately afterwards, such as the browser extension's
/// native host when no Zenosyne window is running.
pub fn add_blocking(
	settings: &crate::config::CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	deadline: Option<Deadline>,
) -> Result<Event, String> {
	zenosyne_core::task_edit::create_inbox_task_blocking(
		settings,
		title,
		notes,
		due,
		Some(tb::Metadata {
			deadline,
			..Default::default()
		}),
	)
}

/// Records a task and returns the local [`Event`] shown while it is sent.
fn create_event_with_metadata(
	settings: &crate::config::CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<tb::Metadata>,
) -> Result<Event, String> {
	zenosyne_core::task_edit::create_inbox_task(settings, title, notes, due, metadata)
}

/// Remembers the list a new task went to, for the time before a sync brings
/// that list's name back.
pub(crate) fn note_list(state: &mut State, event: &Event) {
	if event.is_task() {
		state.inbox.created_list = Some(event.calendar_id.clone());
	}
}

fn created(state: &mut State, result: Result<Event, DraftError>) -> Task<Message> {
	match result {
		Ok(event) => {
			note_list(state, &event);
			let zoom = creation::entry_wants_zoom(state).then(|| event.details.link.clone());
			let reviewing = crate::image_input::saved(state);
			if !reviewing {
				close_draft(state);
			}
			if let Some(link) = zoom {
				crate::app::open_zoom_setup(state, &link);
			}
			let naming = name_link(state, &event);
			if event.is_task() {
				state.calendar.replace_task(&event.id, &event);
			} else {
				state.calendar.add_event(event);
			}
			// Brings the Inbox list itself, if this made it, into the app.
			let refresh = Task::batch([crate::app::refresh_week_after_write(state), naming]);
			if reviewing && state.inbox.image.adding_all {
				Task::batch([refresh, crate::image_input::add_next(state)])
			} else {
				refresh
			}
		}
		Err(error) => {
			state.inbox.image.adding_all = false;
			if let Some(draft) = creation::entry_mut(state) {
				draft.saving = false;
			}
			if let Some(draft) = state.inbox.draft.as_mut() {
				draft.saving = false;
				draft.error = Some(error);
			}
			Task::none()
		}
	}
}

fn schedule(state: &mut State, id: String, day: NaiveDate) -> Task<Message> {
	state.inbox.error = None;
	state.inbox.scheduling = None;
	state.inbox.picker = None;
	tb::update(state, tb::Action::ScheduleDay(id, day))
}

pub fn today() -> NaiveDate {
	crate::clock::now().date_naive()
}

/// Opens the add something popup already planned for `start` to `end`, as when a
/// range is chosen on the calendar.
pub(crate) fn new_something_at(
	state: &mut State,
	title: String,
	start: chrono::DateTime<Local>,
	end: chrono::DateTime<Local>,
) -> Task<Message> {
	let focus = update(state, Action::NewTask);
	let Some(draft) = state.inbox.draft.as_mut() else {
		return focus;
	};
	let day = start.date_naive().to_string();
	draft.set_title(title);
	draft.due = day.clone();
	draft.editor.date = day;
	draft.editor.start_time = start.format("%H:%M").to_string();
	draft.editor.end_time = end.format("%H:%M").to_string();
	if let Some(event) = draft.event.as_mut() {
		event.start = start;
		event.end = end;
		event.all_day = false;
	}
	focus
}

/// Apply a fully validated voice patch as a new quick-add baseline.
pub(crate) fn apply_voice(state: &mut State, patch: crate::voice::Patch) {
	let settings = &state.config.calendar;
	let Some(draft) = state.inbox.draft.as_mut().filter(|d| !d.saving) else {
		return;
	};
	// Compute the schedule before changing fields so invalid combinations are atomic.
	let schedule = if patch.due.is_some() || patch.due_time.is_some() {
		let day = patch.due.as_deref().unwrap_or(&draft.due);
		let old = draft.event.as_ref();
		let time = patch.due_time.clone().unwrap_or_else(|| {
			old.filter(|e| !e.all_day)
				.map(|e| e.start.format("%H:%M").to_string())
				.unwrap_or_default()
		});
		let result = if day.is_empty() || time.is_empty() {
			let day = if day.is_empty() {
				Some(UNDATED)
			} else {
				chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
			};
			day.map(|day| {
				let start = calendar::at_clock(day, 0, 0);
				(start, start + Duration::days(1), true)
			})
		} else {
			crate::voice::due_start(day, &time).ok().map(|start| {
				let duration = old
					.filter(|e| !e.all_day)
					.map(|e| e.end - e.start)
					.filter(|d| *d > Duration::zero())
					.unwrap_or_else(|| {
						let estimate = patch
							.minutes
							.or_else(|| old.map(|e| tb::metadata(e).minutes))
							.unwrap_or(0);
						Duration::minutes(i64::from(settings.task_minutes(estimate)))
					});
				(start, start + duration, false)
			})
		};
		let Some(result) = result else {
			draft.error = Some("Invalid due date or time in your time zone".into());
			return;
		};
		Some(result)
	} else {
		None
	};
	if let Some(value) = patch.title {
		draft.set_title(value);
	}
	if let Some(value) = patch.due {
		draft.due = value.clone();
		draft.editor.date = value;
	}
	if let Some(value) = patch.deadline {
		draft.deadline = value.clone();
		draft.editor.deadline = value;
	}
	if let Some(event) = draft.event.as_mut() {
		if let Some((start, end, all_day)) = schedule {
			event.start = start;
			event.end = end;
			event.all_day = all_day;
			draft.editor.start_time = if all_day {
				String::new()
			} else {
				start.format("%H:%M").to_string()
			};
			draft.editor.end_time = if all_day {
				String::new()
			} else {
				end.format("%H:%M").to_string()
			};
		}
		if let Some(value) = patch.description {
			event.details.description = value.clone();
			state.task_description = crate::editor::Content::with_text(&value);
		}
		if let Some(data) = event.details.task_data.as_mut() {
			if let Some(value) = patch.priority {
				data.metadata.priority = value;
			}
			if let Some(value) = patch.minutes {
				data.metadata.minutes = value;
			}
			if let Some(value) = patch.labels {
				data.metadata.labels = value;
			}
			if let Some(value) = patch.projects {
				data.metadata.projects = value;
			}
		}
	}
	draft.quick_base = None;
	draft.quick_applied = None;
	draft.error = None;
}

#[cfg(test)]
mod new_task_tests;
#[cfg(test)]
mod tests;

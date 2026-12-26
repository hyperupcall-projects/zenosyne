//! Type switching and saving for the sidebar's shared creation form. Events,
//! time blocks and habits are filled in by the form that edits them.
use super::*;
use calendar::DraftKind;
use chrono::Timelike;

fn entry_id(kind: DraftKind) -> &'static str {
	match kind {
		DraftKind::TimeBlock => ENTRY_BLOCK_ID,
		DraftKind::Habit => ENTRY_HABIT_ID,
		_ => ENTRY_EVENT_ID,
	}
}

pub(crate) fn select(state: &mut State, kind: DraftKind) -> Task<Message> {
	// Sleep is recorded from the calendar itself.
	if kind == DraftKind::Sleep {
		return Task::none();
	}
	let Some(task) = state.inbox.draft.as_ref() else {
		return Task::none();
	};
	if task.saving || task.fetching || state.inbox.voice.active() || state.inbox.image.busy {
		return Task::none();
	}
	let previous = task.kind.unwrap_or(DraftKind::Task);
	if previous == kind {
		return Task::none();
	}
	// An answer on its way to the open event's draft has to find it there.
	if previous == DraftKind::Task
		&& state
			.calendar
			.edit_draft
			.as_ref()
			.is_some_and(|draft| draft.saving || draft.loading)
	{
		return Task::none();
	}
	crate::image_input::stash(state);
	// A proposal goes back to the list it came from, so the form keeps no
	// second copy of it.
	let proposal = state.inbox.image.selected.take().is_some();
	let task = state.inbox.draft.as_ref().unwrap();
	let (title, description) = if previous == DraftKind::Task {
		(
			task.title.clone(),
			task.event
				.as_ref()
				.map(|event| event.details.description.clone())
				.unwrap_or_default(),
		)
	} else {
		let entry = state.calendar.edit_draft.take();
		let common = entry
			.as_ref()
			.map(|entry| (entry.title.clone(), entry.description.clone()))
			.unwrap_or_default();
		if !proposal {
			state.inbox.entry_drafts.extend(entry);
		}
		state.calendar.edit_draft = state.inbox.outer_edit_draft.take();
		common
	};
	state.picker = None;
	state.task_editor_mut().estimate_task = None;
	state.calendar.error = None;
	state.inbox.draft.as_mut().unwrap().error = None;
	if kind == DraftKind::Task {
		let task = state.inbox.draft.as_mut().unwrap();
		task.set_title(title.clone());
		task.kind = None;
		if let Some(event) = &mut task.event {
			event.title = title;
			event.details.description = description.clone();
			state.task_description = crate::editor::Content::with_text(&description);
		}
		return operation::focus(TITLE_FIELD);
	}
	open_entry(state, kind, title, description);
	// Every type's title takes the same place, so typing carries on there.
	operation::focus(TITLE_FIELD)
}

/// Shows the controls for `capture` at the top of the form and starts it: the
/// microphone listens, the camera takes a picture or the file picker opens.
/// The rest of the form stays as it is.
pub(crate) fn capture(state: &mut State, capture: Capture) -> Task<Message> {
	use crate::image_input::{Action as Image, Source};
	let busy = state.inbox.voice.active() || state.inbox.image.busy;
	let Some(draft) = state.inbox.draft.as_mut() else {
		return Task::none();
	};
	if draft.saving || draft.fetching || busy {
		return Task::none();
	}
	draft.capture = capture;
	draft.error = None;
	state.inbox.image.clear_picture();
	match capture {
		Capture::Manual => Task::none(),
		Capture::Voice => crate::voice::update(state, crate::voice::Action::Toggle),
		Capture::Text => crate::image_input::focus_text(),
		Capture::Picture => crate::image_input::update(state, Image::Import(Source::Camera)),
		Capture::Upload => crate::image_input::update(state, Image::Import(Source::File)),
	}
}

/// Puts the media controls away, along with what they are still working on.
/// Events already found stay up for review.
pub(crate) fn close_media(state: &mut State) {
	let Some(draft) = state.inbox.draft.as_mut().filter(|draft| !draft.saving) else {
		return;
	};
	draft.capture = Capture::Manual;
	state.inbox.voice.cancel();
	state.inbox.image.call_off();
}

/// Where a new item starts: when the task being written is planned, or else
/// this hour on the day in view.
fn default_range(state: &State) -> (chrono::DateTime<Local>, chrono::DateTime<Local>) {
	state
		.inbox
		.draft
		.as_ref()
		.and_then(|task| task.event.as_ref())
		.filter(|event| !event.all_day && event.end > event.start)
		.map(|event| (event.start, event.end))
		.unwrap_or_else(|| {
			let start = calendar::at_clock(state.calendar.day, crate::clock::now().hour(), 0);
			(start, start + Duration::hours(1))
		})
}

/// The item being created, as the form that edits it reads it.
fn entry_event(state: &State, kind: DraftKind) -> Event {
	let (start, end) = default_range(state);
	let settings = &state.config.calendar;
	let app_calendar = settings.app_calendar.clone().unwrap_or_default();
	let (calendar_id, color) = match kind {
		DraftKind::Event => {
			let id = state
				.calendar
				.default_calendar_id(settings)
				.unwrap_or_default();
			let color = state.calendar.calendar_color(&id);
			(id, color)
		}
		DraftKind::Habit => (app_calendar, settings.habit_color()),
		_ => (app_calendar, settings.time_block_color()),
	};
	Event {
		color,
		details: calendar::Details {
			habit: kind == DraftKind::Habit,
			..Default::default()
		},
		..Event::new(entry_id(kind), calendar_id, String::new(), start, end)
	}
}

/// A draft of something that does not exist yet.
fn entry_draft(event: &Event) -> calendar::EditDraft {
	let mut draft = calendar::EditDraft::from_event(event);
	draft.meeting = calendar::meeting::Form::default();
	if event.details.habit {
		draft.rule = crate::recurrence::Rule::weekly(event.start.date_naive());
	}
	draft
}

/// Shows `kind` in the form that edits it, on a draft of its own.
fn open_entry(state: &mut State, kind: DraftKind, title: String, description: String) {
	let mut event = entry_event(state, kind);
	let cached = state
		.inbox
		.entry_drafts
		.iter()
		.position(|draft| draft.id == event.id);
	let mut draft = match cached {
		Some(index) => state.inbox.entry_drafts.remove(index),
		None => entry_draft(&event),
	};
	draft.title = title;
	draft.description = description;
	state.inbox.outer_edit_draft = state.calendar.edit_draft.replace(draft);
	let form = state.inbox.draft.as_mut().unwrap();
	event.details.habit_id = form.chosen_habit.clone();
	form.entry = Some(event);
	form.kind = Some(kind);
}

/// A new event read from a picture, waiting to be reviewed in the form.
pub(crate) fn picture_draft(
	calendar_id: String,
	start: chrono::DateTime<Local>,
	end: chrono::DateTime<Local>,
	all_day: bool,
) -> calendar::EditDraft {
	entry_draft(&Event {
		all_day,
		..Event::new(ENTRY_EVENT_ID, calendar_id, String::new(), start, end)
	})
}

/// Keeps the event typed into the form while a proposal takes its place.
pub(crate) fn set_event_aside(state: &mut State) {
	if let Some(event) = entry(state)
		.filter(|draft| draft.id == ENTRY_EVENT_ID)
		.cloned()
	{
		state
			.inbox
			.entry_drafts
			.retain(|draft| draft.id != ENTRY_EVENT_ID);
		state.inbox.entry_drafts.push(event);
	}
}

/// Brings back the event the proposals took the place of, once the last of
/// them is removed.
pub(crate) fn resume_event(state: &mut State) {
	if entry(state).is_none_or(|draft| draft.id != ENTRY_EVENT_ID) {
		return;
	}
	let kept = state
		.inbox
		.entry_drafts
		.iter()
		.position(|draft| draft.id == ENTRY_EVENT_ID);
	state.calendar.edit_draft = Some(match kept {
		Some(index) => state.inbox.entry_drafts.remove(index),
		None => entry_draft(&entry_event(state, DraftKind::Event)),
	});
}

fn is_entry(draft: &calendar::EditDraft) -> bool {
	[ENTRY_EVENT_ID, ENTRY_BLOCK_ID, ENTRY_HABIT_ID].contains(&draft.id.as_str())
}

/// The draft of the item being created, if one is.
pub(crate) fn entry(state: &State) -> Option<&calendar::EditDraft> {
	state.calendar.edit_draft.as_ref().filter(|d| is_entry(d))
}

pub(super) fn entry_mut(state: &mut State) -> Option<&mut calendar::EditDraft> {
	state.calendar.edit_draft.as_mut().filter(|d| is_entry(d))
}

/// Gives the edit draft back to whatever was open behind the form.
pub(super) fn release_edit_draft(state: &mut State) {
	if entry(state).is_some() {
		state.calendar.edit_draft = state.inbox.outer_edit_draft.take();
	}
	state.inbox.outer_edit_draft = None;
}

/// Keeps the habit picked for a new habit event until it is added. Answers
/// whether the creation form had one to keep it for.
pub(crate) fn choose_habit(state: &mut State, habit_id: Option<String>) -> bool {
	let name = habit_id
		.as_deref()
		.and_then(|id| state.habits.library.habit(id))
		.map(|habit| habit.name.clone());
	let Some(form) = state
		.inbox
		.draft
		.as_mut()
		.filter(|form| form.kind == Some(DraftKind::Habit))
	else {
		return false;
	};
	form.chosen_habit.clone_from(&habit_id);
	if let Some(entry) = form.entry.as_mut() {
		entry.details.habit_id = habit_id;
	}
	if let (Some(name), Some(draft)) = (name, entry_mut(state)) {
		draft.title = name;
	}
	true
}

/// Whether saving this new event still leaves Zoom to be added on Google.
pub(crate) fn wants_zoom(
	settings: &crate::config::CalendarSettings,
	draft: &calendar::EditDraft,
) -> bool {
	settings.app_calendar.as_deref() != Some(draft.calendar_id.as_str())
		&& draft.meeting.zoom_wanted()
		&& !calendar::meeting::has_zoom_link(&draft.description)
}

pub(super) fn entry_wants_zoom(state: &State) -> bool {
	entry(state)
		.filter(|draft| draft.id == ENTRY_EVENT_ID)
		.is_some_and(|draft| wants_zoom(&state.config.calendar, draft))
}

/// Validate before starting any persistence or network work.
fn validate(kind: DraftKind, draft: &calendar::EditDraft) -> Result<(), String> {
	if deadline::parse_date(&draft.date_text).is_err()
		|| deadline::parse_date(&draft.end_date_text).is_err()
		|| (!draft.all_day
			&& (calendar::parse_clock(&draft.start_text).is_none()
				|| calendar::parse_clock(&draft.end_text).is_none()))
	{
		return Err("Enter valid dates and times, with the end after the start".into());
	}
	draft.validate()?;
	if kind == DraftKind::Event && draft.calendar_id.is_empty() {
		return Err("Connect Google Calendar in Settings to add events".into());
	}
	Ok(())
}

pub(super) fn create(state: &mut State) -> Task<Message> {
	let Some(kind) = state
		.inbox
		.draft
		.as_ref()
		.filter(|form| !form.saving && !form.fetching)
		.and_then(|form| form.kind)
	else {
		return Task::none();
	};
	let imported = state.inbox.image.selected.is_some();
	state.inbox.draft.as_mut().unwrap().error = None;
	let Some(entry) = entry_mut(state) else {
		return Task::none();
	};
	entry.meeting.add_typed_address();
	if let Err(error) = validate(kind, entry).and_then(|()| {
		if kind == DraftKind::Event {
			prepare_event_insert(entry)?;
		}
		Ok(())
	}) {
		if imported {
			state.inbox.draft.as_mut().unwrap().error = Some(error.into());
		} else {
			state.calendar.error = Some(error);
		}
		return Task::none();
	}
	let draft = entry.clone();
	let (habit, persist) = if kind == DraftKind::Habit {
		let chosen = state
			.inbox
			.draft
			.as_ref()
			.and_then(|form| form.chosen_habit.clone())
			.filter(|id| state.habits.library.habit(id).is_some());
		let (id, task) = match chosen {
			Some(id) => (id, Task::none()),
			None => crate::habits::habit_for_title(state, &draft.title),
		};
		(Some(id), task)
	} else {
		(None, Task::none())
	};
	state.inbox.draft.as_mut().unwrap().saving = true;
	entry_mut(state).unwrap().saving = true;
	state.calendar.error = None;
	let settings = state.config.calendar.clone();
	let color = if kind == DraftKind::Event {
		state.calendar.calendar_color(&draft.calendar_id)
	} else {
		entry_event(state, kind).color
	};
	Task::batch([
		persist,
		blocking::run(move || write_entry(&settings, draft, kind, habit, color))
			.map(|result| Message::Inbox(Action::Created(result.map_err(Into::into)))),
	])
}

pub(crate) fn prepare_event_insert(draft: &mut calendar::EditDraft) -> Result<(), String> {
	if draft.creation_id.is_none() {
		draft.creation_id = Some(calendar::operations::new_id()?);
	}
	Ok(())
}

/// Writes a new event, time block or habit from the draft that filled it in, and
/// builds the local [`Event`] for it.
pub(crate) fn write_entry(
	settings: &crate::config::CalendarSettings,
	draft: calendar::EditDraft,
	kind: DraftKind,
	habit: Option<String>,
	color: iced::Color,
) -> Result<Event, calendar::google::GoogleError> {
	let description = if kind == DraftKind::TimeBlock {
		calendar::event_description(&draft.description)
	} else {
		draft.description.clone()
	};
	let mut event = Event {
		all_day: draft.all_day,
		color,
		details: calendar::Details {
			description: description.clone(),
			color_id: calendar::colors::selection(&draft.color_input)?,
			projects: draft.projects.ids.clone(),
			labels: draft.labels.clone(),
			recurrence: draft.recurrence_lines()?,
			options: draft.options.clone(),
			..Default::default()
		},
		..Event::new(
			String::new(),
			draft.calendar_id.clone(),
			draft.title.trim(),
			draft.start,
			draft.end,
		)
	};
	match kind {
		DraftKind::Habit => {
			let habit = habit.ok_or("Choose a habit name")?;
			let color = calendar::colors::selection(&draft.color_input)?;
			let saved = calendar::create_habit(&draft, color.as_deref(), &habit)?;
			event.id = saved.id;
			event.calendar_id = saved.calendar_id;
			event.details.habit = true;
			event.details.habit_id = Some(habit);
		}
		DraftKind::TimeBlock => {
			let (id, calendar) =
				calendar::create_time_block_from(settings.app_calendar.as_deref(), &draft)?;
			event.id = id;
			event.calendar_id = calendar;
		}
		DraftKind::Event => {
			let saved = calendar::all_day::create_confirmed(&draft, &description, &draft.meeting)?;
			event.id = saved.id;
			event.details.link = saved.link;
			event.details.meeting = saved.meeting;
			if draft.combined {
				event.details.all_day_pair = draft.all_day_pair.or(draft.creation_id);
				if let Ok(db) = zenosyne_core::task_db::open() {
					event.details.task_data = db.lookup(&event)?;
				}
			}
			event.details.attendance = calendar::meeting::Attendance {
				guests: draft.meeting.guests.clone(),
				permissions: draft.meeting.permissions,
				organizer: true,
				own_email: None,
			};
		}
		DraftKind::Task | DraftKind::Sleep => {
			return Err("This type is not created from this form".into());
		}
	}
	Ok(event)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn state() -> State {
		let mut state = State::blank();
		let _ = super::super::update(&mut state, Action::NewTask);
		let _ = super::super::update(&mut state, Action::Title("Study".into()));
		state
	}

	fn open(state: &State) -> &calendar::EditDraft {
		state.calendar.edit_draft.as_ref().unwrap()
	}

	#[test]
	fn switching_types_keeps_common_text_and_each_types_fields() {
		let mut state = state();
		let _ = select(&mut state, DraftKind::Event);
		let event = state.calendar.edit_draft.as_mut().unwrap();
		event.title = "Read a chapter".into();
		event.description = "Take notes".into();
		event.calendar_id = "chosen-calendar".into();
		event.set_start_text("11:15".into());
		let start = event.start;

		let _ = select(&mut state, DraftKind::Habit);
		assert_eq!(open(&state).id, ENTRY_HABIT_ID);
		assert_eq!(open(&state).title, "Read a chapter");
		assert_eq!(open(&state).description, "Take notes");
		assert_eq!(
			open(&state).rule.repeat,
			crate::recurrence::RepeatMode::Weekly
		);
		let _ = select(&mut state, DraftKind::Event);
		assert_eq!(open(&state).start, start);
		assert_eq!(open(&state).calendar_id, "chosen-calendar");
		assert_eq!(
			open(&state).rule.repeat,
			crate::recurrence::RepeatMode::Never
		);

		let _ = select(&mut state, DraftKind::Task);
		assert!(state.calendar.edit_draft.is_none());
		let task = state.inbox.draft.as_ref().unwrap();
		assert_eq!(task.title, "Read a chapter");
		assert_eq!(
			task.event.as_ref().unwrap().details.description,
			"Take notes"
		);
		let _ = select(&mut state, DraftKind::Event);
		assert_eq!(open(&state).start, start);
	}

	#[test]
	fn sidebar_creation_preserves_an_existing_calendar_draft() {
		let mut state = State::blank();
		let start = crate::clock::now();
		let mut old = calendar::Draft::new("original".into(), start, start + Duration::hours(1));
		old.title = "Unfinished event".into();
		state.calendar.draft = Some(old.clone());
		let _ = super::super::update(&mut state, Action::NewTask);
		let _ = select(&mut state, DraftKind::Event);
		let _ = crate::app::update(
			&mut state,
			Message::EventDraft(crate::app::EventDraftMessage::EventDraftStarted {
				start: start + Duration::days(1),
				end: start + Duration::days(1) + Duration::hours(1),
			}),
		);
		assert!(state.calendar.draft.is_none(), "the form owns the moment");
		let _ = super::super::update(&mut state, Action::Cancel);
		assert_eq!(state.calendar.draft, Some(old));
	}

	#[test]
	fn invalid_fields_keep_the_form_open_without_saving() {
		for kind in [DraftKind::Event, DraftKind::TimeBlock, DraftKind::Habit] {
			let mut state = state();
			let _ = select(&mut state, kind);
			state.calendar.edit_draft.as_mut().unwrap().date_text = "invalid".into();
			let _ = create(&mut state);
			assert!(
				state
					.calendar
					.error
					.as_deref()
					.unwrap()
					.contains("valid dates")
			);
			assert!(!state.inbox.draft.as_ref().unwrap().saving);
			assert!(!open(&state).saving);
		}
	}

	#[test]
	fn a_new_event_needs_a_calendar_to_go_on() {
		let mut state = state();
		let _ = select(&mut state, DraftKind::Event);
		state
			.calendar
			.edit_draft
			.as_mut()
			.unwrap()
			.calendar_id
			.clear();
		let _ = create(&mut state);
		assert!(state.calendar.error.as_deref().unwrap().contains("Connect"));
		assert!(!state.inbox.draft.as_ref().unwrap().saving);
	}

	#[test]
	fn saving_locks_type_switching_and_cancellation_and_errors_allow_retry() {
		let mut state = state();
		let _ = select(&mut state, DraftKind::TimeBlock);
		state.inbox.draft.as_mut().unwrap().saving = true;
		state.calendar.edit_draft.as_mut().unwrap().saving = true;
		let _ = select(&mut state, DraftKind::Task);
		let _ = super::super::update(&mut state, Action::Cancel);
		assert_eq!(
			state.inbox.draft.as_ref().unwrap().kind,
			Some(DraftKind::TimeBlock)
		);
		let _ = super::super::update(&mut state, Action::Created(Err("Could not save".into())));
		assert!(!open(&state).saving);
		assert!(!state.inbox.draft.as_ref().unwrap().saving);
		let draft = state.inbox.draft.as_ref().unwrap();
		assert_eq!(draft.error.as_ref().unwrap().message, "Could not save");
		let _ = super::super::update(&mut state, Action::Cancel);
		assert!(state.inbox.draft.is_none());
		assert!(state.calendar.draft.is_none());
		assert!(state.calendar.edit_draft.is_none());
		assert!(state.inbox.entry_drafts.is_empty());
	}

	#[test]
	fn every_type_is_filled_in_on_the_draft_that_edits_it() {
		for (kind, id) in [
			(DraftKind::Event, ENTRY_EVENT_ID),
			(DraftKind::TimeBlock, ENTRY_BLOCK_ID),
			(DraftKind::Habit, ENTRY_HABIT_ID),
		] {
			let mut state = state();
			let _ = select(&mut state, kind);
			assert!(state.calendar.draft.is_none());
			assert_eq!(open(&state).id, id);
			assert_eq!(open(&state).title, "Study");
			assert!(open(&state).meeting.can_manage, "{kind:?}");
			state
				.calendar
				.edit_draft
				.as_mut()
				.unwrap()
				.labels
				.push("deep".into());
			let start = open(&state).start;

			// Other types carry the title along, and this one's own fields wait.
			let _ = crate::app::update(
				&mut state,
				Message::EventEdit(crate::app::EventEditMessage::EventEditTitleChanged(
					"Revise".into(),
				)),
			);
			let _ = select(&mut state, DraftKind::Task);
			assert_eq!(state.inbox.draft.as_ref().unwrap().title, "Revise");
			let _ = select(&mut state, kind);
			assert_eq!((open(&state).start, open(&state).labels.len()), (start, 1));
			assert_eq!(open(&state).title, "Revise");
		}
	}

	#[test]
	fn a_habit_picked_for_a_new_habit_event_is_kept_across_types() {
		let mut state = state();
		let id = crate::habits::habit_for_title(&mut state, "Stretch").0;
		let _ = select(&mut state, DraftKind::Habit);
		assert!(choose_habit(&mut state, Some(id.clone())));
		assert_eq!(open(&state).title, "Stretch");
		let _ = select(&mut state, DraftKind::Event);
		assert!(!choose_habit(&mut state, None), "only a habit has one");
		let _ = select(&mut state, DraftKind::Habit);
		let form = state.inbox.draft.as_ref().unwrap();
		let entry = form.entry.as_ref().unwrap();
		assert_eq!(entry.details.habit_id.as_deref(), Some(id.as_str()));
	}

	#[test]
	fn a_new_item_gives_the_open_events_draft_back() {
		let mut state = state();
		let event = calendar::sample_snapshot().events.remove(0);
		let opened = calendar::EditDraft::from_event(&event);
		state.calendar.edit_draft = Some(opened.clone());
		let _ = select(&mut state, DraftKind::TimeBlock);
		assert_eq!(open(&state).id, ENTRY_BLOCK_ID);
		let _ = select(&mut state, DraftKind::Event);
		assert_eq!(open(&state).id, ENTRY_EVENT_ID);
		let _ = select(&mut state, DraftKind::Task);
		assert_eq!(state.calendar.edit_draft.as_ref(), Some(&opened));
		let _ = select(&mut state, DraftKind::Habit);
		let _ = super::super::update(&mut state, Action::Cancel);
		assert_eq!(state.calendar.edit_draft, Some(opened));
	}

	#[test]
	fn the_open_events_draft_is_not_taken_while_it_is_being_saved() {
		let mut state = state();
		let event = calendar::sample_snapshot().events.remove(0);
		let mut opened = calendar::EditDraft::from_event(&event);
		opened.saving = true;
		state.calendar.edit_draft = Some(opened);
		let _ = select(&mut state, DraftKind::TimeBlock);
		assert_eq!(state.inbox.draft.as_ref().unwrap().kind, None);
		assert_eq!(open(&state).id, event.id);
	}

	#[test]
	fn a_new_item_is_checked_like_an_edited_one() {
		let mut state = state();
		let _ = select(&mut state, DraftKind::TimeBlock);
		let block = state.calendar.edit_draft.as_mut().unwrap();
		block.end = block.start;
		let _ = create(&mut state);
		assert_eq!(
			state.calendar.error.as_deref(),
			Some("The end time has to be after the start")
		);
		assert!(!state.inbox.draft.as_ref().unwrap().saving);

		let block = state.calendar.edit_draft.as_mut().unwrap();
		block.end = block.start + Duration::hours(1);
		let _ = create(&mut state);
		assert!(state.inbox.draft.as_ref().unwrap().saving);
		assert!(open(&state).saving);
	}
}

//! What an open editor changes: how many of its fields, and how the calendar
//! looks with them.
//!
//! An [`EditDraft`] is only written on Save. Until then the views draw the
//! event as saving would leave it, through [`Store::shown`], while
//! [`Store::events`] and everything that reads or writes it keep the saved
//! event. Closing the editor drops the draft, and the preview with it.

use super::{
	Details, EditDraft, Event, SaveScope, Store,
	all_day::{self, Write},
	colors, event_options, move_start_day,
};
use crate::habits::Library;

/// What the IDs of events that only exist in a preview start with.
const PREVIEW_ID: &str = "zenosyne-preview:";

/// Whether this event is only drawn as part of a preview, such as a day a new
/// repeat will fall on. It cannot be opened: there is nothing to open yet.
pub fn is_preview(id: &str) -> bool {
	id.starts_with(PREVIEW_ID)
}

/// A part of the editor that counts as one change, whatever it took to make:
/// two labels added are one change to the labels. The Meeting section counts
/// its own, in [`super::meeting::Form::edit_count`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
	Title,
	Description,
	Color,
	/// When it is: the days, the clock times and the All-day control.
	Time,
	Calendar,
	Projects,
	Labels,
	Deadline,
	Repeat,
	Availability,
	Visibility,
	Notifications,
	Sleep,
	Location,
	Habit,
	Hidden,
	Notes,
}

impl EditDraft {
	/// The parts edited since the editor opened or last saved. What changed
	/// on the event elsewhere in the meantime is not an edit.
	fn edits(&self) -> Vec<Part> {
		let Some(saved) = self.saved.as_deref() else {
			return Vec::new();
		};
		let time = |draft: &Self| (draft.start, draft.end, draft.all_day_mode());
		[
			(Part::Title, self.title != saved.title),
			(
				Part::Description,
				// A text editor may end its text with a line break of its own.
				self.description.trim_end() != saved.description.trim_end(),
			),
			(Part::Color, self.color_input != saved.color_input),
			(Part::Time, time(self) != time(saved)),
			(Part::Calendar, self.calendar_id != saved.calendar_id),
			(Part::Projects, self.projects.ids != saved.projects.ids),
			(Part::Labels, self.labels != saved.labels),
			(
				Part::Deadline,
				self.deadline_text.trim() != saved.deadline_text.trim(),
			),
			(
				Part::Repeat,
				self.recurrence_changed && self.rule != saved.rule,
			),
			(
				Part::Availability,
				self.options.transparency != saved.options.transparency,
			),
			(
				Part::Visibility,
				self.options.visibility != saved.options.visibility,
			),
			(
				Part::Notifications,
				!self.options.same_notifications(&saved.options),
			),
			(Part::Sleep, self.sleep != saved.sleep),
			(Part::Location, self.place.is_some()),
			(Part::Habit, self.habit_changed),
			(Part::Hidden, self.hidden.is_some()),
			(Part::Notes, !self.notes.is_empty()),
		]
		.into_iter()
		.filter_map(|(part, edited)| edited.then_some(part))
		.collect()
	}

	/// How many of the editor's fields hold a change that is not saved.
	pub fn change_count(&self) -> usize {
		self.edits().len() + self.meeting.edit_count()
	}

	/// Takes the draft as it stands for the saved one, which later edits are
	/// told apart from.
	pub fn settle(&mut self) {
		self.saved = None;
		self.saved = Some(Box::new(self.clone()));
	}

	/// Shows a repeat rule that loaded after the editor opened.
	pub fn load_rule(&mut self, rule: crate::recurrence::Rule) {
		if let Some(saved) = &mut self.saved {
			saved.rule.clone_from(&rule);
		}
		self.rule = rule;
	}

	/// Shows the name of the habit the event counts towards, which is not the
	/// user's edit.
	pub(super) fn load_title(&mut self, title: &str) {
		title.clone_into(&mut self.title);
		if let Some(saved) = &mut self.saved {
			title.clone_into(&mut saved.title);
		}
	}

	/// Takes on the time `event` was just moved to outside the editor, by a
	/// drag. Without this the editor would still hold the time from before,
	/// and put it back on the next save.
	pub(super) fn follow_time(&mut self, event: &Event) {
		let mut saved = self.saved.take();
		for draft in std::iter::once(&mut *self).chain(saved.as_deref_mut()) {
			// The editor of a combined pair's all-day half shows the timed
			// half's times, which did not move.
			if draft.all_day != event.all_day {
				continue;
			}
			let moved = Self::from_event(event);
			draft.start = moved.start;
			draft.end = moved.end;
			draft.start_text = moved.start_text;
			draft.end_text = moved.end_text;
			draft.date_text = moved.date_text;
			draft.end_date_text = moved.end_date_text;
		}
		self.saved = saved;
	}

	/// This draft's edits on top of `event` as it is now, leaving out what
	/// cannot be read yet, such as a half-typed color.
	fn onto(&self, event: &Event, events: &[Event], moving: bool) -> Self {
		let mut draft = Self::from_event(event).paired_in(event, events);
		for part in self.edits() {
			match part {
				Part::Title => draft.title.clone_from(&self.title),
				Part::Description => draft.description.clone_from(&self.description),
				Part::Color => {
					if colors::selection(&self.color_input).is_ok() {
						draft.color_input.clone_from(&self.color_input);
					}
				}
				Part::Time => {
					// A drag on its way shows where it was dropped.
					if !moving && self.end > self.start {
						draft.start = self.start;
						draft.end = self.end;
						draft.all_day = self.all_day;
						draft.combined = self.combined;
						draft.all_day_pair.clone_from(&self.all_day_pair);
					}
				}
				Part::Calendar => draft.calendar_id.clone_from(&self.calendar_id),
				Part::Projects => draft.projects.ids.clone_from(&self.projects.ids),
				Part::Labels => draft.labels.clone_from(&self.labels),
				Part::Deadline => {
					if self.deadline().is_ok() {
						draft.deadline_text.clone_from(&self.deadline_text);
					}
				}
				Part::Repeat => {
					if self.recurrence_lines().is_ok() {
						draft.rule.clone_from(&self.rule);
						draft.recurrence_changed = true;
					}
				}
				Part::Availability => draft.options.transparency = self.options.transparency,
				Part::Visibility => draft.options.visibility = self.options.visibility,
				Part::Notifications => {
					draft.options = event_options::EventOptions {
						transparency: draft.options.transparency,
						visibility: draft.options.visibility,
						block_streams: draft.options.block_streams,
						..self.options.clone()
					};
				}
				Part::Sleep => draft.sleep.clone_from(&self.sleep),
				Part::Location => draft.place.clone_from(&self.place),
				Part::Habit => {
					draft.habit_changed = true;
					draft.habit_id.clone_from(&self.habit_id);
				}
				Part::Hidden => draft.hidden = self.hidden,
				// Notes are local and not part of the event.
				Part::Notes => {}
			}
		}
		draft
	}

	/// The event this draft creates, as its preview.
	fn new_event(&self) -> Result<Event, String> {
		Ok(Event {
			all_day: self.all_day,
			details: Details {
				description: self.description.clone(),
				color_id: colors::selection(&self.color_input)?,
				projects: self.projects.ids.clone(),
				labels: self.labels.clone(),
				options: self.options.clone(),
				all_day_pair: self.all_day_pair.clone(),
				..Details::default()
			},
			..Event::new(
				PREVIEW_ID,
				self.calendar_id.clone(),
				self.title.clone(),
				self.start,
				self.end,
			)
		})
	}
}

/// The events drawn differently while one of them is edited.
#[derive(Debug, Default)]
pub(super) struct Preview {
	/// Saved events, each with what is drawn in its place.
	changed: Vec<(Key, Event)>,
	/// Saved events that saving deletes.
	removed: Vec<Key>,
	/// Events that saving creates.
	added: Vec<Event>,
}

/// An event ID with its calendar's: an ID alone can be on two calendars.
#[derive(Debug, PartialEq)]
struct Key(String, String);

impl Key {
	fn of(event: &Event) -> Self {
		Self(event.id.clone(), event.calendar_id.clone())
	}

	fn is(&self, event: &Event) -> bool {
		self.0 == event.id && self.1 == event.calendar_id
	}
}

impl Preview {
	/// What is drawn for the saved `event`, if it still is.
	fn stand_in<'a>(&'a self, event: &'a Event) -> Option<&'a Event> {
		if self.removed.iter().any(|key| key.is(event)) {
			return None;
		}
		let changed = self.changed.iter().find(|(key, _)| key.is(event));
		Some(changed.map_or(event, |(_, edited)| edited))
	}
}

impl Store {
	/// The loaded events as the views draw them, with the open editor's
	/// unsaved changes in place.
	pub(super) fn shown(&self) -> impl Iterator<Item = &Event> {
		self.events
			.iter()
			.filter_map(|event| self.preview.stand_in(event))
			.chain(&self.preview.added)
	}

	/// `event` with the open editor's unsaved changes, if it is the one edited.
	pub fn previewed<'a>(&'a self, event: &'a Event) -> &'a Event {
		self.preview.stand_in(event).unwrap_or(event)
	}

	/// Works out again what the open editor's changes look like. Called after
	/// every message, so the views never lag behind the editor.
	pub fn refresh_preview(&mut self, library: &Library) {
		let mut preview = self.edit_preview().unwrap_or_default();
		for (_, event) in &mut preview.changed {
			library.name_event(event);
		}
		self.preview = preview;
	}

	fn edit_preview(&self) -> Option<Preview> {
		let draft = self.edit_draft.as_ref().filter(|draft| !draft.loading)?;
		if draft.edits().is_empty() {
			return None;
		}
		let original = self.event(&draft.id)?;
		let moving = self.pending.contains_key(&draft.id);
		let draft = draft.onto(original, &self.events, moving);
		let partner = draft.partner_in(original, &self.events);

		let mut preview = Preview::default();
		for write in all_day::plan(original, partner, &draft, SaveScope::Current).ok()? {
			match write {
				Write::Save(target, draft) => {
					let mut event = draft
						.applied_to(&target, SaveScope::Current, &draft.description)
						.ok()?;
					event.details.hidden = draft.hidden.unwrap_or(target.details.hidden);
					event.details.sleep = draft.sleep;
					preview.changed.push((Key::of(&target), event));
				}
				Write::Create(draft) => preview.added.push(draft.new_event().ok()?),
				Write::Delete(target) => preview.removed.push(Key::of(&target)),
			}
		}
		// How far a change to a series reaches is only chosen on Save, so
		// only an event starting to repeat shows the other days it takes.
		if draft.recurrence_changed && !original.is_recurring() {
			self.add_repeats(&mut preview, &draft);
		}
		// An event still being created is drawn by its creation form.
		if !self.events.iter().any(|event| event.id == original.id) {
			preview.added.clear();
		}
		Some(preview)
	}

	/// Adds the days in view that `draft` newly repeats on.
	fn add_repeats(&self, preview: &mut Preview, draft: &EditDraft) {
		let first = draft.start.date_naive();
		let Some(last) = self.loaded_days().last().copied() else {
			return;
		};
		let once: Vec<Event> = preview
			.changed
			.iter()
			.map(|(_, event)| event)
			.chain(&preview.added)
			.cloned()
			.collect();
		for day in draft.rule.occurrences(first, last) {
			if day == first {
				continue;
			}
			for event in &once {
				let on = event.start.date_naive() + (day - first);
				let (start, end) = move_start_day(event.start, event.end, on, event.all_day);
				preview.added.push(Event {
					id: format!("{PREVIEW_ID}{}", preview.added.len()),
					start,
					end,
					..event.clone()
				});
			}
		}
	}

	/// Puts the edits that were just saved on the events themselves, which
	/// holds until the saved copy is read back. Otherwise the calendar would
	/// flash the old event in between.
	pub fn commit_preview(&mut self) {
		let preview = std::mem::take(&mut self.preview);
		for (key, edited) in preview.changed {
			for event in self.events.iter_mut().chain(self.detail_event.iter_mut()) {
				if !key.is(event) {
					continue;
				}
				// Its habit was set when the save began, as far as the save
				// reaches.
				let habit_id = event.details.habit_id.take();
				let habit_override = event.details.habit_override.take();
				event.clone_from(&edited);
				event.details.habit_id = habit_id;
				event.details.habit_override = habit_override;
			}
		}
		self.events
			.retain(|event| !preview.removed.iter().any(|key| key.is(event)));
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{PlacePick, all_day::Mode, meeting, sample_snapshot};
	use crate::config::CalendarSettings;
	use crate::recurrence::Action as Repeat;
	use chrono::Duration;

	/// A store with the editor open on `id`.
	fn editing(id: &str) -> Store {
		let mut store = Store::with_snapshot(sample_snapshot());
		let event = store.event(id).unwrap();
		store.edit_draft = Some(EditDraft::from_event(event).paired_in(event, &store.events));
		store
	}

	fn draft(store: &mut Store) -> &mut EditDraft {
		store.edit_draft.as_mut().unwrap()
	}

	fn timed(store: &Store) -> Vec<Event> {
		let settings = CalendarSettings::default();
		let events = store.timed_events_on(store.day, &settings);
		events.into_iter().cloned().collect()
	}

	fn preview(store: &mut Store) {
		store.refresh_preview(&Library::default());
	}

	#[test]
	fn edits_show_on_the_calendar_and_leave_the_saved_event_alone() {
		let mut store = editing("standup");
		let saved = store.events.clone();
		let edit = draft(&mut store);
		edit.title = "Planning".into();
		edit.color_input = "5".into();
		edit.calendar_id = "personal".into();
		edit.set_start_text("15:00".into());
		edit.set_end_text("16:00".into());
		preview(&mut store);

		let shown = timed(&store);
		let event = shown.iter().find(|event| event.id == "standup").unwrap();
		assert_eq!(event.title, "Planning");
		assert_eq!(event.details.color_id.as_deref(), Some("5"));
		assert_eq!(event.calendar_id, "personal");
		assert_eq!((event.end - event.start).num_minutes(), 60);
		assert_eq!(
			shown.len(),
			timed(&Store::with_snapshot(sample_snapshot())).len()
		);
		assert_eq!(store.events, saved);
		assert_eq!(store.event("standup").unwrap().title, "Standup");

		// Closing the editor drops the edits.
		store.edit_draft = None;
		preview(&mut store);
		assert!(timed(&store).iter().all(|event| event.title != "Planning"));
	}

	#[test]
	fn each_edited_field_counts_once_until_it_is_put_back() {
		let mut store = editing("standup");
		let edit = draft(&mut store);
		assert_eq!(edit.change_count(), 0);
		edit.labels = vec!["one".into(), "two".into()];
		assert_eq!(edit.change_count(), 1);
		// Moving the start and the end is one change to the time.
		edit.set_start_text("15:00".into());
		edit.set_end_text("16:00".into());
		assert_eq!(edit.change_count(), 2);
		edit.meeting.update(meeting::Action::Add {
			email: "ada@example.com".into(),
			name: "Ada".into(),
		});
		edit.hidden = Some(true);
		edit.stage_note("note", true);
		assert_eq!(edit.change_count(), 5);

		edit.set_start_text("09:00".into());
		edit.set_end_text("09:30".into());
		edit.labels.clear();
		assert_eq!(edit.change_count(), 3);
	}

	#[test]
	fn toggles_put_back_are_not_changes() {
		use event_options::Action;
		let mut store = editing("standup");
		let edit = draft(&mut store);
		let day = edit.start.date_naive();
		edit.options.update(Action::CategoryDefault(false));
		edit.recurrence_changed = true;
		edit.rule
			.apply_action(Repeat::Repeat(crate::recurrence::RepeatMode::Daily), day);
		assert_eq!(edit.change_count(), 2);
		edit.options.update(Action::CategoryDefault(true));
		edit.rule
			.apply_action(Repeat::Repeat(crate::recurrence::RepeatMode::Never), day);
		assert_eq!(edit.change_count(), 0);
		// What opens and closes within the editor is not a change either.
		edit.label_picker_open = true;
		edit.save_menu_open = true;
		edit.description.push('\n');
		assert_eq!(edit.change_count(), 0);
	}

	#[test]
	fn a_change_made_elsewhere_is_neither_counted_nor_covered_up() {
		let mut store = editing("standup");
		draft(&mut store).color_input = "5".into();
		store.event_mut("standup").unwrap().title = "Renamed on the phone".into();
		preview(&mut store);
		let shown = timed(&store);
		let event = shown.iter().find(|event| event.id == "standup").unwrap();
		assert_eq!(event.title, "Renamed on the phone");
		assert_eq!(event.details.color_id.as_deref(), Some("5"));
		assert_eq!(draft(&mut store).change_count(), 1);
	}

	#[test]
	fn what_cannot_be_read_yet_leaves_the_rest_of_the_preview() {
		let mut store = editing("standup");
		let edit = draft(&mut store);
		edit.title = "Planning".into();
		edit.color_input = "#12".into();
		edit.set_end_text("08:00".into());
		preview(&mut store);
		let shown = timed(&store);
		let event = shown.iter().find(|event| event.id == "standup").unwrap();
		assert_eq!(event.title, "Planning");
		assert_eq!(event.details.color_id, None);
		assert_eq!((event.end - event.start).num_minutes(), 30);
	}

	#[test]
	fn hiding_an_event_takes_it_off_the_calendar() {
		let mut store = editing("standup");
		draft(&mut store).hidden = Some(true);
		preview(&mut store);
		assert!(timed(&store).iter().all(|event| event.id != "standup"));
		draft(&mut store).hidden = None;
		preview(&mut store);
		assert!(timed(&store).iter().any(|event| event.id == "standup"));
	}

	#[test]
	fn the_all_day_control_shows_the_events_it_adds_and_removes() {
		let settings = CalendarSettings::default();
		let whole = |store: &Store| -> Vec<Event> {
			store
				.all_day_events_on(store.day, &settings)
				.filter(|event| event.title == "Standup")
				.cloned()
				.collect()
		};
		let mut store = editing("standup");
		draft(&mut store).set_all_day_mode(Mode::Only);
		preview(&mut store);
		assert_eq!(whole(&store).len(), 1);
		assert!(timed(&store).iter().all(|event| event.id != "standup"));

		draft(&mut store).set_all_day_mode(Mode::Combined);
		preview(&mut store);
		assert!(timed(&store).iter().any(|event| event.id == "standup"));
		let added = whole(&store);
		assert_eq!(added.len(), 1);
		assert!(is_preview(&added[0].id));
		assert_eq!(draft(&mut store).change_count(), 1);

		// Once both halves exist, leaving Combined takes the other one away.
		let mut half = added[0].clone();
		half.id = "whole".into();
		let key = half.details.all_day_pair.clone();
		store.edit_draft = None;
		preview(&mut store);
		store.event_mut("standup").unwrap().details.all_day_pair = key;
		store.events.push(half);
		assert_eq!(whole(&store).len(), 1);
		let event = store.event("standup").unwrap();
		store.edit_draft = Some(EditDraft::from_event(event).paired_in(event, &store.events));
		assert_eq!(draft(&mut store).change_count(), 0);
		draft(&mut store).set_all_day_mode(Mode::Intraday);
		preview(&mut store);
		assert!(whole(&store).is_empty());
		assert!(store.event("whole").is_some());
	}

	#[test]
	fn a_new_repeat_shows_on_the_days_in_view() {
		let mut store = editing("standup");
		let day = store.day;
		let days: Vec<_> = (0..3).map(|offset| day + Duration::days(offset)).collect();
		store.select_range(&days);
		let edit = draft(&mut store);
		edit.recurrence_changed = true;
		edit.rule
			.apply_action(Repeat::Repeat(crate::recurrence::RepeatMode::Daily), day);
		preview(&mut store);
		let settings = CalendarSettings::default();
		for (index, events) in store
			.timed_events_on_days(&days, &settings)
			.into_iter()
			.enumerate()
		{
			let found: Vec<_> = events.iter().filter(|e| e.title == "Standup").collect();
			assert_eq!(found.len(), 1, "day {index}");
			assert_eq!(is_preview(&found[0].id), index > 0);
		}
	}

	#[test]
	fn a_save_keeps_showing_and_starts_the_count_over() {
		let mut store = editing("standup");
		let edit = draft(&mut store);
		edit.title = "Planning".into();
		edit.place = Some(PlacePick {
			id: None,
			location: "Room 4".into(),
		});
		preview(&mut store);
		store.commit_preview();
		let edit = draft(&mut store);
		edit.place = None;
		edit.settle();
		assert_eq!(edit.change_count(), 0);
		preview(&mut store);
		let event = store.event("standup").unwrap();
		assert_eq!(event.title, "Planning");
		assert_eq!(event.details.location, "Room 4");
		assert!(timed(&store).iter().any(|event| event.title == "Planning"));
	}

	#[test]
	fn a_drag_is_not_undone_by_the_open_editor() {
		let mut store = editing("standup");
		draft(&mut store).title = "Planning".into();
		let event = store.event("standup").unwrap();
		let (start, end) = (
			event.start + Duration::hours(5),
			event.end + Duration::hours(5),
		);
		assert!(store.begin_time_change("standup", start, end));
		store.confirm_time_change("standup");
		preview(&mut store);
		let shown = timed(&store);
		let event = shown.iter().find(|event| event.id == "standup").unwrap();
		assert_eq!((event.start, event.end), (start, end));
		let edit = draft(&mut store);
		assert_eq!((edit.start, edit.end), (start, end));
		assert_eq!(edit.start_text, "14:00");
		assert_eq!(edit.change_count(), 1);
	}
}

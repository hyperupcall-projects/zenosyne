//! An item being added or edited, before it is saved.

use super::*;

/// A time change that has been applied to the view but not yet confirmed by
/// Google.
///
/// The event is drawn lighter while the write is in flight, and the times here
/// are what the chip goes back to if Google refuses it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingTime {
	/// The times shown while the write is in flight.
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	/// The times to put back if the write fails.
	pub previous_start: DateTime<Local>,
	pub previous_end: DateTime<Local>,
}

/// What a new event from the add-event popup is.
///
/// An `Event` is an ordinary calendar entry on the chosen calendar. A
/// `TimeBlock` is written to the app's single Zenosyne calendar and is
/// labelled and colored as a block, the same as one created anywhere else.
/// A `Habit` is a recurring event; choosing it hands the popup's fields to
/// the Habits editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DraftKind {
	#[default]
	Event,
	TimeBlock,
	Habit,
	Sleep,
	/// A Google Task planned for the selected range; choosing it hands the
	/// popup's title and times to the add something popup.
	Task,
}

/// A range chosen on the calendar, while the type chooser floats over it.
///
/// It is created by a click or a drag on empty grid space. Choosing a type hands
/// the range on: events and habits are filled in on an [`EditDraft`], the same
/// draft that edits them once they exist.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
	/// What the range is being turned into.
	pub kind: DraftKind,
	pub title: String,
	/// The calendar a new event starts on.
	pub calendar_id: String,
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	/// A write to Google is in flight, so the draft must not be submitted
	/// again or edited underneath it.
	pub saving: bool,
}

impl Draft {
	/// A draft on `calendar_id` spanning `start` to `end`.
	pub fn new(calendar_id: String, start: DateTime<Local>, end: DateTime<Local>) -> Self {
		Self {
			kind: DraftKind::Event,
			title: String::new(),
			calendar_id,
			start,
			end,
			saving: false,
		}
	}
}

/// An existing event being edited before the changes are written to Google.
///
/// It carries the event's id so the update knows which event to patch, and
/// starts from the event's current values so the user only changes what they
/// want to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveScope {
	Current,
	CurrentAndFuture,
	All,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditDraft {
	/// A local visibility change, applied on Save to this event only.
	#[serde(skip)]
	pub hidden: Option<bool>,
	#[serde(default)]
	pub color_input: String,
	#[serde(default)]
	pub deadline_text: String,
	/// Video call, guests and their permissions.
	pub meeting: meeting::Form,
	pub sleep: Option<sleep::Record>,
	pub options: event_options::EventOptions,
	pub save_menu_open: bool,
	pub delete_menu_open: bool,
	pub saving: bool,
	pub recurrence_changed: bool,
	pub loading: bool,
	pub series_id: Option<String>,
	pub editing_title: bool,
	pub labels: Vec<String>,
	pub label_draft: String,
	#[serde(default)]
	pub label_picker_open: bool,
	pub end_date_text: String,
	pub projects: projects::Selection,
	pub all_day: bool,
	pub id: String,
	/// The Google insert ID, retained while a new draft can still be retried.
	#[serde(skip)]
	pub creation_id: Option<String>,
	pub title: String,
	pub description: String,
	/// The calendar the event should be on once saved.
	pub calendar_id: String,
	/// Whether the calendar picker's dropdown is showing.
	pub calendar_dropdown_open: bool,
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	/// The `YYYY-MM-DD` text shown in the date field.
	pub date_text: String,
	/// The `HH:MM` text shown in the start field.
	pub start_text: String,
	/// The `HH:MM` text shown in the end field.
	pub end_text: String,
	/// The inline duration track's scale after its first adjustment.
	#[serde(skip)]
	pub duration_track_limit: Option<i64>,
	/// The shared repeat controls, seeded from the event's own recurrence.
	pub rule: crate::recurrence::Rule,
	/// The first month the repeat preview shows, while it is open.
	#[serde(skip)]
	pub repeat_preview: Option<NaiveDate>,
	/// Notes connected (`true`) or disconnected (`false`) in the editor, by
	/// note ID. Like every other field they wait for Save, whose scope says
	/// how much of a series they apply to. Notes are local, so this is never
	/// sent to Google.
	#[serde(skip)]
	pub notes: Vec<(String, bool)>,
	/// The place picked in the editor, written as the event's location when
	/// it is saved. `None` leaves the location alone.
	#[serde(default)]
	pub place: Option<PlacePick>,
	/// A habit was picked in the editor for a habit event that exists.
	#[serde(default)]
	pub habit_changed: bool,
	/// The habit picked, when `habit_changed`. `None` is no habit.
	#[serde(default)]
	pub habit_id: Option<String>,
	/// The key shared with the other half of an All-day combined pair; see
	/// [`all_day`].
	#[serde(default)]
	pub all_day_pair: Option<String>,
	/// The All-day control is on "All-day combined": `all_day` is false and
	/// the times are the timed half's.
	#[serde(default)]
	pub combined: bool,
	/// Task metadata supplied by the combined-event save plan.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub(super) task_data: Option<crate::task_db::TaskData>,
	/// This draft as the editor opened with it or last saved it. What differs
	/// from it is what the user edited; see [`edits`].
	#[serde(skip)]
	pub(super) saved: Option<Box<EditDraft>>,
}

/// A place picked for an event in its editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacePick {
	/// The saved place, or `None` to clear the location.
	pub id: Option<u64>,
	/// The text written to the event's location.
	pub location: String,
}

impl EditDraft {
	/// Holds a note's connection or disconnection until the draft is saved.
	/// The last choice for a note is the one kept.
	pub fn stage_note(&mut self, id: &str, connect: bool) {
		self.notes.retain(|(note, _)| note != id);
		self.notes.push((id.to_owned(), connect));
	}

	/// Whether a note is waiting to be connected (`Some(true)`) or
	/// disconnected (`Some(false)`) when the draft is saved.
	pub fn staged_note(&self, id: &str) -> Option<bool> {
		self.notes
			.iter()
			.find(|(note, _)| note == id)
			.map(|(_, connect)| *connect)
	}

	/// Whether saving this draft of `original` writes anything to Google.
	/// One that only connects notes must not: on a series, "this and
	/// following" would split it for nothing, and an event on a calendar the
	/// user cannot write to would be refused.
	pub fn changes(&self, original: &Event) -> bool {
		let saved = Self::from_event(original);
		let options = |o: &event_options::EventOptions| {
			(
				o.reminders.clone(),
				o.notification_settings.clone(),
				o.transparency,
				o.visibility,
				o.block_streams.clone(),
			)
		};
		self.title != saved.title
			|| self.description != saved.description
			|| self.color_input != saved.color_input
			|| self.start != saved.start
			|| self.end != saved.end
			|| self.all_day != saved.all_day
			|| self.all_day_pair != saved.all_day_pair
			|| self.task_data.is_some()
			|| self.calendar_id != saved.calendar_id
			|| self.projects.ids != saved.projects.ids
			|| self.labels != saved.labels
			|| options(&self.options) != options(&saved.options)
			|| self.deadline_text != saved.deadline_text
			|| self.recurrence_changed
			|| self.meeting.edited()
			|| self.sleep != saved.sleep
			|| self.place.is_some()
			|| self.habit_changed
	}

	/// Why this draft cannot be written yet, if there is a reason.
	pub fn validate(&self) -> Result<(), String> {
		if self.title.trim().is_empty() {
			return Err("Enter a title".into());
		}
		if self.end <= self.start {
			return Err("The end time has to be after the start".into());
		}
		self.recurrence_lines()?;
		colors::selection(&self.color_input)?;
		Ok(())
	}

	pub fn deadline(&self) -> Result<Option<deadline::Deadline>, String> {
		if self.deadline_text.trim().is_empty() {
			Ok(None)
		} else {
			deadline::parse_input(&self.deadline_text).map(Some)
		}
	}

	/// Build an edit draft from an existing event.
	pub fn from_event(event: &Event) -> Self {
		let mut draft = Self {
			hidden: None,
			creation_id: None,
			color_input: event.details.color_id.clone().unwrap_or_default(),
			deadline_text: deadline::input_text(event),
			meeting: meeting::Form::from_event(&event.details),
			sleep: event.details.sleep.clone(),
			options: event.details.options.clone(),
			save_menu_open: false,
			delete_menu_open: false,
			saving: false,
			recurrence_changed: false,
			loading: false,
			series_id: None,
			editing_title: false,
			labels: event.details.labels.clone(),
			label_draft: String::new(),
			label_picker_open: false,
			end_date_text: last_day(event.start, event.end, event.all_day).to_string(),
			projects: projects::Selection {
				ids: event.details.projects.clone(),
				..Default::default()
			},
			all_day: event.all_day,
			id: event.id.clone(),
			title: event.title.clone(),
			description: event.details.description.clone(),
			calendar_id: event.calendar_id.clone(),
			calendar_dropdown_open: false,
			start: event.start,
			end: event.end,
			duration_track_limit: None,
			date_text: event.start.date_naive().to_string(),
			// An all-day event has no clock times of its own; these are what
			// switching it to a timed event starts from.
			start_text: if event.all_day {
				"09:00".to_owned()
			} else {
				clock_label(event.start)
			},
			end_text: if event.all_day {
				"10:00".to_owned()
			} else {
				clock_label(event.end)
			},
			rule: crate::recurrence::Rule::from_recurrence(
				event.start.date_naive(),
				&crate::recurrence::Recurrence::from_lines(&event.details.recurrence),
			),
			repeat_preview: None,
			notes: Vec::new(),
			place: None,
			habit_changed: false,
			habit_id: None,
			all_day_pair: event.details.all_day_pair.clone(),
			combined: event.all_day_combined(),
			task_data: None,
			saved: None,
		};
		draft.settle();
		draft
	}

	/// Keep the selected habit occurrence's values and date while loading its
	/// master's repeat schedule. A scoped save needs the occurrence as its anchor.
	pub fn from_habit_occurrence(event: &Event, master: &Event) -> Self {
		let mut draft = Self::from_event(event);
		draft.series_id = Some(master.id.clone());
		draft.rule = crate::recurrence::Rule::from_recurrence(
			master.start.date_naive(),
			&crate::recurrence::Recurrence::from_lines(&master.details.recurrence),
		);
		draft.settle();
		draft
	}

	/// `original` as saving this draft with `scope` leaves it.
	pub(super) fn applied_to(
		&self,
		original: &Event,
		scope: SaveScope,
		description: &str,
	) -> Result<Event, String> {
		let color = colors::selection(&self.color_input)?;
		let mut event = original.clone();
		event.title = self.title.clone();
		event.calendar_id = self.calendar_id.clone();
		event.start = self.start;
		event.end = self.end;
		event.all_day = self.all_day;
		event.details.description = description.into();
		event.details.color_id.clone_from(&color);
		event.details.options = self.options.clone();
		event.details.projects = self.projects.ids.clone();
		event.details.labels = self.labels.clone();
		event.details.all_day_pair = self.all_day_pair.clone();
		if let Some(hidden) = self.hidden {
			event.details.hidden = hidden;
		}
		event.details.task_data = self.edited_task_data(original, color)?;
		if self.recurrence_changed {
			event.details.recurrence = self.recurrence_lines()?;
		}
		if let Some(place) = &self.place {
			event.details.location.clone_from(&place.location);
		}
		if self.habit_changed {
			if original.is_occurrence() && scope == SaveScope::Current {
				event.details.habit_override = Some(self.habit_id.clone().unwrap_or_default());
			} else {
				event.details.habit_id.clone_from(&self.habit_id);
				event.details.habit_override = None;
			}
		}
		Ok(event)
	}

	/// Applies the date field's text, keeping the clock times. See
	/// [`start_on_day`] for what happens to the end.
	pub fn set_date_text(&mut self, text: String) {
		if let Ok(day) = crate::calendar::deadline::parse_date(text.trim()) {
			(self.start, self.end) = start_on_day(self.start, self.end, day, self.all_day);
			self.end_date_text = last_day(self.start, self.end, self.all_day).to_string();
		}
		self.date_text = text;
	}

	/// Applies the end date field's text: the last day an all-day event
	/// covers, or the day a timed event ends on.
	pub fn set_end_date_text(&mut self, text: String) {
		if let Ok(day) = crate::calendar::deadline::parse_date(text.trim()) {
			self.end = end_on_day(self.end, day, self.all_day);
		}
		self.end_date_text = text;
	}

	/// Switches between whole days and clock times, keeping the days covered.
	pub fn set_all_day(&mut self, all_day: bool) {
		if self.all_day == all_day {
			return;
		}
		(self.start, self.end) = switch_all_day(
			self.start,
			self.end,
			all_day,
			&self.start_text,
			&self.end_text,
		);
		self.all_day = all_day;
		if !all_day {
			self.start_text = clock_label(self.start);
			self.end_text = clock_label(self.end);
		}
		self.date_text = self.start.date_naive().to_string();
		self.end_date_text = last_day(self.start, self.end, all_day).to_string();
	}

	/// The recurrence lines the editor describes.
	pub fn recurrence_lines(&self) -> Result<Vec<String>, String> {
		if self.all_day {
			self.rule.all_day_lines_at(self.start.date_naive())
		} else {
			self.rule
				.lines_at(self.start.date_naive(), self.start.time())
		}
	}

	/// Applies the start field's text. A value that does not parse as a clock
	/// time is kept as text but leaves the real start alone.
	pub fn set_start_text(&mut self, text: String) {
		if let Some((hour, minute)) = parse_clock(&text) {
			self.start = at_clock(self.start.date_naive(), hour, minute);
		}
		self.start_text = text;
		self.infer_sleep_bedtime_date();
	}

	/// Starts at the clock time in `text`, as [`Self::set_start_text`] does. The
	/// end stays where it is, unless the start has gone past it: then the end
	/// follows, so the event keeps its length.
	pub fn start_at(&mut self, text: String) {
		let length = (self.end - self.start).num_minutes();
		self.set_start_text(text);
		if self.start >= self.end {
			self.set_duration(length);
		}
	}

	/// Applies the end field's text, with the same forgiving parse as the start.
	pub fn set_end_text(&mut self, text: String) {
		if let Some((hour, minute)) = parse_clock(&text) {
			self.end = at_clock(self.end.date_naive(), hour, minute);
		}
		self.end_text = text;
		self.infer_sleep_bedtime_date();
	}

	/// Moves the end to `minutes` after the start, onto another day if the
	/// span reaches past midnight. Only a timed span has a length to set.
	pub fn set_duration(&mut self, minutes: i64) {
		if self.all_day || minutes <= 0 {
			return;
		}
		self.end = self.start + chrono::Duration::minutes(minutes);
		self.end_text = clock_label(self.end);
		self.end_date_text = self.end.date_naive().to_string();
	}

	/// A night ends on its wake-up day; later clock readings belong to the
	/// previous evening. Recompute after either clock changes.
	fn infer_sleep_bedtime_date(&mut self) {
		if self.sleep.is_none() {
			return;
		}
		let (Some(start), Some(end)) = (parse_clock(&self.start_text), parse_clock(&self.end_text))
		else {
			return;
		};
		let wake_day = self.end.date_naive();
		let bedtime_day = if start >= end {
			wake_day.pred_opt().unwrap_or(wake_day)
		} else {
			wake_day
		};
		self.start = at_clock(bedtime_day, start.0, start.1);
		self.date_text = bedtime_day.to_string();
	}
}

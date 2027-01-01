//! What is on a calendar: the calendars, their events and the details of each.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Connection {
	#[default]
	SignedOut,
	SignedIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncState {
	#[default]
	Idle,
	Connecting,
	Syncing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calendar {
	pub id: String,
	pub name: String,
	#[serde(with = "crate::hex::serde_color")]
	pub color: Color,
	pub primary: bool,
	pub selected_by_google: bool,
	/// Google's description of the calendar.
	#[serde(default)]
	pub description: String,
	/// Whether the user owns the calendar, so may rename it and change its
	/// description. A calendar shared with them, or subscribed to, is not.
	#[serde(default)]
	pub owned: bool,
}

impl Calendar {
	/// Whether this is a Google Tasks list rather than a calendar. Task lists
	/// are synthetic calendars carrying a `tasks:` id.
	pub fn is_task_list(&self) -> bool {
		self.id.starts_with(ids::TASK_LIST)
	}

	pub fn is_app_calendar(&self, settings: &CalendarSettings) -> bool {
		!self.is_task_list()
			&& (settings.app_calendar.as_deref() == Some(self.id.as_str())
				|| CalendarSettings::is_app_calendar_name(&self.name))
	}

	/// Lists reserved for the app's task workflow are not calendar sources.
	pub fn is_managed_task_list(&self, settings: &CalendarSettings) -> bool {
		self.is_task_list()
			&& ([
				scheduled::DEFAULT_LIST,
				CalendarSettings::DEFAULT_TRIAGED_LIST,
				CalendarSettings::DEFAULT_BACKLOG_LIST,
			]
			.iter()
			.any(|name| self.name.trim().eq_ignore_ascii_case(name))
				|| [
					&settings.inbox_list,
					&settings.triaged_list,
					&settings.backlog_list,
				]
				.into_iter()
				.flatten()
				.any(|id| ids::bare_list(id) == ids::bare_list(&self.id)))
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
	pub id: String,
	pub calendar_id: String,
	pub title: String,
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	pub all_day: bool,
	#[serde(with = "crate::hex::serde_color")]
	pub color: Color,
	/// A finished Google Task, including its retained calendar representation.
	pub completed: bool,
	pub details: Details,
}

impl Event {
	/// The order events are kept and laid out in: by start, the longer first.
	/// Those at the very same time go by title and then ID rather than by where
	/// they were read from, which changes once Google confirms one and would
	/// have them trade places.
	pub fn grid_order(&self, other: &Self) -> std::cmp::Ordering {
		let same_time = || self.title.cmp(&other.title).then(self.id.cmp(&other.id));
		self.start
			.cmp(&other.start)
			.then(other.end.cmp(&self.end))
			.then_with(same_time)
	}

	/// A timed, unfinished event in the default event color, with no details.
	/// Set the other fields with struct update syntax:
	/// `Event { all_day: true, ..Event::new(..) }`.
	pub fn new(
		id: impl Into<String>,
		calendar_id: impl Into<String>,
		title: impl Into<String>,
		start: DateTime<Local>,
		end: DateTime<Local>,
	) -> Self {
		Self {
			id: id.into(),
			calendar_id: calendar_id.into(),
			title: title.into(),
			start,
			end,
			all_day: false,
			color: colors::DEFAULT_EVENT,
			completed: false,
			details: Details::default(),
		}
	}

	/// The color this item is drawn in, resolved from what the item is rather
	/// than from a color previously written into the event.
	///
	/// Sleep is always drawn in the sleep color. Otherwise an explicit Google
	/// event color wins, whether the event is a habit, a scheduled task, a
	/// time block or a plain event. The app's own kinds then use the color
	/// configured for their kind, a task
	/// list uses its list's color, and any other event, including an all-day
	/// event on the app's calendar, uses its calendar's configured or Google
	/// color from `calendars`. The event's raw `color` is only a fallback for a
	/// calendar that is not in `calendars`; it is never used for app-owned
	/// items.
	pub fn display_color(&self, settings: &CalendarSettings, calendars: &[Calendar]) -> Color {
		if self.details.sleep.is_some() {
			return settings.sleep_color();
		}
		if let Some(color) = self
			.details
			.task_data
			.as_ref()
			.and_then(|d| d.metadata.color.as_deref())
			.and_then(colors::resolve)
		{
			return color;
		}
		// A color picked for this one event beats the color of its kind or
		// calendar. Undated task choices are retained in their metadata.
		if let Some(color) = self.details.color_id.as_deref().and_then(colors::resolve) {
			return color;
		}
		if self.is_habit() {
			return settings.habit_color();
		}
		if self.is_calendar_task() {
			return settings.task_event_color();
		}
		if self.is_task() {
			return task_color(settings, &self.calendar_id);
		}
		if settings.app_calendar.as_deref() == Some(self.calendar_id.as_str()) && !self.all_day {
			return settings.time_block_color();
		}
		settings
			.calendar_colors
			.get(&self.calendar_id)
			.map(|color| color.0)
			.or_else(|| {
				calendars
					.iter()
					.find(|calendar| calendar.id == self.calendar_id)
					.map(|calendar| calendar.color)
			})
			.unwrap_or(self.color)
	}

	/// Source used for calendar visibility and overlap ordering.
	pub fn source_id(&self) -> &str {
		if self.details.sleep.is_some() {
			sleep::SOURCE_ID
		} else {
			&self.calendar_id
		}
	}

	/// A task, either undated work in Google Tasks or a dated Calendar event.
	pub fn is_task(&self) -> bool {
		self.details.task_data.is_some()
			|| self.id.starts_with(ids::TASK)
			|| self.calendar_id.starts_with(ids::TASK_LIST)
	}

	/// A timed task on "All-day combined", which also shows among its day's
	/// all-day items.
	pub fn all_day_combined(&self) -> bool {
		!self.all_day
			&& self
				.details
				.task_data
				.as_ref()
				.is_some_and(|data| data.metadata.all_day_combined)
	}

	/// Whether this shows among a day's all-day items: it covers whole days,
	/// or it is a task on "All-day combined".
	pub fn in_all_day_row(&self) -> bool {
		self.all_day || self.all_day_combined()
	}

	/// The library habit represented by an event or a planned task.
	pub fn linked_habit_id(&self) -> Option<&str> {
		if self.is_task() {
			self.details
				.task_data
				.as_ref()?
				.metadata
				.habit_id
				.as_deref()
		} else if let Some(own) = self.occurrence_habit() {
			own
		} else {
			self.details.habit_id.as_deref()
		}
	}

	/// One occurrence of a series, rather than a single event or the series
	/// itself.
	pub fn is_occurrence(&self) -> bool {
		self.details
			.recurring_event_id
			.as_ref()
			.is_some_and(|series| *series != self.id)
	}

	/// The habit chosen for this one occurrence of a series rather than the
	/// whole series: `Some(None)` when it was chosen to count towards none.
	pub fn occurrence_habit(&self) -> Option<Option<&str>> {
		if !self.is_occurrence() {
			return None;
		}
		let own = self.details.habit_override.as_deref()?;
		Some((!own.is_empty()).then_some(own))
	}

	/// Habit identity is independent of the task used to schedule it.
	pub fn is_habit(&self) -> bool {
		self.details.habit || self.linked_habit_id().is_some()
	}

	pub fn is_calendar_task(&self) -> bool {
		self.is_task()
			&& !self.id.starts_with(ids::TASK)
			&& !self.calendar_id.starts_with(ids::TASK_LIST)
	}

	/// Whether changing this item needs a recurrence scope.
	pub fn is_recurring(&self) -> bool {
		self.details.recurring_event_id.is_some() || !self.details.recurrence.is_empty()
	}

	/// The Google Task this is, when it is one.
	pub fn task_ref(&self) -> Option<ids::TaskRef<'_>> {
		ids::TaskRef::of(self)
	}

	/// What this item is to the app.
	///
	/// Google stores everything as events or tasks; the app tells its own
	/// kinds apart by their metadata. Sleep, habits and dated tasks all live
	/// on the app's calendar. `calendars` lets the app's calendar
	/// be recognized by name before its ID has been recorded in `settings`.
	pub fn kind(&self, settings: &CalendarSettings, calendars: &[Calendar]) -> EventKind {
		if self.details.sleep.is_some() {
			EventKind::Sleep
		} else if self.is_habit() {
			EventKind::Habit
		} else if self.is_calendar_task() {
			EventKind::ScheduledTask
		} else if self.is_task() {
			EventKind::Task
		} else if settings.app_calendar.as_deref() == Some(self.calendar_id.as_str())
			|| calendars.iter().any(|calendar| {
				calendar.id == self.calendar_id
					&& CalendarSettings::is_app_calendar_name(&calendar.name)
			}) {
			if self.all_day {
				EventKind::AppEvent
			} else {
				EventKind::TimeBlock
			}
		} else {
			EventKind::External
		}
	}
}

/// What an item on the calendar is to the app. See [`Event::kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
	/// A night, written by the sleep planner.
	Sleep,
	/// An occurrence of a habit's event.
	Habit,
	/// A task's time on the calendar: an event linked to a Google Task.
	ScheduledTask,
	/// A Google Task.
	Task,
	/// A timed event on the app's calendar, holding tasks.
	TimeBlock,
	/// An all-day event on the app's calendar.
	AppEvent,
	/// Anything on another calendar.
	External,
}

impl EventKind {
	/// The name the interface shows on the kind's chip.
	pub fn label(self) -> Option<&'static str> {
		Some(match self {
			Self::Sleep => "Sleep",
			Self::Habit => "Habit",
			Self::ScheduledTask | Self::Task => "Task",
			Self::TimeBlock => "Time Block",
			Self::AppEvent | Self::External => "Event",
		})
	}

	/// The kind's chip: its name, in the color configured for it. Plain
	/// events keep their calendar's color.
	pub fn chip(
		self,
		event: &Event,
		settings: &CalendarSettings,
		calendars: &[Calendar],
	) -> (String, Color) {
		let color = match self {
			Self::Sleep => settings.sleep_color(),
			Self::Habit => settings.habit_color(),
			Self::ScheduledTask => settings.task_event_color(),
			Self::Task => settings
				.task_color(&event.calendar_id)
				.unwrap_or(colors::TASK),
			Self::TimeBlock => settings.time_block_color(),
			Self::AppEvent | Self::External => event.display_color(settings, calendars),
		};
		(self.label().unwrap_or_default().to_owned(), color)
	}
}

/// Normalize the human notes written to a Calendar event.
pub fn event_description(notes: &str) -> String {
	notes.trim_end().to_owned()
}

/// The parts of a Google event that are worth reading, beyond the chip.
///
/// Source records and local operations use the same serialized event format.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
	/// Whether this event is hidden from Zenosyne's calendar views.
	#[serde(skip_serializing_if = "std::ops::Not::not")]
	pub hidden: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub sleep: Option<sleep::Record>,
	pub options: event_options::EventOptions,
	/// Last modification instant reported by Google Tasks.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub task_updated_at: Option<DateTime<Utc>>,
	/// Project IDs assigned to this calendar event (tasks use their task metadata).
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub projects: Vec<u64>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub labels: Vec<String>,
	pub task_data: Option<crate::task_db::TaskData>,
	pub location: String,
	pub description: String,
	pub status: String,
	pub link: String,
	pub meeting: String,
	pub organizer: String,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub organizer_email: String,
	pub attendees: Vec<String>,
	/// The guests as data: their replies, permissions and the user's part.
	pub attendance: meeting::Attendance,
	/// This is a habit event on the app's Zenosyne calendar.
	pub habit: bool,
	/// The habit this event counts towards, from its `ttHabit` property.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub habit_id: Option<String>,
	/// The habit this one occurrence counts towards instead of its series',
	/// from its `ttHabitOccurrence` property. `Some("")` is no habit.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub habit_override: Option<String>,
	/// Completion instant for this occurrence; older records may not have one.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub habit_completed_at: Option<DateTime<Local>>,
	/// The recurring event master, for an expanded habit or other recurrence.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub recurring_event_id: Option<String>,
	/// When an occurrence of a series was first scheduled, before any edit to
	/// that one occurrence moved it: Google's `originalStartTime`. It keeps
	/// the occurrence's place in its series, so a moved occurrence keeps the
	/// tasks it holds.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub original_start: Option<DateTime<Local>>,
	/// The raw RFC 5545 recurrence lines from Google (`RRULE:`, `RDATE:`,
	/// `EXDATE:`). Empty for a one-off event.
	pub recurrence: Vec<String>,
	/// The earlier series this one continues, as `calendar/series`, oldest
	/// first: editing "this and following" ends a series and starts a new
	/// one, and tasks repeating with the old series carry on with this one.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub split_from: Vec<String>,
	/// A Google palette ID or custom #RRGGBB label color; None inherits the calendar.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub color_id: Option<String>,
	/// A change to this item is on its way to Google. The interface shows it
	/// greyed out and does not let it be changed again until Google answers.
	/// Set on new local tasks and projected by [`operations::Overlay::apply`].
	/// Never stored on the event itself.
	#[serde(skip)]
	pub sending: bool,
	/// A new task that is only on this device: a try to send it to Google
	/// failed, and a later sync sends it again. It looks like one being sent,
	/// but can be changed. Projected like `sending`, and never stored. Not set
	/// where nothing has ever been synced with Google: saved here is saved.
	#[serde(skip)]
	pub unsynced: bool,
	/// The key an All-day combined pair's two events share, from their
	/// [`all_day::PROPERTY`].
	#[serde(skip_serializing_if = "Option::is_none")]
	pub all_day_pair: Option<String>,
}

impl Details {
	/// Whether the item as shown is not on Google yet, so it is drawn in
	/// italics with a grey outline. Only one `sending` is locked, too.
	pub fn unconfirmed(&self) -> bool {
		self.sending || self.unsynced
	}

	/// The same in words, for whoever cannot see the italics.
	pub fn unconfirmed_note(&self) -> Option<&'static str> {
		match (self.sending, self.unsynced) {
			(true, _) => Some("Being sent to Google"),
			(false, true) => Some("Not on Google yet"),
			(false, false) => None,
		}
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
	/// Database revision used to reject a result older than the displayed data.
	pub revision: i64,
	pub calendars: Vec<Calendar>,
	pub events: Vec<Event>,
	pub day: NaiveDate,
	pub fetched_at: DateTime<Local>,
	/// Set when calendars loaded but Tasks did not, so the day view still appears.
	pub notice: Option<String>,
}

/// Every distinct label already used on any loaded event or task, excluding
/// `current` and filtered by `query`, sorted alphabetically.
pub fn available_labels(events: &[Event], current: &[String], query: &str) -> Vec<String> {
	let needle = query.trim().trim_start_matches('#').to_lowercase();
	let mut seen: Vec<String> = Vec::new();
	let mut consider = |label: &str| {
		let label = label.trim();
		if label.is_empty() {
			return;
		}
		let known = |existing: &String| existing.eq_ignore_ascii_case(label);
		if !current.iter().any(known)
			&& !seen.iter().any(known)
			&& (needle.is_empty() || label.to_lowercase().contains(&needle))
		{
			seen.push(label.to_owned());
		}
	};
	for event in events {
		if event.is_task() {
			for label in crate::timeblocking::metadata(event).labels {
				consider(&label);
			}
		} else {
			for label in &event.details.labels {
				consider(label);
			}
		}
	}
	seen.sort_by_key(|label| label.to_lowercase());
	seen
}

/// Known people (name, email) seen as guests or organizers across `events`.
pub fn event_people(events: &[Event]) -> Vec<(&str, &str)> {
	let mut people = Vec::new();
	for event in events {
		if !event.details.organizer_email.is_empty() {
			people.push((
				event.details.organizer.as_str(),
				event.details.organizer_email.as_str(),
			));
		}
		for guest in &event.details.attendance.guests {
			if !guest.email.is_empty() {
				people.push((guest.name.as_str(), guest.email.as_str()));
			}
		}
	}
	people
}

pub fn event_time_label(event: &Event) -> String {
	if deadline::is_marker(event) && !event.all_day {
		return clock_label(event.start);
	}
	if event.all_day {
		"All-day".to_owned()
	} else {
		format!("{} – {}", clock_label(event.start), clock_label(event.end))
	}
}

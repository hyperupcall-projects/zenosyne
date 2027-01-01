//! The events an app holds in memory, and the changes to them still being saved.

use super::*;

/// Default height of one hour, close to Google Calendar's day view.
pub const DEFAULT_HOUR_HEIGHT: f32 = 48.0;

/// Shortest hour row. Below this the titles stop being readable.
pub const MIN_HOUR_HEIGHT: f32 = 24.0;

/// Tallest hour row, so a zoomed-in day stays a grid rather than a poster.
pub const MAX_HOUR_HEIGHT: f32 = 180.0;

/// How far one press of a zoom key or menu button goes. Bigger than a wheel
/// notch, which comes in runs.
pub const ZOOM_STEP: f32 = 1.25;

/// Everything the calendar view and its settings pane need.
pub struct Store {
	pub connection: Connection,
	pub sync: SyncState,
	pub search: search::Search,
	pub calendars: Vec<Calendar>,
	pub events: Vec<Event>,
	/// A single event set for the selected range, with explicit coverage.
	pub(super) visible_days: Vec<NaiveDate>,
	covered_days: std::collections::HashSet<NaiveDate>,
	database: Option<PathBuf>,
	pub revision: i64,
	/// The hour the calendar day ends, used to decide which day an event
	/// belongs to when selecting events from a loaded range.
	day_end_hour: u32,
	pub day: NaiveDate,
	pub last_sync: Option<DateTime<Local>>,
	pub error: Option<String>,
	/// Pixel height of one hour on the day grid. Shift+scroll changes it.
	pub hour_height: f32,
	/// The event whose details are open, by id.
	pub open_event: Option<String>,
	/// The open event whose editor is showing, by id. Any other open event
	/// shows its read-only summary, so opening another item goes back to
	/// reading.
	pub editing: Option<String>,
	/// An off-day habit master or unsaved habit shown only in the details pane.
	pub detail_event: Option<Event>,
	/// The details card sits at the bottom when the click was in the top half.
	pub details_below: bool,
	/// The task list whose color picker is open, by calendar id.
	pub color_editor: Option<String>,
	/// Whether the month picker is showing over the day view.
	pub month_open: bool,
	/// The first day of the month the picker is showing.
	pub month: NaiveDate,
	/// Whether the day in view should follow the real today. Cleared once the
	/// user navigates to another day, so a boundary rollover does not yank them
	/// back to today.
	pub follow_today: bool,
	/// Time changes still being written to Google, by event id. The event is
	/// drawn lighter until the write is confirmed, and it goes back to the
	/// times here if the write fails. Read through [`Store::pending_time`].
	pub(super) pending: HashMap<String, PendingTime>,
	/// Answers to invitations still being written to Google. The events keep
	/// their old answer, drawn locked, until Google confirms the new one.
	/// Read through [`Store::reply_pending`].
	replies: Vec<meeting::PendingReply>,
	/// The new event being filled in, if the add-event popup is open.
	pub draft: Option<Draft>,
	/// The existing event being edited, if the edit-event popup is open.
	pub edit_draft: Option<EditDraft>,
	/// What the views draw differently for `edit_draft`'s unsaved changes.
	/// Kept by [`Store::refresh_preview`], and read through [`Store::shown`].
	pub(super) preview: edits::Preview,
	/// The event a delete is being confirmed for, by id. While set, the details
	/// card is replaced by an "are you sure" prompt so a stray click cannot
	/// wipe an event.
	pub pending_delete: Option<String>,
	pub pending_delete_scope: SaveScope,
	/// Whether confirming that delete emails the event's guests.
	pub pending_delete_notify: bool,
	/// Whether that delete takes the tasks and habits planned in the time
	/// block's deleted occurrences with it.
	pub pending_delete_with_tasks: bool,
	/// A dragged item awaiting recurrence scope or guest notification choices.
	pub pending_move: Option<PendingMove>,
}

/// A time change waiting for recurrence scope or guest notification choices.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingMove {
	pub original: Event,
	pub scope: Option<SaveScope>,
	pub id: String,
	pub start: DateTime<Local>,
	pub end: DateTime<Local>,
	/// The other half of the event's All-day combined pair, when the move
	/// takes the event to another day.
	pub partner: Option<Event>,
	/// Whether `partner` moves too; `None` until the user has said.
	pub with_partner: Option<bool>,
}

impl PendingMove {
	/// Still to ask whether the pair's other half moves too.
	pub fn asks_pair(&self) -> bool {
		self.partner.is_some() && self.with_partner.is_none()
	}

	/// The other half and where it goes, when it moves too.
	pub fn moved_partner(&self) -> Option<(Event, DateTime<Local>, DateTime<Local>)> {
		if self.with_partner != Some(true) {
			return None;
		}
		let partner = self.partner.as_ref()?;
		let (start, end) = all_day::follow(partner, self.original.start, self.start)?;
		Some((partner.clone(), start, end))
	}

	/// Whether an event this move changes has guests the user can tell.
	pub fn tells_guests(&self) -> bool {
		let tells = |event: &Event| {
			let attendance = &event.details.attendance;
			attendance.can_manage() && !attendance.guests.is_empty()
		};
		tells(&self.original)
			|| self
				.moved_partner()
				.is_some_and(|(partner, ..)| tells(&partner))
	}
}

impl Store {
	pub fn new(day_end_hour: u32) -> Self {
		let connection = if oauth::load_tokens().is_some() {
			Connection::SignedIn
		} else {
			Connection::SignedOut
		};
		let day = day_at(crate::clock::now(), day_end_hour);

		Self {
			connection,
			sync: SyncState::Idle,
			search: search::Search::default(),
			calendars: Vec::new(),
			events: Vec::new(),
			visible_days: Vec::new(),
			covered_days: Default::default(),
			database: None,
			revision: 0,
			day_end_hour,
			day,
			last_sync: None,
			error: None,
			hour_height: DEFAULT_HOUR_HEIGHT,
			open_event: None,
			editing: None,
			detail_event: None,
			details_below: false,
			color_editor: None,
			month_open: false,
			month: first_of_month(day),
			follow_today: true,
			pending: HashMap::new(),
			replies: Vec::new(),
			draft: None,
			edit_draft: None,
			preview: Default::default(),
			pending_delete: None,
			pending_delete_scope: SaveScope::Current,
			pending_delete_notify: true,
			pending_delete_with_tasks: false,
			pending_move: None,
		}
	}

	/// A store with events already in hand, for tests and screenshots.
	///
	/// The day boundary defaults to midnight (0), the configuration default.
	pub fn with_snapshot(snapshot: Snapshot) -> Self {
		Self {
			connection: Connection::SignedIn,
			sync: SyncState::Idle,
			search: search::Search::default(),
			calendars: snapshot.calendars,
			events: snapshot.events,
			visible_days: vec![snapshot.day],
			covered_days: [snapshot.day].into(),
			database: None,
			revision: snapshot.revision,
			day_end_hour: 0,
			day: snapshot.day,
			last_sync: Some(snapshot.fetched_at),
			error: None,
			hour_height: DEFAULT_HOUR_HEIGHT,
			open_event: None,
			editing: None,
			detail_event: None,
			details_below: false,
			color_editor: None,
			month_open: false,
			month: first_of_month(snapshot.day),
			// A snapshot is pinned to the day it was fetched for, so it does
			// not follow the clock until the user asks it to.
			follow_today: false,
			pending: HashMap::new(),
			replies: Vec::new(),
			draft: None,
			edit_draft: None,
			preview: Default::default(),
			pending_delete: None,
			pending_delete_scope: SaveScope::Current,
			pending_delete_notify: true,
			pending_delete_with_tasks: false,
			pending_move: None,
		}
	}

	/// Attach the local repository and restore the selected day.
	pub fn restore(&mut self, database: Option<PathBuf>) {
		self.database = database;
		self.select_range(&[self.day]);
	}

	/// The database the calendar is read from, once it has one.
	pub fn database(&self) -> Option<&std::path::Path> {
		self.database.as_deref()
	}

	pub fn day_end_hour(&self) -> u32 {
		self.day_end_hour
	}

	pub fn set_day(&mut self, day: NaiveDate, today: NaiveDate) {
		if day != self.day {
			self.open_event = None;
			self.day = day;
			if !self.visible_days.contains(&day) {
				self.select_range(&[day]);
			}
		}
		self.follow_today = day == today;
	}

	/// The boundary changes range selection, without invalidating source data.
	pub fn set_day_end_hour(&mut self, hour: u32) {
		self.day_end_hour = hour;
	}

	/// Select one range from the repository. The UI keeps no historical copies.
	pub fn select_range(&mut self, days: &[NaiveDate]) {
		let mut days = days.to_vec();
		if !days.contains(&self.day) {
			days.push(self.day);
		}
		if let Some(path) = &self.database {
			match repository::read(path, &days, self.day_end_hour) {
				Ok(read) => self.install(read, &days),
				Err(error) => self.error = Some(error),
			}
		} else {
			let bounds = range_bounds(&days, self.day_end_hour);
			self.events.retain(|event| on_any_day(event, &bounds));
			self.visible_days = days;
		}
	}

	pub fn install(&mut self, read: repository::Read, days: &[NaiveDate]) {
		if read.revision < self.revision {
			return;
		}
		self.revision = read.revision;
		self.covered_days = read.covered.into_iter().collect();
		self.visible_days = days.to_vec();
		let day = self.day;
		let sync = self.sync;
		let connection = self.connection;
		self.apply_snapshot(read.snapshot);
		self.sync = sync;
		self.connection = connection;
		self.day = day;
	}

	pub fn is_covered(&self, day: NaiveDate) -> bool {
		self.covered_days.contains(&day)
	}

	/// Grows or shrinks the hour rows. `factor` above 1 spreads the day out.
	pub fn zoom(&mut self, factor: f32) {
		if !factor.is_finite() || factor <= 0.0 {
			return;
		}

		let height = (self.hour_height * factor).clamp(MIN_HOUR_HEIGHT, MAX_HOUR_HEIGHT);

		// Rounding must not leave stepping in and back out a hair off the
		// default, with Reset zoom still lit for no visible difference.
		self.hour_height = if (height - DEFAULT_HOUR_HEIGHT).abs() < 0.5 {
			DEFAULT_HOUR_HEIGHT
		} else {
			height
		};
	}

	pub fn reset_zoom(&mut self) {
		self.hour_height = DEFAULT_HOUR_HEIGHT;
	}

	/// The zoom as a multiple of the default, for the views without hour rows.
	pub fn zoom_ratio(&self) -> f32 {
		self.hour_height / DEFAULT_HOUR_HEIGHT
	}

	pub fn is_signed_in(&self) -> bool {
		self.connection == Connection::SignedIn
	}

	pub fn is_busy(&self) -> bool {
		matches!(self.sync, SyncState::Connecting | SyncState::Syncing)
	}

	/// Calendars and individual task lists, excluding the app's managed lists.
	pub fn display_sources(&self, settings: &CalendarSettings) -> Vec<Calendar> {
		display_sources(&self.calendars, settings)
	}

	pub fn calendar_enabled(&self, id: &str, settings: &CalendarSettings) -> bool {
		calendar_enabled(id, settings)
	}

	/// Source and per-kind visibility apply to every calendar view, including
	/// cached days and task-backed copies of scheduled calendar events.
	pub fn event_enabled(&self, event: &Event, settings: &CalendarSettings) -> bool {
		event_enabled(&self.calendars, event, settings)
	}

	/// Resolve display names again after a library edit or a calendar refresh.
	pub fn apply_habit_names(&mut self, library: &crate::habits::Library) {
		for event in self.events.iter_mut().chain(self.detail_event.iter_mut()) {
			library.name_event(event);
		}
		if let Some(draft) = &mut self.edit_draft
			&& let Some(event) = self
				.events
				.iter()
				.chain(self.detail_event.iter())
				.find(|event| event.id == draft.id)
			&& let Some(habit) = event.linked_habit_id().and_then(|id| library.habit(id))
		{
			draft.load_title(&habit.name);
			draft.editing_title = false;
		}
	}

	/// Gives every Google Tasks list its saved color. Google hands all task
	/// lists back with the same blue, so this keeps a customized list its own
	/// color across syncs. Event colors are resolved when they are drawn by
	/// [`Event::display_color`], so no color is written into the events or the
	/// cached snapshots here.
	pub fn apply_task_colors(&mut self, settings: &CalendarSettings) {
		for calendar in &mut self.calendars {
			if calendar.is_task_list() {
				calendar.color = task_color(settings, &calendar.id);
			}
		}
	}

	pub fn local_database(&self) -> Option<&std::path::Path> {
		self.database.as_deref()
	}

	pub fn apply_snapshot(&mut self, snapshot: Snapshot) {
		if snapshot.revision < self.revision {
			return;
		}
		self.revision = snapshot.revision;
		self.calendars = snapshot.calendars;
		self.events = snapshot.events;
		self.day = snapshot.day;
		self.last_sync =
			(snapshot.fetched_at > chrono::DateTime::UNIX_EPOCH).then_some(snapshot.fetched_at);
		if self.last_sync.is_some() {
			self.connection = Connection::SignedIn;
		}
		self.sync = SyncState::Idle;
		self.error = snapshot.notice;
		for (id, pending) in &self.pending {
			if let Some(event) = self.events.iter_mut().find(|event| &event.id == id) {
				event.start = pending.start;
				event.end = pending.end;
			}
		}
		if self
			.open_event
			.as_ref()
			.is_some_and(|id| self.event(id).is_none())
		{
			self.open_event = None;
		}
	}

	/// Results for an obsolete range are already persisted by the worker.
	pub fn accept_snapshot(&mut self, snapshot: Snapshot, days: &[NaiveDate]) {
		self.sync = SyncState::Idle;
		if self.database.is_some() {
			self.connection = Connection::SignedIn;
			// A worker may have fetched only the panel day, or completed after
			// navigation. Re-read the selected range; never merge view snapshots.
			let wanted = self.loaded_days();
			self.select_range(&wanted);
			self.error = snapshot.notice;
			return;
		}
		if snapshot.revision < self.revision {
			return;
		}
		if !days.contains(&self.day) && !self.visible_days.iter().any(|day| days.contains(day)) {
			return;
		}
		self.covered_days.extend(days);
		self.visible_days = days.to_vec();
		let day = self.day;
		self.apply_snapshot(snapshot);
		self.day = day;
	}

	/// A copy of the current loaded range for view adapters and previews.
	pub fn snapshot(&self) -> Option<Snapshot> {
		Some(Snapshot {
			revision: self.revision,
			calendars: self.calendars.clone(),
			events: self.events.clone(),
			day: self.day,
			fetched_at: self.last_sync?,
			notice: self.error.clone(),
		})
	}

	/// View navigation does not call this; startup and the periodic timer do.
	pub fn sync_due(&self, interval: std::time::Duration, now: DateTime<Local>) -> bool {
		self.last_sync.is_none_or(|last| {
			now.signed_duration_since(last)
				.to_std()
				.is_ok_and(|elapsed| elapsed >= interval)
		})
	}

	pub fn deadline_markers_on(&self, day: NaiveDate, settings: &CalendarSettings) -> Vec<Event> {
		let hour = settings.day_start_hour();
		self.deadline_markers(settings)
			.into_iter()
			.filter(|marker| deadline::on_day(marker, day, hour))
			.collect()
	}

	/// The deadline markers of every loaded task, whatever day they fall on.
	/// The search does not depend on the day, so a view showing many days
	/// works these out once and picks each day's with [`deadline::on_day`].
	pub fn deadline_markers(&self, settings: &CalendarSettings) -> Vec<Event> {
		let events: Vec<&Event> = self.shown().collect();
		events
			.iter()
			.copied()
			.enumerate()
			// Only a task with a deadline has a marker. They are few, so the
			// checks below run for a handful of events rather than all.
			.filter(|(_, event)| event.is_task() && deadline::get(event).is_some())
			// The first event with an id stands for it.
			.filter(|&(index, event)| !events[..index].iter().any(|earlier| earlier.id == event.id))
			.filter(|(_, event)| {
				self.event_enabled(event, settings)
					&& self.search.shows(event, &self.events, settings)
			})
			.filter_map(|(_, event)| deadline::marker(event))
			.collect()
	}

	pub fn events_on(&self, day: NaiveDate) -> Vec<&Event> {
		let bounds = day_bounds(day, self.day_end_hour);
		self.events
			.iter()
			.filter(|event| event_on_day_within(event, day, || bounds))
			.collect()
	}

	/// What happens on `day`, leaving out the tasks of other days that
	/// [`Self::events_on`] lists too. `None` while the range on show does not
	/// include it, so its events are not here to be counted.
	pub fn happening_on(&self, day: NaiveDate) -> Option<Vec<&Event>> {
		if !self.visible_days.is_empty() && !self.visible_days.contains(&day) {
			return None;
		}
		let bounds = day_bounds(day, self.day_end_hour);
		Some(
			self.events
				.iter()
				.filter(|event| event_overlaps_day(event, day, || bounds))
				.collect(),
		)
	}

	pub fn events_for_day(&self, day: NaiveDate) -> Option<Vec<Event>> {
		if self.visible_days.contains(&day) {
			return Some(self.events_on(day).into_iter().cloned().collect());
		}
		let read = repository::read(self.database.as_ref()?, &[day], self.day_end_hour).ok()?;
		Some(read.snapshot.events)
	}

	pub fn replace_event(&mut self, updated: &Event) {
		for event in self.events.iter_mut().chain(self.detail_event.iter_mut()) {
			if event.id == updated.id && event.calendar_id == updated.calendar_id {
				*event = updated.clone();
			}
		}
	}

	pub fn apply_event_hidden(&mut self, calendar: &str, id: &str, hidden: bool) {
		for event in self.events.iter_mut().chain(self.detail_event.iter_mut()) {
			if event.id == id && event.calendar_id == calendar {
				event.details.hidden = hidden;
			}
		}
	}

	pub fn replace_task(&mut self, previous_id: &str, task: &Event) {
		let key = crate::timeblocking::task_key(task);
		self.events.retain(|event| {
			event.id != previous_id
				&& (!event.is_task() || crate::timeblocking::task_key(event) != key)
		});
		self.add_event(task.clone());
	}

	pub fn forget_event(&mut self, id: &str) {
		self.events.retain(|event| event.id != id);
	}

	pub fn all_day_events_on<'a>(
		&'a self,
		day: NaiveDate,
		settings: &'a CalendarSettings,
	) -> impl Iterator<Item = &'a Event> {
		let blocks = self.blocks_on(day, settings);
		// The cheap tests go first: most events are timed, and most tasks
		// belong to another day. A range view asks this for every day.
		self.shown().filter(move |event| {
			event.in_all_day_row()
				&& event_on_day(event, day, settings.day_start_hour())
				&& (!event.is_task()
					|| (event.start.date_naive() != crate::timeblocking::UNDATED
						&& event.start.date_naive() == day)
					|| (!settings.hide_overdue_tasks && crate::timeblocking::overdue(event)))
				&& self.event_enabled(event, settings)
				&& !omit_managed_tasks_event(event, &blocks, settings)
		})
	}

	pub fn visible_events<'a>(
		&'a self,
		settings: &'a CalendarSettings,
	) -> impl Iterator<Item = &'a Event> {
		let bounds = day_bounds(self.day, settings.day_start_hour());
		self.shown()
			.filter(move |event| event_on_day_within(event, self.day, || bounds))
			.filter(|event| self.event_enabled(event, settings))
	}

	/// The event with this id, if it is still loaded.
	pub fn event(&self, id: &str) -> Option<&Event> {
		self.detail_event
			.as_ref()
			.filter(|event| event.id == id)
			.or_else(|| self.events.iter().find(|event| event.id == id))
	}

	/// A mutable handle to the event with this id.
	pub fn event_mut(&mut self, id: &str) -> Option<&mut Event> {
		if self
			.detail_event
			.as_ref()
			.is_some_and(|event| event.id == id)
		{
			return self.detail_event.as_mut();
		}
		self.events.iter_mut().find(|event| event.id == id)
	}

	/// Preview the location in the displayed event and its open detail form.
	pub fn set_location(&mut self, id: &str, location: &str) {
		let set = |events: &mut Vec<Event>| {
			for event in events.iter_mut().filter(|event| event.id == id) {
				event.details.location = location.to_owned();
			}
		};
		set(&mut self.events);
		if let Some(event) = self.detail_event.as_mut().filter(|event| event.id == id) {
			event.details.location = location.to_owned();
		}
	}

	/// The night underway after Go to bed, on any loaded day.
	pub fn active_sleep(&self) -> Option<&Event> {
		let now = crate::clock::now();
		self.detail_event
			.iter()
			.chain(self.events.iter())
			.filter(|event| sleep::sleeping(event, now))
			.max_by_key(|event| event.start)
	}

	/// Applies a dragged time to the event and remembers it as unconfirmed.
	///
	/// The chip moves at once; the lighter shade and the write to Google
	/// follow. Returns false when the event is unknown or already has a write
	/// in flight, so a second drag cannot race the first.
	pub fn begin_time_change(
		&mut self,
		id: &str,
		start: DateTime<Local>,
		end: DateTime<Local>,
	) -> bool {
		if self.pending.contains_key(id) {
			return false;
		}
		let Some(event) = self.events.iter_mut().find(|event| event.id == id) else {
			return false;
		};

		let previous_start = event.start;
		let previous_end = event.end;
		event.start = start;
		event.end = end;
		self.pending.insert(
			id.to_owned(),
			PendingTime {
				start,
				end,
				previous_start,
				previous_end,
			},
		);
		true
	}

	/// The unconfirmed time change for an event, if there is one.
	pub fn pending_time(&self, id: &str) -> Option<PendingTime> {
		self.pending.get(id).copied()
	}

	/// The answer on its way to Google for this event, or for the series it
	/// belongs to.
	pub fn reply_pending(&self, event: &Event) -> Option<&meeting::PendingReply> {
		self.replies.iter().find(|reply| reply.covers(event))
	}

	/// Whether `event` is drawn as an invitation waiting for an answer: one
	/// still unanswered, or one whose answer has yet to reach Google, which
	/// looks as it did until Google takes it.
	pub fn shows_invitation(&self, event: &Event) -> bool {
		match self.reply_pending(event) {
			Some(reply) => reply.was_waiting,
			None => event.details.attendance.awaits_reply(),
		}
	}

	/// Remembers an answer on its way to Google. False when one is already
	/// on its way for the same event, which has to be answered first.
	pub fn begin_reply(&mut self, reply: meeting::PendingReply) -> bool {
		if self.replies.iter().any(|other| {
			other.id == reply.id || (other.series.is_some() && other.series == reply.series)
		}) {
			return false;
		}
		self.replies.push(reply);
		true
	}

	/// Google refused the answer, so the events stay as they were.
	pub fn cancel_reply(&mut self, id: &str) -> Option<meeting::PendingReply> {
		let index = self.replies.iter().position(|reply| reply.id == id)?;
		Some(self.replies.remove(index))
	}

	/// Google took the answer: only now does it show, on the event and, when
	/// the whole series was answered, on every occurrence of it in view.
	pub fn confirm_reply(&mut self, id: &str) -> Option<meeting::PendingReply> {
		let reply = self.cancel_reply(id)?;
		for event in self.events.iter_mut().chain(self.detail_event.iter_mut()) {
			if reply.covers(event) {
				event.details.attendance.set_own_response(reply.response);
			}
		}
		Some(reply)
	}

	/// Google accepted the write, so the chip is final again.
	pub fn confirm_time_change(&mut self, id: &str) {
		if self.pending.remove(id).is_none() {
			return;
		}
		if let Some(draft) = self.edit_draft.as_mut().filter(|draft| draft.id == id)
			&& let Some(event) = self.events.iter().find(|event| event.id == id)
		{
			draft.follow_time(event);
		}
	}

	/// Plain events belong on regular Google calendars, not task lists or
	/// the app's calendar, which is reserved for Zenosyne's own kinds.
	pub fn event_calendars<'a>(
		&'a self,
		settings: &'a CalendarSettings,
	) -> impl Iterator<Item = &'a Calendar> {
		self.calendars
			.iter()
			.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(settings))
	}

	/// The configured regular calendar, otherwise the primary or first one.
	pub fn default_calendar_id(&self, settings: &CalendarSettings) -> Option<String> {
		default_calendar_id(&self.calendars, settings)
	}

	/// The calendars `event` can be on, including its current one.
	///
	/// Empty when it has to stay where it is: tasks, habits, sleep and anything
	/// else living on the Zenosyne calendar belong to the app, and the Zenosyne
	/// calendar is never a destination. Also empty with nowhere else to go.
	pub fn move_targets(&self, event: &Event, settings: &CalendarSettings) -> Vec<&Calendar> {
		if event.is_task() || event.details.habit || event.details.sleep.is_some() {
			return Vec::new();
		}
		let targets: Vec<&Calendar> = self
			.calendars
			.iter()
			.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(settings))
			.collect();
		if targets.len() < 2
			|| !targets
				.iter()
				.any(|calendar| calendar.id == event.calendar_id)
		{
			return Vec::new();
		}
		targets
	}

	/// Records that Google moved an event, so a further save reaches the right
	/// calendar and its chip is right before the next sync.
	pub fn event_moved(&mut self, id: &str, calendar_id: &str) {
		let color = self.calendar_color(calendar_id);
		let apply = |events: &mut Vec<Event>| {
			for event in events.iter_mut().filter(|event| event.id == id) {
				event.calendar_id = calendar_id.to_owned();
				if event.details.color_id.is_none() {
					event.color = color;
				}
			}
		};
		apply(&mut self.events);
		if let Some(event) = self.detail_event.as_mut().filter(|event| event.id == id) {
			event.calendar_id = calendar_id.to_owned();
			if event.details.color_id.is_none() {
				event.color = color;
			}
		}
	}

	/// The color a calendar's events are drawn in, or the default event color
	/// when the calendar is unknown.
	pub fn calendar_color(&self, id: &str) -> Color {
		self.calendars
			.iter()
			.find(|calendar| calendar.id == id)
			.map_or(colors::DEFAULT_EVENT, |calendar| calendar.color)
	}

	/// Opens the add-event popup on `calendar_id`, spanning `start` to `end`.
	pub fn begin_draft(
		&mut self,
		calendar_id: String,
		start: DateTime<Local>,
		end: DateTime<Local>,
	) {
		self.draft = Some(Draft::new(calendar_id, start, end));
		self.open_event = None;
		self.edit_draft = None;
		self.month_open = false;
	}

	/// Opens the edit-event popup for the event with `id`, pre-filled from its
	/// current values.
	pub fn begin_edit(&mut self, id: &str) {
		let Some(event) = self.event(id) else {
			return;
		};
		self.edit_draft = Some(EditDraft::from_event(event).paired_in(event, &self.events));
		self.open_event = None;
		self.draft = None;
		self.month_open = false;
	}

	/// Removes a task from the displayed range.
	pub fn forget_task(&mut self, id: &str) {
		self.forget_event(id);
		if self.open_event.as_deref() == Some(id) {
			self.open_event = None;
		}
	}

	/// Puts a freshly created event into the day in view, keeping the order the
	/// grid expects.
	pub fn add_event(&mut self, event: Event) {
		self.events
			.retain(|shown| shown.id != event.id || shown.calendar_id != event.calendar_id);
		self.events.push(event);
		self.events
			.sort_by(|left, right| left.start.cmp(&right.start).then(right.end.cmp(&left.end)));
	}

	/// Google refused the write, so the event goes back to the time it had.
	pub fn fail_time_change(&mut self, id: &str) {
		let Some(pending) = self.pending.remove(id) else {
			return;
		};
		if let Some(event) = self.event_mut(id) {
			event.start = pending.previous_start;
			event.end = pending.previous_end;
		}
	}

	pub fn all_day_events<'a>(
		&'a self,
		settings: &'a CalendarSettings,
	) -> impl Iterator<Item = &'a Event> {
		let blocks = self.blocks_on(self.day, settings);
		self.visible_events(settings).filter(move |event| {
			event.in_all_day_row()
				&& (!event.is_task()
					|| (event.start.date_naive() != crate::timeblocking::UNDATED
						&& event.start.date_naive() == self.day)
					|| (!settings.hide_overdue_tasks && crate::timeblocking::overdue(event)))
				&& !omit_managed_tasks_event(event, &blocks, settings)
		})
	}

	pub fn timed_events<'a>(
		&'a self,
		settings: &'a CalendarSettings,
	) -> impl Iterator<Item = &'a Event> {
		timed_in(
			self.visible_events(settings),
			self.blocks_on(self.day, settings),
			self.day,
			settings,
		)
	}

	/// Agenda entries include tasks normally tucked into their time blocks.
	pub fn task_list_events_on<'a>(
		&'a self,
		day: NaiveDate,
		settings: &'a CalendarSettings,
	) -> Vec<&'a Event> {
		let start = at_clock(day, settings.day_start_hour(), 0);
		let end = at_clock(day.succ_opt().unwrap_or(day), settings.day_start_hour(), 0);
		let mut events: Vec<_> = self
			.shown()
			.filter(|event| event.details.sleep.is_none())
			.filter(|event| self.event_enabled(event, settings))
			.filter(|event| {
				if event.all_day && event.is_task() {
					event.start.date_naive() == day
				} else if event.all_day {
					event_on_day(event, day, settings.day_start_hour())
				} else {
					event.start < end && event.end > start
				}
			})
			.collect();
		events.sort_by(|a, b| (a.start, a.end, &a.id).cmp(&(b.start, b.end, &b.id)));
		events
	}

	/// The timed events of `day` that the grid would draw, in start order,
	/// for any day that has been loaded, not only the one in view. Empty for
	/// a day that was never visited.
	pub fn timed_events_on<'a>(
		&'a self,
		day: NaiveDate,
		settings: &'a CalendarSettings,
	) -> Vec<&'a Event> {
		// Which sources are shown is the dearest test, so it runs only for the
		// events that are on the day at all.
		let mut found: Vec<&Event> =
			timed_in(self.shown(), self.blocks_on(day, settings), day, settings)
				.filter(|event| self.event_enabled(event, settings))
				.collect();
		found.sort_by_key(|event| (event.start, event.end));
		found
	}

	/// [`Store::timed_events_on`] for each of `days`, in the same order. Which
	/// events are timed, shown and time blocks is worked out once for the
	/// whole range rather than again for every day.
	pub fn timed_events_on_days<'a>(
		&'a self,
		days: &[NaiveDate],
		settings: &'a CalendarSettings,
	) -> Vec<Vec<&'a Event>> {
		let timed: Vec<&Event> = self
			.shown()
			.filter(|event| !event.all_day && self.event_enabled(event, settings))
			.collect();
		let blocks: Vec<&Event> = self
			.shown()
			.filter(|event| crate::timeblocking::is_block(event, settings))
			.collect();
		let hour = settings.day_start_hour();
		days.iter()
			.map(|&day| {
				let bounds = day_bounds(day, hour);
				let blocks_on_day: Vec<&Event> = blocks
					.iter()
					.copied()
					.filter(|block| event_on_day_within(block, day, || bounds))
					.collect();
				let mut found: Vec<&Event> =
					timed_in(timed.iter().copied(), blocks_on_day, day, settings).collect();
				found.sort_by_key(|event| (event.start, event.end));
				found
			})
			.collect()
	}

	/// The timed items of `day` that trips go between, in
	/// [`crate::places::stop_order`]: the events the grid draws, and the tasks
	/// and habits planned in its time blocks, which it draws inside them
	/// rather than on their own.
	pub fn travel_stops_on<'a>(
		&'a self,
		day: NaiveDate,
		settings: &'a CalendarSettings,
	) -> Vec<&'a Event> {
		self.with_planned(vec![self.timed_events_on(day, settings)], settings)
			.pop()
			.unwrap_or_default()
	}

	/// [`Store::travel_stops_on`] for each of `days`, in the same order.
	pub fn travel_stops_on_days<'a>(
		&'a self,
		days: &[NaiveDate],
		settings: &'a CalendarSettings,
	) -> Vec<Vec<&'a Event>> {
		self.with_planned(self.timed_events_on_days(days, settings), settings)
	}

	/// Adds to each day's grid events the timed tasks planned in the time
	/// blocks among them, and puts each day in stop order.
	fn with_planned<'a>(
		&'a self,
		mut days: Vec<Vec<&'a Event>>,
		settings: &CalendarSettings,
	) -> Vec<Vec<&'a Event>> {
		let blocks: Vec<&Event> = days
			.iter()
			.flatten()
			.copied()
			.filter(|event| crate::timeblocking::is_block(event, settings))
			.collect();
		if !blocks.is_empty() {
			// Indexed once, so a range of days looks each task up once.
			let index =
				crate::timeblocking::membership::BlockIndex::new(blocks, settings.day_start_hour());
			for task in self
				.shown()
				.filter(|event| !event.all_day && crate::timeblocking::names_block(event))
			{
				let Some(block) = index.block_of(task) else {
					continue;
				};
				for stops in &mut days {
					let has = |event: &Event| stops.iter().any(|stop| std::ptr::eq(*stop, event));
					if has(block) && !has(task) {
						stops.push(task);
					}
				}
			}
		}
		for stops in &mut days {
			stops.sort_by_cached_key(|event| crate::places::stop_order(event));
		}
		days
	}

	/// Every day whose events are in hand: the day in view and the days
	/// visited before it, oldest first.
	pub fn loaded_days(&self) -> Vec<NaiveDate> {
		let mut days = self.visible_days.clone();
		days.push(self.day);
		days.sort();
		days.dedup();
		days
	}

	/// The time blocks loaded for `day`, so a scheduled task can be
	/// recognized as already drawn beside its block.
	fn blocks_on<'a>(&'a self, day: NaiveDate, settings: &CalendarSettings) -> Vec<&'a Event> {
		let bounds = day_bounds(day, settings.day_start_hour());
		self.shown()
			.filter(|event| {
				crate::timeblocking::is_block(event, settings)
					&& event_on_day_within(event, day, || bounds)
			})
			.collect()
	}
}

/// The events of `events` that sit on the grid for `day`.
fn timed_in<'a>(
	events: impl Iterator<Item = &'a Event>,
	blocks: Vec<&'a Event>,
	day: NaiveDate,
	settings: &'a CalendarSettings,
) -> impl Iterator<Item = &'a Event> {
	let (start, end) = day_bounds(day, settings.day_start_hour());
	events.filter(move |event| {
		!event.all_day
			&& event.start < end
			&& event.end > start
			&& !omit_managed_tasks_event(event, &blocks, settings)
	})
}

/// Whether this event is a task's calendar copy that is already drawn as part
/// of its time block.
///
/// A task that already sits beside its time block is drawn there, so the grid
/// does not draw it again. A plain event on the app calendar is a time block and
/// is always drawn; a task given a time of its own, with no block, still
/// occupies the grid because that chip is the only place its time is visible.
///
/// `blocks_on_day` are the time blocks on the day being drawn, from
/// [`Store::blocks_on`].
fn omit_managed_tasks_event(
	event: &Event,
	blocks_on_day: &[&Event],
	settings: &CalendarSettings,
) -> bool {
	let Some(managed) = settings.app_calendar.as_deref() else {
		return false;
	};
	event.is_calendar_task()
		&& event.calendar_id == managed
		&& crate::timeblocking::block_of(
			event,
			blocks_on_day.iter().copied(),
			settings.day_start_hour(),
		)
		.is_some()
}

impl Default for Store {
	fn default() -> Self {
		Self::new(0)
	}
}

/// The next few things coming up, in the order they will happen.
///
/// A timed event counts until it has finished, so the one in progress is still
/// offered; a task counts until it is ticked off, since an all-day task has no
/// hour to sit next to. The list is capped at `limit` so the timer view stays a
/// glance rather than a second calendar.
pub fn upcoming<'a>(
	events: impl Iterator<Item = &'a Event>,
	now: DateTime<Local>,
	limit: usize,
) -> Vec<&'a Event> {
	let mut upcoming: Vec<&Event> = events
		.filter(|event| {
			if event.is_task() {
				!event.completed
			} else {
				event.end > now
			}
		})
		.collect();

	upcoming.sort_by_key(|event| event.start);
	upcoming.truncate(limit);
	upcoming
}

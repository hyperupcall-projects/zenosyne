//! The day view's data model.
//!
//! Sync, OAuth, Google Tasks metadata and time-block assignment all come from
//! the existing `zenosyne` library, so this crate only has to arrange that
//! data for the screen: which events are timed, which are all-day, which task
//! belongs to which block, and how overlaps share a column.

use std::collections::{HashMap, HashSet};
use zenosyne_core::calendar::ids;

use chrono::{DateTime, Duration, Local, NaiveDate, Timelike};
use zenosyne_core::calendar::layout::{self, Span};
use zenosyne_core::calendar::search::Search;
use zenosyne_core::calendar::sources::ZenosyneSource;
use zenosyne_core::calendar::time_format::TimeFormat;
use zenosyne_core::calendar::{self, Event, Snapshot};
use zenosyne_core::config::{CalendarSettings, Config, ProjectsSettings};
use zenosyne_core::places::{self, Found, Place, PlaceSettings};
use zenosyne_core::task_edit::{self, Change};
use zenosyne_core::timeblocking as tb;

/// Reads the same configuration the iced app uses.
pub fn load_config() -> Config {
	Config::load()
}

/// Which colour scheme the view uses: the choices the desktop's theme picker
/// offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
	Light,
	LightHighContrast,
	Dark,
	DarkHighContrast,
	/// Follow the operating system's light/dark setting.
	#[default]
	System,
	SystemHighContrast,
}

impl Theme {
	/// In the order the desktop's theme picker lists them.
	pub const ALL: [Self; 6] = [
		Self::Light,
		Self::LightHighContrast,
		Self::Dark,
		Self::DarkHighContrast,
		Self::System,
		Self::SystemHighContrast,
	];

	/// What is saved, and what the stylesheet selects on. The Android widget
	/// reads the part before the first `-`.
	pub fn name(self) -> &'static str {
		match self {
			Self::Light => "light",
			Self::LightHighContrast => "light-high-contrast",
			Self::Dark => "dark",
			Self::DarkHighContrast => "dark-high-contrast",
			Self::System => "system",
			Self::SystemHighContrast => "system-high-contrast",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Light => "Light",
			Self::LightHighContrast => "Light high contrast",
			Self::Dark => "Dark",
			Self::DarkHighContrast => "Dark high contrast",
			Self::System => "System",
			Self::SystemHighContrast => "System high contrast",
		}
	}

	pub fn parse(text: &str) -> Self {
		let text = text.trim();
		Self::ALL
			.into_iter()
			.find(|theme| theme.name() == text)
			.unwrap_or_default()
	}

	/// A per-device choice, so it is in the database and not the synced config.
	/// The saved choice, or `System` when nothing has been saved.
	pub fn load() -> Self {
		zenosyne_core::task_db::path()
			.and_then(|path| {
				zenosyne_core::task_db::read_document::<String>(
					&path,
					zenosyne_core::task_db::keys::THEME,
				)
				.ok()
				.flatten()
			})
			.map(|text| Self::parse(&text))
			.unwrap_or_default()
	}

	pub fn save(self) {
		let Some(path) = zenosyne_core::task_db::path() else {
			return;
		};
		let _ = zenosyne_core::task_db::write_document(
			&path,
			zenosyne_core::task_db::keys::THEME,
			self.name(),
		);
	}
}

/// The calendar day that `now` belongs to, honoring the configured end of day.
pub fn today(settings: &CalendarSettings) -> NaiveDate {
	calendar::day_at(zenosyne_core::clock::now(), settings.day_start_hour())
}

/// The day to load when opening an entry. All-day entries use their calendar
/// date even when the timed grid starts after midnight.
pub fn event_day(event: &Event, settings: &CalendarSettings) -> NaiveDate {
	if event.all_day {
		event.start.date_naive()
	} else {
		calendar::day_at(event.start, settings.day_start_hour())
	}
}

/// Pulls calendars, events and Google Tasks for one day.
///
/// Blocking: callers run this on a worker thread. It uses the same OAuth token
/// file as the iced app, so signing in there is enough for the Dioxus view.
#[cfg(target_os = "android")]
pub fn load_day(day: NaiveDate, settings: &CalendarSettings) -> Result<Snapshot, String> {
	calendar::sleep::sync(settings, day, &[day]).map_err(Into::into)
}

/// A day's snapshot narrowed to what a search shows. Only what is drawn goes
/// through this: writes lay out around the whole day, not the filtered one.
pub fn filter_snapshot(
	snapshot: &Snapshot,
	search: &Search,
	settings: &CalendarSettings,
) -> Snapshot {
	let mut filtered = snapshot.clone();
	filtered
		.events
		.retain(|event| search.shows(event, &snapshot.events, settings));
	filtered
}

/// The labels and locations a search can choose from on this day.
pub fn search_choices(events: &[Event], search: &Search) -> (Vec<String>, Vec<String>) {
	let mut labels: Vec<String> = events
		.iter()
		.filter(|event| !search.hides_details(event))
		.flat_map(|event| {
			if event.is_task() {
				tb::metadata(event).labels
			} else {
				event.details.labels.clone()
			}
		})
		.chain(search.labels.iter().cloned())
		.collect();
	labels.sort_by_key(|label| label.to_lowercase());
	labels.dedup();
	let mut locations: Vec<String> = events
		.iter()
		.filter(|event| !search.hides_details(event))
		.map(|event| event.details.location.trim().to_owned())
		.filter(|location| !location.is_empty())
		.chain(search.location.iter().cloned())
		.collect();
	locations.sort();
	locations.dedup();
	(labels, locations)
}

/// Display helpers keep visibility filtering out of the events used by editors.
pub fn display_title(event: &Event, search: &Search) -> String {
	if search.hides_details(event) {
		calendar::search::PRIVATE_TITLE.to_owned()
	} else {
		event.title.clone()
	}
}

pub fn display_color(
	event: &Event,
	settings: &CalendarSettings,
	calendars: &[calendar::Calendar],
	search: &Search,
) -> zenosyne_core::Color {
	if search.hides_details(event) {
		calendar::search::PRIVATE_COLOR
	} else {
		event.display_color(settings, calendars)
	}
}

/// What the new event and time block forms hold.
#[derive(Clone, Debug, PartialEq)]
pub struct NewEvent {
	pub color_input: String,
	pub title: String,
	pub description: String,
	pub date: String,
	/// The last day, when it is not the start day. Empty means the same day,
	/// or the next one for a timed event whose end is before its start.
	pub end_date: String,
	pub start: String,
	pub end: String,
	/// It covers whole days, so the clock times are ignored.
	pub all_day: bool,
	/// "All-day combined": an all-day event over the same days is added
	/// beside the timed one. Never with `all_day`.
	pub combined: bool,
	pub extras: Extras,
}

/// What a new event, time block or habit has besides its text and times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
	/// `None` until one is chosen: an event or time block then happens once,
	/// and a habit repeats weekly.
	pub rule: Option<zenosyne_core::recurrence::Rule>,
	pub projects: Vec<u64>,
	pub labels: Vec<String>,
	/// The habit picked for a habit event. `None` matches the title.
	pub habit: Option<String>,
	/// Availability, visibility and notifications.
	pub options: calendar::event_options::EventOptions,
	/// An event's video call and guests.
	pub meeting: calendar::meeting::Form,
	/// Google's ID for an event it has to confirm, kept so that adding it
	/// again after an error cannot add it twice.
	pub creation_id: Option<String>,
}

impl NewEvent {
	/// When it starts and ends, or why that cannot be saved. An all-day
	/// event runs from the first midnight to the one after its last day,
	/// which is how Google stores it.
	pub fn range(&self) -> Result<(DateTime<Local>, DateTime<Local>), String> {
		if self.title.trim().is_empty() {
			return Err("Enter a title".to_owned());
		}
		self.span()
	}

	/// As [`Self::range`], whether or not it has a title yet.
	pub fn span(&self) -> Result<(DateTime<Local>, DateTime<Local>), String> {
		let first = calendar::deadline::parse_date(self.date.trim())?;
		let last = match self.end_date.trim() {
			"" => None,
			text => Some(calendar::deadline::parse_date(text)?),
		};
		if last.is_some_and(|last| last < first) {
			return Err("The end date has to be on or after the start".to_owned());
		}
		if self.all_day {
			let last = last.unwrap_or(first);
			let after = last.succ_opt().ok_or("Invalid end date")?;
			return Ok((
				calendar::at_clock(first, 0, 0),
				calendar::at_clock(after, 0, 0),
			));
		}
		let (start, mut end) = task_edit::schedule_range(&self.date, &self.start, &self.end)?;
		if let Some(last) = last.filter(|last| *last != first) {
			end = calendar::at_clock(last, end.hour(), end.minute());
		}
		if end <= start {
			return Err("The end time has to be after the start".to_owned());
		}
		Ok((start, end))
	}
}

/// One entry of the agenda.
#[derive(Clone, Debug, PartialEq)]
pub struct AgendaRow {
	pub event: Event,
	pub time: String,
	pub color: zenosyne_core::Color,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonthPreview {
	pub rows: Vec<AgendaRow>,
	pub total: usize,
}

pub fn month_previews(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
) -> Vec<(NaiveDate, MonthPreview)> {
	agenda_rows(snapshot, dates, settings, false, Some(2))
}

/// The days of a range with what is on each, all-day items first. A task that
/// sits inside a block is left to that block, and days with nothing are kept
/// so the range still reads as a calendar.
pub fn agenda(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
) -> Vec<(NaiveDate, Vec<AgendaRow>)> {
	agenda_rows(snapshot, dates, settings, false, None)
		.into_iter()
		.map(|(date, day)| (date, day.rows))
		.collect()
}

pub fn schedule_agenda(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
) -> Vec<(NaiveDate, Vec<AgendaRow>)> {
	agenda_rows(snapshot, dates, settings, true, None)
		.into_iter()
		.map(|(date, day)| (date, day.rows))
		.collect()
}

fn agenda_rows(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
	schedule: bool,
	limit: Option<usize>,
) -> Vec<(NaiveDate, MonthPreview)> {
	let hour = settings.day_start_hour();
	let assigned = tb::holding_blocks(&snapshot.events, hour);
	let blocks: Vec<Event> = snapshot
		.events
		.iter()
		.filter(|event| is_time_block(event, settings, &assigned))
		.cloned()
		.collect();
	let mut display_events = snapshot.events.clone();
	display_events.extend(
		snapshot
			.events
			.iter()
			.filter_map(calendar::deadline::marker),
	);
	let membership = tb::membership::BlockIndex::new(&blocks, hour);
	// These tests do not depend on the date. In particular, do not resolve a
	// task's holding block again for every cell in a month or schedule.
	display_events.retain(|event| {
		calendar::event_enabled(&snapshot.calendars, event, settings)
			&& (calendar::deadline::is_marker(event) || membership.block_of(event).is_none())
	});
	dates
		.iter()
		.map(|&date| {
			let mut events: Vec<&Event> = display_events
				.iter()
				.filter(|event| {
					if schedule {
						calendar::schedule::occurs_on(event, date)
					} else if event.all_day {
						// An all-day item's end is the morning after it.
						event.start.date_naive() <= date && date < event.end.date_naive()
					} else {
						calendar::day_at(event.start, hour) == date
					}
				})
				.collect();
			events.sort_by(|a, b| {
				(!a.all_day, a.start, &a.title).cmp(&(!b.all_day, b.start, &b.title))
			});
			let total = events.len();
			let rows = events
				.into_iter()
				.take(limit.unwrap_or(usize::MAX))
				.map(|event| AgendaRow {
					event: event.clone(),
					time: if limit.is_some() {
						String::new()
					} else if event.all_day {
						"All-day".to_owned()
					} else if event.all_day_combined() {
						format!("All-day · {}", calendar::event_time_label(event))
					} else {
						calendar::event_time_label(event)
					},
					color: event.display_color(settings, &snapshot.calendars),
				})
				.collect();
			(date, MonthPreview { rows, total })
		})
		.collect()
}

/// Whether a Google token is already on disk.
pub fn signed_in() -> bool {
	calendar::oauth::load_tokens().is_some()
}

/// Saves the Google OAuth client entered on the device and returns the config
/// as it now reads.
pub fn save_google_client(client_id: &str, client_secret: &str) -> Result<Config, String> {
	if client_id.trim().is_empty() {
		return Err("Enter the Google OAuth client ID.".to_owned());
	}
	zenosyne_core::config::save_google_client(client_id, client_secret)
		.map_err(|error| format!("Could not save the Google client: {error}"))?;
	Ok(load_config())
}

/// Switches one source on or off and returns the config as it now reads. This
/// starts from the file, so it cannot undo a change made by another process.
pub fn set_source_enabled(
	calendars: &[calendar::Calendar],
	id: &str,
	enabled: bool,
) -> Result<Config, String> {
	let mut config = load_config();
	calendar::set_source_enabled(&mut config.calendar, calendars, id, enabled);
	zenosyne_core::config::save_calendar_visibility(&config.calendar)
		.map_err(|error| format!("Could not save the calendar settings: {error}"))?;
	Ok(config)
}

/// Opens the browser sign-in flow and stores the returned token.
///
/// Blocking: this waits for Google's localhost redirect.
pub fn connect_google(settings: &CalendarSettings) -> Result<(), String> {
	calendar::connect(settings.client_id.clone(), settings.client_secret.clone())?;
	Ok(())
}

/// A day's worth of screen-ready data.
#[derive(Clone, Debug, PartialEq)]
pub struct DayModel {
	pub day: NaiveDate,
	pub notice: Option<String>,
	/// Timed events and time blocks, already placed in columns.
	pub timed: Vec<TimedEvent>,
	/// Non-task all-day events.
	pub all_day: Vec<Event>,
	/// Every configured/assigned block, with the tasks inside it.
	pub blocks: Vec<TimeBlock>,
	/// Google Tasks grouped by list, including block-assigned and completed ones.
	pub task_groups: Vec<TaskGroup>,
	/// Tasks are switched off in the calendar settings.
	pub tasks_hidden: bool,
	pub summary: DaySummary,
	/// Minutes from the top of the displayed day window, when the needle
	/// belongs to this day.
	pub now_min: Option<i32>,
	pub hour_start: u32,
	/// The day's calendars, which give its events their colors.
	pub calendars: Vec<calendar::Calendar>,
}

/// The tasks that want attention, counted the way the desktop's day view does.
pub use zenosyne_core::unresolved::Unresolved as DaySummary;

/// One event placed on the timed grid.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedEvent {
	pub priority: usize,
	pub rail: bool,
	pub event: Event,
	pub title: String,
	pub calendar_name: String,
	pub start_min: i32,
	pub end_min: i32,
	/// Full interval for editing, before clipping it to this day's grid.
	pub scheduled_start_min: i32,
	pub scheduled_end_min: i32,
	pub column: usize,
	pub columns: usize,
	pub column_span: usize,
	pub time_block: bool,
	/// The color to draw it in, with the calendar and kind settings applied.
	pub color: zenosyne_core::Color,
	/// A time block's tasks, in order.
	pub tasks: Vec<AssignedTask>,
}

/// A time block and the tasks assigned to it.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeBlock {
	pub event: Event,
	pub tasks: Vec<AssignedTask>,
	pub capacity_minutes: i64,
	pub planned_minutes: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssignedTask {
	pub event: Event,
	pub status: tb::TaskStatus,
	pub minutes: u32,
	pub list_name: String,
}

/// A trip's gray box on the grid, hanging off the start of the event it leads to.
#[derive(Clone, Debug, PartialEq)]
pub struct TravelBox {
	/// Index of the event or time block this trip belongs to.
	pub block: usize,
	pub event_id: String,
	pub label: String,
	/// How long the trip takes, or 0 when the desktop has not worked it out.
	pub minutes: u32,
	pub anchor_min: i32,
	pub time_block: bool,
}

impl TravelBox {
	pub fn drawn_span(&self, minute_height: f32) -> Span {
		let minutes = layout::drawn_trip_minutes(self.minutes, minute_height);
		layout::travel_span(self.anchor_min, minutes, false)
	}
}

/// Tasks from one Google Tasks list.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskGroup {
	pub list_id: String,
	pub list_name: String,
	pub tasks: Vec<TaskRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
	pub event: Event,
	pub status: tb::TaskStatus,
	pub minutes: u32,
	pub block: Option<BlockRef>,
	pub overdue: bool,
	pub inbox: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockRef {
	pub event_id: String,
	pub title: String,
	pub time: String,
	pub start_min: i32,
}

/// One switch in the calendars sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceRow {
	pub id: String,
	pub name: String,
	pub color: zenosyne_core::Color,
	pub enabled: bool,
}

/// The calendars sheet, grouped like the iced app's calendars menu. `sources`
/// comes from `Store::display_sources`.
pub fn source_sections(
	sources: &[calendar::Calendar],
	settings: &CalendarSettings,
) -> Vec<(&'static str, Vec<SourceRow>)> {
	let google = |is_tasks: bool| {
		sources
			.iter()
			.filter(|source| {
				source.id != calendar::sleep::SOURCE_ID
					&& source.is_task_list() == is_tasks
					&& !source.is_app_calendar(settings)
			})
			.map(|source| SourceRow {
				id: source.id.clone(),
				name: source.name.clone(),
				color: source.color,
				enabled: calendar::calendar_enabled(&source.id, settings),
			})
			.collect()
	};
	let zenosyne = ZenosyneSource::ALL
		.into_iter()
		.map(|source| SourceRow {
			id: source.id().to_owned(),
			name: source.label().to_owned(),
			color: source.color(settings),
			enabled: calendar::calendar_enabled(source.id(), settings),
		})
		.collect();
	vec![
		("Google Calendars", google(false)),
		("Google Task Lists", google(true)),
		("Zenosyne", zenosyne),
	]
}

pub fn build_model(snapshot: &Snapshot, settings: &CalendarSettings) -> DayModel {
	let day = snapshot.day;
	let hour_start = settings.day_start_hour();
	let offset = settings.day_end_minutes();
	let (view_start, view_end) = view_bounds(day, hour_start);

	let events = snapshot.events.clone();

	let source_order = source_order(snapshot, settings);
	let priority = |event: &Event| {
		source_order
			.iter()
			.position(|id| id == event.source_id())
			.unwrap_or(usize::MAX)
	};

	// Tasks remember their block by key, including tasks the calendar settings
	// currently hide. Detect those blocks even if the time-block calendar is no
	// longer configured, so the day view can still show what was planned.
	let assigned_keys = tb::holding_blocks(&events, settings.day_start_hour());
	let loaded_blocks: Vec<Event> = events
		.iter()
		.filter(|event| is_time_block(event, settings, &assigned_keys))
		.cloned()
		.collect();

	let blocks = build_blocks(&events, snapshot, settings, &assigned_keys);
	let block_refs: HashMap<String, BlockRef> = blocks
		.iter()
		.map(|block| (tb::block_key(&block.event), block_ref(block, day, offset)))
		.collect();

	let mut display_events = events.clone();
	display_events.extend(
		events
			.iter()
			.filter_map(calendar::deadline::marker)
			.filter(|event| calendar::deadline::on_day(event, day, hour_start)),
	);
	let all_day = all_day_events(
		&display_events,
		day,
		&snapshot.calendars,
		settings,
		&loaded_blocks,
		&priority,
	);
	let timed = timed_events(
		&display_events,
		snapshot,
		settings,
		day,
		offset,
		view_start,
		view_end,
		&loaded_blocks,
		&priority,
		&blocks,
	);
	let shown_blocks: Vec<Event> = blocks.iter().map(|block| block.event.clone()).collect();
	let (task_groups, tasks_hidden) =
		task_groups(&events, snapshot, settings, &block_refs, &shown_blocks);

	let summary = day_summary(snapshot, &events, settings);

	let today = calendar::day_at(zenosyne_core::clock::now(), hour_start);
	let now_min = (day == today)
		.then(|| minutes_into_day(zenosyne_core::clock::now(), day, offset).clamp(0, 24 * 60));

	DayModel {
		day,
		notice: snapshot.notice.clone(),
		timed,
		all_day,
		blocks,
		task_groups,
		tasks_hidden,
		summary,
		now_min,
		hour_start,
		calendars: snapshot.calendars.clone(),
	}
}

fn day_summary(snapshot: &Snapshot, events: &[Event], settings: &CalendarSettings) -> DaySummary {
	let now = zenosyne_core::clock::now();
	let tasks = || events.iter().filter(|event| event.is_task());
	let unslotted = tasks()
		.filter(|task| tb::unslotted_on(task, snapshot.day, now))
		.count();

	DaySummary {
		unfinished: tasks()
			.filter(|task| tb::unfinished(task, now, settings.day_start_hour()))
			.count(),
		inbox: tasks()
			.filter(|task| untriaged_in(task, settings, &snapshot.calendars))
			.count(),
		unslotted,
	}
}

fn view_bounds(day: NaiveDate, hour: u32) -> (DateTime<Local>, DateTime<Local>) {
	// Resolve each local boundary separately: a planning day can contain
	// 23 or 25 elapsed hours when daylight saving changes.
	(
		calendar::at_clock(day, hour, 0),
		calendar::at_clock(day.succ_opt().unwrap_or(day), hour, 0),
	)
}

fn source_order(snapshot: &Snapshot, settings: &CalendarSettings) -> Vec<String> {
	calendar::display_sources(&snapshot.calendars, settings)
		.into_iter()
		.map(|source| source.id)
		.collect()
}

fn is_time_block(
	event: &Event,
	settings: &CalendarSettings,
	assigned_keys: &HashSet<String>,
) -> bool {
	!event.is_task()
		&& !event.is_habit()
		&& !event.all_day
		&& !event.is_calendar_task()
		&& event.details.sleep.is_none()
		&& (settings.app_calendar.as_deref() == Some(event.calendar_id.as_str())
			|| assigned_keys.contains(&tb::block_key(event)))
}

/// Mirrors `omit_managed_tasks_event`: app-owned scheduled copies are shown
/// beside their task or inside their block, not as a second calendar chip.
fn managed_copy(event: &Event, settings: &CalendarSettings, blocks: &[Event]) -> bool {
	if calendar::deadline::is_marker(event) {
		return false;
	}
	let Some(managed) = settings.app_calendar.as_deref() else {
		return false;
	};
	event.is_calendar_task()
		&& event.calendar_id == managed
		&& in_loaded_block(event, blocks, settings)
}

/// Whether `event` is a task in one of the loaded `blocks`.
fn in_loaded_block(event: &Event, blocks: &[Event], settings: &CalendarSettings) -> bool {
	event.is_task() && tb::block_of(event, blocks, settings.day_start_hour()).is_some()
}

fn calendar_name(snapshot: &Snapshot, id: &str) -> String {
	snapshot
		.calendars
		.iter()
		.find(|calendar| calendar.id == id)
		.map(|calendar| calendar.name.trim())
		.filter(|name| !name.is_empty())
		.map(str::to_owned)
		.unwrap_or_else(|| {
			id.strip_prefix(ids::TASK_LIST)
				.filter(|name| !name.is_empty())
				.unwrap_or("Tasks")
				.to_owned()
		})
}

fn all_day_events(
	events: &[Event],
	day: NaiveDate,
	calendars: &[calendar::Calendar],
	settings: &CalendarSettings,
	block_events: &[Event],
	priority: &impl Fn(&Event) -> usize,
) -> Vec<Event> {
	let mut all_day: Vec<_> = events
		.iter()
		.filter(|event| {
			let date = event.start.date_naive();
			if event.is_task() && !calendar::deadline::is_marker(event) {
				event.in_all_day_row() && date == day && date != tb::UNDATED
			} else {
				// Range snapshots contain every visible date. The all-day end
				// date is exclusive, independent of the timed day boundary.
				event.all_day && date <= day && day < event.end.date_naive()
			}
		})
		.filter(|event| calendar::event_enabled(calendars, event, settings))
		.filter(|event| !managed_copy(event, settings, block_events))
		.cloned()
		.collect();
	all_day.sort_by_key(|event| (priority(event), event.title.clone()));
	all_day
}

#[allow(clippy::too_many_arguments)]
fn timed_events(
	events: &[Event],
	snapshot: &Snapshot,
	settings: &CalendarSettings,
	day: NaiveDate,
	offset: i32,
	view_start: DateTime<Local>,
	view_end: DateTime<Local>,
	block_events: &[Event],
	priority: &impl Fn(&Event) -> usize,
	blocks: &[TimeBlock],
) -> Vec<TimedEvent> {
	let blocks_by_key: HashMap<String, &TimeBlock> = blocks
		.iter()
		.map(|block| (tb::block_key(&block.event), block))
		.collect();
	// Off-day blocks can be loaded for planning, but cannot stand in for a
	// task that spills into this day after its block has ended.
	let overlaps = |event: &&Event| event.start < view_end && event.end > view_start;
	let block_events: Vec<Event> = block_events.iter().filter(overlaps).cloned().collect();
	let shown_blocks: Vec<Event> = blocks
		.iter()
		.map(|block| &block.event)
		.filter(overlaps)
		.cloned()
		.collect();

	let mut visible: Vec<&Event> = events
		.iter()
		.filter(|event| !event.all_day)
		.filter(|event| event.start < view_end && event.end > view_start)
		.filter(|event| calendar::event_enabled(&snapshot.calendars, event, settings))
		.filter(|event| !managed_copy(event, settings, &block_events))
		// A task that already sits inside a visible block is read in that
		// block's popup, not drawn a second time as a chip on the grid.
		.filter(|event| {
			!(!calendar::deadline::is_marker(event)
				&& in_loaded_block(event, &shown_blocks, settings))
		})
		.collect();
	visible.sort_by_key(|event| (event.start, std::cmp::Reverse(event.end)));

	let spans: Vec<Span> = visible
		.iter()
		.map(|event| {
			let start = minutes_into_day(event.start, day, offset);
			let end = minutes_into_day(event.end, day, offset);
			let (start_min, end_min) = layout::clamp_day(start, end).unwrap_or_else(|| {
				let start = start.clamp(0, 24 * 60);
				(start, (start + 15).min(24 * 60))
			});
			Span { start_min, end_min }
		})
		.collect();
	let priorities: Vec<_> = visible.iter().map(|event| priority(event)).collect();
	let packed = layout::pack_prioritized(&spans, &priorities);

	visible
		.iter()
		.zip(spans)
		.zip(packed)
		.filter(|((_, span), _)| span.end_min > span.start_min)
		.map(|((event, span), slot)| {
			let key = tb::block_key(event);
			let block = blocks_by_key.get(&key).copied();
			TimedEvent {
				priority: priority(event),
				rail: layout::long_event_rail(event, (view_start, view_end), block.is_some()),
				event: (*event).clone(),
				title: if event.details.sleep.is_some() {
					calendar::sleep::title(event)
				} else if event.is_task() {
					tb::task_label(event)
				} else {
					event.title.clone()
				},
				calendar_name: calendar_name(snapshot, &event.calendar_id),
				start_min: span.start_min,
				end_min: span.end_min,
				scheduled_start_min: minutes_into_day(event.start, day, offset),
				scheduled_end_min: minutes_into_day(event.end, day, offset),
				column: slot.column,
				columns: slot.columns,
				column_span: slot.column_span,
				time_block: block.is_some(),
				color: event.display_color(settings, &snapshot.calendars),
				tasks: block.map_or_else(Vec::new, |block| block.tasks.clone()),
			}
		})
		.collect()
}

fn build_blocks(
	events: &[Event],
	snapshot: &Snapshot,
	settings: &CalendarSettings,
	assigned_keys: &HashSet<String>,
) -> Vec<TimeBlock> {
	let mut blocks: Vec<TimeBlock> = events
		.iter()
		.filter(|event| is_time_block(event, settings, assigned_keys))
		.filter(|event| calendar::event_enabled(&snapshot.calendars, event, settings))
		.map(|block| {
			let tasks = tb::tasks_in(block, events, settings.day_start_hour());
			let tasks: Vec<AssignedTask> = tasks
				.into_iter()
				.map(|task| AssignedTask {
					event: task.clone(),
					status: tb::task_status(task),
					minutes: tb::metadata(task).minutes,
					list_name: calendar_name(snapshot, &task.calendar_id),
				})
				.collect();
			let planned_minutes = tasks.iter().map(|task| task.minutes).sum();
			TimeBlock {
				event: block.clone(),
				tasks,
				capacity_minutes: (block.end - block.start).num_minutes().max(0),
				planned_minutes,
			}
		})
		.collect();
	blocks.sort_by_key(|block| (block.event.start, block.event.title.clone()));
	blocks
}

fn block_ref(block: &TimeBlock, day: NaiveDate, offset: i32) -> BlockRef {
	BlockRef {
		event_id: block.event.id.clone(),
		title: block.event.title.clone(),
		time: calendar::event_time_label(&block.event),
		start_min: minutes_into_day(block.event.start, day, offset),
	}
}

fn task_groups(
	events: &[Event],
	snapshot: &Snapshot,
	settings: &CalendarSettings,
	blocks: &HashMap<String, BlockRef>,
	block_events: &[Event],
) -> (Vec<TaskGroup>, bool) {
	let mut groups: Vec<TaskGroup> = Vec::new();

	for event in events.iter().filter(|event| event.is_task()) {
		// The task rail is the complete view of the day's shown task lists, so
		// it follows each list's toggle rather than the visibility of the
		// calendars a task happens to be scheduled on.
		if !calendar::calendar_enabled(&event.calendar_id, settings) {
			continue;
		}
		let group_index = match groups
			.iter()
			.position(|group| group.list_id == event.calendar_id)
		{
			Some(index) => index,
			None => {
				let list_name = calendar_name(snapshot, &event.calendar_id);
				groups.push(TaskGroup {
					list_id: event.calendar_id.clone(),
					list_name,
					tasks: Vec::new(),
				});
				groups.len() - 1
			}
		};

		let metadata = tb::metadata(event);
		let block = tb::block_of(event, block_events, settings.day_start_hour())
			.and_then(|block| blocks.get(&tb::block_key(block)))
			.cloned();
		groups[group_index].tasks.push(TaskRow {
			event: event.clone(),
			status: tb::task_status(event),
			minutes: metadata.minutes,
			block,
			overdue: tb::past_due(event, zenosyne_core::clock::now()),
			inbox: untriaged_in(event, settings, &snapshot.calendars),
		});
	}

	let calendar_position = |id: &str| {
		snapshot
			.calendars
			.iter()
			.position(|calendar| calendar.id == id)
			.unwrap_or(usize::MAX)
	};
	groups.sort_by_key(|group| (calendar_position(&group.list_id), group.list_name.clone()));
	for group in &mut groups {
		group.tasks.sort_by_key(|task| {
			let active = task.status == tb::TaskStatus::Active;
			let block_start = task
				.block
				.as_ref()
				.map_or(i32::MAX, |block| block.start_min);
			(
				!active,
				block_start,
				tb::metadata(&task.event).order,
				task.event.title.clone(),
			)
		});
	}

	(groups, !settings.show_tasks)
}

/// Minutes from the start of the displayed day window.
///
/// With the default midnight boundary this is simply minutes from midnight.
/// With a 3am boundary, 1am belongs to the previous calendar date and lands
/// near the foot of that day's grid.
pub fn minutes_into_day(when: DateTime<Local>, day: NaiveDate, offset: i32) -> i32 {
	let days = (when.date_naive() - day).num_days() as i32;
	days * 24 * 60 + when.hour() as i32 * 60 + when.minute() as i32 - offset
}

/// The hour label at a grid row, wrapping through the configured boundary.
pub fn hour_at(hour_start: u32, row: u32) -> u32 {
	(hour_start + row) % 24
}

pub fn duration_label(minutes: u32) -> String {
	match minutes {
		0 => "no estimate".to_owned(),
		minutes if minutes < 60 => format!("{minutes}m"),
		minutes if minutes % 60 == 0 => format!("{}h", minutes / 60),
		minutes => format!("{}h {}m", minutes / 60, minutes % 60),
	}
}

/// The day's stops in the order the desktop walks them, so both find the
/// same trips: its timed events, and the timed tasks and habits planned in
/// its time blocks. Each comes with the event on the grid that draws it,
/// which for a task in a block is the block.
fn stops_in_order(model: &DayModel) -> Vec<(&Event, &TimedEvent)> {
	let mut stops: Vec<(&Event, &TimedEvent)> = Vec::new();
	for timed in &model.timed {
		stops.push((&timed.event, timed));
		for task in timed.tasks.iter().filter(|task| !task.event.all_day) {
			if !stops.iter().any(|(stop, _)| stop.id == task.event.id) {
				stops.push((&task.event, timed));
			}
		}
	}
	stops.sort_by_cached_key(|(event, _)| places::stop_order(event));
	stops
}

/// The trips a day's grid makes.
pub fn day_hops(model: &DayModel, travel: &PlaceSettings) -> Vec<places::Hop> {
	travel.day_hops(stops_in_order(model).into_iter().map(|(event, _)| event))
}

/// The trips on the grid, with the times already worked out and synced.
/// Nothing is asked of Mapbox here.
pub fn travel_boxes(model: &DayModel, travel: &PlaceSettings) -> Vec<TravelBox> {
	if !travel.show {
		return Vec::new();
	}
	let stops = stops_in_order(model);
	let offset = model.hour_start as i32 * 60;
	day_hops(model, travel)
		.into_iter()
		.filter_map(|hop| {
			let (event, timed) = stops.iter().find(|(event, _)| event.id == hop.before)?;
			// A trip to a task in a block ends where the task starts in it.
			let anchor_min = if timed.event.id == event.id {
				timed.start_min
			} else {
				minutes_into_day(event.start, model.day, offset)
					.clamp(timed.start_min, timed.end_min)
			};
			let mode = travel.mode_for(hop.leg.from, hop.leg.to);
			let route = travel.route(hop.leg);
			Some(TravelBox {
				block: model
					.timed
					.iter()
					.position(|item| item.event.id == timed.event.id)?,
				event_id: hop.before,
				label: match route {
					Some(route) => places::travel_label(route.seconds, mode),
					None => format!("{mode} · no time yet"),
				},
				minutes: route.map_or(0, |route| route.seconds.div_ceil(60)),
				anchor_min,
				time_block: timed.time_block,
			})
		})
		.collect()
}

/// Shows or hides travel and returns the config as it now reads.
pub fn set_travel_shown(show: bool) -> Result<Config, String> {
	zenosyne_core::config::save_travel_show(show)
		.map_err(|error| format!("Could not save the travel setting: {error}"))?;
	Ok(load_config())
}

pub fn set_travel_color(color: Option<zenosyne_core::hex::HexColor>) -> Result<Config, String> {
	zenosyne_core::config::update(|config| config.calendar.travel_color = color)
		.map_err(|error| format!("Could not save the travel color: {error}"))?;
	Ok(load_config())
}

/// What the editors need to know beyond the item being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct EditContext {
	pub settings: CalendarSettings,
	pub projects: ProjectsSettings,
	pub places: PlaceSettings,
	pub calendars: Vec<calendar::Calendar>,
	/// Everything loaded for the day, which a task write lays out around.
	pub events: Vec<Event>,
	/// How clock times are written, as in Settings.
	pub time_format: TimeFormat,
}

impl EditContext {
	pub fn new(config: &Config, snapshot: &Snapshot) -> Self {
		Self {
			settings: config.calendar.clone(),
			projects: config.projects.clone(),
			places: config.travel.clone(),
			calendars: snapshot.calendars.clone(),
			events: snapshot.events.clone(),
			time_format: config.appearance.time_format,
		}
	}
}

/// Where an item comes from, as the editor heading's chip shows it: an
/// app-specific kind in the kind's configured color, or for an event on
/// another calendar, the calendar's name in the event's color.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
	pub name: String,
	pub color: zenosyne_core::Color,
}

/// How the editor describes where an item comes from, like the iced details pane.
pub fn source_label(event: &Event, context: &EditContext) -> Source {
	let settings = &context.settings;
	let (name, color) =
		event
			.kind(settings, &context.calendars)
			.chip(event, settings, &context.calendars);
	Source { name, color }
}

/// A task's fields as they are being typed, before each one is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskFields {
	pub color_input: String,
	pub title: String,
	pub description: String,
	pub date: String,
	pub start: String,
	pub end: String,
	pub deadline: String,
	pub deadline_time: String,
}

impl TaskFields {
	pub fn new(task: &Event, settings: &CalendarSettings) -> Self {
		let deadline = calendar::deadline::input_text(task);
		Self {
			color_input: tb::metadata(task)
				.color
				.or_else(|| task.details.color_id.clone())
				.unwrap_or_default(),
			title: task.title.clone(),
			description: task.details.description.clone(),
			date: if task.start.date_naive() == tb::UNDATED {
				String::new()
			} else {
				task.start.date_naive().to_string()
			},
			start: if task.all_day {
				"09:00".to_owned()
			} else {
				calendar::clock_label(task.start)
			},
			end: if task.all_day {
				// A task starts and ends on its one day.
				let minutes = settings.task_minutes(tb::metadata(task).minutes);
				let end = (9 * 60 + minutes).min(24 * 60 - 1);
				format!("{:02}:{:02}", end / 60, end % 60)
			} else {
				calendar::clock_label(task.end)
			},
			deadline: deadline.get(..10).unwrap_or_default().to_owned(),
			deadline_time: deadline.get(11..).unwrap_or("09:00").to_owned(),
		}
	}

	/// The change that saves the due date on its own. A blank date clears it.
	pub fn day_change(&self) -> Result<Change, String> {
		if self.date.is_empty() {
			return Ok(Change::ClearSchedule);
		}
		calendar::deadline::parse_date(self.date.trim()).map(Change::Day)
	}

	/// The change that saves the due date and time range, including its duration.
	pub fn time_change(&self) -> Result<Change, String> {
		let (start, end) = task_edit::schedule_range(&self.date, &self.start, &self.end)?;
		if end <= start {
			return Err("The task must end after it starts".to_owned());
		}
		Ok(Change::Time(start, end))
	}

	/// Place the task at its start time for the given duration.
	pub fn time_change_with_length(&self, minutes: i64) -> Result<Change, String> {
		let (start, _) = task_edit::schedule_range(&self.date, &self.start, &self.start)?;
		Ok(Change::Time(start, start + Duration::minutes(minutes)))
	}

	/// The change that saves the deadline, with its time when `timed`. A blank
	/// date clears it.
	pub fn deadline_change(&self, timed: bool) -> Result<Change, String> {
		let day = self.deadline.trim();
		if day.is_empty() {
			return Ok(Change::Deadline(None));
		}
		let input = if timed {
			format!("{day} {}", self.deadline_time.trim())
		} else {
			day.to_owned()
		};
		calendar::deadline::parse_input(&input).map(|deadline| Change::Deadline(Some(deadline)))
	}

	pub fn title_change(&self) -> Result<String, String> {
		let title = self.title.trim();
		if title.is_empty() {
			return Err("A task needs a name".to_owned());
		}
		if title.chars().count() > task_edit::MAX_TITLE_CHARS {
			return Err(format!(
				"A task name can be at most {} characters",
				task_edit::MAX_TITLE_CHARS
			));
		}
		Ok(title.to_owned())
	}
}

/// Labels already used on the day's tasks, offered so they need no retyping.
#[cfg(test)]
pub fn label_suggestions(events: &[Event], current: &[String], query: &str) -> Vec<String> {
	let query = query.trim().to_lowercase();
	if query.is_empty() {
		return Vec::new();
	}
	let mut seen: Vec<String> = Vec::new();
	for event in events.iter().filter(|event| event.is_task()) {
		for label in tb::metadata(event).labels {
			let known = |existing: &String| existing.eq_ignore_ascii_case(&label);
			if !current.iter().any(known)
				&& !seen.iter().any(known)
				&& label.to_lowercase().contains(&query)
			{
				seen.push(label);
			}
		}
	}
	seen.truncate(5);
	seen
}

/// The task's labels with `label` added, or `None` when it already has it.
pub fn with_label(task: &Event, label: &str) -> Result<Option<Vec<String>>, String> {
	let label = task_edit::clean_label(label).map_err(str::to_owned)?;
	let mut labels = tb::metadata(task).labels;
	if labels
		.iter()
		.any(|existing| existing.eq_ignore_ascii_case(&label))
	{
		return Ok(None);
	}
	labels.push(label);
	Ok(Some(labels))
}

/// One line of the Habits sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct HabitRow {
	pub title: String,
	pub schedule: String,
	pub time: String,
	pub color: zenosyne_core::Color,
	/// What opens in the editor.
	pub event: Event,
}

/// A habit's master as the editor expects it. It names itself as its series, so
/// opening it loads the full master through the same path as an occurrence.
pub fn habit_row(habit: calendar::api::HabitEvent, settings: &CalendarSettings) -> HabitRow {
	let anchor = habit.start.date_naive();
	let recurrence = zenosyne_core::recurrence::Recurrence::from_lines(&habit.recurrence);
	let schedule = if recurrence.is_empty() {
		"Does not repeat".to_owned()
	} else {
		zenosyne_core::recurrence::Rule::from_recurrence(anchor, &recurrence).summary(anchor)
	};
	let color = habit
		.color_id
		.as_deref()
		.and_then(calendar::colors::resolve)
		.unwrap_or_else(|| settings.habit_color());
	HabitRow {
		title: habit.title.clone(),
		schedule,
		time: format!(
			"{} – {}",
			calendar::clock_label(habit.start),
			calendar::clock_label(habit.end)
		),
		color,
		event: Event {
			color,
			details: calendar::Details {
				habit: true,
				habit_id: habit.habit_id,
				description: habit.notes,
				recurrence: habit.recurrence,
				recurring_event_id: Some(habit.id.clone()),
				color_id: habit.color_id,
				..Default::default()
			},
			..Event::new(
				habit.id,
				habit.calendar_id,
				habit.title,
				habit.start,
				habit.end,
			)
		},
	}
}

/// Whether a task is still waiting in the Inbox to be triaged.
pub fn untriaged(task: &Event, context: &EditContext) -> bool {
	untriaged_in(task, &context.settings, &context.calendars)
}

pub(crate) fn untriaged_in(
	task: &Event,
	settings: &CalendarSettings,
	calendars: &[calendar::Calendar],
) -> bool {
	let inbox = match &settings.inbox_list {
		Some(chosen) => ids::bare_list(chosen) == ids::bare_list(&task.calendar_id),
		None => {
			task.calendar_id == calendar::scheduled::LOCAL_INBOX
				|| calendars.iter().any(|calendar| {
					calendar.id == task.calendar_id
						&& calendar.is_task_list()
						&& calendar
							.name
							.trim()
							.eq_ignore_ascii_case(calendar::scheduled::DEFAULT_LIST)
				})
		}
	};
	inbox && task.start.date_naive() == tb::UNDATED && tb::in_backlog(task)
}

/// Open tasks of the day that a block could take on.
pub fn assignable_tasks(events: &[Event]) -> Vec<Event> {
	let mut tasks: Vec<Event> = events
		.iter()
		.filter(|event| event.is_task())
		.filter(|event| tb::task_status(event) == tb::TaskStatus::Active)
		.filter(|event| !tb::is_assigned(event))
		.cloned()
		.collect();
	tasks.sort_by_key(|task| (tb::metadata(task).order, task.title.clone()));
	tasks
}

/// Writes one change to a task and returns the task as it now stands. Its id
/// can differ from the one passed in, because moving lists renames it.
///
/// Blocking: callers run this on a worker thread.
pub fn save_task(task: Event, change: Change, context: &EditContext) -> Result<Event, String> {
	let settings = context.settings.clone();
	// New assignments go to the end of a block.
	let order = context
		.events
		.iter()
		.filter(|event| event.is_task())
		.map(|event| tb::metadata(event).order)
		.max()
		.unwrap_or(0)
		.saturating_add(1_i64 << 32);
	let blocks = block_events(&context.events, &settings);
	let related = context
		.events
		.iter()
		.filter(|event| event.is_task())
		.cloned()
		.collect();
	let mut changed = task_edit::save_and_reflow(task, settings, change, order, blocks, related)?;
	// The task itself always comes first.
	Ok(changed.swap_remove(0))
}

/// Every event of the day that holds, or could hold, assigned tasks.
pub(crate) fn block_events(events: &[Event], settings: &CalendarSettings) -> Vec<Event> {
	let assigned = tb::holding_blocks(events, settings.day_start_hour());
	events
		.iter()
		.filter(|event| is_time_block(event, settings, &assigned))
		.cloned()
		.collect()
}

/// Saves an edited event, habit or time block, and lays a block's tasks out
/// again from its new start.
///
/// Blocking: callers run this on a worker thread.
pub fn save_event(
	original: &Event,
	draft: &calendar::EditDraft,
	scope: calendar::SaveScope,
	context: &EditContext,
) -> Result<(), String> {
	if draft.title.trim().is_empty() {
		return Err("Enter a title".to_owned());
	}
	if draft.end <= draft.start {
		return Err("The end time has to be after the start".to_owned());
	}
	draft.recurrence_lines()?;
	let partner = draft.partner_in(original, &context.events);
	// A visibility-only save does not need to reflow the block's tasks.
	if !draft.changes(original) && draft.combined == partner.is_some() && draft.hidden.is_some() {
		return calendar::save_event_scope(original, draft, scope, &draft.description, None)
			.map(|_| ());
	}

	let settings = &context.settings;
	// A habit event opened from a habit's page, which is created on Google
	// counting towards that habit.
	if original.id == crate::habits::NEW_HABIT_ID {
		let habit_id = original
			.details
			.habit_id
			.as_deref()
			.ok_or("Open a habit to add an event to it")?;
		calendar::create_habit(
			draft,
			calendar::colors::selection(&draft.color_input)?.as_deref(),
			habit_id,
		)?;
		return Ok(());
	}
	let labelled_block = tb::is_block(original, settings);
	let description = if labelled_block {
		calendar::event_description(&draft.description)
	} else {
		draft.description.clone()
	};
	calendar::colors::selection(&draft.color_input)?;
	// An All-day combined pair is saved as one: the other half follows.
	calendar::all_day::save_scope(original, partner, draft, scope, &description)?;
	// The place picked is kept for this occurrence, as the desktop keeps it;
	// the rest of the series reads it from the location written to Google.
	if let Some(pick) = &draft.place {
		zenosyne_core::config::save_event_place(&original.id, pick.id)
			.map_err(|error| format!("Could not save the location: {error}"))?;
	}

	let key = tb::block_key(original);
	if block_events(&context.events, settings)
		.iter()
		.any(|block| tb::block_key(block) == key)
	{
		let mut moved = original.clone();
		moved.start = draft.start;
		moved.end = draft.end;
		// Tasks repeating with the block are moved after it by the reconciler.
		task_edit::reflow(&moved, &context.events, settings, false)?;
	}
	Ok(())
}

/// Saves a place Mapbox found, so tasks and events can refer to it.
pub fn save_found_place(found: &Found) -> Result<Place, String> {
	let id = zenosyne_core::config::save_found_place(found)
		.map_err(|error| format!("Could not save the place: {error}"))?;
	Ok(Place {
		id,
		name: found.name.clone(),
		address: found.address.clone(),
		place_id: found.place_id.clone(),
		lat: found.lat,
		lng: found.lng,
		favorite: false,
	})
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod deadline_display_tests;

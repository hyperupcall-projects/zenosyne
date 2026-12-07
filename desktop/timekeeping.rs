//! The clock: a stopwatch, countdown timers, alarms and world clocks.
//!
//! The side panel opens it from its own icon between More and Life. The dock
//! has a button for it under the one that opens the side panel: hovering it
//! shows a condensed view of what is running, and clicking it toggles
//! pinning. The card's arrows switch between the condensed and full views.
//!
//! What it keeps lives in [`zenosyne_core::timekeeping`]. Alarms are the
//! calendar's own (see [`crate::alarms`]); the clock is another way to set
//! and see them.
//!
//! The side panel and the dock are separate processes that can both be
//! running, so a finished timer is rung by whichever notices first: each
//! claims it in the runtime directory before ringing.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use iced::Task;
use zenosyne_core::timekeeping::{self as model, Library, Timer, Window, Zone};

use crate::app::{self, Message, NavigationMessage, Popup, Screen, State, SystemMessage};
use crate::blocking;
use crate::ui::clock_dial::Unit;

/// How long a finished timer may have been finished at startup and still be
/// rung, as for alarms.
const MISSED_GRACE: chrono::Duration = chrono::Duration::minutes(5);

/// How long the condensed view stays after the pointer leaves the dock's
/// button, so it can be reached.
const HOVER_GRACE: Duration = Duration::from_millis(450);

/// How long it stays after the full popup is shrunk back to it.
const SHRINK_GRACE: Duration = Duration::from_millis(1_500);

/// The four tools, in the order of the popup's rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
	#[default]
	Stopwatch,
	Timer,
	Alarm,
	World,
}

impl Tab {
	pub const ALL: [Self; 4] = [Self::Stopwatch, Self::Timer, Self::Alarm, Self::World];

	pub fn label(self) -> &'static str {
		match self {
			Self::Stopwatch => "Stopwatch",
			Self::Timer => "Timer",
			Self::Alarm => "Alarm",
			Self::World => "World clock",
		}
	}
}

/// A timer being set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerDraft {
	pub hours: u32,
	pub minutes: u32,
	pub seconds: u32,
	pub unit: Unit,
	pub label: String,
}

impl Default for TimerDraft {
	fn default() -> Self {
		Self {
			hours: 0,
			minutes: 5,
			seconds: 0,
			unit: Unit::Minute,
			label: String::new(),
		}
	}
}

impl TimerDraft {
	pub fn ms(&self) -> i64 {
		i64::from(self.hours * 3_600 + self.minutes * 60 + self.seconds) * 1_000
	}
}

/// An alarm being set up. Its time is the next whole hour until it is
/// changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlarmDraft {
	pub time: Option<(u32, u32)>,
	pub unit: Unit,
	pub label: String,
}

impl AlarmDraft {
	pub fn time(&self, now: DateTime<chrono::Local>) -> (u32, u32) {
		use chrono::Timelike;
		self.time.unwrap_or(((now.hour() + 1) % 24, 0))
	}
}

/// A time window being added to a world clock, or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowForm {
	pub zone: u64,
	/// The window being changed; `None` for a new one.
	pub id: Option<u64>,
	pub label: String,
	pub description: String,
	/// `HH:MM`, in the city's time.
	pub start: String,
	pub end: String,
	pub weekdays_only: bool,
	pub color: u8,
}

/// The clock as the dock shows it.
#[derive(Debug, Default)]
pub struct DockView {
	/// Whether the full popup is open.
	pub popup: bool,
	/// Whether the pointer is on the dock's button.
	pub hovered: bool,
	/// Whether the pointer is on the condensed view.
	pub card_hovered: bool,
	/// When the condensed view goes, now that the pointer has left.
	pub hide_at: Option<Instant>,
}

/// Everything the clock keeps, and the state of its popup.
#[derive(Debug, Default)]
pub struct Timekeeping {
	pub library: Library,
	pub tab: Tab,
	/// The timer the dial follows.
	pub focus: Option<u64>,
	/// The world clock the dial shows; `None` for this computer's.
	pub zone: Option<u64>,
	/// Whether the world clock dial shows scheduled regions.
	pub show_schedule: bool,
	/// The expanded region for the selected world clock.
	pub window: Option<u64>,
	pub timer_draft: TimerDraft,
	pub alarm_draft: AlarmDraft,
	pub window_form: Option<WindowForm>,
	/// The city chosen to be added.
	pub city: Option<String>,
	pub dock: DockView,
	/// Where the clock is written. `None` for a state built by hand in a
	/// test, which keeps it in memory.
	path: Option<PathBuf>,
	dirty: bool,
	saving: usize,
	/// The finished timers this process has dealt with, by id and the moment
	/// they finished.
	rung: HashSet<(u64, i64)>,
}

impl Timekeeping {
	/// Reads what an earlier run left in the database, and writes there from
	/// now on. Called at boot only.
	pub fn keep_in(&mut self, path: Option<PathBuf>) {
		if let Some(path) = &path {
			match model::read(path) {
				Ok(library) => self.library = library,
				Err(error) => log::warn!("the saved clock could not be read, ignoring it: {error}"),
			}
		}
		self.path = path;
		// Timers that finished before this run are not rung again here.
		let now = crate::clock::utc_now();
		for timer in &self.library.timers {
			if let Some(end) = timer.ends_at().filter(|end| now - *end > MISSED_GRACE) {
				self.rung.insert((timer.id, end.timestamp_millis()));
			}
		}
	}

	pub fn path(&self) -> Option<&Path> {
		self.path.as_deref()
	}

	pub fn accepts_shared(&self) -> bool {
		!self.dirty && self.saving == 0
	}

	/// Takes in what another process wrote.
	pub fn adopt_shared(&mut self, library: Library) {
		self.library = library;
		self.zone = self.zone.filter(|&id| self.library.zone(id).is_some());
		if self.selected_window().is_none() {
			self.window = None;
		}
		if self
			.window_form
			.as_ref()
			.is_some_and(|form| self.library.zone(form.zone).is_none())
		{
			self.window_form = None;
		}
	}

	/// The timer the dial follows: the chosen one, else the first running,
	/// else the first.
	pub fn focused_timer(&self) -> Option<&Timer> {
		let timers = &self.library.timers;
		self.focus
			.and_then(|id| self.library.timer(id))
			.or_else(|| timers.iter().find(|timer| timer.running()))
			.or_else(|| timers.first())
	}

	pub fn selected_window(&self) -> Option<(&Zone, &Window)> {
		let zone = self.library.zone(self.zone?)?;
		Some((zone, zone.window(self.window?)?))
	}

	/// Whether a timer has finished and is waiting to be stopped.
	pub fn timer_finished(&self, now: DateTime<Utc>) -> bool {
		self.library.timers.iter().any(|timer| timer.is_done(now))
	}

	/// Whether the condensed view is up in the dock.
	pub fn condensed(&self, ringing: bool) -> bool {
		!self.dock.popup
			&& (self.dock.hovered
				|| self.dock.card_hovered
				|| self.dock.hide_at.is_some()
				|| self.library.pinned
				|| ringing)
	}
}

/// Whether anything rings: a finished timer, or an alarm that went off.
pub fn ringing(state: &State) -> bool {
	state.alarm_active || state.timekeeping.timer_finished(crate::clock::utc_now())
}

/// Whether anything is going on: something counting, or an alarm set.
pub fn active(state: &State) -> bool {
	state.timekeeping.library.counting() || !state.alarms.is_empty() || ringing(state)
}

/// The alarm being edited, or the next one due.
pub fn focused_alarm(state: &State, now: DateTime<chrono::Local>) -> Option<&crate::alarms::Alarm> {
	state
		.alarms
		.editor
		.as_ref()
		.and_then(|editor| state.alarms.get(editor.id))
		.or_else(|| {
			state
				.alarms
				.items()
				.iter()
				.filter(|alarm| alarm.at > now)
				.min_by_key(|alarm| alarm.at)
		})
}

/// Whether the clock is on screen in this process.
pub fn showing(state: &State) -> bool {
	if state.task_creation_window {
		state.timekeeping.dock.popup || state.timekeeping.condensed(ringing(state))
	} else {
		state.popup == Some(Popup::Clock)
	}
}

/// How often the clock wants a tick, if at all: often enough for the
/// stopwatch's tenths while it is on screen and counting, once a second while
/// something can finish or a countdown shows.
pub fn tick_every(state: &State) -> Option<Duration> {
	let library = &state.timekeeping.library;
	let on_screen = showing(state);
	if on_screen && library.stopwatch.running() {
		Some(Duration::from_millis(100))
	} else if !library.timers.is_empty() || library.stopwatch.running() || on_screen {
		Some(Duration::from_secs(1))
	} else {
		None
	}
}

pub fn needs_flush(state: &State) -> bool {
	state.timekeeping.dirty
}

/// One change to the clock.
#[derive(Debug, Clone)]
pub enum Action {
	Tab(Tab),
	StopwatchToggle,
	StopwatchLap,
	StopwatchReset,
	/// Starts a timer this many minutes long.
	Preset(u32),
	/// Starts a timer as long as the draft says.
	Start,
	Draft(u32, u32, u32),
	DraftUnit(Unit),
	DraftLabel(String),
	TimerToggle(u64),
	/// A minute more, or a minute again once it has finished.
	TimerMore(u64),
	TimerRemove(u64),
	/// Shows the timer on the dial.
	TimerFocus(u64),
	AlarmTime(u32, u32),
	AlarmUnit(Unit),
	AlarmLabel(String),
	/// Sets an alarm at the draft's time.
	AlarmSet,
	/// Sets an alarm this many minutes from now.
	AlarmIn(i64),
	/// Puts the popup away and lets the day view place an alarm.
	PickOnTimeline,
	/// Opens an alarm's editor.
	EditAlarm(u64),
	DeleteAlarm(u64),
	/// Stops whatever is ringing.
	StopRinging,
	/// Shows a world clock on the dial, or this computer's with `None`.
	ZoneShown(Option<u64>),
	ShowSchedule(bool),
	City(String),
	AddCity,
	RemoveZone(u64),
	/// Shows the world clock's hours beside the day view's, or stops.
	Gutter(u64),
	/// Expands or collapses a region in the world clock.
	WindowShown(u64, u64),
	WindowNew(u64),
	WindowEdit(u64, u64),
	WindowDelete(u64, u64),
	WindowField(WindowField),
	WindowSave,
	WindowCancel,
	/// Toggles whether the dock's clock stays visible.
	TogglePin,
	/// Shrinks the dock's popup back to the condensed view.
	Shrink,
	/// Opens the dock's popup, on a tool if one is given.
	Expand(Option<Tab>),
	/// Closes the dock's popup.
	Close,
	/// The pointer came onto the condensed view, or left it.
	CardHovered(bool),
	Tick,
	Flush,
	Saved(Result<(), String>),
}

/// One field of the time window form.
#[derive(Debug, Clone)]
pub enum WindowField {
	Label(String),
	Description(String),
	Start(String),
	End(String),
	WeekdaysOnly(bool),
	Color(u8),
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let now = crate::clock::utc_now();
	let clock = &mut state.timekeeping;
	match action {
		Action::Tab(tab) => {
			clock.tab = tab;
			if tab != Tab::World {
				clock.window_form = None;
			}
			Task::none()
		}
		Action::StopwatchToggle => {
			clock.library.stopwatch.toggle(now);
			save(state)
		}
		Action::StopwatchLap => {
			clock.library.stopwatch.lap(now);
			save(state)
		}
		Action::StopwatchReset => {
			clock.library.stopwatch.reset();
			save(state)
		}
		Action::Preset(minutes) => {
			if clock.tab == Tab::Stopwatch {
				clock.tab = Tab::Timer;
			}
			start(state, i64::from(minutes) * 60_000)
		}
		Action::Start => {
			let ms = clock.timer_draft.ms();
			start(state, ms)
		}
		Action::Draft(hours, minutes, seconds) => {
			let draft = &mut clock.timer_draft;
			(draft.hours, draft.minutes, draft.seconds) = (hours % 24, minutes % 60, seconds % 60);
			Task::none()
		}
		Action::DraftUnit(unit) => {
			clock.timer_draft.unit = unit;
			Task::none()
		}
		Action::DraftLabel(label) => {
			clock.timer_draft.label = label;
			Task::none()
		}
		Action::TimerToggle(id) => timer(state, id, |timer| timer.toggle(now)),
		Action::TimerMore(id) => timer(state, id, |timer| timer.extend(60_000, now)),
		Action::TimerRemove(id) => {
			clock.library.timers.retain(|timer| timer.id != id);
			if clock.focus == Some(id) {
				clock.focus = None;
			}
			save(state)
		}
		Action::TimerFocus(id) => {
			clock.focus = Some(id);
			Task::none()
		}
		Action::AlarmTime(hour, minute) => {
			clock.alarm_draft.time = Some((hour % 24, minute % 60));
			Task::none()
		}
		Action::AlarmUnit(unit) => {
			clock.alarm_draft.unit = unit;
			Task::none()
		}
		Action::AlarmLabel(label) => {
			clock.alarm_draft.label = label;
			Task::none()
		}
		Action::AlarmSet => {
			let local = crate::clock::now();
			let (hour, minute) = clock.alarm_draft.time(local);
			let Some(time) = chrono::NaiveTime::from_hms_opt(hour, minute, 0) else {
				return Task::none();
			};
			// Today if that time is still to come, otherwise tomorrow.
			let today = zenosyne_core::alarms::local_at(local.date_naive(), time);
			let at = match today {
				Some(at) if crate::alarms::can_set(local, at) => Some(at),
				_ => local
					.date_naive()
					.succ_opt()
					.and_then(|day| zenosyne_core::alarms::local_at(day, time)),
			};
			let Some(at) = at else {
				return Task::none();
			};
			let label = std::mem::take(&mut clock.alarm_draft.label);
			clock.alarm_draft.time = None;
			crate::alarms::set(state, at, label.trim().to_owned())
		}
		Action::AlarmIn(minutes) => {
			let at =
				crate::alarms::minute_of(crate::clock::now()) + chrono::Duration::minutes(minutes);
			let label = std::mem::take(&mut clock.alarm_draft.label);
			crate::alarms::set(state, at, label.trim().to_owned())
		}
		Action::PickOnTimeline => {
			state.close_popup(Popup::Clock);
			// Alarms are placed on the day view's grid.
			let screen = if state.screen == Screen::Calendar && !state.range_view_active() {
				Task::none()
			} else {
				Task::done(Message::Navigation(NavigationMessage::ScreenSelected(
					Screen::Calendar,
				)))
			};
			let mode = if state.alarms.mode {
				Task::none()
			} else {
				Task::done(Message::Alarms(crate::alarms::Action::ModeToggled))
			};
			screen.chain(mode)
		}
		Action::EditAlarm(id) => crate::alarms::update(state, crate::alarms::Action::Open(id)),
		Action::DeleteAlarm(id) => crate::alarms::update(state, crate::alarms::Action::Delete(id)),
		Action::StopRinging => {
			let finished = clock.timer_finished(now);
			clock.library.timers.retain(|timer| !timer.is_done(now));
			// A timer's sound and flash are silenced the way an alarm's are.
			let dismiss = if state.alarm_active {
				Task::done(Message::System(SystemMessage::Dismiss))
			} else {
				Task::none()
			};
			if finished {
				Task::batch([save(state), dismiss])
			} else {
				dismiss
			}
		}
		Action::ZoneShown(zone) => {
			if clock.window_form.as_ref().map(|form| form.zone) != zone {
				clock.window_form = None;
			}
			clock.zone = zone;
			clock.window = None;
			Task::none()
		}
		Action::ShowSchedule(show) => {
			clock.show_schedule = show;
			Task::none()
		}
		Action::City(city) => {
			clock.city = Some(city);
			Task::none()
		}
		Action::AddCity => {
			let Some(&(city, tz)) = clock
				.city
				.as_deref()
				.and_then(|chosen| model::CITIES.iter().find(|(city, _)| *city == chosen))
			else {
				return Task::none();
			};
			if clock.library.zones.iter().any(|zone| zone.tz == tz) {
				return Task::none();
			}
			let zone = Zone::new(city, tz);
			clock.zone = Some(zone.id);
			clock.window = None;
			clock.library.zones.push(zone);
			clock.city = None;
			save(state)
		}
		Action::RemoveZone(id) => {
			clock.library.zones.retain(|zone| zone.id != id);
			if clock.zone == Some(id) {
				clock.zone = None;
				clock.window = None;
			}
			if clock.library.gutter_zone == Some(id) {
				clock.library.gutter_zone = None;
			}
			if clock
				.window_form
				.as_ref()
				.is_some_and(|form| form.zone == id)
			{
				clock.window_form = None;
			}
			save(state)
		}
		Action::Gutter(id) => {
			let gutter = &mut clock.library.gutter_zone;
			*gutter = (*gutter != Some(id)).then_some(id);
			save(state)
		}
		Action::WindowShown(zone, id) => {
			if clock
				.library
				.zone(zone)
				.and_then(|zone| zone.window(id))
				.is_none()
			{
				return Task::none();
			}
			let collapse = clock.zone == Some(zone) && clock.window == Some(id);
			clock.zone = Some(zone);
			clock.window =
				(!collapse || (state.task_creation_window && !clock.dock.popup)).then_some(id);
			if state.task_creation_window && !clock.dock.popup {
				update(state, Action::Expand(Some(Tab::World)))
			} else {
				Task::none()
			}
		}
		Action::WindowNew(zone) => {
			let used = clock
				.library
				.zone(zone)
				.map_or(0, |zone| zone.windows.len());
			clock.zone = Some(zone);
			clock.window = None;
			clock.window_form = Some(WindowForm {
				zone,
				id: None,
				label: String::new(),
				description: String::new(),
				start: "09:00".to_owned(),
				end: "17:00".to_owned(),
				weekdays_only: false,
				color: (used % model::WINDOW_COLORS.len()) as u8,
			});
			Task::none()
		}
		Action::WindowEdit(zone, id) => {
			let Some(window) = clock.library.zone(zone).and_then(|zone| zone.window(id)) else {
				return Task::none();
			};
			clock.window_form = Some(WindowForm {
				zone,
				id: Some(id),
				label: window.label.clone(),
				description: window.description.clone(),
				start: hm(window.start_min),
				end: hm(window.end_min),
				weekdays_only: window.weekdays_only,
				color: window.color,
			});
			Task::none()
		}
		Action::WindowDelete(zone, id) => {
			if let Some(zone) = clock.library.zone_mut(zone) {
				zone.windows.retain(|window| window.id != id);
			}
			if clock.window_form.as_ref().and_then(|form| form.id) == Some(id) {
				clock.window_form = None;
			}
			if clock.window == Some(id) {
				clock.window = None;
			}
			save(state)
		}
		Action::WindowField(field) => {
			if let Some(form) = clock.window_form.as_mut() {
				match field {
					WindowField::Label(label) => form.label = label,
					WindowField::Description(text) => form.description = text,
					WindowField::Start(time) => form.start = time,
					WindowField::End(time) => form.end = time,
					WindowField::WeekdaysOnly(only) => form.weekdays_only = only,
					WindowField::Color(color) => form.color = color,
				}
			}
			Task::none()
		}
		Action::WindowSave => {
			let Some(form) = clock.window_form.take() else {
				return Task::none();
			};
			let (Some(start), Some(end)) = (minutes_of(&form.start), minutes_of(&form.end)) else {
				clock.window_form = Some(form);
				return Task::none();
			};
			let Some(zone) = clock.library.zone_mut(form.zone) else {
				return Task::none();
			};
			let label = match form.label.trim() {
				"" => "Window".to_owned(),
				label => label.to_owned(),
			};
			let window = Window {
				id: form.id.unwrap_or_else(model::new_id),
				label,
				description: form.description.trim().to_owned(),
				start_min: start,
				end_min: end,
				weekdays_only: form.weekdays_only,
				color: form.color,
			};
			match zone.windows.iter_mut().find(|old| old.id == window.id) {
				Some(old) => *old = window,
				None => zone.windows.push(window),
			}
			save(state)
		}
		Action::WindowCancel => {
			clock.window_form = None;
			Task::none()
		}
		Action::TogglePin => {
			clock.library.pinned = !clock.library.pinned;
			save(state)
		}
		Action::Shrink => {
			clock.dock.popup = false;
			clock.window_form = None;
			// Give the pointer time to reach the smaller card.
			clock.dock.hide_at = Some(Instant::now() + SHRINK_GRACE);
			Task::none()
		}
		Action::Expand(tab) => {
			clock.dock.popup = true;
			clock.dock.card_hovered = false;
			clock.dock.hide_at = None;
			if let Some(tab) = tab {
				clock.tab = tab;
			}
			Task::none()
		}
		Action::Close => {
			clock.dock.popup = false;
			clock.window_form = None;
			Task::none()
		}
		Action::CardHovered(on) => {
			if !clock.dock.popup {
				clock.dock.card_hovered = on;
				clock.dock.hide_at = (!on).then(|| Instant::now() + HOVER_GRACE);
			}
			Task::none()
		}
		Action::Tick => {
			expire_hover(state, Instant::now());
			ring_finished(state)
		}
		Action::Flush => {
			if state.timekeeping.dirty {
				save(state)
			} else {
				Task::none()
			}
		}
		Action::Saved(result) => {
			let clock = &mut state.timekeeping;
			clock.saving = clock.saving.saturating_sub(1);
			if let Err(error) = result {
				clock.dirty = true;
				log::warn!("could not save the clock: {error}");
				return Task::none();
			}
			if clock.dirty {
				save(state)
			} else {
				Task::none()
			}
		}
	}
}

/// The dock's button was hovered, or the pointer left it.
pub fn button_hovered(state: &mut State, on: bool) {
	let dock = &mut state.timekeeping.dock;
	dock.hovered = on;
	if !dock.popup {
		dock.hide_at = (!on).then(|| Instant::now() + HOVER_GRACE);
	}
}

/// Puts the condensed view away once the pointer has been gone long enough.
pub fn expire_hover(state: &mut State, now: Instant) {
	let dock = &mut state.timekeeping.dock;
	if dock.hide_at.is_some_and(|at| now >= at) {
		dock.hide_at = None;
	}
}

/// Starts a timer `ms` long with the draft's label, and follows it.
fn start(state: &mut State, ms: i64) -> Task<Message> {
	if ms <= 0 {
		return Task::none();
	}
	let clock = &mut state.timekeeping;
	let label = std::mem::take(&mut clock.timer_draft.label);
	let timer = Timer::new(ms, label.trim(), crate::clock::utc_now());
	clock.focus = Some(timer.id);
	clock.library.timers.push(timer);
	save(state)
}

fn timer(state: &mut State, id: u64, change: impl FnOnce(&mut Timer)) -> Task<Message> {
	let Some(timer) = state.timekeeping.library.timer_mut(id) else {
		return Task::none();
	};
	change(timer);
	save(state)
}

/// Rings every timer that has just finished, once, in whichever process gets
/// there first.
fn ring_finished(state: &mut State) -> Task<Message> {
	let now = crate::clock::utc_now();
	let mut due = Vec::new();
	for timer in &state.timekeeping.library.timers {
		let Some(end) = timer.ends_at().filter(|_| timer.is_done(now)) else {
			continue;
		};
		let key = (timer.id, end.timestamp_millis());
		if !state.timekeeping.rung.insert(key) || now - end > MISSED_GRACE {
			continue;
		}
		if claim(&format!("timer-{}-{}", key.0, key.1)) {
			due.push(timer.clone());
		}
	}
	let tasks: Vec<_> = due
		.iter()
		.map(|timer| {
			let profile = firing_profile(state, timer);
			app::fire(state, &profile)
		})
		.collect();
	Task::batch(tasks)
}

/// What a finished timer does: whatever alarms do by default, announced as
/// the timer.
fn firing_profile(state: &State, timer: &Timer) -> crate::config::AlarmProfile {
	let mut profile = state.config.alarm.clone();
	profile.notification.summary = match timer.label.trim() {
		"" => "Timer".to_owned(),
		label => label.to_owned(),
	};
	profile.notification.body = format!("Time's up ({})", model::timer_label(timer.duration_ms));
	profile
}

/// Claims the right to ring `what` among this user's Zenosyne processes.
/// Only the first to ask gets it.
pub(crate) fn claim(what: &str) -> bool {
	if zenosyne_core::config::isolated() {
		return true;
	}
	let directory = crate::ipc::path("zenosyne-rung");
	if let Err(error) = std::fs::create_dir_all(&directory) {
		log::warn!("could not claim {what}, ringing anyway: {error}");
		return true;
	}
	match std::fs::OpenOptions::new()
		.write(true)
		.create_new(true)
		.open(directory.join(what))
	{
		Ok(_) => true,
		Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => false,
		Err(error) => {
			log::warn!("could not claim {what}, ringing anyway: {error}");
			true
		}
	}
}

/// Writes the clock on a worker thread.
fn save(state: &mut State) -> Task<Message> {
	let clock = &mut state.timekeeping;
	if clock.saving > 0 {
		clock.dirty = true;
		return Task::none();
	}
	clock.dirty = false;
	let Some(path) = clock.path.clone() else {
		return Task::none();
	};
	let library = clock.library.clone();
	clock.saving += 1;
	blocking::run(move || model::write(&path, &library).map_err(|error| error.to_string()))
		.map(|result| Message::Timekeeping(Action::Saved(result)))
}

fn hm(minutes: u16) -> String {
	format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

fn minutes_of(text: &str) -> Option<u16> {
	use chrono::Timelike;
	let time = zenosyne_core::alarms::parse_time(text)?;
	Some((time.hour() * 60 + time.minute()) as u16)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn run(state: &mut State, action: Action) {
		let _ = update(state, action);
	}

	#[test]
	fn a_preset_starts_a_timer_with_the_drafts_label_and_follows_it() {
		let mut state = State::blank();
		run(&mut state, Action::DraftLabel(" Tea ".into()));
		run(&mut state, Action::Preset(5));
		let clock = &state.timekeeping;
		assert_eq!(clock.library.timers.len(), 1);
		let timer = &clock.library.timers[0];
		assert_eq!((timer.label.as_str(), timer.duration_ms), ("Tea", 300_000));
		assert_eq!(clock.focused_timer().map(|t| t.id), Some(timer.id));
		assert!(clock.timer_draft.label.is_empty());
	}

	#[test]
	fn the_draft_starts_a_timer_with_seconds() {
		let mut state = State::blank();
		run(&mut state, Action::Draft(1, 2, 3));
		run(&mut state, Action::Start);
		assert_eq!(state.timekeeping.library.timers[0].duration_ms, 3_723_000);
		// Nothing to count down from starts nothing.
		run(&mut state, Action::Draft(0, 0, 0));
		run(&mut state, Action::Start);
		assert_eq!(state.timekeeping.library.timers.len(), 1);
	}

	#[test]
	fn stopping_takes_finished_timers_away_and_keeps_the_rest() {
		let mut state = State::blank();
		let earlier = crate::clock::utc_now() - chrono::Duration::minutes(10);
		let done = Timer::new(60_000, "Done", earlier);
		let going = Timer::new(3_600_000, "Going", crate::clock::utc_now());
		state.timekeeping.library.timers = vec![done, going];
		assert!(ringing(&state));
		run(&mut state, Action::StopRinging);
		let labels: Vec<_> = state
			.timekeeping
			.library
			.timers
			.iter()
			.map(|timer| timer.label.as_str())
			.collect();
		assert_eq!(labels, ["Going"]);
		assert!(!ringing(&state));
	}

	#[test]
	fn a_window_is_saved_on_the_city_it_was_opened_for() {
		let mut state = State::blank();
		let zone = Zone::new("Beijing", "Asia/Shanghai");
		let id = zone.id;
		state.timekeeping.library.zones.push(zone);
		run(&mut state, Action::WindowNew(id));
		run(
			&mut state,
			Action::WindowField(WindowField::Label("DeepSeek peak".into())),
		);
		run(
			&mut state,
			Action::WindowField(WindowField::Start("08:30".into())),
		);
		run(
			&mut state,
			Action::WindowField(WindowField::End("00:30".into())),
		);
		run(&mut state, Action::WindowSave);
		let windows = &state.timekeeping.library.zones[0].windows;
		assert_eq!(windows.len(), 1);
		assert_eq!(
			(
				windows[0].label.as_str(),
				windows[0].start_min,
				windows[0].end_min
			),
			("DeepSeek peak", 510, 30)
		);
		assert!(state.timekeeping.window_form.is_none());
		// Editing changes the same window.
		let window = windows[0].id;
		run(&mut state, Action::WindowEdit(id, window));
		run(
			&mut state,
			Action::WindowField(WindowField::End("01:00".into())),
		);
		run(&mut state, Action::WindowSave);
		let windows = &state.timekeeping.library.zones[0].windows;
		assert_eq!((windows.len(), windows[0].end_min), (1, 60));
	}

	#[test]
	fn cities_are_added_once() {
		let mut state = State::blank();
		run(&mut state, Action::City("Tokyo".into()));
		run(&mut state, Action::AddCity);
		run(&mut state, Action::City("Tokyo".into()));
		run(&mut state, Action::AddCity);
		let zones = &state.timekeeping.library.zones;
		assert_eq!(zones.len(), 1);
		assert_eq!(state.timekeeping.zone, Some(zones[0].id));
	}

	#[test]
	fn the_condensed_view_waits_for_the_pointer_before_going() {
		let mut state = State::blank();
		state.task_creation_window = true;
		button_hovered(&mut state, true);
		assert!(showing(&state));
		button_hovered(&mut state, false);
		let left = state.timekeeping.dock.hide_at.unwrap();
		// The pointer reached the card in time.
		run(&mut state, Action::CardHovered(true));
		expire_hover(&mut state, left + Duration::from_secs(5));
		assert!(showing(&state));
		run(&mut state, Action::CardHovered(false));
		expire_hover(&mut state, Instant::now() + Duration::from_secs(5));
		assert!(!showing(&state));
		// Pinned, it stays.
		run(&mut state, Action::TogglePin);
		assert!(showing(&state));
	}

	#[test]
	fn shrinking_the_popup_leaves_the_condensed_view_up_for_a_moment() {
		let mut state = State::blank();
		state.task_creation_window = true;
		button_hovered(&mut state, true);
		button_hovered(&mut state, false);
		run(&mut state, Action::CardHovered(true));
		run(&mut state, Action::Expand(None));
		assert!(state.timekeeping.dock.popup);
		assert!(!state.timekeeping.condensed(true));
		run(&mut state, Action::Shrink);
		assert!(!state.timekeeping.dock.popup);
		assert!(state.timekeeping.condensed(false));
		expire_hover(&mut state, Instant::now() + SHRINK_GRACE * 2);
		assert!(!state.timekeeping.condensed(false));
	}

	#[test]
	fn an_alarm_for_a_time_that_has_passed_is_set_for_tomorrow() {
		// Half an hour after midnight on the fall-back day in Los Angeles.
		let _clock = crate::clock::freeze("2026-11-01T07:30:00Z".parse().unwrap());
		let mut state = State::blank();
		let now = crate::clock::now();
		use chrono::Timelike;
		let (hour, minute) = (now.hour(), now.minute().saturating_sub(1));
		run(&mut state, Action::AlarmTime(hour, minute));
		run(&mut state, Action::AlarmLabel("Wake".into()));
		run(&mut state, Action::AlarmSet);
		let alarm = &state.alarms.items()[0];
		let tomorrow = now.date_naive().succ_opt().unwrap();
		assert_eq!(alarm.at.date_naive(), tomorrow);
		assert_eq!((alarm.at.hour(), alarm.at.minute()), (hour, minute));
		assert_eq!(alarm.label, "Wake");
	}
}

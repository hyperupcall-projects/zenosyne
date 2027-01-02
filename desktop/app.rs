//! State, messages and the update loop.

use crate::calendar::time_format::TimeFormat;
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use anyhow::Result as AnyhowResult;

use crate::editor;
use iced::keyboard::{self, Key};
#[cfg(test)]
use iced::widget::text_editor;
use iced::{Element, Size, Subscription, Task, Theme, window};

use chrono::{DateTime, Local};

use crate::audio::{self, Audio, Pcm};
use crate::calendar::{self, Connection, SyncState};
use crate::config::{self, Config};
use crate::theme::Catalog;
use crate::{alarm, alarms, blocking, notify, panel, theme, timeblocking, ui};

pub(crate) mod errors;
mod on_calendar;
mod on_event;
mod on_event_draft;
mod on_event_edit;
pub(crate) use on_event::write_event_time;
pub(crate) use on_event_edit::open_zoom_setup;
mod on_navigation;
mod on_notepad;
mod on_selection;
pub use on_selection::{SelectMode, Selection};
mod on_settings;
mod on_system;
pub(crate) use on_system::move_panel;
mod keys;
mod messages;
mod on_task;
mod pane_resize;
mod refresh;
mod startup;

pub(crate) use keys::*;
pub use messages::*;
pub use pane_resize::{Pane, PaneResize, ResizeEdge};
pub(crate) use refresh::*;
pub use startup::*;
#[cfg(test)]
mod tests;

/// The smallest window we are willing to be asked to draw.
///
/// The compact layout is built for 200px; this leaves a little room below
/// that rather than letting a tiling compositor squeeze it into nonsense.
pub const MIN_SIZE: Size = Size::new(180.0, 240.0);

/// How often the flash overlay redraws while it is animating.
///
/// This is a timer rather than `window::frames` because iced only redraws
/// when something changes, so an animation has to keep producing messages to
/// stay in motion. It only runs for the second or two the flash is up.
const FLASH_FRAME: Duration = Duration::from_millis(33);

/// How often the settings pane refreshes the audio status note, so that
/// "PipeWire unavailable" appears without needing a mouse wiggle.
const STATUS_POLL: Duration = Duration::from_millis(500);

/// How often the current-time needle is redrawn on the calendar.
const NEEDLE_TICK: Duration = Duration::from_secs(15);

/// Which span of time the Calendar screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarView {
	#[default]
	Day,
	Week,
	TwoWeek,
	Month,
	Schedule,
}

/// The sidebar shown beside a planning overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanTab {
	Schedule,
	Overdue,
	Inbox,
	Today,
	Backlog,
}

/// The two month pickers: the day panel's and the range overview's. Each opens,
/// steps and picks on its own, so using one leaves the other where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonthPicker {
	Panel,
	Overview,
}

/// The multi-line text fields of the event, task and habit forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormField {
	EventEdit,
	TaskDescription,
	HabitNotes,
}

/// One editor per [`FormField`]. Each keeps its cursor and selection between
/// redraws, while the form's draft holds the saved copy of the text.
pub struct FormEditors {
	pub event_edit: editor::Content,
	pub task_edit: editor::Content,
	pub habit_notes: editor::Content,
	ids: [Option<String>; 3],
}

impl FormEditors {
	fn new() -> Self {
		Self {
			event_edit: editor::Content::new(),
			task_edit: editor::Content::new(),
			habit_notes: editor::Content::new(),
			ids: Default::default(),
		}
	}

	fn get_mut(&mut self, field: FormField) -> &mut editor::Content {
		match field {
			FormField::EventEdit => &mut self.event_edit,
			FormField::TaskDescription => &mut self.task_edit,
			FormField::HabitNotes => &mut self.habit_notes,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
	Calendar,
	/// Incomplete tasks whose scheduled time or deadline has passed.
	Overdue,
	/// Tasks that have not been triaged yet.
	Inbox,
	/// Incomplete tasks dated today that still need a time slot.
	Today,
	/// Tasks that have been triaged but not yet scheduled.
	Triaged,
	Backlog,
	/// Guided rituals to plan, refresh and reflect on the day, week and month.
	Routines,
	Life,
	/// The places events happen at, and the trips between them.
	Travel,
	/// Recurring events on the Zenosyne calendar: habits and their rules.
	Habits,
	/// Strength training placeholder screen.
	Strength,
	/// Flow and mobility placeholder screen.
	Flow,
	/// Pages of charts put together from any numbers the app records.
	Dashboards,
	/// The series of numbers objectives, habits and dashboards go by.
	Measurements,
	/// The notepad: a page of free text kept between sessions.
	Notepad,
	/// One brain dump page per day, with search across all of them.
	BrainDump,
	/// Markdown documents stored locally, whose metadata is synced.
	Notes,
	/// The user's weight, height, birthday and gender.
	Me,
	/// Contacts from every signed-in Google account, and their directories.
	People,
	/// The app's name, version, author and source code.
	About,
	Settings,
}

impl Screen {
	pub(crate) fn is_task_list(self) -> bool {
		matches!(
			self,
			Self::Overdue | Self::Inbox | Self::Today | Self::Triaged | Self::Backlog
		)
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutField {
	CalendarWidth,
	CalendarWeekWidth,
	CalendarMonthWidth,
	TimeBlockWidth,
	DetailWidth,
	ScreenMargin,
	BorderRadius,
	DockBorderRadius,
	PanelBorderRadius,
	DockWidth,
	DockLeftMargin,
	DockRightMargin,
	BorderWidth,
	FadeDuration,
}

impl LayoutField {
	pub fn value(self, state: &State) -> f32 {
		match self {
			Self::CalendarWidth => state.calendar_width(),
			Self::CalendarWeekWidth => state
				.config
				.views
				.calendar_week_width(ui::calendar::weekly_view_width(&state.config.calendar)),
			Self::CalendarMonthWidth => state.config.views.calendar_month_width(),
			Self::TimeBlockWidth => state.config.views.time_block_width(),
			Self::DetailWidth => state.config.views.detail_width(),
			Self::ScreenMargin => state.config.views.margin(),
			Self::BorderRadius => state.config.views.border_radius(),
			Self::DockBorderRadius => state.config.views.dock_border_radius(),
			Self::PanelBorderRadius => state.config.views.panel_border_radius(),
			Self::DockWidth => state.config.views.dock_width(),
			Self::DockLeftMargin => state.config.views.dock_left_margin(),
			Self::DockRightMargin => state.config.views.dock_right_margin(),
			Self::BorderWidth => state.config.views.border_width(),
			Self::FadeDuration => state.config.views.fade_duration_ms() as f32,
		}
	}

	pub fn bounds(self) -> (f32, f32) {
		match self {
			Self::ScreenMargin => (0.0, config::ViewSettings::MAX_MARGIN),
			Self::BorderRadius | Self::DockBorderRadius | Self::PanelBorderRadius => {
				(0.0, config::ViewSettings::MAX_BORDER_RADIUS)
			}
			Self::DockWidth => (
				config::ViewSettings::MIN_DOCK_WIDTH,
				config::ViewSettings::MAX_DOCK_WIDTH,
			),
			Self::DockLeftMargin | Self::DockRightMargin => {
				(0.0, config::ViewSettings::MAX_DOCK_MARGIN)
			}
			Self::BorderWidth => (0.0, config::ViewSettings::MAX_BORDER_WIDTH),
			Self::FadeDuration => (0.0, config::ViewSettings::MAX_FADE_DURATION_MS as f32),
			_ => (
				config::ViewSettings::MIN_WIDTH,
				config::ViewSettings::MAX_WIDTH,
			),
		}
	}

	pub fn changed(self, value: f32) -> Message {
		match self {
			Self::CalendarWidth => Message::Settings(SettingsMessage::CalendarWidthChanged(value)),
			Self::CalendarWeekWidth => {
				Message::Settings(SettingsMessage::CalendarWeekWidthChanged(value))
			}
			Self::CalendarMonthWidth => {
				Message::Settings(SettingsMessage::CalendarMonthWidthChanged(value))
			}
			Self::TimeBlockWidth => {
				Message::Settings(SettingsMessage::TimeBlockWidthChanged(value))
			}
			Self::DetailWidth => Message::Settings(SettingsMessage::DetailWidthChanged(value)),
			Self::ScreenMargin => Message::Settings(SettingsMessage::ScreenMarginChanged(value)),
			Self::BorderRadius => Message::Settings(SettingsMessage::BorderRadiusChanged(value)),
			Self::DockBorderRadius => {
				Message::Settings(SettingsMessage::DockBorderRadiusChanged(value))
			}
			Self::PanelBorderRadius => {
				Message::Settings(SettingsMessage::PanelBorderRadiusChanged(value))
			}
			Self::DockWidth => Message::Settings(SettingsMessage::DockWidthChanged(value)),
			Self::DockLeftMargin => {
				Message::Settings(SettingsMessage::DockLeftMarginChanged(value))
			}
			Self::DockRightMargin => {
				Message::Settings(SettingsMessage::DockRightMarginChanged(value))
			}
			Self::BorderWidth => Message::Settings(SettingsMessage::BorderWidthChanged(value)),
			Self::FadeDuration => Message::Settings(SettingsMessage::FadeDurationChanged(value)),
		}
	}
}

/// A flash overlay that is currently on screen.
pub struct Flash {
	pub window: window::Id,
	pub started: Instant,
	pub settings: config::Flash,
}

/// Geometry for the side panel; absent for a task popover.
pub struct Sidebar {
	/// Width the panel is pinned to, in logical pixels.
	pub width: f32,
	/// Which edge it is anchored to.
	pub side: panel::Side,
}

/// The state of one action's row in the shortcut settings.
#[derive(Debug, Default)]
pub struct ShortcutEditor {
	/// What has been typed into the "add" box.
	pub input: String,
	/// A change is being applied.
	pub busy: bool,
	/// How the last change went.
	pub result: Option<Result<String, String>>,
}

/// A command sent from the shortcut daemon to the panel process over its IPC
/// socket, telling it to show or hide its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelCommand {
	Show,
	Hide,
	ToggleReservation,
	/// Take the keyboard, if the window is on screen.
	Focus,
}

impl Flash {
	/// How opaque the overlay should be right now, or `None` once it is done.
	///
	/// Each pulse is a full raised-cosine fade in and out, so the flash never
	/// snaps on or off.
	pub fn alpha(&self, now: Instant) -> Option<f32> {
		let elapsed = now.saturating_duration_since(self.started);

		if elapsed >= self.settings.total_duration() {
			return None;
		}

		let period = self.settings.pulse_period().as_secs_f32();
		let phase = (elapsed.as_secs_f32() % period) / period;
		let envelope = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();

		Some(envelope * self.settings.peak())
	}
}

/// A popup that closes when another one opens. At most one is ever showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popup {
	PaneActions(PaneMenu),
	/// The Plan menu under the left-hand navigation group.
	ViewMenu,
	/// The More menu under the right-hand navigation group.
	MoreMenu,
	/// Every app, or those without a button in the footer.
	AppDrawer(zenosyne_core::app_drawer::Drawer),
	/// The circles that fan out from one of the footer's two buttons.
	QuickMenu(zenosyne_core::quick_menu::Side),
	/// The boxes over one of the footer's wide buttons.
	HoldMenu(zenosyne_core::quick_menu::Slot),
	/// The ways to add that the dock's plus opens, before any form.
	NewMenu,
	/// The ways to add from voice, text or a picture, rising from the From
	/// media button at the foot of the manual entry form.
	MediaMenu,
	/// The Calendars tab of the calendar header's View sheet.
	CalendarMenu,
	/// The Filter tab of the same sheet. The filter stays on after it closes.
	CalendarSearch,
	/// Hidden events and zoom controls in the View sheet.
	CalendarOther,
	/// The clock, beside the More menu: stopwatch, timers, alarms and world
	/// clocks.
	Clock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneMenu {
	Contact,
	Event,
	Focus,
	HabitForm,
	Map,
	TimeBlock,
	Trip,
}

impl Popup {
	/// Whether this hangs off the calendar, rather than the app's navigation.
	pub fn is_calendar(self) -> bool {
		matches!(
			self,
			Self::CalendarMenu | Self::CalendarSearch | Self::CalendarOther
		)
	}
}

/// The details of a running night, open from the sleep strip.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SleepDetails {
	/// The night, by id, so the next night does not open them by itself.
	pub id: String,
}

/// A calendar-view source being dragged to a new position in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSourceDrag {
	pub id: String,
	pub moved: bool,
}

pub struct State {
	pub picker: Option<crate::ui::controls::Picker>,
	/// The time field whose hour and minute popover is open, by its key.
	pub clock_open: Option<String>,
	/// Whether the open clock popover's dial is picking minutes, not hours.
	pub clock_minutes: bool,
	/// The popup on show, if any.
	pub popup: Option<Popup>,
	/// Background work under way, and the log of what it has done.
	pub activity: crate::activity::Activity,
	/// Local edits not yet sent by database sync, as last read.
	pub database_unsent: usize,
	/// Whether the user is actively moving or resizing the calendar draft block.
	pub draft_dragging: bool,
	/// Whether an event or time block is being dragged on a calendar grid.
	pub calendar_dragging: bool,
	/// The calendar-view source being dragged to a new order in Settings.
	pub calendar_source_drag: Option<CalendarSourceDrag>,
	/// Events picked out on the day grid with Ctrl or Shift, to move together.
	pub calendar_selection: Selection,
	/// Bumped when Escape cancels a calendar drag. The canvas clears its
	/// preview when it sees a token it has not handled yet.
	pub drag_cancel: u64,
	/// Persistent cursor and selection state for new events, event edits and habits.
	pub task_description: editor::Content,
	pub task_creation_window: bool,
	pub description_popup: Option<String>,
	pub description_editor: editor::Content,
	pub form_editors: FormEditors,
	pub config: Config,
	pub catalog: Catalog,
	/// The tone the system is using, for the high contrast follow-the-system
	/// theme. It is kept up to date by [`SystemMessage::SystemThemeMode`].
	pub system_theme: iced::theme::Mode,

	/// The clock reading used for this frame, so every widget agrees.
	pub now: Instant,

	/// Geometry for the side panel; absent for a task popover.
	/// It pins the window to its configured width and edge, and keeps the panel
	/// from writing its own geometry back over the user's saved window.
	pub sidebar: Option<Sidebar>,

	/// The alarms set on the calendar, and the state of setting them.
	pub alarms: alarms::Alarms,
	/// The stopwatch, timers and world clocks.
	pub timekeeping: crate::timekeeping::Timekeeping,
	pub reminders: crate::reminders::Reminders,
	/// What the Slack bridge was last told.
	pub slack: crate::slack::Presence,
	pub sleep_alarm_editor: Option<crate::sleep_alarms::Editor>,
	/// The running night whose details are open from the sleep strip.
	pub sleep_details: Option<SleepDetails>,

	pub screen: Screen,
	/// The checklist opens task lists independently of the planning calendar.
	pub(crate) standalone_tasks: bool,
	/// Last screen from the Agenda/Tasks pair, and its last standalone task list.
	last_agenda_or_tasks: Screen,
	last_task_list: Screen,
	pub view: CalendarView,
	/// Last period chosen for the Plan split button.
	pub plan_view: CalendarView,
	pub week_anchor: chrono::NaiveDate,
	/// The first of the day view's columns when it shows more than one day.
	/// The selected day is always one of the columns: picking a day in
	/// another column keeps them where they are, and a day outside them
	/// becomes the first. See [`State::day_dates`].
	pub day_columns_start: chrono::NaiveDate,
	pub week_hover: Option<chrono::NaiveDate>,
	pub week_scroll_x: f32,
	/// How far down the calendar grid is scrolled, and how much of it shows.
	/// A zoom with no pointer to hold still holds the middle of this instead.
	pub grid_scroll: (f32, f32),
	/// How many hours down the panel's day grid is scrolled. Another screen in
	/// the panel drops the grid, so this is where it comes back to. Counted in
	/// hours because a range view can zoom while the grid is away.
	day_scroll_hours: f32,
	/// Whether the month picker is showing over the range overview. The day
	/// panel's own picker is `calendar.month_open`.
	pub overview_month_open: bool,
	/// The first day of the month the overview's picker is showing.
	pub overview_month: chrono::NaiveDate,
	/// The day panel moved to a day outside the range in view, which a range
	/// sync would not fetch.
	pub panel_day_wanted: bool,
	/// The day whose full list is open from its "N more" in the two-week view.
	pub two_week_more: Option<chrono::NaiveDate>,
	/// Whether the day view's "N unresolved tasks" bar is open to its rows.
	pub unresolved_open: bool,
	/// What the Projects tab is in the middle of.
	pub life: crate::life::Workspace,
	/// Places, place searches and trips: the Travel tab and travel on the day view.
	pub travel: crate::travel::Workspace,
	/// The timetable picked out on the day view, and the one being edited.
	pub timetables: crate::timetables::Timetables,
	/// The Google calendar whose dialog is open over View → Calendars.
	pub calendar_dialog: Option<crate::google_calendars::Editor>,
	pub main_window: Option<window::Id>,
	pub main_size: Size,
	/// Each open window's device pixels per logical pixel.
	pub scale_factors: std::collections::HashMap<window::Id, f32>,
	/// Logical size of the monitor, when the compositor reports it.
	pub monitor_size: Option<Size>,
	/// Receiver for show/hide commands from the panel daemon, when this process
	/// is the side panel.
	pub panel_command_rx: Option<mpsc::Receiver<PanelCommand>>,
	/// Tasks added over IPC by the browser extension or the Slack app, waiting
	/// to be folded into the calendar on the UI thread.
	pub inbox_added_rx: Option<mpsc::Receiver<calendar::Event>>,
	/// Says when either of the receivers above has something, so they are
	/// read on demand rather than polled.
	pub ipc_wake: Option<IpcWake>,
	/// The panel config, kept so the window can be reopened after being closed.
	pub panel_config: Option<crate::panel::PanelConfig>,
	/// Set when the panel window is closed programmatically (to hide), so that
	/// `WindowClosed` does not exit the process.
	pub panel_expected_close: bool,
	/// Set when the panel window is closed to open it again on another
	/// monitor.
	pub panel_reopen: bool,
	/// The monitors connected, kept up to date in the side panel. Empty
	/// where they cannot be listed.
	pub monitors: Vec<crate::monitors::Monitor>,
	pub flash: Option<Flash>,
	/// True while a sound or flash is still asking to be dismissed.
	pub alarm_active: bool,

	/// What is moving on screen, and the Life tree in the navigation.
	pub motion: crate::motion::Motion,
	pub audio: Audio,
	/// The last thing that went wrong with a sound, shown in settings.
	pub audio_error: Option<String>,

	/// The "add a shortcut" boxes of the settings page, one per [`panel::Action`].
	pub shortcut_editors: [ShortcutEditor; panel::Action::ALL.len()],
	/// Whether the panel window is on screen, as the shortcut daemon sees it
	/// when it asks. Only meaningful when this process is the side panel.
	pub panel_visible: Arc<AtomicBool>,
	/// Whether the panel window, or the editor beside it, has the keyboard,
	/// for the shortcut daemon to ask. Kept by the layer-shell runtime.
	pub panel_focused: Arc<AtomicBool>,
	/// The minutes of the day the hour grid showed when it last scrolled or
	/// zoomed, for a dock set to match the panel. Read by the IPC thread.
	pub panel_day_window: Arc<std::sync::Mutex<Option<crate::dock::model::DayWindow>>>,
	/// Keep empty or incomplete numbers editable until they are submitted.
	pub view_layout_input: Option<(LayoutField, String)>,
	/// The border colour box being typed into, and the text as it
	/// currently reads.
	pub border_color_input: Option<String>,
	/// The item whose kind chip has its color dropdown open.
	pub color_menu: Option<String>,
	pub conversion_prompt: Option<(String, calendar::conversion::Conversion)>,
	pub converting_item: Option<String>,
	/// Whether the shared details editor is visible.
	pub details_pane_open: bool,
	/// Floating range view or details editor, independent of the day panel.
	pub editor_window: Option<window::Id>,
	pub(crate) editor_window_size: Size,
	/// A panel or overlay edge being dragged.
	pub(crate) pane_resize: Option<PaneResize>,

	/// Set while a config write is already queued, so a slider drag does not
	/// schedule one save per pixel.
	save_queued: bool,
	/// Last disk snapshot, including our own writes, to ignore save echoes.
	disk_config: Config,
	pub encryption_password: crate::sealed_token::PasswordEntry,
	pub bottom_navigation: ui::bottom_navigation::Editor,
	/// What is typed in the open app drawer.
	pub app_search: String,
	pub sync_server: crate::sync_server::Entry,
	/// Why settings are not reaching the disk.
	pub config_error: Option<String>,
	pub(crate) errors: errors::Errors,

	/// The notepad's text as the editor widget holds it.
	///
	/// The widget keeps its own copy so the cursor and the selection survive
	/// a redraw; the config keeps the saved copy, and the two are reconciled
	/// on every edit.
	pub notepad: editor::Content,
	/// Whether the notepad shows its Markdown source or reads as rendered.
	pub notepad_tab: crate::notes::Tab,

	pub calendar: calendar::Store,
	/// Visible empty days awaiting an in-flight calendar request.
	calendar_fetch_pending: Vec<chrono::NaiveDate>,
	pub timeblocking: crate::timeblocking::Workspace,
	pub task_editor: crate::task_editor::Editor,
	pub task_operations: crate::task_operations::Pending,
	/// The tasks picked in the task list on show, and what is done to them.
	pub task_bulk: crate::task_bulk::Workspace,
	pub work_tracking: crate::focus::Workspace,
	/// The Brain dump screen and the page open in its editor.
	pub brain_dump: crate::brain_dump::Workspace,
	/// The Routines screen and the routine in progress.
	pub routines: crate::routines::Workspace,
	/// The Habits tab: the habit masters and the rule editor.
	pub habits: crate::habits::Store,
	pub notes: crate::notes::Store,
	pub people: crate::people::Store,
	pub inbox: crate::inbox::Inbox,
	/// Google accounts connected for the Gmail integration.
	pub accounts: crate::integrations::accounts::Accounts,
	/// Numbers from everywhere in the app, for what is measured by one.
	pub metrics: crate::metrics::Store,
	pub dashboards: crate::dashboards::Store,
	pub measurements: crate::measurements::Store,
	pub me: crate::me::Store,
	/// The look for changes other processes made to the database.
	pub poll: crate::local_poll::Poll,
}

impl State {
	/// Builds a state from settings that are already in hand.
	///
	/// Separate from [`boot`] so tests can assemble a state without reading
	/// or writing anything in the user's config directory.
	pub fn new(config: Config, catalog: Catalog) -> Self {
		let day_end_hour = config.calendar.day_start_hour();

		// The editor is seeded with the saved text, so the notepad opens on
		// what was written last time.
		let notepad = editor::Content::with_text(&config.notepad.text);

		Self {
			picker: None,
			clock_open: None,
			clock_minutes: false,
			activity: crate::activity::Activity::default(),
			database_unsent: 0,
			draft_dragging: false,
			calendar_dragging: false,
			calendar_source_drag: None,
			calendar_selection: Selection::default(),
			drag_cancel: 0,
			task_description: editor::Content::new(),
			task_creation_window: false,
			popup: None,
			description_popup: None,
			description_editor: editor::Content::new(),
			form_editors: FormEditors::new(),
			now: Instant::now(),
			sidebar: None,
			alarms: alarms::Alarms::default(),
			timekeeping: crate::timekeeping::Timekeeping::default(),
			reminders: crate::reminders::Reminders::default(),
			slack: crate::slack::Presence::default(),
			sleep_alarm_editor: None,
			sleep_details: None,
			screen: Screen::Calendar,
			standalone_tasks: false,
			last_agenda_or_tasks: Screen::Calendar,
			last_task_list: Screen::Overdue,
			view: CalendarView::default(),
			plan_view: CalendarView::Day,
			week_anchor: calendar::day_at(crate::clock::now(), day_end_hour),
			day_columns_start: calendar::day_at(crate::clock::now(), day_end_hour),
			week_hover: None,
			week_scroll_x: 0.0,
			grid_scroll: (0.0, 0.0),
			day_scroll_hours: 0.0,
			overview_month_open: false,
			overview_month: calendar::first_of_month(calendar::day_at(
				crate::clock::now(),
				day_end_hour,
			)),
			panel_day_wanted: false,
			two_week_more: None,
			unresolved_open: false,
			life: Default::default(),
			travel: crate::travel::Workspace::starting(config.travel.show),
			timetables: Default::default(),
			calendar_dialog: None,
			main_window: None,
			main_size: Size::new(
				config.views.calendar_width(config.window.width),
				config.window.height,
			),
			scale_factors: Default::default(),
			monitor_size: None,
			panel_command_rx: None,
			inbox_added_rx: None,
			ipc_wake: None,
			panel_config: None,
			panel_expected_close: false,
			panel_reopen: false,
			monitors: Vec::new(),
			flash: None,
			alarm_active: false,
			motion: crate::motion::Motion::default(),
			audio: Audio::new(),
			audio_error: None,
			shortcut_editors: Default::default(),
			panel_visible: Arc::new(AtomicBool::new(true)),
			panel_focused: Arc::default(),
			panel_day_window: Arc::default(),
			view_layout_input: None,
			border_color_input: None,
			color_menu: None,
			conversion_prompt: None,
			converting_item: None,
			details_pane_open: false,
			editor_window: None,
			editor_window_size: Size::ZERO,
			pane_resize: None,
			save_queued: false,
			disk_config: config.clone(),
			encryption_password: Default::default(),
			bottom_navigation: Default::default(),
			app_search: String::new(),
			sync_server: Default::default(),
			config_error: None,
			errors: errors::Errors::default(),
			catalog,
			system_theme: iced::theme::Mode::None,
			config,
			notepad,
			notepad_tab: crate::notes::Tab::default(),
			notes: crate::notes::Store::default(),
			people: crate::people::Store::default(),
			calendar: calendar::Store::new(day_end_hour),
			calendar_fetch_pending: Vec::new(),
			timeblocking: crate::timeblocking::Workspace::default(),
			task_editor: Default::default(),
			task_operations: Default::default(),
			task_bulk: Default::default(),
			work_tracking: Default::default(),
			brain_dump: crate::brain_dump::Workspace::default(),
			routines: crate::routines::Workspace::default(),
			habits: crate::habits::Store::default(),
			inbox: crate::inbox::Inbox::default(),
			accounts: crate::integrations::accounts::Accounts::load(),
			metrics: Default::default(),
			dashboards: Default::default(),
			measurements: crate::measurements::Store::default(),
			me: Default::default(),
			poll: Default::default(),
		}
	}

	/// Replaces the notepad's text, as if it had been typed.
	///
	/// The editor holds its own copy of the text so that the cursor survives a
	/// redraw, so this puts the same text in both places.
	pub fn set_notepad(&mut self, text: impl Into<String>) {
		let text = text.into();

		self.notepad = editor::Content::with_text(&text);
		self.config.notepad.text = text;
	}

	pub fn calendar_width(&self) -> f32 {
		self.config.views.calendar_width(
			self.sidebar
				.as_ref()
				.map_or(self.config.window.width, |panel| panel.width),
		)
	}

	/// What the "Multimonitor" choices for the monitors connected now are
	/// saved under, when they are known.
	pub fn monitor_setup(&self) -> Option<String> {
		crate::monitors::setup(&self.monitors)
	}

	/// The "Multimonitor" choices for the monitors connected now.
	pub fn monitor_choices(&self) -> config::MonitorPlacement {
		self.config.views.monitors(self.monitor_setup().as_deref())
	}

	/// The output names of the monitors the side panel goes on: each of them
	/// with "All displays", otherwise just one. `None` leaves the monitor to
	/// the compositor, which picks the active one.
	pub fn panel_outputs(&self) -> Vec<Option<String>> {
		let outputs: Vec<_> = self
			.monitors
			.iter()
			.map(|monitor| (monitor.name.clone(), Some(monitor.name.clone())))
			.collect();
		let primary = self
			.monitors
			.iter()
			.find(|monitor| monitor.primary)
			.map(|monitor| monitor.name.as_str());
		crate::monitors::placements(&self.monitor_choices().panel, &outputs, primary)
	}

	/// The window border, snapped to whole device pixels. At fractional
	/// scales a logical width would otherwise round differently per side.
	pub fn frame_border_width(&self, window: Option<window::Id>) -> f32 {
		let width = self.config.views.border_width();
		let scale = window
			.and_then(|id| self.scale_factors.get(&id))
			.copied()
			.filter(|scale| scale.is_finite() && *scale > 0.0)
			.unwrap_or(1.0);
		if width <= 0.0 {
			return 0.0;
		}
		(width * scale).round().max(1.0) / scale
	}

	pub fn screen_margin(&self) -> f32 {
		if self.sidebar.is_some() {
			self.config.views.margin()
		} else {
			0.0
		}
	}

	pub fn screen_margin_width(&self) -> f32 {
		self.screen_margin() * 2.0
	}

	/// Opens `popup` in place of whatever is showing, or closes it if it is
	/// the one showing. Returns whether it is open now.
	pub fn toggle_popup(&mut self, popup: Popup) -> bool {
		self.popup = (self.popup != Some(popup)).then_some(popup);
		self.popup.is_some()
	}

	/// Closes `popup` if it is the one showing.
	pub fn close_popup(&mut self, popup: Popup) {
		if self.popup == Some(popup) {
			self.popup = None;
		}
	}

	/// Closes whichever menu of the footer's round or wide buttons is showing, or
	/// the app drawer.
	pub fn close_quick_menus(&mut self) {
		if matches!(
			self.popup,
			Some(Popup::QuickMenu(_) | Popup::HoldMenu(_) | Popup::AppDrawer(_))
		) {
			self.popup = None;
		}
	}

	/// Closes the Plan menu if it is showing.
	pub fn close_plan_menus(&mut self) {
		self.close_popup(Popup::ViewMenu);
	}

	/// Closes the calendar's popup, leaving the navigation menus alone.
	pub fn close_calendar_popup(&mut self) {
		if self.popup.is_some_and(Popup::is_calendar) {
			self.popup = None;
		}
	}

	/// Clears everything floating over the calendar grid.
	pub fn clear_calendar_overlays(&mut self) {
		self.close_calendar_popup();
		self.calendar.month_open = false;
		self.overview_month_open = false;
	}

	/// A habit is open beside the Habits list, or being added.
	pub fn habit_panel_open(&self) -> bool {
		self.screen == Screen::Habits
			&& (self.habits.selected.is_some() || self.habits.form.is_some())
	}

	/// What is open on the Life tab, while it is still there to be shown.
	fn life_selection(&self) -> Option<crate::life::Selection> {
		(self.screen == Screen::Life)
			.then_some(self.life.open.as_ref()?.selection)
			.filter(|selection| selection.exists(&self.config.projects))
	}

	/// A life area's page has taken the place of the list of areas.
	pub fn life_area_open(&self) -> bool {
		matches!(self.life_selection(), Some(crate::life::Selection::Area(_)))
	}

	/// A goal, objective, project or habit is open beside the Life tab.
	pub fn life_panel_open(&self) -> bool {
		if self.life_area_open() {
			self.life_beside_open() || self.life_habit_open()
		} else {
			self.life_selection().is_some()
		}
	}

	/// A goal, objective or project picked from an area's page is open beside
	/// it.
	pub fn life_beside_open(&self) -> bool {
		self.life_area_open()
			&& self
				.life
				.beside
				.as_ref()
				.is_some_and(|beside| beside.selection.exists(&self.config.projects))
	}

	/// A habit picked from an area's page is open beside it, as its page on
	/// the Habits tab.
	pub fn life_habit_open(&self) -> bool {
		self.life_area_open()
			&& self.life.beside_habit.as_deref().is_some_and(|id| {
				self.habits.selected.as_deref() == Some(id)
					&& self.habits.library.habit(id).is_some()
			})
	}

	/// The map picker is shown in the floating window at the right of the
	/// panel, never in the panel itself. The dock has no such window, so
	/// there it covers the dock instead.
	pub fn map_in_editor_window(&self) -> bool {
		self.travel.map.active && !self.task_creation_window && self.main_window.is_some()
	}

	pub fn floating_editors(&self) -> bool {
		!self.task_creation_window
			&& (self.people_panel_open()
				|| self.habit_panel_open()
				|| self.life_panel_open()
				|| (shows_details(self.screen) && !self.range_view_active()))
	}

	/// An event or trip is using the shared calendar details pane.
	pub fn calendar_details_open(&self) -> bool {
		self.calendar.open_event.is_some() || self.travel.open.is_some()
	}

	/// A contact is open beside the People list. Contacts have their own pane
	/// rather than the shared details editor, which belongs to events and tasks.
	pub fn people_panel_open(&self) -> bool {
		self.screen == Screen::People && self.people.draft.is_some()
	}

	/// A calendar fetch is actually under way, for the footer and the month
	/// view. Days merely queued in `calendar_fetch_pending` do not count: no
	/// request is running yet, and saying "Loading..." while the queue waits
	/// on something else (a pending move, a time block write) left the footer
	/// stuck on loading after the fetch had finished.
	pub(crate) fn calendar_loading(&self) -> bool {
		self.calendar.is_busy()
	}

	/// A state touching nothing outside itself: default settings and the
	/// built-in themes. It is what tests and previews start from.
	pub fn blank() -> Self {
		Self::new(Config::default(), Catalog::built_in())
	}

	/// Background work under way now, in the order it is rotated through.
	pub fn current_activities(&self) -> Vec<crate::activity::Current> {
		use crate::activity::{Current, Kind};
		use zenosyne_core::footer::{LOADING_LABEL, RETRYING_LABEL, SAVING_LABEL, SYNCING_LABEL};
		let mut current = Vec::new();
		let sending = zenosyne_core::calendar::operations::sending();
		if sending > 0 {
			current.push(Current {
				kind: Kind::SavingToCloud,
				label: SAVING_LABEL.into(),
			});
		}
		if self.calendar_loading() {
			current.push(Current {
				kind: Kind::LoadingFromCloud,
				label: LOADING_LABEL.into(),
			});
		} else if self.activity.google.ongoing() && self.calendar.is_signed_in() {
			current.push(Current {
				kind: Kind::LoadingFromCloud,
				label: RETRYING_LABEL.into(),
			});
		}
		if self.database_unsent > 0 {
			let label = if zenosyne_core::database_sync::waiting() {
				RETRYING_LABEL
			} else {
				SYNCING_LABEL
			};
			current.push(Current {
				kind: Kind::DatabaseSync,
				label: label.into(),
			});
		}
		current
	}

	pub fn weekly(&self) -> bool {
		self.view == CalendarView::Week
	}

	pub fn monthly(&self) -> bool {
		self.view == CalendarView::Month
	}

	pub fn two_weekly(&self) -> bool {
		self.view == CalendarView::TwoWeek
	}

	pub fn range_view_active(&self) -> bool {
		self.view != CalendarView::Day
	}

	pub(crate) fn current_agenda_or_tasks(&self) -> Option<Screen> {
		(!self.range_view_active()
			&& (self.screen == Screen::Calendar
				|| (self.standalone_tasks && self.screen.is_task_list())))
		.then_some(self.screen)
	}

	pub(crate) fn remembered_agenda_or_tasks(&self) -> Screen {
		self.current_agenda_or_tasks()
			.unwrap_or(self.last_agenda_or_tasks)
	}

	/// The days the day view shows side by side, oldest first. One day is
	/// just the selected day; more start at [`State::day_columns_start`] when
	/// the selected day is among them, and at the selected day otherwise.
	pub fn day_dates(&self) -> Vec<chrono::NaiveDate> {
		let count = i64::from(self.config.calendar.day_columns());
		let day = self.calendar.day;
		let start = self.day_columns_start;
		let start = if day >= start && day < start + chrono::Duration::days(count) {
			start
		} else {
			day
		};
		(0..count)
			.map(|offset| start + chrono::Duration::days(offset))
			.collect()
	}

	/// Whether the panel itself is showing the day grid. Writing a new task
	/// takes the whole sidebar, grid included.
	fn panel_day_grid_showing(&self) -> bool {
		!self.task_creation_window
			&& self.screen == Screen::Calendar
			&& !(self.sidebar.is_some() && self.inbox.draft.is_some())
	}

	/// Day planning keeps the task list in the panel and the calendar beside it.
	pub fn day_plan_active(&self) -> bool {
		!self.task_creation_window
			&& self.view == CalendarView::Day
			&& ((self.screen.is_task_list() && !self.standalone_tasks)
				|| (self.routine_timeboxing()
					&& self
						.routines
						.flow
						.as_ref()
						.is_some_and(|flow| !flow.calendar_hidden)))
	}

	/// The daily plan's timebox step, which shows the day beside the panel
	/// so its tasks can be dragged onto it.
	pub fn routine_timeboxing(&self) -> bool {
		self.screen == Screen::Routines
			&& self.routines.flow.as_ref().is_some_and(|flow| {
				flow.routine == crate::routines::Routine::DailyPlan
					&& flow.current() == crate::routines::Step::Timebox
			})
	}

	pub fn calendar_dates(&self) -> Vec<chrono::NaiveDate> {
		match self.view {
			CalendarView::Schedule => calendar::schedule::dates(self.week_anchor),
			CalendarView::Month => {
				calendar::month_grid(self.week_anchor, self.config.calendar.first_day_of_week)
			}
			CalendarView::TwoWeek => {
				calendar::two_week_dates(self.week_anchor, self.config.calendar.first_day_of_week)
			}
			_ => self.config.calendar.week_dates(self.week_anchor),
		}
	}

	fn weekly_window_width(&self) -> f32 {
		// The two-week grid has the month's seven columns, so it takes its width.
		let month_shaped = self.monthly() || self.two_weekly();
		let view_width = if month_shaped {
			self.config.views.calendar_month_width()
		} else {
			self.config
				.views
				.calendar_week_width(ui::calendar::weekly_view_width(&self.config.calendar))
		};
		let configured = if month_shaped {
			self.config.views.calendar_month_width
		} else {
			self.config.views.calendar_week_width
		};
		// Preserve the previous automatic sizing until a width is chosen.
		let view_width = if configured.is_some() {
			view_width
		} else {
			view_width.max(self.calendar_width())
		};
		let width = view_width + self.screen_margin_width();
		match self.monitor_size {
			Some(size) if size.width.is_finite() && size.width > 0.0 => {
				let panel_width = self.calendar_width() + self.screen_margin_width();
				width.min((size.width - panel_width).max(1.0))
			}
			_ => width,
		}
	}
}

/// Resize the day panel, keeping its transparent screen inset outside the
/// configured width. Floating views have their own geometry.
fn apply_view_sizes(state: &mut State) -> Task<Message> {
	if state.task_creation_window {
		return Task::none();
	}
	let base = state.calendar_width() + state.screen_margin_width();
	let width = base;
	let Some(id) = state.main_window else {
		return Task::none();
	};
	let resize = window::resize(id, Size::new(width, state.main_size.height));
	if state.sidebar.is_some() {
		// Relax the previous fixed width before asking the compositor to resize.
		window::set_max_size(id, None)
			.chain(window::set_min_size(
				id,
				Some(Size::new(base, MIN_SIZE.height)),
			))
			.chain(resize)
			.chain(window::set_max_size(id, Some(Size::new(base, 100_000.0))))
	} else {
		resize
	}
}

/// Asks iced for the system's current light/dark tone. The subscription only
/// reports changes, so this seeds [`State::system_theme`] at startup.
fn system_theme_task() -> Task<Message> {
	iced::system::theme().map(|mode| Message::System(SystemMessage::SystemThemeMode(mode)))
}

pub fn update(state: &mut State, message: Message) -> Task<Message> {
	// The flash animation redraws many times a second and changes nothing
	// travel or the Life tree reads.
	let ticking = matches!(
		message,
		Message::System(SystemMessage::FlashFrame(_)) | Message::Task(TaskMessage::WeekDragScroll)
	);
	state.habits.roll_over();
	let had_day_grid = state.panel_day_grid_showing();
	let moment = (!ticking).then(|| {
		(
			crate::motion::before(state, &message),
			crate::motion::pressed(&message),
		)
	});
	let task = dispatch(state, message);
	if let Some((before, pressed)) = moment {
		crate::motion::after(state, before, pressed);
	}
	if let Some(screen) = state.current_agenda_or_tasks() {
		state.last_agenda_or_tasks = screen;
		if screen.is_task_list() {
			state.last_task_list = screen;
		}
	}
	// Columns that no longer hold the selected day start at it instead.
	state.day_columns_start = state.day_dates()[0];
	// Events and trips share one details pane, including newly created events.
	if state.calendar.open_event.is_some() {
		state.travel.open = None;
	}
	// Task changes a routine queued go out one at a time, as each save
	// before them finishes.
	let routine = crate::routines::pump(state);
	// Tasks moved with a selection are saved one at a time too.
	let selection = on_selection::pump(state);
	crate::routines::sync_editors(state);
	let edit = state.calendar.edit_draft.as_ref();
	let task_desc = state.task_editor.description.as_str();
	let habit = state.habits.form.as_ref();
	let fields = [
		(
			&mut state.form_editors.event_edit,
			edit.map(|d| d.id.as_str()),
			edit.map(|d| d.description.as_str()),
		),
		(
			&mut state.form_editors.task_edit,
			state.calendar.open_event.as_deref(),
			Some(task_desc),
		),
		(
			&mut state.form_editors.habit_notes,
			habit.map(|form| form.id.as_deref().unwrap_or("")),
			habit.map(|form| form.notes.as_str()),
		),
	];
	for ((editor, id, value), previous_id) in fields.into_iter().zip(&mut state.form_editors.ids) {
		let value = value.unwrap_or("");
		if previous_id.as_deref() != id || editor.text() != value {
			*editor = editor::Content::with_text(value);
			*previous_id = id.map(str::to_owned);
		}
	}
	let travel = if ticking {
		Task::none()
	} else {
		state.calendar.refresh_preview(&state.habits.library);
		crate::travel::reconcile(state)
	};
	state.details_pane_open = detail_pane_visible(state);
	let editor = reconcile_editor_window(state);
	let fetch = if !state.calendar_fetch_pending.is_empty()
		&& !state.calendar.is_busy()
		&& state.task_operations.busy.is_empty()
	{
		show_calendar(state)
	} else {
		Task::none()
	};
	if !ticking {
		crate::habits::name_events(state);
	}
	let activities = state.current_activities();
	state.activity.observe(activities, Instant::now());
	errors::capture(state);
	// A day grid that comes back is a new widget, scrolled to midnight.
	let scroll = if !had_day_grid && state.panel_day_grid_showing() {
		ui::calendar::scroll_day_to(state.day_scroll_hours * state.calendar.hour_height)
	} else {
		Task::none()
	};
	Task::batch([task, routine, selection, editor, travel, fetch, scroll])
}

/// Keep the floating range view/editor separate from panel geometry and reservation.
fn reconcile_editor_window(state: &mut State) -> Task<Message> {
	let width = state.overlay_width();
	if width == 0.0 {
		return state
			.editor_window
			.take()
			.map(window::close)
			.unwrap_or_else(Task::none);
	}
	let size = Size::new(
		width,
		(state.main_size.height - state.screen_margin_width()).max(1.0),
	);
	if let Some(id) = state.editor_window {
		if state.editor_window_size != size {
			state.editor_window_size = size;
			return window::resize(id, size);
		}
		return Task::none();
	}
	let (id, task) = window::open(window::Settings {
		size,
		decorations: false,
		resizable: false,
		level: window::Level::AlwaysOnTop,
		exit_on_close_request: false,
		..Default::default()
	});
	state.editor_window = Some(id);
	state.editor_window_size = size;
	task.map(|v0| Message::System(SystemMessage::EditorWindowOpened(v0)))
}

fn detail_pane_visible(state: &State) -> bool {
	state.calendar_details_open() && shows_details(state.screen) && !state.range_view_active()
}

fn range_view_transition(
	state: &mut State,
	was_weekly: bool,
	close: Task<Message>,
) -> Task<Message> {
	if !state.range_view_active() {
		state.overview_month_open = false;
		state.panel_day_wanted = false;
	}
	if was_weekly == state.range_view_active() {
		return close;
	}

	// Range views use the floating surface; the day panel never resizes.
	if state.range_view_active()
		&& let Some(id) = state.main_window
	{
		return close.chain(
			window::monitor_size(id)
				.map(move |size| Message::System(SystemMessage::WeekMonitorSized(id, size))),
		);
	}
	close
}

/// Destinations that support the shared details editor.
pub(crate) fn shows_details(screen: Screen) -> bool {
	matches!(
		screen,
		Screen::Calendar
			| Screen::Routines
			| Screen::Backlog
			| Screen::Overdue
			| Screen::Inbox
			| Screen::Today
			| Screen::Triaged
			| Screen::Habits
			| Screen::Travel
	)
}

pub(crate) fn dispatch(state: &mut State, message: Message) -> Task<Message> {
	match message {
		Message::CloseError => {
			state.errors.close();
			Task::none()
		}
		Message::TimeBlocking(action) => crate::timeblocking::update(state, action),
		Message::TaskEditor(action) => crate::task_editor::update(state, action),
		Message::WorkTracking(action) => crate::focus::update(state, action),
		Message::TaskOperations(action) => crate::task_operations::update(state, action),
		Message::TaskBulk(action) => crate::task_bulk::update(state, action),
		Message::BrainDump(action) => crate::brain_dump::update(state, action),
		Message::Routines(action) => crate::routines::update(state, action),
		Message::Inbox(action) => {
			let task = crate::inbox::update(state, action);
			if state.task_creation_window && state.inbox.draft.is_none() {
				return Task::batch([task, iced::exit()]);
			}
			task
		}
		Message::Accounts(action) => crate::integrations::accounts::update(state, action),
		Message::People(action) => crate::people::update(state, action),
		Message::Alarms(action) => alarms::update(state, action),
		Message::Timekeeping(action) => crate::timekeeping::update(state, action),
		Message::Reminders(action) => crate::reminders::update(state, action),
		Message::Slack(action) => crate::slack::update(state, action),
		Message::SleepAlarms(action) => crate::sleep_alarms::update(state, action),
		Message::Life(action) => crate::life::update(state, action),
		Message::Travel(action) => crate::travel::update(state, action),
		Message::Timetables(action) => crate::timetables::update(state, action),
		Message::CalendarDialog(action) => crate::google_calendars::update(state, action),
		Message::Habits(action) => crate::habits::update(state, action),
		Message::Metrics(action) => crate::metrics::update(state, action),
		Message::Dashboards(action) => crate::dashboards::update(state, action),
		Message::Measurements(action) => crate::measurements::update(state, action),
		Message::Me(action) => crate::me::update(state, action),
		Message::Picker(action) => crate::ui::controls::update(state, action),
		Message::Ignored => Task::none(),
		Message::OpenEventLink(url) => {
			if let Err(error) = calendar::oauth::open_in_browser(&url) {
				state.calendar.error = Some(error);
			}
			Task::none()
		}
		Message::Navigation(message) => on_navigation::update(state, message),
		Message::Notepad(message) => on_notepad::update(state, message),
		Message::Settings(message) => on_settings::update(state, message),
		Message::System(message) => on_system::update(state, message),
		Message::Notes(action) => crate::notes::update(state, action),
		Message::Calendar(message) => on_calendar::update(state, message),
		Message::Task(message) => on_task::update(state, message),
		Message::Event(message) => on_event::update(state, message),
		Message::EventDraft(message) => on_event_draft::update(state, message),
		Message::EventEdit(message) => on_event_edit::update(state, message),
	}
}

pub fn view(state: &State, window: window::Id) -> Element<'_, Message> {
	ui::error_dialog::host(state, window_view(state, window))
}

fn window_view(state: &State, window: window::Id) -> Element<'_, Message> {
	if state
		.flash
		.as_ref()
		.is_some_and(|flash| flash.window == window)
	{
		return ui::flash::view(state);
	}

	if state.editor_window == Some(window) {
		return ui::editor_window(state);
	}
	ui::view(state)
}

/// The theme for a given window.
///
pub fn active_theme(state: &State, window: window::Id) -> Option<Theme> {
	if state
		.flash
		.as_ref()
		.is_some_and(|flash| flash.window == window)
	{
		return Some(theme::FLASH.clone());
	}

	let appearance = &state.config.appearance;
	let name = theme::system_name(&appearance.theme, state.system_theme);
	Some(
		state
			.catalog
			.resolve_hue(name, appearance.hue)
			.theme
			.clone(),
	)
}

pub fn title(state: &State, window: window::Id) -> String {
	if state.task_creation_window {
		return "New task — Zenosyne".into();
	}
	if state
		.flash
		.as_ref()
		.is_some_and(|flash| flash.window == window)
	{
		return "Zenosyne".to_owned();
	}

	// The panel carries a stable, distinctive title so a window rule can pick
	// it out from the main window; see scripts/README.md.
	if state.sidebar.is_some() {
		return "Zenosyne Sidebar".to_owned();
	}

	"Zenosyne".to_owned()
}

pub fn subscription(state: &State) -> Subscription<Message> {
	let mut subscriptions = vec![
		crate::travel::map::subscription(state),
		iced::time::every(std::time::Duration::from_secs(2))
			.map(|_| Message::System(SystemMessage::DatabaseSyncPolled)),
		// What another process or device changed shows without waiting for that.
		crate::local_poll::written().map(|()| Message::System(SystemMessage::DatabaseSyncPolled)),
		if state.activity.rotating() {
			iced::time::every(std::time::Duration::from_millis(500))
				.map(|_| Message::System(SystemMessage::ActivityTick))
		} else {
			Subscription::none()
		},
		config::watch().map(|v0| Message::System(SystemMessage::ConfigReloaded(v0))),
		// The side panel follows the monitors as they come and go.
		if state.sidebar.is_some() {
			crate::monitors::watch().map(|v0| Message::System(SystemMessage::MonitorsChanged(v0)))
		} else {
			Subscription::none()
		},
		iced::system::theme_changes()
			.map(|mode| Message::System(SystemMessage::SystemThemeMode(mode))),
		window::close_events().map(|v0| Message::System(SystemMessage::WindowClosed(v0))),
		window::resize_events()
			.map(|(id, size)| Message::System(SystemMessage::WindowResized(id, size))),
		// Layer surfaces only report a new scale as a resize.
		iced::event::listen_with(|event, _, id| match event {
			iced::Event::Window(
				window::Event::Opened { .. }
				| window::Event::Resized(_)
				| window::Event::Rescaled(_),
			) => Some(Message::System(SystemMessage::WindowScaleChanged(id))),
			_ => None,
		}),
		if state.calendar.draft.is_some() {
			// Text inputs capture Escape when focused. The popup must still close.
			iced::event::listen_with(|event, status, _| match event {
				iced::Event::Keyboard(event)
					if status == iced::event::Status::Ignored
						|| matches!(
							event,
							keyboard::Event::KeyPressed {
								key: Key::Named(keyboard::key::Named::Escape),
								..
							}
						) =>
				{
					Some(map_key(event))
				}
				_ => None,
			})
		} else {
			keyboard::listen().map(map_key)
		},
		iced::event::listen_with(|event, status, window| {
			if status == iced::event::Status::Ignored
				&& matches!(
					event,
					iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
						iced::mouse::Button::Left
					))
				) {
				Some(Message::Task(TaskMessage::TaskDragReleased(window)))
			} else {
				None
			}
		}),
	];

	// Letting go of a life area card anywhere, even outside the list, ends the
	// drag.
	if state.life.dragging.is_some() {
		subscriptions.push(iced::event::listen_with(|event, status, _window| {
			(status == iced::event::Status::Ignored
				&& matches!(
					event,
					iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
						iced::mouse::Button::Left
					))
				))
			.then_some(Message::Life(crate::life::Action::DragEnded))
		}));
	}

	// Letting go of a calendar source anywhere, even outside its list, ends the
	// reorder drag.
	if state.calendar_source_drag.is_some() {
		subscriptions.push(iced::event::listen_with(|event, status, _window| {
			(status == iced::event::Status::Ignored
				&& matches!(
					event,
					iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
						iced::mouse::Button::Left
					))
				))
			.then_some(Message::Calendar(CalendarMessage::CalendarSourceDragEnded))
		}));
	}

	// While a task is in the air, every move of the pointer is fed back so the
	// floating card can follow it. It is only listened for during a drag, so
	// an idle window still costs nothing.
	if state.timeblocking.dragging.is_some() {
		subscriptions.push(iced::event::listen_with(
			|event, _status, window| match event {
				iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
					Some(Message::Task(TaskMessage::TaskDragMoved(window, position)))
				}
				_ => None,
			},
		));
	}

	if state.weekly()
		&& state.config.calendar.weekly_task_list
		&& state.timeblocking.dragging.is_some()
	{
		subscriptions.push(
			iced::time::every(Duration::from_millis(50))
				.map(|_| Message::Task(TaskMessage::WeekDragScroll)),
		);
	}

	// Refresh the calendar needle and the Overdue list as time passes.
	if state.range_view_active()
		|| state.day_plan_active()
		|| matches!(state.screen, Screen::Calendar | Screen::Overdue)
	{
		subscriptions.push(
			iced::time::every(NEEDLE_TICK)
				.map(|_| Message::Calendar(CalendarMessage::CalendarTick)),
		);
	}

	// Alarms are checked once a second, and only while there is one waiting,
	// so an idle Zenosyne with nothing set still costs nothing.
	if alarms::needs_poll(&state.alarms) {
		subscriptions.push(
			iced::time::every(Duration::from_secs(1))
				.map(|_| Message::Alarms(alarms::Action::Poll)),
		);
	}
	// Reminders read the day cache on a worker thread every poll. With them
	// switched off nothing is polled at all.
	if crate::reminders::needs_poll(state) {
		subscriptions.push(
			iced::time::every(crate::reminders::POLL_INTERVAL)
				.map(|_| Message::Reminders(crate::reminders::Action::Poll)),
		);
	}
	if crate::slack::needs_poll(state) {
		subscriptions.push(
			iced::time::every(crate::slack::POLL_INTERVAL)
				.map(|_| Message::Slack(crate::slack::Action::Poll)),
		);
	}
	if let Some(every) = crate::timekeeping::tick_every(state) {
		subscriptions.push(
			iced::time::every(every)
				.map(|_| Message::Timekeeping(crate::timekeeping::Action::Tick)),
		);
	}
	if crate::timekeeping::needs_flush(state) {
		subscriptions.push(
			iced::time::every(config::SAVE_DEBOUNCE)
				.map(|_| Message::Timekeeping(crate::timekeeping::Action::Flush)),
		);
	}
	if alarms::needs_flush(&state.alarms) {
		subscriptions.push(
			iced::time::every(config::SAVE_DEBOUNCE)
				.map(|_| Message::Alarms(alarms::Action::Flush)),
		);
	}

	if state.timeblocking.focus.is_some()
		|| state.config.task_work.active().is_some()
		|| state.config.pomodoro.running()
	{
		subscriptions.push(
			iced::time::every(Duration::from_secs(1))
				.map(|_| Message::WorkTracking(crate::focus::Action::WorkTick)),
		);
	}
	if state.calendar.is_signed_in() {
		subscriptions.push(
			iced::time::every(config::CalendarSettings::REFRESH_EVERY)
				.map(|_| Message::Calendar(CalendarMessage::CalendarAutoSyncRequested)),
		);
	}

	if state.flash.is_some() {
		subscriptions.push(
			iced::time::every(FLASH_FRAME).map(|v0| Message::System(SystemMessage::FlashFrame(v0))),
		);
	}

	if matches!(state.screen, Screen::Settings) {
		subscriptions.push(
			iced::time::every(STATUS_POLL)
				.map(|_| Message::System(SystemMessage::AudioStatusPolled)),
		);
	}

	if state.notes.wants_tick() {
		subscriptions.push(
			iced::time::every(config::SAVE_DEBOUNCE)
				.map(|_| Message::Notes(crate::notes::Action::Tick)),
		);
	}

	// The debounce itself: the write lands once the interval elapses, and
	// further edits in the meantime ride along on the same pending save.
	if state.save_queued {
		subscriptions.push(
			iced::time::every(config::SAVE_DEBOUNCE)
				.map(|_| Message::System(SystemMessage::SaveRequested)),
		);
	}
	if state.inbox.voice.models_waiting() {
		subscriptions.push(iced::time::every(Duration::from_millis(100)).map(|_| {
			Message::Inbox(crate::inbox::Action::Voice(
				crate::voice::Action::SaveModels,
			))
		}));
	}
	// A typed token saves once typing stops; these ask whether it is time.
	if state.inbox.voice.token_waiting() {
		subscriptions.push(iced::time::every(Duration::from_millis(100)).map(|_| {
			Message::Inbox(crate::inbox::Action::Voice(
				crate::voice::Action::SaveOpenRouterToken,
			))
		}));
	}
	if state.travel.mapbox.0.waiting() {
		subscriptions.push(
			iced::time::every(Duration::from_millis(100))
				.map(|_| Message::Travel(crate::travel::Action::SaveApiKey)),
		);
	}

	// The side panel hears of show/hide commands from the panel daemon, and
	// of tasks added by the extension or the Slack app, as they arrive. A
	// timer here would rebuild every window several times a second for
	// nothing.
	if let Some(wake) = &state.ipc_wake {
		subscriptions.push(Subscription::run_with(wake.clone(), IpcWake::messages));
	}

	if state.inbox.voice.active() {
		subscriptions.push(
			iced::time::every(Duration::from_millis(if state.inbox.voice.recording() {
				16
			} else {
				80
			}))
			.map(|_| Message::Inbox(crate::inbox::Action::Voice(crate::voice::Action::Poll))),
		);
	}

	Subscription::batch(subscriptions)
}

/// Runs one alarm profile, for an alarm set on the calendar.
///
/// An alarm already ringing stays dismissable if a quieter one goes off on
/// top of it.
pub(crate) fn fire(state: &mut State, profile: &config::AlarmProfile) -> Task<Message> {
	let actions = alarm::on_finished(profile);

	state.alarm_active = state.alarm_active || actions.is_dismissable();

	perform(state, actions)
}

pub(crate) fn perform(state: &mut State, actions: alarm::Actions) -> Task<Message> {
	let mut tasks = Vec::new();

	if let Some(sound) = actions.sound {
		let spec = PlaySpec {
			gain: sound.gain,
			repeats: sound.repeats,
			fade_in: sound.fade_in,
		};
		let choice = sound.choice;

		// Rendering happens off the UI thread: synthesis is quick but
		// decoding a file the user picked is not necessarily.
		tasks.push(
			blocking::run(move || audio::render(&choice))
				.map(move |result| Message::System(SystemMessage::SoundRendered(result, spec))),
		);
	}

	if let Some(notification) = actions.notification {
		tasks.push(
			blocking::run(move || notify::show(&notification))
				.map(|v0| Message::System(SystemMessage::NotificationPosted(v0))),
		);
	}

	if let Some(settings) = actions.flash {
		tasks.push(open_flash(state, settings));
	}

	if actions.raise
		&& let Some(id) = state.main_window
	{
		tasks.push(window::gain_focus(id));
	}

	Task::batch(tasks)
}

fn open_flash(state: &mut State, settings: config::Flash) -> Task<Message> {
	// Replace any flash still on screen rather than stacking a second one.
	let close_existing = state
		.flash
		.take()
		.map(|flash| window::close::<Message>(flash.window))
		.unwrap_or(Task::none());

	let passthrough = settings.passthrough;

	let (id, open) = window::open(window::Settings {
		fullscreen: true,
		transparent: true,
		decorations: false,
		resizable: false,
		level: window::Level::AlwaysOnTop,
		exit_on_close_request: false,
		platform_specific: window_platform(),
		..Default::default()
	});

	state.flash = Some(Flash {
		window: id,
		started: Instant::now(),
		settings,
	});

	let configure = if passthrough {
		// Purely visual: pointer events fall through to whatever is
		// underneath, so the flash cannot swallow a click.
		window::enable_mouse_passthrough(id)
	} else {
		Task::none()
	};

	Task::batch([close_existing, open.discard(), configure])
}

/// Silences the alarm and takes the flash off the screen.
fn dismiss(state: &mut State) -> Task<Message> {
	if state.errors.is_open() {
		state.errors.close();
		return Task::none();
	}
	state.alarm_active = false;
	state.audio.stop();

	match state.flash.take() {
		Some(flash) => window::close(flash.window),
		None => Task::none(),
	}
}

/// Marks the config dirty.
///
/// Dragging a slider produces a message per pixel; without the debounce that
/// would be a config write per pixel too. The flag turns on a subscription in
/// [`subscription`] that fires the write once things have settled, and edits
/// made while it is pending are all captured by that one write.
/// Binds `shortcuts` to `action`. The config only takes them once the desktop
/// has accepted them, so the settings never list a key that is not bound.
fn apply_shortcuts(
	state: &mut State,
	action: panel::Action,
	shortcuts: Vec<String>,
) -> Task<Message> {
	let editor = &mut state.shortcut_editors[action.index()];
	editor.busy = true;
	editor.result = None;

	blocking::run(move || {
		panel::rebind(action, &shortcuts).map_err(|error| format!("{error:#}"))?;
		Ok(shortcuts)
	})
	.map(move |result| Message::Settings(SettingsMessage::ShortcutsApplied(action, result)))
}

pub(crate) fn queue_save(state: &mut State) -> Task<Message> {
	state.save_queued = true;

	Task::none()
}

impl State {
	/// The visible task form. Creation owns a separate editor from task details.
	pub fn task_editor(&self) -> &crate::task_editor::Editor {
		self.inbox
			.draft
			.as_ref()
			.map_or(&self.task_editor, |draft| &draft.editor)
	}

	pub fn task_editor_mut(&mut self) -> &mut crate::task_editor::Editor {
		self.inbox
			.draft
			.as_mut()
			.map_or(&mut self.task_editor, |draft| &mut draft.editor)
	}

	/// The running night whose details are open, while it is still running:
	/// once it ends, they are gone.
	pub fn open_sleep_details(&self) -> Option<&calendar::Event> {
		let open = self.sleep_details.as_ref()?;
		self.calendar
			.active_sleep()
			.filter(|event| event.id == open.id)
	}
}

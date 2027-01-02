//! Everything the interface can ask for, by what it is about.

use super::*;

// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Message {
	CloseError,
	Picker(crate::ui::controls::Action),
	TimeBlocking(crate::timeblocking::Action),
	TaskEditor(crate::task_editor::Action),
	WorkTracking(crate::focus::Action),
	TaskOperations(crate::task_operations::Action),
	/// Several tasks picked in a task list and changed together.
	TaskBulk(crate::task_bulk::Action),
	BrainDump(crate::brain_dump::Action),
	Routines(crate::routines::Action),
	Inbox(crate::inbox::Action),
	Accounts(crate::integrations::accounts::Action),
	People(crate::people::Action),
	Alarms(alarms::Action),
	Timekeeping(crate::timekeeping::Action),
	Reminders(crate::reminders::Action),
	Slack(crate::slack::Action),
	SleepAlarms(crate::sleep_alarms::Action),
	Life(crate::life::Action),
	Travel(crate::travel::Action),
	Timetables(crate::timetables::Action),
	CalendarDialog(crate::google_calendars::Action),
	Habits(crate::habits::Action),
	Metrics(crate::metrics::Action),
	Dashboards(crate::dashboards::Action),
	Measurements(crate::measurements::Action),
	Me(crate::me::Action),
	/// An event we deliberately do not act on, such as a key release or a
	/// press that only needs to be swallowed.
	Ignored,
	OpenEventLink(String),
	Navigation(NavigationMessage),
	Notepad(NotepadMessage),
	Settings(SettingsMessage),
	System(SystemMessage),
	Notes(crate::notes::Action),
	Calendar(CalendarMessage),
	Task(TaskMessage),
	Event(EventMessage),
	EventDraft(EventDraftMessage),
	EventEdit(EventEditMessage),
}

/// Moving between screens.
#[derive(Debug, Clone)]
pub enum NavigationMessage {
	ScreenSelected(Screen),
	AgendaTasksPressed,
	/// Resolve on a row of the day view's unresolved-tasks bar: the Tasks
	/// list where that kind of task is dealt with.
	TaskListOpened(zenosyne_core::unresolved::Kind),
	PlanTabSelected(PlanTab),
	PlanDaySelected,
	PlanClosed,
	PaneMenuToggled(PaneMenu),
	PaneAction(Box<Message>),
	TextCopied(String),
	ViewMenuToggled,
	MoreMenuToggled,
	/// One of the footer's two buttons opened or closed its circles.
	QuickMenu(zenosyne_core::quick_menu::Side, bool),
	/// One of its wide buttons opened or closed its boxes.
	HoldMenu(zenosyne_core::quick_menu::Slot, bool),
	/// A circle that adds something was chosen.
	QuickAction(zenosyne_core::quick_menu::QuickAction),
	/// A circle that opens a page or a view of the calendar was chosen.
	QuickPage(zenosyne_core::quick_menu::Page),
	/// Something was typed in the search field of an app drawer.
	AppSearched(String),
	/// Enter was pressed there, for the first app found.
	AppSearchEntered,
	/// The clock icon, between More and Life.
	ClockToggled,
	/// The log of background work, opened from the foot of the panel.
	ActivityLogToggled,
	/// A log entry's time was pressed, copying the entry's text.
	ActivityLogEntryCopied(String),
	/// The From media button at the foot of the manual entry form was pressed.
	MediaMenuToggled,
	/// Escape put away the popup on show.
	PopupDismissed,
}

/// The notepad page.
#[derive(Debug, Clone)]
pub enum NotepadMessage {
	/// The notepad was edited.
	NotepadEdited(editor::Action),
	/// The text on the notepad was made bigger or smaller, by a number of
	/// percentage points.
	NotepadFontSizeChanged(i32),
	/// The notepad switched between writing its Markdown and reading it.
	NotepadTab(crate::notes::Tab),
}

/// Changes made on the Settings page.
// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum SettingsMessage {
	/// Something was picked out or changed in the drawing of the footer.
	BottomNavigation(ui::bottom_navigation::Action),
	EncryptionPassword(crate::sealed_token::Secret),
	SaveEncryptionPassword,
	EncryptionPasswordSaved(Result<&'static str, String>),
	SyncServer(crate::sync_server::Change),
	NotesDirectoryChanged(String),
	NotesDirectoryApply,
	NotesDirectoryBrowse,
	NotesDirectoryPicked(Option<String>),
	ThemeSelected(String),
	HueSelected(zenosyne_core::theme::calendar::Hue),
	/// Whether anything moves, and whether what is done makes a sound.
	AnimationsToggled(bool),
	InterfaceSoundsToggled(bool),
	/// A stop on the "Color tuning" slider; `None` is Off.
	ColorTuningSelected(Option<zenosyne_core::theme::calendar::TuneStrength>),
	TimeFormatSelected(TimeFormat),
	DistanceUnitSelected(config::DistanceUnit),
	WeightUnitSelected(config::WeightUnit),
	TemperatureUnitSelected(config::TemperatureUnit),
	EnergyUnitSelected(config::EnergyUnit),
	SpeedUnitSelected(config::SpeedUnit),
	FirstDayOfWeekSelected(calendar::first_day::FirstDayOfWeek),
	AlwaysOnTopToggled(bool),
	CalendarWidthChanged(f32),
	CalendarWeekWidthChanged(f32),
	CalendarMonthWidthChanged(f32),
	TimeBlockWidthChanged(f32),
	DetailWidthChanged(f32),
	/// An edge was grabbed, this far from the screen edge its window hugs.
	PaneResizeStarted(ResizeEdge, f32),
	/// The grabbed edge was dragged this far from that screen edge.
	PaneResizeMoved(f32),
	PaneResizeEnded,
	ScreenMarginChanged(f32),
	DockReserveSpaceToggled(bool),
	PanelReserveSpaceToggled(bool),
	DockWidthChanged(f32),
	DockLeftMarginChanged(f32),
	DockRightMarginChanged(f32),
	DockSideSelected(config::DockSide),
	BorderWidthChanged(f32),
	BorderColorInput(String),
	BorderColorSubmitted,
	FadeDurationChanged(f32),
	WindowAnimationSelected(config::WindowAnimation),
	DockHourLinesToggled(bool),
	DockFollowsPanelToggled(bool),
	/// "Show dock on" was chosen, for the monitors connected now.
	DockMonitorSelected(config::MonitorChoice),
	/// "Show panel on" was chosen, for the monitors connected now.
	PanelMonitorSelected(config::MonitorChoice),
	/// Daily backups of the database were turned on or off.
	BackupsToggled(bool),
	BorderRadiusChanged(f32),
	DockBorderRadiusChanged(f32),
	PanelBorderRadiusChanged(f32),
	ViewLayoutInputChanged(LayoutField, String),
	ViewLayoutInputSubmitted(LayoutField),
	ShortcutInputChanged(panel::Action, String),
	ShortcutAdded(panel::Action),
	ShortcutRemoved(panel::Action, usize),
	/// The shortcuts of an action were applied, or could not be.
	ShortcutsApplied(panel::Action, Result<Vec<String>, String>),
	/// Show or hide Google Tasks in the day view.
	ShowTasksToggled(bool),
	/// Open or close the color picker for a calendar or Google Tasks list.
	SourceColorEditorToggled(String),
	/// Give a Google Tasks list a custom color, or `None` to reset it.
	TaskColorPicked(String, Option<iced::Color>),
	/// Give a regular calendar a local color override, or reset to Google's color.
	CalendarColorPicked(String, Option<iced::Color>),
	/// Color one of the Zenosyne calendar's event kinds; `None` resets it.
	ZenosyneColorPicked(String, Option<iced::Color>),
	GoogleClientIdChanged(String),
	GoogleClientSecretChanged(String),
	GoogleConnectRequested,
	GoogleConnected(Result<calendar::oauth::Tokens, calendar::google::GoogleError>),
	GoogleDisconnectRequested,
	/// The hour the calendar day ends, so late-night events stay with the
	/// evening they belong to.
	CalendarDayEndChanged(u32),
	SleepTimeChanged(chrono::Weekday, bool, String),
	SleepSaveRequested,
	SleepSaved(Result<calendar::Event, String>),
	/// The Go to bed button of the night with this id.
	GoToBedPressed(String),
	/// The sleep strip was clicked: show the running night's details.
	SleepDetailsOpened(String),
	SleepDetailsClosed,
	GoToBedSaved(String, Result<calendar::Event, String>),
	CalendarWeekRangeChanged(config::WeekRange),

	/// The calendar new events are created on was changed.
	DefaultCalendarSelected(String),

	/// Whether the Slack status changes in a time block or a routine.
	SlackStatusWhenToggled(SlackMoment, bool),
	SlackStatusEmojiSelected(zenosyne_core::slack::StatusEmoji),
	SlackStatusTextChanged(String),
	SlackStatusReset,
	/// Whether Slack notifications pause in a time block or a routine.
	SlackPauseNotificationsWhenToggled(SlackMoment, bool),
}

/// Which moment a Slack setting's checkbox is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlackMoment {
	TimeBlock,
	Routine,
}

impl SlackMoment {
	pub const ALL: [Self; 2] = [Self::TimeBlock, Self::Routine];

	pub fn label(self) -> &'static str {
		match self {
			Self::TimeBlock => "In a time block",
			Self::Routine => "In a routine",
		}
	}

	pub fn get(self, when: zenosyne_core::slack::When) -> bool {
		match self {
			Self::TimeBlock => when.time_block,
			Self::Routine => when.routine,
		}
	}

	pub fn set(self, when: &mut zenosyne_core::slack::When, on: bool) {
		match self {
			Self::TimeBlock => when.time_block = on,
			Self::Routine => when.routine = on,
		}
	}
}

/// Windows, timers, the config file and other things the app reacts to.
// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum SystemMessage {
	TaskPopoverBounds(iced::Rectangle),
	/// Where the clock's popup or condensed view is in the dock's popover, so
	/// only it takes clicks. Empty once it has gone.
	ClockPopoverBounds(iced::Rectangle),
	FlashFrame(Instant),
	Dismiss,

	/// A sound finished rendering and is ready to hand to PipeWire.
	SoundRendered(Result<Pcm, String>, PlaySpec),
	NotificationPosted(Result<(), String>),
	ConfigSaved(Result<(), String>),
	SaveRequested,
	ConfigReloaded(Config),
	/// Time to look for changes other processes made to the database.
	DatabaseSyncPolled,
	/// What that look found, read on a worker thread.
	DatabasePolled(Option<Box<crate::local_poll::Polled>>),
	/// Time to show the next of several things under way.
	ActivityTick,
	AudioStatusPolled,

	/// The system's light/dark tone, for the high contrast system theme.
	SystemThemeMode(iced::theme::Mode),

	WindowOpened(window::Id),
	EditorWindowOpened(window::Id),
	/// The monitor size came back, so the window can open at its default width.
	MonitorSized(window::Id, Option<Size>),
	WeekMonitorSized(window::Id, Option<Size>),
	WindowClosed(window::Id),
	WindowResized(window::Id, Size),
	/// A window opened or its scale may have changed, so it is asked again.
	WindowScaleChanged(window::Id),
	WindowScaleFactor(window::Id, f32),
	/// The monitors connected now, which have changed.
	MonitorsChanged(Vec<crate::monitors::Monitor>),
	FlashFinished,
	/// Show/hide commands from the panel daemon are waiting to be read.
	PanelCommandPolled,
	/// The shortcut daemon asked for the keyboard to come to this window. The
	/// layer-shell runtime answers it, as iced's own focus request cannot
	/// move the keyboard to a layer surface.
	PanelFocusRequested(window::Id),
	/// Tasks added over IPC are waiting to be read.
	InboxAddedPolled,

	KeyPressed(Key, keyboard::Modifiers),
	OpenGoogleCalendar,
	/// Swap this window for the dock strip on the screen edge.
	DockRequested,
}

/// What the calendar shows and keeping it in sync.
#[derive(Debug, Clone)]
pub enum CalendarMessage {
	CalendarModeSelected(bool),
	CalendarTaskListToggled(bool),
	CalendarMonthViewSelected,
	CalendarScheduleViewSelected,
	CalendarTwoWeekViewSelected,
	/// Open a day's full list from the two-week view, or close it.
	CalendarTwoWeekMore(Option<chrono::NaiveDate>),
	/// The day view's "N unresolved tasks" bar was opened or closed.
	UnresolvedToggled,
	/// A press on a two-week cell's empty space, which starts a new event.
	CalendarTwoWeekCellPressed(chrono::NaiveDate),
	CalendarViewMonthShift(i32),
	CalendarDayOpened(chrono::NaiveDate),
	WeekDayAction(chrono::NaiveDate, Box<Message>),
	WeekHover(Option<chrono::NaiveDate>),
	WeekScrolled(f32),
	/// The vertical scroll of whichever grid is showing: its top and height.
	CalendarGridScrolled(f32, f32),
	/// The same for the day grid, in the panel or beside it.
	CalendarDayGridScrolled(f32, f32),
	/// Scroll the hour grid by a number of hours, from the arrow keys.
	CalendarGridStepped(i32),
	/// An event or time block is being dragged on a grid.
	CalendarDragStarted,
	/// Escape put the dragged event or time block back where it started.
	CalendarDragCancelled,
	/// Ctrl or Shift and a click on an event on the day grid.
	EventSelected(String, SelectMode),
	/// The selected events are being dragged this many minutes from where
	/// they are, or no longer.
	SelectionDragged(Option<i32>),
	/// The selected events were let go this many minutes from where they were.
	SelectionMoved(i32),
	/// Let go of the selected events.
	SelectionCleared,

	CalendarMenuToggled,
	/// The Filter tab of the View sheet.
	CalendarSearchToggled,
	CalendarOtherToggled,
	CalendarEventUnhidden(String, String),
	CalendarSearch(calendar::search::Action),
	CalendarToggled(String, bool),
	/// A calendar-view source was pressed, starting a reorder drag.
	CalendarSourcePressed(String),
	/// The pointer reached another source while dragging one.
	CalendarSourceEntered(String),
	/// The pointer was let go anywhere, ending a source drag.
	CalendarSourceDragEnded,
	CalendarSyncRequested,
	CalendarAutoSyncRequested,
	/// Drop cached days and pull the day in view from Google again.
	CalendarResyncRequested,
	CalendarSynced(Result<calendar::Snapshot, calendar::google::GoogleError>),
	/// The wait after a sync that could not reach Google is over.
	CalendarRetryDue(zenosyne_core::outage::Retry),
	CalendarSyncedAt(
		u64,
		Result<calendar::Snapshot, calendar::google::GoogleError>,
	),
	CalendarRangeSynced(
		u64,
		Vec<chrono::NaiveDate>,
		Result<calendar::Snapshot, calendar::google::GoogleError>,
	),
	CalendarTick,
	/// Multiplies the calendar hour height. Above 1 spreads the hours apart.
	///
	/// `anchor` is the pixel row under the pointer, measured from the top of
	/// the grid, so the zoom can keep that row still under the mouse. The keys
	/// and the menu have no pointer, so they leave it out and the middle of
	/// the view holds still.
	CalendarZoomed {
		factor: f32,
		anchor: Option<f32>,
	},
	CalendarZoomReset,
	/// Move the day in view by a number of days, positive or negative.
	CalendarDayShift(i64),
	/// Jump the day in view to a specific date, from the month picker.
	CalendarDaySelected(chrono::NaiveDate),
	/// Step back (negative) or forward by what the view shows: a day, a
	/// week, two weeks, a month or a page of the schedule.
	CalendarStep(i32),
	/// Go back to today, in whichever view is showing.
	CalendarToday,
	/// How many days the day view puts side by side, from its dropdown.
	CalendarDayColumns(u32),
	/// Open or close a month picker.
	CalendarMonthToggled(MonthPicker),
	/// Move a month picker by a number of months, positive or negative.
	CalendarMonthShift(MonthPicker, i32),
	/// A day tapped in a month picker. It moves only what that picker belongs to.
	CalendarMonthDayPicked(MonthPicker, chrono::NaiveDate),
}

/// Tasks: dragging, completing and deleting them.
// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum TaskMessage {
	TaskDragMoved(window::Id, iced::Point),
	WeekDragScroll,
	TaskDragReleased(window::Id),
	TaskDragDropped(String, Option<Box<Message>>),
	/// What dropping the task here would do: the task, the plan view point
	/// that was asked about, and the drop it answered with.
	TaskDragHovered(String, iced::Point, Option<Box<Message>>),
	/// Tick a Google Task off, or put it back.
	TaskToggled(String),
	/// Ignore a task, or restore an ignored task to active.
	TaskIgnoreToggled(String),
	TaskCompletionSaved(
		String,
		timeblocking::TaskStatus,
		Result<calendar::Event, String>,
	),
	/// Delete a single Google Task instance (one occurrence of a recurring task).
	TaskDeleteRequested(String),
	/// The user confirmed the task deletion prompt.
	TaskDeleteConfirmed(String),
	/// Google's answer to a single-task deletion.
	TaskDeleted(String, Result<(), String>),
}

/// An event that already exists: opening, moving and deleting it.
// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum EventMessage {
	/// Answer the invitation to this event.
	EventReply(String, calendar::meeting::Response),
	/// Google's answer to the reply to this event.
	EventReplied(String, Result<(), String>),
	DescriptionOpen(String),
	DescriptionEdited(editor::Action),
	DescriptionClose,
	DescriptionSave,
	EventTitleEdit,
	HabitDetailsLoaded(
		String,
		Result<(calendar::Event, calendar::EditDraft), String>,
	),
	/// The repeat schedule of an ordinary recurring event's series. Google
	/// only stores it on the master, not on the occurrence that was opened.
	SeriesRuleLoaded(
		String,
		Result<(calendar::Event, calendar::EditDraft), String>,
	),
	EventEndDateChanged(String),
	EventLabelPickerToggled,
	EventLabelDraft(String),
	EventLabelAdd,
	EventLabelPicked(String),
	EventLabelRemove(String),
	FormEdited(FormField, editor::Action),
	/// Opens an item's details, read-only unless it is being created.
	EventOpened(String),
	/// Opens an item straight into its editor.
	EventEditOpened(String),
	/// Edit on the read-only details: the open item's editor replaces them.
	EventEditStarted,
	EventClosed,
	/// The user moved or resized an event on the day grid. Preview the time,
	/// then ask for recurrence scope and guest notifications before saving.
	EventTimeChanged {
		id: String,
		start: DateTime<Local>,
		end: DateTime<Local>,
	},
	/// Google's answer to a dragged time change.
	EventTimeSaved(String, Result<(), String>),
	SleepTimeSaved(String, calendar::SaveScope, Result<calendar::Event, String>),
	/// The user clicked Delete on an event's details card. The confirmation
	/// prompt opens before anything is sent to Google.
	/// Whether the delete being confirmed emails the guests.
	EventDeleteNotify(bool),
	/// Write the dragged meeting's new time, emailing the guests or not.
	EventMoveConfirmed(bool),
	/// Choose which occurrences receive the dragged time change.
	EventMoveScoped(calendar::SaveScope),
	/// Whether the other half of the dragged event's All-day combined pair
	/// moves to the new day too.
	EventMovePaired(bool),
	/// Put the dragged meeting back.
	EventMoveCancelled,
	EventDeleteRequested(String),
	EventDeleteScoped(String, calendar::SaveScope),
	/// Delete a time block's occurrences with this scope, and the tasks and
	/// habits planned in them.
	EventDeleteWithTasks(String, calendar::SaveScope),
	/// The user confirmed the deletion prompt.
	EventDeleteConfirmed(String),
	/// The user dismissed the deletion prompt without deleting.
	EventDeleteCancelled,
	/// Google's answer to a single-event deletion.
	EventDeleted(String, Result<(), String>),
}

/// The form for a new event.
// Messages only live until the next update, so a large variant costs nothing lasting.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum EventDraftMessage {
	/// A click or drag on empty grid space asked for a new event. The chooser
	/// opens on the default calendar, spanning these times.
	EventDraftStarted {
		start: DateTime<Local>,
		end: DateTime<Local>,
	},
	/// Whether the draft block is currently being moved or resized on the grid.
	EventDraftDragging(bool),
	/// The draft block's range after moving or resizing it on the grid.
	EventDraftAdjusted {
		start: DateTime<Local>,
		end: DateTime<Local>,
	},
	/// The user confirmed the draft time range and wants to create an item there.
	EventDraftConfirmed,
	/// What the chosen range becomes was picked.
	EventDraftKindSelected(calendar::DraftKind),
	/// The chooser was dismissed without saving.
	EventDraftCancelled,
	/// Write the chosen range to Google as a time block.
	EventDraftSaveRequested,
	/// Google's answer to creating the time block, carrying the chip to draw.
	EventDraftSaved(Result<calendar::Event, String>),
}

/// The form for editing an event.
#[derive(Debug, Clone)]
pub enum EventEditMessage {
	ColorChanged(String),
	/// Open or close the color dropdown under an item's kind chip.
	ColorMenuToggled(String),
	ColorMenuClosed,
	ConversionRequested(String),
	ConversionConfirmed,
	ConversionCancelled,
	ConversionFinished(String, Result<Box<calendar::Event>, String>),
	EventEditDeadlineChanged(String),
	EventEditDeleteMenuToggled,
	EventEditOptions(calendar::event_options::Action),

	/// The user asked to edit an existing event, from the details card.
	EventEditRequested(String),
	/// The edited event's title was changed.
	EventEditTitleChanged(String),
	EventEditProjects(calendar::projects::Action),
	/// The edited event's description was changed.
	EventEditDescriptionChanged(String),
	/// The edited event's date was changed, as `YYYY-MM-DD`.
	EventEditDateChanged(String),
	/// The edited event's start field was edited, as `HH:MM`.
	EventEditStartChanged(String),
	/// The edited event was set to start at the current time, as `HH:MM`. An
	/// end the start has gone past follows it.
	EventEditStartNow(String),
	/// The edited event's end field was edited, as `HH:MM`.
	EventEditEndChanged(String),
	/// The edited event's length was stepped, in minutes; the end follows.
	EventEditLengthChanged {
		minutes: i64,
		track_limit: i64,
	},
	/// The edited event's All-day control was moved: Intraday, Intraday &
	/// All-day or All-day.
	EventEditAllDayMode(calendar::all_day::Mode),
	/// A change was made in the edited event's shared repeat controls.
	EventEditRecurrence(crate::recurrence::Action),
	/// Show the edited event's repeat preview from this month, or close it.
	EventEditRepeatPreview(Option<chrono::NaiveDate>),
	/// A calendar was chosen for the edited event, staged until Save.
	EventEditCalendarSelected(String),
	/// The edited event's calendar dropdown was opened or dismissed.
	EventEditCalendarDropdownToggled,
	/// The edit-event popup was dismissed without saving.
	EventEditCancelled,
	/// Write the edited event to Google.
	EventEditSaveRequested,
	EventEditHiddenToggled(bool),
	EventEditSaveMenuToggled,
	EventEditSaveScoped(calendar::SaveScope),
	/// Google's answer to updating the event.
	EventEditSaved(Result<calendar::all_day::Saved, String>),
	/// The answer to creating the event being filled in.
	EventEditCreated(Result<Box<calendar::Event>, String>),
	EventEditMeeting(calendar::meeting::Action),
}

/// The parts of a play request that survive the trip through rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaySpec {
	pub gain: f32,
	pub repeats: u8,
	pub fade_in: Duration,
}

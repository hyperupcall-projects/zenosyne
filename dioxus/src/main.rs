//! Zenosyne's Dioxus app.
//!
//! Do is the day's calendar, Plan shows a day, multiple days or month,
//! Tasks holds the Unfinished, Inbox, Today and Backlog lists,
//! More holds the notepad and other pages, and
//! Settings the settings. Tapping an item opens a sheet that edits it; a time
//! block first lists its assigned tasks.

zenosyne_core::init_test_storage!();

mod about;
mod agenda;
mod ai_input;
mod alarms;
#[cfg(target_os = "android")]
mod android_logging;
mod app;
mod assist;
mod back;
mod block_planner;
mod calendar_data;
mod calendar_gestures;
mod choice_sheet;
mod create;
mod dashboards;
mod day;
mod day_layout;
mod day_picker;
mod editor;
mod fan;
mod fitness;
mod focus;
mod food;
mod habits;
mod habits_charts;
mod life;
mod me;
mod measurements;
mod media_input;
mod metrics;
mod more;
mod motion;
mod notes;
mod page_tabs;
mod page_title;
mod people;
mod plan;
mod reminders;
mod repeat;
mod schedule;
mod scratch;
mod screen_time;
mod sealed_token;
mod search;
mod setup;
mod sleep;
mod sleep_alarms;
mod sleep_automations;
mod style;
mod summary;
mod task_bulk;
mod task_list;
mod time_span;
mod tracker_nav;
mod travel;
mod warnings;
#[cfg(any(target_os = "android", test))]
mod widget;

use chrono::{Datelike, Months, NaiveDate};
use dioxus::prelude::*;
// Dioxus's prelude re-exports an older JNI; use our direct dependency.
#[cfg(target_os = "android")]
use ::jni;
use zenosyne_core::calendar::date_button::DateButton;
use zenosyne_core::calendar::first_day::FirstDayOfWeek;
use zenosyne_core::calendar::holidays;
use zenosyne_core::calendar::search::Search;
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::config::CalendarSettings;
use zenosyne_core::theme as look;
use zenosyne_core::timeblocking as tb;
use zenosyne_core::unresolved::Kind as UnresolvedKind;

use back::Back;
use day::{DayModel, DaySummary, EditContext, TimeBlock, TimedEvent};
use plan::{PlanView, TaskTab};

/// Default height of one hour on the timeline, in pixels.
const HOUR_HEIGHT: f32 = 60.0;
/// The shortest an event is drawn, so a finger can land on it.
const EVENT_MIN_HEIGHT: f32 = 22.0;
/// The line heights of an event's title and time in the stylesheet.
const TITLE_LINE: f32 = 16.0;
const TIME_LINE: f32 = 15.0;

/// A page's timeline, whose place is kept while another page is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TimelinePane {
	/// The Agenda's.
	Day,
	/// The planner's.
	Plan,
}

/// Puts a timeline that just came into view back where it was left if `recall`
/// is set, and otherwise puts the current time in its middle. False if there
/// is no timeline yet.
async fn place_timeline(pane: TimelinePane, recall: bool) -> bool {
	let pane = match pane {
		TimelinePane::Day => "day",
		TimelinePane::Plan => "plan",
	};
	let script = include_str!("timeline_scroll.js");
	let script =
		format!("{script}\nreturn await window.__timelineScroll.place('{pane}', {recall});");
	matches!(document::eval(&script).join::<bool>().await, Ok(true))
}

#[cfg(not(target_os = "android"))]
fn main() {
	zenosyne_core::logging::init("dioxus-desktop");
	zenosyne_core::database_sync::start();
	dioxus::LaunchBuilder::desktop()
		.with_cfg(
			dioxus::desktop::Config::new()
				.with_window(
					dioxus::desktop::WindowBuilder::new()
						.with_title("Zenosyne — Day")
						.with_inner_size(dioxus::desktop::LogicalSize::new(1180.0, 900.0))
						.with_min_inner_size(dioxus::desktop::LogicalSize::new(760.0, 560.0)),
				)
				.with_menu(None::<dioxus::desktop::muda::Menu>)
				.with_background_color(window_background()),
		)
		.launch(App);
}

/// What shows before the first paint: the default light scheme's page color.
#[cfg(not(target_os = "android"))]
fn window_background() -> (u8, u8, u8, u8) {
	let [red, green, blue, alpha] = look::Scheme::Light
		.extended()
		.background
		.base
		.color
		.into_rgba8();
	(red, green, blue, alpha)
}

#[cfg(target_os = "android")]
fn main() {
	start_android_logging("android");
	zenosyne_core::database_sync::start();
	// Dioxus disables the context menu by default in release builds by injecting
	// a document-wide `contextmenu` handler that calls `preventDefault()`. On
	// Android the long-press text-selection and paste UI *is* the context menu,
	// so that would leave the OAuth client ID and secret fields with no way to
	// paste. Keep the context menu so those fields work.
	dioxus::LaunchBuilder::new()
		.with_cfg(dioxus::mobile::Config::new().with_disable_context_menu(false))
		.launch(App);
}

#[cfg(target_os = "android")]
fn start_android_logging(component: &'static str) {
	let files = prepare_android_storage();
	forward_output_to_logcat();
	if let Some(files) = files {
		zenosyne_core::logging::init_android(&files, component);
	} else {
		zenosyne_core::logging::init(component);
		log::warn!("Could not resolve Android's private files directory");
	}
}

/// Android sends a native library's stdout and stderr to /dev/null, which
/// hides every `eprintln!` and panic message. Pipe both into logcat, line by
/// line, under the "Zenosyne" tag. Starts threads, so call it after
/// `prepare_android_storage`.
#[cfg(target_os = "android")]
fn forward_output_to_logcat() {
	use std::ffi::{CString, c_char, c_int};
	use std::io::{BufRead, BufReader};
	use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

	#[link(name = "log")]
	unsafe extern "C" {
		fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
	}
	const INFO: c_int = 4;
	const WARN: c_int = 5;

	static FORWARDED: std::sync::Once = std::sync::Once::new();
	FORWARDED.call_once(|| {
		for (target, priority) in [(libc::STDOUT_FILENO, INFO), (libc::STDERR_FILENO, WARN)] {
			let mut ends = [0; 2];
			// SAFETY: `ends` has room for the two descriptors `pipe` writes.
			if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
				continue;
			}
			// SAFETY: `pipe` succeeded, so both are open and owned only here.
			let (read, write) =
				unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
			// Start the reader first: redirecting into a pipe nobody reads
			// would fail every later write to stdout or stderr.
			let reader = std::thread::Builder::new()
				.name("logcat".into())
				.spawn(move || {
					let mut lines = BufReader::new(std::fs::File::from(read));
					let mut line = Vec::new();
					while lines
						.read_until(b'\n', &mut line)
						.is_ok_and(|read| read > 0)
					{
						let text = String::from_utf8_lossy(&line).trim_end().replace('\0', "");
						if let Ok(text) = CString::new(text) {
							// SAFETY: both are valid NUL-terminated strings.
							unsafe {
								__android_log_write(priority, c"Zenosyne".as_ptr(), text.as_ptr())
							};
						}
						line.clear();
					}
				});
			if reader.is_ok() {
				// SAFETY: `write` is open; `dup2` atomically replaces `target`,
				// and dropping `write` afterwards leaves that copy open.
				unsafe { libc::dup2(write.as_raw_fd(), target) };
			}
		}
	});
}

/// Point the shared data layer at the app's private internal storage.
#[cfg(target_os = "android")]
fn prepare_android_storage() -> Option<std::path::PathBuf> {
	let (files, cache) = android_storage_dirs()?;

	let config = files.join("config");
	let data = files.join("data");
	let state = files.join("state");
	for directory in [&config, &data, &state, &cache] {
		let _ = std::fs::create_dir_all(directory);
	}

	// SAFETY: this runs before the Dioxus runtime starts any threads.
	unsafe {
		std::env::set_var("HOME", &files);
		std::env::set_var("XDG_CONFIG_HOME", &config);
		std::env::set_var("XDG_DATA_HOME", &data);
		std::env::set_var("XDG_STATE_HOME", &state);
		std::env::set_var("XDG_CACHE_HOME", &cache);
	}
	Some(files)
}

#[cfg(target_os = "android")]
fn android_storage_dirs() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
	use jni::{jni_sig, jni_str, objects::JObject};

	let context = std::panic::catch_unwind(|| ndk_context::android_context()).ok()?;
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	vm.attach_current_thread(|env| -> jni::errors::Result<_> {
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let files = env
			.call_method(
				&activity,
				jni_str!("getFilesDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let cache = env
			.call_method(
				&activity,
				jni_str!("getCacheDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let files = java_file_path(env, &files)?;
		let cache = java_file_path(env, &cache)?;
		Ok((files, cache))
	})
	.ok()
}

#[cfg(target_os = "android")]
fn java_file_path(
	env: &mut jni::Env<'_>,
	file: &jni::objects::JObject<'_>,
) -> jni::errors::Result<std::path::PathBuf> {
	use jni::{jni_sig, jni_str, objects::JString};

	let path = env
		.call_method(
			file,
			jni_str!("getAbsolutePath"),
			jni_sig!("()Ljava/lang/String;"),
			&[],
		)?
		.l()?;
	let path = JString::cast_local(env, path)?;
	Ok(std::path::PathBuf::from(path.try_to_string(env)?))
}

/// Setup until it is finished, then the app itself.
#[component]
fn App() -> Element {
	let mut finished = use_signal(|| setup::Progress::load().finished);
	use_context_provider(|| setup::Finished(finished));
	back::provide();
	if finished() {
		rsx! {
			app::Main {}
			assist::Peek {}
		}
	} else {
		rsx! { setup::SetupFlow { on_finish: move |_| finished.set(true) } }
	}
}

enum NavIcon {
	Masonry,
	Calendar,
	Tasks,
	Plan(look::plan_layout::PlanLayout),
	/// How many of the tree's clusters are open.
	Life(usize),
	Settings,
}

/// The green check, with its two lines marked so they can be drawn in.
static TASKS_SVG: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
	let check = zenosyne_core::motion::icon::Icon::Tasks.class(1);
	include_str!("../../assets/tasks.svg").replace(
		"<path d=\"m21 3",
		&format!("<path class=\"{check}\" pathLength=\"1\" d=\"m21 3"),
	)
});

/// Navbar icons use the desktop's 24-unit drawings. The `mv-` classes are the
/// parts that move when the button is pressed; `style.rs` has their rules.
fn nav_icon(icon: NavIcon) -> Element {
	use look::{calendar_page, life_tree, settings_sliders};
	use zenosyne_core::more_menu::{MASONRY_TILE_RADIUS, MASONRY_TILES};
	use zenosyne_core::motion::{growth, icon::Icon as Moves};

	let drawing = match icon {
		NavIcon::Tasks => {
			return rsx! {
				span { aria_hidden: "true", class: Moves::Tasks.class(0), dangerous_inner_html: TASKS_SVG.as_str() }
			};
		}
		NavIcon::Masonry => rsx! {
			for (index, (item, [x, y, width, height])) in MASONRY_TILES.into_iter().enumerate() {
				rect {
					class: Moves::More.class(index),
					x, y, width, height, rx: MASONRY_TILE_RADIUS,
					fill: "var(--more-{item.slug()})", stroke: "none",
				}
			}
		},
		NavIcon::Calendar => {
			let [x, y, width, height] = calendar_page::HEADER;
			rsx! {
				rect { class: Moves::Agenda.class(0), x, y, width, height, rx: calendar_page::HEADER_RADIUS, fill: "var(--calendar-header)", stroke: "none" }
				for (index, [x, y, width, height]) in calendar_page::RINGS.into_iter().enumerate() {
					rect { class: Moves::Agenda.class(1 + index), x, y, width, height, rx: calendar_page::RING_RADIUS, fill: "currentColor", stroke: "none" }
				}
				for (index, ([x, y, width, height], accent)) in calendar_page::DAYS.into_iter().enumerate() {
					rect {
						class: Moves::Agenda.class(1 + calendar_page::RINGS.len() + index),
						x, y, width, height, rx: calendar_page::DAY_RADIUS, stroke: "none",
						fill: match accent {
							Some(calendar_page::Accent::Today) => "var(--calendar-today)",
							Some(calendar_page::Accent::Event) => "var(--calendar-event)",
							None => "currentColor",
						},
						opacity: if accent.is_some() { 1.0 } else { calendar_page::PLAIN_DAY_ALPHA },
					}
				}
			}
		}
		NavIcon::Plan(layout) => {
			use look::plan_layout::{PLAIN_ALPHA, Paint};
			rsx! {
				for (index, &(shape, paint)) in layout.parts().iter().enumerate() {
					path {
						class: Moves::Plan(layout).class(index),
						d: more::svg_path(shape),
						stroke: "none",
						fill: match paint {
							Paint::Plain => "currentColor",
							Paint::Today => "var(--calendar-today)",
							Paint::Event => "var(--calendar-event)",
						},
						opacity: if paint == Paint::Plain { PLAIN_ALPHA } else { 1.0 },
					}
				}
			}
		}
		NavIcon::Life(open) => rsx! {
			path { d: "M11 23H12.9L12.4 9H11.6Z", fill: "currentColor", stroke: "none" }
			path { d: "M11.9 18.2Q9 17.6 7.6 13.6M12.3 17.2Q15 16.8 16.6 13.4", stroke_width: "1.1" }
			g { class: Moves::Life.class(1),
				for (index, (x, y, radius, shade)) in life_tree::LEAVES.into_iter().enumerate() {
					circle {
						class: "life-leaf",
						"data-open": growth::is_open(index, open).to_string(),
						cx: x, cy: y, r: radius, fill: "var(--life-leaf-{shade})", stroke: "none",
					}
				}
			}
		},
		NavIcon::Settings => rsx! {
			for (index, slider) in settings_sliders::SLIDERS.into_iter().enumerate() {
				line {
					class: Moves::Settings.class(3 * index),
					x1: slider.active_track().0,
					y1: slider.y,
					x2: slider.active_track().1,
					y2: slider.y,
					stroke: "var(--settings-slider-{index})",
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
				line {
					class: Moves::Settings.class(3 * index + 1),
					x1: slider.rest_track().0,
					y1: slider.y,
					x2: slider.rest_track().1,
					y2: slider.y,
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
				circle {
					class: Moves::Settings.class(3 * index + 2),
					cx: slider.knob_x,
					cy: slider.y,
					r: settings_sliders::KNOB_RADIUS,
					stroke: "var(--settings-slider-{index})",
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
			}
		},
	};
	rsx! {
		svg {
			width: "24", height: "24", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{drawing}
		}
	}
}

/// Resolve display-only deadline chips and note links to their stored entry.
fn linked_event(snapshot: calendar::Snapshot, id: &str) -> Option<Event> {
	let id = calendar::deadline::source_id(id);
	snapshot.events.into_iter().find(|event| {
		event.id == id
			|| event
				.details
				.task_data
				.as_ref()
				.is_some_and(|data| data.id.to_string() == id)
	})
}

#[derive(Clone)]
enum PendingOpen {
	Linked(String),
	Widget { id: String, calendar: String },
}

impl PendingOpen {
	fn find(&self, snapshot: calendar::Snapshot) -> Option<Event> {
		match self {
			Self::Linked(id) => linked_event(snapshot, id),
			Self::Widget { id, calendar } => snapshot
				.events
				.into_iter()
				.find(|event| &event.id == id && &event.calendar_id == calendar),
		}
	}
}

/// Moves the view to another day.
#[derive(Clone, Copy)]
struct DayNav {
	current_day: Signal<NaiveDate>,
	selected_block: Signal<Option<String>>,
	scrolled: Signal<bool>,
	follow_today: Signal<bool>,
	/// Going somewhere else drops whatever was waiting to open.
	pending_open: Signal<Option<PendingOpen>>,
}

impl DayNav {
	fn go_to(mut self, day: NaiveDate, follow_today: bool) {
		self.current_day.set(day);
		self.selected_block.set(None);
		self.scrolled.set(false);
		self.follow_today.set(follow_today);
		self.pending_open.set(None);
	}

	/// Goes to the day of something in view elsewhere. If that is the day
	/// already shown, its timeline stays where it was scrolled.
	fn show(mut self, day: NaiveDate, follow_today: bool) {
		let scrolled = *self.scrolled.peek() && *self.current_day.peek() == day;
		self.go_to(day, follow_today);
		self.scrolled.set(scrolled);
	}
}

/// Where the navigation is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
	/// The day's calendar.
	Do,
	/// The period being planned.
	Plan,
	/// Unfinished, Inbox, Today and Backlog.
	Tasks,
	Habits,
	Life,
	/// Quick menu → Screen time.
	ScreenTime,
	/// Quick menu → Food Tracker.
	Food,
	/// Quick menu → Cardio.
	Fitness,
	/// Quick menu → Strength.
	Strength,
	/// Quick menu → Flow.
	Flow,
	/// Quick menu → Notes.
	Notes,
	/// Quick menu → People.
	People,
	/// More → Dashboards.
	Dashboards,
	/// More → Measurements.
	Measurements,
	Settings,
}

impl Page {
	/// Where the page is among the others, from left to right as the
	/// navigation has them, so it slides in from that side.
	fn place(self) -> usize {
		match self {
			Self::Do => 0,
			Self::Tasks => 1,
			Self::Plan => 2,
			Self::Habits
			| Self::ScreenTime
			| Self::Food
			| Self::Fitness
			| Self::Strength
			| Self::Flow
			| Self::Notes
			| Self::People
			| Self::Dashboards
			| Self::Measurements => 3,
			Self::Life => 4,
			Self::Settings => 5,
		}
	}
}

/// The tabs of the View sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ViewTab {
	Calendars,
	Filter,
	Other,
}

/// Chooses what Plan plans, as the desktop's Plan button and menu do.
#[derive(Clone, Copy)]
struct PlanNav {
	page: Signal<Page>,
	view: Signal<PlanView>,
	menu_open: Signal<bool>,
	plan_anchor: Signal<NaiveDate>,
	current_day: Signal<NaiveDate>,
}

impl PlanNav {
	/// Open the selected period, starting a range from the day in view.
	fn choose(mut self, view: PlanView) {
		let was_planning = *self.page.peek() == Page::Plan;
		let changed = *self.view.peek() != view;
		self.menu_open.set(false);
		self.view.set(view);
		if changed || !was_planning {
			self.plan_anchor.set(*self.current_day.peek());
		}
		self.page.set(Page::Plan);
	}
}

/// One of the task lists, over everything loaded with its local edits.
fn task_list(
	tab: TaskTab,
	snapshot: &calendar::Snapshot,
	config: Signal<zenosyne_core::config::Config>,
	signed_in: bool,
	revision: Signal<u32>,
	editing: Signal<Option<Event>>,
) -> Element {
	let context = EditContext::new(&config.read(), snapshot);
	rsx! {
		task_list::TaskList { tab, config, context, signed_in, revision, editing }
	}
}

/// Back, today and forward, as on the desktop: rounded chevrons either side
/// of a ring with a dot at its centre, "you are here".
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
	Back,
	Today,
	Forward,
}

/// A step icon, drawn in the button's text color.
fn step_icon(step: Step) -> Element {
	let shape = match step {
		Step::Back => rsx! { path { d: "M15 5 L8 12 L15 19" } },
		Step::Forward => rsx! { path { d: "M9 5 L16 12 L9 19" } },
		Step::Today => rsx! {
			circle { cx: "12", cy: "12", r: "7.5", stroke_width: "2" }
			circle { cx: "12", cy: "12", r: "3", fill: "currentColor", stroke: "none" }
		},
	};
	rsx! {
		svg {
			class: "step-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.4",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{shape}
		}
	}
}

/// Back a day, to today and forward a day, beside the day's picker. A
/// little smaller than the buttons around them so the header fits a phone.
fn day_steps(selected: NaiveDate, today: NaiveDate, nav: DayNav) -> Element {
	let go = move |day: NaiveDate| nav.go_to(day, day == today);
	rsx! {
		div { class: "step-group", role: "group", aria_label: "Move through days",
			button { class: "btn step", title: "Previous day", aria_label: "Previous day",
				onclick: move |_| go(selected - chrono::Duration::days(1)),
				{step_icon(Step::Back)}
			}
			button { class: "btn step", title: "Today", aria_label: "Today",
				onclick: move |_| go(today),
				{step_icon(Step::Today)}
			}
			button { class: "btn step", title: "Next day", aria_label: "Next day",
				onclick: move |_| go(selected + chrono::Duration::days(1)),
				{step_icon(Step::Forward)}
			}
		}
	}
}

/// What picking a day in a month picker moves.
#[derive(Clone, Copy)]
pub(crate) enum Pick {
	/// The day in view.
	Day(DayNav),
	/// The first day of a planning window.
	Anchor(Signal<NaiveDate>),
}

impl Pick {
	fn pick(self, day: NaiveDate, today: NaiveDate) {
		match self {
			Self::Day(nav) => nav.go_to(day, day == today),
			Self::Anchor(mut anchor) => anchor.set(day),
		}
	}
}

/// The width of a date button's widest text, for the stylesheet to add its
/// padding to, so the buttons after it stay put as the date changes.
pub(crate) fn date_button_width(kind: DateButton) -> String {
	format!("--date-width:{:.2}em", kind.width_in_ems())
}

/// The picker button, labelled with what is in view, and the month it opens:
/// the desktop's way between days and ranges. The month is named on the left,
/// with a month back, today and a month forward on the right; `preview`
/// marks the days of the range in view.
#[allow(clippy::too_many_arguments)]
pub(crate) fn month_picker(
	label: String,
	selected: NaiveDate,
	preview: Vec<NaiveDate>,
	shows_today: bool,
	today: NaiveDate,
	first_day: FirstDayOfWeek,
	mut open: Signal<bool>,
	mut shown: Signal<NaiveDate>,
	pick: Pick,
) -> Element {
	let month = shown();
	let days = if open() {
		calendar::month_grid(month, first_day)
	} else {
		Vec::new()
	};
	let cells = days.into_iter().map(move |day| {
		let mut class = String::from("month-day");
		if day.month() != month.month() {
			class.push_str(" outside");
		}
		if preview.contains(&day) {
			class.push_str(" in-range");
		}
		if day == selected && preview.is_empty() {
			class.push_str(" selected");
		}
		if day == today {
			class.push_str(" today");
		}
		let number = day.day();
		let holidays = holidays::on(day);
		let holiday = holidays.clone().next();
		let label = holiday.map(|_| {
			let mut label = number.to_string();
			for holiday in holidays.clone() {
				use std::fmt::Write;
				let _ = write!(label, ", {}, {}", holiday.name, holiday.category);
			}
			label
		});
		if holiday.is_some() {
			class.push_str(" month-holiday");
		}
		rsx! {
			button {
				key: "{day}",
				class: "{class}",
				aria_label: label,
				onclick: move |_| {
					open.set(false);
					pick.pick(day, today);
				},
				if let Some(holiday) = holiday {
					span {
						class: "month-holiday-icon",
						aria_hidden: "true",
						style: "color: {css_color(holiday.color)}",
						dangerous_inner_html: holiday.svg,
					}
					span { class: "month-holiday-number", "{number}" }
					span { class: "month-holiday-tooltip", role: "tooltip", hidden: true,
						for holiday in holidays {
							span { key: "{holiday.name}",
								strong { "{holiday.name}" }
								small { "{holiday.category}" }
							}
						}
					}
				} else {
					"{number}"
				}
			}
		}
	});
	let picker = open().then(|| {
		let heading = calendar::month_heading(month);
		rsx! {
			Back { undo: move |()| open.set(false) }
			div { class: "month-dismiss", onclick: move |_| open.set(false) }
			div { class: "month-picker", role: "dialog", aria_label: "Choose a day",
				div { class: "month-head",
					span { class: "month-name", "{heading}" }
					button {
						class: "btn icon",
						title: "Previous month",
						aria_label: "Previous month",
						onclick: move |_| {
							if let Some(previous) = month.checked_sub_months(Months::new(1)) {
								shown.set(previous);
							}
						},
						{step_icon(Step::Back)}
					}
					button {
						class: "btn icon",
						title: "Today",
						aria_label: "Today",
						onclick: move |_| {
							open.set(false);
							pick.pick(today, today);
						},
						{step_icon(Step::Today)}
					}
					button {
						class: "btn icon",
						title: "Next month",
						aria_label: "Next month",
						onclick: move |_| {
							if let Some(next) = month.checked_add_months(Months::new(1)) {
								shown.set(next);

							}
						},
						{step_icon(Step::Forward)}
					}
				}
				div { class: "month-grid",
					for weekday in first_day.short_labels() {
						span { key: "{weekday}", class: "month-weekday", "{weekday}" }
					}
					{cells}
				}
			}
		}
	});

	rsx! {
		div { class: "month-anchor",
			button {
				class: if shows_today { "btn date-button today" } else if open() { "btn date-button primary" } else { "btn date-button" },
				aria_expanded: open().to_string(),
				onclick: move |_| {
					if !open() {
						shown.set(calendar::first_of_month(selected));
					}
					open.set(!open());
				},
				style: date_button_width(DateButton::Day),
				"{label}"
			}
			{picker}
		}
	}
}

/// Whether a calendar row offers the desktop's completion checkbox: a task, or
/// a habit occurrence. Deadline markers and hidden details stay plain.
pub(crate) fn shows_completion(event: &Event, search: &Search) -> bool {
	!search.hides_details(event)
		&& !calendar::deadline::is_marker(event)
		&& (event.is_task() || event.details.habit)
}

/// The checkbox for one task or habit, on the right of its row.
pub(crate) fn completion_control(event: &Event) -> Element {
	let event = event.clone();
	rsx! { EventCheck { key: "{event.id}:{event.completed}", event } }
}

/// Toggles completion without opening the event. The tick follows the press
/// immediately, then the calendar reloads the saved copy.
#[component]
fn EventCheck(
	event: Event,
	#[props(default)] words: bool,
	#[props(default)] on_toggle: Option<EventHandler<()>>,
	#[props(default)] shared_state: Option<(Signal<bool>, Signal<bool>)>,
) -> Element {
	let incoming = event.completed;
	let shown = use_signal(move || incoming);
	let busy = use_signal(|| false);
	let (mut shown, mut busy) = shared_state.unwrap_or((shown, busy));
	// Keep the optimistic tick until the reloaded event agrees, including after
	// the save finishes and before that reload lands.
	let checked = if busy() || shown() != incoming {
		shown()
	} else {
		incoming
	};
	let label = if checked {
		"Mark incomplete"
	} else {
		"Mark complete"
	};
	let changes = try_use_context::<calendar_data::Changes>();
	let saved = event.clone();
	rsx! {
		button {
			class: if words { "timeline-primary task-primary" } else { "event-check" },
			r#type: "button",
			title: "{label}",
			aria_label: "{label}",
			aria_pressed: "{checked}",
			disabled: busy() || event.details.sending,
			onclick: move |click| {
				click.stop_propagation();
				if busy() || saved.details.sending {
					return;
				}
				let next = !checked;
				crate::motion::ticked(next, saved.details.habit);
				shown.set(next);
				if let Some(on_toggle) = on_toggle { on_toggle.call(()); }
				busy.set(true);
				let mut updated = saved.clone();
				updated.completed = next;
				updated.details.habit_completed_at =
					updated.completed.then(zenosyne_core::clock::now);
				spawn(async move {
					let result = editor::worker(move || {
						if updated.is_task() {
							calendar::set_linked_task_status(
								&updated,
								if updated.completed {
									tb::TaskStatus::Completed
								} else {
									tb::TaskStatus::Active
								},
							)
						} else {
							calendar::set_habit_completed(&updated)?;
							Ok(updated)
						}
					})
					.await;
					busy.set(false);
					match result {
						Ok(updated) => {
							crate::habits::record_completion(&updated);
							if let Some(calendar_data::Changes(mut changes)) = changes {
								changes.set(changes() + 1);
							}
						}
						Err(_) => shown.set(!next),
					}
				});
			},
			if words {
				if checked {
					{timeline_action_glyph(calendar::timeline_actions::CHECK_PATH)}
				}
				"Done"
			} else {
			span { class: "event-check-box", "aria-hidden": "true",
				svg {
					class: "event-check-tick",
					view_box: "0 0 14 14",
					fill: "none",
					stroke: "currentColor",
					stroke_width: "1.8",
					stroke_linecap: "round",
					stroke_linejoin: "round",
					path { d: "M2.8 7 L6 10.5 L11.5 3.5" }
				}
			}
			}
		}
	}
}

/// An all-day event: a full-width bar in the event's own color.
fn all_day_chip(
	event: &Event,
	settings: &CalendarSettings,
	event_palette: &style::EventPalette,
	calendars: &[calendar::Calendar],
	editing: Signal<Option<Event>>,
	search: &Search,
) -> Element {
	let mut editing = editing;
	let opened = event.clone();
	let selected = editing.with(|open| open.as_ref().is_some_and(|open| open.id == event.id));
	let color = day::display_color(event, settings, calendars, search);
	let style = event_palette.style(color);
	let title = if event.completed && !search.hides_details(event) {
		format!("✓ {}", event.title)
	} else {
		day::display_title(event, search)
	};
	let completable = shows_completion(event, search);
	let (invitation, replying) = calendar_data::reply_look(event);
	let sending = event.details.sending || replying;
	let chip_class = if invitation && !search.hides_details(event) {
		"all-day-chip invitation"
	} else {
		"all-day-chip"
	};
	let task = event.clone();
	let open_task = opened.clone();
	rsx! {
		if completable {
			div {
				class: "all-day-chip has-check",
				"data-sending": sending,
				"data-unsynced": event.details.unsynced,
				"data-event-selected": selected,
				style: "{style}",
				title: "{title}",
				button {
					class: "event-open",
					r#type: "button",
					disabled: sending,
					onclick: move |_| editing.set(Some(open_task.clone())),
					"{title}"
				}
				{completion_control(&task)}
			}
		} else {
			button {
				class: chip_class,
				"data-sending": sending,
				"data-unsynced": event.details.unsynced,
				"data-event-selected": selected,
				disabled: sending,
				style: "{style}",
				title: "{title}",
				onclick: move |_| editing.set(Some(opened.clone())),
				"{title}"
			}
		}
	}
}

#[allow(clippy::too_many_arguments)]
fn timeline(
	model: &DayModel,
	travel: &[day::TravelBox],
	settings: &CalendarSettings,
	event_palette: &style::EventPalette,
	marks: Marks,
	time_format: TimeFormat,
	open_block: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	sleep_timer: SleepTimer,
	zoom: f32,
	search: &Search,
	preview: bool,
) -> Element {
	let grid_height = scaled_px(24.0 * HOUR_HEIGHT);
	let hours: Vec<Element> = (0..24u32)
		.map(|row| {
			let top = scaled_px(row as f32 * HOUR_HEIGHT);
			let label = time_format::hour(day::hour_at(model.hour_start, row), time_format);
			rsx! {
				span {
					key: "label-{row}",
					class: "hour-label",
					style: "top: calc({top} + 2px);",
					"{label}"
				}
			}
		})
		.collect();
	// The all-day lane's bottom border already marks the start of the day.
	let lines: Vec<Element> = (1..24u32)
		.map(|row| {
			let top = scaled_px(row as f32 * HOUR_HEIGHT);
			rsx! {
				div { key: "line-{row}", class: "hour-line", style: "top: {top};" }
			}
		})
		.collect();
	let width = day_layout::grid_width();
	let when = |event: &Event| event_when(event, time_format);
	let marked = |timed: &TimedEvent| marks.of(&timed.event, settings, search);
	let facts = day_layout::Facts {
		search,
		when: &when,
		marks: &marked,
	};
	let arranged = day_layout::arrange(
		&model.timed,
		travel,
		HOUR_HEIGHT * zoom / 60.0,
		width.map(|width| (width, &facts)),
	);
	let mut pieces = Vec::with_capacity(model.timed.len() + travel.len());
	for &index in &arranged.order {
		let timed = &model.timed[index];
		pieces.push(timed_event_view(
			timed,
			Placement {
				placed: arranged.events[index],
				joined: arranged.event_joins[index],
				width,
			},
			event_palette,
			marked(timed),
			time_format,
			open_block,
			editing,
			sleep_timer,
			zoom,
			search,
		));
		for (trip_index, trip) in travel
			.iter()
			.enumerate()
			.filter(|(_, trip)| trip.block == index)
		{
			pieces.push(placed_travel_view(
				trip,
				arranged.trips[trip_index],
				arranged.trip_joins[trip_index],
				zoom,
				settings.travel_color(),
			));
		}
	}

	let now_line = model.now_min.map(|minutes| {
		let top = scaled_px(minutes as f32 * HOUR_HEIGHT / 60.0);
		rsx! {
			div { id: (!preview).then_some("now-line"), class: "now-line", style: "top: {top};",
				span { class: "now-dot" }
			}
		}
	});
	let empty = model.timed.is_empty().then(|| {
		rsx! {
			div { class: "timeline-empty",
				span { "Nothing scheduled on the grid for this day." }
			}
		}
	});
	let anchor_top = scaled_px(8.0 * HOUR_HEIGHT);

	let today = day::today(settings);
	// The timetables switched on, as rails between the hours and the grid.
	let timetables: Vec<_> = zenosyne_core::timetables::shown_in(settings)
		.cloned()
		.collect();
	let rails = zenosyne_core::timetables::rails_width(timetables.len());

	rsx! {
		section { id: (!preview).then_some("calendar-pane"), class: "timeline-pane", aria_label: "Schedule",
			UnresolvedBar { summary: model.summary }
			div { class: "timeline-card", style: "--timetable-rails: {rails}px;",
				div { class: "all-day-lane", aria_label: "All day",
					div { class: "day-strip-gutter", aria_hidden: "true" }
					{day_strip_date(model.day, today)}
					span { class: "day-strip-label", "All day" }
					div { class: "day-strip-items",
						for event in &model.all_day {
							{all_day_chip(event, settings, event_palette, &model.calendars, editing, search)}
						}
					}
				}
				div { class: "timeline-scroll",
					div { class: "timeline", style: "height: {grid_height};",
						div { class: "gutter", style: "height: {grid_height};", {hours.into_iter()} }
						app::timekeeping::Gutter { day: model.day, hour_start: model.hour_start, format: time_format }
						app::timetables::Rails { tables: timetables.clone(), day: model.day, hour_start: model.hour_start }
						div { class: "grid", style: "height: {grid_height};",
							"data-calendar-day": model.day.to_string(),
							"data-hour-start": model.hour_start,
							"data-clock": calendar_gestures::clock_attr(time_format),
							app::timetables::Bands { tables: timetables, day: model.day, hour_start: model.hour_start, format: time_format }
							{lines.into_iter()}
							alarms::AlarmLines { day: model.day, hour_start: model.hour_start }
							{pieces.into_iter()}
							{now_line}
							alarms::AlarmMarks { day: model.day, hour_start: model.hour_start, time_format }
							alarms::AlarmNeedle { day: model.day, hour_start: model.hour_start, time_format }
							{empty}
							if !preview {
								day_layout::MeasureGrid {}
							}
							div {
								id: (!preview).then_some("timeline-anchor"),
								class: "anchor",
								style: "top: {anchor_top};"
							}
						}
					}
				}
			}
		}
	}
}

fn day_heading(date: NaiveDate) -> String {
	date.format("%a %b %-d").to_string()
}

fn day_strip_date(date: NaiveDate, today: NaiveDate) -> Element {
	rsx! {
		span {
			class: "day-strip-date",
			aria_current: (date == today).then_some("date"),
			"{day_heading(date)}"
		}
	}
}

/// Opens the Tasks list where a kind of unresolved task is dealt with. The
/// navigation provides it; without one, as in a preview, Resolve does nothing.
#[derive(Clone, Copy)]
pub(crate) struct ResolveTasks(pub Callback<UnresolvedKind>);

/// The list under Tasks that resolves `kind`.
pub(crate) fn resolving_tab(kind: UnresolvedKind) -> TaskTab {
	match kind {
		UnresolvedKind::Unfinished => TaskTab::Overdue,
		UnresolvedKind::Inbox => TaskTab::Inbox,
		UnresolvedKind::Unslotted => TaskTab::Today,
	}
}

/// "N unresolved tasks" over the grid, outlined in the color of the most
/// pressing kind. It opens into a row per kind, each with its count and a
/// way to resolve it.
#[component]
fn UnresolvedBar(summary: DaySummary) -> Element {
	let mut open = use_signal(|| false);
	let resolve = try_use_context::<ResolveTasks>();
	let headline = summary.headline();
	let Some(urgent) = summary.most_urgent() else {
		return rsx! {
			div { class: "unresolved", "data-urgency": "clear",
				div { class: "unresolved-bar", role: "status", "{headline}" }
			}
		};
	};
	let expanded = open();
	rsx! {
		div { class: "unresolved", "data-urgency": urgency_name(urgent), "data-open": expanded,
			button {
				class: "unresolved-bar",
				r#type: "button",
				aria_expanded: expanded.to_string(),
				onclick: move |_| open.toggle(),
				span { "{headline}" }
				svg {
					class: "unresolved-chevron",
					view_box: "0 0 16 16",
					"aria-hidden": "true",
					polyline { points: "6,4 10,8 6,12" }
				}
			}
			if expanded {
				div { class: "unresolved-rows",
					for kind in UnresolvedKind::ALL {
						div {
							key: "{kind:?}",
							class: "unresolved-row",
							"data-urgency": urgency_name(kind),
							"data-empty": summary.count(kind) == 0,
								span { class: "unresolved-count", "{summary.display_count(kind)}" }
							span { class: "unresolved-label",
								"{kind.label()}"
								small { "{kind.detail()}" }
							}
							if summary.count(kind) > 0 {
								button {
									class: "btn",
									r#type: "button",
									onclick: move |_| {
										if let Some(ResolveTasks(resolve)) = resolve {
											resolve.call(kind);
										}
									},
									"Resolve"
								}
							}
						}
					}
				}
			}
		}
	}
}

/// The name the stylesheet colors a kind of unresolved task by.
fn urgency_name(kind: UnresolvedKind) -> &'static str {
	match kind {
		UnresolvedKind::Unfinished => "unfinished",
		UnresolvedKind::Inbox => "inbox",
		UnresolvedKind::Unslotted => "unslotted",
	}
}

/// The time written on an event: a sleep block says when to go to bed and rise.
fn event_when(event: &Event, time_format: TimeFormat) -> String {
	if event.details.sleep.is_some() {
		calendar::sleep::time_label(event, time_format)
	} else {
		time_format::event(event, time_format)
	}
}

/// The title an event shows: its own, unless details are hidden.
fn shown_title(timed: &TimedEvent, search: &Search) -> String {
	if search.hides_details(&timed.event) {
		calendar::search::PRIVATE_TITLE.to_owned()
	} else {
		timed.title.clone()
	}
}

/// An event's glyph, title, time and icons. `width` is how wide the event is
/// drawn, when that is known, so the time can follow a title on its line.
fn event_label(
	timed: &TimedEvent,
	height: f32,
	width: Option<f32>,
	time_format: TimeFormat,
	search: &Search,
	marked: &BlockMarks,
) -> Element {
	if timed.rail {
		let title = shown_title(timed, search);
		let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
		let top = calendar::layout::RAIL_LABEL_TOP;
		let mark_height = marked.marks().count() as f32 * 16.0;
		let count = calendar::layout::rail_label_count(
			height - top - mark_height - 4.0,
			day_layout::title_width(&title),
		);
		return rsx! {
			div { class: "event-rail", style: "padding-top:{top}px;",
				for _ in 0..count {
					span { class: "event-rail-label", aria_hidden: "true", "{title}" }
				}
				if marked.any() {
					div { class: "event-rail-marks",
						for mark in marked.marks() {
							{mark_button(mark, marked)}
						}
					}
				}
			}
		};
	}
	let when = event_when(&timed.event, time_format);
	let text = day_layout::label(
		shown_title(timed, search),
		&when,
		None,
		day_layout::EventKind::of(timed, search),
		height,
		width,
	);
	rsx! {
		div { class: "event-text",
			div {
				class: "event-title",
				style: "margin-top:{text.top}px;-webkit-line-clamp:{text.title_lines};",
				if let Some(glyph) = text.glyph {
					{glyph_icon(glyph)}
				}
				"{text.title}"
				if let Some(inline) = text.inline {
					span { class: "event-inline", "{inline}" }
				}
			}
			for time in text.times {
				div { class: "event-time", "{time}" }
			}
			if marked.any() {
				div { class: "event-marks",
					for mark in marked.marks() {
						{mark_button(mark, marked)}
					}
				}
			}
		}
	}
}

/// The glyph before a title, saying what kind of event it is, drawn as the
/// desktop draws it.
fn glyph_icon(glyph: zenosyne_core::marks::Glyph) -> Element {
	rsx! {
		svg {
			class: "event-glyph",
			"data-glyph": glyph.name(),
			view_box: "0 0 24 24",
			fill: "none",
			stroke: "currentColor",
			stroke_width: "{zenosyne_core::marks::GLYPH_STROKE}",
			stroke_linecap: "round",
			stroke_linejoin: "round",
			"aria-hidden": "true",
			"focusable": "false",
			if let Some(filled) = glyph.filled() {
				path { d: filled, fill: "currentColor" }
			}
			path { d: glyph.path() }
		}
	}
}

/// One of the icons along the bottom of an event, which opens what it marks:
/// the note over the calendar, or the location on the chosen map. Its touch
/// area reaches past the icon, as the icon alone is too small for a finger.
fn mark_button(mark: zenosyne_core::marks::Mark, marked: &BlockMarks) -> Element {
	use zenosyne_core::marks::Mark;
	let (label, note, url) = match mark {
		Mark::Note => ("Open note", marked.note.clone(), None),
		Mark::Location => ("Open location", None, marked.location.clone()),
	};
	// The grid draws outside the app too, for the widget, where there is no
	// note to open.
	let opening = try_consume_context::<notes::NoteOpening>();
	rsx! {
		span {
			class: "event-mark-hit",
			role: "button",
			"aria-label": label,
			title: label,
			onclick: move |event| {
				event.stop_propagation();
				event.prevent_default();
				if let (Some(id), Some(notes::NoteOpening(mut opening))) = (note.clone(), opening) {
					opening.set(Some(id));
				}
				if let Some(url) = url.clone() {
					notes::open_link(url);
				}
			},
			{mark_icon(mark)}
		}
	}
}

/// The drawing of one of the icons along the bottom of an event.
fn mark_icon(mark: zenosyne_core::marks::Mark) -> Element {
	rsx! {
		svg {
			class: "event-mark",
			"data-mark": mark.name(),
			view_box: "0 0 24 24",
			fill: "none",
			stroke: "currentColor",
			stroke_width: "2",
			stroke_linecap: "round",
			stroke_linejoin: "round",
			"aria-hidden": "true",
			"focusable": "false",
			path { d: mark.path() }
		}
	}
}

/// Where the grid finds what an event's bottom-left icons show: the notes
/// connected to it and the places tasks are given.
#[derive(Clone, Copy)]
pub(crate) struct Marks<'a> {
	pub notes: &'a zenosyne_core::notes::Library,
	/// The habits whose notes show on their events.
	pub habits: &'a zenosyne_core::habits::Library,
	/// The saved places, and the map a location opens on.
	pub travel: &'a zenosyne_core::places::PlaceSettings,
}

impl Marks<'_> {
	/// The note icon and location pin an event shows, and what they open.
	/// Hidden details hide both.
	pub(crate) fn of(
		&self,
		event: &Event,
		settings: &CalendarSettings,
		search: &Search,
	) -> BlockMarks {
		if search.hides_details(event) {
			return BlockMarks::default();
		}
		BlockMarks {
			note: notes::newest_note(self.notes, event, settings, self.habits),
			location: self.travel.location_url(event),
		}
	}
}

/// The icons in an event's bottom-left corner, and what pressing each opens.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct BlockMarks {
	/// The most recently changed note connected to the event.
	pub note: Option<String>,
	/// Where the event happens, as a page of the chosen map, or the link its
	/// location already is.
	pub location: Option<String>,
}

impl BlockMarks {
	/// Whether it shows the note icon and the location pin.
	pub(crate) fn shown(&self) -> (bool, bool) {
		(self.note.is_some(), self.location.is_some())
	}

	pub(crate) fn any(&self) -> bool {
		self.note.is_some() || self.location.is_some()
	}

	/// The icons, in the order they are drawn from the corner.
	pub(crate) fn marks(&self) -> impl Iterator<Item = zenosyne_core::marks::Mark> {
		let (note, location) = self.shown();
		zenosyne_core::marks::marks(note, location)
	}
}

/// The Start sleep or Finish sleep button nights offer on the grid.
#[derive(Clone, Copy)]
struct SleepTimer {
	/// A press is being saved, so the buttons wait.
	busy: bool,
	press: Callback<Event>,
}

#[allow(clippy::too_many_arguments)]
fn timed_event_view(
	timed: &TimedEvent,
	placement: Placement,
	event_palette: &style::EventPalette,
	marked: BlockMarks,
	time_format: TimeFormat,
	open_block: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	sleep_timer: SleepTimer,
	zoom: f32,
	search: &Search,
) -> Element {
	let mut editing = editing;
	let opened = timed.event.clone();
	let id = timed.event.id.clone();
	let selected = editing.with(|open| open.as_ref().is_some_and(|open| open.id == id))
		|| open_block.with(|open| open.as_ref() == Some(&id));
	let style = placed_style(
		timed,
		placement.placed,
		placement.joined,
		search,
		event_palette,
	);
	let stacked = placement.placed.inset > 0.0;
	let height = event_height(timed, zoom);
	let width = placement
		.width
		.map(|grid| placement.placed.horizontal(grid).1);
	let tooltip = format!(
		"{}\n{}\n{}",
		if search.hides_details(&timed.event) {
			calendar::search::PRIVATE_TITLE
		} else {
			&timed.title
		},
		event_when(&timed.event, time_format),
		if search.hides_details(&timed.event) {
			""
		} else {
			&timed.calendar_name
		}
	);
	let label = event_label(timed, height, width, time_format, search, &marked);
	let kind = day_layout::EventKind::of(timed, search);
	let (invitation, replying) = calendar_data::reply_look(&timed.event);
	// Locked while a change to it, or an answer to it, is on its way.
	let sending = timed.event.details.sending || replying;

	let execute = timed.event.clone();
	let plan = timed.event.clone();
	let class = if !search.hides_details(&timed.event) && invitation {
		"grid-event timeline-block invitation"
	} else {
		"grid-event timeline-block"
	};
	rsx! {
		TimedGridBlock {
			key: "{timed.event.id}",
			event: timed.event.clone(), kind: kind.actions(), class: class.to_string(), style, tooltip,
			stacked, selected, sending, rail: timed.rail,
			start_min: timed.scheduled_start_min, end_min: timed.scheduled_end_min,
			label,
			on_edit: move |_| editing.set(Some(opened.clone())),
			on_primary: move |_| {
				if kind == day_layout::EventKind::Night && calendar::sleep::can_go_to_bed(&execute, zenosyne_core::clock::now()) {
					if !sleep_timer.busy { sleep_timer.press.call(execute.clone()); }
				} else if kind == day_layout::EventKind::Night {
					editing.set(Some(execute.clone()));
				} else {
					let mut open = open_block;
					open.set(Some(execute.id.clone()));
				}
			},
			on_plan: move |_| { let mut open = open_block; open.set(Some(plan.id.clone())); },
			primary_busy: kind == day_layout::EventKind::Night && sleep_timer.busy,
		}
	}
}

/// The same timeline block and action menu on day and multi-day views.
#[component]
pub(crate) fn TimedGridBlock(
	event: Event,
	kind: calendar::timeline_actions::Kind,
	class: String,
	style: String,
	tooltip: String,
	start_min: i32,
	end_min: i32,
	label: Element,
	on_edit: EventHandler<()>,
	on_primary: EventHandler<()>,
	on_plan: EventHandler<()>,
	#[props(default)] stacked: bool,
	#[props(default)] rail: bool,
	#[props(default)] selected: bool,
	#[props(default)] sending: bool,
	#[props(default)] primary_busy: bool,
) -> Element {
	use calendar::timeline_actions::Kind;
	let (focus, sleep) = app::timeline_controls_context();
	let can_start_sleep =
		kind == Kind::Sleep && calendar::sleep::can_go_to_bed(&event, zenosyne_core::clock::now());
	let display_title = tooltip.lines().next().unwrap_or_default().to_owned();
	let rail_name = rail.then(|| display_title.clone());
	let primary_event = event.clone();
	let primary = move |()| {
		if kind == Kind::TimeBlock {
			if let Some(focus) = focus {
				focus.call(primary_event.clone());
			} else {
				on_primary.call(());
			}
		} else if can_start_sleep && let Some(timer) = sleep {
			if !timer.busy {
				timer.press.call(primary_event.clone());
			}
		} else {
			on_primary.call(());
		}
	};
	let busy = primary_busy || (can_start_sleep && sleep.is_some_and(|timer| timer.busy));
	let primary_width = kind.primary_width();
	let controls_width = primary_width + calendar::timeline_actions::MENU_WIDTH + 4.0;
	rsx! {
		div {
			class, style: "{style};--timeline-primary-width:{primary_width}px;--timeline-controls-width:{controls_width}px;",
			"data-sending": sending, "data-unsynced": event.details.unsynced, "data-event-selected": selected,
			"data-stacked": stacked.then_some("true"),
			"data-event-rail": rail.then_some("true"),
			"data-calendar-event": event.id.clone(), "data-event-calendar": event.calendar_id.clone(),
			"data-draggable": calendar_gestures::can_drag(&event).to_string(),
			"data-start-min": start_min, "data-end-min": end_min,
			"data-duration": (event.end - event.start).num_minutes(),
			"data-before-start": event.start.timestamp(), "data-before-end": event.end.timestamp(),
			button {
				class: "timeline-open", r#type: "button", disabled: sending,
				aria_label: rail_name,
				title: "{tooltip}",
				onclick: move |_| on_edit.call(()),
				{label}
			}
			TimelineActions {
				key: "{event.id}:{event.completed}",
				event: event.clone(), kind, display_title, disabled: sending, primary_busy: busy,
				on_primary: primary, on_edit, on_plan,
			}
		}
	}
}

#[component]
fn TimelineActions(
	event: Event,
	kind: calendar::timeline_actions::Kind,
	display_title: String,
	disabled: bool,
	primary_busy: bool,
	on_primary: EventHandler<()>,
	on_edit: EventHandler<()>,
	on_plan: EventHandler<()>,
) -> Element {
	use calendar::timeline_actions::{CHECK_PATH, EDIT_PATH, Kind};
	let menu_id = use_hook(|| {
		static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
		format!(
			"timeline-actions-{}",
			NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
		)
	});
	let button_target = menu_id.clone();
	let close_id = menu_id.clone();
	let close = move || {
		let id = serde_json::to_string(&close_id).unwrap();
		let _ = document::eval(&format!("document.getElementById({id})?.hidePopover()"));
	};
	let close_primary = close.clone();
	let close_task = close.clone();
	let close_plan = close.clone();
	let close_edit = close.clone();
	let task = event.clone();
	let incoming = event.completed;
	let checked = use_signal(move || incoming);
	let saving = use_signal(|| false);
	rsx! {
		div { class: "timeline-controls",
			if let Some(label) = kind.primary() {
				div { class: "timeline-action-primary",
					if kind.is_task() {
						EventCheck { key: "{event.id}:{event.completed}", event: event.clone(), words: true, shared_state: (checked, saving) }
					} else {
						button { class: "timeline-primary", r#type: "button", disabled: disabled || primary_busy,
							onclick: move |click| { click.stop_propagation(); on_primary.call(()); },
							if kind.shows_check() {
								{timeline_action_glyph(CHECK_PATH)}
							}
							"{label}"
						}
					}
				}
			}
			button {
				class: "timeline-more", r#type: "button", disabled,
				aria_label: "More actions for {display_title}", "popovertarget": menu_id.clone(),
				onclick: move |click| {
					click.stop_propagation();
					click.prevent_default();
					let id = serde_json::to_string(&button_target).unwrap();
					let _ = document::eval(&format!(r#"
                        const menu = document.getElementById({id});
                        if (menu.matches(':popover-open')) {{ menu.hidePopover(); }}
                        else {{
                            menu.showPopover();
                            const anchor = document.querySelector('[popovertarget=' + CSS.escape({id}) + ']').getBoundingClientRect();
                            const left = Math.max(4, Math.min(anchor.right - menu.offsetWidth, innerWidth - menu.offsetWidth - 4));
                            const below = anchor.bottom - 1 + menu.offsetHeight <= innerHeight - 4;
                            const y = below ? anchor.bottom - 1 : anchor.top - menu.offsetHeight + 1;
                            const top = Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4));
                            menu.style.left = left + 'px';
                            menu.style.top = top + 'px';
                            menu.dataset.placement = below ? 'below' : 'above';
                            menu.toggleAttribute('data-attached',
                                Math.abs(left + menu.offsetWidth - anchor.right) < 1 &&
                                left <= anchor.left && Math.abs(y - top) < 1);
                            [...menu.querySelectorAll('button:not(:disabled)')].find(el => el.getClientRects().length)?.focus();
                        }}
                    "#));
				},
				span { class: "timeline-caret", aria_hidden: "true" }
			}
			div {
				id: menu_id, class: "timeline-action-menu", popover: "auto", role: "menu",
				aria_label: "Actions for {display_title}",
				onkeydown: move |key| {
					if matches!(key.key(), Key::ArrowDown | Key::ArrowUp) {
						key.prevent_default();
						let delta = if key.key() == Key::ArrowDown { 1 } else { -1 };
						let _ = document::eval(&format!(r#"
                            const menu = document.activeElement.closest('[popover]');
                            const buttons = [...menu.querySelectorAll('button:not(:disabled)')].filter(el => el.getClientRects().length);
                            buttons[(buttons.indexOf(document.activeElement) + {delta} + buttons.length) % buttons.length]?.focus();
                        "#));
					}
				},
				if let Some(label) = kind.primary() {
					div { class: "timeline-menu-primary",
						if kind.is_task() {
							EventCheck { key: "{task.id}:{task.completed}", event: task, words: true, shared_state: (checked, saving), on_toggle: move |_| close_task() }
						} else {
							button { r#type: "button", role: "menuitem", disabled: disabled || primary_busy,
								onclick: move |_| { close_primary(); on_primary.call(()); },
								if kind.shows_check() {
									{timeline_action_glyph(CHECK_PATH)}
								}
								"{label}"
							}
						}
					}
				}
				if kind == Kind::TimeBlock {
					button { r#type: "button", role: "menuitem", disabled,
						onclick: move |_| { close_plan(); on_plan.call(()); }, "Plan"
					}
				}
				button { r#type: "button", role: "menuitem", disabled,
					onclick: move |_| { close_edit(); editor::open_next_in_editor(); on_edit.call(()); },
					{timeline_action_glyph(EDIT_PATH)}
					"Edit"
				}
			}
		}
	}
}

fn timeline_action_glyph(path: &str) -> Element {
	rsx! {
		svg {
			class: "timeline-action-glyph", "aria-hidden": "true", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "3", stroke_linecap: "round", stroke_linejoin: "round",
			path { d: path }
		}
	}
}

fn time_block_modal(
	block: &TimeBlock,
	context: &EditContext,
	close: Signal<Option<String>>,
	focus: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	writing: Signal<bool>,
	on_saved: impl FnMut(()) + 'static,
) -> Element {
	let mut editing = editing;
	let edited_block = block.event.clone();
	let planner = block.clone();
	let planner_context = context.clone();
	let on_saved = EventHandler::new(on_saved);
	let mut backdrop_close = close;
	let mut back_close = close;
	let mut button_close = close;
	let mut focus_close = close;
	let mut focus = focus;
	let focused = block.event.id.clone();
	let title = block.event.title.clone();
	let time = calendar::event_time_label(&block.event);
	let accent = css_color(
		block
			.event
			.display_color(&context.settings, &context.calendars),
	);
	let note_target = notes::target_of(&block.event, &context.settings, &Default::default());

	rsx! {
		// Close on the press that starts outside the sheet. Using pointerdown
		// (rather than click) means the tap that opened the sheet cannot also
		// close it, which matters on Android where a synthesized click can
		// arrive after the modal has mounted.
		div {
			class: "modal-backdrop",
			onpointerdown: move |_| {
				if !writing() {
					backdrop_close.set(None);
				}
			},
			Back {
				undo: move |()| {
					if !writing() {
						back_close.set(None);
					}
				},
			}
			div {
				class: "modal",
				onpointerdown: move |event| event.stop_propagation(),
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					div { class: "modal-mark", style: "background: {accent};" }
					div { class: "modal-titles",
						h2 { class: "modal-title", "{title}" }
						div { class: "modal-sub", "{time}" }
					}
					button {
						class: "modal-close",
						title: "Close",
						disabled: writing(),
						onclick: move |_| button_close.set(None),
						"×"
					}
				}
				div { class: "modal-body",
					if let Some(target) = note_target {
						notes::LinkedNotes { target }
					}
					div { class: "block-actions",
						button {
							class: "btn primary block-focus",
							r#type: "button",
							disabled: writing(),
							onclick: move |_| {
								focus.set(Some(focused.clone()));
								focus_close.set(None);
							},
							span { class: "focus-icon", dangerous_inner_html: focus::TARGET_ICON }
							"Focus"
						}
						button {
							class: "btn",
							r#type: "button",
							onclick: move |_| editing.set(Some(edited_block.clone())),
							"Edit block"
						}
					}
					editor::BlockTasks {
						key: "{planner.event.id}",
						block: planner,
						context: planner_context,
						busy: writing,
						on_open: move |task| editing.set(Some(task)),
						on_saved,
					}
				}
			}
		}
	}
}

pub(crate) fn status_icon(status: tb::TaskStatus) -> &'static str {
	match status {
		tb::TaskStatus::Active => "○",
		tb::TaskStatus::Completed => "✓",
		tb::TaskStatus::Ignored => "⊘",
	}
}

/// Scale calendar geometry without scaling fonts or finger targets. The webview
/// updates this variable directly during a pinch, avoiding native round trips.
fn scaled_px(pixels: f32) -> String {
	format!("calc({pixels:.4}px * var(--calendar-zoom, 1))")
}

fn event_height(timed: &TimedEvent, zoom: f32) -> f32 {
	((timed.end_min - timed.start_min) as f32 * HOUR_HEIGHT * zoom / 60.0).max(EVENT_MIN_HEIGHT)
}

/// Where a column starts and how wide its span is, as percentages of the grid.
fn column_position(column: usize, columns: usize, span: usize) -> (f32, f32) {
	let width = 100.0 / columns.max(1) as f32;
	(column as f32 * width, span.max(1) as f32 * width)
}

/// The width of `span` percent of the grid, less the gap and `inset`.
fn stepped_width(span: f32, inset: f32) -> String {
	format!("calc({span:.4}% - {:.2}px)", look::EVENT_GAP + inset)
}

/// Where an event goes on the grid, and what color it is.
#[derive(Debug, Clone, Copy)]
struct Placement {
	/// Its columns, and how far it is stepped in to show what it is drawn over.
	placed: calendar::layout::Stacked,
	joined: calendar::layout::Joined,
	/// How wide the grid is, when known.
	width: Option<f32>,
}

impl Placement {
	/// In the columns `timed` was packed into, beside the others.
	#[cfg(test)]
	fn unstacked(timed: &TimedEvent) -> Self {
		Self {
			placed: calendar::layout::Stacked::beside(unstacked_slot(timed)),
			joined: Default::default(),
			width: None,
		}
	}
}

/// The columns `timed` was packed into.
fn unstacked_slot(timed: &TimedEvent) -> calendar::layout::Packed {
	calendar::layout::Packed {
		column: timed.column,
		columns: timed.columns,
		column_span: timed.column_span,
	}
}

/// Positions an event in its assigned columns and applies its inset.
fn placed_style(
	timed: &TimedEvent,
	placed: calendar::layout::Stacked,
	joined: calendar::layout::Joined,
	search: &Search,
	event_palette: &style::EventPalette,
) -> String {
	let top = scaled_px(timed.start_min as f32 * HOUR_HEIGHT / 60.0);
	let duration = scaled_px((timed.end_min - timed.start_min) as f32 * HOUR_HEIGHT / 60.0);
	let height = format!("max({EVENT_MIN_HEIGHT}px, {duration})");
	let horizontal = timeline_horizontal(placed);
	let color = if search.hides_details(&timed.event) {
		calendar::search::PRIVATE_COLOR
	} else {
		timed.color
	};
	let colors = event_palette.style(color);

	let corners = joined_corners(joined);

	format!("top:{top};height:{height};{horizontal}{corners}{colors}")
}

/// Rails use the same capped track width as the desktop, resolved by CSS
/// against the day column itself rather than the width of the window.
fn timeline_horizontal(placed: calendar::layout::Stacked) -> String {
	let inset = look::EVENT_GAP / 2.0 + placed.inset;
	if !placed.rail.has_rails() {
		let slot = placed.slot;
		let (left, span) = column_position(slot.column, slot.columns, slot.column_span);
		let width = stepped_width(span, placed.inset);
		return format!("left:calc({left:.4}% + {inset}px);width:{width};");
	}
	let ((left, left_lanes), (span, span_lanes)) = placed.rail.fractions(placed.slot);
	let (lane_px, lane_share) = placed.rail.lane_limit();
	let lane = format!("min({lane_px}px, {:.6}%)", lane_share * 100.0);
	let gap = look::EVENT_GAP + placed.inset;
	format!(
		"left:calc({:.6}% + {lane} * {left_lanes} + {inset}px);width:max(0px, calc({:.6}% + {lane} * {span_lanes} - {gap}px));",
		left * 100.0,
		span * 100.0
	)
}

/// Squares the corners where an event meets a neighbour above or below it,
/// so back-to-back events read as one continuous strip.
fn joined_corners(joined: calendar::layout::Joined) -> String {
	// Always reset all four corners. Omitting newly rounded corners can
	// leave a previous square corner behind when the webview patches styles.
	let corners = joined
		.radii(look::EVENT_RADIUS)
		.map(|radius| format!("{radius}px"))
		.join(" ");
	format!("--event-corners:{corners};")
}

/// A trip's box, with its words only when it is tall enough for them.
fn placed_travel_view(
	trip: &day::TravelBox,
	placed: calendar::layout::Stacked,
	joined: calendar::layout::Joined,
	zoom: f32,
	color: zenosyne_core::Color,
) -> Element {
	let height = travel_height(trip, zoom);
	if height <= 0.0 {
		return rsx! {};
	}
	let style = travel_style(trip, placed, joined, color);
	if height < look::TRAVEL_LABEL_HEIGHT {
		rsx! {
			div { key: "travel-{trip.event_id}", class: "grid-travel blank", style: "{style}" }
		}
	} else {
		rsx! {
			div { key: "travel-{trip.event_id}", class: "grid-travel", style: "{style}", title: trip.label.clone(), "{trip.label}" }
		}
	}
}

/// How tall a trip's box is at `zoom`, as `travel_style` draws it.
fn travel_height(trip: &day::TravelBox, zoom: f32) -> f32 {
	let height = if trip.minutes == 0 {
		look::TRAVEL_LABEL_HEIGHT
	} else {
		(trip.minutes as f32 * HOUR_HEIGHT * zoom / 60.0).max(look::TRAVEL_MIN_HEIGHT)
	};
	height.min(trip.anchor_min as f32 * HOUR_HEIGHT * zoom / 60.0)
}

/// Where a trip's box sits: ending at the start of the event it leads to, in
/// that event's column. It is as tall as the trip takes, though never too
/// short for its rounded corners, or just tall enough for its words while its
/// time isn't known.
fn travel_style(
	trip: &day::TravelBox,
	placed: calendar::layout::Stacked,
	joined: calendar::layout::Joined,
	color: zenosyne_core::Color,
) -> String {
	let height = if trip.minutes == 0 {
		format!("{}px", look::TRAVEL_LABEL_HEIGHT)
	} else {
		let duration = scaled_px(trip.minutes as f32 * HOUR_HEIGHT / 60.0);
		format!("max({}px, {duration})", look::TRAVEL_MIN_HEIGHT)
	};
	let anchor = scaled_px(trip.anchor_min as f32 * HOUR_HEIGHT / 60.0);
	let top = format!("max(0px, calc({anchor} - {height}))");
	let horizontal = timeline_horizontal(placed);
	let background = css_color(color);
	let edge = css_color(look::over(color, look::TRAVEL_EDGE));
	let ink = css_color(calendar::colors::on_color(color));
	let corners = joined_corners(joined);

	format!(
		"top:{top};height:min({height}, {anchor});{horizontal}{corners}background:{background};border-color:{edge};color:{ink};"
	)
}

pub(crate) fn css_color(color: zenosyne_core::Color) -> String {
	let red = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
	let green = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
	let blue = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"rgba({red}, {green}, {blue}, {:.2})",
		color.a.clamp(0.0, 1.0)
	)
}

/// Sync and Google log entries in one list, newest first, as the Log sheet
/// shows them: time, text, whether it failed, and a key for the list.
fn merged_log(
	sync: Vec<zenosyne_core::database_sync::LogEntry>,
	google: Vec<calendar::operations::LogEntry>,
) -> Vec<(String, String, bool, String)> {
	let mut entries: Vec<(chrono::DateTime<chrono::Local>, String, bool, String)> = sync
		.into_iter()
		.map(|entry| {
			(
				entry.at,
				entry.text,
				false,
				format!("sync-{}", entry.sequence),
			)
		})
		.chain(google.into_iter().map(|entry| {
			(
				entry.at,
				entry.text,
				entry.failed,
				format!("google-{}", entry.sequence),
			)
		}))
		.collect();
	entries.sort_by_key(|entry| std::cmp::Reverse(entry.0));
	entries
		.into_iter()
		.map(|(at, text, failed, key)| (at.format("%H:%M:%S").to_string(), text, failed, key))
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::TimeZone;

	#[test]
	fn month_picker_shows_one_icon_for_a_date_with_two_holidays() {
		fn picker() -> Element {
			let today = NaiveDate::from_ymd_opt(2033, 6, 19).unwrap();
			let shown = use_signal(|| calendar::first_of_month(today));
			let open = use_signal(|| true);
			let selected = use_signal(|| today);
			month_picker(
				"Choose a day".into(),
				today,
				Vec::new(),
				true,
				today,
				FirstDayOfWeek::Sunday,
				open,
				shown,
				Pick::Anchor(selected),
			)
		}
		let mut dom = VirtualDom::new(picker);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let (_, cell) = html.split_once("aria-label=\"19, ").unwrap();
		let (cell, _) = cell.split_once("</button>").unwrap();
		assert_eq!(cell.matches("class=\"month-holiday-icon\"").count(), 1);
		assert!(cell.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
		assert!(cell.contains("<strong>Juneteenth National Independence Day</strong>"));
		assert!(cell.contains("<strong>Father’s Day</strong>"));
		assert!(cell.contains("<small>Federal holiday</small>"));
		assert!(cell.contains("<small>Cultural holiday</small>"));
	}

	#[test]
	fn separated_events_explicitly_reset_every_corner() {
		let joined = joined_corners(calendar::layout::Joined {
			top_left: true,
			bottom_right: true,
			..Default::default()
		});
		assert_eq!(
			joined,
			format!(
				"--event-corners:0px {}px 0px {}px;",
				look::EVENT_RADIUS,
				look::EVENT_RADIUS
			)
		);
		let separated = joined_corners(calendar::layout::Joined::default());
		let radius = format!("{}px", look::EVENT_RADIUS);
		assert_eq!(
			separated,
			format!("--event-corners:{};", [radius.as_str(); 4].join(" "))
		);
	}

	#[test]
	fn a_short_trip_keeps_its_corners_but_drops_its_words() {
		let trip = day::TravelBox {
			block: 0,
			event_id: "standup".into(),
			label: "2 min walk".into(),
			minutes: 2,
			anchor_min: 9 * 60,
			time_block: false,
		};
		assert_eq!(travel_height(&trip, 1.0), look::TRAVEL_MIN_HEIGHT);
		assert!(travel_height(&trip, 1.0) < look::TRAVEL_LABEL_HEIGHT);
		let placed = calendar::layout::Stacked::beside(calendar::layout::Packed {
			column: 0,
			columns: 1,
			column_span: 1,
		});
		let style = travel_style(
			&trip,
			placed,
			calendar::layout::Joined::default(),
			calendar::colors::TRAVEL,
		);
		assert!(
			style.contains(&format!("height:min(max({}px, ", look::TRAVEL_MIN_HEIGHT)),
			"{style}"
		);

		// Zoomed in far enough, the same trip has room for its words.
		assert!(travel_height(&trip, 8.0) >= look::TRAVEL_LABEL_HEIGHT);
		// Without a time yet it keeps the height its words need.
		let unknown = day::TravelBox { minutes: 0, ..trip };
		assert_eq!(travel_height(&unknown, 1.0), look::TRAVEL_LABEL_HEIGHT);
	}

	#[test]
	fn the_log_sheet_merges_sync_and_google_entries_newest_first() {
		let at = chrono::Local
			.with_ymd_and_hms(2026, 11, 18, 9, 0, 0)
			.unwrap();
		let sync = zenosyne_core::database_sync::LogEntry {
			sequence: 7,
			at,
			text: "Database synced".into(),
		};
		let google = calendar::operations::LogEntry {
			sequence: 3,
			at: at + chrono::Duration::seconds(10),
			text: "Saved task".into(),
			failed: false,
		};
		let entries = merged_log(vec![sync], vec![google]);
		assert_eq!(entries.len(), 2);
		assert_eq!((&*entries[0].1, &*entries[0].3), ("Saved task", "google-3"));
		assert_eq!(
			(&*entries[1].1, &*entries[1].3),
			("Database synced", "sync-7")
		);
	}

	#[test]
	fn event_links_and_deadline_chips_open_the_original_task() {
		let mut snapshot = calendar::sample_snapshot();
		let mut task = snapshot.events.remove(0);
		task.id = "task:linked".into();
		task.details.task_data = Some(zenosyne_core::task_db::TaskData {
			id: 42,
			metadata: tb::Metadata {
				deadline: Some(calendar::deadline::Deadline {
					date: snapshot.day.succ_opt().unwrap(),
					time: None,
					each: None,
				}),
				..Default::default()
			},
		});
		snapshot.events = vec![task.clone()];
		let marker = calendar::deadline::marker(&task).unwrap();
		for id in [&task.id, "42", &marker.id] {
			assert_eq!(linked_event(snapshot.clone(), id), Some(task.clone()));
		}
		assert_eq!(linked_event(snapshot, "deleted"), None);
	}

	fn fit(height: f32, when: &str) -> day_layout::Label {
		day_layout::label(
			"Title".into(),
			when,
			None,
			day_layout::EventKind::Plain,
			height,
			None,
		)
	}

	#[test]
	fn a_short_event_has_room_for_its_title_only() {
		let text = fit(15.0, "9 – 9:15");
		assert_eq!((text.top, text.title_lines), (0.0, 1));
		assert!(text.times.is_empty());
		assert!(fit(30.0, "9 – 9:30").times.is_empty());
	}

	#[test]
	fn a_tall_event_gives_what_its_time_leaves_to_the_title() {
		let text = fit(60.0, "9 – 10");
		assert_eq!(text.times.len(), 1);
		assert_eq!(text.title_lines, 2);
	}

	#[test]
	fn a_sleep_block_keeps_both_of_its_time_lines_when_they_fit() {
		assert_eq!(fit(64.0, "Bed 23:00\nUp 7:00").times.len(), 2);
		assert_eq!(fit(40.0, "Bed 23:00\nUp 7:00").times.len(), 1);
	}
}

#[cfg(test)]
mod sheet_tests {
	use super::*;
	use chrono::{Local, TimeZone};
	use zenosyne_core::config::{Config, ProjectsSettings};
	use zenosyne_core::notes::Library;

	fn today() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
	}

	fn render(app: fn() -> Element) -> String {
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	fn assert_offers(html: &str, wanted: &[&str]) {
		for text in wanted {
			assert!(html.contains(text), "{text} is missing from {html}");
		}
	}

	fn library() -> Library {
		let mut library = Library::default();
		let id = library.create("Trip plan", Vec::new());
		library.edit(&id, |note| {
			note.body = "# Packing\n\n- [x] Passport".to_owned()
		});
		library
	}

	#[test]
	fn the_notes_list_offers_its_notes_search_and_new() {
		fn app() -> Element {
			let mut store = use_hook(notes::NotesStore::new);
			use_hook(move || store.library.set(library()));
			rsx! {
				notes::NotesPage { store }
			}
		}
		assert_offers(
			&render(app),
			&["Search notes", ">New<", "Trip plan", "Refresh"],
		);
	}

	#[test]
	fn an_open_note_offers_its_tabs_colors_and_delete() {
		fn app() -> Element {
			let mut store = use_hook(notes::NotesStore::new);
			let id = use_hook(move || {
				let library = library();
				let id = library.notes[0].id.clone();
				store.library.set(library);
				id
			});
			rsx! {
				notes::OpenedNote { store, id, on_close: |_| {} }
			}
		}
		assert_offers(
			&render(app),
			&[
				">Edit<",
				">View<",
				"Open in default app",
				"Trip plan",
				"Butter",
				"Mint",
				"Delete note",
			],
		);
	}

	#[test]
	fn adding_offers_every_kind_starting_with_a_task() {
		fn app() -> Element {
			rsx! {
				create::CreateSheet {
					settings: CalendarSettings::default(),
					projects: ProjectsSettings::default(),
					calendars: Vec::new(),
					default_calendar: None,
					day: today(),
					on_created: |_| {},
					on_close: |_| {},
				}
			}
		}
		assert_offers(
			&render(app),
			&[
				">Task<",
				">Event<",
				">Time block<",
				"placeholder=\"Add title\"",
				"goes to the Inbox",
			],
		);
	}

	#[test]
	fn the_filter_tab_offers_each_filter() {
		fn app() -> Element {
			let search = use_signal(|| Search {
				time: chrono::NaiveTime::from_hms_opt(9, 30, 0),
				..Search::default()
			});
			rsx! {
				search::SearchFields {
					search,
					labels: vec!["deep".to_owned()],
					locations: vec!["Office".to_owned()],
					projects: ProjectsSettings::default(),
				}
			}
		}
		let html = render(app);
		assert_offers(
			&html,
			&[
				"Search description",
				"Search filters",
				"Time of day",
				"Any time",
				"Projects",
				"Add project",
				"Labels",
				"Event filters",
				"Show events that are",
				"Only show events with public visibility",
				"Busy or free",
				"Office",
				"deep",
				"Detail filter",
				"Show details by visibility",
				">Clear search<",
			],
		);
		let order = [
			"Search description",
			"Search filters",
			"Time of day",
			"Projects",
			"Labels",
			"Event filters",
			"Show events that are",
			"Only show events with public visibility",
			"Location",
			"Detail filter",
			"Show details by visibility",
			"Clear search",
		];
		for pair in order.windows(2) {
			assert!(
				html.find(pair[0]).unwrap() < html.find(pair[1]).unwrap(),
				"{} must be above {}",
				pair[0],
				pair[1]
			);
		}
	}

	#[test]
	fn the_filter_keeps_empty_fields_visible() {
		fn app() -> Element {
			let search = use_signal(Search::default);
			rsx! { search::SearchFields { search, labels: Vec::new(), locations: Vec::new(), projects: ProjectsSettings::default() } }
		}
		let html = render(app);
		assert_offers(
			&html,
			&[
				"No projects",
				"Add project",
				"Labels",
				"No labels on the events loaded so far",
				"Location",
				"Any location",
			],
		);
	}

	/// A day with 51 unfinished tasks, one in the inbox, and an all-day item.
	fn unresolved_day() -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
		let all_day = Event {
			all_day: true,
			..Event::new(
				"presentation",
				"school",
				"Final Project: Presentation",
				start,
				start + chrono::Duration::days(1),
			)
		};
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: Vec::new(),
			events: vec![all_day],
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let settings = CalendarSettings::default();
		let mut model = day::build_model(&snapshot, &settings);
		model.summary = DaySummary {
			unfinished: 51,
			inbox: 1,
			unslotted: 0,
		};
		let editing = use_signal(|| None::<Event>);
		let block = use_signal(|| None::<String>);
		rsx! {
			div { class: "app",
				div { class: "day-body",
					{timeline(&model, &[], &settings, &Default::default(), Marks { notes: &Default::default(), habits: &Default::default(), travel: &Default::default() }, TimeFormat::TwelveHour, block, editing, SleepTimer { busy: false, press: Callback::new(|_| {}) }, 1.0, &Search::default(), false)}
				}
			}
		}
	}

	#[test]
	fn the_day_counts_unresolved_tasks_over_an_all_day_lane_in_the_grid() {
		let html = render(unresolved_day);
		if let Ok(path) = std::env::var("ZENOSYNE_DAY_PREVIEW") {
			std::fs::write(path, format!("<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}", crate::style::preview_css())).unwrap();
		}
		assert_offers(
			&html,
			&[
				">52 unresolved tasks<",
				"data-urgency=\"unfinished\"",
				"aria-expanded=\"false\"",
				"class=\"all-day-lane\"",
				"Final Project: Presentation",
			],
		);
		// The rows wait until the bar is opened.
		assert!(!html.contains(">Resolve<"), "{html}");
		// The lane is inside the grid's card, above its hours.
		let card = html.find("timeline-card").unwrap();
		let lane = html.find("all-day-lane").unwrap();
		let hours = html.find("timeline-scroll").unwrap();
		assert!(card < lane && lane < hours, "{html}");
	}

	#[test]
	fn a_day_with_nothing_unresolved_says_so_in_green() {
		fn app() -> Element {
			let summary = DaySummary::default();
			rsx! { UnresolvedBar { summary } }
		}
		let html = render(app);
		assert_offers(&html, &["data-urgency=\"clear\"", "No unresolved tasks"]);
		assert!(!html.contains("<button"), "{html}");
	}

	#[test]
	fn resolve_opens_the_tasks_list_for_each_kind() {
		assert_eq!(resolving_tab(UnresolvedKind::Unfinished), TaskTab::Overdue);
		assert_eq!(resolving_tab(UnresolvedKind::Inbox), TaskTab::Inbox);
		assert_eq!(resolving_tab(UnresolvedKind::Unslotted), TaskTab::Today);
	}

	#[test]
	fn the_detail_filter_masks_timed_and_all_day_events_on_the_calendar() {
		fn app() -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let mut private = Event::new(
				"private-event",
				"work",
				"Sensitive appointment",
				start,
				start + chrono::Duration::hours(1),
			);
			let mut public = private.clone();
			public.id = "public-event".into();
			public.title = "Public lecture".into();
			public.details.options.visibility = calendar::event_options::Visibility::Public;
			let mut all_day = private.clone();
			all_day.id = "all-day".into();
			all_day.title = "Personal day".into();
			all_day.all_day = true;
			all_day.start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
			all_day.end = all_day.start + chrono::Duration::days(1);
			private.details.location = "Secret office".into();
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: Vec::new(),
				events: vec![private, public, all_day],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let settings = CalendarSettings::default();
			let model = day::build_model(&snapshot, &settings);
			let editing = use_signal(|| None::<Event>);
			let block = use_signal(|| None::<String>);
			let search = Search {
				details_by_visibility: true,
				..Search::default()
			};
			assert_eq!(
				model
					.timed
					.iter()
					.find(|timed| timed.event.id == "private-event")
					.unwrap()
					.event
					.title,
				"Sensitive appointment"
			);
			timeline(
				&model,
				&[],
				&settings,
				&Default::default(),
				Marks {
					notes: &Default::default(),
					habits: &Default::default(),
					travel: &Default::default(),
				},
				TimeFormat::TwentyFourHour,
				block,
				editing,
				SleepTimer {
					busy: false,
					press: Callback::new(|_| {}),
				},
				1.0,
				&search,
				false,
			)
		}
		let html = render(app);
		assert!(html.contains("Public lecture"));
		assert!(html.matches(">Private<").count() >= 2);
		assert!(!html.contains("Sensitive appointment"));
		assert!(!html.contains("Personal day"));
		assert!(!html.contains("Secret office"));
	}

	#[test]
	fn the_notepad_sheet_shows_only_the_notepad() {
		fn app() -> Element {
			let config = use_signal(Config::default);
			rsx! { scratch::ScratchSheet { config, on_close: |_| {} } }
		}
		let html = render(app);
		assert_offers(&html, &[">Quick Note<", ">View<", "Markdown"]);
		assert!(!html.contains(">Edit<"), "{html}");
		for other in [">Brain dump<", ">Projects<"] {
			assert!(!html.contains(other), "{other} is in {html}");
		}
	}

	#[test]
	fn brain_dump_has_its_own_searchable_sheet() {
		fn app() -> Element {
			let config = use_signal(Config::default);
			rsx! { scratch::ScratchSheet { config, page: scratch::Page::BrainDump, on_close: |_| {} } }
		}
		let html = render(app);
		assert_offers(&html, &[">Brain dump<", "Search every page", ">Add today<"]);
		assert!(!html.contains(">Quick Note<"), "{html}");
		assert!(!html.contains(">Projects<"), "{html}");
	}

	fn render_list(app: fn() -> Element) -> String {
		render(app)
	}

	fn list_app(tab: TaskTab) -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: Vec::new(),
			events: Vec::new(),
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let config = use_signal(Config::default);
		let revision = use_signal(|| 0u32);
		let editing = use_signal(|| None::<Event>);
		task_list(tab, &snapshot, config, false, revision, editing)
	}

	#[test]
	fn grid_events_mark_their_notes_and_locations() {
		fn app() -> Element {
			let at = |hour: u32| Local.with_ymd_and_hms(2026, 11, 4, hour, 0, 0).unwrap();
			let event = |id: &str, hour, location: &str| Event {
				details: calendar::Details {
					location: location.into(),
					..Default::default()
				},
				..Event::new(id, "work", id, at(hour), at(hour + 2))
			};
			let mut run = event("run", 10, "");
			run.details.habit = true;
			run.details.habit_id = Some("run".into());
			let events = vec![
				event("both", 1, "Cafe"),
				event("pin", 4, "Office"),
				event("plain", 7, ""),
				run,
			];
			let settings = CalendarSettings::default();
			let habits = zenosyne_core::habits::Library {
				habits: vec![zenosyne_core::habits::Habit::new("run", "Run")],
				..Default::default()
			};
			let mut library = Library::default();
			library.create(
				"Agenda",
				vec![notes::target_of(&events[0], &settings, &habits).unwrap()],
			);
			// A habit's notes show on its events.
			library.create("Route", vec![notes::habit_link("run", "Run")]);
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events,
				day: today(),
				fetched_at: at(0),
				notice: None,
			};
			let model = day::build_model(&snapshot, &settings);
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			timeline(
				&model,
				&[],
				&settings,
				&Default::default(),
				Marks {
					notes: &library,
					habits: &habits,
					travel: &Default::default(),
				},
				TimeFormat::TwentyFourHour,
				open,
				editing,
				SleepTimer {
					busy: false,
					press: Callback::new(|_| {}),
				},
				1.0,
				&Search::default(),
				false,
			)
		}
		let html = render(app);
		assert_eq!(html.matches("data-mark=\"note\"").count(), 2, "{html}");
		assert_eq!(html.matches("data-mark=\"location\"").count(), 2, "{html}");
		assert_eq!(html.matches("class=\"event-marks\"").count(), 3, "{html}");
		// Each icon is something to press, with a name to be read out.
		assert_eq!(
			html.matches("aria-label=\"Open note\"").count(),
			2,
			"{html}"
		);
		assert_eq!(
			html.matches("aria-label=\"Open location\"").count(),
			2,
			"{html}"
		);
	}

	#[test]
	fn a_blocks_icons_open_its_newest_note_and_its_location_on_the_chosen_map() {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
		let mut event = Event {
			details: calendar::Details {
				location: "Cafe Luna".into(),
				..Default::default()
			},
			..Event::new(
				"standup",
				"work",
				"Standup",
				start,
				start + chrono::Duration::hours(1),
			)
		};
		let settings = CalendarSettings::default();
		let habits = zenosyne_core::habits::Library::default();
		let mut library = Library::default();
		let link = notes::target_of(&event, &settings, &habits).unwrap();
		library.create("Older", vec![link.clone()]);
		let newer = library.create("Newer", vec![link]);
		for note in &mut library.notes {
			note.modified_ms = if note.id == newer { 2 } else { 1 };
		}
		let travel = zenosyne_core::places::PlaceSettings {
			map_app: zenosyne_core::places::MapApp::GoogleMaps,
			..Default::default()
		};
		let marks = Marks {
			notes: &library,
			habits: &habits,
			travel: &travel,
		};

		let marked = marks.of(&event, &settings, &Search::default());
		assert_eq!(marked.note.as_deref(), Some(newer.as_str()));
		assert_eq!(
			marked.location.as_deref(),
			Some("https://www.google.com/maps/search/?api=1&query=Cafe%20Luna")
		);

		event.details.location.clear();
		let marked = marks.of(&event, &settings, &Search::default());
		assert_eq!(marked.location, None);
		assert_eq!(marked.shown(), (true, false));
	}

	#[test]
	fn all_timeline_blocks_share_the_action_menu() {
		fn app() -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let event = Event {
				details: calendar::Details {
					habit: true,
					..Default::default()
				},
				..Event::new(
					"run",
					"app",
					"Run",
					start,
					start + chrono::Duration::hours(1),
				)
			};
			let mut linked = event.clone();
			linked.id = "linked".into();
			linked.details.habit = false;
			linked.details.habit_id = Some("run".into());
			linked.completed = true;
			let mut block = event.clone();
			block.id = "block".into();
			block.details.habit = false;
			let meeting = Event::new("meeting", "work", "Standup", start, event.end);
			let mut sleep = Event::new(
				"night",
				calendar::sleep::SOURCE_ID,
				"Sleep",
				start,
				event.end,
			);
			sleep.details.sleep = Some(calendar::sleep::Record::planned(start.date_naive()));
			let mut task = Event::new("task:notes", "tasks:inbox", "File notes", start, event.end);
			task.completed = true;
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![event, linked, block, meeting, sleep, task],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let settings = CalendarSettings {
				app_calendar: Some("app".into()),
				..Default::default()
			};
			let model = day::build_model(&snapshot, &settings);
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			let timer = SleepTimer {
				busy: false,
				press: EventHandler::new(|_| {}),
			};
			rsx! {
				for timed in &model.timed {
					{timed_event_view(timed, Placement::unstacked(timed), &Default::default(), BlockMarks::default(), TimeFormat::TwelveHour, open, editing, timer, 1.0, &Search::default())}
				}
			}
		}
		let html = render(app);
		assert_eq!(html.matches(">Execute<").count(), 2, "{html}");
		assert_eq!(html.matches(">Executed<").count(), 2, "{html}");
		assert_eq!(
			html.matches(calendar::timeline_actions::CHECK_PATH).count(),
			4,
			"{html}"
		);
		assert_eq!(
			html.matches(calendar::timeline_actions::EDIT_PATH).count(),
			6,
			"{html}"
		);
		assert_eq!(html.matches(">Plan<").count(), 1, "{html}");
		assert_eq!(html.matches(">Focus<").count(), 2, "{html}");
		assert_eq!(html.matches(">Record<").count(), 2, "{html}");
		assert_eq!(html.matches(">Done<").count(), 2, "{html}");
		assert_eq!(html.matches(">Edit<").count(), 6, "{html}");
		assert_eq!(
			html.matches("class=\"timeline-controls\"").count(),
			6,
			"{html}"
		);
		assert!(!html.contains("event-check"), "{html}");
		let block = html
			.split_once("class=\"grid-event timeline-block\"")
			.unwrap()
			.1
			.split_once('>')
			.unwrap()
			.0;
		for scheme in ["light", "light-high-contrast", "dark", "dark-high-contrast"] {
			assert!(
				block.contains(&format!("--ev-fill-{scheme}:rgba(")),
				"{block}"
			);
		}
	}

	#[test]
	fn an_event_starting_late_in_another_is_drawn_over_its_end() {
		fn app() -> Element {
			use chrono::TimeZone;
			let at = |hour: u32, minute: u32| {
				chrono::Local
					.from_local_datetime(&today().and_hms_opt(hour, minute, 0).unwrap())
					.unwrap()
			};
			let event =
				|id: &str, title: &str, start, end| Event::new(id, "work", title, start, end);
			let mut stretch = event("stretch", "Stretch", at(13, 0), at(14, 0));
			stretch.calendar_id = format!("{}work", calendar::ids::TASK_LIST);
			let mut run = event("run", "Run", at(18, 0), at(19, 0));
			run.details.habit = true;
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![
					event("gym", "Gym", at(7, 0), at(7, 45)),
					event("breakfast", "Breakfast", at(7, 25), at(8, 15)),
					event("lecture", "CST334 Operating Systems", at(9, 0), at(10, 30)),
					event("lab", "Japan 350", at(10, 15), at(11, 30)),
					stretch,
					event("call", "Call with Sam", at(13, 40), at(14, 30)),
					event("standup", "Standup", at(16, 0), at(16, 30)),
					event("review", "Review", at(16, 15), at(17, 0)),
					run,
				],
				day: today(),
				fetched_at: at(8, 0),
				notice: None,
			};
			let settings = CalendarSettings::default();
			let model = day::build_model(&snapshot, &settings);
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			let timer = SleepTimer {
				busy: false,
				press: EventHandler::new(|_| {}),
			};
			let search = Search::default();
			let width = Some(300.0);
			let when = |event: &Event| event_when(event, TimeFormat::TwentyFourHour);
			let marked = |_: &TimedEvent| BlockMarks::default();
			let facts = day_layout::Facts {
				search: &search,
				when: &when,
				marks: &marked,
			};
			let arranged =
				day_layout::arrange(&model.timed, &[], 1.0, width.map(|width| (width, &facts)));
			let height = scaled_px(24.0 * HOUR_HEIGHT);
			rsx! {
				div { class: "timeline-card", style: "width:340px;height:640px;",
					div { class: "timeline-scroll", id: "preview-scroll",
						div { class: "timeline", style: "height:{height};",
							div { class: "gutter" }
							div { class: "grid", style: "height:{height};",
								for ((timed, placed), joined) in model.timed.iter().zip(&arranged.events).zip(arranged.event_joins.clone()) {
									{timed_event_view(timed, Placement { placed: *placed, joined, width }, &Default::default(), BlockMarks::default(), TimeFormat::TwentyFourHour, open, editing, timer, 1.0, &search)}
								}
							}
						}
					}
				}
			}
		}
		let html = render(app);
		if let Ok(path) = std::env::var("ZENOSYNE_STACK_PREVIEW") {
			std::fs::write(
				path,
				format!(
					"<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body>{html}<script>document.getElementById('preview-scroll').scrollTop = 400;</script></body>",
					style::preview_css()
				),
			)
			.unwrap();
		}
		// Breakfast starts beside the gym's time, the lab and the call are
		// drawn over the ends of what they start in, the call below the
		// task's checkbox. Standup is too short to show its title above Review, so the two
		// go side by side.
		assert_eq!(html.matches("data-stacked=\"true\"").count(), 2, "{html}");
		assert!(
			html.contains("Standup<span class=\"event-inline\"> · 16:00</span>"),
			"{html}"
		);
		assert!(!html.contains("data-glyph="), "{html}");
		assert!(html.contains("timeline-primary task-primary"), "{html}");
	}

	#[test]
	fn an_invitation_keeps_its_look_locked_while_its_answer_is_on_its_way() {
		use calendar::meeting::{Attendance, Guest, PendingReply, Response};
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			/// The answer on its way, if any.
			sending: Option<Response>,
			/// The event's own answer.
			response: Response,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let mut event = Event::new(
				"review",
				"work",
				"Review",
				start,
				start + chrono::Duration::hours(1),
			);
			event.details.attendance = Attendance {
				guests: vec![Guest {
					email: "me@example.com".into(),
					response: props.response,
					..Default::default()
				}],
				own_email: Some("me@example.com".into()),
				..Default::default()
			};
			let replies = use_signal(|| {
				props
					.sending
					.map(|response| PendingReply {
						id: "review".into(),
						series: None,
						response,
						was_waiting: true,
					})
					.into_iter()
					.collect::<Vec<_>>()
			});
			use_context_provider(|| calendar_data::Replies(replies));
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![event],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let model = day::build_model(&snapshot, &CalendarSettings::default());
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			let timer = SleepTimer {
				busy: false,
				press: EventHandler::new(|_| {}),
			};
			rsx! {
				for timed in &model.timed {
					{timed_event_view(timed, Placement::unstacked(timed), &Default::default(), BlockMarks::default(), TimeFormat::TwelveHour, open, editing, timer, 1.0, &Search::default())}
				}
			}
		}
		let render = |sending, response| {
			let mut dom = VirtualDom::new_with_props(App, Props { sending, response });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		};

		let waiting = render(None, Response::NeedsAction);
		assert!(
			waiting.contains("grid-event timeline-block invitation"),
			"{waiting}"
		);
		assert!(waiting.contains("data-sending=false"), "{waiting}");

		// Answered but not yet taken by Google: still an invitation, locked.
		let sending = render(Some(Response::Accepted), Response::NeedsAction);
		assert!(
			sending.contains("grid-event timeline-block invitation"),
			"{sending}"
		);
		assert!(sending.contains("data-sending=true"), "{sending}");

		let answered = render(None, Response::Accepted);
		assert!(!answered.contains("invitation"), "{answered}");
	}

	#[test]
	fn tasks_on_the_calendar_have_a_done_action() {
		fn app() -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let task = |id: &str, title: &str, hour: u32, completed: bool| {
				let mut event = Event {
					completed,
					..Event::new(
						format!("task:{id}"),
						"tasks:inbox",
						title,
						start + chrono::Duration::hours(i64::from(hour)),
						start + chrono::Duration::hours(i64::from(hour) + 1),
					)
				};
				event.details.options.visibility = calendar::event_options::Visibility::Public;
				event
			};
			let mut meeting = task("meeting", "Standup", 0, false);
			meeting.id = "meeting".into();
			meeting.calendar_id = "work".into();
			let mut marker = task("due", "Deadline", 3, false);
			marker.id = "deadline:task:write".into();
			let mut hidden = task("secret", "Secret task", 4, false);
			hidden.details.options.visibility = calendar::event_options::Visibility::Private;
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: Vec::new(),
				events: vec![
					task("write", "Write notes", 0, false),
					task("done", "File notes", 1, true),
					meeting,
					marker,
					hidden,
				],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let settings = CalendarSettings::default();
			let model = day::build_model(&snapshot, &settings);
			let editing = use_signal(|| None::<Event>);
			let block = use_signal(|| None::<String>);
			let search = Search {
				details_by_visibility: true,
				..Search::default()
			};
			timeline(
				&model,
				&[],
				&settings,
				&Default::default(),
				Marks {
					notes: &Default::default(),
					habits: &Default::default(),
					travel: &Default::default(),
				},
				TimeFormat::TwentyFourHour,
				block,
				editing,
				SleepTimer {
					busy: false,
					press: Callback::new(|_| {}),
				},
				1.0,
				&search,
				false,
			)
		}
		let html = render(app);
		assert_eq!(
			html.matches("class=\"timeline-primary task-primary\"")
				.count(),
			4,
			"{html}"
		);
		assert_eq!(html.matches("Mark complete").count(), 4, "{html}");
		assert_eq!(html.matches("Mark incomplete").count(), 4, "{html}");
		assert!(html.contains("aria-pressed=\"true\""), "{html}");
		assert!(html.contains("Write notes"), "{html}");
		assert!(!html.contains("Secret task"), "{html}");
	}

	#[test]
	fn plan_opens_each_period_from_tasks_and_preserves_range_navigation() {
		fn app() -> Element {
			let mut page = use_signal(|| Page::Tasks);
			let view = use_signal(|| PlanView::MultiDay);
			let mut menu_open = use_signal(|| true);
			let mut plan_anchor = use_signal(|| today() - chrono::Duration::days(7));
			let current_day = use_signal(today);
			use_hook(move || {
				let nav = PlanNav {
					page,
					view,
					menu_open,
					plan_anchor,
					current_day,
				};
				for period in PlanView::ALL {
					page.set(Page::Tasks);
					menu_open.set(true);
					nav.choose(period);
					assert_eq!(*page.peek(), Page::Plan);
					assert_eq!(*view.peek(), period);
					assert!(!*menu_open.peek());
					{
						assert_eq!(*plan_anchor.peek(), today());
						let next = today() + chrono::Duration::days(7);
						plan_anchor.set(next);
						nav.choose(period);
						assert_eq!(*plan_anchor.peek(), next);
					}
				}
			});
			rsx! { div {} }
		}
		render(app);
	}

	#[test]
	fn each_task_list_has_the_desktops_field_menu_and_empty_note() {
		for (html, empty) in [
			(
				render_list(|| list_app(TaskTab::Overdue)),
				"Nothing unfinished",
			),
			(
				render_list(|| list_app(TaskTab::Inbox)),
				"Nothing to triage",
			),
			(
				render_list(|| list_app(TaskTab::Today)),
				"No tasks left to slot in today",
			),
			(
				render_list(|| list_app(TaskTab::Backlog)),
				"No tasks on the Backlog list",
			),
		] {
			assert_offers(&html, &["placeholder=\"Find or add a task\"", empty]);
			// The menu comes after the field, on its right.
			let field = html.find("Find or add a task").unwrap();
			assert!(html.find("aria-haspopup=\"menu\"").unwrap() > field);
			// Sorting and cards wait in the menu.
			for gone in ["Sort by", "Select all", ">New task<"] {
				assert!(!html.contains(gone), "{gone}: {html}");
			}
		}
	}

	#[test]
	fn a_task_list_leaves_its_name_and_explanation_to_the_tabs() {
		for html in [
			render_list(|| list_app(TaskTab::Overdue)),
			render_list(|| list_app(TaskTab::Inbox)),
			render_list(|| list_app(TaskTab::Today)),
			render_list(|| list_app(TaskTab::Backlog)),
		] {
			for gone in ["<h1", "<h2", "settings-info", "count-pill"] {
				assert!(!html.contains(gone), "{gone}: {html}");
			}
		}
	}
}

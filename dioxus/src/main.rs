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
#[cfg(target_os = "android")]
mod android_start;
mod app;
mod assist;
mod back;
mod block_marks;
mod calendar_data;
mod calendar_gestures;
mod choice_sheet;
mod clock_rail;
mod create;
mod dashboards;
mod day;
mod day_layout;
mod day_picker;
mod editor;
mod event_placement;
mod fan;
mod fitness;
mod focus;
mod food;
mod habits;
mod life;
mod me;
mod measurements;
mod media_input;
mod metrics;
mod month_picker;
mod more_menu;
mod motion;
mod nav_icon;
mod notes;
mod opening;
mod page_tabs;
mod page_title;
mod pages;
mod people;
mod plan;
mod recurrence;
mod reminders;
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
mod timeline;
mod tracker_nav;
mod travel;
mod unresolved_bar;
mod warnings;
#[cfg(any(target_os = "android", test))]
mod widget;

#[cfg(target_os = "android")]
use android_start::*;
pub(crate) use block_marks::*;
use event_placement::*;
pub(crate) use month_picker::*;
use nav_icon::*;
use pages::*;
pub(crate) use timeline::*;
pub(crate) use unresolved_bar::*;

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
				.with_background_color(window_background())
				.with_custom_head(opening::head()),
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
		.with_cfg(
			dioxus::mobile::Config::new()
				.with_disable_context_menu(false)
				.with_custom_head(opening::head()),
		)
		.launch(App);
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
mod tests;

#[cfg(test)]
mod sheet_tests;

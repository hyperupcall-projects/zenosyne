//! The sheets that edit what the day shows: tasks, events, habits, time blocks
//! and sleep.
//!
//! These offer the same fields as the iced details pane, and write through the
//! same shared functions. A task saves each field as it changes. An event stages
//! its fields until Save, apart from its location and a habit's completion.
//!
//! A sheet stays open while a write is running, so the result always has
//! somewhere to land. Closing during one waits for it to finish.

mod block_tasks;
mod conversion;
mod event;
mod fields;
mod meeting_fields;
mod parts;
mod sleep;
mod task;

pub(crate) use block_tasks::*;
use conversion::*;
use event::*;
pub(crate) use fields::*;
pub(crate) use meeting_fields::*;
pub(crate) use parts::*;
use sleep::*;
use task::*;

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::calendar::all_day::Mode;
use zenosyne_core::calendar::conversion::{Conversion, Kind as ConversionKind};
use zenosyne_core::calendar::event_options::{
	Action as OptionAction, Availability, EventOptions, Method, Unit, Visibility,
};
use zenosyne_core::calendar::meeting;
use zenosyne_core::calendar::{self, EditDraft, Event, SaveScope};
use zenosyne_core::config::{CalendarSettings, Config, ProjectsSettings};
use zenosyne_core::habits::Habit;
use zenosyne_core::places::{self, Found, Place, PlaceSettings};
use zenosyne_core::recurrence;
use zenosyne_core::task_edit::{self, Change};
use zenosyne_core::timeblocking as tb;

use crate::calendar_gestures::scope_choices;
use crate::choice_sheet::ChoiceSheet;
use crate::css_color;
use crate::day::{self, AssignedTask, EditContext, TaskFields, TimeBlock};
use crate::recurrence::RepeatEditor;
use crate::time_span::{
	self, AllDay, DateChip, DurationSlider, Length, NowButton, TimeChip, TimeSpan,
};
use zenosyne_core::calendar::colors::on_color;

/// Runs a blocking write off the UI thread.
pub(crate) async fn worker<T: Send + 'static>(
	work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
	tokio::task::spawn_blocking(work)
		.await
		.map_err(|error| format!("The save worker stopped: {error}"))
		.and_then(|result| result)
}

/// Set by a menu's Edit just before it opens the sheet, so the sheet starts
/// in the editor rather than the read-only summary. Taken when it mounts.
static OPEN_IN_EDITOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes the next sheet to open start in its editor.
pub(crate) fn open_next_in_editor() {
	OPEN_IN_EDITOR.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Ticks a task or habit off, or back on, and returns it as written. Blocks.
pub(crate) fn toggle_completion(event: &Event) -> Result<Event, String> {
	let mut updated = event.clone();
	updated.completed = !updated.completed;
	updated.details.habit_completed_at = updated.completed.then(zenosyne_core::clock::now);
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
}

/// The sheet for whatever kind of item `event` is. An item opens read-only,
/// apart from sleep and a habit being added, and its Edit button brings up
/// the editor.
#[component]
pub fn Editor(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	let mut editing =
		use_signal(|| OPEN_IN_EDITOR.swap(false, std::sync::atomic::Ordering::Relaxed));
	// The item as the summary last wrote it, such as just ticked off.
	let mut edited = use_signal(|| None::<Event>);
	let Some(event) = opened(event, &context) else {
		return rsx! {};
	};
	if editing() || event.details.sleep.is_some() || event.id == crate::habits::NEW_HABIT_ID {
		let event = edited().unwrap_or(event);
		rsx! { EditSheet { event, context, on_close, on_saved, on_config } }
	} else {
		rsx! {
			crate::summary::SummarySheet {
				event, context, on_close, on_saved,
				on_edit: move |current| {
					edited.set(Some(current));
					editing.set(true);
				},
			}
		}
	}
}

/// What opens for `event`: a deadline marker opens its task, and a habit's
/// event is named after the habit.
fn opened(event: Event, context: &EditContext) -> Option<Event> {
	let mut event = if calendar::deadline::is_marker(&event) {
		context
			.events
			.iter()
			.find(|original| original.id == calendar::deadline::source_id(&event.id))?
			.clone()
	} else {
		event
	};
	crate::habits::name_events(std::slice::from_mut(&mut event));
	Some(event)
}

/// The editor for whatever kind of item `event` is.
#[component]
fn EditSheet(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	if event.details.sleep.is_some() {
		rsx! { SleepEditor { event, context, on_close, on_saved, on_config } }
	} else if event.is_task()
		&& event.details.all_day_pair.is_none()
		&& !(event.is_calendar_task() && event.is_habit())
	{
		rsx! { TaskEditor { event, context, on_close, on_saved, on_config } }
	} else {
		rsx! { EventEditor { event, context, on_close, on_saved, on_config } }
	}
}

/// The frame every editor shares. Tapping outside does nothing: a stray tap
/// must not throw away what has been typed.
#[component]
pub(crate) fn Sheet(
	title: String,
	source: day::Source,
	on_close: EventHandler<()>,
	title_control: Option<Element>,
	#[props(default)] external_link: Option<String>,
	color_chip: Option<Element>,
	footer: Option<Element>,
	/// Whether closing it loses something that Back should ask about.
	#[props(default)]
	unsaved: bool,
	children: Element,
) -> Element {
	rsx! {
		div { class: "modal-backdrop editor-backdrop",
			Back { undo: on_close, unsaved }
			div { class: "modal editor", role: "dialog", aria_label: "{title}",
				div { class: "modal-head",
					div { class: "modal-titles",
						div { class: "modal-title-row",
							h2 { class: "modal-title",
								if let Some(control) = title_control {
									{control}
								} else {
									"{title}"
								}
							}
							if let Some(url) = external_link {
								button {
									class: "editor-external-btn",
									r#type: "button",
									title: "Open in Google Calendar",
									aria_label: "Open in Google Calendar",
									onclick: move |_| {
										let url = url.clone();
										spawn(async move {
											let _ = worker(move || calendar::oauth::open_in_browser(&url)).await;
										});
									},
									{open_external_icon()}
								}
							}
							if let Some(chip) = color_chip {
								{chip}
							} else {
								span {
									class: "kind-chip",
									style: "background: {css_color(source.color)}; color: {css_color(on_color(source.color))};",
									"{source.name}"
								}
							}
						}
					}
					button {
						class: "modal-close",
						title: "Close",
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body editor-body", {children} }
				if let Some(footer) = footer {
					div { class: "editor-footer", {footer} }
				}
			}
		}
	}
}

#[cfg(test)]
mod tests;

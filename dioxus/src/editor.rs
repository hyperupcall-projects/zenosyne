//! The sheets that edit what the day shows: tasks, events, habits, time blocks
//! and sleep.
//!
//! These offer the same fields as the iced details pane, and write through the
//! same shared functions. A task saves each field as it changes. An event stages
//! its fields until Save, apart from its location and a habit's completion.
//!
//! A sheet stays open while a write is running, so the result always has
//! somewhere to land. Closing during one waits for it to finish.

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
use crate::repeat::RepeatEditor;
use crate::time_span::{self, AllDay, DateChip, DurationSlider, Length, TimeChip, TimeSpan};
use zenosyne_core::calendar::colors::on_color;

const NO_PROJECT_COLOR: &str = "#9a9a9e";

/// Shared visual grouping for every editor. The sections every item has are
/// headed by the same icons as on the desktop.
#[component]
pub(crate) fn FormSection(title: &'static str, children: Element) -> Element {
	rsx! {
		section { class: "editor-section", aria_label: title,
			h3 { class: "editor-section-title",
				{section_icon(title)}
				"{title}"
			}
			{children}
		}
	}
}

/// The line icon beside a section's title, drawn in the title's color:
/// a calendar page, a details sheet, a folder, or two people.
fn section_icon(title: &str) -> Option<Element> {
	let shape = match title {
		"Occurrence" => rsx! {
			rect { x: "3", y: "4", width: "18", height: "17", rx: "2.5" }
			path { d: "M8 2v4M16 2v4M3 10h18" }
		},
		"Details" => rsx! {
			rect { x: "4", y: "3", width: "16", height: "18", rx: "2.5" }
			path { d: "M8 8.5h8M8 12.5h8M8 16.5h5" }
		},
		"Organization" => rsx! {
			path { d: "M4.5 4H8.6L10.6 6.5H19.5Q21.5 6.5 21.5 8.5V18Q21.5 20 19.5 20H4.5Q2.5 20 2.5 18V6Q2.5 4 4.5 4Z" }
		},
		"Meeting" => rsx! {
			circle { cx: "9", cy: "7.5", r: "3.5" }
			path { d: "M2.5 20V19Q2.5 15 6.5 15H11.5Q15.5 15 15.5 19V20" }
			path { d: "M15.5 4.2Q18.2 4.9 18.2 7.5Q18.2 10.1 15.5 10.8M18.5 15.2Q21.5 16 21.5 19V20" }
		},
		_ => return None,
	};
	Some(rsx! {
		svg {
			class: "section-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{shape}
		}
	})
}

fn trash_icon() -> Element {
	rsx! {
		svg {
			class: "editor-footer-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4 6.5h16" }
			path { d: "M9 6.5V4.5Q9 3.5 10 3.5h4Q15 3.5 15 4.5V6.5" }
			path { d: "M6 6.5L7 19Q7.2 20.5 8.7 20.5h6.6Q16.8 20.5 17 19L18 6.5" }
			path { d: "M10 10.5v6M14 10.5v6" }
		}
	}
}

fn chevron_up_icon() -> Element {
	rsx! {
		svg {
			class: "editor-footer-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.5",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4.5 15.5L12 8l7.5 7.5" }
		}
	}
}

fn chevron_down_icon() -> Element {
	rsx! {
		svg {
			class: "editor-footer-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.5",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4.5 8.5L12 16l7.5-7.5" }
		}
	}
}

fn open_external_icon() -> Element {
	rsx! {
		svg {
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M18 13v5a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V7.5A1.5 1.5 0 0 1 6 6h5" }
			path { d: "M14.5 4.5h5v5" }
			path { d: "M10.5 13.5l9-9" }
		}
	}
}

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

/// The heading becomes a field only after a tap, as on the desktop.
#[component]
pub(crate) fn EditableTitle(
	value: String,
	busy: bool,
	readonly: bool,
	on_input: EventHandler<String>,
	on_commit: Option<EventHandler<()>>,
) -> Element {
	let mut editing = use_signal(|| false);
	let mut before_edit = use_signal(String::new);
	let finish = use_callback(move |()| {
		if !editing() {
			return;
		}
		editing.set(false);
		if let Some(commit) = on_commit {
			commit.call(());
		}
	});
	if readonly {
		return rsx! { "{value}" };
	}
	if editing() {
		rsx! {
			input {
				class: "client-input editor-title-input",
				r#type: "text",
				aria_label: "Title",
				disabled: busy,
				value,
				onmounted: move |event| async move {
					let _ = event.set_focus(true).await;
				},
				oninput: move |event| on_input.call(event.value()),
				onblur: move |_| finish.call(()),
				onkeydown: move |event| match event.key() {
					Key::Enter if !event.is_composing() => {
						event.prevent_default();
						finish.call(());
					}
					Key::Escape => {
						event.prevent_default();
						event.stop_propagation();
						editing.set(false);
						on_input.call(before_edit());
					}
					_ => {}
				},
			}
		}
	} else {
		rsx! {
			button {
				class: "editor-title-button",
				r#type: "button",
				aria_label: "Edit title: {value}",
				disabled: busy,
				onclick: move |_| {
					before_edit.set(value.clone());
					editing.set(true);
				},
				if value.is_empty() { "Add title" } else { "{value}" }
			}
		}
	}
}

/// The desktop's kind chip opens the item's color controls below the heading.
#[component]
pub(crate) fn ColorChip(
	source: day::Source,
	value: String,
	busy: bool,
	on_input: EventHandler<String>,
	on_pick: EventHandler<String>,
	conversion: Option<(ConversionKind, Result<Conversion, String>)>,
	on_convert: Option<EventHandler<Conversion>>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut confirmation = use_signal(|| None::<Conversion>);
	let mut problem = use_signal(|| None::<String>);
	let menu_label = if conversion.is_some() {
		"Item options"
	} else {
		"Change color"
	};
	let chip_label = if conversion.is_some() {
		format!("Options for {}", source.name)
	} else {
		format!("Change color for {}", source.name)
	};
	let mut trigger = use_signal(|| None::<std::rc::Rc<MountedData>>);
	let dismiss = use_callback(move |()| {
		open.set(false);
		confirmation.set(None);
		problem.set(None);
		if let Some(button) = trigger.peek().clone() {
			spawn(async move {
				let _ = button.set_focus(true).await;
			});
		}
	});
	rsx! {
		div { class: "editor-color-control",
			onkeydown: move |event| {
				if open() && event.key() == Key::Escape {
					event.stop_propagation();
					event.prevent_default();
					dismiss.call(());
				}
			},
			button {
				class: "kind-chip color-chip",
				r#type: "button",
				disabled: busy,
				style: "background: {css_color(source.color)}; color: {css_color(on_color(source.color))};",
				aria_label: chip_label,
				aria_haspopup: "dialog",
				aria_expanded: open(),
				onmounted: move |event| trigger.set(Some(event.data())),
				onclick: move |_| {
					if open() {
						dismiss.call(());
					} else {
						open.set(true);
					}
				},
				"{source.name}"
			}
			if open() {
				Back { undo: dismiss }
				div { class: "color-menu-dismiss", onclick: move |_| dismiss.call(()) }
				div {
					class: "color-menu",
					role: "dialog",
					aria_label: menu_label,
					tabindex: "-1",
					onmounted: move |event| async move {
						let _ = event.set_focus(true).await;
					},
					if let Some(plan) = confirmation() {
						div { class: "color-conversion-confirm", tabindex: "-1",
							onmounted: move |event| async move { let _ = event.set_focus(true).await; },
							strong { "{plan.kind.action()}" }
							ul {
								for warning in &plan.warnings {
									li { "{warning}" }
								}
							}
							div { class: "color-conversion-actions",
								button { class: "btn", r#type: "button",
									aria_label: match plan.kind {
										ConversionKind::EventToTask => "Cancel event conversion",
										ConversionKind::TaskToTimeBlock => "Cancel task conversion",
									},
									onclick: move |_| confirmation.set(None),
									"Cancel"
								}
								button { class: "btn primary", r#type: "button", aria_label: "Confirm conversion", disabled: busy,
									onclick: move |_| {
										if let Some(on_convert) = on_convert {
											dismiss.call(());
											on_convert.call(plan.clone());
										}
									},
									"Convert"
								}
							}
						}
					} else {
						ColorField {
							value, busy, on_input,
							on_pick: move |value| {
								dismiss.call(());
								on_pick.call(value);
							},
						}
						if let Some((kind, plan)) = conversion {
							div { class: "color-conversion",
								button { class: "color-conversion-switch", r#type: "button", role: "switch", aria_checked: "false", aria_label: kind.action(), disabled: busy,
									onclick: move |_| {
										let reviewed = plan.clone().and_then(|mut conversion| {
											if conversion.kind == ConversionKind::TaskToTimeBlock {
												conversion.review_work_log(&day::load_config().task_work)?;
											}
											Ok(conversion)
										});
										match (reviewed, on_convert) {
											(Ok(plan), Some(on_convert)) if plan.warnings.is_empty() => {
												dismiss.call(());
												on_convert.call(plan);
											}
											(Ok(plan), Some(_)) => confirmation.set(Some(plan)),
											(Err(message), _) => problem.set(Some(message)),
											_ => {}
										}
									},
									span { class: "color-conversion-track", aria_hidden: "true" }
									"{kind.action()}"
								}
								if let Some(message) = problem() {
									p { class: "editor-error", role: "alert", "{message}" }
								}
							}
						}
					}
				}
			}
		}
	}
}

fn conversion_plan(
	event: &Event,
	context: &EditContext,
	unsaved: bool,
) -> Option<(ConversionKind, Result<Conversion, String>)> {
	let notes = try_use_context::<crate::notes::NotesStore>();
	let kind = Conversion::kind(event, &context.settings, &context.calendars)?;
	let plan = Conversion::plan(
		event,
		&context.settings,
		&context.calendars,
		&context.places.places,
		&context.places.event_places,
		zenosyne_core::clock::now(),
	)
	.map(|mut plan| {
		let linked = crate::notes::target_with(event, &context.settings, None)
			.zip(notes)
			.is_some_and(|(target, notes)| !notes.library.read().linked(&target).is_empty());
		plan.warn_about_editor_changes(unsaved, linked);
		plan
	});
	Some((kind, plan))
}

fn use_conversion(
	mut busy: Signal<bool>,
	mut closing: Signal<bool>,
	mut error: Signal<Option<String>>,
	on_saved: EventHandler<()>,
	on_close: EventHandler<()>,
) -> Callback<Conversion> {
	use_callback(move |conversion: Conversion| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || conversion.save()).await;
			busy.set(false);
			match result {
				Ok(_) => {
					on_saved.call(());
					on_close.call(());
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
					on_saved.call(());
				}
			}
		});
	})
}

// ------------------------------------------------------------------- tasks

#[component]
fn TaskEditor(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	let habits = crate::notes::use_habits();
	let initial = event.clone();
	let mut task = use_signal(move || initial);
	let seed = event.clone();
	let seed_settings = context.settings.clone();
	let mut fields = use_signal(move || TaskFields::new(&seed, &seed_settings));
	let mut busy = use_signal(|| false);
	let mut closing = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	let repeat_seed = event.clone();
	let mut task_rule = use_signal(move || EditDraft::from_event(&repeat_seed).rule);
	let repeat_loading_seed = event.details.recurring_event_id.is_some();
	let mut repeat_loading = use_signal(move || repeat_loading_seed);
	let load_repeat_settings = context.settings.clone();
	let load_repeat_event = event.clone();
	let _repeat_load = use_resource(move || {
		let settings = load_repeat_settings.clone();
		let event = load_repeat_event.clone();
		async move {
			if !repeat_loading_seed {
				return;
			}
			match worker(move || {
				calendar::habit_edit_draft(
					&calendar::GoogleClient::from_settings(&settings),
					&event,
				)
			})
			.await
			{
				Ok((_, draft)) => {
					task_rule.set(draft.rule);
					repeat_loading.set(false);
				}
				Err(message) => error.set(Some(message)),
			}
		}
	});
	// A task repeating with its block stops from this occurrence on: it and
	// the later ones are deleted.
	let stop_repeating = use_callback(move |()| {
		if busy() {
			return;
		}
		let current = task();
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || {
				calendar::delete_event_scope(
					&current.calendar_id,
					&current.id,
					SaveScope::CurrentAndFuture,
					false,
				)
			})
			.await;
			busy.set(false);
			match result {
				Ok(()) => {
					on_saved.call(());
					on_close.call(());
				}
				Err(message) => error.set(Some(message)),
			}
		});
	});
	let repeat_settings = context.settings.clone();
	let repeat = use_callback(move |action: recurrence::Action| {
		if busy() {
			return;
		}
		let current = task();
		if !current.is_calendar_task() {
			return;
		}
		busy.set(true);
		error.set(None);
		let settings = repeat_settings.clone();
		let rule = task_rule();
		spawn(async move {
			let result = worker(move || {
				let (source, mut draft) = if current.details.recurring_event_id.is_some() {
					calendar::habit_edit_draft(
						&calendar::GoogleClient::from_settings(&settings),
						&current,
					)?
				} else {
					(current.clone(), EditDraft::from_event(&current))
				};
				if source.details.recurring_event_id.is_none() {
					draft.rule = rule;
				}
				draft.rule.apply_action(action, draft.start.date_naive());
				draft.recurrence_changed = true;
				calendar::save_event_scope(
					&source,
					&draft,
					SaveScope::All,
					&draft.description,
					None,
				)?;
				let mut updated = current;
				updated.details.recurrence = draft.recurrence_lines()?;
				Ok((updated, draft.rule))
			})
			.await;
			busy.set(false);
			match result {
				Ok((updated, rule)) => {
					task.set(updated);
					task_rule.set(rule);
					on_saved.call(());
				}
				Err(message) => error.set(Some(message)),
			}
			if closing() {
				on_close.call(());
			}
		});
	});
	let timed_deadline =
		calendar::deadline::get(&event).is_some_and(|deadline| deadline.time.is_some());
	let mut editing_deadline_time = use_signal(move || timed_deadline);
	let mut backlog_open = use_signal(|| false);
	// The occurrences being confirmed for deletion. A task that repeats
	// first offers which ones, from `delete_menu`.
	let mut confirm_delete = use_signal(|| None::<SaveScope>);
	let mut delete_menu = use_signal(|| false);

	let close = move |_: ()| {
		if busy() {
			closing.set(true);
		} else {
			on_close.call(());
		}
	};

	// The one way a task field is written. The returned task replaces the one
	// held here, so its possibly new id is what the next write uses.
	let write_context = context.clone();
	let apply = use_callback(move |change: Change| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		let current = task();
		let context = write_context.clone();
		let settings = context.settings.clone();
		spawn(async move {
			let result = worker(move || day::save_task(current, change, &context)).await;
			busy.set(false);
			match result {
				Ok(saved) => {
					fields.set(TaskFields::new(&saved, &settings));
					task.set(saved);
					on_saved.call(());
					if closing() {
						on_close.call(());
					}
				}
				// Stay open whatever was asked meanwhile, so the error is seen.
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});
	let mut submit = move |change: Result<Change, String>| match change {
		Ok(change) => apply.call(change),
		Err(message) => error.set(Some(message)),
	};

	let set_status = use_callback(move |status: tb::TaskStatus| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		let current = task();
		spawn(async move {
			let result = worker(move || calendar::set_linked_task_status(&current, status)).await;
			busy.set(false);
			match result {
				Ok(saved) => {
					crate::habits::record_completion(&saved);
					task.set(saved);
					on_saved.call(());
					if closing() {
						on_close.call(());
					}
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});

	let delete_settings = context.settings.clone();
	let delete = use_callback(move |scope: SaveScope| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		let current = task();
		let settings = delete_settings.clone();
		spawn(async move {
			let result = worker(move || {
				if !(current.is_calendar_task() && current.is_recurring()) {
					calendar::delete_task(&current, settings.app_calendar.as_deref())
				} else {
					calendar::delete_event_scope(&current.calendar_id, &current.id, scope, false)
				}
			})
			.await;
			busy.set(false);
			match result {
				Ok(()) => {
					on_saved.call(());
					on_close.call(());
				}
				Err(message) => {
					closing.set(false);
					confirm_delete.set(None);
					error.set(Some(message));
				}
			}
		});
	});

	let current = task();
	let metadata = tb::metadata(&current);
	let values = fields();
	let conversion = conversion_plan(
		&current,
		&context,
		values != TaskFields::new(&current, &context.settings),
	);
	let convert = use_conversion(busy, closing, error, on_saved, on_close);
	let is_busy = busy();
	let dated = !values.date.trim().is_empty();
	// Without a day, or for all of it, a task has no clock times.
	let timed = dated && !current.all_day;
	let clock_minutes = |text: &str| {
		calendar::parse_clock(text).map(|(hour, minute)| i64::from(hour * 60 + minute))
	};
	// Where the task starts in its day, and how long it lasts.
	let due_length = clock_minutes(&values.start)
		.zip(clock_minutes(&values.end))
		.filter(|(start, end)| timed && end > start)
		.map(|(start, end)| (start, end - start));
	let status = tb::task_status(&current);
	// An occurrence of a repeating task, or the series itself, is deleted
	// with a choice of which occurrences go, as an event is.
	let series = current.is_calendar_task() && current.is_recurring();
	let repeat_anchor = if current.is_calendar_task() {
		current.start.date_naive()
	} else {
		calendar::day_at(
			zenosyne_core::clock::now(),
			context.settings.day_start_hour(),
		)
	};
	let source = day::source_label(&current, &context);
	let untriaged = day::untriaged(&current, &context);
	let triage_error = task_edit::triage_error(&current, &context.settings.triage);
	let place = places::place_of(
		&context.places.places,
		&context.places.event_places,
		&current,
	)
	.and_then(|id| context.places.place(id))
	.cloned();
	let projects = metadata.projects.clone();
	let projects_to_add = projects.clone();
	let projects_to_remove = projects.clone();
	let label_task = current.clone();
	let remove_labels = metadata.labels.clone();
	let title = values.title.clone();

	rsx! {
		Sheet {
			title: "{title}",
			source: source.clone(),
			on_close: close,
			title_control: rsx! {
				EditableTitle {
					value: values.title.clone(), busy: is_busy,
					readonly: event.linked_habit_id().is_some(),
					on_input: move |value| fields.write().title = value,
					on_commit: move |_| {
						match fields.peek().title_change() {
							Ok(title) if title != task.peek().title => apply.call(Change::Title(title)),
							Ok(_) => {}
							Err(message) => error.set(Some(message)),
						}
					},
				}
			},
			color_chip: rsx! {
				ColorChip { source, value: values.color_input.clone(), busy: is_busy || repeat_loading(),
					conversion, on_convert: convert,
					on_input: move |v| fields.write().color_input = v,
					on_pick: move |v: String| {
						match calendar::colors::selection(&v) {
							Ok(color) => apply.call(Change::Color(color)),
							Err(message) => error.set(Some(message)),
						}
					},
				}
			},
			if let Some(message) = error() {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			FormSection { title: "Occurrence",
				if tb::is_follower(&current) {
					p { class: "hint",
						"Repeats with its time block, on the block's days and at its time. Change it from the time block."
					}
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: move |_| stop_repeating.call(()),
						"Stop from this day"
					}
				} else {
					// Each pick is saved as it is made, like the desktop's. Times
					// only mean something once there is a day to put them on.
					Field { label: "Due Date",
						TimeSpan {
							all_day: dated.then(|| rsx! {
								AllDay {
									mode: if current.all_day {
										Mode::Only
									} else if current.all_day_combined() {
										Mode::Combined
									} else {
										Mode::Intraday
									},
									disabled: is_busy,
									on_select: move |mode: Mode| {
										let estimate = tb::metadata(&task.peek()).minutes;
										let was = task.peek().all_day_combined();
										let fields = fields.peek();
										submit(if mode == Mode::Only {
											fields.day_change()
										} else {
											fields
												.time_change(estimate)
												.map(|change| change.with_all_day_combined(mode == Mode::Combined, was))
										});
									},
								}
							}),
							start_label: "Start",
							start: rsx! {
								DateChip {
									value: values.date.clone(),
									label: "Due date",
									disabled: is_busy,
									on_change: move |value: String| {
										fields.write().date = value;
										let estimate = tb::metadata(&task.peek()).minutes;
										let fields = fields.peek();
										submit(if timed && !fields.date.is_empty() { fields.time_change(estimate) } else { fields.day_change() });
									},
								}
								if timed {
									TimeChip {
										value: values.start.clone(),
										label: "Start time",
										format: context.time_format,
										disabled: is_busy,
										on_change: move |value: String| {
											{
												let mut fields = fields.write();
												if let Some(end) = task_edit::end_keeping_length(&fields.start, &fields.end, &value) {
													fields.end = end;
												}
												fields.start = value;
											}
											let estimate = tb::metadata(&task.peek()).minutes;
											submit(fields.peek().time_change(estimate));
										},
									}
								}
							},
							length: due_length.map(|(start, length)| if metadata.minutes > 0 {
								// The estimate sets how long it lasts.
								rsx! { p { class: "hint", "Lasts {day::duration_label(metadata.minutes)}, its estimate." } }
							} else {
								rsx! {
									Length {
										minutes: length,
										// A task starts and ends on its one day.
										longest: Some(24 * 60 - 1 - start),
										disabled: is_busy,
										on_change: move |length: i64| {
											let end = start + length;
											fields.write().end = format!("{:02}:{:02}", end / 60, end % 60);
											submit(fields.peek().time_change(0));
										},
									}
								}
							}),
							end_label: timed.then_some("End"),
							end: timed.then(|| rsx! {
								TimeChip {
									value: values.end.clone(),
									label: "End time",
									format: context.time_format,
									disabled: is_busy || metadata.minutes > 0,
									on_change: move |value: String| {
										fields.write().end = value;
										submit(fields.peek().time_change(0));
									},
								}
							}),
						}
					}
					// A task in a time block repeats with the block if at all.
					// One with no day yet starts repeating today.
					if !tb::is_assigned(&current) {
						RepeatEditor {
							rule: task_rule(),
							anchor: repeat_anchor,
							first_day: context.settings.first_day_of_week,
							busy: is_busy || repeat_loading(),
							on_action: move |action: recurrence::Action| {
								if task.peek().is_calendar_task() {
									repeat.call(action);
								} else {
									let mut rule = task_rule();
									rule.apply_action(action, repeat_anchor);
									task_rule.set(rule.clone());
									apply.call(Change::Repeat(rule));
								}
							},
						}
					}
				}
				Field { label: "Deadline",
					input {
						class: "client-input",
						r#type: "date",
						disabled: is_busy,
						value: "{values.deadline}",
						oninput: move |event| fields.write().deadline = event.value(),
					}
					button {
						class: "btn primary editor-wide",
						disabled: is_busy,
						onclick: move |_| submit(fields.peek().deadline_change(false)),
						"Schedule Day"
					}
					div { class: "editor-row",
						button {
							class: "btn editor-grow",
							disabled: is_busy,
							onclick: move |_| editing_deadline_time.toggle(),
							"Schedule Time"
						}
						button {
							class: "btn editor-grow",
							disabled: is_busy,
							onclick: move |_| submit(fields.peek().deadline_change(false)),
							"Reset Time"
						}
					}
					if editing_deadline_time() {
						input {
							class: "client-input",
							r#type: "time",
							aria_label: "Deadline time",
							disabled: is_busy,
							value: "{values.deadline_time}",
							oninput: move |event| fields.write().deadline_time = event.value(),
						}
						button {
							class: "btn primary editor-wide",
							disabled: is_busy,
							onclick: move |_| submit(fields.peek().deadline_change(true)),
							"Save time"
						}
					}
				}
			}
			FormSection { title: "Details",
				DescriptionField {
					value: values.description.clone(),
					busy: is_busy,
					on_input: move |value: String| fields.write().description = value,
					on_commit: move |value: String| {
						fields.write().description = value.clone();
						if value != task.peek().details.description {
							apply.call(Change::Description(value));
						}
					},
				}
				LocationField {
					current: place,
					text: current.details.location.clone(),
					places: context.places.clone(),
					busy: is_busy,
					on_error: move |message| error.set(Some(message)),
					on_pick: move |place: Option<Place>| {
						if let Some(config) = place.as_ref().map(|_| day::load_config()) {
							on_config.call(config);
						}
						apply.call(Change::Location(place.map(|place| place.id)));
					},
				}
			}
			FormSection { title: "Organization",
				ProjectsField {
					selected: projects,
					projects: context.projects.clone(),
					busy: is_busy,
					on_add: move |id| {
						let mut ids = projects_to_add.clone();
						ids.push(id);
						ids.sort_unstable();
						apply.call(Change::Projects(ids));
					},
					on_remove: move |id| {
						let mut ids = projects_to_remove.clone();
						ids.retain(|existing| *existing != id);
						apply.call(Change::Projects(ids));
					},
				}
				LabelsField {
					labels: metadata.labels.clone(),
					events: context.events.clone(),
					busy: is_busy,
					on_add: move |label: String| {
						match day::with_label(&label_task, &label) {
							Ok(Some(labels)) => apply.call(Change::Labels(labels)),
							Ok(None) => {}
							Err(message) => error.set(Some(message)),
						}
					},
					on_remove: move |label: String| {
						let mut labels = remove_labels.clone();
						labels.retain(|existing| !existing.eq_ignore_ascii_case(&label));
						apply.call(Change::Labels(labels));
					},
				}
				Field { label: "Estimate (minutes)",
					input {
						class: "client-input",
						r#type: "number",
						inputmode: "numeric",
						min: "0",
						max: "10080",
						disabled: is_busy,
						value: "{values.estimate}",
						oninput: move |event| fields.write().estimate = event.value(),
						onchange: move |_| {
							match fields.peek().estimate_change() {
								Ok(minutes) if minutes != tb::metadata(&task.peek()).minutes => {
									apply.call(Change::Estimate(minutes));
								}
								Ok(_) => {}
								Err(message) => error.set(Some(message)),
							}
						},
					}
				}
				Field { label: "Priority",
					div { class: "editor-row",
						{
							tb::Priority::ALL.into_iter().map(|priority| {
								let selected = Some(priority) == metadata.priority;
								rsx! {
									button {
										key: "{priority.label()}",
										class: "btn editor-grow priority",
										"data-priority": priority.key(),
										aria_pressed: selected.to_string(),
										disabled: is_busy,
										onclick: move |_| {
											if !selected {
												apply.call(Change::Priority(Some(priority)));
											}
										},
										"{priority.label()}"
									}
								}
							})
						}
					}
				}
				if let Some(target) = crate::notes::target_with(&event, &context.settings, habits) {
					crate::notes::LinkedNotes {
						target,
						former: crate::notes::former_target_of(&event, &context.settings),
					}
				}
			}
			div { class: "editor-actions",
				if untriaged {
					button {
						class: "btn primary editor-wide",
						disabled: is_busy,
						onclick: move |_| {
							// Nothing is sent to Google until every required field is there.
							match triage_error.clone() {
								Some(message) => error.set(Some(message)),
								None => apply.call(Change::Triaged),
							}
						},
						"Triage"
					}
				}
				button {
					class: "btn primary editor-wide",
					disabled: is_busy,
					onclick: move |_| {
						set_status.call(if status == tb::TaskStatus::Completed {
							tb::TaskStatus::Active
						} else {
							tb::TaskStatus::Completed
						});
					},
					if current.is_habit() {
						if status == tb::TaskStatus::Completed { "Mark as not done" } else { "Mark as done" }
					} else if status == tb::TaskStatus::Completed { "Uncomplete task" } else { "Complete task" }
				}
				button {
					class: "btn editor-wide",
					disabled: is_busy,
					onclick: move |_| {
						set_status.call(if status == tb::TaskStatus::Ignored {
							tb::TaskStatus::Active
						} else {
							tb::TaskStatus::Ignored
						});
					},
					if status == tb::TaskStatus::Ignored { "Unignore Task" } else { "Ignore Task" }
				}
				button {
					class: "btn editor-wide",
					disabled: is_busy,
					onclick: move |_| apply.call(Change::Inbox),
					"Move to inbox"
				}
				button {
					class: "btn editor-wide",
					disabled: is_busy,
					aria_expanded: backlog_open().to_string(),
					onclick: move |_| backlog_open.toggle(),
					"Move to backlog"
				}
				if backlog_open() {
					Back { undo: move |()| backlog_open.set(false) }
					div { class: "editor-choices",
						for section in tb::BacklogSection::ALL {
							button {
								key: "{section.label()}",
								class: "btn editor-wide",
								disabled: is_busy,
								onclick: move |_| {
									backlog_open.set(false);
									apply.call(Change::Backlog(Some(section)));
								},
								"{section.label()}"
							}
						}
					}
				}
				if let Some(scope) = confirm_delete() {
					Back { undo: move |()| confirm_delete.set(None) }
					div { class: "editor-confirm", role: "alert",
						if series {
							p {
								match scope {
									SaveScope::Current => "Delete this task?",
									SaveScope::CurrentAndFuture => "Delete this and future tasks?",
									SaveScope::All => "Delete all tasks in this series?",
								}
							}
							p { class: "hint",
								match scope {
									SaveScope::Current => "This removes the task from Google Calendar.",
									SaveScope::CurrentAndFuture => "This removes this task and future tasks in its series from Google Calendar.",
									SaveScope::All => "This removes every task in this series from Google Calendar.",
								}
							}
						} else {
							p { "Are you sure you want to delete this task?" }
							p { class: "hint", "This removes the task from Google Tasks and its planned time." }
						}
						div { class: "editor-row",
							button {
								class: "btn editor-grow",
								disabled: is_busy,
								onclick: move |_| confirm_delete.set(None),
								"Cancel"
							}
							button {
								class: "btn danger editor-grow",
								disabled: is_busy,
								onclick: move |_| delete.call(scope),
								"Delete"
							}
						}
					}
				} else if series {
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						aria_expanded: delete_menu().to_string(),
						onclick: move |_| delete_menu.toggle(),
						"Delete task"
					}
					if delete_menu() {
						Back { undo: move |()| delete_menu.set(false) }
						div { class: "editor-choices",
							for (label, scope) in [
								("Delete current task", SaveScope::Current),
								("Delete current and future tasks", SaveScope::CurrentAndFuture),
								("Delete all tasks", SaveScope::All),
							] {
								button {
									key: "{label}",
									class: "btn editor-wide",
									disabled: is_busy,
									onclick: move |_| {
										delete_menu.set(false);
										confirm_delete.set(Some(scope));
									},
									"{label}"
								}
							}
						}
					}
				} else {
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: move |_| confirm_delete.set(Some(SaveScope::Current)),
						"Delete task"
					}
				}
			}
			{is_busy.then(|| rsx! { p { class: "hint editor-status", role: "status", "Saving…" } })}
		}
	}
}

// ------------------------------------------------------------------ events

/// Calendar events, habits and time blocks.
#[component]
fn EventEditor(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	let habits = crate::notes::use_habits();
	let initial = event.clone();
	let mut original = use_signal(move || initial);
	let recurring = event.details.recurring_event_id.is_some();
	let seed = event.clone();
	let pair_events = context.events.clone();
	let mut draft = use_signal(move || {
		let mut draft = EditDraft::from_event(&seed).paired_in(&seed, &pair_events);
		// A series' occurrence does not carry its repeat rule; that comes from
		// the master, which is loaded below.
		draft.loading = recurring;
		draft
	});
	let mut opened = use_signal(|| draft.peek().clone());
	let mut busy = use_signal(|| false);
	let mut closing = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	let mut attempt = use_signal(|| 0u32);
	let mut save_menu = use_signal(|| false);
	let mut delete_menu = use_signal(|| false);
	// The scope being confirmed, and whether a time block's planned tasks
	// and habits go with it.
	let mut pending_delete = use_signal(|| None::<(SaveScope, bool)>);
	let mut pending_time_scope = use_signal(|| false);
	let mut completing = use_signal(|| false);

	let load_settings = context.settings.clone();
	let load_events = context.events.clone();
	let _load = use_resource(move || {
		let _ = attempt();
		let settings = load_settings.clone();
		let events = load_events.clone();
		let event = original.peek().clone();
		async move {
			if !recurring {
				return;
			}
			let result = worker(move || {
				calendar::habit_edit_draft(
					&calendar::GoogleClient::from_settings(&settings),
					&event,
				)
			})
			.await;
			match result {
				Ok((mut occurrence, mut loaded)) => {
					crate::habits::name_events(std::slice::from_mut(&mut occurrence));
					if occurrence.linked_habit_id().is_some() {
						loaded.title.clone_from(&occurrence.title);
					}
					let loaded = loaded.paired_in(&occurrence, &events);
					original.set(occurrence);
					opened.set(loaded.clone());
					draft.set(loaded);
					error.set(None);
				}
				Err(message) => error.set(Some(message)),
			}
		}
	});

	let close = use_callback(move |()| {
		if busy() || completing() {
			closing.set(true);
		} else {
			on_close.call(());
		}
	});

	let save_context = context.clone();
	let notes_store = try_use_context::<crate::notes::NotesStore>();
	let save = use_callback(move |scope: SaveScope| {
		if busy() {
			return;
		}
		pending_time_scope.set(false);
		save_menu.set(false);
		delete_menu.set(false);
		let mut current = draft();
		current.meeting.add_typed_address();
		// Kept in the editor, so saving again finds the same pair.
		if let Err(message) = current.ensure_pair_key() {
			error.set(Some(message));
			return;
		}
		draft.write().all_day_pair.clone_from(&current.all_day_pair);
		let mut source = original();
		crate::habits::name_events(std::slice::from_mut(&mut source));
		if source.linked_habit_id().is_some() {
			current.title.clone_from(&source.title);
		}
		let context = save_context.clone();
		let staged = current.notes.clone();
		let config_changed = current.place.is_some();
		let target = crate::notes::target_with(&source, &context.settings, habits);
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || day::save_event(&source, &current, scope, &context)).await;
			busy.set(false);
			match result {
				Ok(()) => {
					// The notes connected here go as far as the save's scope.
					if let (Some(store), Some(target)) = (notes_store, target)
						&& !staged.is_empty()
					{
						let mut library = store.library;
						library.write().apply_staged(&staged, &target, scope.into());
						store.touched();
					}
					if config_changed {
						on_config.call(day::load_config());
					}
					on_saved.call(());
					on_close.call(());
				}
				// The sheet stays open so the half-filled edit is not lost.
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});

	let delete = use_callback(move |(scope, with_tasks): (SaveScope, bool)| {
		if busy() {
			return;
		}
		let source = original();
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || {
				if with_tasks {
					calendar::delete_block_with_tasks(&source, scope, false)
				} else {
					calendar::delete_event_scope(&source.calendar_id, &source.id, scope, false)
				}
			})
			.await;
			busy.set(false);
			pending_delete.set(None);
			match result {
				Ok(()) => {
					on_saved.call(());
					on_close.call(());
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});

	// The place waits for Save, like the other fields, and goes as far along
	// a series as the save's scope.
	let set_place = use_callback(move |place: Option<Place>| {
		if busy() {
			return;
		}
		draft.write().place = Some(calendar::PlacePick {
			id: place.as_ref().map(|place| place.id),
			location: place
				.as_ref()
				.map(places::location_text)
				.unwrap_or_default(),
		});
	});

	let toggle_completed = use_callback(move |()| {
		if completing() {
			return;
		}
		let current = original();
		crate::motion::ticked(!current.completed, current.details.habit);
		completing.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || toggle_completion(&current)).await;
			completing.set(false);
			match result {
				Ok(updated) => {
					crate::habits::record_completion(&updated);
					original.set(updated);
					on_saved.call(());
					if closing() && !busy() {
						on_close.call(());
					}
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});

	let mut source_event = original();
	crate::habits::name_events(std::slice::from_mut(&mut source_event));
	let mut values = draft();
	if source_event.linked_habit_id().is_some() {
		values.title.clone_from(&source_event.title);
	}
	let is_busy = busy() || values.loading;
	let conversion = conversion_plan(
		&source_event,
		&context,
		values.changes(&source_event)
			|| values.hidden.is_some()
			|| !values.notes.is_empty()
			|| !values.label_draft.is_empty(),
	);
	let convert = use_conversion(busy, closing, error, on_saved, on_close);
	let habit = source_event.is_habit();
	let assigned = tb::is_assigned(&source_event);
	let source = day::source_label(&source_event, &context);
	let place = match &values.place {
		Some(pick) => pick.id,
		None => places::place_of(
			&context.places.places,
			&context.places.event_places,
			&source_event,
		),
	}
	.and_then(|id| context.places.place(id))
	.cloned();
	let title = values.title.clone();
	let series = source_event.is_recurring();
	// A time block can take the tasks and habits planned in it along.
	let block = tb::is_block(&source_event, &context.settings);
	let block_has_tasks = block
		&& !series
		&& !tb::membership::tasks_in(
			&source_event,
			&context.events,
			context.settings.day_start_hour(),
		)
		.is_empty();
	let anchor = values.start.date_naive();
	let location_text = match &values.place {
		Some(pick) => pick.location.clone(),
		None => source_event.details.location.clone(),
	};
	let completed = source_event.completed;
	// A habit event that is not on Google yet has nothing to delete, complete
	// or locate until it is created.
	let new = source_event.id == crate::habits::NEW_HABIT_ID;
	let move_targets: Vec<calendar::Calendar> = if source_event.is_task()
		|| source_event.details.habit
		|| source_event.details.sleep.is_some()
		|| block
		|| source_event.is_calendar_task()
	{
		Vec::new()
	} else {
		let targets: Vec<_> = context
			.calendars
			.iter()
			.filter(|c| !c.is_task_list() && !c.is_app_calendar(&context.settings))
			.cloned()
			.collect();
		if targets.len() >= 2 && targets.iter().any(|c| c.id == source_event.calendar_id) {
			targets
		} else {
			Vec::new()
		}
	};
	let external_link =
		(!new && source_event.task_ref().is_none() && !source_event.details.link.is_empty())
			.then(|| source_event.details.link.clone());

	let footer = rsx! {
		if pending_time_scope() {
			ChoiceSheet {
				title: "Apply this change to…",
				choices: scope_choices(&original()).map(|(label, _)| label.to_owned()).to_vec(),
				on_choose: move |choice: usize| save.call(scope_choices(&original())[choice].1),
				on_cancel: move |()| pending_time_scope.set(false),
			}
		}
		if let Some((scope, with_tasks)) = pending_delete() {
			Back { undo: move |()| pending_delete.set(None) }
			div { class: "editor-confirm", role: "alert",
				p {
					match (scope, with_tasks) {
						(SaveScope::Current, false) => "Delete this event?",
						(SaveScope::Current, true) => "Delete this event and its planned tasks?",
						(SaveScope::CurrentAndFuture, false) => "Delete this and future events?",
						(SaveScope::CurrentAndFuture, true) => "Delete this and future events, including planned tasks?",
						(SaveScope::All, false) => "Delete all events in this series?",
						(SaveScope::All, true) => "Delete all events in this series, including planned tasks?",
					}
				}
				p { class: "hint",
					match scope {
						SaveScope::Current => "This removes the event from Google Calendar.",
						SaveScope::CurrentAndFuture => "This removes this event and future events in its series from Google Calendar.",
						SaveScope::All => "This removes every event in this series from Google Calendar.",
					}
					if with_tasks {
						" The tasks and habits planned in them are deleted too."
					}
				}
				div { class: "editor-row",
					button {
						class: "btn editor-grow",
						disabled: is_busy,
						onclick: move |_| pending_delete.set(None),
						"Cancel"
					}
					button {
						class: "btn danger editor-grow",
						disabled: is_busy,
						onclick: move |_| delete.call((scope, with_tasks)),
						"Delete"
					}
				}
			}
		} else {
			if save_menu() {
				Back { undo: move |()| save_menu.set(false) }
				div { class: "editor-scope-menu",
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: move |_| save.call(SaveScope::Current),
						"Save current event"
					}
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: move |_| save.call(SaveScope::CurrentAndFuture),
						"Save current and future events"
					}
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: move |_| save.call(SaveScope::All),
						"Save all events"
					}
				}
			}
			if delete_menu() {
				Back { undo: move |()| delete_menu.set(false) }
				div { class: "editor-scope-menu",
					if block_has_tasks {
						button {
							class: "btn editor-wide",
							disabled: is_busy,
							onclick: move |_| {
								delete_menu.set(false);
								pending_delete.set(Some((SaveScope::Current, false)));
							},
							"Delete current event"
						}
						button {
							class: "btn editor-wide",
							disabled: is_busy,
							onclick: move |_| {
								delete_menu.set(false);
								pending_delete.set(Some((SaveScope::Current, true)));
							},
							"Delete including planned tasks"
						}
					} else {
						for (label, scope, with_tasks) in [
							("Delete current event", SaveScope::Current, false),
							("Delete current and future events", SaveScope::CurrentAndFuture, false),
							("Delete current and future events including planned tasks", SaveScope::CurrentAndFuture, true),
							("Delete all events", SaveScope::All, false),
							("Delete all events including planned tasks", SaveScope::All, true),
						]
						.into_iter()
						.filter(|(_, _, with_tasks)| !with_tasks || block)
						{
							button {
								key: "{label}",
								class: "btn editor-wide",
								disabled: is_busy,
								onclick: move |_| {
									delete_menu.set(false);
									pending_delete.set(Some((scope, with_tasks)));
								},
								"{label}"
							}
						}
					}
				}
			}
			div { class: "editor-footer-row",
				if !new {
					div { class: "editor-trash-group",
						div { class: "editor-split",
							button {
								class: "editor-split-main",
								r#type: "button",
								title: "Delete",
								aria_label: "Delete",
								disabled: is_busy,
								onclick: move |_| {
									save_menu.set(false);
									delete_menu.set(false);
									pending_delete.set(Some((SaveScope::Current, false)));
								},
								{trash_icon()}
							}
							if series || block_has_tasks {
								button {
									class: "editor-split-arrow",
									r#type: "button",
									aria_label: "More ways to delete",
									aria_expanded: delete_menu().to_string(),
									disabled: is_busy,
									onclick: move |_| {
										delete_menu.toggle();
										save_menu.set(false);
									},
									{chevron_up_icon()}
								}
							}
						}
					}
				}
				button {
					class: "btn editor-close-btn",
					r#type: "button",
					onclick: move |_| close(()),
					"Close"
				}
				div { class: "editor-save-group",
					div { class: "editor-split primary editor-wide",
						button {
							class: "editor-split-main",
							r#type: "button",
							disabled: is_busy,
							onclick: move |_| {
								let current = draft();
								let source = original();
								if !new && source.is_recurring() && (current.start != source.start || current.end != source.end || current.all_day != source.all_day) {
									pending_time_scope.set(true);
								} else {
									save.call(SaveScope::Current);
								}
							},
							if busy() { "Saving…" } else if new { "Create" } else { "Save" }
						}
						if series {
							button {
								class: "editor-split-arrow",
								r#type: "button",
								aria_label: "More ways to save",
								aria_expanded: save_menu().to_string(),
								disabled: is_busy,
								onclick: move |_| {
									save_menu.toggle();
									delete_menu.set(false);
								},
								{chevron_up_icon()}
							}
						}
					}
				}
			}
		}
	};

	rsx! {
		Sheet {
			title: "{title}",
			source: source.clone(),
			on_close: close,
			title_control: rsx! {
				EditableTitle {
					value: values.title.clone(), busy: is_busy,
					readonly: event.linked_habit_id().is_some(),
					on_input: move |value| draft.write().title = value,
				}
			},
			unsaved: !busy() && !values.loading && draft() != opened(),
			external_link,
			color_chip: rsx! {
				ColorChip { source, value: values.color_input.clone(), busy: is_busy,
					conversion, on_convert: convert,
					on_input: move |v| draft.write().color_input = v,
					on_pick: move |v| draft.write().color_input = v,
				}
			},
			footer,
			if let Some(message) = error() {
				p { class: "editor-error", role: "alert", "{message}" }
				if values.loading {
					button {
						class: "btn editor-wide",
						onclick: move |_| attempt += 1,
						"Retry"
					}
				}
			} else if values.loading {
				p { class: "hint", role: "status", "Loading the repeat schedule…" }
			}
			FormSection { title: "Occurrence",
				if assigned {
					p { class: "hint", "Scheduled by its time block. Change it from the time block." }
				}
				TimeSpan {
					all_day: (!habit && (!block || values.combined)).then(|| rsx! {
						AllDay {
							mode: values.all_day_mode(),
							disabled: is_busy || assigned,
							on_select: move |mode| draft.write().set_all_day_mode(mode),
						}
					}),
					start_label: "Start",
					start: rsx! {
						DateChip {
							value: values.date_text.clone(),
							label: "Start date",
							disabled: is_busy || assigned,
							on_change: move |value| draft.write().set_date_text(value),
						}
						if !values.all_day {
							TimeChip {
								value: values.start_text.clone(),
								label: "Start time",
								format: context.time_format,
								disabled: is_busy || assigned,
								on_change: move |value| {
									let mut draft = draft.write();
									draft.set_start_text(value);
									draft.all_day = false;
								},
							}
						}
					},
					length: (!values.all_day).then(|| rsx! {
						DurationSlider {
							key: "{values.id}",
							minutes: (values.end - values.start).num_minutes(),
							occupied: calendar::span::occupied(values.start, Some(&event), &context.events, &context.calendars, &context.settings),
							disabled: is_busy || assigned,
							on_change: move |minutes| {
								if (draft.peek().end - draft.peek().start).num_minutes() != minutes {
									draft.write().set_duration(minutes);
								}
							},
						}
					}),
					// An all-day end date is the last day covered, not Google's
					// exclusive end.
					end_label: "End",
					end: rsx! {
						DateChip {
							value: values.end_date_text.clone(),
							label: "End date",
							disabled: is_busy || assigned,
							on_change: move |value| draft.write().set_end_date_text(value),
						}
						if !values.all_day {
							TimeChip {
								value: values.end_text.clone(),
								label: "End time",
								format: context.time_format,
								disabled: is_busy || assigned,
								on_change: move |value| {
									let mut draft = draft.write();
									draft.set_end_text(value);
									draft.all_day = false;
								},
							}
						}
					},
				}
				RepeatEditor {
					rule: values.rule.clone(),
					anchor,
					first_day: context.settings.first_day_of_week,
					busy: is_busy || assigned,
					locked: habit,
					on_action: move |action: recurrence::Action| {
						let mut draft = draft.write();
						draft.recurrence_changed = true;
						let anchor = draft.start.date_naive();
						draft.rule.apply_action(action, anchor);
					},
				}
			}
			FormSection { title: "Details",
				if !move_targets.is_empty() {
					CalendarField {
						calendars: move_targets,
						selected: values.calendar_id.clone(),
						busy: is_busy,
						on_pick: move |id| draft.write().calendar_id = id,
					}
				}
				DescriptionField {
					value: values.description.clone(),
					busy: is_busy,
					on_input: move |value: String| draft.write().description = value,
					on_commit: move |value: String| draft.write().description = value,
				}
				if !new {
					LocationField {
						current: place,
						text: location_text,
						places: context.places.clone(),
						busy: is_busy,
						on_error: move |message| error.set(Some(message)),
						on_pick: move |place| set_place.call(place),
					}
				}
				if (habit || source_event.is_task()) && !new {
					Field { label: "Completion",
						button {
							class: if completed { "btn editor-wide" } else { "btn primary editor-wide" },
							disabled: completing(),
							onclick: move |_| toggle_completed.call(()),
							if completing() {
								"Saving…"
							} else if completed {
								"Mark as not done"
							} else {
								"Mark as done"
							}
						}
					}
				}
			}
			FormSection { title: "Organization",
				ProjectsField {
					selected: values.projects.ids.clone(),
					projects: context.projects.clone(),
					busy: is_busy,
					on_add: move |id| draft.write().projects.update(calendar::projects::Action::Add(id)),
					on_remove: move |id| draft.write().projects.update(calendar::projects::Action::Remove(id)),
				}
				// A habit planned in a time block is a task, which keeps the
				// habit it was planned for.
				if habit && !source_event.is_task() {
					HabitField {
						current: if values.habit_changed {
							values.habit_id.clone()
						} else {
							source_event.linked_habit_id().map(str::to_owned)
						},
						// A new event is always added to a habit.
						none: (!new).then_some("None"),
						busy: is_busy,
						on_pick: move |habit: Option<Habit>| {
							let id = habit.map(|habit| habit.id);
							if new {
								original.write().details.habit_id = id;
							} else {
								let changed = original.peek().linked_habit_id() != id.as_deref();
								let mut draft = draft.write();
								draft.habit_changed = changed;
								draft.habit_id = id;
							}
						},
					}
				}
				if !habit {
					LabelsField {
						labels: values.labels.clone(),
						events: context.events.clone(),
						busy: is_busy,
						on_add: move |label: String| add_label(&mut draft.write().labels, &label),
						on_remove: move |label: String| draft.write().labels.retain(|existing| existing != &label),
					}
				}
				if let Some(target) = crate::notes::target_with(&source_event, &context.settings, habits) {
					crate::notes::LinkedNotes {
						target,
						former: crate::notes::former_target_of(&source_event, &context.settings),
						on_created: move |id: String| draft.write().stage_note(&id, true),
						staged_notes: values.notes.clone(),
						on_attach: move |id: String| draft.write().stage_note(&id, true),
					}
				}
			}
			if !habit && !source_event.is_task() {
				FormSection { title: "Meeting",
					MeetingEditor {
						form: values.meeting.clone(),
						event: (!new).then_some(source_event.clone()),
						block,
						context: context.clone(),
						busy: is_busy,
						on_saved,
						on_action: move |action: meeting::Action| {
							draft.write().meeting.update(action);
						},
					}
				}
			}
			FormSection { title: "Other",
				PresenceEditor {
					options: values.options.clone(),
					busy: is_busy,
					on_action: move |action| draft.write().options.update(action),
				}
				NotificationsEditor {
					options: values.options.clone(),
					busy: is_busy || assigned,
					on_action: move |action| draft.write().options.update(action),
				}
				if event.id != crate::habits::NEW_HABIT_ID {
					Field { label: "Hidden",
						ReminderDefault {
							label: "Hide from calendar",
							help: calendar::hidden::HELP,
							checked: values.hidden.unwrap_or(event.details.hidden),
							busy: is_busy,
							on_toggle: move |hidden| draft.write().hidden = Some(hidden),
						}
					}
				}
			}
		}
	}
}

/// Full Meeting section for the mobile editor: Organizer (with ownership transfer),
/// join/reply actions, Video call, and two-column Guests + Guest permissions.
#[component]
pub(crate) fn MeetingEditor(
	form: meeting::Form,
	event: Option<Event>,
	block: bool,
	context: EditContext,
	busy: bool,
	on_saved: EventHandler<()>,
	on_action: EventHandler<meeting::Action>,
) -> Element {
	let people_store = try_use_context::<Signal<crate::people::Store>>();
	let displayed = form.displayed_organizer();
	let organizer_name = if !displayed.is_empty() {
		displayed
	} else if let Some(primary) = context
		.calendars
		.iter()
		.find(|c| c.primary && !c.is_task_list())
		.filter(|_| {
			event.is_none()
				|| event
					.as_ref()
					.is_some_and(|e| e.details.attendance.organizer)
		}) {
		primary.id.clone()
	} else {
		"Unknown".to_owned()
	};

	let search_contacts = |query: &str, taken: &[String]| -> Vec<zenosyne_core::people::Invitee> {
		if let Some(store) = people_store {
			store.read().search_people(&context.events, query, taken)
		} else {
			zenosyne_core::people::search_invitees(
				&[],
				calendar::event_people(&context.events),
				query,
				taken,
			)
		}
	};

	// Organizer suggestions when changing organizer.
	let org_taken = if form.organizer_email.is_empty() {
		Vec::new()
	} else {
		vec![form.organizer_email.clone()]
	};
	let org_found = if !block && form.can_change_organizer && form.changing_organizer {
		search_contacts(&form.organizer_query, &org_taken)
	} else {
		Vec::new()
	};
	let org_typed = form.organizer_query.trim().to_owned();
	let org_custom_email = meeting::is_email(&org_typed)
		&& !org_found
			.iter()
			.any(|p| p.email.eq_ignore_ascii_case(&org_typed));

	// Guest suggestions when searching for guests.
	let guest_taken: Vec<String> = form.guests.iter().map(|g| g.email.clone()).collect();
	let guest_typed = form.query.trim().to_owned();
	let guest_found = if !block && form.can_invite && !guest_typed.is_empty() {
		search_contacts(&form.query, &guest_taken)
	} else {
		Vec::new()
	};
	let guest_custom_email = meeting::is_email(&guest_typed)
		&& !guest_found
			.iter()
			.any(|p| p.email.eq_ignore_ascii_case(&guest_typed))
		&& !guest_taken
			.iter()
			.any(|t| t.eq_ignore_ascii_case(&guest_typed));
	let own_email = event
		.as_ref()
		.and_then(|e| e.details.attendance.own_email.clone());
	let fallback_attendees = event
		.as_ref()
		.map(|e| e.details.attendees.clone())
		.unwrap_or_default();
	let org_submit = if meeting::is_email(&org_typed) {
		meeting::Action::OrganizerSubmitTyped
	} else if let Some(first) = org_found.first() {
		meeting::Action::OrganizerSelect {
			email: first.email.clone(),
			name: first.name.clone(),
		}
	} else {
		meeting::Action::OrganizerSubmitTyped
	};
	let guest_submit = if meeting::is_email(&guest_typed) {
		meeting::Action::AddTyped
	} else if let Some(first) = guest_found.first() {
		meeting::Action::Add {
			email: first.email.clone(),
			name: first.name.clone(),
		}
	} else {
		meeting::Action::AddTyped
	};
	let guest_query_val = form.query.clone();
	let org_query_val = form.organizer_query.clone();
	let settings_for_org = context.settings.clone();
	let settings_for_org_q = context.settings.clone();
	let settings_for_guest_q = context.settings.clone();

	let guests_view = rsx! {
		Field { label: "Guests",
			if form.guests.is_empty() {
				if !fallback_attendees.is_empty() {
					for guest in fallback_attendees {
						p { key: "{guest}", class: "editor-value", "{guest}" }
					}
				} else if !form.can_invite {
					p { class: "empty-note", "No guests" }
				}
			}
			for guest in form.guests.iter().cloned() {
				{
					let mine = own_email
						.as_deref()
						.is_some_and(|own| own.eq_ignore_ascii_case(&guest.email));
					let email_opt = guest.email.clone();
					let email_rm = guest.email.clone();
					let mut sub = Vec::new();
					if !guest.name.is_empty() {
						sub.push(guest.email.as_str());
					}
					if guest.optional {
						sub.push("optional");
					}
					sub.push(guest.response.label());
					let sub_text = sub.join(" · ");
					let label = guest.label().to_owned();
					rsx! {
						div { key: "{guest.email}", class: "editor-item",
							span { class: "editor-item-name",
								"{label}"
								span { class: "hint editor-item-sub", "{sub_text}" }
							}
							if form.can_manage && !mine {
								label { class: "editor-check",
									input {
										r#type: "checkbox",
										checked: guest.optional,
										disabled: busy,
										onchange: move |e: FormEvent| {
											on_action.call(meeting::Action::Optional(email_opt.clone(), e.checked()));
										},
									}
									span { "Optional" }
								}
								button {
									class: "modal-close",
									r#type: "button",
									aria_label: "Remove {label}",
									disabled: busy,
									onclick: move |_| on_action.call(meeting::Action::Remove(email_rm.clone())),
									"×"
								}
							}
						}
					}
				}
			}
			if !block && form.can_invite {
				form {
					onsubmit: move |e| {
						e.prevent_default();
						// It may sit inside another form, such as the add sheet's.
						e.stop_propagation();
						on_action.call(guest_submit.clone());
					},
					input {
						class: "client-input",
						r#type: "text",
						placeholder: "Add guests",
						disabled: busy,
						value: "{guest_query_val}",
						oninput: move |e| {
							let q = e.value();
							if let Some(store) = people_store {
								crate::people::search_guests(store, settings_for_guest_q.clone(), q.clone());
							}
							on_action.call(meeting::Action::Query(q));
						},
					}
				}
				if let Some(problem) = &form.problem {
					p { class: "editor-error", "{problem}" }
				}
				if guest_custom_email {
					button {
						class: "btn editor-wide editor-choice",
						r#type: "button",
						disabled: busy,
						onclick: move |_| on_action.call(meeting::Action::AddTyped),
						"Add {guest_typed}"
					}
				}
				if !guest_found.is_empty() {
					div { class: "editor-people-list",
						for person in guest_found {
							{
								let email = person.email.clone();
								let name = person.name.clone();
								let label = if name.is_empty() {
									email.clone()
								} else {
									format!("{name} · {email}")
								};
								rsx! {
									button {
										key: "{email}",
										class: "editor-item editor-pick",
										r#type: "button",
										disabled: busy,
										onclick: move |_| {
											on_action.call(meeting::Action::Add {
												email: email.clone(),
												name: name.clone(),
											});
										},
										span { class: "editor-item-name", "{label}" }
									}
								}
							}
						}
					}
				}
			}
		}
	};

	let locked = form.permissions.modify;
	let permissions_view = rsx! {
		Field { label: "Guest permissions",
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: form.permissions.modify.to_string(),
				disabled: busy,
				onclick: move |_| on_action.call(meeting::Action::Modify(!form.permissions.modify)),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "Modify event" }
			}
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: form.permissions.invite_others.to_string(),
				disabled: busy || locked,
				onclick: move |_| on_action.call(meeting::Action::InviteOthers(!form.permissions.invite_others)),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "Invite others" }
			}
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: form.permissions.see_guests.to_string(),
				disabled: busy || locked,
				onclick: move |_| on_action.call(meeting::Action::SeeGuests(!form.permissions.see_guests)),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "See guest-list" }
			}
		}
	};

	let mut video_choices = vec![
		meeting::Conference::None,
		meeting::Conference::Meet,
		meeting::Conference::Zoom,
	];
	if form.conference == meeting::Conference::Other {
		video_choices.push(meeting::Conference::Other);
	}
	let primary_email = context
		.calendars
		.iter()
		.find(|c| c.primary && !c.is_task_list())
		.map(|c| c.id.clone());
	let zoom_url = event
		.as_ref()
		.filter(|e| form.zoom_unfinished(&e.details))
		.and_then(|e| meeting::zoom_setup_url(&e.details.link, primary_email.as_deref()));

	rsx! {
		// 1. Organizer at top of Meeting section, regular label font size.
		Field { label: "Organizer",
			div { class: "editor-row",
				p { class: "editor-value editor-grow", "{organizer_name}" }
				if !block && form.can_change_organizer {
					if form.new_organizer.is_some() {
						button {
							class: "btn small",
							r#type: "button",
							disabled: busy,
							onclick: move |_| on_action.call(meeting::Action::OrganizerReset),
							"Reset"
						}
					}
					button {
						class: "btn small",
						r#type: "button",
						disabled: busy,
						onclick: move |_| {
							if !form.changing_organizer
								&& let Some(store) = people_store
							{
								crate::people::ensure_loaded(store, settings_for_org.clone());
							}
							on_action.call(meeting::Action::OrganizerToggle);
						},
						if form.changing_organizer { "Cancel" } else { "Change" }
					}
				}
			}
			if form.new_organizer.is_some() {
				p { class: "hint", "Ownership transfers when you save." }
			}
			if !block && form.can_change_organizer && form.changing_organizer {
				form {
					onsubmit: move |e| {
						e.prevent_default();
						e.stop_propagation();
						on_action.call(org_submit.clone());
					},
					input {
						class: "client-input",
						r#type: "text",
						placeholder: "Search contacts or enter email…",
						disabled: busy,
						value: "{org_query_val}",
						oninput: move |e| {
							let q = e.value();
							if let Some(store) = people_store {
								crate::people::search_guests(store, settings_for_org_q.clone(), q.clone());
							}
							on_action.call(meeting::Action::OrganizerQuery(q));
						},
					}
				}
				if let Some(problem) = &form.organizer_problem {
					p { class: "editor-error", "{problem}" }
				}
				if org_custom_email {
					button {
						class: "btn editor-wide editor-choice",
						r#type: "button",
						disabled: busy,
						onclick: move |_| on_action.call(meeting::Action::OrganizerSubmitTyped),
						"Set organizer: {org_typed}"
					}
				}
				if !org_found.is_empty() {
					div { class: "editor-people-list",
						for person in org_found {
							{
								let email = person.email.clone();
								let name = person.name.clone();
								let label = if name.is_empty() {
									email.clone()
								} else {
									format!("{name} · {email}")
								};
								rsx! {
									button {
										key: "{email}",
										class: "editor-item editor-pick",
										r#type: "button",
										disabled: busy,
										onclick: move |_| {
											on_action.call(meeting::Action::OrganizerSelect {
												email: email.clone(),
												name: name.clone(),
											});
										},
										span { class: "editor-item-name", "{label}" }
									}
								}
							}
						}
					}
				}
			}
		}
		if let Some(ev) = event {
			MeetingActions {
				event: ev,
				settings: context.settings.clone(),
				reply_to_series: form.reply_to_series,
				on_saved,
				on_action,
			}
		}
		// 2. Video call underneath Organizer.
		if !block && form.can_manage {
			Field { label: "Video call",
				select {
					class: "client-input",
					aria_label: "Video call",
					disabled: busy,
					onchange: move |e| {
						let choice = match e.value().as_str() {
							"Google Meet" => meeting::Conference::Meet,
							"Zoom" => meeting::Conference::Zoom,
							"Other video call" => meeting::Conference::Other,
							_ => meeting::Conference::None,
						};
						on_action.call(meeting::Action::Conference(choice));
					},
					for choice in video_choices {
						option {
							key: "{choice}",
							value: "{choice}",
							selected: form.conference == choice,
							"{choice}"
						}
					}
				}
				if form.zoom_wanted() {
					p { class: "hint",
						"Saving opens this event on Google Calendar, to choose Add Zoom Meeting. Guests are emailed when you save it there."
					}
				}
				if let Some(url) = zoom_url {
					button {
						class: "btn editor-wide",
						r#type: "button",
						onclick: move |_| {
							let url = url.clone();
							spawn(async move {
								let _ = worker(move || calendar::oauth::open_in_browser(&url)).await;
							});
						},
						"Add Zoom on Google Calendar"
					}
				}
			}
		}
		// 3. Guests (left half) and Guest permissions (right half).
		if !block && form.can_manage {
			div { class: "editor-meeting-guests",
				{guests_view}
				{permissions_view}
			}
			if !form.guests.is_empty() || form.new_organizer.is_some() {
				label { class: "editor-check",
					input {
						r#type: "checkbox",
						checked: form.notify,
						disabled: busy,
						onchange: move |e: FormEvent| on_action.call(meeting::Action::Notify(e.checked())),
					}
					span { "Email invitations and updates to guests" }
				}
			}
		} else {
			{guests_view}
		}
	}
}

/// Joining a call, and answering an invitation.
#[component]
pub(crate) fn MeetingActions(
	event: Event,
	settings: CalendarSettings,
	/// Whether an occurrence is answered for its whole series, as on the
	/// desktop.
	reply_to_series: bool,
	on_saved: EventHandler<()>,
	on_action: EventHandler<meeting::Action>,
) -> Element {
	let attendance = event.details.attendance.clone();
	let mut answer = use_signal(move || attendance.own_response());
	let mut busy = use_signal(|| false);
	// Answers on their way to Google, which the timeline draws locked too.
	let replies = try_use_context::<crate::calendar_data::Replies>();
	let sending = replies.and_then(|crate::calendar_data::Replies(replies)| {
		replies
			.read()
			.iter()
			.find(|reply| reply.covers(&event))
			.map(|reply| reply.response)
	});
	// The answer on its way is the one picked out; the event's own answer only
	// changes once Google takes it.
	let shown = sending.or(answer());
	let mut error = use_signal(|| None::<String>);
	let join = meeting::join_link(&event.details);
	let email = event
		.details
		.attendance
		.can_reply()
		.then(|| event.details.attendance.own_email.clone())
		.flatten();
	if join.is_none() && email.is_none() {
		return rsx! {};
	}
	// The answers Google takes, in the desktop's order.
	let choices = [
		(meeting::Response::Accepted, "Yes"),
		(meeting::Response::Declined, "No"),
		(meeting::Response::Tentative, "Maybe"),
	];
	let occurrence = event.details.recurring_event_id.is_some();
	// An occurrence answered for its series, and a repeating invitation from
	// the Inbox, which is its series, answer every occurrence.
	let to_series = occurrence && reply_to_series;
	let series = if to_series {
		event.details.recurring_event_id.clone()
	} else {
		(!event.details.recurrence.is_empty()).then(|| event.id.clone())
	};
	rsx! {
		if let Some(url) = join {
			button {
				class: "btn primary editor-wide",
				onclick: move |_| {
					let url = url.clone();
					spawn(async move {
						if let Err(message) = worker(move || calendar::oauth::open_in_browser(&url)).await {
							error.set(Some(message));
						}
					});
				},
				"Join meeting"
			}
		}
		if let Some(email) = email {
			Field { label: "Going?",
				div { class: "editor-row", "data-sending": sending.is_some(),
					for (response, label) in choices {
						{
							let email = email.clone();
							let event = event.clone();
							let series = series.clone();
							let chosen = shown == Some(response);
							rsx! {
								button {
									key: "{label}",
									class: if chosen { "btn primary editor-grow" } else { "btn editor-grow" },
									aria_pressed: chosen.to_string(),
									disabled: busy() || sending.is_some(),
									onclick: move |_| {
										if chosen || sending.is_some() {
											return;
										}
										// The event keeps its answer and look, locked, until
										// Google takes the new one. A repeating invitation from
										// the Inbox is its series, so it answers every
										// occurrence.
										let reply = calendar::meeting::PendingReply {
											id: event.id.clone(),
											series: series.clone(),
											response,
											was_waiting: event.details.attendance.awaits_reply(),
										};
										if let Some(crate::calendar_data::Replies(mut replies)) = replies {
											replies.write().push(reply);
										}
										busy.set(true);
										error.set(None);
										let email = email.clone();
										let event = event.clone();
										spawn(async move {
											let id = event.id.clone();
											let result = worker(move || {
												calendar::reply_to_event(
													&event.calendar_id,
													&event.id,
													to_series,
													&email,
													response,
												)
											})
											.await;
											busy.set(false);
											match result {
												Ok(()) => {
													answer.set(Some(response));
													// Google's copy, of the whole series when it was
													// answered, is stored by now: read it back.
													on_saved.call(());
													if let Some(crate::calendar_data::Changes(mut changes)) =
														try_consume_context::<crate::calendar_data::Changes>()
													{
														changes.set(changes() + 1);
													}
												}
												Err(message) => error.set(Some(message)),
											}
											if let Some(crate::calendar_data::Replies(mut replies)) = replies {
												replies.write().retain(|reply| reply.id != id);
											}
										});
									},
									"{label}"
								}
							}
						}
					}
				}
			}
		}
		if occurrence {
			label { class: "editor-check",
				input {
					r#type: "checkbox",
					checked: reply_to_series,
					disabled: busy() || sending.is_some(),
					onchange: move |e: FormEvent| on_action.call(meeting::Action::ReplyToSeries(e.checked())),
				}
				span { "Answer for all events in the series" }
			}
		}
		if sending.is_some() {
			p { class: "hint", style: "font-style: italic;", "Sending your answer to Google…" }
		}
		if let Some(message) = error() {
			p { class: "editor-error", role: "alert", "{message}" }
		}
	}
}

// ------------------------------------------------------------------- sleep

/// A night has its planned times with independent confidence flags, and the
/// sleep actually recorded, from the timer or typed in.
#[component]
fn SleepEditor(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	let seed = event.clone();
	let mut draft = use_signal(move || EditDraft::from_event(&seed));
	// The night as Google has it, which the timer works from.
	let seed = event.clone();
	let mut saved_night = use_signal(move || seed);
	let mut opened = use_signal(|| draft.peek().clone());
	let mut busy = use_signal(|| false);
	let mut closing = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	// Moving a night's times asks how much of the weekly schedule changes too.
	let mut pending_scope = use_signal(|| false);

	let close = move |_: ()| {
		if busy() {
			closing.set(true);
		} else {
			on_close.call(());
		}
	};

	let time_format = context.time_format;
	let settings = context.settings.clone();
	let write = use_callback(move |scope: Option<SaveScope>| {
		if busy() {
			return;
		}
		pending_scope.set(false);
		let values = draft();
		let Some(mut record) = values.sleep.clone() else {
			return;
		};
		let mut night = saved_night();
		let new = night.id == calendar::sleep::NEW_ID;
		// A single night becomes an exception to the schedule; following the
		// schedule keeps it planned from it.
		record.automatic = matches!(scope, Some(SaveScope::CurrentAndFuture | SaveScope::All));
		if new {
			record.wake_date = values.end.date_naive();
		}
		night.start = values.start;
		night.end = values.end;
		night.details.sleep = Some(record);
		let settings = settings.clone();
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || {
				let saved = calendar::sleep::save(&settings, night, new)?;
				let config = match scope {
					Some(scope @ (SaveScope::CurrentAndFuture | SaveScope::All)) => {
						Some(crate::sleep::save_from_night(&saved, scope)?)
					}
					_ => None,
				};
				Ok((saved, config))
			})
			.await;
			busy.set(false);
			match result {
				Ok((_, config)) => {
					if let Some(config) = config {
						on_config.call(config);
					}
					on_saved.call(());
					on_close.call(());
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});

	let original = event.clone();
	let save = use_callback(move |()| {
		if busy() {
			return;
		}
		let values = draft();
		if calendar::parse_clock(&values.start_text).is_none()
			|| calendar::parse_clock(&values.end_text).is_none()
			|| calendar::deadline::parse_date(&values.date_text).is_err()
			|| calendar::deadline::parse_date(&values.end_date_text).is_err()
			|| values.end <= values.start
		{
			error.set(Some("Enter bedtime and wake-up time as HH:MM".to_owned()));
			return;
		}
		if original.id != calendar::sleep::NEW_ID
			&& (original.start != values.start || original.end != values.end)
		{
			pending_scope.set(true);
			return;
		}
		write.call(None);
	});

	let timer_settings = context.settings.clone();
	let press = use_callback(move |()| {
		if busy() {
			return;
		}
		let night = saved_night();
		if crate::reminders::notifications_blocked() {
			crate::reminders::request_permission();
		}
		let settings = timer_settings.clone();
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || crate::sleep::press(&settings, night, time_format)).await;
			busy.set(false);
			match result {
				Ok(saved) => {
					// Go to bed moved the bedtime: show the night as saved.
					draft.set(calendar::EditDraft::from_event(&saved));
					opened.set(draft.peek().clone());
					saved_night.set(saved);
					on_saved.call(());
					if closing() {
						on_close.call(());
					}
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
				}
			}
		});
	});

	let values = draft();
	let is_busy = busy();
	let Some(record) = values.sleep.clone() else {
		return rsx! {};
	};
	let mut preview = event.clone();
	preview.start = values.start;
	preview.end = values.end;
	let now = zenosyne_core::clock::now();
	preview.details.sleep = Some(record.clone());
	let predictions: Vec<(String, String)> = calendar::sleep::wake_predictions(&preview)
		.into_iter()
		.map(|(label, at)| (label, calendar::time_format::clock(at, time_format)))
		.collect();
	// Go to bed works from the saved night, not from unsaved edits.
	let night = saved_night();
	let go_to_bed =
		night.id != calendar::sleep::NEW_ID && calendar::sleep::can_go_to_bed(&night, now);
	let timer_disabled = is_busy || !crate::sleep::can_press(&night);
	let source = day::source_label(&event, &context);
	let weekday = calendar::sleep::weekday_label(record.wake_date);
	let footer = if pending_scope() {
		rsx! {
			Back { undo: move |()| pending_scope.set(false) }
			p { class: "editor-status", "Change this night, future {weekday}s, or all days of the week from this night onward?" }
			button {
				class: "btn editor-wide",
				onclick: move |_| write.call(Some(SaveScope::Current)),
				"This {weekday}"
			}
			button {
				class: "btn editor-wide",
				onclick: move |_| write.call(Some(SaveScope::CurrentAndFuture)),
				"This and future {weekday}s"
			}
			button {
				class: "btn editor-wide",
				onclick: move |_| write.call(Some(SaveScope::All)),
				"All days of the week"
			}
			button { class: "btn editor-wide", onclick: move |_| pending_scope.set(false), "Cancel" }
		}
	} else {
		rsx! {
			if go_to_bed {
				button {
					class: "btn editor-wide",
					disabled: timer_disabled,
					onclick: move |_| press.call(()),
					"{calendar::sleep::GO_TO_BED}"
				}
			}
			button {
				class: "btn primary editor-wide",
				disabled: is_busy,
				onclick: move |_| save.call(()),
				if is_busy { "Saving…" } else { "Save sleep" }
			}
		}
	};

	rsx! {
		Sheet {
			title: "Sleep",
			source,
			on_close: close,
			unsaved: !busy() && values != opened(),
			footer,
			if let Some(message) = error() {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			// The days follow from the times, so they are shown rather than
			// chosen.
			FormSection { title: "Occurrence",
				TimeSpan {
					start_label: "Bedtime",
					start: rsx! {
						span { class: "span-day", "{time_span::day_caption(values.start.date_naive())}" }
						TimeChip {
							value: values.start_text.clone(),
							label: "Bedtime",
							format: time_format,
							disabled: is_busy,
							on_change: move |value| draft.write().set_start_text(value),
						}
					},
					length: rsx! {
						DurationSlider {
							key: "{values.id}",
							minutes: (values.end - values.start).num_minutes(),
							// The clocks alone have to place the night within a day.
							longest: 24 * 60 - 1,
							occupied: calendar::span::occupied(values.start, Some(&event), &context.events, &context.calendars, &context.settings),
							disabled: is_busy,
							on_change: move |minutes| {
								if (draft.peek().end - draft.peek().start).num_minutes() != minutes {
									draft.write().set_duration(minutes);
								}
							},
						}
					},
					end_label: "Wake-up",
					end: rsx! {
						span { class: "span-day", "{time_span::day_caption(values.end.date_naive())}" }
						TimeChip {
							value: values.end_text.clone(),
							label: "Wake-up time",
							format: time_format,
							disabled: is_busy,
							on_change: move |value| draft.write().set_end_text(value),
						}
					},
				}
			}
			FormSection { title: "Sleep matrix",
				div { class: "sleep-predictions",
					for (label, at) in predictions {
						div { key: "{label}", class: "sleep-prediction",
							span { "{label}" }
							span { "{at}" }
						}
					}
				}
			}
		}
	}
}

// ------------------------------------------------------------- time blocks

/// A block's assigned tasks, with ways to open, remove and add them.
#[component]
pub fn BlockTasks(
	block: TimeBlock,
	context: EditContext,
	/// Owned by the app, which keeps the popup open while a write is running.
	busy: Signal<bool>,
	on_open: EventHandler<Event>,
	on_saved: EventHandler<()>,
) -> Element {
	let mut busy = busy;
	let mut error = use_signal(|| None::<String>);
	let mut gap = use_signal(|| None::<crate::block_planner::Gap>);
	let mut selected = use_signal(|| None::<String>);
	let mut query = use_signal(String::new);
	let mut browse_habits = use_signal(|| false);
	let mut new_title = use_signal(String::new);
	let habits = use_resource(move || {
		let browse = gap().is_some() && browse_habits();
		async move {
			if browse {
				worker(|| {
					Ok(Some(
						crate::habits::read(zenosyne_core::task_db::path()).library,
					))
				})
				.await
			} else {
				Ok(None)
			}
		}
	});
	// An item in a repeating block either repeats with it or is a one-off.
	let mut repeat = use_signal(|| true);
	let block_repeats = block.event.details.recurring_event_id.is_some();
	let join = Change::join_block_series(&block.event);

	let write_context = context.clone();
	let write_block = block.event.clone();
	let apply = use_callback(move |(task, change): (Event, Change)| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		let context = write_context.clone();
		let block = write_block.clone();
		let slot = gap().filter(|_| matches!(change, Change::Block(..)));
		// A task that does not repeat yet repeats with a repeating block
		// when asked to; one that repeats already only goes in this day.
		let join = join
			.clone()
			.filter(|_| matches!(change, Change::Block(..)) && repeat() && !task.is_recurring());
		spawn(async move {
			let result = worker(move || {
				let saved = if let Some(slot) = slot {
					put_in_gap(task, &block, &context, slot)?
				} else {
					day::save_task(task, change, &context)?
				};
				match join {
					Some(join) => day::save_task(saved, join, &context),
					None => Ok(saved),
				}
			})
			.await;
			busy.set(false);
			match result {
				Ok(_) => {
					gap.set(None);
					selected.set(None);
					on_saved.call(());
				}
				Err(message) => error.set(Some(message)),
			}
		});
	});
	let plan_context = context.clone();
	let plan_block = block.event.clone();
	let save_plan = use_callback(move |edit: tb::planner::Edit| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		let block = plan_block.clone();
		let context = plan_context.clone();
		spawn(async move {
			let result =
				worker(move || tb::planner::save(&block, &context.events, &context.settings, edit))
					.await;
			busy.set(false);
			match result {
				Ok(_) => {
					gap.set(None);
					selected.set(None);
					on_saved.call(());
				}
				Err(message) => {
					error.set(Some(message));
					on_saved.call(());
				}
			}
		});
	});
	let mut confirming = use_signal(|| None::<(Event, Vec<(String, String)>)>);
	let hour = context.settings.day_start_hour();
	let from = calendar::at_clock(
		tb::membership::planning_day(block.event.start, hour),
		hour.min(23),
		0,
	);
	let create_context = context.clone();
	let create_block = block.event.clone();
	let create = use_callback(
		move |(title, habit): (String, Option<zenosyne_core::habits::Habit>)| {
			let Some(slot) = gap() else {
				return;
			};
			if busy() || title.trim().is_empty() {
				return;
			}
			busy.set(true);
			error.set(None);
			let block = create_block.clone();
			let context = create_context.clone();
			let repeat = repeat();
			spawn(async move {
				let result = worker(move || {
					let (description, meta) = habit.map_or_else(
						|| (String::new(), None),
						|habit| {
							(
								habit.notes,
								Some(tb::Metadata {
									habit_id: Some(habit.id),
									minutes: 30,
									..Default::default()
								}),
							)
						},
					);
					let task = task_edit::create_inbox_task(
						&context.settings,
						title.trim(),
						&description,
						Some(block.start.date_naive()),
						meta,
					)?;
					let saved = put_in_gap(task, &block, &context, slot)?;
					if repeat && let Some(join) = Change::join_block_series(&block) {
						if let Some(habit) = tb::metadata(&saved).habit_id {
							let ended =
								calendar::habit_repeats_from(&context.settings, &habit, from)?;
							if !ended.is_empty() {
								return Ok(Some((saved, ended)));
							}
						}
						day::save_task(saved, join, &context)?;
					}
					Ok(None)
				})
				.await;
				busy.set(false);
				match result {
					Ok(question) => {
						confirming.set(question);
						gap.set(None);
						new_title.set(String::new());
						on_saved.call(());
					}
					Err(message) => {
						error.set(Some(message));
						on_saved.call(());
					}
				}
			});
		},
	);
	let stop = use_callback(move |task: Event| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || {
				calendar::delete_event_scope(
					&task.calendar_id,
					&task.id,
					calendar::SaveScope::CurrentAndFuture,
					false,
				)
			})
			.await;
			busy.set(false);
			match result {
				Ok(()) => on_saved.call(()),
				Err(message) => error.set(Some(message)),
			}
		});
	});
	// A one-off starts repeating with the block from this occurrence on. A
	// habit with a repeating event of its own is asked about first, since
	// that event then ends from this day: these are its next occurrences.
	let repeat_context = context.clone();
	let repeat_join = Change::join_block_series(&block.event);
	let repeat_with_block = use_callback(
		move |(task, ended): (Event, Option<Vec<(String, String)>>)| {
			let Some(join) = repeat_join.clone() else {
				return;
			};
			if busy() {
				return;
			}
			busy.set(true);
			error.set(None);
			confirming.set(None);
			let context = repeat_context.clone();
			spawn(async move {
				let result = worker(move || {
					let habit = tb::metadata(&task).habit_id;
					if ended.is_none()
						&& let Some(habit) = habit
					{
						let found = calendar::habit_repeats_from(&context.settings, &habit, from)?;
						if !found.is_empty() {
							return Ok(Some((task, found)));
						}
					}
					day::save_task(task, join, &context)?;
					for (calendar_id, occurrence) in ended.unwrap_or_default() {
						calendar::delete_event_scope(
							&calendar_id,
							&occurrence,
							SaveScope::CurrentAndFuture,
							false,
						)?;
					}
					Ok(None)
				})
				.await;
				busy.set(false);
				match result {
					Ok(Some(ask)) => confirming.set(Some(ask)),
					Ok(None) => on_saved.call(()),
					Err(message) => error.set(Some(message)),
				}
			});
		},
	);

	// A task that repeats on its own is asked about before it goes in: just
	// this occurrence, or this one and the later ones.
	let mut series_choice = use_signal(|| None::<Event>);
	let series_context = context.clone();
	let series_block = block.event.clone();
	let move_series = use_callback(move |task: Event| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		series_choice.set(None);
		let context = series_context.clone();
		let block = series_block.clone();
		let slot = gap();
		spawn(async move {
			let result = worker(move || move_series_into_block(task, &block, &context, slot)).await;
			busy.set(false);
			match result {
				Ok(()) => {
					gap.set(None);
					on_saved.call(());
				}
				Err(message) => error.set(Some(message)),
			}
		});
	});

	let is_busy = busy();
	let key = tb::block_key(&block.event);
	let (start, end) = (block.event.start, block.event.end);
	let assignable = day::assignable_tasks(&context.events);
	let one_day_key = key.clone();
	let selected_id = selected();
	let item_actions = block
		.tasks
		.iter()
		.find(|task| selected_id.as_deref() == Some(task.event.id.as_str()))
		.map(|task| {
			let task = task.clone();
			rsx! {
				AssignedRow {
					can_repeat: tb::can_repeat_with(&task.event, &block.event, hour),
					task, busy: is_busy, on_open,
					on_remove: move |event: Event| apply.call((event, Change::Unassign)),
					on_stop: move |event: Event| stop.call(event),
					on_repeat: move |event: Event| repeat_with_block.call((event, None)),
				}
			}
		})
		.unwrap_or_else(|| rsx! {});
	let search_text = query().trim().to_lowercase();
	let browsing_habits = browse_habits();
	let picker = rsx! {
		Back { undo: move |()| gap.set(None) }
		div { class: "editor-row",
			strong { class: "editor-grow", "Add to block" }
			button { class: "btn small", aria_label: "Close picker", onclick: move |_| gap.set(None), "×" }
		}
		input { class: "client-input", r#type: "search", aria_label: "Search tasks and habits", placeholder: "Search tasks or habits…",
			value: "{query}", oninput: move |event| query.set(event.value()) }
		div { class: "editor-row",
			button { class: "btn small", aria_pressed: (!browsing_habits).to_string(), onclick: move |_| browse_habits.set(false), "Tasks" }
			button { class: "btn small", aria_pressed: browsing_habits.to_string(), onclick: move |_| browse_habits.set(true), "Habits" }
		}
		if block_repeats {
			label { class: "editor-check",
				input { r#type: "checkbox", checked: repeat(), disabled: is_busy,
					onchange: move |event: FormEvent| repeat.set(event.checked()) }
				span { "Repeat new items with this block" }
			}
		}
		if browsing_habits {
			if let Some(Ok(Some(library))) = habits.read().as_ref() {
				for habit in library.habits.iter().filter(|habit| {
					habit.name.to_lowercase().contains(&search_text)
					&& !block.tasks.iter().any(|task| tb::metadata(&task.event).habit_id.as_deref() == Some(habit.id.as_str()))
				}) {
					button { key: "{habit.id}", class: "btn editor-wide editor-choice", disabled: is_busy,
						onclick: {
							let habit = habit.clone();
							move |_| create.call((habit.name.clone(), Some(habit.clone())))
						},
						"{habit.name}"
					}
				}
			}
		} else {
			for task in assignable.into_iter().filter(|task| task.title.to_lowercase().contains(&search_text)) {
				button { key: "{task.id}", class: "btn editor-wide editor-choice", disabled: is_busy,
					onclick: {
						let key = key.clone();
						move |_| {
							if task.is_recurring() {
								series_choice.set(Some(task.clone()));
							} else {
								apply.call((task.clone(), Change::Block(key.clone(), start, end)));
							}
						}
					},
					"{task.title}"
				}
			}
			form { class: "editor-row", onsubmit: move |event| {
				event.prevent_default();
				create.call((new_title(), None));
			},
				input { class: "client-input editor-grow", aria_label: "New task", placeholder: "New task", maxlength: task_edit::MAX_TITLE_CHARS as i64,
					value: "{new_title}", oninput: move |event| new_title.set(event.value()) }
				button { class: "btn small", r#type: "submit", disabled: is_busy || new_title().trim().is_empty(), "Add task" }
			}
		}
	};

	rsx! {
		if let Some(message) = error() {
			p { class: "editor-error", role: "alert", "{message}" }
		}
		if let Some((task, ended)) = confirming() {
			Back { undo: move |()| confirming.set(None) }
			div { class: "editor-confirm", role: "alert",
				p { "Repeat “{task.title}” with this block?" }
				p { class: "hint",
					"It also has a repeating event of its own. Repeating with the time block ends that one from this day on, so the habit is not on the calendar twice."
				}
				div { class: "editor-row",
					button {
						class: "btn editor-grow",
						disabled: is_busy,
						onclick: move |_| confirming.set(None),
						"Cancel"
					}
					button {
						class: "btn primary editor-grow",
						disabled: is_busy,
						onclick: move |_| repeat_with_block.call((task.clone(), Some(ended.clone()))),
						"Repeat with this block"
					}
				}
			}
		}
		if let Some(task) = series_choice() {
			Back { undo: move |()| series_choice.set(None) }
			div { class: "editor-confirm", role: "alert",
				p { "Move repeating task “{task.title}”?" }
				p { class: "hint",
					if block_repeats {
						"It repeats. Put just this day's task in the time block, or have it repeat with the time block from now on. Repeating with the block replaces this occurrence and the later ones."
					} else {
						"It repeats. Move just this occurrence into the time block and keep the rest, or move it and delete the later occurrences."
					}
				}
				div { class: "editor-choices",
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: {
							let task = task.clone();
							let key = one_day_key.clone();
							move |_| {
								series_choice.set(None);
								apply.call((task.clone(), Change::Block(key.clone(), start, end)));
							}
						},
						"Just this day"
					}
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: {
							let task = task.clone();
							move |_| move_series.call(task.clone())
						},
						if block_repeats { "Repeat with this block from now" } else { "Move this task and delete later occurrences" }
					}
					button {
						class: "btn editor-wide",
						disabled: is_busy,
						onclick: move |_| series_choice.set(None),
						"Cancel"
					}
				}
			}
		}
		crate::block_planner::ClockRail {
			block: block.event.clone(),
			tasks: block.tasks.iter().map(|task| task.event.clone()).collect::<Vec<_>>(),
			format: context.time_format,
			busy: is_busy,
			selected: selected_id,
			gap: gap(),
			picker,
			item_actions,
			on_edit: move |edit| save_plan.call(edit),
			on_close: move |_| { gap.set(None); selected.set(None); },
			on_gap: move |slot| {
				selected.set(None);
				gap.set((gap() != Some(slot)).then_some(slot));
				query.set(String::new());
				browse_habits.set(false);
			},
			on_item: move |id: String| {
				gap.set(None);
				selected.set((selected().as_deref() != Some(id.as_str())).then_some(id));
			},
		}
	}
}

/// Puts a repeating task into `block` in place of this occurrence and the
/// later ones, which are deleted. It repeats with the block from here on when
/// the block repeats, and is this day's one-off otherwise.
///
/// Blocking: callers run this on a worker thread.
fn move_series_into_block(
	task: Event,
	block: &Event,
	context: &EditContext,
	slot: Option<crate::block_planner::Gap>,
) -> Result<(), String> {
	let mut metadata = tb::metadata(&task);
	metadata.block = None;
	metadata.block_series = None;
	metadata.repeat_source = None;
	metadata.created_at = None;
	let created = task_edit::create_inbox_task(
		&context.settings,
		&task.title,
		calendar::task_metadata::prose(&task.details.description),
		Some(block.start.date_naive()),
		Some(metadata),
	)?;
	let planned = if let Some(slot) = slot {
		put_in_gap(created, block, context, slot)?
	} else {
		day::save_task(
			created,
			Change::Block(tb::block_key(block), block.start, block.end),
			context,
		)?
	};
	if let Some(join) = Change::join_block_series(block) {
		day::save_task(planned, join, context)?;
	}
	calendar::delete_event_scope(
		&task.calendar_id,
		&task.id,
		SaveScope::CurrentAndFuture,
		false,
	)
}

/// Uses the ordinary recurrence-aware assignment before moving a detached occurrence.
fn put_in_gap(
	task: Event,
	block: &Event,
	context: &EditContext,
	(stream, start, end): crate::block_planner::Gap,
) -> Result<Event, String> {
	let offset = tb::planner::slot_start(block, (start, end), zenosyne_core::clock::now());
	if task.is_recurring() {
		let old = task.id.clone();
		let mut saved = day::save_task(
			task,
			Change::Block(tb::block_key(block), block.start, block.end),
			context,
		)?;
		saved.details.sending = false;
		let mut events: Vec<_> = context
			.events
			.iter()
			.filter(|task| task.id != old)
			.cloned()
			.collect();
		events.push(saved.clone());
		return Ok(tb::planner::save(
			block,
			&events,
			&context.settings,
			tb::planner::Edit::Move {
				id: saved.id.clone(),
				stream,
				offset,
			},
		)?
		.into_iter()
		.find(|task| task.id == saved.id)
		.unwrap_or(saved));
	}
	tb::planner::save(
		block,
		&context.events,
		&context.settings,
		tb::planner::Edit::Insert {
			minutes: context.settings.task_minutes(tb::metadata(&task).minutes),
			task: Box::new(task),
			stream,
			offset,
		},
	)?
	.into_iter()
	.next()
	.ok_or_else(|| "Task could not be added".into())
}

#[component]
fn AssignedRow(
	task: AssignedTask,
	busy: bool,
	on_open: EventHandler<Event>,
	on_remove: EventHandler<Event>,
	/// Stop a task repeating with its block from this occurrence on.
	on_stop: EventHandler<Event>,
	/// A one-off in a repeating block, which can start repeating with it.
	can_repeat: bool,
	on_repeat: EventHandler<Event>,
) -> Element {
	let status_class = match task.status {
		tb::TaskStatus::Active => "active",
		tb::TaskStatus::Completed => "done",
		tb::TaskStatus::Ignored => "ignored",
	};
	let title_class = match task.status {
		tb::TaskStatus::Active => "task-title",
		tb::TaskStatus::Completed => "task-title done",
		tb::TaskStatus::Ignored => "task-title ignored",
	};
	let status_note = match task.status {
		tb::TaskStatus::Active => "Open",
		tb::TaskStatus::Completed => "Completed",
		tb::TaskStatus::Ignored => "Ignored",
	};
	let opened = task.event.clone();
	let removed = task.event.clone();
	let stopped = task.event.clone();
	let joined = task.event.clone();
	let repeating = tb::is_follower(&task.event);
	let title = task.event.title.clone();
	let minutes = day::duration_label(task.minutes);

	rsx! {
		div { class: "assigned-task", "data-sending": task.event.details.sending, "data-unsynced": task.event.details.unsynced,
			button {
				class: "assigned-open",
				title: "Edit this task",
				onclick: move |_| on_open.call(opened.clone()),
				span { class: "task-status {status_class}", "{crate::status_icon(task.status)}" }
				div { class: "task-main",
					div { class: "{title_class}", "{title}" }
					div { class: "task-meta",
						span { class: "meta-pill", "{task.list_name}" }
						span { class: "meta-pill", "{status_note}" }
						if repeating {
							span { class: "meta-pill", "↻ Repeats with this block" }
						}
						if can_repeat {
							span { class: "meta-pill", "This day only" }
						}
					}
				}
				span { class: "assigned-minutes", "{minutes}" }
			}
			if repeating {
				button {
					class: "btn small",
					title: "Stop repeating from this day",
					aria_label: "Stop {title} repeating from this day",
					disabled: busy,
					onclick: move |_| on_stop.call(stopped.clone()),
					"Stop"
				}
			}
			if can_repeat {
				button {
					class: "btn small",
					title: "Repeat with this block from this day",
					aria_label: "Repeat {title} with this block from this day",
					disabled: busy,
					onclick: move |_| on_repeat.call(joined.clone()),
					"Repeat"
				}
			}
			button {
				class: "modal-close",
				title: "Remove from this block",
				aria_label: "Remove {title} from this block",
				disabled: busy,
				onclick: move |_| on_remove.call(removed.clone()),
				"−"
			}
		}
	}
}

// ---------------------------------------------------------- shared controls

#[component]
pub(crate) fn Field(
	label: String,
	#[props(default)] help: Option<&'static str>,
	children: Element,
) -> Element {
	rsx! {
		div { class: "editor-field",
			div { class: "editor-label",
				"{label}"
				if let Some(help) = help {
					details { class: "editor-reminder-info",
						summary { aria_label: "About {label}", title: help, "ⓘ" }
						p { "{help}" }
					}
				}
			}
			{children}
		}
	}
}

/// The calendar an event goes on, with each one's color beside its name.
/// Android draws a `select`'s list itself, without the colors, so this opens
/// a list of its own.
#[component]
pub(crate) fn CalendarField(
	calendars: Vec<calendar::Calendar>,
	selected: String,
	busy: bool,
	on_pick: EventHandler<String>,
) -> Element {
	let mut open = use_signal(|| false);
	let current = calendars.iter().find(|calendar| calendar.id == selected);
	let name = current.map_or("Choose a calendar", |calendar| &calendar.name);
	let shown = open() && !busy;
	rsx! {
		Field { label: "Calendar",
			div { class: "calendar-choice",
				button {
					class: "client-input calendar-choice-button",
					r#type: "button",
					aria_label: "Calendar: {name}",
					aria_haspopup: "menu",
					aria_expanded: shown.to_string(),
					disabled: busy || calendars.is_empty(),
					onclick: move |_| open.toggle(),
					if let Some(calendar) = current {
						span { class: "day-dot", style: "background: {css_color(calendar.color)};" }
					}
					span { class: "editor-item-name", "{name}" }
					span { class: "calendar-choice-arrow", aria_hidden: "true", {chevron_down_icon()} }
				}
				if shown {
					Back { undo: move |()| open.set(false) }
					div { class: "menu-dismiss", onclick: move |_| open.set(false) }
					div { class: "calendar-choice-menu", role: "menu", aria_label: "Calendars",
						for calendar in calendars.iter().cloned() {
							button {
								key: "{calendar.id}",
								class: "calendar-choice-option",
								r#type: "button",
								role: "menuitemradio",
								aria_checked: (calendar.id == selected).to_string(),
								onclick: move |_| {
									open.set(false);
									on_pick.call(calendar.id.clone());
								},
								span { class: "day-dot", style: "background: {css_color(calendar.color)};" }
								span { class: "editor-item-name", "{calendar.name}" }
							}
						}
					}
				}
			}
		}
	}
}

/// The add/search/remove flow for an item's projects.
#[component]
pub(crate) fn ProjectsField(
	selected: Vec<u64>,
	projects: ProjectsSettings,
	busy: bool,
	on_add: EventHandler<u64>,
	on_remove: EventHandler<u64>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);

	let color = |project: Option<&zenosyne_core::config::Project>| {
		project
			.and_then(|project| project.color())
			.map_or_else(|| NO_PROJECT_COLOR.to_owned(), css_color)
	};
	let needle = query().trim().to_lowercase();
	let available: Vec<_> = projects
		.sorted_paths()
		.into_iter()
		.filter(|(project, _)| !selected.contains(&project.id))
		.map(|(project, path)| (project.id, path, color(Some(project))))
		.filter(|(_, name, _)| name.to_lowercase().contains(&needle))
		.collect();
	let none_message = if projects.items.is_empty() {
		"Create a project in the desktop app first"
	} else if needle.is_empty() {
		"Every project is already added"
	} else {
		"No matching projects"
	};

	rsx! {
		Field { label: "Projects",
			if selected.is_empty() {
				p { class: "empty-note", "No projects" }
			}
			for id in selected.iter().copied() {
				{
					let project = projects.get(id);
					let name = project.map_or_else(|| format!("Removed project ({id})"), |project| projects.project_path(project));
					let dot = color(project);
					rsx! {
						div { key: "{id}", class: "editor-item",
							span { class: "day-dot", style: "background: {dot};" }
							span { class: "editor-item-name", "{name}" }
							button {
								class: "modal-close",
								r#type: "button",
								aria_label: "Remove {name}",
								disabled: busy,
								onclick: move |_| on_remove.call(id),
								"×"
							}
						}
					}
				}
			}
			button {
				class: "btn editor-wide",
				r#type: "button",
				aria_expanded: open().to_string(),
				disabled: busy,
				onclick: move |_| {
					open.toggle();
					query.set(String::new());
				},
				if open() { "Done" } else { "Add project" }
			}
			if open() {
				Back { undo: move |()| open.set(false) }
				input {
					class: "client-input",
					r#type: "search",
					placeholder: "Search projects…",
					value: "{query}",
					oninput: move |event| query.set(event.value()),
					onkeydown: move |event| {
						// It may sit inside a form, such as the add sheet's.
						if event.key() == Key::Enter {
							event.prevent_default();
						}
					},
				}
				if available.is_empty() {
					p { class: "empty-note", "{none_message}" }
				}
				for (id, name, dot) in available {
					button {
						key: "{id}",
						class: "editor-item editor-pick",
						r#type: "button",
						disabled: busy,
						onclick: move |_| {
							query.set(String::new());
							on_add.call(id);
						},
						span { class: "day-dot", style: "background: {dot};" }
						span { class: "editor-item-name", "{name}" }
					}
				}
			}
		}
	}
}

#[component]
pub(crate) fn MultilineInput(
	class: &'static str,
	label: &'static str,
	placeholder: &'static str,
	value: String,
	#[props(default)] disabled: bool,
	#[props(default)] rows: Option<usize>,
	on_input: EventHandler<String>,
	#[props(default)] on_commit: Option<EventHandler<String>>,
) -> Element {
	rsx! {
		textarea {
			class: "client-input {class}",
			aria_label: label,
			placeholder,
			rows: rows.map(|rows| rows.to_string()),
			disabled,
			value,
			oninput: move |event| on_input.call(event.value()),
			onchange: move |event| {
				if let Some(on_commit) = on_commit {
					on_commit.call(event.value());
				}
			},
		}
	}
}

/// Estimates how many visual lines `value` occupies in the compact mobile textarea.
fn description_visual_lines(value: &str) -> usize {
	let mut total = 0usize;
	for line in value.split('\n') {
		let chars = line.chars().count();
		if chars == 0 {
			total += 1;
		} else {
			total += chars.div_ceil(36).max(1);
		}
	}
	total.max(1)
}

/// Auto-expanding description field: 2 to 6 lines high, with an attached
/// "See more" button directly below the textarea when text exceeds 6 lines.
#[component]
pub(crate) fn DescriptionField(
	value: String,
	busy: bool,
	on_input: EventHandler<String>,
	on_commit: EventHandler<String>,
) -> Element {
	let mut popup_open = use_signal(|| false);
	let mut popup_draft = use_signal(String::new);
	let mut popup_opened = use_signal(String::new);
	let lines = description_visual_lines(&value);
	let rows = lines.clamp(2, 6);
	let overflows = lines > 6;
	let value_for_open = value.clone();

	rsx! {
		Field { label: "Description",
			div { class: "editor-description-box", "data-overflows": overflows.to_string(),
				MultilineInput {
					class: "editor-notes",
					label: "Description",
					placeholder: "Add description",
					rows,
					disabled: busy,
					value,
					on_input,
					on_commit,
				}
				if overflows {
					button {
						class: "editor-see-more",
						r#type: "button",
						onclick: move |_| {
							popup_draft.set(value_for_open.clone());
							popup_opened.set(value_for_open.clone());
							popup_open.set(true);
						},
						"See more"
					}
				}
			}
		}
		if popup_open() {
			div {
				class: "modal-backdrop editor-backdrop",
				onclick: move |_| popup_open.set(false),
				Back { undo: move |()| popup_open.set(false), unsaved: popup_draft() != popup_opened() }
				div {
					class: "modal editor-description-modal",
					role: "dialog",
					aria_label: "Description",
					onclick: move |e| e.stop_propagation(),
					div { class: "modal-head",
						h2 { class: "modal-title", "Description" }
						button {
							class: "modal-close",
							r#type: "button",
							title: "Close",
							onclick: move |_| popup_open.set(false),
							"×"
						}
					}
					div { class: "modal-body",
						MultilineInput {
							class: "editor-description-full",
							label: "Description",
							placeholder: "Add description",
							disabled: busy,
							value: popup_draft(),
							on_input: move |value| popup_draft.set(value),
						}
					}
					div { class: "editor-footer",
						div { class: "editor-row",
							button {
								class: "btn editor-grow",
								r#type: "button",
								onclick: move |_| popup_open.set(false),
								"Cancel"
							}
							button {
								class: "btn primary editor-grow",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									let saved = popup_draft();
									popup_open.set(false);
									on_input.call(saved.clone());
									on_commit.call(saved);
								},
								"Save description"
							}
						}
					}
				}
			}
		}
	}
}

/// Adds a typed label, unless it is blank or already there.
pub(crate) fn add_label(labels: &mut Vec<String>, label: &str) {
	let label = label.trim().trim_start_matches('#');
	if !label.is_empty()
		&& !labels
			.iter()
			.any(|existing| existing.eq_ignore_ascii_case(label))
	{
		labels.push(label.to_owned());
	}
}

/// The habit an event counts towards. `none` names the choice of no habit,
/// where there is one.
#[component]
pub(crate) fn HabitField(
	current: Option<String>,
	none: Option<&'static str>,
	busy: bool,
	on_pick: EventHandler<Option<Habit>>,
) -> Element {
	let habits: Vec<Habit> = crate::notes::use_habits().map_or_else(Vec::new, |library| {
		library
			.read()
			.habits
			.iter()
			// The one chosen stays listed even when it is not offered anymore.
			.filter(|habit| {
				current.as_ref() == Some(&habit.id)
					|| (!habit.archived && habit.kind != zenosyne_core::habits::Kind::No)
			})
			.cloned()
			.collect()
	});
	let choices = habits.clone();
	rsx! {
		Field { label: "Habit",
			select {
				class: "client-input",
				aria_label: "Habit",
				disabled: busy,
				onchange: move |event: FormEvent| {
					let id = event.value();
					on_pick.call(choices.iter().find(|habit| habit.id == id).cloned());
				},
				if let Some(none) = none {
					option { value: "", selected: current.is_none(), "{none}" }
				}
				for habit in habits {
					option {
						key: "{habit.id}",
						value: "{habit.id}",
						selected: current.as_ref() == Some(&habit.id),
						"{habit.name}"
					}
				}
			}
		}
	}
}

/// Labels with the same add/search/remove flow as Projects, plus a
/// "Create label" button so new labels can always be created.
#[component]
pub(crate) fn LabelsField(
	labels: Vec<String>,
	events: Vec<Event>,
	busy: bool,
	on_add: EventHandler<String>,
	on_remove: EventHandler<String>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);
	let available = calendar::available_labels(&events, &labels, &query());

	rsx! {
		Field { label: "Labels",
			if labels.is_empty() {
				p { class: "empty-note", "No labels" }
			}
			for label in labels {
				{
					let removed = label.clone();
					rsx! {
						div { key: "{label}", class: "editor-item",
							span { class: "editor-item-name", "{label}" }
							button {
								class: "modal-close",
								r#type: "button",
								aria_label: "Remove {label}",
								disabled: busy,
								onclick: move |_| on_remove.call(removed.clone()),
								"×"
							}
						}
					}
				}
			}
			button {
				class: "btn editor-wide",
				r#type: "button",
				aria_expanded: open().to_string(),
				disabled: busy,
				onclick: move |_| {
					open.toggle();
					query.set(String::new());
				},
				if open() { "Done" } else { "Add label" }
			}
			if open() {
				Back { undo: move |()| open.set(false) }
				form {
					onsubmit: move |event| {
						event.prevent_default();
						// It may sit inside another form, such as the add sheet's.
						event.stop_propagation();
						let label = query();
						query.set(String::new());
						on_add.call(label);
					},
					input {
						class: "client-input",
						r#type: "search",
						placeholder: "Search labels…",
						disabled: busy,
						value: "{query}",
						oninput: move |event| query.set(event.value()),
					}
				}
				if available.is_empty() {
					p { class: "empty-note",
						if query().trim().is_empty() {
							"No other labels yet"
						} else {
							"No matching labels"
						}
					}
				}
				for label in available {
					{
						let chosen = label.clone();
						rsx! {
							button {
								key: "{label}",
								class: "editor-item editor-pick",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									query.set(String::new());
									on_add.call(chosen.clone());
								},
								span { class: "editor-item-name", "{label}" }
							}
						}
					}
				}
				button {
					class: "btn editor-wide",
					r#type: "button",
					disabled: busy,
					onclick: move |_| {
						let label = query();
						query.set(String::new());
						on_add.call(label);
					},
					"Create label"
				}
			}
		}
	}
}

/// Where something happens: a saved place, or a Mapbox search for a new one.
#[component]
pub(crate) fn LocationField(
	current: Option<Place>,
	/// Location text from Google that matches no saved place.
	text: String,
	places: PlaceSettings,
	busy: bool,
	on_pick: EventHandler<Option<Place>>,
	on_error: EventHandler<String>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);
	let mut searching = use_signal(|| false);
	let mut results = use_signal(Vec::<Found>::new);
	let mut searched = use_signal(|| false);

	let search_places_settings = places.clone();
	let search = use_callback(move |()| {
		let term = query().trim().to_owned();
		if term.is_empty() || busy || searching() {
			return;
		}
		let Some(key) = search_places_settings.key() else {
			on_error.call("Add a Mapbox access token in Settings first.".to_owned());
			return;
		};
		let proximity = search_places_settings.proximity();
		searching.set(true);
		spawn(async move {
			let result = worker(move || places::search_places(&key, &term, proximity)).await;
			searching.set(false);
			searched.set(true);
			match result {
				Ok(found) => results.set(found),
				Err(message) => {
					results.set(Vec::new());
					on_error.call(message);
				}
			}
		});
	});
	let mut close_picker = move || {
		open.set(false);
		query.set(String::new());
		results.set(Vec::new());
		searched.set(false);
	};

	let needle = query().trim().to_lowercase();
	let saved: Vec<Place> = places
		.sorted()
		.into_iter()
		.filter(|place| {
			place.name.to_lowercase().contains(&needle)
				|| place.address.to_lowercase().contains(&needle)
		})
		.cloned()
		.collect();
	let has_current = current.is_some();

	rsx! {
		Field { label: "Location",
			if let Some(place) = current {
				p { class: "editor-value", "{place.name}" }
				if !place.address.is_empty() && place.address != place.name {
					p { class: "hint", "{place.address}" }
				}
			} else if !text.is_empty() {
				p { class: "editor-value", "{text}" }
			}
			if open() {
				Back { undo: move |()| close_picker() }
				div {
					class: "editor-row",
					input {
						class: "client-input",
						r#type: "search",
						placeholder: "Search for a place",
						enterkeyhint: "search",
						disabled: busy,
						value: "{query}",
						oninput: move |event| query.set(event.value()),
						onkeydown: move |event| {
							if event.key() == Key::Enter {
								event.prevent_default();
								search.call(());
							}
						},
					}
					button {
						class: "btn primary",
						r#type: "button",
						disabled: busy || searching() || query().trim().is_empty(),
						onclick: move |_| search.call(()),
						if searching() { "Searching…" } else { "Search" }
					}
				}
				for found in results() {
					{
						let chosen = found.clone();
						rsx! {
							button {
								key: "{found.place_id}",
								class: "editor-item editor-pick",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									match day::save_found_place(&chosen) {
										Ok(place) => {
											close_picker();
											on_pick.call(Some(place));
										}
										Err(message) => on_error.call(message),
									}
								},
								span { class: "editor-item-name",
									"{found.name}"
									span { class: "hint editor-item-sub", "{found.address}" }
								}
							}
						}
					}
				}
				if searched() && results().is_empty() {
					p { class: "empty-note", "No places found." }
				}
				if !saved.is_empty() {
					span { class: "editor-label", "Saved places" }
				}
				for place in saved {
					{
						let chosen = place.clone();
						rsx! {
							button {
								key: "{place.id}",
								class: "editor-item editor-pick",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									close_picker();
									on_pick.call(Some(chosen.clone()));
								},
								span { class: "editor-item-name",
									"{place.name}"
									span { class: "hint editor-item-sub", "{place.address}" }
								}
							}
						}
					}
				}
				button {
					class: "btn editor-wide",
					r#type: "button",
					onclick: move |_| close_picker(),
					"Cancel"
				}
			} else {
				div { class: "editor-row",
					button {
						class: "btn editor-grow",
						r#type: "button",
						disabled: busy,
						onclick: move |_| open.set(true),
						if has_current || !text.is_empty() { "Change" } else { "Add location" }
					}
					if has_current || !text.is_empty() {
						button {
							class: "btn editor-grow",
							r#type: "button",
							disabled: busy,
							onclick: move |_| on_pick.call(None),
							"Clear"
						}
					}
				}
			}
		}
	}
}

/// The default reminder switch followed by additional notification rows.
#[component]
pub(crate) fn NotificationsEditor(
	options: EventOptions,
	busy: bool,
	on_action: EventHandler<OptionAction>,
) -> Element {
	let settings = options.notifications();
	let overrides = settings.additional;
	let can_add = options.can_add_notification();

	rsx! {
		Field { label: "Notifications",
			ReminderDefault {
				label: "Enable default calendar reminder",
				help: zenosyne_core::calendar::event_options::CALENDAR_REMINDER_HELP,
				checked: settings.calendar,
				busy,
				on_toggle: move |enabled| on_action.call(OptionAction::Defaults(enabled)),
			}
			ReminderDefault {
				label: "Enable default category reminder",
				help: zenosyne_core::calendar::event_options::CATEGORY_REMINDER_HELP,
				checked: settings.category,
				busy,
				on_toggle: move |enabled| on_action.call(OptionAction::CategoryDefault(enabled)),
			}
			if !settings.calendar && !settings.category && overrides.is_empty() {
				p { class: "empty-note", "No notifications" }
			}
			for (index, reminder) in overrides.into_iter().enumerate() {
				div { key: "{index}", class: "editor-reminder",
					div { class: "editor-row",
						select {
							class: "client-input",
							aria_label: "Notification method",
							disabled: busy,
							onchange: move |event| {
								let method = if event.value() == "Email" { Method::Email } else { Method::Notification };
								on_action.call(OptionAction::Method(index, method));
							},
							for method in [Method::Notification, Method::Email] {
								option { selected: reminder.method == method, value: "{method}", "{method}" }
							}
						}
						button {
							class: "modal-close",
							r#type: "button",
							aria_label: "Remove notification",
							disabled: busy,
							onclick: move |_| on_action.call(OptionAction::Remove(index)),
							"×"
						}
					}
					div { class: "editor-inline",
						input {
							class: "client-input editor-short",
							r#type: "number",
							inputmode: "numeric",
							min: "0",
							aria_label: "Notification time",
							disabled: busy,
							value: reminder.input.clone().unwrap_or_else(|| (reminder.minutes / reminder.unit.factor()).to_string()),
							oninput: move |event| on_action.call(OptionAction::Minutes(index, event.value())),
						}
						select {
							class: "client-input",
							aria_label: "Notification unit",
							disabled: busy,
							onchange: move |event| {
								let unit = match event.value().as_str() {
									"hours" => Unit::Hours,
									"days" => Unit::Days,
									"weeks" => Unit::Weeks,
									_ => Unit::Minutes,
								};
								on_action.call(OptionAction::Unit(index, unit));
							},
							for unit in [Unit::Minutes, Unit::Hours, Unit::Days, Unit::Weeks] {
								option { selected: reminder.unit == unit, value: "{unit}", "{unit}" }
							}
						}
						"before"
					}
				}
			}
			button {
				class: "btn editor-wide",
				r#type: "button",
				disabled: busy || !can_add,
				onclick: move |_| on_action.call(OptionAction::Add),
				"Add notification"
			}
		}
	}
}

#[component]
fn ReminderDefault(
	label: &'static str,
	help: &'static str,
	checked: bool,
	busy: bool,
	on_toggle: EventHandler<bool>,
) -> Element {
	rsx! {
		div { class: "editor-reminder-default",
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: checked.to_string(),
				disabled: busy,
				onclick: move |_| on_toggle.call(!checked),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "{label}" }
			}
			details { class: "editor-reminder-info",
				summary { aria_label: "About {label}", title: help, "ⓘ" }
				p { "{help}" }
			}
		}
	}
}

#[component]
pub(crate) fn PresenceEditor(
	options: EventOptions,
	busy: bool,
	on_action: EventHandler<OptionAction>,
) -> Element {
	// Confidential is only kept, not offered, the same as in the iced app.
	let visibilities: Vec<Visibility> =
		[Visibility::Default, Visibility::Public, Visibility::Private]
			.into_iter()
			.chain(
				(options.visibility == Visibility::Confidential)
					.then_some(Visibility::Confidential),
			)
			.collect();

	rsx! {
		div { class: "editor-presence",
			Field { label: "Availability", help: calendar::event_options::AVAILABILITY_HELP,
				select {
					class: "client-input",
					aria_label: "Availability",
					disabled: busy,
					onchange: move |event| {
						let value = if event.value() == "Free" { Availability::Free } else { Availability::Busy };
						on_action.call(OptionAction::Availability(value));
					},
					for value in [Availability::Busy, Availability::Free] {
						option { selected: options.transparency == value, value: "{value}", "{value}" }
					}
				}
			}
			Field { label: "Visibility", help: calendar::event_options::VISIBILITY_HELP,
				select {
					class: "client-input",
					aria_label: "Visibility",
					disabled: busy,
					onchange: move |event| {
						let chosen = event.value();
						let value = [Visibility::Default, Visibility::Public, Visibility::Private, Visibility::Confidential]
							.into_iter()
							.find(|value| value.to_string() == chosen)
							.unwrap_or_default();
						on_action.call(OptionAction::Visibility(value));
					},
					for value in visibilities {
						option { selected: options.visibility == value, value: "{value}", "{value}" }
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, Local, TimeZone};
	use zenosyne_core::calendar::{Calendar, colors, sleep};
	use zenosyne_core::config::CalendarSettings;
	use zenosyne_core::task_db::TaskData;
	use zenosyne_core::timeblocking::Metadata;

	fn at(hour: u32) -> chrono::DateTime<Local> {
		Local.with_ymd_and_hms(2026, 10, 26, hour, 0, 0).unwrap()
	}

	/// Pins the clock to the year `at` falls in, well clear of its day, so
	/// dates are written without their year whenever the tests run.
	fn same_year() -> zenosyne_core::clock::Frozen {
		zenosyne_core::clock::freeze(
			(at(12) - chrono::Duration::days(60)).with_timezone(&chrono::Utc),
		)
	}

	fn event(id: &str, calendar_id: &str, title: &str) -> Event {
		Event::new(
			id.to_owned(),
			calendar_id.to_owned(),
			title.to_owned(),
			at(9),
			at(10),
		)
	}

	fn task() -> Event {
		let mut task = event("task:a", "tasks:work", "Write report");
		task.all_day = true;
		task.end = task.start + Duration::days(1);
		task.details.task_data = Some(TaskData {
			id: 1,
			metadata: Metadata {
				minutes: 45,
				projects: vec![1],
				labels: vec!["deep work".into()],
				priority: Some(tb::Priority::P2),
				..Metadata::default()
			},
		});
		task
	}

	fn context() -> EditContext {
		EditContext {
			settings: CalendarSettings {
				app_calendar: Some("blocks".into()),
				..CalendarSettings::default()
			},
			projects: ProjectsSettings::default(),
			places: PlaceSettings::default(),
			calendars: vec![Calendar {
				id: "work".into(),
				name: "Work".into(),
				color: colors::DEFAULT_EVENT,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			}],
			events: vec![task()],
			time_format: calendar::time_format::TimeFormat::TwelveHour,
		}
	}

	#[derive(Props, Clone, PartialEq)]
	struct HarnessProps {
		event: Event,
	}

	/// The editor behind the read-only summary's Edit button.
	#[allow(non_snake_case)]
	fn Harness(props: HarnessProps) -> Element {
		let context = context();
		let Some(event) = opened(props.event, &context) else {
			return rsx! {};
		};
		rsx! {
			EditSheet {
				event,
				context,
				on_close: |_| {},
				on_saved: |_| {},
				on_config: |_| {},
			}
		}
	}

	/// The sheet as it opens.
	#[allow(non_snake_case)]
	fn OpeningHarness(props: HarnessProps) -> Element {
		rsx! {
			Editor {
				event: props.event,
				context: context(),
				on_close: |_| {},
				on_saved: |_| {},
				on_config: |_| {},
			}
		}
	}

	fn render_opening(event: Event) -> String {
		let mut dom = VirtualDom::new_with_props(OpeningHarness, HarnessProps { event });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn a_description_keeps_the_same_input_when_see_more_appears_and_disappears() {
		use dioxus::core::{Event as DomEvent, Mutation};
		use dioxus::html::{
			PlatformEventData, SerializedFormData, SerializedHtmlEventConverter,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};

		fn description() -> Element {
			let mut value = use_signal(|| "One line".to_owned());
			rsx! {
				DescriptionField {
					value: value(),
					busy: false,
					on_input: move |text| value.set(text),
					on_commit: |_| {},
				}
			}
		}

		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new(description);
		let input = dom
			.rebuild_to_vec()
			.edits
			.into_iter()
			.find_map(|edit| match edit {
				Mutation::NewEventListener { name, id } if name == "input" => Some(id),
				_ => None,
			})
			.unwrap();
		for (value, rows, see_more) in [("1\n2\n3\n4\n5\n6\n7", 6, true), ("Short again", 2, false)]
		{
			let data = SerializedFormData::new(value.to_owned(), Vec::new());
			let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
			dom.runtime()
				.handle_event("input", DomEvent::new(data, true), input);
			let edits = dom.render_immediate_to_vec();
			assert!(!edits.edits.iter().any(|edit| matches!(
				edit,
				Mutation::NewEventListener { name, .. } if name == "input"
			)));
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(&format!("rows=\"{rows}\"")), "{html}");
			assert!(html.contains(value), "{html}");
			assert_eq!(html.contains(">See more<"), see_more, "{html}");
		}
	}

	#[test]
	fn a_calendar_is_picked_from_a_list_with_their_colors_which_back_closes() {
		use dioxus::core::{Event as DomEvent, Mutation, Mutations};
		use dioxus::html::{
			PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};

		fn field() -> Element {
			let mut selected = use_signal(|| "work".to_owned());
			let work = context().calendars.remove(0);
			let home = Calendar {
				id: "home".into(),
				name: "Home".into(),
				color: colors::TASK,
				..work.clone()
			};
			rsx! {
				CalendarField {
					calendars: vec![work, home],
					selected: selected(),
					busy: false,
					on_pick: move |id| selected.set(id),
				}
			}
		}
		fn clicks(edits: Mutations) -> Vec<dioxus::core::ElementId> {
			let edits = edits.edits.into_iter();
			edits
				.filter_map(|edit| match edit {
					Mutation::NewEventListener { name, id } if name == "click" => Some(id),
					_ => None,
				})
				.collect()
		}
		fn click(dom: &mut VirtualDom, id: dioxus::core::ElementId) -> Mutations {
			let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
			let event = DomEvent::new(Rc::new(data) as Rc<dyn Any>, true);
			dom.runtime().handle_event("click", event, id);
			dom.render_immediate_to_vec()
		}

		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let steps = crate::back::Steps::default();
		let mut dom = VirtualDom::new(field);
		dom.provide_root_context(steps.clone());
		let button = clicks(dom.rebuild_to_vec())[0];
		let dot = |color| format!("background: {};", css_color(color));
		let (work, home) = (dot(colors::DEFAULT_EVENT), dot(colors::TASK));
		let html = dioxus_ssr::render(&dom);
		assert!(html.find(&work).unwrap() < html.find(">Work<").unwrap());
		assert!(!html.contains("Home"));

		// Back closes the list and leaves the calendar as it was.
		click(&mut dom, button);
		let html = dioxus_ssr::render(&dom);
		assert!(html.find(&home).unwrap() < html.find(">Home<").unwrap());
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains(">Work<") && !html.contains("Home"));
		assert!(steps.is_empty());

		// One of the list's listeners picks Home.
		let count = clicks(click(&mut dom, button)).len();
		assert_eq!(count, 3, "outside the list, Work and Home");
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		let picked = (0..count).filter(|index| {
			let id = clicks(click(&mut dom, button))[*index];
			click(&mut dom, id);
			let html = dioxus_ssr::render(&dom);
			assert!(!html.contains("calendar-choice-menu"));
			html.contains("Calendar: Home")
		});
		assert!(picked.count() >= 1);
	}

	#[test]
	fn an_item_opens_read_only_with_edit_in_place_of_save() {
		let mut event = task();
		event.details.description = "Check the totals".into();
		let html = render_opening(event);
		assert!(html.contains(">Check the totals<"), "{html}");
		assert!(
			html.contains(">Status<") && html.contains(">Not done<"),
			"{html}"
		);
		let footer = html.split("class=\"editor-footer\"").nth(1).unwrap();
		let close = footer.find(">Close<").unwrap();
		let edit = footer.find(">Edit<").unwrap();
		assert!(close < edit);
		// Changing, moving and deleting wait behind Edit.
		for editor_only in [
			">Save<",
			">Move to inbox<",
			"aria-label=\"Delete\"",
			"Organization",
		] {
			assert!(!html.contains(editor_only), "{editor_only} in {html}");
		}
	}

	#[test]
	fn sleep_and_a_new_habit_open_in_their_editors() {
		let mut habit = event(crate::habits::NEW_HABIT_ID, "blocks", "Stretch");
		habit.details.habit = true;
		let html = render_opening(habit);
		assert!(!html.contains(">Edit<"), "{html}");
		let mut night = event("night", "blocks", "Sleep");
		night.details.sleep = Some(calendar::sleep::Record::planned(night.end.date_naive()));
		let html = render_opening(night);
		assert!(!html.contains(">Edit<"), "{html}");
	}

	fn render(event: Event) -> String {
		let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { event });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn an_occurrence_offers_the_answers_and_the_series_choice_of_the_desktop() {
		use calendar::meeting::{Attendance, Guest};
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			occurrence: bool,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let mut event = task();
			event.id = "review".into();
			event.details.task_data = None;
			event.details.recurring_event_id = props.occurrence.then(|| "series".into());
			event.details.attendance = Attendance {
				guests: vec![Guest {
					email: "me@example.com".into(),
					..Default::default()
				}],
				own_email: Some("me@example.com".into()),
				..Default::default()
			};
			rsx! {
				MeetingActions {
					event,
					settings: CalendarSettings::default(),
					reply_to_series: false,
					on_saved: |_| {},
					on_action: |_| {},
				}
			}
		}
		let render = |occurrence| {
			let mut dom = VirtualDom::new_with_props(App, Props { occurrence });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		};
		let occurrence = render(true);
		let (yes, no, maybe) = (
			occurrence.find(">Yes<").unwrap(),
			occurrence.find(">No<").unwrap(),
			occurrence.find(">Maybe<").unwrap(),
		);
		assert!(yes < no && no < maybe, "{occurrence}");
		assert!(
			occurrence.contains("Answer for all events in the series"),
			"{occurrence}"
		);
		let one_off = render(false);
		assert!(
			!one_off.contains("Answer for all events in the series"),
			"{one_off}"
		);
	}

	#[test]
	fn an_answer_on_its_way_locks_the_answers_until_google_takes_it() {
		use calendar::meeting::{Attendance, Guest, PendingReply, Response};
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			sending: Option<Response>,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let mut event = task();
			event.id = "review".into();
			event.details.task_data = None;
			event.details.attendance = Attendance {
				guests: vec![Guest {
					email: "me@example.com".into(),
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
			use_context_provider(|| crate::calendar_data::Replies(replies));
			rsx! {
				MeetingActions {
					event,
					settings: CalendarSettings::default(),
					reply_to_series: false,
					on_saved: |_| {},
					on_action: |_| {},
				}
			}
		}
		let render = |sending| {
			let mut dom = VirtualDom::new_with_props(App, Props { sending });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		};

		let waiting = render(None);
		assert!(!waiting.contains("Sending your answer"), "{waiting}");
		assert!(!waiting.contains("disabled"), "{waiting}");
		assert!(!waiting.contains(r#"aria-pressed="true""#), "{waiting}");

		let sending = render(Some(Response::Tentative));
		assert!(
			sending.contains("Sending your answer to Google…"),
			"{sending}"
		);
		assert_eq!(sending.matches("disabled").count(), 3, "{sending}");
		// The answer on its way is the one picked out.
		assert!(
			sending.contains(
				r#"class="btn primary editor-grow" aria-pressed="true" disabled=true>Maybe<"#
			),
			"{sending}"
		);
		assert_eq!(
			sending.matches(r#"aria-pressed="true""#).count(),
			1,
			"{sending}"
		);
	}

	#[test]
	fn a_task_repeating_with_its_block_takes_its_schedule_from_the_block() {
		let mut repeating = task();
		repeating.id = "t_20261026T160000Z".into();
		repeating.calendar_id = "blocks".into();
		repeating.all_day = false;
		repeating.details.recurring_event_id = Some("t".into());
		repeating
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.block_series = Some("blocks/b".into());
		let html = render(repeating);
		assert_offers(
			&html,
			&["Repeats with its time block", "Stop from this day"],
		);
		assert!(!html.contains(">Due Date<"));
		assert!(!html.contains("class=\"editor-label\">Repeat<"));
		// A task of its own keeps its scheduling.
		assert!(render(task()).contains(">Due Date<"));
	}

	#[derive(Props, Clone, PartialEq)]
	struct BlockHarnessProps {
		block: TimeBlock,
	}

	#[allow(non_snake_case)]
	fn BlockHarness(props: BlockHarnessProps) -> Element {
		let busy = use_signal(|| false);
		rsx! {
			BlockTasks {
				block: props.block,
				context: context(),
				busy,
				on_open: |_| {},
				on_saved: |_| {},
			}
		}
	}

	/// A repeating block holding `task`, as its block task list shows it.
	fn render_block(task: Event) -> String {
		use dioxus::core::{AttributeValue, Mutation};
		use dioxus::html::{
			PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};
		let mut block = event("b_20261026T160000Z", "blocks", "Deep work");
		block.details.recurring_event_id = Some("b".into());
		let block = TimeBlock {
			event: block,
			tasks: vec![AssignedTask {
				event: task,
				status: tb::TaskStatus::Active,
				minutes: 45,
				list_name: "Work".into(),
			}],
			capacity_minutes: 60,
			planned_minutes: 45,
		};
		let mut dom = VirtualDom::new_with_props(BlockHarness, BlockHarnessProps { block });
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mounted = dom.rebuild_to_vec();
		let card = mounted
			.edits
			.iter()
			.find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(label),
					id,
					..
				} if label == "Edit Write report timing" => Some(*id),
				_ => None,
			})
			.expect("planned card");
		let click =
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>;
		dom.runtime()
			.handle_event("click", dioxus::core::Event::new(click, true), card);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_offers(
			&html,
			&[
				"Edit planned item",
				"Move earlier",
				"Move later",
				"Start date",
				"End date",
			],
		);
		assert!(!html.contains("<select"));
		html
	}

	#[test]
	fn a_one_off_in_a_repeating_block_offers_to_repeat_with_it() {
		let mut one_off = task();
		one_off.id = "one-off".into();
		one_off.calendar_id = "blocks".into();
		one_off.all_day = false;
		let data = one_off.details.task_data.as_mut().unwrap();
		data.metadata.block = Some("blocks/b_20261026T160000Z".into());
		let html = render_block(one_off.clone());
		assert_offers(
			&html,
			&["This day only", "Repeat Write report with this block"],
		);
		assert!(!html.contains("Repeats with this block"));

		// One repeating with it offers to stop instead.
		let mut repeating = one_off;
		repeating.id = "t_20261026T160000Z".into();
		repeating.details.recurring_event_id = Some("t".into());
		let data = repeating.details.task_data.as_mut().unwrap();
		data.metadata.block = None;
		data.metadata.block_series = Some("blocks/b".into());
		let html = render_block(repeating);
		assert_offers(&html, &["↻ Repeats with this block", "Stop Write report"]);
		assert!(!html.contains("This day only"));
	}

	#[track_caller]
	fn assert_offers(html: &str, wanted: &[&str]) {
		for text in wanted {
			assert!(html.contains(text), "missing {text:?} in {html}");
		}
	}

	#[test]
	fn a_repeating_task_offers_which_occurrences_to_delete() {
		// The backlog choices also open from a button.
		let menus = |html: &str| html.matches("aria-expanded=\"false\"").count();
		let html = render(task());
		assert!(html.contains("Delete task"));
		let plain = menus(&html);
		let mut repeating = task();
		repeating.id = "t_20261026T160000Z".into();
		repeating.calendar_id = "blocks".into();
		repeating.details.recurring_event_id = Some("t".into());
		let html = render(repeating);
		assert!(html.contains("Delete task"));
		assert_eq!(menus(&html), plain + 1);
	}

	#[test]
	fn a_scheduled_task_places_deadline_directly_after_repeat() {
		let mut task = task();
		task.id = "scheduled-report".into();
		task.calendar_id = "blocks".into();
		let html = render(task);
		let repeat = html.find("class=\"editor-label\">Repeat").unwrap();
		let deadline = html.find("class=\"editor-label\">Deadline").unwrap();
		let description = html.find("class=\"editor-label\">Description").unwrap();
		assert!(repeat < deadline && deadline < description);
	}

	#[test]
	fn any_task_can_repeat_unless_its_time_block_owns_its_schedule() {
		// A task on a list, with no day yet, can start repeating too.
		let html = render(task());
		assert!(html.contains("class=\"editor-label\">Repeat"));
		let mut planned = task();
		planned.id = "planned".into();
		planned.calendar_id = "blocks".into();
		planned.all_day = false;
		planned.details.task_data.as_mut().unwrap().metadata.block =
			Some("blocks/b_20261026T160000Z".into());
		let html = render(planned);
		assert!(!html.contains("class=\"editor-label\">Repeat"));
	}

	#[test]
	fn a_tasks_due_date_uses_the_same_rail_as_an_event() {
		// A task due on a day has its day and the All-day control, no times.
		let html = render(task());
		assert_offers(
			&html,
			&[
				"aria-checked=\"true\" aria-label=\"All-day\"",
				"aria-label=\"Intraday &#38; All-day\"",
				"aria-label=\"Due date\"",
			],
		);
		for gone in ["aria-label=\"Start time\"", ">End<", "Save time"] {
			assert!(!html.contains(gone), "{gone}");
		}

		// One on "Intraday & All-day" is timed, with the middle chosen.
		let mut combined = task();
		combined.all_day = false;
		combined.end = combined.start + Duration::minutes(45);
		combined
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.all_day_combined = true;
		let html = render(combined);
		assert_offers(
			&html,
			&[
				"aria-checked=\"true\" aria-label=\"Intraday &#38; All-day\"",
				"aria-label=\"Start time\"",
			],
		);

		// A timed one with an estimate lasts as long as its estimate.
		let mut timed = task();
		timed.all_day = false;
		timed.end = timed.start + Duration::minutes(45);
		let html = render(timed.clone());
		assert_offers(
			&html,
			&[
				"aria-label=\"Start time\"",
				"Lasts 45m, its estimate.",
				"aria-label=\"End time\" disabled=true",
			],
		);
		assert!(!html.contains("aria-label=\"Length\""));

		// Without one, its length is stepped.
		timed.details.task_data.as_mut().unwrap().metadata.minutes = 0;
		let html = render(timed);
		assert_offers(&html, &["aria-label=\"Length\"", ">45 min<"]);
		assert!(!html.contains("aria-label=\"End time\" disabled"));

		// An undated task has only its day to choose.
		let mut undated = task();
		undated.start = tb::UNDATED
			.and_hms_opt(0, 0, 0)
			.unwrap()
			.and_local_timezone(Local)
			.unwrap();
		undated.end = undated.start + Duration::days(1);
		let html = render(undated);
		assert_offers(&html, &[">Choose date<"]);
		assert!(!html.contains("class=\"all-day\""));
	}

	#[test]
	fn either_combined_entry_opens_with_the_middle_mode_selected() {
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			event: Event,
			other: Event,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let mut context = context();
			context.events = vec![props.other];
			rsx! {
				EditSheet {
					event: props.event,
					context,
					on_close: |_| {},
					on_saved: |_| {},
					on_config: |_| {},
				}
			}
		}
		let mut timed = task();
		timed.id = "timed".into();
		timed.calendar_id = "blocks".into();
		timed.all_day = false;
		timed.start = calendar::at_clock(timed.start.date_naive(), 9, 0);
		timed.end = timed.start + Duration::minutes(45);
		timed.details.all_day_pair = Some("pair".into());
		let mut whole = timed.clone();
		whole.id = "whole".into();
		whole.details.task_data = None;
		whole.all_day = true;
		whole.start = calendar::at_clock(timed.start.date_naive(), 0, 0);
		whole.end = calendar::at_clock(timed.start.date_naive().succ_opt().unwrap(), 0, 0);
		for (event, other) in [(timed.clone(), whole.clone()), (whole, timed)] {
			let mut dom = VirtualDom::new_with_props(App, Props { event, other });
			dom.rebuild_in_place();
			let html = dioxus_ssr::render(&dom);
			assert_offers(
				&html,
				&[
					"aria-checked=\"true\" aria-label=\"Intraday &#38; All-day\"",
					"aria-label=\"Start time\"",
				],
			);
		}
	}

	#[test]
	fn a_task_renders_its_metadata() {
		let html = render(task());
		assert_offers(
			&html,
			&[
				"Write report",
				"Other/Work",
				"value=\"45\"",
				"deep work",
				"P2",
			],
		);
	}

	#[test]
	fn the_priority_picker_offers_p3_p2_p1_with_the_most_urgent_rightmost() {
		let html = render(task());
		let at = |priority: &str| {
			html.find(&format!("data-priority=\"{priority}\""))
				.unwrap_or_else(|| panic!("no {priority} button in {html}"))
		};
		assert!(at("p3") < at("p2") && at("p2") < at("p1"), "{html}");
		// The task is P2, so only that button is pressed.
		let pressed = html.matches("aria-pressed=\"true\"").count();
		let p2 = &html[at("p2")..at("p1")];
		assert!(p2.contains("aria-pressed=\"true\""), "{p2}");
		assert_eq!(pressed, 1, "{html}");
	}

	#[test]
	fn an_event_groups_its_fields_and_shows_its_attendees() {
		let _clock = same_year();
		let mut meeting = event("m1", "work", "Standup");
		meeting.details.organizer = "boss@example.com".into();
		meeting.details.attendees = vec!["pat@example.com".into()];
		let html = render(meeting);
		assert_offers(
			&html,
			&[
				"kind-chip",
				">Event<",
				"Standup",
				"boss@example.com",
				"pat@example.com",
			],
		);
		// The start and end on one rail, with the length between them and
		// the all-day switch above, then the repeat switch.
		let occurrence = html
			.split("aria-label=\"Occurrence\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		let fields: Vec<_> = [
			"section-icon",
			">Intraday<",
			"span-rail span-start span-joined",
			">Start<",
			">Oct 26<",
			"aria-label=\"Start date\"",
			">9:00 AM<",
			"aria-label=\"Start time\"",
			"class=\"duration-slider\"",
			">1 hr<",
			"aria-label=\"Duration\"",
			"span-rail span-end",
			">End<",
			"aria-label=\"End date\"",
			">10:00 AM<",
			"aria-label=\"End time\"",
			">Repeat<",
		]
		.into_iter()
		.map(|text| {
			occurrence
				.find(text)
				.unwrap_or_else(|| panic!("missing {text}"))
		})
		.collect();
		assert!(fields.windows(2).all(|pair| pair[0] < pair[1]));
		// Picking a day or time opens Android's own picker.
		assert_eq!(occurrence.matches("type=\"date\"").count(), 2);
		assert_eq!(occurrence.matches("type=\"time\"").count(), 2);
		let sections: Vec<_> = ["Occurrence", "Details", "Organization", "Meeting", "Other"]
			.into_iter()
			.map(|title| html.find(&format!("aria-label=\"{title}\"")).unwrap())
			.collect();
		assert!(sections.windows(2).all(|pair| pair[0] < pair[1]));
		let other = &html[*sections.last().unwrap()..];
		let fields: Vec<_> = [
			"editor-presence",
			"Availability",
			"Visibility",
			"Notifications",
			"Enable default calendar reminder",
			"Enable default category reminder",
			"Add notification",
			"Hidden",
			"Hide from calendar",
		]
		.into_iter()
		.map(|label| other.find(label).unwrap())
		.collect();
		assert!(fields.windows(2).all(|pair| pair[0] < pair[1]));
		assert_eq!(other.matches("role=\"switch\"").count(), 3);
		assert_eq!(other.matches("class=\"editor-reminder-info\"").count(), 5);
		// Every section but Other has its icon.
		assert_eq!(html.matches("class=\"section-icon\"").count(), 4);
		assert!(!other.contains("section-icon"));
	}

	#[test]
	fn back_closes_an_event_or_a_night_nobody_changed_without_asking() {
		let _frozen = same_year();
		let mut day = event("m1", "work", "Offsite");
		day.all_day = true;
		let mut night = event("night", "blocks", "Sleep");
		night.details.sleep = Some(calendar::sleep::Record::planned(night.end.date_naive()));
		for event in [event("m1", "work", "Sam OH"), day, night] {
			let dom = VirtualDom::new_with_props(Harness, HarnessProps { event });
			assert!(!crate::back::tests::asks(dom));
		}
	}

	#[test]
	fn an_event_title_is_edited_in_the_heading() {
		use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
		use dioxus::html::{
			PlatformEventData, SerializedFocusData, SerializedFormData,
			SerializedHtmlEventConverter, SerializedKeyboardData, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};

		fn labelled(edits: &Mutations, label: &str) -> ElementId {
			edits
				.edits
				.iter()
				.find_map(|edit| match edit {
					Mutation::SetAttribute {
						name: "aria-label",
						value: AttributeValue::Text(found),
						id,
						..
					} if found == label => Some(*id),
					Mutation::NewEventListener { name, id } if name == label => Some(*id),
					_ => None,
				})
				.unwrap_or_else(|| panic!("missing {label}"))
		}
		fn dispatch(dom: &VirtualDom, name: &str, id: ElementId, data: impl Any) {
			let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
			dom.runtime()
				.handle_event(name, dioxus::core::Event::new(data, true), id);
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(
			Harness,
			HarnessProps {
				event: event("m1", "work", "Sam OH"),
			},
		);
		let initial = dom.rebuild_to_vec();
		let options = labelled(&initial, "Options for Event");
		let html = dioxus_ssr::render(&dom);
		assert_offers(&html, &[">Sam OH<", "aria-label=\"Options for Event\""]);
		assert!(!html.contains("modal-mark"));
		assert!(!html.contains("aria-label=\"Title\""));
		assert!(!html.contains("editor-label\">Title"));

		dispatch(
			&dom,
			"click",
			labelled(&initial, "Edit title: Sam OH"),
			SerializedMouseData::default(),
		);
		let editing = dom.render_immediate_to_vec();
		let input = labelled(&editing, "input");
		dispatch(
			&dom,
			"input",
			input,
			SerializedFormData::new("Sam office hours".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(
			&dom,
			"keydown",
			input,
			SerializedKeyboardData::new(
				Key::Enter,
				Code::Enter,
				Location::Standard,
				false,
				Modifiers::empty(),
				false,
			),
		);
		let finished = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_offers(
			&html,
			&[
				"aria-label=\"Sam office hours\"",
				">Sam office hours<",
				">Save<",
			],
		);
		assert!(!html.contains("aria-label=\"Title\""));

		// A second edit can be cancelled without losing the staged title.
		dispatch(
			&dom,
			"click",
			labelled(&finished, "Edit title: Sam office hours"),
			SerializedMouseData::default(),
		);
		let editing = dom.render_immediate_to_vec();
		let input = labelled(&editing, "input");
		dispatch(
			&dom,
			"input",
			input,
			SerializedFormData::new("Discard this".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(
			&dom,
			"keydown",
			input,
			SerializedKeyboardData::new(
				Key::Escape,
				Code::Escape,
				Location::Standard,
				false,
				Modifiers::empty(),
				false,
			),
		);
		let finished = dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains(">Sam office hours<"));

		// Tapping another control also leaves the edit in the event draft.
		dispatch(
			&dom,
			"click",
			labelled(&finished, "Edit title: Sam office hours"),
			SerializedMouseData::default(),
		);
		let editing = dom.render_immediate_to_vec();
		let input = labelled(&editing, "input");
		dispatch(
			&dom,
			"input",
			input,
			SerializedFormData::new("Sam OH updated".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(&dom, "blur", input, SerializedFocusData::default());
		dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains(">Sam OH updated<"));

		dispatch(&dom, "click", options, SerializedMouseData::default());
		let menu = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.find("item-color-palette").unwrap() < html.find("Convert to task").unwrap());
		dispatch(
			&dom,
			"click",
			labelled(&menu, "Convert to task"),
			SerializedMouseData::default(),
		);
		let confirmation = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Unsaved edits won’t carry over"));
		assert!(html.contains("Confirm conversion"));
		dispatch(
			&dom,
			"click",
			labelled(&confirmation, "Cancel event conversion"),
			SerializedMouseData::default(),
		);
		dom.render_immediate_to_vec();
		assert!(!dioxus_ssr::render(&dom).contains("Confirm conversion"));
		assert!(dioxus_ssr::render(&dom).contains(">Sam OH updated<"));
	}

	#[test]
	fn an_all_day_event_has_days_but_no_times_or_length() {
		let mut holiday = event("m1", "work", "Holiday");
		holiday.all_day = true;
		holiday.end = holiday.start + Duration::days(2);
		let html = render(holiday);
		assert_offers(
			&html,
			&[
				"aria-checked=\"true\" aria-label=\"All-day\"",
				">All-day<",
				"aria-label=\"Start date\"",
				// The last day covered, not Google's exclusive end.
				"aria-label=\"End date\" value=\"2026-10-27\"",
			],
		);
		for gone in ["aria-label=\"Start time\"", "aria-label=\"Length\""] {
			assert!(!html.contains(gone), "{gone}");
		}
	}

	#[test]
	fn an_occurrence_of_a_series_offers_scoped_saves_once_its_rule_loads() {
		let mut occurrence = event("m1_1", "work", "Standup");
		occurrence.details.recurring_event_id = Some("m1".into());
		let html = render(occurrence);
		assert_offers(
			&html,
			&[
				">Save<",
				"More ways to save",
				"More ways to delete",
				"Loading the repeat schedule",
			],
		);
	}

	#[test]
	fn details_organization_meeting_header_and_footer_follow_new_layout() {
		let _clock = same_year();
		let mut meeting = event("m1", "work", "Planning");
		meeting.details.link = "https://calendar.google.com/event?eid=abc".into();
		meeting.details.description = "1\n2\n3\n4\n5\n6\n7".into();
		meeting.details.organizer = "Alice".into();
		meeting.details.organizer_email = "alice@example.com".into();
		meeting.details.attendance.organizer = true;
		let html = render(meeting);
		// Open in Google Calendar icon sits before the colored chip in the header.
		let open_pos = html.find("Open in Google Calendar").unwrap();
		let chip_pos = html.find("editor-color-control").unwrap();
		assert!(open_pos < chip_pos);
		// Details section has Description (with attached See more for >6 lines) and Location.
		let details_section = html
			.split("aria-label=\"Details\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		assert_offers(details_section, &["Description", "See more", "Location"]);
		// Organization section has Add project (no +) and Add label.
		let org_section = html
			.split("aria-label=\"Organization\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		assert_offers(org_section, &[">Add project<", ">Add label<"]);
		assert!(!org_section.contains("+ Add project"));
		// Meeting section has Organizer (with Change), Video call, and two-column Guests + Guest permissions.
		let meeting_section = html
			.split("aria-label=\"Meeting\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		let org_idx = meeting_section.find("Organizer").unwrap();
		let video_idx = meeting_section.find("Video call").unwrap();
		let two_col_idx = meeting_section.find("editor-meeting-guests").unwrap();
		let guests_idx = meeting_section.find("Guests").unwrap();
		let perms_idx = meeting_section.find("Guest permissions").unwrap();
		assert!(
			org_idx < video_idx
				&& video_idx < two_col_idx
				&& two_col_idx < guests_idx
				&& guests_idx < perms_idx
		);
		assert!(meeting_section.contains(">Change<"));
		// Footer has trash, Close, Save in order.
		let footer = html.split("class=\"editor-footer\"").nth(1).unwrap();
		let trash_idx = footer.find("aria-label=\"Delete\"").unwrap();
		let close_idx = footer.find(">Close<").unwrap();
		let save_idx = footer.find(">Save<").unwrap();
		assert!(trash_idx < close_idx && close_idx < save_idx);
	}

	#[test]
	fn a_habit_offers_completion_and_the_same_time_fields_as_an_event() {
		let mut habit = event("h1", "blocks", "Stretch");
		let event_html = render(habit.clone());
		habit.details.habit = true;
		let html = render(habit);
		assert_offers(
			&html,
			&[
				"kind-chip",
				">Habit<",
				"Mark as done",
				"aria-label=\"Start date\"",
				"aria-label=\"Start time\"",
				"aria-label=\"End date\"",
				"aria-label=\"End time\"",
			],
		);
		let scheduling = |html: &str| {
			html.split("aria-label=\"Occurrence\"")
				.nth(1)
				.unwrap()
				.split("</section>")
				.next()
				.unwrap()
				.to_owned()
		};
		// The same time fields; only a habit's repeat is locked on.
		let times = |html: &str| {
			scheduling(html)
				.split("<div class=\"repeat\">")
				.next()
				.unwrap()
				.to_owned()
		};
		assert_eq!(times(&html), times(&event_html));
		assert!(scheduling(&html).contains("repeat-switch locked"));
		assert!(!scheduling(&event_html).contains("repeat-switch locked"));
		// A habit is always timed.
		assert!(!html.contains("class=\"all-day\""));
	}

	#[test]
	fn a_planned_habit_uses_the_habit_editor() {
		let mut planned = task();
		planned.id = "planned-read".into();
		planned.calendar_id = "blocks".into();
		planned
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.habit_id = Some("read".into());
		planned.details.task_data.as_mut().unwrap().metadata.block = Some("blocks/b".into());
		let html = render(planned);
		assert_offers(&html, &[">Habit<", "Mark as done"]);
		assert!(!html.contains("aria-label=\"Edit title:"));
		assert!(!html.contains("Complete task"));
	}

	#[test]
	fn a_linked_independent_habit_has_a_readonly_title() {
		let mut habit = event("h1", "blocks", "Read");
		habit.details.habit = true;
		habit.details.habit_id = Some("read".into());
		let html = render(habit);
		assert_offers(&html, &[">Habit<", ">Read<"]);
		assert!(!html.contains("aria-label=\"Edit title:"));
		let html = render(event("e1", "work", "Meeting"));
		assert!(html.contains("aria-label=\"Edit title:"));
	}

	#[test]
	fn a_habit_events_organization_picks_its_habit() {
		fn app() -> Element {
			let habits = use_signal(|| {
				let mut library = zenosyne_core::habits::Library::default();
				let mut retired = Habit::new("retired", "Old routine");
				retired.archived = true;
				library.habits = vec![
					Habit::new("read", "Read"),
					Habit::new("walk", "Walk"),
					retired,
				];
				library
			});
			use_context_provider(|| crate::habits::EventNames(habits));
			let mut habit = event("h1", "blocks", "Read");
			habit.details.habit = true;
			habit.details.habit_id = Some("read".into());
			rsx! { Harness { event: habit } }
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let organization = html
			.split("aria-label=\"Organization\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		assert_offers(
			organization,
			&["Add project", "aria-label=\"Habit\"", ">None<", ">Walk<"],
		);
		assert!(!organization.contains("Old routine"));
		assert!(!organization.contains("Add label"));
		let read = organization.split("value=\"read\"").nth(1).unwrap();
		assert!(read.split('>').next().unwrap().contains("selected"));
	}

	#[test]
	fn a_block_is_edited_as_an_event() {
		let html = render(event("b1", "blocks", "Deep work"));
		assert_offers(
			&html,
			&[
				"kind-chip",
				">Time Block<",
				"Deep work",
				"aria-label=\"Duration\"",
			],
		);
		// A time block is always timed.
		assert!(!html.contains("class=\"all-day\""));
	}

	#[test]
	fn a_night_offers_go_to_bed_and_wake_up_times() {
		let mut night = event("s1", "blocks", "Sleep");
		night.start = at(1);
		night.end = at(9);
		night.details.sleep = Some(sleep::Record::planned(at(9).date_naive()));
		// Half an hour before the planned bedtime.
		let now = night.start - Duration::minutes(30);
		let _clock = zenosyne_core::clock::freeze(now.to_utc());
		let html = render(night.clone());
		assert_offers(
			&html,
			&[
				">Sleep matrix<",
				"<span>6h</span><span>7:00AM</span>",
				"<span>9h</span><span>10:00AM</span>",
				"<span>Target 8h</span><span>9:00AM</span>",
				">Go to bed<",
			],
		);
		assert!(!html.contains("Actual sleep"));

		sleep::go_to_bed(&mut night, now).unwrap();
		let html = render(night);
		assert_offers(
			&html,
			&[
				"aria-label=\"Bedtime\" value=\"00:30\"",
				"aria-label=\"Wake-up time\" value=\"09:00\"",
				"<span>6h</span><span>6:30AM</span>",
				"<span>Target 8h 30m</span><span>9:00AM</span>",
			],
		);
		assert!(!html.contains(">Go to bed<") && !html.contains(">Wake up<"));
	}

	#[test]
	fn a_night_far_from_now_offers_no_go_to_bed() {
		let mut night = event("s1", "blocks", "Sleep");
		night.start = at(1);
		night.end = at(9);
		night.details.sleep = Some(sleep::Record::planned(at(9).date_naive()));
		let _clock = zenosyne_core::clock::freeze(
			(at(1) - chrono::Duration::days(2)).with_timezone(&chrono::Utc),
		);
		let html = render(night);
		assert!(!html.contains(">Go to bed<") && !html.contains(">Wake up<"));
	}

	#[test]
	fn sleep_offers_its_times_and_confidence() {
		let _clock = same_year();
		let mut night = event("s1", "blocks", "Sleep");
		night.details.sleep = Some(sleep::Record::planned(at(9).date_naive()));
		let html = render(night);
		assert_offers(
			&html,
			&[
				">Sleep<",
				"kind-chip",
				"aria-label=\"Occurrence\"",
				">Oct 26<",
				"aria-label=\"Duration\"",
				"aria-label=\"Wake-up time\"",
			],
		);
		// Its days follow from its times, so only the times are picked.
		assert!(!html.contains("type=\"date\""));
		assert_eq!(html.matches("span-native\" type=\"time\"").count(), 2);
	}
}

#[component]
pub(crate) fn ColorField(
	value: String,
	busy: bool,
	on_input: EventHandler<String>,
	on_pick: EventHandler<String>,
) -> Element {
	let selected = calendar::colors::resolve(&value);
	let custom = selected
		.map(|color| zenosyne_core::hex::HexColor(color).to_string())
		.unwrap_or_else(|| "#336699".to_owned());
	rsx! {
		Field { label: "Color",
			div { class: "item-color-palette",
				{calendar::colors::palette().into_iter().map(|color| {
					let id = calendar::colors::event_id(color).unwrap();
					let name = calendar::colors::event_name(id).unwrap_or_default();
					rsx! {
						button {
							key: "{id}", class: "item-color-swatch",
							r#type: "button", disabled: busy, aria_label: "Choose {name}", title: "{name}",
							aria_pressed: selected == Some(color),
							style: "background:{css_color(color)};color:{css_color(on_color(color))};",
							onclick: move |_| on_pick.call(id.to_owned()),
							if selected == Some(color) { "✓" }
						}
					}
				})}
			}
			label { class: "item-color-custom",
				"Custom color"
				input { r#type: "color", disabled: busy, aria_label: "Custom color", value: "{custom}",
					oninput: move |event| on_input.call(event.value()),
					onchange: move |event| on_pick.call(event.value()),
				}
			}
			button { class: "btn editor-wide", r#type: "button", disabled: busy || value.trim().is_empty(),
				onclick: move |_| on_pick.call(String::new()), "Reset to default"
			}
			p { class: "hint", "Custom colors sync to Google Calendar on calendars you own." }
		}
	}
}

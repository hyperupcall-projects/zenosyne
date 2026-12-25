//! The read-only sheet an item opens with, as on the desktop: what it is,
//! the actions needed most of the time, and an Edit button that brings up
//! its editor.
//!
//! What is shown for each kind is decided in
//! [`zenosyne_core::calendar::summary`], which the desktop shares.

use std::collections::HashMap;

use dioxus::prelude::*;
use zenosyne_core::calendar::summary::{self, Summary};
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::recurrence;

use crate::day::{self, EditContext};
use crate::editor::{Field, MeetingActions, Sheet, toggle_completion, worker};

#[component]
pub fn SummarySheet(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	/// Edit, with the item as this sheet last wrote it.
	on_edit: EventHandler<Event>,
) -> Element {
	let initial = event.clone();
	let mut current = use_signal(move || initial);
	let mut busy = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	// Planned tasks ticked here, shown at once rather than after a reload.
	let mut ticked = use_signal(HashMap::<String, bool>::new);
	// An occurrence does not carry its repeat rule; its series does.
	let mut rule = use_signal(|| None::<recurrence::Rule>);
	let load_settings = context.settings.clone();
	let load_event = event.clone();
	let _load = use_resource(move || {
		let settings = load_settings.clone();
		let event = load_event.clone();
		async move {
			if event.details.recurring_event_id.is_none() || event.is_task() {
				return;
			}
			// Without it the sheet still says the item repeats.
			if let Ok((_, draft)) = worker(move || {
				calendar::habit_edit_draft(
					&calendar::GoogleClient::from_settings(&settings),
					&event,
				)
			})
			.await
			{
				rule.set(Some(draft.rule));
			}
		}
	});

	// Ticks off this item or a task in it, then reloads the day.
	let toggle = use_callback(move |item: Event| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		crate::motion::ticked(!item.completed, item.details.habit);
		spawn(async move {
			let id = item.id.clone();
			let result = worker(move || toggle_completion(&item)).await;
			busy.set(false);
			match result {
				Ok(saved) => {
					crate::habits::record_completion(&saved);
					if saved.id == current.peek().id {
						current.set(saved);
					} else {
						ticked.write().insert(id, saved.completed);
					}
					on_saved.call(());
				}
				Err(message) => error.set(Some(message)),
			}
		});
	});

	let shown = current();
	let mut events = context.events.clone();
	let ticked_now = ticked();
	for event in &mut events {
		if let Some(done) = ticked_now.get(&event.id) {
			event.completed = *done;
		}
	}
	let loaded = rule();
	let Some(summary) = Summary::of(
		&shown,
		&summary::Context {
			settings: &context.settings,
			calendars: &context.calendars,
			projects: &context.projects,
			places: &context.places.places,
			event_places: &context.places.event_places,
			events: &events,
			time_format: context.time_format,
			now: zenosyne_core::clock::now(),
			rule: loaded.as_ref(),
		},
	) else {
		return rsx! {};
	};
	let source = day::source_label(&shown, &context);
	let external_link = (shown.task_ref().is_none() && !shown.details.link.is_empty())
		.then(|| shown.details.link.clone());
	let is_busy = busy();
	let progress = summary.progress();
	let done_label = summary
		.done
		.map(|done| match (shown.is_task() && !shown.is_habit(), done) {
			(true, false) => "Complete task",
			(true, true) => "Uncomplete task",
			(false, false) => "Mark as done",
			(false, true) => "Mark as not done",
		});
	let tasks: Vec<(summary::PlannedTask, Option<Event>)> = summary
		.tasks
		.iter()
		.map(|task| {
			let event = events.iter().find(|event| event.id == task.id).cloned();
			(task.clone(), event)
		})
		.collect();
	let Summary {
		date,
		time,
		repeats,
		facts,
		description,
		..
	} = summary;

	let footer = rsx! {
		div { class: "editor-actions",
			if let Some(label) = done_label {
				button {
					class: "btn editor-wide",
					disabled: is_busy,
					onclick: move |_| toggle.call(current()),
					if is_busy { "Saving…" } else { "{label}" }
				}
			}
			div { class: "editor-footer-row",
				button {
					class: "btn editor-close-btn",
					r#type: "button",
					onclick: move |_| on_close.call(()),
					"Close"
				}
				button {
					class: "btn primary summary-edit",
					r#type: "button",
					disabled: is_busy,
					onclick: move |_| on_edit.call(current()),
					"Edit"
				}
			}
		}
	};

	rsx! {
		Sheet {
			title: shown.title.clone(),
			source,
			on_close,
			external_link,
			footer,
			if let Some(message) = error() {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			div { class: "summary-when",
				p { class: "summary-date", "{date}" }
				if let Some(time) = time {
					p { class: "hint", "{time}" }
				}
				if let Some(repeats) = repeats {
					p { class: "hint", "{repeats}" }
				}
			}
			if shown.task_ref().is_none() {
				MeetingActions {
					event: shown.clone(),
					settings: context.settings.clone(),
					reply_to_series: false,
					on_saved,
					on_action: |_| {},
				}
			}
			for fact in facts {
				Field { key: "{fact.label}", label: "{fact.label}",
					p {
						class: if fact.urgent { "summary-value urgent" } else { "summary-value" },
						"{fact.value}"
					}
				}
			}
			if let Some(progress) = progress {
				div { class: "editor-field",
					div { class: "editor-label",
						"Tasks"
						span { class: "hint", "{progress}" }
					}
					for (task, event) in tasks {
						label { key: "{task.id}", class: "editor-check",
							input {
								r#type: "checkbox",
								checked: task.done,
								disabled: is_busy || event.is_none(),
								onchange: move |_| {
									if let Some(event) = event.clone() {
										toggle.call(event);
									}
								},
							}
							span { class: "editor-item-name", "{task.title}" }
							span { class: "hint", "{summary::duration_label(task.minutes)}" }
						}
					}
				}
			}
			if !description.is_empty() {
				Field { label: "Description",
					p { class: "summary-value summary-description", "{description}" }
				}
			}
		}
	}
}

//! A task's sheet. Each field is saved as it changes.

use super::*;

// ------------------------------------------------------------------- tasks

#[component]
pub(super) fn TaskEditor(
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
	let duration = if timed {
		(current.end - current.start).num_minutes().max(1)
	} else {
		i64::from(context.settings.task_minutes(metadata.minutes))
	};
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
										let was = task.peek().all_day_combined();
										let fields = fields.peek();
										submit(if mode == Mode::Only {
											fields.day_change()
										} else {
											fields
												.time_change_with_length(duration)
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
										let fields = fields.peek();
										submit(if timed && !fields.date.is_empty() { fields.time_change_with_length(duration) } else { fields.day_change() });
									},
								}
								if timed {
									TimeChip {
										value: values.start.clone(),
										label: "Start time",
										format: context.time_format,
										disabled: is_busy,
										on_change: move |value: String| {
											fields.write().start = value;
											submit(fields.peek().time_change_with_length(duration));
										},
									}
									NowButton {
										disabled: is_busy,
										on_change: move |value: String| {
											fields.write().start = value;
											submit(fields.peek().time_change_with_length(duration));
										},
									}
								}
							},
							length: timed.then(|| rsx! {
								Length {
									minutes: duration,
									longest: Some(i64::from(zenosyne_core::task_bulk::MAX_ESTIMATE_MINUTES)),
									disabled: is_busy,
									on_change: move |length: i64| {
										submit(fields.peek().time_change_with_length(length));
									},
								}
							}),
							end_label: timed.then_some("End"),
							end: timed.then(|| rsx! {
								TimeChip {
									value: values.end.clone(),
									label: "End time",
									format: context.time_format,
									disabled: is_busy,
									on_change: move |value: String| {
										fields.write().end = value;
										submit(fields.peek().time_change());
									},
								}
							}),
						}
					}
					if !timed {
						Field { label: "Duration",
							Length {
								minutes: duration,
								longest: Some(i64::from(zenosyne_core::task_bulk::MAX_ESTIMATE_MINUTES)),
								disabled: is_busy,
								on_change: move |minutes: i64| apply.call(Change::Estimate(minutes as u32)),
							}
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

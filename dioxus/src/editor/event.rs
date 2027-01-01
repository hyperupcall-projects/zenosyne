//! The sheet of an event, habit or time block. Its fields wait for Save.

use super::*;

// ------------------------------------------------------------------ events

/// Calendar events, habits and time blocks.
#[component]
pub(super) fn EventEditor(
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
							NowButton {
								disabled: is_busy || assigned,
								on_change: move |value| draft.write().start_at(value),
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

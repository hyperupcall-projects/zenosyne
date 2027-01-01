//! The tasks in a time block, and putting more in it.

use super::*;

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
	let mut gap = use_signal(|| None::<crate::clock_rail::Gap>);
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
		crate::clock_rail::ClockRail {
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
	slot: Option<crate::clock_rail::Gap>,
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
	(stream, start, end): crate::clock_rail::Gap,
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
					div { class: "{title_class}", "{title}" {crate::unconfirmed_note(&task.event)} }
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

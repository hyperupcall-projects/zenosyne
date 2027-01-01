//! A night's sheet: when it starts and ends, and whether each is estimated.

use super::*;

// ------------------------------------------------------------------- sleep

/// A night has its planned times with independent confidence flags, and the
/// sleep actually recorded, from the timer or typed in.
#[component]
pub(super) fn SleepEditor(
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

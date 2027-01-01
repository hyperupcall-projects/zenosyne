//! The timed grid of a day: its events, time blocks and trips, the all-day chips
//! above them, and what can be done to each from there.

use super::*;

/// A page's timeline, whose place is kept while another page is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TimelinePane {
	/// The Agenda's.
	Day,
	/// The planner's.
	Plan,
}

/// Puts a timeline that just came into view back where it was left if `recall`
/// is set, and otherwise puts the current time in its middle. False if there
/// is no timeline yet.
pub(crate) async fn place_timeline(pane: TimelinePane, recall: bool) -> bool {
	let pane = match pane {
		TimelinePane::Day => "day",
		TimelinePane::Plan => "plan",
	};
	let script = include_str!("timeline_scroll.js");
	let script =
		format!("{script}\nreturn await window.__timelineScroll.place('{pane}', {recall});");
	matches!(document::eval(&script).join::<bool>().await, Ok(true))
}

/// Whether a calendar row offers the desktop's completion checkbox: a task, or
/// a habit occurrence. Deadline markers and hidden details stay plain.
pub(crate) fn shows_completion(event: &Event, search: &Search) -> bool {
	!search.hides_details(event)
		&& !calendar::deadline::is_marker(event)
		&& (event.is_task() || event.details.habit)
}

/// Says what the italics of an item that is not on Google yet show, to a screen
/// reader: nothing for any other. Goes right after the title.
pub(crate) fn unconfirmed_note(event: &Event) -> Element {
	match event.details.unconfirmed_note() {
		Some(note) => rsx! { span { class: "visually-hidden", ", {note}" } },
		None => rsx! {},
	}
}

/// An item's name as a label that hides its text: see [`unconfirmed_note`].
pub(crate) fn spoken_name(event: &Event, name: &str) -> String {
	match event.details.unconfirmed_note() {
		Some(note) => format!("{name}, {note}"),
		None => name.to_owned(),
	}
}

/// The ring that ticks off one task or habit, on the left of its row, as on the
/// Tasks page. It takes `--ring-color` from the row, or the color of an event.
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
	let priority = tb::metadata(&event).priority.map(tb::Priority::key);
	let changes = try_use_context::<calendar_data::Changes>();
	let saved = event.clone();
	rsx! {
		button {
			class: if words { "timeline-primary task-primary" } else { "event-check" },
			r#type: "button",
			"data-priority": priority.filter(|_| !words),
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

/// An all-day event, on the day and multi-day views: a full-width bar in the
/// event's own color, or for a task or habit, a row as on the Tasks page.
pub(crate) fn all_day_chip(
	event: &Event,
	style: String,
	search: &Search,
	selected: bool,
	on_open: EventHandler<Event>,
) -> Element {
	let opened = event.clone();
	let completable = shows_completion(event, search);
	let mut title = day::display_title(event, search);
	if event.completed && !completable && !search.hides_details(event) {
		title = format!("✓ {title}");
	}
	let (invitation, replying) = calendar_data::reply_look(event);
	let sending = event.details.sending || replying;
	let chip_class = if invitation && !search.hides_details(event) {
		"all-day-chip invitation"
	} else {
		"all-day-chip"
	};
	rsx! {
		if completable {
			div {
				class: "all-day-chip all-day-task",
				"data-sending": sending,
				"data-unsynced": event.details.unsynced,
				"data-event-selected": selected,
				style: "{style}",
				title: "{title}",
				{completion_control(event)}
				button {
					class: "event-open",
					r#type: "button",
					disabled: sending,
					onclick: move |_| on_open.call(opened.clone()),
					"{title}"
					{unconfirmed_note(event)}
				}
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
				onclick: move |_| on_open.call(opened.clone()),
				"{title}"
				{unconfirmed_note(event)}
			}
		}
	}
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn timeline(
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
							{all_day_chip(
								event,
								event_palette.style(day::display_color(event, settings, &model.calendars, search)),
								search,
								editing.with(|open| open.as_ref().is_some_and(|open| open.id == event.id)),
								EventHandler::new(move |event| { let mut editing = editing; editing.set(Some(event)); }),
							)}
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

pub(crate) fn day_heading(date: NaiveDate) -> String {
	date.format("%a %b %-d").to_string()
}

pub(crate) fn day_strip_date(date: NaiveDate, today: NaiveDate) -> Element {
	rsx! {
		span {
			class: "day-strip-date",
			aria_current: (date == today).then_some("date"),
			"{day_heading(date)}"
		}
	}
}

/// The time written on an event: a sleep block says when to go to bed and rise.
pub(crate) fn event_when(event: &Event, time_format: TimeFormat) -> String {
	if event.details.sleep.is_some() {
		calendar::sleep::time_label(event, time_format)
	} else {
		time_format::event(event, time_format)
	}
}

/// The title an event shows: its own, unless details are hidden.
pub(crate) fn shown_title(timed: &TimedEvent, search: &Search) -> String {
	if search.hides_details(&timed.event) {
		calendar::search::PRIVATE_TITLE.to_owned()
	} else {
		timed.title.clone()
	}
}

/// An event's glyph, title, time and icons. `width` is how wide the event is
/// drawn, when that is known, so the time can follow a title on its line.
pub(crate) fn event_label(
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

/// The Start sleep or Finish sleep button nights offer on the grid.
#[derive(Clone, Copy)]
pub(crate) struct SleepTimer {
	/// A press is being saved, so the buttons wait.
	pub(crate) busy: bool,
	pub(crate) press: Callback<Event>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn timed_event_view(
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
	let rail_name = rail.then(|| spoken_name(&event, &display_title));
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
	// A task has its ring on the left instead of a button on the right.
	let (class, primary_width) = if kind.is_task() {
		(format!("{class} timeline-task"), 0.0)
	} else {
		(class, kind.primary_width())
	};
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
				{unconfirmed_note(&event)}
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
		if kind.is_task() {
			EventCheck { key: "{event.id}:{event.completed}", event: event.clone(), shared_state: (checked, saving) }
		}
		div { class: "timeline-controls",
			if let Some(label) = kind.primary().filter(|_| !kind.is_task()) {
				div { class: "timeline-action-primary",
					button { class: "timeline-primary", r#type: "button", disabled: disabled || primary_busy,
						onclick: move |click| { click.stop_propagation(); on_primary.call(()); },
						if kind.shows_check() {
							{timeline_action_glyph(CHECK_PATH)}
						}
						"{label}"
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

pub(crate) fn status_icon(status: tb::TaskStatus) -> &'static str {
	match status {
		tb::TaskStatus::Active => "○",
		tb::TaskStatus::Completed => "✓",
		tb::TaskStatus::Ignored => "⊘",
	}
}

/// A trip's box, with its words only when it is tall enough for them.
pub(crate) fn placed_travel_view(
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

//! Phone calendar: a date picker above day grids, a month, or a schedule list.
use crate::back::Back;
use chrono::{Datelike, Duration, Months, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::calendar::date_button::DateButton;
use zenosyne_core::calendar::first_day::FirstDayOfWeek;
use zenosyne_core::calendar::search::Search;
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::calendar::{self, Event, Snapshot};
use zenosyne_core::config::{CalendarSettings, Config};

use crate::{HOUR_HEIGHT, day, plan::PlanView};

pub(crate) fn schedule_dates(
	view: PlanView,
	anchor: NaiveDate,
	count: u8,
	first: FirstDayOfWeek,
) -> Vec<NaiveDate> {
	match view {
		PlanView::Month => calendar::month_grid(anchor, first),
		PlanView::Schedule => calendar::schedule::dates(anchor),
		PlanView::MultiDay => (0..count)
			.map(|offset| anchor + Duration::days(i64::from(offset)))
			.collect(),
	}
}

/// What the planner shows: its anchor, how it is laid out, and its days.
pub(crate) type Period = (NaiveDate, PlanView, u8);

/// Where the arrows go from `anchor`: a day or a month.
fn step(period: PlanView, anchor: NaiveDate, forward: bool) -> NaiveDate {
	match period {
		PlanView::MultiDay => anchor + Duration::days(if forward { 1 } else { -1 }),
		PlanView::Month | PlanView::Schedule => {
			let month = Months::new(1);
			let moved = if forward {
				anchor.checked_add_months(month)
			} else {
				anchor.checked_sub_months(month)
			};
			moved.unwrap_or(anchor)
		}
	}
}

/// The arrows' names, which say how far they go.
fn step_labels(period: PlanView) -> (&'static str, &'static str) {
	match period {
		PlanView::MultiDay => ("Previous day", "Next day"),
		PlanView::Month | PlanView::Schedule => ("Previous month", "Next month"),
	}
}

#[component]
pub fn Planner(
	config: Signal<Config>,
	zoom: Signal<f32>,
	settings: CalendarSettings,
	mut view: Signal<PlanView>,
	mut count: Signal<u8>,
	mut anchor: Signal<NaiveDate>,
	/// The period whose timeline has been put in place, kept while another
	/// page is open so coming back leaves it there.
	mut scrolled_for: Signal<Option<Period>>,
	today: NaiveDate,
	mut revision: Signal<u32>,
	time_format: TimeFormat,
	search: Search,
	header_actions: Element,
	on_day: EventHandler<NaiveDate>,
	on_open: EventHandler<Event>,
	on_block: EventHandler<Event>,
) -> Element {
	let crate::habits::EventNames(names) = use_context();
	let notes_store = try_use_context::<crate::notes::NotesStore>();
	let mut expanded = use_signal(|| false);
	// Whether the day shown was opened from the month, which Back returns to.
	let mut from_month = use_signal(|| false);
	use_effect(move || {
		if view() != PlanView::MultiDay && *from_month.peek() {
			from_month.set(false);
		}
	});
	let month_open = use_signal(|| false);
	let month_shown = use_signal(|| calendar::first_of_month(*anchor.peek()));
	// Fewer columns can remove the one holding a range being chosen.
	let draft = try_use_context::<crate::calendar_gestures::DraftRange>();
	use_effect(move || {
		count();
		if let Some(crate::calendar_gestures::DraftRange(mut draft)) = draft {
			draft.set(None);
		}
	});
	let selected = anchor();
	let period = view();
	let days_count = count();
	let full_month = period == PlanView::Month;
	let agenda_mode = period == PlanView::Schedule;
	let first = settings.first_day_of_week;
	let dates = schedule_dates(period, selected, days_count, first);
	let previous = step(period, selected, false);
	let next = step(period, selected, true);
	let previous_dates = if full_month {
		calendar::month_grid(previous, first)
	} else {
		vec![previous]
	};
	let next_dates = if full_month {
		calendar::month_grid(next, first)
	} else {
		vec![selected + Duration::days(i64::from(days_count))]
	};
	let mut swipe_dates = Vec::new();
	if !agenda_mode {
		swipe_dates.extend(&previous_dates);
		swipe_dates.extend(&dates);
		swipe_dates.extend(&next_dates);
		swipe_dates.sort_unstable();
		swipe_dates.dedup();
	}
	let swipe_cache =
		crate::calendar_data::use_swipe_cache(swipe_dates, settings.day_start_hour(), revision);
	let (loaded, disk_view) =
		crate::calendar_data::use_calendar(dates.clone(), settings.clone(), revision, true);
	// Keep Add and event sheets on the planner's selected date.
	use_effect(move || {
		on_day.call(anchor());
	});
	// Scroll a newly displayed schedule once, leaving later refreshes alone.
	// One coming back after another page or the month goes where it was left.
	use_effect(move || {
		let key = (anchor(), view(), count());
		if matches!(key.1, PlanView::Month | PlanView::Schedule) {
			return;
		}
		let ready = loaded.read().as_ref().is_some_and(|result| {
			result
				.as_ref()
				.is_ok_and(|(dates, _)| dates.first() == Some(&key.0))
		});
		let recall = scrolled_for() == Some(key);
		if recall || ready {
			spawn(async move {
				if crate::place_timeline(crate::TimelinePane::Plan, recall).await && !recall {
					scrolled_for.set(Some(key));
				}
			});
		}
	});
	let (back_label, forward_label) = step_labels(period);
	let raw_snapshot = use_memo(use_reactive!(|dates| loaded
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().ok())
		.filter(|(wanted, _)| *wanted == dates)
		.map(|(_, snapshot)| snapshot.clone())
		.or_else(|| {
			disk_view
				.read()
				.as_ref()
				.filter(|(wanted, _)| *wanted == dates)
				.map(|(_, snapshot)| snapshot.clone())
		})
		.or_else(|| {
			let mut snapshot = crate::calendar_data::swipe_snapshot(
				swipe_cache.read().as_ref()?.as_ref(),
				&dates,
			)?
			.clone();
			snapshot.day = dates[0];
			Some(snapshot)
		})));
	// Cached grids remain interactive while refreshing or offline. Keep the
	// complete snapshot for edits, before narrowing what is drawn to a search.
	let snapshot = use_memo(use_reactive!(|search, settings| {
		raw_snapshot.read().as_ref().map(|snapshot| {
			let mut snapshot = snapshot.clone();
			let names = names.read();
			for event in &mut snapshot.events {
				names.name_event(event);
			}
			day::filter_snapshot(&snapshot, &search, &settings)
		})
	}));
	let filtered_cache = use_memo(use_reactive!(|search, settings| {
		swipe_cache
			.read()
			.as_ref()?
			.as_ref()
			.map(|(dates, snapshot)| {
				let mut snapshot = snapshot.clone();
				let names = names.read();
				for event in &mut snapshot.events {
					names.name_event(event);
				}
				(
					dates.clone(),
					day::filter_snapshot(&snapshot, &search, &settings),
				)
			})
	}));
	let error = loaded
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().err())
		.and_then(crate::calendar_data::LoadError::shown);
	let month_rows = use_memo(use_reactive!(|dates, settings, full_month| {
		snapshot
			.read()
			.as_ref()
			.filter(|_| full_month)
			.map(|snapshot| day::month_previews(snapshot, &dates, &settings))
			.unwrap_or_default()
	}));
	let agenda_days = use_memo(use_reactive!(|dates, settings, agenda_mode| {
		snapshot
			.read()
			.as_ref()
			.filter(|_| agenda_mode)
			.map(|snapshot| day::schedule_agenda(snapshot, &dates, &settings))
			.unwrap_or_default()
	}));
	let snapshot = snapshot.read();
	let month_rows = month_rows.read();
	let preview = filtered_cache.read();
	let preview_for =
		|dates: &[NaiveDate]| crate::calendar_data::swipe_snapshot(preview.as_ref(), dates);
	let swipe_key = format!("{period:?}/{days_count}/{selected}");
	let edit_context = (period == PlanView::MultiDay)
		.then(|| {
			raw_snapshot
				.read()
				.as_ref()
				.map(|snapshot| day::EditContext::new(&config.read(), snapshot))
		})
		.flatten();

	// The notes connected to events, for the icons on their blocks.
	let notes_read = notes_store.as_ref().map(|store| store.library.read());
	let no_notes = zenosyne_core::notes::Library::default();
	let notes_library = notes_read.as_deref().unwrap_or(&no_notes);
	rsx! {
		section { class: if full_month { "mobile-planner month-mode" } else { "mobile-planner" }, aria_label: "Planning calendar",
			div { class: "day-header",
				div { class: "day-controls compact-controls planner-controls",
					if full_month || agenda_mode {
						button {
							class: "btn date-button planner-heading",
							aria_label: if agenda_mode { "Jump to date" } else { "Show full month" },
							aria_expanded: agenda_mode.then(|| expanded().to_string()),
							onclick: move |_| { if agenda_mode { expanded.set(!expanded()); } else { view.set(PlanView::Month); } },
							style: crate::date_button_width(DateButton::Month),
							{DateButton::Month.label(selected, selected)}
						}
					} else {
						{crate::month_picker(
							DateButton::Day.label(selected, selected),
							selected,
							dates.clone(),
							dates.contains(&today),
							today,
							settings.first_day_of_week,
							month_open,
							month_shown,
							crate::Pick::Anchor(anchor),
						)}
					}
					div { class: "step-group", role: "group", aria_label: "Move through the calendar",
						button { class: "btn step", aria_label: "{back_label}", title: "{back_label}",
							onclick: move |_| anchor.set(step(period, anchor(), false)),
							{crate::step_icon(crate::Step::Back)}
						}
						button { class: "btn step", aria_label: "Today", title: "Today",
							onclick: move |_| anchor.set(today),
							{crate::step_icon(crate::Step::Today)}
						}
						button { class: "btn step", aria_label: "{forward_label}", title: "{forward_label}",
							onclick: move |_| anchor.set(step(period, anchor(), true)),
							{crate::step_icon(crate::Step::Forward)}
						}
					}
					{header_actions}
					if period == PlanView::MultiDay {
						select {
							class: "btn planner-days-select",
							aria_label: "Days to show",
							onchange: move |event: FormEvent| {
								if let Ok(number) = event.value().parse::<u8>()
									&& matches!(number, 1..=3)
								{
									count.set(number);
								}
							},
							option { value: "1", selected: days_count == 1, "1 day" }
							option { value: "2", selected: days_count == 2, "2 days" }
							option { value: "3", selected: days_count == 3, "3 days" }
						}
					}
				}
			}
			if period == PlanView::MultiDay && from_month() {
				Back { undo: move |()| view.set(PlanView::Month) }
			}
			if agenda_mode && expanded() {
				Back { undo: move |()| expanded.set(false) }
			}
			if full_month || (agenda_mode && expanded()) {
				div { class: "planner-weekdays",
					for weekday in first.short_labels() {
						span { key: "{weekday}", "{weekday}" }
					}
				}
			}
			if full_month {
				{
					let month_preview = |date, dates: &[NaiveDate]| {
						let rows = preview_for(dates)
							.map(|snapshot| day::month_previews(snapshot, dates, &settings))
							.unwrap_or_default();
						month_grid(date, today, dates, &rows, &search, anchor, view, expanded, Some(from_month))
					};
					rsx! {
						crate::calendar_gestures::SwipePages {
							swipe_key: swipe_key.clone(),
							previous: month_preview(previous, &previous_dates),
							next: month_preview(next, &next_dates),
							{month_grid(selected, today, &dates, &month_rows, &search, anchor, view, expanded, Some(from_month))}
						}
					}
				}
			} else if agenda_mode && expanded() {
				{month_grid(selected, today, &calendar::month_grid(selected, first), &[], &search, anchor, view, expanded, None)}
			}
			if let Some(message) = error {
				div { class: "planner-message", role: "alert",
					p { "{message}" }
					button { class: "btn", onclick: move |_| revision.set(revision() + 1), "Try again" }
				}
			} else if snapshot.is_none() {
				p { class: "planner-message hint", role: "status", "Loading calendar…" }
			}
			if agenda_mode {
				if snapshot.is_some() {
					ScheduleList { days: agenda_days, format: time_format, search: search.clone(), on_open, anchor }
				}
			}
			if !agenda_mode {
				crate::calendar_gestures::Gestures {
					context: edit_context,
					zoom,
					on_saved: move |_| revision.set(revision() + 1),
					on_swipe: move |swipe: crate::calendar_gestures::Swipe| {
						if swipe.swipe_key != format!("{:?}/{}/{}", *view.peek(), *count.peek(), *anchor.peek()) {
							return;
						}
						let date = if swipe.forward { next } else { previous };
						if period == PlanView::MultiDay {
							scrolled_for.set(Some((date, period, days_count)));
						}
						anchor.set(date);
					},
				}
			}
			if !full_month && !agenda_mode {
				if let Some(snapshot) = snapshot.as_ref() {
					{schedule_grid(snapshot, &dates, &settings, &crate::style::EventPalette::new(&config.read().appearance), crate::Marks { notes: notes_library, habits: &names.read(), travel: &config.read().travel }, time_format, zoom(), days_count, on_open, on_block, (!search.is_modified()).then(|| config.read().clone()).as_ref(), &search, Some(SwipeColumns {
						key: &swipe_key,
						neighbors: [(previous_dates[0], preview_for(&previous_dates)), (next_dates[0], preview_for(&next_dates))],
					}))}
				}
			}

		}
	}
}

#[allow(clippy::too_many_arguments)]
fn month_grid(
	selected: NaiveDate,
	today: NaiveDate,
	dates: &[NaiveDate],
	month_rows: &[(NaiveDate, day::MonthPreview)],
	search: &Search,
	mut anchor: Signal<NaiveDate>,
	mut view: Signal<PlanView>,
	mut expanded: Signal<bool>,
	// The whole month as a page, and what to tell once a day is opened from it.
	mut from_month: Option<Signal<bool>>,
) -> Element {
	let full_month = from_month.is_some();
	rsx! {
		div { class: if full_month { "planner-dates full-month" } else { "planner-dates" },
			for &date in dates {
				{
					let mut class = String::from("planner-date");
					if date.month() != selected.month() { class.push_str(" outside"); }
					if date == today { class.push_str(" today"); }
					if date == selected { class.push_str(" selected"); }
					let preview = month_rows.iter().find(|(day, _)| *day == date).map(|(_, preview)| preview);
					rsx! {
						button {
							key: "{date}", class: "{class}",
							aria_label: date.format("%A, %B %-d, %Y").to_string(),
							aria_pressed: (date == selected).to_string(),
							aria_current: if date == today { "date" } else { "false" },
							onclick: move |_| {
								anchor.set(date);
								if let Some(from_month) = &mut from_month {
									view.set(PlanView::MultiDay);
									from_month.set(true);
								} else {
									expanded.set(false);
								}
							},
							span { class: "planner-number", "{date.day()}" }
							if full_month {
								for row in preview.into_iter().flat_map(|preview| &preview.rows) {
									{
										let color = if search.hides_details(&row.event) { calendar::search::PRIVATE_COLOR } else { row.color };
										rsx! { span { class: "month-preview", style: "border-left-color: {crate::css_color(color)};", "{day::display_title(&row.event, &search)}" } }
									}
								}
								if let Some(preview) = preview.filter(|preview| preview.total > 2) { span { class: "month-more", "+{preview.total - 2} more" } }
							}
						}
					}
				}
			}
		}
	}
}

struct SwipeColumns<'a> {
	key: &'a str,
	neighbors: [(NaiveDate, Option<&'a Snapshot>); 2],
}

#[allow(clippy::too_many_arguments)]
fn schedule_grid(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
	event_palette: &crate::style::EventPalette,
	marks: crate::Marks,
	time_format: TimeFormat,
	zoom: f32,
	count: u8,
	on_open: EventHandler<Event>,
	on_block: EventHandler<Event>,
	travel_config: Option<&Config>,
	search: &Search,
	swipe: Option<SwipeColumns<'_>>,
) -> Element {
	let mut columns = dates
		.iter()
		.map(|&date| (date, Some(snapshot), false))
		.collect::<Vec<_>>();
	if let Some(swipe) = &swipe {
		let [(previous, before), (next, after)] = swipe.neighbors;
		columns.insert(0, (previous, before, true));
		columns.push((next, after, true));
	}
	let models: Vec<_> = columns
		.into_iter()
		.map(|(date, source, preview)| {
			let mut model_data = source.unwrap_or(snapshot).clone();
			model_data.day = date;
			if source.is_none() {
				model_data.events.clear();
			}
			(day::build_model(&model_data, settings), preview)
		})
		.collect();
	// Each day's trips, and the corners where its events and trips meet.
	let days: Vec<_> = models
		.iter()
		.map(|(model, preview)| {
			let trips = travel_config
				.map_or_else(Vec::new, |config| day::travel_boxes(model, &config.travel));
			let arranged =
				crate::day_layout::arrange(&model.timed, &trips, HOUR_HEIGHT * zoom / 60.0, None);
			(model, *preview, trips, arranged)
		})
		.collect();
	let height = crate::scaled_px(24.0 * HOUR_HEIGHT);
	let hour_start = settings.day_start_hour();
	let today = day::today(settings);
	rsx! {
		div { class: "planner-schedule", "data-days": "{count}", "data-calendar-swipe": swipe.as_ref().map(|swipe| swipe.key), style: "--planner-days:{count};",
			div { class: "planner-column-heads", style: "grid-template-columns:var(--planner-gutter, var(--gutter)) minmax(0, 1fr);",
				div { class: "planner-strip-gutter",
					div { class: "day-strip-gutter", aria_hidden: "true" }
					span { class: "day-strip-label", "All day" }
				}
				div { class: "planner-swipe-window",
					div { class: "planner-swipe-track",
						for (model, preview) in &models {
							div { key: "{model.day}", class: "planner-column-head", "data-swipe-preview": preview.then_some(""), inert: preview.then_some(true),
								{crate::day_strip_date(model.day, today)}
								div { class: "day-strip-items",
									for event in &model.all_day {
										{
											let opened = event.clone();
											let color = day::display_color(event, settings, &model.calendars, search);
											let style = event_palette.style(color);
											let title = day::display_title(event, search);
											let completable = crate::shows_completion(event, search);
											let (invitation, replying) = crate::calendar_data::reply_look(event);
											let sending = event.details.sending || replying;
											let chip_class = if invitation && !search.hides_details(event) { "all-day-chip invitation" } else { "all-day-chip" };
											let task = event.clone();
											let open_task = opened.clone();
											rsx! {
												if completable {
													div { class: "all-day-chip has-check", "data-sending": sending, "data-unsynced": event.details.unsynced, style: "{style}",
														button { class: "event-open", r#type: "button", disabled: sending,
															onclick: move |_| on_open.call(open_task.clone()), "{title}"
														}
														{crate::completion_control(&task)}
													}
												} else {
													button { class: chip_class, "data-sending": sending, "data-unsynced": event.details.unsynced, disabled: sending, style: "{style}",
														onclick: move |_| on_open.call(opened.clone()), "{title}"
													}
												}
											}
										}
									}
								}
							}
						}
					}
				}
			}
			div { class: "timeline-scroll",
				div { class: "timeline planner-timeline", style: "height:{height};grid-template-columns:var(--planner-gutter, var(--gutter)) minmax(0, 1fr);",
					div { class: "planner-hour-columns",
						div { class: "gutter",
							for row in 0..24u32 {
								span { class: "hour-label", style: "top:calc({crate::scaled_px(row as f32 * HOUR_HEIGHT)} + 2px);",
									"{time_format::hour(day::hour_at(hour_start, row), time_format)}"
								}
							}
						}
						if let Some(&day) = dates.first() {
							crate::app::timekeeping::Gutter { day, hour_start, format: time_format }
						}
					}
					div { class: "planner-swipe-window",
						div { class: "planner-swipe-track",
							for (model, preview, trips, arranged) in &days {
								div { key: "{model.day}", class: "grid planner-day-grid", aria_label: model.day.to_string(),
									"data-swipe-preview": preview.then_some(""), inert: preview.then_some(true),
									"data-calendar-day": model.day.to_string(),
									"data-hour-start": model.hour_start,
									"data-clock": crate::calendar_gestures::clock_attr(time_format),
									for row in 1..48 {
										div { class: if row % 2 == 0 { "hour-line" } else { "hour-line half-hour" }, style: "top:{crate::scaled_px(row as f32 * HOUR_HEIGHT / 2.0)};" }
									}
									crate::alarms::AlarmLines { day: model.day, hour_start: model.hour_start }
									for ((timed, placed), joined) in model.timed.iter().zip(&arranged.events).zip(&arranged.event_joins) {
										{
											let opened = timed.event.clone();
											let execute = timed.event.clone();
											let plan = timed.event.clone();
											let kind = crate::day_layout::EventKind::of(timed, search);
											let marked = marks.of(&timed.event, settings, search);
											let (invitation, replying) = crate::calendar_data::reply_look(&timed.event);
											let class = if invitation && !search.hides_details(&timed.event) {
												"grid-event timeline-block invitation"
											} else { "grid-event timeline-block" };
											rsx! {
												crate::TimedGridBlock {
													key: "{timed.event.id}",
													event: timed.event.clone(), kind: kind.actions(),
													class: class.to_string(),
													tooltip: format!("{}\n{}", day::display_title(&timed.event, search), crate::event_when(&timed.event, time_format)),
													style: crate::placed_style(timed, *placed, *joined, search, event_palette),
													sending: timed.event.details.sending || replying,
													stacked: placed.inset > 0.0, rail: timed.rail,
													start_min: timed.scheduled_start_min, end_min: timed.scheduled_end_min,
													label: crate::event_label(timed, crate::event_height(timed, zoom), None, time_format, search, &marked),
													on_edit: move |_| on_open.call(opened.clone()),
													on_primary: move |_| {
														if kind == crate::day_layout::EventKind::Night { on_open.call(execute.clone()); }
														else { on_block.call(execute.clone()); }
													},
													on_plan: move |_| on_block.call(plan.clone()),
												}
											}
										}
									}

									for ((trip, placed), joined) in trips.iter().zip(&arranged.trips).zip(&arranged.trip_joins) {
										{crate::placed_travel_view(trip, *placed, *joined, zoom, settings.travel_color())}
									}
									if let Some(minutes) = model.now_min {
										div { id: (!preview).then_some("now-line"), class: "now-line", style: "top:{crate::scaled_px(minutes as f32 * HOUR_HEIGHT / 60.0)};", span { class: "now-dot" } }
									}
									if model.day == dates[0] {
										div { id: "timeline-anchor", class: "anchor", style: "top:{crate::scaled_px(8.0 * HOUR_HEIGHT)};" }
									}
									crate::alarms::AlarmMarks { day: model.day, hour_start: model.hour_start, time_format }
									if !preview {
										crate::alarms::AlarmNeedle { day: model.day, hour_start: model.hour_start, time_format }
									}
								}
							}
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	fn date(year: i32, month: u32, day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(year, month, day).unwrap()
	}

	fn preview<const MODE: usize>() -> Element {
		use_context_provider(crate::calendar_data::Loader::default);
		let names = use_signal(zenosyne_core::habits::Library::default);
		use_context_provider(|| crate::habits::EventNames(names));
		let changes = use_signal(|| 0);
		use_context_provider(|| crate::calendar_data::Changes(changes));
		let outage = use_signal(zenosyne_core::outage::Outage::default);
		use_context_provider(|| crate::calendar_data::GoogleOutage(outage));
		let day = date(2026, 11, 8);
		let view = use_signal(|| PlanView::ALL[MODE]);
		let anchor = use_signal(move || day);
		let revision = use_signal(|| 0);
		let zoom = use_signal(|| 1.0f32);
		let config = use_signal(Config::default);
		let count = use_signal(|| 3);
		let scrolled_for = use_signal(|| None);
		rsx! { Planner {
			config, zoom, settings: CalendarSettings::default(), view, count, anchor, scrolled_for, today: day,
			revision, time_format: TimeFormat::TwelveHour, search: Search::default(),
			header_actions: rsx! {
				button { class: "btn", "View" }
				div { class: "month-anchor", button { class: "btn", "Actions" } }
			},
			on_day: |_| {}, on_open: |_| {}, on_block: |_| {},
		} }
	}

	#[test]
	fn calendar_controls_and_full_month_render_without_calendar_data() {
		for (mode, app) in [
			("multi", preview::<0> as fn() -> Element),
			("month", preview::<1>),
			("schedule", preview::<2>),
		] {
			let mut dom = VirtualDom::new(app);
			dom.rebuild_in_place();
			let html = dioxus_ssr::render(&dom);
			let toolbar = html
				.split_once("class=\"day-controls compact-controls planner-controls\">")
				.unwrap()
				.1;
			let actions = "</div><button class=\"btn\">View</button><div class=\"month-anchor\"><button class=\"btn\">Actions</button></div>";
			assert!(toolbar.contains(actions), "{mode}: {toolbar}");
			assert_eq!(html.matches("class=\"day-controls").count(), 1);
			if mode == "multi" {
				assert!(toolbar.contains("Sun, Nov 8"));
				assert!(toolbar.contains("Previous day"));
				assert!(toolbar.contains("Next day"));
			} else {
				assert!(html.contains("November 2026"));
				assert!(html.contains("Previous month"));
				assert!(html.contains("Next month"));
			}
			if mode == "month" {
				assert!(html.contains("Sunday, November 8, 2026"));
				assert!(html.contains("November 1, 2026"));
				assert!(html.contains("November 30, 2026"));
				assert!(!html.contains("Expand to month"));
			} else {
				assert!(!html.contains("planner-weekdays"));
				assert!(!html.contains("planner-dates"));
			}
			if mode == "multi" {
				assert!(html.contains("1 day"));
				assert!(html.contains("2 days"));
				assert!(html.contains("3 days"));
				assert!(!html.contains("Expand month"));
				assert!(!html.contains(">Month<"));
			}
			if mode == "schedule" {
				assert!(html.contains("aria-label=\"Jump to date\""));
			}
			if let Ok(directory) = std::env::var("ZENOSYNE_PLANNER_PREVIEW_DIR") {
				let day = date(2026, 11, 8);
				let snapshot = Snapshot {
					revision: 0,
					calendars: vec![],
					events: vec![],
					day,
					fetched_at: zenosyne_core::clock::now(),
					notice: None,
				};
				let settings = CalendarSettings::default();
				let dates = schedule_dates(PlanView::MultiDay, day, 3, settings.first_day_of_week);
				let mut grid_dom =
					VirtualDom::new_with_props(grid_preview, (snapshot, dates, settings));
				grid_dom.rebuild_in_place();
				let grid = dioxus_ssr::render(&grid_dom);
				let html = if mode == "multi" {
					html.replace("</section>", &format!("{grid}</section>"))
				} else {
					html
				};
				let page = format!(
					"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><div class=\"app\">{html}</div>",
					crate::style::preview_css()
				);
				std::fs::write(format!("{directory}/{mode}.html"), page).unwrap();
			}
		}
	}

	#[test]
	fn clock_state_changes_only_at_an_event_boundary_or_midnight() {
		let mut snapshot = calendar::sample_snapshot();
		snapshot.events.truncate(1);
		let event = &mut snapshot.events[0];
		event.all_day = false;
		event.start = calendar::at_clock(snapshot.day, 10, 0);
		event.end = calendar::at_clock(snapshot.day, 11, 0);
		let rows = vec![day::AgendaRow {
			event: event.clone(),
			time: String::new(),
			color: event.color,
		}];
		let now = calendar::at_clock(snapshot.day, 9, 0);
		assert!(
			schedule_time(snapshot.day, &rows, now)
				== schedule_time(snapshot.day, &rows, now + Duration::seconds(30))
		);
		assert!(
			schedule_time(snapshot.day, &rows, now)
				!= schedule_time(snapshot.day, &rows, event.start)
		);
		assert!(
			schedule_time(snapshot.day, &rows, event.start)
				!= schedule_time(snapshot.day, &rows, event.end)
		);
		assert!(
			schedule_time(snapshot.day, &rows, event.end)
				!= schedule_time(snapshot.day, &rows, now + Duration::days(1))
		);
	}

	#[derive(Props, Clone, PartialEq)]
	struct ClockHarnessProps {
		clock: std::rc::Rc<std::cell::Cell<Option<Signal<chrono::DateTime<chrono::Local>>>>>,
	}

	fn clock_harness(props: ClockHarnessProps) -> Element {
		let date = date(2026, 11, 8);
		let clock = use_signal(move || calendar::at_clock(date, 9, 0));
		props.clock.set(Some(clock));
		let anchor = use_signal(move || date);
		let rows = use_hook(move || {
			let mut event = calendar::sample_snapshot().events.remove(0);
			event.title = "Clock test meeting".into();
			event.all_day = false;
			event.start = calendar::at_clock(date, 10, 0);
			event.end = calendar::at_clock(date, 11, 0);
			vec![day::AgendaRow {
				color: event.color,
				event,
				time: String::new(),
			}]
		});
		rsx! { ScheduleDay { date, rows, clock, format: TimeFormat::TwentyFourHour, search: Search::default(), on_open: |_| {}, anchor } }
	}

	#[test]
	fn schedule_day_keeps_rows_until_the_clock_crosses_their_boundary() {
		let clock = std::rc::Rc::new(std::cell::Cell::new(None));
		let mut dom = VirtualDom::new_with_props(
			clock_harness,
			ClockHarnessProps {
				clock: clock.clone(),
			},
		);
		dom.rebuild_in_place();
		let before = dioxus_ssr::render(&dom);
		assert!(before.contains("Clock test meeting"));
		assert!(!before.contains("schedule-row past"));
		let mut signal = clock.get().unwrap();
		dom.in_runtime(|| signal.set(signal() + Duration::seconds(30)));
		dom.render_immediate_to_vec();
		assert_eq!(dioxus_ssr::render(&dom), before);
		dom.in_runtime(|| signal.set(calendar::at_clock(date(2026, 11, 8), 11, 0)));
		dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains("schedule-row past"));
	}

	fn grid_preview(
		(snapshot, dates, settings): (Snapshot, Vec<NaiveDate>, CalendarSettings),
	) -> Element {
		schedule_grid(
			&snapshot,
			&dates,
			&settings,
			&crate::style::EventPalette::default(),
			crate::Marks {
				notes: &Default::default(),
				habits: &Default::default(),
				travel: &Default::default(),
			},
			TimeFormat::TwelveHour,
			1.0,
			dates.len() as u8,
			EventHandler::new(|_| {}),
			EventHandler::new(|_| {}),
			None,
			&Search::default(),
			None,
		)
	}

	#[test]
	fn shared_grid_places_events_in_their_own_days_and_clips_overnight_events() {
		use chrono::{Local, TimeZone};
		let first = date(2026, 11, 8);
		let at = |day: NaiveDate, hour| {
			Local
				.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
				.single()
				.unwrap()
		};
		let event = |title: &str, start, end, all_day| Event {
			all_day,
			..Event::new(title, "work", title, start, end)
		};
		let second = first + Duration::days(1);
		let third = second + Duration::days(1);
		let all_day_task = Event {
			id: "task:notes".into(),
			..event("Write notes", at(second, 0), at(third, 0), true)
		};
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![calendar::Calendar {
				id: "work".into(),
				name: "Work".into(),
				color: calendar::colors::DEFAULT_EVENT,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			}],
			events: vec![
				event("Sunday meeting", at(first, 9), at(first, 10), false),
				event("Monday meeting", at(second, 9), at(second, 10), false),
				event("Overnight", at(first, 23), at(second, 1), false),
				event("Sunday holiday", at(first, 0), at(second, 0), true),
				event("Monday holiday", at(second, 0), at(third, 0), true),
				event("Two-day holiday", at(first, 0), at(third, 0), true),
				event(
					"Tuesday holiday",
					at(third, 0),
					at(third + Duration::days(1), 0),
					true,
				),
				all_day_task,
			],
			day: first,
			fetched_at: at(first, 12),
			notice: None,
		};
		let mut dom = VirtualDom::new_with_props(
			grid_preview,
			(
				snapshot,
				vec![first, second, third],
				CalendarSettings::default(),
			),
		);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let heads = html
			.split("class=\"planner-column-head\"")
			.skip(1)
			.collect::<Vec<_>>();
		assert_eq!(heads.len(), 3);
		for (head, label) in heads.iter().zip(["Sun Nov 8", "Mon Nov 9", "Tue Nov 10"]) {
			assert!(head.contains(&format!(">{label}</span>")));
		}
		for (head, expected, absent) in [
			(
				heads[0],
				vec!["Sunday holiday", "Two-day holiday"],
				vec!["Monday holiday", "Tuesday holiday", "Write notes"],
			),
			(
				heads[1],
				vec!["Monday holiday", "Two-day holiday", "Write notes"],
				vec!["Sunday holiday", "Tuesday holiday"],
			),
			(
				heads[2].split("class=\"timeline-scroll\"").next().unwrap(),
				vec!["Tuesday holiday"],
				vec![
					"Sunday holiday",
					"Monday holiday",
					"Two-day holiday",
					"Write notes",
				],
			),
		] {
			for title in expected {
				assert!(head.contains(title), "{title} missing from its column");
			}
			for title in absent {
				assert!(!head.contains(title), "{title} repeated in another column");
			}
		}
		assert!(heads[1].contains("aria-label=\"Mark complete\""));
		assert_eq!(html.matches("class=\"gutter\"").count(), 1);
		let sunday = html
			.split("aria-label=\"2026-11-08\"")
			.nth(1)
			.unwrap()
			.split("aria-label=\"2026-11-09\"")
			.next()
			.unwrap();
		let monday = html
			.split("aria-label=\"2026-11-09\"")
			.nth(1)
			.unwrap()
			.split("aria-label=\"2026-11-10\"")
			.next()
			.unwrap();
		let tuesday = html.split("aria-label=\"2026-11-10\"").nth(1).unwrap();
		assert!(sunday.contains("Sunday meeting") && sunday.contains("Overnight"));
		assert!(!sunday.contains("Monday meeting"));
		assert!(monday.contains("Monday meeting") && monday.contains("Overnight"));
		assert!(!monday.contains("Sunday meeting") && !monday.contains("Write notes"));
		assert!(!tuesday.contains("meeting") && !tuesday.contains("Overnight"));
	}

	#[test]
	fn a_long_event_repeats_its_vertical_title_only_on_substantial_days() {
		use chrono::{Local, TimeZone};
		let first = date(2026, 2, 10);
		let second = first.succ_opt().unwrap();
		let third = second.succ_opt().unwrap();
		let at = |day: NaiveDate, hour| {
			Local
				.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
				.single()
				.unwrap()
		};
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![],
			events: vec![
				Event::new(
					"retreat",
					"work",
					"Forest retreat",
					at(first, 15),
					at(third, 3),
				),
				Event::new("meeting", "work", "Stand-up", at(second, 9), at(second, 10)),
			],
			day: first,
			fetched_at: at(first, 12),
			notice: None,
		};
		let mut dom = VirtualDom::new_with_props(
			grid_preview,
			(
				snapshot,
				vec![first, second, third],
				CalendarSettings::default(),
			),
		);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let events: Vec<_> = html
			.split("class=\"grid-event timeline-block\"")
			.skip(1)
			.collect();
		let is_rail = |event: &str| {
			event
				.split('>')
				.next()
				.unwrap()
				.contains("data-event-rail=\"true\"")
		};
		let retreats: Vec<_> = events
			.iter()
			.filter(|event| {
				event
					.split('>')
					.next()
					.unwrap()
					.contains("data-calendar-event=\"retreat\"")
			})
			.collect();
		assert_eq!(retreats.len(), 3, "{html}");
		for slice in &retreats[..2] {
			assert!(is_rail(slice));
			assert!(slice.contains("aria-label=\"Forest retreat\""));
			assert!(
				slice
					.matches("aria-hidden=\"true\">Forest retreat</span>")
					.count()
					>= 2
			);
		}
		assert!(!is_rail(retreats[2]));
		assert!(retreats[2].contains("class=\"event-title\""));
		let meeting = events
			.into_iter()
			.find(|event| {
				event
					.split('>')
					.next()
					.unwrap()
					.contains("data-calendar-event=\"meeting\"")
			})
			.unwrap();
		assert!(!is_rail(meeting));
		assert!(meeting.contains("left:calc(0.000000% + min(28px,"));
	}

	#[test]
	fn schedule_list_renders_all_day_first_with_overnight_rows_and_current_time() {
		fn app() -> Element {
			use chrono::{Local, TimeZone};
			let first = date(2026, 11, 8);
			let second = date(2026, 11, 9);
			let at = |day: NaiveDate, hour| {
				Local
					.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
					.single()
					.unwrap()
			};
			let event = |title: &str, start, end, all_day| Event {
				all_day,
				..Event::new(title, "work", title, start, end)
			};
			let snapshot = Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![
					event("Evening work", at(first, 18), at(first, 19), false),
					event("All-day work", at(first, 0), at(second, 0), true),
					event("Morning work", at(first, 9), at(first, 10), false),
					event("Sleep", at(first, 22), at(second, 6), false),
				],
				day: first,
				fetched_at: at(first, 12),
				notice: None,
			};
			let anchor = use_signal(move || first);
			schedule_list(
				&snapshot,
				&[first, second],
				&CalendarSettings::default(),
				TimeFormat::TwentyFourHour,
				&Search::default(),
				at(first, 12),
				EventHandler::new(|_| {}),
				anchor,
			)
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.find("All-day work").unwrap() < html.find("Morning work").unwrap());
		assert!(html.find("Morning work").unwrap() < html.find("Current time").unwrap());
		assert!(html.find("Current time").unwrap() < html.find("Evening work").unwrap());
		assert!(html.contains("Sleep (Day 1/2)"));
		assert!(html.contains("Sleep (Day 2/2)"));
		assert!(html.contains("schedule-row past"));
		assert!(html.contains("22:00 – 06:00"));
	}

	#[test]
	fn multi_day_selection_continues_across_month_and_year() {
		let first = CalendarSettings::default().first_day_of_week;
		let anchor = date(2026, 12, 31);
		assert_eq!(
			schedule_dates(PlanView::MultiDay, anchor, 1, first),
			vec![anchor]
		);
		assert_eq!(
			schedule_dates(PlanView::MultiDay, anchor, 2, first),
			vec![anchor, date(2027, 1, 1)]
		);
		assert_eq!(
			schedule_dates(PlanView::MultiDay, anchor, 3, first),
			vec![anchor, date(2027, 1, 1), date(2027, 1, 2)]
		);
		let month = schedule_dates(PlanView::Month, anchor, 3, first);
		assert!(month.contains(&date(2026, 12, 1)));
		assert!(month.contains(&date(2026, 12, 31)));
	}
}

/// Only this small clock-dependent state changes while the user reads a
/// schedule. Unchanged days do not recreate their rows on a clock tick.
#[derive(Clone, PartialEq)]
struct ScheduleTime {
	today: bool,
	needle: Option<usize>,
	past: Vec<bool>,
}

fn schedule_time(
	date: NaiveDate,
	rows: &[day::AgendaRow],
	now: chrono::DateTime<chrono::Local>,
) -> ScheduleTime {
	let today = date == now.date_naive();
	ScheduleTime {
		today,
		needle: today.then(|| {
			rows.iter()
				.position(|row| !row.event.all_day && row.event.start > now)
				.unwrap_or(rows.len())
		}),
		past: rows
			.iter()
			.map(|row| !row.event.all_day && row.event.end <= now)
			.collect(),
	}
}

#[component]
fn ScheduleList(
	days: Memo<Vec<(NaiveDate, Vec<day::AgendaRow>)>>,
	format: TimeFormat,
	search: Search,
	on_open: EventHandler<Event>,
	anchor: Signal<NaiveDate>,
) -> Element {
	let mut clock = use_signal(chrono::Local::now);
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(30)).await;
			clock.set(chrono::Local::now());
		}
	});
	let days = days.read();
	rsx! {
		div { key: "{days.first().map(|(date, _)| date):?}", class: "schedule-list", aria_label: "Schedule",
			for (date, rows) in days.iter() {
				ScheduleDay { key: "{date}", date: *date, rows: rows.clone(), clock, format, search: search.clone(), on_open, anchor }
			}
		}
	}
}

#[component]
fn ScheduleDay(
	date: NaiveDate,
	rows: Vec<day::AgendaRow>,
	clock: Signal<chrono::DateTime<chrono::Local>>,
	format: TimeFormat,
	search: Search,
	on_open: EventHandler<Event>,
	anchor: Signal<NaiveDate>,
) -> Element {
	let time = use_memo(use_reactive!(|date, rows| schedule_time(
		date,
		&rows,
		clock()
	)));
	schedule_day(date, &rows, format, &search, &time.read(), on_open, anchor)
}

#[allow(clippy::too_many_arguments)]
fn schedule_day(
	date: NaiveDate,
	rows: &[day::AgendaRow],
	format: TimeFormat,
	search: &Search,
	time: &ScheduleTime,
	on_open: EventHandler<Event>,
	mut anchor: Signal<NaiveDate>,
) -> Element {
	let needle = time.needle;
	rsx! {
		section { key: "{date}", class: "schedule-day",
			button {
				class: if time.today { "schedule-date today" } else { "schedule-date" },
				aria_label: date.format("%A, %B %-d, %Y").to_string(),
				onclick: move |_| anchor.set(date),
				span { class: "schedule-day-number", {date.format("%-d").to_string()} }
				span { {date.format("%b, %a").to_string()} }
			}
			div { class: "schedule-rows",
				if rows.is_empty() { p { class: "schedule-empty hint", "No events" } }
				for (index, row) in rows.iter().enumerate() {
					{
						let event = row.event.clone();
						let hidden = search.hides_details(&event);
						let title = if hidden { calendar::search::PRIVATE_TITLE.into() } else { calendar::schedule::title(&event, date) };
						let dot = crate::css_color(if hidden { calendar::search::PRIVATE_COLOR } else { row.color });
						let past = time.past[index];
						let label = calendar::schedule::time_label(&event, format);
						let completable = crate::shows_completion(&event, search);
						let opened = event.clone();
						let task = event.clone();
						let entry_id = event.id.clone();
						let (sending, unsynced) = (event.details.sending, event.details.unsynced);
						rsx! {
							div { key: "{entry_id}", class: "schedule-entry", "data-sending": sending, "data-unsynced": unsynced,
								if needle == Some(index) { div { class: "schedule-now", role: "separator", aria_label: "Current time" } }
								if completable {
									div { class: "schedule-line",
										button {
											class: if past { "schedule-row past" } else { "schedule-row" },
											onclick: move |_| on_open.call(opened.clone()),
											span { class: "schedule-dot", style: "background:{dot}" }
											span { class: "schedule-time", "{label}" }
											span { class: "schedule-title", "{title}" }
										}
										{crate::completion_control(&task)}
									}
								} else {
									button {
										class: if past { "schedule-row past" } else { "schedule-row" },
										onclick: move |_| on_open.call(event.clone()),
										span { class: "schedule-dot", style: "background:{dot}" }
										span { class: "schedule-time", "{label}" }
										span { class: "schedule-title", "{title}" }
									}
								}
							}
						}
					}
				}
				if needle == Some(rows.len()) { div { class: "schedule-now", role: "separator", aria_label: "Current time" } }
			}
		}
	}
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn schedule_list(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
	format: TimeFormat,
	search: &Search,
	now: chrono::DateTime<chrono::Local>,
	on_open: EventHandler<Event>,
	anchor: Signal<NaiveDate>,
) -> Element {
	let days = day::schedule_agenda(snapshot, dates, settings);
	rsx! {
		div { class: "schedule-list", aria_label: "Schedule",
			for (date, rows) in days {
				{schedule_day(date, &rows, format, search, &schedule_time(date, &rows, now), on_open, anchor)}
			}
		}
	}
}

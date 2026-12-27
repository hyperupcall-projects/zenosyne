//! The day grid and scrolling it.

use super::*;

/// The day's grid with its all-day items in a lane across the top.
pub(super) fn day_grid<'a>(
	state: &'a State,
	metrics: &Metrics,
	now: DateTime<Local>,
) -> Element<'a, Message> {
	let day = state.calendar.day;
	let today = calendar::day_at(now, state.config.calendar.day_start_hour());
	let gutter = day_gutter(state);
	let metrics = *metrics;
	responsive(move |bounds| {
		let width = (bounds.width - GRID_SCROLLBAR_SPACE).max(1.0);
		let size = metrics.label() + 3.0;
		// Keep a place to drop the task on the whole day during a drag.
		let dragging = state.timeblocking.dragging.is_some();
		let chips = all_day_row_on(state, &metrics, day, dragging)
			.unwrap_or_else(|| Space::new().width(Fill).into());
		let lane = row![
			lane_gutter(gutter, size),
			iced::widget::column![
				day_title(day, today, size, width - gutter),
				container(chips).padding([5, 6]).width(Fill),
			]
		];
		let hours = container(day_canvas(state, &metrics, now, day, false)).width(width);
		grid_card(
			agenda_dividers(container(lane).width(Fill).into(), [gutter]),
			hours.into(),
		)
	})
	.into()
}

fn day_title<'a>(day: NaiveDate, today: NaiveDate, size: f32, width: f32) -> Element<'a, Message> {
	let mut label = day.format("%a %b %-d").to_string();
	if text_width_of(&label, size) + 6.0 > width {
		label = day.format("%a %-d").to_string();
	}
	date_cell(
		text(label)
			.font(Font {
				weight: if day == today {
					Weight::Bold
				} else {
					Weight::Semibold
				},
				..Font::DEFAULT
			})
			.size(size)
			.wrapping(text::Wrapping::None)
			.center()
			.width(Fill)
			.into(),
		size,
		day == today,
	)
}

fn date_cell<'a>(content: Element<'a, Message>, size: f32, today: bool) -> Element<'a, Message> {
	iced::widget::column![
		container(content)
			.width(Fill)
			.height(size + 10.0)
			.align_y(Alignment::Center)
			.clip(true)
			.style(move |theme| date_surface(theme, today)),
		iced::widget::rule::horizontal(1).style(divider_style),
	]
	.width(Fill)
	.into()
}

fn date_surface(theme: &Theme, today: bool) -> container::Style {
	if !today {
		return grid_surface(theme);
	}
	let palette = theme.extended_palette();
	let fill = zenosyne_core::theme::calendar::day_strip_today(&palette);
	container::Style {
		background: Some(fill.into()),
		text_color: Some(zenosyne_core::theme::calendar::ink(
			fill,
			palette.background.base.text,
			crate::theme::is_high_contrast(theme),
		)),
		..container::Style::default()
	}
}

fn lane_gutter<'a>(width: f32, size: f32) -> Element<'a, Message> {
	iced::widget::column![
		date_cell(Space::new().width(Fill).into(), size, false),
		container(
			text("All day")
				.size(10)
				.font(Font {
					weight: Weight::Normal,
					..Font::DEFAULT
				})
				.center()
		)
		.width(Fill)
		.padding([6, 2]),
	]
	.width(width)
	.into()
}

/// Dividers in the all-day band align with the starts of the timed columns.
fn agenda_dividers<'a>(
	content: Element<'a, Message>,
	positions: impl IntoIterator<Item = f32>,
) -> Element<'a, Message> {
	let mut previous = 0.0;
	let mut rules = row![].height(Fill);
	for x in positions {
		rules = rules
			.push(Space::new().width((x - previous).max(0.0)))
			.push(iced::widget::rule::vertical(1).style(divider_style));
		previous = x + 1.0;
	}
	stack![content, rules].into()
}

fn divider_style(theme: &Theme) -> iced::widget::rule::Style {
	iced::widget::rule::Style {
		color: theme.extended_palette().background.strong.color,
		radius: 0.0.into(),
		fill_mode: iced::widget::rule::FillMode::Full,
		snap: true,
	}
}

/// The framed all-day band above the scrollable hours.
fn grid_card<'a>(
	lane: Element<'a, Message>,
	content: Element<'a, Message>,
) -> Element<'a, Message> {
	let scrollbar_space = iced::Padding::ZERO.right(GRID_SCROLLBAR_SPACE);
	let hours = crate::ui::controls::scrollable(content)
		.direction(scrollable::Direction::Vertical(grid_scrollbar()))
		.id(iced::widget::Id::new(DAY_SCROLL))
		.on_scroll(|viewport| {
			Message::Calendar(CalendarMessage::CalendarDayGridScrolled(
				viewport.absolute_offset().y,
				viewport.bounds().height,
			))
		})
		.height(Fill)
		.width(Fill);
	// Draw the seam on top of the grid so a fractionally positioned canvas
	// cannot cover it. End it at the last day, before the scrollbar.
	let seam = container(iced::widget::rule::horizontal(1).style(divider_style))
		.padding(scrollbar_space)
		.width(Fill);
	let framed_hours = stack![
		iced::widget::column![Space::new().height(1), track_scroll(hours)],
		seam
	];
	let lane = container(under_day_band(lane))
		.padding(scrollbar_space)
		.width(Fill);
	let body = iced::widget::column![lane, framed_hours]
		.width(Fill)
		.height(Fill);
	let right_edge = row![
		Space::new().width(Fill),
		iced::widget::rule::vertical(1).style(divider_style),
	]
	.padding(scrollbar_space)
	.width(Fill)
	.height(Fill);
	container(iced::widget::column![
		iced::widget::rule::horizontal(2).style(|theme: &Theme| iced::widget::rule::Style {
			color: theme.extended_palette().background.stronger.color,
			..divider_style(theme)
		}),
		stack![body, right_edge],
	])
	.height(Fill)
	.width(Fill)
	.style(grid_surface)
	.into()
}

pub(super) fn grid_surface(theme: &Theme) -> container::Style {
	let background = theme.extended_palette().background.base;
	container::Style {
		background: Some(background.color.into()),
		text_color: Some(background.text),
		..container::Style::default()
	}
}

/// The day view showing several days: a column per day with its heading and
/// all-day items over its hours, the way the phone shows them. The task
/// summary over them all is in the band above.
///
/// Each column is drawn as a week column is, and its messages carry its day
/// the same way, so picking something in another column selects that day
/// without moving the columns.
pub(super) fn multi_day_body<'a>(
	state: &'a State,
	metrics: &Metrics,
	days: Vec<NaiveDate>,
) -> Element<'a, Message> {
	let all_day_height = all_day_band_height(state, metrics, &days);
	let metrics = *metrics;
	let columns = responsive(move |size| {
		let now = crate::clock::now();
		let today = calendar::day_at(now, state.config.calendar.day_start_hour());
		// Only the first column labels the hours; the rest share them, and
		// keep only their own day's timetable rails. Each column gets the
		// same room for events, and the columns keep fixed widths so the
		// headings line up with the hours whether or not the grid's
		// scrollbar is showing.
		let first_gutter = day_gutter(state);
		let rails = rails_width(state);
		let others = days.len().saturating_sub(1) as f32 * rails;
		let events_total =
			(size.width - GRID_SCROLLBAR_SPACE - first_gutter - others).max(days.len() as f32);
		let events_width = events_total / days.len() as f32;
		// Where the first column's events start, and where each later column
		// starts, rails and all.
		let day_start = |index: usize| {
			first_gutter
				+ if index == days.len() {
					events_total
				} else {
					(index as f32 * events_width).round()
				}
				+ index.saturating_sub(1) as f32 * rails
		};
		let gutter = |index: usize| if index == 0 { first_gutter } else { rails };
		let width = |index: usize| {
			day_start(index + 1) - day_start(index) + if index == 0 { first_gutter } else { 0.0 }
		};
		let day_metrics = Metrics::of(Size::new(events_width, metrics.size.height));
		let dragging = state.timeblocking.dragging.is_some();
		let in_day = |day: NaiveDate, element: Element<'a, Message>| {
			element.map(move |message| {
				Message::Calendar(CalendarMessage::WeekDayAction(day, Box::new(message)))
			})
		};

		let size = day_metrics.label() + 3.0;
		let headings = days.iter().enumerate().map(|(index, &day)| {
			let heading = day_title(day, today, size, width(index) - gutter(index));
			let chips = all_day_row_on(state, &day_metrics, day, false)
				.unwrap_or_else(|| Space::new().width(Fill).into());
			// The row grows to the tallest column. Keep each destination
			// equally tall during a task drag, including blank columns.
			let all_day = container(chips).padding([5, 6]).width(Fill);
			let all_day = if dragging {
				all_day.height(Length::Fixed(all_day_height + 10.0))
			} else {
				all_day.max_height(all_day_height.max(110.0))
			};
			let content = iced::widget::column![heading, all_day].width(Fill);
			let content: Element<'a, Message> = if index == 0 {
				row![lane_gutter(first_gutter, size), content].into()
			} else {
				content.into()
			};
			in_day(
				day,
				mouse_area(
					container(content)
						.width(Length::Fixed(width(index)))
						.style(move |theme| drop_zone_style(theme, dragging)),
				)
				.on_release(if dragging {
					Message::TimeBlocking(crate::timeblocking::Action::DropDay)
				} else {
					Message::Ignored
				})
				.into(),
			)
		});
		let grids = days.iter().enumerate().map(|(index, &day)| {
			in_day(
				day,
				container(day_canvas_with_gutter(
					state,
					&day_metrics,
					now,
					day,
					gutter(index),
					Some(if index == 0 { first_gutter } else { 0.0 }),
					true,
				))
				.width(Length::Fixed(width(index)))
				.into(),
			)
		});
		let total = day_start(days.len());
		let lane = container(row(headings).width(Length::Fixed(total))).width(Fill);
		grid_card(
			agenda_dividers(lane.into(), (0..days.len()).map(day_start)),
			row(grids).width(Length::Fixed(total)).into(),
		)
	});
	container(columns).height(Fill).width(Fill).into()
}

pub(super) fn day_canvas<'a>(
	state: &'a State,
	metrics: &Metrics,
	now: DateTime<Local>,
	day: NaiveDate,
	weekly: bool,
) -> Element<'a, Message> {
	let gutter = if weekly { 32.0 } else { day_gutter(state) };
	day_canvas_with_gutter(
		state,
		metrics,
		now,
		day,
		gutter,
		(!weekly).then_some(gutter),
		!weekly,
	)
}

/// The room the day view leaves for the hour labels left of its grid, and
/// the timetables' rails between them and the grid.
pub(super) fn day_gutter(state: &State) -> f32 {
	let hours = if state.config.appearance.time_format.is_compact() {
		COMPACT_GUTTER
	} else {
		GUTTER
	};
	hours + rails_width(state)
}

/// The room the rails of the timetables switched on take.
pub(super) fn rails_width(state: &State) -> f32 {
	zenosyne_core::timetables::rails_width(
		zenosyne_core::timetables::shown_in(&state.config.calendar).count(),
	)
}

/// The timetables switched on, as rails beside `day`. The week view, with
/// its narrow columns, leaves them out.
fn timetables_on(state: &State, day: NaiveDate, day_start_hour: u32) -> Timetables {
	use zenosyne_core::timetables as model;
	let time_format = state.config.appearance.time_format;
	let lanes = model::shown_in(&state.config.calendar)
		.map(|table| {
			let runs = table.runs_on(day, day_start_hour);
			TimetableLane {
				id: table.id,
				color: table.color.into(),
				runs: runs.iter().map(|run| (run.from, run.to)).collect(),
				marks: model::marks(&table.name, &runs, time_format),
			}
		})
		.collect();
	Timetables {
		lanes,
		focus: state.timetables.focus,
	}
}

/// A day's grid with an optional gutter for the shared hour labels and the
/// timetables' rails.
fn day_canvas_with_gutter<'a>(
	state: &'a State,
	metrics: &Metrics,
	now: DateTime<Local>,
	day: NaiveDate,
	gutter: f32,
	leading_divider: Option<f32>,
	with_timetables: bool,
) -> Element<'a, Message> {
	let hour_height = state.calendar.hour_height;

	let offset = state.config.calendar.day_end_minutes();
	let day_start_hour = state.config.calendar.day_start_hour();
	let day_bounds = calendar::day_bounds(day, day_start_hour);

	let deadlines = state
		.calendar
		.deadline_markers_on(day, &state.config.calendar);
	let timed: Vec<_> = state
		.calendar
		.timed_events_on(day, &state.config.calendar)
		.into_iter()
		.chain(deadlines.iter().filter(|event| !event.all_day))
		.filter(|event| {
			state
				.calendar
				.search_shows(event, day, &state.config.calendar)
		})
		.collect();
	let spans: Vec<Span> = timed
		.iter()
		.map(|event| {
			let start = minutes_into_day(event.start, day, offset);
			let end = minutes_into_day(event.end, day, offset);
			let (start_min, end_min) = layout::clamp_day(start, end).unwrap_or_else(|| {
				let start = start.clamp(0, DAY_MINUTES);
				(start, (start + 15).min(DAY_MINUTES))
			});
			Span { start_min, end_min }
		})
		.collect();
	let sources = state.calendar.display_sources(&state.config.calendar);
	let priorities: Vec<_> = timed
		.iter()
		.map(|event| {
			sources
				.iter()
				.position(|source| source.id == event.source_id())
				.unwrap_or(usize::MAX)
		})
		.collect();
	let packed = layout::pack_prioritized(&spans, &priorities);

	let mut blocks: Vec<Block> = timed
		.iter()
		.zip(packed.iter())
		.map(|(event, slot)| {
			let hidden = state.calendar.search.hides_details(event);
			let is_block = crate::timeblocking::is_block(event, &state.config.calendar);
			let time_block = is_block && !hidden;
			let editable = !calendar::deadline::is_marker(event)
				&& !hidden
				&& (!event.is_task() || event.is_calendar_task());
			let habit = (event.is_habit() && !hidden)
				.then(|| state.habits.habit_of(event))
				.flatten()
				.map(|id| (id.to_owned(), event.start.date_naive()));
			let completion = event_completion(state, event)
				.or_else(|| habit.as_ref().map(|_| Completion::Habit(event.completed)));
			Block {
				rail: layout::long_event_rail(event, day_bounds, is_block),
				id: event.id.clone(),
				title: if hidden {
					PRIVATE_TITLE.to_owned()
				} else if event.details.sleep.is_some() {
					calendar::sleep::title(event)
				} else if event.is_task() {
					crate::timeblocking::task_label(event)
				} else {
					event.title.clone()
				},
				when: if hidden {
					String::new()
				} else if event.details.sleep.is_some() {
					calendar::sleep::time_label(event, state.config.appearance.time_format)
				} else {
					calendar::time_format::event(event, state.config.appearance.time_format)
				},
				// Packing uses the visible slice; editing needs the entire interval.
				start_min: minutes_into_day(event.start, day, offset),
				end_min: minutes_into_day(event.end, day, offset),
				column: slot.column,
				columns: slot.columns,
				column_span: slot.column_span,
				color: if hidden {
					PRIVATE_COLOR
				} else {
					event.display_color(&state.config.calendar, &state.calendar.calendars)
				},
				editable,
				unsynced: event.details.unsynced,
				pending: event.details.sending
					|| state.calendar.pending_time(&event.id).is_some()
					|| state.task_operations.busy.contains_task(&event.id)
					|| (event.is_task() && !state.task_operations.busy.is_empty())
					|| state.habits.completing.contains(&event.id)
					|| state.calendar.reply_pending(event).is_some(),
				invitation: !hidden && state.calendar.shows_invitation(event),
				time_block,
				block_minutes: (!hidden && editable)
					.then(|| crate::timeblocking::minutes_in_block(state, event))
					.flatten(),
				habit,
				completion,
				go_to_bed: !hidden && calendar::sleep::can_go_to_bed(event, now),
				sleep: !hidden && event.details.sleep.is_some(),
				note: (!hidden).then(|| newest_note(state, event)).flatten(),
				location: (!hidden)
					.then(|| crate::travel::shown_location_url(state, event))
					.flatten(),
				joined: layout::Joined::default(),
				// Planned capacity is independent of standalone task visibility.
				tasks: if time_block {
					crate::timeblocking::tasks_in(
						event,
						&state.calendar.events,
						crate::timeblocking::day_start_hour(state),
					)
					.into_iter()
					.filter(|e| state.calendar.search_shows_in_block(e, event))
					.collect::<Vec<_>>()
					.into_iter()
					.map(|e| {
						if state.calendar.search.hides_details(e) {
							(e.id.clone(), PRIVATE_TITLE.to_owned(), 0)
						} else {
							(
								e.id.clone(),
								crate::timeblocking::task_label(e),
								crate::timeblocking::metadata(e).minutes,
							)
						}
					})
					.collect()
				} else {
					Vec::new()
				},
			}
		})
		.collect();

	// The needle only belongs to the day whose window holds "now".
	let needle = (day == calendar::day_at(now, day_start_hour))
		.then(|| minutes_into_day(now, day, offset).clamp(0, DAY_MINUTES));

	// Alarms sit on the day their time falls in, whichever day is in view
	// when they are set.
	let alarm_marks: Vec<AlarmMark> = state
		.alarms
		.items()
		.iter()
		.filter_map(|alarm| {
			let minutes = minutes_into_day(alarm.at, day, offset);
			(0..=DAY_MINUTES).contains(&minutes).then(|| AlarmMark {
				id: alarm.id,
				minutes,
				label: alarm.needle_label(state.config.appearance.time_format),
			})
		})
		.collect();

	// Trips join up the whole day's events, so they stop making sense once a
	// search has taken some of those events away, and they name the events
	// and places that hidden details are meant to keep out of sight.
	let mut travel = if state.travel.show && !state.calendar.search.is_modified() {
		travel_boxes(state, &blocks, day)
	} else {
		Vec::new()
	};
	join_corners(&spans, &mut blocks, &mut travel, hour_height / 60.0);

	let height = hour_height * 24.0;
	let compact = metrics.breakpoint.is_compact();

	// Empty grid space draws out a new event, unless a card is already open:
	// then a click there is how the card is dismissed.
	let can_create =
		!state.calendar_details_open() && state.calendar.draft.is_none() && !state.alarms.mode;
	let clamp_span = |(start, end): (DateTime<Local>, DateTime<Local>)| {
		let start = minutes_into_day(start, day, offset);
		let end = minutes_into_day(end, day, offset).min(DAY_MINUTES);
		(0..DAY_MINUTES)
			.contains(&start)
			.then_some((start, end.max(start + 1)))
	};
	let draft_selection = state
		.calendar
		.draft
		.as_ref()
		.map(|d| (d.start, d.end))
		.and_then(clamp_span);
	// The range stays marked while the new event is filled in.
	let selection = state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| {
			(draft.id == crate::inbox::NEW_EVENT_ID || draft.id == crate::inbox::ENTRY_EVENT_ID)
				&& !draft.all_day
		})
		.map(|draft| (draft.start, draft.end))
		.and_then(clamp_span);

	// While a task is in the air, show it where letting go would put it.
	let dragged = state
		.timeblocking
		.dragging
		.as_deref()
		.and_then(|id| state.calendar.event(id));
	let drop_preview = crate::ui::drop_preview::timed(state).and_then(|event| {
		let (start_min, end_min) = layout::clamp_day(
			minutes_into_day(event.start, day, offset),
			minutes_into_day(event.end, day, offset),
		)?;
		Some(Block {
			rail: false,
			id: event.id.clone(),
			title: crate::timeblocking::task_label(&event),
			when: calendar::time_format::event(&event, state.config.appearance.time_format),
			start_min,
			end_min,
			column: 0,
			columns: 1,
			column_span: 1,
			color: event.display_color(&state.config.calendar, &state.calendar.calendars),
			editable: false,
			pending: false,
			unsynced: false,
			invitation: false,
			tasks: Vec::new(),
			time_block: false,
			block_minutes: None,
			habit: None,
			completion: event_completion(state, &event),
			go_to_bed: false,
			sleep: false,
			note: None,
			location: None,
			joined: layout::Joined::default(),
		})
	});
	let drop_block = crate::ui::drop_preview::block_or_row(state)
		.and_then(|target| {
			dragged.filter(|task| task.id != target)?;
			let block = blocks.iter().find(|block| {
				block.time_block
					&& (block.id == target || block.tasks.iter().any(|row| row.0 == target))
			})?;
			Some(block.id.clone())
		})
		// A repeating task or habit dragged onto a block is asked about
		// before it goes in, and the block stays marked meanwhile.
		.or_else(|| {
			let pending = state.timeblocking.pending_into.as_ref()?;
			blocks
				.iter()
				.any(|block| block.id == pending.block)
				.then(|| pending.block.clone())
		});

	let touched = blocks.iter().find_map(|block| {
		// A task inside a block is ticked there, and the block gives with it.
		let mark = std::iter::once(&block.id)
			.chain(block.tasks.iter().map(|row| &row.0))
			.find_map(|id| state.motion.mark(id))?;
		Some((block.id.clone(), mark))
	});
	layered_canvas(DayCanvas {
		tuning: state.config.appearance.calendar_tuning(),
		time_format: state.config.appearance.time_format,
		blocks,
		priorities,
		travel,
		travel_color: state.config.calendar.travel_color(),
		needle,
		alarms: alarm_marks,
		clock: clock_marks(state, day, offset, day_start_hour),
		timetables: if with_timetables {
			timetables_on(state, day, day_start_hour)
		} else {
			Timetables::default()
		},
		alarm_mode: state.alarms.mode,
		hour_height,
		gutter,
		leading_divider,
		compact,
		day_start_hour,
		day,
		can_create,
		draft_open: state.calendar.draft.is_some(),
		draft_selection,
		selection,
		planned_block: state.timeblocking.block.clone(),
		opened: state.calendar.open_event.clone(),
		asked: state
			.calendar
			.pending_move
			.as_ref()
			.map(|pending| pending.id.clone()),
		external_drag: state.timeblocking.dragging.is_some(),
		cancel_token: state.drag_cancel,
		drop_preview,
		drop_block,
		touched,
		selected: state.calendar_selection.ids.clone(),
		group_shift: state.calendar_selection.shift,
		arranged: Default::default(),
	})
	.width(Fill)
	.height(Length::Fixed(height))
	.into()
}

/// The note the icon on an event's block opens, when notes are connected to
/// the event: the most recently changed of them. A habit's events share the
/// habit's notes.
pub(super) fn newest_note(state: &State, event: &Event) -> Option<String> {
	let link = crate::notes::target_of(state, event)?;
	// Notes chosen in the event's editor show before they are saved.
	let staged = state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| draft.id == event.id);
	if let Some((id, _)) = staged
		.into_iter()
		.flat_map(|draft| draft.notes.iter().rev())
		.find(|(_, connect)| *connect)
	{
		return Some(id.clone());
	}
	state
		.notes
		.library
		.linked(&link)
		.into_iter()
		.map(|note| &note.id)
		.find(|id| staged.is_none_or(|draft| draft.staged_note(id).is_none()))
		.cloned()
}

/// Minutes in a day, the height of the grid in minutes.
pub(super) const DAY_MINUTES: i32 = 24 * 60;

/// Minutes from the start of the displayed day.
///
/// The day's window opens at the configured end-of-day hour, so an event at
/// 1am lands at the foot of the day that ends at 3am. The event's own date and
/// time are never touched; only this offset moves. Values outside the window
/// come back negative or past 24h and are clamped away by the caller.
/// What the clock adds to `day`: where its running timers end, and the hours
/// of the world clock chosen to show beside the day's.
fn clock_marks(state: &State, day: NaiveDate, offset: i32, day_start_hour: u32) -> ClockMarks {
	use zenosyne_core::timekeeping as model;
	let library = &state.timekeeping.library;
	let time_format = state.config.appearance.time_format;
	let now = crate::clock::utc_now();
	let timers = library
		.timers
		.iter()
		.filter(|timer| !timer.is_done(now))
		.filter_map(|timer| {
			let end = timer.ends_at()?.with_timezone(&Local);
			let minutes = minutes_into_day(end, day, offset);
			let name = match timer.label.trim() {
				"" => model::timer_label(timer.duration_ms),
				label => label.to_owned(),
			};
			(0..=DAY_MINUTES).contains(&minutes).then(|| TimerMark {
				minutes,
				label: format!(
					"{name} · {}",
					calendar::time_format::clock(end, time_format)
				),
			})
		})
		.collect();
	let zone = library
		.gutter_zone
		.and_then(|id| library.zone(id))
		.and_then(|zone| {
			// The grid's first row, as an instant.
			let top = zenosyne_core::alarms::local_at(day, chrono::NaiveTime::MIN)?
				.with_timezone(&chrono::Utc)
				+ chrono::Duration::hours(i64::from(day_start_hour));
			let labels = (0..24)
				.map(|hour| {
					let at = top + chrono::Duration::hours(hour);
					model::zone_time(&zone.tz, at).map_or_else(String::new, |time| {
						let clock = chrono::NaiveTime::from_hms_opt(time.hour, time.minute, 0)
							.unwrap_or_default();
						if time.minute == 0 {
							calendar::time_format::hour(time.hour, time_format)
						} else {
							crate::ui::controls::clock_caption(clock, time_format)
						}
					})
				})
				.collect();
			Some(ZoneHours { labels })
		});
	ClockMarks { timers, zone }
}

pub(super) fn minutes_into_day(when: DateTime<Local>, day: chrono::NaiveDate, offset: i32) -> i32 {
	let days = (when.date_naive() - day).num_days() as i32;
	days * DAY_MINUTES + calendar::minutes_from_midnight(when) - offset
}

pub(super) const DAY_SCROLL: &str = "cal-day";
pub(super) const WEEK_DAY_SCROLL: &str = "cal-week-day";
pub(super) const WEEK_SCROLL: &str = "cal-week";
/// The grid of the month and two-week views. Only one of them shows at a time.
pub(super) const RANGE_SCROLL: &str = "cal-range";

/// Reports a grid's scroll, so a zoom knows which row is in the middle of it.
pub(super) fn grid_scrolled(viewport: scrollable::Viewport) -> Message {
	Message::Calendar(CalendarMessage::CalendarGridScrolled(
		viewport.absolute_offset().y,
		viewport.bounds().height,
	))
}

pub fn scroll_week_to_start() -> iced::Task<Message> {
	iced::Task::batch([WEEK_SCROLL, RANGE_SCROLL].map(|id| {
		iced::widget::operation::scroll_to(
			iced::widget::Id::new(id),
			iced::widget::operation::AbsoluteOffset { x: 0.0, y: 0.0 },
		)
	}))
}

/// Scrolls the day grid so the needle sits a little below the top, the way
/// Google Calendar opens on "now" rather than the start of the day.
pub fn scroll_to_now(hour_height: f32, day_end_minutes: i32) -> iced::Task<Message> {
	scroll_now(DAY_SCROLL, hour_height, day_end_minutes)
}

/// Scrolls the day grid to a pixel offset from its top.
pub fn scroll_day_to(y: f32) -> iced::Task<Message> {
	iced::widget::operation::scroll_to(
		iced::widget::Id::new(DAY_SCROLL),
		iced::widget::operation::AbsoluteOffset { x: 0.0, y },
	)
}

pub fn scroll_week_to_now(hour_height: f32, day_end_minutes: i32) -> iced::Task<Message> {
	scroll_now(WEEK_DAY_SCROLL, hour_height, day_end_minutes)
}

pub(super) fn scroll_now(
	id: &'static str,
	hour_height: f32,
	day_end_minutes: i32,
) -> iced::Task<Message> {
	let minutes = (calendar::minutes_from_midnight(crate::clock::now()) - day_end_minutes)
		.rem_euclid(DAY_MINUTES);
	let y = ((minutes - 90) as f32 * (hour_height / 60.0)).max(0.0);

	iced::widget::operation::scroll_to(
		iced::widget::Id::new(id),
		iced::widget::operation::AbsoluteOffset { x: 0.0, y },
	)
}

/// Scrolls the grid of a calendar view by a pixel amount.
///
/// Used after a zoom to keep a row still: the grid grows or shrinks around that
/// row, so the scroll follows it by the same delta.
pub fn scroll_by(view: crate::app::CalendarView, delta: f32) -> iced::Task<Message> {
	use crate::app::CalendarView;
	let id = match view {
		CalendarView::Day => DAY_SCROLL,
		CalendarView::Week => WEEK_DAY_SCROLL,
		CalendarView::TwoWeek | CalendarView::Month | CalendarView::Schedule => RANGE_SCROLL,
	};
	iced::widget::operation::scroll_by(
		iced::widget::Id::new(id),
		iced::widget::operation::AbsoluteOffset { x: 0.0, y: delta },
	)
}

/// The scroll adjustment that keeps a row still while the
/// hour height changes from `before` to `after`.
///
/// `anchor` is the row measured from the top of the grid. The grid grows by
/// `after / before`, so that row slides down by `anchor * (ratio - 1)` and the
/// scroll has to follow it by the same amount for it to stay put on screen.
pub fn zoom_scroll_delta(anchor: f32, before: f32, after: f32) -> f32 {
	if !before.is_finite() || !after.is_finite() || before <= 0.0 {
		return 0.0;
	}

	anchor * (after / before - 1.0)
}

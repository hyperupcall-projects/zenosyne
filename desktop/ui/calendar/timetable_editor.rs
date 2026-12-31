//! The Zenosyne Timetables section of View → Calendars, and the dialog a
//! timetable's name opens over it: its name, colour and description, and for
//! each day of the week its blocks, each set by the same start, length and
//! end as an event.

use super::*;
use iced::widget::column;
use zenosyne_core::timetables::{self as model, Block, Timetable, WEEKDAYS};

use crate::timetables::{Action, Editor, clock_value};
use crate::ui::controls;

fn msg(action: Action) -> Message {
	Message::Timetables(action)
}

/// The colors a timetable can take.
fn palette() -> impl Iterator<Item = Color> {
	(0..model::COLORS.len()).map(|index| model::color(index).into())
}

/// Every timetable with its switch, and a way to add one beside the
/// heading. A timetable's swatch opens only its colors; its name opens the
/// whole timetable in [`dialog`].
pub(super) fn section<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let new = iced::widget::tooltip(
		button(text("+").size(metrics.label() + 2.0).center())
			.width(22)
			.height(22)
			.padding(0)
			.on_press(msg(Action::New))
			.style(controls::ghost),
		text("New timetable").size(12),
		iced::widget::tooltip::Position::Left,
	)
	.style(controls::surface);
	let mut section = column![
		row![
			text("Zenosyne Timetables")
				.size(metrics.label())
				.style(text::secondary)
				.width(Fill),
			new,
		]
		.align_y(Alignment::Center)
	]
	.spacing(metrics.spacing)
	.width(Fill);
	for table in model::ordered(&state.config.calendar) {
		let id = table.source_id();
		let enabled = state.calendar.calendar_enabled(&id, &state.config.calendar);
		let coloring = state.calendar.color_editor.as_deref() == Some(id.as_str());
		let table_id = table.id;
		let current = table.color.into();
		section = section.push(
			row![
				menu::swatch_popover(current, &id, coloring, || {
					menu::palette_rows(palette(), Some(current), move |color| {
						msg(Action::Recolor(table_id, color))
					})
				}),
				button(
					text(table.name.clone())
						.size(metrics.label())
						.wrapping(text::Wrapping::None)
				)
				.padding(0)
				.width(Fill)
				.on_press(msg(Action::Edit(table_id)))
				.style(controls::bare),
				controls::toggler(enabled).on_toggle(move |value| {
					Message::Calendar(CalendarMessage::CalendarToggled(id.clone(), value))
				}),
			]
			.spacing(8.0)
			.align_y(Alignment::Center),
		);
	}
	section.into()
}

/// The timetable being added or changed, in a dialog over the sheet, or
/// nothing when none is.
pub(super) fn dialog<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let editor = state.timetables.editor.as_ref()?;
	let body = controls::scroll_pane(
		editor_view(state, editor, metrics),
		iced::Padding::ZERO.right(controls::SCROLLBAR_GUTTER),
	)
	.height(Length::Shrink);
	Some(controls::modal(body, msg(Action::Cancel)))
}

/// The whole timetable: its name, colors, description, a tab for each day
/// and that day's blocks.
fn editor_view<'a>(
	state: &'a State,
	editor: &'a Editor,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let draft = &editor.draft;
	let title = text(if editor.is_new {
		"New timetable"
	} else {
		"Edit timetable"
	})
	.size(size + 2.0);
	let name = controls::text_input("Name, like Library Hours", &draft.name)
		.size(size)
		.on_input(|name| msg(Action::Name(name)))
		.on_submit(msg(Action::Save));
	let colors = menu::palette_rows(palette(), Some(draft.color.into()), |color| {
		msg(Action::Color(color))
	});
	let description = controls::text_input("Description (optional)", &draft.description)
		.size(size)
		.on_input(|text| msg(Action::Description(text)));

	let mut blocks = column![].spacing(metrics.spacing);
	let day = editor.day;
	for (index, &block) in draft.days[day].iter().enumerate() {
		blocks = blocks.push(block_view(state, editor, index, block, metrics));
	}
	if draft.days[day].is_empty() {
		blocks = blocks.push(
			text(format!("No blocks on {}.", WEEKDAYS[day]))
				.size(size)
				.style(text::secondary),
		);
	}
	let add_block = button(text("Add block").size(size).center().width(Fill))
		.width(Fill)
		.on_press(msg(Action::AddBlock))
		.style(controls::secondary);

	let mut footer = row![].spacing(metrics.spacing).align_y(Alignment::Center);
	if !editor.is_new {
		footer = footer.push(
			button(text("Delete").size(size))
				.on_press(msg(Action::Delete))
				.style(controls::danger),
		);
	}
	footer = footer
		.push(Space::new().width(Fill))
		.push(
			button(text("Cancel").size(size))
				.on_press(msg(Action::Cancel))
				.style(controls::secondary),
		)
		.push(
			button(text(if editor.is_new { "Add" } else { "Save" }).size(size))
				.on_press(msg(Action::Save))
				.style(controls::primary),
		);

	column![
		title,
		name,
		colors,
		description,
		weekdays(draft, day, metrics),
		blocks,
		add_block,
		footer,
	]
	.spacing(metrics.spacing)
	.width(Fill)
	.into()
}

/// A tab for each day of the week. Days with blocks stand out from those
/// without, so the shape of the week reads at a glance.
fn weekdays<'a>(draft: &Timetable, day: usize, metrics: &Metrics) -> Element<'a, Message> {
	row(WEEKDAYS.iter().enumerate().map(|(index, name)| {
		let style = if index == day {
			controls::primary
		} else if draft.days[index].is_empty() {
			controls::ghost
		} else {
			controls::secondary
		};
		button(
			text(&name[..3])
				.size(metrics.label() - 1.0)
				.center()
				.width(Fill),
		)
		.width(Fill)
		.padding([4, 0])
		.on_press_maybe((index != day).then(|| msg(Action::Day(index))))
		.style(style)
		.into()
	}))
	.spacing(4.0)
	.width(Fill)
	.into()
}

/// One block: when it starts, a track for its length, and when it ends,
/// the end on the next day's name when it runs past midnight.
fn block_view<'a>(
	state: &'a State,
	editor: &Editor,
	index: usize,
	block: Block,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let day = editor.day;
	let time_format = state.config.appearance.time_format;
	let endpoint = |label: &'static str, minutes: u16, end: bool| {
		let weekday = (day + usize::from(minutes / model::DAY)) % 7;
		let key = format!(
			"timetable:{day}:{index}:{}",
			if end { "end" } else { "start" }
		);
		let open = controls::clock_state(state, &key);
		crate::ui::time_span::Endpoint {
			label,
			date: Some(
				text(&WEEKDAYS[weekday][..3])
					.size(size)
					.style(text::secondary)
					.into(),
			),
			time: Some(controls::clock(
				time_format,
				&clock_value(minutes),
				key,
				open,
				true,
				size,
				move |value| {
					msg(if end {
						Action::End(index, value)
					} else {
						Action::Start(index, value)
					})
				},
			)),
			now: (!end).then(|| {
				crate::ui::clock_dial::now_button(true, size, move |value| {
					msg(Action::Start(index, value))
				})
			}),
		}
	};
	let minutes = i64::from(block.length());
	let longest = Some(i64::from(model::DAY));
	let previous = editor.track_limits.get(&(day, index)).copied();
	// The day's other blocks, from this one's start, drawn under its track.
	let occupied = editor.draft.days[day]
		.iter()
		.enumerate()
		.filter(|&(other, _)| other != index)
		.map(|(_, other)| calendar::span::Occupied {
			from: f64::from(other.start) - f64::from(block.start),
			to: f64::from(other.end) - f64::from(block.start),
		})
		.collect();
	let length = crate::ui::time_span::resize::track(
		crate::ui::time_span::resize::Length {
			minutes,
			limit: calendar::span::track_limit(minutes, longest, previous),
			longest,
			occupied,
			enabled: true,
			fine: previous.is_some(),
		},
		size,
		move |minutes, track_limit| {
			msg(Action::Length {
				index,
				minutes,
				track_limit,
			})
		},
	);
	// The time span decides between one line per end and stacked ends by
	// the room it has, which here is the dialog's, not the window's.
	let inset = controls::MODAL_PADDING * 2.0 + controls::SCROLLBAR_GUTTER;
	let room = Metrics {
		size: Size::new(
			(metrics.size.width - 32.0 - inset).min(controls::MODAL_WIDTH - inset),
			metrics.size.height,
		),
		..*metrics
	};
	let span = crate::ui::time_span::view(
		endpoint("Start", block.start, false),
		Some(length),
		Some(endpoint("End", block.end, true)),
		None,
		&room,
	);
	let remove = button(text("Remove").size(size - 1.0))
		.padding([2, 8])
		.on_press(msg(Action::RemoveBlock(index)))
		.style(controls::ghost);
	column![span, container(remove).align_right(Fill)]
		.spacing(2.0)
		.width(Fill)
		.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::NaiveDate;
	use iced_test::Simulator;

	fn library(state: &mut State) -> u64 {
		let mut table = Timetable::new("Library Hours", &[]);
		for day in &mut table.days {
			day.push(Block::new(9 * 60, 8 * 60));
		}
		let id = table.id;
		model::save(&mut state.config.calendar, table);
		id
	}

	fn day_state() -> State {
		let mut state = State::blank();
		state.calendar.day = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
		state.calendar.hour_height = 20.0;
		state
	}

	fn grid(state: &State) -> Simulator<'_, Message> {
		let metrics = Metrics::of(Size::new(600.0, 480.0));
		let now = calendar::at_clock(state.calendar.day, 12, 0);
		Simulator::with_size(
			Default::default(),
			Size::new(600.0, 24.0 * state.calendar.hour_height),
			day_canvas(state, &metrics, now, state.calendar.day, false),
		)
	}

	#[test]
	fn a_timetable_rail_sits_beside_the_hours_and_a_click_picks_it() {
		let mut state = day_state();
		let id = library(&mut state);
		let table = &state.config.calendar.timetables[0];
		let runs = table.runs_on(state.calendar.day, state.config.calendar.day_start_hour());
		assert_eq!(runs.len(), 1);
		let middle = (runs[0].from + runs[0].to) as f32 / 2.0 / 60.0 * state.calendar.hour_height;
		let gutter = if state.config.appearance.time_format.is_compact() {
			COMPACT_GUTTER
		} else {
			GUTTER
		};
		assert_eq!(day_gutter(&state), gutter + model::rails_width(1));

		let mut ui = grid(&state);
		ui.point_at(Point::new(
			gutter + model::RAIL_GAP + model::RAIL_WIDTH / 2.0,
			middle,
		));
		ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
			mouse::Button::Left,
		))]);
		assert!(ui.into_messages().any(|message| matches!(message,
			Message::Timetables(Action::Focus(picked)) if picked == id)));
	}

	#[test]
	fn picking_a_timetable_tints_its_hours_and_hiding_it_takes_its_rail_away() {
		let mut state = day_state();
		let id = library(&mut state);
		let images = tempfile::tempdir().unwrap();
		let plain = images.path().join("plain.png");
		grid(&state)
			.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(&plain)
			.unwrap();

		let _ = crate::timetables::update(&mut state, Action::Focus(id));
		assert!(
			!grid(&state)
				.snapshot(&Theme::Light)
				.unwrap()
				.matches_image(&plain)
				.unwrap()
		);
		let _ = crate::timetables::update(&mut state, Action::Focus(id));
		assert!(
			grid(&state)
				.snapshot(&Theme::Light)
				.unwrap()
				.matches_image(&plain)
				.unwrap()
		);

		let source = model::source_id(id);
		calendar::set_source_enabled(&mut state.config.calendar, &[], &source, false);
		assert_eq!(rails_width(&state), 0.0);
	}

	/// View → Calendars, open, with whatever it has over it.
	fn sheet(state: &State) -> Simulator<'_, Message> {
		let metrics = Metrics::of(state.main_size);
		Simulator::with_size(
			Default::default(),
			metrics.size,
			popup_overlay(state, &metrics),
		)
	}

	#[test]
	fn the_view_sheet_lists_timetables_and_edits_a_day_s_blocks_in_a_dialog() {
		let mut state = day_state();
		state.main_size = Size::new(900.0, 1_400.0);
		state.popup = Some(Popup::CalendarMenu);
		let id = library(&mut state);

		let mut ui = sheet(&state);
		assert!(ui.find("Zenosyne Timetables").is_ok());
		assert!(ui.find("New timetable").is_err());
		ui.click("+").unwrap();
		ui.click("Library Hours").unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(
			messages
				.iter()
				.any(|message| matches!(message, Message::Timetables(Action::New)))
		);
		assert!(messages.iter().any(
			|message| matches!(message, Message::Timetables(Action::Edit(edited)) if *edited == id)
		));

		let _ = crate::timetables::update(&mut state, Action::New);
		let _ = crate::timetables::update(&mut state, Action::Day(0));
		let _ = crate::timetables::update(&mut state, Action::AddBlock);
		let _ = crate::timetables::update(&mut state, Action::AddBlock);
		let mut ui = sheet(&state);
		assert!(ui.find("New timetable").is_ok());
		assert!(ui.find("Start").is_ok());
		assert!(ui.find("End").is_ok());
		assert!(ui.find("Add block").is_ok());
		assert!(ui.find("Copy to every day").is_err());
		ui.click("Tue").unwrap();
		assert!(
			ui.into_messages()
				.any(|message| matches!(message, Message::Timetables(Action::Day(1))))
		);
		let editor = state.timetables.editor.as_ref().unwrap();
		assert_eq!(editor.draft.days[0].len(), 2);
	}

	#[test]
	fn a_timetable_s_swatch_opens_only_its_colors() {
		let mut state = day_state();
		state.main_size = Size::new(900.0, 1_400.0);
		state.popup = Some(Popup::CalendarMenu);
		let id = library(&mut state);
		state.calendar.color_editor = Some(model::source_id(id));
		let mut ui = sheet(&state);
		assert!(ui.find("Name, like Library Hours").is_err());
		assert!(ui.find("Add block").is_err());
		assert!(state.timetables.editor.is_none());
	}

	#[test]
	fn a_color_popover_floats_over_the_rows_under_it() {
		let mut state = day_state();
		state.main_size = Size::new(900.0, 1_400.0);
		state.popup = Some(Popup::CalendarMenu);
		library(&mut state);
		let heading = sheet(&state).find("Zenosyne Timetables").unwrap().bounds();
		assert!(sheet(&state).find("Reset to default").is_err());

		state.calendar.color_editor = Some(calendar::sources::TRAVEL_SOURCE_ID.into());
		let mut ui = sheet(&state);
		assert!(ui.find("Reset to default").is_ok());
		assert_eq!(ui.find("Zenosyne Timetables").unwrap().bounds(), heading);
	}
}

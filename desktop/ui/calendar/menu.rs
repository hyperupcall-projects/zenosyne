//! The calendars menu and its color pickers.

use super::*;
use iced::widget::column;

/// `colors` as rows of six swatches, the same size as an event's color
/// menu, the one equal to `current` checked. Google's event colors are named
/// when pointed at.
pub(super) fn palette_rows<'a>(
	colors: impl IntoIterator<Item = Color>,
	current: Option<Color>,
	pick: impl Fn(Color) -> Message,
) -> Element<'a, Message> {
	let colors: Vec<Color> = colors.into_iter().collect();
	column(colors.chunks(6).map(|chunk| {
		row(chunk.iter().map(|&color| {
			let name = colors::event_id(color).and_then(colors::event_name);
			color_swatch(color, name, current == Some(color), pick(color))
		}))
		.spacing(SWATCH_GAP)
		.into()
	}))
	.spacing(SWATCH_GAP)
	.into()
}

/// A source's swatch, which opens `picker` in a card floating under it,
/// over the rest of the sheet, as wide as an event's color menu. The card
/// goes away on a click outside it or on Escape.
pub(super) fn swatch_popover<'a>(
	color: Color,
	id: &str,
	open: bool,
	picker: impl FnOnce() -> Element<'a, Message>,
) -> Element<'a, Message> {
	let toggle = Message::Settings(SettingsMessage::SourceColorEditorToggled(id.to_owned()));
	let card: Element<'a, Message> = if open {
		iced::widget::opaque(
			container(picker())
				.padding(month::COLOR_MENU_PADDING)
				.width(Fill)
				.style(crate::ui::controls::surface),
		)
	} else {
		Space::new().into()
	};
	crate::ui::anchored_menu::anchored_popover(
		swatch_button(color, open, toggle.clone()),
		card,
		open,
		toggle,
		month::COLOR_MENU_WIDTH,
	)
}

/// The palette a source's swatch opens.
pub(super) fn source_color_picker<'a>(
	id: &str,
	current: Option<Color>,
	is_tasks: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let palette = if is_tasks {
		colors::palette()
	} else {
		colors::calendar_palette()
	};
	let pick = |color| {
		if is_tasks {
			Message::Settings(SettingsMessage::TaskColorPicked(id.to_owned(), color))
		} else {
			Message::Settings(SettingsMessage::CalendarColorPicked(id.to_owned(), color))
		}
	};

	let reset = button(
		text("Reset to default")
			.size(metrics.label() - 1.0)
			.center()
			.width(Fill),
	)
	.width(Fill)
	.on_press(pick(None))
	.style(crate::ui::controls::secondary);

	column![
		text(if is_tasks {
			"Task color"
		} else {
			"Calendar color in Zenosyne"
		})
		.size(metrics.label() - 1.0)
		.style(text::secondary),
		palette_rows(palette, current, |color| pick(Some(color))),
		reset,
	]
	.spacing(10.0)
	.width(Fill)
	.into()
}

/// The palette a Zenosyne calendar source's swatch opens.
pub(super) fn zenosyne_color_picker<'a>(
	id: &str,
	label: &str,
	current: Option<Color>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let rows = palette_rows(colors::palette(), current, |color| {
		Message::Settings(SettingsMessage::ZenosyneColorPicked(
			id.to_owned(),
			Some(color),
		))
	});

	let reset = button(
		text("Reset to default")
			.size(metrics.label() - 1.0)
			.center()
			.width(Fill),
	)
	.width(Fill)
	.on_press(Message::Settings(SettingsMessage::ZenosyneColorPicked(
		id.to_owned(),
		None,
	)))
	.style(crate::ui::controls::secondary);

	column![
		text(format!("Color for {label}"))
			.size(metrics.label() - 1.0)
			.style(text::secondary),
		rows,
		reset,
	]
	.spacing(10.0)
	.width(Fill)
	.into()
}

/// A source's name. A Google calendar's opens its dialog, to rename it or
/// change its description or color; a task list's is only its name.
fn source_name<'a>(
	source: &calendar::Calendar,
	is_task_list: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let name = text(source.name.clone()).size(metrics.label());
	if is_task_list {
		return name.width(Fill).into();
	}
	button(name.wrapping(text::Wrapping::None))
		.padding(0)
		.width(Fill)
		.on_press(Message::CalendarDialog(
			crate::google_calendars::Action::Open(source.id.clone()),
		))
		.style(crate::ui::controls::bare)
		.into()
}

/// A row of the Zoom section. `message` is `None` when there is no further to go.
fn zoom_button<'a>(
	label: &'a str,
	key: &'a str,
	message: Option<CalendarMessage>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	// Cmd on a Mac and Ctrl elsewhere, the same as the shortcut itself.
	let modifier = if cfg!(target_os = "macos") {
		"Cmd"
	} else {
		"Ctrl"
	};
	button(
		row![
			text(label).size(metrics.label()).width(Fill),
			text(format!("{modifier} {key}"))
				.size(metrics.label() - 1.0)
				.style(text::secondary),
		]
		.spacing(8.0),
	)
	.width(Fill)
	.on_press_maybe(message.map(Message::Calendar))
	.style(crate::ui::controls::secondary)
	.into()
}

fn zoom_section<'a>(state: &State, metrics: &Metrics) -> Element<'a, Message> {
	let height = state.calendar.hour_height;
	let zoom = |factor| CalendarMessage::CalendarZoomed {
		factor,
		anchor: None,
	};
	column![
		text("Zoom").size(metrics.label()).style(text::secondary),
		zoom_button(
			"Zoom in",
			"+",
			(height < calendar::MAX_HOUR_HEIGHT).then(|| zoom(calendar::ZOOM_STEP)),
			metrics,
		),
		zoom_button(
			"Reset zoom",
			"0",
			(height != calendar::DEFAULT_HOUR_HEIGHT).then_some(CalendarMessage::CalendarZoomReset),
			metrics,
		),
		zoom_button(
			"Zoom out",
			"-",
			(height > calendar::MIN_HOUR_HEIGHT).then(|| zoom(1.0 / calendar::ZOOM_STEP)),
			metrics,
		),
	]
	.spacing(metrics.spacing)
	.width(Fill)
	.into()
}

/// The calendar popup on show, if any.
pub(super) fn popup_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	match state.popup {
		// The timetable dialog sits over the sheet. The stack stays whether
		// or not it is open, so the sheet keeps its scroll position.
		Some(Popup::CalendarMenu) => stack![
			menu_overlay(state, metrics),
			super::timetable_editor::dialog(state, metrics)
				.or_else(|| super::calendar_dialog::dialog(state, metrics))
				.unwrap_or_else(|| Space::new().width(0.0).height(0.0).into()),
		]
		.into(),
		Some(Popup::CalendarSearch) => search_overlay(state, metrics),
		Some(Popup::CalendarOther) => other_overlay(state, metrics),
		_ => Space::new().width(0.0).height(0.0).into(),
	}
}

pub(super) fn menu_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = Message::Calendar(CalendarMessage::CalendarMenuToggled);

	let mut panel = column![].spacing(metrics.spacing).width(Fill);

	let sources = state.calendar.display_sources(&state.config.calendar);
	for (heading, is_tasks) in [("Google Calendars", false), ("Google Task Lists", true)] {
		let mut section = column![text(heading).size(metrics.label()).style(text::secondary)]
			.spacing(metrics.spacing)
			.width(Fill);
		for source in sources.iter().filter(|source| {
			source.id != calendar::sleep::SOURCE_ID
				&& source.is_task_list() == is_tasks
				&& !source.is_app_calendar(&state.config.calendar)
		}) {
			let id = source.id.clone();
			let enabled = state.calendar.calendar_enabled(&id, &state.config.calendar);
			let editing = state.calendar.color_editor.as_deref() == Some(id.as_str());
			let toggle_id = id.clone();
			let current = if is_tasks {
				state.config.calendar.task_color(&id)
			} else {
				state
					.config
					.calendar
					.calendar_colors
					.get(&id)
					.map(|color| color.0)
			};
			section = section.push(
				row![
					swatch_popover(source.color, &id, editing, || {
						source_color_picker(&id, current, is_tasks, metrics)
					}),
					source_name(source, is_tasks, metrics),
					crate::ui::controls::toggler(enabled).on_toggle(move |value| {
						Message::Calendar(CalendarMessage::CalendarToggled(
							toggle_id.clone(),
							value,
						))
					}),
				]
				.spacing(8.0)
				.align_y(Alignment::Center),
			);
		}
		panel = panel.push(section);
	}

	let mut section = column![
		text("Zenosyne")
			.size(metrics.label())
			.style(text::secondary)
	]
	.spacing(metrics.spacing)
	.width(Fill);
	for source in calendar::sources::ZenosyneSource::ALL {
		let id = source.id().to_owned();
		let editing = state.calendar.color_editor.as_deref() == Some(id.as_str());
		section = section.push(
			row![
				swatch_popover(source.color(&state.config.calendar), &id, editing, || {
					zenosyne_color_picker(
						source.id(),
						source.label(),
						source.custom_color(&state.config.calendar),
						metrics,
					)
				}),
				text(source.label()).size(metrics.label()).width(Fill),
				crate::ui::controls::toggler(
					state
						.calendar
						.calendar_enabled(source.id(), &state.config.calendar)
				)
				.on_toggle(move |value| Message::Calendar(
					CalendarMessage::CalendarToggled(source.id().into(), value)
				)),
			]
			.spacing(8.0)
			.align_y(Alignment::Center),
		);
	}
	let travel_id = calendar::sources::TRAVEL_SOURCE_ID;
	let editing_travel = state.calendar.color_editor.as_deref() == Some(travel_id);
	section = section.push(
		row![
			swatch_popover(
				state.config.calendar.travel_color(),
				travel_id,
				editing_travel,
				|| {
					zenosyne_color_picker(
						travel_id,
						"Travel",
						state.config.calendar.travel_color.map(|color| color.0),
						metrics,
					)
				},
			),
			text("Travel").size(metrics.label()).width(Fill),
			crate::ui::controls::toggler(state.travel.show)
				.on_toggle(|_| Message::Travel(crate::travel::Action::Toggle)),
		]
		.spacing(8.0)
		.align_y(Alignment::Center),
	);
	panel = panel.push(section);
	panel = panel.push(super::timetable_editor::section(state, metrics));
	if state.calendar.calendars.is_empty() {
		panel = panel.push(
			text(if state.calendar.is_signed_in() {
				"No calendars yet. Sync to load them."
			} else {
				"Connect Google Calendar in Settings."
			})
			.size(metrics.label())
			.style(text::secondary),
		);
	}

	view_sheet(state, metrics, ViewTab::Calendars, panel, dismiss)
}

pub(super) fn other_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let sync_label = if state.calendar.is_busy() {
		"Syncing…"
	} else {
		"Sync now"
	};
	let sync = column![
		text("Sync").size(metrics.label()).style(text::secondary),
		button(text(sync_label).size(metrics.label()).center().width(Fill))
			.width(Fill)
			.on_press_maybe(
				(state.calendar.is_signed_in() && !state.calendar.is_busy())
					.then_some(Message::Calendar(CalendarMessage::CalendarSyncRequested)),
			)
			.style(crate::ui::controls::secondary),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	let mut hidden = column![text("Hidden").size(metrics.label()).style(text::secondary),]
		.spacing(metrics.spacing)
		.width(Fill);
	let dates = if state.range_view_active() {
		state.calendar_dates()
	} else {
		state.day_dates()
	};
	let hour = if state.view == crate::app::CalendarView::Schedule {
		0
	} else {
		state.config.calendar.day_start_hour()
	};
	let entries = calendar::hidden::in_view(&state.calendar.events, &dates, hour);
	if entries.is_empty() {
		hidden = hidden.push(
			text("No hidden events in this view.")
				.size(metrics.label())
				.style(text::secondary),
		);
	}
	for entry in entries {
		let date = entry.start.format("%a, %b %-d").to_string();
		let when = if entry.all_day {
			date
		} else {
			format!(
				"{date} · {}",
				calendar::time_format::clock(entry.start, state.config.appearance.time_format)
			)
		};
		hidden = hidden.push(
			row![
				column![
					text(if state.calendar.search.hides_details(entry) {
						calendar::search::PRIVATE_TITLE.to_owned()
					} else {
						entry.title.clone()
					})
					.size(metrics.label()),
					text(when)
						.size(metrics.label() - 1.0)
						.style(text::secondary)
				]
				.width(Fill),
				button(text("Unhide").size(metrics.label()))
					.on_press(Message::Calendar(CalendarMessage::CalendarEventUnhidden(
						entry.calendar_id.clone(),
						entry.id.clone()
					)))
					.style(crate::ui::controls::secondary),
			]
			.spacing(8)
			.align_y(Alignment::Center),
		);
	}
	view_sheet(
		state,
		metrics,
		ViewTab::Other,
		column![sync, hidden, zoom_section(state, metrics)]
			.spacing(metrics.spacing * 2.0)
			.width(Fill),
		Message::Calendar(CalendarMessage::CalendarOtherToggled),
	)
}

/// The tabs of the View sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewTab {
	Calendars,
	Filter,
	Other,
}

/// Wide enough for the filter's time control, and narrow enough on a large
/// window to leave the view beside it in sight, updating as it changes.
pub(super) const VIEW_SHEET_WIDTH: f32 = 380.0;

/// The View button: the way into the Calendars, Filter and Other tabs. It stays lit
/// while a filter is on, because the filter stays on after the sheet closes.
pub(crate) fn view_button<'a>(
	state: &State,
	metrics: &Metrics,
	pane: bool,
) -> Element<'a, Message> {
	let search = &state.calendar.search;
	let open = matches!(
		state.popup,
		Some(Popup::CalendarMenu | Popup::CalendarSearch | Popup::CalendarOther)
	);
	// Each tab's own toggle closes it; with neither open, the sheet opens on
	// the Calendars tab.
	let message = Message::Calendar(match state.popup {
		Some(Popup::CalendarSearch) => CalendarMessage::CalendarSearchToggled,
		Some(Popup::CalendarOther) => CalendarMessage::CalendarOtherToggled,
		_ => CalendarMessage::CalendarMenuToggled,
	});
	let active = open || search.is_modified();
	if pane {
		return container(crate::ui::pane_actions::menu_button(
			"View",
			header_button_height(metrics),
			active,
			message,
		))
		.id("calendar-pane-actions")
		.into();
	}
	header_button("View", metrics)
		.on_press(message)
		.style(if active {
			crate::ui::controls::primary
		} else {
			crate::ui::controls::secondary
		})
		.into()
}

fn tab_button<'a>(
	label: &'a str,
	selected: bool,
	message: Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	button(text(label).size(metrics.label()).center().width(Fill))
		.width(Fill)
		.on_press_maybe((!selected).then_some(message))
		.style(if selected {
			crate::ui::controls::primary
		} else {
			crate::ui::controls::secondary
		})
		.into()
}

/// The View sheet: the Calendars, Filter and Other tabs over `panel`, the content
/// of the tab in view, in a card that hangs below the header at the left.
pub(super) fn view_sheet<'a>(
	state: &'a State,
	metrics: &Metrics,
	tab: ViewTab,
	panel: iced::widget::Column<'a, Message>,
	dismiss: Message,
) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill)).on_press(dismiss);

	let tabs = row![
		tab_button(
			"Calendars",
			tab == ViewTab::Calendars,
			Message::Calendar(CalendarMessage::CalendarMenuToggled),
			metrics,
		),
		tab_button(
			"Filter",
			tab == ViewTab::Filter,
			Message::Calendar(CalendarMessage::CalendarSearchToggled),
			metrics,
		),
		tab_button(
			"Other",
			tab == ViewTab::Other,
			Message::Calendar(CalendarMessage::CalendarOtherToggled),
			metrics,
		),
	]
	.spacing(metrics.spacing)
	.width(Fill);

	let inset = metrics.padding;
	let body = crate::ui::controls::scroll_pane(panel, iced::Padding::ZERO.right(inset))
		.height(Length::Shrink);

	let card = container(
		column![crate::ui::controls::inset_right(tabs, inset), body].spacing(metrics.spacing),
	)
	.max_height(
		(state.main_size.height - header_offset(state, metrics) - metrics.padding * 2.0).max(120.0),
	)
	.max_width(VIEW_SHEET_WIDTH)
	.padding(crate::ui::controls::edge_padding(inset))
	.width(Fill)
	.style(crate::ui::controls::surface);

	let aligned = column![
		// Keep the header row tappable; the sheet starts below it.
		Space::new().height(header_offset(state, metrics)),
		container(iced::widget::opaque(card))
			.padding(metrics.padding)
			.width(Fill),
	]
	.width(Fill);

	stack![dismiss, aligned].into()
}

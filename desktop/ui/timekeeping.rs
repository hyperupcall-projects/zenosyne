//! The clock's popup and the dock's condensed view of it.
//!
//! The popup has a rail of four tools down its left and a dial exactly as
//! tall as the rail beside it, which shows the chosen tool at a glance: the
//! stopwatch's reading, the followed timer's countdown, the next alarm on a
//! day-long ring, or a city's day with its time windows. Below both, using
//! the popup's whole width, is the tool itself.
//!
//! The side panel hangs the popup below its navigation like the More menu.
//! The dock shows it in its popover, beside the strip, with a way to shrink
//! it to the condensed view, which lists what is running.

use chrono::{DateTime, Local, Utc};
use iced::widget::canvas::{self, Frame, LineCap, LineJoin, Path, Stroke, path::Arc};
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{
	Alignment, Border, Color, Element, Fill, Font, Length, Padding, Pixels, Point, Rectangle,
	Renderer, Size, Theme, font::Weight, mouse,
};
use zenosyne_core::more_menu::Item;
use zenosyne_core::timekeeping::{self as model, Stopwatch, Timer, Window, WindowState, Zone};

use super::clock_dial::{self, Unit, draw_sky_icon, sky_color};
use super::controls;
use super::layout::Metrics;
use crate::app::{Message, NavigationMessage, State, SystemMessage};
use crate::calendar::colors;
use crate::config::DockSide;
use crate::timekeeping::{self as clock, Action, Tab, WindowField};

/// The popup's width, as the More menu's.
const CARD_WIDTH: f32 = 320.0;
const CARD_PADDING: f32 = 6.0;
const RAIL_BUTTON: f32 = 40.0;
const RAIL_GAP: f32 = 4.0;
/// The dial is exactly as tall as the rail beside it.
const DIAL: f32 = RAIL_BUTTON * 4.0 + RAIL_GAP * 3.0;
/// The dial that sets a timer's length or an alarm's time.
const PICKER_DIAL: f32 = 150.0;
pub(super) const TITLE: &str = "Time";
const CONDENSED_WIDTH: f32 = 250.0;
const CONDENSED_BODY_HEIGHT: f32 = 300.0;
/// The tallest the laps get before they scroll.
const LAPS_HEIGHT: f32 = 190.0;
const SMALL: f32 = 11.5;

fn msg(action: Action) -> Message {
	Message::Timekeeping(action)
}

/// Where the clock is shown, which decides what it can offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
	Panel,
	Dock,
}

/// The side panel's popup, below the navigation at the right like More.
pub fn popup<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ClockToggled));
	let top = super::tabs_height(state, metrics) + metrics.spacing;
	let width = (metrics.size.width - metrics.padding * 2.0).clamp(96.0, CARD_WIDTH);
	let room = (metrics.size.height - top - metrics.padding).max(120.0);
	let inner = width - CARD_PADDING * 2.0;
	let card = container(controls::scrollable(content(state, Place::Panel, inner)))
		.width(Length::Fixed(width))
		.max_height(room)
		.padding(CARD_PADDING)
		.style(clock_surface);
	let aligned = column![
		Space::new().height(top),
		container(row![Space::new().width(Fill), iced::widget::opaque(card)])
			.padding(Padding {
				right: metrics.padding,
				bottom: metrics.padding,
				..Default::default()
			})
			.width(Fill),
	]
	.width(Fill);
	stack![dismiss, aligned].into()
}

/// The dock's popover: the popup, or the condensed view, beside the strip at
/// the end where its button is. Nothing when neither is up.
pub fn dock<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let ringing = clock::ringing(state);
	let expanded = state.timekeeping.dock.popup;
	let card = if expanded {
		dock_popup(state, metrics)
	} else if state.timekeeping.condensed(ringing) {
		condensed(state, ringing)
	} else {
		return Space::new().into();
	};
	let side = state.config.views.dock_side;
	let from_right = side == DockSide::Right;
	let from_bottom = side == DockSide::Bottom;
	let viewport = metrics.size;
	let bounds = move |size: Size| {
		Message::System(SystemMessage::ClockPopoverBounds(Rectangle {
			x: if from_right {
				(viewport.width - size.width).max(0.0)
			} else {
				0.0
			},
			y: if from_bottom {
				(viewport.height - size.height).max(0.0)
			} else {
				0.0
			},
			width: size.width,
			height: size.height,
		}))
	};
	container(
		iced::widget::sensor(card)
			.key((
				expanded,
				viewport.width.to_bits(),
				viewport.height.to_bits(),
			))
			.on_show(bounds)
			.on_resize(bounds)
			.on_hide(Message::System(SystemMessage::ClockPopoverBounds(
				Rectangle::default(),
			))),
	)
	.width(Fill)
	.height(Fill)
	.align_x(if from_right {
		iced::alignment::Horizontal::Right
	} else {
		iced::alignment::Horizontal::Left
	})
	.align_y(if from_bottom {
		iced::alignment::Vertical::Bottom
	} else {
		iced::alignment::Vertical::Top
	})
	.into()
}

/// The full popup in the dock, with its way back to the condensed view.
fn dock_popup<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let header = row![
		text(TITLE)
			.size(10.5)
			.font(semibold())
			.style(text::secondary)
			.width(Fill),
		small_icon(
			Icon::Shrink,
			"Shrink to the condensed view",
			msg(Action::Shrink)
		),
		small_icon(Icon::Close, "Close", msg(Action::Close)),
	]
	.spacing(2)
	.padding(Padding {
		left: 6.0,
		bottom: 4.0,
		..Default::default()
	})
	.align_y(Alignment::Center);
	let width = (metrics.size.width).min(CARD_WIDTH);
	container(column![
		header,
		controls::scrollable(content(state, Place::Dock, width - CARD_PADDING * 2.0))
	])
	.width(Length::Fixed(width))
	.max_height((metrics.size.height - 8.0).max(160.0))
	.padding(CARD_PADDING)
	.style(clock_surface)
	.into()
}

/// The rail and the dial, and the chosen tool below them, `width` wide.
fn content<'a>(state: &'a State, place: Place, width: f32) -> Element<'a, Message> {
	let tab = state.timekeeping.tab;
	let rail = column(Tab::ALL.map(|each| rail_button(state, each, tab == each))).spacing(RAIL_GAP);
	// As tall as the rail, unless a narrow panel has not the room.
	let side = DIAL.min(width - RAIL_BUTTON - 8.0).max(60.0);
	let dial = iced::widget::canvas(StatusDial::new(state, tab))
		.width(side)
		.height(side);
	let mut dial_area = column![dial].align_x(Alignment::Center).width(Fill);
	if tab == Tab::World {
		dial_area = dial_area.push(
			controls::toggler(state.timekeeping.show_schedule)
				.label("Show time intervals")
				.text_size(SMALL)
				.size(14)
				.spacing(6)
				.on_toggle(|show| msg(Action::ShowSchedule(show))),
		);
	}
	let top = row![rail, dial_area].spacing(8).align_y(Alignment::Start);
	let picker = PICKER_DIAL.min(width - 16.0).max(80.0);
	let pane = match tab {
		Tab::Stopwatch => stopwatch_pane(state),
		Tab::Timer => timer_pane(state, picker),
		Tab::Alarm => alarm_pane(state, place, picker),
		Tab::World => world_pane(state, place),
	};
	column![top, pane].spacing(10).width(Fill).into()
}

/// The colour that stands for a tool, taken from the More menu's tiles.
fn tab_color(tab: Tab, dark: bool) -> Color {
	match tab {
		Tab::Stopwatch => Item::Notepad.color(dark),
		Tab::Timer => Item::Notes.color(dark),
		Tab::Alarm => alarm_color(dark),
		Tab::World => Item::Travel.color(dark),
	}
}

/// The needles' purple, lifted a little on a dark theme to read as text.
fn alarm_color(dark: bool) -> Color {
	if dark {
		Item::BrainDump.color(true)
	} else {
		colors::ALARM
	}
}

fn tab_icon(tab: Tab) -> Icon {
	match tab {
		Tab::Stopwatch => Icon::Stopwatch,
		Tab::Timer => Icon::Hourglass,
		Tab::Alarm => Icon::Alarm,
		Tab::World => Icon::Globe,
	}
}

/// Whether a tool has something going on, for the dot on its rail button.
fn busy(state: &State, tab: Tab) -> bool {
	let library = &state.timekeeping.library;
	match tab {
		Tab::Stopwatch => library.stopwatch.running(),
		Tab::Timer => library.timers.iter().any(Timer::running),
		Tab::Alarm => !state.alarms.is_empty(),
		Tab::World => false,
	}
}

fn rail_button<'a>(state: &State, tab: Tab, on: bool) -> Element<'a, Message> {
	let icon = icon(tab_icon(tab), 20.0, Tint::Tab(tab, on));
	let face: Element<'a, Message> = if busy(state, tab) {
		let dot = container(Space::new().width(6).height(6)).style(move |theme: &Theme| {
			container::Style {
				background: Some(tab_color(tab, is_dark(theme)).into()),
				border: Border {
					radius: 3.0.into(),
					..Border::default()
				},
				..Default::default()
			}
		});
		stack![
			container(icon).center(RAIL_BUTTON),
			container(dot)
				.width(Fill)
				.padding(Padding {
					top: 5.0,
					right: 5.0,
					..Default::default()
				})
				.align_right(Fill),
		]
		.into()
	} else {
		container(icon).center(RAIL_BUTTON).into()
	};
	iced::widget::tooltip(
		button(face)
			.width(RAIL_BUTTON)
			.height(RAIL_BUTTON)
			.padding(0)
			.on_press(msg(Action::Tab(tab)))
			.style(move |theme: &Theme, status| {
				let tint = tab_color(tab, is_dark(theme));
				let card = controls::card_color(theme).color;
				let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
				button::Style {
					background: if on {
						Some(iced::theme::palette::mix(card, tint, 0.2).into())
					} else if hovered {
						Some(lightened(theme.extended_palette().background.weak.color).into())
					} else {
						None
					},
					border: Border {
						radius: 9.0.into(),
						..Border::default()
					},
					..Default::default()
				}
			}),
		text(tab.label()).size(12),
		iced::widget::tooltip::Position::Right,
	)
	.style(controls::surface)
	.into()
}

// ───────────────────────────── the tools ─────────────────────────────

fn stopwatch_pane<'a>(state: &'a State) -> Element<'a, Message> {
	let watch = &state.timekeeping.library.stopwatch;
	let now = crate::clock::utc_now();
	let running = watch.running();
	let left = if running {
		wide(
			Icon::Flag,
			"Lap",
			Some(msg(Action::StopwatchLap)),
			Look::Secondary,
		)
	} else {
		wide(
			Icon::Reset,
			"Reset",
			(!watch.is_reset()).then(|| msg(Action::StopwatchReset)),
			Look::Secondary,
		)
	};
	let right = if running {
		wide(
			Icon::Pause,
			"Stop",
			Some(msg(Action::StopwatchToggle)),
			Look::Danger,
		)
	} else {
		wide(
			Icon::Play,
			if watch.is_reset() { "Start" } else { "Resume" },
			Some(msg(Action::StopwatchToggle)),
			Look::Primary,
		)
	};
	let buttons = row![left, right].spacing(6);
	let pane = column![buttons, timer_presets()].spacing(8);
	if watch.laps.is_empty() && !running {
		return pane.into();
	}
	let laps = column![lap_row(
		format!("Lap {}", watch.laps.len() + 1),
		watch.current_lap_ms(now),
		watch.elapsed_ms(now),
		LapMark::Running,
	)]
	.extend(finished_laps(watch));
	pane.push(container(controls::scrollable(laps)).max_height(LAPS_HEIGHT))
		.into()
}

fn finished_laps(watch: &Stopwatch) -> impl Iterator<Item = Element<'_, Message>> {
	let lengths = watch.lap_lengths();
	let (best, worst) = if lengths.len() >= 2 {
		(lengths.iter().min().copied(), lengths.iter().max().copied())
	} else {
		(None, None)
	};
	watch
		.laps
		.iter()
		.zip(lengths)
		.enumerate()
		.rev()
		.map(move |(index, (&total, length))| {
			let mark = if Some(length) == best {
				LapMark::Best
			} else if Some(length) == worst {
				LapMark::Worst
			} else {
				LapMark::Plain
			};
			lap_row(format!("Lap {}", index + 1), length, total, mark)
		})
}

#[derive(Clone, Copy, PartialEq)]
enum LapMark {
	Running,
	Best,
	Worst,
	Plain,
}

fn lap_row<'a>(name: String, length: i64, total: i64, mark: LapMark) -> Element<'a, Message> {
	let length = text(model::stopwatch_label(length))
		.size(12.5)
		.width(Fill)
		.align_x(iced::alignment::Horizontal::Right)
		.style(move |theme: &Theme| {
			let palette = theme.extended_palette();
			text::Style {
				color: match mark {
					LapMark::Best => Some(palette.success.base.color),
					LapMark::Worst => Some(palette.danger.base.color),
					LapMark::Running => Some(muted(theme)),
					LapMark::Plain => None,
				},
			}
		});
	container(
		row![
			text(name)
				.size(12.5)
				.width(Length::Fixed(56.0))
				.style(move |theme: &Theme| text::Style {
					color: (mark == LapMark::Running).then(|| muted(theme)),
				}),
			length,
			text(model::stopwatch_label(total))
				.size(12.5)
				.width(Fill)
				.align_x(iced::alignment::Horizontal::Right)
				.style(text::secondary),
		]
		.spacing(6),
	)
	.padding([4, 6])
	.style(move |theme: &Theme| container::Style {
		background: (mark == LapMark::Running).then(|| {
			iced::theme::palette::mix(
				lightened(theme.extended_palette().background.weak.color),
				tab_color(Tab::Stopwatch, is_dark(theme)),
				0.14,
			)
			.into()
		}),
		border: Border::default().rounded(controls::RADIUS_ROW),
		..Default::default()
	})
	.into()
}

fn timer_presets<'a>() -> Element<'a, Message> {
	let mut presets = row![quick_add_label()]
		.spacing(4)
		.align_y(Alignment::Center);
	for minutes in [1, 3, 5, 10, 25, 60] {
		presets = presets.push(labelled_small(
			if minutes < 60 {
				format!("{minutes}m")
			} else {
				"1h".to_owned()
			},
			msg(Action::Preset(minutes)),
			Look::Secondary,
		));
	}
	presets.wrap().into()
}

fn timer_pane<'a>(state: &'a State, dial: f32) -> Element<'a, Message> {
	let clock = &state.timekeeping;
	let now = crate::clock::utc_now();
	let mut list = column![].spacing(5);
	for timer in &clock.library.timers {
		list = list.push(timer_card(state, timer, now, dial < PICKER_DIAL));
	}
	let draft = &clock.timer_draft;
	let picker = clock_dial::picker(
		clock_dial::Spec {
			day_night: false,
			seconds: true,
			time_format: state.config.appearance.time_format,
			dial,
			step_chosen: true,
			compact: dial < PICKER_DIAL,
		},
		(draft.hours, draft.minutes, draft.seconds),
		draft.unit,
		|hours, minutes, seconds| msg(Action::Draft(hours, minutes, seconds)),
		|unit| msg(Action::DraftUnit(unit)),
	);
	let start = row![
		controls::text_input("Label", &draft.label)
			.on_input(|label| msg(Action::DraftLabel(label)))
			.on_submit(msg(Action::Start))
			.size(SMALL + 1.0)
			.width(Fill),
		labelled(
			Icon::Play,
			"Start",
			(draft.ms() > 0).then(|| msg(Action::Start)),
			Look::Primary
		),
	]
	.spacing(6)
	.align_y(Alignment::Center);
	let mut pane = column![].spacing(8);
	if !clock.library.timers.is_empty() {
		pane = pane.push(list).push(divider());
	}
	pane.push(timer_presets())
		.push(container(picker).center_x(Fill))
		.push(start)
		.into()
}

fn timer_card<'a>(
	state: &State,
	timer: &Timer,
	now: DateTime<Utc>,
	narrow: bool,
) -> Element<'a, Message> {
	let id = timer.id;
	let done = timer.is_done(now);
	let running = timer.running() && !done;
	let name = timer_name(timer);
	let status = if done {
		"Time's up".to_owned()
	} else if running {
		timer.ends_at().map_or_else(String::new, |end| {
			format!(
				"Ends {}",
				crate::calendar::time_format::clock(
					end.with_timezone(&Local),
					state.config.appearance.time_format
				)
			)
		})
	} else {
		"Paused".to_owned()
	};
	let detail = if timer.label.trim().is_empty() {
		status
	} else {
		format!("{name} · {status}")
	};
	let trailing: Vec<Element<'a, Message>> = if done {
		vec![
			labelled_small("Stop", msg(Action::StopRinging), Look::Primary),
			labelled_small("+1m", msg(Action::TimerMore(id)), Look::Secondary),
		]
	} else {
		vec![
			labelled_small("+1m", msg(Action::TimerMore(id)), Look::Secondary),
			icon_button(
				if running { Icon::Pause } else { Icon::Play },
				if running { "Pause" } else { "Resume" },
				Some(msg(Action::TimerToggle(id))),
				if running {
					Look::Secondary
				} else {
					Look::Primary
				},
			),
			icon_button(
				Icon::Close,
				"Remove",
				Some(msg(Action::TimerRemove(id))),
				Look::Ghost,
			),
		]
	};
	let laps: Option<Element<'a, Message>> = (!timer.laps.is_empty()).then(|| {
		row(timer
			.lap_lengths()
			.into_iter()
			.enumerate()
			.map(|(index, length)| chip(format!("L{} {}", index + 1, model::timer_label(length)))))
		.spacing(3)
		.wrap()
		.into()
	});
	let focused = state.timekeeping.focused_timer().map(|timer| timer.id) == Some(id);
	item_card(
		Tab::Timer,
		model::timer_label(timer.remaining_ms(now)),
		!running && !done,
		detail,
		trailing,
		Some(timer.left(now)),
		laps,
		done,
		focused,
		Some(msg(Action::TimerFocus(id))),
		narrow,
	)
}

fn timer_name(timer: &Timer) -> String {
	match timer.label.trim() {
		"" => "Timer".to_owned(),
		label => label.to_owned(),
	}
}

fn alarm_pane<'a>(state: &'a State, place: Place, dial: f32) -> Element<'a, Message> {
	let now = crate::clock::now();
	let time_format = state.config.appearance.time_format;
	let mut list = column![].spacing(5);
	let mut alarms: Vec<_> = state.alarms.items().iter().collect();
	alarms.sort_by_key(|alarm| alarm.at);
	let focused = clock::focused_alarm(state, now).map(|alarm| alarm.id);
	for alarm in &alarms {
		let minutes = crate::alarms::minutes_between(now, alarm.at);
		let day = if alarm.at.date_naive() == now.date_naive() {
			"Today".to_owned()
		} else if Some(alarm.at.date_naive()) == now.date_naive().succ_opt() {
			"Tomorrow".to_owned()
		} else {
			alarm.at.format("%a, %b %-d").to_string()
		};
		let name = match alarm.label.trim() {
			"" => "Alarm",
			label => label,
		};
		let detail = format!(
			"{name} · {day} · in {}",
			crate::alarms::compact(minutes.max(0) as u64)
		);
		list = list.push(item_card(
			Tab::Alarm,
			crate::calendar::time_format::clock(alarm.at, time_format),
			false,
			detail,
			vec![icon_button(
				Icon::Close,
				"Delete",
				Some(msg(Action::DeleteAlarm(alarm.id))),
				Look::Ghost,
			)],
			None,
			None,
			false,
			focused == Some(alarm.id),
			(place == Place::Panel).then(|| msg(Action::EditAlarm(alarm.id))),
			dial < PICKER_DIAL,
		));
	}
	let draft = &state.timekeeping.alarm_draft;
	let (hour, minute) = draft.time(now);
	let picker = clock_dial::picker(
		clock_dial::Spec {
			day_night: true,
			seconds: false,
			time_format,
			dial,
			step_chosen: true,
			compact: dial < PICKER_DIAL,
		},
		(hour, minute, 0),
		if draft.unit == Unit::Second {
			Unit::Minute
		} else {
			draft.unit
		},
		|hour, minute, _| msg(Action::AlarmTime(hour, minute)),
		|unit| msg(Action::AlarmUnit(unit)),
	);
	let set = row![
		controls::text_input("Label", &draft.label)
			.on_input(|label| msg(Action::AlarmLabel(label)))
			.on_submit(msg(Action::AlarmSet))
			.size(SMALL + 1.0)
			.width(Fill),
		labelled(
			Icon::Alarm,
			"Set",
			Some(msg(Action::AlarmSet)),
			Look::Primary
		),
	]
	.spacing(6)
	.align_y(Alignment::Center);
	let mut quick = row![quick_add_label()]
		.spacing(4)
		.align_y(Alignment::Center);
	for minutes in [10, 30, 60] {
		quick = quick.push(labelled_small(
			if minutes < 60 {
				format!("+{minutes}m")
			} else {
				"+1h".to_owned()
			},
			msg(Action::AlarmIn(minutes)),
			Look::Secondary,
		));
	}
	// Alarms are placed on the day view, which only the side panel has.
	if place == Place::Panel {
		quick = quick.push(
			button(
				row![
					icon(Icon::Target, 12.0, Tint::Text),
					text("Pick on timeline")
						.size(SMALL)
						.wrapping(text::Wrapping::None),
				]
				.spacing(4)
				.align_y(Alignment::Center),
			)
			.padding([3, 7])
			.on_press(msg(Action::PickOnTimeline))
			.style(controls::secondary),
		);
	}
	let mut pane = column![].spacing(8);
	if !alarms.is_empty() {
		pane = pane.push(list).push(divider());
	}
	pane.push(quick.wrap())
		.push(container(picker).center_x(Fill))
		.push(set)
		.into()
}

fn world_pane<'a>(state: &'a State, place: Place) -> Element<'a, Message> {
	let clock = &state.timekeeping;
	let selected_window = clock.selected_window();
	let now = crate::clock::utc_now();
	let local_midnight = local_midnight();
	let editing = clock.window_form.as_ref().map(|form| form.zone);
	let mut pane = column![].spacing(4);
	if editing.is_none() {
		let name = iana_time_zone::get_timezone()
			.ok()
			.and_then(|name| name.rsplit('/').next().map(|city| city.replace('_', " ")))
			.unwrap_or_default();
		let local_now = crate::clock::now();
		pane = pane.push(zone_row(ZoneRow {
			selected: clock.zone.is_none(),
			day: is_day(chrono::Timelike::hour(&local_now)),
			title: "Local".to_owned(),
			detail: name,
			time: crate::calendar::time_format::clock(
				local_now,
				state.config.appearance.time_format,
			),
			band: Band::local(),
			on_press: msg(Action::ZoneShown(None)),
			trailing: Vec::new(),
		}));
	}
	for zone in &clock.library.zones {
		if editing.is_some_and(|editing| editing != zone.id) {
			continue;
		}
		let Some(time) = model::zone_time(&zone.tz, now) else {
			continue;
		};
		let difference = model::difference(&zone.tz, now);
		let detail = difference
			.map(|difference| format!("{} · {}", difference.day_label(), difference.offset_label()))
			.unwrap_or_default();
		let gutter = clock.library.gutter_zone == Some(zone.id);
		let trailing = if place == Place::Panel {
			vec![
				icon_button(
					Icon::Gutter,
					"Show in the day view",
					Some(msg(Action::Gutter(zone.id))),
					if gutter { Look::Lit } else { Look::Ghost },
				),
				icon_button(
					Icon::Close,
					"Remove",
					Some(msg(Action::RemoveZone(zone.id))),
					Look::Ghost,
				),
			]
		} else {
			vec![icon_button(
				Icon::Close,
				"Remove",
				Some(msg(Action::RemoveZone(zone.id))),
				Look::Ghost,
			)]
		};
		let selected = clock.zone == Some(zone.id);
		pane = pane.push(zone_row(ZoneRow {
			selected: selected && selected_window.is_none(),
			day: is_day(time.hour),
			title: zone.city.clone(),
			detail,
			time: clock_of(time.hour, time.minute, state),
			band: Band::of(
				zone,
				local_midnight,
				selected_window
					.filter(|(owner, _)| owner.id == zone.id)
					.map(|(_, window)| window),
			),
			on_press: msg(Action::ZoneShown(Some(zone.id))),
			trailing,
		}));
		if selected {
			pane = pane.push(windows(state, zone, &time));
		}
	}
	if editing.is_none() {
		let mut cities: Vec<_> = model::CITIES
			.iter()
			.filter(|(_, tz)| !clock.library.zones.iter().any(|zone| zone.tz == *tz))
			.filter_map(|&(name, tz)| {
				Some(CityChoice {
					name,
					offset: model::difference(tz, now)?.minutes,
				})
			})
			.collect();
		cities.sort_by_key(|city| (city.offset, city.name));
		let chosen = cities
			.iter()
			.find(|city| Some(city.name) == clock.city.as_deref())
			.copied();
		pane = pane.push(
			row![
				controls::pick_list(cities, chosen, |city| msg(Action::City(
					city.name.to_owned()
				)))
				.placeholder("City")
				.text_size(SMALL + 1.0)
				.width(Fill),
				labelled(
					Icon::Plus,
					"Add",
					chosen.is_some().then(|| msg(Action::AddCity)),
					Look::Secondary
				),
			]
			.spacing(6)
			.align_y(Alignment::Center)
			.padding(Padding {
				top: 4.0,
				..Default::default()
			}),
		);
	}
	pane.into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CityChoice {
	name: &'static str,
	offset: i32,
}

impl std::fmt::Display for CityChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let hours = self.offset.unsigned_abs() / 60;
		let minutes = self.offset.unsigned_abs() % 60;
		match self.offset.cmp(&0) {
			std::cmp::Ordering::Less => write!(f, "−{hours}")?,
			std::cmp::Ordering::Greater => write!(f, "+{hours}")?,
			std::cmp::Ordering::Equal => write!(f, "0")?,
		}
		if minutes > 0 {
			write!(f, ":{minutes:02}")?;
		}
		write!(f, "  {}", self.name)
	}
}

/// A world clock's time windows, and the form for one, under its row.
fn windows<'a>(state: &'a State, zone: &Zone, time: &model::ZoneTime) -> Element<'a, Message> {
	let clock = &state.timekeeping;
	let mut list = column![].spacing(2);
	let form = clock
		.window_form
		.as_ref()
		.filter(|form| form.zone == zone.id);
	for window in &zone.windows {
		if form.is_some() {
			break;
		}
		list = list.push(window_row(state, zone, window, time));
	}
	match form {
		Some(form) => list = list.push(window_form(state, zone, form)),
		None => {
			list = list.push(
				button(
					row![
						icon(Icon::Plus, 12.0, Tint::Muted),
						text("Add time region").size(SMALL)
					]
					.spacing(5)
					.align_y(Alignment::Center),
				)
				.padding([3, 6])
				.on_press(msg(Action::WindowNew(zone.id)))
				.style(controls::ghost),
			);
		}
	}
	container(list)
		.padding(Padding {
			left: 10.0,
			bottom: 4.0,
			..Default::default()
		})
		.into()
}

fn window_row<'a>(
	state: &State,
	zone: &Zone,
	window: &Window,
	time: &model::ZoneTime,
) -> Element<'a, Message> {
	let color = window.color;
	let selected = state.timekeeping.window == Some(window.id);
	let swatch =
		container(Space::new().width(10).height(10)).style(move |theme: &Theme| container::Style {
			background: Some(window_color(color, is_dark(theme)).into()),
			border: Border {
				radius: 3.0.into(),
				..Border::default()
			},
			..Default::default()
		});
	let mut details = column![
		text(window.label.clone())
			.size(SMALL + 1.0)
			.font(semibold()),
		text(format!("{} {}", window_hours(state, window, 0), zone.city))
			.size(SMALL)
			.style(text::secondary),
	]
	.spacing(2)
	.width(Fill);
	let (status, open) = match model::window_state(window, time) {
		WindowState::Open { left } => (
			format!("Now · {} left", crate::alarms::compact(u64::from(left))),
			true,
		),
		WindowState::Closed { opens_in } => (
			format!("Opens in {}", crate::alarms::compact(u64::from(opens_in))),
			false,
		),
	};
	details = details.push(
		text(status)
			.size(SMALL)
			.style(move |theme: &Theme| text::Style {
				color: Some(if open {
					window_color(color, is_dark(theme))
				} else {
					muted(theme)
				}),
			}),
	);
	if selected {
		let offset =
			model::difference(&zone.tz, crate::clock::utc_now()).map_or(0, |diff| diff.minutes);
		if offset != 0 {
			details = details.push(
				text(format!("{} local", window_hours(state, window, offset)))
					.size(SMALL)
					.style(text::secondary),
			);
		}
		if window.weekdays_only {
			details = details.push(
				text(format!("Weekdays in {}", zone.city))
					.size(SMALL)
					.style(text::secondary),
			);
		}
		if !window.description.is_empty() {
			details = details.push(
				text(window.description.clone())
					.size(SMALL)
					.style(text::secondary),
			);
		}
	}
	let mut face = row![
		button(
			row![
				container(swatch).padding(Padding {
					top: 3.0,
					..Default::default()
				}),
				details,
			]
			.spacing(6)
		)
		.width(Fill)
		.padding([4, 6])
		.on_press(msg(Action::WindowShown(zone.id, window.id)))
		.style(move |theme, status| {
			let mut style = controls::ghost(theme, status);
			if selected {
				let tint = window_color(color, is_dark(theme));
				style.background = Some(
					iced::theme::palette::mix(controls::card_color(theme).color, tint, 0.16).into(),
				);
				style.border.color = tint.scale_alpha(0.55);
				style.border.width = 1.0;
			}
			style
		}),
	]
	.spacing(2)
	.align_y(Alignment::Start);
	if selected {
		face = face
			.push(icon_button(
				Icon::Pencil,
				"Edit",
				Some(msg(Action::WindowEdit(zone.id, window.id))),
				Look::Ghost,
			))
			.push(icon_button(
				Icon::Close,
				"Delete",
				Some(msg(Action::WindowDelete(zone.id, window.id))),
				Look::Ghost,
			));
	}
	face.into()
}

fn window_hours(state: &State, window: &Window, offset: i32) -> String {
	let at = |minute| {
		let minute = (i32::from(minute) - offset).rem_euclid(1_440) as u32;
		clock_of(minute / 60, minute % 60, state)
	};
	format!("{} – {}", at(window.start_min), at(window.end_min))
}

fn window_form<'a>(
	state: &'a State,
	zone: &Zone,
	form: &'a clock::WindowForm,
) -> Element<'a, Message> {
	let time_format = state.config.appearance.time_format;
	let field = |action: fn(String) -> WindowField| {
		move |value: String| msg(Action::WindowField(action(value)))
	};
	let time = |key: &str, value: &str, action: fn(String) -> WindowField| {
		let key = format!("clock-window:{}:{key}", zone.id);
		let open = controls::clock_state(state, &key);
		controls::clock(
			time_format,
			value,
			key,
			open,
			true,
			SMALL + 1.0,
			field(action),
		)
	};
	let hint = window_hint(zone, form, state);
	let colors = row((0..model::WINDOW_COLORS.len() as u8).map(|color| {
		let chosen = form.color == color;
		button(Space::new().width(16).height(16))
			.padding(0)
			.on_press(msg(Action::WindowField(WindowField::Color(color))))
			.style(move |theme: &Theme, _| button::Style {
				background: Some(window_color(color, is_dark(theme)).into()),
				border: Border {
					color: if chosen {
						theme.extended_palette().background.base.text
					} else {
						Color::TRANSPARENT
					},
					width: 2.0,
					radius: 5.0.into(),
				},
				..Default::default()
			})
			.into()
	}))
	.spacing(5);
	let days = button(
		text(if form.weekdays_only {
			"Weekdays"
		} else {
			"Every day"
		})
		.size(SMALL),
	)
	.padding([3, 8])
	.on_press(msg(Action::WindowField(WindowField::WeekdaysOnly(
		!form.weekdays_only,
	))))
	.style(controls::secondary);
	let mut form_column = column![
		controls::text_input("Name", &form.label)
			.on_input(field(WindowField::Label))
			.size(SMALL + 1.0),
		text(format!("Time in {}", zone.city))
			.size(SMALL)
			.style(text::secondary),
		row![
			time("start", &form.start, WindowField::Start),
			text("–").size(SMALL + 1.0).style(text::secondary),
			time("end", &form.end, WindowField::End),
		]
		.spacing(6)
		.align_y(Alignment::Center),
	]
	.spacing(6);
	if let Some(hint) = hint {
		form_column = form_column.push(text(hint).size(SMALL - 0.5).style(text::secondary));
	}
	form_column = form_column
		.push(
			controls::text_input("Description", &form.description)
				.on_input(field(WindowField::Description))
				.size(SMALL + 1.0),
		)
		.push(
			row![colors, Space::new().width(Fill), days]
				.spacing(6)
				.align_y(Alignment::Center),
		)
		.push(
			row![
				Space::new().width(Fill),
				labelled_small("Cancel", msg(Action::WindowCancel), Look::Secondary),
				labelled_small("Save", msg(Action::WindowSave), Look::Primary),
			]
			.spacing(6),
		);
	container(form_column)
		.padding(6)
		.style(controls::card_surface)
		.into()
}

/// What the form's hours are here: `5:00 PM – 1:00 AM here`.
fn window_hint(zone: &Zone, form: &clock::WindowForm, state: &State) -> Option<String> {
	let parse = |text: &str| {
		let time = zenosyne_core::alarms::parse_time(text)?;
		Some((chrono::Timelike::hour(&time) * 60 + chrono::Timelike::minute(&time)) as u16)
	};
	let window = Window {
		id: 0,
		label: String::new(),
		description: String::new(),
		start_min: parse(&form.start)?,
		end_min: parse(&form.end)?,
		weekdays_only: false,
		color: 0,
	};
	let mut runs = model::local_runs(&zone.tz, &window, local_midnight());
	// A window that runs over the local midnight comes back as two runs.
	if runs.len() == 2 && runs[0].0 == 0 && runs[1].1 == 1_440 {
		runs = vec![(runs[1].0, runs[0].1)];
	}
	let at = |minutes: u16| clock_of(u32::from(minutes / 60 % 24), u32::from(minutes % 60), state);
	let spans: Vec<String> = runs
		.iter()
		.map(|&(start, end)| format!("{} – {}", at(start), at(end)))
		.collect();
	(!spans.is_empty()).then(|| format!("{} here", spans.join(", ")))
}

struct ZoneRow {
	selected: bool,
	day: bool,
	title: String,
	detail: String,
	time: String,
	band: Band,
	on_press: Message,
	trailing: Vec<Element<'static, Message>>,
}

fn zone_row<'a>(zone: ZoneRow) -> Element<'a, Message> {
	let ZoneRow {
		selected,
		day,
		title,
		detail,
		time,
		band,
		on_press,
		trailing,
	} = zone;
	let detail = text(detail)
		.size(SMALL)
		.wrapping(text::Wrapping::None)
		.style(|theme| text::Style {
			color: Some(muted(theme)),
		});
	let mut line = row![
		icon(
			if day { Icon::Sun } else { Icon::Moon },
			13.0,
			Tint::Sky(day)
		),
		column![
			text(title)
				.size(SMALL + 1.5)
				.font(semibold())
				.wrapping(text::Wrapping::None),
			container(detail).clip(true),
		]
		.width(Fill),
		text(time).size(16.0),
	]
	.spacing(6)
	.align_y(Alignment::Center);
	for button in trailing {
		line = line.push(button);
	}
	let face = column![line, iced::widget::canvas(band).width(Fill).height(5)].spacing(3);
	button(face)
		.width(Fill)
		.padding([4, 6])
		.on_press(on_press)
		.style(move |theme: &Theme, status| {
			let palette = theme.extended_palette();
			let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
			button::Style {
				background: (selected || hovered)
					.then(|| lightened(palette.background.weak.color).into()),
				text_color: palette.background.base.text,
				border: Border {
					color: if selected {
						tab_color(Tab::World, palette.is_dark).scale_alpha(0.55)
					} else {
						Color::TRANSPARENT
					},
					width: 1.0,
					radius: controls::RADIUS_ROW.into(),
				},
				..Default::default()
			}
		})
		.into()
}

// ───────────────────────────── shared pieces ─────────────────────────────

/// One timer or alarm: a big reading, what it is beside it, and its buttons.
/// Timers and alarms look alike, each in its own tool's colour.
#[allow(clippy::too_many_arguments)]
fn item_card<'a>(
	tab: Tab,
	reading: String,
	faded: bool,
	detail: String,
	trailing: Vec<Element<'a, Message>>,
	left: Option<f32>,
	below: Option<Element<'a, Message>>,
	ringing: bool,
	focused: bool,
	on_press: Option<Message>,
	narrow: bool,
) -> Element<'a, Message> {
	let reading = text(reading)
		.size(20.0)
		.style(move |theme: &Theme| text::Style {
			color: if ringing {
				Some(alarm_color(is_dark(theme)))
			} else if faded {
				Some(muted(theme))
			} else {
				None
			},
		});
	let mut top = row![
		column![
			reading,
			text(detail)
				.size(SMALL)
				.wrapping(text::Wrapping::None)
				.style(text::secondary)
		]
		.width(Fill),
	]
	.spacing(4)
	.align_y(Alignment::Center);
	// On a narrow panel the buttons get a row of their own, under the
	// reading rather than over it.
	let mut buttons = row![Space::new().width(Fill)].spacing(4);
	for button in trailing {
		if narrow {
			buttons = buttons.push(button);
		} else {
			top = top.push(button);
		}
	}
	let mut body = column![top].spacing(4).width(Fill);
	if narrow {
		body = body.push(buttons);
	}
	if let Some(left) = left {
		body = body.push(
			iced::widget::canvas(Bar { left, tab })
				.width(Fill)
				.height(3),
		);
	}
	if let Some(below) = below {
		body = body.push(below);
	}
	let mark = container(Space::new().width(3).height(Fill)).style(move |theme: &Theme| {
		container::Style {
			background: Some(tab_color(tab, is_dark(theme)).into()),
			border: Border {
				radius: 2.0.into(),
				..Border::default()
			},
			..Default::default()
		}
	});
	let card = container(row![mark, body].spacing(8).height(Length::Shrink))
		.padding([6, 8])
		.width(Fill)
		.style(move |theme: &Theme| {
			let palette = theme.extended_palette();
			container::Style {
				background: Some(
					if ringing {
						iced::theme::palette::mix(
							lightened(palette.background.weak.color),
							alarm_color(palette.is_dark),
							0.18,
						)
					} else {
						lightened(palette.background.weak.color)
					}
					.into(),
				),
				border: Border {
					color: if ringing {
						alarm_color(palette.is_dark)
					} else if focused {
						tab_color(tab, palette.is_dark).scale_alpha(0.55)
					} else {
						Color::TRANSPARENT
					},
					width: 1.0,
					radius: controls::RADIUS_ROW.into(),
				},
				..Default::default()
			}
		});
	match on_press {
		Some(message) => mouse_area(card)
			.on_press(message)
			.interaction(mouse::Interaction::Pointer)
			.into(),
		None => card.into(),
	}
}

fn divider<'a>() -> Element<'a, Message> {
	container(iced::widget::rule::horizontal(1))
		.padding([2, 2])
		.into()
}

fn quick_add_label<'a>() -> Element<'a, Message> {
	text("Quick add")
		.size(SMALL)
		.wrapping(text::Wrapping::None)
		.style(text::secondary)
		.into()
}

fn lightened(color: Color) -> Color {
	iced::theme::palette::mix(color, Color::WHITE, 0.045)
}

fn clock_surface(theme: &Theme) -> container::Style {
	container::Style {
		background: Some(lightened(controls::card_color(theme).color).into()),
		..controls::surface(theme)
	}
}

fn chip<'a>(label: String) -> Element<'a, Message> {
	container(text(label).size(10.5).style(text::secondary))
		.padding([0, 5])
		.style(|theme: &Theme| container::Style {
			background: Some(theme.extended_palette().background.strong.color.into()),
			border: Border {
				radius: 4.0.into(),
				..Border::default()
			},
			..Default::default()
		})
		.into()
}

/// How a button looks, and so what colour a picture on it is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
	Primary,
	Secondary,
	Danger,
	Ghost,
	/// Lit, for a toggle that is on.
	Lit,
}

impl Look {
	fn style(self) -> fn(&Theme, button::Status) -> button::Style {
		match self {
			Self::Primary => controls::primary,
			Self::Secondary => controls::secondary,
			Self::Danger => controls::danger,
			Self::Ghost => controls::ghost,
			Self::Lit => controls::subtle_primary,
		}
	}

	fn tint(self) -> Tint {
		match self {
			Self::Primary => Tint::OnPrimary,
			Self::Danger => Tint::OnDanger,
			Self::Lit => Tint::Accent,
			Self::Secondary | Self::Ghost => Tint::Text,
		}
	}
}

/// A button as wide as it is allowed, with a picture before its label.
fn wide<'a>(
	picture: Icon,
	label: &'a str,
	message: Option<Message>,
	look: Look,
) -> Element<'a, Message> {
	button(
		container(
			row![icon(picture, 14.0, look.tint()), text(label).size(13.0)]
				.spacing(6)
				.align_y(Alignment::Center),
		)
		.center_x(Fill)
		.center_y(Fill),
	)
	.width(Fill)
	.height(32)
	.padding([0, 8])
	.on_press_maybe(message)
	.style(look.style())
	.into()
}

/// A button with a picture before its label.
fn labelled<'a>(
	picture: Icon,
	label: &'a str,
	message: Option<Message>,
	look: Look,
) -> Element<'a, Message> {
	button(
		row![
			icon(picture, 13.0, look.tint()),
			text(label).size(SMALL + 1.0)
		]
		.spacing(5)
		.align_y(Alignment::Center),
	)
	.padding([4, 9])
	.on_press_maybe(message)
	.style(look.style())
	.into()
}

/// A short text button.
fn labelled_small<'a>(
	label: impl text::IntoFragment<'a>,
	message: Message,
	look: Look,
) -> Element<'a, Message> {
	button(text(label).size(SMALL))
		.padding([3, 7])
		.on_press(message)
		.style(look.style())
		.into()
}

/// A square button with only a picture, named in its tooltip.
fn icon_button<'a>(
	picture: Icon,
	label: &'static str,
	message: Option<Message>,
	look: Look,
) -> Element<'a, Message> {
	iced::widget::tooltip(
		button(container(icon(picture, 13.0, look.tint())).center(24))
			.width(24)
			.height(24)
			.padding(0)
			.on_press_maybe(message)
			.style(look.style()),
		text(label).size(12),
		iced::widget::tooltip::Position::Top,
	)
	.style(controls::surface)
	.into()
}

/// The small header buttons of the dock's popup and condensed view.
fn small_icon<'a>(picture: Icon, label: &'static str, message: Message) -> Element<'a, Message> {
	iced::widget::tooltip(
		button(container(icon(picture, 13.0, Tint::Muted)).center(20))
			.width(20)
			.height(20)
			.padding(0)
			.on_press(message)
			.style(controls::ghost),
		text(label).size(12),
		iced::widget::tooltip::Position::Bottom,
	)
	.style(controls::surface)
	.into()
}

fn semibold() -> Font {
	Font {
		weight: Weight::Semibold,
		..Font::DEFAULT
	}
}

fn is_dark(theme: &Theme) -> bool {
	theme.extended_palette().is_dark
}

fn muted(theme: &Theme) -> Color {
	theme
		.extended_palette()
		.background
		.base
		.text
		.scale_alpha(0.62)
}

fn window_color(index: u8, dark: bool) -> Color {
	let (light, night) = model::WINDOW_COLORS[usize::from(index) % model::WINDOW_COLORS.len()];
	let rgb = if dark { night } else { light };
	Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const DAY_START: u32 = 7;
const NIGHT_START: u32 = DAY_START + 12;

fn is_day(hour: u32) -> bool {
	(DAY_START..NIGHT_START).contains(&hour)
}

/// A city's hour and minute, written the way this computer's clock is.
fn clock_of(hour: u32, minute: u32, state: &State) -> String {
	let time = chrono::NaiveTime::from_hms_opt(hour % 24, minute % 60, 0).unwrap_or_default();
	controls::clock_caption(time, state.config.appearance.time_format)
}

/// The start of today here, as an instant.
fn local_midnight() -> DateTime<Utc> {
	let today = crate::clock::now().date_naive();
	zenosyne_core::alarms::local_at(today, chrono::NaiveTime::MIN)
		.map(|midnight| midnight.with_timezone(&Utc))
		.unwrap_or_else(crate::clock::utc_now)
}

// ───────────────────────────── the condensed view ─────────────────────────────

/// One line of the condensed view.
struct Line {
	tab: Tab,
	/// A window's own colour, for a time window.
	color: Option<u8>,
	label: String,
	reading: String,
	left: Option<f32>,
	control: Option<(Icon, &'static str, Message)>,
	ringing: bool,
	on_press: Message,
}

fn lines(state: &State, ringing: bool) -> Vec<Line> {
	let clock = &state.timekeeping;
	let library = &clock.library;
	let now = crate::clock::utc_now();
	let mut lines = Vec::new();
	for timer in library.timers.iter().filter(|timer| timer.is_done(now)) {
		lines.push(Line {
			tab: Tab::Timer,
			color: None,
			label: timer_name(timer),
			reading: model::timer_label(0),
			left: None,
			control: Some((Icon::Close, "Stop", msg(Action::StopRinging))),
			ringing: true,
			on_press: msg(Action::Expand(Some(Tab::Timer))),
		});
	}
	if state.alarm_active && !clock.timer_finished(now) && ringing {
		lines.push(Line {
			tab: Tab::Alarm,
			color: None,
			label: "Alarm".to_owned(),
			reading: String::new(),
			left: None,
			control: Some((Icon::Close, "Stop", msg(Action::StopRinging))),
			ringing: true,
			on_press: msg(Action::Expand(Some(Tab::Alarm))),
		});
	}
	let mut timers: Vec<&Timer> = library
		.timers
		.iter()
		.filter(|timer| !timer.is_done(now))
		.collect();
	timers.sort_by_key(|timer| (!timer.running(), timer.remaining_ms(now)));
	for timer in timers {
		let running = timer.running();
		lines.push(Line {
			tab: Tab::Timer,
			color: None,
			label: timer_name(timer),
			reading: model::timer_label(timer.remaining_ms(now)),
			left: Some(timer.left(now)),
			control: Some(if running {
				(Icon::Pause, "Pause", msg(Action::TimerToggle(timer.id)))
			} else {
				(Icon::Play, "Resume", msg(Action::TimerToggle(timer.id)))
			}),
			ringing: false,
			on_press: msg(Action::Expand(Some(Tab::Timer))),
		});
	}
	let local = crate::clock::now();
	let mut alarms: Vec<_> = state.alarms.items().iter().collect();
	alarms.sort_by_key(|alarm| alarm.at);
	for alarm in alarms.into_iter().take(2) {
		let minutes = crate::alarms::minutes_between(local, alarm.at).max(0) as u64;
		let time =
			crate::calendar::time_format::clock(alarm.at, state.config.appearance.time_format);
		lines.push(Line {
			tab: Tab::Alarm,
			color: None,
			label: Tab::Alarm.label().to_owned(),
			reading: format!("{} until {time}", crate::alarms::compact(minutes)),
			left: None,
			control: None,
			ringing: false,
			on_press: msg(Action::Expand(Some(Tab::Alarm))),
		});
	}
	for zone in &library.zones {
		let Some(time) = model::zone_time(&zone.tz, now) else {
			continue;
		};
		for window in &zone.windows {
			if let WindowState::Open { left } = model::window_state(window, &time) {
				lines.push(Line {
					tab: Tab::World,
					color: Some(window.color),
					label: window.label.clone(),
					reading: format!("{} left", crate::alarms::compact(u64::from(left))),
					left: None,
					control: None,
					ringing: false,
					on_press: msg(Action::WindowShown(zone.id, window.id)),
				});
			}
		}
	}
	let watch = &library.stopwatch;
	if !watch.is_reset() {
		let running = watch.running();
		lines.push(Line {
			tab: Tab::Stopwatch,
			color: None,
			label: if watch.laps.is_empty() {
				Tab::Stopwatch.label().to_owned()
			} else {
				format!("Lap {}", watch.laps.len() + 1)
			},
			reading: model::stopwatch_label(watch.elapsed_ms(now)),
			left: None,
			control: Some(if running {
				(Icon::Flag, "Lap", msg(Action::StopwatchLap))
			} else {
				(Icon::Play, "Resume", msg(Action::StopwatchToggle))
			}),
			ringing: false,
			on_press: msg(Action::Expand(Some(Tab::Stopwatch))),
		});
	}
	lines
}

/// The dock's condensed view: what is running, at a glance.
fn condensed<'a>(state: &'a State, ringing: bool) -> Element<'a, Message> {
	let header = row![
		text(if ringing { "Ringing" } else { TITLE })
			.size(10.5)
			.font(semibold())
			.style(text::secondary)
			.width(Fill),
		small_icon(
			Icon::Expand,
			"Open the full view",
			msg(Action::Expand(None))
		),
	]
	.spacing(2)
	.padding(Padding {
		left: 8.0,
		top: 3.0,
		right: 3.0,
		..Default::default()
	})
	.align_y(Alignment::Center);
	let lines = lines(state, ringing);
	let body: Element<'a, Message> = if lines.is_empty() {
		row![
			labelled_small(
				Tab::Stopwatch.label(),
				msg(Action::StopwatchToggle),
				Look::Secondary
			),
			labelled_small("5m", msg(Action::Preset(5)), Look::Secondary),
			labelled_small("25m", msg(Action::Preset(25)), Look::Secondary),
			labelled_small(
				"Alarm",
				msg(Action::Expand(Some(Tab::Alarm))),
				Look::Secondary
			),
		]
		.spacing(4)
		.wrap()
		.into()
	} else {
		let watch = &state.timekeeping.library.stopwatch;
		column(lines.into_iter().map(condensed_line))
			.spacing(1)
			.extend(finished_laps(watch))
			.into()
	};
	let body = container(controls::scrollable(body))
		.padding([2, 4])
		.max_height(CONDENSED_BODY_HEIGHT);
	let card = container(column![header, body].spacing(2))
		.width(Length::Fixed(CONDENSED_WIDTH))
		.padding(Padding {
			bottom: 4.0,
			..Default::default()
		})
		.style(move |theme: &Theme| {
			let style = clock_surface(theme);
			if ringing {
				container::Style {
					border: Border {
						color: alarm_color(is_dark(theme)),
						width: 2.0,
						..style.border
					},
					..style
				}
			} else {
				style
			}
		});
	mouse_area(card)
		.on_enter(msg(Action::CardHovered(true)))
		.on_exit(msg(Action::CardHovered(false)))
		.into()
}

fn condensed_line<'a>(line: Line) -> Element<'a, Message> {
	let Line {
		tab,
		color,
		label,
		reading,
		left,
		control,
		ringing,
		on_press,
	} = line;
	let tint = move |theme: &Theme| match color {
		Some(color) => window_color(color, is_dark(theme)),
		None => tab_color(tab, is_dark(theme)),
	};
	let control: Element<'a, Message> = match control {
		Some((picture, name, message)) => small_icon(picture, name, message),
		None => Space::new().width(20).into(),
	};
	let upcoming_alarm = tab == Tab::Alarm && !ringing;
	let reading = text(reading)
		.size(if color.is_some() || upcoming_alarm {
			12.0
		} else {
			15.0
		})
		.width(if upcoming_alarm { Fill } else { Length::Shrink })
		.align_x(iced::alignment::Horizontal::Right)
		.style(move |theme: &Theme| text::Style {
			color: if ringing {
				Some(alarm_color(is_dark(theme)))
			} else {
				color.is_some().then(|| tint(theme))
			},
		});
	let mut face = column![
		row![
			icon(tab_icon(tab), 13.0, Tint::Custom(color, tab)),
			text(label)
				.size(SMALL)
				.wrapping(text::Wrapping::None)
				.style(text::secondary)
				.width(if upcoming_alarm { Length::Shrink } else { Fill }),
			reading,
			control,
		]
		.spacing(6)
		.align_y(Alignment::Center)
	];
	if let Some(left) = left {
		face = face.push(
			container(
				iced::widget::canvas(Bar { left, tab })
					.width(Fill)
					.height(2),
			)
			.padding(Padding {
				left: 19.0,
				right: 26.0,
				..Default::default()
			}),
		);
	}
	button(face)
		.width(Fill)
		.padding([3, 4])
		.on_press(on_press)
		.style(move |theme: &Theme, status| {
			let palette = theme.extended_palette();
			let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
			button::Style {
				background: if ringing {
					Some(
						iced::theme::palette::mix(
							controls::card_color(theme).color,
							alarm_color(palette.is_dark),
							0.18,
						)
						.into(),
					)
				} else {
					hovered.then(|| palette.background.weak.color.into())
				},
				text_color: palette.background.base.text,
				border: Border {
					radius: 6.0.into(),
					..Border::default()
				},
				..Default::default()
			}
		})
		.into()
}

/// How much of the nav icon's face is swept: what is left of the soonest
/// timer, else the stopwatch's current minute, else how near the next alarm
/// is within the hour. `None` when nothing is going on.
pub fn sweep(state: &State) -> Option<f32> {
	if !clock::active(state) {
		return None;
	}
	if clock::ringing(state) {
		return Some(1.0);
	}
	let library = &state.timekeeping.library;
	let now = crate::clock::utc_now();
	let soonest = library
		.timers
		.iter()
		.filter(|timer| timer.running())
		.min_by_key(|timer| timer.remaining_ms(now));
	if let Some(timer) = soonest {
		return Some(timer.left(now));
	}
	if library.stopwatch.running() {
		return Some((library.stopwatch.elapsed_ms(now) % 60_000) as f32 / 60_000.0);
	}
	let next = state.alarms.items().iter().map(|alarm| alarm.at).min()?;
	let minutes = crate::alarms::minutes_between(crate::clock::now(), next);
	Some((minutes as f32 / 60.0).clamp(0.04, 1.0))
}

// ───────────────────────────── drawing ─────────────────────────────

/// A progress bar in a tool's colour: what is `left` of a timer.
struct Bar {
	left: f32,
	tab: Tab,
}

impl canvas::Program<Message> for Bar {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let radius = (bounds.height / 2.0).into();
		frame.fill(
			&Path::rounded_rectangle(Point::ORIGIN, bounds.size(), radius),
			theme.extended_palette().background.strong.color,
		);
		let width = bounds.width * self.left.clamp(0.0, 1.0);
		if width > 0.5 {
			frame.fill(
				&Path::rounded_rectangle(Point::ORIGIN, Size::new(width, bounds.height), radius),
				tab_color(self.tab, is_dark(theme)),
			);
		}
		vec![frame.into_geometry()]
	}
}

/// A world clock's day lined up with the local one: bright through the
/// city's working hours, dim while it is awake, dark at night, with its time
/// windows over it and the red tick of now.
struct Band {
	/// For each local hour: 2 at work, 1 awake, 0 asleep, in the city.
	hours: [u8; 24],
	/// Its windows, as minutes into the local day, and their colours.
	runs: Vec<(u16, u16, u8)>,
	now: f32,
}

impl Band {
	fn local() -> Self {
		Self {
			hours: std::array::from_fn(|hour| hour_kind(hour as u32)),
			runs: Vec::new(),
			now: chrono::Timelike::num_seconds_from_midnight(&crate::clock::now()) as f32 / 60.0,
		}
	}

	fn of(zone: &Zone, midnight: DateTime<Utc>, window: Option<&Window>) -> Self {
		let hours = std::array::from_fn(|hour| {
			let at = midnight + chrono::Duration::minutes(hour as i64 * 60 + 30);
			model::zone_time(&zone.tz, at).map_or(0, |time| hour_kind(time.hour))
		});
		let runs = window
			.into_iter()
			.flat_map(|window| {
				model::local_runs(&zone.tz, window, midnight)
					.into_iter()
					.map(|(start, end)| (start, end, window.color))
			})
			.collect();
		Self {
			runs,
			..Self::local()
		}
		.with_hours(hours)
	}

	fn with_hours(mut self, hours: [u8; 24]) -> Self {
		self.hours = hours;
		self
	}
}

fn hour_kind(hour: u32) -> u8 {
	if (9..17).contains(&hour) {
		2
	} else if (7..23).contains(&hour) {
		1
	} else {
		0
	}
}

impl canvas::Program<Message> for Band {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		let dark = palette.is_dark;
		let world = tab_color(Tab::World, dark);
		let base = palette.background.strong.color;
		let hour = bounds.width / 24.0;
		for (index, kind) in self.hours.iter().enumerate() {
			let color = match kind {
				2 => iced::theme::palette::mix(base, world, 0.55),
				1 => iced::theme::palette::mix(base, world, 0.2),
				_ => base,
			};
			frame.fill_rectangle(
				Point::new(index as f32 * hour, 0.0),
				Size::new(hour + 0.5, bounds.height),
				color,
			);
		}
		let minute = bounds.width / 1_440.0;
		for &(start, end, color) in &self.runs {
			frame.fill_rectangle(
				Point::new(f32::from(start) * minute, 0.0),
				Size::new(f32::from(end - start) * minute, bounds.height),
				window_color(color, dark),
			);
		}
		frame.fill_rectangle(
			Point::new(self.now * minute - 1.0, 0.0),
			Size::new(2.0, bounds.height),
			colors::NEEDLE,
		);
		vec![frame.into_geometry()]
	}
}

/// What the dial shows for the chosen tool.
enum StatusDial {
	Stopwatch {
		reading: String,
		/// How far through the current minute it is.
		minute: f32,
	},
	Timer {
		reading: String,
		left: Option<f32>,
		done: bool,
	},
	Alarm {
		/// `in 46m`, for the next alarm.
		headline: Option<String>,
		/// The label of the alarm in the center of the dial, if it has one.
		detail: String,
		now: f32,
		/// Minutes into the day of the focused alarm, if it is within a day.
		focused: Option<f32>,
		/// Every alarm within the next day.
		marks: Vec<f32>,
		twenty_four: bool,
	},
	World {
		city: Option<String>,
		time: String,
		offset: Option<String>,
		/// Minutes into the dial's day.
		now: f32,
		/// Its windows, as minutes into the dial's day, and their colours.
		arcs: Vec<(u16, u16, u8)>,
		twenty_four: bool,
	},
}

impl StatusDial {
	fn new(state: &State, tab: Tab) -> Self {
		let clock = &state.timekeeping;
		let now = crate::clock::utc_now();
		let time_format = state.config.appearance.time_format;
		let twenty_four = time_format.is_24_hour();
		match tab {
			Tab::Stopwatch => {
				let elapsed = clock.library.stopwatch.elapsed_ms(now);
				Self::Stopwatch {
					reading: model::stopwatch_label(elapsed),
					minute: (elapsed % 60_000) as f32 / 60_000.0,
				}
			}
			Tab::Timer => match clock.focused_timer() {
				Some(timer) => Self::Timer {
					reading: model::timer_label(timer.remaining_ms(now)),
					left: Some(timer.left(now)),
					done: timer.is_done(now),
				},
				None => Self::Timer {
					reading: model::timer_label(clock.timer_draft.ms()),
					left: None,
					done: false,
				},
			},
			Tab::Alarm => {
				let local = crate::clock::now();
				let day = chrono::Duration::days(1);
				let alarms = state.alarms.items();
				let of_day = |at: DateTime<Local>| {
					chrono::Timelike::num_seconds_from_midnight(&at) as f32 / 60.0
				};
				let focused = clock::focused_alarm(state, local);
				Self::Alarm {
					headline: focused.map(|alarm| {
						let minutes = crate::alarms::minutes_between(local, alarm.at).max(0);
						format!("in {}", crate::alarms::compact(minutes as u64))
					}),
					detail: focused.map_or_else(String::new, |alarm| alarm.label.trim().to_owned()),
					now: of_day(local),
					focused: focused
						.filter(|alarm| alarm.at > local && alarm.at - local < day)
						.map(|alarm| of_day(alarm.at)),
					marks: alarms
						.iter()
						.filter(|alarm| alarm.at > local && alarm.at - local < day)
						.map(|alarm| of_day(alarm.at))
						.collect(),
					twenty_four,
				}
			}
			Tab::World => {
				let selected = clock.selected_window().filter(|_| clock.show_schedule);
				if selected.is_none()
					&& let Some(zone) = clock.zone.and_then(|id| clock.library.zone(id))
					&& let Some(time) = model::zone_time(&zone.tz, now)
				{
					return Self::World {
						city: Some(zone.city.clone()),
						time: clock_of(time.hour, time.minute, state),
						offset: model::difference(&zone.tz, now)
							.map(|difference| difference.offset_label()),
						now: time.minute_of_day(),
						arcs: if clock.show_schedule {
							zone.windows
								.iter()
								.flat_map(|window| {
									model::zone_runs(window, time.weekday)
										.into_iter()
										.map(|(start, end)| (start, end, window.color))
								})
								.collect()
						} else {
							Vec::new()
						},
						twenty_four,
					};
				}

				let local = now.with_timezone(&Local);
				let midnight = local_midnight();
				let local_arcs = |zone: &Zone, window: &Window| {
					let color = window.color;
					model::local_runs(&zone.tz, window, midnight)
						.into_iter()
						.map(move |(start, end)| (start, end, color))
				};
				let arcs = match selected {
					Some((zone, window)) => local_arcs(zone, window).collect(),
					None if clock.show_schedule => clock
						.library
						.zones
						.iter()
						.flat_map(|zone| {
							zone.windows
								.iter()
								.flat_map(|window| local_arcs(zone, window))
						})
						.collect(),
					None => Vec::new(),
				};
				Self::World {
					city: None,
					time: crate::calendar::time_format::clock(local, time_format),
					offset: None,
					now: chrono::Timelike::num_seconds_from_midnight(&local) as f32 / 60.0,
					arcs,
					twenty_four,
				}
			}
		}
	}
}

/// An alarm's label cut to fit inside the dial.
fn short(label: &str) -> String {
	if label.chars().count() > 14 {
		format!("{}…", label.chars().take(13).collect::<String>())
	} else {
		label.to_owned()
	}
}

/// A point `radius` from `center`, `degrees` clockwise from twelve o'clock.
fn polar(center: Point, radius: f32, degrees: f32) -> Point {
	let (sin, cos) = degrees.to_radians().sin_cos();
	Point::new(center.x + radius * sin, center.y - radius * cos)
}

/// An arc clockwise from `from` to `to` degrees, the long way round if `to`
/// comes before `from`.
fn arc(center: Point, radius: f32, from: f32, to: f32) -> Path {
	let mut span = (to - from).rem_euclid(360.0);
	if span < 0.01 {
		span = 359.99;
	}
	let steps = (span / 3.0).ceil().max(2.0) as usize;
	Path::new(|builder| {
		builder.move_to(polar(center, radius, from));
		for step in 1..=steps {
			builder.line_to(polar(
				center,
				radius,
				from + span * step as f32 / steps as f32,
			));
		}
	})
}

fn ticks(frame: &mut Frame, center: Point, radius: f32, count: u32, major: u32, color: Color) {
	for index in 0..count {
		let big = index % major == 0;
		let degrees = index as f32 * 360.0 / count as f32;
		frame.stroke(
			&Path::line(
				polar(center, radius, degrees),
				polar(center, radius - if big { 6.0 } else { 3.0 }, degrees),
			),
			Stroke::default()
				.with_color(if big { color } else { color.scale_alpha(0.45) })
				.with_width(if big { 1.4 } else { 1.0 })
				.with_line_cap(LineCap::Round),
		);
	}
}

/// The labels of a day-long dial: midnight, six, noon and six.
fn day_labels(frame: &mut Frame, center: Point, radius: f32, twenty_four: bool, color: Color) {
	for hour in [0_u32, 6, 12, 18] {
		let label = if twenty_four {
			format!("{hour:02}")
		} else {
			match hour {
				0 => "12a".to_owned(),
				12 => "12p".to_owned(),
				hour if hour < 12 => format!("{hour}a"),
				hour => format!("{}p", hour - 12),
			}
		};
		write(
			frame,
			label,
			polar(center, radius, hour as f32 * 15.0),
			9.0,
			color,
			Weight::Normal,
		);
	}
}

/// The shared 24-hour face, with daylight from 07:00 to 19:00.
fn day_night_face(frame: &mut Frame, center: Point, radius: f32, theme: &Theme) {
	let base = lightened(controls::card_color(theme).color);
	let dark = theme.extended_palette().is_dark;
	let sun = sky_color(true, dark);
	let moon = sky_color(false, dark);
	let tint = |color| iced::theme::palette::mix(base, color, if dark { 0.12 } else { 0.16 });
	let night = tint(moon);
	let day = tint(sun);
	frame.fill(&Path::circle(center, radius), night);
	let daylight = Path::new(|builder| {
		// Canvas arcs start at three o'clock, six hours into the dial.
		builder.arc(Arc {
			center,
			radius,
			start_angle: ((DAY_START as f32 - 6.0) * 15.0).to_radians().into(),
			end_angle: ((NIGHT_START as f32 - 6.0) * 15.0).to_radians().into(),
		});
		builder.close();
	});
	frame.fill(&daylight, day);

	for (day, color, behind, angle) in [(false, moon, night, 0.0), (true, sun, day, 180.0)] {
		let at = polar(center, radius * 0.48, angle);
		draw_sky_icon(frame, at, 20.0, day, color, behind);
	}
}

fn write(frame: &mut Frame, content: String, at: Point, size: f32, color: Color, weight: Weight) {
	frame.fill_text(canvas::Text {
		content,
		position: at,
		color,
		size: Pixels(size),
		font: Font {
			weight,
			..Font::DEFAULT
		},
		align_x: iced::alignment::Horizontal::Center.into(),
		align_y: iced::alignment::Vertical::Center,
		..canvas::Text::default()
	});
}

impl canvas::Program<Message> for StatusDial {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		let dark = palette.is_dark;
		let mut side = bounds.width.min(bounds.height);
		if matches!(self, Self::Alarm { .. } | Self::World { .. }) {
			// Keep the icons, hour marks and readout apart in narrow panels.
			frame.scale(side / DIAL);
			side = DIAL;
		}
		let center = Point::new(side / 2.0, side / 2.0);
		let radius = side / 2.0 - 6.0;
		let track = lightened(palette.background.strong.color);
		let ink = palette.background.base.text;
		let dim = muted(theme);
		let ring = |color: Color, width: f32| {
			Stroke::default()
				.with_color(color)
				.with_width(width)
				.with_line_cap(LineCap::Round)
		};
		match self {
			Self::Stopwatch { reading, minute } => {
				frame.stroke(&Path::circle(center, radius), ring(track, 7.0));
				if *minute > 0.002 {
					frame.stroke(
						&arc(center, radius, 0.0, minute * 360.0),
						ring(tab_color(Tab::Stopwatch, dark), 7.0),
					);
				}
				ticks(&mut frame, center, radius - 9.0, 60, 5, dim);
				write(
					&mut frame,
					reading.clone(),
					center,
					26.0,
					ink,
					Weight::Light,
				);
			}
			Self::Timer {
				reading,
				left,
				done,
			} => {
				frame.stroke(&Path::circle(center, radius), ring(track, 7.0));
				let color = if *done {
					alarm_color(dark)
				} else {
					tab_color(Tab::Timer, dark)
				};
				match left {
					Some(left) if *done || *left >= 0.999 => {
						frame.stroke(&Path::circle(center, radius), ring(color, 7.0));
					}
					Some(left) if *left > 0.002 => {
						frame.stroke(&arc(center, radius, 0.0, left * 360.0), ring(color, 7.0));
					}
					_ => {}
				}
				ticks(&mut frame, center, radius - 9.0, 60, 5, dim);
				write(
					&mut frame,
					reading.clone(),
					center,
					30.0,
					if *done { color } else { ink },
					Weight::Light,
				);
			}
			Self::Alarm {
				headline,
				detail,
				now,
				focused,
				marks,
				twenty_four,
			} => {
				let purple = alarm_color(dark);
				day_night_face(&mut frame, center, radius, theme);
				frame.stroke(&Path::circle(center, radius), ring(track, 7.0));
				if let Some(focused) = focused {
					frame.stroke(
						&arc(center, radius, now / 4.0, focused / 4.0),
						ring(purple.scale_alpha(0.55), 7.0),
					);
				}
				ticks(&mut frame, center, radius - 9.0, 24, 6, dim);
				day_labels(&mut frame, center, radius - 23.0, *twenty_four, dim);
				for mark in marks {
					let at = polar(center, radius, mark / 4.0);
					frame.fill(&Path::circle(at, 5.5), controls::card_color(theme).color);
					frame.fill(&Path::circle(at, 4.0), purple);
				}
				frame.fill(
					&Path::circle(polar(center, radius, now / 4.0), 3.5),
					colors::NEEDLE,
				);
				match headline {
					Some(headline) => {
						write(
							&mut frame,
							headline.clone(),
							Point::new(
								center.x,
								if detail.is_empty() {
									center.y
								} else {
									center.y - 3.0
								},
							),
							18.0,
							purple,
							Weight::Bold,
						);
						if !detail.is_empty() {
							write(
								&mut frame,
								short(detail),
								Point::new(center.x, center.y + 15.0),
								10.0,
								dim,
								Weight::Normal,
							);
						}
					}
					None => write(
						&mut frame,
						"—".to_owned(),
						center,
						18.0,
						dim,
						Weight::Normal,
					),
				}
			}
			Self::World {
				city,
				time,
				offset,
				now,
				arcs,
				twenty_four,
			} => {
				day_night_face(&mut frame, center, radius, theme);
				frame.stroke(&Path::circle(center, radius), ring(track, 3.0));
				for &(start, end, color) in arcs {
					let (start, end) = (f32::from(start), f32::from(end));
					let open = (start..end).contains(now);
					frame.stroke(
						&arc(center, radius, start / 4.0, end / 4.0),
						Stroke::default()
							.with_color(window_color(color, dark).scale_alpha(if open {
								1.0
							} else {
								0.7
							}))
							.with_width(if open { 7.0 } else { 5.0 })
							.with_line_cap(LineCap::Butt),
					);
				}
				ticks(&mut frame, center, radius - 6.0, 24, 6, dim);
				day_labels(&mut frame, center, radius - 19.0, *twenty_four, dim);
				// Now: a marker on the ring, clear of the writing in the middle.
				let angle = now / 4.0;
				let tip = polar(center, radius - 8.0, angle);
				let outside = polar(center, radius + 2.0, angle);
				frame.stroke(
					&Path::line(tip, outside),
					Stroke::default()
						.with_color(colors::NEEDLE)
						.with_width(2.5)
						.with_line_cap(LineCap::Round),
				);
				frame.fill(&Path::circle(outside, 3.0), colors::NEEDLE);
				if let Some(city) = city {
					write(
						&mut frame,
						city.to_uppercase(),
						Point::new(center.x, center.y - 18.0),
						9.5,
						dim,
						Weight::Semibold,
					);
				}
				write(&mut frame, time.clone(), center, 19.0, ink, Weight::Normal);
				if let Some(offset) = offset {
					write(
						&mut frame,
						offset.clone(),
						Point::new(center.x, center.y + 19.0),
						9.5,
						dim,
						Weight::Semibold,
					);
				}
			}
		}
		vec![frame.into_geometry()]
	}
}

/// The clock's pictures, drawn on a 24-unit square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Icon {
	Stopwatch,
	Hourglass,
	Alarm,
	Globe,
	Play,
	Pause,
	Flag,
	Reset,
	Close,
	Plus,
	Expand,
	Shrink,
	Target,
	Pencil,
	Gutter,
	Sun,
	Moon,
}

/// What colour a picture is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tint {
	/// The text colour of a plain button or the page.
	Text,
	/// The text colour of a filled button.
	OnPrimary,
	OnDanger,
	Muted,
	Accent,
	/// A tool's colour while it is chosen, muted while it is not.
	Tab(Tab, bool),
	/// A window's colour if it has one, else a tool's.
	Custom(Option<u8>, Tab),
	/// The sun's warmth or the moon's pallor.
	Sky(bool),
}

fn icon<'a>(picture: Icon, size: f32, tint: Tint) -> Element<'a, Message> {
	iced::widget::canvas(Picture { picture, tint })
		.width(size)
		.height(size)
		.into()
}

struct Picture {
	picture: Icon,
	tint: Tint,
}

impl canvas::Program<Message> for Picture {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		let dark = palette.is_dark;
		let color = match self.tint {
			// Buttons paint their text colour; a picture in one follows it.
			Tint::Text => palette.background.base.text,
			Tint::OnPrimary => palette.primary.base.text,
			Tint::OnDanger => palette.danger.base.text,
			Tint::Muted => muted(theme),
			Tint::Accent => palette.primary.base.color,
			Tint::Tab(tab, true) => tab_color(tab, dark),
			Tint::Tab(_, false) => muted(theme),
			Tint::Custom(Some(color), _) => window_color(color, dark),
			Tint::Custom(None, tab) => tab_color(tab, dark),
			Tint::Sky(day) => sky_color(day, dark),
		};
		draw_icon(
			&mut frame,
			self.picture,
			color,
			bounds.width.min(bounds.height),
		);
		vec![frame.into_geometry()]
	}
}

fn draw_icon(frame: &mut Frame, picture: Icon, color: Color, size: f32) {
	let s = size / 24.0;
	let p = |x: f32, y: f32| Point::new(x * s, y * s);
	let stroke = Stroke {
		style: canvas::Style::Solid(color),
		width: (1.9 * s).max(1.0),
		line_cap: LineCap::Round,
		line_join: LineJoin::Round,
		..Stroke::default()
	};
	let lines = |frame: &mut Frame, points: &[(f32, f32)]| {
		let path = Path::new(|builder| {
			for (index, &(x, y)) in points.iter().enumerate() {
				if index == 0 {
					builder.move_to(p(x, y));
				} else {
					builder.line_to(p(x, y));
				}
			}
		});
		frame.stroke(&path, stroke);
	};
	let circle = |frame: &mut Frame, x: f32, y: f32, radius: f32| {
		frame.stroke(&Path::circle(p(x, y), radius * s), stroke);
	};
	match picture {
		Icon::Stopwatch => {
			circle(frame, 12.0, 13.5, 7.5);
			lines(frame, &[(10.0, 2.8), (14.0, 2.8)]);
			lines(frame, &[(12.0, 2.8), (12.0, 6.0)]);
			lines(frame, &[(12.0, 13.5), (12.0, 9.6)]);
			lines(frame, &[(18.0, 6.8), (19.6, 5.2)]);
		}
		Icon::Hourglass => {
			lines(frame, &[(6.5, 3.0), (17.5, 3.0)]);
			lines(frame, &[(6.5, 21.0), (17.5, 21.0)]);
			lines(
				frame,
				&[
					(8.0, 3.0),
					(8.0, 6.0),
					(12.0, 10.5),
					(16.0, 6.0),
					(16.0, 3.0),
				],
			);
			lines(
				frame,
				&[
					(8.0, 21.0),
					(8.0, 18.0),
					(12.0, 13.5),
					(16.0, 18.0),
					(16.0, 21.0),
				],
			);
		}
		Icon::Alarm => {
			circle(frame, 12.0, 13.0, 7.5);
			lines(frame, &[(12.0, 9.0), (12.0, 13.0), (15.0, 15.0)]);
			lines(frame, &[(3.0, 6.0), (6.0, 3.0)]);
			lines(frame, &[(21.0, 6.0), (18.0, 3.0)]);
			lines(frame, &[(6.5, 19.5), (5.0, 21.5)]);
			lines(frame, &[(17.5, 19.5), (19.0, 21.5)]);
		}
		Icon::Globe => {
			circle(frame, 12.0, 12.0, 9.0);
			lines(frame, &[(3.0, 12.0), (21.0, 12.0)]);
			lines(frame, &[(4.8, 7.5), (19.2, 7.5)]);
			lines(frame, &[(4.8, 16.5), (19.2, 16.5)]);
			let meridian = Path::new(|builder| {
				let steps = 24;
				for step in 0..=steps {
					let angle = std::f32::consts::PI * step as f32 / steps as f32;
					let point = p(
						12.0 + 4.0 * angle.sin(),
						3.0 + 18.0 * step as f32 / steps as f32,
					);
					if step == 0 {
						builder.move_to(point);
					} else {
						builder.line_to(point);
					}
				}
				for step in 0..=steps {
					let angle = std::f32::consts::PI * step as f32 / steps as f32;
					let point = p(
						12.0 - 4.0 * angle.sin(),
						3.0 + 18.0 * step as f32 / steps as f32,
					);
					if step == 0 {
						builder.move_to(point);
					} else {
						builder.line_to(point);
					}
				}
			});
			frame.stroke(&meridian, stroke);
		}
		Icon::Play => {
			frame.fill(
				&Path::new(|builder| {
					builder.move_to(p(8.0, 5.5));
					builder.line_to(p(18.5, 12.0));
					builder.line_to(p(8.0, 18.5));
					builder.close();
				}),
				color,
			);
		}
		Icon::Pause => {
			let thick = Stroke {
				width: 3.0 * s,
				..stroke
			};
			frame.stroke(&Path::line(p(8.5, 5.5), p(8.5, 18.5)), thick);
			frame.stroke(&Path::line(p(15.5, 5.5), p(15.5, 18.5)), thick);
		}
		Icon::Flag => lines(
			frame,
			&[
				(6.0, 21.0),
				(6.0, 4.0),
				(17.0, 4.0),
				(14.5, 8.0),
				(17.0, 12.0),
				(6.0, 12.0),
			],
		),
		Icon::Reset => {
			frame.stroke(&arc(p(12.0, 12.0), 7.5 * s, 300.0, 270.0), stroke);
			lines(frame, &[(4.5, 3.5), (4.5, 7.5), (8.5, 7.5)]);
		}
		Icon::Close => {
			lines(frame, &[(6.5, 6.5), (17.5, 17.5)]);
			lines(frame, &[(17.5, 6.5), (6.5, 17.5)]);
		}
		Icon::Plus => {
			lines(frame, &[(12.0, 5.0), (12.0, 19.0)]);
			lines(frame, &[(5.0, 12.0), (19.0, 12.0)]);
		}
		Icon::Expand => {
			lines(frame, &[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0)]);
			lines(frame, &[(20.0, 4.0), (13.5, 10.5)]);
			lines(frame, &[(10.0, 20.0), (4.0, 20.0), (4.0, 14.0)]);
			lines(frame, &[(4.0, 20.0), (10.5, 13.5)]);
		}
		Icon::Shrink => {
			lines(frame, &[(20.0, 4.0), (13.5, 10.5)]);
			lines(frame, &[(13.5, 5.0), (13.5, 10.5), (19.0, 10.5)]);
			lines(frame, &[(4.0, 20.0), (10.5, 13.5)]);
			lines(frame, &[(10.5, 19.0), (10.5, 13.5), (5.0, 13.5)]);
		}
		Icon::Target => {
			lines(frame, &[(3.0, 12.0), (21.0, 12.0)]);
			lines(frame, &[(12.0, 7.0), (12.0, 17.0)]);
			circle(frame, 12.0, 12.0, 2.5);
		}
		Icon::Pencil => lines(
			frame,
			&[
				(4.0, 20.0),
				(8.0, 20.0),
				(19.0, 9.0),
				(15.0, 5.0),
				(4.0, 16.0),
				(4.0, 20.0),
			],
		),
		Icon::Gutter => {
			frame.stroke(
				&Path::rounded_rectangle(
					p(3.5, 4.0),
					Size::new(17.0 * s, 16.0 * s),
					(2.0 * s).into(),
				),
				stroke,
			);
			lines(frame, &[(9.0, 4.0), (9.0, 20.0)]);
			lines(frame, &[(5.5, 8.5), (7.0, 8.5)]);
			lines(frame, &[(5.5, 12.0), (7.0, 12.0)]);
			lines(frame, &[(5.5, 15.5), (7.0, 15.5)]);
		}
		Icon::Sun => {
			frame.fill(&Path::circle(p(12.0, 12.0), 4.5 * s), color);
			for ray in 0..8 {
				let angle = ray as f32 * 45.0;
				frame.stroke(
					&Path::line(
						polar(p(12.0, 12.0), 7.5 * s, angle),
						polar(p(12.0, 12.0), 10.0 * s, angle),
					),
					stroke,
				);
			}
		}
		Icon::Moon => {
			let crescent = Path::new(|builder| {
				let outer = |degrees: f32| polar(p(12.0, 12.0), 8.5 * s, degrees);
				let inner = |degrees: f32| polar(p(15.5, 8.5), 7.5 * s, degrees);
				builder.move_to(outer(20.0));
				for step in 1..=40 {
					builder.line_to(outer(20.0 + 290.0 * step as f32 / 40.0));
				}
				for step in (0..=40).rev() {
					builder.line_to(inner(250.0 + 170.0 * step as f32 / 40.0));
				}
				builder.close();
			});
			frame.fill(&crescent, color);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced_test::{Simulator, core::Settings};

	const WORLD_TEST_WIDTH: f32 = 308.0;

	fn simulate_world(state: &State, place: Place) -> Simulator<'_, Message> {
		Simulator::with_size(
			Settings::default(),
			Size::new(WORLD_TEST_WIDTH, 700.0),
			content(state, place, WORLD_TEST_WIDTH),
		)
	}

	fn click_schedule(mut ui: Simulator<'_, Message>, show: bool) -> Message {
		// The switch draws its own label, so it cannot be found as a text widget.
		ui.point_at(Point::new(
			(WORLD_TEST_WIDTH + RAIL_BUTTON + 8.0) / 2.0,
			DIAL + 7.0,
		));
		ui.simulate(iced_test::simulator::click());
		ui.into_messages()
			.find(
				|message| matches!(message, Message::Timekeeping(Action::ShowSchedule(on)) if *on == show),
			)
			.unwrap()
	}

	#[test]
	fn schedule_switch_shows_the_afternoon_windows_on_the_utc_dial() {
		let _clock = crate::clock::freeze("2026-12-07T08:36:00Z".parse().unwrap());
		let mut state = State::blank();
		state.config.appearance.time_format = crate::calendar::time_format::TimeFormat::Compact;
		let mut zone = Zone::new("UTC", "UTC");
		for (id, start, end) in [(1, 13, 16), (2, 18, 22)] {
			zone.windows.push(Window {
				id,
				label: "DeepSeek Peak Hours".into(),
				description: String::new(),
				start_min: start * 60,
				end_min: end * 60,
				weekdays_only: false,
				color: 0,
			});
		}
		state.timekeeping.zone = Some(zone.id);
		state.timekeeping.library.zones.push(zone);
		state.timekeeping.tab = Tab::World;

		let mut ui = simulate_world(&state, Place::Panel);
		assert!(ui.find("1:00 p – 4:00 p UTC").is_ok());
		assert!(ui.find("6:00 p – 10:00 p UTC").is_ok());
		assert!(ui.find("Opens in 4h 24m").is_ok());
		assert!(ui.find("Opens in 9h 24m").is_ok());
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: Some(city), arcs, .. } if city == "UTC" && arcs.is_empty()));

		let toggle = click_schedule(ui, true);
		let _ = crate::app::update(&mut state, toggle);
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: Some(city), arcs, .. }
				if city == "UTC" && arcs == [(780, 960, 0), (1080, 1320, 0)]));

		let _ = clock::update(&mut state, Action::ZoneShown(None));
		let expected = state.timekeeping.library.zones[0]
			.windows
			.iter()
			.flat_map(|window| {
				model::local_runs("UTC", window, local_midnight())
					.into_iter()
					.map(|(start, end)| (start, end, window.color))
			})
			.collect::<Vec<_>>();
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: None, offset: None, arcs, .. } if arcs == expected));

		let toggle = click_schedule(simulate_world(&state, Place::Dock), false);
		let _ = crate::app::update(&mut state, toggle);
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: None, offset: None, arcs, .. } if arcs.is_empty()));
	}

	#[test]
	fn only_the_clicked_world_region_is_shown_in_local_time() {
		let _clock = crate::clock::freeze("2025-01-15T12:00:00Z".parse().unwrap());
		let mut state = State::blank();
		let mut zone = Zone::new("Tokyo", "Asia/Tokyo");
		for (id, label, description, start_min) in [
			(1, "Morning", "Morning handover", 540),
			(2, "Evening", "Evening handover", 1_080),
		] {
			zone.windows.push(Window {
				id,
				label: label.into(),
				description: description.into(),
				start_min,
				end_min: start_min + 60,
				weekdays_only: false,
				color: id as u8,
			});
		}
		let zone_id = zone.id;
		state.timekeeping.library.zones.push(zone);
		state.timekeeping.zone = Some(zone_id);
		state.timekeeping.tab = Tab::World;

		let mut ui = simulate_world(&state, Place::Panel);
		assert!(ui.find("Morning handover").is_err());
		assert!(ui.find("Evening handover").is_err());
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: Some(city), arcs, .. } if city == "Tokyo" && arcs.is_empty()));

		ui.click("Evening").unwrap();
		let selected = ui
			.into_messages()
			.find(|message| matches!(message, Message::Timekeeping(Action::WindowShown(_, 2))))
			.unwrap();
		let _ = crate::app::update(&mut state, selected);

		let mut ui = simulate_world(&state, Place::Panel);
		assert!(ui.find("Evening handover").is_ok());
		assert!(ui.find("Morning handover").is_err());
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: Some(city), arcs, .. } if city == "Tokyo" && arcs.is_empty()));
		drop(ui);

		let _ = clock::update(&mut state, Action::ShowSchedule(true));
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: None, offset: None, arcs, .. }
				if !arcs.is_empty() && arcs.iter().all(|arc| arc.2 == 2)));
		let _ = clock::update(&mut state, Action::WindowShown(zone_id, 2));
		assert!(state.timekeeping.selected_window().is_none());
		assert!(matches!(StatusDial::new(&state, Tab::World),
			StatusDial::World { city: Some(city), arcs, .. } if city == "Tokyo" && arcs.len() == 2));
	}

	#[test]
	fn the_dial_is_as_tall_as_the_rail() {
		assert_eq!(DIAL, 172.0);
	}

	#[test]
	fn alarm_labels_are_cut_to_fit_the_dial() {
		assert_eq!(short("DeepSeek peak"), "DeepSeek peak");
		assert_eq!(short("DeepSeek off-peak window"), "DeepSeek off-…");
	}

	#[test]
	fn the_condensed_view_lists_what_is_going_on() {
		let mut state = State::blank();
		let now = crate::clock::utc_now();
		state.timekeeping.library.stopwatch.toggle(now);
		state
			.timekeeping
			.library
			.timers
			.push(Timer::new(60_000, "Tea", now));
		let tabs: Vec<Tab> = lines(&state, false).iter().map(|line| line.tab).collect();
		assert_eq!(tabs, [Tab::Timer, Tab::Stopwatch]);
		assert!(sweep(&state).is_some());
	}

	#[test]
	fn the_condensed_alarm_shows_the_countdown_and_configured_time() {
		use crate::calendar::time_format::TimeFormat;
		let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
		let at = zenosyne_core::alarms::local_at(
			day,
			chrono::NaiveTime::from_hms_opt(2, 13, 0).unwrap(),
		)
		.unwrap();
		let _clock = crate::clock::freeze((at - chrono::Duration::minutes(55)).to_utc());
		let mut state = State::blank();
		state.alarms.adopt_shared(vec![crate::alarms::Alarm {
			id: 1,
			at,
			label: "Stretch".to_owned(),
			profile: state.config.alarm.clone(),
		}]);
		for (format, reading) in [
			(TimeFormat::Compact, "55m until 2:13a"),
			(TimeFormat::TwelveHour, "55m until 2:13AM"),
			(TimeFormat::TwentyFourHour, "55m until 02:13"),
		] {
			state.config.appearance.time_format = format;
			let mut ui = Simulator::with_size(
				Settings::default(),
				Size::new(CONDENSED_WIDTH, 400.0),
				condensed(&state, false),
			);
			assert!(ui.find("Time").is_ok());
			assert!(ui.find("Alarm").is_ok());
			assert!(ui.find(reading).is_ok());
		}
	}

	#[test]
	fn lapping_in_the_condensed_view_adds_a_row_under_the_stopwatch() {
		let now = crate::clock::utc_now();
		let _clock = crate::clock::freeze(now);
		let mut state = State::blank();
		let watch = &mut state.timekeeping.library.stopwatch;
		watch.toggle(now - chrono::Duration::seconds(21));
		watch.lap(now - chrono::Duration::seconds(14));
		let size = Size::new(CONDENSED_WIDTH, 400.0);
		let mut ui = Simulator::with_size(Settings::default(), size, condensed(&state, false));
		let active = ui.find("Lap 2").unwrap().bounds().center();
		ui.point_at(Point::new(CONDENSED_WIDTH - 18.0, active.y));
		ui.simulate(iced_test::simulator::click());
		let lap = ui
			.into_messages()
			.find(|message| matches!(message, Message::Timekeeping(Action::StopwatchLap)))
			.unwrap();
		let _ = crate::app::update(&mut state, lap);

		let mut ui = Simulator::with_size(Settings::default(), size, condensed(&state, false));
		let active_y = ui.find("Lap 3").unwrap().bounds().y;
		let second_y = ui.find("Lap 2").unwrap().bounds().y;
		let first_y = ui.find("Lap 1").unwrap().bounds().y;
		assert!(active_y < second_y && second_y < first_y);
		assert!(ui.find("14.0").is_ok());
		assert!(ui.find("07.0").is_ok());
	}

	#[test]
	fn nothing_going_on_leaves_the_nav_icon_still() {
		let state = State::blank();
		assert_eq!(sweep(&state), None);
		assert!(lines(&state, false).is_empty());
	}
}

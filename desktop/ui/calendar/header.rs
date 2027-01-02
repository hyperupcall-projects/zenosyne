//! The strip above the day and week grids, and the all-day row.

use super::*;
use crate::app::CalendarView;
use crate::ui::section_icon::ActionIcon;
use iced::widget::column;
use zenosyne_core::unresolved::{Kind as UnresolvedKind, Unresolved};

/// The date picker, navigation and View menu. Floating calendar views show
/// View as a three-dot button and put Close at the trailing edge.
pub(super) fn header<'a>(
	state: &'a State,
	metrics: &Metrics,
	weekly: bool,
) -> Element<'a, Message> {
	let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	let (kind, days) = if weekly {
		let kind = if metrics.breakpoint.is_compact() {
			DateButton::ShortWeek
		} else {
			DateButton::Week
		};
		(kind, state.config.calendar.week_dates(state.week_anchor))
	} else {
		// Several days are labelled by the first, as on the phone.
		(DateButton::Day, state.day_dates())
	};
	let label = kind.label(days[0], *days.last().unwrap());
	let shows_today = days.contains(&today);

	let month_open = if weekly {
		state.overview_month_open
	} else {
		state.calendar.month_open
	};
	let lines = if weekly {
		header_lines(metrics, true)
	} else {
		day_header_lines(state, metrics)
	};
	// The day view's band sits a little tighter than the week view's header.
	let (gap, side) = if weekly {
		(metrics.spacing, metrics.padding)
	} else {
		(band_gap(metrics), band_side(metrics))
	};
	// One line is only used where everything on it fits.
	let room = if lines == 1 {
		f32::INFINITY
	} else {
		metrics.size.width - side * 2.0 - step_buttons_width(metrics) - gap
	};
	let month = date_button(kind, label, room, metrics)
		.on_press(Message::Calendar(CalendarMessage::CalendarMonthToggled(
			if weekly {
				MonthPicker::Overview
			} else {
				MonthPicker::Panel
			},
		)))
		.style(if shows_today {
			crate::ui::controls::subtle_primary
		} else if month_open {
			crate::ui::controls::primary
		} else {
			crate::ui::controls::secondary
		});

	let pane = weekly || state.day_plan_active();
	let view = view_button(state, metrics, pane);
	let close = pane.then(|| close_view(metrics));

	let steps = step_buttons(metrics);
	// The day view chooses how many days it shows; the week view's range is
	// set in Settings.
	let days = (!weekly).then(|| day_columns_picker(state, metrics));

	if lines == 1 {
		row![month, steps, view]
			.push(days)
			.push(Space::new().width(Fill))
			.push(close)
			.spacing(gap)
			.align_y(Alignment::Center)
			.into()
	} else {
		column![
			row![month, steps, Space::new().width(Fill)]
				.spacing(gap)
				.align_y(Alignment::Center),
			row![view]
				.push(days)
				.push(Space::new().width(Fill))
				.push(close)
				.spacing(gap)
				.align_y(Alignment::Center),
		]
		.spacing(if weekly {
			metrics.spacing
		} else {
			band_line_gap(metrics)
		})
		.into()
	}
}

/// The day view's header band holds its controls and the unresolved tasks bar.
pub(super) fn day_band<'a>(
	heading: Element<'a, Message>,
	unresolved: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	container(column![heading, unresolved].spacing(band_gap(metrics)))
		.padding(iced::Padding {
			top: band_top(metrics),
			right: band_side(metrics),
			bottom: band_bottom(metrics),
			left: band_side(metrics),
		})
		.width(Fill)
		.into()
}

/// Draw the frame's shadow over the date strip without intercepting input.
pub(super) fn under_day_band<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
	let elevation = zenosyne_core::theme::DAY_HEADER;
	let shade = container(Space::new())
		.width(Fill)
		.height(elevation.y + elevation.blur)
		.style(move |theme: &Theme| {
			let color = elevation.linear_color(theme.extended_palette().is_dark);
			container::Style {
				background: Some(
					iced::gradient::Linear::new(iced::Radians::PI)
						.add_stop(0.0, color)
						.add_stop(1.0, Color { a: 0.0, ..color })
						.into(),
				),
				..container::Style::default()
			}
		});
	stack![content, shade].into()
}

/// The room between the band's controls, and between them and the bar.
fn band_gap(metrics: &Metrics) -> f32 {
	(metrics.spacing * 0.75).round()
}

/// The room between the header's two lines once it wraps: just enough to
/// keep the buttons from touching.
fn band_line_gap(metrics: &Metrics) -> f32 {
	(metrics.spacing * 0.25).round().max(2.0)
}

fn band_side(metrics: &Metrics) -> f32 {
	metrics.padding - 2.0
}

fn band_top(metrics: &Metrics) -> f32 {
	metrics.padding / 2.0
}

fn band_bottom(metrics: &Metrics) -> f32 {
	metrics.padding / 2.0
}

/// One of the day view's choices of how many days to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DayColumns(u32);

impl std::fmt::Display for DayColumns {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self.0 {
			1 => write!(f, "1 day"),
			count => write!(f, "{count} days"),
		}
	}
}

/// The "1 day", "2 days", "3 days" dropdown, as tall as the buttons beside it.
fn day_columns_picker<'a>(state: &State, metrics: &Metrics) -> Element<'a, Message> {
	let options: Vec<_> = (1..=crate::config::CalendarSettings::MAX_DAY_COLUMNS)
		.map(DayColumns)
		.collect();
	let selected = DayColumns(state.config.calendar.day_columns());
	crate::ui::controls::pick_list(options, Some(selected), |DayColumns(count)| {
		Message::Calendar(CalendarMessage::CalendarDayColumns(count))
	})
	.text_size(metrics.label())
	.text_line_height(text::LineHeight::Absolute(
		header_button_height(metrics).into(),
	))
	.padding([0, 8])
	.into()
}

/// The narrowest a week view can be and still hold the range picker, View
/// and Actions on one line, with back, today and forward beside the picker.
const SINGLE_LINE_HEADER: f32 = 500.0;
/// The narrowest a calendar can be and still hold its header on one line.
const TWO_LINE_HEADER: f32 = 360.0;

/// How many lines the header takes. The week view's picker carries a whole
/// range, so its buttons split onto two lines sooner than the day view's.
pub(super) fn header_lines(metrics: &Metrics, weekly: bool) -> u8 {
	let single = if weekly {
		SINGLE_LINE_HEADER
	} else {
		TWO_LINE_HEADER
	};
	if metrics.size.width >= single { 1 } else { 2 }
}

/// The room for the date button on one line of [`range_heading`], between
/// the edges, the steps, View, Close and the gaps around them.
fn range_heading_room(metrics: &Metrics) -> f32 {
	// View is a square button here, and the filler has a gap of its own.
	let view = header_button_height(metrics);
	metrics.size.width
		- metrics.padding * 2.0
		- step_buttons_width(metrics)
		- view
		- header_button_width("Close view", metrics)
		- metrics.spacing * 4.0
}

/// How many lines [`range_heading`] takes, and the room its date button has.
/// It wraps by the widest date, so stepping never changes how many there are.
pub(super) fn range_heading_lines(kind: DateButton, metrics: &Metrics) -> (u8, f32) {
	let room = range_heading_room(metrics);
	let fits = header_button_width(&kind.widest_label(), metrics) <= room;
	if header_lines(metrics, false) == 1 && fits {
		(1, room)
	} else {
		let line = metrics.size.width - metrics.padding * 2.0;
		(2, line - step_buttons_width(metrics) - metrics.spacing)
	}
}

/// How many lines the day view's header takes: one for as long as all of
/// it fits, measured, and two only once it no longer does.
fn day_header_lines(state: &State, metrics: &Metrics) -> u8 {
	let room = metrics.size.width - band_side(metrics) * 2.0;
	if room >= day_header_width(state, metrics) {
		1
	} else {
		2
	}
}

/// The width the day view's header needs on one line: the date picker, back,
/// today and forward, View, and the dropdown of how many days it shows, laid
/// out the way [`header`] lays them.
fn day_header_width(state: &State, metrics: &Metrics) -> f32 {
	let size = metrics.label();
	let measure = |label: &str| text_width_of(label, size).ceil();
	let month = header_button_width(&DateButton::Day.widest_label(), metrics);
	let steps = step_buttons_width(metrics) + 2.0 * 2.0;
	let view = header_button_width("View", metrics);
	// A pick list is its widest option, a handle as wide as the text is
	// tall, and its padding: 8px each side and 8px more before the handle.
	let days = (1..=crate::config::CalendarSettings::MAX_DAY_COLUMNS)
		.map(|count| measure(&DayColumns(count).to_string()))
		.fold(0.0, f32::max)
		+ size
		+ 8.0 * 3.0;
	// Four gaps: between the five children, the filler at the end included.
	let pane_controls = if state.day_plan_active() {
		header_button_width("Close view", metrics) + band_gap(metrics)
	} else {
		0.0
	};
	month + steps + view + days + band_gap(metrics) * 4.0 + pane_controls
}

pub(crate) fn header_button_height(metrics: &Metrics) -> f32 {
	metrics.icon_button() - 6.0
}

pub(crate) fn close_view<'a>(metrics: &Metrics) -> Element<'a, Message> {
	header_button("Close view", metrics)
		.on_press(Message::Navigation(
			crate::app::NavigationMessage::PlanClosed,
		))
		.style(crate::ui::controls::secondary)
		.into()
}

pub(super) fn header_button<'a>(
	label: impl iced::widget::text::IntoFragment<'a>,
	metrics: &Metrics,
) -> button::Button<'a, Message> {
	let height = header_button_height(metrics);
	button(text(label).size(metrics.label()).height(height).center())
		.height(height)
		.padding([0.0, HEADER_BUTTON_PADDING])
}

/// The room on each side of a header button's text.
const HEADER_BUTTON_PADDING: f32 = 10.0;

/// The width a [`header_button`] takes for `label`.
pub(super) fn header_button_width(label: &str, metrics: &Metrics) -> f32 {
	text_width_of(label, metrics.label()).ceil() + HEADER_BUTTON_PADDING * 2.0
}

/// The button naming the dates on screen, as wide as the widest it can show,
/// so what follows it stays put as the date changes. Where `room` is too
/// tight for that it takes all of `room`, or what this date needs.
pub(super) fn date_button<'a>(
	kind: DateButton,
	label: String,
	room: f32,
	metrics: &Metrics,
) -> button::Button<'a, Message> {
	let height = header_button_height(metrics);
	let width = header_button_width(&kind.widest_label(), metrics)
		.min(room)
		.max(header_button_width(&label, metrics));
	button(
		text(label)
			.size(metrics.label())
			.width(Fill)
			.height(height)
			.center(),
	)
	.width(width)
	.height(height)
	.padding([0.0, HEADER_BUTTON_PADDING])
}

/// A square button for stepping back, to today or forward, `size` across.
pub(super) fn step_button<'a>(
	step: crate::ui::step_icon::Step,
	message: Message,
	size: f32,
) -> Element<'a, Message> {
	step_button_styled(step, message, size, crate::ui::controls::secondary)
}

fn step_button_styled<'a>(
	step: crate::ui::step_icon::Step,
	message: Message,
	size: f32,
	style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
) -> Element<'a, Message> {
	let icon = (size * 0.5).round();
	iced::widget::tooltip(
		container(
			button(
				container(crate::ui::step_icon::view(step, icon))
					.center_x(Fill)
					.center_y(Fill),
			)
			.width(Length::Fixed(size))
			.height(Length::Fixed(size))
			.padding(0.0)
			.on_press(message)
			.style(style),
		)
		.id(iced::widget::Id::new(step.id())),
		container(text(step.label()).size(12))
			.padding([2, 6])
			.style(crate::ui::controls::surface),
		iced::widget::tooltip::Position::Bottom,
	)
	.into()
}

/// The width of [`step_buttons`].
pub(super) fn step_buttons_width(metrics: &Metrics) -> f32 {
	header_button_height(metrics) * 3.0
}

/// Back, today and forward beside the picker. They step by whatever the view
/// shows: a day, a week, two weeks, a month or the schedule's page.
pub(super) fn step_buttons<'a>(metrics: &Metrics) -> Element<'a, Message> {
	use crate::ui::step_icon::Step;
	let size = header_button_height(metrics);
	let step = |direction, message| {
		step_button_styled(
			direction,
			Message::Calendar(message),
			size,
			move |theme, status| {
				let mut style = crate::ui::controls::secondary(theme, status);
				let r = crate::ui::controls::RADIUS_CONTROL;
				style.border.radius = match direction {
					Step::Backwards => iced::border::Radius::default().left(r),
					Step::Today => iced::border::Radius::default(),
					Step::Forward => iced::border::Radius::default().right(r),
				};
				style.shadow = iced::Shadow::default();
				style
			},
		)
	};
	// The three are one box, so they cast one shadow.
	container(
		row![
			step(Step::Backwards, CalendarMessage::CalendarStep(-1)),
			step(Step::Today, CalendarMessage::CalendarToday),
			step(Step::Forward, CalendarMessage::CalendarStep(1)),
		]
		.align_y(Alignment::Center),
	)
	.style(crate::ui::controls::beneath_button)
	.into()
}

/// The vertical space the header row takes, so an overlay can start below
/// it rather than over it.
pub(super) fn header_offset(state: &State, metrics: &Metrics) -> f32 {
	if state.range_view_active() {
		let lines = f32::from(match state.view {
			CalendarView::TwoWeek => range_heading_lines(DateButton::TwoWeeks, metrics).0,
			CalendarView::Month => range_heading_lines(DateButton::Month, metrics).0,
			CalendarView::Schedule => range_heading_lines(DateButton::Date, metrics).0,
			CalendarView::Week | CalendarView::Day => header_lines(metrics, true),
		});
		metrics.padding + (header_button_height(metrics) + metrics.spacing) * lines
	} else {
		let lines = f32::from(day_header_lines(state, metrics));
		band_top(metrics)
			+ header_button_height(metrics) * lines
			+ band_line_gap(metrics) * (lines - 1.0)
			+ band_gap(metrics)
	}
}

/// Keep the heading's position stable when alarm setting mode changes.
pub(super) fn heading_with_alarm_hint<'a>(
	state: &'a State,
	metrics: &Metrics,
	weekly: bool,
) -> Element<'a, Message> {
	// Loading shows at the foot of the panel, where it moves nothing.
	let mut hint = column![];
	if state.alarms.mode {
		hint = hint.push(
			text("Click a time to set an alarm. Esc cancels.")
				.size(metrics.label() - 1.0)
				.color(colors::ALARM),
		);
	}
	column![header(state, metrics, weekly), hint].into()
}

/// The foot of the calendar while an alarm is ringing: the way to silence it.
///
/// An alarm can go off with any view on screen, so this stays until it has
/// been dismissed. With nothing ringing there is no foot at all.
pub(super) fn dismiss_bar<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	state.alarm_active.then(|| {
		button(text("Dismiss").size(metrics.label()).center().width(Fill))
			.width(Fill)
			.height(metrics.icon_button())
			.on_press(Message::System(SystemMessage::Dismiss))
			.style(crate::ui::controls::danger)
			.into()
	})
}

/// A day task needs a slot unless its linked block is present on that day.
pub(super) fn task_needs_slot(state: &State, event: &Event, _day: NaiveDate) -> bool {
	crate::timeblocking::needs_slot(
		event,
		&state.calendar.events,
		crate::timeblocking::day_start_hour(state),
	)
}

/// How many tasks are unfinished, in the inbox, and on `days` without a slot.
pub(super) fn unresolved_on(state: &State, days: &[NaiveDate]) -> Unresolved {
	let now = crate::clock::now();
	let unslotted: usize = days
		.iter()
		.map(|&day| {
			state
				.calendar
				.events_on(day)
				.into_iter()
				.filter(|event| crate::timeblocking::unslotted_on(event, day, now))
				.count()
		})
		.sum();
	Unresolved {
		unfinished: crate::inbox::unfinished_tasks(state).len(),
		inbox: crate::inbox::tasks(state).len() + state.inbox.invitations.len(),
		unslotted,
	}
}

/// The color a kind of unresolved task is told by; green once none are left.
fn urgency_color(kind: Option<UnresolvedKind>) -> fn(&Theme) -> Color {
	match kind {
		Some(UnresolvedKind::Unfinished) => |theme| theme.extended_palette().danger.base.color,
		Some(UnresolvedKind::Inbox) => |theme| theme.extended_palette().primary.base.color,
		Some(UnresolvedKind::Unslotted) => |theme| theme.extended_palette().warning.base.color,
		None => |theme| theme.extended_palette().success.base.color,
	}
}

/// "N unresolved tasks" over the day view's grid: the unfinished tasks, the
/// inbox, and the tasks on `days` that are not slotted in. The open header
/// uses the urgency color for its fill and outline.
pub(super) fn unresolved_bar<'a>(
	state: &State,
	metrics: &Metrics,
	days: &[NaiveDate],
) -> Element<'a, Message> {
	let summary = unresolved_on(state, days);
	let urgent = summary.most_urgent();
	let color = urgency_color(urgent);
	let open = state.unresolved_open && urgent.is_some();
	let bar_ink: fn(&Theme) -> Color = if open {
		|theme| crate::ui::controls::card_color(theme).text
	} else {
		color
	};
	let border_color = move |theme: &Theme| {
		if open {
			zenosyne_core::theme::tint(color(theme), bar_ink(theme), 0.58)
		} else {
			zenosyne_core::theme::tint(crate::ui::controls::edge_color(theme), color(theme), 0.45)
		}
	};
	let bold = Font {
		weight: Weight::Bold,
		..Font::DEFAULT
	};
	let inner = crate::ui::controls::RADIUS_CONTROL - 1.0;
	let headline = text(summary.headline())
		.size(metrics.label())
		.font(bold)
		.style(move |theme: &Theme| text::Style {
			color: Some(bar_ink(theme)),
		});
	let bar: Element<'a, Message> = if urgent.is_some() {
		let chevron = crate::ui::section_icon::action(
			if open {
				ActionIcon::ChevronDown
			} else {
				ActionIcon::ChevronRight
			},
			14.0,
			bar_ink,
		);
		button(
			row![headline, Space::new().width(Fill), chevron]
				.spacing(8)
				.align_y(Alignment::Center),
		)
		.padding([5.0, 12.0])
		.width(Fill)
		.on_press(Message::Calendar(CalendarMessage::UnresolvedToggled))
		.style(move |theme: &Theme, status| {
			let palette = theme.extended_palette();
			let background = if open {
				let extra = match status {
					button::Status::Hovered => 0.02,
					button::Status::Pressed => 0.03,
					_ => 0.0,
				};
				Some(
					zenosyne_core::theme::tint(
						palette.background.weakest.color,
						color(theme),
						zenosyne_core::theme::calendar::unresolved_tint(
							palette.is_dark,
							crate::theme::is_high_contrast(theme),
						) + extra,
					)
					.into(),
				)
			} else {
				matches!(status, button::Status::Hovered | button::Status::Pressed)
					.then(|| palette.background.weaker.color.into())
			};
			// Inside the 1px border, so its corners follow the border's
			// inner curve; open, the rows below take the bottom ones.
			let radius = if open {
				iced::border::Radius::default().top(inner)
			} else {
				inner.into()
			};
			button::Style {
				background,
				text_color: bar_ink(theme),
				border: iced::Border {
					radius,
					..iced::Border::default()
				},
				..button::Style::default()
			}
		})
		.into()
	} else {
		container(headline).padding([5.0, 12.0]).width(Fill).into()
	};

	let mut content = column![].width(Fill);
	if open {
		// Paint the divider under the button so fractional pixel boundaries
		// cannot expose the card between the header fill and its lower edge.
		content = content.push(
			container(bar)
				.padding(iced::Padding::ZERO.bottom(1.0))
				.style(move |theme: &Theme| container::Style {
					background: Some(border_color(theme).into()),
					border: iced::Border {
						radius: iced::border::Radius::default().top(inner),
						..iced::Border::default()
					},
					..container::Style::default()
				}),
		);
		for (index, kind) in UnresolvedKind::ALL.into_iter().enumerate() {
			if index > 0 {
				content = content.push(unresolved_separator(|theme| {
					theme.extended_palette().background.neutral.color
				}));
			}
			content = content.push(unresolved_row(summary, kind, metrics));
		}
	} else {
		content = content.push(bar);
	}
	container(content)
		.width(Fill)
		.padding(1)
		.clip(true)
		.style(move |theme: &Theme| {
			let card = crate::ui::controls::card_color(theme);
			container::Style {
				background: Some(card.color.into()),
				text_color: Some(card.text),
				border: iced::Border {
					color: border_color(theme),
					width: 1.0,
					radius: crate::ui::controls::RADIUS_CONTROL.into(),
				},
				..crate::ui::controls::beneath_button(theme)
			}
		})
		.into()
}

/// One kind in the opened bar: its count, large, what it means, and Resolve,
/// which opens the Tasks list for it.
fn unresolved_row<'a>(
	summary: Unresolved,
	kind: UnresolvedKind,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let count = summary.count(kind);
	let color = urgency_color(Some(kind));
	let number_size = metrics.label() * 2.0;
	let number = text(summary.display_count(kind).to_string())
		.size(number_size)
		.font(Font {
			weight: Weight::Bold,
			..Font::DEFAULT
		})
		.width(crate::ui::layout::digit_width(number_size, 2))
		.style(move |theme: &Theme| text::Style {
			color: Some(if count > 0 {
				color(theme)
			} else {
				theme
					.extended_palette()
					.secondary
					.base
					.color
					.scale_alpha(0.5)
			}),
		});
	let label = text(kind.label()).size(metrics.label()).font(Font {
		weight: Weight::Semibold,
		..Font::DEFAULT
	});
	let label = if count > 0 {
		label
	} else {
		label.style(text::secondary)
	};
	let words = column![
		label,
		text(kind.detail())
			.size(metrics.label() - 2.0)
			.style(text::secondary),
	]
	.width(Fill);
	let action: Element<'a, Message> = if count > 0 {
		button(text("Resolve").size(metrics.label() - 1.0))
			.padding([4, 10])
			.on_press(Message::Navigation(
				crate::app::NavigationMessage::TaskListOpened(kind),
			))
			.style(crate::ui::controls::secondary)
			.into()
	} else {
		// Nothing to resolve, so nothing to say.
		Space::new().into()
	};
	row![number, words, action]
		.spacing(12)
		.padding(iced::Padding {
			top: 8.0,
			right: 10.0,
			bottom: 8.0,
			left: 10.0,
		})
		.align_y(Alignment::Center)
		.into()
}

fn unresolved_separator<'a>(color: impl Fn(&Theme) -> Color + 'a) -> Element<'a, Message> {
	iced::widget::rule::horizontal(1)
		.style(move |theme: &Theme| iced::widget::rule::Style {
			color: color(theme),
			radius: 0.0.into(),
			fill_mode: iced::widget::rule::FillMode::Full,
			snap: true,
		})
		.into()
}

pub(super) fn all_day_row_on<'a>(
	state: &'a State,
	metrics: &Metrics,
	day: NaiveDate,
	keep_empty: bool,
) -> Option<Element<'a, Message>> {
	let deadlines = state
		.calendar
		.deadline_markers_on(day, &state.config.calendar);
	let mut events: Vec<_> = state
		.calendar
		.all_day_events_on(day, &state.config.calendar)
		.chain(deadlines.iter().filter(|event| event.all_day))
		.collect();
	let sources = state.calendar.display_sources(&state.config.calendar);
	events.sort_by_key(|e| {
		(
			sources
				.iter()
				.position(|source| source.id == e.source_id())
				.unwrap_or(usize::MAX),
			!crate::timeblocking::overdue(e),
			crate::timeblocking::metadata(e).order,
		)
	});
	events.retain(|event| {
		calendar::deadline::is_marker(event)
			|| !event.is_task()
			|| task_needs_slot(state, event, day)
			|| crate::timeblocking::overdue(event)
			// A task on "All-day combined" shows here as well as at its time.
			|| event.all_day_combined()
	});
	events.retain(|event| {
		state
			.calendar
			.search_shows(event, day, &state.config.calendar)
	});
	// The task in the air, shown first so it is in sight however full the
	// day already is.
	let preview = crate::ui::drop_preview::on_day(state, day)
		.map(|task| crate::ui::drop_preview::chip(state, &task, metrics.label()));
	let chips: Vec<Element<'a, Message>> = preview
		.into_iter()
		.chain(events.into_iter().map(|event| {
			if event.is_task() && !calendar::deadline::is_marker(event) {
				weekly_task_chip(state, event, metrics)
			} else {
				all_day_chip(state, event, metrics)
			}
		}))
		.collect();

	if chips.is_empty() && !keep_empty {
		return None;
	}

	let dragging = state.timeblocking.dragging.is_some();
	let content = column(chips).spacing(4.0).width(Fill);
	Some(
		mouse_area(
			container(crate::ui::controls::scrollable(content))
				.max_height(180)
				.style(move |theme: &Theme| drop_zone_style(theme, dragging)),
		)
		.on_release(Message::TimeBlocking(crate::timeblocking::Action::DropDay))
		.into(),
	)
}

/// Outlines a place a task in the air can be dropped, in the theme's primary
/// color, so the destination is clear while dragging.
pub(super) fn drop_zone_style(theme: &Theme, active: bool) -> container::Style {
	let palette = theme.extended_palette();
	container::Style {
		background: Some(
			if active {
				palette.primary.weak.color
			} else {
				Color::TRANSPARENT
			}
			.into(),
		),
		border: iced::Border {
			color: if active {
				palette.primary.strong.color
			} else {
				Color::TRANSPARENT
			},
			width: if active { 1.0 } else { 0.0 },
			radius: crate::ui::controls::RADIUS_ROW.into(),
		},
		..container::Style::default()
	}
}

/// The fill of a task in a day and the ink on it: its own color, as at a time on
/// the grid.
pub(super) fn task_paint(
	state: &State,
	task: &Event,
) -> impl Fn(&Theme) -> (Color, Color) + Copy + use<> {
	let color = if state.calendar.search.hides_details(task) {
		PRIVATE_COLOR
	} else {
		task.display_color(&state.config.calendar, &state.calendar.calendars)
	};
	let tuned = state.config.appearance.calendar_tuning();
	move |theme| event_paint(theme, color, tuned)
}

pub(crate) fn weekly_task_chip<'a>(
	state: &'a State,
	task: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let hidden = state.calendar.search.hides_details(task);
	let paint = task_paint(state, task);
	// The checkbox and the title reach the chip's edges, so an outline of their
	// own under the pointer would be drawn over the chip's.
	let style = move |theme: &Theme, status| button::Style {
		background: None,
		text_color: paint(theme).1,
		..crate::ui::controls::bare(theme, status)
	};
	let mut check = button(
		text(if task.completed && !hidden {
			"●"
		} else {
			"○"
		})
		.size(metrics.label()),
	)
	.padding(2)
	.style(style);
	if state.task_operations.busy.is_empty() && !hidden {
		check = check.on_press(Message::Task(TaskMessage::TaskToggled(task.id.clone())));
	}
	let label = if hidden {
		PRIVATE_TITLE.to_owned()
	} else {
		crate::timeblocking::task_label(task)
	};
	let title = button(
		text(label)
			.size(metrics.label())
			.font(crate::ui::controls::pending_font(
				iced::Font::DEFAULT,
				task.details.unconfirmed(),
			)),
	)
	.padding([3, 2])
	.width(Fill)
	.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())))
	.style(style);
	let chip = super::super::task_drag::task_drag(
		button(row![check, title].spacing(2).align_y(Alignment::Center))
			.padding(0)
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())))
			.style(move |theme: &Theme, status| {
				let (fill, ink) = paint(theme);
				event_chip_style(theme, fill, ink, status, false)
			}),
		&task.id,
		state.timeblocking.dragging.as_deref(),
	);
	crate::ui::controls::unconfirmed(chip, &task.details, false)
}

pub(super) fn all_day_chip<'a>(
	state: &State,
	event: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let hidden = state.calendar.search.hides_details(event);
	let color = if hidden {
		PRIVATE_COLOR
	} else {
		event.display_color(&state.config.calendar, &state.calendar.calendars)
	};
	let tuned = state.config.appearance.calendar_tuning();
	let selected = state.calendar.open_event.as_ref() == Some(&event.id);

	let title = if hidden {
		PRIVATE_TITLE.to_owned()
	} else if event.completed && !event.details.habit {
		format!("✓ {}", event.title)
	} else {
		event.title.clone()
	};

	let id = event.id.clone();
	// An invitation waiting for an answer looks as it does on the grid, in the
	// theme's soft primary. A widget border cannot be dotted, so its edge is
	// a solid line of the strong primary instead.
	let invitation = !hidden && state.calendar.shows_invitation(event);
	crate::ui::controls::unconfirmed(
		button(event_label(state, event, title, metrics.label()))
			.padding([4.0, 8.0])
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventOpened(id)))
			.style(move |theme: &Theme, status| {
				if invitation {
					let primary = theme.extended_palette().primary;
					let mut style = event_chip_style(
						theme,
						primary.weak.color,
						primary.weak.text,
						status,
						selected,
					);
					if style.border.width < 2.0 {
						style.border.color = primary.strong.color;
					}
					style.border.width = style.border.width.max(1.5);
					style
				} else {
					let (fill, ink) = event_paint(theme, color, tuned);
					event_chip_style(theme, fill, ink, status, selected)
				}
			}),
		&event.details,
		state.calendar.reply_pending(event).is_some(),
	)
}

pub(super) fn event_chip_style(
	theme: &Theme,
	color: Color,
	ink: Color,
	status: button::Status,
	selected: bool,
) -> button::Style {
	let active = selected || matches!(status, button::Status::Hovered | button::Status::Pressed);
	let border = if active {
		ink
	} else {
		zenosyne_core::theme::calendar::edge(color, ink, crate::theme::is_high_contrast(theme))
	};
	button::Style {
		background: Some(color.into()),
		text_color: ink,
		border: iced::Border {
			color: border,
			width: if active { 2.0 } else { 1.0 },
			radius: EVENT_RADIUS.into(),
		},
		shadow: crate::ui::controls::elevated(theme, zenosyne_core::theme::EVENT_CHIP),
		..button::Style::default()
	}
}

/// Pulls a color toward white so a hovered chip reads as raised.
pub(super) fn lift(color: Color) -> Color {
	Color {
		r: color.r + (1.0 - color.r) * 0.28,
		g: color.g + (1.0 - color.g) * 0.28,
		b: color.b + (1.0 - color.b) * 0.28,
		a: color.a,
	}
}

/// A swatch that can be tapped, used for a task list's color and in the
/// picker itself. `selected` draws a brighter ring so the current color reads.
pub(crate) fn swatch_button<'a>(
	color: Color,
	selected: bool,
	on_press: Message,
) -> Element<'a, Message> {
	button(iced::widget::Space::new())
		.width(Length::Fixed(14.0))
		.height(Length::Fixed(14.0))
		.padding(0.0)
		.on_press(on_press)
		.style(move |_theme, status| swatch_style(color, selected, status))
		.into()
}

pub(super) fn swatch_style(color: Color, selected: bool, status: button::Status) -> button::Style {
	let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
	button::Style {
		background: Some(if hovered { lift(color) } else { color }.into()),
		text_color: on_color(color),
		border: iced::Border {
			color: if selected {
				Color::WHITE
			} else {
				Color::BLACK.scale_alpha(0.45)
			},
			width: if selected { 2.0 } else { 1.0 },
			radius: crate::ui::controls::RADIUS_SMALL.into(),
		},
		..button::Style::default()
	}
}

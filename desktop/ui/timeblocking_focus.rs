//! One time block as a page, in two lanes against the clock: the plan on the
//! left, what actually happened on the right. A status bar above runs the
//! Pomodoro. The block's end is drawn as a strong line with a marker that
//! offers to extend the block, and whatever follows the block shows under
//! it so it is not forgotten.
use super::layout::Metrics;
use crate::app::{EventMessage, TaskMessage};
use crate::calendar::time_format::{self, TimeFormat};
use crate::ui::button;
use crate::{
	app::{Message, State},
	calendar::Event,
	task_work,
	timeblocking::{self as tb, Action, DistractionCause},
};
use chrono::{DateTime, Local, Utc};
use iced::widget::canvas::{Frame, Geometry, Path, Stroke, Text};
use iced::widget::{
	Space, canvas, column, container, mouse_area, progress_bar, responsive, rich_text, row, span,
	stack, text,
};
use iced::{Color, Element, Fill, Length, Point, Rectangle, Size, Theme, mouse};
use zenosyne_core::focus::{self as model, Control, Progress, Span};
use zenosyne_core::pomodoro::{Forecast, Mode};

/// Below this width the status bar's buttons go under the clock.
const NARROW_BELOW: f32 = 430.0;
/// Below this height the page scrolls instead of crushing the timeline.
const SHORT_BELOW: f32 = 420.0;
const SHORT_TIMELINE: f32 = 300.0;
/// From this width the Actual lane is wide enough to name what it holds.
const WIDE_FROM: f32 = 560.0;
const WIDE_LANE: f32 = 124.0;
const NARROW_LANE: f32 = 40.0;
/// The time labels' column, and where the lines across the page start.
const LABEL_WIDTH: f32 = 32.0;
const LINE_LEFT: f32 = 36.0;
/// Where the plan's cards start, and the room between them and the lane.
const CARD_LEFT: f32 = 40.0;
const CARD_GAP: f32 = 8.0;
/// Room above and below the timeline for the outermost labels.
const TOP: f32 = 8.0;
const BOTTOM: f32 = 6.0;
/// The closest two time labels can be without overlapping.
const LABEL_SPACING: f32 = 15.0;
const BAR_HEIGHT: f32 = 32.0;
const BAR_RADIUS: f32 = 4.0;
const END_MARKER_HEIGHT: f32 = 22.0;
const NOW_RED: Color = Color::from_rgb(231.0 / 255.0, 66.0 / 255.0, 57.0 / 255.0);
const SEMIBOLD: iced::Font = iced::Font {
	weight: iced::font::Weight::Semibold,
	..iced::Font::DEFAULT
};

fn msg(action: impl Into<Message>) -> Message {
	action.into()
}

fn work_now(state: &State) -> DateTime<Utc> {
	state
		.work_tracking
		.work_now
		.unwrap_or_else(crate::clock::utc_now)
}

fn lane_width(width: f32) -> f32 {
	if width >= WIDE_FROM {
		WIDE_LANE
	} else {
		NARROW_LANE
	}
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let block = state
		.timeblocking
		.focus
		.as_deref()
		.and_then(|id| state.calendar.event(id));
	let narrow = metrics.size.width < NARROW_BELOW;
	let short = metrics.size.height < SHORT_BELOW;
	let body: Element<'a, Message> =
		if let Some(block) = block {
			let header = row![
				text(block.title.clone())
					.size(18)
					.font(SEMIBOLD)
					.width(Fill),
				super::pane_actions::menu(
					state,
					crate::app::PaneMenu::Focus,
					metrics,
					[
						("Plan time block", Some(msg(Action::Plan(block.id.clone())))),
						super::pane_actions::copy("Copy title", &block.title),
					],
				),
				button(text("Close").size(13))
					.on_press(msg(Action::CloseView))
					.style(crate::ui::controls::ghost)
			]
			.spacing(6)
			.align_y(iced::Center);
			let lane = lane_width(metrics.size.width - 20.0);
			let headings = row![
				Space::new().width(CARD_LEFT),
				text("Plan").size(11).style(text::secondary).width(Fill),
				text("Actual")
					.size(11)
					.style(text::secondary)
					.width(lane)
					.align_x(iced::Center),
			];
			let block_id = block.id.clone();
			let schedule = responsive(move |size| {
				let block = state
					.calendar
					.event(&block_id)
					.expect("block exists while view is rendered");
				timeline(state, block, size)
			});
			let body = column![header, status_bar(state, block, narrow)].spacing(8);
			if short {
				// Too little room for everything: only now does the page scroll,
				// and the timeline inside it keeps a usable height.
				crate::ui::controls::scrollable(body.push(
					column![headings, schedule.height(Length::Fixed(SHORT_TIMELINE))].spacing(2),
				))
				.height(Fill)
				.into()
			} else {
				body.push(column![headings, schedule.height(Fill)].spacing(2))
					.into()
			}
		} else {
			column![
				text("This time block is no longer available"),
				crate::ui::controls::quiet_button("Close").on_press(msg(Action::CloseView))
			]
			.into()
		};
	// The whole window, like every other page: nothing behind it is reachable,
	// so the press and scroll handlers stop input from falling through. An idle
	// interaction also keeps covered controls from reacting to hover.
	mouse_area(
		container(body)
			.padding(10)
			.width(Fill)
			.height(Fill)
			.style(|theme: &Theme| {
				let p = theme.extended_palette();
				container::Style {
					background: Some(p.background.base.color.into()),
					text_color: Some(p.background.base.text),
					..Default::default()
				}
			}),
	)
	.on_press(Message::Ignored)
	.on_scroll(|_| Message::Ignored)
	.interaction(mouse::Interaction::Idle)
	.into()
}

/// The Pomodoro as one long bar: which part of the cycle it is in on the
/// left, the time that part has left on the right, which opens its settings.
/// Beside it, the block's quick notes: a distraction, and the brain dump.
fn status_bar<'a>(state: &'a State, block: &'a Event, narrow: bool) -> Element<'a, Message> {
	let timer = &state.config.pomodoro;
	let now = work_now(state);
	let status = timer.status(state.config.task_work.active().is_some(), now);
	let open = state.work_tracking.pomodoro_menu;
	let active = status.active();
	let clock = button(
		text(status.clock())
			.size(14)
			.font(SEMIBOLD)
			.wrapping(text::Wrapping::None),
	)
	.padding([2, 7])
	.on_press(msg(crate::focus::Action::PomodoroMenu(!open)))
	.style(move |theme: &Theme, status| {
		let p = theme.extended_palette();
		button::Style {
			background: (open
				|| matches!(status, button::Status::Hovered | button::Status::Pressed))
			.then(|| p.background.weak.color.into()),
			text_color: if active {
				p.background.base.text
			} else {
				p.secondary.base.color
			},
			border: iced::Border {
				radius: 3.0.into(),
				..Default::default()
			},
			..Default::default()
		}
	});
	let clock = super::anchored_menu::anchored_dropdown(
		clock,
		pomodoro_settings(timer),
		open,
		msg(crate::focus::Action::PomodoroMenu(false)),
		250.0,
	);
	let line = row![
		text(status.label())
			.size(13)
			.font(SEMIBOLD)
			.width(Fill)
			.wrapping(text::Wrapping::None),
		clock,
	]
	.spacing(8)
	.height(Fill)
	.align_y(iced::Center)
	.padding(iced::Padding {
		top: 0.0,
		right: 3.0,
		bottom: 0.0,
		left: 10.0,
	});
	let paused = status.mode == Mode::Paused;
	let underline = progress_bar(0.0..=1.0, status.spent())
		.girth(2)
		.length(Fill)
		.style(move |theme: &Theme| {
			let p = theme.extended_palette();
			progress_bar::Style {
				background: Color::TRANSPARENT.into(),
				bar: if paused {
					p.background.stronger.color
				} else {
					p.primary.base.color
				}
				.into(),
				border: iced::Border::default(),
			}
		});
	let clock_bar = container(stack![
		line,
		container(underline)
			.padding([0, 1])
			.height(Fill)
			.align_bottom(Fill),
	])
	.width(Fill)
	.height(BAR_HEIGHT)
	.style(bar_surface);

	let (_, minutes) = state.config.task_work.distracted(&tb::block_key(block));
	let mut distracted = row![
		canvas(Target).width(16).height(16),
		text("Distracted").size(13)
	]
	.spacing(6)
	.align_y(iced::Center);
	if minutes > 0 {
		distracted = distracted.push(
			text(format!("{minutes}m"))
				.size(13)
				.style(text::danger)
				.wrapping(text::Wrapping::None),
		);
	}
	let distracted = bar_button(distracted, crate::focus::Action::OpenDistraction.into());
	let dump_day = block.start.date_naive();
	let dump = bar_button(
		text("Brain dump").size(13),
		Message::BrainDump(crate::brain_dump::Action::Open(dump_day)),
	);
	let skip = (status.mode == Mode::Break).then(|| {
		bar_button(
			text("Skip break").size(13),
			crate::focus::Action::SkipBreak.into(),
		)
	});
	if narrow {
		let mut buttons = row![].spacing(4);
		if let Some(skip) = skip {
			buttons = buttons.push(skip);
		}
		column![
			clock_bar,
			buttons
				.push(distracted)
				.push(dump)
				.wrap()
				.vertical_spacing(4)
		]
		.spacing(4)
		.into()
	} else {
		let mut bar = row![clock_bar].spacing(4).align_y(iced::Center);
		if let Some(skip) = skip {
			bar = bar.push(skip);
		}
		bar.push(distracted).push(dump).into()
	}
}

fn bar_surface(theme: &Theme) -> container::Style {
	let card = crate::ui::controls::card_color(theme);
	container::Style {
		background: Some(card.color.into()),
		text_color: Some(card.text),
		border: iced::Border {
			color: crate::ui::controls::edge_color(theme),
			width: 1.0,
			radius: BAR_RADIUS.into(),
		},
		..Default::default()
	}
}

/// A button the height of the status bar, with its smaller corners.
fn bar_button<'a>(
	content: impl Into<Element<'a, Message>>,
	on_press: Message,
) -> Element<'a, Message> {
	button(container(content).center_y(Fill))
		.height(BAR_HEIGHT)
		.padding([0, 9])
		.on_press(on_press)
		.style(|theme: &Theme, status| {
			let mut style = crate::ui::controls::secondary(theme, status);
			style.border.radius = BAR_RADIUS.into();
			style.shadow = iced::Shadow::default();
			style
		})
		.into()
}

/// How long work and breaks last, and a way to start over.
fn pomodoro_settings(timer: &crate::pomodoro::Pomodoro) -> Element<'_, Message> {
	let length = |label: &'static str, minutes: u32, work: bool| {
		let step = |sign: &'static str, delta: i32| {
			button(text(sign).size(14).center())
				.width(28)
				.padding([1, 0])
				.style(small_corners(crate::ui::controls::secondary))
				.on_press(msg(crate::focus::Action::PomodoroMinutes(work, delta)))
		};
		row![
			text(label).size(13).width(Fill),
			step("−", -1),
			text(format!("{minutes} min"))
				.size(13)
				.width(56)
				.align_x(iced::Center),
			step("+", 1),
		]
		.spacing(4)
		.align_y(iced::Center)
	};
	let mut body = column![
		text("POMODORO").size(10).style(text::secondary),
		length("Work", timer.work_minutes, true),
		length("Break", timer.break_minutes, false),
	]
	.spacing(8);
	if !timer.fresh() {
		body = body.push(
			button(text("Restart work interval").size(12))
				.padding([2, 6])
				.on_press(msg(crate::focus::Action::PomodoroReset))
				.style(small_corners(crate::ui::controls::ghost)),
		);
	}
	popover(body)
}

/// A small floating card, as the menus on this page are.
fn popover<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	container(content)
		.padding(10)
		.width(Fill)
		.style(|theme: &Theme| {
			let mut style = crate::ui::controls::surface(theme);
			style.border.radius = 6.0.into();
			style
		})
		.into()
}

/// A button style with this page's smaller corners.
fn small_corners(
	style: fn(&Theme, button::Status) -> button::Style,
) -> impl Fn(&Theme, button::Status) -> button::Style {
	move |theme, status| {
		let mut style = style(theme, status);
		style.border.radius = BAR_RADIUS.into();
		style
	}
}

/// Where things go on the timeline, which is fitted to the height it has.
#[derive(Debug, Clone, Copy)]
struct Geometry2 {
	span: Span,
	width: f32,
	height: f32,
	lane: f32,
}

impl Geometry2 {
	fn y(&self, at: DateTime<Local>) -> f32 {
		TOP + self.span.at(at) * (self.height - TOP - BOTTOM).max(1.0)
	}
	fn y_utc(&self, at: DateTime<Utc>) -> f32 {
		self.y(at.with_timezone(&Local))
	}
	/// The right edge of the plan's cards.
	fn plan_right(&self) -> f32 {
		(self.width - self.lane - CARD_GAP).max(CARD_LEFT + 1.0)
	}
	fn lane_left(&self) -> f32 {
		(self.width - self.lane).max(0.0)
	}
	fn wide(&self) -> bool {
		self.lane >= WIDE_LANE
	}
}

/// `content` placed at this spot on the timeline, as one of its layers.
fn place<'a>(
	x: f32,
	y: f32,
	width: f32,
	height: f32,
	content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
	column![
		Space::new().height(Length::Fixed(y.max(0.0))),
		row![
			Space::new().width(Length::Fixed(x.max(0.0))),
			container(content)
				.width(Length::Fixed(width.max(1.0)))
				.height(Length::Fixed(height.max(1.0))),
		],
	]
	.into()
}

/// The block's tasks against the clock, with the work actually done beside
/// them, fitted to the height it is given. It never scrolls.
fn timeline<'a>(state: &'a State, block: &'a Event, size: Size) -> Element<'a, Message> {
	if size.height < 60.0 {
		return Space::new().width(0.0).height(0.0).into();
	}
	let tasks = tb::assigned_all(state, block);
	let lanes = tb::planner::lanes(block, &tasks);
	let planned_until = model::planned_until(block, &lanes);
	let span = Span::new(block, planned_until);
	let geo = Geometry2 {
		span,
		width: size.width,
		height: size.height,
		lane: lane_width(size.width),
	};
	let now = work_now(state);
	let time_format = state.config.appearance.time_format;
	let following = crate::focus::following(state, block);
	let log = &state.config.task_work;
	let timer = &state.config.pomodoro;
	let status = timer.status(log.active().is_some(), now);
	let unplanned =
		(planned_until < block.end).then_some((planned_until.max(block.start), block.end));
	let ahead: Vec<&Event> = following
		.iter()
		.copied()
		.filter(|event| event.start < span.until)
		.collect();

	let mut layers: Vec<Element<'a, Message>> = vec![
		canvas(Backdrop {
			geo,
			now,
			time_format,
			unplanned,
		})
		.width(Fill)
		.height(Fill)
		.into(),
	];

	// What follows the block, under its end, so it is not forgotten.
	let end_y = geo.y(block.end);
	for event in &ahead {
		let top = geo.y(event.start).max(end_y + 3.0);
		let bottom = geo.y(event.end).min(geo.height - 1.0);
		if bottom - top < 10.0 {
			continue;
		}
		layers.push(place(
			CARD_LEFT,
			top,
			geo.plan_right() - CARD_LEFT,
			bottom - top,
			following_card(state, event, bottom - top),
		));
	}
	if ahead.is_empty() && geo.height - BOTTOM - end_y >= 18.0 {
		let note = match following.first() {
			Some(next) => format!(
				"Next: {} at {}",
				next.title,
				time_format::clock(next.start, time_format)
			),
			None => "Nothing after this block".to_owned(),
		};
		layers.push(place(
			CARD_LEFT + 2.0,
			end_y + 4.0,
			geo.plan_right() - CARD_LEFT,
			16.0,
			text(note)
				.size(11.5)
				.style(text::secondary)
				.wrapping(text::Wrapping::None),
		));
	}

	// The plan: each task where it is planned, in its stream's column.
	let current = tb::current_task(state, block).map(|task| task.id.as_str());
	let columns = lanes.len().max(1) as f32;
	let column_width = ((geo.plan_right() - CARD_LEFT) - 4.0 * (columns - 1.0)) / columns;
	for (index, stream) in lanes.iter().enumerate() {
		let x = CARD_LEFT + index as f32 * (column_width + 4.0);
		for item in &stream.items {
			let top = geo.y(block.start + chrono::Duration::minutes(item.start));
			let bottom = geo.y(block.start + chrono::Duration::minutes(item.end));
			let height = (bottom - top - 3.0).max(4.0);
			layers.push(place(
				x,
				top,
				column_width,
				height,
				crate::ui::controls::unconfirmed(
					plan_card(
						state,
						item.task,
						column_width,
						height,
						current == Some(item.task.id.as_str()),
						now,
					),
					&item.task.details,
					false,
				),
			));
		}
	}

	// Time the plan leaves free, with a way to fill it.
	if let Some((from, to)) = unplanned {
		let top = geo.y(from);
		let height = geo.y(to) - top - 3.0;
		if height >= 12.0 {
			let free = model::minutes((to - from).num_minutes().max(0) as u64);
			let mut label = row![
				text(format!("{free} unplanned"))
					.size(12)
					.style(text::secondary)
					.wrapping(text::Wrapping::None)
			]
			.spacing(8)
			.align_y(iced::Center);
			if height >= 26.0 {
				label = label.push(
					button(text("Add task").size(12))
						.padding([1, 8])
						.on_press(msg(Action::Plan(block.id.clone())))
						.style(small_corners(crate::ui::controls::secondary)),
				);
			}
			layers.push(place(
				CARD_LEFT,
				top,
				geo.plan_right() - CARD_LEFT,
				height,
				container(label).center(Fill).clip(true),
			));
		}
	}

	// What actually happened: the Pomodoro's next break, the work done and
	// the time lost.
	layers.push(
		canvas(Forecasts {
			geo,
			forecast: (now < span.until.with_timezone(&Utc))
				.then(|| status.forecast(timer, now))
				.flatten(),
			time_format,
		})
		.width(Fill)
		.height(Fill)
		.into(),
	);
	for worked in model::worked(log, block, &span, now) {
		let top = geo.y_utc(worked.start.max(span.start.with_timezone(&Utc)));
		let bottom = geo.y_utc(worked.end.min(span.until.with_timezone(&Utc)));
		let height = (bottom - top).max(4.0);
		layers.push(place(
			geo.lane_left() + 4.0,
			top,
			geo.lane - 8.0,
			height,
			session_box(&worked, height, geo.wide()),
		));
	}
	let open_distraction = state.work_tracking.distraction_menu;
	for lost in model::lost(log, block) {
		let top = geo.y_utc(lost.start);
		let bottom = geo.y_utc(lost.end);
		if bottom < 0.0 || top > geo.height {
			continue;
		}
		let top = top.max(0.0);
		let height = (bottom.min(geo.height) - top).max(4.0);
		let open = open_distraction == Some(lost.index);
		let edge = container(Space::new())
			.width(3)
			.height(Fill)
			.style(|theme: &Theme| container::Style {
				background: Some(theme.extended_palette().danger.base.color.into()),
				..Default::default()
			});
		let mark = button(row![edge, Space::new().width(Fill)].height(Fill))
			.width(Fill)
			.height(Fill)
			.padding(0)
			.on_press(msg(crate::focus::Action::DistractionMenu(
				(!open).then_some(lost.index),
			)))
			.style(move |theme: &Theme, status| {
				let danger = theme.extended_palette().danger.base.color;
				let hovered =
					open || matches!(status, button::Status::Hovered | button::Status::Pressed);
				button::Style {
					background: Some(danger.scale_alpha(if hovered { 0.32 } else { 0.18 }).into()),
					..Default::default()
				}
			});
		let menu = distraction_menu(state, &lost);
		layers.push(place(
			geo.lane_left(),
			top,
			geo.lane,
			height,
			super::anchored_menu::anchored_dropdown(
				mark,
				menu,
				open,
				msg(crate::focus::Action::DistractionMenu(None)),
				210.0,
			),
		));
	}

	// The end, marked so it cannot be missed. It opens the ways to extend
	// the block.
	let label = format!(
		"{} {}",
		if now < block.end.with_timezone(&Utc) {
			"Ends"
		} else {
			"Ended"
		},
		time_format::clock(block.end, time_format)
	);
	let marker_width = (label.chars().count() as f32 * 6.6 + 20.0).min(geo.width - LINE_LEFT);
	let end_open = state.work_tracking.end_menu;
	let marker = button(
		text(label)
			.size(11.5)
			.font(SEMIBOLD)
			.wrapping(text::Wrapping::None)
			.center()
			.width(Fill)
			.height(Fill),
	)
	.width(Fill)
	.height(Fill)
	.padding(0)
	.on_press(msg(crate::focus::Action::EndMenu(!end_open)))
	.style(move |theme: &Theme, status| {
		let p = theme.extended_palette();
		let hovered =
			end_open || matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: Some(
				if hovered {
					p.background.base.text
				} else {
					p.background.weakest.color
				}
				.into(),
			),
			text_color: if hovered {
				p.background.base.color
			} else {
				p.background.base.text
			},
			border: iced::Border {
				color: p.background.base.text,
				width: 1.5,
				radius: (END_MARKER_HEIGHT / 2.0).into(),
			},
			..Default::default()
		}
	});
	layers.push(place(
		geo.width - marker_width,
		end_y - END_MARKER_HEIGHT / 2.0,
		marker_width,
		END_MARKER_HEIGHT,
		super::anchored_menu::anchored_dropdown(
			marker,
			end_menu(state, block, &following),
			end_open,
			msg(crate::focus::Action::EndMenu(false)),
			250.0,
		),
	));

	layers.push(
		canvas(NowLine {
			geo,
			now,
			time_format,
		})
		.width(Fill)
		.height(Fill)
		.into(),
	);
	stack(layers).width(Fill).height(Fill).into()
}

/// One task of the plan: tick it off, open it, start or stop work on it.
/// It fills from the top as its estimate is used up, and turns amber once
/// it has taken longer than planned.
fn plan_card<'a>(
	state: &'a State,
	task: &'a Event,
	width: f32,
	height: f32,
	current: bool,
	now: DateTime<Utc>,
) -> Element<'a, Message> {
	// Too narrow for the button beside the title: it goes under it.
	let cramped = width < 170.0;
	let status = tb::task_status(task);
	let open = status == tb::TaskStatus::Active;
	let progress = Progress::of(task, &state.config.task_work, now);
	let over = open && progress.over();
	let tiny = height < 24.0;
	let medium = height >= 46.0;
	let mut line = row![].spacing(8).align_y(if medium {
		iced::Alignment::Start
	} else {
		iced::Alignment::Center
	});
	if !tiny {
		line = line.push(check(state, task));
	}
	let mut words = column![].spacing(2).width(Fill);
	if height >= 15.0 {
		words = words.push(
			button(title_text(
				task,
				if tiny { 11.0 } else { 13.5 },
				current && open,
				if medium && !cramped {
					text::Wrapping::WordOrGlyph
				} else {
					text::Wrapping::None
				},
			))
			.padding(0)
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())))
			.style(|theme: &Theme, status| {
				let p = theme.extended_palette();
				button::Style {
					text_color: p.background.base.text,
					background: matches!(status, button::Status::Hovered | button::Status::Pressed)
						.then(|| p.background.base.text.scale_alpha(0.05).into()),
					border: iced::Border {
						radius: 3.0.into(),
						..Default::default()
					},
					..Default::default()
				}
			}),
		);
	}
	if medium {
		words = words.push(
			text(progress.label())
				.size(11.5)
				.style(if over { text::warning } else { text::secondary })
				.wrapping(text::Wrapping::None),
		);
	}
	if open && !tiny && cramped && (height >= 76.0 || current) {
		words = words.push(control_button(state, task, current, true));
	}
	line = line.push(words);
	if open && !tiny && !cramped {
		line = line.push(control_button(state, task, current, height < 46.0));
	}
	let padding = if medium {
		iced::Padding {
			top: 6.0,
			right: 6.0,
			bottom: 4.0,
			left: 8.0,
		}
	} else {
		iced::Padding {
			top: 0.0,
			right: 6.0,
			bottom: 0.0,
			left: if tiny { 6.0 } else { 8.0 },
		}
	};
	let content = container(line).padding(padding).width(Fill).height(Fill);
	let fill_height = if open {
		(height * progress.fill()).floor()
	} else {
		0.0
	};
	let fill = container(Space::new())
		.width(Fill)
		.height(Length::Fixed(fill_height.max(0.0)))
		.style(move |theme: &Theme| {
			let p = theme.extended_palette();
			container::Style {
				background: Some(
					if over {
						p.warning.weak.color
					} else {
						p.primary.weak.color
					}
					.into(),
				),
				border: iced::Border {
					radius: (BAR_RADIUS - 1.0).into(),
					..Default::default()
				},
				..Default::default()
			}
		});
	// The stack takes the card's size rather than its first layer's.
	let card = container(stack![fill, content].width(Fill).height(Fill))
		.width(Fill)
		.height(Length::Fixed(height))
		.padding(1)
		.clip(true)
		.style(move |theme: &Theme| {
			let p = theme.extended_palette();
			let (background, edge) = if !open {
				(p.background.base.color, p.background.neutral.color)
			} else if over {
				(p.background.weakest.color, p.warning.base.color)
			} else if current {
				(p.background.weakest.color, p.primary.base.color)
			} else {
				(
					p.background.weakest.color,
					crate::ui::controls::edge_color(theme),
				)
			};
			container::Style {
				background: Some(background.into()),
				text_color: Some(p.background.base.text),
				border: iced::Border {
					color: edge,
					width: 1.0,
					radius: BAR_RADIUS.into(),
				},
				..Default::default()
			}
		});
	super::motion::squash(card, state.motion.mark(&task.id))
}

/// The circle that ticks a task off.
fn check<'a>(state: &'a State, task: &'a Event) -> Element<'a, Message> {
	let done = tb::task_status(task) == tb::TaskStatus::Completed;
	let mut check = button(text(if done { "✓" } else { "" }).size(11).center())
		.width(17)
		.height(17)
		.padding(0)
		.style(move |theme: &Theme, status| {
			let p = theme.extended_palette();
			let edge = match status {
				button::Status::Hovered | button::Status::Pressed => p.success.base.color,
				_ => p.background.stronger.color,
			};
			button::Style {
				background: done.then(|| p.success.base.color.into()),
				text_color: p.success.base.text,
				border: iced::Border {
					color: if done { p.success.base.color } else { edge },
					width: 1.5,
					radius: 9.0.into(),
				},
				..Default::default()
			}
		});
	if state.task_operations.busy.is_empty() {
		check = check.on_press(Message::Task(TaskMessage::TaskToggled(task.id.clone())));
	}
	check.into()
}

/// Start, stop, or on a break choose what comes next. The current task's
/// button stands out; the others stay quiet.
fn control_button<'a>(
	state: &'a State,
	task: &'a Event,
	current: bool,
	small: bool,
) -> Element<'a, Message> {
	let control = model::control(
		&tb::task_key(task),
		&state.config.task_work,
		&state.config.pomodoro,
	);
	let stop = control == Control::Stop;
	let mut action = button(text(control.label()).size(12).center())
		.height(if small { 20 } else { 22 })
		.padding([0, 9])
		.style(move |theme: &Theme, status| {
			let p = theme.extended_palette();
			if stop {
				let mut style = crate::ui::controls::secondary(theme, status);
				style.text_color = p.danger.base.color;
				style.border.color = p.danger.base.color.scale_alpha(0.6);
				style.border.radius = BAR_RADIUS.into();
				style.shadow = iced::Shadow::default();
				return style;
			}
			let mut style = if current {
				crate::ui::controls::primary(theme, status)
			} else {
				crate::ui::controls::secondary(theme, status)
			};
			style.border.radius = BAR_RADIUS.into();
			style.shadow = iced::Shadow::default();
			style
		});
	if stop || !state.task_operations.busy.contains_task(&task.id) {
		action = action.on_press(msg(if stop {
			crate::focus::Action::StopWork(task.id.clone())
		} else {
			crate::focus::Action::StartWork(task.id.clone())
		}));
	}
	action.into()
}

/// A task's title on this page. Ignored tasks are struck through and
/// finished ones fade.
fn title_text<'a>(
	task: &'a Event,
	size: f32,
	bold: bool,
	wrapping: text::Wrapping,
) -> Element<'a, Message> {
	let font = if bold { SEMIBOLD } else { iced::Font::DEFAULT };
	let font = crate::ui::controls::pending_font(font, task.details.unconfirmed());
	if tb::task_status(task) == tb::TaskStatus::Ignored {
		rich_text::<(), _, _, _>([span(task.title.as_str()).strikethrough(true).font(font)])
			.size(size)
			.width(Fill)
			.wrapping(wrapping)
			.style(text::secondary)
			.into()
	} else {
		text(&task.title)
			.size(size)
			.font(font)
			.width(Fill)
			.wrapping(wrapping)
			.style(if task.completed {
				text::secondary
			} else {
				text::default
			})
			.into()
	}
}

/// Something that comes after the block, in its calendar color, quieter
/// than the plan's own cards.
fn following_card<'a>(state: &'a State, event: &'a Event, height: f32) -> Element<'a, Message> {
	let color = event.display_color(&state.config.calendar, &state.calendar.calendars);
	let when = time_format::clock(event.start, state.config.appearance.time_format);
	let words = row![
		text(when)
			.size(11)
			.style(text::secondary)
			.wrapping(text::Wrapping::None),
		text(event.title.clone())
			.size(12)
			.width(Fill)
			.wrapping(text::Wrapping::None),
	]
	.spacing(6)
	.align_y(if height >= 30.0 {
		iced::Alignment::Start
	} else {
		iced::Alignment::Center
	});
	let stripe = container(Space::new())
		.width(3)
		.height(Fill)
		.style(move |_| container::Style {
			background: Some(color.into()),
			..Default::default()
		});
	button(
		row![
			stripe,
			container(words)
				.padding(if height >= 30.0 { [4, 6] } else { [0, 6] })
				.height(Fill)
				.align_y(if height >= 30.0 {
					iced::Alignment::Start
				} else {
					iced::Alignment::Center
				})
		]
		.height(Fill),
	)
	.width(Fill)
	.height(Fill)
	.padding(0)
	.clip(true)
	.on_press(Message::Event(EventMessage::EventOpened(event.id.clone())))
	.style(|theme: &Theme, status| {
		let p = theme.extended_palette();
		let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: Some(
				if hovered {
					p.background.weaker.color
				} else {
					p.background.weakest.color.scale_alpha(0.7)
				}
				.into(),
			),
			text_color: p.background.base.text,
			border: iced::Border {
				color: p.background.strong.color,
				width: 1.0,
				radius: BAR_RADIUS.into(),
			},
			..Default::default()
		}
	})
	.into()
}

/// A stretch of work in the Actual lane. A click opens it for editing.
fn session_box<'a>(worked: &model::Worked, height: f32, wide: bool) -> Element<'a, Message> {
	let minutes = format!("{}m", worked.minutes());
	let label = if wide && height > 28.0 {
		format!("{}\n{minutes}", worked.title)
	} else if wide && height > 13.0 {
		format!("{minutes} · {}", worked.title)
	} else if height > 13.0 {
		minutes
	} else {
		String::new()
	};
	let running = worked.running;
	button(
		text(label)
			.size(10.5)
			.width(Fill)
			.align_x(if wide {
				iced::Alignment::Start
			} else {
				iced::Alignment::Center
			})
			.wrapping(text::Wrapping::None),
	)
	.width(Fill)
	.height(Fill)
	.padding([1, 4])
	.clip(true)
	.on_press(msg(crate::focus::Action::EditSession(worked.index)))
	.style(move |theme: &Theme, status| {
		let p = theme.extended_palette();
		let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: Some(
				if running {
					p.primary.base.color
				} else {
					p.primary.weak.color
				}
				.into(),
			),
			text_color: if running {
				p.primary.base.text
			} else {
				p.background.base.text
			},
			border: iced::Border {
				color: if hovered {
					p.primary.strong.color
				} else {
					p.primary.base.color.scale_alpha(0.7)
				},
				width: 1.0,
				radius: 3.0.into(),
			},
			..Default::default()
		}
	})
	.into()
}

/// What is known about a distraction, with a way to take it back.
fn distraction_menu<'a>(state: &'a State, lost: &model::Lost) -> Element<'a, Message> {
	let at = time_format::clock(
		lost.end.with_timezone(&Local),
		state.config.appearance.time_format,
	);
	popover(
		column![
			text(format!("Distracted {}m", lost.minutes))
				.size(13)
				.font(SEMIBOLD),
			text(format!("Recorded at {at}"))
				.size(12)
				.style(text::secondary),
			button(text("Remove").size(12))
				.padding([2, 8])
				.on_press(msg(crate::focus::Action::RemoveDistraction(lost.index)))
				.style(small_corners(crate::ui::controls::secondary)),
		]
		.spacing(6),
	)
}

/// Where the block ends, and how much longer it can be made. Each choice
/// that would run into what follows is shown but cannot be taken.
fn end_menu<'a>(
	state: &'a State,
	block: &'a Event,
	following: &[&'a Event],
) -> Element<'a, Message> {
	let time_format = state.config.appearance.time_format;
	let options = model::extensions(block, following);
	let mut choices = row![].spacing(4);
	for option in &options {
		let label = if option.until_next {
			format!("Until {}", time_format::clock(option.end, time_format))
		} else {
			format!("+{}", model::minutes(option.minutes as u64))
		};
		choices = choices.push(
			button(text(label).size(12).wrapping(text::Wrapping::None))
				.padding([3, 8])
				.on_press_maybe(
					(option.fits && !block.details.sending)
						.then(|| msg(crate::focus::Action::Extend(option.minutes))),
				)
				.style(small_corners(crate::ui::controls::secondary)),
		);
	}
	let note = match following.first() {
		Some(next) if !model::can_extend(block, following) => format!(
			"{} starts at {}, so there is no room to extend.",
			next.title,
			time_format::clock(next.start, time_format)
		),
		Some(next) => format!(
			"Next: {} at {}",
			next.title,
			time_format::clock(next.start, time_format)
		),
		None => "Nothing comes after it.".to_owned(),
	};
	popover(
		column![
			text(format!(
				"Block ends at {}",
				time_format::clock(block.end, time_format)
			))
			.size(13)
			.font(SEMIBOLD),
			text("Extend by").size(11).style(text::secondary),
			choices.wrap().vertical_spacing(4),
			text(note).size(11.5).style(text::secondary),
		]
		.spacing(6),
	)
}

/// What the distraction was, when there are habits to choose from.
fn distraction_causes<'a>(habits: Vec<&'a crate::habits::Habit>) -> Element<'a, Message> {
	let choice = |label: &'a str, cause| {
		button(text(label).size(13).width(Fill))
			.width(Fill)
			.on_press(msg(crate::focus::Action::ChooseDistraction(cause)))
	};
	let mut choices = column![].spacing(4);
	for habit in habits {
		choices = choices.push(
			choice(&habit.name, DistractionCause::Habit(habit.id.clone()))
				.style(crate::ui::controls::secondary),
		);
	}
	choices = choices
		.push(choice("Something else", DistractionCause::Other).style(crate::ui::controls::ghost));
	crate::ui::controls::scrollable(choices).into()
}

/// How long the distraction lasted. One press records it and closes.
fn distraction_lengths<'a>() -> Element<'a, Message> {
	let mut choices = row![].spacing(6);
	for minutes in task_work::DISTRACTION_MINUTES {
		choices = choices.push(
			button(text(format!("+{minutes}m")).size(13))
				.on_press(msg(crate::focus::Action::AddDistraction(minutes)))
				.style(crate::ui::controls::primary),
		);
	}
	choices.wrap().vertical_spacing(6).into()
}

/// Ask what a distraction was, if any distraction habits are set up, and then
/// how long it lasted.
pub fn distraction_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let library = &state.habits.library;
	let cause = state.work_tracking.distraction_cause.as_ref();
	let habits = library.distraction_habits();
	let choosing = cause.is_none() && !habits.is_empty();
	let chosen = match cause {
		Some(DistractionCause::Habit(id)) => library.habit(id),
		_ => None,
	};
	let mut body = column![
		row![
			text(if choosing {
				"What distracted you?"
			} else {
				"How long were you distracted?"
			})
			.size(crate::ui::controls::popup_title_size(metrics))
			.width(Fill),
			button(text("Cancel").size(13))
				.on_press(msg(crate::focus::Action::CloseDistraction))
				.style(crate::ui::controls::ghost),
		]
		.spacing(8)
		.align_y(iced::Center),
	]
	.spacing(10);
	if let Some(habit) = chosen {
		body = body.push(text(&habit.name).size(13).style(text::secondary));
	}
	let card = container(body.push(if choosing {
		distraction_causes(habits)
	} else {
		distraction_lengths()
	}))
	.padding(16)
	.width(Fill)
	.max_width(420)
	.max_height((metrics.size.height - 32.0).max(80.0))
	.style(crate::ui::controls::surface);
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(msg(crate::focus::Action::CloseDistraction))
		.on_scroll(|_| Message::Ignored);
	let foreground = container(
		mouse_area(card)
			.on_press(Message::Ignored)
			.on_scroll(|_| Message::Ignored),
	)
	.padding(16)
	.center_x(Fill)
	.center_y(Fill);
	stack![backdrop, foreground].into()
}

/// Edit the exact start and end of a work session. A blank end keeps the
/// session running, which is what the red "now" line shows.
pub fn session_editor<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(index) = state.work_tracking.session_edit else {
		return Space::new().width(0.0).height(0.0).into();
	};
	let Some(session) = state.config.task_work.sessions.get(index) else {
		return Space::new().width(0.0).height(0.0).into();
	};
	let clock = |end: &str, value: &str, change: fn(String) -> crate::focus::Action| {
		let key = format!("work-session:{index}:{end}");
		let open = super::controls::clock_state(state, &key);
		super::controls::clock(
			state.config.appearance.time_format,
			value,
			key,
			open,
			true,
			metrics.label(),
			move |value| msg(change(value)),
		)
	};
	let width = metrics.size.width * 0.9;
	let date = state
		.work_tracking
		.session_date
		.map(|date| date.format("%A, %B %-d, %Y").to_string())
		.unwrap_or_default();
	let mut body = column![
		row![
			text("WORK SESSION")
				.size(11)
				.style(text::secondary)
				.width(Fill),
			button("Close")
				.on_press(msg(crate::focus::Action::CloseSession))
				.style(crate::ui::controls::ghost),
		],
		text(session.task_title.clone()).size(crate::ui::controls::popup_title_size(metrics)),
		text(date).size(13).style(text::secondary),
		row![
			column![
				text("Start").size(12).style(text::secondary),
				clock(
					"start",
					&state.work_tracking.session_start,
					crate::focus::Action::SessionStart,
				),
			]
			.spacing(3)
			.width(Fill),
			column![
				text("End").size(12).style(text::secondary),
				clock(
					"end",
					&state.work_tracking.session_end,
					crate::focus::Action::SessionEnd,
				),
			]
			.spacing(3)
			.width(Fill),
		]
		.spacing(8),
		button(text("Still working — clear end time").size(11))
			.style(crate::ui::controls::ghost)
			.on_press(msg(crate::focus::Action::SessionEnd(String::new()))),
	]
	.spacing(10);
	if let Some(error) = &state.work_tracking.session_error {
		body = body.push(text(error).size(12).style(text::danger));
	}
	body = body.push(
		row![
			button("Save")
				.on_press(msg(crate::focus::Action::SaveSession))
				.style(crate::ui::controls::primary)
				.width(Fill),
			button("Delete")
				.on_press(msg(crate::focus::Action::DeleteSession))
				.style(crate::ui::controls::danger)
				.width(Fill),
		]
		.spacing(8),
	);

	let card = container(body)
		.padding(if width < 320.0 { 12 } else { 20 })
		.width(Length::Fixed(width))
		.style(|theme: &Theme| {
			let palette = theme.extended_palette();
			container::Style {
				background: Some(palette.background.weakest.color.into()),
				text_color: Some(palette.background.base.text),
				border: iced::Border {
					radius: crate::ui::controls::RADIUS_CARD.into(),
					color: palette.background.strong.color,
					width: 1.0,
				},
				shadow: iced::Shadow {
					color: Color::BLACK.scale_alpha(0.4),
					offset: iced::Vector::new(0.0, 10.0),
					blur_radius: 30.0,
				},
				..Default::default()
			}
		});
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(msg(crate::focus::Action::CloseSession));
	let foreground = container(mouse_area(card).on_press(Message::Ignored))
		.center_x(Fill)
		.center_y(Fill);
	stack![backdrop, foreground].into()
}

/// The distraction button's icon: a target with an arrow in it, drawn so it
/// does not depend on the installed fonts.
struct Target;

impl canvas::Program<Message> for Target {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		// Drawn on a 24-unit square.
		let unit = bounds.width.min(bounds.height) / 24.0;
		let at = |x: f32, y: f32| Point::new(x * unit, y * unit);
		let ink = palette.background.base.text;
		let stroke = Stroke {
			style: canvas::Style::Solid(ink),
			width: (1.7 * unit).max(1.0),
			line_cap: canvas::LineCap::Round,
			line_join: canvas::LineJoin::Round,
			..Stroke::default()
		};
		let center = at(11.0, 13.0);
		frame.stroke(&Path::circle(center, 8.5 * unit), stroke);
		frame.stroke(&Path::circle(center, 4.8 * unit), stroke);
		frame.fill(&Path::circle(center, 2.0 * unit), palette.danger.base.color);
		let arrow = Path::new(|path| {
			path.move_to(center);
			path.line_to(at(20.0, 4.0));
			// The fletching, two feathers swept back from the shaft.
			path.move_to(at(17.5, 3.0));
			path.line_to(at(17.5, 6.5));
			path.line_to(at(21.0, 6.5));
			path.move_to(at(19.8, 0.8));
			path.line_to(at(19.8, 4.2));
			path.line_to(at(23.2, 4.2));
		});
		frame.stroke(&arrow, stroke);
		vec![frame.into_geometry()]
	}
}

/// Everything under the plan and the lane: time already spent, the lines and
/// their times, the lane's ground, the time the plan leaves free, and the
/// block's end with the time past it hatched.
struct Backdrop {
	geo: Geometry2,
	now: DateTime<Utc>,
	time_format: TimeFormat,
	unplanned: Option<(DateTime<Local>, DateTime<Local>)>,
}

impl canvas::Program<Message> for Backdrop {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		let geo = Geometry2 {
			width: bounds.width,
			height: bounds.height,
			..self.geo
		};
		let ink = palette.background.base.text;
		let hairline = palette.background.neutral.color;
		let width = (geo.width - LINE_LEFT).max(0.0);
		let line = |frame: &mut Frame, y: f32, color: Color, thickness: f32| {
			frame.stroke(
				&Path::line(Point::new(LINE_LEFT, y), Point::new(geo.width, y)),
				Stroke {
					style: canvas::Style::Solid(color),
					width: thickness,
					..Stroke::default()
				},
			);
		};

		// Time already gone.
		let started = self.now >= geo.span.start.with_timezone(&Utc);
		let now_y = geo.y_utc(self.now).clamp(TOP, geo.height - BOTTOM);
		if started {
			frame.fill_rectangle(
				Point::new(LINE_LEFT, 0.0),
				Size::new(width, now_y),
				ink.scale_alpha(0.035),
			);
		}

		// Past the block's end, hatched, so it reads as outside the block.
		let end_y = geo.y(geo.span.end);
		let past = Rectangle {
			x: LINE_LEFT,
			y: end_y,
			width,
			height: (geo.height - end_y).max(0.0),
		};
		if past.height > 0.0 && past.width > 0.0 {
			frame.fill_rectangle(past.position(), past.size(), ink.scale_alpha(0.03));
			frame.with_clip(past, |frame| {
				let hatch = Stroke {
					style: canvas::Style::Solid(ink.scale_alpha(0.08)),
					width: 1.0,
					..Stroke::default()
				};
				let mut x = -past.height;
				while x < past.width {
					frame.stroke(
						&Path::line(Point::new(x, past.height), Point::new(x + past.height, 0.0)),
						hatch,
					);
					x += 8.0;
				}
			});
		}

		// The Actual lane's ground.
		frame.fill_rectangle(
			Point::new(geo.lane_left(), 0.0),
			Size::new(geo.lane, geo.height),
			palette.background.weaker.color.scale_alpha(0.7),
		);
		frame.stroke(
			&Path::line(
				Point::new(geo.lane_left(), 0.0),
				Point::new(geo.lane_left(), geo.height),
			),
			Stroke {
				style: canvas::Style::Solid(hairline),
				width: 1.0,
				..Stroke::default()
			},
		);

		// The lines, with the major ones named. The end's time and now's
		// are named first, so the others make way for them.
		let label = |frame: &mut Frame, y: f32, content: String, color: Color, font| {
			frame.fill_text(Text {
				content,
				position: Point::new(LABEL_WIDTH, y),
				color,
				size: iced::Pixels(10.5),
				font,
				align_x: iced::alignment::Horizontal::Right.into(),
				align_y: iced::alignment::Vertical::Center,
				..Text::default()
			});
		};
		let mut named = vec![end_y];
		if started {
			named.push(now_y);
		}
		label(
			&mut frame,
			end_y,
			time_format::clock(geo.span.end, self.time_format),
			ink,
			SEMIBOLD,
		);
		for mark in geo.span.marks() {
			let y = geo.y(mark.at);
			if (y - end_y).abs() < 0.5 {
				continue;
			}
			line(
				&mut frame,
				y,
				if mark.major {
					hairline
				} else {
					hairline.scale_alpha(0.45)
				},
				1.0,
			);
			if mark.major && named.iter().all(|named| (y - named).abs() >= LABEL_SPACING) {
				named.push(y);
				label(
					&mut frame,
					y,
					time_format::clock(mark.at, self.time_format),
					palette.secondary.base.color,
					iced::Font::DEFAULT,
				);
			}
		}

		// Time the plan leaves free.
		if let Some((from, to)) = self.unplanned {
			let top = geo.y(from);
			let height = geo.y(to) - top - 3.0;
			if height >= 4.0 {
				frame.stroke(
					&Path::rounded_rectangle(
						Point::new(CARD_LEFT + 0.5, top + 0.5),
						Size::new(geo.plan_right() - CARD_LEFT - 1.0, height - 1.0),
						BAR_RADIUS.into(),
					),
					Stroke {
						style: canvas::Style::Solid(palette.background.strong.color),
						width: 1.0,
						line_dash: canvas::LineDash {
							segments: &[4.0, 3.0],
							offset: 0,
						},
						..Stroke::default()
					},
				);
			}
		}

		// The end of the block, across the plan and the lane.
		line(&mut frame, end_y, ink, 2.0);
		vec![frame.into_geometry()]
	}
}

/// The Pomodoro's next stretch of work and its break, in the Actual lane.
struct Forecasts {
	geo: Geometry2,
	forecast: Option<Forecast>,
	time_format: TimeFormat,
}

impl canvas::Program<Message> for Forecasts {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let Some(forecast) = self.forecast else {
			return vec![frame.into_geometry()];
		};
		let palette = theme.extended_palette();
		let geo = Geometry2 {
			width: bounds.width,
			height: bounds.height,
			..self.geo
		};
		let x = geo.lane_left() + 4.0;
		let width = (geo.lane - 8.0).max(1.0);
		let range = |(from, to): (DateTime<Utc>, DateTime<Utc>)| {
			let top = geo.y_utc(from).clamp(0.0, geo.height);
			let bottom = geo.y_utc(to).clamp(0.0, geo.height);
			(top, bottom - top)
		};
		let caption = |frame: &mut Frame, content: String, y: f32| {
			frame.fill_text(Text {
				content,
				position: Point::new(x + width / 2.0, y),
				color: palette.primary.strong.color,
				size: iced::Pixels(10.0),
				align_x: iced::alignment::Horizontal::Center.into(),
				align_y: iced::alignment::Vertical::Center,
				..Text::default()
			});
		};
		if let Some(work) = forecast.work {
			let (top, height) = range(work);
			if height >= 2.0 {
				frame.stroke(
					&Path::rounded_rectangle(
						Point::new(x + 0.5, top + 0.5),
						Size::new(width - 1.0, height - 1.0),
						3.0.into(),
					),
					Stroke {
						style: canvas::Style::Solid(palette.primary.base.color),
						width: 1.0,
						line_dash: canvas::LineDash {
							segments: &[4.0, 3.0],
							offset: 0,
						},
						..Stroke::default()
					},
				);
				if geo.wide() && height >= 16.0 {
					let at = time_format::clock(work.1.with_timezone(&Local), self.time_format);
					caption(&mut frame, format!("Break at {at}"), top + height - 7.0);
				}
			}
		}
		let (top, height) = range(forecast.rest);
		if height >= 1.0 {
			frame.fill(
				&Path::rounded_rectangle(Point::new(x, top), Size::new(width, height), 3.0.into()),
				palette.primary.weak.color,
			);
			if geo.wide() && height >= 13.0 {
				caption(&mut frame, "Break".to_owned(), top + height / 2.0);
			}
		}
		vec![frame.into_geometry()]
	}
}

/// The red line at the current time, over everything else.
struct NowLine {
	geo: Geometry2,
	now: DateTime<Utc>,
	time_format: TimeFormat,
}

impl canvas::Program<Message> for NowLine {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		_theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let geo = Geometry2 {
			width: bounds.width,
			height: bounds.height,
			..self.geo
		};
		if self.now < geo.span.start.with_timezone(&Utc) {
			return vec![frame.into_geometry()];
		}
		let y = geo.y_utc(self.now).clamp(TOP, geo.height - BOTTOM);
		frame.stroke(
			&Path::line(Point::new(LINE_LEFT, y), Point::new(geo.width, y)),
			Stroke {
				style: canvas::Style::Solid(NOW_RED),
				width: 1.5,
				..Stroke::default()
			},
		);
		frame.fill(&Path::circle(Point::new(LINE_LEFT + 0.5, y), 3.5), NOW_RED);
		frame.fill_text(Text {
			content: time_format::clock(self.now.with_timezone(&Local), self.time_format),
			position: Point::new(LABEL_WIDTH - 2.0, y),
			color: NOW_RED,
			size: iced::Pixels(10.5),
			font: SEMIBOLD,
			align_x: iced::alignment::Horizontal::Right.into(),
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		});
		vec![frame.into_geometry()]
	}
}

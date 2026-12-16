//! The time-block planning rail, in the native desktop pane.
use super::{layout::Metrics, task_drag};
use crate::{
	app::{Message, State, TaskMessage},
	calendar::Event,
	timeblocking::{
		self as tb,
		clock_rail::{Action, ResizeGrip},
	},
};
use iced::widget::{Row, Space, button, canvas, column, container, row, scrollable, stack, text};
use iced::{Alignment, Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use zenosyne_core::timeblocking::planner as plan;

/// The time column's width: long enough for the widest label in the format,
/// so labels sit close to the lines without wrapping.
fn gutter(format: crate::calendar::time_format::TimeFormat) -> f32 {
	match format {
		crate::calendar::time_format::TimeFormat::TwelveHour => 54.0,
		_ => 44.0,
	}
}
/// The space between the time labels' right edge and the lines they mark.
const LABEL_GAP: f32 = 5.0;
const MIN_LANE: f32 = 81.0;
const INSET: f32 = 8.0;
const PANEL_PADDING: f32 = 7.0;
const MENU_WIDTH: f32 = 220.0;

fn msg(action: Action) -> Message {
	Message::TimeBlocking(tb::Action::ClockRail(action))
}

pub fn view<'a>(
	state: &'a State,
	block: &'a Event,
	picker: impl FnOnce(&Metrics) -> Element<'a, Message>,
	mut footer: Row<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let tasks = tb::assigned_all(state, block);
	let lanes = plan::lanes(block, &tasks);
	let duration = (block.end - block.start).num_minutes().max(1);
	let now = (crate::clock::now() - block.start).num_minutes();
	let rail = plan::Rail::new(duration, &lanes, now);
	let workspace = &state.timeblocking.planner;
	let gutter = gutter(state.config.appearance.time_format);
	let available = (metrics.size.width - 32.0 - super::controls::SCROLLBAR_GUTTER).max(1.0);
	let board_width = available.max(gutter + MIN_LANE * lanes.len() as f32);
	let editor_metrics = Metrics::of(Size::new(
		(available - PANEL_PADDING * 2.0).max(1.0),
		metrics.size.height,
	));
	let editing = workspace.draft.as_ref().and_then(|draft| {
		lanes.iter().find_map(|lane| {
			lane.items
				.iter()
				.position(|item| item.task.id == draft.id)
				.map(|index| (lane, index, draft))
		})
	});
	let lane_width = (board_width - gutter) / lanes.len() as f32;
	let heading = row([Space::new().width(gutter).into()]
		.into_iter()
		.chain(lanes.iter().map(|lane| {
			let open = workspace.menu == Some(lane.id);
			let anchor = super::controls::quiet_button("⋯").on_press(msg(Action::Menu(lane.id)));
			let mut actions = column![].spacing(8);
			if lanes.len() < plan::MAX_STREAMS as usize {
				actions = actions.push(
					super::controls::quiet_button("Add work stream")
						.on_press(msg(Action::Apply(plan::Edit::AddStream))),
				);
			}
			if lanes.len() > 1 {
				actions = actions.push(
					super::controls::quiet_button("Remove this stream")
						.style(super::controls::danger)
						.on_press(msg(Action::Apply(plan::Edit::RemoveStream(lane.id)))),
				);
			}
			let actions = container(actions)
				.padding(12)
				.width(Fill)
				.style(super::controls::surface);
			let title: Element<'a, Message> = if workspace.renaming == Some(lane.id) {
				column![
					super::controls::text_input("Work stream name", &workspace.name)
						.id(iced::widget::Id::from(format!("stream-name-{}", lane.id)))
						.on_input(|name| msg(Action::Name(name)))
						.on_submit(msg(Action::Apply(plan::Edit::NameStream(
							lane.id,
							workspace.name.clone(),
						))))
						.size(metrics.label() + 2.0)
						.width(Fill),
				]
				.spacing(4)
				.width(Fill)
				.into()
			} else {
				button(text(lane.name.clone()).size(metrics.label() + 2.0))
					.padding(0)
					.width(Fill)
					.style(super::controls::ghost)
					.on_press(msg(Action::Rename(lane.id)))
					.into()
			};
			container(
				row![
					title,
					super::anchored_menu::anchored_dropdown(
						anchor,
						actions,
						open,
						msg(Action::Menu(lane.id)),
						MENU_WIDTH,
					),
				]
				.spacing(3)
				.align_y(Alignment::Center),
			)
			.padding([0, 4])
			.width(lane_width)
			.into()
		})));
	let board = column![
		heading,
		track(
			state, block, &lanes, &rail, duration, now, lane_width, metrics
		),
	]
	.width(board_width);
	let board: Element<'a, Message> = if board_width > available {
		scrollable(board)
			.direction(scrollable::Direction::Horizontal(
				super::controls::scrollbar(),
			))
			.style(super::controls::scrollable_style)
			.width(Fill)
			.into()
	} else {
		board.into()
	};
	let inline = if let Some((lane, index, draft)) = editing {
		let can_save = state.task_operations.busy.is_empty()
			&& !workspace.saving
			&& !lane.items[index].task.details.sending
			&& draft.end > draft.start;
		footer = footer.push(
			super::controls::action_button(text("Save").size(metrics.label()).center().width(Fill))
				.width(Fill)
				.on_press_maybe(can_save.then(|| msg(Action::SaveTime))),
		);
		Some(item_editor(
			state,
			block,
			lane,
			index,
			draft,
			&editor_metrics,
		))
	} else if workspace.gap.is_some() {
		Some(picker(&editor_metrics))
	} else {
		None
	};
	let mut body = column![board].spacing(10).width(Fill);
	if let Some(inline) = inline {
		body = body.push(
			container(inline)
				.padding(PANEL_PADDING)
				.width(Fill)
				.style(super::controls::surface),
		);
	}
	if let Some(error) = &workspace.error {
		body = body.push(
			text(error.clone())
				.size(metrics.label())
				.style(text::danger),
		);
	}
	body.push(footer).into()
}

fn item_editor<'a>(
	state: &'a State,
	block: &'a Event,
	lane: &plan::Lane<'a>,
	index: usize,
	draft: &'a crate::calendar::EditDraft,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let workspace = &state.timeblocking.planner;
	let task = lane.items[index].task;
	let enabled = !workspace.saving && !task.details.sending;
	let format = state.config.appearance.time_format;
	let size = metrics.label();
	let endpoint = |is_end| {
		let (name, date, value, date_field, time_field): (
			_,
			_,
			_,
			fn(String) -> plan::Field,
			fn(String) -> plan::Field,
		) = if is_end {
			(
				"End",
				&draft.end_date_text,
				&draft.end_text,
				plan::Field::EndDate,
				plan::Field::EndTime,
			)
		} else {
			(
				"Start",
				&draft.date_text,
				&draft.start_text,
				plan::Field::StartDate,
				plan::Field::StartTime,
			)
		};
		let key = format!("clock-rail:{}:{name}", draft.id);
		let open = super::controls::clock_state(state, &key);
		super::time_span::Endpoint {
			label: name,
			date: Some(
				super::controls::date_chip(date, false, enabled, size, move |value| {
					msg(Action::Field(date_field(value)))
				})
				.into(),
			),
			time: Some(super::controls::clock(
				format,
				value,
				key,
				open,
				enabled,
				size,
				move |value| msg(Action::Field(time_field(value))),
			)),
		}
	};
	let times = super::time_span::view(
		endpoint(false),
		Some(super::time_span::length(
			(draft.end - draft.start).num_minutes(),
			None,
			enabled,
			size,
			|minutes| msg(Action::Field(plan::Field::Length(minutes))),
		)),
		Some(endpoint(true)),
		None,
		metrics,
	);
	let arrows = row([true, false].into_iter().map(|earlier| {
		let label = if earlier {
			"↑ Move earlier"
		} else {
			"↓ Move later"
		};
		button(text(label).size(size - 1.0))
			.style(super::controls::secondary)
			.on_press_maybe((enabled && plan::can_step(lane, index, earlier)).then(|| {
				msg(Action::Apply(plan::Edit::Step {
					id: task.id.clone(),
					earlier,
				}))
			}))
			.into()
	}))
	.spacing(5)
	.wrap();
	let footer_button = |label, action| {
		super::controls::quiet_button(text(label).size(size).width(Fill).center())
			.width(size * 5.5)
			.height(metrics.button)
			.padding([0, 5])
			.on_press_maybe(action)
	};
	let controls = row![
		footer_button("Cancel", Some(msg(Action::CloseInline))),
		footer_button(
			"Remove",
			enabled.then(|| Message::TimeBlocking(tb::Action::Unassign(task.id.clone()))),
		),
	]
	.spacing(5)
	.wrap();
	let mut editor = column![
		text(task.title.clone()).size(size + 2.0),
		times,
		arrows,
		controls,
	]
	.spacing(6);
	if tb::is_follower(task) {
		editor = editor.push(super::timeblocking::repeating_note(state, task, metrics));
	} else if tb::can_repeat_with(task, block, tb::day_start_hour(state)) {
		editor = editor.push(super::timeblocking::one_off_note(
			state, task, block, metrics,
		));
	}
	editor.into()
}

#[allow(clippy::too_many_arguments)]
fn track<'a>(
	state: &'a State,
	block: &'a Event,
	lanes: &[plan::Lane<'a>],
	rail: &plan::Rail,
	duration: i64,
	now: i64,
	lane_width: f32,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let height = rail.y(rail.extent) + INSET * 2.0;
	let gutter = gutter(state.config.appearance.time_format);
	let workspace = &state.timeblocking.planner;
	let dragging = state.timeblocking.dragging.as_deref();
	let enabled = !workspace.saving && state.task_operations.busy.is_empty();
	let ruler = canvas(RailCanvas {
		rail: rail.clone(),
		duration,
		stream_ids: lanes.iter().map(|lane| lane.id).collect(),
		gutter,
		lane_width,
		start: block.start,
		format: state.config.appearance.time_format,
		dragging: dragging.is_some(),
		grip: workspace.resizing,
		enabled,
		resize: lanes.iter().enumerate().find_map(|(column, lane)| {
			lane.items
				.iter()
				.find(|entry| workspace.item.as_deref() == Some(&entry.task.id))
				.map(|entry| (column, entry.task.id.clone(), entry.start, entry.end))
		}),
		now,
	})
	.width(Fill)
	.height(height);
	let mut layers: Vec<Element<'a, Message>> =
		vec![Space::new().width(Fill).height(height).into()];
	for (column, lane) in lanes.iter().enumerate() {
		let x = gutter + lane_width * column as f32;
		let position = |start, end| {
			let from = rail.y(start);
			let height = rail.y(end) - from - 2.0;
			(height > 0.0).then_some((from + INSET, height))
		};
		for (start, end) in plan::insertion_slots(lane, duration, now) {
			if let Some((offset, h)) = position(start, end) {
				let gap = if start >= duration {
					"+ Add after block".to_owned()
				} else {
					format!("+ {} free", crate::calendar::span::label(end - start))
				};
				let card = button(text(gap).size(metrics.label() - 1.0).style(text::secondary))
					.padding([2, 5])
					.height(h)
					.width(lane_width - 6.0)
					.style(super::controls::ghost)
					.on_press_maybe(enabled.then(|| msg(Action::Gap(lane.id, start, end))));
				layers.push(
					column![
						Space::new().height(offset),
						row![Space::new().width(x + 3.0), card]
					]
					.into(),
				);
			}
		}
		for entry in &lane.items {
			let Some((offset, h)) = position(entry.start, entry.end) else {
				continue;
			};
			let task = entry.task;
			let title = button(text(task.title.clone()).size(metrics.label()).width(Fill))
				.style(super::controls::ghost)
				.padding([1, 4])
				.width(Fill)
				.on_press_maybe(enabled.then(|| msg(Action::Item(task.id.clone()))));
			let check = button(text(if task.completed { "●" } else { "○" }).size(metrics.label()))
				.style(super::controls::ghost)
				.padding(2)
				.on_press_maybe(
					enabled.then(|| Message::Task(TaskMessage::TaskToggled(task.id.clone()))),
				);
			let card = container(row![check, title].align_y(Alignment::Center))
				.padding([1, 3])
				.width(lane_width - 7.0)
				.height(h)
				.style(move |theme: &Theme| {
					let accent =
						task.display_color(&state.config.calendar, &state.calendar.calendars);
					container::Style {
						background: Some(
							accent
								.scale_alpha(if theme.extended_palette().is_dark {
									0.23
								} else {
									0.16
								})
								.into(),
						),
						border: iced::Border {
							color: accent,
							width: 1.0,
							radius: 5.0.into(),
						},
						..Default::default()
					}
				});
			let card = super::controls::locked(
				task_drag::task_drag(card, &task.id, dragging),
				task.details.sending,
			);
			layers.push(
				column![
					Space::new().height(offset),
					row![Space::new().width(x + 3.0), card]
				]
				.into(),
			);
		}
	}
	layers.push(ruler.into());
	stack(layers)
		.width(Fill)
		.height(Length::Fixed(height))
		.into()
}

struct RailCanvas {
	rail: plan::Rail,
	duration: i64,
	stream_ids: Vec<u8>,
	gutter: f32,
	lane_width: f32,
	start: chrono::DateTime<chrono::Local>,
	format: crate::calendar::time_format::TimeFormat,
	dragging: bool,
	grip: Option<ResizeGrip>,
	enabled: bool,
	resize: Option<(usize, String, i64, i64)>,
	now: i64,
}

impl canvas::Program<Message> for RailCanvas {
	type State = ();

	fn update(
		&self,
		_: &mut (),
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		use iced::Event::Mouse;
		let p = cursor.position_in(bounds)?;
		if p.x < self.gutter {
			return None;
		}
		let column = ((p.x - self.gutter) / self.lane_width).floor() as usize;
		let stream = *self.stream_ids.get(column)?;
		let y = p.y - INSET;
		match event {
			Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if self.dragging => {
				let message = if let Some(grip) = self.grip {
					if cursor.position()?.distance(grip.point) < 4.0 {
						Message::TimeBlocking(tb::Action::CancelDrag)
					} else {
						msg(Action::Drop(stream, self.rail.minute_at(y - grip.offset)))
					}
				} else {
					msg(Action::Drop(stream, self.rail.minute_at(y)))
				};
				Some(canvas::Action::publish(message).and_capture())
			}
			Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
				if self.enabled && !self.dragging =>
			{
				let (lane, id, start, end) = self.resize.as_ref()?;
				if *lane != column
					|| ((p.x - self.gutter) % self.lane_width - self.lane_width / 2.0).abs() > 15.0
				{
					return None;
				}
				let top = (y - self.rail.y(*start) - 4.0).abs() <= 5.0;
				let bottom = (y - self.rail.y(*end) + 6.0).abs() <= 5.0;
				(top || bottom).then(|| {
					canvas::Action::publish(msg(Action::StartResize(
						id.clone(),
						ResizeGrip {
							start: top,
							point: cursor.position().unwrap(),
							offset: y - self.rail.y(if top { *start } else { *end }),
						},
					)))
					.and_capture()
				})
			}
			_ => None,
		}
	}

	fn draw(
		&self,
		_: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		use canvas::{Path, Stroke};
		let mut frame = canvas::Frame::new(renderer, bounds.size());
		let colors = theme.extended_palette();
		let y_at = |minute| self.rail.y(minute) + INSET;
		let stroke = |color| Stroke::default().with_color(color).with_width(1.0);
		for stream in 0..self.stream_ids.len() {
			let x = self.gutter + self.lane_width * stream as f32;
			frame.stroke(
				&Path::line(Point::new(x, 0.0), Point::new(x, bounds.height)),
				stroke(colors.background.strong.color.scale_alpha(0.55)),
			);
		}
		for tick in self.rail.ticks(self.duration) {
			let y = y_at(tick);
			if y < 5.0 || y > bounds.height - 2.0 {
				continue;
			}
			let label = crate::calendar::time_format::clock(
				(self.start + chrono::Duration::minutes(tick)).time(),
				self.format,
			);
			// Right-aligned like the time grid's, so the periods line up.
			frame.fill_text(canvas::Text {
				content: label,
				position: Point::new(self.gutter - LABEL_GAP, y),
				color: colors.background.base.text,
				size: iced::Pixels(super::calendar::hour_label_size(false)),
				align_x: iced::alignment::Horizontal::Right.into(),
				align_y: iced::alignment::Vertical::Center,
				..Default::default()
			});
			frame.stroke(
				&Path::line(Point::new(self.gutter, y), Point::new(bounds.width, y)),
				stroke(if tick == self.duration {
					colors.background.base.text.scale_alpha(0.5)
				} else {
					colors.background.strong.color.scale_alpha(0.37)
				}),
			);
		}
		let now = y_at(self.now);
		if (0..self.duration).contains(&self.now) && (0.0..bounds.height).contains(&now) {
			let color = iced::Color::from_rgb8(173, 23, 49);
			frame.fill(
				&Path::circle(Point::new(self.gutter - 2.0, now), 3.0),
				color,
			);
			frame.stroke(
				&Path::line(
					Point::new(self.gutter - 2.0, now),
					Point::new(bounds.width, now),
				),
				stroke(color),
			);
		}
		if let Some((lane, _, start, end)) = self.resize {
			let center = self.gutter + (lane as f32 + 0.5) * self.lane_width;
			for y in [y_at(start) + 4.0, y_at(end) - 6.0] {
				if (0.0..bounds.height).contains(&y) {
					frame.stroke(
						&Path::line(Point::new(center - 10.0, y), Point::new(center + 10.0, y)),
						stroke(colors.primary.base.color).with_width(2.0),
					);
				}
			}
		}
		if self.dragging
			&& let Some(point) = cursor.position_in(bounds)
			&& point.x >= self.gutter
		{
			let lane = ((point.x - self.gutter) / self.lane_width).floor();
			let left = self.gutter + lane * self.lane_width;
			let y = y_at(self.rail.minute_at(point.y - INSET));
			frame.stroke(
				&Path::line(
					Point::new(left + 3.0, y),
					Point::new(left + self.lane_width - 3.0, y),
				),
				stroke(colors.primary.base.color).with_width(2.0),
			);
		}
		vec![frame.into_geometry()]
	}
}

//! The time-block planning rail, in the native desktop pane.
use super::{layout::Metrics, task_drag};
use crate::ui::button;
use crate::{
	app::{Message, State, TaskMessage},
	calendar::Event,
	timeblocking::{
		self as tb,
		clock_rail::{Action, Resize},
	},
};
use iced::widget::{Row, Space, canvas, column, container, row, scrollable, stack, text};
use iced::{Alignment, Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use zenosyne_core::timeblocking::planner as plan;

/// How far into an item its top and bottom edges can be taken hold of to
/// change its length, at most. Short items keep most of their middle.
const EDGE_GRAB: f32 = 6.0;
/// How far outside an item its edges can still be taken hold of.
const EDGE_SLACK: f32 = 3.0;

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
const MENU_WIDTH: f32 = 220.0;

fn msg(action: Action) -> Message {
	Message::TimeBlocking(tb::Action::ClockRail(action))
}

pub fn view<'a>(
	state: &'a State,
	block: &'a Event,
	picker: impl FnOnce(&Metrics) -> Element<'a, Message>,
	footer: Row<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let tasks = tb::assigned_all(state, block);
	let duration = (block.end - block.start).num_minutes().max(1);
	let now = (crate::clock::now() - block.start).num_minutes();
	let workspace = &state.timeblocking.planner;
	// The scale comes from the plan as saved, so it holds still under the
	// pointer while an edge is dragged and the items around it move.
	let rail = plan::Rail::new(duration, &plan::lanes(block, &tasks), now);
	let lanes = tb::clock_rail::previewed(block, &tasks, workspace.resize.as_ref());
	let gutter = gutter(state.config.appearance.time_format);
	let available = (metrics.size.width - 32.0 - super::controls::SCROLLBAR_GUTTER).max(1.0);
	let board_width = available.max(gutter + MIN_LANE * lanes.len() as f32);
	let editor_metrics = Metrics::of(Size::new(available, metrics.size.height));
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
	let mut body = column![board].spacing(10).width(Fill);
	if let Some(error) = &workspace.error {
		body = body.push(
			text(error.clone())
				.size(metrics.label())
				.style(text::danger),
		);
	}
	if let Some((lane, index, draft)) = editing {
		body = body
			.push(iced::widget::rule::horizontal(1).style(super::footer_divider))
			.push(item_editor(
				state,
				block,
				lane,
				index,
				draft,
				&editor_metrics,
			));
	}
	body.push(iced::widget::rule::horizontal(1).style(super::footer_divider))
		.push(picker(&editor_metrics))
		.push(footer)
		.into()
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
			now: (!is_end).then(|| {
				super::clock_dial::now_button(enabled, size, move |value| {
					msg(Action::Field(time_field(value)))
				})
			}),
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
		text(task.title.clone())
			.size(size + 2.0)
			.font(super::controls::pending_font(
				iced::Font::DEFAULT,
				task.details.unconfirmed(),
			)),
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
	editor
		.push(
			super::controls::action_button(text("Save").size(size).center().width(Fill))
				.width(Fill)
				.on_press_maybe(
					(enabled && state.task_operations.busy.is_empty() && draft.end > draft.start)
						.then(|| msg(Action::SaveTime)),
				),
		)
		.into()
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
	let workspace = &state.timeblocking.planner;
	let resize = workspace.resize.as_ref();
	// A stream pushed further than the rail had room for still shows in full.
	let last = lanes
		.iter()
		.flat_map(|lane| lane.items.iter().map(|entry| entry.end))
		.fold(rail.extent, i64::max);
	let height = rail.y(last) + INSET * 2.0;
	let gutter = gutter(state.config.appearance.time_format);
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
		enabled,
		spans: lanes
			.iter()
			.enumerate()
			.flat_map(|(column, lane)| {
				lane.items
					.iter()
					.filter(|entry| !entry.task.details.sending)
					.map(move |entry| Span {
						column,
						id: entry.task.id.clone(),
						start: entry.start,
						end: entry.end,
					})
			})
			.collect(),
		resize: resize.cloned(),
		now,
	})
	.width(Fill)
	.height(height);
	let mut cards: Vec<Element<'a, Message>> = vec![Space::new().width(Fill).height(height).into()];
	let mut gaps: Vec<Element<'a, Message>> = Vec::new();
	for (column, lane) in lanes.iter().enumerate() {
		let x = gutter + lane_width * column as f32;
		let position = |start, end| {
			let from = rail.y(start);
			let height = rail.y(end) - from - 2.0;
			(height > 0.0).then_some((from + INSET, height))
		};
		// Free time moves with the items while an edge is dragged, so it
		// comes back once the new length is let go.
		for (start, end) in plan::insertion_slots(lane, duration, now)
			.into_iter()
			.filter(|_| resize.is_none())
		{
			if let Some((offset, h)) = position(start, end) {
				let picked = workspace.gap == Some((lane.id, start, end));
				let gap = match (picked, start >= duration) {
					(false, true) => "+ Add after block".to_owned(),
					(false, false) => {
						format!("+ {} free", crate::calendar::span::label(end - start))
					}
					(true, true) => "Adding after block".to_owned(),
					(true, false) => {
						format!(
							"Adding here · {}",
							crate::calendar::span::label(end - start)
						)
					}
				};
				let card = button(text(gap).size(metrics.label() - 1.0).style(
					move |theme: &Theme| {
						if picked {
							text::Style {
								color: Some(theme.extended_palette().primary.base.color),
							}
						} else {
							text::secondary(theme)
						}
					},
				))
				.padding([2, 5])
				.height(h)
				.width(lane_width - 6.0)
				.style(if picked {
					picked_gap
				} else {
					super::controls::ghost
				})
				.on_press_maybe(enabled.then(|| msg(Action::Gap(lane.id, start, end))));
				gaps.push(
					column![
						Space::new().height(offset),
						row![Space::new().width(x + 3.0), card]
					]
					.into(),
				);
			}
		}
		let lane_end = lane.items.last().map_or(0, |entry| entry.end);
		for entry in &lane.items {
			let Some((offset, h)) = position(entry.start, entry.end) else {
				continue;
			};
			let task = entry.task;
			let resizing = resize.is_some_and(|resize| resize.id == task.id);
			let title = text(task.title.clone())
				.size(metrics.label())
				.font(super::controls::pending_font(
					iced::Font::DEFAULT,
					task.details.unconfirmed(),
				))
				.width(Fill);
			let title = button(title)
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
			let mut content = row![check, title].align_y(Alignment::Center);
			if resizing {
				content = content.push(length_label(
					entry.end - entry.start,
					lane_end - duration,
					metrics,
				));
			}
			let card = container(content)
				.id(iced::widget::Id::from(format!("planned-task:{}", task.id)))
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
							width: if resizing { 2.0 } else { 1.0 },
							radius: crate::ui::controls::RADIUS_SMALL.into(),
						},
						..Default::default()
					}
				});
			let card = super::controls::unconfirmed(
				task_drag::task_drag(card, &task.id, dragging),
				&task.details,
				false,
			);
			cards.push(
				column![
					Space::new().height(offset),
					row![Space::new().width(x + 3.0), card]
				]
				.into(),
			);
		}
	}
	cards.extend(gaps);
	// The canvas stays the second of two layers however many items the rail
	// holds, so an edge drag keeps its state while the items around it move.
	stack![
		stack(cards).width(Fill).height(Length::Fixed(height)),
		ruler
	]
	.width(Fill)
	.height(Length::Fixed(height))
	.into()
}

/// The new length of an item whose edge is being dragged, and how far its
/// stream now runs past the end of the block.
fn length_label<'a>(minutes: i64, over: i64, metrics: &Metrics) -> Element<'a, Message> {
	let length = zenosyne_core::alarms::compact(minutes.max(0) as u64);
	let label = if over > 0 {
		format!(
			"{length} · {} over",
			zenosyne_core::alarms::compact(over as u64)
		)
	} else {
		length
	};
	text(label)
		.size(metrics.label() - 1.0)
		.wrapping(text::Wrapping::None)
		.style(move |theme: &Theme| {
			let palette = theme.extended_palette();
			text::Style {
				color: Some(if over > 0 {
					palette.danger.base.color
				} else {
					palette.background.base.text.scale_alpha(0.7)
				}),
			}
		})
		.into()
}

/// Free time picked on the rail: what is added next goes here.
fn picked_gap(theme: &Theme, status: button::Status) -> button::Style {
	let palette = theme.extended_palette();
	let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
	button::Style {
		background: Some(
			palette
				.primary
				.weak
				.color
				.scale_alpha(if hovered { 0.5 } else { 0.35 })
				.into(),
		),
		text_color: palette.primary.base.color,
		border: iced::Border {
			color: palette.primary.base.color,
			width: 1.0,
			radius: crate::ui::controls::RADIUS_SMALL.into(),
		},
		..Default::default()
	}
}

/// An item's place on the rail, for taking hold of its edges.
#[derive(Clone, Debug)]
struct Span {
	column: usize,
	id: String,
	start: i64,
	end: i64,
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
	enabled: bool,
	/// The items whose edges can be dragged, where they are drawn.
	spans: Vec<Span>,
	resize: Option<Resize>,
	now: i64,
}

/// What the rail remembers between pointer events.
#[derive(Default)]
struct Pointer {
	/// The edge under the pointer, so its handle is drawn only while the
	/// pointer is on it.
	hover: Option<(String, bool)>,
	/// Where an edge was taken hold of, until the pointer has moved far
	/// enough to be a drag rather than a click.
	origin: Option<f32>,
	/// The minute last reported for the edge being dragged, so moves within
	/// the same minute stay quiet.
	reported: Option<i64>,
}

/// The pointer's position, even while it is outside the rail's scroll area.
fn pointer_position(cursor: mouse::Cursor) -> Option<Point> {
	match cursor {
		mouse::Cursor::Available(point) | mouse::Cursor::Levitating(point) => Some(point),
		mouse::Cursor::Unavailable => None,
	}
}

impl RailCanvas {
	fn y_at(&self, minute: i64) -> f32 {
		self.rail.y(minute) + INSET
	}

	/// Where an item's card is drawn.
	fn card(&self, span: &Span) -> Rectangle {
		let top = self.y_at(span.start);
		Rectangle {
			x: self.gutter + self.lane_width * span.column as f32 + 3.0,
			y: top,
			width: self.lane_width - 7.0,
			height: self.y_at(span.end) - top - 2.0,
		}
	}

	/// The item edge at `point`: the item, whether it is the top edge, and
	/// how far the pointer is from the edge's minute. Where one item ends
	/// as the next begins, the end is taken, as making the earlier item
	/// longer is what pushes the rest of the stream along.
	fn edge_at(&self, point: Point) -> Option<(&Span, bool, f32)> {
		let mut top = None;
		for span in &self.spans {
			let card = self.card(span);
			if card.height <= 0.0 || point.x < card.x || point.x > card.x + card.width {
				continue;
			}
			let grab = EDGE_GRAB.min(card.height / 4.0);
			let bottom = card.y + card.height;
			if (bottom - grab..=bottom + EDGE_SLACK).contains(&point.y) {
				return Some((span, false, point.y - self.y_at(span.end)));
			}
			if top.is_none() && (card.y - EDGE_SLACK..=card.y + grab).contains(&point.y) {
				top = Some((span, true, point.y - self.y_at(span.start)));
			}
		}
		top
	}

	fn hovered_edge(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<(&Span, bool)> {
		if !self.enabled || self.dragging || self.resize.is_some() {
			return None;
		}
		let (span, start_edge, _) = self.edge_at(cursor.position_in(bounds)?)?;
		Some((span, start_edge))
	}

	fn resizing(&self) -> Option<&Resize> {
		self.resize.as_ref().filter(|resize| !resize.released)
	}
}

impl canvas::Program<Message> for RailCanvas {
	type State = Pointer;

	fn update(
		&self,
		pointer: &mut Pointer,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		use iced::Event::{Keyboard, Mouse};
		if let Some(resize) = self.resizing() {
			return match event {
				Mouse(mouse::Event::CursorMoved { .. }) => {
					let y = pointer_position(cursor)?.y - bounds.y;
					if pointer
						.origin
						.is_some_and(|origin| (y - origin).abs() < 3.0)
					{
						return None;
					}
					pointer.origin = None;
					let minute = self.rail.minute_at(y - INSET - resize.grab);
					(pointer.reported != Some(minute)).then(|| {
						pointer.reported = Some(minute);
						canvas::Action::publish(msg(Action::ResizeTo(minute)))
					})
				}
				Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
					Some(canvas::Action::publish(msg(Action::EndResize)).and_capture())
				}
				Keyboard(iced::keyboard::Event::KeyPressed {
					key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
					..
				})
				| iced::Event::Window(iced::window::Event::Unfocused) => {
					Some(canvas::Action::publish(msg(Action::CancelResize)).and_capture())
				}
				_ => None,
			};
		}
		if let Mouse(mouse::Event::CursorMoved { .. }) = event {
			let hover = self
				.hovered_edge(bounds, cursor)
				.map(|(span, start_edge)| (span.id.clone(), start_edge));
			if hover == pointer.hover {
				return None;
			}
			pointer.hover = hover;
			return Some(canvas::Action::request_redraw());
		}
		let p = cursor.position_in(bounds)?;
		if p.x < self.gutter {
			return None;
		}
		let column = ((p.x - self.gutter) / self.lane_width).floor() as usize;
		let stream = *self.stream_ids.get(column)?;
		match event {
			Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if self.dragging => {
				let message = msg(Action::Drop(stream, self.rail.minute_at(p.y - INSET)));
				Some(canvas::Action::publish(message).and_capture())
			}
			Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
				if self.enabled && !self.dragging =>
			{
				let (span, start_edge, grab) = self.edge_at(p)?;
				pointer.origin = Some(p.y);
				pointer.reported = None;
				pointer.hover = None;
				Some(
					canvas::Action::publish(msg(Action::StartResize(
						span.id.clone(),
						start_edge,
						grab,
					)))
					.and_capture(),
				)
			}
			_ => None,
		}
	}

	fn mouse_interaction(
		&self,
		_: &Pointer,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if self.resizing().is_some() || self.hovered_edge(bounds, cursor).is_some() {
			mouse::Interaction::ResizingVertically
		} else {
			mouse::Interaction::None
		}
	}

	fn draw(
		&self,
		_: &Pointer,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		use canvas::{Path, Stroke};
		let mut frame = canvas::Frame::new(renderer, bounds.size());
		let colors = theme.extended_palette();
		let y_at = |minute| self.y_at(minute);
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
		// A short bar across the middle of an edge that can be dragged.
		let handle = |frame: &mut canvas::Frame, span: &Span, start_edge: bool| {
			let card = self.card(span);
			let y = if start_edge {
				card.y + 1.5
			} else {
				card.y + card.height - 1.5
			};
			let center = card.x + card.width / 2.0;
			frame.stroke(
				&Path::line(Point::new(center - 10.0, y), Point::new(center + 10.0, y)),
				Stroke {
					line_cap: canvas::LineCap::Round,
					..stroke(colors.primary.base.color).with_width(3.0)
				},
			);
		};
		if let Some(resize) = self.resizing()
			&& let Some(span) = self.spans.iter().find(|span| span.id == resize.id)
		{
			// The part of the stream that no longer fits in the block.
			let lane_end = self
				.spans
				.iter()
				.filter(|other| other.column == span.column)
				.map(|other| other.end)
				.fold(0, i64::max);
			if lane_end > self.duration {
				let left = self.gutter + self.lane_width * span.column as f32;
				let top = y_at(self.duration);
				frame.fill_rectangle(
					Point::new(left + 1.0, top),
					Size::new(self.lane_width - 2.0, y_at(lane_end) - top),
					colors.danger.base.color.scale_alpha(0.12),
				);
			}
			handle(&mut frame, span, resize.start_edge);
			// The edge's time, in the time column, where the pointer is.
			let edge = if resize.start_edge {
				span.start
			} else {
				span.end
			};
			let y = y_at(edge);
			let tag = Size::new(self.gutter - 2.0, 17.0);
			frame.fill(
				&Path::rounded_rectangle(Point::new(1.0, y - tag.height / 2.0), tag, 4.0.into()),
				colors.primary.base.color,
			);
			frame.fill_text(canvas::Text {
				content: crate::calendar::time_format::clock(
					(self.start + chrono::Duration::minutes(edge)).time(),
					self.format,
				),
				position: Point::new(self.gutter - LABEL_GAP, y),
				color: colors.primary.base.text,
				size: iced::Pixels(super::calendar::hour_label_size(false)),
				align_x: iced::alignment::Horizontal::Right.into(),
				align_y: iced::alignment::Vertical::Center,
				..Default::default()
			});
		} else if let Some((span, start_edge)) = self.hovered_edge(bounds, cursor) {
			handle(&mut frame, span, start_edge);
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

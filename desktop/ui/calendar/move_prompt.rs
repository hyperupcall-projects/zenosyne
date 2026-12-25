//! The questions asked after an event is dragged, pointing at the event.
//!
//! Everything but the event is dimmed, so it is plain that something has to be
//! answered and what it is about.

use super::*;
use iced::advanced::Renderer as _;
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::{Layout, Shell, layout::Limits, layout::Node, widget::Tree, widget::tree};
use iced::widget::column;
use zenosyne_core::theme as look;

/// How wide the card is, where there is room.
const CARD_WIDTH: f32 = 300.0;
/// The least room between the card and the edge of the window.
const MARGIN: f32 = 8.0;
/// How far the arrow reaches out of the card, and half its width there.
const ARROW: Size = Size::new(9.0, 8.0);
/// The ring around the event: a band of the card's color, then the accent.
const RING_BAND: f32 = 2.0;
/// Between the event and the card, which the ring and the arrow share.
const GAP: f32 = 2.0 * RING_BAND + ARROW.height + 1.0;

/// Selects recurrence scope, then asks whether to notify a meeting's guests.
/// Cancel, or a click outside the card, restores the previewed time.
pub(crate) fn move_confirmation<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let pending = state.calendar.pending_move.as_ref();
	let Some((pending, event)) =
		pending.and_then(|pending| Some((pending, state.calendar.event(&pending.id)?)))
	else {
		return Space::new().width(0.0).height(0.0).into();
	};
	let size = metrics.label();
	let choice = |label: &'static str, message: EventMessage| {
		button(text(label).size(size).center().width(Fill))
			.width(Fill)
			.on_press(Message::Event(message))
	};
	let cancel = || {
		choice("Cancel", EventMessage::EventMoveCancelled)
			.style(crate::ui::controls::ghost)
			.width(Fill)
	};
	let hint = |hint: &'static str| text(hint).size(size - 1.0).style(text::secondary);
	let titled = |title: &'static str| {
		column![
			text(title)
				.size(crate::ui::controls::popup_title_size(metrics))
				.font(Font {
					weight: Weight::Bold,
					..Font::DEFAULT
				})
		]
		.spacing(metrics.spacing)
	};

	let body = if pending.asks_pair() {
		titled(if event.all_day {
			"Move its timed event too?"
		} else {
			"Move its all-day event too?"
		})
		.push(hint(
			"This event uses Intraday & All-day. Its other half can move to the new day with it.",
		))
		.push(
			choice("Move both", EventMessage::EventMovePaired(true))
				.style(crate::ui::controls::primary),
		)
		.push(
			choice("Only this one", EventMessage::EventMovePaired(false))
				.style(crate::ui::controls::secondary),
		)
		.push(cancel())
	} else if pending.scope.is_none() {
		let night = event.details.sleep.as_ref();
		let labels = match night {
			Some(record) => {
				let day = calendar::sleep::weekday_label(record.wake_date);
				[
					format!("This {day}"),
					format!("This and future {day}s"),
					"All days of the week".to_owned(),
				]
			}
			None => [
				"This event".to_owned(),
				"This and following events".to_owned(),
				"All events".to_owned(),
			],
		};
		let scopes = [
			calendar::SaveScope::Current,
			calendar::SaveScope::CurrentAndFuture,
			calendar::SaveScope::All,
		];
		titled("Apply this change to…")
			.push(night.map(|_| hint("Weekly changes apply from this night onward.")))
			.push(choice_list(
				labels
					.into_iter()
					.zip(scopes)
					.map(|(label, scope)| (label, EventMessage::EventMoveScoped(scope))),
				size,
			))
			.push(cancel())
	} else {
		titled("Email guests about the new time?").push(
			row![
				cancel(),
				choice("Don't send", EventMessage::EventMoveConfirmed(false))
					.style(crate::ui::controls::secondary),
				choice("Send", EventMessage::EventMoveConfirmed(true))
					.style(crate::ui::controls::primary),
			]
			.spacing(6)
			.width(Fill),
		)
	};

	Element::new(MovePrompt {
		card: container(body)
			.padding(metrics.padding)
			.width(Fill)
			.style(|theme: &Theme| {
				let shadow = look::QUESTION;
				container::Style {
					shadow: crate::ui::controls::shadow(theme, shadow.alpha, shadow.y, shadow.blur),
					..crate::ui::controls::card_surface(theme)
				}
			})
			.into(),
		cancel: Message::Event(EventMessage::EventMoveCancelled),
	})
}

/// Choices as the rows of one outlined list, told apart from the buttons that
/// do something else.
fn choice_list<'a>(
	choices: impl ExactSizeIterator<Item = (String, EventMessage)>,
	size: f32,
) -> Element<'a, Message> {
	let last = choices.len().saturating_sub(1);
	let mut rows = column![].width(Fill);
	for (index, (label, message)) in choices.enumerate() {
		if index > 0 {
			rows = rows.push(iced::widget::rule::horizontal(1).style(|theme: &Theme| {
				iced::widget::rule::Style {
					color: crate::ui::controls::edge_color(theme),
					radius: 0.0.into(),
					fill_mode: iced::widget::rule::FillMode::Full,
					snap: true,
				}
			}));
		}
		// Inside the list's own edge, so a hovered row keeps to its corners.
		let inner = crate::ui::controls::RADIUS_ROW - 1.0;
		let top = if index == 0 { inner } else { 0.0 };
		let bottom = if index == last { inner } else { 0.0 };
		rows = rows.push(
			button(
				row![
					text(label).size(size).width(Fill),
					text("›").size(size + 3.0).style(text::secondary),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			)
			.padding([6, 10])
			.width(Fill)
			.on_press(Message::Event(message))
			.style(move |theme, status| {
				let style = crate::ui::controls::ghost(theme, status);
				button::Style {
					border: iced::Border {
						radius: iced::border::Radius::default().top(top).bottom(bottom),
						..iced::Border::default()
					},
					..style
				}
			}),
		);
	}
	container(rows)
		.padding(1)
		.style(|theme: &Theme| container::Style {
			border: iced::Border {
				color: crate::ui::controls::edge_color(theme),
				width: 1.0,
				radius: crate::ui::controls::RADIUS_ROW.into(),
			},
			..container::Style::default()
		})
		.into()
}

thread_local! {
	/// Where the event being asked about was drawn in this window's frame, in
	/// window coordinates. The day grid leaves it for the prompt, which is
	/// drawn after it.
	static MOVED: std::cell::Cell<Option<Rectangle>> = const { std::cell::Cell::new(None) };
	/// The innermost scrollable being drawn.
	static SCROLLED: std::cell::Cell<Option<Scrolled>> = const { std::cell::Cell::new(None) };
}

/// A scrollable being drawn: what shows of it, in the coordinates it is laid
/// out in, and how far those have been scrolled from the window's.
#[derive(Clone, Copy)]
struct Scrolled {
	visible: Rectangle,
	offset: iced::Vector,
}

impl Scrolled {
	/// How far what is drawn inside with `viewport` is scrolled in all.
	fn offset_inside(self, viewport: &Rectangle) -> iced::Vector {
		self.offset + (viewport.position() - self.visible.position())
	}
}

/// How far a widget drawn with `viewport` is scrolled from where it is laid
/// out.
pub(super) fn scroll_offset(viewport: &Rectangle) -> iced::Vector {
	SCROLLED
		.get()
		.map_or(iced::Vector::ZERO, |outer| outer.offset_inside(viewport))
}

/// Tells the prompt where the event it is about shows. An event that runs past
/// midnight is drawn on two days, and the first is the one it points at.
pub(super) fn mark_moved(bounds: Rectangle) {
	if MOVED.get().is_none() {
		MOVED.set(Some(bounds));
	}
}

/// Wraps a scrollable around the day grid, so that what is drawn inside can
/// tell where in the window it shows.
pub(super) fn track_scroll<'a>(
	scrollable: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
	Element::new(Tracked {
		content: scrollable.into(),
		window: false,
	})
}

/// Wraps all a window draws, so an event drawn in another window is never
/// taken for one in this.
pub(crate) fn track_window<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	Element::new(Tracked {
		content: content.into(),
		window: true,
	})
}

struct Tracked<'a> {
	content: Element<'a, Message>,
	window: bool,
}

impl iced::advanced::Widget<Message, Theme, Renderer> for Tracked<'_> {
	crate::ui::delegate::delegate!(Message, content, same;
		tag, state, children, diff, size, layout, operate, update, mouse_interaction, overlay);

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &iced::advanced::renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		let outer = SCROLLED.get();
		if self.window {
			MOVED.set(None);
			SCROLLED.set(None);
		} else if let Some(visible) = layout.bounds().intersection(viewport) {
			SCROLLED.set(Some(Scrolled {
				visible,
				offset: scroll_offset(viewport),
			}));
		}
		self.content
			.as_widget()
			.draw(tree, renderer, theme, style, layout, cursor, viewport);
		SCROLLED.set(outer);
	}
}

/// The side of the card its arrow leaves from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
	Top,
	Bottom,
	Left,
	Right,
}

/// Where the card goes, and the tip of its arrow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Placement {
	pub(super) card: Point,
	pub(super) arrow: Option<(Edge, Point)>,
}

/// Puts a card under the event, or else above or beside it, wherever it fits
/// without covering it. With no such room, or no event in view, the card is
/// centred and has no arrow.
pub(super) fn place(event: Option<Rectangle>, window: Rectangle, card: Size) -> Placement {
	let centred = Placement {
		card: Point::new(
			window.x + (window.width - card.width) / 2.0,
			window.y + (window.height - card.height) / 2.0,
		),
		arrow: None,
	};
	let Some(event) = event else {
		return centred;
	};
	let (right, bottom) = (window.x + window.width, window.y + window.height);
	let middle = event.center();
	// Along the event, but inside the window.
	let along = |middle: f32, length: f32, from: f32, to: f32| {
		(middle - length / 2.0)
			.min(to - MARGIN - length)
			.max(from + MARGIN)
	};
	let x = along(middle.x, card.width, window.x, right);
	let y = along(middle.y, card.height, window.y, bottom);
	// Clear of the card's rounded corners.
	let tip = |middle: f32, start: f32, length: f32| {
		let inset = look::RADIUS_CARD + ARROW.width;
		middle.min(start + length - inset).max(start + inset)
	};
	let tip_x = tip(middle.x, x, card.width);
	let tip_y = tip(middle.y, y, card.height);
	let reach = GAP - ARROW.height;

	let below = event.y + event.height;
	let after = event.x + event.width;
	if below + GAP + card.height + MARGIN <= bottom {
		Placement {
			card: Point::new(x, below + GAP),
			arrow: Some((Edge::Top, Point::new(tip_x, below + reach))),
		}
	} else if event.y - GAP - card.height - MARGIN >= window.y {
		Placement {
			card: Point::new(x, event.y - GAP - card.height),
			arrow: Some((Edge::Bottom, Point::new(tip_x, event.y - reach))),
		}
	} else if after + GAP + card.width + MARGIN <= right {
		Placement {
			card: Point::new(after + GAP, y),
			arrow: Some((Edge::Left, Point::new(after + reach, tip_y))),
		}
	} else if event.x - GAP - card.width - MARGIN >= window.x {
		Placement {
			card: Point::new(event.x - GAP - card.width, y),
			arrow: Some((Edge::Right, Point::new(event.x - reach, tip_y))),
		}
	} else {
		centred
	}
}

/// The dimmed window with the event left lit, and the card pointing at it.
struct MovePrompt<'a> {
	card: Element<'a, Message>,
	cancel: Message,
}

/// Where the event was in the last frame, for the pointer events before the
/// next one.
#[derive(Default)]
struct PromptState {
	event: std::cell::Cell<Option<Rectangle>>,
}

impl MovePrompt<'_> {
	/// How far the card is drawn from where it is laid out. The grid is only
	/// measured as it is drawn, which is after the layout.
	fn shift(tree: &Tree, layout: Layout<'_>) -> iced::Vector {
		let event = tree.state.downcast_ref::<PromptState>().event.get();
		let card = layout.child(0).bounds();
		place(event, layout.bounds(), card.size()).card - card.position()
	}
}

impl iced::advanced::Widget<Message, Theme, Renderer> for MovePrompt<'_> {
	crate::ui::delegate::delegate!(Message, card, child; children, diff);

	fn tag(&self) -> tree::Tag {
		tree::Tag::of::<PromptState>()
	}

	fn state(&self) -> tree::State {
		tree::State::new(PromptState::default())
	}

	fn size(&self) -> Size<Length> {
		Size::new(Fill, Fill)
	}

	fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
		let window = limits.max();
		let width = CARD_WIDTH.min((window.width - 2.0 * MARGIN).max(1.0));
		let height = (window.height - 2.0 * MARGIN).max(1.0);
		let card = self.card.as_widget_mut().layout(
			&mut tree.children[0],
			renderer,
			&Limits::new(Size::ZERO, Size::new(width, height)),
		);
		let centred = place(None, Rectangle::with_size(window), card.size()).card;
		Node::with_children(window, vec![card.move_to(centred)])
	}

	fn operate(
		&mut self,
		tree: &mut Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn iced::advanced::widget::Operation,
	) {
		self.card.as_widget_mut().operate(
			&mut tree.children[0],
			layout.child(0),
			renderer,
			operation,
		);
	}

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &iced::Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let shift = Self::shift(tree, layout);
		let card = layout.child(0);
		let cursor = cursor - shift;
		self.card.as_widget_mut().update(
			&mut tree.children[0],
			event,
			card,
			cursor,
			renderer,
			clipboard,
			shell,
			&(*viewport - shift),
		);
		if shell.is_event_captured() {
			return;
		}
		match event {
			iced::Event::Mouse(mouse::Event::ButtonPressed(pressed)) => {
				if *pressed == mouse::Button::Left && !cursor.is_over(card.bounds()) {
					shell.publish(self.cancel.clone());
				}
				shell.capture_event();
			}
			// The grid stays put, so the arrow keeps to its event.
			iced::Event::Mouse(mouse::Event::WheelScrolled { .. }) => shell.capture_event(),
			_ => {}
		}
	}

	fn mouse_interaction(
		&self,
		tree: &Tree,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
		renderer: &Renderer,
	) -> mouse::Interaction {
		let shift = Self::shift(tree, layout);
		let interaction = self.card.as_widget().mouse_interaction(
			&tree.children[0],
			layout.child(0),
			cursor - shift,
			&(*viewport - shift),
			renderer,
		);
		// Nothing underneath answers the pointer.
		if interaction == mouse::Interaction::None {
			mouse::Interaction::Idle
		} else {
			interaction
		}
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &iced::advanced::renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		let window = layout.bounds();
		if window.width < 1.0 || window.height < 1.0 {
			return;
		}
		let shown = &tree.state.downcast_ref::<PromptState>().event;
		// The passes for the window's rounded corners leave out the grid, and
		// would lose the event and the clicks on the card with it.
		if !crate::ui::rounded_clip::is_repeated_pass() {
			shown.set(
				MOVED
					.take()
					.and_then(|event| event.intersection(&window))
					.filter(|event| event.width >= 1.0 && event.height >= 1.0),
			);
		}
		let event = shown.get();
		let origin = window.position() - Point::ORIGIN;
		let card = layout.child(0);
		let placement = place(event, window, card.bounds().size());
		let shift = placement.card - card.position();

		let mut dim = Frame::new(renderer, window.size());
		draw_dim(&mut dim, theme, event.map(|event| event - origin));
		let dim = dim.into_geometry();
		renderer.with_translation(origin, |renderer| renderer.draw_geometry(dim));

		renderer.with_layer(window, |renderer| {
			renderer.with_translation(shift, |renderer| {
				self.card.as_widget().draw(
					&tree.children[0],
					renderer,
					theme,
					style,
					card,
					cursor - shift,
					&(*viewport - shift),
				);
			});
		});

		if let Some((edge, tip)) = placement.arrow {
			let mut arrow = Frame::new(renderer, window.size());
			draw_arrow(&mut arrow, theme, edge, tip - origin);
			let arrow = arrow.into_geometry();
			renderer.with_layer(window, |renderer| {
				renderer.with_translation(origin, |renderer| renderer.draw_geometry(arrow));
			});
		}
	}
}

/// Dims all but `event`, and rings it.
fn draw_dim(frame: &mut Frame, theme: &Theme, event: Option<Rectangle>) {
	let palette = theme.extended_palette();
	let rounded = |event: Rectangle, out: f32| {
		let bounds = event.expand(out);
		(
			bounds.position(),
			bounds.size(),
			iced::border::Radius::from(EVENT_RADIUS + out),
		)
	};
	let size = frame.size();
	let shape = Path::new(|path| {
		path.rectangle(Point::ORIGIN, size);
		if let Some(event) = event {
			let (at, size, radius) = rounded(event, 0.0);
			path.rounded_rectangle(at, size, radius);
		}
	});
	frame.fill(
		&shape,
		canvas::Fill {
			style: Style::Solid(dim_color(palette.is_dark)),
			rule: canvas::fill::Rule::EvenOdd,
		},
	);
	let Some(event) = event else {
		return;
	};
	for (band, color) in [
		(0.5, crate::ui::controls::card_color(theme).color),
		(1.5, palette.primary.base.color),
	] {
		let (at, size, radius) = rounded(event, band * RING_BAND);
		frame.stroke(
			&Path::rounded_rectangle(at, size, radius),
			Stroke {
				style: Style::Solid(color),
				width: RING_BAND,
				..Stroke::default()
			},
		);
	}
}

/// The scrim as this renderer has to be handed it. Blending in linear light
/// leaves black far weaker than its alpha says, so it takes more to look as
/// dark as on the phone.
fn dim_color(is_dark: bool) -> Color {
	let share = look::question_scrim(is_dark).a;
	let left = Color::from_rgb(1.0 - share, 1.0 - share, 1.0 - share).into_linear()[0];
	Color::BLACK.scale_alpha(1.0 - left)
}

/// Draws the arrow over the card's edge, which it opens.
fn draw_arrow(frame: &mut Frame, theme: &Theme, edge: Edge, tip: Point) {
	// Into the card, and along its edge.
	let (inward, along) = match edge {
		Edge::Top => (iced::Vector::new(0.0, 1.0), iced::Vector::new(1.0, 0.0)),
		Edge::Bottom => (iced::Vector::new(0.0, -1.0), iced::Vector::new(1.0, 0.0)),
		Edge::Left => (iced::Vector::new(1.0, 0.0), iced::Vector::new(0.0, 1.0)),
		Edge::Right => (iced::Vector::new(-1.0, 0.0), iced::Vector::new(0.0, 1.0)),
	};
	// One further in than the edge, which is a unit thick.
	let base = tip + inward * (ARROW.height + 1.0);
	let sides = Path::new(|path| {
		path.move_to(base - along * ARROW.width);
		path.line_to(tip);
		path.line_to(base + along * ARROW.width);
	});
	frame.fill(&sides, crate::ui::controls::card_color(theme).color);
	frame.stroke(
		&sides,
		Stroke {
			style: Style::Solid(crate::ui::controls::edge_color(theme)),
			width: 1.0,
			..Stroke::default()
		},
	);
}

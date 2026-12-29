//! The boxes over the footer's wide buttons: hold one, slide up from it or click
//! it with the right button, and they open over it, joined to it by a neck. Slide
//! to one and let go, or let go and then click one. While the button is held, a
//! shadow rises inside it. As they open, the rest of the panel darkens at once, as
//! it does behind the quick menus. What they do is chosen in
//! Settings; where they are and which one a slide points at is in
//! [`zenosyne_core::hold_menu`].

use std::time::{Duration, Instant};

use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer};
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::widget::text;
use iced::{
	Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, border,
	gradient, mouse, touch, window,
};
use zenosyne_core::hold_menu::{self as hold, Span};
use zenosyne_core::quick_menu::{Buttons, Choice, Slot};
use zenosyne_core::theme as look;

use super::controls;
use super::motion::{Spring, playing, transformed};
use super::quick_menu::{self, BOLD, Face, caption, is_current, message, picture_frame};
use crate::app::{Message, NavigationMessage, Popup, State};

const PICTURE: f32 = 22.0;
const NAME: f32 = 14.0;
/// The size of what a box says when only the phone can do it.
const AWAY: f32 = 12.0;
/// From the edge of a box to its picture, and from that to its name.
const PAD: f32 = 12.0;
const GAP: f32 = 9.0;
/// The least that is left over the boxes. They are less tall on a panel that has
/// no room for all of them.
const ABOVE: f32 = 8.0;
/// The curves where the neck meets the boxes.
const FILLET: f32 = look::RADIUS_CONTROL;
/// The size the boxes come out of the button at.
const FOLDED: f32 = 0.4;

struct Item {
	face: Face,
	/// What it does, unless only the phone can.
	message: Option<NavigationMessage>,
	/// Its page is the one on show.
	current: bool,
}

/// The layer over the page that has the boxes of all three buttons in it, for a
/// footer `width` wide and `bar` tall. It is always there, so that a press that
/// opens them goes on.
pub(super) fn view<'a>(state: &State, size: Size, width: f32, bar: f32) -> Element<'a, Message> {
	let open = match state.popup {
		Some(Popup::HoldMenu(slot)) => Some(slot),
		_ => None,
	};
	let space = quick_menu::space(width);
	let stacks = Slot::ALL.map(|slot| {
		let choices = state.config.mobile.held(slot).choices();
		let items: Vec<_> = choices
			.iter()
			.map(|&choice| Item {
				face: Face::of(choice, &state.config.calendar),
				message: message(choice),
				current: is_current(state, choice),
			})
			.collect();
		let (boxes, neck) = hold::place(slot, width, space);
		let room = (size.height - bar - hold::NECK - ABOVE) / items.len().max(1) as f32;
		Stack {
			row: hold::ROW.min(room).max(1.0),
			items,
			button: hold::button(slot, width, space),
			boxes,
			neck,
		}
	});
	let names = stacks
		.iter()
		.flat_map(|stack| &stack.items)
		.map(|item| {
			let choice = item.face.choice();
			let name = if item.message.is_some() {
				text(hold::name(choice))
					.size(NAME)
					.wrapping(text::Wrapping::None)
			} else {
				// On two lines.
				text(caption(choice)).size(AWAY)
			};
			name.font(BOLD).line_height(1.2).into()
		})
		.collect();
	Element::new(HoldMenus {
		open,
		hold: state.config.mobile.hold(Buttons::Wide),
		width,
		bar,
		stacks,
		names,
	})
}

/// The boxes of one button.
struct Stack {
	/// How tall each box is.
	row: f32,
	/// From the lowest up.
	items: Vec<Item>,
	/// Across the footer: the button, its boxes, and the neck between them.
	button: Span,
	boxes: Span,
	neck: Span,
}

impl Stack {
	fn height(&self) -> f32 {
		self.items.len() as f32 * self.row
	}
}

struct HoldMenus<'a> {
	open: Option<Slot>,
	/// How long a button is held before its boxes open.
	hold: Duration,
	width: f32,
	/// How tall the footer is.
	bar: f32,
	stacks: [Stack; 3],
	/// The name of each box, stack by stack.
	names: Vec<Element<'a, Message>>,
}

/// A press of a wide button that has not been let go of.
#[derive(Clone, Copy)]
struct Press {
	slot: Slot,
	with: mouse::Button,
	at: Point,
	started: Instant,
	/// How long it takes to open them.
	hold: Duration,
	/// It has opened the boxes, and is not a tap any more.
	opened: bool,
	slid: bool,
	item: Option<usize>,
}

/// The shadow's way back down its button after a press that opened nothing.
#[derive(Clone, Copy)]
struct Shadow {
	slot: Slot,
	from: f32,
	started: Instant,
}

impl Shadow {
	fn from(slot: Slot, from: f32) -> Self {
		Self {
			slot,
			from,
			started: Instant::now(),
		}
	}

	fn value(self, now: Instant) -> f32 {
		let gone = now.saturating_duration_since(self.started);
		(self.from - gone.as_secs_f32() / hold::BACK.as_secs_f32()).max(0.0)
	}
}

struct MenuState {
	press: Option<Press>,
	/// The box a click began on.
	clicked: Option<usize>,
	/// The box under the pointer.
	hovered: Option<usize>,
	/// The box whose picture was last set moving, and when.
	played: Option<(usize, Instant)>,
	shadow: Option<Shadow>,
	/// How far out the boxes are.
	out: Spring,
	/// Whose boxes are out, or were last.
	last: Option<Slot>,
	/// A press that had opened the boxes has just ended. The button underneath hears
	/// of the same event next, and is not to take it for a tap.
	ended: bool,
}

impl MenuState {
	fn pointed(&self) -> Option<usize> {
		self.press
			.filter(|press| press.opened)
			.map_or(self.hovered, |press| press.item)
	}

	/// The button that has a shadow in it, and how much of the way up it is.
	fn risen(&self, now: Instant) -> Option<(Slot, f32)> {
		match self.press {
			Some(press) if press.opened => None,
			Some(press) => (press.with == mouse::Button::Left && crate::motion::enabled())
				.then(|| now.saturating_duration_since(press.started))
				.map(|held| (press.slot, hold::risen(held, press.hold))),
			None => self.shadow.map(|shadow| (shadow.slot, shadow.value(now))),
		}
		.filter(|(_, risen)| *risen > 0.0)
	}

	/// Ends a press that opened nothing. The shadow goes back down from where it had
	/// got to.
	fn drop_press(&mut self, now: Instant) {
		let risen = self.risen(now);
		self.shadow = risen.map(|(slot, risen)| Shadow::from(slot, risen));
		self.press = None;
	}
}

impl HoldMenus<'_> {
	fn stack(&self, slot: Slot) -> &Stack {
		&self.stacks[slot as usize]
	}

	/// The top of the footer.
	fn top(&self, bounds: Rectangle) -> f32 {
		bounds.y + bounds.height - self.bar
	}

	fn button(&self, bounds: Rectangle, slot: Slot) -> Rectangle {
		let Span { left, right } = self.stack(slot).button;
		Rectangle {
			x: bounds.x + left,
			y: self.top(bounds),
			width: right - left,
			height: self.bar,
		}
	}

	/// The button at `point` that has boxes.
	fn pressed(&self, bounds: Rectangle, point: Point) -> Option<Slot> {
		Slot::ALL.into_iter().find(|slot| {
			!self.stack(*slot).items.is_empty() && self.button(bounds, *slot).contains(point)
		})
	}

	/// The box at `index`, from the lowest up.
	fn item(&self, bounds: Rectangle, slot: Slot, index: usize) -> Rectangle {
		let stack = self.stack(slot);
		Rectangle {
			x: bounds.x + stack.boxes.left,
			y: self.top(bounds) - hold::NECK - (index + 1) as f32 * stack.row,
			width: stack.boxes.width(),
			height: stack.row,
		}
	}

	/// The box under `point` once they are open.
	fn under(&self, bounds: Rectangle, point: Point) -> Option<usize> {
		let slot = self.open?;
		(0..self.stack(slot).items.len())
			.find(|&index| self.item(bounds, slot, index).contains(point))
	}

	/// Where the names of a stack's boxes start among all of them.
	fn first(&self, slot: Slot) -> usize {
		let before = &self.stacks[..slot as usize];
		before.iter().map(|stack| stack.items.len()).sum()
	}

	/// Follows a press that has reached `point`. Going up from the button opens the
	/// boxes without waiting. Says whether it just did.
	fn slide(&self, bounds: Rectangle, press: &mut Press, point: Point) -> bool {
		let gone = point - press.at;
		let up = -gone.y;
		let opens = !press.opened && up > hold::SLIDE && up > gone.x.abs();
		press.opened |= opens;
		press.slid |= gone.x.hypot(gone.y) > hold::SLIDE;
		if press.opened && press.slid {
			let stack = self.stack(press.slot);
			press.item = hold::aim(
				stack.items.len(),
				stack.row,
				stack.boxes,
				point.x - bounds.x,
				self.top(bounds) - point.y,
			);
		}
		opens
	}

	fn choose(&self, slot: Slot, item: Option<usize>, shell: &mut Shell<'_, Message>) -> bool {
		let message = item.and_then(|index| self.stack(slot).items[index].message.clone());
		let chosen = message.is_some();
		if let Some(message) = message {
			shell.publish(Message::Navigation(message));
		}
		chosen
	}

	/// Starts whatever should be moving, and says whether something is.
	fn animate(&self, state: &mut MenuState, now: Instant) -> bool {
		let opened = state.press.filter(|press| press.opened);
		let open = self.open.or(opened.map(|press| press.slot));
		let to = f32::from(u8::from(open.is_some()));
		if !crate::motion::enabled() {
			state.last = open;
			state.out = Spring::at(to);
			state.shadow = None;
			return false;
		}
		if let Some(slot) = open
			&& state.last != open
		{
			state.last = Some(slot);
			state.out = Spring::at(0.0);
		}
		state.out.go(to, now);
		let pressing = state.press.is_some_and(|press| !press.opened);
		if open.is_some() {
			// The boxes come out of it.
			state.shadow = None;
		}
		let played = state.played.map(|(_, at)| at);
		pressing
			|| state.out.moving(now)
			|| state.risen(now).is_some()
			|| playing(played, now).is_some()
	}

	/// Darkens the panel all around the button that is held, so that the boxes stand
	/// on that.
	fn draw_shade(&self, renderer: &mut Renderer, bounds: Rectangle, slot: Slot, dim: Color) {
		let button = self.button(bounds, slot);
		let (right, foot) = (bounds.x + bounds.width, bounds.y + bounds.height);
		for (x, y, to_x, to_y) in [
			(bounds.x, bounds.y, right, button.y),
			(bounds.x, button.y, button.x, foot),
			(button.x + button.width, button.y, right, foot),
		] {
			fill(renderer, bounds, span(x, y, to_x, to_y), dim.into());
		}
	}

	/// The shadow inside a button that is being held, `risen` of the way up.
	fn draw_shadow(&self, renderer: &mut Renderer, button: Rectangle, risen: f32, dim: Color) {
		let foot = button.y + button.height;
		// At the top, all of its soft edge is out of sight.
		let edge = foot - risen * (button.height + hold::SOFT);
		let solid = edge + hold::SOFT;
		let right = button.x + button.width;
		fill(
			renderer,
			button,
			span(button.x, solid.max(button.y), right, foot),
			dim.into(),
		);
		let (from, to) = (edge.max(button.y), solid.min(foot));
		if from < to {
			// How dark it is at a height, on its way from clear to all of it.
			let at = |y: f32| dim.scale_alpha((y - edge) / hold::SOFT);
			let soft = gradient::Linear::new(iced::Radians::PI)
				.add_stop(0.0, at(from))
				.add_stop(1.0, at(to));
			fill(
				renderer,
				button,
				span(button.x, from, right, to),
				soft.into(),
			);
		}
	}
}

/// The outline of the boxes and their neck, about the top of the button's
/// middle. The neck goes down over the footer's rule.
pub(super) fn outline(boxes: Span, neck: Span, height: f32, middle: f32) -> Path {
	let (corner, fillet) = (look::RADIUS_CARD, FILLET);
	let x = |x: f32| x - middle;
	let (left, right) = (x(boxes.left) + 0.5, x(boxes.right) - 0.5);
	let (inner_left, inner_right) = (x(neck.left) + 0.5, x(neck.right) - 0.5);
	let bottom = -hold::NECK - 0.5;
	let top = bottom + 1.0 - height;
	// Over a button at the side, the neck goes straight on from the boxes.
	let shoulder = |out: f32, into: f32| (out - into).abs() > corner + fillet;
	Path::new(|path| {
		path.move_to(Point::new(inner_left, 1.0));
		if shoulder(left, inner_left) {
			let corner_at = Point::new(inner_left, bottom);
			path.arc_to(corner_at, Point::new(left, bottom), fillet);
			let foot = Point::new(left, bottom);
			path.arc_to(foot, Point::new(left, top), corner);
		} else {
			path.line_to(Point::new(inner_left, bottom));
			path.line_to(Point::new(left, bottom));
		}
		path.arc_to(Point::new(left, top), Point::new(right, top), corner);
		path.arc_to(Point::new(right, top), Point::new(right, bottom), corner);
		if shoulder(right, inner_right) {
			let foot = Point::new(right, bottom);
			path.arc_to(foot, Point::new(inner_right, bottom), corner);
			let corner_at = Point::new(inner_right, bottom);
			path.arc_to(corner_at, Point::new(inner_right, 1.0), fillet);
		} else {
			path.line_to(Point::new(right, bottom));
			path.line_to(Point::new(inner_right, bottom));
		}
		path.line_to(Point::new(inner_right, 1.0));
	})
}

/// The area between two corners, in whole rows of pixels, or a line would show
/// between two that meet.
fn span(x: f32, y: f32, to_x: f32, to_y: f32) -> Rectangle {
	Rectangle {
		x,
		y: y.round(),
		width: (to_x - x).max(0.0),
		height: (to_y.round() - y.round()).max(0.0),
	}
}

/// Fills what of `area` is inside `within`.
fn fill(renderer: &mut Renderer, within: Rectangle, area: Rectangle, background: iced::Background) {
	if let Some(bounds) = area.intersection(&within) {
		let quad = renderer::Quad {
			bounds,
			..Default::default()
		};
		renderer.fill_quad(quad, background);
	}
}

impl Widget<Message, Theme, Renderer> for HoldMenus<'_> {
	fn tag(&self) -> tree::Tag {
		tree::Tag::of::<MenuState>()
	}

	fn state(&self) -> tree::State {
		let out = f32::from(u8::from(self.open.is_some()));
		tree::State::new(MenuState {
			press: None,
			clicked: None,
			hovered: None,
			played: None,
			shadow: None,
			out: Spring::at(out),
			last: self.open,
			ended: false,
		})
	}

	fn children(&self) -> Vec<Tree> {
		self.names.iter().map(Tree::new).collect()
	}

	fn diff(&self, tree: &mut Tree) {
		tree.diff_children(&self.names);
	}

	fn size(&self) -> Size<Length> {
		Size::new(Length::Fill, Length::Fill)
	}

	fn layout(
		&mut self,
		tree: &mut Tree,
		renderer: &Renderer,
		limits: &layout::Limits,
	) -> layout::Node {
		let size = limits.max();
		let bounds = Rectangle::with_size(size);
		let items: Vec<_> = Slot::ALL
			.into_iter()
			.flat_map(|slot| {
				let count = self.stack(slot).items.len();
				(0..count).map(move |index| (slot, index))
			})
			.map(|(slot, index)| self.item(bounds, slot, index))
			.collect();
		let names = self.names.iter_mut().zip(&mut tree.children);
		let nodes = names
			.zip(items)
			.map(|((name, tree), item)| {
				let start = PAD + PICTURE + GAP;
				let room = Size::new((item.width - start - PAD).max(1.0), item.height);
				let limits = layout::Limits::new(Size::ZERO, room);
				let node = name.as_widget_mut().layout(tree, renderer, &limits);
				let top = item.center_y() - node.size().height / 2.0;
				node.move_to(Point::new(item.x + start, top))
			})
			.collect();
		layout::Node::with_children(size, nodes)
	}

	fn operate(
		&mut self,
		tree: &mut Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn Operation,
	) {
		let Some(slot) = self.open else {
			return;
		};
		let first = self.first(slot);
		for (index, item) in self.stack(slot).items.iter().enumerate() {
			let id = match item.face.choice() {
				Choice::Add(action) => action.label(),
				Choice::Open(page) => page.slug(),
			};
			let bounds = self.item(layout.bounds(), slot, index);
			operation.container(Some(&Id::from(format!("hold-{id}"))), bounds);
		}
		let shown = first..first + self.stack(slot).items.len();
		operation.traverse(&mut |operation| {
			let names = self.names.iter_mut().zip(&mut tree.children);
			for (index, ((name, tree), layout)) in names.zip(layout.children()).enumerate() {
				if shown.contains(&index) {
					name.as_widget_mut()
						.operate(tree, layout, renderer, operation);
				}
			}
		});
	}

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		_renderer: &Renderer,
		_clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		_viewport: &Rectangle,
	) {
		let state = tree.state.downcast_mut::<MenuState>();
		let bounds = layout.bounds();
		let point = cursor.position();
		let before = state.pointed();
		state.ended = false;
		let now = Instant::now();
		let open = |slot, open| Message::Navigation(NavigationMessage::HoldMenu(slot, open));
		match event {
			Event::Mouse(mouse::Event::ButtonPressed(_))
			| Event::Touch(touch::Event::FingerPressed { .. })
				if state.press.is_none() =>
			{
				let with = match event {
					Event::Mouse(mouse::Event::ButtonPressed(button)) => *button,
					_ => mouse::Button::Left,
				};
				if let Some(slot) = self.open {
					// Nothing under the open boxes answers, not even their button.
					state.clicked = point.and_then(|point| self.under(bounds, point));
					state.hovered = state.clicked;
					if state.clicked.is_none() {
						shell.publish(open(slot, false));
					}
					shell.capture_event();
				} else if matches!(with, mouse::Button::Left | mouse::Button::Right)
					// Something else that is open over the footer has the press.
					&& let Some(at) = cursor.position_over(bounds)
					&& let Some(slot) = self.pressed(bounds, at)
				{
					let opened = with == mouse::Button::Right;
					state.press = Some(Press {
						slot,
						with,
						at,
						started: now,
						hold: self.hold,
						opened,
						slid: false,
						item: None,
					});
					// The button hears of a press too, as it may yet be a tap.
					if opened {
						shell.publish(open(slot, true));
						shell.capture_event();
					}
				}
			}
			Event::Mouse(mouse::Event::CursorMoved { .. })
			| Event::Touch(touch::Event::FingerMoved { .. }) => {
				if let (Some(press), Some(point)) = (&mut state.press, point)
					&& self.slide(bounds, press, point)
				{
					shell.publish(open(press.slot, true));
				}
				state.hovered = point.and_then(|point| self.under(bounds, point));
			}
			Event::Mouse(mouse::Event::ButtonReleased(_))
			| Event::Touch(touch::Event::FingerLifted { .. }) => {
				let with = match event {
					Event::Mouse(mouse::Event::ButtonReleased(button)) => *button,
					_ => mouse::Button::Left,
				};
				if let Some(press) = state.press.filter(|press| press.with == with) {
					if press.opened {
						// Letting go without having slid leaves them open, to be
						// clicked instead. The button hears of it but is out of
						// reach, so it does nothing.
						if !self.choose(press.slot, press.item, shell) && press.slid {
							shell.publish(open(press.slot, false));
						}
						state.hovered = None;
						state.ended = true;
						state.press = None;
					} else {
						state.drop_press(now);
					}
				} else if let Some(clicked) = state.clicked.take() {
					let there = point.and_then(|point| self.under(bounds, point));
					if let Some(slot) = self.open.filter(|_| there == Some(clicked)) {
						self.choose(slot, Some(clicked), shell);
					}
					shell.capture_event();
				}
			}
			Event::Touch(touch::Event::FingerLost { .. })
			| Event::Window(window::Event::Unfocused) => {
				if let Some(press) = state.press.take()
					&& press.opened
				{
					shell.publish(open(press.slot, false));
				}
				state.clicked = None;
			}
			Event::Mouse(mouse::Event::WheelScrolled { .. }) if self.open.is_some() => {
				shell.capture_event();
			}
			_ => {}
		}
		if let Some(press) = state.press.as_mut().filter(|press| !press.opened) {
			// A press that has left the button is not a hold.
			let still = press.at.distance(point.unwrap_or(press.at)) <= hold::SLIDE;
			let opens = press.started + press.hold;
			if !still {
				state.drop_press(now);
			} else if now >= opens {
				press.opened = true;
				shell.publish(open(press.slot, true));
				shell.request_redraw();
			} else {
				shell.request_redraw_at(opens);
			}
		} else if state.press.is_none() && self.open.is_none() {
			state.hovered = None;
			state.clicked = None;
		}
		let pointed = state.pointed();
		if pointed != before {
			state.played = pointed.map(|index| (index, now)).or(state.played);
			shell.request_redraw();
		}
		if self.animate(state, now) {
			shell.request_redraw();
		}
	}

	fn mouse_interaction(
		&self,
		tree: &Tree,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		_viewport: &Rectangle,
		_renderer: &Renderer,
	) -> mouse::Interaction {
		let state = tree.state.downcast_ref::<MenuState>();
		let opened = state.press.filter(|press| press.opened);
		// Anything but None keeps the pointer from what is underneath.
		let Some(slot) = self.open.or(opened.map(|press| press.slot)) else {
			return if state.ended {
				mouse::Interaction::Idle
			} else {
				mouse::Interaction::None
			};
		};
		let under = cursor
			.position()
			.and_then(|point| self.under(layout.bounds(), point));
		match under {
			Some(index) if self.stack(slot).items[index].message.is_some() => {
				mouse::Interaction::Pointer
			}
			Some(_) => mouse::Interaction::NotAllowed,
			None => mouse::Interaction::Idle,
		}
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		_style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		let state = tree.state.downcast_ref::<MenuState>();
		let now = Instant::now();
		let out = state.out.value(now);
		let bounds = layout.bounds();
		let Some(clip) = bounds.intersection(viewport) else {
			return;
		};
		let dim = controls::dim_color(theme.extended_palette().is_dark);
		if let Some((slot, risen)) = state.risen(now) {
			renderer.with_layer(clip, |renderer| {
				self.draw_shadow(renderer, self.button(bounds, slot), risen, dim);
			});
		}
		let Some(slot) = self.open.or(state.last) else {
			return;
		};
		if out > 0.0 {
			// The panel is as wide as its footer, and what is beside it stays as it is.
			let panel = Rectangle {
				width: self.width.min(bounds.width),
				..bounds
			};
			renderer.with_layer(clip, |renderer| {
				self.draw_shade(renderer, panel, slot, dim.scale_alpha(out.min(1.0)));
			});
		}
		let stack = self.stack(slot);
		if (self.open.is_none() && out <= 0.0) || stack.items.is_empty() {
			return;
		}
		let palette = theme.extended_palette();
		let card = controls::card_color(theme);
		let accent = palette.primary.base;
		let edge = controls::edge_color(theme);
		let middle = (stack.neck.left + stack.neck.right) / 2.0;
		let foot = Point::new(bounds.x + middle, self.top(bounds));
		let scale = FOLDED + (1.0 - FOLDED) * out;
		let boxes = Rectangle {
			height: stack.height(),
			..self.item(bounds, slot, stack.items.len().saturating_sub(1))
		};
		let first = self.first(slot);
		let pointed = state.pointed();
		let texts: Vec<_> = layout.children().skip(first).collect();
		// They come out of the top of the button.
		let from = Rectangle::new(foot, Size::ZERO);
		renderer.with_layer(clip, |renderer| {
			transformed(renderer, from, scale, Vector::ZERO, |renderer| {
				renderer.fill_quad(
					renderer::Quad {
						bounds: boxes,
						border: border::rounded(look::RADIUS_CARD),
						shadow: controls::elevated(theme, look::MENU),
						..Default::default()
					},
					card.color,
				);
				let around = Rectangle {
					x: boxes.x - foot.x,
					y: boxes.y - foot.y,
					width: boxes.width,
					height: boxes.height + hold::NECK + 2.0,
				};
				let mut frame = Frame::with_bounds(renderer, around.expand(1.0));
				let outline = outline(stack.boxes, stack.neck, stack.height(), middle);
				frame.fill(&outline, card.color);
				frame.stroke(&outline, Stroke::default().with_color(edge).with_width(1.0));
				let outline = frame.into_geometry();
				renderer.with_translation(Vector::new(foot.x, foot.y), |renderer| {
					renderer.draw_geometry(outline);
				});
			});
		});
		renderer.with_layer(clip, |renderer| {
			transformed(renderer, from, scale, Vector::ZERO, |renderer| {
				for (index, item) in stack.items.iter().enumerate() {
					let area = self.item(bounds, slot, index);
					let lit = pointed == Some(index) && item.message.is_some();
					let ink = if lit {
						accent.text
					} else if item.current {
						palette.primary.weak.text
					} else {
						card.text
					};
					let inside = self.inside(stack, index, area);
					if lit || item.current {
						let color = if lit {
							accent.color
						} else {
							palette.primary.weak.color
						};
						renderer.fill_quad(inside, color);
					}
					if index > 0 {
						// A line between it and the one below.
						let line = Rectangle {
							x: area.x + 1.0,
							y: area.y + area.height - 0.5,
							width: area.width - 2.0,
							height: 1.0,
						};
						let line = renderer::Quad {
							bounds: line,
							..Default::default()
						};
						renderer.fill_quad(line, palette.background.weak.color);
					}
					if lit {
						// The pictures keep their colors, on what they usually have
						// behind them.
						let tile = Rectangle::new(
							Point::new(area.x + PAD, area.center_y() - PICTURE / 2.0),
							Size::new(PICTURE, PICTURE),
						);
						let tile = renderer::Quad {
							bounds: tile.expand(3.0),
							border: border::rounded(look::RADIUS_SMALL),
							..Default::default()
						};
						renderer.fill_quad(tile, card.color);
					}
					let played = state
						.played
						.filter(|(played, _)| *played == index)
						.and_then(|(_, at)| playing(Some(at), now));
					let mut frame = picture_frame(renderer, PICTURE);
					item.face
						.paint(&mut frame, PICTURE, palette.is_dark, played);
					let picture = frame.into_geometry();
					let at = Vector::new(area.x + PAD, area.center_y() - PICTURE / 2.0);
					renderer.with_translation(at, |renderer| renderer.draw_geometry(picture));
					let text_color = if item.message.is_some() {
						ink
					} else {
						ink.scale_alpha(0.5)
					};
					if let Some(text) = texts.get(index) {
						self.names[first + index].as_widget().draw(
							&tree.children[first + index],
							renderer,
							theme,
							&renderer::Style { text_color },
							*text,
							cursor,
							viewport,
						);
					}
					if item.current {
						self.mark(renderer, area, ink);
					}
				}
			});
		});
	}
}

impl HoldMenus<'_> {
	/// What fills a box within the outline, following its corners.
	fn inside(&self, stack: &Stack, index: usize, area: Rectangle) -> renderer::Quad {
		let corner = look::RADIUS_CARD - 1.0;
		let mut radius = border::Radius::default();
		if index + 1 == stack.items.len() {
			radius = radius.top(corner);
		}
		if index == 0 {
			if stack.neck.left > stack.boxes.left {
				radius = radius.bottom_left(corner);
			}
			if stack.neck.right < stack.boxes.right {
				radius = radius.bottom_right(corner);
			}
		}
		let last = f32::from(u8::from(index + 1 == stack.items.len()));
		let first = f32::from(u8::from(index == 0));
		renderer::Quad {
			bounds: Rectangle {
				x: area.x + 1.0,
				y: area.y + last,
				width: area.width - 2.0,
				height: area.height - last - first,
			},
			border: Border::default().rounded(radius),
			..Default::default()
		}
	}

	/// A dot at the end of the box whose page is the one on show, so that its color
	/// is not all that says so.
	fn mark(&self, renderer: &mut Renderer, area: Rectangle, ink: Color) {
		const DOT: f32 = 6.0;
		let bounds = Rectangle::new(
			Point::new(area.x + area.width - PAD - DOT, area.center_y() - DOT / 2.0),
			Size::new(DOT, DOT),
		);
		let dot = renderer::Quad {
			bounds,
			border: border::rounded(look::RADIUS_ROUND),
			..Default::default()
		};
		renderer.fill_quad(dot, ink);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::CalendarView;
	use crate::app::{Screen, Sidebar, update};
	use iced_test::Simulator;
	use zenosyne_core::quick_menu::{Edit, Pace, Page, Side};

	const TOGGLE: &str = "panel-agenda-tasks";
	const LEFT: mouse::Button = mouse::Button::Left;
	const RIGHT: mouse::Button = mouse::Button::Right;

	fn state() -> State {
		let mut state = State::blank();
		state.sidebar = Some(Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		state
	}

	fn simulator(state: &State, size: Size) -> Simulator<'_, Message> {
		Simulator::with_size(iced::Settings::default(), size, crate::ui::view(state))
	}

	const PANEL: Size = Size::new(400.0, 700.0);

	fn apply(state: &mut State, messages: Vec<Message>) {
		for message in messages {
			let _ = update(state, message);
		}
	}

	fn click(state: &mut State, id: &'static str) {
		let mut ui = simulator(state, PANEL);
		ui.click(Id::new(id)).expect(id);
		let messages = ui.into_messages().collect();
		apply(state, messages);
	}

	/// What happens to a press.
	enum Step {
		/// Waits until the boxes should be open, or not quite.
		Hold(Duration),
		/// Goes this far beside and above where it began.
		To(f32, f32),
	}

	/// Presses the button called `id`, goes through `steps` and lets go. All of it is
	/// over before the view is built again, as it can be on a busy computer.
	fn press(state: &mut State, id: &'static str, with: mouse::Button, steps: &[Step]) {
		let messages = {
			let mut ui = simulator(state, PANEL);
			let from = ui.find(Id::new(id)).expect(id).bounds().center();
			ui.point_at(from);
			ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(with))]);
			for step in steps {
				match *step {
					Step::Hold(time) => {
						std::thread::sleep(time);
						let frame = window::Event::RedrawRequested(Instant::now());
						ui.simulate([Event::Window(frame)]);
					}
					Step::To(x, up) => {
						let position = Point::new(from.x + x, from.y - up);
						ui.point_at(position);
						ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
					}
				}
			}
			ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(with))]);
			ui.into_messages().collect()
		};
		apply(state, messages);
	}

	/// How far above the middle of its button a box is.
	fn up(index: usize) -> f32 {
		super::super::PANEL_ACTION_HEIGHT / 2.0 + hold::NECK + (index as f32 + 0.5) * hold::ROW
	}

	fn escape(state: &mut State) {
		let escape = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
		let message = crate::app::key_message(state, escape, Default::default()).unwrap();
		apply(state, vec![message]);
	}

	#[test]
	fn a_tap_still_switches_and_opens_nothing() {
		let mut state = state();
		let before = (state.screen, state.standalone_tasks);
		press(&mut state, TOGGLE, LEFT, &[]);
		assert_ne!((state.screen, state.standalone_tasks), before);
		assert_eq!(state.popup, None);
		press(
			&mut state,
			TOGGLE,
			LEFT,
			&[Step::Hold(Duration::from_millis(60))],
		);
		assert_eq!((state.screen, state.standalone_tasks), before);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn holding_opens_the_boxes_and_a_click_picks_one() {
		let mut state = state();
		let before = (state.screen, state.standalone_tasks);
		press(&mut state, TOGGLE, LEFT, &[Step::Hold(hold::HOLD)]);
		assert_eq!(state.popup, Some(Popup::HoldMenu(Slot::Middle)));
		assert_eq!(
			(state.screen, state.standalone_tasks),
			before,
			"letting go is not a tap"
		);
		{
			let mut ui = simulator(&state, PANEL);
			let mut y = |id: &'static str| ui.find(Id::new(id)).expect(id).bounds().y;
			let days = y("hold-multi-day");
			let month = y("hold-month");
			let agenda = y("hold-agenda");
			assert!(days > month && month > agenda, "from the nearest days up");
			for gone in ["Tasks", "Timeline"] {
				let id = Id::from(format!("hold-{}", gone.to_lowercase()));
				assert!(ui.find(id).is_err(), "{gone}");
			}
		}
		click(&mut state, "hold-month");
		assert_eq!((state.view, state.popup), (CalendarView::Month, None));
	}

	#[test]
	fn how_long_they_take_to_open_is_chosen_in_settings() {
		for (pace, wait, opens) in [
			(Pace::Fast, Pace::Fast.hold(Buttons::Wide), true),
			(Pace::Normal, Pace::Fast.hold(Buttons::Wide), false),
			(Pace::Slow, Pace::Normal.hold(Buttons::Wide), false),
			(Pace::Slow, Pace::Slow.hold(Buttons::Wide), true),
		] {
			let mut state = state();
			state.config.mobile.edit(Edit::Pace(Buttons::Wide, pace));
			press(&mut state, TOGGLE, LEFT, &[Step::Hold(wait)]);
			let open = opens.then_some(Popup::HoldMenu(Slot::Middle));
			assert_eq!(state.popup, open, "{pace} after {wait:?}");
		}
	}

	#[test]
	fn sliding_up_picks_the_box_it_is_let_go_over() {
		for (index, page) in [Page::MultiDay, Page::Month, Page::Agenda]
			.into_iter()
			.enumerate()
		{
			let mut state = state();
			press(
				&mut state,
				TOGGLE,
				LEFT,
				&[Step::To(0.0, 14.0), Step::To(10.0, up(index))],
			);
			assert!(is_current(&state, Choice::Open(page)), "{page:?}");
			assert_eq!(state.popup, None);
			// The same after waiting for them.
			let mut state = self::state();
			press(
				&mut state,
				TOGGLE,
				LEFT,
				&[Step::Hold(hold::HOLD), Step::To(-60.0, up(index))],
			);
			assert!(is_current(&state, Choice::Open(page)), "{page:?}");
			assert_eq!(state.popup, None);
		}
	}

	#[test]
	fn sliding_back_or_past_the_boxes_picks_nothing() {
		for end in [(0.0, 0.0), (0.0, up(4)), (190.0, up(1))] {
			let mut state = state();
			let before = (state.screen, state.standalone_tasks);
			let steps = [Step::To(0.0, up(1)), Step::To(end.0, end.1)];
			press(&mut state, TOGGLE, LEFT, &steps);
			let after = (state.screen, state.standalone_tasks);
			assert_eq!((after, state.popup), (before, None), "{end:?}");
		}
	}

	#[test]
	fn leaving_the_button_sideways_is_neither_a_hold_nor_a_tap() {
		let mut state = state();
		let before = (state.screen, state.standalone_tasks);
		let steps = [Step::To(150.0, 0.0), Step::Hold(hold::HOLD)];
		press(&mut state, TOGGLE, LEFT, &steps);
		assert_eq!((state.screen, state.standalone_tasks), before);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn a_right_click_opens_the_boxes_at_once() {
		let mut state = state();
		press(&mut state, TOGGLE, RIGHT, &[]);
		assert_eq!(state.popup, Some(Popup::HoldMenu(Slot::Middle)));
		escape(&mut state);
		assert_eq!(state.popup, None);
		press(&mut state, TOGGLE, RIGHT, &[]);
		// A click on the button, or anywhere beside the boxes, only closes them.
		let before = (state.screen, state.standalone_tasks);
		press(&mut state, TOGGLE, LEFT, &[]);
		assert_eq!((state.screen, state.standalone_tasks), before);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn the_buttons_at_the_sides_have_boxes_once_they_are_given_some() {
		for (slot, id) in [(Slot::Left, "activity-status"), (Slot::Right, "nav-more")] {
			let mut state = state();
			press(&mut state, id, RIGHT, &[]);
			assert_eq!(state.popup, None, "there is nothing to open");
			state.config.mobile.edit(Edit::AddBox(slot));
			let notes = Choice::Open(Page::Notes);
			state.config.mobile.edit(Edit::ChooseBox(slot, 0, notes));
			press(&mut state, id, LEFT, &[Step::Hold(hold::HOLD)]);
			assert_eq!(state.popup, Some(Popup::HoldMenu(slot)));
			assert!(!state.activity.open);
			click(&mut state, "hold-notes");
			assert_eq!((state.screen, state.popup), (Screen::Notes, None));
			let mut state = self::state();
			state.config.mobile.edit(Edit::AddBox(slot));
			state.config.mobile.edit(Edit::ChooseBox(slot, 0, notes));
			press(&mut state, id, LEFT, &[Step::To(0.0, up(0))]);
			assert_eq!((state.screen, state.popup), (Screen::Notes, None));
		}
	}

	#[test]
	fn the_boxes_fit_every_panel_and_clear_the_round_buttons() {
		for (width, height) in [
			(180.0, 260.0),
			(260.0, 500.0),
			(400.0, 700.0),
			(900.0, 700.0),
		] {
			for slot in Slot::ALL {
				let mut state = state();
				state.sidebar.as_mut().unwrap().width = width;
				while state.config.mobile.held(slot).has_room() {
					state.config.mobile.edit(Edit::AddBox(slot));
				}
				state.popup = Some(Popup::HoldMenu(slot));
				let size = Size::new(width + state.screen_margin_width(), height);
				let choices = state.config.mobile.held(slot).choices();
				let mut ui = simulator(&state, size);
				let round = Side::ALL.map(|side| {
					let id = Id::new(quick_menu::id(side));
					ui.find(id).unwrap().bounds()
				});
				let footer = ui.find(Id::new("panel-footer")).unwrap().bounds();
				for choice in choices {
					let id = match choice {
						Choice::Add(action) => action.label(),
						Choice::Open(page) => page.slug(),
					};
					let row = ui.find(Id::from(format!("hold-{id}"))).expect(id).bounds();
					assert!(row.y >= 0.0 && row.x >= footer.x, "{width} {row:?}");
					assert!(row.x + row.width <= footer.x + footer.width);
					for button in round {
						assert!(row.y + row.height <= button.y, "{width} {row:?} {button:?}");
					}
					assert!(height < 400.0 || row.height >= hold::ROW - 0.5);
				}
			}
		}
	}

	#[test]
	fn the_shadow_goes_back_down_the_button_it_rose_in() {
		let started = Instant::now() - (hold::WAIT + (hold::HOLD - hold::WAIT) / 2);
		let press = Press {
			slot: Slot::Left,
			with: LEFT,
			at: Point::ORIGIN,
			started,
			hold: hold::HOLD,
			opened: false,
			slid: false,
			item: None,
		};
		let mut state = MenuState {
			press: Some(press),
			clicked: None,
			hovered: None,
			played: None,
			shadow: None,
			out: Spring::at(0.0),
			last: Some(Slot::Middle),
			ended: false,
		};
		let now = Instant::now();
		let (slot, half) = state.risen(now).unwrap();
		assert_eq!(slot, Slot::Left);
		assert!((half - 0.5).abs() < 0.2, "{half}");
		state.drop_press(now);
		let (slot, falling) = state.risen(now + hold::BACK / 4).unwrap();
		assert_eq!(slot, Slot::Left, "not in the one that was open last");
		assert!(falling < half);
		assert_eq!(state.risen(now + 2 * hold::BACK), None);
		// None of it is left once the boxes are open, nor does a right click have any.
		state.press = Some(Press {
			opened: true,
			..press
		});
		assert_eq!(state.risen(now), None);
	}

	/// Writes the boxes as images to `ZENOSYNE_HOLD_PREVIEW`, to look over.
	#[test]
	fn hold_menu_preview() {
		let Some(folder) = std::env::var_os("ZENOSYNE_HOLD_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		for scheme in ["Light", "Dark"] {
			let theme = crate::theme::Catalog::built_in()
				.resolve(scheme)
				.theme
				.clone();
			for slot in Slot::ALL {
				let mut state = state();
				for page in [Page::Notes, Page::Food, Page::Month] {
					if slot != Slot::Middle
						&& let Some(zenosyne_core::quick_menu::Part::Box(_, index)) =
							state.config.mobile.edit(Edit::AddBox(slot))
					{
						let edit = Edit::ChooseBox(slot, index, Choice::Open(page));
						state.config.mobile.edit(edit);
					}
				}
				state.view = CalendarView::Month;
				state.popup = Some(Popup::HoldMenu(slot));
				let mut ui = simulator(&state, PANEL);
				let name = format!("open-{}-{scheme}", slot.slug());
				let path = std::path::Path::new(&folder).join(name);
				ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
			}
			// Half of the way through a hold: only the button is darker.
			let state = state();
			let mut ui = simulator(&state, PANEL);
			let from = ui.find(Id::new(TOGGLE)).unwrap().bounds().center();
			ui.point_at(from);
			ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(LEFT))]);
			std::thread::sleep(Duration::from_millis(230));
			let path = std::path::Path::new(&folder).join(format!("holding-{scheme}"));
			ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
		}
	}
}

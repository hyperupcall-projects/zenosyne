//! The button in the middle of the footer, and the two rings of circles that
//! fan out of it, as on the phone: press it, slide toward one and let go, or
//! click it and then click one. The inner ring adds something and the outer one
//! opens a page. Where the circles are and which one a slide points at is in
//! [`zenosyne_core::quick_menu`].

use std::time::{Duration, Instant};

use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer};
use iced::widget::canvas::{self, Frame, LineCap, LineJoin, Path, Stroke};
use iced::widget::text;
use iced::{
	Border, Color, Element, Event, Font, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
	mouse, touch,
};
use zenosyne_core::ai_input::Capture;
use zenosyne_core::calendar::colors;
use zenosyne_core::footer;
use zenosyne_core::more_menu::{Item, Shape};
use zenosyne_core::motion::icon::{Icon as Moves, Part};
use zenosyne_core::quick_menu::{self as menu, Page, QuickAction, RING};
use zenosyne_core::theme as look;

use super::controls;
use super::motion::{Spring, playing, transformed};
use crate::app::{Message, NavigationMessage, Popup, Screen, State};

/// The button rises out of the footer, as on the phone.
pub(super) const BUTTON: f32 = 42.0;
/// How far the button is cut out of the bar.
const CUT: f32 = 4.0;
/// The space the footer leaves for the button.
pub(super) const SPACE: f32 = BUTTON + 4.0 * CUT;

const PICTURE: f32 = 26.0;
const NAME: f32 = 12.0;
/// From the picture to the name under it.
const NAME_GAP: f32 = 2.0;
/// On a panel too narrow for the whole fan the circles shrink. Below this
/// share of their size the names go, and only the caption has them.
const NAMES_FROM: f32 = 0.85;
/// The least space between the circles and the panel's edges.
const EDGE: f32 = 4.0;
/// From the outer ring to the caption above it.
const CAPTION_GAP: f32 = 10.0;
const CAPTION_PAD: (f32, f32) = (12.0, 6.0);

/// The size and the share of the way out that a folded circle has.
const FOLDED: f32 = 0.4;
/// How much a circle grows while it is pointed at.
const POINTED: f32 = 1.18;
/// The outer ring sets off a moment after the inner one.
const OUTER_DELAY: Duration = Duration::from_millis(35);

/// The desktop's page for a circle, if it has one.
fn screen(page: Page) -> Option<Screen> {
	match page {
		Page::Habits => Some(Screen::Habits),
		// These record with, or measure, the phone. Their pages are only there.
		Page::Food | Page::ScreenTime | Page::Fitness => None,
	}
}

#[derive(Clone, Copy)]
enum Face {
	Action(QuickAction),
	Page(Page),
}

struct Circle {
	face: Face,
	/// The disc behind the glyph of a kind of item.
	disc: Color,
	/// What it does, unless only the phone can.
	message: Option<NavigationMessage>,
	/// Its page is the one on show.
	current: bool,
}

/// The layer over the page that has the menu in it, for a footer `width`
/// wide. It is always there, so that a slide that opens the menu goes on.
pub(super) fn view<'a>(state: &State, size: Size, width: f32) -> Element<'a, Message> {
	let settings = &state.config.calendar;
	let actions = state.config.mobile.quick_menu.map(|action| Circle {
		face: Face::Action(action),
		disc: match action {
			QuickAction::TimeBlock => settings.time_block_color(),
			QuickAction::Habit => settings.habit_color(),
			_ => colors::DEFAULT_EVENT,
		},
		message: Some(NavigationMessage::QuickAction(action)),
		current: false,
	});
	let pages = Page::ALL.map(|page| Circle {
		face: Face::Page(page),
		disc: Color::TRANSPARENT,
		message: screen(page).map(NavigationMessage::ScreenSelected),
		current: screen(page) == Some(state.screen),
	});
	let circles: Vec<_> = actions.into_iter().chain(pages).collect();

	let bold = Font {
		weight: iced::font::Weight::Semibold,
		..Font::DEFAULT
	};
	let scale = fit(size, width);
	let named = scale >= NAMES_FROM;
	let mut texts: Vec<Element<'a, Message>> = Vec::with_capacity(2 * circles.len() + 1);
	for circle in &circles {
		let name = match circle.face {
			Face::Action(action) => action.name(),
			Face::Page(page) => page.name(),
		};
		texts.push(
			text(if named { name } else { "" })
				.size(NAME)
				.font(bold)
				.line_height(1.1)
				.wrapping(text::Wrapping::None)
				.into(),
		);
	}
	for circle in &circles {
		let label = match circle.face {
			Face::Action(action) => action.label().to_owned(),
			Face::Page(page) if circle.message.is_none() => {
				format!("{} is only on the phone", page.label())
			}
			Face::Page(page) => page.label().to_owned(),
		};
		texts.push(text(label).size(14).font(bold).center().into());
	}
	texts.push(text(footer::QUICK_TIP).size(12).into());

	Element::new(QuickMenu {
		open: state.popup == Some(Popup::QuickMenu),
		width,
		scale,
		named,
		circles,
		texts,
	})
}

/// The share of its full size the fan has room for.
fn fit(size: Size, width: f32) -> f32 {
	let (mut across, mut up) = (0.0_f32, 0.0_f32);
	for (x, y) in menu::spots().map(menu::Spot::middle) {
		across = across.max(x.abs() + menu::CIRCLE / 2.0);
		up = up.max(y + menu::CIRCLE / 2.0);
	}
	let caption = 40.0;
	((width / 2.0 - EDGE) / across)
		.min((size.height - BUTTON / 2.0 - caption) / up)
		.clamp(0.3, 1.0)
}

struct QuickMenu<'a> {
	open: bool,
	width: f32,
	scale: f32,
	named: bool,
	circles: Vec<Circle>,
	/// Each circle's name, then each one's caption, then the button's.
	texts: Vec<Element<'a, Message>>,
}

/// A press of the button that has not been let go of.
#[derive(Clone, Copy)]
struct Press {
	at: Point,
	was_open: bool,
	slid: bool,
	circle: Option<usize>,
}

struct MenuState {
	press: Option<Press>,
	/// The circle a click began on.
	clicked: Option<usize>,
	/// The circle under the pointer.
	hovered: Option<usize>,
	/// The circle whose picture was last set moving, and when.
	played: Option<(usize, Instant)>,
	/// How far out each ring is.
	fan: [Spring; 2],
	sizes: [Spring; 2 * RING],
	button: Spring,
}

impl MenuState {
	fn pointed(&self) -> Option<usize> {
		self.press.map_or(self.hovered, |press| press.circle)
	}
}

impl QuickMenu<'_> {
	fn center(&self, bounds: Rectangle) -> Point {
		Point::new(
			bounds.x + self.width / 2.0,
			bounds.y + bounds.height - BUTTON / 2.0,
		)
	}

	/// The circle at `index` as it rests, about the button's middle.
	fn circle(&self, index: usize) -> Rectangle {
		let (x, y) = menu::spots()[index].middle();
		around(
			Point::new(x * self.scale, -y * self.scale),
			menu::CIRCLE * self.scale,
		)
	}

	fn under(&self, bounds: Rectangle, point: Point) -> Option<usize> {
		let at = point - self.center(bounds);
		(0..self.circles.len()).find(|&index| {
			let circle = self.circle(index);
			let center = circle.center();
			(at.x - center.x).hypot(at.y - center.y) <= circle.width / 2.0
		})
	}

	fn over_button(&self, bounds: Rectangle, point: Point) -> bool {
		let center = self.center(bounds);
		(point.x - center.x).hypot(point.y - center.y) <= BUTTON / 2.0
	}

	/// Follows a slide that has reached `point`.
	fn slide(&self, bounds: Rectangle, press: &mut Press, point: Point) {
		let gone = (point - press.at) * (1.0 / self.scale);
		let aimed = menu::aim(gone.x, -gone.y, press.circle);
		press.slid |= gone.x.hypot(gone.y) >= menu::PICK;
		press.circle = if press.slid {
			self.under(bounds, point).or(aimed)
		} else {
			None
		};
	}

	fn choose(&self, circle: Option<usize>, shell: &mut Shell<'_, Message>) -> bool {
		let message = circle.and_then(|index| self.circles[index].message.clone());
		let chosen = message.is_some();
		if let Some(message) = message {
			shell.publish(Message::Navigation(message));
		}
		chosen
	}

	/// Starts whatever should be moving, and says whether something is.
	fn animate(&self, state: &mut MenuState, over_button: bool, now: Instant) -> bool {
		let out = f32::from(u8::from(self.open));
		let pointed = state.pointed();
		let size = |index| {
			if !self.open || pointed != Some(index) || self.circles[index].message.is_none() {
				1.0
			} else if state.clicked == Some(index) {
				look_press(menu::CIRCLE)
			} else {
				POINTED
			}
		};
		let sizes: [f32; 2 * RING] = std::array::from_fn(size);
		let held = state.press.is_some() && over_button;
		let button = if held { look_press(BUTTON) } else { 1.0 };
		if !crate::motion::enabled() {
			state.fan = [Spring::at(out); 2];
			state.sizes = sizes.map(Spring::at);
			state.button = Spring::at(button);
			return false;
		}
		let delay = if self.open {
			OUTER_DELAY
		} else {
			Duration::ZERO
		};
		state.fan[0].go(out, now);
		state.fan[1].go(out, now + delay);
		for (spring, size) in state.sizes.iter_mut().zip(sizes) {
			spring.go(size, now);
		}
		state.button.go(button, now);
		let played = state.played.map(|(_, at)| at);
		state
			.fan
			.iter()
			.chain(&state.sizes)
			.chain([&state.button])
			.any(|spring| spring.moving(now))
			|| playing(played, now).is_some()
	}
}

fn look_press(width: f32) -> f32 {
	zenosyne_core::motion::press_scale(width)
}

fn around(center: Point, size: f32) -> Rectangle {
	Rectangle::new(
		Point::new(center.x - size / 2.0, center.y - size / 2.0),
		Size::new(size, size),
	)
}

fn fill_circle(
	renderer: &mut Renderer,
	center: Point,
	size: f32,
	quad: renderer::Quad,
	ink: Color,
) {
	renderer.fill_quad(
		renderer::Quad {
			bounds: around(center, size),
			border: quad.border.rounded(size / 2.0),
			..quad
		},
		ink,
	);
}

/// A caption's card, behind its words at `text`.
fn fill_card(renderer: &mut Renderer, theme: &Theme, text: Rectangle, radius: f32) {
	let (x, y) = CAPTION_PAD;
	renderer.fill_quad(
		renderer::Quad {
			bounds: Rectangle {
				x: text.x - x,
				y: text.y - y,
				width: text.width + 2.0 * x,
				height: text.height + 2.0 * y,
			},
			border: Border {
				color: controls::edge_color(theme),
				width: 1.0,
				radius: radius.into(),
			},
			shadow: menu_shadow(theme),
			..Default::default()
		},
		controls::card_color(theme).color,
	);
}

fn menu_shadow(theme: &Theme) -> iced::Shadow {
	controls::shadow(theme, look::MENU.alpha, look::MENU.y, look::MENU.blur)
}

impl Widget<Message, Theme, Renderer> for QuickMenu<'_> {
	fn tag(&self) -> tree::Tag {
		tree::Tag::of::<MenuState>()
	}

	fn state(&self) -> tree::State {
		let out = f32::from(u8::from(self.open));
		tree::State::new(MenuState {
			press: None,
			clicked: None,
			hovered: None,
			played: None,
			fan: [Spring::at(out); 2],
			sizes: [Spring::at(1.0); 2 * RING],
			button: Spring::at(1.0),
		})
	}

	fn children(&self) -> Vec<Tree> {
		self.texts.iter().map(Tree::new).collect()
	}

	fn diff(&self, tree: &mut Tree) {
		tree.diff_children(&self.texts);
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
		let button = self.center(bounds);
		let count = self.circles.len();
		let widest = (self.width - 2.0 * (CAPTION_PAD.0 + EDGE)).max(1.0);
		let limits = layout::Limits::new(Size::ZERO, Size::new(widest, size.height));
		let reach = (menu::REACH[1] + menu::CIRCLE / 2.0) * self.scale;
		let nodes = self
			.texts
			.iter_mut()
			.zip(&mut tree.children)
			.map(|(text, tree)| text.as_widget_mut().layout(tree, renderer, &limits))
			.collect::<Vec<_>>();
		let nodes = nodes
			.into_iter()
			.enumerate()
			.map(|(index, node)| {
				let text = node.size();
				let above = |distance: f32| {
					Point::new(
						button.x - text.width / 2.0,
						(button.y - distance - text.height - CAPTION_PAD.1).max(CAPTION_PAD.1),
					)
				};
				let at = if index < count {
					let (x, y) = menu::spots()[index].middle();
					let center = button + Vector::new(x, -y) * self.scale;
					// The picture and the name stand in the middle together.
					let below = (PICTURE + NAME_GAP) * self.scale;
					let top = center.y - (below + text.height) / 2.0 + below;
					Point::new(center.x - text.width / 2.0, top)
				} else if index < 2 * count {
					above(reach + CAPTION_GAP)
				} else {
					above(BUTTON / 2.0 + CUT + 2.0)
				};
				node.move_to(at)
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
		let button = self.center(layout.bounds());
		operation.container(Some(&Id::new("quick-menu")), around(button, BUTTON));
		if !self.open {
			return;
		}
		let count = self.circles.len();
		let pointed = tree.state.downcast_ref::<MenuState>().pointed();
		for (index, circle) in self.circles.iter().enumerate() {
			let id = match circle.face {
				Face::Action(action) => action.label(),
				Face::Page(page) => page.item().slug(),
			};
			let bounds = self.circle(index) + Vector::new(button.x, button.y);
			operation.container(Some(&Id::new(id)), bounds);
		}
		operation.traverse(&mut |operation| {
			let texts = self.texts.iter_mut().zip(&mut tree.children);
			for (index, ((text, tree), layout)) in texts.zip(layout.children()).enumerate() {
				if index < count || pointed.is_some_and(|pointed| index == count + pointed) {
					text.as_widget_mut()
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
		let over_button = point.is_some_and(|point| self.over_button(bounds, point));
		let before = state.pointed();
		let open = |open| Message::Navigation(NavigationMessage::QuickMenu(open));
		match event {
			Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
			| Event::Touch(touch::Event::FingerPressed { .. })
				if state.press.is_none() =>
			{
				if let Some(at) = point.filter(|_| over_button) {
					state.press = Some(Press {
						at,
						was_open: self.open,
						slid: false,
						circle: None,
					});
					if !self.open {
						shell.publish(open(true));
					}
					shell.capture_event();
				} else if self.open {
					state.clicked = point.and_then(|point| self.under(bounds, point));
					state.hovered = state.clicked;
					if state.clicked.is_none() {
						shell.publish(open(false));
					}
					shell.capture_event();
				}
			}
			Event::Mouse(mouse::Event::CursorMoved { .. })
			| Event::Touch(touch::Event::FingerMoved { .. }) => {
				if let (Some(press), Some(point)) = (&mut state.press, point) {
					self.slide(bounds, press, point);
					shell.capture_event();
				}
				state.hovered = point
					.filter(|_| self.open)
					.and_then(|point| self.under(bounds, point));
			}
			Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
			| Event::Touch(touch::Event::FingerLifted { .. }) => {
				if let Some(press) = state.press.take() {
					state.hovered = None;
					if !self.choose(press.circle, shell) && (press.slid || press.was_open) {
						shell.publish(open(false));
					}
					shell.capture_event();
				} else if let Some(clicked) = state.clicked.take() {
					if point.and_then(|point| self.under(bounds, point)) == Some(clicked) {
						self.choose(Some(clicked), shell);
					}
					shell.capture_event();
				}
			}
			Event::Touch(touch::Event::FingerLost { .. }) => {
				if state.press.take().is_some() {
					shell.publish(open(false));
				}
				state.clicked = None;
			}
			// Nothing under an open menu answers.
			Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
				if self.open =>
			{
				shell.capture_event();
			}
			_ => {}
		}
		let now = Instant::now();
		if !self.open {
			state.hovered = None;
			state.clicked = None;
		}
		let pointed = state.pointed();
		if pointed != before {
			state.played = pointed.map(|index| (index, now)).or(state.played);
			shell.request_redraw();
		}
		if matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. })) && !self.open {
			// The button's caption comes and goes with the pointer.
			shell.request_redraw();
		}
		if self.animate(state, over_button, now) {
			shell.request_redraw();
		}
	}

	fn mouse_interaction(
		&self,
		_tree: &Tree,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		_viewport: &Rectangle,
		_renderer: &Renderer,
	) -> mouse::Interaction {
		let bounds = layout.bounds();
		let Some(point) = cursor.position() else {
			return mouse::Interaction::None;
		};
		if self.over_button(bounds, point) {
			return mouse::Interaction::Pointer;
		}
		if !self.open {
			return mouse::Interaction::None;
		}
		match self.under(bounds, point) {
			Some(index) if self.circles[index].message.is_some() => mouse::Interaction::Pointer,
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
		let bounds = layout.bounds();
		let Some(clip) = bounds.intersection(viewport) else {
			return;
		};
		let now = Instant::now();
		let palette = theme.extended_palette();
		let card = controls::card_color(theme);
		let accent = palette.primary.base;
		let button = self.center(bounds);
		let origin = Vector::new(button.x, button.y);
		let texts: Vec<_> = layout.children().collect();
		let write = |renderer: &mut Renderer, index: usize, text_color: Color| {
			self.texts[index].as_widget().draw(
				&tree.children[index],
				renderer,
				theme,
				&renderer::Style { text_color },
				texts[index],
				cursor,
				viewport,
			);
		};
		let count = self.circles.len();
		let fan = state.fan.map(|ring| ring.value(now));
		let pointed = state.pointed().filter(|_| self.open);

		if self.open || fan[0] > 0.0 {
			renderer.fill_quad(
				renderer::Quad {
					bounds: clip,
					..Default::default()
				},
				look::SCRIM.scale_alpha(fan[0].clamp(0.0, 1.0)),
			);
			// The outer ring comes out from behind the inner one.
			for ring in [1, 0] {
				let out = FOLDED + (1.0 - FOLDED) * fan[ring];
				let place = |index: usize| {
					let rest = self.circle(index) + origin;
					let center = button + (rest.center() - button) * out;
					(rest, center, out * state.sizes[index].value(now))
				};
				let indices = ring * RING..(ring + 1) * RING;
				renderer.with_layer(clip, |renderer| {
					for index in indices.clone() {
						let circle = &self.circles[index];
						let (rest, center, scale) = place(index);
						let lit = pointed == Some(index) && circle.message.is_some();
						let (fill, ink) = if lit {
							(accent.color, accent.text)
						} else {
							(card.color, card.text)
						};
						let border = if lit || circle.current {
							Border::default().width(2.0).color(accent.color)
						} else {
							Border::default()
								.width(1.0)
								.color(controls::edge_color(theme))
						};
						let quad = renderer::Quad {
							border,
							shadow: menu_shadow(theme),
							..Default::default()
						};
						fill_circle(renderer, center, rest.width * scale, quad, fill);
						let played = state
							.played
							.filter(|(played, _)| *played == index)
							.and_then(|(_, at)| playing(Some(at), now));
						let name = texts[index].bounds();
						transformed(renderer, rest, scale, center - rest.center(), |renderer| {
							let picture = PICTURE * self.scale;
							let top = if self.named {
								name.y - NAME_GAP * self.scale - picture
							} else {
								rest.center_y() - picture / 2.0
							};
							let at = Vector::new(rest.center_x() - picture / 2.0, top);
							let mut frame = picture_frame(renderer, picture);
							circle.paint(&mut frame, picture, palette.is_dark, played);
							let geometry = frame.into_geometry();
							renderer.with_translation(at, |renderer| {
								renderer.draw_geometry(geometry);
							});
							write(renderer, index, ink);
						});
					}
				});
				renderer.with_layer(clip, |renderer| {
					for index in indices {
						if self.circles[index].message.is_none() {
							let (rest, center, scale) = place(index);
							let veil = card.color.scale_alpha(0.5);
							let size = rest.width * scale - 2.0;
							fill_circle(renderer, center, size, renderer::Quad::default(), veil);
						}
					}
				});
			}
		}

		renderer.with_layer(clip, |renderer| {
			let scale = state.button.value(now);
			let plain = renderer::Quad::default();
			fill_circle(renderer, button, BUTTON + 2.0 * CUT, plain, card.color);
			let over = cursor
				.position()
				.is_some_and(|point| self.over_button(bounds, point));
			let color = if self.open || over {
				palette.primary.strong
			} else {
				accent
			};
			fill_circle(renderer, button, BUTTON * scale, plain, color.color);
			let picture = PICTURE;
			let area = around(button, picture);
			let mut frame = picture_frame(renderer, picture);
			paint_plus(&mut frame, picture / 24.0, color.text);
			let geometry = frame.into_geometry();
			transformed(renderer, area, scale, Vector::ZERO, |renderer| {
				renderer.with_translation(Vector::new(area.x, area.y), |renderer| {
					renderer.draw_geometry(geometry);
				});
			});
			let caption = match pointed {
				Some(index) => Some((count + index, 16.0)),
				None if over && !self.open => Some((2 * count, controls::RADIUS_CONTROL)),
				None => None,
			};
			if let Some((index, radius)) = caption {
				fill_card(renderer, theme, texts[index].bounds(), radius);
				write(renderer, index, card.text);
			}
		});
	}
}

/// A frame for a picture this size, with room for it to move about in.
fn picture_frame(renderer: &Renderer, size: f32) -> Frame {
	let bounds = Rectangle::with_size(Size::new(size, size));
	Frame::with_bounds(renderer, bounds.expand(size / 4.0))
}

fn line(color: Color, width: f32) -> Stroke<'static> {
	Stroke {
		style: canvas::Style::Solid(color),
		width,
		line_cap: LineCap::Round,
		line_join: LineJoin::Round,
		..Default::default()
	}
}

/// A plus under four dots, fanned as the circles are over the button.
fn paint_plus(frame: &mut Frame, scale: f32, ink: Color) {
	let point = |x: f32, y: f32| Point::new(x * scale, y * scale);
	for (from, to) in [((12.0, 10.5), (12.0, 20.5)), ((7.0, 15.5), (17.0, 15.5))] {
		let path = Path::line(point(from.0, from.1), point(to.0, to.1));
		frame.stroke(&path, line(ink, 2.6 * scale));
	}
	for (x, y) in [(1.9, 11.3), (7.8, 5.3), (16.2, 5.3), (22.1, 11.3)] {
		frame.fill(&Path::circle(point(x, y), 1.7 * scale), ink);
	}
}

impl Circle {
	/// Its picture, `played` of the way through its movement.
	fn paint(&self, frame: &mut Frame, size: f32, dark: bool, played: Option<f32>) {
		let scale = size / 24.0;
		let picture = match self.face {
			Face::Page(page) => {
				let moves = Moves::Page(page);
				let part = |index| played.map_or(Part::REST, |t| moves.part(index, t));
				return super::paint_layers(frame, scale, page.picture()(dark), part);
			}
			Face::Action(action) => match action {
				QuickAction::Event => return self.paint_kind(frame, scale, EVENT),
				QuickAction::TimeBlock => return self.paint_kind(frame, scale, TIME_BLOCK),
				QuickAction::Habit => {
					return self.paint_kind(frame, scale, Item::Habits.picture());
				}
				_ => match action.capture() {
					Capture::Manual => return super::paint_hand(frame, scale, dark),
					Capture::Voice => footer::voice,
					Capture::Text => footer::paste_text,
					Capture::Picture => footer::camera,
					Capture::Upload => footer::upload,
				},
			},
		};
		super::paint_layers(frame, scale, picture(dark), |_| Part::REST);
	}

	/// A kind of item: its glyph on a disc in its color.
	fn paint_kind(&self, frame: &mut Frame, scale: f32, glyph: &[Shape]) {
		/// The glyph's share of the disc.
		const INSET: f32 = 24.0 / 36.0;
		let middle = Point::new(12.0 * scale, 12.0 * scale);
		frame.fill(&Path::circle(middle, 12.0 * scale), self.disc);
		let ink = line(colors::on_color(self.disc), 2.0 * scale * INSET);
		frame.with_save(|frame| {
			frame.translate(Vector::new(middle.x, middle.y) * (1.0 - INSET));
			for shape in glyph {
				frame.stroke(&super::more_menu::path(*shape, scale * INSET), ink);
			}
		});
	}
}

/// A calendar page.
const EVENT: &[Shape] = &[
	Shape::RoundedRect {
		x: 4.0,
		y: 5.0,
		width: 16.0,
		height: 15.5,
		radius: 2.0,
	},
	Shape::Lines(&[(4.0, 10.0), (20.0, 10.0)]),
	Shape::Lines(&[(8.0, 2.5), (8.0, 5.0)]),
	Shape::Lines(&[(16.0, 2.5), (16.0, 5.0)]),
];

/// A clock.
const TIME_BLOCK: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Lines(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]),
];

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::{Sidebar, update};
	use crate::calendar::DraftKind;
	use iced_test::Simulator;

	fn state() -> State {
		let mut state = State::blank();
		state.sidebar = Some(Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		state
	}

	fn simulator(state: &State, width: f32) -> Simulator<'_, Message> {
		Simulator::with_size(
			iced::Settings::default(),
			Size::new(width, 700.0),
			crate::ui::view(state),
		)
	}

	fn apply(state: &mut State, messages: Vec<Message>) {
		for message in messages {
			let _ = update(state, message);
		}
	}

	fn click(state: &mut State, id: &'static str) {
		let mut ui = simulator(state, 400.0);
		ui.click(Id::new(id)).unwrap();
		let messages = ui.into_messages().collect();
		apply(state, messages);
	}

	/// Presses the button, slides to the circle at `index` and lets go.
	fn slide(state: &mut State, index: usize) {
		let messages = {
			let mut ui = simulator(state, 400.0);
			let button = ui.find(Id::new("quick-menu")).unwrap().bounds().center();
			let (x, y) = menu::spots()[index].middle();
			let press = |event| Event::Mouse(event);
			ui.point_at(button);
			ui.simulate([press(mouse::Event::ButtonPressed(mouse::Button::Left))]);
			let position = Point::new(button.x + x, button.y - y);
			ui.point_at(position);
			ui.simulate([
				press(mouse::Event::CursorMoved { position }),
				press(mouse::Event::ButtonReleased(mouse::Button::Left)),
			]);
			ui.into_messages().collect()
		};
		apply(state, messages);
	}

	#[test]
	fn the_button_stands_between_logs_and_an_add_button_as_wide() {
		for width in [180.0, 260.0, 400.0, 900.0] {
			let mut state = state();
			state.sidebar.as_mut().unwrap().width = width;
			let mut ui = simulator(&state, width + state.screen_margin_width());
			let mut bounds = |id| ui.find(Id::new(id)).unwrap().bounds();
			let (footer, logs) = (bounds("panel-footer"), bounds("activity-status"));
			let (button, add) = (bounds("quick-menu"), bounds("panel-add-task"));
			assert!((logs.width - add.width).abs() < 1.5, "{logs:?} {add:?}");
			assert!((logs.x - footer.x).abs() < 1.0);
			assert!((add.x + add.width - footer.x - footer.width).abs() < 1.5);
			assert!((button.center_x() - footer.center_x()).abs() < 1.0);
			assert!(logs.x + logs.width <= button.x && button.x + button.width <= add.x);
			assert!((button.y + button.height - footer.y - footer.height).abs() < 1.5);
		}
	}

	#[test]
	fn a_click_opens_both_rings_and_a_second_one_or_escape_closes_them() {
		let mut state = state();
		assert!(simulator(&state, 400.0).find("Habits").is_err());
		click(&mut state, "quick-menu");
		assert_eq!(state.popup, Some(Popup::QuickMenu));
		{
			let mut ui = simulator(&state, 400.0);
			for name in [
				"Voice", "Picture", "Text", "Upload", "Habits", "Food", "Screen", "Fitness",
			] {
				assert!(ui.find(name).is_ok(), "{name}");
			}
		}
		click(&mut state, "quick-menu");
		assert_eq!(state.popup, None);
		click(&mut state, "quick-menu");
		let escape = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
		let message = crate::app::key_message(&state, escape, Default::default()).unwrap();
		apply(&mut state, vec![message]);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn a_slide_or_two_clicks_open_habits() {
		let mut sliding = state();
		slide(&mut sliding, RING);
		assert_eq!((sliding.screen, sliding.popup), (Screen::Habits, None));
		let mut clicking = state();
		click(&mut clicking, "quick-menu");
		click(&mut clicking, "habits");
		assert_eq!((clicking.screen, clicking.popup), (Screen::Habits, None));
	}

	#[test]
	fn pages_only_the_phone_has_do_nothing() {
		for index in RING + 1..2 * RING {
			let mut state = state();
			let screen = state.screen;
			slide(&mut state, index);
			assert_eq!((state.screen, state.popup), (screen, None));
			assert!(state.inbox.draft.is_none());
		}
		let mut state = state();
		click(&mut state, "quick-menu");
		click(&mut state, "food");
		assert_eq!(state.popup, Some(Popup::QuickMenu), "it stays to be read");
	}

	#[test]
	fn each_inner_circle_opens_the_form_its_way() {
		// Picture and Upload would open a camera and a file picker.
		for (action, kind) in [
			(QuickAction::Manual, None),
			(QuickAction::Text, None),
			(QuickAction::Event, Some(DraftKind::Event)),
			(QuickAction::TimeBlock, Some(DraftKind::TimeBlock)),
			(QuickAction::Habit, Some(DraftKind::Habit)),
		] {
			let mut state = state();
			state.config.mobile.set_quick_action(1, action);
			slide(&mut state, 1);
			let draft = state.inbox.draft.as_ref().expect("the form opens");
			assert_eq!((draft.kind, draft.capture), (kind, action.capture()));
			assert_eq!(state.popup, None);
		}
	}

	#[test]
	fn a_slide_back_to_the_button_or_a_click_beside_the_circles_closes_it() {
		let mut state = state();
		click(&mut state, "quick-menu");
		let messages = {
			let mut ui = simulator(&state, 400.0);
			ui.point_at(Point::new(30.0, 200.0));
			ui.simulate(iced_test::simulator::click());
			ui.into_messages().collect()
		};
		apply(&mut state, messages);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn the_fan_fits_a_narrow_panel() {
		for width in [180.0, 240.0, 320.0, 400.0] {
			let scale = fit(Size::new(width, 700.0), width);
			for spot in menu::spots() {
				let (x, _) = spot.middle();
				let reach = (x.abs() + menu::CIRCLE / 2.0) * scale;
				assert!(reach <= width / 2.0, "{width}: {reach}");
			}
		}
	}

	/// Writes the open menu as images to `ZENOSYNE_QUICK_PREVIEW`, to look over.
	#[test]
	fn quick_menu_preview() {
		let Some(folder) = std::env::var_os("ZENOSYNE_QUICK_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		for (name, width, open) in [
			("closed", 400.0, false),
			("open", 400.0, true),
			("narrow", 220.0, true),
		] {
			for scheme in ["Light", "Dark"] {
				let mut state = state();
				state.sidebar.as_mut().unwrap().width = width;
				state.config.appearance.theme = scheme.into();
				state.popup = open.then_some(Popup::QuickMenu);
				let theme = crate::theme::Catalog::built_in()
					.resolve(scheme)
					.theme
					.clone();
				let mut ui = simulator(&state, width + state.screen_margin_width());
				if open {
					let id = if name == "open" { "habits" } else { "fitness" };
					let position = ui.find(Id::new(id)).unwrap().bounds().center();
					ui.point_at(position);
					ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
					// Until it has sprung to its size and its picture is still.
					std::thread::sleep(zenosyne_core::motion::ICON);
				}
				let path = std::path::Path::new(&folder).join(format!("desk-{name}-{scheme}"));
				ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
			}
		}
	}
}

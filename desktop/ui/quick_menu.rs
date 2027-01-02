//! The two buttons in the footer, either side of its middle, and the rungs of
//! circles that fan out of each, as on the phone: press one, slide toward a circle
//! and let go, or click it and then click a circle. A circle adds something, or
//! opens a page or a view of the calendar, as Settings chooses. Where the circles
//! are and which one a slide points at is in [`zenosyne_core::quick_menu`].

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
use zenosyne_core::motion::icon::Part;
use zenosyne_core::quick_menu::{self as menu, Choice, Page, QuickAction, Side, Spot};
use zenosyne_core::theme as look;

use super::controls;
use super::motion::{Spring, playing, transformed};
use crate::app::{CalendarView, Message, NavigationMessage, Popup, Screen, State};

/// How wide a button is where there is room. It rises out of the footer, as on
/// the phone.
const BUTTON: f32 = menu::BUTTON;
/// The least it is on a narrow panel, which has to fit two of them.
const SMALLEST: f32 = 26.0;
/// The least that is left between the two for the switch in the middle.
const MIDDLE: f32 = 26.0;
/// How far a button is cut out of the bar.
const CUT: f32 = 4.0;

/// How wide each button is in a footer `width` wide.
fn button_size(width: f32) -> f32 {
	(width / 3.0 - MIDDLE - 2.0 * CUT).clamp(SMALLEST, BUTTON)
}

/// The space a footer `width` wide leaves for each button.
pub(super) fn space(width: f32) -> f32 {
	button_size(width) + 2.0 * CUT
}

const PICTURE: f32 = 26.0;
const NAME: f32 = 11.5;
/// From the picture to the name under it.
const NAME_GAP: f32 = 2.0;
/// On a panel too narrow for the whole fan the circles shrink. Below this
/// share of their size the names go, and only the caption has them.
const NAMES_FROM: f32 = 0.85;
/// The least space between the circles and the panel's edges.
const EDGE: f32 = 4.0;
/// From the outer rung to the caption above it.
const CAPTION_GAP: f32 = 10.0;
const CAPTION_PAD: (f32, f32) = (12.0, 6.0);

/// The size and the share of the way out that a folded circle has.
const FOLDED: f32 = 0.4;
/// How much a circle grows while it is pointed at.
const POINTED: f32 = 1.18;
/// Each rung sets off a moment after the one inside it.
const DELAY: Duration = Duration::from_millis(35);
/// The same hold duration as in the phone's `quick_menu.js`.
const HOLD: Duration = Duration::from_millis(400);

/// What a circle or a wide button does, unless only the phone can.
pub(super) fn message(choice: Choice) -> Option<NavigationMessage> {
	match choice {
		Choice::Add(action) => Some(NavigationMessage::QuickAction(action)),
		Choice::Open(page) => page
			.on_desktop()
			.then_some(NavigationMessage::QuickPage(page)),
	}
}

/// What it says when it is pointed at.
pub(super) fn caption(choice: Choice) -> String {
	match message(choice) {
		Some(_) => choice.label().to_owned(),
		None => format!("{choice} is only on the phone"),
	}
}

/// Whether what it opens is the page or the view of the calendar on show.
pub(super) fn is_current(state: &State, choice: Choice) -> bool {
	matches!(choice, Choice::Open(page) if showing(state, page))
}

/// Whether a page or a view of the calendar is the one on show.
fn showing(state: &State, page: Page) -> bool {
	let screen = match page {
		Page::MultiDay => return state.view == CalendarView::Day && super::plan_active(state),
		Page::Month => return state.view == CalendarView::Month,
		Page::Week => return state.view == CalendarView::Week,
		Page::TwoWeeks => return state.view == CalendarView::TwoWeek,
		Page::Agenda => return state.view == CalendarView::Schedule,
		Page::Tasks => {
			let current = state.current_agenda_or_tasks();
			return current.is_some_and(Screen::is_task_list);
		}
		Page::Timeline => Screen::Calendar,
		Page::Life => Screen::Life,
		Page::Notes => Screen::Notes,
		Page::People => Screen::People,
		Page::Me => Screen::Me,
		Page::Habits => Screen::Habits,
		Page::Strength => Screen::Strength,
		Page::Flow => Screen::Flow,
		Page::Routines => Screen::Routines,
		Page::Notepad => Screen::Notepad,
		Page::BrainDump => Screen::BrainDump,
		Page::Dashboards => Screen::Dashboards,
		Page::Measurements => Screen::Measurements,
		Page::Travel => Screen::Travel,
		Page::Settings => Screen::Settings,
		Page::About => Screen::About,
		// These open over the page, or lead away from it.
		Page::Toggle
		| Page::Timer
		| Page::Clock
		| Page::Alarms
		| Page::More
		| Page::AllApps
		| Page::OtherApps
		| Page::Logs => {
			return false;
		}
		Page::Food | Page::ScreenTime | Page::Fitness => return false,
	};
	!state.range_view_active() && state.screen == screen
}

/// The picture that leads to `page` from the menus, `size` square.
pub(super) fn picture<'a>(page: Page, size: f32) -> Element<'a, Message> {
	let face = Face {
		choice: Choice::Open(page),
		disc: colors::DEFAULT_EVENT,
		pressed: None,
	};
	iced::widget::canvas(face).width(size).height(size).into()
}

struct Circle {
	face: Face,
	/// What it does, unless only the phone can.
	message: Option<NavigationMessage>,
	/// Its page is the one on show.
	current: bool,
}

pub(super) const BOLD: Font = Font {
	weight: iced::font::Weight::Semibold,
	..Font::DEFAULT
};

/// The layer over the page that has both menus in it, for a footer `width` wide.
/// It is always there, so that a slide that opens a menu goes on.
pub(super) fn view<'a>(state: &State, size: Size, width: f32) -> Element<'a, Message> {
	Element::new(QuickMenus {
		menus: Side::ALL.map(|side| Element::new(quick_menu(state, side, size, width))),
		open: Side::ALL.map(|side| state.popup == Some(Popup::QuickMenu(side))),
	})
}

fn quick_menu<'a>(state: &State, side: Side, size: Size, width: f32) -> QuickMenu<'a> {
	let fan = state.config.mobile.fan(side);
	let circles: Vec<_> = fan
		.choices()
		.map(|choice| Circle {
			face: Face::of(choice, &state.config.calendar),
			message: message(choice),
			current: is_current(state, choice),
		})
		.collect();
	let counts = fan.counts();
	let spots = menu::spots(side, &counts);
	let scale = fit(&spots, side, size, width);
	let named = scale >= NAMES_FROM;
	let mut texts: Vec<Element<'a, Message>> = Vec::with_capacity(2 * circles.len() + 1);
	for circle in &circles {
		let name = circle.face.choice.name();
		texts.push(
			text(if named { name } else { "" })
				.size(NAME)
				.font(BOLD)
				.line_height(1.1)
				.wrapping(text::Wrapping::None)
				.into(),
		);
	}
	for circle in &circles {
		let label = caption(circle.face.choice);
		texts.push(text(label).size(14).font(BOLD).center().into());
	}
	texts.push(text(side.label()).size(12).into());

	QuickMenu {
		side,
		open: state.popup == Some(Popup::QuickMenu(side)),
		hold: state.config.mobile.hold(menu::Buttons::Round),
		width,
		button: button_size(width),
		scale,
		named,
		counts,
		spots,
		circles,
		texts,
	}
}

/// The share of its full size a side's fan has room for.
fn fit(spots: &[Spot], side: Side, size: Size, width: f32) -> f32 {
	let radius = menu::CIRCLE / 2.0;
	let center = width * side.across();
	let caption = 40.0;
	let height = size.height - menu::SOURCE - caption;
	spots
		.iter()
		.map(|spot| {
			let (x, y) = spot.middle();
			let left = (center - EDGE) / (radius - x).max(1.0);
			let right = (width - center - EDGE) / (radius + x).max(1.0);
			left.min(right).min(height / (y + radius))
		})
		.fold(1.0, f32::min)
		.max(0.3)
}

/// Both menus. The open one is drawn over the other, and hears of everything
/// first.
struct QuickMenus<'a> {
	menus: [Element<'a, Message>; 2],
	open: [bool; 2],
}

impl QuickMenus<'_> {
	/// The one underneath, then the one on top: that is the open one, or else one
	/// that is still folding up.
	fn order(&self, tree: &Tree) -> [usize; 2] {
		let now = Instant::now();
		let out = |index: usize| {
			let state = tree.children[index].state.downcast_ref::<MenuState>();
			(self.open[index], state.out(0, now) > 0.0)
		};
		if out(0) > out(1) { [1, 0] } else { [0, 1] }
	}
}

impl Widget<Message, Theme, Renderer> for QuickMenus<'_> {
	fn children(&self) -> Vec<Tree> {
		self.menus.iter().map(Tree::new).collect()
	}

	fn diff(&self, tree: &mut Tree) {
		tree.diff_children(&self.menus);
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
		let nodes = self
			.menus
			.iter_mut()
			.zip(&mut tree.children)
			.map(|(menu, tree)| menu.as_widget_mut().layout(tree, renderer, limits))
			.collect();
		layout::Node::with_children(limits.max(), nodes)
	}

	fn operate(
		&mut self,
		tree: &mut Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn Operation,
	) {
		let menus = self.menus.iter_mut().zip(&mut tree.children);
		for ((menu, tree), layout) in menus.zip(layout.children()) {
			menu.as_widget_mut()
				.operate(tree, layout, renderer, operation);
		}
	}

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let [under, over] = self.order(tree);
		for index in [over, under] {
			// Nothing of the other menu answers while one is open.
			let cursor = if self.open[1 - index] {
				mouse::Cursor::Unavailable
			} else {
				cursor
			};
			self.menus[index].as_widget_mut().update(
				&mut tree.children[index],
				event,
				layout.child(index),
				cursor,
				renderer,
				clipboard,
				shell,
				viewport,
			);
			if shell.is_event_captured() {
				return;
			}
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
		let [under, over] = self.order(tree);
		let interaction = |index: usize| {
			self.menus[index].as_widget().mouse_interaction(
				&tree.children[index],
				layout.child(index),
				cursor,
				viewport,
				renderer,
			)
		};
		match interaction(over) {
			mouse::Interaction::None => interaction(under),
			interaction => interaction,
		}
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		let Some(clip) = layout.bounds().intersection(viewport) else {
			return;
		};
		for index in self.order(tree) {
			let cursor = if self.open[1 - index] {
				mouse::Cursor::Unavailable
			} else {
				cursor
			};
			// Each on a layer of its own, or the shade of the one on top would be
			// under the other's button.
			renderer.with_layer(clip, |renderer| {
				self.menus[index].as_widget().draw(
					&tree.children[index],
					renderer,
					theme,
					style,
					layout.child(index),
					cursor,
					viewport,
				);
			});
		}
	}
}

struct QuickMenu<'a> {
	side: Side,
	open: bool,
	/// How long it is held before it opens.
	hold: Duration,
	/// The footer's width, and the button's.
	width: f32,
	button: f32,
	scale: f32,
	named: bool,
	/// How many circles each rung has.
	counts: Vec<usize>,
	/// Where each circle is, about the button's middle.
	spots: Vec<Spot>,
	circles: Vec<Circle>,
	/// Each circle's name, then each one's caption, then the button's.
	texts: Vec<Element<'a, Message>>,
}

/// A press of the button that has not been let go of.
#[derive(Clone, Copy)]
struct Press {
	at: Point,
	started: Instant,
	was_open: bool,
	/// It has been held long enough, or slid, and the circles are out.
	opened: bool,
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
	/// How far out each rung is.
	fan: [Spring; menu::RUNGS],
	/// How big each circle is, for as many as there are.
	sizes: Vec<Spring>,
	button: Spring,
}

impl MenuState {
	fn pointed(&self) -> Option<usize> {
		self.press.map_or(self.hovered, |press| press.circle)
	}

	fn out(&self, rung: usize, now: Instant) -> f32 {
		self.fan[rung].value(now)
	}
}

impl QuickMenu<'_> {
	fn center(&self, bounds: Rectangle) -> Point {
		Point::new(
			bounds.x + self.width * self.side.across(),
			bounds.y + bounds.height - self.button / 2.0,
		)
	}

	/// Where the circles fan out from, which is lower on a small button.
	fn source(&self, bounds: Rectangle) -> Point {
		Point::new(
			self.center(bounds).x,
			bounds.y + bounds.height - menu::SOURCE * self.button / BUTTON,
		)
	}

	/// The circle at `index` as it rests, about the [source](Self::source).
	fn circle(&self, index: usize) -> Rectangle {
		let (x, y) = self.spots[index].middle();
		around(
			Point::new(x * self.scale, -y * self.scale),
			menu::CIRCLE * self.scale,
		)
	}

	fn under(&self, bounds: Rectangle, point: Point) -> Option<usize> {
		self.touched(bounds, point, None)
	}

	/// The circle at `point`. While a slide is on the one `held`, another has to be
	/// touched well inside its edge.
	fn touched(&self, bounds: Rectangle, point: Point, held: Option<usize>) -> Option<usize> {
		let at = point - self.source(bounds);
		(0..self.circles.len()).find(|&index| {
			let circle = self.circle(index);
			let center = circle.center();
			let edge = if held.is_some_and(|held| held != index) {
				menu::STICK / 2.0 * self.scale
			} else {
				0.0
			};
			(at.x - center.x).hypot(at.y - center.y) <= circle.width / 2.0 - edge
		})
	}

	fn over_button(&self, bounds: Rectangle, point: Point) -> bool {
		let center = self.center(bounds);
		(point.x - center.x).hypot(point.y - center.y) <= self.button / 2.0
	}

	/// Follows a slide that has reached `point`.
	fn slide(&self, bounds: Rectangle, press: &mut Press, point: Point) {
		let gone = (point - press.at) * (1.0 / self.scale);
		let aimed = menu::aim(&self.spots, gone.x, -gone.y, press.circle);
		press.slid |= gone.x.hypot(gone.y) >= menu::PICK;
		press.circle = if press.slid {
			self.touched(bounds, point, press.circle).or(aimed)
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
		let sizes = (0..self.circles.len()).map(size);
		let held = state.press.is_some() && over_button;
		let button = if held { look_press(self.button) } else { 1.0 };
		if !crate::motion::enabled() {
			state.fan = [Spring::at(out); menu::RUNGS];
			state.sizes = sizes.map(Spring::at).collect();
			state.button = Spring::at(button);
			return false;
		}
		let delay = if self.open { DELAY } else { Duration::ZERO };
		for (rung, spring) in (0..).zip(&mut state.fan) {
			spring.go(out, now + delay * rung);
		}
		state.sizes.resize(self.circles.len(), Spring::at(1.0));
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
	controls::elevated(theme, look::MENU)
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
			fan: [Spring::at(out); menu::RUNGS],
			sizes: vec![Spring::at(1.0); self.circles.len()],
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
		let (button, source) = (self.center(bounds), self.source(bounds));
		let count = self.circles.len();
		let widest = (self.width - 2.0 * (CAPTION_PAD.0 + EDGE)).max(1.0);
		let limits = layout::Limits::new(Size::ZERO, Size::new(widest, size.height));
		let reach = self.spots.iter().map(|spot| spot.reach).fold(0.0, f32::max);
		let reach = (reach + menu::CIRCLE / 2.0) * self.scale;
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
				let above = |from: Point, distance: f32| {
					let edge = CAPTION_PAD.0 + EDGE;
					let last = (self.width - edge - text.width).max(edge);
					Point::new(
						(from.x - text.width / 2.0).clamp(edge, last),
						(from.y - distance - text.height - CAPTION_PAD.1).max(CAPTION_PAD.1),
					)
				};
				let at = if index < count {
					let (x, y) = self.spots[index].middle();
					let center = source + Vector::new(x, -y) * self.scale;
					// The picture and the name stand in the middle together.
					let below = (PICTURE + NAME_GAP) * self.scale;
					let top = center.y - (below + text.height) / 2.0 + below;
					Point::new(center.x - text.width / 2.0, top)
				} else if index < 2 * count {
					above(source, reach + CAPTION_GAP)
				} else {
					above(button, self.button / 2.0 + CUT + 2.0)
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
		operation.container(Some(&Id::new(id(self.side))), around(button, self.button));
		if !self.open {
			return;
		}
		let count = self.circles.len();
		let pointed = tree.state.downcast_ref::<MenuState>().pointed();
		for (index, circle) in self.circles.iter().enumerate() {
			let id = match circle.face.choice {
				Choice::Add(action) => action.label(),
				Choice::Open(page) => page.slug(),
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
		let open = |open| Message::Navigation(NavigationMessage::QuickMenu(self.side, open));
		match event {
			Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
			| Event::Touch(touch::Event::FingerPressed { .. })
				if state.press.is_none() =>
			{
				if let Some(at) = point.filter(|_| over_button) {
					state.press = Some(Press {
						at,
						started: Instant::now(),
						was_open: self.open,
						opened: self.open || self.hold.is_zero(),
						slid: false,
						circle: None,
					});
					if !self.open && self.hold.is_zero() {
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
					// A slide opens it without waiting.
					if !press.opened && press.at.distance(point) >= menu::PICK * self.scale {
						press.opened = true;
						shell.publish(open(true));
					}
					if press.opened {
						self.slide(bounds, press, point);
					}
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
					if !press.opened {
						// It was a click, which leaves them open.
						shell.publish(open(true));
					} else if !self.choose(press.circle, shell)
						&& (press.slid
							|| press.was_open
							|| press.started.elapsed() >= self.hold + HOLD)
					{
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
				if state.press.take().is_some_and(|press| press.opened) {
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
		if let Some(press) = state.press.as_mut().filter(|press| !press.opened) {
			let opens = press.started + self.hold;
			if now >= opens {
				press.opened = true;
				shell.publish(open(true));
			} else {
				shell.request_redraw_at(opens);
			}
		}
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
		let (button, source) = (self.center(bounds), self.source(bounds));
		let origin = Vector::new(source.x, source.y);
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
		let shade = state.out(0, now);
		let pointed = state.pointed().filter(|_| self.open);
		// The panel is drawn in pieces, for its rounded corners. These menus
		// are as big as all of it, so they have to see for themselves what is
		// in a piece. A layer with shapes on it costs the GPU a whole pass.
		let seen = |area: Rectangle| area.intersects(&clip);
		let shadow = look::MENU.blur + look::MENU.y.abs();

		if self.open || shade > 0.0 {
			renderer.fill_quad(
				renderer::Quad {
					bounds: clip,
					..Default::default()
				},
				look::SCRIM.scale_alpha(shade.clamp(0.0, 1.0)),
			);
			// Each rung comes out from behind the one inside it.
			for (rung, count) in self.counts.iter().enumerate().rev() {
				let out = FOLDED + (1.0 - FOLDED) * state.out(rung, now);
				let place = |index: usize| {
					let rest = self.circle(index) + origin;
					let center = source + (rest.center() - source) * out;
					let size = state.sizes.get(index).map_or(1.0, |size| size.value(now));
					(rest, center, out * size)
				};
				let first: usize = self.counts[..rung].iter().sum();
				let mut indices: Vec<_> = (first..first + count).collect();
				indices.retain(|&index| {
					let (rest, center, scale) = place(index);
					seen(around(center, rest.width * scale).expand(shadow))
				});
				if indices.is_empty() {
					continue;
				}
				renderer.with_layer(clip, |renderer| {
					for &index in &indices {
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
						if !seen(around(center, rest.width * scale)) {
							continue;
						}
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
							circle
								.face
								.paint(&mut frame, picture, palette.is_dark, played);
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

		let over = cursor
			.position()
			.is_some_and(|point| self.over_button(bounds, point));
		let caption = match pointed {
			Some(index) => Some((count + index, 16.0)),
			None if over && !self.open => Some((2 * count, controls::RADIUS_CONTROL)),
			None => None,
		};
		let cut = self.button + 2.0 * CUT;
		let reach = self.button + 2.0 * (look::ROUND.blur + look::ROUND.y);
		if caption.is_none() && !seen(around(button, cut.max(reach))) {
			return;
		}
		renderer.with_layer(clip, |renderer| {
			let scale = state.button.value(now);
			let plain = renderer::Quad::default();
			fill_circle(renderer, button, cut, plain, card.color);
			let color = if self.open || over {
				palette.primary.strong
			} else {
				accent
			};
			let raised = renderer::Quad {
				shadow: controls::elevated(theme, look::ROUND),
				..plain
			};
			fill_circle(renderer, button, self.button * scale, raised, color.color);
			let picture = menu::BUTTON_PICTURE * self.button / BUTTON;
			let area = around(button, picture);
			if seen(area) {
				let mut frame = picture_frame(renderer, picture);
				paint_button(&mut frame, picture / 24.0, self.side, color.text);
				let geometry = frame.into_geometry();
				transformed(renderer, area, scale, Vector::ZERO, |renderer| {
					renderer.with_translation(Vector::new(area.x, area.y), |renderer| {
						renderer.draw_geometry(geometry);
					});
				});
			}
			if let Some((index, radius)) = caption {
				fill_card(renderer, theme, texts[index].bounds(), radius);
				write(renderer, index, card.text);
			}
		});
	}
}

/// A frame for a picture this size, with room for it to move about in.
pub(super) fn picture_frame(renderer: &Renderer, size: f32) -> Frame {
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

/// The picture on a side's button.
fn paint_button(frame: &mut Frame, scale: f32, side: Side, ink: Color) {
	let picture = side.picture();
	for shape in picture.lines {
		let path = super::more_menu::path(*shape, scale);
		frame.stroke(&path, line(ink, picture.width * scale));
	}
	for (x, y) in picture.dots {
		let dot = Path::circle(Point::new(x * scale, y * scale), picture.radius * scale);
		frame.fill(&dot, ink);
	}
}

/// A side's button is found by this.
pub(super) fn id(side: Side) -> &'static str {
	match side {
		Side::Left => "quick-menu",
		Side::Right => "views-menu",
	}
}

/// A side's button as Settings draws it.
pub(super) struct ButtonFace {
	pub side: Side,
	pub ink: fn(&Theme) -> Color,
}

impl canvas::Program<Message> for ButtonFace {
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
		paint_button(
			&mut frame,
			bounds.width / 24.0,
			self.side,
			(self.ink)(theme),
		);
		vec![frame.into_geometry()]
	}
}

/// The picture of what a circle does.
#[derive(Clone, Copy)]
pub(super) struct Face {
	choice: Choice,
	/// The disc behind the glyph of a kind of item.
	disc: Color,
	/// When its button was pressed, for its picture to move.
	pressed: Option<Instant>,
}

impl canvas::Program<Message> for Face {
	type State = ();

	fn update(
		&self,
		_state: &mut (),
		event: &Event,
		_bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let redrawn = matches!(
			event,
			Event::Window(iced::window::Event::RedrawRequested(_))
		);
		let moving = playing(self.pressed, Instant::now()).is_some();
		(redrawn && moving).then(canvas::Action::request_redraw)
	}

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let dark = theme.extended_palette().is_dark;
		let played = playing(self.pressed, Instant::now());
		self.paint(&mut frame, bounds.width, dark, played);
		vec![frame.into_geometry()]
	}
}

impl Face {
	pub(super) fn of(choice: Choice, settings: &zenosyne_core::config::CalendarSettings) -> Self {
		let disc = match choice {
			Choice::Add(QuickAction::Task) => settings.task_event_color(),
			Choice::Add(QuickAction::TimeBlock) => settings.time_block_color(),
			Choice::Add(QuickAction::Habit) => settings.habit_color(),
			_ => colors::DEFAULT_EVENT,
		};
		Self {
			choice,
			disc,
			pressed: None,
		}
	}

	pub(super) fn choice(&self) -> Choice {
		self.choice
	}

	pub(super) fn pressed(self, pressed: Option<Instant>) -> Self {
		Self { pressed, ..self }
	}

	/// The picture, `played` of the way through its movement.
	pub(super) fn paint(&self, frame: &mut Frame, size: f32, dark: bool, played: Option<f32>) {
		let scale = size / 24.0;
		let picture = match self.choice {
			Choice::Open(page) => {
				let moves = page.moves();
				let part = |index| played.map_or(Part::REST, |t| moves.part(index, t));
				return super::paint_layers(frame, scale, page.picture()(dark), part);
			}
			Choice::Add(action) => match action {
				QuickAction::Task => return self.paint_kind(frame, scale, TASK),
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

/// A check in a circle.
const TASK: &[Shape] = &[
	Shape::Circle {
		x: 12.0,
		y: 12.0,
		radius: 9.0,
	},
	Shape::Lines(&[(8.0, 12.3), (11.0, 15.2), (16.2, 9.4)]),
];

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
mod tests;

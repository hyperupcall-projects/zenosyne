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
pub(super) const BUTTON: f32 = 42.0;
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
		Page::Toggle | Page::Timer | Page::Clock | Page::Alarms | Page::More | Page::Logs => {
			return false;
		}
		Page::Food | Page::ScreenTime | Page::Fitness => return false,
	};
	!state.range_view_active() && state.screen == screen
}

/// A page's title, after the picture that leads there from the menus. `title`
/// comes from [`Page::day_title`] or [`Page::tab_title`].
pub(super) fn title<'a>(
	page: Page,
	title: String,
	metrics: &super::layout::Metrics,
) -> Element<'a, Message> {
	let size = metrics.label() + 8.0;
	let face = Face {
		choice: Choice::Open(page),
		disc: colors::DEFAULT_EVENT,
		pressed: None,
	};
	let picture = iced::widget::canvas(face)
		.width(size * 1.3)
		.height(size * 1.3);
	let title = text(title).size(size).font(Font {
		weight: iced::font::Weight::Bold,
		..Font::DEFAULT
	});
	iced::widget::row![picture, title]
		.spacing(8)
		.align_y(iced::Alignment::Center)
		.into()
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
	let height = size.height - BUTTON / 2.0 - caption;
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

	/// The circle at `index` as it rests, about the button's middle.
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
		let at = point - self.center(bounds);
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
		let button = self.center(bounds);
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
				let above = |distance: f32| {
					let edge = CAPTION_PAD.0 + EDGE;
					let last = (self.width - edge - text.width).max(edge);
					Point::new(
						(button.x - text.width / 2.0).clamp(edge, last),
						(button.y - distance - text.height - CAPTION_PAD.1).max(CAPTION_PAD.1),
					)
				};
				let at = if index < count {
					let (x, y) = self.spots[index].middle();
					let center = button + Vector::new(x, -y) * self.scale;
					// The picture and the name stand in the middle together.
					let below = (PICTURE + NAME_GAP) * self.scale;
					let top = center.y - (below + text.height) / 2.0 + below;
					Point::new(center.x - text.width / 2.0, top)
				} else if index < 2 * count {
					above(reach + CAPTION_GAP)
				} else {
					above(self.button / 2.0 + CUT + 2.0)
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
					let center = button + (rest.center() - button) * out;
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
			let picture = PICTURE * self.button / BUTTON;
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
mod tests {
	use super::*;
	use crate::app::{Sidebar, update};
	use crate::calendar::DraftKind;
	use iced_test::Simulator;
	use zenosyne_core::quick_menu::{Edit, Place, Slot, Wide};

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

	/// Presses a side's button, slides through `stops` about its middle and lets go.
	fn slide_through(state: &mut State, side: Side, stops: &[(f32, f32)]) {
		let messages = {
			let mut ui = simulator(state, 400.0);
			let button = ui.find(Id::new(id(side))).unwrap().bounds().center();
			ui.point_at(button);
			ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
				mouse::Button::Left,
			))]);
			for (x, y) in stops {
				let position = Point::new(button.x + x, button.y - y);
				ui.point_at(position);
				ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
			}
			ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
				mouse::Button::Left,
			))]);
			ui.into_messages().collect()
		};
		apply(state, messages);
	}

	/// Slides to the circle that does this.
	fn slide(state: &mut State, choice: Choice) {
		let place = state.config.mobile.place(choice).expect("it has a circle");
		let fan = state.config.mobile.fan(place.side);
		let index = fan.choices().position(|other| other == choice).unwrap();
		let spot = menu::spots(place.side, &fan.counts())[index];
		slide_through(state, place.side, &[spot.middle()]);
	}

	#[test]
	fn releasing_a_stationary_hold_dismisses_the_quick_menu() {
		let mut state = state();
		let messages: Vec<_> = {
			let mut ui = simulator(&state, 400.0);
			let button = ui.find(Id::new(id(Side::Left))).unwrap().bounds().center();
			ui.point_at(button);
			ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
				mouse::Button::Left,
			))]);
			std::thread::sleep(HOLD);
			ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
				mouse::Button::Left,
			))]);
			ui.into_messages().collect()
		};
		assert!(matches!(
			messages.as_slice(),
			[
				Message::Navigation(NavigationMessage::QuickMenu(Side::Left, true)),
				Message::Navigation(NavigationMessage::QuickMenu(Side::Left, false)),
			]
		));
		apply(&mut state, messages);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn a_slower_button_waits_for_a_hold_but_not_for_a_click_or_a_slide() {
		use zenosyne_core::quick_menu::{Buttons, Pace};
		let opens = |messages: &[Message]| {
			let open = |message: &&Message| {
				matches!(
					message,
					Message::Navigation(NavigationMessage::QuickMenu(Side::Right, true))
				)
			};
			messages.iter().filter(open).count()
		};
		let slow = || {
			let mut state = state();
			let edit = Edit::Pace(Buttons::Round, Pace::Slow);
			state.config.mobile.edit(edit);
			state
		};
		let hold = Pace::Slow.hold(Buttons::Round);
		// Presses, waits, and then goes on or lets go.
		let press = |state: &State, wait: Duration, release: bool| -> Vec<Message> {
			let mut ui = simulator(state, 400.0);
			let button = ui.find(Id::new(id(Side::Right))).unwrap().bounds();
			ui.point_at(button.center());
			let left = mouse::Button::Left;
			ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(left))]);
			std::thread::sleep(wait);
			let frame = iced::window::Event::RedrawRequested(Instant::now());
			ui.simulate([Event::Window(frame)]);
			if release {
				ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(left))]);
			}
			ui.into_messages().collect()
		};
		let state = slow();
		assert_eq!(opens(&press(&state, Duration::ZERO, false)), 0, "not yet");
		assert_eq!(opens(&press(&state, hold, false)), 1, "once it was held");
		let mut clicked = slow();
		let messages = press(&clicked, Duration::ZERO, true);
		apply(&mut clicked, messages);
		assert_eq!(clicked.popup, Some(Popup::QuickMenu(Side::Right)));
		let mut slid = slow();
		slide(&mut slid, Choice::Open(Page::Life));
		assert_eq!((slid.screen, slid.popup), (Screen::Life, None));
		// The wide buttons have a pace of their own.
		assert_eq!(slid.config.mobile.pace(Buttons::Wide), Pace::Normal);
	}

	#[test]
	fn the_footer_is_in_thirds_with_a_button_where_each_two_meet() {
		for width in [180.0, 220.0, 260.0, 320.0, 400.0, 900.0] {
			let mut state = state();
			state.sidebar.as_mut().unwrap().width = width;
			let mut ui = simulator(&state, width + state.screen_margin_width());
			let mut bounds = |id| ui.find(Id::new(id)).unwrap().bounds();
			let footer = bounds("panel-footer");
			let parts = ["activity-status", "panel-agenda-tasks", "nav-more"].map(&mut bounds);
			let buttons = Side::ALL.map(|side| bounds(id(side)));
			let [logs, middle, more] = parts;
			assert!((logs.width - more.width).abs() < 1.5, "{logs:?} {more:?}");
			assert!((logs.x - footer.x).abs() < 1.0);
			assert!((more.x + more.width - footer.x - footer.width).abs() < 1.5);
			assert!((middle.center_x() - footer.center_x()).abs() < 1.5);
			assert!(middle.width >= MIDDLE - 1.0, "{width}: {middle:?}");
			for (side, button) in Side::ALL.into_iter().zip(buttons) {
				let third = footer.x + footer.width * side.across();
				assert!(
					(button.center_x() - third).abs() < 1.0,
					"{width}: {button:?}"
				);
				assert!((button.y + button.height - footer.y - footer.height).abs() < 1.5);
			}
			let [left, right] = buttons;
			for (before, after) in [(logs, left), (left, middle), (middle, right), (right, more)] {
				assert!(before.x + before.width <= after.x + 0.5, "{width}");
			}
		}
	}

	#[test]
	fn the_middle_switches_between_tasks_and_the_timeline_as_the_top_left_does() {
		let mut top = state();
		let mut foot = state();
		for _ in 0..3 {
			click(&mut top, "nav-agenda-tasks");
			click(&mut foot, "panel-agenda-tasks");
			assert_eq!(foot.screen, top.screen);
			assert_eq!(foot.standalone_tasks, top.standalone_tasks);
		}
	}

	#[test]
	fn the_wide_buttons_do_what_was_chosen_for_them() {
		let choose = |state: &mut State, slot, wide| {
			state.config.mobile.edit(Edit::ChooseWide(slot, wide));
		};
		let mut state = state();
		choose(
			&mut state,
			Slot::Left,
			Wide::Circle(Choice::Open(Page::Notes)),
		);
		choose(&mut state, Slot::Middle, Wide::Add);
		choose(
			&mut state,
			Slot::Right,
			Wide::Circle(Choice::Open(Page::Food)),
		);
		{
			let mut ui = simulator(&state, 400.0);
			let mut x = |id| ui.find(Id::new(id)).unwrap().bounds().x;
			assert!(x("panel-wide-left") < x("panel-add-task"));
			assert!(x("panel-add-task") < x("panel-wide-right"));
			for gone in ["activity-status", "panel-agenda-tasks"] {
				assert!(ui.find(Id::new(gone)).is_err(), "{gone}");
			}
		}
		let before = state.screen;
		// Only the phone has this page.
		click(&mut state, "panel-wide-right");
		assert_eq!(state.screen, before);
		click(&mut state, "panel-wide-left");
		assert_eq!(state.screen, Screen::Notes);
		assert!(
			state
				.motion
				.pressed(crate::motion::Nav::of(Page::Notes))
				.is_some()
		);

		// The logs are in More instead.
		state.popup = Some(Popup::MoreMenu);
		let messages = {
			let mut ui = simulator(&state, 400.0);
			ui.click("Logs").unwrap();
			ui.into_messages().collect()
		};
		apply(&mut state, messages);
		assert!(state.activity.open);
		assert_eq!(state.popup, None);
	}

	#[test]
	fn a_wide_button_of_any_page_fits_any_panel() {
		let check = |width: f32, slots: &[Slot], wide: Wide| {
			let mut state = state();
			state.sidebar.as_mut().unwrap().width = width;
			for slot in slots {
				state.config.mobile.edit(Edit::ChooseWide(*slot, wide));
			}
			let mut ui = simulator(&state, width + state.screen_margin_width());
			let footer = ui.find(Id::new("panel-footer")).unwrap().bounds();
			for slot in slots {
				let id = match wide {
					Wide::Logs => "activity-status".to_owned(),
					Wide::Toggle => "panel-agenda-tasks".to_owned(),
					Wide::More => "nav-more".to_owned(),
					Wide::Add => "panel-add-task".to_owned(),
					Wide::Circle(_) => format!("panel-wide-{}", slot.slug()),
				};
				let button = ui.find(Id::from(id)).unwrap().bounds();
				assert!(footer.x <= button.x + 0.5, "{wide}");
				assert!(button.x + button.width <= footer.x + footer.width + 0.5);
			}
		};
		for width in [180.0, 260.0, 400.0] {
			for wide in Wide::all() {
				// Those with an id for each slot are looked at together.
				if matches!(wide, Wide::Circle(_)) {
					check(width, &Slot::ALL, wide);
				} else {
					Slot::ALL
						.iter()
						.for_each(|slot| check(width, &[*slot], wide));
				}
			}
		}
	}

	/// Writes the bar as images to `ZENOSYNE_BAR_PREVIEW`, to look over.
	#[test]
	fn wide_buttons_preview() {
		let Some(folder) = std::env::var_os("ZENOSYNE_BAR_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		let open = |page| Wide::Circle(Choice::Open(page));
		for (name, wide) in [
			("usual", Wide::USUAL),
			(
				"pages",
				[open(Page::MultiDay), open(Page::Month), open(Page::Food)],
			),
			("moved", [Wide::Toggle, Wide::Logs, open(Page::Life)]),
		] {
			let mut state = state();
			state.config.mobile.wide = wide;
			let theme = crate::theme::Catalog::built_in()
				.resolve("Light")
				.theme
				.clone();
			let mut ui = simulator(&state, 400.0);
			let path = std::path::Path::new(&folder).join(format!("desk-{name}"));
			ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
		}
	}

	#[test]
	fn a_click_opens_one_menu_and_a_second_one_or_escape_closes_it() {
		for (side, names, others) in [
			(
				Side::Left,
				&[
					"Voice", "Picture", "Text", "Upload", "Habits", "Food", "Screen", "Cardio",
					"Strength", "Flow",
				][..],
				"multi-day",
			),
			(
				Side::Right,
				&[
					"Timer",
					"Multi-day",
					"Me",
					"Life",
					"Month",
					"People",
					"Notes",
					"Quick Note",
					"Agenda",
					"Boards",
				],
				"Record voice",
			),
		] {
			let mut state = state();
			assert!(simulator(&state, 400.0).find(names[0]).is_err());
			click(&mut state, id(side));
			assert_eq!(state.popup, Some(Popup::QuickMenu(side)));
			{
				let mut ui = simulator(&state, 400.0);
				for name in names {
					assert!(ui.find(*name).is_ok(), "{name}");
				}
				assert!(ui.find(Id::new(others)).is_err(), "{others}");
			}
			click(&mut state, id(side));
			assert_eq!(state.popup, None);
			click(&mut state, id(side));
			let escape = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
			let message = crate::app::key_message(&state, escape, Default::default()).unwrap();
			apply(&mut state, vec![message]);
			assert_eq!(state.popup, None);
		}
	}

	#[test]
	fn a_slide_or_two_clicks_open_a_page() {
		for (page, screen) in [
			(Page::Habits, Screen::Habits),
			(Page::Strength, Screen::Strength),
			(Page::Flow, Screen::Flow),
			(Page::Life, Screen::Life),
			(Page::Notes, Screen::Notes),
			(Page::People, Screen::People),
			(Page::Me, Screen::Me),
		] {
			let mut sliding = state();
			slide(&mut sliding, Choice::Open(page));
			assert_eq!((sliding.screen, sliding.popup), (screen, None));
			let mut clicking = state();
			let side = clicking
				.config
				.mobile
				.place(Choice::Open(page))
				.unwrap()
				.side;
			click(&mut clicking, id(side));
			click(&mut clicking, page.slug());
			assert_eq!((clicking.screen, clicking.popup), (screen, None));
		}
	}

	#[test]
	fn the_views_go_up_through_the_rungs_of_the_right_menu() {
		let up = [Page::MultiDay, Page::Month, Page::Agenda];
		let views = [
			CalendarView::Day,
			CalendarView::Month,
			CalendarView::Schedule,
		];
		for (page, view) in up.into_iter().zip(views) {
			let mut state = state();
			slide(&mut state, Choice::Open(page));
			assert_eq!((state.view, state.plan_view), (view, view), "{page:?}");
			assert_eq!(state.popup, None);
			assert!(showing(&state, page), "{page:?}");
			for other in up.into_iter().filter(|other| *other != page) {
				assert!(!showing(&state, other), "{other:?}");
			}
		}
	}

	/// Every place a circle can go to leads there from any page.
	#[test]
	fn every_page_the_desktop_has_opens() {
		use zenosyne_core::timekeeping::Tab;
		for page in Page::ALL.into_iter().filter(|page| page.on_desktop()) {
			let mut state = state();
			state.screen = Screen::Life;
			if page == Page::Life {
				state.screen = Screen::Notes;
			}
			let open = message(Choice::Open(page)).unwrap();
			apply(&mut state, vec![Message::Navigation(open)]);
			match page {
				Page::Timer | Page::Alarms | Page::Clock => {
					assert_eq!(state.popup, Some(Popup::Clock), "{page:?}");
					let tab = match page {
						Page::Timer => Tab::Timer,
						Page::Alarms => Tab::Alarm,
						_ => Tab::default(),
					};
					assert_eq!(state.timekeeping.tab, tab);
				}
				Page::More => assert_eq!(state.popup, Some(Popup::MoreMenu)),
				Page::Logs => assert!(state.activity.open),
				Page::Toggle => assert!(state.current_agenda_or_tasks().is_some()),
				_ => assert!(showing(&state, page), "{page:?}"),
			}
		}
	}

	#[test]
	fn the_toggle_goes_back_and_forth_from_a_circle_too() {
		let mut state = state();
		let toggle = Choice::Open(Page::Toggle);
		let place = Place {
			side: Side::Left,
			rung: 0,
			circle: 0,
		};
		state.config.mobile.edit(Edit::Choose(place, toggle));
		let mut seen = Vec::new();
		for _ in 0..3 {
			slide(&mut state, toggle);
			seen.push(state.current_agenda_or_tasks().unwrap().is_task_list());
		}
		assert!(seen[0] != seen[1] && seen[0] == seen[2], "{seen:?}");
	}

	#[test]
	fn timer_opens_the_clock_on_its_timers() {
		let mut state = state();
		slide(&mut state, Choice::Open(Page::Timer));
		assert_eq!(state.popup, Some(Popup::Clock));
		let tab = zenosyne_core::timekeeping::Tab::Timer;
		assert_eq!(state.timekeeping.tab, tab);
	}

	#[test]
	fn pages_only_the_phone_has_do_nothing() {
		for page in [Page::Food, Page::ScreenTime, Page::Fitness] {
			let mut state = state();
			let screen = state.screen;
			slide(&mut state, Choice::Open(page));
			assert_eq!((state.screen, state.popup), (screen, None));
			assert!(state.inbox.draft.is_none());
		}
		let mut state = state();
		click(&mut state, id(Side::Left));
		click(&mut state, "food");
		let open = Some(Popup::QuickMenu(Side::Left));
		assert_eq!(state.popup, open, "it stays to be read");
	}

	#[test]
	fn each_circle_that_adds_opens_the_form_its_way() {
		// Picture and Upload would open a camera and a file picker.
		for (action, kind) in [
			(QuickAction::Manual, None),
			(QuickAction::Text, None),
			// The form is on a task until another kind is chosen.
			(QuickAction::Task, None),
			(QuickAction::Event, Some(DraftKind::Event)),
			(QuickAction::TimeBlock, Some(DraftKind::TimeBlock)),
			(QuickAction::Habit, Some(DraftKind::Habit)),
		] {
			for side in Side::ALL {
				let mut state = state();
				let place = Place {
					side,
					rung: 0,
					circle: 1,
				};
				let edit = Edit::Choose(place, Choice::Add(action));
				state.config.mobile.edit(edit);
				slide(&mut state, Choice::Add(action));
				let draft = state.inbox.draft.as_ref().expect("the form opens");
				assert_eq!((draft.kind, draft.capture), (kind, action.capture()));
				assert_eq!(state.popup, None);
			}
		}
	}

	#[test]
	fn a_slide_back_or_well_past_or_a_click_beside_the_circles_closes_it() {
		for side in Side::ALL {
			for stops in [
				&[(0.0, 112.0), (0.0, 4.0)][..],
				&[(0.0, 112.0), (0.0, 400.0)],
				&[(0.0, 112.0), (0.0, -20.0)],
			] {
				let mut state = state();
				let before = (state.screen, state.view);
				slide_through(&mut state, side, stops);
				assert_eq!((state.screen, state.view), before, "{stops:?}");
				assert_eq!(state.popup, None, "{stops:?}");
				assert!(state.inbox.draft.is_none(), "{stops:?}");
			}
			let mut state = state();
			click(&mut state, id(side));
			let messages = {
				let mut ui = simulator(&state, 400.0);
				ui.point_at(Point::new(30.0, 200.0));
				ui.simulate(iced_test::simulator::click());
				ui.into_messages().collect()
			};
			apply(&mut state, messages);
			assert_eq!(state.popup, None);
		}
	}

	#[test]
	fn a_page_no_circle_opens_is_in_more() {
		let mut state = state();
		state.popup = Some(Popup::MoreMenu);
		assert!(simulator(&state, 400.0).find("Habits").is_err());
		let habits = state.config.mobile.place(Choice::Open(Page::Habits));
		state.config.mobile.edit(Edit::Remove(habits.unwrap()));
		let messages: Vec<_> = {
			let mut ui = simulator(&state, 400.0);
			ui.click("Habits").unwrap();
			ui.into_messages().collect()
		};
		apply(&mut state, messages);
		assert_eq!((state.screen, state.popup), (Screen::Habits, None));
	}

	#[test]
	fn notes_me_and_people_join_more_when_no_circle_opens_them() {
		for (page, screen, label) in [
			(Page::Notes, Screen::Notes, "Notes"),
			(Page::Me, Screen::Me, "Me"),
			(Page::People, Screen::People, "People"),
		] {
			let mut state = state();
			state.popup = Some(Popup::MoreMenu);
			assert!(simulator(&state, 400.0).find(label).is_err(), "{label}");
			let place = state.config.mobile.place(Choice::Open(page)).unwrap();
			state.config.mobile.edit(Edit::Remove(place));
			let messages: Vec<_> = {
				let mut ui = simulator(&state, 400.0);
				ui.click(label).unwrap();
				ui.into_messages().collect()
			};
			apply(&mut state, messages);
			assert_eq!((state.screen, state.popup), (screen, None), "{label}");
		}
	}

	#[test]
	fn a_full_fan_fits_a_narrow_panel() {
		for side in Side::ALL {
			for counts in [[4, 4, 4], [3, 3, 1], [1, 2, 3]] {
				for width in [180.0, 240.0, 320.0, 400.0] {
					let spots = menu::spots(side, &counts);
					let scale = fit(&spots, side, Size::new(width, 700.0), width);
					let center = width * side.across();
					for (x, _) in spots.iter().map(|spot| spot.middle()) {
						let half = menu::CIRCLE / 2.0 * scale;
						let x = center + x * scale;
						assert!(x - half >= 0.0 && x + half <= width, "{width}: {x} {half}");
					}
				}
			}
		}
	}

	/// Writes the menus as images to `ZENOSYNE_QUICK_PREVIEW`, to look over.
	#[test]
	fn quick_menu_preview() {
		let Some(folder) = std::env::var_os("ZENOSYNE_QUICK_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		for (name, width, open) in [
			("closed", 400.0, None),
			("closed-narrow", 180.0, None),
			("left", 400.0, Some((Side::Left, "habits"))),
			("right", 400.0, Some((Side::Right, "month"))),
			("right-narrow", 220.0, Some((Side::Right, "agenda"))),
		] {
			for scheme in ["Light", "Dark"] {
				let mut state = state();
				state.sidebar.as_mut().unwrap().width = width;
				state.config.appearance.theme = scheme.into();
				state.popup = open.map(|(side, _)| Popup::QuickMenu(side));
				let theme = crate::theme::Catalog::built_in()
					.resolve(scheme)
					.theme
					.clone();
				let mut ui = simulator(&state, width + state.screen_margin_width());
				if let Some((_, id)) = open {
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

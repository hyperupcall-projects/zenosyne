//! Settings → Navigation preferences: the footer, with one of its menus drawn as it
//! opens: the circles of a round button, or the boxes that holding a wide one opens.
//! Click any of the five buttons to draw its menu, and under the drawing what a click
//! on a wide one does. Click that, a circle or a box, then what it should do in the
//! popup that opens. A + on a rung adds a circle to it, one over the last rung adds
//! another rung, and one over the boxes adds a box. The phone's settings have the
//! same drawing in the same place.

use crate::ui::button;
use iced::widget::canvas::{self, Frame, LineDash, Path, Stroke};
use iced::widget::{column, container, pin, responsive, row, stack, text, tooltip};
use iced::{
	Border, Center, Element, Fill, Padding, Point, Rectangle, Renderer, Size, Theme, mouse,
};
use zenosyne_core::footer;
use zenosyne_core::hold_menu as hold;
use zenosyne_core::quick_menu::{
	self as menu, Buttons, Category, Choice, Edit, Menu, MobileSettings, Pace, Part, Place, Side,
	Slot, Spot, Wide,
};
use zenosyne_core::theme as look;

use super::controls;
use super::layout::Metrics;
use super::nav_icon;
use super::quick_menu::{BOLD, ButtonFace, Face, caption};
use super::section_icon::{ActionIcon, action};
use crate::app::{Message, SettingsMessage, State};

/// The part of a panel's foot that the drawing shows, in the pixels the menus are
/// laid out in. It shrinks on a panel narrower than this.
const STAGE: Size = Size::new(320.0, 346.0);
/// How far up the buttons' middles are.
const FOOT: f32 = 26.0;
/// How tall the drawn footer is.
const BAR: f32 = 42.0;
const BUTTON: f32 = menu::BUTTON;
/// What the wide buttons leave for a round one.
const ROUND: f32 = BUTTON + 6.0;
/// A choice in the picker, and the space between two.
const TILE: Size = Size::new(66.0, 54.0);
const TILE_GAP: f32 = 6.0;

/// The title of the popup, whatever it is choosing for.
const CHOOSE: &str = "Choose button";

/// What the info symbol beside the heading says.
pub(super) const INFO: &str = "What the five buttons at the bottom of the panel do. The three wide ones each do one thing. Press a round one, slide toward a circle and let go, or click it and then a circle. Slide back, or on past the last circle, to pick nothing. Each round button has up to three rungs of up to four circles. Hold a wide button, slide up from it or right-click it to open the boxes over it, of which it can have up to six. Without any, holding it does nothing. Click any of the five in the drawing to change what it does and what it opens. The two choices at the end are how long a button is held before it opens: Fast opens a round one as it is pressed. Clicking a round one, or sliding from any of them, never waits. Only a wide Logs button shows when something is being saved, or has failed. The phone has the same buttons, and Database sync keeps the two alike.";

/// The mark that squashes the button, circle or box that was just changed.
pub const CHANGED: &str = "bottom-navigation-changed";

/// Which menu the drawing shows, and what is picked out in it.
#[derive(Debug)]
pub struct Editor {
	pub menu: Menu,
	/// What the popup is choosing for, while it is open.
	pub selected: Option<Part>,
	/// What was last given something to do.
	changed: Option<Part>,
}

impl Default for Editor {
	fn default() -> Self {
		Self {
			menu: Menu::Round(Side::Left),
			selected: None,
			changed: None,
		}
	}
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
	Show(Menu),
	/// Something that does one thing was clicked, which opens the popup for it.
	Pick(Part),
	/// Puts the popup away.
	Close,
	Change(Edit),
}

impl Editor {
	/// Acts on `action`, and says whether that changed what the footer does.
	pub fn update(&mut self, settings: &mut MobileSettings, action: Action) -> bool {
		match action {
			Action::Show(menu) => {
				if self.menu != menu {
					*self = Self {
						menu,
						..Self::default()
					};
				}
				false
			}
			Action::Pick(part) => {
				self.selected = Some(part);
				false
			}
			Action::Close => {
				self.selected = None;
				false
			}
			Action::Change(edit) => {
				let before = settings.clone();
				self.changed = settings.edit(edit);
				// A new circle or box is asked about at once.
				let new = matches!(edit, Edit::Add(..) | Edit::AddBox(_));
				self.selected = self.changed.filter(|_| new);
				*settings != before
			}
		}
	}
}

fn message(action: Action) -> Message {
	Message::Settings(SettingsMessage::BottomNavigation(action))
}

pub(super) fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.mobile;
	let shown = state.bottom_navigation.menu;
	let label = metrics.label();
	let drawing = responsive(move |size| {
		let scale = (size.width / STAGE.width).min(1.0);
		container(stage(state, scale)).center_x(Fill).into()
	});
	column![container(drawing).width(Fill).height(STAGE.height),]
		.push(match shown {
			Menu::Held(slot) => Some(on_click(state, slot, metrics)),
			Menu::Round(_) => None,
		})
		.push((!settings.is_usual(shown)).then(|| {
			button(text(footer::RESET_NAVIGATION).size(label))
				.style(controls::secondary)
				.on_press(message(Action::Change(Edit::Reset(shown))))
		}))
		.extend(Buttons::ALL.map(|buttons| {
			super::settings::choice(
				buttons.pace_title(),
				Pace::ALL.to_vec(),
				Some(settings.pace(buttons)),
				move |pace| message(Action::Change(Edit::Pace(buttons, pace))),
				metrics,
			)
		}))
		.spacing(metrics.spacing)
		.width(Fill)
		.into()
}

/// The popup over the panel with everything that what was clicked could do.
pub(super) fn popup<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let settings = &state.config.mobile;
	let content = match state.bottom_navigation.selected? {
		Part::Wide(slot) => wide_picker(state, slot, metrics),
		Part::Circle(place) => picker(
			state,
			settings.choice(place)?,
			|choice| Edit::Choose(place, choice),
			settings
				.can_remove(place.side)
				.then_some(Edit::Remove(place)),
			metrics,
		),
		Part::Box(slot, index) => picker(
			state,
			*settings.held(slot).choices().get(index)?,
			|choice| Edit::ChooseBox(slot, index, choice),
			Some(Edit::RemoveBox(slot, index)),
			metrics,
		),
	};
	Some(controls::modal(content, message(Action::Close)))
}

/// What a click on a wide button does, which opens the popup to choose it. The
/// drawing has what holding it opens.
fn on_click<'a>(state: &'a State, slot: Slot, metrics: &Metrics) -> Element<'a, Message> {
	let wide = state.config.mobile.wide(slot);
	let size = metrics.label();
	let choice = row![
		wide_picture(state, wide, 20.0),
		text(wide.label()).size(size).width(Fill),
		action(ActionIcon::ChevronRight, 14.0, |theme| {
			controls::secondary(theme, button::Status::Active).text_color
		}),
	]
	.spacing(metrics.spacing)
	.align_y(Center);
	let choice = button(choice)
		.width(Fill)
		.style(controls::secondary)
		.on_press(message(Action::Pick(Part::Wide(slot))));
	let choice = container(choice)
		.id("choose-click")
		.width(iced::Length::FillPortion(3));
	super::settings::field("When clicked", choice.into(), metrics)
}

/// A button that stays filled while it is the one chosen.
fn chosen(theme: &Theme, status: button::Status, is: bool) -> button::Style {
	let mut style = controls::secondary(theme, status);
	if is {
		let palette = theme.extended_palette();
		style.background = Some(palette.primary.weak.color.into());
		style.text_color = palette.primary.weak.text;
		style.border.color = palette.primary.base.color;
	}
	style
}

/// Where something `size` wide goes, about the middle of a side's button.
fn at(side: Side, spot: Spot, size: f32, scale: f32) -> Point {
	let (x, y) = spot.middle();
	Point::new(
		(STAGE.width * side.across() + x - size / 2.0) * scale,
		(STAGE.height - FOOT - y - size / 2.0) * scale,
	)
}

const ON_BUTTON: Spot = Spot {
	reach: 0.0,
	x: 0.0,
	y: 0.0,
};

fn stage<'a>(state: &'a State, scale: f32) -> Element<'a, Message> {
	let settings = &state.config.mobile;
	let shown = state.bottom_navigation.menu;
	let size = STAGE * scale;
	let mut layers: Vec<Element<'a, Message>> = vec![
		iced::widget::canvas(Backdrop {
			menu: shown,
			parts: match shown {
				Menu::Round(side) => settings.fan(side).counts().len(),
				Menu::Held(slot) => settings.held(slot).choices().len(),
			},
			scale,
		})
		.width(size.width)
		.height(size.height)
		.into(),
	];
	let mut put = |content: Element<'a, Message>, at: Point| {
		layers.push(pin(content).x(at.x).y(at.y).into());
	};
	let side = match shown {
		Menu::Round(side) => Some(side),
		Menu::Held(slot) => {
			boxes(state, slot, scale, &mut put);
			None
		}
	};
	for slot in Slot::ALL {
		let (bounds, wide) = (wide_bounds(slot), wide_button(state, slot, scale));
		put(wide, Point::new(bounds.x * scale, bounds.y * scale));
	}
	for option in Side::ALL {
		let shown = side == Some(option);
		let picture = iced::widget::canvas(ButtonFace {
			side: option,
			ink: if shown {
				|theme| theme.extended_palette().primary.base.text
			} else {
				|theme| theme.extended_palette().secondary.base.color
			},
		})
		.width(menu::BUTTON_PICTURE * scale)
		.height(menu::BUTTON_PICTURE * scale);
		let toggle = button(container(picture).center(Fill))
			.width(BUTTON * scale)
			.height(BUTTON * scale)
			.padding(0)
			.style(move |theme: &Theme, status| {
				let mut style = controls::secondary(theme, status);
				if shown {
					let base = theme.extended_palette().primary.base;
					style.background = Some(base.color.into());
					style.border.color = base.color;
				}
				style.border = style.border.rounded(BUTTON * scale / 2.0);
				style
			})
			.on_press(message(Action::Show(Menu::Round(option))));
		let toggle = container(toggle).id(format!("round-{}", option.slug()));
		put(toggle.into(), at(option, ON_BUTTON, BUTTON, scale));
	}
	if let Some(side) = side {
		circles(state, side, scale, &mut put);
	}
	container(stack(layers).width(size.width).height(size.height))
		.style(|theme: &Theme| container::Style {
			background: Some(theme.palette().background.into()),
			border: Border {
				color: controls::edge_color(theme),
				width: 1.0,
				radius: controls::RADIUS_ROW.into(),
			},
			..Default::default()
		})
		.clip(true)
		.into()
}

/// The circles of a round button, and what adds more.
fn circles<'a>(
	state: &'a State,
	side: Side,
	scale: f32,
	put: &mut impl FnMut(Element<'a, Message>, Point),
) {
	let settings = &state.config.mobile;
	let counts = settings.fan(side).counts();
	let places = counts
		.iter()
		.enumerate()
		.flat_map(|(rung, count)| (0..*count).map(move |circle| Place { side, rung, circle }));
	for (place, spot) in places.zip(menu::spots(side, &counts)) {
		let Some(choice) = settings.choice(place) else {
			continue;
		};
		let selected = state.bottom_navigation.selected == Some(Part::Circle(place));
		let circle = circle(state, place, choice, selected, scale);
		put(circle, at(side, spot, menu::CIRCLE, scale));
	}
	for rung in (0..=counts.len()).filter(|rung| settings.can_add(side, *rung)) {
		let count = counts.get(rung).copied().unwrap_or(0);
		let (size, label) = if count == 0 {
			(menu::CIRCLE, "Add a rung".to_owned())
		} else {
			(menu::ADDER, format!("Add a circle to rung {}", rung + 1))
		};
		let plus = button(iced::widget::canvas(Plus).width(Fill).height(Fill))
			.width(size * scale)
			.height(size * scale)
			.padding(0)
			.style(move |theme: &Theme, status| {
				let mut style = controls::secondary(theme, status);
				style.shadow = iced::Shadow::default();
				style.border = Border::default().rounded(size * scale / 2.0);
				style
			})
			.on_press(message(Action::Change(Edit::Add(side, rung))));
		let plus =
			tooltip(plus, text(label).size(12), tooltip::Position::Top).style(controls::surface);
		let plus = container(plus).id(format!("add-to-rung-{}", rung + 1));
		put(
			plus.into(),
			at(side, menu::adder(side, rung, count), size, scale),
		);
	}
}

/// How far in a box's button is from the lines around it.
const INSET: f32 = 3.0;

/// Where the box at `index` of a wide button is in the drawing, from the lowest up.
fn box_bounds(slot: Slot, index: usize) -> Rectangle {
	let (boxes, _) = hold::place(slot, STAGE.width, ROUND);
	let bottom = STAGE.height - BAR - hold::NECK - index as f32 * hold::ROW;
	Rectangle::new(
		Point::new(boxes.left, bottom - hold::ROW),
		Size::new(boxes.width(), hold::ROW),
	)
	.shrink(INSET)
}

/// The boxes that holding a wide button opens, and what adds one on top.
fn boxes<'a>(
	state: &'a State,
	slot: Slot,
	scale: f32,
	put: &mut impl FnMut(Element<'a, Message>, Point),
) {
	let stack = state.config.mobile.held(slot);
	let corner = (controls::RADIUS_CARD - INSET) * scale;
	for (index, choice) in stack.choices().iter().enumerate() {
		let part = Part::Box(slot, index);
		let selected = state.bottom_navigation.selected == Some(part);
		let bounds = box_bounds(slot, index) * scale;
		let content = row![
			iced::widget::canvas(Face::of(*choice, &state.config.calendar))
				.width(22.0 * scale)
				.height(22.0 * scale),
			text(hold::name(*choice))
				.size(14.0 * scale)
				.font(BOLD)
				.line_height(1.1)
				.wrapping(text::Wrapping::None),
		]
		.spacing(9.0 * scale)
		.align_y(Center);
		let button = button(container(content).center_y(Fill))
			.width(bounds.width)
			.height(bounds.height)
			.padding([0.0, 9.0 * scale])
			.style(move |theme: &Theme, status| {
				let mut style = controls::footer_neutral(theme, status);
				style.border = Border {
					color: theme.extended_palette().primary.base.color,
					width: if selected { 3.0 } else { 0.0 },
					radius: corner.into(),
				};
				style
			})
			.on_press(message(Action::Pick(part)));
		let button = container(super::motion::squash(button, mark(state, part)))
			.id(format!("box-{}", index + 1));
		put(button.into(), bounds.position());
	}
	if stack.has_room() {
		let bounds = box_bounds(slot, stack.choices().len()) * scale;
		let plus = iced::widget::canvas(BoxPlus { corner })
			.width(Fill)
			.height(Fill);
		let plus = button(plus)
			.width(bounds.width)
			.height(bounds.height)
			.padding(0)
			.style(move |theme: &Theme, status| {
				let mut style = controls::secondary(theme, status);
				style.shadow = iced::Shadow::default();
				style.border = Border::default().rounded(corner);
				style
			})
			.on_press(message(Action::Change(Edit::AddBox(slot))));
		let plus = tooltip(plus, text("Add a box").size(12), tooltip::Position::Top)
			.style(controls::surface);
		put(container(plus).id("add-a-box").into(), bounds.position());
	}
}

/// What squashes a part that was just given something to do.
fn mark(state: &State, part: Part) -> Option<crate::motion::Mark> {
	let changed = state.bottom_navigation.changed == Some(part);
	changed.then(|| state.motion.mark(CHANGED)).flatten()
}

/// Where a wide button is in the drawing, between the round ones.
fn wide_bounds(slot: Slot) -> Rectangle {
	let round = ROUND;
	let third = STAGE.width / 3.0;
	let (x, width) = match slot {
		// Inside the frame's line.
		Slot::Left => (1.0, third - round / 2.0 - 1.0),
		Slot::Middle => (third + round / 2.0, third - round),
		Slot::Right => (2.0 * third + round / 2.0, third - round / 2.0 - 1.0),
	};
	Rectangle::new(
		Point::new(x, STAGE.height - BAR + 1.0),
		Size::new(width, BAR - 2.0),
	)
}

fn wide_button<'a>(state: &'a State, slot: Slot, scale: f32) -> Element<'a, Message> {
	let wide = state.config.mobile.wide(slot);
	let shown = state.bottom_navigation.menu == Menu::Held(slot);
	let size = wide_bounds(slot).size() * scale;
	let content = column![
		wide_picture(state, wide, 20.0 * scale),
		text(wide.name())
			.size(10.0 * scale)
			.font(BOLD)
			.line_height(1.1)
			.wrapping(text::Wrapping::None),
	]
	.spacing(2.0 * scale)
	.align_x(Center);
	let button = button(container(content).center(Fill))
		.width(size.width)
		.height(size.height)
		.padding(0)
		.style(move |theme: &Theme, status| {
			let mut style = controls::footer_neutral(theme, status);
			if shown {
				let palette = theme.extended_palette();
				style.background = Some(palette.primary.weak.color.into());
				style.text_color = palette.primary.weak.text;
				style.border = Border {
					color: palette.primary.base.color,
					width: 3.0,
					radius: 0.0.into(),
				};
			}
			style
		})
		.on_press(message(Action::Show(Menu::Held(slot))));
	let mark = mark(state, Part::Wide(slot));
	container(super::motion::squash(button, mark))
		.id(format!("wide-{}", slot.slug()))
		.into()
}

/// What a wide button that does this shows.
fn wide_picture<'a>(state: &State, wide: Wide, size: f32) -> Element<'a, Message> {
	match wide {
		Wide::Logs => super::layered_icon(footer::logs, size),
		// The calendar, with the tasks in its corner.
		Wide::Toggle => {
			let main = nav_icon::view(nav_icon::Icon::Calendar, size, false);
			let corner = container(nav_icon::view(nav_icon::Icon::Tasks, size * 0.5, false))
				.padding(1)
				.style(|theme: &Theme| container::Style {
					background: Some(controls::card_color(theme).color.into()),
					border: Border {
						color: controls::nav_edge_color(theme),
						width: 1.0,
						radius: controls::RADIUS_SMALL.into(),
					},
					..Default::default()
				});
			let corner = container(corner).align_right(Fill).align_bottom(Fill);
			container(stack![main, corner])
				.width(size * 1.4)
				.height(size)
				.into()
		}
		Wide::More => super::layered_icon(footer::more, size),
		Wide::Add => super::footer_icon(super::FooterIcon::Manual, size),
		Wide::Circle(choice) => iced::widget::canvas(Face::of(choice, &state.config.calendar))
			.width(size)
			.height(size)
			.into(),
	}
}

fn circle<'a>(
	state: &'a State,
	place: Place,
	choice: Choice,
	selected: bool,
	scale: f32,
) -> Element<'a, Message> {
	let content = column![
		iced::widget::canvas(Face::of(choice, &state.config.calendar))
			.width(26.0 * scale)
			.height(26.0 * scale),
		text(choice.name())
			.size(11.5 * scale)
			.font(BOLD)
			.line_height(1.1)
			.wrapping(text::Wrapping::None),
	]
	.spacing(2.0 * scale)
	.align_x(Center);
	let size = menu::CIRCLE * scale;
	let circle = button(container(content).center(Fill))
		.width(size)
		.height(size)
		.padding(0)
		.style(move |theme: &Theme, status| {
			let mut style = controls::secondary(theme, status);
			let accent = theme.extended_palette().primary.base.color;
			style.border = Border {
				color: if selected { accent } else { style.border.color },
				width: if selected { 3.0 } else { 1.0 },
				radius: (size / 2.0).into(),
			};
			style.shadow = controls::elevated(theme, look::ROUND);
			style
		})
		.on_press(message(Action::Pick(Part::Circle(place))));
	let mark = mark(state, Part::Circle(place));
	container(super::motion::squash(circle, mark))
		.id(format!("circle-{}-{}", place.rung + 1, place.circle + 1))
		.into()
}

/// Everything a circle or a box could do. `edit` gives it that, and `remove` takes
/// it away where it can be.
fn picker<'a>(
	state: &'a State,
	chosen: Choice,
	edit: impl Fn(Choice) -> Edit,
	remove: Option<Edit>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let remove = button(text("Remove").size(metrics.label()))
		.style(controls::secondary)
		.on_press_maybe(remove.map(|edit| message(Action::Change(edit))));
	let tiles = Choice::all().map(|choice| {
		let tile = tile(state, Wide::Circle(choice), choice == chosen, edit(choice));
		(choice.category(), tile)
	});
	choices(
		Some(container(remove).id("remove-part").into()),
		tiles,
		metrics,
	)
}

/// Everything the wide button in `slot` could do.
fn wide_picker<'a>(state: &'a State, slot: Slot, metrics: &Metrics) -> Element<'a, Message> {
	let chosen = state.config.mobile.wide(slot);
	let tiles = Wide::all().map(|wide| {
		let tile = tile(state, wide, wide == chosen, Edit::ChooseWide(slot, wide));
		(wide.choice().category(), tile)
	});
	choices(None, tiles, metrics)
}

/// The tiles of a picker, in one list with a title over each category. It scrolls
/// where it does not fit.
fn choices<'a>(
	remove: Option<Element<'a, Message>>,
	tiles: impl Iterator<Item = (Category, Element<'a, Message>)>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let close = button(text("×").size(metrics.label() + 2.0).line_height(1.0))
		.style(controls::secondary)
		.on_press(message(Action::Close));
	let head = row![
		text(CHOOSE)
			.size(metrics.label() + 1.0)
			.font(BOLD)
			.width(Fill),
	]
	.push(remove)
	.push(container(close).id("close-choices"))
	.spacing(metrics.spacing)
	.align_y(Center);
	let mut categories = Category::ALL.map(|category| (category, Vec::new()));
	for (category, tile) in tiles {
		categories[category as usize].1.push(tile);
	}
	let tiles = column(categories.into_iter().map(|(category, tiles)| {
		let tiles = iced::widget::Row::with_children(tiles)
			.spacing(TILE_GAP)
			.wrap()
			.vertical_spacing(TILE_GAP);
		column![
			text(category.title())
				.size(metrics.label() - 1.0)
				.font(BOLD)
				.style(text::secondary),
			tiles
		]
		.spacing(TILE_GAP)
		.into()
	}))
	.spacing(2.0 * TILE_GAP);
	// Room for the tiles' shadows, and for the bar where they scroll.
	let tiles = controls::scroll_pane(
		tiles,
		Padding {
			top: 2.0,
			right: controls::SCROLLBAR_GUTTER,
			bottom: 4.0,
			left: 2.0,
		},
	);
	column![head, tiles]
		.spacing(metrics.spacing)
		.width(Fill)
		.into()
}

/// One of the things that something could do. `edit` makes it do that. The name of
/// what only the phone has is faint, and it can still be chosen for the phone.
fn tile<'a>(state: &'a State, wide: Wide, is: bool, edit: Edit) -> Element<'a, Message> {
	let (here, tip) = match wide {
		Wide::Circle(choice) => (
			super::quick_menu::message(choice).is_some(),
			caption(choice),
		),
		_ => (true, wide.label().to_owned()),
	};
	let content = column![
		wide_picture(state, wide, 24.0),
		text(wide.name())
			.size(11)
			.line_height(1.1)
			.wrapping(text::Wrapping::None),
	]
	.spacing(3)
	.align_x(Center);
	let button = button(container(content).center(Fill))
		.width(TILE.width)
		.height(TILE.height)
		.padding(0)
		.style(move |theme: &Theme, status| {
			let mut style = self::chosen(theme, status, is);
			if !here {
				style.text_color = style.text_color.scale_alpha(0.55);
			}
			style
		})
		.on_press(message(Action::Change(edit)));
	let button =
		tooltip(button, text(tip).size(12), tooltip::Position::Top).style(controls::surface);
	container(button)
		.id(format!("choose-{}", wide.name()))
		.into()
}

fn dashed(color: iced::Color, width: f32) -> Stroke<'static> {
	Stroke {
		line_dash: LineDash {
			segments: &[4.0, 4.0],
			offset: 0,
		},
		..Stroke::default().with_color(color).with_width(width)
	}
}

/// The dashed outline of a circle that is not there yet, and a plus.
struct Plus;

impl canvas::Program<Message> for Plus {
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
		let ink = theme.extended_palette().primary.strong.color;
		let middle = frame.center();
		let outline = Path::circle(middle, bounds.width / 2.0 - 1.0);
		frame.stroke(&outline, dashed(ink, 1.5));
		plus(&mut frame, bounds.width * 0.1 + 2.5, ink);
		vec![frame.into_geometry()]
	}
}

/// The same for a box that is not there yet.
struct BoxPlus {
	corner: f32,
}

impl canvas::Program<Message> for BoxPlus {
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
		let ink = theme.extended_palette().primary.strong.color;
		let size = Size::new(bounds.width - 2.0, bounds.height - 2.0);
		let outline = Path::rounded_rectangle(Point::new(1.0, 1.0), size, self.corner.into());
		frame.stroke(&outline, dashed(ink, 1.5));
		plus(&mut frame, bounds.height * 0.1 + 2.5, ink);
		vec![frame.into_geometry()]
	}
}

/// A plus in the middle, whose arms are `arm` long.
fn plus(frame: &mut Frame, arm: f32, ink: iced::Color) {
	let middle = frame.center();
	for (x, y) in [(arm, 0.0), (0.0, arm)] {
		let line = Path::line(
			Point::new(middle.x - x, middle.y - y),
			Point::new(middle.x + x, middle.y + y),
		);
		frame.stroke(&line, Stroke::default().with_color(ink).with_width(2.0));
	}
}

/// The footer, and behind a menu's parts a dashed line along each rung, or the
/// outline of the boxes with their neck.
struct Backdrop {
	menu: Menu,
	/// How many rungs or boxes there are.
	parts: usize,
	scale: f32,
}

impl canvas::Program<Message> for Backdrop {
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
		let edge = controls::edge_color(theme);
		if let Menu::Round(side) = self.menu {
			let middle = at(side, ON_BUTTON, 0.0, self.scale);
			for reach in menu::REACH.iter().take(self.parts) {
				frame.stroke(&Path::circle(middle, reach * self.scale), dashed(edge, 1.0));
			}
		}
		let top = bounds.height - BAR * self.scale;
		// Inside the frame's line, and round where it is.
		let bar = Path::new(|bar| {
			let size = Size::new(bounds.width - 2.0, bounds.height - top - 1.0);
			let corners = iced::border::bottom(controls::RADIUS_ROW - 1.0);
			bar.rounded_rectangle(Point::new(1.0, top), size, corners);
		});
		frame.fill(&bar, controls::card_color(theme).color);
		frame.stroke(
			&Path::line(Point::new(0.0, top), Point::new(bounds.width, top)),
			Stroke::default().with_color(edge),
		);
		if let Menu::Held(slot) = self.menu
			&& self.parts > 0
		{
			self.boxes(&mut frame, slot, theme);
		}
		vec![frame.into_geometry()]
	}
}

impl Backdrop {
	fn boxes(&self, frame: &mut Frame, slot: Slot, theme: &Theme) {
		let (boxes, neck) = hold::place(slot, STAGE.width, ROUND);
		let middle = (neck.left + neck.right) / 2.0;
		let line = |color| Stroke::default().with_color(color).with_width(self.scale);
		frame.with_save(|frame| {
			frame.scale(self.scale);
			frame.translate(iced::Vector::new(middle, STAGE.height - BAR));
			let height = self.parts as f32 * hold::ROW;
			let outline = super::hold_menu::outline(boxes, neck, height, middle);
			frame.fill(&outline, controls::card_color(theme).color);
			frame.stroke(&outline, line(controls::edge_color(theme)));
			for index in 1..self.parts {
				let up = -hold::NECK - index as f32 * hold::ROW;
				let between = Path::line(
					Point::new(boxes.left - middle + 1.0, up),
					Point::new(boxes.right - middle - 1.0, up),
				);
				let faint = theme.extended_palette().background.weak.color;
				frame.stroke(&between, line(faint));
			}
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::update;
	use iced::widget::Id;
	use iced_test::Simulator;

	fn simulator(state: &State, width: f32) -> Simulator<'_, Message> {
		// Tall enough for all that can be chosen.
		let size = Size::new(width, 1600.0);
		let metrics = Metrics::of(size);
		let page = container(view(state, &metrics)).width(Fill).height(Fill);
		let layers = std::iter::once(page.into()).chain(popup(state, &metrics));
		Simulator::with_size(
			iced::Settings::default(),
			size,
			stack(layers.collect::<Vec<Element<'_, Message>>>()),
		)
	}

	fn click_text(state: &mut State, words: &'static str) {
		let messages: Vec<_> = {
			let mut ui = simulator(state, 380.0);
			ui.click(words).expect(words);
			ui.into_messages().collect()
		};
		for message in messages {
			let _ = update(state, message);
		}
	}

	fn click(state: &mut State, id: &str) {
		let messages: Vec<_> = {
			let mut ui = simulator(state, 380.0);
			ui.click(Id::from(id.to_owned())).expect(id);
			ui.into_messages().collect()
		};
		for message in messages {
			let _ = update(state, message);
		}
	}

	fn show(state: &mut State, menu: Menu) {
		let _ = update(state, message(Action::Show(menu)));
	}

	#[test]
	fn a_circle_is_clicked_and_then_given_something_else_to_do() {
		let mut state = State::blank();
		show(&mut state, Menu::Round(Side::Right));
		assert!(simulator(&state, 380.0).find(Id::new("choose-Me")).is_err());
		click(&mut state, "circle-2-1");
		assert!(simulator(&state, 380.0).find("Choose button").is_ok());
		click(&mut state, "choose-Notes");
		let place = |rung, circle| Place {
			side: Side::Right,
			rung,
			circle,
		};
		// Notes had a circle already, and keeps it.
		let notes = Some(Choice::Open(menu::Page::Notes));
		let settings = &state.config.mobile;
		assert_eq!(settings.choice(place(1, 0)), notes);
		assert_eq!(settings.choice(place(2, 0)), notes);
		// The popup is gone, and the circle squashes.
		assert_eq!(state.bottom_navigation.selected, None);
		let changed = Part::Circle(place(1, 0));
		assert!(mark(&state, changed).is_some());
		assert!(mark(&state, Part::Circle(place(2, 0))).is_none());
	}

	#[test]
	fn the_popup_is_over_the_settings_page_and_no_other() {
		let mut state = State::blank();
		state.sidebar = Some(crate::app::Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		state.bottom_navigation.selected = Some(Part::Wide(Slot::Middle));
		for (screen, there) in [
			(crate::app::Screen::Settings, true),
			(crate::app::Screen::About, false),
		] {
			state.screen = screen;
			let mut ui = Simulator::with_size(
				iced::Settings::default(),
				Size::new(400.0 + state.screen_margin_width(), 700.0),
				crate::ui::view(&state),
			);
			let close = ui.find(Id::new("close-choices"));
			assert_eq!(close.is_ok(), there, "{screen:?}");
		}
	}

	#[test]
	fn the_popup_closes_without_changing_anything() {
		let mut state = State::blank();
		state.screen = crate::app::Screen::Settings;
		click(&mut state, "circle-1-1");
		assert!(state.bottom_navigation.selected.is_some());
		click(&mut state, "close-choices");
		assert_eq!(state.bottom_navigation.selected, None);
		show(&mut state, Menu::Held(Slot::Left));
		click(&mut state, "choose-click");
		let escape = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
		let escape = crate::app::key_message(&state, escape, Default::default());
		let _ = update(&mut state, escape.unwrap());
		assert_eq!(state.bottom_navigation.selected, None);
		assert_eq!(state.screen, crate::app::Screen::Settings);
		// It does not wait for the page to be opened again.
		click(&mut state, "choose-click");
		let about = crate::app::NavigationMessage::ScreenSelected(crate::app::Screen::About);
		let _ = update(&mut state, Message::Navigation(about));
		assert_eq!(state.bottom_navigation.selected, None);
		assert!(state.config.mobile.is_default());
	}

	#[test]
	fn a_wide_button_is_clicked_and_then_given_something_else_to_do() {
		let mut state = State::blank();
		assert!(simulator(&state, 380.0).find("When clicked").is_err());
		// It shows what it does both ways before anything is chosen.
		click(&mut state, "wide-left");
		assert_eq!(state.bottom_navigation.selected, None);
		for shown in ["When clicked", "Logs"] {
			assert!(simulator(&state, 380.0).find(shown).is_ok(), "{shown}");
		}
		assert!(simulator(&state, 380.0).find(Id::new("add-a-box")).is_ok());
		click(&mut state, "choose-click");
		assert!(simulator(&state, 380.0).find("Choose button").is_ok());
		assert!(simulator(&state, 380.0).find("Left wide button").is_err());
		click(&mut state, "choose-Month");
		let month = Wide::Circle(Choice::Open(menu::Page::Month));
		let wide = |state: &State| state.config.mobile.wide;
		assert_eq!(wide(&state), [month, Wide::Toggle, Wide::More]);
		// Two can do the same.
		click(&mut state, "choose-click");
		click(&mut state, "choose-More");
		assert_eq!(wide(&state), [Wide::More, Wide::Toggle, Wide::More]);
		click_text(&mut state, "Reset to default");
		assert!(state.config.mobile.is_default());
	}

	#[test]
	fn circles_and_rungs_are_added_and_taken_away() {
		let mut state = State::blank();
		let counts = |state: &State| state.config.mobile.fan(Side::Left).counts();
		assert_eq!(counts(&state), [4, 4, 2]);
		assert!(
			simulator(&state, 380.0)
				.find(Id::new("add-to-rung-1"))
				.is_err(),
			"a full rung has no room"
		);
		// Each new one asks what it should do.
		click(&mut state, "add-to-rung-3");
		assert_eq!(counts(&state), [4, 4, 3]);
		assert!(simulator(&state, 380.0).find("Choose button").is_ok());
		click(&mut state, "choose-Settings");
		click(&mut state, "add-to-rung-3");
		assert_eq!(counts(&state), [4, 4, 4]);
		click(&mut state, "remove-part");
		assert_eq!(counts(&state), [4, 4, 3]);
		assert_eq!(state.bottom_navigation.selected, None);
		let last = state.config.mobile.left.choices().last();
		assert_eq!(last, Some(Choice::Open(menu::Page::Settings)));
		click_text(&mut state, "Reset to default");
		assert!(state.config.mobile.is_default());
		assert!(simulator(&state, 380.0).find("Reset to default").is_err());
	}

	#[test]
	fn boxes_are_added_changed_and_taken_away_for_every_wide_button() {
		let mut state = State::blank();
		let boxes = |state: &State, slot: Slot| state.config.mobile.held(slot).choices().to_vec();
		let page = Choice::Open;
		click(&mut state, "wide-left");
		for _ in boxes(&state, Slot::Left) {
			click(&mut state, "box-1");
			click(&mut state, "remove-part");
		}
		assert!(simulator(&state, 380.0).find(Id::new("box-1")).is_err());
		// A new one asks what it should do.
		click(&mut state, "add-a-box");
		assert!(simulator(&state, 380.0).find("Choose button").is_ok());
		click(&mut state, "choose-Food");
		assert_eq!(boxes(&state, Slot::Left), [page(menu::Page::Food)]);
		click(&mut state, "box-1");
		click(&mut state, "remove-part");
		assert!(boxes(&state, Slot::Left).is_empty());
		click_text(&mut state, "Reset to default");

		click(&mut state, "wide-right");
		for _ in boxes(&state, Slot::Right).len()..hold::MOST {
			click(&mut state, "add-a-box");
			click(&mut state, "close-choices");
		}
		assert_eq!(boxes(&state, Slot::Right).len(), hold::MOST);
		assert!(simulator(&state, 380.0).find(Id::new("add-a-box")).is_err());
		click_text(&mut state, "Reset to default");
		assert_eq!(
			boxes(&state, Slot::Right),
			hold::Stack::usual(Slot::Right).choices()
		);

		click(&mut state, "wide-middle");
		let usual = [menu::Page::MultiDay, menu::Page::Month, menu::Page::Agenda].map(page);
		assert_eq!(boxes(&state, Slot::Middle), usual);
		click(&mut state, "box-2");
		click(&mut state, "choose-Notes");
		assert_eq!(boxes(&state, Slot::Middle)[1], page(menu::Page::Notes));
		assert!(mark(&state, Part::Box(Slot::Middle, 1)).is_some());
		click_text(&mut state, "Reset to default");
		assert!(state.config.mobile.is_default());
	}

	#[test]
	fn everything_can_be_chosen_in_a_narrow_panel_too() {
		for width in [180.0, 380.0] {
			let mut state = State::blank();
			click(&mut state, "circle-1-1");
			let mut ui = simulator(&state, width);
			for choice in Choice::all() {
				let id = Id::from(format!("choose-{}", choice.name()));
				let tile = ui.find(id).expect(choice.label()).bounds();
				assert!(tile.x >= 0.0 && tile.x + tile.width <= width, "{choice}");
			}
		}
	}

	#[test]
	fn the_other_menu_is_shown_by_its_button_with_nothing_picked_out() {
		let mut state = State::blank();
		click(&mut state, "round-right");
		let editor = &state.bottom_navigation;
		let right = Menu::Round(Side::Right);
		assert_eq!((editor.menu, editor.selected), (right, None));
		let mut ui = simulator(&state, 380.0);
		for name in [
			"Multi-day",
			"Month",
			"Agenda",
			"Life",
			"Timer",
			"Notes",
			"People",
		] {
			assert!(ui.find(name).is_ok(), "{name}");
		}
		assert!(state.config.mobile.is_default(), "looking changes nothing");
	}

	#[test]
	fn what_a_button_can_do_is_one_list_under_titles() {
		let mut state = State::blank();
		click(&mut state, "circle-1-1");
		let mut ui = simulator(&state, 380.0);
		let mut last = 0.0;
		for category in Category::ALL {
			let title = ui.find(category.title()).expect(category.title()).bounds();
			assert!(title.y > last, "{category:?}");
			last = title.y;
			for choice in Choice::all().filter(|choice| choice.category() == category) {
				let id = Id::from(format!("choose-{}", choice.name()));
				let tile = ui.find(id).expect(choice.label()).bounds();
				assert!(tile.y >= title.y + title.height, "{choice}");
				last = last.max(tile.y);
			}
		}
	}

	#[test]
	fn the_drawing_shrinks_to_a_narrow_panel() {
		for width in [160.0, 240.0, 380.0] {
			let mut state = State::blank();
			for menu in Menu::ALL {
				show(&mut state, menu);
				let id = match menu {
					Menu::Round(_) => "circle-1-1",
					Menu::Held(Slot::Middle) => "box-3",
					Menu::Held(_) => "add-a-box",
				};
				let mut ui = simulator(&state, width);
				let part = ui.find(Id::new(id)).expect(id).bounds();
				assert!(part.x >= 0.0 && part.x + part.width <= width, "{menu:?}");
			}
		}
	}

	/// Writes the drawing as images to `ZENOSYNE_QUICK_PREVIEW`, to look over.
	#[test]
	fn bottom_navigation_preview() {
		let Some(folder) = std::env::var_os("ZENOSYNE_QUICK_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		let (left, right) = (Menu::Round(Side::Left), Menu::Round(Side::Right));
		for (name, menu, picked) in [
			("left", left, None),
			("right", right, None),
			("picked", right, Some("circle-1-1")),
			("wide", Menu::Held(Slot::Middle), Some("choose-click")),
			("hold-left", Menu::Held(Slot::Left), None),
			("hold-middle", Menu::Held(Slot::Middle), None),
			("hold-picked", Menu::Held(Slot::Middle), Some("box-2")),
		] {
			for scheme in ["Light", "Dark"] {
				let mut state = State::blank();
				show(&mut state, menu);
				if let Some(picked) = picked {
					click(&mut state, picked);
				}
				let theme = crate::theme::Catalog::built_in()
					.resolve(scheme)
					.theme
					.clone();
				let mut ui = simulator(&state, 380.0);
				let path = std::path::Path::new(&folder).join(format!("edit-{name}-{scheme}"));
				ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
			}
		}
	}
}

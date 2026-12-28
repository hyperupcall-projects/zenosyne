//! Settings → Desktop preferences → Bottom Navigation: the footer, with one of its
//! two menus drawn as it fans out. Click a wide button or a circle, then what it
//! should do. A + on a rung adds a circle to it, and one over the last rung adds
//! another rung. The phone's settings have the same drawing in the same place.

use crate::ui::button;
use iced::widget::canvas::{self, Frame, LineDash, Path, Stroke};
use iced::widget::{column, container, pin, responsive, row, stack, text, tooltip};
use iced::{Border, Center, Element, Fill, Point, Rectangle, Renderer, Size, Theme, mouse};
use zenosyne_core::footer;
use zenosyne_core::quick_menu::{
	self as menu, Choice, Edit, MobileSettings, Part, Place, Side, Slot, Spot, Wide,
};
use zenosyne_core::theme as look;

use super::controls;
use super::layout::Metrics;
use super::nav_icon;
use super::quick_menu::{BOLD, ButtonFace, Face, has};
use crate::app::{Message, SettingsMessage, State};

/// The part of a panel's foot that the drawing shows, in the pixels the menus are
/// laid out in. It shrinks on a panel narrower than this.
const STAGE: Size = Size::new(320.0, 346.0);
/// How far up the buttons' middles are.
const FOOT: f32 = 26.0;
/// How tall the drawn footer is.
const BAR: f32 = 42.0;
const BUTTON: f32 = 48.0;
/// A choice in the picker.
const TILE: Size = Size::new(66.0, 54.0);

/// What the info symbol beside the heading says.
pub(super) const INFO: &str = "What the five buttons at the bottom of the panel do. The three wide ones each do one thing. Press a round one, slide toward a circle and let go, or click it and then a circle. Slide back, or on past the last circle, to pick nothing. Each round button has up to three rungs of up to four circles. The phone has the same buttons, and Database sync keeps the two alike.";

/// The mark that squashes the button or circle that was just changed.
pub const CHANGED: &str = "bottom-navigation-changed";

/// Which menu the drawing shows, and what is picked out in it.
#[derive(Debug)]
pub struct Editor {
	pub side: Side,
	pub selected: Option<Part>,
}

impl Default for Editor {
	fn default() -> Self {
		Self {
			side: Side::Left,
			selected: None,
		}
	}
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
	Show(Side),
	/// A wide button or a circle was clicked: it is picked out, or no longer.
	Pick(Part),
	Change(Edit),
}

impl Editor {
	/// Acts on `action`, and says whether that changed what the footer does.
	pub fn update(&mut self, settings: &mut MobileSettings, action: Action) -> bool {
		match action {
			Action::Show(side) => {
				if self.side != side {
					*self = Self {
						side,
						selected: None,
					};
				}
				false
			}
			Action::Pick(part) => {
				self.selected = (self.selected != Some(part)).then_some(part);
				false
			}
			Action::Change(edit) => {
				let before = settings.clone();
				self.selected = settings.edit(edit);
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
	let side = state.bottom_navigation.side;
	let label = metrics.label();

	let sides = Side::ALL.map(|option| {
		button(text(option.title()).size(label).width(Fill).center())
			.width(Fill)
			.padding([6, 8])
			.style(move |theme: &Theme, status| chosen(theme, status, option == side))
			.on_press(message(Action::Show(option)))
			.into()
	});
	let drawing = responsive(move |size| {
		let scale = (size.width / STAGE.width).min(1.0);
		container(stage(state, scale)).center_x(Fill).into()
	});
	let mut page = column![
		iced::widget::Row::with_children(sides).spacing(metrics.spacing),
		container(drawing).width(Fill).height(STAGE.height),
	]
	.spacing(metrics.spacing)
	.width(Fill);

	let note = |note: &'static str| text(note).size(label).style(text::secondary);
	let picker = match state.bottom_navigation.selected {
		Some(Part::Wide(slot)) => Some(wide_picker(state, slot, metrics)),
		Some(Part::Circle(place)) => settings
			.choice(place)
			.map(|choice| picker(state, place, choice, metrics)),
		None => None,
	};
	page = page.push(picker.unwrap_or_else(|| {
		note("Click a wide button or a circle to choose what it does, or a + to add a circle.")
			.into()
	}));
	if settings.slot(Wide::Logs).is_none() {
		page = page.push(note(menu::WITHOUT_LOGS));
	}
	let usual = *settings.fan(side) == menu::Fan::usual(side);
	page.push((!usual).then(|| {
		button(text("Put the usual circles back").size(label))
			.style(controls::secondary)
			.on_press(message(Action::Change(Edit::Reset(side))))
	}))
	.push((settings.wide != Wide::USUAL).then(|| {
		button(text("Put the usual wide buttons back").size(label))
			.style(controls::secondary)
			.on_press(message(Action::Change(Edit::ResetWide)))
	}))
	.into()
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
	let side = state.bottom_navigation.side;
	let fan = settings.fan(side);
	let counts = fan.counts();
	let size = STAGE * scale;
	let mut layers: Vec<Element<'a, Message>> = vec![
		iced::widget::canvas(Backdrop {
			side,
			rungs: counts.len(),
			scale,
		})
		.width(size.width)
		.height(size.height)
		.into(),
	];
	let mut put = |content: Element<'a, Message>, at: Point| {
		layers.push(pin(content).x(at.x).y(at.y).into());
	};
	for slot in Slot::ALL {
		let (bounds, wide) = (wide_bounds(slot), wide_button(state, slot, scale));
		put(wide, Point::new(bounds.x * scale, bounds.y * scale));
	}
	for option in Side::ALL {
		let shown = option == side;
		let picture = iced::widget::canvas(ButtonFace {
			side: option,
			ink: if shown {
				|theme| theme.extended_palette().primary.base.text
			} else {
				|theme| theme.extended_palette().secondary.base.color
			},
		})
		.width(28.0 * scale)
		.height(28.0 * scale);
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
			.on_press(message(Action::Show(option)));
		put(toggle.into(), at(option, ON_BUTTON, BUTTON, scale));
	}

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

/// Where a wide button is in the drawing, between the round ones.
fn wide_bounds(slot: Slot) -> Rectangle {
	let round = BUTTON + 6.0;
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
	let selected = state.bottom_navigation.selected == Some(Part::Wide(slot));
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
			if selected {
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
		.on_press(message(Action::Pick(Part::Wide(slot))));
	let mark = selected.then(|| state.motion.mark(CHANGED)).flatten();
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
	let mark = selected.then(|| state.motion.mark(CHANGED)).flatten();
	container(super::motion::squash(circle, mark))
		.id(format!("circle-{}-{}", place.rung + 1, place.circle + 1))
		.into()
}

/// Everything the circle at `place` could do.
fn picker<'a>(
	state: &'a State,
	place: Place,
	chosen: Choice,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let settings = &state.config.mobile;
	let label = metrics.label();
	let place_name = format!("Rung {}, circle {}: ", place.rung + 1, place.circle + 1);
	let remove = settings
		.can_remove(place.side)
		.then(|| message(Action::Change(Edit::Remove(place))));
	let head = row![
		row![
			text(place_name).size(label),
			text(chosen.label()).size(label).font(BOLD)
		]
		.width(Fill)
		.wrap(),
		container(
			button(text("Remove").size(label))
				.style(controls::secondary)
				.on_press_maybe(remove),
		)
		.id("remove-circle"),
	]
	.spacing(metrics.spacing)
	.align_y(Center);

	let tiles = Choice::all().map(|choice| {
		let elsewhere = settings.place(choice).is_some_and(|other| other != place);
		tile(
			wide_picture(state, Wide::Circle(choice), 24.0),
			(choice.name(), choice.label()),
			choice == chosen,
			elsewhere,
			Edit::Choose(place, choice),
		)
	});
	choices(head, tiles, "circle", chosen, metrics)
}

/// Everything the wide button in `slot` could do.
fn wide_picker<'a>(state: &'a State, slot: Slot, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.mobile;
	let label = metrics.label();
	let chosen = settings.wide(slot);
	let head = row![
		text(format!("{}: ", slot.title())).size(label),
		text(chosen.label()).size(label).font(BOLD)
	]
	.width(Fill)
	.wrap();
	let tiles = Wide::all().map(|wide| {
		let elsewhere = settings.slot(wide).is_some_and(|other| other != slot);
		tile(
			wide_picture(state, wide, 24.0),
			(wide.name(), wide.label()),
			wide == chosen,
			elsewhere,
			Edit::ChooseWide(slot, wide),
		)
	});
	let page = match chosen {
		Wide::Circle(choice) => choice,
		_ => return choices(head, tiles, "wide button", None, metrics),
	};
	choices(head, tiles, "wide button", Some(page), metrics)
}

/// The tiles of a picker under its heading. `what` is being chosen for, and
/// `chosen` is what it does, if a circle can do that.
fn choices<'a>(
	head: impl Into<Element<'a, Message>>,
	tiles: impl Iterator<Item = Element<'a, Message>>,
	what: &str,
	chosen: impl Into<Option<Choice>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let note = |note: String| text(note).size(metrics.label()).style(text::secondary);
	let only_on_phone = chosen
		.into()
		.filter(|chosen| matches!(chosen, Choice::Open(page) if !has(*page)));
	column![
		head.into(),
		iced::widget::Row::with_children(tiles)
			.spacing(6)
			.wrap()
			.vertical_spacing(6),
		note(format!(
			"A dot marks what another {what} has. Choosing it trades the two."
		)),
	]
	.push(only_on_phone.map(|chosen| {
		note(format!(
			"{chosen} is only on the phone. Here its {what} is grayed out."
		))
	}))
	.spacing(metrics.spacing)
	.width(Fill)
	.into()
}

/// One of the things that something could do. `edit` makes it do that.
fn tile<'a>(
	picture: Element<'a, Message>,
	(name, label): (&'static str, &'static str),
	is: bool,
	elsewhere: bool,
	edit: Edit,
) -> Element<'a, Message> {
	let content = column![
		picture,
		text(name)
			.size(11)
			.line_height(1.1)
			.wrapping(text::Wrapping::None),
	]
	.spacing(3)
	.align_x(Center);
	let dot = elsewhere.then(|| {
		container(iced::widget::Space::new().width(6).height(6)).style(|theme: &Theme| {
			container::Style {
				background: Some(theme.extended_palette().primary.base.color.into()),
				border: Border::default().rounded(controls::RADIUS_ROUND),
				..Default::default()
			}
		})
	});
	let face = stack![
		container(content).center(Fill),
		container(row![].push(dot))
			.width(Fill)
			.align_right(Fill)
			.padding(5),
	];
	let button = button(face)
		.width(TILE.width)
		.height(TILE.height)
		.padding(0)
		.style(move |theme: &Theme, status| self::chosen(theme, status, is))
		.on_press(message(Action::Change(edit)));
	let button =
		tooltip(button, text(label).size(12), tooltip::Position::Top).style(controls::surface);
	container(button).id(format!("choose-{}", name)).into()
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
		let arm = bounds.width * 0.1 + 2.5;
		for (x, y) in [(arm, 0.0), (0.0, arm)] {
			let line = Path::line(
				Point::new(middle.x - x, middle.y - y),
				Point::new(middle.x + x, middle.y + y),
			);
			frame.stroke(&line, Stroke::default().with_color(ink).with_width(2.0));
		}
		vec![frame.into_geometry()]
	}
}

/// The footer, and a dashed line along each rung.
struct Backdrop {
	side: Side,
	rungs: usize,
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
		let middle = at(self.side, ON_BUTTON, 0.0, self.scale);
		for reach in menu::REACH.iter().take(self.rungs) {
			frame.stroke(&Path::circle(middle, reach * self.scale), dashed(edge, 1.0));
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
		vec![frame.into_geometry()]
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::update;
	use iced::widget::Id;
	use iced_test::Simulator;

	fn simulator(state: &State, width: f32) -> Simulator<'_, Message> {
		let size = Size::new(width, 900.0);
		Simulator::with_size(
			iced::Settings::default(),
			size,
			view(state, &Metrics::of(size)),
		)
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

	fn show(state: &mut State, side: Side) {
		let _ = update(state, message(Action::Show(side)));
	}

	#[test]
	fn a_circle_is_clicked_and_then_given_something_else_to_do() {
		let mut state = State::blank();
		show(&mut state, Side::Right);
		click(&mut state, "circle-2-1");
		assert!(simulator(&state, 380.0).find("Rung 2, circle 1: ").is_ok());
		// Life trades places with Notes, which has a circle already.
		click(&mut state, "choose-Notes");
		let place = |rung, circle| Place {
			side: Side::Right,
			rung,
			circle,
		};
		let page = |page| Some(Choice::Open(page));
		let settings = &state.config.mobile;
		assert_eq!(settings.choice(place(1, 0)), page(menu::Page::Notes));
		assert_eq!(settings.choice(place(2, 0)), page(menu::Page::Life));
		// The circle stays picked out until it is clicked again.
		assert_eq!(
			state.bottom_navigation.selected,
			Some(Part::Circle(place(1, 0)))
		);
		click(&mut state, "circle-2-1");
		assert_eq!(state.bottom_navigation.selected, None);
	}

	#[test]
	fn a_wide_button_is_clicked_and_then_given_something_else_to_do() {
		let mut state = State::blank();
		click(&mut state, "wide-left");
		assert!(simulator(&state, 380.0).find("Left wide button: ").is_ok());
		click(&mut state, "choose-Month");
		let month = Wide::Circle(Choice::Open(menu::Page::Month));
		let wide = |state: &State| state.config.mobile.wide;
		assert_eq!(wide(&state), [month, Wide::Toggle, Wide::Add]);
		assert!(simulator(&state, 380.0).find(menu::WITHOUT_LOGS).is_ok());
		// It stays picked out, and trades with one that does it already.
		click(&mut state, "choose-Add");
		assert_eq!(wide(&state), [Wide::Add, Wide::Toggle, month]);
		click(&mut state, "wide-left");
		assert_eq!(state.bottom_navigation.selected, None);
		let messages: Vec<_> = {
			let mut ui = simulator(&state, 380.0);
			ui.click("Put the usual wide buttons back").unwrap();
			ui.into_messages().collect()
		};
		for message in messages {
			let _ = update(&mut state, message);
		}
		assert!(state.config.mobile.is_default());
	}

	#[test]
	fn circles_and_rungs_are_added_and_taken_away() {
		let mut state = State::blank();
		let counts = |state: &State| state.config.mobile.fan(Side::Left).counts();
		assert_eq!(counts(&state), [4, 4]);
		assert!(
			simulator(&state, 380.0)
				.find(Id::new("add-to-rung-1"))
				.is_err(),
			"a full rung has no room"
		);
		click(&mut state, "add-to-rung-3");
		assert_eq!(counts(&state), [4, 4, 1]);
		click(&mut state, "add-to-rung-3");
		assert_eq!(counts(&state), [4, 4, 2]);
		click(&mut state, "remove-circle");
		assert_eq!(counts(&state), [4, 4, 1]);
		let messages: Vec<_> = {
			let mut ui = simulator(&state, 380.0);
			ui.click("Put the usual circles back").unwrap();
			ui.into_messages().collect()
		};
		for message in messages {
			let _ = update(&mut state, message);
		}
		assert!(state.config.mobile.is_default());
		assert!(
			simulator(&state, 380.0)
				.find("Put the usual circles back")
				.is_err()
		);
	}

	#[test]
	fn the_other_menu_is_shown_by_its_name_with_nothing_picked_out() {
		let mut state = State::blank();
		click(&mut state, "circle-1-1");
		let messages: Vec<_> = {
			let mut ui = simulator(&state, 380.0);
			ui.click("Right round button").unwrap();
			ui.into_messages().collect()
		};
		for message in messages {
			let _ = update(&mut state, message);
		}
		let editor = &state.bottom_navigation;
		assert_eq!((editor.side, editor.selected), (Side::Right, None));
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
	fn the_drawing_shrinks_to_a_narrow_panel() {
		for width in [160.0, 240.0, 380.0] {
			let mut state = State::blank();
			for side in Side::ALL {
				show(&mut state, side);
				let mut ui = simulator(&state, width);
				let circle = ui.find(Id::new("circle-1-1")).unwrap().bounds();
				assert!(circle.x >= 0.0 && circle.x + circle.width <= width);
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
		for (name, side, picked) in [
			("left", Side::Left, None),
			("right", Side::Right, None),
			("picked", Side::Right, Some("circle-1-1")),
			("wide", Side::Left, Some("wide-middle")),
		] {
			for scheme in ["Light", "Dark"] {
				let mut state = State::blank();
				show(&mut state, side);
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

//! The tabs shared by Life, Travel, Tasks and the Add form. They sit over a
//! rule, beside a title when the page has room for one.
//!
//! In a narrow window the button shrinks to a symbol first, then the tabs
//! lose their icons, and then they move beneath the title, wrapping onto as
//! many rows as they need.

use std::time::Instant;

use iced::font::Weight;
use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::widget::{Space, column, container, row, stack, text, tooltip};
use iced::{Border, Center, Color, Element, Fill, Font, Point, Rectangle, Renderer, Theme, mouse};
use zenosyne_core::more_menu::Shape;
use zenosyne_core::motion::icon::{self as moves, Part};
use zenosyne_core::quick_menu::Page;
pub(super) use zenosyne_core::theme::tab_icons::TabIcon as Icon;

use super::calendar::bold_text_width_of;
use super::controls;
use super::layout::Metrics;
use super::motion::{partly_drawn, playing, posed};
use crate::app::Message;
use crate::ui::button;

const LABEL: f32 = 13.0;
const ICON: f32 = 16.0;
const ICON_GAP: f32 = 5.0;
const DOT: f32 = 7.0;
/// Space between neighbouring tabs.
const TAB_GAP: f32 = 14.0;
/// Space between the title, the tabs and what is at the end of the line.
const PART_GAP: f32 = 16.0;
const TAB_HEIGHT: f32 = 34.0;
const TITLE_HEIGHT: f32 = 32.0;
/// The bar beneath the tab on show.
const BAR: f32 = 2.0;

const BOLD: Font = Font {
	weight: Weight::Bold,
	..Font::DEFAULT
};

pub(super) struct Tab {
	pub label: &'static str,
	pub icon: Icon,
	pub active: bool,
	/// Marks a page with something that needs attention.
	pub dot: bool,
	pub message: Option<Message>,
}

/// What sits at the end of the line.
#[expect(clippy::large_enum_variant, reason = "only one is made per view")]
pub(super) enum Trailing<'a> {
	Nothing,
	/// An info symbol explaining the page on show.
	Info(&'a str),
	/// The page's Add button, which becomes Cancel while adding. Its room is
	/// kept while it is not `shown`, so changing pages moves nothing.
	Add {
		caption: &'static str,
		adding: bool,
		shown: bool,
		message: Message,
	},
}

#[derive(Debug, Clone, PartialEq)]
struct Fit {
	icons: bool,
	/// Whether the button is only a symbol.
	short: bool,
	beside_title: bool,
	/// How many tabs go on each row.
	rows: Vec<usize>,
}

fn tab_width(tab: &Tab, icons: bool) -> f32 {
	// Measured in bold, so choosing a tab does not move the others.
	let mut width = bold_text_width_of(tab.label, LABEL).ceil();
	if icons {
		width += ICON + ICON_GAP;
	}
	if tab.dot {
		width += DOT + ICON_GAP;
	}
	width
}

fn row_width(tabs: &[Tab], icons: bool) -> f32 {
	tabs.iter().map(|tab| tab_width(tab, icons)).sum::<f32>()
		+ TAB_GAP * tabs.len().saturating_sub(1) as f32
}

fn trailing_width(trailing: &Trailing<'_>, short: bool) -> f32 {
	let width = match trailing {
		Trailing::Nothing => return 0.0,
		Trailing::Info(_) => LABEL,
		Trailing::Add { .. } if short => controls::RADIUS_CONTROL.mul_add(2.0, LABEL),
		Trailing::Add { caption, .. } => {
			bold_text_width_of(caption, LABEL).ceil() + button::DEFAULT_PADDING.x()
		}
	};
	width + PART_GAP
}

fn fit(title: &str, tabs: &[Tab], trailing: &Trailing<'_>, metrics: &Metrics) -> Fit {
	let available = metrics.size.width - 2.0 * metrics.padding;
	let title = controls::place_picture_size(metrics)
		+ controls::PLACE_GAP
		+ bold_text_width_of(title, controls::popup_title_size(metrics)).ceil()
		+ PART_GAP;
	for (icons, short) in [(true, false), (true, true), (false, true)] {
		if title + row_width(tabs, icons) + trailing_width(trailing, short) <= available {
			return Fit {
				icons,
				short,
				beside_title: true,
				rows: vec![tabs.len()],
			};
		}
	}

	let (icons, rows) = wrap_rows(tabs, available);
	Fit {
		icons,
		short: title + trailing_width(trailing, false) > available,
		beside_title: false,
		rows,
	}
}

fn wrap_rows(tabs: &[Tab], available: f32) -> (bool, Vec<usize>) {
	let icons = row_width(tabs, true) <= available;
	let mut rows: Vec<usize> = Vec::new();
	let mut used = f32::INFINITY;
	for tab in tabs {
		let width = tab_width(tab, icons);
		match rows.last_mut() {
			Some(count) if used + TAB_GAP + width <= available => {
				*count += 1;
				used += TAB_GAP + width;
			}
			_ => {
				rows.push(1);
				used = width;
			}
		}
	}
	(icons, rows)
}

fn fit_height(fit: &Fit) -> f32 {
	let title = if fit.beside_title { 0.0 } else { TITLE_HEIGHT };
	title + TAB_HEIGHT * fit.rows.len() as f32
}

/// The height [`view`] takes.
pub(super) fn height(title: &str, tabs: &[Tab], trailing: &Trailing<'_>, metrics: &Metrics) -> f32 {
	fit_height(&fit(title, tabs, trailing, metrics))
}

/// The header of a page as wide as the window, less the padding of its sides.
pub(super) fn view<'a>(
	place: Page,
	title: &'static str,
	tabs: Vec<Tab>,
	trailing: Trailing<'a>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let fit = fit(title, &tabs, &trailing, metrics);
	let title = text(title)
		.size(controls::popup_title_size(metrics))
		.font(BOLD)
		.wrapping(text::Wrapping::None);
	let picture = super::quick_menu::picture(place, controls::place_picture_size(metrics));
	let title = row![picture, title]
		.spacing(controls::PLACE_GAP)
		.align_y(Center);
	let end = trailing_view(trailing, fit.short);
	let mut rows = tab_rows(tabs, fit.icons, &fit.rows);

	let content: Element<'a, Message> = if fit.beside_title {
		row![
			title,
			container(rows.next().unwrap_or_else(|| row![])).width(Fill),
			end
		]
		.spacing(PART_GAP)
		.align_y(Center)
		.height(TAB_HEIGHT)
		.into()
	} else {
		let top = row![title, Space::new().width(Fill), end]
			.align_y(Center)
			.height(TITLE_HEIGHT);
		rows.fold(column![top], |content, row| content.push(row))
			.into()
	};

	with_rule(content, fit_height(&fit))
}

/// Tabs without a title, fitted to the space inside their container.
pub(super) fn strip<'a>(tabs: Vec<Tab>, width: f32) -> Element<'a, Message> {
	let (icons, rows) = wrap_rows(&tabs, width);
	let content = column(tab_rows(tabs, icons, &rows).map(Element::from));
	with_rule(content.into(), TAB_HEIGHT * rows.len() as f32)
}

fn tab_rows<'a>(
	tabs: Vec<Tab>,
	icons: bool,
	rows: &[usize],
) -> impl Iterator<Item = iced::widget::Row<'a, Message>> {
	let mut tabs = tabs.into_iter();
	rows.iter().map(move |&count| {
		row(tabs.by_ref().take(count).map(|tab| tab_view(tab, icons))).spacing(TAB_GAP)
	})
}

fn with_rule(content: Element<'_, Message>, height: f32) -> Element<'_, Message> {
	let rule = container(
		container(Space::new())
			.width(Fill)
			.height(1.0)
			.style(|theme: &Theme| container::Style {
				background: Some(controls::edge_color(theme).into()),
				..Default::default()
			}),
	)
	.width(Fill)
	.height(Fill)
	.align_bottom(Fill);
	container(stack![rule, content])
		.width(Fill)
		.height(height)
		.into()
}

fn trailing_view(trailing: Trailing<'_>, short: bool) -> Element<'_, Message> {
	match trailing {
		Trailing::Info(description) => container(controls::info_tip(description, LABEL))
			.id("task-list-info")
			.into(),
		Trailing::Add {
			caption,
			adding,
			shown: true,
			message,
		} => {
			let label = if adding { "Cancel" } else { caption };
			let face = match (short, adding) {
				(false, _) => label,
				(true, false) => "+",
				(true, true) => "×",
			};
			let add = button(text(face).size(LABEL).wrapping(text::Wrapping::None))
				.on_press(message)
				.style(if adding {
					controls::secondary
				} else {
					controls::primary
				});
			if short {
				tooltip(
					add.padding([5.0, controls::RADIUS_CONTROL]),
					text(label).size(12),
					tooltip::Position::Bottom,
				)
				.gap(4)
				.padding(6)
				.style(controls::surface)
				.into()
			} else {
				add.into()
			}
		}
		Trailing::Nothing | Trailing::Add { .. } => Space::new().into(),
	}
}

fn ink(theme: &Theme, active: bool) -> Color {
	let palette = theme.extended_palette();
	if active {
		palette.background.base.text
	} else {
		palette.secondary.base.color
	}
}

fn tab_view<'a>(tab: Tab, icons: bool) -> Element<'a, Message> {
	let active = tab.active;
	let width = tab_width(&tab, icons);
	let mut face = row![].spacing(ICON_GAP).align_y(Center);
	if icons {
		face = face.push(
			iced::widget::canvas(Picture {
				icon: tab.icon,
				active,
			})
			.width(ICON)
			.height(ICON),
		);
	}
	face = face.push(
		text(tab.label)
			.size(LABEL)
			.font(if active { BOLD } else { Font::DEFAULT })
			.wrapping(text::Wrapping::None)
			.width(bold_text_width_of(tab.label, LABEL).ceil()),
	);
	if tab.dot {
		face = face.push(
			container(Space::new())
				.width(DOT)
				.height(DOT)
				.style(|theme: &Theme| container::Style {
					background: Some(theme.extended_palette().danger.base.color.into()),
					border: Border {
						radius: (DOT / 2.0).into(),
						..Border::default()
					},
					..Default::default()
				}),
		);
	}
	let bar = container(Space::new())
		.width(Fill)
		.height(BAR)
		.style(move |theme: &Theme| container::Style {
			background: active.then(|| theme.extended_palette().primary.base.color.into()),
			..Default::default()
		});
	button(column![container(face).center_y(Fill), bar])
		.width(width)
		.height(TAB_HEIGHT)
		.padding(0)
		.on_press_maybe(tab.message)
		.style(move |theme: &Theme, status| {
			let pointed = matches!(status, button::Status::Hovered | button::Status::Pressed);
			button::Style {
				background: None,
				text_color: ink(theme, active || pointed),
				..Default::default()
			}
		})
		.into()
}

/// A tab's line icon, drawn on a 24-unit grid in the color of its label.
struct Picture {
	icon: Icon,
	active: bool,
}

/// Whether the tab was the one on show, and when it was last picked.
#[derive(Default)]
struct PictureState {
	active: Option<bool>,
	picked: Option<Instant>,
}

impl canvas::Program<Message> for Picture {
	type State = PictureState;

	fn update(
		&self,
		state: &mut PictureState,
		event: &iced::Event,
		_bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let now = Instant::now();
		if state.active.replace(self.active) == Some(false)
			&& self.active
			&& crate::motion::enabled()
		{
			state.picked = Some(now);
		}
		let redrawn = matches!(
			event,
			iced::Event::Window(iced::window::Event::RedrawRequested(_))
		);
		(redrawn && playing(state.picked, now).is_some()).then(canvas::Action::request_redraw)
	}

	fn draw(
		&self,
		state: &PictureState,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let stroke = Stroke::default()
			.with_color(ink(theme, self.active))
			.with_width((2.0 * scale).max(1.3))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		let played = playing(state.picked, Instant::now());
		for (index, shape) in self.icon.picture().iter().enumerate() {
			let part = played.map_or(Part::REST, |t| moves::Icon::Tab(self.icon).part(index, t));
			let path = match shape {
				Shape::Lines(points) if part.drawn < 1.0 => {
					let points = partly_drawn(points, part.drawn);
					Path::new(|path| {
						for (index, &(x, y)) in points.iter().enumerate() {
							let at = Point::new(x * scale, y * scale);
							if index == 0 {
								path.move_to(at);
							} else {
								path.line_to(at);
							}
						}
					})
				}
				shape => super::more_menu::path(*shape, scale),
			};
			posed(&mut frame, scale, part, |frame| frame.stroke(&path, stroke));
		}
		vec![frame.into_geometry()]
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::Size;

	fn tabs() -> Vec<Tab> {
		[
			("Areas", Icon::Areas),
			("Timeline", Icon::Timeline),
			("Review", Icon::Review),
		]
		.map(|(label, icon)| Tab {
			label,
			icon,
			active: label == "Areas",
			dot: false,
			message: Some(Message::Navigation(
				crate::app::NavigationMessage::PopupDismissed,
			)),
		})
		.into()
	}

	fn add() -> Trailing<'static> {
		Trailing::Add {
			caption: "Add area",
			adding: false,
			shown: true,
			message: Message::Navigation(crate::app::NavigationMessage::PopupDismissed),
		}
	}

	#[test]
	fn the_header_gives_up_the_button_then_the_icons_then_its_one_line() {
		let at = |width| {
			fit(
				"Life",
				&tabs(),
				&add(),
				&Metrics::of(Size::new(width, 500.0)),
			)
		};
		let mut seen: Vec<(bool, bool, bool)> = Vec::new();
		for width in (180..=600).rev() {
			let fit = at(width as f32);
			let step = (fit.icons, fit.short, fit.beside_title);
			if !fit.beside_title {
				assert_eq!(fit.rows.iter().sum::<usize>(), 3);
				break;
			}
			if seen.last() != Some(&step) {
				seen.push(step);
			}
		}
		assert_eq!(
			seen,
			[(true, false, true), (true, true, true), (false, true, true)]
		);
		assert!(!at(180.0).beside_title);
	}
}

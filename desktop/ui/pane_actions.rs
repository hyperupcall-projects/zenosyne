//! The menu of further actions at the top of a details pane.

use iced::widget::{column, container, text, tooltip};
use iced::{Element, Fill, Theme};

use crate::app::{Message, NavigationMessage, PaneMenu, Popup, State};

use super::layout::Metrics;
use super::section_icon::{ActionIcon, action};
use super::{anchored_menu, button, controls};

pub(crate) fn menu_button<'a>(
	label: &'static str,
	height: f32,
	pressed: bool,
	message: Message,
) -> Element<'a, Message> {
	let icon = action(ActionIcon::More, 16.0, move |theme: &Theme| {
		let colors = theme.extended_palette();
		if pressed {
			colors.primary.base.text
		} else {
			colors.background.base.text
		}
	});
	tooltip(
		button(container(icon).center_x(Fill).center_y(Fill))
			.width(height)
			.height(height)
			.padding(0)
			.on_press(message)
			.style(if pressed {
				controls::primary
			} else {
				controls::secondary
			}),
		text(label).size(12),
		tooltip::Position::Bottom,
	)
	.style(controls::surface)
	.into()
}

pub(crate) fn menu<'a>(
	state: &State,
	key: PaneMenu,
	metrics: &Metrics,
	items: impl IntoIterator<Item = (&'static str, Option<Message>)>,
) -> Element<'a, Message> {
	let open = state.popup == Some(Popup::PaneActions(key));
	let toggle = Message::Navigation(NavigationMessage::PaneMenuToggled(key));
	let id = match key {
		PaneMenu::Contact => "contact-pane-actions",
		PaneMenu::Event => "event-pane-actions",
		PaneMenu::Focus => "focus-pane-actions",
		PaneMenu::HabitForm => "habit-form-pane-actions",
		PaneMenu::Map => "map-pane-actions",
		PaneMenu::TimeBlock => "time-block-pane-actions",
		PaneMenu::Trip => "trip-pane-actions",
	};
	let items = column(items.into_iter().map(|(label, message)| {
		button(text(label).size(metrics.label()))
			.width(Fill)
			.padding([5, 8])
			.style(controls::ghost)
			.on_press_maybe(message.map(|message| {
				Message::Navigation(NavigationMessage::PaneAction(Box::new(message)))
			}))
			.into()
	}))
	.spacing(2);
	anchored_menu::anchored_dropdown(
		container(menu_button(
			"More actions",
			metrics.icon_button(),
			open,
			toggle.clone(),
		))
		.id(id),
		iced::widget::opaque(
			container(items)
				.padding(4)
				.width(Fill)
				.style(controls::surface),
		),
		open,
		toggle,
		164.0,
	)
}

pub(crate) fn copy(label: &'static str, value: &str) -> (&'static str, Option<Message>) {
	(
		label,
		(!value.trim().is_empty())
			.then(|| Message::Navigation(NavigationMessage::TextCopied(value.to_owned()))),
	)
}

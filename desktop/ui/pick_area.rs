//! A task row that is picked with Ctrl or Shift. Without either held, a click
//! means whatever it would to the row itself.

use iced::keyboard::{self, Modifiers};
use iced::{Element, Rectangle, Renderer, Theme, mouse};

use crate::app::Message;

/// `content`, sending `toggle` when clicked with Ctrl held and `range` with
/// Shift.
pub(super) fn pick_area<'a>(
	content: impl Into<Element<'a, Message>>,
	toggle: Message,
	range: Message,
) -> Element<'a, Message> {
	Element::new(PickArea {
		content: content.into(),
		toggle,
		range,
	})
}

struct PickArea<'a> {
	content: Element<'a, Message>,
	toggle: Message,
	range: Message,
}

impl iced::advanced::widget::Widget<Message, Theme, Renderer> for PickArea<'_> {
	crate::ui::delegate::delegate!(Message, content, child;
		children, diff, size, layout, draw, mouse_interaction, traverse, overlay);

	fn tag(&self) -> iced::advanced::widget::tree::Tag {
		iced::advanced::widget::tree::Tag::of::<Modifiers>()
	}

	fn state(&self) -> iced::advanced::widget::tree::State {
		iced::advanced::widget::tree::State::new(Modifiers::default())
	}

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let held = tree.state.downcast_mut::<Modifiers>();
		if let iced::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
			*held = *modifiers;
		}
		if matches!(
			event,
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
		) && cursor.is_over(layout.bounds())
			&& cursor.is_over(*viewport)
		{
			let message = if held.shift() {
				Some(&self.range)
			} else if held.command() {
				Some(&self.toggle)
			} else {
				None
			};
			if let Some(message) = message {
				shell.publish(message.clone());
				shell.capture_event();
				return;
			}
		}
		self.content.as_widget_mut().update(
			&mut tree.children[0],
			event,
			layout,
			cursor,
			renderer,
			clipboard,
			shell,
			viewport,
		);
	}
}

//! A card on its way off the pile. It slides to one side on its own clock,
//! over whatever is under it, and takes no clicks.

use std::time::Instant;

use iced::{Element, Rectangle, Renderer, Theme, Vector, mouse, window};
use zenosyne_core::task_list::swipe_progress;

use crate::app::Message;

/// `content` sliding off since `since`, to the right or else the left.
/// `landed` is sent once it is out of sight.
pub(super) fn swipe<'a>(
	content: impl Into<Element<'a, Message>>,
	since: Instant,
	right: bool,
	landed: Message,
) -> Element<'a, Message> {
	Element::new(Swipe {
		content: content.into(),
		since,
		right,
		landed,
	})
}

struct Swipe<'a> {
	content: Element<'a, Message>,
	since: Instant,
	right: bool,
	landed: Message,
}

/// The card that was last said to have landed, by when it left.
#[derive(Default)]
struct Landed(Option<Instant>);

impl iced::advanced::widget::Widget<Message, Theme, Renderer> for Swipe<'_> {
	crate::ui::delegate::delegate!(Message, content, child; children, diff, size);

	fn tag(&self) -> iced::advanced::widget::tree::Tag {
		iced::advanced::widget::tree::Tag::of::<Landed>()
	}

	fn state(&self) -> iced::advanced::widget::tree::State {
		iced::advanced::widget::tree::State::new(Landed::default())
	}

	/// As tall as the card was, however little is left under it.
	fn layout(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		renderer: &Renderer,
		limits: &iced::advanced::layout::Limits,
	) -> iced::advanced::layout::Node {
		let room = iced::Size::new(limits.max().width, f32::INFINITY);
		self.content.as_widget_mut().layout(
			&mut tree.children[0],
			renderer,
			&iced::advanced::layout::Limits::new(limits.min(), room),
		)
	}

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		_layout: iced::advanced::Layout<'_>,
		_cursor: mouse::Cursor,
		_renderer: &Renderer,
		_clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
		_viewport: &Rectangle,
	) {
		let landed = tree.state.downcast_mut::<Landed>();
		if landed.0 == Some(self.since) {
			return;
		}
		if swipe_progress(self.since.elapsed()) >= 1.0 {
			landed.0 = Some(self.since);
			shell.publish(self.landed.clone());
		} else if matches!(
			event,
			iced::Event::Window(window::Event::RedrawRequested(_))
		) {
			shell.request_redraw();
		}
	}

	fn draw(
		&self,
		tree: &iced::advanced::widget::Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &iced::advanced::renderer::Style,
		layout: iced::advanced::Layout<'_>,
		_cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		let progress = swipe_progress(self.since.elapsed());
		if progress >= 1.0 {
			return;
		}
		let bounds = layout.bounds();
		// Far enough to be out of the pane, from wherever in it the card is.
		let distance = if self.right {
			viewport.x + viewport.width - bounds.x
		} else {
			viewport.x - bounds.x - bounds.width
		};
		let offset = Vector::new(distance * progress, 0.0);
		renderer.with_layer(*viewport, |renderer| {
			renderer.with_translation(offset, |renderer| {
				self.content.as_widget().draw(
					&tree.children[0],
					renderer,
					theme,
					style,
					layout,
					mouse::Cursor::Unavailable,
					&(*viewport - offset),
				);
			});
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::task_bulk::Action;
	use crate::ui::button;
	use iced::widget::text;
	use std::time::Duration;

	fn landed(since: Instant) -> bool {
		let card = button(text("Card")).on_press(Message::Ignored);
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			iced::Size::new(300.0, 100.0),
			swipe(card, since, true, Message::TaskBulk(Action::Landed)),
		);
		// Even clicked, a card on its way out does nothing.
		ui.point_at(iced::Point::new(10.0, 10.0));
		ui.simulate(iced_test::simulator::click());
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(!messages.iter().any(|m| matches!(m, Message::Ignored)));
		messages
			.iter()
			.any(|m| matches!(m, Message::TaskBulk(Action::Landed)))
	}

	#[test]
	fn a_card_says_so_once_it_is_off_the_pile() {
		assert!(!landed(Instant::now() + Duration::from_secs(60)));
		assert!(landed(
			Instant::now().checked_sub(Duration::from_secs(1)).unwrap()
		));
	}
}

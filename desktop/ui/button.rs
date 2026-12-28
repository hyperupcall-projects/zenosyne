//! The app's button: iced's, but springy. It gives when pressed, springs back
//! past its size when let go, and rises a little under the pointer if it stands
//! off the page.
//!
//! Views import this in place of `iced::widget::button`, whose styles and
//! statuses it passes on, so that no button is stiff by accident. One that is
//! given no style is [`primary`](super::controls::primary), where iced's own
//! would be flat and square.

use std::rc::Rc;

pub use iced::widget::button::*;

use iced::{Element, Length, Padding, Renderer, Theme};

use super::motion;

pub fn button<'a, Message>(
	content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Button<'a, Message> {
	Button {
		inner: iced::widget::button(content),
		springs: false,
		raised: Box::new(|_| false),
	}
	.style(super::controls::primary)
}

pub struct Button<'a, Message> {
	inner: iced::widget::Button<'a, Message, Theme, Renderer>,
	springs: bool,
	/// Whether it casts a shadow under the pointer. One that does not lies flat
	/// in what is around it, such as a row in a card, and would cover the edge
	/// above it if it rose.
	raised: Box<dyn Fn(&Theme) -> bool + 'a>,
}

impl<'a, Message> Button<'a, Message> {
	pub fn width(mut self, width: impl Into<Length>) -> Self {
		self.inner = self.inner.width(width);
		self
	}

	pub fn height(mut self, height: impl Into<Length>) -> Self {
		self.inner = self.inner.height(height);
		self
	}

	pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
		self.inner = self.inner.padding(padding);
		self
	}

	pub fn clip(mut self, clip: bool) -> Self {
		self.inner = self.inner.clip(clip);
		self
	}

	pub fn on_press(mut self, message: Message) -> Self {
		self.inner = self.inner.on_press(message);
		self.springs = true;
		self
	}

	pub fn on_press_with(mut self, message: impl Fn() -> Message + 'a) -> Self {
		self.inner = self.inner.on_press_with(message);
		self.springs = true;
		self
	}

	pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
		self.springs = message.is_some();
		self.inner = self.inner.on_press_maybe(message);
		self
	}

	/// Whether it moves although it has no message of its own: what is around
	/// it, such as a card that can also be dragged, answers the press.
	pub fn springs(mut self, springs: bool) -> Self {
		self.springs = springs;
		self
	}

	#[must_use]
	pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self {
		let style = Rc::new(style);
		let pointed = Rc::clone(&style);
		self.raised = Box::new(move |theme| casts_shadow(&pointed(theme, Status::Hovered)));
		self.inner = self.inner.style(move |theme, status| style(theme, status));
		self
	}
}

fn casts_shadow(style: &Style) -> bool {
	style.shadow.color.a > 0.0
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
	fn from(button: Button<'a, Message>) -> Self {
		motion::springy(button.inner, button.springs, button.raised)
	}
}

#[cfg(test)]
mod tests {
	use iced::{Size, Theme};
	use iced_test::Simulator;

	use super::{Button, button};
	use crate::ui::controls;

	#[test]
	fn a_button_without_a_style_looks_like_the_primary_one() {
		let directory = tempfile::tempdir().unwrap();
		let drawn = |button: Button<'static, ()>, name: &str| {
			let content = iced::widget::container(button.on_press(())).padding(12);
			Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(120.0, 60.0),
				content,
			)
			.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(directory.path().join(name))
			.unwrap()
		};
		// The first picture under a name is saved, and the next compared to it.
		assert!(drawn(button("Close").style(controls::primary), "primary"));
		assert!(drawn(button("Close"), "primary"));
		assert!(!drawn(
			button("Close").style(iced::widget::button::primary),
			"primary"
		));
	}
}

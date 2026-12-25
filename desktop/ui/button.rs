//! The app's button: iced's, but springy. It gives when pressed, springs back
//! past its size when let go, and rises a little under the pointer.
//!
//! Views import this in place of `iced::widget::button`, whose styles and
//! statuses it passes on, so that no button is stiff by accident.

pub use iced::widget::button::*;

use iced::{Element, Length, Padding, Renderer, Theme};

use super::motion;

pub fn button<'a, Message>(
	content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Button<'a, Message> {
	Button {
		inner: iced::widget::button(content),
		enabled: false,
	}
}

pub struct Button<'a, Message> {
	inner: iced::widget::Button<'a, Message, Theme, Renderer>,
	enabled: bool,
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
		self.enabled = true;
		self
	}

	pub fn on_press_with(mut self, message: impl Fn() -> Message + 'a) -> Self {
		self.inner = self.inner.on_press_with(message);
		self.enabled = true;
		self
	}

	pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
		self.enabled = message.is_some();
		self.inner = self.inner.on_press_maybe(message);
		self
	}

	#[must_use]
	pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self {
		self.inner = self.inner.style(style);
		self
	}
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
	fn from(button: Button<'a, Message>) -> Self {
		motion::springy(button.inner, button.enabled)
	}
}

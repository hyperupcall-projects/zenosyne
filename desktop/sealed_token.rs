//! The settings fields for a token kept sealed in the shared settings (the
//! OpenRouter and Mapbox tokens): the token, the password it is encrypted
//! with, and Save. See `zenosyne_core::sealed`.

use iced::widget::{button, column, text};
use iced::{Element, Task};
use zenosyne_core::sealed::{self, Reveal, Token};

/// Text kept out of debug output, including messages.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str("[REDACTED]")
	}
}

/// What has been typed, and what the last Save said.
#[derive(Debug)]
pub struct Entry {
	token: Token,
	pub value: Secret,
	pub password: Secret,
	pub status: Option<Result<&'static str, String>>,
	pub busy: bool,
}

const LOCKED: &str =
	"A token was saved on another device. Enter its password and press Save to unlock it here.";

impl Entry {
	/// The fields for `token`, starting from what is saved.
	pub fn new(token: Token) -> Self {
		let saved = sealed::read(token);
		Self {
			token,
			status: (saved == Reveal::Locked).then_some(Ok(LOCKED)),
			value: Secret(saved.token().unwrap_or_default()),
			password: Secret::default(),
			busy: false,
		}
	}

	/// Saves, removes or unlocks, as [`sealed::submit`] does, off the UI
	/// thread since deriving the key is slow on purpose.
	pub fn submit(&mut self) -> Task<Result<&'static str, String>> {
		if self.busy {
			return Task::none();
		}
		self.busy = true;
		let (token, value, password) = (self.token, self.value.0.clone(), self.password.0.clone());
		crate::blocking::run(move || sealed::submit(token, &value, &password))
	}

	/// Takes in what Save did.
	pub fn submitted(&mut self, result: Result<&'static str, String>) {
		self.busy = false;
		if result.is_ok() {
			let saved = sealed::read(self.token);
			self.value = Secret(saved.token().unwrap_or_default());
			self.password = Secret::default();
		}
		self.status = Some(result);
	}

	pub fn view<'a, M: Clone + 'a>(
		&'a self,
		size: f32,
		spacing: f32,
		on_value: impl Fn(Secret) -> M + 'a,
		on_password: impl Fn(Secret) -> M + 'a,
		on_save: M,
	) -> Element<'a, M> {
		use crate::ui::controls::text_input;
		let label = |value| text(value).size(size);
		let mut fields = column![
			text_input("Token", &self.value.0)
				.size(size)
				.secure(true)
				.on_input(move |value| on_value(Secret(value))),
			label("Encryption password"),
			text_input("Password", &self.password.0)
				.size(size)
				.secure(true)
				.on_input(move |value| on_password(Secret(value)))
				.on_submit(on_save.clone()),
			button(label(if self.busy { "Saving…" } else { "Save" }).center())
				.on_press_maybe((!self.busy).then_some(on_save))
				.style(crate::ui::controls::primary),
		]
		.spacing(spacing);
		match &self.status {
			Some(Ok(message)) => fields = fields.push(label(message).style(text::secondary)),
			Some(Err(message)) => fields = fields.push(label(message).style(text::danger)),
			None => {}
		}
		fields.into()
	}
}

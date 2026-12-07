//! Settings controls for the shared tokens and their device-local password.

use iced::widget::{button, column, text};
use iced::{Element, Fill, Task};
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
	pub draft: Option<Secret>,
	saved: Secret,
	locked: bool,
	pub status: Option<Result<&'static str, String>>,
	pub busy: bool,
}

impl Entry {
	/// The fields for `token`, starting from what is saved.
	pub fn new(token: Token) -> Self {
		let mut entry = Self {
			token,
			draft: None,
			saved: Secret::default(),
			locked: false,
			status: None,
			busy: false,
		};
		entry.refresh();
		entry
	}

	pub fn refresh(&mut self) {
		let saved = sealed::read(self.token);
		self.locked = saved == Reveal::Locked;
		self.saved = Secret(saved.token().unwrap_or_default());
	}

	/// Deriving the key is deliberately slow, so save off the UI thread.
	pub fn submit(&mut self) -> Task<Result<&'static str, String>> {
		if self.busy {
			return Task::none();
		}
		let Some(value) = self.draft.clone() else {
			return Task::none();
		};
		self.busy = true;
		let token = self.token;
		crate::blocking::run(move || sealed::submit_token(token, &value.0))
	}

	/// Takes in what Save did.
	pub fn submitted(&mut self, result: Result<&'static str, String>) {
		self.busy = false;
		if result.is_ok() {
			self.draft = None;
			self.refresh();
		}
		self.status = Some(result);
	}

	pub fn view<'a, M: Clone + 'a>(
		&'a self,
		size: f32,
		spacing: f32,
		on_value: impl Fn(Secret) -> M + 'a,
		on_save: M,
	) -> Element<'a, M> {
		use crate::ui::controls::text_input;
		let placeholder = if self.locked { "Locked token" } else { "Token" };
		let mut input = text_input(placeholder, &self.draft.as_ref().unwrap_or(&self.saved).0)
			.size(size)
			.secure(true);
		if !self.busy {
			input = input
				.on_input(move |value| on_value(Secret(value)))
				.on_submit(on_save.clone());
		}
		column![
			input,
			save_button(size, self.busy, self.draft.is_some().then_some(on_save)),
		]
		.extend(status(&self.status, size))
		.spacing(spacing)
		.into()
	}
}

#[derive(Debug, Default)]
pub struct PasswordEntry {
	pub draft: Secret,
	status: Option<Result<&'static str, String>>,
	busy: bool,
}

impl PasswordEntry {
	pub fn submit(&mut self) -> Task<Result<&'static str, String>> {
		if self.busy || self.draft.0.is_empty() {
			return Task::none();
		}
		self.busy = true;
		let password = self.draft.clone();
		crate::blocking::run(move || sealed::submit_password(&password.0))
	}

	pub fn submitted(&mut self, result: Result<&'static str, String>) {
		self.busy = false;
		if result.is_ok() {
			self.draft = Secret::default();
		}
		self.status = Some(result);
	}

	pub fn view<'a>(&'a self, size: f32, spacing: f32) -> Element<'a, crate::app::Message> {
		use crate::app::{Message, SettingsMessage};
		use crate::ui::controls::{text_input, with_info};
		let save = Message::Settings(SettingsMessage::SaveEncryptionPassword);
		let mut input = text_input("Password", &self.draft.0)
			.id("settings-encryption-password")
			.size(size)
			.secure(true);
		if !self.busy {
			input = input
				.on_input(|value| {
					Message::Settings(SettingsMessage::EncryptionPassword(Secret(value)))
				})
				.on_submit(save.clone());
		}
		column![
			with_info(
				text("Encryption password").size(size).width(Fill),
				sealed::PASSWORD_INFO,
				size
			),
			input,
			save_button(size, self.busy, (!self.draft.0.is_empty()).then_some(save)),
		]
		.extend(status(&self.status, size))
		.spacing(spacing)
		.into()
	}
}

fn save_button<'a, M: Clone + 'a>(size: f32, busy: bool, save: Option<M>) -> Element<'a, M> {
	button(
		text(if busy { "Saving…" } else { "Save" })
			.size(size)
			.center(),
	)
	.on_press_maybe(save.filter(|_| !busy))
	.style(crate::ui::controls::primary)
	.into()
}

fn status<'a, M: 'a>(
	status: &'a Option<Result<&'static str, String>>,
	size: f32,
) -> Option<Element<'a, M>> {
	status.as_ref().map(|result| match result {
		Ok(message) => text(*message).size(size).style(text::success).into(),
		Err(message) => text(message).size(size).style(text::danger).into(),
	})
}

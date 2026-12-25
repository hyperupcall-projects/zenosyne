//! Settings controls for the shared tokens and their device-local password.

use std::time::{Duration, Instant};

use crate::ui::button;
use iced::widget::{column, row, text};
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

/// How long a typed token waits before it saves, unless typed in again.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// What the service last said about the saved token.
#[derive(Debug)]
enum Check {
	/// Not asked yet, or asked about a token that is no longer saved.
	Unasked,
	Asking(Secret),
	Answered(Secret, Result<(), String>),
}

/// What has been typed, whether it saved, and whether the saved token works.
/// What is typed saves by itself shortly after typing stops.
#[derive(Debug)]
pub struct Entry {
	token: Token,
	draft: Option<Secret>,
	/// When the draft saves, unless typed in again first.
	save_at: Option<Instant>,
	/// The draft being saved, while it is.
	saving: Option<Secret>,
	saved: Secret,
	locked: bool,
	/// Why the last save failed.
	error: Option<String>,
	check: Check,
}

impl Entry {
	/// The fields for `token`, starting from what is saved.
	pub fn new(token: Token) -> Self {
		let mut entry = Self {
			token,
			draft: None,
			save_at: None,
			saving: None,
			saved: Secret::default(),
			locked: false,
			error: None,
			check: Check::Unasked,
		};
		entry.refresh();
		entry
	}

	pub fn refresh(&mut self) {
		let saved = sealed::read(self.token);
		self.locked = saved == Reveal::Locked;
		self.saved = Secret(saved.token().unwrap_or_default());
	}

	/// Takes in what was typed, to save once typing stops.
	pub fn edit(&mut self, value: Secret) {
		self.draft = Some(value);
		self.save_at = Some(Instant::now() + SAVE_DELAY);
		self.error = None;
	}

	/// Whether a draft is waiting to save, so something should call
	/// [`Entry::save_due`] until it has.
	pub fn waiting(&self) -> bool {
		self.saving.is_none() && self.save_at.is_some()
	}

	/// Saves the draft once typing has stopped for a moment. Deriving the key
	/// is deliberately slow, so this saves off the UI thread.
	pub fn save_due(&mut self) -> Task<Result<&'static str, String>> {
		if !self.waiting() || self.save_at.is_some_and(|at| at > Instant::now()) {
			return Task::none();
		}
		self.save_at = None;
		let Some(value) = self.draft.clone() else {
			return Task::none();
		};
		// A locked token reads as empty here, so clearing the field leaves
		// it alone rather than removing it for every device.
		if value.0.trim() == self.saved.0.trim() {
			self.draft = None;
			return Task::none();
		}
		self.saving = Some(value.clone());
		let token = self.token;
		crate::blocking::run(move || sealed::submit_token(token, &value.0))
	}

	/// Takes in what saving did. Anything typed meanwhile saves next.
	pub fn submitted(&mut self, result: Result<&'static str, String>) {
		let saved = self.saving.take();
		match result {
			Ok(_) => {
				if self.draft == saved {
					self.draft = None;
				}
				self.refresh();
			}
			Err(message) => self.error = Some(message),
		}
	}

	/// Forgets what the service said, so [`Entry::check`] asks again.
	pub fn recheck(&mut self) {
		if let Check::Answered(..) = self.check {
			self.check = Check::Unasked;
		}
	}

	/// Asks the service whether the saved token works, unless it has been
	/// asked about this token already. Off the UI thread.
	pub fn check(&mut self) -> Task<(Secret, Result<(), String>)> {
		let asked = match &self.check {
			Check::Asking(value) | Check::Answered(value, _) => Some(value),
			Check::Unasked => None,
		};
		if self.locked || self.saved.0.trim().is_empty() || asked == Some(&self.saved) {
			return Task::none();
		}
		let value = self.saved.clone();
		self.check = Check::Asking(value.clone());
		let token = self.token;
		let asked = value.clone();
		crate::blocking::run(move || sealed::check(token, &asked.0))
			.map(move |result| (value.clone(), result))
	}

	/// Takes in what the service said about `value`.
	pub fn checked(&mut self, value: Secret, result: Result<(), String>) {
		if matches!(&self.check, Check::Asking(asking) if *asking == value) {
			self.check = Check::Answered(value, result);
		}
	}

	pub fn view<'a, M: Clone + 'a>(
		&'a self,
		size: f32,
		spacing: f32,
		on_value: impl Fn(Secret) -> M + 'a,
	) -> Element<'a, M> {
		use crate::ui::controls::text_input;
		let input = text_input("Token", &self.draft.as_ref().unwrap_or(&self.saved).0)
			.size(size)
			.secure(true)
			.on_input(move |value| on_value(Secret(value)));
		column![input]
			.extend(self.status(size))
			.spacing(spacing)
			.into()
	}

	/// Whether the service took the token now in the field.
	fn works(&self) -> bool {
		self.saving.is_none()
			&& self.error.is_none()
			&& self.draft.is_none()
			&& !self.locked
			&& matches!(&self.check, Check::Answered(value, Ok(())) if *value == self.saved)
	}

	/// The field's label, with a green check after it once the token works.
	pub fn label<'a, M: 'a>(&self, label: &'a str, size: f32) -> Element<'a, M> {
		let mut caption = row![text(label).size(size)]
			.spacing(6)
			.align_y(iced::Center)
			.width(Fill);
		if self.works() {
			caption = caption.push(text("✔").size(size).style(text::success));
		}
		caption.into()
	}

	/// Why the saved token fails, or did not save. A working token shows
	/// only as the check in [`Entry::label`].
	fn status<'a, M: 'a>(&'a self, size: f32) -> Option<Element<'a, M>> {
		let line = |message: String, style: fn(&iced::Theme) -> text::Style| {
			Some(text(message).size(size).style(style).into())
		};
		if self.saving.is_some() {
			return line("Saving…".into(), text::secondary);
		}
		if let Some(message) = &self.error {
			return line(message.clone(), text::danger);
		}
		if self.draft.is_some() {
			return None;
		}
		if self.locked {
			return line(sealed::LOCKED.into(), text::danger);
		}
		if self.saved.0.trim().is_empty() {
			return None;
		}
		match &self.check {
			Check::Answered(value, Ok(())) if *value == self.saved => None,
			Check::Answered(value, Err(reason)) if *value == self.saved => {
				line(sealed::fails(reason), text::danger)
			}
			_ => line("Checking the token…".into(), text::secondary),
		}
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

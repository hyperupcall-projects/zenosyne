//! The address and password of the sync server, in Settings.

use iced::widget::{column, text};
use iced::{Element, Fill, Task};
use zenosyne_core::config::DatabaseSyncSettings;
use zenosyne_core::database_sync::{self, SERVER_INFO};

use crate::sealed_token::Secret;

/// Something typed or pressed, or what came of it.
#[derive(Debug, Clone)]
pub enum Change {
	Url(String),
	Password(Secret),
	Connect,
	/// The settings as saved, or why they were not.
	Done(Result<DatabaseSyncSettings, String>),
}

/// What has been typed. Nothing is saved until the server has answered.
#[derive(Debug, Default)]
pub struct Entry {
	/// The address typed, once it has been changed.
	url: Option<String>,
	password: Secret,
	busy: bool,
	error: Option<String>,
}

impl Entry {
	pub fn update(&mut self, settings: &DatabaseSyncSettings, change: Change) -> Task<Change> {
		if self.busy && !matches!(change, Change::Done(_)) {
			return Task::none();
		}
		self.error = None;
		match change {
			Change::Url(url) => self.url = Some(url),
			Change::Password(password) => self.password = password,
			Change::Connect => {
				self.busy = true;
				let url = self.url(settings).to_owned();
				let password = self.password.clone();
				return crate::blocking::run(move || database_sync::use_server(&url, &password.0))
					.map(Change::Done);
			}
			Change::Done(Ok(_)) => *self = Self::default(),
			Change::Done(Err(error)) => {
				self.busy = false;
				self.error = Some(error);
			}
		}
		Task::none()
	}

	fn url<'a>(&'a self, settings: &'a DatabaseSyncSettings) -> &'a str {
		self.url.as_deref().unwrap_or(&settings.zenosyne_server_url)
	}

	pub fn view<'a>(
		&'a self,
		settings: &'a DatabaseSyncSettings,
		size: f32,
		spacing: f32,
	) -> Element<'a, crate::app::Message> {
		use crate::app::{Message, SettingsMessage};
		use crate::ui::controls::{action_button, text_input, with_info};
		let send = |change| Message::Settings(SettingsMessage::SyncServer(change));

		let saved = !settings.zenosyne_server_url.is_empty();
		let mut url = text_input("https://sync.example.com", self.url(settings)).size(size);
		let mut password = text_input(
			if saved { "Leave blank to keep it" } else { "" },
			&self.password.0,
		)
		.size(size)
		.secure(true);
		let mut connect = action_button(
			text(if self.busy {
				"Connecting…"
			} else {
				"Connect"
			})
			.size(size),
		);
		if !self.busy {
			url = url
				.on_input(move |url| send(Change::Url(url)))
				.on_submit(send(Change::Connect));
			password = password
				.on_input(move |password| send(Change::Password(Secret(password))))
				.on_submit(send(Change::Connect));
			if self.url.is_some() || !self.password.0.is_empty() {
				connect = connect.on_press(send(Change::Connect));
			}
		}
		let outcome = match &self.error {
			Some(error) => text(error).style(text::danger),
			None => text(database_sync::status()),
		};
		column![
			with_info(
				text("Server address").size(size).width(Fill),
				SERVER_INFO,
				size
			),
			url,
			text("Server password").size(size),
			password,
			connect,
			outcome.size(size),
		]
		.spacing(spacing)
		.into()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn what_was_typed_stays_when_the_server_does_not_answer() {
		let settings = DatabaseSyncSettings::default();
		let mut entry = Entry::default();
		let _ = entry.update(&settings, Change::Url("https://a".into()));
		let _ = entry.update(&settings, Change::Password(Secret("word".into())));
		entry.busy = true;
		let _ = entry.update(&settings, Change::Url("ignored while connecting".into()));
		let _ = entry.update(&settings, Change::Done(Err("no answer".into())));
		assert_eq!(entry.url(&settings), "https://a");
		assert_eq!(entry.password.0, "word");
		assert_eq!(entry.error.as_deref(), Some("no answer"));
		assert!(!entry.busy);

		let _ = entry.update(&settings, Change::Done(Ok(settings.clone())));
		assert!(entry.url.is_none() && entry.password.0.is_empty());
	}
}

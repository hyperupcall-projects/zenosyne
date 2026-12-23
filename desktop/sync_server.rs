//! The switch to the Zenosyne sync server, at the bottom of Settings.

use iced::widget::{column, text};
use iced::{Element, Fill, Task};
use zenosyne_core::config::DatabaseSyncSettings;
use zenosyne_core::database_sync::{self, ZENOSYNE_SERVER_INFO};

use crate::sealed_token::Secret;

/// Something done to the switch or its fields, or what came of it.
#[derive(Debug, Clone)]
pub enum Change {
	Switched(bool),
	Url(String),
	Password(Secret),
	Connect,
	/// The settings as saved, or why they were not.
	Done(Result<DatabaseSyncSettings, String>),
}

/// The switch and what has been typed below it. Nothing is saved until the
/// server has answered.
#[derive(Debug, Default)]
pub struct Entry {
	/// Switched on, but not connected yet.
	open: bool,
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
			Change::Switched(true) => self.open = true,
			Change::Switched(false) => {
				*self = Self::default();
				if settings.zenosyne_server {
					self.busy = true;
					return crate::blocking::run(database_sync::use_turso).map(Change::Done);
				}
			}
			Change::Url(url) => self.url = Some(url),
			Change::Password(password) => self.password = password,
			Change::Connect => {
				self.busy = true;
				let url = self.url(settings).to_owned();
				let password = self.password.clone();
				return crate::blocking::run(move || {
					database_sync::use_zenosyne_server(&url, &password.0)
				})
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
		use crate::ui::controls::{action_button, text_input, toggler, with_info};
		let send = |change| Message::Settings(SettingsMessage::SyncServer(change));

		let on = settings.zenosyne_server;
		let mut switch = toggler(on || self.open)
			.label("Use the Zenosyne sync server")
			.text_size(size)
			.width(Fill);
		if !self.busy {
			switch = switch.on_toggle(move |on| send(Change::Switched(on)));
		}
		let mut content = column![with_info(switch, ZENOSYNE_SERVER_INFO, size)].spacing(spacing);
		if on || self.open {
			let mut url = text_input("https://sync.example.com", self.url(settings)).size(size);
			let mut password = text_input(
				if on { "Leave blank to keep it" } else { "" },
				&self.password.0,
			)
			.size(size)
			.secure(true);
			let typed = self.url.is_some() || !self.password.0.is_empty();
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
				if !on || typed {
					connect = connect.on_press(send(Change::Connect));
				}
			}
			content = content
				.push(text("Server address").size(size))
				.push(url)
				.push(text("Server password").size(size))
				.push(password)
				.push(connect);
		}
		if let Some(error) = &self.error {
			content = content.push(text(error).size(size).style(text::danger));
		} else if on {
			content = content.push(text(database_sync::status()).size(size));
		} else if self.open {
			content = content
				.push(text("This device keeps using Turso until it has connected.").size(size));
		}
		content.into()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nothing_is_saved_by_the_switch_alone() {
		let settings = DatabaseSyncSettings::default();
		let mut entry = Entry::default();
		let _ = entry.update(&settings, Change::Switched(true));
		assert!(entry.open && !entry.busy);
		let _ = entry.update(&settings, Change::Url("https://a".into()));
		let _ = entry.update(&settings, Change::Switched(false));
		assert!(!entry.open && !entry.busy && entry.url.is_none());
	}

	#[test]
	fn what_was_typed_stays_when_the_server_does_not_answer() {
		let settings = DatabaseSyncSettings::default();
		let mut entry = Entry::default();
		let _ = entry.update(&settings, Change::Switched(true));
		let _ = entry.update(&settings, Change::Url("https://a".into()));
		let _ = entry.update(&settings, Change::Password(Secret("word".into())));
		entry.busy = true;
		let _ = entry.update(&settings, Change::Url("ignored while connecting".into()));
		let _ = entry.update(&settings, Change::Done(Err("no answer".into())));
		assert_eq!(entry.url(&settings), "https://a");
		assert_eq!(entry.password.0, "word");
		assert_eq!(entry.error.as_deref(), Some("no answer"));
		assert!(entry.open && !entry.busy);

		let _ = entry.update(&settings, Change::Done(Ok(settings.clone())));
		assert!(!entry.open && entry.password.0.is_empty());
	}
}

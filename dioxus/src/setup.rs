//! First-run setup: one page for each thing the app needs from outside
//! itself, from the Google OAuth client to the notes folder.
//!
//! Where the person is, and what they have typed but not yet saved, is kept
//! in `setup.json` beside the secrets, after every change. Leaving the app
//! halfway through therefore reopens the same page with the same text, and
//! the app proper only opens once every required page is done.
//!
//! The pages are explained at length in `docs/setup.md`; each page links to
//! its own section there.

use std::collections::BTreeMap;
use std::path::PathBuf;

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use zenosyne_core::config::Config;
use zenosyne_core::sealed::{self, Token};

use crate::day::{self, Theme};

const DOCS: &str = "https://github.com/hyperupcall-projects/zenosyne/blob/main/docs/setup.md";

/// The pages, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
	Welcome,
	Sync,
	/// The password the Google sign-in and the Mapbox and OpenRouter tokens
	/// are encrypted with. Asked once sync has brought them, and before they
	/// are needed, so that another device's sign-in and tokens open here.
	Encryption,
	GoogleClient,
	GoogleSignIn,
	Notes,
	Mapbox,
	OpenRouter,
	Notifications,
	PowerButton,
	Done,
}

impl Step {
	pub const ALL: [Step; 11] = [
		Step::Welcome,
		Step::Sync,
		Step::Encryption,
		Step::GoogleClient,
		Step::GoogleSignIn,
		Step::Notes,
		Step::Mapbox,
		Step::OpenRouter,
		Step::Notifications,
		Step::PowerButton,
		Step::Done,
	];

	/// What `setup.json` calls the page. Stable, unlike its position.
	fn id(self) -> &'static str {
		match self {
			Step::Welcome => "welcome",
			Step::GoogleClient => "google-client",
			Step::GoogleSignIn => "google-sign-in",
			Step::Sync => "database-sync",
			Step::Notes => "notes-folder",
			Step::Encryption => "encryption-password",
			Step::Mapbox => "mapbox",
			Step::OpenRouter => "openrouter",
			Step::Notifications => "notifications",
			Step::PowerButton => "power-button",
			Step::Done => "done",
		}
	}

	/// The page called `id`, or the first one for anything unknown.
	fn parse(id: &str) -> Self {
		Self::ALL
			.into_iter()
			.find(|step| step.id() == id)
			.unwrap_or(Step::Welcome)
	}

	fn index(self) -> usize {
		Self::ALL.iter().position(|step| *step == self).unwrap_or(0)
	}

	/// The power button page is only for phones.
	fn available(self) -> bool {
		self != Step::PowerButton || crate::assist::SUPPORTED
	}

	/// The pages this device walks through, in order.
	fn shown() -> impl Iterator<Item = Step> {
		Self::ALL.into_iter().filter(|step| step.available())
	}

	fn next(self) -> Self {
		Self::ALL[self.index() + 1..]
			.iter()
			.copied()
			.find(|step| step.available())
			.unwrap_or(Step::Done)
	}

	fn previous(self) -> Self {
		Self::ALL[..self.index()]
			.iter()
			.rev()
			.copied()
			.find(|step| step.available())
			.unwrap_or(Step::Welcome)
	}

	fn title(self) -> &'static str {
		match self {
			Step::Welcome => "Welcome to Zenosyne",
			Step::GoogleClient => "Google Cloud OAuth client",
			Step::GoogleSignIn => "Sign in to Google",
			Step::Sync => "Turso databasee sync",
			Step::Notes => "Notes folder",
			Step::Encryption => "Encryption password",
			Step::Mapbox => "Mapbox",
			Step::OpenRouter => "OpenRouter",
			Step::Notifications => "Notifications",
			Step::PowerButton => "Power button",
			Step::Done => "Done!",
		}
	}

	/// Pages that can be skipped.
	fn optional(self) -> bool {
		matches!(
			self,
			Step::Encryption
				| Step::Mapbox
				| Step::OpenRouter
				| Step::Notifications
				| Step::PowerButton
		)
	}

	/// Its section of `docs/setup.md`.
	fn docs(self) -> Option<(&'static str, String)> {
		let (label, anchor) = match self {
			Step::Welcome | Step::Done => return None,
			Step::GoogleClient => ("a Google Cloud OAuth client", "google-cloud-oauth-client"),
			Step::GoogleSignIn => ("Google sign-in", "google-sign-in"),
			Step::Sync => ("Turso database sync", "database-sync"),
			Step::Notes => ("a notes folder", "notes-folder"),
			Step::Encryption => ("the encryption password", "encryption-password-optional"),
			Step::Mapbox => ("Mapbox", "mapbox-optional"),
			Step::OpenRouter => ("OpenRouter", "openrouter-optional"),
			Step::Notifications => ("notifications", "notifications-optional"),
			Step::PowerButton => ("the power button", "power-button-optional"),
		};
		Some((label, format!("{DOCS}#{anchor}")))
	}
}

/// Draft keys: what is typed on a page before it is saved.
mod keys {
	pub const CLIENT_ID: &str = "client_id";
	pub const CLIENT_SECRET: &str = "client_secret";
	pub const SYNC_URL: &str = "sync_url";
	/// The sync URL that last connected, so a test survives a restart.
	pub const SYNC_TESTED: &str = "sync_tested";
	/// [`YES`] when the URL is of a Zenosyne sync server, not of Turso.
	pub const SYNC_ZENOSYNE: &str = "sync_zenosyne";
	/// The password of that server. Forgotten once it is saved.
	pub const SYNC_PASSWORD: &str = "sync_password";
	pub const YES: &str = "yes";
	pub const MAPBOX: &str = "mapbox";
	pub const OPENROUTER: &str = "openrouter";
	/// The password the tokens are encrypted with. One opens both. Forgotten
	/// once it is saved, since the device then keeps it with its secrets.
	pub const TOKEN_PASSWORD: &str = "token_password";
}

/// How far setup has got on this device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
	/// The page last shown, by [`Step::id`].
	pub step: String,
	pub finished: bool,
	/// What was typed on each page, by the names in [`keys`].
	pub drafts: BTreeMap<String, String>,
}

/// `setup.json`, kept next to the secrets since drafts can hold them.
fn path() -> Option<PathBuf> {
	let directories = zenosyne_core::config::project_dirs()?;
	Some(
		directories
			.state_dir()
			.unwrap_or_else(|| directories.data_local_dir())
			.join("setup.json"),
	)
}

/// Whether this device was set up before setup existed, so a person
/// updating the app is not walked through it again.
fn already_configured(config: &Config) -> bool {
	!config.calendar.client_id.trim().is_empty()
		&& day::signed_in()
		&& config.database_sync.server().is_some()
		&& !config.notes.is_empty()
}

impl Progress {
	pub fn load() -> Self {
		let Some(path) = path() else {
			return Self::default();
		};
		match std::fs::read(&path) {
			Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
				log::warn!("could not read {}: {error}", path.display());
				Self::default()
			}),
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
				let progress = Self {
					finished: already_configured(&day::load_config()),
					..Self::default()
				};
				if progress.finished {
					progress.save();
				}
				progress
			}
			Err(error) => {
				log::warn!("could not read {}: {error}", path.display());
				Self::default()
			}
		}
	}

	fn save(&self) {
		let Some(path) = path() else {
			return;
		};
		let result = path
			.parent()
			.map_or(Ok(()), std::fs::create_dir_all)
			.and_then(|()| serde_json::to_vec_pretty(self).map_err(std::io::Error::other))
			.and_then(|bytes| {
				zenosyne_core::fsutil::write_atomic(
					&path,
					&bytes,
					zenosyne_core::fsutil::Kind::Private,
				)
			});
		if let Err(error) = result {
			log::warn!("could not save the setup progress: {error}");
		}
	}

	/// Starts setup over from the first page, as Settings → Run setup does.
	pub fn restart() {
		Self::default().save();
	}

	fn draft(&self, key: &str) -> String {
		self.drafts.get(key).cloned().unwrap_or_default()
	}

	/// Fills the drafts of `step` from what is saved, which can have arrived
	/// from the desktop by database sync, while none of them has been typed.
	fn prefill(&mut self, step: Step, config: &Config) {
		let saved: Vec<(&str, String)> = match step {
			Step::GoogleClient => vec![
				(keys::CLIENT_ID, config.calendar.client_id.clone()),
				(keys::CLIENT_SECRET, config.calendar.client_secret.clone()),
			],
			Step::Sync if config.database_sync.zenosyne_server => vec![
				(keys::SYNC_ZENOSYNE, keys::YES.into()),
				(
					keys::SYNC_URL,
					config.database_sync.zenosyne_server_url.clone(),
				),
			],
			Step::Sync => vec![(keys::SYNC_URL, config.database_sync.url.clone())],
			Step::Mapbox => vec![(keys::MAPBOX, saved_token(Token::Mapbox))],
			Step::OpenRouter => vec![(keys::OPENROUTER, saved_token(Token::OpenRouter))],
			_ => Vec::new(),
		};
		let untouched = saved
			.iter()
			.all(|(key, _)| self.draft(key).trim().is_empty());
		for (key, value) in saved {
			if untouched && !value.trim().is_empty() {
				self.drafts.insert(key.to_owned(), value);
			}
		}
	}
}

/// The `finished` flag the app opens on, so Settings can run setup again.
#[derive(Clone, Copy)]
pub struct Finished(pub Signal<bool>);

fn saved_token(token: Token) -> String {
	sealed::read(token).token().unwrap_or_default()
}

/// What the encryption password page and the token pages need to know
/// about the tokens on this device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tokens {
	/// This device keeps an encryption password.
	password: bool,
	/// Another device saved a token, encrypted.
	synced: bool,
	/// The token of the page shown is saved but does not open here.
	locked: bool,
}

impl Tokens {
	fn load(step: Step) -> Self {
		let token = match step {
			Step::Mapbox => Some(Token::Mapbox),
			Step::OpenRouter => Some(Token::OpenRouter),
			_ => None,
		};
		Self {
			password: sealed::password().is_some(),
			synced: sealed::any_sealed(),
			locked: token.is_some_and(|token| sealed::read(token) == sealed::Reveal::Locked),
		}
	}
}

/// Keeps the password typed on the encryption password page on this device,
/// after checking that it opens the tokens other devices saved. Nothing
/// typed is fine once the device has a password.
fn save_password(progress: &Progress) -> Result<(), String> {
	let password = progress.draft(keys::TOKEN_PASSWORD);
	if password.is_empty() {
		return match sealed::password() {
			Some(_) => Ok(()),
			None => Err("Enter the encryption password, or press Skip to sign in to Google here and go without the Mapbox and OpenRouter tokens.".into()),
		};
	}
	sealed::submit_password(&password).map(|_| ())
}

/// Saves the token typed on a token page, encrypted with the password from
/// the page before. Nothing typed, or the saved token left as it is, skips
/// the page.
fn save_token(token: Token, progress: &Progress, key: &str) -> Result<(), String> {
	let value = progress.draft(key);
	let value = value.trim();
	if value.is_empty() || value == saved_token(token) {
		return Ok(());
	}
	if sealed::password().is_none() {
		return Err("Go back and enter the encryption password first, since the token is saved encrypted with it. Or clear the token to skip this page.".into());
	}
	sealed::submit_token(token, value).map(|_| ())
}

const TESTING: &str = "Testing the connection…";
const SYNCING: &str = "Syncing the database…";

/// How long the first sync may take before setup gives up on it.
const FIRST_SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

/// Saves `url` as the Turso server and waits for the first sync with it to
/// finish, so the pages after this one find what the server shares.
/// Blocking.
fn sync_from_server(url: &str) -> Result<(), String> {
	use zenosyne_core::database_sync;
	let after = database_sync::synced_cycles();
	zenosyne_core::config::save_database_sync_url(url)
		.map_err(|error| format!("Connected, but could not save the URL: {error}"))?;
	if zenosyne_core::config::DatabaseSyncSettings::load().zenosyne_server {
		database_sync::use_turso()?;
	}
	database_sync::wait_for_sync(url, after, FIRST_SYNC_TIMEOUT)
}

/// The same for a Zenosyne sync server, which is tested too.
fn sync_from_zenosyne_server(url: &str, password: &str) -> Result<(), String> {
	use zenosyne_core::database_sync;
	let after = database_sync::synced_cycles();
	let saved = database_sync::use_zenosyne_server(url, password)?;
	database_sync::wait_for_sync(&saved.zenosyne_server_url, after, FIRST_SYNC_TIMEOUT)
}

fn open_link(url: String) {
	spawn(async move {
		let _ = tokio::task::spawn_blocking(move || {
			zenosyne_core::calendar::oauth::open_in_browser(&url)
		})
		.await;
	});
}

/// Saves what `step` asks for, or says why it cannot be left yet.
fn complete(step: Step, progress: &Progress) -> Result<(), String> {
	match step {
		Step::Welcome | Step::Notifications | Step::PowerButton | Step::Done => Ok(()),
		Step::GoogleClient => {
			let secret = progress.draft(keys::CLIENT_SECRET);
			if secret.trim().is_empty() {
				return Err("Enter the Google OAuth client secret.".into());
			}
			day::save_google_client(&progress.draft(keys::CLIENT_ID), &secret).map(|_| ())
		}
		Step::GoogleSignIn => day::signed_in()
			.then_some(())
			.ok_or_else(|| "Sign in with Google first.".into()),
		Step::Sync => {
			let url = progress.draft(keys::SYNC_URL);
			let tested = progress.draft(keys::SYNC_TESTED);
			if url.trim().is_empty() || url.trim() != tested.trim() {
				return Err(
					"Press Connect and sync first: the server has to connect and sync before you can go on.".into(),
				);
			}
			Ok(())
		}
		Step::Notes => {
			if zenosyne_core::config::NotesSettings::load().is_empty() {
				Err("Choose a notes folder first.".into())
			} else {
				Ok(())
			}
		}
		Step::Encryption => save_password(progress),
		Step::Mapbox => save_token(Token::Mapbox, progress, keys::MAPBOX),
		Step::OpenRouter => save_token(Token::OpenRouter, progress, keys::OPENROUTER),
	}
}

/// What a token page says above its field: where the token shown came from,
/// or why none is.
fn token_hint(tokens: Tokens, value: &str) -> Element {
	if tokens.locked {
		return rsx! {
			p { class: "error-text",
				"A token from your other devices is saved but locked. Go back and enter the encryption password to unlock it, or enter a new token."
			}
		};
	}
	if tokens.synced && !value.trim().is_empty() {
		return rsx! {
			p { class: "hint",
				"Unlocked from your other devices with the encryption password. Leave it as it is, or enter another token."
			}
		};
	}
	rsx! {
		p { class: "hint",
			"The token is shared with your other devices, encrypted with the password from the page before. Leave it blank to skip."
		}
	}
}

#[component]
pub fn SetupFlow(on_finish: EventHandler<()>) -> Element {
	let mut config = use_signal(day::load_config);
	let mut progress = use_signal(|| {
		let mut progress = Progress::load();
		let step = Step::parse(&progress.step);
		progress.prefill(step, &day::load_config());
		progress
	});
	// The notes folder page is the one Settings has, which wants the store.
	use_context_provider(crate::notes::NotesStore::new);
	let mut error = use_signal(|| None::<String>);
	let mut busy = use_signal(|| false);
	let mut signed_in = use_signal(day::signed_in);
	// What the sync page is waiting for, while it waits.
	let mut sync_phase = use_signal(|| None::<&'static str>);
	let mut tokens = use_signal(|| Tokens::load(Step::parse(&progress.peek().step)));

	use_effect(move || {
		let name = Theme::load().name();
		let _ = document::eval(&format!(
			"document.documentElement.dataset.theme = '{name}';"
		));
	});

	let step = Step::parse(&progress.read().step);
	let draft = move |key: &str| progress.read().draft(key);
	let mut set_draft = move |key: &'static str, value: String| {
		let mut progress = progress.write();
		progress.drafts.insert(key.to_owned(), value);
		progress.save();
	};
	let mut go = move |to: Step| {
		error.set(None);
		let saved = day::load_config();
		let mut progress = progress.write();
		progress.step = to.id().to_owned();
		progress.prefill(to, &saved);
		progress.save();
		config.set(saved);
		tokens.set(Tokens::load(to));
		// The password page may have opened the sign-in another device shared.
		if to == Step::GoogleSignIn {
			signed_in.set(day::signed_in());
		}
	};
	// Off the UI thread: opening the tokens with a password is slow on purpose.
	let next = move |_| {
		if busy() {
			return;
		}
		let current = Step::parse(&progress.peek().step);
		let typed = progress.peek().clone();
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = tokio::task::spawn_blocking(move || complete(current, &typed))
				.await
				.unwrap_or_else(|error| Err(format!("Setup stopped: {error}")));
			busy.set(false);
			match result {
				Ok(()) => {
					if current == Step::Encryption {
						let mut progress = progress.write();
						progress.drafts.remove(keys::TOKEN_PASSWORD);
						progress.save();
					}
					go(current.next());
				}
				Err(message) => error.set(Some(message)),
			}
		});
	};
	let finish = move |_| {
		let done = Progress {
			step: Step::Done.id().to_owned(),
			finished: true,
			drafts: BTreeMap::new(),
		};
		done.save();
		progress.set(done);
		on_finish.call(());
	};

	let body = match step {
		Step::Welcome => rsx! {
			p { "Zenosyne requires a bit of setup before it can be used. It needs:" }
			ol { class: "setup-list",
				li { "The address of the Turso sync server" }
				li { "Optionally, the encryption password your other devices use, which brings their Google sign-in and Mapbox and OpenRouter tokens" }
				li { "A Google Cloud OAuth client and secret" }
				li { "A folder for Markdown notes" }
				li { "Optionally, notification access and the power button shortcut" }
			}
		},
		Step::GoogleClient => rsx! {
			p { "Calendar, Tasks and contacts come from Google, through an OAuth client in your own Google Cloud project." }
			ol { class: "setup-list",
				li { "In Google Cloud Console, create a project." }
				li { "Enable the Calendar, Tasks, Gmail and People APIs." }
				li { "Configure the OAuth consent screen and add yourself as a test user." }
				li { "Create an OAuth client ID of type " b { "Desktop app" } "." }
				li { "Copy its client ID and client secret here." }
			}
			label { r#for: "setup-client-id", "Client ID" }
			input {
				id: "setup-client-id",
				class: "client-input",
				r#type: "text",
				autocomplete: "off",
				autocapitalize: "off",
				spellcheck: "false",
				placeholder: "1234-abc.apps.googleusercontent.com",
				value: "{draft(keys::CLIENT_ID)}",
				oninput: move |event| set_draft(keys::CLIENT_ID, event.value()),
			}
			label { r#for: "setup-client-secret", "Client secret" }
			input {
				id: "setup-client-secret",
				class: "client-input",
				r#type: "password",
				autocomplete: "off",
				autocapitalize: "off",
				spellcheck: "false",
				placeholder: "GOCSPX-…",
				value: "{draft(keys::CLIENT_SECRET)}",
				oninput: move |event| set_draft(keys::CLIENT_SECRET, event.value()),
			}
		},
		Step::GoogleSignIn => rsx! {
			p { "Sign in with the Google account that has the main calendar and tasks that you want to use." }
			if signed_in() {
				p { class: "setup-ok", "✓ Signed in to Google." }
			}
			div { class: "state-actions",
				button {
					class: if signed_in() { "btn" } else { "btn primary" },
					disabled: busy(),
					onclick: move |_| {
						busy.set(true);
						error.set(None);
						let settings = day::load_config().calendar;
						spawn(async move {
							let result = tokio::task::spawn_blocking(move || day::connect_google(&settings))
								.await
								.map_err(|error| format!("The sign-in worker stopped: {error}"))
								.and_then(|result| result);
							busy.set(false);
							match result {
								Ok(()) => signed_in.set(true),
								Err(message) => error.set(Some(message)),
							}
						});
					},
					if busy() {
						"Waiting for Google…"
					} else if signed_in() {
						"Sign in again"
					} else {
						"Sign in with Google"
					}
				}
			}
		},
		Step::Sync => {
			let url = draft(keys::SYNC_URL);
			let connected = !url.trim().is_empty() && url.trim() == draft(keys::SYNC_TESTED).trim();
			let zenosyne = draft(keys::SYNC_ZENOSYNE) == keys::YES;
			rsx! {
				p { "Every device keeps a local SQLite database that is synced using a sync server: Turso, or Zenosyne's own." }
				label { r#for: "setup-sync-url", "Sync server URL" }
				input {
					id: "setup-sync-url",
					class: "client-input",
					r#type: "url",
					inputmode: "url",
					autocomplete: "off",
					autocapitalize: "off",
					spellcheck: "false",
					placeholder: "https://desktop.tail1234.ts.net:8443",
					value: "{url}",
					oninput: move |event| set_draft(keys::SYNC_URL, event.value()),
				}
				label { class: "checkbox-line",
					input {
						r#type: "checkbox",
						checked: zenosyne,
						disabled: busy(),
						onchange: move |event| {
							let chosen = if event.checked() { keys::YES } else { "" };
							set_draft(keys::SYNC_ZENOSYNE, chosen.into());
							set_draft(keys::SYNC_TESTED, String::new());
						},
					}
					"This is a Zenosyne sync server"
				}
				if zenosyne {
					label { r#for: "setup-sync-password", "Server password" }
					input {
						id: "setup-sync-password",
						class: "client-input",
						r#type: "password",
						autocomplete: "off",
						autocapitalize: "off",
						spellcheck: "false",
						value: "{draft(keys::SYNC_PASSWORD)}",
						oninput: move |event| set_draft(keys::SYNC_PASSWORD, event.value()),
					}
				}
				if let Some(phase) = sync_phase() {
					div { class: "setup-syncing", role: "status",
						div { class: "setup-bar", div { class: "setup-bar-fill" } }
						p { "{phase}" }
						if phase == SYNCING {
							p { class: "hint",
								"Connected! Syncing the database. This may take a while."
							}
						}
					}
				} else if connected {
					p { class: "setup-ok", "✓ Connected and synced." }
				}
				div { class: "state-actions",
					button {
						class: if connected { "btn" } else { "btn primary" },
						disabled: busy() || url.trim().is_empty(),
						onclick: move |_| {
							let url = draft(keys::SYNC_URL).trim().to_owned();
							busy.set(true);
							error.set(None);
							sync_phase.set(Some(TESTING));
							let password = draft(keys::SYNC_PASSWORD);
							spawn(async move {
								let tested = url.clone();
								let result = tokio::task::spawn_blocking(move || {
									// The other kind is tested as it is saved.
									if zenosyne {
										return Ok(());
									}
									zenosyne_core::database_sync::test_connection(&tested)
								})
								.await
								.map_err(|error| format!("The connection test stopped: {error}"))
								.and_then(|result| result);
								let result = match result {
									Ok(()) => {
										sync_phase.set(Some(SYNCING));
										let saved = url.clone();
										tokio::task::spawn_blocking(move || {
											if zenosyne {
												sync_from_zenosyne_server(&saved, &password)
											} else {
												sync_from_server(&saved)
											}
										})
											.await
											.map_err(|error| format!("Syncing stopped: {error}"))
											.and_then(|result| result)
									}
									Err(message) => Err(message),
								};
								busy.set(false);
								sync_phase.set(None);
								match result {
									Ok(()) => {
										set_draft(keys::SYNC_TESTED, url);
										set_draft(keys::SYNC_PASSWORD, String::new());
									}
									Err(message) => error.set(Some(message)),
								}
							});
						},
						if busy() { "Connecting…" } else { "Connect and sync" }
					}
				}
			}
		}
		Step::Notes => rsx! {
			p { "Choose or create a directory to store the app's markdown notes. It is recommended to use "
				b { "Syncthing" }
				" to keep the files in sync."
			}
			p { class: "hint",
				"Create and share the folder in Syncthing first, then choose it here with Choose folder."
			}
			crate::notes::NotesSettings { config, heading: false }
		},
		Step::Encryption => {
			let Tokens {
				password, synced, ..
			} = tokens();
			let typed = draft(keys::TOKEN_PASSWORD);
			rsx! {
				p { "Your Google sign-in and your Mapbox and OpenRouter tokens are shared with your other devices, encrypted with a password that stays on each device." }
				if synced {
					p { class: "hint",
						"They have synced here from your other devices. Enter the password you chose on them to unlock them, so you don't have to sign in or type the tokens in again."
					}
				} else {
					p { class: "hint",
						"Choose a password, and enter the same one on your other devices. Press Skip to sign in to Google on each device and go without Mapbox and OpenRouter."
					}
				}
				label { r#for: "setup-token-password", "Encryption password" }
				input {
					id: "setup-token-password",
					class: "client-input",
					r#type: "password",
					autocomplete: if synced { "current-password" } else { "new-password" },
					autocapitalize: "off",
					spellcheck: "false",
					value: "{typed}",
					oninput: move |event| set_draft(keys::TOKEN_PASSWORD, event.value()),
				}
				if busy() {
					p { class: "hint", role: "status",
						if synced { "Unlocking the tokens…" } else { "Saving the password…" }
					}
				} else if password && typed.is_empty() {
					p { class: "setup-ok", "✓ This device already has the encryption password." }
				}
			}
		}
		Step::Mapbox => {
			let value = draft(keys::MAPBOX);
			rsx! {
				p { "A Mapbox access token lets you search for places and see travel time between events." }
				{token_hint(tokens(), &value)}
				label { r#for: "setup-mapbox", "Mapbox access token" }
				input {
					id: "setup-mapbox",
					class: "client-input",
					r#type: "text",
					autocomplete: "off",
					autocapitalize: "off",
					spellcheck: "false",
					placeholder: "pk.…",
					value: "{value}",
					oninput: move |event| set_draft(keys::MAPBOX, event.value()),
				}
				crate::sealed_token::TokenCheck { token: Token::Mapbox, value: value.clone() }
			}
		}
		Step::OpenRouter => {
			let value = draft(keys::OPENROUTER);
			rsx! {
				p { "An OpenRouter API key lets Zenosyne turn speech and pictures into text, and pull event and task details out of it. Which models to use is set in Settings → AI." }
				{token_hint(tokens(), &value)}
				label { r#for: "setup-openrouter", "OpenRouter API key" }
				input {
					id: "setup-openrouter",
					class: "client-input",
					r#type: "text",
					autocomplete: "off",
					autocapitalize: "off",
					spellcheck: "false",
					placeholder: "sk-or-v1-…",
					value: "{value}",
					oninput: move |event| set_draft(keys::OPENROUTER, event.value()),
				}
				crate::sealed_token::TokenCheck { token: Token::OpenRouter, value: value.clone() }
			}
		}
		Step::Notifications => rsx! {
			p { "Reminders and alarms for events, tasks and bedtime are shown as notifications." }
			if crate::reminders::notifications_blocked() {
				p { class: "error-text", "Notifications are switched off for Zenosyne. Turn them on in Android's settings under Apps → Zenosyne → Notifications." }
			}
			div { class: "state-actions",
				button {
					class: "btn primary",
					onclick: move |_| crate::reminders::request_permission(),
					"Allow notifications"
				}
			}
			h3 { "Sleep alarm access" }
			crate::sleep_alarms::Permissions {}
		},
		Step::PowerButton => rsx! {
			p { "Zenosyne can open when you press and hold the power button, in place of Google's assistant. Turn it on below, then choose Zenosyne as the digital assistant on the page that opens." }
			p { class: "hint",
				"You can turn this on or off later in Settings → Power button."
			}
			crate::assist::PowerButtonSettings { heading: false }
		},
		Step::Done => rsx! {
			p { "Zenosyne is now ready! You have completed setup." }
		},
	};

	let total = Step::shown().count();
	let number = Step::shown().take_while(|each| *each != step).count() + 1;
	let dots = Step::shown().map(|each| {
		let class = if each == step {
			"setup-dot current"
		} else if each.index() < step.index() {
			"setup-dot done"
		} else {
			"setup-dot"
		};
		rsx! { span { key: "{each.id()}", class: class } }
	});
	let docs = step.docs();

	rsx! {
		document::Title { "Zenosyne · Setup" }
		document::Style { {crate::style::FONT_FACE.as_str()} }
		document::Style { {crate::style::STYLESHEET.as_str()} }
		div { class: "app",
			div { class: "state-screen setup-screen",
				div { class: "state-card setup-card", role: "form", aria_label: "Setup",
					div { class: "setup-progress", aria_label: "Step {number} of {total}",
						{dots}
					}
					p { class: "hint",
						"Step {number} of {total}"
						if step.optional() { " · optional" }
					}
					h2 { "{step.title()}" }
					div { class: "client-form setup-body", {body} }
					if let Some((label, url)) = docs {
						p { class: "hint setup-instructions",
							"Instructions on how to setup "
							button {
								class: "link-button",
								onclick: move |_| open_link(url.clone()),
								"{label}"
							}
							"."
						}
					}
					if let Some(message) = error() {
						p { class: "error-text", role: "alert", "{message}" }
					}
					div { class: "state-actions setup-actions",
						if step != Step::Welcome {
							button {
								class: "btn",
								disabled: busy(),
								onclick: move |_| go(step.previous()),
								"Back"
							}
						}
						div { class: "spacer" }
						if step.optional() {
							button {
								class: "btn",
								disabled: busy(),
								onclick: move |_| go(step.next()),
								"Skip"
							}
						}
						if step == Step::Done {
							button { class: "btn primary", onclick: finish, "Finish" }
						} else {
							button {
								class: "btn primary",
								disabled: busy(),
								onclick: next,
								if step == Step::Welcome { "Get started" } else { "Next" }
							}
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_step_reads_back_from_its_id() {
		for step in Step::ALL {
			assert_eq!(Step::parse(step.id()), step);
		}
		assert_eq!(Step::parse("something-removed"), Step::Welcome);
	}

	#[test]
	fn steps_run_in_order_and_stop_at_done() {
		assert_eq!(Step::Welcome.previous(), Step::Welcome);
		assert_eq!(Step::Done.next(), Step::Done);
		let shown: Vec<Step> = Step::shown().collect();
		for pair in shown.windows(2) {
			assert_eq!(pair[0].next(), pair[1]);
			assert_eq!(pair[1].previous(), pair[0]);
		}
	}

	#[test]
	fn the_power_button_page_is_only_shown_on_android() {
		assert_eq!(
			Step::shown().any(|step| step == Step::PowerButton),
			cfg!(target_os = "android")
		);
	}

	#[test]
	fn only_the_optional_services_and_device_shortcuts_can_be_skipped() {
		let optional: Vec<Step> = Step::ALL.into_iter().filter(|s| s.optional()).collect();
		assert_eq!(
			optional,
			[
				Step::Encryption,
				Step::Mapbox,
				Step::OpenRouter,
				Step::Notifications,
				Step::PowerButton
			]
		);
	}

	#[test]
	fn the_sync_page_needs_the_typed_url_to_have_connected() {
		let mut progress = Progress::default();
		progress
			.drafts
			.insert(keys::SYNC_URL.into(), "https://a.example".into());
		assert!(complete(Step::Sync, &progress).is_err());
		progress
			.drafts
			.insert(keys::SYNC_TESTED.into(), "https://b.example".into());
		assert!(complete(Step::Sync, &progress).is_err());
		progress
			.drafts
			.insert(keys::SYNC_TESTED.into(), "https://a.example".into());
		assert!(complete(Step::Sync, &progress).is_ok());
	}

	#[test]
	fn progress_keeps_its_page_and_drafts_through_json() {
		let mut progress = Progress {
			step: Step::Notes.id().into(),
			..Progress::default()
		};
		progress.drafts.insert(keys::CLIENT_ID.into(), "id".into());
		let text = serde_json::to_string(&progress).unwrap();
		let back: Progress = serde_json::from_str(&text).unwrap();
		assert_eq!(back, progress);
		assert_eq!(Step::parse(&back.step), Step::Notes);
	}
}

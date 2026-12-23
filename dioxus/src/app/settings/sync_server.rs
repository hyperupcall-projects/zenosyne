//! The switch to the Zenosyne sync server, at the bottom of Settings.
use super::*;
use zenosyne_core::config::DatabaseSyncSettings;
use zenosyne_core::database_sync::{self, ZENOSYNE_SERVER_INFO};

#[component]
pub(super) fn SyncServer(mut config: Signal<Config>) -> Element {
	let SyncState {
		database_sync_status,
		..
	} = use_context::<SyncState>();
	let on = use_memo(move || config.read().database_sync.zenosyne_server);
	// Switched on, but not connected yet.
	let mut open = use_signal(|| false);
	let mut url = use_signal(|| config.peek().database_sync.zenosyne_server_url.clone());
	let mut password = use_signal(String::new);
	let mut busy = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	// Runs `change`, which waits for the server, and takes up what it saved.
	let run = use_callback(
		move |change: Box<dyn FnOnce() -> Result<DatabaseSyncSettings, String> + Send>| {
			busy.set(true);
			error.set(None);
			spawn(async move {
				let result = tokio::task::spawn_blocking(change)
					.await
					.unwrap_or_else(|error| Err(error.to_string()));
				busy.set(false);
				match result {
					Ok(saved) => {
						url.set(saved.zenosyne_server_url.clone());
						config.write().database_sync = saved;
						password.set(String::new());
						open.set(false);
					}
					Err(message) => error.set(Some(message)),
				}
			});
		},
	);
	let changed = url().trim() != config.read().database_sync.zenosyne_server_url
		|| !password().trim().is_empty();
	rsx! {
		form {
			class: "client-form settings-form sync-server",
			aria_label: "Zenosyne sync server",
			onsubmit: move |event| {
				event.prevent_default();
				if busy() {
					return;
				}
				let (url, password) = (url(), password());
				run.call(Box::new(move || database_sync::use_zenosyne_server(&url, &password)));
			},
			div { class: "settings-title",
				label { class: "checkbox-line",
					input {
						id: "settings-sync-server",
						r#type: "checkbox",
						checked: on() || open(),
						disabled: busy(),
						onchange: move |event| {
							error.set(None);
							open.set(event.checked());
							if !event.checked() && on() {
								run.call(Box::new(database_sync::use_turso));
							}
						},
					}
					"Use the Zenosyne sync server"
				}
				Info { title: "Zenosyne sync server", text: ZENOSYNE_SERVER_INFO }
			}
			if on() || open() {
				label { r#for: "settings-sync-server-url", "Server address" }
				input {
					id: "settings-sync-server-url",
					class: "client-input",
					r#type: "url",
					inputmode: "url",
					autocomplete: "off",
					autocapitalize: "off",
					spellcheck: "false",
					placeholder: "https://sync.example.com",
					value: "{url}",
					disabled: busy(),
					oninput: move |event| url.set(event.value()),
				}
				label { r#for: "settings-sync-server-password", "Server password" }
				input {
					id: "settings-sync-server-password",
					class: "client-input",
					r#type: "password",
					autocomplete: "off",
					autocapitalize: "off",
					spellcheck: "false",
					placeholder: if on() { "Leave blank to keep it" } else { "" },
					value: "{password}",
					disabled: busy(),
					oninput: move |event| password.set(event.value()),
				}
				div { class: "state-actions",
					button {
						class: "btn primary",
						r#type: "submit",
						disabled: busy() || (on() && !changed),
						if busy() { "Connecting…" } else { "Connect" }
					}
				}
			}
			if let Some(message) = error() {
				p { class: "error-text", role: "alert", "{message}" }
			} else if on() {
				p { class: "hint", role: "status", "{database_sync_status}" }
			} else if open() {
				p { class: "hint", "This device keeps using Turso until it has connected." }
			}
		}
	}
}

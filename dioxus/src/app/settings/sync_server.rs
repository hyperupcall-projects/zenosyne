//! The address and password of the sync server, in Settings.
use super::*;
use zenosyne_core::database_sync::{self, SERVER_INFO};

#[component]
pub(super) fn SyncServer(mut config: Signal<Config>) -> Element {
	let SyncState {
		database_sync_status,
		..
	} = use_context::<SyncState>();
	let mut url = use_signal(|| config.peek().database_sync.zenosyne_server_url.clone());
	let mut password = use_signal(String::new);
	let mut busy = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	let saved = use_memo(move || config.read().database_sync.zenosyne_server_url.clone());
	let changed = url().trim() != saved() || !password().trim().is_empty();
	rsx! {
		form {
			class: "client-form settings-form",
			onsubmit: move |event| {
				event.prevent_default();
				if busy() {
					return;
				}
				busy.set(true);
				error.set(None);
				let (typed, word) = (url(), password());
				spawn(async move {
					let result = tokio::task::spawn_blocking(move || {
							database_sync::use_server(&typed, &word)
						})
						.await
						.unwrap_or_else(|error| Err(error.to_string()));
					busy.set(false);
					match result {
						Ok(saved) => {
							url.set(saved.zenosyne_server_url.clone());
							config.write().database_sync = saved;
							password.set(String::new());
						}
						Err(message) => error.set(Some(message)),
					}
				});
			},
			div { class: "settings-title",
				label { r#for: "settings-sync-server-url", "Server address" }
				Info { title: "Sync server", text: SERVER_INFO }
			}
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
				placeholder: if saved().is_empty() { "" } else { "Leave blank to keep it" },
				value: "{password}",
				disabled: busy(),
				oninput: move |event| password.set(event.value()),
			}
			if let Some(message) = error() {
				p { class: "error-text", role: "alert", "{message}" }
			} else {
				p { class: "hint", role: "status", "{database_sync_status}" }
			}
			div { class: "state-actions",
				button {
					class: "btn primary",
					r#type: "submit",
					disabled: busy() || !changed,
					if busy() { "Connecting…" } else { "Connect" }
				}
			}
		}
	}
}

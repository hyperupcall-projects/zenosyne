//! Settings controls for the shared tokens and their device-local password.

use crate::app::settings::Info;
use dioxus::prelude::*;
use zenosyne_core::{
	config::Config,
	sealed::{self, Reveal, Token},
};

#[derive(Clone, Copy)]
struct PasswordChanges(Signal<u64>);

pub fn provide_password_changes() {
	let changes = use_signal(|| 0);
	use_context_provider(|| PasswordChanges(changes));
}

#[component]
pub fn SealedTokenField(
	config: Signal<Config>,
	token: Token,
	id: String,
	label: &'static str,
	placeholder: &'static str,
	info: &'static str,
	on_saved: EventHandler<()>,
) -> Element {
	let password_changes = try_use_context::<PasswordChanges>();
	let saved = use_memo(move || {
		if let Some(changes) = password_changes {
			changes.0.read();
		}
		let config = config.read();
		sealed::reveal(match token {
			Token::OpenRouter => &config.openrouter.api_key,
			Token::Mapbox => &config.travel.api_key,
		})
	});
	let mut draft = use_signal(|| None::<String>);
	let mut status = use_signal(|| None::<Result<&'static str, String>>);
	let mut busy = use_signal(|| false);
	let value = draft().or_else(|| saved().token()).unwrap_or_default();
	let locked = saved() == Reveal::Locked;
	rsx! {
		div { class: "settings-field",
			div { class: "settings-title",
				label { r#for: "{id}", "{label}" }
				Info { title: label, text: if locked { sealed::LOCKED_INFO } else { info } }
			}
			input {
				id: "{id}",
				class: "client-input",
				r#type: "password",
				autocomplete: "off",
				autocapitalize: "off",
				spellcheck: "false",
				placeholder: if locked { "Locked token" } else { placeholder },
				value: "{value}",
				disabled: busy(),
				oninput: move |event| draft.set(Some(event.value())),
			}
		}
		div { class: "state-actions",
			button {
				class: "btn",
				r#type: "button",
				disabled: busy() || draft().is_none(),
				onclick: move |_| {
					let Some(value) = draft() else { return; };
					busy.set(true);
					spawn(async move {
						let result = tokio::task::spawn_blocking(move || sealed::submit_token(token, &value))
							.await.unwrap_or_else(|error| Err(error.to_string()));
						busy.set(false);
						if result.is_ok() {
							on_saved.call(());
							draft.set(None);
						}
						status.set(Some(result));
					});
				},
				if busy() { "Saving…" } else { "Save" }
			}
		}
		{save_status(status())}
	}
}

#[component]
pub fn EncryptionPasswordField(mut config: Signal<Config>) -> Element {
	let PasswordChanges(mut changes) = use_context::<PasswordChanges>();
	let mut password = use_signal(String::new);
	let mut status = use_signal(|| None::<Result<&'static str, String>>);
	let mut busy = use_signal(|| false);
	rsx! {
		form {
			class: "settings-form encryption-password",
			onsubmit: move |event| {
				event.prevent_default();
				if busy() || password().is_empty() { return; }
				busy.set(true);
				let typed = password();
				spawn(async move {
					let result = tokio::task::spawn_blocking(move || sealed::submit_password(&typed))
						.await.unwrap_or_else(|error| Err(error.to_string()));
					busy.set(false);
					if result.is_ok() {
						config.set(crate::day::load_config());
						password.set(String::new());
						changes += 1;
					}
					status.set(Some(result));
				});
			},
			div { class: "settings-title",
				label { r#for: "settings-encryption-password", "Encryption password" }
				Info { title: "Encryption password", text: sealed::PASSWORD_INFO }
			}
			input {
				id: "settings-encryption-password",
				class: "client-input",
				r#type: "password",
				autocomplete: "new-password",
				autocapitalize: "off",
				spellcheck: "false",
				value: "{password}",
				disabled: busy(),
				oninput: move |event| password.set(event.value()),
			}
			div { class: "state-actions",
				button { class: "btn", r#type: "submit", disabled: busy() || password().is_empty(),
					if busy() { "Saving…" } else { "Save" }
				}
			}
			{save_status(status())}
		}
	}
}

fn save_status(status: Option<Result<&'static str, String>>) -> Element {
	match status {
		Some(Ok(message)) => rsx! { p { class: "hint", role: "status", "{message}" } },
		Some(Err(message)) => rsx! { p { class: "error-text", role: "alert", "{message}" } },
		None => rsx! {},
	}
}

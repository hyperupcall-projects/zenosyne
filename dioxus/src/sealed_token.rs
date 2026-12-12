//! Settings controls for the shared tokens and their device-local password.

use std::time::Duration;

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

/// How long a typed token waits before it saves, unless typed in again.
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// How long a token waits before it is checked, unless it changes again.
const CHECK_DELAY: Duration = Duration::from_millis(400);

/// A token's field in Settings. What is typed saves by itself shortly after
/// typing stops. A green check beside the label shows the token works;
/// below the field it says why it fails.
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
	// Counts edits, so only the last one in a burst of typing saves.
	let mut edits = use_signal(|| 0u64);
	// Saves under way. Typing during one starts another, after it.
	let mut saving = use_signal(|| 0u32);
	let mut error = use_signal(|| None::<String>);
	let value = draft().or_else(|| saved().token()).unwrap_or_default();
	let locked = saved() == Reveal::Locked;
	let saved_token = saved().token().unwrap_or_default();
	let checked = use_token_check(token, saved_token.clone());
	let idle = saving() == 0 && error().is_none() && draft().is_none() && !locked;
	let works = idle && checked == Some(Ok(()));
	let status = if saving() > 0 {
		rsx! { p { class: "hint token-status", role: "status", "Saving…" } }
	} else if let Some(message) = error() {
		rsx! { p { class: "error-text", role: "alert", "{message}" } }
	} else if draft().is_some() {
		rsx! {}
	} else if locked {
		rsx! { p { class: "error-text token-status", role: "status", "{sealed::LOCKED}" } }
	} else if saved_token.trim().is_empty() {
		rsx! {}
	} else {
		match checked {
			Some(Ok(())) => rsx! {},
			Some(Err(reason)) => rsx! {
				p { class: "error-text token-status", role: "status", "{sealed::fails(&reason)}" }
			},
			None => rsx! {
				p { class: "hint token-status", role: "status", "Checking the token…" }
			},
		}
	};
	rsx! {
		div { class: "settings-field",
			div { class: "settings-title",
				span { class: "token-label",
					label { r#for: "{id}", "{label}" }
					if works {
						span { class: "token-works", role: "img", aria_label: "Token works", "✔" }
					}
				}
				Info { title: label, text: if locked { sealed::LOCKED_INFO } else { info } }
			}
			input {
				id: "{id}",
				class: "client-input",
				r#type: "password",
				autocomplete: "off",
				autocapitalize: "off",
				spellcheck: "false",
				placeholder,
				value: "{value}",
				oninput: move |event| {
					draft.set(Some(event.value()));
					error.set(None);
					let edit = *edits.peek() + 1;
					edits.set(edit);
					spawn(async move {
						tokio::time::sleep(SAVE_DELAY).await;
						if *edits.peek() != edit {
							return;
						}
						let Some(typed) = draft.peek().clone() else { return; };
						// A locked token reads as empty here, so clearing the
						// field leaves it alone rather than removing it for
						// every device.
						let unchanged = saved.peek().clone().token().unwrap_or_default();
						if typed.trim() == unchanged.trim() {
							draft.set(None);
							return;
						}
						saving += 1;
						let value = typed.clone();
						let result = tokio::task::spawn_blocking(move || sealed::submit_token(token, &value))
							.await
							.unwrap_or_else(|error| Err(error.to_string()));
						saving -= 1;
						match result {
							Ok(_) => {
								// Unless typed in again meanwhile.
								if draft.peek().as_deref() == Some(typed.as_str()) {
									draft.set(None);
								}
								on_saved.call(());
							}
							Err(message) => error.set(Some(message)),
						}
					});
				},
			}
			{status}
		}
	}
}

/// What OpenRouter or Mapbox said about `value`, asked once it has stopped
/// changing for a moment. `None` while asking, and for an empty token.
fn use_token_check(token: Token, value: String) -> Option<Result<(), String>> {
	let shown = value.trim().to_owned();
	let answer = use_resource(use_reactive!(|(token, value)| async move {
		let value = value.trim().to_owned();
		if value.is_empty() {
			return None;
		}
		tokio::time::sleep(CHECK_DELAY).await;
		let asked = value.clone();
		let result = tokio::task::spawn_blocking(move || sealed::check(token, &asked))
			.await
			.unwrap_or_else(|error| Err(error.to_string()));
		Some((value, result))
	}));
	// An answer about what was there before is no answer.
	let current = answer
		.read()
		.clone()
		.flatten()
		.filter(|(asked, _)| *asked == shown);
	current.map(|(_, result)| result)
}

/// Says whether OpenRouter or Mapbox takes `value`, asking once it has
/// stopped changing for a moment. Nothing for an empty token.
#[component]
pub fn TokenCheck(token: Token, value: String) -> Element {
	let checked = use_token_check(token, value.clone());
	if value.trim().is_empty() {
		return rsx! {};
	}
	match checked {
		Some(Ok(())) => rsx! {
			p { class: "token-status works", role: "status", "{sealed::WORKS}" }
		},
		Some(Err(reason)) => rsx! {
			p { class: "error-text token-status", role: "status", "{sealed::fails(&reason)}" }
		},
		None => rsx! {
			p { class: "hint token-status", role: "status", "Checking the token…" }
		},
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

//! A field for a token kept sealed in the shared settings (the OpenRouter and
//! Mapbox tokens): the token, the password it is encrypted with, and Save.
//! See `zenosyne_core::sealed`.

use dioxus::prelude::*;
use zenosyne_core::sealed::{self, Reveal, Token};

#[component]
pub fn SealedTokenField(
	token: Token,
	id: String,
	label: &'static str,
	placeholder: &'static str,
	/// Called after a save, removal or unlock.
	on_saved: EventHandler<()>,
) -> Element {
	let mut value = use_signal(|| sealed::read(token).token().unwrap_or_default());
	let mut locked = use_signal(|| sealed::read(token) == Reveal::Locked);
	let mut password = use_signal(String::new);
	let mut status = use_signal(|| None::<Result<&'static str, String>>);
	let mut busy = use_signal(|| false);
	let save = move |_| {
		if busy() {
			return;
		}
		busy.set(true);
		let (typed, typed_password) = (value(), password());
		spawn(async move {
			let result =
				tokio::task::spawn_blocking(move || sealed::submit(token, &typed, &typed_password))
					.await
					.unwrap_or_else(|error| Err(error.to_string()));
			busy.set(false);
			if result.is_ok() {
				password.set(String::new());
				value.set(sealed::read(token).token().unwrap_or_default());
				locked.set(sealed::read(token) == Reveal::Locked);
				on_saved.call(());
			}
			status.set(Some(result));
		});
	};
	let password_id = format!("{id}-password");
	rsx! {
		div { class: "settings-field",
			label { r#for: "{id}", "{label}" }
			input {
				id: "{id}",
				class: "client-input",
				r#type: "password",
				autocomplete: "off",
				autocapitalize: "off",
				spellcheck: "false",
				placeholder: "{placeholder}",
				value: "{value}",
				oninput: move |event| value.set(event.value()),
			}
		}
		div { class: "settings-field",
			label { r#for: "{password_id}", "Encryption password" }
			input {
				id: "{password_id}",
				class: "client-input",
				r#type: "password",
				autocomplete: "new-password",
				autocapitalize: "off",
				spellcheck: "false",
				value: "{password}",
				oninput: move |event| password.set(event.value()),
			}
		}
		if locked() {
			p { class: "hint",
				"A token was saved on another device. Enter its password and press Save to unlock it here."
			}
		}
		p { class: "hint",
			"The token is shared with your other devices, encrypted with this password. The password is kept on this device only. Clear both fields and press Save to remove the token."
		}
		div { class: "state-actions",
			button {
				class: "btn",
				r#type: "button",
				disabled: busy(),
				onclick: save,
				if busy() { "Saving…" } else { "Save" }
			}
		}
		match status() {
			Some(Ok(message)) => rsx! { p { class: "hint", role: "status", "{message}" } },
			Some(Err(message)) => rsx! { p { class: "error-text", role: "alert", "{message}" } },
			None => rsx! {},
		}
	}
}

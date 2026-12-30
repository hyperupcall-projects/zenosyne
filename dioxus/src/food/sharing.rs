//! Giving a package's nutrition facts to Open Food Facts, when it has none.
//!
//! A product without them offers to take a picture ([`Missing`]). Once what is on
//! it was checked and saved, or could not be read, the picture can be shared
//! ([`Offer`], [`Share`]). That needs an account there ([`SignIn`]), and is never
//! done without asking: what is sent is public for good.

use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use dioxus::prelude::*;
use zenosyne_core::food::contribute::{self, Contribution, LANGUAGES, Problem};
use zenosyne_core::food::{Food, Source, barcode, open_food_facts::NAME};

use super::detail::open_page;
use super::dialogs::Dialog;
use super::widgets::{Dialog as Sheet, TextField, Toggle};
use super::{Notice, Screen, Tracker, worker};

/// A picture of nutrition facts, and the barcode of the product they are of. It
/// is only kept until the page closes.
#[derive(Clone, PartialEq, Debug)]
pub struct Taken {
	pub code: String,
	pub picture: Arc<Vec<u8>>,
}

/// Whether there is a picture to share of the product with this barcode.
pub fn has_picture(tracker: Tracker, code: &str) -> bool {
	barcode::is_valid(code)
		&& tracker
			.taken
			.read()
			.as_ref()
			.is_some_and(|taken| taken.code == code)
}

/// Says that Open Food Facts lacks a product's nutrition facts, and takes a
/// picture of them.
#[component]
pub fn Missing(food: Food) -> Element {
	let tracker = use_context::<Tracker>();
	let is_missing = food.source == Source::OpenFoodFacts
		&& !food.partial
		&& !food.per_100.has_facts()
		&& barcode::is_valid(&food.code);
	if !is_missing {
		return rsx! {};
	}
	rsx! {
		section { class: "food-card food-setup",
			strong { "Nutrition facts are missing" }
			p { class: "hint",
				"{NAME} does not have all of them for this product. Take a picture of them on the package to fill them in here. You can then share them with everyone."
			}
			button {
				class: "btn primary",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Facts { food: Box::new(food.clone()), upload: false }),
				"Take a picture"
			}
		}
	}
}

/// Offers to share the picture that a food's values came from.
#[component]
pub fn Offer(food: Food) -> Element {
	let tracker = use_context::<Tracker>();
	let Tracker {
		mut dialog,
		mut taken,
		..
	} = tracker;
	if food.source != Source::Custom || !has_picture(tracker, &food.code) {
		return rsx! {};
	}
	rsx! {
		section { class: "food-card food-setup",
			strong { "Share these nutrition facts?" }
			p { class: "hint",
				"{NAME} is a free database made by volunteers. With your picture, the next person who scans this product finds its values."
			}
			div { class: "food-photo-buttons",
				button {
					class: "btn primary",
					r#type: "button",
					aria_haspopup: "dialog",
					onclick: move |_| dialog.set(Some(Dialog::Share(Box::new(food.clone())))),
					"Share…"
				}
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| taken.set(None),
					"Not now"
				}
			}
		}
	}
}

/// The name of the account this device is signed in to, once that was read.
fn use_user(tracker: Tracker) -> Resource<Result<Option<String>, String>> {
	use_resource(move || {
		let account = tracker.sources.peek().account.clone();
		async move { worker(move || account.user()).await }
	})
}

/// Signs in to Open Food Facts.
#[component]
fn SignIn(
	/// Whether something is typed in, which closing would lose.
	typed: Signal<bool>,
	busy: Signal<bool>,
	on_done: EventHandler<()>,
) -> Element {
	let tracker = use_context::<Tracker>();
	let user = use_signal(String::new);
	let mut password = use_signal(String::new);
	let mut problem = use_signal(|| None::<String>);
	let sign_in = move |event: FormEvent| {
		event.prevent_default();
		if busy() {
			return;
		}
		busy.set(true);
		problem.set(None);
		let sources = tracker.sources.peek().clone();
		let (name, secret) = (user.peek().clone(), password.peek().clone());
		spawn(async move {
			let done =
				worker(move || sources.account.sign_in(&sources.products, &name, &secret)).await;
			busy.set(false);
			match done {
				Ok(_) => {
					password.set(String::new());
					typed.set(false);
					on_done.call(());
				}
				Err(message) => problem.set(Some(message)),
			}
		});
	};
	rsx! {
		form {
			class: "food-form food-sign-in",
			onsubmit: sign_in,
			oninput: move |_| typed.set(!user.peek().is_empty() || !password.peek().is_empty()),
			p { "{NAME} takes contributions from people with an account, which is free." }
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			TextField { label: "Username", value: user, autocomplete: "username" }
			label { class: "food-field",
				span { class: "food-field-label", "Password" }
				input {
					class: "client-input",
					r#type: "password",
					autocomplete: "current-password",
					value: "{password}",
					oninput: move |event| password.set(event.value()),
				}
			}
			p { class: "hint",
				"Your password is sent to {NAME} once, to sign in, and is not kept. The sign-in stays on this device."
			}
			div { class: "food-photo-buttons",
				button {
					class: "btn primary",
					r#type: "submit",
					disabled: busy() || user.read().trim().is_empty() || password.read().is_empty(),
					if busy() { "Signing in…" } else { "Sign in" }
				}
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| open_page(contribute::SIGN_UP_URL.to_owned()),
					"Create an account"
				}
			}
			button {
				class: "link-button",
				r#type: "button",
				onclick: move |_| open_page(contribute::FORGOT_URL.to_owned()),
				"Forgot your password?"
			}
		}
	}
}

/// The sheet in the settings, to sign in and out.
#[component]
pub fn Account() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut user = use_user(tracker);
	let typed = use_signal(|| false);
	let mut busy = use_signal(|| false);
	let mut problem = use_signal(|| None::<String>);
	let sign_out = move |_| async move {
		busy.set(true);
		let sources = tracker.sources.peek().clone();
		let done = worker(move || sources.account.sign_out(&sources.products)).await;
		busy.set(false);
		problem.set(done.err());
		user.restart();
	};
	rsx! {
		Sheet {
			title: "{NAME} account",
			unsaved: typed(),
			on_close: move |()| if !busy() { dialog.set(None) },
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			match user() {
				None => rsx! { p { class: "hint", role: "status", "Loading…" } },
				Some(Err(problem)) => rsx! { p { class: "error-text", role: "alert", "{problem}" } },
				Some(Ok(None)) => rsx! { SignIn { typed, busy, on_done: move |()| user.restart() } },
				Some(Ok(Some(name))) => rsx! {
					p { "This device is signed in as " strong { "{name}" } "." }
					p { class: "hint",
						"When you scan a product without nutrition facts, you can take a picture of them and share it. Nothing is shared without asking."
					}
					div { class: "food-photo-buttons",
						button { class: "btn", r#type: "button", disabled: busy(), onclick: sign_out,
							if busy() { "Signing out…" } else { "Sign out" }
						}
					}
				},
			}
		}
	}
}

/// The sheet that shows what would be sent, and sends it.
#[component]
pub fn Share(food: Food) -> Element {
	let tracker = use_context::<Tracker>();
	let Tracker {
		mut dialog,
		mut taken,
		mut notice,
		..
	} = tracker;
	let mut user = use_user(tracker);
	let typed = use_signal(|| false);
	let mut busy = use_signal(|| false);
	let mut problem = use_signal(|| None::<String>);
	let has_values = contribute::has_values(&food);
	let mut with_values = use_signal(|| true);
	let mut language = use_signal(|| "en");
	use_future(move || async move {
		if let Ok(tag) = document::eval("return navigator.language;")
			.join::<String>()
			.await
		{
			language.set(contribute::language(&tag));
		}
	});
	// Just what is sent, so that it is also what is shown.
	let picture = use_resource(move || {
		let taken = taken.peek().clone();
		async move {
			let taken = taken.ok_or("The picture is gone. Take it again.")?;
			worker(move || contribute::prepared(&taken.picture).map(Arc::new)).await
		}
	});
	let shown = use_memo(move || {
		picture.read().as_ref().map(|picture| {
			picture
				.as_ref()
				.map(|picture| format!("data:image/jpeg;base64,{}", STANDARD.encode(&**picture)))
				.map_err(Clone::clone)
		})
	});
	let name = match user() {
		Some(Ok(Some(name))) => Some(name),
		_ => None,
	};
	let is_ready = name.is_some() && matches!(*shown.read(), Some(Ok(_)));
	let sent = food.clone();
	let send = move |_| {
		let ready = picture
			.peek()
			.as_ref()
			.and_then(|picture| picture.clone().ok());
		let Some(picture) = ready.filter(|_| !busy()) else {
			return;
		};
		busy.set(true);
		problem.set(None);
		let what = Contribution {
			code: sent.code.clone(),
			language: language(),
			picture: picture.to_vec(),
			values: (has_values && with_values()).then(|| sent.clone()),
		};
		let sources = tracker.sources.peek().clone();
		spawn(async move {
			let done =
				worker(move || Ok(contribute::send(&sources.products, &sources.account, &what)))
					.await;
			busy.set(false);
			match done {
				Ok(Ok(())) => {
					taken.set(None);
					dialog.set(None);
					notice.set(Some(Notice {
						text: format!("Shared with {NAME}. Thank you!"),
						undo: Vec::new(),
					}));
				}
				Ok(Err(Problem::SignedOut)) => {
					problem.set(Some(format!("{NAME} has signed you out. Sign in again.")));
					user.restart();
				}
				Ok(Err(Problem::Other(message))) | Err(message) => problem.set(Some(message)),
			}
		});
	};
	rsx! {
		Sheet {
			title: "Share with {NAME}",
			unsaved: typed(),
			on_close: move |()| if !busy() { dialog.set(None) },
			footer: name.is_some().then(|| rsx! {
				button {
					class: "btn",
					r#type: "button",
					disabled: busy(),
					onclick: move |_| dialog.set(None),
					"Cancel"
				}
				button {
					class: "btn primary",
					r#type: "button",
					disabled: busy() || !is_ready,
					onclick: send,
					if busy() { "Sharing…" } else { "Share publicly" }
				}
			}),
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			match user() {
				None => rsx! { p { class: "hint", role: "status", "Loading…" } },
				Some(Err(problem)) => rsx! { p { class: "error-text", role: "alert", "{problem}" } },
				Some(Ok(None)) => rsx! {
					SignIn {
						typed,
						busy,
						on_done: move |()| {
							problem.set(None);
							user.restart();
						},
					}
				},
				Some(Ok(Some(name))) => rsx! {
					match &*shown.read() {
						None => rsx! { p { class: "hint", role: "status", "Preparing the picture…" } },
						Some(Err(problem)) => rsx! { p { class: "error-text", role: "alert", "{problem}" } },
						Some(Ok(picture)) => rsx! {
							img { class: "food-share-picture", src: "{picture}", alt: "The picture that will be shared" }
						},
					}
					p { class: "hint",
						"Check that it is sharp and shows only the package. Where and when it was taken is left out."
					}
					label { class: "food-field",
						span { class: "food-field-label", "Language on the package" }
						select {
							class: "client-input",
							disabled: busy(),
							value: "{language}",
							onchange: move |event| language.set(contribute::language(&event.value())),
							for (code, label) in LANGUAGES {
								option { key: "{code}", value: "{code}", selected: code == language(), "{label}" }
							}
						}
					}
					if has_values {
						Toggle {
							label: "Also share the values",
							note: "The name, brand, serving and nutrition facts you checked. They only fill in what is missing there.",
							on: with_values(),
							on_change: move |on| if !busy() { with_values.set(on) },
						}
					}
					p { class: "hint",
						"Only share a picture you took yourself. It becomes public under your username there, {name}, and cannot be taken back: pictures under the Creative Commons Attribution-ShareAlike license, values under the Open Database License."
					}
					button {
						class: "link-button",
						r#type: "button",
						onclick: move |_| open_page(contribute::TERMS_URL.to_owned()),
						"Terms of {NAME}"
					}
				},
			}
		}
	}
}

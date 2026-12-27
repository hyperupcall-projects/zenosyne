// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Food from a picture, whatever is in it: a barcode, nutrition facts or a
//! plate. After OpenNutriTracker's `scanner` and `meal_photo` screens, which
//! are one here.

use dioxus::prelude::*;
use zenosyne_core::ai_input::Settings;
use zenosyne_core::food::picture::{self, Answer, Scan};
use zenosyne_core::food::reader::{self, Seen};
use zenosyne_core::food::{Food, barcode, search};

use super::reviewing::look_up;
use super::widgets::{Icon, TextField, icon};
use super::{Screen, ScreenHead, Tracker, worker};
use crate::media_input::{CAPTURES, Capture};

/// Takes a photo, or picks one, and hands over its bytes.
#[component]
fn PhotoButtons(disabled: bool, on_photo: EventHandler<Vec<u8>>) -> Element {
	let tracker = use_context::<Tracker>();
	let mut error = tracker.error;
	let mut busy = use_signal(|| false);
	let capture = move |source: &'static str| {
		if busy() {
			return;
		}
		error.set(None);
		busy.set(true);
		spawn(async move {
			let result = async { Capture::start(source)?.bytes().await }.await;
			busy.set(false);
			match result {
				Ok(Some(bytes)) => on_photo.call(bytes),
				Ok(None) => {}
				Err(message) => error.set(Some(message)),
			}
		});
	};
	let mut camera = capture;
	let mut pictures = capture;
	let mut at_once = capture;
	use_future(move || async move {
		if tracker.captures_now() && CAPTURES {
			at_once("camera");
		}
	});
	rsx! {
		div { class: "food-photo-buttons",
			if CAPTURES {
				button {
					class: "btn primary",
					r#type: "button",
					disabled: disabled || busy(),
					onclick: move |_| camera("camera"),
					"Take a photo"
				}
				button {
					class: "btn",
					r#type: "button",
					disabled: disabled || busy(),
					onclick: move |_| pictures("picture"),
					"Choose a picture"
				}
			} else {
				label { class: "btn primary food-file",
					"Choose a picture"
					input {
						r#type: "file",
						accept: "image/jpeg,image/png,image/webp",
						disabled,
						onchange: move |event| async move {
							let Some(file) = event.files().into_iter().next() else {
								return;
							};
							error.set(None);
							match file.read_bytes().await {
								Ok(bytes) => on_photo.call(bytes.to_vec()),
								Err(problem) => error.set(Some(problem.to_string())),
							}
						},
					}
				}
			}
		}
	}
}

/// Where the picture goes, or what to set up for all of it to be read.
fn note(settings: &Settings) -> String {
	if reader::reads_photos(settings) {
		format!(
			"Of a barcode, nutrition facts, or the food and drinks themselves. A barcode is read on this device. Without one that is known, the picture is sent to {}.",
			reader::photo_destination(settings)
		)
	} else {
		"A barcode is read on this device. Nutrition facts, and the food and drinks themselves, need an image model. Set one in Settings → AI → Image input.".into()
	}
}

/// What to say when a picture gave nothing.
fn nothing(problems: &[String], has_model: bool) -> String {
	if !problems.is_empty() {
		return problems.join(" ");
	}
	if has_model {
		"No barcode, nutrition facts or food found in the picture. Try one closer up, or type the digits under the barcode."
	} else {
		"No barcode found in the picture. Hold the phone closer, with the whole code in view, or type the digits under it."
	}
	.into()
}

/// Reads all there is in a picture and opens what it is. Returns a barcode
/// that nothing is known about.
async fn read(
	tracker: Tracker,
	bytes: Vec<u8>,
	ai: Settings,
	mut phase: Signal<&'static str>,
) -> Result<Option<String>, String> {
	let store = tracker.store.peek().clone();
	let sources = tracker.sources.peek().clone();
	phase.set("Looking for a barcode…");
	let (scan, bytes) =
		worker(move || Ok((picture::scan(&store, &sources, &bytes)?, bytes))).await?;
	let mut problems: Vec<String> = scan.problem.clone().into_iter().collect();
	let has_model = reader::reads_photos(&ai);
	let seen = if has_model && !scan.is_enough() {
		phase.set("Looking for nutrition facts and food…");
		// What the barcode says still counts when the model does not answer.
		worker(move || {
			Ok(
				reader::from_picture(&bytes, &ai).unwrap_or_else(|error| Seen {
					problem: Some(format!("{error:#}")),
					..Seen::default()
				}),
			)
		})
		.await?
	} else {
		Seen::default()
	};
	problems.extend(seen.problem.clone());
	open(tracker, scan, seen, problems, has_model, phase).await
}

async fn open(
	tracker: Tracker,
	scan: Scan,
	seen: Seen,
	mut problems: Vec<String>,
	has_model: bool,
	mut phase: Signal<&'static str>,
) -> Result<Option<String>, String> {
	let mut error = tracker.error;
	let unknown = scan.code.clone().filter(|_| scan.problem.is_none());
	match picture::choose(scan, seen) {
		Answer::Product(food) => {
			tracker.open(Screen::Detail(Box::new(food)));
			return Ok(None);
		}
		Answer::Label(food) => {
			if !food.per_100.is_consistent() || !food.per_100.energy_matches_macros() {
				problems.push(
					"The values that were read do not add up. Compare them with the package."
						.into(),
				);
			}
			tracker.open(Screen::Edit(Box::new(food)));
		}
		Answer::Foods(foods) => {
			if let Some(code) = unknown {
				problems.push(format!(
					"Nothing is known about the barcode {code}, so this is what the picture looks like."
				));
			}
			phase.set("Finding the foods…");
			look_up(tracker, foods).await?;
			problems.extend(error.peek().clone());
		}
		Answer::Unknown(code) if problems.is_empty() => return Ok(Some(code)),
		Answer::Unknown(_) | Answer::Nothing => return Err(nothing(&problems, has_model)),
	}
	if !problems.is_empty() {
		error.set(Some(problems.join(" ")));
	}
	Ok(None)
}

/// The screen for a picture. In the Android app it opens with the camera.
#[component]
pub fn Picture() -> Element {
	rsx! {
		ScreenHead { title: "Picture" }
		div { class: "food-body", PicturePanel {} }
	}
}

/// Food from a picture, or from the digits under a barcode.
#[component]
pub fn PicturePanel() -> Element {
	let tracker = use_context::<Tracker>();
	let ai = tracker.config.read().voice.clone();
	let note = note(&ai);
	let code = use_signal(String::new);
	let mut phase = use_signal(|| "");
	let mut unknown = use_signal(|| None::<String>);
	let mut problem = use_signal(|| None::<String>);
	let mut finish = move |result: Result<Option<String>, String>| {
		phase.set("");
		match result {
			Ok(found) => unknown.set(found),
			Err(message) => problem.set(Some(message)),
		}
	};
	let mut begin = move || {
		problem.set(None);
		unknown.set(None);
	};
	let find = move |code: String| {
		begin();
		if !barcode::is_valid(&code) {
			problem.set(Some(
				"That is not a barcode: it has 8 to 14 digits, and the last one checks the others."
					.into(),
			));
			return;
		}
		let store = tracker.store.peek().clone();
		let sources = tracker.sources.peek().clone();
		phase.set("Looking it up…");
		spawn(async move {
			let wanted = code.clone();
			let found = worker(move || search::by_barcode(&store, &sources, &wanted)).await;
			finish(found.map(|food| match food {
				Some(food) => {
					tracker.open(Screen::Detail(Box::new(food)));
					None
				}
				None => Some(code),
			}));
		});
	};
	let mut find = find;
	let busy = !phase().is_empty();
	rsx! {
		div { class: "food-card food-panel",
			PhotoButtons {
				disabled: busy,
				on_photo: move |bytes: Vec<u8>| {
					let ai = ai.clone();
					begin();
					spawn(async move {
						let result = read(tracker, bytes, ai, phase).await;
						finish(result);
					});
				},
			}
			p { class: "hint", "{note}" }
			form {
				class: "food-code",
				onsubmit: move |event| {
					event.prevent_default();
					find(code.peek().trim().to_owned());
				},
				TextField { label: "Or type a barcode’s digits", value: code, inputmode: "numeric" }
				button { class: "btn", r#type: "submit", disabled: busy,
					{icon(Icon::Barcode, 18)}
					"Find"
				}
			}
			if busy {
				p { class: "hint", role: "status", "{phase}" }
			}
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			if let Some(code) = unknown() {
				div { class: "food-unknown",
					p { "No food with the barcode {code} yet." }
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| tracker.open(Screen::Edit(Box::new(Food {
							code: code.clone(),
							..Default::default()
						}))),
						"Create custom food"
					}
				}
			}
		}
	}
}

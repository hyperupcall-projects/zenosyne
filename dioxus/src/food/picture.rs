// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Food from a picture. After OpenNutriTracker's `scanner` and `meal_photo`
//! screens, which are one here.
//!
//! What the picture is of is the person's choice, because it decides where the
//! picture goes. That of a package is read on this device. That of the food
//! itself is sent to the image model they set up.

use dioxus::prelude::*;
use zenosyne_core::food::picture::{self, Answer};
use zenosyne_core::food::{Food, barcode, reader, search};
use zenosyne_core::ocr::Models;

use super::reviewing::look_up;
use super::widgets::{Icon, TextField, icon};
use super::{Screen, ScreenHead, Tracker, worker};
use crate::media_input::{CAPTURES, Capture};

/// The models that read nutrition facts; see `build.rs`.
const MODELS: Option<Models<'static>> = include!(concat!(env!("OUT_DIR"), "/ocr_models.rs"));

/// Takes a photo, or picks one, and hands over its bytes.
#[component]
fn PhotoButtons(
	/// What taking one is called here.
	take: &'static str,
	disabled: bool,
	on_photo: EventHandler<Vec<u8>>,
) -> Element {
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
	rsx! {
		div { class: "food-photo-buttons",
			if CAPTURES {
				button {
					class: "btn primary",
					r#type: "button",
					disabled: disabled || busy(),
					onclick: move |_| camera("camera"),
					"{take}"
				}
				button {
					class: "btn",
					r#type: "button",
					disabled: disabled || busy(),
					onclick: move |_| pictures("picture"),
					"Choose a picture"
				}
			} else {
				label { class: "btn primary food-file", "aria-disabled": disabled,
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

/// What a picture of a package was, when it opened nothing.
#[derive(Debug, Clone, Default, PartialEq)]
struct Leftover {
	/// A barcode without a product. Nutrition facts that are read after it
	/// belong to it.
	code: Option<String>,
	/// Why there is nothing more.
	problem: Option<String>,
	/// The picture, which can still be sent as one of food.
	picture: Option<Vec<u8>>,
}

/// What to say when a package's picture gave nothing.
fn nothing(problems: Vec<String>, other_code: bool) -> String {
	if !problems.is_empty() {
		return problems.join(" ");
	}
	if other_code {
		"The QR code does not say which product it is. Take a picture of the barcode or the nutrition facts."
	} else {
		"No barcode or nutrition facts found in the picture. Hold the phone closer, with all of it in view, or type the digits under the barcode."
	}
	.into()
}

/// Reads a package in a picture, all on this device, and opens what it is.
/// `known` is a barcode from the picture before it.
async fn read_package(
	tracker: Tracker,
	bytes: Vec<u8>,
	known: Option<String>,
	mut phase: Signal<&'static str>,
) -> Result<Leftover, String> {
	let mut error = tracker.error;
	let store = tracker.store.peek().clone();
	let sources = tracker.sources.peek().clone();
	phase.set("Looking for a barcode…");
	let (mut scan, bytes) =
		worker(move || Ok((picture::scan(&store, &sources, &bytes)?, bytes))).await?;
	let mut problems: Vec<String> = scan.problem.iter().cloned().collect();
	let other_code = scan.other_code;
	let (label, bytes) = match MODELS {
		_ if scan.is_enough() => (Ok(None), bytes),
		Some(models) => {
			phase.set("Looking for nutrition facts…");
			worker(move || Ok((picture::read_label(&bytes, models), bytes))).await?
		}
		None => (
			Err("This build of the app cannot read nutrition facts.".into()),
			bytes,
		),
	};
	// What the barcode says still counts when the rest cannot be read.
	let label = label.unwrap_or_else(|problem| {
		problems.push(problem);
		None
	});
	if scan.code.is_none() {
		scan.code = known;
		// This picture was to be of its nutrition facts.
		if scan.code.is_some() && label.is_none() {
			problems = vec![nothing(problems, other_code)];
		}
	}
	match picture::choose(scan, label) {
		Answer::Product(food) => tracker.open(Screen::Detail(Box::new(food))),
		Answer::Label(food) => {
			if !food.per_100.is_consistent() || !food.per_100.energy_matches_macros() {
				problems.push(
					"The values that were read do not add up. Compare them with the package."
						.into(),
				);
			}
			tracker.open(Screen::Edit(Box::new(food)));
			if !problems.is_empty() {
				error.set(Some(problems.join(" ")));
			}
		}
		Answer::Unknown(code) => {
			return Ok(Leftover {
				code: Some(code),
				problem: (!problems.is_empty()).then(|| problems.join(" ")),
				picture: None,
			});
		}
		Answer::Nothing => {
			return Ok(Leftover {
				problem: Some(nothing(problems, other_code)),
				picture: Some(bytes),
				..Leftover::default()
			});
		}
	}
	Ok(Leftover::default())
}

/// Sends a picture to the image model, and opens the foods it names.
async fn read_food(
	tracker: Tracker,
	bytes: Vec<u8>,
	mut phase: Signal<&'static str>,
) -> Result<Leftover, String> {
	let ai = tracker.config.peek().voice.clone();
	phase.set("Looking at the food…");
	let foods =
		worker(move || reader::from_picture(&bytes, &ai).map_err(|error| format!("{error:#}")))
			.await?;
	if foods.mentions.is_empty() {
		return Err("No food found in the picture. Try one closer up.".into());
	}
	phase.set("Finding the foods…");
	look_up(tracker, foods).await?;
	Ok(Leftover::default())
}

/// The screen for a picture.
#[component]
pub fn Picture() -> Element {
	rsx! {
		ScreenHead { title: "Picture" }
		div { class: "food-body", PicturePanel {} }
	}
}

/// Food from a picture of its package or of itself, or from the digits under a
/// barcode.
#[component]
pub fn PicturePanel() -> Element {
	let tracker = use_context::<Tracker>();
	let (has_model, destination) = {
		let config = tracker.config.read();
		(
			reader::reads_photos(&config.voice),
			reader::photo_destination(&config.voice),
		)
	};
	let code = use_signal(String::new);
	let mut phase = use_signal(|| "");
	let mut left = use_signal(Leftover::default);
	let mut food_problem = use_signal(|| None::<String>);
	let mut finish = move |result: Result<Leftover, String>| {
		phase.set("");
		left.set(result.unwrap_or_else(|problem| Leftover {
			problem: Some(problem),
			..Leftover::default()
		}));
	};
	let mut find = move |code: String| {
		food_problem.set(None);
		left.set(Leftover::default());
		if !barcode::is_valid(&code) {
			finish(Err(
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
					Leftover::default()
				}
				None => Leftover {
					code: Some(code),
					..Leftover::default()
				},
			}));
		});
	};
	let scan = move |bytes: Vec<u8>| {
		food_problem.set(None);
		let known = left.take().code;
		spawn(async move {
			let result = read_package(tracker, bytes, known.clone(), phase).await;
			finish(result.or_else(|problem| {
				Ok(Leftover {
					code: known,
					problem: Some(problem),
					picture: None,
				})
			}));
		});
	};
	let mut send = move |bytes: Vec<u8>| {
		food_problem.set(None);
		left.set(Leftover::default());
		spawn(async move {
			let result = read_food(tracker, bytes, phase).await;
			phase.set("");
			food_problem.set(result.err());
		});
	};
	let busy = !phase().is_empty();
	let Leftover {
		code: unknown,
		problem,
		picture,
	} = left();
	rsx! {
		section { class: "food-card food-panel", "aria-labelledby": "food-package",
			h3 { id: "food-package",
				{icon(Icon::Barcode, 20)}
				"Package"
			}
			p { class: "hint",
				"Its barcode, QR code or nutrition facts. The picture is read on this device and not sent anywhere."
			}
			PhotoButtons { take: "Scan a package", disabled: busy, on_photo: scan }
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
			if let Some(problem) = &problem {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			if let Some(picture) = picture.filter(|_| has_model) {
				div { class: "food-unknown",
					p { "Is it a picture of the food itself?" }
					button {
						class: "btn",
						r#type: "button",
						disabled: busy,
						onclick: move |_| send(picture.clone()),
						"Send it to {destination}"
					}
				}
			}
			if let Some(code) = unknown {
				div { class: "food-unknown", role: "status",
					p {
						// Without a connection it may well be known.
						if problem.is_none() {
							"No food with the barcode {code} yet. Scan its nutrition facts to add it, or type them in."
						} else {
							"The barcode is {code}. Scan its nutrition facts to add it, or type them in."
						}
					}
					button {
						class: "btn",
						r#type: "button",
						disabled: busy,
						onclick: move |_| tracker.open(Screen::Edit(Box::new(Food {
							code: code.clone(),
							..Default::default()
						}))),
						"Create custom food"
					}
				}
			}
		}
		section { class: "food-card food-panel", "aria-labelledby": "food-itself",
			h3 { id: "food-itself",
				{icon(Icon::Camera, 20)}
				"Food"
			}
			if has_model {
				p { class: "hint",
					"The food and drinks themselves, on a plate or in a glass. The picture is sent to {destination}, which names them."
				}
				PhotoButtons {
					take: "Take a photo of food",
					disabled: busy,
					on_photo: move |bytes| send(bytes),
				}
			} else {
				p { class: "hint",
					"The food and drinks themselves need an image model, which you choose. Set one in Settings → AI → Image input."
				}
			}
			if let Some(problem) = food_problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
		}
		if busy {
			p { class: "hint food-phase", role: "status", "{phase}" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::nothing;

	#[test]
	fn a_picture_that_gave_nothing_says_why() {
		assert!(nothing(vec![], false).contains("No barcode or nutrition facts"));
		assert!(nothing(vec![], true).contains("QR code"));
		assert_eq!(nothing(vec!["Offline.".into()], true), "Offline.");
	}
}

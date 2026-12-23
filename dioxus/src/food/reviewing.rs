// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Several foods at once, from words or a photo: reading them, and checking
//! what they were taken for before they are saved. After OpenNutriTracker's
//! `bulk_add` and `meal_photo` screens.

use dioxus::prelude::*;
use zenosyne_core::ai_input::{self, VoiceProvider};
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::parser::{self, Parsed};
use zenosyne_core::food::search::{self, Match};
use zenosyne_core::food::{Entry, reader};

use super::add::{PhotoButtons, mention_label, photo_note};
use super::detail::{AmountFields, energy_line};
use super::widgets::{Icon, icon, parse, thumb};
use super::{Screen, ScreenHead, Tracker, worker};
use crate::media_input::{CAPTURES, Capture};

/// Finds the foods that were read, then opens them for a check.
async fn look_up(tracker: Tracker, parsed: Parsed) -> Result<(), String> {
	let mut problems: Vec<String> = parsed.problems.iter().map(ToString::to_string).collect();
	if parsed.mentions.is_empty() {
		return Err(if problems.is_empty() {
			"No foods found.".into()
		} else {
			problems.join(". ")
		});
	}
	let store = tracker.store.peek().clone();
	let sources = tracker.sources.peek().clone();
	let (matches, failed) =
		worker(move || search::resolve(&store, &sources, parsed.mentions)).await?;
	problems.extend(failed);
	let mut shown = tracker.matches;
	shown.set(matches);
	// In place of the words. A photo is taken on the search's own screen,
	// which stays under this one.
	if tracker.screens.peek().last() == Some(&Screen::Describe) {
		tracker.back();
	}
	tracker.open(Screen::Review);
	if !problems.is_empty() {
		let mut error = tracker.error;
		error.set(Some(problems.join(" ")));
	}
	Ok(())
}

/// Foods in the person's own words: "2 eggs, 100g toast, black coffee".
#[component]
pub fn Describe() -> Element {
	let tracker = use_context::<Tracker>();
	let mut error = tracker.error;
	let ai = tracker.config.read().voice.clone();
	let model = reader::reads_text(&ai);
	let mut text = use_signal(String::new);
	let mut busy = use_signal(|| false);
	let mut recording = use_signal(|| None::<String>);
	let mut with_model = use_signal(|| model);
	let speaks = CAPTURES
		&& ai.voice_provider == VoiceProvider::Whisper
		&& !ai.whisper_url.trim().is_empty();
	let (reading, hearing) = (ai.clone(), ai.clone());
	let find = move |_| {
		let input = text.peek().trim().to_owned();
		let ai = reading.clone();
		let asks = with_model();
		error.set(None);
		busy.set(true);
		spawn(async move {
			let result = async {
				let parsed = worker(move || {
					if asks {
						reader::from_text(&input, &ai).map_err(|error| format!("{error:#}"))
					} else {
						Ok(parser::parse(&input))
					}
				})
				.await?;
				look_up(tracker, parsed).await
			}
			.await;
			busy.set(false);
			if let Err(message) = result {
				error.set(Some(message));
			}
		});
	};
	let speak = move |_| {
		if let Some(id) = recording() {
			Capture::stop(&id);
			return;
		}
		let ai = hearing.clone();
		error.set(None);
		spawn(async move {
			let result = async {
				let capture = Capture::start("voice")?;
				recording.set(Some(capture.id()));
				let Some(wav) = capture.bytes().await? else {
					return Ok(());
				};
				recording.set(None);
				busy.set(true);
				let heard = worker(move || {
					ai_input::voice::transcribe(&ai, &wav).map_err(|error| format!("{error:#}"))
				})
				.await?;
				let before = text.peek().trim().to_owned();
				text.set(if before.is_empty() {
					heard
				} else {
					format!("{before}, {heard}")
				});
				Ok::<_, String>(())
			}
			.await;
			recording.set(None);
			busy.set(false);
			if let Err(message) = result {
				error.set(Some(message));
			}
		});
	};
	rsx! {
		ScreenHead { title: "Add several items" }
		div { class: "food-body",
			div { class: "food-card food-form",
				textarea {
					class: "client-input food-describe",
					rows: "4",
					placeholder: "2 eggs, 100g toast, black coffee",
					aria_label: "What you ate",
					value: "{text}",
					onmounted: move |event| async move {
						let _ = event.set_focus(true).await;
					},
					oninput: move |event| text.set(event.value()),
				}
				if model {
					super::widgets::Toggle {
						label: "Read with AI",
						note: "The text model from Settings → AI finds the foods in whole sentences. Without it, separate them with commas.",
						on: with_model(),
						on_change: move |on| with_model.set(on),
					}
				} else {
					p { class: "hint", "Separate the foods with commas or lines. With a text model in Settings → AI, whole sentences work too." }
				}
				div { class: "food-photo-buttons",
					button {
						class: "btn primary",
						r#type: "button",
						disabled: busy() || recording().is_some() || text.read().trim().is_empty(),
						onclick: find,
						if busy() { "Finding foods…" } else { "Find foods" }
					}
					if speaks {
						button {
							class: "btn",
							r#type: "button",
							disabled: busy(),
							aria_pressed: recording().is_some().to_string(),
							onclick: speak,
							{icon(Icon::Voice, 18)}
							if recording().is_some() { "Stop" } else { "Speak" }
						}
					}
				}
			}
		}
	}
}

/// The foods on a plate, read from a photo.
#[component]
pub fn PhotoPanel() -> Element {
	let tracker = use_context::<Tracker>();
	let mut error = tracker.error;
	let ai = tracker.config.read().voice.clone();
	let ready = reader::reads_photos(&ai);
	let note = photo_note(&ai);
	let mut phase = use_signal(|| "");
	rsx! {
		div { class: "food-card food-panel",
			p { class: "hint", "{note}" }
			if ready {
				PhotoButtons {
					disabled: !phase().is_empty(),
					on_photo: move |bytes: Vec<u8>| {
						let ai = ai.clone();
						error.set(None);
						phase.set("Looking at the photo…");
						spawn(async move {
							let result = async {
								let parsed = worker(move || {
									reader::from_photo(&bytes, &ai).map_err(|error| format!("{error:#}"))
								})
								.await?;
								phase.set("Finding the foods…");
								look_up(tracker, parsed).await
							}
							.await;
							phase.set("");
							if let Err(message) = result {
								error.set(Some(message));
							}
						});
					},
				}
			}
			if !phase().is_empty() {
				p { class: "hint", role: "status", "{phase}" }
			}
		}
	}
}

/// One thing that was read, with what is done about it.
#[derive(Clone, Copy, PartialEq)]
struct Line {
	index: usize,
	amount: Signal<String>,
	unit: Signal<zenosyne_core::food::Unit>,
	skipped: Signal<bool>,
	open: Signal<bool>,
}

/// What everything was taken for, to correct before it is saved.
#[component]
pub fn Review() -> Element {
	let tracker = use_context::<Tracker>();
	let matches = tracker.matches;
	let target = (tracker.target)();
	let lines = use_hook(|| {
		matches
			.peek()
			.iter()
			.enumerate()
			.map(|(index, found)| Line {
				index,
				amount: Signal::new(trimmed(found.amount, 2)),
				unit: Signal::new(found.unit),
				skipped: Signal::new(found.candidates.is_empty()),
				open: Signal::new(false),
			})
			.collect::<Vec<_>>()
	});
	let ready: Vec<(Line, f64)> = lines
		.iter()
		.filter(|line| !(line.skipped)())
		.filter_map(|line| {
			let amount = parse(&line.amount.read()).filter(|amount| *amount > 0.0)?;
			Some((*line, amount))
		})
		.collect();
	let count = ready.len();
	let invalid = lines
		.iter()
		.any(|line| !(line.skipped)() && !ready.iter().any(|(ready, _)| ready.index == line.index));
	let settings = tracker.settings();
	let kcal: f64 = {
		let matches = matches.read();
		ready
			.iter()
			.filter_map(|(line, amount)| {
				matches[line.index]
					.food()?
					.nutrients(*amount, (line.unit)())
					.kcal
			})
			.sum()
	};
	rsx! {
		ScreenHead {
			title: if tracker.writes_recipe() { "Check the ingredients" } else { "Check the items" },
		}
		div { class: "food-body",
			for line in lines {
				ReviewLine { key: "{line.index}", line }
			}
		}
		div { class: "food-foot",
			p { class: "food-amount-energy",
				strong { "{settings.energy(kcal)} {settings.energy_unit()}" }
				span { class: "hint", " in all" }
			}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				disabled: count == 0 || invalid,
				onclick: move |_| {
					let found = matches.peek();
					let chosen: Vec<_> = ready
						.iter()
						.filter_map(|(line, amount)| {
							Some((found[line.index].food()?.clone(), *amount, (line.unit)()))
						})
						.collect();
					drop(found);
					if tracker.writes_recipe() {
						for (food, amount, unit) in chosen {
							tracker.take(food, amount, unit);
						}
						return;
					}
					let at = tracker.at(target.date);
					let entries: Vec<Entry> = chosen
						.into_iter()
						.map(|(food, amount, unit)| Entry::new(at, target.meal, food, amount, unit))
						.collect();
					let text = match entries.len() {
						1 => format!("Added 1 item to {}", target.meal.label()),
						count => format!("Added {count} items to {}", target.meal.label()),
					};
					tracker.add_entries(entries, text);
					tracker.done();
				},
				if count == 1 { "Log 1 item" } else { "Log {count} items" }
			}
		}
	}
}

#[component]
fn ReviewLine(line: Line) -> Element {
	let tracker = use_context::<Tracker>();
	let mut matches = tracker.matches;
	let settings = tracker.settings();
	let Line {
		index,
		mut amount,
		mut unit,
		mut skipped,
		mut open,
	} = line;
	let Some(found) = matches.read().get(index).cloned() else {
		return rsx! {};
	};
	let Match {
		ref mention,
		ref candidates,
		chosen,
		doubt,
		..
	} = found;
	let said = mention_label(mention);
	let Some(food) = found.food().cloned() else {
		return rsx! {
			div { class: "food-card food-review", "data-skipped": "true",
				strong { "{said}" }
				p { class: "hint", "Couldn't match this item. Add it by itself with a search." }
			}
		};
	};
	let count = parse(&amount.read()).unwrap_or(0.0);
	rsx! {
		div { class: "food-card food-review", "data-skipped": skipped().to_string(),
			div { class: "food-review-head",
				{thumb(&food)}
				span { class: "food-entry-text",
					strong { "{food.name}" }
					span { class: "hint", "for “{said}”" }
				}
				button {
					class: "btn small",
					r#type: "button",
					onclick: move |_| skipped.toggle(),
					if skipped() { "Include" } else { "Skip" }
				}
			}
			if !skipped() {
				if let Some(doubt) = doubt {
					p { class: "warning-text", "{doubt.message()}" }
				}
				AmountFields { food: food.clone(), amount, unit }
				{energy_line(&food, count, unit(), &settings)}
				if candidates.len() > 1 {
					button {
						class: "link-button",
						r#type: "button",
						aria_expanded: open().to_string(),
						onclick: move |_| open.toggle(),
						"Choose another food"
					}
				}
				if open() {
					div { class: "food-choices", role: "radiogroup", aria_label: "Food for {said}",
						for (at, food) in candidates.iter().enumerate() {
							button {
								key: "{at}",
								r#type: "button",
								role: "radio",
								aria_checked: (at == chosen).to_string(),
								onclick: move |_| {
									let mut all = matches.write();
									if let Some(found) = all.get_mut(index) {
										found.choose(at);
										amount.set(trimmed(found.amount, 2));
										unit.set(found.unit);
									}
									open.set(false);
								},
								span { class: "food-choice-text",
									strong { "{food.name}" }
									span { class: "hint",
										if food.brand.is_empty() { "{food.source.label()}" } else { "{food.brand}" }
									}
								}
								if at == chosen {
									{icon(Icon::Check, 20)}
								}
							}
						}
					}
				}
			}
		}
	}
}

// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Several foods and drinks at once, from words or a photo: reading them, and
//! checking what they were taken for before they are saved. After OpenNutriTracker's
//! `bulk_add` and `meal_photo` screens.

use dioxus::prelude::*;
use zenosyne_core::ai_input::{self, Capture::Voice};
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::parser::{self, Parsed};
use zenosyne_core::food::reader::{self, Spoken};
use zenosyne_core::food::search::{self, Match};
use zenosyne_core::food::{Drink, Entry, new_id, water};

use super::add::mention_label;
use super::detail::{AmountFields, energy_line};
use super::widgets::{Icon, icon, parse, thumb};
use super::{Screen, ScreenHead, Tracker, worker};
use crate::ai_input::{CaptureIcons, FINISHING, Waves, hear_level};
use crate::back::Back;
use crate::media_input::{self, CAPTURES, Capture};

/// Finds the foods that were read, then opens them for a check.
pub(super) async fn look_up(tracker: Tracker, parsed: Parsed) -> Result<(), String> {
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
	// In place of the words. A picture's screen stays under this one, to take
	// another.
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

/// Reads words and opens what is in them. `asks` is whether the text model
/// reads them, instead of this device.
async fn find(
	tracker: Tracker,
	input: String,
	ai: ai_input::Settings,
	asks: bool,
) -> Result<(), String> {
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

const LISTENING: &str = "Listening";

/// Food and drinks in the person's own words, spoken or typed: "2 eggs, 100g
/// toast, a glass of water". In the Android app it opens listening.
#[component]
pub fn Describe() -> Element {
	let tracker = use_context::<Tracker>();
	let mut error = tracker.error;
	let ai = tracker.config.read().voice.clone();
	let model = reader::reads_text(&ai);
	let deaf = use_hook(|| {
		if CAPTURES {
			reader::cannot_hear(&ai)
		} else {
			Some("Recording works in the Android app. Type it here instead.".to_owned())
		}
	});
	let hears = deaf.is_none();
	let mut text = use_signal(String::new);
	// What is being done, or nothing.
	let mut phase = use_signal(String::new);
	let mut recording = use_signal(|| None::<String>);
	let levels = use_signal(Vec::<f64>::new);
	let mut with_model = use_signal(|| model);
	let (reading, hearing) = (ai.clone(), ai.clone());
	let mut read = move || {
		let input = text.peek().trim().to_owned();
		if input.is_empty() || !phase.peek().is_empty() {
			return;
		}
		let ai = reading.clone();
		error.set(None);
		phase.set("Finding foods…".into());
		spawn(async move {
			let result = find(tracker, input, ai, with_model()).await;
			phase.set(String::new());
			if let Err(message) = result {
				error.set(Some(message));
			}
		});
	};
	let listen = move || {
		if !phase.peek().is_empty() {
			return;
		}
		let ai = hearing.clone();
		error.set(None);
		phase.set("Opening the microphone…".into());
		spawn(async move {
			let result = async {
				let capture = Capture::start("voice")?;
				recording.set(Some(capture.id()));
				let heard = capture
					.followed(|value| {
						if let Some(now) = value["phase"].as_str()
							&& *phase.peek() != FINISHING
							&& *phase.peek() != now
						{
							phase.set(now.to_owned());
						}
						if let Some(level) = value["level"].as_f64() {
							hear_level(levels, level);
						}
					})
					.await?;
				recording.set(None);
				let Some(wav) = heard else {
					return Ok(());
				};
				phase.set("Writing it down…".into());
				let settings = ai.clone();
				let heard = worker(move || {
					reader::from_voice(&wav, &settings).map_err(|error| format!("{error:#}"))
				})
				.await?;
				match heard {
					Spoken::Foods(foods) => {
						phase.set("Finding foods…".into());
						look_up(tracker, foods).await
					}
					Spoken::Words(words) => {
						// They stay on show, to be corrected if nothing is found.
						let before = text.peek().trim().to_owned();
						let all = if before.is_empty() {
							words
						} else {
							format!("{before}, {words}")
						};
						text.set(all.clone());
						phase.set("Finding foods…".into());
						find(tracker, all, ai, with_model()).await
					}
				}
			}
			.await;
			recording.set(None);
			let mut levels = levels;
			levels.write().clear();
			phase.set(String::new());
			if let Err(message) = result {
				error.set(Some(message));
			}
		});
	};
	let at_once = listen.clone();
	let begins = use_hook(|| *tracker.captures.peek() && hears);
	use_future(move || {
		let mut listen = at_once.clone();
		async move {
			if tracker.captures_now() && hears {
				listen();
			}
		}
	});
	let mut listen = listen;
	let busy = !phase.read().is_empty();
	rsx! {
		ScreenHead {
			title: if tracker.writes_recipe() { "Describe" } else { "Voice" },
			unsaved: !text.read().trim().is_empty(),
		}
		if let Some(id) = recording() {
			// Calls the recording off. When it is all there was, that leaves
			// the screen as well.
			Back {
				undo: move |()| {
					media_input::cancel(&id);
					if text.peek().trim().is_empty() {
						tracker.back();
					}
				},
			}
		}
		div { class: "food-body",
			div { class: "food-card food-form",
				if let Some(deaf) = &deaf {
					p { class: "hint", "{deaf}" }
				} else if *phase.read() == LISTENING {
					Waves {
						levels,
						on_stop: move |()| {
							if let Some(id) = recording.peek().as_ref() {
								Capture::stop(id);
							}
							phase.set(FINISHING.into());
						},
					}
				} else {
					button {
						class: "btn food-speak",
						r#type: "button",
						disabled: busy,
						onclick: move |_| listen(),
						{Voice.colored_icon()}
						"Start recording"
					}
				}
				if busy && *phase.read() != LISTENING {
					p { class: "hint", role: "status", "{phase}" }
				}
				textarea {
					class: "client-input food-describe",
					rows: "4",
					placeholder: "2 eggs, 100g toast, a glass of water",
					aria_label: "What you ate and drank",
					value: "{text}",
					onmounted: move |event| async move {
						// The keyboard would cover what is being recorded.
						if !begins {
							let _ = event.set_focus(true).await;
						}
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
				button {
					class: "btn primary food-wide",
					r#type: "button",
					disabled: busy || text.read().trim().is_empty(),
					onclick: move |_| read(),
					"Find foods"
				}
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
	let mut typed = use_signal(|| false);
	let count = ready.len();
	let invalid = lines
		.iter()
		.any(|line| !(line.skipped)() && !ready.iter().any(|(ready, _)| ready.index == line.index));
	let units = tracker.units();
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
			unsaved: typed(),
		}
		div { class: "food-body", oninput: move |_| typed.set(true),
			for line in lines {
				ReviewLine { key: "{line.index}", line }
			}
		}
		div { class: "food-foot",
			p { class: "food-amount-energy",
				strong { "{units.energy(kcal)}" }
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
					let at = tracker.at((tracker.target)());
					let (water, food): (Vec<_>, Vec<_>) = chosen
						.into_iter()
						.partition(|(food, ..)| tracker.adds_water() && water::is(food));
					let drinks = water
						.into_iter()
						.filter_map(|(food, amount, unit)| {
							Some(Drink {
								id: new_id(),
								date: at.0,
								time: at.1,
								ml: amount * food.base_per(unit)?,
							})
						})
						.collect();
					let entries = food
						.into_iter()
						.map(|(food, amount, unit)| Entry::new(at, food, amount, unit))
						.collect();
					let text = match count {
						1 => "Added 1 item".to_owned(),
						count => format!("Added {count} items"),
					};
					tracker.log(entries, drinks, text);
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
	let units = tracker.units();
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
	let is_water = tracker.adds_water() && water::is(&food);
	rsx! {
		div { class: "food-card food-review", "data-skipped": skipped().to_string(),
			div { class: "food-review-head",
				{thumb(&food)}
				span { class: "food-entry-text",
					strong { "{food.name}" }
					if is_water {
						span { class: "hint", "Counts as water" }
					} else if mention.query != food.name {
						span { class: "hint", "for “{said}”" }
					}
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
				if is_water {
					p { class: "food-amount-energy",
						strong { "{units.water(count * food.base_per(unit()).unwrap_or(0.0))} {units.water_unit()}" }
					}
				} else {
					{energy_line(&food, count, unit(), units)}
				}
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

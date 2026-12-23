// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The ways to add food to a meal: what was eaten lately, a search, a
//! barcode, a photo or words. After OpenNutriTracker's `features/add_meal`
//! and `features/scanner`.

use dioxus::prelude::*;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::search::{self, Filter, Found};
use zenosyne_core::food::{Food, Settings, Unit, barcode, reader};

use super::dialogs::Dialog;
use super::widgets::{Icon, TextField, empty, icon, thumb};
use super::{Screen, ScreenHead, Tracker, reviewing, worker};
use crate::media_input::{CAPTURES, Capture};

/// What the list shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
	Recent,
	Saved,
	Search(Filter),
}

impl List {
	const ALL: [Self; 5] = [
		Self::Recent,
		Self::Saved,
		Self::Search(Filter::All),
		Self::Search(Filter::Products),
		Self::Search(Filter::Foods),
	];

	fn label(self) -> &'static str {
		match self {
			Self::Recent => "Recently",
			Self::Saved => "Saved",
			Self::Search(filter) => filter.label(),
		}
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
	Barcode,
	Photo,
}

#[component]
pub fn Add() -> Element {
	let tracker = use_context::<Tracker>();
	let Tracker {
		mut dialog,
		mut query,
		mut error,
		..
	} = tracker;
	let target = (tracker.target)();
	let mut list = use_signal(|| {
		if query.peek().trim().is_empty() {
			List::Recent
		} else {
			List::Search(Filter::All)
		}
	});
	let mut panel = use_signal(|| None::<Panel>);
	// What was searched for last, with every search a new number.
	let mut asked = use_signal(|| (0u32, String::new()));
	let mut found = use_signal(|| None::<Found>);
	let mut searching = use_signal(|| false);
	// Foods on this device follow the typing; the databases are only asked
	// when the search is sent, as their rules want.
	let mut known = use_signal(Vec::<Food>::new);
	use_resource(move || {
		let text = query.read().trim().to_owned();
		let filter = match list() {
			List::Search(filter) => filter,
			_ => Filter::All,
		};
		let store = tracker.store.peek().clone();
		async move {
			if text.chars().count() < 2 {
				known.set(Vec::new());
				return;
			}
			if let Ok(foods) = worker(move || search::local(&store, &text, filter)).await {
				known.set(foods);
			}
		}
	});
	use_resource(move || {
		let (number, text) = asked();
		let filter = match list() {
			List::Search(filter) => filter,
			_ => Filter::All,
		};
		let store = tracker.store.peek().clone();
		let sources = tracker.sources.peek().clone();
		async move {
			if number == 0 || text.is_empty() {
				return;
			}
			searching.set(true);
			match worker(move || search::everywhere(&store, &sources, &text, filter)).await {
				Ok(result) => found.set(Some(result)),
				Err(message) => error.set(Some(message)),
			}
			searching.set(false);
		}
	});
	let mut submit = move || {
		let text = query.peek().trim().to_owned();
		if text.is_empty() {
			return;
		}
		if !matches!(*list.peek(), List::Search(_)) {
			list.set(List::Search(Filter::All));
		}
		found.set(None);
		let number = asked.peek().0 + 1;
		asked.set((number, text));
	};
	let settings = tracker.settings();
	let title = if tracker.writes_recipe() {
		"Add ingredient"
	} else {
		target.meal.label()
	};
	let tile = move |which: Panel, picture: Icon, name: &'static str| {
		rsx! {
			button {
				class: "food-tile",
				r#type: "button",
				aria_pressed: (panel() == Some(which)).to_string(),
				onclick: move |_| {
					error.set(None);
					let open = panel() != Some(which);
					panel.set(open.then_some(which));
				},
				span { class: "food-chip-icon", {icon(picture, 24)} }
				"{name}"
			}
		}
	};
	rsx! {
		ScreenHead {
			title,
			actions: rsx! {
				button {
					class: "btn small",
					r#type: "button",
					onclick: move |_| dialog.set(Some(Dialog::Quick)),
					"Quick add"
				}
				button {
					class: "food-round",
					r#type: "button",
					title: "New food",
					aria_label: "New food",
					onclick: move |_| tracker.open(Screen::Edit(Box::default())),
					{icon(Icon::Plus, 22)}
				}
			},
		}
		div { class: "food-body",
			form {
				class: "food-search",
				role: "search",
				onsubmit: move |event| {
					event.prevent_default();
					submit();
				},
				{icon(Icon::Search, 20)}
				input {
					class: "client-input",
					r#type: "search",
					enterkeyhint: "search",
					autocomplete: "off",
					placeholder: "Search for a food",
					aria_label: "Search for a food",
					value: "{query}",
					oninput: move |event| {
						query.set(event.value());
						found.set(None);
						if !event.value().trim().is_empty() && !matches!(*list.peek(), List::Search(_)) {
							list.set(List::Search(Filter::All));
						}
					},
				}
				button { class: "btn primary", r#type: "submit", disabled: query.read().trim().is_empty(), "Search" }
			}
			div { class: "food-methods",
				{tile(Panel::Barcode, Icon::Barcode, "Barcode")}
				{tile(Panel::Photo, Icon::Camera, "Photo")}
				button {
					class: "food-tile",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Describe),
					span { class: "food-chip-icon", {icon(Icon::Spark, 24)} }
					"Describe"
				}
				// Saved recipes are in the list below. One is not written
				// inside another.
				if !tracker.writes_recipe() {
					button {
						class: "food-tile",
						r#type: "button",
						onclick: move |_| tracker.open(Screen::Recipes),
						span { class: "food-chip-icon", {icon(Icon::Recipe, 24)} }
						"Recipes"
					}
				}
			}
			match panel() {
				Some(Panel::Barcode) => rsx! { BarcodePanel {} },
				Some(Panel::Photo) => rsx! { reviewing::PhotoPanel {} },
				None => rsx! {},
			}
			div { class: "food-filters", role: "tablist", aria_label: "Show",
				for item in List::ALL {
					button {
						key: "{item.label()}",
						class: "food-chip",
						r#type: "button",
						role: "tab",
						aria_selected: (list() == item).to_string(),
						aria_pressed: (list() == item).to_string(),
						onclick: move |_| {
							found.set(None);
							list.set(item);
						},
						"{item.label()}"
					}
				}
			}
			match list() {
				List::Recent => recent(tracker, &settings),
				List::Saved => saved(tracker, &settings),
				List::Search(_) => {
					let text = query.read().trim().to_owned();
					let result = found.read();
					let foods = match result.as_ref() {
						Some(found) => found.foods.clone(),
						None => known(),
					};
					rsx! {
						if let Some(found) = result.as_ref() {
							for problem in &found.problems {
								p { key: "{problem}", class: "warning-text", role: "status", "{problem}" }
							}
						}
						for food in &foods {
							{result_row(tracker, food, food.default_amount(), &settings)}
						}
						if searching() {
							p { class: "hint", role: "status", "Searching the food databases…" }
						} else if text.is_empty() {
							{empty("Search the food databases", "Open Food Facts has packaged products, USDA FoodData Central has plain foods.")}
						} else if result.is_none() {
							button {
								class: "btn food-wide",
								r#type: "button",
								onclick: move |_| submit(),
								"Search the food databases for “{text}”"
							}
						} else if foods.is_empty()
							&& result.as_ref().is_some_and(|found| found.problems.is_empty())
						{
							{empty("No results found", "No foods matched that search. Try a different name, scan the barcode, or create your own.")}
						}
						if result.is_some() {
							p { class: "hint food-credit",
								"{zenosyne_core::food::open_food_facts::ATTRIBUTION} {zenosyne_core::food::usda::ATTRIBUTION}"
							}
						}
					}
				}
			}
		}
	}
}

fn recent(tracker: Tracker, settings: &Settings) -> Element {
	let data = tracker.data.read();
	let entries = data.as_ref().map_or(&[][..], |data| &data.recent);
	rsx! {
		for entry in entries {
			{result_row(tracker, &entry.food, (entry.amount, entry.unit), settings)}
		}
		if entries.is_empty() {
			{empty("Nothing yet", "What you eat shows up here, one tap away from the next time.")}
		}
	}
}

fn saved(tracker: Tracker, settings: &Settings) -> Element {
	let data = tracker.data.read();
	let foods: Vec<Food> = data
		.as_ref()
		.map(|data| data.library.iter().map(|saved| saved.food()).collect())
		.unwrap_or_default();
	rsx! {
		for food in &foods {
			{result_row(tracker, food, food.default_amount(), settings)}
		}
		if foods.is_empty() {
			{empty("No saved foods yet", "Tap the star on any food to keep it here, or create your own food or recipe.")}
		}
	}
}

/// A food to open, with a button that adds it right away.
pub fn result_row(
	tracker: Tracker,
	food: &Food,
	(amount, unit): (f64, Unit),
	settings: &Settings,
) -> Element {
	let energy = food
		.nutrients(amount, unit)
		.kcal
		.map_or("—".to_owned(), |kcal| {
			format!("{} {}", settings.energy(kcal), settings.energy_unit())
		});
	let label = food.amount_label(amount, unit);
	let (opened, added) = (food.clone(), food.clone());
	let source = food.source.label();
	rsx! {
		div { key: "{source}{food.code}", class: "food-card food-result",
			button {
				class: "food-entry",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Detail(Box::new(opened.clone()))),
				{thumb(food)}
				span { class: "food-entry-text",
					strong { "{food.name}" }
					span { class: "hint",
						if food.brand.is_empty() { "{source}" } else { "{food.brand}" }
					}
					span { class: "hint", "{label} · {energy}" }
				}
			}
			button {
				class: "food-round food-quick",
				r#type: "button",
				title: "Add {label}",
				aria_label: "Add {label} of {food.name}",
				onclick: move |_| tracker.take(added.clone(), amount, unit),
				{icon(Icon::Plus, 20)}
			}
		}
	}
}

/// Takes a photo, or picks one, and hands over its bytes.
#[component]
pub fn PhotoButtons(disabled: bool, on_photo: EventHandler<Vec<u8>>) -> Element {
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

/// A product by its barcode, from a photo of it or its digits.
#[component]
fn BarcodePanel() -> Element {
	let tracker = use_context::<Tracker>();
	let code = use_signal(String::new);
	let mut busy = use_signal(|| false);
	let mut unknown = use_signal(|| None::<String>);
	let mut problem = use_signal(|| None::<String>);
	let find = use_callback(move |code: String| {
		problem.set(None);
		unknown.set(None);
		if !barcode::is_valid(&code) {
			problem.set(Some(
				"That is not a barcode: it has 8 to 14 digits, and the last one checks the others."
					.into(),
			));
			return;
		}
		let store = tracker.store.peek().clone();
		let sources = tracker.sources.peek().clone();
		busy.set(true);
		spawn(async move {
			let wanted = code.clone();
			let result = worker(move || search::by_barcode(&store, &sources, &wanted)).await;
			busy.set(false);
			match result {
				Ok(Some(food)) => tracker.open(Screen::Detail(Box::new(food))),
				Ok(None) => unknown.set(Some(code)),
				Err(message) => problem.set(Some(message)),
			}
		});
	});
	rsx! {
		div { class: "food-card food-panel",
			PhotoButtons {
				disabled: busy(),
				on_photo: move |bytes: Vec<u8>| {
					problem.set(None);
					busy.set(true);
					let mut code = code;
					spawn(async move {
						let read = worker(move || barcode::read(&bytes)).await;
						busy.set(false);
						match read {
							Ok(Some(digits)) => {
								code.set(digits.clone());
								find.call(digits);
							}
							Ok(None) => problem.set(Some(
								"No barcode found in the picture. Hold the phone closer, with the whole code in view, or type the digits under it.".into(),
							)),
							Err(message) => problem.set(Some(message)),
						}
					});
				},
			}
			form {
				class: "food-code",
				onsubmit: move |event| {
					event.prevent_default();
					find.call(code.peek().trim().to_owned());
				},
				TextField { label: "Or type its digits", value: code, inputmode: "numeric" }
				button { class: "btn", r#type: "submit", disabled: busy(), "Find" }
			}
			if busy() {
				p { class: "hint", role: "status", "Looking it up…" }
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

/// The image model's note, or what to set up first.
pub fn photo_note(settings: &zenosyne_core::ai_input::Settings) -> String {
	if reader::reads_photos(settings) {
		format!(
			"The photo is sent to {} to identify the foods in it. Their values come from the food databases.",
			reader::photo_destination(settings)
		)
	} else {
		"Reading a photo needs an image model. Set one in Settings → AI → Image input.".into()
	}
}

/// "2 eggs", for the row of something read.
pub fn mention_label(mention: &zenosyne_core::food::parser::Mention) -> String {
	let unit = mention.portion.clone().unwrap_or_else(|| {
		mention.unit.map_or(String::new(), |unit| match unit {
			Unit::Gram => "g".into(),
			Unit::Milliliter => "ml".into(),
			Unit::Ounce => "oz".into(),
			Unit::FluidOunce => "fl oz".into(),
			Unit::Serving => "servings".into(),
			Unit::Portion(_) => String::new(),
		})
	});
	[
		mention
			.quantity
			.map_or(String::new(), |count| trimmed(count, 2)),
		unit,
		mention.query.clone(),
	]
	.into_iter()
	.filter(|part| !part.is_empty())
	.collect::<Vec<_>>()
	.join(" ")
}

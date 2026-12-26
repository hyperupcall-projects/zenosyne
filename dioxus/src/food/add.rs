// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The ways to add food to a meal: what was eaten lately, a search, a
//! picture or words. After OpenNutriTracker's `features/add_meal`
//! and `features/scanner`.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::search::{self, Filter, Found};
use zenosyne_core::food::{Food, Unit};
use zenosyne_core::units::Units;

use super::dialogs::Dialog;
use super::picture::PicturePanel;
use super::widgets::{Icon, empty, icon, thumb};
use super::{Screen, ScreenHead, Tracker, worker};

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

#[component]
pub fn Add() -> Element {
	let tracker = use_context::<Tracker>();
	let Tracker {
		mut dialog,
		mut query,
		mut error,
		..
	} = tracker;
	let mut list = use_signal(|| {
		if query.peek().trim().is_empty() {
			List::Recent
		} else {
			List::Search(Filter::All)
		}
	});
	let mut picture = use_signal(|| false);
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
	let units = tracker.units();
	let title = if tracker.writes_recipe() {
		"Add ingredient"
	} else {
		"Add food"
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
				button {
					class: "food-tile",
					r#type: "button",
					aria_pressed: picture().to_string(),
					onclick: move |_| {
						error.set(None);
						picture.toggle();
					},
					span { class: "food-chip-icon", {icon(Icon::Camera, 24)} }
					"Picture"
				}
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
			if picture() {
				Back { undo: move |()| picture.set(false) }
				PicturePanel {}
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
				List::Recent => recent(tracker, units),
				List::Saved => saved(tracker, units),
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
							{result_row(tracker, food, food.default_amount(), units)}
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
							{empty("No results found", "No foods matched that search. Try a different name, take a picture, or create your own.")}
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

fn recent(tracker: Tracker, units: Units) -> Element {
	let data = tracker.data.read();
	let entries = data.as_ref().map_or(&[][..], |data| &data.recent);
	rsx! {
		for entry in entries {
			{result_row(tracker, &entry.food, (entry.amount, entry.unit), units)}
		}
		if entries.is_empty() {
			{empty("Nothing yet", "What you eat shows up here, one tap away from the next time.")}
		}
	}
}

fn saved(tracker: Tracker, units: Units) -> Element {
	let data = tracker.data.read();
	let foods: Vec<Food> = data
		.as_ref()
		.map(|data| data.library.iter().map(|saved| saved.food()).collect())
		.unwrap_or_default();
	rsx! {
		for food in &foods {
			{result_row(tracker, food, food.default_amount(), units)}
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
	units: Units,
) -> Element {
	let energy = food
		.nutrients(amount, unit)
		.kcal
		.map_or("—".to_owned(), |kcal| units.energy(kcal));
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

// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Recipes: meals built from several foods, logged like one. After
//! OpenNutriTracker's `features/recipe`.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::recipe::tags;
use zenosyne_core::food::{Nutrient, Recipe, Saved, new_id};
use zenosyne_core::units::Units;

use super::detail::energy_line;
use super::widgets::{Icon, NumberField, TextField, empty, icon, parse, thumb};
use super::{Screen, ScreenHead, Tracker};

fn write(mut tracker: Tracker, recipe: Recipe) {
	tracker.recipe.set(recipe);
	tracker.open(Screen::RecipeEdit);
}

fn new_recipe() -> Recipe {
	Recipe {
		id: new_id(),
		..Default::default()
	}
}

#[component]
pub fn Recipes() -> Element {
	let tracker = use_context::<Tracker>();
	let mut query = use_signal(String::new);
	let units = tracker.units();
	let data = tracker.data.read();
	let recipes: Vec<Recipe> = data
		.as_ref()
		.map(|data| {
			data.library
				.iter()
				.filter_map(|saved| match saved {
					Saved::Recipe(recipe) => Some(recipe.clone()),
					Saved::Food(_) => None,
				})
				.collect()
		})
		.unwrap_or_default();
	let wanted = query.read().trim().to_lowercase();
	let shown: Vec<&Recipe> = recipes
		.iter()
		.filter(|recipe| {
			recipe.name.to_lowercase().contains(&wanted)
				|| recipe
					.tags
					.iter()
					.any(|tag| tag.to_lowercase().contains(&wanted))
		})
		.collect();
	rsx! {
		ScreenHead {
			title: "Recipes",
			actions: rsx! {
				button {
					class: "food-round",
					r#type: "button",
					title: "New recipe",
					aria_label: "New recipe",
					onclick: move |_| write(tracker, new_recipe()),
					{icon(Icon::Plus, 22)}
				}
			},
		}
		div { class: "food-body",
			if recipes.len() > 5 {
				div { class: "food-search",
					{icon(Icon::Search, 20)}
					input {
						class: "client-input",
						r#type: "search",
						placeholder: "Search recipes and tags",
						aria_label: "Search recipes and tags",
						value: "{query}",
						oninput: move |event| query.set(event.value()),
					}
				}
			}
			for recipe in shown {
				{recipe_row(tracker, recipe, units)}
			}
			if recipes.is_empty() {
				{empty("No recipes yet", "Build a meal from multiple ingredients and reuse it like any other food.")}
				button {
					class: "btn primary food-wide",
					r#type: "button",
					onclick: move |_| write(tracker, new_recipe()),
					"New recipe"
				}
			}
		}
	}
}

fn recipe_row(tracker: Tracker, recipe: &Recipe, units: Units) -> Element {
	let food = recipe.food();
	let (amount, unit) = food.default_amount();
	let energy = food
		.nutrients(amount, unit)
		.kcal
		.map_or("—".to_owned(), |kcal| units.energy(kcal));
	let label = food.amount_label(amount, unit);
	let (edited, opened) = (recipe.clone(), food.clone());
	let tags = recipe.tags.join(" · ");
	rsx! {
		div { key: "{recipe.id}", class: "food-card food-result",
			button {
				class: "food-entry",
				r#type: "button",
				onclick: move |_| {
					// Opened from the Settings tab, no day was chosen yet.
					let mut target = tracker.target;
					if !tracker.screens.peek().contains(&Screen::Add) {
						target.set(tracker.today());
					}
					tracker.open(Screen::Detail(Box::new(opened.clone())));
				},
				{thumb(&food)}
				span { class: "food-entry-text",
					strong { "{recipe.name}" }
					span { class: "hint", "{label} · {energy}" }
					if !tags.is_empty() {
						span { class: "hint", "{tags}" }
					}
				}
			}
			button {
				class: "food-round",
				r#type: "button",
				title: "Edit",
				aria_label: "Edit {recipe.name}",
				onclick: move |_| write(tracker, edited.clone()),
				{icon(Icon::Pencil, 20)}
			}
		}
	}
}

#[component]
pub fn RecipeEdit() -> Element {
	let tracker = use_context::<Tracker>();
	let mut recipe = tracker.recipe;
	let units = tracker.units();
	let text = |value: Option<f64>| value.map_or(String::new(), |value| trimmed(value, 1));
	let name = use_signal(|| recipe.peek().name.clone());
	let notes = use_signal(|| recipe.peek().description.clone());
	let weight = use_signal(|| text(recipe.peek().weight_g));
	let servings = use_signal(|| text(recipe.peek().servings));
	let labels = use_signal(|| recipe.peek().tags.join(", "));
	// The fields go back into the draft, which outlives this screen while an
	// ingredient is looked for.
	use_effect(move || {
		let positive = |value: Signal<String>| parse(&value.read()).filter(|value| *value > 0.0);
		let (name, description) = (name(), notes());
		let (weight_g, servings, tags) =
			(positive(weight), positive(servings), tags(&labels.read()));
		recipe.with_mut(|recipe| {
			recipe.name = name.trim().to_owned();
			recipe.description = description.trim().to_owned();
			recipe.weight_g = weight_g;
			recipe.servings = servings;
			recipe.tags = tags;
		});
	});
	let mut problem = use_signal(|| None::<&'static str>);
	let mut asking = use_signal(|| false);
	let draft = recipe();
	let food = draft.food();
	let saved = tracker.data.read().as_ref().and_then(|data| {
		let saved = data.library.iter().find(|saved| saved.id() == draft.id);
		saved.cloned()
	});
	let known = saved.is_some();
	let unsaved = match saved {
		Some(saved) => saved != Saved::Recipe(draft.clone()),
		None => !draft.name.is_empty() || !draft.ingredients.is_empty(),
	};
	let (amount, unit) = food.default_amount();
	let id = draft.id.clone();
	rsx! {
		ScreenHead {
			title: if known { "Edit recipe" } else { "New recipe" },
			unsaved,
			actions: rsx! {
				if known {
					button {
						class: "food-round",
						r#type: "button",
						title: "Duplicate",
						aria_label: "Duplicate",
						onclick: move |_| {
							let mut copy = recipe.peek().clone();
							copy.id = new_id();
							copy.name = format!("{} (copy)", copy.name);
							tracker.back();
							tracker.write(None, move |store| store.save(&Saved::Recipe(copy)));
						},
						{icon(Icon::Copy, 20)}
					}
					button {
						class: "food-round",
						r#type: "button",
						title: "Delete",
						aria_label: "Delete",
						onclick: move |_| asking.set(true),
						{icon(Icon::Trash, 20)}
					}
				}
			},
		}
		div { class: "food-body",
			if asking() {
				div { class: "food-card food-form", role: "alertdialog", aria_label: "Delete recipe?",
					Back { undo: move |()| asking.set(false) }
					strong { "Delete recipe?" }
					p { class: "hint", "What you already logged from this recipe will be kept." }
					div { class: "food-photo-buttons",
						button { class: "btn", r#type: "button", onclick: move |_| asking.set(false), "Cancel" }
						button {
							class: "btn danger",
							r#type: "button",
							onclick: move |_| {
								let id = id.clone();
								tracker.write(None, move |store| store.delete_saved(&id));
								tracker.back();
							},
							"Delete"
						}
					}
				}
			}
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			div { class: "food-card food-form",
				TextField { label: "Recipe name", value: name }
				TextField { label: "Description (optional)", value: notes }
				TextField { label: "Tags", value: labels, placeholder: "breakfast, vegan" }
			}
			h3 { class: "food-group", "Ingredients" }
			for (index, ingredient) in draft.ingredients.iter().enumerate() {
				div { key: "{index}{ingredient.food.code}", class: "food-card food-result",
					div { class: "food-entry",
						{thumb(&ingredient.food)}
						span { class: "food-entry-text",
							strong { "{ingredient.food.name}" }
							span { class: "hint",
								"{ingredient.food.amount_label(ingredient.amount, ingredient.unit())}"
								if let Some(kcal) = ingredient.nutrients().kcal {
									" · {units.energy(kcal)}"
								}
							}
						}
					}
					button {
						class: "food-round",
						r#type: "button",
						title: "Remove",
						aria_label: "Remove {ingredient.food.name}",
						onclick: move |_| {
							recipe.write().ingredients.remove(index);
						},
						{icon(Icon::Close, 18)}
					}
				}
			}
			button {
				class: "food-add-row",
				r#type: "button",
				title: "Add ingredient",
				aria_label: "Add ingredient",
				onclick: move |_| {
					let mut query = tracker.query;
					query.set(String::new());
					tracker.open(Screen::Add);
				},
				{icon(Icon::Plus, 20)}
			}
			div { class: "food-card food-form",
				NumberField {
					label: "Total weight",
					value: weight,
					unit: "g",
					placeholder: trimmed(draft.ingredient_weight(), 0),
				}
				p { class: "hint", "Calculated from ingredients unless you enter it. Liquids approximated as 1 ml ≈ 1 g." }
				NumberField { label: "Servings (optional)", value: servings }
				if !draft.ingredients.is_empty() {
					p { class: "hint", "In {food.amount_label(amount, unit)}:" }
					{energy_line(&food, amount, unit, units)}
					if draft.ingredients.iter().any(|part| part.nutrients().get(Nutrient::Energy).is_none()) {
						p { class: "warning-text", "An ingredient does not state its energy, so there is more than this." }
					}
				}
			}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				onclick: move |_| {
					let finished = recipe.peek().clone();
					if let Some(trouble) = finished.problem() {
						problem.set(Some(trouble));
						return;
					}
					tracker.write(None, move |store| store.save(&Saved::Recipe(finished)));
					tracker.back();
				},
				"Save"
			}
		}
	}
}

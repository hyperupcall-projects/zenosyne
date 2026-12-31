// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Recipes: meals built from several foods, logged like one. After
//! OpenNutriTracker's `features/recipe`. And meals from before, to have one
//! again.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::parser::Mention;
use zenosyne_core::food::recipe::tags;
use zenosyne_core::food::search::Match;
use zenosyne_core::food::{Entry, Nutrient, PastMeal, Recipe, Saved, new_id};
use zenosyne_core::units::Units;

use super::detail::energy_line;
use super::widgets::{Icon, NumberField, TextField, empty, icon, parse, thumb};
use super::{Screen, ScreenHead, Tracker, worker};
use crate::time_span::day_caption;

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

/// The saved recipes.
fn recipes(tracker: Tracker) -> Vec<Recipe> {
	tracker.data.read().as_ref().map_or(Vec::new(), |data| {
		data.library
			.iter()
			.filter_map(|saved| match saved {
				Saved::Recipe(recipe) => Some(recipe.clone()),
				Saved::Food(_) => None,
			})
			.collect()
	})
}

/// Those whose name or a tag has `wanted` in it, which is in lower case.
fn matching<'a>(recipes: &'a [Recipe], wanted: &str) -> Vec<&'a Recipe> {
	let has = |text: &String| text.to_lowercase().contains(wanted);
	recipes
		.iter()
		.filter(|recipe| has(&recipe.name) || recipe.tags.iter().any(has))
		.collect()
}

fn new_button(tracker: Tracker) -> Element {
	rsx! {
		button {
			class: "food-round",
			r#type: "button",
			title: "New recipe",
			aria_label: "New recipe",
			onclick: move |_| write(tracker, new_recipe()),
			{icon(Icon::Plus, 22)}
		}
	}
}

fn search_field(mut query: Signal<String>, label: &'static str) -> Element {
	rsx! {
		div { class: "food-search",
			{icon(Icon::Search, 20)}
			input {
				class: "client-input",
				r#type: "search",
				placeholder: label,
				aria_label: label,
				value: "{query}",
				oninput: move |event| query.set(event.value()),
			}
		}
	}
}

/// How many rows a list has before it can be searched.
const MANY: usize = 5;

/// A recipe or a meal from before, to have it again on the chosen day.
#[component]
pub fn Again() -> Element {
	let tracker = use_context::<Tracker>();
	let query = use_signal(String::new);
	let units = tracker.units();
	let mut error = tracker.error;
	let today = tracker.today();
	let meals = use_resource(move || {
		let _ = (tracker.reload)();
		let store = tracker.store.peek().clone();
		async move {
			worker(move || store.past_meals(today))
				.await
				.unwrap_or_else(|message| {
					error.set(Some(message));
					Vec::new()
				})
		}
	});
	let recipes = recipes(tracker);
	let wanted = query.read().trim().to_lowercase();
	let shown = matching(&recipes, &wanted);
	let meals = meals.read();
	// A recipe had by itself is in the list above.
	let is_listed = |meal: &PastMeal| match meal.entries.as_slice() {
		[entry] => recipes.iter().any(|recipe| recipe.id == entry.food.code),
		_ => false,
	};
	let all: Vec<&PastMeal> = meals
		.iter()
		.flatten()
		.filter(|meal| !is_listed(meal))
		.collect();
	let had: Vec<&PastMeal> = all
		.iter()
		.copied()
		.filter(|meal| meal.name().to_lowercase().contains(&wanted))
		.collect();
	rsx! {
		ScreenHead { title: "Add Recipe", actions: new_button(tracker) }
		div { class: "food-body",
			if recipes.len() + all.len() > MANY {
				{search_field(query, "Search recipes and meals")}
			}
			div { class: "food-group-head",
				h3 { class: "food-group", "Recipes" }
				if !recipes.is_empty() {
					button {
						class: "btn small",
						r#type: "button",
						aria_label: "Edit recipes",
						onclick: move |_| tracker.open(Screen::Recipes),
						"Edit"
					}
				}
			}
			for recipe in &shown {
				{recipe_row(tracker, recipe, units, true)}
			}
			if recipes.is_empty() {
				button {
					class: "btn food-wide food-new-recipe",
					r#type: "button",
					onclick: move |_| write(tracker, new_recipe()),
					{icon(Icon::Plus, 18)}
					"New recipe"
				}
			} else if shown.is_empty() {
				p { class: "hint", "No recipe has that in it." }
			}
			h3 { class: "food-group", "Meals from before" }
			for meal in &had {
				{meal_row(tracker, meal, units)}
			}
			if meals.is_none() {
				p { class: "hint", role: "status", "Loading…" }
			} else if all.is_empty() {
				p { class: "hint", "What you eat together shows up here, to add it again with one tap." }
			} else if had.is_empty() {
				p { class: "hint", "No meal has that in it." }
			}
		}
	}
}

/// Adds a whole meal again, to the chosen day.
pub fn have_again(tracker: Tracker, meal: &PastMeal) {
	let at = tracker.at(*tracker.target.peek());
	let entries: Vec<Entry> = meal.entries.iter().map(|entry| entry.again(at)).collect();
	let text = match entries.as_slice() {
		[entry] => format!("Added {}", entry.food.name),
		entries => format!("Added {} items", entries.len()),
	};
	tracker.log(entries, Vec::new(), text);
	tracker.done();
}

/// Opens a meal to change it before it is added: its amounts, or leaving
/// something out.
fn review(tracker: Tracker, meal: &PastMeal) {
	let mut matches = tracker.matches;
	matches.set(
		meal.entries
			.iter()
			.map(|entry| Match {
				mention: Mention {
					query: entry.food.name.clone(),
					quantity: Some(entry.amount),
					unit: None,
					portion: None,
				},
				candidates: vec![entry.food.clone()],
				chosen: 0,
				amount: entry.amount,
				unit: entry.unit,
				doubt: None,
			})
			.collect(),
	);
	tracker.open(Screen::Review);
}

fn meal_row(tracker: Tracker, meal: &PastMeal, units: Units) -> Element {
	let name = meal.name();
	let today = tracker.today();
	let day = match (today - meal.date()).num_days() {
		0 => "Today".to_owned(),
		1 => "Yesterday".to_owned(),
		_ => day_caption(meal.date()),
	};
	let kcal = meal
		.kcal()
		.map_or(String::new(), |kcal| format!(" · {}", units.energy(kcal)));
	let first = &meal.entries[0];
	let (opened, added) = (meal.clone(), meal.clone());
	rsx! {
		div { key: "{first.id}", class: "food-card food-result",
			button {
				class: "food-entry",
				r#type: "button",
				onclick: move |_| review(tracker, &opened),
				{thumb(&first.food)}
				span { class: "food-entry-text",
					strong { class: "food-meal-name", "{name}" }
					span { class: "hint", "{meal.meal().label()} · {day}{kcal}" }
				}
			}
			button {
				class: "food-round food-quick",
				r#type: "button",
				title: "Add again",
				aria_label: "Add {name} again",
				onclick: move |_| have_again(tracker, &added),
				{icon(Icon::Plus, 20)}
			}
		}
	}
}

/// The recipes, to write and change them.
#[component]
pub fn Recipes() -> Element {
	let tracker = use_context::<Tracker>();
	let query = use_signal(String::new);
	let units = tracker.units();
	let recipes = recipes(tracker);
	let wanted = query.read().trim().to_lowercase();
	rsx! {
		ScreenHead { title: "Recipes", actions: new_button(tracker) }
		div { class: "food-body",
			if recipes.len() > MANY {
				{search_field(query, "Search recipes and tags")}
			}
			for recipe in matching(&recipes, &wanted) {
				{recipe_row(tracker, recipe, units, false)}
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

/// A recipe to open. It has a button to add it right away if `adds`, and
/// otherwise one to change it.
fn recipe_row(tracker: Tracker, recipe: &Recipe, units: Units, adds: bool) -> Element {
	let food = recipe.food();
	let (amount, unit) = food.default_amount();
	let energy = food
		.nutrients(amount, unit)
		.kcal
		.map_or("—".to_owned(), |kcal| units.energy(kcal));
	let label = food.amount_label(amount, unit);
	let (edited, opened, added) = (recipe.clone(), food.clone(), food.clone());
	let tags = recipe.tags.join(" · ");
	rsx! {
		div { key: "{recipe.id}", class: "food-card food-result",
			button {
				class: "food-entry",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Detail(Box::new(opened.clone()))),
				{thumb(&food)}
				span { class: "food-entry-text",
					strong { "{recipe.name}" }
					span { class: "hint", "{label} · {energy}" }
					if !tags.is_empty() {
						span { class: "hint", "{tags}" }
					}
				}
			}
			if adds {
				button {
					class: "food-round food-quick",
					r#type: "button",
					title: "Add {label}",
					aria_label: "Add {label} of {recipe.name}",
					onclick: move |_| {
						tracker.take(added.clone(), amount, unit);
						tracker.done();
					},
					{icon(Icon::Plus, 20)}
				}
			} else {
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

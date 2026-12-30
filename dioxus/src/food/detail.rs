// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! A food's page: what is in it and how much of it was eaten, and the form
//! for a food of one's own. After OpenNutriTracker's `features/meal_detail`
//! and `features/edit_meal`.

use dioxus::prelude::*;
use zenosyne_core::food::nutrients::{shown, trimmed};
use zenosyne_core::food::{
	Drink, Food, Nutrient, Nutrients, Saved, Source, Unit, barcode, new_id, parser, search, water,
};

use zenosyne_core::units::Units;

use super::widgets::{Icon, NumberField, TextField, Toggle, icon, macro_color, parse, thumb};
use super::{Screen, ScreenHead, Tracker, sharing, worker};

/// How much of a food: a number, its unit and the usual amounts.
#[component]
pub fn AmountFields(food: Food, amount: Signal<String>, unit: Signal<Unit>) -> Element {
	let tracker = use_context::<Tracker>();
	let units = food.units(tracker.units());
	let current = unit();
	// An entry can hold a unit its food no longer offers.
	let missing = !units.contains(&current);
	rsx! {
		div { class: "food-amount",
			NumberField { label: "Quantity", value: amount }
			label { class: "food-field",
				span { class: "food-field-label", "Unit" }
				select {
					class: "client-input",
					value: "{current.key()}",
					onchange: move |event| {
						if let Some(picked) = Unit::from_key(&event.value()) {
							unit.set(picked);
						}
					},
					if missing {
						option { value: "{current.key()}", selected: true, "{food.unit_label(current)}" }
					}
					for choice in units {
						option {
							key: "{choice.key()}",
							value: "{choice.key()}",
							selected: choice == current,
							"{food.unit_label(choice)}"
						}
					}
				}
			}
		}
		div { class: "food-presets",
			for (label, count, of) in food.quick_amounts() {
				button {
					key: "{label}",
					class: "food-chip",
					r#type: "button",
					aria_pressed: (current == of && parse(&amount.read()) == Some(count)).to_string(),
					onclick: move |_| {
						amount.set(trimmed(count, 2));
						unit.set(of);
					},
					"{label}"
				}
			}
		}
	}
}

/// What an amount of a food holds, in one line.
pub fn energy_line(food: &Food, amount: f64, unit: Unit, units: Units) -> Element {
	let nutrients = food.nutrients(amount, unit);
	let energy = nutrients
		.kcal
		.map_or("—".to_owned(), |kcal| units.energy(kcal));
	rsx! {
		p { class: "food-amount-energy",
			strong { "{energy}" }
			for nutrient in Nutrient::MACROS {
				span { key: "{nutrient.key()}",
					i { style: "background:{macro_color(nutrient)};" }
					"{shown(nutrient, nutrients.get(nutrient))} {nutrient.label().to_lowercase()}"
				}
			}
		}
	}
}

fn starting_amount(tracker: Tracker, food: &Food) -> (f64, Unit) {
	// As much as last time, if it was eaten before.
	tracker
		.data
		.peek()
		.as_ref()
		.and_then(|data| {
			data.recent
				.iter()
				.find(|entry| entry.food.code == food.code && entry.food.source == food.source)
				.map(|entry| (entry.amount, entry.unit))
		})
		.filter(|(_, unit)| food.base_per(*unit).is_some())
		.unwrap_or_else(|| food.default_amount())
}

#[component]
pub fn Detail(food: Food) -> Element {
	let tracker = use_context::<Tracker>();
	let mut amount = use_signal(|| trimmed(starting_amount(tracker, &food).0, 2));
	let mut unit = use_signal(|| starting_amount(tracker, &food).1);
	let mut food = use_signal(|| food);
	let mut touched = use_signal(|| false);
	// A search result says little about servings: fetch the whole record.
	let full = use_resource(move || {
		let partial = food.peek().clone();
		async move {
			if !partial.partial {
				return;
			}
			let store = tracker.store.peek().clone();
			let sources = tracker.sources.peek().clone();
			let found = worker(move || Ok(search::complete(&store, &sources, partial))).await;
			if let Ok(found) = found
				&& !found.partial
			{
				if !touched() {
					let (count, of) = starting_amount(tracker, &found);
					amount.set(trimmed(count, 2));
					unit.set(of);
				}
				food.set(found);
			}
		}
	});
	let units = tracker.units();
	let current = food();
	let saved = tracker
		.data
		.read()
		.as_ref()
		.is_some_and(|data| data.is_saved(&current));
	let count = parse(&amount.read()).filter(|amount| *amount > 0.0);
	let where_to = if tracker.writes_recipe() {
		"Add to the recipe"
	} else {
		"Add"
	};
	let own = current.source == Source::Custom;
	let (starred, edited, taken) = (current.clone(), current.clone(), current.clone());
	rsx! {
		ScreenHead {
			title: "{current.name}",
			actions: rsx! {
				if own && saved {
					button {
						class: "food-round",
						r#type: "button",
						title: "Edit",
						aria_label: "Edit",
						onclick: move |_| {
							tracker.back();
							tracker.open(Screen::Edit(Box::new(edited.clone())));
						},
						{icon(Icon::Pencil, 20)}
					}
				}
				if current.source != Source::Recipe {
					button {
						class: "food-round food-star",
						r#type: "button",
						title: if saved { "Remove from saved foods" } else { "Save this food" },
						aria_label: "Saved",
						aria_pressed: saved.to_string(),
						onclick: move |_| {
							let food = starred.clone();
							tracker.write(None, move |store| if saved {
								store.delete_saved(&food.code)
							} else {
								store.save(&Saved::Food(food))
							});
						},
						{icon(Icon::Star, 20)}
					}
				}
			},
		}
		div { class: "food-body food-detail",
			div { class: "food-card food-detail-head",
				{thumb(&current)}
				div {
					strong { "{current.name}" }
					if !current.brand.is_empty() {
						span { class: "hint", "{current.brand}" }
					}
					span { class: "hint",
						"{current.source.label()}"
						if full.state()() == UseResourceState::Pending && current.partial { " · loading its servings…" }
					}
				}
			}
			sharing::Missing { food: current.clone() }
			sharing::Offer { food: current.clone() }
			{nutrition(&current, count.unwrap_or(0.0), unit(), units)}
			if !current.url.is_empty() {
				button {
					class: "link-button",
					r#type: "button",
					onclick: move |_| open_page(food.peek().url.clone()),
					"More information at {current.source.label()}"
				}
			}
		}
		div { class: "food-foot", onclick: move |_| touched.set(true),
			AmountFields { food: current.clone(), amount, unit }
			{energy_line(&current, count.unwrap_or(0.0), unit(), units)}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				disabled: count.is_none(),
				onclick: move |_| {
					if let Some(count) = count {
						tracker.take(taken.clone(), count, unit());
						if !tracker.writes_recipe() {
							tracker.done();
						}
					}
				},
				"{where_to}"
			}
			if tracker.adds_water() && water::could_be(&current) {
				button {
					class: "btn food-wide",
					r#type: "button",
					disabled: count.is_none(),
					onclick: move |_| {
						if let Some(ml) = count.zip(current.base_per(unit())).map(|(count, ml)| count * ml) {
							let (date, time) = tracker.at((tracker.target)());
							let drink = Drink { id: new_id(), date, time, ml };
							tracker.log(Vec::new(), vec![drink], format!("Added {} as water", current.name));
							tracker.done();
						}
					},
					"Add as water"
				}
			}
		}
	}
}

/// Opens a page in the browser.
pub fn open_page(url: String) {
	spawn(async move {
		let _ = worker(move || {
			zenosyne_core::calendar::oauth::open_in_browser(&url).map_err(|error| error.to_string())
		})
		.await;
	});
}

/// What is in it, per 100 and in the chosen amount.
fn nutrition(food: &Food, amount: f64, unit: Unit, units: Units) -> Element {
	let chosen = food.nutrients(amount, unit);
	let value = |nutrients: &Nutrients, nutrient: Nutrient| match nutrient {
		Nutrient::Energy => nutrients
			.kcal
			.map_or("—".to_owned(), |kcal| units.energy(kcal)),
		nutrient => shown(nutrient, nutrients.get(nutrient)),
	};
	let line = |nutrient: Nutrient, inner: bool| {
		rsx! {
			tr { key: "{nutrient.key()}", "data-inner": inner.to_string(),
				th { scope: "row", "{nutrient.label()}" }
				td { "{value(&food.per_100, nutrient)}" }
				td { "{value(&chosen, nutrient)}" }
			}
		}
	};
	let micro: Vec<Nutrient> = Nutrient::micronutrients()
		.filter(|nutrient| food.per_100.get(*nutrient).is_some())
		.collect();
	let head = rsx! {
		thead {
			tr {
				th { scope: "col", "" }
				th { scope: "col", "per {food.basis()}" }
				th { scope: "col", "{food.amount_label(amount, unit)}" }
			}
		}
	};
	rsx! {
		div { class: "food-card",
			table { class: "food-table",
				{head}
				tbody {
					{line(Nutrient::Energy, false)}
					{line(Nutrient::Fat, false)}
					{line(Nutrient::SaturatedFat, true)}
					{line(Nutrient::Carbs, false)}
					{line(Nutrient::Sugars, true)}
					{line(Nutrient::Fiber, false)}
					{line(Nutrient::Protein, false)}
				}
			}
			if !micro.is_empty() {
				details { class: "food-micros",
					summary { "Micronutrients" }
					table { class: "food-table",
						tbody {
							{micro.into_iter().map(|nutrient| line(nutrient, false))}
						}
					}
				}
			}
			p { class: "hint", "— means the source does not say." }
		}
	}
}

/// The form for a food of one's own, new or saved.
#[component]
pub fn Edit(food: Food) -> Element {
	let tracker = use_context::<Tracker>();
	let units = tracker.units();
	let text = |value: Option<f64>| value.map_or(String::new(), |value| trimmed(value, 2));
	let name = use_signal(|| food.name.clone());
	let brand = use_signal(|| food.brand.clone());
	let code = use_signal(|| {
		if barcode::is_valid(&food.code) {
			food.code.clone()
		} else {
			String::new()
		}
	});
	let mut liquid = use_signal(|| food.liquid);
	let serving = use_signal(|| text(food.serving));
	// The label of a packet gives one of the two.
	let mut per_serving = use_signal(|| false);
	let energy = use_signal(|| {
		food.per_100
			.kcal
			.map_or(String::new(), |kcal| units.energy_value(kcal).to_string())
	});
	let fields = [
		Nutrient::Carbs,
		Nutrient::Sugars,
		Nutrient::Fat,
		Nutrient::SaturatedFat,
		Nutrient::Protein,
		Nutrient::Fiber,
		Nutrient::Sodium,
	];
	let start = food.per_100.clone();
	let values =
		use_hook(|| fields.map(|nutrient| (nutrient, Signal::new(text(start.get(nutrient))))));
	let mut problem = use_signal(|| None::<&'static str>);
	// One that was read from a package has a name before it is saved.
	let is_new = use_hook(|| {
		food.code.is_empty()
			|| tracker.data.peek().as_ref().is_none_or(|data| {
				data.library
					.iter()
					.all(|saved| saved.id() != food.code.as_str())
			})
	});
	let base = if liquid() { "ml" } else { "g" };
	// Nobody knows what a slice of it weighs, so its values are for one.
	let unweighed = food.unweighed;
	let basis = if unweighed {
		food.basis()
	} else {
		format!("100 {base}")
	};
	let amount = |name: &str| {
		if per_serving() {
			format!("{name} per serving")
		} else {
			format!("{name} per {basis}")
		}
	};
	let original = food.clone();
	let save = move |_| {
		let size = parse(&serving.peek()).filter(|grams| *grams > 0.0);
		let typed = code.peek().trim().to_owned();
		let kcal = parse(&energy.peek())
			.filter(|energy| *energy >= 0.0)
			.map(|energy| units.energy_from_input(energy));
		let trouble = if !parser::is_food_name(&name.peek()) {
			Some("The food needs a name")
		} else if kcal.is_none() {
			Some("Enter its energy")
		} else if per_serving() && size.is_none() {
			Some("Enter how much a serving is")
		} else if !typed.is_empty() && !barcode::is_valid(&typed) {
			Some("The barcode must be 8 to 14 digits, as on the package")
		} else {
			None
		};
		if trouble.is_some() {
			problem.set(trouble);
			return;
		}
		// What the form does not ask about stays as it was.
		let mut nutrients = original.per_100.clone();
		let factor = match size {
			Some(size) if per_serving() => 100.0 / size,
			_ => 1.0,
		};
		nutrients.kcal = kcal.map(|kcal| kcal * factor);
		for (nutrient, value) in values {
			nutrients.set(
				nutrient,
				parse(&value.peek())
					.filter(|value| *value >= 0.0)
					.map(|value| value * factor),
			);
		}
		let food = Food {
			code: if !typed.is_empty() {
				typed
			} else if original.code.is_empty() || barcode::is_valid(&original.code) {
				new_id()
			} else {
				original.code.clone()
			},
			name: name.peek().trim().to_owned(),
			brand: brand.peek().trim().to_owned(),
			source: Source::Custom,
			liquid: liquid(),
			serving: size,
			// The package's words for a serving are about the size it had.
			serving_label: if size == original.serving {
				original.serving_label.clone()
			} else {
				String::new()
			},
			per_100: nutrients,
			partial: false,
			..original.clone()
		};
		let before = original.code.clone();
		let kept = food.clone();
		tracker.write(None, move |store| {
			if !before.is_empty() && before != kept.code {
				store.delete_saved(&before)?;
			}
			store.save(&Saved::Food(kept))
		});
		tracker.edited(&original.code, food);
	};
	let deleted = food.code.clone();
	// What was read from a label would be lost too.
	let mut typed = use_signal(|| is_new && food.per_100.kcal.is_some());
	rsx! {
		ScreenHead {
			title: if is_new { "New food" } else { "Edit food" },
			unsaved: typed(),
			actions: (!is_new).then(|| rsx! {
				button {
					class: "food-round",
					r#type: "button",
					title: "Delete this food. What you ate of it stays logged.",
					aria_label: "Delete",
					onclick: move |_| {
						let code = deleted.clone();
						tracker.write(None, move |store| store.delete_saved(&code));
						tracker.back();
					},
					{icon(Icon::Trash, 20)}
				}
			}),
		}
		div { class: "food-body", oninput: move |_| typed.set(true),
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			div { class: "food-card food-form",
				TextField { label: "Name", value: name }
				TextField { label: "Brand (optional)", value: brand }
				TextField { label: "Barcode (optional)", value: code, inputmode: "numeric" }
				if !unweighed {
					Toggle {
						label: "Liquid",
						note: "Measured in millilitres",
						on: liquid(),
						on_change: move |on| liquid.set(on),
					}
					NumberField { label: "Serving size", value: serving, unit: base, placeholder: "Optional" }
				}
			}
			div { class: "food-card food-form",
				if !unweighed {
					Toggle {
						label: "Values are for one serving",
						note: "Otherwise they are per 100 {base}",
						on: per_serving(),
						on_change: move |on| per_serving.set(on),
					}
				}
				NumberField { label: amount("Energy"), value: energy, unit: units.energy_unit() }
				for (nutrient, value) in values {
					NumberField {
						key: "{nutrient.key()}",
						label: amount(nutrient.label()),
						value,
						unit: nutrient.unit(),
						placeholder: "Leave empty if unknown",
					}
				}
			}
			button { class: "btn primary food-wide", r#type: "button", onclick: save, "Save" }
		}
	}
}

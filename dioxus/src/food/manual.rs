// SPDX-License-Identifier: GPL-3.0-only
//! Food or water typed in by hand, laid out as the calendar's Add sheet is:
//! tabs for what it is, its fields, and Cancel and Add at the foot.

use chrono::{NaiveDate, NaiveTime};
use dioxus::prelude::*;
use zenosyne_core::ai_input::Capture;
use zenosyne_core::food::item::Measure;
use zenosyne_core::food::{
	Drink, Entry, Food, Nutrient, Nutrients, Saved, Unit, new_id, parser, store, water,
};
use zenosyne_core::motion::Cue;
use zenosyne_core::theme::tab_icons::TabIcon;

use super::detail::AmountFields;
use super::widgets::{Icon, NumberField, TextField, Toggle, bar, parse, row};
use super::{Screen, Tab as PageTab, Tracker};
use crate::ai_input::CaptureIcons;
use crate::back::Back;
use crate::page_tabs::{self, Tab};
use crate::time_span::{DateChip, TimeChip};

/// The most water that is added at once.
const MOST_ML: f64 = 10_000.0;

/// What is typed in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
	Food,
	Water,
}

impl Kind {
	fn other(self) -> Self {
		match self {
			Self::Food => Self::Water,
			Self::Water => Self::Food,
		}
	}
}

const FOOD_UNIT: Measure = Measure::Unit(Unit::Serving);
const WATER_UNIT: Unit = Unit::Portion(0);

/// The nutrients asked for after the energy. Those past the macros are folded
/// away.
const NUTRIENTS: [Nutrient; 7] = [
	Nutrient::Carbs,
	Nutrient::Fat,
	Nutrient::Protein,
	Nutrient::Sugars,
	Nutrient::SaturatedFat,
	Nutrient::Fiber,
	Nutrient::Sodium,
];
const MACROS: usize = 3;

/// The form as it was left. It outlives its screen while a food is searched for
/// over it.
#[derive(Clone, Copy, PartialEq)]
pub struct Draft {
	pub kind: Signal<Kind>,
	/// The tab the form opened on, from which Back leaves it.
	first: Signal<Kind>,
	pub name: Signal<String>,
	pub amount: Signal<String>,
	pub measure: Signal<Measure>,
	pub energy: Signal<String>,
	pub nutrients: [Signal<String>; NUTRIENTS.len()],
	/// Whether it is also kept among the saved foods.
	pub keep: Signal<bool>,
	pub water: Signal<String>,
	pub water_unit: Signal<Unit>,
	/// When it was, or `None` for now.
	pub time: Signal<Option<NaiveTime>>,
}

pub fn use_draft() -> Draft {
	Draft {
		kind: use_signal(|| Kind::Food),
		first: use_signal(|| Kind::Food),
		name: use_signal(String::new),
		amount: use_signal(|| "1".to_owned()),
		measure: use_signal(|| FOOD_UNIT),
		energy: use_signal(String::new),
		nutrients: use_hook(|| NUTRIENTS.map(|_| Signal::new(String::new()))),
		keep: use_signal(|| false),
		water: use_signal(|| "1".to_owned()),
		water_unit: use_signal(|| WATER_UNIT),
		time: use_signal(|| None),
	}
}

impl Draft {
	/// Empties the form for something new, which may have a name already.
	pub fn begin(mut self, name: &str) {
		self.clear(Kind::Food);
		self.clear(Kind::Water);
		self.kind.set(Kind::Food);
		self.first.set(Kind::Food);
		self.name.set(name.trim().to_owned());
		self.time.set(None);
	}

	/// Turns an empty form to water.
	pub fn begin_water(mut self) {
		self.kind.set(Kind::Water);
		self.first.set(Kind::Water);
	}

	fn clear(mut self, kind: Kind) {
		match kind {
			Kind::Food => {
				self.name.set(String::new());
				self.amount.set("1".into());
				self.measure.set(FOOD_UNIT);
				self.energy.set(String::new());
				for mut value in self.nutrients {
					value.set(String::new());
				}
				self.keep.set(false);
			}
			Kind::Water => {
				self.water.set("1".into());
				self.water_unit.set(WATER_UNIT);
			}
		}
	}

	fn is_edited(self, kind: Kind) -> bool {
		let typed = |value: Signal<String>| !value.read().trim().is_empty();
		match kind {
			Kind::Food => {
				typed(self.name)
					|| typed(self.energy)
					|| self.nutrients.into_iter().any(typed)
					|| *self.amount.read() != "1"
					|| (self.measure)() != FOOD_UNIT
					|| (self.keep)()
			}
			Kind::Water => *self.water.read() != "1" || (self.water_unit)() != WATER_UNIT,
		}
	}

	/// Whether closing the form would lose anything typed or chosen.
	pub fn is_started(self, tracker: Tracker) -> bool {
		self.is_edited(Kind::Food)
			|| (tracker.adds_water() && self.is_edited(Kind::Water))
			|| (!tracker.writes_recipe()
				&& ((self.time)().is_some() || (tracker.target)() != tracker.shown_day()))
	}

	/// The food as typed, with its amount, or what is missing.
	fn food(self, tracker: Tracker) -> Result<(Food, f64, Unit), &'static str> {
		if !parser::is_food_name(&self.name.peek()) {
			return Err("Give it a name");
		}
		let Some(amount) = parse(&self.amount.peek()).filter(|amount| *amount > 0.0) else {
			return Err("Enter how much it was");
		};
		let number = |value: Signal<String>| parse(&value.peek()).filter(|value| *value >= 0.0);
		let Some(energy) = number(self.energy) else {
			return Err("Enter its calories");
		};
		let mut held = Nutrients::default();
		held.set(
			Nutrient::Energy,
			Some(tracker.units().energy_from_input(energy)),
		);
		for (nutrient, value) in NUTRIENTS.into_iter().zip(self.nutrients) {
			if !value.peek().trim().is_empty() && number(value).is_none() {
				return Err("A nutrient is not a number");
			}
			held.set(nutrient, number(value));
		}
		let (food, unit) = Food::stated(&self.name.peek(), amount, (self.measure)(), &held);
		Ok((food, amount, unit))
	}

	/// The water that is typed in, in millilitres.
	fn ml(self) -> Option<f64> {
		let amount = parse(&self.water.read())?;
		let ml = amount * water::food().base_per((self.water_unit)())?;
		(ml > 0.0 && ml <= MOST_ML).then_some(ml)
	}
}

/// Saves the selected tab, or says what is missing.
pub fn add(tracker: Tracker, kind: Kind) -> Result<(), &'static str> {
	let mut draft = tracker.draft;
	let date = *tracker.target.peek();
	let at = (date, draft.time.peek().unwrap_or_else(|| store::now().1));
	match kind {
		Kind::Food => {
			let (food, amount, unit) = draft.food(tracker)?;
			if tracker.writes_recipe() {
				tracker.take(food, amount, unit);
				return Ok(());
			}
			if *draft.keep.peek() {
				let kept = food.clone();
				tracker.write(None, move |store| store.save(&Saved::Food(kept)));
			}
			let text = format!("Added {}", food.name);
			tracker.log(vec![Entry::new(at, food, amount, unit)], Vec::new(), text);
		}
		Kind::Water => {
			let ml = draft.ml().ok_or("Enter up to 10 l at a time")?;
			let units = tracker.units();
			let text = format!("Added {} {} of water", units.water(ml), units.water_unit());
			let drink = Drink {
				id: new_id(),
				date: at.0,
				time: at.1,
				ml,
			};
			tracker.log(Vec::new(), vec![drink], text);
		}
	}
	// Home shows the day it went to.
	if *tracker.tab.peek() == PageTab::Home {
		let mut day = tracker.day;
		day.set(date);
	}
	// Saving the active tab shouldn't discard what was typed in the other one.
	let other = kind.other();
	if tracker.adds_water() && draft.is_edited(other) {
		draft.clear(kind);
		draft.kind.set(other);
	} else {
		tracker.done();
	}
	Ok(())
}

#[component]
pub fn Manual() -> Element {
	let tracker = use_context::<Tracker>();
	let draft = tracker.draft;
	let Draft {
		kind: mut chosen, ..
	} = draft;
	let mut problem = use_signal(|| None::<&'static str>);
	let recipe = tracker.writes_recipe();
	let has_water = tracker.adds_water();
	let kind = if has_water { chosen() } else { Kind::Food };
	let add_label = match kind {
		Kind::Food if recipe => "Add ingredient",
		Kind::Food => "Add food",
		Kind::Water => "Add water",
	};
	let mut pick = move |kind| {
		problem.set(None);
		chosen.set(kind);
	};
	let tabs = [
		(Kind::Food, "Food", TabIcon::Food),
		(Kind::Water, "Water", TabIcon::Water),
	]
	.map(|(page, label, icon)| Tab {
		page,
		label,
		icon,
		dot: false,
	});
	rsx! {
		Back { undo: move |()| tracker.back(), unsaved: draft.is_started(tracker) }
		form {
			class: "food-manual",
			aria_label: "Add manually",
			onsubmit: move |event| {
				event.prevent_default();
				problem.set(add(tracker, kind).err());
			},
			header { class: "food-manual-head",
				h2 { class: "capture-heading",
					{Capture::Manual.colored_icon()}
					span { class: "capture-label",
						if recipe { "Add ingredient" } else { "Add manually" }
					}
				}
			}
			if has_water {
				div { class: "page-tabs create-tabs",
					{page_tabs::list("What to add", tabs, kind, false, pick)}
				}
			}
			div { class: "food-body", key: "{kind:?}",
				if let Some(problem) = problem() {
					p { class: "error-text", role: "alert", "{problem}" }
				}
				match kind {
					Kind::Food => rsx! { FoodFields {} },
					Kind::Water => rsx! { WaterFields { on_back: move |()| pick(Kind::Food) } },
				}
				if !recipe {
					When {}
				}
			}
			div { class: "editor-footer create-actions",
				button { class: "btn", r#type: "button", onclick: move |_| tracker.back(), "Cancel" }
				button { class: "btn primary create-add", r#type: "submit", "{add_label}" }
			}
		}
	}
}

#[component]
fn FoodFields() -> Element {
	let tracker = use_context::<Tracker>();
	let draft = tracker.draft;
	let Draft {
		mut measure,
		mut keep,
		..
	} = draft;
	let recipe = tracker.writes_recipe();
	let unit = tracker.units().energy_unit();
	let field = move |index: usize| {
		let nutrient: Nutrient = NUTRIENTS[index];
		rsx! {
			NumberField {
				key: "{nutrient.key()}",
				label: nutrient.label(),
				value: draft.nutrients[index],
				unit: nutrient.unit(),
			}
		}
	};
	rsx! {
		if !recipe {
			div { class: "food-card food-list",
				{row(Icon::Search, "Search instead", "Products, saved and recent foods", move || {
					let mut query = tracker.query;
					query.set(draft.name.peek().clone());
					tracker.open(Screen::Add);
				})}
			}
		}
		div { class: "food-card food-form",
			TextField { label: "Name", value: draft.name, placeholder: "Pasta with tomato" }
			div { class: "food-amount",
				NumberField { label: "Quantity", value: draft.amount }
				label { class: "food-field",
					span { class: "food-field-label", "Unit" }
					select {
						class: "client-input",
						value: measure().label(),
						onchange: move |event| {
							if let Some(picked) = Measure::named(&event.value()) {
								measure.set(picked);
							}
						},
						for choice in Measure::ALL {
							option {
								key: "{choice.label()}",
								value: choice.label(),
								selected: choice == measure(),
								"{choice.label()}"
							}
						}
					}
				}
			}
			NumberField { label: "Calories", value: draft.energy, unit }
			div { class: "food-fields",
				{(0..MACROS).map(field)}
			}
			details { class: "food-micros",
				summary { "More nutrients" }
				div { class: "food-more-fields",
					{(MACROS..NUTRIENTS.len()).map(field)}
				}
			}
			p { class: "hint", "Calories and nutrients are for the whole amount. Leave a nutrient empty if you do not know it." }
			if !recipe {
				Toggle {
					label: "Save this food",
					note: "To add it again from Saved",
					on: keep(),
					on_change: move |on| keep.set(on),
				}
			}
		}
	}
}

#[component]
fn WaterFields(on_back: EventHandler<()>) -> Element {
	let tracker = use_context::<Tracker>();
	let draft = tracker.draft;
	let units = tracker.units();
	let unit = units.water_unit();
	let goal = tracker.settings().water_goal();
	let date = (tracker.target)();
	let shared = try_use_context::<super::Changes>();
	let drinks = use_resource(move || {
		let _ = (tracker.reload)();
		if let Some(super::Changes(changes)) = shared {
			let _ = changes();
		}
		let date = (tracker.target)();
		let store = tracker.store.peek().clone();
		async move {
			(
				date,
				super::worker(move || Ok(store.day(date, None)?.drinks)).await,
			)
		}
	});
	let loaded = drinks.read();
	// An earlier fetch may still be on screen when the date changes. Never
	// show its total or offer to remove drinks from that other day.
	let loaded = loaded.as_ref().filter(|(loaded, _)| *loaded == date);
	let progress = loaded.and_then(|(_, result)| {
		let drinks = result.as_ref().ok()?;
		let total = drinks.iter().map(|drink| drink.ml).sum::<f64>();
		let ids = drinks
			.iter()
			.map(|drink| drink.id.clone())
			.collect::<Vec<_>>();
		Some((total, ids))
	});
	let remove = move |ids: Vec<String>| {
		crate::motion::cue(Cue::Undo);
		tracker.write(None, move |store| store.delete_drinks(&ids));
	};
	rsx! {
		if (draft.first)() == Kind::Food {
			Back { undo: on_back }
		}
		div { class: "food-card food-form",
			AmountFields { food: water::food(), amount: draft.water, unit: draft.water_unit }
			if let Some(ml) = draft.ml() {
				p { class: "food-amount-energy", strong { "{units.water(ml)} {unit}" } }
			}
		}
		if let Some((total, ids)) = progress {
			div { class: "food-card",
				p { class: "food-water-total",
					strong { "{units.water(total)}" }
					" / {units.water(goal)} {unit}"
				}
				{bar(total / goal, "var(--food-protein)")}
				if let Some(last) = ids.last().cloned() {
					div { class: "food-photo-buttons",
						button {
							class: "btn small",
							r#type: "button",
							onclick: move |_| remove(vec![last.clone()]),
							"Undo last"
						}
						button {
							class: "btn small",
							r#type: "button",
							onclick: move |_| remove(ids.clone()),
							"Reset"
						}
					}
				}
			}
		} else if let Some((_, Err(message))) = loaded {
			p { class: "hint", role: "status", "Could not load water total: {message}" }
		}
	}
}

/// The day and the time it goes to.
#[component]
fn When() -> Element {
	let tracker = use_context::<Tracker>();
	let Tracker {
		mut target, draft, ..
	} = tracker;
	let mut time = draft.time;
	let format = tracker.config.read().appearance.time_format;
	let shown = time().unwrap_or_else(|| store::now().1);
	rsx! {
		div { class: "food-card food-when",
			span { class: "food-field-label", "When" }
			DateChip {
				value: target().to_string(),
				label: "Date",
				disabled: false,
				on_change: move |value: String| {
					if let Ok(date) = value.parse::<NaiveDate>() {
						target.set(date.min(tracker.today()));
					}
				},
			}
			TimeChip {
				value: shown.format("%H:%M").to_string(),
				label: "Time",
				format,
				disabled: false,
				on_change: move |value: String| {
					if let Ok(picked) = NaiveTime::parse_from_str(&value, "%H:%M") {
						time.set(Some(picked));
					}
				},
			}
		}
	}
}

// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The settings, and what the goals are worked out from.
//! After OpenNutriTracker's `features/profile`, `features/onboarding` and
//! `features/settings`.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::food::profile::{
	ADULT_AGE, Activity, Goal, Macros, Reference, WATER_ML, WEIGHT_KG, bmi, bmi_band,
	healthy_weights,
};
use zenosyne_core::food::{Settings, Weight, open_food_facts, usda};
use zenosyne_core::plus_menu::FoodBubble;
use zenosyne_core::units::Units;

use super::detail::open_page;
use super::dialogs::{Dialog, pick};
use super::widgets::{
	Dialog as Sheet, Icon, NumberField, TextField, Toggle, icon, parse, row, segments,
};
use super::{Data, Screen, ScreenHead, Tracker, worker};
use crate::fan::editor::{self, PLUS_MENU, PLUS_MENU_NOTE, Tile};

/// What can be changed in a sheet of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
	Activity,
	Goal,
	Rate,
	TargetWeight,
	Weights,
	Water,
	Reference,
	Adjustment,
	Macros,
	UsdaKey,
}

#[component]
pub fn You() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	let units = tracker.units();
	let mut edit = move |field| dialog.set(Some(Dialog::Profile(field)));
	let goal = data.goals.map_or("Not set up yet".to_owned(), |goals| {
		format!(
			"{} a day · {}",
			units.energy(goals.kcal),
			settings.goal.label()
		)
	});
	rsx! {
		if !settings.is_set_up() || data.weight_kg().is_none() {
			div { class: "food-card food-setup",
				strong { "Set your daily goal" }
				p { class: "hint", "A few questions about you give the energy and macros a day should bring." }
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Setup),
					"Set up"
				}
			}
		}
		h3 { class: "food-group", "Goals" }
		div { class: "food-card food-list",
			{row(Icon::Target, "Daily goal", &goal, move || tracker.open(Screen::Calculation))}
			if !settings.hide_water {
				{row(
					Icon::Drop,
					"Water goal",
					&format!("{} {}", units.water(settings.water_goal()), units.water_unit()),
					move || edit(Field::Water),
				)}
			}
		}
		h3 { class: "food-group", "What to show" }
		div { class: "food-card food-form",
			Toggle {
				label: "Energy burned",
				note: "Beside the day's goal",
				on: !settings.hide_activity,
				on_change: move |on: bool| tracker.save(|settings| settings.hide_activity = !on),
			}
			Toggle {
				label: "Water",
				note: "On Today and in Statistics",
				on: !settings.hide_water,
				on_change: move |on: bool| tracker.save(|settings| settings.hide_water = !on),
			}
			Toggle {
				label: "Weight",
				note: "In Statistics, with your BMI",
				on: !settings.hide_weight,
				on_change: move |on: bool| tracker.save(|settings| settings.hide_weight = !on),
			}
		}
		h3 { class: "food-group", "Adding" }
		div { class: "food-card food-list",
			{row(Icon::Plus, PLUS_MENU, PLUS_MENU_NOTE, move || tracker.open(Screen::PlusMenu))}
		}
		h3 { class: "food-group", "Food databases" }
		div { class: "food-card food-list",
			{row(
				Icon::Upload,
				"Open Food Facts account",
				"For sharing nutrition facts it does not have",
				move || dialog.set(Some(Dialog::Account)),
			)}
			{row(
				Icon::Search,
				"USDA FoodData Central key",
				"For more searches an hour, on this device",
				move || edit(Field::UsdaKey),
			)}
		}
		div { class: "food-credits",
			p { class: "hint", "{open_food_facts::ATTRIBUTION}" }
			p { class: "hint", "{usda::ATTRIBUTION}" }
			p { class: "hint",
				"This is not a medical application. The data is not validated and should be used with caution. Please consult a professional if you have any problems."
			}
			button {
				class: "link-button",
				r#type: "button",
				onclick: move |_| open_page("https://github.com/simonoppowa/OpenNutriTracker".to_owned()),
				"Based on OpenNutriTracker, GPL-3.0"
			}
		}
	}
}

/// What the + between the tabs fans out.
#[component]
pub fn PlusMenu() -> Element {
	const ADD: &str = "Add to the day";
	const OPEN: &str = "Open";
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let tiles = FoodBubble::ALL
		.into_iter()
		.filter(|bubble| super::has_bubble(&settings, *bubble))
		.map(|bubble| Tile {
			value: bubble,
			name: bubble.name().to_owned(),
			label: bubble.label().to_owned(),
			picture: super::bubble_picture(bubble),
			category: if bubble.adds() { ADD } else { OPEN },
			used: false,
			away: false,
		});
	rsx! {
		ScreenHead { title: PLUS_MENU }
		div { class: "food-body",
			editor::PlusMenu::<FoodBubble> {
				bubbles: super::bubbles(&settings),
				tiles: tiles.collect::<Vec<_>>(),
				categories: vec![ADD, OPEN],
				on_edit: move |edit| tracker.save(|settings| {
					settings.plus_menu = super::bubbles(settings);
					settings.plus_menu.edit(edit);
				}),
			}
		}
	}
}

/// The weekly rate, unless the weight is to stay as it is.
pub fn rate(settings: &Settings, units: Units) -> Option<String> {
	let sign = match settings.goal {
		Goal::Maintain => return None,
		Goal::Lose => "−",
		Goal::Gain => "+",
	};
	Some(
		settings
			.weekly_rate_kg
			.map_or("Standard".to_owned(), |rate| {
				format!("{sign}{} {}/week", units.weight(rate), units.weight_unit())
			}),
	)
}

/// The target weight and how far away it is.
pub fn target(settings: &Settings, weight: Option<f64>, units: Units) -> String {
	let Some(target) = settings.target_weight_kg else {
		return "Not set".to_owned();
	};
	let kg = |kg: f64| format!("{} {}", units.weight(kg), units.weight_unit());
	let left = weight.map(|weight| (target - weight).abs());
	match left.filter(|left| *left >= 0.05) {
		Some(left) => format!("{} · {} to go", kg(target), kg(left)),
		None => kg(target),
	}
}

/// The body mass index, once there is a height and a weight.
pub fn body(height_cm: Option<f64>, weight: Option<f64>, units: Units) -> Element {
	let (Some(kg), Some(cm)) = (weight, height_cm) else {
		return rsx! {};
	};
	let value = bmi(kg, cm);
	let band = bmi_band(value);
	let (low, high) = healthy_weights(cm);
	let unit = units.weight_unit();
	rsx! {
		details { class: "food-micros",
			summary { "BMI {value:.1} · {band.label}" }
			p { class: "hint",
				"Risk of comorbidities: {band.risk}. Body mass index is a rough measure for adults: it does not tell muscle from fat, and does not suit children, pregnancy or athletes. For {units.body_height(cm)}, the WHO's normal range is {units.weight(low)}–{units.weight(high)} {unit}."
			}
		}
	}
}

/// What the goals go by that is entered on the Me page, which it opens.
pub fn me_row(settings: &Settings, weight: Option<f64>, today: NaiveDate, units: Units) -> Element {
	let known: Vec<String> = [
		weight.map(|kg| format!("{} {}", units.weight(kg), units.weight_unit())),
		settings.height_cm.map(|cm| units.body_height(cm)),
		settings.age(today).map(|age| format!("{age} years")),
		settings.gender.map(|gender| gender.label().to_owned()),
	]
	.into_iter()
	.flatten()
	.collect();
	let known = if known.is_empty() {
		"Weight, height, birthday and gender".to_owned()
	} else {
		known.join(" · ")
	};
	row(Icon::Person, "Me", &known, crate::me::open)
}

/// What the goal goes by, all at once: what is on the Me page, and how
/// active somebody is and what they want.
#[component]
pub fn Setup() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let today = tracker.today();
	let weight = tracker.data.read().as_ref().and_then(Data::weight_kg);
	let mut activity = use_signal(|| settings.activity);
	let mut goal = use_signal(|| settings.goal);
	let is_ready = settings.is_set_up() && weight.is_some();
	let mut is_missing = use_signal(|| false);
	rsx! {
		ScreenHead { title: "Your daily goal" }
		div { class: "food-body",
			if is_missing() && !is_ready {
				p { class: "error-text", role: "alert",
					"Fill in your weight, height, birthday and gender under Me first."
				}
			}
			div { class: "food-card food-list",
				{me_row(&settings, weight, today, tracker.units())}
			}
			if settings.age(today).is_some_and(|age| age < ADULT_AGE) {
				p { class: "warning-text",
					"Under 19, the equations also count the energy that growing takes. Check the result with a doctor or dietitian."
				}
			}
			h3 { class: "food-group", "{settings.workouts.activity_question()}" }
			{super::widgets::choices(
				"Activity",
				Activity::ALL.map(|level| (level, level.label(), level.description())),
				activity(),
				move |choice| activity.set(choice),
			)}
			h3 { class: "food-group", "What's your current weight goal?" }
			{segments(
				"Goal",
				Goal::ALL.map(|goal| (goal, goal.label())),
				Some(goal()),
				move |choice| goal.set(choice),
			)}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				onclick: move |_| {
					if !is_ready {
						is_missing.set(true);
						return;
					}
					tracker.save(|settings| {
						settings.activity = activity();
						settings.goal = goal();
					});
					tracker.back();
				},
				"Calculate my goal"
			}
			p { class: "hint",
				"The goal is a starting point, not medical advice. How it is calculated can be chosen under Settings → Daily goal."
			}
		}
	}
}

/// One part of the profile, in its own sheet.
#[component]
pub fn ProfileField(field: Field) -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	match field {
		Field::Activity => pick(
			tracker,
			settings.workouts.activity_question(),
			Activity::ALL.map(|level| (level, level.label(), level.description())),
			settings.activity,
			|settings, activity| settings.activity = activity,
		),
		Field::Goal => pick(
			tracker,
			"Goal",
			Goal::ALL.map(|goal| (goal, goal.label(), "")),
			settings.goal,
			|settings, goal| settings.goal = goal,
		),
		Field::Reference => pick(
			tracker,
			"Calorie reference",
			Reference::ALL.map(|reference| (reference, reference.label(), "")),
			settings.reference,
			|settings, reference| settings.reference = reference,
		),
		Field::Rate => rsx! { Rate {} },
		Field::TargetWeight => rsx! { TargetWeight {} },
		Field::Weights => rsx! { Weights {} },
		Field::Water => rsx! { WaterGoal {} },
		Field::Adjustment => rsx! { Adjustment {} },
		Field::Macros => rsx! { MacroSplit {} },
		Field::UsdaKey => rsx! { UsdaKey {} },
	}
}

/// A sheet with a button that saves it, or says why not.
#[component]
fn Form(
	title: String,
	on_save: Callback<(), Result<(), String>>,
	/// Puts back what applies without a choice.
	#[props(default)]
	on_reset: Option<EventHandler<()>>,
	children: Element,
) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut problem = use_signal(|| None::<String>);
	rsx! {
		Sheet {
			title,
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				if let Some(reset) = on_reset {
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| {
							reset.call(());
							dialog.set(None);
						},
						"Reset"
					}
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| match on_save.call(()) {
						Ok(()) => dialog.set(None),
						Err(message) => problem.set(Some(message)),
					},
					"Save"
				}
			},
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			{children}
		}
	}
}

#[component]
fn Rate() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let units = tracker.units();
	let value = use_signal(|| {
		settings
			.weekly_rate_kg
			.map_or(String::new(), |kg| units.weight(kg))
	});
	let on_save = use_callback(move |()| {
		let kg = parse(&value.peek()).map(|value| units.weight_from_input(value));
		match kg.filter(|kg| *kg > 0.0 && *kg <= 1.0) {
			Some(kg) => {
				tracker.save(|settings| settings.weekly_rate_kg = Some(kg));
				Ok(())
			}
			None => Err(format!(
				"Enter a rate up to {} {} a week. Faster is hard to keep up and to do safely.",
				units.weight(1.0),
				units.weight_unit()
			)),
		}
	});
	rsx! {
		Form {
			title: "Weekly rate",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.weekly_rate_kg = None),
			NumberField { label: "A week", value, unit: units.weight_unit(), autofocus: true }
			p { class: "hint",
				"1 kg of body fat stores about 7,700 Cal, so each kg per week shifts the goal by about 1,100 Cal per day. The standard is 500 Cal a day."
			}
		}
	}
}

#[component]
fn TargetWeight() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let units = tracker.units();
	let value = use_signal(|| {
		settings
			.target_weight_kg
			.map_or(String::new(), |kg| units.weight(kg))
	});
	let mut taper = use_signal(|| settings.taper);
	let on_save = use_callback(move |()| {
		let kg = parse(&value.peek()).map(|value| units.weight_from_input(value));
		match kg.filter(|kg| WEIGHT_KG.contains(kg)) {
			Some(kg) => {
				tracker.save(|settings| {
					settings.target_weight_kg = Some(kg);
					settings.taper = taper();
				});
				Ok(())
			}
			None => Err("Enter a weight".into()),
		}
	});
	let range = settings.height_cm.map(|cm| {
		let (low, high) = healthy_weights(cm);
		format!(
			"Healthy range for {}: {}–{} {}",
			units.body_height(cm),
			units.weight(low),
			units.weight(high),
			units.weight_unit()
		)
	});
	rsx! {
		Form {
			title: "Target weight",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.target_weight_kg = None),
			NumberField { label: "Target weight", value, unit: units.weight_unit(), autofocus: true }
			if let Some(range) = range {
				p { class: "hint", "{range}" }
			}
			Toggle {
				label: "Ease off near the target",
				note: "The goal goes back to keeping your weight over the last 5 kg",
				on: taper(),
				on_change: move |on| taper.set(on),
			}
		}
	}
}

#[component]
fn Weights() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let units = tracker.units();
	let weights: Vec<Weight> = tracker.data.read().as_ref().map_or(Vec::new(), |data| {
		data.weights.iter().rev().copied().collect()
	});
	rsx! {
		Sheet { title: "Weight history", on_close: move |()| dialog.set(None),
			div { class: "food-list",
				for weight in weights {
					div { key: "{weight.date}", class: "food-line",
						span { class: "food-row-text",
							strong { "{units.weight(weight.kg)} {units.weight_unit()}" }
							span { class: "hint", "{weight.date.format(\"%a, %b %-d, %Y\")}" }
						}
						button {
							class: "food-round",
							r#type: "button",
							title: "Delete",
							aria_label: "Delete",
							onclick: move |_| {
								tracker.write(None, move |store| store.delete_weight(weight.date));
							},
							{icon(Icon::Trash, 18)}
						}
					}
				}
			}
		}
	}
}

#[component]
fn WaterGoal() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let units = tracker.units();
	let value = use_signal(|| units.water(settings.water_goal()));
	let on_save = use_callback(move |()| {
		let ml = parse(&value.peek()).map(|value| units.water_from_input(value));
		match ml.filter(|ml| WATER_ML.contains(ml)) {
			Some(ml) => {
				tracker.save(|settings| settings.water_goal_ml = Some(ml));
				Ok(())
			}
			None => Err("Enter an amount between 100 ml and 10 l".into()),
		}
	});
	rsx! {
		Form {
			title: "Water goal",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.water_goal_ml = None),
			NumberField { label: "A day", value, unit: units.water_unit(), autofocus: true }
		}
	}
}

#[component]
fn Adjustment() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let units = tracker.units();
	let value = use_signal(|| units.energy_value(settings.kcal_adjustment).to_string());
	let on_save = use_callback(move |()| {
		let kcal = parse(&value.peek()).map(|value| units.energy_from_input(value));
		match kcal.filter(|kcal| kcal.abs() <= 2000.0) {
			Some(kcal) => {
				tracker.save(|settings| settings.kcal_adjustment = kcal);
				Ok(())
			}
			None => Err(format!(
				"Enter a number up to {}, negative to take off",
				units.energy(2000.0)
			)),
		}
	});
	rsx! {
		Form {
			title: "Daily adjustment",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.kcal_adjustment = 0.0),
			// Typed as text: a number pad on a phone may have no minus.
			TextField { label: "Added to the goal, in {units.energy_unit()}", value }
			p { class: "hint",
				"A fixed offset you set yourself, for when you know your needs differ from the estimate."
			}
		}
	}
}

#[component]
fn MacroSplit() -> Element {
	let tracker = use_context::<Tracker>();
	let now = tracker.settings().macros;
	let mut split = use_signal(|| now);
	let on_save = use_callback(move |()| {
		let macros = split();
		if macros.sum() != 100 {
			return Err(format!("Together they are {}%, not 100%", macros.sum()));
		}
		tracker.save(|settings| settings.macros = macros);
		Ok(())
	});
	let slider = move |name: &'static str, value: u8, set: fn(&mut Macros, u8)| {
		rsx! {
			label { class: "food-field",
				span { class: "food-field-label", "{name}: {value}%" }
				input {
					class: "food-slider",
					r#type: "range",
					min: "0",
					max: "100",
					step: "5",
					value: "{value}",
					oninput: move |event| {
						if let Ok(value) = event.value().parse() {
							split.with_mut(|split| set(split, value));
						}
					},
				}
			}
		}
	};
	let sum = split().sum();
	rsx! {
		Form {
			title: "Macros",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.macros = Macros::default()),
			{slider("Carbs", split().carbs, |split, value| split.carbs = value)}
			{slider("Fat", split().fat, |split, value| split.fat = value)}
			{slider("Protein", split().protein, |split, value| split.protein = value)}
			p { class: if sum == 100 { "hint" } else { "warning-text" },
				"Together {sum}% of the day's energy. Carbohydrates and protein provide 4 Cal per gram, fat 9 Cal per gram."
			}
		}
	}
}

/// The key for USDA FoodData Central, kept on this device.
#[component]
fn UsdaKey() -> Element {
	let tracker = use_context::<Tracker>();
	let value = use_signal(String::new);
	let on_save = use_callback(move |()| {
		usda::save_key(value.peek().trim())
			.map_err(|error| format!("Could not save the key: {error}"))?;
		// The next search uses it.
		let mut sources = tracker.sources;
		sources.write().foods = usda::Server::new();
		Ok(())
	});
	let has_key = use_resource(|| async {
		worker(|| Ok(!usda::key().is_empty()))
			.await
			.unwrap_or(false)
	});
	rsx! {
		Form { title: "USDA key", on_save,
			p { class: "hint",
				"USDA FoodData Central answers a few searches an hour without a key of your own. One is free."
			}
			TextField { label: "API key", value, placeholder: if has_key() == Some(true) { "Saved. Leave empty to remove it." } else { "" } }
			button {
				class: "link-button",
				r#type: "button",
				onclick: move |_| open_page(usda::SIGN_UP_URL.to_owned()),
				"Get a key"
			}
		}
	}
}

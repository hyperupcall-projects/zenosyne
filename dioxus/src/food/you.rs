// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The person: what the goals are worked out from, recipes and settings.
//! After OpenNutriTracker's `features/profile`, `features/onboarding` and
//! `features/settings`.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::food::meals::Shares;
use zenosyne_core::food::profile::{
	ADULT_AGE, Activity, Gender, Goal, Macros, Reference, WATER_ML, WEIGHT_KG, bmi, bmi_band,
	healthy_weights,
};
use zenosyne_core::food::{Meal, Settings, Weight, open_food_facts, usda};
use zenosyne_core::units::Units;

use super::detail::open_page;
use super::dialogs::{Dialog, pick};
use super::widgets::{
	Dialog as Sheet, Icon, NumberField, TextField, Toggle, icon, parse, row, segments,
};
use super::{Data, Screen, ScreenHead, Tracker, worker};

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
	Shares,
	/// How the goal comes about.
	Explained,
	UsdaKey,
}

#[component]
pub fn You() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut settings_open = use_signal(|| false);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	let units = tracker.units();
	let weight = data.weight_kg();
	let mut edit = move |field| dialog.set(Some(Dialog::Profile(field)));
	let kg = |kg: f64| format!("{} {}", units.weight(kg), units.weight_unit());
	let rate = match (settings.goal, settings.weekly_rate_kg) {
		(Goal::Maintain, _) => None,
		(goal, rate) => {
			let sign = if goal == Goal::Lose { "−" } else { "+" };
			Some(rate.map_or("Standard".to_owned(), |rate| {
				format!("{sign}{}/week", kg(rate))
			}))
		}
	};
	let target = settings.target_weight_kg.map(|target| {
		let left = weight.map(|weight| (target - weight).abs());
		match left.filter(|left| *left >= 0.05) {
			Some(left) => format!("{} · {} to go", kg(target), kg(left)),
			None => kg(target),
		}
	});
	let goal_energy = data.goals.map_or("Not set up yet".to_owned(), |goals| {
		format!("{} a day", units.energy(goals.kcal))
	});
	let macros = settings.macros;
	let shares = Shares::PATTERNS
		.iter()
		.find(|(_, shares)| *shares == settings.meal_shares)
		.map_or("Custom", |(name, _)| name);
	rsx! {
		{body(settings.height_cm, weight, units)}
		if !settings.is_set_up() || weight.is_none() {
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
		h3 { class: "food-group", "Goal" }
		div { class: "food-card food-list",
			{me_row(&settings, weight, data.today, units)}
			{row(Icon::Target, "Daily goal", &goal_energy, move || edit(Field::Explained))}
			{row(Icon::Run, "Activity", settings.activity.label(), move || edit(Field::Activity))}
			{row(Icon::Flag, "Goal", settings.goal.label(), move || edit(Field::Goal))}
			if let Some(rate) = &rate {
				{row(Icon::Trends, "Weekly rate", rate, move || edit(Field::Rate))}
			}
			if settings.gender == Some(Gender::NonBinary) {
				{row(
					Icon::Sliders,
					"Calorie reference",
					settings.reference.label(),
					move || edit(Field::Reference),
				)}
			}
		}
		if !settings.hide_weight {
			h3 { class: "food-group", "Weight" }
			div { class: "food-card food-list",
				{row(
					Icon::Flag,
					"Target weight",
					target.as_deref().unwrap_or("Not set"),
					move || edit(Field::TargetWeight),
				)}
				if !data.weights.is_empty() {
					{row(
						Icon::Calendar,
						"Weight history",
						&count(data.weights.len(), "entry", "entries"),
						move || edit(Field::Weights),
					)}
				}
			}
		}
		h3 { class: "food-group", "Water and fasting" }
		div { class: "food-card food-list",
			{row(
				Icon::Drop,
				"Water goal",
				&format!("{} {}", units.water(settings.water_goal()), units.water_unit()),
				move || edit(Field::Water),
			)}
			{row(
				Icon::Timer,
				"Fasting timer",
				&data.fast.as_ref().map_or(String::new(), super::home::fast_left),
				move || tracker.open(Screen::Fasting),
			)}
		}
		h3 { class: "food-group", "Your food" }
		div { class: "food-card food-list",
			{row(
				Icon::Recipe,
				"Recipes",
				&count(
					data.library
						.iter()
						.filter(|saved| matches!(saved, zenosyne_core::food::Saved::Recipe(_)))
						.count(),
					"recipe",
					"recipes",
				),
				move || tracker.open(Screen::Recipes),
			)}
			{row(
				Icon::Plus,
				"New food",
				"With the values from its label",
				move || tracker.open(Screen::Edit(Box::default())),
			)}
		}
		div { class: "food-card food-nutrients",
			button {
				class: "food-fold",
				r#type: "button",
				aria_expanded: settings_open().to_string(),
				onclick: move |_| settings_open.toggle(),
				strong { "More settings" }
				{icon(Icon::Expand, 20)}
			}
			if settings_open() {
				{row(
					Icon::Sliders,
					"Macros",
					&format!("{}% carbs, {}% fat, {}% protein", macros.carbs, macros.fat, macros.protein),
					move || edit(Field::Macros),
				)}
				{row(Icon::Lunch, "Energy by meal", shares, move || edit(Field::Shares))}
				{row(
					Icon::Flame,
					"Daily adjustment",
					&format!(
						"{}{}",
						if settings.kcal_adjustment > 0.0 { "+" } else { "" },
						units.energy(settings.kcal_adjustment),
					),
					move || edit(Field::Adjustment),
				)}
				Toggle {
					label: "Activity",
					note: "Energy burned adds to the day's goal",
					on: !settings.hide_activity,
					on_change: move |on: bool| tracker.save(|settings| settings.hide_activity = !on),
				}
				Toggle {
					label: "Water",
					on: !settings.hide_water,
					on_change: move |on: bool| tracker.save(|settings| settings.hide_water = !on),
				}
				Toggle {
					label: "Weight",
					on: !settings.hide_weight,
					on_change: move |on: bool| tracker.save(|settings| settings.hide_weight = !on),
				}
				Toggle {
					label: "Show on the calendar",
					note: "What was eaten, above each day on Do",
					on: !settings.hide_on_calendar,
					on_change: move |on: bool| tracker.save(|settings| settings.hide_on_calendar = !on),
				}
				{row(
					Icon::Search,
					"USDA FoodData Central key",
					"For more searches an hour, on this device",
					move || edit(Field::UsdaKey),
				)}
			}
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

fn count(number: usize, one: &str, many: &str) -> String {
	format!("{number} {}", if number == 1 { one } else { many })
}

/// The body mass index, once there is a height and a weight.
fn body(height_cm: Option<f64>, weight: Option<f64>, units: Units) -> Element {
	let (Some(kg), Some(cm)) = (weight, height_cm) else {
		return rsx! {};
	};
	let value = bmi(kg, cm);
	let band = bmi_band(value);
	let (low, high) = healthy_weights(cm);
	let unit = units.weight_unit();
	rsx! {
		div { class: "food-body-index",
			div { class: "food-bmi", "data-healthy": band.healthy.to_string(),
				strong { "{value:.1}" }
				span { "BMI" }
			}
			strong { "{band.label}" }
			span { class: "hint", "Risk of comorbidities: {band.risk}" }
			details { class: "food-micros",
				summary { "What this says" }
				p { class: "hint",
					"Body mass index is a rough measure for adults: it does not tell muscle from fat, and does not suit children, pregnancy or athletes. For {units.body_height(cm)}, the WHO's normal range is {units.weight(low)}–{units.weight(high)} {unit}."
				}
			}
		}
	}
}

/// What the goals go by that is entered on the Me page, which it opens.
fn me_row(settings: &Settings, weight: Option<f64>, today: NaiveDate, units: Units) -> Element {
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
					"Calorie goals are calculated with adult reference equations. Under 19, check the result with a doctor or dietitian."
				}
			}
			h3 { class: "food-group", "How active are you? (without workouts)" }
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
				"The goal is estimated with the equations of the Institute of Medicine (2005). It is a starting point, not medical advice, and can be changed on the Settings tab."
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
			"Activity",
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
		Field::Shares => rsx! { MealShares {} },
		Field::Explained => rsx! { Explained {} },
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
				"1 kg of body fat stores about 7,700 kcal, so each kg per week shifts the goal by about 1,100 kcal per day. The standard is 500 kcal a day."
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
				"Together {sum}% of the day's energy. Carbohydrates and protein provide 4 kcal per gram, fat 9 kcal per gram."
			}
		}
	}
}

#[component]
fn MealShares() -> Element {
	let tracker = use_context::<Tracker>();
	let now = tracker.settings().meal_shares;
	let mut shares = use_signal(|| now);
	let on_save = use_callback(move |()| {
		let chosen = shares();
		if chosen.sum() != 100 {
			return Err(format!("Together they are {}%, not 100%", chosen.sum()));
		}
		tracker.save(|settings| settings.meal_shares = chosen);
		Ok(())
	});
	let sum = shares().sum();
	rsx! {
		Form { title: "Energy by meal", on_save,
			div { class: "food-presets", role: "group", aria_label: "Quick presets",
				for (name, pattern) in Shares::PATTERNS {
					button {
						key: "{name}",
						class: "food-chip",
						r#type: "button",
						aria_pressed: (shares() == pattern).to_string(),
						onclick: move |_| shares.set(pattern),
						"{name}"
					}
				}
			}
			for meal in Meal::ALL {
				label { key: "{meal.slug()}", class: "food-field",
					span { class: "food-field-label", "{meal.label()}: {shares().of(meal)}%" }
					input {
						class: "food-slider",
						r#type: "range",
						min: "0",
						max: "100",
						step: "5",
						value: "{shares().of(meal)}",
						oninput: move |event| {
							if let Ok(value) = event.value().parse() {
								shares.with_mut(|shares| shares.set(meal, value));
							}
						},
					}
				}
			}
			p { class: if sum == 100 { "hint" } else { "warning-text" },
				"Together {sum}%. A meal at 0% is left out of the day until something is added to it."
			}
		}
	}
}

/// Every number that goes into the goal.
#[component]
fn Explained() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let units = tracker.units();
	let data = tracker.data.read();
	let parts = data.as_ref().and_then(|data| {
		Some((
			settings.breakdown(data.weight_kg()?, data.today)?,
			data.now.burned_kcal(),
		))
	});
	let unit = units.energy_unit();
	let signed = |kcal: f64| {
		let value = units.energy_value(kcal);
		match value {
			0 => format!("0 {unit}"),
			1.. => format!("+{value} {unit}"),
			_ => format!("−{} {unit}", -value),
		}
	};
	rsx! {
		Sheet { title: "Daily goal", on_close: move |()| dialog.set(None),
			if let Some((parts, burned)) = parts {
				table { class: "food-table",
					tbody {
						tr {
							th { scope: "row", "Energy a day takes" }
							td { "{units.energy(parts.expenditure)}" }
						}
						tr {
							th { scope: "row", "{settings.goal.label()}" }
							td { "{signed(parts.weight)}" }
						}
						tr {
							th { scope: "row", "Daily adjustment" }
							td { "{signed(parts.adjustment)}" }
						}
						tr {
							th { scope: "row", "Today's activity" }
							td { "{signed(burned)}" }
						}
						tr { class: "food-table-sum",
							th { scope: "row", "Today's goal" }
							td { "{units.energy(parts.total() + burned)}" }
						}
					}
				}
				p { class: "hint",
					"The energy you use on a typical day is estimated with the IOM 2005 equation from your age, weight, height and activity level. Energy burned by logged activities is added on top, so a planned deficit or surplus stays the same on training days."
				}
				p { class: "hint",
					"All formulas are population-level estimates — individual needs vary. Your goal is a starting point, not medical advice."
				}
			} else {
				p { "There is no goal yet." }
				button {
					class: "btn primary food-wide",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Setup),
					"Set up"
				}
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

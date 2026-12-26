// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The person: what the goals are worked out from, recipes and settings.
//! After OpenNutriTracker's `features/profile`, `features/onboarding` and
//! `features/settings`.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::food::meals::Shares;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::profile::{
	ADULT_AGE, Activity, CM_PER_INCH, Gender, Goal, HEIGHT_CM, MIN_AGE, Macros, Reference,
	WATER_ML, WEIGHT_KG, bmi, bmi_band, healthy_weights,
};
use zenosyne_core::food::{Meal, Settings, Weight, open_food_facts, usda};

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
	Height,
	Birthday,
	Gender,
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
	let today = data.today;
	let weight = data.weight_kg();
	let mut edit = move |field| dialog.set(Some(Dialog::Profile(field)));
	let kg = |kg: f64| format!("{} {}", settings.weight(kg), settings.weight_unit());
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
		format!(
			"{} {} a day",
			settings.energy(goals.kcal),
			settings.energy_unit()
		)
	});
	let macros = settings.macros;
	let shares = Shares::PATTERNS
		.iter()
		.find(|(_, shares)| *shares == settings.meal_shares)
		.map_or("Custom", |(name, _)| name);
	rsx! {
		{body(&settings, weight)}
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
			{row(Icon::Target, "Daily goal", &goal_energy, move || edit(Field::Explained))}
			{row(Icon::Run, "Activity", settings.activity.label(), move || edit(Field::Activity))}
			{row(Icon::Flag, "Goal", settings.goal.label(), move || edit(Field::Goal))}
			if let Some(rate) = &rate {
				{row(Icon::Trends, "Weekly rate", rate, move || edit(Field::Rate))}
			}
		}
		if !settings.hide_weight {
			h3 { class: "food-group", "Weight" }
			div { class: "food-card food-list",
				{row(
					Icon::Scale,
					"Weight",
					&weight.map_or("Not logged yet".to_owned(), kg),
					move || dialog.set(Some(Dialog::Weight(today))),
				)}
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
				&format!("{} {}", settings.water(settings.water_goal()), settings.water_unit()),
				move || edit(Field::Water),
			)}
			{row(
				Icon::Timer,
				"Fasting timer",
				&data.fast.as_ref().map_or(String::new(), super::home::fast_left),
				move || tracker.open(Screen::Fasting),
			)}
		}
		h3 { class: "food-group", "Profile" }
		div { class: "food-card food-list",
			{row(
				Icon::Height,
				"Height",
				&settings.height_cm.map_or("Not set".to_owned(), |cm| settings.height(cm)),
				move || edit(Field::Height),
			)}
			{row(
				Icon::Calendar,
				"Age",
				&settings.age(today).map_or("Not set".to_owned(), |age| format!("{age} years")),
				move || edit(Field::Birthday),
			)}
			{row(Icon::Person, "Gender", settings.gender.label(), move || edit(Field::Gender))}
			if settings.gender == Gender::NonBinary {
				{row(
					Icon::Sliders,
					"Calorie reference",
					settings.reference.label(),
					move || edit(Field::Reference),
				)}
			}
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
						"{}{} {}",
						if settings.kcal_adjustment > 0.0 { "+" } else { "" },
						settings.energy(settings.kcal_adjustment),
						settings.energy_unit(),
					),
					move || edit(Field::Adjustment),
				)}
				{segments(
					"Units",
					[(false, "Metric"), (true, "Imperial")],
					Some(settings.imperial),
					move |imperial| tracker.save(|settings| settings.imperial = imperial),
				)}
				{segments(
					"Energy in",
					[(false, "kcal"), (true, "kJ")],
					Some(settings.kilojoules),
					move |kilojoules| tracker.save(|settings| settings.kilojoules = kilojoules),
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
fn body(settings: &Settings, weight: Option<f64>) -> Element {
	let (Some(kg), Some(cm)) = (weight, settings.height_cm) else {
		return rsx! {};
	};
	let value = bmi(kg, cm);
	let band = bmi_band(value);
	let (low, high) = healthy_weights(cm);
	let unit = settings.weight_unit();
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
					"Body mass index is a rough measure for adults: it does not tell muscle from fat, and does not suit children, pregnancy or athletes. For {settings.height(cm)}, the WHO's normal range is {settings.weight(low)}–{settings.weight(high)} {unit}."
				}
			}
		}
	}
}

/// The questions the goals come from, all at once.
#[component]
pub fn Setup() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let today = tracker.today();
	let latest = tracker.data.peek().as_ref().and_then(Data::weight_kg);
	let mut birthday = use_signal(|| settings.birthday);
	let mut gender = use_signal(|| settings.birthday.map(|_| settings.gender));
	let mut imperial = use_signal(|| settings.imperial);
	let (feet, inches, height) = height_fields(&settings);
	let mut activity = use_signal(|| settings.activity);
	let mut goal = use_signal(|| settings.goal);
	let mut weight = use_signal(|| latest.map_or(String::new(), |kg| settings.weight(kg)));
	let mut problem = use_signal(|| None::<String>);
	let unit = if imperial() { "lb" } else { "kg" };
	let age = birthday().and_then(|birthday| today.years_since(birthday));
	rsx! {
		ScreenHead { title: "Your daily goal" }
		div { class: "food-body",
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			div { class: "food-card food-form",
				label { class: "food-field",
					span { class: "food-field-label", "Birthday" }
					input {
						class: "client-input",
						r#type: "date",
						max: "{today}",
						value: birthday().map_or(String::new(), |date| date.to_string()),
						onchange: move |event| birthday.set(event.value().parse().ok()),
					}
				}
				if age.is_some_and(|age| i64::from(age) < ADULT_AGE) {
					p { class: "warning-text",
						"Calorie goals are calculated with adult reference equations. Under 19, check the result with a doctor or dietitian."
					}
				}
				span { class: "food-field-label", "Gender" }
				{segments(
					"Gender",
					Gender::ALL.map(|gender| (gender, gender.label())),
					gender(),
					move |choice| gender.set(Some(choice)),
				)}
				{segments(
					"Units",
					[(false, "Metric"), (true, "Imperial")],
					Some(imperial()),
					move |choice| {
						// The same weight in the other unit.
						let typed = parse(&weight.peek());
						if choice != imperial()
							&& let Some(value) = typed
						{
							let from = Settings { imperial: !choice, ..Default::default() };
							let to = Settings { imperial: choice, ..Default::default() };
							weight.set(to.weight(from.weight_from_input(value)));
						}
						imperial.set(choice);
					},
				)}
				HeightInputs { imperial: imperial(), feet, inches, height }
				NumberField { label: "Weight", value: weight, unit }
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
					let units = Settings { imperial: imperial(), ..Default::default() };
					let kg = parse(&weight.peek())
						.map(|value| units.weight_from_input(value))
						.filter(|kg| WEIGHT_KG.contains(kg));
					let cm = read_height(imperial(), feet, inches, height);
					let trouble = if !birthday().is_some_and(|date| is_birthday(date, today)) {
						Some(format!("Enter your birthday. The goals are for people from {MIN_AGE} years."))
					} else if gender().is_none() {
						Some("Choose your gender".into())
					} else if cm.is_none() || kg.is_none() {
						Some("Enter a valid height and weight".into())
					} else {
						None
					};
					let (Some(kg), Some(chosen), None) = (kg, gender(), &trouble) else {
						problem.set(trouble);
						return;
					};
					let weighed = Weight { date: today, kg };
					// Before the settings, which work the goals out from it.
					let store = tracker.store.peek().clone();
					if latest.is_none_or(|latest| (latest - kg).abs() > 0.05)
						&& let Err(message) = store.put_weight(weighed)
					{
						problem.set(Some(message));
						return;
					}
					tracker.save(|settings| {
						settings.birthday = birthday();
						settings.gender = chosen;
						settings.imperial = imperial();
						settings.height_cm = cm;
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

fn is_birthday(date: NaiveDate, today: NaiveDate) -> bool {
	today
		.years_since(date)
		.is_some_and(|age| (MIN_AGE..=120).contains(&i64::from(age)))
}

/// Feet, inches and centimetres, filled in with the height there is.
fn height_fields(settings: &Settings) -> (Signal<String>, Signal<String>, Signal<String>) {
	let cm = settings.height_cm;
	let whole = cm.map(|cm| (cm / CM_PER_INCH).round() as i64);
	(
		use_signal(|| whole.map_or(String::new(), |inches| (inches / 12).to_string())),
		use_signal(|| whole.map_or(String::new(), |inches| (inches % 12).to_string())),
		use_signal(|| cm.map_or(String::new(), |cm| trimmed(cm, 1))),
	)
}

fn read_height(
	imperial: bool,
	feet: Signal<String>,
	inches: Signal<String>,
	height: Signal<String>,
) -> Option<f64> {
	let cm = if imperial {
		(parse(&feet.peek())? * 12.0 + parse(&inches.peek()).unwrap_or(0.0)) * CM_PER_INCH
	} else {
		parse(&height.peek())?
	};
	HEIGHT_CM.contains(&cm).then_some(cm)
}

#[component]
fn HeightInputs(
	imperial: bool,
	feet: Signal<String>,
	inches: Signal<String>,
	height: Signal<String>,
) -> Element {
	rsx! {
		if imperial {
			div { class: "food-fields",
				NumberField { label: "Height", value: feet, unit: "ft" }
				NumberField { label: "Inches", value: inches, unit: "in" }
			}
		} else {
			NumberField { label: "Height", value: height, unit: "cm", placeholder: "e.g. 170" }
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
		Field::Gender => pick(
			tracker,
			"Gender",
			Gender::ALL.map(|gender| (gender, gender.label(), "")),
			settings.gender,
			|settings, gender| settings.gender = gender,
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
		Field::Height => rsx! { Height {} },
		Field::Birthday => rsx! { Birthday {} },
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
	let value = use_signal(|| {
		settings
			.weekly_rate_kg
			.map_or(String::new(), |kg| settings.weight(kg))
	});
	let units = settings.clone();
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
			NumberField { label: "A week", value, unit: settings.weight_unit(), autofocus: true }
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
	let value = use_signal(|| {
		settings
			.target_weight_kg
			.map_or(String::new(), |kg| settings.weight(kg))
	});
	let mut taper = use_signal(|| settings.taper);
	let units = settings.clone();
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
			settings.height(cm),
			settings.weight(low),
			settings.weight(high),
			settings.weight_unit()
		)
	});
	rsx! {
		Form {
			title: "Target weight",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.target_weight_kg = None),
			NumberField { label: "Target weight", value, unit: settings.weight_unit(), autofocus: true }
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
	let settings = tracker.settings();
	let weights: Vec<Weight> = tracker.data.read().as_ref().map_or(Vec::new(), |data| {
		data.weights.iter().rev().copied().collect()
	});
	rsx! {
		Sheet { title: "Weight history", on_close: move |()| dialog.set(None),
			div { class: "food-list",
				for weight in weights {
					div { key: "{weight.date}", class: "food-line",
						span { class: "food-row-text",
							strong { "{settings.weight(weight.kg)} {settings.weight_unit()}" }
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
	let value = use_signal(|| settings.water(settings.water_goal()));
	let imperial = settings.imperial;
	let on_save = use_callback(move |()| {
		let ml = parse(&value.peek()).map(|value| {
			if imperial {
				value * zenosyne_core::food::item::ML_PER_FLUID_OUNCE
			} else {
				value
			}
		});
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
			NumberField { label: "A day", value, unit: settings.water_unit(), autofocus: true }
		}
	}
}

#[component]
fn Height() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let (feet, inches, height) = height_fields(&settings);
	let imperial = settings.imperial;
	let on_save = use_callback(
		move |()| match read_height(imperial, feet, inches, height) {
			Some(cm) => {
				tracker.save(|settings| settings.height_cm = Some(cm));
				Ok(())
			}
			None => Err("Enter a height".into()),
		},
	);
	rsx! {
		Form { title: "Height", on_save,
			HeightInputs { imperial, feet, inches, height }
		}
	}
}

#[component]
fn Birthday() -> Element {
	let tracker = use_context::<Tracker>();
	let today = tracker.today();
	let mut value = use_signal(|| tracker.settings().birthday);
	let on_save = use_callback(
		move |()| match value().filter(|date| is_birthday(*date, today)) {
			Some(date) => {
				tracker.save(|settings| settings.birthday = Some(date));
				Ok(())
			}
			None => Err(format!(
				"Enter a birthday. The goals are for people from {MIN_AGE} years."
			)),
		},
	);
	rsx! {
		Form { title: "Birthday", on_save,
			label { class: "food-field",
				span { class: "food-field-label", "Birthday" }
				input {
					class: "client-input",
					r#type: "date",
					max: "{today}",
					value: value().map_or(String::new(), |date| date.to_string()),
					onchange: move |event| value.set(event.value().parse().ok()),
				}
			}
		}
	}
}

#[component]
fn Adjustment() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let value = use_signal(|| settings.energy(settings.kcal_adjustment).to_string());
	let units = settings.clone();
	let on_save = use_callback(move |()| {
		let kcal = parse(&value.peek()).map(|value| units.energy_from_input(value));
		match kcal.filter(|kcal| kcal.abs() <= 2000.0) {
			Some(kcal) => {
				tracker.save(|settings| settings.kcal_adjustment = kcal);
				Ok(())
			}
			None => Err(format!(
				"Enter a number up to {} {}, negative to take off",
				units.energy(2000.0),
				units.energy_unit()
			)),
		}
	});
	rsx! {
		Form {
			title: "Daily adjustment",
			on_save,
			on_reset: move |()| tracker.save(|settings| settings.kcal_adjustment = 0.0),
			// Typed as text: a number pad on a phone may have no minus.
			TextField { label: "Added to the goal, in {settings.energy_unit()}", value }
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
	let data = tracker.data.read();
	let parts = data.as_ref().and_then(|data| {
		Some((
			settings.breakdown(data.weight_kg()?, data.today)?,
			data.now.burned_kcal(),
		))
	});
	let unit = settings.energy_unit();
	let signed = |kcal: f64| {
		let value = settings.energy(kcal);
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
							td { "{settings.energy(parts.expenditure)} {unit}" }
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
							td { "{settings.energy(parts.total() + burned)} {unit}" }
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

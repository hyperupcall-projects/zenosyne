// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The small sheets: what to add, a drink, a weight, an entry's amount.
//! After OpenNutriTracker's `add_item_bottom_sheet`, `edit_dialog`,
//! `copy_or_delete_dialog` and the water and weight dialogs.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::food::activities::{Activity, burned_kcal};
use zenosyne_core::food::diary::Order;
use zenosyne_core::food::item::ML_PER_FLUID_OUNCE;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::profile::WEIGHT_KG;
use zenosyne_core::food::{Drink, Entry, Meal, Weight, Workout, activities, new_id};

use super::detail::{AmountFields, energy_line};
use super::widgets::{
	Dialog as Sheet, Icon, NumberField, TextField, choices, icon, parse, segments,
};
use super::{Notice, Screen, Tracker, you};

#[derive(Clone, PartialEq, Debug)]
pub enum Dialog {
	/// What to add on a day.
	Add(NaiveDate),
	Water(NaiveDate),
	Weight(NaiveDate),
	/// An entry's amount and meal.
	Entry(Box<Entry>),
	/// What can be done with a whole meal.
	Meal(NaiveDate, Meal),
	/// Energy without a food from a database.
	Quick,
	/// How long an activity was done.
	Activity(&'static Activity),
	/// Energy burned, as another device measured it.
	CustomActivity,
	Workout(Workout),
	/// Something about the person, on the Settings tab.
	Profile(you::Field),
}

#[component]
pub fn Dialogs() -> Element {
	let tracker = use_context::<Tracker>();
	let dialog = (tracker.dialog)();
	match dialog {
		None => rsx! {},
		Some(Dialog::Add(date)) => rsx! { AddMenu { date } },
		Some(Dialog::Water(date)) => rsx! { Water { date } },
		Some(Dialog::Weight(date)) => rsx! { WeightLog { date } },
		Some(Dialog::Entry(entry)) => rsx! { EntryEdit { entry: *entry } },
		Some(Dialog::Meal(date, meal)) => rsx! { MealMenu { date, meal } },
		Some(Dialog::Quick) => rsx! { Quick {} },
		Some(Dialog::Activity(activity)) => rsx! { ActivityLog { code: activity.code } },
		Some(Dialog::CustomActivity) => rsx! { CustomActivity {} },
		Some(Dialog::Workout(workout)) => rsx! { WorkoutEdit { workout } },
		Some(Dialog::Profile(field)) => rsx! { you::ProfileField { field } },
	}
}

/// The meals to add to, the one it is time for picked out, and the rest a
/// day records.
#[component]
fn AddMenu(date: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let suggested = tracker.meal_now();
	rsx! {
		Sheet { title: "Add", on_close: move |()| dialog.set(None),
			div { class: "food-add-grid",
				for meal in Meal::ALL {
					button {
						key: "{meal.slug()}",
						class: "food-tile",
						r#type: "button",
						"data-suggested": (meal == suggested).to_string(),
						onclick: move |_| tracker.add_to(date, meal),
						span { class: "food-chip-icon", {icon(Icon::of(meal), 24)} }
						"{meal.label()}"
					}
				}
				if !settings.hide_activity {
					button {
						class: "food-tile",
						r#type: "button",
						onclick: move |_| {
							let mut target = tracker.target;
							target.write().date = date;
							tracker.open(Screen::Activities);
						},
						span { class: "food-chip-icon", {icon(Icon::Run, 24)} }
						"Activity"
					}
				}
				if !settings.hide_water {
					button {
						class: "food-tile",
						r#type: "button",
						onclick: move |_| dialog.set(Some(Dialog::Water(date))),
						span { class: "food-chip-icon", {icon(Icon::Drop, 24)} }
						"Water"
					}
				}
			}
		}
	}
}

/// A drink of water, up to a litre at a time.
#[component]
fn Water(date: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let (step, most, usual) = if settings.imperial {
		(1.0, 32.0, 8.0)
	} else {
		(50.0, 1000.0, 250.0)
	};
	let mut amount = use_signal(|| usual);
	let to_ml = if settings.imperial {
		ML_PER_FLUID_OUNCE
	} else {
		1.0
	};
	let drinks = tracker.data.read().as_ref().map_or(Vec::new(), |data| {
		if data.date == date {
			data.day.drinks.clone()
		} else {
			data.now.drinks.clone()
		}
	});
	let drunk: f64 = drinks.iter().map(|drink| drink.ml).sum();
	let goal = settings.water_goal();
	let unit = settings.water_unit();
	let last = drinks.last().map(|drink| drink.id.clone());
	let all: Vec<String> = drinks.iter().map(|drink| drink.id.clone()).collect();
	let mut close = move || dialog.set(None);
	rsx! {
		Sheet {
			title: "Water",
			on_close: move |()| close(),
			footer: rsx! {
				if let Some(last) = last {
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| {
							let ids = [last.clone()];
							tracker.write(None, move |store| store.delete_drinks(&ids));
						},
						"Undo last"
					}
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| {
							let ids = all.clone();
							tracker.write(None, move |store| store.delete_drinks(&ids));
						},
						"Reset"
					}
				}
				button {
					class: "btn primary",
					r#type: "button",
					disabled: amount() <= 0.0,
					onclick: move |_| {
						let (date, time) = tracker.at(date);
						let drink = Drink { id: new_id(), date, time, ml: amount() * to_ml };
						tracker.write(None, move |store| store.put_drink(&drink));
						close();
					},
					"Add {trimmed(amount(), 0)} {unit}"
				}
			},
			p { class: "food-water-total",
				strong { "{settings.water(drunk)}" }
				" / {settings.water(goal)} {unit}"
			}
			{super::widgets::bar(drunk / goal, "var(--food-protein)")}
			input {
				class: "food-slider",
				r#type: "range",
				min: "0",
				max: "{most}",
				step: "{step}",
				value: "{amount}",
				aria_label: "Amount of water in {unit}",
				oninput: move |event| {
					if let Ok(value) = event.value().parse() {
						amount.set(value);
					}
				},
			}
		}
	}
}

#[component]
fn WeightLog(date: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let today = tracker.today();
	let mut day = use_signal(|| date);
	let latest = tracker
		.data
		.read()
		.as_ref()
		.and_then(|data| data.weight_on(date).or(data.weight_kg()))
		.map_or(String::new(), |kg| settings.weight(kg));
	let value = use_signal(|| latest);
	let mut problem = use_signal(|| None::<&'static str>);
	let units = settings.clone();
	let save = use_callback(move |()| {
		let kg = parse(&value.read()).map(|value| units.weight_from_input(value));
		match kg.filter(|kg| WEIGHT_KG.contains(kg)) {
			Some(kg) => {
				let weight = Weight { date: day(), kg };
				let settings = units.clone();
				tracker.write(None, move |store| {
					store.put_weight(weight)?;
					match zenosyne_core::food::store::goals(&settings, &store.weights()?, today) {
						Some(goals) => store.set_goals(today, goals),
						None => Ok(()),
					}
				});
				dialog.set(None);
			}
			None => problem.set(Some("Enter a weight")),
		}
	});
	rsx! {
		Sheet {
			title: "Weight",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| save.call(()),
					"Save"
				}
			},
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			NumberField {
				label: "Weight",
				value,
				unit: settings.weight_unit(),
				autofocus: true,
				on_enter: move |()| save.call(()),
			}
			label { class: "food-field",
				span { class: "food-field-label", "Date" }
				input {
					class: "client-input",
					r#type: "date",
					max: "{today}",
					value: "{day}",
					onchange: move |event| {
						if let Ok(date) = event.value().parse::<NaiveDate>() {
							day.set(date.min(today));
						}
					},
				}
			}
		}
	}
}

#[component]
fn EntryEdit(entry: Entry) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let amount = use_signal(|| trimmed(entry.amount, 2));
	let unit = use_signal(|| entry.unit);
	let mut meal = use_signal(|| entry.meal);
	let today = tracker.today();
	let changed = parse(&amount.read()).filter(|amount| *amount > 0.0);
	let (saved, copied, deleted, opened) = (
		entry.clone(),
		entry.clone(),
		entry.clone(),
		entry.food.clone(),
	);
	rsx! {
		Sheet {
			title: "{entry.food.name}",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn danger",
					r#type: "button",
					onclick: move |_| {
						tracker.delete_entries(vec![deleted.clone()]);
						dialog.set(None);
					},
					"Delete"
				}
				button {
					class: "btn",
					r#type: "button",
					title: "Eat this again today",
					onclick: move |_| {
						tracker.copy_entries(std::slice::from_ref(&copied), today, meal());
						dialog.set(None);
					},
					"Copy to today"
				}
				button {
					class: "btn primary",
					r#type: "button",
					disabled: changed.is_none(),
					onclick: move |_| {
						if let Some(amount) = changed {
							let entry = Entry {
								amount,
								unit: unit(),
								meal: meal(),
								..saved.clone()
							};
							tracker.write(None, move |store| store.put_entries(&[entry], None));
							dialog.set(None);
						}
					},
					"Save"
				}
			},
			AmountFields { food: entry.food.clone(), amount, unit }
			{energy_line(&entry.food, changed.unwrap_or(0.0), unit(), &settings)}
			{segments(
				"Meal",
				Meal::ALL.map(|meal| (meal, meal.label())),
				Some(meal()),
				move |choice| meal.set(choice),
			)}
			button {
				class: "link-button",
				r#type: "button",
				onclick: move |_| {
					let mut target = tracker.target;
					target.set(super::Target { date: entry.date, meal: meal() });
					tracker.open(Screen::Detail(Box::new(opened.clone())));
				},
				"All its nutrients"
			}
		}
	}
}

#[component]
fn MealMenu(date: NaiveDate, meal: Meal) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut order = tracker.order;
	let today = tracker.today();
	let entries: Vec<Entry> = tracker.data.read().as_ref().map_or(Vec::new(), |data| {
		let day = if data.date == date {
			&data.day
		} else {
			&data.now
		};
		day.meal(meal, Order::Time).into_iter().cloned().collect()
	});
	let copied = entries.clone();
	let count = entries.len();
	rsx! {
		Sheet {
			title: "{meal.label()}",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn danger",
					r#type: "button",
					onclick: move |_| {
						tracker.delete_entries(entries.clone());
						dialog.set(None);
					},
					if count == 1 { "Delete 1 item" } else { "Delete all {count} items" }
				}
			},
			h3 { class: "settings-heading", "Sort by" }
			div { class: "food-presets", role: "group", aria_label: "Sort by",
				for choice in Order::ALL {
					button {
						key: "{choice.label()}",
						class: "food-chip",
						r#type: "button",
						aria_pressed: (order() == choice).to_string(),
						onclick: move |_| order.set(choice),
						"{choice.label()}"
					}
				}
			}
			h3 { class: "settings-heading", if date == today { "Copy to" } else { "Copy to today" } }
			div { class: "food-add-grid",
				for to in Meal::ALL {
					button {
						key: "{to.slug()}",
						class: "food-tile",
						r#type: "button",
						onclick: {
							let entries = copied.clone();
							move |_| {
								tracker.copy_entries(&entries, today, to);
								dialog.set(None);
							}
						},
						span { class: "food-chip-icon", {icon(Icon::of(to), 24)} }
						"{to.label()}"
					}
				}
			}
		}
	}
}

/// Energy, and the macros if known, without looking a food up.
#[component]
fn Quick() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let title = use_signal(String::new);
	let energy = use_signal(String::new);
	let (carbs, fat, protein) = (
		use_signal(String::new),
		use_signal(String::new),
		use_signal(String::new),
	);
	let kcal = parse(&energy.read())
		.filter(|energy| *energy >= 0.0)
		.map(|energy| settings.energy_from_input(energy));
	let named = zenosyne_core::food::parser::is_food_name(&title.read());
	rsx! {
		Sheet {
			title: "Quick add",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn primary",
					r#type: "button",
					disabled: kcal.is_none() || !named,
					onclick: move |_| {
						let macro_of = |value: Signal<String>| {
							parse(&value.peek()).filter(|grams| *grams >= 0.0)
						};
						let food = zenosyne_core::food::Food {
							code: new_id(),
							name: title.peek().trim().to_owned(),
							per_100: zenosyne_core::food::Nutrients {
								kcal,
								carbs: macro_of(carbs),
								fat: macro_of(fat),
								protein: macro_of(protein),
								..Default::default()
							},
							..Default::default()
						};
						tracker.take(food, 100.0, zenosyne_core::food::Unit::Gram);
						if !tracker.writes_recipe() {
							tracker.done();
						}
						dialog.set(None);
					},
					"Add"
				}
			},
			TextField { label: "Title", value: title, placeholder: "Lunch at work" }
			NumberField { label: "Energy", value: energy, unit: settings.energy_unit() }
			div { class: "food-fields",
				NumberField { label: "Carbs", value: carbs, unit: "g" }
				NumberField { label: "Fat", value: fat, unit: "g" }
				NumberField { label: "Protein", value: protein, unit: "g" }
			}
			p { class: "hint", "Macros are optional." }
		}
	}
}

/// How long an activity from the list took.
#[component]
fn ActivityLog(code: &'static str) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let minutes = use_signal(|| "60".to_owned());
	let Some(activity) = activities::by_code(code) else {
		return rsx! {};
	};
	let weight = tracker
		.data
		.read()
		.as_ref()
		.and_then(super::Data::weight_kg);
	// Without a weight, an average one gives a first idea.
	let kg = weight.unwrap_or(70.0);
	let time = parse(&minutes.read()).filter(|minutes| *minutes > 0.0 && *minutes <= 1440.0);
	let kcal = burned_kcal(activity.met, kg, time.unwrap_or(0.0));
	rsx! {
		Sheet {
			title: "{activity.name}",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn primary",
					r#type: "button",
					disabled: time.is_none(),
					onclick: move |_| {
						if let Some(minutes) = time {
							let (date, time) = tracker.at(tracker.target.peek().date);
							log_workout(tracker, Workout {
								id: new_id(),
								date,
								time,
								code: activity.code.to_owned(),
								name: activity.name.to_owned(),
								minutes,
								kcal,
							});
						}
					},
					"Add"
				}
			},
			p { class: "hint", "{activity.description}" }
			NumberField { label: "Duration", value: minutes, unit: "min", autofocus: true }
			p { class: "food-amount-energy",
				strong { "{settings.energy(kcal)} {settings.energy_unit()}" }
				if weight.is_none() {
					span { class: "hint", " for a weight of 70 kg. Log yours for a better estimate." }
				}
			}
		}
	}
}

fn log_workout(tracker: Tracker, workout: Workout) {
	let mut dialog = tracker.dialog;
	let goals = tracker.data.peek().as_ref().and_then(|data| data.goals);
	tracker.write(
		Some(Notice {
			text: format!("Added {}", workout.name),
			undo: Vec::new(),
		}),
		move |store| store.put_workout(&workout, goals),
	);
	dialog.set(None);
	tracker.done();
}

#[component]
fn CustomActivity() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let (name, energy, minutes) = (
		use_signal(String::new),
		use_signal(String::new),
		use_signal(String::new),
	);
	let kcal = parse(&energy.read())
		.filter(|energy| *energy > 0.0)
		.map(|energy| settings.energy_from_input(energy));
	rsx! {
		Sheet {
			title: "Custom activity",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn primary",
					r#type: "button",
					disabled: kcal.is_none(),
					onclick: move |_| {
						if let Some(kcal) = kcal {
							let (date, time) = tracker.at(tracker.target.peek().date);
							let name = name.peek().trim().to_owned();
							log_workout(tracker, Workout {
								id: new_id(),
								date,
								time,
								code: activities::CUSTOM_CODE.to_owned(),
								name: if name.is_empty() { "Custom activity".into() } else { name },
								minutes: parse(&minutes.peek()).unwrap_or(0.0).clamp(0.0, 1440.0),
								kcal,
							});
						}
					},
					"Add"
				}
			},
			p { class: "hint",
				"Enter the energy burned directly, for workouts that aren't in the list or readings from a fitness tracker."
			}
			NumberField { label: "Energy burned", value: energy, unit: settings.energy_unit(), placeholder: "e.g. 250" }
			TextField { label: "Name (optional)", value: name, placeholder: "e.g. Evening bike commute" }
			NumberField { label: "Duration (optional)", value: minutes, unit: "min" }
		}
	}
}

#[component]
fn WorkoutEdit(workout: Workout) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let settings = tracker.settings();
	let energy = use_signal(|| settings.energy(workout.kcal).to_string());
	let minutes = use_signal(|| trimmed(workout.minutes, 0));
	let before = workout.clone();
	let units = settings.clone();
	let id = workout.id.clone();
	// The energy follows the time, until it is typed in itself.
	let scaled = use_memo(move || {
		let time = parse(&minutes.read())?;
		(before.minutes > 0.0 && (time - before.minutes).abs() > f64::EPSILON)
			.then(|| before.kcal * time / before.minutes)
	});
	rsx! {
		Sheet {
			title: "{workout.name}",
			on_close: move |()| dialog.set(None),
			footer: rsx! {
				button {
					class: "btn danger",
					r#type: "button",
					onclick: move |_| {
						let id = id.clone();
						tracker.write(None, move |store| store.delete_workout(&id));
						dialog.set(None);
					},
					"Delete"
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| {
						let typed = parse(&energy.peek()).map(|energy| units.energy_from_input(energy));
						let unchanged = *energy.peek() == units.energy(workout.kcal).to_string();
						let kcal = match scaled() {
							Some(scaled) if unchanged => scaled,
							_ if unchanged => workout.kcal,
							_ => typed.unwrap_or(workout.kcal),
						};
						let changed = Workout {
							kcal: kcal.max(0.0),
							minutes: parse(&minutes.peek()).unwrap_or(workout.minutes).clamp(0.0, 1440.0),
							..workout.clone()
						};
						tracker.write(None, move |store| store.put_workout(&changed, None));
						dialog.set(None);
					},
					"Save"
				}
			},
			NumberField { label: "Duration", value: minutes, unit: "min" }
			NumberField { label: "Energy burned", value: energy, unit: settings.energy_unit() }
			if let Some(kcal) = scaled() {
				p { class: "hint", "That is about {settings.energy(kcal)} {settings.energy_unit()} for the new time, unless you type another." }
			}
		}
	}
}

/// Kept here so that a choice among several closes its sheet.
pub fn pick<T: Copy + PartialEq + 'static>(
	tracker: Tracker,
	title: &'static str,
	options: impl IntoIterator<Item = (T, &'static str, &'static str)>,
	current: T,
	change: fn(&mut zenosyne_core::food::Settings, T),
) -> Element {
	let mut dialog = tracker.dialog;
	rsx! {
		Sheet { title, on_close: move |()| dialog.set(None),
			{choices(title, options, current, move |choice| {
				tracker.save(|settings| change(settings, choice));
				dialog.set(None);
			})}
		}
	}
}

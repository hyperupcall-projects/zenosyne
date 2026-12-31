// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The small sheets: a weight, an entry's amount, a day's food.
//! After OpenNutriTracker's `edit_dialog`, `copy_or_delete_dialog` and the
//! weight dialog.

use chrono::{NaiveDate, NaiveTime};
use dioxus::prelude::*;
use zenosyne_core::food::diary::Order;
use zenosyne_core::food::nutrients::trimmed;
use zenosyne_core::food::profile::WEIGHT_KG;
use zenosyne_core::food::{Entry, Food, Weight};

use super::detail::{AmountFields, energy_line};
use super::energy::DayEnergy;
use super::widgets::{Dialog as Sheet, NumberField, choices, parse};
use super::{Screen, Tracker, picture, sharing, you};

#[derive(Clone, PartialEq, Debug)]
pub enum Dialog {
	Weight(NaiveDate),
	/// An entry's amount and time.
	Entry(Box<Entry>),
	/// What can be done with everything eaten on a day.
	Foods(NaiveDate),
	/// Everything that went into a day's energy.
	Energy(NaiveDate),
	/// What the camera can read.
	Readable,
	/// Giving a food's nutrition facts to Open Food Facts.
	Share(Box<Food>),
	/// The account for that.
	Account,
	/// Something the goals go by, or the weights there are.
	Profile(you::Field),
}

#[component]
pub fn Dialogs() -> Element {
	let tracker = use_context::<Tracker>();
	let dialog = (tracker.dialog)();
	match dialog {
		None => rsx! {},
		Some(Dialog::Weight(date)) => rsx! { WeightLog { date } },
		Some(Dialog::Entry(entry)) => rsx! { EntryEdit { entry: *entry } },
		Some(Dialog::Foods(date)) => rsx! { FoodsMenu { date } },
		Some(Dialog::Energy(date)) => rsx! { DayEnergy { date } },
		Some(Dialog::Readable) => rsx! { picture::Readable {} },
		Some(Dialog::Share(food)) => rsx! { sharing::Share { food: *food } },
		Some(Dialog::Account) => rsx! { sharing::Account {} },
		Some(Dialog::Profile(field)) => rsx! { you::ProfileField { field } },
	}
}

#[component]
fn WeightLog(date: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let units = tracker.units();
	let today = tracker.today();
	let mut day = use_signal(|| date);
	let latest = tracker
		.data
		.read()
		.as_ref()
		.and_then(|data| data.weight_on(date).or(data.weight_kg()))
		.map_or(String::new(), |kg| units.weight(kg));
	let value = use_signal(|| latest);
	let mut problem = use_signal(|| None::<&'static str>);
	let save = use_callback(move |()| {
		let kg = parse(&value.read()).map(|value| units.weight_from_input(value));
		match kg.filter(|kg| WEIGHT_KG.contains(kg)) {
			Some(kg) => {
				let weight = Weight { date: day(), kg };
				let settings = tracker.settings();
				tracker.write(None, move |store| {
					store.put_weight(weight)?;
					store.refresh_goals(&settings, today)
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
				unit: units.weight_unit(),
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
	let units = tracker.units();
	let amount = use_signal(|| trimmed(entry.amount, 2));
	let unit = use_signal(|| entry.unit);
	let mut time = use_signal(|| entry.time.format("%H:%M").to_string());
	let before = entry.time;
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
						tracker.repeat(&copied);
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
								..saved.clone()
							}
							.eaten_at(typed_time(&time.peek(), before));
							tracker.write(None, move |store| store.put_entries(&[entry], None));
							dialog.set(None);
						}
					},
					"Save"
				}
			},
			AmountFields { food: entry.food.clone(), amount, unit }
			{energy_line(&entry.food, changed.unwrap_or(0.0), unit(), units)}
			label { class: "food-field",
				span { class: "food-field-label", "Time" }
				input {
					class: "client-input",
					r#type: "time",
					value: "{time}",
					oninput: move |event| time.set(event.value()),
				}
			}
			button {
				class: "link-button",
				r#type: "button",
				onclick: move |_| {
					let mut target = tracker.target;
					target.set(entry.date);
					tracker.open(Screen::Detail(Box::new(opened.clone())));
				},
				"All its nutrients"
			}
		}
	}
}

/// The time in a field, or `before` when it is empty or still says that: the
/// field has no seconds, which keep the order of what was added together.
fn typed_time(text: &str, before: NaiveTime) -> NaiveTime {
	NaiveTime::parse_from_str(text, "%H:%M")
		.ok()
		.filter(|_| text != before.format("%H:%M").to_string())
		.unwrap_or(before)
}

#[component]
fn FoodsMenu(date: NaiveDate) -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut order = tracker.order;
	let entries: Vec<Entry> = tracker.data.read().as_ref().map_or(Vec::new(), |data| {
		let day = if data.date == date {
			&data.day
		} else {
			&data.now
		};
		day.ordered(Order::Time).into_iter().cloned().collect()
	});
	let copied = entries.clone();
	let count = entries.len();
	rsx! {
		Sheet {
			title: "The day's food",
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
				if date != tracker.today() {
					button {
						class: "btn primary",
						r#type: "button",
						onclick: move |_| {
							tracker.repeat_day(&copied);
							dialog.set(None);
						},
						"Copy to today"
					}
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

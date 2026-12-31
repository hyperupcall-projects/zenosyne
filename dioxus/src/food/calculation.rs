//! The daily goal: the three parts it is made of, what each goes by, the ways to
//! work it out, and what every way gives for one day.

use chrono::{Duration, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::food::methods::{
	Body, MIN_LOGGED_DAYS, MIN_WEIGHINGS, Method, Missing, RECORD_DAYS, Workouts,
};
use zenosyne_core::food::profile::Gender;
use zenosyne_core::food::{Day, Settings};
use zenosyne_core::units::Units;

use super::dialogs::Dialog;
use super::energy::{amount, change, count, line, sums};
use super::widgets::{Icon, icon, row};
use super::{Data, Screen, ScreenHead, Tracker, you};
use crate::editor::worker;
use crate::fitness::parts::day_title;

/// The day everything is worked out for.
#[derive(Clone, PartialEq)]
struct Example {
	date: NaiveDate,
	body: Option<Body>,
	day: Day,
}

impl Example {
	/// The budget of the day by other choices than the present ones.
	fn budget(&self, settings: &Settings, method: Method, workouts: Workouts) -> Option<f64> {
		let settings = Settings {
			method,
			workouts,
			..settings.clone()
		};
		let body = self.body?;
		settings.estimate_by(method, body, self.date).ok()?;
		let goals = settings.goals(body, self.date)?;
		Some(goals.kcal_with(self.day.burned_kcal()))
	}
}

#[component]
pub fn Calculation() -> Element {
	let tracker = use_context::<Tracker>();
	let today = tracker.today();
	let mut date = use_signal(|| tracker.shown_day().min(today));
	let example = use_resource(move || {
		// Again after every change to the database.
		let _ = (tracker.reload)();
		let store = tracker.store.read().clone();
		let date = date();
		async move {
			worker(move || {
				Ok(Example {
					date,
					body: store.body(date)?,
					day: store.day(date, None)?,
				})
			})
			.await
		}
	});
	let settings = tracker.settings();
	let units = tracker.units();
	let example = example.read();
	let example = match example.as_ref() {
		None => return rsx! { ScreenHead { title: "Daily goal" } },
		Some(Err(error)) => {
			return rsx! {
				ScreenHead { title: "Daily goal" }
				p { class: "error-text", role: "alert", "{error}" }
			};
		}
		Some(Ok(example)) => example,
	};
	let title = day_title(example.date, today);
	let weight = tracker.data.read().as_ref().and_then(Data::weight_kg);
	let macros = settings.macros;
	rsx! {
		ScreenHead { title: "Daily goal" }
		div { class: "food-body",
			div { class: "food-card",
				p { class: "hint",
					"What you can eat in a day is three parts added together. Every number here is for the day below."
				}
				div { class: "food-day-step",
					button {
						class: "food-round",
						r#type: "button",
						"data-back": "true",
						aria_label: "Day before",
						onclick: move |_| date.with_mut(|date| *date -= Duration::days(1)),
						{icon(Icon::Next, 20)}
					}
					strong { "aria-live": "polite", "{title}" }
					button {
						class: "food-round",
						r#type: "button",
						aria_label: "Day after",
						disabled: example.date >= today,
						onclick: move |_| date.with_mut(|date| *date += Duration::days(1)),
						{icon(Icon::Next, 20)}
					}
				}
				{parts(tracker, example, &settings, units)}
			}
			h3 { class: "food-group", "1. A usual day" }
			p { class: "hint food-aside", "What keeps your weight steady, before your goal and extra workouts." }
			div { class: "food-card food-list",
				{you::me_row(&settings, weight, today, units)}
				if settings.gender == Some(Gender::NonBinary) {
					{row(
						Icon::Sliders,
						"Calorie reference",
						settings.reference.label(),
						move || open(tracker, you::Field::Reference),
					)}
				}
				{row(
					Icon::Run,
					"Activity level",
					settings.activity.label(),
					move || open(tracker, you::Field::Activity),
				)}
			}
			details { class: "food-card food-more",
				summary {
					strong { "Calculation" }
					span { class: "hint", "{settings.method.label()}" }
				}
				div { class: "food-choices", role: "radiogroup", aria_label: "How a usual day is worked out",
					for method in Method::ALL {
						{method_choice(tracker, example, &settings, units, method)}
					}
				}
			}
			h3 { class: "food-group", "2. Your weight goal" }
			p { class: "hint food-aside", "Eating less than you use loses weight, and eating more gains it." }
			div { class: "food-card food-list",
				{row(
					Icon::Flag,
					"Goal",
					settings.goal.label(),
					move || open(tracker, you::Field::Goal),
				)}
				if let Some(rate) = you::rate(&settings, units) {
					{row(Icon::Trends, "Weekly rate", &rate, move || open(tracker, you::Field::Rate))}
				}
				if !settings.hide_weight {
					{row(
						Icon::Target,
						"Target weight",
						&you::target(&settings, weight, units),
						move || open(tracker, you::Field::TargetWeight),
					)}
				}
				{row(
					Icon::Flame,
					"Daily adjustment",
					&change(settings.kcal_adjustment, units),
					move || open(tracker, you::Field::Adjustment),
				)}
			}
			h3 { class: "food-group", "3. Workouts" }
			p { class: "hint food-aside", "What the workouts in Cardio add to your budget." }
			details { class: "food-card food-more",
				summary {
					strong { "What workouts add" }
					span { class: "hint", "{settings.workouts.label()}" }
				}
				div { class: "food-choices", role: "radiogroup", aria_label: "What workouts add",
					for workouts in Workouts::ALL {
						{workouts_choice(tracker, example, &settings, units, workouts)}
					}
				}
			}
			h3 { class: "food-group", "Carbs, fat and protein" }
			div { class: "food-card food-list",
				{row(
					Icon::Dinner,
					"Macros",
					&format!("{}% carbs, {}% fat, {}% protein", macros.carbs, macros.fat, macros.protein),
					move || open(tracker, you::Field::Macros),
				)}
			}
			if settings.is_set_up() && example.body.is_some() {
				details { class: "food-card food-more",
					summary {
						strong { "Compare" }
						span { class: "hint", "The budget by every calculation, {title}" }
					}
					{comparison(example, &settings, units)}
				}
			}
			p { class: "hint food-aside",
				"No method is right for everybody. If your weight does not change as planned after a few weeks, choose another, change your activity level or use the daily adjustment. This is not medical advice."
			}
		}
	}
}

fn open(tracker: Tracker, field: you::Field) {
	let mut dialog = tracker.dialog;
	dialog.set(Some(Dialog::Profile(field)));
}

/// The three parts of the day's budget, as they are chosen now.
fn parts(tracker: Tracker, example: &Example, settings: &Settings, units: Units) -> Element {
	let found = example.body.and_then(|body| {
		Some((
			settings.breakdown(body, example.date)?,
			settings.goals(body, example.date)?,
		))
	});
	let Some((steps, goals)) = found else {
		return rsx! {
			p { "Your weight, height, birthday and gender are needed first." }
			button {
				class: "btn primary",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Setup),
				"Set up"
			}
		};
	};
	let burned = example.day.burned_kcal();
	// The day may have a goal of its own, from other choices.
	let kept = example
		.day
		.goals
		.map(|kept| kept.kcal_with(burned))
		.filter(|kept| (kept - goals.kcal_with(burned)).abs() >= 1.0);
	rsx! {
		table { class: "food-table",
			tbody {
				{line("1. A usual day", &amount(steps.expenditure, units), false)}
				{line(
					&format!("2. {}", settings.goal.label()),
					&change(steps.weight + steps.adjustment, units),
					false,
				)}
				{line("3. Workouts", &change(goals.added(burned), units), false)}
				{line("Budget", &amount(goals.kcal_with(burned), units), true)}
			}
		}
		if let Some(kept) = kept {
			p { class: "hint",
				"This day keeps the {amount(kept, units)} it was given at the time. What you choose here counts from today."
			}
		}
	}
}

/// A way to work out a usual day, what it gives and how.
fn method_choice(
	tracker: Tracker,
	example: &Example,
	settings: &Settings,
	units: Units,
	method: Method,
) -> Element {
	let is_chosen = settings.method == method;
	let found = example
		.body
		.map(|body| settings.estimate_by(method, body, example.date));
	let problem = match found.as_ref() {
		Some(Err(Missing::Adults)) => Some("For adults from 19 years.".to_owned()),
		Some(Err(Missing::Records)) => example.body.map(|body| {
			format!(
				"Needs {MIN_LOGGED_DAYS} days of food and {MIN_WEIGHINGS} weights over 3 weeks, in the {RECORD_DAYS} days before. There are {} and {}.",
				body.records.logged, body.records.weighings
			)
		}),
		Some(Err(Missing::Implausible(kcal))) => Some(format!(
			"Your records lead to {}, which is too far from the equations to use. Some meals may not be logged.",
			amount(*kcal, units)
		)),
		_ => None,
	};
	let is_adults_only = matches!(found, Some(Err(Missing::Adults)));
	let estimate = found.and_then(Result::ok);
	let now = example
		.body
		.and_then(|body| settings.estimate(body, example.date));
	// The 2023 equations stand in for a method that gives nothing yet.
	let note = match (&estimate, &now) {
		(None, _) => is_chosen.then(|| "chosen".to_owned()),
		(Some(_), Some(now)) if now.method == method => Some(
			if is_chosen {
				"in use"
			} else {
				"in use for now"
			}
			.to_owned(),
		),
		(Some(estimate), Some(now)) => Some(change(estimate.kcal() - now.kcal(), units)),
		(Some(_), None) => None,
	};
	rsx! {
		div { key: "{method:?}", class: "food-method", "data-on": is_chosen.to_string(),
			button {
				r#type: "button",
				role: "radio",
				aria_checked: is_chosen.to_string(),
				disabled: is_adults_only,
				onclick: move |_| tracker.save(|settings| settings.method = method),
				span { class: "food-choice-text",
					strong { "{method.label()}" }
					span { class: "hint", "{method.summary()}" }
					if let Some(problem) = problem {
						span { class: "hint food-method-problem",
							"{problem}"
							if is_chosen {
								" Until then, the 2023 equations count."
							}
						}
					}
				}
				{result(
					estimate.as_ref().map(|estimate| amount(estimate.kcal(), units)),
					note,
				)}
			}
			details { class: "food-micros",
				summary { "How it works" }
				p { class: "hint", "{method.explanation()}" }
				if let Some(estimate) = &estimate {
					for sum in sums(estimate, units) {
						p { key: "{sum}", class: "food-sum", "{sum}" }
					}
				}
			}
		}
	}
}

/// A number at the end of a choice, with a note under it.
fn result(value: Option<String>, note: Option<String>) -> Element {
	rsx! {
		span { class: "food-method-value",
			strong { {value.unwrap_or_else(|| "—".to_owned())} }
			if let Some(note) = note {
				span { class: "hint", "{note}" }
			}
		}
	}
}

/// What workouts could add, and what that is on the day.
fn workouts_choice(
	tracker: Tracker,
	example: &Example,
	settings: &Settings,
	units: Units,
	workouts: Workouts,
) -> Element {
	let is_chosen = settings.workouts == workouts;
	let burned = example.day.burned_kcal();
	let with = Settings {
		workouts,
		..settings.clone()
	};
	let goals = example.body.and_then(|body| with.goals(body, example.date));
	let added = goals.map(|goals| change(goals.added(burned), units));
	rsx! {
		div { key: "{workouts:?}", class: "food-method", "data-on": is_chosen.to_string(),
			button {
				r#type: "button",
				role: "radio",
				aria_checked: is_chosen.to_string(),
				onclick: move |_| tracker.save(|settings| settings.workouts = workouts),
				span { class: "food-choice-text",
					strong { "{workouts.label()}" }
					span { class: "hint", "{workouts.summary()}" }
				}
				{result(added, Some(format!("of {} burned", count(burned, units))))}
			}
		}
	}
}

/// The day's budget by every method and with every way to count workouts.
fn comparison(example: &Example, settings: &Settings, units: Units) -> Element {
	rsx! {
		div { class: "food-comparison",
			table { class: "food-table food-compare",
				thead {
					tr {
						th { scope: "col", "Usual day by" }
						th { scope: "col", "All workouts" }
						th { scope: "col", "Only extra" }
						th { scope: "col", "None" }
					}
				}
				tbody {
					for method in Method::ALL {
						tr { key: "{method:?}",
							th { scope: "row", "{method.label()}" }
							for workouts in Workouts::ALL {
								td {
									key: "{workouts:?}",
									"data-on": (settings.method == method && settings.workouts == workouts).to_string(),
									{example.budget(settings, method, workouts)
										.map_or("—".to_owned(), |kcal| count(kcal, units))}
								}
							}
						}
					}
				}
			}
			p { class: "hint",
				"In {units.energy_unit()}, with your weight goal in it. The marked one is in use. When workouts are not all added, your activity level should have them in it: a higher level makes those two columns higher."
			}
		}
	}
}

//! The day's food on the calendar: a line above the day that opens its
//! diary.

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::food::{self, Day, Meal, Store};
use zenosyne_core::units::Units;

use super::Changes;
use super::widgets::{Icon, Ring, icon};
use crate::editor::worker;

/// What a day's line says, or `None` for a day with nothing to say: one
/// without food, unless it is today and there is a goal to follow.
pub(super) fn summary(day: &Day, is_today: bool, units: Units) -> Option<(f64, String, String)> {
	let eaten = day.eaten_kcal();
	let goal = day.goal_kcal();
	if day.entries.is_empty() && !(is_today && goal.is_some()) {
		return None;
	}
	let unit = units.energy_unit();
	let energy = match goal {
		Some(goal) => format!(
			"{} / {} {unit}",
			units.energy_value(eaten),
			units.energy_value(goal)
		),
		None => format!("{} {unit}", units.energy_value(eaten)),
	};
	let meals: Vec<&str> = Meal::ALL
		.into_iter()
		.filter(|meal| day.entries.iter().any(|entry| entry.meal == *meal))
		.map(Meal::label)
		.collect();
	let note = if meals.is_empty() {
		"Nothing logged yet".to_owned()
	} else {
		meals.join(", ")
	};
	let part = goal
		.filter(|goal| *goal > 0.0)
		.map_or(0.0, |goal| eaten / goal);
	Some((part, energy, note))
}

#[component]
pub(crate) fn DayFood(
	config: Signal<Config>,
	date: NaiveDate,
	on_open: EventHandler<NaiveDate>,
) -> Element {
	let changes = try_use_context::<Changes>();
	let settings =
		use_memo(move || config.with(|config| (config.food.clone(), config.appearance.units())));
	let mut line = use_signal(|| None);
	use_resource(use_reactive((&date,), move |(date,)| {
		if let Some(Changes(changes)) = changes {
			let _ = changes();
		}
		let (settings, units) = settings();
		let today = crate::day::today(&config.peek().calendar);
		async move {
			if settings.hide_on_calendar {
				line.set(None);
				return;
			}
			let read = worker(move || {
				let store = Store::open()?;
				let goals = food::store::goals(&settings, &store.weights()?, today);
				let day = store.day(date, goals)?;
				Ok(summary(&day, date == today, units).map(|line| (date, line)))
			})
			.await;
			match read {
				Ok(read) => line.set(read),
				Err(error) => log::warn!("Could not read the day's food: {error}"),
			}
		}
	}));
	// Another day's line is not shown while this one's is read.
	let Some((_, (part, energy, note))) = line().filter(|(read, _)| *read == date) else {
		return rsx! {};
	};
	rsx! {
		button {
			class: "day-food",
			r#type: "button",
			title: "Open the Food Tracker",
			onclick: move |_| on_open.call(date),
			Ring {
				part,
				size: 22,
				stroke: 4,
				color: if part > 1.0 { "var(--danger)" } else { "var(--accent)" },
			}
			strong { "{energy}" }
			span { class: "hint", "{note}" }
			{icon(Icon::Next, 16)}
		}
	}
}

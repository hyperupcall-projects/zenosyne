// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Every nutrient of the day that Home shows, against its reference.
//! After OpenNutriTracker's `features/diary`.

use dioxus::prelude::*;
use zenosyne_core::food::Day;
use zenosyne_core::food::diary::{PanelLine, panel};
use zenosyne_core::food::nutrients::trimmed;

use super::Tracker;
use super::widgets::{Icon, bar, icon, segments};

/// The nutrients beside the macros, for the day or as the week's average.
#[component]
pub fn Nutrients() -> Element {
	let tracker = use_context::<Tracker>();
	let mut open = use_signal(|| false);
	let mut weekly = use_signal(|| false);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let targets = tracker.settings().targets(data.today);
	let days: Vec<&Day> = if weekly() {
		data.week.iter().collect()
	} else {
		vec![&data.day]
	};
	let lines = panel(&days, &targets);
	let partial = lines.iter().any(|line| line.total.partial);
	rsx! {
		div { class: "food-card food-nutrients",
			button {
				class: "food-fold",
				r#type: "button",
				aria_expanded: open().to_string(),
				onclick: move |_| open.toggle(),
				strong { if weekly() { "Average of the last 7 days" } else { "The day's nutrients" } }
				{icon(Icon::Expand, 20)}
			}
			if open() {
				{segments(
					"Nutrients of",
					[(false, "Day"), (true, "Week")],
					Some(weekly()),
					move |choice| weekly.set(choice),
				)}
				for line in &lines {
					{nutrient_line(line)}
				}
				if partial {
					p { class: "hint",
						"≥ marks a nutrient that some of the foods say nothing about, so there was at least this much."
					}
				}
				p { class: "hint",
					"The references are the IOM Dietary Reference Intakes for adults, by age and gender. They're a point of reference, not a target — your own needs may differ."
				}
			}
		}
	}
}

fn nutrient_line(line: &PanelLine) -> Element {
	let nutrient = line.target.nutrient;
	let decimals = |value: f64| if value < 10.0 { 1 } else { 0 };
	let amount = match line.total.value {
		Some(value) => format!(
			"{}{} / {} {}",
			if line.total.partial { "≥" } else { "" },
			trimmed(value, decimals(value)),
			trimmed(line.target.amount, decimals(line.target.amount)),
			nutrient.unit(),
		),
		None => "not stated".into(),
	};
	let part = line.part();
	let color = match (line.target.limit, part) {
		(true, part) if part > 1.0 => "var(--danger)",
		(true, part) if part >= 0.8 => "var(--warning)",
		(false, part) if part < 1.0 => "var(--warning)",
		_ => "var(--success)",
	};
	rsx! {
		div { key: "{nutrient.key()}", class: "food-nutrient",
			span { "{nutrient.label()}" }
			span { class: "food-nutrient-amount",
				if line.target.limit {
					em { if line.is_excess() { "over the limit" } else { "limit" } }
				}
				strong { "{amount}" }
			}
			{bar(part, color)}
		}
	}
}

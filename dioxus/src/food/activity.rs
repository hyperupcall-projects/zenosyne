// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The activities that burn energy, by kind. After OpenNutriTracker's
//! `features/add_activity` and `features/activity_detail`.

use dioxus::prelude::*;
use zenosyne_core::food::activities::{Activity, Kind, search};

use super::dialogs::Dialog;
use super::widgets::{Icon, empty, icon};
use super::{ScreenHead, Tracker};

#[component]
pub fn Activities() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let mut query = use_signal(String::new);
	let found = search(&query.read());
	let row = move |activity: &'static Activity| {
		rsx! {
			button {
				key: "{activity.code}",
				class: "food-card food-entry",
				r#type: "button",
				onclick: move |_| dialog.set(Some(Dialog::Activity(activity))),
				span { class: "food-thumb", "aria-hidden": "true",
					span { class: "food-emoji", "{activity.kind.emoji()}" }
				}
				span { class: "food-entry-text",
					strong { "{activity.name}" }
					span { class: "hint", "{activity.description}" }
				}
				{icon(Icon::Next, 18)}
			}
		}
	};
	rsx! {
		ScreenHead { title: "Activity" }
		div { class: "food-body",
			div { class: "food-search",
				{icon(Icon::Search, 20)}
				input {
					class: "client-input",
					r#type: "search",
					autocomplete: "off",
					placeholder: "Search for an activity",
					aria_label: "Search for an activity",
					value: "{query}",
					oninput: move |event| query.set(event.value()),
				}
			}
			button {
				class: "food-card food-entry",
				r#type: "button",
				onclick: move |_| dialog.set(Some(Dialog::CustomActivity)),
				span { class: "food-thumb", "aria-hidden": "true", {icon(Icon::Flame, 24)} }
				span { class: "food-entry-text",
					strong { "Custom activity" }
					span { class: "hint", "Enter the energy burned yourself" }
				}
				{icon(Icon::Next, 18)}
			}
			for kind in Kind::ALL {
				{
					let mut of_kind = found.iter().filter(|activity| activity.kind == kind).peekable();
					rsx! {
						if of_kind.peek().is_some() {
							section { key: "{kind.label()}", class: "food-section", aria_label: kind.label(),
								h3 { class: "food-group", "{kind.label()}" }
								{of_kind.map(|activity| row(activity))}
							}
						}
					}
				}
			}
			if found.is_empty() {
				{empty("No activity found", "Add it as a custom activity with the energy it burned.")}
			}
		}
	}
}

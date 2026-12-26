// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! A timer for the time between meals. After OpenNutriTracker's
//! `features/fasting`: nothing counts streaks, and it asks before it opens
//! for the first time.

use crate::back::Back;
use chrono::Local;
use dioxus::prelude::*;
use zenosyne_core::clock;
use zenosyne_core::food::Fast;
use zenosyne_core::food::diary::{FAST_HOURS, MAX_FAST_HOURS};

use super::detail::open_page;
use super::home::hours;
use super::widgets::{Icon, NumberField, Ring, icon, parse};
use super::{ScreenHead, Tracker};

const HELP: [(&str, &str); 2] = [
	("BEAT (UK)", "https://www.beateatingdisorders.org.uk/"),
	("NEDA (US)", "https://www.nationaleatingdisorders.org/"),
];

#[component]
pub fn Fasting() -> Element {
	let tracker = use_context::<Tracker>();
	let acknowledged = tracker.config.read().food.fasting_acknowledged;
	let data = tracker.data.read();
	let fast = data.as_ref().and_then(|data| data.fast.clone());
	let past = data.as_ref().map_or(Vec::new(), |data| data.fasts.clone());
	rsx! {
		ScreenHead { title: "Fasting timer" }
		div { class: "food-body",
			if !acknowledged && fast.is_none() {
				Before {}
			} else {
				p { class: "hint", "A simple timer for tracking time between meals. No streaks, no targets, just the clock." }
				if let Some(fast) = fast {
					Running { fast }
				} else {
					Start {}
				}
				if !past.is_empty() {
					h3 { class: "food-group", "Earlier" }
					div { class: "food-card food-list",
						for fast in past {
							{earlier(tracker, &fast)}
						}
					}
				}
			}
		}
	}
}

/// What to read before the first time.
#[component]
fn Before() -> Element {
	let tracker = use_context::<Tracker>();
	rsx! {
		div { class: "food-card food-form",
			strong { "Before you start" }
			p {
				"Tracking fasting time can be helpful for some people and distressing for others, especially anyone with a history of disordered eating. If that's you, please look after yourself first. Support is available from BEAT (UK) and NEDA (US)."
			}
			for (name, url) in HELP {
				button {
					key: "{name}",
					class: "link-button",
					r#type: "button",
					onclick: move |_| open_page(url.to_owned()),
					"{name}"
				}
			}
			div { class: "food-photo-buttons",
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| tracker.back(),
					"Not for me"
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| tracker.save(|settings| settings.fasting_acknowledged = true),
					"I understand, enable timer"
				}
			}
		}
	}
}

#[component]
fn Start() -> Element {
	let tracker = use_context::<Tracker>();
	let mut chosen = use_signal(|| FAST_HOURS[1]);
	let mut custom = use_signal(|| false);
	let typed = use_signal(String::new);
	let length = if custom() {
		parse(&typed.read())
			.filter(|hours| *hours > 0.0 && *hours <= MAX_FAST_HOURS as f64)
			.map(|hours| (hours * 60.0).round() as i64)
	} else {
		Some(chosen() * 60)
	};
	rsx! {
		div { class: "food-card food-form",
			div { class: "food-presets", role: "group", aria_label: "Length",
				for hours in FAST_HOURS {
					button {
						key: "{hours}",
						class: "food-chip",
						r#type: "button",
						aria_pressed: (!custom() && chosen() == hours).to_string(),
						onclick: move |_| {
							custom.set(false);
							chosen.set(hours);
						},
						"{hours} h"
					}
				}
				button {
					class: "food-chip",
					r#type: "button",
					aria_pressed: custom().to_string(),
					onclick: move |_| custom.set(true),
					"Custom"
				}
			}
			if custom() {
				NumberField {
					label: "Length, up to {MAX_FAST_HOURS} hours",
					value: typed,
					unit: "h",
					autofocus: true,
				}
			}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				disabled: length.is_none(),
				onclick: move |_| {
					if let Some(minutes) = length {
						let now = clock::utc_now();
						tracker.write(None, move |store| store.start_fast(minutes, now).map(|_| ()));
					}
				},
				"Start timer"
			}
		}
	}
}

#[component]
fn Running(fast: Fast) -> Element {
	let tracker = use_context::<Tracker>();
	let mut asking = use_signal(|| false);
	let mut tick = use_signal(|| 0u32);
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(1)).await;
			tick += 1;
		}
	});
	let _ = tick();
	let now = clock::utc_now();
	let left = fast.left(now);
	let elapsed = fast.elapsed(now);
	let seconds = elapsed.num_seconds();
	let time = format!(
		"{}:{:02}:{:02}",
		seconds / 3600,
		seconds / 60 % 60,
		seconds % 60
	);
	let since = fast.started_at.with_timezone(&Local).format("%a %H:%M");
	let target = hours(chrono::Duration::minutes(fast.minutes));
	rsx! {
		div { class: "food-card food-form food-timer",
			Ring {
				part: fast.progress(now),
				size: 220,
				stroke: 12,
				label: "{hours(elapsed)} elapsed",
				span { class: "hint", "Elapsed" }
				strong { class: "food-clock", "{time}" }
				span { class: "hint",
					match left {
						Some(left) => format!("{} remaining", hours(left)),
						None => "Session complete".to_owned(),
					}
				}
			}
			p { class: "hint",
				"Target: {target} · since {since}"
			}
			if asking() {
				Back { undo: move |()| asking.set(false) }
				p { "End fast now? This will close the current session." }
				div { class: "food-photo-buttons",
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| asking.set(false),
						"Keep going"
					}
					button {
						class: "btn primary",
						r#type: "button",
						onclick: move |_| {
							let now = clock::utc_now();
							tracker.write(None, move |store| store.end_fast(now));
						},
						"End fast"
					}
				}
			} else {
				button {
					class: "btn food-wide",
					r#type: "button",
					onclick: move |_| {
						// Once complete there is nothing to ask about.
						if left.is_some() {
							asking.set(true);
						} else {
							let now = clock::utc_now();
							tracker.write(None, move |store| store.end_fast(now));
						}
					},
					"End fast"
				}
			}
		}
	}
}

fn earlier(tracker: Tracker, fast: &Fast) -> Element {
	let started = fast.started_at.with_timezone(&Local);
	let length = hours(fast.elapsed(clock::utc_now()));
	let target = fast.minutes / 60;
	let id = fast.id.clone();
	rsx! {
		div { key: "{fast.id}", class: "food-line",
			span { class: "food-row-text",
				strong { "{length}" }
				span { class: "hint", "{started.format(\"%a, %b %-d\")} · of {target} h" }
			}
			button {
				class: "food-round",
				r#type: "button",
				title: "Delete",
				aria_label: "Delete",
				onclick: move |_| {
					let id = id.clone();
					tracker.write(None, move |store| store.delete_fast(&id));
				},
				{icon(Icon::Trash, 18)}
			}
		}
	}
}

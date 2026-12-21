//! The Focus tab: focus sessions, what they block, how they went, and a
//! wave to ride out an urge.

use chrono::Duration;
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format;
use zenosyne_core::screen_time::{FOCUS_LENGTHS, duration_label};

use super::charts::{Column, Columns, StatTile, Unit};
use super::pickers::{Amount, AppChips, AppPicker, Choice, Switch};
use super::{ScreenTime, device};

/// Asks for a fresh report soon, after telling the phone something.
pub(super) fn refresh(state: ScreenTime) {
	let mut report = state.report;
	spawn(async move {
		let seen = device::report_modified();
		tokio::time::sleep(std::time::Duration::from_millis(400)).await;
		device::request_report();
		for _ in 0..20 {
			tokio::time::sleep(std::time::Duration::from_millis(300)).await;
			if device::report_modified() != seen {
				if let Some((_, fresh)) = device::read_report() {
					report.set(Some(fresh));
				}
				return;
			}
		}
	});
}

#[component]
pub fn Focus() -> Element {
	let state = use_context::<ScreenTime>();
	let mut picking = use_signal(|| false);
	let mut picked_day = use_signal(|| Some(6usize));
	let mut now = use_signal(|| zenosyne_core::clock::now().timestamp_millis());
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(1)).await;
			now.set(zenosyne_core::clock::now().timestamp_millis());
		}
	});
	let config = state.config.read();
	let settings = config.screen_time.focus.clone();
	let groups: Vec<(u64, String)> = config
		.screen_time
		.ordered()
		.into_iter()
		.map(|group| (group.id, group.name.clone()))
		.collect();
	let report = state.report.read().clone();
	let today = state.today();
	let session = report
		.as_ref()
		.and_then(|report| report.focus)
		.filter(|session| session.until > now());
	let live = session.map_or(0, |session| (now() - session.started).max(0) as u64);
	let focus_ms = |date| {
		report
			.as_ref()
			.and_then(|report| report.day(date))
			.map_or(0, |day| day.focus.ms)
	};
	let today_ms = focus_ms(today) + live;
	let week: Vec<chrono::NaiveDate> = (0..7)
		.rev()
		.map(|back| today - Duration::days(back))
		.collect();
	let columns: Vec<Column> = week
		.iter()
		.map(|date| Column {
			axis: date.format("%a").to_string(),
			name: date.format("%a %-d %b").to_string(),
			value: focus_ms(*date) + if *date == today { live } else { 0 },
		})
		.collect();
	let week_ms: u64 = columns.iter().map(|column| column.value).sum();
	let sessions: u32 = week
		.iter()
		.filter_map(|date| report.as_ref().and_then(|report| report.day(*date)))
		.map(|day| day.focus.completed)
		.sum();
	let blocked: u32 = week
		.iter()
		.filter_map(|date| report.as_ref().and_then(|report| report.day(*date)))
		.map(|day| day.focus.blocked)
		.sum();
	let streak = report
		.as_ref()
		.map_or(0, |report| report.focus_streak(today));
	let format = config.appearance.time_format;
	rsx! {
		section { class: "settings-section screen-hero", aria_label: "Focus session",
			if let Some(session) = session {
				span { class: "screen-hero-label", "Focusing" }
				span { class: "screen-hero-value",
					"{countdown(session.until - now())}"
				}
				span { class: "hint",
					"Until {until_label(session.until, format)}. Distracting apps stay blocked until then."
				}
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| {
						device::stop_focus();
						refresh(state);
					},
					"End focus"
				}
			} else {
				span { class: "screen-hero-label", "Start a focus session" }
				div { class: "screen-buttons", role: "group", aria_label: "Session length",
					for minutes in FOCUS_LENGTHS {
						button {
							key: "{minutes}",
							class: if minutes == settings.minutes { "btn primary" } else { "btn" },
							r#type: "button",
							disabled: !device::SUPPORTED,
							onclick: move |_| {
								device::start_focus(minutes);
								refresh(state);
							},
							"{zenosyne_core::screen_time::minutes_label(minutes)}"
						}
					}
				}
				if !device::SUPPORTED {
					p { class: "hint", "Focus sessions run on the phone." }
				}
			}
		}
		section { class: "settings-section", aria_label: "Focus stats",
			h3 { class: "settings-heading", "Focus stats" }
			div { class: "screen-stats",
				StatTile { label: "Today", value: duration_label(today_ms) }
				StatTile { label: "Streak", value: format!("{streak} {}", if streak == 1 { "day" } else { "days" }) }
				StatTile { label: "This week", value: duration_label(week_ms), note: format!("{sessions} finished") }
				StatTile { label: "Distractions blocked", value: blocked.to_string(), note: "this week".to_owned() }
			}
			Columns {
				title: "Focus by day",
				columns,
				unit: Unit::Duration,
				selected: picked_day(),
				on_select: move |index| picked_day.set(Some(index)),
			}
		}
		section { class: "settings-section", aria_label: "During focus",
			h3 { class: "settings-heading", "During focus" }
			Choice {
				label: "Session length for the widget",
				value: Some(settings.minutes),
				choices: FOCUS_LENGTHS.to_vec(),
				amount: Amount::Minutes,
				on_change: move |minutes: Option<u16>| state.rules(|settings| settings.focus.minutes = minutes.unwrap_or(25).max(1)),
			}
			Switch {
				label: "Allow only some apps",
				hint: "Blocks every app except the ones chosen, the phone and Zenosyne. Off, it blocks your groups.".to_owned(),
				checked: settings.allowlist,
				on_toggle: move |_| state.rules(|settings| settings.focus.allowlist = !settings.focus.allowlist),
			}
			if settings.allowlist {
				AppChips {
					packages: settings.allowed.clone(),
					on_remove: move |package: String| state.rules(move |settings| settings.focus.allowed.retain(|app| *app != package)),
				}
				button { class: "btn small", r#type: "button", onclick: move |_| picking.set(true), "Choose allowed apps" }
			} else {
				p { class: "hint",
					if settings.groups.is_empty() { "Blocks every group. Pick some to block only those." } else { "Blocks the groups picked." }
				}
				div { class: "screen-chips", role: "group", aria_label: "Groups blocked during focus",
					for (id, name) in groups {
						{
							let on = settings.groups.contains(&id);
							rsx! {
								button {
									key: "{id}",
									class: "screen-toggle-chip",
									r#type: "button",
									aria_pressed: on.to_string(),
									onclick: move |_| state.rules(move |settings| {
										let list = &mut settings.focus.groups;
										if on {
											list.retain(|other| *other != id);
										} else {
											list.push(id);
										}
									}),
									"{name}"
								}
							}
						}
					}
				}
			}
			Switch {
				label: "Silence the phone",
				hint: "Turns on Do Not Disturb for the session.".to_owned(),
				checked: settings.dnd,
				on_toggle: move |_| state.rules(|settings| settings.focus.dnd = !settings.focus.dnd),
			}
		}
		UrgeSurfing {}
		if picking() {
			AppPicker {
				title: "Allowed during focus",
				selected: settings.allowed.clone(),
				on_close: move |_| picking.set(false),
				on_done: move |apps: Vec<String>| {
					picking.set(false);
					state.rules(move |settings| settings.focus.allowed = apps);
				},
			}
		}
	}
}

fn countdown(ms: i64) -> String {
	let seconds = (ms.max(0) + 999) / 1000;
	let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
	if hours > 0 {
		format!("{hours}:{minutes:02}:{seconds:02}")
	} else {
		format!("{minutes}:{seconds:02}")
	}
}

fn until_label(ms: i64, format: time_format::TimeFormat) -> String {
	chrono::DateTime::from_timestamp_millis(ms)
		.map(|at| time_format::clock(at.with_timezone(&chrono::Local), format))
		.unwrap_or_default()
}

/// What to notice as the wave passes, a part of the way each.
const PROMPTS: [&str; 5] = [
	"Notice the urge. Where do you feel it in your body?",
	"Don't fight it. Let it rise, like a wave.",
	"Keep breathing. It is at its strongest now.",
	"Feel it begin to fall away.",
	"Almost there. Let it settle.",
];

/// Practice riding out a craving: breathe with the circle until it passes.
/// The same wave is offered over a blocked app on the phone.
#[component]
fn UrgeSurfing() -> Element {
	let state = use_context::<ScreenTime>();
	let seconds = state.config.read().screen_time.urges.seconds.max(20);
	let mut elapsed = use_signal(|| None::<u16>);
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(1)).await;
			let next = (*elapsed.peek()).map(|value| value + 1);
			if let Some(value) = next {
				elapsed.set(Some(value));
			}
		}
	});
	let running = elapsed().filter(|value| *value < seconds);
	let finished = elapsed().is_some_and(|value| value >= seconds);
	rsx! {
		section { class: "settings-section", aria_label: "Urge surfing",
			h3 { class: "settings-heading", "Urge surfing" }
			p { class: "hint",
				"A craving rises, peaks and passes, like a wave. Breathe with the circle instead of giving in."
			}
			if let Some(value) = running {
				div { class: "screen-urge", aria_live: "polite",
					div { class: "screen-urge-wave", aria_hidden: "true" }
					p { class: "screen-urge-prompt",
						"{PROMPTS[(usize::from(value) * PROMPTS.len() / usize::from(seconds)).min(PROMPTS.len() - 1)]}"
					}
					p { class: "hint", "{countdown(i64::from(seconds - value) * 1000)} left" }
				}
				button { class: "btn", r#type: "button", onclick: move |_| elapsed.set(None), "Stop" }
			} else {
				if finished {
					p { class: "screen-urge-prompt", "You rode it out. The urge has passed its peak." }
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| elapsed.set(Some(0)),
					if finished { "Ride another" } else { "Ride an urge now" }
				}
			}
		}
	}
}

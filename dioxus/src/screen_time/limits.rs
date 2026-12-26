//! The Limits tab: groups of apps and websites, each with one shared daily
//! limit, blocking and a schedule, and whether blocked apps are paused.

use crate::back::Back;
use chrono::{Duration, Local, TimeZone};
use dioxus::prelude::*;
use zenosyne_core::screen_time::report::Shizuku;
use zenosyne_core::screen_time::{
	AppCategory, COLOR_COUNT, Group, ScheduleMode, minutes_label, sites,
};
use zenosyne_core::timetables::WEEKDAYS;

use super::charts::{Level, Meter};
use super::pickers::{Amount, AppChips, AppPicker, Choice, Switch, TimetableChecklist};
use super::{ScreenTime, device};

const LIMITS: [u16; 12] = [5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 240, 360];
const OPENS: [u16; 8] = [1, 2, 3, 5, 10, 15, 20, 30];
const WARNINGS: [u16; 4] = [1, 5, 10, 15];

#[component]
pub fn Limits() -> Element {
	let state = use_context::<ScreenTime>();
	let mut editing = use_signal(|| None::<u64>);
	let config = state.config.read();
	let settings = config.screen_time.clone();
	let report = state.report.read().clone();
	let today = state.today();
	let now = zenosyne_core::clock::now().timestamp_millis();
	let shizuku = report.as_ref().map(|report| report.device.shizuku);
	let suspended = report.as_ref().map_or(0, |report| report.suspended.len());
	let paused_now = format!(
		"{suspended} {} paused now.",
		if suspended == 1 { "app is" } else { "apps are" }
	);
	let day = report
		.as_ref()
		.and_then(|report| report.day(today).cloned())
		.unwrap_or_default();
	rsx! {
		section { class: "settings-section", aria_label: "Groups",
			div { class: "source-heading-row",
				h3 { class: "settings-heading", "Groups" }
				div { class: "spacer" }
				button {
					class: "btn small primary",
					r#type: "button",
					onclick: move |_| {
						let mut id = None;
						state.rules(|settings| id = Some(settings.add_group("New group", zenosyne_core::clock::now().timestamp_millis())));
						editing.set(id);
					},
					"New group"
				}
			}
			p { class: "hint",
				"A group holds apps and websites together, like Instagram, reddit.com and a game, under one daily limit."
			}
			if settings.groups.is_empty() {
				p { class: "empty-note", "No groups yet." }
			}
			ul { class: "screen-ranked",
				for group in settings.ordered() {
					{
						let id = group.id;
						let used = day.group_used(group);
						let limit = group.limit_on(today);
						let blocked = zenosyne_core::screen_time::plan::blocked_here(
							group, &config.calendar.timetables, today, used, now,
						);
						let summary = group.summary(today, |id| {
							config.calendar.timetables.iter().find(|table| table.id == id).map(|table| table.name.clone())
						});
						let members = group.apps.len() + group.sites.len();
						let members = format!("{members} {}", if members == 1 { "item" } else { "items" });
						rsx! {
							li { key: "{id}",
								button {
									class: "screen-ranked-row screen-group-row",
									r#type: "button",
									aria_label: "Edit {group.name}",
									onclick: move |_| editing.set(Some(id)),
									span { class: "screen-ranked-name",
										span { class: "source-swatch", style: "background:var(--screen-group-{group.color});" }
										"{group.name}"
									}
									span { class: "screen-ranked-value",
										"{zenosyne_core::screen_time::duration_label(used.ms)}"
									}
									span { class: "hint screen-group-summary",
										"{members} · {summary}"
									}
									if let Some(minutes) = limit {
										{
											let allowed = u64::from(minutes) * 60_000;
											rsx! { Meter { share: used.ms as f32 / allowed.max(1) as f32, level: Some(Level::of(used.ms, allowed)) } }
										}
									}
									if let Some(reason) = blocked {
										span { class: "screen-status", "{reason.label()}" }
									}
								}
							}
						}
					}
				}
			}
		}
		section { class: "settings-section", aria_label: "Pause blocked apps",
			Switch {
				label: "Pause blocked apps",
				hint: "Blocked apps turn gray on the home screen and will not open, even with Zenosyne closed. Needs the Shizuku app.".to_owned(),
				checked: settings.pause_apps,
				on_toggle: move |_| state.rules(|settings| settings.pause_apps = !settings.pause_apps),
			}
			if settings.pause_apps {
				p { class: "hint",
					match shizuku {
						Some(Shizuku::Ready) => "Shizuku is ready.".to_owned(),
						Some(Shizuku::Denied) => "Allow Zenosyne in Shizuku to pause apps.".to_owned(),
						Some(Shizuku::Stopped) => "Start Shizuku to pause apps.".to_owned(),
						Some(Shizuku::Missing) => "Install Shizuku to pause apps. Until then they are still blocked when opened.".to_owned(),
						None => String::new(),
					}
				}
			}
			if suspended > 0 {
				div { class: "screen-buttons",
					span { class: "hint", "{paused_now}" }
					button { class: "btn small", r#type: "button", onclick: move |_| device::release_paused(), "Unpause all now" }
				}
			}
		}
		if let Some(id) = editing() {
			if settings.group(id).is_some() {
				GroupEditor { id, on_close: move |_| editing.set(None) }
			}
		}
	}
}

/// Milliseconds since the epoch at the start of tomorrow.
fn tomorrow_ms() -> i64 {
	let tomorrow = zenosyne_core::clock::now().date_naive() + Duration::days(1);
	Local
		.from_local_datetime(&tomorrow.and_hms_opt(0, 0, 0).unwrap_or_default())
		.earliest()
		.map_or(0, |at| at.timestamp_millis())
}

/// Everything about one group, saved as it changes.
#[component]
fn GroupEditor(id: u64, on_close: EventHandler<()>) -> Element {
	let state = use_context::<ScreenTime>();
	let mut picking = use_signal(|| false);
	let mut site_input = use_signal(String::new);
	let mut site_error = use_signal(|| None::<String>);
	let mut per_day = use_signal(|| false);
	let mut confirm_delete = use_signal(|| false);
	let Some(group) = state.config.read().screen_time.group(id).cloned() else {
		return rsx! {};
	};
	let change = move |edit: Box<dyn FnOnce(&mut Group)>| {
		state.rules(move |settings| {
			if let Some(group) = settings.group_mut(id) {
				edit(group);
			}
		});
	};
	let now = zenosyne_core::clock::now().timestamp_millis();
	let paused = group.paused_at(now);
	let same = group.same_limit();
	let show_days = per_day() || same.is_none();
	let mut add_site = {
		move || {
			let text = site_input();
			if text.trim().is_empty() {
				return;
			}
			match sites::normalize(&text) {
				Some(site) => {
					change(Box::new(move |group: &mut Group| {
						if !group.sites.contains(&site) {
							group.sites.push(site);
						}
					}));
					site_input.set(String::new());
					site_error.set(None);
				}
				None => {
					site_error.set(Some(format!("“{}” is not a website address.", text.trim())))
				}
			}
		}
	};
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			div {
				class: "modal screen-group-editor",
				role: "dialog",
				aria_modal: "true",
				aria_labelledby: "screen-group-title",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						on_close.call(());
					}
				},
				div { class: "modal-head",
					h2 { id: "screen-group-title", class: "modal-title", "{group.name}" }
					div { class: "spacer" }
					button { class: "modal-close", r#type: "button", title: "Close", onclick: move |_| on_close.call(()), "×" }
				}
				div { class: "modal-body screen-editor-body",
					input {
						class: "client-input",
						aria_label: "Name",
						placeholder: "Name, like Social media",
						value: "{group.name}",
						onchange: {
							move |event: FormEvent| {
								let name = event.value().trim().to_owned();
								if !name.is_empty() {
									change(Box::new(move |group: &mut Group| group.name = name));
								}
							}
						},
					}
					div { class: "item-color-palette", role: "group", aria_label: "Color",
						for color in 0..COLOR_COUNT {
							{
								rsx! {
									button {
										key: "{color}",
										class: "item-color-swatch",
										r#type: "button",
										aria_label: "Color {color + 1}",
										aria_pressed: (group.color == color).to_string(),
										style: "background:var(--screen-group-{color});color:white;",
										onclick: move |_| change(Box::new(move |group: &mut Group| group.color = color)),
										if group.color == color { "✓" }
									}
								}
							}
						}
					}
					Switch {
						label: "On",
						hint: "Off, the group keeps its apps but limits and blocks nothing.".to_owned(),
						checked: group.enabled,
						on_toggle: {
							move |_| change(Box::new(|group: &mut Group| group.enabled = !group.enabled))
						},
					}

					h4 { class: "settings-subheading", "Apps" }
					AppChips {
						packages: group.apps.clone(),
						on_remove: {
							move |package: String| change(Box::new(move |group: &mut Group| group.remove_app(&package)))
						},
					}
					button { class: "btn small", r#type: "button", onclick: move |_| picking.set(true), "Choose apps" }

					h4 { class: "settings-subheading", "Websites" }
					div { class: "screen-chips",
						for site in group.sites.clone() {
							{
								let remove = site.clone();
								rsx! {
									span { key: "{site}", class: "screen-chip",
										span { "{site}" }
										button {
											class: "screen-chip-remove",
											r#type: "button",
											aria_label: "Remove {site}",
											onclick: move |_| {
												let remove = remove.clone();
												change(Box::new(move |group: &mut Group| group.sites.retain(|other| *other != remove)));
											},
											"×"
										}
									}
								}
							}
						}
					}
					form {
						class: "screen-inline-form",
						onsubmit: move |event| {
							event.prevent_default();
							add_site();
						},
						input {
							class: "client-input",
							r#type: "url",
							inputmode: "url",
							autocomplete: "off",
							aria_label: "Website",
							placeholder: "reddit.com or youtube.com/shorts",
							value: "{site_input}",
							oninput: move |event| site_input.set(event.value()),
						}
						button { class: "btn small", r#type: "submit", "Add" }
					}
					if let Some(message) = site_error() {
						p { class: "error-text", "{message}" }
					}
					p { class: "hint", "Works in Chrome, Firefox, Samsung Internet, Edge, Brave, Opera, DuckDuckGo and most other browsers." }

					h4 { class: "settings-subheading", "New apps" }
					p { class: "hint", "Apps installed from now on join the group on their own." }
					div { class: "screen-chips", role: "group", aria_label: "Catch new apps",
						button {
							class: "screen-toggle-chip",
							r#type: "button",
							aria_pressed: group.new_apps.any.to_string(),
							onclick: {
								move |_| change(Box::new(|group: &mut Group| group.new_apps.any = !group.new_apps.any))
							},
							"Any new app"
						}
						if !group.new_apps.any {
							for category in AppCategory::ALL {
								{
									let on = group.new_apps.categories.contains(&category);
									rsx! {
										button {
											key: "{category.id()}",
											class: "screen-toggle-chip",
											r#type: "button",
											aria_pressed: on.to_string(),
											onclick: move |_| change(Box::new(move |group: &mut Group| {
												let list = &mut group.new_apps.categories;
												if let Some(at) = list.iter().position(|other| *other == category) {
													list.remove(at);
												} else {
													list.push(category);
												}
											})),
											"{category.label()}"
										}
									}
								}
							}
						}
					}

					h4 { class: "settings-subheading", "Daily limit" }
					if !show_days {
						Choice {
							label: "Every day",
							value: same.flatten(),
							choices: LIMITS.to_vec(),
							amount: Amount::Minutes,
							none: "No limit".to_owned(),
							on_change: {
								move |minutes: Option<u16>| change(Box::new(move |group: &mut Group| group.limits = [minutes; 7]))
							},
						}
						button { class: "btn small", r#type: "button", onclick: move |_| per_day.set(true), "Different on some days" }
					} else {
						for (day, name) in WEEKDAYS.iter().enumerate() {
							{
								rsx! {
									Choice {
										key: "{day}",
										label: "{name}",
										value: group.limits[day],
										choices: LIMITS.to_vec(),
										amount: Amount::Minutes,
										none: "No limit".to_owned(),
										on_change: move |minutes: Option<u16>| change(Box::new(move |group: &mut Group| group.limits[day] = minutes)),
									}
								}
							}
						}
						button {
							class: "btn small",
							r#type: "button",
							onclick: {
								move |_| {
									per_day.set(false);
									change(Box::new(|group: &mut Group| group.limits = [group.limits[0]; 7]));
								}
							},
							"Same every day"
						}
					}
					if group.has_limit() {
						span { class: "screen-field-label", "Warn before the limit" }
						div { class: "screen-chips", role: "group", aria_label: "Warnings",
							for minutes in WARNINGS {
								{
									let on = group.warnings.contains(&minutes);
									rsx! {
										button {
											key: "{minutes}",
											class: "screen-toggle-chip",
											r#type: "button",
											aria_pressed: on.to_string(),
											onclick: move |_| change(Box::new(move |group: &mut Group| {
												if let Some(at) = group.warnings.iter().position(|other| *other == minutes) {
													group.warnings.remove(at);
												} else {
													group.warnings.push(minutes);
													group.warnings.sort_unstable();
												}
											})),
											"{minutes_label(minutes)}"
										}
									}
								}
							}
						}
						Choice {
							label: "“{zenosyne_core::screen_time::EXTENSION_MINUTES} more minutes” a day",
							value: Some(u16::from(group.extensions)),
							choices: vec![0, 1, 2, 3],
							amount: Amount::Count,
							on_change: {
								move |count: Option<u16>| change(Box::new(move |group: &mut Group| group.extensions = count.unwrap_or(0).min(10) as u8))
							},
						}
					}
					Choice {
						label: "Opens a day",
						value: group.open_limit,
						choices: OPENS.to_vec(),
						amount: Amount::Count,
						none: "No limit".to_owned(),
						on_change: {
							move |opens: Option<u16>| change(Box::new(move |group: &mut Group| group.open_limit = opens))
						},
					}

					h4 { class: "settings-subheading", "Block" }
					Switch {
						label: "Always block",
						checked: group.blocked,
						on_toggle: {
							move |_| change(Box::new(|group: &mut Group| group.blocked = !group.blocked))
						},
					}
					div { class: "screen-buttons", role: "group", aria_label: "Pause",
						if paused {
							span { class: "hint", "Paused." }
							button {
								class: "btn small primary", r#type: "button",
								onclick: move |_| change(Box::new(|group: &mut Group| group.paused_until = None)),
								"Resume"
							}
						} else {
							for (label, minutes) in [("Pause 15 min", 15i64), ("Pause 1 hour", 60)] {
								{
									rsx! {
										button {
											key: "{label}",
											class: "btn small", r#type: "button",
											onclick: move |_| {
												let until = zenosyne_core::clock::now().timestamp_millis() + minutes * 60_000;
												change(Box::new(move |group: &mut Group| group.paused_until = Some(until)));
											},
											"{label}"
										}
									}
								}
							}
							button {
								class: "btn small", r#type: "button",
								onclick: { move |_| {
									let until = tomorrow_ms();
									change(Box::new(move |group: &mut Group| group.paused_until = Some(until)));
								} },
								"Pause until tomorrow"
							}
						}
					}

					h4 { class: "settings-subheading", "Schedule" }
					label { class: "screen-field",
						span { "When" }
						select {
							class: "client-input",
							onchange: {
								move |event: FormEvent| {
									let mode = match event.value().as_str() {
										"during" => ScheduleMode::During,
										"outside" => ScheduleMode::Outside,
										_ => ScheduleMode::Off,
									};
									change(Box::new(move |group: &mut Group| group.schedule.mode = mode));
								}
							},
							for (value, mode) in [("off", ScheduleMode::Off), ("during", ScheduleMode::During), ("outside", ScheduleMode::Outside)] {
								option { key: "{value}", value: "{value}", selected: group.schedule.mode == mode, "{mode.label()}" }
							}
						}
					}
					if group.schedule.mode != ScheduleMode::Off {
						TimetableChecklist {
							selected: group.schedule.timetables.clone(),
							on_change: {
								move |ids: Vec<u64>| change(Box::new(move |group: &mut Group| group.schedule.timetables = ids))
							},
						}
					}
				}
				div { class: "editor-footer",
					if confirm_delete() {
						Back { undo: move |()| confirm_delete.set(false) }
						span { class: "hint", "Delete {group.name}?" }
						button {
							class: "btn danger",
							r#type: "button",
							onclick: move |_| {
								state.rules(|settings| settings.remove_group(id));
								on_close.call(());
							},
							"Delete"
						}
						button { class: "btn", r#type: "button", onclick: move |_| confirm_delete.set(false), "Keep" }
					} else {
						button { class: "btn danger", r#type: "button", onclick: move |_| confirm_delete.set(true), "Delete" }
						div { class: "spacer" }
						button { class: "btn primary", r#type: "button", onclick: move |_| on_close.call(()), "Done" }
					}
				}
			}
		}
		if picking() {
			AppPicker {
				title: "Apps in {group.name}",
				selected: group.apps.clone(),
				on_close: move |_| picking.set(false),
				on_done: {
					move |apps: Vec<String>| {
						picking.set(false);
						change(Box::new(move |group: &mut Group| {
							let removed: Vec<String> = group.apps.iter().filter(|app| !apps.contains(app)).cloned().collect();
							for app in &removed {
								group.remove_app(app);
							}
							for app in &apps {
								group.add_app(app);
							}
						}));
					}
				},
			}
		}
	}
}

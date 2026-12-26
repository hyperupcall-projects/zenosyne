//! The controls screen time's settings are made of: switches, choices, apps
//! with their icons, the app picker, the apps a nudge applies to, and the
//! timetables a rule follows.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::screen_time::Targets;
use zenosyne_core::screen_time::report::Shizuku;

use super::{ScreenTime, device};

/// A labelled on/off switch, saved as soon as it is flipped.
#[component]
pub fn Switch(
	label: String,
	#[props(default)] hint: Option<String>,
	checked: bool,
	on_toggle: EventHandler<()>,
) -> Element {
	rsx! {
		button {
			class: "source-row screen-switch",
			r#type: "button",
			role: "switch",
			aria_checked: checked.to_string(),
			onclick: move |_| on_toggle.call(()),
			span { class: "source-name",
				span { class: "screen-switch-label", "{label}" }
				if let Some(hint) = hint {
					span { class: "hint screen-switch-hint", "{hint}" }
				}
			}
			span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
		}
	}
}

/// How a choice's numbers read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
	Minutes,
	Seconds,
	Count,
}

impl Amount {
	pub fn label(self, value: u16) -> String {
		match self {
			Self::Minutes => zenosyne_core::screen_time::minutes_label(value),
			Self::Seconds if value >= 60 && value.is_multiple_of(60) => {
				format!("{} min", value / 60)
			}
			Self::Seconds => format!("{value} s"),
			Self::Count => value.to_string(),
		}
	}
}

/// A dropdown of amounts, with "none" first when `none` names it. A value
/// saved outside the choices stays offered.
#[component]
pub fn Choice(
	label: String,
	value: Option<u16>,
	choices: Vec<u16>,
	amount: Amount,
	#[props(default)] none: Option<String>,
	on_change: EventHandler<Option<u16>>,
) -> Element {
	let mut options = choices.clone();
	if let Some(value) = value
		&& !options.contains(&value)
	{
		options.push(value);
		options.sort_unstable();
	}
	let current = value.map_or_else(|| "none".to_owned(), |value| value.to_string());
	rsx! {
		label { class: "screen-field",
			span { "{label}" }
			select {
				class: "client-input",
				value: "{current}",
				onchange: move |event: FormEvent| {
					let value = event.value();
					on_change.call(value.parse().ok());
				},
				if let Some(none) = none {
					option { value: "none", selected: value.is_none(), "{none}" }
				}
				for option_value in options {
					option {
						key: "{option_value}",
						value: "{option_value}",
						selected: value == Some(option_value),
						"{amount.label(option_value)}"
					}
				}
			}
		}
	}
}

/// An app's icon, or its initial while the phone has not sent one.
#[component]
pub fn AppIcon(package: String, label: String, #[props(default = 24)] size: u32) -> Element {
	let initial = label
		.chars()
		.next()
		.unwrap_or('?')
		.to_uppercase()
		.to_string();
	match device::icon(&package) {
		Some(uri) => rsx! {
			img { class: "screen-icon", src: "{uri}", width: "{size}", height: "{size}", alt: "" }
		},
		None => rsx! {
			span {
				class: "screen-icon screen-icon-letter",
				style: "width:{size}px;height:{size}px;",
				aria_hidden: "true",
				"{initial}"
			}
		},
	}
}

/// Apps as removable chips.
#[component]
pub fn AppChips(packages: Vec<String>, on_remove: EventHandler<String>) -> Element {
	let state = use_context::<ScreenTime>();
	rsx! {
		div { class: "screen-chips",
			for package in packages {
				{
					let label = state.label(&package);
					let remove = package.clone();
					rsx! {
						span { key: "{package}", class: "screen-chip",
							AppIcon { package: package.clone(), label: label.clone(), size: 18 }
							span { "{label}" }
							button {
								class: "screen-chip-remove",
								r#type: "button",
								aria_label: "Remove {label}",
								onclick: move |_| on_remove.call(remove.clone()),
								"×"
							}
						}
					}
				}
			}
		}
	}
}

/// A dialog listing the phone's apps to tick, with a search.
#[component]
pub fn AppPicker(
	title: String,
	selected: Vec<String>,
	on_done: EventHandler<Vec<String>>,
	on_close: EventHandler<()>,
) -> Element {
	let state = use_context::<ScreenTime>();
	let mut chosen = use_signal(|| selected.clone());
	let mut query = use_signal(String::new);
	let mut system = use_signal(|| false);
	let apps = state
		.report
		.read()
		.as_ref()
		.map(|report| report.apps.clone())
		.unwrap_or_default();
	let needle = query().trim().to_lowercase();
	let shown: Vec<_> = apps
		.into_iter()
		.filter(|app| app.package != zenosyne_core::screen_time::OWN_PACKAGE)
		.filter(|app| system() || !app.system || chosen.read().contains(&app.package))
		.filter(|app| {
			needle.is_empty()
				|| app.label.to_lowercase().contains(&needle)
				|| app.package.contains(&needle)
		})
		.collect();
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close, unsaved: chosen() != selected }
			div {
				class: "modal screen-picker",
				role: "dialog",
				aria_modal: "true",
				aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						on_close.call(());
					}
				},
				div { class: "modal-head",
					h2 { class: "modal-title", "{title}" }
					div { class: "spacer" }
					button { class: "modal-close", r#type: "button", title: "Close", onclick: move |_| on_close.call(()), "×" }
				}
				div { class: "modal-body",
					input {
						class: "client-input",
						r#type: "search",
						placeholder: "Search apps",
						aria_label: "Search apps",
						value: "{query}",
						oninput: move |event| query.set(event.value()),
					}
					Switch { label: "Show system apps", checked: system(), on_toggle: move |_| system.toggle() }
					if shown.is_empty() {
						p { class: "empty-note",
							if state.report.read().is_none() { "The phone has not listed its apps yet." } else { "No apps match." }
						}
					}
					div { class: "screen-picker-list",
						for app in shown {
							{
								let package = app.package.clone();
								let picked = chosen.read().contains(&package);
								rsx! {
									button {
										key: "{app.package}",
										class: "screen-picker-row",
										r#type: "button",
										role: "checkbox",
										aria_checked: picked.to_string(),
										onclick: move |_| {
											let mut list = chosen.write();
											if let Some(at) = list.iter().position(|other| *other == package) {
												list.remove(at);
											} else {
												list.push(package.clone());
											}
										},
										AppIcon { package: app.package.clone(), label: app.label.clone(), size: 28 }
										span { class: "screen-picker-name", "{app.label}" }
										span { class: "screen-check", aria_hidden: "true", if picked { "✓" } }
									}
								}
							}
						}
					}
				}
				div { class: "editor-footer",
					span { class: "hint", "{chosen.read().len()} chosen" }
					div { class: "spacer" }
					button { class: "btn", r#type: "button", onclick: move |_| on_close.call(()), "Cancel" }
					button { class: "btn primary", r#type: "button", onclick: move |_| on_done.call(chosen()), "Done" }
				}
			}
		}
	}
}

/// The apps a nudge applies to: every app, or some groups and apps.
#[component]
pub fn TargetsEditor(
	targets: Targets,
	on_change: EventHandler<Targets>,
	#[props(default = true)] allow_all: bool,
) -> Element {
	let state = use_context::<ScreenTime>();
	let mut picking = use_signal(|| false);
	let config = state.config.read();
	let groups: Vec<(u64, String)> = config
		.screen_time
		.ordered()
		.into_iter()
		.map(|group| (group.id, group.name.clone()))
		.collect();
	let all = targets.all;
	rsx! {
		div { class: "screen-targets",
			if allow_all {
				Switch {
					label: "Every app",
					checked: all,
					on_toggle: {
						let targets = targets.clone();
						move |_| on_change.call(Targets { all: !targets.all, ..targets.clone() })
					},
				}
			}
			if !all {
				if !groups.is_empty() {
					div { class: "screen-chips", role: "group", aria_label: "Groups",
						for (id, name) in groups {
							{
								let on = targets.groups.contains(&id);
								let targets = targets.clone();
								rsx! {
									button {
										key: "{id}",
										class: "screen-toggle-chip",
										r#type: "button",
										aria_pressed: on.to_string(),
										onclick: move |_| {
											let mut next = targets.clone();
											if on {
												next.groups.retain(|other| *other != id);
											} else {
												next.groups.push(id);
											}
											on_change.call(next);
										},
										"{name}"
									}
								}
							}
						}
					}
				}
				AppChips {
					packages: targets.apps.clone(),
					on_remove: {
						let targets = targets.clone();
						move |package: String| {
							let mut next = targets.clone();
							next.apps.retain(|app| *app != package);
							on_change.call(next);
						}
					},
				}
				button { class: "btn small", r#type: "button", onclick: move |_| picking.set(true), "Choose apps" }
			}
		}
		if picking() {
			AppPicker {
				title: "Choose apps",
				selected: targets.apps.clone(),
				on_close: move |_| picking.set(false),
				on_done: {
					let targets = targets.clone();
					move |apps: Vec<String>| {
						picking.set(false);
						on_change.call(Targets { apps, ..targets.clone() });
					}
				},
			}
		}
	}
}

/// Timetables to tick, with a way to make a new one, which is then ticked.
#[component]
pub fn TimetableChecklist(selected: Vec<u64>, on_change: EventHandler<Vec<u64>>) -> Element {
	let state = use_context::<ScreenTime>();
	let mut config = state.config;
	let mut draft = use_signal(|| None::<crate::app::timetables::Draft>);
	let settings = config.read().calendar.clone();
	let format = config.read().appearance.time_format;
	let tables: Vec<(u64, String, String)> = zenosyne_core::timetables::ordered(&settings)
		.into_iter()
		.map(|table| {
			(
				table.id,
				table.name.clone(),
				crate::css_color(table.color.0),
			)
		})
		.collect();
	let before: Vec<u64> = settings.timetables.iter().map(|table| table.id).collect();
	rsx! {
		div { class: "screen-timetables",
			if tables.is_empty() {
				p { class: "hint", "No timetables yet. A timetable is a set of hours on each weekday, like Work or Evenings." }
			}
			for (id, name, color) in tables {
				{
					let on = selected.contains(&id);
					let selected = selected.clone();
					rsx! {
						button {
							key: "{id}",
							class: "screen-picker-row",
							r#type: "button",
							role: "checkbox",
							aria_checked: on.to_string(),
							onclick: move |_| {
								let mut next = selected.clone();
								if on {
									next.retain(|other| *other != id);
								} else {
									next.push(id);
								}
								on_change.call(next);
							},
							span { class: "source-swatch", style: "background:{color};" }
							span { class: "screen-picker-name", "{name}" }
							span { class: "screen-check", aria_hidden: "true", if on { "✓" } }
						}
					}
				}
			}
			button {
				class: "btn small",
				r#type: "button",
				onclick: {
					let others = settings.timetables.clone();
					move |_| draft.set(Some(crate::app::timetables::Draft::new_table(&others)))
				},
				"New timetable"
			}
		}
		if draft.read().is_some() {
			crate::app::timetables::Editor {
				draft,
				format,
				on_done: {
					let selected = selected.clone();
					let before = before.clone();
					move |result: Result<zenosyne_core::config::Config, String>| {
						match result {
							Ok(saved) => {
								let added: Vec<u64> = saved
									.calendar
									.timetables
									.iter()
									.map(|table| table.id)
									.filter(|id| !before.contains(id))
									.collect();
								config.set(saved);
								draft.set(None);
								if !added.is_empty() {
									let mut next = selected.clone();
									next.extend(added);
									on_change.call(next);
								}
							}
							Err(message) => {
								let mut error = state.error;
								error.set(Some(message));
							}
						}
					}
				},
			}
		}
	}
}

/// Grayscale needs a permission only adb or Shizuku can grant.
#[component]
pub fn GrayscaleAccess(shizuku: Shizuku) -> Element {
	rsx! {
		div { class: "screen-setup-row",
			div { class: "screen-setup-text",
				strong { "Grayscale" }
				if shizuku == Shizuku::Ready {
					span { class: "hint", "Shizuku can grant the permission grayscale needs." }
				} else {
					span { class: "hint",
						"Grayscale needs a permission only a computer or Shizuku can grant. With USB debugging on, run:"
					}
					code { class: "screen-command",
						"adb shell pm grant {zenosyne_core::screen_time::OWN_PACKAGE} android.permission.WRITE_SECURE_SETTINGS"
					}
				}
			}
			if shizuku == Shizuku::Ready {
				button {
					class: "btn small primary",
					r#type: "button",
					onclick: move |_| {
						device::grant_secure_settings();
					},
					"Allow"
				}
			}
		}
	}
}

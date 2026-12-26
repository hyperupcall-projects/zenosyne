//! A Google calendar's row in View → Calendars on the phone: its swatch opens
//! its colors over the rows below, and its name opens a dialog to rename it,
//! change its description and pick its color. The name and description go to
//! Google; the color is Zenosyne's own.

use super::*;
use crate::back::Back;
use crate::editor::worker;
use zenosyne_core::hex::HexColor;

/// The calendar being changed in the dialog. Nothing is saved until Save.
#[derive(Clone, PartialEq)]
struct Draft {
	name: String,
	description: String,
	/// The color in Zenosyne, or `None` for Google's.
	color: Option<zenosyne_core::Color>,
}

/// Keeps `color` as the calendar's in Zenosyne, or Google's with `None`.
fn save_color(id: &str, color: Option<zenosyne_core::Color>) -> Result<(), String> {
	zenosyne_core::config::update(|config| match color {
		Some(color) => {
			config
				.calendar
				.calendar_colors
				.insert(id.to_owned(), HexColor(color));
		}
		None => {
			config.calendar.calendar_colors.remove(id);
		}
	})
	.map(|_| ())
	.map_err(|error| format!("Could not save the calendar color: {error}"))
}

/// The calendar palette as round swatches, the one equal to `current` checked.
#[component]
fn Palette(current: zenosyne_core::Color, on_pick: EventHandler<zenosyne_core::Color>) -> Element {
	rsx! {
		div { class: "item-color-palette", role: "group", aria_label: "Color",
			for (index, shade) in calendar::colors::calendar_palette().into_iter().enumerate() {
				button {
					key: "{index}",
					class: "item-color-swatch",
					r#type: "button",
					aria_label: "Color {index + 1}",
					aria_pressed: shade == current,
					style: "background:{css_color(shade)};color:{css_color(calendar::colors::on_color(shade))};",
					onclick: move |_| on_pick.call(shade),
					if shade == current { "✓" }
				}
			}
		}
	}
}

/// A Google calendar with its swatch, its name and its switch.
#[component]
pub(super) fn Row(
	/// The calendar as Google has it, its own color included.
	source: calendar::Calendar,
	/// The color it is shown in, which may be Zenosyne's.
	shown: zenosyne_core::Color,
	enabled: bool,
	calendars: Vec<calendar::Calendar>,
	error: Signal<Option<String>>,
) -> Element {
	let Session {
		mut config,
		mut revision,
	} = use_context::<Session>();
	let mut coloring = use_signal(|| false);
	let mut draft = use_signal(|| None::<Draft>);
	let mut dialog_error = use_signal(|| None::<String>);
	let mut saving = use_signal(|| false);
	let mut error = error;
	let custom = config
		.read()
		.calendar
		.calendar_colors
		.get(&source.id)
		.map(|color| color.0);
	let id = source.id.clone();
	let settings_url = calendar::settings_url(&id, &calendars);

	let pick = {
		let id = id.clone();
		move |color: Option<zenosyne_core::Color>| {
			coloring.set(false);
			match save_color(&id, color) {
				Ok(()) => {
					config.set(day::load_config());
					error.set(None);
				}
				Err(message) => error.set(Some(message)),
			}
		}
	};
	let toggle = {
		let id = id.clone();
		move |_| match day::set_source_enabled(&calendars, &id, !enabled) {
			Ok(saved) => {
				config.set(saved);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	};
	let open = {
		let source = source.clone();
		move |_| {
			coloring.set(false);
			dialog_error.set(None);
			draft.set(Some(Draft {
				name: source.name.clone(),
				description: source.description.clone(),
				color: custom,
			}));
		}
	};
	let save = {
		let source = source.clone();
		move |_| {
			let Some(current) = draft() else {
				return;
			};
			if saving() {
				return;
			}
			let name = current.name.trim().to_owned();
			let description = current.description.trim().to_owned();
			if source.owned && name.is_empty() {
				dialog_error.set(Some("A calendar needs a name".to_owned()));
				return;
			}
			if current.color != custom {
				match save_color(&source.id, current.color) {
					Ok(()) => config.set(day::load_config()),
					Err(message) => {
						dialog_error.set(Some(message));
						return;
					}
				}
			}
			let renamed = name != source.name || description != source.description;
			if !source.owned || !renamed {
				draft.set(None);
				return;
			}
			let settings = config.read().calendar.clone();
			let id = source.id.clone();
			saving.set(true);
			dialog_error.set(None);
			spawn(async move {
				let result =
					worker(move || calendar::update_calendar(&settings, &id, &name, &description))
						.await;
				saving.set(false);
				match result {
					Ok(()) => {
						draft.set(None);
						// Reads the renamed calendar back from the cache.
						revision += 1;
					}
					Err(message) => dialog_error.set(Some(message)),
				}
			});
		}
	};

	rsx! {
		div { class: "travel-source-row",
			div { class: "color-popover-anchor",
				button {
					class: "source-swatch",
					r#type: "button",
					aria_label: "Color for {source.name}",
					aria_expanded: coloring(),
					style: "background:{css_color(shown)};",
					onclick: move |_| coloring.set(!coloring()),
				}
				if coloring() {
					timetables::ColorPopover { on_close: move |()| coloring.set(false),
						span { class: "color-popover-label", "Calendar color in Zenosyne" }
						Palette {
							current: shown,
							on_pick: {
								let mut pick = pick.clone();
								move |color| pick(Some(color))
							},
						}
						button {
							class: "btn editor-wide",
							r#type: "button",
							disabled: custom.is_none(),
							onclick: {
								let mut pick = pick.clone();
								move |_| pick(None)
							},
							"Reset to default"
						}
					}
				}
			}
			button {
				class: "source-name source-name-button",
				r#type: "button",
				aria_label: "Edit {source.name}",
				onclick: open,
				"{source.name}"
			}
			button {
				class: "source-row source-switch-only",
				role: "switch",
				aria_label: "Show {source.name}",
				aria_checked: enabled.to_string(),
				onclick: toggle,
				span { class: "source-switch", span { class: "source-knob" } }
			}
		}
		if let Some(current) = draft() {
			{
				let current_color = current.color.unwrap_or(source.color);
				let busy = saving();
				rsx! {
					div {
						class: "modal-backdrop timetable-backdrop",
						onclick: move |event| {
							// The View sheet under this one closes on a tap outside it too.
							event.stop_propagation();
							draft.set(None);
						},
						Back {
							undo: move |()| draft.set(None),
							unsaved: current.name != source.name
								|| current.description != source.description
								|| current.color != custom,
						}
						div {
							class: "modal",
							role: "dialog",
							aria_modal: "true",
							aria_label: "Google calendar",
							onclick: move |event| event.stop_propagation(),
							onkeydown: move |event| {
								if event.key() == Key::Escape {
									draft.set(None);
								}
							},
							div { class: "modal-head",
								h2 { class: "modal-title", "Google calendar" }
								div { class: "spacer" }
								button {
									class: "modal-close",
									r#type: "button",
									title: "Close",
									onclick: move |_| draft.set(None),
									"×"
								}
							}
							div { class: "modal-body timetable-editor",
								if source.owned {
									label { class: "editor-field", "Name"
										input {
											class: "client-input",
											aria_label: "Name",
											value: "{current.name}",
											disabled: busy,
											oninput: move |event| {
												if let Some(draft) = draft.write().as_mut() {
													draft.name = event.value();
												}
											},
										}
									}
									label { class: "editor-field", "Description"
										textarea {
											class: "client-input",
											aria_label: "Description",
											placeholder: "Description (optional)",
											rows: 3,
											value: "{current.description}",
											disabled: busy,
											oninput: move |event| {
												if let Some(draft) = draft.write().as_mut() {
													draft.description = event.value();
												}
											},
										}
									}
								} else {
									h3 { class: "calendar-dialog-name", "{source.name}" }
									if !source.description.is_empty() {
										p { class: "calendar-dialog-description", "{source.description}" }
									}
									p { class: "empty-note",
										"Only its owner can rename this calendar or change its description."
									}
								}
								span { class: "color-popover-label", "Color" }
								Palette {
									current: current_color,
									on_pick: move |color| {
										if let Some(draft) = draft.write().as_mut() {
											draft.color = Some(color);
										}
									},
								}
								button {
									class: "btn editor-wide",
									r#type: "button",
									disabled: current.color.is_none() || busy,
									onclick: move |_| {
										if let Some(draft) = draft.write().as_mut() {
											draft.color = None;
										}
									},
									"Reset to default"
								}
								if let Some(message) = dialog_error() {
									p { class: "error-text", role: "alert", "{message}" }
								}
								div { class: "editor-row",
									div { class: "spacer" }
									button {
										class: "btn",
										r#type: "button",
										onclick: {
											let url = settings_url.clone();
											move |_| crate::notes::open_link(url.clone())
										},
										"Open in Google Calendar Settings"
									}
								}
								div { class: "editor-row",
									div { class: "spacer" }
									button {
										class: "btn",
										r#type: "button",
										onclick: move |_| draft.set(None),
										"Cancel"
									}
									button {
										class: "btn primary",
										r#type: "button",
										disabled: busy,
										onclick: save,
										if busy { "Saving…" } else { "Save" }
									}
								}
							}
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use dioxus::dioxus_core::VirtualDom;

	fn calendar(owned: bool) -> calendar::Calendar {
		calendar::Calendar {
			id: "work".to_owned(),
			name: "Work".to_owned(),
			color: zenosyne_core::Color::from_rgb8(0x42, 0x85, 0xF4),
			primary: false,
			selected_by_google: true,
			description: "Day job".to_owned(),
			owned,
		}
	}

	#[component]
	fn Sheet(owned: bool) -> Element {
		let config = use_signal(zenosyne_core::config::Config::default);
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		let error = use_signal(|| None);
		let source = calendar(owned);
		rsx! {
			Row {
				shown: source.color,
				source,
				enabled: true,
				calendars: Vec::new(),
				error,
			}
		}
	}

	#[test]
	fn a_google_calendar_s_name_and_swatch_are_buttons_beside_its_switch() {
		let mut dom = VirtualDom::new_with_props(Sheet, SheetProps { owned: true });
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("aria-label=\"Edit Work\""));
		assert!(html.contains("aria-label=\"Color for Work\""));
		assert!(html.contains("aria-checked=\"true\""));
		// Neither the colors nor the dialog are open yet.
		assert!(!html.contains("Reset to default"));
		assert!(!html.contains("role=\"dialog\""));
	}
}

//! The fields the sheets share, from the calendar and projects to reminders.

use super::*;

const NO_PROJECT_COLOR: &str = "#9a9a9e";

// ---------------------------------------------------------- shared controls

#[component]
pub(crate) fn Field(
	label: String,
	#[props(default)] help: Option<&'static str>,
	children: Element,
) -> Element {
	rsx! {
		div { class: "editor-field",
			div { class: "editor-label",
				"{label}"
				if let Some(help) = help {
					details { class: "editor-reminder-info",
						summary { aria_label: "About {label}", title: help, "ⓘ" }
						p { "{help}" }
					}
				}
			}
			{children}
		}
	}
}

/// The calendar an event goes on, with each one's color beside its name.
/// Android draws a `select`'s list itself, without the colors, so this opens
/// a list of its own.
#[component]
pub(crate) fn CalendarField(
	calendars: Vec<calendar::Calendar>,
	selected: String,
	busy: bool,
	on_pick: EventHandler<String>,
) -> Element {
	let mut open = use_signal(|| false);
	let current = calendars.iter().find(|calendar| calendar.id == selected);
	let name = current.map_or("Choose a calendar", |calendar| &calendar.name);
	let shown = open() && !busy;
	rsx! {
		Field { label: "Calendar",
			div { class: "calendar-choice",
				button {
					class: "client-input calendar-choice-button",
					r#type: "button",
					aria_label: "Calendar: {name}",
					aria_haspopup: "menu",
					aria_expanded: shown.to_string(),
					disabled: busy || calendars.is_empty(),
					onclick: move |_| open.toggle(),
					if let Some(calendar) = current {
						span { class: "day-dot", style: "background: {css_color(calendar.color)};" }
					}
					span { class: "editor-item-name", "{name}" }
					span { class: "calendar-choice-arrow", aria_hidden: "true", {chevron_down_icon()} }
				}
				if shown {
					Back { undo: move |()| open.set(false) }
					div { class: "menu-dismiss", onclick: move |_| open.set(false) }
					div { class: "calendar-choice-menu", role: "menu", aria_label: "Calendars",
						for calendar in calendars.iter().cloned() {
							button {
								key: "{calendar.id}",
								class: "calendar-choice-option",
								r#type: "button",
								role: "menuitemradio",
								aria_checked: (calendar.id == selected).to_string(),
								onclick: move |_| {
									open.set(false);
									on_pick.call(calendar.id.clone());
								},
								span { class: "day-dot", style: "background: {css_color(calendar.color)};" }
								span { class: "editor-item-name", "{calendar.name}" }
							}
						}
					}
				}
			}
		}
	}
}

/// The add/search/remove flow for an item's projects.
#[component]
pub(crate) fn ProjectsField(
	selected: Vec<u64>,
	projects: ProjectsSettings,
	busy: bool,
	on_add: EventHandler<u64>,
	on_remove: EventHandler<u64>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);

	let color = |project: Option<&zenosyne_core::config::Project>| {
		project
			.and_then(|project| project.color())
			.map_or_else(|| NO_PROJECT_COLOR.to_owned(), css_color)
	};
	let needle = query().trim().to_lowercase();
	let available: Vec<_> = projects
		.sorted_paths()
		.into_iter()
		.filter(|(project, _)| !selected.contains(&project.id))
		.map(|(project, path)| (project.id, path, color(Some(project))))
		.filter(|(_, name, _)| name.to_lowercase().contains(&needle))
		.collect();
	let none_message = if projects.items.is_empty() {
		"Create a project in the desktop app first"
	} else if needle.is_empty() {
		"Every project is already added"
	} else {
		"No matching projects"
	};

	rsx! {
		Field { label: "Projects",
			if selected.is_empty() {
				p { class: "empty-note", "No projects" }
			}
			for id in selected.iter().copied() {
				{
					let project = projects.get(id);
					let name = project.map_or_else(|| format!("Removed project ({id})"), |project| projects.project_path(project));
					let dot = color(project);
					rsx! {
						div { key: "{id}", class: "editor-item",
							span { class: "day-dot", style: "background: {dot};" }
							span { class: "editor-item-name", "{name}" }
							button {
								class: "modal-close",
								r#type: "button",
								aria_label: "Remove {name}",
								disabled: busy,
								onclick: move |_| on_remove.call(id),
								"×"
							}
						}
					}
				}
			}
			button {
				class: "btn editor-wide",
				r#type: "button",
				aria_expanded: open().to_string(),
				disabled: busy,
				onclick: move |_| {
					open.toggle();
					query.set(String::new());
				},
				if open() { "Done" } else { "Add project" }
			}
			if open() {
				Back { undo: move |()| open.set(false) }
				input {
					class: "client-input",
					r#type: "search",
					placeholder: "Search projects…",
					value: "{query}",
					oninput: move |event| query.set(event.value()),
					onkeydown: move |event| {
						// It may sit inside a form, such as the add sheet's.
						if event.key() == Key::Enter {
							event.prevent_default();
						}
					},
				}
				if available.is_empty() {
					p { class: "empty-note", "{none_message}" }
				}
				for (id, name, dot) in available {
					button {
						key: "{id}",
						class: "editor-item editor-pick",
						r#type: "button",
						disabled: busy,
						onclick: move |_| {
							query.set(String::new());
							on_add.call(id);
						},
						span { class: "day-dot", style: "background: {dot};" }
						span { class: "editor-item-name", "{name}" }
					}
				}
			}
		}
	}
}

#[component]
pub(crate) fn MultilineInput(
	class: &'static str,
	label: &'static str,
	placeholder: &'static str,
	value: String,
	#[props(default)] disabled: bool,
	#[props(default)] rows: Option<usize>,
	on_input: EventHandler<String>,
	#[props(default)] on_commit: Option<EventHandler<String>>,
) -> Element {
	rsx! {
		textarea {
			class: "client-input {class}",
			aria_label: label,
			placeholder,
			rows: rows.map(|rows| rows.to_string()),
			disabled,
			value,
			oninput: move |event| on_input.call(event.value()),
			onchange: move |event| {
				if let Some(on_commit) = on_commit {
					on_commit.call(event.value());
				}
			},
		}
	}
}

/// Estimates how many visual lines `value` occupies in the compact mobile textarea.
fn description_visual_lines(value: &str) -> usize {
	let mut total = 0usize;
	for line in value.split('\n') {
		let chars = line.chars().count();
		if chars == 0 {
			total += 1;
		} else {
			total += chars.div_ceil(36).max(1);
		}
	}
	total.max(1)
}

/// Auto-expanding description field: 2 to 6 lines high, with an attached
/// "See more" button directly below the textarea when text exceeds 6 lines.
#[component]
pub(crate) fn DescriptionField(
	value: String,
	busy: bool,
	on_input: EventHandler<String>,
	on_commit: EventHandler<String>,
) -> Element {
	let mut popup_open = use_signal(|| false);
	let mut popup_draft = use_signal(String::new);
	let mut popup_opened = use_signal(String::new);
	let lines = description_visual_lines(&value);
	let rows = lines.clamp(2, 6);
	let overflows = lines > 6;
	let value_for_open = value.clone();

	rsx! {
		Field { label: "Description",
			div { class: "editor-description-box", "data-overflows": overflows.to_string(),
				MultilineInput {
					class: "editor-notes",
					label: "Description",
					placeholder: "Add description",
					rows,
					disabled: busy,
					value,
					on_input,
					on_commit,
				}
				if overflows {
					button {
						class: "editor-see-more",
						r#type: "button",
						onclick: move |_| {
							popup_draft.set(value_for_open.clone());
							popup_opened.set(value_for_open.clone());
							popup_open.set(true);
						},
						"See more"
					}
				}
			}
		}
		if popup_open() {
			div {
				class: "modal-backdrop editor-backdrop",
				onclick: move |_| popup_open.set(false),
				Back { undo: move |()| popup_open.set(false), unsaved: popup_draft() != popup_opened() }
				div {
					class: "modal editor-description-modal",
					role: "dialog",
					aria_label: "Description",
					onclick: move |e| e.stop_propagation(),
					div { class: "modal-head",
						h2 { class: "modal-title", "Description" }
						button {
							class: "modal-close",
							r#type: "button",
							title: "Close",
							onclick: move |_| popup_open.set(false),
							"×"
						}
					}
					div { class: "modal-body",
						MultilineInput {
							class: "editor-description-full",
							label: "Description",
							placeholder: "Add description",
							disabled: busy,
							value: popup_draft(),
							on_input: move |value| popup_draft.set(value),
						}
					}
					div { class: "editor-footer",
						div { class: "editor-row",
							button {
								class: "btn editor-grow",
								r#type: "button",
								onclick: move |_| popup_open.set(false),
								"Cancel"
							}
							button {
								class: "btn primary editor-grow",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									let saved = popup_draft();
									popup_open.set(false);
									on_input.call(saved.clone());
									on_commit.call(saved);
								},
								"Save description"
							}
						}
					}
				}
			}
		}
	}
}

/// Adds a typed label, unless it is blank or already there.
pub(crate) fn add_label(labels: &mut Vec<String>, label: &str) {
	let label = label.trim().trim_start_matches('#');
	if !label.is_empty()
		&& !labels
			.iter()
			.any(|existing| existing.eq_ignore_ascii_case(label))
	{
		labels.push(label.to_owned());
	}
}

/// The habit an event counts towards. `none` names the choice of no habit,
/// where there is one.
#[component]
pub(crate) fn HabitField(
	current: Option<String>,
	none: Option<&'static str>,
	busy: bool,
	on_pick: EventHandler<Option<Habit>>,
) -> Element {
	let habits: Vec<Habit> = crate::notes::use_habits().map_or_else(Vec::new, |library| {
		library
			.read()
			.habits
			.iter()
			// The one chosen stays listed even when it is not offered anymore.
			.filter(|habit| {
				current.as_ref() == Some(&habit.id)
					|| (!habit.archived && habit.kind != zenosyne_core::habits::Kind::No)
			})
			.cloned()
			.collect()
	});
	let choices = habits.clone();
	rsx! {
		Field { label: "Habit",
			select {
				class: "client-input",
				aria_label: "Habit",
				disabled: busy,
				onchange: move |event: FormEvent| {
					let id = event.value();
					on_pick.call(choices.iter().find(|habit| habit.id == id).cloned());
				},
				if let Some(none) = none {
					option { value: "", selected: current.is_none(), "{none}" }
				}
				for habit in habits {
					option {
						key: "{habit.id}",
						value: "{habit.id}",
						selected: current.as_ref() == Some(&habit.id),
						"{habit.name}"
					}
				}
			}
		}
	}
}

/// Labels with the same add/search/remove flow as Projects, plus a
/// "Create label" button so new labels can always be created.
#[component]
pub(crate) fn LabelsField(
	labels: Vec<String>,
	events: Vec<Event>,
	busy: bool,
	on_add: EventHandler<String>,
	on_remove: EventHandler<String>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);
	let available = calendar::available_labels(&events, &labels, &query());

	rsx! {
		Field { label: "Labels",
			if labels.is_empty() {
				p { class: "empty-note", "No labels" }
			}
			for label in labels {
				{
					let removed = label.clone();
					rsx! {
						div { key: "{label}", class: "editor-item",
							span { class: "editor-item-name", "{label}" }
							button {
								class: "modal-close",
								r#type: "button",
								aria_label: "Remove {label}",
								disabled: busy,
								onclick: move |_| on_remove.call(removed.clone()),
								"×"
							}
						}
					}
				}
			}
			button {
				class: "btn editor-wide",
				r#type: "button",
				aria_expanded: open().to_string(),
				disabled: busy,
				onclick: move |_| {
					open.toggle();
					query.set(String::new());
				},
				if open() { "Done" } else { "Add label" }
			}
			if open() {
				Back { undo: move |()| open.set(false) }
				form {
					onsubmit: move |event| {
						event.prevent_default();
						// It may sit inside another form, such as the add sheet's.
						event.stop_propagation();
						let label = query();
						query.set(String::new());
						on_add.call(label);
					},
					input {
						class: "client-input",
						r#type: "search",
						placeholder: "Search labels…",
						disabled: busy,
						value: "{query}",
						oninput: move |event| query.set(event.value()),
					}
				}
				if available.is_empty() {
					p { class: "empty-note",
						if query().trim().is_empty() {
							"No other labels yet"
						} else {
							"No matching labels"
						}
					}
				}
				for label in available {
					{
						let chosen = label.clone();
						rsx! {
							button {
								key: "{label}",
								class: "editor-item editor-pick",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									query.set(String::new());
									on_add.call(chosen.clone());
								},
								span { class: "editor-item-name", "{label}" }
							}
						}
					}
				}
				button {
					class: "btn editor-wide",
					r#type: "button",
					disabled: busy,
					onclick: move |_| {
						let label = query();
						query.set(String::new());
						on_add.call(label);
					},
					"Create label"
				}
			}
		}
	}
}

/// Where something happens: a saved place, or a Mapbox search for a new one.
#[component]
pub(crate) fn LocationField(
	current: Option<Place>,
	/// Location text from Google that matches no saved place.
	text: String,
	places: PlaceSettings,
	busy: bool,
	on_pick: EventHandler<Option<Place>>,
	on_error: EventHandler<String>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);
	let mut searching = use_signal(|| false);
	let mut results = use_signal(Vec::<Found>::new);
	let mut searched = use_signal(|| false);

	let search_places_settings = places.clone();
	let search = use_callback(move |()| {
		let term = query().trim().to_owned();
		if term.is_empty() || busy || searching() {
			return;
		}
		let Some(key) = search_places_settings.key() else {
			on_error.call("Add a Mapbox access token in Settings first.".to_owned());
			return;
		};
		let proximity = search_places_settings.proximity();
		searching.set(true);
		spawn(async move {
			let result = worker(move || places::search_places(&key, &term, proximity)).await;
			searching.set(false);
			searched.set(true);
			match result {
				Ok(found) => results.set(found),
				Err(message) => {
					results.set(Vec::new());
					on_error.call(message);
				}
			}
		});
	});
	let mut close_picker = move || {
		open.set(false);
		query.set(String::new());
		results.set(Vec::new());
		searched.set(false);
	};

	let needle = query().trim().to_lowercase();
	let saved: Vec<Place> = places
		.sorted()
		.into_iter()
		.filter(|place| {
			place.name.to_lowercase().contains(&needle)
				|| place.address.to_lowercase().contains(&needle)
		})
		.cloned()
		.collect();
	let has_current = current.is_some();

	rsx! {
		Field { label: "Location",
			if let Some(place) = current {
				p { class: "editor-value", "{place.name}" }
				if !place.address.is_empty() && place.address != place.name {
					p { class: "hint", "{place.address}" }
				}
			} else if !text.is_empty() {
				p { class: "editor-value", "{text}" }
			}
			if open() {
				Back { undo: move |()| close_picker() }
				div {
					class: "editor-row",
					input {
						class: "client-input",
						r#type: "search",
						placeholder: "Search for a place",
						enterkeyhint: "search",
						disabled: busy,
						value: "{query}",
						oninput: move |event| query.set(event.value()),
						onkeydown: move |event| {
							if event.key() == Key::Enter {
								event.prevent_default();
								search.call(());
							}
						},
					}
					button {
						class: "btn primary",
						r#type: "button",
						disabled: busy || searching() || query().trim().is_empty(),
						onclick: move |_| search.call(()),
						if searching() { "Searching…" } else { "Search" }
					}
				}
				for found in results() {
					{
						let chosen = found.clone();
						rsx! {
							button {
								key: "{found.place_id}",
								class: "editor-item editor-pick",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									match day::save_found_place(&chosen) {
										Ok(place) => {
											close_picker();
											on_pick.call(Some(place));
										}
										Err(message) => on_error.call(message),
									}
								},
								span { class: "editor-item-name",
									"{found.name}"
									span { class: "hint editor-item-sub", "{found.address}" }
								}
							}
						}
					}
				}
				if searched() && results().is_empty() {
					p { class: "empty-note", "No places found." }
				}
				if !saved.is_empty() {
					span { class: "editor-label", "Saved places" }
				}
				for place in saved {
					{
						let chosen = place.clone();
						rsx! {
							button {
								key: "{place.id}",
								class: "editor-item editor-pick",
								r#type: "button",
								disabled: busy,
								onclick: move |_| {
									close_picker();
									on_pick.call(Some(chosen.clone()));
								},
								span { class: "editor-item-name",
									"{place.name}"
									span { class: "hint editor-item-sub", "{place.address}" }
								}
							}
						}
					}
				}
				button {
					class: "btn editor-wide",
					r#type: "button",
					onclick: move |_| close_picker(),
					"Cancel"
				}
			} else {
				div { class: "editor-row",
					button {
						class: "btn editor-grow",
						r#type: "button",
						disabled: busy,
						onclick: move |_| open.set(true),
						if has_current || !text.is_empty() { "Change" } else { "Add location" }
					}
					if has_current || !text.is_empty() {
						button {
							class: "btn editor-grow",
							r#type: "button",
							disabled: busy,
							onclick: move |_| on_pick.call(None),
							"Clear"
						}
					}
				}
			}
		}
	}
}

/// The default reminder switch followed by additional notification rows.
#[component]
pub(crate) fn NotificationsEditor(
	options: EventOptions,
	busy: bool,
	on_action: EventHandler<OptionAction>,
) -> Element {
	let settings = options.notifications();
	let overrides = settings.additional;
	let can_add = options.can_add_notification();

	rsx! {
		Field { label: "Notifications",
			ReminderDefault {
				label: "Enable default calendar reminder",
				help: zenosyne_core::calendar::event_options::CALENDAR_REMINDER_HELP,
				checked: settings.calendar,
				busy,
				on_toggle: move |enabled| on_action.call(OptionAction::Defaults(enabled)),
			}
			ReminderDefault {
				label: "Enable default category reminder",
				help: zenosyne_core::calendar::event_options::CATEGORY_REMINDER_HELP,
				checked: settings.category,
				busy,
				on_toggle: move |enabled| on_action.call(OptionAction::CategoryDefault(enabled)),
			}
			if !settings.calendar && !settings.category && overrides.is_empty() {
				p { class: "empty-note", "No notifications" }
			}
			for (index, reminder) in overrides.into_iter().enumerate() {
				div { key: "{index}", class: "editor-reminder",
					div { class: "editor-row",
						select {
							class: "client-input",
							aria_label: "Notification method",
							disabled: busy,
							onchange: move |event| {
								let method = if event.value() == "Email" { Method::Email } else { Method::Notification };
								on_action.call(OptionAction::Method(index, method));
							},
							for method in [Method::Notification, Method::Email] {
								option { selected: reminder.method == method, value: "{method}", "{method}" }
							}
						}
						button {
							class: "modal-close",
							r#type: "button",
							aria_label: "Remove notification",
							disabled: busy,
							onclick: move |_| on_action.call(OptionAction::Remove(index)),
							"×"
						}
					}
					div { class: "editor-inline",
						input {
							class: "client-input editor-short",
							r#type: "number",
							inputmode: "numeric",
							min: "0",
							aria_label: "Notification time",
							disabled: busy,
							value: reminder.input.clone().unwrap_or_else(|| (reminder.minutes / reminder.unit.factor()).to_string()),
							oninput: move |event| on_action.call(OptionAction::Minutes(index, event.value())),
						}
						select {
							class: "client-input",
							aria_label: "Notification unit",
							disabled: busy,
							onchange: move |event| {
								let unit = match event.value().as_str() {
									"hours" => Unit::Hours,
									"days" => Unit::Days,
									"weeks" => Unit::Weeks,
									_ => Unit::Minutes,
								};
								on_action.call(OptionAction::Unit(index, unit));
							},
							for unit in [Unit::Minutes, Unit::Hours, Unit::Days, Unit::Weeks] {
								option { selected: reminder.unit == unit, value: "{unit}", "{unit}" }
							}
						}
						"before"
					}
				}
			}
			button {
				class: "btn editor-wide",
				r#type: "button",
				disabled: busy || !can_add,
				onclick: move |_| on_action.call(OptionAction::Add),
				"Add notification"
			}
		}
	}
}

#[component]
pub(super) fn ReminderDefault(
	label: &'static str,
	help: &'static str,
	checked: bool,
	busy: bool,
	on_toggle: EventHandler<bool>,
) -> Element {
	rsx! {
		div { class: "editor-reminder-default",
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: checked.to_string(),
				disabled: busy,
				onclick: move |_| on_toggle.call(!checked),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "{label}" }
			}
			details { class: "editor-reminder-info",
				summary { aria_label: "About {label}", title: help, "ⓘ" }
				p { "{help}" }
			}
		}
	}
}

#[component]
pub(crate) fn PresenceEditor(
	options: EventOptions,
	busy: bool,
	on_action: EventHandler<OptionAction>,
) -> Element {
	// Confidential is only kept, not offered, the same as in the iced app.
	let visibilities: Vec<Visibility> =
		[Visibility::Default, Visibility::Public, Visibility::Private]
			.into_iter()
			.chain(
				(options.visibility == Visibility::Confidential)
					.then_some(Visibility::Confidential),
			)
			.collect();

	rsx! {
		div { class: "editor-presence",
			Field { label: "Availability", help: calendar::event_options::AVAILABILITY_HELP,
				select {
					class: "client-input",
					aria_label: "Availability",
					disabled: busy,
					onchange: move |event| {
						let value = if event.value() == "Free" { Availability::Free } else { Availability::Busy };
						on_action.call(OptionAction::Availability(value));
					},
					for value in [Availability::Busy, Availability::Free] {
						option { selected: options.transparency == value, value: "{value}", "{value}" }
					}
				}
			}
			Field { label: "Visibility", help: calendar::event_options::VISIBILITY_HELP,
				select {
					class: "client-input",
					aria_label: "Visibility",
					disabled: busy,
					onchange: move |event| {
						let chosen = event.value();
						let value = [Visibility::Default, Visibility::Public, Visibility::Private, Visibility::Confidential]
							.into_iter()
							.find(|value| value.to_string() == chosen)
							.unwrap_or_default();
						on_action.call(OptionAction::Visibility(value));
					},
					for value in visibilities {
						option { selected: options.visibility == value, value: "{value}", "{value}" }
					}
				}
			}
		}
	}
}

#[component]
pub(crate) fn ColorField(
	value: String,
	busy: bool,
	on_input: EventHandler<String>,
	on_pick: EventHandler<String>,
) -> Element {
	let selected = calendar::colors::resolve(&value);
	let custom = selected
		.map(|color| zenosyne_core::hex::HexColor(color).to_string())
		.unwrap_or_else(|| "#336699".to_owned());
	rsx! {
		Field { label: "Color",
			div { class: "item-color-palette",
				{calendar::colors::palette().into_iter().map(|color| {
					let id = calendar::colors::event_id(color).unwrap();
					let name = calendar::colors::event_name(id).unwrap_or_default();
					rsx! {
						button {
							key: "{id}", class: "item-color-swatch",
							r#type: "button", disabled: busy, aria_label: "Choose {name}", title: "{name}",
							aria_pressed: selected == Some(color),
							style: "background:{css_color(color)};color:{css_color(on_color(color))};",
							onclick: move |_| on_pick.call(id.to_owned()),
							if selected == Some(color) { "✓" }
						}
					}
				})}
			}
			label { class: "item-color-custom",
				"Custom color"
				input { r#type: "color", disabled: busy, aria_label: "Custom color", value: "{custom}",
					oninput: move |event| on_input.call(event.value()),
					onchange: move |event| on_pick.call(event.value()),
				}
			}
			button { class: "btn editor-wide", r#type: "button", disabled: busy || value.trim().is_empty(),
				onclick: move |_| on_pick.call(String::new()), "Reset to default"
			}
			p { class: "hint", "Custom colors sync to Google Calendar on calendars you own." }
		}
	}
}

//! Settings drafts and theme preference; field edits subscribe only this form.
use super::*;
mod sections;
mod sync_server;
use sections::{CalendarOrder, DistractionHabits, Tasks};
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::config::{Config, FrameSettings, WeekRange};
use zenosyne_core::places::DistanceUnit;
use zenosyne_core::theme::calendar::{Hue, TuneStrength};

#[component]
pub(crate) fn Info(title: String, text: String) -> Element {
	rsx! {
		details { class: "settings-info",
			summary { aria_label: "About {title}", title: "About {title}", "ⓘ" }
			p { "{text}" }
		}
	}
}

#[derive(Clone, Copy)]
struct ThemePreferenceState(Signal<Theme>);

#[component]
pub(super) fn ThemePreference() -> Element {
	let theme = use_context::<ThemePreferenceState>().0;
	let Session { config, .. } = use_context::<Session>();
	let hue = use_memo(move || config.with(|config| config.appearance.hue));
	// Mark the document with the chosen theme. `system` leaves the decision to
	// the CSS `prefers-color-scheme` query, so it follows the OS live.
	use_effect(move || {
		let name = theme().name();
		let hue = hue().id();
		let _ = document::eval(&format!(
			"Object.assign(document.documentElement.dataset, {{ theme: '{name}', hue: '{hue}' }});"
		));
	});
	// Also publish on startup, before a calendar day may be available.
	#[cfg(target_os = "android")]
	use_effect(move || {
		theme();
		spawn(async move {
			let _ = editor::worker(|| {
				widget::publish_theme();
				Ok(())
			})
			.await;
		});
	});

	rsx! {}
}

pub(super) fn provide_theme() {
	let theme = use_signal(Theme::load);
	use_context_provider(|| ThemePreferenceState(theme));
}

#[derive(Clone, Copy)]
struct FullSync {
	running: Signal<bool>,
	error: Signal<Option<String>>,
	start: Callback<()>,
}

pub(super) fn provide_full_sync() {
	let Session { mut revision, .. } = use_context::<Session>();
	let mut running = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	let start = use_callback(move |()| {
		if *running.peek() {
			return;
		}
		running.set(true);
		error.set(None);
		spawn(async move {
			let reset = tokio::task::spawn_blocking(calendar::forget_sync_state)
				.await
				.map_err(|error| error.to_string())
				.and_then(|result| result);
			running.set(false);
			match reset {
				Ok(()) => revision.set(revision() + 1),
				Err(message) => error.set(Some(format!("Could not start a full sync: {message}"))),
			}
		});
	});
	use_context_provider(|| FullSync {
		running,
		error,
		start,
	});
}

#[component]
pub(super) fn SettingsPage() -> Element {
	let Session {
		mut config,
		mut revision,
		..
	} = use_context::<Session>();
	crate::sealed_token::provide_password_changes();
	let SyncState {
		database_sync_status,
		..
	} = use_context::<SyncState>();
	let setup::Finished(mut setup_finished) = use_context::<setup::Finished>();
	let Auth {
		connect_google,
		connecting,
		connect_error,
		signed_in,
	} = use_context::<Auth>();
	let mut settings_id = use_signal(|| config.peek().calendar.client_id.clone());
	let mut settings_secret = use_signal(String::new);
	let mut settings_error = use_signal(|| None::<String>);
	let mut sync_url_input = use_signal(|| config.peek().database_sync.url.clone());
	let mut sync_url_error = use_signal(|| None::<String>);
	let mut sync_url_saved = use_signal(|| false);
	let FullSync {
		running: full_sync_running,
		error: mut full_sync_error,
		start: start_full_sync,
	} = use_context::<FullSync>();
	use_hook(move || full_sync_error.set(None));
	let calendars = try_use_context::<calendar_state::DayData>()
		.map(|data| (data.calendar_sources)())
		.unwrap_or_default();
	let error = settings_error().map(|message| {
		rsx! {
			p { class: "error-text", "{message}" }
		}
	});
	rsx! {
		main { class: "settings-page", aria_label: "Settings",
			h2 { class: "settings-page-title", "Settings" }
			div { class: "settings-body",
				Preferences { config }
				section { class: "settings-section", aria_label: "Reminders",
					reminders::ReminderSection { config }
				}
				if crate::assist::SUPPORTED {
					section { class: "settings-section", aria_label: "Power button",
						crate::assist::PowerButtonSettings { heading: true }
					}
				}
				section {
					class: "settings-section",
					aria_label: "Database sync",
					h3 { class: "settings-heading", "Database sync" }
					div { class: "settings-title",
						label { r#for: "settings-sync-url", "Sync server URL" }
						Info { title: "Sync server URL", text: "The Turso server. Leave blank to disable sync." }
					}
					form {
						class: "client-form settings-form",
						onsubmit: move |event| {
							event.prevent_default();
							sync_url_saved.set(false);
							match zenosyne_core::config::save_database_sync_url(&sync_url_input()) {
								Ok(()) => {
									let saved = day::load_config();
									sync_url_input.set(saved.database_sync.url.clone());
									config.set(saved);
									sync_url_error.set(None);
									sync_url_saved.set(true);
								}
								Err(error) => sync_url_error.set(Some(error.to_string())),
							}
						},
						input {
							id: "settings-sync-url",
							class: "client-input",
							r#type: "url",
							inputmode: "url",
							autocomplete: "off",
							autocapitalize: "off",
							spellcheck: "false",
							placeholder: "https://sync.example.com",
							value: "{sync_url_input}",
							oninput: move |event| {
								sync_url_input.set(event.value());
								sync_url_error.set(None);
								sync_url_saved.set(false);
							},
						}
						if let Some(message) = sync_url_error() {
							p { class: "error-text", "{message}" }
						} else if sync_url_saved() {
							p { class: "hint", "Saved." }
						}
						div { class: "state-actions",
							button {
								class: "btn primary",
								r#type: "submit",
								disabled: sync_url_input().trim() == config().database_sync.url.trim(),
								"Save sync URL"
							}
						}
					}
					if config.read().database_sync.zenosyne_server {
						p { class: "hint", {zenosyne_core::database_sync::TURSO_NOT_USED} }
					} else {
						p { class: "hint", "{database_sync_status}" }
					}
				}
				section { class: "settings-section", aria_label: "Notes",
					notes::NotesSettings { config }
				}
				section {
					class: "settings-section",
					aria_label: "Calendar",
					h3 { class: "settings-heading", "Calendar" }
					h4 { class: "settings-subheading", "Google Calendar" }
					form {
						class: "client-form settings-form",
						onsubmit: move |event| {
							event.prevent_default();
							// An empty secret field keeps the stored secret.
							let secret = if settings_secret().trim().is_empty() {
								config.peek().calendar.client_secret.clone()
							} else {
								settings_secret()
							};
							match day::save_google_client(&settings_id(), &secret) {
								Ok(saved) => {
									config.set(saved);
									settings_error.set(None);
									revision.set(revision() + 1);
								}
								Err(error) => settings_error.set(Some(error)),
							}
						},
						{error}
						label { r#for: "settings-client-id", "Client ID" }
						input {
							id: "settings-client-id",
							class: "client-input",
							r#type: "text",
							autocomplete: "off",
							autocapitalize: "off",
							spellcheck: "false",
							value: "{settings_id}",
							oninput: move |event| settings_id.set(event.value()),
						}
						div { class: "settings-title",
							label { r#for: "settings-client-secret", "Client secret" }
							Info { title: "Client secret", text: "Leave blank to keep the current secret. After changing the client, use Connect Google to sign in again." }
						}
						input {
							id: "settings-client-secret",
							class: "client-input",
							r#type: "password",
							autocomplete: "off",
							autocapitalize: "off",
							spellcheck: "false",
							value: "{settings_secret}",
							oninput: move |event| settings_secret.set(event.value()),
						}
						div { class: "state-actions",
							button { class: "btn primary", r#type: "submit", "Save" }
						}
					}
					CalendarOrder { config, calendars: calendars.clone() }
				}
				Tasks { config, calendars }
				DistractionHabits {}

				section { class: "settings-section", aria_label: "Sleep",
					sleep::SleepSettings { config }
					crate::sleep_alarms::SleepAlarms { config }
				}
				section { class: "settings-section", aria_label: "Travel",
					crate::travel::TravelSettings { config }
				}
				section { class: "settings-section", aria_label: "AI",
					ai_input::ModelSettings { config }
				}
				section { class: "settings-section", aria_label: "Account integrations",
					h3 { class: "settings-heading", "Account integrations" }
					sleep::InfoTitle {
						title: "Google",
						info: "Use your connected Google account for Calendar, Tasks and People. Connect again if Google says the sign-in expired or was revoked.",
						sub: true,
					}
					if !signed_in() {
						p { class: "hint", role: "status", "Not signed in to Google on this device." }
					}
					if let Some(message) = connect_error() {
						p { class: "error-text", role: "alert", "{message}" }
					}
					div { class: "state-actions",
						button {
							class: "btn",
							r#type: "button",
							disabled: connecting(),
							onclick: move |_| connect_google.call(config.peek().calendar.clone()),
							if connecting() {
								"Waiting for Google…"
							} else {
								"Connect Google"
							}
						}
					}
				}
				section { class: "settings-section", aria_label: "Application",
					h3 { class: "settings-heading", "Application" }
					div { class: "state-actions",
						button {
							class: "btn",
							r#type: "button",
							disabled: full_sync_running(),
							onclick: move |_| start_full_sync.call(()),
							if full_sync_running() {
								"Starting full sync…"
							} else {
								"Full sync"
							}
						}
						button {
							class: "btn",
							r#type: "button",
							onclick: move |_| {
								setup::Progress::restart();
								setup_finished.set(false);
							},
							"Run setup"
						}
					}
					if let Some(message) = full_sync_error() {
						p { class: "error-text", role: "alert", "{message}" }
					}
					crate::sealed_token::EncryptionPasswordField { config }
					sync_server::SyncServer { config }
				}
			}
		}
	}
}

/// Each change edits the current database value, preserving other settings,
/// including desktop fields that the mobile Config does not contain.
#[derive(Clone, Copy)]
enum PreferenceChange {
	TimeFormat(TimeFormat),
	FirstDay(FirstDayOfWeek),
	WeekRange(WeekRange),
	DayEnd(u32),
	DistanceUnit(DistanceUnit),
	Hue(Hue),
	ColorTuning(Option<TuneStrength>),
	BorderWidth(f32),
}

impl PreferenceChange {
	fn save(self, path: &std::path::Path) -> Result<Config, String> {
		zenosyne_core::settings::update(path, |config: &mut Config| {
			match self {
				Self::TimeFormat(value) => config.appearance.time_format = value,
				Self::FirstDay(value) => {
					config.calendar.first_day_of_week = value;
				}
				Self::WeekRange(value) => config.calendar.set_week_range(value),
				Self::DayEnd(value) => {
					config.calendar.day_end_hour = value.min(CalendarSettings::MAX_DAY_END_HOUR);
				}
				Self::DistanceUnit(value) => {
					config.appearance.distance_unit = value;
				}
				Self::Hue(value) => config.appearance.hue = value,
				Self::ColorTuning(value) => config.appearance.set_calendar_tuning(value),
				Self::BorderWidth(value) => {
					config.views.border_width = FrameSettings::clamp_border_width(value)
				}
			}
			config.clone()
		})
		.map_err(|error| format!("Could not save preferences: {error}"))
	}
}

#[component]
fn Preferences(mut config: Signal<Config>) -> Element {
	let mut error = use_signal(|| None::<String>);
	let ThemePreferenceState(mut theme) = use_context::<ThemePreferenceState>();
	let save = use_callback(move |change: PreferenceChange| {
		let result = zenosyne_core::task_db::path()
			.ok_or_else(|| "Cannot locate the settings database".to_owned())
			.and_then(|path| change.save(&path));
		match result {
			Ok(saved) => {
				config.set(saved);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	});
	let settings = config.read();
	let time_format = settings.appearance.time_format;
	let day_end = settings.calendar.day_start_hour();
	let tuning = settings.appearance.calendar_tuning();
	let tuning_label = TuneStrength::tuning_label(tuning);
	rsx! {
		section { class: "settings-section", aria_label: "Preferences",
			h3 { class: "settings-heading", "Preferences" }
			{
				preference_choice(
					"settings-time-format",
					"Time format",
					TimeFormat::ALL,
					time_format,
					move |value| save.call(PreferenceChange::TimeFormat(value)),
				)
			}
			{
				preference_choice(
					"settings-first-day",
					"First day of the week",
					FirstDayOfWeek::ALL,
					settings.calendar.first_day_of_week,
					move |value| save.call(PreferenceChange::FirstDay(value)),
				)
			}
			{
				preference_choice(
					"settings-week-range",
					"Days in week view",
					WeekRange::ALL,
					settings.calendar.week_range(),
					move |value| save.call(PreferenceChange::WeekRange(value)),
				)
			}
			div { class: "settings-field",
				label { r#for: "settings-day-end", "End of day" }
				select {
					id: "settings-day-end",
					class: "client-input",
					value: "{day_end}",
					onchange: move |event: FormEvent| {
						if let Ok(hour) = event.value().parse::<u32>() {
							save.call(PreferenceChange::DayEnd(hour));
						}
					},
					for hour in 0..=CalendarSettings::MAX_DAY_END_HOUR {
						option {
							key: "{hour}",
							value: "{hour}",
							selected: hour == day_end,
							if hour == 0 {
								"Midnight"
							} else {
								"{time_format::hour(hour, time_format)}"
							}
						}
					}
				}
			}
			{
				preference_choice(
					"settings-distance-unit",
					"Distance unit",
					DistanceUnit::ALL,
					settings.appearance.distance_unit,
					move |value| save.call(PreferenceChange::DistanceUnit(value)),
				)
			}
			fieldset { class: "settings-theme",
				legend { "Theme" }
				div { class: "settings-field",
					label { r#for: "settings-theme", "Mode" }
					select {
						id: "settings-theme",
						class: "client-input",
						value: theme().name(),
						onchange: move |event: FormEvent| {
							let chosen = Theme::parse(&event.value());
							theme.set(chosen);
							chosen.save();
						},
						for choice in Theme::ALL {
							option {
								key: "{choice.name()}",
									value: choice.name(),
								selected: choice == theme(),
								"{choice.label()}"
							}
						}
					}
				}
				{
					preference_choice(
						"settings-theme-hue",
						"Hue",
						Hue::ALL,
						settings.appearance.hue,
						move |value| save.call(PreferenceChange::Hue(value)),
					)
				}
				div { class: "settings-field settings-color-tuning",
					label { r#for: "settings-color-tuning", "Color tuning" }
					div { class: "settings-color-tuning-control",
						output { "aria-hidden": "true", "{tuning_label}" }
						input {
							id: "settings-color-tuning",
							r#type: "range",
							min: "0",
							max: "{TuneStrength::TUNING_MAX}",
							step: "1",
							value: "{TuneStrength::tuning_position(tuning)}",
							aria_valuetext: "{tuning_label}",
							onchange: move |event: FormEvent| {
								if let Ok(position) = event.value().parse::<u8>() {
									save.call(PreferenceChange::ColorTuning(TuneStrength::tuning_at(position)));
								}
							},
						}
					}
				}
			}
			h4 { class: "settings-subheading", "Borders" }
			BorderDepth { config, save }
			if let Some(message) = error() {
				p { class: "error-text", role: "alert", "{message}" }
			}
		}
	}
}

#[component]
fn BorderDepth(config: Signal<Config>, save: Callback<PreferenceChange>) -> Element {
	let mut draft = use_signal(|| None::<String>);
	let depth = config.with(|config| config.views.border_width());
	let max = FrameSettings::MAX_BORDER_WIDTH;
	let shown = draft().unwrap_or_else(|| format!("{depth:.0}"));
	let set_depth = move |value: f32| {
		let depth = config.peek().views.border_width();
		let value = FrameSettings::clamp_border_width(value);
		if value != depth {
			save.call(PreferenceChange::BorderWidth(value));
		}
	};
	let step = move |delta: f32| {
		let mut draft = draft;
		draft.set(None);
		let depth = config.peek().views.border_width();
		set_depth(depth + delta);
	};
	rsx! {
		form {
			class: "settings-field",
			onsubmit: move |event| {
				event.prevent_default();
				if let Some(value) = draft.write().take().as_deref().and_then(border_depth_input) {
					set_depth(value);
				}
			},
			label { r#for: "settings-border-depth", "Border depth" }
			div { class: "settings-stepper",
				button {
					r#type: "button", aria_label: "Decrease border depth", disabled: depth <= 0.0,
					onclick: move |_| step(-1.0), "−"
				}
				input {
					id: "settings-border-depth", class: "client-input",
					r#type: "text", inputmode: "numeric", autocomplete: "off", enterkeyhint: "done",
					role: "spinbutton", aria_valuemin: "0", aria_valuemax: "{max}", aria_valuenow: "{depth}",
					value: shown,
					oninput: move |event| {
						let text = event.value();
						let value = border_depth_input(&text);
						draft.set(Some(text));
						if let Some(value) = value.filter(|&value| value <= max) {
							set_depth(value);
						}
					},
					onblur: move |_| draft.set(None),
					onkeydown: move |event| match event.key() {
						Key::ArrowDown | Key::ArrowUp => {
							event.prevent_default();
							step(if event.key() == Key::ArrowDown { -1.0 } else { 1.0 });
						}
						Key::Escape => draft.set(None),
						_ => {}
					},
				}
				button {
					r#type: "button", aria_label: "Increase border depth", disabled: depth >= max,
					onclick: move |_| step(1.0), "+"
				}
			}
		}
	}
}

fn border_depth_input(text: &str) -> Option<f32> {
	if !text.bytes().all(|byte| byte.is_ascii_digit()) {
		return None;
	}
	text.parse::<f32>().ok().filter(|value| value.is_finite())
}

/// Use the shared types' labels and ordering, exactly as the desktop picker does.
fn preference_choice<T: Copy + std::fmt::Display + 'static>(
	id: &'static str,
	label: &'static str,
	options: impl IntoIterator<Item = T>,
	selected: T,
	mut on_select: impl FnMut(T) + 'static,
) -> Element {
	let options: Vec<T> = options.into_iter().collect();
	let choices = options.clone();
	let selected = selected.to_string();
	rsx! {
		div { class: "settings-field",
			label { r#for: id, "{label}" }
			select {
				id,
				class: "client-input",
				value: selected.clone(),
				onchange: move |event: FormEvent| {
					if let Some(choice) = choices
						.iter()
						.find(|choice| choice.to_string() == event.value())
					{
						on_select(*choice);
					}
				},
				for choice in options {
					option {
						key: "{choice}",
						value: "{choice}",
						selected: choice.to_string() == selected,
						"{choice}"
					}
				}
			}
		}
	}
}

#[component]
pub(super) fn SettingsProvider(children: Element) -> Element {
	provide_theme();
	provide_full_sync();
	ai_input::provide_model_settings(use_context::<Session>().config);
	children
}

#[cfg(test)]
mod tests {
	use super::*;

	#[derive(Clone)]
	struct Preview {
		config: Config,
		signed_in: bool,
		connect_error: Option<String>,
	}

	fn preview(initial: Config) -> Element {
		preview_with(Preview {
			config: initial,
			signed_in: false,
			connect_error: None,
		})
	}

	fn preview_with(props: Preview) -> Element {
		let Preview {
			config: initial,
			signed_in,
			connect_error,
		} = props;
		let config = use_signal(move || initial);
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		ai_input::provide_model_settings(config);
		let navigation = navigation::use_navigation(config);
		use_context_provider(|| navigation);
		let mut page = navigation.page;
		use_hook(move || page.set(Page::Settings));
		let panels = navigation::use_panels();
		use_context_provider(|| panels);
		let sync = polling::use_sync_state();
		use_context_provider(|| sync);
		let finished = use_signal(|| true);
		use_context_provider(|| setup::Finished(finished));
		use_context_provider(notes::NotesStore::new);
		let theme = use_signal(|| Theme::System);
		use_context_provider(|| ThemePreferenceState(theme));
		provide_full_sync();
		let connecting = use_signal(|| false);
		let connect_error = use_signal(move || connect_error);
		let signed_in = use_signal(move || signed_in);
		let connect_google = use_callback(|_: CalendarSettings| {});
		use_context_provider(|| Auth {
			connecting,
			connect_error,
			signed_in,
			connect_google,
		});
		rsx! { AppFrame { navigation::Topbar {} calendar_view::PageContent {} } }
	}

	fn render(config: Config) -> String {
		let mut dom = VirtualDom::new_with_props(preview, config);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn the_sync_server_switch_is_the_last_setting_and_starts_off() {
		let html = render(Config::default());
		let (_, last) = html.rsplit_once("<form").unwrap();
		assert!(last.contains("Use the Zenosyne sync server"));
		assert!(!last.contains("settings-sync-server-url"));

		let mut config = Config::default();
		config.database_sync.zenosyne_server = true;
		config.database_sync.zenosyne_server_url = "https://sync.example.com".into();
		let html = render(config);
		let (rest, last) = html.rsplit_once("<form").unwrap();
		assert!(last.contains("value=\"https://sync.example.com\""));
		// The other server's section says why its address does nothing.
		assert!(rest.contains(zenosyne_core::database_sync::TURSO_NOT_USED));
	}

	fn account_section(html: &str) -> &str {
		html.split_once("aria-label=\"Account integrations\"")
			.unwrap()
			.1
			.split_once("</section>")
			.unwrap()
			.0
	}

	#[test]
	fn google_connect_is_offered_whether_or_not_a_sign_in_is_saved() {
		let revoked = "Google sign-in failed: Token has been expired or revoked.";
		for (signed_in, connect_error) in [(false, None), (true, Some(revoked.to_owned()))] {
			let mut dom = VirtualDom::new_with_props(
				preview_with,
				Preview {
					config: Config::default(),
					signed_in,
					connect_error: connect_error.clone(),
				},
			);
			dom.rebuild_in_place();
			let html = dioxus_ssr::render(&dom);
			let section = account_section(&html);
			assert!(section.contains(">Connect Google</button>"), "{section}");
			assert_eq!(
				section.contains(revoked),
				connect_error.is_some(),
				"{section}"
			);
		}
	}

	fn select<'a>(html: &'a str, id: &str) -> &'a str {
		html.split_once(&format!("id=\"{id}\""))
			.unwrap()
			.1
			.split_once("</select>")
			.unwrap()
			.0
	}

	#[test]
	fn border_depth_updates_the_frame_and_saves_only_this_devices_depth() {
		use dioxus::core::Mutation;
		use dioxus::html::{
			PlatformEventData, SerializedFormData, SerializedHtmlEventConverter,
			SerializedMouseData, set_event_converter,
		};
		use std::{any::Any, path::PathBuf, rc::Rc};
		use zenosyne_core::settings;

		fn frame(path: PathBuf) -> Element {
			let mut config = use_signal(|| settings::load::<Config>(&path, |_| {}).unwrap().value);
			let revision = use_signal(|| 0);
			use_context_provider(|| Session { config, revision });
			let save = use_callback(move |change: PreferenceChange| {
				config.set(change.save(&path).unwrap())
			});
			rsx! { AppFrame { BorderDepth { config, save } } }
		}

		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		settings::update(&path, |config: &mut serde_json::Value| {
			*config = serde_json::json!({"views": {"dock_width": 12.0}});
		})
		.unwrap();
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(frame, path.clone());
		let initial = dom.rebuild_to_vec();
		let html = dioxus_ssr::render(&dom);
		let positions = [
			"Decrease border depth",
			"id=\"settings-border-depth\"",
			"Increase border depth",
		]
		.map(|needle| html.find(needle).unwrap());
		assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
		let listener = |event, index| {
			initial
				.edits
				.iter()
				.filter_map(|edit| match edit {
					Mutation::NewEventListener { name, id } if *name == event => Some(*id),
					_ => None,
				})
				.nth(index)
				.unwrap()
		};
		let dispatch = |dom: &VirtualDom, event, index, data: Box<dyn Any>| {
			let data = Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>;
			dom.runtime().handle_event(
				event,
				dioxus::core::Event::new(data, true),
				listener(event, index),
			);
		};
		dispatch(&dom, "click", 0, Box::new(SerializedMouseData::default()));
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("--app-border-width: 0px"));
		assert!(html.contains("aria-label=\"Decrease border depth\" disabled"));
		dispatch(
			&dom,
			"input",
			0,
			Box::new(SerializedFormData::new("4".into(), Vec::new())),
		);
		dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains("--app-border-width: 4px"));
		dispatch(&dom, "click", 1, Box::new(SerializedMouseData::default()));
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("--app-border-width: 5px"));
		assert!(html.contains("aria-label=\"Increase border depth\" disabled"));
		let key = "views.panel_border_inner_width";
		assert_eq!(
			settings::device_value(&path, key).unwrap(),
			Some(serde_json::json!(5.0))
		);
		assert_eq!(settings::shared_value(&path, key).unwrap(), None);
		assert_eq!(
			settings::device_value(&path, "views.dock_width").unwrap(),
			Some(serde_json::json!(12.0))
		);
		assert_eq!(
			settings::load::<Config>(&path, |_| {})
				.unwrap()
				.value
				.views
				.border_width(),
			5.0
		);
	}

	#[test]
	fn settings_start_with_desktop_preferences_and_grouped_sections() {
		let mut config = Config::default();
		config.appearance.time_format = TimeFormat::TwelveHour;
		let mut dom = VirtualDom::new_with_props(preview, config);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("<main class=\"settings-page\""));
		assert!(!html.contains("modal-backdrop"));
		assert!(!html.contains("role=\"dialog\""));
		assert!(!html.contains("modal-close"));
		assert!(!html.contains("day-header"));
		assert!(!html.contains("class=\"fab\""));
		let section_position = |title| {
			html.find(&format!(
				"<section class=\"settings-section\" aria-label=\"{title}\""
			))
			.unwrap()
		};
		let mut previous = 0;
		for title in [
			"Preferences",
			"Reminders",
			"Database sync",
			"Notes",
			"Calendar",
			"Tasks",
			"Distraction habits",
			"Sleep",
			"Travel",
			"AI",
			"Account integrations",
			"Application",
		] {
			let position = section_position(title);
			assert!(position > previous, "{title} out of order in {html}");
			previous = position;
		}
		let password = html.find("id=\"settings-encryption-password\"").unwrap();
		assert_eq!(
			html.matches("id=\"settings-encryption-password\"").count(),
			1
		);
		assert!(password > previous);
		assert!(password > html.find(">Run setup</button>").unwrap());
		assert!(html[previous..password].contains("<details class=\"settings-info\">"));
		assert!(
			!html.contains("aria-label=\"Calendar view order\""),
			"{html}"
		);
		assert!(!html.contains("aria-label=\"Google Calendar\""), "{html}");
		let calendar_section = &html[section_position("Calendar")..section_position("Tasks")];
		let calendar_positions: Vec<_> = [
			"<h3 class=\"settings-heading\">Calendar</h3>",
			"<h4 class=\"settings-subheading\">Google Calendar</h4>",
			"id=\"settings-client-id\"",
			"<h4 class=\"settings-subheading\">Calendar view order</h4>",
		]
		.into_iter()
		.map(|needle| {
			calendar_section
				.find(needle)
				.unwrap_or_else(|| panic!("missing {needle} in {calendar_section}"))
		})
		.collect();
		assert!(
			calendar_positions.windows(2).all(|pair| pair[0] < pair[1]),
			"{calendar_section}"
		);
		let sleep_section = &html[section_position("Sleep")..section_position("Travel")];
		assert!(
			sleep_section.contains("sleep-schedule")
				&& sleep_section.contains("About Sleep alarms"),
			"{sleep_section}"
		);
		let positions = [
			"About Sleep alarms",
			"About Sleep automations",
			"Add sleep automation for Go to bed",
			"Add sleep automation for Wake up",
		]
		.map(|label| sleep_section.find(label).unwrap());
		assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
		assert!(!sleep_section.contains("class=\"hint\""), "{sleep_section}");
		let travel_section = &html[section_position("Travel")..section_position("AI")];
		for text in [
			"Usual travel method",
			"Open in Maps uses",
			"Home",
			"Search for your home address",
			"Walk",
			"Bike",
			"Car",
			"OpenStreetMap",
			"Google Maps",
		] {
			assert!(
				travel_section.contains(text),
				"{text} missing from {travel_section}"
			);
		}
		assert!(
			!travel_section.contains("Save travel settings"),
			"{travel_section}"
		);
		for (id, count) in [
			("settings-time-format", 3),
			("settings-first-day", 3),
			("settings-week-range", 3),
			("settings-day-end", 6),
			("settings-distance-unit", 2),
			("settings-theme", 6),
			("settings-theme-hue", 7),
		] {
			let menu = select(&html, id);
			assert_eq!(menu.matches("<option").count(), count, "{id}: {menu}");
		}
		if let Ok(directory) = std::env::var("ZENOSYNE_SETTINGS_PREVIEW_DIR") {
			let page = format!(
				"<!doctype html><html><head><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style></head><body>{html}</body></html>",
				style::preview_css()
			);
			std::fs::write(format!("{directory}/settings.html"), page).unwrap();
		}
	}

	#[test]
	fn preference_changes_survive_reopening_and_preserve_other_settings() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		// Fields outside the phone's appearance model must survive its saves.
		zenosyne_core::settings::update(&path, |config: &mut serde_json::Value| {
			*config = serde_json::json!({"appearance": {"theme": "Dark"}, "calendar": {"client_id": "keep-client"}});
		}).unwrap();
		for value in TimeFormat::ALL {
			let saved = PreferenceChange::TimeFormat(value).save(&path).unwrap();
			assert_eq!(saved.appearance.time_format, value);
		}
		for value in FirstDayOfWeek::ALL {
			PreferenceChange::FirstDay(value).save(&path).unwrap();
		}
		for value in WeekRange::ALL {
			PreferenceChange::WeekRange(value).save(&path).unwrap();
		}
		for hour in 0..=CalendarSettings::MAX_DAY_END_HOUR {
			PreferenceChange::DayEnd(hour).save(&path).unwrap();
		}
		for value in DistanceUnit::ALL {
			PreferenceChange::DistanceUnit(value).save(&path).unwrap();
		}
		let defaults = zenosyne_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(defaults.appearance.hue, Hue::Cream);
		assert!(defaults.appearance.tune_colors);
		PreferenceChange::Hue(Hue::Blue).save(&path).unwrap();
		assert_eq!(defaults.appearance.tune_strength, TuneStrength::Medium);
		PreferenceChange::ColorTuning(Some(TuneStrength::Low))
			.save(&path)
			.unwrap();
		PreferenceChange::ColorTuning(None).save(&path).unwrap();
		let saved = zenosyne_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(saved.appearance.time_format, TimeFormat::TwentyFourHour);
		assert_eq!(saved.calendar.first_day_of_week, FirstDayOfWeek::Monday);
		assert_eq!(saved.calendar.week_range(), WeekRange::EightAndYesterday);
		assert_eq!(saved.calendar.day_start_hour(), 5);
		assert_eq!(saved.appearance.distance_unit, DistanceUnit::Miles);
		assert_eq!(saved.appearance.hue, Hue::Blue);
		assert!(!saved.appearance.tune_colors);
		assert_eq!(saved.appearance.tune_strength, TuneStrength::Low);
		assert_eq!(saved.calendar.client_id, "keep-client");
		let all = zenosyne_core::settings::load::<serde_json::Value>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(all["appearance"]["theme"], "Dark");
		let mut dom = VirtualDom::new_with_props(preview, saved);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(select(&html, "settings-time-format").contains("value=\"24 hr\" selected"));
		assert!(select(&html, "settings-day-end").contains("value=\"5\" selected"));
		assert!(select(&html, "settings-distance-unit").contains("value=\"Miles\" selected"));
		assert!(select(&html, "settings-theme-hue").contains("value=\"Blue\" selected"));
	}
}

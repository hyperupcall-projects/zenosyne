//! Settings drafts and theme preference; field edits subscribe only this form.
use super::*;
mod bottom_navigation;
mod sections;
mod sync_server;
mod tilt_menu;
use sections::{CalendarOrder, Tasks};
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::config::{Config, WeekRange};
use zenosyne_core::footer::NAVIGATION_PREFERENCES;
use zenosyne_core::quick_menu::{Choice, Edit};
use zenosyne_core::theme::calendar::{Hue, TuneStrength};
use zenosyne_core::tilt_menu::Edit as TiltEdit;
use zenosyne_core::units::{DistanceUnit, EnergyUnit, SpeedUnit, TemperatureUnit, WeightUnit};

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
		let theme = theme();
		let appearance = config.with(|config| config.appearance.clone());
		spawn(async move {
			let _ = editor::worker(move || {
				crate::opening::publish(theme, &appearance);
				widget::publish_theme(&appearance);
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

#[component]
pub(super) fn SettingsPage() -> Element {
	let Session {
		mut config,
		mut revision,
		..
	} = use_context::<Session>();
	crate::sealed_token::provide_password_changes();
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
			{crate::page_title::view(zenosyne_core::quick_menu::Page::Settings, "Settings")}
			div { class: "settings-body",
				Preferences { config }
				if HAS_PHONE_PREFERENCES {
					PhonePreferences { config }
				}
				NavigationPreferences { config }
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
				section { class: "settings-section", aria_label: "Reminders",
					reminders::ReminderSection { config }
				}
				Tasks { config, calendars }
				section {
					class: "settings-section",
					aria_label: "Database sync",
					h3 { class: "settings-heading", "Database sync" }
					sync_server::SyncServer { config }
				}
				section { class: "settings-section", aria_label: "Notes",
					notes::NotesSettings { config }
				}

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
							onclick: move |_| {
								setup::Progress::restart();
								setup_finished.set(false);
							},
							"Run setup"
						}
					}
					crate::sealed_token::EncryptionPasswordField { config }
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
	WeightUnit(WeightUnit),
	TemperatureUnit(TemperatureUnit),
	EnergyUnit(EnergyUnit),
	SpeedUnit(SpeedUnit),
	Hue(Hue),
	ColorTuning(Option<TuneStrength>),
	Animations(bool),
	InterfaceSounds(bool),
	/// A change to the footer's buttons and their circles.
	BottomNavigation(Edit),
	/// A change to the menu that holding the power button shows.
	PowerMenu(TiltEdit),
}

impl PreferenceChange {
	fn save(self, path: &std::path::Path) -> Result<Config, String> {
		zenosyne_core::settings::update(path, |config: &mut Config| {
			match self {
				Self::TimeFormat(value) => config.appearance.time_format = value,
				Self::Animations(on) => config.appearance.animations = on,
				Self::InterfaceSounds(on) => config.appearance.interface_sounds = on,
				Self::FirstDay(value) => {
					config.calendar.first_day_of_week = value;
				}
				Self::WeekRange(value) => config.calendar.set_week_range(value),
				Self::DayEnd(value) => {
					config.calendar.day_end_hour = value.min(CalendarSettings::MAX_DAY_END_HOUR);
				}
				Self::DistanceUnit(value) => config.appearance.distance_unit = value,
				Self::WeightUnit(value) => config.appearance.weight_unit = value,
				Self::TemperatureUnit(value) => config.appearance.temperature_unit = value,
				Self::EnergyUnit(value) => config.appearance.energy_unit = value,
				Self::SpeedUnit(value) => config.appearance.speed_unit = value,
				Self::Hue(value) => config.appearance.hue = value,
				Self::ColorTuning(value) => config.appearance.set_calendar_tuning(value),
				Self::BottomNavigation(edit) => {
					config.mobile.edit(edit);
				}
				Self::PowerMenu(edit) => config.mobile.power_menu.edit(edit),
			}
			config.clone()
		})
		.map_err(|error| format!("Could not save preferences: {error}"))
	}
}

/// Saves a preference into `config`, and what went wrong the last time.
fn use_preferences(
	mut config: Signal<Config>,
) -> (Callback<PreferenceChange>, Signal<Option<String>>) {
	let mut error = use_signal(|| None::<String>);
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
	(save, error)
}

/// Only Android has anything in them. Tests show them too, to see where they are.
const HAS_PHONE_PREFERENCES: bool = crate::assist::SUPPORTED || cfg!(test);

/// What is only about the phone. The desktop has its own in the same place.
#[component]
fn PhonePreferences(config: Signal<Config>) -> Element {
	rsx! {
		section { class: "settings-section", aria_label: "Phone preferences",
			h3 { class: "settings-heading", "Phone preferences" }
			crate::assist::PowerButtonSettings { heading: true,
				tilt_menu::TiltMenu { config }
			}
		}
	}
}

/// The desktop has the same section, and shares what is chosen in it.
#[component]
fn NavigationPreferences(config: Signal<Config>) -> Element {
	rsx! {
		section { class: "settings-section", aria_label: NAVIGATION_PREFERENCES,
			sleep::InfoTitle {
				title: NAVIGATION_PREFERENCES,
				info: "What the five buttons at the bottom of the screen do. The three wide ones each do one thing. Press a round one, slide toward a circle and let go, or tap it and then a circle. Slide back, or on past the last circle, to pick nothing. Each round button has up to three rungs of up to four circles. Hold a wide button, or slide up from it, to open the boxes over it, of which it can have up to six. Without any, holding it does nothing. Tap any of the five in the drawing to change what it does and what it opens. The two choices at the end are how long a button is held before it opens: Fast opens a round one as it is pressed. Tapping a round one, or sliding from any of them, never waits. A page that nothing here opens is in More instead. All apps opens a drawer with every app, to scroll through or search, and Other apps one with only those that no button, circle or box opens. Only a wide Logs button shows when something is being saved, or has failed. The desktop has the same buttons, and Database sync keeps the two alike.",
			}
			bottom_navigation::BottomNavigation { config }
		}
	}
}

#[component]
fn Preferences(config: Signal<Config>) -> Element {
	let ThemePreferenceState(mut theme) = use_context::<ThemePreferenceState>();
	let (save, error) = use_preferences(config);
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
				div { class: "settings-title",
					label { r#for: "settings-day-end", "End of day" }
					Info { title: "End of day", text: CalendarSettings::DAY_END_INFO }
				}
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
			{
				preference_choice(
					"settings-weight-unit",
					"Weight unit",
					WeightUnit::ALL,
					settings.appearance.weight_unit,
					move |value| save.call(PreferenceChange::WeightUnit(value)),
				)
			}
			{
				preference_choice(
					"settings-temperature-unit",
					"Temperature unit",
					TemperatureUnit::ALL,
					settings.appearance.temperature_unit,
					move |value| save.call(PreferenceChange::TemperatureUnit(value)),
				)
			}
			{
				preference_choice(
					"settings-energy-unit",
					"Energy unit",
					EnergyUnit::ALL,
					settings.appearance.energy_unit,
					move |value| save.call(PreferenceChange::EnergyUnit(value)),
				)
			}
			{
				preference_choice(
					"settings-speed-unit",
					"Speed unit",
					SpeedUnit::ALL,
					settings.appearance.speed_unit,
					move |value| save.call(PreferenceChange::SpeedUnit(value)),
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
			for (label, on, change) in [
				(
					"Animations",
					settings.appearance.animations,
					PreferenceChange::Animations as fn(bool) -> PreferenceChange,
				),
				(
					"Interface sounds",
					settings.appearance.interface_sounds,
					PreferenceChange::InterfaceSounds,
				),
			] {
				crate::sleep_alarms::Switch {
					key: "{label}",
					label,
					on,
					on_toggle: move |()| save.call(change(!on)),
				}
			}
			if let Some(message) = error() {
				p { class: "error-text", role: "alert", "{message}" }
			}
		}
	}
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
	ai_input::provide_model_settings(use_context::<Session>().config);
	children
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::quick_menu::{MobileSettings, Side};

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
	fn the_sync_server_is_entered_under_database_sync() {
		let section = |config| {
			let html = render(config);
			let (_, rest) = html.split_once("aria-label=\"Database sync\"").unwrap();
			rest.split_once("</section>").unwrap().0.to_owned()
		};
		let html = section(Config::default());
		assert!(html.contains("settings-sync-server-url"));
		assert!(html.contains("settings-sync-server-password"));
		// There is nothing to turn on or off.
		assert!(!html.contains("checkbox"), "{html}");

		let mut config = Config::default();
		config.database_sync.zenosyne_server_url = "https://sync.example.com".into();
		let html = section(config);
		assert!(html.contains("value=\"https://sync.example.com\""));
		assert!(html.contains("Leave blank to keep it"));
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
		// What ends with the day, and what does not.
		assert!(html.contains("aria-label=\"About End of day\""));
		assert!(html.contains(CalendarSettings::DAY_END_INFO));
		let mut previous = 0;
		for title in [
			"Preferences",
			"Phone preferences",
			"Navigation preferences",
			"Calendar",
			"Reminders",
			"Tasks",
			"Database sync",
			"Notes",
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
		let navigation =
			&html[section_position("Navigation preferences")..section_position("Calendar")];
		assert!(
			navigation.contains("fan-stage") && !navigation.contains("Bottom Navigation"),
			"{navigation}"
		);
		let preferences =
			&html[section_position("Preferences")..section_position("Phone preferences")];
		assert!(!preferences.contains("Power button"), "{preferences}");
		let phone = &html
			[section_position("Phone preferences")..section_position("Navigation preferences")];
		assert!(
			phone.contains("<h4 class=\"settings-subheading\">Power button</h4>"),
			"{phone}"
		);
		assert!(!preferences.contains(">Borders</h4>"), "{preferences}");
		assert!(!preferences.contains("Border depth"), "{preferences}");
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
		let calendar_section = &html[section_position("Calendar")..section_position("Reminders")];
		assert!(!html.contains("aria-label=\"Habits\""), "{html}");
		assert!(!html.contains("aria-label=\"Cardio\""), "{html}");
		assert!(!html.contains("Distracting habits"), "{html}");
		assert!(!html.contains("Count steps automatically"), "{html}");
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
		for change in [
			PreferenceChange::WeightUnit(WeightUnit::Pounds),
			PreferenceChange::TemperatureUnit(TemperatureUnit::Fahrenheit),
			PreferenceChange::EnergyUnit(EnergyUnit::Kilojoules),
			PreferenceChange::SpeedUnit(SpeedUnit::MilesPerHour),
		] {
			change.save(&path).unwrap();
		}
		let defaults = zenosyne_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(defaults.appearance.hue, Hue::Cream);
		assert!(defaults.appearance.tune_colors);
		assert!(defaults.appearance.animations && defaults.appearance.interface_sounds);
		PreferenceChange::Animations(false).save(&path).unwrap();
		let quiet = PreferenceChange::InterfaceSounds(false)
			.save(&path)
			.unwrap();
		assert!(!quiet.appearance.animations && !quiet.appearance.interface_sounds);
		PreferenceChange::Hue(Hue::Blue).save(&path).unwrap();
		let mut menus = MobileSettings::default();
		for edit in [Edit::Add(Side::Left, 2), Edit::Add(Side::Right, 2)] {
			menus.edit(edit);
			let saved = PreferenceChange::BottomNavigation(edit)
				.save(&path)
				.unwrap();
			assert_eq!(saved.mobile, menus);
		}
		menus.power_menu.edit(TiltEdit::On(false));
		let saved = PreferenceChange::PowerMenu(TiltEdit::On(false))
			.save(&path)
			.unwrap();
		assert_eq!(saved.mobile, menus);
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
		for (unit, chosen) in [
			("distance", "Miles"),
			("weight", "Pounds"),
			("temperature", "Fahrenheit"),
			("energy", "Kilojoules"),
			("speed", "Miles per hour"),
		] {
			let select = select(&html, &format!("settings-{unit}-unit"));
			assert!(
				select.contains(&format!("value=\"{chosen}\" selected")),
				"{select}"
			);
		}
		assert!(select(&html, "settings-theme-hue").contains("value=\"Blue\" selected"));
	}
}

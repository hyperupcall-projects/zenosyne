//! The Settings tab: gentle ways to notice and interrupt autopilot.

use dioxus::prelude::*;
use zenosyne_core::screen_time::{DndMode, Position, ShortVideoApp, Targets};

use super::ScreenTime;
use super::pickers::{
	Amount, AppChips, AppPicker, Choice, GrayscaleAccess, Switch, TargetsEditor, TimetableChecklist,
};

#[component]
pub fn Nudges() -> Element {
	rsx! {
		Mindful {}
		ShortVideos {}
		Grayscale {}
		QuietHours {}
		Autopilot {}
		SipAndStretch {}
		Urges {}
		ScheduledNotifications {}
	}
}

#[component]
fn Mindful() -> Element {
	let state = use_context::<ScreenTime>();
	let mut draft = use_signal(String::new);
	let settings = state.config.read().screen_time.mindful.clone();
	rsx! {
		section { class: "settings-section", aria_label: "Mindful messages",
			Switch {
				label: "Mindful messages",
				hint: "A note on screen while you use an app: how long it has been open, how many videos you have watched.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.mindful.enabled = !settings.mindful.enabled),
			}
			if settings.enabled {
				TargetsEditor {
					targets: settings.targets.clone(),
					on_change: move |targets: Targets| state.rules(move |settings| settings.mindful.targets = targets),
				}
				Switch {
					label: "How long it has been open",
					checked: settings.session,
					on_toggle: move |_| state.rules(|settings| settings.mindful.session = !settings.mindful.session),
				}
				Switch {
					label: "Time in it today",
					checked: settings.today,
					on_toggle: move |_| state.rules(|settings| settings.mindful.today = !settings.mindful.today),
				}
				Switch {
					label: "Short videos watched today",
					checked: settings.videos,
					on_toggle: move |_| state.rules(|settings| settings.mindful.videos = !settings.mindful.videos),
				}
				label { class: "screen-field",
					span { "Where" }
					select {
						class: "client-input",
						onchange: move |event: FormEvent| {
							let position = if event.value() == "bottom" { Position::Bottom } else { Position::Top };
							state.rules(move |settings| settings.mindful.position = position);
						},
						option { value: "top", selected: settings.position == Position::Top, "Top of the screen" }
						option { value: "bottom", selected: settings.position == Position::Bottom, "Bottom of the screen" }
					}
				}
				span { class: "screen-field-label", "Messages, one a minute" }
				ul { class: "screen-messages",
					for (index, message) in settings.messages.iter().enumerate() {
						li { key: "{index}-{message}",
							span { "{message}" }
							button {
								class: "screen-chip-remove",
								r#type: "button",
								aria_label: "Remove “{message}”",
								onclick: move |_| state.rules(move |settings| {
									if index < settings.mindful.messages.len() {
										settings.mindful.messages.remove(index);
									}
								}),
								"×"
							}
						}
					}
				}
				form {
					class: "screen-inline-form",
					onsubmit: move |event| {
						event.prevent_default();
						let text = draft().trim().to_owned();
						if !text.is_empty() {
							state.rules(move |settings| settings.mindful.messages.push(text));
							draft.set(String::new());
						}
					},
					input {
						class: "client-input",
						aria_label: "New message",
						placeholder: "Add a message, like “What did you come here for?”",
						value: "{draft}",
						oninput: move |event| draft.set(event.value()),
					}
					button { class: "btn small", r#type: "submit", "Add" }
				}
			}
		}
	}
}

#[component]
fn ShortVideos() -> Element {
	let state = use_context::<ScreenTime>();
	let settings = state.config.read().screen_time.short_videos.clone();
	rsx! {
		section { class: "settings-section", aria_label: "Short videos",
			Switch {
				label: "Short video counter",
				hint: "Counts the Reels, Shorts and TikToks you scroll, and how long each holds your attention.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.short_videos.enabled = !settings.short_videos.enabled),
			}
			if settings.enabled {
				div { class: "screen-chips", role: "group", aria_label: "Counted in",
					for app in ShortVideoApp::ALL {
						{
							let on = settings.apps.contains(&app);
							rsx! {
								button {
									key: "{app.label()}",
									class: "screen-toggle-chip",
									r#type: "button",
									aria_pressed: on.to_string(),
									onclick: move |_| state.rules(move |settings| {
										let apps = &mut settings.short_videos.apps;
										if on {
											apps.retain(|other| *other != app);
										} else {
											apps.push(app);
										}
									}),
									"{app.label()}"
								}
							}
						}
					}
				}
				Switch {
					label: "Live count on screen",
					hint: "Shows the count and the time per video while you watch.".to_owned(),
					checked: settings.overlay,
					on_toggle: move |_| state.rules(|settings| settings.short_videos.overlay = !settings.short_videos.overlay),
				}
				Switch {
					label: "Block short videos",
					hint: "Leaves Reels, Shorts and Spotlight as soon as they open; the rest of each app still works. TikTok stays closed.".to_owned(),
					checked: settings.block,
					on_toggle: move |_| state.rules(|settings| settings.short_videos.block = !settings.short_videos.block),
				}
				if !settings.block {
					Choice {
						label: "Daily limit in each app",
						value: settings.daily_limit,
						choices: vec![10, 20, 30, 50, 75, 100, 150, 200],
						amount: Amount::Count,
						none: "No limit".to_owned(),
						on_change: move |limit: Option<u16>| state.rules(move |settings| settings.short_videos.daily_limit = limit),
					}
				}
			}
		}
	}
}

#[component]
fn Grayscale() -> Element {
	let state = use_context::<ScreenTime>();
	let settings = state.config.read().screen_time.grayscale.clone();
	let device = state
		.report
		.read()
		.as_ref()
		.map(|report| report.device.clone());
	rsx! {
		section { class: "settings-section", aria_label: "Grayscale",
			Switch {
				label: "Grayscale",
				hint: "Only the apps you pick turn gray; the rest stay in color.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.grayscale.enabled = !settings.grayscale.enabled),
			}
			if settings.enabled {
				TargetsEditor {
					targets: settings.targets.clone(),
					allow_all: false,
					on_change: move |targets: Targets| state.rules(move |settings| settings.grayscale.targets = targets),
				}
				if let Some(device) = device.filter(|device| !device.secure_settings) {
					GrayscaleAccess { shizuku: device.shizuku }
				}
			}
		}
	}
}

#[component]
fn QuietHours() -> Element {
	let state = use_context::<ScreenTime>();
	let settings = state.config.read().screen_time.dnd.clone();
	rsx! {
		section { class: "settings-section", aria_label: "Auto Do Not Disturb",
			Switch {
				label: "Auto Do Not Disturb",
				hint: "Silences the phone while a timetable you pick is open, like Work or Bedtime.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.dnd.enabled = !settings.dnd.enabled),
			}
			if settings.enabled {
				label { class: "screen-field",
					span { "Let through" }
					select {
						class: "client-input",
						onchange: move |event: FormEvent| {
							let mode = DndMode::ALL.into_iter().find(|mode| format!("{mode:?}") == event.value()).unwrap_or_default();
							state.rules(move |settings| settings.dnd.mode = mode);
						},
						for mode in DndMode::ALL {
							option { key: "{mode:?}", value: "{mode:?}", selected: settings.mode == mode, "{mode.label()}" }
						}
					}
				}
				TimetableChecklist {
					selected: settings.timetables.clone(),
					on_change: move |ids: Vec<u64>| state.rules(move |settings| settings.dnd.timetables = ids),
				}
				Switch {
					label: "During focus sessions too",
					checked: settings.focus,
					on_toggle: move |_| state.rules(|settings| settings.dnd.focus = !settings.dnd.focus),
				}
			}
		}
	}
}

#[component]
fn Autopilot() -> Element {
	let state = use_context::<ScreenTime>();
	let settings = state.config.read().screen_time.nudges.clone();
	rsx! {
		section { class: "settings-section", aria_label: "Nudges",
			Switch {
				label: "Nudges",
				hint: "A quick ping when you slip into autopilot.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.nudges.enabled = !settings.nudges.enabled),
			}
			if settings.enabled {
				TargetsEditor {
					targets: settings.targets.clone(),
					on_change: move |targets: Targets| state.rules(move |settings| settings.nudges.targets = targets),
				}
				Choice {
					label: "After this long in one app",
					value: settings.session_minutes,
					choices: vec![5, 10, 15, 20, 30, 45, 60],
					amount: Amount::Minutes,
					none: "Never".to_owned(),
					on_change: move |minutes: Option<u16>| state.rules(move |settings| settings.nudges.session_minutes = minutes),
				}
				Choice {
					label: "After opening an app this many times",
					value: settings.opens,
					choices: vec![3, 4, 5, 7, 10],
					amount: Amount::Count,
					none: "Never".to_owned(),
					on_change: move |opens: Option<u16>| state.rules(move |settings| settings.nudges.opens = opens),
				}
				if settings.opens.is_some() {
					Choice {
						label: "… within",
						value: Some(settings.opens_window),
						choices: vec![5, 10, 15, 30, 60],
						amount: Amount::Minutes,
						on_change: move |minutes: Option<u16>| state.rules(move |settings| settings.nudges.opens_window = minutes.unwrap_or(15).max(1)),
					}
				}
				Choice {
					label: "After this many short videos in a row",
					value: settings.videos,
					choices: vec![10, 20, 30, 50, 100],
					amount: Amount::Count,
					none: "Never".to_owned(),
					on_change: move |videos: Option<u16>| state.rules(move |settings| settings.nudges.videos = videos),
				}
			}
		}
	}
}

#[component]
fn SipAndStretch() -> Element {
	let state = use_context::<ScreenTime>();
	let settings = state.config.read().screen_time.breaks.clone();
	rsx! {
		section { class: "settings-section", aria_label: "Sip and Stretch",
			Switch {
				label: "Sip and Stretch",
				hint: "After long use, your apps pause for a short break to drink some water and move.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.breaks.enabled = !settings.breaks.enabled),
			}
			if settings.enabled {
				Choice {
					label: "After using the phone for",
					value: Some(settings.after_minutes),
					choices: vec![15, 20, 30, 45, 60, 90, 120],
					amount: Amount::Minutes,
					on_change: move |minutes: Option<u16>| state.rules(move |settings| settings.breaks.after_minutes = minutes.unwrap_or(45).max(1)),
				}
				Choice {
					label: "Break for",
					value: Some(settings.break_seconds),
					choices: vec![30, 60, 120, 180, 300],
					amount: Amount::Seconds,
					on_change: move |seconds: Option<u16>| state.rules(move |settings| settings.breaks.break_seconds = seconds.unwrap_or(120).max(10)),
				}
				span { class: "screen-field-label", "Pause" }
				TargetsEditor {
					targets: settings.targets.clone(),
					on_change: move |targets: Targets| state.rules(move |settings| settings.breaks.targets = targets),
				}
				Switch {
					label: "Can be skipped",
					hint: "Shows Skip after ten seconds.".to_owned(),
					checked: settings.skippable,
					on_toggle: move |_| state.rules(|settings| settings.breaks.skippable = !settings.breaks.skippable),
				}
			}
		}
	}
}

#[component]
fn Urges() -> Element {
	let state = use_context::<ScreenTime>();
	let settings = state.config.read().screen_time.urges.clone();
	rsx! {
		section { class: "settings-section", aria_label: "Urge surfing",
			Switch {
				label: "Urge surfing",
				hint: "Offers a wave to breathe with on block screens, to ride out a strong craving.".to_owned(),
				checked: settings.surfing,
				on_toggle: move |_| state.rules(|settings| settings.urges.surfing = !settings.urges.surfing),
			}
			if settings.surfing {
				Choice {
					label: "One wave lasts",
					value: Some(settings.seconds),
					choices: vec![30, 60, 90, 120, 180],
					amount: Amount::Seconds,
					on_change: move |seconds: Option<u16>| state.rules(move |settings| settings.urges.seconds = seconds.unwrap_or(90).max(20)),
				}
			}
			super::urges::Practice {}
			Switch {
				label: "Pause before opening",
				hint: "A few breaths before some apps open, then the choice to open them or not.".to_owned(),
				checked: settings.pause_before_open,
				on_toggle: move |_| state.rules(|settings| settings.urges.pause_before_open = !settings.urges.pause_before_open),
			}
			if settings.pause_before_open {
				TargetsEditor {
					targets: settings.pause_targets.clone(),
					allow_all: false,
					on_change: move |targets: Targets| state.rules(move |settings| settings.urges.pause_targets = targets),
				}
				Choice {
					label: "Breathe for",
					value: Some(settings.pause_seconds),
					choices: vec![5, 10, 15, 20, 30],
					amount: Amount::Seconds,
					on_change: move |seconds: Option<u16>| state.rules(move |settings| settings.urges.pause_seconds = seconds.unwrap_or(10).max(3)),
				}
				Choice {
					label: "Not again for",
					value: Some(settings.grace_minutes),
					choices: vec![1, 5, 10, 15, 30, 60],
					amount: Amount::Minutes,
					on_change: move |minutes: Option<u16>| state.rules(move |settings| settings.urges.grace_minutes = minutes.unwrap_or(5)),
				}
			}
		}
	}
}

/// "08:00" from minutes after midnight, for a time input.
fn time_value(minutes: u16) -> String {
	format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn minutes_of(value: &str) -> Option<u16> {
	let (hours, minutes) = value.split_once(':')?;
	let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.get(..2)?.parse().ok()?);
	(hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

#[component]
fn ScheduledNotifications() -> Element {
	let state = use_context::<ScreenTime>();
	let mut picking = use_signal(|| false);
	let config = state.config.read();
	let settings = config.screen_time.notifications.clone();
	let format = config.appearance.time_format;
	let report = state.report.read().clone();
	let now = zenosyne_core::clock::now().timestamp_millis();
	let held: Vec<_> = report
		.as_ref()
		.map(|report| {
			report
				.held
				.iter()
				.filter(|held| held.release > now)
				.cloned()
				.collect()
		})
		.unwrap_or_default();
	let next = held.iter().map(|held| held.release).min();
	rsx! {
		section { class: "settings-section", aria_label: "Scheduled notifications",
			Switch {
				label: "Scheduled notifications",
				hint: "Holds your notifications and gives them back together at the times you pick. Calls and alarms always come through.".to_owned(),
				checked: settings.enabled,
				on_toggle: move |_| state.rules(|settings| settings.notifications.enabled = !settings.notifications.enabled),
			}
			if settings.enabled {
				if report.as_ref().is_some_and(|report| report.device.sdk > 0 && report.device.sdk < 26) {
					p { class: "warning-text", "Scheduled notifications need Android 8 or later." }
				}
				if !held.is_empty() {
					p { class: "hint",
						"{held.len()} held"
						if let Some(next) = next {
							{
								let at = chrono::DateTime::from_timestamp_millis(next)
									.map(|at| zenosyne_core::calendar::time_format::clock(at.with_timezone(&chrono::Local), format))
									.unwrap_or_default();
								rsx! { ", back at {at}" }
							}
						}
						"."
					}
				}
				span { class: "screen-field-label", "Deliver at" }
				div { class: "screen-times",
					for (index, minutes) in settings.deliveries.iter().copied().enumerate() {
						div { key: "{index}-{minutes}", class: "screen-time-row",
							input {
								class: "client-input",
								r#type: "time",
								aria_label: "Delivery time",
								value: "{time_value(minutes)}",
								onchange: move |event: FormEvent| {
									if let Some(value) = minutes_of(&event.value()) {
										state.rules(move |settings| {
											if let Some(slot) = settings.notifications.deliveries.get_mut(index) {
												*slot = value;
											}
											settings.notifications.tidy();
										});
									}
								},
							}
							button {
								class: "btn small",
								r#type: "button",
								aria_label: "Remove {time_value(minutes)}",
								onclick: move |_| state.rules(move |settings| {
									if index < settings.notifications.deliveries.len() {
										settings.notifications.deliveries.remove(index);
									}
								}),
								"Remove"
							}
						}
					}
				}
				button {
					class: "btn small",
					r#type: "button",
					onclick: move |_| state.rules(|settings| {
						let last = settings.notifications.deliveries.iter().max().copied().unwrap_or(7 * 60);
						settings.notifications.deliveries.push((last + 180) % 1440);
						settings.notifications.tidy();
					}),
					"Add a time"
				}
				label { class: "screen-field",
					span { "Hold" }
					select {
						class: "client-input",
						onchange: move |event: FormEvent| {
							let all = event.value() == "all";
							state.rules(move |settings| settings.notifications.hold_all = all);
						},
						option { value: "all", selected: settings.hold_all, "Every app's, except these" }
						option { value: "listed", selected: !settings.hold_all, "Only these apps'" }
					}
				}
				AppChips {
					packages: settings.apps.clone(),
					on_remove: move |package: String| state.rules(move |settings| settings.notifications.apps.retain(|app| *app != package)),
				}
				button { class: "btn small", r#type: "button", onclick: move |_| picking.set(true), "Choose apps" }
				span { class: "screen-field-label", "Only while (leave empty for always)" }
				TimetableChecklist {
					selected: settings.timetables.clone(),
					on_change: move |ids: Vec<u64>| state.rules(move |settings| settings.notifications.timetables = ids),
				}
			}
		}
		if picking() {
			AppPicker {
				title: if settings.hold_all { "Never hold" } else { "Hold" },
				selected: settings.apps.clone(),
				on_close: move |_| picking.set(false),
				on_done: move |apps: Vec<String>| {
					picking.set(false);
					state.rules(move |settings| settings.notifications.apps = apps);
				},
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn delivery_times_read_and_write_as_clock_times() {
		assert_eq!(time_value(8 * 60 + 5), "08:05");
		assert_eq!(minutes_of("18:30"), Some(18 * 60 + 30));
		assert_eq!(minutes_of("18:30:00"), Some(18 * 60 + 30));
		assert_eq!(minutes_of("24:00"), None);
		assert_eq!(minutes_of("nope"), None);
	}
}

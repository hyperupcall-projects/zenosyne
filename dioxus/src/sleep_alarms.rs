//! Shared wake-up alarms. Android owns recurrence and ringing even when
//! the WebView, network and widget refresh job are unavailable.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

#[cfg(any(target_os = "android", test))]
use std::path::Path;
#[cfg(any(target_os = "android", test))]
use std::path::PathBuf;

use crate::back::Back;
use chrono::{Datelike, Timelike};
use dioxus::prelude::*;
#[cfg(any(target_os = "android", test))]
use serde::Deserialize;
use zenosyne_core::sleep_alarms::{
	ALWAYS_PLAY_ALL_INFO, ALWAYS_PLAY_ALL_LABEL, Alarm, FADE_IN_MAX_MS, FADE_IN_MIN_MS,
	FADE_IN_STEP_MS, Settings, SleepAnchor, Vibration, fade_in_label, fade_in_ms,
};
use zenosyne_core::{calendar::sleep, config::Config, reminders::Sound};

/// Persist a wall-clock weekly schedule and dated changes, rather than a finite
/// list of timestamps. Native code can advance it indefinitely without Rust.
fn plan(
	settings: &Settings,
	config: &Config,
	events: Vec<zenosyne_core::calendar::Event>,
) -> serde_json::Value {
	let minute = |time: chrono::NaiveTime| time.hour() * 60 + time.minute();
	let overrides: Vec<_> = events
		.into_iter()
		.filter_map(|event| {
			let record = event.details.sleep.as_ref()?;
			// A Stop moved the night's end; later alarms that keep playing
			// stay at the wake-up the schedule planned.
			let planned = if record.woke_by_alarm {
				sleep::plan(
					record.wake_date,
					&[sleep::times_for(&config.calendar, record.wake_date); 7],
				)
				.1
			} else {
				event.end
			};
			Some(serde_json::json!({
				"date": record.wake_date.to_string(),
				"finished": record.woke_by_alarm,
				"at": event.end.timestamp_millis(),
				"bedtime": event.start.timestamp_millis(),
				"planned_at": planned.timestamp_millis(),
			}))
		})
		.collect();
	let changes: Vec<_> = config
		.calendar
		.sleep_schedule_changes
		.iter()
		.map(|change| {
			serde_json::json!({
				"from": change.from.to_string(), "weekday": change.from.weekday().num_days_from_monday(),
				"previous": minute(change.previous.wakeup), "minute": minute(change.times.wakeup),
				"previous_bedtime": minute(change.previous.bedtime), "bedtime": minute(change.times.bedtime),
			})
		})
		.collect();
	serde_json::json!({
		"alarms": settings.alarms.iter().map(|alarm| serde_json::json!({
			"id": alarm.id.to_string(), "enabled": alarm.enabled,
			"offset_minutes": alarm.offset_minutes.clamp(-1440, 1440),
			"volume": alarm.volume.min(100), "sound": crate::reminders::sound_plan(&alarm.sound),
			"vibration": alarm.ringing_vibration(), "fade_in_ms": alarm.ringing_fade_in_ms(),
		})).collect::<Vec<_>>(),
		"weekly": config.calendar.sleep_schedule.map(|times| minute(times.wakeup)),
		"bedtimes": config.calendar.sleep_schedule.map(|times| minute(times.bedtime)),
		"always_play_all": settings.always_play_all,
		"automations": config.sleep_automations.rules,
		"changes": changes, "overrides": overrides,
	})
}

#[cfg(target_os = "android")]
pub fn publish(_config: &Config) {
	use std::sync::{
		Mutex,
		atomic::{AtomicBool, Ordering},
	};
	static LOCK: Mutex<()> = Mutex::new(());
	static ARMED: AtomicBool = AtomicBool::new(false);
	let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
	let Some(home) = std::env::var_os("HOME") else {
		return;
	};
	let target = PathBuf::from(home).join("sleep-alarms.json");
	// Read after acquiring the lock, so a delayed publisher cannot restore an
	// older setting or night after another publisher has saved its replacement.
	let config = Config::load();
	let Some(database) = zenosyne_core::task_db::path() else {
		return;
	};
	let Ok(events) = zenosyne_core::calendar::repository::all_events(&database) else {
		return;
	};
	let Ok(bytes) = serde_json::to_vec(&plan(&config.sleep_alarms, &config, events)) else {
		return;
	};
	if std::fs::read(&target).is_ok_and(|old| old == bytes) {
		if ARMED.swap(true, Ordering::Relaxed) {
			return;
		}
	} else if zenosyne_core::fsutil::write_atomic(
		&target,
		&bytes,
		zenosyne_core::fsutil::Kind::Private,
	)
	.is_err()
	{
		return;
	}
	ARMED.store(true, Ordering::Relaxed);
	crate::reminders::broadcast_extras("dev.kofler.zenosyne.sleepalarms.SYNC", &[]);
}

pub fn request_permission() {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		None,
		&[],
		Some("dev.kofler.zenosyne.sleepalarms.AlarmPermissionActivity"),
	);
}

fn test_alarm(id: u64) {
	#[cfg(target_os = "android")]
	crate::reminders::broadcast_extras(
		"dev.kofler.zenosyne.sleepalarms.TEST",
		&[("id", &id.to_string())],
	);
	#[cfg(not(target_os = "android"))]
	let _ = id;
}

fn choose_file(id: u64) {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		None,
		&[("id", &id.to_string())],
		Some("dev.kofler.zenosyne.sleepalarms.AlarmSoundActivity"),
	);
	#[cfg(not(target_os = "android"))]
	let _ = id;
}

fn stop_alarms() {
	#[cfg(target_os = "android")]
	crate::reminders::broadcast_extras("dev.kofler.zenosyne.sleepalarms.STOP", &[]);
}

/// Whether Android's ringing file, read at `now` (Unix milliseconds), says a
/// sleep alarm is still ringing. The file holds when its last alarm ends, so
/// one left behind by a crash stops counting once that time passes.
#[cfg(any(target_os = "android", test))]
fn ringing_at(directory: &Path, now: i64) -> bool {
	std::fs::read(directory.join("sleep-alarm-ringing.json"))
		.ok()
		.and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
		.and_then(|state| state["until"].as_i64())
		.is_some_and(|until| until > now)
}

/// Whether a sleep alarm, real or a test, is ringing on the phone right now.
pub(crate) fn is_ringing() -> bool {
	#[cfg(target_os = "android")]
	{
		std::env::var_os("HOME")
			.is_some_and(|home| ringing_at(Path::new(&home), chrono::Utc::now().timestamp_millis()))
	}
	#[cfg(not(target_os = "android"))]
	false
}

/// Consume durable native Stop receipts only after the night is saved. Keeping
/// the receipt on an error lets Android retry with the original timestamp.
#[cfg(any(target_os = "android", test))]
fn consume_wakeups(
	directory: &Path,
	mut record: impl FnMut(chrono::NaiveDate, chrono::DateTime<chrono::Local>) -> Result<(), String>,
) -> Result<(), String> {
	zenosyne_core::fsutil::locked(&directory.join("consume"), || {
		let entries = match std::fs::read_dir(directory) {
			Ok(entries) => entries,
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
			Err(error) => return Err(error.to_string()),
		};
		let mut files = entries
			.filter_map(Result::ok)
			.map(|e| e.path())
			.filter(|path| path.extension().is_some_and(|e| e == "json"))
			.collect::<Vec<_>>();
		files.sort();
		for file in files {
			#[derive(Deserialize)]
			struct Wakeup {
				date: chrono::NaiveDate,
				at: i64,
			}
			let wake: Wakeup =
				serde_json::from_slice(&std::fs::read(&file).map_err(|e| e.to_string())?)
					.map_err(|e| e.to_string())?;
			let at = chrono::DateTime::from_timestamp_millis(wake.at)
				.ok_or("Invalid alarm Stop timestamp")?
				.with_timezone(&chrono::Local);
			record(wake.date, at)?;
			std::fs::remove_file(file).map_err(|e| e.to_string())?;
		}
		Ok(())
	})
}

#[cfg(target_os = "android")]
pub fn record_wakeups(config: &Config) -> Result<(), String> {
	let home = std::env::var_os("HOME").ok_or("Cannot locate alarm Stop receipts")?;
	let mut consumed = false;
	let result = consume_wakeups(
		&PathBuf::from(home).join("sleep-alarm-wakeups"),
		|date, at| {
			if let Some(event) = sleep::record_alarm_wake(&config.calendar, date, at)? {
				crate::sleep::show_finished(&event, config.appearance.time_format);
			}
			// Publish the completed night before removing its cancellation receipt.
			publish(config);
			consumed = true;
			Ok(())
		},
	);
	if consumed {
		// Re-evaluate after removal too: an ignored early Stop may leave the
		// plan unchanged, so publish alone need not send a SYNC broadcast.
		crate::reminders::broadcast_extras("dev.kofler.zenosyne.sleepalarms.SYNC", &[]);
	}
	result
}

#[cfg(any(target_os = "android", test))]
fn picked_sounds() -> Result<Option<Settings>, String> {
	let Some(home) = std::env::var_os("HOME") else {
		return Ok(None);
	};
	let mut next = Config::load().sleep_alarms;
	let mut consumed = Vec::new();
	for alarm in &mut next.alarms {
		let file = PathBuf::from(&home).join(format!("sleep-alarm-pick-{}.json", alarm.id));
		let bytes = match std::fs::read(&file) {
			Ok(bytes) => bytes,
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
			Err(error) => return Err(error.to_string()),
		};
		let picked: serde_json::Value =
			serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
		if let Some(message) = picked["error"].as_str() {
			let _ = std::fs::remove_file(file);
			return Err(message.to_owned());
		}
		alarm.sound = Sound::Device {
			name: picked["name"]
				.as_str()
				.ok_or("No audio file name returned")?
				.into(),
			uri: picked["uri"]
				.as_str()
				.ok_or("No audio file returned")?
				.into(),
		};
		consumed.push((alarm.id, file));
	}
	if consumed.is_empty() {
		return Ok(None);
	}
	zenosyne_core::config::update(|config| {
		for alarm in &mut config.sleep_alarms.alarms {
			if consumed.iter().any(|(id, _)| *id == alarm.id)
				&& let Some(picked) = next.alarms.iter().find(|picked| picked.id == alarm.id)
			{
				alarm.sound = picked.sound.clone();
			}
		}
	})
	.map_err(|error| format!("Could not save sleep alarms: {error}"))?;
	for (_, file) in consumed {
		let _ = std::fs::remove_file(file);
	}
	Ok(Some(next))
}

/// What Android says about alarm access and sounds. It is asked again while
/// mounted, quickly at first, so returning from system settings shows what
/// changed. `None` until the phone has answered, so an old answer never shows.
fn use_device_info() -> Signal<Option<crate::reminders::DeviceInfo>> {
	let mut info = use_signal(|| None);
	use_future(move || async move {
		let mut wait = std::time::Duration::from_millis(400);
		loop {
			crate::reminders::request_device_info();
			tokio::time::sleep(wait).await;
			wait = (wait * 2).min(std::time::Duration::from_secs(2));
			if let Some(found) = crate::reminders::device_info()
				&& info.peek().as_ref() != Some(&found)
			{
				info.set(Some(found));
			}
		}
	});
	info
}

/// First-run setup's permission step.
#[component]
pub fn Permissions() -> Element {
	let info = use_device_info();
	let state = info().unwrap_or_default();
	let button = if !alarm_access_ready(&state) {
		"Allow sleep alarms"
	} else if state.alarm_full_screen_allowed == Some(false) {
		"Allow full-screen alarms"
	} else {
		"Check alarm permissions"
	};
	rsx! {
		p { class: "hint", "Allow notifications, Alarms & reminders, and Modes access so sleep alarms can ring with the app closed and the phone asleep. Modes access lets Zenosyne check and adjust Do Not Disturb so your alarms can ring through it. Keep Alarms allowed in every Do Not Disturb or bedtime mode you use." }
		AlarmPermissionStatus { state }
		button { class: "btn", r#type: "button", onclick: move |_| request_permission(), "{button}" }
	}
}

const FULL_SCREEN_ACCESS_HINT: &str = "Allow full-screen alarms to see the dismiss screen when your phone is locked. You can still stop an alarm from its notification.";

fn alarm_access_ready(state: &crate::reminders::DeviceInfo) -> bool {
	state.notifications_enabled == Some(true)
		&& state.exact_alarms_enabled == Some(true)
		&& state.alarm_channel_enabled == Some(true)
		&& state.alarm_dnd_access == Some(true)
		&& state.alarm_dnd_allowed == Some(true)
}

/// What keeps sleep alarms from ringing as expected, each with how to fix it.
fn access_problems(state: &crate::reminders::DeviceInfo) -> Vec<&'static str> {
	let mut problems = Vec::new();
	if state.notifications_enabled == Some(false) {
		problems.push("Notifications are off. Turn them on in Android’s settings under Apps → Zenosyne → Notifications to see and stop ringing alarms.");
	}
	if state.exact_alarms_enabled == Some(false) {
		problems.push("Alarms & reminders access is off, so alarms will not be scheduled. Allow it in Android’s settings under Apps → Special app access → Alarms & reminders.");
	}
	if state.alarm_channel_enabled == Some(false) {
		problems.push("The Sleep alarms notification channel is off. Turn it on in Zenosyne’s notification settings in Android.");
	}
	if state.alarm_dnd_access != Some(true) {
		problems.push("Modes access (Do Not Disturb access) is off. Allow it for Zenosyne in Android’s settings under Apps → Special app access so alarms can ring through Do Not Disturb.");
	}
	if state.alarm_dnd_allowed == Some(false) {
		problems.push("Do Not Disturb is configured to silence alarms. Allow Alarms in Android’s Do Not Disturb or Modes settings, including bedtime modes.");
	}
	if state.alarm_dnd_access == Some(true) && state.alarm_dnd_allowed.is_none() {
		problems.push("Android could not confirm whether Do Not Disturb allows alarms. Check its Alarms setting and test an alarm.");
	}
	problems
}

#[component]
fn AlarmPermissionStatus(state: crate::reminders::DeviceInfo) -> Element {
	let ready = alarm_access_ready(&state);
	rsx! {
		if ready { p { class: "setup-ok", role: "status", "Sleep alarm access is enabled. Test an alarm with your usual Do Not Disturb mode on." } }
		for problem in access_problems(&state) {
			p { key: "{problem}", class: "error-text", "{problem}" }
		}
		if state.alarm_full_screen_allowed == Some(false) {
			p { class: "hint", "{FULL_SCREEN_ACCESS_HINT}" }
		}
	}
}

/// Warns, with how to fix it, when sleep alarms may not ring. Nothing shows
/// once the phone has confirmed everything alarms need.
#[component]
fn AlarmAccessWarning(state: crate::reminders::DeviceInfo) -> Element {
	let problems = access_problems(&state);
	if problems.is_empty() {
		return rsx! {};
	}
	rsx! {
		div { class: "warning-text", role: "status",
			p { strong { "Sleep alarms may not ring" } }
			ul {
				for problem in problems {
					li { key: "{problem}", "{problem}" }
				}
			}
		}
	}
}

/// The scheduling subsections below the weekly sleep schedule.
#[component]
pub fn SleepAlarms(config: Signal<Config>) -> Element {
	let device = use_device_info();
	rsx! {
		AlarmSection { config, device: device() }
		crate::sleep_automations::SleepAutomations { config, device: device() }
	}
}

#[component]
fn AlarmSection(
	mut config: Signal<Config>,
	device: Option<crate::reminders::DeviceInfo>,
) -> Element {
	let mut error = use_signal(|| None::<String>);
	let mut editing = use_signal(|| None::<u64>);
	#[cfg(target_os = "android")]
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(2)).await;
			let picked = picked_sounds();
			match picked {
				Ok(Some(_)) => {
					config.set(Config::load());
					error.set(None);
					crate::reminders::republish(&config.peek());
				}
				Err(message) => error.set(Some(message)),
				Ok(None) => {}
			}
		}
	});
	let mut apply =
		move |change: Box<dyn FnOnce(&mut Settings)>| match zenosyne_core::config::update(
			|config| change(&mut config.sleep_alarms),
		) {
			Ok(()) => {
				config.set(Config::load());
				error.set(None);
				crate::reminders::republish(&config.peek());
				true
			}
			Err(message) => {
				error.set(Some(format!("Could not save sleep alarms: {message}")));
				false
			}
		};
	let rows = config().sleep_alarms.alarms.into_iter().map(|alarm| {
		let id = alarm.id;
		rsx! {
			AlarmRow { key: "{id}", alarm, on_edit: move |_| editing.set(Some(id)) }
		}
	});
	let edited = config()
		.sleep_alarms
		.alarms
		.into_iter()
		.find(|alarm| Some(alarm.id) == editing());
	// Access only matters while an alarm is on to ring.
	let access = device
		.clone()
		.filter(|_| config().sleep_alarms.any_enabled());
	rsx! {
		AlarmHeading {}
		if let Some(state) = access {
			if state.alarm_full_screen_allowed == Some(false) {
				div { class: "state-actions sleep-alarm-actions settings-title",
					button { class: "btn", r#type: "button", onclick: move |_| request_permission(), "Allow full-screen alarms" }
					crate::app::settings::Info { title: "Full-screen alarms", text: FULL_SCREEN_ACCESS_HINT }
				}
			}
			AlarmAccessWarning { state }
		}
		if edited.is_none() {
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
		div { class: "sleep-alarm-list", {rows} }
		div { class: "settings-field",
			label { r#for: "sleep-alarms-play-all", "{ALWAYS_PLAY_ALL_LABEL}" }
			crate::app::settings::Info { title: ALWAYS_PLAY_ALL_LABEL, text: ALWAYS_PLAY_ALL_INFO }
			input { id: "sleep-alarms-play-all", r#type: "checkbox", checked: config().sleep_alarms.always_play_all,
				onchange: move |event| { let on = event.checked(); apply(Box::new(move |s| s.always_play_all = on)); }
			}
		}
		div { class: "state-actions sleep-alarm-actions",
			button { class: "btn primary", r#type: "button", onclick: move |_| {
				match zenosyne_core::config::update(|config| config.sleep_alarms.add()) {
				Ok(id) => {
					config.set(Config::load());
					error.set(None);
					crate::reminders::republish(&config.peek());
					editing.set(Some(id));
					request_permission();
				}
				Err(message) => error.set(Some(format!("Could not save sleep alarms: {message}"))),
				}
			}, "Add sleep alarm" }
		}
		if let Some(alarm) = edited {
			AlarmEditor {
				key: "{alarm.id}",
				on_change: move |change: AlarmEdit| {
					let id = alarm.id;
					apply(Box::new(move |s| {
						if let Some(alarm) = s.alarms.iter_mut().find(|a| a.id == id) { change(alarm); }
					}));
				},
				on_delete: move |_| {
					let id = alarm.id;
					if apply(Box::new(move |s| s.alarms.retain(|a| a.id != id))) { editing.set(None); }
				},
				on_close: move |_| editing.set(None),
				error: error(),
				device,
				alarm,
			}
		}
	}
}

const INFO: &str = "Alarm settings sync between devices. Alarms ring on your phone and follow your sleep schedule or current sleep target. Stopping a morning alarm records your wake-up time and cancels later alarms that night, unless Always play all sleep alarms is on. Each alarm uses its own volume, independent of your phone’s alarm volume. Allow Modes access so alarms can ring through Do Not Disturb, and keep Alarms allowed in every mode you use. Test with that mode on.";

#[component]
fn AlarmHeading() -> Element {
	rsx! { crate::sleep::InfoTitle { title: "Sleep alarms", info: INFO, sub: true } }
}

#[component]
fn AlarmRow(alarm: Alarm, on_edit: EventHandler<()>) -> Element {
	let summary = alarm.summary();
	let timing = alarm.timing_label();
	let sound = alarm.sound.label();
	rsx! {
		div { class: "sleep-alarm-row", "data-enabled": "{alarm.enabled}",
			span { class: "sleep-alarm-summary", title: "{summary}", "At " em { "{timing}" } ", play " em { "{sound}" } }
			if !alarm.enabled { span { class: "sleep-alarm-off", "Off" } }
			button { class: "btn small", r#type: "button", aria_label: "Edit {summary}", aria_haspopup: "dialog",
				onclick: move |_| on_edit.call(()), "Edit"
			}
		}
	}
}

type AlarmEdit = Box<dyn FnOnce(&mut Alarm)>;

#[component]
fn AlarmEditor(
	alarm: Alarm,
	on_change: EventHandler<AlarmEdit>,
	on_delete: EventHandler<()>,
	on_close: EventHandler<()>,
	error: Option<String>,
	device: Option<crate::reminders::DeviceInfo>,
) -> Element {
	let id = alarm.id;
	let mut choices = Sound::builtin_choices();
	choices.extend(
		device
			.iter()
			.flat_map(|device| &device.alarm_sounds)
			.map(|sound| Sound::Device {
				name: sound.name.clone(),
				uri: sound.uri.clone(),
			}),
	);
	if !choices.contains(&alarm.sound) {
		choices.push(alarm.sound.clone());
	}
	let selected = choices
		.iter()
		.position(|sound| *sound == alarm.sound)
		.unwrap_or(0);
	let options = choices
		.iter()
		.enumerate()
		.map(|(i, sound)| {
			rsx! {
				option { value: "{i}", selected: i == selected, "{sound.label()}" }
			}
		})
		.collect::<Vec<_>>();
	let fade_ms = fade_in_ms(alarm.fade_in_ms);
	let seconds = |ms: u32| ms as f32 / 1000.0;
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			div { class: "modal sleep-alarm-editor", role: "dialog", aria_modal: "true", aria_labelledby: "sleep-alarm-title",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| { if event.key() == Key::Escape { on_close.call(()); } },
				div { class: "modal-head",
					h2 { id: "sleep-alarm-title", class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Alarms)} "Sleep alarm" }
					button { class: "modal-close", r#type: "button", aria_label: "Close sleep alarm", title: "Close",
						onmounted: move |mounted| async move { let _ = mounted.set_focus(true).await; },
						onclick: move |_| on_close.call(()), "×"
					}
				}
				div { class: "modal-body",
					if let Some(message) = error { p { class: "error-text", role: "alert", "{message}" } }
					Switch { label: "Enabled", on: alarm.enabled,
						on_toggle: move |_| {
							on_change.call(Box::new(|alarm| alarm.enabled = !alarm.enabled));
							if !alarm.enabled { request_permission(); }
						},
					}
					SleepTiming { anchor: SleepAnchor::WakeUp, minutes: alarm.offset_minutes,
						on_change: move |offset| on_change.call(Box::new(move |alarm| alarm.offset_minutes = offset))
					}
					label { class: "alarm-field",
						span { "Sound" }
						select { class: "client-input", value: "{selected}",
							onchange: move |event: FormEvent| { if let Some(sound) = event.value().parse::<usize>().ok().and_then(|i| choices.get(i).cloned()) {
								on_change.call(Box::new(move |alarm| alarm.sound = sound));
							} },
							{options.into_iter()}
						}
					}
					button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| choose_file(id), "Choose audio file…" }
					label { class: "alarm-field",
						span { "Volume · {alarm.volume}%" }
						input { r#type: "range", min: "0", max: "100", step: "1", value: "{alarm.volume}", aria_label: "Volume",
							oninput: move |event: FormEvent| { if let Ok(volume) = event.value().parse::<u8>() {
								on_change.call(Box::new(move |alarm| alarm.volume = volume.min(100)));
							} },
						}
					}
					Switch { label: "Vibrate", on: alarm.vibrate,
						on_toggle: move |_| on_change.call(Box::new(|alarm| alarm.vibrate = !alarm.vibrate)),
					}
					if alarm.vibrate {
						label { class: "alarm-field",
							span { "Vibration" }
							select { class: "client-input", aria_label: "Vibration", value: "{alarm.vibration}",
								onchange: move |event: FormEvent| {
									if let Some(strength) = Vibration::ALL.into_iter().find(|strength| strength.label() == event.value()) {
										on_change.call(Box::new(move |alarm| alarm.vibration = strength));
									}
								},
								for strength in Vibration::ALL {
									option { key: "{strength}", value: "{strength}", selected: strength == alarm.vibration, "{strength}" }
								}
							}
						}
					}
					Switch { label: "Fade-in sound", on: alarm.fade_in,
						on_toggle: move |_| on_change.call(Box::new(|alarm| alarm.fade_in = !alarm.fade_in)),
					}
					if alarm.fade_in {
						label { class: "alarm-field",
							span { "{fade_in_label(fade_ms)}" }
							input { r#type: "range", aria_label: "Fade-in seconds",
								min: "{seconds(FADE_IN_MIN_MS)}", max: "{seconds(FADE_IN_MAX_MS)}", step: "{seconds(FADE_IN_STEP_MS)}",
								value: "{seconds(fade_ms)}",
								oninput: move |event: FormEvent| { if let Ok(seconds) = event.value().parse::<f32>() {
									let ms = fade_in_ms((seconds.max(0.0) * 1000.0).round() as u32);
									on_change.call(Box::new(move |alarm| alarm.fade_in_ms = ms));
								} },
							}
						}
					}
					TestAlarm { id }
					if let Some(state) = device { AlarmAccessWarning { state } }
				}
				div { class: "editor-footer",
					button { class: "btn danger", r#type: "button", onclick: move |_| on_delete.call(()), "Delete" }
					button { class: "btn primary", r#type: "button", onclick: move |_| on_close.call(()), "Done" }
				}
			}
		}
	}
}

/// An on/off row, in the alarm editor and in Settings.
#[component]
pub(crate) fn Switch(label: &'static str, on: bool, on_toggle: EventHandler<()>) -> Element {
	rsx! {
		button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{on}", aria_label: "{label}",
			onclick: move |_| on_toggle.call(()),
			span { class: "source-name", "{label}" }
			span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
		}
	}
}

#[component]
pub(super) fn SleepTiming(
	anchor: SleepAnchor,
	minutes: i32,
	on_change: EventHandler<i32>,
) -> Element {
	let minutes = minutes.clamp(-1440, 1440);
	let direction = minutes.signum();
	rsx! {
		div { class: "alarm-field",
			span { "{anchor.relative_label()}" }
			div { class: "sleep-alarm-timing",
				select { class: "client-input", aria_label: anchor.relative_label(), value: "{direction}",
					onchange: move |event| { if let Ok(direction @ -1..=1) = event.value().parse::<i32>() {
						on_change.call(direction * minutes.abs().max(1));
					} },
					option { value: "-1", selected: direction == -1, "Minutes before" }
					option { value: "0", selected: direction == 0, "{anchor.on_time_label()}" }
					option { value: "1", selected: direction == 1, "Minutes after" }
				}
				if direction != 0 {
					input { class: "client-input", r#type: "number", min: "1", max: "1440", step: "1", aria_label: anchor.minutes_label(), value: "{minutes.abs()}",
						onchange: move |event| { if let Ok(minutes) = event.value().parse::<i32>() {
							on_change.call(direction * minutes.clamp(1, 1440));
						} },
					}
				}
			}
		}
	}
}

/// How long a press holds while Android has not yet confirmed it.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether a press stops being shown ahead of Android: once Android agrees, or
/// when it has not within [`SETTLE`], as when the test never started.
fn press_settled(wanted: bool, since: std::time::Instant, ringing: bool) -> bool {
	wanted == ringing || since.elapsed() > SETTLE
}

/// What Android reports about ringing, shown ahead of it while a press is
/// still on its way.
#[derive(Clone, Copy)]
struct Ringing {
	reported: Signal<bool>,
	expected: Signal<Option<(bool, std::time::Instant)>>,
}

impl Ringing {
	fn shown(&self) -> bool {
		(self.expected)().map_or((self.reported)(), |(want, _)| want)
	}

	/// Shows `wanted` at once, until Android agrees or [`SETTLE`] passes.
	fn expect(mut self, wanted: bool) {
		self.expected.set(Some((wanted, std::time::Instant::now())));
	}
}

/// Follows `read`, Android's ringing state, a few times a second.
fn use_ringing(read: fn() -> bool) -> Ringing {
	let mut reported = use_signal(read);
	let mut expected = use_signal(|| None::<(bool, std::time::Instant)>);
	use_future(move || async move {
		loop {
			let ringing = read();
			if *reported.peek() != ringing {
				reported.set(ringing);
			}
			let settled = (*expected.peek())
				.is_some_and(|(wanted, since)| press_settled(wanted, since, ringing));
			if settled {
				expected.set(None);
			}
			tokio::time::sleep(std::time::Duration::from_millis(250)).await;
		}
	});
	Ringing { reported, expected }
}

/// Tests the alarm, then stops it. The button follows what Android reports, so
/// it also reads "Stop ringing" when the test ends by itself or a real alarm
/// rings, and it shows each press at once until Android confirms it.
#[component]
fn TestAlarm(id: u64) -> Element {
	let state = use_ringing(is_ringing);
	let ringing = state.shown();
	rsx! {
		button {
			class: if ringing { "btn primary" } else { "btn" },
			r#type: "button",
			disabled: !cfg!(target_os = "android"),
			onclick: move |_| {
				if ringing { stop_alarms() } else { test_alarm(id) }
				state.expect(!ringing);
			},
			if ringing { "Stop ringing" } else { "Test alarm" }
		}
	}
}

/// Brings back the full-screen alarm, for when it was swiped or switched away.
fn show_alarm() {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		None,
		&[],
		Some("dev.kofler.zenosyne.sleepalarms.SleepAlarmActivity"),
	);
}

/// A bar across the top of every screen while a sleep alarm rings, so it can
/// be silenced from wherever the app is open, not only from the alarm screen,
/// its notification or the alarm's own settings.
#[component]
pub(crate) fn RingingBanner() -> Element {
	// Only the phone rings, so elsewhere there is nothing to watch for.
	if !cfg!(target_os = "android") {
		return rsx! {};
	}
	ringing_bar(is_ringing)
}

/// The bar, following `read`; called from a component's body for its hooks.
fn ringing_bar(read: fn() -> bool) -> Element {
	let state = use_ringing(read);
	if !state.shown() {
		return rsx! {};
	}
	rsx! {
		div { class: "alarm-ringing-banner", role: "alert",
			span { class: "alarm-ringing-dot", aria_hidden: "true" }
			button { class: "alarm-ringing-label", r#type: "button", title: "Show the alarm screen",
				onclick: move |_| show_alarm(),
				"Sleep alarm ringing"
			}
			button { class: "btn alarm-ringing-stop", r#type: "button",
				onclick: move |_| {
					stop_alarms();
					state.expect(false);
				},
				"Stop"
			}
		}
	}
}

#[cfg(test)]
mod tests;

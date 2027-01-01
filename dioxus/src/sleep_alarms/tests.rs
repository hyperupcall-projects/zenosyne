use super::*;
use chrono::{Duration, NaiveDate};
use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::html::{
	PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
};
use std::{any::Any, rc::Rc};
use zenosyne_core::calendar::{self, Details, Event};

/// Components with background futures sleep on Tokio, so tests render inside it.
fn runtime() -> tokio::runtime::Runtime {
	tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap()
}

fn listener(edits: &Mutations, name: &str, index: usize) -> ElementId {
	edits
		.edits
		.iter()
		.filter_map(|edit| match edit {
			Mutation::NewEventListener { name: found, id } if found == name => Some(*id),
			_ => None,
		})
		.nth(index)
		.unwrap()
}

fn labelled(edits: &Mutations, label: &str) -> ElementId {
	edits
		.edits
		.iter()
		.find_map(|edit| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(found),
				id,
				..
			} if found == label => Some(*id),
			_ => None,
		})
		.unwrap()
}

fn dispatch(dom: &VirtualDom, name: &str, id: ElementId, data: impl Any) {
	let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
	dom.runtime()
		.handle_event(name, dioxus::core::Event::new(data, true), id);
}

/// With `ZENOSYNE_SLEEP_ALARM_PREVIEW` set, keeps the page to look at.
fn save_preview(name: &str, html: &str) {
	if let Ok(directory) = std::env::var("ZENOSYNE_SLEEP_ALARM_PREVIEW") {
		std::fs::write(Path::new(&directory).join(name), format!(
			"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}",
			crate::style::preview_css()
		)).unwrap();
	}
}

fn ready_device() -> crate::reminders::DeviceInfo {
	serde_json::from_value(serde_json::json!({
		"notifications_enabled": true,
		"exact_alarms_enabled": true,
		"alarm_channel_enabled": true,
		"alarm_dnd_access": true,
		"alarm_dnd_allowed": true,
	}))
	.unwrap()
}

#[test]
fn alarm_access_requires_confirmed_dnd_policy() {
	let ready = ready_device();
	assert!(alarm_access_ready(&ready));
	let render = |state| dioxus_ssr::render_element(rsx! { AlarmPermissionStatus { state } });
	assert!(render(ready.clone()).contains("Sleep alarm access is enabled"));
	for key in [
		"notifications_enabled",
		"exact_alarms_enabled",
		"alarm_channel_enabled",
		"alarm_dnd_access",
		"alarm_dnd_allowed",
	] {
		for value in [serde_json::json!(false), serde_json::Value::Null] {
			let mut json = serde_json::json!({
				"notifications_enabled": true, "exact_alarms_enabled": true,
				"alarm_channel_enabled": true, "alarm_dnd_access": true,
				"alarm_dnd_allowed": true,
			});
			json[key] = value;
			let state = serde_json::from_value(json).unwrap();
			assert!(!alarm_access_ready(&state), "{key} must be confirmed");
			assert!(!render(state).contains("Sleep alarm access is enabled"));
		}
	}
	let mut blocked = ready.clone();
	blocked.alarm_dnd_allowed = Some(false);
	assert!(render(blocked).contains("Do Not Disturb is configured to silence alarms"));
	let mut full_screen_denied = ready.clone();
	full_screen_denied.alarm_full_screen_allowed = Some(false);
	let html = render(full_screen_denied);
	assert!(html.contains("Sleep alarm access is enabled"));
	assert!(html.contains(FULL_SCREEN_ACCESS_HINT));
	// Device metadata from an older installation must not imply DND is safe,
	// and a legacy muted alarm_volume_audible field must not block readiness.
	let old = serde_json::from_str(
		r#"{"notifications_enabled":true,"exact_alarms_enabled":true,"alarm_channel_enabled":true}"#,
	)
	.unwrap();
	assert!(!alarm_access_ready(&old));
	let legacy_muted = serde_json::from_str(
		r#"{"notifications_enabled":true,"exact_alarms_enabled":true,"alarm_channel_enabled":true,"alarm_dnd_access":true,"alarm_dnd_allowed":true,"alarm_volume_audible":false}"#,
	)
	.unwrap();
	assert!(alarm_access_ready(&legacy_muted));
}

#[test]
fn settings_warn_under_the_heading_only_while_an_enabled_alarm_lacks_access() {
	#[component]
	fn Section(enabled: bool, device: Option<crate::reminders::DeviceInfo>) -> Element {
		let config = use_signal(|| {
			let mut config = Config::default();
			config.sleep_alarms.alarms.push(Alarm {
				enabled,
				..Alarm::default()
			});
			config
		});
		rsx! { AlarmSection { config, device } }
	}
	let render = |enabled, device| dioxus_ssr::render_element(rsx! { Section { enabled, device } });
	let mut blocked = ready_device();
	blocked.alarm_dnd_access = Some(false);
	blocked.alarm_dnd_allowed = Some(false);
	let html = render(true, Some(blocked.clone()));
	save_preview("list-warning.html", &html);
	let heading = html.find("About Sleep alarms").unwrap();
	let warning = html.find("Sleep alarms may not ring").unwrap();
	assert!(
		heading < warning && warning < html.find("sleep-alarm-list").unwrap(),
		"{html}"
	);
	// Each problem says how to fix it.
	assert!(
		html.contains(
			"Allow it for Zenosyne in Android’s settings under Apps → Special app access"
		)
	);
	assert!(html.contains("Allow Alarms in Android’s Do Not Disturb or Modes settings"));
	assert!(!html.contains("Check alarm access"));
	let mut full_screen_denied = ready_device();
	full_screen_denied.alarm_full_screen_allowed = Some(false);
	let html = render(true, Some(full_screen_denied.clone()));
	assert!(html.contains("Allow full-screen alarms</button>"));
	assert!(!html.contains("Sleep alarms may not ring"));
	assert!(!render(false, Some(full_screen_denied)).contains(FULL_SCREEN_ACCESS_HINT));
	for quiet in [
		render(false, Some(blocked)),
		render(true, Some(ready_device())),
		render(true, None),
	] {
		assert!(!quiet.contains("may not ring"), "{quiet}");
	}
}

#[test]
fn the_editor_warns_too_when_the_phone_reports_a_problem() {
	#[component]
	fn Editor(device: Option<crate::reminders::DeviceInfo>) -> Element {
		rsx! {
			AlarmEditor {
				alarm: Alarm::default(),
				error: None,
				device,
				on_change: |_| {},
				on_close: |_| {},
				on_delete: |_| {},
			}
		}
	}
	let runtime = runtime();
	let _runtime = runtime.enter();
	let mut blocked = ready_device();
	blocked.alarm_dnd_allowed = Some(false);
	let editor = |device| dioxus_ssr::render_element(rsx! { Editor { device } });
	let html = editor(Some(blocked));
	save_preview("editor-warning.html", &html);
	assert!(html.contains("Sleep alarms may not ring"));
	assert!(!editor(Some(ready_device())).contains("may not ring"));
}

#[test]
fn test_alarm_turns_primary_as_stop_ringing_and_back() {
	let runtime = runtime();
	let _runtime = runtime.enter();
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	fn button() -> Element {
		rsx! { TestAlarm { id: 1 } }
	}
	let mut dom = VirtualDom::new(button);
	let mounted = dom.rebuild_to_vec();
	let press = listener(&mounted, "click", 0);
	let html = dioxus_ssr::render(&dom);
	assert!(
		html.contains("class=\"btn\"") && html.contains("Test alarm"),
		"{html}"
	);
	for (label, primary) in [("Stop ringing", true), ("Test alarm", false)] {
		dispatch(&dom, "click", press, SerializedMouseData::default());
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains(label), "{label} missing from {html}");
		assert_eq!(html.contains("btn primary"), primary, "{html}");
	}
}

#[test]
fn a_press_holds_only_until_android_agrees_or_fails_to() {
	let now = std::time::Instant::now();
	let long_ago = now - SETTLE - std::time::Duration::from_secs(1);
	assert!(!press_settled(true, now, false), "starting takes a moment");
	assert!(press_settled(true, now, true), "the test is ringing");
	assert!(!press_settled(false, now, true), "stopping takes a moment");
	assert!(press_settled(false, now, false), "the test has stopped");
	assert!(
		press_settled(true, long_ago, false),
		"the test never started"
	);
	assert!(
		press_settled(false, long_ago, true),
		"the stop never arrived"
	);
}

#[test]
fn a_ringing_alarm_shows_a_stop_bar_that_hides_at_once_when_pressed() {
	let runtime = runtime();
	let _runtime = runtime.enter();
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	fn ringing() -> bool {
		true
	}
	fn bar() -> Element {
		ringing_bar(ringing)
	}
	let mut dom = VirtualDom::new(bar);
	let mounted = dom.rebuild_to_vec();
	let html = dioxus_ssr::render(&dom);
	for part in [
		"alarm-ringing-banner",
		"role=\"alert\"",
		"Sleep alarm ringing",
		">Stop<",
	] {
		assert!(html.contains(part), "{part} missing from {html}");
	}
	save_preview("ringing-banner.html", &html);
	// The label reopens the alarm screen; the second button stops it.
	dispatch(
		&dom,
		"click",
		listener(&mounted, "click", 1),
		SerializedMouseData::default(),
	);
	dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(!html.contains("alarm-ringing-banner"), "{html}");
}

#[test]
fn nothing_ringing_leaves_no_bar() {
	let runtime = runtime();
	let _runtime = runtime.enter();
	fn quiet() -> bool {
		false
	}
	fn bar() -> Element {
		ringing_bar(quiet)
	}
	let mut dom = VirtualDom::new(bar);
	dom.rebuild_in_place();
	assert_eq!(dioxus_ssr::render(&dom), "");
}

#[test]
fn ringing_is_read_from_android_and_a_stale_file_expires() {
	let directory = tempfile::tempdir().unwrap();
	let file = directory.path().join("sleep-alarm-ringing.json");
	assert!(!ringing_at(directory.path(), 1_000), "no file, no alarm");
	std::fs::write(&file, r#"{"until": 10000}"#).unwrap();
	assert!(ringing_at(directory.path(), 9_999));
	assert!(
		!ringing_at(directory.path(), 10_000),
		"left behind by a crash"
	);
	std::fs::write(&file, "not json").unwrap();
	assert!(!ringing_at(directory.path(), 1_000));
}

#[test]
fn settings_stays_compact_and_edits_update_the_summary_through_the_popup() {
	use dioxus::html::{Code, Location, Modifiers, SerializedFormData, SerializedKeyboardData};
	let runtime = runtime();
	let _runtime = runtime.enter();

	fn settings() -> Element {
		let config = use_signal(Config::default);
		rsx! { SleepAlarms { config } }
	}
	let mut page = VirtualDom::new(settings);
	page.rebuild_in_place();
	let html = dioxus_ssr::render(&page);
	assert!(!html.contains("class=\"hint\""));
	assert!(!html.contains("<select"));

	fn preview() -> Element {
		let mut alarm = use_signal(|| Alarm {
			offset_minutes: -20,
			sound: Sound::Device {
				name: "Morning".into(),
				uri: "content://morning".into(),
			},
			volume: 25,
			..Alarm::default()
		});
		let mut editing = use_signal(|| false);
		rsx! {
			main { class: "settings-body",
				section { class: "settings-section",
					AlarmHeading {}
					div { class: "sleep-alarm-list",
						AlarmRow { alarm: alarm(), on_edit: move |_| editing.set(true) }
						AlarmRow { alarm: Alarm { id: 2, ..Alarm::default() }, on_edit: |_| {} }
						AlarmRow { alarm: Alarm { id: 3, offset_minutes: 10, enabled: false, ..Alarm::default() }, on_edit: |_| {} }
					}
					div { class: "state-actions sleep-alarm-actions", button { class: "btn primary", "Add sleep alarm" } }
				}
			}
			if editing() {
				AlarmEditor { alarm: alarm(), error: None,
					on_change: move |change: AlarmEdit| change(&mut alarm.write()),
					on_close: move |_| editing.set(false), on_delete: |_| {},
				}
			}
		}
	}
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	let mut dom = VirtualDom::new(preview);
	let rows = dom.rebuild_to_vec();
	let html = dioxus_ssr::render(&dom);
	for summary in [
		"At <em>T-20m</em>, play <em>Morning</em>",
		"At <em>T-0</em>, play <em>Mobile device default</em>",
		"At <em>T+10m</em>, play <em>Mobile device default</em>",
	] {
		assert!(html.contains(summary), "{html}");
	}
	assert!(!html.contains("role=\"dialog\""));
	assert!(!html.contains("<input"));
	save_preview("list.html", &html);
	dispatch(
		&dom,
		"click",
		labelled(&rows, "Edit At T-20m, play Morning"),
		SerializedMouseData::default(),
	);
	let editor = dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	for control in [
		"role=\"dialog\"",
		"aria-checked=\"true\"",
		"Minutes before",
		"Choose audio file…",
		"Volume · 25%",
		"Test alarm",
		"Delete",
		"Done",
	] {
		assert!(html.contains(control), "{control} missing from {html}");
	}
	// One button tests and stops; access is checked without a button, and
	// nothing warns while the phone has not reported a problem.
	for gone in ["Stop ringing", "Check alarm access", "may not ring"] {
		assert!(!html.contains(gone), "{gone} should not show: {html}");
	}
	save_preview("editor.html", &html);
	// Direction and volume changes must update the saved row immediately.
	dispatch(
		&dom,
		"change",
		labelled(&editor, "Relative to wake up"),
		SerializedFormData::new("1".into(), Vec::new()),
	);
	dom.render_immediate_to_vec();
	dispatch(
		&dom,
		"input",
		listener(&editor, "input", 0),
		SerializedFormData::new("75".into(), Vec::new()),
	);
	dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("At <em>T+20m</em>, play <em>Morning</em>"));
	assert!(html.contains("Volume · 75%"));
	// Escape keeps the edit and returns to the compact list.
	dispatch(
		&dom,
		"keydown",
		listener(&editor, "keydown", 0),
		SerializedKeyboardData::new(
			Key::Escape,
			Code::Escape,
			Location::Standard,
			false,
			Modifiers::empty(),
			false,
		),
	);
	dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(!html.contains("role=\"dialog\""));
	assert!(html.contains("At <em>T+20m</em>, play <em>Morning</em>"));
}

#[test]
fn vibration_and_fade_in_open_their_settings_and_edit_the_alarm() {
	use dioxus::html::SerializedFormData;
	let runtime = runtime();
	let _runtime = runtime.enter();
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	fn editor() -> Element {
		let mut alarm = use_signal(Alarm::default);
		let saved = format!(
			"{:?} {}",
			alarm().ringing_vibration(),
			alarm().ringing_fade_in_ms()
		);
		rsx! {
			AlarmEditor { alarm: alarm(), error: None,
				on_change: move |change: AlarmEdit| change(&mut alarm.write()),
				on_close: |_| {}, on_delete: |_| {},
			}
			p { id: "saved", "{saved}" }
		}
	}
	let mut dom = VirtualDom::new(editor);
	let mounted = dom.rebuild_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(
		html.contains("Vibrate") && html.contains("Fade-in sound"),
		"{html}"
	);
	assert!(
		!html.contains("Vibration") && !html.contains("Fade-in ·"),
		"{html}"
	);
	assert!(html.contains("None 0"), "{html}");

	dispatch(
		&dom,
		"click",
		labelled(&mounted, "Vibrate"),
		SerializedMouseData::default(),
	);
	let vibrating = dom.render_immediate_to_vec();
	dispatch(
		&dom,
		"change",
		listener(&vibrating, "change", 0),
		SerializedFormData::new("Less".into(), Vec::new()),
	);
	dom.render_immediate_to_vec();
	dispatch(
		&dom,
		"click",
		labelled(&mounted, "Fade-in sound"),
		SerializedMouseData::default(),
	);
	let fading = dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("Fade-in · 5 s"), "{html}");
	assert!(
		html.contains("min=\"1\"") && html.contains("max=\"10\"") && html.contains("step=\"0.5\""),
		"{html}"
	);
	dispatch(
		&dom,
		"input",
		listener(&fading, "input", 0),
		SerializedFormData::new("7.5".into(), Vec::new()),
	);
	dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("Fade-in · 7.5 s"), "{html}");
	assert!(html.contains("Some(Less) 7500"), "{html}");
	save_preview("editor-vibrate-fade.html", &html);
}

#[test]
fn alarm_stop_receipts_keep_the_original_date_and_time_until_a_successful_save() {
	let directory = tempfile::tempdir().unwrap();
	let date = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	// The alarm belongs to the fourth even if its offset rang after midnight.
	let at = calendar::at_clock(date + Duration::days(1), 0, 15);
	let receipt = directory.path().join("2030-11-04.json");
	let bytes = serde_json::to_vec(&serde_json::json!({"date": date, "at": at.timestamp_millis()}))
		.unwrap();
	std::fs::write(&receipt, &bytes).unwrap();
	std::fs::write(directory.path().join("unfinished.json.new"), b"partial").unwrap();
	let mut attempts = 0;
	assert!(
		consume_wakeups(directory.path(), |day, stopped| {
			assert_eq!((day, stopped), (date, at));
			attempts += 1;
			Err("offline".into())
		})
		.is_err()
	);
	assert_eq!(std::fs::read(&receipt).unwrap(), bytes);
	consume_wakeups(directory.path(), |day, stopped| {
		assert_eq!((day, stopped), (date, at));
		attempts += 1;
		Ok(())
	})
	.unwrap();
	assert!(!receipt.exists());
	consume_wakeups(directory.path(), |_, _| panic!("already consumed")).unwrap();
	assert_eq!(attempts, 2);
}

#[test]
fn multiple_alarms_keep_their_offsets_device_sounds_and_independent_volume() {
	let settings = Settings {
		always_play_all: false,
		alarms: vec![
			Alarm {
				id: 12,
				offset_minutes: -20,
				volume: 25,
				sound: Sound::Device {
					name: "Morning".into(),
					uri: "content://media/internal/audio/media/12".into(),
				},
				vibrate: true,
				vibration: Vibration::More,
				fade_in: true,
				fade_in_ms: 3_500,
				..Alarm::default()
			},
			Alarm {
				id: 13,
				offset_minutes: 0,
				volume: 50,
				..Alarm::default()
			},
			Alarm {
				id: 14,
				offset_minutes: 10,
				volume: 100,
				enabled: false,
				..Alarm::default()
			},
		],
	};
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("settings.sqlite3");
	zenosyne_core::settings::update(&path, |config: &mut Config| {
		config.sleep_alarms = settings.clone()
	})
	.unwrap();
	let read = zenosyne_core::settings::load::<Config>(&path, |_| {})
		.unwrap()
		.value
		.sleep_alarms;
	assert_eq!(read, settings);
	let plan = plan(&read, &Config::default(), vec![]);
	assert_eq!(plan["alarms"][0]["sound"]["kind"], "device");
	assert_eq!(
		plan["alarms"][0]["sound"]["uri"],
		"content://media/internal/audio/media/12"
	);
	assert_eq!(plan["alarms"][0]["volume"], 25);
	assert_eq!(plan["alarms"][1]["volume"], 50);
	assert_eq!(plan["alarms"][2]["volume"], 100);
	assert_eq!(plan["alarms"][2]["enabled"], false);
	assert_eq!(plan["alarms"][0]["vibration"], "more");
	assert_eq!(plan["alarms"][0]["fade_in_ms"], 3_500);
	// Switched off, the phone neither vibrates nor fades.
	assert!(plan["alarms"][1]["vibration"].is_null());
	assert_eq!(plan["alarms"][1]["fade_in_ms"], 0);
	assert_eq!(
		plan["alarms"]
			.as_array()
			.unwrap()
			.iter()
			.map(|a| a["offset_minutes"].as_i64().unwrap())
			.collect::<Vec<_>>(),
		[-20, 0, 10]
	);
}

#[test]
fn go_to_bed_keeps_the_wake_up_and_an_alarm_stop_cancels_remaining_alarms() {
	let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let at = |h| calendar::at_clock(day, h, 0);
	let mut event = Event {
		color: sleep::COLOR,
		details: Details {
			sleep: Some(sleep::Record::planned(day)),
			..Default::default()
		},
		..Event::new("night", "app", "Sleep", at(0), at(8))
	};
	sleep::go_to_bed(&mut event, at(1)).unwrap();
	let settings = Settings {
		alarms: vec![Alarm::default()],
		..Settings::default()
	};
	let mut config = Config::default();
	config.sleep_automations.add(SleepAnchor::Bedtime);
	config.sleep_automations.add(SleepAnchor::WakeUp);
	let running = plan(&settings, &config, vec![event.clone()]);
	assert_eq!(running["overrides"][0]["at"], at(8).timestamp_millis());
	assert_eq!(running["overrides"][0]["bedtime"], at(1).timestamp_millis());
	assert_eq!(running["overrides"][0]["finished"], false);
	assert_eq!(running["automations"][0]["anchor"], "bedtime");
	assert_eq!(running["automations"][0]["mode"], "bedtime");
	assert_eq!(running["automations"][1]["anchor"], "wake_up");
	assert_eq!(running["automations"][1]["mode"], "off");
	// As an alarm's Stop at 07:45 records it.
	event.end = at(7) + Duration::minutes(45);
	event.details.sleep.as_mut().unwrap().woke_by_alarm = true;
	let finished = plan(&settings, &config, vec![event]);
	assert_eq!(finished["overrides"][0]["finished"], true);
	assert_eq!(
		finished["overrides"][0]["at"],
		(at(7) + Duration::minutes(45)).timestamp_millis()
	);
	// The scheduled wake-up survives the Stop, so later alarms can keep it.
	assert_eq!(
		finished["overrides"][0]["planned_at"],
		running["overrides"][0]["at"]
	);
	assert_eq!(finished["always_play_all"], false);
}

#[test]
fn dated_weekday_changes_survive_the_native_plan() {
	let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let mut config = Config::default();
	sleep::set_weekday_times(
		&mut config.calendar,
		day,
		sleep::Times {
			wakeup: chrono::NaiveTime::from_hms_opt(9, 15, 0).unwrap(),
			..Default::default()
		},
	);
	let plan = plan(&Settings::default(), &config, vec![]);
	assert_eq!(plan["changes"][0]["from"], "2030-11-04");
	assert_eq!(plan["changes"][0]["weekday"], 0);
	assert_eq!(plan["changes"][0]["minute"], 555);
	assert_eq!(plan["changes"][0]["previous"], 480);
}

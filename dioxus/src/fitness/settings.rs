// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Settings tab and its pages. After FitoTrack's `ui/settings`.
//!
//! Most of it is shared by every device ([`Shared`]); what depends on the
//! phone, its sensors and folders, is not
//! ([`DeviceSettings`](zenosyne_core::fitness::DeviceSettings)).

use std::time::Duration;

use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::fitness::info::Info;
use zenosyne_core::fitness::profile::{
	Aloud, MapStyle, MapTheme, RouteStyle, RouteStyleUse, StartMode, TraceVisibility, Voice,
};
use zenosyne_core::fitness::steps::Threshold;
use zenosyne_core::fitness::units::trimmed;
use zenosyne_core::fitness::{DeviceSettings, Settings as Shared, osm, tiles};
use zenosyne_core::sealed::Token;

use super::{Screen as Over, ScreenHead, Tracker, configure, device, files, home};
use crate::editor::worker;
use crate::fan::editor::{PLUS_MENU, PLUS_MENU_NOTE};
use crate::food::widgets::{Icon, Toggle, choices, icon, parse, row, segments};

/// Where maps for the whole world can be had for nothing.
const MAPS: &str = "https://ftp-stud.hs-esslingen.de/pub/Mirrors/download.mapsforge.org/maps/v5/";
const MAPBOX_TOKENS: &str = "https://account.mapbox.com/access-tokens/";
const MAPBOX_PRICES: &str = "https://www.mapbox.com/pricing";
const FITOTRACK: &str = "https://codeberg.org/jannis/FitoTrack";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
	PlusMenu,
	Recording,
	Voice,
	Heart,
	Steps,
	Map,
	Files,
	Osm,
	About,
}

impl Page {
	fn title(self) -> &'static str {
		match self {
			Self::PlusMenu => PLUS_MENU,
			Self::Recording => "Recording",
			Self::Voice => "Announcements",
			Self::Heart => "Heart rate sensor",
			Self::Steps => "Steps",
			Self::Map => "Map and route",
			Self::Files => "Files and backups",
			Self::Osm => "OpenStreetMap",
			Self::About => "About",
		}
	}
}

/// The list the tab shows.
#[component]
pub fn Settings() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let phone = tracker.device();
	let units = tracker.units();
	let open = move |page: Page| move || tracker.open(Over::Settings(page));
	let data = tracker.data.read();
	let weight = data
		.as_ref()
		.and_then(|data| data.weight_kg)
		.map_or("Your weight, for the energy you burn".to_owned(), |kg| {
			format!("{} {}", units.weight(kg), units.weight_unit())
		});
	let count = |count: usize, one: &str, many: &str| match count {
		0 => format!("No {many} of your own"),
		1 => format!("1 {one} of your own"),
		_ => format!("{count} {many} of your own"),
	};
	let own = data.as_ref().map_or(0, |data| data.activities.own().len());
	let sets = data.as_ref().map_or(0, |data| data.intervals.len());
	rsx! {
		section { class: "food-section",
			div { class: "food-card food-list",
				{row(Icon::Person, "Me", &weight, crate::me::open)}
				{row(Icon::Run, "Activities", &count(own, "activity", "activities"), move || tracker.open(Over::Activities))}
				{row(Icon::Repeat, "Intervals", &count(sets, "set", "sets"), move || tracker.open(Over::Intervals))}
				{row(Icon::Plus, PLUS_MENU, PLUS_MENU_NOTE, open(Page::PlusMenu))}
			}
		}
		section { class: "food-section",
			div { class: "food-section-head", h3 { "Recording" } }
			div { class: "food-card food-list",
				{row(Icon::Play, Page::Recording.title(), "Start, pauses and the numbers shown", open(Page::Recording))}
				{row(Icon::Speaker, Page::Voice.title(), settings.voice.aloud.label(), open(Page::Voice))}
				{row(
					Icon::Heart,
					Page::Heart.title(),
					if phone.heart_sensor.is_empty() { "None" } else { &phone.heart_sensor_name },
					open(Page::Heart),
				)}
				{row(
					Icon::Steps,
					Page::Steps.title(),
					if phone.count_steps { "Counted all day" } else { "Not counted" },
					open(Page::Steps),
				)}
				{row(Icon::Map, Page::Map.title(), settings.map.label(), open(Page::Map))}
			}
		}
		section { class: "food-section",
			div { class: "food-section-head", h3 { "Your data" } }
			div { class: "food-card food-list",
				{row(Icon::Down, Page::Files.title(), "GPX files, backups and automatic copies", open(Page::Files))}
				{row(Icon::Upload, Page::Osm.title(), "Give routes to its mappers", open(Page::Osm))}
				{row(Icon::Info, Page::About.title(), "Where this comes from", open(Page::About))}
			}
		}
	}
}

#[component]
pub fn Screen(page: Page) -> Element {
	rsx! {
		ScreenHead { title: page.title() }
		div { class: "food-body",
			match page {
				Page::PlusMenu => rsx! { home::PlusMenu {} },
				Page::Recording => rsx! { Recording {} },
				Page::Voice => rsx! { Announcements {} },
				Page::Heart => rsx! { Heart {} },
				Page::Steps => rsx! { Steps {} },
				Page::Map => rsx! { Maps {} },
				Page::Files => rsx! { files::Files {} },
				Page::Osm => rsx! { OpenStreetMap {} },
				Page::About => rsx! { About {} },
			}
		}
	}
}

/// One of a few, in the phone's own list of choices.
pub fn select<T: Clone + PartialEq + 'static>(
	label: &str,
	note: &str,
	options: Vec<(T, String)>,
	current: &T,
	mut on_pick: impl FnMut(T) + 'static,
) -> Element {
	let at = options.iter().position(|(option, _)| option == current);
	let names: Vec<String> = options.iter().map(|(_, name)| name.clone()).collect();
	rsx! {
		label { class: "food-toggle fit-select", key: "{label}",
			span { class: "food-choice-text",
				strong { "{label}" }
				if !note.is_empty() {
					span { class: "hint", "{note}" }
				}
			}
			select {
				class: "client-input",
				onchange: move |event: FormEvent| {
					if let Some((option, _)) =
						event.value().parse::<usize>().ok().and_then(|index| options.get(index))
					{
						on_pick(option.clone());
					}
				},
				if at.is_none() {
					option { value: "", selected: true, disabled: true, "Another" }
				}
				for (index, name) in names.into_iter().enumerate() {
					option { key: "{index}", value: "{index}", selected: at == Some(index), "{name}" }
				}
			}
		}
	}
}

/// A number that is saved once it is entered.
#[component]
pub fn Number(
	label: String,
	#[props(default)] note: String,
	value: String,
	#[props(default)] unit: String,
	/// The least and the most it may be.
	range: (f64, f64),
	on_change: EventHandler<f64>,
) -> Element {
	let mut wrong = use_signal(|| false);
	let (least, most) = range;
	rsx! {
		label { class: "food-toggle fit-number",
			span { class: "food-choice-text",
				strong { "{label}" }
				if wrong() {
					span { class: "error-text", role: "alert",
						"Enter a number from {trimmed(least, 2)} to {trimmed(most, 2)}."
					}
				} else if !note.is_empty() {
					span { class: "hint", "{note}" }
				}
			}
			span { class: "food-field-box",
				input {
					class: "client-input",
					r#type: "text",
					inputmode: "decimal",
					autocomplete: "off",
					initial_value: "{value}",
					onchange: move |event| {
						let number = parse(&event.value()).filter(|number| (least..=most).contains(number));
						wrong.set(number.is_none());
						if let Some(number) = number {
							on_change.call(number);
						}
					},
				}
				if !unit.is_empty() {
					span { class: "food-field-unit", "{unit}" }
				}
			}
		}
	}
}

/// Changes one of the shared settings.
fn set<T: 'static>(tracker: Tracker, put: fn(&mut Shared, T)) -> impl FnMut(T) + Copy + 'static {
	move |value| tracker.save(|settings| put(settings, value))
}

fn set_voice<T: 'static>(tracker: Tracker, put: fn(&mut Voice, T)) -> impl FnMut(T) + Copy {
	move |value| tracker.save(|settings| put(&mut settings.voice, value))
}

fn named<T: Copy>(all: &[T], name: impl Fn(T) -> String) -> Vec<(T, String)> {
	all.iter().map(|item| (*item, name(*item))).collect()
}

/// Opens a page in the browser.
fn link(tracker: Tracker, url: &'static str, label: &str) -> Element {
	rsx! {
		button {
			class: "fit-link",
			r#type: "button",
			onclick: move |_| {
				spawn(async move {
					let opened =
						worker(move || zenosyne_core::calendar::oauth::open_in_browser(url)).await;
					if let Err(error) = opened {
						tracker.fail(error);
					}
				});
			},
			"{label}"
		}
	}
}

#[component]
fn Recording() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let phone = tracker.device();
	let mut unrestricted = use_signal(|| device::status().unrestricted);
	let seconds = |seconds: u32| match seconds {
		0 => "None".to_owned(),
		_ => format!("{seconds} s"),
	};
	rsx! {
		section { class: "food-card",
			{segments(
				"Start",
				StartMode::ALL.map(|mode| (mode, mode.label())),
				Some(settings.start),
				set(tracker, |settings, start| settings.start = start),
			)}
			{select(
				"Countdown",
				"Time to put the phone away",
				named(&[0, 3, 5, 10, 15, 30, 60], seconds),
				&settings.countdown_seconds,
				set(tracker, |settings, seconds| settings.countdown_seconds = seconds),
			)}
			Toggle {
				label: "Pause by itself",
				note: "While you stand still",
				on: settings.auto_pause,
				on_change: set(tracker, |settings, on| settings.auto_pause = on),
			}
			{select(
				"Stop by itself",
				"After standing still for this long. The workout is saved.",
				named(&[0, 5, 10, 20, 30, 60, 120], |minutes| match minutes {
					0 => "Never".into(),
					_ => format!("{minutes} min"),
				}),
				&settings.auto_stop_minutes,
				set(tracker, |settings, minutes| settings.auto_stop_minutes = minutes),
			)}
			Toggle {
				label: "Ask for a comment",
				note: "Right after a workout",
				on: settings.ask_for_comment,
				on_change: set(tracker, |settings, on| settings.ask_for_comment = on),
			}
			Toggle {
				label: "Intervals go on in pauses",
				on: settings.intervals_in_pauses,
				on_change: set(tracker, |settings, on| settings.intervals_in_pauses = on),
			}
		}
		section { class: "food-card",
			strong { "Numbers shown" }
			p { class: "hint", "Tap speed or pace to switch between them. Tap another number to choose what it shows." }
			for (index, info) in settings.recording_slots().iter().enumerate() {
				{select(
					["First", "Second", "Third", "Fourth"][index],
					"",
					named(&Info::ALL, |info| info.label().to_owned()),
					info,
					move |info| tracker.save(|settings| settings.set_recording_slot(index, info)),
				)}
			}
			Toggle {
				label: "Steady current speed",
				note: "The mean of the last seconds, as GPS makes it jump about",
				on: settings.smooth_speed,
				on_change: set(tracker, |settings, on| settings.smooth_speed = on),
			}
			if settings.smooth_speed {
				{select(
					"Mean of the last",
					"",
					named(&[5, 10, 15, 30, 60], seconds),
					&settings.speed_seconds,
					set(tracker, |settings, seconds| settings.speed_seconds = seconds),
				)}
			}
		}
		if device::RECORDS {
			section { class: "food-card",
				strong { "This phone" }
				Toggle {
					label: "Show over the lock screen",
					note: "The recording can be seen without unlocking the phone",
					on: phone.on_lock_screen,
					on_change: move |on| tracker.save_device(|phone| phone.on_lock_screen = on),
				}
				Toggle {
					label: "Zoom with the volume buttons",
					note: "On the map while recording",
					on: phone.volume_zoom,
					on_change: move |on| tracker.save_device(|phone| phone.volume_zoom = on),
				}
				if unrestricted() {
					p { class: "hint", "Android does not stop Zenosyne to save power." }
				} else {
					p { class: "hint", "Some phones stop apps in the background to save power, which would end a recording. If that happens, let Zenosyne run without limits." }
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| async move {
							if let Err(error) = device::allow("battery").await {
								tracker.fail(error);
							}
							unrestricted.set(device::status().unrestricted);
						},
						"Open the battery settings"
					}
				}
			}
		}
	}
}

#[component]
fn Announcements() -> Element {
	let tracker = use_context::<Tracker>();
	let voice = tracker.settings().voice;
	let units = tracker.units();
	let long = units.long_unit();
	let set = move |put: fn(&mut Voice, bool)| set_voice(tracker, put);
	let limit = move |label: &'static str, value: f64, put: fn(&mut Voice, f64)| {
		rsx! {
			Number {
				key: "{label}{units.speed_unit()}",
				label,
				value: trimmed(units.speed_value(value), 1),
				unit: units.speed_unit(),
				range: (0.1, 200.0),
				on_change: move |speed| {
					let speed = tracker.units().from_speed(speed);
					tracker.save(|settings| put(&mut settings.voice, speed));
				},
			}
		}
	};
	rsx! {
		section { class: "food-card",
			{segments(
				"Speak",
				Aloud::ALL.map(|aloud| (aloud, aloud.label())),
				Some(voice.aloud),
				set_voice(tracker, |voice, aloud| voice.aloud = aloud),
			)}
			p { class: "hint", "With the voice chosen in Android's text-to-speech settings. Music gets quieter meanwhile." }
			Toggle {
				label: "Quiet during calls",
				on: voice.quiet_in_calls,
				on_change: set(|voice, on| voice.quiet_in_calls = on),
			}
		}
		if voice.aloud != Aloud::Never {
			section { class: "food-card",
				strong { "How you are doing" }
				{select(
					"By time",
					"",
					named(&[0, 1, 2, 3, 5, 10, 15, 20, 30, 60], |minutes| match minutes {
						0 => "Never".into(),
						_ => format!("Every {minutes} min"),
					}),
					&voice.every_minutes,
					set_voice(tracker, |voice, minutes| voice.every_minutes = minutes),
				)}
				{select(
					"By distance",
					"",
					named(&[0.0, 0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0], move |distance| match distance {
						0.0 => "Never".into(),
						_ => format!("Every {} {long}", trimmed(distance, 2)),
					}),
					&voice.every_distance,
					set_voice(tracker, |voice, distance| voice.every_distance = distance),
				)}
				p { class: "food-field-label", "What is said" }
				div { class: "food-chips", role: "group", aria_label: "What is said",
					for info in Info::ALL {
						button {
							key: "{info.label()}",
							class: "food-chip",
							r#type: "button",
							aria_pressed: voice.say.contains(&info).to_string(),
							onclick: move |_| tracker.save(|settings| say(&mut settings.voice.say, info)),
							"{info.label()}"
						}
					}
				}
				Toggle {
					label: "Seconds in durations",
					on: voice.seconds,
					on_change: set(|voice, on| voice.seconds = on),
				}
			}
			section { class: "food-card",
				strong { "Along the way" }
				Toggle {
					label: "Start, pause and stop",
					on: voice.actions,
					on_change: set(|voice, on| voice.actions = on),
				}
				Toggle {
					label: "GPS lost and found",
					on: voice.gps,
					on_change: set(|voice, on| voice.gps = on),
				}
				Toggle {
					label: "Countdown",
					on: voice.countdown,
					on_change: set(|voice, on| voice.countdown = on),
				}
				Toggle {
					label: "Say when I am too slow",
					on: voice.warn_slow,
					on_change: set(|voice, on| voice.warn_slow = on),
				}
				if voice.warn_slow {
					{limit("Slower than", voice.slow, |voice, speed| voice.slow = speed)}
				}
				Toggle {
					label: "Say when I am too fast",
					on: voice.warn_fast,
					on_change: set(|voice, on| voice.warn_fast = on),
				}
				if voice.warn_fast {
					{limit("Faster than", voice.fast, |voice, speed| voice.fast = speed)}
				}
				if voice.warn_slow && voice.warn_fast && voice.slow >= voice.fast {
					p { class: "error-text", role: "alert", "The slower limit is not below the faster one, so you would always be too slow or too fast." }
				}
			}
		}
	}
}

/// Adds a number to what is said, in the order they are listed, or takes it
/// away.
fn say(said: &mut Vec<Info>, info: Info) {
	let wanted = !said.contains(&info);
	*said = Info::ALL
		.into_iter()
		.filter(|each| {
			if *each == info {
				wanted
			} else {
				said.contains(each)
			}
		})
		.collect();
}

/// Bluetooth, if it may be used and is on; asks for what is missing.
async fn use_bluetooth() -> Result<(), String> {
	if !device::allow("bluetooth").await?.granted {
		return Err("Android did not allow Zenosyne to look for Bluetooth devices nearby.".into());
	}
	if !device::status().bluetooth_on {
		device::allow("turn_on_bluetooth").await?;
		if !device::status().bluetooth_on {
			return Err("Bluetooth is off.".into());
		}
	}
	Ok(())
}

#[component]
fn Heart() -> Element {
	let tracker = use_context::<Tracker>();
	let phone = tracker.device();
	let status = use_hook(device::status);
	let mut scan = use_signal(|| None::<device::Scan>);
	use_drop(device::stop_scan);
	let look = move |_| async move {
		if let Err(error) = use_bluetooth().await {
			return tracker.fail(error);
		}
		if let Err(error) = device::scan() {
			return tracker.fail(error);
		}
		loop {
			let now = device::scanned();
			let done = !now.scanning;
			scan.set(Some(now));
			if done {
				break;
			}
			tokio::time::sleep(Duration::from_millis(500)).await;
		}
	};
	let choose = move |sensor: device::HeartSensor| {
		device::stop_scan();
		device::pair(&sensor.address);
		tracker.save_device(|phone| {
			phone.heart_sensor = sensor.address;
			phone.heart_sensor_name = sensor.name;
		});
	};
	if !status.has_bluetooth {
		return rsx! {
			p { class: "hint", "A chest strap or armband with Bluetooth can be used with a phone that has Bluetooth. This device cannot." }
		};
	}
	let scanning = scan().is_some_and(|scan| scan.scanning);
	rsx! {
		p { class: "hint", "Most chest straps and armbands work, and watches that can share their heart rate. The sensor is used in every workout while it is near." }
		if !phone.heart_sensor.is_empty() {
			section { class: "food-card",
				div { class: "fit-card-title",
					div {
						strong { "{phone.heart_sensor_name}" }
						span { class: "hint", "Used in your workouts" }
					}
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| choose(device::HeartSensor::default()),
						"Forget"
					}
				}
			}
		}
		if let Some(scan) = scan() {
			section { class: "food-card food-list", aria_live: "polite",
				for sensor in scan.found.iter().filter(|sensor| sensor.address != phone.heart_sensor).cloned() {
					{
						let name = if sensor.name.is_empty() { sensor.address.clone() } else { sensor.name.clone() };
						rsx! {
							button {
								key: "{sensor.address}",
								class: "food-row",
								r#type: "button",
								onclick: move |_| choose(sensor.clone()),
								span { class: "food-chip-icon", {icon(Icon::Heart, 22)} }
								span { class: "food-row-text", strong { "{name}" } }
							}
						}
					}
				}
				if scan.scanning {
					p { class: "hint", "Looking for sensors… Put yours on, as most only wake up then." }
				} else if !scan.failure.is_empty() {
					p { class: "error-text", role: "alert", "{scan.failure}" }
				} else if scan.found.is_empty() {
					p { class: "hint", "No sensor was found. It may be connected to another app or watch." }
				}
			}
		}
		button {
			class: "btn primary food-wide",
			r#type: "button",
			disabled: scanning,
			onclick: look,
			if scanning { "Looking…" } else { "Look for sensors" }
		}
	}
}

/// What the switch that counts steps is called, wherever it is.
const COUNT_STEPS: &str = "Count steps automatically";
const HOW_STEPS_COUNT: &str = "The phone counts your steps all day with its step sensor, which needs hardly any power. Android shows a notification while it does.";

/// Counts steps from now on, once Android allows it, or no longer.
pub fn count_steps(config: Signal<Config>, mut error: Signal<Option<String>>, on: bool) {
	spawn(async move {
		if on {
			match device::allow("steps").await {
				Ok(answer) if answer.granted => {}
				Ok(answer) => return error.set(Some(refused(&answer, "count your steps"))),
				Err(message) => return error.set(Some(message)),
			}
		}
		let saved = configure(config, |config| {
			set_counting(&mut config.fitness_device, on)
		});
		error.set(saved.err());
	});
}

/// Workouts are only recorded by themselves while steps are counted.
pub fn set_counting(phone: &mut DeviceSettings, on: bool) {
	phone.count_steps = on;
	phone.record_alone &= on;
}

/// Introduces automatic step counting during setup.
#[component]
pub(crate) fn StepCounting(
	config: Signal<Config>,
	#[props(default = device::has_step_sensor())] has_sensor: bool,
) -> Element {
	let error = use_signal(|| None::<String>);
	let on = config.read().fitness_device.count_steps;
	rsx! {
		p { "{HOW_STEPS_COUNT}" }
		if has_sensor {
			crate::sleep_alarms::Switch {
				label: COUNT_STEPS,
				on,
				on_toggle: move |()| count_steps(config, error, !on),
			}
		} else {
			p { class: "hint", "This device has no step sensor. Steps your phone counts are shown in Cardio here too." }
		}
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

/// Records walks and runs by itself, which needs the position even while the
/// app is closed.
fn record_alone(tracker: Tracker, on: bool) {
	spawn(async move {
		if on {
			for what in ["steps", "location", "background"] {
				match device::allow(what).await {
					Ok(answer) if answer.granted => {}
					Ok(answer) => {
						return tracker.fail(refused(&answer, "use your position all the time"));
					}
					Err(error) => return tracker.fail(error),
				}
			}
		}
		tracker.save_device(|phone| {
			phone.record_alone = on;
			phone.count_steps |= on;
		});
	});
}

fn refused(answer: &device::Answer, what: &str) -> String {
	if answer.for_good {
		format!(
			"Android does not let Zenosyne {what}. You can allow it in the phone's settings, under Apps."
		)
	} else {
		format!("Android did not let Zenosyne {what}.")
	}
}

#[component]
fn Steps() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let phone = tracker.device();
	let units = tracker.units();
	let status = use_hook(device::status);
	// What the goal was, for turning it on again.
	let mut before = use_signal(|| Shared::STEP_GOAL);
	rsx! {
		section { class: "food-card",
			if status.has_steps {
				Toggle {
					label: COUNT_STEPS,
					note: HOW_STEPS_COUNT,
					on: phone.count_steps,
					on_change: move |on| count_steps(tracker.config, tracker.error, on),
				}
			} else {
				p { class: "hint", "This device has no step sensor. Steps your phone counts are shown here too." }
			}
			Toggle {
				label: "Step goal",
				note: "Shows how far you are toward a number of steps each day.",
				on: settings.step_goal > 0,
				on_change: move |on| {
					let goal = tracker.settings().step_goal;
					if goal > 0 {
						before.set(goal);
					}
					tracker.save(|settings| settings.step_goal = if on { before() } else { 0 });
				},
			}
			if settings.step_goal > 0 {
				Number {
					label: "Steps a day",
					value: settings.step_goal.to_string(),
					range: (100.0, 100_000.0),
					on_change: move |goal: f64| tracker.save(|settings| settings.step_goal = goal as u32),
				}
			}
			Number {
				key: "{units.step_unit()}",
				label: "Length of a step",
				note: "For the distance of your steps. Walk 100 steps and divide the distance by 100.",
				value: trimmed(units.step(settings.step_length_m), 1),
				unit: units.step_unit(),
				range: (trimmed(units.step(0.2), 0).parse().unwrap_or(0.0), trimmed(units.step(2.5), 0).parse().unwrap_or(300.0)),
				on_change: move |step| {
					let meters = tracker.units().from_step(step);
					tracker.save(|settings| settings.step_length_m = meters);
				},
			}
		}
		if status.has_steps {
			section { class: "food-card",
				Toggle {
					label: "Record by itself",
					note: "When you walk briskly or run for a while. It works out the activity from your speed, and stops when you do.",
					on: phone.record_alone,
					on_change: move |on| record_alone(tracker, on),
				}
				if phone.record_alone {
					{segments(
						"How soon",
						Threshold::ALL.map(|threshold| (threshold, threshold.label())),
						Some(phone.threshold),
						move |threshold| tracker.save_device(|phone| phone.threshold = threshold),
					)}
					{
						let (steps, minutes) = phone.threshold.rule();
						rsx! {
							p { class: "hint", "After {minutes} minutes with more than {steps} steps each" }
						}
					}
					if settings.auto_stop_minutes == 0 {
						p { class: "error-text", "“Stop by itself” is set to never, so you would have to stop these workouts yourself." }
					}
				}
			}
		}
	}
}

/// How big a file is, in the unit people know it by.
fn bytes(size: u64) -> String {
	match size as f64 {
		size if size < 1e6 => format!("{} kB", trimmed((size / 1e3).ceil(), 0)),
		size if size < 1e9 => format!("{} MB", trimmed(size / 1e6, 1)),
		size => format!("{} GB", trimmed(size / 1e9, 1)),
	}
}

#[component]
fn Maps() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let phone = tracker.device();
	let mut cleared = use_signal(|| 0u32);
	let copies = use_resource(move || async move {
		cleared();
		worker(|| Ok(tiles::directory().map_or(0, |directory| tiles::size(&directory)))).await
	});
	let folder = use_memo(move || tracker.config.read().fitness_device.map_folder.clone());
	let maps = use_resource(move || {
		let folder = folder();
		async move {
			if folder.is_empty() {
				return Ok(Vec::new());
			}
			worker(move || device::maps(&folder)).await
		}
	});
	let choose = move |_| async move {
		match device::choose_folder().await {
			Ok(Some((uri, name))) => tracker.save_device(|phone| {
				phone.map_folder = uri;
				phone.map_folder_name = name;
			}),
			Ok(None) => {}
			Err(error) => tracker.fail(error),
		}
	};
	let ramp = |style: RouteStyle| {
		let stops: Vec<String> = (0..=12)
			.filter_map(|step| style.color(f64::from(step) / 12.0))
			.map(|color| format!("#{color:06x}"))
			.collect();
		if stops.is_empty() {
			"background:#43a047".to_owned()
		} else {
			format!("background:linear-gradient(90deg,{})", stops.join(","))
		}
	};
	let note = |style: MapStyle| match style {
		MapStyle::Standard => "The map everybody knows, over the internet",
		MapStyle::Humanitarian => "Larger names and paths, over the internet",
		MapStyle::Mapbox => "Paths, hills and contours, over the internet with your own token",
		MapStyle::Offline => "From files on this phone, without internet",
		MapStyle::Blank => "Only the route. No map server learns where you are.",
	};
	rsx! {
		section { class: "food-card",
			{choices(
				"Map",
				MapStyle::ALL.map(|style| (style, style.label(), note(style))),
				settings.map,
				set(tracker, |settings, map| settings.map = map),
			)}
			{segments(
				"Colors of the map",
				MapTheme::ALL.map(|theme| (theme, theme.label())),
				Some(settings.map_theme),
				set(tracker, |settings, theme| settings.map_theme = theme),
			)}
		}
		if settings.map == MapStyle::Mapbox {
			section { class: "food-card",
				crate::sealed_token::SealedTokenField {
					config: tracker.config,
					token: Token::Mapbox,
					id: "fitness-mapbox-token",
					label: "Mapbox access token",
					placeholder: "pk.…",
					info: "Use a public token. It is the one that searches for places and works out trips, so a change here is a change there. Set the encryption password in the app's settings, under Application, to save or unlock it. It saves as you type; clear it to remove it.",
					on_saved: move |()| {
						let mut config = tracker.config;
						config.set(crate::day::load_config());
					},
				}
				p { class: "hint",
					"Mapbox counts each square of the map it sends, and charges your account for what goes over its free monthly amount. "
					{link(tracker, MAPBOX_TOKENS, "Get a token")}
					" · "
					{link(tracker, MAPBOX_PRICES, "Prices")}
				}
			}
		}
		if settings.map == MapStyle::Offline {
			section { class: "food-card",
				strong { "Offline maps" }
				if !device::RECORDS {
					p { class: "hint", "They are drawn by the Android app only." }
				} else {
					p { class: "hint",
						"Download the map files of the places you go to, put them in one folder, and choose it. "
						{link(tracker, MAPS, "Where to get them")}
					}
					if !phone.map_folder.is_empty() {
						p { "{phone.map_folder_name}" }
						match &*maps.read() {
							Some(Ok(maps)) if maps.is_empty() => rsx! {
								p { class: "error-text", role: "alert", "There are no map files (.map) in this folder." }
							},
							Some(Ok(maps)) => rsx! {
								ul { class: "fit-maps",
									for map in maps.iter() {
										li { key: "{map}", "{map}" }
									}
								}
							},
							Some(Err(error)) => rsx! {
								p { class: "error-text", role: "alert", "{error}" }
							},
							None => rsx! { p { class: "hint", "Reading the folder…" } },
						}
					}
					button { class: "btn", r#type: "button", onclick: choose,
						if phone.map_folder.is_empty() { "Choose a folder" } else { "Choose another folder" }
					}
				}
			}
		}
		section { class: "food-card",
			strong { "Color of the route" }
			p { class: "hint", "By speed, height or another number along it" }
			{segments(
				"When",
				RouteStyleUse::ALL.map(|when| (when, when.label())),
				Some(settings.route_use),
				set(tracker, |settings, when| settings.route_use = when),
			)}
			if settings.route_use != RouteStyleUse::Never {
				div { class: "food-choices", role: "radiogroup", aria_label: "Colors",
					for style in RouteStyle::ALL {
						button {
							key: "{style.label()}",
							r#type: "button",
							role: "radio",
							aria_checked: (settings.route == style).to_string(),
							onclick: move |_| tracker.save(|settings| settings.route = style),
							span { class: "food-choice-text",
								strong { "{style.label()}" }
								span { class: "fit-ramp", style: ramp(style), "aria-hidden": "true" }
							}
							if settings.route == style {
								{icon(Icon::Check, 20)}
							}
						}
					}
				}
			}
		}
		section { class: "food-card",
			strong { "Copies of the map" }
			p { class: "hint",
				"What was looked at is kept on this device for a while, so that it need not be fetched again. "
				if let Some(Ok(size)) = copies() {
					"It takes {bytes(size)}."
				}
			}
			button {
				class: "btn",
				r#type: "button",
				disabled: !matches!(copies(), Some(Ok(1..))),
				onclick: move |_| async move {
					let done = worker(|| match tiles::directory() {
						Some(directory) => tiles::clear(&directory).map_err(|error| error.to_string()),
						None => Ok(()),
					})
					.await;
					cleared += 1;
					match done {
						Ok(()) => tracker.tell("Deleted the copies of the map"),
						Err(error) => tracker.fail(format!("Could not delete the copies: {error}")),
					}
				},
				"Delete the copies"
			}
		}
	}
}

#[component]
fn OpenStreetMap() -> Element {
	let tracker = use_context::<Tracker>();
	let settings = tracker.settings();
	let mut asked = use_signal(|| 0u32);
	let mut busy = use_signal(|| false);
	let signed_in = use_resource(move || async move {
		asked();
		worker(|| Ok(osm::is_signed_in())).await == Ok(true)
	});
	let sign_in = move |_| async move {
		busy.set(true);
		let client = tracker.settings().osm_client;
		let done = worker(move || osm::sign_in(&client)).await;
		busy.set(false);
		asked += 1;
		match done {
			Ok(()) => tracker.tell("Signed in to OpenStreetMap"),
			Err(error) => tracker.fail(error),
		}
	};
	rsx! {
		p { class: "hint", "OpenStreetMap is a map of the world made by volunteers. They trace paths from routes that people share." }
		if signed_in() == Some(true) {
			section { class: "food-card",
				div { class: "fit-card-title",
					strong { "This device is signed in" }
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| async move {
							if let Err(error) = worker(osm::sign_out).await {
								tracker.fail(error);
							}
							asked += 1;
						},
						"Sign out"
					}
				}
				p { class: "hint", "Upload a route from the menu of its workout." }
			}
		} else {
			section { class: "food-card",
				strong { "Sign in" }
				ol { class: "fit-list-numbers",
					li {
						"Register an application for yourself on OpenStreetMap. "
						{link(tracker, osm::REGISTER, "Open the page")}
					}
					li { "As its redirect address, enter " code { "{osm::REDIRECT}" } ". Leave “Confidential application” off, and allow it to read and to upload GPS traces." }
					li { "Enter the client ID it gives you here." }
				}
				label { class: "food-field",
					span { class: "food-field-label", "Client ID" }
					input {
						class: "client-input",
						r#type: "text",
						autocomplete: "off",
						autocapitalize: "off",
						spellcheck: "false",
						initial_value: "{settings.osm_client}",
						onchange: move |event| {
							let client = event.value().trim().to_owned();
							tracker.save(|settings| settings.osm_client = client);
						},
					}
				}
				button {
					class: "btn primary",
					r#type: "button",
					disabled: busy() || settings.osm_client.is_empty(),
					onclick: sign_in,
					if busy() { "Waiting for the browser…" } else { "Sign in" }
				}
			}
		}
		section { class: "food-card",
			{choices(
				"Who can see your routes",
				TraceVisibility::ALL.map(|seen| (seen, seen.label(), seen.note())),
				settings.osm_visibility,
				set(tracker, |settings, seen| settings.osm_visibility = seen),
			)}
			Toggle {
				label: "Leave out the first and last {osm::CUT_M:.0} m",
				note: "So that nobody can tell where you live",
				on: settings.osm_cut_ends,
				on_change: set(tracker, |settings, on| settings.osm_cut_ends = on),
			}
		}
	}
}

#[component]
fn About() -> Element {
	let tracker = use_context::<Tracker>();
	rsx! {
		section { class: "food-card",
			p { "Cardio is made after FitoTrack by Jannis Scheibe and everybody who helped with it. What it records, how it measures and what it says are FitoTrack's. Like FitoTrack, Zenosyne is free software under the GPL, version 3." }
			p { {link(tracker, FITOTRACK, "FitoTrack on Codeberg")} }
		}
		section { class: "food-card",
			strong { "Also in here" }
			ul { class: "fit-maps",
				li { "Maps © OpenStreetMap contributors, under the Open Database License" }
				li { "Humanitarian map by the Humanitarian OpenStreetMap Team, hosted by OpenStreetMap France" }
				li { "mapsforge, which draws offline maps, under the LGPL, version 3" }
				li { "The long list of activities and how much energy they take from OpenNutriTracker, after the Compendium of Physical Activities" }
				li { "Pictures of the activities from Material Design Icons, under the Apache License 2.0" }
				li { "Heights above the sea from the Earth Gravitational Model 1996" }
			}
		}
		section { class: "food-card",
			strong { "Where your data is" }
			p { class: "hint", "Workouts and steps stay in Zenosyne's database on your devices, and go where you sync it. Map servers see which parts of the map you look at. Nothing else is sent anywhere unless you share, upload or copy it." }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn what_is_said_keeps_its_order() {
		let mut said = vec![Info::Duration, Info::Distance];
		say(&mut said, Info::Duration);
		assert_eq!(said, [Info::Distance]);
		say(&mut said, Info::Duration);
		let order: Vec<usize> = said
			.iter()
			.map(|info| Info::ALL.iter().position(|each| each == info).unwrap())
			.collect();
		assert!(order.is_sorted() && said.len() == 2);
	}

	#[test]
	fn sizes_are_short() {
		assert_eq!(bytes(0), "0 kB");
		assert_eq!(bytes(1_200), "2 kB");
		assert_eq!(bytes(12_340_000), "12.3 MB");
	}
}

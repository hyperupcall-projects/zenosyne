// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The recording: choosing what to do, starting, watching it, pausing and
//! finishing. After FitoTrack's `ui/record`.
//!
//! The service records whether or not this is open. The buttons press those of
//! [`live`], which the service shares.

use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use dioxus::prelude::*;
use serde_json::json;
use zenosyne_core::fitness::activity::{AUTO, RUNNING};
use zenosyne_core::fitness::live::{self, Live};
use zenosyne_core::fitness::profile::StartMode;
use zenosyne_core::fitness::recorder::{Event, Options, Phase, Sensor, Setup, Signal as Gps};
use zenosyne_core::fitness::units::clock;
use zenosyne_core::fitness::{Info, Track, Workout};
use zenosyne_core::motion::Cue;

use super::{Screen, ScreenHead, Tracker, device, map, parts, settings};
use crate::food::widgets::{Dialog, Icon, choices, icon, segments};

const MAP: &str = "fit-record-map";
/// How long Finish has to be held.
const HOLD: Duration = Duration::from_millis(700);
/// The countdowns there are to choose from, in seconds.
const COUNTDOWNS: [u32; 6] = [0, 3, 5, 10, 30, 60];

/// What the next recording is to be.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Next {
	/// An activity's id, or nothing for the one done last.
	activity: String,
	/// A finished workout to go on with.
	resumed: Option<Arc<(Workout, Track)>>,
}

/// Opens the screen to record `activity`.
pub fn choose(mut tracker: Tracker, activity: String) {
	tracker.next.set(Next {
		activity,
		resumed: None,
	});
	tracker.open(Screen::Record);
}

/// Opens the screen to go on with a workout that was finished.
pub fn go_on(mut tracker: Tracker, workout: Workout, track: Track) {
	tracker.next.set(Next {
		activity: workout.activity.clone(),
		resumed: Some(Arc::new((workout, track))),
	});
	tracker.done();
	tracker.open(Screen::Record);
}

fn now() -> i64 {
	zenosyne_core::clock::utc_now().timestamp_millis()
}

/// Gets ready to record, and has the phone look for its position.
fn prepare(mut tracker: Tracker) -> Result<(), String> {
	let journal = device::journal().ok_or("There is no folder for the recording.")?;
	let next = tracker.next.peek().clone();
	let settings = tracker.settings();
	let data = tracker.data.peek();
	let data = data.as_ref().ok_or("The workouts are still being read.")?;
	let wanted = if next.activity.is_empty() {
		data.recent.first().map_or(RUNNING, String::as_str)
	} else {
		&next.activity
	};
	let resumed = next.resumed.map(|resumed| Box::new((*resumed).clone()));
	let setup = Setup {
		id: resumed
			.as_ref()
			.map_or_else(zenosyne_core::fitness::new_id, |resumed| {
				resumed.0.id.clone()
			}),
		activity: data.activities.get(wanted).clone(),
		options: Options::new(&settings, tracker.units(), data.weight_kg),
		intervals: None,
		resumed,
	};
	live::open(&journal, setup, now());
	tracker.live.set(live::look());
	device::record()
}

/// Presses one of the recording's buttons.
fn press(mut tracker: Tracker, event: Event) {
	live::press(event);
	device::poke();
	tracker.live.set(live::look());
}

/// Leads back to a recording that is under way, from the tabs.
#[component]
pub fn Banner() -> Element {
	let tracker = use_context::<Tracker>();
	let Some(live) = tracker.recording() else {
		return rsx! {};
	};
	let distance = tracker.units().distance(live.state.numbers.distance_m);
	rsx! {
		button {
			class: "food-fast-banner fit-banner",
			r#type: "button",
			"data-paused": live.state.phase.is_pause().to_string(),
			onclick: move |_| tracker.open(Screen::Record),
			i { class: "fit-dot", "aria-hidden": "true" }
			span { "{live.activity.name}" }
			span { class: "fit-banner-time", "{clock(live.state.numbers.active_ms)} · {distance}" }
			{icon(Icon::Next, 18)}
		}
	}
}

#[component]
pub fn Record() -> Element {
	let tracker = use_context::<Tracker>();
	let mut status = use_signal(device::status);
	// Whether a recording was there or was made ready since this opened. It is
	// not made ready again when it ends.
	let mut begun = use_signal(|| live::look().is_some());
	use_future(move || async move {
		while !begun() {
			tokio::time::sleep(Duration::from_secs(1)).await;
			let now = device::status();
			if *status.peek() != now {
				status.set(now);
			}
		}
	});
	use_effect(move || {
		let ready = status.with(|status| status.location && status.gps_on);
		if ready && tracker.data.read().is_some() && !*begun.peek() {
			begun.set(true);
			if let Err(error) = prepare(tracker) {
				tracker.fail(format!("Could not start listening to GPS: {error}"));
			}
		}
	});
	use_hook(|| {
		let phone = tracker.config.peek().fitness_device.clone();
		device::screen(phone.on_lock_screen, phone.volume_zoom);
	});
	use_drop(|| device::screen(false, false));
	let leave = move |()| {
		let mut live = tracker.live;
		if live::look()
			.is_some_and(|live| matches!(live.state.phase, Phase::Ready | Phase::Waiting))
		{
			live::close();
			live.set(None);
			device::poke();
		}
		tracker.back();
	};
	let live = tracker.live.read().clone();
	rsx! {
		ScreenHead {
			title: live.as_ref().map_or("Record".to_owned(), |live| {
				if live.state.phase.is_underway() {
					live.activity.name.clone()
				} else if live.resumed {
					"Go on with your workout".to_owned()
				} else {
					"Record".to_owned()
				}
			}),
			on_back: leave,
		}
		if let Some(live) = live {
			if live.state.phase.is_underway() {
				Underway { live }
			} else {
				LiveMap {}
				Status { live: live.clone() }
				match live.state.phase {
					Phase::Ready => rsx! { Before { live } },
					Phase::Waiting => rsx! { Waiting { live } },
					_ => rsx! { p { class: "hint fit-panel", role: "status", "Saving…" } },
				}
			}
		} else if !begun() {
			{gate(tracker, &status.read())}
		}
	}
}

/// What has to be allowed before anything can be recorded.
fn gate(tracker: Tracker, status: &device::Status) -> Element {
	if !device::RECORDS {
		return rsx! {
			div { class: "food-body",
				p { class: "hint", "Workouts are recorded with the phone's GPS. On a computer you can enter them by hand or import GPX files." }
			}
		};
	}
	let (title, text, button, what) = if !status.location {
		(
			"Let Zenosyne see where you are",
			"The route, distance and speed come from the phone's position. It is only looked at while you record, and stays in your database.",
			"Allow location",
			"location",
		)
	} else {
		(
			"Location is turned off",
			"Turn it on in the phone's settings to record a route.",
			"Turn on location",
			"gps",
		)
	};
	rsx! {
		div { class: "food-body",
			section { class: "food-card",
				strong { "{title}" }
				p { class: "hint", "{text}" }
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| {
						spawn(async move {
							match device::allow(what).await {
								Ok(answer) if answer.for_good && !answer.granted => {
									// Android will not ask again, so go where it can be changed.
									let _ = device::allow("app_settings").await;
								}
								Ok(_) => {}
								Err(error) => tracker.fail(error),
							}
						});
					},
					"{button}"
				}
			}
		}
	}
}

/// The map with the route so far, following the position.
#[component]
fn LiveMap(#[props(default)] glance: bool) -> Element {
	let tracker = use_context::<Tracker>();
	let mut sent = use_signal(|| 0usize);
	let settings = use_memo(move || tracker.config.read().fitness.clone());
	let first = use_hook(|| {
		let mut first = map::look(&settings.peek());
		let route = live::route(0);
		sent.set(route.len());
		first["route"] = json!(route);
		first["follow"] = true.into();
		first["directions"] = true.into();
		if let Some(live) = live::look() {
			first["color"] = live.activity.color.into();
			first["position"] = position(live.state.place, live.state.accuracy);
		}
		first
	});
	let seen = use_memo(move || {
		tracker.live.read().as_ref().map(|live| {
			(
				live.points,
				live.state.place,
				live.state.accuracy.map(f64::round),
				live.activity.color.clone(),
			)
		})
	});
	use_effect(move || {
		let Some((points, place, accuracy, color)) = seen() else {
			return;
		};
		let from = *sent.peek();
		let mut what = json!({"position": position(place, accuracy), "color": color});
		if points < from {
			what["route"] = json!(live::route(0));
		} else if points > from {
			what["more"] = json!(live::route(from));
		}
		sent.set(points);
		map::set(MAP, &what);
	});
	rsx! {
		div { class: "fit-record-map", "data-glance": glance.to_string(),
			map::Map { id: MAP, first, label: "Map with your route so far", follows: true }
			if glance {
				if let Some(live) = tracker.live.read().as_ref() {
					{map_status(&live.state)}
				}
			}
		}
	}
}

fn position(place: Option<(f64, f64)>, accuracy: Option<f64>) -> serde_json::Value {
	place.map_or(
		serde_json::Value::Null,
		|(lat, lon)| json!({"lat": lat, "lon": lon, "accuracy": accuracy}),
	)
}

/// A quiet badge for a good fix, but keep degraded states readable.
fn map_status(state: &zenosyne_core::fitness::recorder::State) -> Element {
	let (text, good) = match state.signal {
		Gps::Good => ("GPS connected", true),
		Gps::Searching => ("Looking for GPS", false),
		Gps::Weak => ("Weak GPS", false),
		Gps::Lost => ("GPS lost", false),
	};
	rsx! {
		div { class: "fit-map-status",
			span { class: "fit-gps-badge", "data-good": good.to_string(), title: "{text}", role: "status",
				{icon(Icon::Target, 15)}
				if good {
					{icon(Icon::Check, 12)}
					span { class: "fit-visually-hidden", "{text}" }
				} else { "{text}" }
			}
			if state.sensor != Sensor::None {
				span { class: "fit-gps-badge",
					{icon(Icon::Heart, 14)}
					{match state.sensor {
						Sensor::Away => "Sensor away".into(),
						Sensor::Connecting => "Connecting sensor".into(),
						_ => state.numbers.heart.map_or_else(|| "Sensor connected".into(), |bpm| format!("{bpm} bpm")),
					}}
				}
			}
		}
	}
}

/// The signal and heart rate sensor before starting.
#[component]
fn Status(live: Live) -> Element {
	let state = &live.state;
	let (gps, kind) = match state.signal {
		Gps::Searching => ("Looking for GPS", "wait"),
		Gps::Lost => ("GPS lost", "bad"),
		Gps::Weak => ("Weak GPS", "wait"),
		Gps::Good => ("GPS ready", "good"),
	};
	let detail = state
		.accuracy
		.map(|meters| format!(" ±{meters:.0} m"))
		.unwrap_or_default();
	let sensor = match state.sensor {
		Sensor::None => None,
		Sensor::Connecting => Some("Connecting".to_owned()),
		Sensor::Away => Some("Sensor away".to_owned()),
		Sensor::Connected => Some(
			state
				.numbers
				.heart
				.map_or("Connected".to_owned(), |bpm| format!("{bpm} bpm")),
		),
	};
	rsx! {
		div { class: "fit-status", role: "status",
			span { class: "fit-status-item", "data-kind": "{kind}",
				i { class: "fit-dot", "aria-hidden": "true" }
				"{gps}{detail}"
			}
			if let Some(sensor) = sensor {
				span { class: "fit-status-item", {icon(Icon::Heart, 16)} "{sensor}" }
			}
		}
	}
}

/// Before the start: what to do, and how to begin.
#[component]
fn Before(live: Live) -> Element {
	let tracker = use_context::<Tracker>();
	let mut picking = use_signal(|| false);
	let mut intervals = use_signal(|| false);
	let mut starting = use_signal(|| false);
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let settings = tracker.settings();
	let phone = tracker.device();
	let (mode, seconds) = (settings.start, settings.countdown_seconds);
	let how = match (mode, seconds) {
		(StartMode::Instant, 0) => "Starts at once".to_owned(),
		(StartMode::Instant, seconds) => format!("After {seconds} s"),
		(mode, 0) => mode.label().to_owned(),
		(mode, seconds) => format!("{}, after {seconds} s", mode.label()),
	};
	let set = data
		.intervals
		.iter()
		.find(|set| Some(&set.id) == live.intervals.as_ref());
	let sensor = if phone.heart_sensor.is_empty() {
		"Heart rate".to_owned()
	} else {
		phone.heart_sensor_name.clone()
	};
	let current = live.activity.id.clone();
	let usable: Vec<_> = data
		.intervals
		.iter()
		.filter(|set| set.is_usable())
		.cloned()
		.collect();
	rsx! {
		div { class: "fit-panel",
			if live.resumed {
				p { class: "hint", "What you record now is added to the workout you finished." }
			} else {
				button {
					class: "food-row fit-activity",
					r#type: "button",
					onclick: move |_| picking.set(true),
					{parts::badge(&live.activity, 44)}
					span { class: "food-row-text",
						strong { "{live.activity.name}" }
						span { class: "hint",
							if current == AUTO { "Worked out from your speed when you finish" } else { "Press to change" }
						}
					}
					{icon(Icon::Expand, 20)}
				}
			}
			div { class: "food-chips",
				button { class: "food-chip", r#type: "button", onclick: move |_| starting.set(true),
					{icon(Icon::Timer, 18)} "{how}"
				}
				button { class: "food-chip", r#type: "button", onclick: move |_| intervals.set(true),
					{icon(Icon::Flag, 18)}
					{set.map_or("Intervals", |set| set.name.as_str())}
				}
				button {
					class: "food-chip",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Settings(settings::Page::Heart)),
					{icon(Icon::Heart, 18)} "{sensor}"
				}
			}
			button {
				class: "btn primary fit-start",
				r#type: "button",
				onclick: move |_| {
					crate::motion::cue(Cue::Start);
					if mode == StartMode::Instant && seconds == 0 {
						press(tracker, Event::Begin);
					} else {
						press(tracker, Event::Wait { mode, seconds });
					}
				},
				{icon(Icon::Play, 22)} "Start"
			}
		}
		if picking() {
			parts::ActivityPicker {
				title: "What are you doing?",
				activities: data.activities.clone(),
				recent: data.recent.clone(),
				current: current.clone(),
				auto: true,
				on_close: move |()| picking.set(false),
				on_pick: move |id: String| {
					let mut next = tracker.next;
					let mut live = tracker.live;
					picking.set(false);
					live::choose(tracker.activity(&id));
					next.write().activity = id;
					live.set(live::look());
				},
			}
		}
		if starting() {
			Dialog { title: "How to start", on_close: move |()| starting.set(false),
				{choices(
					"When",
					StartMode::ALL.map(|mode| (mode, mode.label(), match mode {
						StartMode::Instant => "Once the countdown is over",
						StartMode::Gps => "Once the position is good enough",
						StartMode::Move => "Once the phone moves with you",
					})),
					mode,
					move |mode| tracker.save(|settings| settings.start = mode),
				)}
				p { class: "food-field-label", "Countdown in seconds" }
				{segments(
					"Countdown in seconds",
					COUNTDOWNS.into_iter().zip(["None", "3", "5", "10", "30", "60"]),
					Some(seconds),
					move |seconds| tracker.save(|settings| settings.countdown_seconds = seconds),
				)}
			}
		}
		if intervals() {
			Dialog { title: "Intervals", on_close: move |()| intervals.set(false),
				p { class: "hint", "Each interval is announced when it begins, over and over until you finish." }
				div { class: "food-choices", role: "radiogroup", aria_label: "Intervals",
					button {
						r#type: "button",
						role: "radio",
						aria_checked: set.is_none().to_string(),
						onclick: move |_| {
							press(tracker, Event::Intervals { set: None });
							intervals.set(false);
						},
						span { class: "food-choice-text", strong { "None" } }
						if set.is_none() { {icon(Icon::Check, 20)} }
					}
					for option in usable {
						button {
							key: "{option.id}",
							r#type: "button",
							role: "radio",
							aria_checked: (Some(&option.id) == live.intervals.as_ref()).to_string(),
							onclick: {
								let option = option.clone();
								move |_| {
									press(tracker, Event::Intervals { set: Some(option.clone()) });
									intervals.set(false);
								}
							},
							span { class: "food-choice-text",
								strong { "{option.name}" }
								span { class: "hint", "{option.intervals.len()} intervals, {clock(option.length_ms())}" }
							}
							if Some(&option.id) == live.intervals.as_ref() { {icon(Icon::Check, 20)} }
						}
					}
				}
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| tracker.open(Screen::Intervals),
					"Edit interval sets"
				}
			}
		}
	}
}

/// Between pressing Start and starting.
#[component]
fn Waiting(live: Live) -> Element {
	let tracker = use_context::<Tracker>();
	let text = match live.state.waiting_for {
		Some(StartMode::Gps) => "Starts once the GPS signal is good",
		Some(StartMode::Move) => "Starts once you move",
		_ => "Get ready",
	};
	rsx! {
		div { class: "fit-panel fit-waiting",
			if let Some(seconds) = live.state.countdown {
				strong { class: "fit-countdown", role: "timer", "{seconds}" }
			}
			p { "{text}" }
			div { class: "fit-buttons",
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| press(tracker, Event::Unwait),
					"Cancel"
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| press(tracker, Event::Begin),
					"Start now"
				}
			}
		}
	}
}

fn speed_partner(info: Info) -> Option<Info> {
	match info {
		Info::Speed => Some(Info::Pace),
		Info::Pace => Some(Info::Speed),
		Info::MeanSpeed => Some(Info::MeanPace),
		Info::MeanPace => Some(Info::MeanSpeed),
		_ => None,
	}
}

fn glance_info(info: Info, swapped: bool, paused: bool) -> Info {
	let info = if swapped {
		speed_partner(info).unwrap_or(info)
	} else {
		info
	};
	match (info, paused) {
		(Info::Speed, true) => Info::MeanSpeed,
		(Info::Pace, true) => Info::MeanPace,
		_ => info,
	}
}

/// The numbers and the buttons while a workout is under way.
#[component]
pub(super) fn Underway(live: Live) -> Element {
	let tracker = use_context::<Tracker>();
	let mut slot = use_signal(|| None::<usize>);
	let mut swaps = use_signal(|| [false; 4]);
	let slots = tracker.settings().recording_slots();
	let units = tracker.units();
	let state = &live.state;
	let clock_now = Local::now();
	// The service pauses by itself, and only a pause by hand is ended by hand.
	let paused = state.phase == Phase::Paused;
	rsx! {
		div { class: "food-body fit-glance",
			section { class: "fit-glance-well", aria_label: "Workout readouts",
				div { class: "fit-glance-clock",
					strong { class: "fit-time", role: "timer", aria_label: "Duration", "{clock(state.numbers.active_ms)}" }
					span { class: "hint", if state.phase.is_pause() { "{state.phase.label()}" } else { "Duration" } }
				}
				if let Some((name, left)) = &state.interval {
					p { class: "fit-interval",
						strong { "{name}" }
						// Rounded up, so that it reaches 0 as the next one begins.
						span { "{clock(*left + 999)} left" }
					}
				}
				div { class: "fit-slots",
					for (index, configured) in slots.into_iter().enumerate() {
						{
							let swapped = swaps()[index];
							let info = glance_info(configured, swapped, state.phase.is_pause());
							let next = speed_partner(info);
							let value = info.shown(&state.numbers, units, clock_now);
							let hint = next.map_or_else(|| "Show another number here".into(), |next| format!("Show {}", next.label().to_lowercase()));
							rsx! {
								button {
									key: "{index}", class: "fit-slot", r#type: "button",
									title: "{hint}", aria_label: "{info.label()}: {value}. {hint}",
									onclick: move |_| if next.is_some() { swaps.write()[index] = !swapped; } else { slot.set(Some(index)); },
									span { "{info.label()}" if next.is_some() { {icon(Icon::Repeat, 14)} } }
									strong { "{value}" }
								}
							}
						}
					}
				}
			}
			LiveMap { glance: true }
			div { class: "fit-controls",
				if paused {
					button {
						class: "btn primary fit-control",
						r#type: "button",
						onclick: move |_| {
							crate::motion::cue(Cue::Start);
							press(tracker, Event::Resume);
						},
						{icon(Icon::Play, 22)} "Resume"
					}
					Finish {}
				} else {
					button {
						class: "btn fit-control",
						r#type: "button",
						onclick: move |_| {
							crate::motion::cue(Cue::Step);
							press(tracker, Event::Pause);
						},
						{icon(Icon::Pause, 22)} "Pause"
					}
					Finish {}
				}
			}
		}
		if let Some(index) = slot() {
			{parts::options(
				"Which number?",
				Info::ALL.map(|info| (info, info.label().to_owned())),
				slots.get(index).copied(),
				move |info| {
					tracker.save(|settings| settings.set_recording_slot(index, info));
					swaps.write()[index] = false;
					slot.set(None);
				},
				move || slot.set(None),
			)}
		}
	}
}

/// Ends the workout when held. Pressed shortly, it asks, as whoever cannot
/// hold it needs another way.
#[component]
fn Finish() -> Element {
	let tracker = use_context::<Tracker>();
	let mut holding = use_signal(|| None::<u32>);
	let mut presses = use_signal(|| 0u32);
	let mut asking = use_signal(|| false);
	let mut finished = use_signal(|| false);
	let mut finish = move || {
		holding.set(None);
		asking.set(false);
		finished.set(true);
		press(tracker, Event::Stop);
	};
	rsx! {
		button {
			class: "btn fit-control fit-finish",
			r#type: "button",
			"data-holding": holding().is_some().to_string(),
			style: "--hold:{HOLD.as_millis()}ms",
			title: "Hold to finish",
			onpointerdown: move |_| {
				presses += 1;
				let this = *presses.peek();
				holding.set(Some(this));
				spawn(async move {
					tokio::time::sleep(HOLD).await;
					if *holding.peek() == Some(this) {
						finish();
					}
				});
			},
			onpointerup: move |_| holding.set(None),
			onpointercancel: move |_| holding.set(None),
			onpointerleave: move |_| holding.set(None),
			oncontextmenu: move |event| event.prevent_default(),
			onclick: move |_| {
				if !finished() {
					asking.set(true);
				}
			},
			{icon(Icon::Stop, 22)}
			span { "Finish" }
		}
		if asking() {
			parts::Confirm {
				title: "Finish the workout?",
				text: "It is saved, and you can go on with it later. Holding the button finishes without asking.",
				yes: "Finish",
				no: "Keep going",
				on_yes: move |()| finish(),
				on_no: move |()| asking.set(false),
			}
		}
	}
}

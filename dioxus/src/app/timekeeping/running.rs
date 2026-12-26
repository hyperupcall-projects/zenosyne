//! What is running, from the navbar: a button that is only there while
//! something is, and the short list it opens. Each line leads to the whole
//! clock on what it is about.
use super::*;

/// How soon an alarm has to be for it to count as running, in minutes. The
/// button's face fills up over the same hour.
const SOON: i64 = 60;

/// Something that can be running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Thing {
	Timer(u64),
	Stopwatch,
	Alarm(u64),
}

/// A timer that ran out still counts: it is there until it is stopped.
pub(super) fn running(library: &Library, alarms: &[Alarm], now: DateTime<Utc>) -> Vec<Thing> {
	let local = now.with_timezone(&Local);
	let timers = library.timers.iter().filter(|timer| timer.running());
	timers
		.map(|timer| Thing::Timer(timer.id))
		.chain(library.stopwatch.running().then_some(Thing::Stopwatch))
		.chain(
			alarms
				.iter()
				.filter(|alarm| minutes_between(local, alarm.at) <= SOON)
				.map(|alarm| Thing::Alarm(alarm.id)),
		)
		.collect()
}

/// The clock's place in the navbar, empty unless something is running.
#[component]
pub(in crate::app) fn NavbarButton(
	mut view: Signal<Option<View>>,
	/// Puts away what else the navbar has open.
	on_open: Callback<()>,
) -> Element {
	let Some(clock) = try_use_context::<Clock>() else {
		return rsx! {};
	};
	let now = use_now(|| std::time::Duration::from_secs(1));
	let alarms = use_context::<alarms::Shared>().upcoming(now.with_timezone(&Local));
	let open = view() == Some(View::Running);
	if !open && running(&clock.library.read(), &alarms, now).is_empty() {
		return rsx! {};
	}
	rsx! {
		button {
			class: "nav-tab nav-icon nav-clock",
			title: "Running now",
			aria_label: "Running now",
			aria_pressed: open.to_string(),
			aria_expanded: open.to_string(),
			aria_haspopup: "dialog",
			aria_controls: open.then_some("clock-running"),
			onclick: move |_| {
				on_open.call(());
				view.set((!open).then_some(View::Running));
			},
			NavbarIcon {}
		}
	}
}

/// The list under the button.
#[component]
pub(in crate::app) fn Running(mut view: Signal<Option<View>>) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let mut clock = use_context::<Clock>();
	let format = config.read().appearance.time_format;
	let now = use_now(move || clock.interval(true));
	let alarms = use_context::<alarms::Shared>().upcoming(now.with_timezone(&Local));
	let library = clock.library.read();
	// What was paused from here stays, so that it can be resumed.
	let mut paused = use_signal(Vec::<Thing>::new);
	let mut things = running(&library, &alarms, now);
	for thing in paused.read().iter() {
		let there = match thing {
			Thing::Timer(id) => library.timer(*id).is_some(),
			Thing::Stopwatch => !library.stopwatch.is_reset(),
			Thing::Alarm(_) => false,
		};
		if there && !things.contains(thing) {
			things.push(*thing);
		}
	}
	let nothing = things.is_empty();
	use_effect(use_reactive!(|(nothing,)| {
		if nothing {
			view.set(None);
		}
	}));
	let show = Callback::new(move |thing: Thing| {
		match thing {
			Thing::Timer(id) => {
				clock.focus.set(Some(id));
				clock.tab.set(Tab::Timer);
			}
			Thing::Stopwatch => clock.tab.set(Tab::Stopwatch),
			Thing::Alarm(id) => {
				clock.alarm.set(Some(id));
				clock.tab.set(Tab::Alarm);
			}
		}
		view.set(Some(View::Full));
	});
	let mut keep = move |thing: Thing| {
		if !paused.peek().contains(&thing) {
			paused.write().push(thing);
		}
	};
	let lines = things.into_iter().filter_map(|thing| {
		Some(match thing {
			Thing::Timer(id) => {
				let timer = library.timer(id)?;
				let (done, running) = (timer.is_done(now), timer.running());
				let control = if done {
					rsx! {
						button { class: "btn primary", onclick: move |_| clock.remove_timer(id, config), "Stop" }
					}
				} else {
					let label = if running {
						"Pause timer"
					} else {
						"Resume timer"
					};
					rsx! {
						button { class: "btn", title: label, aria_label: label,
							onclick: move |_| {
								keep(thing);
								if !running {
									crate::motion::cue(zenosyne_core::motion::Cue::TimerStart);
								}
								clock.edit_timer(id, config, Timer::toggle);
							},
							{if running { "Ⅱ" } else { "▶" }}
						}
					}
				};
				line(
					thing,
					Tab::Timer,
					model::timer_label(timer.remaining_ms(now)),
					timer_detail(timer, now, format),
					Some(timer.left(now)),
					control,
					show,
				)
			}
			Thing::Stopwatch => {
				let watch = &library.stopwatch;
				let running = watch.running();
				let label = if running {
					"Stop stopwatch"
				} else {
					"Resume stopwatch"
				};
				let mut detail = "Stopwatch".to_owned();
				if !watch.laps.is_empty() {
					detail.push_str(&format!(" · Lap {}", watch.laps.len() + 1));
				}
				if !running {
					detail.push_str(" · Stopped");
				}
				let control = rsx! {
					button { class: "btn", title: label, aria_label: label,
						onclick: move |_| {
							keep(thing);
							if !running {
								crate::motion::cue(zenosyne_core::motion::Cue::TimerStart);
							}
							clock.change(|library| library.stopwatch.toggle(Utc::now()));
						},
						{if running { "Ⅱ" } else { "▶" }}
					}
				};
				line(
					thing,
					Tab::Stopwatch,
					model::stopwatch_label(watch.elapsed_ms(now)),
					detail,
					None,
					control,
					show,
				)
			}
			Thing::Alarm(id) => {
				let alarm = alarms.iter().find(|alarm| alarm.id == id)?;
				let name = match alarm.label.trim() {
					"" => "Alarm",
					label => label,
				};
				let left = minutes_between(now.with_timezone(&Local), alarm.at).max(0) as u64;
				line(
					thing,
					Tab::Alarm,
					time_format::clock(alarm.at, format),
					format!("{name} · in {}", compact(left)),
					None,
					rsx! {},
					show,
				)
			}
		})
	});
	rsx! {
		Back { undo: move |()| view.set(None) }
		div { class: "clock-dismiss", aria_hidden: "true", onclick: move |_| view.set(None) }
		section {
			id: "clock-running", class: "clock-look clock-running", role: "dialog", aria_label: "Running now",
			onkeydown: move |event| {
				if event.key() == Key::Escape {
					event.stop_propagation();
					view.set(None);
				}
			},
			if let Some(error) = (clock.error)() { p { class: "error-text", role: "alert", "{error}" } }
			{lines}
		}
	}
}

fn line(
	thing: Thing,
	tool: Tab,
	reading: String,
	detail: String,
	left: Option<f32>,
	control: Element,
	show: Callback<Thing>,
) -> Element {
	rsx! {
		div { key: "{thing:?}", class: "clock-item {dial::class(tool)}",
			button { class: "clock-item-main clock-running-main", title: "Show in the clock",
				aria_label: "{reading}, {detail}. Show in the clock",
				onclick: move |_| show.call(thing),
				span { class: "clock-running-icon", {dial::tool_icon(tool)} }
				span { class: "clock-running-text",
					strong { class: "clock-reading", "{reading}" }
					span { "{detail}" }
					if let Some(left) = left {
						span { class: "clock-progress", style: "--left:{left};" }
					}
				}
				span { class: "clock-running-more", aria_hidden: "true", "›" }
			}
			{control}
		}
	}
}

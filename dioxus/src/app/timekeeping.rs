//! The clock's four time tools, in a panel at the bottom of the screen. Their readings come from the saved moments
//! in the shared clock model, even when the clock or the app has been closed.
mod dial;
mod running;
#[cfg(test)]
mod tests;
mod world;
pub(super) use running::{NavbarButton, Running};
pub(crate) use world::Gutter;

use super::{Session, alarms, navigation, reminders};
use crate::back::Back;
use chrono::{DateTime, Duration, Local, NaiveTime, Timelike, Utc};
use dioxus::prelude::*;
use zenosyne_core::{
	alarms::{Alarm, can_set, compact, local_at, minute_of, minutes_between},
	calendar::time_format::{self, TimeFormat},
	config::Config,
	timekeeping::{self as model, Library, Tab, Timer},
};

/// How much of the clock is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
	/// What is running, under its button in the navbar.
	Running,
	/// All of it, at the bottom of the screen.
	Full,
}

#[derive(Clone, Copy)]
struct Clock {
	library: Signal<Library>,
	error: Signal<Option<String>>,
	tab: Signal<Tab>,
	focus: Signal<Option<u64>>,
	zone: Signal<Option<u64>>,
	timer_duration: Signal<[u32; 3]>,
	timer_label: Signal<String>,
	/// The alarm the dial shows, or the next one.
	alarm: Signal<Option<u64>>,
	alarm_time: Signal<Option<[u32; 3]>>,
	alarm_label: Signal<String>,
}

impl Clock {
	fn change(mut self, edit: impl FnOnce(&mut Library)) -> bool {
		let result = (|| {
			let path = zenosyne_core::task_db::path().ok_or("The clock database is unavailable")?;
			let mut library = model::read(&path).map_err(|error| error.to_string())?;
			edit(&mut library);
			model::write(&path, &library).map_err(|error| error.to_string())?;
			Ok::<_, String>(library)
		})();
		match result {
			Ok(library) => {
				self.library.set(library);
				self.error.set(None);
				true
			}
			Err(error) => {
				self.error.set(Some(error));
				false
			}
		}
	}

	fn edit_timer(self, id: u64, config: Signal<Config>, edit: fn(&mut Timer, DateTime<Utc>)) {
		if self.change(|library| {
			if let Some(timer) = library.timer_mut(id) {
				edit(timer, Utc::now());
			}
		}) {
			reminders::republish(&config.peek());
		}
	}

	fn remove_timer(mut self, id: u64, config: Signal<Config>) {
		if self.change(|library| library.timers.retain(|timer| timer.id != id)) {
			if *self.focus.peek() == Some(id) {
				self.focus.set(None);
			}
			reminders::republish(&config.peek());
		}
	}

	/// How long until the readings change. A stopwatch counts tenths where it
	/// is on show.
	fn interval(self, stopwatch_shown: bool) -> std::time::Duration {
		if stopwatch_shown && self.library.peek().stopwatch.running() {
			std::time::Duration::from_millis(100)
		} else {
			std::time::Duration::from_secs(1)
		}
	}
}

pub(super) fn provide() {
	let saved = use_hook(|| {
		let path = zenosyne_core::task_db::path().ok_or("The clock database is unavailable")?;
		model::read(&path).map_err(|error| error.to_string())
	});
	let library = use_signal(|| saved.clone().unwrap_or_default());
	let error = use_signal(|| saved.err());
	let tab = use_signal(Tab::default);
	let focus = use_signal(|| None);
	let zone = use_signal(|| None);
	let timer_duration = use_signal(|| [0, 5, 0]);
	let timer_label = use_signal(String::new);
	let alarm = use_signal(|| None);
	let alarm_time = use_signal(|| None);
	let alarm_label = use_signal(String::new);
	use_context_provider(|| Clock {
		library,
		error,
		tab,
		focus,
		zone,
		timer_duration,
		timer_label,
		alarm,
		alarm_time,
		alarm_label,
	});
}

fn use_now(interval: impl Fn() -> std::time::Duration + Copy + 'static) -> DateTime<Utc> {
	let mut now = use_signal(Utc::now);
	use_future(move || async move {
		loop {
			tokio::time::sleep(interval()).await;
			now.set(Utc::now());
		}
	});
	now()
}

#[component]
pub(crate) fn NavbarIcon(#[props(default = 22)] size: u32) -> Element {
	let Some(clock) = try_use_context::<Clock>() else {
		return dial::navbar_icon(None, size);
	};
	let now = use_now(|| std::time::Duration::from_secs(1));
	let alarms = use_context::<alarms::Shared>().upcoming(now.with_timezone(&Local));
	let library = clock.library.read();
	let sweep = if library
		.timers
		.iter()
		.any(|timer| timer.running() && timer.is_done(now))
	{
		Some(1.0)
	} else {
		library.sweep(now).or_else(|| {
			alarms.first().map(|alarm| {
				let minutes = minutes_between(now.with_timezone(&Local), alarm.at);
				(minutes as f32 / 60.0).clamp(0.04, 1.0)
			})
		})
	};
	dial::navbar_icon(sweep, size)
}

/// Which of its tools the clock is on, for what opens it on one of them.
pub(super) fn use_tab() -> Option<Signal<Tab>> {
	try_use_context::<Clock>().map(|clock| clock.tab)
}

#[component]
pub(super) fn Sheet(on_close: Callback<()>) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let mut clock = use_context::<Clock>();
	let alarm_store = use_context::<alarms::Shared>();
	let format = config.read().appearance.time_format;
	let tab = (clock.tab)();
	let now = use_now(move || clock.interval(*clock.tab.peek() == Tab::Stopwatch));
	let alarms = alarm_store.upcoming(now.with_timezone(&Local));
	let library = clock.library.read();
	let focus = (clock.focus)()
		.and_then(|id| library.timer(id))
		.or_else(|| library.timers.iter().find(|timer| timer.running()))
		.or_else(|| library.timers.first());
	let shown_alarm = (clock.alarm)()
		.and_then(|id| alarms.iter().find(|alarm| alarm.id == id))
		.or_else(|| alarms.first());
	let timer_ms = duration_ms((clock.timer_duration)());
	let reading = match tab {
		Tab::Stopwatch => dial::stopwatch(&library.stopwatch, now),
		Tab::Timer => dial::timer(focus, timer_ms, now),
		Tab::Alarm => dial::alarms(&alarms, shown_alarm, now.with_timezone(&Local), format),
		Tab::World => world::face(&library, clock, now, format),
	};
	let start_timer = use_callback(move |ms: i64| {
		let timer = Timer::new(ms, clock.timer_label.peek().trim(), Utc::now());
		let id = timer.id;
		if clock.change(|library| library.timers.push(timer)) {
			crate::motion::cue(zenosyne_core::motion::Cue::TimerStart);
			clock.focus.set(Some(id));
			clock.tab.set(Tab::Timer);
			clock.timer_label.set(String::new());
			reminders::request_permission();
			reminders::republish(&config.peek());
		}
	});
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			section {
				id: "clock-sheet", class: "modal clock-look clock-sheet", role: "dialog", aria_label: "Clock",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						event.stop_propagation();
						on_close.call(());
					}
				},
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Clock)} "Clock" }
					button { class: "modal-close", r#type: "button", title: "Close", onclick: move |_| on_close.call(()), "×" }
				}
				div { class: "clock-body",
			div { class: "clock-top",
				div { class: "clock-rail", role: "group", aria_label: "Time tools",
					for tool in Tab::ALL {
						button {
							key: "{tool.label()}", r#type: "button", class: "clock-tab {dial::class(tool)}",
							title: tool.label(), aria_label: tool.label(),
							aria_pressed: (tool == tab).to_string(),
							onclick: move |_| clock.tab.set(tool),
							{dial::tool_icon(tool)}
							span { class: "clock-tab-label", {tool.label()} }
							if match tool {
								Tab::Stopwatch => library.stopwatch.running(),
								Tab::Timer => library.timers.iter().any(Timer::running),
								Tab::Alarm => !alarms.is_empty(),
								Tab::World => false,
							} { span { class: "clock-busy", aria_label: "Active" } }
						}
					}
				}
				div { class: "clock-dial-area",
					{reading}
				}
			}
			if let Some(error) = (clock.error)() { p { class: "error-text", role: "alert", "{error}" } }
			match tab {
				Tab::Stopwatch => rsx! {
					{stopwatch(&library.stopwatch, clock)}
					{timer_presets(start_timer)}
					{stopwatch_laps(&library.stopwatch, now)}
				},
				Tab::Timer => rsx! {
					{timer_rows(&library.timers, focus.map(|timer| timer.id), clock, config, now, format)}
					{timer_presets(start_timer)}
					TimerForm { on_start: start_timer }
				},
				Tab::Alarm => rsx! { AlarmPane { shown: shown_alarm.map(|alarm| alarm.id), alarms: alarms.clone(), format } },
				Tab::World => rsx! { world::Pane { now, format } },
			}
				}
			}
		}
	}
}

fn stopwatch(watch: &model::Stopwatch, clock: Clock) -> Element {
	let running = watch.running();
	let toggle_label = if running {
		"Stop"
	} else if watch.is_reset() {
		"Start"
	} else {
		"Resume"
	};
	let toggle_class = if running { "btn danger" } else { "btn primary" };
	let lap_label = if running { "Lap" } else { "Reset" };
	rsx! {
		div { class: "clock-stopwatch-actions",
			button { class: "btn", disabled: watch.is_reset(), onclick: move |_| {
				clock.change(|library| {
					if running { library.stopwatch.lap(Utc::now()); } else { library.stopwatch.reset(); }
				});
			}, "{lap_label}" }
			button { class: toggle_class, onclick: move |_| {
				if !running {
					crate::motion::cue(zenosyne_core::motion::Cue::TimerStart);
				}
				clock.change(|library| library.stopwatch.toggle(Utc::now()));
			}, "{toggle_label}" }
		}
	}
}

fn stopwatch_laps(watch: &model::Stopwatch, now: DateTime<Utc>) -> Element {
	if !watch.running() && watch.laps.is_empty() {
		return rsx! {};
	}
	let lengths = watch.lap_lengths();
	let best = lengths.iter().min().filter(|_| lengths.len() > 1);
	let worst = lengths.iter().max().filter(|_| lengths.len() > 1);
	let rows = lengths
		.iter()
		.zip(&watch.laps)
		.enumerate()
		.rev()
		.map(|(index, (length, total))| {
			let class = if Some(length) == best {
				"best"
			} else if Some(length) == worst {
				"worst"
			} else {
				""
			};
			lap(index + 1, *length, *total, class)
		});
	rsx! {
		div { class: "clock-laps", aria_label: "Stopwatch laps",
			{lap(watch.laps.len() + 1, watch.current_lap_ms(now), watch.elapsed_ms(now), "current")}
			{rows}
		}
	}
}

fn lap(index: usize, length: i64, total: i64, class: &'static str) -> Element {
	rsx! {
		div { key: "{index}", class: "clock-lap {class}",
			span { "Lap {index}" }
			span { class: "clock-lap-length", {model::stopwatch_label(length)} }
			span { class: "clock-muted", {model::stopwatch_label(total)} }
		}
	}
}

fn timer_presets(start: Callback<i64>) -> Element {
	rsx! {
		div { class: "clock-quick",
			span { "Quick add" }
			for (minutes, label) in [(1, "1m"), (3, "3m"), (5, "5m"), (10, "10m"), (25, "25m"), (60, "1h")] {
				button { class: "btn", onclick: move |_| start.call(minutes * 60_000), "{label}" }
			}
		}
	}
}

fn timer_rows(
	timers: &[Timer],
	focused: Option<u64>,
	clock: Clock,
	config: Signal<Config>,
	now: DateTime<Utc>,
	format: TimeFormat,
) -> Element {
	rsx! {
		if !timers.is_empty() {
			div { class: "clock-list",
				for timer in timers {
					{timer_row(timer, focused, clock, config, now, format)}
				}
			}
		}
	}
}

/// What a timer is called and how it is doing.
fn timer_detail(timer: &Timer, now: DateTime<Utc>, format: TimeFormat) -> String {
	let status = match timer.ends_at() {
		_ if timer.is_done(now) => "Time's up".to_owned(),
		Some(at) => format!(
			"Ends {}",
			time_format::clock(at.with_timezone(&Local), format)
		),
		None => "Paused".to_owned(),
	};
	match timer.label.trim() {
		"" => status,
		label => format!("{label} · {status}"),
	}
}

fn timer_row(
	timer: &Timer,
	focused: Option<u64>,
	mut clock: Clock,
	config: Signal<Config>,
	now: DateTime<Utc>,
	format: TimeFormat,
) -> Element {
	let id = timer.id;
	let done = timer.is_done(now);
	let running = timer.running();
	let detail = timer_detail(timer, now, format);
	let share = timer.left(now);
	let elapsed = model::timer_label(timer.remaining_ms(now));
	let remove = move |_| clock.remove_timer(id, config);
	let update = move |edit| clock.edit_timer(id, config, edit);
	rsx! {
		div { key: "{id}", class: "clock-item clock-timer", "data-selected": (focused == Some(id)).to_string(),
			button { class: "clock-item-main", aria_pressed: (focused == Some(id)).to_string(),
				onclick: move |_| clock.focus.set(Some(id)),
				strong { class: "clock-reading", "{elapsed}" }
				span { "{detail}" }
				span { class: "clock-progress", style: "--left:{share};" }
			}
			if done { button { class: "btn primary", onclick: remove, "Stop" } }
			button { class: "btn", aria_label: "Add one minute", onclick: move |_| update(|timer, now| timer.extend(60_000, now)), "+1m" }
			if !done {
				button { class: "btn", title: if running { "Pause timer" } else { "Resume timer" },
					aria_label: if running { "Pause timer" } else { "Resume timer" },
					onclick: move |_| {
						if !running {
							crate::motion::cue(zenosyne_core::motion::Cue::TimerStart);
						}
						update(Timer::toggle);
					}, {if running { "Ⅱ" } else { "▶" }}
				}
				button { class: "btn", aria_label: "Remove timer", onclick: remove, "×" }
			}
		}
	}
}

fn duration_ms([hours, minutes, seconds]: [u32; 3]) -> i64 {
	i64::from(hours * 3600 + minutes * 60 + seconds) * 1000
}

#[component]
fn TimerForm(on_start: Callback<i64>) -> Element {
	let Clock {
		timer_duration: mut duration,
		timer_label: mut label,
		..
	} = use_context::<Clock>();
	let values = duration();
	let ms = duration_ms(values);
	rsx! {
		form { class: "clock-form", onsubmit: move |event| {
			event.prevent_default();
			if ms > 0 { on_start.call(ms); }
		},
			dial::Picker { values, alarm: false, format: TimeFormat::TwentyFourHour,
				on_change: move |values| duration.set(values) }
			div { class: "clock-form-row",
				input { class: "client-input", aria_label: "Timer label", placeholder: "Label", value: "{label}",
					oninput: move |event| label.set(event.value()) }
				button { class: "btn primary", r#type: "submit", disabled: ms == 0, "Start" }
			}
		}
	}
}

#[component]
fn AlarmPane(alarms: Vec<Alarm>, shown: Option<u64>, format: TimeFormat) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let store = use_context::<alarms::Shared>();
	let mut error = use_signal(|| None::<String>);
	let Clock {
		alarm_time: mut time,
		alarm_label: mut label,
		..
	} = use_context::<Clock>();
	let local = Local::now();
	let values = time().unwrap_or([(local.hour() + 1) % 24, 0, 0]);
	let begin_alarm = navigation::use_begin_alarm();
	let can_place = try_use_context::<super::calendar_state::DayData>()
		.is_some_and(|data| data.snapshot.read().is_some());
	let mut set = move |at: Option<DateTime<Local>>| {
		let result = at
			.ok_or_else(|| "That time does not exist on this day".to_owned())
			.and_then(|at| store.set(at, label.peek().trim().to_owned(), &config.peek()));
		match result {
			Ok(()) => {
				error.set(None);
				label.set(String::new());
				time.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	};
	rsx! {
		if let Some(error) = error() { p { class: "error-text", role: "alert", "{error}" } }
		if !alarms.is_empty() {
			div { class: "clock-list",
				for alarm in alarms {
					{alarm_row(shown == Some(alarm.id), alarm, local, format, store, config, error)}
				}
			}
		}
		div { class: "clock-quick",
			span { "Quick add" }
			for (minutes, text) in [(10, "+10m"), (30, "+30m"), (60, "+1h")] {
				button { class: "btn", onclick: move |_| set(Some(minute_of(Local::now()) + Duration::minutes(minutes))), "{text}" }
			}
			if can_place {
				button { class: "btn", onclick: move |_| begin_alarm.call(()), "Pick on timeline" }
			}
		}
		form { class: "clock-form", onsubmit: move |event| {
			event.prevent_default();
			let [hour, minute, _] = values;
			let now = Local::now();
			let at = NaiveTime::from_hms_opt(hour, minute, 0).and_then(|time| {
				let day = now.date_naive();
				local_at(day, time).filter(|at| can_set(now, *at))
					.or_else(|| local_at(day.succ_opt()?, time))
			});
			set(at);
		},
			dial::Picker { alarm: true, values, format, on_change: move |values| time.set(Some(values)) }
			div { class: "clock-form-row",
				input { class: "client-input", aria_label: "Alarm label", placeholder: "Label", value: "{label}",
					oninput: move |event| label.set(event.value()) }
				button { class: "btn primary", r#type: "submit", "Set" }
			}
		}
	}
}

fn alarm_row(
	shown: bool,
	alarm: Alarm,
	now: DateTime<Local>,
	format: TimeFormat,
	store: alarms::Shared,
	config: Signal<Config>,
	mut error: Signal<Option<String>>,
) -> Element {
	let id = alarm.id;
	let reading = time_format::clock(alarm.at, format);
	let name = if alarm.label.is_empty() {
		"Alarm"
	} else {
		&alarm.label
	};
	let day = if alarm.at.date_naive() == now.date_naive() {
		"Today".into()
	} else if Some(alarm.at.date_naive()) == now.date_naive().succ_opt() {
		"Tomorrow".into()
	} else {
		alarm.at.format("%a, %b %-d").to_string()
	};
	let left = compact(minutes_between(now, alarm.at).max(0) as u64);
	rsx! {
		div { key: "{id}", class: "clock-item clock-alarm", "data-selected": shown.to_string(),
			button { class: "clock-item-main", aria_label: "Edit alarm at {reading}",
				onclick: move |_| store.open(alarm.clone()),
				strong { class: "clock-reading", "{reading}" }
				span { "{name} · {day} · in {left}" }
			}
			button { class: "btn", aria_label: "Delete alarm at {reading}", onclick: move |_| {
				error.set(store.delete(id, &config.peek()).err());
			}, "×" }
		}
	}
}

//! The desktop clock's faces and the touch controls for setting a time.
use super::*;
use std::fmt::Write;
use zenosyne_core::theme::clock_icon;

pub(super) fn class(tab: Tab) -> &'static str {
	match tab {
		Tab::Stopwatch => "clock-stopwatch",
		Tab::Timer => "clock-timer",
		Tab::Alarm => "clock-alarm",
		Tab::World => "clock-world",
	}
}

pub(super) fn navbar_icon(sweep: Option<f32>, size: u32) -> Element {
	let [x, y] = clock_icon::CENTER;
	let [crown_x, crown_y, crown_w, crown_h] = clock_icon::CROWN;
	let [neck_x, neck_y, neck_w, neck_h] = clock_icon::NECK;
	let [[shoulder_x, shoulder_y], [end_x, end_y]] = clock_icon::SHOULDER;
	let wedge = clock_icon::sweep_points(sweep).map(|points| {
		let mut path = format!("M{x} {y}");
		for [x, y] in points {
			let _ = write!(path, " L{x} {y}");
		}
		path + " Z"
	});
	rsx! {
		svg {
			class: "clock-nav-drawing", width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			rect { x: crown_x, y: crown_y, width: crown_w, height: crown_h, rx: clock_icon::CROWN_RADIUS,
				fill: "var(--more-notepad)", stroke: "none" }
			rect { x: neck_x, y: neck_y, width: neck_w, height: neck_h, fill: "var(--more-notepad)", stroke: "none" }
			line { x1: shoulder_x, y1: shoulder_y, x2: end_x, y2: end_y,
				stroke: "var(--more-notepad)", stroke_width: "2.4" }
			circle { cx: x, cy: y, r: clock_icon::FACE_RADIUS,
				fill: "var(--more-notes)", fill_opacity: "0.24", stroke_width: "1.8" }
			if let Some(wedge) = wedge {
				path { d: wedge, fill: "var(--more-braindump)", stroke: "none" }
			}
			for [[x1, y1], [x2, y2]] in clock_icon::TICKS {
				line { x1, y1, x2, y2, stroke_width: "1.4", stroke_opacity: "0.6" }
			}
			circle { cx: x, cy: y, r: "1.5", fill: "var(--more-notepad)", stroke: "none" }
		}
	}
}

pub(super) fn tool_icon(tab: Tab) -> Element {
	let path = match tab {
		Tab::Stopwatch => "M10 2.8h4m-2 0V6m0 7.5V9.6m6-2.8 1.6-1.6",
		Tab::Timer => "M6.5 3h11m-11 18h11M8 3v3l4 4.5L16 6V3M8 21v-3l4-4.5 4 4.5v3",
		Tab::Alarm => "M12 9v4l3 2M3 6l3-3m15 3-3-3M6.5 19.5 5 21.5m12.5-2 1.5 2",
		Tab::World => {
			"M3 12h18M4.8 7.5h14.4m-14.4 9h14.4M12 3c5.4 5 5.4 13 0 18-5.4-5-5.4-13 0-18Z"
		}
	};
	rsx! {
		svg { width: "23", height: "23", view_box: "0 0 24 24",
			"aria-hidden": "true", fill: "none", stroke: "currentColor",
			stroke_width: "1.9", stroke_linecap: "round", stroke_linejoin: "round",
			match tab {
				Tab::Stopwatch => rsx! { circle { cx: "12", cy: "13.5", r: "7.5" } },
				Tab::Alarm => rsx! { circle { cx: "12", cy: "13", r: "7.5" } },
				Tab::World => rsx! { circle { cx: "12", cy: "12", r: "9" } },
				Tab::Timer => rsx! {},
			}
			path { d: path }
		}
	}
}

const CENTER: f32 = 86.0;
const RADIUS: f32 = 80.0;

fn polar(radius: f32, turn: f32) -> (f32, f32) {
	let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
	(CENTER + radius * sin, CENTER - radius * cos)
}

fn point(radius: f32, turn: f32) -> String {
	let (x, y) = polar(radius, turn);
	format!("{x} {y}")
}

fn ring(start: f32, share: f32, color: &str, width: f32, cap: &str, opacity: f32) -> Element {
	if share <= 0.002 {
		return rsx! {};
	}
	let length = std::f32::consts::TAU * RADIUS;
	let dash = (share * length).min(length);
	let dashes = format!("{dash} {length}");
	let transform = format!("rotate({} {CENTER} {CENTER})", start * 360.0 - 90.0);
	rsx! {
		circle { cx: CENTER, cy: CENTER, r: RADIUS, fill: "none", stroke: "{color}",
			stroke_width: width, stroke_linecap: "{cap}", stroke_opacity: opacity,
			stroke_dasharray: "{dashes}", transform }
	}
}

fn ticks(count: u32, major: u32, radius: f32) -> Element {
	rsx! {
		g { stroke: "var(--muted)",
			for tick in 0..count {
				{
					let turn = tick as f32 / count as f32;
					let (x1, y1) = polar(radius, turn);
					let (x2, y2) = polar(radius - if tick % major == 0 { 6.0 } else { 3.0 }, turn);
					rsx! { line { x1, y1, x2, y2, opacity: if tick % major == 0 { 0.9 } else { 0.45 } } }
				}
			}
		}
	}
}

fn svg(label: String, tab: Tab, contents: Element) -> Element {
	rsx! {
		svg { class: "clock-status-dial {class(tab)}", view_box: "0 0 172 172",
			role: "img", "aria-label": label, text_anchor: "middle", dominant_baseline: "central",
			{contents}
		}
	}
}

pub(super) fn stopwatch(watch: &model::Stopwatch, now: DateTime<Utc>) -> Element {
	let ms = watch.elapsed_ms(now);
	let reading = model::stopwatch_label(ms);
	progress(
		Tab::Stopwatch,
		reading,
		(ms % 60_000) as f32 / 60_000.0,
		false,
	)
}

pub(super) fn timer(timer: Option<&Timer>, draft: i64, now: DateTime<Utc>) -> Element {
	let left = timer.map_or(0.0, |timer| timer.left(now));
	let ms = timer.map_or(draft, |timer| timer.remaining_ms(now));
	progress(
		Tab::Timer,
		model::timer_label(ms),
		left,
		timer.is_some_and(|timer| timer.is_done(now)),
	)
}

fn progress(tab: Tab, reading: String, share: f32, done: bool) -> Element {
	let color = if done {
		"var(--clock-purple)"
	} else {
		"var(--tool-color)"
	};
	svg(
		reading.clone(),
		tab,
		rsx! {
			{ring(0.0, 1.0, "var(--clock-track)", 7.0, "round", 1.0)}
			{ring(0.0, if done { 1.0 } else { share }, color, 7.0, "round", 1.0)}
			{ticks(60, 5, RADIUS - 9.0)}
			text { x: CENTER, y: CENTER, class: "clock-dial-reading",
				fill: if done { color } else { "currentColor" },
				font_size: if tab == Tab::Timer { 30 } else { 26 }, "{reading}" }
		},
	)
}

fn day_face(format: TimeFormat, world: bool) -> Element {
	let day_start = 7.0 / 24.0;
	let daylight = format!(
		"M{} A{RADIUS} {RADIUS} 0 0 1 {} Z",
		point(RADIUS, day_start),
		point(RADIUS, day_start + 0.5)
	);
	rsx! {
		circle { cx: CENTER, cy: CENTER, r: RADIUS, fill: "var(--clock-night)" }
		path { d: daylight, fill: "var(--clock-day)" }
		{ring(0.0, 1.0, "var(--clock-track)", if world { 3.0 } else { 7.0 }, "round", 1.0)}
		{ticks(24, 6, RADIUS - if world { 6.0 } else { 9.0 })}
		{sky(false, 86.0, 48.0)}
		{sky(true, 86.0, 124.0)}
		for (index, (hour, short)) in [(0, "12a"), (6, "6a"), (12, "12p"), (18, "6p")].into_iter().enumerate() {
			{
				let (x, y) = polar(RADIUS - if world { 19.0 } else { 23.0 }, index as f32 / 4.0);
				let label = if format.is_24_hour() { format!("{hour:02}") } else { short.to_owned() };
				rsx! { text { x, y, fill: "var(--muted)", font_size: "9", "{label}" } }
			}
		}
	}
}

fn sky(day: bool, x: f32, y: f32) -> Element {
	let transform = format!("translate({x} {y})");
	rsx! {
		g { transform,
			if day {
				circle { r: "4", fill: "var(--clock-sun)" }
				path { d: "M-9 0h2M7 0h2M0-9v2M0 7v2M-6.4-6.4l1.4 1.4M5 5l1.4 1.4M6.4-6.4L5-5M-5 5l-1.4 1.4",
					stroke: "var(--clock-sun)", stroke_linecap: "round", stroke_width: "1.3" }
			} else {
				path { d: "M4-7A8 8 0 1 0 7 5 7 7 0 0 1 4-7Z", fill: "var(--clock-moon)" }
			}
		}
	}
}

pub(super) fn day_share(time: impl Timelike) -> f32 {
	time.num_seconds_from_midnight() as f32 / 86_400.0
}

pub(super) fn alarms(alarms: &[Alarm], now: DateTime<Local>, format: TimeFormat) -> Element {
	let share = day_share(now);
	let upcoming = |alarm: &&Alarm| alarm.at - now < Duration::days(1);
	let headline = alarms.first().map_or_else(
		|| "—".into(),
		|alarm| {
			format!(
				"in {}",
				compact(minutes_between(now, alarm.at).max(0) as u64)
			)
		},
	);
	let detail = alarms.first().map_or("", |alarm| alarm.label.trim());
	let color = "var(--clock-purple)";
	let (x, y) = polar(RADIUS, share);
	svg(
		headline.clone(),
		Tab::Alarm,
		rsx! {
			{day_face(format, false)}
			if let Some(alarm) = alarms.first().filter(upcoming) {
				{ring(share, (day_share(alarm.at) - share).rem_euclid(1.0), color, 7.0, "round", 0.55)}
			}
			for alarm in alarms.iter().filter(upcoming) {
				{
					let (cx, cy) = polar(RADIUS, day_share(alarm.at));
					rsx! { circle { cx, cy, r: "4.5", fill: color, stroke: "var(--card)" } }
				}
			}
			circle { cx: x, cy: y, r: "3.5", fill: "var(--needle)" }
			text { x: CENTER, y: if detail.is_empty() { CENTER } else { CENTER - 3.0 },
				fill: color, font_size: "18", font_weight: "700", "{headline}" }
			if !detail.is_empty() {
				text { x: CENTER, y: CENTER + 15.0, fill: "var(--muted)", font_size: "10", {short(detail, 16)} }
			}
		},
	)
}

fn short(text: &str, limit: usize) -> String {
	if text.chars().count() > limit {
		text.chars().take(limit - 1).chain(['…']).collect()
	} else {
		text.to_owned()
	}
}

pub(super) fn world(
	city: &str,
	reading: &str,
	offset: &str,
	now: f32,
	arcs: &[(u16, u16, u8)],
	format: TimeFormat,
) -> Element {
	let (x1, y1) = polar(RADIUS - 8.0, now);
	let (x2, y2) = polar(RADIUS + 2.0, now);
	svg(
		format!("{city} {reading} {offset}"),
		Tab::World,
		rsx! {
			{day_face(format, true)}
			for &(start, end, color) in arcs {
				{
					let start = f32::from(start) / 1440.0;
					let end = f32::from(end) / 1440.0;
					let active = (start..end).contains(&now);
					let color = super::world::color(color);
					rsx! {
						g { class: "clock-window-arc", style: color,
							{ring(start, end - start, "var(--window-color)", if active { 7.0 } else { 5.0 },
								"butt", if active { 1.0 } else { 0.7 })}
						}
					}
				}
			}
			line { x1, y1, x2, y2, stroke: "var(--needle)", stroke_width: "2.5", stroke_linecap: "round" }
			circle { cx: x2, cy: y2, r: "3", fill: "var(--needle)" }
			if !city.is_empty() {
				text { x: CENTER, y: CENTER - 18.0, fill: "var(--muted)", font_size: "9.5", font_weight: "600",
					{short(&city.to_uppercase(), 16)} }
			}
			text { x: CENTER, y: CENTER, fill: "currentColor", font_size: "19", "{reading}" }
			if !offset.is_empty() {
				text { x: CENTER, y: CENTER + 19.0, fill: "var(--muted)", font_size: "9.5", font_weight: "600", "{offset}" }
			}
		},
	)
}

#[component]
pub(super) fn Picker(
	values: [u32; 3],
	alarm: bool,
	format: TimeFormat,
	on_change: Callback<[u32; 3]>,
) -> Element {
	let mut unit = use_signal(|| 1usize);
	let units = if alarm { 2 } else { 3 };
	let current = unit();
	let hour_base = values[0] / 12 * 12;
	let number = |value| {
		if current != 0 || alarm && format.is_24_hour() {
			format!("{value:02}")
		} else if alarm {
			format!("{:02}", (value + 11) % 12 + 1)
		} else {
			format!("{value}")
		}
	};
	let at = move |value: u32| {
		let mut selected = values;
		selected[current] = value;
		on_change.call(selected);
	};
	let step = move |delta: i32| {
		at((values[current] as i32 + delta).rem_euclid(if current == 0 { 24 } else { 60 }) as u32);
	};
	let (add, subtract) = match (alarm, current) {
		(true, 0) => ("Add hour", "Subtract hour"),
		(true, _) => ("Add minute", "Subtract minute"),
		(false, _) => ("Increase selected unit", "Decrease selected unit"),
	};
	let selected = values[current] % if current == 0 { 12 } else { 60 };
	let (hand_x, hand_y) = polar(
		62.0,
		selected as f32 / if current == 0 { 12.0 } else { 60.0 },
	);
	rsx! {
		div { class: "clock-picker",
			if alarm {
				div { class: "clock-period",
					for (hour, label) in [(0, "Day"), (12, "Night")] {
						button { key: "{label}", r#type: "button", aria_pressed: (hour_base == hour).to_string(),
							onclick: move |_| on_change.call([values[0] % 12 + hour, values[1], 0]),
							svg { width: "21", height: "21", view_box: "0 0 24 24", "aria-hidden": "true",
								{sky(hour == 0, 12.0, 12.0)} }
							"{label}"
						}
					}
				}
			}
			div { class: "clock-picker-readout",
				div { class: "clock-picker-numbers",
					if alarm {
						button { class: "clock-picker-now", r#type: "button",
							aria_label: "Set to current time", title: "Set to current time",
							onclick: move |_| {
								let now = zenosyne_core::clock::now();
								on_change.call([now.hour(), now.minute(), 0]);
							},
							svg { width: "16", height: "16", view_box: "0 0 16 16", "aria-hidden": "true",
								rect { x: "5", y: "2", width: "9", height: "12", rx: "2", fill: "none", stroke: "var(--muted)" }
								line { x1: "2.75", y1: "6", x2: "14.5", y2: "6", stroke: "#b56d71",
									stroke_width: "1.5", stroke_linecap: "round" }
								circle { cx: "2.75", cy: "6", r: "1.6", fill: "#b56d71" }
							}
						}
					}
					for index in 0..units {
						{
							let value = values[index];
							let label = match index { 0 => "Hours", 1 => "Minutes", _ => "Seconds" };
							let text = if index == 0 && alarm && !format.is_24_hour() {
								format!("{:02}", (value + 11) % 12 + 1)
							} else if index == 0 && !alarm { value.to_string() } else { format!("{value:02}") };
							rsx! {
								if index != 0 { span { ":" } }
								button { r#type: "button", aria_pressed: (index == current).to_string(),
									aria_label: "{label}: {text}", onclick: move |_| unit.set(index), "{text}" }
							}
						}
					}
				}
				div { class: "clock-step",
					button { r#type: "button", aria_label: add, title: alarm.then_some(add), onclick: move |_| step(1), "▴" }
					button { r#type: "button", aria_label: subtract, title: alarm.then_some(subtract), onclick: move |_| step(-1), "▾" }
				}
			}
			div { class: "clock-picker-dial",
				svg { view_box: "0 0 172 172", "aria-hidden": "true",
					circle { cx: CENTER, cy: CENTER, r: "84", fill: "var(--clock-picker-face)", stroke: "var(--edge)" }
					{ticks(60, 5, 80.0)}
					line { x1: CENTER, y1: CENTER, x2: hand_x, y2: hand_y, stroke: "var(--accent)", stroke_width: "2" }
					circle { cx: CENTER, cy: CENTER, r: "3", fill: "var(--accent)" }
				}
				for index in 0..12 {
					{
						let value = if current == 0 { hour_base + index } else { index * 5 };
						let (x, y) = polar(62.0, index as f32 / 12.0);
						let (x, y) = (x / 1.72, y / 1.72);
						let text = number(value);
						rsx! {
							button { key: "{index}", r#type: "button", style: "left:{x}%;top:{y}%;",
								aria_pressed: (values[current] == value).to_string(),
								onclick: move |_| {
									at(value);
									if current + 1 < units { unit.set(current + 1); }
								}, "{text}" }
						}
					}
				}
			}
		}
	}
}

//! When an item starts and ends, as the desktop editors show it: a rail from
//! a filled dot to a hollow one, each end's label, day and time beside its
//! dot, and the length between them.
//!
//! Days and times are chosen with Android's own pickers. Each chip shows its
//! value in the app's words, and a native date or time input lies invisibly
//! over it, so a tap opens the system dialog.

use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use dioxus::prelude::*;
use zenosyne_core::calendar::{self, all_day::Mode, span, time_format::TimeFormat};

/// "Nov 30", with the year only when it is not this one.
pub fn day_caption(day: NaiveDate) -> String {
	let label = calendar::month_day_label(day);
	if day.year() == zenosyne_core::clock::now().year() {
		label
	} else {
		format!("{label}, {}", day.year())
	}
}

/// "10:00 AM", "10:00 a" or "10:00": always with minutes, so a start and an
/// end read alike.
pub fn clock_caption(time: NaiveTime, format: TimeFormat) -> String {
	if format.is_24_hour() {
		return time.format("%H:%M").to_string();
	}
	let period = match (format.is_compact(), time.hour() >= 12) {
		(true, false) => "a",
		(true, true) => "p",
		(false, false) => "AM",
		(false, true) => "PM",
	};
	format!(
		"{}:{:02} {period}",
		(time.hour() + 11) % 12 + 1,
		time.minute()
	)
}

/// `start` and, when the span has one, its `length` and `end`. `all_day`
/// sits above them, in line with the days.
#[component]
pub fn TimeSpan(
	start_label: &'static str,
	start: Element,
	end_label: Option<&'static str>,
	end: Option<Element>,
	length: Option<Element>,
	all_day: Option<Element>,
) -> Element {
	// Labels share a column so the days line up.
	let width = [Some(start_label), end_label]
		.into_iter()
		.flatten()
		.map(|label| label.chars().count())
		.max()
		.unwrap_or(0) as f32
		* 0.62;
	let label_style = format!("width: {width:.2}em;");
	// What is not an end lines up with the days.
	let indent_style = format!("padding-left: calc({width:.2}em + 8px);");
	let end = end_label.zip(end);
	let start_rail = if end.is_some() {
		"span-rail span-start span-joined"
	} else {
		"span-rail span-start"
	};

	rsx! {
		div { class: "time-span",
			if let Some(all_day) = all_day {
				div { class: "span-line",
					span { class: "span-rail" }
					div { class: "span-content", style: "{indent_style}", {all_day} }
				}
			}
			div { class: "span-line",
				span { class: start_rail }
				div { class: "span-content span-point",
					span { class: "span-label", style: "{label_style}", "{start_label}" }
					div { class: "span-fields", {start} }
				}
			}
			if let Some(length) = length {
				div { class: "span-line",
					span { class: "span-rail span-through" }
					div { class: "span-content", style: "{indent_style}", {length} }
				}
			}
			if let Some((label, end)) = end {
				div { class: "span-line",
					span { class: "span-rail span-end" }
					div { class: "span-content span-point",
						span { class: "span-label", style: "{label_style}", "{label}" }
						div { class: "span-fields", {end} }
					}
				}
			}
		}
	}
}

/// A day, shown as "Nov 30" and chosen with the system date picker. An
/// empty `value` reads "Choose date".
#[component]
pub fn DateChip(
	value: String,
	label: &'static str,
	disabled: bool,
	on_change: EventHandler<String>,
) -> Element {
	let caption = calendar::deadline::parse_date(value.trim())
		.ok()
		.map(day_caption)
		.unwrap_or_else(|| "Choose date".to_owned());
	rsx! {
		div { class: if disabled { "span-chip disabled" } else { "span-chip" },
			CalendarIcon {}
			span { class: "span-chip-text", "{caption}" }
			input {
				class: "span-native",
				r#type: "date",
				aria_label: label,
				disabled,
				value: "{value}",
				onchange: move |event| on_change.call(event.value()),
			}
		}
	}
}

/// A clock time, shown in the time format from Settings and chosen with the
/// system time picker. `value` is `HH:MM`.
#[component]
pub fn TimeChip(
	value: String,
	label: &'static str,
	format: TimeFormat,
	disabled: bool,
	on_change: EventHandler<String>,
) -> Element {
	let caption = NaiveTime::parse_from_str(value.trim(), "%H:%M")
		.map(|time| clock_caption(time, format))
		.unwrap_or_else(|_| "Set time".to_owned());
	rsx! {
		div { class: if disabled { "span-chip disabled" } else { "span-chip" },
			span { class: "span-chip-text", "{caption}" }
			input {
				class: "span-native",
				r#type: "time",
				aria_label: label,
				disabled,
				value: "{value}",
				onchange: move |event| on_change.call(event.value()),
			}
		}
	}
}

/// Sets the time beside it to the current one, which `on_change` gets as
/// `HH:MM`. The day stays as it is, as with the clock's own button.
#[component]
pub fn NowButton(disabled: bool, on_change: EventHandler<String>) -> Element {
	rsx! {
		button {
			class: if disabled { "span-chip span-now disabled" } else { "span-chip span-now" },
			r#type: "button",
			aria_label: span::SET_NOW,
			title: span::SET_NOW,
			disabled,
			onclick: move |_| {
				on_change.call(zenosyne_core::clock::now().format("%H:%M").to_string());
			},
			NowIcon {}
		}
	}
}

/// A page with the calendar's line for the current time across it.
#[component]
pub fn NowIcon() -> Element {
	rsx! {
		svg { width: "16", height: "16", view_box: "0 0 16 16", "aria-hidden": "true", "focusable": "false",
			rect { x: "5", y: "2", width: "9", height: "12", rx: "2", fill: "none", stroke: "var(--muted)" }
			line { x1: "2.75", y1: "6", x2: "14.5", y2: "6", stroke: "#b56d71",
				stroke_width: "1.5", stroke_linecap: "round" }
			circle { cx: "2.75", cy: "6", r: "1.6", fill: "#b56d71" }
		}
	}
}

/// The `− 40 min +` stepper. `on_change` gets the new length in minutes,
/// which never goes past `longest`.
#[component]
pub fn Length(
	minutes: i64,
	longest: Option<i64>,
	disabled: bool,
	on_change: EventHandler<i64>,
) -> Element {
	let shorter = (!disabled && span::can_shorten(minutes)).then(|| span::step(minutes, false));
	let longer = Some(span::step(minutes, true))
		.filter(|&next| !disabled && longest.is_none_or(|longest| next <= longest));
	let label = span::label(minutes);
	rsx! {
		div { class: "span-length", role: "group", aria_label: "Length",
			button {
				class: "span-step",
				r#type: "button",
				aria_label: "Shorter",
				disabled: shorter.is_none(),
				onclick: move |_| {
					if let Some(minutes) = shorter {
						on_change.call(minutes);
					}
				},
				"−"
			}
			span { class: "span-length-text", "{label}" }
			button {
				class: "span-step",
				r#type: "button",
				aria_label: "Longer",
				disabled: longer.is_none(),
				onclick: move |_| {
					if let Some(minutes) = longer {
						on_change.call(minutes);
					}
				},
				"+"
			}
		}
	}
}

/// Resize a draft in place. The native range owns the gesture so its touch
/// behavior and accessible slider semantics work in the Android webview.
#[component]
pub fn DurationSlider(
	minutes: i64,
	#[props(default)] longest: Option<i64>,
	occupied: Vec<span::Occupied>,
	disabled: bool,
	on_change: EventHandler<i64>,
) -> Element {
	let mut anchor = use_signal(|| None::<i64>);
	let limit = span::track_limit(minutes, longest, anchor());
	let value = minutes.clamp(span::MIN_RESIZE, limit);
	let min = span::MIN_RESIZE as f64;
	let width = (limit as f64 - min).max(1.0);
	let position = |minute: f64| ((minute - min) / width).clamp(0.0, 1.0) * 100.0;
	let end = position(value as f64);
	let label = span::resize_label(minutes);
	let conflict = occupied
		.iter()
		.any(|slot| slot.overlap(minutes).is_some())
		.to_string();
	let mut adjust = move |next, finished| {
		let limit = if finished {
			span::track_limit_after_adjustment(next, limit, longest)
		} else {
			limit
		};
		if *anchor.peek() != Some(limit) {
			anchor.set(Some(limit));
		}
		on_change.call(next);
	};
	let pointer_stops = occupied.clone();
	let commit_stops = occupied.clone();
	let key_stops = occupied.clone();
	let fine = anchor().is_some() && !disabled;
	rsx! {
		div { class: "duration-resize",
			div { class: "duration-slider", "data-conflict": conflict, style: "--duration-end: {end}%",
				div { class: "duration-rail", aria_hidden: "true",
					for (i, slot) in occupied.iter().enumerate() {
						if slot.from < limit as f64 {
							span { key: "busy-{i}", class: "duration-busy", style: "left: {position(slot.from)}%; right: {100.0 - position(slot.to)}%" }
						}
					}
					span { class: "duration-fill" }
					for (i, slot) in occupied.iter().enumerate() {
						if let Some((from, to)) = slot.overlap(minutes) {
							span { key: "overlap-{i}", class: "duration-overlap", style: "left: {position(from)}%; right: {100.0 - position(to)}%" }
						}
						if slot.from > 0.0 && slot.from < limit as f64 {
							span { key: "boundary-{i}", class: "duration-boundary", "data-snapped": (value == slot.from.floor() as i64).to_string(), style: "left: {position(slot.from)}%" }
						}
					}
					span { class: "duration-handle" }
					span { class: "duration-value", style: "--duration-label-width: {label.chars().count()}ch", "{label}" }
				}
				input {
					class: "duration-input", r#type: "range", min: "{span::MIN_RESIZE}", max: "{limit}", step: "any", value: "{value}", disabled,
					aria_label: "Duration", aria_valuetext: label,
					oninput: move |event| {
						if let Ok(raw) = event.value().parse::<f64>() {
							adjust(span::snap(raw, limit, &pointer_stops), false);
						}
					},
					onchange: move |event| {
						if let Ok(raw) = event.value().parse::<f64>() {
							adjust(span::snap(raw, limit, &commit_stops), true);
						}
					},
					onkeydown: move |event| {
						let next = match event.key() {
							Key::ArrowLeft | Key::ArrowDown => span::next_stop(value, false, limit, &key_stops),
							Key::ArrowRight | Key::ArrowUp => span::next_stop(value, true, limit, &key_stops),
							Key::Home => span::MIN_RESIZE,
							Key::End => limit,
							_ => return,
						};
						event.prevent_default();
						adjust(next, true);
					},
				}
				if fine {
					div { class: "duration-fine",
						button { class: "btn", r#type: "button", aria_label: "Shorten by 1 minute", disabled: minutes <= span::MIN_RESIZE,
							onclick: move |_| adjust(minutes - 1, true), "−" }
						button { class: "btn", r#type: "button", aria_label: "Lengthen by 1 minute", disabled: longest.is_some_and(|max| minutes >= max),
							onclick: move |_| adjust(minutes + 1, true), "+" }
					}
				}
			}
		}
	}
}

/// The All-day control: one icon per mode in `modes`, side by side in a
/// track, the chosen one raised, and its name beside them.
#[component]
pub fn AllDay(
	mode: Mode,
	/// Which modes can be picked. A task is one item, so it offers only
	/// Intraday and All-day.
	#[props(default = Mode::ALL.to_vec())]
	modes: Vec<Mode>,
	disabled: bool,
	on_select: EventHandler<Mode>,
) -> Element {
	let label = mode.label();
	rsx! {
		div { class: "all-day",
			div { class: "all-day-track", role: "radiogroup", aria_label: "All-day",
				for choice in modes {
					button {
						key: "{choice.label()}",
						class: "all-day-segment",
						r#type: "button",
						role: "radio",
						aria_checked: (choice == mode).to_string(),
						aria_label: choice.label(),
						title: choice.label(),
						disabled,
						onclick: move |_| on_select.call(choice),
						span {
							class: "all-day-icon",
							aria_hidden: "true",
							dangerous_inner_html: choice.icon(),
						}
					}
				}
			}
			span { class: "all-day-label", "{label}" }
		}
	}
}

/// A calendar page, in the text color.
#[component]
pub fn CalendarIcon() -> Element {
	rsx! {
		svg {
			class: "chip-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			rect { x: "3", y: "4", width: "18", height: "18", rx: "2.5" }
			path { d: "M8 2v4M16 2v4M3 10h18" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use dioxus::core::{ElementId, Mutation, Mutations};
	use dioxus::html::{
		PlatformEventData, SerializedFormData, SerializedHtmlEventConverter, SerializedMouseData,
		set_event_converter,
	};
	use std::{any::Any, rc::Rc};

	#[test]
	fn clock_captions_follow_the_time_format_and_keep_their_minutes() {
		let time = NaiveTime::from_hms_opt(14, 0, 0).unwrap();
		assert_eq!(clock_caption(time, TimeFormat::TwelveHour), "2:00 PM");
		assert_eq!(clock_caption(time, TimeFormat::Compact), "2:00 p");
		assert_eq!(clock_caption(time, TimeFormat::TwentyFourHour), "14:00");
		let midnight = NaiveTime::from_hms_opt(0, 5, 0).unwrap();
		assert_eq!(clock_caption(midnight, TimeFormat::TwelveHour), "12:05 AM");
	}

	fn listener(edits: &Mutations, event: &str, index: usize) -> ElementId {
		edits
			.edits
			.iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name, id } if name == event => Some(*id),
				_ => None,
			})
			.nth(index)
			.unwrap()
	}

	fn dispatch(dom: &VirtualDom, name: &str, id: ElementId, data: impl Any) {
		let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
		dom.runtime()
			.handle_event(name, dioxus::core::Event::new(data, true), id);
	}

	#[test]
	fn resizing_reveals_minute_buttons_and_stripes_without_warning_text() {
		fn editor() -> Element {
			let mut minutes = use_signal(|| 40);
			rsx! {
				DurationSlider {
					minutes: minutes(),
					occupied: vec![span::Occupied { from: 47.0, to: 70.0 }],
					disabled: false,
					on_change: move |next| minutes.set(next),
				}
			}
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new(editor);
		let mounted = dom.rebuild_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("40 min"));
		assert!(!html.contains("Lengthen by 1 minute"));
		dispatch(
			&dom,
			"input",
			listener(&mounted, "input", 0),
			SerializedFormData::new("47.2".into(), Vec::new()),
		);
		let adjusted = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("47 min"));
		assert!(!html.contains("duration-overlap"));
		dispatch(
			&dom,
			"click",
			listener(&adjusted, "click", 1),
			SerializedMouseData::default(),
		);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("48 min"));
		assert!(html.contains("duration-overlap"));
		assert!(!html.contains("Overlaps"));
		assert!(!html.contains("Apply"));
		assert!(!html.contains("Cancel"));
	}

	#[test]
	fn committing_a_range_drag_extends_the_track_without_changing_its_value() {
		fn editor() -> Element {
			let mut minutes = use_signal(|| 40);
			rsx! {
				DurationSlider { minutes: minutes(), occupied: vec![], disabled: false, on_change: move |next| minutes.set(next) }
			}
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new(editor);
		let mounted = dom.rebuild_to_vec();
		for (limit, label) in [(120, "2 hr"), (150, "2 hr 30 min")] {
			dispatch(
				&dom,
				"input",
				listener(&mounted, "input", 0),
				SerializedFormData::new(limit.to_string(), Vec::new()),
			);
			dom.render_immediate_to_vec();
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(&format!("max=\"{limit}\"")));
			assert!(html.contains(&format!("value=\"{limit}\"")));
			dispatch(
				&dom,
				"change",
				listener(&mounted, "change", 0),
				SerializedFormData::new(limit.to_string(), Vec::new()),
			);
			dom.render_immediate_to_vec();
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(&format!("max=\"{}\"", limit + 30)));
			assert!(html.contains(&format!("value=\"{limit}\"")));
			assert!(html.contains(&format!("aria-valuetext=\"{label}\"")));
		}
	}
}

//! World clocks and their time intervals, shown in city time and local time.
use super::*;
use chrono::{NaiveDate, TimeZone};
use zenosyne_core::timekeeping::{Window, WindowState, Zone, ZoneTime};

fn local_midnight(day: NaiveDate) -> DateTime<Utc> {
	let midnight = day.and_time(NaiveTime::MIN);
	Local
		.from_local_datetime(&midnight)
		.earliest()
		.map_or_else(|| midnight.and_utc(), |local| local.to_utc())
}

fn clock_text(time: ZoneTime, format: TimeFormat) -> String {
	let time = NaiveTime::from_hms_opt(time.hour, time.minute, time.second).unwrap();
	time_format::clock(time, format)
}

pub(super) fn color(index: u8) -> String {
	let (light, dark) = model::WINDOW_COLORS[usize::from(index) % model::WINDOW_COLORS.len()];
	format!("--window-light:#{light:06x};--window-dark:#{dark:06x};")
}

pub(super) fn face(
	library: &Library,
	clock: Clock,
	now: DateTime<Utc>,
	format: TimeFormat,
) -> Element {
	let zone = (clock.zone)().and_then(|id| library.zone(id));
	let show = (clock.show_intervals)();
	let selected = zone
		.zip((clock.window)())
		.and_then(|(zone, id)| zone.window(id).map(|window| (zone, window)))
		.filter(|_| show);
	if selected.is_none()
		&& let Some(zone) = zone
		&& let Some(time) = model::zone_time(&zone.tz, now)
	{
		let arcs = zone
			.windows
			.iter()
			.filter(|_| show)
			.flat_map(|window| colored(model::zone_runs(window, time.weekday), window.color))
			.collect::<Vec<_>>();
		let offset = model::difference(&zone.tz, now)
			.map(|d| d.offset_label())
			.unwrap_or_default();
		return dial::world(
			&zone.city,
			&clock_text(time, format),
			&offset,
			time.minute_of_day() / 1440.0,
			&arcs,
			format,
		);
	}
	let local = now.with_timezone(&Local);
	let midnight = local_midnight(local.date_naive());
	let local_arcs = |zone: &Zone, window: &Window| {
		colored(model::local_runs(&zone.tz, window, midnight), window.color)
	};
	let arcs = match selected {
		Some((zone, window)) => local_arcs(zone, window).collect(),
		None if show => library
			.zones
			.iter()
			.flat_map(|zone| {
				zone.windows
					.iter()
					.flat_map(|window| local_arcs(zone, window))
			})
			.collect::<Vec<_>>(),
		None => Vec::new(),
	};
	dial::world(
		"",
		&time_format::clock(local, format),
		"",
		dial::day_share(local),
		&arcs,
		format,
	)
}

fn colored(runs: Vec<(u16, u16)>, color: u8) -> impl Iterator<Item = (u16, u16, u8)> {
	runs.into_iter()
		.map(move |(start, end)| (start, end, color))
}

#[component]
pub(super) fn Pane(now: DateTime<Utc>, format: TimeFormat) -> Element {
	let mut clock = use_context::<Clock>();
	let library = clock.library.read();
	let selected_zone = (clock.zone)();
	let selected_window = (clock.window)();
	let mut city = use_signal(String::new);
	let local = now.with_timezone(&Local);
	let midnight = local_midnight(local.date_naive());
	let mut choices: Vec<_> = model::CITIES
		.iter()
		.filter(|(_, tz)| !library.zones.iter().any(|zone| zone.tz == *tz))
		.filter_map(|&(city, tz)| Some((city, tz, model::difference(tz, now)?)))
		.collect();
	choices.sort_by_key(|(name, _, difference)| (difference.minutes, *name));
	rsx! {
		div { class: "clock-world-list",
			div { class: "clock-item clock-world", "data-selected": selected_zone.is_none().to_string(),
				button { class: "clock-item-main", aria_pressed: selected_zone.is_none().to_string(),
					onclick: move |_| {
						clock.zone.set(None);
						clock.window.set(None);
					},
					div { class: "clock-city",
						strong { class: "clock-reading", {time_format::clock(local, format)} }
						span { "Local" }
					}
					{band(None, None, midnight, local)}
				}
			}
			for zone in &library.zones {
				if let Some(time) = model::zone_time(&zone.tz, now) {
					{
						let id = zone.id;
						let selected = selected_zone == Some(id);
						let gutter = library.gutter_zone == Some(id);
						let window = selected.then_some(selected_window).flatten().and_then(|id| zone.window(id));
						let detail = model::difference(&zone.tz, now)
							.map(|d| format!("{} · {}", d.day_label(), d.offset_label())).unwrap_or_default();
						rsx! {
							div { key: "{id}", class: "clock-item clock-world", "data-selected": (selected && window.is_none()).to_string(),
								button { class: "clock-item-main", aria_pressed: selected.to_string(),
									onclick: move |_| {
										clock.zone.set(Some(id));
										clock.window.set(None);
									},
									div { class: "clock-city",
										strong { class: "clock-reading", {clock_text(time, format)} }
										span { "{zone.city}" small { "{detail}" } }
									}
									{band(Some(zone), window, midnight, local)}
								}
								button { class: "btn", aria_label: "Show {zone.city} in the day view",
									title: "Show in the day view", aria_pressed: gutter.to_string(),
									onclick: move |_| {
										clock.change(|library| library.gutter_zone = (!gutter).then_some(id));
									},
									svg { width: "14", height: "14", view_box: "0 0 16 16", "aria-hidden": "true",
										path { d: "M2 2h12v12H2ZM6 2v12M8 5h4M8 8h4M8 11h4", fill: "none", stroke: "currentColor", stroke_width: "1.4" } }
								}
								button { class: "btn", aria_label: "Remove {zone.city}", onclick: move |_| {
									if clock.change(|library| {
										library.zones.retain(|zone| zone.id != id);
										if library.gutter_zone == Some(id) { library.gutter_zone = None; }
									}) && selected {
										clock.zone.set(None);
										clock.window.set(None);
									}
								}, "×" }
							}
							if selected {
								Regions { key: "{id}", zone: zone.clone(), time, format, midnight }
							}
						}
					}
				}
			}
		}
		div { class: "clock-form-row",
			select { class: "client-input", aria_label: "City", value: "{city}",
				onchange: move |event| city.set(event.value()),
				option { value: "", "City" }
				for (name, tz, difference) in choices {
					option { key: "{tz}", value: "{tz}", "{difference.offset_label()} · {name}" }
				}
			}
			button { class: "btn", disabled: city.read().is_empty(), onclick: move |_| {
				let choice = city();
				if let Some(&(name, tz)) = model::CITIES.iter().find(|(_, tz)| *tz == choice) {
					let zone = Zone::new(name, tz);
					let id = zone.id;
					if clock.change(|library| library.zones.push(zone)) {
						clock.zone.set(Some(id));
						clock.window.set(None);
						city.set(String::new());
					}
				}
			}, "Add" }
		}
	}
}

fn band(
	zone: Option<&Zone>,
	window: Option<&Window>,
	midnight: DateTime<Utc>,
	local: DateTime<Local>,
) -> Element {
	let marker = dial::day_share(local) * 100.0;
	rsx! {
		span { class: "clock-band", "aria-hidden": "true",
			for hour in 0..24 {
				{
					let at = midnight + Duration::minutes(hour * 60 + 30);
					let city_hour = zone.and_then(|zone| model::zone_time(&zone.tz, at))
						.map_or(hour as u32, |time| time.hour);
					let class = if (9..17).contains(&city_hour) { "working" }
						else if (7..23).contains(&city_hour) { "awake" } else { "" };
					rsx! { span { class: "clock-band-hour {class}" } }
				}
			}
			if let Some((zone, window)) = zone.zip(window) {
				for (start, end) in model::local_runs(&zone.tz, window, midnight) {
					{
						let left = f32::from(start) / 14.4;
						let width = f32::from(end - start) / 14.4;
						rsx! { span { class: "clock-band-window", style: "left:{left}%;width:{width}%;{color(window.color)}" } }
					}
				}
			}
			span { class: "clock-band-now", style: "left:{marker}%;" }
		}
	}
}

#[component]
fn Regions(zone: Zone, time: ZoneTime, format: TimeFormat, midnight: DateTime<Utc>) -> Element {
	let mut clock = use_context::<Clock>();
	let selected = (clock.window)();
	let mut editing = use_signal(|| None::<Window>);
	let id = zone.id;
	let draft_color = (zone.windows.len() % model::WINDOW_COLORS.len()) as u8;
	rsx! {
		div { class: "clock-regions",
			for window in &zone.windows {
				{
					let window_id = window.id;
					let expanded = selected == Some(window_id);
					let draft = window.clone();
					let when = match model::window_state(window, &time) {
						WindowState::Open { left } => format!("Ends in {}", compact(left.into())),
						WindowState::Closed { opens_in } => format!("Opens in {}", compact(opens_in.into())),
					};
					let hours = range(window.start_min, window.end_min, format);
					rsx! {
						div { key: "{window_id}", class: "clock-region", style: color(window.color),
							button { class: "clock-item-main", aria_expanded: expanded.to_string(),
								onclick: move |_| clock.window.set((!expanded).then_some(window_id)),
								strong { "{window.label}" }
								span { "{hours} · {when}" }
							}
							if expanded {
								div { class: "clock-region-details",
									if !window.description.is_empty() { p { "{window.description}" } }
									for (start, end) in model::local_runs(&zone.tz, window, midnight) {
										p { "{range(start, end, format)} local" }
									}
									div { class: "clock-form-row",
										button { class: "btn", onclick: move |_| editing.set(Some(draft.clone())), "Edit" }
										button { class: "btn", onclick: move |_| {
											if clock.change(|library| {
												if let Some(zone) = library.zone_mut(id) {
													zone.windows.retain(|window| window.id != window_id);
												}
											}) {
												clock.window.set(None);
												editing.set(None);
											}
										}, "Delete" }
									}
								}
							}
						}
					}
				}
			}
			if let Some(window) = editing() {
				RegionForm { key: "{window.id}", window, on_cancel: move |_| editing.set(None),
					on_save: move |window: Window| {
						let window_id = window.id;
						if clock.change(|library| {
							if let Some(zone) = library.zone_mut(id) {
								zone.windows.retain(|item| item.id != window_id);
								zone.windows.push(window);
								zone.windows.sort_by_key(|window| window.start_min);
							}
						}) {
							clock.window.set(Some(window_id));
							editing.set(None);
						}
					}
				}
			} else {
				button { class: "btn", onclick: move |_| editing.set(Some(Window {
					id: model::new_id(), label: String::new(), description: String::new(),
					start_min: 9 * 60, end_min: 17 * 60, weekdays_only: false, color: draft_color,
				})), "Add time region" }
			}
		}
	}
}

fn wall_time(minute: u16) -> NaiveTime {
	NaiveTime::from_num_seconds_from_midnight_opt(u32::from(minute % 1440) * 60, 0).unwrap()
}

fn range(start: u16, end: u16, format: TimeFormat) -> String {
	time_format::range(wall_time(start), wall_time(end), format)
}

#[component]
fn RegionForm(window: Window, on_cancel: Callback<()>, on_save: Callback<Window>) -> Element {
	let mut draft = use_signal(|| window.clone());
	let mut start = use_signal(|| wall_time(window.start_min).format("%H:%M").to_string());
	let mut end = use_signal(|| wall_time(window.end_min).format("%H:%M").to_string());
	let mut error = use_signal(|| false);
	let minutes = |value: &str| {
		NaiveTime::parse_from_str(value, "%H:%M")
			.map(|time| (time.num_seconds_from_midnight() / 60) as u16)
	};
	rsx! {
		form { class: "clock-region-form", onsubmit: move |event| {
			event.prevent_default();
			match (minutes(&start()), minutes(&end())) {
				(Ok(from), Ok(to)) => {
					let mut window = draft();
					window.start_min = from;
					window.end_min = to;
					window.label = if window.label.trim().is_empty() { "Window".into() } else { window.label.trim().into() };
					on_save.call(window);
				}
				_ => error.set(true),
			}
		},
			if error() { p { class: "error-text", "Choose a start and end time." } }
			label { "Name" input { class: "client-input", value: "{draft.read().label}", oninput: move |e| draft.write().label = e.value() } }
			label { "Description" textarea { class: "client-input", value: "{draft.read().description}", oninput: move |e| draft.write().description = e.value() } }
			div { class: "clock-form-row",
				label { "Start" input { class: "client-input", r#type: "time", required: true, value: "{start}", oninput: move |e| start.set(e.value()) } }
				label { "End" input { class: "client-input", r#type: "time", required: true, value: "{end}", oninput: move |e| end.set(e.value()) } }
			}
			div { class: "clock-window-colors", role: "group", aria_label: "Color",
				for (index, name) in ["Orange", "Pink", "Blue", "Green", "Purple", "Teal"].into_iter().enumerate() {
					button { r#type: "button", style: color(index as u8), aria_label: name, title: name,
						aria_pressed: (draft.read().color == index as u8).to_string(),
						onclick: move |_| draft.write().color = index as u8 }
				}
			}
			label { class: "clock-intervals",
				input { r#type: "checkbox", checked: draft.read().weekdays_only, onchange: move |e| draft.write().weekdays_only = e.checked() }
				"Weekdays only"
			}
			div { class: "clock-form-row",
				button { class: "btn", r#type: "button", onclick: move |_| on_cancel.call(()), "Cancel" }
				button { class: "btn primary", r#type: "submit", "Save" }
			}
		}
	}
}

/// A separate subscriber so changing a stopwatch leaves the calendar alone.
#[component]
pub(crate) fn Gutter(day: NaiveDate, hour_start: u32, format: TimeFormat) -> Element {
	let Some(clock) = try_use_context::<Clock>() else {
		return rsx! {};
	};
	let zone = use_memo(move || {
		let library = clock.library.read();
		library.gutter_zone.and_then(|id| library.zone(id)).cloned()
	});
	let Some(zone) = zone() else {
		return rsx! {};
	};
	let start = day.and_hms_opt(hour_start, 0, 0).unwrap();
	let midnight = local_midnight(day);
	let shifted_minutes = u16::try_from(hour_start * 60).unwrap();
	let next_midnight = local_midnight(day.succ_opt().unwrap_or(day));
	let intervals = zone.windows.iter().flat_map(|window| {
		model::local_runs(&zone.tz, window, midnight)
			.into_iter()
			.filter(|&(_, end)| end > shifted_minutes)
			.map(|(start, end)| {
				(
					start.saturating_sub(shifted_minutes),
					end - shifted_minutes,
					window.color,
				)
			})
			.chain(
				model::local_runs(&zone.tz, window, next_midnight)
					.into_iter()
					.filter(|&(start, _)| start < shifted_minutes)
					.map(|(start, end)| {
						(
							start + 1440 - shifted_minutes,
							end.min(shifted_minutes) + 1440 - shifted_minutes,
							window.color,
						)
					}),
			)
	});
	rsx! {
		div { class: "clock-gutter", aria_label: "{zone.city} hours", title: "{zone.city}",
			for (from, to, shade) in intervals {
				{
					let top = f32::from(from) / 14.4;
					let height = f32::from(to - from) / 14.4;
					rsx! { span { class: "clock-gutter-window", style: "top:{top}%;height:{height}%;{color(shade)}" } }
				}
			}
			for row in 0..24u32 {
				{
					let local = start + Duration::hours(i64::from(row));
					let top = row as f32 / 24.0 * 100.0;
					let label = Local.from_local_datetime(&local).earliest()
						.and_then(|local| model::zone_time(&zone.tz, local.to_utc()))
						.map(|time| clock_text(time, format)).unwrap_or_else(|| "—".into());
					rsx! { span { class: "hour-label clock-gutter-hour", style: "top:calc({top}% + 2px);", "{label}" } }
				}
			}
		}
	}
}

//! World clocks, shown in city time and local time.
use super::*;
use chrono::{NaiveDate, TimeZone};
use zenosyne_core::timekeeping::{Zone, ZoneTime};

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

pub(super) fn face(
	library: &Library,
	clock: Clock,
	now: DateTime<Utc>,
	format: TimeFormat,
) -> Element {
	let zone = (clock.zone)().and_then(|id| library.zone(id));
	if let Some(zone) = zone
		&& let Some(time) = model::zone_time(&zone.tz, now)
	{
		let offset = model::difference(&zone.tz, now)
			.map(|d| d.offset_label())
			.unwrap_or_default();
		return dial::world(
			&zone.city,
			&clock_text(time, format),
			&offset,
			time.minute_of_day() / 1440.0,
			format,
		);
	}
	let local = now.with_timezone(&Local);
	dial::world(
		"",
		&time_format::clock(local, format),
		"",
		dial::day_share(local),
		format,
	)
}

#[component]
pub(super) fn Pane(now: DateTime<Utc>, format: TimeFormat) -> Element {
	let mut clock = use_context::<Clock>();
	let library = clock.library.read();
	let selected_zone = (clock.zone)();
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
					onclick: move |_| clock.zone.set(None),
					div { class: "clock-city",
						strong { class: "clock-reading", {time_format::clock(local, format)} }
						span { "Local" }
					}
					{band(None, midnight, local)}
				}
			}
			for zone in &library.zones {
				if let Some(time) = model::zone_time(&zone.tz, now) {
					{
						let id = zone.id;
						let selected = selected_zone == Some(id);
						let gutter = library.gutter_zone == Some(id);
						let detail = model::difference(&zone.tz, now)
							.map(|d| format!("{} · {}", d.day_label(), d.offset_label())).unwrap_or_default();
						rsx! {
							div { key: "{id}", class: "clock-item clock-world", "data-selected": selected.to_string(),
								button { class: "clock-item-main", aria_pressed: selected.to_string(),
									onclick: move |_| clock.zone.set(Some(id)),
									div { class: "clock-city",
										strong { class: "clock-reading", {clock_text(time, format)} }
										span { "{zone.city}" small { "{detail}" } }
									}
									{band(Some(zone), midnight, local)}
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
									}
								}, "×" }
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
						city.set(String::new());
					}
				}
			}, "Add" }
		}
	}
}

fn band(zone: Option<&Zone>, midnight: DateTime<Utc>, local: DateTime<Local>) -> Element {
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
			span { class: "clock-band-now", style: "left:{marker}%;" }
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
	rsx! {
		div { class: "clock-gutter", aria_label: "{zone.city} hours", title: "{zone.city}",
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

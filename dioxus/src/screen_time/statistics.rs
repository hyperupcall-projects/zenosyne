//! Rolling summaries of what this phone measured.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::screen_time::report::{Day, Report, Videos};
use zenosyne_core::screen_time::{duration_label, seconds_label, sites};

use super::charts::{Column, Columns, StatTile, Unit};
use super::home::{Ranked, Websites, day_name, hour_columns};
use super::{ScreenTime, device, worker};

const PERIODS: [usize; 3] = [7, 30, 90];

/// Only ask the database for the older portion of the two periods.
fn older_window(today: NaiveDate, days: usize) -> Option<(NaiveDate, NaiveDate)> {
	let first = today - Duration::days((2 * days - 1) as i64);
	let loaded_from = today - device::DAYS;
	(first < loaded_from).then(|| (first, loaded_from - Duration::days(1)))
}

#[component]
pub(super) fn Statistics() -> Element {
	let state = use_context::<ScreenTime>();
	let today = state.today();
	let mut period = use_signal(|| PERIODS[0]);
	let mut selected = use_signal(|| None::<usize>);
	let device_id = use_memo(move || {
		state.report.with(|report| {
			report
				.as_ref()
				.map(|report| report.device_id.clone())
				.filter(|id| !id.is_empty())
		})
	});
	let request = use_memo(use_reactive((&today,), move |(today,)| {
		older_window(today, period()).zip(device_id())
	}));
	let history = use_resource(move || {
		let request = request();
		async move {
			let ((from, to), device) = request?;
			let id = device.clone();
			let result = worker(move || device::days(&device, from, to)).await;
			Some((((from, to), id), result))
		}
	});
	let wanted = request();
	let loaded = history.read();
	let older = loaded
		.as_ref()
		.and_then(Option::as_ref)
		.filter(|(key, _)| Some(key) == wanted.as_ref());
	let loading = wanted.is_some() && older.is_none();
	let failure = older.and_then(|(_, result)| result.as_ref().err());
	let older = older
		.and_then(|(_, result)| result.as_deref().ok())
		.unwrap_or_default();
	let report = state.report.read();
	let twenty_four = state.config.read().appearance.time_format.is_24_hour();
	let days = period();
	rsx! {
		div { class: "screen-filter", role: "group", aria_label: "Statistics period",
			for length in PERIODS {
				button {
					key: "{length}",
					class: "screen-toggle-chip",
					r#type: "button",
					aria_pressed: (days == length).to_string(),
					onclick: move |_| {
						period.set(length);
						selected.set(None);
					},
					"{length} days"
				}
			}
		}
		if loading {
			p { class: "hint", role: "status", "Loading screen time history…" }
		} else {
			if let Some(error) = failure {
				p { class: "error-text", role: "alert", "Could not load older screen time: {error}" }
			}
			if let Some(report) = report.as_ref() {
				{overview(report, older, today, days, twenty_four, selected, failure.is_none())}
			} else {
				p { class: "empty-note", "No screen time recorded yet." }
			}
		}
	}
}

fn date_range(first: NaiveDate, last: NaiveDate) -> String {
	format!("{} – {}", first.format("%-d %b"), last.format("%-d %b"))
}

#[derive(Default)]
struct Usage<'a> {
	total: u64,
	recorded: usize,
	unlocks: u64,
	blocks: u64,
	videos: Videos,
	apps: BTreeMap<&'a str, u64>,
	sites: BTreeMap<&'a str, u64>,
	without_site: u64,
	hours: [u64; 24],
}

impl<'a> Usage<'a> {
	fn add(&mut self, report: &Report, day: &'a Day, screen_ms: u64) {
		self.total += screen_ms;
		self.recorded += 1;
		self.unlocks += u64::from(day.unlocks);
		self.blocks += u64::from(day.blocked_total());
		self.videos += day.videos_total();
		for (total, ms) in self.hours.iter_mut().zip(day.hourly()) {
			*total += ms;
		}
		for (package, app) in &day.apps {
			*self.apps.entry(package).or_default() += app.ms;
		}
		for (host, ms) in &day.sites {
			*self.sites.entry(sites::domain(host)).or_default() += ms;
		}
		self.without_site += report.without_site_ms(day);
	}
}

fn ranked(usage: BTreeMap<&str, u64>) -> Vec<(&str, u64)> {
	let mut rows: Vec<_> = usage.into_iter().filter(|(_, ms)| *ms >= 1_000).collect();
	rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
	rows
}

type Daily = (NaiveDate, Option<u64>);

fn columns(daily: &[Daily]) -> Vec<Column> {
	let bucket = if daily.len() > 30 { 7 } else { 1 };
	let count = daily.len().div_ceil(bucket);
	daily
		.rchunks(bucket)
		.rev()
		.enumerate()
		.map(|(index, days)| {
			let (first, _) = days[0];
			let (last, _) = days[days.len() - 1];
			let (total, measured) = days
				.iter()
				.filter_map(|(_, ms)| *ms)
				.fold((0, 0), |(total, count), ms| (total + ms, count + 1));
			let axis = if count <= 7 {
				first.format("%a").to_string()
			} else if index.is_multiple_of(if bucket == 7 { 3 } else { 7 }) {
				first.format("%-d %b").to_string()
			} else {
				String::new()
			};
			Column {
				axis,
				name: if bucket == 7 {
					date_range(first, last)
				} else {
					day_name(first)
				},
				value: (measured > 0).then(|| total / measured),
			}
		})
		.collect()
}

/// Compare the same days relative to the start of each period. Today is still
/// in progress, and gaps in either period are left out of both averages.
fn comparison(daily: &[Daily], history: &BTreeMap<NaiveDate, &Day>) -> Option<String> {
	let length = Duration::days(daily.len() as i64);
	let (current, previous, count) = daily[..daily.len() - 1]
		.iter()
		.filter_map(|(date, ms)| Some(((*ms)?, history.get(&(*date - length))?.screen_ms())))
		.fold((0, 0, 0), |(current, previous, count), (a, b)| {
			(current + a, previous + b, count + 1)
		});
	if count == 0 {
		return None;
	}
	let difference = current.abs_diff(previous) / count;
	let change = if difference < 60_000 {
		"About the same daily average as the previous period".to_owned()
	} else {
		let direction = if current > previous { "more" } else { "less" };
		format!(
			"{} {direction} per day than the previous period",
			duration_label(difference)
		)
	};
	let noun = if count == 1 { "day" } else { "days" };
	Some(format!("{change} · {count} comparable {noun}"))
}

fn overview(
	report: &Report,
	older: &[Day],
	today: NaiveDate,
	length: usize,
	twenty_four: bool,
	mut selected: Signal<Option<usize>>,
	compare: bool,
) -> Element {
	let history: BTreeMap<_, _> = older
		.iter()
		.chain(&report.days)
		.map(|day| (day.date, day))
		.collect();
	let first = today - Duration::days((length - 1) as i64);
	let mut usage = Usage::default();
	let daily: Vec<_> = (0..length)
		.map(|offset| {
			let date = first + Duration::days(offset as i64);
			let value = history.get(&date).map(|day| {
				let ms = day.screen_ms();
				usage.add(report, day, ms);
				ms
			});
			(date, value)
		})
		.collect();
	if usage.recorded == 0 {
		return rsx! { p { class: "empty-note", "No screen time recorded for these {length} days." } };
	}
	let average = usage.total / usage.recorded as u64;
	let coverage = format!("{} of {length} days recorded", usage.recorded);
	let comparison = compare.then(|| comparison(&daily, &history)).flatten();
	let columns = columns(&daily);
	let chart_title = if length > 30 {
		"Daily average by week"
	} else {
		"Screen time by day"
	};
	let busiest_day = daily
		.iter()
		.filter_map(|(date, ms)| Some((*date, (*ms).filter(|ms| *ms > 0)?)))
		.max_by_key(|(_, ms)| *ms);
	let hours = hour_columns(usage.hours, twenty_four);
	let busiest_hour = hours
		.into_iter()
		.filter_map(|column| Some((column.name, column.value.filter(|ms| *ms > 0)?)))
		.max_by_key(|(_, ms)| *ms);
	let apps: Vec<_> = ranked(usage.apps)
		.into_iter()
		.take(5)
		.map(|(package, ms)| (report.label(package), ms))
		.collect();
	let sites: Vec<_> = ranked(usage.sites)
		.into_iter()
		.map(|(site, ms)| (site.to_owned(), ms))
		.collect();
	rsx! {
		section { class: "settings-section screen-hero", aria_label: "Screen time overview",
			span { class: "screen-hero-label", "Total screen time · {date_range(first, today)}" }
			strong { class: "screen-hero-value", "{duration_label(usage.total)}" }
			p { class: "hint",
				"{coverage}"
				if daily.last().is_some_and(|(_, value)| value.is_some()) { " · Today so far" }
			}
			if let Some(note) = comparison {
				p { class: "hint", "{note}" }
			}
			div { class: "screen-stats",
				StatTile { label: "Daily average", value: duration_label(average) }
				StatTile { label: "Unlocks", value: usage.unlocks.to_string() }
				if usage.videos.count > 0 {
					StatTile {
						label: "Short videos",
						value: usage.videos.count.to_string(),
						note: usage.videos.attention_ms().map(|ms| format!("{} each", seconds_label(ms))),
					}
				}
				if usage.blocks > 0 {
					StatTile { label: "Blocked opens", value: usage.blocks.to_string() }
				}
			}
		}
		section { class: "settings-section", aria_label: "{chart_title}",
			h3 { class: "settings-heading", "{chart_title}" }
			Columns {
				title: chart_title,
				columns,
				unit: Unit::Duration,
				selected: selected(),
				reference: Some(("avg".to_owned(), average)),
				on_select: move |index| selected.set(Some(index)),
			}
			if busiest_day.is_some() || busiest_hour.is_some() {
				div { class: "screen-stats",
					if let Some((date, ms)) = busiest_day {
						StatTile { label: "Busiest day", value: day_name(date), note: duration_label(ms) }
					}
					if let Some((hour, ms)) = busiest_hour {
						StatTile { label: "Busiest hour", value: hour, note: format!("{} in this period", duration_label(ms)) }
					}
				}
			}
		}
		if !apps.is_empty() {
			section { class: "settings-section", aria_label: "Top apps",
				h3 { class: "settings-heading", "Top apps" }
				Ranked { rows: apps }
			}
		}
		Websites { title: "Top websites", sites, shown: 5, unseen: usage.without_site }
	}
}

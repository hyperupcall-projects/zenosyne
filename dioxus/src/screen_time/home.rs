//! The Today tab, and the page of one app.

use crate::back::Back;
use chrono::{Duration, Local, NaiveDate, TimeZone};
use dioxus::prelude::*;
use zenosyne_core::screen_time::plan;
use zenosyne_core::screen_time::report::{Day, Report};
use zenosyne_core::screen_time::{Group, Settings, ShortVideoApp, duration_label, seconds_label};

use super::ScreenTime;
use super::charts::{Column, Columns, Level, Meter, StatTile, Unit};
use super::pickers::{Amount, AppIcon, Choice, Switch};
use crate::food::widgets::{Icon, icon};

/// Days a chart can span.
const RANGES: [(usize, &str); 2] = [(7, "7 days"), (30, "30 days")];

pub fn day_name(date: NaiveDate) -> String {
	date.format("%a %-d %b").to_string()
}

/// Columns for each day of a span, labelled under them where there is room.
fn day_columns(
	report: &Report,
	last: NaiveDate,
	count: usize,
	value: impl Fn(&Day) -> u64,
) -> Vec<Column> {
	report
		.span(last, count)
		.into_iter()
		.enumerate()
		.map(|(index, (date, day))| Column {
			axis: if count <= 7 {
				date.format("%a").to_string()
			} else if (count - 1 - index).is_multiple_of(7) {
				date.format("%-d").to_string()
			} else {
				String::new()
			},
			name: day_name(date),
			value: day.map(&value),
		})
		.collect()
}

pub(super) fn hour_columns(hours: [u64; 24], twenty_four: bool) -> Vec<Column> {
	hours
		.iter()
		.enumerate()
		.map(|(hour, ms)| {
			let clock = |hour: usize| {
				if twenty_four {
					format!("{hour:02}:00")
				} else {
					let twelve = if hour.is_multiple_of(12) {
						12
					} else {
						hour % 12
					};
					format!("{twelve} {}", if hour < 12 { "AM" } else { "PM" })
				}
			};
			Column {
				axis: if hour.is_multiple_of(6) {
					if twenty_four {
						hour.to_string()
					} else {
						["12a", "6a", "12p", "6p"][hour / 6].to_owned()
					}
				} else {
					String::new()
				},
				name: format!("{}–{}", clock(hour), clock((hour + 1) % 24)),
				value: Some(*ms),
			}
		})
		.collect()
}

/// The last day of the chart that `date` is on. The charts go back from today a
/// whole span at a time, so that none moves when a day of it is picked.
fn chart_end(date: NaiveDate, today: NaiveDate, span: usize) -> NaiveDate {
	let span = span as i64;
	today - Duration::days((today - date).num_days().max(0) / span * span)
}

/// The first and the last day of what the page shows about `date`: its charts,
/// and the week before it that it is compared with.
pub fn window(date: NaiveDate, today: NaiveDate) -> (NaiveDate, NaiveDate) {
	RANGES.iter().fold(
		(date - Duration::days(7), date),
		|(first, last), (span, _)| {
			let end = chart_end(date, today, *span);
			(
				first.min(end - Duration::days(*span as i64 - 1)),
				last.max(end),
			)
		},
	)
}

/// "23m less than usual", against the average of the days before.
fn compared(total: u64, average: Option<u64>) -> Option<String> {
	let average = average?;
	let difference = total.abs_diff(average);
	if difference < 60_000 {
		return Some("About your daily average".to_owned());
	}
	Some(format!(
		"{} {} than your daily average of {}",
		duration_label(difference),
		if total < average { "less" } else { "more" },
		duration_label(average),
	))
}

/// Milliseconds since the epoch at the start of `date`.
fn midnight_ms(date: NaiveDate) -> i64 {
	Local
		.from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap_or_default())
		.earliest()
		.map_or(0, |at| at.timestamp_millis())
}

#[component]
pub fn Home() -> Element {
	let state = use_context::<ScreenTime>();
	let mut range = use_signal(|| 7usize);
	// An hour is picked on one day, and means nothing on another.
	let mut hour = use_signal(|| None::<(NaiveDate, usize)>);
	let config = state.config.read();
	let today = state.today();
	let selected = state.shown_day();
	let Some(report) = state.history() else {
		return if state.report.read().is_some() {
			rsx! {
				p { class: "hint", role: "status", "Loading…" }
			}
		} else {
			rsx! {
				p { class: "empty-note", "Nothing measured yet." }
			}
		};
	};
	let empty = Day::default();
	let measured = report.day(selected);
	let day = measured.unwrap_or(&empty);
	let total = day.screen_ms();
	let span = range();
	let end = chart_end(selected, today, span);
	let columns = day_columns(&report, end, span, Day::screen_ms);
	let picked = columns
		.iter()
		.position(|column| column.name == day_name(selected));
	let with_data: Vec<u64> = columns
		.iter()
		.filter_map(|column| column.value)
		.filter(|value| *value > 0)
		.collect();
	let average =
		(!with_data.is_empty()).then(|| with_data.iter().sum::<u64>() / with_data.len() as u64);
	let videos = day.videos_total();
	rsx! {
		if measured.is_none() && selected != today {
			p { class: "empty-note", "Nothing was measured on {day_name(selected)}." }
		} else {
		section { class: "settings-section screen-hero", aria_label: "Screen time on {day_name(selected)}",
			span { class: "screen-hero-label",
				if selected == today { "Today" } else { "{day_name(selected)}" }
			}
			span { class: "screen-hero-value", "{duration_label(total)}" }
			if let Some(note) = compared(total, report.average_before(selected, 7)) {
				span { class: "hint", "{note}" }
			}
			div { class: "screen-stats",
				StatTile { label: "Unlocks", value: day.unlocks.to_string() }
				StatTile { label: "Opens", value: day.opens().to_string() }
				StatTile {
					label: "Short videos",
					value: videos.count.to_string(),
					note: videos.attention_ms().map(|ms| format!("{} each", seconds_label(ms))),
				}
				StatTile { label: "Blocked", value: day.blocked_total().to_string() }
			}
		}
		}
		section { class: "settings-section", aria_label: "Screen time by day",
			div { class: "screen-filter", role: "group", aria_label: "Days shown",
				for (count, label) in RANGES {
					button {
						key: "{count}",
						class: "screen-toggle-chip",
						r#type: "button",
						aria_pressed: (span == count).to_string(),
						onclick: move |_| range.set(count),
						"{label}"
					}
				}
			}
			Columns {
				title: "Screen time by day",
				columns: columns.clone(),
				unit: Unit::Duration,
				selected: picked,
				reference: average.map(|average| ("avg".to_owned(), average)),
				on_select: move |index: usize| {
					state.pick(end - Duration::days((span - 1 - index) as i64));
				},
			}
		}
		if total > 0 {
			section { class: "settings-section", aria_label: "By hour",
				h3 { class: "settings-heading", "By hour" }
				Columns {
					title: "Screen time by hour on {day_name(selected)}",
					columns: hour_columns(day.hourly(), config.appearance.time_format.is_24_hour()),
					unit: Unit::Duration,
					selected: hour().filter(|(date, _)| *date == selected).map(|(_, hour)| hour),
					on_select: move |index| hour.set(Some((selected, index))),
				}
			}
		}
		if measured.is_some() || selected == today {
			GroupUsage { day: day.clone(), date: selected }
			AppList { day: day.clone() }
		}
		Websites { title: "Websites", sites: day.top_sites(), shown: 10, unseen: report.without_site_ms(day) }
		ShortVideos { report: report.clone(), date: selected }
	}
}

/// The websites used most, and after them the rest of the time in browsers, so
/// that the list adds up to it.
#[component]
pub(super) fn Websites(
	title: &'static str,
	sites: Vec<(String, u64)>,
	shown: usize,
	unseen: u64,
) -> Element {
	let mut rows = sites;
	// One more would take the place of the line that it is counted in.
	if rows.len() > shown + 1 {
		let rest = rows.split_off(shown);
		let ms = rest.iter().map(|(_, ms)| ms).sum();
		rows.push((format!("{} other websites", rest.len()), ms));
	}
	let has_unseen = unseen >= 60_000;
	if has_unseen {
		rows.push(("No website seen".to_owned(), unseen));
	}
	if rows.is_empty() {
		return rsx! {};
	}
	rsx! {
		section { class: "settings-section", aria_label: "{title}",
			h3 { class: "settings-heading", "{title}" }
			Ranked { rows }
			if has_unseen {
				p { class: "hint",
					"“No website seen” is time in a browser without a web address to read, as on a new tab, or while counting was off."
				}
			}
		}
	}
}

/// A ranked list of names and times, each bar against the largest.
#[component]
pub(super) fn Ranked(rows: Vec<(String, u64)>) -> Element {
	let most = rows.iter().map(|(_, ms)| *ms).max().unwrap_or(1).max(1);
	rsx! {
		ul { class: "screen-ranked",
			for (index, (name, ms)) in rows.into_iter().enumerate() {
				li { key: "{index}-{name}", class: "screen-ranked-row",
					span { class: "screen-ranked-name", "{name}" }
					span { class: "screen-ranked-value", "{duration_label(ms)}" }
					Meter { share: ms as f32 / most as f32 }
				}
			}
		}
	}
}

/// Each group's time against its limit, and whether it is blocked now.
#[component]
fn GroupUsage(day: Day, date: NaiveDate) -> Element {
	let state = use_context::<ScreenTime>();
	let config = state.config.read();
	let settings = &config.screen_time;
	if settings.groups.is_empty() {
		return rsx! {};
	}
	let today = state.today();
	let now = zenosyne_core::clock::now().timestamp_millis();
	let mut tab = state.tab;
	rsx! {
		section { class: "settings-section", aria_label: "Groups",
			h3 { class: "settings-heading", "Groups" }
			ul { class: "screen-ranked",
				for group in settings.ordered() {
					{
						let used = day.group_used(group);
						let limit = group.limit_on(date);
						let blocked = (date == today)
							.then(|| plan::blocked_here(group, &config.calendar.timetables, date, used, now))
							.flatten();
						let color = format!("var(--screen-group-{})", group.color);
						let figure = match limit {
							Some(minutes) => format!("{} of {}", duration_label(used.ms), zenosyne_core::screen_time::minutes_label(minutes)),
							None => duration_label(used.ms),
						};
						rsx! {
							li { key: "{group.id}", class: "screen-ranked-row",
								span { class: "screen-ranked-name",
									span { class: "source-swatch", style: "background:{color};" }
									"{group.name}"
								}
								span { class: "screen-ranked-value", "{figure}" }
								if let Some(minutes) = limit {
									{
										let allowed = u64::from(minutes) * 60_000;
										rsx! { Meter { share: used.ms as f32 / allowed.max(1) as f32, level: Some(Level::of(used.ms, allowed)) } }
									}
								}
								if let Some(reason) = blocked {
									span { class: "screen-status", "{reason.label()}" }
								}
							}
						}
					}
				}
			}
			button { class: "btn small", r#type: "button", onclick: move |_| tab.set(super::Tab::Limits), "Edit limits" }
		}
	}
}

#[component]
fn AppList(day: Day) -> Element {
	let state = use_context::<ScreenTime>();
	let mut all = use_signal(|| false);
	let apps = day.top_apps();
	if apps.is_empty() {
		return rsx! {
			section { class: "settings-section",
				h3 { class: "settings-heading", "Apps" }
				p { class: "empty-note", "No app use on this day." }
			}
		};
	}
	let most = apps.first().map_or(1, |(_, app)| app.ms.max(1));
	let count = apps.len();
	let shown: Vec<(String, u64, u32)> = apps
		.into_iter()
		.take(if all() { usize::MAX } else { 8 })
		.map(|(package, app)| (package.to_owned(), app.ms, app.opens))
		.collect();
	let mut open = state.app;
	rsx! {
		section { class: "settings-section", aria_label: "Apps",
			h3 { class: "settings-heading", "Apps" }
			ul { class: "screen-ranked",
				for (package, ms, opens) in shown {
					{
						let label = state.label(&package);
						let target = package.clone();
						rsx! {
							li { key: "{package}",
								button {
									class: "screen-ranked-row screen-app-row",
									r#type: "button",
									aria_label: "{label}, {duration_label(ms)}, opened {opens} times",
									onclick: move |_| open.set(Some(target.clone())),
									span { class: "screen-ranked-name",
										AppIcon { package: package.clone(), label: label.clone() }
										"{label}"
									}
									span { class: "screen-ranked-value", "{duration_label(ms)}" }
									Meter { share: ms as f32 / most as f32 }
								}
							}
						}
					}
				}
			}
			if count > 8 {
				button {
					class: "btn small",
					r#type: "button",
					onclick: move |_| all.toggle(),
					if all() { "Show fewer" } else { "Show all {count}" }
				}
			}
		}
	}
}

#[component]
fn ShortVideos(report: Report, date: NaiveDate) -> Element {
	let state = use_context::<ScreenTime>();
	let today = state.today();
	let end = chart_end(date, today, 7);
	// The day the page shows, until another is looked at here.
	let mut looked_at = use_signal(|| None::<(NaiveDate, usize)>);
	let picked = looked_at()
		.filter(|(shown, _)| *shown == date)
		.map_or(6 - (end - date).num_days() as usize, |(_, index)| index);
	let day = report.day(date).cloned().unwrap_or_default();
	let apps: Vec<(ShortVideoApp, u32, Option<u64>)> = ShortVideoApp::ALL
		.into_iter()
		.map(|app| (app, day.videos_of(app)))
		.filter(|(_, videos)| videos.count > 0)
		.map(|(app, videos)| (app, videos.count, videos.attention_ms()))
		.collect();
	let columns = day_columns(&report, end, 7, |day| u64::from(day.videos_total().count));
	if columns.iter().all(|column| column.value.unwrap_or(0) == 0) {
		return rsx! {};
	}
	rsx! {
		section { class: "settings-section", aria_label: "Short videos",
			h3 { class: "settings-heading", "Short videos" }
			p { class: "hint", "Videos scrolled past, and how long each held your attention on average." }
			ul { class: "screen-ranked",
				for (app, count, each) in apps {
					li { key: "{app.label()}", class: "screen-ranked-row",
						span { class: "screen-ranked-name", "{app.label()}" }
						span { class: "screen-ranked-value",
							"{count} "
							if let Some(each) = each { "· {seconds_label(each)} each" }
						}
					}
				}
			}
			Columns {
				title: "Short videos by day",
				columns,
				unit: Unit::Count,
				selected: Some(picked),
				on_select: move |index| looked_at.set(Some((date, index))),
			}
		}
	}
}

/// The group holding only this app, which the app's page changes.
fn own_group(settings: &Settings, package: &str) -> Option<u64> {
	settings
		.groups
		.iter()
		.find(|group| group.apps == [package] && group.sites.is_empty() && !group.new_apps.is_on())
		.map(|group| group.id)
}

/// Changes the app's own group, making it first if there is none.
fn with_own_group(
	settings: &mut Settings,
	package: &str,
	label: &str,
	change: impl FnOnce(&mut Group),
) {
	let id = own_group(settings, package).unwrap_or_else(|| {
		let id = settings.add_group(label, zenosyne_core::clock::now().timestamp_millis());
		if let Some(group) = settings.group_mut(id) {
			group.apps.push(package.to_owned());
		}
		id
	});
	if let Some(group) = settings.group_mut(id) {
		change(group);
	}
}

fn toggle_app(apps: &mut Vec<String>, package: &str) {
	if let Some(at) = apps.iter().position(|app| app == package) {
		apps.remove(at);
	} else {
		apps.push(package.to_owned());
	}
}

/// The top of an app's own page: the way back, its picture and its name.
#[component]
pub fn AppHead() -> Element {
	let state = use_context::<ScreenTime>();
	let mut app = state.app;
	let Some(package) = app() else {
		return rsx! {};
	};
	let label = state.label(&package);
	rsx! {
		div { class: "screen-app-head",
			Back { undo: move |()| app.set(None) }
			button {
				class: "food-round",
				r#type: "button",
				title: "Back",
				aria_label: "Back",
				onclick: move |_| app.set(None),
				{icon(Icon::Back, 22)}
			}
			AppIcon { package, label: label.clone(), size: 32 }
			h2 { "{label}" }
		}
	}
}

/// One app: its use over the week and through the day, and quick ways to
/// limit, block, pause or nudge it.
#[component]
pub fn AppPage() -> Element {
	let state = use_context::<ScreenTime>();
	let mut hour = use_signal(|| None::<usize>);
	let Some(package) = state.app.read().clone() else {
		return rsx! {};
	};
	let label = state.label(&package);
	let report = state.history();
	let config = state.config.read();
	let settings = config.screen_time.clone();
	let today = state.today();
	let selected = state.shown_day();
	let end = chart_end(selected, today, 7);
	let empty = Day::default();
	let day = report
		.as_ref()
		.and_then(|report| report.day(selected))
		.unwrap_or(&empty);
	let usage = day.apps.get(&package).cloned().unwrap_or_default();
	let columns = report
		.as_ref()
		.map(|report| {
			day_columns(report, end, 7, |day| {
				day.apps.get(&package).map_or(0, |app| app.ms)
			})
		})
		.unwrap_or_default();
	let picked = columns
		.iter()
		.position(|column| column.name == day_name(selected));
	let mut hours = [0u64; 24];
	for (slot, ms) in hours.iter_mut().zip(&usage.hours) {
		*slot = *ms;
	}
	let video_app = ShortVideoApp::of_package(&package);
	let videos = day.videos.get(&package).copied().unwrap_or_default();
	let own = own_group(&settings, &package).and_then(|id| settings.group(id).cloned());
	let now = zenosyne_core::clock::now().timestamp_millis();
	let paused = own.as_ref().is_some_and(|group| group.paused_at(now));
	let groups: Vec<(u64, String, bool)> = settings
		.ordered()
		.into_iter()
		.filter(|group| own.as_ref().is_none_or(|own| own.id != group.id))
		.map(|group| (group.id, group.name.clone(), group.apps.contains(&package)))
		.collect();
	let pkg = package.clone();
	let name = label.clone();
	let change_own = move |change: Box<dyn FnOnce(&mut Group)>| {
		let pkg = pkg.clone();
		let name = name.clone();
		state.rules(move |settings| with_own_group(settings, &pkg, &name, change));
	};
	let pause = {
		let change_own = change_own.clone();
		move |until: Option<i64>| {
			change_own(Box::new(move |group: &mut Group| {
				group.paused_until = until
			}))
		}
	};
	rsx! {
		section { class: "settings-section screen-hero",
			span { class: "screen-hero-label", if selected == today { "Today" } else { "{day_name(selected)}" } }
			span { class: "screen-hero-value", "{duration_label(usage.ms)}" }
			div { class: "screen-stats",
				StatTile { label: "Opens", value: usage.opens.to_string() }
				if video_app.is_some() {
					StatTile {
						label: "Short videos",
						value: videos.count.to_string(),
						note: videos.attention_ms().map(|ms| format!("{} each", seconds_label(ms))),
					}
				}
				StatTile {
					label: "Blocked",
					value: day.blocked.get(&package).copied().unwrap_or(0).to_string(),
				}
			}
			Columns {
				title: "{label} by day",
				columns,
				unit: Unit::Duration,
				selected: picked,
				on_select: move |index: usize| {
					hour.set(None);
					state.pick(end - Duration::days((6 - index) as i64));
				},
			}
			if hours.iter().any(|ms| *ms > 0) {
				Columns {
					title: "{label} by hour on {day_name(selected)}",
					columns: hour_columns(hours, config.appearance.time_format.is_24_hour()),
					unit: Unit::Duration,
					selected: hour(),
					on_select: move |index| hour.set(Some(index)),
				}
			}
		}
		section { class: "settings-section", aria_label: "Limits for {label}",
			h3 { class: "settings-heading", "Limit {label}" }
			Choice {
				label: "Daily limit",
				value: own.as_ref().and_then(|group| group.same_limit().flatten()),
				choices: vec![5, 10, 15, 30, 45, 60, 90, 120, 180, 240],
				amount: Amount::Minutes,
				none: "No limit".to_owned(),
				on_change: {
					let change_own = change_own.clone();
					move |minutes: Option<u16>| change_own(Box::new(move |group: &mut Group| group.limits = [minutes; 7]))
				},
			}
			Switch {
				label: "Always block",
				checked: own.as_ref().is_some_and(|group| group.blocked),
				on_toggle: {
					let change_own = change_own.clone();
					move |_| change_own(Box::new(|group: &mut Group| group.blocked = !group.blocked))
				},
			}
			div { class: "screen-buttons", role: "group", aria_label: "Pause {label}",
				if paused {
					button { class: "btn small primary", r#type: "button",
						onclick: { let pause = pause.clone(); move |_| pause(None) }, "Resume" }
				} else {
					button { class: "btn small", r#type: "button",
						onclick: { let pause = pause.clone(); move |_| pause(Some(now + 15 * 60_000)) }, "Pause 15 min" }
					button { class: "btn small", r#type: "button",
						onclick: { let pause = pause.clone(); move |_| pause(Some(now + 60 * 60_000)) }, "Pause 1 hour" }
					button { class: "btn small", r#type: "button",
						onclick: { let pause = pause.clone(); move |_| pause(Some(midnight_ms(today + Duration::days(1)))) }, "Pause until tomorrow" }
				}
			}
			if !groups.is_empty() {
				span { class: "screen-field-label", "In groups" }
				div { class: "screen-chips", role: "group", aria_label: "Groups",
					for (id, name, member) in groups {
						{
							let package = package.clone();
							rsx! {
								button {
									key: "{id}",
									class: "screen-toggle-chip",
									r#type: "button",
									aria_pressed: member.to_string(),
									onclick: move |_| {
										let package = package.clone();
										state.rules(move |settings| {
											if let Some(group) = settings.group_mut(id) {
												if group.apps.contains(&package) {
													group.remove_app(&package);
												} else {
													group.add_app(&package);
												}
											}
										});
									},
									"{name}"
								}
							}
						}
					}
				}
			}
		}
		section { class: "settings-section", aria_label: "Nudges for {label}",
			h3 { class: "settings-heading", "Nudges" }
			{
				let package = package.clone();
				let gray = settings.grayscale.enabled && settings.grayscale.targets.apps.contains(&package);
				let mindful = settings.mindful.enabled && settings.mindful.targets.apps.contains(&package);
				let pausing = settings.urges.pause_before_open && settings.urges.pause_targets.apps.contains(&package);
				let (p1, p2, p3) = (package.clone(), package.clone(), package.clone());
				rsx! {
					Switch {
						label: "Grayscale",
						hint: format!("Shows {label} in gray, so it is less tempting."),
						checked: gray,
						on_toggle: move |_| {
							let package = p1.clone();
							state.rules(move |settings| {
								toggle_app(&mut settings.grayscale.targets.apps, &package);
								settings.grayscale.enabled |= settings.grayscale.targets.apps.contains(&package);
							});
						},
					}
					Switch {
						label: "Mindful messages",
						hint: format!("A note on screen with how long {label} has been open."),
						checked: mindful,
						on_toggle: move |_| {
							let package = p2.clone();
							state.rules(move |settings| {
								toggle_app(&mut settings.mindful.targets.apps, &package);
								settings.mindful.enabled |= settings.mindful.targets.apps.contains(&package);
							});
						},
					}
					Switch {
						label: "Pause before opening",
						hint: format!("A breath before {label} opens."),
						checked: pausing,
						on_toggle: move |_| {
							let package = p3.clone();
							state.rules(move |settings| {
								toggle_app(&mut settings.urges.pause_targets.apps, &package);
								settings.urges.pause_before_open |= settings.urges.pause_targets.apps.contains(&package);
							});
						},
					}
				}
			}
		}
	}
}

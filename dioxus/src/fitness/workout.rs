// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! A finished workout: its numbers, route, charts and laps, and what can be
//! done with it. After FitoTrack's `ui/workout/show`.

use std::sync::Arc;

use chrono::Local;
use dioxus::prelude::*;
use serde_json::{Value, json};
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::fitness::activity::Counts;
use zenosyne_core::fitness::profile::RouteStyleUse;
use zenosyne_core::fitness::sections::{self, By};
use zenosyne_core::fitness::series::{self, Chart, Point};
use zenosyne_core::fitness::units::{clock, duration, trimmed};
use zenosyne_core::fitness::{Activity, Fact, Origin, Settings, Track, Units, Workout, gpx};

use super::chart::{Bar, Bars, Line, Scale};
use super::opened::{Found, Opened, use_opened, waiting};
use super::{Screen, ScreenHead, Tracker, device, map, parts, record, upload};
use crate::food::widgets::{Dialog, Icon, icon, segments};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Over {
	Menu,
	Comment,
	Delete,
	GoOn,
	Upload,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Readout {
	Distance,
	Elevation,
	Energy,
	Speed,
}

#[component]
pub fn Details(id: String) -> Element {
	let tracker = use_context::<Tracker>();
	let found = use_opened(&id);
	let picked = use_signal(|| None::<i64>);
	let mut readout = use_signal(|| Readout::Speed);
	let mut over = use_signal(|| None::<Over>);
	use_effect(move || {
		let Found::Here(opened) = &*found.read() else {
			return;
		};
		if opened.track.samples.len() > 1 {
			map::set(
				"fit-workout-map",
				&json!({"marks": route_marks(&opened.track, picked(), true)}),
			);
		}
	});
	// Asked about right after it was recorded.
	use_effect({
		let id = id.clone();
		move || {
			let mut saved = tracker.saved;
			if saved.read().as_ref() == Some(&id) {
				saved.set(None);
				over.set(Some(Over::Comment));
			}
		}
	});
	let opened = match &*found.read() {
		Found::Here(opened) => opened.clone(),
		other => return waiting(other, "Workout"),
	};
	let Opened {
		workout,
		track,
		charts,
	} = &*opened;
	let activity = tracker.activity(&workout.activity);
	let units = tracker.units();
	let settings = tracker.settings();
	let has_route = track.samples.len() > 1;
	let marks: Vec<(i64, String)> = track
		.marks
		.iter()
		.map(|mark| (mark.t, mark.name.clone()))
		.collect();
	let open_route = {
		let id = id.clone();
		move |()| tracker.open(Screen::Route(id.clone()))
	};
	let share = {
		let id = id.clone();
		move |_| tracker.open(Screen::Share(id.clone()))
	};
	let measured = |chart: Chart| {
		let numbers = beside(chart, workout, track, &activity, units);
		let has_chart = charts.contains(&chart);
		// With a route, speed and height always have their place.
		let expected = has_route && matches!(chart, Chart::Speed | Chart::Height);
		if numbers.is_empty() && !has_chart && !expected {
			return rsx! {};
		}
		let drawn = if has_chart {
			rsx! {
				Line {
					title: format!("{} over time", chart.label()),
					points: in_units(track, chart, units),
					unit: chart.unit(units),
					length: workout.total_ms(),
					mean: mean(workout, track, chart, units),
					marks: marks.clone(),
					picked,
					from_zero: chart == Chart::Speed,
				}
			}
		} else if has_route || matches!(chart, Chart::Heart | Chart::Cadence) {
			rsx! { p { class: "hint", "{missing(chart)}" } }
		} else {
			rsx! {}
		};
		part(chart.label(), numbers, drawn)
	};
	let laps = opened.clone();
	let more = facts(
		workout,
		units,
		&[Fact::Pace, Fact::SpeedTotal, Fact::TopSpeed],
	)
	.into_iter()
	.chain(
		beside(Chart::Height, workout, track, &activity, units)
			.into_iter()
			.filter(|(label, _)| label != Fact::Ascent.label()),
	)
	.collect::<Vec<_>>();
	let speed = Fact::Speed.of(workout, units).unwrap_or_else(|| "–".into());
	let distance = Fact::Distance
		.of(workout, units)
		.unwrap_or_else(|| "–".into());
	let elevation = if charts.contains(&Chart::Height) || workout.ascent_m > 0.0 {
		format!("+{}", units.elevation(workout.ascent_m))
	} else {
		"–".into()
	};
	let energy_value = units.energy(workout.energy_kcal);
	rsx! {
		ScreenHead {
			title: activity.name.clone(),
			actions: rsx! {
				if has_route {
					button {
						class: "food-round",
						r#type: "button",
						title: "Share",
						aria_label: "Share",
						onclick: share,
						{icon(Icon::Share, 22)}
					}
				}
				button {
					class: "food-round",
					r#type: "button",
					title: "More",
					aria_label: "More",
					onclick: move |_| over.set(Some(Over::Menu)),
					{icon(Icon::More, 22)}
				}
			},
		}
		div { class: "food-body fit-workout",
			{time(workout, tracker.today(), tracker.time_format())}
			{way(&opened, &activity, &settings, EventHandler::new(open_route))}
			div { class: "fit-workout-metrics", role: "group", aria_label: "Activity chart metric",
				for (metric, label, value) in [
					(Readout::Distance, "Distance", &distance),
					(Readout::Elevation, "Elevation gain", &elevation),
					(Readout::Energy, "Energy burned", &energy_value),
					(Readout::Speed, "Average speed", &speed),
				] {
					button {
						key: "{label}", class: "btn fit-workout-metric", r#type: "button",
						aria_pressed: (readout() == metric).to_string(),
						aria_label: "{label}: {value}",
						onclick: move |_| readout.set(metric),
						span { "{label}" }
						strong { "{value}" }
					}
				}
			}
			{primary_chart(readout(), workout, track, charts, units, marks.clone(), picked)}
			section { class: "fit-workout-notes", aria_label: "Notes",
				h3 { "Notes" }
				{comment(workout, over)}
			}
			if !more.is_empty() || has_route || charts.contains(&Chart::Heart) || charts.contains(&Chart::Cadence) {
				details { class: "fit-workout-extra",
					summary { "More measurements" }
					if !more.is_empty() {
						dl { class: "fit-stats",
							for (label, value) in more { {parts::stat(&label, &value)} }
						}
					}
					{histogram(track, units)}
					for chart in [Chart::Heart, Chart::Cadence] {
						{measured(chart)}
					}
					if has_route {
						Laps { opened: laps }
					}
				}
			}
		}
		{match over() {
			None => rsx! {},
			Some(Over::Menu) => menu(&opened, tracker, over),
			Some(Over::Comment) => rsx! { Comment { workout: workout.clone(), on_close: move |()| over.set(None) } },
			Some(Over::Delete) => rsx! {
				parts::Confirm {
					title: "Delete this workout?",
					text: "Its route and numbers go too, on every device.",
					yes: "Delete",
					danger: true,
					on_yes: {
						let id = id.clone();
						move |()| tracker.delete(id.clone())
					},
					on_no: move |()| over.set(None),
				}
			},
			Some(Over::GoOn) => rsx! {
				parts::Confirm {
					title: "Go on with this workout?",
					text: "What you record next is added to it. The time since then counts as a pause.",
					yes: "Go on",
					on_yes: {
						let opened = opened.clone();
						move |()| record::go_on(tracker, opened.workout.clone(), opened.track.clone())
					},
					on_no: move |()| over.set(None),
				}
			},
			Some(Over::Upload) => rsx! {
				upload::Upload { opened: opened.clone(), on_close: move |()| over.set(None) }
			},
		}}
	}
}

fn comment(workout: &Workout, mut over: Signal<Option<Over>>) -> Element {
	rsx! {
		button {
			class: "food-row fit-comment",
			r#type: "button",
			onclick: move |_| over.set(Some(Over::Comment)),
			if workout.comment.trim().is_empty() {
				span { class: "hint", "Add a comment" }
			} else {
				span { class: "fit-comment-text", "{workout.comment}" }
			}
			{icon(Icon::Pencil, 18)}
		}
	}
}

/// One part of a workout: its numbers, and what is drawn of them.
fn part(title: &str, numbers: Vec<(String, String)>, drawn: Element) -> Element {
	rsx! {
		section { key: "{title}", class: "food-card", aria_label: "{title}",
			h3 { class: "fit-part", "{title}" }
			if !numbers.is_empty() {
				dl { class: "fit-stats fit-stats-large",
					for (label, value) in numbers {
						{parts::stat(&label, &value)}
					}
				}
			}
			{drawn}
		}
	}
}

/// The numbers of `facts` that the workout has.
fn facts(workout: &Workout, units: Units, facts: &[Fact]) -> Vec<(String, String)> {
	facts
		.iter()
		.filter_map(|fact| Some((fact.label().to_owned(), fact.of(workout, units)?)))
		.collect()
}

/// The day it began, from when to when, and how long it took.
fn time(workout: &Workout, today: chrono::NaiveDate, format: TimeFormat) -> Element {
	let pause = (workout.pause_ms() > 0).then(|| duration(workout.pause_ms()));
	rsx! {
		dl { class: "fit-workout-time", aria_label: "Workout timing",
			{parts::stat("Date", &parts::day_and_year(workout.started_at.with_timezone(&Local).date_naive(), today))}
			{parts::stat("Time", &span(workout, today, format))}
			{parts::stat("Duration", &duration(workout.active_ms))}
			if let Some(pause) = pause { {parts::stat("Paused", &pause)} }
		}
	}
}

/// "4:00 – 5:04PM". An end a day or more later says which day it is.
fn span(workout: &Workout, today: chrono::NaiveDate, format: TimeFormat) -> String {
	let start = workout.started_at.with_timezone(&Local);
	let end = workout.ended_at.with_timezone(&Local);
	if end - start < chrono::Duration::days(1) {
		time_format::range(start, end, format)
	} else {
		format!(
			"{} – {}",
			time_format::clock(start, format),
			parts::when(workout.ended_at, today, format)
		)
	}
}

/// The whole way on the map. A workout that somebody typed in has none.
fn way(
	opened: &Opened,
	activity: &Activity,
	settings: &Settings,
	on_press: EventHandler<()>,
) -> Element {
	if opened.track.samples.len() < 2 {
		return rsx! {
			p { class: "fit-no-route hint",
				if opened.workout.origin == Origin::Entered { "No route was logged for this activity." }
				else { "The phone found too few positions for a route." }
			}
		};
	}
	rsx! {
		div { class: "fit-map-card fit-workout-map",
			map::Map {
				id: "fit-workout-map",
				first: route(&opened.track, activity, settings, settings.route_use == RouteStyleUse::Always),
				label: "Map of the route",
				moves: false,
				on_press,
			}
		}
	}
}

/// The numbers beside a chart.
fn beside(
	chart: Chart,
	workout: &Workout,
	track: &Track,
	activity: &Activity,
	units: Units,
) -> Vec<(String, String)> {
	match chart {
		Chart::Speed => facts(
			workout,
			units,
			&[Fact::Speed, Fact::SpeedTotal, Fact::TopSpeed],
		),
		Chart::Height => {
			let Some((low, high)) = series::range(&series::points(track, chart)) else {
				return facts(workout, units, &[Fact::Ascent, Fact::Descent]);
			};
			[
				("Lowest", low),
				("Highest", high),
				(Fact::Ascent.label(), workout.ascent_m),
				(Fact::Descent.label(), workout.descent_m),
			]
			.map(|(label, meters)| (label.to_owned(), units.elevation(meters)))
			.to_vec()
		}
		Chart::Heart => facts(workout, units, &[Fact::HeartMean, Fact::HeartMax]),
		Chart::Cadence => {
			let counted = match activity.counts {
				Counts::Nothing => "Repetitions",
				counts => counts.label(),
			};
			Fact::Repetitions
				.of(workout, units)
				.map(|count| (counted.to_owned(), count))
				.into_iter()
				.chain(facts(workout, units, &[Fact::Cadence]))
				.collect()
		}
	}
}

/// Why there is no chart in a part that has a route.
fn missing(chart: Chart) -> &'static str {
	match chart {
		Chart::Speed => "The phone did not move far enough for a chart.",
		Chart::Height => "The phone did not say how high it was.",
		Chart::Heart | Chart::Cadence => "Too little was measured for a chart.",
	}
}

fn primary_chart(
	readout: Readout,
	workout: &Workout,
	track: &Track,
	charts: &[Chart],
	units: Units,
	marks: Vec<(i64, String)>,
	picked: Signal<Option<i64>>,
) -> Element {
	let (title, points, unit, from_zero) = match readout {
		Readout::Distance => (
			"Distance over time",
			track
				.samples
				.iter()
				.zip(track.distances())
				.map(|(sample, meters)| Point {
					t: sample.t,
					value: units.long(meters),
				})
				.collect(),
			units.long_unit(),
			true,
		),
		Readout::Speed | Readout::Elevation => {
			let speed = readout == Readout::Speed;
			let chart = if speed { Chart::Speed } else { Chart::Height };
			let title = if speed {
				"Speed over time"
			} else {
				"Elevation over time"
			};
			if !charts.contains(&chart) {
				return rsx! { p { class: "hint", "{missing(chart)}" } };
			}
			(
				title,
				in_units(track, chart, units),
				chart.unit(units),
				speed,
			)
		}
		Readout::Energy => {
			return rsx! {
				p { class: "hint", "{units.energy_rate(workout.kcal_per_minute())} on average. Only the activity total is logged." }
			};
		}
	};
	if points.len() < 2 {
		return rsx! { p { class: "hint", "No route samples for this chart." } };
	}
	rsx! {
		Line { title, points, unit, length: workout.total_ms(), mean: None,
			marks, picked, from_zero }
	}
}

/// The numbers of a chart in the units they are shown in.
fn in_units(track: &Track, chart: Chart, units: Units) -> Vec<Point> {
	series::points(track, chart)
		.into_iter()
		.map(|point| Point {
			value: chart.in_units(point.value, units),
			..point
		})
		.collect()
}

fn mean(workout: &Workout, track: &Track, chart: Chart, units: Units) -> Option<f64> {
	let value = match chart {
		Chart::Speed => workout.speed(),
		Chart::Heart => workout.heart_mean,
		Chart::Cadence => workout.cadence(),
		Chart::Height => {
			let points = series::points(track, chart);
			points.iter().map(|point| point.value).sum::<f64>() / points.len().max(1) as f64
		}
	};
	(value.is_finite() && value != 0.0).then(|| chart.in_units(value, units))
}

/// How long was spent at each speed.
fn histogram(track: &Track, units: Units) -> Element {
	const TITLE: &str = "Time at each speed";
	let Some(histogram) = sections::speeds(track) else {
		if track.samples.is_empty() {
			return rsx! {};
		}
		return part(
			TITLE,
			Vec::new(),
			rsx! { p { class: "hint", "{missing(Chart::Speed)}" } },
		);
	};
	let bars: Vec<Bar> = histogram
		.ms
		.iter()
		.enumerate()
		.map(|(index, ms)| {
			let from = units.speed_value(histogram.from + histogram.width * index as f64);
			let to = units.speed_value(histogram.from + histogram.width * (index + 1) as f64);
			Bar {
				label: format!("{from:.1}"),
				name: format!(
					"{} to {} {}",
					trimmed(from, 1),
					trimmed(to, 1),
					units.speed_unit()
				),
				text: clock(*ms as i64),
				value: ms / 1000.0,
				known: *ms > 0.0,
				..Bar::default()
			}
		})
		.collect();
	part(
		TITLE,
		Vec::new(),
		rsx! {
			Bars { title: TITLE, bars, scale: Scale::Time, turned: true }
			p { class: "hint", "Minutes and seconds, by speed in {units.speed_unit()}" }
		},
	)
}

/// How long a lap can be, in what [`sections::split`] takes, with its name.
fn lengths(by: By, units: Units) -> Vec<(f64, String)> {
	match by {
		By::Distance => [0.5, 1.0, 2.0, 5.0, 10.0]
			.map(|long| {
				(
					units.from_long(long),
					format!("{} {}", trimmed(long, 1), units.long_unit()),
				)
			})
			.to_vec(),
		By::Time => [1, 5, 10, 30]
			.map(|minutes| (f64::from(minutes) * 60_000.0, format!("{minutes} min")))
			.to_vec(),
		By::Ascent | By::Descent => [25.0, 50.0, 100.0, 200.0]
			.map(|height| {
				(
					units.from_short(height),
					format!("{} {}", trimmed(height, 0), units.short_unit()),
				)
			})
			.to_vec(),
	}
}

/// The length laps have until another is chosen.
fn usual(by: By) -> usize {
	match by {
		By::Distance | By::Time => 1,
		By::Ascent | By::Descent => 2,
	}
}

/// The workout in laps of one length, the fastest and the slowest marked.
#[component]
fn Laps(opened: Arc<Opened>) -> Element {
	let tracker = use_context::<Tracker>();
	let units = tracker.units();
	let mut by = use_signal(|| By::Distance);
	let mut length = use_signal(|| usual(By::Distance));
	let mut pace = use_signal(|| true);
	let lengths = lengths(by(), units);
	let wanted = lengths
		.get(length())
		.or(lengths.first())
		.map_or(0.0, |(length, _)| *length);
	let laps = use_memo({
		let opened = opened.clone();
		move || {
			let lengths = self::lengths(by(), units);
			let wanted = lengths.get(length()).map_or(0.0, |(length, _)| *length);
			sections::split(&opened.track, by(), wanted)
		}
	});
	let laps = laps.read();
	let extremes = sections::extremes(&laps, by(), wanted);
	let rate = |speed: f64| {
		if pace() {
			units.pace(speed)
		} else {
			units.speed(speed)
		}
	};
	let mut total = (0.0, 0.0);
	let rows: Vec<_> = laps
		.iter()
		.enumerate()
		.map(|(index, lap)| {
			total.0 += lap.distance_m;
			total.1 += lap.active_ms;
			let mark = match extremes {
				Some((best, _)) if best == index => "fastest",
				Some((_, worst)) if worst == index => "slowest",
				_ => "",
			};
			let reached = match by() {
				By::Time => clock(total.1 as i64),
				_ => units.distance(total.0),
			};
			let took = match by() {
				By::Time => units.distance(lap.distance_m),
				_ => clock(lap.active_ms as i64),
			};
			(
				reached,
				took,
				rate(lap.speed()),
				lap.ascent_m,
				lap.descent_m,
				mark,
			)
		})
		.collect();
	let climbs = laps.iter().any(|lap| lap.ascent_m + lap.descent_m > 1.0);
	rsx! {
		section { class: "food-card",
			h3 { class: "fit-part", "Laps" }
			{segments(
				"Laps by",
				By::ALL.into_iter().filter(|by| climbs || matches!(by, By::Distance | By::Time)).map(|by| (by, by.label())),
				Some(by()),
				move |picked| {
					by.set(picked);
					length.set(usual(picked));
				},
			)}
			div { class: "food-chips", role: "group", aria_label: "Length of a lap",
				for (index, (_, name)) in lengths.iter().enumerate() {
					button {
						key: "{name}",
						class: "food-chip",
						r#type: "button",
						aria_pressed: (index == length()).to_string(),
						onclick: move |_| length.set(index),
						"{name}"
					}
				}
			}
			if rows.is_empty() {
				p { class: "hint", "The route is too short for this." }
			} else {
				div { class: "fit-table-scroll",
					table { class: "food-table fit-laps",
						thead {
							tr {
								th { scope: "col", if by() == By::Time { "Time" } else { "At" } }
								th { scope: "col", if by() == By::Time { "Distance" } else { "Time" } }
								th { scope: "col",
									button {
										class: "fit-link",
										r#type: "button",
										title: "Switch between pace and speed",
										onclick: move |_| pace.toggle(),
										if pace() { "Pace" } else { "Speed" }
									}
								}
								if climbs {
									th { scope: "col", "Up" }
									th { scope: "col", "Down" }
								}
							}
						}
						tbody {
							for (index, (reached, took, rate, up, down, mark)) in rows.into_iter().enumerate() {
								tr { key: "{index}", "data-mark": "{mark}",
									th { scope: "row", "{reached}" }
									td { "{took}" }
									td {
										"{rate}"
										if !mark.is_empty() {
											small { "{mark}" }
										}
									}
									if climbs {
										td { "{units.elevation(up)}" }
										td { "{units.elevation(down)}" }
									}
								}
							}
						}
					}
				}
			}
		}
	}
}

fn menu(opened: &Arc<Opened>, tracker: Tracker, mut over: Signal<Option<Over>>) -> Element {
	let workout = &opened.workout;
	let has_route = opened.track.samples.len() > 1;
	let is_last = tracker
		.data
		.read()
		.as_ref()
		.and_then(|data| data.workouts.first())
		.is_some_and(|last| last.id == workout.id);
	let id = workout.id.clone();
	let edited = workout.clone();
	let file = opened.clone();
	rsx! {
		Dialog { title: "Workout", on_close: move |()| over.set(None),
			div { class: "food-list",
				if has_route && is_last && device::RECORDS && tracker.recording().is_none() {
					{parts::action(Icon::Play, "Go on with it", "Record more of the same workout", move || {
						over.set(Some(Over::GoOn));
					})}
				}
				{parts::action(Icon::Pencil, "Edit", "Activity, time and comment", move || {
					tracker.open(Screen::Edit(Box::new(edited.clone())));
				})}
				if has_route {
					{parts::action(Icon::Cut, "Change start and end", "Cut off what does not belong to it", move || {
						tracker.open(Screen::Cut(id.clone()));
					})}
					{parts::action(Icon::Down, "Save as a GPX file", "The route, for other apps", move || {
						over.set(None);
						save_route(tracker, file.clone());
					})}
					{parts::action(Icon::Upload, "Upload to OpenStreetMap", "The route, to help map it", move || {
						over.set(Some(Over::Upload));
					})}
				}
				{parts::action(Icon::Trash, "Delete", "", move || over.set(Some(Over::Delete)))}
			}
		}
	}
}

fn save_route(tracker: Tracker, opened: Arc<Opened>) {
	let Some(activities) = tracker
		.data
		.peek()
		.as_ref()
		.map(|data| data.activities.clone())
	else {
		return;
	};
	spawn(async move {
		let name = format!("{}.gpx", gpx::file_name(&opened.workout, &activities));
		let text = gpx::write(&opened.workout, &opened.track, &activities);
		match device::save_file(&name, "application/gpx+xml", text.into_bytes()).await {
			Ok(true) => tracker.tell(format!("Saved {name}")),
			Ok(false) => {}
			Err(error) => tracker.fail(format!("Could not save the route: {error}")),
		}
	});
}

/// What the person has to say about it.
#[component]
fn Comment(workout: Workout, on_close: EventHandler<()>) -> Element {
	let tracker = use_context::<Tracker>();
	let mut text = use_signal(|| workout.comment.clone());
	let save = move |_| {
		let id = workout.id.clone();
		let comment = text.peek().trim().to_owned();
		on_close.call(());
		tracker.write(move |store| {
			if let Some(mut workout) = store.workout(&id)?
				&& workout.comment != comment
			{
				workout.comment = comment;
				store.put(&workout, None)?;
			}
			Ok(None)
		});
	};
	rsx! {
		Dialog {
			title: "Comment",
			on_close,
			unsaved: text() != workout.comment,
			footer: rsx! {
				button { class: "btn", r#type: "button", onclick: move |_| on_close.call(()), "Skip" }
				button { class: "btn primary", r#type: "button", onclick: save, "Save" }
			},
			textarea {
				class: "client-input fit-comment-field",
				aria_label: "Comment",
				placeholder: "How was it?",
				rows: "3",
				value: "{text}",
				oninput: move |event| text.set(event.value()),
			}
		}
	}
}

/// What the map of a finished route begins with.
fn route(track: &Track, activity: &Activity, settings: &Settings, colored: bool) -> Value {
	let mut first = map::look(settings);
	first["route"] = map::points(track);
	first["marks"] = route_marks(track, None, true);
	first["directions"] = true.into();
	first["fit"] = true.into();
	first["color"] = activity.color.clone().into();
	first["colors"] = json!(
		colored
			.then(|| series::colors(track, Chart::Speed, settings.route))
			.flatten()
	);
	first
}

const MAP: &str = "fit-route-map";

/// The route over the whole screen, with one or two of its charts. Sliding
/// over a chart shows where that was.
#[component]
pub fn Route(id: String) -> Element {
	let tracker = use_context::<Tracker>();
	let found = use_opened(&id);
	let picked = use_signal(|| None::<i64>);
	let mut chosen = use_signal(|| None::<Vec<Chart>>);
	let mut intervals = use_signal(|| true);
	let charts = use_memo(move || {
		let all = match &*found.read() {
			Found::Here(opened) => opened.charts.clone(),
			_ => Vec::new(),
		};
		chosen()
			.unwrap_or_else(|| all.first().copied().into_iter().collect())
			.into_iter()
			.filter(|chart| all.contains(chart))
			.collect::<Vec<_>>()
	});
	// The first of the charts colors the route.
	use_effect(move || {
		let Found::Here(opened) = &*found.read() else {
			return;
		};
		let settings = tracker.config.read().fitness.clone();
		let colors = match (settings.route_use, charts.read().first()) {
			(RouteStyleUse::Never, _) | (_, None) => None,
			(_, Some(chart)) => series::colors(&opened.track, *chart, settings.route),
		};
		map::set(MAP, &json!({"colors": colors}));
	});
	use_effect(move || {
		let Found::Here(opened) = &*found.read() else {
			return;
		};
		map::set(
			MAP,
			&json!({"marks": route_marks(&opened.track, picked(), intervals())}),
		);
	});
	let opened = match &*found.read() {
		Found::Here(opened) => opened.clone(),
		other => return waiting(other, "Route"),
	};
	let activity = tracker.activity(&opened.workout.activity);
	let units = tracker.units();
	let settings = tracker.settings();
	let marks: Vec<(i64, String)> = if intervals() {
		opened
			.track
			.marks
			.iter()
			.map(|mark| (mark.t, mark.name.clone()))
			.collect()
	} else {
		Vec::new()
	};
	rsx! {
		ScreenHead { title: activity.name.clone() }
		div { class: "fit-route",
			map::Map {
				id: MAP,
				first: route(&opened.track, &activity, &settings, settings.route_use != RouteStyleUse::Never),
				label: "Map of the route",
			}
		}
		if !opened.charts.is_empty() {
			div { class: "fit-panel fit-route-charts",
				div { class: "food-chips", role: "group", aria_label: "Charts",
					for chart in opened.charts.iter().copied() {
						button {
							key: "{chart.label()}",
							class: "food-chip",
							r#type: "button",
							aria_pressed: charts.read().contains(&chart).to_string(),
							onclick: move |_| {
								let mut now = charts.peek().clone();
								if let Some(index) = now.iter().position(|shown| *shown == chart) {
									now.remove(index);
								} else {
									// Two fit on the screen; the newer one takes the older one's place.
									now.truncate(1);
									now.insert(0, chart);
								}
								chosen.set(Some(now));
							},
							"{chart.label()}"
						}
					}
					if !opened.track.marks.is_empty() {
						button {
							class: "food-chip",
							r#type: "button",
							aria_pressed: intervals().to_string(),
							onclick: move |_| intervals.toggle(),
							"Intervals"
						}
					}
				}
				for chart in charts.read().iter().copied() {
					Line {
						key: "{chart.label()}",
						title: chart.label(),
						points: in_units(&opened.track, chart, units),
						unit: chart.unit(units),
						length: opened.workout.total_ms(),
						mean: mean(&opened.workout, &opened.track, chart, units),
						marks: marks.clone(),
						picked,
						from_zero: chart == Chart::Speed,
					}
				}
			}
		}
	}
}

fn route_marks(track: &Track, picked: Option<i64>, intervals: bool) -> Value {
	let mut marks = map::marks(track);
	if !intervals {
		marks.retain(|mark| mark.kind != map::Kind::Named);
	}
	if let Some(place) = picked.and_then(|time| place(track, time)) {
		marks.push(map::Mark {
			kind: map::Kind::Here,
			place,
			name: String::new(),
		});
	}
	marks.iter().map(map::mark).collect()
}

/// Where somebody was `t` milliseconds after the start.
fn place(track: &Track, t: i64) -> Option<(f64, f64)> {
	let samples = &track.samples;
	let after = samples.partition_point(|sample| sample.t < t);
	let (Some(before), Some(next)) = (
		after.checked_sub(1).and_then(|index| samples.get(index)),
		samples.get(after),
	) else {
		return samples
			.get(after.min(samples.len().checked_sub(1)?))
			.map(|sample| sample.place());
	};
	let share = (t - before.t) as f64 / (next.t - before.t).max(1) as f64;
	let between = |from: f64, to: f64| from + (to - from) * share;
	Some((between(before.lat, next.lat), between(before.lon, next.lon)))
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::fitness::workout::Sample;

	#[test]
	fn a_moment_between_two_points_is_between_them_on_the_map() {
		let sample = |t: i64, lat: f64| Sample {
			t,
			lat,
			lon: 13.0,
			height: None,
			speed: 1.0,
		};
		let track = Track {
			samples: vec![sample(0, 50.0), sample(10_000, 51.0)],
			..Track::default()
		};
		assert_eq!(place(&track, 0), Some((50.0, 13.0)));
		assert_eq!(place(&track, 2500), Some((50.25, 13.0)));
		assert_eq!(place(&track, 99_000), Some((51.0, 13.0)));
		assert_eq!(place(&Track::default(), 5), None);
	}

	#[test]
	fn laps_are_a_kilometer_or_a_mile_to_begin_with() {
		use zenosyne_core::units::DistanceUnit;
		let metric = lengths(By::Distance, Units::default());
		assert_eq!(metric[usual(By::Distance)], (1000.0, "1 km".into()));
		let units = Units {
			distance: DistanceUnit::Miles,
			..Units::default()
		};
		let miles = lengths(By::Distance, units);
		assert!((miles[1].0 - 1609.344).abs() < 0.01);
		assert_eq!(lengths(By::Time, Units::default())[1].0, 300_000.0);
		assert_eq!(
			lengths(By::Ascent, Units::default())[usual(By::Ascent)].1,
			"100 m"
		);
	}
}

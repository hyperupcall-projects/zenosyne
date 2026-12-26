// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! Entering a workout by hand, changing one, and cutting off its start or
//! end. After FitoTrack's `ui/workout/enter` and `EditWorkoutStartEndScreen`.

use std::sync::Arc;

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use dioxus::prelude::*;
use serde_json::json;
use zenosyne_core::fitness::activity::{OTHER, RUNNING};
use zenosyne_core::fitness::calories::USUAL_WEIGHT_KG;
use zenosyne_core::fitness::units::{clock, trimmed};
use zenosyne_core::fitness::{Activity, Origin, Track, Units, Workout, workout};
use zenosyne_core::motion::Cue;

use super::opened::{Found, Opened, use_opened, waiting};
use super::{Notice, Screen, ScreenHead, Tracker, map, parts};
use crate::food::widgets::{Icon, NumberField, icon, parse};

/// What entering by hand begins with: an hour of an activity, or ten minutes
/// of running, just now or that many days `ago`.
pub fn blank(activity: &str, ago: Duration) -> Workout {
	let is_run = activity == RUNNING;
	let length = Duration::minutes(if is_run { 10 } else { 60 });
	let start = zenosyne_core::clock::utc_now() - length - ago;
	let mut workout = Workout::new(activity, start, length);
	workout.origin = Origin::Entered;
	if is_run {
		workout.distance_m = 500.0;
	}
	workout
}

/// What was typed, before it is a workout.
#[derive(Debug, Clone, PartialEq)]
struct Form {
	activity: Activity,
	date: String,
	time: String,
	hours: String,
	minutes: String,
	seconds: String,
	distance: String,
	/// Empty to have it worked out.
	energy: String,
	comment: String,
}

/// Puts what was typed into `workout`, or says what is wrong with it.
fn read(
	form: &Form,
	workout: &Workout,
	units: Units,
	weight_kg: f64,
	now: DateTime<Utc>,
) -> Result<Workout, String> {
	let date: NaiveDate = form.date.parse().map_err(|_| "Choose a date.")?;
	let time = NaiveTime::parse_from_str(&form.time, "%H:%M")
		.or_else(|_| NaiveTime::parse_from_str(&form.time, "%H:%M:%S"))
		.map_err(|_| "Choose a time.")?;
	let was = workout.started_at.with_timezone(&Local);
	// The minute was not touched, so its seconds stay.
	let start = if was.date_naive() == date && was.format("%H:%M").to_string() == form.time {
		workout.started_at
	} else {
		Local
			.from_local_datetime(&date.and_time(time))
			.earliest()
			.ok_or("The clocks skipped that time.")?
			.with_timezone(&Utc)
	};
	let number = |text: &str| {
		if text.trim().is_empty() {
			Some(0.0)
		} else {
			parse(text).filter(|value| *value >= 0.0)
		}
	};
	let (Some(hours), Some(minutes), Some(seconds)) = (
		number(&form.hours),
		number(&form.minutes),
		number(&form.seconds),
	) else {
		return Err("The duration is not a number.".into());
	};
	let total = ((hours * 3600.0 + minutes * 60.0 + seconds) * 1000.0) as i64;
	if total < 1000 {
		return Err("The duration is too short.".into());
	}
	if total > 7 * 24 * 3_600_000 {
		return Err("The duration is too long.".into());
	}
	let distance = number(&form.distance).ok_or("The distance is not a number.")?;
	if start > now {
		return Err("The workout is in the future.".into());
	}
	let pauses = workout.pause_ms().min(total);
	let before = workout.total_ms();
	let mut changed = workout.clone();
	changed.activity = form.activity.id.clone();
	changed.comment = form.comment.trim().to_owned();
	changed.move_to(start);
	// What is shown is rounded to seconds, and so may not be a change.
	if total / 1000 != before / 1000 {
		changed.ended_at = start + Duration::milliseconds(total);
		changed.active_ms = total - pauses;
	}
	if form.distance != distance_text(workout.distance_m, units) {
		changed.distance_m = units.from_long(distance);
	}
	// Its energy may have been measured, so it is only estimated again when
	// something it follows from is another.
	if form.energy != energy_text(workout, units) && !form.energy.trim().is_empty() {
		changed.energy_kcal = parse(&form.energy)
			.filter(|energy| *energy >= 0.0)
			.map(|energy| units.energy_from_input(energy))
			.ok_or("The energy is not a number.")?;
	} else if form.energy.trim().is_empty()
		|| (&changed.activity, changed.active_ms, changed.distance_m)
			!= (&workout.activity, workout.active_ms, workout.distance_m)
		|| workout.energy_kcal <= 0.0
	{
		changed.burn(&form.activity, weight_kg);
		// Nothing to work it out from, so what was typed stays.
		if changed.energy_kcal <= 0.0 && !form.energy.trim().is_empty() {
			changed.energy_kcal = workout.energy_kcal;
		}
	}
	Ok(changed)
}

/// Its energy as it is typed, or nothing before there is any.
fn energy_text(workout: &Workout, units: Units) -> String {
	if workout.energy_kcal > 0.0 {
		units.energy_value(workout.energy_kcal).to_string()
	} else {
		String::new()
	}
}

fn distance_text(meters: f64, units: Units) -> String {
	trimmed(units.long(meters), 3)
}

#[component]
pub fn Edit(workout: Workout) -> Element {
	let tracker = use_context::<Tracker>();
	let units = tracker.units();
	let is_new = use_hook(|| {
		tracker
			.data
			.peek()
			.as_ref()
			.is_none_or(|data| data.workout(&workout.id).is_none())
	});
	let start = workout.started_at.with_timezone(&Local);
	let total = workout.total_ms() / 1000;
	let mut activity = use_signal(|| tracker.activity(&workout.activity));
	let mut date = use_signal(|| start.format("%Y-%m-%d").to_string());
	let mut time = use_signal(|| start.format("%H:%M").to_string());
	let hours = use_signal(|| (total / 3600).to_string());
	let minutes = use_signal(|| (total / 60 % 60).to_string());
	let seconds = use_signal(|| (total % 60).to_string());
	let mut distance = use_signal(|| distance_text(workout.distance_m, units));
	let energy = use_signal(|| energy_text(&workout, units));
	let mut comment = use_signal(|| workout.comment.clone());
	let mut picking = use_signal(|| false);
	let mut wrong = use_signal(|| None::<String>);
	let has_route = use_resource({
		let id = workout.id.clone();
		move || {
			let store = tracker.store.peek().clone();
			let id = id.clone();
			async move {
				crate::editor::worker(move || Ok(!store.track(&id)?.samples.is_empty()))
					.await
					.unwrap_or(false)
			}
		}
	})()
	.unwrap_or(false);
	let form = use_memo(move || Form {
		activity: activity(),
		date: date(),
		time: time(),
		hours: hours(),
		minutes: minutes(),
		seconds: seconds(),
		distance: distance(),
		energy: energy(),
		comment: comment(),
	});
	let opened = use_hook(|| form.peek().clone());
	let weight = tracker
		.data
		.read()
		.as_ref()
		.and_then(|data| data.weight_kg)
		.unwrap_or(USUAL_WEIGHT_KG);
	// What it comes to when nobody types it.
	let estimate = {
		let form = Form {
			energy: String::new(),
			..form()
		};
		read(&form, &workout, units, weight, DateTime::<Utc>::MAX_UTC)
			.ok()
			.filter(|workout| workout.energy_kcal > 0.0)
			.map_or(String::new(), |workout| {
				format!("About {}", units.energy_value(workout.energy_kcal))
			})
	};
	let is_other = activity.read().id == OTHER;
	let save = {
		let workout = workout.clone();
		move |_| {
			let form = form.peek().clone();
			let now = zenosyne_core::clock::utc_now();
			match read(&form, &workout, units, weight, now) {
				Err(message) => wrong.set(Some(message)),
				Ok(changed) => {
					let id = changed.id.clone();
					if is_new {
						crate::motion::cue_on(Cue::Habit, ".fit-heading");
						tracker.done();
						tracker.open(Screen::Workout(id));
					} else {
						tracker.back();
					}
					tracker.write(move |store| {
						store.put(&changed, None)?;
						if is_new {
							store.queue_export(&changed.id)?;
						}
						Ok(Some(Notice::new(if is_new {
							"Added the workout"
						} else {
							"Changed the workout"
						})))
					});
				}
			}
		}
	};
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	rsx! {
		ScreenHead {
			title: if is_new { "Enter a workout" } else { "Edit the workout" },
			unsaved: form() != opened,
		}
		div { class: "food-body",
			section { class: "food-card",
				button {
					class: "food-row fit-activity",
					r#type: "button",
					onclick: move |_| picking.set(true),
					{parts::badge(&activity.read(), 44)}
					span { class: "food-row-text",
						strong { "{activity.read().name}" }
						span { class: "hint", "Press to change" }
					}
					{icon(Icon::Expand, 20)}
				}
			}
			section { class: "food-card",
				div { class: "food-fields",
					label { class: "food-field",
						span { class: "food-field-label", "Date" }
						input {
							class: "client-input",
							r#type: "date",
							value: "{date}",
							oninput: move |event| date.set(event.value()),
						}
					}
					label { class: "food-field",
						span { class: "food-field-label", "Start" }
						input {
							class: "client-input",
							r#type: "time",
							value: "{time}",
							oninput: move |event| time.set(event.value()),
						}
					}
				}
				if has_route {
					p { class: "hint", "It took {clock(workout.total_ms())}. To shorten it, change its start and end from the workout's menu." }
				} else {
					div { class: "food-fields fit-duration",
						NumberField { label: "Hours", value: hours }
						NumberField { label: "Minutes", value: minutes }
						NumberField { label: "Seconds", value: seconds }
					}
				}
				NumberField { label: "Distance", value: distance, unit: units.long_unit() }
				NumberField {
					label: "Energy burned",
					value: energy,
					unit: units.energy_unit(),
					placeholder: estimate,
				}
				p { class: "hint",
					if is_other {
						"This cannot be worked out for you, so enter it if you know it."
					} else {
						"Leave it empty to have it worked out from the activity, how long it took and your weight."
					}
				}
				label { class: "food-field",
					span { class: "food-field-label",
						if is_other { "What it was" } else { "Comment" }
					}
					textarea {
						class: "client-input fit-comment-field",
						rows: "3",
						value: "{comment}",
						oninput: move |event| comment.set(event.value()),
					}
				}
			}
			if let Some(message) = wrong() {
				p { class: "error-text", role: "alert", "{message}" }
			}
		}
		div { class: "food-foot",
			button { class: "btn primary food-wide", r#type: "button", onclick: save, "Save" }
		}
		if picking() {
			parts::ActivityPicker {
				title: "Activity",
				activities: data.activities.clone(),
				recent: data.recent.clone(),
				current: activity.read().id.clone(),
				on_close: move |()| picking.set(false),
				on_pick: move |id: String| {
					// The distance a new one begins with is a run's.
					if is_new && id != RUNNING && *distance.peek() == distance_text(workout.distance_m, units) {
						distance.set(String::new());
					}
					activity.set(tracker.activity(&id));
					picking.set(false);
				},
			}
		}
	}
}

const MAP: &str = "fit-cut-map";

/// Cutting off the start or the end of a route.
#[component]
pub fn Cut(id: String) -> Element {
	let found = use_opened(&id);
	let opened = match &*found.read() {
		Found::Here(opened) if opened.track.samples.len() > 1 => opened.clone(),
		Found::Here(_) => return waiting(&Found::Missing, "Start and end"),
		other => return waiting(other, "Start and end"),
	};
	rsx! { CutRoute { opened } }
}

#[component]
fn CutRoute(opened: Arc<Opened>) -> Element {
	let tracker = use_context::<Tracker>();
	let last = opened.track.samples.len() - 1;
	let mut from = use_signal(|| 0usize);
	let mut to = use_signal(|| last);
	let mut asking = use_signal(|| false);
	let activity = tracker.activity(&opened.workout.activity);
	let units = tracker.units();
	let color = use_hook(|| number(&activity.color));
	let first = use_hook(|| {
		let mut first = map::look(&tracker.config.peek().fitness);
		first["route"] = map::points(&opened.track);
		first["fit"] = true.into();
		first["color"] = activity.color.clone().into();
		first
	});
	use_effect({
		let opened = opened.clone();
		move || {
			let samples = &opened.track.samples;
			let (from, to) = (from(), to());
			let colors: Vec<u32> = (0..samples.len())
				.map(|index| {
					if index > from && index <= to {
						color
					} else {
						0x9e_9e_9e
					}
				})
				.collect();
			let marks = [(from, map::Kind::Start), (to, map::Kind::End)].map(|(index, kind)| {
				map::mark(&map::Mark {
					kind,
					place: samples[index].place(),
					name: String::new(),
				})
			});
			map::set(MAP, &json!({"colors": colors, "marks": marks}));
		}
	});
	let samples = &opened.track.samples;
	let whole = from() == 0 && to() == last;
	// The whole track counts for the ends, as a workout begins before its
	// first point.
	let start = move |samples: &Track| {
		if from() == 0 {
			0
		} else {
			samples.samples[from()].t
		}
	};
	let end = move |samples: &Track, total: i64| {
		if to() == last {
			total
		} else {
			samples.samples[to()].t
		}
	};
	let (begins, ends) = (
		start(&opened.track),
		end(&opened.track, opened.workout.total_ms()),
	);
	let distances = use_hook(|| opened.track.distances());
	let distance = distances[to()] - distances[from()];
	let slider =
		move |label: &'static str, mut at: Signal<usize>, low: usize, high: usize, t: i64| {
			let mut step = move |by: isize| {
				let next = at.peek().saturating_add_signed(by).clamp(low, high);
				at.set(next);
			};
			rsx! {
				div { class: "fit-cut", key: "{label}",
					span { class: "fit-cut-head",
						strong { "{label}" }
						span { class: "hint", "{clock(t)}" }
					}
					div { class: "fit-cut-row",
						button {
							class: "food-round",
							r#type: "button",
							title: "{label} a point earlier",
							aria_label: "{label} a point earlier",
							onclick: move |_| step(-1),
							{icon(Icon::Previous, 22)}
						}
						input {
							r#type: "range",
							min: "0",
							max: "{last}",
							value: "{at}",
							aria_label: "{label}",
							"aria-valuetext": "{clock(t)}",
							oninput: move |event| {
								if let Ok(value) = event.value().parse::<f64>() {
									at.set((value as usize).clamp(low, high));
								}
							},
						}
						button {
							class: "food-round",
							r#type: "button",
							title: "{label} a point later",
							aria_label: "{label} a point later",
							onclick: move |_| step(1),
							{icon(Icon::Next, 22)}
						}
					}
				}
			}
		};
	let save = {
		let opened = opened.clone();
		move |()| {
			asking.set(false);
			let weight = tracker
				.data
				.peek()
				.as_ref()
				.and_then(|data| data.weight_kg)
				.unwrap_or(USUAL_WEIGHT_KG);
			let (short, track) = workout::cut(
				&opened.workout,
				&opened.track,
				begins,
				ends,
				&activity,
				weight,
			);
			tracker.back();
			tracker.write(move |store| {
				store.put(&short, Some(&track))?;
				Ok(Some(Notice::new("Changed the start and end")))
			});
		}
	};
	rsx! {
		ScreenHead { title: "Start and end" }
		div { class: "fit-route",
			map::Map { id: MAP, first, label: "Map of the route with the part that is kept" }
		}
		div { class: "fit-panel",
			p { class: "hint", "What is gray on the map is cut off. {units.distance(distance)} in {clock(ends - begins)} are kept, of {samples.len()} points." }
			{slider("Start", from, 0, to().saturating_sub(1), begins)}
			{slider("End", to, from() + 1, last, ends)}
			div { class: "fit-buttons",
				button {
					class: "btn",
					r#type: "button",
					disabled: whole,
					onclick: move |_| {
						from.set(0);
						to.set(last);
					},
					"Undo"
				}
				button {
					class: "btn primary",
					r#type: "button",
					disabled: whole,
					onclick: move |_| asking.set(true),
					"Cut"
				}
			}
		}
		if asking() {
			parts::Confirm {
				title: "Cut the workout?",
				text: "The gray parts of the route are deleted for good, and its numbers are worked out again.",
				yes: "Cut",
				danger: true,
				on_yes: save,
				on_no: move |()| asking.set(false),
			}
		}
	}
}

/// `#rrggbb` as a number.
fn number(color: &str) -> u32 {
	u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or(0xc4_3d_1b)
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::fitness::Activities;

	fn form(workout: &Workout) -> Form {
		let start = workout.started_at.with_timezone(&Local);
		let total = workout.total_ms() / 1000;
		Form {
			activity: Activities::default().get(&workout.activity).clone(),
			date: start.format("%Y-%m-%d").to_string(),
			time: start.format("%H:%M").to_string(),
			hours: (total / 3600).to_string(),
			minutes: (total / 60 % 60).to_string(),
			seconds: (total % 60).to_string(),
			distance: distance_text(workout.distance_m, Units::default()),
			energy: energy_text(workout, Units::default()),
			comment: workout.comment.clone(),
		}
	}

	#[test]
	fn what_is_not_changed_stays_as_it_was_measured() {
		let start = Utc.with_ymd_and_hms(2030, 5, 4, 10, 20, 37).unwrap();
		let mut workout = Workout::new(RUNNING, start, Duration::milliseconds(1_812_345));
		workout.active_ms = 1_700_111;
		workout.distance_m = 5_123.456_7;
		workout.ascent_m = 80.0;
		workout.repetitions = 4000;
		workout.energy_kcal = 321.0;
		let now = start + Duration::days(1);
		let read = |form: &Form| read(form, &workout, Units::default(), 70.0, now);
		let mut form = form(&workout);
		form.comment = "Windy ".into();
		let same = read(&form).unwrap();
		assert_eq!(same.started_at, start);
		assert_eq!(same.active_ms, 1_700_111);
		assert_eq!(same.distance_m, 5_123.456_7);
		assert_eq!(same.repetitions, 4000);
		assert_eq!(same.comment, "Windy");
		assert_eq!(same.energy_kcal, 321.0);

		form.minutes = "40".into();
		form.distance = "6,5".into();
		let longer = read(&form).unwrap();
		assert_eq!(longer.total_ms(), 2_412_000);
		assert_eq!(longer.pause_ms(), workout.pause_ms());
		assert_eq!(longer.distance_m, 6500.0);
		assert!(longer.energy_kcal > 0.0 && longer.energy_kcal != 321.0);
	}

	#[test]
	fn what_cannot_have_been_is_refused() {
		let now = zenosyne_core::clock::utc_now();
		let workout = blank(RUNNING, Duration::zero());
		let refused = |change: fn(&mut Form)| {
			let mut form = form(&workout);
			change(&mut form);
			read(&form, &workout, Units::default(), 70.0, now).is_err()
		};
		assert!(!refused(|_| {}));
		assert!(refused(|form| form.date = "2999-01-01".into()));
		assert!(refused(|form| form.date = String::new()));
		assert!(refused(|form| form.distance = "far".into()));
		assert!(refused(|form| form.distance = "-1".into()));
		assert!(refused(|form| form.energy = "a lot".into()));
		assert!(refused(|form| {
			form.minutes = "0".into();
		}));
	}

	#[test]
	fn energy_is_worked_out_unless_it_is_typed() {
		let now = zenosyne_core::clock::utc_now();
		let workout = blank("15675", Duration::zero());
		let read = |form: &Form, of: &Workout| read(form, of, Units::default(), 80.0, now).unwrap();
		let mut form = form(&workout);
		assert_eq!(form.energy, "");
		assert_eq!(workout.origin, Origin::Entered);
		let tennis = read(&form, &workout);
		assert!((600.0..620.0).contains(&tennis.energy_kcal), "{tennis:?}");
		form.energy = "450".into();
		let typed = read(&form, &workout);
		assert_eq!(typed.energy_kcal, 450.0);
		// It stays with the workout until something else about it changes.
		assert_eq!(read(&form, &typed).energy_kcal, 450.0);
		form.minutes = "30".into();
		assert!(read(&form, &typed).energy_kcal > 850.0);
		form.minutes = "0".into();
		form.energy = String::new();
		assert_eq!(read(&form, &typed).energy_kcal, tennis.energy_kcal);

		let mut stairs = blank("other", Duration::zero());
		stairs.energy_kcal = 120.0;
		let mut form = self::form(&stairs);
		form.minutes = "15".into();
		assert_eq!(read(&form, &stairs).energy_kcal, 120.0);
	}

	#[test]
	fn a_color_is_read_as_a_number() {
		assert_eq!(number("#43a047"), 0x43_a0_47);
	}
}

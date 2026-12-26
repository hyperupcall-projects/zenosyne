// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! Activities and interval sets of the person's own. After FitoTrack's
//! `ui/settings/workout_type` and `ui/settings/interval`.

use dioxus::prelude::*;
use zenosyne_core::fitness::activity::{AUTO, Counts, Picture};
use zenosyne_core::fitness::units::{clock, trimmed};
use zenosyne_core::fitness::{Activity, Interval, IntervalSet, new_id};

use super::{Notice, Screen, ScreenHead, Tracker, parts, settings};
use crate::food::widgets::{Icon, NumberField, TextField, choices, empty, icon, parse};

/// The colors an activity can have. White pictures are readable on all of them.
const COLORS: [(&str, &str); 12] = [
	("#43a047", "Green"),
	("#009688", "Teal"),
	("#0288d1", "Light blue"),
	("#3949ab", "Blue"),
	("#8e24aa", "Purple"),
	("#d81b60", "Pink"),
	("#e53935", "Red"),
	("#fb8c00", "Orange"),
	("#c0a000", "Yellow"),
	("#6d4c41", "Brown"),
	("#546e7a", "Gray blue"),
	("#616161", "Gray"),
];

#[component]
pub fn List() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	let own = data.activities.own();
	let built_in: Vec<Activity> = data
		.activities
		.all()
		.iter()
		.filter(|activity| activity.is_built_in() && activity.id != AUTO)
		.cloned()
		.collect();
	rsx! {
		ScreenHead { title: "Activities" }
		div { class: "food-body",
			if own.is_empty() {
				{empty("None of your own yet", "Add one that is not in the list of all activities either.")}
			} else {
				div { class: "food-card food-list fit-list",
					for activity in own.iter().cloned() {
						button {
							key: "{activity.id}",
							class: "food-row",
							r#type: "button",
							onclick: {
								let activity = activity.clone();
								move |_| tracker.open(Screen::Activity(Box::new(activity.clone())))
							},
							{parts::badge(&activity, 40)}
							span { class: "food-row-text", strong { "{activity.name}" } }
							{icon(Icon::Next, 18)}
						}
					}
				}
			}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::Activity(Box::new(Activity::blank()))),
				"Add an activity"
			}
			section { class: "food-section",
				div { class: "food-section-head", h3 { "Always there" } }
				div { class: "food-card fit-built-in",
					for activity in built_in {
						span { key: "{activity.id}",
							{parts::badge(&activity, 28)}
							"{activity.name}"
						}
					}
				}
			}
		}
	}
}

/// Puts what was typed into `activity`, or says what is wrong with it.
fn read(activity: &Activity, name: &str, distance: &str, met: &str) -> Result<Activity, String> {
	let name = name.trim();
	if name.is_empty() {
		return Err("Give it a name.".into());
	}
	let min_distance = parse(distance)
		.filter(|meters| (1.0..=1000.0).contains(meters))
		.ok_or("The distance between points must be from 1 to 1000 m.")?;
	let met = if met.trim().is_empty() {
		0.0
	} else {
		parse(met)
			.filter(|met| (0.0..=30.0).contains(met))
			.ok_or("The effort must be from 0 to 30.")?
	};
	Ok(Activity {
		name: name.to_owned(),
		min_distance,
		met,
		..activity.clone()
	})
}

#[component]
pub fn Edit(activity: Activity) -> Element {
	let tracker = use_context::<Tracker>();
	let is_new = activity.name.is_empty();
	let mut draft = use_signal(|| activity.clone());
	let name = use_signal(|| activity.name.clone());
	let distance = use_signal(|| trimmed(activity.min_distance, 1));
	let met = use_signal(|| {
		if activity.met > 0.0 {
			trimmed(activity.met, 1)
		} else {
			String::new()
		}
	});
	let fields = move || (draft(), name(), distance(), met());
	let opened = use_hook(fields);
	let mut wrong = use_signal(|| None::<String>);
	let mut deleting = use_signal(|| false);
	let used = tracker.data.read().as_ref().map_or(0, |data| {
		data.workouts
			.iter()
			.filter(|workout| workout.activity == activity.id)
			.count()
	});
	let save = move |_| match read(&draft.peek(), &name.peek(), &distance.peek(), &met.peek()) {
		Err(message) => wrong.set(Some(message)),
		Ok(activity) => {
			tracker.back();
			tracker.write(move |store| store.put_activity(&activity).map(|()| None));
		}
	};
	let id = activity.id.clone();
	rsx! {
		ScreenHead {
			title: if is_new { "New activity" } else { "Activity" },
			unsaved: fields() != opened,
			actions: (!is_new).then(|| rsx! {
				button {
					class: "food-round",
					r#type: "button",
					title: "Delete",
					aria_label: "Delete",
					onclick: move |_| deleting.set(true),
					{icon(Icon::Trash, 22)}
				}
			}),
		}
		div { class: "food-body",
			section { class: "food-card",
				div { class: "fit-heading",
					{parts::badge(&draft.read(), 56)}
					TextField { label: "Name", value: name, placeholder: "Skiing" }
				}
				p { class: "food-field-label", "Picture" }
				div { class: "fit-pictures", role: "radiogroup", aria_label: "Picture",
					for picture in Picture::ALL {
						button {
							key: "{picture.label()}",
							r#type: "button",
							role: "radio",
							title: "{picture.label()}",
							aria_label: "{picture.label()}",
							aria_checked: (draft.read().picture == picture).to_string(),
							onclick: move |_| draft.write().picture = picture,
							{parts::picture(picture, 26)}
						}
					}
				}
				p { class: "food-field-label", "Color" }
				div { class: "fit-colors", role: "radiogroup", aria_label: "Color",
					for (color, name) in COLORS {
						button {
							key: "{color}",
							r#type: "button",
							role: "radio",
							style: "--activity:{color}",
							title: "{name}",
							aria_label: "{name}",
							aria_checked: (draft.read().color == color).to_string(),
							onclick: move |_| draft.write().color = color.to_owned(),
							if draft.read().color == color {
								{icon(Icon::Check, 20)}
							}
						}
					}
				}
			}
			section { class: "food-card",
				{choices(
					"What is counted",
					Counts::ALL.map(|counts| (counts, counts.label(), match counts {
						Counts::Nothing => "Time, distance and heights only",
						Counts::Steps => "With the phone's step sensor",
						Counts::Strokes => "Shown as a cadence",
						Counts::Repetitions => "Shown as a frequency",
					})),
					draft.read().counts,
					move |counts| draft.write().counts = counts,
				)}
			}
			section { class: "food-card",
				NumberField { label: "Effort (MET)", value: met, placeholder: "Not known" }
				p { class: "hint", "How many times more energy it takes than resting: walking about 3.5, running 8 to 12, skiing 7. Without it, no energy is worked out." }
				NumberField { label: "Distance between points", value: distance, unit: "m" }
				p { class: "hint", "A shorter distance follows bends better. A longer one keeps GPS from adding to the distance." }
			}
			if let Some(message) = wrong() {
				p { class: "error-text", role: "alert", "{message}" }
			}
		}
		div { class: "food-foot",
			button { class: "btn primary food-wide", r#type: "button", onclick: save, "Save" }
		}
		if deleting() {
			parts::Confirm {
				title: "Delete this activity?",
				text: match used {
					0 => "It has no workouts.".to_owned(),
					1 => "Its workout stays, as Other.".to_owned(),
					_ => format!("Its {used} workouts stay, as Other."),
				},
				yes: "Delete",
				danger: true,
				on_no: move |()| deleting.set(false),
				on_yes: move |()| {
					let id = id.clone();
					tracker.back();
					tracker.write(move |store| {
						store.delete_activity(&id)?;
						Ok(Some(Notice::new("Deleted the activity")))
					});
				},
			}
		}
	}
}

#[component]
pub fn Sets() -> Element {
	let tracker = use_context::<Tracker>();
	let data = tracker.data.read();
	let Some(data) = data.as_ref() else {
		return rsx! {};
	};
	rsx! {
		ScreenHead { title: "Intervals" }
		div { class: "food-body",
			p { class: "hint", "A set is said aloud over and over during a workout: “Run”, two minutes later “Walk”. Choose one before you start." }
			if !data.intervals.is_empty() {
				div { class: "food-card food-list fit-list",
					for set in data.intervals.iter().cloned() {
						button {
							key: "{set.id}",
							class: "food-row",
							r#type: "button",
							onclick: {
								let set = set.clone();
								move |_| tracker.open(Screen::IntervalSet(Box::new(set.clone())))
							},
							span { class: "food-chip-icon", {icon(Icon::Repeat, 22)} }
							span { class: "food-row-text",
								strong { "{set.name}" }
								span { class: "hint", "{summary(&set)}" }
							}
							{icon(Icon::Next, 18)}
						}
					}
				}
			}
			button {
				class: "btn primary food-wide",
				r#type: "button",
				onclick: move |_| tracker.open(Screen::IntervalSet(Box::new(IntervalSet {
					id: new_id(),
					..IntervalSet::default()
				}))),
				"Add a set"
			}
			if tracker.settings().voice.aloud == zenosyne_core::fitness::profile::Aloud::Never {
				p { class: "hint",
					"Announcements are off, so intervals are only shown. "
					button {
						class: "fit-link",
						r#type: "button",
						onclick: move |_| tracker.open(Screen::Settings(settings::Page::Voice)),
						"Change that"
					}
				}
			}
		}
	}
}

/// "Run, Walk · 5:00"
fn summary(set: &IntervalSet) -> String {
	let names: Vec<&str> = set
		.intervals
		.iter()
		.map(|interval| interval.name.as_str())
		.collect();
	format!("{} · {}", names.join(", "), clock(set.length_ms()))
}

/// An interval as it is typed.
#[derive(Clone, PartialEq, Debug)]
struct Row {
	key: u32,
	name: String,
	minutes: String,
	seconds: String,
}

impl Row {
	fn of(key: u32, interval: &Interval) -> Self {
		Self {
			key,
			name: interval.name.clone(),
			minutes: (interval.seconds / 60).to_string(),
			seconds: (interval.seconds % 60).to_string(),
		}
	}

	fn read(&self) -> Result<Interval, String> {
		let name = self.name.trim();
		if name.is_empty() {
			return Err("Every interval needs a name, which is what is said.".into());
		}
		let number = |text: &str| {
			if text.trim().is_empty() {
				Some(0.0)
			} else {
				parse(text).filter(|value| *value >= 0.0)
			}
		};
		let seconds = number(&self.minutes)
			.zip(number(&self.seconds))
			.map(|(minutes, seconds)| (minutes * 60.0 + seconds).round())
			.filter(|seconds| (1.0..=86_400.0).contains(seconds))
			.ok_or_else(|| format!("Say how long “{name}” takes."))?;
		Ok(Interval {
			name: name.to_owned(),
			seconds: seconds as u32,
		})
	}
}

#[component]
pub fn SetEdit(set: IntervalSet) -> Element {
	let tracker = use_context::<Tracker>();
	let is_new = set.name.is_empty();
	let name = use_signal(|| set.name.clone());
	let mut next = use_signal(|| set.intervals.len().max(2) as u32);
	let mut rows = use_signal(|| {
		let first = |name: &str, seconds| Interval {
			name: name.into(),
			seconds,
		};
		let intervals = if set.intervals.is_empty() {
			vec![first("Run", 120), first("Walk", 60)]
		} else {
			set.intervals.clone()
		};
		(0..)
			.zip(&intervals)
			.map(|(key, interval)| Row::of(key, interval))
			.collect::<Vec<_>>()
	});
	let fields = move || (name(), rows());
	let opened = use_hook(fields);
	let mut wrong = use_signal(|| None::<String>);
	let mut deleting = use_signal(|| false);
	let id = set.id.clone();
	let save = move |_| {
		let read: Result<Vec<Interval>, String> = rows.peek().iter().map(Row::read).collect();
		let title = name.peek().trim().to_owned();
		match read {
			_ if title.is_empty() => wrong.set(Some("Give the set a name.".into())),
			Err(message) => wrong.set(Some(message)),
			Ok(intervals) if intervals.is_empty() => {
				wrong.set(Some("Add an interval.".into()));
			}
			Ok(intervals) => {
				let set = IntervalSet {
					id: id.clone(),
					name: title,
					intervals,
				};
				tracker.back();
				tracker.write(move |store| store.put_interval_set(&set).map(|()| None));
			}
		}
	};
	let length: i64 = rows
		.read()
		.iter()
		.filter_map(|row| row.read().ok())
		.map(|interval| i64::from(interval.seconds) * 1000)
		.sum();
	let count = rows.read().len();
	let id = set.id.clone();
	rsx! {
		ScreenHead {
			title: if is_new { "New interval set" } else { "Interval set" },
			unsaved: fields() != opened,
			actions: (!is_new).then(|| rsx! {
				button {
					class: "food-round",
					r#type: "button",
					title: "Delete",
					aria_label: "Delete",
					onclick: move |_| deleting.set(true),
					{icon(Icon::Trash, 22)}
				}
			}),
		}
		div { class: "food-body",
			section { class: "food-card",
				TextField { label: "Name", value: name, placeholder: "Two minutes on, one off" }
			}
			ol { class: "fit-intervals",
				for (index, row) in rows.read().iter().cloned().enumerate() {
					li { key: "{row.key}", class: "food-card",
						label { class: "food-field",
							span { class: "food-field-label", "What is said" }
							input {
								class: "client-input",
								r#type: "text",
								value: "{row.name}",
								oninput: move |event| rows.write()[index].name = event.value(),
							}
						}
						div { class: "fit-interval-row",
							label { class: "food-field",
								span { class: "food-field-label", "Minutes" }
								input {
									class: "client-input",
									r#type: "text",
									inputmode: "numeric",
									value: "{row.minutes}",
									oninput: move |event| rows.write()[index].minutes = event.value(),
								}
							}
							label { class: "food-field",
								span { class: "food-field-label", "Seconds" }
								input {
									class: "client-input",
									r#type: "text",
									inputmode: "numeric",
									value: "{row.seconds}",
									oninput: move |event| rows.write()[index].seconds = event.value(),
								}
							}
							button {
								class: "food-round",
								r#type: "button",
								title: "Move up",
								aria_label: "Move {row.name} up",
								disabled: index == 0,
								onclick: move |_| rows.write().swap(index, index - 1),
								{icon(Icon::Up, 20)}
							}
							button {
								class: "food-round",
								r#type: "button",
								title: "Move down",
								aria_label: "Move {row.name} down",
								disabled: index + 1 == count,
								onclick: move |_| rows.write().swap(index, index + 1),
								{icon(Icon::Expand, 20)}
							}
							button {
								class: "food-round",
								r#type: "button",
								title: "Remove",
								aria_label: "Remove {row.name}",
								onclick: move |_| {
									rows.write().remove(index);
								},
								{icon(Icon::Trash, 20)}
							}
						}
					}
				}
			}
			button {
				class: "btn food-wide",
				r#type: "button",
				onclick: move |_| {
					let key = next();
					next += 1;
					rows.write().push(Row {
						key,
						name: String::new(),
						minutes: "1".into(),
						seconds: "0".into(),
					});
				},
				"Add an interval"
			}
			p { class: "hint", "One round takes {clock(length)}. Then it starts over." }
			if let Some(message) = wrong() {
				p { class: "error-text", role: "alert", "{message}" }
			}
		}
		div { class: "food-foot",
			button { class: "btn primary food-wide", r#type: "button", onclick: save, "Save" }
		}
		if deleting() {
			parts::Confirm {
				title: "Delete this set?",
				text: "Workouts you did with it stay as they are.",
				yes: "Delete",
				danger: true,
				on_no: move |()| deleting.set(false),
				on_yes: move |()| {
					let id = id.clone();
					tracker.back();
					tracker.write(move |store| {
						store.delete_interval_set(&id)?;
						Ok(Some(Notice::new("Deleted the interval set")))
					});
				},
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_activity_needs_a_name_and_sensible_numbers() {
		let blank = Activity::blank();
		assert!(read(&blank, " ", "7", "5").is_err());
		assert!(read(&blank, "Skiing", "0", "5").is_err());
		assert!(read(&blank, "Skiing", "7", "50").is_err());
		let skiing = read(&blank, " Skiing ", "7,5", "").unwrap();
		assert_eq!(
			(skiing.name.as_str(), skiing.min_distance, skiing.met),
			("Skiing", 7.5, 0.0)
		);
		assert_eq!(skiing.id, blank.id);
	}

	#[test]
	fn an_interval_is_read_in_minutes_and_seconds() {
		let row = |name: &str, minutes: &str, seconds: &str| Row {
			key: 0,
			name: name.into(),
			minutes: minutes.into(),
			seconds: seconds.into(),
		};
		assert_eq!(row("Run", "1.5", "").read().unwrap().seconds, 90);
		assert_eq!(row("Run", "2", "5").read().unwrap().seconds, 125);
		assert!(row("Run", "0", "0").read().is_err());
		assert!(row("", "1", "0").read().is_err());
		assert!(row("Run", "x", "0").read().is_err());
		let interval = Interval {
			name: "Walk".into(),
			seconds: 125,
		};
		assert_eq!(Row::of(3, &interval).read().unwrap(), interval);
	}
}

// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The pieces the Fitness Tracker's screens share, beside those it has from
//! the Food Tracker ([`crate::food::widgets`]).

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::fitness::activity::{AUTO, OTHER, Picture};
use zenosyne_core::fitness::compendium::{self, Kind, Listed};
use zenosyne_core::fitness::{Activities, Activity, Workout};
use zenosyne_core::more_menu::Shape;
use zenosyne_core::motion::icon::Icon as Moving;
use zenosyne_core::theme::tab_icons::TabIcon;

use super::pictures;
use crate::food::widgets::{Dialog, Icon, empty, icon};

/// A picture of strokes, as the tabs and the More menu have them.
pub fn shapes(picture: &'static [Shape], size: u32) -> Element {
	rsx! {
		svg {
			class: "food-icon",
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "1.9",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			for shape in picture {
				path { d: crate::more::svg_path(*shape) }
			}
		}
	}
}

/// A tab's picture, which moves when its button is pressed.
pub fn moving(tab: TabIcon, size: u32) -> Element {
	rsx! {
		svg {
			class: "food-icon",
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "1.9",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			for (index, shape) in tab.picture().iter().enumerate() {
				path {
					class: Moving::Tab(tab).class(index),
					"pathLength": "1",
					d: crate::more::svg_path(*shape),
				}
			}
		}
	}
}

/// An activity's picture.
pub fn picture(picture: Picture, size: u32) -> Element {
	rsx! {
		svg {
			class: "food-icon",
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "currentColor",
			"aria-hidden": "true", "focusable": "false",
			path { d: pictures::path(picture) }
		}
	}
}

/// An activity's picture on a tile of its color.
pub fn badge(activity: &Activity, size: u32) -> Element {
	let inside = size * 6 / 10;
	rsx! {
		span {
			class: "fit-badge",
			style: "--activity:{activity.color};width:{size}px;height:{size}px;",
			"aria-hidden": "true",
			{picture(activity.picture, inside)}
		}
	}
}

/// A number with what it is.
pub fn stat(label: &str, value: &str) -> Element {
	rsx! {
		div { class: "fit-stat", key: "{label}",
			dt { "{label}" }
			dd { "{value}" }
		}
	}
}

/// "Sat 5 Dec, 14:05" in the phone's time, with the year if it is another.
pub fn when(at: DateTime<Utc>, today: NaiveDate, format: TimeFormat) -> String {
	let at = at.with_timezone(&Local);
	format!(
		"{}, {}",
		day_and_year(at.date_naive(), today),
		time_format::clock(at, format)
	)
}

/// [`day_title`], with the year if it is another.
pub fn day_and_year(date: NaiveDate, today: NaiveDate) -> String {
	let day = day_title(date, today);
	if date.year() == today.year() || date == today {
		day
	} else {
		format!("{day} {}", date.year())
	}
}

/// "Today", "Yesterday" or "Sat 5 Dec".
pub fn day_title(date: NaiveDate, today: NaiveDate) -> String {
	match (today - date).num_days() {
		0 => "Today".into(),
		1 => "Yesterday".into(),
		_ => date.format("%a %-d %b").to_string(),
	}
}

/// What a workout is called: its comment, or else its activity.
pub fn title(workout: &Workout, activities: &Activities) -> String {
	let first = workout.comment.lines().next().unwrap_or("").trim();
	if first.is_empty() {
		activities.get(&workout.activity).name.clone()
	} else {
		first.to_owned()
	}
}

/// Asks before something that cannot be taken back.
#[component]
pub fn Confirm(
	title: String,
	text: String,
	yes: String,
	#[props(default = "Cancel".to_owned())] no: String,
	#[props(default)] danger: bool,
	on_yes: EventHandler<()>,
	on_no: EventHandler<()>,
) -> Element {
	rsx! {
		Dialog {
			title,
			on_close: move |()| on_no.call(()),
			footer: rsx! {
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| on_no.call(()),
					"{no}"
				}
				button {
					class: if danger { "btn danger" } else { "btn primary" },
					r#type: "button",
					onclick: move |_| on_yes.call(()),
					"{yes}"
				}
			},
			p { "{text}" }
		}
	}
}

/// One activity to choose, with what sets it apart from others of its name.
fn choice(activity: &Activity, note: &str, chosen: bool, on_pick: EventHandler<String>) -> Element {
	let id = activity.id.clone();
	rsx! {
		button {
			key: "{activity.id}",
			class: "food-row",
			r#type: "button",
			role: "radio",
			aria_checked: chosen.to_string(),
			onclick: move |_| on_pick.call(id.clone()),
			{badge(activity, 36)}
			span { class: "food-row-text",
				strong { "{activity.name}" }
				if !note.is_empty() {
					span { class: "hint", "{note}" }
				}
			}
			if chosen {
				{icon(Icon::Check, 20)}
			}
		}
	}
}

/// Every activity there is, by kind, with a search. `current` is the ID of the
/// one chosen before, if any.
#[component]
pub fn Catalogue(
	activities: Activities,
	#[props(default)] current: String,
	on_pick: EventHandler<String>,
) -> Element {
	let mut query = use_signal(String::new);
	let words = query.read().to_lowercase();
	let named = |activity: &&Activity| {
		let name = activity.name.to_lowercase();
		words.split_whitespace().all(|word| name.contains(word))
	};
	let offered = activities.all().iter().filter(|activity| {
		activity.is_built_in() && ![AUTO, OTHER].contains(&activity.id.as_str())
	});
	let popular: Vec<&Activity> = offered.filter(named).collect();
	let own: Vec<&Activity> = activities.own().iter().filter(named).collect();
	let mut groups: Vec<(&str, Vec<(Activity, &str)>)> = vec![
		(
			"Popular",
			popular
				.into_iter()
				.map(|activity| (activity.clone(), ""))
				.collect(),
		),
		(
			"Your own",
			own.into_iter()
				.map(|activity| (activity.clone(), ""))
				.collect(),
		),
	];
	// The popular ones have a place of their own.
	let found: Vec<&Listed> = compendium::search(&words)
		.into_iter()
		.filter(|listed| !listed.is_built_in())
		.collect();
	for kind in Kind::ALL {
		let of_kind = found.iter().filter(|listed| listed.kind == kind);
		groups.push((
			kind.label(),
			of_kind
				.map(|listed| {
					let note = match listed.description {
						"general" => "",
						note => note,
					};
					(activities.get(listed.code).clone(), note)
				})
				.collect(),
		));
	}
	groups.retain(|(_, activities)| !activities.is_empty());
	let other = activities.get(OTHER).clone();
	rsx! {
		div { class: "food-search",
			{icon(Icon::Search, 20)}
			input {
				class: "client-input",
				r#type: "search",
				autocomplete: "off",
				placeholder: "Search for an activity",
				aria_label: "Search for an activity",
				value: "{query}",
				oninput: move |event| query.set(event.value()),
			}
		}
		if groups.is_empty() {
			{empty("No activity found", "Choose Other, and say what it was in the comment.")}
		}
		div { class: "fit-picker", role: "radiogroup", aria_label: "Activity",
			for (label, activities) in groups {
				h3 { key: "{label}", class: "food-group", "{label}" }
				for (activity, note) in activities {
					{choice(&activity, note, activity.id == current, on_pick)}
				}
			}
			h3 { class: "food-group", "Something else" }
			{choice(&other, "Say what it was, and enter its energy if you know it", other.id == current, on_pick)}
		}
	}
}

/// The activities to choose one from, those used lately first, and behind a
/// button all the others.
#[component]
pub fn ActivityPicker(
	title: String,
	activities: Activities,
	recent: Vec<String>,
	current: String,
	/// Whether the phone may work out the activity by itself.
	#[props(default)]
	auto: bool,
	on_pick: EventHandler<String>,
	on_close: EventHandler<()>,
) -> Element {
	let listed: Vec<Activity> = activities
		.by_use(&recent)
		.into_iter()
		.filter(|activity| auto || activity.id != AUTO)
		.collect();
	let mut more = use_signal(|| false);
	rsx! {
		Dialog { title, on_close: move |()| on_close.call(()),
			if more() {
				Catalogue { activities, current, on_pick }
			} else {
				div { class: "fit-picker", role: "radiogroup", aria_label: "Activity",
					for activity in listed {
						{choice(&activity, "", activity.id == current, on_pick)}
					}
				}
				button {
					class: "btn food-wide",
					r#type: "button",
					onclick: move |_| more.set(true),
					"More activities"
				}
			}
		}
	}
}

/// One of a list, chosen in a sheet.
pub fn options<T: Copy + PartialEq + 'static>(
	title: &str,
	options: impl IntoIterator<Item = (T, String)>,
	current: Option<T>,
	mut on_pick: impl FnMut(T) + Copy + 'static,
	mut on_close: impl FnMut() + Copy + 'static,
) -> Element {
	rsx! {
		Dialog { title: "{title}", on_close: move |()| on_close(),
			div { class: "food-choices", role: "radiogroup", aria_label: "{title}",
				for (option, name) in options {
					button {
						key: "{name}",
						r#type: "button",
						role: "radio",
						aria_checked: (current == Some(option)).to_string(),
						onclick: move |_| on_pick(option),
						span { class: "food-choice-text", strong { "{name}" } }
						if current == Some(option) {
							{icon(Icon::Check, 20)}
						}
					}
				}
			}
		}
	}
}

/// A button for each of a few things to do, one under the other.
pub fn action(
	picture: Icon,
	label: &str,
	note: &str,
	mut on_press: impl FnMut() + 'static,
) -> Element {
	rsx! {
		button {
			key: "{label}",
			class: "food-row",
			r#type: "button",
			onclick: move |_| on_press(),
			span { class: "food-chip-icon", {icon(picture, 22)} }
			span { class: "food-row-text",
				strong { "{label}" }
				if !note.is_empty() {
					span { class: "hint", "{note}" }
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::TimeZone;

	#[test]
	fn days_near_today_have_names() {
		let today = NaiveDate::from_ymd_opt(2030, 6, 12).unwrap();
		assert_eq!(day_title(today, today), "Today");
		assert_eq!(
			day_title(today - chrono::Duration::days(1), today),
			"Yesterday"
		);
		assert_eq!(
			day_title(today - chrono::Duration::days(3), today),
			"Sun 9 Jun"
		);
		let old = Local
			.with_ymd_and_hms(2029, 3, 4, 7, 5, 0)
			.unwrap()
			.with_timezone(&Utc);
		for (format, expected) in [
			(TimeFormat::TwentyFourHour, "Sun 4 Mar 2029, 07:05"),
			(TimeFormat::TwelveHour, "Sun 4 Mar 2029, 7:05AM"),
			(TimeFormat::Compact, "Sun 4 Mar 2029, 7:05a"),
		] {
			assert_eq!(when(old, today, format), expected);
		}
	}

	#[test]
	fn a_workout_is_named_by_its_comment() {
		let activities = Activities::default();
		let mut workout = Workout::new("running", Utc::now(), chrono::Duration::minutes(5));
		assert_eq!(title(&workout, &activities), "Running");
		workout.comment = "  Round the lake \nwindy".into();
		assert_eq!(title(&workout, &activities), "Round the lake");
	}
}

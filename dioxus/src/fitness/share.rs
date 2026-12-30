// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! A picture of a workout for other people: its route with a few numbers.
//! After FitoTrack's `ShareWorkoutScreen`.

use base64::Engine as _;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::json;
use zenosyne_core::fitness::profile::{MapStyle, RouteStyleUse};
use zenosyne_core::fitness::series::{self, Chart};
use zenosyne_core::fitness::{Fact, gpx};

use super::opened::{Found, use_opened, waiting};
use super::{ScreenHead, Tracker, device, map, parts, pictures};
use crate::food::widgets::{Icon, icon};

const SCRIPT: &str = include_str!("share.js");
const MAP: &str = "fit-share-map";
/// How wide the picture is, in pixels.
const WIDTH: u32 = 1080;

#[derive(Deserialize)]
struct Made {
	#[serde(default)]
	picture: String,
	#[serde(default)]
	error: String,
}

/// Draws the picture, and returns it as a PNG.
async fn draw(what: &serde_json::Value) -> Result<Vec<u8>, String> {
	let mut eval = document::eval(&SCRIPT.replacen("__SHARED__", &what.to_string(), 1));
	let made: Made = eval.recv().await.map_err(|error| error.to_string())?;
	if !made.error.is_empty() {
		return Err(made.error);
	}
	base64::engine::general_purpose::STANDARD
		.decode(made.picture)
		.map_err(|error| error.to_string())
}

#[component]
pub fn Share(id: String) -> Element {
	let tracker = use_context::<Tracker>();
	let found = use_opened(&id);
	let mut picking = use_signal(|| None::<usize>);
	let mut busy = use_signal(|| false);
	let opened = match &*found.read() {
		Found::Here(opened) => opened.clone(),
		other => return waiting(other, "Share"),
	};
	let workout = &opened.workout;
	let activity = tracker.activity(&workout.activity);
	let units = tracker.units();
	let settings = tracker.settings();
	let facts: Vec<(String, String)> = settings
		.share
		.iter()
		.filter_map(|fact| Some((fact.label().to_owned(), fact.of(workout, units)?)))
		.collect();
	let when = parts::when(workout.started_at, tracker.today(), tracker.time_format());
	let date = workout.date.format("%-d %B %Y").to_string();
	let mut first = map::look(&settings);
	first["route"] = map::points(&opened.track);
	first["marks"] = map::marks(&opened.track)
		.iter()
		.filter(|mark| mark.kind != map::Kind::Named)
		.map(map::mark)
		.collect();
	first["fit"] = true.into();
	first["color"] = activity.color.clone().into();
	first["colors"] = json!(
		(settings.route_use == RouteStyleUse::Always)
			.then(|| series::colors(&opened.track, Chart::Speed, settings.route))
			.flatten()
	);
	let what = json!({
		"map": MAP,
		"width": WIDTH,
		"icon": pictures::path(activity.picture),
		"title": activity.name,
		"when": date,
		"facts": facts,
		"credit": settings.map.credit(),
		"logo": (settings.map == MapStyle::Mapbox).then(map::mapbox_logo),
	});
	let name = {
		let data = tracker.data.read();
		data.as_ref()
			.map(|data| gpx::file_name(workout, &data.activities))
			.unwrap_or_else(|| "workout".into())
	};
	let send = move |_| {
		if busy() {
			return;
		}
		busy.set(true);
		let (what, name) = (what.clone(), format!("{name}.png"));
		spawn(async move {
			let sent = match draw(&what).await {
				Ok(picture) => device::share_file(&name, "image/png", picture).await,
				Err(error) => Err(error),
			};
			busy.set(false);
			match sent {
				Ok(()) if !device::RECORDS => tracker.tell("Saved the picture to Downloads"),
				Ok(()) => {}
				Err(error) => tracker.fail(format!("Could not make the picture: {error}")),
			}
		});
	};
	rsx! {
		ScreenHead { title: "Share" }
		div { class: "food-body",
			p { class: "hint", "Move the map to show what you like. The route shows where you started, so mind who sees it." }
			div { class: "fit-share",
				map::Map { id: MAP, first, label: "Map for the picture" }
				div { class: "fit-share-top",
					{parts::picture(activity.picture, 26)}
					strong { "{activity.name}" }
					span { "{when}" }
				}
				dl { class: "fit-share-facts",
					for (label, value) in facts.iter() {
						{parts::stat(label, value)}
					}
				}
			}
			section { class: "food-card",
				strong { "Numbers on it" }
				div { class: "food-chips",
					for (index, fact) in settings.share.into_iter().enumerate() {
						button {
							key: "{index}",
							class: "food-chip",
							r#type: "button",
							onclick: move |_| picking.set(Some(index)),
							"{fact.label()}"
							{icon(Icon::Expand, 16)}
						}
					}
				}
			}
		}
		div { class: "food-foot",
			button {
				class: "btn primary food-wide",
				r#type: "button",
				disabled: busy(),
				onclick: send,
				if busy() {
					"Making the picture…"
				} else if device::RECORDS {
					"Share the picture"
				} else {
					"Save the picture"
				}
			}
		}
		if let Some(index) = picking() {
			{parts::options(
				"Which number?",
				Fact::ALL.map(|fact| (fact, fact.label().to_owned())),
				settings.share.get(index).copied(),
				move |fact| {
					tracker.save(|settings| settings.share[index] = fact);
					picking.set(None);
				},
				move || picking.set(None),
			)}
		}
	}
}

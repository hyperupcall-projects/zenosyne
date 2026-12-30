//! The map under a route. It is drawn by `map.js` on two canvases, which this
//! tells what to show; the squares it is made of come from here, so that their
//! copies are kept with the app's other files (see
//! [`zenosyne_core::fitness::tiles`]).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dioxus::prelude::*;
use serde_json::{Value, json};
use zenosyne_core::config::Config;
use zenosyne_core::fitness::profile::{MapStyle, MapTheme};
use zenosyne_core::fitness::tiles::{self, Tile};
use zenosyne_core::fitness::{Settings, Track};
use zenosyne_core::sealed::{self, Reveal};

use super::{Tracker, device};
use crate::food::open_page;
use crate::food::widgets::{Icon, icon};

#[cfg(not(target_os = "android"))]
use dioxus::desktop as platform;
#[cfg(target_os = "android")]
use dioxus::mobile as platform;

const SCRIPT: &str = include_str!("map.js");
/// The first part of the squares' addresses. `map.js` has it too.
const TILES: &str = "fitness-tiles";

/// What a square's address asks for: `/fitness-tiles/standard/15/17600/10746`.
fn wanted(path: &str) -> Option<(MapStyle, Tile)> {
	let mut parts = path.trim_matches('/').split('/');
	if parts.next()? != TILES {
		return None;
	}
	let style = serde_json::from_value(Value::from(parts.next()?)).ok()?;
	let mut number = || parts.next()?.parse().ok();
	let tile = Tile {
		z: number()?,
		x: number()?,
		y: number()?,
	};
	(parts.next().is_none() && tile.is_on_the_map(style)).then_some((style, tile))
}

/// The square, drawn on the phone or from a server or its copy.
fn square(
	style: MapStyle,
	tile: Tile,
	folder: &str,
	token: &str,
) -> Result<Option<Vec<u8>>, String> {
	match style {
		MapStyle::Blank => Ok(None),
		MapStyle::Offline => device::offline_tile(folder, tile.z, tile.x, tile.y),
		MapStyle::Standard | MapStyle::Humanitarian | MapStyle::Mapbox => {
			let directory = tiles::directory().ok_or("there is no folder for copies of the map")?;
			// Only read for the one that needs it.
			let token = match style {
				MapStyle::Mapbox => sealed::reveal(token).token().unwrap_or_default(),
				_ => String::new(),
			};
			tiles::get(&directory, style, tile, &token).map(Some)
		}
	}
}

/// Answers the map's requests for squares while the page is open.
pub fn use_tiles(config: Signal<Config>) {
	// A test draws the page without a window.
	let window = use_hook(try_consume_context::<platform::DesktopContext>);
	let registered = window.clone();
	use_hook(move || {
		let Some(window) = registered else { return };
		window.register_asset_handler(TILES.into(), move |request, responder| {
			let wanted = wanted(request.uri().path());
			let (folder, token) = config.with_peek(|config| {
				let folder = config.fitness_device.map_folder.clone();
				(folder, config.travel.api_key.clone())
			});
			tokio::task::spawn_blocking(move || {
				let found = wanted.map(|(style, tile)| square(style, tile, &folder, &token));
				let (status, body) = match found {
					Some(Ok(Some(bytes))) => (200, bytes),
					Some(Ok(None)) | None => (404, Vec::new()),
					Some(Err(error)) => {
						log::debug!("a square of the map is missing: {error}");
						(503, Vec::new())
					}
				};
				responder.respond(response(status, body));
			});
		});
	});
	use_drop(move || {
		if let Some(window) = window {
			window.remove_asset_handler(TILES);
		}
	});
}

fn response(status: u16, body: Vec<u8>) -> platform::wry::http::Response<Vec<u8>> {
	platform::wry::http::Response::builder()
		.status(status)
		.header("Content-Type", "image/png")
		.header("Access-Control-Allow-Origin", "*")
		.body(body)
		.expect("a status and two headers are valid")
}

/// A place on the map with a mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
	pub kind: Kind,
	pub place: (f64, f64),
	pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Start,
	End,
	/// What is looked at in a chart.
	Here,
	/// Where an interval began.
	Named,
}

/// The route as `map.js` takes it.
pub fn points(track: &Track) -> Value {
	(0..track.samples.len())
		.map(|index| {
			let sample = &track.samples[index];
			json!([sample.lat, sample.lon, index > 0 && track.joins(index)])
		})
		.collect()
}

/// The first and last points of a route, and where each interval began.
pub fn marks(track: &Track) -> Vec<Mark> {
	let mut marks: Vec<Mark> = track
		.marks
		.iter()
		.filter_map(|mark| {
			let index = track
				.samples
				.partition_point(|sample| sample.t < mark.t)
				.min(track.samples.len().checked_sub(1)?);
			Some(Mark {
				kind: Kind::Named,
				place: track.samples[index].place(),
				name: mark.name.clone(),
			})
		})
		.collect();
	let ends = [
		(track.samples.first(), Kind::Start),
		(track.samples.last(), Kind::End),
	];
	for (sample, kind) in ends {
		if let Some(sample) = sample {
			marks.push(Mark {
				kind,
				place: sample.place(),
				name: String::new(),
			});
		}
	}
	marks
}

pub fn mark(mark: &Mark) -> Value {
	json!({
		"kind": match mark.kind {
			Kind::Start => "start",
			Kind::End => "end",
			Kind::Here => "here",
			Kind::Named => "named",
		},
		"lat": mark.place.0,
		"lon": mark.place.1,
		"name": mark.name,
	})
}

/// How the settings want the map to look.
pub fn look(settings: &Settings) -> Value {
	json!({
		"style": settings.map,
		"closest": settings.map.max_zoom(),
		"square": settings.map.square(),
		"dark": match settings.map_theme {
			MapTheme::Light => json!(false),
			MapTheme::Dark => json!(true),
			// The script sees which of its themes the app is in.
			MapTheme::Auto => json!("auto"),
		},
	})
}

/// Tells the map named `id` something.
pub fn set(id: &str, what: &Value) {
	// The map may not be there yet; `map.js` then takes these when it is.
	let _ = document::eval(&format!(
		"window.__fitnessMaps ? window.__fitnessMaps.set({id}, {what}) : (window.__fitnessEarly ??= []).push([{id}, {what}]);",
		id = json!(id),
	));
}

/// Mapbox's logo as it gives it out, for the page and for shared pictures.
pub fn mapbox_logo() -> String {
	const LOGO: &str = include_str!("../../assets/mapbox-logo.svg");
	format!("data:image/svg+xml;base64,{}", STANDARD.encode(LOGO))
}

const ABOUT_MAPBOX: &str = "https://www.mapbox.com/about/maps";
const ABOUT_OSM: &str = "https://www.openstreetmap.org/copyright";
const FEEDBACK: &str = "https://apps.mapbox.com/feedback/";

/// Mapbox's page for mistakes in the map, at what `map.js` says is in the middle.
/// Mapbox counts its zoom in squares twice as wide.
fn feedback(middle: &Value) -> String {
	let number = |name: &str| middle[name].as_f64();
	match (number("lon"), number("lat"), number("zoom")) {
		(Some(lon), Some(lat), Some(zoom)) => {
			format!("{FEEDBACK}#/{lon:.5}/{lat:.5}/{:.1}", (zoom - 1.0).max(0.0))
		}
		_ => FEEDBACK.to_owned(),
	}
}

/// Mapbox's logo and the three links it asks for on every map of its own.
#[component]
fn MapboxCredit(map: String) -> Element {
	let improve = move |event: MouseEvent| {
		event.stop_propagation();
		let map = json!(map);
		spawn(async move {
			// The page for mistakes opens where the map is.
			let mut middle = document::eval(&format!(
				"dioxus.send(window.__fitnessMaps?.center({map}) ?? null);"
			));
			let middle = middle.recv::<Value>().await.unwrap_or_default();
			open_page(feedback(&middle));
		});
	};
	let link = |label: &'static str, url: &'static str| {
		rsx! {
			button {
				key: "{label}",
				r#type: "button",
				onclick: move |event| {
					event.stop_propagation();
					open_page(url.to_owned());
				},
				"{label}"
			}
		}
	};
	rsx! {
		img { class: "fit-map-logo", src: mapbox_logo(), alt: "Mapbox", width: "88", height: "23" }
		span { class: "fit-map-credit fit-map-links",
			{link("© Mapbox", ABOUT_MAPBOX)}
			{link("© OpenStreetMap", ABOUT_OSM)}
			button { r#type: "button", onclick: improve, "Improve this map" }
		}
	}
}

/// Why the map cannot be shown, when it is Mapbox's and there is no token for it.
fn missing_token(config: &Config) -> Option<&'static str> {
	if config.fitness.map != MapStyle::Mapbox {
		return None;
	}
	match sealed::reveal(&config.travel.api_key) {
		Reveal::Open(_) => None,
		Reveal::Empty => Some("Add a Mapbox access token in Cardio → Settings → Map and route."),
		Reveal::Locked => Some(sealed::LOCKED),
	}
}

/// The map. What it shows is in `first` when it is made; [`set`] changes it.
#[component]
pub fn Map(
	id: String,
	first: Value,
	/// What is on it, for those who cannot see it.
	label: String,
	/// Whether it can be moved about.
	#[props(default = true)]
	moves: bool,
	/// Shows a button that brings the position back into view.
	#[props(default)]
	follows: bool,
	#[props(default)] on_press: Option<EventHandler<()>>,
) -> Element {
	let tracker = use_context::<Tracker>();
	let style = tracker.config.read().fitness.map;
	let missing = use_memo(move || missing_token(&tracker.config.read()));
	let name = use_hook(|| CopyValue::new(id.clone()));
	use_drop(move || {
		let _ = document::eval(&format!(
			"window.__fitnessMaps?.close({});",
			json!(name.peek().as_str())
		));
	});
	let button = |label: &'static str, picture: Icon, script: &'static str| {
		rsx! {
			button {
				key: "{label}",
				class: "fit-map-button",
				r#type: "button",
				title: "{label}",
				aria_label: "{label}",
				onclick: move |event| {
					event.stop_propagation();
					let _ = document::eval(&format!(
						"window.__fitnessMaps?.{}",
						script.replace("ID", &json!(name.peek().as_str()).to_string())
					));
				},
				{icon(picture, 22)}
			}
		}
	};
	rsx! {
		div {
			class: "fit-map",
			id: "{id}",
			"data-still": (!moves).to_string(),
			onmounted: move |_| {
				let mut first = first.clone();
				first["still"] = (!moves).into();
				let _ = document::eval(&format!(
					"{SCRIPT}\nwindow.__fitnessMaps.make({}, {first});",
					json!(name.peek().as_str())
				));
			},
			canvas { class: "fit-map-ground", "aria-hidden": "true" }
			canvas {
				class: "fit-map-lines",
				role: "img",
				aria_label: "{label}",
				tabindex: if moves { "0" } else { "-1" },
			}
			if let Some(missing) = missing() {
				p { class: "fit-map-missing", role: "status", "{missing}" }
			}
			if style == MapStyle::Mapbox {
				MapboxCredit { map: id.clone() }
			} else if !style.credit().is_empty() {
				span { class: "fit-map-credit", "{style.credit()}" }
			}
			if moves {
				div { class: "fit-map-buttons",
					{button("Zoom in", Icon::Plus, "zoomBy(ID, 1)")}
					{button("Zoom out", Icon::Minus, "zoomBy(ID, -1)")}
					if follows {
						{button("Back to where I am", Icon::Target, "set(ID, { follow: true })")}
					} else {
						{button("Show the whole route", Icon::Fit, "set(ID, { fit: true })")}
					}
				}
			}
			if let Some(on_press) = on_press {
				button {
					class: "fit-map-open",
					r#type: "button",
					aria_label: "Open the map",
					onclick: move |_| on_press.call(()),
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::fitness::workout::Sample;

	#[test]
	fn only_squares_of_the_map_are_answered() {
		let tile = |z, x, y| Tile { z, x, y };
		assert_eq!(
			wanted("/fitness-tiles/standard/15/17600/10746"),
			Some((MapStyle::Standard, tile(15, 17600, 10746)))
		);
		assert_eq!(
			wanted("fitness-tiles/offline/2/1/3"),
			Some((MapStyle::Offline, tile(2, 1, 3)))
		);
		assert_eq!(
			wanted("/fitness-tiles/mapbox/14/8800/5373"),
			Some((MapStyle::Mapbox, tile(14, 8800, 5373)))
		);
		for wrong in [
			"/fitness-tiles/standard/2/4/0",
			"/fitness-tiles/standard/2/-1/0",
			"/fitness-tiles/standard/2/1",
			"/fitness-tiles/standard/2/1/1/1",
			"/fitness-tiles/../2/1/1",
			"/assets/standard/2/1/1",
		] {
			assert_eq!(wanted(wrong), None, "{wrong}");
		}
	}

	#[test]
	fn a_mistake_in_the_map_is_told_where_it_is() {
		let middle = json!({ "lat": 52.52, "lon": 13.405, "zoom": 15.25 });
		assert_eq!(
			feedback(&middle),
			"https://apps.mapbox.com/feedback/#/13.40500/52.52000/14.2"
		);
		assert_eq!(feedback(&Value::Null), FEEDBACK);
	}

	#[test]
	fn only_mapbox_needs_a_token() {
		let mut config = Config::default();
		assert_eq!(missing_token(&config), None);
		config.fitness.map = MapStyle::Mapbox;
		assert!(missing_token(&config).unwrap().contains("Map and route"));
		config.travel.api_key = "pk.test".into();
		assert_eq!(missing_token(&config), None);
	}

	#[test]
	fn a_route_is_marked_where_it_starts_and_ends_and_where_intervals_began() {
		let sample = |t: i64| Sample {
			t,
			lat: 52.0 + t as f64 / 1e6,
			lon: 13.0,
			height: None,
			speed: 3.0,
		};
		let track = Track {
			samples: (0..10).map(|second| sample(second * 1000)).collect(),
			marks: vec![zenosyne_core::fitness::workout::Mark {
				t: 4200,
				name: "Fast".into(),
			}],
			..Track::default()
		};
		let marks = marks(&track);
		assert_eq!(marks.len(), 3);
		assert_eq!(marks[0].name, "Fast");
		assert_eq!(marks[0].place, track.samples[5].place());
		assert_eq!(marks[1].kind, Kind::Start);
		assert_eq!(marks[2].place, track.samples[9].place());
		assert!(super::marks(&Track::default()).is_empty());
		assert_eq!(points(&track).as_array().unwrap().len(), 10);
	}
}

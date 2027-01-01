//! The Travel sheet, opened from More: the saved places, whose titles can be
//! changed, and the trips between them, first those of the day in view and then
//! every trip of the days loaded so far. It offers what the desktop's Travel
//! tab does, and trips are worked out with the same Mapbox requests.

use std::collections::HashMap;

use crate::back::Back;
use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::calendar::{self, Snapshot};
use zenosyne_core::config::{self as saved_config, Config};
use zenosyne_core::places::{
	self, Found, Leg, MapApp, Place, PlaceSettings, Route, SavedRoute, TravelMode,
};
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::editor::worker;
use crate::{day, page_tabs};

/// What is shown when a trip needs Mapbox and there is no token to ask with.
const NO_KEY: &str = "Add a Mapbox access token in Settings first.";

/// The sheet's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
	#[default]
	Locations,
	Connections,
}

/// The trips the sheet lists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Connections {
	/// The different trips of the day in view, in the order it makes them.
	pub day: Vec<Leg>,
	/// The different trips of every loaded day, earliest day first.
	pub all: Vec<Leg>,
}

/// Trips in the currently loaded day snapshot.
pub fn connections(view: NaiveDate, snapshot: Option<&Snapshot>, config: &Config) -> Connections {
	let hops = snapshot
		.filter(|snapshot| snapshot.day == view)
		.map(|snapshot| {
			day::day_hops(
				&day::build_model(snapshot, &config.calendar),
				&config.travel,
			)
		})
		.unwrap_or_default();
	let day = places::unique_legs(hops);
	Connections {
		all: day.clone(),
		day,
	}
}

/// A trip from one place to another by one method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RouteKey {
	from: u64,
	to: u64,
	mode: TravelMode,
}

impl RouteKey {
	fn of(travel: &PlaceSettings, leg: Leg) -> Self {
		Self {
			from: leg.from,
			to: leg.to,
			mode: travel.mode_for(leg.from, leg.to),
		}
	}
}

/// A question put to Mapbox that has no saved answer to show.
#[derive(Debug, Clone, PartialEq)]
enum Asked {
	Loading,
	Failed(String),
}

/// What is known about a trip.
#[derive(Debug, Clone, PartialEq)]
enum Summary {
	/// There is no token to ask Mapbox with.
	NoKey,
	/// Nobody has asked yet.
	Unknown,
	Loading,
	Failed(String),
	Ready(Route),
}

/// A question in progress or refused speaks over a saved answer, so pressing
/// Recalculate shows what became of it.
fn summary(travel: &PlaceSettings, asked: &HashMap<RouteKey, Asked>, leg: Leg) -> Summary {
	match asked.get(&RouteKey::of(travel, leg)) {
		Some(Asked::Loading) => Summary::Loading,
		Some(Asked::Failed(error)) => Summary::Failed(error.clone()),
		None => match travel.route(leg) {
			Some(route) => Summary::Ready(route),
			None if travel.key().is_none() => Summary::NoKey,
			None => Summary::Unknown,
		},
	}
}

/// The map page for a trip, while both of its places are saved.
fn trip_url(travel: &PlaceSettings, leg: Leg) -> Option<String> {
	Some(places::maps_url(
		travel.map_app,
		travel.mode_for(leg.from, leg.to),
		travel.place(leg.from)?,
		travel.place(leg.to)?,
	))
}

/// The sheet's state. Handlers using it are written in [`TravelSheet`]'s own
/// scope, so a request survives the trip card that started it being closed.
#[derive(Clone, Copy, PartialEq)]
struct Sheet {
	config: Signal<Config>,
	asked: Signal<HashMap<RouteKey, Asked>>,
	/// The trip whose card is open.
	open: Signal<Option<Leg>>,
	/// The place being renamed and the title typed so far.
	rename: Signal<Option<(u64, String)>>,
	error: Signal<Option<String>>,
}

impl Sheet {
	/// Asks Mapbox for a trip it has not been asked about, or, with `again`,
	/// for a new answer. The answer is saved on the worker, so it is kept even
	/// if the sheet closes while it is on its way.
	fn ask(self, leg: Leg, again: bool) {
		let Self {
			mut config,
			mut asked,
			..
		} = self;
		let travel = config.peek().travel.clone();
		let Some(token) = travel.key() else {
			return;
		};
		let key = RouteKey::of(&travel, leg);
		let known = asked.peek().get(&key).cloned();
		if known == Some(Asked::Loading)
			|| (!again && (known.is_some() || travel.route(leg).is_some()))
		{
			return;
		}
		let (Some(from), Some(to)) = (
			travel.place(leg.from).cloned(),
			travel.place(leg.to).cloned(),
		) else {
			return;
		};

		asked.write().insert(key, Asked::Loading);
		spawn(async move {
			let result = worker(move || {
				let route = places::compute_route(&token, &from, &to, key.mode)?;
				let saved = SavedRoute {
					from: key.from,
					to: key.to,
					mode: key.mode,
					seconds: route.seconds,
					meters: route.meters,
				};
				saved_config::save_travel_route(saved)
					.map_err(|error| format!("Could not save the trip: {error}"))?;
				Ok(saved)
			})
			.await;
			match result {
				Ok(saved) => {
					config.write().travel.set_route(saved);
					asked.write().remove(&key);
				}
				Err(message) => {
					asked.write().insert(key, Asked::Failed(message));
				}
			}
		});
	}

	fn set_mode(self, leg: Leg, mode: TravelMode) {
		let Self {
			mut config,
			mut error,
			..
		} = self;
		match saved_config::save_travel_mode(leg, mode) {
			Ok(()) => {
				config.write().travel.set_mode(leg.from, leg.to, mode);
				error.set(None);
				self.ask(leg, false);
			}
			Err(message) => error.set(Some(format!("Could not save the travel method: {message}"))),
		}
	}

	/// Saves the title being typed. A place without a title would be a blank
	/// row, so the edit stays open instead.
	fn save_rename(self) {
		let Self {
			mut config,
			mut rename,
			mut error,
			..
		} = self;
		let Some((id, name)) = rename.peek().clone() else {
			return;
		};
		let name = name.trim().to_owned();
		if name.is_empty() {
			return;
		}
		match saved_config::save_place_name(id, &name) {
			Ok(()) => {
				if let Some(place) = config
					.write()
					.travel
					.places
					.iter_mut()
					.find(|place| place.id == id)
				{
					place.name = name;
				}
				rename.set(None);
				error.set(None);
			}
			Err(message) => error.set(Some(format!("Could not save the title: {message}"))),
		}
	}

	fn open_in_maps(self, leg: Leg) {
		let mut error = self.error;
		let Some(url) = trip_url(&self.config.peek().travel, leg) else {
			return;
		};
		spawn(async move {
			if let Err(message) = worker(move || calendar::oauth::open_in_browser(&url)).await {
				error.set(Some(message));
			}
		});
	}
}

#[component]
pub fn TravelSheet(
	config: Signal<Config>,
	day: NaiveDate,
	connections: Connections,
	/// The tab it opens on.
	#[props(default)]
	first: Page,
	on_close: EventHandler<()>,
) -> Element {
	let mut page = use_signal(|| first);
	// The complete trips list reads persisted events, rather than depending on
	// which days the user happened to leave in a UI cache.
	let saved_trips = use_resource(move || {
		let config = config();
		async move {
			worker(move || {
				let path = zenosyne_core::task_db::path().ok_or("Cannot locate database")?;
				let events = zenosyne_core::calendar::repository::all_events(&path)?;
				let days: std::collections::BTreeSet<_> = events
					.iter()
					.filter(|event| !event.all_day)
					.map(|event| {
						zenosyne_core::calendar::day_at(
							event.start,
							config.calendar.day_start_hour(),
						)
					})
					.collect();
				let mut snapshot = Snapshot {
					revision: 0,
					calendars: Vec::new(),
					events,
					day,
					fetched_at: zenosyne_core::clock::now(),
					notice: None,
				};
				let mut legs = Vec::new();
				for day in days {
					snapshot.day = day;
					legs.extend(day::day_hops(
						&day::build_model(&snapshot, &config.calendar),
						&config.travel,
					));
				}
				Ok(places::unique_legs(legs))
			})
			.await
		}
	});
	let sheet = Sheet {
		config,
		asked: use_signal(HashMap::new),
		open: use_signal(|| None),
		rename: use_signal(|| None),
		error: use_signal(|| None),
	};

	// As on the desktop, the day's trips are worked out while travel is shown,
	// and any other trip once its card is opened.
	use_effect(use_reactive((&connections.day,), move |(day_legs,)| {
		let shown = config.read().travel.show;
		let open = (sheet.open)();
		let legs = day_legs.into_iter().filter(|_| shown).chain(open);
		for leg in legs {
			sheet.ask(leg, false);
		}
	}));

	let travel = config.read().travel.clone();
	let asked = (sheet.asked)();
	let rename = (sheet.rename)();
	let error = (sheet.error)();
	let unit = config.read().appearance.distance_unit;
	let trip_rows = |legs: &[Leg]| -> Vec<Element> {
		legs.iter()
			.filter_map(|leg| trip_row(sheet, &travel, &asked, *leg, unit))
			.collect()
	};
	let day_rows = trip_rows(&connections.day);
	let saved_trips = saved_trips.read();
	let all_legs = saved_trips
		.as_ref()
		.and_then(|result| result.as_ref().ok())
		.map(|legs| {
			let mut all = connections.all.clone();
			for leg in legs {
				if !all.contains(leg) {
					all.push(*leg);
				}
			}
			all
		})
		.unwrap_or_else(|| connections.all.clone());
	let all_rows = trip_rows(&all_legs);
	let tabs = [
		(Page::Locations, "Locations", TabIcon::Locations),
		(Page::Connections, "Connections", TabIcon::Connections),
	]
	.map(|(page, label, icon)| page_tabs::Tab {
		page,
		label,
		icon,
		dot: false,
	});
	let title = crate::page_title::view(zenosyne_core::quick_menu::Page::Travel, "Travel");
	let close = rsx! {
		button {
			class: "modal-close",
			title: "Close",
			aria_label: "Close",
			onclick: move |_| on_close.call(()),
			"×"
		}
	};

	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			Back { undo: on_close }
			div {
				class: "modal",
				role: "dialog",
				aria_label: "Travel",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head page-tabs",
					{page_tabs::view(title, "Travel pages", tabs, page(), move |tab| page.set(tab), close)}
				}
				div { class: "modal-body travel-body",
					if let Some(message) = error.clone() {
						p { class: "error-text", role: "alert", "{message}" }
					}
					if page() == Page::Locations {
					section { class: "travel-section",
						for place in travel.sorted() {
							{place_row(sheet, place, travel.home == Some(place.id), rename.as_ref())}
						}
						if travel.places.is_empty() {
							p { class: "empty-note",
								"No locations yet. Add one to a task, or choose Home in Settings."
							}
						}
					}
					} else {
					section { class: "travel-section",
						h3 { class: "travel-heading", "Day connections" }
						p { class: "hint travel-day", "{day.format(\"%A, %B %-d\")}" }
						{day_rows.into_iter()}
						if connections.day.is_empty() {
							p { class: "empty-note",
								"No trips this day. Back-to-back events with locations show up here."
							}
						}
					}
					section { class: "travel-section",
						h3 { class: "travel-heading", "All connections" }
						{all_rows.into_iter()}
						if all_legs.is_empty() {
							p { class: "empty-note", "No trips yet." }
						}
					}
					}
				}
			}
		}
		// Beside the sheet rather than in it, so a tap on this backdrop closes
		// only the card.
		if let Some(leg) = (sheet.open)() {
			{trip_card(sheet, &travel, &asked, leg, unit, error.as_deref())}
		}
	}
}

/// A saved place, or the field that changes its title.
fn place_row(sheet: Sheet, place: &Place, home: bool, rename: Option<&(u64, String)>) -> Element {
	let id = place.id;
	let mut renaming = sheet.rename;
	if let Some((_, name)) = rename.filter(|(renamed, _)| *renamed == id) {
		let blank = name.trim().is_empty();
		return rsx! {
			form {
				key: "{id}",
				class: "travel-card travel-rename",
				onsubmit: move |event| {
					event.prevent_default();
					sheet.save_rename();
				},
				Back { undo: move |()| renaming.set(None) }
				label { class: "hint", r#for: "travel-rename", "Title" }
				input {
					id: "travel-rename",
					class: "client-input",
					r#type: "text",
					value: "{name}",
					oninput: move |event| renaming.set(Some((id, event.value()))),
				}
				div { class: "travel-actions",
					button { class: "btn primary", r#type: "submit", disabled: blank, "Save" }
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| renaming.set(None),
						"Cancel"
					}
				}
			}
		};
	}

	let title = place.name.clone();
	rsx! {
		div { key: "{id}", class: "travel-card travel-place",
			div { class: "travel-text",
				span { class: "travel-name", "{place.name}" }
				if !place.address.is_empty() && place.address != place.name {
					span { class: "hint", "{place.address}" }
				}
				if home {
					span { class: "hint", "Home" }
				}
			}
			button {
				class: "btn small",
				aria_label: "Rename {place.name}",
				onclick: move |_| renaming.set(Some((id, title.clone()))),
				"Rename"
			}
		}
	}
}

/// One trip: where it starts and ends, with the way it is made at the right.
/// `None` once one of its places has been removed.
fn trip_row(
	sheet: Sheet,
	travel: &PlaceSettings,
	asked: &HashMap<RouteKey, Asked>,
	leg: Leg,
	unit: places::DistanceUnit,
) -> Option<Element> {
	let from = travel.place(leg.from)?;
	let to = travel.place(leg.to)?;
	let current = travel.mode_for(leg.from, leg.to);
	let detail = match summary(travel, asked, leg) {
		Summary::Ready(route) => Some(places::route_label(route, unit)),
		Summary::Loading => Some("Calculating…".to_owned()),
		Summary::Failed(_) => Some("No route".to_owned()),
		Summary::Unknown | Summary::NoKey => None,
	};
	let mut open = sheet.open;
	let mut error = sheet.error;

	Some(rsx! {
		div { key: "{leg.from}-{leg.to}", class: "travel-card travel-trip",
			button {
				class: "travel-open",
				onclick: move |_| {
					error.set(None);
					open.set(Some(leg));
				},
				span { class: "travel-name", "{from.name}" }
				span { class: "travel-name", "→ {to.name}" }
				if let Some(detail) = detail {
					span { class: "hint", "{detail}" }
				}
			}
			select {
				class: "client-input travel-mode",
				aria_label: "Travel method from {from.name} to {to.name}",
				onchange: move |event: FormEvent| {
					if let Some(mode) = TravelMode::ALL
						.into_iter()
						.find(|mode| mode.label() == event.value())
					{
						sheet.set_mode(leg, mode);
					}
				},
				for mode in TravelMode::ALL {
					option {
						key: "{mode}",
						value: "{mode}",
						selected: mode == current,
						"{mode}"
					}
				}
			}
		}
	})
}

/// The card for one trip: where it goes, how long it takes and how it is made.
fn trip_card(
	sheet: Sheet,
	travel: &PlaceSettings,
	asked: &HashMap<RouteKey, Asked>,
	leg: Leg,
	unit: places::DistanceUnit,
	error: Option<&str>,
) -> Element {
	let mut open = sheet.open;
	let places = travel.place(leg.from).zip(travel.place(leg.to));
	let current = travel.mode_for(leg.from, leg.to);
	let summary = summary(travel, asked, leg);
	let can_recalculate = travel.key().is_some() && summary != Summary::Loading;

	let place = |place: &Place| {
		rsx! {
			div { class: "travel-text",
				span { class: "travel-name", "{place.name}" }
				if !place.address.is_empty() && place.address != place.name {
					span { class: "hint", "{place.address}" }
				}
			}
		}
	};

	rsx! {
		div { class: "modal-backdrop", onclick: move |_| open.set(None),
			Back { undo: move |()| open.set(None) }
			div {
				class: "modal",
				role: "dialog",
				aria_label: "Trip",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Travel)} "Travel" }
					button {
						class: "modal-close",
						title: "Close",
						aria_label: "Close",
						onclick: move |_| open.set(None),
						"×"
					}
				}
				div { class: "modal-body travel-body",
					if let Some(message) = error {
						p { class: "error-text", role: "alert", "{message}" }
					}
					if let Some((from, to)) = places {
						div { class: "travel-field",
							span { class: "hint", "From" }
							{place(from)}
						}
						div { class: "travel-field",
							span { class: "hint", "To" }
							{place(to)}
						}
						div { class: "travel-field",
							span { class: "hint", "Travel method" }
							div { class: "travel-actions",
								for mode in TravelMode::ALL {
									button {
										key: "{mode}",
										class: if mode == current { "btn primary" } else { "btn" },
										aria_pressed: (mode == current).to_string(),
										onclick: move |_| sheet.set_mode(leg, mode),
										"{mode}"
									}
								}
							}
						}
						div { class: "travel-field",
							span { class: "hint", "Travel time" }
							match summary {
								Summary::Ready(route) => rsx! {
									span { class: "travel-time", "{places::route_label(route, unit)}" }
								},
								Summary::Loading => rsx! { span { "Calculating…" } },
								Summary::Unknown => rsx! { span { "Not calculated yet" } },
								Summary::NoKey => rsx! { p { class: "error-text", "{NO_KEY}" } },
								Summary::Failed(message) => rsx! { p { class: "error-text", "{message}" } },
							}
						}
						div { class: "travel-actions",
							button {
								class: "btn",
								disabled: !can_recalculate,
								onclick: move |_| sheet.ask(leg, true),
								"Recalculate"
							}
							button {
								class: "btn",
								onclick: move |_| sheet.open_in_maps(leg),
								"Open in Maps"
							}
						}
					} else {
						p { class: "empty-note", "This trip is no longer available" }
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests;

/// Writes one travel setting and shows the saved config, or the reason it failed.
fn persist(
	mut config: Signal<Config>,
	mut error: Signal<Option<String>>,
	result: Result<(), impl std::fmt::Display>,
	what: &str,
) -> bool {
	match result {
		Ok(()) => {
			config.set(day::load_config());
			error.set(None);
			true
		}
		Err(message) => {
			error.set(Some(format!("Could not save {what}: {message}")));
			false
		}
	}
}

/// The same dropdown the other phone settings use, saved as soon as it changes.
fn setting_select<T: Copy + std::fmt::Display + PartialEq + 'static>(
	id: &'static str,
	label: &'static str,
	options: impl IntoIterator<Item = T>,
	selected: T,
	mut on_select: impl FnMut(T) + 'static,
) -> Element {
	let options: Vec<T> = options.into_iter().collect();
	let choices = options.clone();
	let current = selected.to_string();
	rsx! {
		div { class: "settings-field",
			label { r#for: id, "{label}" }
			select {
				id,
				class: "client-input",
				value: "{current}",
				onchange: move |event: FormEvent| {
					if let Some(choice) = choices
						.iter()
						.find(|choice| choice.to_string() == event.value())
					{
						on_select(*choice);
					}
				},
				for choice in options {
					option {
						key: "{choice}",
						value: "{choice}",
						selected: choice.to_string() == current,
						"{choice}"
					}
				}
			}
		}
	}
}

fn reset_home_search(
	mut search_id: Signal<u64>,
	mut open: Signal<bool>,
	mut query: Signal<String>,
	mut results: Signal<Vec<Found>>,
	mut searched: Signal<bool>,
	mut searching: Signal<bool>,
	mut recents: Signal<bool>,
) {
	// A search already sent must not fill the field after it has been closed.
	search_id.set(search_id() + 1);
	open.set(false);
	query.set(String::new());
	results.set(Vec::new());
	searched.set(false);
	searching.set(false);
	recents.set(false);
}

/// Where the day's travel starts and ends. Search Mapbox, or pick a place
/// already saved, and the choice is kept at once.
#[component]
fn HomeField(mut config: Signal<Config>, mut error: Signal<Option<String>>) -> Element {
	let mut open = use_signal(|| false);
	let mut query = use_signal(String::new);
	let mut searching = use_signal(|| false);
	let mut results = use_signal(Vec::<Found>::new);
	let mut searched = use_signal(|| false);
	let mut recents = use_signal(|| false);
	let mut search_id = use_signal(|| 0u64);

	let mut search = move |_| {
		let term = query().trim().to_owned();
		if term.is_empty() || searching() {
			return;
		}
		let travel = config.peek().travel.clone();
		let Some(key) = travel.key() else {
			error.set(Some(NO_KEY.to_owned()));
			return;
		};
		let proximity = travel.proximity();
		let id = search_id() + 1;
		search_id.set(id);
		searching.set(true);
		searched.set(false);
		error.set(None);
		spawn(async move {
			let result = worker(move || places::search_places(&key, &term, proximity)).await;
			if search_id() != id {
				return;
			}
			searching.set(false);
			searched.set(true);
			match result {
				Ok(found) => results.set(found),
				Err(message) => {
					results.set(Vec::new());
					error.set(Some(message));
				}
			}
		});
	};

	let travel = config.read().travel.clone();
	let home = travel.home.and_then(|id| travel.place(id)).cloned();
	let saved: Vec<Place> = places::saved_matches(&travel.places, &query())
		.into_iter()
		.cloned()
		.collect();
	let no_places = travel.places.is_empty();
	let has_key = travel.key().is_some();

	rsx! {
		div { class: "travel-home",
			div { class: "settings-title",
				label { r#for: "travel-home", "Home" }
				crate::app::settings::Info { title: "Home", text: "Your day’s travel starts and ends at Home. Place searches favor results near this address." }
			}
			if open() {
				Back {
					undo: move |()| {
						reset_home_search(search_id, open, query, results, searched, searching, recents);
					},
				}
				form {
					class: "editor-row",
					onsubmit: move |event| {
						event.prevent_default();
						if recents() {
							let places = config.peek().travel.places.clone();
							let term = query.peek().clone();
							if let Some(place) = places::saved_matches(&places, &term).first() {
								let id = place.id;
								if persist(config, error, saved_config::save_home(Some(id)), "Home") {
									reset_home_search(search_id, open, query, results, searched, searching, recents);
								}
							}
						} else {
							search(());
						}
					},
					input {
						id: "travel-home",
						class: "client-input",
						r#type: "search",
						placeholder: if recents() { "Search saved places" } else { "Search for a place" },
						autocomplete: "off",
						autocapitalize: "off",
						spellcheck: "false",
						value: "{query}",
						oninput: move |event| query.set(event.value()),
					}
					if !recents() {
						button {
							class: "btn primary",
							r#type: "submit",
							disabled: searching() || query().trim().is_empty(),
							if searching() { "Searching…" } else { "Search" }
						}
					}
				}
				div { class: "travel-actions",
					button {
						class: if recents() { "btn primary" } else { "btn" },
						r#type: "button",
						onclick: move |_| recents.set(!recents()),
						if recents() { "Search Mapbox" } else { "Search recents" }
					}
				}
				if recents() {
					if saved.is_empty() {
						p { class: "empty-note",
							if no_places {
								"No saved places yet. Places you choose are saved here."
							} else {
								"No saved places match"
							}
						}
					}
					for place in saved {
						{
							let chosen = place.clone();
							rsx! {
								button {
									key: "{place.id}",
									class: "editor-item editor-pick",
									r#type: "button",
									onclick: move |_| {
										if persist(
											config,
											error,
											saved_config::save_home(Some(chosen.id)),
											"Home",
										) {
											reset_home_search(
												search_id, open, query, results, searched, searching,
												recents,
											);
										}
									},
									span { class: "editor-item-name",
										"{place.name}"
										if !place.address.is_empty() && place.address != place.name {
											span { class: "hint editor-item-sub", "{place.address}" }
										}
									}
								}
							}
						}
					}
				} else {
					if !has_key {
						p { class: "hint", "{NO_KEY}" }
					} else if searched() && results().is_empty() {
						p { class: "empty-note", "No places found" }
					}
					for found in results() {
						{
							let chosen = found.clone();
							rsx! {
								button {
									key: "{found.place_id}",
									class: "editor-item editor-pick",
									r#type: "button",
									onclick: move |_| {
										match day::save_found_place(&chosen) {
											Ok(place) => {
												if persist(
													config,
													error,
													saved_config::save_home(Some(place.id)),
													"Home",
												) {
													reset_home_search(
														search_id, open, query, results, searched,
														searching, recents,
													);
												}
											}
											Err(message) => error.set(Some(message)),
										}
									},
									span { class: "editor-item-name",
										"{found.name}"
										span { class: "hint editor-item-sub", "{found.address}" }
									}
								}
							}
						}
					}
				}
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| {
						reset_home_search(search_id, open, query, results, searched, searching, recents);
					},
					"Cancel"
				}
			} else if let Some(place) = home {
				p { class: "travel-name", "{place.name}" }
				if !place.address.is_empty() && place.address != place.name {
					p { class: "hint", "{place.address}" }
				}
				div { class: "travel-actions",
					button {
						id: "travel-home",
						class: "btn",
						r#type: "button",
						onclick: move |_| open.set(true),
						"Change"
					}
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| {
							persist(config, error, saved_config::save_home(None), "Home");
						},
						"Clear"
					}
				}
			} else {
				button {
					id: "travel-home",
					class: "btn editor-wide",
					r#type: "button",
					onclick: move |_| open.set(true),
					"Search for your home address"
				}
			}
		}
	}
}

/// Travel settings, matching the desktop section and saved as they change.
#[component]
pub fn TravelSettings(mut config: Signal<Config>) -> Element {
	let mut error = use_signal(|| None::<String>);
	let mode = config.read().travel.default_mode;
	let map = config.read().travel.map_app;
	rsx! {
		h3 { class: "settings-heading", "Travel" }
		crate::sealed_token::SealedTokenField {
			config,
			token: zenosyne_core::sealed::Token::Mapbox,
			id: "travel-api-token".to_owned(),
			label: "Mapbox access token",
			placeholder: "pk.…",
			info: "Use a public Mapbox access token to search for places and calculate trips. Set the encryption password in Application to save or unlock this token. It saves as you type; clear it to remove it.",
			on_saved: move |()| {
				config.set(day::load_config());
				error.set(None);
			},
		}
		{
			setting_select(
				"travel-default-mode",
				"Usual travel method",
				TravelMode::ALL,
				mode,
				move |mode| {
					persist(
						config,
						error,
						saved_config::save_default_travel_mode(mode),
						"the travel method",
					);
				},
			)
		}
		{
			setting_select(
				"travel-map-app",
				"Open in Maps uses",
				MapApp::ALL,
				map,
				move |app| {
					persist(config, error, saved_config::save_map_app(app), "the map");
				},
			)
		}
		HomeField { config, error }
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

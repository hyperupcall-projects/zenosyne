//! Travel between the places that events and tasks happen at.
//!
//! Places are found with the Mapbox Search Box API and saved in the config
//! (`config::TravelSettings`), where they keep the Mapbox ID and the
//! address whatever they are renamed to. A task points at a place by id; a
//! calendar event is matched to a place by its location text.
//!
//! Every event, task or habit with a place is a trip's destination, including
//! the tasks and habits planned in a time block. The trip starts at the place
//! of the nearest earlier one that has one, or at Home when there is none. How long a trip takes comes from the Mapbox Directions API, and is
//! kept in the config (`travel.routes`) so that it is only asked for once, by
//! any device.

pub mod map;

use std::collections::HashMap;

use chrono::NaiveDate;
use iced::Task;

use crate::app::{Message, State, queue_save};
use crate::blocking;
use crate::calendar::Event;
use crate::config::{MapApp, SavedRoute, TravelMode, TravelSettings};
use crate::timeblocking as tb;
#[cfg(test)]
use zenosyne_core::places::search_url;
use zenosyne_core::places::unique_legs;
pub use zenosyne_core::places::{
	Found, Hop, Leg, Route, START_OF_DAY, Stop, compute_route, distance_label, duration_label,
	location_text, parse_places, parse_route, route_label, route_url, saved_matches, search_places,
};

/// What a chosen place is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickTarget {
	/// Where this task, by id, happens.
	Task(String),
	/// Where this calendar event, by id, happens.
	Event(String),
	/// Home, where the day's travel starts and ends.
	Home,
}

/// A place search that is open: what was typed and what came back.
#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
	pub target: PickTarget,
	pub query: String,
	pub results: Vec<Found>,
	pub searching: bool,
	/// Whether a search has finished, so "no results" is not shown before one.
	pub searched: bool,
	pub error: Option<String>,
	/// Whether the query searches the saved places rather than Mapbox.
	pub recents: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RouteState {
	Loading,
	Ready(Route),
	Failed(String),
}

/// A trip from one place to another by one method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RouteKey {
	pub from: u64,
	pub to: u64,
	pub mode: TravelMode,
}

/// The details card that is open, for the trip it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Open {
	pub leg: Leg,
	/// What the trip leaves and what it arrives at, when it is one of a day's.
	pub between: Option<(String, String)>,
}

/// The pages of the Travel tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
	#[default]
	Locations,
	Connections,
}

impl Page {
	pub const ALL: [Self; 2] = [Self::Locations, Self::Connections];

	pub fn label(self) -> &'static str {
		match self {
			Self::Locations => "Locations",
			Self::Connections => "Connections",
		}
	}
}

/// What the Travel tab is in the middle of.
#[derive(Debug, Default)]
pub struct Workspace {
	pub page: Page,
	pub map: map::Workspace,
	/// Whether travel is shown on the calendar. Kept in the config, so the
	/// switch in the calendar menu stays where it was left.
	pub show: bool,
	pub picker: Option<Picker>,
	pub routes: HashMap<RouteKey, RouteState>,
	pub open: Option<Open>,
	/// The place being renamed and the title typed so far.
	pub rename: Option<(u64, String)>,
	/// Counts searches, so a slow answer to an old one is thrown away.
	serial: u64,
	/// The Mapbox token's settings fields.
	pub mapbox: MapboxEntry,
}

#[derive(Debug)]
pub struct MapboxEntry(pub crate::sealed_token::Entry);

impl Default for MapboxEntry {
	fn default() -> Self {
		Self(crate::sealed_token::Entry::new(
			zenosyne_core::sealed::Token::Mapbox,
		))
	}
}

impl Workspace {
	/// A workspace already showing travel, or not, as the saved setting asks.
	pub fn starting(show: bool) -> Self {
		Self {
			show,
			..Self::default()
		}
	}

	/// Starts from the trips worked out so far, by any device.
	pub fn seed(&mut self, saved: &[SavedRoute]) {
		for route in saved {
			self.routes.insert(
				RouteKey {
					from: route.from,
					to: route.to,
					mode: route.mode,
				},
				RouteState::Ready(Route {
					seconds: route.seconds,
					meters: route.meters,
				}),
			);
		}
	}

	pub fn state(&self, key: RouteKey) -> Option<&RouteState> {
		self.routes.get(&key)
	}
}

#[derive(Debug, Clone)]
pub enum Action {
	Map(map::Action),
	ShowPage(Page),
	/// Show or hide travel on the day view.
	Toggle,
	ApiKey(crate::sealed_token::Secret),
	/// Saves the typed key, once typing has stopped for a moment.
	SaveApiKey,
	ApiKeySaved(Result<&'static str, String>),
	/// Whether Mapbox takes the saved key.
	ApiKeyChecked(crate::sealed_token::Secret, Result<(), String>),
	DefaultMode(TravelMode),
	SetMapApp(MapApp),

	OpenPicker(PickTarget),
	ClosePicker,
	Query(String),
	Search,
	Searched(u64, Result<Vec<Found>, String>),
	/// Use the search result at this position.
	Choose(usize),
	/// Switch between searching Mapbox and searching the saved places.
	Recents,
	/// Use this saved place.
	ChooseSaved(u64),
	/// Star or unstar this saved place.
	Favorite(u64),
	/// Forget where the target is.
	Clear(PickTarget),

	/// Start renaming this place.
	Rename(u64),
	RenameText(String),
	SaveRename,
	CancelRename,

	OpenLeg(Leg, Option<(String, String)>),
	CloseLeg,
	SetMode(Leg, TravelMode),
	Recalculate(Leg),
	OpenMaps(Leg),
	/// Opens where an event happens, from the pin on its block: a page of
	/// the chosen map, or the link its location already is.
	OpenLocation(String),
	Routed(RouteKey, Result<Route, String>),
	/// Google answered a change to an event's location.
	EventLocationSaved(Result<(), String>),
}

/// Asks Mapbox whether the saved key works, unless it has been asked already.
pub(crate) fn check_key(state: &mut State) -> Task<Message> {
	state
		.travel
		.mapbox
		.0
		.check()
		.map(|(key, result)| Message::Travel(Action::ApiKeyChecked(key, result)))
}

pub(crate) fn retry_failed_routes(state: &mut State) {
	state
		.travel
		.routes
		.retain(|_, route| !matches!(route, RouteState::Failed(_)));
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Map(action) => map::update(state, action),
		Action::ShowPage(page) => {
			state.travel.page = page;
			Task::none()
		}
		Action::Toggle => {
			state.travel.show = !state.travel.show;
			state.config.travel.show = state.travel.show;
			if state.travel.show {
				// A trip that failed is tried again when travel is turned back on.
				state
					.travel
					.routes
					.retain(|_, route| !matches!(route, RouteState::Failed(_)));
			}
			queue_save(state)
		}

		Action::ApiKey(key) => {
			state.travel.mapbox.0.edit(key);
			Task::none()
		}
		Action::SaveApiKey => state
			.travel
			.mapbox
			.0
			.save_due()
			.map(|result| Message::Travel(Action::ApiKeySaved(result))),
		Action::ApiKeySaved(result) => {
			if result.is_ok() {
				// A key that was wrong may be right now. The settings watcher
				// brings the saved key.
				retry_failed_routes(state);
			}
			state.travel.mapbox.0.submitted(result);
			check_key(state)
		}
		Action::ApiKeyChecked(key, result) => {
			state.travel.mapbox.0.checked(key, result);
			Task::none()
		}

		Action::DefaultMode(mode) => {
			state.config.travel.default_mode = mode;
			queue_save(state)
		}

		Action::SetMapApp(app) => {
			state.config.travel.map_app = app;
			queue_save(state)
		}

		Action::OpenPicker(target) => {
			state.travel.picker = Some(Picker {
				target,
				query: String::new(),
				results: Vec::new(),
				searching: false,
				searched: false,
				error: None,
				recents: false,
			});
			iced::widget::operation::focus(iced::widget::Id::new(PICKER_INPUT))
		}

		Action::ClosePicker => {
			state.travel.picker = None;
			Task::none()
		}

		Action::Query(query) => {
			if let Some(picker) = &mut state.travel.picker {
				picker.query = query;
				picker.error = None;
			}
			Task::none()
		}

		Action::Search => search(state),

		Action::Searched(serial, result) => {
			if serial != state.travel.serial {
				return Task::none();
			}
			if let Some(picker) = &mut state.travel.picker {
				picker.searching = false;
				picker.searched = true;
				match result {
					Ok(results) => {
						picker.results = results;
						picker.error = None;
					}
					Err(error) => {
						picker.results.clear();
						picker.error = Some(error);
					}
				}
			}
			Task::none()
		}

		Action::Choose(index) => choose(state, index),

		Action::Recents => {
			if let Some(picker) = &mut state.travel.picker {
				picker.recents = !picker.recents;
				picker.error = None;
			}
			iced::widget::operation::focus(iced::widget::Id::new(PICKER_INPUT))
		}

		Action::ChooseSaved(id) => {
			if state.config.travel.place(id).is_none() {
				return Task::none();
			}
			let Some(picker) = state.travel.picker.take() else {
				return Task::none();
			};
			let save = queue_save(state);
			let assigned = assign(state, &picker.target, Some(id));
			Task::batch([save, assigned])
		}

		Action::Favorite(id) => {
			let Some(place) = state
				.config
				.travel
				.places
				.iter_mut()
				.find(|place| place.id == id)
			else {
				return Task::none();
			};
			place.favorite = !place.favorite;
			queue_save(state)
		}

		Action::Clear(target) => assign(state, &target, None),

		Action::Rename(id) => {
			if let Some(place) = state.config.travel.place(id) {
				state.travel.rename = Some((id, place.name.clone()));
			}
			Task::none()
		}

		Action::RenameText(text) => {
			if let Some((_, name)) = &mut state.travel.rename {
				*name = text;
			}
			Task::none()
		}

		Action::SaveRename => {
			let Some((id, name)) = state.travel.rename.clone() else {
				return Task::none();
			};
			let name = name.trim();
			// A place without a title would be a blank row, so it keeps the
			// edit open instead.
			if name.is_empty() {
				return Task::none();
			}
			if let Some(place) = state
				.config
				.travel
				.places
				.iter_mut()
				.find(|place| place.id == id)
			{
				place.name = name.to_owned();
			}
			state.travel.rename = None;
			queue_save(state)
		}

		Action::CancelRename => {
			state.travel.rename = None;
			Task::none()
		}

		Action::OpenLeg(leg, between) => {
			let close =
				crate::app::dispatch(state, Message::Event(crate::app::EventMessage::EventClosed));
			let block = crate::timeblocking::close(state);
			state.clear_calendar_overlays();
			state.travel.open = Some(Open { leg, between });
			Task::batch([close, block])
		}

		Action::CloseLeg => {
			state.travel.open = None;
			Task::none()
		}

		Action::SetMode(leg, mode) => {
			state.config.travel.set_mode(leg.from, leg.to, mode);
			let fetch = fetch_missing(state, [leg]);
			Task::batch([queue_save(state), fetch])
		}

		Action::Recalculate(leg) => {
			let mode = state.config.travel.mode_for(leg.from, leg.to);
			state.travel.routes.remove(&RouteKey {
				from: leg.from,
				to: leg.to,
				mode,
			});
			fetch_missing(state, [leg])
		}

		Action::OpenMaps(leg) => {
			if let Some(url) = maps_url(&state.config.travel, leg)
				&& let Err(error) = crate::calendar::oauth::open_in_browser(&url)
			{
				log::warn!("could not open the map: {error}");
			}
			Task::none()
		}

		Action::OpenLocation(url) => {
			if let Err(error) = crate::calendar::oauth::open_in_browser(&url) {
				log::warn!("could not open the location: {error}");
			}
			Task::none()
		}

		// A sync already running may have read the old location, which would
		// bring a place that was just cleared back. This outdates its answer
		// and fetches again.
		Action::EventLocationSaved(Ok(())) => crate::app::refresh_week_after_write(state),

		Action::EventLocationSaved(Err(error)) => {
			// The place is kept here, so trips still work; only Google's copy
			// of the location is behind.
			log::warn!("could not set the event's location on Google: {error}");
			state.calendar.error = Some(format!(
				"The place was saved here but not on Google: {error}"
			));
			Task::none()
		}

		Action::Routed(key, result) => match result {
			Ok(route) => {
				state.travel.routes.insert(key, RouteState::Ready(route));
				publish_routes(state);
				Task::none()
			}
			Err(error) => {
				state.travel.routes.insert(key, RouteState::Failed(error));
				Task::none()
			}
		},
	}
}

/// The id of the search box, so opening a search can focus it.
pub const PICKER_INPUT: &str = "travel-search";

fn search(state: &mut State) -> Task<Message> {
	let Some(picker) = &mut state.travel.picker else {
		return Task::none();
	};
	let query = picker.query.trim().to_owned();
	if query.is_empty() || picker.searching {
		return Task::none();
	}
	let Some(key) = state.config.travel.key() else {
		picker.error = Some(NO_KEY.to_owned());
		return Task::none();
	};

	picker.searching = true;
	picker.error = None;
	state.travel.serial += 1;
	let serial = state.travel.serial;

	let proximity = state
		.config
		.travel
		.home
		.and_then(|id| state.config.travel.place(id))
		.map(|home| (home.lng, home.lat));
	blocking::run(move || search_places(&key, &query, proximity))
		.map(move |result| Message::Travel(Action::Searched(serial, result)))
}

/// What is shown when a key is needed and there is none.
pub const NO_KEY: &str =
	"Add a Mapbox access token in Settings first, or unlock it there with its password.";

fn choose(state: &mut State, index: usize) -> Task<Message> {
	let Some(picker) = state.travel.picker.take() else {
		return Task::none();
	};
	let Some(found) = picker.results.get(index) else {
		state.travel.picker = Some(picker);
		return Task::none();
	};

	let id = state.config.travel.add_place(
		&found.name,
		&found.address,
		&found.place_id,
		found.lat,
		found.lng,
	);
	let save = queue_save(state);
	let assigned = assign(state, &picker.target, Some(id));

	Task::batch([save, assigned])
}

/// Points the target at a place, or at none.
fn assign(state: &mut State, target: &PickTarget, place: Option<u64>) -> Task<Message> {
	match target {
		PickTarget::Home => {
			state.config.travel.home = place;
			queue_save(state)
		}
		PickTarget::Task(id) => {
			crate::timeblocking::update(state, tb::Action::Location(id.clone(), place))
		}
		PickTarget::Event(id) => {
			let text = place
				.and_then(|id| state.config.travel.place(id))
				.map(location_text)
				.unwrap_or_default();
			// Picking the place it has already leaves nothing to save.
			let unchanged = state.calendar.event(id).is_some_and(|event| {
				event.details.location == text && place_of(&state.config.travel, event) == place
			});
			// In the event's editor the place waits for Save, like the
			// editor's other fields, and goes as far as the save's scope.
			if let Some(draft) = state
				.calendar
				.edit_draft
				.as_mut()
				.filter(|draft| draft.id == *id)
			{
				draft.place = (!unchanged).then_some(crate::calendar::PlacePick {
					id: place,
					location: text,
				});
				return Task::none();
			}
			set_event_place(state, id, place, text)
		}
	}
}

/// The place picked for an event in its editor and not saved yet.
fn picked_place<'a>(state: &'a State, event: &Event) -> Option<&'a crate::calendar::PlacePick> {
	state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| draft.id == event.id)
		.and_then(|draft| draft.place.as_ref())
}

/// The place an event is shown at: the one picked in its editor and not saved
/// yet, or else the event's own.
pub fn shown_place(state: &State, event: &Event) -> Option<u64> {
	match picked_place(state, event) {
		Some(pick) => pick.id,
		None => place_of(&state.config.travel, event),
	}
}

/// Where the location mark of an event on the calendar leads, if it has one.
/// A place picked in its editor counts before it is saved.
pub fn shown_location_url(state: &State, event: &Event) -> Option<String> {
	let travel = &state.config.travel;
	if picked_place(state, event).is_none() {
		return travel.location_url(event);
	}
	// The place saved for the event is not the one shown. The pick is found
	// by its text, which `event` has as its location.
	zenosyne_core::places::location_url(travel.map_app, &travel.places, &Default::default(), event)
}

/// Keeps an event's place here, so trips are known at once, and shows its
/// location on the event until Google's copy comes back.
pub fn remember_event_place(
	state: &mut State,
	id: &str,
	place: Option<u64>,
	text: &str,
) -> Task<Message> {
	match place {
		Some(place) => {
			state
				.config
				.travel
				.event_places
				.insert(id.to_owned(), place);
		}
		None => {
			state.config.travel.event_places.remove(id);
		}
	}
	state.calendar.set_location(id, text);
	queue_save(state)
}

/// Gives a calendar event a place, or takes it away. The choice is kept here,
/// so trips are known at once, and the place's name and address are written
/// to the event's location on Google so it reads the same there.
fn set_event_place(state: &mut State, id: &str, place: Option<u64>, text: String) -> Task<Message> {
	let Some(calendar_id) = state
		.calendar
		.event(id)
		.map(|event| event.calendar_id.clone())
	else {
		return Task::none();
	};
	let save = remember_event_place(state, id, place, &text);

	let id = id.to_owned();
	let write =
		blocking::run(move || crate::calendar::set_event_location(&calendar_id, &id, &text))
			.map(|result| Message::Travel(Action::EventLocationSaved(result)));

	Task::batch([save, write])
}

/// Works out whichever trips the day view or the open card needs and does
/// not have yet. Runs after every message, so a synced event, a day change
/// or a new location all find their trips without each having to ask.
pub fn reconcile(state: &mut State) -> Task<Message> {
	let mut legs: Vec<Leg> = Vec::new();

	if state.travel.show {
		if state.range_view_active() {
			let days = state.calendar_dates();
			for events in state
				.calendar
				.travel_stops_on_days(&days, &state.config.calendar)
			{
				legs.extend(hops_of(state, events).into_iter().map(|hop| hop.leg));
			}
		} else {
			legs.extend(
				day_hops(state, state.calendar.day)
					.into_iter()
					.map(|hop| hop.leg),
			);
		}
	}
	if let Some(open) = &state.travel.open {
		legs.push(open.leg);
	}

	publish_routes(state);
	fetch_missing(state, legs)
}

/// Copies the trips worked out so far into the config, which keeps them and is
/// how they reach the phone: it draws them without asking Mapbox. Runs when a
/// trip is worked out, and from `reconcile`.
fn publish_routes(state: &mut State) {
	let mut changed = false;
	for (key, route) in &state.travel.routes {
		let RouteState::Ready(route) = route else {
			continue;
		};
		let saved = SavedRoute {
			from: key.from,
			to: key.to,
			mode: key.mode,
			seconds: route.seconds,
			meters: route.meters,
		};
		let routes = &mut state.config.travel.routes;
		match routes
			.iter_mut()
			.find(|old| old.from == key.from && old.to == key.to && old.mode == key.mode)
		{
			Some(old) if *old == saved => {}
			Some(old) => {
				*old = saved;
				changed = true;
			}
			None => {
				routes.push(saved);
				changed = true;
			}
		}
	}
	if changed {
		// The routes map has no order, and the file should not churn with it.
		state
			.config
			.travel
			.routes
			.sort_by_key(|route| (route.from, route.to, route.mode.profile()));
		let _ = queue_save(state);
	}
}

/// Takes in the trips another device worked out since the settings were last
/// read, such as one recalculated on the phone. Without this `publish_routes`
/// would put this device's older answer back.
pub fn adopt_routes(state: &mut State, before: &[SavedRoute]) {
	let new: Vec<SavedRoute> = state
		.config
		.travel
		.routes
		.iter()
		.filter(|saved| !before.contains(saved))
		.cloned()
		.collect();
	state.travel.seed(&new);
}

/// Asks Mapbox for each trip that has not been asked for.
fn fetch_missing(state: &mut State, legs: impl IntoIterator<Item = Leg>) -> Task<Message> {
	let Some(key) = state.config.travel.key() else {
		return Task::none();
	};

	let mut tasks = Vec::new();
	for leg in legs {
		let mode = state.config.travel.mode_for(leg.from, leg.to);
		let route = RouteKey {
			from: leg.from,
			to: leg.to,
			mode,
		};
		if state.travel.routes.contains_key(&route) {
			continue;
		}
		let (Some(from), Some(to)) = (
			state.config.travel.place(leg.from).cloned(),
			state.config.travel.place(leg.to).cloned(),
		) else {
			continue;
		};

		state.travel.routes.insert(route, RouteState::Loading);
		let key = key.clone();
		tasks.push(
			blocking::run(move || compute_route(&key, &from, &to, mode))
				.map(move |result| Message::Travel(Action::Routed(route, result))),
		);
	}

	Task::batch(tasks)
}

// ---------------------------------------------------------------------------
// Which trips a day needs
// ---------------------------------------------------------------------------

/// The place an event happens at, if it has one that is saved.
///
/// A task has the place it was given. A calendar event has only the text
/// Google keeps, so it is matched against the saved places' titles and
/// addresses.
pub fn place_of(travel: &TravelSettings, event: &Event) -> Option<u64> {
	zenosyne_core::places::place_of(&travel.places, &travel.event_places, event)
}

/// The trips a day needs, in order, given its events in the order they happen.
pub fn hops(travel: &TravelSettings, stops: &[Stop]) -> Vec<Hop> {
	zenosyne_core::places::hops(&travel.places, travel.home, stops)
}

/// The trips of one day, between the events the grid draws for it and the
/// tasks and habits it draws inside their time blocks.
pub fn day_hops(state: &State, day: NaiveDate) -> Vec<Hop> {
	hops_of(
		state,
		state.calendar.travel_stops_on(day, &state.config.calendar),
	)
}

/// The trips between a day's stops, given in stop order.
fn hops_of(state: &State, events: Vec<&Event>) -> Vec<Hop> {
	let stops: Vec<Stop> = events
		.into_iter()
		.map(|event| Stop {
			id: event.id.clone(),
			title: event.title.clone(),
			place: shown_place(state, event),
		})
		.collect();

	hops(&state.config.travel, &stops)
}

/// The different trips the day in view makes, in the order it makes them.
pub fn day_connections(state: &State) -> Vec<Leg> {
	unique_legs(day_hops(state, state.calendar.day))
}

/// The different trips every loaded day makes, earliest day first.
pub fn all_connections(state: &State) -> Vec<Leg> {
	unique_legs(
		state
			.calendar
			.loaded_days()
			.into_iter()
			.flat_map(|day| day_hops(state, day)),
	)
}

// ---------------------------------------------------------------------------
// How a trip reads
// ---------------------------------------------------------------------------

/// What is known about a trip.
#[derive(Debug, Clone, PartialEq)]
pub enum Summary {
	/// There is no token to ask Mapbox with.
	NoKey,
	/// Nobody has asked yet.
	Unknown,
	Loading,
	Failed(String),
	Ready(Route),
}

pub fn summary(state: &State, leg: Leg) -> Summary {
	let mode = state.config.travel.mode_for(leg.from, leg.to);
	match state.travel.state(RouteKey {
		from: leg.from,
		to: leg.to,
		mode,
	}) {
		Some(RouteState::Ready(route)) => Summary::Ready(*route),
		Some(RouteState::Loading) => Summary::Loading,
		Some(RouteState::Failed(error)) => Summary::Failed(error.clone()),
		None if state.config.travel.key().is_none() => Summary::NoKey,
		None => Summary::Unknown,
	}
}

/// The one line a trip is given on the timeline, with distance in its details.
pub fn short_label(state: &State, leg: Leg) -> String {
	let mode = state.config.travel.mode_for(leg.from, leg.to);
	match summary(state, leg) {
		Summary::Ready(route) => zenosyne_core::places::travel_label(route.seconds, mode),
		Summary::Loading | Summary::Unknown => format!("{mode} · calculating…"),
		Summary::Failed(_) => format!("{mode} · no route"),
		Summary::NoKey => "Add a Mapbox token in Settings".to_owned(),
	}
}

/// A page of the chosen map showing the trip.
fn maps_url(travel: &TravelSettings, leg: Leg) -> Option<String> {
	let from = travel.place(leg.from)?;
	let to = travel.place(leg.to)?;
	let mode = travel.mode_for(leg.from, leg.to);
	Some(zenosyne_core::places::maps_url(
		travel.map_app,
		mode,
		from,
		to,
	))
}

#[cfg(test)]
mod tests;

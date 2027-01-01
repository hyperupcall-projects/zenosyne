use super::*;
use crate::config::Config;

use serde_json::json;

fn state() -> State {
	State::blank()
}

fn place(travel: &mut TravelSettings, name: &str, mapbox: &str) -> u64 {
	travel.add_place(name, &format!("{name}, 1 Main St"), mapbox, 1.0, 2.0)
}

fn stop(id: &str, place: Option<u64>) -> Stop {
	Stop {
		id: id.to_owned(),
		title: id.to_owned(),
		place,
	}
}

fn found(name: &str) -> Found {
	Found {
		place_id: format!("mapbox-{name}"),
		name: name.to_owned(),
		address: format!("{name}, 1 Main St"),
		lat: 10.0,
		lng: 20.0,
	}
}

#[test]
fn each_event_is_reached_from_the_one_before_it() {
	let mut travel = TravelSettings::default();
	let a = place(&mut travel, "A", "g-a");
	let b = place(&mut travel, "B", "g-b");
	let c = place(&mut travel, "C", "g-c");

	let found = hops(
		&travel,
		&[stop("a", Some(a)), stop("b", Some(b)), stop("c", Some(c))],
	);
	let legs: Vec<_> = found.iter().map(|hop| hop.leg).collect();

	assert_eq!(
		legs,
		[Leg { from: a, to: b }, Leg { from: b, to: c }],
		"A to B and B to C, never A to C"
	);
	assert_eq!(found[0].before, "b");
	assert_eq!(found[1].before, "c");
}

#[test]
fn staying_put_and_not_knowing_where_make_no_trip_to_that_event() {
	let mut travel = TravelSettings::default();
	let a = place(&mut travel, "A", "g-a");
	let b = place(&mut travel, "B", "g-b");

	let same = hops(&travel, &[stop("1", Some(a)), stop("2", Some(a))]);
	assert!(same.is_empty());

	// The event in the middle has no place, so it has no trip, and the
	// last is reached from the nearest earlier event that has one.
	let gap = hops(
		&travel,
		&[stop("1", Some(a)), stop("2", None), stop("3", Some(b))],
	);
	assert_eq!(gap.len(), 1);
	assert_eq!(gap[0].leg, Leg { from: a, to: b });
	assert_eq!(gap[0].before, "3");
	assert_eq!(gap[0].from_title, "1");
}

#[test]
fn the_first_event_is_reached_from_home() {
	let mut travel = TravelSettings::default();
	let home = place(&mut travel, "Home", "g-home");
	let work = place(&mut travel, "Work", "g-work");
	let gym = place(&mut travel, "Gym", "g-gym");
	travel.home = Some(home);

	let found = hops(&travel, &[stop("w", Some(work)), stop("g", Some(gym))]);

	assert_eq!(found.len(), 2);
	assert_eq!(
		found[0].leg,
		Leg {
			from: home,
			to: work
		}
	);
	assert_eq!(found[0].before, "w");
	assert_eq!(found[0].from_title, START_OF_DAY);
	assert_eq!(
		found[1].leg,
		Leg {
			from: work,
			to: gym
		}
	);

	// Home is the source for an event with a place when nothing earlier has one.
	let later = hops(&travel, &[stop("x", None), stop("w", Some(work))]);
	assert_eq!(later.len(), 1);
	assert_eq!(later[0].leg.from, home);

	// An event at home needs no trip, and no events need none.
	assert!(hops(&travel, &[stop("h", Some(home))]).is_empty());
	assert!(hops(&travel, &[]).is_empty());
}

#[test]
fn a_default_place_that_was_removed_makes_no_trip() {
	let mut travel = TravelSettings::default();
	let work = place(&mut travel, "Work", "g-work");
	travel.home = Some(12345);

	assert!(hops(&travel, &[stop("w", Some(work))]).is_empty());
}

#[test]
fn a_calendar_event_is_matched_to_a_place_by_its_location_text() {
	let mut travel = TravelSettings::default();
	let work = place(&mut travel, "Work", "g-work");

	let mut event = crate::calendar::sample_snapshot().events.remove(0);
	event.id = "event-1".into();
	event.calendar_id = "primary".into();

	for text in ["work", "  Work  ", "Work, 1 Main St", "WORK,   1 main st"] {
		event.details.location = text.into();
		assert_eq!(place_of(&travel, &event), Some(work), "{text:?}");
	}

	event.details.location = "Elsewhere".into();
	assert_eq!(place_of(&travel, &event), None);
	event.details.location = String::new();
	assert_eq!(place_of(&travel, &event), None);
}

#[test]
fn a_calendar_event_given_a_place_keeps_it_whatever_google_says() {
	let mut state = State::blank();
	state.calendar = crate::calendar::Store::with_snapshot(crate::calendar::sample_snapshot());
	let work = place(&mut state.config.travel, "Work", "g-work");
	state.config.travel.places[0].address = "1 Main St".into();

	let _ = update(
		&mut state,
		Action::OpenPicker(PickTarget::Event("standup".into())),
	);
	state.travel.picker.as_mut().unwrap().results = vec![Found {
		place_id: "g-work".into(),
		name: "Work".into(),
		address: "1 Main St".into(),
		lat: 0.0,
		lng: 0.0,
	}];
	let _ = update(&mut state, Action::Choose(0));

	// The place is remembered and the event's own location reads like it.
	assert_eq!(state.config.travel.event_places.get("standup"), Some(&work));
	let event = state.calendar.event("standup").unwrap();
	assert_eq!(event.details.location, "Work, 1 Main St");
	assert_eq!(place_of(&state.config.travel, event), Some(work));

	// A location typed in Google later does not undo the choice.
	state.calendar.set_location("standup", "Room 4");
	let event = state.calendar.event("standup").unwrap();
	assert_eq!(place_of(&state.config.travel, event), Some(work));

	// Clearing removes both.
	let _ = update(
		&mut state,
		Action::Clear(PickTarget::Event("standup".into())),
	);
	assert!(state.config.travel.event_places.is_empty());
	let event = state.calendar.event("standup").unwrap();
	assert_eq!(event.details.location, "");
	assert_eq!(place_of(&state.config.travel, event), None);

	// Only a choice made here is written down: an untouched file stays as it was.
	assert!(
		!toml::to_string(&state.config.travel)
			.unwrap()
			.contains("event_places")
	);
}

/// A day of Standup at X, Deep work with no place, and Lunch at Y, with
/// the addresses Mapbox really gives, which do not repeat the title.
fn day_with_a_trip_to_lunch() -> (State, u64, u64) {
	let mut state = State::blank();
	state.calendar = crate::calendar::Store::with_snapshot(crate::calendar::sample_snapshot());
	let travel = &mut state.config.travel;
	let x = travel.add_place("Office", "500 Market St, Springfield", "m-x", 1.0, 1.0);
	let y = travel.add_place("Cafe", "66 Mint St, Springfield", "m-y", 2.0, 2.0);
	for event in &mut state.calendar.events {
		event.details.location = String::new();
	}
	state.calendar.set_location("standup", "Office");
	state.calendar.set_location("lunch", "Cafe");
	(state, x, y)
}

fn give_place(state: &mut State, id: &str, mapbox: &str, name: &str, address: &str) {
	let _ = update(state, Action::OpenPicker(PickTarget::Event(id.into())));
	state.travel.picker.as_mut().unwrap().results = vec![Found {
		place_id: mapbox.into(),
		name: name.into(),
		address: address.into(),
		lat: 0.0,
		lng: 0.0,
	}];
	let _ = update(state, Action::Choose(0));
}

fn trips(state: &State) -> Vec<(Leg, String)> {
	day_hops(state, state.calendar.day)
		.into_iter()
		.map(|hop| (hop.leg, hop.before))
		.collect()
}

/// Giving a place to an event between two others changes the trips on both
/// sides of it: the later event is now reached from this one.
#[test]
fn a_place_added_between_two_events_moves_the_trip_to_it() {
	let (mut state, x, y) = day_with_a_trip_to_lunch();
	let trip = Leg { from: x, to: y };
	assert_eq!(trips(&state), [(trip, "lunch".to_owned())]);

	give_place(&mut state, "deep", "m-y", "Cafe", "66 Mint St, Springfield");

	assert_eq!(trips(&state), [(trip, "deep".to_owned())]);
}

/// The row in `event_places` is only one of the two records of an event's
/// place. A config reload can drop it, and an event's other occurrences or
/// a copy of it never had one. The location on the event has to do.
#[test]
fn the_trips_follow_the_events_location_without_its_event_places_row() {
	let (mut state, x, y) = day_with_a_trip_to_lunch();

	give_place(&mut state, "deep", "m-y", "Cafe", "66 Mint St, Springfield");
	state.config.travel.event_places.clear();

	assert_eq!(trips(&state), [(Leg { from: x, to: y }, "deep".to_owned())]);
}

#[test]
fn clearing_a_place_puts_the_trip_back_even_with_copies_of_the_event() {
	let (mut state, x, y) = day_with_a_trip_to_lunch();
	give_place(&mut state, "deep", "m-y", "Cafe", "66 Mint St, Springfield");

	// Held twice, as an event is once it has been opened on its own.
	state.calendar.detail_event = state.calendar.event("deep").cloned();

	let _ = update(&mut state, Action::Clear(PickTarget::Event("deep".into())));

	assert_eq!(
		trips(&state),
		[(Leg { from: x, to: y }, "lunch".to_owned())],
		"the copy the trips are worked out from still had the old location"
	);
}

/// A sync that left before the write reached Google brings the old location
/// back with it, so its answer must not be believed.
#[test]
fn a_written_location_outdates_a_sync_already_running() {
	let (mut state, ..) = day_with_a_trip_to_lunch();
	let before = state.task_operations.revision;

	let _ = update(&mut state, Action::EventLocationSaved(Ok(())));

	assert_ne!(state.task_operations.revision, before);
}

/// A day of Standup at the Office, then an Errands time block at the
/// Office from 17:00 with a task at the Gym and then a habit at the Cafe
/// planned in it, which the grid draws inside the block.
fn day_with_a_planned_block() -> (State, [u64; 3]) {
	let mut state = State::blank();
	state.calendar = crate::calendar::Store::with_snapshot(crate::calendar::sample_snapshot());
	state.config.calendar.app_calendar = Some("app".into());
	let travel = &mut state.config.travel;
	let office = travel.add_place("Office", "500 Market St, Springfield", "m-o", 1.0, 1.0);
	let gym = travel.add_place("Gym", "66 Mint St, Springfield", "m-g", 2.0, 2.0);
	let cafe = travel.add_place("Cafe", "1 Pine St, Springfield", "m-c", 3.0, 3.0);
	for event in &mut state.calendar.events {
		event.details.location = String::new();
	}
	state.calendar.set_location("standup", "Office");

	let day = state.calendar.day;
	let template = state.calendar.event("lunch").unwrap().clone();
	let item = |id: &str, hour, minute, minutes| {
		let start = crate::calendar::at_clock(day, hour, minute);
		crate::calendar::Event {
			id: id.into(),
			calendar_id: "app".into(),
			title: id.into(),
			start,
			end: start + chrono::Duration::minutes(minutes),
			details: Default::default(),
			..template.clone()
		}
	};
	let planned = |id: &str, minute, place, habit: Option<&str>| {
		let mut task = item(id, 17, minute, 30);
		task.details.task_data = Some(crate::task_db::TaskData {
			id: minute.into(),
			metadata: tb::Metadata {
				block: Some("app/errands".into()),
				minutes: 30,
				order: minute.into(),
				location: Some(place),
				habit_id: habit.map(str::to_owned),
				..Default::default()
			},
		});
		task
	};
	let mut errands = item("errands", 17, 0, 60);
	errands.details.location = "Office".into();
	state.calendar.events.extend([
		planned("post", 0, gym, None),
		planned("run", 30, cafe, Some("run")),
		errands,
	]);
	(state, [office, gym, cafe])
}

/// The grid draws what is planned in a time block inside it rather than
/// on its own, but a task or habit there is reached like any event, with
/// the block reached before what is planned in it.
#[test]
fn tasks_and_habits_planned_in_a_time_block_are_reached_like_events() {
	let (state, [office, gym, cafe]) = day_with_a_planned_block();
	let day = state.calendar.day;
	let drawn: Vec<&str> = state
		.calendar
		.timed_events_on(day, &state.config.calendar)
		.iter()
		.map(|event| event.id.as_str())
		.collect();
	assert!(!drawn.contains(&"post") && !drawn.contains(&"run"));

	// The block is at the Office already, so the walk from the standup is
	// only to the gym and then to the cafe.
	assert_eq!(
		trips(&state),
		[
			(
				Leg {
					from: office,
					to: gym
				},
				"post".to_owned()
			),
			(
				Leg {
					from: gym,
					to: cafe
				},
				"run".to_owned()
			),
		]
	);

	// The week and month views find the same stops.
	let ids = |events: Vec<&Event>| -> Vec<String> {
		events.into_iter().map(|event| event.id.clone()).collect()
	};
	assert_eq!(
		ids(state
			.calendar
			.travel_stops_on_days(&[day], &state.config.calendar)
			.remove(0)),
		ids(state.calendar.travel_stops_on(day, &state.config.calendar))
	);
}

#[test]
fn a_task_has_the_place_it_was_given() {
	let mut travel = TravelSettings::default();
	let gym = place(&mut travel, "Gym", "g-gym");

	let mut task = crate::calendar::sample_snapshot().events.remove(0);
	task.id = "task:1".into();
	task.calendar_id = "tasks:list".into();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: tb::Metadata {
			location: Some(gym),
			..Default::default()
		},
	});
	assert_eq!(place_of(&travel, &task), Some(gym));

	// A place that has gone reads as no place.
	task.details.task_data.as_mut().unwrap().metadata.location = Some(7);
	assert_eq!(place_of(&travel, &task), None);
}

#[test]
fn choosing_the_same_mapbox_place_twice_keeps_one_place_and_its_title() {
	let mut travel = TravelSettings::default();
	let first = travel.add_place("Cafe", "1 Main St", "g-cafe", 1.0, 2.0);
	travel.places[0].name = "The usual".into();
	let second = travel.add_place("Cafe", "1 Main St", "g-cafe", 1.0, 2.0);

	assert_eq!(first, second);
	assert_eq!(travel.places.len(), 1);
	assert_eq!(travel.places[0].name, "The usual");
	assert_eq!(travel.places[0].place_id, "g-cafe");
}

#[test]
fn the_method_is_the_default_until_a_trip_is_set() {
	let mut travel = TravelSettings::default();
	assert_eq!(travel.mode_for(1, 2), TravelMode::Walk);

	travel.default_mode = TravelMode::Car;
	assert_eq!(travel.mode_for(1, 2), TravelMode::Car);

	travel.set_mode(1, 2, TravelMode::Bike);
	travel.set_mode(1, 2, TravelMode::Walk);
	assert_eq!(travel.mode_for(1, 2), TravelMode::Walk);
	assert_eq!(
		travel.mode_for(2, 1),
		TravelMode::Car,
		"the way back is its own trip"
	);
	assert_eq!(travel.modes.len(), 1);
}

#[test]
fn travel_settings_survive_the_config_file_and_stay_out_of_an_untouched_one() {
	let untouched = toml::to_string_pretty(&Config::default()).unwrap();
	assert!(!untouched.contains("travel"), "{untouched}");

	let mut config = Config::default();
	let home = place(&mut config.travel, "Home", "g-home");
	let work = place(&mut config.travel, "Work", "g-work");
	config.travel.api_key = "key".into();
	config.travel.home = Some(home);
	config.travel.default_mode = TravelMode::Car;
	config.travel.set_mode(home, work, TravelMode::Bike);

	let text = toml::to_string_pretty(&config).unwrap();
	let read: Config = toml::from_str(&text).unwrap();
	assert_eq!(read.travel, config.travel);
}

#[test]
fn places_are_read_out_of_a_search_response() {
	let response = json!({
		"type": "FeatureCollection",
		"features": [
			{
				"type": "Feature",
				"geometry": { "type": "Point", "coordinates": [-122.40, 37.78] },
				"properties": {
					"mapbox_id": "dXJu1",
					"name": "Blue Bottle",
					"full_address": "66 Mint St, San Francisco, California 94103, United States",
					"place_formatted": "San Francisco, California 94103, United States"
				}
			},
			{
				"type": "Feature",
				"geometry": { "type": "Point", "coordinates": [-122.27, 37.80] },
				"properties": {
					"mapbox_id": "dXJu2",
					"name": "",
					"full_address": "12 Pine Rd, Oakland, California, United States"
				}
			},
			{
				"type": "Feature",
				"geometry": { "type": "Point", "coordinates": [-122.0, 37.0] },
				"properties": { "name": "No id" }
			},
			{
				"type": "Feature",
				"properties": {
					"mapbox_id": "no-location",
					"name": "Nowhere"
				}
			}
		]
	});

	let places = parse_places(&response);
	assert_eq!(
		places.len(),
		2,
		"a place without an id or location is skipped"
	);
	assert_eq!(places[0].name, "Blue Bottle");
	assert_eq!(places[0].place_id, "dXJu1");
	assert_eq!(
		places[0].address,
		"66 Mint St, San Francisco, California 94103, United States"
	);
	assert_eq!(
		(places[0].lat, places[0].lng),
		(37.78, -122.40),
		"GeoJSON lists longitude first"
	);
	assert_eq!(
		places[1].name, "12 Pine Rd",
		"no title falls back to the street"
	);

	assert!(
		parse_places(&json!({})).is_empty(),
		"no match is an empty body"
	);
}

#[test]
fn a_route_response_gives_seconds_and_meters() {
	let route = parse_route(&json!({
		"code": "Ok",
		"routes": [{ "duration": 753.6, "distance": 1233.8 }]
	}))
	.unwrap();
	assert_eq!(
		route,
		Route {
			seconds: 754,
			meters: 1234
		}
	);

	let none = parse_route(&json!({ "routes": [{ "duration": 0.0 }] })).unwrap();
	assert_eq!(
		none,
		Route {
			seconds: 0,
			meters: 0
		}
	);

	assert!(parse_route(&json!({})).is_err());
	assert!(parse_route(&json!({ "routes": [] })).is_err());
	assert!(parse_route(&json!({ "routes": [{ "distance": 5.0 }] })).is_err());
}

#[test]
fn a_route_request_names_the_places_and_the_method() {
	let mut travel = TravelSettings::default();
	let a = travel.add_place("A", "", "m-a", 1.5, 2.5);
	let b = travel.add_place("B", "", "m-b", 3.5, 4.5);

	let url = route_url(
		"pk.key",
		travel.place(a).unwrap(),
		travel.place(b).unwrap(),
		TravelMode::Car,
	);
	assert_eq!(
		url,
		"https://api.mapbox.com/directions/v5/mapbox/driving/2.5,1.5;4.5,3.5\
             ?overview=false&access_token=pk.key",
		"coordinates are longitude then latitude"
	);

	for (mode, profile) in [
		(TravelMode::Walk, "walking"),
		(TravelMode::Bike, "cycling"),
		(TravelMode::Car, "driving"),
	] {
		let url = route_url(
			"k",
			travel.place(a).unwrap(),
			travel.place(b).unwrap(),
			mode,
		);
		assert!(url.contains(&format!("/mapbox/{profile}/")), "{url}");
	}
}

#[test]
fn the_map_choice_is_kept_in_the_config_only_when_changed() {
	let untouched = toml::to_string_pretty(&TravelSettings::default()).unwrap();
	assert!(untouched.contains("map_app = \"OpenStreetMap\""));

	let mut config = Config::default();
	config.travel.map_app = MapApp::GoogleMaps;
	let text = toml::to_string_pretty(&config).unwrap();
	let read: Config = toml::from_str(&text).unwrap();
	assert_eq!(read.travel.map_app, MapApp::GoogleMaps);

	let old: TravelSettings = toml::from_str("api_key = \"k\"").unwrap();
	assert_eq!(old.map_app, MapApp::OpenStreetMap);
}

#[test]
fn home_round_trips() {
	let read: TravelSettings = toml::from_str("home = 3").unwrap();
	assert_eq!(read.home, Some(3));
	let saved = toml::to_string(&read).unwrap();
	assert_eq!(toml::from_str::<TravelSettings>(&saved).unwrap(), read);
}

#[test]
fn search_biases_near_home_with_longitude_first_and_escapes_input() {
	let url = search_url("key&value", "coffee & tea", Some((-122.4, 37.8)));
	let parsed = url::Url::parse(&url).unwrap();
	let params: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
	assert_eq!(params["q"], "coffee & tea");
	assert_eq!(params["access_token"], "key&value");
	assert_eq!(params["proximity"], "-122.4,37.8");
	assert!(
		!params.contains_key("bbox"),
		"distant places remain searchable"
	);
	for proximity in [
		None,
		Some((f64::NAN, 0.0)),
		Some((0.0, 91.0)),
		Some((181.0, 0.0)),
	] {
		assert!(!search_url("key", "coffee", proximity).contains("proximity="));
	}
}

#[test]
fn trips_read_in_minutes_and_kilometers() {
	assert_eq!(duration_label(0), "1 min");
	assert_eq!(duration_label(61), "2 min");
	assert_eq!(duration_label(754), "13 min");
	assert_eq!(duration_label(3900), "1 h 05 min");
	assert_eq!(
		distance_label(850, crate::config::DistanceUnit::Kilometers),
		"850 m"
	);
	assert_eq!(
		distance_label(1234, crate::config::DistanceUnit::Kilometers),
		"1.2 km"
	);
	assert_eq!(
		route_label(
			Route {
				seconds: 600,
				meters: 2000
			},
			crate::config::DistanceUnit::Kilometers
		),
		"10 min · 2.0 km"
	);
}

#[test]
fn a_search_needs_a_key_and_something_to_look_for() {
	let mut state = state();
	let _ = update(&mut state, Action::OpenPicker(PickTarget::Home));

	let _ = update(&mut state, Action::Search);
	let picker = state.travel.picker.as_ref().unwrap();
	assert!(!picker.searching && picker.error.is_none(), "nothing typed");

	let _ = update(&mut state, Action::Query("coffee".into()));
	// Keep the environment's own key out of the test.
	if state.config.travel.key().is_none() {
		let _ = update(&mut state, Action::Search);
		let picker = state.travel.picker.as_ref().unwrap();
		assert_eq!(picker.error.as_deref(), Some(NO_KEY));
		assert!(!picker.searching);
	}
}

#[test]
fn a_late_answer_to_an_old_search_is_ignored() {
	let mut state = state();
	let _ = update(&mut state, Action::OpenPicker(PickTarget::Home));
	state.travel.serial = 5;

	let _ = update(&mut state, Action::Searched(4, Ok(vec![found("Old")])));
	assert!(state.travel.picker.as_ref().unwrap().results.is_empty());

	let _ = update(&mut state, Action::Searched(5, Ok(vec![found("New")])));
	let picker = state.travel.picker.as_ref().unwrap();
	assert_eq!(picker.results.len(), 1);
	assert!(picker.searched);

	let _ = update(&mut state, Action::Searched(5, Err("Quota".into())));
	let picker = state.travel.picker.as_ref().unwrap();
	assert!(picker.results.is_empty());
	assert_eq!(picker.error.as_deref(), Some("Quota"));
}

#[test]
fn choosing_a_result_sets_and_clears_home() {
	let mut state = state();

	for _ in 0..2 {
		let _ = update(&mut state, Action::OpenPicker(PickTarget::Home));
		state.travel.picker.as_mut().unwrap().results = vec![found("Home")];
		let _ = update(&mut state, Action::Choose(0));

		assert!(state.travel.picker.is_none(), "choosing closes the search");
		let id = state.config.travel.home.expect("Home is set");
		assert_eq!(state.config.travel.place(id).unwrap().name, "Home");

		let _ = update(&mut state, Action::Clear(PickTarget::Home));
		assert_eq!(state.config.travel.home, None);
	}
	assert_eq!(
		state.config.travel.places.len(),
		1,
		"one place, chosen twice"
	);
}

#[test]
fn a_saved_place_can_be_starred_and_chosen_without_mapbox() {
	let mut state = state();
	let id = state
		.config
		.travel
		.add_place("Cafe", "1 Main St", "mapbox-cafe", 1.0, 2.0);

	let _ = update(&mut state, Action::OpenPicker(PickTarget::Home));
	let _ = update(&mut state, Action::Recents);
	assert!(state.travel.picker.as_ref().unwrap().recents);

	let _ = update(&mut state, Action::Favorite(id));
	assert!(state.config.travel.place(id).unwrap().favorite);
	let _ = update(&mut state, Action::Favorite(id));
	assert!(!state.config.travel.place(id).unwrap().favorite);

	let _ = update(&mut state, Action::ChooseSaved(id));
	assert!(state.travel.picker.is_none());
	assert_eq!(state.config.travel.home, Some(id));
	assert_eq!(state.travel.serial, 0, "Mapbox was never asked");
}

#[test]
fn renaming_a_place_keeps_what_mapbox_needs() {
	let mut state = state();
	let id = state
		.config
		.travel
		.add_place("Starbucks", "1 Main St", "g-sbux", 1.0, 2.0);

	let _ = update(&mut state, Action::Rename(id));
	let _ = update(&mut state, Action::RenameText("   ".into()));
	let _ = update(&mut state, Action::SaveRename);
	assert!(state.travel.rename.is_some(), "a blank title is refused");
	assert_eq!(state.config.travel.place(id).unwrap().name, "Starbucks");

	let _ = update(&mut state, Action::RenameText(" Study spot ".into()));
	let _ = update(&mut state, Action::SaveRename);

	assert!(state.travel.rename.is_none());
	let place = state.config.travel.place(id).unwrap();
	assert_eq!(place.name, "Study spot");
	assert_eq!(place.address, "1 Main St");
	assert_eq!(place.place_id, "g-sbux");
	assert_eq!((place.lat, place.lng), (1.0, 2.0));
}

#[test]
fn the_menu_toggle_is_saved_and_restored_at_startup() {
	let mut state = state();
	assert!(!state.travel.show, "travel starts off");

	let _ = update(&mut state, Action::Toggle);
	assert!(state.travel.show);
	assert!(
		state.config.travel.show,
		"the switch is kept in the config file"
	);

	let _ = update(&mut state, Action::Toggle);
	assert!(!state.travel.show);
	assert!(!state.config.travel.show);

	// A fresh state comes up the way the config was left.
	state.config.travel.show = true;
	let restored = State::new(state.config.clone(), crate::theme::Catalog::built_in());
	assert!(restored.travel.show);
}

#[test]
fn a_finished_trip_is_kept_and_a_failed_one_is_tried_again_later() {
	let mut state = state();
	let key = RouteKey {
		from: 1,
		to: 2,
		mode: TravelMode::Walk,
	};
	let leg = Leg { from: 1, to: 2 };

	let _ = update(&mut state, Action::Routed(key, Err("Quota".into())));
	assert_eq!(summary(&state, leg), Summary::Failed("Quota".into()));

	let _ = update(&mut state, Action::Toggle);
	assert!(state.travel.show);
	assert_ne!(summary(&state, leg), Summary::Failed("Quota".into()));

	let route = Route {
		seconds: 300,
		meters: 400,
	};
	let _ = update(&mut state, Action::Routed(key, Ok(route)));
	assert_eq!(summary(&state, leg), Summary::Ready(route));
	assert_eq!(short_label(&state, leg), "5 min walk");

	// Publish the freshly computed route before changing display settings.
	let _ = reconcile(&mut state);
	let cached = state.config.travel.routes.clone();
	let _ = crate::app::update(
		&mut state,
		crate::app::Message::Settings(crate::app::SettingsMessage::DistanceUnitSelected(
			crate::config::DistanceUnit::Miles,
		)),
	);
	assert_eq!(short_label(&state, leg), "5 min walk");
	assert_eq!(summary(&state, leg), Summary::Ready(route));
	assert_eq!(state.config.travel.routes, cached);

	// Another method is another trip.
	state.config.travel.set_mode(1, 2, TravelMode::Car);
	assert_ne!(summary(&state, leg), Summary::Ready(route));
}

#[test]
fn worked_out_trips_are_published_to_the_config_once() {
	let mut state = state();
	let key = RouteKey {
		from: 1,
		to: 2,
		mode: TravelMode::Car,
	};
	state.travel.routes.insert(
		key,
		RouteState::Ready(Route {
			seconds: 600,
			meters: 5000,
		}),
	);
	state
		.travel
		.routes
		.insert(RouteKey { to: 3, ..key }, RouteState::Failed("no".into()));

	let _ = reconcile(&mut state);
	assert_eq!(
		state.config.travel.routes,
		[SavedRoute {
			from: 1,
			to: 2,
			mode: TravelMode::Car,
			seconds: 600,
			meters: 5000,
		}]
	);

	let _ = reconcile(&mut state);
	assert_eq!(state.config.travel.routes.len(), 1);
}

#[test]
fn a_trip_recalculated_on_another_device_is_not_put_back() {
	let mut state = state();
	let key = RouteKey {
		from: 1,
		to: 2,
		mode: TravelMode::Car,
	};
	let saved = |seconds| SavedRoute {
		from: 1,
		to: 2,
		mode: TravelMode::Car,
		seconds,
		meters: 5000,
	};
	state.travel.routes.insert(
		key,
		RouteState::Ready(Route {
			seconds: 600,
			meters: 5000,
		}),
	);
	let _ = reconcile(&mut state);
	let before = state.config.travel.routes.clone();
	assert_eq!(before, [saved(600)]);

	state.config.travel.routes = vec![saved(900)];
	adopt_routes(&mut state, &before);
	let _ = reconcile(&mut state);

	assert_eq!(state.config.travel.routes, [saved(900)]);
}

#[test]
fn worked_out_trips_are_kept_in_the_config_and_come_back_after_a_restart() {
	let mut state = state();
	let key = RouteKey {
		from: 1,
		to: 2,
		mode: TravelMode::Bike,
	};
	let route = Route {
		seconds: 90,
		meters: 300,
	};
	let _ = update(&mut state, Action::Routed(key, Ok(route)));
	let saved = state.config.travel.routes.clone();
	assert_eq!(
		saved,
		[SavedRoute {
			from: 1,
			to: 2,
			mode: TravelMode::Bike,
			seconds: 90,
			meters: 300,
		}]
	);

	let mut travel = Workspace::default();
	travel.seed(&saved);
	assert_eq!(travel.state(key), Some(&RouteState::Ready(route)));
}

#[test]
fn the_maps_link_names_both_places_and_the_method() {
	let mut travel = TravelSettings::default();
	let a = travel.add_place("A", "", "m-a", 1.5, 2.5);
	let b = travel.add_place("B", "", "m-b", 3.5, 4.5);
	travel.set_mode(a, b, TravelMode::Car);

	let url = maps_url(&travel, Leg { from: a, to: b }).unwrap();
	assert_eq!(
		url,
		"https://www.openstreetmap.org/directions?engine=fossgis_osrm_car&route=1.5%2C2.5%3B3.5%2C4.5"
	);
	assert!(maps_url(&travel, Leg { from: a, to: 99 }).is_none());

	travel.map_app = MapApp::GoogleMaps;
	assert_eq!(
		maps_url(&travel, Leg { from: a, to: b }).unwrap(),
		"https://www.google.com/maps/dir/?api=1&origin=1.5%2C2.5&destination=3.5%2C4.5&travelmode=driving"
	);
	travel.set_mode(a, b, TravelMode::Bike);
	assert!(
		maps_url(&travel, Leg { from: a, to: b })
			.unwrap()
			.ends_with("travelmode=bicycling")
	);
}

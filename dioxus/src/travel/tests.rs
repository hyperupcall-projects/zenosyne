use super::*;
use chrono::{Local, TimeZone};
use zenosyne_core::calendar::{Details, Event};

const HOME: u64 = 1;
const OFFICE: u64 = 2;
const CAFE: u64 = 3;

fn place(id: u64, name: &str, address: &str) -> Place {
	Place {
		id,
		name: name.to_owned(),
		address: address.to_owned(),
		place_id: format!("mapbox-{id}"),
		lat: id as f64,
		lng: id as f64 + 0.5,
		favorite: false,
	}
}

fn config() -> Config {
	let mut config = Config::default();
	config.travel.api_key = "pk.test".into();
	config.travel.home = Some(HOME);
	config.travel.places = vec![
		place(HOME, "Home", "12 Elm St"),
		place(OFFICE, "Office", "500 Market St"),
		place(CAFE, "Cafe", "Cafe"),
	];
	config
}

fn view() -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 11, 17).unwrap()
}

fn event(id: &str, day: NaiveDate, hour: u32, location: &str) -> Event {
	let at = |hour| {
		Local
			.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
			.unwrap()
	};
	Event {
		details: Details {
			location: location.to_owned(),
			..Details::default()
		},
		..Event::new(
			id.to_owned(),
			"work".to_owned(),
			id.to_owned(),
			at(hour),
			at(hour + 1),
		)
	}
}

fn snapshot(day: NaiveDate, events: Vec<Event>) -> Snapshot {
	Snapshot {
		revision: 0,
		day,
		calendars: calendar::sample_snapshot().calendars,
		events,
		fetched_at: Local::now(),
		notice: None,
	}
}

#[test]
fn the_day_in_view_is_read_from_its_snapshot_and_repeated_trips_list_once() {
	let config = config();
	let events = vec![
		event("a", view(), 9, "Office"),
		event("b", view(), 11, "Cafe"),
		event("c", view(), 13, "Office"),
		event("d", view(), 15, "Cafe"),
	];
	let found = connections(view(), Some(&snapshot(view(), events)), &config);

	let trip = |from, to| Leg { from, to };
	let expected = [trip(HOME, OFFICE), trip(OFFICE, CAFE), trip(CAFE, OFFICE)];
	assert_eq!(found.day, expected);
	assert_eq!(found.all, expected);
}

#[test]
fn a_snapshot_of_another_day_says_nothing_about_the_day_in_view() {
	let config = config();
	let other = view().succ_opt().unwrap();
	let found = connections(
		view(),
		Some(&snapshot(other, vec![event("a", other, 9, "Office")])),
		&config,
	);
	assert_eq!(found, Connections::default());
}

#[test]
fn a_question_in_progress_or_refused_speaks_over_the_saved_answer() {
	let mut travel = config().travel;
	let leg = Leg {
		from: HOME,
		to: OFFICE,
	};
	let mut asked = HashMap::new();
	travel.api_key.clear();
	// A token in the environment counts as one too.
	if travel.key().is_none() {
		assert_eq!(summary(&travel, &asked, leg), Summary::NoKey);
	}
	travel.api_key = "pk.test".into();
	assert_eq!(summary(&travel, &asked, leg), Summary::Unknown);

	let route = Route {
		seconds: 600,
		meters: 2000,
	};
	travel.set_route(SavedRoute {
		from: HOME,
		to: OFFICE,
		mode: TravelMode::Walk,
		seconds: route.seconds,
		meters: route.meters,
	});
	assert_eq!(summary(&travel, &asked, leg), Summary::Ready(route));

	let key = RouteKey::of(&travel, leg);
	asked.insert(key, Asked::Loading);
	assert_eq!(summary(&travel, &asked, leg), Summary::Loading);
	asked.insert(key, Asked::Failed("Quota".into()));
	assert_eq!(
		summary(&travel, &asked, leg),
		Summary::Failed("Quota".into())
	);

	// Another method is another trip, with no answer yet.
	travel.set_mode(HOME, OFFICE, TravelMode::Car);
	assert_eq!(summary(&travel, &asked, leg), Summary::Unknown);
}

#[test]
fn open_in_maps_follows_the_map_chosen_on_the_desktop() {
	let mut travel = config().travel;
	let leg = Leg {
		from: HOME,
		to: OFFICE,
	};
	travel.set_mode(HOME, OFFICE, TravelMode::Bike);
	assert!(
		trip_url(&travel, leg)
			.unwrap()
			.starts_with("https://www.openstreetmap.org/directions?engine=fossgis_osrm_bike")
	);

	travel.map_app = places::MapApp::GoogleMaps;
	assert!(
		trip_url(&travel, leg)
			.unwrap()
			.ends_with("travelmode=bicycling")
	);
	assert!(trip_url(&travel, Leg { from: HOME, to: 99 }).is_none());
}

#[derive(Clone, PartialEq, Props)]
struct PreviewProps {
	config: Config,
	connections: Connections,
	#[props(default)]
	first: Page,
	open: Option<Leg>,
	rename: Option<(u64, String)>,
}

#[allow(non_snake_case)]
fn Preview(props: PreviewProps) -> Element {
	let config = use_signal(|| props.config.clone());
	let sheet = Sheet {
		config,
		asked: use_signal(HashMap::new),
		open: use_signal(|| props.open),
		rename: use_signal(|| props.rename.clone()),
		error: use_signal(|| None),
	};
	let travel = config.read().travel.clone();
	let unit = config.read().appearance.distance_unit;
	let asked = HashMap::new();
	rsx! {
		TravelSheet {
			config,
			day: view(),
			connections: props.connections.clone(),
			first: props.first,
			on_close: |_| {},
		}
		for place in travel.sorted() {
			{place_row(sheet, place, travel.home == Some(place.id), (sheet.rename)().as_ref())}
		}
		if let Some(leg) = props.open {
			{trip_card(sheet, &travel, &asked, leg, unit, None)}
		}
	}
}

fn render(props: PreviewProps) -> String {
	let mut dom = VirtualDom::new_with_props(Preview, props);
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

fn trips() -> Connections {
	let trip = |from, to| Leg { from, to };
	Connections {
		day: vec![trip(HOME, OFFICE)],
		all: vec![trip(HOME, OFFICE), trip(OFFICE, CAFE)],
	}
}

/// The sheet itself, without the rows the preview adds after it.
fn sheet_on(first: Page, config: Config, connections: Connections) -> String {
	let html = render(PreviewProps {
		config,
		connections,
		first,
		open: None,
		rename: None,
	});
	match first {
		Page::Locations => html,
		Page::Connections => html
			.split("<div class=\"travel-card travel-place\"")
			.next()
			.unwrap()
			.to_owned(),
	}
}

#[test]
fn the_sheet_has_a_tab_for_places_and_one_for_connections() {
	let mut config = config();
	config.travel.set_route(SavedRoute {
		from: HOME,
		to: OFFICE,
		mode: TravelMode::Walk,
		seconds: 600,
		meters: 2000,
	});
	let locations = sheet_on(Page::Locations, config.clone(), trips());
	let connections = sheet_on(Page::Connections, config, trips());

	for html in [&locations, &connections] {
		assert!(!html.contains("class=\"modal-sub\""), "{html}");
		assert!(html.contains("</svg>Travel</h2>"), "{html}");
		assert_eq!(html.matches("role=\"tab\"").count(), 2, "{html}");
	}
	for text in ["500 Market St", "Rename"] {
		assert!(
			locations.contains(text),
			"{text} is missing from {locations}"
		);
		assert!(!connections.contains(text), "{text} is in {connections}");
	}
	for text in [
		"Day connections",
		"Tuesday, November 17",
		"All connections",
		"→ Office",
		"→ Cafe",
		"10 min · 2.0 km",
		"Walk",
		"Bike",
		"Car",
	] {
		assert!(
			connections.contains(text),
			"{text} is missing from {connections}"
		);
		assert!(!locations.contains(text), "{text} is in {locations}");
	}
}

#[test]
fn an_empty_sheet_says_how_trips_come_about() {
	let mut config = config();
	config.travel.places.clear();
	let html = sheet_on(Page::Locations, config.clone(), Connections::default());
	assert!(html.contains("No locations yet."), "{html}");
	let html = sheet_on(Page::Connections, config, Connections::default());
	for text in ["No trips this day.", "No trips yet."] {
		assert!(html.contains(text), "{text} is missing from {html}");
	}
}

#[test]
fn a_blank_title_cannot_be_saved() {
	let html = render(PreviewProps {
		config: config(),
		connections: Connections::default(),
		first: Page::Locations,
		open: None,
		rename: Some((OFFICE, "   ".into())),
	});
	assert!(html.contains("travel-rename"));
	assert!(html.contains("disabled=true") || html.contains("disabled=\"true\""));
}

#[test]
fn the_trip_card_offers_every_method_and_both_actions() {
	let html = render(PreviewProps {
		config: config(),
		connections: trips(),
		first: Page::Connections,
		open: Some(Leg {
			from: HOME,
			to: OFFICE,
		}),
		rename: None,
	});
	for text in [
		"From",
		"To",
		"Travel method",
		"Travel time",
		"Not calculated yet",
		"Recalculate",
		"Open in Maps",
	] {
		assert!(html.contains(text), "{text} is missing from {html}");
	}
}

#[test]
fn a_trip_whose_place_was_removed_is_no_longer_offered() {
	let html = render(PreviewProps {
		config: config(),
		connections: Connections {
			day: vec![Leg { from: HOME, to: 99 }],
			all: Vec::new(),
		},
		first: Page::Connections,
		open: Some(Leg { from: HOME, to: 99 }),
		rename: None,
	});
	assert!(html.contains("This trip is no longer available"));
	assert!(!html.contains("→ "));
}

#[derive(Clone, PartialEq, Props)]
struct SettingsPreviewProps {
	config: Config,
}

#[allow(non_snake_case)]
fn SettingsPreview(props: SettingsPreviewProps) -> Element {
	let config = use_signal(|| props.config.clone());
	rsx! { TravelSettings { config } }
}

fn render_settings(config: Config) -> String {
	let mut dom = VirtualDom::new_with_props(SettingsPreview, SettingsPreviewProps { config });
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

fn select<'a>(html: &'a str, id: &str) -> &'a str {
	html.split_once(&format!("id=\"{id}\""))
		.unwrap()
		.1
		.split_once("</select>")
		.unwrap()
		.0
}

#[test]
fn settings_offer_the_desktop_travel_choices_and_save_themselves() {
	let mut config = Config::default();
	config.travel.api_key = "pk.test".into();
	config.travel.default_mode = TravelMode::Bike;
	config.travel.map_app = MapApp::GoogleMaps;
	let html = render_settings(config);
	for text in [
		"Mapbox access token",
		"Usual travel method",
		"Open in Maps uses",
		"Home",
		"Search for your home address",
		"travel starts and ends at Home",
	] {
		assert!(html.contains(text), "{text} is missing from {html}");
	}
	assert!(
		!html.contains("Save travel settings"),
		"travel settings still have their own save button: {html}"
	);
	assert!(
		!html.contains("type=\"submit\""),
		"nothing is waiting on a submit: {html}"
	);
	assert!(select(&html, "travel-default-mode").contains("value=\"Bike\" selected"));
	assert!(select(&html, "travel-map-app").contains("value=\"Google Maps\" selected"));
	assert_eq!(
		select(&html, "travel-default-mode")
			.matches("<option")
			.count(),
		3
	);
	assert_eq!(
		select(&html, "travel-map-app").matches("<option").count(),
		2
	);
}

#[test]
fn settings_show_the_saved_home_and_can_change_or_clear_it() {
	let html = render_settings(config());
	assert!(html.contains("12 Elm St"), "{html}");
	assert!(html.contains(">Change</button>"), "{html}");
	assert!(html.contains(">Clear</button>"), "{html}");
	assert!(!html.contains("Search for your home address"), "{html}");
}

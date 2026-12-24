use std::sync::Arc;

use super::*;
use crate::calendar::event_color::{prepare, read};

/// A calendar's labels on Google, and every request made of it.
#[derive(Clone, Default)]
struct Google(Arc<Mutex<Fake>>);

#[derive(Default)]
struct Fake {
	labels: Vec<Value>,
	event: Value,
	refuse_labels: bool,
	/// Pages of events, for listings.
	pages: Vec<Value>,
	/// Events a PATCH is refused for, by ID.
	refuse_events: BTreeMap<String, (u16, String)>,
	/// The events labelled, with their labels.
	labelled: Vec<(String, String)>,
	requests: Vec<String>,
}

impl Google {
	fn run<T>(&self, body: impl FnOnce() -> T) -> T {
		let fake = self.0.clone();
		api::with_transport(
			Box::new(move |method, url, body| {
				let mut fake = fake.lock().unwrap();
				let on_event = url.contains("/events");
				fake.requests.push(format!(
					"{method} {}",
					if on_event { "event" } else { "calendar" }
				));
				match method {
					"GET" if url.contains("/events?") => {
						assert!(!url.contains("singleEvents=true"));
						let page = url
							.split("pageToken=")
							.nth(1)
							.map_or(0, |page| page.split('&').next().unwrap().parse().unwrap());
						let mut list = json!({"items": fake.pages[page]});
						if page + 1 < fake.pages.len() {
							list["nextPageToken"] = (page + 1).to_string().into();
						}
						Ok(list.to_string())
					}
					"PATCH" => {
						assert!(url.contains("sendUpdates=none&eventLabelVersion=1"));
						let id = url.split("/events/").nth(1).unwrap();
						let id = id.split('?').next().unwrap().to_owned();
						if let Some(refusal) = fake.refuse_events.get(&id) {
							return Err(refusal.clone());
						}
						// Nothing but the label is written.
						let body: Value = serde_json::from_str(body.unwrap()).unwrap();
						assert_eq!(body.as_object().unwrap().len(), 1);
						let label = body["eventLabelId"].as_str().unwrap().to_owned();
						for event in fake
							.pages
							.iter_mut()
							.flat_map(|page| page.as_array_mut().unwrap())
						{
							if event["id"] == id.as_str() {
								event["eventLabelId"] = label.clone().into();
							}
						}
						fake.labelled.push((id, label));
						Ok("{}".into())
					}
					"GET" if on_event => Ok(fake.event.to_string()),
					"GET" => Ok(json!({
						"summary": "Zenosyne", "etag": "v1",
						"labelProperties": {"eventLabels": fake.labels}
					})
					.to_string()),
					"PUT" if fake.refuse_labels => Err((403, "not the owner".into())),
					"PUT" => {
						let calendar: Value = serde_json::from_str(body.unwrap()).unwrap();
						assert_eq!(calendar["summary"], "Zenosyne");
						fake.labels = calendar["labelProperties"]["eventLabels"]
							.as_array()
							.unwrap()
							.clone();
						Ok("{}".into())
					}
					_ => panic!("unexpected {method} {url}"),
				}
			}),
			body,
		)
	}

	fn requests(&self) -> Vec<String> {
		std::mem::take(&mut self.0.lock().unwrap().requests)
	}

	fn color(&self, kind: ZenosyneSource) -> String {
		let mut fake = self.0.lock().unwrap();
		find(&mut fake.labels, kind).unwrap()["backgroundColor"]
			.as_str()
			.unwrap()
			.to_owned()
	}

	/// Google stores colors in lower case.
	fn recolor(&self, kind: ZenosyneSource, color: &str) {
		let mut fake = self.0.lock().unwrap();
		find(&mut fake.labels, kind).unwrap()["backgroundColor"] = color.into();
	}
}

struct Device {
	_directory: tempfile::TempDir,
	path: std::path::PathBuf,
}

impl Device {
	fn new() -> Self {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.sqlite");
		Self {
			_directory: directory,
			path,
		}
	}

	fn pick(&self, kind: ZenosyneSource, color: Option<&str>) {
		crate::settings::update(&self.path, |config: &mut Config| {
			kind.set_color(
				&mut config.calendar,
				color.map(|color| hex::parse(color).unwrap()),
			);
		})
		.unwrap();
	}

	fn picked(&self, kind: ZenosyneSource) -> Option<String> {
		let config = crate::settings::load::<Config>(&self.path, |_| {}).unwrap();
		kind.custom_color(&config.value.calendar).map(rgb)
	}

	fn sync(&self, google: &Google) -> Result<(), GoogleError> {
		google.run(|| sync_at(&self.path, "token", "app"))
	}
}

const BLOCKS: ZenosyneSource = ZenosyneSource::TimeBlocks;
const HABITS: ZenosyneSource = ZenosyneSource::Habits;

#[test]
fn recoloring_a_kind_is_one_calendar_write_and_touches_no_events() {
	let (google, device) = (Google::default(), Device::new());
	let other = json!({"id": "other", "backgroundColor": "#3f51b5", "name": "Mine"});
	google.0.lock().unwrap().labels.push(other.clone());
	device.pick(HABITS, Some("#112233"));

	device.sync(&google).unwrap();
	assert_eq!(google.requests(), ["GET calendar", "PUT calendar"]);
	assert_eq!(google.0.lock().unwrap().labels.len(), 5);
	assert_eq!(google.color(HABITS), "#112233");
	assert_eq!(
		google.color(BLOCKS),
		rgb(BLOCKS.color(&CalendarSettings::default()))
	);

	device.sync(&google).unwrap();
	assert_eq!(google.requests(), ["GET calendar"]);

	device.pick(BLOCKS, Some("#ABCDEF"));
	device.sync(&google).unwrap();
	assert_eq!(google.requests(), ["GET calendar", "PUT calendar"]);
	assert_eq!(google.color(BLOCKS), "#ABCDEF");
	assert_eq!(google.color(HABITS), "#112233");
	assert_eq!(google.0.lock().unwrap().labels[0], other);

	// Back to the built-in color.
	device.pick(BLOCKS, None);
	device.sync(&google).unwrap();
	assert_eq!(
		google.color(BLOCKS),
		rgb(BLOCKS.color(&CalendarSettings::default()))
	);
}

#[test]
fn a_label_changed_in_google_changes_the_setting() {
	let (google, device) = (Google::default(), Device::new());
	device.sync(&google).unwrap();
	google.requests();

	google.recolor(BLOCKS, "#abcdef");
	device.sync(&google).unwrap();
	assert_eq!(google.requests(), ["GET calendar"]);
	assert_eq!(device.picked(BLOCKS).as_deref(), Some("#ABCDEF"));
	assert_eq!(device.picked(HABITS), None);

	// A device that has not synced before takes Google's color too.
	let second = Device::new();
	second.sync(&google).unwrap();
	assert_eq!(second.picked(BLOCKS).as_deref(), Some("#ABCDEF"));

	// The built-in color is not stored as a choice.
	google.recolor(
		BLOCKS,
		&rgb(BLOCKS.color(&CalendarSettings::default())).to_lowercase(),
	);
	device.sync(&google).unwrap();
	assert_eq!(device.picked(BLOCKS), None);
}

#[test]
fn a_color_picked_here_wins_over_one_changed_in_google() {
	let (google, device) = (Google::default(), Device::new());
	device.sync(&google).unwrap();
	google.recolor(BLOCKS, "#111111");
	device.pick(BLOCKS, Some("#222222"));
	device.sync(&google).unwrap();
	assert_eq!(google.color(BLOCKS), "#222222");
	assert_eq!(device.picked(BLOCKS).as_deref(), Some("#222222"));
}

#[test]
fn a_refused_recolor_is_sent_again_by_the_next_sync() {
	let (google, device) = (Google::default(), Device::new());
	device.sync(&google).unwrap();
	device.pick(BLOCKS, Some("#222222"));
	google.0.lock().unwrap().refuse_labels = true;
	assert_eq!(device.sync(&google).unwrap_err().status, Some(403));
	assert_eq!(device.picked(BLOCKS).as_deref(), Some("#222222"));

	google.0.lock().unwrap().refuse_labels = false;
	device.sync(&google).unwrap();
	assert_eq!(google.color(BLOCKS), "#222222");
}

#[test]
fn a_kind_label_is_not_read_as_a_color_picked_for_the_event() {
	let google = Google::default();
	let mut value = json!({"items": [
		{"id": "block", "eventLabelId": label_id(BLOCKS), "colorId": "5"}
	]});
	let url = format!("{}/app/events", api::EVENTS);
	google.run(|| read(&url, "token", &mut value).unwrap());
	assert!(value["items"][0].get("colorId").is_none());
	// The settings have its color, so the calendar is not asked for it.
	assert!(google.requests().is_empty());
}

/// The labelled calendar is kept in the process's own (disposable) database,
/// so everything that writes blocks to one is in this test.
#[test]
fn blocks_are_written_with_the_label_of_their_kind() {
	let calendar = "labelled@group.calendar.google.com";
	let google = Google::default();
	google.run(|| sync("token", calendar).unwrap());
	google.requests();
	let events = format!("{}/events", calendar_url(calendar));
	let event = format!("{events}/one?sendUpdates=none");
	let write = |method: &str, url: &str, body: Value| {
		google.run(|| prepare(method, url, "token", &body).unwrap())
	};
	let start = json!({"dateTime": "2030-01-07T10:00:00Z"});
	let kind = |name: &str| json!({"private": {"ttKind": name}});

	for (body, expected) in [
		(json!({"start": start}), BLOCKS),
		(json!({"start": start, "colorId": ""}), BLOCKS),
		(
			json!({"start": start, "extendedProperties": kind("habit")}),
			HABITS,
		),
		// A task is one whether or not it has a time.
		(
			json!({"start": {"date": "2030-01-07"}, "extendedProperties": kind("task")}),
			ZenosyneSource::Tasks,
		),
		(
			json!({"start": start, "colorId": null, "extendedProperties": kind("sleep")}),
			ZenosyneSource::Sleep,
		),
	] {
		let (url, body) = write("POST", &events, body);
		assert!(url.ends_with("?eventLabelVersion=1"));
		assert_eq!(body["eventLabelId"], label_id(expected));
		assert!(body.get("colorId").is_none());
	}

	// An ordinary all-day event, and any event on another calendar, has none.
	let (url, body) = write("POST", &events, json!({"start": {"date": "2030-01-07"}}));
	assert_eq!(url, events);
	assert!(body.get("eventLabelId").is_none());
	google.requests();
	let elsewhere = format!("{}/work/events", api::EVENTS);
	let (_, body) = write("POST", &elsewhere, json!({"start": start}));
	assert!(body.get("eventLabelId").is_none());
	assert!(google.requests().is_empty());

	// A color of its own, even the kind's, must not follow the kind.
	let same = google.color(BLOCKS);
	let (_, body) = write("POST", &events, json!({"start": start, "colorId": same}));
	let own = body["eventLabelId"].as_str().unwrap();
	assert!(!is_kind_label(own));

	// Other edits leave the label alone, and a reset puts the kind's back.
	google.requests();
	let (url, body) = write("PATCH", &event, json!({"summary": "x"}));
	assert_eq!((url, body), (event.clone(), json!({"summary": "x"})));
	assert!(google.requests().is_empty());
	google.0.lock().unwrap().event = json!({"start": start, "extendedProperties": kind("habit")});
	let (_, body) = write("PATCH", &event, json!({"colorId": ""}));
	assert_eq!(body["eventLabelId"], label_id(HABITS));
	assert_eq!(google.requests(), ["GET event", "GET calendar"]);

	// Deleted in Google, the label is added back before it is used.
	google.0.lock().unwrap().labels.clear();
	let (_, body) = write("POST", &events, json!({"start": start}));
	assert_eq!(body["eventLabelId"], label_id(BLOCKS));
	assert_eq!(google.color(BLOCKS), same);

	// Without it, the block is still saved.
	{
		let mut fake = google.0.lock().unwrap();
		fake.labels.clear();
		fake.refuse_labels = true;
	}
	let (url, body) = write("POST", &events, json!({"start": start}));
	assert_eq!(url, events);
	assert_eq!(body, json!({"start": start}));
}

/// A device whose calendar has old blocks, and those blocks.
fn with_existing_blocks() -> (Google, Device) {
	let (google, device) = (Google::default(), Device::new());
	device.sync(&google).unwrap();
	let start = json!({"dateTime": "2020-01-07T10:00:00Z"});
	google.0.lock().unwrap().pages = vec![
		json!([
			{"id": "block", "etag": "1", "start": start},
			{"id": "series", "start": start, "recurrence": ["RRULE:FREQ=DAILY"],
				"extendedProperties": {"private": {"ttKind": "habit"}}},
			{"id": "colored", "start": start, "eventLabelId": "mine"},
			{"id": "palette", "start": start, "colorId": "5"},
			{"id": "gone", "start": start, "status": "cancelled"},
			{"id": "allday", "start": {"date": "2020-01-07"}},
		]),
		json!([{"id": "later", "start": start}]),
	];
	(google, device)
}

fn label_blocks(google: &Google, device: &Device) -> Result<usize, GoogleError> {
	google.run(|| label_existing_at(&device.path, "token", "app"))
}

fn labelled(google: &Google) -> Vec<(String, String)> {
	std::mem::take(&mut google.0.lock().unwrap().labelled)
}

fn finished(device: &Device) -> bool {
	Agreed::read(&device.path)
		.unwrap()
		.unwrap()
		.labelled_existing
}

fn with_label(id: &str, kind: ZenosyneSource) -> (String, String) {
	(id.to_owned(), label_id(kind).to_owned())
}

#[test]
fn existing_blocks_are_labelled_once_and_those_with_a_color_are_left_alone() {
	let (google, device) = with_existing_blocks();
	let tokens = || {
		let mut db = task_db::Database::open(&device.path).unwrap();
		let tokens: Vec<String> = db
			.connection()
			.prepare("SELECT calendar_id FROM google_sync_calendars")
			.unwrap()
			.query_map([], |row| row.get(0))
			.unwrap()
			.map(Result::unwrap)
			.collect();
		tokens
	};
	task_db::Database::open(&device.path)
		.unwrap()
		.connection()
		.execute(
			"INSERT INTO google_sync_calendars (calendar_id,sync_token) VALUES ('app','a'),('work','b')",
			[],
		)
		.unwrap();

	assert!(!finished(&device));
	assert_eq!(label_blocks(&google, &device).unwrap(), 3);
	assert_eq!(
		labelled(&google),
		[
			with_label("block", BLOCKS),
			with_label("series", HABITS),
			with_label("later", BLOCKS)
		]
	);
	assert!(finished(&device));
	// Only this calendar is listed in full again.
	assert_eq!(tokens(), ["work"]);

	// A color sync keeps the mark, and another device finds nothing to do.
	device.pick(BLOCKS, Some("#222222"));
	device.sync(&google).unwrap();
	assert!(finished(&device));
	let second = Device::new();
	second.sync(&google).unwrap();
	assert_eq!(label_blocks(&google, &second).unwrap(), 0);
	assert!(finished(&second));
}

#[test]
fn labelling_existing_blocks_takes_up_where_it_was_cut_short() {
	let (google, device) = with_existing_blocks();
	for (status, detail) in [
		(429, "Slow down"),
		(503, "Unavailable"),
		(401, "Invalid Credentials"),
		(412, "Precondition Failed"),
		(400, "Invalid event label id"),
	] {
		google
			.0
			.lock()
			.unwrap()
			.refuse_events
			.insert("later".into(), (status, detail.into()));
		assert!(label_blocks(&google, &device).is_err(), "{status}");
		assert!(!finished(&device), "{status}");
	}
	labelled(&google);
	google.0.lock().unwrap().refuse_events.clear();
	assert_eq!(label_blocks(&google, &device).unwrap(), 1);
	assert_eq!(labelled(&google), [with_label("later", BLOCKS)]);
	assert!(finished(&device));
}

#[test]
fn a_block_that_cannot_be_labelled_does_not_hold_up_the_rest() {
	let (google, device) = with_existing_blocks();
	google
		.0
		.lock()
		.unwrap()
		.refuse_events
		.insert("block".into(), (404, "Not Found".into()));
	assert_eq!(label_blocks(&google, &device).unwrap(), 2);
	assert!(finished(&device));
}

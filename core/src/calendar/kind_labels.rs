//! One Google Calendar label per kind of block on the Zenosyne calendar.
//!
//! An event refers to its label and has no color of its own, so recoloring a
//! kind is a single write to the calendar however many blocks there are. The
//! label IDs are fixed, so every device means the same label by them.
//!
//! The color also lives in the settings, and either side can change it. The
//! color both last agreed on tells which one did. Google does not report a
//! changed label in an event sync, so [`sync`] reads the labels itself.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iced_core::Color;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::google::{GoogleError, Kind};
use super::sources::ZenosyneSource;
use super::{api, event_color, scheduled};
use crate::config::{CalendarSettings, Config};
use crate::hex::{self, HexColor};
use crate::task_db::{self, keys};

/// Never change these: events on Google refer to them.
const fn label_id(kind: ZenosyneSource) -> &'static str {
	match kind {
		ZenosyneSource::Tasks => "6ff3f144-1067-4585-958f-17e14a840cb2",
		ZenosyneSource::TimeBlocks => "632d2f96-59c4-4a55-a721-459002ab0f6c",
		ZenosyneSource::Habits => "298b43bd-363a-4655-80a8-9053f7b0fe01",
		ZenosyneSource::Sleep => "2096850c-e923-4f65-b34a-b86fa8597e87",
	}
}

const fn label_name(kind: ZenosyneSource) -> &'static str {
	match kind {
		ZenosyneSource::Tasks => "Task",
		ZenosyneSource::TimeBlocks => "Time Block",
		ZenosyneSource::Habits => "Habit",
		ZenosyneSource::Sleep => "Sleep",
	}
}

/// Whether `id` is a kind's label rather than a color picked for one event.
pub(super) fn is_kind_label(id: &str) -> bool {
	ZenosyneSource::ALL
		.into_iter()
		.any(|kind| label_id(kind) == id)
}

/// The calendar that has the labels, and the colors that the settings and
/// Google last agreed on, by [`ZenosyneSource::id`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Agreed {
	calendar: String,
	#[serde(default)]
	colors: BTreeMap<String, String>,
	/// Whether the blocks made before there were labels have them: see
	/// [`label_existing`].
	#[serde(default)]
	labelled_existing: bool,
}

/// Held while [`Agreed`] is read, changed and written.
static SYNC: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
	SYNC.lock().unwrap_or_else(|error| error.into_inner())
}

impl Agreed {
	fn read(path: &Path) -> Result<Option<Self>, String> {
		task_db::read_document(path, keys::KIND_LABELS).map_err(|error| error.to_string())
	}

	/// The agreed color, or the built-in one before there has been any, so
	/// that a color chosen on either side counts as a change from it.
	fn color(&self, kind: ZenosyneSource) -> String {
		self.colors
			.get(kind.id())
			.cloned()
			.unwrap_or_else(|| rgb(kind.color(&CalendarSettings::default())))
	}
}

fn rgb(color: Color) -> String {
	HexColor(Color { a: 1.0, ..color }).to_string()
}

fn calendar_url(calendar: &str) -> String {
	format!("{}/{}", api::EVENTS, urlencoding::encode(calendar))
}

fn agreed_for(url: &str) -> Option<Agreed> {
	let path = task_db::path()?;
	match Agreed::read(&path) {
		Ok(agreed) => agreed.filter(|agreed| calendar_url(&agreed.calendar) == url),
		Err(error) => {
			log::warn!("could not read the block color labels: {error}");
			None
		}
	}
}

/// Whether the calendar at `url` has the kind labels.
pub(super) fn used_by(url: &str) -> bool {
	agreed_for(url).is_some()
}

/// The kind of an event on the Zenosyne calendar, from its JSON. An all-day
/// event that is not one of the app's own is an ordinary event.
fn kind_of(event: &Value) -> Option<ZenosyneSource> {
	match event["extendedProperties"]["private"]["ttKind"].as_str() {
		Some("task") => Some(ZenosyneSource::Tasks),
		Some("habit") => Some(ZenosyneSource::Habits),
		Some("sleep") => Some(ZenosyneSource::Sleep),
		Some(_) => None,
		None => event["start"]["dateTime"]
			.is_string()
			.then_some(ZenosyneSource::TimeBlocks),
	}
}

/// The label for `event`'s kind on the calendar at `url`, added again if it was
/// deleted in Google: Google refuses an event whose label does not exist.
///
/// `None` when it has no kind label, or the label can't be had. A block is
/// worth saving without its color, so that is logged rather than returned.
pub(super) fn label_for(url: &str, token: &str, event: &Value) -> Option<&'static str> {
	let agreed = agreed_for(url)?;
	let kind = kind_of(event)?;
	let result = event_color::edit_labels(url, token, |labels| {
		if find(labels, kind).is_none() {
			labels.push(label(kind, &agreed.color(kind)));
		}
		Ok(())
	});
	match result {
		Ok(()) => Some(label_id(kind)),
		Err(error) => {
			log::warn!("could not label a block by its kind: {error}");
			None
		}
	}
}

fn label(kind: ZenosyneSource, color: &str) -> Value {
	json!({"id": label_id(kind), "name": label_name(kind), "backgroundColor": color})
}

fn find(labels: &mut [Value], kind: ZenosyneSource) -> Option<&mut Value> {
	labels
		.iter_mut()
		.find(|label| label["id"].as_str() == Some(label_id(kind)))
}

/// Brings the kinds' colors in the saved settings and on Google in step.
/// Blocking.
pub fn sync(token: &str, calendar: &str) -> Result<(), GoogleError> {
	let path = task_db::path().ok_or("Cannot locate the local database")?;
	sync_at(&path, token, calendar)
}

/// [`sync`] for the account and calendar in `settings`, after a color was
/// changed and saved. Without a calendar there is nothing to color yet.
pub fn sync_saved(settings: &CalendarSettings) -> Result<(), GoogleError> {
	let Some(calendar) = &settings.app_calendar else {
		return Ok(());
	};
	let token = super::GoogleClient::from_settings(settings).access_token()?;
	sync(&token, calendar)
}

fn sync_at(path: &Path, token: &str, calendar: &str) -> Result<(), GoogleError> {
	// The settings are read under the lock, so a sync that started before a
	// color was picked cannot put the old one back.
	let _guard = lock();

	let settings = crate::settings::load::<Config>(path, |_| {})
		.map_err(|error| error.to_string())?
		.value
		.calendar;
	let stored = Agreed::read(path)?;
	let before = stored
		.clone()
		.filter(|agreed| agreed.calendar == calendar)
		.unwrap_or_default();
	let mut after = Agreed {
		calendar: calendar.to_owned(),
		colors: BTreeMap::new(),
		labelled_existing: before.labelled_existing,
	};
	let mut from_google = Vec::new();

	event_color::edit_labels(&calendar_url(calendar), token, |labels| {
		for kind in ZenosyneSource::ALL {
			let ours = rgb(kind.color(&settings));
			let agreed = match find(labels, kind) {
				None => {
					labels.push(label(kind, &ours));
					ours
				}
				Some(label) => {
					let theirs = label["backgroundColor"]
						.as_str()
						.and_then(|color| hex::parse(color).ok());
					match theirs {
						Some(theirs) if rgb(theirs) == ours => ours,
						// Only Google's changed. When both did, ours wins.
						Some(theirs) if ours == before.color(kind) => {
							from_google.push((kind, ours, theirs));
							rgb(theirs)
						}
						_ => {
							label["backgroundColor"] = ours.clone().into();
							ours
						}
					}
				}
			};
			after.colors.insert(kind.id().to_owned(), agreed);
		}
		Ok(())
	})?;

	if !from_google.is_empty() {
		crate::settings::update(path, |config: &mut Config| {
			for (kind, ours, theirs) in from_google {
				// One picked here meanwhile is sent by its own sync.
				if rgb(kind.color(&config.calendar)) == ours {
					let built_in = kind.color(&CalendarSettings::default());
					let custom = (rgb(theirs) != rgb(built_in)).then_some(theirs);
					kind.set_color(&mut config.calendar, custom);
				}
			}
		})
		.map_err(|error| error.to_string())?;
	}
	if stored.as_ref() != Some(&after) {
		task_db::write_document(path, keys::KIND_LABELS, &after)
			.map_err(|error| error.to_string())?;
	}
	Ok(())
}

/// Gives the blocks made before there were labels the label of their kind, on
/// a thread of its own: there may be years of them. Does so once; a pass that
/// is cut short is taken up again after a later sync, by which time the blocks
/// it reached have labels and are left alone.
pub fn label_existing(token: &str, calendar: &str) {
	/// Between passes, so that a refusal is not met again at every sync.
	const PAUSE: Duration = Duration::from_secs(5 * 60);
	static LAST: Mutex<Option<Instant>> = Mutex::new(None);

	if agreed_for(&calendar_url(calendar)).is_none_or(|agreed| agreed.labelled_existing) {
		return;
	}
	let (token, calendar) = (token.to_owned(), calendar.to_owned());
	let spawned = std::thread::Builder::new()
		.name("zenosyne-block-labels".into())
		.spawn(move || {
			// Held throughout, so there is one pass at a time.
			let Ok(mut last) = LAST.try_lock() else {
				return;
			};
			if last.is_some_and(|last| last.elapsed() < PAUSE) {
				return;
			}
			let result = task_db::path()
				.ok_or_else(|| "Cannot locate the local database".into())
				.and_then(|path| label_existing_at(&path, &token, &calendar));
			match result {
				Ok(count) => log::info!("labelled {count} existing block(s) by kind"),
				Err(error) => log::warn!("could not label every existing block yet: {error}"),
			}
			*last = Some(Instant::now());
		});
	if let Err(error) = spawned {
		log::warn!("could not start labelling existing blocks: {error}");
	}
}

/// The number of events labelled. An error means some are left.
fn label_existing_at(path: &Path, token: &str, calendar: &str) -> Result<usize, GoogleError> {
	let events = format!("{}/events", calendar_url(calendar));
	let (mut labelled, mut changed) = (0, 0);
	for (event, kind) in unlabelled(&events, token)? {
		let Some(id) = event["id"].as_str() else {
			continue;
		};
		let url = format!("{events}/{}?sendUpdates=none", urlencoding::encode(id));
		match event_color::set_label(&url, token, event["etag"].as_str(), label_id(kind)) {
			Ok(()) => labelled += 1,
			// Edited since it was listed, perhaps to give it a color.
			Err(error) if error.status == Some(412) => changed += 1,
			// The label was deleted: the next sync adds it back.
			Err(error) if error.detail.to_lowercase().contains("label") => return Err(error),
			// One event's own trouble, such as having been deleted, must not
			// keep the rest from ever being finished.
			Err(error)
				if matches!(error.kind, Kind::Http | Kind::NotFound) && !error.is_transient() =>
			{
				log::warn!("could not label a block by its kind: {error}");
			}
			Err(error) => return Err(error),
		}
	}
	if changed > 0 {
		return Err(format!("{changed} changed meanwhile").into());
	}
	// An older version kept the color of a label another device had set as if
	// it were picked for the event. Google won't list those as changed.
	api::incremental::relist(path, calendar)?;

	let _guard = lock();
	if let Some(mut agreed) = Agreed::read(path)?.filter(|agreed| agreed.calendar == calendar) {
		agreed.labelled_existing = true;
		task_db::write_document(path, keys::KIND_LABELS, &agreed)
			.map_err(|error| error.to_string())?;
	}
	Ok(labelled)
}

/// The blocks without a label or a color, whole series as one. Listed in full
/// first, as labelling them while listing could upset the paging.
fn unlabelled(events: &str, token: &str) -> Result<Vec<(Value, ZenosyneSource)>, GoogleError> {
	let mut found = Vec::new();
	let mut page = String::new();
	loop {
		let url = format!("{events}?singleEvents=false&maxResults=2500{page}");
		let mut list = scheduled::request("GET", &url, token, None)?;
		if let Some(items) = list["items"].as_array_mut() {
			let plain = |event: &Value| {
				event["status"].as_str() != Some("cancelled")
					&& ["eventLabelId", "colorId"]
						.iter()
						.all(|key| event[key].as_str().is_none_or(str::is_empty))
			};
			found.extend(
				items
					.drain(..)
					.filter(plain)
					.filter_map(|event| kind_of(&event).map(|kind| (event, kind))),
			);
		}
		match list["nextPageToken"].as_str() {
			Some(next) => page = format!("&pageToken={}", urlencoding::encode(next)),
			None => return Ok(found),
		}
	}
}

#[cfg(test)]
mod tests;

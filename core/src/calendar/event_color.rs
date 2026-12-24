//! Translate custom RGB choices into native Google Calendar labels.
use super::{api, colors, google::GoogleError, kind_labels, scheduled};
use serde_json::{Value, json};

/// Prepare a Calendar write. A private RGB value preserves the exact choice
/// when reading with the legacy palette API used elsewhere by the app.
///
/// An event with no color of its own gets the label of its kind, when it is a
/// block on the Zenosyne calendar: see [`kind_labels`].
pub(crate) fn prepare(
	method: &str,
	url: &str,
	token: &str,
	body: &Value,
) -> Result<(String, Value), GoogleError> {
	let mut body = body.clone();
	if !url.starts_with(api::EVENTS) || !url.contains("/events") {
		return Ok((url.to_owned(), body));
	}
	let patching = method == "PATCH";
	let choice = match body.get("colorId") {
		Some(Value::String(choice)) => colors::selection(choice)?,
		Some(_) => None,
		None if patching => return Ok((url.to_owned(), body)),
		None => None,
	};
	let calendar_url = url.split("/events").next().ok_or("Missing calendar URL")?;
	let rgb = choice.as_deref().filter(|choice| choice.starts_with('#'));
	let label = match (&choice, rgb) {
		(_, Some(rgb)) => Some(ensure_label(calendar_url, token, rgb)?),
		(Some(_), None) => None,
		(None, None) => match kind_label(patching, calendar_url, url, token, &body) {
			Some(label) => Some(label.to_owned()),
			// Only an empty label takes a custom color off an event. Google
			// keeps the label when `colorId` is null.
			None => patching.then(String::new),
		},
	};

	let fields = body.as_object_mut().ok_or("Invalid calendar event")?;
	fields.remove("colorId");
	// One copied from another event may not exist on this calendar.
	fields.remove("eventLabelId");
	if let Some(rgb) = rgb {
		body["extendedProperties"]["private"]["ttColor"] = rgb.into();
	} else if patching {
		// A null property removes the old value in a PATCH. An insert
		// requires string values for any private properties it includes.
		body["extendedProperties"]["private"]["ttColor"] = Value::Null;
	} else if let Some(private) = body
		.pointer_mut("/extendedProperties/private")
		.and_then(Value::as_object_mut)
	{
		private.remove("ttColor");
	}
	if let Some(label) = label {
		body["eventLabelId"] = label.into();
		return Ok((with_labels(url), body));
	}
	// Legacy palette writes are handled by Google's compatibility mapping.
	if let Some(id) = choice {
		body["colorId"] = id.into();
	}
	Ok((url.to_owned(), body))
}

fn with_labels(url: &str) -> String {
	let separator = if url.contains('?') { '&' } else { '?' };
	format!("{url}{separator}eventLabelVersion=1")
}

/// The label of the kind of block being written, if it is one. A PATCH may
/// not say what the event is, so then Google is asked.
fn kind_label(
	patching: bool,
	calendar_url: &str,
	url: &str,
	token: &str,
	body: &Value,
) -> Option<&'static str> {
	if !kind_labels::used_by(calendar_url) {
		return None;
	}
	if !patching || body["extendedProperties"]["private"]["ttKind"].is_string() {
		return kind_labels::label_for(calendar_url, token, body);
	}
	let event_url = url.split('?').next()?;
	let mut event = scheduled::request("GET", event_url, token, None)
		.inspect_err(|error| log::warn!("could not read a block's kind: {}", error.message))
		.ok()?;
	if let Some(start) = body.get("start") {
		event["start"] = start.clone();
	}
	kind_labels::label_for(calendar_url, token, &event)
}

fn ensure_label(url: &str, token: &str, rgb: &str) -> Result<String, GoogleError> {
	edit_labels(url, token, |labels| {
		// A kind's label changes color with its kind, so an event that only
		// happens to match it now gets a label of its own.
		if let Some(id) = labels
			.iter()
			.filter(|label| {
				label["backgroundColor"]
					.as_str()
					.is_some_and(|color| color.eq_ignore_ascii_case(rgb))
			})
			.filter_map(|label| label["id"].as_str())
			.find(|id| !kind_labels::is_kind_label(id))
		{
			return Ok(id.to_owned());
		}
		let id = new_id()?;
		labels.push(json!({"id": id, "backgroundColor": rgb}));
		Ok(id)
	})
}

fn new_id() -> Result<String, String> {
	let mut bytes = [0u8; 16];
	getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
	bytes[6] = (bytes[6] & 0x0f) | 0x40;
	bytes[8] = (bytes[8] & 0x3f) | 0x80;
	let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
	Ok(format!(
		"{}-{}-{}-{}-{}",
		&hex[..8],
		&hex[8..12],
		&hex[12..16],
		&hex[16..20],
		&hex[20..]
	))
}

/// Lets `change` edit the labels of the calendar at `url`, writing them back
/// only if it did.
pub(super) fn edit_labels<T>(
	url: &str,
	token: &str,
	change: impl FnOnce(&mut Vec<Value>) -> Result<T, String>,
) -> Result<T, GoogleError> {
	// Serialize read/modify/write in this process and use ETag preconditions
	// so another client cannot have its labels silently overwritten.
	static LABELS: std::sync::Mutex<()> = std::sync::Mutex::new(());
	let _guard = LABELS.lock().unwrap_or_else(|e| e.into_inner());
	let mut calendar = scheduled::request("GET", url, token, None).map_err(GoogleError::from)?;
	let before = calendar["labelProperties"]["eventLabels"]
		.as_array()
		.cloned()
		.unwrap_or_default();
	let mut labels = before.clone();
	let result = change(&mut labels)?;
	if labels == before {
		return Ok(result);
	}
	if labels.len() > before.len() && labels.len() > 200 {
		return Err(
			"This Google calendar has reached its limit of 200 color labels"
				.to_owned()
				.into(),
		);
	}
	calendar["labelProperties"]["eventLabels"] = labels.into();
	#[cfg(test)]
	if let Some(answer) = api::faked("PUT", url, Some(&calendar.to_string())) {
		answer.map_err(|(status, detail)| {
			GoogleError::from_status("Save Google calendar colors", status, detail)
		})?;
		return Ok(result);
	}

	let mut request = api::agent()
		.put(url)
		.header("Authorization", &format!("Bearer {token}"));
	if let Some(etag) = calendar["etag"].as_str() {
		request = request.header("If-Match", etag);
	}
	let diagnostic = super::google::Request::new(
		"Save Google calendar colors (calendar owner access required)",
		"PUT",
		url,
		token,
	)
	.with_body(&calendar);
	diagnostic.send(request.send_json(&calendar))?;
	Ok(result)
}

/// Sets the label of the event at `url`, and nothing else about it, unless it
/// has changed since it had this `etag`.
pub(super) fn set_label(
	url: &str,
	token: &str,
	etag: Option<&str>,
	label: &str,
) -> Result<(), GoogleError> {
	let url = with_labels(url);
	let body = json!({"eventLabelId": label});
	#[cfg(test)]
	if let Some(answer) = api::faked("PATCH", &url, Some(&body.to_string())) {
		return answer.map(|_| ()).map_err(|(status, detail)| {
			GoogleError::from_status("Google Calendar", status, detail)
		});
	}
	let mut request = api::agent()
		.patch(&url)
		.header("Authorization", &format!("Bearer {token}"));
	if let Some(etag) = etag {
		request = request.header("If-Match", etag);
	}
	super::google::Request::new("Google Calendar", "PATCH", &url, token)
		.with_body(&body)
		.send(request.send_json(&body))
		.map(|_| ())
}

pub(crate) fn read_url(url: &str) -> String {
	if url.starts_with(api::EVENTS)
		&& url.contains("/events")
		&& !url.contains("eventLabelVersion=")
	{
		with_labels(url)
	} else {
		url.to_owned()
	}
}

/// Resolve native Google labels on each fetch, including changes made in Google.
pub(crate) fn read(url: &str, token: &str, value: &mut Value) -> Result<(), GoogleError> {
	if !url.starts_with(api::EVENTS) || !url.contains("/events") {
		return Ok(());
	}
	let items: Vec<&Value> = match value.get("items").and_then(Value::as_array) {
		Some(items) => items.iter().collect(),
		None => vec![value],
	};

	// A kind's label is not a color picked for the event: the settings have it.
	let has_labels = items.iter().any(|item| {
		item["eventLabelId"]
			.as_str()
			.is_some_and(|id| !id.is_empty() && !kind_labels::is_kind_label(id))
	});
	let calendar = if has_labels {
		let calendar_url = url.split("/events").next().ok_or("Missing calendar URL")?;
		scheduled::request("GET", calendar_url, token, None).map_err(GoogleError::from)?
	} else {
		Value::Null
	};

	let labels = calendar["labelProperties"]["eventLabels"].as_array();
	let resolve = |item: &mut Value| {
		let rgb = item["eventLabelId"]
			.as_str()
			.filter(|id| !kind_labels::is_kind_label(id))
			.and_then(|id| labels?.iter().find(|l| l["id"].as_str() == Some(id)))
			.and_then(|l| l["backgroundColor"].as_str())
			.map(str::to_owned);
		// Native labels are authoritative; don't keep an outdated private RGB.
		if let Some(private) = item
			.get_mut("extendedProperties")
			.and_then(|properties| properties.get_mut("private"))
			.and_then(Value::as_object_mut)
		{
			private.remove("ttColor");
		}
		if item.get("eventLabelId").is_some() {
			if let Some(rgb) = rgb {
				item["colorId"] = colors::resolve(&rgb)
					.and_then(colors::event_id)
					.map(str::to_owned)
					.unwrap_or(rgb)
					.into();
			} else {
				item.as_object_mut().unwrap().remove("colorId");
			}
		}
	};
	if let Some(items) = value.get_mut("items").and_then(Value::as_array_mut) {
		for item in items {
			resolve(item);
		}
	} else {
		resolve(value);
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	#[test]
	fn reading_colors_does_not_add_null_fields() {
		for original in [
			json!({"kind":"calendar#events", "nextSyncToken":"next"}),
			json!({"id":"event", "summary":"No custom color"}),
			json!({"items":[{"id":"event"}]}),
		] {
			let mut value = original.clone();
			read(&format!("{}/work/events", api::EVENTS), "token", &mut value).unwrap();
			assert_eq!(value, original);
		}
	}

	#[test]
	fn custom_color_reuses_a_native_label_and_preserves_event_metadata() {
		api::with_transport(
			Box::new(|method, url, _| {
				assert_eq!(method, "GET");
				assert!(url.ends_with("/work"));
				Ok(json!({"labelProperties":{"eventLabels":[{"id":"existing","backgroundColor":"#123ABC"}]}}).to_string())
			}),
			|| {
				let (url, body) = prepare(
					"PATCH",
					&format!("{}/work/events/event?sendUpdates=none", api::EVENTS),
					"token",
					&json!({"colorId":"#123abc","extendedProperties":{"private":{"ttKind":"habit"}}}),
				)
				.unwrap();
				assert!(url.ends_with("&eventLabelVersion=1"));
				assert_eq!(body["eventLabelId"], "existing");
				assert!(body.get("colorId").is_none());
				assert_eq!(body["extendedProperties"]["private"]["ttKind"], "habit");
			},
		);
	}

	#[test]
	fn adding_a_label_preserves_existing_labels() {
		let written = Arc::new(Mutex::new(Value::Null));
		let capture = written.clone();
		api::with_transport(
			Box::new(move |method, _, body| {
				match method {
            "GET" => Ok(json!({"summary":"Work","etag":"v1","labelProperties":{"eventLabels":[{"id":"keep","backgroundColor":"#FFFFFF","name":"Keep me"}]}}).to_string()),
            "PUT" => { *capture.lock().unwrap() = serde_json::from_str(body.unwrap()).unwrap(); Ok("{}".into()) },
            _ => panic!("Unexpected request"),
        }
			}),
			|| {
				prepare(
					"POST",
					&format!("{}/work/events", api::EVENTS),
					"token",
					&json!({"colorId":"#123456"}),
				)
				.unwrap();
			},
		);
		let body = written.lock().unwrap();
		assert_eq!(body["summary"], "Work");
		let labels = body["labelProperties"]["eventLabels"].as_array().unwrap();
		assert_eq!(labels.len(), 2);
		assert_eq!(labels[0]["name"], "Keep me");
		assert_eq!(labels[1]["backgroundColor"], "#123456");
		assert_eq!(labels[1]["id"].as_str().unwrap().len(), 36);
	}

	#[test]
	fn google_label_changes_override_stale_private_rgb() {
		api::with_transport(
			Box::new(|_, _, _| {
				Ok(json!({"labelProperties":{"eventLabels":[{"id":"changed","backgroundColor":"#123456"}]}}).to_string())
			}),
			|| {
				let mut value = json!({"items":[{"eventLabelId":"changed","extendedProperties":{"private":{"ttColor":"#654321"}}}]});
				read(&format!("{}/work/events", api::EVENTS), "token", &mut value).unwrap();
				assert_eq!(value["items"][0]["colorId"], "#123456");
				assert!(
					value["items"][0]["extendedProperties"]["private"]
						.get("ttColor")
						.is_none()
				);
			},
		);
	}

	#[test]
	fn resetting_a_label_in_google_discards_the_old_private_color() {
		let mut value =
			json!({"id":"event","extendedProperties":{"private":{"ttColor":"#123456"}}});
		read(
			&format!("{}/work/events/event", api::EVENTS),
			"token",
			&mut value,
		)
		.unwrap();
		assert!(
			value["extendedProperties"]["private"]
				.get("ttColor")
				.is_none()
		);
		assert!(value.get("colorId").is_none());
	}

	#[test]
	fn palette_default_and_invalid_choices_are_distinct() {
		assert_eq!(
			colors::selection("#abc").unwrap().as_deref(),
			Some("#AABBCC")
		);
		assert_eq!(colors::selection("11").unwrap().as_deref(), Some("11"));
		assert_eq!(colors::selection("").unwrap(), None);
		for invalid in ["#abcd", "#12345678", "12", "red"] {
			assert!(colors::selection(invalid).is_err());
		}
		let url = format!("{}/work/events/id", api::EVENTS);
		let (address, body) = prepare("PATCH", &url, "token", &json!({"colorId":""})).unwrap();
		assert!(address.ends_with("?eventLabelVersion=1"));
		assert_eq!(body["eventLabelId"], "");
		assert!(body.get("colorId").is_none());
		assert_eq!(
			body.pointer("/extendedProperties/private/ttColor"),
			Some(&Value::Null)
		);
		let (_, body) = prepare(
			"PATCH",
			&url,
			"token",
			&json!({"summary":"unchanged color"}),
		)
		.unwrap();
		assert!(body.get("colorId").is_none());
	}
}

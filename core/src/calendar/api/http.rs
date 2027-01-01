//! Requests to Google: the verbs, and the connection they share.

use super::*;

/// The shared HTTP agent.
///
/// HTTP error statuses come back as ordinary responses rather than as
/// `ureq::Error`, because callers read the body of a refusal for Google's
/// reason and `Retry-After`. Check `response.status()` before using one.
pub fn agent() -> &'static ureq::Agent {
	static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
	AGENT.get_or_init(|| {
		ureq::Agent::config_builder()
			.timeout_connect(Some(std::time::Duration::from_secs(10)))
			.timeout_global(Some(std::time::Duration::from_secs(30)))
			.http_status_as_error(false)
			.build()
			.into()
	})
}

pub fn get<T: serde::de::DeserializeOwned>(
	url: &str,
	access_token: &str,
) -> Result<T, GoogleError> {
	let url = crate::calendar::event_color::read_url(url);
	#[cfg(test)]
	if let Some(answer) = faked_google("GET", &url, None) {
		let mut value: serde_json::Value =
			serde_json::from_str(&answer?).map_err(|e| e.to_string())?;
		crate::calendar::event_color::read(&url, access_token, &mut value)?;
		return serde_json::from_value(value).map_err(|e| e.to_string().into());
	}
	let context = if url.starts_with(TASK_LISTS) || url.starts_with(TASKS) {
		"Google Tasks"
	} else {
		"Google Calendar"
	};
	let request = google::Request::new(context, "GET", &url, access_token);
	let result = agent()
		.get(&url)
		.header("Authorization", &format!("Bearer {access_token}"))
		.header("Accept", "application/json")
		.call();
	let response_context = format!("{context} response");
	let response = request.send(result)?;
	let status = response.status().as_u16();
	let mut value: serde_json::Value = request.read_json(response, &response_context)?;
	crate::calendar::event_color::read(&url, access_token, &mut value)?;
	serde_json::from_value(value).map_err(|e| {
		request.transport(
			Some(status),
			"Could not decode Google response",
			&response_context,
			e,
		)
	})
}

/// Sends a small JSON body to Google and discards the response.
///
/// `context` names the API in the error, so a failed write reads as coming
/// from Calendar or Tasks rather than from whichever call site happened to
/// share this helper.
pub fn patch(url: &str, access_token: &str, body: &str, context: &str) -> Result<(), GoogleError> {
	let value: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
	let (address, value) =
		crate::calendar::event_color::prepare("PATCH", url, access_token, &value)?;
	let url = address.as_str();
	let encoded = value.to_string();
	let body = encoded.as_str();

	#[cfg(test)]
	if let Some(answer) = faked_google("PATCH", url, Some(body)) {
		return answer.map(|_| ());
	}
	let request = google::Request::new(context, "PATCH", url, access_token).with_body(&value);
	let result = agent()
		.patch(url)
		.header("Authorization", &format!("Bearer {access_token}"))
		.header("Content-Type", "application/json")
		.send(body);

	request.send(result).map(|_| ())
}

/// Sends a `DELETE` to Google and discards the response.
///
/// A successful deletion comes back as `204 No Content` with no body, so there
/// is nothing to parse. Blocking: call it from the app's `blocking::run`.
pub(super) fn delete(url: &str, access_token: &str, context: &str) -> Result<(), GoogleError> {
	#[cfg(test)]
	if let Some(answer) = faked_google("DELETE", url, None) {
		return answer.map(|_| ());
	}
	let request = google::Request::new(context, "DELETE", url, access_token);
	let result = agent()
		.delete(url)
		.header("Authorization", &format!("Bearer {access_token}"))
		.call();

	request.send(result).map(|_| ())
}

/// Sends a JSON body to Google and returns the response text.
///
/// Used for the one call that needs something back: creating an event, whose
/// id the caller keeps so the new chip can be drawn without a full sync.
pub fn post(
	url: &str,
	access_token: &str,
	body: &str,
	context: &str,
) -> Result<String, GoogleError> {
	let prepared = if body.is_empty() {
		None
	} else {
		let value: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
		Some(crate::calendar::event_color::prepare(
			"POST",
			url,
			access_token,
			&value,
		)?)
	};
	let url = prepared.as_ref().map_or(url, |(address, _)| address);
	let encoded = prepared.as_ref().map(|(_, value)| value.to_string());
	let body = encoded.as_deref().unwrap_or(body);

	#[cfg(test)]
	if let Some(answer) = faked_google("POST", url, Some(body)) {
		return answer;
	}
	let mut diagnostic = google::Request::new(context, "POST", url, access_token);
	let mut request = agent()
		.post(url)
		.header("Authorization", &format!("Bearer {access_token}"));
	if let Some((_, value)) = &prepared {
		diagnostic = diagnostic.with_body(value);
		request = request.header("Content-Type", "application/json");
	}
	let result = request.send(body);

	diagnostic.read_text(diagnostic.send(result)?)
}

//! One request to Google, with its failures logged and private fields left out.

use std::{fmt, time::Instant};

use serde_json::{Value, json};

use super::{GoogleError, Refusal, is_refusal};

type Response = ureq::http::Response<ureq::Body>;

/// Records HTTP failures before callers retry them or reduce them to UI text.
pub struct Request<'a> {
	context: &'a str,
	method: &'a str,
	url: &'a str,
	token: &'a str,
	secrets: &'a [&'a str],
	body: Option<&'a Value>,
	started: Instant,
}

impl<'a> Request<'a> {
	pub fn new(context: &'a str, method: &'a str, url: &'a str, token: &'a str) -> Self {
		Self {
			context,
			method,
			url,
			token,
			secrets: &[],
			body: None,
			started: Instant::now(),
		}
	}
	pub fn with_body(mut self, body: &'a Value) -> Self {
		self.body = Some(body);
		self
	}

	pub(in crate::calendar) fn with_secrets(mut self, secrets: &'a [&'a str]) -> Self {
		self.secrets = secrets;
		self
	}

	#[track_caller]
	pub fn send(&self, result: Result<Response, ureq::Error>) -> Result<Response, GoogleError> {
		match result {
			Ok(response) if is_refusal(&response) => {
				Err(self.refusal(response).into_error(self.context))
			}
			Ok(response) => Ok(response),
			Err(error) => Err(self.transport(
				None,
				"Google request failed before a response",
				self.context,
				error,
			)),
		}
	}

	#[track_caller]
	pub(in crate::calendar) fn refusal(&self, response: Response) -> Refusal {
		let headers = response_metadata(&response);
		let mut refusal = Refusal::read(response);
		self.record("Google rejected a request", || {
			json!({"status": refusal.status, "headers": self.redact_value(headers, false),
				"reason": refusal.reason.as_deref().map(|text| self.redact_text(text)),
				"location": refusal.location.as_deref().map(|text| self.redact_text(text)),
				"body_read_error": refusal.body_read_error.as_deref().map(|text| self.redact_text(text)),
				"body": self.response_body(&refusal.body)})
		});
		refusal.message = refusal.message.map(|message| self.redact_text(&message));
		refusal.location = refusal.location.map(|location| self.redact_text(&location));
		refusal.body = self.redact_text(&refusal.body);
		refusal
	}

	#[track_caller]
	pub fn read_json<T: serde::de::DeserializeOwned>(
		&self,
		response: Response,
		context: &str,
	) -> Result<T, GoogleError> {
		let status = response.status().as_u16();
		response.into_body().read_json().map_err(|error| {
			self.transport(
				Some(status),
				"Could not decode Google response",
				context,
				error,
			)
		})
	}

	#[track_caller]
	pub fn read_text(&self, response: Response) -> Result<String, GoogleError> {
		let status = response.status().as_u16();
		response.into_body().read_to_string().map_err(|error| {
			self.transport(
				Some(status),
				"Could not read Google response",
				self.context,
				error,
			)
		})
	}

	#[track_caller]
	pub fn transport(
		&self,
		status: Option<u16>,
		message: &str,
		context: &str,
		error: impl fmt::Display,
	) -> GoogleError {
		let detail = self.redact_text(&error.to_string());
		self.record(message, || json!({"status": status, "error": detail}));
		GoogleError::transport(context, detail)
	}

	#[track_caller]
	fn record(&self, message: &str, response: impl FnOnce() -> Value) {
		crate::logging::diagnostic("google.http", log::Level::Warn, message, || {
			json!({"api": self.context, "method": self.method, "url": self.redact_url(),
				"elapsed_ms": self.started.elapsed().as_millis() as u64,
				"request_body": self.body.map(|body| self.redact_value(body.clone(), true)),
				"response": response()})
		});
	}

	fn response_body(&self, body: &str) -> Value {
		const LIMIT: usize = 64 * 1024;
		if body.len() <= LIMIT
			&& let Ok(value) = serde_json::from_str(body)
		{
			return self.redact_value(value, false);
		}
		// A non-JSON body has no field boundaries to safely redact.
		json!({"bytes": body.len(), "omitted": if body.len() > LIMIT { "too large" } else { "not JSON" }})
	}

	fn redact_url(&self) -> String {
		let url = self.redact_text(self.url);
		let Some((path, query)) = url.split_once('?') else {
			return url;
		};
		let query = query
			.split('&')
			.map(|field| {
				let Some((name, value)) = field.split_once('=') else {
					return field.to_owned();
				};
				let decoded = urlencoding::decode(name).unwrap_or_else(|_| name.into());
				if sensitive_key(&decoded) || matches!(decoded.as_ref(), "query" | "q") {
					format!("{name}=[redacted]")
				} else {
					format!("{name}={value}")
				}
			})
			.collect::<Vec<_>>()
			.join("&");
		format!("{path}?{query}")
	}

	fn redact_text(&self, text: &str) -> String {
		let mut text = text.to_owned();
		for secret in std::iter::once(self.token).chain(self.secrets.iter().copied()) {
			if !secret.is_empty() {
				text = text.replace(secret, "[redacted]");
				let encoded = urlencoding::encode(secret);
				if encoded.as_ref() != secret {
					text = text.replace(encoded.as_ref(), "[redacted]");
				}
			}
		}
		text
	}

	fn redact_value(&self, value: Value, request: bool) -> Value {
		match value {
			Value::Object(object) => Value::Object(
				object
					.into_iter()
					.map(|(key, value)| {
						let value = if sensitive_key(&key) {
							Value::String("[redacted]".into())
						} else if request && private_field(&key) {
							self.mask_private(value)
						} else {
							self.redact_value(value, request)
						};
						(self.redact_text(&key), value)
					})
					.collect(),
			),
			Value::Array(values) => Value::Array(
				values
					.into_iter()
					.map(|value| self.redact_value(value, request))
					.collect(),
			),
			Value::String(text) => Value::String(self.redact_text(&text)),
			value => value,
		}
	}

	/// Keep the shape and empty values so required-field failures can still
	/// be diagnosed when the field is an address or other private data.
	fn mask_private(&self, value: Value) -> Value {
		match value {
			Value::Object(object) => Value::Object(
				object
					.into_iter()
					.map(|(key, value)| (self.redact_text(&key), self.mask_private(value)))
					.collect(),
			),
			Value::Array(values) => Value::Array(
				values
					.into_iter()
					.map(|value| self.mask_private(value))
					.collect(),
			),
			Value::String(text) if !text.is_empty() => Value::String("[redacted]".into()),
			value => value,
		}
	}
}

fn private_field(key: &str) -> bool {
	matches!(
		key,
		"summary"
			| "title"
			| "description"
			| "notes"
			| "location"
			| "email"
			| "emailAddresses"
			| "displayName"
			| "names"
			| "phoneNumbers"
			| "addresses"
			| "biographies"
			| "fileUrl"
			| "extendedProperties"
	)
}

fn sensitive_key(key: &str) -> bool {
	let key: String = key
		.chars()
		.filter(char::is_ascii_alphanumeric)
		.flat_map(char::to_lowercase)
		.collect();
	key.ends_with("token")
		|| key.ends_with("secret")
		|| key.ends_with("password")
		|| matches!(
			key.as_str(),
			"key"
				| "apikey"
				| "authorization"
				| "cookie"
				| "setcookie"
				| "codeverifier"
				| "codechallenge"
				| "credential"
				| "credentials"
		)
}

fn response_metadata(response: &Response) -> Value {
	let names = [
		"content-type",
		"date",
		"retry-after",
		"x-request-id",
		"x-goog-request-id",
		"x-guploader-uploadid",
		"traceparent",
	];
	Value::Object(
		names
			.into_iter()
			.filter_map(|name| {
				let value = response.headers().get(name)?.to_str().ok()?;
				Some((name.to_owned(), Value::String(value.to_owned())))
			})
			.collect(),
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn keeps_google_field_errors_and_redacts_credentials_and_event_text() {
		let url =
			"https://example.test/events?sendUpdates=none&syncToken=private&access_token=private";
		let request = Request::new("Google Calendar", "POST", url, "exact bearer");
		assert_eq!(
			request.redact_url(),
			"https://example.test/events?sendUpdates=none&syncToken=[redacted]&access_token=[redacted]"
		);
		let payload = json!({"summary": "Personal", "start": {"timeZone": "UTC"}, "attendees": [{"email": ""}, {"email": "person@example.test"}, {"email": null}]});
		assert_eq!(
			request.redact_value(payload, true),
			json!({"summary": "[redacted]", "start": {"timeZone": "UTC"}, "attendees": [{"email": ""}, {"email": "[redacted]"}, {"email": null}]})
		);
		let response = r#"{"error":{"message":"Required","details":[{"location":"start.timeZone","access_token":"private","message":"Echo exact bearer"}]}}"#;
		let details = request.response_body(response);
		assert_eq!(details["error"]["message"], "Required");
		assert_eq!(details["error"]["details"][0]["location"], "start.timeZone");
		assert_eq!(details["error"]["details"][0]["access_token"], "[redacted]");
		assert_eq!(details["error"]["details"][0]["message"], "Echo [redacted]");
	}
}

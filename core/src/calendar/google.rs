//! What can go wrong talking to Google, decided once where the response is
//! still at hand.
//!
//! Text for the user is made from a [`GoogleError`] at the edge. Nothing past
//! this module should need to search an error message to find out what
//! happened.

use std::backtrace::Backtrace;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

mod request;
pub use request::Request;

/// The kinds of failure the app can tell apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
	/// The token was rejected: sign-in has expired or been revoked.
	Auth,
	/// The OAuth endpoint rejected the saved refresh token or the sign-in code.
	InvalidGrant,
	/// The token is good, but was not granted the scope this call needs.
	MissingScope,
	/// The API has not been turned on for the user's Cloud project.
	ApiDisabled,
	RateLimited {
		retry_after: Option<Duration>,
	},
	NotFound,
	/// Any other status Google answered with.
	Http,
	/// Google could not be reached, or its answer could not be read.
	Transport,
	/// Not from Google at all: a local check on the way to making the call.
	Other,
}

#[derive(Debug, Clone)]
pub struct GoogleError {
	pub kind: Kind,
	/// The HTTP status, when Google answered.
	pub status: Option<u16>,
	/// Names the API, as in "Google Calendar". Empty for a bare message.
	pub context: String,
	/// Google's own message, or what went wrong getting it.
	pub detail: String,
	/// Captured where the error was created, while the failing calls are active.
	pub backtrace: Arc<Backtrace>,
	/// The caller's stack when a queued write sends its failure back.
	pub(super) submitted_at: Option<Arc<Backtrace>>,
}

impl GoogleError {
	/// The error Google's `status` and `detail` amount to.
	pub fn from_status(context: &str, status: u16, detail: impl Into<String>) -> Self {
		let detail = detail.into();
		Self {
			kind: classify(status, &detail, None, None),
			status: Some(status),
			context: context.to_owned(),
			detail,
			backtrace: Arc::new(Backtrace::force_capture()),
			submitted_at: None,
		}
	}

	/// The call never got an answer that could be read.
	/// No usable sign-in: not connected, or the stored one was refused. Fixed
	/// by connecting again.
	pub fn auth(detail: impl Into<String>) -> Self {
		Self {
			kind: Kind::Auth,
			status: None,
			context: String::new(),
			detail: detail.into(),
			backtrace: Arc::new(Backtrace::force_capture()),
			submitted_at: None,
		}
	}

	pub fn transport(context: &str, error: impl fmt::Display) -> Self {
		Self {
			kind: Kind::Transport,
			status: None,
			context: context.to_owned(),
			detail: error.to_string(),
			backtrace: Arc::new(Backtrace::force_capture()),
			submitted_at: None,
		}
	}

	/// Likely to pass if tried again shortly: Google could not be reached, as
	/// when the network is not back yet after sleep, or it was busy. Nothing
	/// for the user to fix, unlike a refused sign-in or a missing permission.
	pub fn is_transient(&self) -> bool {
		match self.kind {
			Kind::Transport | Kind::RateLimited { .. } => true,
			Kind::Http => self.status.is_some_and(|status| status >= 500),
			_ => false,
		}
	}

	pub fn diagnostics(&self) -> String {
		use fmt::Write;
		let mut details = format!("{self}\n");
		if let Some(status) = self.status {
			let _ = writeln!(details, "HTTP {status}");
		}
		let _ = write!(details, "\nStack trace\n{}", self.backtrace);
		if let Some(caller) = &self.submitted_at {
			let _ = write!(details, "\nWrite submission stack trace\n{caller}");
		}
		details
	}
}

impl PartialEq for GoogleError {
	fn eq(&self, other: &Self) -> bool {
		self.kind == other.kind
			&& self.status == other.status
			&& self.context == other.context
			&& self.detail == other.detail
	}
}

impl Eq for GoogleError {}

impl fmt::Display for GoogleError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		if self.context.is_empty() {
			f.write_str(&self.detail)
		} else {
			write!(f, "{}: {}", self.context, self.detail)
		}
	}
}

impl std::error::Error for GoogleError {}

impl From<GoogleError> for String {
	fn from(error: GoogleError) -> Self {
		error.to_string()
	}
}

impl From<String> for GoogleError {
	fn from(detail: String) -> Self {
		Self {
			kind: Kind::Other,
			status: None,
			context: String::new(),
			detail,
			backtrace: Arc::new(Backtrace::force_capture()),
			submitted_at: None,
		}
	}
}

impl From<&str> for GoogleError {
	fn from(detail: &str) -> Self {
		detail.to_owned().into()
	}
}

/// A refusal from Google, read into its parts.
#[derive(Debug, Clone)]
pub struct Refusal {
	pub status: u16,
	/// `error.message` from the JSON body, when there is one.
	pub message: Option<String>,
	/// The machine-readable `error.errors[0].reason`, when there is one.
	pub reason: Option<String>,
	/// The field Google identified in the request.
	pub location: Option<String>,
	pub retry_after: Option<Duration>,
	pub body: String,
	body_read_error: Option<String>,
}

impl Refusal {
	pub fn read(response: ureq::http::Response<ureq::Body>) -> Self {
		let status = response.status().as_u16();
		let retry_after = response
			.headers()
			.get("Retry-After")
			.and_then(|value| value.to_str().ok())
			.and_then(|value| value.trim().parse().ok())
			.map(Duration::from_secs);
		let (body, body_read_error) = match response.into_body().read_to_string() {
			Ok(body) => (body, None),
			Err(error) => (String::new(), Some(error.to_string())),
		};
		let json = serde_json::from_str::<Value>(&body).ok();
		let error = json.as_ref().map(|json| &json["error"]);
		let text = |value: &Value| value.as_str().map(str::to_owned);
		Self {
			status,
			message: error
				.and_then(|error| text(&error["message"]))
				.filter(|message| !message.is_empty()),
			reason: error.and_then(|error| text(&error["errors"][0]["reason"])),
			location: error.and_then(|error| text(&error["errors"][0]["location"])),
			retry_after,
			body,
			body_read_error,
		}
	}

	/// Google's message, or the bare status when it gave none.
	pub fn detail(&self) -> String {
		let message = self
			.message
			.clone()
			.unwrap_or_else(|| format!("HTTP {}", self.status));
		if let Some(field) = self.location.as_deref().filter(|field| !field.is_empty())
			&& (self.reason.as_deref() == Some("required") || message == "Required")
		{
			return format!("{message} ({field})");
		}
		message
	}

	pub fn into_error(self, context: &str) -> GoogleError {
		let detail = self.detail();
		GoogleError {
			kind: classify(
				self.status,
				&detail,
				self.reason.as_deref(),
				self.retry_after,
			),
			status: Some(self.status),
			context: context.to_owned(),
			detail,
			backtrace: Arc::new(Backtrace::force_capture()),
			submitted_at: None,
		}
	}
}

/// Whether a response is an HTTP error (400 and above).
pub fn is_refusal(response: &ureq::http::Response<ureq::Body>) -> bool {
	response.status().as_u16() >= 400
}

/// Google signals several of these only in the wording of its message.
fn classify(
	status: u16,
	detail: &str,
	reason: Option<&str>,
	retry_after: Option<Duration>,
) -> Kind {
	let lower = detail.to_ascii_lowercase();
	if lower.contains("insufficient") || lower.contains("scope") {
		Kind::MissingScope
	} else if lower.contains("has not been used")
		|| lower.contains("not been used")
		|| lower.contains("tasks api")
		|| lower.contains("accessnotconfigured")
	{
		Kind::ApiDisabled
	} else if status == 429 || matches!(reason, Some("rateLimitExceeded" | "userRateLimitExceeded"))
	{
		Kind::RateLimited { retry_after }
	} else if status == 401 {
		Kind::Auth
	} else if status == 404 {
		Kind::NotFound
	} else {
		Kind::Http
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn kind(status: u16, detail: &str) -> Kind {
		GoogleError::from_status("Google", status, detail).kind
	}

	#[test]
	fn google_wording_decides_the_kinds_it_has_no_status_for() {
		assert_eq!(
			kind(403, "Request had insufficient authentication scopes."),
			Kind::MissingScope
		);
		assert_eq!(
			kind(
				403,
				"Google Tasks API has not been used in project 1 before or it is disabled."
			),
			Kind::ApiDisabled
		);
		assert_eq!(kind(403, "accessNotConfigured"), Kind::ApiDisabled);
	}

	#[test]
	fn statuses_decide_the_rest() {
		assert_eq!(kind(401, "Invalid Credentials"), Kind::Auth);
		assert_eq!(kind(404, "Not Found"), Kind::NotFound);
		assert_eq!(kind(500, "Backend Error"), Kind::Http);
		assert_eq!(
			kind(429, "Slow down"),
			Kind::RateLimited { retry_after: None }
		);
	}

	#[test]
	fn only_failures_to_reach_google_or_its_busy_answers_are_transient() {
		let transient =
			|status, detail| GoogleError::from_status("Google", status, detail).is_transient();
		assert!(GoogleError::transport("Google Calendar", "dns failed").is_transient());
		assert!(transient(503, "Backend Error"));
		assert!(transient(429, "Slow down"));
		assert!(!transient(401, "Invalid Credentials"));
		assert!(!transient(
			403,
			"Request had insufficient authentication scopes."
		));
		assert!(!transient(400, "Bad Request"));
		assert!(!GoogleError::auth("Not connected to Google Calendar").is_transient());
		assert!(!GoogleError::from("offline").is_transient());
	}

	#[test]
	fn a_rate_limit_is_recognized_from_the_reason_on_a_403() {
		let refusal = Refusal {
			status: 403,
			message: Some("Rate Limit Exceeded".into()),
			reason: Some("rateLimitExceeded".into()),
			location: None,
			retry_after: Some(Duration::from_secs(7)),
			body: String::new(),
			body_read_error: None,
		};
		assert_eq!(
			refusal.into_error("Google").kind,
			Kind::RateLimited {
				retry_after: Some(Duration::from_secs(7))
			}
		);
	}

	#[test]
	fn the_text_is_the_context_and_the_detail() {
		let error = GoogleError::from_status("Google Calendar", 500, "Backend Error");
		assert_eq!(error.to_string(), "Google Calendar: Backend Error");
		assert_eq!(
			GoogleError::from("Invalid task list").to_string(),
			"Invalid task list"
		);
		let refusal = Refusal {
			status: 503,
			message: None,
			reason: None,
			location: None,
			retry_after: None,
			body: String::new(),
			body_read_error: None,
		};
		assert_eq!(refusal.into_error("Tasks").to_string(), "Tasks: HTTP 503");
	}

	#[test]
	fn a_required_field_is_included_in_the_reported_error() {
		let response = ureq::http::Response::builder()
			.status(400)
			.body(ureq::Body::builder().data(
				br#"{"error":{"message":"Required","errors":[{"reason":"required","location":"start.timeZone"}]}}"#,
			))
			.unwrap();
		let error = Refusal::read(response).into_error("Google Calendar");
		assert_eq!(error.status, Some(400));
		assert_eq!(
			error.to_string(),
			"Google Calendar: Required (start.timeZone)"
		);
	}
}

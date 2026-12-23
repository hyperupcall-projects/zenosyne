//! Calendar events a model reads out of a picture or text, for review before
//! anything is saved. The request, schema and validation are shared by both.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
	io::Read,
	time::{Duration, Instant},
};

pub const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
/// The most events accepted from one picture or text.
pub const MAX_EVENTS: usize = 100;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Found {
	pub title: String,
	pub date: Option<String>,
	pub end_date: Option<String>,
	pub start_time: Option<String>,
	pub end_time: Option<String>,
	pub description: Option<String>,
	pub location: Option<String>,
}

pub fn schema() -> Value {
	json!({"type":"object","additionalProperties":false,"required":["events"],"properties":{"events":array_schema()}})
}

pub(super) fn array_schema() -> Value {
	let nullable = json!({"type":["string","null"]});
	json!({"type":"array","maxItems":MAX_EVENTS,"items":{"type":"object","additionalProperties":false,"required":["title","date","end_date","start_time","end_time","description","location"],"properties":{"title":{"type":"string"},"date":nullable,"end_date":nullable,"start_time":nullable,"end_time":nullable,"description":nullable,"location":nullable}}})
}

/// The compact date tile and schedule beside a review draft's title.
pub struct ReviewDate {
	pub month: String,
	pub day: String,
	pub schedule: String,
}

impl ReviewDate {
	pub fn new(
		date: &str,
		start: &str,
		all_day: bool,
		format: crate::calendar::time_format::TimeFormat,
	) -> Self {
		use chrono::{NaiveDate, NaiveTime};
		let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok();
		let time = if all_day {
			"All day".to_owned()
		} else {
			crate::calendar::parse_clock(start)
				.and_then(|(hour, minute)| NaiveTime::from_hms_opt(hour, minute, 0))
				.map(|time| crate::calendar::time_format::clock(time, format))
				.unwrap_or_else(|| "No time".to_owned())
		};
		let (month, day, schedule) = match date {
			Some(date) => (
				date.format("%b").to_string(),
				date.format("%d").to_string(),
				time,
			),
			None => (String::new(), "–".into(), format!("No date · {time}")),
		};
		Self {
			month,
			day,
			schedule,
		}
	}
}

/// What to ask a model for: the instructions, and the JSON it must answer in.
pub(crate) struct Request {
	/// What the answer is called in errors and logs ("event").
	pub noun: &'static str,
	pub prompt: String,
	/// The words sent along with a picture, for models that want some.
	pub nudge: &'static str,
	/// Every property must be required: OpenRouter's strict mode wants that.
	pub schema: Value,
	/// The schema's name, for OpenRouter.
	pub schema_name: &'static str,
}

impl Request {
	pub(super) fn events(intro: &str) -> Self {
		Self {
			noun: "event",
			prompt: prompt(intro),
			nudge: "Extract calendar events from this picture.",
			schema: schema(),
			schema_name: "calendar_events",
		}
	}

	/// OpenRouter's form of the schema.
	pub(super) fn response_format(&self) -> Value {
		json!({"type":"json_schema","json_schema":{"name":self.schema_name,"strict":true,"schema":self.schema}})
	}
}

/// The system prompt: `intro` says what to read, the rest how to answer.
pub fn prompt(intro: &str) -> String {
	format!(
		"{intro} Return only JSON matching the schema. Today is {} ({}). Use YYYY-MM-DD dates and 24-hour HH:MM local times. Resolve relative dates from today. Use null for missing fields; never invent dates, times or locations. Include useful notes in description. Return an empty events array if none are found.",
		crate::clock::now().format("%A %Y-%m-%d"),
		iana_time_zone::get_timezone().unwrap_or_default()
	)
}

/// Posts a chat request `body` built for OpenRouter or Ollama and returns the
/// JSON in the answer. `what` names the model in errors ("Image"), `noun`
/// what it was asked for ("event"), and `check` lists what to check in
/// settings when the request fails.
pub(super) fn ask(
	openrouter: bool,
	url: &str,
	body: Value,
	(what, noun): (&str, &str),
	check: &str,
) -> anyhow::Result<String> {
	let started = Instant::now();
	let provider = if openrouter { "OpenRouter" } else { "Ollama" };
	let model = body["model"].as_str().unwrap_or_default().to_owned();
	let failure = |status: Option<u16>, stage: &str, error: &str| {
		log::warn!(
			"{what} {noun} extraction ({provider}, model {model}) {stage} after {:.2}s, HTTP {status:?}: {error}",
			started.elapsed().as_secs_f64()
		);
	};
	// Error statuses come back as responses, so the server's reason can be shown.
	let agent: ureq::Agent = ureq::Agent::config_builder()
		.timeout_connect(Some(Duration::from_secs(5)))
		.timeout_global(Some(Duration::from_secs(180)))
		.http_status_as_error(false)
		.build()
		.into();
	let mut request = agent.post(url);
	if openrouter {
		let token = super::require_openrouter_token()?;
		request = request.header("Authorization", &format!("Bearer {token}"));
	}
	let response = request.send_json(body).map_err(|error| {
		failure(
			None,
			"request failed",
			crate::places::transport_kind(&error),
		);
		anyhow::anyhow!("{what} model request failed. Check {check} in Settings → AI.")
	})?;
	let status = response.status();
	let mut raw = String::new();
	response
		.into_body()
		.into_reader()
		.take(2 * 1024 * 1024)
		.read_to_string(&mut raw)
		.inspect_err(|error| {
			failure(
				Some(status.as_u16()),
				"could not read the response",
				&error.to_string(),
			);
		})?;
	if !status.is_success() {
		failure(
			Some(status.as_u16()),
			"request was refused",
			status.canonical_reason().unwrap_or("Unknown status"),
		);
		let detail = super::error_detail(&raw).map_or_else(String::new, |d| format!(" {d}"));
		anyhow::bail!(
			"{what} model request failed (HTTP {}).{detail} Check {check} in Settings → AI.",
			status.as_u16()
		);
	}
	let value: Value = serde_json::from_str(&raw).inspect_err(|error| {
		failure(
			Some(status.as_u16()),
			"could not decode the response",
			&error.to_string(),
		);
	})?;
	let content = if openrouter {
		value["choices"][0]["message"]["content"].as_str()
	} else {
		value["message"]["content"].as_str()
	}
	.ok_or_else(|| {
		failure(
			Some(status.as_u16()),
			"returned no JSON",
			"Missing message content",
		);
		anyhow::anyhow!("{what} model returned no {noun} JSON")
	})?;
	Ok(content.to_owned())
}

/// The events in a model's JSON answer, which must match [`schema`] exactly.
pub fn parse(content: &str, what: &str) -> anyhow::Result<Vec<Found>> {
	#[derive(Deserialize)]
	#[serde(deny_unknown_fields)]
	struct Response {
		events: Vec<Found>,
	}
	let response: Response = serde_json::from_str(content).map_err(|_| {
		anyhow::anyhow!(
			"{what} model returned invalid event JSON. Try again or choose another model."
		)
	})?;
	anyhow::ensure!(
		response.events.len() <= MAX_EVENTS,
		"Too many events at once (maximum {MAX_EVENTS})"
	);
	Ok(response.events)
}

/// [`parse`], noting in the log what was wrong with the answer.
pub(super) fn read(content: &str, what: &str) -> anyhow::Result<Vec<Found>> {
	parse(content, what)
		.inspect_err(|error| log::warn!("{what} model returned an invalid event list: {error}"))
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn answers_must_match_the_schema() {
		let events =
			parse(r#"{"events":[{"title":"Talk","date":"2026-11-17","end_date":null,"start_time":"18:00","end_time":null,"description":null,"location":"Library"}]}"#, "Text")
				.unwrap();
		assert_eq!(events[0].title, "Talk");
		assert_eq!(events[0].start_time.as_deref(), Some("18:00"));
		assert!(parse(r#"{"events":[]}"#, "Text").unwrap().is_empty());
		for raw in [
			"",
			"not json",
			r#"{"events":[],"unexpected":true}"#,
			r#"{"events":[{"date":"2026-11-17"}]}"#,
			r#"{"events":[{"title":"Talk","extra":1}]}"#,
		] {
			assert!(parse(raw, "Text").is_err(), "{raw}");
		}
		let many = json!({"events":vec![json!({"title":"x"}); MAX_EVENTS + 1]}).to_string();
		assert!(parse(&many, "Text").is_err());
	}
}

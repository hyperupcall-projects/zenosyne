zenosyne_core::init_test_storage!();

use serde_json::{Value, json};
use zenosyne_core::{calendar::google::Request, config, logging};

#[test]
fn google_failures_append_diagnostics_and_keep_the_display_error_short() {
	assert!(config::isolated());
	logging::init("diagnostic-test");
	let url = "https://www.googleapis.com/calendar/v3/calendars/primary/events?sendUpdates=none&syncToken=private-cursor";
	let payload = json!({"summary": "Private event", "start": {"dateTime": "2026-12-13T09:00:00-08:00"},
		"attendees": [{"email": ""}, {"email": "person@example.test"}]});
	let request =
		Request::new("Google Calendar", "POST", url, "private-bearer").with_body(&payload);
	let refusal = ureq::http::Response::builder()
		.status(400)
		.header("x-goog-request-id", "test-request-id")
		.header("set-cookie", "private-cookie")
		.body(ureq::Body::builder().data(br#"{"error":{"message":"Required","details":[{"field":"start.timeZone","access_token":"private-response-token","context":"Echo private-bearer"}]}}"#))
		.unwrap();
	let error = request.send(Ok(refusal)).err().unwrap();
	assert_eq!(error.to_string(), "Google Calendar: Required");
	assert!(request.send(Err(ureq::Error::HostNotFound)).is_err());

	let file = std::fs::read_to_string(logging::path().unwrap()).unwrap();
	let lines: Vec<Value> = file
		.lines()
		.map(|line| serde_json::from_str(line).unwrap())
		.collect();
	let failures: Vec<_> = lines
		.iter()
		.filter(|line| line["target"] == "google.http")
		.collect();
	assert_eq!(failures.len(), 2);
	let diagnostic = &failures[0]["details"];
	assert_eq!(diagnostic["method"], "POST");
	assert_eq!(diagnostic["response"]["status"], 400);
	assert_eq!(
		diagnostic["response"]["headers"]["x-goog-request-id"],
		"test-request-id"
	);
	assert_eq!(
		diagnostic["response"]["body"]["error"]["details"][0]["field"],
		"start.timeZone"
	);
	assert_eq!(diagnostic["request_body"]["attendees"][0]["email"], "");
	assert_eq!(
		diagnostic["request_body"]["attendees"][1]["email"],
		"[redacted]"
	);
	assert!(
		diagnostic["url"]
			.as_str()
			.unwrap()
			.ends_with("sendUpdates=none&syncToken=[redacted]")
	);
	assert!(failures[1]["details"]["response"]["status"].is_null());
	for private in [
		"private-bearer",
		"private-cursor",
		"private-cookie",
		"Private event",
		"person@example.test",
		"private-response-token",
	] {
		assert!(!file.contains(private));
	}
}

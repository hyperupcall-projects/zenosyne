//! Requests to the food databases.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Open Food Facts asks every app to name itself.
const USER_AGENT: &str = concat!("Zenosyne/", env!("CARGO_PKG_VERSION"));
/// More than any answer to these requests should be.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Why a food database did not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
	/// The server refused with this status.
	Status(u16),
	/// This device asked as often as the database allows. It may again after
	/// this many seconds.
	TooOften(u64),
	/// No connection, or an answer that made no sense.
	Unreachable,
}

impl Failure {
	/// What to tell the person, about the database called `name`.
	pub fn message(&self, name: &str) -> String {
		match self {
			Self::TooOften(seconds) => {
				format!("{name} limits how often it can be asked. Try again in {seconds} s.")
			}
			Self::Status(429) => format!("{name} is not taking more requests right now."),
			Self::Status(401 | 403) => format!("{name} did not accept the key."),
			Self::Status(status) => format!("{name} could not answer (HTTP {status})."),
			Self::Unreachable => {
				format!("{name} could not be reached. Check your connection and try again.")
			}
		}
	}
}

/// Fetches JSON.
pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Value, Failure> {
	// The address holds what was searched for, which stays out of the log.
	let host = url.split('/').nth(2).unwrap_or_default();
	let agent: ureq::Agent = ureq::Agent::config_builder()
		.user_agent(USER_AGENT)
		.timeout_connect(Some(Duration::from_secs(8)))
		.timeout_global(Some(Duration::from_secs(30)))
		.http_status_as_error(false)
		.build()
		.into();
	let mut request = agent.get(url);
	for (name, value) in headers {
		request = request.header(*name, *value);
	}
	let response = request.call().map_err(|error| {
		log::warn!("{host}: {}", crate::places::transport_kind(&error));
		Failure::Unreachable
	})?;
	let status = response.status();
	if !status.is_success() {
		log::warn!("{host} answered HTTP {}", status.as_u16());
		return Err(Failure::Status(status.as_u16()));
	}
	let reader = response.into_body().into_reader().take(MAX_BYTES);
	serde_json::from_reader(reader).map_err(|error| {
		log::warn!("{host} answered something other than JSON: {error}");
		Failure::Unreachable
	})
}

/// What a server said to something that was sent to it.
pub struct Answer {
	pub status: u16,
	/// The cookies it set, each as `name=value`.
	pub cookies: Vec<String>,
	pub body: Vec<u8>,
}

impl Answer {
	pub fn json(&self) -> Option<Value> {
		serde_json::from_slice(&self.body).ok()
	}
}

/// Sends something that may hold a password or a sign-in. It only goes to the
/// address given, encrypted: a redirect is not followed, and is an answer like
/// any other. Nothing of it is logged but the server's name.
pub fn post(
	url: &str,
	content_type: &str,
	cookie: Option<&str>,
	body: Vec<u8>,
) -> Result<Answer, Failure> {
	let host = url.split('/').nth(2).unwrap_or_default();
	// This device itself, for tests.
	if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1:") {
		log::warn!("{host} was not sent anything, as the connection is not encrypted");
		return Err(Failure::Unreachable);
	}
	let agent: ureq::Agent = ureq::Agent::config_builder()
		.user_agent(USER_AGENT)
		.timeout_connect(Some(Duration::from_secs(8)))
		.timeout_global(Some(Duration::from_secs(90)))
		.http_status_as_error(false)
		.max_redirects(0)
		.build()
		.into();
	let mut request = agent.post(url).header("Content-Type", content_type);
	if let Some(cookie) = cookie {
		request = request.header("Cookie", cookie);
	}
	let unreachable = |kind: String| {
		log::warn!("{host}: {kind}");
		Failure::Unreachable
	};
	let response = request
		.send(body)
		.map_err(|error| unreachable(crate::places::transport_kind(&error).to_string()))?;
	let status = response.status().as_u16();
	let cookies = response
		.headers()
		.get_all("set-cookie")
		.iter()
		.filter_map(|cookie| cookie.to_str().ok()?.split(';').next())
		.map(|cookie| cookie.trim().to_owned())
		.collect();
	let mut body = Vec::new();
	response
		.into_body()
		.into_reader()
		.take(MAX_BYTES)
		.read_to_end(&mut body)
		.map_err(|error| unreachable(error.kind().to_string()))?;
	Ok(Answer {
		status,
		cookies,
		body,
	})
}

/// Keeps this device within the number of requests a database allows.
pub struct Limit {
	count: usize,
	within: Duration,
	made: Mutex<VecDeque<Instant>>,
}

impl Limit {
	pub const fn new(count: usize, within: Duration) -> Self {
		Self {
			count,
			within,
			made: Mutex::new(VecDeque::new()),
		}
	}

	/// Counts a request, or says how long to wait before making it.
	pub fn take(&self) -> Result<(), Failure> {
		self.take_at(Instant::now())
	}

	fn take_at(&self, now: Instant) -> Result<(), Failure> {
		let mut made = self
			.made
			.lock()
			.unwrap_or_else(std::sync::PoisonError::into_inner);
		while made
			.front()
			.is_some_and(|first| now.duration_since(*first) >= self.within)
		{
			made.pop_front();
		}
		if made.len() >= self.count
			&& let Some(first) = made.front()
		{
			let left = self.within.saturating_sub(now.duration_since(*first));
			return Err(Failure::TooOften(left.as_secs() + 1));
		}
		made.push_back(now);
		Ok(())
	}
}

/// A server on this machine that gives each request the next answer and
/// returns the requests it got, each with its body.
#[cfg(test)]
pub(super) fn serve(answers: Vec<(u16, Value)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
	serve_with(
		answers
			.into_iter()
			.map(|(status, body)| (status, "", body))
			.collect(),
	)
}

/// The same with a header line in each answer, or none.
#[cfg(test)]
pub(super) fn serve_with(
	answers: Vec<(u16, &'static str, Value)>,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
	use std::io::{BufRead, BufReader, Write};
	let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
	let url = format!("http://{}", listener.local_addr().unwrap());
	let server = std::thread::spawn(move || {
		answers
			.into_iter()
			.map(|(status, header, body)| {
				let (stream, _) = listener.accept().unwrap();
				let mut reader = BufReader::new(stream);
				let mut request = String::new();
				while !request.ends_with("\r\n\r\n") {
					assert_ne!(reader.read_line(&mut request).unwrap(), 0);
				}
				let length = request
					.lines()
					.filter_map(|line| line.split_once(':'))
					.find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
					.map_or(0, |(_, value)| value.trim().parse().unwrap());
				let mut sent = vec![0; length];
				reader.read_exact(&mut sent).unwrap();
				request.push_str(&String::from_utf8_lossy(&sent));
				let body = body.to_string();
				let header = if header.is_empty() {
					String::new()
				} else {
					format!("{header}\r\n")
				};
				write!(
					reader.get_mut(),
					"HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
					body.len()
				)
				.unwrap();
				request
			})
			.collect()
	});
	(url, server)
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	#[test]
	fn the_app_names_itself_and_nobody_else() {
		let (url, server) = serve(vec![(200, json!({"ok": true})), (503, json!({}))]);
		assert_eq!(get(&format!("{url}/a"), &[]).unwrap()["ok"], true);
		assert_eq!(get(&url, &[("X-Api-Key", "k")]), Err(Failure::Status(503)));
		let requests = server.join().unwrap();
		let first = requests[0].to_lowercase();
		assert!(first.contains(&format!("user-agent: {}\r\n", USER_AGENT.to_lowercase())));
		assert!(!first.contains('@'));
		assert!(requests[1].to_lowercase().contains("x-api-key: k"));
	}

	#[test]
	fn what_is_secret_only_goes_where_it_was_sent() {
		assert!(matches!(
			post(
				"http://food.example/login",
				"text/plain",
				None,
				b"secret".to_vec()
			),
			Err(Failure::Unreachable)
		));
		let (elsewhere, _never_asked) = serve(vec![(200, json!({}))]);
		let header: &'static str = Box::leak(format!("Location: {elsewhere}/").into_boxed_str());
		let (url, server) = serve_with(vec![(307, header, json!({}))]);
		let answer = post(&url, "text/plain", Some("session=s1"), b"secret".to_vec()).unwrap();
		assert_eq!(answer.status, 307, "it was followed");
		assert!(server.join().unwrap()[0].ends_with("secret"));
	}

	#[test]
	fn a_limit_lets_requests_through_again_once_they_are_old() {
		let limit = Limit::new(2, Duration::from_secs(60));
		let start = Instant::now();
		let at = |seconds| start + Duration::from_secs(seconds);
		assert!(limit.take_at(at(0)).is_ok() && limit.take_at(at(10)).is_ok());
		assert_eq!(limit.take_at(at(20)), Err(Failure::TooOften(41)));
		assert!(limit.take_at(at(60)).is_ok());
		assert!(limit.take_at(at(61)).is_err());
	}

	#[test]
	fn failures_say_what_to_do() {
		assert!(Failure::Unreachable.message("USDA").contains("connection"));
		assert!(Failure::Status(403).message("USDA").contains("key"));
		assert!(Failure::TooOften(5).message("USDA").contains("5 s"));
	}
}

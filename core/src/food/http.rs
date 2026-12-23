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
/// returns the request lines it got.
#[cfg(test)]
pub(super) fn serve(answers: Vec<(u16, Value)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
	use std::io::{BufRead, BufReader, Write};
	let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
	let url = format!("http://{}", listener.local_addr().unwrap());
	let server = std::thread::spawn(move || {
		answers
			.into_iter()
			.map(|(status, body)| {
				let (stream, _) = listener.accept().unwrap();
				let mut reader = BufReader::new(stream);
				let mut head = String::new();
				while !head.ends_with("\r\n\r\n") {
					assert_ne!(reader.read_line(&mut head).unwrap(), 0);
				}
				let body = body.to_string();
				write!(
					reader.get_mut(),
					"HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
					body.len()
				)
				.unwrap();
				head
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

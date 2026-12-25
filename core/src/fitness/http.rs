//! How the Fitness Tracker talks to servers.

use std::io::Read;
use std::time::Duration;

/// Map servers ask every app to name itself. It names nobody else.
pub const USER_AGENT: &str = concat!("Zenosyne/", env!("CARGO_PKG_VERSION"));

pub fn agent(seconds: u64) -> ureq::Agent {
	ureq::Agent::config_builder()
		.user_agent(USER_AGENT)
		.timeout_connect(Some(Duration::from_secs(8)))
		.timeout_global(Some(Duration::from_secs(seconds)))
		.http_status_as_error(false)
		.build()
		.into()
}

/// The server's name, which is all of an address that goes into the log.
pub fn host(url: &str) -> &str {
	url.split('/').nth(2).unwrap_or_default()
}

/// Its whole body, unless that is longer than `most` bytes.
pub fn body(response: ureq::http::Response<ureq::Body>, most: u64) -> Result<Vec<u8>, String> {
	let mut bytes = Vec::new();
	response
		.into_body()
		.into_reader()
		.take(most + 1)
		.read_to_end(&mut bytes)
		.map_err(|error| error.to_string())?;
	if bytes.len() as u64 > most {
		return Err("The answer is too long.".into());
	}
	Ok(bytes)
}

/// A server on this machine that gives each request the next answer, and
/// returns the requests it got.
#[cfg(test)]
pub(super) fn serve(
	answers: Vec<(u16, Vec<u8>)>,
) -> (String, std::thread::JoinHandle<Vec<(String, Vec<u8>)>>) {
	use std::io::{BufRead, BufReader, Write};
	let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
	let url = format!("http://{}", listener.local_addr().unwrap());
	let server = std::thread::spawn(move || {
		answers
			.into_iter()
			.map(|(status, answer)| {
				let (stream, _) = listener.accept().unwrap();
				let mut reader = BufReader::new(stream);
				let mut head = String::new();
				while !head.ends_with("\r\n\r\n") {
					assert_ne!(reader.read_line(&mut head).unwrap(), 0);
				}
				let length = head
					.lines()
					.filter_map(|line| line.split_once(':'))
					.find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
					.map_or(0, |(_, value)| value.trim().parse().unwrap());
				let mut body = vec![0; length];
				reader.read_exact(&mut body).unwrap();
				write!(
					reader.get_mut(),
					"HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
					answer.len()
				)
				.unwrap();
				reader.get_mut().write_all(&answer).unwrap();
				(head, body)
			})
			.collect()
	});
	(url, server)
}

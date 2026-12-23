//! The server as a device sees it: over HTTP, on a port of its own, with a
//! database that is thrown away.
use std::{
	net::SocketAddr,
	time::{Duration, Instant},
};

use serde_json::{Value, json};
use zenosyne_sync_server::{PAGE, Server};

const PASSWORD: &str = "correct horse battery";

struct Running {
	address: SocketAddr,
	stop: Box<dyn Fn()>,
	thread: Option<std::thread::JoinHandle<()>>,
	directory: Option<tempfile::TempDir>,
}

impl Running {
	fn start(directory: tempfile::TempDir, hold: Duration) -> Self {
		let server = Server::open(&directory.path().join("s.sqlite3"), "127.0.0.1:0", PASSWORD)
			.unwrap()
			.holding(hold);
		Self {
			address: server.address().unwrap(),
			stop: Box::new(server.stopper()),
			thread: Some(std::thread::spawn(move || server.run())),
			directory: Some(directory),
		}
	}

	fn new() -> Self {
		Self::start(tempfile::tempdir().unwrap(), Duration::from_secs(20))
	}

	fn ask_as(&self, password: &str, path: &str, question: Value) -> (u16, Value) {
		ask(self.address, password, path, question)
	}

	fn ask(&self, path: &str, question: Value) -> Value {
		let (status, answer) = self.ask_as(PASSWORD, path, question);
		assert_eq!(status, 200, "{answer}");
		answer
	}
}

impl Drop for Running {
	fn drop(&mut self) {
		(self.stop)();
		if let Some(thread) = self.thread.take() {
			let _ = thread.join();
		}
	}
}

fn ask(address: SocketAddr, password: &str, path: &str, question: Value) -> (u16, Value) {
	let agent: ureq::Agent = ureq::Agent::config_builder()
		.http_status_as_error(false)
		.build()
		.into();
	let mut answer = agent
		.post(format!("http://{address}/v1/{path}"))
		.header("Authorization", format!("Bearer {password}"))
		.send_json(question)
		.unwrap();
	let status = answer.status().as_u16();
	(status, answer.body_mut().read_json().unwrap_or_default())
}

fn change(key: &str, seq: i64) -> Value {
	json!([
		"habits",
		key,
		"name",
		1,
		seq,
		format!("\"{key}\""),
		null,
		seq
	])
}

fn push(device: &str, seq: i64, changes: &[Value]) -> Value {
	json!({ "device": device, "seq": seq, "changes": changes, "retired": [] })
}

#[test]
fn a_device_reads_what_another_published_after_what_it_knows() {
	let server = Running::new();
	assert_eq!(server.ask("devices", json!({})), json!({}));
	server.ask("push", push("a", 2, &[change("x", 1), change("y", 2)]));
	server.ask("push", push("b", 1, &[change("x", 1)]));

	assert_eq!(server.ask("devices", json!({})), json!({ "a": 2, "b": 1 }));
	let pull = |after: i64| server.ask("pull", json!({ "device": "a", "after": after }));
	assert_eq!(pull(0), json!([change("x", 1), change("y", 2)]));
	assert_eq!(pull(1), json!([change("y", 2)]));

	// A newer version takes the place of the one before, and only a device's
	// own changes are replaced or deleted.
	let mut next = push("a", 4, &[change("x", 4)]);
	next["retired"] = json!([["habits", "y", "name"]]);
	server.ask("push", next);
	assert_eq!(pull(0), json!([change("x", 4)]));
	assert_eq!(
		server.ask("pull", json!({ "device": "b", "after": 0 })),
		json!([change("x", 1)])
	);
}

#[test]
fn a_long_list_comes_in_pages() {
	let server = Running::new();
	let changes: Vec<Value> = (1..=PAGE as i64 + 5)
		.map(|seq| change(&seq.to_string(), seq))
		.collect();
	server.ask("push", push("a", PAGE as i64 + 5, &changes));
	let page = |after: i64| {
		let page = server.ask("pull", json!({ "device": "a", "after": after }));
		let page = page.as_array().unwrap().clone();
		(page.len(), page.last().unwrap()[7].as_i64().unwrap())
	};
	assert_eq!(page(0), (PAGE, PAGE as i64));
	assert_eq!(page(PAGE as i64), (5, PAGE as i64 + 5));
}

#[test]
fn waiting_ends_when_another_device_publishes() {
	let server = Running::new();
	server.ask("push", push("a", 1, &[change("x", 1)]));
	let address = server.address;
	let waiting = std::thread::spawn(move || {
		let known = json!({ "device": "b", "known": { "a": 1 } });
		let answer = ask(address, PASSWORD, "wait", known);
		(answer, Instant::now())
	});
	std::thread::sleep(Duration::from_millis(300));
	assert!(!waiting.is_finished());
	// Its own changes are not news.
	server.ask("push", push("b", 1, &[change("y", 1)]));
	std::thread::sleep(Duration::from_millis(300));
	assert!(!waiting.is_finished());

	let pushed = Instant::now();
	server.ask("push", push("a", 2, &[change("x", 2)]));
	let ((status, answer), at) = waiting.join().unwrap();
	assert_eq!((status, answer), (200, json!({ "a": 2, "b": 1 })));
	assert!(at.duration_since(pushed) < Duration::from_secs(5));
}

#[test]
fn waiting_ends_at_once_when_something_was_missed() {
	let server = Running::new();
	server.ask("push", push("a", 3, &[change("x", 3)]));
	let asked = Instant::now();
	for known in [json!({ "a": 2 }), json!({}), json!({ "a": 3, "gone": 1 })] {
		let answer = server.ask("wait", json!({ "device": "b", "known": known }));
		assert_eq!(answer, json!({ "a": 3 }));
	}
	assert!(asked.elapsed() < Duration::from_secs(5));
}

#[test]
fn waiting_ends_when_nothing_happens() {
	let server = Running::start(tempfile::tempdir().unwrap(), Duration::from_millis(200));
	let answer = server.ask("wait", json!({ "device": "b", "known": {} }));
	assert_eq!(answer, json!({}));
}

#[test]
fn nothing_is_told_or_changed_without_the_password() {
	let server = Running::new();
	for password in ["", "wrong", "correct horse batterx"] {
		for path in ["devices", "pull", "push", "wait", "nonsense"] {
			let (status, _) = server.ask_as(password, path, push("a", 1, &[change("x", 1)]));
			assert_eq!(status, 401, "{path} with {password:?}");
		}
	}
	assert_eq!(server.ask("devices", json!({})), json!({}));
}

#[test]
fn a_request_that_makes_no_sense_changes_nothing() {
	let server = Running::new();
	let half =
		json!({ "device": "a", "seq": 1, "changes": [change("x", 1), ["habits"]], "retired": [] });
	assert_eq!(server.ask_as(PASSWORD, "push", half).0, 400);
	assert_eq!(server.ask_as(PASSWORD, "nonsense", json!({})).0, 404);
	assert_eq!(server.ask("devices", json!({})), json!({}));
}

#[test]
fn what_was_published_outlives_the_server() {
	let mut first = Running::new();
	first.ask("push", push("a", 1, &[change("x", 1)]));
	let directory = first.directory.take().unwrap();
	drop(first);
	let second = Running::start(directory, Duration::from_secs(1));
	assert_eq!(
		second.ask("pull", json!({ "device": "a", "after": 0 })),
		json!([change("x", 1)])
	);
}

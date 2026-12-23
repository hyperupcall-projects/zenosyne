//! Sync with the Zenosyne sync server (`sync-server`), where an edit reaches
//! the other devices as soon as it is made.
//!
//! Nothing is asked every few seconds. Two threads wait for a reason to:
//!
//! - one keeps a request open that the server answers once another device has
//!   published something ([`Client::wait`]);
//! - one is told by the file system when any process writes to the database
//!   ([`crate::local_changes::Watch`]).
//!
//! Either only rings a [`Bell`]. What follows is the whole exchange, the same
//! as with any server, which works out for itself what each side is missing.
//! So a ring too many costs little, and one that was lost, with a connection
//! that died, costs only time: until the open request is asked again.
use std::{
	io,
	path::{Path, PathBuf},
	sync::{Arc, Condvar, Mutex, PoisonError, Weak},
	time::{Duration, SystemTime},
};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

use super::Exchanged;
use super::cells::{Cell, Key};
use super::store::{self, Devices, Incoming, Outgoing, Plan, Published, other, parse_seen};

/// How long one request may take, and one that can carry everything.
const PATIENCE: Duration = Duration::from_secs(30);
const LONG_PATIENCE: Duration = Duration::from_secs(600);
/// How long to wait for news. Longer than the server holds the request.
const NEWS_PATIENCE: Duration = Duration::from_secs(40);
/// How long to wait before trying again after a failure.
const RETRY: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 5_000 });
/// How long to wait after a write for more like it. Edits made together go
/// together, and a long import does not have every row of it looked at.
const SETTLE: Duration = Duration::from_millis(200);
/// How often to look at the clock while there is nothing to do. No request is
/// made for it.
const LOOK: Duration = Duration::from_secs(5);
/// How much longer than that it has to have been for the device to have slept.
const SLEPT: Duration = Duration::from_secs(10);

/// Table, row key, field, life, time, value, seen, `seq`.
type Change = (
	String,
	String,
	String,
	i64,
	i64,
	Option<String>,
	Option<String>,
	i64,
);

/// The requests the server takes. See `sync-server/src/lib.rs`.
pub(super) struct Client {
	url: String,
	password: String,
	agent: ureq::Agent,
}

impl Client {
	pub(super) fn new(url: &str, password: &str) -> Self {
		Self {
			url: url.trim_end_matches('/').to_owned(),
			password: password.to_owned(),
			agent: ureq::Agent::config_builder()
				.http_status_as_error(false)
				.timeout_connect(Some(Duration::from_secs(15)))
				.build()
				.into(),
		}
	}

	fn ask<T: DeserializeOwned>(
		&self,
		path: &str,
		question: impl Serialize,
		patience: Duration,
	) -> io::Result<T> {
		let mut answer = self
			.agent
			.post(format!("{}/v1/{path}", self.url))
			.config()
			.timeout_global(Some(patience))
			.build()
			.header("Authorization", format!("Bearer {}", self.password))
			.send_json(question)
			.map_err(other)?;
		let status = answer.status();
		// A first download carries everything, more than ureq takes by itself.
		let body = answer.body_mut().with_config().limit(1 << 30);
		match status.as_u16() {
			200 => body
				.read_json()
				.map_err(|_| other("this is not a Zenosyne sync server")),
			401 => Err(other("the server did not accept the password")),
			404 | 405 => Err(other("this is not a Zenosyne sync server")),
			_ => {
				let text = body.read_to_string().unwrap_or_default();
				Err(other(format!("the server answered {status}: {text}")))
			}
		}
	}

	/// How far each device has published.
	pub(super) fn devices(&self) -> io::Result<Devices> {
		self.ask("devices", json!({}), PATIENCE)
	}

	/// The same, once a device other than `device` has published something
	/// that is not in `known`, or after a while.
	fn wait(&self, device: &str, known: &Devices) -> io::Result<Devices> {
		let question = json!({ "device": device, "known": known });
		self.ask("wait", question, NEWS_PATIENCE)
	}

	/// Reads what `plan` asks for.
	fn fetch(&self, server: Devices, plan: &Plan) -> io::Result<Incoming> {
		let mut published = Vec::new();
		for (device, after) in &plan.after {
			// What is published from here on is for the next time.
			let up_to = server.get(device).copied().unwrap_or(0);
			let mut after = *after;
			while after < up_to {
				let question = json!({ "device": device, "after": after });
				let page: Vec<Change> = self.ask("pull", question, LONG_PATIENCE)?;
				let Some(last) = page.last() else {
					break;
				};
				after = last.7;
				for (table, key, field, life, hlc, value, seen, seq) in page {
					if seq <= up_to {
						published.push(Published {
							device: device.clone(),
							seq,
							key: (table, key, field),
							cell: Cell {
								life,
								hlc,
								value,
								seen: parse_seen(seen.as_deref()),
							},
						});
					}
				}
			}
		}
		Ok(Incoming {
			server,
			published,
			// This server never had any other format.
			legacy: Vec::new(),
		})
	}

	/// Sends `outgoing`, of which the server stores all or nothing.
	fn publish(&self, outgoing: &Outgoing) -> io::Result<()> {
		let changes: Vec<_> = outgoing
			.cells
			.iter()
			.map(|((table, key, field), cell, seq)| {
				let seen = (!cell.seen.is_empty()).then(|| json!(cell.seen).to_string());
				let Cell { life, hlc, .. } = cell;
				(table, key, field, life, hlc, &cell.value, seen, seq)
			})
			.collect();
		let retired: &Vec<Key> = &outgoing.retired;
		let question = json!({
			"device": outgoing.device,
			"seq": outgoing.seq,
			"changes": changes,
			"retired": retired,
		});
		self.ask("push", question, LONG_PATIENCE)
	}
}

/// What has happened since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rung {
	/// Another device published something, or the server went away.
	news: bool,
	/// Some process wrote to the database.
	written: bool,
}

#[derive(Default)]
struct Bell {
	rung: Mutex<Rung>,
	heard: Condvar,
}

impl Bell {
	fn ring(&self, what: impl FnOnce(&mut Rung)) {
		what(&mut self.rung.lock().unwrap_or_else(PoisonError::into_inner));
		self.heard.notify_all();
	}

	/// Waits for a ring, for up to `at_most`, and takes it.
	fn wait(&self, at_most: Duration) -> Rung {
		let rung = self.rung.lock().unwrap_or_else(PoisonError::into_inner);
		let (mut rung, _) = self
			.heard
			.wait_timeout_while(rung, at_most, |rung| *rung == Rung::default())
			.unwrap_or_else(PoisonError::into_inner);
		std::mem::take(&mut rung)
	}
}

/// Rings when the database is written to, for as long as there is a bell.
fn watch_database(path: PathBuf, bell: Weak<Bell>) -> io::Result<()> {
	std::thread::Builder::new()
		.name("zenosyne-sync-watch".into())
		.spawn(move || {
			let mut watch = crate::local_changes::Watch::new(&path);
			loop {
				let written = watch.wait(LOOK);
				let Some(bell) = bell.upgrade() else {
					return;
				};
				if written {
					bell.ring(|rung| rung.written = true);
				}
			}
		})
		.map(drop)
}

/// Every device but this one.
fn others(device: &str, mut devices: Devices) -> Devices {
	devices.remove(device);
	devices
}

/// An open request for news. Its answer is ignored once this is dropped.
struct Listening {
	/// What the others are known to have published.
	known: Devices,
	_wanted: Arc<()>,
}

impl Listening {
	fn start(
		client: &Arc<Client>,
		device: String,
		known: Devices,
		bell: &Arc<Bell>,
	) -> io::Result<Self> {
		let wanted = Arc::new(());
		let still = Arc::downgrade(&wanted);
		let (client, bell) = (Arc::clone(client), Arc::downgrade(bell));
		let expected = known.clone();
		std::thread::Builder::new()
			.name("zenosyne-sync-news".into())
			.spawn(move || {
				loop {
					let answer = client.wait(&device, &expected);
					let (Some(_), Some(bell)) = (still.upgrade(), bell.upgrade()) else {
						return;
					};
					if answer.is_ok_and(|devices| others(&device, devices) == expected) {
						continue;
					}
					// News, or no server: the exchange finds out which.
					bell.ring(|rung| rung.news = true);
					return;
				}
			})?;
		Ok(Self {
			known,
			_wanted: wanted,
		})
	}
}

/// One exchange with the server: reads what is new, merges it, and sends what
/// the server does not have. Interrupted anywhere, the next one carries on.
/// Also returns this device's name and what the others have published.
fn exchange(client: &Client, path: &Path) -> io::Result<(Exchanged, String, Devices)> {
	let devices = client.devices()?;
	let plan = store::plan(path, &client.url, &devices)?;
	let incoming = client.fetch(devices.clone(), &plan)?;
	let received = store::receive(path, &client.url, &plan, incoming)?;
	let outgoing = store::outgoing(path)?;
	if plan.join || !outgoing.is_empty() {
		client.publish(&outgoing)?;
		store::sent(path, &outgoing)?;
	}
	let exchanged = Exchanged {
		received,
		sent: outgoing.rows(),
	};
	let known = others(&outgoing.device, devices);
	Ok((exchanged, outgoing.device, known))
}

/// Why the wait for a reason to exchange ended.
#[derive(Debug, PartialEq, Eq)]
enum Reason {
	News,
	Edit,
	/// The device was asleep, or this process frozen, as Android does to apps
	/// in the background. Open connections are likely dead.
	Woke,
	/// Another server was chosen.
	NotChosen,
}

fn reason(path: &Path, bell: &Bell, chosen: &impl Fn() -> bool) -> io::Result<Reason> {
	loop {
		let before = SystemTime::now();
		let rung = bell.wait(LOOK);
		if before.elapsed().is_ok_and(|passed| passed > LOOK + SLEPT) {
			return Ok(Reason::Woke);
		}
		if rung.news {
			return Ok(Reason::News);
		}
		if rung.written {
			std::thread::sleep(SETTLE);
		}
		// Settings are in the database too. Looked at now and then without a
		// ring as well, for where files cannot be watched.
		if !chosen() {
			return Ok(Reason::NotChosen);
		}
		if store::edited(path)? {
			return Ok(Reason::Edit);
		}
	}
}

/// Keeps this device in step with the server at `url` for as long as `chosen`
/// says that it is the one to use, and tells `report` how each exchange went.
pub(super) fn run(
	path: &Path,
	url: &str,
	password: &str,
	chosen: impl Fn() -> bool,
	report: impl Fn(io::Result<&Exchanged>),
) -> io::Result<()> {
	let client = Arc::new(Client::new(url, password));
	let bell = Arc::new(Bell::default());
	watch_database(path.to_owned(), Arc::downgrade(&bell))?;
	let mut listening: Option<Listening> = None;
	while chosen() {
		// Whether or not the server answers, edits keep the time they had.
		store::capture_local(path)?;
		match exchange(&client, path) {
			Ok((exchanged, device, known)) => {
				report(Ok(&exchanged));
				if listening.as_ref().is_none_or(|open| open.known != known) {
					listening = Some(Listening::start(&client, device, known, &bell)?);
				}
			}
			Err(error) => {
				report(Err(error));
				listening = None;
				std::thread::sleep(RETRY);
				continue;
			}
		}
		match reason(path, &bell, &chosen)? {
			Reason::News | Reason::Woke => listening = None,
			Reason::Edit => {}
			Reason::NotChosen => break,
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::super::tests::{database, notepad, write_notepad};
	use super::*;
	use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
	use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
	use std::time::Instant;
	use zenosyne_sync_server::Server;

	const PASSWORD: &str = "correct horse battery";

	/// A server, and the line to it, which can be cut and joined again. Its
	/// port stays the same, also for another server.
	struct Line {
		url: String,
		server: Arc<Mutex<Option<SocketAddr>>>,
		open: Arc<Mutex<Vec<TcpStream>>>,
	}

	impl Line {
		fn new() -> Self {
			let port = TcpListener::bind("127.0.0.1:0").unwrap();
			let line = Self {
				url: format!("http://{}", port.local_addr().unwrap()),
				server: Arc::default(),
				open: Arc::default(),
			};
			let (server, open) = (Arc::clone(&line.server), Arc::clone(&line.open));
			std::thread::spawn(move || {
				for device in port.incoming().flatten() {
					// Held until this connection is among those `cut` ends.
					let server = server.lock().unwrap();
					let Some(address) = *server else {
						continue;
					};
					let to_server = TcpStream::connect(address).unwrap();
					for (from, to) in [(&device, &to_server), (&to_server, &device)] {
						let (mut from, mut to) =
							(from.try_clone().unwrap(), to.try_clone().unwrap());
						std::thread::spawn(move || {
							let _ = io::copy(&mut from, &mut to);
							let _ = to.shutdown(Shutdown::Both);
						});
					}
					open.lock().unwrap().extend([device, to_server]);
				}
			});
			line
		}

		/// Starts a server that knows nothing yet, and joins the line to it.
		fn join_new_server(&self) -> SocketAddr {
			let directory = tempfile::tempdir().unwrap();
			let server = Server::open(
				&directory.path().join("sync.sqlite3"),
				"127.0.0.1:0",
				PASSWORD,
			)
			.unwrap();
			let address = server.address().unwrap();
			std::thread::spawn(move || {
				server.run();
				drop(directory);
			});
			self.join(address);
			address
		}

		fn join(&self, address: SocketAddr) {
			*self.server.lock().unwrap() = Some(address);
		}

		fn cut(&self) {
			// No new one until those there were are gone.
			let mut server = self.server.lock().unwrap();
			*server = None;
			for end in self.open.lock().unwrap().drain(..) {
				let _ = end.shutdown(Shutdown::Both);
			}
		}
	}

	/// A device that syncs until dropped.
	struct Device {
		path: PathBuf,
		chosen: Arc<AtomicBool>,
		exchanges: Arc<AtomicUsize>,
		thread: Option<std::thread::JoinHandle<io::Result<()>>>,
		_directory: tempfile::TempDir,
	}

	impl Device {
		fn start(url: &str) -> Self {
			let (directory, path) = database();
			let chosen = Arc::new(AtomicBool::new(true));
			let exchanges = Arc::new(AtomicUsize::new(0));
			let thread = {
				let (path, url) = (path.clone(), url.to_owned());
				let (chosen, exchanges) = (Arc::clone(&chosen), Arc::clone(&exchanges));
				std::thread::spawn(move || {
					run(
						&path,
						&url,
						PASSWORD,
						|| chosen.load(Ordering::Acquire),
						|result| {
							if result.is_ok() {
								exchanges.fetch_add(1, Ordering::AcqRel);
							}
						},
					)
				})
			};
			Self {
				path,
				chosen,
				exchanges,
				thread: Some(thread),
				_directory: directory,
			}
		}

		fn exchanges(&self) -> usize {
			self.exchanges.load(Ordering::Acquire)
		}
	}

	impl Drop for Device {
		fn drop(&mut self) {
			self.chosen.store(false, Ordering::Release);
			if let Some(thread) = self.thread.take() {
				let _ = thread.join();
			}
		}
	}

	/// How long it took for `done` to hold.
	fn until(what: &str, done: impl Fn() -> bool) -> Duration {
		let start = Instant::now();
		while !done() {
			assert!(start.elapsed() < Duration::from_secs(30), "{what}");
			std::thread::sleep(Duration::from_millis(10));
		}
		start.elapsed()
	}

	#[test]
	fn an_edit_reaches_the_other_device_without_anyone_asking_for_it() {
		let line = Line::new();
		line.join_new_server();
		let (a, b) = (Device::start(&line.url), Device::start(&line.url));
		until("both connect", || a.exchanges() > 0 && b.exchanges() > 0);

		// Quicker than anything that looks every few seconds could be.
		write_notepad(&a.path, "milk");
		let there = until("milk arrives", || notepad(&b.path) == "milk");
		write_notepad(&b.path, "milk and bread");
		let back = until("bread arrives", || notepad(&a.path) == "milk and bread");
		assert!(there < LOOK && back < LOOK, "{there:?} {back:?}");

		// And then it is quiet, though both went on writing for a moment.
		std::thread::sleep(Duration::from_secs(1));
		let before = (a.exchanges(), b.exchanges());
		std::thread::sleep(LOOK + Duration::from_secs(1));
		assert_eq!((a.exchanges(), b.exchanges()), before);
	}

	#[test]
	fn edits_made_while_the_server_is_away_arrive_once_it_is_back() {
		let line = Line::new();
		let server = line.join_new_server();
		let (a, b) = (Device::start(&line.url), Device::start(&line.url));
		write_notepad(&a.path, "milk");
		until("milk arrives", || notepad(&b.path) == "milk");
		line.cut();
		write_notepad(&a.path, "bread");
		std::thread::sleep(Duration::from_millis(500));
		assert_eq!(notepad(&b.path), "milk");
		line.join(server);
		until("bread arrives", || notepad(&b.path) == "bread");

		// A server that lost everything is given it again, and a device that
		// is new finds it there.
		line.cut();
		line.join_new_server();
		until("the server is filled", || {
			let devices = Client::new(&line.url, PASSWORD).devices();
			devices.is_ok_and(|devices| devices.len() == 2)
		});
		let late = Device::start(&line.url);
		until("the late device catches up", || {
			notepad(&late.path) == "bread"
		});
	}

	#[test]
	fn a_server_that_is_not_the_one_asked_for_is_told_apart() {
		let server = Line::new();
		server.join_new_server();
		assert!(Client::new(&server.url, PASSWORD).devices().is_ok());
		let error = |url: &str, password: &str| {
			let error = Client::new(url, password).devices().unwrap_err();
			error.to_string()
		};
		assert!(error(&server.url, "wrong").contains("did not accept the password"));
		let elsewhere = format!("{}/elsewhere", server.url);
		assert!(error(&elsewhere, PASSWORD).contains("not a Zenosyne sync server"));
	}
}

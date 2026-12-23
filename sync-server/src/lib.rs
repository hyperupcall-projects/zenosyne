//! Keeps what each device has changed, gives it to the others, and tells them
//! as soon as there is something new.
//!
//! The server never decides between two versions. Each device writes only
//! under its own name, and the devices merge what they read (see
//! `zenosyne_core::database_sync`). So nothing here depends on what is synced.
//!
//! Every request is a `POST` with JSON, and the password as a bearer token:
//!
//! - `/v1/devices`: the last `seq` each device has published.
//! - `/v1/pull`: one device's changes after a `seq`, in order, a page at a time.
//! - `/v1/push`: stores and deletes changes of one device, all of them or none.
//! - `/v1/wait`: like `/v1/devices`, but answered only once another device has
//!   published something the asking one does not know of, or after [`HOLD`].
//!
//! TLS is left to a proxy in front, such as `tailscale serve`.
use std::{
	collections::BTreeMap,
	io::{self, Read},
	net::SocketAddr,
	path::Path,
	sync::{
		Arc, Condvar, Mutex, MutexGuard, PoisonError,
		atomic::{AtomicUsize, Ordering},
	},
	time::{Duration, Instant},
};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tiny_http::{Header, Method, Request, Response};

/// How long `/v1/wait` is held when nothing happens. A device whose connection
/// died without a word, as when a phone changes networks, notices no sooner.
pub const HOLD: Duration = Duration::from_secs(25);
/// How many changes one answer to `/v1/pull` holds.
pub const PAGE: usize = 10_000;
/// The largest request, in bytes. A first upload carries everything.
const LARGEST: u64 = 256 * 1024 * 1024;
/// Requests answered at once. Each device has one waiting and at most one more.
const AT_ONCE: usize = 128;

const SCHEMA: &str = "
PRAGMA journal_mode=WAL;
PRAGMA synchronous=FULL;
CREATE TABLE IF NOT EXISTS devices(device TEXT PRIMARY KEY, seq INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS changes(
	device TEXT NOT NULL, table_name TEXT NOT NULL, row_key TEXT NOT NULL, field TEXT NOT NULL,
	life INTEGER NOT NULL, hlc INTEGER NOT NULL, value TEXT, seen TEXT, seq INTEGER NOT NULL,
	PRIMARY KEY(device, table_name, row_key, field)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS changes_seq ON changes(device, seq);
";

/// The last `seq` each device has published.
pub type Devices = BTreeMap<String, i64>;

/// Table, row key, field, life, time, value, seen, `seq`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
struct Change(
	String,
	String,
	String,
	i64,
	i64,
	Option<String>,
	Option<String>,
	i64,
);

#[derive(Deserialize)]
struct Pull {
	device: String,
	after: i64,
}

#[derive(Deserialize)]
struct Push {
	device: String,
	seq: i64,
	changes: Vec<Change>,
	/// Table, row key and field of changes that are no longer needed.
	retired: Vec<(String, String, String)>,
}

#[derive(Deserialize)]
struct Wait {
	/// Who is asking. Its own changes are not news to it.
	device: String,
	known: Devices,
}

fn devices(db: &Connection) -> rusqlite::Result<Devices> {
	db.prepare_cached("SELECT device,seq FROM devices")?
		.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
		.collect()
}

fn pull(db: &Connection, pull: &Pull) -> rusqlite::Result<Vec<Change>> {
	db.prepare_cached(
		"SELECT table_name,row_key,field,life,hlc,value,seen,seq FROM changes WHERE device=?1 AND seq>?2 ORDER BY seq LIMIT ?3",
	)?
	.query_map(params![pull.device, pull.after, PAGE as i64], |row| {
		Ok(Change(
			row.get(0)?,
			row.get(1)?,
			row.get(2)?,
			row.get(3)?,
			row.get(4)?,
			row.get(5)?,
			row.get(6)?,
			row.get(7)?,
		))
	})?
	.collect()
}

fn push(db: &mut Connection, push: &Push) -> rusqlite::Result<()> {
	let tx = db.transaction()?;
	{
		let mut delete = tx.prepare_cached(
			"DELETE FROM changes WHERE device=?1 AND table_name=?2 AND row_key=?3 AND field=?4",
		)?;
		for (table, key, field) in &push.retired {
			delete.execute(params![push.device, table, key, field])?;
		}
		let mut write = tx.prepare_cached(
			"INSERT OR REPLACE INTO changes(device,table_name,row_key,field,life,hlc,value,seen,seq) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
		)?;
		for Change(table, key, field, life, hlc, value, seen, seq) in &push.changes {
			write.execute(params![
				push.device,
				table,
				key,
				field,
				life,
				hlc,
				value,
				seen,
				seq
			])?;
		}
		tx.execute(
			"INSERT OR REPLACE INTO devices(device,seq) VALUES(?1,?2)",
			params![push.device, push.seq],
		)?;
	}
	tx.commit()
}

/// Whether the two agree on every device but `asking`.
fn same_others(asking: &str, a: &Devices, b: &Devices) -> bool {
	let others = |devices: &Devices| {
		devices
			.iter()
			.filter(|(device, _)| *device != asking)
			.map(|(device, seq)| (device.clone(), *seq))
			.collect::<Vec<_>>()
	};
	others(a) == others(b)
}

/// Compares without stopping at the first difference, whose place would show
/// in the time it takes.
fn same(given: &str, expected: &str) -> bool {
	let differences = given
		.bytes()
		.zip(expected.bytes())
		.fold(0, |all, (a, b)| all | (a ^ b));
	given.len() == expected.len() && differences == 0
}

/// An answer that is not the one asked for: its status and what is wrong.
type Refusal = (u16, String);

fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, Refusal> {
	serde_json::from_slice(body).map_err(|error| (400, error.to_string()))
}

fn failed(error: impl std::fmt::Display) -> Refusal {
	(500, error.to_string())
}

struct Shared {
	db: Mutex<Connection>,
	/// Rung after every push.
	pushed: Condvar,
	password: String,
	hold: Duration,
	busy: AtomicUsize,
}

impl Shared {
	fn db(&self) -> MutexGuard<'_, Connection> {
		self.db.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Holds on until another device than the asking one has something it does
	/// not know of. Whatever happened between its last look and this one
	/// counts, so nothing is missed.
	fn wait(&self, wait: &Wait) -> rusqlite::Result<Devices> {
		let until = Instant::now() + self.hold;
		let mut db = self.db();
		loop {
			let now = devices(&db)?;
			let left = until.saturating_duration_since(Instant::now());
			if left.is_zero() || !same_others(&wait.device, &now, &wait.known) {
				return Ok(now);
			}
			db = self
				.pushed
				.wait_timeout(db, left)
				.unwrap_or_else(PoisonError::into_inner)
				.0;
		}
	}

	fn answer(&self, path: &str, body: &[u8]) -> Result<String, Refusal> {
		fn write(value: &impl Serialize) -> Result<String, Refusal> {
			serde_json::to_string(value).map_err(failed)
		}
		match path {
			"/v1/devices" => write(&devices(&self.db()).map_err(failed)?),
			"/v1/pull" => write(&pull(&self.db(), &read(body)?).map_err(failed)?),
			"/v1/push" => {
				let changes = read(body)?;
				push(&mut self.db(), &changes).map_err(failed)?;
				self.pushed.notify_all();
				write(&())
			}
			"/v1/wait" => write(&self.wait(&read(body)?).map_err(failed)?),
			_ => Err((404, "no such request".into())),
		}
	}

	fn allowed(&self, request: &Request) -> bool {
		request.headers().iter().any(|header| {
			header.field.equiv("Authorization")
				&& header
					.value
					.as_str()
					.strip_prefix("Bearer ")
					.is_some_and(|given| same(given, &self.password))
		})
	}

	fn handle(&self, request: &mut Request) -> Result<String, Refusal> {
		if !self.allowed(request) {
			return Err((401, "wrong password".into()));
		}
		if *request.method() != Method::Post {
			return Err((405, "use POST".into()));
		}
		if request
			.body_length()
			.is_some_and(|size| size as u64 > LARGEST)
		{
			return Err((413, "too large".into()));
		}
		let mut body = Vec::new();
		request
			.as_reader()
			.take(LARGEST)
			.read_to_end(&mut body)
			.map_err(|error| (400, error.to_string()))?;
		self.answer(request.url(), &body)
	}
}

fn respond(request: Request, result: Result<String, Refusal>) {
	let (status, text) = match result {
		Ok(text) => (200, text),
		Err((status, error)) => {
			// A wrong password is worth a line too: it may be someone else's.
			eprintln!("{} answered with {status}: {error}", request.url());
			(status, serde_json::json!({ "error": error }).to_string())
		}
	};
	let json = Header::from_bytes("Content-Type", "application/json").expect("a valid header");
	// A device that did not get this asks again.
	let _ = request.respond(
		Response::from_string(text)
			.with_status_code(status)
			.with_header(json),
	);
}

/// A server that is ready to run.
pub struct Server {
	http: Arc<tiny_http::Server>,
	shared: Arc<Shared>,
}

impl Server {
	/// Opens the database at `path`, making it if there is none, and listens
	/// on `address`.
	pub fn open(path: &Path, address: &str, password: &str) -> io::Result<Self> {
		if password.is_empty() {
			return Err(io::Error::other("the password is empty"));
		}
		let db = Connection::open(path)
			.and_then(|db| db.execute_batch(SCHEMA).map(|()| db))
			.map_err(io::Error::other)?;
		Ok(Self {
			http: Arc::new(tiny_http::Server::http(address).map_err(io::Error::other)?),
			shared: Arc::new(Shared {
				db: Mutex::new(db),
				pushed: Condvar::new(),
				password: password.to_owned(),
				hold: HOLD,
				busy: AtomicUsize::new(0),
			}),
		})
	}

	/// Holds `/v1/wait` for `hold` instead of [`HOLD`].
	pub fn holding(mut self, hold: Duration) -> Self {
		if let Some(shared) = Arc::get_mut(&mut self.shared) {
			shared.hold = hold;
		}
		self
	}

	pub fn address(&self) -> Option<SocketAddr> {
		self.http.server_addr().to_ip()
	}

	/// Makes [`Self::run`] return, on whichever thread it runs.
	pub fn stopper(&self) -> impl Fn() + Send + Sync + use<> {
		let http = Arc::clone(&self.http);
		move || http.unblock()
	}

	/// Answers requests until stopped. Each has a thread of its own, as most
	/// do nothing but wait.
	pub fn run(self) {
		for mut request in self.http.incoming_requests() {
			let shared = Arc::clone(&self.shared);
			if shared.busy.fetch_add(1, Ordering::AcqRel) >= AT_ONCE {
				shared.busy.fetch_sub(1, Ordering::AcqRel);
				respond(request, Err((503, "too many requests at once".into())));
				continue;
			}
			std::thread::spawn(move || {
				let result = shared.handle(&mut request);
				respond(request, result);
				shared.busy.fetch_sub(1, Ordering::AcqRel);
			});
		}
	}
}

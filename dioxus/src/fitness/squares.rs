//! Squares of the map that are on their way.
//!
//! On Android the web view hands its requests over one at a time, and waits for
//! each answer before the next. A tap is a request too, and the page stands still
//! until it is answered. So no request for a square may wait for a server: it is
//! answered at once, if only with "not yet", and the map is told when to ask again.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc::UnboundedSender;

/// A picture, or nothing where the map has none.
pub type Found = Result<Option<Vec<u8>>, String>;

/// What was asked for by the last part of its address, and what came of it once
/// something has.
#[derive(Clone)]
pub struct Squares {
	asked: Arc<Mutex<HashMap<String, Option<Found>>>>,
	/// Says which one has come.
	tell: UnboundedSender<String>,
}

impl Squares {
	pub fn new(tell: UnboundedSender<String>) -> Self {
		Self {
			asked: Arc::default(),
			tell,
		}
	}

	/// The square, if it has come since it was asked for.
	pub fn take(&self, key: &str) -> Option<Found> {
		let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
		// One that is still on its way stays asked for.
		asked.get(key)?.as_ref()?;
		asked.remove(key).flatten()
	}

	/// Gets the square on a thread of its own, unless that is being done already.
	pub fn ask(&self, key: String, get: impl FnOnce() -> Found + Send + 'static) {
		{
			let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
			if asked.contains_key(&key) {
				return;
			}
			asked.insert(key.clone(), None);
		}
		let Self { asked, tell } = self.clone();
		tokio::task::spawn_blocking(move || {
			let found = catch_unwind(AssertUnwindSafe(get))
				.unwrap_or_else(|_| Err("getting the square failed".into()));
			asked
				.lock()
				.unwrap_or_else(PoisonError::into_inner)
				.insert(key.clone(), Some(found));
			// Nobody listens once the page is closed.
			let _ = tell.send(key);
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::mpsc;
	use std::time::Duration;

	#[test]
	fn a_slow_server_keeps_nobody_waiting() {
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		runtime.block_on(async {
			let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
			let squares = Squares::new(tell);
			let (answer, server) = mpsc::channel::<Found>();
			assert_eq!(squares.take("humanitarian/1/0/0"), None);
			// This comes back though the server has not answered.
			squares.ask("humanitarian/1/0/0".into(), move || server.recv().unwrap());
			assert_eq!(squares.take("humanitarian/1/0/0"), None);
			// Asking again does not get it twice.
			squares.ask("humanitarian/1/0/0".into(), || panic!("asked for twice"));
			assert!(told.try_recv().is_err());

			answer.send(Ok(Some(vec![1, 2]))).unwrap();
			let key = tokio::time::timeout(Duration::from_secs(10), told.recv())
				.await
				.expect("the map is told")
				.unwrap();
			assert_eq!(key, "humanitarian/1/0/0");
			assert_eq!(squares.take(&key), Some(Ok(Some(vec![1, 2]))));
			assert_eq!(squares.take(&key), None, "it is handed over once");
		});
	}

	#[test]
	fn one_that_fails_can_be_asked_for_again() {
		let runtime = tokio::runtime::Builder::new_current_thread()
			.build()
			.unwrap();
		runtime.block_on(async {
			let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
			let squares = Squares::new(tell);
			squares.ask("offline/1/0/0".into(), || panic!("a broken map file"));
			let key = told.recv().await.unwrap();
			assert!(matches!(squares.take(&key), Some(Err(_))));
			squares.ask(key.clone(), || Ok(None));
			assert_eq!(told.recv().await.as_deref(), Some(key.as_str()));
			assert_eq!(squares.take(&key), Some(Ok(None)));
		});
	}
}

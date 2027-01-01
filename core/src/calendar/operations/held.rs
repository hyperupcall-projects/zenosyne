//! For tests: keeps Google's simulated answer to a new task back until the test
//! gives it, so that what a view shows meanwhile can be looked at.

use super::*;

static HELD: Mutex<Vec<(String, Vec<Write>)>> = Mutex::new(Vec::new());

/// The writes for one title, unanswered until [`answer`](Self::answer).
#[doc(hidden)]
pub struct Held(String);

/// Leaves every write for an item called `title` unanswered from now on. Only
/// test storage has simulated answers, so nothing else can be held.
#[doc(hidden)]
pub fn hold(title: &str) -> Held {
	assert!(crate::config::isolated(), "only tests hold writes");
	HELD.lock().unwrap().push((title.to_owned(), Vec::new()));
	Held(title.to_owned())
}

/// Hands `write` back unless it is held.
pub(super) fn keep(write: Write) -> Option<Write> {
	let mut held = HELD.lock().unwrap();
	match held
		.iter_mut()
		.find(|(title, _)| write.label.contains(&format!("“{title}”")))
	{
		Some((_, writes)) => {
			writes.push(write);
			None
		}
		None => Some(write),
	}
}

impl Held {
	/// Answers every write held so far, as Google does when it takes them or,
	/// with an error, when it can't be reached. Returns how many there were.
	pub fn answer(&self, outcome: Result<(), &str>) -> usize {
		let path = task_db::path().unwrap();
		let writes: Vec<Write> = HELD
			.lock()
			.unwrap()
			.iter_mut()
			.filter(|(title, _)| *title == self.0)
			.flat_map(|(_, writes)| std::mem::take(writes))
			.collect();
		let count = writes.len();
		for write in writes {
			send_in(&path, write, |job| {
				outcome?;
				// A Google Task gets an ID of Google's own.
				Ok(match job {
					Job::CreateTask { task, .. } => {
						let local = ids::bare_task(&task.id).to_owned();
						let remote = format!("google-{local}");
						Some(Mapping::Identity(local, remote, task.calendar_id))
					}
					_ => None,
				})
			})
			.unwrap();
		}
		count
	}
}

impl Drop for Held {
	fn drop(&mut self) {
		if let Ok(mut held) = HELD.lock() {
			held.retain(|(title, _)| *title != self.0);
		}
	}
}

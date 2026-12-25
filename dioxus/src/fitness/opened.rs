//! One workout with its route, read when somebody looks at it.

use std::sync::Arc;

use dioxus::prelude::*;
use zenosyne_core::fitness::series::{self, Chart};
use zenosyne_core::fitness::{Track, Workout};

use super::{ScreenHead, Tracker};
use crate::editor::worker;

#[derive(Debug, PartialEq)]
pub struct Opened {
	pub workout: Workout,
	pub track: Track,
	/// The charts it has enough for.
	pub charts: Vec<Chart>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Found {
	Loading,
	/// It was deleted, here or on another device.
	Missing,
	Failed(String),
	Here(Arc<Opened>),
}

/// Reads the workout, and again after every change to the database.
pub fn use_opened(id: &str) -> Signal<Found> {
	let tracker = use_context::<Tracker>();
	let id = use_hook(|| CopyValue::new(id.to_owned()));
	let mut found = use_signal(|| Found::Loading);
	use_resource(move || {
		let _ = tracker.data.read();
		let store = tracker.store.read().clone();
		let id = id.peek().clone();
		async move {
			let read = worker(move || {
				let Some(workout) = store.workout(&id)? else {
					return Ok(Found::Missing);
				};
				let track = store.track(&id)?;
				let charts = series::charts(&track);
				Ok(Found::Here(Arc::new(Opened {
					workout,
					track,
					charts,
				})))
			})
			.await
			.unwrap_or_else(Found::Failed);
			if *found.peek() != read {
				found.set(read);
			}
		}
	});
	found
}

/// What a screen says while it has no workout to show.
pub fn waiting(found: &Found, title: &str) -> Element {
	let text = match found {
		Found::Loading => "Loading…",
		Found::Missing => "This workout was deleted.",
		Found::Failed(message) => message.as_str(),
		Found::Here(_) => "",
	};
	let failed = matches!(found, Found::Failed(_));
	rsx! {
		ScreenHead { title }
		div { class: "food-body",
			p {
				class: if failed { "error-text" } else { "hint" },
				role: if failed { "alert" } else { "status" },
				"{text}"
			}
		}
	}
}

//! Stand-ins for the Fitness Tracker's screens that are NOT WRITTEN YET, so
//! that the rest builds. Give each module here a file of its own, declare it
//! in `mod.rs`, and delete it from here. Nothing in here may be released.

use dioxus::prelude::*;

use super::{ScreenHead, Tracker};

fn missing(title: &str) -> Element {
	rsx! {
		ScreenHead { title }
		div { class: "food-body", p { class: "hint", "This screen is not written yet." } }
	}
}

pub mod activities {
	use super::*;
	use zenosyne_core::fitness::{Activity, IntervalSet};

	#[component]
	pub fn List() -> Element {
		missing("Activities")
	}
	#[component]
	pub fn Edit(activity: Activity) -> Element {
		missing(&activity.name)
	}
	#[component]
	pub fn Sets() -> Element {
		missing("Intervals")
	}
	#[component]
	pub fn SetEdit(set: IntervalSet) -> Element {
		missing(&set.name)
	}
}

pub mod files {
	use super::*;

	pub fn import_routes(tracker: Tracker) {
		tracker.fail("Importing GPX files is not written yet.");
	}
}

pub mod settings {
	use super::*;

	#[derive(Clone, Copy, PartialEq, Eq, Debug)]
	pub enum Page {
		Recording,
		Heart,
		Osm,
		Steps,
	}
	#[component]
	pub fn Settings() -> Element {
		rsx! { p { class: "hint", "The settings are not written yet." } }
	}
	#[component]
	pub fn Screen(page: Page) -> Element {
		let _ = page;
		missing("Settings")
	}
	pub fn count_steps(tracker: Tracker, on: bool) {
		spawn(async move {
			if on
				&& !super::super::device::allow("steps")
					.await
					.is_ok_and(|answer| answer.granted)
			{
				return tracker.fail("Android did not allow Zenosyne to count steps.");
			}
			tracker.save_device(|phone| phone.count_steps = on);
		});
	}
	/// Notes today's weight, which the Food Tracker and the metrics share.
	pub fn weigh(tracker: Tracker, kg: f64) {
		let date = tracker.today();
		tracker.write(move |store| {
			zenosyne_core::food::Store::at(store.path())
				.put_weight(zenosyne_core::food::Weight { date, kg })
				.map(|()| None)
		});
	}
}

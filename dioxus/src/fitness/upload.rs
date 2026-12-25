// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! Sending a route to OpenStreetMap, whose mappers draw paths by them. After
//! FitoTrack's `OsmUploadDialog`.

use std::sync::Arc;

use dioxus::prelude::*;
use zenosyne_core::fitness::osm;
use zenosyne_core::fitness::profile::TraceVisibility;

use super::opened::Opened;
use super::{Screen, Tracker, settings};
use crate::editor::worker;
use crate::food::widgets::{Dialog, TextField, Toggle, choices};

#[component]
pub fn Upload(opened: Arc<Opened>, on_close: EventHandler<()>) -> Element {
	let tracker = use_context::<Tracker>();
	let first = use_hook(|| {
		let activities = tracker
			.data
			.peek()
			.as_ref()
			.map(|data| data.activities.clone())
			.unwrap_or_default();
		osm::Upload::of(&opened.workout, &activities, &tracker.config.peek().fitness)
	});
	let description = use_signal(|| first.description.clone());
	let mut visibility = use_signal(|| first.visibility);
	let mut cut_ends = use_signal(|| first.cut_ends);
	let mut busy = use_signal(|| false);
	let signed_in = use_resource(|| async { worker(|| Ok(osm::is_signed_in())).await == Ok(true) });
	if signed_in() == Some(false) {
		return rsx! {
			Dialog { title: "Upload to OpenStreetMap", on_close,
				p { "Sign in to your OpenStreetMap account first, in the settings." }
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| {
						on_close.call(());
						tracker.open(Screen::Settings(settings::Page::Osm));
					},
					"Open the settings"
				}
			}
		};
	}
	let send = move |_| {
		if busy() {
			return;
		}
		busy.set(true);
		let what = osm::Upload {
			description: description.peek().clone(),
			visibility: visibility(),
			cut_ends: cut_ends(),
		};
		tracker.save(|settings| {
			settings.osm_visibility = what.visibility;
			settings.osm_cut_ends = what.cut_ends;
		});
		let opened = opened.clone();
		let store = tracker.store.peek().clone();
		spawn(async move {
			let sent = worker(move || {
				let activities = store.activities()?;
				osm::upload(&opened.workout, &opened.track, &activities, &what)
			})
			.await;
			busy.set(false);
			match sent {
				Ok(_) => {
					on_close.call(());
					tracker.tell("Uploaded to OpenStreetMap");
				}
				Err(error) => {
					on_close.call(());
					tracker.fail(format!("Could not upload the route: {error}"));
				}
			}
		});
	};
	rsx! {
		Dialog {
			title: "Upload to OpenStreetMap",
			on_close,
			footer: rsx! {
				button { class: "btn", r#type: "button", onclick: move |_| on_close.call(()), "Cancel" }
				button {
					class: "btn primary",
					r#type: "button",
					disabled: busy() || signed_in().is_none(),
					onclick: send,
					if busy() { "Uploading…" } else { "Upload" }
				}
			},
			TextField { label: "Description", value: description }
			{choices(
				"Who can see it",
				TraceVisibility::ALL.map(|seen| (seen, seen.label(), seen.note())),
				visibility(),
				move |seen| visibility.set(seen),
			)}
			Toggle {
				label: "Leave out the first and last {osm::CUT_M:.0} m",
				note: "So that nobody can tell where you live",
				on: cut_ends(),
				on_change: move |on| cut_ends.set(on),
			}
		}
	}
}

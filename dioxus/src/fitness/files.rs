// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! Bringing in GPX files and backups, taking everything out, and copies that
//! are made by themselves. After FitoTrack's `BackupSettingsScreen` and
//! `ConfigureExportTargetsScreen`.

use std::sync::Arc;

use dioxus::prelude::*;
use zenosyne_core::calendar::time_format::TimeFormat;
use zenosyne_core::fitness::calories::USUAL_WEIGHT_KG;
use zenosyne_core::fitness::export::{EVERY_DAYS, Place, State, Target, What, check_address};
use zenosyne_core::fitness::store::{Everything, Restored};
use zenosyne_core::fitness::{Store, archive, gpx};

use super::settings::select;
use super::{Change, Notice, Tracker, device, parts};
use crate::editor::worker;
use crate::food::widgets::{Dialog, Icon, TextField, icon, segments};

/// What is in the files that were chosen, which are deleted: they are copies.
fn contents(picked: Vec<device::Picked>) -> Vec<(String, Result<Vec<u8>, String>)> {
	picked
		.into_iter()
		.map(|file| {
			let bytes = std::fs::read(&file.path).map_err(|error| error.to_string());
			let _ = std::fs::remove_file(&file.path);
			(file.name, bytes)
		})
		.collect()
}

/// Adds the workouts of GPX files, and says how that went.
fn import(store: &Store, files: Vec<(String, Result<Vec<u8>, String>)>) -> Result<String, String> {
	let activities = store.activities()?;
	let mut read = Vec::new();
	let mut failed = Vec::new();
	for (name, bytes) in files {
		let found = bytes.and_then(|bytes| {
			let found = gpx::read(&String::from_utf8_lossy(&bytes), &activities)?;
			if found.is_empty() {
				return Err("There is no route in it.".into());
			}
			Ok(found)
		});
		match found {
			Ok(found) => read.extend(found),
			Err(error) => failed.push(format!("{name}: {error}")),
		}
	}
	for (workout, track) in &mut read {
		let weight = store.weight(workout.date)?.unwrap_or(USUAL_WEIGHT_KG);
		workout.measure(track, activities.get(&workout.activity), weight);
	}
	let new = store.import(&read)?;
	for id in &new {
		store.queue_export(id)?;
	}
	if !failed.is_empty() {
		let before = match new.len() {
			0 => String::new(),
			1 => "One workout was added. ".into(),
			count => format!("{count} workouts were added. "),
		};
		return Err(format!("{before}Could not read {}", failed.join("; ")));
	}
	Ok(match (new.len(), read.len()) {
		(0, 1) => "That workout is here already".into(),
		(0, _) => "Those workouts are here already".into(),
		(1, _) => "Added 1 workout".into(),
		(count, _) => format!("Added {count} workouts"),
	})
}

/// Lets the person choose GPX files and adds what is in them.
pub fn import_routes(tracker: Tracker) {
	let store = tracker.store.read().clone();
	// A task of its own: the button's would end when its sheet closes.
	tracker.changes.send(Change {
		result: tokio::spawn(async move {
			let picked = device::open_files().await?;
			if picked.is_empty() {
				return Ok(None);
			}
			worker(move || import(&store, contents(picked)).map(|said| Some(Notice::new(said))))
				.await
		}),
	});
}

/// Says what a restored backup brought.
fn restored(result: Restored) -> String {
	let count = |count: usize| match count {
		1 => "1 workout".to_owned(),
		_ => format!("{count} workouts"),
	};
	match (result.workouts, result.known) {
		(new, 0) => format!("Restored {}", count(new)),
		(new, known) => format!("Restored {}, {known} were here already", count(new)),
	}
}

#[component]
pub fn Files() -> Element {
	let tracker = use_context::<Tracker>();
	let mut busy = use_signal(|| None::<&'static str>);
	let mut backup = use_signal(|| None::<Arc<Everything>>);
	let mut editing = use_signal(|| None::<Target>);
	let targets = use_resource(move || {
		(tracker.reload)();
		let store = tracker.store.read().clone();
		worker(move || store.export_targets())
	});
	let mut save = move |doing: &'static str,
	                     name: String,
	                     mime: &'static str,
	                     make: fn(&Store) -> Result<Vec<u8>, String>| {
		if busy().is_some() {
			return;
		}
		busy.set(Some(doing));
		let store = tracker.store.peek().clone();
		spawn(async move {
			let done = match worker(move || make(&store)).await {
				Ok(bytes) => device::save_file(&name, mime, bytes).await,
				Err(error) => Err(error),
			};
			busy.set(None);
			match done {
				Ok(true) => tracker.tell(format!("Saved {name}")),
				Ok(false) => {}
				Err(error) => tracker.fail(format!("Could not save {name}: {error}")),
			}
		});
	};
	let today = tracker.today().format("%Y-%m-%d").to_string();
	let day = today.clone();
	let restore = move || {
		spawn(async move {
			let picked = match device::open_files().await {
				Ok(picked) if picked.is_empty() => return,
				Ok(picked) => picked,
				Err(error) => return tracker.fail(error),
			};
			busy.set(Some("Reading the backup…"));
			let read = worker(move || {
				let (_, bytes) = contents(picked)
					.into_iter()
					.next()
					.ok_or("No file was chosen.")?;
				archive::read(&bytes?)
			})
			.await;
			busy.set(None);
			match read {
				Ok(everything) => backup.set(Some(Arc::new(everything))),
				Err(error) => tracker.fail(error),
			}
		});
	};
	let mut put_back = move |replace: bool| {
		if let Some(everything) = backup.take() {
			tracker.write(move |store| {
				store
					.restore(&everything, replace)
					.map(|result| Some(Notice::new(restored(result))))
			});
		}
	};
	rsx! {
		if let Some(doing) = busy() {
			p { class: "hint", role: "status", "{doing}" }
		}
		section { class: "food-section",
			div { class: "food-section-head", h3 { "GPX files" } }
			div { class: "food-card food-list",
				{parts::action(Icon::Upload, "Import routes", "From one or more GPX files", move || import_routes(tracker))}
				{parts::action(Icon::Down, "Save all routes", "As GPX files in one ZIP file", move || {
					save("Writing the routes…", format!("routes-{today}.zip"), "application/zip", archive::routes);
				})}
			}
		}
		section { class: "food-section",
			div { class: "food-section-head", h3 { "Backup" } }
			div { class: "food-card food-list",
				{parts::action(Icon::Down, "Save a backup", "Workouts, routes, activities, intervals and steps in one file", move || {
					save("Writing the backup…", format!("fitness-{day}.zip"), "application/zip", |store| {
						archive::write(&store.everything()?)
					});
				})}
				{parts::action(Icon::Upload, "Restore a backup", "From this app or from FitoTrack", restore)}
			}
		}
		section { class: "food-section",
			div { class: "food-section-head", h3 { "Copies by themselves" } }
			p { class: "hint", "This device can put each new workout as a GPX file, or a backup every few days, in a folder or on a server of yours." }
			match &*targets.read() {
				Some(Ok(targets)) if !targets.is_empty() => rsx! {
					div { class: "food-card food-list fit-list",
						for (target, state) in targets.iter().cloned() {
							button {
								key: "{target.id}",
								class: "food-row",
								r#type: "button",
								onclick: {
									let target = target.clone();
									move |_| editing.set(Some(target.clone()))
								},
								span { class: "food-chip-icon",
									{icon(if matches!(target.place, Place::Folder { .. }) { Icon::Down } else { Icon::Upload }, 22)}
								}
								span { class: "food-row-text",
									strong { "{target.name()}" }
									span { class: "hint", "{describe(&target, &state, tracker.today(), tracker.time_format())}" }
									if let Some(error) = &state.error {
										span { class: "error-text", "{error}" }
									}
								}
								{icon(Icon::Pencil, 18)}
							}
						}
					}
				},
				Some(Err(error)) => rsx! { p { class: "error-text", role: "alert", "{error}" } },
				_ => rsx! {},
			}
			button {
				class: "btn food-wide",
				r#type: "button",
				onclick: move |_| editing.set(Some(Target::new(What::Workouts, nowhere()))),
				"Add a place"
			}
		}
		if let Some(everything) = backup() {
			Dialog {
				title: "Restore the backup",
				on_close: move |()| backup.set(None),
				footer: rsx! {
					button { class: "btn danger", r#type: "button", onclick: move |_| put_back(true), "Replace all" }
					button { class: "btn primary", r#type: "button", onclick: move |_| put_back(false), "Add what is missing" }
				},
				p { "The backup has {everything.workouts.len()} workouts and {everything.steps.len()} days of steps." }
				p { "Add what is missing here, or replace everything? Replacing deletes the workouts, activities, intervals and steps you have now, on all your devices." }
			}
		}
		if let Some(target) = editing() {
			TargetEdit { key: "{target.id}", target, on_close: move |()| editing.set(None) }
		}
	}
}

/// Where a new target goes before anything was chosen.
fn nowhere() -> Place {
	Place::Folder {
		uri: String::new(),
		name: String::new(),
	}
}

fn every(days: u32) -> String {
	match days {
		1 => "Every day".into(),
		7 => "Every week".into(),
		14 => "Every two weeks".into(),
		_ => format!("Every {days} days"),
	}
}

/// "Every new workout · last on Sat 5 Dec, 14:05 · 2 waiting"
fn describe(
	target: &Target,
	state: &State,
	today: chrono::NaiveDate,
	format: TimeFormat,
) -> String {
	let mut text = match target.what {
		What::Workouts => "Every new workout".to_owned(),
		What::Backups => format!("Backup, {}", every(target.every_days).to_lowercase()),
	};
	if let Some(last) = state.last {
		text += &format!(" · last {}", parts::when(last, today, format));
	}
	if !state.waiting.is_empty() {
		text += &format!(" · {} waiting", state.waiting.len());
	}
	text
}

#[component]
fn TargetEdit(target: Target, on_close: EventHandler<()>) -> Element {
	let tracker = use_context::<Tracker>();
	let is_new = target.name().is_empty();
	let mut draft = use_signal(|| target.clone());
	let mut on_server = use_signal(|| matches!(target.place, Place::Server { .. }));
	let address = use_signal(|| match &target.place {
		Place::Server { url } => url.clone(),
		Place::Folder { .. } => String::new(),
	});
	let mut token = use_signal(|| None::<String>);
	let mut wrong = use_signal(|| None::<String>);
	let choose = move |_| async move {
		match device::choose_folder().await {
			Ok(Some((uri, name))) => draft.write().place = Place::Folder { uri, name },
			Ok(None) => {}
			Err(error) => wrong.set(Some(error)),
		}
	};
	let save = move |_| {
		let mut target = draft.peek().clone();
		if on_server() {
			match check_address(&address.peek()) {
				Ok(url) => target.place = Place::Server { url },
				Err(message) => return wrong.set(Some(message)),
			}
		} else if !matches!(&target.place, Place::Folder { uri, .. } if !uri.is_empty()) {
			return wrong.set(Some("Choose a folder.".into()));
		}
		let token = token.peek().clone().filter(|_| on_server());
		on_close.call(());
		tracker.write(move |store| {
			store.put_export_target(&target, token.as_deref())?;
			device::export(store);
			Ok(None)
		});
	};
	let folder = match &draft.read().place {
		Place::Folder { name, .. } if !name.is_empty() => Some(name.clone()),
		_ => None,
	};
	let plain = on_server() && address.read().trim_start().starts_with("http://");
	let id = target.id.clone();
	rsx! {
		Dialog {
			title: if is_new { "Copies by themselves" } else { "Automatic copy" },
			on_close,
			footer: rsx! {
				if !is_new {
					button {
						class: "btn danger",
						r#type: "button",
						onclick: move |_| {
							let id = id.clone();
							on_close.call(());
							tracker.write(move |store| {
								store.delete_export_target(&id)?;
								device::export(store);
								Ok(Some(Notice::new("No more copies go there. Those that did are still there.")))
							});
						},
						"Remove"
					}
				}
				button { class: "btn primary", r#type: "button", onclick: save, "Save" }
			},
			{segments(
				"What",
				[(What::Workouts, "New workouts"), (What::Backups, "Backups")],
				Some(draft.read().what),
				move |what| draft.write().what = what,
			)}
			if draft.read().what == What::Backups {
				{select(
					"How often",
					"",
					EVERY_DAYS.iter().map(|days| (*days, every(*days))).collect(),
					&draft.read().every_days,
					move |days| draft.write().every_days = days,
				)}
			}
			{segments(
				"Where",
				[(false, "Folder"), (true, "Server")],
				Some(on_server()),
				move |server| on_server.set(server),
			)}
			if on_server() {
				TextField { label: "Address", value: address, placeholder: "https://example.org/workouts", inputmode: "url" }
				p { class: "hint", "Each file is sent there with an HTTP POST request." }
				if plain {
					p { class: "error-text", "This address is not encrypted, so others on the way can read your routes." }
				}
				label { class: "food-field",
					span { class: "food-field-label", "Token" }
					input {
						class: "client-input",
						r#type: "password",
						autocomplete: "off",
						placeholder: if is_new { "None" } else { "Unchanged" },
						oninput: move |event| token.set(Some(event.value())),
					}
				}
				p { class: "hint", "Sent along if the server wants one. It stays on this device." }
			} else {
				if let Some(folder) = folder {
					p { "{folder}" }
				}
				button { class: "btn", r#type: "button", onclick: choose, "Choose a folder" }
			}
			if let Some(message) = wrong() {
				p { class: "error-text", role: "alert", "{message}" }
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const ROUTE: &str = r#"<gpx version="1.1" creator="a test" xmlns="http://www.topografix.com/GPX/1/1"><trk><type>running</type><trkseg>
		<trkpt lat="50.0" lon="13.0"><ele>100</ele><time>2030-05-04T10:00:00Z</time></trkpt>
		<trkpt lat="50.001" lon="13.0"><ele>101</ele><time>2030-05-04T10:00:30Z</time></trkpt>
		<trkpt lat="50.002" lon="13.0"><ele>102</ele><time>2030-05-04T10:01:00Z</time></trkpt>
	</trkseg></trk></gpx>"#;

	fn store() -> (tempfile::TempDir, Store) {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("tasks.db"));
		(directory, store)
	}

	#[test]
	fn a_file_is_brought_in_once_and_measured() {
		let (_directory, store) = store();
		let file = || vec![("a.gpx".to_owned(), Ok(ROUTE.as_bytes().to_vec()))];
		assert_eq!(import(&store, file()).unwrap(), "Added 1 workout");
		assert_eq!(
			import(&store, file()).unwrap(),
			"That workout is here already"
		);
		let workouts = store.workouts().unwrap();
		assert_eq!(workouts.len(), 1);
		assert!((workouts[0].distance_m - 222.0).abs() < 3.0);
		assert!(workouts[0].energy_kcal > 0.0);
	}

	#[test]
	fn one_bad_file_does_not_stop_the_others() {
		let (_directory, store) = store();
		let files = vec![
			("bad.gpx".to_owned(), Ok(b"no".to_vec())),
			("a.gpx".to_owned(), Ok(ROUTE.as_bytes().to_vec())),
			("gone.gpx".to_owned(), Err("It is gone.".to_owned())),
		];
		let said = import(&store, files).unwrap_err();
		assert!(said.starts_with("One workout was added. "), "{said}");
		assert!(said.contains("bad.gpx") && said.contains("gone.gpx: It is gone."));
		assert_eq!(store.workouts().unwrap().len(), 1);
	}

	#[test]
	fn a_target_says_what_it_does() {
		let mut target = Target::new(What::Backups, nowhere());
		let today = chrono::NaiveDate::from_ymd_opt(2030, 5, 4).unwrap();
		assert_eq!(
			describe(
				&target,
				&State::default(),
				today,
				TimeFormat::TwentyFourHour
			),
			"Backup, every week"
		);
		target.what = What::Workouts;
		let state = State {
			waiting: vec!["a".into(), "b".into()],
			..State::default()
		};
		assert_eq!(
			describe(&target, &state, today, TimeFormat::TwentyFourHour),
			"Every new workout · 2 waiting"
		);
	}
}

//! Calendar ordering, task destinations and distraction habits share desktop's data.
use super::*;
use zenosyne_core::habits::store::Storage;

#[derive(Clone)]
enum Change {
	/// Persist a source order already shown after dragging.
	SourceOrder(Vec<String>),
	Estimate(bool),
	Project(bool),
	Priority(bool),
	DefaultMinutes(u32),
	Destination(Destination, Option<String>),
}

const ORDER_DRAG_SCRIPT: &str = r#"
if (window.__calendarOrderDrag) window.__calendarOrderDrag.abort();
const control = new AbortController();
window.__calendarOrderDrag = control;
const signal = control.signal;
let dragging = null, lastOver = null;
document.addEventListener('pointerdown', (event) => {
    if (event.button > 0) return;
    const grip = event.target.closest('[data-calendar-grip]');
    const row = grip && grip.closest('[data-calendar-row]');
    if (!row) return;
    event.preventDefault();
    dragging = row.dataset.calendarRow;
    lastOver = dragging;
    dioxus.send({ kind: 'start', id: dragging });
}, { signal });
document.addEventListener('pointermove', (event) => {
    if (!dragging) return;
    const under = document.elementFromPoint(event.clientX, event.clientY);
    const row = under && under.closest('[data-calendar-row]');
    if (!row) return;
    const over = row.dataset.calendarRow;
    if (over === lastOver) return;
    lastOver = over;
    if (over === dragging) return;
    dioxus.send({ kind: 'row', id: over });
}, { signal });
const finish = () => {
    if (!dragging) return;
    dragging = null;
    lastOver = null;
    dioxus.send({ kind: 'end' });
};
document.addEventListener('pointerup', finish, { signal });
document.addEventListener('pointercancel', finish, { signal });
window.addEventListener('blur', finish, { signal });
document.addEventListener('touchmove', (event) => {
    if (dragging) event.preventDefault();
}, { passive: false, signal });
document.addEventListener('contextmenu', (event) => {
    if (dragging) event.preventDefault();
}, { signal });
await new Promise(() => {});
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceDrag {
	id: String,
	moved: bool,
}

#[derive(serde::Deserialize)]
struct SourceDragMessage {
	kind: String,
	#[serde(default)]
	id: String,
}

#[derive(Clone, Copy)]
enum Destination {
	Backlog,
	Triaged,
	Inbox,
}

impl Destination {
	const ALL: [Self; 3] = [Self::Backlog, Self::Triaged, Self::Inbox];

	fn field(self) -> (&'static str, &'static str, &'static str) {
		match self {
			Self::Backlog => (
				"settings-backlog-list",
				"List for backlog tasks",
				CalendarSettings::DEFAULT_BACKLOG_LIST,
			),
			Self::Triaged => (
				"settings-triaged-list",
				"List for triaged tasks",
				CalendarSettings::DEFAULT_TRIAGED_LIST,
			),
			Self::Inbox => (
				"settings-inbox-list",
				"List for new tasks (Inbox)",
				calendar::scheduled::DEFAULT_LIST,
			),
		}
	}

	fn value(self, settings: &CalendarSettings) -> &Option<String> {
		match self {
			Self::Backlog => &settings.backlog_list,
			Self::Triaged => &settings.triaged_list,
			Self::Inbox => &settings.inbox_list,
		}
	}
}

impl Change {
	fn save(self, path: &std::path::Path) -> Result<Config, String> {
		zenosyne_core::settings::update(path, |config: &mut Config| {
			let settings = &mut config.calendar;
			match self {
				Self::SourceOrder(order) => calendar::set_source_order(settings, order),
				Self::Estimate(value) => settings.triage.estimate = value,
				Self::Project(value) => settings.triage.project = value,
				Self::Priority(value) => settings.triage.priority = value,
				Self::DefaultMinutes(value) => settings.default_task_minutes = value,
				Self::Destination(destination, value) => match destination {
					Destination::Backlog => settings.backlog_list = value,
					Destination::Triaged => settings.triaged_list = value,
					Destination::Inbox => settings.inbox_list = value,
				},
			}
			config.clone()
		})
		.map_err(|error| format!("Could not save settings: {error}"))
	}
}

fn use_save(mut config: Signal<Config>) -> (Callback<Change>, Signal<Option<String>>) {
	let mut error = use_signal(|| None);
	let save = use_callback(move |change: Change| {
		let result = zenosyne_core::task_db::path()
			.ok_or_else(|| "Cannot locate the settings database".to_owned())
			.and_then(|path| change.save(&path));
		match result {
			Ok(saved) => {
				config.set(saved);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	});
	(save, error)
}

#[component]
pub(super) fn CalendarOrder(config: Signal<Config>, calendars: Vec<calendar::Calendar>) -> Element {
	let (save, error) = use_save(config);
	let seed = calendars.clone();
	let mut calendar_sources = use_signal(move || seed);
	use_effect(use_reactive!(|calendars| calendar_sources.set(calendars)));
	let drag = use_signal(|| None::<SourceDrag>);
	let mut drag_config = config;
	let drag_sources = calendar_sources;
	let mut drag_state = drag;
	use_future(move || async move {
		let mut eval = document::eval(ORDER_DRAG_SCRIPT);
		while let Ok(message) = eval.recv::<SourceDragMessage>().await {
			match message.kind.as_str() {
				"start" => {
					*drag_state.write() = Some(SourceDrag {
						id: message.id,
						moved: false,
					});
				}
				"row" => {
					let active = drag_state.peek().as_ref().map(|drag| drag.id.clone());
					let Some(active) = active else {
						continue;
					};
					if active == message.id {
						continue;
					}
					let calendars = drag_sources.peek().clone();
					let moved = {
						let mut config = drag_config.write();
						calendar::move_source(
							&mut config.calendar,
							&calendars,
							&active,
							&message.id,
						)
					};
					if moved && let Some(drag) = drag_state.write().as_mut() {
						drag.moved = true;
					}
				}
				"end" => {
					let moved = {
						let mut state = drag_state.write();
						state.take().is_some_and(|drag| drag.moved)
					};
					if moved {
						let order = drag_config.peek().calendar.source_order.clone();
						save.call(Change::SourceOrder(order));
					}
				}
				_ => {}
			}
		}
	});
	use_drop(|| {
		let _ =
			document::eval("if (window.__calendarOrderDrag) window.__calendarOrderDrag.abort();");
	});

	let sources = calendar::display_sources(&calendars, &config.read().calendar);
	let active = drag.read().as_ref().map(|drag| drag.id.clone());
	rsx! {
		sleep::InfoTitle { title: "Calendar view order", info: "Top to bottom sets left to right when events overlap. App-managed task lists are omitted.", sub: true }
		div { class: "calendar-order",
			for source in sources {
				div {
					key: "{source.id}",
					class: if active.as_deref() == Some(source.id.as_str()) {
						"calendar-order-row dragging"
					} else {
						"calendar-order-row"
					},
					"data-calendar-row": "{source.id}",
					span {
						class: "calendar-order-grip",
						"data-calendar-grip": "true",
						aria_hidden: "true",
						"⠿"
					}
					span { class: "calendar-order-name", "{source.name}" }
				}
			}
		}
		if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
	}
}

// Keep the named default available even before Google has created that list.
fn task_list_options(
	calendars: &[calendar::Calendar],
	default: &str,
	configured: &Option<String>,
) -> (Vec<(String, String)>, String) {
	let lists: Vec<_> = calendars
		.iter()
		.filter(|source| source.is_task_list())
		.collect();
	let selected = configured
		.as_ref()
		.filter(|id| {
			!lists
				.iter()
				.any(|list| &list.id == *id && list.name == default)
		})
		.cloned()
		.unwrap_or_default();
	let mut options = vec![(String::new(), default.to_owned())];
	options.extend(
		lists
			.into_iter()
			.filter(|list| list.name != default)
			.map(|list| (list.id.clone(), list.name.clone())),
	);
	if !selected.is_empty() && !options.iter().any(|(id, _)| id == &selected) {
		options.push((selected.clone(), "Saved task list (unavailable)".to_owned()));
	}
	(options, selected)
}

#[component]
pub(super) fn Tasks(config: Signal<Config>, calendars: Vec<calendar::Calendar>) -> Element {
	let (save, error) = use_save(config);
	let settings = config.read();
	let triage = &settings.calendar.triage;
	let default_minutes = settings.calendar.default_task_minutes();
	rsx! {
		section { class: "settings-section", aria_label: "Tasks",
			sleep::InfoTitle { title: "Tasks", info: "A task cannot leave the Inbox until every required field is filled in. The default duration is how long a task without an estimated time lasts once you give it a time or put it in a time block. Tasks already scheduled keep their length." }
			for (label, checked, change) in [
				("Require an estimated time", triage.estimate, Change::Estimate as fn(bool) -> Change),
				("Require a project", triage.project, Change::Project as fn(bool) -> Change),
				("Require a priority", triage.priority, Change::Priority as fn(bool) -> Change),
			] {
				label { class: "settings-field", key: "{label}",
					span { "{label}" }
					input { r#type: "checkbox", checked, onchange: move |event| save.call(change(event.checked())) }
				}
			}
			div { class: "settings-field",
				label { r#for: "settings-default-task-minutes", "Default duration" }
				select { id: "settings-default-task-minutes", class: "client-input", value: "{default_minutes}",
					onchange: move |event: FormEvent| { if let Ok(minutes) = event.value().parse() { save.call(Change::DefaultMinutes(minutes)); } },
					for minutes in CalendarSettings::TASK_MINUTES {
						option { key: "{minutes}", value: "{minutes}", selected: minutes == default_minutes, "{minutes} minutes" }
					}
				}
			}
			h4 { class: "settings-subheading", "Google Tasks" }
			for destination in Destination::ALL {
				{
					let (id, label, default) = destination.field();
					let (options, selected) = task_list_options(&calendars, default, destination.value(&settings.calendar));
					rsx! {
						div { class: "settings-field", key: "{id}",
							label { r#for: id, "{label}" }
							select { id, class: "client-input", value: selected.clone(),
								onchange: move |event: FormEvent| { let value = event.value(); save.call(Change::Destination(destination, (!value.is_empty()).then_some(value))); },
								for (value, name) in options {
									option { key: "{value}", value: value.clone(), selected: value == selected, "{name}" }
								}
							}
						}
					}
				}
			}
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
	}
}

fn set_distraction(
	path: Option<std::path::PathBuf>,
	id: &str,
	value: bool,
) -> Result<zenosyne_core::habits::Library, String> {
	let (storage, mut library) = Storage::load(path)?;
	let habit = library
		.habits
		.iter_mut()
		.find(|habit| habit.id == id)
		.ok_or("This habit no longer exists")?;
	habit.distraction = value;
	storage.save(&library)?;
	Ok(library)
}

#[component]
pub(super) fn DistractionHabits() -> Element {
	let SyncState {
		mut habit_names, ..
	} = use_context::<SyncState>();
	let mut error = use_signal(|| None::<String>);
	let update = use_callback(move |(id, value): (String, bool)| {
		match set_distraction(zenosyne_core::task_db::path(), &id, value) {
			Ok(library) => {
				habit_names.set(library);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	});
	let library = habit_names.read();
	let chosen = library.distraction_habits();
	let available: Vec<_> = library
		.habits
		.iter()
		.filter(|habit| !habit.distraction && !habit.archived)
		.collect();
	rsx! {
		section { class: "settings-section", aria_label: "Habits",
			h3 { class: "settings-heading", "Habits" }
			sleep::InfoTitle { title: "Distracting habits", info: "\"Distracted\" in a time block asks which of these it was, then records it on that habit. Create habits from the Habits page.", sub: true }
			for habit in chosen.iter() {
				div { class: "settings-field", key: "{habit.id}",
					span { "{habit.name}" }
					button { class: "btn", r#type: "button", aria_label: "Remove {habit.name} from distraction habits",
						onclick: { let id = habit.id.clone(); move |_| update.call((id.clone(), false)) }, "Remove"
					}
				}
			}
			if !available.is_empty() {
				label { r#for: "settings-add-distraction", "Add a habit" }
				select { id: "settings-add-distraction", class: "client-input", value: "",
					onchange: move |event: FormEvent| { let id = event.value(); if !id.is_empty() { update.call((id, true)); } },
					option { value: "", selected: true, disabled: true, "Add a habit" }
					for habit in available { option { key: "{habit.id}", value: "{habit.id}", "{habit.name}" } }
				}
			}
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[allow(non_snake_case)]
	fn OrderHarness(calendars: Vec<calendar::Calendar>) -> Element {
		let config = use_signal(Config::default);
		rsx! { CalendarOrder { config, calendars } }
	}

	#[test]
	fn calendar_order_rows_drag_from_the_left_without_up_down_buttons() {
		let calendars = calendar::sample_snapshot().calendars;
		let mut dom = VirtualDom::new_with_props(OrderHarness, calendars);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("class=\"calendar-order\""), "{html}");
		assert!(html.contains("class=\"calendar-order-row\""), "{html}");
		assert!(html.contains("data-calendar-row=\"personal\""), "{html}");
		assert!(html.contains("data-calendar-grip=\"true\""), "{html}");
		let grip = html.find("data-calendar-grip").unwrap();
		let name = html.find(">Personal<").unwrap();
		assert!(grip < name, "the grip is on the left: {html}");
		assert!(!html.contains(">Up</button>"), "{html}");
		assert!(!html.contains(">Down</button>"), "{html}");
	}

	#[test]
	fn ordering_and_task_changes_survive_reopening_without_resetting_preferences() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut config = Config::default();
		config.calendar.client_id = "keep-client".into();
		config.calendar.source_order = vec!["temporarily-unavailable".into()];
		zenosyne_core::settings::update(&path, |saved: &mut Config| *saved = config.clone())
			.unwrap();
		let calendars = calendar::sample_snapshot().calendars;
		let mut order: Vec<_> = calendar::display_sources(&calendars, &config.calendar)
			.into_iter()
			.map(|source| source.id)
			.collect();
		let first = order.remove(0);
		order.insert(1, first.clone());
		Change::SourceOrder(order).save(&path).unwrap();
		Change::Estimate(false).save(&path).unwrap();
		Change::Project(false).save(&path).unwrap();
		Change::Priority(false).save(&path).unwrap();
		Change::DefaultMinutes(15).save(&path).unwrap();
		for destination in Destination::ALL {
			let saved = Change::Destination(destination, Some("tasks:custom".into()))
				.save(&path)
				.unwrap();
			assert_eq!(
				destination.value(&saved.calendar).as_deref(),
				Some("tasks:custom")
			);
		}
		let saved = zenosyne_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(saved.calendar.client_id, "keep-client");
		assert_eq!(saved.calendar.source_order[1], first);
		assert_eq!(
			saved.calendar.source_order.last().unwrap(),
			"temporarily-unavailable"
		);
		assert!(!saved.calendar.triage.estimate);
		assert!(!saved.calendar.triage.project);
		assert!(!saved.calendar.triage.priority);
		assert_eq!(saved.calendar.default_task_minutes(), 15);
		let mut dragged: Vec<_> = saved
			.calendar
			.source_order
			.iter()
			.filter(|id| id.as_str() != "temporarily-unavailable")
			.cloned()
			.collect();
		dragged.rotate_left(1);
		let saved = Change::SourceOrder(dragged.clone()).save(&path).unwrap();
		assert_eq!(&saved.calendar.source_order[..dragged.len()], dragged);
		assert_eq!(
			saved.calendar.source_order.last().unwrap(),
			"temporarily-unavailable"
		);
		for destination in Destination::ALL {
			let saved = Change::Destination(destination, None).save(&path).unwrap();
			assert_eq!(*destination.value(&saved.calendar), None);
		}
	}

	#[test]
	fn distraction_selection_preserves_other_habits_and_can_be_removed() {
		use zenosyne_core::habits::{Habit, Library};
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("habits.sqlite3");
		let (storage, _) = Storage::load(Some(path.clone())).unwrap();
		let mut library = Library::default();
		library.habits.push(Habit::new("phone", "Phone"));
		library.habits.push(Habit::new("walk", "Walk"));
		storage.save(&library).unwrap();
		set_distraction(Some(path.clone()), "phone", true).unwrap();
		let (_, saved) = Storage::load(Some(path.clone())).unwrap();
		assert_eq!(saved.distraction_habits()[0].id, "phone");
		assert_eq!(saved.habits[1], library.habits[1]);
		set_distraction(Some(path.clone()), "phone", false).unwrap();
		assert!(
			Storage::load(Some(path))
				.unwrap()
				.1
				.distraction_habits()
				.is_empty()
		);
		assert!(set_distraction(None, "phone", true).is_err());
	}

	#[test]
	fn task_destinations_keep_defaults_and_unavailable_selections() {
		let mut list = calendar::sample_snapshot().calendars[0].clone();
		list.id = "tasks:backlog".into();
		list.name = "Backlog".into();
		let (options, selected) =
			task_list_options(&[list], "Backlog", &Some("tasks:backlog".into()));
		assert_eq!(options, vec![(String::new(), "Backlog".into())]);
		assert!(selected.is_empty());
		let (options, selected) = task_list_options(&[], "Inbox", &Some("tasks:missing".into()));
		assert_eq!(selected, "tasks:missing");
		assert_eq!(options[1].0, selected);
	}
}

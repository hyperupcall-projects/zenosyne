use super::*;
use chrono::{Local, NaiveDate, TimeZone};
use zenosyne_core::notes::LinkKind;

fn event(id: &str, title: &str) -> Event {
	let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
	Event::new(
		id.to_owned(),
		"work".to_owned(),
		title.to_owned(),
		start,
		start + chrono::Duration::hours(1),
	)
}

fn note(links: Vec<Link>) -> notes::Note {
	let mut library = Library::default();
	let id = library.create("Plan", links);
	library.note(&id).unwrap().clone()
}

#[test]
fn a_habit_event_shares_the_notes_of_its_habit() {
	let settings = CalendarSettings::default();
	let habits = HabitLibrary {
		habits: vec![zenosyne_core::habits::Habit::new("run", "Run")],
		..HabitLibrary::default()
	};
	let mut habit = event("h", "Morning run");
	habit.details.habit = true;
	// Not connected to a habit yet, it has nowhere for notes to go.
	assert_eq!(target_of(&habit, &settings, &habits), None);

	habit.details.habit_id = Some("run".to_owned());
	let link = target_of(&habit, &settings, &habits).unwrap();
	assert_eq!(link, habit_link("run", "Run"));
	assert_eq!(former_target_of(&habit, &settings), None);
	let mut library = Library::default();
	assert!(newest_note(&library, &habit, &settings, &habits).is_none());
	library.create("Route", vec![link]);
	assert!(newest_note(&library, &habit, &settings, &habits).is_some());

	let link = target_of(&event("e", "Standup"), &settings, &habits).unwrap();
	assert_eq!(link.kind, LinkKind::Event);
	assert_eq!(link.day, NaiveDate::from_ymd_opt(2026, 11, 4));
}

#[test]
fn block_note_identity_survives_a_retimed_and_split_series() {
	let settings = CalendarSettings {
		app_calendar: Some("app".into()),
		..Default::default()
	};
	let mut block = event("", "Block");
	block.calendar_id = "app".into();
	block.details.recurring_event_id = Some("series".into());
	block.id = format!("series_{}", block.start.to_utc().format("%Y%m%dT%H%M%SZ"));
	let original = target_of(&block, &settings, &HabitLibrary::default()).unwrap();
	block.start += chrono::Duration::hours(1);
	block.details.original_start = Some(block.start);
	block.id = format!("split_{}", block.start.to_utc().format("%Y%m%dT%H%M%SZ"));
	block.details.recurring_event_id = Some("split".into());
	block.details.split_from = vec!["app/series".into()];
	let moved = target_of(&block, &settings, &HabitLibrary::default()).unwrap();
	assert!(original.same_target(&moved));
}

#[test]
fn a_task_is_known_by_its_task_id_as_on_the_desktop() {
	let settings = CalendarSettings::default();
	let mut task = event("task:a", "Write report");
	task.details.task_data = Some(zenosyne_core::task_db::TaskData {
		id: 7,
		metadata: Default::default(),
	});
	let link = target_of(&task, &settings, &HabitLibrary::default()).unwrap();
	assert_eq!((link.kind, link.id.as_str()), (LinkKind::Task, "7"));
	// Notes connected by its event ID before still show.
	assert_eq!(former_target_of(&task, &settings).unwrap().id, "task:a");
	assert_eq!(former_target_of(&event("e", "Standup"), &settings), None);
}

#[test]
fn a_note_card_shows_for_its_time_block_and_former_task_connection() {
	let mut library = Library::default();
	let block = Link {
		kind: LinkKind::TimeBlock,
		occurrence: None,
		id: "b".into(),
		title: "Deep work".into(),
		day: None,
	};
	library.create("Block plan", vec![block.clone()]);
	let former = Link {
		kind: LinkKind::Task,
		occurrence: None,
		id: "task:a".into(),
		title: "Write report".into(),
		day: None,
	};
	library.create("Old task note", vec![former.clone()]);
	let render = |target: Link, former: Option<Link>| {
		let library = library.clone();
		let mut dom = VirtualDom::new_with_props(
			move |props: (Link, Option<Link>)| {
				let store = use_context_provider(NotesStore::new);
				let mut notes = store.library;
				let library = library.clone();
				use_hook(move || notes.set(library));
				use_context_provider(|| NoteOpening(Signal::new(None)));
				rsx! { LinkedNotes { target: props.0, former: props.1 } }
			},
			(target, former),
		);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	};
	let html = render(block, None);
	assert!(html.contains("Block plan"), "{html}");
	assert!(!html.contains("Old task note"), "{html}");
	let task = Link {
		id: "7".into(),
		..former.clone()
	};
	assert!(!render(task.clone(), None).contains("Old task note"));
	assert!(render(task, Some(former)).contains("Old task note"));
}

#[test]
fn attachment_membership_includes_former_links_and_editor_changes() {
	let target = Link {
		kind: LinkKind::Task,
		occurrence: None,
		id: "7".into(),
		title: "Task".into(),
		day: None,
	};
	let former = Link {
		id: "task:a".into(),
		..target.clone()
	};
	let note = note(vec![former.clone()]);
	assert!(!attached(&note, &target, None, &[]));
	assert!(attached(&note, &target, Some(&former), &[]));
	assert!(!attached(
		&note,
		&target,
		Some(&former),
		&[(note.id.clone(), false)]
	));
	assert!(attached(&note, &target, None, &[(note.id.clone(), true)]));
}

fn attachment_preview() -> Element {
	let target = Link {
		kind: LinkKind::Task,
		occurrence: None,
		id: "7".into(),
		title: "Write report".into(),
		day: None,
	};
	let initial_target = target.clone();
	let (store, staged_notes) = use_hook(move || {
		let mut library = Library::default();
		library.create("Already attached", vec![initial_target]);
		let staged = library.create("Waiting for Save", Vec::new());
		for n in 0..30 {
			let id = library.create(&format!("Project notes {n:02}"), Vec::new());
			library.edit(&id, |note| {
				note.body = "Research and ideas for the next milestone.".into()
			});
		}
		(
			NotesStore {
				library: Signal::new(library),
				directory: Signal::new(None),
				fingerprint: Signal::new(None),
				error: Signal::new(None),
				edits: Signal::new(0),
				saved_edits: Signal::new(0),
			},
			vec![(staged, true)],
		)
	});
	rsx! {
		div { class: "app",
			div { class: "modal-backdrop editor-backdrop",
				div { class: "modal editor",
					div { class: "modal-head", h2 { class: "modal-title", "Write report" } }
					div { class: "modal-body editor-body", span { class: "editor-label", "Notes" } button { class: "btn", "Attach note" } }
				}
			}
			AttachNoteDialog { store, target, former: None, staged_notes, on_create: |_| {}, on_attach: |_| {}, on_close: |_| {} }
		}
	}
}

#[test]
fn attachment_dialog_lists_all_available_notes_below_creation_and_search() {
	use dioxus::core::Mutation;
	use std::{any::Any, rc::Rc};
	set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let mut dom = VirtualDom::new(attachment_preview);
	let mutations = dom.rebuild_to_vec();
	let search = mutations
		.edits
		.iter()
		.find_map(|edit| match edit {
			Mutation::NewEventListener { name, id } if name == "input" => Some(*id),
			_ => None,
		})
		.unwrap();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("role=\"dialog\""));
	assert!(html.contains("aria-modal=\"true\""));
	assert!(html.find("New note").unwrap() < html.find("Search notes").unwrap());
	assert!(html.find("Search notes").unwrap() < html.find("Project notes").unwrap());
	assert_eq!(html.matches("note-card-title").count(), 30);
	assert!(!html.contains("Already attached"));
	assert!(!html.contains("Waiting for Save"));
	if let Ok(directory) = std::env::var("ZENOSYNE_NOTE_PREVIEW") {
		std::fs::write(std::path::Path::new(&directory).join("mobile.html"), format!(
			"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}",
			crate::style::preview_css()
		)).unwrap();
	}
	for (query, expected) in [
		("PROJECT NOTES 29", 1),
		("RESEARCH", 30),
		("no match here", 0),
	] {
		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::new(SerializedFormData::new(
				query.into(),
				Vec::new(),
			)))) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("input", event, search);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(
			html.matches("note-card-title").count(),
			expected,
			"query: {query}"
		);
		assert_eq!(html.contains("No notes match your search."), expected == 0);
	}
}

/// Holds a page's store, and what Back would undo in it.
#[derive(Clone, Default)]
struct Handle(std::rc::Rc<std::cell::RefCell<Option<(NotesStore, crate::back::Steps)>>>);

impl Handle {
	fn store(&self) -> NotesStore {
		self.0.borrow().as_ref().unwrap().0
	}

	fn library(&self) -> Library {
		self.store().library.peek().clone()
	}

	fn tags(&self, title: &str) -> Vec<String> {
		let library = self.library();
		let note = library.notes.iter().find(|note| note.title == title);
		note.unwrap().tags.clone()
	}

	fn back(&self, dom: &mut VirtualDom) -> Controls {
		let steps = self.0.borrow().as_ref().unwrap().1.clone();
		dom.in_runtime(|| steps.press());
		drawn(dom)
	}
}

#[derive(Clone, PartialEq, Default)]
enum Shown {
	#[default]
	Page,
	Opened(&'static str),
	Nothing,
}

#[derive(Clone, Default)]
struct Setup(Handle, std::rc::Rc<std::cell::RefCell<Shown>>);

fn tagged_notes() -> Library {
	let mut library = Library::default();
	for (title, body, tags, color) in [
		(
			"Trip to Lisbon",
			"# Packing\n\n- [ ] Passport\n- [ ] Charger",
			"Trips, Family",
			Pastel::Sky,
		),
		(
			"Bread",
			"500 g flour, 350 g water, 10 g salt.",
			"Recipes",
			Pastel::Butter,
		),
		(
			"Meeting with Sam",
			"Agree on the dates and who writes the report.",
			"Work",
			Pastel::Mint,
		),
		(
			"Cabin weekend",
			"Ask about the key.",
			"Trips",
			Pastel::Peach,
		),
		("Loose ends", "", "", Pastel::Lilac),
	] {
		let id = library.create(title, Vec::new());
		library.edit(&id, |note| {
			note.body = body.to_owned();
			note.color = color;
		});
		library.tag(&id, tags);
	}
	// Newest first is the order they are listed in.
	for (age, note) in library.notes.iter_mut().enumerate() {
		note.modified_ms = 1_000 - age as i64;
	}
	library
}

fn screen(Setup(handle, shown): Setup) -> Element {
	let steps = use_context_provider(crate::back::Steps::default);
	let store = use_hook(|| NotesStore {
		library: Signal::new(tagged_notes()),
		directory: Signal::new(None),
		fingerprint: Signal::new(None),
		error: Signal::new(None),
		edits: Signal::new(0),
		saved_edits: Signal::new(0),
	});
	*handle.0.borrow_mut() = Some((store, steps));
	let id = |title: &str| {
		let library = store.library.read();
		let note = library.notes.iter().find(|note| note.title == title);
		note.unwrap().id.clone()
	};
	let shown = shown.borrow().clone();
	rsx! {
		div { class: "app",
			match shown {
				Shown::Page => rsx! { NotesPage { store } },
				Shown::Opened(title) => rsx! { OpenedNote { store, id: id(title), on_close: |_| {} } },
				Shown::Nothing => rsx! {},
			}
		}
	}
}

/// Draws what changed, and gives the new things that can be pressed or
/// typed in, each with its label or else what it listens for.
fn drawn(dom: &mut VirtualDom) -> Controls {
	listeners(&dom.render_immediate_to_vec().edits)
}

fn listeners(edits: &[dioxus::core::Mutation]) -> Controls {
	use dioxus::core::{AttributeValue, Mutation};
	let label = |wanted| {
		edits.iter().find_map(|edit| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(text),
				id,
				..
			} if *id == wanted => Some(text.clone()),
			_ => None,
		})
	};
	edits
		.iter()
		.filter_map(|edit| match edit {
			Mutation::NewEventListener { name, id } if name != "mounted" => {
				Some((label(*id).unwrap_or_else(|| name.clone()), *id))
			}
			_ => None,
		})
		.collect()
}

fn press(dom: &mut VirtualDom, id: dioxus::core::ElementId) -> Controls {
	use dioxus::html::SerializedMouseData;
	let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
	let data = std::rc::Rc::new(data) as std::rc::Rc<dyn std::any::Any>;
	let event = dioxus::core::Event::new(data, true);
	dom.runtime().handle_event("click", event, id);
	drawn(dom)
}

fn type_in(dom: &mut VirtualDom, name: &str, id: dioxus::core::ElementId, text: &str) -> Controls {
	let data = SerializedFormData::new(text.into(), Vec::new());
	let data = PlatformEventData::new(Box::new(data));
	let data = std::rc::Rc::new(data) as std::rc::Rc<dyn std::any::Any>;
	let event = dioxus::core::Event::new(data, true);
	dom.runtime().handle_event(name, event, id);
	drawn(dom)
}

/// `ZENOSYNE_NOTE_PREVIEW=<dir>` saves what is shown as a page to look at.
fn preview(name: &str, dom: &VirtualDom) {
	let Ok(directory) = std::env::var("ZENOSYNE_NOTE_PREVIEW") else {
		return;
	};
	let html = dioxus_ssr::render(dom);
	for theme in ["light", "dark"] {
		std::fs::write(
			std::path::Path::new(&directory).join(format!("{name}-{theme}.html")),
			format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body>{html}</body></html>",
				crate::style::preview_css()
			),
		)
		.unwrap();
	}
}

type Controls = Vec<(String, dioxus::core::ElementId)>;

/// The first thing with that name, among those just drawn.
#[track_caller]
fn find(controls: &Controls, name: &str) -> dioxus::core::ElementId {
	let found = controls.iter().find(|(label, _)| label == name);
	found
		.unwrap_or_else(|| panic!("no {name} in {controls:?}"))
		.1
}

fn start(shown: Shown) -> (Handle, Setup, VirtualDom, Controls) {
	set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let setup = Setup::default();
	*setup.1.borrow_mut() = shown;
	let mut dom = VirtualDom::new_with_props(screen, setup.clone());
	let controls = listeners(&dom.rebuild_to_vec().edits);
	(setup.0.clone(), setup, dom, controls)
}

/// Edits start the wait before a save, which needs a clock to wait by.
fn clock() -> tokio::runtime::Runtime {
	tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap()
}

/// Where the list's controls are, in the order they are made: what comes
/// later on the page is made first. All stands before the tags.
const NEW: usize = 1;
const CARDS: usize = 3;
const TAGS: usize = CARDS + 5 + 1;

#[test]
fn a_tag_narrows_the_notes_and_one_started_there_has_it() {
	let clock = clock();
	let _clock = clock.enter();
	let (handle, _, mut dom, controls) = start(Shown::Page);
	let html = dioxus_ssr::render(&dom);
	assert!(
		!html.contains("modal-backdrop"),
		"a page of its own: {html}"
	);
	assert_eq!(html.matches("note-card-title").count(), 5, "{html}");
	preview("notes", &dom);

	let trips = controls[TAGS + 2].1;
	press(&mut dom, trips);
	let html = dioxus_ssr::render(&dom);
	assert_eq!(html.matches("note-card-title").count(), 2, "{html}");
	assert!(html.contains("Trip to Lisbon") && html.contains("Cabin weekend"));
	preview("notes-tag", &dom);

	press(&mut dom, controls[NEW].1);
	assert_eq!(handle.tags(""), ["Trips"]);
	// Nothing was written in it, so nothing of it is kept.
	handle.back(&mut dom);
	assert_eq!(handle.library().notes.len(), 5);
	let html = dioxus_ssr::render(&dom);
	assert_eq!(html.matches("note-card-title").count(), 2, "{html}");
}

#[test]
fn the_search_takes_a_tag() {
	let (_, _, mut dom, controls) = start(Shown::Page);
	let search = find(&controls, "input");
	for (query, notes) in [("#trip", 2), ("trip", 2), ("#trip to", 0), ("family", 1)] {
		type_in(&mut dom, "input", search, query);
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches("note-card-title").count(), notes, "{query}");
	}
}

#[test]
fn tags_go_on_and_off_an_open_note() {
	let clock = clock();
	let _clock = clock.enter();
	let (handle, _, mut dom, controls) = start(Shown::Page);
	let bread = controls[CARDS + 1].1;
	let opened = press(&mut dom, bread);
	preview("note", &dom);
	let remove = find(&opened, "Remove tag Recipes");
	let before = opened.iter().position(|(_, id)| *id == remove).unwrap() - 1;
	let adding = press(&mut dom, opened[before].1);
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("Tags in use"), "{html}");
	preview("note-tagging", &dom);

	press(&mut dom, find(&adding, "Add tag Trips"));
	assert_eq!(handle.tags("Bread"), ["Recipes", "Trips"]);
	let field = find(&adding, "input");
	type_in(&mut dom, "input", field, "#Weekend  baking, wo");
	assert_eq!(
		handle.tags("Bread"),
		["Recipes", "Trips", "Weekend baking"],
		"a comma ends one"
	);
	type_in(&mut dom, "input", field, "work");
	type_in(&mut dom, "submit", find(&adding, "submit"), "");
	assert_eq!(handle.tags("Bread")[3], "Work", "as other notes spell it");

	// Back closes the field, keeping what was typed, and then the note.
	type_in(&mut dom, "input", field, "gifts");
	handle.back(&mut dom);
	assert_eq!(handle.tags("Bread")[4], "gifts");
	assert!(!dioxus_ssr::render(&dom).contains("note-tag-form"));
	press(&mut dom, remove);
	assert_eq!(
		handle.tags("Bread"),
		["Trips", "Weekend baking", "Work", "gifts"]
	);
	handle.back(&mut dom);
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("notes-page"), "{html}");
	assert!(!html.contains("#Recipes"), "no note has it now: {html}");
}

#[test]
fn going_to_another_page_puts_the_open_note_away() {
	let (handle, setup, mut dom, controls) = start(Shown::Page);
	press(&mut dom, controls[NEW].1);
	assert_eq!(handle.library().notes.len(), 6);
	*setup.1.borrow_mut() = Shown::Nothing;
	dom.mark_dirty(ScopeId::APP);
	drawn(&mut dom);
	assert!(!dioxus_ssr::render(&dom).contains("note-surface"));
	assert_eq!(handle.library().notes.len(), 5);
}

#[test]
fn a_note_opened_from_elsewhere_takes_the_whole_screen() {
	let (_, _, dom, _) = start(Shown::Opened("Trip to Lisbon"));
	let html = dioxus_ssr::render(&dom);
	for wanted in ["full-sheet", "‹ Back", "#Trips", "#Family"] {
		assert!(html.contains(wanted), "{wanted}: {html}");
	}
	preview("note-opened", &dom);
}

#[test]
fn a_note_view_never_passes_html_through_and_styles_what_it_knows() {
	let html = dioxus_ssr::render_element(rsx! {
		NoteView { source: "# Hi\n\n**bold** <script>alert(1)</script>\n\n- [x] done".to_owned() }
	});
	assert!(!html.contains("<script>"), "{html}");
	assert!(html.contains("note-h1"), "{html}");
	assert!(html.contains("bold"), "{html}");
	assert!(html.contains('☑'), "{html}");
}

//! Notes: Markdown files in the notes directory, a setting of each device.
//!
//! The files are handled in `zenosyne_core::notes`, the same as on the
//! desktop. This is the phone's screen for them, and the section that
//! shows a thing's notes in the editors.

use std::time::Duration;

use crate::back::Back;
use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::config::CalendarSettings;
use zenosyne_core::habits::Library as HabitLibrary;
use zenosyne_core::notes::markdown::{self, Block, Inline, Marker};
use zenosyne_core::notes::tags::same;
use zenosyne_core::notes::{self, Library, Link, Pastel};

use crate::editor::MultilineInput;

/// How long typing must pause before the local copy is written.
const SAVE_AFTER: Duration = Duration::from_millis(400);
/// Shown while notes have nowhere to go.
const NO_DIRECTORY: &str = "Notes are not saved: choose a notes folder in Settings";

/// The note an editor asked to open, shared through context.
#[derive(Clone, Copy)]
pub struct NoteOpening(pub Signal<Option<String>>);

/// The notes on this device and their pending local saves.
#[derive(Clone, Copy, PartialEq)]
pub struct NotesStore {
	pub library: Signal<Library>,
	/// The notes directory, when one is set.
	directory: Signal<Option<std::path::PathBuf>>,
	/// The directory's fingerprint when it was last read.
	fingerprint: Signal<Option<u64>>,
	pub error: Signal<Option<String>>,
	/// Counts edits, so only the last of a burst of typing starts a save.
	edits: Signal<u64>,
	saved_edits: Signal<u64>,
}

impl NotesStore {
	pub fn new() -> Self {
		let directory = notes::directory();
		let mut error = None;
		let library = match &directory {
			Some(directory) => Library::load(directory),
			None => {
				error = Some(NO_DIRECTORY.to_owned());
				Library::default()
			}
		};
		Self {
			library: Signal::new(library),
			directory: Signal::new(directory),
			fingerprint: Signal::new(None),
			error: Signal::new(error),
			edits: Signal::new(0),
			saved_edits: Signal::new(0),
		}
	}

	/// Reads the directory again when its files changed.
	pub async fn reload_shared(mut self) {
		if *self.edits.peek() != *self.saved_edits.peek() {
			return;
		}
		let Some(directory) = self.directory.peek().clone() else {
			return;
		};
		let edits = *self.edits.peek();
		let seen = *self.fingerprint.peek();
		let wanted = directory.clone();
		let result = crate::editor::worker(move || {
			let fingerprint = notes::fingerprint(&wanted);
			let library = if seen == Some(fingerprint) {
				None
			} else {
				Some(Library::read(&wanted).map_err(|e| e.to_string())?)
			};
			Ok((fingerprint, library))
		})
		.await;
		// Do not replace typing, a local save, or a newly selected directory
		// with the result of a read that began before it.
		if self.directory.peek().as_ref() != Some(&directory)
			|| *self.edits.peek() != edits
			|| *self.saved_edits.peek() != edits
		{
			return;
		}
		match result {
			Ok((fingerprint, library)) => {
				if let Some(mut library) = library {
					library.adopt_identities(&self.library.peek());
					if library != *self.library.peek() {
						self.library.set(library);
					}
				}
				self.fingerprint.set(Some(fingerprint));
			}
			Err(error) => log::warn!("Could not reload notes: {error}"),
		}
	}

	fn save_local(mut self) -> bool {
		let Some(directory) = self.directory.peek().clone() else {
			self.error.set(Some(NO_DIRECTORY.into()));
			return false;
		};
		let result = self.library.peek().save(&directory);
		match result {
			Ok(saved) => {
				self.library.write().saved(&saved);
				self.error.set(None);
				self.saved_edits.set(*self.edits.peek());
				true
			}
			Err(error) => {
				let mut message = self.error;
				message.set(Some(format!("Could not save notes: {error}")));
				false
			}
		}
	}

	pub fn configure(mut self, value: &str) -> Result<(), String> {
		#[cfg(target_os = "android")]
		if !value.trim().is_empty() && !value.trim().starts_with("content://") {
			return Err("Use Choose folder to grant access to your notes folder".into());
		}
		let settings = zenosyne_core::config::NotesSettings {
			directory: value.trim().into(),
		};
		let path = settings.path();
		if path == *self.directory.peek() {
			return Ok(());
		}
		let mut next = match &path {
			Some(path) => Library::read(path).map_err(|e| e.to_string())?,
			None => Library::default(),
		};
		let configured = self.directory.peek().is_some();
		let pending = *self.edits.peek() != *self.saved_edits.peek();
		if configured && pending && !self.save_local() {
			return Err("Could not save pending notes in the previous folder".into());
		}
		if self.directory.peek().is_none() {
			next.notes.extend(self.library.peek().notes.clone());
			if !next.notes.is_empty()
				&& let Some(path) = &path
			{
				let saved = next.save(path).map_err(|e| e.to_string())?;
				next.saved(&saved);
			}
		}
		zenosyne_core::config::save_notes_directory(&settings.directory)
			.map_err(|e| e.to_string())?;
		self.library.set(next);
		self.directory.set(path.clone());
		self.fingerprint.set(None);
		self.saved_edits.set(*self.edits.peek());
		self.error.set(path.is_none().then(|| NO_DIRECTORY.into()));
		Ok(())
	}

	fn open_external(mut self, id: &str) {
		if !self.save_local() {
			return;
		}
		let directory = self.directory.peek().clone();
		let file = self.library.peek().note(id).and_then(|n| n.file.clone());
		if let (Some(directory), Some(file)) = (directory, file) {
			spawn_forever(async move {
				let result =
					tokio::task::spawn_blocking(move || notes::open_file(&directory, &file)).await;
				let error = match result {
					Ok(Ok(())) => None,
					Ok(Err(error)) => Some(error.to_string()),
					Err(error) => Some(error.to_string()),
				};
				self.error.set(error);
			});
		}
	}

	/// Saves after typing pauses.
	pub fn touched(mut self) {
		let edit = *self.edits.peek() + 1;
		self.edits.set(edit);
		// Leaving the note must not cancel the local save.
		spawn_forever(async move {
			tokio::time::sleep(SAVE_AFTER).await;
			if *self.edits.peek() == edit {
				self.save_local();
			}
		});
	}

	pub fn refresh(self) {
		if *self.edits.peek() != *self.saved_edits.peek() {
			self.save_local();
		} else {
			spawn_forever(async move {
				self.reload_shared().await;
			});
		}
	}

	/// Puts a note away, saving what the pause in typing has yet to. An
	/// untouched new note is not worth keeping.
	fn close(mut self, id: &str) {
		let blank = self
			.library
			.peek()
			.note(id)
			.is_some_and(notes::Note::is_blank);
		if blank {
			self.library.write().delete(id);
		}
		if blank || *self.edits.peek() != *self.saved_edits.peek() {
			self.save_local();
		}
	}
}

/// Folder setup is device-local; sync the chosen folders to share Markdown.
#[component]
pub fn NotesSettings(
	config: Signal<zenosyne_core::config::Config>,
	/// Off where the page around it already says this is about notes.
	#[props(default = true)]
	heading: bool,
) -> Element {
	let store = use_context::<NotesStore>();
	let mut input = use_signal(|| zenosyne_core::config::NotesSettings::load().directory);
	let mut problem = use_signal(|| None::<String>);
	#[cfg(target_os = "android")]
	use_future(move || async move {
		loop {
			tokio::time::sleep(Duration::from_millis(500)).await;
			match notes::android::request(serde_json::json!({"op":"selection"})) {
				Ok(result) => {
					if let Some(value) = result["directory"].as_str() {
						input.set(value.to_owned());
						match store.configure(value) {
							Ok(()) => {
								config.set(crate::day::load_config());
								problem.set(None);
							}
							Err(error) => problem.set(Some(error)),
						}
					}
				}
				Err(error) => problem.set(Some(error.to_string())),
			}
		}
	});
	#[cfg(target_os = "android")]
	let picker = rsx! {
			button { class: "btn", onclick: move |_| {
				if let Err(error) = notes::android::request(serde_json::json!({"op":"pick"})) { problem.set(Some(error.to_string())); }
			}, "Choose folder" }
	};
	#[cfg(not(target_os = "android"))]
	let picker: Element = rsx! {};
	rsx! {
		if heading { h3 { class: "settings-heading", "Notes" } }
		div { class: "settings-title",
			label { r#for: "settings-notes-folder", "Notes folder" }
			crate::app::settings::Info { title: "Notes folder", text: "Sync this folder with your desktop notes folder to see the same Markdown notes on both devices. Colors, connections and tags use database sync." }
		}
		input {
			id: "settings-notes-folder", class: "client-input", value: "{input}",
			placeholder: "Notes folder", oninput: move |event| input.set(event.value()),
		}
		div { class: "sheet-row",
			{picker}
			button { class: "btn", onclick: move |_| {
				match store.configure(&input()) {
					Ok(()) => { config.set(crate::day::load_config()); problem.set(None); }
					Err(error) => problem.set(Some(error)),
				}
			}, "Apply" }
		}
		if let Some(error) = problem() { p { class: "error-text", role: "alert", "{error}" } }
	}
}

/// What a note connects to for this event. Every occurrence of a habit's
/// events leads to the habit itself, as on the desktop. `None` for what cannot
/// have notes: sleep, and a habit event not connected to any habit.
pub fn target_of(
	event: &Event,
	settings: &CalendarSettings,
	habits: &HabitLibrary,
) -> Option<Link> {
	notes::calendar_target(event, settings, habits, std::iter::empty())
}

/// [`target_of`], with the habits the calendar has loaded, if any.
pub fn target_with(
	event: &Event,
	settings: &CalendarSettings,
	habits: Option<Signal<HabitLibrary>>,
) -> Option<Link> {
	match habits {
		Some(habits) => target_of(event, settings, &habits.read()),
		None => target_of(event, settings, &HabitLibrary::default()),
	}
}

/// The habits the calendar has loaded, for what habit events' notes attach to.
pub fn use_habits() -> Option<Signal<HabitLibrary>> {
	try_use_context::<crate::habits::EventNames>().map(|names| names.0)
}

pub use notes::habit_link;

/// The connection to an event, time block or task in its own right, rather
/// than through the habit it counts towards. `None` for habit events and sleep.
fn item_target(event: &Event, settings: &CalendarSettings) -> Option<Link> {
	if !own_notes(event) {
		return None;
	}
	notes::calendar_target(
		event,
		settings,
		&HabitLibrary::default(),
		std::iter::empty(),
	)
}

/// Whether notes can connect to an event in its own right, rather than
/// through the habit it counts towards.
fn own_notes(event: &Event) -> bool {
	event.details.sleep.is_none() && !event.is_habit()
}

/// The connection this app used to make to a task, by its calendar event ID,
/// which still shows the notes connected that way.
pub fn former_target_of(event: &Event, settings: &CalendarSettings) -> Option<Link> {
	let target = item_target(event, settings)?;
	(target.id != event.id).then(|| Link {
		id: event.id.clone(),
		..target
	})
}

/// The note the icon on an event's block opens, when notes are connected to
/// it: the most recently changed of them.
pub fn newest_note(
	library: &Library,
	event: &Event,
	settings: &CalendarSettings,
	habits: &HabitLibrary,
) -> Option<String> {
	[
		target_of(event, settings, habits),
		former_target_of(event, settings),
	]
	.into_iter()
	.flatten()
	.flat_map(|link| library.linked(&link))
	.max_by_key(|note| note.modified_ms)
	.map(|note| note.id.clone())
}

pub(crate) fn pastel_css(color: Pastel) -> String {
	let (red, green, blue) = color.rgb();
	format!("background: rgb({red},{green},{blue}); color: #1f1f1f;")
}

pub(crate) fn open_link(url: String) {
	spawn_forever(async move {
		let _ = tokio::task::spawn_blocking(move || calendar::oauth::open_in_browser(&url)).await;
	});
}

/// A note's tags, to read on its card.
fn card_tags(note: &notes::Note) -> Element {
	if note.tags.is_empty() {
		return rsx! {};
	}
	rsx! {
		span { class: "note-tags",
			for tag in note.tags.iter() {
				span { key: "{tag}", class: "note-tag", "#{tag}" }
			}
		}
	}
}

/// The Notes page: the list, which a search and a tag narrow, or the note
/// open from it in its place.
#[component]
pub fn NotesPage(store: NotesStore) -> Element {
	let mut query = use_signal(String::new);
	let mut only = use_signal(|| None::<String>);
	let mut open = use_signal(|| None::<String>);
	let mut library = store.library;

	if let Some(id) = open().filter(|id| library.read().note(id).is_some()) {
		// Before the list is drawn, so that it never shows a note just dropped.
		let leave = move |()| {
			if let Some(id) = open.take() {
				store.close(&id);
			}
		};
		return rsx! {
			main { class: "full-page note-page", aria_label: "Note",
				Back { undo: leave }
				NoteEditor { key: "{id}", id, store, back: "‹ Notes", on_back: leave }
			}
		};
	}

	let tags = library.read().tags();
	// A tag that no note has any more narrows nothing.
	let chosen = only().and_then(|only| {
		let known = tags.iter().find(|tag| same(&tag.name, &only));
		known.map(|tag| tag.name.clone())
	});
	let total = library.read().notes.len();
	let rows: Vec<Element> = library
		.read()
		.search(&query())
		.into_iter()
		.filter(|note| chosen.as_ref().is_none_or(|tag| note.has_tag(tag)))
		.map(|note| {
			let id = note.id.clone();
			let style = pastel_css(note.color);
			let title = note.display_title().to_owned();
			let preview = markdown::plain(&note.body, 120);
			let tags = card_tags(note);
			rsx! {
				button {
					key: "{note.id}",
					class: "note-card",
					style: "{style}",
					onclick: move |_| open.set(Some(id.clone())),
					span { class: "note-card-title", "{title}" }
					if !preview.is_empty() {
						span { class: "note-card-preview", "{preview}" }
					}
					{tags}
				}
			}
		})
		.collect();
	let empty = rows.is_empty();
	let new_tag = chosen.clone();

	rsx! {
		main { class: "full-page notes-page", aria_label: "Notes",
			header { class: "full-page-head",
				{crate::page_title::view(zenosyne_core::quick_menu::Page::Notes, "Notes")}
				button {
					class: "btn small",
					onclick: move |_| store.refresh(),
					"Refresh"
				}
				button {
					class: "btn small primary",
					onclick: move |_| {
						let id = library.write().create("", Vec::new());
						// Started among the notes with a tag, it is one of them.
						if let Some(tag) = &new_tag {
							library.write().tag(&id, tag);
						}
						open.set(Some(id));
					},
					"New"
				}
			}
			div { class: "modal-body editor-body full-page-body",
				if let Some(message) = (store.error)() {
					p { class: "editor-error", role: "alert", "{message}" }
				}
				input {
					class: "client-input",
					r#type: "search",
					placeholder: "Search titles, text and tags",
					aria_label: "Search notes",
					value: "{query}",
					oninput: move |event| query.set(event.value()),
				}
				if !tags.is_empty() {
					div { class: "people-filters", role: "group", aria_label: "Show",
						button {
							key: "",
							class: "nav-tab people-filter",
							aria_pressed: chosen.is_none().to_string(),
							onclick: move |_| only.set(None),
							"All"
							span { class: "people-filter-count", "{total}" }
						}
						for tag in tags {
							button {
								key: "{tag.name}",
								class: "nav-tab people-filter",
								aria_pressed: (chosen.as_ref() == Some(&tag.name)).to_string(),
								onclick: {
									let name = tag.name.clone();
									move |_| only.set(Some(name.clone()))
								},
								"#{tag.name}"
								span { class: "people-filter-count", "{tag.notes}" }
							}
						}
					}
				}
				if empty {
					p { class: "empty-note",
						if query().trim().is_empty() { "No notes yet." } else { "No notes match." }
					}
				}
				div { class: "note-cards", {rows.into_iter()} }
			}
		}
	}
}

/// A note opened from somewhere else, such as an event's editor. It takes the
/// whole screen, and closing it leads back there.
#[component]
pub fn OpenedNote(store: NotesStore, id: String, on_close: EventHandler<()>) -> Element {
	rsx! {
		div { class: "modal-backdrop editor-backdrop full-backdrop",
			Back { undo: on_close }
			div { class: "modal editor full-sheet", role: "dialog", aria_label: "Note",
				NoteEditor { key: "{id}", id, store, back: "‹ Back", on_back: on_close }
			}
		}
	}
}

#[component]
fn NoteEditor(
	id: String,
	store: NotesStore,
	/// The words on the button that leaves the note.
	back: &'static str,
	on_back: EventHandler<()>,
) -> Element {
	let mut library = store.library;
	let mut viewing = use_signal(|| false);
	let mut confirm_delete = use_signal(|| false);
	// However it is left, such as for another page.
	let left = id.clone();
	use_drop(move || store.close(&left));

	let Some(note) = library.read().note(&id).cloned() else {
		return rsx! {};
	};
	let surface = pastel_css(note.color);

	let swatches = Pastel::ALL.into_iter().map(|color| {
		let id = id.clone();
		let (red, green, blue) = color.rgb();
		let chosen = color == note.color;
		rsx! {
			button {
				key: "{color.name()}",
				class: "note-swatch",
				style: "background: rgb({red},{green},{blue});",
				title: "{color.name()}",
				aria_label: "{color.name()}",
				aria_pressed: chosen.to_string(),
				onclick: move |_| {
					library.write().edit(&id, |note| note.color = color);
					store.touched();
				},
			}
		}
	});

	let title_id = id.clone();
	let body_id = id.clone();
	let delete_id = id.clone();
	let external_id = id.clone();

	rsx! {
		div { class: "modal-head",
			button {
				class: "btn small",
				onclick: move |_| on_back.call(()),
				"{back}"
			}
			div { class: "spacer" }
			button {
				class: "nav-tab",
				aria_pressed: (!viewing()).to_string(),
				onclick: move |_| viewing.set(false),
				"Edit"
			}
			button {
				class: "nav-tab",
				aria_pressed: viewing().to_string(),
				onclick: move |_| viewing.set(true),
				"View"
			}
		}
		div { class: "modal-body editor-body full-page-body",
			if let Some(message) = (store.error)() {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			div { class: "note-surface", style: "{surface}",
				input {
					class: "note-title",
					r#type: "text",
					placeholder: "Title",
					aria_label: "Title",
					value: "{note.title}",
					oninput: move |event| {
						library.write().edit(&title_id, |note| note.title = event.value());
						store.touched();
					},
				}
				NoteTags { id: id.clone(), store }
				if viewing() {
					NoteView { source: note.body.clone() }
				} else {
					MultilineInput {
						class: "note-text",
						label: "Note text",
						placeholder: "Write in Markdown",
						value: note.body.clone(),
						on_input: move |value| {
							library.write().edit(&body_id, |note| note.body = value);
							store.touched();
						},
					}
				}
			}
			button { class: "btn", onclick: move |_| store.open_external(&external_id), "Open in default app" }
			div { class: "note-swatches", {swatches} }
			if confirm_delete() {
				Back { undo: move |()| confirm_delete.set(false) }
				p { class: "hint", "Delete this note from all devices?" }
				div { class: "sheet-row",
					button {
						class: "btn danger",
						onclick: move |_| {
							library.write().delete(&delete_id);
							store.touched();
							on_back.call(());
						},
						"Delete"
					}
					button { class: "btn", onclick: move |_| confirm_delete.set(false), "Keep" }
				}
			} else {
				button {
					class: "btn danger",
					onclick: move |_| confirm_delete.set(true),
					"Delete note"
				}
			}
		}
	}
}

/// How many of the tags already in use are offered at once.
const SUGGESTED: usize = 12;

/// An open note's tags: each with a button that takes it off, and a field for
/// more that offers the ones other notes have.
#[component]
fn NoteTags(id: String, store: NotesStore) -> Element {
	let mut library = store.library;
	let mut adding = use_signal(|| false);
	let mut typed = use_signal(String::new);
	let owner = id.clone();
	let add = use_callback(move |text: String| {
		if library.write().tag(&owner, &text) {
			store.touched();
		}
	});
	// Leaving the field keeps the tag being typed.
	let done = use_callback(move |()| {
		add.call(typed.take());
		adding.set(false);
	});
	let tags = library
		.read()
		.note(&id)
		.map(|note| note.tags.clone())
		.unwrap_or_default();
	let suggested = if adding() {
		library.read().suggested_tags(&id, &typed.read())
	} else {
		Vec::new()
	};

	rsx! {
		div { class: "note-tags", role: "group", aria_label: "Tags",
			for tag in tags {
				span { key: "{tag}", class: "note-tag",
					"#{tag}"
					button {
						class: "note-tag-remove",
						title: "Remove tag",
						aria_label: "Remove tag {tag}",
						onclick: {
							let (id, tag) = (id.clone(), tag.clone());
							move |_| {
								if library.write().untag(&id, &tag) {
									store.touched();
								}
							}
						},
						"×"
					}
				}
			}
			if !adding() {
				button {
					class: "note-tag note-tag-add",
					onclick: move |_| adding.set(true),
					"+ Tag"
				}
			}
		}
		if adding() {
			Back { undo: done }
			form {
				class: "note-tag-form",
				onsubmit: move |event| {
					event.prevent_default();
					add.call(typed.take());
				},
				input {
					class: "client-input",
					r#type: "text",
					placeholder: "Tag",
					aria_label: "New tag",
					autocomplete: "off",
					autocapitalize: "none",
					enterkeyhint: "done",
					value: "{typed}",
					onmounted: move |event| async move { let _ = event.set_focus(true).await; },
					// A comma ends a tag, so several can be typed in a row.
					oninput: move |event| {
						let text = event.value();
						match text.rsplit_once(',') {
							Some((whole, rest)) => {
								add.call(whole.to_owned());
								typed.set(rest.trim_start().to_owned());
							}
							None => typed.set(text),
						}
					},
				}
				if !typed.read().trim().is_empty() {
					button { class: "btn small primary", r#type: "submit", "Add" }
				}
				button { class: "btn small", r#type: "button", onclick: move |_| done.call(()), "Done" }
			}
			if !suggested.is_empty() {
				div { class: "note-tags", role: "group", aria_label: "Tags in use",
					for tag in suggested.into_iter().take(SUGGESTED) {
						button {
							key: "{tag}",
							class: "note-tag note-tag-add",
							aria_label: "Add tag {tag}",
							onclick: {
								let tag = tag.clone();
								move |_| {
									add.call(tag.clone());
									typed.set(String::new());
								}
							},
							"+ {tag}"
						}
					}
				}
			}
		}
	}
}

/// The View tab. Nothing is ever put in the page as HTML, so whatever a note
/// holds shows as text.
#[component]
pub(crate) fn NoteView(source: String) -> Element {
	let blocks = markdown::parse(&source);
	rsx! {
		div { class: "note-view",
			for (index, block) in blocks.into_iter().enumerate() {
				{block_view(index, block)}
			}
		}
	}
}

fn block_view(key: usize, block: Block) -> Element {
	match block {
		Block::Heading { level, text } => {
			let class = format!("note-h note-h{}", level.clamp(1, 4));
			rsx! { div { key: "{key}", class: "{class}", role: "heading", {inlines(text)} } }
		}
		Block::Paragraph(text) => rsx! { p { key: "{key}", {inlines(text)} } },
		Block::Quote(text) => rsx! { blockquote { key: "{key}", {inlines(text)} } },
		Block::Code(code) => rsx! { pre { key: "{key}", code { "{code}" } } },
		Block::Rule => rsx! { hr { key: "{key}" } },
		Block::Item {
			depth,
			marker,
			text,
		} => {
			let margin = depth * 18;
			let mark = match marker {
				Marker::Bullet => "•".to_owned(),
				Marker::Number(number) => format!("{number}."),
				Marker::Check(true) => "☑".to_owned(),
				Marker::Check(false) => "☐".to_owned(),
				Marker::Continued => String::new(),
			};
			rsx! {
				div { key: "{key}", class: "note-item", style: "margin-left: {margin}px;",
					span { class: "note-mark", "{mark}" }
					span { {inlines(text)} }
				}
			}
		}
	}
}

fn inlines(runs: Vec<Inline>) -> Element {
	rsx! {
		for (index, run) in runs.into_iter().enumerate() {
			{inline(index, run)}
		}
	}
}

fn inline(key: usize, run: Inline) -> Element {
	let mut class = String::from("note-run");
	for (on, name) in [
		(run.bold, " bold"),
		(run.italic, " italic"),
		(run.strike, " strike"),
		(run.code, " code"),
	] {
		if on {
			class.push_str(name);
		}
	}
	// `markdown` only lets web and mail links through.
	match run.link {
		Some(url) => rsx! {
			button {
				key: "{key}",
				class: "linklike {class}",
				onclick: move |_| open_link(url.clone()),
				"{run.text}"
			}
		},
		None => rsx! { span { key: "{key}", class: "{class}", "{run.text}" } },
	}
}

/// The Notes section of an editor: what is connected to this item.
#[component]
pub fn LinkedNotes(
	target: Link,
	/// Another connection to the same item whose notes show here too.
	#[props(default)]
	former: Option<Link>,
	/// A note was started here. An event's editor holds it so Save can put
	/// it on as much of a series as its scope says; it is on the occurrence
	/// already, so it is never left unconnected.
	#[props(default)]
	on_created: Option<EventHandler<String>>,
	/// Existing attachments in an event editor wait for Save.
	#[props(default)]
	staged_notes: Vec<(String, bool)>,
	#[props(default)] on_attach: Option<EventHandler<String>>,
) -> Element {
	let Some(NoteOpening(mut opening)) = try_use_context::<NoteOpening>() else {
		return rsx! {};
	};
	let Some(store) = try_use_context::<NotesStore>() else {
		return rsx! {};
	};
	let mut library = store.library;
	let mut attaching = use_signal(|| false);
	let mut attach_button = use_signal(|| None::<std::rc::Rc<MountedData>>);
	let dismiss = use_callback(move |_| {
		attaching.set(false);
		if let Some(button) = attach_button.peek().clone() {
			spawn(async move {
				let _ = button.set_focus(true).await;
			});
		}
	});
	let new_target = target.clone();
	let new_target_for_attach = target.clone();
	let linked = library
		.read()
		.search("")
		.into_iter()
		.filter(|note| attached(note, &target, former.as_ref(), &staged_notes))
		.cloned()
		.collect::<Vec<_>>();
	let rows: Vec<Element> = linked
		.iter()
		.map(|note| {
			let id = note.id.clone();
			let style = pastel_css(note.color);
			let title = note.display_title().to_owned();
			rsx! {
				button {
					key: "{note.id}",
					class: "note-card",
					style: "{style}",
					onclick: move |_| opening.set(Some(id.clone())),
					span { class: "note-card-title", "{title}" }
				}
			}
		})
		.collect();
	rsx! {
		div { class: "editor-field",
			span { class: "editor-label", "Notes" }
			if !rows.is_empty() {
				div { class: "note-cards", {rows.into_iter()} }
			}
			button {
				class: "btn small note-attach-button",
				aria_haspopup: "dialog",
				aria_expanded: attaching(),
				onmounted: move |event| attach_button.set(Some(event.data())),
				onclick: move |_| attaching.set(true),
				"Attach note"
			}
			if attaching() {
				AttachNoteDialog {
					store, target, former, staged_notes,
					on_create: move |_| {
						attaching.set(false);
						let id = library.write().create("", vec![new_target.clone()]);
						store.touched();
						if let Some(created) = on_created {
							created.call(id.clone());
						}
						opening.set(Some(id));
					},
					on_attach: move |id: String| {
						if let Some(attach) = on_attach {
							attach.call(id);
						} else {
							library.write().connect(&id, new_target_for_attach.clone());
							store.touched();
						}
						dismiss.call(());
					},
					on_close: move |_| dismiss.call(()),
				}
			}
		}
	}
}

fn attached(
	note: &notes::Note,
	target: &Link,
	former: Option<&Link>,
	staged: &[(String, bool)],
) -> bool {
	staged
		.iter()
		.find(|(id, _)| *id == note.id)
		.map(|(_, connected)| *connected)
		.unwrap_or_else(|| {
			note.is_linked(target) || former.is_some_and(|link| note.is_linked(link))
		})
}

#[component]
fn AttachNoteDialog(
	store: NotesStore,
	target: Link,
	former: Option<Link>,
	staged_notes: Vec<(String, bool)>,
	on_create: EventHandler<()>,
	on_attach: EventHandler<String>,
	on_close: EventHandler<()>,
) -> Element {
	let mut query = use_signal(String::new);
	let library = store.library.read();
	let choices: Vec<_> = library
		.search(&query())
		.into_iter()
		.filter(|note| !attached(note, &target, former.as_ref(), &staged_notes))
		.collect();
	let empty = choices.is_empty();
	let empty_message = if !query().trim().is_empty() {
		"No notes match your search."
	} else if library.notes.is_empty() {
		"No notes yet. Create your first note."
	} else {
		"All notes are already attached."
	};
	rsx! {
		div {
			class: "modal-backdrop note-attach-backdrop",
			onclick: move |event| { event.stop_propagation(); on_close.call(()); },
			onpointerdown: move |event| event.stop_propagation(),
			onkeydown: move |event| {
				event.stop_propagation();
				if event.key() == Key::Escape {
					event.prevent_default();
					on_close.call(());
				}
			},
			Back { undo: on_close }
			div {
				class: "modal note-attach-dialog",
				role: "dialog", aria_modal: "true", aria_label: "Attach note",
				onclick: move |event| event.stop_propagation(),
				onmounted: move |_| {
					document::eval(r#"
						const dialog = document.querySelector('.note-attach-dialog');
						dialog.addEventListener('keydown', event => {
							if (event.key !== 'Tab') return;
							const controls = dialog.querySelectorAll('button, input');
							const first = controls[0], last = controls[controls.length - 1];
							if (event.shiftKey && document.activeElement === first) {
								event.preventDefault(); last.focus();
							} else if (!event.shiftKey && document.activeElement === last) {
								event.preventDefault(); first.focus();
							}
						});
					"#);
				},
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Notes)} "Attach note" }
					button {
						class: "modal-close", aria_label: "Close attach note",
						onclick: move |_| on_close.call(()), "×"
					}
				}
				div { class: "note-attach-controls",
					button { class: "btn primary", onclick: move |_| on_create.call(()), "New note" }
					input {
						class: "client-input", r#type: "search",
						placeholder: "Search notes", aria_label: "Search notes",
						value: "{query}",
						oninput: move |event| query.set(event.value()),
						onmounted: move |event| async move { let _ = event.set_focus(true).await; },
					}
				}
				div { class: "note-cards note-attach-list",
					if empty { p { class: "empty-note", role: "status", "{empty_message}" } }
					for note in choices {
						{
							let id = note.id.clone();
							let style = pastel_css(note.color);
							let title = note.display_title().to_owned();
							let preview = markdown::plain(&note.body, 90);
							let tags = card_tags(note);
							rsx! {
								button {
									key: "{id}", class: "note-card", style: "{style}",
									onclick: move |_| on_attach.call(id.clone()),
									span { class: "note-card-title", "{title}" }
									if !preview.is_empty() { span { class: "note-card-preview", "{preview}" } }
									{tags}
								}
							}
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests;

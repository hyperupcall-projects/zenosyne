//! Picture- and text-to-event extraction and a review queue. Nothing is saved
//! until Add.
use crate::{
	app::{Message, State},
	blocking, calendar, inbox,
	ui::button,
};
use iced::{
	Element, Task,
	widget::{Space, column, row, text, text_editor},
};
use std::process::{Command, Stdio};
use zenosyne_core::ai_input::clipboard::{self, Attachment};

struct StagedAttachment {
	file: Attachment,
	preview: Option<iced::widget::image::Handle>,
}

#[derive(Default)]
pub struct Session {
	/// The text to read events from, typed or pasted in.
	pub text: text_editor::Content,
	attachments: Vec<StagedAttachment>,
	loading_attachments: bool,
	/// A picture or text is being read: `reading` says which.
	pub busy: bool,
	reading: Origin,
	/// The camera or the file picker being waited on.
	fetching: Option<Source>,
	/// The picture taken or chosen, shown while it is read and afterwards.
	picture: Option<iced::widget::image::Handle>,
	/// What the form held before the first proposal took it over.
	resume: Option<calendar::DraftKind>,
	pub error: Option<String>,
	pub events: Vec<calendar::EditDraft>,
	pub selected: Option<usize>,
	pub(super) adding_all: bool,
	generation: u64,
}
impl Session {
	/// Forgets the last picture, before another way of adding starts.
	pub(crate) fn clear_picture(&mut self) {
		self.picture = None;
		self.error = None;
	}

	/// Stops waiting for whatever is being fetched or read. Its answer, when
	/// it comes, is ignored.
	pub(crate) fn call_off(&mut self) {
		self.clear_picture();
		self.busy = false;
		self.loading_attachments = false;
		self.fetching = None;
	}
}
/// What the proposed events were read from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Origin {
	#[default]
	Picture,
	Text,
	Clipboard,
	Voice,
}
impl Origin {
	fn noun(self) -> &'static str {
		match self {
			Origin::Picture => "picture",
			Origin::Text => "text",
			Origin::Clipboard => "clipboard input",
			Origin::Voice => "recording",
		}
	}
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
	Camera,
	File,
}
#[derive(Debug, Clone)]
pub enum Action {
	Import(Source),
	/// The picture an import came back with, or `None` if none was chosen.
	Fetched(u64, Result<Option<Attachment>, String>),
	TextEdit(text_editor::Action),
	Paste,
	PasteScreenshot,
	AttachFiles,
	ClipboardText(u64, Option<String>),
	AttachmentsLoaded(u64, Vec<Result<Attachment, String>>),
	RemoveAttachment(usize),
	ImportText,
	Loaded(u64, Result<Option<Vec<Found>>, String>),
	Select(usize),
	Remove(usize),
	AddAll,
}
pub use zenosyne_core::ai_input::image::Found;
fn msg(a: Action) -> Message {
	Message::Inbox(inbox::Action::Image(a))
}
fn locked(state: &State) -> bool {
	state.inbox.image.busy
		|| state.inbox.voice.active()
		|| state
			.inbox
			.draft
			.as_ref()
			.is_none_or(|d| d.saving || d.fetching)
}
pub(crate) fn stash(state: &mut State) {
	if let Some(i) = state.inbox.image.selected
		&& state
			.inbox
			.draft
			.as_ref()
			.is_some_and(|d| d.kind == Some(calendar::DraftKind::Event))
		&& let Some(draft) = inbox::creation::entry(state).cloned()
		&& let Some(slot) = state.inbox.image.events.get_mut(i)
	{
		*slot = draft;
	}
}
pub(crate) fn select(state: &mut State, i: usize) {
	if i >= state.inbox.image.events.len() {
		return;
	}
	let from = state.inbox.draft.as_ref().and_then(|d| d.kind);
	let _ = inbox::creation::select(state, calendar::DraftKind::Event);
	// The form may not have been able to take the event on just yet.
	if state.inbox.draft.as_ref().and_then(|d| d.kind) != Some(calendar::DraftKind::Event) {
		return;
	}
	if state.inbox.image.selected.is_none() {
		inbox::creation::set_event_aside(state);
		state.inbox.image.resume = (from != Some(calendar::DraftKind::Event))
			.then(|| from.unwrap_or(calendar::DraftKind::Task));
	}
	show(state, i);
}

/// Puts a proposal in the event form, which is already open.
fn show(state: &mut State, i: usize) {
	stash(state);
	if let Some(draft) = state.inbox.image.events.get(i).cloned() {
		state.calendar.edit_draft = Some(draft);
		state.inbox.image.selected = Some(i);
		state.calendar.error = None;
		state.inbox.draft.as_mut().unwrap().error = None;
	}
}
/// Removes a confirmed proposal and selects the next one, if any.
pub fn saved(state: &mut State) -> bool {
	if state
		.inbox
		.draft
		.as_ref()
		.is_none_or(|d| d.kind != Some(calendar::DraftKind::Event))
	{
		return false;
	}
	let Some(i) = state.inbox.image.selected.take() else {
		return false;
	};
	state.inbox.image.events.remove(i);
	state.inbox.preview = None;
	if state.inbox.image.events.is_empty() {
		return false;
	}
	state.inbox.draft.as_mut().unwrap().saving = false;
	show(state, i.min(state.inbox.image.events.len() - 1));
	true
}

pub(crate) fn add_next(state: &mut State) -> Task<Message> {
	let task = inbox::update(state, inbox::Action::Create);
	if state.inbox.draft.as_ref().is_none_or(|draft| !draft.saving) {
		state.inbox.image.adding_all = false;
	}
	task
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::ClipboardText(id, value) => {
			let session = &mut state.inbox.image;
			if !session.loading_attachments || session.generation != id {
				return Task::none();
			}
			if let Some(value) = value.filter(|value| !value.is_empty()) {
				session
					.text
					.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
						std::sync::Arc::new(value),
					)));
				session.busy = false;
				session.loading_attachments = false;
			} else {
				return stage_screenshot(id);
			}
		}
		Action::AttachmentsLoaded(id, results) => {
			let session = &mut state.inbox.image;
			if !session.loading_attachments || session.generation != id {
				return Task::none();
			}
			session.loading_attachments = false;
			session.busy = false;
			for result in results {
				match result {
					Ok(file) => {
						let preview = preview(&file);
						session.attachments.push(StagedAttachment { file, preview });
					}
					Err(error) => session.error = Some(error),
				}
			}
		}
		Action::Loaded(id, result) => {
			if !state.inbox.image.busy
				|| state.inbox.image.loading_attachments
				|| state.inbox.image.fetching.is_some()
				|| state.inbox.image.generation != id
			{
				return Task::none();
			}
			state.inbox.image.busy = false;
			let origin = state.inbox.image.reading;
			match result {
				Ok(Some(found)) => {
					state.inbox.image.error = propose(state, found, origin).err();
				}
				Ok(None) => {}
				Err(e) => state.inbox.image.error = Some(e),
			}
		}
		Action::Fetched(id, result) => {
			let session = &mut state.inbox.image;
			if session.fetching.is_none() || session.generation != id {
				return Task::none();
			}
			session.fetching = None;
			match result {
				Ok(Some(file)) => {
					session.picture = preview(&file);
					let settings = state.config.voice.clone();
					return run_live_input(move || {
						zenosyne_core::ai_input::image::extract(
							file.image().unwrap_or_default(),
							&settings,
						)
						.map(Some)
						.map_err(|e| e.to_string())
					})
					.map(move |r| msg(Action::Loaded(id, r)));
				}
				Ok(None) => {
					session.busy = false;
					// Closing the file picker leaves nothing to show.
					if session.picture.is_none()
						&& let Some(draft) = state.inbox.draft.as_mut()
					{
						draft.capture = inbox::Capture::Manual;
					}
				}
				Err(error) => {
					session.busy = false;
					session.error = Some(error);
				}
			}
		}
		_ if locked(state) => {}
		Action::Import(source) => {
			let id = begin(state, Origin::Picture);
			state.inbox.image.fetching = Some(source);
			return run_live_input(move || fetch(source).map_err(|e| e.to_string()))
				.map(move |r| msg(Action::Fetched(id, r)));
		}
		Action::TextEdit(action) => state.inbox.image.text.perform(action),
		Action::Paste | Action::PasteScreenshot | Action::AttachFiles => {
			let id = begin(state, Origin::Clipboard);
			state.inbox.image.loading_attachments = true;
			return match action {
				Action::Paste => {
					iced::clipboard::read().map(move |value| msg(Action::ClipboardText(id, value)))
				}
				Action::PasteScreenshot => stage_screenshot(id),
				_ => run_live_input(|| Ok(pick_attachments())).map(move |files| {
					msg(Action::AttachmentsLoaded(
						id,
						files.unwrap_or_else(|e| vec![Err(e)]),
					))
				}),
			};
		}
		Action::RemoveAttachment(i) => {
			if i < state.inbox.image.attachments.len() {
				state.inbox.image.attachments.remove(i);
			}
		}
		Action::ImportText => {
			let text = state.inbox.image.text.text();
			let attachments: Vec<_> = state
				.inbox
				.image
				.attachments
				.iter()
				.map(|item| item.file.clone())
				.collect();
			if text.trim().is_empty() && attachments.is_empty() {
				return Task::none();
			}
			let origin = if attachments.is_empty() {
				Origin::Text
			} else {
				Origin::Clipboard
			};
			let id = begin(state, origin);
			let settings = state.config.voice.clone();
			return run_live_input(move || {
				clipboard::extract(&text, &attachments, &settings)
					.map(Some)
					.map_err(|e| format!("{e:#}"))
			})
			.map(move |r| msg(Action::Loaded(id, r)));
		}
		Action::Select(i) => select(state, i),
		Action::AddAll => {
			if state.inbox.image.events.len() < 2 || state.inbox.image.selected.is_none() {
				return Task::none();
			}
			select(state, 0);
			state.inbox.image.adding_all = true;
			return add_next(state);
		}
		Action::Remove(i) => {
			if i >= state.inbox.image.events.len() {
				return Task::none();
			}
			stash(state);
			let selected = state.inbox.image.selected;
			state.inbox.image.events.remove(i);
			// Something else is in the form, so only the list changes.
			let Some(selected) = selected else {
				return Task::none();
			};
			state.inbox.image.selected = None;
			if state.inbox.image.events.is_empty() {
				state.inbox.draft.as_mut().unwrap().error = None;
				inbox::creation::resume_event(state);
				if let Some(kind) = state.inbox.image.resume.take() {
					let _ = inbox::creation::select(state, kind);
				}
			} else {
				let next = if selected > i { selected - 1 } else { selected };
				show(state, next.min(state.inbox.image.events.len() - 1));
			}
		}
	}
	Task::none()
}
/// Adds results from any capture source to the same review queue.
pub(crate) fn propose(state: &mut State, found: Vec<Found>, origin: Origin) -> Result<(), String> {
	if found.is_empty() {
		return Err(match origin {
			Origin::Picture => "No events found. Try a clearer picture.".into(),
			Origin::Text => "No events found in this text.".into(),
			Origin::Clipboard => "No events found in the clipboard inputs.".into(),
			Origin::Voice => "No events found in this recording.".into(),
		});
	}
	let calendar_id = state
		.calendar
		.default_calendar_id(&state.config.calendar)
		.unwrap_or_default();
	let drafts = found
		.into_iter()
		.map(|found| draft(found, calendar_id.clone(), origin))
		.collect::<Result<Vec<_>, _>>()?;
	if matches!(origin, Origin::Text | Origin::Clipboard) {
		state.inbox.image.text = text_editor::Content::new();
		state.inbox.image.attachments.clear();
	}
	stash(state);
	let first = state.inbox.image.events.len();
	state.inbox.image.events.extend(drafts);
	select(state, first);
	Ok(())
}

fn preview(file: &Attachment) -> Option<iced::widget::image::Handle> {
	file.image()
		.map(|bytes| iced::widget::image::Handle::from_bytes(bytes.to_vec()))
}

/// Marks a read as started, returning the id its answer must carry.
fn begin(state: &mut State, origin: Origin) -> u64 {
	// Globally unique across closing and reopening a creation session.
	static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
	let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
	let session = &mut state.inbox.image;
	session.error = None;
	session.busy = true;
	session.reading = origin;
	session.generation = id;
	id
}
/// How tall the picture taken or chosen is shown.
const PICTURE_HEIGHT: f32 = 160.0;
const TEXT_FIELD: &str = "text-import-field";
/// Puts the cursor in the box for text to read events from.
pub(crate) fn focus_text() -> Task<Message> {
	iced::widget::operation::focus(iced::widget::Id::new(TEXT_FIELD))
}

/// A picture, drawn `size` pixels square.
pub fn picture_icon<'a>(size: f32) -> Element<'a, Message> {
	iced::widget::canvas(Picture)
		.width(size)
		.height(size)
		.into()
}

/// A button with an icon before its label.
fn source_button<'a>(
	icon: Element<'a, Message>,
	label: &'a str,
	on_press: Option<Message>,
) -> crate::ui::button::Button<'a, Message> {
	button(
		row![icon, text(label).size(14)]
			.spacing(8)
			.align_y(iced::Center),
	)
	.padding([8, 14])
	.style(crate::ui::controls::secondary)
	.on_press_maybe(on_press)
}

/// The controls for reading events in the way `capture` names: the box for
/// text, or the picture taken or chosen, with a button for another. What they
/// find is listed by [`review`].
pub fn panel(state: &State, capture: inbox::Capture) -> Element<'_, Message> {
	let ready = !locked(state);
	let mut body = column![].spacing(6);
	match capture {
		inbox::Capture::Text => {
			let session = &state.inbox.image;
			let mut editor = crate::ui::controls::multiline_editor(&session.text, |press| {
				use iced::widget::text_editor::Binding;
				matches!(
					Binding::<Message>::from_key_press(press.clone()),
					Some(Binding::Paste)
				)
				.then(|| Binding::Custom(msg(Action::Paste)))
			})
			.id(iced::widget::Id::new(TEXT_FIELD))
			.placeholder("Paste text or a screenshot…")
			.height(120);
			if ready {
				editor = editor.on_action(|a| msg(Action::TextEdit(a)));
			}
			let filled = !session.text.text().trim().is_empty() || !session.attachments.is_empty();
			body = body.push(editor);
			if !session.attachments.is_empty() {
				body = body.push(attachments_preview(session, ready));
			}
			body = body.push(
				row![
					source_button(
						picture_icon(20.0),
						"Paste screenshot",
						ready.then_some(msg(Action::PasteScreenshot))
					),
					source_button(
						crate::ui::inbox::capture_icon(inbox::Capture::Upload, 20.0),
						"Choose files…",
						ready.then_some(msg(Action::AttachFiles))
					),
					button("Find events")
						.padding([8, 14])
						.style(crate::ui::controls::primary)
						.on_press_maybe((ready && filled).then_some(msg(Action::ImportText))),
				]
				.spacing(6)
				.wrap(),
			);
		}
		inbox::Capture::Picture | inbox::Capture::Upload => {
			let session = &state.inbox.image;
			if let Some(handle) = &session.picture {
				body = body.push(
					iced::widget::container(
						iced::widget::image(handle.clone())
							.width(iced::Fill)
							.height(PICTURE_HEIGHT),
					)
					.id("captured-picture"),
				);
			}
			// The camera or the picker is already open, so there is only
			// something to press once it is done.
			if !session.busy {
				let (label, source) = match (capture, session.picture.is_some()) {
					(inbox::Capture::Picture, false) => ("Take picture", Source::Camera),
					(inbox::Capture::Picture, true) => ("Retake picture", Source::Camera),
					(_, false) => ("Choose file…", Source::File),
					(_, true) => ("Choose another file…", Source::File),
				};
				body = body.push(
					iced::widget::container(source_button(
						picture_icon(20.0),
						label,
						ready.then_some(msg(Action::Import(source))),
					))
					.id("image-import"),
				);
			}
		}
		inbox::Capture::Manual | inbox::Capture::Voice => {}
	}
	if state.inbox.image.busy {
		body = body.push(
			text(if state.inbox.image.loading_attachments {
				"Loading attachments…"
			} else {
				match state.inbox.image.reading {
					Origin::Picture if state.inbox.image.fetching == Some(Source::Camera) => {
						"Taking picture…"
					}
					Origin::Picture if state.inbox.image.fetching == Some(Source::File) => {
						"Choosing a file…"
					}
					Origin::Picture => "Reading picture…",
					Origin::Text => "Reading text…",
					Origin::Clipboard => "Reading clipboard inputs…",
					Origin::Voice => "Reading recording…",
				}
			})
			.size(12),
		);
	} else if capture == inbox::Capture::Text && state.inbox.image.events.is_empty() {
		body = body.push(
			text("Review any events found before adding them.")
				.size(12)
				.style(text::secondary),
		);
	}
	if let Some(e) = &state.inbox.image.error {
		body = body.push(text(e).size(12).style(text::danger));
	}
	body.into()
}

fn attachments_preview(session: &Session, ready: bool) -> Element<'_, Message> {
	use iced::widget::{container, image, tooltip};
	let mut items = column![].spacing(4);
	for (i, item) in session.attachments.iter().enumerate() {
		let preview = match &item.preview {
			Some(handle) => image(handle.clone()).width(52).height(40).into(),
			None => crate::ui::inbox::capture_icon(inbox::Capture::Upload, 28.0),
		};
		let remove = button(text("×").size(18).center())
			.width(32)
			.height(32)
			.padding(0)
			.style(crate::ui::controls::ghost)
			.on_press_maybe(ready.then_some(msg(Action::RemoveAttachment(i))));
		items = items.push(
			container(
				row![
					preview,
					text(&item.file.name).size(13).width(iced::Fill),
					tooltip(
						remove,
						text(format!("Remove {}", item.file.name)),
						tooltip::Position::Top
					),
				]
				.spacing(8)
				.align_y(iced::Center),
			)
			.padding([3, 6])
			.style(crate::ui::controls::row_surface),
		);
	}
	container(crate::ui::controls::scrollable(items).height(iced::Length::Shrink))
		.max_height(138)
		.into()
}
pub fn review(state: &State) -> Element<'_, Message> {
	if state.inbox.image.events.is_empty() {
		return Space::new().into();
	}
	let session = &state.inbox.image;
	let form = state.inbox.draft.as_ref();
	let locked = locked(state);
	let mut list = column![].spacing(4);
	for (i, cached) in session.events.iter().enumerate() {
		let selected = session.selected == Some(i);
		let d = if selected {
			inbox::creation::entry(state)
				.filter(|entry| entry.id == inbox::ENTRY_EVENT_ID)
				.unwrap_or(cached)
		} else {
			cached
		};
		let date = zenosyne_core::ai_input::events::ReviewDate::new(
			&d.date_text,
			&d.start_text,
			d.all_day,
			state.config.appearance.time_format,
		);
		let tile = iced::widget::container(
			column![text(date.month).size(10), text(date.day).size(16)].align_x(iced::Center),
		)
		.center_x(34)
		.center_y(36)
		.style(crate::ui::controls::row_surface);
		let font = iced::Font {
			weight: iced::font::Weight::Semibold,
			..iced::Font::DEFAULT
		};
		let title = if d.title.trim().is_empty() {
			"Untitled event"
		} else {
			&d.title
		};
		let pick = button(
			row![
				tile,
				column![
					text(title).font(font).size(14),
					text(date.schedule).size(11).style(text::secondary)
				]
				.width(iced::Fill),
			]
			.spacing(8)
			.align_y(iced::Center),
		)
		.padding([3, 6])
		.width(iced::Fill)
		.style(crate::ui::controls::nav(selected))
		.on_press_maybe((!locked).then_some(msg(Action::Select(i))));
		let remove = button(text("×").size(16).center())
			.width(34)
			.height(36)
			.padding(0)
			.style(crate::ui::controls::ghost)
			.on_press_maybe((!locked).then_some(msg(Action::Remove(i))));
		list = list.push(row![pick, remove].spacing(3).align_y(iced::Center));
	}
	let mut review = column![
		iced::widget::container(crate::ui::controls::scrollable(list).height(iced::Length::Shrink))
			.max_height(180),
	]
	.spacing(4);
	if let Some(draft) = form {
		if draft.saving {
			review = review.push(text("Waiting for Google Calendar…").size(12));
		} else if let Some(error) = &draft.error {
			review = review.push(crate::ui::inbox::draft_error(error, 12.0));
		}
	}
	review.width(iced::Fill).into()
}

/// The batch action sits beside the ordinary Add action in the creation footer.
pub(crate) fn batch_button(state: &State, size: f32) -> Option<Element<'_, Message>> {
	let session = &state.inbox.image;
	let count = session.events.len();
	if session.selected.is_none() || (count < 2 && !session.adding_all) {
		return None;
	}
	let label = if session.adding_all {
		"Adding all…".into()
	} else {
		format!("Add all ({count})")
	};
	Some(
		button(text(label).size(size).center())
			.style(crate::ui::controls::secondary)
			.on_press_maybe((!locked(state)).then_some(msg(Action::AddAll)))
			.into(),
	)
}

struct Picture;
impl iced::widget::canvas::Program<Message> for Picture {
	type State = ();
	fn draw(
		&self,
		_: &(),
		renderer: &iced::Renderer,
		theme: &iced::Theme,
		bounds: iced::Rectangle,
		_: iced::mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		use iced::widget::canvas::{Frame, Path, Stroke};
		let mut f = Frame::new(renderer, bounds.size());
		f.scale(bounds.width / 24.0);
		let stroke = Stroke::default()
			.with_color(theme.palette().text)
			.with_width(1.6);
		f.stroke(
			&Path::rectangle(iced::Point::new(3., 4.), iced::Size::new(18., 16.)),
			stroke,
		);
		f.stroke(
			&Path::new(|p| {
				p.move_to(iced::Point::new(4., 18.));
				p.line_to(iced::Point::new(10., 11.));
				p.line_to(iced::Point::new(14., 15.));
				p.line_to(iced::Point::new(17., 12.));
				p.line_to(iced::Point::new(20., 16.));
			}),
			stroke,
		);
		f.fill(
			&Path::circle(iced::Point::new(16., 8.), 1.5),
			theme.palette().text,
		);
		vec![f.into_geometry()]
	}
}
fn run_live_input<T: Send + 'static>(
	work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Task<Result<T, String>> {
	// Workers start as soon as they are created. Tests supply completion
	// messages with fixtures, so check isolation before spawning any worker.
	if zenosyne_core::config::isolated() {
		return Task::done(Err("Live image and text input is disabled in tests".into()));
	}
	blocking::run(work)
}

fn stage_screenshot(id: u64) -> Task<Message> {
	run_live_input(|| clipboard_screenshot().map_err(|error| error.to_string()))
		.map(move |result| msg(Action::AttachmentsLoaded(id, vec![result])))
}

fn clipboard_screenshot() -> anyhow::Result<Attachment> {
	let output = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
		Command::new("wl-paste")
			.args(["--no-newline", "--type", "image/png"])
			.output()
	} else {
		Command::new("xclip")
			.args(["-selection", "clipboard", "-t", "image/png", "-o"])
			.output()
	}
	.map_err(|_| {
		anyhow::anyhow!("Install wl-clipboard (Wayland) or xclip (X11) to paste pictures")
	})?;
	anyhow::ensure!(
		output.status.success(),
		"Clipboard has no PNG picture. Copy a picture and try again."
	);
	Attachment::new("Clipboard screenshot.png".into(), output.stdout)
}

fn pick_attachments() -> Vec<Result<Attachment, String>> {
	rfd::FileDialog::new()
		.add_filter("Images and text files", clipboard::EXTENSIONS)
		.pick_files()
		.unwrap_or_default()
		.iter()
		.map(|path| {
			Attachment::from_path(path).map_err(|error| {
				format!(
					"{}: {error}",
					path.file_name().unwrap_or_default().to_string_lossy()
				)
			})
		})
		.collect()
}

/// Takes a picture with the camera, or asks for one of the user's own.
/// Answers `None` when the picker is closed without choosing.
fn fetch(source: Source) -> anyhow::Result<Option<Attachment>> {
	let (name, bytes) = match source {
		Source::File => {
			let Some(path) = rfd::FileDialog::new()
				.add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
				.pick_file()
			else {
				return Ok(None);
			};
			anyhow::ensure!(
				std::fs::metadata(&path)?.len() <= 20 * 1024 * 1024,
				"Picture exceeds 20 MB"
			);
			let name = path
				.file_name()
				.unwrap_or_default()
				.to_string_lossy()
				.into_owned();
			(name, std::fs::read(path)?)
		}
		Source::Camera => {
			let output = Command::new("timeout")
				.args([
					"20s",
					"ffmpeg",
					"-hide_banner",
					"-loglevel",
					"error",
					"-f",
					"video4linux2",
					"-i",
					"/dev/video0",
					"-frames:v",
					"1",
					"-f",
					"image2pipe",
					"-vcodec",
					"png",
					"pipe:1",
				])
				.stdin(Stdio::null())
				.output()
				.map_err(|_| {
					anyhow::anyhow!("Install ffmpeg to take a picture with the default camera")
				})?;
			anyhow::ensure!(
				output.status.success(),
				"Cannot take picture. Check that the default camera /dev/video0 is connected and available."
			);
			("Camera picture.png".to_owned(), output.stdout)
		}
	};
	let file = Attachment::new(name, bytes)?;
	anyhow::ensure!(file.image().is_some(), "Choose a PNG, JPEG or WebP picture");
	Ok(Some(file))
}

fn draft(f: Found, calendar_id: String, origin: Origin) -> Result<calendar::EditDraft, String> {
	use chrono::{NaiveDate, NaiveTime, TimeZone};
	let source = origin.noun();
	let parse_date = |s: &str| {
		NaiveDate::parse_from_str(s, "%Y-%m-%d")
			.map_err(|_| "The model returned an invalid date".to_string())
	};
	let parse_time = |s: &str| {
		NaiveTime::parse_from_str(s, "%H:%M")
			.map_err(|_| "The model returned an invalid time".to_string())
	};
	let day = f
		.date
		.as_deref()
		.map(parse_date)
		.transpose()?
		.unwrap_or(crate::clock::now().date_naive());
	let end_day = f
		.end_date
		.as_deref()
		.map(parse_date)
		.transpose()?
		.unwrap_or(day);
	let start_time = f.start_time.as_deref().map(parse_time).transpose()?;
	let end_time = f.end_time.as_deref().map(parse_time).transpose()?;
	let local = |d: NaiveDate, t: NaiveTime| {
		chrono::Local
			.from_local_datetime(&d.and_time(t))
			.single()
			.ok_or_else(|| {
				format!(
					"The {source} has an ambiguous or nonexistent local time; edit it and try again"
				)
			})
	};
	let all_day = start_time.is_none();
	let start = local(day, start_time.unwrap_or_default())?;
	let end = if all_day {
		local(end_day + chrono::Duration::days(1), NaiveTime::default())?
	} else if let Some(t) = end_time {
		local(end_day, t)?
	} else {
		start + chrono::Duration::hours(1)
	};
	if end <= start {
		return Err("The model returned an event ending before it starts".into());
	}
	let mut d = inbox::creation::picture_draft(calendar_id, start, end, all_day);
	d.title = f.title;
	d.description = f.description.unwrap_or_default();
	if let Some(location) = f.location.filter(|s| !s.is_empty()) {
		d.description.push_str(&format!("\nLocation: {location}"));
	}
	if f.date.is_none() {
		d.date_text.clear();
		d.description.push_str(&format!(
			"\nDate not found in {source}; enter a date before adding."
		));
	}
	if all_day {
		d.description.push_str(&format!(
			"\nNo start time found in {source}; review all-day setting."
		));
	}
	Ok(d)
}

#[cfg(test)]
mod tests;

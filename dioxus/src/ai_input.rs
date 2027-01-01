//! AI controls shared by the task/event creation form.
use crate::back::Back;
use crate::{day, editor::worker, media_input};
use base64::{Engine, engine::general_purpose::STANDARD};
use dioxus::prelude::*;
use serde_json::{Value, json};
use std::{
	collections::BTreeMap,
	path::{Path, PathBuf},
	sync::{
		Arc,
		atomic::{AtomicBool, AtomicU64, Ordering},
	},
	time::Duration,
};
use zenosyne_core::{
	ai_input::{
		self, ModelId, Settings, VoiceProvider,
		clipboard::{self, Attachment},
		voice::Patch,
	},
	config::{Config, ProjectsSettings},
	recurrence::{Action, Rule},
	timeblocking as tb,
};

#[derive(Clone, Debug, PartialEq)]
pub struct TaskDraft {
	pub due: String,
	pub due_time: String,
	pub deadline: String,
	pub metadata: tb::Metadata,
	pub repeat: Option<Rule>,
}
impl Default for TaskDraft {
	fn default() -> Self {
		Self {
			due: String::new(),
			due_time: String::new(),
			deadline: String::new(),
			metadata: tb::Metadata::for_new_task(),
			repeat: None,
		}
	}
}
impl TaskDraft {
	pub fn set_due(&mut self, due: String) {
		if due.is_empty() {
			self.due_time.clear();
			self.repeat = None;
		}
		self.due = due;
	}

	pub fn change_repeat(&mut self, action: Action, anchor: chrono::NaiveDate) {
		let mut rule = self.repeat.take().unwrap_or_else(|| Rule::never(anchor));
		rule.apply_action(action, anchor);
		if rule.repeats() {
			if self.due.is_empty() {
				self.due = anchor.to_string();
			}
			self.repeat = Some(rule);
		}
	}

	pub fn merge(
		&self,
		text: &str,
		today: chrono::NaiveDate,
		projects: &ProjectsSettings,
	) -> (String, Self) {
		let parsed = zenosyne_core::task_input::quick_task(text, today, projects);
		let mut result = self.clone();
		for token in zenosyne_core::task_input::detect(text, today, projects) {
			use zenosyne_core::task_input::Value::*;
			match token.value {
				Due(day) => result.due = day.to_string(),
				Deadline(day) => result.deadline = day.to_string(),
				Priority(p) => result.metadata.priority = Some(p),
				Minutes(m) => result.metadata.minutes = m,
				Label(l) => {
					if !result.metadata.labels.contains(&l) {
						result.metadata.labels.push(l);
					}
				}
				Project(p) => {
					if !result.metadata.projects.contains(&p) {
						result.metadata.projects.push(p);
					}
				}
			}
		}
		(parsed.title, result)
	}
	pub fn apply(&mut self, patch: &Patch) {
		if let Some(v) = &patch.due {
			self.set_due(v.clone());
		}
		if let Some(v) = &patch.due_time {
			self.due_time = v.clone();
		}
		if let Some(v) = &patch.deadline {
			self.deadline = v.clone();
		}
		if let Some(v) = patch.priority {
			self.metadata.priority = v;
		}
		if let Some(v) = patch.minutes {
			self.metadata.minutes = v;
		}
		if let Some(v) = &patch.labels {
			self.metadata.labels = v.clone();
		}
		if let Some(v) = &patch.projects {
			self.metadata.projects = v.clone();
		}
	}
	pub fn save(
		mut self,
		title: &str,
		description: &str,
		settings: &zenosyne_core::config::CalendarSettings,
	) -> Result<zenosyne_core::calendar::Event, String> {
		use zenosyne_core::calendar::operations::{TaskSchedule, create_task_with_schedule};

		if title.trim().is_empty() || title.chars().count() > 1024 {
			return Err("Enter a task name (maximum 1024 characters)".into());
		}
		let due = if self.due.is_empty() {
			None
		} else {
			Some(zenosyne_core::calendar::deadline::parse_date(&self.due)?)
		};
		self.metadata.deadline = if self.deadline.is_empty() {
			None
		} else {
			Some(zenosyne_core::calendar::deadline::parse_input(
				&self.deadline,
			)?)
		};
		let schedule = if self.due_time.is_empty() {
			None
		} else {
			let start =
				ai_input::voice::due_start(&self.due, &self.due_time).map_err(|e| e.to_string())?;
			Some((
				start,
				start
					+ chrono::Duration::minutes(i64::from(
						settings.task_minutes(self.metadata.minutes),
					)),
			))
		};
		create_task_with_schedule(
			settings,
			title.trim(),
			description,
			Some(self.metadata),
			TaskSchedule {
				due,
				time: schedule,
				repeat: self.repeat,
			},
		)
	}
}

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Session {
	id: String,
	cancel: Arc<AtomicBool>,
}
impl Session {
	fn new() -> Self {
		Self {
			id: format!(
				"{}-{}",
				std::process::id(),
				NEXT.fetch_add(1, Ordering::Relaxed)
			),
			cancel: Arc::new(AtomicBool::new(false)),
		}
	}
}
impl Drop for Session {
	fn drop(&mut self) {
		self.cancel.store(true, Ordering::Relaxed);
		media_input::cancel(&self.id);
	}
}

pub use zenosyne_core::ai_input::Capture;

#[derive(Clone)]
struct StagedAttachment {
	id: u64,
	file: Attachment,
	preview: Option<String>,
}

fn stage(
	results: impl IntoIterator<Item = Result<Attachment, String>>,
	mut attachments: Signal<Vec<StagedAttachment>>,
	mut error: Signal<Option<String>>,
) {
	error.set(None);
	for result in results {
		match result {
			Ok(file) => {
				let id = NEXT.fetch_add(1, Ordering::Relaxed);
				let preview = file.image_preview();
				attachments
					.write()
					.push(StagedAttachment { id, file, preview });
			}
			Err(message) => error.set(Some(message)),
		}
	}
}

#[derive(serde::Deserialize)]
struct PastedFile {
	name: String,
	data: Option<String>,
	error: Option<String>,
}

impl PastedFile {
	fn into_attachment(self) -> Result<Attachment, String> {
		let bytes = STANDARD
			.decode(self.data.ok_or_else(|| self.error.unwrap_or_default())?)
			.map_err(|error| error.to_string())?;
		Attachment::new(self.name.clone(), bytes).map_err(|error| format!("{}: {error}", self.name))
	}
}

/// How a way of capturing an item is pictured.
pub trait CaptureIcons {
	fn colored_icon(self) -> Element;
	fn icon(self) -> Element;
}

impl CaptureIcons for Capture {
	/// The colored picture it is shown with in the From media list, and the
	/// footer's hand atop the creation sheet.
	fn colored_icon(self) -> Element {
		use zenosyne_core::footer;
		let (name, layers): (&'static str, footer::Picture) = match self {
			Capture::Manual => return crate::app::footer_picture("manual", footer::MANUAL),
			Capture::Voice => ("voice", footer::voice),
			Capture::Text => ("text", footer::paste_text),
			Capture::Picture => ("camera", footer::camera),
			Capture::Upload => ("upload", footer::upload),
		};
		crate::more_menu::layered_icon("capture-icon", name, layers(false))
	}

	/// The icon it is shown with on its buttons, in their ink; typing it in
	/// by hand has none.
	fn icon(self) -> Element {
		match self {
			Capture::Manual => rsx! {},
			Capture::Voice => rsx! {
				svg { class: "capture-icon", width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", "aria-hidden": "true",
					rect { x:"9", y:"2", width:"6", height:"12", rx:"3" }
					path { d:"M5 10v2a7 7 0 0 0 14 0v-2M12 19v3m-4 0h8" }
				}
			},
			Capture::Text => rsx! {
				svg { class: "capture-icon", width:"20",height:"20",view_box:"0 0 24 24",fill:"none",stroke:"currentColor",stroke_width:"2","aria-hidden":"true",
					path { d:"M5 3h10l4 4v14H5zM15 3v4h4M8 11h8M8 14h8M8 17h5" }
				}
			},
			Capture::Picture | Capture::Upload => rsx! {
				svg { class: "capture-icon", width:"20",height:"20",view_box:"0 0 24 24",fill:"none",stroke:"currentColor",stroke_width:"2","aria-hidden":"true",
					rect { x:"3",y:"3",width:"18",height:"18",rx:"2" } circle { cx:"8",cy:"8",r:"1" } path { d:"m3 17 6-6 4 4 3-3 5 5" }
				}
			},
		}
	}
}

/// How many bars the voice being recorded is drawn with.
const WAVE_BARS: usize = 48;
pub(crate) const FINISHING: &str = "Finishing recording…";

/// How tall each bar of the waves is, in percent, the newest at the end.
/// Silence is a row of dots.
fn wave_heights(levels: &[f64]) -> impl Iterator<Item = f64> {
	let recent = &levels[levels.len().saturating_sub(WAVE_BARS)..];
	std::iter::repeat_n(0.0, WAVE_BARS - recent.len())
		.chain(recent.iter().copied())
		// A square root lifts quiet speech well clear of silence.
		.map(|level| 10.0 + 90.0 * level.clamp(0.0, 1.0).sqrt())
}

/// Adds how loud it is now, and forgets what the waves no longer show.
pub(crate) fn hear_level(mut levels: Signal<Vec<f64>>, level: f64) {
	let mut levels = levels.write();
	levels.push(level);
	let extra = levels.len().saturating_sub(WAVE_BARS);
	levels.drain(..extra);
}

/// The voice being recorded. Tapping it stops the recording, and keeps it.
#[component]
pub(crate) fn Waves(levels: Signal<Vec<f64>>, on_stop: EventHandler<()>) -> Element {
	rsx! {
		button {
			class: "btn ai-waves",
			r#type: "button",
			aria_label: "Stop recording",
			onclick: move |_| on_stop.call(()),
			span { class: "voice-waves", "aria-hidden": "true",
				for (bar, height) in wave_heights(&levels.read()).enumerate() {
					span { key: "{bar}", style: "height: {height:.0}%" }
				}
			}
			"Tap to stop"
		}
	}
}

/// What a capture's one button asks the phone for. Text has no such button: it
/// waits for something to be typed, pasted or chosen.
fn capture_source(capture: Capture) -> Option<&'static str> {
	match capture {
		Capture::Voice => Some("voice"),
		Capture::Picture => Some("camera"),
		Capture::Upload => Some("file"),
		Capture::Text | Capture::Manual => None,
	}
}

/// The controls for one way of capturing an item other than typing it in: the
/// waves of a recording, the box for text, or the picture taken or chosen.
#[component]
pub fn Controls(
	settings: Settings,
	context: Value,
	capture: Capture,
	disabled: bool,
	mut active: Signal<bool>,
	#[props(default)] shared_picture: Option<PathBuf>,
	/// Press the capture's button as soon as the controls appear.
	#[props(default)]
	start: bool,
	on_patch: EventHandler<Patch>,
	/// Events read from a picture, text or recording, with the source name.
	on_events: EventHandler<(Vec<ai_input::events::Found>, &'static str)>,
	/// Puts these controls away, as when the camera is left without a picture.
	on_close: EventHandler<()>,
) -> Element {
	let session = use_hook(|| Arc::new(Session::new()));
	let mut phase = use_signal(String::new);
	let mut levels = use_signal(Vec::<f64>::new);
	let mut picture = use_signal(|| None::<String>);
	let shared = shared_picture.clone();
	use_future(move || {
		let shared = shared.clone();
		async move {
			if let Some(path) = shared
				&& let Ok(file) = worker(move || load_picture(&path)).await
			{
				picture.set(file.image_preview());
			}
		}
	});
	let mut text = use_signal(String::new);
	let mut attachments = use_signal(Vec::<StagedAttachment>::new);
	let mut error = use_signal(|| None::<String>);
	let mut log = use_signal(String::new);
	let mut debug = use_signal(|| false);
	let id = session.id.clone();
	let field_id = format!("clipboard-{id}");
	let paste_listener = format!(
		"const field = document.getElementById({});\n{}",
		json!(field_id),
		include_str!("clipboard_paste.js"),
	);
	let accept = clipboard::EXTENSIONS
		.iter()
		.map(|ext| format!(".{ext}"))
		.collect::<Vec<_>>()
		.join(",");
	let text_settings = settings.clone();
	let mut read_text = move || {
		if active() || disabled || (text().trim().is_empty() && attachments.read().is_empty()) {
			return;
		}
		let settings = text_settings.clone();
		let files: Vec<_> = attachments
			.read()
			.iter()
			.map(|item| item.file.clone())
			.collect();
		let source = if files.is_empty() {
			"text"
		} else {
			"clipboard input"
		};
		error.set(None);
		log.set(String::new());
		phase.set(format!("Reading {source}…"));
		active.set(true);
		let input = text();
		spawn(async move {
			let result = worker(move || {
				clipboard::extract(&input, &files, &settings).map_err(|e| format!("{e:#}"))
			})
			.await;
			match result {
				Ok(events) if events.is_empty() => {
					error.set(Some(format!("No calendar events found in the {source}")))
				}
				Ok(events) => {
					text.set(String::new());
					attachments.write().clear();
					on_events.call((events, source));
				}
				Err(message) => error.set(Some(message)),
			}
			active.set(false);
			phase.set(String::new());
		});
	};
	let mut run = move |source: &'static str, shared: Option<PathBuf>| {
		if active() || disabled {
			return;
		}
		let settings = settings.clone();
		let context = context.clone();
		let id = session.id.clone();
		let cancel = session.cancel.clone();
		let staging = matches!(source, "clipboard" | "files");
		let missing = if staging {
			None
		} else if source == "voice" {
			ai_input::voice::check_settings(&settings, false)
				.err()
				.map(|error| error.to_string())
		} else {
			let model = if settings.image_provider == "openrouter" {
				ModelId::ImageOpenRouter
			} else {
				ModelId::ImageOllama
			};
			model
				.value(&settings)
				.trim()
				.is_empty()
				.then(|| "Set the image model in Settings → AI → Image input".to_owned())
		};
		if let Some(message) = missing {
			error.set(Some(message));
			return;
		}
		error.set(None);
		log.set(String::new());
		phase.set("Opening input".into());
		active.set(true);
		spawn(async move {
			let result = async {
				if let Some(path) = shared {
					phase.set("Reading picture…".into());
					let events =
						worker(move || find_events(&load_picture(&path)?, &settings)).await?;
					on_events.call((events, "picture"));
					return Ok(Some(()));
				}
				media_input::request(json!({"op":"start","id":id,"source":source}))?;
				let value = loop {
					tokio::time::sleep(Duration::from_millis(50)).await;
					let value = media_input::request(json!({"op":"poll","id":id}))?;
					if value["cancelled"].as_bool() == Some(true) {
						return Ok(None);
					}
					if value["path"].is_string() || value["files"].is_array() {
						break value;
					}
					if let Some(p) = value["phase"].as_str() {
						// It is still listening for a moment after being told to stop.
						if *phase.peek() != FINISHING {
							phase.set(p.to_owned());
						}
					}
					if let Some(level) = value["level"].as_f64() {
						hear_level(levels, level);
					}
				};
				if staging {
					phase.set("Loading attachments…".into());
					let files = worker(move || Ok(read_native_attachments(&value))).await?;
					stage(files, attachments, error);
					return Ok(Some(()));
				}
				let path = value["path"]
					.as_str()
					.ok_or("Missing media input")?
					.to_owned();
				levels.write().clear();
				if source == "voice" {
					enum VoiceSample {
						Transcript(String),
						Recording(Vec<u8>),
					}
					if settings.voice_provider == VoiceProvider::Whisper {
						phase.set("Transcribing…".into());
					}
					let options = settings.clone();
					let sample = worker(move || {
						let bytes = std::fs::read(&path).map_err(|e| e.to_string());
						let _ = std::fs::remove_file(&path);
						let bytes = bytes?;
						if options.voice_provider == VoiceProvider::Whisper {
							ai_input::voice::transcribe(&options, &bytes)
								.map(VoiceSample::Transcript)
								.map_err(|e| e.to_string())
						} else {
							Ok(VoiceSample::Recording(bytes))
						}
					})
					.await?;
					if let VoiceSample::Transcript(transcript) = &sample {
						log.set(format!("Whisper transcript\n{transcript}\n\n"));
					}
					phase.set("Extracting…".into());
					let (tx, rx) = std::sync::mpsc::channel();
					let job = tokio::task::spawn_blocking(move || {
						let mut log = |label: &str, body: &str| {
							let _ = tx.send(format!("{label}\n{body}\n\n"));
						};
						match sample {
							VoiceSample::Transcript(transcript) => ai_input::voice::extract(
								&settings,
								context,
								&transcript,
								&cancel,
								&mut log,
							),
							VoiceSample::Recording(wav) => ai_input::voice::extract_audio(
								&settings, context, &wav, &cancel, &mut log,
							),
						}
						.map_err(|error| error.to_string())
					});
					while !job.is_finished() {
						for entry in rx.try_iter() {
							log.write().push_str(&entry);
						}
						tokio::time::sleep(Duration::from_millis(50)).await;
					}
					let result = job.await.map_err(|e| e.to_string())?;
					for entry in rx.try_iter() {
						log.write().push_str(&entry);
					}

					use ai_input::voice::Extraction;
					let result = result?;
					log.write()
						.push_str(&format!("Validated extraction\n{result:#?}"));
					match result {
						Extraction::Task(patch) => on_patch.call(patch),
						Extraction::Events(events) => on_events.call((events, "recording")),
					}
				} else {
					phase.set("Reading picture…".into());
					let file = worker(move || {
						let file = load_picture(path.as_ref());
						let _ = std::fs::remove_file(&path);
						file
					})
					.await?;
					picture.set(file.image_preview());
					let events = worker(move || find_events(&file, &settings)).await?;
					on_events.call((events, "picture"));
				}
				Ok::<_, String>(Some(()))
			}
			.await;
			media_input::cancel(&id);
			// Leaving the camera or the file picker leaves nothing to show.
			let left = matches!(result, Ok(None)) && !staging && picture.peek().is_none();
			if let Err(message) = result {
				log.write().push_str(&format!("\nERROR: {message}"));
				error.set(Some(message));
			}
			active.set(false);
			phase.set(String::new());
			levels.write().clear();
			if left {
				on_close.call(());
			}
		});
	};
	let mut voice_run = run.clone();
	let mut camera_run = run.clone();
	let mut paste_run = run.clone();
	let mut attach_run = run.clone();
	let listening = phase() == "Listening";
	let start_run = run.clone();
	// A future rather than an effect, which would start again whenever a
	// signal it read changed.
	use_future(move || {
		let mut run = start_run.clone();
		async move {
			if let Some(source) = capture_source(capture).filter(|_| start) {
				run(source, None);
			}
		}
	});
	rsx! {
		div { class: "media-area",
			div { class: "ai-input",
				match capture {
					Capture::Voice => rsx! {
						if listening {
							Waves {
								levels,
								on_stop: move |()| {
									media_input::Capture::stop(&id);
									phase.set(FINISHING.into());
								},
							}
						} else if !active() {
							div { class: "ai-toolbar",
								button { class: "btn ai-source", r#type: "button", disabled, onclick: move |_| voice_run("voice", None),
									{Capture::Voice.icon()} "Start recording"
								}
							}
							p { class: "hint", "Dictate a task or ask to add calendar events." }
						}
					},
					Capture::Text => rsx! {
						textarea {
							id: "{field_id}", class:"client-input", aria_label:"Text to read events from",
							placeholder:"Paste text or a screenshot…", rows:"6", value:"{text}",
							disabled: disabled || active(), oninput:move |event| text.set(event.value()),
							onmounted: move |_| {
								let mut listener = document::eval(&paste_listener);
								spawn(async move {
									let mut loading = false;
									while let Ok(files) = listener.recv::<Option<Vec<PastedFile>>>().await {
										match files {
											None => {
												loading = true;
												phase.set("Loading attachments…".into());
												active.set(true);
											}
											Some(files) => {
												loading = false;
												stage(files.into_iter().map(PastedFile::into_attachment), attachments, error);
												active.set(false);
												phase.set(String::new());
											}
										}
									}
									if loading {
										error.set(Some("Could not read the pasted attachments".into()));
										active.set(false);
										phase.set(String::new());
									}
								});
							},
						}
						if !attachments.read().is_empty() {
							ul { class: "ai-attachments", aria_label: "Attachments to read",
								for item in attachments.read().iter() {
									li { key: "{item.id}",
										if let Some(preview) = &item.preview {
											img { src: "{preview}", alt: "" }
										} else {
											{Capture::Upload.icon()}
										}
										span { "{item.file.name}" }
										button { class: "btn", r#type: "button", aria_label: "Remove {item.file.name}",
											disabled: disabled || active(), onclick: {
												let id = item.id;
												move |_| attachments.write().retain(|attachment| attachment.id != id)
											}, "×"
										}
									}
								}
							}
						}
						div { class: "ai-toolbar",
							if cfg!(target_os = "android") {
								button { class:"btn ai-source", r#type:"button", disabled: disabled || active(), onclick:move |_| paste_run("clipboard", None), "Paste screenshot" }
								button { class:"btn ai-source", r#type:"button", disabled: disabled || active(), onclick:move |_| attach_run("files", None), "Choose files" }
							} else {
								label { class: "btn ai-source ai-file-picker", "Choose files",
									input { r#type: "file", name: "attachments", multiple: true, accept,
										disabled: disabled || active(),
										onchange: move |event| {
											let files = event.files();
											if !active() && !disabled && !files.is_empty() {
												phase.set("Loading attachments…".into());
												active.set(true);
												spawn(async move {
													let mut results = Vec::new();
													for file in files {
														let name = file.name();
														let result = if file.size() > clipboard::MAX_BYTES as u64 {
															Err("File exceeds 20 MB".into())
														} else {
															match file.read_bytes().await {
																Ok(bytes) => Attachment::new(name.clone(), bytes.to_vec()).map_err(|e| e.to_string()),
																Err(error) => Err(error.to_string()),
															}
														};
														results.push(result.map_err(|error| format!("{name}: {error}")));
													}
													stage(results, attachments, error);
													active.set(false);
													phase.set(String::new());
												});
											}
										},
									}
								}
							}
							button { class:"btn primary", r#type:"button", disabled: disabled || active() || (text().trim().is_empty() && attachments.read().is_empty()), onclick:move |_| read_text(), "Find events" }
						}
					},
					Capture::Picture | Capture::Upload => rsx! {
						if let Some(preview) = picture() {
							img { class: "ai-picture", src: "{preview}", alt: "The picture events are read from" }
						}
						// The camera or the picker is already open, so there is only
						// something to press once it is done.
						if !active() {
							div { class: "ai-toolbar",
								if let Some(path) = shared_picture {
									button { class:"btn primary", r#type:"button", disabled, onclick:move |_| run("shared", Some(path.clone())),
										"Find events in shared picture"
									}
								} else if capture == Capture::Picture {
									button { class:"btn ai-source", r#type:"button", disabled, onclick:move |_| camera_run("camera", None),
										{capture.icon()}
										if picture.read().is_some() { "Retake picture" } else { "Take picture" }
									}
								} else {
									button { class:"btn ai-source", r#type:"button", disabled, onclick:move |_| run("file", None),
										{capture.icon()}
										if picture.read().is_some() { "Choose another file" } else { "Choose file" }
									}
								}
							}
						}
					},
					Capture::Manual => rsx! {},
				}
				if listening {}
				else if active() { button { class:"btn",r#type:"button",onclick:move |_| debug.set(true), "{phase}" } }
				else if !log().is_empty() { button { class:"btn",r#type:"button",onclick:move |_| debug.set(true),"Model debug" } }
				if let Some(message) = error() { p {class:"editor-error",role:"alert","{message}"} }
				if debug() {
					Back { undo: move |()| debug.set(false) }
					div {class:"modal-backdrop ai-debug",onpointerdown:move |event| { event.stop_propagation(); debug.set(false); },onkeydown:move |event| {if event.key() == Key::Escape { debug.set(false); }},
						div {class:"modal",role:"dialog",aria_label:"Model debug",onpointerdown:move |event|event.stop_propagation(),
							div {class:"modal-head",h2 {class:"modal-title","Model debug"} button {class:"modal-close",r#type:"button",onclick:move |_|debug.set(false),"×"}}
							pre {class:"ai-debug-log","{log}"}
							button {class:"btn",r#type:"button",onclick:move |_| if let Err(message) = media_input::copy("Model debug", &log()) {error.set(Some(message));},"Copy debug log"}
						}
					}
				}
			}
			Back {
				undo: move |()| {
					if !disabled {
						on_close.call(());
					}
				},
			}
			button { class: "btn icon media-close", r#type: "button", aria_label: "Close", disabled, onclick: move |_| on_close.call(()), "×" }
		}
	}
}

fn read_native_attachments(value: &Value) -> Vec<Result<Attachment, String>> {
	let read = |name: &str, path: &str| {
		std::fs::File::open(path)
			.map_err(|error| error.to_string())
			.and_then(|file| {
				Attachment::read(name.to_owned(), file).map_err(|error| error.to_string())
			})
			.map_err(|error| format!("{name}: {error}"))
	};
	if let Some(path) = value["path"].as_str() {
		return vec![read("Clipboard screenshot.png", path)];
	}
	value["files"]
		.as_array()
		.into_iter()
		.flatten()
		.map(
			|file| match (file["name"].as_str(), file["path"].as_str()) {
				(Some(name), Some(path)) => read(name, path),
				_ => Err(file["error"]
					.as_str()
					.unwrap_or("Cannot read attachment")
					.to_owned()),
			},
		)
		.collect()
}

/// Reads a picture off the disk, refusing anything else.
fn load_picture(path: &Path) -> Result<Attachment, String> {
	let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
	let file = Attachment::new("Picture".into(), bytes).map_err(|error| error.to_string())?;
	if file.image().is_none() {
		return Err("Choose a PNG, JPEG or WebP picture".into());
	}
	Ok(file)
}

fn find_events(
	picture: &Attachment,
	settings: &Settings,
) -> Result<Vec<ai_input::events::Found>, String> {
	let events = ai_input::image::extract(picture.image().unwrap_or_default(), settings)
		.map_err(|error| error.to_string())?;
	if events.is_empty() {
		return Err("No calendar events found in this picture".into());
	}
	Ok(events)
}

fn setting<'a>(settings: &'a mut Settings, key: &str) -> &'a mut String {
	match key {
		"binary" => &mut settings.binary,
		"whisper_url" => &mut settings.whisper_url,
		"whisper_model" => &mut settings.whisper_model,
		"ollama_url" => &mut settings.ollama_url,
		"image_provider" => &mut settings.image_provider,
		"image_ollama_url" => &mut settings.image_ollama_url,
		"extraction_provider" => &mut settings.extraction_provider,
		"extraction_ollama_url" => &mut settings.extraction_ollama_url,
		_ => unreachable!(),
	}
}

use VoiceProvider::{Ollama, OpenRouter, Whisper};
const OLLAMA_URL: &str = "http://localhost:11434";

#[component]
fn ProviderButtons(
	providers: &'static [VoiceProvider],
	selected: VoiceProvider,
	label: &'static str,
	on_select: EventHandler<VoiceProvider>,
) -> Element {
	rsx! {
		div { class: "settings-choices", role: "group", aria_label: "{label}",
			for &provider in providers {
				button {
					key: "{provider.key()}",
					class: if selected == provider { "btn primary" } else { "btn" },
					r#type: "button",
					aria_pressed: (selected == provider).to_string(),
					onclick: move |_| on_select.call(provider),
					{provider.label()}
				}
			}
		}
	}
}

fn selected_provider(value: &str) -> VoiceProvider {
	if value == OpenRouter.key() {
		OpenRouter
	} else {
		Ollama
	}
}

fn field_label(id: &str, label: &str, info: Option<&str>) -> Element {
	rsx! {
		if let Some(info) = info {
			div { class: "settings-title",
				label { r#for: "{id}", "{label}" }
				crate::app::settings::Info { title: label, text: info }
			}
		} else {
			label { r#for: "{id}", "{label}" }
		}
	}
}

fn save_ai_setting(
	path: &std::path::Path,
	change: impl FnOnce(&mut Settings),
) -> std::io::Result<Settings> {
	zenosyne_core::settings::update(path, |config: &mut Config| {
		change(&mut config.voice);
		config.voice.clone()
	})
}

#[derive(Clone, Copy)]
struct SettingsEdits {
	fields: Signal<BTreeMap<ModelId, (u64, String)>>,
	edit: Callback<(ModelId, String)>,
	save: Callback<SettingEdit, bool>,
	error: Signal<Option<String>>,
}

type SettingEdit = Box<dyn FnOnce(&mut Settings)>;

pub(crate) fn provide_model_settings(config: Signal<Config>) {
	provide_model_settings_at(config, zenosyne_core::task_db::path());
}

fn provide_model_settings_at(mut config: Signal<Config>, path: Option<std::path::PathBuf>) {
	let mut fields = use_signal(BTreeMap::<ModelId, (u64, String)>::new);
	let mut revision = use_signal(|| 0_u64);
	let mut error = use_signal(|| None::<String>);
	let save = use_callback(move |change: SettingEdit| {
		let result = path
			.as_deref()
			.ok_or_else(|| std::io::Error::other("Cannot locate the settings database"))
			.and_then(|path| save_ai_setting(path, change));
		match result {
			Ok(saved) => {
				config.write().voice = saved;
				error.set(None);
				true
			}
			Err(cause) => {
				error.set(Some(format!("Could not save AI settings: {cause}")));
				false
			}
		}
	});
	// The settings provider stays mounted when switching screens or providers.
	let edit = use_callback(move |(id, value): (ModelId, String)| {
		let version = *revision.peek() + 1;
		revision.set(version);
		fields.write().insert(id, (version, value));
		spawn(async move {
			tokio::time::sleep(ModelId::SAVE_DELAY).await;
			let Some(value) = fields
				.peek()
				.get(&id)
				.filter(|(edited, _)| *edited == version)
				.map(|(_, value)| value.clone())
			else {
				return;
			};
			if save.call(Box::new(move |settings| id.set(settings, value))) {
				fields.write().remove(&id);
			}
		});
	});
	use_context_provider(|| SettingsEdits {
		fields,
		edit,
		save,
		error,
	});
}

#[component]
pub fn ModelSettings(mut config: Signal<Config>) -> Element {
	use crate::sleep::InfoTitle;

	let drafts = use_context::<SettingsEdits>();
	let save = move |change| {
		drafts.save.call(change);
	};
	let mut settings = config.read().voice.clone();
	let field = |settings: &mut Settings, key: &'static str, label, placeholder: &str, info| {
		let value = setting(settings, key);
		let id = format!("settings-ai-{key}");
		rsx! {
			{field_label(&id, label, info)}
			input {
				id: "{id}",
				class: "client-input",
				r#type: "text",
				value: "{value}",
				placeholder: "{placeholder}",
				autocapitalize: "off",
				spellcheck: "false",
				oninput: move |event| {
					let value = event.value();
					save(Box::new(move |settings| *setting(settings, key) = value));
				},
			}
		}
	};
	let voice_provider = settings.voice_provider;
	let model_field = |model: ModelId, label: &str, placeholder: &str| {
		let id = format!("settings-ai-{}", model.key());
		let value = drafts.fields.read().get(&model).map_or_else(
			|| model.value(&config.read().voice).to_owned(),
			|(_, value)| value.clone(),
		);
		rsx! {
			label { r#for: "{id}", "{label}" }
			input {
				id: "{id}",
				class: "client-input",
				r#type: "text",
				value: "{value}",
				placeholder,
				autocapitalize: "off",
				spellcheck: "false",
				oninput: move |event| drafts.edit.call((model, event.value())),
			}
		}
	};
	let openrouter = |model: ModelId| {
		rsx! {
			crate::sealed_token::SealedTokenField {
				config,
				token: zenosyne_core::sealed::Token::OpenRouter,
				id: format!("settings-ai-{}-token", model.key()),
				label: "API token",
				placeholder: "OpenRouter API token",
				info: "The same token is used for voice, image, and text extraction. Set the encryption password in Application to save or unlock this token. It saves as you type; clear it to remove it.",
				on_saved: move |()| config.set(day::load_config()),
			}
			{model_field(model, "Model ID", "provider/model")}
		}
	};
	let image_tab = selected_provider(&settings.image_provider);
	let extraction_tab = selected_provider(&settings.extraction_provider);
	rsx! {
		h3 { class: "settings-heading", "AI" }
		div { class: "ai-settings-group",
			InfoTitle { title: "Voice input", info: voice_provider.help(), sub: true }
			ProviderButtons {
				label: "Voice input",
				providers: &[OpenRouter, Ollama, Whisper],
				selected: voice_provider,
				on_select: move |provider| save(Box::new(move |settings| settings.voice_provider = provider)),
			}
			match voice_provider {
				OpenRouter => openrouter(ModelId::VoiceOpenRouter),
				Ollama => rsx! {
					{field(&mut settings, "ollama_url", "Ollama server", OLLAMA_URL, None)}
					{model_field(ModelId::VoiceOllama, "Ollama audio model", "")}
				},
				Whisper => rsx! {
					{field(&mut settings, "whisper_url", "Whisper server URL", "http://server:8080", Some("Android uses the model loaded on the server. Enter an address reachable from this phone."))}
					{field(&mut settings, "binary", "whisper.cpp binary", "whisper-cli", Some("Desktop only. A name on PATH or a full path."))}
					{field(&mut settings, "whisper_model", "Whisper model file", "/path/to/ggml-base.bin", Some("Desktop only. A ggml .bin file."))}
					{field(&mut settings, "ollama_url", "Ollama server", OLLAMA_URL, None)}
					{model_field(ModelId::VoiceOllama, "Ollama extraction model", "")}
				},
			}
		}
		div { class: "ai-settings-group",
			h4 { class: "settings-subheading", "Image input" }
			ProviderButtons {
				label: "Image input",
				providers: &[OpenRouter, Ollama],
				selected: image_tab,
				on_select: move |provider: VoiceProvider| save(Box::new(move |settings| settings.image_provider = provider.key().into())),
			}
			if image_tab == OpenRouter {
				{openrouter(ModelId::ImageOpenRouter)}
			} else {
				{field(&mut settings, "image_ollama_url", "Ollama server", OLLAMA_URL, None)}
				{model_field(ModelId::ImageOllama, "Ollama image model", "")}
			}
		}
		div { class: "ai-settings-group",
			InfoTitle { title: "Text extraction", info: "Reads events from typed or pasted text.", sub: true }
			ProviderButtons {
				label: "Text extraction",
				providers: &[OpenRouter, Ollama],
				selected: extraction_tab,
				on_select: move |provider: VoiceProvider| save(Box::new(move |settings| settings.extraction_provider = provider.key().into())),
			}
			if extraction_tab == OpenRouter {
				{openrouter(ModelId::ExtractionOpenRouter)}
			} else {
				{field(&mut settings, "extraction_ollama_url", "Ollama server", OLLAMA_URL, None)}
				{model_field(ModelId::ExtractionOllama, "Ollama extraction model", "")}
			}
		}
		if let Some(message) = (drafts.error)() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_waves_show_the_latest_levels_at_the_end() {
		let quiet: Vec<_> = wave_heights(&[]).collect();
		assert_eq!(quiet, [10.0; WAVE_BARS]);
		let mut levels = vec![1.0; WAVE_BARS];
		levels.extend([0.0, 0.25]);
		let heights: Vec<_> = wave_heights(&levels).collect();
		assert_eq!(heights.len(), WAVE_BARS);
		assert_eq!(heights[WAVE_BARS - 3..], [100.0, 10.0, 55.0]);
	}

	#[test]
	fn model_settings_follow_desktop_provider_order() {
		fn preview() -> Element {
			let config = use_signal(|| {
				let mut config = Config::default();
				config.voice.image_provider = "openrouter".into();
				config
			});
			provide_model_settings(config);
			rsx! { ModelSettings { config } }
		}
		let mut dom = VirtualDom::new(preview);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let mut groups = html.split("class=\"ai-settings-group\"").skip(1);
		for (providers, fields) in [
			(
				&["OpenRouter", "Ollama", "whisper.cpp"][..],
				&[
					"Whisper server URL",
					"whisper.cpp binary",
					"Whisper model file",
				][..],
			),
			(
				&["OpenRouter", "Ollama"][..],
				&["API token", "Model ID"][..],
			),
			(
				&["OpenRouter", "Ollama"][..],
				&["Ollama server", "Ollama extraction model"][..],
			),
		] {
			let group = groups.next().unwrap();
			let mut remaining = group;
			for provider in providers {
				remaining = remaining
					.split_once(&format!(">{provider}</button>"))
					.unwrap_or_else(|| panic!("Missing or out of order: {provider}"))
					.1;
			}
			for field in fields {
				remaining = remaining
					.split_once(&format!(">{field}</label>"))
					.unwrap_or_else(|| panic!("Missing or out of order: {field}"))
					.1;
			}
		}
		assert!(groups.next().is_none());
		assert!(!html.contains("Save AI settings"));
		assert!(!html.contains("Encryption password"));
		assert!(!html.contains("class=\"hint\""));
	}

	#[test]
	fn model_settings_edits_save_independently() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		for (id, value) in [
			(ModelId::VoiceOllama, "voice-model"),
			(ModelId::ExtractionOllama, "text-model"),
			(ModelId::ImageOpenRouter, "owner/image-model"),
			(ModelId::ExtractionOllama, ""),
		] {
			save_ai_setting(&path, |settings| id.set(settings, value.into())).unwrap();
		}
		save_ai_setting(&path, |settings| {
			settings.image_provider = "openrouter".into()
		})
		.unwrap();
		let saved = zenosyne_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value
			.voice;
		assert_eq!(saved.model, "voice-model");
		assert!(saved.extraction_ollama_model.is_empty());
		assert_eq!(saved.image_provider, "openrouter");
		assert_eq!(saved.image_openrouter_model, "owner/image-model");
	}

	#[test]
	fn voice_provider_selection_persists_and_shows_its_own_fields() {
		use dioxus::core::Mutation;
		use dioxus::html::{
			PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, path::PathBuf, rc::Rc};

		fn preview(path: PathBuf) -> Element {
			let config = use_signal(|| {
				zenosyne_core::settings::load::<Config>(&path, |_| {})
					.unwrap()
					.value
			});
			provide_model_settings_at(config, Some(path));
			rsx! { ModelSettings { config } }
		}

		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut dom = VirtualDom::new_with_props(preview, path.clone());
		let buttons = dom
			.rebuild_to_vec()
			.edits
			.into_iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name, id } if name == "click" => Some(id),
				_ => None,
			})
			.take(3)
			.collect::<Vec<_>>();
		for ((provider, field), button) in [
			(OpenRouter, "API token"),
			(Ollama, "Ollama audio model"),
			(Whisper, "Whisper server URL"),
		]
		.into_iter()
		.zip(buttons)
		{
			let data = Rc::new(PlatformEventData::new(Box::new(
				SerializedMouseData::default(),
			))) as Rc<dyn Any>;
			dom.runtime()
				.handle_event("click", dioxus::core::Event::new(data, true), button);
			let _ = dom.render_immediate_to_vec();
			let mut reopened = VirtualDom::new_with_props(preview, path.clone());
			reopened.rebuild_in_place();
			let html = dioxus_ssr::render(&reopened);
			let voice = html.split("class=\"ai-settings-group\"").nth(1).unwrap();
			assert!(
				voice.contains(&format!(
					"aria-pressed=\"true\">{}</button>",
					provider.label()
				)),
				"{voice}"
			);
			assert!(voice.contains(&format!(">{field}</label>")), "{voice}");
			assert_eq!(voice.contains("Whisper server URL"), provider == Whisper);
			assert_eq!(voice.contains("Ollama server"), provider != OpenRouter);
		}
	}

	#[test]
	fn model_ids_save_the_latest_edit_even_after_leaving_settings() {
		use dioxus::core::{AttributeValue, Mutation};
		use dioxus::html::{
			PlatformEventData, SerializedFormData, SerializedHtmlEventConverter,
			SerializedMouseData, set_event_converter,
		};
		use std::{any::Any, path::PathBuf, rc::Rc};

		fn preview(path: PathBuf) -> Element {
			let config = use_signal(|| {
				let mut config = Config::default();
				config.voice.image_provider = "openrouter".into();
				config
			});
			provide_model_settings_at(config, Some(path));
			let mut show_settings = use_signal(|| true);
			rsx! {
				button { onclick: move |_| show_settings.set(false), "Leave settings" }
				if show_settings() {
					ModelSettings { config }
				}
			}
		}

		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap()
			.block_on(async {
				let mut dom = VirtualDom::new_with_props(preview, path.clone());
				let initial = dom.rebuild_to_vec();
				let input_id = |wanted| {
					initial
						.edits
						.iter()
						.find_map(|edit| match edit {
							Mutation::SetAttribute {
								name: "id",
								value: AttributeValue::Text(value),
								id,
								..
							} if value == wanted => Some(*id),
							_ => None,
						})
						.unwrap()
				};
				let dispatch = |name, id, data: Box<dyn Any>| {
					let data = Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>;
					dom.runtime()
						.handle_event(name, dioxus::core::Event::new(data, true), id);
				};
				for (id, value) in [
					("settings-ai-image_openrouter_model", "owner/"),
					("settings-ai-extraction_ollama_model", "text:latest"),
					("settings-ai-image_openrouter_model", "owner/vision"),
				] {
					dispatch(
						"input",
						input_id(id),
						Box::new(SerializedFormData::new(value.into(), Vec::new())),
					);
				}
				let leave = initial
					.edits
					.iter()
					.find_map(|edit| match edit {
						Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
						_ => None,
					})
					.unwrap();
				dispatch("click", leave, Box::new(SerializedMouseData::default()));
				let _ = dom.render_immediate_to_vec();
				assert!(!dioxus_ssr::render(&dom).contains("settings-ai-image_openrouter_model"));
				assert!(!path.exists());
				tokio::time::sleep(ModelId::SAVE_DELAY + Duration::from_millis(50)).await;
				let _ = dom.render_immediate_to_vec();
				let settings = zenosyne_core::settings::load::<Config>(&path, |_| {})
					.unwrap()
					.value
					.voice;
				assert_eq!(settings.image_openrouter_model, "owner/vision");
				assert_eq!(settings.extraction_ollama_model, "text:latest");
			});
	}

	#[test]
	fn later_voice_commands_preserve_manual_fields_and_explicit_clears() {
		let mut task = TaskDraft::default();
		let context = json!({"projects":[],"today":"2026-11-17"});
		task.apply(
			&ai_input::voice::validate_patch(
				r#"{"due_time":"21:00","priority":"P1","labels":["home"],"deadline":"2026-11-18 17:30"}"#,
				&context,
			)
			.unwrap(),
		);
		task.metadata.minutes = 45;
		task.apply(&ai_input::voice::validate_patch(r#"{"due":"2026-11-19"}"#, &context).unwrap());
		assert_eq!(task.due_time, "21:00");
		assert_eq!(task.metadata.minutes, 45);
		assert_eq!(task.deadline, "2026-11-18 17:30");
		task.apply(
			&ai_input::voice::validate_patch(
				r#"{"due":"","labels":[],"priority":"none"}"#,
				&context,
			)
			.unwrap(),
		);
		assert!(task.due.is_empty() && task.due_time.is_empty());
		assert!(task.metadata.labels.is_empty() && task.metadata.priority.is_none());
	}
	#[test]
	fn quick_keywords_refine_voice_metadata_without_erasing_other_fields() {
		let mut task = TaskDraft::default();
		task.metadata.labels = vec!["home".into()];
		task.metadata.minutes = 45;
		task.deadline = "2026-12-05".into();
		let (title, task) = task.merge(
			"Pay rent tomorrow p1",
			chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap(),
			&ProjectsSettings::default(),
		);
		assert_eq!(title, "Pay rent");
		assert_eq!(task.due, "2026-11-18");
		assert_eq!(task.metadata.minutes, 45);
		assert_eq!(task.metadata.labels, vec!["home"]);
		assert_eq!(task.deadline, "2026-12-05");
	}
}

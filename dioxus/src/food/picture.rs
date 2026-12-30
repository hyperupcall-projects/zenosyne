// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! Food from a picture. After OpenNutriTracker's `scanner` and `meal_photo`
//! screens, which are one here.
//!
//! **Picture** shows the camera in the page and looks for barcodes, QR codes and
//! nutrition facts all the while ([`Watch`]). It draws a box around each, and its
//! button says which of them it adds ([`Target`]), or adds a picture of anything
//! else. **Upload** is for a picture that was taken before.
//!
//! Such a picture is first looked at on this device, for a code or nutrition
//! facts ([`read_package`]). One without either is of the food itself, and is sent
//! to the image model the person set up ([`read_food`]).
//!
//! [`Facts`] is the same for a product whose nutrition facts nobody has: it only
//! takes a picture of those. Such a picture is kept to be shared, if the person
//! wants that ([`super::sharing`]).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use dioxus::prelude::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use zenosyne_core::food::barcode::{self, Corners, Sight};
use zenosyne_core::food::picture::{self, Answer, FactsFinder, Scan};
use zenosyne_core::food::{Food, reader, search};
use zenosyne_core::ocr::Models;

use super::dialogs::Dialog;
use super::reviewing::look_up;
use super::sharing::{Taken, has_picture};
use super::widgets::{Dialog as Sheet, Icon, TextField, icon};
use super::{Screen, ScreenHead, Tracker, worker};
use crate::media_input::{CAPTURES, Capture};

/// The models that read nutrition facts; see `build.rs`.
const MODELS: Option<Models<'static>> = include!(concat!(env!("OUT_DIR"), "/ocr_models.rs"));

/// What to do about food that no model is there to look at.
const NO_MODEL: &str =
	"A picture of the food itself needs an image model: Settings → AI → Image input.";

/// How long the camera rests between two looks for a code.
const REST: Duration = Duration::from_millis(80);
/// How long it rests between two looks for nutrition facts, which are much more
/// work.
const FACTS_REST: Duration = Duration::from_millis(400);

/// What is left to say when a picture or a barcode opened nothing.
#[derive(Debug, Clone, Default, PartialEq)]
struct Leftover {
	/// A barcode without a product. Nutrition facts that are read after it
	/// belong to it.
	code: Option<String>,
	/// Why there is nothing more.
	problem: Option<String>,
}

impl Leftover {
	fn problem(problem: String) -> Self {
		Self {
			problem: Some(problem),
			code: None,
		}
	}
}

/// What is known of a picture before it is read.
#[derive(Debug, Clone, PartialEq)]
enum Of {
	Anything,
	/// The camera found this barcode in it.
	Code(String),
	/// The camera found nutrition facts in it.
	Label,
	/// It is to have the nutrition facts of the product with this barcode.
	Facts(String),
	/// The same for a product that is known, but without them.
	Product(Box<Food>),
}

impl Of {
	fn wants_facts(&self) -> bool {
		matches!(self, Self::Label | Self::Facts(_) | Self::Product(_))
	}

	fn code(self) -> Option<String> {
		match self {
			Self::Anything | Self::Label => None,
			Self::Code(code) | Self::Facts(code) => Some(code),
			Self::Product(food) => Some(food.code),
		}
	}
}

/// What a picture is, once it was looked at on this device.
enum Package {
	/// One of a package. What it says is open now, or this is left of it.
	Read(Leftover),
	/// Something else, and what to say if that is the end of it.
	Not { problem: String, picture: Vec<u8> },
}

/// What to say when a picture was to show nutrition facts, and does not.
const NO_FACTS: &str =
	"No nutrition facts found in the picture. Get closer, with all of them in view.";

/// What to say when a package's picture gave nothing.
fn nothing(problems: Vec<String>, other_code: bool) -> String {
	if !problems.is_empty() {
		return problems.join(" ");
	}
	if other_code {
		"The QR code does not say which product it is. Take a picture of the barcode or the nutrition facts."
	} else {
		"No barcode or nutrition facts found in the picture. Get closer, with all of it in view."
	}
	.into()
}

/// Reads a package in a picture, all on this device, and opens what it is.
async fn read_package(
	tracker: Tracker,
	bytes: Vec<u8>,
	of: Of,
	mut phase: Signal<&'static str>,
) -> Result<Package, String> {
	let (mut error, mut taken) = (tracker.error, tracker.taken);
	let store = tracker.store.peek().clone();
	let sources = tracker.sources.peek().clone();
	let (mut scan, bytes) = match &of {
		// Which product it is was decided before.
		Of::Product(food) => {
			let scan = Scan {
				code: Some(food.code.clone()),
				product: Some((**food).clone()),
				..Scan::default()
			};
			(scan, bytes)
		}
		Of::Code(code) => {
			let code = code.clone();
			let scan = worker(move || Ok(picture::known(&store, &sources, code))).await?;
			(scan, bytes)
		}
		_ => worker(move || Ok((picture::scan(&store, &sources, &bytes)?, bytes))).await?,
	};
	let is_enough = scan.is_enough();
	let mut problems: Vec<String> = scan.problem.iter().cloned().collect();
	let other_code = scan.other_code;
	let (label, bytes) = match MODELS {
		_ if is_enough => (Ok(None), bytes),
		Some(models) => {
			phase.set("Looking for nutrition facts…");
			worker(move || Ok((picture::read_label(&bytes, models), bytes))).await?
		}
		None => (
			Err("This build of the app cannot read nutrition facts.".into()),
			bytes,
		),
	};
	// What the barcode says still counts when the rest cannot be read.
	let label = label.unwrap_or_else(|problem| {
		problems.push(problem);
		None
	});
	let wants_facts = of.wants_facts() && !is_enough;
	let was_read = label.is_some();
	scan.code = scan.code.or(of.code());
	if let Some(code) = scan.code.clone().filter(|_| wants_facts || was_read) {
		taken.set(Some(Taken {
			code,
			picture: Arc::new(bytes.clone()),
		}));
	}
	if wants_facts && !was_read {
		if problems.is_empty() {
			problems.push(NO_FACTS.into());
		}
		return Ok(Package::Read(Leftover {
			code: scan.code,
			problem: Some(problems.join(" ")),
		}));
	}
	match picture::choose(scan, label) {
		Answer::Product(food) if !was_read => tracker.show(Screen::Detail(Box::new(food))),
		// What was read is checked before it counts, also for a known product.
		Answer::Product(food) | Answer::Label(food) => {
			// The values are no longer those of its page.
			let food = Food {
				url: String::new(),
				..food
			};
			if !food.per_100.is_consistent() || !food.per_100.energy_matches_macros() {
				problems.push(
					"The values that were read do not add up. Compare them with the package."
						.into(),
				);
			}
			tracker.show(Screen::Edit(Box::new(food)));
			if !problems.is_empty() {
				error.set(Some(problems.join(" ")));
			}
		}
		Answer::Unknown(code) => {
			return Ok(Package::Read(Leftover {
				code: Some(code),
				problem: (!problems.is_empty()).then(|| problems.join(" ")),
			}));
		}
		Answer::Nothing => {
			return Ok(Package::Not {
				problem: nothing(problems, other_code),
				picture: bytes,
			});
		}
	}
	Ok(Package::Read(Leftover::default()))
}

/// Sends a picture to the image model, and opens the foods it names.
async fn read_food(
	tracker: Tracker,
	bytes: Vec<u8>,
	mut phase: Signal<&'static str>,
) -> Result<(), String> {
	let ai = tracker.config.peek().voice.clone();
	phase.set("Looking at the food…");
	let foods =
		worker(move || reader::from_picture(&bytes, &ai).map_err(|error| format!("{error:#}")))
			.await?;
	if foods.mentions.is_empty() {
		return Err("No food found in the picture. Try one closer up.".into());
	}
	phase.set("Finding the foods…");
	look_up(tracker, foods).await
}

/// Reads a picture and opens what is in it, or tells what is left to say. One
/// that shows neither a code nor nutrition facts is of the food itself, unless it
/// is known to be `of` something else.
async fn read_picture(
	tracker: Tracker,
	bytes: Vec<u8>,
	of: Of,
	phase: Signal<&'static str>,
) -> Result<Leftover, String> {
	let (problem, picture) = match read_package(tracker, bytes, of, phase).await? {
		Package::Read(left) => return Ok(left),
		Package::Not { problem, picture } => (problem, picture),
	};
	if !reader::reads_photos(&tracker.config.peek().voice) {
		return Ok(Leftover::problem(problem));
	}
	read_food(tracker, picture, phase).await?;
	Ok(Leftover::default())
}

/// What a screen is reading, for its parts.
#[derive(Clone, Copy)]
struct Reading {
	tracker: Tracker,
	/// What is being done, or nothing.
	phase: Signal<&'static str>,
	left: Signal<Leftover>,
	/// The product whose nutrition facts are wanted, and nothing else.
	about: Signal<Option<Food>>,
	watch: Signal<Watch>,
}

fn use_reading(about: Option<Food>) -> Reading {
	let tracker = use_context::<Tracker>();
	let phase = use_signal(|| "");
	let left = use_signal(Leftover::default);
	let about = use_signal(|| about);
	let watch = use_signal(Watch::default);
	use_context_provider(|| Reading {
		tracker,
		phase,
		left,
		about,
		watch,
	})
}

impl Reading {
	fn is_busy(self) -> bool {
		!self.phase.peek().is_empty()
	}

	fn begin(mut self, phase: &'static str) {
		self.left.set(Leftover::default());
		self.phase.set(phase);
	}

	fn finish(mut self, left: Leftover) {
		self.phase.set("");
		self.left.set(left);
	}

	async fn read(self, bytes: Vec<u8>, of: Of) {
		let result = read_picture(self.tracker, bytes, of.clone(), self.phase).await;
		self.finish(result.unwrap_or_else(|problem| Leftover {
			code: of.code(),
			problem: Some(problem),
		}));
	}

	/// Changes what is in view, and draws the page again only if that is new.
	fn note(mut self, change: impl FnOnce(&mut Watch)) {
		let mut seen = self.watch.peek().clone();
		change(&mut seen);
		if *self.watch.peek() != seen {
			self.watch.set(seen);
		}
	}

	/// What the next picture is to be of: the nutrition facts of a product that
	/// has none, or of a barcode that has no product, if there is one.
	fn wanted(self) -> Of {
		if let Some(food) = self.about.peek().clone() {
			return Of::Product(Box::new(food));
		}
		self.left
			.peek()
			.code
			.clone()
			.map_or(Of::Anything, Of::Facts)
	}

	/// Opens the product with a barcode that was typed in.
	fn find(self, code: String) {
		if self.is_busy() {
			return;
		}
		if !barcode::is_valid(&code) {
			self.finish(Leftover::problem(
				"That is not a barcode: it has 8 to 14 digits, and the last one checks the others."
					.into(),
			));
			return;
		}
		self.begin("Looking it up…");
		let tracker = self.tracker;
		let store = tracker.store.peek().clone();
		let sources = tracker.sources.peek().clone();
		spawn(async move {
			let wanted = code.clone();
			let found = worker(move || search::by_barcode(&store, &sources, &wanted)).await;
			self.finish(match found {
				Ok(Some(food)) => {
					tracker.show(Screen::Detail(Box::new(food)));
					Leftover::default()
				}
				Ok(None) => Leftover {
					code: Some(code),
					problem: None,
				},
				Err(problem) => Leftover::problem(problem),
			});
		});
	}
}

/// What the button under the camera adds: the most useful thing in view.
#[derive(Debug, Clone, PartialEq)]
enum Target {
	/// The product with the number in a barcode or a QR code.
	Code { code: String, is_square: bool },
	/// Nutrition facts.
	Facts,
	/// A picture of whatever is there.
	Picture,
}

impl Target {
	fn label(&self) -> &'static str {
		match self {
			Self::Code {
				is_square: false, ..
			} => "Add barcode",
			Self::Code { .. } => "Add QR code",
			Self::Facts => "Add nutrition facts",
			Self::Picture => "Add picture",
		}
	}

	fn icon(&self) -> Icon {
		match self {
			Self::Code {
				is_square: false, ..
			} => Icon::Barcode,
			Self::Code { .. } => Icon::QrCode,
			Self::Facts => Icon::Facts,
			Self::Picture => Icon::Camera,
		}
	}
}

/// A box over what the camera sees.
#[derive(Debug, Clone, PartialEq)]
struct Outline {
	/// The same for as long as the same thing is in view.
	key: String,
	corners: Corners,
	/// Whether it is what the button adds.
	is_target: bool,
}

/// What is in front of the camera, from many looks at it. Codes and nutrition
/// facts are looked for apart, as the latter take longer.
#[derive(Debug, Clone, Default, PartialEq)]
struct Watch {
	codes: Vec<Sight>,
	/// The number in view, once it was seen twice in a row: a blurred one is
	/// sometimes misread.
	sure: Option<(String, bool)>,
	/// How many looks in a row found no code, and no nutrition facts.
	without: (u8, u8),
	facts: Option<Corners>,
}

impl Watch {
	/// After this many looks without it, a code is out of view. A single one can
	/// miss it, and its box would flicker.
	const CODE_GONE: u8 = 4;
	/// The same for nutrition facts.
	const FACTS_GONE: u8 = 2;

	/// Takes in what one look for codes found, the most certain first.
	fn see(&mut self, codes: Vec<Sight>) {
		if codes.is_empty() {
			self.without.0 = (self.without.0 + 1).min(Self::CODE_GONE);
			if self.without.0 == Self::CODE_GONE {
				self.codes.clear();
				self.sure = None;
			}
			return;
		}
		self.without.0 = 0;
		let number = |codes: &[Sight]| {
			let first = codes.first()?;
			Some((first.product.clone()?, first.is_square))
		};
		let now = number(&codes);
		if now.is_none() || now == number(&self.codes) {
			self.sure = now;
		}
		self.codes = codes;
	}

	/// Takes in where one look found nutrition facts.
	fn see_facts(&mut self, facts: Option<Corners>) {
		if facts.is_some() {
			self.without.1 = 0;
			self.facts = facts;
			return;
		}
		self.without.1 = (self.without.1 + 1).min(Self::FACTS_GONE);
		if self.without.1 == Self::FACTS_GONE {
			self.facts = None;
		}
	}

	/// What the button adds. While the nutrition facts of a product are `wanted`,
	/// its own barcode is nothing new.
	fn target(&self, wanted: &Of) -> Target {
		let own = match wanted {
			Of::Facts(code) => Some(code),
			Of::Product(_) => return Target::Facts,
			_ => None,
		};
		if let Some((code, is_square)) = &self.sure
			&& own != Some(code)
		{
			return Target::Code {
				code: code.clone(),
				is_square: *is_square,
			};
		}
		if self.facts.is_some() || wanted.wants_facts() {
			Target::Facts
		} else {
			Target::Picture
		}
	}

	/// The boxes to draw around it all.
	fn outlines(&self, target: &Target) -> Vec<Outline> {
		let codes = self.codes.iter().enumerate().filter_map(|(index, sight)| {
			let is_target = matches!(target, Target::Code { code, is_square }
				if sight.product.as_ref() == Some(code) && sight.is_square == *is_square);
			Some(Outline {
				key: format!("{}-{index}", sight.product.as_deref().unwrap_or("other")),
				corners: sight.corners?,
				is_target,
			})
		});
		let facts = self.facts.map(|corners| Outline {
			key: "facts".to_owned(),
			corners,
			is_target: *target == Target::Facts,
		});
		codes.chain(facts).collect()
	}

	/// Whether there is only a code that does not say which product it is.
	fn names_nothing(&self) -> bool {
		self.codes
			.first()
			.is_some_and(|sight| sight.product.is_none())
	}
}

/// How the camera is.
#[derive(Debug, Clone, Default, PartialEq)]
enum Camera {
	#[default]
	Opening,
	Live,
	/// Why there is no picture.
	Off(String),
}

/// What the camera shows, from `camera.js`.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Look {
	/// Nothing yet.
	Away,
	/// It has to be opened, again if it was before.
	Stopped,
	/// A JPEG of all that is on screen, as Base64.
	Seen(String),
}

/// Looks for nutrition facts beside the look for codes, one picture at a time.
#[derive(Clone, Copy)]
struct FactsLook {
	finder: CopyValue<Arc<Mutex<Option<FactsFinder>>>>,
	/// When the next look may begin. `None` while there is one, or when this
	/// device cannot do it.
	next: CopyValue<Option<Instant>>,
}

fn use_facts_look() -> FactsLook {
	FactsLook {
		finder: use_hook(|| CopyValue::new(Arc::default())),
		next: use_hook(|| CopyValue::new(MODELS.is_some().then(Instant::now))),
	}
}

impl FactsLook {
	fn begin(mut self, reading: Reading, picture: Arc<Vec<u8>>) {
		let (Some(models), Some(next)) = (MODELS, *self.next.peek()) else {
			return;
		};
		if next > Instant::now() {
			return;
		}
		self.next.set(None);
		let finder = self.finder.peek().clone();
		spawn(async move {
			let found = worker(move || {
				let mut finder = finder
					.lock()
					.unwrap_or_else(std::sync::PoisonError::into_inner);
				let finder = match &mut *finder {
					Some(finder) => finder,
					none => none.insert(FactsFinder::new(models)?),
				};
				finder.find(&picture)
			})
			.await;
			match found {
				Ok(facts) => {
					// What was pressed in the meantime has the box it had.
					if !reading.is_busy() {
						reading.note(|watch| watch.see_facts(facts));
					}
					self.next.set(Some(Instant::now() + FACTS_REST));
				}
				Err(error) => log::warn!("nutrition facts are not outlined: {error}"),
			}
		});
	}
}

/// Calls `camera.js`.
async fn ask<T: DeserializeOwned>(call: &str) -> Result<T, String> {
	document::eval(&format!("return await window.__foodCamera.{call};"))
		.join()
		.await
		.map_err(|error| {
			log::warn!("the camera's {call} failed: {error}");
			"The camera stopped working.".to_owned()
		})
}

fn decoded(picture: &str) -> Result<Vec<u8>, String> {
	STANDARD.decode(picture).map_err(|error| error.to_string())
}

/// What to say when the web view cannot open the camera, by its error's name.
fn refusal(name: &str) -> String {
	match name {
		"NotAllowedError" | "SecurityError" => {
			"Zenosyne may not use the camera. Allow it in Android Settings → Apps → Zenosyne → Permissions."
		}
		"NotFoundError" | "OverconstrainedError" => "No camera was found on this device.",
		_ => "The camera could not be opened. Another app may be using it.",
	}
	.into()
}

/// Keeps the camera open while its screen is, and looks at what is in view.
fn use_camera(reading: Reading) -> (Signal<Camera>, UseFuture) {
	let mut camera = use_signal(Camera::default);
	let facts = use_facts_look();
	use_drop(|| {
		let _ = document::eval("window.__foodCamera?.close();");
	});
	let looking = use_future(move || async move {
		camera.set(Camera::Opening);
		let _ = document::eval(include_str!("camera.js")).await;
		loop {
			tokio::time::sleep(REST).await;
			// The camera is off while a picture is read, and nobody sees it under a
			// sheet.
			if reading.is_busy() || reading.tracker.dialog.peek().is_some() {
				continue;
			}
			let picture = match ask::<Look>("look()").await {
				Ok(Look::Seen(picture)) => decoded(&picture),
				Ok(Look::Away) => continue,
				Ok(Look::Stopped) => {
					camera.set(Camera::Opening);
					reading.note(|watch| *watch = Watch::default());
					match ask::<String>("open()").await {
						Ok(problem) if problem.is_empty() => {
							camera.set(Camera::Live);
							continue;
						}
						Ok(problem) => Err(refusal(&problem)),
						Err(problem) => Err(problem),
					}
				}
				Err(problem) => Err(problem),
			};
			let picture = match picture {
				Ok(picture) => picture,
				Err(problem) => {
					camera.set(Camera::Off(problem));
					return;
				}
			};
			let picture = Arc::new(picture);
			facts.begin(reading, picture.clone());
			// Which product it is has been decided there.
			if reading.about.peek().is_some() {
				continue;
			}
			let looked = worker(move || barcode::glance(&picture)).await;
			let codes = looked.unwrap_or_else(|error| {
				log::debug!("could not look for a code: {error}");
				Vec::new()
			});
			if !reading.is_busy() {
				reading.note(|watch| watch.see(codes));
			}
		}
	});
	(camera, looking)
}

/// The screen with the camera, which looks at what is there at once.
#[component]
pub fn Picture() -> Element {
	rsx! {
		if CAPTURES {
			Head {}
			Scanner { about: None }
		} else {
			ScreenHead { title: "Picture" }
			Files { hint: "The camera works in the Android app. Here you can choose a picture.", Digits {} }
		}
	}
}

/// The screen for the nutrition facts of a product that has none.
#[component]
pub fn Facts(food: Food, upload: bool) -> Element {
	rsx! {
		ScreenHead { title: "Nutrition facts" }
		if CAPTURES && !upload {
			Scanner { about: food }
		} else {
			Files {
				hint: "Choose a picture you took of the nutrition facts of {food.name}. They are read on this device.",
				about: food,
			}
		}
	}
}

/// The camera's title, with what it can read behind an ⓘ.
#[component]
fn Head() -> Element {
	let mut dialog = use_context::<Tracker>().dialog;
	rsx! {
		ScreenHead {
			title: "Picture",
			actions: rsx! {
				button {
					class: "food-round food-about",
					r#type: "button",
					title: "What the camera can read",
					aria_label: "What the camera can read",
					aria_haspopup: "dialog",
					onclick: move |_| dialog.set(Some(Dialog::Readable)),
					{icon(Icon::Info, 20)}
				}
			},
		}
	}
}

/// What the camera can read, and where a picture goes. The formats are those in
/// `Barcodes.kt`.
#[component]
pub fn Readable() -> Element {
	let tracker = use_context::<Tracker>();
	let mut dialog = tracker.dialog;
	let config = tracker.config.read();
	let food = if reader::reads_photos(&config.voice) {
		format!(
			"Take a picture. It is sent to {}, which names the food in it.",
			reader::photo_destination(&config.voice)
		)
	} else {
		NO_MODEL.to_owned()
	};
	let kinds = [
		(
			"Barcode",
			"EAN-13, EAN-8, UPC-A or UPC-E. Gets a box as soon as it is in view.",
		),
		(
			"QR code or Data Matrix",
			"One with a product number in it. Also gets a box as soon as it is in view.",
		),
		(
			"Nutrition facts",
			"The table on the package. It gets a box too, and is read on this device.",
		),
		("Food without a package", food.as_str()),
	];
	rsx! {
		Sheet { title: "What the camera can read", on_close: move |()| dialog.set(None),
			for (kind, about) in kinds {
				div { key: "{kind}",
					strong { "{kind}" }
					p { class: "hint", "{about}" }
				}
			}
		}
	}
}

#[component]
fn Scanner(about: Option<Food>) -> Element {
	let reading = use_reading(about);
	let (camera, mut looking) = use_camera(reading);
	rsx! {
		Viewfinder {
			camera: camera(),
			on_take: move |target| {
				if reading.is_busy() || *camera.peek() != Camera::Live {
					return;
				}
				let of = match target {
					// Known by its number, so this is never taken for a picture of food,
					// which would be sent.
					Target::Code { code, .. } => Of::Code(code),
					Target::Facts => match reading.wanted() {
						Of::Anything => Of::Label,
						wanted => wanted,
					},
					Target::Picture => reading.wanted(),
				};
				reading.begin(if matches!(of, Of::Code(_)) {
					"Looking it up…"
				} else {
					"Reading the picture…"
				});
				spawn(async move {
					match ask::<String>("take()").await.and_then(|picture| decoded(&picture)) {
						Ok(picture) => reading.read(picture, of).await,
						Err(problem) => reading.finish(Leftover::problem(problem)),
					}
				});
			},
			on_retry: move |()| looking.restart(),
		}
	}
}

/// What the camera sees, with what can be done about it underneath.
#[component]
fn Viewfinder(
	camera: Camera,
	on_take: EventHandler<Target>,
	on_retry: EventHandler<()>,
) -> Element {
	let reading = use_context::<Reading>();
	let Reading {
		tracker,
		phase,
		mut left,
		about,
		watch,
	} = reading;
	let busy = !phase.read().is_empty();
	let is_live = camera == Camera::Live;
	let is_known = left.read().code.is_some();
	let is_about = about.read().is_some();
	let target = {
		// These two change what is wanted.
		let _ = (left.read(), about.read());
		watch.read().target(&reading.wanted())
	};
	let outlines = watch.read().outlines(&target);
	let has_found = !outlines.is_empty();
	let shown = target.clone();
	let say = if busy {
		Some(phase())
	} else if !is_live {
		Some("Opening the camera…")
	} else if matches!(target, Target::Code { .. }) {
		None
	} else if is_known || is_about {
		Some("Take a picture of its nutrition facts")
	} else if watch.read().names_nothing() {
		Some("This code does not say which product it is")
	} else {
		None
	};
	rsx! {
		div { class: "food-camera", "data-busy": busy.to_string(),
			if let Camera::Off(problem) = &camera {
				div { class: "food-camera-off",
					p { role: "alert", "{problem}" }
					div { class: "food-photo-buttons",
						button {
							class: "btn",
							r#type: "button",
							onclick: move |_| on_retry.call(()),
							"Try again"
						}
						button {
							class: "btn",
							r#type: "button",
							onclick: move |_| {
								tracker.back();
								tracker.capture(match about.peek().clone() {
									Some(food) => Screen::Facts { food: Box::new(food), upload: true },
									None => Screen::Upload,
								});
							},
							"Upload a picture"
						}
					}
				}
			} else {
				if let Some(say) = say {
					p { class: "food-camera-say", role: "status", "{say}" }
				}
				div {
					class: "food-camera-frame",
					"data-found": has_found.to_string(),
					"aria-hidden": "true",
				}
				{boxes(outlines)}
			}
			// These two are the script's; see camera.js.
			video {
				id: "food-camera-live",
				hidden: true,
				muted: true,
				"playsinline": "true",
				"aria-label": "What the camera sees",
			}
			canvas { id: "food-camera-still", hidden: true, "aria-hidden": "true" }
		}
		div { class: "food-foot",
			Leftovers {
				if is_known && !is_about {
					button {
						class: "btn",
						r#type: "button",
						disabled: busy,
						onclick: move |_| {
							left.set(Leftover::default());
						},
						"Scan again"
					}
				}
			}
			div { class: "food-photo-buttons food-camera-buttons",
				button {
					class: "btn primary",
					r#type: "button",
					disabled: busy || !is_live,
					onclick: {
						let target = target.clone();
						move |_| on_take.call(target.clone())
					},
					// Keys only count in a list. With its own, each picture springs in.
					for target in [shown] {
						span { key: "{target.label()}", class: "food-camera-target",
							{icon(target.icon(), 20)}
							"{target.label()}"
						}
					}
				}
			}
		}
	}
}

/// Draws a box around each thing in view. The picture they were found in is just
/// what is on screen, so shares of the one are shares of the other. What they
/// say is also on the button.
fn boxes(outlines: Vec<Outline>) -> Element {
	rsx! {
		svg {
			class: "food-camera-boxes",
			view_box: "0 0 100 100",
			"preserveAspectRatio": "none",
			"aria-hidden": "true",
			for Outline { key, corners, is_target } in outlines {
				g {
					key: "{key}",
					class: "food-camera-box",
					"data-target": is_target.to_string(),
					for _ in 0..2 {
						path {
							d: path(corners),
							// As a style, it glides from one look to the next.
							style: "d:path('{path(corners)}')",
						}
					}
				}
			}
		}
	}
}

fn path(corners: Corners) -> String {
	let [a, b, c, d] = corners.map(|(x, y)| format!("{:.1} {:.1}", x * 100.0, y * 100.0));
	format!("M{a}L{b}L{c}L{d}Z")
}

/// The screen for a picture that was taken before. It begins by choosing one.
#[component]
pub fn Upload() -> Element {
	let tracker = use_context::<Tracker>();
	let config = tracker.config.read();
	let hint = if reader::reads_photos(&config.voice) {
		format!(
			"A barcode, QR code or nutrition facts are read on this device. Any other picture is sent to {}, which names the food in it.",
			reader::photo_destination(&config.voice)
		)
	} else {
		format!("A barcode, QR code or nutrition facts are read on this device. {NO_MODEL}")
	};
	rsx! {
		ScreenHead { title: "Upload" }
		Files { hint }
	}
}

/// Chooses a picture and reads it.
#[component]
fn Files(hint: String, #[props(default)] about: Option<Food>, children: Element) -> Element {
	let reading = use_reading(about);
	let Reading {
		tracker,
		phase,
		left,
		..
	} = reading;
	let choose = move || {
		if reading.is_busy() {
			return;
		}
		let (before, of) = (left.peek().clone(), reading.wanted());
		reading.begin("Opening your pictures…");
		spawn(async move {
			let chosen = async { Capture::start("picture")?.bytes().await }.await;
			match chosen {
				Ok(Some(picture)) => {
					reading.begin("Reading the picture…");
					reading.read(picture, of).await;
				}
				// With nothing chosen, there is nothing to stay for.
				Ok(None) if before == Leftover::default() => tracker.back(),
				Ok(None) => reading.finish(before),
				Err(problem) => reading.finish(Leftover::problem(problem)),
			}
		});
	};
	use_future(move || async move {
		if tracker.captures_now() && CAPTURES {
			choose();
		}
	});
	let busy = !phase.read().is_empty();
	rsx! {
		div { class: "food-body",
			section { class: "food-card",
				p { class: "hint", "{hint}" }
				div { class: "food-photo-buttons",
					if CAPTURES {
						button {
							class: "btn primary",
							r#type: "button",
							disabled: busy,
							onclick: move |_| choose(),
							"Choose a picture"
						}
					} else {
						label { class: "btn primary food-file", "aria-disabled": busy,
							"Choose a picture"
							input {
								r#type: "file",
								accept: "image/jpeg,image/png,image/webp",
								disabled: busy,
								onchange: move |event| async move {
									let Some(file) = event.files().into_iter().next() else {
										return;
									};
									let of = reading.wanted();
									reading.begin("Reading the picture…");
									match file.read_bytes().await {
										Ok(bytes) => reading.read(bytes.to_vec(), of).await,
										Err(problem) => reading.finish(Leftover::problem(problem.to_string())),
									}
								},
							}
						}
					}
				}
				{children}
				Leftovers {}
			}
			if busy {
				p { class: "hint food-phase", role: "status", "{phase}" }
			}
		}
	}
}

/// The digits under a barcode, for where there is no camera to read them.
#[component]
fn Digits() -> Element {
	let reading = use_context::<Reading>();
	let code = use_signal(String::new);
	rsx! {
		form {
			class: "food-code",
			onsubmit: move |event| {
				event.prevent_default();
				reading.find(code.peek().trim().to_owned());
			},
			TextField { label: "A barcode’s digits", value: code, inputmode: "numeric" }
			button { class: "btn", r#type: "submit", disabled: !reading.phase.read().is_empty(), "Find" }
		}
	}
}

/// What is left to say about what was read, with the screen's own buttons for it.
#[component]
fn Leftovers(children: Element) -> Element {
	let Reading {
		tracker,
		left,
		about,
		..
	} = use_context::<Reading>();
	let mut dialog = tracker.dialog;
	let Leftover { code, problem } = left();
	let food = code.map(|code| {
		about().unwrap_or_else(|| Food {
			code,
			..Food::default()
		})
	});
	rsx! {
		if let Some(problem) = &problem {
			p { class: "error-text", role: "alert", "{problem}" }
		}
		if let Some(food) = food {
			div { class: "food-unknown", role: "status",
				p {
					// Without a connection it may well be known.
					if about.read().is_some() {
						"Take another picture of them, or type them in."
					} else if problem.is_none() {
						"No food with the barcode {food.code} yet. Add a picture of its nutrition facts, or type them in."
					} else {
						"The barcode is {food.code}. Add a picture of its nutrition facts, or type them in."
					}
				}
				div { class: "food-photo-buttons",
					if has_picture(tracker, &food.code) {
						button {
							class: "btn",
							r#type: "button",
							aria_haspopup: "dialog",
							onclick: {
								let food = food.clone();
								move |_| dialog.set(Some(Dialog::Share(Box::new(food.clone()))))
							},
							"Share the picture…"
						}
					}
					button {
						class: "btn",
						r#type: "button",
						onclick: move |_| tracker.show(Screen::Edit(Box::new(Food {
							url: String::new(),
							..food.clone()
						}))),
						if about.read().is_some() { "Type them in" } else { "Create custom food" }
					}
					{children}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::super::tests::{config, offline, preview, with_model};
	use super::*;
	use zenosyne_core::config::Config;
	use zenosyne_core::food::Store;

	const CODE: &str = "7394376616228";
	const OTHER: &str = "4006381333931";

	#[test]
	fn a_picture_that_gave_nothing_says_why() {
		assert!(nothing(vec![], false).contains("No barcode or nutrition facts"));
		assert!(nothing(vec![], true).contains("QR code"));
		assert_eq!(nothing(vec!["Offline.".into()], true), "Offline.");
	}

	/// A box in the middle, moved right by `by`.
	fn at(by: f32) -> Corners {
		[(0.2, 0.3), (0.6, 0.3), (0.6, 0.5), (0.2, 0.5)].map(|(x, y)| (x + by, y))
	}

	fn barcode(code: &str) -> Sight {
		Sight {
			is_square: false,
			product: Some(code.into()),
			corners: Some(at(0.0)),
		}
	}

	fn qr_code(code: Option<&str>) -> Sight {
		Sight {
			is_square: true,
			product: code.map(str::to_owned),
			corners: Some(at(0.2)),
		}
	}

	/// What two looks at the same things leave.
	fn seeing(codes: Vec<Sight>, facts: bool) -> Watch {
		let mut watch = Watch::default();
		watch.see(codes.clone());
		watch.see(codes);
		watch.see_facts(facts.then(|| at(0.1)));
		watch
	}

	fn label(watch: &Watch, wanted: &Of) -> &'static str {
		watch.target(wanted).label()
	}

	#[test]
	fn the_button_says_what_is_in_view() {
		let anything = Of::Anything;
		let see = |codes, facts| label(&seeing(codes, facts), &Of::Anything);
		assert_eq!(see(vec![], false), "Add picture");
		assert_eq!(see(vec![barcode(CODE)], false), "Add barcode");
		assert_eq!(see(vec![qr_code(Some(CODE))], false), "Add QR code");
		assert_eq!(see(vec![], true), "Add nutrition facts");
		// The number says more than the table, whose values are read with it.
		assert_eq!(see(vec![barcode(CODE)], true), "Add barcode");
		// An advertisement is nothing to add.
		assert_eq!(see(vec![qr_code(None)], false), "Add picture");
		assert_eq!(see(vec![qr_code(None)], true), "Add nutrition facts");
		assert_eq!(
			seeing(vec![barcode(CODE)], false).target(&anything),
			Target::Code {
				code: CODE.into(),
				is_square: false
			}
		);
	}

	#[test]
	fn a_known_product_only_wants_its_nutrition_facts() {
		let facts = Of::Facts(CODE.into());
		let nothing = Watch::default();
		assert_eq!(label(&nothing, &facts), "Add nutrition facts");
		let own = seeing(vec![barcode(CODE)], false);
		assert_eq!(label(&own, &facts), "Add nutrition facts");
		let other = seeing(vec![barcode(OTHER)], true);
		assert_eq!(label(&other, &facts), "Add barcode", "another package");
		let product = Of::Product(Box::default());
		assert_eq!(label(&other, &product), "Add nutrition facts");
	}

	#[test]
	fn a_code_counts_once_it_was_seen_twice() {
		let mut watch = Watch::default();
		let mut see = |code: Option<&str>| {
			watch.see(code.map(barcode).into_iter().collect());
			label(&watch, &Of::Anything)
		};
		assert_eq!(see(Some(CODE)), "Add picture");
		// A blurred look at the same package.
		assert_eq!(see(Some(OTHER)), "Add picture");
		assert_eq!(see(Some(CODE)), "Add picture");
		assert_eq!(see(None), "Add picture", "it was only missed");
		assert_eq!(see(Some(CODE)), "Add barcode");
	}

	#[test]
	fn what_is_only_missed_for_a_moment_keeps_its_box() {
		let mut watch = seeing(vec![barcode(CODE)], true);
		for _ in 1..Watch::CODE_GONE {
			watch.see(Vec::new());
		}
		watch.see_facts(None);
		assert_eq!(watch.outlines(&Target::Picture).len(), 2);
		watch.see(Vec::new());
		watch.see_facts(None);
		assert_eq!(watch.outlines(&Target::Picture), []);
		assert_eq!(label(&watch, &Of::Anything), "Add picture");
	}

	#[test]
	fn everything_in_view_has_a_box_and_one_is_added() {
		let watch = seeing(
			vec![barcode(CODE), qr_code(Some(CODE)), qr_code(None)],
			true,
		);
		let outlines = watch.outlines(&watch.target(&Of::Anything));
		let targets: Vec<bool> = outlines.iter().map(|one| one.is_target).collect();
		assert_eq!(targets, [true, false, false, false]);
		let mut keys: Vec<&str> = outlines.iter().map(|one| one.key.as_str()).collect();
		keys.dedup();
		assert_eq!(keys.len(), 4, "{keys:?}");
		assert_eq!(path(at(0.0)), "M20.0 30.0L60.0 30.0L60.0 50.0L20.0 50.0Z");
	}

	#[test]
	fn looking_at_nothing_changes_nothing() {
		let mut watch = Watch::default();
		for _ in 0..Watch::CODE_GONE {
			watch.see(Vec::new());
			watch.see_facts(None);
		}
		let before = watch.clone();
		watch.see(Vec::new());
		watch.see_facts(None);
		assert_eq!(watch, before, "or the page would be drawn at every look");
	}

	#[test]
	fn a_code_that_names_no_product_is_mentioned_while_it_is_there() {
		assert!(seeing(vec![qr_code(None)], false).names_nothing());
		assert!(!seeing(vec![barcode(CODE), qr_code(None)], false).names_nothing());
		assert!(!Watch::default().names_nothing());
	}

	#[test]
	fn what_the_script_says_is_understood() {
		let look = |json: &str| serde_json::from_str::<Look>(json).unwrap();
		assert_eq!(look(r#""away""#), Look::Away);
		assert_eq!(look(r#""stopped""#), Look::Stopped);
		assert_eq!(look(r#"{"seen":"AAEC"}"#), Look::Seen("AAEC".into()));
		assert_eq!(decoded("AAEC"), Ok(vec![0, 1, 2]));
		let script = include_str!("camera.js");
		for call in [
			"async open(",
			"async look(",
			"async take(",
			" freeze(",
			" close(",
		] {
			assert!(script.contains(call), "{call}");
		}
	}

	#[test]
	fn a_camera_that_does_not_open_says_what_to_do() {
		assert!(refusal("NotAllowedError").contains("Permissions"));
		assert!(refusal("NotFoundError").contains("No camera"));
		assert!(refusal("NotReadableError").contains("Another app"));
	}

	/// Reads a picture with nothing on it for this device to read. The image model
	/// is a server that hangs up, and says whether it was called.
	fn read_as(of: Of) -> (Result<Leftover, String>, bool) {
		use std::rc::Rc;
		use std::sync::Arc;
		use std::sync::atomic::{AtomicBool, Ordering};

		#[derive(Clone)]
		struct Task(
			Of,
			String,
			Rc<std::cell::RefCell<Option<Result<Leftover, String>>>>,
		);

		#[component]
		fn Root() -> Element {
			let Task(of, url, result) = use_context::<Task>();
			let store = use_context::<Store>();
			let config = use_signal(|| {
				let mut config = config(|_| {});
				config.voice.image_ollama_url = url;
				config.voice.image_ollama_model = "vision".into();
				config
			});
			let sources = offline(&store);
			let tracker = super::super::use_tracker(config, store, sources);
			let phase = use_signal(|| "");
			use_future(move || {
				let (of, result) = (of.clone(), result.clone());
				async move {
					let picture = include_bytes!("../../../assets/noto-hourglass-done.png");
					let read = read_picture(tracker, picture.to_vec(), of, phase).await;
					*result.borrow_mut() = Some(read);
				}
			});
			rsx! {}
		}

		let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
		let url = format!("http://{}", server.local_addr().unwrap());
		let called = Arc::new(AtomicBool::new(false));
		let heard = called.clone();
		std::thread::spawn(move || {
			for _ in server.incoming() {
				heard.store(true, Ordering::SeqCst);
			}
		});
		let directory = tempfile::tempdir().unwrap();
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		let task = Task(of, url, Rc::default());
		let result = task.2.clone();
		runtime.block_on(async {
			let mut dom = VirtualDom::new(Root)
				.with_root_context(task)
				.with_root_context(Store::at(&directory.path().join("food.sqlite3")));
			dom.rebuild_in_place();
			let until = std::time::Instant::now() + Duration::from_secs(20);
			while result.borrow().is_none() && std::time::Instant::now() < until {
				let _ = tokio::time::timeout(Duration::from_millis(100), dom.wait_for_work()).await;
				dom.render_immediate(&mut dioxus::core::NoOpMutations);
			}
		});
		let read = result.borrow_mut().take().expect("it was never read");
		(read, called.load(Ordering::SeqCst))
	}

	#[test]
	fn only_a_picture_of_food_is_sent() {
		let (_, sent) = read_as(Of::Anything);
		assert!(sent, "it can only be of food");
		let nameless = Of::Product(Box::new(Food {
			code: CODE.into(),
			..Food::default()
		}));
		for of in [
			Of::Code(CODE.into()),
			Of::Label,
			Of::Facts(CODE.into()),
			nameless,
		] {
			let wants_facts = of.wants_facts();
			let (left, sent) = read_as(of.clone());
			assert!(!sent, "{of:?}");
			let left = left.unwrap();
			assert_eq!(left.code, of.clone().code());
			assert!(left.problem.is_some() || !wants_facts, "it says nothing");
		}
	}

	#[derive(Clone)]
	struct Setup {
		change: fn(&mut Config),
		camera: Camera,
		left: Leftover,
		phase: &'static str,
		watch: Watch,
	}

	/// Draws the camera's screen as it would be on a phone.
	fn drawn(name: &str, setup: Setup) -> String {
		#[component]
		fn Root() -> Element {
			let Setup {
				change,
				camera,
				left,
				phase,
				watch,
			} = use_context::<Setup>();
			let store = use_context::<Store>();
			let config = use_signal(|| config(change));
			let sources = offline(&store);
			super::super::use_tracker(config, store, sources);
			let reading = use_reading(None);
			use_hook(move || {
				let Reading {
					phase: mut now,
					left: mut after,
					watch: mut seen,
					..
				} = reading;
				now.set(phase);
				after.set(left);
				seen.set(watch);
			});
			rsx! {
				main { class: "food-page",
					div { class: "food-screen",
						Head {}
						Viewfinder { camera, on_take: |_| {}, on_retry: |()| {} }
					}
				}
			}
		}
		let directory = tempfile::tempdir().unwrap();
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		let _entered = runtime.enter();
		let mut dom = VirtualDom::new(Root)
			.with_root_context(setup)
			.with_root_context(Store::at(&directory.path().join("food.sqlite3")));
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		preview(name, &html);
		html
	}

	/// Whether the button under the camera can be pressed.
	fn takes(html: &str) -> bool {
		let (before, _) = html.split_once("food-camera-target").unwrap();
		let button = &before[before.rfind("<button").unwrap()..];
		!button.contains("disabled")
	}

	#[test]
	fn the_camera_looks_for_a_code_and_can_take_a_picture() {
		let live = Setup {
			change: with_model,
			camera: Camera::Live,
			left: Leftover::default(),
			phase: "",
			watch: Watch::default(),
		};
		let html = drawn("camera", live.clone());
		assert!(
			html.contains(r#"aria-label="What the camera can read""#),
			"{html}"
		);
		for gone in ["food-camera-say", "Type digits", r#"class="hint""#] {
			assert!(!html.contains(gone), "{gone}: {html}");
		}
		assert!(html.contains("food-camera-live"), "{html}");
		assert!(takes(&html));
		let html = drawn(
			"camera-busy",
			Setup {
				phase: "Looking it up…",
				..live
			},
		);
		assert!(html.contains("Looking it up…"), "{html}");
		assert!(!takes(&html));
	}

	#[test]
	fn boxes_are_drawn_over_what_the_button_adds() {
		let draw = |name: &str, watch| {
			drawn(
				name,
				Setup {
					change: with_model,
					camera: Camera::Live,
					left: Leftover::default(),
					phase: "",
					watch,
				},
			)
		};
		for (name, watch, says, boxes) in [
			("camera-nothing", Watch::default(), "Add picture", 0),
			(
				"camera-barcode",
				seeing(vec![barcode(CODE)], false),
				"Add barcode",
				1,
			),
			(
				"camera-qr",
				seeing(vec![qr_code(Some(CODE))], false),
				"Add QR code",
				1,
			),
			(
				"camera-facts",
				seeing(vec![], true),
				"Add nutrition facts",
				1,
			),
			(
				"camera-both",
				seeing(vec![barcode(CODE), qr_code(None)], true),
				"Add barcode",
				3,
			),
		] {
			let html = draw(name, watch);
			assert!(html.contains(says), "{name}: {html}");
			assert_eq!(html.matches("food-camera-box\"").count(), boxes, "{name}");
			let targets = html.matches(r#"data-target="true""#).count();
			assert_eq!(targets, boxes.min(1), "{name}: {html}");
			assert!(takes(&html));
		}
	}

	#[test]
	fn a_barcode_nobody_knows_asks_for_its_nutrition_facts_and_sends_nothing() {
		let html = drawn(
			"camera-unknown",
			Setup {
				change: with_model,
				camera: Camera::Live,
				left: Leftover {
					code: Some(CODE.into()),
					problem: None,
				},
				phase: "",
				watch: Watch::default(),
			},
		);
		for part in [CODE, "Scan again", "Create custom food", "nutrition facts"] {
			assert!(html.contains(part), "{part}: {html}");
		}
		assert!(!html.contains("is sent to"), "{html}");
	}

	#[test]
	fn without_the_camera_there_are_other_ways() {
		let html = drawn(
			"camera-off",
			Setup {
				change: with_model,
				camera: Camera::Off(refusal("NotAllowedError")),
				left: Leftover::default(),
				phase: "",
				watch: Watch::default(),
			},
		);
		for part in [r#"role="alert""#, "Try again", "Upload a picture"] {
			assert!(html.contains(part), "{part}: {html}");
		}
		assert!(!takes(&html));
	}
}

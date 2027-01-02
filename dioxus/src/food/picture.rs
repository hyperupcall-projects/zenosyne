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

use std::collections::HashMap;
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
/// A look that takes longer than this was lost, and the next one begins.
const LOST: Duration = Duration::from_secs(3);
/// This many looks in a row have to fail before the camera counts as broken.
const MOST_FAILURES: u8 = 5;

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

/// A code in view, for as long as it is there.
#[derive(Debug, Clone, PartialEq)]
struct Tracked {
	sight: Sight,
	/// Whether it was seen twice: a blurred one is sometimes misread.
	is_sure: bool,
	/// Whether the last look found it.
	is_seen: bool,
	/// When a look last found it.
	last: Instant,
}

/// What is in front of the camera, from many looks at it. Codes and nutrition
/// facts are looked for apart, as the latter take longer.
#[derive(Debug, Clone, Default, PartialEq)]
struct Watch {
	/// Each code by itself, the one seen first at the front. A look often finds
	/// only some of them.
	codes: Vec<Tracked>,
	/// How many looks in a row found no nutrition facts.
	without_facts: u8,
	facts: Option<Corners>,
}

impl Watch {
	/// How long a code counts as in view after it was last seen. A hand that
	/// moves blurs a few looks in a row, and its box would flicker.
	const CODE_STAYS: Duration = Duration::from_millis(700);
	/// After this many looks without them, nutrition facts are out of view.
	const FACTS_GONE: u8 = 2;

	/// Takes in what one look for codes found.
	fn see(&mut self, codes: Vec<Sight>, now: Instant) {
		for code in &mut self.codes {
			code.is_seen = false;
		}
		for sight in codes {
			let same = self.codes.iter_mut().find(|code| {
				!code.is_seen
					&& code.sight.product == sight.product
					&& code.sight.is_square == sight.is_square
			});
			match same {
				Some(code) => {
					*code = Tracked {
						sight,
						is_sure: true,
						is_seen: true,
						last: now,
					}
				}
				None => self.codes.push(Tracked {
					sight,
					is_sure: false,
					is_seen: true,
					last: now,
				}),
			}
		}
		self.codes
			.retain(|code| now.duration_since(code.last) < Self::CODE_STAYS);
	}

	/// Takes in where one look found nutrition facts.
	fn see_facts(&mut self, facts: Option<Corners>) {
		if facts.is_some() {
			self.without_facts = 0;
			self.facts = facts;
			return;
		}
		self.without_facts = (self.without_facts + 1).min(Self::FACTS_GONE);
		if self.without_facts == Self::FACTS_GONE {
			self.facts = None;
		}
	}

	/// The number in view. That of a barcode goes before that of a QR code, and
	/// the one seen first before a later one, so that the button does not change
	/// with each look.
	fn product(&self) -> Option<(&String, bool)> {
		self.codes
			.iter()
			.filter(|code| code.is_sure)
			.filter_map(|code| Some((code.sight.product.as_ref()?, code.sight.is_square)))
			.min_by_key(|(_, is_square)| *is_square)
	}

	/// What the button adds. While the nutrition facts of a product are `wanted`,
	/// its own barcode is nothing new.
	fn target(&self, wanted: &Of) -> Target {
		let own = match wanted {
			Of::Facts(code) => Some(code),
			Of::Product(_) => return Target::Facts,
			_ => None,
		};
		if let Some((code, is_square)) = self.product()
			&& own != Some(code)
		{
			return Target::Code {
				code: code.clone(),
				is_square,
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
		let mut keys = HashMap::new();
		let codes = self.codes.iter().filter_map(|code| {
			let sight = &code.sight;
			// Two of the same are told apart by their order.
			let name = (sight.product.as_deref().unwrap_or("other"), sight.is_square);
			let count = keys.entry(name).or_insert(0);
			*count += 1;
			let is_target = matches!(target, Target::Code { code, is_square }
				if sight.product.as_ref() == Some(code) && sight.is_square == *is_square);
			// What was misread once is gone with the next look.
			(code.is_sure || code.is_seen).then_some(Outline {
				key: format!("{}-{}-{count}", name.0, name.1),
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
		!self.codes.is_empty() && self.codes.iter().all(|code| code.sight.product.is_none())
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
		let mut failures = 0;
		loop {
			tokio::time::sleep(REST).await;
			// The camera is off while a picture is read, and nobody sees it under a
			// sheet.
			if reading.is_busy() || reading.tracker.dialog.peek().is_some() {
				continue;
			}
			let look = match tokio::time::timeout(LOST, ask::<Look>("look()")).await {
				Ok(look) => look,
				Err(_) => {
					log::debug!("a look through the camera was lost");
					continue;
				}
			};
			let picture = match look {
				Ok(Look::Seen(picture)) => decoded(&picture),
				Ok(Look::Away) => continue,
				Ok(Look::Stopped) => {
					camera.set(Camera::Opening);
					reading.note(|watch| *watch = Watch::default());
					let problem = match ask::<String>("open()").await {
						Ok(problem) if problem.is_empty() => {
							camera.set(Camera::Live);
							continue;
						}
						Ok(problem) => refusal(&problem),
						Err(problem) => problem,
					};
					camera.set(Camera::Off(problem));
					return;
				}
				Err(problem) => Err(problem),
			};
			let picture = match picture {
				Ok(picture) => picture,
				// One that fails says little about the next.
				Err(_) if failures < MOST_FAILURES => {
					failures += 1;
					continue;
				}
				Err(problem) => {
					camera.set(Camera::Off(problem));
					return;
				}
			};
			failures = 0;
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
				reading.note(|watch| watch.see(codes, Instant::now()));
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
mod tests;

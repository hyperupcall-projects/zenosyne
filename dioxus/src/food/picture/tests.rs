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
	let now = Instant::now();
	watch.see(codes.clone(), now);
	watch.see(codes, now);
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

/// Looks at codes one after the other, a tenth of a second apart, and says what
/// the button and the boxes are after each.
fn looks(codes: &[&[Sight]]) -> Vec<(&'static str, usize)> {
	let start = Instant::now();
	let mut watch = Watch::default();
	(0..)
		.zip(codes)
		.map(|(index, codes)| {
			watch.see(codes.to_vec(), start + Duration::from_millis(100) * index);
			let target = watch.target(&Of::Anything);
			(target.label(), watch.outlines(&target).len())
		})
		.collect()
}

#[test]
fn a_code_counts_once_it_was_seen_twice() {
	let (code, misread) = ([barcode(CODE)], [barcode(OTHER)]);
	assert_eq!(
		looks(&[&code, &misread, &[], &code, &[]]),
		[
			("Add picture", 1),
			("Add picture", 1),
			("Add picture", 0),
			("Add barcode", 1),
			("Add barcode", 1),
		]
	);
}

#[test]
fn a_barcode_that_is_missed_beside_a_qr_code_stays_on_the_button() {
	let (both, qr) = ([barcode(CODE), qr_code(None)], [qr_code(None)]);
	let seen = looks(&[&both, &both, &qr, &qr, &both, &qr]);
	assert_eq!(seen[1..], [("Add barcode", 2); 5]);
}

#[test]
fn a_misread_look_leaves_the_button_alone() {
	let (code, misread) = ([barcode(CODE)], [barcode(OTHER)]);
	let seen = looks(&[&code, &code, &misread, &code]);
	assert!(seen[1..].iter().all(|(label, _)| *label == "Add barcode"));
}

#[test]
fn another_package_takes_over_once_the_first_is_gone() {
	let start = Instant::now();
	let mut watch = seeing(vec![barcode(CODE)], false);
	for by in [100, 200, 900] {
		watch.see(vec![barcode(OTHER)], start + Duration::from_millis(by));
	}
	let target = watch.target(&Of::Anything);
	assert!(matches!(target, Target::Code { code, .. } if code == OTHER));
	assert_eq!(watch.codes.len(), 1);
}

#[test]
fn what_is_only_missed_for_a_moment_keeps_its_box() {
	let mut watch = seeing(vec![barcode(CODE)], true);
	let last = watch.codes[0].last;
	watch.see(Vec::new(), last + Watch::CODE_STAYS / 2);
	watch.see_facts(None);
	assert_eq!(watch.outlines(&Target::Picture).len(), 2);
	watch.see(Vec::new(), last + Watch::CODE_STAYS);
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
	for _ in 0..Watch::FACTS_GONE {
		watch.see(Vec::new(), Instant::now());
		watch.see_facts(None);
	}
	let before = watch.clone();
	watch.see(Vec::new(), Instant::now());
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
	let script = include_str!("../camera.js");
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
				let picture = include_bytes!("../../../../assets/noto-hourglass-done.png");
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

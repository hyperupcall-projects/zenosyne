use super::*;

/// What a page offers Back, and what was undone.
#[derive(Clone, Default)]
struct Probe {
	steps: Rc<RefCell<Option<Steps>>>,
	open: Rc<RefCell<Option<Open>>>,
	undone: Rc<RefCell<Vec<String>>>,
}

#[derive(Clone, Copy)]
struct Open {
	page: Signal<bool>,
	sheet: Signal<bool>,
	menu: Signal<bool>,
	typed: Signal<String>,
}

impl PartialEq for Probe {
	fn eq(&self, _: &Self) -> bool {
		true
	}
}

/// A page with a sheet over it, which has a menu of its own.
fn page(probe: Probe) -> Element {
	use_context_provider(|| {
		let steps = Steps::default();
		*probe.steps.borrow_mut() = Some(steps.clone());
		steps
	});
	let mut open = use_hook(|| Open {
		page: Signal::new(true),
		sheet: Signal::new(false),
		menu: Signal::new(false),
		typed: Signal::new(String::new()),
	});
	*probe.open.borrow_mut() = Some(open);
	let undone = probe.undone.clone();
	rsx! {
		if (open.sheet)() {
			Sheet { probe: probe.clone() }
		}
		if (open.page)() {
			Back {
				under: true,
				undo: move |()| {
					undone.borrow_mut().push("page".to_owned());
					open.page.set(false);
				},
			}
		}
	}
}

#[component]
fn Sheet(probe: Probe) -> Element {
	let mut open = probe.open.borrow().unwrap();
	let sheet = probe.undone.clone();
	let menu = probe.undone.clone();
	let typed = (open.typed)();
	rsx! {
		div {
			Back {
				unsaved: !typed.is_empty(),
				undo: {
					let typed = typed.clone();
					move |()| {
						sheet.borrow_mut().push(format!("sheet {typed}"));
						open.sheet.set(false);
					}
				},
			}
			p { "The sheet" }
			if (open.menu)() {
				div {
					Back {
						undo: move |()| {
							menu.borrow_mut().push("menu".to_owned());
							open.menu.set(false);
						},
					}
				}
			}
		}
	}
}

struct Phone {
	dom: VirtualDom,
	probe: Probe,
}

impl Phone {
	fn new() -> Self {
		let probe = Probe::default();
		let mut dom = VirtualDom::new_with_props(page, probe.clone());
		dom.rebuild_in_place();
		dom.render_immediate_to_vec();
		Self { dom, probe }
	}

	fn change(&mut self, change: impl FnOnce(Open)) {
		let open = self.probe.open.borrow().unwrap();
		self.dom.in_runtime(|| change(open));
		self.draw();
	}

	fn press(&mut self) {
		let steps = self.probe.steps.borrow().clone().unwrap();
		self.dom.in_runtime(|| steps.press());
		self.draw();
	}

	fn draw(&mut self) {
		// The second lets what waits for a drawing to be over run.
		self.dom.render_immediate_to_vec();
		self.dom.render_immediate_to_vec();
	}

	fn undone(&self) -> Vec<String> {
		self.probe.undone.borrow().clone()
	}

	fn left(&self) -> usize {
		let steps = self.probe.steps.borrow();
		steps.as_ref().unwrap().0.borrow().steps.len()
	}

	fn html(&self) -> String {
		dioxus_ssr::render(&self.dom)
	}
}

/// Whether Back asks before it closes what `dom` begins with.
pub(crate) fn asks(mut dom: VirtualDom) -> bool {
	let steps = Steps::default();
	dom.provide_root_context(steps.clone());
	dom.rebuild_in_place();
	dom.render_immediate_to_vec();
	assert!(!steps.is_empty(), "there is nothing for Back to undo");
	dom.in_runtime(|| steps.press());
	dom.render_immediate_to_vec();
	dioxus_ssr::render(&dom).contains("Close without saving?")
}

#[test]
fn back_undoes_the_newest_first_and_the_page_last() {
	let mut phone = Phone::new();
	phone.change(|mut open| open.sheet.set(true));
	phone.change(|mut open| open.menu.set(true));
	assert_eq!(phone.left(), 3);
	for _ in 0..3 {
		phone.press();
	}
	assert_eq!(phone.undone(), ["menu", "sheet ", "page"]);
	// Nothing is left, so the next one is Android's.
	assert_eq!(phone.left(), 0);
	phone.press();
	assert_eq!(phone.undone().len(), 3);
}

#[test]
fn a_page_turned_to_under_an_open_sheet_still_goes_last() {
	let mut phone = Phone::new();
	phone.change(|mut open| open.page.set(false));
	phone.change(|mut open| open.sheet.set(true));
	phone.change(|mut open| open.page.set(true));
	phone.press();
	phone.press();
	assert_eq!(phone.undone(), ["sheet ", "page"]);
}

#[test]
fn a_menu_that_opens_together_with_its_sheet_goes_before_it() {
	let mut phone = Phone::new();
	phone.change(|mut open| {
		open.menu.set(true);
		open.sheet.set(true);
	});
	phone.press();
	phone.press();
	assert_eq!(phone.undone(), ["menu", "sheet "]);
}

#[test]
fn what_is_closed_on_screen_is_no_longer_there_to_undo() {
	let mut phone = Phone::new();
	phone.change(|mut open| {
		open.menu.set(true);
		open.sheet.set(true);
	});
	phone.change(|mut open| open.sheet.set(false));
	assert_eq!(phone.left(), 1);
	phone.press();
	assert_eq!(phone.undone(), ["page"]);
}

#[test]
fn back_asks_before_it_throws_away_what_was_typed() {
	let mut phone = Phone::new();
	phone.change(|mut open| open.sheet.set(true));
	phone.change(|mut open| open.typed.set("Milk".to_owned()));
	phone.press();
	assert!(phone.html().contains("Close without saving?"));
	assert!(phone.undone().is_empty());
	// Back again keeps what was typed.
	phone.press();
	assert!(!phone.html().contains("Close without saving?"));
	assert!(phone.html().contains("The sheet"));
	assert!(phone.undone().is_empty());
	// Once it is saved there is nothing to ask.
	phone.change(|mut open| open.typed.set(String::new()));
	phone.press();
	assert_eq!(phone.undone(), ["sheet "]);
}

/// Every sheet and menu has something behind it that closes it on a tap. Back
/// has to close it as well, so each of those needs a [`Back`] next to it.
/// Clears the page while drawing it, and says whether everything went.
fn clear(phone: &mut Phone, meanwhile: impl FnMut(&mut Phone)) -> bool {
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(clearing(phone, meanwhile))
}

async fn clearing(phone: &mut Phone, mut meanwhile: impl FnMut(&mut Phone)) -> bool {
	let steps = phone.probe.steps.borrow().clone().unwrap();
	let mut clearing = std::pin::pin!(steps.clear());
	loop {
		// The page it runs in lends it what it needs.
		let step = std::future::poll_fn(|context| {
			std::task::Poll::Ready(
				phone
					.dom
					.in_scope(ScopeId::APP, || clearing.as_mut().poll(context)),
			)
		});
		if let std::task::Poll::Ready(cleared) = step.await {
			return cleared;
		}
		phone.draw();
		meanwhile(phone);
		tokio::time::sleep(std::time::Duration::from_millis(1)).await;
	}
}

#[test]
fn all_that_is_open_over_the_page_can_be_cleared_at_once() {
	let mut phone = Phone::new();
	assert!(clear(&mut phone, |_| {}), "there is nothing to clear");
	phone.change(|mut open| {
		open.sheet.set(true);
		open.menu.set(true);
	});
	assert!(clear(&mut phone, |_| {}));
	assert_eq!(phone.undone(), ["menu", "sheet "], "the page stays");
	assert_eq!(phone.left(), 1);
}

#[test]
fn clearing_asks_before_it_throws_away_what_was_typed() {
	for discard in [true, false] {
		let mut phone = Phone::new();
		phone.change(|mut open| {
			open.sheet.set(true);
			open.typed.set("Buy milk".to_owned());
		});
		let mut answered = false;
		let cleared = clear(&mut phone, |phone| {
			if answered || !phone.html().contains("Close without saving?") {
				return;
			}
			answered = true;
			if discard {
				phone.change(|mut open| open.sheet.set(false));
			} else {
				phone.press();
			}
		});
		assert!(answered);
		assert_eq!(cleared, discard);
		assert_eq!(phone.html().contains("The sheet"), !discard);
	}
}

#[test]
fn everything_that_closes_on_a_tap_outside_it_also_closes_on_back() {
	fn sources(directory: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
		for entry in std::fs::read_dir(directory).unwrap() {
			let path = entry.unwrap().path();
			if path.is_dir() {
				sources(&path, found);
			} else if path.extension().is_some_and(|extension| extension == "rs")
				&& !path.ends_with("tests.rs")
			{
				found.push(path);
			}
		}
	}

	let mut files = Vec::new();
	let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
	sources(&root, &mut files);
	let mut missing = Vec::new();
	let mut seen = 0;
	for file in files {
		let text = std::fs::read_to_string(&file).unwrap();
		let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
		let lines: Vec<&str> = text.lines().collect();
		for (index, line) in lines.iter().enumerate() {
			let compact = line.replace(' ', "");
			let behind = compact.contains("class:\"")
				&& (line.contains("modal-backdrop") || line.contains("-dismiss\""));
			if !behind {
				continue;
			}
			seen += 1;
			let near = &lines[index.saturating_sub(4)..lines.len().min(index + 14)];
			if !near.iter().any(|line| line.contains("Back {")) {
				missing.push(format!("{}:{}", file.display(), index + 1));
			}
		}
	}
	assert!(seen > 40, "only {seen} were found");
	assert!(missing.is_empty(), "Back does not close: {missing:#?}");
}

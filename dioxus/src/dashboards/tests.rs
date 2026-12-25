//! The dashboards page, drawn from made-up numbers in a directory of its
//! own. Nothing here opens the app's database.

use std::time::Instant;

use zenosyne_core::dashboards::{Over, Store, Template, WidgetEdit};
use zenosyne_core::metrics::{self, Agg, Comparison, Edit, MetricKey};

use super::*;

#[path = "../../../core/tests/support/sample.rs"]
mod sample;

/// The page over a database of its own.
struct Fixture {
	_folder: tempfile::TempDir,
	path: PathBuf,
	runtime: tokio::runtime::Runtime,
	dom: VirtualDom,
	board: std::rc::Rc<std::cell::Cell<Option<Board>>>,
}

#[derive(Clone)]
struct Setup {
	path: PathBuf,
	board: std::rc::Rc<std::cell::Cell<Option<Board>>>,
}

#[component]
fn Root() -> Element {
	let setup = use_context::<Setup>();
	use_context_provider(|| {
		let today = Board::today();
		Numbers(Signal::new(metrics::current(&setup.path, today).unwrap()))
	});
	let config = use_signal(Config::default);
	let board = provide(config, Some(setup.path.clone()));
	setup.board.set(Some(board));
	rsx! { DashboardsPage {} }
}

/// A copy of the sample's database, which is only written once.
fn filled(path: &std::path::Path) {
	static SAMPLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
	let sample = SAMPLE.get_or_init(|| {
		let folder = tempfile::tempdir().unwrap();
		let from = folder.path().join("sample.sqlite3");
		sample::fill(&from, Board::today());
		// In one file, without what is still in the log beside it.
		let copy = folder.path().join("copy.sqlite3");
		rusqlite::Connection::open(&from)
			.unwrap()
			.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
			.unwrap();
		std::fs::read(copy).unwrap()
	});
	std::fs::write(path, sample).unwrap();
}

impl Fixture {
	fn new() -> Self {
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("zenosyne.sqlite3");
		filled(&path);
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		let board = std::rc::Rc::default();
		let setup = Setup {
			path: path.clone(),
			board: std::rc::Rc::clone(&board),
		};
		let mut dom = VirtualDom::new(Root).with_root_context(setup);
		runtime.block_on(async { dom.rebuild_in_place() });
		let mut fixture = Self {
			_folder: folder,
			path,
			runtime,
			dom,
			board,
		};
		fixture.settle(|page| page.loaded);
		fixture
	}

	fn page<T>(&self, look: impl FnOnce(&Page) -> T) -> T {
		let board = self.board.get().unwrap();
		self.dom.in_runtime(|| look(&board.page.peek()))
	}

	/// Lets everything that is under way come to its end.
	fn settle(&mut self, done: impl Fn(&Page) -> bool) {
		let until = Instant::now() + Duration::from_secs(20);
		while !self.page(|page| done(page)) {
			assert!(Instant::now() < until, "it never got there");
			let (runtime, dom) = (&self.runtime, &mut self.dom);
			runtime.block_on(async {
				let _ = tokio::time::timeout(Duration::from_millis(100), dom.wait_for_work()).await;
				dom.render_immediate(&mut dioxus::core::NoOpMutations);
			});
		}
	}

	fn send(&mut self, act: Act) {
		let board = self.board.get().unwrap();
		let runtime = &self.runtime;
		let dom = &self.dom;
		runtime.block_on(async { dom.in_scope(ScopeId::APP, || board.send(act)) });
		self.settle(|page| !page.reading);
	}

	fn html(&mut self) -> String {
		let (runtime, dom) = (&self.runtime, &mut self.dom);
		runtime.block_on(async { dom.render_immediate(&mut dioxus::core::NoOpMutations) });
		dioxus_ssr::render(&self.dom)
	}

	/// What the page shows. `ZENOSYNE_DASHBOARDS_PREVIEW=<dir>` saves it as a
	/// page to look at.
	fn show(&mut self, name: &str) -> String {
		let html = self.html();
		if let Ok(folder) = std::env::var("ZENOSYNE_DASHBOARDS_PREVIEW") {
			for theme in ["light", "dark"] {
				let css = crate::style::preview_css();
				std::fs::write(
					std::path::Path::new(&folder).join(format!("{name}-{theme}.html")),
					format!("<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{css}</style><body><div class=\"app\">{html}</div></body></html>"),
				)
				.unwrap();
			}
		}
		assert!(!html.contains(r#"role="alert""#), "{name}: {html}");
		html
	}

	fn metric(&self, key: &str) -> Box<Metric> {
		let board = self.board.get().unwrap();
		let key: MetricKey = key.into();
		self.dom
			.in_runtime(|| Box::new(board.numbers.peek().metric(&key).unwrap().clone()))
	}

	fn first(&self) -> String {
		self.page(|page| page.widgets().next().unwrap().id.clone())
	}
}

fn assert_all(html: &str, words: &[&str]) {
	for words in words {
		assert!(html.contains(words), "no {words}: {html}");
	}
}

#[test]
fn a_dashboard_is_made_changed_and_taken_back() {
	let mut fixture = Fixture::new();
	let html = fixture.show("start");
	assert_all(&html, &["Blank", "Overview", "Nutrition", "Work and sleep"]);

	fixture.send(Act::Create(Template::Overview));
	let html = fixture.show("overview");
	assert_all(
		&html,
		&[
			"Overview",
			"Weight",
			"Tracked work",
			"from the 30 days before",
			"7-day average",
			"Nothing recorded yet",
			"Last 30 days",
		],
	);
	// Each chart is drawn, and says what it is without being seen.
	assert!(html.matches("<svg").count() > 8);
	assert!(
		html.contains(r#"aria-label="Screen time, Daily average"#),
		"{html}"
	);
	fixture.settle(|page| page.views.len() == page.widgets().count());

	let first = fixture.first();
	fixture.send(Act::Edit(true));
	let html = fixture.show("editing");
	assert_all(
		&html,
		&["Done", "Move earlier", "Wider", "Taller", "Remove"],
	);
	fixture.send(Act::StepWidget(first.clone(), true));
	assert_ne!(fixture.first(), first);
	fixture.send(Act::RemoveWidget(first.clone()));
	let html = fixture.show("removed");
	assert_all(&html, &["Removed Weight", "Undo"]);
	fixture.send(Act::Undo);
	fixture.settle(|page| page.views.len() == 8);
	assert!(fixture.page(|page| page.library.widget(&first).is_some()));

	// What is on the page is what was saved.
	let saved = Store::at(&fixture.path);
	let until = Instant::now() + Duration::from_secs(20);
	while saved.load().unwrap() != fixture.page(|page| page.library.clone()) {
		assert!(Instant::now() < until, "it was never saved");
		fixture.settle(|_| true);
		std::thread::sleep(Duration::from_millis(20));
		fixture.html();
	}
}

#[test]
fn a_widget_is_made_from_any_numbers() {
	let mut fixture = Fixture::new();
	fixture.send(Act::Create(Template::Blank));
	assert_all(&fixture.show("blank"), &["Nothing on it yet", "Heatmap"]);
	fixture.send(Act::AddWidget(None));
	let html = fixture.show("adding");
	assert_all(
		&html,
		&["Add a widget", "Choose a number to show", "disabled"],
	);

	let edit = |edit| Act::Widget(edit);
	let protein = fixture.metric("food.protein");
	fixture.send(edit(WidgetEdit::Metric(0, protein)));
	fixture.send(edit(WidgetEdit::Kind(WidgetKind::Line)));
	let carbs = fixture.metric("food.carbs");
	fixture.send(edit(WidgetEdit::Metric(1, carbs)));
	fixture.send(edit(WidgetEdit::Title("Macros".into())));
	fixture.send(edit(WidgetEdit::Rule(true)));
	fixture.send(edit(WidgetEdit::RuleEdit(Edit::Comparison(
		Comparison::AtLeast,
	))));
	fixture.send(edit(WidgetEdit::RuleEdit(Edit::Value("120".into()))));
	fixture.settle(|page| {
		page.preview.as_ref().is_some_and(|view| {
			view.title == "Macros"
				&& matches!(&view.content, Content::Chart(chart) if chart.rule.is_some())
		})
	});
	let html = fixture.show("editor");
	assert_all(
		&html,
		&[
			"Macros",
			"Add another beside it…",
			"Take it off",
			"Taken together as",
			"One point for each",
			"Hold it against a target",
			"Columns",
			"stroke-dasharray",
		],
	);
	fixture.send(edit(WidgetEdit::Agg(Some(Agg::Mean))));
	fixture.send(Act::SaveWidget);
	let id = fixture.first();
	fixture.settle(|page| page.views.contains_key(&page.widgets().next().unwrap().id));
	let html = fixture.show("made");
	assert_all(&html, &["Macros", "Protein", "Carbs"]);

	// A place on a chart that is tapped tells what is there.
	let board = fixture.board.get().unwrap();
	fixture.dom.in_runtime(|| {
		let mut spot = board.spot;
		spot.set(Some((id.clone(), 20)));
	});
	assert!(fixture.show("told").contains("dash-told-title"));

	fixture.send(Act::ShowTable(id.clone()));
	let html = fixture.show("table");
	assert_all(&html, &["<table", "When", "Protein", "Carbs", " g</td>"]);
	fixture.send(Act::Close);
	fixture.send(Act::ShowWidgetMenu(id));
	let html = fixture.show("widget-menu");
	assert_all(
		&html,
		&["Change…", "Show as a table", "Duplicate", "Remove"],
	);
}

#[test]
fn goals_heatmaps_and_notes_are_shown() {
	let mut fixture = Fixture::new();
	fixture.send(Act::Create(Template::Blank));
	let add = |fixture: &mut Fixture, kind, edits: Vec<WidgetEdit>| {
		fixture.send(Act::AddWidget(Some(kind)));
		for edit in edits {
			fixture.send(Act::Widget(edit));
		}
		fixture.send(Act::SaveWidget);
		assert!(
			fixture.page(|page| page.over.is_none()),
			"{kind:?} is not ready"
		);
	};
	add(
		&mut fixture,
		WidgetKind::Note,
		vec![WidgetEdit::Text("**Eat** more beans".into())],
	);
	let protein = fixture.metric("food.protein");
	add(
		&mut fixture,
		WidgetKind::Goal,
		vec![
			WidgetEdit::Metric(0, protein.clone()),
			WidgetEdit::RuleEdit(Edit::Value("100".into())),
		],
	);
	add(
		&mut fixture,
		WidgetKind::Heatmap,
		vec![WidgetEdit::Metric(0, protein)],
	);
	fixture.settle(|page| page.views.len() == 3 && !page.reading);
	let html = fixture.show("kinds");
	assert_all(
		&html,
		&[
			"more beans",
			"At least 100 g a day",
			" days",
			"--chart-met",
			"--chart-shade-5",
		],
	);
}

#[test]
fn a_value_is_written_down_from_a_widget() {
	let mut fixture = Fixture::new();
	fixture.send(Act::Create(Template::Body));
	let weight = fixture.metric("body.weight");
	fixture.send(Act::StartLog(weight));
	fixture.send(Act::LogValue("heavy".into()));
	fixture.send(Act::SaveLog);
	assert!(fixture.html().contains("Enter a number"));
	fixture.send(Act::LogValue("80".into()));
	let html = fixture.show("log");
	assert_all(&html, &["Weight", "type=\"date\"", "Save"]);
	fixture.send(Act::SaveLog);
	fixture.settle(|page| page.notice.is_some() && !page.reading);
	assert_all(&fixture.html(), &["Written down"]);
}

#[test]
fn dashboards_are_switched_renamed_and_deleted() {
	let mut fixture = Fixture::new();
	fixture.send(Act::Create(Template::Body));
	fixture.send(Act::Create(Template::Habits));
	fixture.send(Act::ShowDashboards);
	let html = fixture.show("switcher");
	assert_all(&html, &["Body", "Habits", "Move down", "New dashboard…"]);
	fixture.send(Act::ShowMenu);
	let html = fixture.show("menu");
	assert_all(
		&html,
		&["Edit layout", "Rename…", "Undo “New dashboard”", "Delete…"],
	);
	fixture.send(Act::StartNaming);
	fixture.send(Act::NameTyped("Every day".into()));
	fixture.show("rename");
	fixture.send(Act::SaveName);
	assert!(fixture.html().contains("Every day"));
	fixture.send(Act::AskDelete);
	assert!(matches!(
		fixture.page(|page| page.over.clone()),
		Some(Over::Delete(_))
	));
	let html = fixture.show("delete");
	assert_all(&html, &["Delete “Every day”?", "on every device"]);
	fixture.send(Act::Delete);
	fixture.settle(|page| !page.reading);
	assert_all(&fixture.html(), &["Deleted “Every day”", "Body"]);
}

#[test]
fn every_ink_has_a_color() {
	let css = crate::style::preview_css();
	for kind in WidgetKind::ALL {
		for shape in kind.picture().shapes {
			let ink = match shape {
				shapes::Shape::Rect { ink, .. }
				| shapes::Shape::Frame { ink, .. }
				| shapes::Shape::Path { ink, .. }
				| shapes::Shape::Area { ink, .. }
				| shapes::Shape::Dot { ink, .. }
				| shapes::Shape::Text { ink, .. } => ink,
			};
			let paint = chart::paint(ink);
			let name = paint.trim_start_matches("var(").trim_end_matches(')');
			assert!(css.contains(&format!("{name}:")), "{name}");
		}
	}
}

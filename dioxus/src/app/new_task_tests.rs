//! A new task in the whole app, over a database and a Google that answers as
//! slowly as the test likes: it shows at once, in italics, wherever it belongs,
//! and turns regular in its place once Google has it.
use super::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use zenosyne_core::calendar::operations::{self, TaskSchedule};
use zenosyne_core::calendar::repository;

/// How long something that waits for nothing may take, on a busy machine.
const SOON: Duration = Duration::from_secs(10);

/// Google's calendar feed, which answers only while it is open.
#[derive(Clone)]
struct Feed(Arc<(Mutex<Answering>, Condvar)>);

struct Answering {
	open: bool,
	/// How often it has answered.
	answers: usize,
}

impl Feed {
	fn open() -> Self {
		let answering = Answering {
			open: true,
			answers: 0,
		};
		Self(Arc::new((Mutex::new(answering), Condvar::new())))
	}

	fn set(&self, open: bool) {
		self.0.0.lock().unwrap().open = open;
		self.0.1.notify_all();
	}

	fn answers(&self) -> usize {
		self.0.0.lock().unwrap().answers
	}

	/// What a sync does once Google answers, with nothing new there.
	fn fetch(&self, dates: &[NaiveDate]) -> Result<calendar::Snapshot, calendar_data::LoadError> {
		let answering = self.0.0.lock().unwrap();
		let mut answering = self
			.0
			.1
			.wait_while(answering, |answering| !answering.open)
			.unwrap();
		let path = zenosyne_core::task_db::path().unwrap();
		let snapshot = repository::read(&path, dates, 0)?.snapshot;
		let synced = calendar::Snapshot {
			fetched_at: zenosyne_core::clock::now(),
			..snapshot
		};
		calendar_data::record_sync(&path, &synced, dates);
		answering.answers += 1;
		Ok(repository::read(&path, dates, 0)?.snapshot)
	}
}

#[derive(Clone)]
struct Handles {
	feed: Feed,
	app: Rc<Cell<Option<(Session, Navigation)>>>,
}

fn whole_app(handles: Handles) -> Element {
	crate::back::provide();
	use_context_provider(|| handles);
	rsx! {
		polling::SessionProvider { Inner {} }
	}
}

#[component]
fn Inner() -> Element {
	let feed = use_context::<Handles>().feed;
	use_context_provider(|| calendar_data::Loader::asking(move |dates| feed.fetch(dates)));
	rsx! {
		navigation::NavigationProvider {
			authentication::AuthProvider {
				settings::SettingsProvider {
					sleep_controls::SleepProvider {
						Exposed {}
						polling::PollLocalChanges {}
						calendar_view::Workspace {}
					}
				}
			}
		}
	}
}

#[component]
fn Exposed() -> Element {
	let handles = use_context::<Handles>();
	let app = (use_context::<Session>(), use_context::<Navigation>());
	use_hook(|| handles.app.set(Some(app)));
	rsx! {}
}

/// The app on `page`, run for as long as a test looks at it.
struct App {
	dom: VirtualDom,
	handles: Handles,
	runtime: tokio::runtime::Runtime,
}

impl Drop for App {
	fn drop(&mut self) {
		// Or its worker would wait, and the runtime for it, forever.
		self.handles.feed.set(true);
	}
}

impl App {
	fn on(page: Page, prepare: impl FnOnce(Navigation)) -> Self {
		assert!(zenosyne_core::config::isolated());
		let handles = Handles {
			feed: Feed::open(),
			app: Rc::default(),
		};
		let runtime = tokio::runtime::Builder::new_multi_thread()
			.worker_threads(1)
			.enable_all()
			.build()
			.unwrap();
		let guard = runtime.enter();
		let mut dom = VirtualDom::new_with_props(whole_app, handles.clone());
		dom.rebuild_in_place();
		drop(guard);
		let mut app = Self {
			dom,
			handles,
			runtime,
		};
		let (mut session, navigation) = app.handles.app.get().unwrap();
		app.dom.in_runtime(|| {
			let mut shown = navigation.page;
			shown.set(page);
			prepare(navigation);
			// Syncs even if another test just has.
			session.revision += 1;
		});
		// Until what is shown has been synced, and there is nothing more to do
		// for a while: it would otherwise show the database for want of
		// anything else.
		let feed = app.handles.feed.clone();
		app.until(SOON, |_| feed.answers() > 0)
			.expect("the app syncs as it opens");
		app.settle();
		app
	}

	fn html(&self) -> String {
		dioxus_ssr::render(&self.dom)
	}

	/// Lets the app work for `time`, or until `done` says it is there.
	fn until(&mut self, time: Duration, done: impl Fn(&str) -> bool) -> Option<Duration> {
		let started = Instant::now();
		loop {
			if done(&self.html()) {
				return Some(started.elapsed());
			}
			let left = time.checked_sub(started.elapsed())?;
			let _guard = self.runtime.enter();
			self.runtime.block_on(async {
				let wait = left.min(Duration::from_millis(50));
				let _ = tokio::time::timeout(wait, self.dom.wait_for_work()).await;
			});
			self.dom.render_immediate(&mut dioxus::core::NoOpMutations);
		}
	}

	/// Lets the app work until it has looked the same for a while.
	fn settle(&mut self) {
		let started = Instant::now();
		let mut before = self.html();
		while self
			.until(Duration::from_millis(800), |html| html != before)
			.is_some()
		{
			assert!(started.elapsed() < SOON * 3, "the app never settles");
			before = self.html();
		}
	}

	/// Adds a task as the add sheet does, which then asks for a refresh.
	fn add(&mut self, title: &str, schedule: TaskSchedule) -> Event {
		let task = operations::create_task_with_schedule(
			&CalendarSettings::default(),
			title,
			"",
			None,
			schedule,
		)
		.unwrap();
		let (mut session, _) = self.handles.app.get().unwrap();
		self.dom.in_runtime(|| session.revision += 1);
		task
	}
}

fn today() -> NaiveDate {
	day::today(&CalendarSettings::default())
}

/// A day later than today that no other test uses, so that a view of it holds
/// only the tasks of the test looking at it.
fn own_day() -> NaiveDate {
	use std::sync::atomic::{AtomicI64, Ordering};
	static NEXT: AtomicI64 = AtomicI64::new(1);
	today() + chrono::Duration::days(NEXT.fetch_add(7, Ordering::Relaxed))
}

fn all_day(day: NaiveDate) -> TaskSchedule {
	TaskSchedule {
		due: Some(day),
		..Default::default()
	}
}

fn timed(day: NaiveDate) -> TaskSchedule {
	let start = calendar::at_clock(day, 10, 0);
	TaskSchedule {
		time: Some((start, start + chrono::Duration::hours(1))),
		..Default::default()
	}
}

/// How one entry looks on the page: as any other unless said otherwise.
#[derive(Debug, Default, PartialEq)]
struct Look {
	/// Locked and in italics while it is sent.
	sending: bool,
	/// In italics, because only this device has it.
	unsynced: bool,
	/// What a screen reader adds to its title.
	note: Option<String>,
}

/// A place a new task belongs, and how its entry is told from the rest of the
/// page: `entry` holds the title as it stands in the one element drawing it.
struct Place {
	name: &'static str,
	page: Page,
	day: NaiveDate,
	prepare: fn(Navigation),
	schedule: fn(NaiveDate) -> TaskSchedule,
	entry: &'static str,
}

impl Place {
	/// Where each entry called `title` is on the page.
	fn entries(&self, html: &str, title: &str) -> Vec<usize> {
		let entry = self.entry.replace("TITLE", title);
		html.match_indices(&entry).map(|(at, _)| at).collect()
	}

	/// How the one entry called `title` looks, or `None` if it isn't there.
	fn look(&self, html: &str, title: &str) -> Option<Look> {
		let entries = self.entries(html, title);
		assert!(entries.len() <= 1, "{}: {title} is there twice", self.name);
		let at = *entries.first()?;
		let mark = |name: &str| {
			let from = html[..at + self.entry.len()].rfind(name);
			from.is_some_and(|from| html[from + name.len()..].starts_with("true"))
		};
		let after = &html[at..];
		let end = after.find("data-sending=").unwrap_or(after.len());
		let note = after[..end]
			.split_once(r#"class="visually-hidden">, "#)
			.and_then(|(_, note)| note.split_once('<'))
			.map(|(note, _)| note.to_owned());
		Some(Look {
			sending: mark("data-sending="),
			unsynced: mark("data-unsynced="),
			note,
		})
	}

	fn open(&self) -> App {
		App::on(self.page, |navigation| {
			let (mut current, mut anchor) = (navigation.current_day, navigation.plan_anchor);
			current.set(self.day);
			anchor.set(self.day);
			(self.prepare)(navigation);
		})
	}

	/// The whole life of a new task here, with Google's calendar feed silent
	/// from before it is added until after it has been confirmed.
	fn shows_a_new_task_at_once(&self) {
		let titles = ["before", "new", "after"].map(|order| format!("{} {order}", self.name));
		let [before, new, after] = &titles;
		let held = operations::hold(new);
		let failing = format!("{} failing", self.name);
		let refused = operations::hold(&failing);
		let mut app = self.open();
		app.handles.feed.set(false);
		for title in &titles {
			app.add(title, (self.schedule)(self.day));
		}
		let all = |html: &str| {
			titles
				.iter()
				.all(|title| !self.entries(html, title).is_empty())
		};
		app.until(SOON, all)
			.unwrap_or_else(|| panic!("{}: not shown before Google answers", self.name));
		let sending = Look {
			sending: true,
			unsynced: false,
			note: Some("Being sent to Google".into()),
		};
		let regular = Look::default();
		assert_eq!(self.look(&app.html(), new), Some(sending), "{}", self.name);
		app.until(SOON, |html| {
			[before, after]
				.iter()
				.all(|title| self.look(html, title).as_ref() == Some(&regular))
		})
		.unwrap_or_else(|| panic!("{}: the others are not confirmed", self.name));

		// It stays so for as long as Google takes.
		let gone = |html: &str| self.look(html, new).as_ref() == Some(&regular);
		let early = app.until(Duration::from_millis(600), gone);
		assert_eq!(early, None, "{}: confirmed by nobody", self.name);
		let order = |html: &str| {
			let mut shown: Vec<_> = titles
				.iter()
				.flat_map(|title| {
					self.entries(html, title)
						.into_iter()
						.map(move |at| (at, title.clone()))
				})
				.collect();
			shown.sort();
			shown
				.into_iter()
				.map(|(_, title)| title)
				.collect::<Vec<_>>()
		};
		let placed = order(&app.html());
		assert_eq!(placed.len(), titles.len());

		// It turns regular in its place, and is never away or there twice.
		assert_eq!(held.answer(Ok(())), 1);
		app.until(SOON, |html| {
			assert_eq!(order(html), placed, "{}: it moved", self.name);
			gone(html)
		})
		.unwrap_or_else(|| panic!("{}: still in italics once confirmed", self.name));

		// One that can't be sent stays, still in italics.
		app.add(&failing, (self.schedule)(self.day));
		app.until(SOON, |html| !self.entries(html, &failing).is_empty())
			.unwrap();
		assert_eq!(refused.answer(Err("offline")), 1);
		let kept = Look {
			sending: false,
			unsynced: true,
			note: Some("Not on Google yet".into()),
		};
		app.until(SOON, |html| {
			assert!(!self.entries(html, &failing).is_empty(), "it vanished");
			self.look(html, &failing).as_ref() == Some(&kept)
		})
		.unwrap_or_else(|| panic!("{}: a failed write isn't shown", self.name));

		// Google's own answer, when it comes, changes nothing of that.
		let answers = app.handles.feed.answers();
		app.handles.feed.set(true);
		let feed = app.handles.feed.clone();
		app.until(SOON, |html| {
			assert_eq!(order(html), placed, "{}: it moved", self.name);
			feed.answers() > answers
		})
		.expect("the sync goes on");
		app.settle();
		assert_eq!(order(&app.html()), placed);
		assert_eq!(self.look(&app.html(), new), Some(regular));
		assert_eq!(self.look(&app.html(), &failing), Some(kept));
	}
}

fn task_tab(navigation: Navigation, tab: TaskTab) {
	let mut shown = navigation.task_tab;
	shown.set(tab);
}

fn plan_view(navigation: Navigation, view: PlanView) {
	let mut shown = navigation.plan_view;
	shown.set(view);
}

const IN_A_LIST: &str = r#"<div class="tasks-title">TITLE<"#;
const ALL_DAY: &str = r#"title="TITLE"><button class="event-check""#;
const ON_A_TIMELINE: &str = "title=\"TITLE\n10:00";

#[test]
fn a_new_task_is_in_the_inbox_at_once() {
	Place {
		name: "Inbox",
		page: Page::Tasks,
		day: today(),
		prepare: |navigation| task_tab(navigation, TaskTab::Inbox),
		schedule: |_| TaskSchedule::default(),
		entry: IN_A_LIST,
	}
	.shows_a_new_task_at_once();
}

#[test]
fn a_new_task_is_in_todays_list_at_once() {
	Place {
		name: "Today",
		page: Page::Tasks,
		day: today(),
		prepare: |navigation| task_tab(navigation, TaskTab::Today),
		schedule: all_day,
		entry: IN_A_LIST,
	}
	.shows_a_new_task_at_once();
}

#[test]
fn a_new_task_is_on_the_days_timeline_at_once() {
	Place {
		name: "Timeline",
		page: Page::Do,
		day: own_day(),
		prepare: |_| {},
		schedule: timed,
		entry: ON_A_TIMELINE,
	}
	.shows_a_new_task_at_once();
}

#[test]
fn a_new_task_is_in_the_days_all_day_lane_at_once() {
	Place {
		name: "Lane",
		page: Page::Do,
		day: own_day(),
		prepare: |_| {},
		schedule: all_day,
		entry: ALL_DAY,
	}
	.shows_a_new_task_at_once();
}

#[test]
fn a_new_task_is_on_the_planners_timeline_at_once() {
	Place {
		name: "Planner",
		page: Page::Plan,
		day: own_day(),
		prepare: |navigation| plan_view(navigation, PlanView::MultiDay),
		schedule: timed,
		entry: ON_A_TIMELINE,
	}
	.shows_a_new_task_at_once();
}

#[test]
fn a_new_task_is_in_the_planners_agenda_at_once() {
	Place {
		name: "Agenda",
		page: Page::Plan,
		day: own_day(),
		prepare: |navigation| plan_view(navigation, PlanView::Schedule),
		schedule: timed,
		entry: r#"<span class="schedule-title">TITLE<"#,
	}
	.shows_a_new_task_at_once();
}

/// A month has room for two items a day, and its days are what can be pressed.
#[test]
fn a_new_task_is_in_the_month_at_once() {
	use chrono::Datelike;
	let month = Place {
		name: "Month",
		page: Page::Plan,
		// In the middle, where no neighboring month shows it too.
		day: (today() + chrono::Duration::days(100))
			.with_day(15)
			.unwrap(),
		prepare: |navigation| plan_view(navigation, PlanView::Month),
		schedule: all_day,
		entry: ">TITLE</span>",
	};
	let title = "Month new";
	let held = operations::hold(title);
	let mut app = month.open();
	app.handles.feed.set(false);
	app.add(title, all_day(month.day));
	app.until(SOON, |html| month.look(html, title).is_some())
		.expect("shown before Google answers");
	assert!(month.look(&app.html(), title).unwrap().unsynced);
	assert_eq!(held.answer(Ok(())), 1);
	app.until(SOON, |html| !month.look(html, title).unwrap().unsynced)
		.expect("regular once confirmed");
}

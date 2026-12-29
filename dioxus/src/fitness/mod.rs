// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//! The Fitness Tracker (quick menu → Fitness Tracker): workouts outdoors, recorded
//! with the phone's GPS, and the steps of every day. The screens follow
//! FitoTrack's (see [`zenosyne_core::fitness`]), in this app's colors and type.
//!
//! - **Today**: a day's steps by the hour and its workouts.
//! - **Workouts**: workout history, most recent first.
//! - **Statistics**: any number of the workouts over time and by activity, and
//!   a week, month or year of steps against the goal.
//! - **Settings**: units, recording, announcements, maps, sensors and files.
//!
//! Over them open the screens for one workout, recording and editing, one on
//! top of the other ([`Screen`]). A recording goes on when they are closed:
//! it is the service's (see [`device`]), and the page only looks at it.

mod activities;
mod chart;
pub(crate) mod device;
mod edit;
mod files;
mod home;
mod map;
mod opened;
pub mod parts;
pub(crate) mod pictures;
mod record;
mod settings;
mod share;
mod statistics;
mod steps;
mod today;
mod upload;
mod workout;

use std::sync::Arc;
use std::time::Duration;

use crate::back::Back;
use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format::TimeFormat;
use zenosyne_core::config::Config;
use zenosyne_core::fitness::live::{self, Live};
use zenosyne_core::fitness::recorder::Phase;
use zenosyne_core::fitness::steps::StepDay;
use zenosyne_core::fitness::{
	Activities, Activity, DeviceSettings, IntervalSet, Settings, Store, Track, Units, Workout,
	service,
};
use zenosyne_core::motion::Cue;
use zenosyne_core::quick_menu::Page;
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::day_picker::DayPicker;
use crate::editor::worker;
use crate::food::widgets::{Icon, icon};
use crate::page_title;
pub(crate) use parts::moving;
pub(crate) use settings::StepCounting;

/// Counts the changes to workouts and steps in the database, whoever made
/// them, so that the page shows what another device recorded.
#[derive(Clone, Copy)]
pub(crate) struct Changes(pub Signal<u64>);

/// What to open the page on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Start {
	/// About to record.
	Record,
	/// The workout that is being recorded, if one is.
	Recording,
}

/// Set by whoever opens the page.
#[derive(Clone, Copy)]
pub(crate) struct Opening(pub Signal<Option<Start>>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
	Home,
	Workouts,
	Statistics,
	Settings,
}

impl Tab {
	const ALL: [Self; 4] = [Self::Home, Self::Workouts, Self::Statistics, Self::Settings];

	fn label(self) -> &'static str {
		match self {
			Self::Home => "Today",
			Self::Workouts => "Workouts",
			Self::Statistics => "Statistics",
			Self::Settings => "Settings",
		}
	}

	fn icon(self) -> TabIcon {
		match self {
			Self::Home => TabIcon::Sunrise,
			Self::Workouts => TabIcon::Workouts,
			Self::Statistics => TabIcon::Statistics,
			Self::Settings => TabIcon::Sliders,
		}
	}
}

/// What the statistics add up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Subject {
	Workouts,
	Steps,
}

/// A screen over the tabs.
#[derive(Clone, PartialEq, Debug)]
enum Screen {
	/// The workout being recorded, or about to be.
	Record,
	/// A saved workout, by its id. So are the next three.
	Workout(String),
	/// Its route and charts, over the whole screen.
	Route(String),
	/// Where it starts and ends.
	Cut(String),
	Share(String),
	/// A workout's details. One that is not saved yet is entered by hand.
	Edit(Box<Workout>),
	Activities,
	Activity(Box<Activity>),
	Intervals,
	IntervalSet(Box<IntervalSet>),
	Settings(settings::Page),
}

/// What just happened, at the bottom of the page for a moment.
#[derive(Clone, PartialEq, Debug)]
struct Notice {
	text: String,
	/// A deleted workout that Undo puts back.
	undo: Option<Arc<(Workout, Track)>>,
}

impl Notice {
	fn new(text: impl Into<String>) -> Self {
		Self {
			text: text.into(),
			undo: None,
		}
	}
}

/// Everything the tabs show, read in one go. Routes are read one at a time,
/// when somebody looks at them (see [`opened`]).
#[derive(Clone, Debug, PartialEq)]
struct Data {
	today: NaiveDate,
	/// Today's steps so far.
	now: StepDay,
	/// The day that Home shows.
	date: NaiveDate,
	/// The newest first.
	workouts: Vec<Workout>,
	activities: Activities,
	/// The activities' ids, the ones used lately first.
	recent: Vec<String>,
	intervals: Vec<IntervalSet>,
	/// The steps of `date`.
	steps: StepDay,
	steps_known: bool,
	has_steps: bool,
	weight_kg: Option<f64>,
}

impl Data {
	fn load(store: &Store, today: NaiveDate, date: NaiveDate) -> Result<Self, String> {
		let saved = store.steps(today, today)?.pop();
		let rows_today = saved.is_some();
		let mut now = saved.unwrap_or_else(|| StepDay::new(today));
		// The phone may have counted more than it has saved.
		if let Some(counted) = device::files().and_then(|files| service::steps_now(&files, today))
			&& counted.steps > now.steps
		{
			now = counted;
		}
		let (steps, steps_known) = if date == today {
			(now.clone(), rows_today || now.steps > 0)
		} else {
			let saved = store.steps(date, date)?.pop();
			let known = saved.is_some();
			(saved.unwrap_or_else(|| StepDay::new(date)), known)
		};
		Ok(Self {
			today,
			date,
			workouts: store.workouts()?,
			activities: store.activities()?,
			recent: store.recent_activities()?,
			intervals: store.interval_sets()?,
			has_steps: store.has_steps()? || now.steps > 0,
			now,
			steps,
			steps_known,
			weight_kg: store.weight(today)?,
		})
	}

	fn workout(&self, id: &str) -> Option<&Workout> {
		self.workouts.iter().find(|workout| workout.id == id)
	}
}

/// A change on its way to the database.
struct Change {
	result: tokio::task::JoinHandle<Result<Option<Notice>, String>>,
}

/// The page's state, shared with its parts.
#[derive(Clone, Copy)]
struct Tracker {
	config: Signal<Config>,
	store: CopyValue<Store>,
	data: Signal<Option<Data>>,
	tab: Signal<Tab>,
	/// The day picked in Today; today when none is.
	day: Signal<Option<NaiveDate>>,
	/// The screens over the tab, the one in view last.
	screens: Signal<Vec<Screen>>,
	/// Whether the ways to add a workout are open.
	choosing: Signal<bool>,
	/// What the next recording is to be.
	next: Signal<record::Next>,
	/// The recording, as it was a moment ago.
	live: Signal<Option<Live>>,
	/// The workout that was just saved and is still to be asked about.
	saved: Signal<Option<String>>,
	/// What was last chosen to see the statistics of, if anything.
	subject: Signal<Option<Subject>>,
	/// The activity they are about, or all of them.
	about: Signal<Option<String>>,
	notice: Signal<Option<Notice>>,
	error: Signal<Option<String>>,
	/// Bumped to read the database again.
	reload: Signal<u64>,
	changes: Coroutine<Change>,
}

impl Tracker {
	fn settings(self) -> Settings {
		self.config.read().fitness.clone()
	}

	fn device(self) -> DeviceSettings {
		self.config.read().fitness_device.clone()
	}

	fn units(self) -> Units {
		self.config.read().appearance.units()
	}

	fn time_format(self) -> TimeFormat {
		self.config.read().appearance.time_format
	}

	/// Changes the settings. The [`Publisher`] hands them to the phone.
	fn save(self, change: impl FnOnce(&mut Settings)) {
		self.configure(|config| change(&mut config.fitness));
	}

	fn save_device(self, change: impl FnOnce(&mut DeviceSettings)) {
		self.configure(|config| change(&mut config.fitness_device));
	}

	fn configure(mut self, change: impl FnOnce(&mut Config)) {
		self.error.set(configure(self.config, change).err());
	}

	/// The day it is, which starts when the calendar's does.
	fn today(self) -> NaiveDate {
		crate::day::today(&self.config.peek().calendar)
	}

	/// The day that Home shows.
	fn shown_day(self) -> NaiveDate {
		(self.day)().unwrap_or_else(|| self.today())
	}

	fn pick(mut self, date: NaiveDate) {
		self.day.set((date != self.today()).then_some(date));
	}

	/// Turns to a tab. Home is about today until another day is picked there.
	fn go(mut self, tab: Tab) {
		self.error.set(None);
		if tab == Tab::Home {
			self.day.set(None);
		}
		self.tab.set(tab);
	}

	fn tell(mut self, text: impl Into<String>) {
		self.notice.set(Some(Notice::new(text)));
	}

	fn fail(mut self, message: impl Into<String>) {
		self.error.set(Some(message.into()));
	}

	/// Writes to the database without holding up the page, then shows it as
	/// it is after that, with what `work` has to say about it.
	fn write(self, work: impl FnOnce(&Store) -> Result<Option<Notice>, String> + Send + 'static) {
		let store = self.store.read().clone();
		self.changes.send(Change {
			// Started here, so that it is made even if the page closes now.
			result: tokio::task::spawn_blocking(move || work(&store)),
		});
	}

	fn open(mut self, screen: Screen) {
		self.error.set(None);
		self.choosing.set(false);
		self.screens.write().push(screen);
	}

	fn back(mut self) {
		self.error.set(None);
		self.screens.write().pop();
	}

	/// Puts another screen in place of the one in view.
	fn replace(mut self, screen: Screen) {
		self.error.set(None);
		let mut screens = self.screens.write();
		screens.pop();
		screens.push(screen);
	}

	/// Closes every screen over the tab.
	fn done(mut self) {
		self.error.set(None);
		self.screens.write().clear();
	}

	fn activity(self, id: &str) -> Activity {
		self.data
			.read()
			.as_ref()
			.map(|data| data.activities.get(id).clone())
			.unwrap_or_default()
	}

	/// The recording that is under way, if one is.
	fn recording(self) -> Option<Live> {
		self.live
			.read()
			.clone()
			.filter(|live| live.state.phase.is_underway())
	}

	/// Deletes a workout and closes its screens. It can be undone for a
	/// moment, and one brown leaf floats away.
	fn delete(self, id: String) {
		crate::motion::cue(Cue::Undo);
		self.done();
		self.write(move |store| {
			let Some(workout) = store.workout(&id)? else {
				return Ok(None);
			};
			let track = store.track(&id)?;
			store.delete(&id)?;
			Ok(Some(Notice {
				text: "Deleted the workout".into(),
				undo: Some(Arc::new((workout, track))),
			}))
		});
	}

	/// Saves the workout that was stopped, then shows it.
	///
	/// The service saves it too, as the app may be closed. Whoever is first
	/// does, so what counts is that it is there afterwards.
	async fn keep(mut self, id: String) {
		let store = self.store.read().clone();
		let saved = worker({
			let id = id.clone();
			move || {
				service::save(&store)?;
				Ok(store.workout(&id)?.is_some())
			}
		})
		.await;
		device::poke();
		self.live.set(live::look());
		let was_open = self.screens.read().last() == Some(&Screen::Record);
		match saved {
			Ok(true) => {
				self.reload += 1;
				crate::motion::cue_on(Cue::Habit, ".fit-finish, .fit-banner");
				if was_open {
					if self.config.peek().fitness.ask_for_comment {
						self.saved.set(Some(id.clone()));
					}
					self.replace(Screen::Workout(id));
				} else {
					self.tell("Saved the workout");
				}
			}
			Ok(false) => {
				live::close();
				self.live.set(None);
				if was_open {
					self.back();
				}
				self.tell("Nothing was recorded, so nothing was saved");
			}
			// It stays in its journal, for the next try.
			Err(message) => self.fail(format!("Could not save the workout: {message}")),
		}
	}
}

/// Saves a change to the settings, then shows it.
fn configure(mut config: Signal<Config>, change: impl FnOnce(&mut Config)) -> Result<(), String> {
	let saved = zenosyne_core::config::update(|config| {
		change(config);
		config.clone()
	})
	.map_err(|error| format!("Could not save Cardio's settings: {error}"))?;
	config.set(saved);
	Ok(())
}

fn use_tracker(config: Signal<Config>, store: Store) -> Tracker {
	let store = use_hook(|| CopyValue::new(store));
	let data = use_signal(|| None);
	let tab = use_signal(|| Tab::Home);
	let day = use_signal(|| None);
	let screens = use_signal(Vec::new);
	let choosing = use_signal(|| false);
	let next = use_signal(record::Next::default);
	let live = use_signal(live::look);
	let saved = use_signal(|| None);
	let subject = use_signal(|| None);
	let about = use_signal(|| None);
	let mut notice = use_signal(|| None);
	let mut error = use_signal(|| None);
	let mut reload = use_signal(|| 0u64);
	let changes = use_coroutine(move |mut changes: UnboundedReceiver<Change>| async move {
		while let Ok(change) = changes.recv().await {
			let result = change
				.result
				.await
				.map_err(|error| format!("The save worker stopped: {error}"))
				.and_then(|result| result);
			match result {
				Ok(said) => {
					error.set(None);
					if said.is_some() {
						notice.set(said);
					}
				}
				Err(message) => error.set(Some(message)),
			}
			reload.with_mut(|count| *count += 1);
		}
	});
	use_context_provider(|| Tracker {
		config,
		store,
		data,
		tab,
		day,
		screens,
		choosing,
		next,
		live,
		saved,
		subject,
		about,
		notice,
		error,
		reload,
		changes,
	})
}

/// Reads the database when the page opens, when Home turns to another day and
/// after every change to it, whoever made it, and the steps the phone counted every so often.
fn use_loading(tracker: Tracker) {
	let mut data = tracker.data;
	let mut error = tracker.error;
	let shared = try_use_context::<Changes>();
	let mut beat = use_signal(|| 0u64);
	use_future(move || async move {
		loop {
			tokio::time::sleep(Duration::from_secs(20)).await;
			beat += 1;
		}
	});
	use_resource(move || {
		let _ = ((tracker.reload)(), beat());
		if let Some(Changes(changes)) = shared {
			let _ = changes();
		}
		let store = tracker.store.read().clone();
		// Rolls over at the calendar's day start while the page is open.
		let (today, date) = (tracker.today(), tracker.shown_day());
		async move {
			match worker(move || Data::load(&store, today, date)).await {
				Ok(loaded) => {
					if data.peek().as_ref() != Some(&loaded) {
						data.set(Some(loaded));
					}
				}
				Err(message) => error.set(Some(message)),
			}
		}
	});
}

/// Sends a leaf to the Life tree when today's steps reach the goal while the
/// page is open.
fn use_step_goal(tracker: Tracker) {
	let mut before = use_signal(|| None::<(NaiveDate, u32, bool)>);
	use_effect(move || {
		let goal = tracker.settings().step_goal;
		let Some((day, reached)) = tracker
			.data
			.read()
			.as_ref()
			.map(|data| (data.today, data.now.reaches(goal)))
		else {
			return;
		};
		// Neither a new day nor a lower goal is a step taken.
		let was = before.replace(Some((day, goal, reached)));
		if reached && was == Some((day, goal, false)) {
			crate::motion::cue_on(Cue::Habit, ".fit-steps[data-today='true']");
		}
	});
}

/// Reports when the page comes into view and leaves it.
const WATCH: &str = r#"
window.__fitnessWatch?.abort();
window.__fitnessWatch = new AbortController();
const report = () => dioxus.send(document.visibilityState === 'visible');
document.addEventListener('visibilitychange', report, { signal: window.__fitnessWatch.signal });
await new Promise(() => {});
"#;

/// Follows the recording, and shows the workout once it is over.
fn use_recording(tracker: Tracker) {
	let mut live = tracker.live;
	// Nothing is drawn while nobody can see it: a recording takes hours, most
	// of them with the phone in a pocket.
	let mut watched = use_signal(|| true);
	use_future(move || async move {
		let mut eval = document::eval(WATCH);
		while let Ok(seen) = eval.recv::<bool>().await {
			watched.set(seen);
		}
	});
	use_future(move || async move {
		// The workout that was under way when last looked at.
		let mut running: Option<String> = None;
		loop {
			let now = live::look();
			let ended = now
				.as_ref()
				.is_none_or(|now| now.state.phase == Phase::Stopped);
			if now
				.as_ref()
				.is_some_and(|now| now.state.phase.is_underway())
			{
				running = now.as_ref().map(|now| now.id.clone());
			}
			if (*watched.peek() || ended) && *live.peek() != now {
				live.set(now);
			}
			if ended && let Some(id) = running.take() {
				tracker.keep(id).await;
			}
			let pause = if *watched.peek() && live.peek().is_some() {
				Duration::from_millis(500)
			} else {
				Duration::from_secs(1)
			};
			tokio::time::sleep(pause).await;
		}
	});
}

/// Hands the settings to the phone when the app starts and whenever they
/// change, and takes up a recording that was cut short.
#[component]
pub(crate) fn Publisher(config: Signal<Config>) -> Element {
	let settings = use_memo(move || {
		config.with(|config| {
			(
				config.fitness.clone(),
				config.fitness_device.clone(),
				config.appearance.units(),
			)
		})
	});
	let mut first = use_signal(|| true);
	let changes = try_use_context::<Changes>();
	use_resource(move || {
		let _ = settings();
		if let Some(Changes(changes)) = changes {
			// A new weight counts too.
			let _ = changes();
		}
		let config = config.peek().clone();
		let starting = first.replace(false);
		async move {
			let done = tokio::task::spawn_blocking(move || {
				device::publish(&config, starting);
				if !starting {
					return;
				}
				if device::journal().is_some_and(|journal| live::was_cut_short(&journal)) {
					device::recover();
				}
				if let Ok(store) = Store::open() {
					device::export(&store);
				}
			});
			if let Err(error) = done.await {
				log::warn!("handing over the fitness settings stopped: {error}");
			}
		}
	});
	rsx! {}
}

#[component]
pub(crate) fn FitnessPage(config: Signal<Config>) -> Element {
	let store = use_hook(|| Store::open().map(CopyValue::new));
	match store {
		Ok(store) => rsx! { Pages { config, store } },
		Err(message) => rsx! {
			main { class: "food-page", aria_label: "Cardio",
				p { class: "error-text", role: "alert", "{message}" }
			}
		},
	}
}

#[component]
fn Pages(config: Signal<Config>, store: CopyValue<Store>) -> Element {
	let tracker = use_tracker(config, store.peek().clone());
	use_loading(tracker);
	use_recording(tracker);
	use_step_goal(tracker);
	map::use_tiles(config);
	let opening = try_use_context::<Opening>();
	use_effect(move || {
		if let Some(Opening(mut opening)) = opening
			&& let Some(start) = opening()
		{
			opening.set(None);
			tracker.done();
			let going = live::look().is_some();
			if going {
				tracker.open(Screen::Record);
			} else if start == Start::Record {
				record::choose(tracker, String::new());
			}
		}
	});
	rsx! { Shell {} }
}

/// The screen or tab in view, with the navigation and what lies over them.
#[component]
fn Shell() -> Element {
	let tracker = use_context::<Tracker>();
	let screen = tracker.screens.read().last().cloned();
	let depth = tracker.screens.read().len();
	let error = tracker.error;
	let message = error().map(|message| {
		rsx! {
			p { class: "error-text", role: "alert", "{message}" }
		}
	});
	rsx! {
		main { class: "food-page fit-page", aria_label: "Cardio",
			if let Some(screen) = screen {
				// Its own key, so that a screen starts at its top.
				div { class: "food-screen", key: "{depth}",
					{message}
					if tracker.data.read().is_some() {
						{over(screen)}
					} else if tracker.error.read().is_none() {
						p { class: "hint food-body", role: "status", "Loading…" }
					}
				}
			} else {
				Tabs { message }
				Navigation {}
			}
			NoticeBar {}
			if (tracker.choosing)() {
				home::Choose {}
			}
		}
	}
}

/// What a screen shows. Each may count on the data being there.
fn over(screen: Screen) -> Element {
	rsx! {
					match screen {
						Screen::Record => rsx! { record::Record {} },
						Screen::Workout(id) => rsx! { workout::Details { key: "{id}", id: id.clone() } },
						Screen::Route(id) => rsx! { workout::Route { key: "{id}", id: id.clone() } },
						Screen::Cut(id) => rsx! { edit::Cut { key: "{id}", id: id.clone() } },
						Screen::Share(id) => rsx! { share::Share { key: "{id}", id: id.clone() } },
						Screen::Edit(workout) => rsx! { edit::Edit { workout: *workout } },
						Screen::Activities => rsx! { activities::List {} },
						Screen::Activity(activity) => rsx! { activities::Edit { activity: *activity } },
						Screen::Intervals => rsx! { activities::Sets {} },
						Screen::IntervalSet(set) => rsx! { activities::SetEdit { set: *set } },
						Screen::Settings(page) => rsx! { settings::Screen { page } },
					}
	}
}

#[component]
fn Tabs(message: Option<Element>) -> Element {
	let tracker = use_context::<Tracker>();
	let tab = (tracker.tab)();
	let title = if tab == Tab::Home {
		Page::Fitness.day_title(tracker.shown_day(), tracker.today())
	} else {
		Page::Fitness.tab_title(tab.label())
	};
	rsx! {
		div { class: "food-body", key: "{tab.label()}",
			{page_title::view(Page::Fitness, title)}
			if tab == Tab::Home {
				DayPicker {
					day: tracker.shown_day(),
					today: tracker.today(),
					first_weekday: tracker.config.read().calendar.first_day_of_week,
					last: tracker.today(),
					on_pick: move |date| tracker.pick(date),
				}
			}
			{message}
			record::Banner {}
			if tracker.data.read().is_some() {
				match tab {
					Tab::Home => rsx! { home::Home {} },
					Tab::Workouts => rsx! { home::Workouts {} },
					Tab::Statistics => rsx! { statistics::Statistics {} },
					Tab::Settings => rsx! { settings::Settings {} },
				}
			} else if tracker.error.read().is_none() {
				p { class: "hint", role: "status", "Loading…" }
			}
		}
	}
}

/// The tabs along the bottom, with the button that adds between them. Each
/// picture moves when pressed.
#[component]
fn Navigation() -> Element {
	let tracker = use_context::<Tracker>();
	let tab = tracker.tab;
	let button = |item: Tab| {
		rsx! {
			button {
				key: "{item.label()}",
				class: "btn fit-nav-item",
				r#type: "button",
				aria_label: item.label(),
				aria_current: (tab() == item).then_some("page"),
				onclick: move |_| tracker.go(item),
				{parts::moving(item.icon(), 20)}
				span { "{item.label()}" }
			}
		}
	};
	rsx! {
		if tab() != Tab::Home {
			Back { undo: move |()| tracker.go(Tab::Home) }
		}
		nav { class: "fit-nav", aria_label: "Cardio",
			{Tab::ALL[..2].iter().map(|item| button(*item))}
			{home::add(tracker)}
			{Tab::ALL[2..].iter().map(|item| button(*item))}
		}
	}
}

/// The last change, with a way back for a deletion. It leaves on its own.
#[component]
fn NoticeBar() -> Element {
	let tracker = use_context::<Tracker>();
	let mut notice = tracker.notice;
	use_resource(move || {
		let shown = notice.read().is_some();
		async move {
			if shown {
				tokio::time::sleep(Duration::from_secs(5)).await;
				notice.set(None);
			}
		}
	});
	let Some(Notice { text, undo }) = notice() else {
		return rsx! {};
	};
	rsx! {
		div { class: "food-notice", role: "status",
			span { "{text}" }
			if let Some(undo) = undo {
				button {
					r#type: "button",
					onclick: move |_| {
						let undo = undo.clone();
						notice.set(None);
						tracker.write(move |store| store.put(&undo.0, Some(&undo.1)).map(|()| None));
					},
					"Undo"
				}
			}
		}
	}
}

/// The top of a screen: the way back, its title and what else it offers.
#[component]
fn ScreenHead(
	title: String,
	#[props(default)] actions: Option<Element>,
	/// Instead of only going back.
	#[props(default)]
	on_back: Option<EventHandler<()>>,
	/// Whether going back loses something that Back should ask about.
	#[props(default)]
	unsaved: bool,
) -> Element {
	let tracker = use_context::<Tracker>();
	let back = move || match on_back {
		Some(on_back) => on_back.call(()),
		None => tracker.back(),
	};
	rsx! {
		Back { undo: move |()| back(), unsaved }
		header { class: "food-head",
			button {
				class: "food-round",
				r#type: "button",
				title: "Back",
				aria_label: "Back",
				onclick: move |_| back(),
				{icon(Icon::Back, 22)}
			}
			h2 { "{title}" }
			{actions}
		}
	}
}

#[cfg(test)]
mod tests;

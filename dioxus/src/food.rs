// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The Food Tracker (quick menu → Food Tracker): what was eaten and drunk,
//! against the day's goals. What was burned comes from the Fitness Tracker. The screens follow OpenNutriTracker's (see
//! [`zenosyne_core::food`]), in this app's colors and type.
//!
//! - **Home**: what is left of today or another day, the macros, water and what
//!   was eaten.
//! - **Statistics**: energy, macros, water and weight over time.
//! - **Settings**: the goals, and what the page shows.
//!
//! The + between them fans out the ways to add food and water: by voice, with the
//! camera, a recipe or meal from before, typed in, or from a picture that was
//! taken before ([`Navigation`]). Over the
//! tabs open the screens for that, one on top of the other ([`Screen`]), and
//! small sheets ([`dialogs::Dialog`]).

mod add;
mod calculation;
mod detail;
mod dialogs;
mod energy;
mod fasting;
mod home;
mod manual;
mod nutrients;
mod picture;
mod recipes;
mod reviewing;
mod sharing;
#[cfg(test)]
mod tests;
mod trends;
pub(crate) mod widgets;
mod you;

use crate::back::Back;
use chrono::{Duration, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::ai_input::Capture;
use zenosyne_core::config::Config;
use zenosyne_core::food::diary::{Order, is_enough_water};
use zenosyne_core::food::methods::Body;
use zenosyne_core::food::search::{Match, Sources};
use zenosyne_core::food::{
	self, Day, Drink, Entry, Fast, Food, Goals, Recipe, Saved, Settings, Store, Unit, Weight,
};
use zenosyne_core::motion::Cue;
use zenosyne_core::plus_menu::{Bubbles, FoodBubble};
use zenosyne_core::quick_menu::Page;
use zenosyne_core::theme::tab_icons::TabIcon;
use zenosyne_core::units::Units;
use zenosyne_core::{footer, quick_menu};

use crate::ai_input::CaptureIcons;
use crate::editor::worker;
use crate::fan::{Circle, fan};
use crate::tracker_nav;
pub(crate) use detail::open_page;
use dialogs::Dialog;
use widgets::{Icon, icon};

/// Counts the changes to food in the database, whoever made them, so that
/// the page shows what another device recorded.
#[derive(Clone, Copy)]
pub(crate) struct Changes(pub Signal<u64>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
	Home,
	Statistics,
	Settings,
}

impl Tab {
	const ALL: [Self; 3] = [Self::Home, Self::Statistics, Self::Settings];

	fn label(self) -> &'static str {
		match self {
			Self::Home => "Today",
			Self::Statistics => "Statistics",
			Self::Settings => "Settings",
		}
	}

	fn icon(self) -> TabIcon {
		match self {
			Self::Home => TabIcon::Sunrise,
			Self::Statistics => TabIcon::Statistics,
			Self::Settings => TabIcon::Sliders,
		}
	}
}

/// A screen over the tabs.
#[derive(Clone, PartialEq, Debug)]
enum Screen {
	/// Searching for a food, or for an ingredient.
	Add,
	/// Food and drinks in words, spoken or typed.
	Describe,
	/// Whatever is in front of the camera.
	Picture,
	/// A picture that was taken before.
	Upload,
	/// The nutrition facts of a product that has none yet, by the camera or from a
	/// picture that was taken before.
	Facts {
		food: Box<Food>,
		upload: bool,
	},
	/// Food or water typed in by hand.
	Manual,
	/// What was read from words or a photo, before it is saved.
	Review,
	/// A food, to choose how much of it.
	Detail(Box<Food>),
	/// One of the person's own foods, new or saved.
	Edit(Box<Food>),
	Recipes,
	/// The recipes and the meals from before, to have one again.
	Again,
	RecipeEdit,
	Fasting,
	/// The questions the goals come from.
	Setup,
	/// The daily goal: everything it comes from, and the ways to work it out.
	Calculation,
	/// What the + between the tabs fans out.
	PlusMenu,
}

/// What just happened, at the bottom of the page for a moment.
#[derive(Clone, PartialEq, Debug)]
struct Notice {
	text: String,
	/// Entries that Undo puts back.
	undo: Vec<Entry>,
	/// The drink that Undo takes out again.
	drink: Option<String>,
}

impl Notice {
	fn new(text: String) -> Self {
		Self {
			text,
			undo: Vec::new(),
			drink: None,
		}
	}
}

/// Everything the tabs show, read in one go.
#[derive(Clone, Debug, PartialEq)]
struct Data {
	today: NaiveDate,
	goals: Option<Goals>,
	now: Day,
	/// The day that Home shows.
	date: NaiveDate,
	day: Day,
	/// The seven days up to `date`.
	week: Vec<Day>,
	weights: Vec<Weight>,
	/// What the energy of today and of `date` is worked out from.
	body: Option<Body>,
	then: Option<Body>,
	fast: Option<Fast>,
	fasts: Vec<Fast>,
	library: Vec<Saved>,
	recent: Vec<Entry>,
}

impl Data {
	fn load(
		store: &Store,
		settings: &Settings,
		today: NaiveDate,
		date: NaiveDate,
	) -> Result<Self, String> {
		let weights = store.weights()?;
		let goals = store.goals(settings, today)?;
		let week: Vec<Day> = store
			.days(date - Duration::days(6), date, goals)?
			.into_iter()
			.map(|(_, day)| day)
			.collect();
		let day = week.last().cloned().unwrap_or_default();
		let now = if date == today {
			day.clone()
		} else {
			store.day(today, goals)?
		};
		let body = store.body(today)?;
		Ok(Self {
			then: if date == today {
				body
			} else {
				store.body(date)?
			},
			body,
			today,
			goals,
			now,
			date,
			day,
			week,
			weights,
			fast: store.running_fast()?,
			fasts: store.past_fasts(10)?,
			library: store.library()?,
			recent: store.recent()?,
		})
	}

	fn weight_kg(&self) -> Option<f64> {
		food::store::latest_weight(&self.weights)
	}

	/// The last weight measured by the end of `date`.
	fn weight_on(&self, date: NaiveDate) -> Option<f64> {
		let until = self.weights.partition_point(|weight| weight.date <= date);
		food::store::latest_weight(&self.weights[..until])
	}

	/// Whether this food is among the saved ones.
	fn is_saved(&self, food: &Food) -> bool {
		self.library.iter().any(|saved| saved.id() == food.code)
	}
}

/// A change on its way to the database.
struct Change {
	result: tokio::task::JoinHandle<Result<(), String>>,
	notice: Option<Notice>,
}

/// The page's state, shared with its parts.
#[derive(Clone, Copy)]
struct Tracker {
	config: Signal<Config>,
	store: CopyValue<Store>,
	sources: CopyValue<Sources>,
	data: Signal<Option<Data>>,
	tab: Signal<Tab>,
	/// The screens over the tab, the one in view last.
	screens: Signal<Vec<Screen>>,
	dialog: Signal<Option<Dialog>>,
	/// The day a chosen food goes to.
	target: Signal<NaiveDate>,
	/// The day that Home shows.
	day: Signal<NaiveDate>,
	/// The recipe being written.
	recipe: Signal<Recipe>,
	matches: Signal<Vec<Match>>,
	/// What is typed in by hand.
	draft: manual::Draft,
	/// Whether the screen that opens next begins with the microphone, or by
	/// choosing a picture.
	captures: Signal<bool>,
	/// The last picture of nutrition facts, which can be shared.
	taken: Signal<Option<sharing::Taken>>,
	/// What the search field holds, kept while a result is open.
	query: Signal<String>,
	notice: Signal<Option<Notice>>,
	error: Signal<Option<String>>,
	/// How the foods of a day are ordered.
	order: Signal<Order>,
	/// Bumped to read the database again.
	reload: Signal<u64>,
	changes: Coroutine<Change>,
}

impl Tracker {
	fn settings(self) -> Settings {
		self.config.read().food.clone()
	}

	fn units(self) -> Units {
		self.config.read().appearance.units()
	}

	/// Changes the settings, and with them today's goals.
	fn save(mut self, change: impl FnOnce(&mut Settings)) {
		match zenosyne_core::config::update(|config| {
			change(&mut config.food);
			config.clone()
		}) {
			Ok(saved) => {
				let settings = saved.food.clone();
				self.config.set(saved);
				self.error.set(None);
				let today = self.today();
				self.write(None, move |store| store.refresh_goals(&settings, today));
			}
			Err(error) => self.error.set(Some(format!(
				"Could not save the Food Tracker's settings: {error}"
			))),
		}
	}

	/// The day it is, which starts when the calendar's does.
	fn today(self) -> NaiveDate {
		crate::day::today(&self.config.peek().calendar)
	}

	/// The date and time to record something at: now, on `date`.
	fn at(self, date: NaiveDate) -> (NaiveDate, chrono::NaiveTime) {
		(date, food::store::now().1)
	}

	/// Writes to the database without holding up the page, then shows it as
	/// it is after that.
	fn write(
		self,
		notice: Option<Notice>,
		work: impl FnOnce(&Store) -> Result<(), String> + Send + 'static,
	) {
		let store = self.store.read().clone();
		self.changes.send(Change {
			// Started here, so that it is made even if the page closes now.
			result: tokio::task::spawn_blocking(move || work(&store)),
			notice,
		});
	}

	fn open(mut self, screen: Screen) {
		self.error.set(None);
		self.dialog.set(None);
		self.screens.write().push(screen);
	}

	fn back(mut self) {
		self.error.set(None);
		self.screens.write().pop();
	}

	/// Closes every screen over the tab.
	fn done(mut self) {
		self.error.set(None);
		self.screens.write().clear();
	}

	/// Turns to a tab. Home is about today until another day is picked there.
	fn go(mut self, tab: Tab) {
		self.error.set(None);
		if tab == Tab::Home {
			self.day.set(self.today());
		}
		self.tab.set(tab);
	}

	/// Opens what was read. Words, a chosen picture and one of nutrition facts make
	/// way for it. The camera
	/// stays under it, to scan another.
	fn show(self, screen: Screen) {
		if matches!(
			self.screens.peek().last(),
			Some(Screen::Describe | Screen::Upload | Screen::Facts { .. })
		) {
			self.back();
		}
		self.open(screen);
	}

	/// Shows a food that was just saved in place of its form. `before` is the
	/// barcode the form began with.
	fn edited(mut self, before: &str, food: Food) {
		// The picture its values came from goes along when that is corrected.
		if let Some(taken) = self.taken.write().as_mut()
			&& taken.code == before
		{
			taken.code.clone_from(&food.code);
		}
		self.back();
		// A product without values makes way for the food they were added to.
		let is_same = |screen: &Screen| matches!(screen, Screen::Detail(old) if old.code == before);
		if !before.is_empty() && self.screens.peek().last().is_some_and(is_same) {
			self.back();
		}
		self.open(Screen::Detail(Box::new(food)));
	}

	/// Opens a screen that begins with the microphone or by choosing a picture.
	fn capture(mut self, screen: Screen) {
		self.captures.set(true);
		self.open(screen);
	}

	/// Opens a screen to add something to the day in view.
	fn start(mut self, screen: Screen) {
		self.target.set(self.shown_day());
		self.query.set(String::new());
		self.draft.begin("");
		self.captures
			.set(matches!(screen, Screen::Describe | Screen::Upload));
		self.open(screen);
	}

	/// Whether the screen that just opened should begin right away. Only the first time: not when it is come back to.
	fn captures_now(mut self) -> bool {
		self.captures.replace(false)
	}

	/// Whether water is a drink here, and not a food like any other.
	fn adds_water(self) -> bool {
		!self.settings().hide_water && !self.writes_recipe()
	}

	/// The day the tab in view shows.
	fn shown_day(self) -> NaiveDate {
		match *self.tab.peek() {
			Tab::Home => *self.day.peek(),
			Tab::Statistics | Tab::Settings => self.today(),
		}
	}

	/// Records what was eaten and drunk. A leaf flies to the Life tree when
	/// that reaches today's water goal.
	fn log(self, entries: Vec<Entry>, drinks: Vec<Drink>, text: String) {
		self.record(entries, drinks, Notice::new(text));
	}

	/// Adds a glass of water to a day with one press, which can be undone for
	/// a moment.
	fn drink_glass(self, date: NaiveDate) {
		let (date, time) = self.at(date);
		let drink = Drink {
			id: food::new_id(),
			date,
			time,
			ml: food::water::GLASS_ML,
		};
		let notice = Notice {
			drink: Some(drink.id.clone()),
			..Notice::new("Added a glass of water".into())
		};
		self.record(Vec::new(), vec![drink], notice);
	}

	fn record(self, entries: Vec<Entry>, drinks: Vec<Drink>, notice: Notice) {
		let goals = self.data.peek().as_ref().and_then(|data| data.goals);
		crate::motion::cue(if self.reaches_water_goal(&drinks) {
			Cue::Habit
		} else {
			Cue::Add
		});
		self.write(Some(notice), move |store| {
			store.put_log(&entries, &drinks, goals)
		});
	}

	/// Whether these drinks are what was missing from today's goal.
	fn reaches_water_goal(self, drinks: &[Drink]) -> bool {
		let settings = self.config.peek().food.clone();
		let data = self.data.peek();
		let Some(data) = data.as_ref().filter(|_| !settings.hide_water) else {
			return false;
		};
		let before = data.now.water_ml();
		let more: f64 = drinks
			.iter()
			.filter(|drink| drink.date == data.today)
			.map(|drink| drink.ml)
			.sum();
		let goal = settings.water_goal();
		!is_enough_water(before, goal) && is_enough_water(before + more, goal)
	}

	/// Whether a chosen food goes into the recipe being written, which is
	/// under the screen in view, instead of Home.
	fn writes_recipe(self) -> bool {
		self.screens.read().contains(&Screen::RecipeEdit)
	}

	/// Puts a food where it was wanted: on the day, or in the recipe.
	fn take(mut self, food: Food, amount: f64, unit: Unit) {
		let date = *self.target.peek();
		if self.writes_recipe() {
			self.recipe
				.write()
				.ingredients
				.push(food::Ingredient::new(food, amount, unit));
			let mut screens = self.screens.write();
			while screens
				.last()
				.is_some_and(|screen| *screen != Screen::RecipeEdit)
			{
				screens.pop();
			}
			return;
		}
		let text = format!("Added {}", food.name);
		let entry = Entry::new(self.at(date), food, amount, unit);
		self.log(vec![entry], Vec::new(), text);
	}

	/// Deletes entries, which can be undone for a moment. One brown leaf floats
	/// away.
	fn delete_entries(self, entries: Vec<Entry>) {
		crate::motion::cue(Cue::Undo);
		let text = match entries.as_slice() {
			[entry] => format!("Deleted {}", entry.food.name),
			entries => format!("Deleted {} items", entries.len()),
		};
		let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
		self.write(
			Some(Notice {
				undo: entries,
				..Notice::new(text)
			}),
			move |store| store.delete_entries(&ids),
		);
	}

	/// Eats something again, now.
	fn repeat(self, entry: &Entry) {
		let text = format!("Copied {} to today", entry.food.name);
		self.log(vec![entry.again(self.at(self.today()))], Vec::new(), text);
	}

	/// Eats a whole day again today, each food at the time it had.
	fn repeat_day(self, entries: &[Entry]) {
		let today = self.today();
		let copies: Vec<Entry> = entries
			.iter()
			.map(|entry| entry.again((today, entry.time)))
			.collect();
		let text = match copies.as_slice() {
			[copy] => format!("Copied {} to today", copy.food.name),
			copies => format!("Copied {} items to today", copies.len()),
		};
		self.log(copies, Vec::new(), text);
	}
}

fn use_tracker(config: Signal<Config>, store: Store, sources: Sources) -> Tracker {
	let today = crate::day::today(&config.peek().calendar);
	let store = use_hook(|| CopyValue::new(store));
	let sources = use_hook(|| CopyValue::new(sources));
	let data = use_signal(|| None);
	let tab = use_signal(|| Tab::Home);
	let screens = use_signal(Vec::new);
	let dialog = use_signal(|| None);
	let day = use_signal(|| today);
	let target = use_signal(|| today);
	let recipe = use_signal(Recipe::default);
	let matches = use_signal(Vec::new);
	let draft = manual::use_draft();
	let captures = use_signal(|| false);
	let taken = use_signal(|| None);
	let query = use_signal(String::new);
	let order = use_signal(Order::default);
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
				Ok(()) => {
					error.set(None);
					if change.notice.is_some() {
						notice.set(change.notice);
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
		sources,
		data,
		tab,
		screens,
		dialog,
		target,
		day,
		recipe,
		matches,
		draft,
		captures,
		taken,
		query,
		notice,
		error,
		order,
		reload,
		changes,
	})
}

/// Reads the database when the page opens, when Home turns to another
/// day, and after every change to food, whoever made it.
fn use_loading(tracker: Tracker) {
	let mut data = tracker.data;
	let mut error = tracker.error;
	let shared = try_use_context::<Changes>();
	let settings = use_memo(move || tracker.config.read().food.clone());
	// Rolls over at the calendar's day start while the page is open.
	let mut today = use_signal(|| tracker.today());
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(30)).await;
			let now = tracker.today();
			if now != *today.peek() {
				let mut day = tracker.day;
				if *day.peek() == *today.peek() {
					day.set(now);
				}
				today.set(now);
			}
		}
	});
	use_resource(move || {
		let _ = (tracker.reload)();
		if let Some(Changes(changes)) = shared {
			let _ = changes();
		}
		let store = tracker.store.read().clone();
		let (settings, today, date) = (settings(), today(), (tracker.day)());
		async move {
			match worker(move || Data::load(&store, &settings, today, date)).await {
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

#[component]
pub(crate) fn FoodPage(config: Signal<Config>) -> Element {
	let store = use_hook(|| Store::open().map(CopyValue::new));
	match store {
		Ok(store) => rsx! { Pages { config, store } },
		Err(message) => rsx! {
			main { class: "food-page", aria_label: "Food Tracker",
				p { class: "error-text", role: "alert", "{message}" }
			}
		},
	}
}

#[component]
fn Pages(config: Signal<Config>, store: CopyValue<Store>) -> Element {
	let tracker = use_tracker(config, store.peek().clone(), Sources::default());
	use_loading(tracker);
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
		main { class: "food-page", aria_label: "Food Tracker",
			if let Some(screen) = screen {
				// Its own key, so that a screen starts at its top.
				div { class: "food-screen", key: "{depth}",
					{message}
					match screen {
						Screen::Add => rsx! { add::Add {} },
						Screen::Describe => rsx! { reviewing::Describe {} },
						Screen::Picture => rsx! { picture::Picture {} },
						Screen::Upload => rsx! { picture::Upload {} },
						Screen::Facts { food, upload } => rsx! { picture::Facts { food: *food, upload } },
						Screen::Manual => rsx! { manual::Manual {} },
						Screen::Review => rsx! { reviewing::Review {} },
						Screen::Detail(food) => rsx! { detail::Detail { food: *food } },
						Screen::Edit(food) => rsx! { detail::Edit { food: *food } },
						Screen::Recipes => rsx! { recipes::Recipes {} },
						Screen::Again => rsx! { recipes::Again {} },
						Screen::RecipeEdit => rsx! { recipes::RecipeEdit {} },
						Screen::Fasting => rsx! { fasting::Fasting {} },
						Screen::Setup => rsx! { you::Setup {} },
						Screen::Calculation => rsx! { calculation::Calculation {} },
						Screen::PlusMenu => rsx! { you::PlusMenu {} },
					}
				}
			} else {
				Tabs { message }
				Navigation {}
			}
			NoticeBar {}
			dialogs::Dialogs {}
		}
	}
}

#[component]
fn Tabs(message: Option<Element>) -> Element {
	let tracker = use_context::<Tracker>();
	let tab = (tracker.tab)();
	let title = if tab == Tab::Home {
		Page::Food.day_title((tracker.day)(), tracker.today())
	} else {
		Page::Food.tab_title(tab.label())
	};
	rsx! {
		div { class: "food-body", key: "{tab.label()}",
			{crate::page_title::view(Page::Food, title)}
			if tab == Tab::Home {
				home::Days {}
			}
			{message}
			if tracker.data.read().is_some() {
				match tab {
					Tab::Home => rsx! { home::Home {} },
					Tab::Statistics => rsx! { trends::Trends {} },
					Tab::Settings => rsx! { you::You {} },
				}
			} else if tracker.error.read().is_none() {
				p { class: "hint", role: "status", "Loading…" }
			}
		}
	}
}

/// The picture of what the + can do. The ways to add that the calendar's quick menu
/// has too look as they do there.
fn bubble_picture(bubble: FoodBubble) -> Element {
	match bubble {
		FoodBubble::Voice => Capture::Voice.colored_icon(),
		FoodBubble::Picture => Capture::Picture.colored_icon(),
		FoodBubble::Recipe => crate::more_menu::moving_icon(
			"capture-icon",
			"recipe",
			footer::recipe(false),
			Some(zenosyne_core::motion::icon::Icon::Recipe),
		),
		FoodBubble::Manual => Capture::Manual.colored_icon(),
		FoodBubble::Upload => Capture::Upload.colored_icon(),
		FoodBubble::Search => icon(Icon::Search, 26),
		FoodBubble::Water => icon(Icon::Drop, 26),
		FoodBubble::NewFood => icon(Icon::Dinner, 26),
		FoodBubble::Recipes => icon(Icon::Recipe, 26),
		FoodBubble::Fasting => icon(Icon::Timer, 26),
	}
}

/// Whether the + can do this. Hidden water is nowhere.
fn has_bubble(settings: &Settings, bubble: FoodBubble) -> bool {
	bubble != FoodBubble::Water || !settings.hide_water
}

/// What the + fans out.
fn bubbles(settings: &Settings) -> Bubbles<FoodBubble> {
	let has = |bubble: &FoodBubble| has_bubble(settings, *bubble);
	settings.plus_menu.only(has)
}

fn pick(tracker: Tracker, bubble: FoodBubble) {
	match bubble {
		FoodBubble::Voice => tracker.start(Screen::Describe),
		FoodBubble::Picture => tracker.start(Screen::Picture),
		FoodBubble::Recipe => tracker.start(Screen::Again),
		FoodBubble::Manual => tracker.start(Screen::Manual),
		FoodBubble::Upload => tracker.start(Screen::Upload),
		FoodBubble::Search => tracker.start(Screen::Add),
		FoodBubble::Water => tracker.drink_glass(tracker.shown_day()),
		FoodBubble::NewFood => tracker.start(Screen::Edit(Box::default())),
		FoodBubble::Recipes => tracker.start(Screen::Recipes),
		FoodBubble::Fasting => tracker.open(Screen::Fasting),
	}
}

/// The tabs along the bottom, with the button that adds between them.
#[component]
fn Navigation() -> Element {
	let tracker = use_context::<Tracker>();
	let tab = tracker.tab;
	let tabs = Tab::ALL.map(|tab| tracker_nav::Tab {
		page: tab,
		label: tab.label(),
		icon: tab.icon(),
	});
	let bubbles = bubbles(&tracker.settings());
	let counts: Vec<usize> = bubbles.rungs().iter().map(Vec::len).collect();
	let circles = bubbles.places().map(|(_, bubble)| {
		let (bubble, picture) = (*bubble, bubble_picture(*bubble));
		let on_pick = move || pick(tracker, bubble);
		Circle::new(bubble.name(), bubble.label(), picture, on_pick)
	});
	let add = fan(
		"food-add",
		"Add food or water",
		tracker_nav::FAN,
		std::time::Duration::ZERO,
		&quick_menu::fan(&counts),
		circles.collect(),
		icon(Icon::Plus, tracker_nav::PLUS),
	);
	rsx! {
		if tab() != Tab::Home {
			Back { undo: move |()| tracker.go(Tab::Home) }
		}
		{tracker_nav::view("Food Tracker", tabs, tab(), Some(add), move |tab| tracker.go(tab))}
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
				tokio::time::sleep(std::time::Duration::from_secs(5)).await;
				notice.set(None);
			}
		}
	});
	let Some(Notice { text, undo, drink }) = notice() else {
		return rsx! {};
	};
	rsx! {
		div { class: "food-notice", role: "status",
			span { "{text}" }
			if !undo.is_empty() || drink.is_some() {
				button {
					r#type: "button",
					onclick: move |_| {
						let entries = undo.clone();
						let drinks: Vec<String> = drink.clone().into_iter().collect();
						notice.set(None);
						if !drinks.is_empty() {
							crate::motion::cue(Cue::Undo);
						}
						tracker.write(None, move |store| {
							store.delete_drinks(&drinks)?;
							store.put_entries(&entries, None)
						});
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
	/// Whether going back loses something that Back should ask about.
	#[props(default)]
	unsaved: bool,
) -> Element {
	let tracker = use_context::<Tracker>();
	rsx! {
		Back { undo: move |()| tracker.back(), unsaved }
		header { class: "food-head",
			button {
				class: "food-round",
				r#type: "button",
				title: "Back",
				aria_label: "Back",
				onclick: move |_| tracker.back(),
				{icon(Icon::Back, 22)}
			}
			h2 { "{title}" }
			{actions}
		}
	}
}

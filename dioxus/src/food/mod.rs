// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//! The Food Tracker (More → Food Tracker): what was eaten, drunk and burned,
//! against the day's goals. The screens follow OpenNutriTracker's (see
//! [`zenosyne_core::food`]), in this app's colors and type.
//!
//! - **Home**: what is left of today or another day, the macros, activity and the meals.
//! - **Diary**: any day, by the month, with its nutrients.
//! - **Statistics**: energy, macros, water and weight over time.
//! - **Settings**: the profile the goals come from, recipes and preferences.
//!
//! Over them open the screens that add something, one on top of the other
//! ([`Screen`]), and small sheets ([`dialogs::Dialog`]).

mod activity;
mod add;
mod detail;
mod dialogs;
mod diary;
mod fasting;
mod home;
mod recipes;
mod reviewing;
#[cfg(test)]
mod tests;
mod today;
mod trends;
pub(crate) mod widgets;
mod you;

use chrono::{Datelike, Duration, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::food::diary::{Order, Rating};
use zenosyne_core::food::search::{Match, Sources};
use zenosyne_core::food::{
	self, Day, Entry, Fast, Food, Goals, Meal, Recipe, Saved, Settings, Store, Unit, Weight,
};
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::day_picker::DayPicker;
use crate::editor::worker;
use crate::fitness::moving;
use dialogs::Dialog;
pub(crate) use today::DayFood;
use widgets::{Icon, icon};

/// Counts the changes to food in the database, whoever made them, so that
/// the page shows what another device recorded.
#[derive(Clone, Copy)]
pub(crate) struct Changes(pub Signal<u64>);

/// The day to open the diary on, set by whoever opens the page.
#[derive(Clone, Copy)]
pub(crate) struct Opening(pub Signal<Option<NaiveDate>>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
	Home,
	Diary,
	Statistics,
	Settings,
}

impl Tab {
	const ALL: [Self; 4] = [Self::Home, Self::Diary, Self::Statistics, Self::Settings];

	fn label(self) -> &'static str {
		match self {
			Self::Home => "Home",
			Self::Diary => "Diary",
			Self::Statistics => "Statistics",
			Self::Settings => "Settings",
		}
	}

	fn picture(self) -> Element {
		match self {
			// The ones other pages have too move when they are pressed.
			Self::Home => moving(TabIcon::Home, 24),
			Self::Diary => icon(Icon::Diary, 24),
			Self::Statistics => moving(TabIcon::Statistics, 24),
			Self::Settings => moving(TabIcon::Sliders, 24),
		}
	}
}

/// A screen over the tabs.
#[derive(Clone, PartialEq, Debug)]
enum Screen {
	/// Search, and the other ways to add food.
	Add,
	/// Foods listed in words.
	Describe,
	/// What was read from words or a photo, before it is saved.
	Review,
	/// A food, to choose how much of it.
	Detail(Box<Food>),
	/// One of the person's own foods, new or saved.
	Edit(Box<Food>),
	Recipes,
	RecipeEdit,
	Activities,
	Fasting,
	/// The questions the goals come from.
	Setup,
}

/// Where a chosen food goes.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Target {
	date: NaiveDate,
	meal: Meal,
}

/// What just happened, at the bottom of the page for a moment.
#[derive(Clone, PartialEq, Debug)]
struct Notice {
	text: String,
	/// Entries that Undo puts back.
	undo: Vec<Entry>,
}

/// Everything the tabs show, read in one go.
#[derive(Clone, Debug, PartialEq)]
struct Data {
	today: NaiveDate,
	goals: Option<Goals>,
	now: Day,
	/// The day that Home and the diary show.
	date: NaiveDate,
	day: Day,
	/// The seven days up to `date`.
	week: Vec<Day>,
	/// How the days of its month went.
	ratings: Vec<(NaiveDate, Rating)>,
	weights: Vec<Weight>,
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
		let goals = food::store::goals(settings, &weights, today);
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
		let first = date.with_day(1).unwrap_or(date);
		let ratings = store
			.summaries(
				first,
				first + chrono::Months::new(1) - Duration::days(1),
				goals,
			)?
			.into_iter()
			.filter_map(|day| day.rating().map(|rating| (day.date, rating)))
			.collect();
		Ok(Self {
			today,
			goals,
			now,
			date,
			day,
			week,
			ratings,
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
	target: Signal<Target>,
	/// The day that Home and the diary show.
	day: Signal<NaiveDate>,
	/// The recipe being written.
	recipe: Signal<Recipe>,
	matches: Signal<Vec<Match>>,
	/// What the search field holds, kept while a result is open.
	query: Signal<String>,
	notice: Signal<Option<Notice>>,
	error: Signal<Option<String>>,
	/// How the foods of a meal are ordered.
	order: Signal<Order>,
	/// Bumped to read the database again.
	reload: Signal<u64>,
	changes: Coroutine<Change>,
}

impl Tracker {
	fn settings(self) -> Settings {
		self.config.read().food.clone()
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
				self.write(None, move |store| {
					match food::store::goals(&settings, &store.weights()?, today) {
						Some(goals) => store.set_goals(today, goals),
						None => Ok(()),
					}
				});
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

	/// Opens the ways to add food to a meal.
	fn add_to(mut self, date: NaiveDate, meal: Meal) {
		self.target.set(Target { date, meal });
		self.query.set(String::new());
		self.open(Screen::Add);
	}

	/// The meal it is time for.
	fn meal_now(self) -> Meal {
		Meal::suggested(food::store::now().1, &self.config.peek().food.meal_shares)
	}

	/// The day the tab in view shows.
	fn shown_day(self) -> NaiveDate {
		match *self.tab.peek() {
			Tab::Home | Tab::Diary => *self.day.peek(),
			Tab::Statistics | Tab::Settings => self.today(),
		}
	}

	fn add_entries(self, entries: Vec<Entry>, text: String) {
		let goals = self.data.peek().as_ref().and_then(|data| data.goals);
		self.write(
			Some(Notice {
				text,
				undo: Vec::new(),
			}),
			move |store| store.put_entries(&entries, goals),
		);
	}

	/// Whether a chosen food goes into the recipe being written, which is
	/// under the screen in view, instead of the diary.
	fn writes_recipe(self) -> bool {
		self.screens.read().contains(&Screen::RecipeEdit)
	}

	/// Puts a food where it was wanted: in the meal, or in the recipe.
	fn take(mut self, food: Food, amount: f64, unit: Unit) {
		let target = *self.target.peek();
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
		let text = format!("Added {} to {}", food.name, target.meal.label());
		let entry = Entry::new(self.at(target.date), target.meal, food, amount, unit);
		self.add_entries(vec![entry], text);
	}

	fn delete_entries(self, entries: Vec<Entry>) {
		let text = match entries.as_slice() {
			[entry] => format!("Deleted {}", entry.food.name),
			entries => format!("Deleted {} items", entries.len()),
		};
		let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
		self.write(
			Some(Notice {
				text,
				undo: entries,
			}),
			move |store| store.delete_entries(&ids),
		);
	}

	/// Copies entries to another day or meal, as if eaten then.
	fn copy_entries(self, entries: &[Entry], date: NaiveDate, meal: Meal) {
		let at = self.at(date);
		let copies: Vec<Entry> = entries
			.iter()
			.map(|entry| Entry::new(at, meal, entry.food.clone(), entry.amount, entry.unit))
			.collect();
		let text = match copies.as_slice() {
			[copy] => format!("Copied {} to {}", copy.food.name, meal.label()),
			copies => format!("Copied {} items to {}", copies.len(), meal.label()),
		};
		self.add_entries(copies, text);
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
	let target = use_signal(|| Target {
		date: today,
		meal: Meal::Snack,
	});
	let recipe = use_signal(Recipe::default);
	let matches = use_signal(Vec::new);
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
		query,
		notice,
		error,
		order,
		reload,
		changes,
	})
}

/// Reads the database when the page opens, when Home or the diary turns to
/// another day, and after every change to food, whoever made it.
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
	let Tracker {
		mut tab, mut day, ..
	} = tracker;
	let opening = try_use_context::<Opening>();
	use_effect(move || {
		if let Some(Opening(mut opening)) = opening
			&& let Some(date) = opening()
		{
			opening.set(None);
			day.set(date);
			tracker.done();
			tab.set(if date == tracker.today() {
				Tab::Home
			} else {
				Tab::Diary
			});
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
		main { class: "food-page", aria_label: "Food Tracker",
			if let Some(screen) = screen {
				// Its own key, so that a screen starts at its top.
				div { class: "food-screen", key: "{depth}",
					{message}
					match screen {
						Screen::Add => rsx! { add::Add {} },
						Screen::Describe => rsx! { reviewing::Describe {} },
						Screen::Review => rsx! { reviewing::Review {} },
						Screen::Detail(food) => rsx! { detail::Detail { food: *food } },
						Screen::Edit(food) => rsx! { detail::Edit { food: *food } },
						Screen::Recipes => rsx! { recipes::Recipes {} },
						Screen::RecipeEdit => rsx! { recipes::RecipeEdit {} },
						Screen::Activities => rsx! { activity::Activities {} },
						Screen::Fasting => rsx! { fasting::Fasting {} },
						Screen::Setup => rsx! { you::Setup {} },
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
	let mut day = tracker.day;
	rsx! {
		div { class: "food-body", key: "{tab.label()}",
			h2 { class: "food-title",
				{if tab == Tab::Home { icon(Icon::Dinner, 24) } else { tab.picture() }}
				if tab == Tab::Home { "Food Tracker" } else { "{tab.label()}" }
			}
			if tab == Tab::Home {
				DayPicker {
					day: day(),
					today: tracker.today(),
					first_weekday: tracker.config.read().calendar.first_day_of_week,
					on_pick: move |date| day.set(date),
				}
			}
			{message}
			if tracker.data.read().is_some() {
				match tab {
					Tab::Home => rsx! { home::Home {} },
					Tab::Diary => rsx! { diary::Diary {} },
					Tab::Statistics => rsx! { trends::Trends {} },
					Tab::Settings => rsx! { you::You {} },
				}
			} else if tracker.error.read().is_none() {
				p { class: "hint", role: "status", "Loading…" }
			}
		}
	}
}

/// The tabs along the bottom, with the button that adds between them.
#[component]
fn Navigation() -> Element {
	let tracker = use_context::<Tracker>();
	let Tracker {
		tab, mut dialog, ..
	} = tracker;
	let button = |item: Tab| {
		rsx! {
			button {
				key: "{item.label()}",
				class: "food-nav-item",
				r#type: "button",
				aria_current: (tab() == item).then_some("page"),
				onclick: move |_| tracker.go(item),
				{item.picture()}
				span { "{item.label()}" }
			}
		}
	};
	rsx! {
		nav { class: "food-nav", aria_label: "Food Tracker",
			{Tab::ALL[..2].iter().map(|item| button(*item))}
			button {
				class: "food-nav-add",
				r#type: "button",
				title: "Add",
				aria_label: "Add",
				onclick: move |_| dialog.set(Some(Dialog::Add(tracker.shown_day()))),
				{icon(Icon::Plus, 26)}
			}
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
				tokio::time::sleep(std::time::Duration::from_secs(5)).await;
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
			if !undo.is_empty() {
				button {
					r#type: "button",
					onclick: move |_| {
						let entries = undo.clone();
						notice.set(None);
						tracker.write(None, move |store| store.put_entries(&entries, None));
					},
					"Undo"
				}
			}
		}
	}
}

/// The top of a screen: the way back, its title and what else it offers.
#[component]
fn ScreenHead(title: String, #[props(default)] actions: Option<Element>) -> Element {
	let tracker = use_context::<Tracker>();
	rsx! {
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

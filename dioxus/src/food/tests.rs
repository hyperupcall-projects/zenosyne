//! The Food Tracker's screens, drawn from a made-up diary in a directory of
//! its own. Nothing here opens the app's database, and no search leaves the
//! device: the screens are only drawn, and answers are put in by hand.

use std::time::{Duration as Wait, Instant};

use chrono::Duration;
use zenosyne_core::food::item::Portion;
use zenosyne_core::food::methods::{Method, Workouts};
use zenosyne_core::food::parser::parse;
use zenosyne_core::food::profile::{Activity, Gender, Goal};
use zenosyne_core::food::recipe::Ingredient;
use zenosyne_core::food::store::now;
use zenosyne_core::food::{Drink, Nutrients, Source, Unit, new_id};
use zenosyne_core::units::{DistanceUnit, EnergyUnit, WeightUnit};

use super::*;
use crate::day_picker::tests::{send, unlabelled};

pub(super) fn config(change: fn(&mut Config)) -> Config {
	let mut config = Config::default();
	config.food = Settings {
		birthday: NaiveDate::from_ymd_opt(1994, 5, 17),
		gender: Some(Gender::Male),
		height_cm: Some(180.0),
		activity: Activity::LowActive,
		goal: Goal::Lose,
		target_weight_kg: Some(76.0),
		..Settings::default()
	};
	change(&mut config);
	config
}

fn food(name: &str, source: Source, values: [f64; 4]) -> Food {
	let [kcal, carbs, fat, protein] = values;
	Food {
		code: format!("test-{name}"),
		name: name.to_owned(),
		source,
		per_100: Nutrients {
			kcal: Some(kcal),
			carbs: Some(carbs),
			fat: Some(fat),
			protein: Some(protein),
			fiber: Some(2.4),
			sugars: Some(5.0),
			sodium: Some(120.0),
			..Nutrients::default()
		},
		..Food::default()
	}
}

fn banana() -> Food {
	Food {
		portions: vec![Portion {
			label: "medium".into(),
			grams: 118.0,
		}],
		..food("Banana, raw", Source::Usda, [89.0, 22.8, 0.3, 1.1])
	}
}

fn yogurt() -> Food {
	Food {
		brand: "Example Dairy".into(),
		serving: Some(150.0),
		serving_label: "1 pot (150 g)".into(),
		..food("Greek yogurt", Source::OpenFoodFacts, [97.0, 4.0, 5.0, 9.0])
	}
}

fn porridge() -> Recipe {
	Recipe {
		id: "test-porridge".into(),
		name: "Porridge with banana".into(),
		ingredients: vec![
			Ingredient::new(
				food("Oats", Source::Usda, [379.0, 67.7, 6.5, 13.2]),
				50.0,
				Unit::Gram,
			),
			Ingredient::new(banana(), 1.0, Unit::Portion(0)),
			Ingredient::new(yogurt(), 1.0, Unit::Serving),
		],
		servings: Some(2.0),
		tags: vec!["breakfast".into()],
		..Recipe::default()
	}
}

/// Five weeks of meals, drinks, workouts and weights.
fn fill(store: &Store, config: &Config) {
	let settings = &config.food;
	let today = crate::day::today(&config.calendar);
	let time = |hour| chrono::NaiveTime::from_hms_opt(hour, 15, 0).unwrap();
	let mut entries = Vec::new();
	for back in 0..35i64 {
		let date = today - Duration::days(back);
		store
			.put_weight(Weight {
				date,
				kg: 80.0 + back as f64 * 0.09 + (back % 3) as f64 * 0.2,
			})
			.unwrap();
		if back % 9 == 5 {
			continue;
		}
		let recipe = porridge().food();
		let entry =
			|hour, food: Food, amount, unit| Entry::new((date, time(hour)), food, amount, unit);
		entries.push(entry(7, recipe, 1.0, Unit::Serving));
		let curry = food("Chickpea curry", Source::Custom, [140.0, 16.0, 5.5, 6.2]);
		entries.push(entry(
			12,
			curry,
			380.0 + (back % 4) as f64 * 60.0,
			Unit::Gram,
		));
		entries.push(entry(16, banana(), 1.0, Unit::Portion(0)));
		if back > 0 {
			let pasta = food("Pasta with tomato", Source::Custom, [150.0, 27.0, 2.8, 5.0]);
			entries.push(entry(19, pasta, 450.0, Unit::Gram));
		}
		for hour in [9, 13, 17] {
			store
				.put_drink(&Drink {
					id: new_id(),
					date,
					time: time(hour),
					ml: 350.0 + (back % 5) as f64 * 100.0,
				})
				.unwrap();
		}
	}
	let goals = store.goals(settings, today).unwrap();
	store.put_entries(&entries, goals).unwrap();
	burn(store, today, 310.0);
	store.save(&Saved::Recipe(porridge())).unwrap();
	store.save(&Saved::Food(yogurt())).unwrap();
}

/// Has the Fitness Tracker record half an hour of running.
fn burn(store: &Store, date: NaiveDate, kcal: f64) {
	let start = zenosyne_core::calendar::at_clock(date, 8, 15).to_utc();
	let mut run = zenosyne_core::fitness::Workout::new("running", start, Duration::minutes(30));
	run.energy_kcal = kcal;
	zenosyne_core::fitness::Store::at(store.path())
		.put(&run, None)
		.unwrap();
}

/// Sources that reach no server but this machine's discard port, where nothing
/// listens, with a sign-in that is this test's own.
pub fn offline(store: &Store) -> Sources {
	use zenosyne_core::food::{open_food_facts, usda};
	let nowhere = || "http://127.0.0.1:9".to_owned();
	Sources {
		products: open_food_facts::Servers {
			search: nowhere(),
			products: nowhere(),
		},
		foods: usda::Server {
			url: nowhere(),
			key: "test".into(),
		},
		account: account(store),
	}
}

#[component]
fn Harness(
	config: Callback<(), Config>,
	store: CopyValue<Store>,
	prepare: Callback<Tracker>,
) -> Element {
	let config = use_signal(|| config.call(()));
	let sources = offline(&store.peek());
	let tracker = use_tracker(config, store.peek().clone(), sources);
	use_loading(tracker);
	use_hook(|| prepare.call(tracker));
	rsx! { Shell {} }
}

/// A copy of [`fill`]'s diary, which is only written once.
fn filled(path: &std::path::Path) {
	static DIARY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
	let diary = DIARY.get_or_init(|| {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(&directory.path().join("diary.sqlite3"));
		fill(&store, &config(unchanged));
		// In one file, without what is still in the log beside it.
		let copy = directory.path().join("copy.sqlite3");
		rusqlite::Connection::open(store.path())
			.unwrap()
			.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
			.unwrap();
		std::fs::read(copy).unwrap()
	});
	std::fs::write(path, diary).unwrap();
}

/// Draws a screen once everything it reads has been read. `has_diary` is
/// whether anything was recorded yet.
fn render(
	name: &str,
	has_diary: bool,
	change: fn(&mut Config),
	prepare: fn(Tracker),
	ready: &str,
) -> String {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("zenosyne.sqlite3");
	if has_diary {
		filled(&path);
	}
	let store = Store::at(&path);
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	#[derive(Clone)]
	struct Setup(Store, fn(&mut Config), fn(Tracker));
	#[component]
	fn Root() -> Element {
		let Setup(store, change, prepare) = use_context::<Setup>();
		let store = use_hook(|| CopyValue::new(store));
		let config = use_callback(move |()| config(change));
		let prepare = use_callback(move |tracker| prepare(tracker));
		rsx! { Harness { config, store, prepare } }
	}
	let html = runtime.block_on(async {
		let mut dom = VirtualDom::new(Root).with_root_context(Setup(store, change, prepare));
		dom.rebuild_in_place();
		let until = Instant::now() + Wait::from_secs(20);
		loop {
			let html = dioxus_ssr::render(&dom);
			let done = html.contains(ready) && !html.contains("Loading…");
			if done || Instant::now() > until {
				break html;
			}
			let _ = tokio::time::timeout(Wait::from_millis(200), dom.wait_for_work()).await;
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
		}
	});
	preview(name, &html);
	assert!(html.contains(ready), "{name} never showed {ready}: {html}");
	assert!(!html.contains(r#"role="alert""#), "{name}: {html}");
	html
}

/// `ZENOSYNE_FOOD_PREVIEW=<dir>` saves each screen as a page to look at.
pub(super) fn preview(name: &str, html: &str) {
	let Ok(directory) = std::env::var("ZENOSYNE_FOOD_PREVIEW") else {
		return;
	};
	for theme in ["light", "dark"] {
		std::fs::write(
			std::path::Path::new(&directory).join(format!("{name}-{theme}.html")),
			format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\">{html}</div></body></html>",
				crate::style::preview_css()
			),
		)
		.unwrap();
	}
}

fn unchanged(_: &mut Config) {}

fn show(tracker: Tracker, tab: Tab) {
	let mut shown = tracker.tab;
	shown.set(tab);
}

fn assert_all(html: &str, labels: &[&str]) {
	for label in labels {
		assert!(html.contains(label), "{label}: {html}");
	}
}

#[test]
fn home_shows_what_is_left_the_macros_and_the_food() {
	let html = render("home", true, unchanged, |_| {}, "Calories left");
	assert_all(
		&html,
		&[
			" eaten",
			" burned",
			" goal",
			"Carbs",
			"Fat",
			"Protein",
			"<strong>1050</strong> / 1900 ml",
			r#"aria-label="Add a glass of water, 250 ml""#,
			"See this day’s breakdown",
			"<h3>Food</h3>",
			"Porridge with banana",
			"07:15 · 1 serving",
			"Chickpea curry",
		],
	);
	assert!(!html.contains("Set your daily goal"), "{html}");
	// In the order it was eaten.
	assert!(html.find("Porridge") < html.find("Chickpea"), "{html}");
	// How the goal comes about is in the breakdown, not over the food.
	for gone in ["food-sum", "TDEE", "Maintenance"] {
		assert!(!html.contains(gone), "{gone}: {html}");
	}
	// The food is right under the day's card, and the timer after everything.
	let at = |text: &str| html.find(text).unwrap();
	assert!(at("food-breakdown") < at("<h3>Food</h3>"), "{html}");
	assert!(at("Chickpea") < at("Fasting timer"), "{html}");
	// The day is not split into meals.
	let (page, _) = html.split_once(r#"<nav class="tracker-nav""#).unwrap();
	assert!(!page.contains("Add food"), "one button adds: {page}");
	for gone in ["Breakfast", "Lunch", "Dinner", "Snack"] {
		assert!(!page.contains(gone), "{gone}: {page}");
	}
}

/// Turns Home to yesterday, as a press in its week does.
fn yesterday(tracker: Tracker) {
	let mut day = tracker.day;
	day.set(tracker.today() - Duration::days(1));
}

#[test]
fn home_shows_any_day_that_is_picked() {
	// Nobody has had dinner today.
	let html = render("home-yesterday", true, unchanged, yesterday, "Pasta");
	let picked = html.split_once("day-picker-day").unwrap().1;
	let (_, picked) = picked.split_once(r#"aria-pressed="true""#).unwrap();
	let day = zenosyne_core::clock::now().date_naive() - Duration::days(1);
	let name = day.format("%A, %B %-d").to_string();
	assert!(
		picked.starts_with(&format!(r#" aria-label="{name}""#)),
		"{picked}"
	);
	assert_all(
		&html,
		&[
			"Calories left",
			"Chickpea curry",
			"<strong>1350</strong> / ",
		],
	);
	assert!(!html.contains("Fasting timer"), "it counts now: {html}");
	// What is added next goes to the same day.
	assert!(
		!html.contains("<strong>310</strong>"),
		"today's run: {html}"
	);
}

#[test]
fn home_opens_on_today_whatever_was_picked() {
	let html = render(
		"home-again",
		true,
		unchanged,
		|tracker| {
			yesterday(tracker);
			assert_eq!(tracker.shown_day(), tracker.today() - Duration::days(1));
			tracker.go(Tab::Statistics);
			assert_eq!(
				tracker.shown_day(),
				tracker.today(),
				"+ adds to today there"
			);
			tracker.go(Tab::Home);
			assert_eq!(tracker.shown_day(), tracker.today());
		},
		"<strong>310</strong>",
	);
	assert!(!html.contains("Pasta"), "{html}");
	// The picker is on Home, where the title is, and nowhere else.
	assert!(html.contains("</svg>Today&#39;s Food</h2>"), "{html}");
	assert!(html.contains("var(--footer-food-0)"), "{html}");
	let title = html.find("food-title").unwrap();
	let picker = html.find("day-picker-head").unwrap();
	assert!(title < picker && picker < html.find("food-dashboard").unwrap());
	let html = render(
		"trends-again",
		true,
		unchanged,
		|tracker| tracker.go(Tab::Statistics),
		"Calories",
	);
	assert!(html.contains("</svg>Food Statistics</h2>"), "{html}");
	assert!(!html.contains("day-picker"), "{html}");
}

#[test]
fn what_the_fitness_tracker_recorded_is_burned_but_not_listed_here() {
	let html = render(
		"home-recorded",
		true,
		unchanged,
		|tracker| burn(&tracker.store.peek(), tracker.today(), 412.0),
		// With the 310 Cal there were.
		"<strong>722</strong>",
	);
	for gone in ["Activity", "Running", "412 Cal"] {
		assert!(!html.contains(gone), "{gone}: {html}");
	}
}

#[test]
fn home_asks_for_the_profile_before_there_is_a_goal() {
	let html = render(
		"home-new",
		false,
		|config| config.food = Settings::default(),
		|_| {},
		"Set your daily goal",
	);
	assert!(!html.contains("Calories left"), "{html}");
	assert!(!html.contains("NaN"), "{html}");
	// Water has a goal without one for food.
	assert!(html.contains("<strong>0</strong> / 1700 ml"), "{html}");
}

#[test]
fn hidden_parts_stay_hidden() {
	let html = render(
		"home-hidden",
		true,
		|config| {
			config.food.hide_activity = true;
			config.food.hide_water = true;
			config.food.hide_weight = true;
		},
		|_| {},
		"Calories left",
	);
	assert!(!html.contains("burned"), "{html}");
	assert!(!html.contains(" ml"), "{html}");
	// Food alone is typed in, without tabs.
	let html = render(
		"manual-no-water",
		true,
		|config| config.food.hide_water = true,
		|tracker| tracker.start(Screen::Manual),
		"Search instead",
	);
	assert!(!html.contains(r#"role="tab""#), "{html}");
	assert!(!html.contains(">Water<"), "{html}");
}

#[test]
fn today_is_the_only_tab_beside_the_statistics_and_settings() {
	let html = render("tabs", true, unchanged, |_| {}, "Calories left");
	let (_, nav) = html.split_once(r#"<nav class="tracker-nav""#).unwrap();
	let at = |name: &str| nav.find(name).unwrap_or_else(|| panic!("{name}: {nav}"));
	let places = [
		at("<span>Today</span>"),
		at("tracker-nav-add"),
		at("<span>Statistics</span>"),
		at("<span>Settings</span>"),
	];
	assert!(places.is_sorted(), "{nav}");
	assert_eq!(nav.matches("tracker-nav-item").count(), 3, "{nav}");
	// The button fans out the ways to add, and nothing else.
	assert_eq!(nav.matches(r#"role="menuitem""#).count(), 5, "{nav}");
	let ways = [
		at(r#"aria-label="Voice""#),
		at(r#"aria-label="Picture""#),
		at(r#"aria-label="Add Recipe""#),
		at(r#"aria-label="Add manually""#),
		at(r#"aria-label="Upload""#),
	];
	assert!(ways.is_sorted(), "{nav}");
	assert!(!html.contains("Diary"), "{html}");
}

#[test]
fn home_has_every_nutrient_of_the_day_in_view() {
	let html = render("nutrients", true, unchanged, yesterday, "Pasta");
	let nutrients = html
		.find("The day's nutrients")
		.or(html.find("The day&#39;s nutrients"));
	assert!(nutrients > html.find("<h3>Food</h3>"), "{html}");
	// Nothing was eaten, so there is nothing to list.
	let html = render(
		"home-blank",
		false,
		unchanged,
		|_| {},
		"Set your daily goal",
	);
	assert!(!html.contains("nutrients"), "{html}");
}

/// The calendar on Home is where the days on and off track are told apart.
#[test]
fn the_calendar_marks_how_the_days_went() {
	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let sources = offline(&store);
		let tracker = use_tracker(use_signal(|| config(unchanged)), store, sources);
		use_loading(tracker);
		rsx! {
			main { class: "food-page",
				div { class: "food-body", home::Days {} }
			}
		}
	}
	dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("food.sqlite3");
	filled(&path);
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let html = runtime.block_on(async {
		let mut dom = VirtualDom::new(Root).with_root_context(Store::at(&path));
		let edits = dom.rebuild_to_vec().edits;
		let [calendar] = unlabelled(&edits)[..] else {
			panic!("{edits:?}");
		};
		let click = dioxus::html::PlatformEventData::new(
			Box::<dioxus::html::SerializedMouseData>::default(),
		);
		send(&mut dom, "click", calendar, click);
		let until = Instant::now() + Wait::from_secs(20);
		loop {
			let html = dioxus_ssr::render(&dom);
			if html.contains(r#"data-mark="o"#) || Instant::now() > until {
				break html;
			}
			let _ = tokio::time::timeout(Wait::from_millis(200), dom.wait_for_work()).await;
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
		}
	});
	preview("calendar", &html);
	assert!(html.contains("food-month-grid"), "{html}");
	assert!(html.contains(" track\""), "said, not only drawn: {html}");
}

#[test]
fn trends_chart_energy_water_and_weight() {
	let html = render(
		"trends",
		true,
		unchanged,
		|tracker| show(tracker, Tab::Statistics),
		"Calories",
	);
	assert_all(
		&html,
		&[
			"on track in a row",
			"30d",
			"Daily average",
			"Water",
			"Weight",
			"kg/week",
			"to goal",
			"As a table",
			"7-day average",
			"food-chart-line",
			"BMI 24.7 · Normal weight",
			"Weight history",
			"35 entries",
		],
	);
	let html = render(
		"trends-no-weight",
		true,
		|config| config.food.hide_weight = true,
		|tracker| show(tracker, Tab::Statistics),
		"Daily average",
	);
	for gone in ["BMI", "Weight history"] {
		assert!(!html.contains(gone), "{gone}: {html}");
	}
}

#[test]
fn trends_without_any_data_say_so() {
	let html = render(
		"trends-empty",
		false,
		unchanged,
		|tracker| show(tracker, Tab::Statistics),
		"No meals in this time",
	);
	assert!(!html.contains("NaN"), "{html}");
}

#[test]
fn settings_have_the_goals_and_what_to_show() {
	let html = render(
		"you",
		true,
		unchanged,
		|tracker| show(tracker, Tab::Settings),
		"Water goal",
	);
	assert_all(
		&html,
		&[
			"Daily goal",
			"a day · Lose weight",
			"1900 ml",
			"What to show",
			"Energy burned",
			"USDA FoodData Central key",
			"Open Food Facts account",
			"not a medical application",
			"OpenNutriTracker",
			"<span>Settings</span>",
		],
	);
	// What is not a setting is where it is used, and the goal is in one place.
	let (page, _) = html.split_once(r#"<nav class="tracker-nav""#).unwrap();
	for gone in [
		"BMI 2",
		"Weight history",
		"Fasting timer",
		"Recipes",
		"Activity",
		"Weekly rate",
		"More settings",
	] {
		assert!(!page.contains(gone), "{gone}: {page}");
	}
	// The tabs other pages have too look the same here, and move.
	for (label, picture) in [
		("Today", TabIcon::Sunrise),
		("Statistics", TabIcon::Statistics),
		("Settings", TabIcon::Sliders),
	] {
		assert!(html.contains(&format!("<span>{label}</span>")), "{html}");
		let part = zenosyne_core::motion::icon::Icon::Tab(picture).class(0);
		assert!(html.contains(&part), "{label}: {html}");
	}
}

#[test]
fn imperial_units_and_kilojoules_reach_every_number() {
	fn imperial(config: &mut Config) {
		config.appearance.distance_unit = DistanceUnit::Miles;
		config.appearance.weight_unit = WeightUnit::Pounds;
		config.appearance.energy_unit = EnergyUnit::Kilojoules;
	}
	for (name, tab, ready, shown) in [
		(
			"home-imperial",
			Tab::Home,
			"Kilojoules left",
			&["fl oz", " kJ"][..],
		),
		(
			"trends-imperial",
			Tab::Statistics,
			"BMI",
			&[" lb", " kJ", "fl oz", "5 ft 11 in"],
		),
		(
			"you-imperial",
			Tab::Settings,
			"Water goal",
			&[" kJ", "fl oz"],
		),
	] {
		let prepare: fn(Tracker) = match tab {
			Tab::Home => |_| {},
			Tab::Statistics => |tracker| show(tracker, Tab::Statistics),
			Tab::Settings => |tracker| show(tracker, Tab::Settings),
		};
		let html = render(name, true, imperial, prepare, ready);
		assert_all(&html, shown);
		assert!(
			!html.contains(" kg") && !html.replace("Calorie", "").contains(" Cal"),
			"{html}"
		);
	}
	// The equations themselves are in kilograms.
	let html = render(
		"calculation-imperial",
		true,
		imperial,
		|tracker| tracker.open(Screen::Calculation),
		"Target weight",
	);
	assert_all(&html, &[" lb", " kJ", "5 ft 11 in"]);
}

/// Everything the daily goal goes by is on its one screen.
#[test]
fn the_daily_goal_has_everything_it_goes_by() {
	let html = render(
		"goal",
		true,
		|config| config.food.gender = Some(Gender::NonBinary),
		|tracker| tracker.open(Screen::Calculation),
		"to go",
	);
	let mut last = 0;
	for part in [
		"180 cm",
		"Calorie reference",
		"Activity level",
		"Lose weight</span>",
		"Weekly rate",
		"4 kg to go",
		"Daily adjustment",
		"% protein",
	] {
		let at = html[last..].find(part);
		last += at.unwrap_or_else(|| panic!("{part} in its place: {html}"));
	}
}

/// Every circle has a picture in color: the calendar's own for all but a recipe.
#[test]
fn the_ways_to_add_are_in_color() {
	let html = render("fan", true, unchanged, |_| {}, "Calories left");
	let circle = |name: &str| {
		let (_, rest) = html.split_once(&format!(r#"aria-label="{name}"#)).unwrap();
		rest.split_once("</button>").unwrap().0.to_owned()
	};
	for (name, color) in [
		("Voice", "--footer-voice-0"),
		("Picture", "--footer-camera-0"),
		("Add Recipe", "--footer-recipe-0"),
		("Upload", "--footer-upload-0"),
	] {
		assert!(circle(name).contains(color), "{name}: {html}");
	}
	assert_all(
		&circle("Add manually"),
		&[
			"panel-footer-icon manual",
			"panel-footer-fill",
			">Add manually<",
		],
	);
	let moves = zenosyne_core::motion::icon::Icon::Recipe.class(2);
	assert!(circle("Add Recipe").contains(&moves), "{html}");
}

#[test]
fn each_add_choice_opens_its_screen_for_the_day_in_view() {
	use std::cell::Cell;
	use std::rc::Rc;

	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData};

	#[derive(Clone)]
	struct Route(Store, Rc<Cell<Option<Tracker>>>);

	#[component]
	fn Root() -> Element {
		let Route(store, handle) = use_context::<Route>();
		let sources = offline(&store);
		let tracker = use_tracker(use_signal(|| config(every_bubble)), store, sources);
		use_hook(|| {
			yesterday(tracker);
			handle.set(Some(tracker));
		});
		rsx! { Shell {} }
	}

	dioxus::html::set_event_converter(Box::new(SerializedHtmlEventConverter));
	let directory = tempfile::tempdir().unwrap();
	let store = Store::at(&directory.path().join("food.sqlite3"));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		for (label, screen, ready) in [
			("Voice", Screen::Describe, "What you ate and drank"),
			("Picture", Screen::Picture, "Choose a picture"),
			("Add Recipe", Screen::Again, "Meals from before"),
			("Add manually", Screen::Manual, "What to add"),
			("Upload", Screen::Upload, "Choose a picture"),
			("Search foods", Screen::Add, "Recently"),
			("New food", Screen::Edit(Box::default()), "New food"),
			("Recipes", Screen::Recipes, "Recipes"),
		] {
			let handle = Rc::new(Cell::new(None));
			let mut dom =
				VirtualDom::new(Root).with_root_context(Route(store.clone(), handle.clone()));
			let button = dom
				.rebuild_to_vec()
				.edits
				.into_iter()
				.find_map(|edit| match edit {
					Mutation::SetAttribute {
						name: "aria-label",
						value: AttributeValue::Text(text),
						id,
						..
					} if text == label => Some(id),
					_ => None,
				});
			send(
				&mut dom,
				"click",
				button.expect(label),
				PlatformEventData::new(Box::<SerializedMouseData>::default()),
			);
			let tracker = handle.get().unwrap();
			assert_eq!(tracker.screens.peek().as_slice(), [screen]);
			assert_eq!(*tracker.target.peek(), tracker.today() - Duration::days(1));
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(ready), "{label}: {html}");
		}
	});
}

#[test]
fn the_button_fans_out_the_bubbles_that_were_chosen() {
	use zenosyne_core::plus_menu::{Edit, Place};
	fn chosen(config: &mut Config) {
		let place = |rung, bubble| Place { rung, bubble };
		let menu = &mut config.food.plus_menu;
		menu.edit(Edit::Choose(place(0, 0), FoodBubble::Water));
		menu.edit(Edit::Remove(place(1, 0)));
		menu.edit(Edit::Add(1, FoodBubble::Fasting));
	}
	fn dry(config: &mut Config) {
		chosen(config);
		config.food.hide_water = true;
	}
	let bubbles = |html: &str| {
		let (_, fan) = html.split_once(r#"id="food-add""#).unwrap();
		let fan = fan.split_once("quick-caption").unwrap().0;
		let labels = fan.split(r#"aria-label=""#).skip(2);
		labels
			.map(|label| label.split_once('"').unwrap().0.to_owned())
			.collect::<Vec<_>>()
	};
	let html = render("plus-chosen", true, chosen, |_| {}, "Calories left");
	let rest = ["Picture", "Add Recipe", "Add manually", "Fasting timer"];
	assert_eq!(bubbles(&html)[0], "Glass of water");
	assert_eq!(bubbles(&html)[1..], rest);
	let html = render("plus-dry", true, dry, |_| {}, "Calories left");
	assert_eq!(bubbles(&html), rest, "hidden water is nowhere");
	render("plus-full", true, every_bubble, |_| {}, "Calories left");

	let settings = |t: Tracker| show(t, Tab::Settings);
	let html = render("settings-plus", true, unchanged, settings, "Goals");
	assert_all(&html, &["+ button", "Choose the bubbles it opens"]);
	let open = |tracker: Tracker| tracker.open(Screen::PlusMenu);
	let html = render("plus-menu", true, unchanged, open, "Add a rung");
	assert_all(
		&html,
		&["Voice. Rung 1, bubble 1", "Add a bubble to rung 2"],
	);
	assert!(!html.contains("Reset to default"), "{html}");
	let html = render("plus-menu-dry", true, dry, open, "Reset to default");
	assert!(!html.contains("Glass of water"), "{html}");
	render("plus-menu-full", true, every_bubble, open, "rung 3");
}

/// Every bubble there is, on three rungs.
fn every_bubble(config: &mut Config) {
	let rungs = FoodBubble::ALL.chunks(4).map(<[_]>::to_vec);
	config.food.plus_menu = Bubbles::new(rungs);
}

#[test]
fn food_is_searched_for_from_the_form() {
	let html = render(
		"add",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Add),
		"Banana, raw",
	);
	assert_all(
		&html,
		&[
			"Search foods",
			"Recently",
			"Saved",
			"Products",
			"New food",
			"Porridge with banana",
		],
	);
	// The + has the other ways.
	assert!(!html.contains("Describe"), "{html}");
}

/// What is on the day in view, once the changes were written.
fn written(tracker: Tracker, date: NaiveDate) -> Day {
	tracker.store.peek().day(date, None).unwrap()
}

/// Runs something that changes the diary, then `check`, which is asked until
/// it is content.
fn after(work: fn(Tracker), check: fn(Tracker) -> bool) {
	#[derive(Clone)]
	struct Setup(
		Store,
		fn(Tracker),
		fn(Tracker) -> bool,
		std::rc::Rc<std::cell::Cell<bool>>,
	);
	#[component]
	fn Root() -> Element {
		let Setup(store, work, check, content) = use_context::<Setup>();
		let sources = offline(&store);
		let tracker = use_tracker(use_signal(|| config(unchanged)), store, sources);
		use_loading(tracker);
		use_future(move || {
			let content = content.clone();
			async move {
				while tracker.data.peek().is_none() {
					tokio::time::sleep(Wait::from_millis(20)).await;
				}
				work(tracker);
				while !check(tracker) {
					tokio::time::sleep(Wait::from_millis(20)).await;
				}
				content.set(true);
			}
		});
		rsx! {}
	}
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("food.sqlite3");
	filled(&path);
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let content = std::rc::Rc::new(std::cell::Cell::new(false));
	runtime.block_on(async {
		let setup = Setup(Store::at(&path), work, check, content.clone());
		let mut dom = VirtualDom::new(Root).with_root_context(setup);
		dom.rebuild_in_place();
		let until = Instant::now() + Wait::from_secs(20);
		while !content.get() && Instant::now() < until {
			let _ = tokio::time::timeout(Wait::from_millis(100), dom.wait_for_work()).await;
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
		}
	});
	assert!(content.get(), "the diary never was as it should be");
}

fn type_in(tracker: Tracker, name: &str, amount: &str, energy: &str) {
	let mut draft = tracker.draft;
	draft.name.set(name.into());
	draft.amount.set(amount.into());
	draft.energy.set(energy.into());
}

#[test]
fn food_is_typed_in_on_a_screen_with_tabs() {
	let html = render(
		"manual-food",
		true,
		unchanged,
		|tracker| {
			tracker.start(Screen::Manual);
			assert!(!tracker.draft.is_started(tracker));
			type_in(tracker, "Pizza", "2", "570");
			let mut measure = tracker.draft.measure;
			measure.set(zenosyne_core::food::item::Measure::Piece("slice"));
			assert!(tracker.draft.is_started(tracker), "Back asks");
		},
		"Search instead",
	);
	assert_all(
		&html,
		&[
			"Add manually",
			"panel-footer-icon manual",
			r#"aria-label="Quantity""#,
			r#"aria-label="Calories (Cal)""#,
			r#"aria-label="Protein (g)""#,
			"fl oz",
			"slice",
			r#"aria-label="Date""#,
			r#"aria-label="Time""#,
			"Save this food",
			">Cancel</button>",
			">Add food</button>",
		],
	);
	let tab = |name: &str| {
		let at = html.find(&format!(r#"data-label="{name}""#)).unwrap();
		let start = html[..at].rfind("<button").unwrap();
		html[start..at].contains(r#"aria-selected="true""#)
	};
	assert!(tab("Food") && !tab("Water"), "{html}");
}

#[test]
fn water_is_typed_in_beside_it() {
	let html = render(
		"manual-water",
		true,
		unchanged,
		|tracker| {
			tracker.start(Screen::Manual);
			let mut kind = tracker.draft.kind;
			kind.set(manual::Kind::Water);
		},
		" / 1900 ml",
	);
	assert_all(
		&html,
		&[
			"<strong>1050</strong>",
			"Undo last",
			"Reset",
			"glass (250 ml)",
			"bottle (500 ml)",
			"<strong>250 ml</strong>",
			r#"aria-label="Time""#,
			">Add water</button>",
		],
	);
	assert!(!html.contains("Calories"), "{html}");
}

#[test]
fn water_shows_the_total_for_the_forms_selected_date() {
	let html = render(
		"manual-water-previous-day",
		true,
		unchanged,
		|mut tracker| {
			tracker.start(Screen::Manual);
			tracker.draft.kind.set(manual::Kind::Water);
			tracker.target.set(tracker.today() - Duration::days(1));
		},
		"<strong>1350</strong>",
	);
	assert_all(&html, &[" / 1900 ml", "Undo last"]);
	assert!(!html.contains("<strong>1050</strong>"), "{html}");
}

#[test]
fn back_returns_from_water_without_discarding_the_draft() {
	use crate::back::Steps;

	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let sources = offline(&store);
		let tracker = use_tracker(use_signal(|| config(unchanged)), store, sources);
		use_hook(|| {
			tracker.start(Screen::Manual);
			let mut draft = tracker.draft;
			draft.kind.set(manual::Kind::Water);
			draft.water_unit.set(Unit::Portion(2));
		});
		rsx! { Shell {} }
	}

	let directory = tempfile::tempdir().unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let _entered = runtime.enter();
	let steps = Steps::default();
	let mut dom = VirtualDom::new(Root)
		.with_root_context(steps.clone())
		.with_root_context(Store::at(&directory.path().join("food.sqlite3")));
	dom.rebuild_in_place();
	dom.in_runtime(|| steps.press());
	dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert_all(&html, &["Add manually", "Calories"]);
	assert!(!html.contains("Close without saving?"), "{html}");
	dom.in_runtime(|| steps.press());
	dom.render_immediate_to_vec();
	assert!(dioxus_ssr::render(&dom).contains("Close without saving?"));
}

#[test]
fn saving_water_leaves_an_unfinished_food_ready_to_finish() {
	after(
		|tracker| {
			tracker.start(Screen::Manual);
			type_in(tracker, "Pizza", "2", "570");
			let mut draft = tracker.draft;
			draft.kind.set(manual::Kind::Water);
			draft.water.set("2".into());
			manual::add(tracker, manual::Kind::Water).unwrap();
			assert_eq!(tracker.screens.peek().as_slice(), [Screen::Manual]);
			assert_eq!(*draft.kind.peek(), manual::Kind::Food);
			assert_eq!(*draft.name.peek(), "Pizza");
			assert_eq!(*draft.water.peek(), "1");
			manual::add(tracker, manual::Kind::Food).unwrap();
			assert!(tracker.screens.peek().is_empty());
		},
		|tracker| {
			let day = written(tracker, tracker.today());
			day.water_ml() == 1550.0 && day.entries.iter().any(|entry| entry.food.name == "Pizza")
		},
	);
}

#[test]
fn a_glass_of_water_is_one_press_and_can_be_undone() {
	after(
		|tracker| tracker.drink_glass(tracker.today()),
		|tracker| {
			let notice = tracker.notice.peek().clone();
			written(tracker, tracker.today()).water_ml() == 1300.0
				&& notice.is_some_and(|notice| notice.drink.is_some())
		},
	);
	// It goes to the day in view.
	after(
		|tracker| tracker.drink_glass(tracker.today() - Duration::days(1)),
		|tracker| {
			let yesterday = tracker.today() - Duration::days(1);
			written(tracker, yesterday).water_ml() == 1600.0
				&& written(tracker, tracker.today()).water_ml() == 1050.0
		},
	);
}

/// From Home's water, Back returns to Home and not to the other tab.
#[test]
fn back_leaves_a_form_that_opened_on_water() {
	use crate::back::Steps;

	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let sources = offline(&store);
		let tracker = use_tracker(use_signal(|| config(unchanged)), store, sources);
		use_hook(|| {
			tracker.start(Screen::Manual);
			tracker.draft.begin_water();
		});
		rsx! { Shell {} }
	}

	let directory = tempfile::tempdir().unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let _entered = runtime.enter();
	let steps = Steps::default();
	let mut dom = VirtualDom::new(Root)
		.with_root_context(steps.clone())
		.with_root_context(Store::at(&directory.path().join("food.sqlite3")));
	dom.rebuild_in_place();
	assert!(dioxus_ssr::render(&dom).contains(">Add water</button>"));
	dom.in_runtime(|| steps.press());
	dom.render_immediate_to_vec();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("Today&#39;s Food"), "{html}");
}

#[test]
fn what_is_missing_from_the_form_is_said() {
	after(
		|tracker| {
			use manual::{Kind, add};
			tracker.start(Screen::Manual);
			assert_eq!(add(tracker, Kind::Food), Err("Give it a name"));
			type_in(tracker, "Pizza", "0", "570");
			assert_eq!(add(tracker, Kind::Food), Err("Enter how much it was"));
			type_in(tracker, "Pizza", "2", "");
			assert_eq!(add(tracker, Kind::Food), Err("Enter its calories"));
			let mut water = tracker.draft.water;
			water.set("900".into());
			assert_eq!(add(tracker, Kind::Water), Err("Enter up to 10 l at a time"));
			assert_eq!(tracker.screens.peek().len(), 1, "it stays open");
		},
		|_| true,
	);
}

#[test]
fn typed_food_goes_to_the_day_in_view_and_can_be_kept() {
	after(
		|tracker| {
			yesterday(tracker);
			tracker.start(Screen::Manual);
			type_in(tracker, "Pizza", "2", "570");
			let mut draft = tracker.draft;
			draft
				.measure
				.set(zenosyne_core::food::item::Measure::Piece("slice"));
			draft.nutrients[2].set("24".into());
			draft.keep.set(true);
			draft.time.set(chrono::NaiveTime::from_hms_opt(20, 5, 0));
			manual::add(tracker, manual::Kind::Food).unwrap();
			assert!(tracker.screens.peek().is_empty());
		},
		|tracker| {
			let day = written(tracker, tracker.today() - Duration::days(1));
			let pizza = day.entries.iter().find(|entry| entry.food.name == "Pizza");
			let library = tracker.store.peek().library().unwrap();
			let kept = library.iter().any(|saved| saved.food().name == "Pizza");
			pizza.is_some_and(|entry| {
				assert_eq!(entry.amount_label(), "2 × slice");
				assert!((entry.kcal() - 570.0).abs() < 0.01);
				assert_eq!(entry.time.to_string(), "20:05:00");
				assert_eq!(entry.nutrients().protein.map(f64::round), Some(24.0));
				true
			}) && kept
		},
	);
}

#[test]
fn enough_water_for_the_day_is_a_leaf_for_the_tree() {
	after(
		|tracker| {
			let glass = |ml, days| Drink {
				id: new_id(),
				date: tracker.today() - Duration::days(days),
				time: now().1,
				ml,
			};
			// 1050 of 1900 ml are there.
			assert!(!tracker.reaches_water_goal(&[glass(800.0, 0)]));
			assert!(!tracker.reaches_water_goal(&[glass(900.0, 1)]));
			assert!(tracker.reaches_water_goal(&[glass(500.0, 0), glass(350.0, 0)]));
			tracker.start(Screen::Manual);
			let mut draft = tracker.draft;
			draft.water.set("2".into());
			draft.water_unit.set(Unit::Portion(2));
			manual::add(tracker, manual::Kind::Water).unwrap();
		},
		|tracker| written(tracker, tracker.today()).water_ml() == 2050.0,
	);
}

#[test]
fn a_meal_from_before_is_had_again_on_the_day_in_view() {
	after(
		|tracker| {
			yesterday(tracker);
			tracker.start(Screen::Again);
			let meals = tracker.store.peek().past_meals(tracker.today()).unwrap();
			let pasta = meals.iter().find(|meal| meal.name().contains("Pasta"));
			recipes::have_again(tracker, pasta.unwrap());
		},
		|tracker| {
			let day = written(tracker, tracker.today() - Duration::days(1));
			let pasta = day.entries.iter().filter(|e| e.food.name.contains("Pasta"));
			pasta.count() == 2
		},
	);
}

#[test]
fn recipes_and_meals_from_before_are_offered_together() {
	let html = render(
		"again",
		true,
		unchanged,
		|tracker| tracker.start(Screen::Again),
		"Add 1 serving of Porridge with banana",
	);
	assert_all(
		&html,
		&[
			"Add Recipe",
			"New recipe",
			"Meals from before",
			r#"aria-label="Add 1 serving of Porridge with banana""#,
			"Dinner · Yesterday",
			r#"aria-label="Add Pasta with tomato again""#,
		],
	);
	// A recipe had by itself is not a second row.
	assert!(!html.contains("Add Porridge with banana again"), "{html}");
	let html = render(
		"again-empty",
		false,
		unchanged,
		|tracker| tracker.start(Screen::Again),
		"What you eat together",
	);
	assert!(html.contains("New recipe"), "{html}");
}

#[test]
fn a_voice_or_a_picture_has_a_screen_of_its_own() {
	let html = render(
		"voice",
		true,
		unchanged,
		|tracker| tracker.start(Screen::Describe),
		"What you ate and drank",
	);
	assert_all(&html, &["<h2>Voice</h2>", "Find foods", "a glass of water"]);
	// Away from a phone there is no camera, but the rest works.
	let html = render(
		"picture",
		true,
		unchanged,
		|tracker| tracker.start(Screen::Picture),
		"<h2>Picture</h2>",
	);
	assert_all(
		&html,
		&[
			"Choose a picture",
			"A barcode’s digits",
			"in the Android app",
		],
	);
	let html = render(
		"upload",
		true,
		unchanged,
		|tracker| tracker.start(Screen::Upload),
		"<h2>Upload</h2>",
	);
	assert_all(
		&html,
		&["Choose a picture", "on this device", "needs an image model"],
	);
	assert!(!html.contains("is sent to"), "{html}");
}

#[test]
fn a_picture_says_where_it_is_sent() {
	let html = render(
		"upload-model",
		true,
		with_model,
		|tracker| tracker.start(Screen::Upload),
		"<h2>Upload</h2>",
	);
	assert!(html.contains("is sent to OpenRouter, for vision"), "{html}");
}

#[test]
fn the_camera_says_what_it_can_read_and_where_a_picture_goes() {
	let explain = |tracker: Tracker| {
		let mut dialog = tracker.dialog;
		tracker.start(Screen::Picture);
		dialog.set(Some(Dialog::Readable));
	};
	let html = render("readable", true, with_model, explain, "Data Matrix");
	assert_all(
		&html,
		&[
			"EAN-13, EAN-8, UPC-A or UPC-E",
			"QR code",
			"read on this device",
			"is sent to OpenRouter, for vision",
		],
	);
	let html = render("readable-no-model", true, unchanged, explain, "Data Matrix");
	assert!(html.contains("needs an image model"), "{html}");
	assert!(!html.contains("is sent to"), "{html}");
}

pub(super) fn with_model(config: &mut Config) {
	config.voice.image_provider = "openrouter".into();
	config.voice.image_openrouter_model = "vision".into();
}

/// Back from a scanned food is the camera, and from an uploaded one where the
/// upload began.
#[test]
fn what_was_read_opens_over_the_camera_and_in_place_of_an_upload() {
	after(
		|tracker| {
			let found = || Screen::Detail(Box::new(yogurt()));
			tracker.start(Screen::Picture);
			tracker.show(found());
			assert_eq!(
				tracker.screens.peek().as_slice(),
				[Screen::Picture, found()]
			);
			tracker.done();
			tracker.start(Screen::Upload);
			assert!(tracker.captures_now(), "it begins by choosing one");
			tracker.show(found());
			assert_eq!(tracker.screens.peek().as_slice(), [found()]);
			tracker.done();
			tracker.start(Screen::Picture);
			assert!(!tracker.captures_now());
		},
		|_| true,
	);
}

const CODE: &str = "7394376616228";

/// Where a test keeps its sign-in at Open Food Facts: beside its database.
fn secrets_file(store: &Store) -> std::path::PathBuf {
	store.path().with_file_name("secrets.json")
}

fn account(store: &Store) -> food::contribute::Account {
	food::contribute::Account::at(secrets_file(store))
}

fn signed_in(tracker: Tracker) {
	zenosyne_core::secrets::write(
		&secrets_file(&tracker.store.peek()),
		zenosyne_core::secrets::keys::OPEN_FOOD_FACTS_SESSION,
		&std::collections::BTreeMap::from([("user", "ada"), ("cookie", "session=s1")]),
	)
	.unwrap();
}

/// A product that Open Food Facts has without its nutrition facts.
fn bare_product() -> Food {
	Food {
		code: CODE.into(),
		per_100: Nutrients::default(),
		..yogurt()
	}
}

/// The same, once its values were read from a picture and saved.
fn completed() -> Food {
	Food {
		code: CODE.into(),
		source: Source::Custom,
		..yogurt()
	}
}

fn took_picture(tracker: Tracker) {
	let mut taken = tracker.taken;
	taken.set(Some(sharing::Taken {
		code: CODE.into(),
		picture: std::sync::Arc::new(
			include_bytes!("../../../core/tests/images/label.jpg").to_vec(),
		),
	}));
}

#[test]
fn a_product_without_nutrition_facts_asks_for_a_picture_of_them() {
	let html = render(
		"detail-missing",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Detail(Box::new(bare_product()))),
		"Nutrition facts are missing",
	);
	assert_all(&html, &["Take a picture", "Open Food Facts"]);
	assert!(!html.contains("Share these"), "{html}");
	for (name, open) in [
		("detail-complete", (|| yogurt()) as fn() -> Food),
		// It is still being fetched.
		("detail-partial", || Food {
			partial: true,
			..bare_product()
		}),
		// The person's own food can do without.
		("detail-own", || Food {
			source: Source::Custom,
			..bare_product()
		}),
	] {
		let food = open();
		let html = drawn_once(name, move |tracker| {
			tracker.open(Screen::Detail(Box::new(food.clone())));
		});
		assert!(
			!html.contains("Nutrition facts are missing"),
			"{name}: {html}"
		);
	}
	let html = render(
		"facts",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::Facts {
				food: Box::new(bare_product()),
				upload: false,
			});
		},
		"Choose a picture",
	);
	assert_all(
		&html,
		&["Nutrition facts", "Greek yogurt", "read on this device"],
	);
}

/// The first drawing of the page, before anything was read.
fn drawn_once(name: &str, prepare: impl Fn(Tracker) + 'static) -> String {
	#[derive(Clone)]
	struct Setup(Store, std::rc::Rc<dyn Fn(Tracker)>);
	#[component]
	fn Root() -> Element {
		let Setup(store, prepare) = use_context::<Setup>();
		let store = use_hook(|| CopyValue::new(store));
		let config = use_callback(move |()| config(unchanged));
		let prepare = use_callback(move |tracker| prepare(tracker));
		rsx! { Harness { config, store, prepare } }
	}
	let directory = tempfile::tempdir().unwrap();
	let store = Store::at(&directory.path().join("food.sqlite3"));
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	let _entered = runtime.enter();
	let mut dom = VirtualDom::new(Root).with_root_context(Setup(store, std::rc::Rc::new(prepare)));
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	preview(name, &html);
	html
}

#[test]
fn a_picture_is_only_offered_with_the_food_it_is_of() {
	let html = drawn_once("detail-offer", |tracker| {
		took_picture(tracker);
		tracker.open(Screen::Detail(Box::new(completed())));
	});
	assert_all(
		&html,
		&["Share these nutrition facts?", "Share…", "Not now"],
	);
	let html = drawn_once("detail-other", |tracker| {
		took_picture(tracker);
		tracker.open(Screen::Detail(Box::new(Food {
			code: "4006381333931".into(),
			..completed()
		})));
	});
	assert!(!html.contains("Share these"), "{html}");
}

#[test]
fn a_saved_label_takes_the_place_of_the_product_without_values() {
	after(
		|tracker| {
			took_picture(tracker);
			tracker.start(Screen::Picture);
			tracker.show(Screen::Detail(Box::new(bare_product())));
			tracker.open(Screen::Facts {
				food: Box::new(bare_product()),
				upload: false,
			});
			tracker.show(Screen::Edit(Box::new(completed())));
			let corrected = Food {
				code: "4006381333931".into(),
				..completed()
			};
			tracker.edited(CODE, corrected.clone());
			assert_eq!(
				tracker.screens.peek().as_slice(),
				[Screen::Picture, Screen::Detail(Box::new(corrected))]
			);
			let taken = tracker.taken.peek().clone().unwrap();
			assert_eq!(taken.code, "4006381333931", "its picture went along");
		},
		|_| true,
	);
}

fn shares(tracker: Tracker) {
	took_picture(tracker);
	let mut dialog = tracker.dialog;
	dialog.set(Some(Dialog::Share(Box::new(completed()))));
}

#[test]
fn sharing_begins_with_an_account() {
	let html = render("share-sign-in", true, unchanged, shares, "Password");
	assert_all(
		&html,
		&[
			r#"type="password""#,
			r#"autocomplete="current-password""#,
			r#"autocomplete="username""#,
			"is not kept",
			"Create an account",
		],
	);
	assert!(!html.contains("Share publicly"), "{html}");
}

#[test]
fn back_asks_before_a_typed_sign_in_is_lost() {
	use crate::back::Steps;
	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{PlatformEventData, SerializedFormData, SerializedHtmlEventConverter};

	#[component]
	fn Root() -> Element {
		let store = use_context::<Store>();
		let sources = offline(&store);
		let tracker = use_tracker(use_signal(|| config(unchanged)), store, sources);
		use_hook(|| {
			let mut dialog = tracker.dialog;
			dialog.set(Some(Dialog::Account));
		});
		rsx! { Shell {} }
	}

	dioxus::html::set_event_converter(Box::new(SerializedHtmlEventConverter));
	let directory = tempfile::tempdir().unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_time()
		.build()
		.unwrap();
	runtime.block_on(async {
		let steps = Steps::default();
		let mut dom = VirtualDom::new(Root)
			.with_root_context(steps.clone())
			.with_root_context(Store::at(&directory.path().join("food.sqlite3")));
		dom.rebuild_in_place();
		let until = Instant::now() + Wait::from_secs(20);
		let field = loop {
			let _ = tokio::time::timeout(Wait::from_millis(100), dom.wait_for_work()).await;
			let edits = dom.render_immediate_to_vec().edits;
			let field = edits.into_iter().find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "autocomplete",
					value: AttributeValue::Text(text),
					id,
					..
				} if text == "username" => Some(id),
				_ => None,
			});
			if let Some(field) = field {
				break field;
			}
			assert!(Instant::now() < until, "it never asked for a name");
		};
		send(
			&mut dom,
			"input",
			field,
			PlatformEventData::new(Box::new(SerializedFormData::new("ada".into(), Vec::new()))),
		);
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_all(&html, &["Close without saving?", r#"value="ada""#]);
	});
}

#[test]
fn what_is_shared_is_shown_with_its_terms_first() {
	let html = render(
		"share",
		true,
		unchanged,
		|tracker| {
			signed_in(tracker);
			shares(tracker);
		},
		"data:image/jpeg;base64,",
	);
	assert_all(
		&html,
		&[
			"Share publicly",
			"Cancel",
			"Language on the package",
			"Also share the values",
			"under your username there, ada",
			"cannot be taken back",
			"Terms of Open Food Facts",
		],
	);
	assert!(!html.contains(r#"type="password""#), "{html}");
	// Without values that were checked, only the picture can go.
	let html = render(
		"share-picture",
		true,
		unchanged,
		|tracker| {
			signed_in(tracker);
			took_picture(tracker);
			let mut dialog = tracker.dialog;
			dialog.set(Some(Dialog::Share(Box::new(Food {
				code: CODE.into(),
				..Food::default()
			}))));
		},
		"data:image/jpeg;base64,",
	);
	assert!(!html.contains("Also share the values"), "{html}");
}

#[test]
fn the_account_can_be_signed_out_of() {
	let html = render(
		"account",
		true,
		unchanged,
		|tracker| {
			signed_in(tracker);
			let mut dialog = tracker.dialog;
			dialog.set(Some(Dialog::Account));
		},
		"Sign out",
	);
	assert_all(&html, &["signed in as", "<strong>ada</strong>"]);
}

/// A check of "1 banana, 2 glasses of water".
fn banana_and_water(tracker: Tracker) {
	tracker.start(Screen::Describe);
	let mentions = parse("1 banana, 2 glasses of water").mentions;
	let mut matches = tracker.matches;
	matches.set(
		mentions
			.into_iter()
			.map(|mention| {
				zenosyne_core::food::water::matching(&mention)
					.unwrap_or_else(|| Match::new(mention, vec![banana()]))
			})
			.collect(),
	);
	tracker.open(Screen::Review);
}

#[test]
fn water_among_the_food_counts_as_water() {
	let html = render(
		"review-water",
		true,
		unchanged,
		banana_and_water,
		"Banana, raw",
	);
	assert_all(
		&html,
		&["Counts as water", "<strong>500 ml</strong>", "Log 2 items"],
	);
	// Where water is hidden, it is a food like any other.
	let html = render(
		"review-no-water",
		true,
		|config| config.food.hide_water = true,
		banana_and_water,
		"Banana, raw",
	);
	assert!(!html.contains("Counts as water"), "{html}");
}

#[test]
fn a_bottle_of_water_can_be_a_drink() {
	let open = |tracker: Tracker| {
		let mut bottle = yogurt();
		bottle.name = "Natural mineral water".into();
		bottle.per_100 = Nutrients::default();
		tracker.start(Screen::Detail(Box::new(bottle)));
	};
	let html = render("detail-water", true, unchanged, open, "Natural mineral");
	assert!(html.contains("Add as water"), "{html}");
	let html = render(
		"detail-ingredient",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::RecipeEdit);
			tracker.open(Screen::Detail(Box::new(zenosyne_core::food::water::food())));
		},
		"Add to the recipe",
	);
	assert!(!html.contains("Add as water"), "{html}");
}

#[test]
fn a_food_nobody_weighed_shows_no_weight() {
	let html = render(
		"detail-unweighed",
		true,
		unchanged,
		|tracker| {
			let held = Nutrients {
				kcal: Some(570.0),
				..Nutrients::default()
			};
			let slice = zenosyne_core::food::item::Measure::Piece("slice");
			let (pizza, _) = Food::stated("Pizza", 2.0, slice, &held);
			tracker.open(Screen::Detail(Box::new(pizza)));
		},
		"per slice",
	);
	assert!(html.contains("285 Cal"), "{html}");
	assert!(!html.contains("100 g"), "{html}");
}

#[test]
fn an_ingredient_is_chosen_without_a_meal() {
	let html = render(
		"add-ingredient",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::RecipeEdit);
			tracker.open(Screen::Add);
		},
		"Banana, raw",
	);
	assert_all(
		&html,
		&["Add ingredient", "Picture", "Upload", "Describe", "Manual"],
	);
	assert!(!html.contains(">Recipes<"), "{html}");
	let html = render(
		"manual-ingredient",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::RecipeEdit);
			tracker.open(Screen::Add);
			tracker.draft.begin("Stock cube");
			tracker.open(Screen::Manual);
		},
		"Stock cube",
	);
	// A recipe has no day, and no drinks.
	for gone in [r#"role="tab""#, "When", "Save this food"] {
		assert!(!html.contains(gone), "{gone}: {html}");
	}
}

#[test]
fn a_food_shows_its_portions_and_values() {
	let html = render(
		"detail",
		true,
		unchanged,
		|tracker| {
			tracker.open(Screen::Detail(Box::new(yogurt())));
		},
		"Greek yogurt",
	);
	// One pot of 150 g at 97 Cal per 100 g.
	assert_all(
		&html,
		&[
			"1 pot (150 g)",
			"146 Cal",
			"Fiber",
			">Add</button>",
			"Open Food Facts",
		],
	);
}

#[test]
fn a_new_food_asks_for_its_label() {
	let html = render(
		"edit",
		false,
		unchanged,
		|tracker| tracker.open(Screen::Edit(Box::default())),
		"New food",
	);
	assert_all(&html, &["Energy", "Carbs", "Fat", "Protein", "Save"]);
}

#[test]
fn a_label_that_was_read_is_checked_as_a_new_food() {
	let html = render(
		"edit-label",
		false,
		unchanged,
		|tracker| {
			let mut food = banana();
			food.name = "Oat biscuits".into();
			food.source = food::Source::Custom;
			food.code = "7394376616228".into();
			tracker.open(Screen::Edit(Box::new(food)));
		},
		"New food",
	);
	assert_all(
		&html,
		&[
			r#"value="Oat biscuits""#,
			r#"value="7394376616228""#,
			r#"value="89""#,
		],
	);
	// It is not saved yet, so there is nothing to delete.
	assert!(!html.contains(r#"aria-label="Delete""#), "{html}");
}

#[test]
fn a_day_without_food_has_no_section_for_it() {
	let html = render("home-empty", false, unchanged, |_| {}, "tracker-nav");
	assert!(!html.contains("<h3>Food</h3>"), "{html}");
}

#[test]
fn a_reading_is_checked_before_it_is_saved() {
	let html = render(
		"review",
		true,
		unchanged,
		|tracker| {
			let mut matches = tracker.matches;
			let mentions = parse("1 banana, 2 pots of yogurt, unobtainium").mentions;
			assert_eq!(mentions.len(), 3, "{mentions:?}");
			matches.set(
				mentions
					.into_iter()
					.zip([vec![banana()], vec![yogurt(), banana()], Vec::new()])
					.map(|(mention, candidates)| Match::new(mention, candidates))
					.collect(),
			);
			tracker.open(Screen::Review);
		},
		"Banana, raw",
	);
	assert_all(&html, &["Greek yogurt", "unobtainium", "Log 2 items"]);
}

#[test]
fn recipes_are_listed_and_written() {
	let html = render(
		"recipes",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Recipes),
		"Porridge with banana",
	);
	assert_all(&html, &["1 serving", "breakfast"]);
	let html = render(
		"recipe",
		true,
		unchanged,
		|tracker| {
			let mut recipe = tracker.recipe;
			recipe.set(porridge());
			tracker.open(Screen::RecipeEdit);
		},
		"Edit recipe",
	);
	assert_all(
		&html,
		&[
			"Ingredients",
			"Oats",
			"Greek yogurt",
			"1 ml ≈ 1 g",
			"Servings",
			"Duplicate",
		],
	);
	let html = render(
		"recipes-empty",
		false,
		unchanged,
		|tracker| tracker.open(Screen::Recipes),
		"No recipes yet",
	);
	assert!(html.contains("New recipe"), "{html}");
}

#[test]
fn fasting_warns_before_the_first_time_and_then_counts() {
	let html = render(
		"fasting-new",
		false,
		unchanged,
		|tracker| tracker.open(Screen::Fasting),
		"Before you start",
	);
	assert_all(&html, &["BEAT (UK)", "NEDA (US)", "Not for me"]);
	assert!(!html.contains("Start timer"), "{html}");
	let html = render(
		"fasting",
		false,
		|config| config.food.fasting_acknowledged = true,
		|tracker| {
			let store = tracker.store.peek().clone();
			store
				.start_fast(
					16 * 60,
					zenosyne_core::clock::utc_now() - Duration::hours(5),
				)
				.unwrap();
			tracker.open(Screen::Fasting);
		},
		"Elapsed",
	);
	assert_all(&html, &["remaining", "Target: 16", "End fast"]);
}

#[test]
fn setup_asks_what_the_goal_needs() {
	let html = render(
		"setup",
		false,
		|config| config.food = Settings::default(),
		|tracker| tracker.open(Screen::Setup),
		"Calculate my goal",
	);
	assert_all(
		&html,
		&[
			"Weight, height, birthday and gender",
			"How active are you?",
			"Maintain",
		],
	);
}

/// Every sheet that can lie over a tab.
#[test]
fn every_sheet_can_be_drawn() {
	macro_rules! sheet {
		($name:literal, $ready:literal, $dialog:expr) => {
			render(
				concat!("sheet-", $name),
				true,
				|config| config.food.gender = Some(Gender::NonBinary),
				|tracker| {
					show(tracker, Tab::Settings);
					let make: fn(Tracker) -> Dialog = $dialog;
					let mut dialog = tracker.dialog;
					let made = make(tracker);
					dialog.set(Some(made));
				},
				$ready,
			)
		};
	}
	use you::Field;
	sheet!("weight", "Save", |tracker| Dialog::Weight(tracker.today()));
	let foods = sheet!("foods", "Delete all", |tracker| Dialog::Foods(
		tracker.today()
	));
	assert!(!foods.contains("Copy to today"), "{foods}");
	let earlier = sheet!("foods-earlier", "Copy to today", |tracker| {
		yesterday(tracker);
		Dialog::Foods(tracker.today() - Duration::days(1))
	});
	assert!(earlier.contains("Sort by"), "{earlier}");
	let entry = sheet!("entry", "Delete", |_| Dialog::Entry(Box::new(Entry::new(
		now(),
		banana(),
		1.0,
		Unit::Portion(0),
	))));
	assert_all(&entry, &["Banana, raw", r#"type="time""#]);
	sheet!("goal", "Daily goal", |_| Dialog::Profile(Field::Goal));
	sheet!("level", "Low active", |_| Dialog::Profile(Field::Activity));
	sheet!("rate", "7,700 Cal", |_| Dialog::Profile(Field::Rate));
	sheet!("target", "Healthy range", |_| Dialog::Profile(
		Field::TargetWeight
	));
	sheet!("weights", "Weight history", |_| Dialog::Profile(
		Field::Weights
	));
	sheet!("water-goal", "A day", |_| Dialog::Profile(Field::Water));
	sheet!("reference", "Calorie reference", |_| Dialog::Profile(
		Field::Reference
	));
	sheet!("adjustment", "Daily adjustment", |_| Dialog::Profile(
		Field::Adjustment
	));
	sheet!("macros", "Together 100%", |_| Dialog::Profile(
		Field::Macros
	));
	let explained = sheet!("explained", "step by step", |tracker| Dialog::Energy(
		tracker.today()
	));
	assert_all(
		&explained,
		&[
			"−",
			"starting point",
			"Male equation",
			"Female equation",
			"2023",
		],
	);
	let day = sheet!("energy", "step by step", |tracker| Dialog::Energy(
		tracker.today()
	));
	assert_all(
		&day,
		&[
			"Energy, Today",
			"Maintenance (EER)",
			"Adjusted budget",
			"Chickpea curry",
			"Running, 30 min",
			"310 Cal",
			"Estimated Energy Requirement (EER)",
			"Total daily energy expenditure (TDEE)",
		],
	);
}

#[test]
fn a_days_breakdown_leads_to_its_goal() {
	let open = |tracker: Tracker| {
		let mut dialog = tracker.dialog;
		dialog.set(Some(Dialog::Energy(tracker.today())));
	};
	let html = render("energy-goal", true, unchanged, open, "step by step");
	assert_all(&html, &["Lose weight", "−500 Cal", "Daily adjustment"]);
	assert!(!html.contains("keeps the goal"), "{html}");

	// The day has a goal of its own, from before the profile changed.
	let html = render(
		"energy-kept",
		true,
		unchanged,
		|tracker| {
			let goals = zenosyne_core::food::Goals {
				kcal: 1800.0,
				..Default::default()
			};
			tracker
				.store
				.peek()
				.set_goals(tracker.today(), goals)
				.unwrap();
			let mut dialog = tracker.dialog;
			dialog.set(Some(Dialog::Energy(tracker.today())));
		},
		"keeps the goal",
	);
	assert!(html.contains("1,800 Cal"), "{html}");
	assert!(!html.contains("Daily adjustment"), "{html}");
}

#[test]
fn every_way_to_calculate_a_day_is_explained_and_compared() {
	let html = render(
		"calculation",
		true,
		unchanged,
		|tracker| tracker.open(Screen::Calculation),
		"Compare",
	);
	assert_all(
		&html,
		&[
			"1. A usual day",
			"2. Lose weight",
			"3. Workouts",
			"2023 DRI (EER)",
			"Mifflin–St Jeor",
			"EFSA (Henry)",
			"FAO/WHO/UNU (Schofield)",
			"Your own records",
			// The person's numbers in an equation, and in their records.
			"× 1.375 for activity",
			"from lost weight",
			"Add everything burned",
			"Add only what is extra",
			"Add nothing",
			"of 310 burned",
		],
	);
	assert!(!html.contains("cannot be used"), "{html}");
}

#[test]
fn records_say_what_they_still_need() {
	let html = render(
		"calculation-new",
		false,
		|config| config.food.method = Method::Records,
		|tracker| {
			let weight = Weight {
				date: tracker.today(),
				kg: 80.0,
			};
			tracker.store.peek().put_weight(weight).unwrap();
			tracker.open(Screen::Calculation);
		},
		"There are 0 and 1.",
	);
	assert_all(
		&html,
		&[
			"Until then, the 2023 equations count.",
			"chosen",
			"in use for now",
		],
	);
}

#[test]
fn equations_for_adults_cannot_be_chosen_before_19() {
	let html = render(
		"calculation-young",
		true,
		|config| {
			let today = crate::day::today(&config.calendar);
			config.food.birthday = Some(today - Duration::days(16 * 366));
		},
		|tracker| tracker.open(Screen::Calculation),
		"For adults from 19 years.",
	);
	assert_eq!(
		html.matches("For adults from 19 years.").count(),
		4,
		"{html}"
	);
}

#[test]
fn the_calculation_works_without_a_profile() {
	let html = render(
		"calculation-blank",
		false,
		|config| config.food = Settings::default(),
		|tracker| tracker.open(Screen::Calculation),
		"are needed first",
	);
	assert!(html.contains("Mifflin–St Jeor"), "{html}");
	assert!(!html.contains("Compare: budget"), "{html}");
}

#[test]
fn the_breakdown_follows_the_chosen_calculation() {
	let open = |tracker: Tracker| {
		// As after choosing it.
		let store = tracker.store.peek().clone();
		store
			.refresh_goals(&tracker.settings(), tracker.today())
			.unwrap();
		let mut dialog = tracker.dialog;
		dialog.set(Some(Dialog::Energy(tracker.today())));
	};
	let html = render(
		"energy-mifflin",
		true,
		|config| {
			config.food.method = Method::Mifflin;
			config.food.workouts = Workouts::Included;
		},
		open,
		"step by step",
	);
	assert_all(
		&html,
		&[
			"At rest",
			"Activity: × 1.375",
			"Already in maintenance",
			"−310 Cal",
		],
	);
	assert!(!html.contains("keeps the goal"), "{html}");
	let html = render(
		"energy-records",
		true,
		|config| config.food.method = Method::Records,
		open,
		"step by step",
	);
	assert_all(&html, &["logged days", "a week, over", "A usual day"]);
	assert!(!html.contains("keeps the goal"), "{html}");
}

#[test]
fn eating_more_than_the_budget_is_said_and_shown() {
	let html = render(
		"home-over",
		true,
		unchanged,
		|tracker| {
			let feast = food("Feast", Source::Custom, [400.0, 40.0, 20.0, 10.0]);
			let entry = Entry::new(now(), feast, 600.0, Unit::Gram);
			tracker.store.peek().put_entries(&[entry], None).unwrap();
		},
		"Calories over",
	);
	assert!(html.contains(r#"data-over="true""#), "{html}");
}

//! Metrics read out of a database filled the way the app fills it.

use std::path::PathBuf;

use chrono::{Days, NaiveDate, NaiveTime, TimeZone, Utc};

use super::habits::{self, HabitRule};
use super::*;
use crate::food::{Drink, Entry, Food, Meal, Nutrients, Unit as Portion, Workout};
use crate::habits::{Habit, Kind as HabitKind, Library, Mark, Status, store::Storage};
use crate::screen_time::report::{AppDay, Day as ScreenDay};
use crate::screen_time::store::{Delivery, record};

struct Fixture {
	_directory: tempfile::TempDir,
	path: PathBuf,
}

impl Fixture {
	fn new() -> Self {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("tasks.db");
		Self {
			_directory: directory,
			path,
		}
	}

	fn reader(&self, today: u32) -> Reader {
		Reader::recent(&self.path, day(today)).unwrap()
	}

	fn values(&self, key: &str, today: u32) -> Vec<(u32, f64)> {
		use chrono::Datelike;
		self.reader(today)
			.samples(&key.into())
			.unwrap()
			.iter()
			.map(|sample| (sample.date.day(), sample.value))
			.collect()
	}

	fn food(&self) -> crate::food::Store {
		crate::food::Store::at(&self.path)
	}

	fn eat(&self, date: u32, protein: f64) {
		let food = Food {
			name: "Lentils".into(),
			per_100: Nutrients {
				protein: Some(protein),
				..Default::default()
			},
			..Default::default()
		};
		let entry = Entry::new(
			(day(date), NaiveTime::MIN),
			Meal::Lunch,
			food,
			100.0,
			Portion::Gram,
		);
		self.food().put_entries(&[entry], None).unwrap();
	}

	/// Minutes in one app on each day, measured to its end up to `today`.
	fn phone(&self, device: &str, today: u32, minutes: &[(u32, u64)]) {
		let days = minutes
			.iter()
			.map(|(date, minutes)| {
				let mut one = ScreenDay {
					date: day(*date),
					unlocks: 10,
					..Default::default()
				};
				for (package, ms) in [("com.feed", minutes * 60_000), ("com.mail", 60_000)] {
					let app = AppDay {
						ms,
						opens: u32::from(ms > 0),
						hours: Vec::new(),
					};
					one.apps.insert(package.into(), app);
				}
				one
			})
			.collect();
		let delivery = Delivery {
			device: device.into(),
			today: day(today),
			days,
			labels: [("com.feed".to_owned(), "Feed".to_owned())].into(),
		};
		record(&self.path, &delivery).unwrap();
	}

	fn habits(&self, habits: Vec<Habit>) {
		let (storage, mut library) = Storage::load(Some(self.path.clone())).unwrap();
		library.habits = habits;
		storage.save(&library).unwrap();
	}

	fn sql(&self, sql: &str) {
		crate::task_db::Database::open(&self.path)
			.unwrap()
			.connection()
			.execute_batch(sql)
			.unwrap();
	}
}

fn day(number: u32) -> NaiveDate {
	NaiveDate::from_ymd_opt(2030, 5, number).unwrap()
}

fn target(metric: &str, window: Window, rule: Rule, unit: Unit, success: Success) -> Target {
	Target {
		metric: metric.into(),
		window,
		agg: Agg::Sum,
		rule,
		unit,
		success,
	}
}

#[test]
fn food_is_known_on_the_days_something_was_eaten() {
	let fixture = Fixture::new();
	fixture.eat(1, 20.0);
	fixture.eat(1, 10.0);
	fixture.eat(4, 0.0);
	let drink = Drink {
		id: "d".into(),
		date: day(2),
		time: NaiveTime::MIN,
		ml: 250.0,
	};
	fixture.food().put_drink(&drink).unwrap();
	assert_eq!(fixture.values("food.protein", 5), [(1, 30.0), (4, 0.0)]);
	assert_eq!(fixture.values("food.fiber", 5), [(1, 0.0), (4, 0.0)]);
	assert_eq!(
		fixture.values("food.water", 5),
		[(1, 0.0), (2, 250.0), (4, 0.0)]
	);
	assert!(fixture.values("food.exercise", 5).is_empty());
	let workout = Workout {
		id: "w".into(),
		date: day(3),
		time: NaiveTime::MIN,
		code: "custom".into(),
		name: "Run".into(),
		minutes: 25.0,
		kcal: 200.0,
	};
	fixture.food().put_workout(&workout, None).unwrap();
	assert_eq!(
		fixture.values("food.exercise", 5),
		[(3, 25.0), (4, 0.0), (5, 0.0)]
	);
}

/// "Be under 200 lb", through the Food Tracker's own weights.
#[test]
fn a_weight_logged_in_the_food_tracker_reaches_a_goal() {
	let fixture = Fixture::new();
	for (date, lb) in [(1, 205.0), (6, 201.0), (9, 199.0)] {
		let weight = crate::food::Weight {
			date: day(date),
			kg: lb / crate::units::LB_PER_KG,
		};
		fixture.food().put_weight(weight).unwrap();
	}
	let goal = Target {
		metric: MetricKey::weight(),
		rule: Rule::new(Comparison::Below, 200.0),
		unit: Unit::Pound,
		..Target::default()
	};
	let results = fixture
		.reader(20)
		.results(&goal, None, None)
		.unwrap()
		.unwrap();
	assert!(results.reached);
	assert_eq!(results.first_met, Some(Period::day(day(9))));
	assert_eq!(results.summary(&goal), "199 lb");
	let latest = fixture
		.reader(20)
		.latest(&MetricKey::weight(), day(8))
		.unwrap()
		.unwrap();
	assert_eq!(latest.0, day(6));
}

/// "0 minutes of an app a week", over two phones.
#[test]
fn an_apps_time_adds_up_over_phones_and_a_day_without_it_is_zero() {
	let fixture = Fixture::new();
	let used: Vec<(u32, u64)> = (1..=15)
		.map(|date| (date, u64::from(date == 2) * 5))
		.collect();
	fixture.phone("pixel", 15, &used);
	fixture.phone("tablet", 15, &[(3, 7)]);
	let values = fixture.values("screen.app:com.feed", 15);
	assert_eq!(&values[..4], [(1, 0.0), (2, 5.0), (3, 7.0), (4, 0.0)]);
	assert_eq!(values.len(), 15);
	assert!(
		fixture.values("screen.site:example.com", 15).is_empty(),
		"nothing counted websites"
	);
	let goal = target(
		"screen.app:com.feed",
		Window::Week,
		Rule::new(Comparison::AtMost, 0.0),
		Unit::Minute,
		Success::in_a_row(1),
	);
	let results = fixture
		.reader(15)
		.results(&goal, Some(day(1)), None)
		.unwrap()
		.unwrap();
	let states: Vec<_> = results.periods.iter().map(|one| one.state).collect();
	assert_eq!(states, [State::Missed, State::Met, State::InProgress]);
	assert!(results.reached);
	let metric = fixture
		.reader(15)
		.metric(&"screen.app:com.feed".into())
		.unwrap()
		.unwrap();
	assert_eq!(metric.name, "Feed");
}

/// "150 g of protein, give or take 15, each day".
#[test]
fn a_protein_goal_counts_the_days_it_was_met() {
	let fixture = Fixture::new();
	for (date, protein) in [(1, 150.0), (2, 140.0), (3, 190.0), (5, 160.0)] {
		fixture.eat(date, protein);
	}
	let goal = target(
		"food.protein",
		Window::Day,
		Rule::near(150.0, 15.0),
		Unit::Gram,
		Success::often(5, 7),
	);
	let results = fixture
		.reader(7)
		.results(&goal, Some(day(1)), None)
		.unwrap()
		.unwrap();
	assert_eq!(results.recent_met, 3);
	assert_eq!(results.count(State::Missed), 1);
	assert_eq!(results.count(State::Unknown), 2);
	assert!(!results.reached);
	assert_eq!(results.progress, Some(0.6));
}

#[test]
fn work_is_split_at_midnight_and_known_from_the_first_session() {
	let fixture = Fixture::new();
	let local = |date, hour, minute| {
		crate::calendar::at_clock(day(date), hour, minute)
			.to_utc()
			.to_rfc3339()
	};
	fixture.sql(&format!(
		"INSERT INTO work_sessions (id,task_id,task_title,started_at,stopped_at,position) VALUES ('a',1,'Write','{}','{}',0);
		 INSERT INTO work_distractions (id,block_calendar_id,block_event_id,minutes,recorded_at,position) VALUES ('b','c','e',5,'{}',0);",
		local(1, 23, 30),
		local(2, 0, 45),
		local(2, 0, 10),
	));
	assert_eq!(
		fixture.values("work.tracked", 3),
		[(1, 30.0), (2, 45.0), (3, 0.0)]
	);
	assert_eq!(fixture.values("work.distracted", 3), [(1, 0.0), (2, 5.0)]);
}

#[test]
fn the_catalog_lists_what_there_is_and_deleted_things_are_gone() {
	let fixture = Fixture::new();
	fixture.phone("pixel", 2, &[(1, 5)]);
	let mut run = Habit::new("run", "Run");
	run.set_value(day(1), Some(3.5));
	run.measure = Some(crate::habits::Measure {
		unit: "miles".into(),
		target: None,
		days: 1,
	});
	fixture.habits(vec![run]);
	let store = Store::at(&fixture.path);
	let pages = Definition::new("Pages", Unit::parse("pages"), Kind::Flow, Better::Higher);
	store.put_definition(&pages).unwrap();
	let reader = fixture.reader(2);
	let catalog = reader.catalog().unwrap();
	let named = |name: &str| {
		catalog
			.iter()
			.find(|metric| metric.name == name)
			.unwrap_or_else(|| panic!("no metric is called {name}"))
	};
	assert_eq!(named("Weight").unit, Unit::Kilogram);
	assert_eq!(named("Protein").group, Group::Food);
	assert_eq!(named("Run").unit, Unit::Mile);
	assert_eq!(named("Feed").key.as_str(), "screen.app:com.feed");
	assert_eq!(named("Pages").key, pages.key());
	assert_eq!(fixture.values("habit:run", 2), [(1, 3.5)]);
	for metric in &catalog {
		assert_eq!(
			reader.metric(&metric.key).unwrap().as_ref(),
			Some(metric),
			"{} is the same looked up alone",
			metric.key
		);
	}
	for gone in [
		"habit:gone",
		"custom:gone",
		"screen.group:9",
		"newer.thing",
		"newer:x",
	] {
		assert_eq!(reader.metric(&gone.into()).unwrap(), None);
		assert!(reader.samples(&gone.into()).unwrap().is_empty());
	}
}

fn rule(metric: &str, rule: Rule, unit: Unit) -> HabitRule {
	HabitRule {
		target: target(metric, Window::Day, rule, unit, Success::default()),
		since: Some(day(1)),
	}
}

#[test]
fn a_rule_marks_a_habits_days_and_a_mark_by_hand_wins() {
	let fixture = Fixture::new();
	for (date, protein) in [(1, 150.0), (2, 90.0), (4, 160.0), (5, 20.0)] {
		fixture.eat(date, protein);
	}
	let mut lift = Habit::new("protein", "Protein");
	lift.marks.insert(day(2), Mark::Yes);
	fixture.habits(vec![lift]);
	Store::at(&fixture.path)
		.set_habit_rule(
			"protein",
			Some(&rule(
				"food.protein",
				Rule::new(Comparison::AtLeast, 150.0),
				Unit::Gram,
			)),
		)
		.unwrap();
	let noon = Utc.from_utc_datetime(&day(5).and_hms_opt(12, 0, 0).unwrap());
	let _clock = crate::clock::freeze(noon);
	let (storage, mut library) = Storage::load(Some(fixture.path.clone())).unwrap();
	let status = |library: &Library, today: u32| -> Vec<Status> {
		let computed = library.habits[0].compute(day(today));
		(1..=5).map(|date| computed.status(day(date))).collect()
	};
	use Status::{No, Unknown, Yes};
	assert_eq!(status(&library, 5), [Yes, Yes, Unknown, Yes, Unknown]);
	// Once the day is over without more, it was a miss.
	assert_eq!(status(&library, 6), [Yes, Yes, Unknown, Yes, No]);

	// Clicking overrules it, and clicking through leaves it to the rule again.
	let habit = &mut library.habits[0];
	habit.toggle(day(1), Yes);
	assert_eq!(habit.marks.get(&day(1)), Some(&Mark::No));
	habit.toggle(day(1), No);
	assert_eq!(habit.marks.get(&day(1)), None);
	assert_eq!(habit.compute(day(5)).status(day(1)), Yes);
	// Saving a day as it is does not make it the hand's.
	let entry = habit.entry(day(4));
	habit.set_entry(day(4), entry);
	assert!(!habit.marks.contains_key(&day(4)));

	// The rule's marks are never saved.
	storage.save(&library).unwrap();
	Store::at(&fixture.path)
		.set_habit_rule("protein", None)
		.unwrap();
	let (_, library) = Storage::load(Some(fixture.path.clone())).unwrap();
	assert_eq!(library.habits[0].marks.len(), 1);
	assert_eq!(library.habits[0].measured, None);
}

#[test]
fn a_habit_to_avoid_slips_on_the_days_its_rule_is_broken() {
	let fixture = Fixture::new();
	fixture.phone("pixel", 5, &[(1, 0), (2, 12), (4, 0), (5, 0)]);
	let mut feed = Habit::new("feed", "No feed");
	feed.kind = HabitKind::No;
	feed.created = Some(day(1));
	fixture.habits(vec![feed]);
	let no_feed = rule(
		"screen.app:com.feed",
		Rule::new(Comparison::AtMost, 0.0),
		Unit::Minute,
	);
	Store::at(&fixture.path)
		.set_habit_rule("feed", Some(&no_feed))
		.unwrap();
	let mut library: Library =
		crate::task_db::read_document(&fixture.path, crate::task_db::keys::HABITS)
			.unwrap()
			.unwrap();
	habits::apply(&fixture.path, &mut library, day(5)).unwrap();
	let computed = library.habits[0].compute(day(5));
	let statuses: Vec<_> = (1..=5).map(|date| computed.status(day(date))).collect();
	assert_eq!(
		statuses,
		[
			Status::Clean,
			Status::Slipped(1),
			Status::Unknown,
			Status::Clean,
			Status::Unknown
		],
		"a day without a measurement is not a success either"
	);
}

#[test]
fn what_a_rule_reads_tells_the_habits_to_look_again() {
	let fixture = Fixture::new();
	fixture.habits(vec![Habit::new("protein", "Protein")]);
	let counters = || crate::local_changes::read(&fixture.path).unwrap();
	let before = counters();
	fixture.eat(1, 10.0);
	assert_eq!(counters().habits, before.habits, "no rule reads it");
	assert_ne!(counters().metrics, before.metrics);
	let store = Store::at(&fixture.path);
	let rule = rule("food.protein", Rule::default(), Unit::Gram);
	store.set_habit_rule("protein", Some(&rule)).unwrap();
	let before = counters();
	fixture.eat(1, 10.0);
	assert_ne!(counters().habits, before.habits);
}

#[test]
fn a_reader_only_goes_back_as_far_as_it_is_asked() {
	let fixture = Fixture::new();
	fixture.eat(1, 10.0);
	fixture.eat(9, 20.0);
	Store::at(&fixture.path).put_weight(day(1), 80.0).unwrap();
	let reader = Reader::open(&fixture.path, day(9) - Days::new(2), day(9)).unwrap();
	assert_eq!(
		reader.first_day(&"food.protein".into()).unwrap(),
		Some(day(9))
	);
	assert_eq!(
		reader.first_day(&MetricKey::weight()).unwrap(),
		Some(day(1)),
		"the last reading counts however old it is"
	);
}

#[test]
fn workouts_and_steps_can_be_goals() {
	use crate::fitness::steps::StepDay;
	let fixture = Fixture::new();
	let store = crate::fitness::Store::at(&fixture.path);
	let workout = |number: u32, activity: &str, km: f64| crate::fitness::Workout {
		activity: activity.into(),
		date: day(number),
		distance_m: km * 1000.0,
		energy_kcal: 300.0,
		..crate::fitness::Workout::new(
			activity,
			day(number).and_hms_opt(9, 0, 0).unwrap().and_utc(),
			chrono::Duration::minutes(30),
		)
	};
	for workout in [
		workout(1, "running", 5.0),
		workout(1, "cycling", 12.0),
		workout(3, "running", 6.0),
	] {
		store.put(&workout, None).unwrap();
	}
	assert_eq!(
		fixture.values("fitness.distance", 4),
		[(1, 17.0), (2, 0.0), (3, 6.0), (4, 0.0)]
	);
	assert_eq!(
		fixture.values("fitness.distance:running", 3),
		[(1, 5.0), (2, 0.0), (3, 6.0)]
	);
	assert_eq!(fixture.values("fitness.workouts", 1), [(1, 2.0)]);
	assert_eq!(fixture.values("fitness.duration:cycling", 1), [(1, 30.0)]);
	// They are exercise in the food diary too.
	assert_eq!(fixture.values("food.exercise", 1), [(1, 60.0)]);
	assert_eq!(fixture.values("food.burned", 1), [(1, 600.0)]);
	let diary = fixture.food().day(day(1), None).unwrap();
	assert!(diary.workouts.is_empty() && !diary.is_empty());
	assert!(
		diary
			.recorded
			.iter()
			.any(|workout| workout.name == "Running")
	);

	let mut steps = StepDay::new(day(2));
	steps.steps = 8000;
	store.put_steps("pixel", &[steps]).unwrap();
	assert_eq!(fixture.values("fitness.steps", 4), [(2, 8000.0)]);

	let reader = Reader::recent(&fixture.path, day(4)).unwrap();
	let catalog = reader.catalog().unwrap();
	let named = |name: &str| catalog.iter().any(|metric| metric.name == name);
	assert!(named("Running (distance)") && named("Steps") && !named("Hiking (distance)"));
}

/// The days kept for a measurement, straight from its table.
fn kept(fixture: &Fixture, key: &str) -> Vec<(u32, f64)> {
	use chrono::Datelike;
	Store::at(&fixture.path)
		.read(|db| followed::days(db, &key.into(), day(1), day(31)))
		.unwrap()
		.into_iter()
		.map(|sample| (sample.date.day(), sample.value))
		.collect()
}

fn follow(fixture: &Fixture, habit: &str, key: &str, unit: Unit) {
	Store::at(&fixture.path)
		.set_habit_rule(habit, Some(&rule(key, Rule::default(), unit)))
		.unwrap();
}

#[test]
fn a_distance_followed_is_kept_apart_from_the_workouts() {
	let fixture = Fixture::new();
	let store = crate::fitness::Store::at(&fixture.path);
	let workout = |number: u32, km: f64| crate::fitness::Workout {
		date: day(number),
		distance_m: km * 1000.0,
		..crate::fitness::Workout::new(
			"walking",
			day(number).and_hms_opt(9, 0, 0).unwrap().and_utc(),
			chrono::Duration::minutes(30),
		)
	};
	let (first, mut second) = (workout(1, 3.0), workout(3, 5.0));
	for one in [&first, &second] {
		store.put(one, None).unwrap();
	}
	assert_eq!(fixture.values("fitness.distance", 3).len(), 3);
	assert!(
		kept(&fixture, "fitness.distance").is_empty(),
		"nothing follows it"
	);

	follow(&fixture, "walk", "fitness.distance", Unit::Kilometer);
	let walked = [(1, 3.0), (2, 0.0), (3, 5.0)];
	assert_eq!(fixture.values("fitness.distance", 3), walked);
	assert_eq!(kept(&fixture, "fitness.distance"), walked);
	// A workout put right changes the day it is of.
	second.distance_m = 4000.0;
	store.put(&second, None).unwrap();
	assert_eq!(
		fixture.values("fitness.distance", 3),
		[(1, 3.0), (2, 0.0), (3, 4.0)]
	);
	// What is read is what is kept, not the workouts.
	fixture.sql("UPDATE measurement_days SET value=9 WHERE date='2030-05-01'");
	assert_eq!(fixture.values("fitness.distance", 3)[0], (1, 9.0));
}

#[test]
fn a_measurement_outlives_the_group_it_was_of() {
	let fixture = Fixture::new();
	fixture.phone("pixel", 3, &[(1, 10), (2, 20), (3, 5)]);
	let mut config: crate::config::Config =
		crate::settings::load(&fixture.path, |_| {}).unwrap().value;
	let before = config.clone();
	let group = config.screen_time.add_group("Social", 1);
	let social = config.screen_time.group_mut(group).unwrap();
	social.apps.push("com.feed".into());
	crate::settings::save(&fixture.path, &before, &config).unwrap();
	let key = format!("screen.group:{group}");
	follow(&fixture, "less", &key, Unit::Minute);
	assert_eq!(fixture.values(&key, 3), [(1, 10.0), (2, 20.0), (3, 5.0)]);

	crate::settings::save(&fixture.path, &config, &before).unwrap();
	fixture.phone("pixel", 4, &[(1, 10), (2, 20), (3, 5), (4, 50)]);
	let reader = fixture.reader(4);
	let metric = reader.metric(&key.as_str().into()).unwrap().unwrap();
	assert_eq!(
		(metric.name.as_str(), metric.group),
		("Social", Group::ScreenTime)
	);
	assert_eq!(fixture.values(&key, 4), [(1, 10.0), (2, 20.0), (3, 5.0)]);
	let listed = followed::list(&reader, &before.projects).unwrap();
	assert!(listed[0].ended);
	assert_eq!(listed[0].source(), "Screen time, no longer recorded");
}

#[test]
fn the_list_says_what_each_measurement_is_used_for() {
	let fixture = Fixture::new();
	fixture.eat(1, 120.0);
	fixture.habits(vec![Habit::new("protein", "Eat enough")]);
	let store = Store::at(&fixture.path);
	follow(&fixture, "protein", "food.protein", Unit::Gram);
	store.put_weight(day(1), 90.0).unwrap();
	let mut projects = crate::config::ProjectsSettings::default();
	let goal = projects
		.add_goal(crate::config::PERSONAL_AREA, "Health".into())
		.unwrap();
	let id = projects
		.add_objective(crate::config::PERSONAL_AREA, goal, "Lighter".into())
		.unwrap();
	let under = MeasurementRule::new(
		target(
			"body.weight",
			Window::Day,
			Rule::new(Comparison::Below, 80.0),
			Unit::Kilogram,
			Success::default(),
		),
		None,
		day(1),
	);
	store.put_rule(&under).unwrap();
	projects
		.objective_mut(id)
		.unwrap()
		.measure_by(&under, day(1));
	let steps = Definition::new("Stairs", Unit::default(), Kind::Flow, Better::Higher);
	store.put_definition(&steps).unwrap();

	let list = || followed::list(&fixture.reader(1), &projects).unwrap();
	let listed: Vec<_> = list()
		.into_iter()
		.map(|one| {
			let used: Vec<_> = one.used_by.iter().map(Use::label).collect();
			(one.metric.name.clone(), used.join(", "), one.value())
		})
		.collect();
	assert_eq!(
		listed,
		[
			(
				"Protein".to_owned(),
				"Habit: Eat enough".to_owned(),
				Some("120 g".to_owned())
			),
			(
				"Weight".into(),
				"Objective: Lighter".into(),
				Some("90 kg".into())
			),
			("Stairs".into(), String::new(), None),
		]
	);
	let weight = &list()[1];
	assert!(weight.chart(day(1)).is_none(), "one value is no line");
	assert_eq!(weight.last(5, day(1)).len(), 1);
	assert!(weight.reading("heavy", day(1).into()).is_err());
	// Following nothing is no reason to forget it, until it is taken off.
	store.set_habit_rule("protein", None).unwrap();
	let unused: Vec<_> = list().into_iter().filter(|one| !one.in_use()).collect();
	assert_eq!(unused.len(), 2);
	assert!(unused.iter().all(Measurement::can_be_removed));
	store.delete_measurement(&"food.protein".into()).unwrap();
	assert_eq!(list().len(), 2);
	assert_eq!(fixture.values("food.protein", 1), [(1, 120.0)]);
}

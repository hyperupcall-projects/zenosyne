//! Three months of made-up numbers, for tests of the screens that show them.
//! Both apps' tests include this file. It writes only to the database it is
//! given, which has to be a test's own.

use std::path::Path;

use chrono::{Days, NaiveDate, NaiveTime};
use zenosyne_core::fitness::{Store as FitnessStore, Workout};
use zenosyne_core::food::{Drink, Entry, Food, Nutrients, Store as FoodStore, Unit as Portion};
use zenosyne_core::habits::{Habit, Mark, store::Storage};
use zenosyne_core::metrics::{Better, Definition, Kind, Reading, Store, Unit};
use zenosyne_core::screen_time::report::{AppDay, Day as ScreenDay};
use zenosyne_core::screen_time::store::{Delivery, record};

/// How many days there is something for.
const DAYS: u64 = 90;

/// A number from 0 to 1 that is the same every time for the same day.
fn wobble(back: u64, kind: u64) -> f64 {
	let mixed = (back * 7919 + kind * 104_729 + 13).wrapping_mul(2_654_435_761) % 1000;
	mixed as f64 / 1000.0
}

pub fn fill(path: &Path, today: NaiveDate) {
	let store = Store::at(path);
	let food = FoodStore::at(path);
	let fitness = FitnessStore::at(path);
	let pages = Definition::new(
		"Pages read",
		Unit::parse("pages"),
		Kind::Flow,
		Better::Higher,
	);
	store.put_definition(&pages).unwrap();
	let mut entries = Vec::new();
	let mut screen = Vec::new();
	let mut stretch = Habit::new("stretch", "Stretch");
	for back in (0..DAYS).rev() {
		let day = today - Days::new(back);
		let through = (DAYS - back) as f64 / DAYS as f64;
		if back % 3 != 1 {
			let kg = 92.0 - 5.0 * through + 0.9 * wobble(back, 1);
			store.put_weight(day, kg).unwrap();
		}
		if back % 2 == 0 {
			let at = day.and_time(NaiveTime::from_hms_opt(21, 0, 0).unwrap());
			let read = (10.0 + 30.0 * wobble(back, 2)).round();
			store
				.put_reading(&Reading::new(pages.key(), at, read))
				.unwrap();
		}
		// Now and then a day is not written down at all.
		if back % 11 != 5 {
			let eaten = Food {
				name: "Everything".into(),
				per_100: Nutrients {
					kcal: Some(1700.0 + 600.0 * wobble(back, 3)),
					protein: Some(80.0 + 60.0 * wobble(back, 4)),
					carbs: Some(170.0 + 70.0 * wobble(back, 5)),
					fat: Some(50.0 + 30.0 * wobble(back, 6)),
					fiber: Some(18.0 + 14.0 * wobble(back, 7)),
					..Default::default()
				},
				..Default::default()
			};
			let noon = NaiveTime::from_hms_opt(12, 0, 0).unwrap();
			entries.push(Entry::new((day, noon), eaten, 100.0, Portion::Gram));
			food.put_drink(&Drink {
				id: format!("drink-{back}"),
				date: day,
				time: noon,
				ml: 1200.0 + 1200.0 * wobble(back, 8),
			})
			.unwrap();
		}
		if wobble(back, 9) > 0.55 {
			let start = zenosyne_core::calendar::at_clock(day, 18, 0).to_utc();
			let minutes = (20.0 + 30.0 * wobble(back, 10)).round() as i64;
			let mut run = Workout::new("running", start, chrono::Duration::minutes(minutes));
			run.id = format!("run-{back}");
			run.energy_kcal = 250.0;
			fitness.put(&run, None).unwrap();
		}
		if wobble(back, 11) > 0.3 {
			stretch.marks.insert(day, Mark::Yes);
		}
		let mut phone = ScreenDay {
			date: day,
			unlocks: (30.0 + 40.0 * wobble(back, 12)) as u32,
			..Default::default()
		};
		for (package, most) in [("com.feed", 80.0), ("com.mail", 25.0), ("com.maps", 40.0)] {
			let minutes = most * wobble(back, most as u64) * (1.4 - through * 0.6);
			let app = AppDay {
				ms: (minutes * 60_000.0) as u64,
				opens: (minutes / 4.0) as u32,
				hours: Vec::new(),
			};
			phone.apps.insert(package.into(), app);
		}
		screen.push(phone);
	}
	food.put_entries(&entries, None).unwrap();
	record(
		path,
		&Delivery {
			device: "phone".into(),
			today,
			days: screen,
			labels: [("com.feed".to_owned(), "Feed".to_owned())].into(),
		},
	)
	.unwrap();
	let (storage, mut library) = Storage::load(Some(path.to_path_buf())).unwrap();
	library.habits = vec![stretch];
	storage.save(&library).unwrap();
	let database = rusqlite::Connection::open(path).unwrap();
	for back in 0..DAYS {
		let day = today - Days::new(back);
		let start = zenosyne_core::calendar::at_clock(day, 9, 0).to_utc();
		let minutes = (100.0 + 200.0 * wobble(back, 14)) as i64;
		let stop = start + chrono::Duration::minutes(minutes);
		database
			.execute(
				"INSERT INTO work_sessions (id,task_id,task_title,started_at,stopped_at,position) VALUES (?1,1,'Write',?2,?3,?4)",
				(format!("work-{back}"), start.to_rfc3339(), stop.to_rfc3339(), back as i64),
			)
			.unwrap();
	}
}

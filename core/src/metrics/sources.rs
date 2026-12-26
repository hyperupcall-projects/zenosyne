//! Where each metric's values come from.
//!
//! Each source is read from the table its feature keeps, and turned into
//! samples. For a measurement something follows, that happens once, and what
//! it came to is kept apart from the feature (see [`super::followed`]); the
//! rest are read here directly. What makes a day known differs, and every
//! source says so where it is read. A day that is known and has nothing in it
//! is a zero; one that is not has no sample.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use chrono::{DateTime, Days, Local, NaiveDate, Utc};

use super::catalog::{
	self, Better, FITNESS_ACTIVE, FITNESS_ASCENT, FITNESS_DISTANCE, FITNESS_DURATION,
	FITNESS_ENERGY, FITNESS_STEPS, FITNESS_WORKOUTS, FOOD_BURNED, FOOD_EXERCISE, FOOD_FASTING,
	FOOD_WATER, Group, Kind, Metric, SLEEP_DURATION, WORK_DISTRACTED, WORK_TRACKED,
};
use super::series::{Sample, by_day, total};
use super::{
	Agg, Bucket, Definition, MetricKey, Period, Point, Result, Results, Target, Unit, followed,
	store,
};
use crate::fitness::steps::StepDay;
use crate::fitness::{Activities, Workout};
use crate::food::diary::{Day as FoodDay, Fast};
use crate::food::{Nutrient, Store as FoodStore};
use crate::habits::Library;
use crate::screen_time::report::package_label;
use crate::screen_time::store::{self as screen_store, Measured};
use crate::task_db::{Database, keys};

/// How far back anything is read when nothing says so. The start of an
/// objective or a chart usually does.
pub const HISTORY: Days = Days::new(3 * 366);

const APP: &str = "screen.app";
const APP_OPENS: &str = "screen.app_opens";
const SITE: &str = "screen.site";
const GROUP: &str = "screen.group";
const GROUP_OPENS: &str = "screen.group_opens";
const HABIT: &str = "habit";
const HABIT_TIMES: &str = "habit_times";
const HABIT_STRENGTH: &str = "habit_strength";

/// Reads metrics out of one database, each source once.
///
/// It can take a while with years of data, so it belongs on a worker thread.
pub struct Reader {
	path: PathBuf,
	database: RefCell<Database>,
	today: NaiveDate,
	/// Nothing before it is read.
	since: NaiveDate,
	settings: crate::config::Config,
	definitions: Vec<Definition>,
	/// Every measurement followed, by its own row.
	known: BTreeMap<MetricKey, followed::Row>,
	/// The ones whose values are kept apart from what recorded them.
	recorded: HashSet<MetricKey>,
	habits: OnceCell<Library>,
	food: OnceCell<Vec<(NaiveDate, FoodDay)>>,
	exercise: OnceCell<Vec<Workout>>,
	screen: OnceCell<Vec<Measured>>,
	samples: RefCell<HashMap<MetricKey, Rc<[Sample]>>>,
}

fn text(error: impl std::fmt::Display) -> String {
	error.to_string()
}

/// Minutes between two moments on each local day they touch, split at
/// midnight.
fn minutes_by_day(from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<(NaiveDate, f64)> {
	let mut days = Vec::new();
	let mut at = from;
	while at < to {
		let date = at.with_timezone(&Local).date_naive();
		let midnight = date.succ_opt().map_or(to, |next| {
			crate::calendar::local_time(next.and_time(chrono::NaiveTime::MIN)).to_utc()
		});
		// A clock set back or a damaged date must not loop forever.
		let end = if midnight > at { midnight.min(to) } else { to };
		days.push((date, (end - at).as_seconds_f64() / 60.0));
		at = end;
	}
	days
}

/// One sample for every day from the first of `days` to `today`, zero where it
/// has none. For a log that is known from its first entry on.
fn from_the_first_on(days: BTreeMap<NaiveDate, f64>, today: NaiveDate) -> Vec<Sample> {
	let Some(first) = days.keys().next().copied() else {
		return Vec::new();
	};
	first
		.iter_days()
		.take_while(|date| *date <= today)
		.map(|date| Sample::day(date, days.get(&date).copied().unwrap_or(0.0)))
		.collect()
}

impl Reader {
	/// Opens the database at `path`, to read from `since` to `today`. What is
	/// followed is brought up to date first.
	pub fn open(path: &Path, since: NaiveDate, today: NaiveDate) -> Result<Self> {
		// The days as they last were are better than none.
		if let Err(error) = followed::refresh(path, today) {
			log::warn!("the measurements could not be brought up to date: {error}");
		}
		let mut reader = Self::records(path, since, today)?;
		let database = reader.database.get_mut();
		reader.recorded = followed::recorded(database.connection())?;
		Ok(reader)
	}

	/// Reads what the parts of the app recorded, and nothing kept apart from
	/// that.
	pub(super) fn records(path: &Path, since: NaiveDate, today: NaiveDate) -> Result<Self> {
		let settings = crate::settings::load(path, |_| {}).map_err(text)?.value;
		let mut database = Database::open(path)?;
		let known = followed::rows(database.connection())?;
		let definitions = store::definitions(&known);
		Ok(Self {
			path: path.to_owned(),
			database: RefCell::new(database),
			today,
			since: since.min(today),
			settings,
			definitions,
			known,
			recorded: HashSet::new(),
			habits: OnceCell::new(),
			food: OnceCell::new(),
			exercise: OnceCell::new(),
			screen: OnceCell::new(),
			samples: RefCell::default(),
		})
	}

	/// [`Self::open`], reading as far back as [`HISTORY`].
	pub fn recent(path: &Path, today: NaiveDate) -> Result<Self> {
		Self::open(path, today - HISTORY, today)
	}

	pub fn today(&self) -> NaiveDate {
		self.today
	}

	pub(super) fn with<T>(
		&self,
		read: impl FnOnce(&rusqlite::Connection) -> Result<T>,
	) -> Result<T> {
		read(self.database.borrow_mut().connection())
	}

	/// The measurements something follows, or once did.
	pub(super) fn followed(&self) -> impl Iterator<Item = &MetricKey> {
		self.known.keys()
	}

	pub(super) fn habit_name(&self, id: &str) -> Result<Option<String>> {
		Ok(self.library()?.habit(id).map(|habit| habit.name.clone()))
	}

	fn library(&self) -> Result<&Library> {
		if let Some(library) = self.habits.get() {
			return Ok(library);
		}
		// As they were marked by hand: a rule reading a habit that is itself
		// marked by a rule could go round in circles.
		let library = crate::task_db::read_document(&self.path, keys::HABITS)
			.map_err(text)?
			.unwrap_or_default();
		Ok(self.habits.get_or_init(|| library))
	}

	/// The food diary's days with anything in them, from the first on.
	fn food_days(&self) -> Result<&[(NaiveDate, FoodDay)]> {
		if let Some(days) = self.food.get() {
			return Ok(days);
		}
		let store = FoodStore::at(&self.path);
		let first: Option<String> = self
			.database
			.borrow_mut()
			.connection()
			.query_row(
				"SELECT min(date) FROM (SELECT date FROM food_entries UNION ALL SELECT date FROM food_drinks UNION ALL SELECT date FROM food_workouts UNION ALL SELECT date FROM fitness_workouts) WHERE date != ''",
				[],
				|row| row.get(0),
			)
			.map_err(text)?;
		let days = match first.and_then(|date| date.parse::<NaiveDate>().ok()) {
			Some(first) => store.days(first.max(self.since), self.today, None)?,
			None => Vec::new(),
		};
		Ok(self.food.get_or_init(|| days))
	}

	/// The Fitness Tracker's workouts since the reader's first day, the
	/// oldest first.
	fn exercise(&self) -> Result<&[Workout]> {
		if let Some(workouts) = self.exercise.get() {
			return Ok(workouts);
		}
		let workouts = crate::fitness::store::between(
			self.database.borrow_mut().connection(),
			self.since,
			self.today,
		)?;
		Ok(self.exercise.get_or_init(|| workouts))
	}

	fn activities(&self) -> Result<Activities> {
		let own = crate::fitness::store::own_activities(self.database.borrow_mut().connection())?;
		Ok(Activities::with(own))
	}

	fn screen_days(&self) -> Result<&[Measured]> {
		if let Some(days) = self.screen.get() {
			return Ok(days);
		}
		let days = screen_store::measured(self.database.borrow_mut().connection(), self.since)?;
		Ok(self.screen.get_or_init(|| days))
	}

	/// Every metric there is: the ones that come with the app, the person's
	/// own, and one for each habit, screen-time group, app and website.
	pub fn catalog(&self) -> Result<Vec<Metric>> {
		let mut metrics = self.built_in();
		metrics.extend(self.definitions.iter().map(Definition::metric));
		for habit in &self.library()?.habits {
			let named = |prefix: &str| self.metric(&format!("{prefix}:{}", habit.id).into());
			if habit.archived {
				continue;
			}
			if habit.measure.is_some() || !habit.values.is_empty() {
				metrics.extend(named(HABIT)?);
			}
			metrics.extend(named(HABIT_TIMES)?);
			metrics.extend(named(HABIT_STRENGTH)?);
		}
		for group in self.settings.screen_time.ordered() {
			metrics.extend(self.metric(&format!("{GROUP}:{}", group.id).into())?);
			metrics.extend(self.metric(&format!("{GROUP_OPENS}:{}", group.id).into())?);
		}
		let activities = self.activities()?;
		let done: std::collections::BTreeSet<&str> = self
			.exercise()?
			.iter()
			.map(|workout| workout.activity.as_str())
			.collect();
		for activity in done.into_iter().map(|id| activities.get(id)) {
			let named = Some((activity.id.as_str(), activity.name.as_str()));
			metrics.extend(catalog::fitness(self.settings.appearance.units(), named));
		}
		let used = screen_store::used(self.database.borrow_mut().connection())?;
		for (kind, subject, label) in used {
			if kind == "app" {
				let label = if label.is_empty() {
					package_label(&subject)
				} else {
					label
				};
				metrics.push(app(&subject, &label, false));
				metrics.push(app(&subject, &label, true));
			} else {
				metrics.push(site(crate::screen_time::sites::domain(&subject)));
			}
		}
		// What is followed is there to choose whatever became of its source.
		for key in self.known.keys() {
			metrics.extend(self.metric(key)?);
		}
		let mut seen = HashSet::new();
		metrics.retain(|metric| seen.insert(metric.key.clone()));
		Ok(metrics)
	}

	fn built_in(&self) -> Vec<Metric> {
		let mut metrics = catalog::built_in(self.settings.appearance.units());
		metrics.extend(catalog::fitness(self.settings.appearance.units(), None));
		metrics
	}

	/// The metric called `key`, unless only a newer build knows it, or what it
	/// measured is gone and nothing followed it.
	pub fn metric(&self, key: &MetricKey) -> Result<Option<Metric>> {
		Ok(self
			.source(key)?
			.or_else(|| self.known.get(key).map(followed::Row::metric)))
	}

	/// The metric called `key`, as long as what it measures is still there.
	pub(super) fn source(&self, key: &MetricKey) -> Result<Option<Metric>> {
		let (name, subject) = key.parts();
		let Some(subject) = subject else {
			return Ok(self
				.built_in()
				.into_iter()
				.find(|metric| metric.key == *key));
		};
		Ok(match name {
			"custom" => self
				.definitions
				.iter()
				.find(|definition| definition.id == subject)
				.map(Definition::metric),
			HABIT | HABIT_TIMES | HABIT_STRENGTH => {
				let library = self.library()?;
				let Some(habit) = library.habits.iter().find(|habit| habit.id == subject) else {
					return Ok(None);
				};
				let better = match habit.kind {
					crate::habits::Kind::Yes => Better::Higher,
					crate::habits::Kind::No => Better::Lower,
				};
				let flow = |label: String, unit| {
					Metric::new(key.clone(), label, Group::Habits, unit, Kind::Flow).better(better)
				};
				Some(match name {
					HABIT => {
						let unit = habit.measure.as_ref().map(|measure| &measure.unit);
						flow(
							habit.name.clone(),
							Unit::parse(unit.map_or("", String::as_str)),
						)
					}
					HABIT_TIMES => flow(format!("{} (times)", habit.name), Unit::default()),
					_ => Metric::new(
						key.clone(),
						format!("{} (strength)", habit.name),
						Group::Habits,
						Unit::Percent,
						Kind::Level,
					)
					.better(Better::Higher),
				})
			}
			GROUP | GROUP_OPENS => subject
				.parse()
				.ok()
				.and_then(|id| self.settings.screen_time.group(id))
				.map(|group| {
					let (label, unit) = if name == GROUP {
						(group.name.clone(), Unit::Minute)
					} else {
						(format!("{} (opens)", group.name), Unit::default())
					};
					Metric::new(key.clone(), label, Group::ScreenTime, unit, Kind::Flow)
						.better(Better::Lower)
				}),
			APP | APP_OPENS => {
				let label = screen_store::label(self.database.borrow_mut().connection(), subject)?
					.unwrap_or_else(|| package_label(subject));
				Some(app(subject, &label, name == APP_OPENS))
			}
			SITE => Some(site(subject)),
			_ if name.starts_with("fitness.") => {
				let activities = self.activities()?;
				let named = Some((subject, activities.get(subject).name.as_str()));
				catalog::fitness(self.settings.appearance.units(), named)
					.into_iter()
					.find(|metric| metric.key == *key)
			}
			_ => None,
		})
	}

	/// The values of `key` from the reader's first day on, oldest first, in
	/// the metric's own unit.
	pub(super) fn samples(&self, key: &MetricKey) -> Result<Rc<[Sample]>> {
		if let Some(samples) = self.samples.borrow().get(key) {
			return Ok(samples.clone());
		}
		let mut samples = if self.recorded.contains(key) {
			let mut database = self.database.borrow_mut();
			followed::days(database.connection(), key, self.since, self.today)?
		} else {
			self.read(key)?
		};
		samples.retain(|sample| sample.date <= self.today && sample.value.is_finite());
		let samples: Rc<[Sample]> = samples.into();
		self.samples
			.borrow_mut()
			.insert(key.clone(), samples.clone());
		Ok(samples)
	}

	/// The first day `key` has a value for.
	pub fn first_day(&self, key: &MetricKey) -> Result<Option<NaiveDate>> {
		Ok(self.samples(key)?.first().map(|sample| sample.date))
	}

	/// The last value of `key` up to `day`, and when it was read.
	pub fn latest(&self, key: &MetricKey, day: NaiveDate) -> Result<Option<(NaiveDate, f64)>> {
		let samples = self.samples(key)?;
		let end = samples.partition_point(|sample| sample.date <= day);
		Ok(samples[..end]
			.last()
			.map(|sample| (sample.date, sample.value)))
	}

	/// `metric` over `span`, in groups of `bucket` days, in `unit`.
	pub fn series(
		&self,
		metric: &Metric,
		span: Period,
		bucket: Bucket,
		agg: Agg,
		unit: &Unit,
	) -> Result<Vec<Point>> {
		bucket
			.split(span)
			.into_iter()
			.map(|period| self.total(metric, period, agg, unit))
			.collect()
	}

	/// What `metric` comes to over all of `span`, in `unit`.
	///
	/// Today is left out of an average day and a lowest day when others are
	/// known. At breakfast there is little in it yet, which would pull both
	/// down for no reason.
	pub fn total(&self, metric: &Metric, span: Period, agg: Agg, unit: &Unit) -> Result<Point> {
		let samples = self.samples(&metric.key)?;
		let mut point = total(&samples, span, agg);
		if metric.kind == Kind::Flow
			&& matches!(agg, Agg::Mean | Agg::Min)
			&& span.contains(self.today)
			&& span.start < self.today
		{
			let over = Period::new(span.start, self.today - Days::new(1));
			let before = total(&samples, over, agg);
			if before.value.is_some() {
				point.value = before.value;
			}
		}
		Ok(shown(metric, point, unit))
	}

	/// How `target` has gone since `start` (or the first value), going from
	/// `baseline`. Nothing when its metric is gone.
	pub fn results(
		&self,
		target: &Target,
		start: Option<NaiveDate>,
		baseline: Option<f64>,
	) -> Result<Option<Results>> {
		let Some(metric) = self.metric(&target.metric)? else {
			return Ok(None);
		};
		let samples = self.samples(&target.metric)?;
		Ok(Some(
			target.evaluate(&metric, &samples, start, baseline, self.today),
		))
	}

	fn read(&self, key: &MetricKey) -> Result<Vec<Sample>> {
		let (name, subject) = key.parts();
		match (name, subject) {
			("custom", Some(id)) => {
				let kind = self
					.definitions
					.iter()
					.find(|definition| definition.id == id)
					.map_or(Kind::Level, |definition| definition.kind);
				self.readings(key, kind)
			}
			(HABIT | HABIT_TIMES | HABIT_STRENGTH, Some(id)) => self.habit(name, id),
			(_, Some(subject)) if name.starts_with("screen.") => self.screen(name, subject),
			(FITNESS_STEPS, None) => self.steps(|day| f64::from(day.steps)),
			(FITNESS_ACTIVE, None) => self.steps(|day| f64::from(day.active_minutes)),
			(_, activity) if name.starts_with("fitness.") => self.fitness(name, activity),
			(FOOD_WATER, None) => Ok(self
				.food_days()?
				.iter()
				// Someone who logs what they eat but no water drank none
				// that they counted.
				.filter(|(_, day)| !day.drinks.is_empty() || !day.entries.is_empty())
				.map(|(date, day)| Sample::day(*date, day.water_ml()))
				.collect()),
			(FOOD_EXERCISE, None) => self.workouts(|day| day.exercise().map(|w| w.minutes).sum()),
			(FOOD_BURNED, None) => self.workouts(FoodDay::burned_kcal),
			(FOOD_FASTING, None) => self.fasting(),
			(WORK_TRACKED, None) => self.work(),
			(WORK_DISTRACTED, None) => self.distractions(),
			(SLEEP_DURATION, None) => self.sleep(),
			(_, None) if name.starts_with("screen.") => self.screen(name, ""),
			(_, None) if name.starts_with("body.") => self.readings(key, Kind::Level),
			_ => match name.strip_prefix("food.").and_then(nutrient) {
				// A day is known once something was eaten on it. What a food
				// does not say of itself counts as none, as in the diary.
				Some(nutrient) => Ok(self
					.food_days()?
					.iter()
					.filter(|(_, day)| !day.entries.is_empty())
					.map(|(date, day)| Sample::day(*date, day.total(nutrient).value.unwrap_or(0.0)))
					.collect()),
				None => Ok(Vec::new()),
			},
		}
	}

	/// Readings, all of them: there are few, and the last one still says
	/// something however long ago it was.
	fn readings(&self, key: &MetricKey, kind: Kind) -> Result<Vec<Sample>> {
		let samples = store::readings(self.database.borrow_mut().connection(), key)?
			.into_iter()
			.map(|reading| Sample {
				date: reading.at.date(),
				time: reading.at.time(),
				value: reading.value,
				open: false,
			})
			.collect();
		Ok(match kind {
			Kind::Level => samples,
			Kind::Flow => by_day(samples),
		})
	}

	/// Exercise is known from the first workout on: a day without one had none.
	fn workouts(&self, of: impl Fn(&FoodDay) -> f64) -> Result<Vec<Sample>> {
		let days = self
			.food_days()?
			.iter()
			.filter(|(_, day)| day.exercise().next().is_some())
			.map(|(date, day)| (*date, of(day)))
			.collect();
		Ok(from_the_first_on(days, self.today))
	}

	/// Like [`Self::workouts`], a day without a workout had none.
	fn fitness(&self, name: &str, activity: Option<&str>) -> Result<Vec<Sample>> {
		let of = |workout: &Workout| match name {
			FITNESS_DISTANCE => workout.distance_m / 1000.0,
			FITNESS_DURATION => workout.active_ms as f64 / 60_000.0,
			FITNESS_WORKOUTS => 1.0,
			FITNESS_ENERGY => workout.energy_kcal,
			FITNESS_ASCENT => workout.ascent_m,
			_ => f64::NAN,
		};
		let mut days: BTreeMap<NaiveDate, f64> = BTreeMap::new();
		for workout in self.exercise()? {
			if activity.is_none_or(|activity| activity == workout.activity) {
				*days.entry(workout.date).or_default() += of(workout);
			}
		}
		Ok(from_the_first_on(days, self.today))
	}

	/// A day nothing was counted on says nothing: the phone lay at home, or
	/// was off.
	fn steps(&self, of: impl Fn(&StepDay) -> f64) -> Result<Vec<Sample>> {
		let days = crate::fitness::Store::at(&self.path).steps(self.since, self.today)?;
		Ok(days
			.iter()
			.map(|day| Sample::day(day.date, of(day)))
			.collect())
	}

	/// A fast counts on the day it ended.
	fn fasting(&self) -> Result<Vec<Sample>> {
		let fasts: Vec<Fast> = crate::settings::schema::FOOD_FASTS.parsed(
			self.database.borrow_mut().connection(),
			"WHERE ended_at IS NOT NULL ORDER BY ended_at",
			[],
		)?;
		Ok(by_day(
			fasts
				.into_iter()
				.filter_map(|fast| {
					let ended = fast.ended_at?;
					let minutes = (ended - fast.started_at).as_seconds_f64() / 60.0;
					let date = ended.with_timezone(&Local).date_naive();
					(date >= self.since).then(|| Sample::day(date, minutes.max(0.0)))
				})
				.collect(),
		))
	}

	fn moments(&self, sql: &str) -> Result<Vec<(String, Option<String>, f64)>> {
		self.database
			.borrow_mut()
			.connection()
			.prepare(sql)
			.and_then(|mut query| {
				query
					.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
					.collect()
			})
			.map_err(text)
	}

	/// Work is known from the first session on, and one past midnight is part
	/// of both days.
	fn work(&self) -> Result<Vec<Sample>> {
		let now = crate::clock::utc_now();
		let mut days: BTreeMap<NaiveDate, f64> = BTreeMap::new();
		for (from, to, _) in
			self.moments("SELECT started_at, stopped_at, 0.0 FROM work_sessions")?
		{
			let Some(from) = moment(&from) else { continue };
			let to = to.as_deref().and_then(moment).unwrap_or(now);
			for (date, minutes) in minutes_by_day(from, to) {
				if date >= self.since {
					*days.entry(date).or_default() += minutes;
				}
			}
		}
		Ok(from_the_first_on(days, self.today))
	}

	/// Known on the days with tracked work, as that is when they are noted.
	fn distractions(&self) -> Result<Vec<Sample>> {
		let mut days: BTreeMap<NaiveDate, f64> = self
			.work()?
			.into_iter()
			.filter(|day| day.value > 0.0)
			.map(|day| (day.date, 0.0))
			.collect();
		for (at, _, minutes) in
			self.moments("SELECT recorded_at, NULL, CAST(minutes AS REAL) FROM work_distractions")?
		{
			let Some(at) = moment(&at) else { continue };
			let date = at.with_timezone(&Local).date_naive();
			if date >= self.since {
				*days.entry(date).or_default() += minutes;
			}
		}
		Ok(days
			.into_iter()
			.map(|(date, minutes)| Sample::day(date, minutes))
			.collect())
	}

	/// Nights count on the day of waking up, once they are over. One that was
	/// only planned says nothing.
	fn sleep(&self) -> Result<Vec<Sample>> {
		let now = crate::clock::utc_now();
		let nights: Vec<String> = self
			.database
			.borrow_mut()
			.connection()
			.prepare("SELECT event FROM sleep_nights WHERE wake_date >= ?1 ORDER BY wake_date")
			.and_then(|mut query| {
				query
					.query_map([self.since.to_string()], |row| row.get(0))?
					.collect()
			})
			.map_err(text)?;
		Ok(by_day(
			nights
				.iter()
				.filter_map(|night| {
					serde_json::from_str::<crate::calendar::Event>(night)
						.inspect_err(|error| log::warn!("ignoring a damaged night: {error}"))
						.ok()
				})
				.filter(|night| night.end.to_utc() <= now)
				.filter_map(|night| {
					let sleep = night.details.sleep.as_ref()?;
					(sleep.went_to_bed || sleep.woke_by_alarm).then(|| {
						let minutes = (night.end - night.start).as_seconds_f64() / 60.0;
						Sample::day(sleep.wake_date, minutes.max(0.0))
					})
				})
				.collect(),
		))
	}

	fn habit(&self, name: &str, id: &str) -> Result<Vec<Sample>> {
		let library = self.library()?;
		let Some(habit) = library.habits.iter().find(|habit| habit.id == id) else {
			return Ok(Vec::new());
		};
		if name == HABIT {
			return Ok(habit
				.values
				.range(self.since..)
				.map(|(date, value)| Sample::day(*date, *value as f64 / 1000.0))
				.collect());
		}
		let computed = habit.compute(self.today);
		Ok(computed
			.first_day()
			.max(self.since)
			.iter_days()
			.take_while(|date| *date <= self.today)
			.filter(|date| {
				// A question mark is a day nobody answered for.
				name == HABIT_STRENGTH || !habit.question_marks || habit.marks.contains_key(date)
			})
			.map(|date| {
				let value = if name == HABIT_STRENGTH {
					computed.score(date) * 100.0
				} else {
					f64::from(habit.times_on(date))
				};
				Sample::day(date, value)
			})
			.collect())
	}

	/// Screen time is known for the days a phone measured, all phones
	/// together. What only this app's service counts needs it to have run.
	fn screen(&self, name: &str, subject: &str) -> Result<Vec<Sample>> {
		let group = subject
			.parse()
			.ok()
			.and_then(|id| self.settings.screen_time.group(id));
		let minutes = |ms: u64| ms as f64 / 60_000.0;
		let value = |measured: &Measured| {
			let day = &measured.day;
			Some(match name {
				"screen.total" => minutes(day.screen_ms()),
				"screen.unlocks" => f64::from(day.unlocks),
				"screen.opens" => f64::from(day.opens()),
				APP => minutes(day.apps.get(subject).map_or(0, |app| app.ms)),
				APP_OPENS => f64::from(day.apps.get(subject).map_or(0, |app| app.opens)),
				GROUP => minutes(day.group_used(group?).ms),
				GROUP_OPENS => f64::from(day.group_used(group?).opens),
				"screen.focus" if day.focus.sessions > 0 => minutes(day.focus.ms),
				_ if !day.counted => return None,
				"screen.videos" => f64::from(day.videos_total().count),
				"screen.focus" => 0.0,
				"screen.blocked" => f64::from(day.blocked_total()),
				SITE => minutes(
					day.sites
						.iter()
						.filter(|(host, _)| crate::screen_time::sites::domain(host) == subject)
						.map(|(_, ms)| ms)
						.sum(),
				),
				_ => return None,
			})
		};
		Ok(by_day(
			self.screen_days()?
				.iter()
				.filter_map(|measured| {
					Some(Sample {
						open: !measured.whole,
						..Sample::day(measured.day.date, value(measured)?)
					})
				})
				.collect(),
		))
	}
}

fn shown(metric: &Metric, point: Point, unit: &Unit) -> Point {
	Point {
		value: point.value.map(|value| metric.value_in(value, unit)),
		..point
	}
}

fn moment(text: &str) -> Option<DateTime<Utc>> {
	DateTime::parse_from_rfc3339(text)
		.ok()
		.map(|at| at.to_utc())
}

fn nutrient(key: &str) -> Option<Nutrient> {
	Nutrient::ALL
		.iter()
		.copied()
		.find(|nutrient| nutrient.key() == key)
}

fn app(package: &str, label: &str, opens: bool) -> Metric {
	let (prefix, label, unit) = if opens {
		(APP_OPENS, format!("{label} (opens)"), Unit::default())
	} else {
		(APP, label.to_owned(), Unit::Minute)
	};
	Metric::new(
		format!("{prefix}:{package}"),
		label,
		Group::ScreenTime,
		unit,
		Kind::Flow,
	)
	.better(Better::Lower)
}

fn site(domain: &str) -> Metric {
	Metric::new(
		format!("{SITE}:{domain}"),
		domain,
		Group::ScreenTime,
		Unit::Minute,
		Kind::Flow,
	)
	.better(Better::Lower)
}

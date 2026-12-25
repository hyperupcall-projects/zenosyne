//! Numbers from everywhere in the app (see [`zenosyne_core::metrics`]), read
//! in the background for the screens that use them: how the objectives
//! measured by one stand, and what there is to choose from.

use std::path::PathBuf;
use std::sync::Arc;

use chrono::NaiveDate;
use iced::Task;
use zenosyne_core::metrics::{
	self, Better, Current, Definition, Evidence, Kind, Measured, Metric, MetricKey, Reader,
	Reading, Unit,
};

use crate::app::{Message, State};
use crate::blocking;

/// What choosing a metric does, wherever it is being chosen.
#[derive(Clone)]
pub struct Choose {
	then: Arc<dyn Fn(Metric) -> Message + Send + Sync>,
	fits: Arc<dyn Fn(&Metric) -> bool + Send + Sync>,
	/// Whether only some metrics are offered.
	narrowed: bool,
}

impl Choose {
	pub fn new(choose: impl Fn(Metric) -> Message + Send + Sync + 'static) -> Self {
		Self {
			then: Arc::new(choose),
			fits: Arc::new(|_| true),
			narrowed: false,
		}
	}

	/// Offers only the metrics that `fits` says yes to.
	pub fn among(mut self, fits: impl Fn(&Metric) -> bool + Send + Sync + 'static) -> Self {
		self.fits = Arc::new(fits);
		self.narrowed = true;
		self
	}
}

impl std::fmt::Debug for Choose {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str("Choose")
	}
}

/// The list of metrics, open under the field with this key.
#[derive(Debug, Clone)]
pub struct Picking {
	pub key: String,
	pub query: String,
	choose: Choose,
	/// The person's own metric being made up, if one is.
	pub new: Option<NewMetric>,
}

impl Picking {
	/// Whether `metric` is on the list as it is searched.
	pub fn lists(&self, metric: &Metric) -> bool {
		(self.choose.fits)(metric) && metric.matches(&self.query)
	}

	/// Whether one can be made up here. Not where only some are offered: it
	/// might not be one of them.
	pub fn makes_new(&self) -> bool {
		!self.choose.narrowed
	}

	/// The message that closes the list, as pressing its field again does.
	pub fn close(&self) -> Action {
		Action::Pick(self.key.clone(), self.choose.clone())
	}
}

/// A metric being made up.
#[derive(Debug, Clone, Default)]
pub struct NewMetric {
	pub name: String,
	pub unit: String,
	pub kind: Kind,
	pub better: Better,
	pub error: Option<String>,
}

/// The search box of the open list.
pub const SEARCH_ID: &str = "metric-search";

#[derive(Default)]
pub struct Store {
	path: Option<PathBuf>,
	/// How the objectives measured by a metric have done, and everything that
	/// can be chosen.
	pub current: Current,
	pub picking: Option<Picking>,
	pub error: Option<String>,
	/// The change counter and the day of the last read, and of the one that
	/// is wanted.
	seen: Option<(i64, NaiveDate)>,
	wanted: Option<(i64, NaiveDate)>,
	reading: bool,
}

impl Store {
	/// Where they are read from. Without it, nothing is read or written.
	pub fn keep_in(&mut self, path: Option<PathBuf>) {
		self.path = path;
	}

	pub fn path(&self) -> Option<&std::path::Path> {
		self.path.as_deref()
	}

	pub fn metric(&self, key: &MetricKey) -> Option<&Metric> {
		self.current.metric(key)
	}

	/// The list open under the field with `key`.
	pub fn picking(&self, key: &str) -> Option<&Picking> {
		self.picking.as_ref().filter(|picking| picking.key == key)
	}
}

#[derive(Debug, Clone)]
pub enum Action {
	Read((i64, NaiveDate), Result<Box<Current>, String>),
	/// Open the list under a field, or close it.
	Pick(String, Choose),
	Query(String),
	Chosen(Box<Metric>),
	/// Make up a metric, or stop.
	New(bool),
	NewName(String),
	NewUnit(String),
	NewKind(Kind),
	NewBetter(Better),
	Create,
	Saved(Result<(), String>),
}

impl Evidence for State {
	fn habit(&self, habit: &str) -> Option<f64> {
		crate::life::habit_score(self, habit)
	}

	fn measured(&self, objective: u64) -> Option<&Measured> {
		self.metrics.current.objectives.get(&objective)
	}
}

/// Reads everything again if `counter`, which moves with any change to what
/// metrics are read from, or the day has moved.
pub fn refresh(state: &mut State, counter: i64) -> Task<Message> {
	let store = &mut state.metrics;
	let wanted = (counter, crate::clock::now().date_naive());
	store.wanted = Some(wanted);
	let Some(path) = store.path.clone() else {
		return Task::none();
	};
	if store.reading || store.seen == Some(wanted) {
		return Task::none();
	}
	store.reading = true;
	blocking::run(move || metrics::current(&path, wanted.1).map(Box::new))
		.map(move |read| Message::Metrics(Action::Read(wanted, read)))
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let store = &mut state.metrics;
	match action {
		Action::Read(seen, read) => {
			store.reading = false;
			match read {
				Ok(read) => store.current = *read,
				Err(error) => log::warn!("could not read the metrics: {error}"),
			}
			// A failed read waits for the next change, rather than failing
			// over and over.
			store.seen = Some(seen);
			if let Some((counter, _)) = store.wanted.filter(|wanted| *wanted != seen) {
				return refresh(state, counter);
			}
		}
		Action::Pick(key, choose) => {
			if store.picking.take().is_some_and(|open| open.key == key) {
				return Task::none();
			}
			store.picking = Some(Picking {
				key,
				query: String::new(),
				choose,
				new: None,
			});
			return iced::widget::operation::focus(SEARCH_ID);
		}
		Action::Query(query) => {
			if let Some(picking) = &mut store.picking {
				picking.query = query;
			}
		}
		Action::Chosen(metric) => {
			if let Some(picking) = store.picking.take() {
				return Task::done((picking.choose.then)(*metric));
			}
		}
		Action::New(open) => {
			if let Some(picking) = &mut store.picking {
				picking.new = open.then(|| NewMetric {
					name: picking.query.trim().to_owned(),
					..NewMetric::default()
				});
			}
		}
		Action::NewName(name) => edit_new(store, |new| new.name = name),
		Action::NewUnit(unit) => edit_new(store, |new| new.unit = unit),
		Action::NewKind(kind) => edit_new(store, |new| new.kind = kind),
		Action::NewBetter(better) => edit_new(store, |new| new.better = better),
		Action::Create => return create(state),
		Action::Saved(result) => {
			store.error = result.err();
		}
	}
	Task::none()
}

fn edit_new(store: &mut Store, change: impl FnOnce(&mut NewMetric)) {
	if let Some(new) = store
		.picking
		.as_mut()
		.and_then(|picking| picking.new.as_mut())
	{
		new.error = None;
		change(new);
	}
}

/// Saves the metric being made up and chooses it.
fn create(state: &mut State) -> Task<Message> {
	let store = &mut state.metrics;
	let Some(new) = store
		.picking
		.as_mut()
		.and_then(|picking| picking.new.as_mut())
	else {
		return Task::none();
	};
	let name = new.name.trim();
	if name.is_empty() {
		new.error = Some("Give it a name".into());
		return Task::none();
	}
	let definition = Definition::new(name, Unit::parse(&new.unit), new.kind, new.better);
	let metric = definition.metric();
	store.current.catalog.push(metric.clone());
	let save = match store.path.clone() {
		Some(path) => blocking::run(move || metrics::Store::at(path).put_definition(&definition))
			.map(|result| Message::Metrics(Action::Saved(result))),
		None => Task::none(),
	};
	Task::batch([save, update(state, Action::Chosen(Box::new(metric)))])
}

/// Writes `value` down for now as what `objective` is measured by, in the unit
/// of its rule. What has come of it shows with the next look for changes.
pub fn write_down(state: &State, objective: u64, value: f64, note: String) -> Task<Message> {
	let store = &state.metrics;
	let Some((_, objective)) = state.config.projects.find_objective(objective) else {
		return Task::none();
	};
	let Some(target) = objective.metric.as_ref().map(|rule| &rule.target) else {
		return Task::none();
	};
	let (Some(metric), Some(path)) = (store.metric(&target.metric), store.path.clone()) else {
		return Task::none();
	};
	if !metric.manual {
		return Task::none();
	}
	let value = target.unit.convert(value, &metric.unit).unwrap_or(value);
	let now = crate::clock::now().naive_local();
	let mut reading = Reading::new(metric.key.clone(), now, value);
	reading.note = note;
	blocking::run(move || metrics::Store::at(path).put_reading(&reading))
		.map(|result| Message::Metrics(Action::Saved(result)))
}

/// The last value of `metric`, in its own unit, for a screen to start from.
pub fn latest(
	state: &State,
	metric: &Metric,
	then: impl Fn(Option<f64>) -> Message + Send + 'static,
) -> Task<Message> {
	let Some(path) = state.metrics.path.clone() else {
		return Task::done(then(None));
	};
	let key = metric.key.clone();
	let today = crate::clock::now().date_naive();
	blocking::run(move || {
		Reader::recent(&path, today)
			.and_then(|reader| reader.latest(&key, today))
			.inspect_err(|error| log::warn!("could not read the last {key}: {error}"))
			.ok()
			.flatten()
			.map(|(_, value)| value)
	})
	.map(then)
}

#[cfg(test)]
pub(crate) mod tests {
	use iced_test::Simulator;
	use zenosyne_core::config::{Measure, PERSONAL_AREA, Pace};
	use zenosyne_core::metrics::{Edit, Store as Kept};

	use super::*;
	use crate::life::{self, Selection};

	/// A state whose numbers are in a database of its own, with some weights.
	fn state() -> (tempfile::TempDir, State) {
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("zenosyne.sqlite3");
		let today = crate::clock::now().date_naive();
		let kept = Kept::at(&path);
		kept.put_weight(today - chrono::Days::new(20), 100.0)
			.unwrap();
		kept.put_weight(today - chrono::Days::new(1), 95.0).unwrap();
		let mut state = State::blank();
		state.screen = crate::app::Screen::Life;
		state.main_window = Some(iced::window::Id::unique());
		state.metrics.keep_in(Some(path));
		reread(&mut state);
		(folder, state)
	}

	/// Does what a refresh does, right away.
	fn reread(state: &mut State) {
		let path = state.metrics.path.clone().unwrap();
		let today = crate::clock::now().date_naive();
		let mut read = metrics::current(&path, today).unwrap();
		// The settings are not saved to the test's database.
		read.objectives =
			metrics::objectives::measure(&path, &state.config.projects, today).unwrap();
		let seen = (1, today);
		let _ = update(state, Action::Read(seen, Ok(Box::new(read))));
	}

	/// Waits for what `task` does in the background.
	fn finish(state: &mut State, task: Task<Message>) {
		use iced::futures::{StreamExt, executor::block_on};
		use iced_test::runtime::{Action as Runtime, task};

		let mut stream = task::into_stream(task).unwrap();
		while let Some(action) = block_on(stream.next()) {
			if let Runtime::Output(message) = action {
				let _ = crate::app::update(state, message);
			}
		}
	}

	fn objective(state: &mut State, name: &str) -> u64 {
		let projects = &mut state.config.projects;
		let goal = projects.add_goal(PERSONAL_AREA, "Health".into()).unwrap();
		let id = projects
			.add_objective(PERSONAL_AREA, goal, name.into())
			.unwrap();
		let _ = life::update(state, life::Action::Open(Selection::Objective(id)));
		id
	}

	fn panel(state: &State) -> Simulator<'_, Message> {
		Simulator::with_size(
			iced::Settings::default(),
			iced::Size::new(560.0, 1200.0),
			crate::ui::editor_window(state),
		)
	}

	fn click(state: &mut State, caption: &str) {
		let messages = {
			let mut ui = panel(state);
			ui.click(caption)
				.unwrap_or_else(|error| panic!("no {caption}: {error}"));
			ui.into_messages().collect::<Vec<_>>()
		};
		for message in messages {
			let _ = crate::app::update(state, message);
		}
	}

	/// Writes a window as an image to `ZENOSYNE_METRICS_PREVIEW`, if that is
	/// set, to look over.
	pub(crate) fn preview(
		name: &str,
		size: (f32, f32),
		view: fn(&State) -> iced::Element<'_, Message>,
		state: &mut State,
	) {
		let Some(folder) = std::env::var_os("ZENOSYNE_METRICS_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		for scheme in ["Light", "Dark"] {
			state.config.appearance.theme = scheme.into();
			let theme = crate::theme::Catalog::built_in()
				.resolve(scheme)
				.theme
				.clone();
			let mut ui = Simulator::with_size(
				iced::Settings::default(),
				iced::Size::new(size.0, size.1),
				view(state),
			);
			ui.snapshot(&theme)
				.unwrap()
				.matches_image(std::path::Path::new(&folder).join(format!("{name}-{scheme}")))
				.unwrap();
		}
	}

	#[test]
	fn an_objective_is_measured_by_a_metric_found_by_its_name() {
		let (_folder, mut state) = state();
		let id = objective(&mut state, "Be under 200 lb");
		let _ = life::update(&mut state, life::Action::Measure(id, Measure::Metric));
		click(&mut state, "Choose a number…");
		assert!(panel(&state).find("Protein").is_ok());
		preview(
			"objective-choose",
			(560.0, 900.0),
			crate::ui::editor_window,
			&mut state,
		);
		let _ = update(&mut state, Action::Query("weig".into()));
		assert!(panel(&state).find("Protein").is_err());
		click(&mut state, "Weight");
		assert!(state.metrics.picking.is_none());

		// Its last value answers from a worker.
		let weight = state.metrics.metric(&MetricKey::weight()).unwrap().clone();
		let known = |latest| life::Action::MetricKnown(id, Box::new(weight.clone()), latest);
		let _ = life::update(&mut state, known(Some(95.0)));
		assert!(panel(&state).find("Enter a number").is_ok());
		let saved = |state: &State| {
			let (_, objective) = state.config.projects.find_objective(id).unwrap();
			objective.metric.clone()
		};
		assert_eq!(saved(&state), None, "there is no rule yet");
		let _ = life::update(&mut state, life::Action::Rule(id, Edit::Unit(Unit::Pound)));
		let _ = life::update(
			&mut state,
			life::Action::Rule(id, Edit::Value("200".into())),
		);
		let _ = life::update(&mut state, life::Action::RuleBaseline(id, "220".into()));
		let rule = saved(&state).unwrap();
		assert_eq!(
			(rule.target.rule.value, rule.baseline),
			(200.0, Some(220.0))
		);
		// Half a number leaves the last whole one.
		let _ = life::update(&mut state, life::Action::Rule(id, Edit::Value("-".into())));
		assert_eq!(saved(&state).unwrap(), rule);

		// Today's weight is written down right there, in the rule's unit.
		let today = crate::clock::now().date_naive();
		assert!(panel(&state).find("Value today, in lb").is_ok());
		let _ = life::update(&mut state, life::Action::CheckInValue("198.4".into()));
		let written = life::update(&mut state, life::Action::CheckIn);
		finish(&mut state, written);
		assert_eq!(state.metrics.error, None);
		let (_, objective) = state.config.projects.find_objective(id).unwrap();
		assert!(objective.check_ins.is_empty(), "it is in one place only");
		reread(&mut state);
		let (_, objective) = state.config.projects.find_objective(id).unwrap();
		assert_eq!(objective.pace(today, &state), Pace::Reached);
		assert_eq!(
			objective.measure_detail(&state).unwrap(),
			"198.4 lb · under 200 lb"
		);
		assert!(panel(&state).find("First met").is_ok());
		preview(
			"objective",
			(560.0, 900.0),
			crate::ui::editor_window,
			&mut state,
		);
		click(&mut state, "Mark as done");
		let (_, objective) = state.config.projects.find_objective(id).unwrap();
		assert_eq!(objective.pace(today, &state), Pace::Done);
	}

	#[test]
	fn a_metric_of_ones_own_is_made_where_it_is_chosen() {
		let (_folder, mut state) = state();
		let id = objective(&mut state, "Read more");
		let _ = life::update(&mut state, life::Action::Measure(id, Measure::Metric));
		click(&mut state, "Choose a number…");
		let _ = update(&mut state, Action::Query("Pages".into()));
		click(&mut state, "Make up “Pages”…");
		let _ = update(&mut state, Action::NewName(" ".into()));
		click(&mut state, "Create");
		assert!(panel(&state).find("Give it a name").is_ok());
		let _ = update(&mut state, Action::NewName("Pages read".into()));
		let _ = update(&mut state, Action::NewUnit("pages".into()));
		let _ = update(&mut state, Action::NewKind(Kind::Flow));
		preview(
			"objective-new-metric",
			(560.0, 900.0),
			crate::ui::editor_window,
			&mut state,
		);
		click(&mut state, "Create");
		assert!(state.metrics.picking.is_none());
		let metric = state.metrics.current.catalog.last().unwrap();
		assert_eq!(metric.name, "Pages read");
		assert_eq!((metric.kind, metric.manual), (Kind::Flow, true));
	}

	#[test]
	fn a_habits_rule_is_set_in_its_form() {
		use crate::habits::{Action as Habits, FormAction};

		let (_folder, mut state) = state();
		state.screen = crate::app::Screen::Habits;
		let _ = crate::habits::update(&mut state, Habits::New);
		let act = |state: &mut State, action| {
			let _ = crate::habits::update(state, Habits::Form(action));
		};
		act(&mut state, FormAction::Name("Stay light".into()));
		assert!(panel(&state).find("Choose a number…").is_err());
		act(&mut state, FormAction::Ruled(true));
		click(&mut state, "Choose a number…");
		click(&mut state, "Weight");
		let weight = state.metrics.metric(&MetricKey::weight()).unwrap().clone();
		act(&mut state, FormAction::Rule(Edit::Metric(Box::new(weight))));
		assert!(panel(&state).find("Enter a number").is_ok());
		act(&mut state, FormAction::Rule(Edit::Value("96".into())));
		let _ = crate::habits::update(&mut state, Habits::SaveForm);
		let habit = &state.habits.library.habits[0];
		assert_eq!(habit.rule.as_ref().unwrap().target.rule.value, 96.0);
	}

	#[test]
	fn a_change_during_a_read_is_read_after_it() {
		let (_folder, mut state) = state();
		let today = crate::clock::now().date_naive();
		let _ = refresh(&mut state, 1);
		assert!(!state.metrics.reading, "nothing has changed");
		let _ = refresh(&mut state, 2);
		assert!(state.metrics.reading);
		let _ = refresh(&mut state, 3);
		let _ = update(&mut state, Action::Read((2, today), Err("busy".into())));
		assert!(state.metrics.reading, "for the third");
		let _ = update(&mut state, Action::Read((3, today), Err("busy".into())));
		assert!(!state.metrics.reading);
		assert!(
			!state.metrics.current.catalog.is_empty(),
			"what was read stays"
		);
	}
}

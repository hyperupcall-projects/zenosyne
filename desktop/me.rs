//! The Me page on the desktop. What is asked for and how it is read is
//! decided in [`zenosyne_core::me`]; this keeps the form that is on show and
//! reads and writes the weight in the background.

use std::path::PathBuf;

use iced::Task;
use zenosyne_core::food::profile::Gender;
use zenosyne_core::food::store::latest_weight;
use zenosyne_core::me::{Form, record};

use crate::app::{Message, State, queue_save};
use crate::blocking;

#[derive(Default)]
pub struct Store {
	path: Option<PathBuf>,
	/// `None` until the weight has been read.
	pub form: Option<Form>,
	pub problem: Option<String>,
	pub saving: bool,
	/// Nothing was changed since it was last saved.
	pub saved: bool,
}

impl Store {
	/// Where the weights are kept. Without it, none is read or written.
	pub fn keep_in(&mut self, path: Option<PathBuf>) {
		self.path = path;
	}
}

#[derive(Debug, Clone)]
pub enum Edit {
	Weight(String),
	Height(String),
	Inches(String),
	Birthday(String),
	Gender(Gender),
}

#[derive(Debug, Clone)]
pub enum Action {
	/// The latest weight, in kilograms.
	Read(Result<Option<f64>, String>),
	Edit(Edit),
	Save,
	/// Saving is done, with the latest weight.
	Saved(Result<Option<f64>, String>),
}

/// Called when the page is gone to. What was typed and not saved is kept.
pub fn show(state: &mut State) -> Task<Message> {
	let store = &mut state.me;
	if store.saving || store.form.as_ref().is_some_and(Form::is_changed) {
		return Task::none();
	}
	store.problem = None;
	store.saved = false;
	let path = store.path.clone();
	blocking::run(move || match path {
		Some(path) => weight(&zenosyne_core::food::Store::at(path)),
		None => Ok(None),
	})
	.map(|weight| Message::Me(Action::Read(weight)))
}

fn weight(store: &zenosyne_core::food::Store) -> Result<Option<f64>, String> {
	Ok(latest_weight(&store.weights()?))
}

fn fill(state: &mut State, weight_kg: Option<f64>) {
	let config = &state.config;
	state.me.form = Some(Form::new(
		&config.food,
		weight_kg,
		config.appearance.units(),
	));
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Read(weight) => {
			// Typing may have begun over a form that was read before.
			if state.me.saving || state.me.form.as_ref().is_some_and(Form::is_changed) {
				return Task::none();
			}
			match weight {
				Ok(weight) => fill(state, weight),
				Err(problem) => state.me.problem = Some(problem),
			}
		}
		Action::Edit(edit) => {
			let store = &mut state.me;
			let Some(form) = store.form.as_mut().filter(|_| !store.saving) else {
				return Task::none();
			};
			let fields = &mut form.fields;
			match edit {
				Edit::Weight(text) => fields.weight = text,
				Edit::Height(text) => fields.height = text,
				Edit::Inches(text) => fields.inches = text,
				Edit::Birthday(text) => fields.birthday = text,
				Edit::Gender(gender) => fields.gender = Some(gender),
			}
			store.problem = None;
			store.saved = false;
		}
		Action::Save => return save(state),
		Action::Saved(result) => {
			state.me.saving = false;
			match result {
				Ok(weight) => {
					fill(state, weight);
					state.me.saved = true;
				}
				Err(problem) => state.me.problem = Some(problem),
			}
		}
	}
	Task::none()
}

fn save(state: &mut State) -> Task<Message> {
	let today = crate::routines::today(state);
	let store = &mut state.me;
	let Some(form) = store
		.form
		.as_ref()
		.filter(|form| !store.saving && form.is_changed())
	else {
		return Task::none();
	};
	let mut settings = state.config.food.clone();
	let new_weight = form
		.new_weight()
		.and_then(|weight| form.apply(&mut settings, today).map(|()| weight));
	let new_weight = match new_weight {
		Ok(weight) => weight,
		Err(problem) => {
			store.problem = Some(problem);
			return Task::none();
		}
	};
	store.problem = None;
	store.saving = true;
	let path = store.path.clone();
	state.config.food = settings.clone();
	let written = blocking::run(move || {
		let Some(path) = path else {
			return Ok(new_weight);
		};
		let store = zenosyne_core::food::Store::at(path);
		record(&store, &settings, new_weight, today)?;
		weight(&store)
	})
	.map(|result| Message::Me(Action::Saved(result)));
	Task::batch([queue_save(state), written])
}

#[cfg(test)]
mod tests {
	use iced::futures::{StreamExt, executor::block_on};
	use iced_test::runtime::{Action as Runtime, task};
	use iced_test::{Simulator, core::Settings};
	use zenosyne_core::units::{DistanceUnit, WeightUnit};

	use super::*;
	use crate::app::{self, NavigationMessage, Screen};

	/// Waits for what a task brings, and for what comes of that.
	fn finish(state: &mut State, task: Task<Message>) {
		let Some(mut stream) = task::into_stream(task) else {
			return;
		};
		while let Some(action) = block_on(stream.next()) {
			if let Runtime::Output(message) = action {
				send(state, message);
			}
		}
	}

	fn send(state: &mut State, message: Message) {
		let task = app::update(state, message);
		finish(state, task);
	}

	fn edit(state: &mut State, edit: Edit) {
		send(state, Message::Me(Action::Edit(edit)));
	}

	/// The page over a database of its own.
	fn open(folder: &tempfile::TempDir) -> (State, zenosyne_core::food::Store) {
		let path = folder.path().join("zenosyne.sqlite3");
		let mut state = State::blank();
		state.me.keep_in(Some(path.clone()));
		(state, zenosyne_core::food::Store::at(path))
	}

	fn go_there(state: &mut State) {
		send(
			state,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Me)),
		);
	}

	fn window(state: &State) -> Simulator<'_, Message> {
		let size = iced::Size::new(420.0, 800.0);
		Simulator::with_size(
			Settings::default(),
			size,
			crate::ui::me::view(state, &crate::ui::layout::Metrics::of(size)),
		)
	}

	#[test]
	fn what_is_entered_is_saved_with_the_weight_as_todays() {
		let folder = tempfile::tempdir().unwrap();
		let (mut state, store) = open(&folder);
		go_there(&mut state);
		edit(&mut state, Edit::Weight("70.5".into()));
		edit(&mut state, Edit::Height("178".into()));
		edit(&mut state, Edit::Birthday("1994-05-17".into()));
		edit(&mut state, Edit::Gender(Gender::NonBinary));
		assert!(store.weights().unwrap().is_empty());
		let mut ui = window(&state);
		ui.click("Save").unwrap();
		for message in ui.into_messages().collect::<Vec<_>>() {
			send(&mut state, message);
		}

		assert_eq!(state.me.problem, None);
		let food = &state.config.food;
		assert_eq!(food.height_cm, Some(178.0));
		assert_eq!(food.gender, Some(Gender::NonBinary));
		assert_eq!(food.birthday.unwrap().to_string(), "1994-05-17");
		let weights = store.weights().unwrap();
		assert_eq!(weights.len(), 1);
		assert_eq!(weights[0].kg, 70.5);
		assert_eq!(weights[0].date, crate::routines::today(&state));
		let form = state.me.form.as_ref().unwrap();
		assert!(!form.is_changed());
		assert_eq!(form.fields.weight, "70.5");
		assert!(window(&state).find("Saved").is_ok());
	}

	#[test]
	fn a_mistake_saves_nothing_and_says_what_is_wrong() {
		let folder = tempfile::tempdir().unwrap();
		let (mut state, store) = open(&folder);
		go_there(&mut state);
		edit(&mut state, Edit::Weight("70".into()));
		edit(&mut state, Edit::Birthday("yesterday".into()));
		send(&mut state, Message::Me(Action::Save));
		assert!(state.me.problem.as_ref().unwrap().contains("YYYY-MM-DD"));
		assert_eq!(state.config.food, Default::default());
		assert!(store.weights().unwrap().is_empty());
		// What was typed is still there after looking at another page.
		send(
			&mut state,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::People)),
		);
		go_there(&mut state);
		assert_eq!(state.me.form.as_ref().unwrap().fields.weight, "70");
	}

	#[test]
	fn the_fields_are_in_the_chosen_units() {
		let mut state = State::blank();
		state.config.food.height_cm = Some(177.8);
		state.config.appearance.distance_unit = DistanceUnit::Miles;
		state.config.appearance.weight_unit = WeightUnit::Pounds;
		go_there(&mut state);
		let fields = &state.me.form.as_ref().unwrap().fields;
		assert_eq!((&*fields.height, &*fields.inches), ("5", "10"));
		let mut ui = window(&state);
		for wanted in [
			"Me", "Weight", "Height", "Birthday", "Gender", "lb", "ft", "in",
		] {
			assert!(ui.find(wanted).is_ok(), "{wanted}");
		}
		assert!(ui.find("cm").is_err());
	}
}

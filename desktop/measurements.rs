//! More → Measurements: every series of numbers that objectives, habits and
//! dashboards go by. What is listed is read with the rest of the metrics (see
//! [`crate::metrics`]); this holds what the page is in the middle of.

use iced::Task;
use zenosyne_core::dashboards::chart::Spot;
use zenosyne_core::metrics::{Measurement, Metric, MetricKey};

use crate::app::{Message, State};
use crate::metrics;

/// Tells the form for a new one from the lists elsewhere.
pub const NEW_KEY: &str = "measurements-new";

#[derive(Debug, Default)]
pub struct Store {
	/// The one whose details are shown.
	pub open: Option<MetricKey>,
	/// The value for today being typed for it.
	pub value: String,
	pub error: Option<String>,
	/// Whether removing it is waiting for a yes.
	pub confirm_remove: bool,
	/// What is under the pointer on its chart.
	pub hover: Option<Box<Spot>>,
}

#[derive(Debug, Clone)]
pub enum Action {
	/// Show one's details, or put them away.
	Toggle(MetricKey),
	/// One of the person's own was made up.
	Made(Box<Metric>),
	Value(String),
	/// Write the typed value down for now.
	WriteDown,
	Remove,
	ConfirmRemove,
	KeepIt,
	Hover(Option<Box<Spot>>),
}

/// The one that is open, while it is still there.
pub fn open(state: &State) -> Option<&Measurement> {
	let key = state.measurements.open.as_ref()?;
	state
		.metrics
		.current
		.measurements
		.iter()
		.find(|one| one.metric.key == *key)
}

/// The typed value as a reading, if it is one.
fn typed(state: &State) -> Option<Result<zenosyne_core::metrics::Reading, String>> {
	let now = crate::clock::now().naive_local();
	Some(open(state)?.reading(&state.measurements.value, now))
}

/// Whether pressing the button would write something down.
pub fn can_write_down(state: &State) -> bool {
	matches!(typed(state), Some(Ok(_)))
}

fn show(store: &mut Store, key: Option<MetricKey>) {
	*store = Store {
		open: key,
		..Store::default()
	};
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let store = &mut state.measurements;
	match action {
		Action::Toggle(key) => {
			let key = (store.open.as_ref() != Some(&key)).then_some(key);
			show(store, key);
		}
		Action::Made(metric) => show(store, Some(metric.key)),
		Action::Value(value) => {
			store.value = value;
			store.error = None;
		}
		Action::WriteDown => match typed(state) {
			Some(Ok(reading)) => {
				state.measurements.value.clear();
				return metrics::write(state, move |store| store.put_reading(&reading));
			}
			Some(Err(error)) => state.measurements.error = Some(error),
			None => {}
		},
		Action::Remove => match open(state) {
			// Its numbers are kept elsewhere, and it can be followed again.
			Some(one) if one.can_be_removed() && !one.is_own() => return remove(state),
			Some(one) if one.can_be_removed() => state.measurements.confirm_remove = true,
			_ => {}
		},
		Action::ConfirmRemove if store.confirm_remove => return remove(state),
		Action::ConfirmRemove => {}
		Action::KeepIt => store.confirm_remove = false,
		Action::Hover(spot) => store.hover = spot,
	}
	Task::none()
}

fn remove(state: &mut State) -> Task<Message> {
	let Some(key) = state.measurements.open.clone() else {
		return Task::none();
	};
	show(&mut state.measurements, None);
	let listed = &mut state.metrics.current.measurements;
	listed.retain(|one| one.metric.key != key);
	metrics::write(state, move |store| store.delete_measurement(&key))
}

#[cfg(test)]
mod tests {
	use iced_test::Simulator;
	use zenosyne_core::metrics::{Kind, Store as Kept};

	use super::*;
	use crate::metrics::tests::{finish, preview, reread, state};

	fn page(state: &State) -> Simulator<'_, Message> {
		Simulator::with_size(
			iced::Settings::default(),
			iced::Size::new(700.0, 1200.0),
			view(state),
		)
	}

	fn view(state: &State) -> iced::Element<'_, Message> {
		crate::ui::view(state)
	}

	fn click(state: &mut State, caption: &str) {
		let messages: Vec<_> = {
			let mut ui = page(state);
			ui.click(caption)
				.unwrap_or_else(|error| panic!("no {caption}: {error}"));
			ui.into_messages().collect()
		};
		for message in messages {
			let task = crate::app::update(state, message);
			finish(state, task);
		}
	}

	#[test]
	fn what_is_measured_is_listed_written_down_and_removed() {
		let (folder, mut state) = state();
		state.screen = crate::app::Screen::Measurements;
		assert!(page(&state).find("Weight").is_ok());
		assert!(page(&state).find("Body, written down by hand").is_ok());
		assert!(page(&state).find("Not used now").is_err());

		// One of their own opens once it is made.
		click(&mut state, "New measurement");
		let _ = metrics::update(&mut state, metrics::Action::NewName("Pages".into()));
		let _ = metrics::update(&mut state, metrics::Action::NewKind(Kind::Flow));
		click(&mut state, "Create");
		reread(&mut state);
		assert!(page(&state).find("Not used now").is_ok());
		let _ = update(&mut state, Action::Value("a few".into()));
		assert!(!can_write_down(&state));
		click(&mut state, "Write it down");
		assert!(page(&state).find("Enter a number").is_ok());
		let _ = update(&mut state, Action::Value("12".into()));
		assert!(can_write_down(&state));
		click(&mut state, "Write it down");
		assert_eq!(state.metrics.error, None);
		reread(&mut state);
		assert_eq!(open(&state).unwrap().latest.unwrap().1, 12.0);
		assert!(page(&state).find("Not used now").is_err());

		// Removing it takes a yes, as what was written down goes too.
		click(&mut state, "Remove from the list");
		assert!(open(&state).is_some());
		click(&mut state, "Keep");
		click(&mut state, "Remove from the list");
		click(&mut state, "Remove");
		reread(&mut state);
		assert!(page(&state).find("Pages").is_err());
		let kept = Kept::at(folder.path().join("zenosyne.sqlite3"));
		assert!(kept.definitions().unwrap().is_empty());

		let weight = state.metrics.current.measurements[0].metric.key.clone();
		let _ = update(&mut state, Action::Toggle(weight));
		assert!(page(&state).find("Remove from the list").is_err());
		preview("measurements", (700.0, 700.0), view, &mut state);
	}
}

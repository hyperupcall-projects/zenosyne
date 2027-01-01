//! Measurements (More → Measurements): every series of numbers that
//! objectives, habits and dashboards go by. The desktop's is in
//! `desktop/ui/measurements.rs`.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::metrics::followed::{DESCRIPTION, NONE_YET, REMOVES_READINGS};
use zenosyne_core::metrics::{self, Current, Measurement, Store};
use zenosyne_core::motion::Cue;

use crate::dashboards::chart::Picture;
use crate::editor::worker;
use crate::metrics::{NewMetric, NumberField, Numbers};

/// How many of the last values are listed.
const LAST: usize = 7;
/// The room a chart is drawn for until it has been measured.
const ROOM: (f32, f32) = (300.0, 150.0);

/// Changes the measurements in the database and reads them again, so that the
/// page need not wait for the next look for changes.
async fn change(
	write: impl FnOnce(Store) -> Result<(), String> + Send + 'static,
	mut numbers: Signal<Current>,
) -> Result<(), String> {
	let read = worker(move || {
		let path = zenosyne_core::task_db::path().ok_or("There is no place to keep it")?;
		write(Store::at(&path))?;
		metrics::current(&path, zenosyne_core::clock::now().date_naive())
	})
	.await?;
	numbers.set(read);
	Ok(())
}

#[component]
pub(crate) fn MeasurementsPage() -> Element {
	let Numbers(numbers) = use_context();
	let mut making = use_signal(|| false);
	let mut open = use_signal(|| None::<String>);
	let mut error = use_signal(|| None::<String>);
	let numbers_read = numbers.read();
	let (used, unused): (Vec<_>, Vec<_>) = numbers_read
		.measurements
		.iter()
		.cloned()
		.partition(Measurement::in_use);
	let list = move |measurements: Vec<Measurement>| {
		rsx! {
			for measurement in measurements {
				Row {
					key: "{measurement.metric.key}",
					open: open.read().as_deref() == Some(measurement.metric.key.as_str()),
					on_toggle: {
						let key = measurement.metric.key.as_str().to_owned();
						move |()| {
							error.set(None);
							let shown = open.peek().as_deref() == Some(key.as_str());
							open.set((!shown).then(|| key.clone()));
						}
					},
					on_error: move |message| error.set(Some(message)),
					measurement,
				}
			}
		}
	};
	rsx! {
		main { class: "life-page", aria_label: "Measurements",
			header { class: "measure-head",
				{crate::page_title::view(zenosyne_core::quick_menu::Page::Measurements, "Measurements")}
				button {
					class: "btn small",
					r#type: "button",
					aria_haspopup: "dialog",
					onclick: move |_| making.set(true),
					"New"
				}
			}
			div { class: "life-areas",
				p { class: "hint measure-about", "{DESCRIPTION}" }
				if let Some(error) = &*error.read() {
					p { class: "error-text", role: "alert", "{error}" }
				}
				if used.is_empty() && unused.is_empty() {
					p { class: "empty-note", "{NONE_YET}" }
				}
				if !used.is_empty() {
					section { class: "life-group",
						h2 { "In use" span { class: "life-count", "{used.len()}" } }
						{list(used)}
					}
				}
				if !unused.is_empty() {
					section { class: "life-group",
						h2 { "Not used now" span { class: "life-count", "{unused.len()}" } }
						{list(unused)}
					}
				}
			}
			if making() {
				div {
					class: "modal-backdrop",
					onclick: move |_| making.set(false),
					Back { undo: move |()| making.set(false) }
					div {
						class: "modal",
						role: "dialog",
						aria_modal: "true",
						aria_label: "New measurement",
						onclick: move |event| event.stop_propagation(),
						div { class: "modal-head",
							h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Measurements)} "New measurement" }
							div { class: "spacer" }
							button {
								class: "modal-close",
								r#type: "button",
								title: "Close",
								onclick: move |_| making.set(false),
								"×"
							}
						}
						NewMetric {
							name: String::new(),
							on_back: move |()| making.set(false),
							on_made: move |metric: metrics::Metric| {
								making.set(false);
								open.set(Some(metric.key.as_str().to_owned()));
								crate::motion::cue(Cue::Add);
								spawn(async move {
									if let Err(message) = change(|_| Ok(()), numbers).await {
										error.set(Some(message));
									}
								});
							},
						}
					}
				}
			}
		}
	}
}

/// One measurement: its last value, and once it is open where that comes from
/// and goes to.
#[component]
fn Row(
	measurement: Measurement,
	open: bool,
	on_toggle: EventHandler<()>,
	on_error: EventHandler<String>,
) -> Element {
	let today = zenosyne_core::clock::now().date_naive();
	let key = &measurement.metric.key;
	rsx! {
		article { class: "life-objective", "data-measurement": "{key}",
			button {
				class: "measure-row",
				r#type: "button",
				aria_expanded: open.to_string(),
				onclick: move |_| on_toggle.call(()),
				span { class: "measure-name",
					strong { "{measurement.metric.name}" }
					span { class: "hint", "{measurement.source()}" }
				}
				span { class: "measure-value",
					strong { {measurement.value().unwrap_or_else(|| "–".to_owned())} }
					if let Some(when) = measurement.when(today) {
						span { class: "hint", "{when}" }
					}
				}
			}
			if !measurement.used_by.is_empty() {
				ul { class: "measure-uses hint", aria_label: "Used by",
					for (index, used) in measurement.used_by.iter().enumerate() {
						li { key: "{index}", "{used.label()}" }
					}
				}
			}
			if open {
				Details { measurement: measurement.clone(), today, on_error }
			}
		}
	}
}

#[component]
fn Details(
	measurement: ReadSignal<Measurement>,
	today: chrono::NaiveDate,
	on_error: EventHandler<String>,
) -> Element {
	let Numbers(numbers) = use_context();
	let mut spot = use_signal(|| None);
	let mut typed = use_signal(String::new);
	let mut confirming = use_signal(|| false);
	let mut saving = use_signal(|| false);
	let shown = measurement.read();
	let name = &shown.metric.name;
	let mut remove = move || {
		let key = measurement.peek().metric.key.clone();
		if saving() {
			return;
		}
		saving.set(true);
		spawn(async move {
			let done = change(move |store| store.delete_measurement(&key), numbers).await;
			saving.set(false);
			if let Err(message) = done {
				on_error.call(message);
			}
		});
	};
	let mut write_down = move || {
		let at = zenosyne_core::clock::now().naive_local();
		let reading = measurement.peek().reading(&typed.peek(), at);
		match reading {
			Err(message) => on_error.call(message),
			Ok(_) if saving() => {}
			Ok(reading) => {
				let row = format!("[data-measurement=\"{}\"]", reading.metric);
				saving.set(true);
				spawn(async move {
					let done = change(move |store| store.put_reading(&reading), numbers).await;
					saving.set(false);
					match done {
						Ok(()) => {
							typed.set(String::new());
							crate::motion::cue_on(Cue::Add, &row);
						}
						Err(message) => on_error.call(message),
					}
				});
			}
		}
	};
	rsx! {
		if let Some(content) = shown.chart(today) {
			div { class: "measure-chart",
				Picture {
					content,
					room: ROOM,
					label: "{name} over the last 90 days",
					spot: spot(),
					on_spot: move |to| spot.set(to),
				}
			}
		}
		if shown.metric.manual {
			form {
				class: "metric-line",
				onsubmit: move |event| {
					event.prevent_default();
					write_down();
				},
				NumberField {
					label: "Value today",
					value: typed(),
					on_input: move |text| typed.set(text),
				}
				span { class: "hint", "{shown.metric.shown.symbol()}" }
				button { class: "btn small", r#type: "submit", disabled: saving(), "Write it down" }
			}
		}
		dl { class: "life-facts hint",
			for (when, value) in shown.last(LAST, today) {
				dt { key: "{when}", "{when}" }
				dd { "{value}" }
			}
		}
		if shown.recent.is_empty() {
			p { class: "hint", "Nothing recorded in the last 90 days." }
		}
		if shown.can_be_removed() {
			if confirming() {
				Back { undo: move |()| confirming.set(false) }
				p { class: "hint", "Remove {name}? {REMOVES_READINGS}" }
				div { class: "metric-line",
					button {
						class: "btn small danger",
						r#type: "button",
						disabled: saving(),
						onclick: move |_| remove(),
						"Remove"
					}
					button {
						class: "btn small",
						r#type: "button",
						onclick: move |_| confirming.set(false),
						"Keep"
					}
				}
			} else {
				div { class: "metric-line",
					button {
						class: "btn small",
						r#type: "button",
						disabled: saving(),
						onclick: move |_| {
							if measurement.peek().is_own() {
								confirming.set(true);
							} else {
								remove();
							}
						},
						"Remove from the list"
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use chrono::Days;
	use zenosyne_core::config::{Config, PERSONAL_AREA};
	use zenosyne_core::metrics::{
		Better, Comparison, Definition, Kind, MeasurementRule, MetricKey, Reader, Rule, Target,
		Unit, followed,
	};

	use super::*;

	#[component]
	fn Preview(current: Current, open: bool) -> Element {
		let numbers = use_signal(|| current.clone());
		use_context_provider(|| Numbers(numbers));
		let today = zenosyne_core::clock::now().date_naive();
		rsx! {
			MeasurementsPage {}
			if open {
				for measurement in current.measurements {
					Details { key: "{measurement.metric.key}", measurement, today, on_error: |_| {} }
				}
			}
		}
	}

	fn render(current: Current, open: bool) -> String {
		let mut dom = VirtualDom::new_with_props(Preview, PreviewProps { current, open });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn the_page_lists_what_is_measured_and_what_for() {
		let today = zenosyne_core::clock::now().date_naive();
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("zenosyne.sqlite3");
		let store = Store::at(&path);
		for (ago, kg) in [(9, 91.0), (1, 90.0)] {
			store.put_weight(today - Days::new(ago), kg).unwrap();
		}
		let stairs = Definition::new("Stairs", Unit::default(), Kind::Flow, Better::Higher);
		store.put_definition(&stairs).unwrap();
		let mut config = Config::default();
		let projects = &mut config.projects;
		let goal = projects.add_goal(PERSONAL_AREA, "Fit".into()).unwrap();
		let id = projects
			.add_objective(PERSONAL_AREA, goal, "Lighter".into())
			.unwrap();
		let weight = Reader::recent(&path, today)
			.unwrap()
			.metric(&MetricKey::weight())
			.unwrap()
			.unwrap();
		let mut target = Target::for_metric(&weight);
		target.rule = Rule::new(Comparison::Below, 85.0);
		let rule = MeasurementRule::new(target, None, today);
		store.put_rule(&rule).unwrap();
		projects.objective_mut(id).unwrap().measure_by(&rule, today);
		followed::refresh(&path, today).unwrap();
		let current = metrics::current_for(&path, &config.projects, today).unwrap();

		let html = render(current.clone(), false);
		let at = |text: &str| {
			html.find(text)
				.unwrap_or_else(|| panic!("{text} is missing from {html}"))
		};
		assert!(at(">In use") < at(">Weight<"));
		assert!(at(">Weight<") < at(">90 kg<"));
		assert!(at(">90 kg<") < at("Objective: Lighter"));
		assert!(at("Objective: Lighter") < at(">Not used now"));
		assert!(at(">Not used now") < at(">Stairs<"));
		assert!(!html.contains("Write it down"), "all are closed");

		let html = render(current, true);
		for text in [
			"over the last 90 days",
			"Write it down",
			">91 kg<",
			"Nothing recorded in the last 90 days.",
			"Remove from the list",
		] {
			assert!(html.contains(text), "{text} is missing from {html}");
		}
		assert_eq!(
			html.matches("Remove from the list").count(),
			1,
			"what is in use stays"
		);
		assert!(render(Current::default(), false).contains("Nothing is being measured yet"));
	}
}

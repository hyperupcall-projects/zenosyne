//! Quick menu → Me: weight, height, birthday and gender. What they are for and how
//! they are read is in [`zenosyne_core::me`].

use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::food::Store;
use zenosyne_core::food::profile::Gender;
use zenosyne_core::food::store::latest_weight;
use zenosyne_core::me::{self, Fields, Form};

use crate::editor::worker;
use crate::food::widgets::{Dialog, NumberField, segments};

/// Whether the sheet is open, so that any page can open it.
#[derive(Clone, Copy)]
pub(crate) struct Showing(pub Signal<bool>);

/// Opens the sheet over the page in view.
pub(crate) fn open() {
	if let Some(Showing(mut showing)) = try_consume_context() {
		showing.set(true);
	}
}

#[component]
pub(crate) fn MeSheet(config: Signal<Config>, on_close: EventHandler<()>) -> Element {
	let weight = use_resource(|| {
		worker(|| {
			Store::open()?
				.weights()
				.map(|weights| latest_weight(&weights))
		})
	});
	let weight = weight.read().clone();
	match weight {
		Some(Ok(weight_kg)) => rsx! { Person { config, weight_kg, on_close } },
		Some(Err(message)) => rsx! {
			Dialog { title: "Me", place: zenosyne_core::quick_menu::Page::Me, on_close,
				p { class: "error-text", role: "alert", "{message}" }
			}
		},
		None => rsx! {
			Dialog { title: "Me", place: zenosyne_core::quick_menu::Page::Me, on_close,
				p { class: "hint", role: "status", "Loading…" }
			}
		},
	}
}

#[component]
fn Person(config: Signal<Config>, weight_kg: Option<f64>, on_close: EventHandler<()>) -> Element {
	let opened = use_hook(|| {
		let config = config.peek();
		Form::new(&config.food, weight_kg, config.appearance.units())
	});
	let units = opened.units;
	let weight = use_signal(|| opened.fields.weight.clone());
	let height = use_signal(|| opened.fields.height.clone());
	let inches = use_signal(|| opened.fields.inches.clone());
	let mut birthday = use_signal(|| opened.fields.birthday.clone());
	let mut gender = use_signal(|| opened.fields.gender);
	let mut problem = use_signal(|| None::<String>);
	let mut saving = use_signal(|| false);
	let form = use_memo(move || {
		let mut form = opened.clone();
		form.fields = Fields {
			birthday: birthday(),
			gender: gender(),
			height: height(),
			inches: inches(),
			weight: weight(),
		};
		form
	});
	let today = crate::day::today(&config.read().calendar);
	let save = use_callback(move |()| {
		if saving() || !form.peek().is_changed() {
			return;
		}
		saving.set(true);
		spawn(async move {
			match store(config, form.peek().clone(), today).await {
				Ok(()) => on_close.call(()),
				Err(message) => {
					problem.set(Some(message));
					saving.set(false);
				}
			}
		});
	});
	rsx! {
		Dialog {
			title: "Me",
			place: zenosyne_core::quick_menu::Page::Me,
			on_close,
			unsaved: form.read().is_changed(),
			footer: rsx! {
				button {
					class: "btn primary",
					r#type: "button",
					disabled: saving() || !form.read().is_changed(),
					onclick: move |_| save.call(()),
					"Save"
				}
			},
			p { class: "hint", "{me::DESCRIPTION}" }
			if let Some(problem) = problem() {
				p { class: "error-text", role: "alert", "{problem}" }
			}
			NumberField {
				label: "Weight",
				value: weight,
				unit: units.weight_unit(),
				on_enter: move |()| save.call(()),
			}
			if units.in_miles() {
				div { class: "food-fields",
					NumberField { label: "Height", value: height, unit: "ft", on_enter: move |()| save.call(()) }
					NumberField { label: "Inches", value: inches, unit: "in", on_enter: move |()| save.call(()) }
				}
			} else {
				NumberField { label: "Height", value: height, unit: "cm", on_enter: move |()| save.call(()) }
			}
			label { class: "food-field",
				span { class: "food-field-label", "Birthday" }
				input {
					class: "client-input",
					r#type: "date",
					max: "{today}",
					value: "{birthday}",
					onchange: move |event| birthday.set(event.value()),
				}
				if let Some(age) = me::age_label(&birthday.read(), today) {
					span { class: "hint", "{age}" }
				}
			}
			div { class: "food-field",
				span { class: "food-field-label", "aria-hidden": "true", "Gender" }
				{segments(
					"Gender",
					Gender::ALL.map(|gender| (gender, gender.label())),
					gender(),
					move |choice| gender.set(Some(choice)),
				)}
			}
		}
	}
}

/// Saves what was changed: the settings, then the weight.
async fn store(
	mut config: Signal<Config>,
	form: Form,
	today: chrono::NaiveDate,
) -> Result<(), String> {
	let weight_kg = form.new_weight()?;
	// Before anything is written, so that a mistake saves nothing.
	form.apply(&mut config.peek().food.clone(), today)?;
	let saved = worker(move || {
		let saved = zenosyne_core::config::update(|config: &mut Config| {
			form.apply(&mut config.food, today).map(|()| config.clone())
		})
		.map_err(|error| format!("Could not save: {error}"))??;
		me::record(&Store::open()?, &saved.food, weight_kg, today)?;
		Ok(saved)
	})
	.await?;
	config.set(saved);
	Ok(())
}

#[cfg(test)]
mod tests {
	use std::time::Duration;

	use zenosyne_core::units::{DistanceUnit, WeightUnit};

	use super::*;

	/// Draws the sheet over the settings and the weights of the test's own
	/// storage, once it has read them.
	fn render(config: Config) -> String {
		fn app() -> Element {
			let config = use_context::<Config>();
			let config = use_signal(|| config);
			rsx! { MeSheet { config, on_close: |()| {} } }
		}
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		runtime.block_on(async {
			let mut dom = VirtualDom::new(app).with_root_context(config);
			dom.rebuild_in_place();
			for _ in 0..100 {
				let html = dioxus_ssr::render(&dom);
				if !html.contains("Loading…") {
					return html;
				}
				let _ = tokio::time::timeout(Duration::from_millis(200), dom.wait_for_work()).await;
				dom.render_immediate(&mut dioxus::core::NoOpMutations);
			}
			panic!("the sheet never loaded");
		})
	}

	fn person() -> Config {
		let mut config = Config::default();
		config.food.birthday = chrono::NaiveDate::from_ymd_opt(1994, 5, 17);
		config.food.height_cm = Some(178.0);
		config.food.gender = Some(Gender::NonBinary);
		config
	}

	#[test]
	fn the_sheet_asks_for_each_in_the_chosen_units() {
		assert!(zenosyne_core::config::isolated());
		let metric = render(person());
		for wanted in [
			"aria-label=\"Me\"",
			"Weight (kg)",
			"Height (cm)",
			"value=\"178\"",
			"value=\"1994-05-17\"",
			" years old",
			"Non-binary",
		] {
			assert!(metric.contains(wanted), "{wanted}: {metric}");
		}
		assert!(!metric.contains("Inches"), "{metric}");

		let mut config = person();
		config.appearance.distance_unit = DistanceUnit::Miles;
		config.appearance.weight_unit = WeightUnit::Pounds;
		let imperial = render(config);
		for wanted in [
			"Weight (lb)",
			"Height (ft)",
			"Inches (in)",
			"value=\"5\"",
			"value=\"10\"",
		] {
			assert!(imperial.contains(wanted), "{wanted}: {imperial}");
		}
	}

	#[test]
	fn nothing_is_assumed_before_it_is_entered() {
		let html = render(Config::default());
		assert!(!html.contains("aria-pressed=\"true\""), "{html}");
		assert!(!html.contains("years old"), "{html}");
	}
}

//! Numbers from everywhere in the app (see [`zenosyne_core::metrics`]): what
//! the screens read, the sheet one is chosen from, and the fields of the rule
//! it is held against. The desktop's are in `desktop/ui/target_editor.rs`.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::metrics::{
	Agg, Better, Comparison, Current, Definition, Edit, Group, Kind, Metric, Store, TargetForm,
	Unit, Window,
};

use crate::editor::worker;

/// How everything measured by a metric stands, kept up to date by the
/// database watcher.
#[derive(Clone, Copy)]
pub struct Numbers(pub Signal<Current>);

/// A drop-down whose options are told apart by their place.
pub(crate) fn choose<T: Clone + PartialEq + 'static>(
	label: &'static str,
	options: Vec<T>,
	chosen: &T,
	name: impl Fn(&T) -> String,
	mut on_pick: impl FnMut(T) + 'static,
) -> Element {
	let place = options.iter().position(|option| option == chosen);
	let names: Vec<_> = options.iter().map(name).collect();
	rsx! {
		select {
			class: "client-input metric-choice",
			aria_label: "{label}",
			onchange: move |event: FormEvent| {
				if let Some(option) = event
					.value()
					.parse::<usize>()
					.ok()
					.and_then(|place| options.get(place))
				{
					on_pick(option.clone());
				}
			},
			for (index, name) in names.into_iter().enumerate() {
				option { key: "{index}", value: "{index}", selected: place == Some(index), "{name}" }
			}
		}
	}
}

/// The button that shows which metric is chosen, and the sheet to choose
/// another from. `among` says which ones are offered, if not all of them.
#[component]
pub fn MetricField(
	name: Option<String>,
	#[props(default)] among: Option<Callback<Metric, bool>>,
	on_pick: EventHandler<Metric>,
) -> Element {
	let mut open = use_signal(|| false);
	rsx! {
		button {
			class: "btn metric-field",
			r#type: "button",
			aria_haspopup: "dialog",
			onclick: move |_| open.set(true),
			span { {name.unwrap_or_else(|| "Choose a measurement…".to_owned())} }
			span { aria_hidden: "true", "›" }
		}
		if open() {
			MetricSheet {
				among,
				on_close: move |()| open.set(false),
				on_pick: move |metric| {
					open.set(false);
					on_pick.call(metric);
				},
			}
		}
	}
}

/// Every metric there is, by where it comes from, with a search over them and
/// a way to make up another. Where only some are offered none can be made up,
/// as it might not be one of them.
#[component]
pub fn MetricSheet(
	#[props(default)] among: Option<Callback<Metric, bool>>,
	on_pick: EventHandler<Metric>,
	on_close: EventHandler<()>,
) -> Element {
	let Numbers(current) = use_context();
	let mut query = use_signal(String::new);
	let mut making = use_signal(|| false);
	let current = current.read();
	let typed = query.read().trim().to_owned();
	let groups: Vec<(Group, Vec<Metric>)> = Group::ALL
		.into_iter()
		.map(|group| {
			let metrics = current
				.catalog
				.iter()
				.filter(|metric| metric.group == group && metric.matches(&typed))
				.filter(|metric| among.is_none_or(|among| among.call((*metric).clone())))
				.cloned()
				.collect::<Vec<_>>();
			(group, metrics)
		})
		.filter(|(_, metrics)| !metrics.is_empty())
		.collect();
	let make = if typed.is_empty() {
		"Make up your own…".to_owned()
	} else {
		format!("Make up “{typed}”…")
	};
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |event| {
				event.stop_propagation();
				on_close.call(());
			},
			Back { undo: on_close }
			div {
				class: "modal metric-sheet",
				role: "dialog",
				aria_modal: "true",
				aria_label: "Choose a measurement",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Measurements)} if making() { "A measurement of your own" } else { "Measurements" } }
					div { class: "spacer" }
					button {
						class: "modal-close",
						r#type: "button",
						title: "Close",
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				if making() {
					Back { undo: move |()| making.set(false) }
					NewMetric { name: typed, on_made: on_pick, on_back: move |()| making.set(false) }
				} else {
					div { class: "modal-body",
						input {
							class: "client-input",
							r#type: "search",
							placeholder: "Search: weight, protein, an app…",
							aria_label: "Search",
							initial_value: "{query}",
							oninput: move |event| query.set(event.value()),
						}
						if groups.is_empty() {
							p { class: "empty-note", "Nothing Zenosyne records goes by that name." }
						}
						for (group, metrics) in groups {
							section { key: "{group.label()}", class: "metric-group",
								h3 { "{group.label()}" }
								for metric in metrics {
									button {
										key: "{metric.key}",
										class: "metric-row",
										r#type: "button",
										onclick: {
											let metric = metric.clone();
											move |_| on_pick.call(metric.clone())
										},
										span { "{metric.name}" }
										span { class: "hint", "{metric.shown.symbol()}" }
									}
								}
							}
						}
						if among.is_none() {
							button {
								class: "btn",
								r#type: "button",
								onclick: move |_| making.set(true),
								"{make}"
							}
						}
					}
				}
			}
		}
	}
}

/// What makes up a metric of the person's own.
#[component]
pub(crate) fn NewMetric(
	name: String,
	on_made: EventHandler<Metric>,
	on_back: EventHandler<()>,
) -> Element {
	let Numbers(mut current) = use_context();
	let mut name = use_signal(|| name);
	let mut unit = use_signal(String::new);
	let mut kind = use_signal(Kind::default);
	let mut better = use_signal(Better::default);
	let mut error = use_signal(|| None::<String>);
	let mut saving = use_signal(|| false);
	let mut create = move || {
		if saving() {
			return;
		}
		if name.read().trim().is_empty() {
			error.set(Some("Give it a name".into()));
			return;
		}
		let definition = Definition::new(&name.read(), Unit::parse(&unit.read()), kind(), better());
		let metric = definition.metric();
		saving.set(true);
		spawn(async move {
			let saved = worker(move || match zenosyne_core::task_db::path() {
				Some(path) => Store::at(path).put_definition(&definition),
				None => Ok(()),
			})
			.await;
			saving.set(false);
			match saved {
				Ok(()) => {
					current.write().catalog.push(metric.clone());
					on_made.call(metric);
				}
				Err(message) => error.set(Some(message)),
			}
		});
	};
	rsx! {
		form {
			class: "modal-body",
			onsubmit: move |event| {
				event.prevent_default();
				event.stop_propagation();
				create();
			},
			p { class: "hint",
				"You write it down yourself, under Measurements or on a dashboard, and can hold it against a rule like any other."
			}
			label { class: "metric-label",
				"Name"
				input {
					class: "client-input",
					r#type: "text",
					placeholder: "Pages read",
					initial_value: "{name}",
					oninput: move |event| {
						error.set(None);
						name.set(event.value());
					},
				}
			}
			label { class: "metric-label",
				"Unit"
				input {
					class: "client-input",
					r#type: "text",
					placeholder: "pages (optional)",
					initial_value: "{unit}",
					oninput: move |event| unit.set(event.value()),
				}
			}
			{choose("Kind", Kind::ALL.to_vec(), &kind(), |kind| kind.label().to_owned(), move |to| kind.set(to))}
			label { class: "metric-label",
				"What is good"
				{choose(
					"What is good",
					vec![Better::Higher, Better::Lower, Better::Neither],
					&better(),
					|better| better.label().to_owned(),
					move |to| better.set(to),
				)}
			}
			if let Some(error) = &*error.read() {
				p { class: "error-text", role: "alert", "{error}" }
			}
			div { class: "metric-line",
				button { class: "btn primary", r#type: "submit", disabled: saving(), "Create" }
				button { class: "btn", r#type: "button", onclick: move |_| on_back.call(()), "Back" }
			}
		}
	}
}

fn number(
	label: &'static str,
	value: &str,
	edit: fn(String) -> Edit,
	on: EventHandler<Edit>,
) -> Element {
	rsx! {
		NumberField { label, value: value.to_owned(), on_input: move |typed| on.call(edit(typed)) }
	}
}

/// A number being typed. The page is drawn again for every digit, and a field
/// that is given its text each time loses those typed in the meantime. So it
/// is only given one that did not come from it, such as when another metric
/// clears the number, and then starts over.
#[component]
pub(crate) fn NumberField(
	label: &'static str,
	value: String,
	on_input: EventHandler<String>,
) -> Element {
	let mut typed = use_hook(|| CopyValue::new(value.clone()));
	let mut given = use_hook(|| CopyValue::new(0_u32));
	if *typed.peek() != value {
		typed.set(value.clone());
		given += 1;
	}
	rsx! {
		for given in [given()] {
			input {
				key: "{given}",
				class: "client-input metric-number",
				r#type: "text",
				inputmode: "decimal",
				placeholder: "Number",
				aria_label: "{label}",
				initial_value: "{value}",
				oninput: move |event| {
					typed.set(event.value());
					on_input.call(event.value());
				},
			}
		}
	}
}

/// The rule alone: "at least", 150, "g".
pub fn rule_fields(form: &TargetForm, on: EventHandler<Edit>) -> Element {
	let target = form.target();
	let is = target.rule.is;
	let units = form.units();
	rsx! {
		div { class: "metric-line",
			{choose("Rule", Comparison::ALL.to_vec(), &is, |is| is.label().to_owned(), move |is| on.call(Edit::Comparison(is)))}
			{number("Number", &form.value, Edit::Value, on)}
			if let Some(second) = is.second() {
				span { class: "hint", "{second}" }
				{number("Second number", &form.other, Edit::Other, on)}
			}
			if units.len() > 1 {
				{choose("Unit", units, &target.unit, |unit| unit.symbol().to_owned(), move |unit| on.call(Edit::Unit(unit)))}
			} else {
				span { class: "hint", "{target.unit.symbol()}" }
			}
		}
	}
}

/// Over how long each number is taken, and which one when there are several.
pub fn window_fields(form: &TargetForm, windows: &[Window], on: EventHandler<Edit>) -> Element {
	let target = form.target();
	let kind = form.kind();
	rsx! {
		div { class: "metric-line",
			{choose("Over", windows.to_vec(), &target.window, |window| window.label(), move |window| on.call(Edit::Window(window)))}
			if target.window != Window::Day {
				{choose("Taking", Agg::choices(kind).to_vec(), &target.agg, move |agg| agg.label(kind).to_owned(), move |agg| on.call(Edit::Agg(agg)))}
			}
		}
	}
}

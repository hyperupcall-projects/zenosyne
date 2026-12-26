//! What opens over a dashboard: the list of them, what can be done with one
//! or with a widget, and the small forms.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::dashboards::{Act, LogForm, Over, Page, Question, Template, View};

use super::{Board, Icon, icon, icon_button};
use crate::metrics::choose;

fn sheet(board: Board, title: &str, body: Element) -> Element {
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |event| {
				event.stop_propagation();
				board.send(Act::Close);
			},
			Back { undo: move |()| board.send(Act::Close) }
			div {
				class: "modal dash-sheet",
				role: "dialog",
				aria_modal: "true",
				aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", "{title}" }
					button {
						class: "modal-close",
						r#type: "button",
						title: "Close",
						onclick: move |_| board.send(Act::Close),
						"×"
					}
				}
				div { class: "modal-body", {body} }
			}
		}
	}
}

#[component]
pub(super) fn Sheets() -> Element {
	let board = use_context::<Board>();
	let page = board.page.read();
	let Some(over) = &page.over else {
		return rsx! {};
	};
	match over {
		Over::Dashboards => sheet(board, "Dashboards", dashboards(board, &page)),
		Over::Templates => sheet(
			board,
			"New dashboard",
			rsx! {
				p { class: "hint", "Everything on it can be changed afterwards." }
				{templates(board)}
			},
		),
		Over::Menu => {
			let name = page.dashboard().map(|dashboard| dashboard.name.clone());
			sheet(
				board,
				&name.unwrap_or_default(),
				dashboard_menu(board, &page),
			)
		}
		Over::Name(name) => sheet(board, "Rename", naming(board, name)),
		Over::Delete(question) => deleting(board, question),
		Over::WidgetMenu(id) => match page.views.get(id) {
			Some(view) => {
				let title = if view.title.is_empty() {
					"Note"
				} else {
					&view.title
				};
				sheet(board, title, widget_menu(board, &page, id, view))
			}
			None => rsx! {},
		},
		Over::Table(id) => match page.views.get(id) {
			Some(view) => sheet(board, &view.title, table(view)),
			None => rsx! {},
		},
		Over::Log(log) => sheet(board, &log.metric.name, logging(board, log)),
		Over::Widget(_) => rsx! {},
	}
}

/// What a new dashboard can start from.
pub(super) fn templates(board: Board) -> Element {
	rsx! {
		div { class: "dash-templates",
			for template in Template::ALL {
				button {
					key: "{template.label()}",
					class: "dash-template",
					r#type: "button",
					onclick: move |_| board.send(Act::Create(template)),
					strong { "{template.label()}" }
					span { class: "hint", "{template.hint()}" }
				}
			}
		}
	}
}

fn item(board: Board, label: &str, act: Act) -> Element {
	rsx! {
		button {
			key: "{label}",
			class: "dash-item",
			r#type: "button",
			onclick: move |_| board.send(act.clone()),
			"{label}"
		}
	}
}

/// The dashboards to switch to, and to put in order.
fn dashboards(board: Board, page: &Page) -> Element {
	let all = &page.library.dashboards;
	let count = all.len();
	rsx! {
		div { class: "dash-items",
			for (index, dashboard) in all.iter().enumerate() {
				div { key: "{dashboard.id}", class: "dash-line",
					button {
						class: "dash-item",
						r#type: "button",
						aria_current: (page.current.as_ref() == Some(&dashboard.id)).then_some("page"),
						onclick: {
							let id = dashboard.id.clone();
							move |_| board.send(Act::Choose(id.clone()))
						},
						span { class: "dash-tick",
							if page.current.as_ref() == Some(&dashboard.id) {
								{icon(Icon::Check, 18)}
							}
						}
						span { "{dashboard.name}" }
					}
					if count > 1 {
						{icon_button(
							board,
							Icon::Up,
							"Move up",
							(index > 0).then(|| Act::MoveDashboard(dashboard.id.clone(), false)),
						)}
						{icon_button(
							board,
							Icon::Down,
							"Move down",
							(index + 1 < count).then(|| Act::MoveDashboard(dashboard.id.clone(), true)),
						)}
					}
				}
			}
		}
		button {
			class: "btn",
			r#type: "button",
			onclick: move |_| board.send(Act::ShowTemplates),
			"New dashboard…"
		}
	}
}

fn dashboard_menu(board: Board, page: &Page) -> Element {
	let undo = page.undo_label().map(|label| format!("Undo “{label}”"));
	rsx! {
		div { class: "dash-items",
			{item(board, "Add a widget…", Act::AddWidget(None))}
			{item(
				board,
				if page.editing { "Done editing" } else { "Edit layout" },
				Act::Edit(!page.editing),
			)}
			{item(board, "Rename…", Act::StartNaming)}
			{item(board, "Duplicate", Act::Duplicate)}
			{item(board, "New dashboard…", Act::ShowTemplates)}
			if let Some(undo) = undo {
				{item(board, &undo, Act::Undo)}
			}
			{item(board, "Delete…", Act::AskDelete)}
		}
	}
}

fn widget_menu(board: Board, page: &Page, id: &str, view: &View) -> Element {
	let id = || id.to_owned();
	let others = page
		.library
		.dashboards
		.iter()
		.filter(|other| page.current.as_ref() != Some(&other.id));
	rsx! {
		div { class: "dash-items",
			{item(board, "Change…", Act::EditWidget(id()))}
			if view.has_table() {
				{item(board, "Show as a table", Act::ShowTable(id()))}
			}
			if let Some(metric) = &view.log {
				{item(board, "Write a value down…", Act::StartLog(Box::new(metric.clone())))}
			}
			{item(board, "Duplicate", Act::DuplicateWidget(id()))}
			{item(board, "Move earlier", Act::StepWidget(id(), false))}
			{item(board, "Move later", Act::StepWidget(id(), true))}
			for other in others {
				{item(board, &format!("Move to “{}”", other.name), Act::SendWidget(id(), other.id.clone()))}
			}
			{item(board, "Remove", Act::RemoveWidget(id()))}
		}
	}
}

fn naming(board: Board, name: &str) -> Element {
	rsx! {
		form {
			class: "dash-form",
			onsubmit: move |event| {
				event.prevent_default();
				board.send(Act::SaveName);
			},
			input {
				class: "client-input",
				r#type: "text",
				aria_label: "Name",
				placeholder: "Name",
				initial_value: "{name}",
				onmounted: move |event| async move {
					let _ = event.set_focus(true).await;
				},
				oninput: move |event| board.send(Act::NameTyped(event.value())),
			}
			button {
				class: "btn primary",
				r#type: "submit",
				disabled: name.trim().is_empty(),
				"Rename"
			}
		}
	}
}

fn deleting(board: Board, question: &Question) -> Element {
	sheet(
		board,
		&question.title,
		rsx! {
			p { "{question.text}" }
			div { class: "dash-answers",
				button { class: "btn", r#type: "button", onclick: move |_| board.send(Act::Close), "Cancel" }
				button { class: "btn danger", r#type: "button", onclick: move |_| board.send(Act::Delete), "Delete" }
			}
		},
	)
}

/// A widget's values in words, the newest first.
fn table(view: &View) -> Element {
	let table = view.table(Board::today());
	rsx! {
		if !view.caption.is_empty() {
			p { class: "hint", "{view.caption}" }
		}
		table { class: "dash-table",
			thead {
				tr {
					for (index, name) in table.head.iter().enumerate() {
						th { key: "{index}", scope: "col", "{name}" }
					}
				}
			}
			tbody {
				for (index, row) in table.rows.iter().enumerate() {
					tr { key: "{index}",
						for (index, cell) in row.iter().enumerate() {
							td { key: "{index}", "{cell}" }
						}
					}
				}
			}
		}
	}
}

/// Writing down a value for a metric that is written down by hand.
fn logging(board: Board, log: &LogForm) -> Element {
	let units = log.metric.shown.alternatives();
	rsx! {
		form {
			class: "dash-form",
			onsubmit: move |event| {
				event.prevent_default();
				board.send(Act::SaveLog);
			},
			div { class: "metric-line",
				input {
					class: "client-input metric-number",
					r#type: "text",
					inputmode: "decimal",
					aria_label: "Value",
					placeholder: "Value",
					initial_value: "{log.value}",
					onmounted: move |event| async move {
						let _ = event.set_focus(true).await;
					},
					oninput: move |event| board.send(Act::LogValue(event.value())),
				}
				if units.len() > 1 {
					{choose("Unit", units, &log.unit, |unit| unit.symbol().to_owned(), move |unit| board.send(Act::LogUnit(unit)))}
				} else {
					span { class: "hint", "{log.unit.symbol()}" }
				}
			}
			label { class: "metric-label",
				"Day"
				input {
					class: "client-input",
					r#type: "date",
					value: "{log.day}",
					max: "{Board::today()}",
					onchange: move |event| {
						if let Ok(day) = event.value().trim().parse() {
							board.send(Act::LogDay(day));
						}
					},
				}
			}
			if let Some(error) = &log.error {
				p { class: "error-text", role: "alert", "{error}" }
			}
			button { class: "btn primary", r#type: "submit", "Save" }
		}
	}
}

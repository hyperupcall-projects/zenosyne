//! Picking several tasks in a task list, then editing, ignoring or deleting
//! them together after a warning that says how many will change. What can be
//! picked, what the warning says and what each choice writes are shared with
//! the desktop; see [`zenosyne_core::task_bulk`].

use dioxus::prelude::*;
use zenosyne_core::calendar::Event;
use zenosyne_core::config::Config;
use zenosyne_core::task_bulk::{self as bulk, EditForm, Field, Pending, Selection};
use zenosyne_core::timeblocking::{BacklogSection, Priority};

use crate::day::EditContext;
use crate::editor::worker;

/// How many titles the warning lists before summing up the rest.
const TITLES_LISTED: usize = 5;

/// The picks in one list, and whether an action on them is being written.
/// A list keeps its own: they don't carry over to another.
#[derive(Clone, Copy, PartialEq)]
pub struct Picks {
	pub selection: Signal<Selection>,
	pub running: Signal<bool>,
}

pub fn use_picks() -> Picks {
	Picks {
		selection: use_signal(Selection::default),
		running: use_signal(|| false),
	}
}

/// The box at the start of a task's card that picks it. Its taps stay its
/// own, so the card behind it doesn't open. A task that can't be picked keeps
/// the box's room, so the cards still line up.
pub fn tick(task: &Event, picks: Picks) -> Element {
	let Picks {
		mut selection,
		running,
	} = picks;
	if !bulk::selectable(task) {
		return rsx! { span { class: "bulk-tick", "aria-hidden": "true" } };
	}
	let id = task.id.clone();
	let picked = selection.read().contains(&task.id);
	let title = task.title.clone();
	rsx! {
		label { class: "bulk-tick", onclick: move |event| event.stop_propagation(),
			input {
				r#type: "checkbox",
				aria_label: "Select {title}",
				checked: picked,
				disabled: running(),
				onclick: move |event| event.stop_propagation(),
				onchange: move |_| selection.write().toggle(&id),
			}
		}
	}
}

/// What the bar can do to the picked tasks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
	Edit,
	Ignore,
	Delete,
}

/// Select all, the count picked, and what can be done to them, with the
/// warning each action shows first. Nothing while the list has no task to
/// pick and nothing to report.
#[component]
pub fn BulkBar(
	/// The tasks the list shows, in its order.
	shown: Vec<Event>,
	picks: Picks,
	config: Signal<Config>,
	/// What an edit lays out around; edits wait until a day has loaded.
	context: Option<EditContext>,
	on_saved: EventHandler<()>,
) -> Element {
	let Picks {
		mut selection,
		mut running,
	} = picks;
	let mut form = use_signal(|| None::<EditForm>);
	let mut form_error = use_signal(|| None::<String>);
	let mut pending = use_signal(|| None::<Pending>);
	let mut notice = use_signal(|| None::<String>);
	let mut error = use_signal(|| None::<String>);

	let refs: Vec<&Event> = shown.iter().collect();
	let picked: Vec<Event> = selection
		.read()
		.picked(&refs)
		.into_iter()
		.cloned()
		.collect();
	let count = picked.len();
	let all = selection.read().all_picked(&refs);
	let selectable = refs.iter().any(|task| bulk::selectable(task));

	let request = use_callback(move |kind: Kind| {
		if running() || picked.is_empty() {
			return;
		}
		let action = match kind {
			Kind::Edit => match form.read().as_ref().map(EditForm::edit) {
				Some(Ok(edit)) => bulk::Action::Edit(edit),
				Some(Err(message)) => {
					form_error.set(Some(message));
					return;
				}
				None => return,
			},
			Kind::Ignore => bulk::Action::Ignore,
			Kind::Delete => bulk::Action::Delete,
		};
		let picked: Vec<&Event> = picked.iter().collect();
		pending.set(Some(Pending::new(action, &picked)));
	});

	let write_context = context.clone();
	let listed = shown.clone();
	let confirm = use_callback(move |()| {
		if running() {
			return;
		}
		let Some(mut accepted) = pending() else {
			return;
		};
		let refs: Vec<&Event> = listed.iter().collect();
		let tasks: Option<Vec<Event>> = accepted
			.confirm(&refs)
			.map(|tasks| tasks.into_iter().cloned().collect());
		let Some(tasks) = tasks else {
			// The list changed under the warning: it is counted again and
			// asks again, and nothing is written.
			if accepted.count() == 0 {
				pending.set(None);
				notice.set(Some("The picked tasks are no longer in this list".into()));
			} else {
				pending.set(Some(accepted));
			}
			return;
		};
		let settings = config.peek().calendar.clone();
		let (blocks, events) = match &write_context {
			Some(context) => (
				crate::day::block_events(&context.events, &settings),
				context.events.clone(),
			),
			None if matches!(accepted.action, bulk::Action::Edit(_)) => {
				pending.set(None);
				error.set(Some("Wait for the day to load, then try again".into()));
				return;
			}
			None => (Vec::new(), listed.clone()),
		};
		pending.set(None);
		running.set(true);
		notice.set(None);
		error.set(None);
		let action = accepted.action;
		spawn(async move {
			let ran = action.clone();
			let report = worker(move || {
				let mut writer = bulk::GoogleWriter::new(settings, blocks, &events);
				let report = bulk::run(tasks, &ran, &mut writer);
				if ran == bulk::Action::Ignore {
					for (_, changed) in &report.done {
						if let Some(saved) = changed.first() {
							crate::habits::record_completion(saved);
						}
					}
				}
				Ok(report)
			})
			.await;
			running.set(false);
			match report {
				Ok(report) => {
					let summary = report.summary(&action);
					if report.failed.is_empty() {
						notice.set(Some(summary));
					} else {
						error.set(Some(summary));
					}
					selection.write().clear();
					form.set(None);
				}
				Err(message) => error.set(Some(message)),
			}
			on_saved.call(());
		});
	});

	if !selectable && count == 0 && notice().is_none() && error().is_none() && pending().is_none() {
		return rsx! {};
	}
	let busy = running();
	let editing = form().is_some();
	let ids: Vec<Event> = shown.clone();

	rsx! {
		div { class: "bulk-bar", role: "region", aria_label: "Selected tasks",
			if selectable {
				div { class: "bulk-line",
					label { class: "bulk-all",
						input {
							r#type: "checkbox",
							checked: all,
							disabled: busy,
							onchange: move |_| {
								notice.set(None);
								if all {
									selection.write().clear();
								} else {
									let shown: Vec<&Event> = ids.iter().collect();
									selection.write().pick_all(shown);
								}
							},
						}
						span { "Select all" }
					}
					if count > 0 {
						span { class: "hint", "{count} selected" }
					}
					if busy {
						span { class: "hint", role: "status", "Saving…" }
					}
				}
			}
			if count > 0 {
				div { class: "bulk-line",
					button {
						class: "btn",
						disabled: busy || context.is_none(),
						onclick: move |_| {
							form_error.set(None);
							form.set(if editing { None } else { Some(EditForm::default()) });
						},
						if editing { "Close edit" } else { "Edit" }
					}
					button {
						class: "btn",
						disabled: busy,
						onclick: move |_| request.call(Kind::Ignore),
						"Ignore"
					}
					button {
						class: "btn danger",
						disabled: busy,
						onclick: move |_| request.call(Kind::Delete),
						"Delete"
					}
					button {
						class: "btn",
						disabled: busy,
						onclick: move |_| {
							selection.write().clear();
							form.set(None);
						},
						"Clear"
					}
				}
				if let Some(values) = form() {
					EditFields {
						form: values,
						count,
						busy,
						config,
						error: form_error(),
						on_change: move |values| {
							form_error.set(None);
							form.set(Some(values));
						},
						on_apply: move |()| request.call(Kind::Edit),
						on_cancel: move |()| form.set(None),
					}
				}
			}
			if let Some(message) = notice() {
				p { class: "hint", role: "status", "{message}" }
			}
			if let Some(message) = error() {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			if let Some(waiting) = pending() {
				BulkWarning {
					pending: waiting,
					config,
					busy,
					on_cancel: move |()| pending.set(None),
					on_confirm: move |()| confirm.call(()),
				}
			}
		}
	}
}

/// What to change on every picked task, and the button that asks first.
#[component]
fn EditFields(
	form: EditForm,
	count: usize,
	busy: bool,
	config: Signal<Config>,
	error: Option<String>,
	on_change: EventHandler<EditForm>,
	on_apply: EventHandler<()>,
	on_cancel: EventHandler<()>,
) -> Element {
	let tasks = bulk::tasks_label(count);
	let projects: Vec<(u64, String)> = config
		.read()
		.projects
		.sorted_paths()
		.into_iter()
		.map(|(project, path)| (project.id, path))
		.collect();
	let changed = form.clone();
	let value = match form.field {
		Field::Project => {
			let values = form.clone();
			rsx! {
				select {
					class: "client-input",
					aria_label: "Project",
					onchange: move |event: FormEvent| {
						let mut values = values.clone();
						values.project = event.value().parse().ok();
						on_change.call(values);
					},
					option { value: "", selected: form.project.is_none(), "No project" }
					for (id, path) in projects {
						option { key: "{id}", value: "{id}", selected: form.project == Some(id), "{path}" }
					}
				}
			}
		}
		Field::Priority => {
			let values = form.clone();
			rsx! {
				select {
					class: "client-input",
					aria_label: "Priority",
					onchange: move |event: FormEvent| {
						let mut values = values.clone();
						values.priority = Priority::ALL
							.into_iter()
							.find(|priority| priority.label() == event.value());
						on_change.call(values);
					},
					for priority in Priority::ALL {
						option {
							key: "{priority.label()}",
							value: "{priority.label()}",
							selected: form.priority == Some(priority),
							"{priority.label()}"
						}
					}
					option { value: "", selected: form.priority.is_none(), "No priority" }
				}
			}
		}
		Field::Estimate => {
			let values = form.clone();
			rsx! {
				input {
					class: "client-input",
					r#type: "number",
					inputmode: "numeric",
					min: "1",
					max: "{bulk::MAX_ESTIMATE_MINUTES}",
					placeholder: "Minutes",
					aria_label: "Estimate in minutes",
					value: "{form.estimate}",
					oninput: move |event| {
						let mut values = values.clone();
						values.estimate = event.value();
						on_change.call(values);
					},
				}
			}
		}
		Field::Day => {
			let values = form.clone();
			rsx! {
				input {
					class: "client-input",
					r#type: "date",
					aria_label: "Day",
					value: "{form.day}",
					oninput: move |event| {
						let mut values = values.clone();
						values.day = event.value();
						on_change.call(values);
					},
				}
			}
		}
		Field::Inbox => rsx! { p { class: "hint", "Back to the Inbox, to be triaged again" } },
		Field::Backlog => {
			let values = form.clone();
			rsx! {
				select {
					class: "client-input",
					aria_label: "Plan for",
					onchange: move |event: FormEvent| {
						let mut values = values.clone();
						if let Some(section) = BacklogSection::ALL
							.into_iter()
							.find(|section| section.label() == event.value())
						{
							values.section = section;
						}
						on_change.call(values);
					},
					for section in BacklogSection::ALL {
						option {
							key: "{section.label()}",
							value: "{section.label()}",
							selected: form.section == section,
							"{section.label()}"
						}
					}
				}
			}
		}
	};
	rsx! {
		div { class: "bulk-form",
			label { class: "plan-sort",
				span { "Edit {tasks}" }
				select {
					class: "client-input",
					aria_label: "What to change",
					onchange: move |event: FormEvent| {
						if let Some(field) = Field::named(&event.value()) {
							let mut values = changed.clone();
							values.field = field;
							on_change.call(values);
						}
					},
					for field in Field::ALL {
						option {
							key: "{field.label()}",
							value: "{field.label()}",
							selected: form.field == field,
							"{field.label()}"
						}
					}
				}
			}
			{value}
			if let Some(message) = error {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			div { class: "editor-row",
				button {
					class: "btn primary editor-grow",
					disabled: busy,
					onclick: move |_| on_apply.call(()),
					"Apply to {tasks}…"
				}
				button { class: "btn editor-grow", onclick: move |_| on_cancel.call(()), "Cancel" }
			}
		}
	}
}

/// The "are you sure" over the list while a bulk action waits to go ahead. It
/// names how many tasks will change, in its title and on its button, and
/// lists them. Tapping outside the card puts it away without changing any.
#[component]
pub fn BulkWarning(
	pending: Pending,
	config: Signal<Config>,
	busy: bool,
	on_cancel: EventHandler<()>,
	on_confirm: EventHandler<()>,
) -> Element {
	let warning = pending.warning(&config.read().projects);
	let count = pending.count();
	let titles: Vec<String> = pending.titles.iter().take(TITLES_LISTED).cloned().collect();
	let more = count.saturating_sub(TITLES_LISTED);
	let confirm_class = if warning.destructive {
		"btn danger editor-grow"
	} else {
		"btn primary editor-grow"
	};
	rsx! {
		div { class: "modal-backdrop bulk-backdrop", onclick: move |_| on_cancel.call(()),
			div {
				class: "modal bulk-warning",
				role: "alertdialog",
				aria_modal: "true",
				aria_labelledby: "bulk-warning-title",
				aria_describedby: "bulk-warning-detail",
				onclick: move |event| event.stop_propagation(),
				div { class: "bulk-warning-body",
					h3 { id: "bulk-warning-title", class: "modal-title", "{warning.title}" }
					if pending.recounted {
						p { class: "editor-error", role: "alert",
							"The list changed while this was open, so the count above is new."
						}
					}
					p { id: "bulk-warning-detail", "{warning.detail}" }
					ul { class: "bulk-titles",
						for (index, title) in titles.into_iter().enumerate() {
							li { key: "{index}", "{title}" }
						}
						if more > 0 {
							li { class: "hint", "and {more} more" }
						}
					}
					div { class: "editor-row",
						button { class: "btn editor-grow", onclick: move |_| on_cancel.call(()), "Cancel" }
						button {
							class: "{confirm_class}",
							disabled: busy || count == 0,
							onclick: move |_| on_confirm.call(()),
							"{warning.confirm}"
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::calendar;
	use zenosyne_core::timeblocking as tb;

	fn task(id: &str, title: &str) -> Event {
		let start = calendar::at_clock(tb::UNDATED, 0, 0);
		Event {
			all_day: true,
			..Event::new(
				format!("task:{id}"),
				"tasks:inbox",
				title,
				start,
				start + chrono::Duration::days(1),
			)
		}
	}

	fn tasks() -> Vec<Event> {
		["File the receipt", "Call the plumber", "Renew the passport"]
			.iter()
			.enumerate()
			.map(|(index, title)| task(&index.to_string(), title))
			.collect()
	}

	/// The bar over `shown`, with `picked` already picked. Rendering writes
	/// nothing: no action is taken.
	fn bar(shown: Vec<Event>, picked: &'static [&'static str]) -> String {
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			shown: Vec<Event>,
			picked: &'static [&'static str],
		}
		#[allow(non_snake_case)]
		fn Harness(props: Props) -> Element {
			let picked = props.picked;
			let picks = Picks {
				selection: use_signal(move || {
					let mut selection = Selection::default();
					for id in picked {
						selection.toggle(id);
					}
					selection
				}),
				running: use_signal(|| false),
			};
			let config = use_signal(Config::default);
			let cards = props.shown.iter().map(|task| tick(task, picks));
			rsx! {
				BulkBar { shown: props.shown.clone(), picks, config, context: None, on_saved: |_| {} }
				{cards}
			}
		}
		let mut dom = VirtualDom::new_with_props(Harness, Props { shown, picked });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	fn warning(pending: Pending) -> String {
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			pending: Pending,
		}
		#[allow(non_snake_case)]
		fn Harness(props: Props) -> Element {
			let config = use_signal(Config::default);
			rsx! {
				BulkWarning {
					pending: props.pending.clone(),
					config,
					busy: false,
					on_cancel: |_| {},
					on_confirm: |_| {},
				}
			}
		}
		let mut dom = VirtualDom::new_with_props(Harness, Props { pending });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn every_task_has_a_box_and_the_bar_offers_select_all() {
		let html = bar(tasks(), &[]);
		assert_eq!(html.matches("type=\"checkbox\"").count(), 4, "{html}");
		assert!(html.contains("Select all"), "{html}");
		assert!(
			html.contains("aria-label=\"Select Call the plumber\""),
			"{html}"
		);
		assert!(!html.contains("selected</span>"), "{html}");
		assert!(!html.contains(">Delete<"), "{html}");
	}

	#[test]
	fn picked_tasks_are_counted_with_their_actions_beside() {
		let html = bar(tasks(), &["task:0", "task:2"]);
		assert!(html.contains("2 selected"), "{html}");
		for action in [">Edit<", ">Ignore<", ">Delete<", ">Clear<"] {
			assert!(html.contains(action), "{action}: {html}");
		}
	}

	#[test]
	fn a_list_with_nothing_to_pick_has_no_bar() {
		assert!(!bar(Vec::new(), &[]).contains("bulk-bar"));
		let mut sending = task("s", "Sending");
		sending.details.sending = true;
		let html = bar(vec![sending], &[]);
		assert!(!html.contains("bulk-bar"), "{html}");
		assert!(!html.contains("type=\"checkbox\""), "{html}");
	}

	#[test]
	fn the_warning_says_how_many_will_change_and_lists_them() {
		let shown = tasks();
		let refs: Vec<&Event> = shown.iter().collect();
		let html = warning(Pending::new(bulk::Action::Delete, &refs));
		assert!(html.contains("role=\"alertdialog\""), "{html}");
		assert!(html.contains("Delete 3 tasks?"), "{html}");
		assert!(html.contains(">Delete 3 tasks<"), "{html}");
		assert!(html.contains("Call the plumber"), "{html}");
		assert!(html.contains("btn danger"), "{html}");

		let html = warning(Pending::new(bulk::Action::Ignore, &refs[..1]));
		assert!(html.contains("Ignore 1 task?"), "{html}");
		assert!(html.contains(">Ignore 1 task<"), "{html}");
	}

	#[test]
	fn a_long_warning_sums_up_the_titles_it_does_not_list() {
		let many: Vec<Event> = (0..8)
			.map(|index| task(&index.to_string(), &format!("Chore {index}")))
			.collect();
		let refs: Vec<&Event> = many.iter().collect();
		let html = warning(Pending::new(bulk::Action::Edit(bulk::Edit::Inbox), &refs));
		assert!(html.contains("Change 8 tasks?"), "{html}");
		assert!(html.contains("Chore 4"), "{html}");
		assert!(!html.contains("Chore 5"), "{html}");
		assert!(html.contains("and 3 more"), "{html}");
	}

	#[test]
	fn a_recounted_warning_says_the_list_changed() {
		let shown = tasks();
		let refs: Vec<&Event> = shown.iter().collect();
		let mut pending = Pending::new(bulk::Action::Delete, &refs);
		assert!(pending.confirm(&refs[..2]).is_none());
		let html = warning(pending);
		assert!(html.contains("Delete 2 tasks?"), "{html}");
		assert!(
			html.contains("The list changed while this was open"),
			"{html}"
		);
	}
}

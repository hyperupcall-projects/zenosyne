//! A task list: the field that finds or adds a task, the tasks under their
//! headings or a card at a time, and the bar that says what was just done.
//! Holding a task down picks it, and a card is swiped off with a finger.

use crate::back::Back;
use chrono::Duration;
use dioxus::prelude::*;
use zenosyne_core::calendar::task_metadata::prose;
use zenosyne_core::calendar::task_sort::InboxSort;
use zenosyne_core::calendar::{Event, deadline};
use zenosyne_core::config::Config;
use zenosyne_core::task_bulk::{self as bulk, Action, Edit};
use zenosyne_core::task_edit;
use zenosyne_core::task_list::{self as lists, Finder, Group, RowMeta, duration};
use zenosyne_core::theme::task_icons::TaskIcon;
use zenosyne_core::timeblocking::{self as tb, BacklogSection, Priority};

use crate::css_color;
use crate::day::{self, EditContext};
use crate::plan::{self, TaskTab};
use crate::task_bulk::{self, BulkWarning, EditFields, Here, LISTS, Menu, Target, World};

/// How much of a task's notes a card shows.
const NOTES: usize = 240;

/// What a script says a finger did.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Gesture {
	/// This task was held down.
	Hold { hold: String },
	/// The card on top was let go this far from its place.
	Swipe { swipe: f64 },
}

/// One of Unfinished, Inbox, Today or Backlog.
#[component]
pub fn TaskList(
	tab: TaskTab,
	config: Signal<Config>,
	/// Every task loaded, with local edits, and what a write lays out around.
	context: EditContext,
	signed_in: bool,
	/// Bumped by every write, so the lists are read again.
	revision: Signal<u32>,
	editing: Signal<Option<Event>>,
) -> Element {
	let listed = listed(tab, &context);
	let world = World {
		tab,
		config,
		revision,
		context,
		listed,
	};
	let seed = world.clone();
	let mut here: Here = use_hook(move || CopyValue::new(seed));
	here.set(world.clone());

	use_future(move || async move {
		let mut eval = document::eval(include_str!("task_list_gestures.js"));
		while let Ok(gesture) = eval.recv::<Gesture>().await {
			match gesture {
				Gesture::Hold { hold } => task_bulk::toggle(here, &hold),
				Gesture::Swipe { swipe } => task_bulk::swiped(here, swipe),
			}
		}
	});
	use_drop(|| {
		let _ = document::eval("window.__taskGesture?.abort();");
	});
	// A task that has left its list for good is no longer on its way out.
	let unsettled = LISTS.read().unsettled(tab, &world.listed);
	use_effect(use_reactive!(|unsettled| {
		if unsettled {
			let world = here.peek();
			LISTS.write().settle(world.tab, &world.listed);
		}
	}));

	let finder = world.finder();
	let on_cards = LISTS.read().on_cards(tab);
	let body = if on_cards {
		cards(here, &world, editing)
	} else {
		let shown = world.shown();
		// The backlog's horizons stay up while empty, to say what there is.
		let sections = tab == TaskTab::Backlog && finder.is_empty();
		let groups: Vec<Element> = if shown.is_empty() && !sections {
			Vec::new()
		} else {
			groups(&world, &shown)
				.into_iter()
				.map(|group| group_view(here, &world, group, &shown, editing))
				.collect()
		};
		rsx! {
			if shown.is_empty() {
				{empty(&world, &finder)}
			}
			{groups.into_iter()}
			if finder.is_empty() {
				{finished(here, &world, editing)}
			}
		}
	};
	let invitations = (tab == TaskTab::Inbox && signed_in).then(|| {
		rsx! {
			plan::Invitations {
				calendars: world.context.calendars.clone(),
				settings: world.context.settings.clone(),
				finder: finder.clone(),
				revision,
				editing,
			}
		}
	});
	let error = LISTS.read().error.clone();
	let pending = LISTS.read().pending.clone();
	let menu_open = LISTS.read().menu.is_some();
	let picking = LISTS.read().picks(tab, &world.shown()) > 0;
	rsx! {
		div { class: "task-list", id: "plan-list", "data-tab": "{tab.label()}",
			if picking {
				Back { undo: move |()| LISTS.write().unpick() }
			}
			if menu_open {
				Back { undo: move |()| LISTS.write().menu = None }
				div { class: "menu-dismiss", onclick: move |_| LISTS.write().menu = None }
			}
			{field(here, &world)}
			if let Some(message) = error {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			{invitations}
			{body}
			{foot(here, &world)}
			if let Some(pending) = pending {
				BulkWarning {
					pending,
					config,
					busy: !LISTS.read().idle(),
					on_cancel: move |()| LISTS.write().pending = None,
					on_confirm: move |()| task_bulk::confirm(here),
				}
			}
		}
	}
}

/// Every task `tab` holds, in the order it is drawn.
fn listed(tab: TaskTab, context: &EditContext) -> Vec<Event> {
	let (events, settings) = (&context.events, &context.settings);
	let now = zenosyne_core::clock::now();
	let tasks: Vec<&Event> = match tab {
		// Drawn an age at a time.
		TaskTab::Overdue => {
			let tasks = plan::unfinished_tasks(events, settings, now);
			lists::by_age(&tasks, settings, now)
				.into_iter()
				.flat_map(|group| group.tasks)
				.collect()
		}
		TaskTab::Inbox => plan::inbox_tasks(events, settings, &context.calendars),
		TaskTab::Today => plan::today_tasks(events, settings, now),
		TaskTab::Backlog => plan::backlog_tasks(events, settings, &context.calendars),
	};
	tasks.into_iter().cloned().collect()
}

// --------------------------------------------------------------------- field

/// The field, what it would do with what is typed, and the list's own menu.
fn field(here: Here, world: &World) -> Element {
	let tab = world.tab;
	let value = LISTS.read().query(tab).to_owned();
	let typed = !value.trim().is_empty();
	let open = LISTS.read().menu == Some(Menu::View);
	rsx! {
		div { class: "task-field-row",
			div { class: "task-field",
				{icon(TaskIcon::Find, 18)}
				input {
					class: "client-input",
					r#type: "search",
					enterkeyhint: "done",
					autocomplete: "off",
					placeholder: "Find or add a task",
					aria_label: "Find or add a task",
					value: "{value}",
					oninput: move |event| LISTS.write().type_in(tab, event.value()),
					onkeydown: move |event| {
						if event.key() != Key::Enter {
							return;
						}
						event.prevent_default();
						let found = {
							let world = here.peek();
							!world.finder().is_empty() && !world.shown().is_empty()
						};
						if found && !event.modifiers().shift() {
							// The tasks found are what the keyboard covers.
							let _ = document::eval("document.activeElement?.blur();");
						} else {
							task_bulk::add(here);
						}
					},
				}
			}
			div { class: "task-menu-anchor",
				button {
					class: "task-icon",
					title: "Cards and sorting",
					aria_label: "Cards and sorting",
					aria_haspopup: "menu",
					aria_expanded: open,
					onclick: move |_| LISTS.write().open(tab, (!open).then_some(Menu::View)),
					{icon(TaskIcon::More, 20)}
				}
				if open {
					{view_menu(world)}
				}
			}
		}
		if typed {
			{preview(here, world)}
		}
	}
}

/// What is typed, read as a task: its details, and either how many tasks it
/// finds or where it would go.
fn preview(here: Here, world: &World) -> Element {
	let task = world.quick();
	let adding = LISTS.read().adding;
	let found = if world.finder().is_empty() {
		0
	} else {
		world.shown().len()
	};
	let today = day::today(&world.context.settings);
	let says = if adding {
		"Adding…".to_owned()
	} else if found > 0 {
		format!("{found} found")
	} else {
		format!("Goes to {}", lists::destination(&task, today))
	};
	let mut chips: Vec<String> = Vec::new();
	if task.metadata.minutes > 0 {
		chips.push(duration(task.metadata.minutes));
	}
	if let Some(day) = task.deadline {
		chips.push(format!("Deadline {}", lists::relative_day(day, today)));
	}
	chips.extend(task.metadata.labels.iter().map(|label| format!("#{label}")));
	let projects = projects(world, &task.metadata.projects);
	rsx! {
		div { class: "task-preview",
			div { class: "task-preview-says",
				if let Some(priority) = task.metadata.priority {
					span { class: "priority-badge", "data-priority": priority.key(), "{priority.label()}" }
				}
				for chip in chips {
					span { key: "{chip}", class: "task-chip", "{chip}" }
				}
				{projects}
				span { class: "hint", role: "status", "{says}" }
			}
			button {
				class: if found > 0 { "task-quiet" } else { "btn small primary" },
				disabled: adding || task.title.trim().is_empty(),
				onclick: move |_| task_bulk::add(here),
				if found > 0 { "Add new" } else { "Add" }
			}
		}
	}
}

/// Whether the list is shown as cards, and its order.
fn view_menu(world: &World) -> Element {
	let tab = world.tab;
	let mut config = world.config;
	let kind = tab.kind();
	let cards = LISTS.read().wants_cards(tab);
	let chosen = config.read().calendar.task_sort(kind);
	rsx! {
		div { class: "actions-menu task-menu", role: "menu", aria_label: "Cards and sorting",
			if kind.has_cards() {
				button {
					class: "task-menu-item", role: "menuitem",
					onclick: move |_| LISTS.write().show_cards(tab, !cards),
					{icon(if cards { TaskIcon::List } else { TaskIcon::Cards }, 18)}
					span { if cards { "Show as a list" } else { "Show as cards" } }
				}
				hr {}
			}
			div { class: "task-menu-heading", "Sort by" }
			for sort in InboxSort::ALL {
				button {
					key: "{sort.name()}",
					class: "task-menu-item", role: "menuitemradio",
					aria_checked: sort == chosen,
					onclick: move |_| {
						LISTS.write().menu = None;
						match zenosyne_core::config::save_task_sort(kind, sort) {
							Ok(()) => config.set(day::load_config()),
							Err(error) => {
								LISTS.write().error = Some(format!("Could not save the order: {error}"));
							}
						}
					},
					span { "{sort}" }
					if sort == chosen {
						{icon(TaskIcon::Done, 16)}
					}
				}
			}
		}
	}
}

// ---------------------------------------------------------------------- list

fn empty(world: &World, finder: &Finder) -> Element {
	if !finder.is_empty() {
		return rsx! { p { class: "empty-note", "No matching tasks" } };
	}
	let (heading, explanation) = world.tab.kind().empty();
	let heading = if world.tab == TaskTab::Backlog {
		let name = plan::backlog_list_name(&world.context.settings, &world.context.calendars);
		format!("No tasks on the {name} list")
	} else {
		heading.to_owned()
	};
	rsx! {
		div { class: "task-empty",
			div { "{heading}" }
			div { class: "hint", "{explanation}" }
		}
	}
}

/// The tasks shown, under the headings their list puts them under. One
/// without a label is the whole list.
fn groups<'a>(world: &World, shown: &[&'a Event]) -> Vec<Group<'a>> {
	match world.tab {
		TaskTab::Overdue => {
			lists::by_age(shown, &world.context.settings, zenosyne_core::clock::now())
		}
		TaskTab::Backlog => BacklogSection::ALL
			.into_iter()
			.map(|section| Group {
				label: section.label(),
				tasks: shown
					.iter()
					.copied()
					.filter(|task| tb::metadata(task).backlog_section == section)
					.collect(),
				movable: Vec::new(),
			})
			.collect(),
		TaskTab::Inbox | TaskTab::Today => vec![Group {
			label: "",
			tasks: shown.to_vec(),
			movable: Vec::new(),
		}],
	}
}

fn group_view(
	here: Here,
	world: &World,
	group: Group<'_>,
	shown: &[&Event],
	editing: Signal<Option<Event>>,
) -> Element {
	let today = day::today(&world.context.settings);
	let count = group.tasks.len();
	let movable = group.movable;
	let idle = LISTS.read().idle();
	let rows: Vec<Element> = group
		.tasks
		.iter()
		.map(|task| task_row(here, world, task, shown, editing))
		.collect();
	rsx! {
		section { key: "{group.label}", class: "tasks-group",
			if !group.label.is_empty() {
				div { class: "tasks-group-head",
					h3 { "{group.label}" }
					span { class: "hint", "{count}" }
					div { class: "spacer" }
					if !movable.is_empty() {
						button {
							class: "task-quiet",
							disabled: !idle,
							onclick: move |_| {
								task_bulk::act(
									here,
									Action::Edit(Edit::Day(today)),
									&Target::Tasks(movable.clone()),
								);
							},
							"Move all to today"
						}
					}
				}
			}
			if count > 0 {
				div { class: "tasks-rows", {rows.into_iter()} }
			}
		}
	}
}

/// A task: the ring that finishes it, its title and what it carries. Holding
/// it down picks it, which shows what else can be done to it.
fn task_row(
	here: Here,
	world: &World,
	task: &Event,
	shown: &[&Event],
	editing: Signal<Option<Event>>,
) -> Element {
	let mut editing = editing;
	let tab = world.tab;
	let state = LISTS.read();
	let selectable = bulk::selectable(task);
	let picked = selectable && state.picked(tab, &task.id);
	let picking = state.picks(tab, shown);
	let locked = task.details.sending || state.leaving(tab, &task.id);
	let pinned = picked && state.anchor(tab) == Some(task.id.as_str());
	// While some are picked, only those offer anything, and it is done to all.
	let offers = selectable && !locked && (picking == 0 || picked);
	drop(state);
	let opened = task.clone();
	let id = task.id.clone();
	rsx! {
		div {
			key: "{task.id}",
			class: "tasks-row",
			"data-task-row": "{task.id}",
			"data-picked": picked,
			"data-sending": locked,
			"data-unsynced": task.details.unsynced,
			role: "button",
			tabindex: "0",
			aria_pressed: if picking > 0 { Some(picked) } else { None },
			onclick: move |_| {
				if picking > 0 {
					task_bulk::toggle(here, &id);
				} else if !locked {
					editing.set(Some(opened.clone()));
				}
			},
			{ring(here, task, locked)}
			{face(world, task)}
			if offers {
				{row_actions(here, world, task, picking, pinned, editing)}
			}
		}
	}
}

/// A task's title over what it carries.
fn face(world: &World, task: &Event) -> Element {
	let today = day::today(&world.context.settings);
	rsx! {
		div { class: "task-text",
			div { class: "tasks-title", "{task.title}" }
			{meta_line(world, task, (world.tab == TaskTab::Today).then_some(today))}
		}
	}
}

/// The line under a title.
fn meta_line(world: &World, task: &Event, on_day: Option<chrono::NaiveDate>) -> Element {
	let meta = RowMeta::of(
		task,
		&world.context.settings,
		world.context.time_format,
		zenosyne_core::clock::now(),
		on_day,
	);
	if meta.is_empty() {
		return rsx! { div { class: "tasks-meta", "{lists::bare_line(task)}" } };
	}
	let projects = projects(world, &meta.projects);
	rsx! {
		div { class: "tasks-meta",
			if let Some((day, late)) = meta.day {
				span { class: "task-day", "data-late": late, {icon(TaskIcon::Day, 13)} "{day}" }
			}
			if let Some(time) = meta.time {
				span { "{time}" }
			}
			if let Some((deadline, late)) = meta.deadline {
				span { "data-late": late, "{deadline}" }
			}
			if let Some(estimate) = meta.estimate {
				span { "{estimate}" }
			}
			{projects}
			for label in meta.labels {
				span { key: "{label}", "#{label}" }
			}
		}
	}
}

/// The projects' dots and names.
fn projects(world: &World, ids: &[u64]) -> Element {
	let projects: Vec<(u64, String, String)> = ids
		.iter()
		.filter_map(|id| world.context.projects.get(*id))
		.map(|project| {
			let color = project
				.color()
				.map(css_color)
				.unwrap_or_else(|| "rgb(154,154,158)".to_owned());
			(project.id, color, project.name.clone())
		})
		.collect();
	rsx! {
		for (id, color, name) in projects {
			span { key: "{id}", class: "task-project",
				span { class: "day-dot", style: "background: {color};" }
				"{name}"
			}
		}
	}
}

/// The circle that finishes a task, or opens a finished one again. Its color
/// is the task's priority.
fn ring(here: Here, task: &Event, locked: bool) -> Element {
	let finished = !lists::open(task);
	let selectable = bulk::selectable(task);
	let priority = tb::metadata(task).priority.map(Priority::key);
	let label = if finished {
		format!("Open {} again", task.title)
	} else {
		format!("Finish {}", task.title)
	};
	let task = task.clone();
	rsx! {
		button {
			class: "task-ring",
			"data-priority": priority,
			"data-finished": finished,
			aria_label: "{label}",
			disabled: locked || !LISTS.read().idle(),
			onclick: move |event| {
				event.stop_propagation();
				// Habits, and tasks opened again, go their own way.
				if finished || !selectable {
					task_bulk::tick(here, task.clone());
				} else {
					task_bulk::act(here, Action::Complete, &Target::Task(task.id.clone()));
				}
			},
			span { {icon(TaskIcon::Done, 13)} }
		}
	}
}

/// What can be done to a task, or to every picked one, in its row.
fn row_actions(
	here: Here,
	world: &World,
	task: &Event,
	picking: usize,
	pinned: bool,
	editing: Signal<Option<Event>>,
) -> Element {
	let tab = world.tab;
	let today = day::today(&world.context.settings);
	let target = if picking > 0 {
		Target::Picked
	} else {
		Target::Task(task.id.clone())
	};
	let menu = LISTS.read().menu.clone();
	let day_open = menu == Some(Menu::Day(task.id.clone()));
	let more_open = menu == Some(Menu::More(task.id.clone()));
	let day_menu_key = (!day_open).then(|| Menu::Day(task.id.clone()));
	let more_menu_key = (!more_open).then(|| Menu::More(task.id.clone()));
	rsx! {
		div {
			class: "task-actions",
			"data-pinned": pinned || day_open || more_open,
			onclick: move |event| event.stop_propagation(),
			if picking > 0 {
				span { class: "task-count", aria_label: "{picking} picked", "{picking}" }
				{action_button(here, TaskIcon::Done, "Finish", Action::Complete, target.clone())}
			}
			if tab != TaskTab::Today {
				{action_button(here, TaskIcon::Today, "Move to today", Action::Edit(Edit::Day(today)), target.clone())}
			}
			div { class: "task-menu-anchor",
				button {
					class: "task-icon", title: "Another day", aria_label: "Another day",
					aria_haspopup: "menu", aria_expanded: day_open,
					onclick: move |_| LISTS.write().open(tab, day_menu_key.clone()),
					{icon(TaskIcon::Day, 20)}
				}
				if day_open {
					{day_menu(here, world, target.clone())}
				}
			}
			if tab != TaskTab::Backlog {
				{action_button(
					here,
					TaskIcon::Backlog,
					"Move to the backlog",
					Action::Edit(Edit::Backlog(BacklogSection::Someday)),
					target.clone(),
				)}
			}
			div { class: "task-menu-anchor",
				button {
					class: "task-icon", title: "More", aria_label: "More",
					aria_haspopup: "menu", aria_expanded: more_open,
					onclick: move |_| LISTS.write().open(tab, more_menu_key.clone()),
					{icon(TaskIcon::More, 20)}
				}
				if more_open {
					{more_menu(here, task, target, picking, editing)}
				}
			}
			if picking > 0 {
				div { class: "spacer" }
				button {
					class: "task-icon", title: "Put back", aria_label: "Put back every pick",
					onclick: move |_| LISTS.write().unpick(),
					{icon(TaskIcon::Close, 18)}
				}
			}
		}
	}
}

fn action_button(
	here: Here,
	mark: TaskIcon,
	label: &'static str,
	action: Action,
	target: Target,
) -> Element {
	rsx! {
		button {
			class: "task-icon", title: "{label}", aria_label: "{label}",
			disabled: !LISTS.read().idle(),
			onclick: move |_| task_bulk::act(here, action.clone(), &target),
			{icon(mark, 20)}
		}
	}
}

/// The days a task can be moved to.
fn day_menu(here: Here, world: &World, target: Target) -> Element {
	let today = day::today(&world.context.settings);
	let picked = target.clone();
	let days = lists::quick_days(today)
		.into_iter()
		.filter(|(label, _)| *label != "Today" || world.tab != TaskTab::Today)
		.map(|(label, day)| {
			let target = target.clone();
			let mark = if label == "Today" {
				TaskIcon::Today
			} else {
				TaskIcon::Day
			};
			rsx! {
				button {
					key: "{label}",
					class: "task-menu-item", role: "menuitem",
					onclick: move |_| task_bulk::act(here, Action::Edit(Edit::Day(day)), &target),
					{icon(mark, 18)}
					span { "{label}" }
					span { class: "hint", {day.format("%a %-d").to_string()} }
				}
			}
		});
	rsx! {
		div { class: "actions-menu task-menu", role: "menu", aria_label: "Another day",
			{days}
			label { class: "task-menu-item",
				{icon(TaskIcon::Day, 18)}
				span { "Choose a day…" }
				input {
					r#type: "date", aria_label: "Choose a day",
					onchange: move |event| {
						if let Ok(day) = deadline::parse_date(event.value().trim()) {
							task_bulk::act(here, Action::Edit(Edit::Day(day)), &picked);
						}
					},
				}
			}
		}
	}
}

/// What the other buttons don't already do.
fn more_menu(
	here: Here,
	task: &Event,
	target: Target,
	picking: usize,
	editing: Signal<Option<Event>>,
) -> Element {
	let opened = task.clone();
	let ignored = target.clone();
	rsx! {
		div { class: "actions-menu task-menu task-more", role: "menu", aria_label: "More",
			button {
				class: "task-menu-item", role: "menuitem",
				onclick: move |_| {
					if picking > 1 {
						let mut lists = LISTS.write();
						lists.menu = None;
						lists.form = Some(bulk::EditForm::default());
						lists.form_error = None;
					} else {
						edit_details(&opened, editing);
					}
				},
				{icon(TaskIcon::Edit, 18)}
				span { "Edit details" }
			}
			button {
				class: "task-menu-item", role: "menuitem",
				onclick: move |_| task_bulk::act(here, Action::Ignore, &ignored),
				{icon(TaskIcon::Ignore, 18)}
				span { "Ignore" }
			}
			button {
				class: "task-menu-item removes", role: "menuitem",
				onclick: move |_| task_bulk::act(here, Action::Delete, &target),
				{icon(TaskIcon::Delete, 18)}
				span { "Delete" }
			}
		}
	}
}

/// Opens a task's sheet in its editor.
fn edit_details(task: &Event, mut editing: Signal<Option<Event>>) {
	{
		let mut lists = LISTS.write();
		lists.menu = None;
		lists.unpick();
	}
	crate::editor::open_next_in_editor();
	editing.set(Some(task.clone()));
}

/// The tasks finished today, folded away until asked for.
fn finished(here: Here, world: &World, editing: Signal<Option<Event>>) -> Element {
	let mut editing = editing;
	let tasks = lists::finished_today(
		&world.context.events,
		&LISTS.read().finished,
		&world.context.settings,
		zenosyne_core::clock::now(),
	);
	if tasks.is_empty() {
		return rsx! {};
	}
	let open = LISTS.read().finished_open;
	let count = tasks.len();
	let rows = tasks.into_iter().map(|task| {
		let opened = task.clone();
		let locked = task.details.sending || LISTS.read().leaving(world.tab, &task.id);
		rsx! {
			div {
				key: "{task.id}", class: "tasks-row finished", role: "button", tabindex: "0",
				"data-sending": locked,
				"data-unsynced": task.details.unsynced,
				onclick: move |_| editing.set(Some(opened.clone())),
				{ring(here, task, locked)}
				{face(world, task)}
			}
		}
	});
	rsx! {
		section { class: "tasks-group",
			button {
				class: "task-fold", aria_expanded: open,
				onclick: move |_| LISTS.write().finished_open = !open,
				{icon(if open { TaskIcon::Unfolded } else { TaskIcon::Folded }, 16)}
				h3 { "Finished today" }
				span { class: "hint", "{count}" }
			}
			if open {
				div { class: "tasks-rows", {rows} }
			}
		}
	}
}

/// The form that edits every picked task, or else what was just done.
fn foot(here: Here, world: &World) -> Element {
	let state = LISTS.read();
	let picked = state.picks(world.tab, &world.shown());
	let busy = !state.idle();
	if let Some(form) = state.form.clone().filter(|_| picked > 0) {
		return rsx! {
			div { class: "task-foot task-foot-form", role: "region", aria_label: "Edit the picked tasks",
				EditFields {
					form,
					count: picked,
					busy,
					config: world.config,
					error: state.form_error.clone(),
					on_change: move |form| {
						let mut lists = LISTS.write();
						lists.form = Some(form);
						lists.form_error = None;
					},
					on_apply: move |()| task_bulk::apply_form(here),
					on_cancel: move |()| LISTS.write().form = None,
				}
			}
		};
	}
	let Some(notice) = state.notice.clone() else {
		return rsx! {};
	};
	rsx! {
		div { class: "task-foot", role: "status",
			span { "{notice.text}" }
			if notice.undo.is_some() {
				button { class: "btn small", disabled: busy, onclick: move |_| task_bulk::undo(here), "Undo" }
			}
			button {
				class: "task-icon", title: "Dismiss", aria_label: "Dismiss",
				onclick: move |_| LISTS.write().notice = None,
				{icon(TaskIcon::Close, 16)}
			}
		}
	}
}

// --------------------------------------------------------------------- cards

/// The list a card at a time: the one on top, the edges of those under it,
/// and any that is on its way off.
fn cards(here: Here, world: &World, editing: Signal<Option<Event>>) -> Element {
	let state = LISTS.read();
	let deck: Vec<Event> = state
		.deck(world.tab, &world.listed)
		.into_iter()
		.cloned()
		.collect();
	let leaving = state.leaving.clone();
	let ready = state.idle();
	drop(state);
	let left = deck.len();
	let edges = left.saturating_sub(1).min(2);
	rsx! {
		div { class: "task-pile",
			if let Some(task) = deck.first() {
				div { class: "task-top",
					if let Some(next) = deck.get(1) {
						div { class: "task-under", "aria-hidden": "true", h2 { "{next.title}" } }
					}
					{card(here, world, task, left, ready, editing)}
				}
				div { class: "task-edges", "aria-hidden": "true",
					for depth in 1..=edges {
						span { key: "{depth}", style: "--depth: {depth};" }
					}
				}
				div { class: "hint task-left", "{left} left" }
			} else {
				{empty(world, &Finder::default())}
			}
			if let Some(leaving) = leaving {
				div {
					key: "leaving-{leaving.id}",
					class: "task-leaving",
					"data-way": if leaving.right { "right" } else { "left" },
					style: "--from: {leaving.from}px; --turn: {leaving.from / 60.0}deg; --swipe: {lists::SWIPE_MILLIS}ms;",
					inert: true,
					"aria-hidden": "true",
					onanimationend: move |_| LISTS.write().leaving = None,
					{card(here, world, &leaving.task, left + 1, true, editing)}
				}
			}
		}
	}
}

fn card(
	here: Here,
	world: &World,
	task: &Event,
	left: usize,
	ready: bool,
	editing: Signal<Option<Event>>,
) -> Element {
	let tab = world.tab;
	let inbox = tab == TaskTab::Inbox;
	let today = day::today(&world.context.settings);
	let metadata = tb::metadata(task);
	let ready = ready && bulk::selectable(task);
	let missing = task_edit::triage_error(task, &world.context.settings.triage);
	let triageable = missing.is_none();
	let target = Target::Task(task.id.clone());
	let button = |mark: TaskIcon, label: &'static str, class: &'static str, action: Action| {
		let target = target.clone();
		rsx! {
			button {
				class: "{class}", disabled: !ready,
				onclick: move |_| task_bulk::act(here, action.clone(), &target),
				{icon(mark, 18)}
				span { "{label}" }
			}
		}
	};
	// The rest is set on the card itself.
	let mut when = task.clone();
	if let Some(data) = &mut when.details.task_data {
		data.metadata.minutes = 0;
		data.metadata.projects.clear();
	}
	let has_when = !RowMeta::of(
		&when,
		&world.context.settings,
		world.context.time_format,
		zenosyne_core::clock::now(),
		None,
	)
	.is_empty();
	let prose = prose(&task.details.description).trim();
	let mut notes: String = prose.chars().take(NOTES).collect();
	if notes.len() < prose.len() {
		notes.push('…');
	}
	let day_open = LISTS.read().menu == Some(Menu::Day(task.id.clone()));
	let day_menu_key = (!day_open).then(|| Menu::Day(task.id.clone()));
	let opened = task.clone();
	let triaged = task.id.clone();
	let (deleted, day_target) = (target.clone(), target.clone());
	rsx! {
		div {
			key: "{task.id}",
			class: "task-card",
			"data-unsynced": task.details.unconfirmed(),
			"data-task-card": if left > 1 { "more" } else { "last" },
			"data-swipe-share": "{lists::SWIPE_SHARE}",
			span { class: "task-swipe-hint done", "aria-hidden": "true", {icon(TaskIcon::Done, 18)} "Done" }
			span { class: "task-swipe-hint skip", "aria-hidden": "true", "Skip" }
			h2 { "{task.title}" }
			if has_when {
				{meta_line(world, &when, None)}
			}
			if !notes.is_empty() {
				p { class: "hint", "{notes}" }
			}
			{details(here, world, task, &metadata, ready)}
			if inbox {
				button {
					class: "btn primary task-triage", disabled: !ready || !triageable,
					onclick: move |_| task_bulk::set(here, &triaged, Edit::Triaged),
					{icon(TaskIcon::Done, 18)}
					span { "Triage" }
				}
				if let Some(missing) = missing {
					p { class: "hint", "{missing}" }
				}
			}
			div { class: "task-card-grid",
				{button(TaskIcon::Done, "Done", if inbox { "btn" } else { "btn primary" }, Action::Complete)}
				{button(TaskIcon::Today, "Today", "btn", Action::Edit(Edit::Day(today)))}
				{button(TaskIcon::Day, "Tomorrow", "btn", Action::Edit(Edit::Day(today + Duration::days(1))))}
				div { class: "task-menu-anchor",
					button {
						class: "btn", disabled: !ready,
						aria_haspopup: "menu", aria_expanded: day_open,
						onclick: move |_| LISTS.write().open(tab, day_menu_key.clone()),
						{icon(TaskIcon::Day, 18)}
						span { "Another day…" }
					}
					if day_open {
						{day_menu(here, world, day_target)}
					}
				}
				{button(
					TaskIcon::Backlog,
					"Backlog",
					"btn",
					Action::Edit(Edit::Backlog(BacklogSection::Someday)),
				)}
				{button(TaskIcon::Ignore, "Ignore", "btn", Action::Ignore)}
			}
			div { class: "task-card-foot",
				button { class: "task-quiet", onclick: move |_| edit_details(&opened, editing), "Edit details" }
				button {
					class: "task-quiet", disabled: !ready,
					onclick: move |_| task_bulk::act(here, Action::Delete, &deleted),
					"Delete"
				}
				button {
					class: "task-quiet", disabled: left < 2,
					onclick: move |_| {
						let world = here.peek();
						LISTS.write().skip(world.tab, &world.listed);
					},
					"Skip for now"
				}
			}
		}
	}
}

/// The estimate, project and priority of a card's task, set right there.
fn details(
	here: Here,
	world: &World,
	task: &Event,
	metadata: &tb::Metadata,
	ready: bool,
) -> Element {
	let mut estimates: Vec<u32> = lists::ESTIMATES
		.into_iter()
		.chain((metadata.minutes > 0).then_some(metadata.minutes))
		.collect();
	estimates.sort_unstable();
	estimates.dedup();
	let project = metadata.projects.first().copied();
	let projects: Vec<(u64, String)> = world
		.context
		.projects
		.sorted_paths()
		.into_iter()
		.map(|(project, path)| (project.id, path))
		.collect();
	let (minutes, priority) = (metadata.minutes, metadata.priority);
	let (on_estimate, on_project, on_priority) =
		(task.id.clone(), task.id.clone(), task.id.clone());
	rsx! {
		div { class: "task-details",
			select {
				class: "client-input", aria_label: "Estimate", disabled: !ready,
				"data-unset": minutes == 0,
				onchange: move |event: FormEvent| {
					let minutes = event.value().parse().unwrap_or(0);
					task_bulk::set(here, &on_estimate, Edit::Estimate(minutes));
				},
				option { value: "0", selected: minutes == 0, "No estimate" }
				for choice in estimates {
					option { key: "{choice}", value: "{choice}", selected: choice == minutes, {duration(choice)} }
				}
			}
			select {
				class: "client-input", aria_label: "Priority", disabled: !ready,
				"data-unset": priority.is_none(),
				onchange: move |event: FormEvent| {
					let priority = Priority::ALL
						.into_iter()
						.find(|priority| priority.label() == event.value());
					task_bulk::set(here, &on_priority, Edit::Priority(priority));
				},
				option { value: "", selected: priority.is_none(), "No priority" }
				for choice in Priority::ALL {
					option {
						key: "{choice.label()}", value: "{choice.label()}",
						selected: priority == Some(choice), "{choice.label()}"
					}
				}
			}			select {
				class: "client-input task-project-pick", aria_label: "Project", disabled: !ready,
				"data-unset": project.is_none(),
				onchange: move |event: FormEvent| {
					task_bulk::set(here, &on_project, Edit::Project(event.value().parse().ok()));
				},
				option { value: "", selected: project.is_none(), "No project" }
				for (id, path) in projects {
					option { key: "{id}", value: "{id}", selected: project == Some(id), "{path}" }
				}
			}

		}
	}
}

/// A line icon, drawn like those of the tabs.
fn icon(icon: TaskIcon, size: u32) -> Element {
	let width = if icon == TaskIcon::More { "2.6" } else { "2" };
	rsx! {
		svg {
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "{width}",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			for shape in icon.picture() {
				path { d: crate::more_menu::svg_path(*shape) }
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::task_bulk::Lists;
	use zenosyne_core::calendar::{self, Calendar};

	fn task(id: &str, list: &str, title: &str, days: Option<i64>) -> Event {
		let day = days.map_or(tb::UNDATED, |days| {
			zenosyne_core::clock::now().date_naive() + Duration::days(days)
		});
		let start = calendar::at_clock(day, 0, 0);
		Event {
			all_day: true,
			details: calendar::Details {
				task_data: Some(zenosyne_core::task_db::TaskData {
					id: 7,
					metadata: tb::Metadata::default(),
				}),
				..Default::default()
			},
			..Event::new(
				format!("task:{id}"),
				list,
				title,
				start,
				start + Duration::days(1),
			)
		}
	}

	fn metadata(task: &mut Event) -> &mut tb::Metadata {
		&mut task.details.task_data.as_mut().unwrap().metadata
	}

	fn inbox() -> Vec<Event> {
		vec![
			task("0", "tasks:inbox", "File the receipt", None),
			task("1", "tasks:inbox", "Call the plumber", None),
			task("2", "tasks:inbox", "Renew the passport", None),
		]
	}

	#[derive(Props, Clone)]
	struct Props {
		tab: TaskTab,
		events: Vec<Event>,
		/// What was done in the list before it is drawn.
		before: fn(&mut Lists),
	}

	impl PartialEq for Props {
		fn eq(&self, _: &Self) -> bool {
			true
		}
	}

	#[allow(non_snake_case)]
	fn Harness(props: Props) -> Element {
		let before = props.before;
		use_hook(move || before(&mut LISTS.write()));
		let calendars = ["Inbox", "Backlog"]
			.map(|name| Calendar {
				id: format!("tasks:{}", name.to_lowercase()),
				name: name.to_owned(),
				color: calendar::colors::TASK,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			})
			.to_vec();
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars,
			events: props.events.clone(),
			day: zenosyne_core::clock::now().date_naive(),
			fetched_at: zenosyne_core::clock::now(),
			notice: None,
		};
		let config = use_signal(Config::default);
		let context = EditContext::new(&config.read(), &snapshot);
		let revision = use_signal(|| 0);
		let editing = use_signal(|| None);
		rsx! {
			TaskList { tab: props.tab, config, context, signed_in: false, revision, editing }
		}
	}

	fn render(tab: TaskTab, events: Vec<Event>, before: fn(&mut Lists)) -> String {
		let mut dom = VirtualDom::new_with_props(
			Harness,
			Props {
				tab,
				events,
				before,
			},
		);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	/// The row of the task `id`, up to the next one.
	fn row<'a>(html: &'a str, id: &str) -> &'a str {
		let start = html
			.find(&format!("data-task-row=\"task:{id}\""))
			.unwrap_or_else(|| panic!("no row {id}: {html}"));
		let rest = &html[start + 1..];
		rest.find("data-task-row").map_or(rest, |end| &rest[..end])
	}

	fn pick(lists: &mut Lists, ids: &[&str]) {
		let tasks = inbox();
		let shown: Vec<&Event> = tasks.iter().collect();
		for id in ids {
			lists.toggle(TaskTab::Inbox, id, &shown);
		}
	}

	#[test]
	fn a_task_only_on_this_device_is_marked_and_can_still_be_used() {
		let mut events = inbox();
		events[0].details.unsynced = true;
		events[1].details.sending = true;
		let html = render(TaskTab::Inbox, events, |_| {});
		let (unsynced, sending) = (row(&html, "0"), row(&html, "1"));
		assert!(unsynced.contains("data-unsynced=true"), "{unsynced}");
		assert!(unsynced.contains("data-sending=false"), "{unsynced}");
		assert!(unsynced.contains("task-actions"), "{unsynced}");
		assert!(!sending.contains("task-actions"), "{sending}");
		assert!(sending.contains("data-sending=true"), "{sending}");
	}

	#[test]
	fn a_row_says_what_the_task_carries_in_one_line() {
		let mut events = inbox();
		metadata(&mut events[0]).minutes = 90;
		metadata(&mut events[0]).labels = vec!["errands".into()];
		metadata(&mut events[1]).priority = Some(Priority::P1);
		let html = render(TaskTab::Inbox, events, |_| {});
		let first = row(&html, "0");
		assert!(
			first.contains("1h 30m") && first.contains("#errands"),
			"{first}"
		);
		assert!(row(&html, "1").contains("data-priority=\"p1\""), "{html}");
		assert!(row(&html, "2").contains("No details yet"), "{html}");
		for gone in ["Created", "Modified", "type=\"checkbox\"", "Select all"] {
			assert!(!html.contains(gone), "{gone}: {html}");
		}
	}

	#[test]
	fn unfinished_tasks_are_under_their_age_with_a_way_to_move_them_together() {
		let events = vec![
			task("0", "tasks:inbox", "File the receipt", Some(-1)),
			task("1", "tasks:inbox", "Call the plumber", Some(-60)),
		];
		let html = render(TaskTab::Overdue, events, |_| {});
		let at = |text: &str| html.find(text).unwrap_or_else(|| panic!("{text}: {html}"));
		assert!(at(">Yesterday</h3>") < at("File the receipt"));
		assert!(at("File the receipt") < at(">Older</h3>"));
		assert!(at(">Older</h3>") < at("Call the plumber"));
		assert_eq!(html.matches("Move all to today").count(), 2);
		assert!(html.contains("data-late=true"), "{html}");
	}

	#[test]
	fn a_lists_menu_offers_cards_only_where_there_are_any() {
		for tab in TaskTab::ALL {
			let before: fn(&mut Lists) = match tab {
				TaskTab::Overdue => |lists| lists.open(TaskTab::Overdue, Some(Menu::View)),
				TaskTab::Inbox => |lists| lists.open(TaskTab::Inbox, Some(Menu::View)),
				TaskTab::Today => |lists| lists.open(TaskTab::Today, Some(Menu::View)),
				TaskTab::Backlog => |lists| lists.open(TaskTab::Backlog, Some(Menu::View)),
			};
			let html = render(tab, Vec::new(), before);
			assert!(html.contains("Sort by"), "{html}");
			assert_eq!(
				html.contains("Show as cards"),
				tab.kind().has_cards(),
				"{tab:?}"
			);
		}
	}

	#[test]
	fn the_actions_of_every_picked_task_are_on_the_one_picked_last() {
		let html = render(TaskTab::Inbox, inbox(), |lists| {
			pick(lists, &["task:0", "task:2"]);
		});
		let last = row(&html, "2");
		assert!(last.contains("2 picked"), "{last}");
		assert!(last.contains("data-pinned=true"), "{last}");
		assert!(last.contains("aria-label=\"Finish\""), "{last}");
		assert!(!row(&html, "0").contains("data-pinned=true"), "{html}");
		assert!(!row(&html, "1").contains("task-actions"), "{html}");
	}

	#[test]
	fn a_tasks_own_menu_holds_only_what_no_other_button_does() {
		let html = render(TaskTab::Inbox, inbox(), |lists| {
			lists.open(TaskTab::Inbox, Some(Menu::More("task:1".into())));
		});
		let menu = &row(&html, "1")[row(&html, "1").find("role=\"menu\"").unwrap()..];
		assert_eq!(menu.matches("role=\"menuitem\"").count(), 3, "{menu}");
		for label in ["Edit details", "Ignore", "Delete"] {
			assert!(menu.contains(label), "{label}: {menu}");
		}
	}

	#[test]
	fn a_list_does_not_offer_the_place_its_tasks_are_already() {
		let today = render(
			TaskTab::Today,
			vec![task("0", "tasks:inbox", "File the receipt", Some(0))],
			|_| {},
		);
		assert!(!today.contains("Move to today"), "{today}");
		assert!(today.contains("Move to the backlog"), "{today}");
		let backlog = render(
			TaskTab::Backlog,
			vec![task("0", "tasks:backlog", "File the receipt", None)],
			|_| {},
		);
		assert!(backlog.contains("Move to today"), "{backlog}");
		assert!(!backlog.contains("Move to the backlog"), "{backlog}");
	}

	#[test]
	fn the_field_says_what_it_found_or_where_a_new_task_would_go() {
		let found = render(TaskTab::Inbox, inbox(), |lists| {
			lists.type_in(TaskTab::Inbox, "plumber".into());
		});
		assert!(found.contains("1 found"), "{found}");
		assert!(found.contains("Add new"), "{found}");
		assert!(!found.contains("File the receipt"), "{found}");

		let new = render(TaskTab::Inbox, inbox(), |lists| {
			lists.type_in(TaskTab::Inbox, "Buy stamps ~30m p1".into());
		});
		assert!(new.contains("Goes to Inbox"), "{new}");
		assert!(new.contains(">30m</span>"), "{new}");
		assert!(new.contains("No matching tasks"), "{new}");
	}

	#[test]
	fn cards_come_one_at_a_time_with_an_edge_for_each_underneath_up_to_two() {
		for (count, edges) in [(1, 0), (2, 1), (3, 2)] {
			let html = render(TaskTab::Inbox, inbox()[..count].to_vec(), |lists| {
				lists.show_cards(TaskTab::Inbox, true);
			});
			assert_eq!(html.matches("--depth:").count(), edges, "{html}");
			assert_eq!(html.matches("data-task-card=").count(), 1, "{html}");
			assert!(html.contains(&format!("{count} left")), "{html}");
		}
	}

	#[test]
	fn an_inbox_card_ends_in_triage_once_its_details_are_filled_in() {
		let button = |html: &str| {
			let at = html.find("task-triage").unwrap();
			html[at..at + html[at..].find('>').unwrap()].to_owned()
		};
		let cards: fn(&mut Lists) = |lists| lists.show_cards(TaskTab::Inbox, true);
		let html = render(TaskTab::Inbox, inbox()[..1].to_vec(), cards);
		assert!(button(&html).contains("disabled"), "{html}");
		assert!(html.contains("before it can be triaged"), "{html}");

		let mut ready = inbox()[..1].to_vec();
		*metadata(&mut ready[0]) = tb::Metadata {
			minutes: 25,
			projects: vec![1],
			priority: Some(Priority::P2),
			..Default::default()
		};
		let html = render(TaskTab::Inbox, ready, cards);
		assert!(!button(&html).contains("disabled"), "{html}");
		// An estimate no choice offers is still shown as it is.
		assert!(html.contains(">25m</option>"), "{html}");

		let late = vec![task("0", "tasks:inbox", "File the receipt", Some(-1))];
		let html = render(TaskTab::Overdue, late, |lists| {
			lists.show_cards(TaskTab::Overdue, true);
		});
		assert!(html.contains("data-task-card=\"last\""), "{html}");
		assert!(!html.contains("task-triage"), "{html}");
	}

	#[test]
	fn a_card_on_its_way_off_goes_the_way_it_was_sent_and_takes_no_taps() {
		let html = render(TaskTab::Inbox, inbox(), |lists| {
			lists.show_cards(TaskTab::Inbox, true);
			lists.skip(TaskTab::Inbox, &inbox());
		});
		let leaving = &html[html.find("task-leaving").unwrap()..];
		assert!(leaving.contains("data-way=\"left\""), "{leaving}");
		assert!(
			leaving[..leaving.find('>').unwrap()].contains("inert"),
			"{leaving}"
		);
		assert!(html.contains("3 left"), "{html}");
	}

	#[test]
	fn finished_tasks_are_folded_away_at_the_end() {
		let mut events = inbox();
		events[1].completed = true;
		events[1].details.task_updated_at = Some(zenosyne_core::clock::utc_now());
		let folded = render(TaskTab::Inbox, events.clone(), |_| {});
		assert!(folded.contains("Finished today"), "{folded}");
		assert!(!folded.contains("Call the plumber"), "{folded}");
		let open = render(TaskTab::Inbox, events, |lists| lists.finished_open = true);
		assert!(open.contains("Open Call the plumber again"), "{open}");
	}

	/// The whole way: what is typed becomes a task in the database, finishing
	/// it is saved, and so is undoing that.
	#[test]
	fn a_task_typed_in_is_added_finished_and_put_back() {
		thread_local! {
			static HERE: std::cell::Cell<Option<Here>> = const { std::cell::Cell::new(None) };
		}
		#[allow(non_snake_case)]
		fn App(event: Event) -> Element {
			let context = EditContext {
				events: if event.id.is_empty() {
					Vec::new()
				} else {
					vec![event]
				},
				settings: Default::default(),
				projects: Default::default(),
				places: Default::default(),
				calendars: Vec::new(),
				time_format: Config::default().appearance.time_format,
			};
			let config = use_signal(Config::default);
			let revision = use_signal(|| 0);
			let here = use_hook(|| {
				CopyValue::new(World {
					tab: TaskTab::Inbox,
					config,
					revision,
					listed: context.events.clone(),
					context,
				})
			});
			HERE.set(Some(here));
			// Drawn again as writes start and end, like the list itself.
			let busy = LISTS.read().adding || !LISTS.read().idle();
			rsx! { "{busy}" }
		}
		/// Runs `start` in the app, and what it set off until it is done.
		fn run(event: Event, steps: &[fn(Here)]) -> (Option<String>, Vec<bool>) {
			assert!(zenosyne_core::config::isolated());
			let runtime = tokio::runtime::Builder::new_current_thread()
				.enable_all()
				.build()
				.unwrap();
			runtime.block_on(async {
				let mut dom = VirtualDom::new_with_props(App, event.clone());
				dom.rebuild_in_place();
				let mut undoable = Vec::new();
				for step in steps {
					dom.in_scope(ScopeId::ROOT, || step(HERE.get().unwrap()));
					let settled = async {
						while dom.in_scope(ScopeId::ROOT, || {
							let lists = LISTS.peek();
							lists.adding || !lists.idle()
						}) {
							dom.wait_for_work().await;
							dom.render_immediate(&mut dioxus::core::NoOpMutations);
						}
					};
					tokio::time::timeout(std::time::Duration::from_secs(30), settled)
						.await
						.expect("the write finishes");
					undoable.push(dom.in_scope(ScopeId::ROOT, || {
						let lists = LISTS.peek();
						assert_eq!(lists.error, None);
						lists
							.notice
							.as_ref()
							.is_some_and(|notice| notice.undo.is_some())
					}));
				}
				let text = dom.in_scope(ScopeId::ROOT, || {
					LISTS
						.peek()
						.notice
						.as_ref()
						.map(|notice| notice.text.clone())
				});
				(text, undoable)
			})
		}
		let nobody = Event::new(
			"",
			"",
			"",
			zenosyne_core::clock::now(),
			zenosyne_core::clock::now(),
		);
		let (said, undoable) = run(
			nobody,
			&[|here| {
				LISTS
					.write()
					.type_in(TaskTab::Inbox, "Buy stamps ~30m p1".into());
				task_bulk::add(here);
			}],
		);
		assert_eq!(said.as_deref(), Some("Added “Buy stamps” to the Inbox"));
		assert_eq!(undoable, [true]);

		let saved = zenosyne_core::task_edit::create_inbox_task(
			&Default::default(),
			"Water the plants",
			"",
			None,
			None,
		)
		.unwrap();
		let mut saved = saved;
		saved.details.sending = false;
		let (said, undoable) = run(
			saved,
			&[
				|here| {
					let id = here.peek().listed[0].id.clone();
					task_bulk::act(here, Action::Complete, &Target::Task(id));
				},
				task_bulk::undo,
			],
		);
		// The message goes once its Undo is used.
		assert_eq!(said, None);
		assert_eq!(undoable, [true, false]);
	}
}

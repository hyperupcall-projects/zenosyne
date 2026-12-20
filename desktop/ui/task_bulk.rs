//! The boxes that pick tasks in a task list, the bar that acts on the picked
//! ones, and the warning that says how many an action will change.

use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{Center, Element, Fill, Length};
use zenosyne_core::task_bulk::{self as bulk, Field};

use super::layout::Metrics;
use crate::app::{Message, Screen, State};
use crate::calendar::Event;
use crate::task_bulk::{Action, Kind, PriorityChoice, SectionChoice, idle, project_choices, shown};

fn msg(action: Action) -> Message {
	Message::TaskBulk(action)
}

/// How many titles the warning lists before summing up the rest.
const TITLES_LISTED: usize = 5;

/// A task with the box that picks it before it. A task that can't be picked
/// keeps the box's room, so the cards still line up.
pub fn with_tick<'a>(
	state: &State,
	screen: Screen,
	task: &Event,
	card: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label() + 2.0;
	let tick: Element<'a, Message> = if bulk::selectable(task) {
		let id = task.id.clone();
		let mut tick =
			crate::ui::controls::checkbox(state.task_bulk.picked(screen, &task.id)).size(size);
		if state.task_bulk.running.is_empty() {
			tick = tick.on_toggle(move |_| msg(Action::Toggle(id.clone())));
		}
		tick.into()
	} else {
		Space::new().width(Length::Fixed(size)).into()
	};
	row![container(tick).padding([6, 0]), card]
		.spacing(6)
		.align_y(iced::alignment::Vertical::Top)
		.into()
}

/// Select all, the count picked, and what can be done to them. Nothing while
/// the list has no task to pick and nothing to report.
pub fn bar<'a>(
	state: &'a State,
	screen: Screen,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	let workspace = &state.task_bulk;
	let shown = shown(state, screen);
	let selectable = shown.iter().any(|task| bulk::selectable(task));
	let selection = workspace.selection(screen);
	let count = selection.map_or(0, |selection| selection.count(&shown));
	if !selectable && count == 0 && workspace.notice.is_none() {
		return None;
	}
	let size = metrics.label();
	let writing = !workspace.running.is_empty();
	let ready = idle(state);

	let mut body = column![].spacing(metrics.spacing).width(Fill);
	if selectable {
		let all = selection.is_some_and(|selection| selection.all_picked(&shown));
		let mut pick_all = crate::ui::controls::checkbox(all)
			.label("Select all")
			.text_size(size);
		if !writing {
			pick_all =
				pick_all.on_toggle(|all| msg(if all { Action::PickAll } else { Action::Clear }));
		}
		let mut line = row![pick_all].spacing(metrics.spacing).align_y(Center);
		if count > 0 {
			line = line.push(
				text(format!("{count} selected"))
					.size(size)
					.style(text::secondary),
			);
		}
		if writing {
			line = line.push(text("Saving…").size(size).style(text::secondary));
		}
		body = body.push(line.wrap());
	}
	if count > 0 {
		let editing = workspace.form.is_some();
		let actions = [
			(
				if editing { "Close edit" } else { "Edit" },
				Action::EditForm(!editing),
				crate::ui::controls::secondary as fn(&iced::Theme, button::Status) -> button::Style,
			),
			(
				"Ignore",
				Action::Request(Kind::Ignore),
				crate::ui::controls::secondary,
			),
			(
				"Delete",
				Action::Request(Kind::Delete),
				crate::ui::controls::danger,
			),
			("Clear", Action::Clear, crate::ui::controls::ghost),
		];
		let mut line = row![].spacing(metrics.spacing).align_y(Center);
		for (label, action, style) in actions {
			line = line.push(
				button(text(label).size(size).center())
					.style(style)
					.on_press_maybe(ready.then(|| msg(action))),
			);
		}
		body = body.push(line.wrap());
		if let Some(form) = &workspace.form {
			body = body.push(edit_form(state, form, count, ready, metrics));
		}
	}
	if let Some(notice) = &workspace.notice {
		body = body.push(text(notice.clone()).size(size).style(text::secondary));
	}
	Some(
		container(body)
			.padding([6, 8])
			.width(Fill)
			.style(crate::ui::controls::summary_surface)
			.into(),
	)
}

/// What to change on every picked task, and the button that asks first.
fn edit_form<'a>(
	state: &'a State,
	form: &'a bulk::EditForm,
	count: usize,
	ready: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let field = crate::ui::controls::pick_list(Field::ALL, Some(form.field), |field| {
		msg(Action::Field(field))
	})
	.text_size(size)
	.width(Fill);
	let value: Element<'a, Message> = match form.field {
		Field::Project => {
			let choices = project_choices(state);
			let chosen = choices
				.iter()
				.find(|choice| choice.id == form.project)
				.cloned();
			crate::ui::controls::pick_list(choices, chosen, |choice| msg(Action::Project(choice)))
				.text_size(size)
				.width(Fill)
				.into()
		}
		Field::Priority => crate::ui::controls::pick_list(
			PriorityChoice::ALL,
			Some(PriorityChoice(form.priority)),
			|choice| msg(Action::Priority(choice)),
		)
		.text_size(size)
		.width(Fill)
		.into(),
		Field::Estimate => crate::ui::controls::text_input("Minutes", &form.estimate)
			.id(iced::widget::Id::new("bulk-estimate"))
			.on_input(|value| msg(Action::Estimate(value)))
			.on_submit(msg(Action::Request(Kind::Edit)))
			.size(size)
			.width(Fill)
			.into(),
		Field::Day => crate::ui::controls::date(
			state.config.appearance.time_format,
			&form.day,
			false,
			false,
			ready,
			size,
			|value| msg(Action::Day(value)),
		)
		.into(),
		Field::Inbox => text("Back to the Inbox, to be triaged again")
			.size(size)
			.style(text::secondary)
			.into(),
		Field::Backlog => crate::ui::controls::pick_list(
			SectionChoice::all(),
			Some(SectionChoice(form.section)),
			|choice| msg(Action::Section(choice)),
		)
		.text_size(size)
		.width(Fill)
		.into(),
	};
	let mut body = column![
		text(format!("Edit {}", bulk::tasks_label(count))).size(size),
		field,
		value,
	]
	.spacing(metrics.spacing);
	if let Some(error) = &state.task_bulk.form_error {
		body = body.push(text(error.clone()).size(size).style(text::danger));
	}
	body.push(
		row![
			button(text(format!("Apply to {}…", bulk::tasks_label(count))).size(size))
				.style(crate::ui::controls::primary)
				.on_press_maybe(ready.then(|| msg(Action::Request(Kind::Edit)))),
			button(text("Cancel").size(size))
				.style(crate::ui::controls::secondary)
				.on_press(msg(Action::EditForm(false))),
		]
		.spacing(metrics.spacing)
		.wrap(),
	)
	.into()
}

/// The "are you sure" over everything while a bulk action waits to go ahead.
/// It names how many tasks will change, in its title and on its button, and
/// lists them. Clicking outside the card puts it away without changing any.
pub fn confirmation<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(pending) = &state.task_bulk.pending else {
		return Space::new().width(0.0).height(0.0).into();
	};
	let warning = pending.warning(&state.config.projects);
	let size = metrics.label();
	let dismiss =
		mouse_area(container(Space::new()).width(Fill).height(Fill)).on_press(msg(Action::Cancel));

	let mut body = column![text(warning.title).size(size + 1.0).font(iced::Font {
		weight: iced::font::Weight::Bold,
		..iced::Font::DEFAULT
	})]
	.spacing(metrics.spacing);
	if pending.recounted {
		body = body.push(
			text("The list changed while this was open, so the count above is new.")
				.size(size)
				.style(text::danger),
		);
	}
	body = body.push(text(warning.detail).size(size));
	let mut titles = column![].spacing(2);
	for title in pending.titles.iter().take(TITLES_LISTED) {
		titles = titles.push(
			text(format!("• {title}"))
				.size(size - 1.0)
				.style(text::secondary)
				.wrapping(text::Wrapping::WordOrGlyph),
		);
	}
	if pending.count() > TITLES_LISTED {
		titles = titles.push(
			text(format!("and {} more", pending.count() - TITLES_LISTED))
				.size(size - 1.0)
				.style(text::secondary),
		);
	}
	body = body.push(titles);

	let go = button(text(warning.confirm).size(size).center().width(Fill))
		.width(Fill)
		.style(if warning.destructive {
			crate::ui::controls::danger
		} else {
			crate::ui::controls::primary
		})
		.on_press_maybe((idle(state) && pending.count() > 0).then(|| msg(Action::Confirm)));
	body = body.push(
		row![
			button(text("Cancel").size(size).center().width(Fill))
				.width(Fill)
				.style(crate::ui::controls::secondary)
				.on_press(msg(Action::Cancel)),
			go,
		]
		.spacing(metrics.spacing)
		.width(Fill),
	);

	let card = container(iced::widget::opaque(
		container(body)
			.padding(metrics.padding)
			.width(Length::Fixed(
				300.0_f32.min(metrics.size.width - 16.0).max(160.0),
			))
			.style(crate::ui::controls::surface),
	))
	.width(Fill)
	.height(Fill)
	.center_x(Fill)
	.center_y(Fill);
	let scrim = container(Space::new())
		.width(Fill)
		.height(Fill)
		.style(|_| container::Style {
			background: Some(crate::ui::controls::SCRIM.into()),
			..Default::default()
		});
	stack![scrim, dismiss, card].into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar;
	use crate::timeblocking as tb;
	use iced::Size;

	/// Tasks on `list`, untriaged. Nothing here writes: the confirming click
	/// is only looked at, never acted on.
	fn listing(screen: Screen, list: &str, titles: &[&str]) -> State {
		let mut state = State::blank();
		let mut snapshot = calendar::sample_snapshot();
		snapshot.events.clear();
		for (id, name) in [("tasks:inbox", "Inbox"), ("tasks:backlog", "Backlog")] {
			snapshot.calendars.push(calendar::Calendar {
				id: id.into(),
				name: name.into(),
				color: calendar::colors::TASK,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			});
		}
		for (index, title) in titles.iter().enumerate() {
			let start = calendar::at_clock(tb::UNDATED, 0, 0);
			let mut task = Event::new(
				format!("task:{index}"),
				list,
				*title,
				start,
				start + chrono::Duration::days(1),
			);
			task.all_day = true;
			snapshot.events.push(task);
		}
		state.calendar = calendar::Store::with_snapshot(snapshot);
		state.screen = screen;
		state
	}

	fn simulator(state: &State) -> iced_test::Simulator<'_, Message> {
		iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(420.0, 900.0),
			crate::ui::view(state),
		)
	}

	/// Clicks `label` and dispatches what it sent, as the app would.
	fn click(state: &mut State, label: &str) -> Vec<Message> {
		let mut ui = simulator(state);
		ui.click(label)
			.unwrap_or_else(|_| panic!("no {label:?} to click"));
		let messages: Vec<Message> = ui.into_messages().collect();
		messages
	}

	fn dispatch(state: &mut State, messages: Vec<Message>) {
		for message in messages {
			let _ = crate::app::update(state, message);
		}
	}

	#[test]
	fn picking_tasks_in_the_inbox_shows_a_warning_with_the_count() {
		let mut state = listing(
			Screen::Inbox,
			"tasks:inbox",
			&["File the receipt", "Call the plumber", "Renew the passport"],
		);
		assert!(simulator(&state).find("3 selected").is_err());

		let messages = click(&mut state, "Select all");
		dispatch(&mut state, messages);
		assert!(simulator(&state).find("3 selected").is_ok());

		let messages = click(&mut state, "Delete");
		dispatch(&mut state, messages);
		let mut ui = simulator(&state);
		assert!(ui.find("Delete 3 tasks?").is_ok());
		assert!(ui.find("• Call the plumber").is_ok());
		ui.click("Delete 3 tasks").unwrap();
		assert!(
			ui.into_messages()
				.any(|message| matches!(message, Message::TaskBulk(Action::Confirm)))
		);
		// Nothing has been written while the warning waits.
		assert!(state.task_operations.busy.is_empty());

		let messages = click(&mut state, "Cancel");
		dispatch(&mut state, messages);
		assert!(state.task_bulk.pending.is_none());
		assert!(simulator(&state).find("Delete 3 tasks?").is_err());
	}

	#[test]
	fn ignoring_and_editing_warn_with_the_count_too() {
		let mut state = listing(
			Screen::Inbox,
			"tasks:inbox",
			&["File the receipt", "Call the plumber"],
		);
		let messages = click(&mut state, "Select all");
		dispatch(&mut state, messages);

		let messages = click(&mut state, "Ignore");
		dispatch(&mut state, messages);
		assert!(simulator(&state).find("Ignore 2 tasks?").is_ok());
		let _ = crate::app::update(&mut state, Message::TaskBulk(Action::Cancel));

		let messages = click(&mut state, "Edit");
		dispatch(&mut state, messages);
		for action in [
			Action::Field(Field::Priority),
			Action::Priority(PriorityChoice(Some(
				zenosyne_core::timeblocking::Priority::P1,
			))),
		] {
			let _ = crate::app::update(&mut state, Message::TaskBulk(action));
		}
		let messages = click(&mut state, "Apply to 2 tasks…");
		dispatch(&mut state, messages);
		let mut ui = simulator(&state);
		assert!(ui.find("Change 2 tasks?").is_ok());
		assert!(ui.find("Set the priority to P1 for all 2 tasks.").is_ok());
		assert!(ui.find("Change 2 tasks").is_ok());
	}

	#[test]
	fn the_backlog_offers_the_same_picks() {
		let mut state = listing(
			Screen::Backlog,
			"tasks:backlog",
			&["Learn the cello", "Paint the fence"],
		);
		let messages = click(&mut state, "Select all");
		dispatch(&mut state, messages);
		assert!(simulator(&state).find("2 selected").is_ok());
		let messages = click(&mut state, "Delete");
		dispatch(&mut state, messages);
		assert!(simulator(&state).find("Delete 2 tasks?").is_ok());
	}

	#[test]
	fn every_task_list_has_the_select_all_box() {
		for screen in [
			Screen::Overdue,
			Screen::Inbox,
			Screen::Today,
			Screen::Triaged,
			Screen::Backlog,
		] {
			let mut state = listing(screen, "tasks:inbox", &["File the receipt"]);
			// Each list holds the task by its own rule.
			let task = &mut state.calendar.events[0];
			match screen {
				Screen::Overdue => {
					let yesterday = crate::clock::now().date_naive().pred_opt().unwrap();
					task.start = calendar::at_clock(yesterday, 0, 0);
					task.end = task.start + chrono::Duration::days(1);
				}
				Screen::Today => {
					task.start = calendar::at_clock(crate::clock::now().date_naive(), 0, 0);
					task.end = task.start + chrono::Duration::days(1);
				}
				Screen::Triaged => task.calendar_id = "tasks:triaged".into(),
				Screen::Backlog => task.calendar_id = "tasks:backlog".into(),
				_ => {}
			}
			assert_eq!(
				crate::task_bulk::shown(&state, screen).len(),
				1,
				"{screen:?}"
			);
			assert!(
				simulator(&state).find("Select all").is_ok(),
				"{screen:?} has no Select all"
			);
		}
	}
}

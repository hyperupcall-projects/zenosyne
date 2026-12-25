//! The form that edits every picked task, and the warning that says how many
//! an action that can't be undone will change.

use crate::ui::button;
use iced::widget::{Space, column, container, mouse_area, row, stack, text};
use iced::{Element, Fill, Length};
use zenosyne_core::task_bulk::{self as bulk, Field};

use super::layout::Metrics;
use crate::app::{Message, State};
use crate::task_bulk::{Action, PriorityChoice, SectionChoice, idle, project_choices};

fn msg(action: Action) -> Message {
	Message::TaskBulk(action)
}

/// How many titles the warning lists before summing up the rest.
const TITLES_LISTED: usize = 5;

/// What to change on every picked task.
pub(super) fn edit_form<'a>(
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
			.on_submit(msg(Action::Apply))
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
			button(text(format!("Apply to {}", bulk::tasks_label(count))).size(size))
				.style(crate::ui::controls::primary)
				.on_press_maybe(ready.then(|| msg(Action::Apply))),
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
pub(in crate::ui) mod tests {
	use super::*;
	use crate::app::Screen;
	use crate::calendar::{self, Event};
	use crate::task_bulk::Target;
	use crate::timeblocking as tb;
	use iced::Size;

	/// Tasks on `list`, untriaged. Nothing here writes: what a click starts on
	/// a worker is never run.
	pub fn listing(screen: Screen, list: &str, titles: &[&str]) -> State {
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

	pub fn simulator(state: &State) -> iced_test::Simulator<'_, Message> {
		iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(420.0, 900.0),
			crate::ui::view(state),
		)
	}

	/// Clicks `label` and dispatches what it sent, as the app would.
	pub fn click(state: &mut State, label: &str) {
		let mut ui = simulator(state);
		ui.click(label)
			.unwrap_or_else(|_| panic!("no {label:?} to click"));
		let messages: Vec<Message> = ui.into_messages().collect();
		dispatch(state, messages);
	}

	pub fn dispatch(state: &mut State, messages: Vec<Message>) {
		for message in messages {
			let _ = crate::app::update(state, message);
		}
	}

	#[test]
	fn deleting_shows_a_warning_with_the_count() {
		let mut state = listing(
			Screen::Inbox,
			"tasks:inbox",
			&["File the receipt", "Call the plumber", "Renew the passport"],
		);
		let delete = Action::Do(bulk::Action::Delete, Target::Picked);
		dispatch(&mut state, vec![msg(Action::PickAll), msg(delete)]);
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

		click(&mut state, "Cancel");
		assert!(state.task_bulk.pending.is_none());
		assert!(simulator(&state).find("Delete 3 tasks?").is_err());
	}

	#[test]
	fn the_form_edits_every_picked_task() {
		let mut state = listing(
			Screen::Inbox,
			"tasks:inbox",
			&["File the receipt", "Call the plumber"],
		);
		dispatch(
			&mut state,
			vec![
				msg(Action::PickAll),
				msg(Action::EditForm(true)),
				msg(Action::Field(Field::Priority)),
				msg(Action::Priority(PriorityChoice(
					zenosyne_core::timeblocking::Priority::P1,
				))),
			],
		);
		assert!(simulator(&state).find("Edit 2 tasks").is_ok());
		click(&mut state, "Apply to 2 tasks");
		assert_eq!(state.task_bulk.running.len(), 2);
	}
}

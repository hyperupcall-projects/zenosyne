//! The read-only details an item opens with, and the Edit button that swaps
//! them for its editor.
//!
//! What is shown for each kind is decided in
//! [`zenosyne_core::calendar::summary`], which the Android app shares.

use super::*;
use iced::widget::column;
use zenosyne_core::calendar::summary::{self, Summary};

/// Whether `event` opens read-only. Sleep has only its editor, and something
/// not yet saved has nothing to read, so both go straight to editing.
pub(crate) fn shows_summary(state: &State, event: &Event) -> bool {
	const UNSAVED: [&str; 6] = [
		crate::habits::NEW_HABIT_ID,
		crate::inbox::NEW_EVENT_ID,
		crate::inbox::DRAFT_ID,
		crate::inbox::ENTRY_EVENT_ID,
		crate::inbox::ENTRY_BLOCK_ID,
		crate::inbox::ENTRY_HABIT_ID,
	];
	let creating = state
		.inbox
		.draft
		.as_ref()
		.and_then(|form| form.entry.as_ref())
		.is_some_and(|entry| entry.id == event.id);
	event.details.sleep.is_none()
		&& state.calendar.editing.as_deref() != Some(event.id.as_str())
		&& !UNSAVED.contains(&event.id.as_str())
		&& !creating
}

fn summary_of(state: &State, event: &Event) -> Option<Summary> {
	// An occurrence's repeat rule comes from its series once that loads.
	let rule = state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| draft.id == event.id && !draft.loading)
		.map(|draft| &draft.rule);
	Summary::of(
		event,
		&summary::Context {
			settings: &state.config.calendar,
			calendars: &state.calendar.calendars,
			projects: &state.config.projects,
			places: &state.config.travel.places,
			event_places: &state.config.travel.event_places,
			events: &state.calendar.events,
			time_format: state.config.appearance.time_format,
			now: crate::clock::now(),
			rule,
		},
	)
}

/// The read-only details pane: what the item is, then Close and Edit.
pub(super) fn summary_pane<'a>(
	state: &'a State,
	event: &'a Event,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	let summary = summary_of(state, event)?;
	let size = metrics.label();
	let name = state
		.habits
		.habit_of(event)
		.and_then(|id| state.habits.library.habit(id))
		.map_or(event.title.as_str(), |habit| habit.name.as_str());
	let title = text(if name.is_empty() { "(No title)" } else { name })
		.size(size + 6.0)
		.font(Font {
			weight: Weight::Bold,
			..Font::DEFAULT
		});

	let mut when = column![text(summary.date.clone()).size(size + 1.0)].spacing(2);
	for line in [summary.time.clone(), summary.repeats.clone()]
		.into_iter()
		.flatten()
	{
		when = when.push(text(line).size(size).style(text::secondary));
	}
	let mut body = column![titled(state, event, title, None, metrics), when]
		.spacing(metrics.spacing)
		.width(Fill);
	if let Some(banner) = invitation_banner(state, event, metrics) {
		body = body.push(banner);
	}
	for meeting in super::super::meetings::links(event) {
		body = body.push(super::super::meetings::join_button(meeting, metrics));
	}
	for fact in summary.facts.iter().cloned() {
		body = body.push(if fact.urgent {
			column![
				crate::ui::controls::field_label(fact.label, size - 1.0),
				text(fact.value).size(size).style(text::danger),
			]
			.spacing(2.0)
			.width(Fill)
			.into()
		} else {
			detail_line(fact.label, fact.value, metrics)
		});
	}
	if let Some(progress) = summary.progress() {
		body = body.push(planned_tasks(state, &summary, progress, metrics));
	}
	if !summary.description.is_empty() {
		body = body.push(detail_line(
			"Description",
			summary.description.clone(),
			metrics,
		));
	}

	let mut footer = column![].spacing(metrics.spacing).width(Fill);
	if event.is_task() && crate::inbox::untriaged(state, event) {
		footer = footer.push(
			button(text("Triage").size(size).center().width(Fill))
				.width(Fill)
				.on_press_maybe(state.task_operations.busy.is_empty().then(|| {
					Message::TimeBlocking(crate::timeblocking::Action::Triage(event.id.clone()))
				}))
				.style(crate::ui::controls::secondary),
		);
	}
	if let Some(completion) = event_completion(state, event) {
		let label = match (completion, completion.completed()) {
			(Completion::Task(_), false) if !event.is_habit() => "Complete task",
			(Completion::Task(_), true) if !event.is_habit() => "Uncomplete task",
			(_, false) => "Mark as done",
			(_, true) => "Mark as not done",
		};
		footer = footer.push(
			button(text(label).size(size).center().width(Fill))
				.width(Fill)
				.on_press_maybe(
					completion
						.enabled(state, event)
						.then(|| completion.toggle(&event.id)),
				)
				.style(crate::ui::controls::secondary),
		);
	}
	if let Some(source) = crate::integrations::source_in(&event.details.description) {
		footer = footer.push(
			button(
				text(format!("Open in {}", source.kind.name()))
					.size(size)
					.center()
					.width(Fill),
			)
			.width(Fill)
			.on_press(Message::OpenEventLink(source.url))
			.style(crate::ui::controls::secondary),
		);
	}
	let close = button(text("Close").size(size).center().width(Fill))
		.width(Fill)
		.height(40.0)
		.on_press(Message::Event(EventMessage::EventClosed))
		.style(crate::ui::controls::secondary);
	let edit = container(
		button(text("Edit").size(size).center().width(Fill))
			.width(Fill)
			.height(40.0)
			.on_press(Message::Event(EventMessage::EventEditStarted))
			.style(crate::ui::controls::primary),
	)
	.id(iced::widget::Id::new("event-edit"));
	footer = footer.push(
		row![
			container(close).width(Length::FillPortion(2)),
			edit.width(Length::FillPortion(3)),
		]
		.spacing(8)
		.align_y(Alignment::Center)
		.width(Fill),
	);

	let inset = metrics.padding;
	let scrolling = crate::ui::controls::scroll_pane(body, iced::Padding::ZERO.right(inset))
		.width(Fill)
		.height(Fill);
	Some(
		container(
			column![scrolling, crate::ui::controls::inset_right(footer, inset)]
				.spacing(metrics.spacing)
				.width(Fill)
				.height(Fill),
		)
		.padding(crate::ui::controls::edge_padding(inset))
		.width(Fill)
		.height(Fill)
		.style(crate::ui::controls::surface)
		.into(),
	)
}

/// A time block's tasks, each ticked off where it stands.
fn planned_tasks<'a>(
	state: &State,
	summary: &Summary,
	progress: String,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let enabled = state.task_operations.busy.is_empty();
	let mut list = column![
		row![
			crate::ui::controls::field_label("Tasks", size - 1.0).width(Fill),
			text(progress).size(size - 1.0).style(text::secondary),
		]
		.align_y(Alignment::Center)
	]
	.spacing(6)
	.width(Fill);
	for task in &summary.tasks {
		let id = task.id.clone();
		let mut check = crate::ui::controls::checkbox(task.done)
			.label(task.title.clone())
			.text_size(size)
			.width(Fill);
		if enabled {
			check = check.on_toggle(move |_| Message::Task(TaskMessage::TaskToggled(id.clone())));
		}
		list = list.push(
			row![
				check,
				text(summary::duration_label(task.minutes))
					.size(size - 1.0)
					.style(text::secondary),
			]
			.spacing(8)
			.align_y(Alignment::Center),
		);
	}
	list.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::widget::Id;

	fn render<'a>(state: &'a State) -> iced_test::Simulator<'a, Message> {
		let metrics = Metrics::of(Size::new(360.0, 900.0));
		iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(state, &metrics),
		)
	}

	fn open(state: &mut State, id: &str) {
		let _ = crate::app::update(state, Message::Event(EventMessage::EventOpened(id.into())));
	}

	fn task(id: &str, title: &str, block: Option<&str>, done: bool) -> Event {
		let day = calendar::sample_snapshot().day;
		let start = calendar::at_clock(day, 9, 0);
		let mut task = Event::new(
			calendar::ids::event_id(id),
			calendar::ids::calendar_id("list"),
			title,
			start,
			start + chrono::Duration::minutes(30),
		);
		task.completed = done;
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 7,
			metadata: crate::timeblocking::Metadata {
				block: block.map(str::to_owned),
				minutes: 20,
				..Default::default()
			},
		});
		task
	}

	#[test]
	fn an_event_opens_read_only_and_edit_brings_up_its_editor() {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let lunch = state
			.calendar
			.events
			.iter_mut()
			.find(|e| e.id == "lunch")
			.unwrap();
		lunch.details.location = "Cafe Rose".into();
		lunch.details.description = "Bring the receipts".into();
		open(&mut state, "lunch");

		let mut ui = render(&state);
		for label in [
			"Lunch",
			"Location",
			"Cafe Rose",
			"Description",
			"Bring the receipts",
			"Close",
			"Edit",
		] {
			assert!(ui.find(label).is_ok(), "{label} is shown");
		}
		// What is only changed, never read, waits behind Edit.
		for label in ["Occurrence", "Notifications", "Availability", "Save"] {
			assert!(ui.find(label).is_err(), "{label} is not shown");
		}
		assert!(ui.find(Id::new("event-save")).is_err());
		// Edit takes Save's place at the bottom, beside Close and wider.
		let edit = ui.find(Id::new("event-edit")).unwrap().bounds();
		let close = ui.find("Close").unwrap().bounds();
		assert!(close.x < edit.x && close.width < edit.width);
		assert!((close.center().y - edit.center().y).abs() < 2.0);
		ui.click("Edit").unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(
			matches!(
				messages.as_slice(),
				[Message::Event(EventMessage::EventEditStarted)]
			),
			"{messages:?}"
		);
		for message in messages {
			let _ = crate::app::update(&mut state, message);
		}
		let mut ui = render(&state);
		assert!(ui.find("Occurrence").is_ok());
		assert!(ui.find(Id::new("event-save")).is_ok());
		assert!(ui.find(Id::new("event-edit")).is_err());
		drop(ui);

		// Another item opens read-only again.
		open(&mut state, "review");
		assert_eq!(state.calendar.editing, None);
		let mut ui = render(&state);
		assert!(ui.find("Design review").is_ok());
		assert!(ui.find("Occurrence").is_err());
	}

	#[test]
	fn a_time_block_lists_its_tasks_to_tick_off() {
		let mut state = State::blank();
		state.config.calendar.app_calendar = Some("work".into());
		let mut snapshot = calendar::sample_snapshot();
		snapshot
			.events
			.push(task("a", "Inbox zero", Some("work/standup"), true));
		snapshot
			.events
			.push(task("b", "Plan the week", Some("work/standup"), false));
		state.calendar = calendar::Store::with_snapshot(snapshot);
		open(&mut state, "standup");

		let mut ui = render(&state);
		for label in ["Time Block", "Tasks", "1 of 2 done", "Inbox zero", "20m"] {
			assert!(ui.find(label).is_ok(), "{label} is shown");
		}
		ui.click("Plan the week").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Task(TaskMessage::TaskToggled(id)) if id == "task:b"
		)));
	}

	#[test]
	fn a_task_opens_read_only_with_its_status_and_completion() {
		let mut state = State::blank();
		let mut snapshot = calendar::sample_snapshot();
		snapshot
			.events
			.push(task("b", "Plan the week", None, false));
		state.calendar = calendar::Store::with_snapshot(snapshot);
		open(&mut state, "task:b");

		let mut ui = render(&state);
		for label in ["Plan the week", "Status", "Not done", "Estimate", "Edit"] {
			assert!(ui.find(label).is_ok(), "{label} is shown");
		}
		// Moving and deleting are for the editor.
		for label in ["Move to inbox", "Delete task", "Ignore Task"] {
			assert!(ui.find(label).is_err(), "{label} is not shown");
		}
		ui.click("Complete task").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Task(TaskMessage::TaskToggled(id)) if id == "task:b"
		)));
		let _ = crate::app::update(&mut state, Message::Event(EventMessage::EventEditStarted));
		let mut ui = render(&state);
		assert!(ui.find("Move to inbox").is_ok());
	}

	#[test]
	fn sleep_and_unsaved_items_go_straight_to_their_editors() {
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let mut event = state.calendar.event("lunch").unwrap().clone();
		assert!(shows_summary(&state, &event));
		state.calendar.editing = Some("lunch".into());
		assert!(!shows_summary(&state, &event));
		state.calendar.editing = None;
		for id in [crate::inbox::NEW_EVENT_ID, crate::habits::NEW_HABIT_ID] {
			event.id = id.into();
			assert!(!shows_summary(&state, &event), "{id}");
		}
		event.id = "night".into();
		event.details.sleep = Some(calendar::sleep::Record::planned(event.start.date_naive()));
		assert!(!shows_summary(&state, &event));
	}
}

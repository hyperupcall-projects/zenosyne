//! The Inbox tab: tasks waiting to be triaged, and the form that adds one.

use crate::calendar::time_format::TimeFormat;
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{Center, Color, Element, Fill};

use super::layout::Metrics;
use super::source_icon;
use crate::app::{EventMessage, SystemMessage, TaskMessage};
use crate::app::{Message, Screen, State};
use crate::calendar::search::TextQuery;
use crate::calendar::{self, Event};
use crate::inbox::{self, Action, Capture, Draft};
// Which Tasks list a card is drawn for, so the actions can differ.
use crate::inbox::TaskList as List;
use crate::integrations;
use crate::timeblocking as tb;
use chrono::Local;

fn msg(action: Action) -> Message {
	Message::Inbox(action)
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Inbox)
}

pub fn overdue<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Overdue)
}

pub fn today<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Today)
}

/// The Triaged tab: tasks confirmed out of the Inbox but not yet scheduled.
pub fn triaged<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Triaged)
}

/// What belongs in the list on `screen`.
pub(super) fn explanation(screen: Screen) -> Option<&'static str> {
	Some(match screen {
		Screen::Overdue => {
			"Tasks on any list or the calendar that are past their deadline or planned for an earlier day, and not done. This should be empty! Move tasks that you plan to do in inbox, schedule them for later, or move them to the backlog."
		}
		Screen::Inbox => "Tasks waiting to be triaged",
		Screen::Today => "Tasks for today that still need a time slot",
		Screen::Triaged => {
			"Tasks ready to be scheduled. Probably don't need this view, triaged tasks should show in projects and be schedule from there."
		}
		Screen::Backlog => "Google Tasks parked on this list",
		_ => return None,
	})
}

fn list_view<'a>(state: &'a State, metrics: &Metrics, list: List) -> Element<'a, Message> {
	let screen = match list {
		List::Overdue => Screen::Overdue,
		List::Inbox => Screen::Inbox,
		List::Today => Screen::Today,
		List::Triaged => Screen::Triaged,
	};
	// The same tasks a bulk action counts, so the two never disagree.
	let tasks = crate::task_bulk::listed(state, screen);
	let invitations: &[Event] = if list == List::Inbox {
		&state.inbox.invitations
	} else {
		&[]
	};
	let listed = tasks.len() + invitations.len();
	let query = TextQuery::new(state.inbox.query(list));
	let tasks: Vec<_> = tasks
		.into_iter()
		.filter(|task| query.matches(task))
		.collect();
	let invitations: Vec<_> = invitations
		.iter()
		.filter(|invitation| query.matches(invitation))
		.collect();
	let count = tasks.len() + invitations.len();
	let search = super::controls::task_search(
		state.inbox.query(list),
		move |query| msg(Action::Search(list, query)),
		metrics,
	);
	let mut body = column![].spacing(metrics.spacing);
	// The other lists are named by their tab.
	if list == List::Triaged {
		body = body.push(super::controls::task_list_heading(
			"Triaged",
			explanation(screen).unwrap_or_default(),
			metrics,
		));
	}
	let toolbar: Element<'a, Message> = if list == List::Inbox {
		let add = button(text("New task").size(metrics.label()).center())
			.on_press(msg(Action::NewTask))
			.style(crate::ui::controls::primary);
		// Below the search box when side by side would squeeze it.
		if metrics.size.width < 300.0 {
			column![search, add].spacing(metrics.spacing).into()
		} else {
			row![search, add]
				.spacing(metrics.spacing)
				.align_y(iced::Alignment::End)
				.into()
		}
	} else {
		search.into()
	};
	body = body.push(toolbar);
	if matches!(list, List::Inbox | List::Overdue) {
		body = body.push(
			row![
				text("Sort by").size(metrics.label()),
				crate::ui::controls::pick_list(
					inbox::InboxSort::ALL,
					Some(if list == List::Overdue {
						state.config.calendar.overdue_sort
					} else {
						state.config.calendar.inbox_sort
					}),
					move |sort| msg(if list == List::Overdue {
						Action::OverdueSort(sort)
					} else {
						Action::Sort(sort)
					})
				)
				.text_size(metrics.label())
			]
			.spacing(metrics.spacing)
			.align_y(Center),
		);
	}

	if let Some(bar) = super::task_bulk::bar(state, screen, metrics) {
		body = body.push(bar);
	}

	if !invitations.is_empty() {
		body = body.push(
			text("Invitations")
				.size(metrics.label() + 1.0)
				.style(text::secondary),
		);
		for invitation in invitations {
			body = body.push(invitation_card(state, invitation, metrics));
		}
	}
	if count == 0 {
		body = body.push(
			text(match list {
				_ if listed > 0 => "No matching tasks",
				List::Overdue => "Nothing unfinished",
				List::Inbox => "Nothing to triage",
				List::Today => "No tasks left to slot in today",
				List::Triaged => "Nothing triaged yet",
			})
			.size(metrics.label())
			.style(text::secondary),
		);
	}
	for task in tasks {
		body = body.push(super::task_bulk::with_tick(
			state,
			screen,
			task,
			task_card(state, task, metrics, list),
			metrics,
		));
	}

	container(crate::ui::controls::scroll_pane(
		body.width(Fill),
		metrics.padding,
	))
	.width(Fill)
	.height(Fill)
	.into()
}

/// An invitation waiting for an answer, which can be given right here. Answering
/// a repeating one answers its whole series, as that's what is listed.
fn invitation_card<'a>(
	state: &'a State,
	event: &'a Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let time_format = state.config.appearance.time_format;
	let mut when = super::calendar::schedule_line(event, time_format);
	if !event.details.recurrence.is_empty() {
		when = format!("Repeats · from {when}");
	}
	let mut card = column![
		button(text(event.title.clone()).size(metrics.label()).width(Fill))
			.padding(0)
			.width(Fill)
			.style(crate::ui::controls::ghost)
			.on_press(msg(Action::OpenInvitation(event.id.clone()))),
		text(when)
			.size(metrics.label() - 1.0)
			.style(text::secondary),
	]
	.spacing(6)
	.width(Fill);
	if !event.details.organizer.is_empty() {
		card = card.push(
			text(format!("From {}", event.details.organizer))
				.size(metrics.label() - 1.0)
				.style(text::secondary),
		);
	}
	container(card.push(super::calendar::reply_buttons(state, event, metrics)))
		.padding(metrics.padding)
		.width(Fill)
		.style(crate::ui::controls::card_surface)
		.into()
}

/// One task and its metadata. Inbox actions live in the task's details pane.
fn task_card<'a>(
	state: &'a State,
	task: &'a Event,
	metrics: &Metrics,
	list: List,
) -> Element<'a, Message> {
	let busy = state.task_operations.busy.contains_task(&task.id);
	let shown = state.calendar.open_event.as_deref() == Some(task.id.as_str());

	let mut heading = row![].spacing(4).align_y(Center);
	if let Some(source) =
		integrations::source_in(&task.details.description).filter(|_| list != List::Overdue)
	{
		heading = heading.push(source_icon::link(&source, 16.0));
	}
	// The title opens the task's details beside the list, where its project,
	// estimate, priority and the rest are edited.
	heading = heading.push(
		button(
			text(&task.title)
				.wrapping(text::Wrapping::WordOrGlyph)
				.size(metrics.label() + 1.0)
				.font(super::controls::pending_font(
					iced::Font {
						weight: iced::font::Weight::Semibold,
						..iced::Font::DEFAULT
					},
					task.details.sending,
				))
				.width(Fill),
		)
		.width(Fill)
		.padding(0)
		.style(crate::ui::controls::ghost)
		.on_press(Message::Event(EventMessage::EventOpened(task.id.clone()))),
	);

	let mut card = column![heading].spacing(4);
	if list == List::Overdue {
		let size = metrics.label() - 1.0;
		let due = scheduled_label(task, state.config.appearance.time_format)
			.unwrap_or_else(|| "None".into());
		card = card.push(field_line("Due Date", text(due).size(size).into(), metrics));
		if let Some(deadline) = crate::calendar::deadline::get(task) {
			card = card.push(field_line(
				"Deadline",
				text(deadline.value()).size(size).into(),
				metrics,
			));
		}
		let minutes = tb::metadata(task).minutes;
		let estimate = if minutes == 0 {
			"No estimate".into()
		} else {
			format_duration(minutes)
		};
		card = card.push(field_line(
			"Estimate",
			text(estimate).size(size).into(),
			metrics,
		));
	} else {
		for row in metadata_rows(state, task, metrics, list == List::Inbox) {
			card = card.push(row);
		}
	}
	if list == List::Triaged {
		card = card.push(actions(task, metrics, busy));
	}

	let card = container(card)
		.padding([6, 8])
		.width(Fill)
		.style(move |theme: &iced::Theme| {
			let palette = theme.extended_palette();
			container::Style {
				background: Some(palette.background.weakest.color.into()),
				border: iced::Border {
					color: if shown {
						palette.primary.base.color
					} else {
						palette.background.strong.color
					},
					width: 1.0,
					radius: crate::ui::controls::RADIUS_ROW.into(),
				},
				..super::controls::row_surface(theme)
			}
		});
	super::controls::locked(
		super::task_drag::task_drag(card, &task.id, state.timeblocking.dragging.as_deref()),
		task.details.sending,
	)
}

/// Every piece of metadata a task carries: the project, labels, priority,
/// location, deadline, scheduled time and estimate duration. Required fields
/// that are missing are called out while the task is still in the Inbox.
fn metadata_rows<'a>(
	state: &'a State,
	task: &'a Event,
	metrics: &Metrics,
	strict: bool,
) -> Vec<Element<'a, Message>> {
	let m = tb::metadata(task);
	let size = metrics.label() - 1.0;
	let mut rows = Vec::new();

	for (label, timestamp) in [
		("Created", m.created_at),
		("Modified", task.details.task_updated_at),
	] {
		let value = timestamp
			.map(|time| {
				let local = time.with_timezone(&Local);
				if state.config.appearance.time_format.is_compact() {
					return format!(
						"{} {} {}",
						local.format("%Y-%m-%d"),
						crate::calendar::time_format::clock(
							local,
							state.config.appearance.time_format
						),
						local.format("%Z")
					);
				}
				local
					.format(if state.config.appearance.time_format.is_24_hour() {
						"%Y-%m-%d %H:%M:%S %Z"
					} else {
						"%Y-%m-%d %-I:%M:%S%p %Z"
					})
					.to_string()
			})
			.unwrap_or_else(|| "Unknown".into());
		rows.push(field_line(
			label,
			text(value).size(size).style(text::secondary).into(),
			metrics,
		));
	}

	// Projects.
	let projects: Vec<_> = m
		.projects
		.iter()
		.filter_map(|id| state.config.projects.get(*id))
		.collect();
	let mut project_value = row![].spacing(4).align_y(Center);
	if projects.is_empty() {
		project_value = project_value.push(missing("No project", strict, size));
	} else {
		for project in projects {
			project_value = project_value.push(super::calendar::color_circle(
				project
					.color()
					.unwrap_or(Color::from_rgb8(0x9a, 0x9a, 0x9e)),
			));
			project_value = project_value.push(text(&project.name).size(size));
		}
	}
	rows.push(field_line("Project", project_value.into(), metrics));

	// Priority.
	let priority = match m.priority {
		Some(priority) => crate::ui::controls::priority_badge(priority, size),
		None => text(if strict { "No priority" } else { "None" })
			.size(size)
			.style(if strict { text::danger } else { text::default })
			.into(),
	};
	rows.push(field_line("Priority", priority, metrics));

	// Estimate duration.
	let estimate = text(if m.minutes == 0 {
		if strict { "No estimate" } else { "None" }
	} else {
		""
	})
	.size(size)
	.style(if m.minutes == 0 && strict {
		text::danger
	} else {
		text::default
	});
	let estimate: Element<'a, Message> = if m.minutes == 0 {
		estimate.into()
	} else {
		text(format_duration(m.minutes)).size(size).into()
	};
	rows.push(field_line("Estimate", estimate, metrics));

	// Labels.
	if !m.labels.is_empty() {
		rows.push(field_line(
			"Labels",
			text(
				m.labels
					.iter()
					.map(|label| format!("#{label}"))
					.collect::<Vec<_>>()
					.join(" "),
			)
			.size(size)
			.style(text::secondary)
			.into(),
			metrics,
		));
	}

	// Location, with a pin when one is set.
	if let Some(place) = m.location.and_then(|id| state.config.travel.place(id)) {
		rows.push(field_line(
			"Location",
			row![location_pin(size + 2.0), text(&place.name).size(size)]
				.spacing(4)
				.align_y(Center)
				.into(),
			metrics,
		));
	}

	// The structured deadline.
	if let Some(deadline) = crate::calendar::deadline::get(task) {
		rows.push(field_line(
			"Deadline",
			text(deadline.value())
				.size(size)
				.style(if tb::overdue(task) {
					text::danger
				} else {
					text::default
				})
				.into(),
			metrics,
		));
	}

	// The scheduled day or time, once it has one.
	if let Some(scheduled) = scheduled_label(task, state.config.appearance.time_format) {
		rows.push(field_line(
			"Scheduled",
			text(scheduled).size(size).into(),
			metrics,
		));
	}

	rows
}

fn missing<'a>(label: &'a str, strict: bool, size: f32) -> Element<'a, Message> {
	text(label)
		.size(size)
		.style(if strict {
			text::danger
		} else {
			text::secondary
		})
		.into()
}

fn field_line<'a>(
	label: &'static str,
	value: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	row![
		text(label)
			.size(metrics.label() - 1.0)
			.style(text::secondary),
		value,
	]
	.spacing(5)
	.align_y(Center)
	.into()
}

/// "1h 30m", "45m" or "2h", so a long estimate stays readable.
pub(super) fn format_duration(minutes: u32) -> String {
	let hours = minutes / 60;
	let minutes = minutes % 60;
	match (hours, minutes) {
		(0, minutes) => format!("{minutes}m"),
		(hours, 0) => format!("{hours}h"),
		(hours, minutes) => format!("{hours}h {minutes}m"),
	}
}

/// The day or time a task has been scheduled for, if it has one.
fn scheduled_label(task: &Event, time_format: TimeFormat) -> Option<String> {
	let date = task.start.date_naive();
	if date == tb::UNDATED {
		return None;
	}
	Some(if task.all_day {
		format!("{}", date.format("%a, %b %-d"))
	} else {
		format!(
			"{} at {}",
			date.format("%a, %b %-d"),
			crate::calendar::time_format::clock(task.start, time_format)
		)
	})
}

/// A small map pin, drawn rather than shipped as an icon font.
fn location_pin(size: f32) -> Element<'static, Message> {
	use iced::widget::canvas;
	use iced::{Length, Point, Rectangle, Renderer, Theme, mouse};

	struct Pin;
	impl canvas::Program<Message> for Pin {
		type State = ();
		fn draw(
			&self,
			_state: &Self::State,
			renderer: &Renderer,
			theme: &Theme,
			bounds: Rectangle,
			_cursor: mouse::Cursor,
		) -> Vec<canvas::Geometry> {
			let mut frame = canvas::Frame::new(renderer, bounds.size());
			let color = theme.extended_palette().secondary.base.color;
			let width = bounds.width;
			let height = bounds.height;
			let radius = (width / 2.0).min(height * 0.32);
			let center = Point::new(width / 2.0, radius);
			frame.fill(&canvas::Path::circle(center, radius), color);
			let tip = canvas::Path::new(|builder| {
				builder.move_to(Point::new(center.x - radius * 0.72, radius + radius * 0.35));
				builder.line_to(Point::new(center.x, height));
				builder.line_to(Point::new(center.x + radius * 0.72, radius + radius * 0.35));
				builder.close();
			});
			frame.fill(&tip, color);
			frame.fill(
				&canvas::Path::circle(center, radius * 0.42),
				theme.extended_palette().background.weakest.color,
			);
			vec![frame.into_geometry()]
		}
	}

	canvas::Canvas::new(Pin)
		.width(Length::Fixed(size * 0.75))
		.height(Length::Fixed(size))
		.into()
}

/// The actions still shown on Triaged cards.
fn actions<'a>(task: &'a Event, metrics: &Metrics, busy: bool) -> Element<'a, Message> {
	let status = tb::task_status(task);
	let mut entries: Vec<(&'static str, Message, bool)> = Vec::new();
	entries.push((
		"Move to backlog",
		Message::TimeBlocking(tb::Action::Backlog(task.id.clone())),
		false,
	));
	entries.push((
		if status == tb::TaskStatus::Completed {
			"Uncomplete task"
		} else {
			"Complete task"
		},
		Message::Task(TaskMessage::TaskToggled(task.id.clone())),
		false,
	));
	entries.push((
		if status == tb::TaskStatus::Ignored {
			"Unignore Task"
		} else {
			"Ignore Task"
		},
		Message::Task(TaskMessage::TaskIgnoreToggled(task.id.clone())),
		false,
	));
	entries.push((
		"Delete Task",
		Message::Task(TaskMessage::TaskDeleteRequested(task.id.clone())),
		false,
	));

	let mut actions = column![].spacing(4).width(Fill);
	for (label, message, primary) in entries {
		let mut action = button(text(label).size(metrics.label()).center().width(Fill))
			.width(Fill)
			.style(if primary {
				crate::ui::controls::primary
			} else {
				crate::ui::controls::secondary
			});
		if !busy {
			action = action.on_press(message);
		}
		actions = actions.push(action);
	}
	actions.into()
}

/// The add something popup, drawn over everything including the tabs.
///
/// The panel, the dock's popover and the main window all show the same
/// [`creation_form`], so every type looks alike wherever it is made. Only
/// what holds the form differs.
pub fn add_something_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(draft) = &state.inbox.draft else {
		return Space::new().into();
	};
	// The preview takes the form's place, with its own way back to it.
	let content = match state.inbox.preview.as_ref() {
		Some(preview) => super::calendar::preview_view(state, preview, metrics),
		None => creation_form(state, draft, metrics),
	};
	if state.sidebar.is_some() && !state.task_creation_window {
		return content;
	}
	// The card keeps one height whichever type is chosen, so switching types
	// leaves it where it is rather than jumping.
	let card = container(content)
		.width(Fill)
		.height(iced::Length::Fixed(
			(metrics.size.height - 32.0).clamp(80.0, 720.0),
		))
		.max_width(if state.task_creation_window { 440 } else { 420 })
		.style(crate::ui::controls::surface);
	if state.task_creation_window {
		let viewport_height = metrics.size.height;
		let bounds = move |size: iced::Size| {
			Message::System(SystemMessage::TaskPopoverBounds(iced::Rectangle {
				x: 0.0,
				y: (viewport_height - size.height).max(0.0),
				width: size.width,
				height: size.height,
			}))
		};
		return container(
			iced::widget::sensor(card.id("dock-task-card"))
				.key((viewport_height.to_bits(), state.inbox.voice.debug_open))
				.on_show(bounds)
				.on_resize(bounds),
		)
		.width(Fill)
		.height(Fill)
		.align_y(iced::alignment::Vertical::Bottom)
		.into();
	}
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(msg(Action::Cancel))
		.on_scroll(|_| Message::Ignored);
	let foreground = container(
		mouse_area(card)
			.on_press(Message::Ignored)
			.on_scroll(|_| Message::Ignored),
	)
	.padding(16)
	.center_x(Fill)
	.center_y(Fill);
	stack![backdrop, foreground].into()
}

/// One form for every kind of new item: a heading, the type selector, the
/// chosen type's fields, and the same actions at the foot. The fields scroll
/// while the heading and the actions stay put.
fn creation_form<'a>(
	state: &'a State,
	draft: &'a Draft,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let label = metrics.label();
	let kind = draft.kind.unwrap_or(calendar::DraftKind::Task);
	let busy =
		draft.saving || draft.fetching || state.inbox.voice.active() || state.inbox.image.busy;
	let cancel = (!draft.saving).then_some(msg(Action::Cancel));

	let capture = draft.capture;
	// How the item is being taken in: by hand, or as chosen from From media.
	let mut title = row![].spacing(8).align_y(Center);
	let title_size = crate::ui::controls::popup_title_size(metrics);
	title = title.push(capture_icon(capture, title_size + 4.0));
	// Cancel at the foot closes the form, so the heading has no close of its own.
	let heading = title.push(text(capture.label()).size(title_size).font(iced::Font {
		weight: iced::font::Weight::Bold,
		..iced::Font::DEFAULT
	}));

	let type_button = |name: &'static str, value: calendar::DraftKind| {
		button(text(name).size(label).center())
			.width(Fill)
			.style(crate::ui::controls::nav(kind == value))
			.on_press_maybe((!busy).then_some(msg(Action::KindSelected(value))))
	};
	let mut form = column![].spacing(metrics.spacing).width(Fill).height(Fill);
	match capture {
		// Sleep is recorded from the calendar itself, so it is not offered here.
		Capture::Manual => {
			// Two by two, so no label has to wrap to fit.
			form = form.push(
				column![
					row![
						type_button("Task", calendar::DraftKind::Task),
						type_button("Event", calendar::DraftKind::Event),
					]
					.spacing(4),
					row![
						type_button("Time Block", calendar::DraftKind::TimeBlock),
						type_button("Habit", calendar::DraftKind::Habit),
					]
					.spacing(4),
				]
				.spacing(4),
			);
		}
		Capture::Voice => form = form.push(crate::voice::panel(state)),
		_ => form = form.push(crate::image_input::panel(state, capture)),
	}
	let reviewing = !state.inbox.image.events.is_empty() && capture != inbox::Capture::Manual;
	if reviewing {
		form = form.push(crate::image_input::review(state));
	}
	if state.inbox.image.selected.is_some() {
		form = form.push(iced::widget::rule::horizontal(1).style(super::footer_divider));
	}
	if kind == calendar::DraftKind::Task
		&& let Some(source) = &draft.source
	{
		form = form.push(source_chip(source, draft, metrics));
	}

	// What is read from a text or picture is filled in once it is chosen
	// from the list above.
	let fields = match (&draft.event, kind) {
		_ if crate::inbox::awaiting_proposal(state) => Space::new().into(),
		(Some(task), calendar::DraftKind::Task) => {
			super::timeblocking::fields(state, task, metrics)
		}
		(None, calendar::DraftKind::Task) => Space::new().into(),
		_ => draft.entry.as_ref().map_or_else(
			|| Space::new().into(),
			|entry| super::calendar::event_editor(state, entry, metrics),
		),
	};
	form = form.push(crate::ui::controls::scrollable(fields).height(Fill));
	if let Some(error) = draft.error.as_ref()
		&& !reviewing
	{
		form = form.push(draft_error(error, label));
	}

	let add = button(
		text(if draft.saving && !state.inbox.image.adding_all {
			"Adding…"
		} else if draft.fetching {
			"Reading link…"
		} else {
			"Add"
		})
		.size(label)
		.center(),
	)
	.style(crate::ui::controls::primary)
	.on_press_maybe(
		(!busy && !crate::inbox::awaiting_proposal(state)).then_some(msg(Action::Create)),
	);
	let footer = row![
		view_in_calendar_button(state, metrics),
		Space::new().width(Fill),
		button(text("Cancel").size(label).center())
			.style(crate::ui::controls::secondary)
			.on_press_maybe(cancel),
	]
	.spacing(metrics.spacing)
	.align_y(Center);
	let footer: Element<'_, Message> = match crate::image_input::batch_button(state, label) {
		Some(batch) if metrics.size.width < 320.0 => column![
			footer,
			row![Space::new().width(Fill), batch, add]
				.spacing(metrics.spacing)
				.align_y(Center),
		]
		.spacing(metrics.spacing)
		.into(),
		Some(batch) => footer.push(batch).push(add).into(),
		None => footer.push(add).into(),
	};
	form = form.push(footer);
	let media_open = state.popup == Some(crate::app::Popup::MediaMenu);
	if capture == Capture::Manual {
		form = form.push(from_media_button(media_open, busy, metrics));
	}
	// The heading sits apart from the rest, over a rule that runs the card's
	// full width, with room under it before the form begins. The sides and
	// top keep the preview's insets, so moving between them shifts nothing.
	let form = column![
		container(heading).padding([8, 12]).width(Fill),
		iced::widget::rule::horizontal(1).style(super::footer_divider),
		container(form)
			.padding(iced::Padding {
				top: 12.0,
				right: 12.0,
				bottom: FORM_FOOT_PAD,
				left: 12.0,
			})
			.width(Fill)
			.height(Fill),
	]
	.width(Fill)
	.height(Fill);
	// Always a stack, so the form keeps its state when the list comes and goes.
	let menu = (capture == Capture::Manual && media_open).then(|| media_menu(metrics));
	stack![form].push(menu).into()
}

/// The space under the creation form's last row.
const FORM_FOOT_PAD: f32 = 8.0;

pub(crate) fn draft_error(error: &crate::inbox::DraftError, size: f32) -> Element<'_, Message> {
	text(&error.message).size(size).style(text::danger).into()
}

/// The picture each way of capturing an item is shown with: the footer's
/// hand for typing it in, or the colored picture of its multimedia source.
pub(crate) fn capture_icon<'a>(capture: Capture, size: f32) -> Element<'a, Message> {
	match capture {
		Capture::Manual => super::footer_icon(super::FooterIcon::Manual, size),
		Capture::Voice => super::layered_icon(zenosyne_core::footer::voice, size),
		Capture::Text => super::layered_icon(zenosyne_core::footer::paste_text, size),
		Capture::Picture => super::layered_icon(zenosyne_core::footer::camera, size),
		Capture::Upload => super::layered_icon(zenosyne_core::footer::upload, size),
	}
}

/// How wide the From media list opens.
const MEDIA_MENU_WIDTH: f32 = 300.0;

/// How tall the From media button is, so its list can rise from just above it.
fn from_media_height(metrics: &Metrics) -> f32 {
	metrics.label().max(super::FOOTER_ICON) + 12.0
}

/// The button at the very foot of the manual entry form that lists the ways
/// to take the item in from voice, text or a picture instead.
fn from_media_button<'a>(open: bool, busy: bool, metrics: &Metrics) -> Element<'a, Message> {
	use zenosyne_core::footer;
	let content = row![
		super::footer_icon(super::FooterIcon::Multimedia, super::FOOTER_ICON),
		text(footer::FROM_MEDIA_LABEL)
			.size(metrics.label())
			.wrapping(text::Wrapping::None),
	]
	.spacing(6)
	.align_y(Center);
	container(
		button(container(content).center_x(Fill).center_y(Fill))
			.width(Fill)
			.height(Fill)
			.padding([0, 6])
			.style(move |theme: &iced::Theme, status| {
				crate::ui::controls::secondary(theme, super::footer_status(status, open))
			})
			.on_press_maybe((!busy).then_some(Message::Navigation(
				crate::app::NavigationMessage::MediaMenuToggled,
			))),
	)
	.id("from-media")
	.width(Fill)
	.height(from_media_height(metrics))
	.into()
}

/// The list the From media button opens: the ways to take an item in from
/// voice, text or a picture, in a card rising over the form from that button.
/// Choosing one sets the form to it.
fn media_menu<'a>(metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(
			crate::app::NavigationMessage::MediaMenuToggled,
		))
		.on_scroll(|_| Message::Ignored);
	let list = multimedia_items(column![].spacing(2).width(Fill), metrics, 10.0);
	let card = container(list)
		.id("media-menu")
		.width(Fill)
		.max_width(MEDIA_MENU_WIDTH)
		.padding(4)
		.style(crate::ui::controls::surface);
	let aligned = container(iced::widget::opaque(card))
		.width(Fill)
		.height(Fill)
		.align_x(iced::alignment::Horizontal::Center)
		.align_y(iced::alignment::Vertical::Bottom)
		.padding(iced::Padding {
			top: 0.0,
			right: 6.0,
			bottom: FORM_FOOT_PAD + from_media_height(metrics) + 4.0,
			left: 6.0,
		});
	stack![dismiss, aligned].into()
}

/// A row in the dock's or the From media list: a picture, then what it does.
fn menu_item<'a>(
	icon: Option<Element<'a, Message>>,
	label: &'static str,
	size: f32,
	indent: f32,
	message: Message,
) -> Element<'a, Message> {
	let mut content = row![].spacing(8).align_y(Center);
	if let Some(icon) = icon {
		content = content.push(icon);
	}
	content = content.push(text(label).size(size).width(Fill));
	button(content)
		.width(Fill)
		.padding(iced::Padding {
			top: 8.0,
			bottom: 8.0,
			left: indent,
			right: 10.0,
		})
		.style(crate::ui::controls::ghost)
		.on_press(message)
		.into()
}

/// The ways to add from multimedia, appended to `list`, each `indent` in
/// from its left edge.
fn multimedia_items<'a>(
	mut list: iced::widget::Column<'a, Message>,
	metrics: &Metrics,
	indent: f32,
) -> iced::widget::Column<'a, Message> {
	let label = metrics.label();
	for capture in Capture::MULTIMEDIA {
		list = list.push(menu_item(
			Some(capture_icon(capture, (label + 6.0).max(super::FOOTER_ICON))),
			capture.label(),
			label,
			indent,
			msg(Action::NewMultimedia(capture)),
		));
	}
	list
}

/// How wide the menu the dock's plus opens is.
const DOCK_MENU_WIDTH: f32 = 260.0;

/// The menu the dock's plus opens beside it, before any form: manual entry,
/// or one of the ways to add from multimedia. Choosing one opens the form
/// already set to it, in the menu's place.
///
/// It sits at the popover's edge nearest the plus, and reports where it is,
/// so only it takes clicks.
pub(super) fn dock_add_menu<'a>(state: &State, metrics: &Metrics) -> Element<'a, Message> {
	use crate::config::DockSide;
	use zenosyne_core::footer;

	let label = metrics.label();
	let icon_size = label + 6.0;
	let manual = menu_item(
		Some(super::footer_icon(super::FooterIcon::Manual, icon_size)),
		footer::MANUAL_TIP,
		label,
		10.0,
		msg(Action::NewTask),
	);
	let heading = container(
		row![
			super::footer_icon(super::FooterIcon::Multimedia, icon_size),
			text(footer::MULTIMEDIA_TIP)
				.size(label)
				.width(Fill)
				.style(|theme: &iced::Theme| text::Style {
					color: Some(theme.extended_palette().background.strong.text),
				}),
		]
		.spacing(8)
		.align_y(Center),
	)
	.padding([8, 10]);
	let divider = container(iced::widget::rule::horizontal(1)).padding([2, 6]);
	// The ways to add from multimedia sit under their heading, their pictures
	// lined up with its words.
	let list = multimedia_items(
		column![manual, divider, heading].spacing(2).width(Fill),
		metrics,
		10.0 + icon_size + 8.0,
	);
	let width = DOCK_MENU_WIDTH.min(metrics.size.width);
	let card = container(list)
		.id("dock-add-menu")
		.width(width)
		.padding(4)
		.style(crate::ui::controls::surface);

	// The plus is at the bottom of a dock down the side, and at the right end
	// of one along the top or bottom of the screen. The popover is pinned
	// beside it, on its left only for a dock on the right.
	let side = state.config.views.dock_side;
	let from_left = side == DockSide::Left;
	let from_top = side == DockSide::Top;
	let viewport = metrics.size;
	let bounds = move |size: iced::Size| {
		Message::System(SystemMessage::TaskPopoverBounds(iced::Rectangle {
			x: if from_left {
				0.0
			} else {
				(viewport.width - size.width).max(0.0)
			},
			y: if from_top {
				0.0
			} else {
				(viewport.height - size.height).max(0.0)
			},
			width: size.width,
			height: size.height,
		}))
	};
	container(
		iced::widget::sensor(card)
			.key((viewport.width.to_bits(), viewport.height.to_bits()))
			.on_show(bounds)
			.on_resize(bounds),
	)
	.width(Fill)
	.height(Fill)
	.align_x(if from_left {
		iced::alignment::Horizontal::Left
	} else {
		iced::alignment::Horizontal::Right
	})
	.align_y(if from_top {
		iced::alignment::Vertical::Top
	} else {
		iced::alignment::Vertical::Bottom
	})
	.into()
}

/// Where a pasted link came from, and a way to stop treating it as one.
fn source_chip<'a>(
	source: &'a integrations::Source,
	draft: &'a Draft,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let mut chip = row![
		source_icon::logo(source.kind, 16.0),
		text(if draft.fetching {
			format!("Reading {} link…", source.kind.name())
		} else {
			format!("From {}", source.kind.name())
		})
		.size(metrics.label())
		.width(Fill),
	]
	.spacing(6)
	.align_y(Center);
	if !draft.saving {
		chip = chip.push(
			button(text("×").size(metrics.label()))
				.padding([0, 6])
				.style(crate::ui::controls::ghost)
				.on_press(msg(Action::ClearSource)),
		);
	}
	chip.into()
}

/// Opens the calendar preview of what the form would create.
pub(crate) fn view_in_calendar_button<'a>(
	state: &'a State,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let busy = state
		.inbox
		.draft
		.as_ref()
		.is_none_or(|draft| draft.saving || draft.fetching)
		|| state.inbox.voice.active()
		|| state.inbox.image.busy
		|| inbox::awaiting_proposal(state);
	button(text("View in calendar").size(metrics.label()).center())
		.style(crate::ui::controls::secondary)
		.on_press_maybe((!busy).then_some(msg(Action::Preview(
			crate::inbox::preview::PreviewAction::Open,
		))))
		.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::Size;

	fn state_with_task(notes: &str) -> State {
		let mut state = State::blank();
		let mut snapshot = calendar::sample_snapshot();
		snapshot.events.clear();
		snapshot.calendars.push(calendar::Calendar {
			id: "tasks:inbox".into(),
			name: "Inbox".into(),
			color: calendar::colors::TASK,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		});
		let mut task = calendar::sample_snapshot().events.remove(0);
		task.id = "task:one".into();
		task.calendar_id = "tasks:inbox".into();
		task.title = "Reply to Sam".into();
		task.all_day = true;
		task.start = calendar::at_clock(tb::UNDATED, 0, 0);
		task.end = task.start + chrono::Duration::days(1);
		task.details = calendar::Details {
			description: notes.into(),
			..Default::default()
		};
		snapshot.events.push(task);
		state.calendar = calendar::Store::with_snapshot(snapshot);
		state.screen = crate::app::Screen::Inbox;
		state
	}

	fn simulator(state: &State, width: f32) -> iced_test::Simulator<'_, Message> {
		simulator_of(state, Size::new(width, 700.0))
	}

	fn simulator_of(state: &State, size: Size) -> iced_test::Simulator<'_, Message> {
		iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			crate::ui::view(state),
		)
	}

	#[test]
	fn an_untriaged_task_is_listed_at_narrow_and_wide_widths() {
		for width in [320.0, 900.0] {
			let state = state_with_task("");
			let mut ui = simulator(&state, width);
			assert!(ui.find("Reply to Sam").is_ok());
		}
	}

	#[test]
	fn task_list_headings_hide_the_count_and_offer_info() {
		let mut state = state_with_task("");
		for (screen, description) in [
			(
				crate::app::Screen::Overdue,
				"Tasks on any list or the calendar that are past their deadline or planned for an earlier day, and not done. This should be empty! Move tasks that you plan to do in inbox, schedule them for later, or move them to the backlog.",
			),
			(crate::app::Screen::Inbox, "Tasks waiting to be triaged"),
			(
				crate::app::Screen::Today,
				"Tasks for today that still need a time slot",
			),
			(
				crate::app::Screen::Triaged,
				"Tasks ready to be scheduled. Probably don't need this view, triaged tasks should show in projects and be schedule from there.",
			),
			(
				crate::app::Screen::Backlog,
				"Google Tasks parked on this list",
			),
		] {
			state.screen = screen;
			let mut ui = simulator(&state, 500.0);
			let icon = ui
				.find(iced::widget::Id::new("task-list-info"))
				.unwrap()
				.bounds();
			assert!(ui.find(description).is_err(), "{screen:?}");
			// The tab alone names the list: its label appears nowhere below.
			assert!(ui.find("Tasks").is_ok(), "{screen:?}");
			let tabs = ui
				.find(iced::widget::Id::new("plan-tabs"))
				.unwrap()
				.bounds();
			assert!(tabs.contains(icon.center()) || screen == crate::app::Screen::Triaged);
			for label in crate::ui::TASKS_LABELS {
				let below = move |candidate: iced_test::selector::Candidate<'_>| match candidate {
					iced_test::selector::Candidate::Text {
						content, bounds, ..
					} if content == label && bounds.y > tabs.y + tabs.height => Some(bounds),
					_ => None,
				};
				assert!(ui.find(below).is_err(), "{label} is repeated on {screen:?}");
			}
			if screen == crate::app::Screen::Inbox {
				let directory = tempfile::tempdir().unwrap();
				let image = directory.path().join("before");
				assert!(
					ui.snapshot(&iced::Theme::Light)
						.unwrap()
						.matches_image(&image)
						.unwrap()
				);
				let position = icon.center();
				ui.point_at(position);
				ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
					position,
				})]);
				assert!(
					!ui.snapshot(&iced::Theme::Light)
						.unwrap()
						.matches_image(&image)
						.unwrap()
				);
			}
		}
	}

	#[test]
	fn task_list_with_one_task_has_no_count_pill() {
		let state = state_with_task("");
		let size = Size::new(500.0, 700.0);
		let metrics = Metrics::of(size);
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			view(&state, &metrics),
		);
		assert!(ui.find("Reply to Sam").is_ok());
		assert!(ui.find("1").is_err());
	}

	#[test]
	fn navigation_divider_sits_directly_under_the_bar_above_the_submenus() {
		let mut state = state_with_task("");
		for (screen, standalone, view) in [
			(
				crate::app::Screen::Inbox,
				false,
				crate::app::CalendarView::Day,
			),
			(
				crate::app::Screen::Inbox,
				true,
				crate::app::CalendarView::Day,
			),
			(
				crate::app::Screen::Calendar,
				false,
				crate::app::CalendarView::Day,
			),
			(
				crate::app::Screen::Inbox,
				false,
				crate::app::CalendarView::Week,
			),
		] {
			state.screen = screen;
			state.standalone_tasks = standalone;
			state.view = view;
			for width in [200.0, 500.0] {
				let size = Size::new(width, 700.0);
				let metrics = Metrics::of(size);
				let mut ui = iced_test::Simulator::with_size(
					iced_test::core::Settings::default(),
					size,
					super::super::tabs(&state, &metrics),
				);
				let divider = ui
					.find(iced::widget::Id::new("nav-divider"))
					.unwrap()
					.bounds();
				assert_eq!(divider.height, 1.0);
				assert_eq!(divider.width, width);
				// Directly under the main row, whether or not submenus show.
				assert_eq!(
					divider.y + divider.height,
					super::super::nav_bar_height(&metrics)
				);
				let total = super::super::tabs_height(&state, &metrics);
				match ui.find(iced::widget::Id::new("plan-tabs")) {
					Ok(submenus) => {
						let submenus = submenus.bounds();
						assert!(submenus.y >= divider.y + divider.height);
						assert_eq!(submenus.y + submenus.height, total);
						for label in ["Unfinished", "Inbox", "Today", "Backlog"] {
							let tab = ui.find(label).unwrap().bounds();
							assert!(tab.y > divider.y, "{label} is above the rule");
						}
					}
					Err(_) => assert_eq!(total, divider.y + divider.height),
				}
			}
		}
	}

	#[test]
	fn a_webextension_task_is_visible_in_the_inbox_on_ipc_delivery() {
		use crate::app::{Screen, SystemMessage};

		let mut state = State::blank();
		state.screen = Screen::Inbox;
		let request = serde_json::json!({
			"command": "add-to-inbox",
			"source": "webextension",
			"title": "Read the release notes",
			"notes": "https://example.org/releases",
			"url": "https://example.org/releases",
		});
		let handled = crate::webextension::handle_ipc(&request.to_string());
		let event = handled.event.expect(&handled.reply);
		assert_eq!(event.calendar_id, calendar::scheduled::LOCAL_INBOX);
		let (tx, rx) = std::sync::mpsc::channel();
		tx.send(event).unwrap();
		state.inbox_added_rx = Some(rx);

		let _ = crate::app::update(&mut state, Message::System(SystemMessage::InboxAddedPolled));

		assert!(inbox::tasks(&state)[0].details.sending);
		assert!(
			simulator(&state, 400.0)
				.find("Read the release notes")
				.is_ok()
		);
	}

	#[test]
	fn opening_an_inbox_task_exposes_its_actions_in_the_details_pane() {
		let mut state = state_with_task("");
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventOpened("task:one".into())),
		);
		let metrics = Metrics::of(Size::new(320.0, 1800.0));
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(320.0, 1800.0),
			crate::ui::calendar::details_pane(&state, &metrics),
		);
		ui.click("Triage").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::TimeBlocking(tb::Action::Triage(id)) if id == "task:one"
		)));
	}

	#[test]
	fn a_task_title_opens_its_details_beside_the_list() {
		for width in [300.0, 800.0] {
			let state = state_with_task("");
			let mut ui = simulator(&state, width);
			ui.click("Reply to Sam").unwrap();
			assert!(ui.into_messages().any(
				|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "task:one")
			));
		}
	}

	#[test]
	fn inbox_shows_creation_and_modification_times() {
		let mut state = state_with_task("");
		let timestamp = chrono::DateTime::parse_from_rfc3339("2026-10-29T19:30:12Z")
			.unwrap()
			.to_utc();
		state.calendar.events[0].details.task_data = Some(crate::task_db::TaskData {
			id: 100,
			metadata: tb::Metadata {
				created_at: Some(timestamp),
				..Default::default()
			},
		});
		let mut ui = simulator(&state, 500.0);
		assert!(
			ui.find(
				timestamp
					.with_timezone(&Local)
					.format(if state.config.appearance.time_format.is_24_hour() {
						"%Y-%m-%d %H:%M:%S %Z"
					} else {
						"%Y-%m-%d %-I:%M:%S%p %Z"
					})
					.to_string()
			)
			.is_ok()
		);
	}

	#[test]
	fn overdue_shows_due_date_and_estimate_with_clickable_titles() {
		for width in [320.0, 900.0] {
			let mut state = state_with_task("");
			state.screen = crate::app::Screen::Overdue;
			state.calendar.events[0].start =
				calendar::at_clock(crate::clock::now().date_naive().pred_opt().unwrap(), 0, 0);
			state.calendar.events[0].details.description = "".into();
			state.calendar.events[0]
				.details
				.task_data
				.get_or_insert_with(|| zenosyne_core::task_db::TaskData {
					id: 100,
					metadata: Default::default(),
				})
				.metadata
				.deadline = Some(
				zenosyne_core::calendar::deadline::parse_input(&format!(
					"{}",
					state.calendar.events[0].start.date_naive()
				))
				.unwrap(),
			);
			state.calendar.events[0].details.task_data = Some(crate::task_db::TaskData {
				id: 100,
				metadata: tb::Metadata {
					deadline: Some(calendar::deadline::Deadline {
						date: state.calendar.events[0].start.date_naive(),
						time: None,
						each: None,
					}),
					minutes: 90,
					..Default::default()
				},
			});
			let due =
				scheduled_label(&state.calendar.events[0], TimeFormat::TwentyFourHour).unwrap();
			let mut ui = simulator(&state, width);
			for label in [&due, "1h 30m"] {
				assert!(ui.find(label).is_ok(), "{label}");
			}
			ui.click("Reply to Sam").unwrap();
			assert!(ui.into_messages().any(|message| matches!(message,
                Message::Event(EventMessage::EventOpened(id)) if id == "task:one")));
			let _ = crate::app::update(
				&mut state,
				Message::Event(EventMessage::EventOpened("task:one".into())),
			);
			assert_eq!(state.calendar.open_event.as_deref(), Some("task:one"));
			assert!(crate::app::shows_details(state.screen));
		}
	}

	#[test]
	fn overdue_without_a_due_date_or_estimate_shows_deadline_and_missing_values() {
		let mut state = state_with_task("");
		state.calendar.events[0].details.task_data = Some(crate::task_db::TaskData {
			id: 100,
			metadata: tb::Metadata {
				deadline: Some(calendar::deadline::parse_input("2020-01-02").unwrap()),
				..Default::default()
			},
		});
		state.screen = crate::app::Screen::Overdue;
		let mut ui = simulator(&state, 320.0);
		for label in ["None", "2020-01-02", "No estimate"] {
			assert!(ui.find(label).is_ok(), "{label}");
		}
	}

	#[test]
	fn an_invitation_waits_in_the_inbox_and_is_answered_from_there() {
		use crate::calendar::meeting::{Attendance, Guest, Response};
		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let mut invitation = state
			.calendar
			.events
			.iter()
			.find(|event| !event.is_task())
			.cloned()
			.unwrap();
		invitation.id = "far-ahead".into();
		invitation.title = "Quarterly review".into();
		invitation.details.attendance = Attendance {
			guests: vec![Guest {
				email: "me@example.com".into(),
				..Default::default()
			}],
			own_email: Some("me@example.com".into()),
			..Default::default()
		};
		state.inbox.invitations = vec![invitation];
		state.screen = crate::app::Screen::Inbox;

		let mut ui = simulator(&state, 900.0);
		assert!(ui.find("Invitations").is_ok());
		assert!(ui.find("Quarterly review").is_ok());
		assert!(ui.find("Nothing to triage").is_err());
		ui.click("Yes").unwrap();
		let reply = ui
			.into_messages()
			.find(|message| {
				matches!(
					message,
					Message::Event(EventMessage::EventReply(id, Response::Accepted))
						if id == "far-ahead"
				)
			})
			.expect("the answer is sent");

		// Answering works though the event isn't in the range on show. It
		// stays in the inbox, locked, until Google takes the answer.
		let _ = crate::app::update(&mut state, reply);
		assert_eq!(state.inbox.invitations.len(), 1);
		assert!(
			state
				.calendar
				.reply_pending(&state.inbox.invitations[0])
				.is_some()
		);
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventReplied("far-ahead".into(), Ok(()))),
		);
		assert!(state.inbox.invitations.is_empty());
	}

	#[test]
	fn today_opens_from_plan_day_and_uses_the_shared_task_cards() {
		let mut state = state_with_task("");
		let day = crate::clock::now().date_naive();
		state.calendar.events[0].start = calendar::at_clock(day, 0, 0);
		state.calendar.events[0].end = calendar::at_clock(day.succ_opt().unwrap(), 0, 0);
		let mut ui = simulator(&state, 500.0);
		ui.click("Today").unwrap();
		let message = ui
			.into_messages()
			.find(|message| {
				matches!(
					message,
					Message::Navigation(crate::app::NavigationMessage::PlanTabSelected(
						crate::app::PlanTab::Today
					))
				)
			})
			.unwrap();
		let _ = crate::app::update(&mut state, message);
		assert_eq!(state.screen, crate::app::Screen::Today);
		assert!(state.day_plan_active());
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("Reply to Sam").is_ok());
		ui.click("Reply to Sam").unwrap();
		assert!(ui.into_messages().any(|message| matches!(message,
			Message::Event(EventMessage::EventOpened(id)) if id == "task:one"
		)));
		state.calendar.events[0].completed = true;
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("Reply to Sam").is_err());
		assert!(ui.find("No tasks left to slot in today").is_ok());
	}

	#[test]
	fn each_list_searches_titles_and_descriptions_with_its_own_box() {
		let mut state = state_with_task("Ask about the invoice\n");
		let mut plants = state.calendar.events[0].clone();
		plants.id = "task:two".into();
		plants.title = "Water plants".into();
		plants.details.description = String::new();
		state.calendar.events.push(plants);

		let mut ui = simulator(&state, 500.0);
		let search = ui
			.find(crate::ui::controls::TASK_SEARCH_PLACEHOLDER)
			.unwrap();
		ui.point_at(search.bounds().center());
		ui.simulate(iced_test::simulator::click());
		ui.typewrite("invoice");
		let typed = ui
			.into_messages()
			.filter_map(|message| match message {
				Message::Inbox(Action::Search(List::Inbox, query)) => Some(query),
				_ => None,
			})
			.last();
		assert_eq!(typed.as_deref(), Some("invoice"));

		// The description matches the first task, and nothing matches the other.
		let _ = crate::app::update(
			&mut state,
			msg(Action::Search(List::Inbox, "INVOICE ".into())),
		);
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("Reply to Sam").is_ok());
		assert!(ui.find("Water plants").is_err());
		drop(ui);

		let _ = crate::app::update(&mut state, msg(Action::Search(List::Inbox, "water".into())));
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("Water plants").is_ok());
		assert!(ui.find("Reply to Sam").is_err());
		drop(ui);

		let _ = crate::app::update(&mut state, msg(Action::Search(List::Inbox, "nope".into())));
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("No matching tasks").is_ok());
		assert!(ui.find("Nothing to triage").is_err());
		drop(ui);

		// The Triaged list has a box of its own, which starts empty.
		state.screen = crate::app::Screen::Triaged;
		for task in &mut state.calendar.events {
			task.calendar_id = "tasks:triaged".into();
		}
		assert_eq!(state.inbox.query(List::Triaged), "");
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("Reply to Sam").is_ok());
		assert!(ui.find("Water plants").is_ok());
	}

	#[test]
	fn an_empty_inbox_says_so() {
		let mut state = state_with_task("");
		state.calendar.events.clear();
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find("Nothing to triage").is_ok());
	}

	#[test]
	fn the_triaged_tab_lists_triaged_tasks_without_a_triage_button() {
		let mut state = state_with_task("");
		state.calendar.events[0].calendar_id = "tasks:triaged".into();
		state.screen = crate::app::Screen::Triaged;
		let mut ui = simulator(&state, 500.0);
		assert!(ui.find("Reply to Sam").is_ok());
		assert!(ui.find("Move to backlog").is_ok());
		assert!(ui.find("Triage").is_err());
		assert!(ui.find("New task").is_err());
	}

	#[test]
	fn the_new_task_button_starts_a_draft() {
		let mut state = state_with_task("");
		let mut ui = simulator(&state, 400.0);
		ui.click("New task").unwrap();
		assert!(
			ui.into_messages()
				.any(|m| matches!(m, Message::Inbox(Action::NewTask)))
		);

		let _ = inbox::update(&mut state, Action::NewTask);
		assert!(state.inbox.draft.is_some());
	}

	#[test]
	fn new_tasks_stay_in_the_sidebar_with_every_planning_window_open() {
		use crate::app::{CalendarView, Sidebar};
		use iced::widget::Id;

		for (view, screen) in [
			(CalendarView::Day, crate::app::Screen::Calendar),
			(CalendarView::Day, crate::app::Screen::Inbox),
			(CalendarView::Week, crate::app::Screen::Inbox),
			(CalendarView::TwoWeek, crate::app::Screen::Inbox),
			(CalendarView::Month, crate::app::Screen::Inbox),
		] {
			let mut state = state_with_task("");
			state.screen = screen;
			state.sidebar = Some(Sidebar {
				width: 400.0,
				side: crate::panel::Side::Left,
			});
			state.view = view;
			state.main_window = Some(iced::window::Id::unique());
			state.editor_window = Some(iced::window::Id::unique());

			let mut ui = simulator(&state, 400.0);
			ui.click(Id::new("panel-add-task")).unwrap();
			let message = ui
				.into_messages()
				.find(|message| matches!(message, Message::Inbox(Action::NewTask)))
				.expect("manual entry opens a task");
			let _ = crate::app::update(&mut state, message);

			let mut main = simulator(&state, 400.0);
			assert!(main.find(Capture::Manual.label()).is_ok(), "{view:?}");
			assert!(main.find("Cancel").is_ok(), "{view:?}");
			assert!(
				main.find("✕").is_err(),
				"the heading has no close: {view:?}"
			);
			assert!(
				main.find(Id::new("nav-settings")).is_err(),
				"the navigation must be replaced by the form"
			);
			assert!(
				main.find("Reply to Sam").is_err(),
				"the task list must be replaced by the form"
			);
			assert!(
				main.find(Id::new("panel-add-task")).is_err(),
				"the footer must be replaced by the form"
			);
			let mut editor = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(900.0, 700.0),
				crate::ui::editor_window(&state),
			);
			assert!(editor.find(Capture::Manual.label()).is_err(), "{view:?}");
			drop(main);
			drop(editor);

			let _ = crate::app::update(&mut state, Message::Inbox(Action::Cancel));
			let mut main = simulator(&state, 400.0);
			assert!(main.find(Id::new("nav-settings")).is_ok(), "{view:?}");
			assert!(main.find(Id::new("panel-add-task")).is_ok());
		}
	}

	fn sidebar_state() -> State {
		use crate::app::Sidebar;
		let mut state = state_with_task("");
		state.sidebar = Some(Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		let _ = crate::app::update(&mut state, msg(Action::NewTask));
		state
	}

	/// Clicks `target` and applies what it sends.
	fn click_through(state: &mut State, target: &str) {
		let messages: Vec<_> = {
			let mut ui = simulator(state, 400.0);
			ui.click(target).unwrap();
			ui.into_messages().collect()
		};
		for message in messages {
			let _ = crate::app::update(state, message);
		}
	}

	#[test]
	fn the_form_names_how_the_item_is_taken_in_without_offering_another_way() {
		let mut state = sidebar_state();
		{
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find(Capture::Manual.label()).is_ok());
			assert!(ui.find("Time Block").is_ok());
			assert!(ui.find("Record voice").is_err());
			assert!(ui.find("Start recording").is_err());
		}
		let _ = crate::app::update(&mut state, msg(Action::Cancel));
		let _ = crate::app::update(&mut state, msg(Action::NewMultimedia(Capture::Voice)));
		assert_eq!(state.inbox.draft.as_ref().unwrap().capture, Capture::Voice);
		{
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find("Record voice").is_ok());
			assert!(ui.find("Start recording").is_ok());
			assert!(ui.find("Add title").is_ok());
			for other in [Capture::Text, Capture::Picture, Capture::Upload] {
				assert!(ui.find(other.label()).is_err(), "{other:?} offered");
			}
			assert!(ui.find(Capture::Manual.label()).is_err());
		}
		let _ = crate::app::update(&mut state, msg(Action::Cancel));
		let _ = crate::app::update(&mut state, msg(Action::NewMultimedia(Capture::Text)));
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find(Capture::Text.label()).is_ok());
		assert!(ui.find("Record voice").is_err());
		// Only what is read is offered, and there is nothing to add yet.
		assert!(ui.find("Find events").is_ok());
		assert!(ui.find("Time Block").is_err());
		ui.click("Add").unwrap();
		assert!(
			ui.into_messages()
				.all(|m| !matches!(m, Message::Inbox(Action::Create)))
		);
	}

	#[test]
	fn the_footers_new_button_takes_everything_beside_the_logs() {
		use iced::widget::Id;
		let mut state = sidebar_state();
		let _ = crate::app::update(&mut state, msg(Action::Cancel));
		let mut ui = simulator(&state, 400.0);
		let footer = ui.find(Id::new("panel-footer")).unwrap().bounds();
		let logs = ui.find(Id::new("activity-status")).unwrap().bounds();
		let new = ui.find(Id::new("panel-add-task")).unwrap().bounds();
		assert!(
			(new.width - 2.0 * logs.width).abs() < 2.0,
			"{logs:?} {new:?}"
		);
		assert!((new.x + new.width - footer.x - footer.width).abs() < 1.0);
	}

	#[test]
	fn from_media_lists_the_ways_to_add_over_the_foot_of_the_form() {
		use crate::app::Popup;
		use iced::widget::Id;
		use zenosyne_core::footer::FROM_MEDIA_LABEL;
		for dock in [false, true] {
			let mut state = if dock {
				let mut state = state_with_task("");
				state.task_creation_window = true;
				let _ = crate::app::update(&mut state, msg(Action::NewTask));
				state
			} else {
				sidebar_state()
			};
			let _ = crate::app::update(&mut state, msg(Action::Title("Plan launch".into())));
			{
				let mut ui = simulator(&state, 400.0);
				let media = ui.find(Id::new("from-media")).unwrap().bounds();
				let cancel = ui.find("Cancel").unwrap().bounds();
				assert!(media.y >= cancel.y + cancel.height, "at the very bottom");
				for capture in Capture::MULTIMEDIA {
					assert!(ui.find(capture.label()).is_err(), "{capture:?}");
				}
			}
			click_through(&mut state, FROM_MEDIA_LABEL);
			assert_eq!(state.popup, Some(Popup::MediaMenu));
			{
				let mut ui = simulator(&state, 400.0);
				let media = ui.find(Id::new("from-media")).unwrap().bounds();
				let menu = ui.find(Id::new("media-menu")).unwrap().bounds();
				let gap = media.y - (menu.y + menu.height);
				assert!((gap - 4.0).abs() < 1.0, "{menu:?} {media:?}");
				for capture in Capture::MULTIMEDIA {
					assert!(ui.find(capture.label()).is_ok(), "{capture:?}");
				}
			}

			click_through(&mut state, Capture::Voice.label());
			assert_eq!(state.popup, None);
			let draft = state.inbox.draft.as_ref().unwrap();
			assert_eq!(draft.capture, Capture::Voice);
			assert_eq!(draft.title, "Plan launch", "what was typed is kept");
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find("Start recording").is_ok());
			assert!(ui.find(FROM_MEDIA_LABEL).is_err());
			assert!(ui.find(Id::new("media-menu")).is_err());
		}
	}

	#[test]
	fn the_media_list_puts_itself_away_without_closing_the_form() {
		use zenosyne_core::footer::FROM_MEDIA_LABEL;
		// Clicking the form beside the list, or the button again, only puts the
		// list away.
		for target in ["Event", FROM_MEDIA_LABEL] {
			let mut state = sidebar_state();
			click_through(&mut state, FROM_MEDIA_LABEL);
			click_through(&mut state, target);
			assert_eq!(state.popup, None, "{target}");
			let draft = state.inbox.draft.as_ref().expect("the form stays");
			assert_eq!(draft.capture, Capture::Manual);
			assert_eq!(draft.kind, None, "the form under it takes no click");
		}
		// The form closing takes the list with it.
		let mut state = sidebar_state();
		click_through(&mut state, FROM_MEDIA_LABEL);
		let _ = crate::app::update(&mut state, msg(Action::Cancel));
		assert_eq!(state.popup, None);
	}

	#[test]
	fn a_new_items_kind_chip_opens_its_color() {
		let mut state = sidebar_state();
		// The type buttons are put away, so only the chip says "Task".
		let _ = crate::app::update(&mut state, msg(Action::Capture(Capture::Voice)));
		{
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find("Reset to default").is_err());
		}
		click_through(&mut state, "Task");
		assert_eq!(state.color_menu.as_deref(), Some(crate::inbox::DRAFT_ID));
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find("Reset to default").is_ok());
	}

	#[test]
	fn the_docks_plus_lists_manual_and_every_multimedia_way_before_a_form() {
		use zenosyne_core::footer;
		let mut state = state_with_task("");
		state.task_creation_window = true;
		state.popup = Some(crate::app::Popup::NewMenu);
		{
			let mut ui = simulator_of(&state, Size::new(440.0, 800.0));
			assert!(ui.find(footer::MANUAL_TIP).is_ok());
			assert!(ui.find(footer::MULTIMEDIA_TIP).is_ok());
			for capture in Capture::MULTIMEDIA {
				assert!(ui.find(capture.label()).is_ok(), "{capture:?}");
			}
			assert!(ui.find("Time Block").is_err(), "no form yet");
		}
		for (label, expected) in [
			(footer::MANUAL_TIP, Capture::Manual),
			(Capture::Voice.label(), Capture::Voice),
		] {
			let _ = crate::app::update(&mut state, msg(Action::Cancel));
			state.popup = Some(crate::app::Popup::NewMenu);
			let mut ui = simulator_of(&state, Size::new(440.0, 800.0));
			ui.click(label).unwrap();
			let message = ui
				.into_messages()
				.find(|m| {
					matches!(
						m,
						Message::Inbox(Action::NewTask | Action::NewMultimedia(_))
					)
				})
				.expect("choosing a way opens the form");
			let _ = crate::app::update(&mut state, message);
			assert_eq!(state.popup, None);
			assert_eq!(
				state.inbox.draft.as_ref().map(|d| d.capture),
				Some(expected)
			);
		}
	}

	#[test]
	fn the_dock_popover_offers_every_type_in_the_same_form() {
		let mut state = state_with_task("");
		state.task_creation_window = true;
		let _ = crate::app::update(&mut state, msg(Action::NewTask));
		for (label, kind) in [
			("Event", calendar::DraftKind::Event),
			("Time Block", calendar::DraftKind::TimeBlock),
			("Habit", calendar::DraftKind::Habit),
			("Task", calendar::DraftKind::Task),
		] {
			let mut ui = simulator_of(&state, Size::new(440.0, 800.0));
			assert!(ui.find("Sleep").is_err());
			ui.click(label).unwrap();
			let message = ui
				.into_messages()
				.find(|message| {
					matches!(message,
						Message::Inbox(Action::KindSelected(value)) if *value == kind
					)
				})
				.expect("the dock offers the type selector");
			let _ = crate::app::update(&mut state, message);
		}
	}

	#[test]
	fn only_an_event_is_created_with_a_meeting() {
		let mut state = sidebar_state();
		for (kind, meets) in [
			(calendar::DraftKind::Event, true),
			(calendar::DraftKind::TimeBlock, false),
			(calendar::DraftKind::Habit, false),
		] {
			let _ = crate::app::update(&mut state, msg(Action::KindSelected(kind)));
			let mut ui = simulator_of(&state, Size::new(400.0, 1600.0));
			assert!(ui.find("Organization").is_ok(), "{kind:?}");
			assert_eq!(ui.find("Meeting").is_ok(), meets, "{kind:?}");
		}
	}

	#[test]
	fn view_in_calendar_previews_the_form_and_returns_to_it() {
		use crate::inbox::preview::PreviewAction;
		for kind in [calendar::DraftKind::Task, calendar::DraftKind::Event] {
			let mut state = sidebar_state();
			let _ = crate::app::update(&mut state, msg(Action::Title("Plan launch".into())));
			let _ = crate::app::update(&mut state, msg(Action::KindSelected(kind)));
			// The forms scroll; a tall window keeps the button in reach.
			let mut ui = simulator_of(&state, Size::new(400.0, 1600.0));
			ui.click("View in calendar").unwrap();
			let message = ui
				.into_messages()
				.find(|message| {
					matches!(
						message,
						Message::Inbox(Action::Preview(PreviewAction::Open))
					)
				})
				.expect("the button opens the preview");
			let _ = crate::app::update(&mut state, message);
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find("1 new item").is_ok(), "{kind:?}");
			assert!(ui.find("Plan launch").is_ok(), "{kind:?}");
			assert!(ui.find("Day").is_ok() && ui.find("Week").is_ok());
			assert!(
				ui.find("Add").is_ok(),
				"a single item can be added from the preview"
			);
			assert!(
				ui.find("Event").is_err(),
				"the type selector gives way to the preview"
			);
			ui.click("Back to edit").unwrap();
			let message = ui
				.into_messages()
				.find(|message| {
					matches!(
						message,
						Message::Inbox(Action::Preview(PreviewAction::Close))
					)
				})
				.unwrap();
			let _ = crate::app::update(&mut state, message);
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find("View in calendar").is_ok());
		}
	}

	#[test]
	fn the_preview_lists_several_items_in_the_day_and_week() {
		use crate::inbox::preview::{self, PreviewAction, Proposal, When};
		let mut state = sidebar_state();
		let today = crate::clock::now().date_naive();
		let at = |title: &str, day: chrono::NaiveDate, hour: u32| {
			let start = calendar::at_clock(day, hour, 0);
			Proposal {
				kind: calendar::DraftKind::Event,
				title: title.into(),
				when: Some(When {
					start,
					end: start + chrono::Duration::hours(1),
					all_day: false,
					repeat: None,
				}),
				color: calendar::colors::DEFAULT_EVENT,
			}
		};
		let tomorrow = today + chrono::Duration::days(1);
		let mut undated = at("Buy stamps", today, 0);
		undated.kind = calendar::DraftKind::Task;
		undated.when = None;
		let _ = preview::open(
			&mut state,
			vec![at("Standup", today, 9), at("Gym", tomorrow, 18), undated],
			false,
		);
		for span in [preview::Span::Week, preview::Span::Day] {
			let _ = crate::app::update(&mut state, msg(Action::Preview(PreviewAction::Span(span))));
			for width in [400.0, 900.0] {
				let mut ui = simulator(&state, width);
				assert!(ui.find("3 new items").is_ok());
				for title in ["Standup", "Gym", "Buy stamps"] {
					assert!(ui.find(title).is_ok(), "{title} in the list");
				}
				assert!(
					ui.find("Task · No date yet, so it won't show on the calendar")
						.is_ok()
				);
				// Several items from elsewhere are not saved by the form's Add.
				assert!(ui.find("Add").is_err());
			}
		}
	}

	#[test]
	fn the_sidebar_selector_opens_every_creation_form_without_saving() {
		use crate::app::{CalendarView, Sidebar};
		let heading = Capture::Manual.label();
		for (label, kind) in [
			("Event", calendar::DraftKind::Event),
			("Time Block", calendar::DraftKind::TimeBlock),
			("Habit", calendar::DraftKind::Habit),
		] {
			let mut state = state_with_task("");
			state.sidebar = Some(Sidebar {
				width: 400.0,
				side: crate::panel::Side::Left,
			});
			state.view = CalendarView::Week;
			state.editor_window = Some(iced::window::Id::unique());
			let _ = crate::app::update(&mut state, msg(Action::NewTask));
			let mut ui = simulator(&state, 400.0);
			ui.click(label).unwrap();
			let message = ui
				.into_messages()
				.find(|message| {
					matches!(message,
						Message::Inbox(Action::KindSelected(value)) if *value == kind
					)
				})
				.expect("the type selector switches the draft");
			let _ = crate::app::update(&mut state, message);
			assert!(!state.inbox.draft.as_ref().unwrap().saving);
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find(heading).is_ok(), "{label}");
			assert!(ui.find("Add").is_ok(), "{label}");
			assert!(ui.find("Schedule").is_err());
			let mut editor = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(900.0, 700.0),
				crate::ui::editor_window(&state),
			);
			assert!(
				editor.find(heading).is_err(),
				"{label} stays in the sidebar"
			);
		}
	}

	#[test]
	fn a_task_from_gmail_is_marked_and_a_plain_one_is_not() {
		let link = "https://mail.google.com/mail/u/0/#inbox/FMfcgzQgLjNPlfJCVRfnNkPGkLhWClCW";
		let state = state_with_task(link);
		let source = integrations::source_in(&state.calendar.events[0].details.description);
		assert_eq!(source.unwrap().url, link);
		// Drawing the row with the icon must not disturb the rest of it.
		let mut ui = simulator(&state, 300.0);
		assert!(ui.find("Reply to Sam").is_ok());
	}
}

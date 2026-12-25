//! A task list: the field that finds or adds a task, the tasks under their
//! headings or a card at a time, and the bar that says what was just done.

use crate::ui::button;
use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::widget::{Space, column, container, mouse_area, row, stack, text, tooltip};
use iced::{Center, Color, Element, Fill, Length, Point, Rectangle, Renderer, Theme, mouse};
use zenosyne_core::task_bulk::{self as bulk, Edit};
use zenosyne_core::task_list::{self, Finder, Group, RowMeta, TaskListKind, duration};
use zenosyne_core::theme::priority;
use zenosyne_core::theme::task_icons::TaskIcon;
use zenosyne_core::timeblocking::{BacklogSection, Priority};

use super::controls;
use super::layout::Metrics;
use super::source_icon;
use crate::app::{EventMessage, Message, Screen, State, TaskMessage};
use crate::calendar::Event;
use crate::calendar::task_sort::InboxSort;
use crate::integrations;
use crate::task_bulk::{self, Action, Menu, ProjectChoice, Target, idle, project_choices};
use crate::timeblocking as tb;

const PLACEHOLDER: &str = "Find or add a task";
/// The scroller a row is brought into view in.
const SCROLLER: &str = "task-list";
/// How far a row's text is from the edge of the surface it is on.
const ROW_PADDING: [f32; 2] = [7.0, 10.0];
const RING: f32 = 18.0;
/// A square icon button in a row, a menu's trigger or the bar.
const ICON_BUTTON: f32 = 26.0;
const DAY_MENU: f32 = 220.0;
const MORE_MENU: f32 = 160.0;
const VIEW_MENU: f32 = 220.0;

fn msg(action: Action) -> Message {
	Message::TaskBulk(action)
}

/// The widget id of a task's row.
fn row_id(id: &str) -> iced::widget::Id {
	iced::widget::Id::from(format!("task-row-{id}"))
}

/// One task list. `lead` goes above its tasks, such as the invitations of the
/// Inbox, and is told what the field is finding.
pub(super) fn view<'a>(
	state: &'a State,
	screen: Screen,
	metrics: &Metrics,
	lead: impl FnOnce(&Finder) -> Option<Element<'a, Message>>,
) -> Element<'a, Message> {
	let kind = task_bulk::kind(screen);
	let finder = task_bulk::finder(state, screen);
	let mut body = column![].spacing(metrics.spacing).width(Fill);
	// Triaged is not one of the tabs that name the other lists.
	if kind.is_none() {
		body = body.push(controls::task_list_heading(
			"Triaged",
			super::inbox::explanation(screen).unwrap_or_default(),
			metrics,
		));
	}
	body = body.push(field(state, screen, kind, metrics));
	let lead = lead(&finder);
	let leading = lead.is_some();
	body = body.push(lead.unwrap_or_else(|| Space::new().into()));

	if task_bulk::cards(state, screen) {
		body = body.push(cards(state, screen, metrics));
	} else {
		let tasks = task_bulk::shown(state, screen);
		// The backlog's horizons stay up while empty, to be dropped on.
		let sections = screen == Screen::Backlog && finder.is_empty();
		if tasks.is_empty() && !leading {
			body = body.push(empty(state, screen, kind, &finder, metrics));
		}
		if !tasks.is_empty() || sections {
			for group in groups(state, screen, &tasks) {
				body = body.push(group_view(state, screen, group, metrics));
			}
		}
		if finder.is_empty()
			&& let Some(finished) = finished(state, screen, metrics)
		{
			body = body.push(finished);
		}
	}
	let list = controls::scroll_pane(body, metrics.padding)
		.id(iced::widget::Id::new(SCROLLER))
		.width(Fill)
		.height(Fill);
	let mut page = column![list].width(Fill).height(Fill);
	if let Some(foot) = foot(state, screen, metrics) {
		page = page.push(
			container(foot)
				.padding(iced::Padding::new(metrics.padding).top(0))
				.width(Fill),
		);
	}
	page.into()
}

// --------------------------------------------------------------------- field

/// The field, what it would do with what is typed, and the list's own menu.
fn field<'a>(
	state: &'a State,
	screen: Screen,
	kind: Option<TaskListKind>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let value = task_bulk::query(state, screen);
	let left = size + 17.0;
	let input = controls::text_input(PLACEHOLDER, value)
		.id(iced::widget::Id::new(task_bulk::FIELD))
		.on_input(move |text| task_bulk::typed(screen, text))
		.on_submit(msg(Action::Add { force: false }))
		.padding(iced::Padding::from([7, 9]).left(left))
		.size(size)
		.width(Fill);
	let input = super::task_input::list_input(
		input,
		value,
		task_bulk::tokens(state, screen),
		size,
		msg(Action::Add { force: true }),
	);
	let mark = container(icon(TaskIcon::Find, size + 2.0, secondary))
		.padding(iced::Padding::ZERO.left(9))
		.height(Fill)
		.align_y(Center);
	let mut line = row![container(stack![input, mark]).width(Fill)]
		.spacing(4)
		.align_y(Center);
	if let Some(kind) = kind {
		line = line.push(view_menu(state, screen, kind, metrics));
	}
	let mut body = column![line].spacing(6).width(Fill);
	if !value.trim().is_empty() {
		body = body.push(preview(state, screen, metrics));
	}
	body.into()
}

/// What is typed, read as a task: its details, and either how many tasks it
/// finds or where it would go.
fn preview<'a>(state: &'a State, screen: Screen, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label() - 1.0;
	let task = task_bulk::quick(state, screen);
	let found = if task_bulk::finder(state, screen).is_empty() {
		0
	} else {
		task_bulk::shown(state, screen).len()
	};
	let mut line = row![].spacing(6).align_y(Center);
	if let Some(priority) = task.metadata.priority {
		line = line.push(controls::priority_badge(priority, size));
	}
	if task.metadata.minutes > 0 {
		line = line.push(chip(
			text(duration(task.metadata.minutes)).size(size).into(),
		));
	}
	for id in &task.metadata.projects {
		if let Some(project) = project(state, *id, size) {
			line = line.push(chip(project));
		}
	}
	let today = crate::inbox::today();
	if let Some(day) = task.deadline {
		let label = format!("Deadline {}", task_list::relative_day(day, today));
		line = line.push(chip(text(label).size(size).into()));
	}
	for label in &task.metadata.labels {
		line = line.push(chip(text(format!("#{label}")).size(size).into()));
	}
	line = line.push(
		text(if state.task_bulk.adding {
			"Adding…".to_owned()
		} else if found > 0 {
			format!("{found} found")
		} else {
			format!("Goes to {}", task_list::destination(&task, today))
		})
		.size(size)
		.style(text::secondary),
	);
	let ready = !task.title.trim().is_empty() && !state.task_bulk.adding;
	let add = button(text(if found > 0 { "Add new" } else { "Add" }).size(size))
		.padding([3, 9])
		.style(if found > 0 {
			controls::ghost
		} else {
			controls::primary
		})
		.on_press_maybe(ready.then(|| msg(Action::Add { force: true })));
	row![container(line.wrap()).width(Fill), add]
		.spacing(6)
		.align_y(Center)
		.into()
}

/// Whether the list is shown as cards, and its order.
fn view_menu<'a>(
	state: &'a State,
	screen: Screen,
	kind: TaskListKind,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let mut items = column![].spacing(2);
	if kind.has_cards() {
		let cards = task_bulk::wants_cards(state, screen);
		let (mark, label) = if cards {
			(TaskIcon::List, "Show as a list")
		} else {
			(TaskIcon::Cards, "Show as cards")
		};
		items = items
			.push(menu_item(
				mark,
				label,
				None,
				msg(Action::Cards(!cards)),
				false,
				size,
			))
			.push(
				container(iced::widget::rule::horizontal(1).style(super::footer_divider))
					.padding([3, 0]),
			);
	}
	items = items
		.push(container(text("Sort by").size(size - 1.0).style(text::secondary)).padding([3, 9]));
	let current = state.config.calendar.task_sort(kind);
	for sort in InboxSort::ALL {
		let mark: Element<'a, Message> = if sort == current {
			icon(TaskIcon::Done, size, plain)
		} else {
			Space::new().width(size).into()
		};
		items = items.push(
			button(row![text(sort.to_string()).size(size).width(Fill), mark].align_y(Center))
				.padding([5, 9])
				.width(Fill)
				.style(controls::bare)
				.on_press(Message::Inbox(crate::inbox::Action::Sort(kind, sort))),
		);
	}
	let open = state.task_bulk.menu == Some(Menu::View);
	let trigger = icon_button(
		TaskIcon::More,
		"task-list-view",
		"Cards and sorting",
		Some(msg(Action::Menu((!open).then_some(Menu::View)))),
		plain,
	);
	menu(trigger, items.into(), open, VIEW_MENU)
}

// ---------------------------------------------------------------------- list

fn empty<'a>(
	state: &State,
	screen: Screen,
	kind: Option<TaskListKind>,
	finder: &Finder,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	if !finder.is_empty() {
		return text("No matching tasks")
			.size(size)
			.style(text::secondary)
			.into();
	}
	let Some(kind) = kind else {
		return text("Nothing triaged yet")
			.size(size)
			.style(text::secondary)
			.into();
	};
	let (heading, explanation) = kind.empty();
	let heading = if screen == Screen::Backlog {
		let list = state
			.config
			.calendar
			.backlog_list
			.clone()
			.unwrap_or_else(|| {
				format!(
					"tasks:{}",
					crate::config::CalendarSettings::DEFAULT_BACKLOG_LIST
				)
			});
		format!("No tasks on the {} list", tb::task_list_name(state, &list))
	} else {
		heading.to_owned()
	};
	column![
		text(heading).size(size),
		text(explanation).size(size - 1.0).style(text::secondary),
	]
	.spacing(2)
	.into()
}

/// The tasks shown, under the headings `screen` puts them under. One without
/// a label is the whole list.
fn groups<'a>(state: &State, screen: Screen, tasks: &[&'a Event]) -> Vec<Group<'a>> {
	match screen {
		Screen::Overdue => task_list::by_age(tasks, &state.config.calendar, crate::clock::now()),
		Screen::Backlog => BacklogSection::ALL
			.into_iter()
			.map(|section| Group {
				label: section.label(),
				tasks: tasks
					.iter()
					.copied()
					.filter(|task| tb::metadata(task).backlog_section == section)
					.collect(),
				movable: Vec::new(),
			})
			.collect(),
		_ => vec![Group {
			label: "",
			tasks: tasks.to_vec(),
			movable: Vec::new(),
		}],
	}
}

fn group_view<'a>(
	state: &'a State,
	screen: Screen,
	group: Group<'a>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let mut body = column![].spacing(5).width(Fill);
	if !group.label.is_empty() {
		let mut line = row![
			text(group.label).size(size).font(semibold()),
			text(group.tasks.len().to_string())
				.size(size - 1.0)
				.style(text::secondary),
			Space::new().width(Fill),
		]
		.spacing(6)
		.align_y(Center);
		if !group.movable.is_empty() {
			let today = Edit::Day(crate::inbox::today());
			line = line.push(
				button(text("Move all to today").size(size - 1.0))
					.padding([2, 6])
					.style(controls::ghost)
					.on_press_maybe(idle(state).then(|| {
						msg(Action::Do(
							bulk::Action::Edit(today),
							Target::Tasks(group.movable.clone()),
						))
					})),
			);
		}
		body = body.push(line);
	}
	if !group.tasks.is_empty() {
		body = body.push(rows(
			group
				.tasks
				.into_iter()
				.map(|task| task_row(state, screen, task, metrics)),
		));
	}
	if screen != Screen::Backlog {
		return body.into();
	}
	let section = BacklogSection::ALL
		.into_iter()
		.find(|section| section.label() == group.label)
		.unwrap_or_default();
	// Outlined while a task is in the air, to show it can be dropped here.
	let dragging = state.timeblocking.dragging.is_some();
	let target = container(body)
		.width(Fill)
		.style(move |theme: &Theme| container::Style {
			border: iced::Border {
				color: if dragging {
					theme.extended_palette().primary.base.color
				} else {
					Color::TRANSPARENT
				},
				width: 1.0,
				radius: controls::RADIUS_ROW.into(),
			},
			..Default::default()
		});
	mouse_area(target)
		.on_release(Message::TimeBlocking(tb::Action::DropBacklogSection(
			section,
		)))
		.into()
}

/// Rows on one surface, with a thin line between them.
fn rows<'a>(rows: impl Iterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
	let mut list = column![].width(Fill);
	for (index, row) in rows.enumerate() {
		if index > 0 {
			list = list.push(iced::widget::rule::horizontal(1).style(super::footer_divider));
		}
		list = list.push(row);
	}
	container(list)
		.padding(1)
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

/// A task: the ring that finishes it, its title and what it carries. Pointing
/// at it shows what else can be done to it.
fn task_row<'a>(
	state: &'a State,
	screen: Screen,
	task: &'a Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let workspace = &state.task_bulk;
	let selectable = bulk::selectable(task);
	let picked = selectable && workspace.picked(screen, &task.id);
	let picking = workspace.selection(screen).map_or(0, |selection| {
		selection.count(&task_bulk::shown(state, screen))
	});
	let marked = workspace.focused(screen) == Some(task.id.as_str())
		|| state.calendar.open_event.as_deref() == Some(task.id.as_str());
	let open = if picking > 0 {
		msg(Action::Open(task.id.clone()))
	} else {
		Message::Event(EventMessage::EventOpened(task.id.clone()))
	};
	let base = face(state, screen, task, metrics, picked, marked, Some(open));
	let base = super::task_drag::task_drag(base, &task.id, state.timeblocking.dragging.as_deref());
	let mark = state.motion.mark(&task.id);
	if !selectable {
		let base = controls::unconfirmed(base, &task.details, false);
		return container(super::motion::squash(base, mark))
			.id(row_id(&task.id))
			.into();
	}
	// The outline goes under the buttons, which still work on such a task.
	let base = controls::unconfirmed(base, &task.details, false);
	// While some are picked, only those offer anything, and it is done to all.
	let row = if picking > 0 && !picked {
		base
	} else {
		let menu_open = matches!(
			&workspace.menu,
			Some(Menu::Day(id) | Menu::More(id)) if *id == task.id
		);
		let pinned = menu_open || (picked && workspace.anchor(screen) == Some(task.id.as_str()));
		let actions = container(row_actions(state, screen, task, picking, metrics))
			.padding([4, 5])
			.width(Fill)
			.height(Fill)
			.align_x(iced::alignment::Horizontal::Right);
		if pinned {
			stack![base, actions].into()
		} else {
			iced::widget::hover(base, actions)
		}
	};
	container(super::pick_area::pick_area(
		super::motion::squash(row, mark),
		msg(Action::Toggle(task.id.clone())),
		msg(Action::Range(task.id.clone())),
	))
	.id(row_id(&task.id))
	.into()
}

/// What a row looks like, whatever can be done with it.
fn face<'a>(
	state: &'a State,
	screen: Screen,
	task: &'a Event,
	metrics: &Metrics,
	picked: bool,
	marked: bool,
	press: Option<Message>,
) -> Element<'a, Message> {
	let size = metrics.label();
	let finished = !task_list::open(task);
	let mut heading = row![].spacing(5).align_y(Center);
	if let Some(source) = integrations::source_in(&task.details.description) {
		heading = heading.push(source_icon::link(&source, 15.0));
	}
	heading = heading.push(
		text(&task.title)
			.wrapping(text::Wrapping::WordOrGlyph)
			.size(size + 1.0)
			.font(controls::pending_font(
				if finished {
					iced::Font::DEFAULT
				} else {
					semibold()
				},
				task.details.unconfirmed(),
			))
			.style(if finished {
				text::secondary
			} else {
				text::default
			})
			.width(Fill),
	);
	let content = row![
		ring(state, task),
		column![heading, meta_line(state, screen, task, size - 1.0)]
			.spacing(2)
			.width(Fill),
	]
	.spacing(9);
	button(content)
		.padding(ROW_PADDING)
		.width(Fill)
		.on_press_maybe(press)
		.style(move |theme: &Theme, status| {
			let palette = theme.extended_palette();
			let background = if picked {
				// Strong enough to tell from pointing at it in every theme.
				let strength = if palette.is_dark { 0.08 } else { 0.16 };
				Some(palette.primary.base.color.scale_alpha(strength))
			} else if status == button::Status::Hovered {
				Some(palette.background.weaker.color)
			} else {
				None
			};
			button::Style {
				background: background.map(Into::into),
				text_color: palette.background.base.text,
				border: iced::Border {
					color: if marked {
						palette.primary.base.color
					} else {
						Color::TRANSPARENT
					},
					width: 1.0,
					radius: controls::RADIUS_CONTROL.into(),
				},
				..Default::default()
			}
		})
		.into()
}

/// The line under a title.
fn meta_line<'a>(
	state: &'a State,
	screen: Screen,
	task: &Event,
	size: f32,
) -> Element<'a, Message> {
	let on_day = (screen == Screen::Today).then(crate::inbox::today);
	let meta = RowMeta::of(
		task,
		&state.config.calendar,
		state.config.appearance.time_format,
		crate::clock::now(),
		on_day,
	);
	if meta.is_empty() {
		return text(task_list::bare_line(task))
			.size(size)
			.style(text::secondary)
			.into();
	}
	let tone = |late: bool| if late { text::danger } else { text::secondary };
	let mut line = row![].spacing(9).align_y(Center);
	if let Some((day, late)) = meta.day {
		line = line.push(
			row![
				icon(
					TaskIcon::Day,
					size + 1.0,
					if late { danger } else { secondary }
				),
				text(day).size(size).style(tone(late)),
			]
			.spacing(4)
			.align_y(Center),
		);
	}
	if let Some(time) = meta.time {
		line = line.push(text(time).size(size).style(text::secondary));
	}
	if let Some((deadline, late)) = meta.deadline {
		line = line.push(text(deadline).size(size).style(tone(late)));
	}
	if let Some(estimate) = meta.estimate {
		line = line.push(text(estimate).size(size).style(text::secondary));
	}
	for id in meta.projects {
		if let Some(project) = project(state, id, size) {
			line = line.push(project);
		}
	}
	for label in meta.labels {
		line = line.push(text(format!("#{label}")).size(size).style(text::secondary));
	}
	line.wrap().into()
}

/// The circle that finishes a task, or opens a finished one again. Its color
/// is the task's priority.
fn ring<'a>(state: &State, task: &Event) -> Element<'a, Message> {
	let finished = !task_list::open(task);
	// Habits, and tasks opened again, go the way they do everywhere else.
	let message = if !finished && bulk::selectable(task) {
		msg(Action::Do(
			bulk::Action::Complete,
			Target::Task(task.id.clone()),
		))
	} else {
		Message::Task(TaskMessage::TaskToggled(task.id.clone()))
	};
	let face = iced::widget::canvas(Ring {
		priority: tb::metadata(task).priority,
		finished,
	})
	.width(RING)
	.height(RING);
	button(face)
		.padding(0)
		.style(|_, _| button::Style::default())
		.on_press_maybe((idle(state) && !task.details.sending).then_some(message))
		.into()
}

struct Ring {
	priority: Option<Priority>,
	finished: bool,
}

impl canvas::Program<Message> for Ring {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let palette = theme.extended_palette();
		let paint = self
			.priority
			.and_then(|priority| priority::paint(priority, palette.is_dark, false));
		let edge = paint.map_or(palette.background.strongest.color, |paint| paint.edge);
		let centre = Point::new(bounds.width / 2.0, bounds.height / 2.0);
		let circle = Path::circle(centre, bounds.width / 2.0 - 1.0);
		if self.finished {
			frame.fill(&circle, palette.background.strongest.color);
		} else if let Some(paint) = paint {
			frame.fill(&circle, paint.fill);
		}
		frame.stroke(&circle, Stroke::default().with_color(edge).with_width(1.8));
		let check = if self.finished {
			Some(palette.background.weakest.color)
		} else {
			cursor
				.is_over(bounds)
				.then(|| paint.map_or(palette.background.base.text, |paint| paint.ink))
		};
		if let Some(color) = check {
			let scale = bounds.width / 24.0 * 0.66;
			frame.translate(iced::Vector::new(bounds.width * 0.17, bounds.height * 0.17));
			for shape in TaskIcon::Done.picture() {
				frame.stroke(
					&super::more_menu::path(*shape, scale),
					Stroke::default()
						.with_color(color)
						.with_width(1.8)
						.with_line_cap(LineCap::Round)
						.with_line_join(LineJoin::Round),
				);
			}
		}
		vec![frame.into_geometry()]
	}
}

/// What can be done to a task, or to every picked one, in its row.
fn row_actions<'a>(
	state: &'a State,
	screen: Screen,
	task: &Event,
	picking: usize,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let ready = idle(state);
	let target = if picking > 0 {
		Target::Picked
	} else {
		Target::Task(task.id.clone())
	};
	let act = |action: bulk::Action| ready.then(|| msg(Action::Do(action, target.clone())));
	let mut line = row![].spacing(1).align_y(Center);
	if picking > 0 {
		line = line
			.push(
				container(
					text(picking.to_string())
						.size(metrics.label())
						.font(semibold()),
				)
				.padding(iced::Padding::ZERO.left(7).right(3)),
			)
			.push(icon_button(
				TaskIcon::Done,
				"task-done",
				"Finish",
				act(bulk::Action::Complete),
				plain,
			));
	}
	if screen != Screen::Today {
		line = line.push(icon_button(
			TaskIcon::Today,
			"task-today",
			"Move to today",
			act(bulk::Action::Edit(Edit::Day(crate::inbox::today()))),
			plain,
		));
	}
	line = line.push(day_menu(state, screen, task, target.clone(), metrics, {
		|open| {
			icon_button(
				TaskIcon::Day,
				"task-day",
				"Another day",
				ready.then_some(open),
				plain,
			)
		}
	}));
	if screen != Screen::Backlog {
		line = line.push(icon_button(
			TaskIcon::Backlog,
			"task-backlog",
			"Move to the backlog",
			act(bulk::Action::Edit(Edit::Backlog(BacklogSection::Someday))),
			plain,
		));
	}
	line = line.push(more_menu(state, task, target, picking, metrics));
	container(line)
		.padding(1)
		.style(|theme: &Theme| container::Style {
			border: iced::Border {
				radius: controls::RADIUS_CONTROL.into(),
				..controls::surface(theme).border
			},
			..controls::row_surface(theme)
		})
		.into()
}

/// The days a task can be moved to, under whatever `trigger` draws. The
/// trigger is given the message that opens the menu.
fn day_menu<'a>(
	state: &'a State,
	screen: Screen,
	task: &Event,
	target: Target,
	metrics: &Metrics,
	trigger: impl FnOnce(Message) -> Element<'a, Message>,
) -> Element<'a, Message> {
	let size = metrics.label();
	let key = Menu::Day(task.id.clone());
	let open = state.task_bulk.menu.as_ref() == Some(&key);
	let trigger = trigger(msg(Action::Menu((!open).then_some(key))));
	if !open {
		return menu(trigger, Space::new().into(), false, DAY_MENU);
	}
	let mut items = column![].spacing(2);
	for (label, day) in task_list::quick_days(crate::inbox::today()) {
		if label == "Today" && screen == Screen::Today {
			continue;
		}
		items = items.push(menu_item(
			if label == "Today" {
				TaskIcon::Today
			} else {
				TaskIcon::Day
			},
			label,
			Some(day.format("%a %-d").to_string()),
			msg(Action::Do(
				bulk::Action::Edit(Edit::Day(day)),
				target.clone(),
			)),
			false,
			size,
		));
	}
	items = items.push(menu_item(
		TaskIcon::Day,
		"Choose a day…",
		None,
		controls::open_picker("", false, false, move |day| {
			msg(Action::PickedDay(target.clone(), day))
		}),
		false,
		size,
	));
	// The month opens over the whole window, which a menu would cover.
	menu(trigger, items.into(), state.picker.is_none(), DAY_MENU)
}

/// What the other buttons don't already do.
fn more_menu<'a>(
	state: &'a State,
	task: &Event,
	target: Target,
	picking: usize,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let key = Menu::More(task.id.clone());
	let open = state.task_bulk.menu.as_ref() == Some(&key);
	let edit = if picking > 1 {
		msg(Action::EditForm(true))
	} else {
		msg(Action::Open(task.id.clone()))
	};
	let items = column![
		menu_item(TaskIcon::Edit, "Edit details", None, edit, false, size),
		menu_item(
			TaskIcon::Ignore,
			"Ignore",
			None,
			msg(Action::Do(bulk::Action::Ignore, target.clone())),
			false,
			size,
		),
		menu_item(
			TaskIcon::Delete,
			"Delete",
			None,
			msg(Action::Do(bulk::Action::Delete, target)),
			true,
			size,
		),
	]
	.spacing(2);
	let trigger = icon_button(
		TaskIcon::More,
		"task-more",
		"More",
		idle(state).then(|| msg(Action::Menu((!open).then_some(key)))),
		plain,
	);
	menu(trigger, items.into(), open, MORE_MENU)
}

/// The tasks finished today, folded away until asked for.
fn finished<'a>(
	state: &'a State,
	screen: Screen,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	let tasks = task_bulk::finished(state);
	if tasks.is_empty() || screen == Screen::Triaged {
		return None;
	}
	let size = metrics.label();
	let open = state.task_bulk.finished_open;
	let heading = button(
		row![
			icon(
				if open {
					TaskIcon::Unfolded
				} else {
					TaskIcon::Folded
				},
				size,
				secondary
			),
			text("Finished today").size(size).font(semibold()),
			text(tasks.len().to_string())
				.size(size - 1.0)
				.style(text::secondary),
		]
		.spacing(6)
		.align_y(Center),
	)
	.padding([2, 4])
	.style(controls::bare)
	.on_press(msg(Action::Finished(!open)));
	let mut body = column![heading].spacing(5).width(Fill);
	if open {
		body = body.push(rows(tasks.into_iter().map(|task| {
			let press = Message::Event(EventMessage::EventOpened(task.id.clone()));
			controls::unconfirmed(
				face(state, screen, task, metrics, false, false, Some(press)),
				&task.details,
				false,
			)
		})));
	}
	Some(body.into())
}

/// The form that edits every picked task, or else what was just done.
fn foot<'a>(state: &'a State, screen: Screen, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let size = metrics.label();
	let workspace = &state.task_bulk;
	let picked = workspace.selection(screen).map_or(0, |selection| {
		selection.count(&task_bulk::shown(state, screen))
	});
	if let Some(form) = workspace.form.as_ref().filter(|_| picked > 0) {
		return Some(
			container(super::task_bulk::edit_form(
				state,
				form,
				picked,
				idle(state),
				metrics,
			))
			.padding(metrics.padding)
			.width(Fill)
			.style(controls::surface)
			.into(),
		);
	}
	let notice = workspace.notice.as_ref()?;
	let mut line = row![
		text(&notice.text)
			.size(size)
			.wrapping(text::Wrapping::WordOrGlyph)
			.width(Fill)
	]
	.spacing(4)
	.align_y(Center);
	if notice.undo.is_some() {
		line = line.push(
			button(text("Undo").size(size).font(semibold()))
				.padding([4, 9])
				.style(controls::subtle_primary)
				.on_press_maybe(idle(state).then(|| msg(Action::Undo))),
		);
	}
	line = line.push(icon_button(
		TaskIcon::Close,
		"task-notice-close",
		"Dismiss",
		Some(msg(Action::Dismiss(None))),
		secondary,
	));
	Some(
		container(line)
			.padding(iced::Padding::from([5, 6]).left(11))
			.width(Fill)
			.style(controls::surface)
			.into(),
	)
}

// --------------------------------------------------------------------- cards

/// The list a card at a time: the one on top, the edges of those under it,
/// and any that is on its way off.
fn cards<'a>(state: &'a State, screen: Screen, metrics: &Metrics) -> Element<'a, Message> {
	let deck = task_bulk::deck(state, screen);
	let left = deck.len();
	let pile: Element<'a, Message> = match deck.first() {
		Some(task) => column![
			card(state, screen, task, left, idle(state), metrics),
			edges(left),
			container(
				text(format!("{left} left"))
					.size(metrics.label())
					.style(text::secondary)
			)
			.padding(iced::Padding::ZERO.top(6))
			.center_x(Fill),
		]
		.into(),
		None => empty(
			state,
			screen,
			task_bulk::kind(screen),
			&Finder::default(),
			metrics,
		),
	};
	let mut layers = vec![pile];
	if let Some(leaving) = &state.task_bulk.leaving {
		layers.push(super::swipe::swipe(
			// It looks as it did when it was sent off, and takes no clicks.
			card(state, screen, &leaving.task, left + 1, true, metrics),
			leaving.since,
			leaving.right,
			msg(Action::Landed),
		));
	}
	iced::widget::stack(layers).width(Fill).into()
}

/// The edges of the cards under the top one, as many as there are, up to two.
fn edges<'a>(left: usize) -> Element<'a, Message> {
	let mut edges = column![].width(Fill);
	for depth in 1..=left.saturating_sub(1).min(2) {
		let inset = 9.0 * depth as f32;
		edges =
			edges.push(
				container(container(Space::new().height(6)).width(Fill).style(
					move |theme: &Theme| {
						let surface = controls::card_surface(theme);
						let radius = iced::border::Radius {
							bottom_left: controls::RADIUS_CARD,
							bottom_right: controls::RADIUS_CARD,
							..Default::default()
						};
						let palette = theme.extended_palette();
						container::Style {
							background: Some(
								if depth == 1 {
									palette.background.weaker.color
								} else {
									palette.background.weak.color
								}
								.into(),
							),
							border: iced::Border {
								radius,
								..surface.border
							},
							shadow: surface.shadow,
							..Default::default()
						}
					},
				))
				.padding([0.0, inset])
				.width(Fill),
			);
	}
	edges.into()
}

/// A project as a card offers it: any of them, or none.
fn chosen_project(state: &State, task: &Event) -> (Vec<ProjectChoice>, Option<ProjectChoice>) {
	let choices = project_choices(state);
	let project = tb::metadata(task).projects.first().copied();
	let chosen = choices.iter().find(|choice| choice.id == project).cloned();
	(choices, chosen)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EstimateChoice(u32);

impl std::fmt::Display for EstimateChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		if self.0 == 0 {
			f.write_str("No estimate")
		} else {
			f.write_str(&duration(self.0))
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CardPriority(Option<Priority>);

impl std::fmt::Display for CardPriority {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.0.map_or("No priority", Priority::label))
	}
}

/// The heading of a card: the task's title, and when it was due.
fn card_heading<'a>(
	state: &'a State,
	screen: Screen,
	task: &Event,
	metrics: &Metrics,
) -> iced::widget::Column<'a, Message> {
	let size = metrics.label();
	let mut body = column![
		text(task.title.clone())
			.size(size + 6.0)
			.font(controls::pending_font(
				iced::Font {
					weight: iced::font::Weight::Bold,
					..iced::Font::DEFAULT
				},
				task.details.unconfirmed(),
			))
			.wrapping(text::Wrapping::WordOrGlyph)
			.width(Fill)
	]
	.spacing(metrics.spacing)
	.width(Fill);
	let meta = RowMeta::of(
		task,
		&state.config.calendar,
		state.config.appearance.time_format,
		crate::clock::now(),
		None,
	);
	if meta.day.is_some() || meta.deadline.is_some() || !meta.labels.is_empty() {
		// The rest is set on the card itself.
		let mut when = task.clone();
		if let Some(data) = &mut when.details.task_data {
			data.metadata.minutes = 0;
			data.metadata.projects.clear();
		}
		body = body.push(meta_line(state, screen, &when, size));
	}
	let prose = crate::calendar::task_metadata::prose(&task.details.description).trim();
	if !prose.is_empty() {
		let mut short: String = prose.chars().take(240).collect();
		if short.len() < prose.len() {
			short.push('…');
		}
		body = body.push(
			text(short)
				.size(size)
				.style(text::secondary)
				.wrapping(text::Wrapping::WordOrGlyph),
		);
	}
	body
}

fn card<'a>(
	state: &'a State,
	screen: Screen,
	task: &'a Event,
	left: usize,
	ready: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let metadata = tb::metadata(task);
	let target = Target::Task(task.id.clone());
	let edit = {
		let target = target.clone();
		move |edit| msg(Action::Do(bulk::Action::Edit(edit), target.clone()))
	};
	let mut estimates: Vec<EstimateChoice> = std::iter::once(0)
		.chain(task_list::ESTIMATES)
		.chain(std::iter::once(metadata.minutes))
		.map(EstimateChoice)
		.collect();
	estimates.sort_by_key(|choice| choice.0);
	estimates.dedup();
	let (projects, project) = chosen_project(state, task);
	let priorities: Vec<CardPriority> = std::iter::once(None)
		.chain(Priority::ALL.into_iter().map(Some))
		.map(CardPriority)
		.collect();
	let chips = row![
		controls::pick_list(estimates, Some(EstimateChoice(metadata.minutes)), {
			let edit = edit.clone();
			move |choice: EstimateChoice| edit(Edit::Estimate(choice.0))
		})
		.text_size(size)
		.padding([4, 9]),
		controls::pick_list(projects, project, {
			let edit = edit.clone();
			move |choice: ProjectChoice| edit(Edit::Project(choice.id))
		})
		.text_size(size)
		.padding([4, 9]),
		controls::pick_list(priorities, Some(CardPriority(metadata.priority)), {
			let edit = edit.clone();
			move |choice: CardPriority| edit(Edit::Priority(choice.0))
		})
		.text_size(size)
		.padding([4, 9]),
	]
	.spacing(6)
	.wrap();

	let mut body = card_heading(state, screen, task, metrics).push(chips);
	let inbox = screen == Screen::Inbox;
	if inbox {
		let missing = tb::triage_error(state, &task.id);
		let triage = card_button(
			TaskIcon::Done,
			"Triage",
			Some("R"),
			size,
			(ready && missing.is_none()).then(|| edit(Edit::Triaged)),
			true,
		);
		body = body.push(triage);
		if let Some(missing) = missing {
			body = body.push(text(missing).size(size - 1.0).style(text::secondary));
		}
	}
	let act = |action: bulk::Action| ready.then(|| msg(Action::Do(action, target.clone())));
	let today = crate::inbox::today();
	let done = card_button(
		TaskIcon::Done,
		"Done",
		Some("D"),
		size,
		act(bulk::Action::Complete),
		!inbox,
	);
	let on_today = card_button(
		TaskIcon::Today,
		"Today",
		Some("T"),
		size,
		act(bulk::Action::Edit(Edit::Day(today))),
		false,
	);
	let tomorrow = card_button(
		TaskIcon::Day,
		"Tomorrow",
		Some("M"),
		size,
		act(bulk::Action::Edit(Edit::Day(
			today + chrono::Duration::days(1),
		))),
		false,
	);
	let another = day_menu(state, screen, task, target.clone(), metrics, |open| {
		card_button(
			TaskIcon::Day,
			"Another day…",
			None,
			size,
			ready.then_some(open),
			false,
		)
	});
	let backlog = card_button(
		TaskIcon::Backlog,
		"Backlog",
		Some("B"),
		size,
		act(bulk::Action::Edit(Edit::Backlog(BacklogSection::Someday))),
		false,
	);
	let ignore = card_button(
		TaskIcon::Ignore,
		"Ignore",
		None,
		size,
		act(bulk::Action::Ignore),
		false,
	);
	let buttons = [done, on_today, tomorrow, another, backlog, ignore];
	// Two by two, or one under another where they would be cramped.
	if metrics.size.width < 260.0 {
		body = body.push(column(buttons).spacing(6));
	} else {
		let mut grid = column![].spacing(6);
		let mut buttons = buttons.into_iter();
		while let (Some(left), Some(right)) = (buttons.next(), buttons.next()) {
			grid = grid.push(row![left, right].spacing(6));
		}
		body = body.push(grid);
	}
	let quiet = |label: &'static str, message: Option<Message>| {
		button(text(label).size(size))
			.padding([4, 7])
			.style(controls::ghost)
			.on_press_maybe(message)
	};
	body = body.push(
		row![
			quiet(
				"Edit details",
				Some(Message::Event(EventMessage::EventOpened(task.id.clone())))
			),
			quiet(
				"Delete",
				act(bulk::Action::Delete).filter(|_| bulk::selectable(task))
			),
			quiet("Skip for now", (left > 1).then(|| msg(Action::Skip))),
		]
		.spacing(4)
		.wrap(),
	);
	let card = container(body)
		.padding(metrics.padding + 4.0)
		.width(Fill)
		.style(controls::card_surface);
	controls::unconfirmed(card, &task.details, false)
}

/// A wide button on a card, with the key that does the same.
fn card_button<'a>(
	mark: TaskIcon,
	label: &'static str,
	key: Option<&'static str>,
	size: f32,
	message: Option<Message>,
	filled: bool,
) -> Element<'a, Message> {
	let mut line = row![
		icon(mark, size + 2.0, if filled { on_primary } else { plain }),
		text(label)
			.size(size)
			.wrapping(text::Wrapping::None)
			.width(Fill),
	]
	.spacing(7)
	.align_y(Center);
	if let Some(key) = key {
		line = line.push(
			text(key)
				.size(size - 2.0)
				.style(move |theme: &Theme| text::Style {
					color: Some(if filled {
						theme.extended_palette().primary.base.text
					} else {
						theme.extended_palette().secondary.base.color
					}),
				}),
		);
	}
	button(line)
		.padding([7, 10])
		.width(Fill)
		.style(if filled {
			controls::primary
		} else {
			controls::secondary
		})
		.on_press_maybe(message)
		.into()
}

// --------------------------------------------------------------------- parts

fn semibold() -> iced::Font {
	iced::Font {
		weight: iced::font::Weight::Semibold,
		..iced::Font::DEFAULT
	}
}

fn chip<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
	container(content)
		.padding([1, 8])
		.style(controls::tag)
		.into()
}

/// A project's dot and name.
fn project<'a>(state: &'a State, id: u64, size: f32) -> Option<Element<'a, Message>> {
	let project = state.config.projects.get(id)?;
	Some(
		row![
			super::calendar::color_circle(
				project
					.color()
					.unwrap_or(Color::from_rgb8(0x9a, 0x9a, 0x9e)),
			),
			text(&project.name).size(size).style(text::secondary),
		]
		.spacing(4)
		.align_y(Center)
		.into(),
	)
}

fn plain(theme: &Theme) -> Color {
	theme.extended_palette().background.base.text
}

fn secondary(theme: &Theme) -> Color {
	theme.extended_palette().secondary.base.color
}

fn danger(theme: &Theme) -> Color {
	theme.extended_palette().danger.base.color
}

fn on_primary(theme: &Theme) -> Color {
	theme.extended_palette().primary.base.text
}

fn icon<'a>(icon: TaskIcon, size: f32, color: fn(&Theme) -> Color) -> Element<'a, Message> {
	iced::widget::canvas(Picture { icon, color })
		.width(size)
		.height(size)
		.into()
}

/// A line icon, drawn like those of the tabs.
struct Picture {
	icon: TaskIcon,
	color: fn(&Theme) -> Color,
}

impl canvas::Program<Message> for Picture {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let width = if self.icon == TaskIcon::More {
			2.6
		} else {
			2.0
		};
		let stroke = Stroke::default()
			.with_color((self.color)(theme))
			.with_width((width * scale).max(1.3))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		for shape in self.icon.picture() {
			frame.stroke(&super::more_menu::path(*shape, scale), stroke);
		}
		vec![frame.into_geometry()]
	}
}

/// A square button that is only an icon, named when pointed at.
fn icon_button<'a>(
	mark: TaskIcon,
	id: &'static str,
	label: &'static str,
	message: Option<Message>,
	color: fn(&Theme) -> Color,
) -> Element<'a, Message> {
	let face = container(icon(mark, 15.0, color))
		.center_x(Fill)
		.center_y(Fill);
	tooltip(
		container(
			button(face)
				.width(Length::Fixed(ICON_BUTTON))
				.height(Length::Fixed(ICON_BUTTON))
				.padding(0)
				.style(controls::ghost)
				.on_press_maybe(message),
		)
		.id(iced::widget::Id::new(id)),
		container(text(label).size(12))
			.padding([2, 6])
			.style(controls::surface),
		tooltip::Position::Bottom,
	)
	.into()
}

fn menu_item<'a>(
	mark: TaskIcon,
	label: &'static str,
	note: Option<String>,
	message: Message,
	removes: bool,
	size: f32,
) -> Element<'a, Message> {
	let mut line = row![
		icon(mark, size + 2.0, if removes { danger } else { plain }),
		text(label).size(size).width(Fill),
	]
	.spacing(8)
	.align_y(Center);
	if let Some(note) = note {
		line = line.push(text(note).size(size - 1.0).style(text::secondary));
	}
	button(line)
		.padding([5, 9])
		.width(Fill)
		.style(move |theme: &Theme, status| {
			let bare = controls::bare(theme, status);
			if removes {
				button::Style {
					text_color: theme.extended_palette().danger.strong.color,
					..bare
				}
			} else {
				bare
			}
		})
		.on_press(message)
		.into()
}

fn menu<'a>(
	trigger: Element<'a, Message>,
	items: Element<'a, Message>,
	open: bool,
	width: f32,
) -> Element<'a, Message> {
	super::anchored_menu::anchored_dropdown(
		trigger,
		iced::widget::opaque(
			container(items)
				.padding(4)
				.width(Fill)
				.style(controls::surface),
		),
		open,
		msg(Action::Menu(None)),
		width,
	)
}

/// Scrolls the list just enough to show the whole row of the task `id`.
pub fn reveal_task(id: &str) -> iced::Task<Message> {
	use iced::advanced::widget::operation::{Operation, Outcome, scrollable};
	use iced::{Vector, widget::Id};

	struct Reveal {
		row: Id,
		scroller: Id,
		pane: Option<(Rectangle, Vector)>,
		bounds: Option<Rectangle>,
	}

	impl Operation<Message> for Reveal {
		fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
			operate(self);
		}

		fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
			if id == Some(&self.row) {
				self.bounds = Some(bounds);
			}
		}

		fn scrollable(
			&mut self,
			id: Option<&Id>,
			bounds: Rectangle,
			_content: Rectangle,
			translation: Vector,
			_state: &mut dyn scrollable::Scrollable,
		) {
			if id == Some(&self.scroller) {
				self.pane = Some((bounds, translation));
			}
		}

		fn finish(&self) -> Outcome<Message> {
			let (Some((pane, translation)), Some(row)) = (self.pane, self.bounds) else {
				return Outcome::None;
			};
			let top = row.y - translation.y;
			let (above, below) = (pane.y - top, top + row.height - pane.y - pane.height);
			let y = if above > 0.0 {
				translation.y - above - 8.0
			} else if below > 0.0 {
				translation.y + below + 8.0
			} else {
				return Outcome::None;
			};
			Outcome::Chain(Box::new(scrollable::scroll_to(
				self.scroller.clone(),
				scrollable::AbsoluteOffset {
					x: None,
					y: Some(y.max(0.0)),
				},
			)))
		}
	}

	iced::advanced::widget::operate(Reveal {
		row: row_id(id),
		scroller: Id::new(SCROLLER),
		pane: None,
		bounds: None,
	})
}

#[cfg(test)]
mod tests {
	use super::super::task_bulk::tests::{click, dispatch, listing, simulator};
	use super::*;
	use crate::calendar;
	use iced::keyboard::{self, Modifiers};
	use iced::widget::Id;
	use iced_test::selector::Candidate;

	type Ui<'a> = iced_test::Simulator<'a, Message>;

	fn inbox() -> State {
		listing(
			Screen::Inbox,
			"tasks:inbox",
			&["File the receipt", "Call the plumber", "Renew the passport"],
		)
	}

	fn row_of(ui: &mut Ui<'_>, id: &str) -> Rectangle {
		ui.find(row_id(id)).unwrap().bounds()
	}

	/// Where the button `id` is in the row of the task `task`.
	fn action_in(ui: &mut Ui<'_>, task: &str, id: &'static str) -> Option<Rectangle> {
		let row = row_of(ui, task);
		let wanted = Id::new(id);
		ui.find(move |candidate: Candidate<'_>| match candidate {
			Candidate::Container {
				id: Some(id),
				bounds,
				..
			} if *id == wanted && row.contains(bounds.center()) => Some(bounds),
			_ => None,
		})
		.ok()
	}

	/// Clicks at `at` with `held` down, and dispatches what that sent.
	fn click_at(state: &mut State, held: Modifiers, at: impl FnOnce(&mut Ui<'_>) -> Point) {
		let mut ui = simulator(state);
		let at = at(&mut ui);
		ui.simulate([iced::Event::Keyboard(keyboard::Event::ModifiersChanged(
			held,
		))]);
		ui.point_at(at);
		ui.simulate(iced_test::simulator::click());
		let messages: Vec<Message> = ui.into_messages().collect();
		dispatch(state, messages);
	}

	fn click_row(state: &mut State, task: &str, held: Modifiers) {
		click_at(state, held, |ui| {
			let row = row_of(ui, task);
			Point::new(row.x + 60.0, row.center_y())
		});
	}

	fn click_action(state: &mut State, task: &str, action: &'static str) {
		click_at(state, Modifiers::empty(), |ui| {
			action_in(ui, task, action)
				.unwrap_or_else(|| panic!("no {action} on {task}"))
				.center()
		});
	}

	fn with_estimate(state: &mut State, id: &str, minutes: u32) {
		state.calendar.event_mut(id).unwrap().details.task_data = Some(crate::task_db::TaskData {
			id: 7,
			metadata: tb::Metadata {
				minutes,
				..Default::default()
			},
		});
	}

	#[test]
	fn the_lists_menu_is_right_of_the_field_and_offers_cards_only_where_there_are_any() {
		for (screen, list, has_cards) in [
			(Screen::Overdue, "tasks:inbox", true),
			(Screen::Inbox, "tasks:inbox", true),
			(Screen::Today, "tasks:inbox", false),
			(Screen::Backlog, "tasks:backlog", false),
		] {
			let mut state = listing(screen, list, &["File the receipt"]);
			let at = {
				let mut ui = simulator(&state);
				let field = ui.find(Id::new(task_bulk::FIELD)).unwrap().bounds();
				let menu = ui.find(Id::new("task-list-view")).unwrap().bounds();
				assert!(menu.x >= field.x + field.width, "{screen:?}");
				assert!(field.contains(Point::new(field.center_x(), menu.center_y())));
				menu.center()
			};
			click_at(&mut state, Modifiers::empty(), |_| at);
			let mut ui = simulator(&state);
			assert!(ui.find("Sort by").is_ok(), "{screen:?}");
			assert_eq!(ui.find("Show as cards").is_ok(), has_cards, "{screen:?}");
		}
	}

	#[test]
	fn a_task_only_on_this_device_is_listed_and_can_still_be_used() {
		let mut state = inbox();
		let id = crate::inbox::tasks(&state)[0].id.clone();
		state.calendar.event_mut(&id).unwrap().details.unsynced = true;
		let task = crate::inbox::tasks(&state)[0];
		assert_eq!(task.id, id, "it stays in the list");
		assert!(bulk::selectable(task));
		// The outline drawn over it lets the pointer through, on it and its icons.
		click_row(&mut state, &id, Modifiers::default());
		assert_eq!(state.calendar.open_event.as_deref(), Some(id.as_str()));
		click_row(&mut state, &id, Modifiers::CTRL);
		assert!(state.task_bulk.picked(Screen::Inbox, &id));

		state.calendar.event_mut(&id).unwrap().details.unsynced = false;
		state.calendar.event_mut(&id).unwrap().details.sending = true;
		state.calendar.open_event = None;
		click_row(&mut state, &id, Modifiers::default());
		assert_eq!(state.calendar.open_event, None, "one being sent is locked");
	}

	#[test]
	fn a_lists_order_is_its_own() {
		let mut state = inbox();
		dispatch(&mut state, vec![msg(Action::Menu(Some(Menu::View)))]);
		click(&mut state, &InboxSort::Priority.to_string());
		let settings = &state.config.calendar;
		assert_eq!(settings.task_sort(TaskListKind::Inbox), InboxSort::Priority);
		assert_ne!(settings.task_sort(TaskListKind::Today), InboxSort::Priority);
	}

	#[test]
	fn a_plain_click_opens_a_task_and_ctrl_or_shift_picks_it() {
		let mut state = inbox();
		let order: Vec<String> = task_bulk::shown(&state, Screen::Inbox)
			.iter()
			.map(|task| task.id.clone())
			.collect();
		click_row(&mut state, &order[0], Modifiers::CTRL);
		assert!(state.task_bulk.picked(Screen::Inbox, &order[0]));
		assert!(state.calendar.open_event.is_none());
		click_row(&mut state, &order[2], Modifiers::SHIFT);
		for id in ["task:0", "task:1", "task:2"] {
			assert!(state.task_bulk.picked(Screen::Inbox, id), "{id}");
		}
		click_row(&mut state, "task:1", Modifiers::CTRL);
		assert!(!state.task_bulk.picked(Screen::Inbox, "task:1"));

		let mut ui = simulator(&state);
		ui.click("Call the plumber").unwrap();
		assert!(ui.into_messages().any(
			|message| matches!(message, Message::TaskBulk(Action::Open(id)) if id == "task:1")
		));
	}

	#[test]
	fn the_icons_on_a_picked_task_are_for_all_of_them() {
		let mut state = inbox();
		click_row(&mut state, "task:0", Modifiers::CTRL);
		click_row(&mut state, "task:2", Modifiers::CTRL);
		{
			let mut ui = simulator(&state);
			// The count is beside them, and a task not picked offers nothing
			// meanwhile.
			let row = row_of(&mut ui, "task:2");
			let count = ui.find(move |candidate: Candidate<'_>| match candidate {
				Candidate::Text {
					content, bounds, ..
				} if content == "2" && row.contains(bounds.center()) => Some(bounds),
				_ => None,
			});
			assert!(count.is_ok());
			assert!(action_in(&mut ui, "task:2", "task-done").is_some());
			assert!(action_in(&mut ui, "task:1", "task-today").is_none());
		}
		click_action(&mut state, "task:2", "task-today");
		assert_eq!(state.task_bulk.running, ["task:0", "task:2"]);
	}

	#[test]
	fn a_lists_icons_leave_out_the_place_its_tasks_are_already() {
		let today = crate::inbox::today();
		for (screen, list, missing) in [
			(Screen::Inbox, "tasks:inbox", None),
			(Screen::Today, "tasks:inbox", Some("task-today")),
			(Screen::Backlog, "tasks:backlog", Some("task-backlog")),
		] {
			let mut state = listing(screen, list, &["File the receipt"]);
			if screen == Screen::Today {
				let task = &mut state.calendar.events[0];
				task.start = calendar::at_clock(today, 0, 0);
				task.end = task.start + chrono::Duration::days(1);
			}
			let mut ui = simulator(&state);
			for action in ["task-today", "task-day", "task-backlog", "task-more"] {
				assert_eq!(
					action_in(&mut ui, "task:0", action).is_some(),
					missing != Some(action),
					"{action} on {screen:?}"
				);
			}
		}
	}

	#[test]
	fn the_more_menu_holds_only_what_no_other_button_does() {
		let mut state = inbox();
		click_action(&mut state, "task:1", "task-more");
		assert_eq!(state.task_bulk.menu, Some(Menu::More("task:1".into())));
		{
			let mut ui = simulator(&state);
			for label in ["Edit details", "Ignore", "Delete"] {
				assert!(ui.find(label).is_ok(), "{label}");
			}
			for label in ["Done", "Move to today", "Tomorrow", "Backlog…"] {
				assert!(ui.find(label).is_err(), "{label}");
			}
		}
		click(&mut state, "Ignore");
		assert!(state.task_bulk.menu.is_none());
		assert_eq!(state.task_bulk.running, ["task:1"]);
	}

	#[test]
	fn another_day_moves_a_task_to_it() {
		let mut state = inbox();
		click_action(&mut state, "task:0", "task-day");
		let mut ui = simulator(&state);
		assert!(ui.find("Next Monday").is_ok());
		assert!(ui.find("Choose a day…").is_ok());
		ui.click("Tomorrow").unwrap();
		let tomorrow = crate::inbox::today() + chrono::Duration::days(1);
		assert!(ui.into_messages().any(|message| matches!(message,
			Message::TaskBulk(Action::Do(bulk::Action::Edit(Edit::Day(day)), Target::Task(id)))
				if day == tomorrow && id == "task:0"
		)));
	}

	#[test]
	fn unfinished_tasks_are_under_their_age_and_move_to_today_together() {
		let mut state = listing(
			Screen::Overdue,
			"tasks:inbox",
			&["File the receipt", "Call the plumber", "Renew the passport"],
		);
		for (index, days) in [(0, 1), (1, 1), (2, 40)] {
			let day = crate::inbox::today() - chrono::Duration::days(days);
			let task = &mut state.calendar.events[index];
			task.start = calendar::at_clock(day, 0, 0);
			task.end = task.start + chrono::Duration::days(1);
		}
		let mut ui = simulator(&state);
		let older = ui.find("Older").unwrap().bounds();
		assert!(ui.find("Yesterday").unwrap().bounds().y < older.y);
		// The first is the one of yesterday.
		ui.click("Move all to today").unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		dispatch(&mut state, messages);
		let mut running = state.task_bulk.running.clone();
		running.sort();
		assert_eq!(running, ["task:0", "task:1"]);
	}

	#[test]
	fn the_field_says_what_it_found_or_where_a_new_task_would_go() {
		let mut state = inbox();
		dispatch(
			&mut state,
			vec![task_bulk::typed(Screen::Inbox, "plumber".into())],
		);
		{
			let mut ui = simulator(&state);
			assert!(ui.find("1 found").is_ok());
			assert!(ui.find("Add new").is_ok());
			assert!(ui.find("File the receipt").is_err());
		}
		dispatch(
			&mut state,
			vec![task_bulk::typed(Screen::Inbox, "Buy stamps ~30m".into())],
		);
		{
			let mut ui = simulator(&state);
			assert!(ui.find("Goes to Inbox").is_ok());
			assert!(ui.find("30m").is_ok());
		}
		click(&mut state, "Add");
		assert!(state.task_bulk.adding);
	}

	#[test]
	fn the_pile_has_an_edge_for_each_card_under_the_top_one_up_to_two() {
		let height = |left| {
			let mut ui: Ui<'_> = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				iced::Size::new(300.0, 100.0),
				container(edges(left)).id(Id::new("edges")),
			);
			ui.find(Id::new("edges")).unwrap().bounds().height
		};
		assert_eq!(height(1), 0.0);
		assert_eq!(height(2), 6.0);
		assert_eq!(height(3), 12.0);
		assert_eq!(height(9), 12.0);
	}

	#[test]
	fn an_inbox_card_ends_in_triage_once_its_details_are_filled_in() {
		let mut state = inbox();
		dispatch(&mut state, vec![msg(Action::Cards(true))]);
		let top = task_bulk::deck(&state, Screen::Inbox)[0].id.clone();
		{
			let mut ui = simulator(&state);
			assert!(ui.find("3 left").is_ok());
			assert!(ui.find("Skip for now").is_ok());
			// One card at a time.
			let shown = ["File the receipt", "Call the plumber", "Renew the passport"]
				.into_iter()
				.filter(|title| ui.find(*title).is_ok())
				.count();
			assert_eq!(shown, 1);
			ui.click("Triage").unwrap();
			assert_eq!(ui.into_messages().count(), 0);
		}
		with_estimate(&mut state, &top, 30);
		if let Some(missing) = tb::triage_error(&state, &top) {
			// Whatever else the settings require is said on the card.
			assert!(simulator(&state).find(missing.as_str()).is_ok());
		}
		state.screen = Screen::Overdue;
		for task in &mut state.calendar.events {
			let day = crate::inbox::today() - chrono::Duration::days(1);
			task.start = calendar::at_clock(day, 0, 0);
			task.end = task.start + chrono::Duration::days(1);
		}
		dispatch(&mut state, vec![msg(Action::Cards(true))]);
		assert!(simulator(&state).find("Triage").is_err());
	}

	#[test]
	fn the_bar_at_the_foot_offers_undo() {
		let mut state = inbox();
		let mut event = state.calendar.events[0].clone();
		event.id = "task:new".into();
		event.title = "Buy stamps".into();
		dispatch(
			&mut state,
			vec![msg(Action::Added(Screen::Inbox, Ok(event)))],
		);
		click(&mut state, "Undo");
		assert!(state.task_bulk.notice.is_none());
		assert_eq!(state.task_bulk.running, ["task:new"]);
	}

	#[test]
	fn finished_tasks_are_folded_away_at_the_end() {
		let mut state = inbox();
		let task = &mut state.calendar.events[0];
		let day = crate::inbox::today();
		task.start = calendar::at_clock(day, 0, 0);
		task.end = task.start + chrono::Duration::days(1);
		task.completed = true;
		state
			.task_bulk
			.finished
			.insert(tb::task_key(&state.calendar.events[0]));
		assert!(simulator(&state).find("File the receipt").is_err());
		click(&mut state, "Finished today");
		let mut ui = simulator(&state);
		let finished = ui.find("File the receipt").unwrap().bounds();
		assert!(finished.y > ui.find("Call the plumber").unwrap().bounds().y);
	}

	#[test]
	fn everything_stays_inside_a_very_narrow_window() {
		let mut state = inbox();
		state.calendar.events[0].title = "File the receipt for the conference travel".into();
		for cards in [false, true] {
			dispatch(&mut state, vec![msg(Action::Cards(cards))]);
			let mut ui: Ui<'_> = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				iced::Size::new(180.0, 900.0),
				crate::ui::view(&state),
			);
			let labels: &[&str] = if cards {
				&["Triage", "Done", "Another day…", "Skip for now"]
			} else {
				&["Call the plumber", "No details yet"]
			};
			for label in labels {
				let bounds = ui.find(*label).unwrap().bounds();
				assert!(
					bounds.x >= 0.0 && bounds.x + bounds.width <= 180.0,
					"{label}: {bounds:?}"
				);
			}
		}
	}
}

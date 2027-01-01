//! An area's panel: its vision, and the goals, objectives, projects and habits in it.

use super::*;
use iced::widget::column;

/// The page of the area in `open`, under [`area_bar`].
pub(super) fn area_page<'a>(
	state: &'a State,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let Selection::Area(id) = open.selection else {
		return Space::new().into();
	};
	let Some(area) = state.config.projects.area(id) else {
		return Space::new().into();
	};
	let size = metrics.label();
	let editable = area.id != OTHER_AREA;
	// The goal, objective or project open in the panel beside, marked in the lists.
	let picked = state
		.life_beside_open()
		.then(|| state.life.beside.as_ref().map(|beside| beside.selection))
		.flatten();

	let mut page = column![panel_title(
		open,
		"Area",
		area_color(area),
		TitleEdit {
			name: &area.name,
			typed: &open.name,
			placeholder: "Life area name",
			on_input: editable.then(|| Box::new(|name| msg(Action::Rename(name))) as _),
			area: None,
		},
		editable.then(|| color_menu(open, metrics)),
		metrics,
	)]
	.spacing(metrics.spacing)
	.width(Fill);

	page = page.push(confirm_remove(
		open,
		"life area",
		"Its projects and habits move to Other, and its goals and objectives are removed.",
		metrics,
	));

	if !editable {
		page = page.push(label(area.summary.as_str(), metrics));
	} else {
		page = page.push(
			controls::text_editor(&open.summary)
				.id(iced::widget::Id::new(AREA_SUMMARY_ID))
				.placeholder("Briefly describe this part of your life")
				.on_action(|action| msg(Action::SummaryEdited(action)))
				.size(size)
				.padding(4)
				.style(controls::quiet_editor_style),
		);
		page = page.push(vision(area, open, metrics));

		// Goals, with the progress they are listed by.
		let filter = state.life.goal_filter;
		let filter_picker = dropdown(
			&Status::ALL,
			filter,
			Status::label,
			|status| msg(Action::GoalFilter(status)),
			size,
		);
		page = page.push(gap());
		page = page.push(
			panel_heading("Goals", None, metrics)
				.push(filter_picker)
				.push(add_toggle(
					"Add goal",
					Adding::Goal,
					open.adding_goal,
					metrics,
				))
				.spacing(8),
		);
		if open.adding_goal {
			page = page.push(add_box(
				Adding::Goal,
				"New goal",
				&open.new_goal,
				|name| msg(Action::NewGoal(name)),
				msg(Action::AddGoal),
				metrics,
			));
		}
		let goals: Vec<_> = area
			.goals
			.iter()
			.filter(|goal| goal.status == filter)
			.collect();
		for goal in goals.iter().copied() {
			page = page.push(goal_card(state, area, goal, open, picked, metrics));
		}
		if area.goals.is_empty() {
			page = page.push(label(
				"What do you want in this part of your life? Goals can be big and open-ended.",
				metrics,
			));
		} else if goals.is_empty() {
			page = page.push(label(
				format!("No {} goals.", filter.label().to_lowercase()),
				metrics,
			));
		}
	}

	if area.goals.is_empty() {
		page = page
			.push(gap())
			.push(project_list(state, area.id, None, open, metrics));
		page = page
			.push(gap())
			.push(habit_list(state, area.id, None, metrics));
	}

	page.into()
}

/// An area's vision: one line of how it starts until it is opened.
fn vision<'a>(area: &'a LifeArea, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let to = |caption: &'static str, mode: VisionMode| {
		button(text(caption).size(size - 1.0))
			.padding([2, 6])
			.on_press(msg(Action::VisionMode(mode)))
	};
	let title = || text("Vision").size(size).font(BOLD);
	let written = !area.vision.trim().is_empty();
	match open.vision_mode {
		VisionMode::Edit => column![
			row![
				title().width(Fill),
				to("Done", VisionMode::View).style(controls::secondary),
			]
			.align_y(Alignment::Center),
			controls::text_editor(&open.vision)
				.placeholder(
					"Picture this part of your life a few years from now. Markdown works: # headings, - bullets, **bold**",
				)
				.on_action(|action| msg(Action::VisionEdited(action)))
				.size(size + 1.0)
				.height(Length::Fixed((metrics.size.height * 0.3).max(140.0))),
		]
		.spacing(4)
		.into(),
		_ if !written => row![
			title(),
			label("Picture this part of your life in a few years.", metrics).width(Fill),
			to("Write", VisionMode::Edit).style(controls::secondary),
		]
		.spacing(8)
		.align_y(Alignment::Center)
		.into(),
		VisionMode::View => container(
			column![
				row![
					title().width(Fill),
					to("Edit", VisionMode::Edit).style(crate::ui::notes::on_note),
					to("Fold", VisionMode::Folded).style(crate::ui::notes::on_note),
				]
				.align_y(Alignment::Center),
				crate::ui::notes::rendered(&area.vision, size + 1.0),
			]
			.spacing(4),
		)
		.padding([5, 10])
		.width(Fill)
		.style(crate::ui::notes::note_surface(Pastel::default()))
		.into(),
		VisionMode::Folded => container(
			button(
				row![
					title(),
					container(
						text(first_words(&area.vision, 60))
							.size(size)
							.wrapping(text::Wrapping::None)
					)
					.width(Fill)
					.clip(true),
					text("Read").size(size - 1.0),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			)
			.padding([4, 10])
			.width(Fill)
			.on_press(msg(Action::VisionMode(VisionMode::View)))
			.style(crate::ui::notes::on_note),
		)
		.width(Fill)
		.style(crate::ui::notes::note_surface(Pastel::default()))
		.into(),
	}
}

/// How Markdown starts, without its marks: whole words of its first line of
/// text, up to `limit` characters.
fn first_words(markdown: &str, limit: usize) -> String {
	let line = markdown
		.lines()
		.map(|line| {
			line.trim_start_matches(|c: char| c.is_whitespace() || "#>-*+".contains(c))
				.replace(['*', '`'], "")
		})
		.find(|line| !line.trim().is_empty())
		.unwrap_or_default();
	let line = line.trim();
	if line.chars().count() <= limit {
		return line.to_owned();
	}
	let cut: String = line.chars().take(limit).collect();
	let words = cut
		.rsplit_once(' ')
		.map_or(cut.as_str(), |(words, _)| words);
	format!("{}…", words.trim_end_matches([',', '.', ';', ':']))
}

/// A goal on an area's page: its name and description over the objectives
/// that reach it. The habits and projects that carry out an objective hang
/// under it, and those with no objective follow, in line with the objectives.
/// Each opens in the panel beside.
fn goal_card<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: &'a crate::config::Goal,
	open: &'a Open,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let selection = Selection::Goal(goal.id);
	let adding = open.adding_objective_to == Some(goal.id);
	let objectives: Vec<_> = area.objectives_of(goal.id).collect();

	let mut words = column![
		text(&goal.name)
			.size(size + 2.0)
			.font(BOLD)
			.wrapping(text::Wrapping::WordOrGlyph)
	]
	.spacing(1)
	.width(Fill);
	if !goal.description.trim().is_empty() {
		words = words.push(label(goal.description.trim(), metrics));
	}
	let caption = if adding {
		"Cancel"
	} else if objectives.is_empty() {
		"+ Objective"
	} else {
		"+"
	};
	let add = button(text(caption).size(if caption == "+" { size + 4.0 } else { size }))
		.padding([3, 8])
		.on_press(msg(Action::ToggleAdd(Adding::ObjectiveOf(goal.id))))
		.style(controls::ghost);
	let head = container(
		row![
			button(words)
				.padding([6, 9])
				.width(Fill)
				.on_press(open_beside_msg(selection))
				.style(controls::bare),
			add,
		]
		.spacing(4)
		.align_y(Alignment::Center),
	)
	.padding(iced::Padding::ZERO.right(6))
	.style(card_head(true, picked == Some(selection)));

	let mut rows = column![head].width(Fill);
	for objective in objectives {
		rows = rows
			.push(hairline())
			.push(objective_line(state, objective, picked, metrics))
			.push(carriers(state, objective, picked, metrics));
	}
	if adding {
		rows = rows.push(hairline());
		rows = rows.push(
			container(new_objective(
				state,
				Adding::ObjectiveOf(goal.id),
				goal.id,
				open,
				metrics,
			))
			.padding([6, 9]),
		);
	}
	for line in loose_lines(state, area, goal.id, picked, metrics) {
		rows = rows.push(hairline()).push(line);
	}
	card(
		rows.push(hairline())
			.push(new_project_line(goal.id, open, metrics)),
	)
}

/// The width of what leads a row in a card: an objective's mark, a habit's
/// dot or a project's folder.
pub(super) const MARK: f32 = 16.0;

/// The space on either side of it.
const MARK_GAP: f32 = 9.0;

/// How far a nested row stops short of the card's edge.
const NESTED_INSET: f32 = 4.0;

/// The narrowest page with room for a habit's week beside its name.
const WEEK_MIN_WIDTH: f32 = 340.0;

/// A habit or project as a row in a card, led by `mark`. One that is `nested`
/// is set in as far as the name of the objective over it, and is shorter.
fn item_line<'a>(
	mark: Element<'a, Message>,
	name: String,
	trailing: Option<Element<'a, Message>>,
	on_press: Message,
	picked: bool,
	nested: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let line = button(
		row![
			container(mark).center_x(Length::Fixed(MARK)),
			text(name)
				.size(metrics.label())
				.wrapping(text::Wrapping::WordOrGlyph)
				.width(Fill),
		]
		.push(trailing)
		.spacing(MARK_GAP)
		.align_y(Alignment::Center),
	)
	.padding(if nested {
		iced::Padding::from([4.0, MARK_GAP]).right(MARK_GAP - NESTED_INSET)
	} else {
		iced::Padding::from([6.0, MARK_GAP])
	})
	.width(Fill)
	.on_press(on_press)
	.style(controls::bare);
	let line = container(line)
		.width(Fill)
		.style(move |theme: &Theme| container::Style {
			background: picked.then(|| picked_fill(theme).into()),
			border: Border {
				radius: if nested { controls::RADIUS_ROW } else { 0.0 }.into(),
				..Border::default()
			},
			..container::Style::default()
		});
	container(line)
		.padding(iced::Padding::ZERO.left(if nested { MARK + MARK_GAP } else { 0.0 }))
		.into()
}

fn habit_line<'a>(
	state: &'a State,
	habit: &'a crate::habits::Habit,
	nested: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let picked =
		state.life_habit_open() && state.life.beside_habit.as_deref() == Some(habit.id.as_str());
	let name = if habit.archived {
		format!("{} · Archived", habit.name)
	} else {
		habit.name.clone()
	};
	item_line(
		habit_dot(habit.color),
		name,
		(metrics.size.width >= WEEK_MIN_WIDTH).then(|| week_dots(state, habit)),
		msg(Action::OpenHabit(habit.id.clone())),
		picked,
		nested,
		metrics,
	)
}

fn project_line<'a>(
	project: &'a crate::config::Project,
	open: fn(Selection) -> Message,
	picked: Option<Selection>,
	nested: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let color = project.color().unwrap_or(NO_COLOR);
	let selection = Selection::Project(project.id);
	item_line(
		icon(ActionIcon::Folder, metrics.label() + 1.0, move |_| color),
		project.name.clone(),
		None,
		open(selection),
		picked == Some(selection),
		nested,
		metrics,
	)
}

/// The habits and projects that carry out an objective, hung from its mark by
/// a thin line. Nothing when there are none.
fn carriers<'a>(
	state: &'a State,
	objective: &'a Objective,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	let habits = objective
		.habits
		.iter()
		.filter_map(|habit| state.habits.library.habit(habit))
		.map(|habit| habit_line(state, habit, true, metrics));
	let projects = objective
		.projects
		.iter()
		.filter_map(|&project| state.config.projects.get(project))
		.map(|project| project_line(project, open_beside_msg, picked, true, metrics));
	let lines: Vec<_> = habits.chain(projects).collect();
	if lines.is_empty() {
		return None;
	}
	let guide =
		container(Space::new().width(1.0).height(Fill)).style(|theme: &Theme| container::Style {
			background: Some(controls::edge_color(theme).into()),
			..container::Style::default()
		});
	Some(
		stack![
			container(column(lines)).padding(iced::Padding::ZERO.right(NESTED_INSET).bottom(5)),
			container(guide).padding(
				iced::Padding::ZERO
					.left(MARK_GAP + (MARK - 1.0) / 2.0)
					.bottom(8)
			),
		]
		.into(),
	)
}

/// The habits and projects of a goal that no objective of its area is carried
/// out by.
fn loose_lines<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: u64,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let habits = habits_in(state, area.id, Some(goal))
		.into_iter()
		.filter(|habit| !area.has_habit(&habit.id))
		.map(|habit| habit_line(state, habit, false, metrics));
	let projects = projects_in(state, area.id, Some(goal))
		.into_iter()
		.filter(|project| !area.has_project(project.id))
		.map(|project| project_line(project, open_beside_msg, picked, false, metrics));
	habits.chain(projects).collect()
}

/// The last row of a goal's card, which adds a project to the goal.
fn new_project_line<'a>(goal: u64, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	if open.adding_project_to != Some(goal) {
		return button(
			row![
				container(text("+").size(size + 2.0).style(text::secondary))
					.center_x(Length::Fixed(MARK)),
				text("Project").size(size).style(text::secondary),
			]
			.spacing(MARK_GAP)
			.align_y(Alignment::Center),
		)
		.padding([4.0, MARK_GAP])
		.width(Fill)
		.on_press(msg(Action::ToggleAdd(Adding::ProjectOf(goal))))
		.style(controls::bare)
		.into();
	}
	let draft = open.new_projects.get(&goal);
	let cancel = button(text("Cancel").size(size))
		.on_press(msg(Action::ToggleAdd(Adding::ProjectOf(goal))))
		.style(controls::ghost);
	let mut field = column![
		row![
			container(add_box(
				Adding::ProjectOf(goal),
				"New project, e.g. School/Physics",
				draft.map_or("", |draft| draft.name.as_str()),
				move |name| msg(Action::NewProject(goal, name)),
				msg(Action::AddProject(goal)),
				metrics,
			))
			.width(Fill),
			cancel,
		]
		.spacing(4)
		.align_y(Alignment::Center)
	]
	.spacing(4);
	if let Some(error) = draft.and_then(|draft| draft.error.as_deref()) {
		field = field.push(text(error).size(size).style(text::danger));
	}
	container(field).padding([6.0, MARK_GAP]).into()
}

/// An objective in its goal's card, on one line.
fn objective_line<'a>(
	state: &'a State,
	objective: &'a Objective,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::life::today();
	let progress = objective.progress(state);
	let pace = objective.pace(today, state);
	let selection = Selection::Objective(objective.id);
	let picked = picked == Some(selection);

	let mut details = Vec::new();
	if objective.status.is_open() {
		details.extend(progress.map(percent));
		if pace == Pace::Behind {
			details.push(pace.label().to_owned());
		}
		details.push(match objective.due {
			Some(due) => {
				let due_in = due_label(due, today);
				// "Due" is plain from a date alone.
				match due_in.strip_prefix("Due ") {
					Some(date) if (due - today).num_days() > 6 => date.to_owned(),
					_ => due_in,
				}
			}
			None => "No due date".into(),
		});
	} else {
		details.push(pace.label().to_owned());
	}
	let tone = matches!(pace, Pace::Behind | Pace::Overdue).then(|| pace_tone(pace));

	let mut line = row![
		text(&objective.name)
			.size(size)
			.wrapping(text::Wrapping::WordOrGlyph)
			.width(Fill)
	]
	.spacing(6)
	.align_y(Alignment::Center);
	if objective.focus {
		line = line.push(icon(ActionIcon::StarFilled, size, |theme| {
			theme.palette().primary
		}));
	}
	line = line.push(
		text(details.join(" · "))
			.size(size - 1.0)
			.style(move |theme: &Theme| text::Style {
				color: Some(match tone {
					Some(tone) => tone_color(theme, tone),
					None => secondary_color(theme),
				}),
			}),
	);

	container(
		row![
			container(objective_mark(objective, progress, pace))
				.padding(iced::Padding::ZERO.left(MARK_GAP)),
			button(line)
				.padding([6, 9])
				.width(Fill)
				.on_press(open_beside_msg(selection))
				.style(controls::bare),
		]
		.align_y(Alignment::Center),
	)
	.style(move |theme: &Theme| container::Style {
		background: picked.then(|| picked_fill(theme).into()),
		..container::Style::default()
	})
	.into()
}

/// The projects and habits of a goal, on its page.
pub(super) fn goal_items<'a>(
	state: &'a State,
	area: u64,
	goal: u64,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let draft = open.new_projects.get(&goal);
	let mut projects = column![
		project_list(state, area, Some(goal), open, metrics),
		add_row(
			"New project",
			draft.map_or("", |draft| draft.name.as_str()),
			"Add project",
			move |name| msg(Action::NewProject(goal, name)),
			msg(Action::AddProject(goal)),
			controls::primary,
			metrics,
		),
	]
	.spacing(6);
	if let Some(error) = draft.and_then(|draft| draft.error.as_deref()) {
		projects = projects.push(text(error).size(metrics.label()).style(text::danger));
	}
	column![projects, habit_list(state, area, Some(goal), metrics)]
		.spacing(metrics.spacing)
		.width(Fill)
		.into()
}

/// The projects under a goal, or in an area and under none.
fn projects_in(state: &State, area: u64, goal: Option<u64>) -> Vec<&crate::config::Project> {
	let projects = &state.config.projects;
	projects
		.sorted()
		.into_iter()
		.filter(|project| match goal {
			Some(goal) => projects.project_goal(project) == Some(goal),
			None => {
				projects.project_goal(project).is_none()
					&& projects.resolve_area(project.area) == area
			}
		})
		.collect()
}

/// The habits under a goal, or in an area and under none.
fn habits_in(state: &State, area: u64, goal: Option<u64>) -> Vec<&crate::habits::Habit> {
	let projects = &state.config.projects;
	(state.habits.library.habits.iter())
		.filter(|habit| match goal {
			Some(goal) => projects.habit_goal(habit) == Some(goal),
			None => projects.habit_goal(habit).is_none() && projects.habit_area(habit) == area,
		})
		.collect()
}

fn project_list<'a>(
	state: &'a State,
	area: u64,
	goal: Option<u64>,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let (picked, open_with) = match open.selection {
		Selection::Area(_) => (
			state.life.beside.as_ref().map(|beside| beside.selection),
			open_beside_msg as fn(Selection) -> Message,
		),
		_ => (None, open_msg as fn(Selection) -> Message),
	};
	let in_area = projects_in(state, area, goal);
	let mut list = column![].spacing(6);
	match goal {
		Some(_) => list = list.push(panel_heading("Projects", None, metrics)),
		None => {
			list = list.push(
				panel_heading("Projects", None, metrics)
					.push(add_toggle(
						"Add project",
						Adding::Project,
						open.adding_project,
						metrics,
					))
					.spacing(8),
			);
			if open.adding_project {
				list = list.push(add_box(
					Adding::Project,
					"New project, e.g. School/Physics",
					&open.new_project,
					|name| msg(Action::NewAreaProject(name)),
					msg(Action::AddAreaProject),
					metrics,
				));
				if let Some(error) = &open.new_project_error {
					list = list.push(text(error).size(size).style(text::danger));
				}
			}
		}
	}
	if in_area.is_empty() {
		list = list.push(label("No projects.", metrics));
	} else {
		list =
			list.push(lines_card(in_area.into_iter().map(|project| {
				project_line(project, open_with, picked, false, metrics)
			})));
	}
	list.into()
}

/// The habits in an area with no goals, or under a goal. On an area's page
/// each opens its page from the Habits tab beside it, where its area and goal
/// can be changed.
fn habit_list<'a>(
	state: &'a State,
	area: u64,
	goal: Option<u64>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let habits = habits_in(state, area, goal);
	let list = column![panel_heading("Habits", None, metrics)].spacing(6);
	if habits.is_empty() {
		list.push(label("No habits.", metrics))
	} else {
		list.push(lines_card(
			(habits.into_iter()).map(|habit| habit_line(state, habit, false, metrics)),
		))
	}
	.into()
}

/// The page of the habit picked from an area's page, as on the Habits tab.
/// Its Close button dismisses the habit and keeps the area open.
pub fn habit_panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	crate::ui::habits::panel(state, metrics).map(|message| match message {
		Message::Habits(crate::habits::Action::Close) => msg(Action::CloseHabit),
		message => message,
	})
}

/// The life area a habit is listed in, chosen on its page.
pub(crate) fn habit_area_picker<'a>(
	state: &'a State,
	habit: &'a crate::habits::Habit,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let options = area_choices(projects);
	let current = options
		.iter()
		.find(|choice| choice.id == projects.habit_area(habit))
		.cloned();
	let id = habit.id.clone();
	controls::pick_list(options, current, move |to: Choice<u64>| {
		msg(Action::MoveHabit(id.clone(), to.id))
	})
	.text_size(metrics.label())
	.into()
}

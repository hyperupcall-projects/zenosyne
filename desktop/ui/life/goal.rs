//! A goal's panel, and adding an objective to it.

use super::*;
use iced::widget::column;

pub(crate) fn goal_picker<'a>(
	projects: &ProjectsSettings,
	current: Option<u64>,
	on_select: impl Fn(u64) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let choices: Vec<_> = projects
		.areas
		.iter()
		.flat_map(|area| {
			area.goals.iter().map(move |goal| Choice {
				id: goal.id,
				name: format!("{} / {}", area.name, goal.name),
			})
		})
		.collect();
	if choices.is_empty() {
		return label("No life goals yet.", metrics).into();
	}
	let current = choices
		.iter()
		.find(|choice| Some(choice.id) == current)
		.cloned();
	controls::pick_list(choices, current, move |to| on_select(to.id))
		.placeholder("Choose a goal")
		.text_size(metrics.label() - 1.0)
		.width(Fill)
		.into()
}

pub(super) fn goal_panel<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: &'a crate::config::Goal,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = goal.id;

	let summary = controls::text_editor(&open.goal_summary)
		.placeholder("What reaching it looks like")
		.on_action(|action| msg(Action::GoalSummaryEdited(action)))
		.size(size)
		.min_height(three_lines(size));
	let why = controls::text_editor(&open.goal_why)
		.placeholder("Why does this matter to you?")
		.on_action(|action| msg(Action::GoalWhyEdited(action)))
		.size(size)
		.min_height(three_lines(size));

	let status_picker = dropdown(
		&Status::ALL,
		goal.status,
		Status::label,
		move |status| msg(Action::GoalStatus(id, status)),
		size,
	);

	let mut page = column![
		panel_title(
			open,
			"Goal",
			area_color(area),
			TitleEdit {
				name: &goal.name,
				typed: &goal.name,
				placeholder: "Untitled goal",
				on_input: Some(Box::new(move |name| msg(Action::GoalName(id, name)))),
				area: None,
			},
			None,
			metrics,
		),
		label("Summary", metrics),
		summary,
		label("Why it matters", metrics),
		why,
	]
	.spacing(metrics.spacing)
	.width(Fill);

	let objectives: Vec<_> = area.objectives_of(id).collect();
	let has_objectives = !objectives.is_empty();
	page = page.push(gap());
	page = page.push(
		panel_heading("Objectives", None, metrics)
			.push(add_toggle(
				"Add objective",
				Adding::Objective,
				open.adding_objective,
				metrics,
			))
			.spacing(8),
	);
	page = page.push(label(
		"How will you reach it? Make each objective specific and measurable, with a date.",
		metrics,
	));
	if open.adding_objective {
		page = page.push(new_objective(state, Adding::Objective, id, open, metrics));
	}
	for objective in objectives {
		page = page.push(objective_row(state, area, objective, metrics));
	}

	page = page
		.push(gap())
		.push(goal_items(state, area.id, id, open, metrics));

	let remove = if has_objectives {
		label(
			"Move or remove this goal's objectives before removing the goal.",
			metrics,
		)
		.into()
	} else {
		remove_control(open, "goal", "", metrics)
	};
	page.push(gap())
		.push(
			row![status_picker, container(remove).width(Fill)]
				.spacing(10)
				.align_y(Alignment::Center),
		)
		.into()
}

/// The two kinds of objective, to choose between.
pub(super) fn structure_picker<'a>(
	chosen: Structure,
	on: impl Fn(Structure) -> Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	row(Structure::ALL.map(|structure| {
		button(text(structure.label()).size(metrics.label()))
			.padding([4, 10])
			.style(controls::nav(structure == chosen))
			.on_press(on(structure))
			.into()
	}))
	.spacing(4)
	.wrap()
	.into()
}

/// The box a new objective is made in. A structured one needs a measurement
/// and a rule before it can be added; its name can be left to those.
pub(super) fn new_objective<'a>(
	state: &'a State,
	adding: Adding,
	goal: u64,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let structured = open.new_structure == Structure::Structured;
	let named = open.new_rule.as_ref().and_then(RuleForm::name);
	let placeholder = match named {
		Some(name) if structured => format!("Name, or leave it as “{name}”"),
		_ if structured => "Name (optional), e.g. Be under 200 lb".to_owned(),
		_ => "New objective, e.g. Run 30 km a week by March".to_owned(),
	};
	let mut content = column![
		structure_picker(
			open.new_structure,
			|structure| msg(Action::NewStructure(structure)),
			metrics,
		),
		label(open.new_structure.hint(), metrics),
	]
	.spacing(6)
	.width(Fill);
	if structured {
		let choose = crate::metrics::Choose::new(move |metric| {
			msg(Action::NewMeasured(goal, Box::new(metric)))
		});
		let lines = rule_lines(
			state,
			&format!("new-objective-{goal}"),
			open.new_rule.as_ref(),
			choose,
			|edit| msg(Action::NewRule(edit)),
			|_| None,
			metrics,
		);
		content = lines
			.into_iter()
			.fold(content, |content, line| content.push(line));
	}
	content = content.push(add_box(
		adding,
		&placeholder,
		&open.new_objective,
		|name| msg(Action::NewObjective(name)),
		msg(Action::AddObjective),
		metrics,
	));
	if let Some(error) = open.new_objective_error {
		content = content.push(text(error).size(metrics.label()).style(text::danger));
	}
	content.into()
}

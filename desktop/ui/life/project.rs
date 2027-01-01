//! A project's panel.

use super::*;
use iced::widget::column;

/// The objectives a project carries out, linked and unlinked in place.
fn project_objectives<'a>(
	state: &'a State,
	project: u64,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;
	let mut list = column![panel_heading("Related objectives", None, metrics)]
		.spacing(6)
		.width(Fill);
	let mut linked = false;
	for (area, objective) in projects.objectives_of_project(project) {
		linked = true;
		let id = objective.id;
		list = list.push(
			row![
				objective_row(state, area, objective, metrics),
				button(text("×").size(size))
					.padding([0, 6])
					.on_press(msg(Action::UnlinkProject(id, project)))
					.style(controls::ghost),
			]
			.spacing(4)
			.align_y(Alignment::Center),
		);
	}

	// Finished and dropped objectives have no more work to link.
	let options: Vec<Choice<u64>> = projects
		.all_objectives()
		.filter(|(_, objective)| !matches!(objective.status, Status::Done | Status::Dropped))
		.filter(|(_, objective)| !objective.projects.contains(&project))
		.map(|(area, objective)| Choice {
			id: objective.id,
			name: format!("{} / {}", area.name, objective.name),
		})
		.collect();
	if !options.is_empty() {
		list = list.push(
			controls::pick_list(options, None::<Choice<u64>>, move |objective| {
				msg(Action::LinkProject(objective.id, project))
			})
			.placeholder("Link an objective…")
			.text_size(size - 1.0)
			.width(Fill),
		);
	} else if !linked {
		list = list.push(label(
			"No objectives to link. Add them from a goal.",
			metrics,
		));
	}
	list.into()
}

pub(super) fn project_panel<'a>(
	state: &'a State,
	project: &'a crate::config::Project,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = project.id;
	let projects = &state.config.projects;

	let mut page = column![panel_title(
		open,
		"Project",
		project.color().unwrap_or(NO_COLOR),
		TitleEdit {
			name: &project.name,
			typed: &open.name,
			placeholder: "Project name",
			on_input: Some(Box::new(|name| msg(Action::Rename(name)))),
			area: projects.area(projects.resolve_area(project.area)),
		},
		Some(color_menu(open, metrics)),
		metrics,
	)]
	.spacing(metrics.spacing)
	.width(Fill);

	page = page.push(label("Summary", metrics));
	page = page.push(
		controls::text_editor(&open.project_summary)
			.placeholder("What is this project about?")
			.on_action(|action| msg(Action::ProjectSummaryEdited(action)))
			.size(size)
			.min_height(three_lines(size)),
	);

	page = page.push(gap());
	page = page.push(project_objectives(state, id, metrics));

	// Details.
	let options = area_choices(projects);
	let current = options
		.iter()
		.find(|choice| choice.id == projects.resolve_area(project.area))
		.cloned();
	let area_picker = controls::pick_list(options, current, move |to: Choice<u64>| {
		msg(Action::MoveProject(id, to.id))
	})
	.text_size(size - 1.0);
	let directory = controls::text_input("Directory, e.g. ~/Projects/site", &open.directory)
		.on_input(|directory| msg(Action::ProjectDirectory(directory)))
		.size(size)
		.width(Fill);
	page = page.push(gap());
	page = page.push(panel_heading("Details", None, metrics));
	page = page.push(
		column![
			label("Life area", metrics),
			area_picker,
			label("Goal", metrics),
			goal_picker(
				projects,
				projects.project_goal(project),
				move |goal| msg(Action::ProjectGoal(id, goal)),
				metrics
			),
			label("Directory", metrics),
			directory,
		]
		.spacing(4),
	);

	// Its open tasks.
	let tasks = project_tasks(state, id);
	page = page.push(gap());
	page = page.push(panel_heading("Open tasks", None, metrics));
	if tasks.is_empty() {
		page = page.push(label("No open tasks filed under it.", metrics));
	}
	let mut list = column![].spacing(2);
	for task in tasks.iter().take(15) {
		list = list.push(
			row![
				text("○").size(size - 1.0).style(text::secondary),
				text(task.title.as_str())
					.size(size)
					.font(crate::ui::controls::pending_font(
						iced::Font::DEFAULT,
						task.details.unconfirmed(),
					))
					.wrapping(text::Wrapping::WordOrGlyph)
					.width(Fill),
			]
			.spacing(8),
		);
	}
	if tasks.len() > 15 {
		list = list.push(label(format!("and {} more", tasks.len() - 15), metrics));
	}
	page = page.push(list);
	page = page.push(gap());
	page = page.push(remove_control(
		open,
		"project",
		"Tasks filed under it lose their project.",
		metrics,
	));
	page.into()
}

use super::*;
use crate::config::Config;

fn state() -> State {
	State::blank()
}

fn add(state: &mut State, name: &str) -> u64 {
	let _ = update(state, Action::NewName(name.into()));
	let _ = update(state, Action::Add);
	state
		.config
		.projects
		.areas
		.iter()
		.find(|area| area.name == name)
		.unwrap()
		.id
}

fn open_selection(state: &State) -> Option<Selection> {
	state.life.open.as_ref().map(|open| open.selection)
}

fn add_goal(state: &mut State, area: u64, name: &str) -> u64 {
	let _ = update(state, Action::Open(Selection::Area(area)));
	let _ = update(state, Action::NewGoal(name.into()));
	let _ = update(state, Action::AddGoal);
	state
		.config
		.projects
		.area(area)
		.unwrap()
		.goals
		.iter()
		.find(|goal| goal.name == name)
		.unwrap()
		.id
}

fn add_objective(state: &mut State, goal: u64, name: &str) -> u64 {
	let _ = update(state, Action::Open(Selection::Goal(goal)));
	let _ = update(state, Action::NewObjective(name.into()));
	let _ = update(state, Action::AddObjective);
	state
		.config
		.projects
		.all_objectives()
		.find(|(_, o)| o.name == name)
		.unwrap()
		.1
		.id
}

#[test]
fn there_is_a_personal_area_to_start_with() {
	let state = state();
	let names: Vec<_> = state
		.config
		.projects
		.areas
		.iter()
		.map(|a| &a.name)
		.collect();
	assert_eq!(names, ["Personal"]);
	assert_eq!(state.config.projects.areas[0].id, PERSONAL_AREA);
}

#[test]
fn adding_an_area_refuses_blank_and_repeated_names_and_opens_it() {
	let mut state = state();
	let id = add(&mut state, "Health");
	assert!(state.life.new_name.is_empty());
	assert_eq!(open_selection(&state), Some(Selection::Area(id)));

	let _ = update(&mut state, Action::NewName("   ".into()));
	let _ = update(&mut state, Action::Add);
	assert!(state.life.add_error.is_some());

	let _ = update(&mut state, Action::NewName("health".into()));
	let _ = update(&mut state, Action::Add);
	assert!(state.life.add_error.is_some());
	assert_eq!(state.config.projects.areas.len(), 2);
}

#[test]
fn an_open_area_can_be_renamed_recolored_and_reordered() {
	let mut state = state();
	let id = add(&mut state, "Health");
	let red = Color::from_rgb8(0xDC, 0x21, 0x27);

	let _ = update(&mut state, Action::Rename("Personal".into()));
	assert!(state.life.open.as_ref().unwrap().name_error.is_some());
	assert_eq!(state.config.projects.area(id).unwrap().name, "Health");

	let _ = update(&mut state, Action::Rename(" Fitness ".into()));
	let _ = update(&mut state, Action::Color(Some(red)));
	let area = state.config.projects.area(id).unwrap();
	assert_eq!(area.name, "Fitness");
	assert_eq!(area.color(), Some(red));

	let _ = update(&mut state, Action::AreaPressed(id));
	let _ = update(&mut state, Action::AreaEntered(PERSONAL_AREA));
	let _ = update(&mut state, Action::AreaReleased(PERSONAL_AREA));
	assert_eq!(state.config.projects.areas[0].id, id);
}

#[test]
fn area_cards_are_clicked_open_or_dragged_into_place() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let work = add(&mut state, "Work");
	let ids = |state: &State| -> Vec<u64> {
		state
			.config
			.projects
			.areas
			.iter()
			.map(|area| area.id)
			.collect()
	};
	assert_eq!(ids(&state), [PERSONAL_AREA, health, work]);
	let _ = update(&mut state, Action::Close);

	// A press and release on the same card opens it.
	let _ = update(&mut state, Action::AreaPressed(health));
	let _ = update(&mut state, Action::DragEnded);
	let _ = update(&mut state, Action::AreaReleased(health));
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));

	// Dragged down, it lands after the card it is over.
	let _ = update(&mut state, Action::AreaPressed(PERSONAL_AREA));
	let _ = update(&mut state, Action::AreaEntered(health));
	let _ = update(&mut state, Action::AreaEntered(work));
	let _ = update(&mut state, Action::DragEnded);
	let _ = update(&mut state, Action::AreaReleased(work));
	assert_eq!(ids(&state), [health, work, PERSONAL_AREA]);
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));

	// Dragged up, before it.
	let _ = update(&mut state, Action::AreaPressed(PERSONAL_AREA));
	let _ = update(&mut state, Action::AreaEntered(work));
	let _ = update(&mut state, Action::AreaReleased(work));
	assert_eq!(ids(&state), [health, PERSONAL_AREA, work]);

	// Brought back to where it started, or out of the list, it stays put
	// and does not open.
	let _ = update(&mut state, Action::AreaPressed(work));
	let _ = update(&mut state, Action::AreaEntered(health));
	let _ = update(&mut state, Action::AreaEntered(work));
	let _ = update(&mut state, Action::AreaReleased(work));
	let _ = update(&mut state, Action::AreaPressed(work));
	let _ = update(&mut state, Action::AreaEntered(health));
	let _ = update(&mut state, Action::AreasExited);
	let _ = update(&mut state, Action::DragEnded);
	assert_eq!(ids(&state), [health, PERSONAL_AREA, work]);
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));
	assert!(state.life.dragging.is_none());
}

#[test]
fn area_summary_edits_are_saved_and_restored() {
	let mut state = state();
	state
		.config
		.projects
		.area_mut(PERSONAL_AREA)
		.unwrap()
		.summary = "First".into();
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	assert_eq!(state.life.open.as_ref().unwrap().summary.text(), "First");

	let _ = update(
		&mut state,
		Action::SummaryEdited(text_editor::Action::Move(text_editor::Motion::DocumentEnd)),
	);
	assert_eq!(
		state.config.projects.area(PERSONAL_AREA).unwrap().summary,
		"First"
	);
	let _ = update(
		&mut state,
		Action::SummaryEdited(text_editor::Action::Edit(text_editor::Edit::Enter)),
	);
	for c in "Second".chars() {
		let _ = update(
			&mut state,
			Action::SummaryEdited(text_editor::Action::Edit(text_editor::Edit::Insert(c))),
		);
	}
	assert_eq!(
		state.config.projects.area(PERSONAL_AREA).unwrap().summary,
		"First\nSecond"
	);
	let _ = update(&mut state, Action::Close);
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	assert_eq!(
		state.life.open.as_ref().unwrap().summary.text(),
		"First\nSecond"
	);
}

#[test]
fn the_vision_is_written_into_the_area() {
	let mut state = state();
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	assert_eq!(
		state.life.open.as_ref().unwrap().vision_mode,
		VisionMode::Folded
	);
	let _ = update(&mut state, Action::VisionMode(VisionMode::Edit));
	for c in "# Calm".chars() {
		let _ = update(
			&mut state,
			Action::VisionEdited(text_editor::Action::Edit(text_editor::Edit::Insert(c))),
		);
	}
	assert_eq!(
		state.config.projects.area(PERSONAL_AREA).unwrap().vision,
		"# Calm"
	);
}

#[test]
fn panel_pages_can_be_stepped_into_and_back_out_of() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Fit");
	let objective = add_objective(&mut state, goal, "5k");
	let _ = update(&mut state, Action::Open(Selection::Objective(objective)));
	assert_eq!(
		state.life.open.as_ref().unwrap().back,
		[Selection::Area(PERSONAL_AREA), Selection::Goal(goal)]
	);
	let _ = update(&mut state, Action::Back);
	assert_eq!(open_selection(&state), Some(Selection::Goal(goal)));
	let _ = update(&mut state, Action::Back);
	assert_eq!(open_selection(&state), Some(Selection::Area(PERSONAL_AREA)));
	let _ = update(&mut state, Action::Back);
	assert_eq!(open_selection(&state), None);
}

#[test]
fn goals_and_projects_picked_from_an_area_open_beside_it() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let goal = add_goal(&mut state, health, "Fit");
	let objective = add_objective(&mut state, goal, "5k");
	let _ = update(&mut state, Action::Open(Selection::Area(health)));
	let _ = update(&mut state, Action::NewProject(goal, "Gym".into()));
	let _ = update(&mut state, Action::AddProject(goal));
	let project = state
		.config
		.projects
		.items
		.iter()
		.find(|p| p.name == "Gym")
		.unwrap()
		.id;
	let beside = |state: &State| state.life.beside.as_ref().map(|open| open.selection);

	// The area stays open, with the goal beside it.
	let _ = update(&mut state, Action::OpenBeside(Selection::Goal(goal)));
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));
	assert_eq!(beside(&state), Some(Selection::Goal(goal)));

	// What is done beside is done to the goal, not to the area.
	let _ = update(
		&mut state,
		Action::Beside(Box::new(Action::NewObjective("10k".into()))),
	);
	assert_eq!(state.life.beside.as_ref().unwrap().new_objective, "10k");
	assert!(state.life.open.as_ref().unwrap().new_objective.is_empty());
	let _ = update(&mut state, Action::Beside(Box::new(Action::EditTitle)));
	assert!(state.life.beside.as_ref().unwrap().editing_title);
	assert!(!state.life.open.as_ref().unwrap().editing_title);
	assert_eq!(
		state.life.beside.as_ref().unwrap().title_id,
		BESIDE_TITLE_ID
	);

	// It can be stepped through and back out of on its own.
	let _ = update(
		&mut state,
		Action::Beside(Box::new(Action::Open(Selection::Objective(objective)))),
	);
	assert_eq!(beside(&state), Some(Selection::Objective(objective)));
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));
	let _ = update(&mut state, Action::Beside(Box::new(Action::Back)));
	assert_eq!(beside(&state), Some(Selection::Goal(goal)));

	// Its area opens in the main panel, which already has it.
	let _ = update(
		&mut state,
		Action::Beside(Box::new(Action::Open(Selection::Area(health)))),
	);
	assert_eq!(beside(&state), Some(Selection::Goal(goal)));

	// Another pick replaces it; closing it leaves the area.
	let _ = update(&mut state, Action::OpenBeside(Selection::Project(project)));
	assert_eq!(beside(&state), Some(Selection::Project(project)));
	let _ = update(&mut state, Action::Beside(Box::new(Action::Close)));
	assert_eq!(beside(&state), None);
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));

	// Removing it from beside leaves the area open.
	let _ = update(&mut state, Action::OpenBeside(Selection::Project(project)));
	let _ = update(&mut state, Action::Beside(Box::new(Action::Remove)));
	let _ = update(&mut state, Action::Beside(Box::new(Action::ConfirmRemove)));
	assert!(state.config.projects.get(project).is_none());
	assert_eq!(beside(&state), None);
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));

	// It goes when the area's page does.
	let _ = update(&mut state, Action::OpenBeside(Selection::Goal(goal)));
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	assert_eq!(beside(&state), None);
	let _ = update(&mut state, Action::Open(Selection::Area(health)));
	let _ = update(&mut state, Action::OpenBeside(Selection::Goal(goal)));
	let _ = update(&mut state, Action::Close);
	assert_eq!(beside(&state), None);

	// Only an area's page opens things beside it.
	let _ = update(&mut state, Action::Open(Selection::Objective(objective)));
	let _ = update(&mut state, Action::OpenBeside(Selection::Goal(goal)));
	assert_eq!(beside(&state), None);
}

#[test]
fn goals_are_added_described_given_a_status_and_removed() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Run a marathon");
	assert!(state.life.open.as_ref().unwrap().new_goal.is_empty());

	let _ = update(&mut state, Action::GoalName(goal, "Run a half".into()));
	let _ = update(&mut state, Action::Open(Selection::Goal(goal)));
	let type_into = |state: &mut State, words: &str, edited: fn(_) -> Action| {
		for c in words.chars() {
			let insert = text_editor::Action::Edit(text_editor::Edit::Insert(c));
			let _ = update(state, edited(insert));
		}
	};
	type_into(&mut state, "By June", Action::GoalSummaryEdited);
	type_into(&mut state, "Feel strong", Action::GoalWhyEdited);
	let _ = update(&mut state, Action::GoalStatus(goal, Status::Done));
	let saved = &state.config.projects.area(PERSONAL_AREA).unwrap().goals[0];
	assert_eq!(
		(
			saved.name.as_str(),
			saved.description.as_str(),
			saved.why.as_str(),
			saved.status
		),
		("Run a half", "By June", "Feel strong", Status::Done)
	);

	let _ = update(&mut state, Action::Open(Selection::Goal(goal)));
	let _ = update(&mut state, Action::ConfirmRemove);
	assert!(
		state.config.projects.find_goal(goal).is_some(),
		"needs a yes"
	);
	let _ = update(&mut state, Action::Remove);
	let _ = update(&mut state, Action::ConfirmRemove);
	assert!(state.config.projects.find_goal(goal).is_none());
	assert_eq!(
		open_selection(&state),
		Some(Selection::Area(PERSONAL_AREA)),
		"goes back to where it was opened from"
	);
}

#[test]
fn objectives_require_a_goal_and_prevent_removing_it() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Fit");
	let first = add_objective(&mut state, goal, " 5k run ".trim());
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	let _ = update(&mut state, Action::NewObjective("Read more".into()));
	let _ = update(&mut state, Action::AddObjective);

	let area = state.config.projects.area(PERSONAL_AREA).unwrap();
	assert_eq!(area.objectives.len(), 1, "cannot add directly to an area");
	assert_eq!(area.objective(first).unwrap().goal, goal);
	assert_eq!(area.objectives[0].start, Some(today()), "pace starts today");

	// A goal cannot be removed while it still has objectives.
	let _ = update(&mut state, Action::Open(Selection::Goal(goal)));
	let _ = update(&mut state, Action::Remove);
	assert!(!state.life.open.as_ref().unwrap().confirm_remove);
	// Even an old confirmation cannot leave objectives without a goal.
	state.life.open.as_mut().unwrap().confirm_remove = true;
	let _ = update(&mut state, Action::ConfirmRemove);
	let area = state.config.projects.area(PERSONAL_AREA).unwrap();
	assert!(area.goal(goal).is_some());
	assert_eq!(area.objective(first).unwrap().goal, goal);

	// Moving its objective makes the old goal safe to remove.
	let other = add_goal(&mut state, PERSONAL_AREA, "Healthy");
	let _ = update(&mut state, Action::ObjectiveGoal(first, other));
	let _ = update(&mut state, Action::Open(Selection::Goal(goal)));
	let _ = update(&mut state, Action::Remove);
	let _ = update(&mut state, Action::ConfirmRemove);
	assert!(state.config.projects.find_goal(goal).is_none());
	assert_eq!(
		state.config.projects.find_objective(first).unwrap().1.goal,
		other
	);
}

#[test]
fn an_objective_can_only_move_to_an_existing_goal_in_its_area() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Fit");
	let objective = add_objective(&mut state, goal, "Run 5k");
	let health = add(&mut state, "Health");
	let elsewhere = add_goal(&mut state, health, "Sleep well");
	for invalid in [0, elsewhere] {
		let _ = update(&mut state, Action::ObjectiveGoal(objective, invalid));
		assert_eq!(
			state
				.config
				.projects
				.find_objective(objective)
				.unwrap()
				.1
				.goal,
			goal
		);
	}
	let other = add_goal(&mut state, PERSONAL_AREA, "Run a marathon");
	let _ = update(&mut state, Action::ObjectiveGoal(objective, other));
	assert_eq!(
		state
			.config
			.projects
			.find_objective(objective)
			.unwrap()
			.1
			.goal,
		other
	);
}

#[test]
fn an_overdue_objective_or_a_review_still_to_do_needs_attention() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let goal = add_goal(&mut state, health, "Get fit");
	let run = add_objective(&mut state, goal, "Run");
	assert!(!needs_attention(&state, Page::Timeline));
	let _ = update(&mut state, Action::Due(run, today().to_string()));
	assert!(!needs_attention(&state, Page::Timeline), "due today");
	let _ = update(&mut state, Action::Due(run, "2020-01-01".into()));
	assert!(needs_attention(&state, Page::Timeline));
	assert!(!needs_attention(&state, Page::Areas));

	// The review is due on the last day of its week.
	let last = review_week(&state) + chrono::Days::new(6);
	assert_eq!(needs_attention(&state, Page::Review), today() == last);
	let _ = update(&mut state, Action::ShowPage(Page::Review));
	let _ = update(&mut state, Action::FinishReview);
	assert!(!needs_attention(&state, Page::Review));
}

#[test]
fn a_number_objective_is_measured_by_its_check_ins() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Lighter");
	let id = add_objective(&mut state, goal, "Weigh 80 kg");
	let _ = update(&mut state, Action::Open(Selection::Objective(id)));
	let _ = update(&mut state, Action::Measure(id, Measure::Number));
	let _ = update(&mut state, Action::Baseline("90".into()));
	let _ = update(&mut state, Action::Target("8".into()));
	let _ = update(&mut state, Action::Target("80,0".into()));
	let _ = update(&mut state, Action::Unit(id, "kg".into()));
	let _ = update(&mut state, Action::CheckInValue("85".into()));
	let _ = update(&mut state, Action::CheckIn);
	let (_, objective) = state.config.projects.find_objective(id).unwrap();
	assert_eq!(
		(objective.baseline, objective.target),
		(Some(90.0), Some(80.0))
	);
	assert_eq!(objective.progress(&()), Some(0.5));
	assert!(state.life.open.as_ref().unwrap().check_in.is_empty());

	// A second check-in the same day replaces the first.
	let _ = update(&mut state, Action::CheckInValue("82".into()));
	let _ = update(&mut state, Action::CheckIn);
	let (_, objective) = state.config.projects.find_objective(id).unwrap();
	assert_eq!(objective.check_ins.len(), 1);
	assert_eq!(objective.current(), Some(82.0));

	// Typing nonsense does not clear what was saved.
	let _ = update(&mut state, Action::Baseline("abc".into()));
	let (_, objective) = state.config.projects.find_objective(id).unwrap();
	assert_eq!(objective.baseline, Some(90.0));
}

#[test]
fn milestones_measure_an_objective_and_done_finishes_it() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Write");
	let id = add_objective(&mut state, goal, "Finish draft");
	let _ = update(&mut state, Action::Open(Selection::Objective(id)));
	let _ = update(&mut state, Action::Measure(id, Measure::Milestones));
	for name in ["Outline", "Chapter 1"] {
		let _ = update(&mut state, Action::NewMilestone(name.into()));
		let _ = update(&mut state, Action::AddMilestone);
	}
	let first = state
		.config
		.projects
		.find_objective(id)
		.unwrap()
		.1
		.milestones[0]
		.id;
	let _ = update(&mut state, Action::ToggleMilestone(id, first));
	let projects = &state.config.projects;
	let (_, objective) = projects.find_objective(id).unwrap();
	assert_eq!(objective.progress(&()), Some(0.5));

	let _ = update(&mut state, Action::Focus(id, true));
	let _ = update(&mut state, Action::ObjectiveStatus(id, Status::Done));
	let (_, objective) = state.config.projects.find_objective(id).unwrap();
	assert_eq!(objective.progress(&()), Some(1.0));
	assert!(!objective.focus, "done is no longer in focus");
}

#[test]
fn a_due_date_can_be_picked_by_horizon() {
	let monday = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
	let today = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
	let end = |h: Horizon| h.end(today, monday);
	assert_eq!(
		end(Horizon::Week),
		NaiveDate::from_ymd_opt(2026, 11, 15).unwrap()
	);
	assert_eq!(
		end(Horizon::Month),
		NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()
	);
	assert_eq!(
		end(Horizon::Quarter),
		NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
	);
	assert_eq!(
		end(Horizon::Year),
		NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
	);

	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Fit");
	let id = add_objective(&mut state, goal, "5k");
	let _ = update(&mut state, Action::Due(id, "2027-03-01".into()));
	assert_eq!(
		state.config.projects.find_objective(id).unwrap().1.due,
		NaiveDate::from_ymd_opt(2027, 3, 1)
	);
	let _ = update(&mut state, Action::Due(id, String::new()));
	assert_eq!(
		state.config.projects.find_objective(id).unwrap().1.due,
		None
	);
}

#[test]
fn projects_and_habits_can_be_reassigned_to_a_goal_in_another_area() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let goal = add_goal(&mut state, health, "Move more");
	let personal = add_goal(&mut state, PERSONAL_AREA, "Explore");
	let project = state.config.projects.add("Day hikes".into());
	let habit = crate::habits::Habit::new("walk", "Walk");
	state.habits.library.habits.push(habit);

	let _ = update(&mut state, Action::ProjectGoal(project, personal));
	let _ = update(&mut state, Action::HabitGoal("walk".into(), personal));
	let _ = update(&mut state, Action::ProjectGoal(project, goal));
	let _ = update(&mut state, Action::HabitGoal("walk".into(), goal));
	let projects = &state.config.projects;
	let project = projects.get(project).unwrap();
	let habit = state.habits.library.habit("walk").unwrap();
	assert_eq!(project.area, health);
	assert_eq!(projects.project_goal(project), Some(goal));
	assert_eq!(habit.area, health);
	assert_eq!(projects.habit_goal(habit), Some(goal));
}

#[test]
fn projects_are_added_linked_edited_and_removed() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let goal = add_goal(&mut state, health, "Strong");
	let _ = update(&mut state, Action::NewProject(goal, " Gym / Plan ".into()));
	let _ = update(&mut state, Action::AddProject(goal));
	let id = state
		.config
		.projects
		.items
		.iter()
		.find(|p| p.name == "Gym/Plan")
		.unwrap()
		.id;
	assert_eq!(state.config.projects.get(id).unwrap().area, health);
	assert_eq!(
		state
			.config
			.projects
			.project_goal(state.config.projects.get(id).unwrap()),
		Some(goal)
	);

	let _ = update(&mut state, Action::NewProject(goal, "work".into()));
	let _ = update(&mut state, Action::AddProject(goal));
	assert!(
		state.life.open.as_ref().unwrap().new_projects[&goal]
			.error
			.is_some()
	);

	let objective = add_objective(&mut state, goal, "Squat 100 kg");
	let _ = update(&mut state, Action::LinkProject(objective, id));
	let _ = update(&mut state, Action::LinkProject(objective, id));
	assert_eq!(
		state
			.config
			.projects
			.find_objective(objective)
			.unwrap()
			.1
			.projects,
		[id]
	);

	let red = Color::from_rgb8(0xDC, 0x21, 0x27);
	let _ = update(&mut state, Action::Open(Selection::Project(id)));
	let _ = update(&mut state, Action::Rename("Work".into()));
	assert!(state.life.open.as_ref().unwrap().name_error.is_some());
	let _ = update(&mut state, Action::Rename("Gym".into()));
	let _ = update(&mut state, Action::Color(Some(red)));
	for c in "Lift".chars() {
		let _ = update(
			&mut state,
			Action::ProjectSummaryEdited(text_editor::Action::Edit(text_editor::Edit::Insert(c))),
		);
	}
	assert_eq!(state.config.projects.get(id).unwrap().summary, "Lift");
	let _ = update(&mut state, Action::Close);
	let _ = update(&mut state, Action::Open(Selection::Project(id)));
	assert_eq!(
		state.life.open.as_ref().unwrap().project_summary.text(),
		"Lift"
	);
	let _ = update(&mut state, Action::ProjectDirectory(" /tmp/gym ".into()));
	let project = state.config.projects.get(id).unwrap();
	assert_eq!(project.name, "Gym");
	assert_eq!(project.color(), Some(red));
	assert_eq!(
		project.directory.as_deref(),
		Some(std::path::Path::new("/tmp/gym"))
	);
	let _ = update(&mut state, Action::ProjectDirectory("".into()));
	assert_eq!(state.config.projects.get(id).unwrap().directory, None);

	let _ = update(&mut state, Action::Remove);
	let _ = update(&mut state, Action::ConfirmRemove);
	assert!(state.config.projects.get(id).is_none());
	assert!(
		state
			.config
			.projects
			.find_objective(objective)
			.unwrap()
			.1
			.projects
			.is_empty()
	);
}

#[test]
fn the_title_is_edited_in_place_and_kept_open_while_it_cannot_be_saved() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let _ = update(&mut state, Action::Open(Selection::Area(health)));
	let editing = |state: &State| state.life.open.as_ref().unwrap().editing_title;
	assert!(!editing(&state));
	let _ = update(&mut state, Action::EditTitle);
	assert!(editing(&state));

	let _ = update(&mut state, Action::Rename("Personal".into()));
	let _ = update(&mut state, Action::FinishTitle);
	assert!(editing(&state), "a taken name stays to be fixed");

	let _ = update(&mut state, Action::Rename("Fitness".into()));
	let _ = update(&mut state, Action::FinishTitle);
	assert!(!editing(&state));
	assert_eq!(state.config.projects.area(health).unwrap().name, "Fitness");

	// Opening something else starts with its title shown.
	let _ = update(&mut state, Action::EditTitle);
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	assert!(!editing(&state));
}

#[test]
fn the_kind_chip_opens_the_color_controls() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let _ = update(&mut state, Action::Open(Selection::Area(health)));
	let _ = update(&mut state, Action::ColorMenu);
	assert!(state.life.open.as_ref().unwrap().color_menu);

	let _ = update(&mut state, Action::ColorInput("#112233".into()));
	let color = state.config.projects.area(health).unwrap().color();
	assert_eq!(color, Some(Color::from_rgb8(0x11, 0x22, 0x33)));
	assert_eq!(state.life.open.as_ref().unwrap().color_input, "#112233");

	let _ = update(&mut state, Action::ColorInput(String::new()));
	assert_eq!(state.config.projects.area(health).unwrap().color(), None);

	let _ = update(&mut state, Action::CloseColorMenu);
	assert!(!state.life.open.as_ref().unwrap().color_menu);
}

#[test]
fn projects_start_unassigned_and_deleted_areas_return_items_to_other() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let project = state.config.projects.items[0].id;
	assert!(
		state
			.config
			.projects
			.items
			.iter()
			.all(|p| p.area == OTHER_AREA)
	);

	let _ = update(&mut state, Action::MoveProject(project, health));
	assert_eq!(state.config.projects.items[0].area, health);
	// Not into an area that does not exist.
	let _ = update(&mut state, Action::MoveProject(project, u64::MAX));
	assert_eq!(state.config.projects.items[0].area, health);

	let mut habit = crate::habits::Habit::new("h1", "Stretch");
	habit.area = health;
	state.habits.library.habits.push(habit);

	// Removing the area unassigns its items.
	let _ = update(&mut state, Action::Open(Selection::Area(health)));
	let _ = update(&mut state, Action::Remove);
	let _ = update(&mut state, Action::ConfirmRemove);
	assert!(state.config.projects.area(health).is_none());
	assert_eq!(state.config.projects.items[0].area, OTHER_AREA);
	assert_eq!(state.habits.library.habit("h1").unwrap().area, OTHER_AREA);
}

#[test]
fn a_project_in_an_area_that_is_gone_appears_in_other() {
	let mut state = state();
	state.config.projects.items[0].area = u64::MAX;
	let _ = update(&mut state, Action::ShowPage(Page::Areas));
	let projects = &state.config.projects;
	assert_eq!(projects.resolve_area(projects.items[0].area), OTHER_AREA);
}

#[test]
fn a_habit_carries_out_one_objective_and_moves_into_its_area() {
	let mut state = state();
	let health = add(&mut state, "Health");
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("h1", "Stretch"));
	let goal = add_goal(&mut state, health, "Supple");
	let a = add_objective(&mut state, goal, "A");
	let b = add_objective(&mut state, goal, "B");

	let _ = update(&mut state, Action::AddHabit(a, "h1".into()));
	assert_eq!(state.habits.library.habit("h1").unwrap().area, health);
	let _ = update(&mut state, Action::AddHabit(b, "h1".into()));
	let area = state.config.projects.area(health).unwrap();
	assert!(area.objective(a).unwrap().habits.is_empty());
	assert_eq!(area.objective(b).unwrap().habits, ["h1"]);
	assert!(area.has_habit("h1"));

	let _ = update(&mut state, Action::RemoveHabit(b, "h1".into()));
	assert!(!state.config.projects.area(health).unwrap().has_habit("h1"));

	let _ = update(&mut state, Action::AddHabit(b, "h1".into()));
	let _ = update(&mut state, Action::MoveHabit("h1".into(), OTHER_AREA));
	assert_eq!(state.habits.library.habit("h1").unwrap().area, OTHER_AREA);
	assert!(!state.config.projects.area(health).unwrap().has_habit("h1"));
}

#[test]
fn goals_and_objectives_are_told_apart_across_areas() {
	let mut state = state();
	let health = add(&mut state, "Health");
	let work = add(&mut state, "Work");
	let a = add_goal(&mut state, health, "Fit");
	let b = add_goal(&mut state, work, "Promoted");
	assert_ne!(a, b);
	let o = add_objective(&mut state, b, "Ship it");
	assert_eq!(state.config.projects.find_objective(o).unwrap().0.id, work);

	// Data from before ids were unique across areas is repaired.
	let projects = &mut state.config.projects;
	projects.area_mut(health).unwrap().goals[0].id = b;
	projects
		.area_mut(health)
		.unwrap()
		.objectives
		.push(crate::config::Objective::new(o, "Run".into(), b));
	assert!(projects.ensure_unique_life_ids());
	assert!(!projects.ensure_unique_life_ids(), "once is enough");
	// The earlier area keeps its ids; the later one's are renewed.
	let (first, second) = (projects.area(health).unwrap(), projects.area(work).unwrap());
	assert_eq!(first.goals[0].id, b);
	assert_ne!(second.goals[0].id, b);
	assert_ne!(first.objectives[0].id, second.objectives[0].id);
	// Each objective still serves the goal of its own area.
	assert_eq!(first.objectives[0].goal, first.goals[0].id);
	assert_eq!(second.objectives[0].goal, second.goals[0].id);
}

#[test]
fn the_personal_area_cannot_be_removed() {
	let mut state = state();
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	let _ = update(&mut state, Action::Remove);
	assert!(!state.life.open.as_ref().unwrap().confirm_remove);
	state.config.projects.remove_area(PERSONAL_AREA);
	assert!(state.config.projects.area(PERSONAL_AREA).is_some());
}

#[test]
fn the_weekly_review_checks_in_and_reflects() {
	let mut state = state();
	let goal = add_goal(&mut state, PERSONAL_AREA, "Lighter");
	let id = add_objective(&mut state, goal, "80 kg");
	let _ = update(&mut state, Action::ShowPage(Page::Review));
	let week = review_week(&state);

	let _ = update(&mut state, Action::ReviewCheckInValue(id, "84".into()));
	let _ = update(&mut state, Action::ReviewCheckIn(id));
	assert_eq!(
		state
			.config
			.projects
			.find_objective(id)
			.unwrap()
			.1
			.current(),
		Some(84.0)
	);

	for c in "Good".chars() {
		let _ = update(
			&mut state,
			Action::ReviewEdited(text_editor::Action::Edit(text_editor::Edit::Insert(c))),
		);
	}
	let _ = update(&mut state, Action::FinishReview);
	let review = state.config.projects.review(week).unwrap();
	assert_eq!(review.reflection, "Good");
	assert!(review.done);
}

#[test]
fn areas_goals_and_objectives_survive_the_config_file() {
	let mut config = Config::default();
	let id = config.projects.add_area("Health".into());
	let goal = config.projects.add_goal(id, "Sleep well".into()).unwrap();
	let objective = config
		.projects
		.add_objective(id, goal, "8 hours".into())
		.unwrap();
	{
		let o = config.projects.objective_mut(objective).unwrap();
		o.measure = Measure::Number;
		o.baseline = Some(6.0);
		o.target = Some(8.0);
		o.check_in(today(), 7.0, "ok".into());
		o.add_milestone("Blackout curtains".into());
		o.focus = true;
	}
	config.projects.area_mut(id).unwrap().summary = "Health and fitness".into();
	config.projects.area_mut(id).unwrap().vision = "# Strong".into();
	config.projects.review_mut(today()).reflection = "Fine".into();
	config.projects.items[0].area = id;
	config.projects.items[0].summary = "Lift three times a week".into();

	let text = toml::to_string_pretty(&config).unwrap();
	let read: Config = toml::from_str(&text).unwrap();
	assert_eq!(read.projects, config.projects);

	let json = serde_json::to_string(&config.projects).unwrap();
	let read: crate::config::ProjectsSettings = serde_json::from_str(&json).unwrap();
	assert_eq!(read, config.projects);

	// Older data can still contain the removed weekly satisfaction ratings.
	let mut legacy = serde_json::to_value(&config.projects).unwrap();
	legacy["areas"][1]["ratings"] = serde_json::json!([
		{ "date": "2026-11-09", "score": 6 }
	]);
	let read: crate::config::ProjectsSettings = serde_json::from_value(legacy).unwrap();
	assert_eq!(read, config.projects);

	// A file from before life areas still has Personal.
	let read: Config = toml::from_str("[projects]\nitems = []\n").unwrap();
	assert_eq!(read.projects.areas.len(), 1);
	assert_eq!(read.projects.areas[0].id, PERSONAL_AREA);
	assert!(read.projects.areas[0].summary.is_empty());

	// Areas saved before summaries retain their vision and start with a blank summary.
	let read: crate::config::LifeArea =
		serde_json::from_str(r##"{"id":1,"name":"Personal","vision":"# Calm"}"##).unwrap();
	assert!(read.summary.is_empty());
	assert_eq!(read.vision, "# Calm");
}

#[test]
fn add_boxes_open_beside_their_lists_and_close_once_something_is_added() {
	let mut state = state();
	let adding = |state: &State| {
		let open = state.life.open.as_ref().unwrap();
		(open.adding_goal, open.adding_project, open.adding_objective)
	};

	// An area: putting the box away forgets what was typed.
	let _ = update(&mut state, Action::ToggleAdd(Adding::Area));
	assert!(state.life.adding_area);
	let _ = update(&mut state, Action::NewName("Health".into()));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Area));
	assert!(!state.life.adding_area);
	assert!(state.life.new_name.is_empty());
	let _ = update(&mut state, Action::ToggleAdd(Adding::Area));
	let _ = update(&mut state, Action::NewName("Personal".into()));
	let _ = update(&mut state, Action::Add);
	assert!(state.life.add_error.is_some());
	assert!(state.life.adding_area, "kept open to fix the name");
	let _ = update(&mut state, Action::NewName("Health".into()));
	let _ = update(&mut state, Action::Add);
	assert!(!state.life.adding_area);
	let health = state.config.projects.areas[1].id;
	assert_eq!(open_selection(&state), Some(Selection::Area(health)));

	// A goal and a project on an area's page.
	assert_eq!(adding(&state), (false, false, false));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Goal));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Project));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Objective));
	assert_eq!(adding(&state), (true, true, false));
	let _ = update(&mut state, Action::NewGoal("Get fit".into()));
	let _ = update(&mut state, Action::AddGoal);
	assert_eq!(adding(&state), (false, true, false));
	let _ = update(&mut state, Action::NewAreaProject(" ".into()));
	let _ = update(&mut state, Action::AddAreaProject);
	assert!(
		state
			.life
			.open
			.as_ref()
			.unwrap()
			.new_project_error
			.is_some()
	);
	assert_eq!(adding(&state), (false, true, false));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Project));
	let open = state.life.open.as_ref().unwrap();
	assert!(open.new_project_error.is_none());
	assert!(open.new_project.is_empty());
	let _ = update(&mut state, Action::ToggleAdd(Adding::Project));
	let _ = update(&mut state, Action::NewAreaProject("Garden".into()));
	let _ = update(&mut state, Action::AddAreaProject);
	assert_eq!(adding(&state), (false, false, false));

	// An objective on a goal's page.
	let goal = state.config.projects.area(health).unwrap().goals[0].id;
	let _ = update(&mut state, Action::Open(Selection::Goal(goal)));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Goal));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Objective));
	assert_eq!(adding(&state), (false, false, true));
	let _ = update(&mut state, Action::NewObjective("Run 5 km".into()));
	let _ = update(&mut state, Action::AddObjective);
	assert_eq!(adding(&state), (false, false, false));
	assert_eq!(
		state.config.projects.area(health).unwrap().objectives.len(),
		1
	);

	// Other has projects but no goals.
	let _ = update(&mut state, Action::Open(Selection::Area(OTHER_AREA)));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Goal));
	let _ = update(&mut state, Action::ToggleAdd(Adding::Project));
	assert_eq!(adding(&state), (false, true, false));
}

#[test]
fn goals_are_listed_by_progress_and_a_new_goal_is_shown() {
	let mut state = state();
	assert_eq!(state.life.goal_filter, Status::Active);
	let _ = update(&mut state, Action::GoalFilter(Status::Done));
	assert_eq!(state.life.goal_filter, Status::Done);
	// The filter is the page's, so it stays as other areas open.
	let health = add(&mut state, "Health");
	assert_eq!(state.life.goal_filter, Status::Done);
	add_goal(&mut state, health, "Get fit");
	assert_eq!(state.life.goal_filter, Status::Active);
}

#[test]
fn a_habit_picked_from_an_area_opens_beside_it_until_the_area_goes() {
	let mut state = state();
	let mut habit = crate::habits::Habit::new("h1", "Stretch");
	habit.area = PERSONAL_AREA;
	state.habits.library.habits.push(habit);

	// Only from an area's page, and only a habit that exists.
	let _ = update(&mut state, Action::OpenHabit("h1".into()));
	assert!(state.life.beside_habit.is_none());
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	let _ = update(&mut state, Action::OpenHabit("gone".into()));
	assert!(state.life.beside_habit.is_none());

	let _ = update(&mut state, Action::OpenHabit("h1".into()));
	assert_eq!(state.life.beside_habit.as_deref(), Some("h1"));
	assert_eq!(state.habits.selected.as_deref(), Some("h1"));

	// Moving it to another area leaves it open.
	let _ = update(&mut state, Action::MoveHabit("h1".into(), OTHER_AREA));
	assert_eq!(state.habits.library.habit("h1").unwrap().area, OTHER_AREA);
	assert_eq!(state.life.beside_habit.as_deref(), Some("h1"));

	// A goal or project beside the area takes its place.
	let goal = add_goal(&mut state, PERSONAL_AREA, "Rest");
	let _ = update(&mut state, Action::OpenBeside(Selection::Goal(goal)));
	assert!(state.life.beside_habit.is_none());
	assert!(state.habits.selected.is_none());
	let _ = update(&mut state, Action::OpenHabit("h1".into()));
	assert!(state.life.beside.is_none());
	assert_eq!(state.habits.selected.as_deref(), Some("h1"));

	// It belongs to the area's page it was opened from.
	let _ = update(&mut state, Action::Open(Selection::Goal(goal)));
	assert!(state.life.beside_habit.is_none());
	assert!(state.habits.selected.is_none());

	// Closing it leaves a habit picked since on the Habits tab alone.
	let _ = update(&mut state, Action::Open(Selection::Area(PERSONAL_AREA)));
	let _ = update(&mut state, Action::OpenHabit("h1".into()));
	state.habits.selected = Some("other".into());
	let _ = update(&mut state, Action::CloseHabit);
	assert!(state.life.beside_habit.is_none());
	assert_eq!(state.habits.selected.as_deref(), Some("other"));
}

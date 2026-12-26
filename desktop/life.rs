//! The Life tab: where life areas, their goals and objectives, and the
//! projects and habits that carry them out come together.
//!
//! The tab has three pages:
//!
//! - **Areas**: each life area with its summary and progress.
//! - **Timeline**: objectives by when they are due.
//! - **Review**: the weekly review: check in on objectives, choose next
//!   week's focus, and reflect.
//!
//! An area picked from the list takes the list's place, under the same tabs,
//! until it is gone back from. Anything else opens in the side panel, which
//! steps between a goal, an objective and a project like pages in a browser.
//! While an area is open, what was picked from its page is marked in it.
//!
//! What is shown lives in the config beside the projects
//! (`config::ProjectsSettings`), so it is saved and synced with them. This
//! holds what the tab is in the middle of: the page shown, text being typed,
//! and what is open in the side panel.

use std::collections::HashMap;

use chrono::{Datelike, Months, NaiveDate};
use iced::widget::text_editor;
use iced::{Color, Task};

use crate::app::{Message, State, queue_save};
use zenosyne_core::life::Structure;
use zenosyne_core::metrics::{self, Metric, RuleEdit, RuleForm, TargetForm};

use crate::config::{Measure, OTHER_AREA, PERSONAL_AREA, ProjectsSettings, Status};
pub use zenosyne_core::life::Page;

/// Something open on the Life tab: an area in the main window, or anything
/// else in the side panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
	Area(u64),
	Goal(u64),
	Objective(u64),
	Project(u64),
}

impl Selection {
	/// Whether it is still there to be shown.
	pub fn exists(self, projects: &ProjectsSettings) -> bool {
		match self {
			Self::Area(id) => projects.area(id).is_some(),
			Self::Goal(id) => projects.find_goal(id).is_some(),
			Self::Objective(id) => projects.find_objective(id).is_some(),
			Self::Project(id) => projects.get(id).is_some(),
		}
	}
}

/// A quick due date for an objective.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horizon {
	Week,
	Month,
	Quarter,
	Year,
}

impl Horizon {
	pub const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Quarter, Self::Year];

	pub fn label(self) -> &'static str {
		match self {
			Self::Week => "This week",
			Self::Month => "This month",
			Self::Quarter => "This quarter",
			Self::Year => "This year",
		}
	}

	/// The last day of this horizon, counted from `today`.
	pub fn end(self, today: NaiveDate, week_start: NaiveDate) -> NaiveDate {
		let first_of_month = today.with_day(1).expect("every month has a first day");
		let end_of = |first: NaiveDate, months: u32| {
			first
				.checked_add_months(Months::new(months))
				.and_then(|next| next.pred_opt())
				.unwrap_or(today)
		};
		match self {
			Self::Week => week_start + chrono::Days::new(6),
			Self::Month => end_of(first_of_month, 1),
			Self::Quarter => {
				let month0 = (today.month0() / 3) * 3;
				let first = NaiveDate::from_ymd_opt(today.year(), month0 + 1, 1)
					.expect("a quarter starts on a real day");
				end_of(first, 3)
			}
			Self::Year => NaiveDate::from_ymd_opt(today.year(), 12, 31).expect("Dec 31 exists"),
		}
	}
}

/// A list whose Add button, beside its heading, shows the box to type a
/// new item into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adding {
	/// An area, on the Areas page.
	Area,
	/// A goal, on an area's page.
	Goal,
	/// A project, on an area's page.
	Project,
	/// An objective, on a goal's page.
	Objective,
	/// An objective under this goal's card, on an area's page.
	ObjectiveOf(u64),
	/// A project under this goal's card, on an area's page.
	ProjectOf(u64),
}

impl Adding {
	/// The ID of the box the name is typed into, focused when it is shown.
	pub fn input_id(self) -> &'static str {
		match self {
			Self::Area => "life-new-area",
			Self::Goal => "life-new-goal",
			Self::Project => "life-new-project",
			Self::Objective => "life-new-objective",
			Self::ObjectiveOf(_) => "life-new-goal-objective",
			Self::ProjectOf(_) => "life-new-goal-project",
		}
	}
}

#[derive(Default)]
pub struct Workspace {
	pub page: Page,
	/// Whether the box for a new life area is shown on the Areas page.
	pub adding_area: bool,
	/// The life-area name typed into the Areas page.
	pub new_name: String,
	pub add_error: Option<String>,
	/// The progress of the goals listed on an area's page.
	pub goal_filter: Status,
	/// What is open: an area, whose page takes the place of the list of areas,
	/// or anything else in the side panel.
	pub open: Option<Open>,
	/// What is open in the side panel while an area's page is on show: a goal,
	/// objective or project picked from it, and anything stepped into from
	/// there.
	pub beside: Option<Open>,
	/// The habit picked from an area's page, whose page from the Habits tab
	/// shows in the side panel instead. It is the habit selected there, and is
	/// only shown while it still is.
	pub beside_habit: Option<String>,
	/// Whether an action is being run against `beside` rather than `open`.
	in_beside: bool,
	pub review: ReviewDraft,
	/// The area card being dragged to a new place in the list.
	pub dragging: Option<AreaDrag>,
	/// The area card last pressed. It outlives `dragging`, because the global
	/// release that ends a drag can arrive before the card's own release does.
	pressed: Option<u64>,
	/// The area card under the pointer.
	pub hovered: Option<u64>,
}

/// An area card being pressed, which is a click until the pointer reaches
/// another card, and a move in the list from then on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaDrag {
	pub id: u64,
	/// The card it would be dropped on, taking that card's place.
	pub over: Option<u64>,
	/// Whether the pointer has reached another card, so letting go is no
	/// longer a click.
	pub moved: bool,
}

impl std::fmt::Debug for Workspace {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Workspace")
			.field("page", &self.page)
			.field("new_name", &self.new_name)
			.field("add_error", &self.add_error)
			.field("open", &self.open.as_ref().map(|open| open.selection))
			.field("beside", &self.beside.as_ref().map(|open| open.selection))
			.field("beside_habit", &self.beside_habit)
			.finish()
	}
}

/// The weekly review being written.
#[derive(Default)]
pub struct ReviewDraft {
	/// The first day of the week being reviewed, once the page has been shown.
	pub week: Option<NaiveDate>,
	pub reflection: text_editor::Content,
	/// Check-in values typed in, by objective.
	pub check_ins: HashMap<u64, String>,
}

/// How an area's vision is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisionMode {
	/// Only how it starts, on one line.
	Folded,
	View,
	Edit,
}

#[derive(Default)]
pub struct ProjectDraft {
	pub name: String,
	pub error: Option<String>,
}

/// The page of what is open and what is being typed into it.
pub struct Open {
	pub selection: Selection,
	/// Pages to go back to, most recent last.
	pub back: Vec<Selection>,
	/// The area or project name as typed. It is saved whenever it is a valid
	/// name, so a name that is half-typed or taken is kept here without
	/// being lost.
	pub name: String,
	pub name_error: Option<String>,
	pub summary: text_editor::Content,
	pub vision: text_editor::Content,
	pub vision_mode: VisionMode,
	/// A goal's summary (its description) and why it matters, as written.
	pub goal_summary: text_editor::Content,
	pub goal_why: text_editor::Content,
	/// The goal typed into an area's page.
	pub new_goal: String,
	/// The objective typed into a goal's page.
	pub new_objective: String,
	/// Which kind of objective that is to be, the measurement and rule of a
	/// structured one, and what is still missing from it once Add is pressed.
	pub new_structure: Structure,
	pub new_rule: Option<RuleForm>,
	pub new_objective_error: Option<&'static str>,
	/// The project typed into the page of an area with no goals.
	pub new_project: String,
	/// Whether the boxes for a new goal, project or objective are shown.
	pub adding_goal: bool,
	pub adding_project: bool,
	pub adding_objective: bool,
	/// The goal whose card on an area's page shows the box for a new
	/// objective.
	pub adding_objective_to: Option<u64>,
	/// The same, for a new project.
	pub adding_project_to: Option<u64>,
	pub new_project_error: Option<String>,
	/// Unsubmitted project names, one per goal on the page.
	pub new_projects: HashMap<u64, ProjectDraft>,
	/// Whether an objective lists its older check-ins.
	pub show_all: bool,
	/// The milestone typed into an objective's page.
	pub new_milestone: String,
	/// An objective's numbers as typed; saved whenever they parse.
	pub baseline: String,
	pub target: String,
	pub check_in: String,
	pub check_in_note: String,
	/// The rule for the measurement an objective is measured by, as typed.
	/// Saved whenever there is enough to go on.
	pub rule: Option<RuleForm>,
	/// A project's summary, as written.
	pub project_summary: text_editor::Content,
	/// A project's directory as typed; blank means none.
	pub directory: String,
	/// Whether the title is being typed into, rather than shown.
	pub editing_title: bool,
	/// Whether the color controls under the kind chip are open.
	pub color_menu: bool,
	/// The area's or project's color as given to the color controls: a
	/// palette ID, a `#RRGGBB` color, or blank for none.
	pub color_input: String,
	/// Whether the menu of less common actions is open.
	pub more_menu: bool,
	/// Whether removing what is open is waiting for a yes.
	pub confirm_remove: bool,
	/// The ID of its title box, which differs between an area's page and the
	/// panel beside it.
	pub title_id: &'static str,
}

impl Open {
	fn new(state: &State, selection: Selection, back: Vec<Selection>) -> Self {
		let projects = &state.config.projects;
		let mut open = Self {
			selection,
			back,
			name: String::new(),
			name_error: None,
			summary: text_editor::Content::new(),
			vision: text_editor::Content::new(),
			vision_mode: VisionMode::Folded,
			goal_summary: text_editor::Content::new(),
			goal_why: text_editor::Content::new(),
			new_goal: String::new(),
			new_objective: String::new(),
			new_structure: Structure::Unstructured,
			new_rule: None,
			new_objective_error: None,
			new_project: String::new(),
			adding_goal: false,
			adding_project: false,
			adding_objective: false,
			adding_objective_to: None,
			adding_project_to: None,
			new_project_error: None,
			new_projects: HashMap::new(),
			show_all: false,
			new_milestone: String::new(),
			baseline: String::new(),
			target: String::new(),
			check_in: String::new(),
			check_in_note: String::new(),
			rule: None,
			project_summary: text_editor::Content::new(),
			directory: String::new(),
			editing_title: false,
			color_menu: false,
			color_input: String::new(),
			more_menu: false,
			confirm_remove: false,
			title_id: if state.life.in_beside {
				BESIDE_TITLE_ID
			} else {
				TITLE_ID
			},
		};
		match selection {
			Selection::Area(id) => {
				if let Some(area) = projects.area(id) {
					open.name = area.name.clone();
					open.color_input = color_input(area.color);
					open.summary = text_editor::Content::with_text(&area.summary);
					open.vision = text_editor::Content::with_text(&area.vision);
				}
			}
			Selection::Objective(id) => {
				if let Some((_, objective)) = projects.find_objective(id) {
					open.baseline = objective.baseline.map(format_number).unwrap_or_default();
					open.target = objective.target.map(format_number).unwrap_or_default();
				}
				open.rule = rule_form(state, id);
			}
			Selection::Project(id) => {
				if let Some(project) = projects.get(id) {
					open.name = project.name.clone();
					open.color_input = color_input(project.color);
					open.project_summary = text_editor::Content::with_text(&project.summary);
					open.directory = project
						.directory
						.as_ref()
						.map(|directory| directory.display().to_string())
						.unwrap_or_default();
				}
			}
			Selection::Goal(id) => {
				if let Some((_, goal)) = projects.find_goal(id) {
					open.goal_summary = text_editor::Content::with_text(&goal.description);
					open.goal_why = text_editor::Content::with_text(&goal.why);
				}
			}
		}
		open
	}

	/// Whether the box for a new objective of this goal is shown.
	fn is_adding_to(&self, goal: u64) -> bool {
		self.adding_objective_to == Some(goal)
			|| (self.adding_objective && self.selection == Selection::Goal(goal))
	}

	/// What the new objective would be called, or what it still needs.
	fn new_objective_name(&self) -> Result<String, &'static str> {
		let typed = self.new_objective.trim();
		if self.new_structure == Structure::Unstructured {
			return if typed.is_empty() {
				Err("Give it a name")
			} else {
				Ok(typed.to_owned())
			};
		}
		let rule = self.new_rule.as_ref().ok_or("Choose a measurement")?;
		rule.finish()?;
		if typed.is_empty() {
			return rule.name().ok_or("Give it a name");
		}
		Ok(typed.to_owned())
	}

	/// Whether pressing Add would make an objective.
	pub fn can_add_objective(&self) -> bool {
		self.new_objective_name().is_ok()
	}

	/// Puts the box for a new objective back to how it starts.
	fn clear_new_objective(&mut self) {
		self.new_objective.clear();
		self.new_structure = Structure::Unstructured;
		self.new_rule = None;
		self.new_objective_error = None;
	}
}

/// A color as the color controls take it.
fn color_input(color: Option<crate::hex::HexColor>) -> String {
	color.map(|color| color.to_string()).unwrap_or_default()
}

/// The ID of the title box of what is open, focused when it is clicked.
pub const TITLE_ID: &str = "life-title";
/// The same, in the side panel beside an area's page.
pub const BESIDE_TITLE_ID: &str = "life-beside-title";

/// A number as typed back into a box: no needless `.0`.
pub fn format_number(value: f64) -> String {
	zenosyne_core::habits::format_amount(value)
}

/// A measured number to start from, without the digits nobody would type.
fn format_rounded(value: f64) -> String {
	format_number((value * 10.0).round() / 10.0)
}

fn parse_number(text: &str) -> Option<f64> {
	text.trim()
		.replace(',', ".")
		.parse::<f64>()
		.ok()
		.filter(|v| v.is_finite())
}

#[derive(Debug, Clone)]
pub enum Action {
	ShowPage(Page),
	/// Show the box for adding to a list, or put it away.
	ToggleAdd(Adding),
	/// The life-area box on the Areas page changed.
	NewName(String),
	CopyName(String),
	Add,
	/// Open an area in place of the list of areas, or anything else in the
	/// side panel, remembering what was open before.
	Open(Selection),
	/// Open a goal, objective or project picked from the area's page in the
	/// side panel, leaving the area's page as it is.
	OpenBeside(Selection),
	/// Do something in the side panel beside the area's page.
	Beside(Box<Action>),
	/// Open a habit picked from the area's page beside it, as its page on the
	/// Habits tab.
	OpenHabit(String),
	/// Close the habit open beside the area's page.
	CloseHabit,
	/// Go back to what was open before.
	Back,
	Close,
	/// An area card was pressed, which may start dragging it.
	AreaPressed(u64),
	/// The pointer reached an area card.
	AreaEntered(u64),
	AreaExited(u64),
	/// The pointer was let go over an area card.
	AreaReleased(u64),
	/// The pointer left the list of areas, so a drag would drop nowhere.
	AreasExited,
	/// The pointer was let go anywhere, ending any drag.
	DragEnded,

	// What is open: an area or a project.
	Rename(String),
	Color(Option<Color>),
	/// The color controls picked a palette ID, a `#RRGGBB` color, or blank
	/// for none.
	ColorInput(String),
	ColorMenu,
	CloseColorMenu,
	/// Start typing into the title of what is open.
	EditTitle,
	/// Stop typing into the title, unless what is typed cannot be kept.
	FinishTitle,
	/// Open the menu of less common actions, or close it.
	MoreMenu,
	CloseMoreMenu,
	Remove,
	ConfirmRemove,
	CancelRemove,

	// An area.
	SummaryEdited(text_editor::Action),
	VisionMode(VisionMode),
	VisionEdited(text_editor::Action),
	NewGoal(String),
	AddGoal,
	/// Only list the goals with this progress.
	GoalFilter(Status),
	/// List an objective's older check-ins, or stop.
	ShowAll,
	/// The project typed into the page of an area with no goals.
	NewAreaProject(String),
	AddAreaProject,
	/// The project typed under a goal.
	NewProject(u64, String),
	AddProject(u64),
	MoveProject(u64, u64),
	MoveHabit(String, u64),
	ProjectGoal(u64, u64),
	HabitGoal(String, u64),

	// A goal.
	GoalName(u64, String),
	/// The summary box on the open goal's page was typed into.
	GoalSummaryEdited(text_editor::Action),
	/// The why-it-matters box on the open goal's page was typed into.
	GoalWhyEdited(text_editor::Action),
	GoalStatus(u64, Status),
	/// The objective box on a goal's page, or its card, changed.
	NewObjective(String),
	/// Which kind of objective the new one is.
	NewStructure(Structure),
	/// Have the new objective of this goal measured by a measurement.
	NewMeasured(u64, Box<Metric>),
	NewMeasuredKnown(u64, Box<Metric>, Option<f64>),
	NewRule(RuleEdit),
	AddObjective,

	// An objective.
	ObjectiveName(u64, String),
	ObjectiveDescription(u64, String),
	/// Put an objective under another goal of its area.
	ObjectiveGoal(u64, u64),
	ObjectiveStatus(u64, Status),
	Focus(u64, bool),
	/// A start date as `YYYY-MM-DD`, or blank for none.
	Start(u64, String),
	Due(u64, String),
	DueBy(u64, Horizon),
	Measure(u64, Measure),
	Baseline(String),
	Target(String),
	Unit(u64, String),
	CheckInValue(String),
	CheckInNote(String),
	/// Record what is typed as today's check-in on the open objective, or as
	/// a reading of what it is measured by.
	CheckIn,
	RemoveCheckIn(u64, NaiveDate),
	/// Have the open objective measured by a metric.
	Metric(u64, Box<Metric>),
	/// The last value of the metric just chosen, which it starts from.
	MetricKnown(u64, Box<Metric>, Option<f64>),
	Rule(u64, RuleEdit),
	/// Turn an objective whose number is checked in by hand into one with a
	/// measurement of its own.
	MakeMeasurement(u64),
	NewMilestone(String),
	AddMilestone,
	ToggleMilestone(u64, u64),
	RemoveMilestone(u64, u64),
	/// Have an objective carried out by an existing habit.
	AddHabit(u64, String),
	RemoveHabit(u64, String),
	LinkProject(u64, u64),
	UnlinkProject(u64, u64),

	// A project.
	/// The summary box on the open project's page was typed into.
	ProjectSummaryEdited(text_editor::Action),
	ProjectDirectory(String),

	// The weekly review.
	ReviewEdited(text_editor::Action),
	ReviewCheckInValue(u64, String),
	ReviewCheckIn(u64),
	FinishReview,
}

pub fn today() -> NaiveDate {
	crate::clock::now().date_naive()
}

/// The first day of the week `today` is in.
pub fn week_start(state: &State, today: NaiveDate) -> NaiveDate {
	state.config.calendar.first_day_of_week.week_start(today)
}

/// The week the Review page is about: this one.
pub fn review_week(state: &State) -> NaiveDate {
	week_start(state, today())
}

/// Whether a page of the tab has something waiting for it today.
pub fn needs_attention(state: &State, page: Page) -> bool {
	state
		.config
		.projects
		.needs_attention(page, today(), review_week(state))
}

/// Opens the review of this week in the editor, unless it already is.
fn prepare_review(state: &mut State) {
	let week = review_week(state);
	if state.life.review.week == Some(week) {
		return;
	}
	let reflection = state
		.config
		.projects
		.review(week)
		.map(|review| review.reflection.clone())
		.unwrap_or_default();
	state.life.review = ReviewDraft {
		week: Some(week),
		reflection: text_editor::Content::with_text(&reflection),
		check_ins: HashMap::new(),
	};
}

/// Lets go of a dragged area card where it was last over, if anywhere.
fn drop_area(state: &mut State, drag: AreaDrag) -> Task<Message> {
	let Some(over) = drag.over else {
		return Task::none();
	};
	state.config.projects.move_area(drag.id, over);
	queue_save(state)
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	state.config.projects.ensure_personal_area();
	let objectives_migrated = state.config.projects.migrate_objective_goals();
	if state
		.config
		.projects
		.migrate_item_goals(&state.habits.library.habits)
		|| objectives_migrated
	{
		let _ = queue_save(state);
	}

	let before = selected(state);
	let task = match action {
		Action::Beside(action) => match *action {
			// An area always opens in the main window.
			Action::Open(Selection::Area(id)) => run(state, Action::Open(Selection::Area(id))),
			// A habit takes the place of what is beside the area.
			Action::OpenHabit(id) => run(state, Action::OpenHabit(id)),
			action => {
				if state.life.beside.is_none() {
					return Task::none();
				}
				std::mem::swap(&mut state.life.open, &mut state.life.beside);
				state.life.in_beside = true;
				let task = run(state, action);
				state.life.in_beside = false;
				std::mem::swap(&mut state.life.open, &mut state.life.beside);
				task
			}
		},
		action => run(state, action),
	};
	// An area's page takes the place of the list on the Areas page.
	if matches!(selected(state), Some(Selection::Area(_))) {
		state.life.page = Page::Areas;
	}
	// The panel beside belongs to the area's page it was opened from.
	if selected(state) != before || !matches!(before, Some(Selection::Area(_))) {
		state.life.beside = None;
		close_habit(state);
	}
	if state
		.life
		.beside
		.as_ref()
		.is_some_and(|beside| !beside.selection.exists(&state.config.projects))
	{
		state.life.beside = None;
	}
	task
}

/// Closes the habit open beside the area's page, and with it its page on the
/// Habits tab, which it was.
pub(crate) fn close_habit(state: &mut State) {
	let Some(id) = state.life.beside_habit.take() else {
		return;
	};
	if state.habits.selected.as_deref() == Some(id.as_str()) {
		let _ = crate::habits::update(state, crate::habits::Action::Close);
	}
}

/// Carries out `action` against what is in `state.life.open`.
fn run(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Beside(action) => run(state, *action),
		Action::ShowPage(page) => {
			if page != state.life.page && matches!(selected(state), Some(Selection::Area(_))) {
				state.life.open = None;
			}
			state.life.page = page;
			if page == Page::Review {
				prepare_review(state);
			}
			Task::none()
		}

		Action::ToggleAdd(Adding::Area) => {
			let life = &mut state.life;
			life.adding_area = !life.adding_area;
			if !life.adding_area {
				life.new_name.clear();
				life.add_error = None;
				return Task::none();
			}
			iced::widget::operation::focus(iced::widget::Id::new(Adding::Area.input_id()))
		}

		Action::ToggleAdd(adding) => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			if let Adding::ObjectiveOf(goal) = adding {
				open.clear_new_objective();
				if open.adding_objective_to.take() == Some(goal) {
					return Task::none();
				}
				open.adding_objective_to = Some(goal);
				return iced::widget::operation::focus(iced::widget::Id::new(adding.input_id()));
			}
			if let Adding::ProjectOf(goal) = adding {
				open.new_projects.remove(&goal);
				if open.adding_project_to.take() == Some(goal) {
					return Task::none();
				}
				open.adding_project_to = Some(goal);
				return iced::widget::operation::focus(iced::widget::Id::new(adding.input_id()));
			}
			let (shown, typed) = match (adding, open.selection) {
				// Other has no goals.
				(Adding::Goal, Selection::Area(id)) if id != OTHER_AREA => {
					(&mut open.adding_goal, &mut open.new_goal)
				}
				(Adding::Project, Selection::Area(_)) => {
					open.new_project_error = None;
					(&mut open.adding_project, &mut open.new_project)
				}
				(Adding::Objective, Selection::Goal(_)) => {
					(&mut open.adding_objective, &mut open.new_objective)
				}
				_ => return Task::none(),
			};
			*shown = !*shown;
			if !*shown {
				typed.clear();
				if adding == Adding::Objective {
					open.clear_new_objective();
				}
				return Task::none();
			}
			iced::widget::operation::focus(iced::widget::Id::new(adding.input_id()))
		}

		Action::NewName(name) => {
			state.life.new_name = name;
			state.life.add_error = None;
			Task::none()
		}

		Action::Add => {
			match state
				.config
				.projects
				.clean_area_name(&state.life.new_name, None)
			{
				Ok(name) => {
					let id = state.config.projects.add_area(name);
					state.life.new_name.clear();
					state.life.add_error = None;
					state.life.adding_area = false;
					open(state, Selection::Area(id), false);
					queue_save(state)
				}
				Err(error) => {
					state.life.add_error = Some(error);
					Task::none()
				}
			}
		}

		Action::Open(selection) => {
			open(state, selection, true);
			Task::none()
		}

		Action::OpenBeside(selection) => {
			let Some(Selection::Area(_)) = selected(state) else {
				return Task::none();
			};
			close_habit(state);
			if !selection.exists(&state.config.projects)
				|| state
					.life
					.beside
					.as_ref()
					.is_some_and(|beside| beside.selection == selection)
			{
				return Task::none();
			}
			let mut beside = Open::new(state, selection, Vec::new());
			beside.title_id = BESIDE_TITLE_ID;
			state.life.beside = Some(beside);
			Task::none()
		}

		Action::OpenHabit(id) => {
			let Some(Selection::Area(_)) = selected(state) else {
				// Away from an area's page, it opens on the Habits tab.
				if state.habits.library.habit(&id).is_none() {
					return Task::none();
				}
				let _ = crate::habits::update(state, crate::habits::Action::Open(id));
				return Task::done(Message::Navigation(
					crate::app::NavigationMessage::ScreenSelected(crate::app::Screen::Habits),
				));
			};
			if state.habits.library.habit(&id).is_none()
				|| (state.life.beside_habit.as_ref() == Some(&id)
					&& state.habits.selected.as_ref() == Some(&id))
			{
				return Task::none();
			}
			state.life.beside = None;
			state.life.beside_habit = Some(id.clone());
			// Its calendar events are fetched when the Habits tab opens, which
			// may not have happened yet.
			let refresh = if state.habits.loaded {
				Task::none()
			} else {
				Task::done(Message::Habits(crate::habits::Action::Refresh))
			};
			let open = crate::habits::update(state, crate::habits::Action::Open(id));
			Task::batch([open, refresh])
		}

		Action::CloseHabit => {
			close_habit(state);
			Task::none()
		}

		Action::Back => {
			let Some(open_now) = state.life.open.take() else {
				return Task::none();
			};
			let mut back = open_now.back;
			while let Some(previous) = back.pop() {
				if previous.exists(&state.config.projects) {
					state.life.open = Some(Open::new(state, previous, back));
					return Task::none();
				}
			}
			Task::none()
		}

		Action::Close => {
			state.life.open = None;
			Task::none()
		}

		Action::AreaPressed(id) => {
			state.life.pressed = Some(id);
			state.life.dragging = Some(AreaDrag {
				id,
				over: None,
				moved: false,
			});
			Task::none()
		}

		Action::AreaEntered(id) => {
			state.life.hovered = Some(id);
			if let Some(drag) = &mut state.life.dragging {
				if drag.id == id {
					drag.over = None;
				} else {
					drag.over = Some(id);
					drag.moved = true;
				}
			}
			Task::none()
		}

		Action::AreaExited(id) => {
			if state.life.hovered == Some(id) {
				state.life.hovered = None;
			}
			Task::none()
		}

		Action::AreasExited => {
			if let Some(drag) = &mut state.life.dragging {
				drag.over = None;
			}
			Task::none()
		}

		Action::AreaReleased(id) => {
			let drag = state.life.dragging.take();
			let pressed = state.life.pressed.take();
			match drag {
				Some(drag) if drag.moved => drop_area(state, drag),
				Some(_) | None if pressed == Some(id) => {
					open(state, Selection::Area(id), true);
					Task::none()
				}
				_ => Task::none(),
			}
		}

		Action::DragEnded => match state.life.dragging.take() {
			Some(drag) if drag.moved => {
				state.life.pressed = None;
				drop_area(state, drag)
			}
			_ => Task::none(),
		},

		Action::Rename(_)
		| Action::EditTitle
		| Action::ColorInput(_)
		| Action::Color(_)
		| Action::ColorMenu
		| Action::Remove
		| Action::SummaryEdited(_)
		| Action::VisionMode(_)
		| Action::VisionEdited(_)
		| Action::AddGoal
			if selected(state) == Some(Selection::Area(OTHER_AREA)) =>
		{
			Task::none()
		}

		Action::Rename(name) => rename(state, name),

		Action::ColorInput(input) => {
			let color = crate::calendar::colors::resolve(&input);
			let task = run(state, Action::Color(color));
			if let Some(open) = &mut state.life.open {
				open.color_input = input;
			}
			task
		}

		Action::ColorMenu => {
			if let Some(open) = &mut state.life.open {
				open.color_menu = !open.color_menu;
			}
			Task::none()
		}

		Action::CloseColorMenu => {
			if let Some(open) = &mut state.life.open {
				open.color_menu = false;
			}
			Task::none()
		}

		Action::MoreMenu => {
			if let Some(open) = &mut state.life.open {
				open.more_menu = !open.more_menu;
			}
			Task::none()
		}

		Action::CloseMoreMenu => {
			if let Some(open) = &mut state.life.open {
				open.more_menu = false;
			}
			Task::none()
		}
		Action::CopyName(name) => {
			if let Some(open) = &mut state.life.open {
				open.more_menu = false;
			}
			iced::clipboard::write(name)
		}

		Action::EditTitle => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			open.editing_title = true;
			iced::widget::operation::focus(iced::widget::Id::new(open.title_id))
		}

		Action::FinishTitle => {
			if let Some(open) = &mut state.life.open
				&& open.name_error.is_none()
			{
				open.editing_title = false;
			}
			Task::none()
		}

		Action::Color(color) => {
			if let Some(open) = &mut state.life.open {
				open.color_input = color_input(color.map(crate::hex::HexColor));
			}
			match selected(state) {
				Some(Selection::Area(id)) => {
					let Some(area) = state.config.projects.area_mut(id) else {
						return Task::none();
					};
					area.color = color.map(Into::into);
					queue_save(state)
				}
				Some(Selection::Project(id)) => {
					edit_project(state, id, |project| project.color = color.map(Into::into))
				}
				_ => Task::none(),
			}
		}

		Action::Remove => {
			if let Some(open) = &mut state.life.open {
				open.more_menu = false;
			}
			if let Some(Selection::Goal(id)) = selected(state)
				&& let Some((area, _)) = state.config.projects.find_goal(id)
				&& area.objectives_of(id).next().is_some()
			{
				return Task::none();
			}
			if let Some(open) = &mut state.life.open
				&& open.selection != Selection::Area(PERSONAL_AREA)
			{
				open.confirm_remove = true;
			}
			Task::none()
		}

		Action::CancelRemove => {
			if let Some(open) = &mut state.life.open {
				open.confirm_remove = false;
			}
			Task::none()
		}

		Action::ConfirmRemove => {
			let Some(open_now) = state.life.open.take() else {
				return Task::none();
			};
			if !open_now.confirm_remove {
				state.life.open = Some(open_now);
				return Task::none();
			}
			let rules = kept_rules(state);
			let projects = &mut state.config.projects;
			let mut habits_moved = false;
			match open_now.selection {
				// What was in it becomes unassigned.
				Selection::Area(id) => {
					projects.remove_area(id);
					for habit in &mut state.habits.library.habits {
						if id != PERSONAL_AREA && habit.area == id {
							habit.area = OTHER_AREA;
							projects.set_habit_goal(&habit.id, None);
							habits_moved = true;
						}
					}
				}
				Selection::Goal(id) => {
					if !projects.remove_goal(id) {
						state.life.open = Some(open_now);
						return Task::none();
					}
				}
				Selection::Objective(id) => {
					for area in &mut projects.areas {
						area.objectives.retain(|objective| objective.id != id);
					}
				}
				Selection::Project(id) => {
					projects.remove(id);
					for area in &mut projects.areas {
						for objective in &mut area.objectives {
							objective.projects.retain(|p| *p != id);
						}
					}
				}
			}
			// Step back to whatever is left of where it was opened from.
			let mut back = open_now.back;
			while let Some(previous) = back.pop() {
				if previous.exists(&state.config.projects) {
					state.life.open = Some(Open::new(state, previous, back));
					break;
				}
			}
			// A rule goes with the objective it was for.
			let left = kept_rules(state);
			let gone = rules.into_iter().filter(|rule| !left.contains(rule));
			let dropped = crate::metrics::drop_rules(state, gone);
			let saved = Task::batch([queue_save(state), dropped]);
			if habits_moved {
				Task::batch([saved, crate::habits::persist(state)])
			} else {
				saved
			}
		}

		Action::SummaryEdited(action) => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Area(id) = open.selection else {
				return Task::none();
			};
			let is_edit = action.is_edit();
			open.summary.perform(action);
			if !is_edit {
				return Task::none();
			}
			let summary = open.summary.text();
			let Some(area) = state.config.projects.area_mut(id) else {
				return Task::none();
			};
			area.summary = summary;
			queue_save(state)
		}

		Action::VisionMode(mode) => {
			if let Some(open) = &mut state.life.open {
				open.vision_mode = mode;
			}
			Task::none()
		}

		Action::VisionEdited(action) => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Area(id) = open.selection else {
				return Task::none();
			};
			let is_edit = action.is_edit();
			open.vision.perform(action);
			if !is_edit {
				return Task::none();
			}
			let vision = open.vision.text();
			let Some(area) = state.config.projects.area_mut(id) else {
				return Task::none();
			};
			area.vision = vision;
			queue_save(state)
		}

		Action::NewGoal(name) => {
			if let Some(open) = &mut state.life.open {
				open.new_goal = name;
			}
			Task::none()
		}

		Action::AddGoal => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Area(area) = open.selection else {
				return Task::none();
			};
			let name = open.new_goal.trim().to_owned();
			if name.is_empty() {
				return Task::none();
			}
			open.new_goal.clear();
			open.adding_goal = false;
			state.config.projects.add_goal(area, name);
			// A new goal is active, so it is listed.
			state.life.goal_filter = Status::Active;
			queue_save(state)
		}

		Action::GoalFilter(status) => {
			state.life.goal_filter = status;
			Task::none()
		}

		Action::ShowAll => {
			if let Some(open) = &mut state.life.open {
				open.show_all = !open.show_all;
			}
			Task::none()
		}

		Action::NewAreaProject(name) => {
			if let Some(open) = &mut state.life.open {
				open.new_project = name;
				open.new_project_error = None;
			}
			Task::none()
		}

		Action::AddAreaProject => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Area(area) = open.selection else {
				return Task::none();
			};
			match state.config.projects.clean_name(&open.new_project, None) {
				Ok(name) => {
					let id = state.config.projects.add(name);
					if let Some(project) =
						state.config.projects.items.iter_mut().find(|p| p.id == id)
					{
						project.area = area;
					}
					open.new_project.clear();
					open.new_project_error = None;
					open.adding_project = false;
					queue_save(state)
				}
				Err(error) => {
					open.new_project_error = Some(error);
					Task::none()
				}
			}
		}

		Action::NewProject(goal, name) => {
			if let Some(open) = &mut state.life.open {
				open.new_projects
					.insert(goal, ProjectDraft { name, error: None });
			}
			Task::none()
		}

		Action::AddProject(goal) => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let projects = &mut state.config.projects;
			let Some((area, _)) = projects.find_goal(goal) else {
				return Task::none();
			};
			let area = area.id;
			if !matches!(open.selection, Selection::Area(id) if id == area)
				&& open.selection != Selection::Goal(goal)
			{
				return Task::none();
			}
			let draft = open.new_projects.entry(goal).or_default();
			match projects.clean_name(&draft.name, None) {
				Ok(name) => {
					let id = projects.add(name);
					if let Some(project) = projects.items.iter_mut().find(|p| p.id == id) {
						project.area = area;
					}
					projects.set_project_goal(id, Some(goal));
					open.new_projects.remove(&goal);
					open.adding_project_to = None;
					queue_save(state)
				}
				Err(error) => {
					draft.error = Some(error);
					Task::none()
				}
			}
		}

		Action::MoveProject(project, area) => {
			if state.config.projects.area(area).is_none() {
				return Task::none();
			}
			move_project(state, project, area, None)
		}

		Action::ProjectGoal(project, goal) => {
			let Some((area, _)) = state.config.projects.find_goal(goal) else {
				return Task::none();
			};
			move_project(state, project, area.id, Some(goal))
		}

		Action::MoveHabit(id, area) => {
			if state.config.projects.area(area).is_none() {
				return Task::none();
			}
			if assign_habit(state, &id, area, None) {
				crate::habits::persist(state)
			} else {
				Task::none()
			}
		}

		Action::HabitGoal(id, goal) => {
			if set_habit_goal(state, &id, goal) {
				crate::habits::persist(state)
			} else {
				Task::none()
			}
		}

		Action::GoalName(goal, name) => edit_goal(state, goal, |goal| goal.name = name),
		Action::GoalSummaryEdited(action) => edit_goal_text(state, action, |open| {
			(&mut open.goal_summary, |goal, text| goal.description = text)
		}),
		Action::GoalWhyEdited(action) => edit_goal_text(state, action, |open| {
			(&mut open.goal_why, |goal, text| goal.why = text)
		}),
		Action::GoalStatus(goal, status) => edit_goal(state, goal, |goal| goal.status = status),

		Action::NewObjective(name) => {
			if let Some(open) = &mut state.life.open {
				open.new_objective = name;
				open.new_objective_error = None;
			}
			Task::none()
		}

		Action::NewStructure(structure) => {
			if let Some(open) = &mut state.life.open {
				open.new_structure = structure;
				open.new_objective_error = None;
			}
			Task::none()
		}

		Action::NewMeasured(goal, metric) => {
			let chosen = metric.clone();
			crate::metrics::latest(state, &metric, move |latest| {
				Message::Life(Action::NewMeasuredKnown(goal, chosen.clone(), latest))
			})
		}

		Action::NewMeasuredKnown(goal, metric, latest) => {
			let Some(open) = open_adding(state, goal) else {
				return Task::none();
			};
			let form = TargetForm::new(&metric);
			let started_at = metrics::objectives::started_at(&metric, latest, form.target())
				.map(format_rounded)
				.unwrap_or_default();
			match &mut open.new_rule {
				Some(rule) => rule.change_measurement(form, started_at),
				None => open.new_rule = Some(RuleForm::new(form, started_at, today())),
			}
			open.new_objective_error = None;
			Task::none()
		}

		Action::NewRule(edit) => {
			if let Some(open) = &mut state.life.open {
				open.new_objective_error = None;
				if let Some(rule) = &mut open.new_rule {
					rule.change(edit, today());
				}
			}
			Task::none()
		}

		Action::AddObjective => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let name = match open.new_objective_name() {
				Ok(name) => name,
				Err(missing) => {
					// Nothing at all was typed for a plain one.
					open.new_objective_error =
						(open.new_structure == Structure::Structured).then_some(missing);
					return Task::none();
				}
			};
			let goal = match open.selection {
				Selection::Goal(goal) => Some(goal),
				Selection::Area(_) => open.adding_objective_to,
				_ => None,
			};
			let Some(goal) = goal else {
				return Task::none();
			};
			let Some((area, _)) = state.config.projects.find_goal(goal) else {
				return Task::none();
			};
			let area = area.id;
			let rule = (open.new_structure == Structure::Structured)
				.then(|| open.new_rule.as_ref()?.finish().ok())
				.flatten();
			open.clear_new_objective();
			open.adding_objective = false;
			let from_card = open.adding_objective_to.take().is_some();
			let today = today();
			if let Some(id) = state.config.projects.add_objective(area, goal, name)
				&& let Some(objective) = state.config.projects.objective_mut(id)
			{
				// Pace is measured from the day it was set.
				objective.start = Some(today);
				if let Some(rule) = &rule {
					objective.measure_by(rule, today);
				}
				let kept = match rule {
					Some(rule) => crate::metrics::keep_rule(state, rule),
					None => Task::none(),
				};
				// The rest, such as when it is due, is filled in on its page.
				if from_card {
					let _ = run(state, Action::OpenBeside(Selection::Objective(id)));
				}
				return Task::batch([kept, queue_save(state)]);
			}
			queue_save(state)
		}

		Action::ObjectiveName(id, name) => edit_objective(state, id, |o| o.name = name),
		Action::ObjectiveDescription(id, description) => {
			edit_objective(state, id, |o| o.description = description)
		}
		Action::ObjectiveGoal(id, goal) => {
			let Some((area, _)) = state.config.projects.find_objective(id) else {
				return Task::none();
			};
			if area.goal(goal).is_none() {
				return Task::none();
			}
			edit_objective(state, id, |o| o.goal = goal)
		}
		Action::ObjectiveStatus(id, status) => edit_objective(state, id, |o| {
			o.status = status;
			// Done or set aside is not something to focus on this week.
			if status != Status::Active {
				o.focus = false;
			}
		}),
		Action::Focus(id, focus) => edit_objective(state, id, |o| o.focus = focus),

		Action::Start(id, date) => {
			let date = NaiveDate::parse_from_str(date.get(..10).unwrap_or(""), "%Y-%m-%d").ok();
			edit_objective(state, id, |o| o.start = date)
		}

		Action::Due(id, date) => {
			let date = NaiveDate::parse_from_str(date.get(..10).unwrap_or(""), "%Y-%m-%d").ok();
			edit_objective(state, id, |o| o.due = date)
		}

		Action::DueBy(id, horizon) => {
			let today = today();
			let due = horizon.end(today, week_start(state, today));
			edit_objective(state, id, |o| {
				o.due = Some(due);
				o.start.get_or_insert(today);
			})
		}

		Action::Measure(id, measure) => edit_objective(state, id, |o| o.measure = measure),

		Action::Baseline(text) => {
			let Some((id, value)) = typed_number(state, text, |open| &mut open.baseline) else {
				return Task::none();
			};
			edit_objective(state, id, |o| o.baseline = value)
		}

		Action::Target(text) => {
			let Some((id, value)) = typed_number(state, text, |open| &mut open.target) else {
				return Task::none();
			};
			edit_objective(state, id, |o| o.target = value)
		}

		Action::Unit(id, unit) => edit_objective(state, id, |o| o.unit = unit),

		Action::CheckInValue(value) => {
			if let Some(open) = &mut state.life.open {
				open.check_in = value;
			}
			Task::none()
		}

		Action::CheckInNote(note) => {
			if let Some(open) = &mut state.life.open {
				open.check_in_note = note;
			}
			Task::none()
		}

		Action::CheckIn => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Objective(id) = open.selection else {
				return Task::none();
			};
			let Some(value) = parse_number(&open.check_in) else {
				return Task::none();
			};
			let note = open.check_in_note.trim().to_owned();
			open.check_in.clear();
			open.check_in_note.clear();
			check_in(state, id, value, note)
		}

		Action::Metric(id, metric) => {
			let chosen = metric.clone();
			crate::metrics::latest(state, &metric, move |latest| {
				Message::Life(Action::MetricKnown(id, chosen.clone(), latest))
			})
		}

		Action::MetricKnown(id, metric, latest) => {
			let Some((_, objective)) = state.config.projects.find_objective(id) else {
				return Task::none();
			};
			let rule = (objective.rule.as_deref()).and_then(|rule| state.metrics.rule(rule));
			let same = rule
				.filter(|rule| *rule.measurement() == metric.key)
				.map(|rule| RuleForm::edit(rule, Some(&metric)));
			let (form, started_at) = objective.propose(rule, &metric, latest);
			let started_at = started_at.map(format_rounded).unwrap_or_default();
			let Some(open) = open_objective(state, id) else {
				return Task::none();
			};
			match (&mut open.rule, same) {
				(open, Some(same)) => *open = Some(same),
				(Some(rule), None) => rule.change_measurement(form, started_at),
				(open, None) => *open = Some(RuleForm::new(form, started_at, today())),
			}
			save_rule(state, id)
		}

		Action::Rule(id, edit) => {
			if let Some(form) = open_objective(state, id).and_then(|open| open.rule.as_mut()) {
				form.change(edit, today());
			}
			save_rule(state, id)
		}

		Action::MakeMeasurement(id) => {
			let today = today();
			let Some(objective) = state.config.projects.objective_mut(id) else {
				return Task::none();
			};
			let Some((definition, readings, rule)) = objective.as_measurement(today) else {
				return Task::none();
			};
			objective.measure_by(&rule, today);
			let metric = definition.metric();
			if let Some(open) = open_objective(state, id) {
				open.rule = Some(RuleForm::edit(&rule, Some(&metric)));
			}
			let current = &mut state.metrics.current;
			current.catalog.push(metric);
			current.rules.insert(rule.id.clone(), rule.clone());
			let written = crate::metrics::write(state, move |store| {
				store.put_measurement(&definition, &readings, &rule)
			});
			Task::batch([written, queue_save(state)])
		}

		Action::RemoveCheckIn(id, date) => edit_objective(state, id, |o| {
			o.check_ins.retain(|check_in| check_in.date != date)
		}),

		Action::NewMilestone(name) => {
			if let Some(open) = &mut state.life.open {
				open.new_milestone = name;
			}
			Task::none()
		}

		Action::AddMilestone => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Objective(id) = open.selection else {
				return Task::none();
			};
			let name = open.new_milestone.trim().to_owned();
			if name.is_empty() {
				return Task::none();
			}
			open.new_milestone.clear();
			edit_objective(state, id, |o| {
				o.add_milestone(name);
			})
		}

		Action::ToggleMilestone(id, milestone) => edit_objective(state, id, |o| {
			if let Some(m) = o.milestones.iter_mut().find(|m| m.id == milestone) {
				m.done = !m.done;
			}
		}),

		Action::RemoveMilestone(id, milestone) => {
			edit_objective(state, id, |o| o.milestones.retain(|m| m.id != milestone))
		}

		Action::AddHabit(objective, habit) => {
			let Some((_, target)) = state.config.projects.find_objective(objective) else {
				return Task::none();
			};
			let goal = target.goal;
			if state.habits.library.habit(&habit).is_none() {
				return Task::none();
			}
			// A habit carries out one objective at a time.
			for area in &mut state.config.projects.areas {
				for o in &mut area.objectives {
					o.habits.retain(|h| *h != habit);
				}
			}
			let save = edit_objective(state, objective, |o| o.habits.push(habit.clone()));
			if set_habit_goal(state, &habit, goal) {
				Task::batch([save, crate::habits::persist(state)])
			} else {
				save
			}
		}

		Action::RemoveHabit(objective, habit) => {
			edit_objective(state, objective, |o| o.habits.retain(|h| *h != habit))
		}

		Action::LinkProject(objective, project) => {
			if state.config.projects.get(project).is_none() {
				return Task::none();
			}
			edit_objective(state, objective, |o| {
				if !o.projects.contains(&project) {
					o.projects.push(project);
				}
			})
		}

		Action::UnlinkProject(objective, project) => {
			edit_objective(state, objective, |o| o.projects.retain(|p| *p != project))
		}

		Action::ProjectSummaryEdited(action) => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Project(id) = open.selection else {
				return Task::none();
			};
			let is_edit = action.is_edit();
			open.project_summary.perform(action);
			if !is_edit {
				return Task::none();
			}
			let summary = open.project_summary.text();
			edit_project(state, id, |project| project.summary = summary)
		}

		Action::ProjectDirectory(directory) => {
			let Some(open) = &mut state.life.open else {
				return Task::none();
			};
			let Selection::Project(id) = open.selection else {
				return Task::none();
			};
			open.directory = directory;
			let trimmed = open.directory.trim();
			let directory = (!trimmed.is_empty()).then(|| std::path::PathBuf::from(trimmed));
			edit_project(state, id, |project| project.directory = directory)
		}

		Action::ReviewEdited(action) => {
			prepare_review(state);
			let is_edit = action.is_edit();
			state.life.review.reflection.perform(action);
			if !is_edit {
				return Task::none();
			}
			let week = review_week(state);
			let reflection = state.life.review.reflection.text();
			state.config.projects.review_mut(week).reflection = reflection;
			queue_save(state)
		}

		Action::ReviewCheckInValue(id, value) => {
			state.life.review.check_ins.insert(id, value);
			Task::none()
		}

		Action::ReviewCheckIn(id) => {
			let Some(value) = state
				.life
				.review
				.check_ins
				.get(&id)
				.and_then(|text| parse_number(text))
			else {
				return Task::none();
			};
			state.life.review.check_ins.remove(&id);
			check_in(state, id, value, String::new())
		}

		Action::FinishReview => {
			let week = review_week(state);
			let review = state.config.projects.review_mut(week);
			review.done = !review.done;
			queue_save(state)
		}
	}
}

fn selected(state: &State) -> Option<Selection> {
	state.life.open.as_ref().map(|open| open.selection)
}

fn move_project(state: &mut State, id: u64, area: u64, goal: Option<u64>) -> Task<Message> {
	let projects = &mut state.config.projects;
	let Some(project) = projects.items.iter_mut().find(|project| project.id == id) else {
		return Task::none();
	};
	if project.area == area && goal.is_none() {
		return Task::none();
	}
	project.area = area;
	projects.set_project_goal(id, goal);
	queue_save(state)
}

/// Updates the goal and area. Returns whether the habit record needs saving.
pub(crate) fn set_habit_goal(state: &mut State, id: &str, goal: u64) -> bool {
	let Some((area, _)) = state.config.projects.find_goal(goal) else {
		return false;
	};
	assign_habit(state, id, area.id, Some(goal))
}

fn assign_habit(state: &mut State, id: &str, area: u64, goal: Option<u64>) -> bool {
	let projects = &mut state.config.projects;
	let Some(habit) = state.habits.library.habit_mut(id) else {
		return false;
	};
	let moved = habit.area != area;
	let changed_area = projects.habit_area(habit) != area;
	if goal.is_none() && !changed_area {
		return false;
	}
	habit.area = area;
	let mut changed = projects.set_habit_goal(id, goal);
	if changed_area {
		for other in projects.areas.iter_mut().filter(|other| other.id != area) {
			for objective in &mut other.objectives {
				let before = objective.habits.len();
				objective.habits.retain(|habit| habit != id);
				changed |= objective.habits.len() != before;
			}
		}
	}
	if changed {
		let _ = queue_save(state);
	}
	moved
}

/// Opens `selection`, optionally preserving its back history. An area has
/// none: it is gone back from to the list of areas.
fn open(state: &mut State, selection: Selection, remember: bool) {
	if !selection.exists(&state.config.projects) {
		return;
	}
	let previous = state.life.open.take();
	if previous
		.as_ref()
		.is_some_and(|open| open.selection == selection)
	{
		state.life.open = previous;
		return;
	}
	let back = match previous {
		Some(previous) if remember && !matches!(selection, Selection::Area(_)) => {
			let mut back = previous.back;
			back.push(previous.selection);
			back
		}
		_ => Vec::new(),
	};
	state.life.open = Some(Open::new(state, selection, back));
}

/// Keeps what is typed into a number box, and returns the objective it is for
/// with the value to save, when it is blank or a number.
fn typed_number(
	state: &mut State,
	text: String,
	field: impl FnOnce(&mut Open) -> &mut String,
) -> Option<(u64, Option<f64>)> {
	let open = state.life.open.as_mut()?;
	let Selection::Objective(id) = open.selection else {
		return None;
	};
	let blank = text.trim().is_empty();
	let value = parse_number(&text);
	*field(open) = text;
	if blank {
		Some((id, None))
	} else {
		value.map(|value| (id, Some(value)))
	}
}

fn rename(state: &mut State, name: String) -> Task<Message> {
	let Some(open) = &mut state.life.open else {
		return Task::none();
	};
	open.name = name;
	match open.selection {
		Selection::Area(id) => match state.config.projects.clean_area_name(&open.name, Some(id)) {
			Ok(name) => {
				open.name_error = None;
				if let Some(area) = state.config.projects.area_mut(id)
					&& area.name != name
				{
					area.name = name;
					return queue_save(state);
				}
				Task::none()
			}
			Err(error) => {
				open.name_error = Some(error);
				Task::none()
			}
		},
		Selection::Project(id) => match state.config.projects.clean_name(&open.name, Some(id)) {
			Ok(name) => {
				open.name_error = None;
				edit_project(state, id, |project| project.name = name)
			}
			Err(error) => {
				open.name_error = Some(error);
				Task::none()
			}
		},
		_ => Task::none(),
	}
}

fn edit_goal(
	state: &mut State,
	goal: u64,
	change: impl FnOnce(&mut crate::config::Goal),
) -> Task<Message> {
	let Some(goal) = state.config.projects.goal_mut(goal) else {
		return Task::none();
	};
	let before = goal.clone();
	change(goal);
	if *goal == before {
		return Task::none();
	}
	queue_save(state)
}

/// Types into one of the open goal's boxes, picked by `field`, and saves
/// what it then holds into the goal.
fn edit_goal_text(
	state: &mut State,
	action: text_editor::Action,
	field: impl FnOnce(
		&mut Open,
	) -> (
		&mut text_editor::Content,
		fn(&mut crate::config::Goal, String),
	),
) -> Task<Message> {
	let Some(open) = &mut state.life.open else {
		return Task::none();
	};
	let Selection::Goal(id) = open.selection else {
		return Task::none();
	};
	let is_edit = action.is_edit();
	let (content, save) = field(open);
	content.perform(action);
	if !is_edit {
		return Task::none();
	}
	let text = content.text();
	edit_goal(state, id, |goal| save(goal, text))
}

/// Records `value` for today in the open objective, or where the number it is
/// measured by is kept.
fn check_in(state: &mut State, id: u64, value: f64, note: String) -> Task<Message> {
	let by_metric = (state.config.projects.find_objective(id))
		.is_some_and(|(_, objective)| objective.measure == Measure::Metric);
	if by_metric {
		return crate::metrics::write_down(state, id, value, note);
	}
	let today = today();
	edit_objective(state, id, |o| o.check_in(today, value, note))
}

fn edit_objective(
	state: &mut State,
	objective: u64,
	change: impl FnOnce(&mut crate::config::Objective),
) -> Task<Message> {
	let Some(objective) = state.config.projects.objective_mut(objective) else {
		return Task::none();
	};
	let before = objective.clone();
	change(objective);
	if *objective == before {
		return Task::none();
	}
	queue_save(state)
}

/// Changes a project and saves, keeping the list in order.
fn edit_project(
	state: &mut State,
	id: u64,
	change: impl FnOnce(&mut crate::config::Project),
) -> Task<Message> {
	let Some(project) = state.config.projects.items.iter_mut().find(|p| p.id == id) else {
		return Task::none();
	};
	let before = project.clone();
	change(project);
	if *project == before {
		return Task::none();
	}
	state.config.projects.sort();
	queue_save(state)
}

/// The panel showing objective `id`, whichever side it is on: a metric is
/// chosen from a list that answers later, when the panels may have changed
/// places.
fn open_objective(state: &mut State, id: u64) -> Option<&mut Open> {
	let life = &mut state.life;
	[life.open.as_mut(), life.beside.as_mut()]
		.into_iter()
		.flatten()
		.find(|open| open.selection == Selection::Objective(id))
}

/// The panel with the box for a new objective of `goal`, for the same reason.
fn open_adding(state: &mut State, goal: u64) -> Option<&mut Open> {
	let life = &mut state.life;
	[life.open.as_mut(), life.beside.as_mut()]
		.into_iter()
		.flatten()
		.find(|open| open.is_adding_to(goal))
}

/// Saves the rule typed for objective `id` once there is enough of it. Until
/// then the last whole one stands.
fn save_rule(state: &mut State, id: u64) -> Task<Message> {
	let Some(form) = open_objective(state, id).and_then(|open| open.rule.as_mut()) else {
		return Task::none();
	};
	let Ok(rule) = form.finish() else {
		return Task::none();
	};
	form.saved(&rule);
	let today = today();
	let named = edit_objective(state, id, |objective| objective.measure_by(&rule, today));
	if state.metrics.rule(&rule.id) == Some(&rule) {
		return named;
	}
	Task::batch([crate::metrics::keep_rule(state, rule), named])
}

/// The fields for the rule objective `id` has, if it has one.
fn rule_form(state: &State, id: u64) -> Option<RuleForm> {
	let (_, objective) = state.config.projects.find_objective(id)?;
	let rule = state.metrics.rule(objective.rule.as_deref()?)?;
	Some(RuleForm::edit(
		rule,
		state.metrics.metric(rule.measurement()),
	))
}

/// Fills in the rules of objectives that were opened before any rule was
/// read. One that is being edited stays as it is.
pub fn rules_read(state: &mut State) {
	for beside in [false, true] {
		let life = &state.life;
		let open = if beside { &life.beside } else { &life.open };
		let Some(Open {
			selection: Selection::Objective(id),
			rule: None,
			..
		}) = open
		else {
			continue;
		};
		let form = rule_form(state, *id);
		let life = &mut state.life;
		let open = if beside {
			&mut life.beside
		} else {
			&mut life.open
		};
		if let Some(open) = open {
			open.rule = form;
		}
	}
}

/// The rules objectives have, whether or not they are measured by them now.
fn kept_rules(state: &State) -> std::collections::BTreeSet<String> {
	metrics::rules::used(&state.config.projects)
		.into_iter()
		.map(str::to_owned)
		.collect()
}

/// A habit's strength, from 0 to 1, as of today.
pub fn habit_score(state: &State, habit: &str) -> Option<f64> {
	let today = state.habits.today();
	state
		.habits
		.computed(habit)
		.map(|computed| computed.score(today))
}

/// The open tasks filed under a project, each once.
pub fn project_tasks(state: &State, project: u64) -> Vec<&crate::calendar::Event> {
	use zenosyne_core::timeblocking::{TaskStatus, metadata, task_key, task_status};
	let mut seen = std::collections::HashSet::new();
	state
		.calendar
		.events
		.iter()
		.filter(|event| event.details.task_data.is_some())
		.filter(|event| task_status(event) == TaskStatus::Active)
		.filter(|event| metadata(event).projects.contains(&project))
		.filter(|event| seen.insert(task_key(event)))
		.collect()
}

#[cfg(test)]
mod tests {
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
				Action::ProjectSummaryEdited(text_editor::Action::Edit(text_editor::Edit::Insert(
					c,
				))),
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
}

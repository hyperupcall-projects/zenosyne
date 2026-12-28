//! What is moving: rows that were just ticked, leaves in the air, the page
//! that is sliding in and the Life tree in the navigation.
//!
//! [`before`] and [`after`] look at each message on its way through the update
//! loop, so features do not have to ask for any of this. What each moment
//! looks and sounds like is in [`zenosyne_core::motion`]; the widgets that
//! draw it, in [`crate::ui::motion`], ask for frames themselves only while
//! they have something left to draw.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zenosyne_core::motion::growth::{Growth, is_streak};
use zenosyne_core::motion::{self, Cue, Leaves};
use zenosyne_core::pomodoro::Phase;
use zenosyne_core::quick_menu::Page;

use crate::app::{
	CalendarMessage, CalendarView, EventDraftMessage, EventMessage, Message, NavigationMessage,
	Screen, State, TaskMessage,
};
use crate::audio::{Audio, Pcm, Play};
use crate::timeblocking::TaskStatus;
use crate::ui::bottom_navigation::Action as Editing;

/// Whether anything moves, from the Animations setting. Every button reads it,
/// so it is not handed down through each view.
static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn enabled() -> bool {
	ENABLED.load(Ordering::Relaxed)
}

/// Something that was just touched, and squashes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
	pub at: Instant,
	pub cue: Cue,
}

impl Mark {
	pub fn ends(self) -> Instant {
		self.at + self.cue.squash().1
	}
}

/// Leaves let go of at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
	/// Rises with each flight, so a window knows which it has seen.
	pub id: u64,
	pub at: Instant,
	pub leaves: Leaves,
	/// Nothing was clicked for it, so it belongs to the main window.
	pub ambient: bool,
}

/// The Life tree in the navigation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tree {
	/// The clusters open before the last change, and after it.
	pub from: usize,
	pub to: usize,
	/// When the last change shows: as the leaf that caused it lands.
	pub grown: Option<Instant>,
	/// When a leaf last landed, whether or not a cluster opened for it.
	pub landed: Option<Instant>,
}

/// A button of the navigation whose picture moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
	AgendaTasks,
	Plan,
	More,
	Clock,
	Life,
	Settings,
	/// A page that only the footer has a button for.
	Page(Page),
}

impl Nav {
	/// The button that moves when the footer opens `page`.
	pub fn of(page: Page) -> Self {
		match page {
			Page::MultiDay | Page::Week | Page::TwoWeeks | Page::Month | Page::Agenda => Self::Plan,
			Page::Timeline | Page::Tasks | Page::Toggle => Self::AgendaTasks,
			Page::Timer | Page::Clock | Page::Alarms => Self::Clock,
			Page::Life => Self::Life,
			Page::More => Self::More,
			Page::Settings => Self::Settings,
			_ => Self::Page(page),
		}
	}
}

/// How long after a tick the day can still turn out to be finished by it.
const SETTLING: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Motion {
	marks: HashMap<String, Mark>,
	flights: Vec<Flight>,
	next_flight: u64,
	pressed: Option<(Nav, Instant)>,
	pub tree: Tree,
	growth: Growth,
	/// The days around today, once for each workout and each goal reached.
	good_days: Vec<chrono::NaiveDate>,
	/// The day `growth` is about, so that a new day starts bare without a
	/// leaf falling.
	day: Option<chrono::NaiveDate>,
	dial: Option<Mark>,
	/// When something was last ticked without finishing the day.
	ticked: Option<Instant>,
	speaker: Speaker,
}

impl Motion {
	pub fn mark(&self, id: &str) -> Option<Mark> {
		self.marks.get(id).copied()
	}

	pub fn flights(&self) -> &[Flight] {
		&self.flights
	}

	/// When this button was pressed, if its picture is still moving.
	pub fn pressed(&self, nav: Nav) -> Option<Instant> {
		self.pressed
			.filter(|(pressed, _)| *pressed == nav)
			.map(|(_, at)| at)
	}

	pub fn dial(&self) -> Option<Mark> {
		self.dial
	}

	pub fn growth(&self) -> Growth {
		self.growth
	}

	pub fn set_good_days(&mut self, days: Vec<chrono::NaiveDate>) {
		self.good_days = days;
	}

	fn forget_finished(&mut self, now: Instant) {
		self.marks.retain(|_, mark| mark.ends() > now);
		self.dial = self.dial.filter(|mark| mark.ends() > now);
		self.flights
			.retain(|flight| flight.at + flight.leaves.length() > now);
		self.pressed = self.pressed.filter(|(_, at)| *at + motion::ICON > now);
	}

	fn show(&mut self, moment: &Moment, now: Instant) {
		let mark = Mark {
			at: now,
			cue: moment.cue,
		};
		if matches!(moment.cue, Cue::TimerStart | Cue::TimerEnd) {
			self.dial = Some(mark);
		}
		for id in &moment.ids {
			self.marks.insert(id.clone(), mark);
		}
		let mut leaves = moment.cue.leaves();
		if moment.cue == Cue::Tick {
			// Several ticked together each send one, up to a treeful.
			leaves.to_tree = moment.ids.len().clamp(1, 8) as u8;
		}
		if leaves != Leaves::default() {
			self.next_flight += 1;
			self.flights.push(Flight {
				id: self.next_flight,
				at: now,
				leaves,
				ambient: moment.cue == Cue::Break,
			});
		}
		if leaves.to_tree > 0 {
			self.tree.landed = Some(now + motion::FLIGHT);
		}
	}

	/// Takes in how much of today is done, and grows the tree to match.
	fn grow(&mut self, day: chrono::NaiveDate, growth: Growth, now: Instant) {
		let (before, leaves) = (self.tree.to, growth.leaves());
		if self.day.replace(day) != Some(day) {
			self.tree = Tree {
				from: leaves,
				to: leaves,
				..Tree::default()
			};
		} else if before != leaves {
			// A leaf already on its way opens the cluster as it lands.
			let lands = self.tree.landed.filter(|landed| *landed > now);
			self.tree = Tree {
				from: before,
				to: leaves,
				grown: Some(lands.unwrap_or(now)),
				..self.tree
			};
		}
		self.growth = growth;
	}
}

/// Plays the interface's sounds. It has a stream of its own, so none of them
/// can cut off an alarm.
#[derive(Default)]
struct Speaker {
	audio: Audio,
	rendered: HashMap<Cue, Option<Pcm>>,
}

impl Speaker {
	fn play(&mut self, cue: Cue) {
		// Tests must not make a noise or reach for the sound server.
		if zenosyne_core::test_storage::runtime_dir().is_some() {
			return;
		}
		let sound = self
			.rendered
			.entry(cue)
			.or_insert_with(|| zenosyne_core::sounds::interface::render(cue));
		if let Some(pcm) = sound {
			self.audio.play(Play {
				pcm: pcm.clone(),
				repeats: 1,
				fade_in: Duration::ZERO,
			});
		}
	}
}

/// Something that happened, and what it happened to.
#[derive(Debug, Clone, PartialEq)]
struct Moment {
	cue: Cue,
	ids: Vec<String>,
}

impl Moment {
	fn new(cue: Cue) -> Self {
		Self {
			cue,
			ids: Vec::new(),
		}
	}

	fn of(cue: Cue, id: &str) -> Self {
		Self {
			cue,
			ids: vec![id.to_owned()],
		}
	}
}

/// What was so before a message, for [`after`] to compare with.
pub struct Before {
	moment: Option<Moment>,
	place: Place,
	/// A habit's day being saved, and whether it counted as kept.
	habit: Option<(String, chrono::NaiveDate, bool)>,
	on_break: bool,
	/// How many timers had finished.
	finished: usize,
	stopwatch: bool,
	/// How many times something moved on a dashboard.
	dashboards: u64,
	saving: bool,
	/// The routine step on show.
	step: Option<(usize, usize)>,
	/// The message may start finishing several tasks at once. It might ask
	/// first instead, so which ones is only known afterwards.
	finishing: bool,
}

/// Where the user is, for telling when a page changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
	screen: Screen,
	view: CalendarView,
}

impl Place {
	fn of(state: &State) -> Self {
		Self {
			screen: state.screen,
			view: state.view,
		}
	}
}

fn on_break(state: &State) -> bool {
	state.config.pomodoro.running() && state.config.pomodoro.phase == Phase::Break
}

fn finished_timers(state: &State) -> usize {
	let now = crate::clock::utc_now();
	let timers = &state.timekeeping.library.timers;
	timers.iter().filter(|timer| timer.is_done(now)).count()
}

fn step(state: &State) -> Option<(usize, usize)> {
	let flow = state.routines.flow.as_ref()?;
	Some((flow.step, flow.refresh.index))
}

/// Looks at a message before it is acted on.
pub fn before(state: &State, message: &Message) -> Before {
	let habit = match message {
		Message::Habits(crate::habits::Action::SaveDay) => {
			state.habits.day_dialog.as_ref().map(|dialog| {
				let id = dialog.habit_id.clone();
				let kept = kept(state, &id, dialog.day);
				(id, dialog.day, kept)
			})
		}
		_ => None,
	};
	Before {
		moment: moment(state, message),
		place: Place::of(state),
		habit,
		on_break: on_break(state),
		finished: finished_timers(state),
		stopwatch: state.timekeeping.library.stopwatch.running(),
		dashboards: state.dashboards.cues(),
		saving: state.inbox.draft.as_ref().is_some_and(|draft| draft.saving),
		step: step(state),
		finishing: finishing(state, message),
	}
}

fn finishing(state: &State, message: &Message) -> bool {
	use crate::task_bulk::Action;
	use zenosyne_core::task_bulk::Action as Bulk;
	state.task_bulk.running.is_empty()
		&& match message {
			Message::TaskBulk(Action::Do(action, _)) => *action == Bulk::Complete,
			Message::TaskBulk(Action::Confirm) => state
				.task_bulk
				.pending
				.as_ref()
				.is_some_and(|pending| pending.action == Bulk::Complete),
			_ => false,
		}
}

fn kept(state: &State, habit: &str, day: chrono::NaiveDate) -> bool {
	state
		.habits
		.computed(habit)
		.is_some_and(|computed| computed.status(day).completed())
}

/// What a message means on its own, before anything is changed by it.
fn moment(state: &State, message: &Message) -> Option<Moment> {
	use crate::timeblocking::Action as Plan;
	let one = |cue, id: &String| Some(Moment::of(cue, id));
	match message {
		Message::Settings(crate::app::SettingsMessage::BottomNavigation(Editing::Change(edit))) => {
			let changed = state.config.mobile.clone().edit(*edit);
			changed.map(|_| Moment::of(Cue::Arrange, crate::ui::bottom_navigation::CHANGED))
		}
		Message::Task(TaskMessage::TaskToggled(id)) => {
			let task = state.calendar.event(id).filter(|task| task.is_task())?;
			if !state.task_operations.busy.is_empty() {
				return None;
			}
			match crate::timeblocking::task_status(task) {
				TaskStatus::Completed => one(Cue::Undo, id),
				TaskStatus::Active | TaskStatus::Ignored => one(Cue::Tick, id),
			}
		}
		Message::TaskBulk(action) => bulk_moment(action),
		Message::Habits(crate::habits::Action::ToggleCompleted(id)) => {
			let event = state.calendar.event(id)?;
			one(
				if event.completed {
					Cue::Undo
				} else {
					Cue::Habit
				},
				id,
			)
		}
		Message::Routines(action) => routine_moment(state, action),
		Message::Life(action) => life_moment(state, action),
		Message::Measurements(crate::measurements::Action::WriteDown) => {
			crate::measurements::can_write_down(state).then(|| Moment::new(Cue::Add))
		}
		Message::Measurements(crate::measurements::Action::Made(_)) => Some(Moment::new(Cue::Add)),
		Message::Timekeeping(action) => timer_moment(state, action),
		Message::WorkTracking(crate::focus::Action::StartWork(id)) => one(Cue::Start, id),
		Message::Calendar(CalendarMessage::CalendarDragStarted) => Some(Moment::new(Cue::Lift)),
		Message::Event(EventMessage::EventTimeChanged { id, .. }) => one(Cue::Drop, id),
		Message::EventDraft(EventDraftMessage::EventDraftSaveRequested) => {
			Some(Moment::new(Cue::Add))
		}
		Message::Calendar(CalendarMessage::SelectionMoved(minutes)) if *minutes != 0 => {
			Some(Moment::new(Cue::Drop))
		}
		Message::TimeBlocking(action) => match action {
			Plan::Drag(id, _) => one(Cue::Lift, id),
			Plan::DropBlock(_)
			| Plan::DropTask(_)
			| Plan::DropCalendarTask(_)
			| Plan::DropDay
			| Plan::DropAt { .. }
			| Plan::DropTime(_)
			| Plan::DropWeekList { .. }
			| Plan::DropBacklogSection(_) => one(Cue::Drop, state.timeblocking.dragging.as_ref()?),
			Plan::IntoBlock(id, _) => one(Cue::Drop, id),
			Plan::AddTodo(_) => Some(Moment::new(Cue::Add)),
			_ => None,
		},
		_ => None,
	}
}

fn bulk_moment(action: &crate::task_bulk::Action) -> Option<Moment> {
	use crate::task_bulk::Action;
	match action {
		Action::Undo => Some(Moment::new(Cue::Undo)),
		Action::Added(_, Ok(event)) => Some(Moment::of(Cue::Add, &event.id)),
		_ => None,
	}
}

fn routine_moment(state: &State, action: &crate::routines::Action) -> Option<Moment> {
	use crate::routines::{Action, Decision, Routine};
	match action {
		Action::Start(_) | Action::Resume => Some(Moment::new(Cue::Start)),
		Action::Decide(Decision::Done) => Some(Moment::new(Cue::Tick)),
		Action::QuickAddSubmit if !state.routines.quick_add.trim().is_empty() => {
			Some(Moment::new(Cue::Add))
		}
		Action::AddObjective if !state.routines.objective_draft.trim().is_empty() => {
			Some(Moment::new(Cue::Add))
		}
		Action::ObjectiveDone(_, done) => {
			Some(Moment::new(if *done { Cue::Goal } else { Cue::Undo }))
		}
		Action::Next => {
			let flow = state.routines.flow.as_ref()?;
			flow.last_step().then(|| {
				// The evening's routine is the one that shuts the day down.
				Moment::new(if flow.routine == Routine::DailyReflection {
					Cue::Shutdown
				} else {
					Cue::Goal
				})
			})
		}
		_ => None,
	}
}

/// A timer setting off. The clock is springy, but has nothing to do with the
/// tree. The stopwatch is noticed by [`changed`], as it has other ways to start.
fn timer_moment(state: &State, action: &crate::timekeeping::Action) -> Option<Moment> {
	use crate::timekeeping::Action;
	let starts = match action {
		Action::Preset(_) | Action::Start => true,
		Action::TimerToggle(id) => state
			.timekeeping
			.library
			.timers
			.iter()
			.any(|timer| timer.id == *id && !timer.running()),
		_ => false,
	};
	starts.then(|| Moment::new(Cue::TimerStart))
}

/// What a milestone's row is marked by, as its own id is only its objective's.
pub fn milestone_id(objective: u64, milestone: u64) -> String {
	format!("milestone:{objective}:{milestone}")
}

fn life_moment(state: &State, action: &crate::life::Action) -> Option<Moment> {
	use crate::life::Action;
	use zenosyne_core::life::Status;
	let projects = &state.config.projects;
	let new = |cue| Some(Moment::new(cue));
	match action {
		// Beside an area, the box for a new objective is the one over there.
		Action::Beside(action) if matches!(**action, Action::AddObjective) => {
			(state.life.beside.as_ref()?.can_add_objective()).then(|| Moment::new(Cue::Add))
		}
		Action::Beside(action) => life_moment(state, action),
		Action::AddObjective => {
			(state.life.open.as_ref()?.can_add_objective()).then(|| Moment::new(Cue::Add))
		}
		Action::ObjectiveStatus(id, status) => {
			let done = projects.find_objective(*id)?.1.status == Status::Done;
			match (done, *status == Status::Done) {
				(false, true) => new(Cue::Goal),
				(true, false) => new(Cue::Undo),
				_ => None,
			}
		}
		Action::GoalStatus(id, Status::Done) => {
			(projects.find_goal(*id)?.1.status != Status::Done).then(|| Moment::new(Cue::Goal))
		}
		Action::ToggleMilestone(id, milestone) => {
			let (_, objective) = projects.find_objective(*id)?;
			let done = objective
				.milestones
				.iter()
				.find(|each| each.id == *milestone)?
				.done;
			Some(Moment::of(
				if done { Cue::Undo } else { Cue::Tick },
				&milestone_id(*id, *milestone),
			))
		}
		Action::CheckIn | Action::ReviewCheckIn(_) => new(Cue::Tick),
		Action::FinishReview => new(Cue::Goal),
		Action::Add
		| Action::AddGoal
		| Action::AddProject(_)
		| Action::AddAreaProject
		| Action::AddMilestone
		| Action::Rule(_, zenosyne_core::metrics::RuleEdit::Add) => new(Cue::Add),
		_ => None,
	}
}

/// The navigation button a message came from.
fn nav(message: &Message) -> Option<Nav> {
	match message {
		Message::Navigation(message) => match message {
			NavigationMessage::AgendaTasksPressed => Some(Nav::AgendaTasks),
			NavigationMessage::PlanDaySelected | NavigationMessage::ViewMenuToggled => {
				Some(Nav::Plan)
			}
			NavigationMessage::MoreMenuToggled => Some(Nav::More),
			NavigationMessage::ClockToggled => Some(Nav::Clock),
			NavigationMessage::ScreenSelected(Screen::Life) => Some(Nav::Life),
			NavigationMessage::ScreenSelected(Screen::Settings) => Some(Nav::Settings),
			NavigationMessage::QuickPage(page) => Some(Nav::of(*page)),
			_ => None,
		},
		Message::Calendar(
			CalendarMessage::CalendarModeSelected(true)
			| CalendarMessage::CalendarTwoWeekViewSelected
			| CalendarMessage::CalendarMonthViewSelected
			| CalendarMessage::CalendarScheduleViewSelected,
		) => Some(Nav::Plan),
		_ => None,
	}
}

/// Works out what the message that was just acted on should look and sound
/// like, and sets it moving.
pub fn after(state: &mut State, before: Before, message: Option<Nav>) {
	let now = Instant::now();
	ENABLED.store(state.config.appearance.animations, Ordering::Relaxed);
	state.motion.forget_finished(now);
	let was_finished = state.motion.growth.finished();
	if let Some(nav) = message {
		state.motion.pressed = Some((nav, now));
	}
	let (day, growth) = today(state);
	let moment = changed(state, before).or_else(|| {
		// A task ticked in a list is only done once that is written, which can
		// make it the last of the day a moment after the tick was seen.
		let ticked = state.motion.ticked?;
		(!was_finished && growth.finished() && now < ticked + SETTLING)
			.then(|| Moment::new(Cue::AllDone))
	});
	let moment = moment.map(|moment| {
		// The last thing on today's list is worth more than one leaf.
		let all_done = !was_finished && growth.finished();
		if all_done && matches!(moment.cue, Cue::Tick | Cue::Habit) {
			Moment {
				cue: Cue::AllDone,
				..moment
			}
		} else {
			moment
		}
	});
	if let Some(moment) = &moment {
		if enabled() {
			state.motion.show(moment, now);
		}
		if state.config.appearance.interface_sounds && !state.alarm_active {
			state.motion.speaker.play(moment.cue);
		}
	}
	state.motion.ticked = match &moment {
		Some(moment) if matches!(moment.cue, Cue::Tick | Cue::Habit) => Some(now),
		Some(moment) if moment.cue == Cue::AllDone => None,
		_ => state.motion.ticked,
	};
	state.motion.grow(day, growth, now);
}

/// [`nav`], for the update loop to keep past the message itself.
pub fn pressed(message: &Message) -> Option<Nav> {
	nav(message)
}

/// The moment a message turned out to be, going by what it changed.
fn changed(state: &State, before: Before) -> Option<Moment> {
	if let Some((id, day, was)) = before.habit {
		return match (was, kept(state, &id, day)) {
			(false, true) => {
				let computed = state.habits.computed(&id)?;
				let streak = is_streak(day, |day| computed.status(day).completed());
				Some(Moment::of(
					if streak { Cue::Streak } else { Cue::Habit },
					&id,
				))
			}
			(true, false) => Some(Moment::of(Cue::Undo, &id)),
			_ => None,
		};
	}
	if before.moment.is_some() {
		return before.moment;
	}
	if before.finishing && !state.task_bulk.running.is_empty() {
		return Some(Moment {
			cue: Cue::Tick,
			ids: state.task_bulk.running.clone(),
		});
	}
	if finished_timers(state) > before.finished {
		return Some(Moment::new(Cue::TimerEnd));
	}
	if state.timekeeping.library.stopwatch.running() && !before.stopwatch {
		return Some(Moment::new(Cue::TimerStart));
	}
	if state.dashboards.cues() != before.dashboards
		&& let Some((cue, widget)) = state.dashboards.cue()
	{
		return Some(widget.map_or_else(|| Moment::new(cue), |widget| Moment::of(cue, widget)));
	}
	if on_break(state) && !before.on_break {
		return Some(Moment::new(Cue::Break));
	}
	if state.inbox.draft.as_ref().is_some_and(|draft| draft.saving) && !before.saving {
		return Some(Moment::new(Cue::Add));
	}
	if Place::of(state) != before.place {
		return Some(Moment::new(Cue::Open));
	}
	if before.step.is_some() && step(state).is_some() && step(state) != before.step {
		return Some(Moment::new(Cue::Step));
	}
	None
}

/// Today, and how much of it is done: its tasks and habits on the calendar,
/// and the habits kept, workouts done and goals reached that are not on it.
/// While other days are on show it is what it last was, as today's events are
/// not at hand.
fn today(state: &State) -> (chrono::NaiveDate, Growth) {
	let day = zenosyne_core::calendar::day_at(
		crate::clock::now(),
		state.config.calendar.day_start_hour(),
	);
	let Some(events) = state.calendar.happening_on(day) else {
		let known = state.motion.day == Some(day);
		return (
			day,
			if known {
				state.motion.growth
			} else {
				Growth::default()
			},
		);
	};
	let growth = Growth::of(events.iter().copied());
	let off_calendar = state
		.habits
		.library
		.habits
		.iter()
		.filter(|habit| {
			kept(state, &habit.id, day)
				&& !events
					.iter()
					.any(|event| state.habits.habit_of(event) == Some(habit.id.as_str()))
		})
		.count();
	let good_days = state
		.motion
		.good_days
		.iter()
		.filter(|date| **date == day)
		.count();
	(day, growth.with_kept(off_calendar + good_days))
}

/// Whether the main page is one place to the right of where it was, by the
/// order of the navigation, so pages slide in from the side they are on.
pub fn page_order(screen: Screen) -> u8 {
	match screen {
		Screen::Calendar => 0,
		screen if screen.is_task_list() => 1,
		Screen::Life => 3,
		Screen::Settings => 4,
		_ => 2,
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::update;
	use crate::config::Config;
	use crate::theme::Catalog;

	fn state() -> State {
		let mut state = State::new(Config::default(), Catalog::load());
		let day = today(&state).0;
		for id in ["task:one", "task:two"] {
			let mut task = crate::calendar::Event::new(
				id,
				"tasks:list",
				"Water the plants",
				crate::clock::now(),
				crate::clock::now() + chrono::Duration::minutes(30),
			);
			task.start = day
				.and_hms_opt(12, 0, 0)
				.unwrap()
				.and_local_timezone(chrono::Local)
				.unwrap();
			task.end = task.start + chrono::Duration::minutes(30);
			state.calendar.events.push(task);
		}
		state.motion.grow(
			day,
			Growth {
				done: 0,
				planned: 2,
			},
			Instant::now(),
		);
		state
	}

	fn tick(state: &mut State, id: &str) {
		let _ = update(state, Message::Task(TaskMessage::TaskToggled(id.into())));
		// The write is answered on a worker that is never run here.
		state.task_operations.busy.remove_task(id);
	}

	#[test]
	fn a_ticked_task_squashes_and_sends_a_leaf_to_the_tree() {
		let mut state = state();
		tick(&mut state, "task:one");
		assert_eq!(state.motion.mark("task:one").unwrap().cue, Cue::Tick);
		let flight = state.motion.flights()[0];
		assert_eq!(flight.leaves.to_tree, 1);
		assert_eq!(
			state.motion.growth(),
			Growth {
				done: 1,
				planned: 2
			}
		);
		let tree = state.motion.tree;
		assert_eq!((tree.from, tree.to), (0, 4));
		// The cluster opens as the leaf lands, not before.
		assert_eq!(tree.grown, Some(flight.at + motion::FLIGHT));
	}

	#[test]
	fn unticking_only_lets_a_brown_leaf_go() {
		let mut state = state();
		tick(&mut state, "task:one");
		tick(&mut state, "task:one");
		let flight = state.motion.flights().last().unwrap();
		assert_eq!((flight.leaves.to_tree, flight.leaves.brown), (0, 1));
		assert_eq!(state.motion.tree.to, 0);
	}

	#[test]
	fn finishing_the_day_opens_the_whole_tree() {
		let mut state = state();
		tick(&mut state, "task:one");
		tick(&mut state, "task:two");
		assert_eq!(state.motion.mark("task:two").unwrap().cue, Cue::AllDone);
		assert!(state.motion.flights().last().unwrap().leaves.shower > 0);
		assert_eq!(
			state.motion.tree.to,
			zenosyne_core::theme::life_tree::LEAVES.len()
		);
	}

	#[test]
	fn a_list_tick_that_is_written_later_still_finishes_the_day() {
		let mut state = state();
		tick(&mut state, "task:one");
		state.motion.ticked = Some(Instant::now());
		// The answer to a write changes the task without a message of its own.
		state.calendar.event_mut("task:two").unwrap().completed = true;
		let _ = update(
			&mut state,
			Message::Settings(crate::app::SettingsMessage::InterfaceSoundsToggled(true)),
		);
		assert!(state.motion.flights().last().unwrap().leaves.shower > 0);
	}

	#[test]
	fn a_workout_from_the_phone_grows_the_tree_on_its_day() {
		let mut state = state();
		let day = today(&state).0;
		state
			.motion
			.set_good_days(vec![day.pred_opt().unwrap(), day]);
		assert_eq!(
			today(&state).1,
			Growth {
				done: 1,
				planned: 3
			}
		);
	}

	#[test]
	fn only_todays_tasks_count_and_other_days_on_show_change_nothing() {
		let mut state = state();
		let day = today(&state).0;
		let mut later = state.calendar.events[0].clone();
		later.id = "task:later".into();
		later.start += chrono::Duration::days(3);
		later.end += chrono::Duration::days(3);
		state.calendar.events.push(later);
		assert_eq!(today(&state).1.planned, 2);
		let away = day + chrono::Duration::days(3);
		state.calendar.set_day(away, day);
		assert_eq!(today(&state).1.planned, 2);
	}

	#[test]
	fn the_clock_never_lets_go_of_a_leaf() {
		let mut state = state();
		let _ = update(
			&mut state,
			Message::Navigation(NavigationMessage::ClockToggled),
		);
		assert!(state.motion.pressed(Nav::Clock).is_some());
		let _ = update(
			&mut state,
			Message::Timekeeping(crate::timekeeping::Action::StopwatchToggle),
		);
		assert_eq!(state.motion.dial().unwrap().cue, Cue::TimerStart);
		assert!(state.motion.flights().is_empty());
	}

	#[test]
	fn each_navigation_button_moves_its_own_picture() {
		let mut state = state();
		for (message, nav) in [
			(NavigationMessage::AgendaTasksPressed, Nav::AgendaTasks),
			(NavigationMessage::QuickPage(Page::Month), Nav::Plan),
			(NavigationMessage::QuickPage(Page::Timer), Nav::Clock),
			(NavigationMessage::QuickPage(Page::Life), Nav::Life),
			(NavigationMessage::QuickPage(Page::Toggle), Nav::AgendaTasks),
			(NavigationMessage::QuickPage(Page::Settings), Nav::Settings),
			(NavigationMessage::QuickPage(Page::More), Nav::More),
			(NavigationMessage::ViewMenuToggled, Nav::Plan),
			(NavigationMessage::MoreMenuToggled, Nav::More),
			(NavigationMessage::ScreenSelected(Screen::Life), Nav::Life),
			(
				NavigationMessage::ScreenSelected(Screen::Settings),
				Nav::Settings,
			),
		] {
			let _ = update(&mut state, Message::Navigation(message));
			assert!(state.motion.pressed(nav).is_some(), "{nav:?}");
		}
	}

	#[test]
	fn turning_animations_off_keeps_the_tree_but_nothing_moves() {
		let mut motion = Motion::default();
		let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
		let now = Instant::now();
		motion.grow(
			day,
			Growth {
				done: 1,
				planned: 2,
			},
			now,
		);
		// The first look at a day is not a change.
		assert_eq!((motion.tree.to, motion.tree.grown), (4, None));
		motion.grow(
			day,
			Growth {
				done: 2,
				planned: 2,
			},
			now,
		);
		assert_eq!((motion.tree.from, motion.tree.to), (4, 8));
		// The next day starts bare, with nothing falling.
		motion.grow(day.succ_opt().unwrap(), Growth::default(), now);
		assert_eq!((motion.tree.to, motion.tree.grown), (0, None));
	}
}

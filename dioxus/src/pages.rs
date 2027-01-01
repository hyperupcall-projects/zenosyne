//! The app's pages, and what the day view and the planner have open.

use super::*;

#[derive(Clone)]
pub(crate) enum PendingOpen {
	Linked(String),
	Widget { id: String, calendar: String },
}

impl PendingOpen {
	pub(crate) fn find(&self, snapshot: calendar::Snapshot) -> Option<Event> {
		match self {
			Self::Linked(id) => linked_event(snapshot, id),
			Self::Widget { id, calendar } => snapshot
				.events
				.into_iter()
				.find(|event| &event.id == id && &event.calendar_id == calendar),
		}
	}
}

/// Moves the view to another day.
#[derive(Clone, Copy)]
pub(crate) struct DayNav {
	pub(crate) current_day: Signal<NaiveDate>,
	pub(crate) selected_block: Signal<Option<String>>,
	pub(crate) scrolled: Signal<bool>,
	pub(crate) follow_today: Signal<bool>,
	/// Going somewhere else drops whatever was waiting to open.
	pub(crate) pending_open: Signal<Option<PendingOpen>>,
}

impl DayNav {
	pub(crate) fn go_to(mut self, day: NaiveDate, follow_today: bool) {
		self.current_day.set(day);
		self.selected_block.set(None);
		self.scrolled.set(false);
		self.follow_today.set(follow_today);
		self.pending_open.set(None);
	}

	/// Goes to the day of something in view elsewhere. If that is the day
	/// already shown, its timeline stays where it was scrolled.
	pub(crate) fn show(mut self, day: NaiveDate, follow_today: bool) {
		let scrolled = *self.scrolled.peek() && *self.current_day.peek() == day;
		self.go_to(day, follow_today);
		self.scrolled.set(scrolled);
	}
}

/// Where the navigation is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Page {
	/// The day's calendar.
	Do,
	/// The period being planned.
	Plan,
	/// Unfinished, Inbox, Today and Backlog.
	Tasks,
	Habits,
	Life,
	/// Quick menu → Screen time.
	ScreenTime,
	/// Quick menu → Food Tracker.
	Food,
	/// Quick menu → Cardio.
	Fitness,
	/// Quick menu → Strength.
	Strength,
	/// Quick menu → Flow.
	Flow,
	/// Quick menu → Notes.
	Notes,
	/// Quick menu → People.
	People,
	/// More → Dashboards.
	Dashboards,
	/// More → Measurements.
	Measurements,
	Settings,
}

impl Page {
	/// Where the page is among the others, from left to right as the
	/// navigation has them, so it slides in from that side.
	pub(crate) fn place(self) -> usize {
		match self {
			Self::Do => 0,
			Self::Tasks => 1,
			Self::Plan => 2,
			Self::Habits
			| Self::ScreenTime
			| Self::Food
			| Self::Fitness
			| Self::Strength
			| Self::Flow
			| Self::Notes
			| Self::People
			| Self::Dashboards
			| Self::Measurements => 3,
			Self::Life => 4,
			Self::Settings => 5,
		}
	}
}

/// The tabs of the View sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ViewTab {
	Calendars,
	Filter,
	Other,
}

/// Chooses what Plan plans, as the desktop's Plan button and menu do.
#[derive(Clone, Copy)]
pub(crate) struct PlanNav {
	pub(crate) page: Signal<Page>,
	pub(crate) view: Signal<PlanView>,
	pub(crate) menu_open: Signal<bool>,
	pub(crate) plan_anchor: Signal<NaiveDate>,
	pub(crate) current_day: Signal<NaiveDate>,
}

impl PlanNav {
	/// Open the selected period, starting a range from the day in view.
	pub(crate) fn choose(mut self, view: PlanView) {
		let was_planning = *self.page.peek() == Page::Plan;
		let changed = *self.view.peek() != view;
		self.menu_open.set(false);
		self.view.set(view);
		if changed || !was_planning {
			self.plan_anchor.set(*self.current_day.peek());
		}
		self.page.set(Page::Plan);
	}
}

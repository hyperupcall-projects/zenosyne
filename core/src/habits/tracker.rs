//! The day agenda and Life Area groups shared by both Habits trackers.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};

use super::{Computed, Frequency, Habit, Kind, Library, Status};
use crate::calendar::Event;
use crate::config::{LifeArea, ProjectsSettings};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
	#[default]
	Home,
	Statistics,
	Settings,
}

impl Tab {
	pub const ALL: [Self; 3] = [Self::Home, Self::Statistics, Self::Settings];

	pub fn label(self) -> &'static str {
		match self {
			Self::Home => "Today",
			Self::Statistics => "Statistics",
			Self::Settings => "Settings",
		}
	}

	pub fn icon(self) -> crate::theme::tab_icons::TabIcon {
		use crate::theme::tab_icons::TabIcon;
		match self {
			Self::Home => TabIcon::Sunrise,
			Self::Statistics => TabIcon::Statistics,
			Self::Settings => TabIcon::Sliders,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DayPart {
	Morning,
	Afternoon,
	Evening,
	Night,
	Anytime,
}

impl DayPart {
	pub fn label(self) -> &'static str {
		match self {
			Self::Morning => "Morning",
			Self::Afternoon => "Afternoon",
			Self::Evening => "Evening",
			Self::Night => "Night",
			Self::Anytime => "Anytime",
		}
	}
}

pub struct Planned<'a> {
	pub habit: &'a Habit,
	pub time: Option<DateTime<Local>>,
	pub record_day: NaiveDate,
	pub part: DayPart,
	minute: Option<u32>,
}

impl Planned<'_> {
	/// Keep hours perceptible in the spacing, with a small cap for long gaps.
	pub fn gap_after(&self, previous: &Self) -> u32 {
		match self.minute.zip(previous.minute) {
			Some((current, previous)) => 4 + (current.saturating_sub(previous) / 12).min(16),
			None => 4,
		}
	}
}

fn minute(time: DateTime<Local>) -> u32 {
	// The night extends through the early hours.
	(time.hour() + if time.hour() < 5 { 24 } else { 0 }) * 60 + time.minute()
}

fn day_part(time: Option<DateTime<Local>>) -> DayPart {
	match time.map(|time| time.hour()) {
		Some(5..12) => DayPart::Morning,
		Some(12..17) => DayPart::Afternoon,
		Some(17..21) => DayPart::Evening,
		Some(_) => DayPart::Night,
		None => DayPart::Anytime,
	}
}

/// A linked occurrence places the habit on the day. Flexible, unlinked goals
/// remain available under Anytime. A timed habit follows the calendar's
/// planning day, while its mark stays on the occurrence's civil date.
pub fn planned<'a>(
	library: &'a Library,
	day: NaiveDate,
	day_start_hour: u32,
	events: &[Event],
	schedule_known: bool,
	series: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
	computed: &impl Fn(&str) -> Option<&'a Computed>,
) -> Vec<Planned<'a>> {
	let series: Vec<_> = series.into_iter().collect();
	let scheduled: HashSet<_> = series.iter().filter_map(|(_, habit)| *habit).collect();
	let mut occurrences = HashMap::<&str, Option<DateTime<Local>>>::new();
	for event in events.iter().filter(|event| {
		let event_day = if event.all_day {
			event.start.date_naive()
		} else {
			crate::calendar::day_at(event.start, day_start_hour)
		};
		event_day == day
	}) {
		let Some(id) = library.habit_of(event, series.iter().copied()) else {
			continue;
		};
		let time = (!event.in_all_day_row()).then_some(event.start);
		let earliest = occurrences.entry(id).or_insert(time);
		if let Some(time) = time
			&& earliest.is_none_or(|earliest| minute(time) < minute(earliest))
		{
			*earliest = Some(time);
		}
	}
	let mut rows: Vec<_> = library
		.ordered(computed, day, false)
		.into_iter()
		.filter_map(|habit| {
			let occurrence = occurrences.get(habit.id.as_str());
			let time = occurrence.copied().flatten();
			let record_day = time.map_or(day, |time| time.date_naive());
			let recorded = habit.marks.contains_key(&record_day)
				|| habit.log.contains_key(&record_day)
				|| habit.resisted.contains_key(&record_day)
				|| habit.values.contains_key(&record_day);
			let before_creation = habit.created.is_some_and(|created| record_day < created);
			if (before_creation && !recorded && occurrence.is_none())
				|| (library.hide_completed && status(computed(&habit.id), record_day).completed())
			{
				return None;
			}
			let due = if habit.kind == Kind::No {
				true
			} else {
				match habit.frequency {
					Frequency::Weekdays { days } => {
						days[day.weekday().num_days_from_monday() as usize]
					}
					_ => true,
				}
			};
			let scheduled_elsewhere = schedule_known && scheduled.contains(habit.id.as_str());
			if occurrence.is_none() && !recorded && (!due || scheduled_elsewhere) {
				return None;
			}
			Some(Planned {
				habit,
				time,
				record_day,
				part: day_part(time),
				minute: time.map(minute),
			})
		})
		.collect();
	rows.sort_by_key(|row| (row.part, row.minute));
	rows
}

pub fn groups<'a>(
	projects: &'a ProjectsSettings,
	habits: &[&'a Habit],
	area: Option<u64>,
) -> impl Iterator<Item = (&'a LifeArea, Vec<&'a Habit>)> + use<'a> {
	let habits = habits.to_vec();
	projects
		.life_areas()
		.filter(move |candidate| area.is_none_or(|area| area == candidate.id))
		.filter_map(move |area| {
			let listed: Vec<_> = habits
				.iter()
				.copied()
				.filter(|habit| projects.habit_area(habit) == area.id)
				.collect();
			(!listed.is_empty()).then_some((area, listed))
		})
}

pub fn statistics<'a>(
	library: &'a Library,
	computed: &impl Fn(&str) -> Option<&'a Computed>,
	today: NaiveDate,
) -> Vec<&'a Habit> {
	library.ordered(computed, today, false)
}

pub fn status(computed: Option<&Computed>, day: NaiveDate) -> Status {
	computed.map_or(Status::Unknown, |computed| computed.status(day))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{self, Details};
	use crate::config::{Goal, OTHER_AREA};

	fn day() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
	}

	fn occurrence(id: &str, hour: u32, minute: u32) -> Event {
		let start = calendar::at_clock(day(), hour, minute);
		Event {
			details: Details {
				habit: true,
				habit_id: Some(id.to_owned()),
				..Default::default()
			},
			..Event::new(id, "calendar", id, start, start)
		}
	}

	#[test]
	fn the_day_uses_occurrence_times_and_caps_the_space_between_them() {
		let library = Library {
			habits: ["late", "early", "untimed", "night", "off", "weekday"]
				.map(|id| Habit::new(id, id))
				.into(),
			..Default::default()
		};
		let mut library = library;
		library.habit_mut("weekday").unwrap().frequency = Frequency::Weekdays {
			days: [true, false, false, false, false, false, false],
		};
		let events = [
			occurrence("night", 21, 15),
			occurrence("early", 10, 0),
			occurrence("early", 8, 30),
			occurrence("late", 21, 40),
		];
		let rows = planned(
			&library,
			day(),
			0,
			&events,
			true,
			[("off-series", Some("off"))],
			&|_| None,
		);
		assert_eq!(
			rows.iter()
				.map(|row| row.habit.id.as_str())
				.collect::<Vec<_>>(),
			["early", "night", "late", "untimed"]
		);
		assert_eq!(rows[0].time.unwrap().hour(), 8);
		assert_eq!(rows[1].part, DayPart::Night);
		assert!(rows[1].gap_after(&rows[0]) > rows[2].gap_after(&rows[1]));
		assert_eq!(rows[1].gap_after(&rows[0]), 20);

		let offline = planned(
			&library,
			day(),
			0,
			&[],
			false,
			[("off-series", Some("off"))],
			&|_| None,
		);
		assert!(offline.iter().any(|row| row.habit.id == "off"));
	}

	#[test]
	fn after_midnight_habits_keep_the_calendar_and_record_dates() {
		let library = Library {
			habits: vec![Habit::new("night", "Night")],
			..Default::default()
		};
		let mut event = occurrence("night", 1, 15);
		event.start = calendar::at_clock(day().succ_opt().unwrap(), 1, 15);
		event.end = event.start;
		let rows = planned(&library, day(), 4, &[event], true, [], &|_| None);
		assert_eq!(rows[0].part, DayPart::Night);
		assert_eq!(rows[0].record_day, day().succ_opt().unwrap());
	}

	#[test]
	fn statistics_follows_the_assigned_goals_area_and_keeps_completed_habits() {
		let mut projects = ProjectsSettings::default();
		let mut area = LifeArea::new(2, "Health".into());
		area.goals.push(Goal::new(3, "Run more".into()));
		projects.areas.push(area);
		projects.set_habit_goal("run", Some(3));
		let mut run = Habit::new("run", "Run");
		run.section = Some("old-section".into());
		run.add_rep(day());
		let library = Library {
			habits: vec![run, Habit::new("read", "Read")],
			hide_completed: true,
			..Default::default()
		};
		let score = library.habits[0].compute(day());
		let computed = |id: &str| (id == "run").then_some(&score);
		assert_eq!(library.visible(&computed, day()).len(), 1);
		let visible = statistics(&library, &computed, day());
		let groups: Vec<_> = groups(&projects, &visible, None).collect();
		assert_eq!(groups[0].0.name, "Health");
		assert_eq!(groups[0].1[0].id, "run");
		assert_eq!(groups[1].0.id, OTHER_AREA);
		assert_eq!(groups[1].1[0].id, "read");
	}
}

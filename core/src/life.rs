//! What makes goals and objectives trackable: their status, how an
//! objective's progress is measured, check-ins, milestones, weekly reviews,
//! and the arithmetic that turns them into progress and pace.
//!
//! A **goal** is aspirational: something wanted that could be reached in more
//! than one way, so it has no measure or deadline of its own. Its progress is
//! that of its objectives. An **objective** is concrete (SMART, or a key
//! result): it says how a goal will be reached and has a time frame. It is
//! either structured, held to a rule for a measurement (see
//! [`crate::metrics`]), or unstructured, with at most a checklist or the
//! habits that carry it out to go by.
//!
//! Every list item has an `id` or a `date`, which is how the shared document
//! merge tells items apart.

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

/// The pages of the Life screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
	#[default]
	Areas,
	Timeline,
	Review,
}

impl Page {
	pub const ALL: [Self; 3] = [Self::Areas, Self::Timeline, Self::Review];

	pub fn label(self) -> &'static str {
		match self {
			Self::Areas => "Areas",
			Self::Timeline => "Timeline",
			Self::Review => "Review",
		}
	}
}

/// Where on the timeline an objective belongs, by when it is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueGroup {
	Overdue,
	ThisWeek,
	ThisMonth,
	NextThreeMonths,
	Later,
	Undated,
}

impl DueGroup {
	pub const ALL: [Self; 6] = [
		Self::Overdue,
		Self::ThisWeek,
		Self::ThisMonth,
		Self::NextThreeMonths,
		Self::Later,
		Self::Undated,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Overdue => "Overdue",
			Self::ThisWeek => "This week",
			Self::ThisMonth => "This month",
			Self::NextThreeMonths => "Next three months",
			Self::Later => "Later",
			Self::Undated => "No due date",
		}
	}

	/// The group of something due on `due`, in the week starting `week`.
	pub fn of(due: Option<NaiveDate>, today: NaiveDate, week: NaiveDate) -> Self {
		let Some(due) = due else {
			return Self::Undated;
		};
		let next_month = today
			.with_day(1)
			.and_then(|first| first.checked_add_months(Months::new(1)));
		if due < today {
			Self::Overdue
		} else if due <= week + Days::new(6) {
			Self::ThisWeek
		} else if next_month.is_some_and(|first| due < first) {
			Self::ThisMonth
		} else if due <= today + Days::new(92) {
			Self::NextThreeMonths
		} else {
			Self::Later
		}
	}
}

/// "1 habit" or "2 habits".
pub fn plural(count: usize, one: &str, many: &str) -> String {
	format!("{count} {}", if count == 1 { one } else { many })
}

/// When something is due, relative to today.
pub fn due_label(due: NaiveDate, today: NaiveDate) -> String {
	let days = (due - today).num_days();
	match days {
		d if d < 0 => format!("{} overdue", plural((-d) as usize, "day", "days")),
		0 => "Due today".into(),
		1 => "Due tomorrow".into(),
		2..=6 => format!("Due in {days} days"),
		_ if due.year() == today.year() => format!("Due {}", due.format("%b %-d")),
		_ => format!("Due {}", due.format("%b %-d, %Y")),
	}
}

/// Where a goal or objective stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
	#[default]
	Active,
	/// Set aside for now, without giving up on it.
	Paused,
	/// Reached.
	Done,
	/// Given up on, kept for the record.
	Dropped,
}

impl Status {
	pub const ALL: [Self; 4] = [Self::Active, Self::Paused, Self::Done, Self::Dropped];

	pub fn label(self) -> &'static str {
		match self {
			Self::Active => "Active",
			Self::Paused => "Paused",
			Self::Done => "Done",
			Self::Dropped => "Dropped",
		}
	}

	pub fn is_default(&self) -> bool {
		*self == Self::Active
	}

	/// Still being worked on: neither finished nor set aside.
	pub fn is_open(self) -> bool {
		self == Self::Active
	}
}

/// The two kinds of objective, which is the first thing asked of a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Structure {
	/// In the person's own words, and for them to say when it is reached.
	Unstructured,
	/// Reached once a measurement keeps to a rule.
	Structured,
}

impl Structure {
	pub const ALL: [Self; 2] = [Self::Unstructured, Self::Structured];

	pub fn label(self) -> &'static str {
		match self {
			Self::Unstructured => "Unstructured",
			Self::Structured => "Structured",
		}
	}

	/// What choosing it means.
	pub fn hint(self) -> &'static str {
		match self {
			Self::Unstructured => "In your own words. You say when it is reached.",
			Self::Structured => {
				"A measurement and a rule for it, such as weight under 200 lb. It is reached once the rule holds."
			}
		}
	}
}

/// How an objective's progress is worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
	/// Only done or not done.
	#[default]
	None,
	/// From a starting value towards a target, by the latest check-in, such as
	/// a weight of 90 kg down to 80 kg, or 0 to 30 km a week. All of it is kept
	/// with the objective. New ones use a measurement instead; this is for
	/// those that were made before there were any.
	Number,
	/// The share of its milestones that are done.
	Milestones,
	/// The average strength of the habits that carry it out.
	Habits,
	/// By a rule for a measurement, such as weight, a nutrient or the time
	/// spent in an app (see [`crate::metrics`]). This is what makes it
	/// [`Structure::Structured`].
	Metric,
}

impl Measure {
	/// What an unstructured objective can go by.
	pub const UNSTRUCTURED: [Self; 3] = [Self::None, Self::Milestones, Self::Habits];

	pub fn structure(self) -> Structure {
		match self {
			Self::Metric => Structure::Structured,
			Self::None | Self::Number | Self::Milestones | Self::Habits => Structure::Unstructured,
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::None => "Done / not done",
			Self::Number => "Number",
			Self::Milestones => "Checklist",
			Self::Habits => "Habits",
			Self::Metric => "Measurement",
		}
	}

	/// What choosing it means.
	pub fn hint(self) -> &'static str {
		match self {
			Self::None => "You mark it done yourself.",
			Self::Number => "A number you check in by hand.",
			Self::Milestones => "Steps you tick off.",
			Self::Habits => "The average strength of the habits that carry it out.",
			Self::Metric => Structure::Structured.hint(),
		}
	}

	pub fn is_default(&self) -> bool {
		*self == Self::None
	}
}

/// A step on the way to an objective.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Milestone {
	pub id: u64,
	pub name: String,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub done: bool,
}

/// A value recorded for a [`Measure::Number`] objective. One per day: a
/// second check-in on the same day replaces the first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckIn {
	pub date: NaiveDate,
	pub value: f64,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub note: String,
}

/// A weekly review, by the first day of the week it looks back on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
	pub date: NaiveDate,
	/// Markdown: what went well, what did not, what to change.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub reflection: String,
	/// Set once the review has been finished.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub done: bool,
}

/// Whether an open objective is keeping up with its time frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
	Done,
	Paused,
	Dropped,
	/// Its due date has passed.
	Overdue,
	/// Less done than the time gone by would call for.
	Behind,
	OnTrack,
	/// What it is measured by says it is there. It is still up to the person
	/// to call it done.
	Reached,
	/// Nothing to compare against: no time frame, or no measured progress.
	Open,
}

impl Pace {
	pub fn label(self) -> &'static str {
		match self {
			Self::Done => "Done",
			Self::Paused => "Paused",
			Self::Dropped => "Dropped",
			Self::Overdue => "Overdue",
			Self::Behind => "Behind",
			Self::OnTrack => "On track",
			Self::Reached => "Reached",
			Self::Open => "In progress",
		}
	}
}

/// How far behind the time gone by progress may fall before it counts as
/// behind.
const PACE_SLACK: f64 = 0.1;

/// Replaces the item with the same date, or adds one, keeping them in date
/// order.
pub(crate) fn upsert_by_date<T>(
	items: &mut Vec<T>,
	date: NaiveDate,
	item: T,
	key: fn(&T) -> NaiveDate,
) {
	match items.binary_search_by_key(&date, key) {
		Ok(index) => items[index] = item,
		Err(index) => items.insert(index, item),
	}
}

/// Progress of a [`Measure::Number`] objective, from its start towards its
/// target. Works the same whether the target is above or below the start.
pub fn number_progress(baseline: f64, target: f64, current: f64) -> Option<f64> {
	let span = target - baseline;
	if !span.is_finite() || span.abs() < f64::EPSILON || !current.is_finite() {
		return None;
	}
	Some(((current - baseline) / span).clamp(0.0, 1.0))
}

/// The share of a time frame gone by on `today`, from 0 to 1, or none when
/// either end is missing.
pub fn elapsed(start: Option<NaiveDate>, due: Option<NaiveDate>, today: NaiveDate) -> Option<f64> {
	let (start, due) = (start?, due?);
	let length = (due - start).num_days();
	if length <= 0 {
		return Some(if today < due { 0.0 } else { 1.0 });
	}
	Some(((today - start).num_days() as f64 / length as f64).clamp(0.0, 1.0))
}

/// The pace an objective with `status`, its time frame and `progress` is
/// going at, on `today`.
pub fn pace(
	status: Status,
	start: Option<NaiveDate>,
	due: Option<NaiveDate>,
	progress: Option<f64>,
	today: NaiveDate,
) -> Pace {
	match status {
		Status::Done => return Pace::Done,
		Status::Paused => return Pace::Paused,
		Status::Dropped => return Pace::Dropped,
		Status::Active => {}
	}
	let Some(due) = due else {
		return Pace::Open;
	};
	if due < today {
		return Pace::Overdue;
	}
	let (Some(start), Some(progress)) = (start, progress) else {
		return Pace::Open;
	};
	let length = (due - start).num_days();
	if length <= 0 || today <= start {
		return Pace::OnTrack;
	}
	if elapsed(Some(start), Some(due), today).is_some_and(|gone| progress + PACE_SLACK < gone) {
		Pace::Behind
	} else {
		Pace::OnTrack
	}
}

/// The mean of the values that are there, or none when there are none.
pub fn mean(values: impl IntoIterator<Item = f64>) -> Option<f64> {
	let (sum, count) = values
		.into_iter()
		.fold((0.0, 0usize), |(sum, count), v| (sum + v, count + 1));
	(count > 0).then(|| sum / count as f64)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn day(text: &str) -> NaiveDate {
		NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
	}

	#[test]
	fn the_timeline_groups_run_from_overdue_to_undated() {
		// A Wednesday, in a week starting on Monday.
		let (today, week) = (day("2026-12-16"), day("2026-12-14"));
		let group = |due| DueGroup::of(Some(day(due)), today, week);
		assert_eq!(group("2026-12-15"), DueGroup::Overdue);
		assert_eq!(group("2026-12-16"), DueGroup::ThisWeek);
		assert_eq!(group("2026-12-20"), DueGroup::ThisWeek);
		assert_eq!(group("2026-12-21"), DueGroup::ThisMonth);
		assert_eq!(group("2026-12-31"), DueGroup::ThisMonth);
		assert_eq!(group("2027-01-01"), DueGroup::NextThreeMonths);
		assert_eq!(group("2027-03-18"), DueGroup::NextThreeMonths);
		assert_eq!(group("2027-03-19"), DueGroup::Later);
		assert_eq!(DueGroup::of(None, today, week), DueGroup::Undated);
	}

	#[test]
	fn elapsed_is_the_share_of_the_time_frame_gone_by() {
		let gone = |start, due, today| elapsed(Some(day(start)), Some(day(due)), day(today));
		assert_eq!(gone("2026-12-01", "2026-12-11", "2026-12-06"), Some(0.5));
		assert_eq!(gone("2026-12-01", "2026-12-11", "2026-11-20"), Some(0.0));
		assert_eq!(gone("2026-12-01", "2026-12-11", "2027-01-20"), Some(1.0));
		assert_eq!(gone("2026-12-01", "2026-12-01", "2026-12-01"), Some(1.0));
		assert_eq!(
			elapsed(None, Some(day("2026-12-11")), day("2026-12-06")),
			None
		);
		assert_eq!(
			elapsed(Some(day("2026-12-01")), None, day("2026-12-06")),
			None
		);
	}

	#[test]
	fn number_progress_goes_either_way_and_stays_in_bounds() {
		assert_eq!(number_progress(0.0, 30.0, 15.0), Some(0.5));
		assert_eq!(number_progress(90.0, 80.0, 85.0), Some(0.5));
		assert_eq!(number_progress(90.0, 80.0, 95.0), Some(0.0));
		assert_eq!(number_progress(0.0, 10.0, 12.0), Some(1.0));
		assert_eq!(number_progress(5.0, 5.0, 5.0), None);
	}

	#[test]
	fn pace_compares_progress_with_the_time_gone_by() {
		let start = Some(day("2026-01-01"));
		let due = Some(day("2026-01-11"));
		let today = day("2026-01-06");
		assert_eq!(
			pace(Status::Active, start, due, Some(0.5), today),
			Pace::OnTrack
		);
		assert_eq!(
			pace(Status::Active, start, due, Some(0.2), today),
			Pace::Behind
		);
		assert_eq!(pace(Status::Active, start, due, None, today), Pace::Open);
		assert_eq!(
			pace(Status::Active, None, None, Some(0.0), today),
			Pace::Open
		);
		assert_eq!(
			pace(Status::Active, start, due, Some(0.9), day("2026-01-12")),
			Pace::Overdue
		);
		assert_eq!(
			pace(Status::Done, start, due, Some(0.0), day("2026-01-12")),
			Pace::Done
		);
	}

	#[test]
	fn upserting_by_date_replaces_the_same_day_and_keeps_order() {
		let mut items = vec![(day("2026-01-03"), 1)];
		upsert_by_date(&mut items, day("2026-01-01"), (day("2026-01-01"), 2), |i| {
			i.0
		});
		upsert_by_date(&mut items, day("2026-01-03"), (day("2026-01-03"), 3), |i| {
			i.0
		});
		assert_eq!(items, [(day("2026-01-01"), 2), (day("2026-01-03"), 3)]);
	}
}

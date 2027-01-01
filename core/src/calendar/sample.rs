//! A made-up day, for screenshots and tests.

use super::*;

/// Sample day used by tests and screenshot generation, so the day view can be
/// exercised without talking to Google.
pub fn sample_snapshot() -> Snapshot {
	let day = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
	let at = |hour, minute| {
		day.and_hms_opt(hour, minute, 0)
			.and_then(|naive| naive.and_local_timezone(Local).single())
			.unwrap_or_else(crate::clock::now)
	};

	let personal = Calendar {
		id: "personal".into(),
		name: "Personal".into(),
		color: colors::calendar("16").unwrap_or(colors::DEFAULT_EVENT),
		primary: true,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	};
	let work = Calendar {
		id: "work".into(),
		name: "Work".into(),
		color: colors::event("6").unwrap_or(colors::DEFAULT_EVENT),
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	};
	let tasks = Calendar {
		id: "tasks".into(),
		name: "Tasks".into(),
		color: colors::event("2").unwrap_or(colors::DEFAULT_EVENT),
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	};

	Snapshot {
		revision: 0,
		calendars: vec![personal.clone(), work.clone(), tasks.clone()],
		events: vec![
			Event {
				all_day: true,
				color: personal.color,
				..Event::new(
					"all-day",
					personal.id.clone(),
					"Team offsite",
					at(0, 0),
					at(0, 0),
				)
			},
			Event {
				color: work.color,
				..Event::new("standup", work.id.clone(), "Standup", at(9, 0), at(9, 30))
			},
			Event {
				color: tasks.color,
				..Event::new(
					"deep",
					tasks.id.clone(),
					"Write the Cal tab",
					at(9, 15),
					at(11, 0),
				)
			},
			Event {
				color: personal.color,
				..Event::new("lunch", personal.id.clone(), "Lunch", at(12, 0), at(13, 0))
			},
			Event {
				color: work.color,
				..Event::new(
					"review",
					work.id.clone(),
					"Design review",
					at(14, 0),
					at(15, 0),
				)
			},
		],
		day,
		fetched_at: at(10, 5),
		notice: None,
	}
}

//! Replace an item with the requested calendar kind, keeping the source until
//! the replacement is confirmed.

use chrono::{DateTime, Duration, Local};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Mutex};

use super::{
	Calendar, Details, Event, EventKind, SaveScope, hidden, operations, prepare_new_event,
};
use crate::{config::CalendarSettings, places, task_db, timeblocking as tb};

static CONVERTING: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	EventToTask,
	TaskToTimeBlock,
}

impl Kind {
	pub fn action(self) -> &'static str {
		match self {
			Self::EventToTask => "Convert to task",
			Self::TaskToTimeBlock => "Convert to time block",
		}
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conversion {
	pub kind: Kind,
	pub warnings: Vec<String>,
	source: Event,
	replacement: Event,
	place: Option<u64>,
	notify_guests: bool,
}

impl Conversion {
	/// A combined pair or a series master needs its own scope editor. An
	/// expanded occurrence can be converted on its own.
	pub fn kind(
		event: &Event,
		settings: &CalendarSettings,
		calendars: &[Calendar],
	) -> Option<Kind> {
		if event.details.all_day_pair.is_some()
			|| event.is_recurring() && !event.is_occurrence()
			|| event.details.attendance.can_reply()
			|| event.id.is_empty()
			|| event.id.starts_with("zenosyne:")
		{
			return None;
		}
		match event.kind(settings, calendars) {
			EventKind::External | EventKind::AppEvent => Some(Kind::EventToTask),
			EventKind::ScheduledTask | EventKind::Task => Some(Kind::TaskToTimeBlock),
			_ => None,
		}
	}

	pub fn plan(
		source: &Event,
		settings: &CalendarSettings,
		calendars: &[Calendar],
		places: &[places::Place],
		event_places: &BTreeMap<String, u64>,
		now: DateTime<Local>,
	) -> Result<Self, String> {
		let kind =
			Self::kind(source, settings, calendars).ok_or("This item cannot be converted.")?;
		if source.details.unconfirmed() {
			return Err("Wait until the original item is saved to Google.".into());
		}
		let destination = settings
			.app_calendar
			.as_deref()
			.or_else(|| {
				calendars
					.iter()
					.find(|c| c.is_app_calendar(settings))
					.map(|c| c.id.as_str())
			})
			.ok_or("Sync Google Calendar to find the Zenosyne calendar before converting.")?;
		let data = tb::metadata(source);
		let place = places::place_of(places, event_places, source);
		let place_text = place
			.and_then(|id| places.iter().find(|place| place.id == id))
			.map(places::location_text);
		let raw_location = &source.details.location;
		let location = if source.is_task() || raw_location.trim().is_empty() {
			place_text.unwrap_or_else(|| raw_location.clone())
		} else {
			raw_location.clone()
		};
		let has_guests =
			!source.details.attendees.is_empty() || !source.details.attendance.guests.is_empty();
		let notify_guests = source.details.attendance.organizer && has_guests;
		let mut warnings = Vec::new();
		if source.is_occurrence() {
			warnings.push("Only this occurrence will convert. The new item won’t repeat.".into());
		}
		if !source.details.meeting.is_empty() {
			warnings.push("The original conference and its join link won’t carry over.".into());
		}
		if notify_guests {
			warnings.push(
				"Guests and replies won’t carry over. Google Calendar will send a cancellation."
					.into(),
			);
		} else if has_guests {
			warnings.push("Guests and replies won’t carry over.".into());
		}
		if kind == Kind::EventToTask {
			warnings.push(
				"Google Calendar attachments and links to the original event won’t carry over."
					.into(),
			);
			if source.calendar_id != destination {
				warnings.push(
					"The task will move to the Zenosyne calendar and use its sharing settings."
						.into(),
				);
			}
		} else if !source.details.link.is_empty() && source.task_ref().is_none() {
			warnings
				.push("Links to the original calendar entry won’t open the replacement.".into());
		}
		if source.details.status == "tentative" {
			warnings.push("The event’s tentative status won’t carry over.".into());
		}
		if !raw_location.trim().is_empty() && *raw_location != location {
			warnings.push("The time block will use the task’s saved place. Its original location text won’t carry over.".into());
		}

		let mut start = source.start;
		let mut end = source.end;
		let mut all_day = source.all_day;
		if kind == Kind::EventToTask
			&& all_day
			&& (end.date_naive() - start.date_naive()).num_days() > 1
		{
			warnings.push("The task will appear on the first day of this multi-day event.".into());
		}
		if kind == Kind::TaskToTimeBlock {
			if source.all_day || source.start.date_naive() == tb::UNDATED {
				let today = super::day_at(now, settings.day_start_hour());
				let day = if start.date_naive() == tb::UNDATED {
					today
				} else {
					start.date_naive()
				};
				start = super::at_clock(day, 9, 0);
				end = start + Duration::minutes(i64::from(settings.task_minutes(data.minutes)));
				all_day = false;
				warnings.push(format!(
					"The time block will start at 09:00 on {} and last {} minutes.",
					day.format("%b %-d"),
					(end - start).num_minutes()
				));
			}
			if source.completed {
				warnings.push("The task’s completion status won’t carry over.".into());
			}
			if data.deadline.is_some() {
				warnings.push("The task’s deadline won’t carry over.".into());
			}
			if data.priority.is_some() {
				warnings.push("The task’s priority won’t carry over.".into());
			}
			if tb::names_block(source) {
				warnings.push("The task will be removed from its current time block.".into());
			}
			if source.task_ref().is_some() {
				warnings.push("The original will be removed from Google Tasks. Any subtasks, nesting, and Google Tasks links won’t carry over.".into());
			}
			if data.all_day_combined {
				warnings.push("The separate all-day display won’t carry over.".into());
			}
			if data.created_at.is_some()
				|| data.ignored
				|| data.backlog_section != tb::BacklogSection::Someday
			{
				warnings
					.push("The task’s creation date and backlog settings won’t carry over.".into());
			}
			if !source.all_day
				&& data.minutes > 0
				&& i64::from(data.minutes) != (end - start).num_minutes()
			{
				warnings.push("The time block will keep the scheduled hours. The separate task estimate won’t carry over.".into());
			}
		}
		if all_day && end.date_naive() <= start.date_naive() {
			end = super::at_clock(
				start
					.date_naive()
					.succ_opt()
					.ok_or("The date is too far ahead.")?,
				0,
				0,
			);
			warnings.push("The task will cover one full day.".into());
		} else if end <= start {
			end = start + Duration::minutes(i64::from(settings.task_minutes(data.minutes)));
			warnings.push("The new item will be given a duration.".into());
		}
		if source.calendar_id != destination
			&& source.details.options.notifications().calendar
			&& !source.details.options.default_reminders.is_empty()
		{
			warnings.push("Calendar default reminders will follow the Zenosyne calendar.".into());
		}

		let target_kind = match kind {
			Kind::EventToTask => "task",
			Kind::TaskToTimeBlock => "time-block",
		};
		let identity = serde_json::json!([source.calendar_id, source.id, target_kind]).to_string();
		let digest = Sha256::digest(identity.as_bytes());
		let id: String = digest[..16]
			.iter()
			.map(|byte| format!("{byte:02x}"))
			.collect();
		let mut projects = source.details.projects.clone();
		for project in data.projects {
			if !projects.contains(&project) {
				projects.push(project);
			}
		}
		let mut labels = source.details.labels.clone();
		for label in data.labels {
			if !labels.contains(&label) {
				labels.push(label);
			}
		}
		let replacement = Event {
			all_day,
			details: Details {
				color_id: data
					.color
					.or_else(|| source.details.color_id.clone())
					.filter(|color| !color.is_empty()),
				description: source.details.description.clone(),
				hidden: source.details.hidden,
				location,
				options: source.details.options.clone(),
				projects,
				labels,
				..Default::default()
			},
			..Event::new(format!("tt{id}"), destination, &source.title, start, end)
		};
		Ok(Self {
			kind,
			warnings,
			source: source.clone(),
			replacement,
			place,
			notify_guests,
		})
	}

	pub fn warn_about_editor_changes(&mut self, unsaved: bool, linked_notes: bool) {
		if unsaved {
			self.warnings
				.push("Unsaved edits won’t carry over. Save them first to include them.".into());
		}
		if linked_notes {
			self.warnings.push(
				"Connected notes will stay in Notes. Their links to this item won’t carry over."
					.into(),
			);
		}
	}

	pub fn review_work_log(&mut self, log: &crate::task_work::WorkLog) -> Result<(), String> {
		if self.kind == Kind::TaskToTimeBlock {
			let key = tb::task_key(&self.source);
			if log.running(&key) {
				return Err("Stop the task’s work timer before converting.".into());
			}
			if log.sessions.iter().any(|work| work.task_key == key) {
				self.warnings
					.push("Recorded work will stay under the original task.".into());
			}
		}
		Ok(())
	}

	/// A stable replacement ID means retrying after a partial failure uses the
	/// same item. Once Google confirms creation, remove only the original.
	pub fn save(self) -> Result<Event, String> {
		let _guard = CONVERTING
			.lock()
			.map_err(|_| "The conversion worker stopped.")?;
		let source = operations::cached_event(&self.source.calendar_id, &self.source.id)?
			.ok_or("The original item is no longer available. Reopen it before converting.")?;
		if source.details.unconfirmed() || source_changed(&self.source, &source) {
			return Err(
				"The original item changed. Reopen it and review the conversion again.".into(),
			);
		}
		let mut saved = self.replacement;
		let location = std::mem::take(&mut saved.details.location);
		if let Some(mut existing) = operations::cached_event(&saved.calendar_id, &saved.id)? {
			if existing.details.unconfirmed() {
				return Err(
					"The replacement is still being saved. Try again after syncing.".into(),
				);
			}
			if !crate::config::isolated() {
				let settings = crate::config::Config::load().calendar;
				let client = super::GoogleClient::from_settings(&settings);
				let token = client.access_token().map_err(|error| error.to_string())?;
				existing =
					super::api::fetch_event(&token, &existing, &existing.id).map_err(|error| {
						format!(
							"Could not verify the existing replacement. The original was kept. {error}"
						)
					})?;
			}
			if replacement_changed(self.kind, &saved, &location, &existing) {
				return Err("A previous conversion created a replacement, and the items now differ. Both were kept. Review them before removing either one.".into());
			}
			saved = existing;
		} else {
			if self.kind == Kind::EventToTask {
				let notes = std::mem::take(&mut saved.details.description);
				let mut task = task_db::open()?.import(&saved)?;
				saved.details.description = notes;
				task.metadata.projects.clone_from(&saved.details.projects);
				task.metadata.labels.clone_from(&saved.details.labels);
				task.metadata.color.clone_from(&saved.details.color_id);
				task.metadata.location = self.place;
				task.metadata.created_at = Some(crate::clock::utc_now());
				saved.details.task_data = Some(task);
			}
			let (mut job, _) = prepare_new_event(
				saved.id.clone(),
				&saved.calendar_id,
				&saved.title,
				&saved.details.description,
				saved.details.color_id.as_deref(),
				saved.start,
				saved.end,
				&[],
				&saved.details.projects,
				&saved.details.labels,
				saved.all_day,
				None,
				Some(&saved.details.options),
				None,
			)?;
			if let operations::Job::Create { task_data, .. } = &mut job {
				task_data.clone_from(&saved.details.task_data);
			}
			let confirmation = operations::submit_event_and_wait(job, &saved).map_err(|error| {
				format!("Could not create the replacement. The original was kept. {error}")
			})?;
			saved.details.link = confirmation.link;
		}

		if !location.is_empty() && saved.details.location.is_empty() {
			saved.details.location.clone_from(&location);
			operations::submit_and_wait(
				operations::Job::Location {
					calendar: saved.calendar_id.clone(), id: saved.id.clone(), location,
				},
				Some(&saved), &saved.calendar_id, &saved.id,
			)
			.map_err(|error| format!("The replacement was created. The original was kept because its location could not be copied. {error}"))?;
		}
		if self.source.details.hidden {
			hidden::set(&saved.calendar_id, &saved.id, true)
				.map_err(|error| format!("The replacement was created. The original was kept because its visibility could not be copied. {error}"))?;
			saved.details.hidden = true;
		}
		if !operations::cached_event(&source.calendar_id, &source.id)?.is_some_and(|event| {
			!event.details.unconfirmed() && !source_changed(&self.source, &event)
		}) {
			return Err(
				"The original changed while the replacement was being saved. Both were kept."
					.into(),
			);
		}
		let delete = if source.is_task() && !source.is_occurrence() {
			operations::Job::DeleteTask {
				task: source.clone(),
				calendar: Some(saved.calendar_id.clone()),
			}
		} else {
			operations::Job::Delete {
				calendar: source.calendar_id.clone(),
				id: source.id.clone(),
				scope: SaveScope::Current,
				notify: self.notify_guests,
				with_tasks: None,
			}
		};
		operations::submit_and_wait(delete, None, &source.calendar_id, &source.id)
			.map_err(|error| format!("The replacement was created, but the original could not be removed. Retry to finish without making another copy. {error}"))?;
		Ok(saved)
	}
}

fn replacement_changed(kind: Kind, expected: &Event, location: &str, current: &Event) -> bool {
	let options = &expected.details.options;
	let current_options = &current.details.options;
	current.is_calendar_task() != (kind == Kind::EventToTask)
		|| current.title != expected.title
		|| current.all_day != expected.all_day
		|| current.start != expected.start
		|| current.end != expected.end
		|| current.details.description != expected.details.description
		|| current.details.color_id != expected.details.color_id
		|| current.details.projects != expected.details.projects
		|| current.details.labels != expected.details.labels
		|| (!current.details.location.is_empty() && current.details.location != location)
		|| !options.same_notifications(current_options)
		|| options.transparency != current_options.transparency
		|| options.visibility != current_options.visibility
		|| options.block_streams != current_options.block_streams
}

fn source_changed(expected: &Event, current: &Event) -> bool {
	// Calendar defaults and resolved colors can change independently of the item.
	let mut expected = expected.clone();
	expected.color = current.color;
	expected
		.details
		.options
		.default_reminders
		.clone_from(&current.details.options.default_reminders);
	expected != *current
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{Snapshot, at_clock, repository};
	use chrono::NaiveDate;

	fn example(id: &str) -> Event {
		let date = NaiveDate::from_ymd_opt(2038, 2, 18).unwrap();
		Event::new(
			id,
			"conversion-external",
			"Prepare for the call",
			at_clock(date, 14, 0),
			at_clock(date, 15, 0),
		)
	}

	fn settings() -> CalendarSettings {
		CalendarSettings {
			app_calendar: Some("conversion-app".into()),
			..CalendarSettings::default()
		}
	}

	fn plan(event: &Event) -> Conversion {
		Conversion::plan(event, &settings(), &[], &[], &BTreeMap::new(), event.start).unwrap()
	}

	fn cached(event: &Event) -> Option<Event> {
		operations::cached_event(&event.calendar_id, &event.id).unwrap()
	}

	fn seed(events: Vec<Event>) {
		assert!(crate::config::isolated());
		let path = task_db::path().unwrap();
		let snapshot = Snapshot {
			revision: 0,
			calendars: Vec::new(),
			day: events[0].start.date_naive(),
			fetched_at: crate::clock::now(),
			events,
			notice: None,
		};
		repository::seed(&path, &snapshot, &[], 0);
	}

	#[test]
	fn conversion_keeps_transferable_fields_for_both_directions() {
		let mut event = example("conversion-fields");
		event.details.description = "Call agenda".into();
		event.details.location = "Room 4".into();
		event.details.color_id = Some("4".into());
		event.details.projects = vec![41];
		event.details.labels = vec!["Planning".into()];
		event.details.meeting = "https://example.test/meeting".into();
		seed(vec![event.clone()]);

		let conversion = plan(&cached(&event).unwrap());
		assert!(
			conversion
				.warnings
				.iter()
				.any(|warning| warning.contains("conference"))
		);
		let task = conversion.save().unwrap();
		assert!(cached(&event).is_none());
		let task = cached(&task).unwrap();
		assert_eq!(task.kind(&settings(), &[]), EventKind::ScheduledTask);
		assert_eq!(task.details.location, event.details.location);
		assert_eq!(tb::metadata(&task).projects, event.details.projects);
		assert_eq!(tb::metadata(&task).labels, event.details.labels);
		assert!(task.details.meeting.is_empty());

		let block = plan(&task).save().unwrap();
		assert!(cached(&task).is_none());
		let block = cached(&block).unwrap();
		assert_eq!(block.kind(&settings(), &[]), EventKind::TimeBlock);
		assert_eq!(block.title, event.title);
		assert_eq!((block.start, block.end), (event.start, event.end));
		assert_eq!(block.details.description, event.details.description);
		assert_eq!(block.details.location, event.details.location);
		assert_eq!(block.details.color_id, event.details.color_id);
		assert_eq!(block.details.projects, event.details.projects);
		assert_eq!(block.details.labels, event.details.labels);
		assert_eq!(Conversion::kind(&block, &settings(), &[]), None);
	}

	#[test]
	fn conversion_warns_before_dropping_details_from_an_all_day_task() {
		let mut task = example("task:conversion-all-day");
		task.calendar_id = "tasks:conversion-list".into();
		task.all_day = true;
		task.start = at_clock(task.start.date_naive(), 0, 0);
		task.end = at_clock(task.start.date_naive().succ_opt().unwrap(), 0, 0);
		task.completed = true;
		task.details.task_data = Some(task_db::TaskData {
			id: 919,
			metadata: tb::Metadata {
				priority: Some(tb::Priority::P2),
				minutes: 45,
				..Default::default()
			},
		});
		seed(vec![task.clone()]);
		let conversion = plan(&cached(&task).unwrap());
		assert_eq!(conversion.kind, Kind::TaskToTimeBlock);
		assert!(
			conversion
				.warnings
				.iter()
				.any(|warning| warning.contains("completion"))
		);
		assert!(
			conversion
				.warnings
				.iter()
				.any(|warning| warning.contains("priority"))
		);
		assert!(
			conversion
				.warnings
				.iter()
				.any(|warning| warning.contains("09:00") && warning.contains("45 minutes"))
		);
		assert_eq!(
			conversion.replacement.start,
			at_clock(task.start.date_naive(), 9, 0)
		);
		assert!(!conversion.replacement.all_day);
		let block = conversion.save().unwrap();
		assert!(cached(&task).is_none());
		assert_eq!(
			cached(&block).unwrap().kind(&settings(), &[]),
			EventKind::TimeBlock
		);
	}

	#[test]
	fn conversion_keeps_source_when_data_has_changed_since_confirmation() {
		let event = example("conversion-stale-source");
		seed(vec![event.clone()]);
		let conversion = plan(&cached(&event).unwrap());
		let replacement = conversion.replacement.clone();
		let mut edited = event;
		edited.details.description = "New description".into();
		seed(vec![edited.clone()]);
		assert!(
			conversion
				.save()
				.unwrap_err()
				.contains("original item changed")
		);
		assert!(cached(&replacement).is_none());
		assert_eq!(
			cached(&edited).unwrap().details.description,
			edited.details.description
		);
	}

	#[test]
	fn conversion_keeps_both_items_if_a_partial_conversion_now_differs() {
		let event = example("conversion-stale-replacement");
		seed(vec![event.clone()]);
		let conversion = plan(&cached(&event).unwrap());
		let mut replacement = conversion.replacement.clone();
		replacement.details.task_data = Some(task_db::TaskData {
			id: 918,
			metadata: Default::default(),
		});
		replacement.title = "Edited replacement".into();
		seed(vec![replacement.clone()]);
		assert!(conversion.save().unwrap_err().contains("Both were kept"));
		assert!(cached(&event).is_some());
		assert_eq!(cached(&replacement).unwrap().title, replacement.title);
	}
}

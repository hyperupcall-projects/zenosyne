//! Which calendars are switched on, the order they are listed in, and the one that
//! new events go on.

use super::*;

/// Whether the source with this id is switched on.
pub fn calendar_enabled(id: &str, settings: &CalendarSettings) -> bool {
	if id.starts_with(ids::TASK_LIST) {
		settings.show_tasks && !settings.disabled.iter().any(|hidden| hidden == id)
	} else {
		!settings.disabled.iter().any(|hidden| hidden == id)
	}
}

/// Switches one source on or off.
pub fn set_source_enabled(
	settings: &mut CalendarSettings,
	calendars: &[Calendar],
	id: &str,
	enabled: bool,
) {
	// Preserve a previous global hide when switching to per-list controls.
	if enabled && id.starts_with(ids::TASK_LIST) && !settings.show_tasks {
		for calendar in calendars.iter().filter(|calendar| calendar.is_task_list()) {
			settings.set_calendar_enabled(&calendar.id, false);
		}
		settings.show_tasks = true;
	}
	settings.set_calendar_enabled(id, enabled);
}

/// Source and per-kind visibility apply to every calendar view, including
/// cached days and task-backed copies of scheduled calendar events.
pub fn event_enabled(calendars: &[Calendar], event: &Event, settings: &CalendarSettings) -> bool {
	let app_calendar = settings.app_calendar.as_deref().or_else(|| {
		calendars
			.iter()
			.find(|calendar| calendar.is_app_calendar(settings))
			.map(|calendar| calendar.id.as_str())
	});
	let kind = sources::ZenosyneSource::of(event, app_calendar.unwrap_or(""));
	!event.details.hidden
		&& calendar_enabled(event.source_id(), settings)
		&& kind.is_none_or(|kind| calendar_enabled(kind.id(), settings))
}

/// A task list's color: the user's choice if there is one, otherwise Google's
/// blue.
pub(super) fn task_color(settings: &CalendarSettings, calendar_id: &str) -> Color {
	settings.task_color(calendar_id).unwrap_or(colors::TASK)
}

pub fn display_sources(calendars: &[Calendar], settings: &CalendarSettings) -> Vec<Calendar> {
	let mut sources: Vec<_> = calendars
		.iter()
		.filter(|calendar| !calendar.is_managed_task_list(settings))
		.cloned()
		.map(|mut calendar| {
			if calendar.is_task_list() {
				calendar.color = task_color(settings, &calendar.id);
			} else if let Some(color) = settings.calendar_colors.get(&calendar.id) {
				calendar.color = color.0;
			}
			calendar
		})
		.collect();
	sources.push(Calendar {
		id: sleep::SOURCE_ID.to_owned(),
		name: "Sleep".to_owned(),
		color: settings.sleep_color(),
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	// Stable sorting appends newly discovered sources in Google's order.
	sources.sort_by_key(|source| {
		settings
			.source_order
			.iter()
			.position(|id| id == &source.id)
			.or_else(|| {
				// Expand the old shared source in place for existing settings.
				source
					.is_task_list()
					.then(|| {
						settings
							.source_order
							.iter()
							.position(|id| id == CalendarSettings::GOOGLE_TASKS_ID)
					})
					.flatten()
			})
			.unwrap_or(usize::MAX)
	});
	sources
}

/// Moves `id` onto `target` in the displayed source order, preserving any
/// saved positions for sources temporarily absent from Google.
///
/// Returns whether the order changed.
pub fn move_source(
	settings: &mut CalendarSettings,
	calendars: &[Calendar],
	id: &str,
	target: &str,
) -> bool {
	let mut order: Vec<_> = display_sources(calendars, settings)
		.into_iter()
		.map(|source| source.id)
		.collect();
	let Some(from) = order.iter().position(|source| source == id) else {
		return false;
	};
	let Some(to) = order.iter().position(|source| source == target) else {
		return false;
	};
	if from == to {
		return false;
	}
	let moved = order.remove(from);
	order.insert(to, moved);
	set_source_order(settings, order);
	true
}

/// Keeps saved positions for sources not present in `order` after the visible
/// ones, in their previous relative order.
pub fn set_source_order(settings: &mut CalendarSettings, mut order: Vec<String>) {
	for saved in &settings.source_order {
		if !order.contains(saved) {
			order.push(saved.clone());
		}
	}
	settings.source_order = order;
}

pub fn default_calendar_id(sources: &[Calendar], settings: &CalendarSettings) -> Option<String> {
	let calendars: Vec<_> = sources
		.iter()
		.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(settings))
		.collect();
	settings
		.default_calendar
		.as_ref()
		.and_then(|id| calendars.iter().find(|calendar| &calendar.id == id))
		.or_else(|| calendars.iter().find(|calendar| calendar.primary))
		.or_else(|| calendars.first())
		.map(|calendar| calendar.id.clone())
}

//! "View in calendar": the items about to be created, laid over the day or
//! week they land in, before anything is written. What it shows is worked out in
//! [`zenosyne_core::calendar::preview`].
use super::*;
use calendar::DraftKind;
pub use zenosyne_core::calendar::preview::{Preview, Proposal, Span, When};

#[derive(Debug, Clone)]
pub enum PreviewAction {
	/// Show what the form would create.
	Open,
	Close,
	Span(Span),
	/// Move by this many days or weeks, depending on the span.
	Shift(i32),
	/// Pick a proposal: it is brought into view and ringed.
	Focus(usize),
	/// Open the day view on this day, from a week column's heading.
	ShowDay(NaiveDate),
}

/// The scrollable holding the preview's hour grid.
pub const GRID_SCROLL: &str = "preview-grid";

/// What the open form would create.
pub fn from_form(state: &State) -> Vec<Proposal> {
	let Some(draft) = &state.inbox.draft else {
		return Vec::new();
	};
	if let Some(kind) = draft.kind.filter(|kind| *kind != DraftKind::Task) {
		return creation::entry(state)
			.map(|entry| vec![from_entry(state, kind, entry)])
			.unwrap_or_default();
	}
	let tokens = draft.quick_tokens(&state.config.projects);
	let title = crate::task_input::remove(&draft.title, tokens.into_iter().map(|t| t.range));
	let today = crate::clock::now().date_naive();
	let when = crate::task_input::date(state.task_editor().date.trim(), today).map(|day| {
		let start = calendar::at_clock(day, 0, 0);
		When {
			start,
			end: start + Duration::days(1),
			all_day: true,
			repeat: None,
		}
	});
	vec![Proposal {
		kind: DraftKind::Task,
		title: title.trim().to_owned(),
		when,
		color: state.config.calendar.task_event_color(),
	}]
}

/// A proposal for the event, time block or habit being filled in.
fn from_entry(state: &State, kind: DraftKind, draft: &calendar::EditDraft) -> Proposal {
	let settings = &state.config.calendar;
	let color = match kind {
		DraftKind::Event => settings
			.calendar_colors
			.get(&draft.calendar_id)
			.map_or_else(
				|| state.calendar.calendar_color(&draft.calendar_id),
				|color| color.0,
			),
		DraftKind::TimeBlock => settings.time_block_color(),
		DraftKind::Habit => settings.habit_color(),
		DraftKind::Sleep => settings.sleep_color(),
		DraftKind::Task => settings.task_event_color(),
	};
	Proposal {
		kind,
		title: draft.title.trim().to_owned(),
		when: Some(When {
			start: draft.start,
			end: draft.end.max(draft.start + Duration::minutes(15)),
			all_day: draft.all_day,
			repeat: draft.rule.repeats().then(|| draft.rule.clone()),
		}),
		color,
	}
}

/// Opens the preview on a set of proposals.
pub fn open(state: &mut State, proposals: Vec<Proposal>, from_form: bool) -> Task<Message> {
	let preview = Preview::new(proposals, from_form, &state.config.calendar);
	state.inbox.preview = Some(preview);
	scroll_to_focus(state)
}

pub(super) fn update(state: &mut State, action: PreviewAction) -> Task<Message> {
	if let PreviewAction::Open = action {
		if state.inbox.draft.as_ref().is_none_or(|draft| draft.saving) {
			return Task::none();
		}
		// The task form keeps its dates in the borrowed workspace; the title's
		// quick-add words are read from the title itself.
		let proposals = from_form(state);
		return open(state, proposals, true);
	}
	let Some(preview) = state.inbox.preview.as_mut() else {
		return Task::none();
	};
	match action {
		PreviewAction::Open => unreachable!(),
		PreviewAction::Close => {
			state.inbox.preview = None;
			Task::none()
		}
		PreviewAction::Span(span) => {
			preview.span = span;
			scroll_to_focus(state)
		}
		PreviewAction::Shift(steps) => {
			preview.shift(steps);
			Task::none()
		}
		PreviewAction::Focus(index) => {
			if preview.pick(index, &state.config.calendar) {
				scroll_to_focus(state)
			} else {
				Task::none()
			}
		}
		PreviewAction::ShowDay(day) => {
			preview.show_day(day);
			Task::none()
		}
	}
}

/// Scrolls the grid so the focused proposal sits a little below the top.
fn scroll_to_focus(state: &State) -> Task<Message> {
	let settings = &state.config.calendar;
	let preview = state.inbox.preview.as_ref();
	let Some(minutes) = preview.and_then(|preview| preview.top_minute(settings)) else {
		return Task::none();
	};
	let y = minutes as f32 * state.calendar.hour_height / 60.0;
	operation::scroll_to(
		Id::new(GRID_SCROLL),
		operation::AbsoluteOffset { x: 0.0, y },
	)
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::Color;

	fn timed(title: &str, day: NaiveDate, hour: u32, hours: i64) -> Proposal {
		let start = calendar::at_clock(day, hour, 0);
		Proposal {
			kind: DraftKind::Event,
			title: title.into(),
			when: Some(When {
				start,
				end: start + Duration::hours(hours),
				all_day: false,
				repeat: None,
			}),
			color: Color::from_rgb(0.2, 0.4, 0.8),
		}
	}

	fn day(text: &str) -> NaiveDate {
		NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
	}

	#[test]
	fn several_proposals_on_different_days_open_the_week_on_the_earliest() {
		let mut state = State::blank();
		let proposals = vec![
			timed("Gym", day("2026-11-12"), 18, 1),
			timed("Dentist", day("2026-11-10"), 9, 1),
			Proposal {
				when: None,
				kind: DraftKind::Task,
				..timed("Call mum", day("2026-11-10"), 0, 1)
			},
		];
		let _ = open(&mut state, proposals, false);
		let preview = state.inbox.preview.as_ref().unwrap();
		assert_eq!(preview.span, Span::Week);
		assert_eq!(preview.anchor, day("2026-11-10"));
		assert_eq!(preview.focus, Some(0));

		// Picking one outside the week brings its week into view.
		state.inbox.preview.as_mut().unwrap().proposals[1] =
			timed("Dentist", day("2026-12-01"), 9, 1);
		let _ = update(&mut state, PreviewAction::Focus(1));
		let preview = state.inbox.preview.as_ref().unwrap();
		assert_eq!(preview.focus, Some(1));
		assert_eq!(preview.anchor, day("2026-12-01"));
	}

	#[test]
	fn proposals_on_one_day_open_the_day_view_and_steps_move_by_the_span() {
		let mut state = State::blank();
		let target = day("2026-11-10");
		let _ = open(
			&mut state,
			vec![timed("A", target, 9, 1), timed("B", target, 9, 2)],
			false,
		);
		assert_eq!(state.inbox.preview.as_ref().unwrap().span, Span::Day);
		let _ = update(&mut state, PreviewAction::Shift(1));
		assert_eq!(
			state.inbox.preview.as_ref().unwrap().anchor,
			target + Duration::days(1)
		);
		let _ = update(&mut state, PreviewAction::Span(Span::Week));
		let _ = update(&mut state, PreviewAction::Shift(-1));
		assert_eq!(
			state.inbox.preview.as_ref().unwrap().anchor,
			target - Duration::days(6)
		);
		let _ = update(&mut state, PreviewAction::ShowDay(target));
		let preview = state.inbox.preview.as_ref().unwrap();
		assert_eq!((preview.span, preview.anchor), (Span::Day, target));
		let _ = update(&mut state, PreviewAction::Close);
		assert!(state.inbox.preview.is_none());
	}

	#[test]
	fn the_form_previews_its_event_and_a_task_with_its_due_date() {
		let mut state = State::blank();
		let _ = super::super::update(&mut state, Action::NewTask);
		let _ = super::super::update(&mut state, Action::Title("Write report".into()));
		let proposals = from_form(&state);
		assert_eq!(proposals.len(), 1);
		assert_eq!(proposals[0].title, "Write report");
		assert!(proposals[0].when.is_none(), "no due date yet");

		state.task_editor_mut().date = "2026-11-20".into();
		let when = from_form(&state)[0].when.clone().unwrap();
		assert!(when.all_day);
		assert_eq!(when.start.date_naive(), day("2026-11-20"));

		let _ = super::super::creation::select(&mut state, DraftKind::Event);
		let proposals = from_form(&state);
		assert_eq!(proposals[0].kind, DraftKind::Event);
		assert_eq!(proposals[0].title, "Write report");
		assert!(!proposals[0].when.as_ref().unwrap().all_day);

		let _ = super::super::update(&mut state, Action::Preview(PreviewAction::Open));
		assert!(state.inbox.preview.as_ref().unwrap().from_form);
		// Closing the form takes the preview with it.
		let _ = super::super::update(&mut state, Action::Cancel);
		assert!(state.inbox.preview.is_none());
	}
}

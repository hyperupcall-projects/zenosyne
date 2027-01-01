use super::*;
use crate::app::Screen;
use crate::habits::{FormAction, Mark};
use iced_test::Simulator;

fn state() -> State {
	let mut state = State::blank();
	state.screen = Screen::Habits;
	state
}

fn add(state: &mut State, id: &str, name: &str) {
	state.habits.library.habits.push(Habit::new(id, name));
	state.habits.recompute();
}

fn act(state: &mut State, action: Action) {
	let _ = crate::app::update(state, Message::Habits(action));
}

/// What a day's log records, without the IDs its entries are given.
fn without_ids(entries: Vec<model::LogEntry>) -> Vec<model::LogEntry> {
	entries
		.into_iter()
		.map(|entry| model::LogEntry {
			id: String::new(),
			..entry
		})
		.collect()
}

fn list(state: &State) -> Simulator<'_, Message> {
	Simulator::with_size(
		iced_test::core::Settings::default(),
		iced::Size::new(320.0, 700.0),
		crate::ui::view(state),
	)
}

fn page(state: &State) -> Simulator<'_, Message> {
	Simulator::with_size(
		iced_test::core::Settings::default(),
		iced::Size::new(PANEL_WIDTH, 4000.0),
		crate::ui::view(state),
	)
}

#[test]
fn an_empty_library_refreshes_without_needing_google() {
	let mut state = state();
	act(&mut state, Action::Refresh);
	assert!(state.habits.error.is_none());
}

#[test]
fn home_shows_the_week_picker_and_daily_habits() {
	let mut state = state();
	add(&mut state, "h", "Stretch");
	let selected = state.calendar.day;
	let first = state.config.calendar.first_day_of_week.week_start(selected);
	let mut ui = list(&state);
	assert!(ui.find("Stretch").is_ok());
	assert!(ui.find("Anytime").is_ok());
	for offset in 0..7 {
		let day = first + Duration::days(offset);
		assert!(ui.find(day.day().to_string().as_str()).is_ok(), "{day}");
	}
}

fn dialog_ui(state: &State) -> Simulator<'_, Message> {
	let size = iced::Size::new(400.0, 500.0);
	Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		day_dialog(state, &Metrics::of(size)),
	)
}

fn entry(state: &State, id: &str, day: NaiveDate) -> model::DayEntry {
	state.habits.library.habit(id).unwrap().entry(day)
}

#[test]
fn a_click_on_a_mark_opens_the_popup_and_only_saving_changes_the_day() {
	let mut state = state();
	add(&mut state, "h", "Stretch");
	let today = state.habits.today();
	let mut ui = list(&state);
	let messages: Vec<_> = {
		let bounds = ui.find("Stretch").unwrap().bounds();
		// Home's single mark is at the trailing edge of the card.
		ui.point_at(iced::Point::new(285.0, bounds.center_y()));
		ui.simulate([
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		ui.into_messages().collect()
	};
	assert!(
		messages
			.iter()
			.any(|m| matches!(m, Message::Habits(Action::OpenDay(id, _)) if id == "h")),
		"{messages:?}"
	);

	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayOutcome(Outcome::Done));
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Unknown,
		"nothing changes before saving"
	);
	act(&mut state, Action::CloseDay);
	assert!(state.habits.day_dialog.is_none());
	assert!(state.habits.library.habit("h").unwrap().marks.is_empty());

	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayOutcome(Outcome::Done));
	act(&mut state, Action::SaveDay);
	assert!(state.habits.day_dialog.is_none());
	let computed = state.habits.computed("h").unwrap();
	assert_eq!(computed.status(today), Status::Yes);
	assert!(computed.score(today) > 0.0);

	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayOutcome(Outcome::NotDone));
	act(&mut state, Action::SaveDay);
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Unknown
	);
}

#[test]
fn the_popup_shows_all_that_each_habit_can_record() {
	let mut state = state();
	add(&mut state, "h", "Smoke");
	let today = state.habits.today();
	let habit = state.habits.library.habit_mut("h").unwrap();
	habit.kind = Kind::No;
	habit.question = "Did you stay off them?".into();
	habit.skip_days = true;
	habit.question_marks = true;
	habit.measure = Some(model::Measure {
		unit: "cigarettes".into(),
		target: Some(5.0),
		days: 1,
	});
	state.habits.recompute();
	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayOutcome(Outcome::Done));
	let mut ui = dialog_ui(&state);
	for label in [
		"Did you stay off them?",
		"Avoided it",
		"Slipped",
		"Skipped",
		"+ Add entry",
		"Target: At most 5 cigarettes per day",
	] {
		assert!(ui.find(label).is_ok(), "{label}");
	}
	assert!(ui.find("Not sure").is_err(), "the logs answer it");
	assert!(
		ui.find("Value in cigarettes").is_err(),
		"amounts go on each entry"
	);
}

#[test]
fn the_popup_logs_each_slip_and_urge_with_its_time() {
	use chrono::{NaiveTime, TimeZone};
	use model::LogEntry;
	let mut state = state();
	add(&mut state, "h", "Smoke");
	let today = state.habits.today();
	let habit = state.habits.library.habit_mut("h").unwrap();
	habit.kind = Kind::No;
	habit.created = Some(today);
	// A count from before times were kept.
	habit.resisted.insert(today, 1);
	state.habits.recompute();
	let at = |hour, minute| {
		chrono::Local
			.from_local_datetime(&today.and_hms_opt(hour, minute, 7).unwrap())
			.unwrap()
			.with_timezone(&chrono::Utc)
	};
	let time = |hour, minute| NaiveTime::from_hms_opt(hour, minute, 0);
	let dialog = |state: &State| state.habits.day_dialog.clone().unwrap();

	act(&mut state, Action::OpenDay("h".into(), today));
	assert_eq!(dialog(&state).view, Outcome::NotDone, "avoided shows first");
	{
		let _clock = crate::clock::freeze(at(9, 30));
		act(&mut state, Action::LogAdd(Log::Resisted));
	}
	let times: Vec<String> = dialog(&state)
		.resisted
		.into_iter()
		.map(|row| row.time)
		.collect();
	assert_eq!(times, ["", "09:30"]);
	{
		let ui = dialog_ui(&state);
		let mut ui = ui;
		assert!(ui.find("+ Add entry").is_ok());
	}

	act(&mut state, Action::DayOutcome(Outcome::Done));
	assert_eq!(
		dialog(&state).outcome,
		Outcome::NotDone,
		"nothing slipped yet"
	);
	assert_eq!(
		dialog(&state).resisted.len(),
		2,
		"switching keeps the other log"
	);
	{
		let mut ui = dialog_ui(&state);
		assert!(ui.find("+ Add entry").is_ok());
	}
	{
		let _clock = crate::clock::freeze(at(14, 5));
		act(&mut state, Action::LogAdd(Log::Happened));
		act(&mut state, Action::LogAdd(Log::Happened));
	}
	assert_eq!(dialog(&state).outcome, Outcome::Done, "a slip answers it");
	act(
		&mut state,
		Action::LogTime(Log::Happened, 0, "8.05p".into()),
	);
	act(&mut state, Action::LogTime(Log::Happened, 1, "11p".into()));
	act(&mut state, Action::DayOutcome(Outcome::NotDone));
	assert_eq!(dialog(&state).outcome, Outcome::Done, "still slipped");
	act(&mut state, Action::SaveDay);

	let habit = state.habits.library.habit("h").unwrap();
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Slipped(2)
	);
	assert_eq!(
		without_ids(habit.happened_log_on(today)),
		vec![
			LogEntry::new(time(20, 5), None),
			LogEntry::new(time(23, 0), None)
		]
	);
	assert_eq!(habit.resisted_on(today), 2);
	assert_eq!(
		without_ids(habit.resisted_log_on(today))[1],
		LogEntry::new(time(9, 30), None)
	);

	act(&mut state, Action::OpenDay("h".into(), today));
	assert_eq!(dialog(&state).view, Outcome::Done, "slips show first");
	act(
		&mut state,
		Action::LogTime(Log::Happened, 0, "half eight".into()),
	);
	act(&mut state, Action::SaveDay);
	assert!(dialog(&state).error.unwrap().contains("half eight"));
	act(&mut state, Action::LogRemove(Log::Happened, 0));
	act(&mut state, Action::LogRemove(Log::Happened, 0));
	assert_eq!(dialog(&state).outcome, Outcome::NotDone, "none left");
	act(&mut state, Action::LogRemove(Log::Resisted, 0));
	act(&mut state, Action::SaveDay);
	let habit = state.habits.library.habit("h").unwrap();
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Clean
	);
	assert!(habit.happened_log_on(today).is_empty());
	assert_eq!(habit.resisted_on(today), 1);
}

#[test]
fn each_entry_records_how_long_in_the_unit() {
	use chrono::NaiveTime;
	use model::LogEntry;
	for kind in [Kind::No, Kind::Yes] {
		let mut state = state();
		add(&mut state, "h", "Reading");
		let today = state.habits.today();
		let habit = state.habits.library.habit_mut("h").unwrap();
		habit.kind = kind;
		habit.created = Some(today);
		habit.measure = Some(model::Measure {
			unit: "mins".into(),
			target: None,
			days: 1,
		});
		state.habits.recompute();
		act(&mut state, Action::OpenDay("h".into(), today));
		act(&mut state, Action::DayOutcome(Outcome::Done));
		if kind == Kind::No {
			act(&mut state, Action::LogAdd(Log::Happened));
		}
		act(&mut state, Action::LogAdd(Log::Happened));
		act(
			&mut state,
			Action::LogTime(Log::Happened, 0, "8:05pm".into()),
		);
		act(&mut state, Action::LogAmount(Log::Happened, 0, "6".into()));
		act(
			&mut state,
			Action::LogTime(Log::Happened, 1, "23:00".into()),
		);
		act(
			&mut state,
			Action::LogAmount(Log::Happened, 1, "12m".into()),
		);
		{
			let mut ui = dialog_ui(&state);
			assert!(ui.find("mins").is_ok(), "{kind:?}");
			assert!(ui.find("Total: 18 mins").is_ok(), "{kind:?}");
		}
		act(&mut state, Action::SaveDay);
		assert!(state.habits.day_dialog.is_none(), "{kind:?}");
		let habit = state.habits.library.habit("h").unwrap();
		assert_eq!(
			without_ids(habit.happened_log_on(today)),
			vec![
				LogEntry::new(NaiveTime::from_hms_opt(20, 5, 0), Some(6.0)),
				LogEntry::new(NaiveTime::from_hms_opt(23, 0, 0), Some(12.0)),
			],
			"{kind:?}"
		);
		assert_eq!(habit.value_on(today), Some(18.0), "{kind:?}");
		assert_eq!(habit.times_on(today), 2, "{kind:?}");
	}
}

#[test]
fn the_popup_records_every_value_of_an_avoided_habit_at_once() {
	let mut state = state();
	add(&mut state, "h", "Smoke");
	let today = state.habits.today();
	let habit = state.habits.library.habit_mut("h").unwrap();
	habit.kind = Kind::No;
	habit.created = Some(today);
	habit.measure = Some(model::Measure {
		unit: String::new(),
		target: None,
		days: 1,
	});
	state.habits.recompute();
	act(&mut state, Action::OpenDay("h".into(), today));
	assert_eq!(
		state.habits.day_dialog.as_ref().unwrap().outcome,
		Outcome::NotDone,
		"not having done it is the starting point"
	);
	act(&mut state, Action::StepResisted(true));
	act(&mut state, Action::StepResisted(true));
	act(&mut state, Action::StepResisted(false));
	act(&mut state, Action::DayValue("2.5".into()));
	assert_eq!(
		state.habits.day_dialog.as_ref().unwrap().outcome,
		Outcome::NotDone,
		"a number does not mean it slipped"
	);
	assert_eq!(entry(&state, "h", today).resisted, 0, "not saved yet");
	act(&mut state, Action::SaveDay);
	let saved = entry(&state, "h", today);
	assert_eq!((saved.resisted, saved.value), (1, Some(2.5)));
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Clean
	);

	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayOutcome(Outcome::Done));
	act(&mut state, Action::StepTimes(true));
	act(&mut state, Action::StepTimes(true));
	act(&mut state, Action::StepTimes(true));
	act(&mut state, Action::StepTimes(false));
	act(&mut state, Action::SaveDay);
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Slipped(2)
	);
	assert_eq!(entry(&state, "h", today).resisted, 1, "both are kept");
}

#[test]
fn times_never_step_below_one_and_a_times_goal_starts_complete() {
	let mut state = state();
	add(&mut state, "h", "Water");
	let today = state.habits.today();
	state.habits.library.habit_mut("h").unwrap().frequency =
		crate::habits::Frequency::TimesPerDay { times: 3 };
	state.habits.recompute();
	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayOutcome(Outcome::Done));
	assert_eq!(state.habits.day_dialog.as_ref().unwrap().times(), 3);
	act(&mut state, Action::StepTimes(false));
	act(&mut state, Action::SaveDay);
	assert_eq!(
		state.habits.computed("h").unwrap().status(today),
		Status::Partial(2)
	);
	act(&mut state, Action::OpenDay("h".into(), today));
	for _ in 0..5 {
		act(&mut state, Action::StepTimes(false));
	}
	assert_eq!(state.habits.day_dialog.as_ref().unwrap().times(), 1);
}

#[test]
fn a_value_on_a_habit_to_do_means_it_was_done_unless_changed_back() {
	let mut state = state();
	add(&mut state, "h", "Run");
	let today = state.habits.today();
	state.habits.library.habit_mut("h").unwrap().measure = Some(model::Measure {
		unit: "miles".into(),
		target: Some(2.0),
		days: 1,
	});
	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayValue("0".into()));
	assert_eq!(
		state.habits.day_dialog.as_ref().unwrap().outcome,
		Outcome::NotDone
	);
	act(&mut state, Action::DayValue("1".into()));
	assert_eq!(
		state.habits.day_dialog.as_ref().unwrap().outcome,
		Outcome::Done
	);
	act(&mut state, Action::DayOutcome(Outcome::NotDone));
	assert!(
		dialog_ui(&state).find("Value in miles").is_err(),
		"\"Didn't\" has nothing to measure"
	);
	act(&mut state, Action::SaveDay);
	let saved = entry(&state, "h", today);
	assert_eq!((saved.outcome, saved.value), (Outcome::NotDone, None));
}

#[test]
fn each_resisted_urge_records_an_amount() {
	let mut state = state();
	add(&mut state, "h", "Snack");
	let today = state.habits.today();
	let habit = state.habits.library.habit_mut("h").unwrap();
	habit.kind = Kind::No;
	habit.measure = Some(model::Measure {
		unit: "lbs".into(),
		target: None,
		days: 1,
	});
	state.habits.recompute();
	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::LogAdd(Log::Resisted));
	assert!(dialog_ui(&state).find("lbs").is_ok());
	act(
		&mut state,
		Action::LogAmount(Log::Resisted, 0, "2.5".into()),
	);
	act(
		&mut state,
		Action::LogNote(Log::Resisted, 0, " after lunch ".into()),
	);
	act(&mut state, Action::SaveDay);
	let log = state
		.habits
		.library
		.habit("h")
		.unwrap()
		.resisted_log_on(today);
	assert_eq!(log.len(), 1);
	assert_eq!(log[0].amount(), Some(2.5));
	assert_eq!(log[0].note, "after lunch");
	act(&mut state, Action::OpenDay("h".into(), today));
	assert!(
		dialog_ui(&state).find("Value in lbs").is_err(),
		"\"Avoided it\" has no value of its own"
	);
}

#[test]
fn a_value_that_cannot_be_read_keeps_the_popup_open_and_saves_nothing() {
	let mut state = state();
	add(&mut state, "h", "Run");
	let today = state.habits.today();
	state.habits.library.habit_mut("h").unwrap().measure = Some(model::Measure {
		unit: String::new(),
		target: None,
		days: 1,
	});
	for bad in ["lots", "-1", "inf", "NaN"] {
		act(&mut state, Action::OpenDay("h".into(), today));
		act(&mut state, Action::DayOutcome(Outcome::Done));
		act(&mut state, Action::DayValue(bad.into()));
		act(&mut state, Action::SaveDay);
		let dialog = state.habits.day_dialog.as_ref().unwrap();
		assert!(dialog.error.is_some(), "{bad}");
		assert!(state.habits.library.habit("h").unwrap().marks.is_empty());
	}
	act(&mut state, Action::DayValue("".into()));
	assert_eq!(state.habits.day_dialog.as_ref().unwrap().error, None);
	act(&mut state, Action::SaveDay);
	assert!(state.habits.day_dialog.is_none(), "blank is no value");
}

#[test]
fn saved_values_reopen_in_full() {
	let mut state = state();
	add(&mut state, "h", "Run");
	let today = state.habits.today();
	state.habits.library.habit_mut("h").unwrap().measure = Some(model::Measure {
		unit: String::new(),
		target: None,
		days: 1,
	});
	act(&mut state, Action::OpenDay("h".into(), today));
	act(&mut state, Action::DayValue("0.125".into()));
	act(&mut state, Action::SaveDay);
	act(&mut state, Action::OpenDay("h".into(), today));
	let dialog = state.habits.day_dialog.as_ref().unwrap();
	assert_eq!(dialog.value, "0.125");
	assert_eq!(dialog.outcome, Outcome::Done);
}

#[test]
fn clicking_a_name_opens_the_extended_view() {
	let mut state = state();
	add(&mut state, "h", "Stretch");
	let mut ui = list(&state);
	ui.click("Stretch").unwrap();
	let messages: Vec<Message> = ui.into_messages().collect();
	for message in messages {
		let _ = crate::app::update(&mut state, message);
	}
	assert_eq!(state.habits.selected.as_deref(), Some("h"));
}

#[test]
fn statistics_groups_by_life_area_with_an_area_filter() {
	use zenosyne_core::config::LifeArea;
	use zenosyne_core::habits::tracker::Tab;

	let mut state = state();
	add(&mut state, "h", "Stretch");
	add(&mut state, "r", "Read");
	state
		.config
		.projects
		.areas
		.push(LifeArea::new(2, "Health".into()));
	let habit = state.habits.library.habit_mut("h").unwrap();
	habit.area = 2;
	habit.section = Some("legacy".into());
	state.habits.library.sections.push(model::Section {
		id: "legacy".into(),
		name: "Old section".into(),
		collapsed: true,
	});
	act(&mut state, Action::ChooseTab(Tab::Statistics));
	assert!(list(&state).find("Health").is_ok());
	assert!(list(&state).find("Other").is_ok());
	assert!(list(&state).find("Old section").is_err());
	act(&mut state, Action::StatisticsArea(Some(2)));
	assert!(list(&state).find("Stretch").is_ok());
	assert!(list(&state).find("Read").is_err());

	act(&mut state, Action::ChooseTab(Tab::Settings));
	assert!(list(&state).find("Export all as CSV").is_ok());
}

#[test]
fn the_notes_field_takes_several_lines_and_shows_what_was_saved() {
	use iced::widget::text_editor::{Action as Editor, Edit};
	use std::sync::Arc;
	let mut state = state();
	act(&mut state, Action::New);
	form_action(&mut state, FormAction::Name("Stretch".into()));
	let edit = |state: &mut State, edit: Edit| {
		let _ = crate::app::update(
			state,
			Message::Event(EventMessage::FormEdited(
				FormField::HabitNotes,
				crate::editor::Action::Editor(Editor::Edit(edit)),
			)),
		);
	};
	edit(&mut state, Edit::Paste(Arc::new("one".to_owned())));
	edit(&mut state, Edit::Enter);
	edit(&mut state, Edit::Paste(Arc::new("two".to_owned())));
	act(&mut state, Action::SaveForm);
	let id = state.habits.selected.clone().unwrap();
	assert_eq!(state.habits.library.habit(&id).unwrap().notes, "one\ntwo");
	assert_eq!(state.form_editors.habit_notes.text().trim(), "");

	// Opening it again puts the text back in the editor.
	act(&mut state, Action::EditHabit(id));
	assert_eq!(state.form_editors.habit_notes.text().trim(), "one\ntwo");
	act(&mut state, Action::CancelEdit);
	assert_eq!(state.form_editors.habit_notes.text().trim(), "");
}

#[test]
fn the_extended_view_renders_the_habit_name_and_question() {
	let mut state = state();
	add(&mut state, "h", "Meditate");
	let today = state.habits.today();
	let habit = state.habits.library.habit_mut("h").unwrap();
	habit.question = "Did you meditate?".into();
	for back in 0..90 {
		if back % 7 != 3 {
			habit.marks.insert(today - Duration::days(back), Mark::Yes);
		}
	}
	state.habits.recompute();
	act(&mut state, Action::Open("h".into()));
	let mut ui = page(&state);
	assert!(ui.find("Meditate").is_ok());
	assert!(ui.find("Did you meditate?").is_ok());
}

fn form_action(state: &mut State, action: FormAction) {
	act(state, Action::Form(action));
}

#[test]
fn avoiding_is_a_success_from_the_first_day_and_a_slip_is_recorded_in_the_popup() {
	let mut state = state();
	act(&mut state, Action::New);
	form_action(&mut state, FormAction::HabitKind(Kind::No));
	form_action(&mut state, FormAction::Name("Smoke".into()));
	{
		let mut ui = page(&state);
		assert!(ui.find("Frequency").is_err(), "the goal is never");
	}
	act(&mut state, Action::SaveForm);
	let today = state.habits.today();
	let id = state.habits.selected.clone().unwrap();
	let computed = state.habits.computed(&id).unwrap();
	assert_eq!(computed.status(today), Status::Clean);
	assert!(computed.score(today) > 0.0, "already going well");
	act(&mut state, Action::OpenDay(id.clone(), today));
	act(&mut state, Action::DayOutcome(Outcome::Done));
	act(&mut state, Action::LogAdd(Log::Happened));
	act(&mut state, Action::SaveDay);
	assert_eq!(
		state.habits.computed(&id).unwrap().status(today),
		Status::Slipped(1)
	);
	let mut ui = page(&state);
	assert!(ui.find("Never").is_ok());
	assert!(ui.find("Calendar events").is_err());
}

#[test]
fn either_kind_of_habit_can_track_a_value_with_a_target() {
	for (kind, words) in [
		(Kind::Yes, "At least 2.5 miles per week"),
		(Kind::No, "At most 2.5 miles per week"),
	] {
		let mut state = state();
		act(&mut state, Action::New);
		form_action(&mut state, FormAction::HabitKind(kind));
		form_action(&mut state, FormAction::Name("Run".into()));
		form_action(&mut state, FormAction::Measured(true));
		{
			let mut ui = page(&state);
			assert!(ui.find("Target").is_ok());
		}
		form_action(&mut state, FormAction::Target("nope".into()));
		act(&mut state, Action::SaveForm);
		assert!(state.habits.form.as_ref().unwrap().error.is_some());
		form_action(&mut state, FormAction::Target("2.5".into()));
		form_action(&mut state, FormAction::Unit(" miles ".into()));
		form_action(&mut state, FormAction::TargetDays(7));
		act(&mut state, Action::SaveForm);
		let id = state.habits.selected.clone().unwrap();
		let habit = state.habits.library.habit(&id).unwrap();
		let measure = habit.measure.clone().unwrap();
		assert_eq!(habit.kind, kind);
		assert_eq!(measure.unit, "miles");
		assert_eq!(measure.label(kind), words);

		// The page has the chart, and shows the words.
		{
			let mut ui = page(&state);
			assert!(ui.find(words).is_ok());
			assert!(ui.find("Value").is_ok());
		}

		// Reopening shows what was saved, and a habit keeps its kind.
		act(&mut state, Action::EditHabit(id.clone()));
		form_action(&mut state, FormAction::HabitKind(Kind::Yes));
		form_action(&mut state, FormAction::HabitKind(Kind::No));
		let form = state.habits.form.as_ref().unwrap();
		assert_eq!(form.habit_kind, kind);
		assert_eq!((form.target.as_str(), form.target_days), ("2.5", 7));

		// Turning it off hides the chart and keeps what was recorded.
		act(&mut state, Action::CancelEdit);
		let today = state.habits.today();
		act(&mut state, Action::OpenDay(id.clone(), today));
		act(&mut state, Action::DayValue("3".into()));
		act(&mut state, Action::SaveDay);
		act(&mut state, Action::EditHabit(id.clone()));
		form_action(&mut state, FormAction::Measured(false));
		act(&mut state, Action::SaveForm);
		let habit = state.habits.library.habit(&id).unwrap();
		assert!(habit.measure.is_none());
		assert_eq!(habit.value_on(today), Some(3.0));
		assert!(page(&state).find("Value").is_err());
	}
}

#[test]
fn a_value_needs_no_target_and_a_habit_without_one_has_no_chart() {
	let mut state = state();
	add(&mut state, "plain", "Plain");
	act(&mut state, Action::Open("plain".into()));
	assert!(page(&state).find("Value").is_err());

	act(&mut state, Action::New);
	form_action(&mut state, FormAction::Name("Run".into()));
	form_action(&mut state, FormAction::Measured(true));
	act(&mut state, Action::SaveForm);
	let id = state.habits.selected.clone().unwrap();
	assert_eq!(
		state.habits.library.habit(&id).unwrap().measure,
		Some(model::Measure {
			unit: String::new(),
			target: None,
			days: 1
		})
	);
	assert!(page(&state).find("Value").is_ok());
	assert!(page(&state).find("Tracking a value").is_ok());
}

#[test]
fn extra_times_recorded_in_the_popup_count_the_same() {
	let mut state = state();
	add(&mut state, "h", "Stretch");
	add(&mut state, "once", "Once");
	let today = state.habits.today();
	for id in ["h", "once"] {
		act(&mut state, Action::OpenDay(id.into(), today));
		act(&mut state, Action::DayOutcome(Outcome::Done));
		if id == "h" {
			assert!(dialog_ui(&state).find("+ Add entry").is_ok());
			act(&mut state, Action::StepTimes(true));
			act(&mut state, Action::StepTimes(true));
		}
		act(&mut state, Action::SaveDay);
	}
	let habit = state.habits.library.habit("h").unwrap();
	assert_eq!(habit.times_on(today), 3);
	let (h, once) = (
		state.habits.computed("h").unwrap(),
		state.habits.computed("once").unwrap(),
	);
	assert_eq!(h.status(today), Status::Yes);
	assert_eq!(h.score(today), once.score(today));
	assert_eq!(h.total(), once.total());
}

#[test]
fn the_form_saves_a_habits_icons() {
	let mut state = state();
	add(&mut state, "h", "Read");
	act(&mut state, Action::EditHabit("h".into()));
	form_action(&mut state, FormAction::Icons(Icons::Faces));
	act(&mut state, Action::SaveForm);
	let habit = state.habits.library.habit("h").unwrap();
	assert_eq!(habit.icons, Icons::Faces);
	act(&mut state, Action::EditHabit("h".into()));
	assert_eq!(state.habits.form.as_ref().unwrap().icons, Icons::Faces);
}

#[test]
fn saving_the_form_validates_then_stores_each_goal() {
	let mut state = state();
	act(&mut state, Action::New);
	act(&mut state, Action::SaveForm);
	assert!(state.habits.form.as_ref().unwrap().error.is_some());

	form_action(&mut state, FormAction::Name("Water".into()));
	form_action(&mut state, FormAction::PerDay("0".into()));
	act(&mut state, Action::SaveForm);
	assert!(state.habits.form.as_ref().unwrap().error.is_some());

	for (action, expected) in [
		(
			FormAction::PerDay("8".into()),
			crate::habits::Frequency::TimesPerDay { times: 8 },
		),
		(
			FormAction::PerWeek("2".into()),
			crate::habits::Frequency::Interval { times: 2, days: 7 },
		),
		(
			FormAction::PerMonth("5".into()),
			crate::habits::Frequency::Interval { times: 5, days: 30 },
		),
		(
			FormAction::EveryDays("3".into()),
			crate::habits::Frequency::Interval { times: 1, days: 3 },
		),
		(
			FormAction::InDays("9".into()),
			crate::habits::Frequency::Interval { times: 3, days: 9 },
		),
	] {
		form_action(&mut state, action);
		assert_eq!(
			state.habits.form.as_ref().unwrap().frequency(),
			Ok(expected)
		);
	}
	form_action(&mut state, FormAction::Kind(FrequencyKind::Weekdays));
	form_action(&mut state, FormAction::SkipDays(true));
	form_action(&mut state, FormAction::QuestionMarks(true));
	act(&mut state, Action::SaveForm);
	assert!(state.habits.form.is_none());
	let habit = state.habits.selected_habit().unwrap();
	assert_eq!(habit.name, "Water");
	assert_eq!(habit.frequency.label(), "Every Monday");
	assert!(habit.skip_days && habit.question_marks);

	// Reopening shows what was saved.
	let id = habit.id.clone();
	act(&mut state, Action::EditHabit(id));
	let form = state.habits.form.as_ref().unwrap();
	assert_eq!(form.kind, FrequencyKind::Weekdays);
	assert!(form.skip_days);
}

#[test]
fn archiving_hides_and_deleting_removes() {
	let mut state = state();
	add(&mut state, "h", "Stretch");
	act(&mut state, Action::ToggleArchived("h".into()));
	assert!(state.habits.visible().is_empty());
	act(&mut state, Action::HideArchived(false));
	assert_eq!(state.habits.visible().len(), 1);

	act(&mut state, Action::DeleteRequested("h".into()));
	assert!(state.habits.confirm_delete.is_some());
	act(&mut state, Action::DeleteCancelled);
	assert_eq!(state.habits.library.habits.len(), 1);
	act(&mut state, Action::Deleted("h".into(), Ok(())));
	assert!(state.habits.library.habits.is_empty());
}

fn series(
	id: &str,
	title: &str,
	rule: &str,
	habit: Option<&str>,
) -> crate::calendar::api::HabitEvent {
	let day = NaiveDate::from_ymd_opt(2026, 10, 28).unwrap();
	crate::calendar::api::HabitEvent {
		id: id.into(),
		calendar_id: "zenosyne".into(),
		title: title.into(),
		notes: String::new(),
		start: crate::calendar::at_clock(day, 9, 0),
		end: crate::calendar::at_clock(day, 9, 30),
		recurrence: vec![rule.to_owned()],
		color_id: None,
		habit_id: habit.map(str::to_owned),
	}
}

fn load(
	state: &mut State,
	series: Vec<crate::calendar::api::HabitEvent>,
	done: Vec<(&str, NaiveDate)>,
) {
	let completions = done
		.into_iter()
		.map(|(id, day)| crate::calendar::api::HabitCompletion {
			series_id: id.into(),
			day,
		})
		.collect();
	act(
		state,
		Action::Loaded(Ok(crate::calendar::api::HabitListing {
			series,
			completions,
		})),
	);
}

#[test]
fn one_habit_holds_any_number_of_events_and_an_unknown_link_restores_it() {
	let mut state = state();
	add(&mut state, "h", "Run");
	load(
		&mut state,
		vec![
			series("morning", "Morning run", "RRULE:FREQ=DAILY", Some("h")),
			series("evening", "Evening run", "RRULE:FREQ=DAILY", Some("h")),
			series("other", "Yoga", "RRULE:FREQ=DAILY", Some("elsewhere")),
		],
		vec![],
	);
	assert_eq!(state.habits.events_of("h").len(), 2);
	assert_eq!(
		state.habits.library.habit("elsewhere").unwrap().name,
		"Yoga"
	);
}

#[test]
fn a_linked_event_is_listed_on_the_habit_and_a_link_is_remembered() {
	let mut state = state();
	add(&mut state, "h", "Run");
	load(
		&mut state,
		vec![series("e", "Morning run", "RRULE:FREQ=DAILY", Some("h"))],
		vec![],
	);
	act(&mut state, Action::Open("h".into()));
	let mut ui = page(&state);
	assert!(ui.find("Run").is_ok());
	assert!(ui.find("Morning run").is_err());
	assert_eq!(state.habits.events_of("h")[0].title, "Run");
	assert!(ui.find("Add event").is_ok());
	assert!(ui.find("Disconnect").is_ok());
	drop(ui);

	act(&mut state, Action::Linked("e".into(), None, Ok(())));
	assert!(state.habits.events_of("h").is_empty());
	load(
		&mut state,
		vec![series("e", "Morning run", "RRULE:FREQ=DAILY", None)],
		vec![],
	);
	assert_eq!(state.habits.library.habits.len(), 1, "it stays let go of");
}

#[test]
fn completing_an_occurrence_counts_towards_its_habit() {
	let mut state = state();
	add(&mut state, "h", "Run");
	load(
		&mut state,
		vec![series("e", "Run", "RRULE:FREQ=DAILY", Some("h"))],
		vec![],
	);
	let mut event = crate::calendar::sample_snapshot().events[0].clone();
	event.id = "instance".into();
	event.details.habit = true;
	event.details.recurring_event_id = Some("e".into());
	event.completed = true;
	let day = event.start.date_naive();
	act(
		&mut state,
		Action::CompletionSaved("instance".into(), Ok(event.clone())),
	);
	assert_eq!(
		state.habits.library.habit("h").unwrap().marks[&day],
		Mark::Reps(1)
	);
	event.completed = false;
	act(
		&mut state,
		Action::CompletionSaved("instance".into(), Ok(event)),
	);
	assert!(
		!state
			.habits
			.library
			.habit("h")
			.unwrap()
			.marks
			.contains_key(&day)
	);
}

#[test]
fn a_new_event_counts_towards_the_habit_it_names_or_a_new_one() {
	let mut state = state();
	add(&mut state, "h", "Stretch");
	let (id, _) = crate::habits::habit_for_new_event(&mut state, " stretch ");
	assert_eq!(id, "h");
	let (id, _) = crate::habits::habit_for_new_event(&mut state, "Read");
	assert_ne!(id, "h");
	assert_eq!(state.habits.library.habit(&id).unwrap().name, "Read");
}

#[test]
fn a_page_opens_in_the_floating_window_and_gives_way_to_the_month() {
	let mut state = state();
	state.main_window = Some(iced::window::Id::unique());
	add(&mut state, "h", "Stretch");
	assert!(!state.habit_panel_open());
	act(&mut state, Action::Open("h".into()));
	assert!(state.habit_panel_open());
	assert!(state.floating_editors());
	assert!(state.editor_window.is_some());

	act(&mut state, Action::ShowOnCalendar("h".into()));
	assert!(state.monthly());
	assert_eq!(state.habits.calendar_habit.as_deref(), Some("h"));
	assert!(!state.habit_panel_open());
	act(&mut state, Action::CloseCalendar);
	assert!(!state.monthly());
	assert_eq!(
		state.habits.selected.as_deref(),
		Some("h"),
		"back to the page"
	);
}

#[test]
fn saving_and_loading_keeps_a_library_and_bad_contents_are_not_overwritten() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("test.sqlite3");
	let mut state = state();
	state.habits.keep_in(Some(path.clone()));
	add(&mut state, "h", "Stretch");
	crate::habits::write_for_test(&state, &path);
	let mut reopened = crate::habits::Store::default();
	reopened.keep_in(Some(path.clone()));
	assert_eq!(reopened.library.habits[0].name, "Stretch");

	// The table refuses a value of the wrong type, so the damage is one it
	// stores but the app cannot read.
	rusqlite::Connection::open(&path)
		.unwrap()
		.execute("UPDATE habits SET created='not a date'", [])
		.unwrap();
	let mut broken = crate::habits::Store::default();
	broken.keep_in(Some(path.clone()));
	assert!(broken.error.is_some());
	assert!(!broken.persists());
}

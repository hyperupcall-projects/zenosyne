//! The clock's Alarm tool lists the calendar's alarms, and More no longer
//! does.

zenosyne_core::init_test_storage!();

use chrono::Duration;
use iced::{Size, window};
use iced_test::{Simulator, core::Settings};
use zenosyne::alarms::Alarm;
use zenosyne::app::{self, Message, Popup, Screen, State};
use zenosyne::config::AlarmProfile;
use zenosyne::timekeeping::{Action, Tab};

// Keep the two alarm captions distinct even when CI runs during a repeated hour.
const ALARM_TEST_NOW: &str = "2026-01-15T12:00:00Z";

fn render(state: &State, size: Size) -> Simulator<'_, Message> {
	Simulator::with_size(
		Settings::default(),
		size,
		app::view(state, window::Id::unique()),
	)
}

#[test]
fn more_has_no_alarms_any_more() {
	let mut state = State::blank();
	state.popup = Some(Popup::MoreMenu);
	let mut ui = render(&state, Size::new(420.0, 600.0));
	assert!(ui.find("Routines").is_ok());
	assert!(ui.find("Alarms").is_err());
}

#[test]
fn the_alarm_tool_lists_alarms_in_time_order_and_deletes_only_the_chosen_one() {
	let _clock = zenosyne::clock::freeze(ALARM_TEST_NOW.parse().unwrap());
	let mut state = State::blank();
	let now = zenosyne::clock::now();
	let alarm = |id, label: &str, minutes| Alarm {
		id,
		label: label.to_owned(),
		at: now + Duration::minutes(minutes),
		profile: AlarmProfile::default(),
	};
	let (tea, stretch) = (alarm(1, "Tea", 60), alarm(2, "Stretch", 120));
	let time_format = state.config.appearance.time_format;
	let tea_time = zenosyne::calendar::time_format::clock(tea.at, time_format);
	let stretch_time = zenosyne::calendar::time_format::clock(stretch.at, time_format);
	state.alarms.adopt_shared(vec![stretch, tea]);
	state.popup = Some(Popup::Clock);
	state.timekeeping.tab = Tab::Alarm;

	let mut ui = render(&state, Size::new(320.0, 1_200.0));
	let tea_y = ui.find(tea_time.as_str()).unwrap().bounds().y;
	let stretch_y = ui.find(stretch_time.as_str()).unwrap().bounds().y;
	assert!(tea_y < stretch_y, "alarms are listed in time order");
	drop(ui);

	let _ = app::update(&mut state, Message::Timekeeping(Action::DeleteAlarm(1)));
	assert!(state.alarms.get(1).is_none());
	assert!(state.alarms.get(2).is_some());
}

#[test]
fn alarm_quick_adds_are_above_the_picker_and_timeline_is_inline() {
	let mut state = State::blank();
	state.popup = Some(Popup::Clock);
	state.timekeeping.tab = Tab::Alarm;
	let mut ui = render(&state, Size::new(420.0, 700.0));
	let quick = ui.find("Quick add").unwrap().bounds().center();
	let mut last_x = quick.x;
	for label in ["+10m", "+30m", "+1h", "Pick on timeline"] {
		let at = ui.find(label).unwrap().bounds().center();
		assert!(
			at.x > last_x && (at.y - quick.y).abs() < 2.0,
			"{label} at {at:?} should be after x={last_x} and level with {quick:?}",
		);
		last_x = at.x;
	}
	assert!(ui.find("Day").unwrap().bounds().y > quick.y);
	ui.click("Pick on timeline").unwrap();
	assert!(
		ui.into_messages()
			.any(|message| matches!(message, Message::Timekeeping(Action::PickOnTimeline)))
	);
}

#[test]
fn an_alarm_editor_opens_over_the_clock_and_returns_to_the_list() {
	let _clock = zenosyne::clock::freeze(ALARM_TEST_NOW.parse().unwrap());
	let mut state = State::blank();
	state.screen = Screen::Today;
	state.popup = Some(Popup::Clock);
	state.timekeeping.tab = Tab::Alarm;
	let now = zenosyne::clock::now();
	let alarm = |id, label: &str, minutes| Alarm {
		id,
		label: label.to_owned(),
		at: now + Duration::minutes(minutes),
		profile: AlarmProfile::default(),
	};
	let chosen = alarm(2, "Stretch", 120);
	let caption =
		zenosyne::calendar::time_format::clock(chosen.at, state.config.appearance.time_format);
	state.alarms.adopt_shared(vec![alarm(1, "Tea", 60), chosen]);
	assert_eq!(
		zenosyne::timekeeping::focused_alarm(&state, now)
			.unwrap()
			.id,
		1
	);

	let size = Size::new(420.0, 800.0);
	let mut ui = render(&state, size);
	ui.click(caption.as_str()).unwrap();
	let open = ui
		.into_messages()
		.find(|message| matches!(message, Message::Timekeeping(Action::EditAlarm(2))))
		.unwrap();
	let _ = app::update(&mut state, open);

	assert_eq!(state.popup, Some(Popup::Clock));
	assert_eq!(
		zenosyne::timekeeping::focused_alarm(&state, now)
			.unwrap()
			.id,
		2
	);
	let mut overlay = render(&state, size);
	assert!(overlay.find("When it goes off").is_ok());
	overlay.click("Done").unwrap();
	let close = overlay
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::Alarms(zenosyne::alarms::Action::CloseEditor)
			)
		})
		.unwrap();
	let _ = app::update(&mut state, close);
	assert!(state.alarms.editor.is_none());
	assert_eq!(state.popup, Some(Popup::Clock));
}

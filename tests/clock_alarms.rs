//! The clock's Alarm tool lists the calendar's alarms, and More no longer
//! does.

use chrono::Duration;
use iced::{Size, window};
use iced_test::{Simulator, core::Settings};
use zenosyne::alarms::Alarm;
use zenosyne::app::{self, Message, Popup, State};
use zenosyne::config::AlarmProfile;
use zenosyne::timekeeping::{Action, Tab};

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
	let _clock = zenosyne::clock::freeze(zenosyne::clock::utc_now());
	let mut state = State::blank();
	let now = zenosyne::alarms::minute_of(zenosyne::clock::now());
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

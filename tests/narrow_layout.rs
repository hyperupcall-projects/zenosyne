//! Regression tests for the narrow layouts.
//!
//! The claim that Zenosyne is usable at 200px is easy to break by accident,
//! so these render the real interface headlessly at each breakpoint and check
//! that the controls are still there and still reachable. No compositor and
//! no golden images are involved, which is what makes them worth running on
//! every change.

zenosyne_core::init_test_storage!();

use chrono::Local;
use iced::{Element, Point, Size};
use iced_test::core::Settings;
use iced_test::{Error, Simulator as Sim};

use zenosyne::app::MonthPicker;
use zenosyne::app::Popup;
use zenosyne::app::{self, Message, Screen, State};
use zenosyne::app::{
	CalendarMessage, EventMessage, NavigationMessage, NotepadMessage, SettingsMessage, TaskMessage,
};
use zenosyne::config::Config;

/// The widths that matter: the enforced minimum, the width the layout was
/// designed around, the compact/normal boundary, and the jump to two columns.
const WIDTHS: [f32; 4] = [180.0, 200.0, 260.0, 420.0];

/// Tall enough for the extras to be included in the layout.
const HEIGHT: f32 = 340.0;

fn state() -> State {
	State::blank()
}

type Simulator<'a> = Sim<'a, Message>;

/// The simulator draws text in Fira Sans, while the app measures text in the
/// default sans-serif, which is whatever the machine has. Measure in Fira Sans
/// too, so layout decisions agree with what is drawn on every machine.
fn measure_as_drawn() {
	static ONCE: std::sync::Once = std::sync::Once::new();
	ONCE.call_once(|| {
		iced::advanced::graphics::text::font_system()
			.write()
			.unwrap()
			.raw()
			.db_mut()
			.set_sans_serif_family("Fira Sans");
	});
}

fn render(state: &State, size: Size) -> Simulator<'_> {
	measure_as_drawn();
	if state.floating_editors()
		&& (state.calendar.open_event.is_some() || state.timeblocking.block.is_some())
	{
		at(size, zenosyne::ui::editor_window(state))
	} else {
		at(size, app::view(state, iced::window::Id::unique()))
	}
}

fn at<'a>(size: Size, element: Element<'a, Message>) -> Simulator<'a> {
	measure_as_drawn();
	Sim::with_size(Settings::default(), size, element)
}

/// Picking an alarm on the timeline has to be there, and has to work, at the
/// narrowest size: it is the way into alarm setting mode. It lives in the
/// clock's Alarm tool.
#[test]
fn pick_on_timeline_is_clickable_at_the_minimum_width() -> Result<(), Error> {
	let mut state = state();
	state.popup = Some(Popup::Clock);
	state.timekeeping.tab = zenosyne::timekeeping::Tab::Alarm;
	let mut ui = render(&state, Size::new(180.0, 1_000.0));

	let _ = ui.click("Pick on timeline")?;
	let messages: Vec<Message> = ui.into_messages().collect();
	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Timekeeping(zenosyne::timekeeping::Action::PickOnTimeline)
		)),
		"clicking Pick on timeline produced {messages:?}"
	);
	let mut tasks = Vec::new();
	for message in messages {
		tasks.push(app::update(&mut state, message));
	}
	// The popup goes, and what it asked for follows.
	assert_ne!(state.popup, Some(Popup::Clock));
	let messages: Vec<Message> = tasks
		.into_iter()
		.filter_map(iced_runtime::task::into_stream)
		.flat_map(iced::futures::executor::block_on_stream)
		.filter_map(|action| match action {
			iced_runtime::Action::Output(message) => Some(message),
			_ => None,
		})
		.collect();
	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Alarms(zenosyne::alarms::Action::ModeToggled)
		)),
		"picking on the timeline produced {messages:?}"
	);

	Ok(())
}

/// The popup offers what an alarm does, a way to remove it, and how far off it
/// is, and it fits the narrowest window.
#[test]
fn the_alarm_popup_is_usable_at_every_width() -> Result<(), Error> {
	// The label below is measured from the clock, which must not tick meanwhile.
	let _clock = zenosyne::clock::freeze(zenosyne::clock::utc_now());
	for width in WIDTHS {
		let mut state = state();
		let at =
			zenosyne::alarms::minute_of(zenosyne::clock::now()) + chrono::Duration::minutes(45);
		let id = state.alarms.add(at, state.config.alarm.clone());
		let _ = app::update(
			&mut state,
			Message::Alarms(zenosyne::alarms::Action::Open(id)),
		);

		let mut ui = render(&state, Size::new(width, 700.0));

		assert!(ui.find("Goes off in 45m").is_ok());
		assert!(ui.find("Volume 70%").is_ok());
		assert!(ui.find("Strength 35%").is_ok());

		let _ = ui.click("Delete")?;
		let messages: Vec<Message> = ui.into_messages().collect();
		assert!(
			messages.iter().any(|message| matches!(
				message,
				Message::Alarms(zenosyne::alarms::Action::Delete(deleted)) if *deleted == id
			)),
			"Delete produced {messages:?} at {width}px"
		);
	}

	Ok(())
}

/// The popup shows the alarm's own settings, not the timer's.
#[test]
fn the_alarm_popup_reflects_the_alarm_being_edited() {
	let _clock = zenosyne::clock::freeze(zenosyne::clock::utc_now());
	let mut state = state();
	let at = zenosyne::alarms::minute_of(zenosyne::clock::now()) + chrono::Duration::minutes(150);
	let mut profile = state.config.alarm.clone();
	profile.sound.volume = 41;
	let id = state.alarms.add(at, profile);
	let _ = app::update(
		&mut state,
		Message::Alarms(zenosyne::alarms::Action::Open(id)),
	);

	let mut ui = render(&state, Size::new(420.0, 900.0));

	assert!(ui.find("Goes off in 2h 30m").is_ok());
	assert!(ui.find("Volume 41%").is_ok());
}

/// Every kind of reminder can be switched, timed, given a sound and tested
/// at every width, and the section collapses to one switch while reminders
/// are off.
#[test]
fn the_reminder_settings_are_usable_at_every_width() {
	let mut off = state();
	off.screen = Screen::Settings;
	let mut ui = render(&off, Size::new(200.0, 400.0));
	assert!(ui.find("Time Blocks").is_err());

	for width in WIDTHS {
		let mut on = state();
		on.screen = Screen::Settings;
		on.config.reminders.enabled = true;
		let mut ui = render(&on, Size::new(width, 400.0));
		for label in [
			"Events",
			"Tasks",
			"Time Blocks",
			"Habits",
			"Sleep",
			"Travel",
		] {
			assert!(ui.find(label).is_ok(), "{label:?} is missing at {width}px");
		}
	}
}

/// The compact theme picker is a button that cycles, because a dropdown
/// overlay has nowhere to go at this width.
#[test]
fn the_compact_theme_picker_cycles_on_press() -> Result<(), Error> {
	for (selected, shown, next) in [
		("Light", "Light", "Light high contrast"),
		("Light high contrast", "Light high contrast", "Dark"),
		("Dark", "Dark", "Dark high contrast"),
		("Dark high contrast", "Dark high contrast", "System"),
		("System", "System", "System high contrast"),
		("System high contrast", "System high contrast", "Light"),
		("Sakura", "Light", "Light high contrast"),
	] {
		let mut state = state();
		state.screen = Screen::Settings;
		state.config.appearance.theme = selected.to_owned();

		// Tall enough that the theme row is on screen without scrolling; the
		// breakpoint only depends on the width.
		let mut ui = render(&state, Size::new(200.0, 1000.0));
		let _ = ui.click(shown)?;
		let messages: Vec<Message> = ui.into_messages().collect();

		assert!(
            messages
                .iter()
                .any(|message| matches!(message, Message::Settings(SettingsMessage::ThemeSelected(name)) if name == next)),
            "expected {next} after {selected}, got {messages:?}"
        );
	}

	Ok(())
}

/// A fired alarm has to be silenceable from the foot of the calendar, and the
/// foot is empty the rest of the time.
#[test]
fn a_firing_alarm_offers_a_dismiss_button() {
	let mut state = state();

	for width in WIDTHS {
		state.alarm_active = false;
		let mut ui = render(&state, Size::new(width, HEIGHT));
		assert!(
			ui.find("Dismiss").is_err(),
			"nothing is ringing at {width}px"
		);
		drop(ui);

		state.alarm_active = true;
		let mut ui = render(&state, Size::new(width, HEIGHT));
		assert!(
			ui.find("Dismiss").is_ok(),
			"no way to dismiss the alarm at {width}px"
		);
	}
}

/// Rendering must not panic at any size, including absurd ones. A layout
/// that divides by a dimension is easy to break with a zero.
#[test]
fn rendering_never_panics_at_any_size() {
	let state = state();

	for size in [
		Size::new(1.0, 1.0),
		Size::new(180.0, 100.0),
		Size::new(200.0, 2_000.0),
		Size::new(4_000.0, 4_000.0),
	] {
		let mut ui = render(&state, size);
		let _: Result<_, _> = ui.find("Actions");
	}
}

/// The cached day remains visible during sync without a status section.
#[test]
fn the_calendar_keeps_the_day_while_it_reloads() {
	let mut state = state();
	state.screen = Screen::Calendar;
	let snapshot = zenosyne::calendar::sample_snapshot();
	state.calendar = zenosyne::calendar::Store::with_snapshot(snapshot);
	state.calendar.sync = zenosyne::calendar::SyncState::Syncing;

	for width in WIDTHS {
		let mut ui = render(&state, Size::new(width, 720.0));

		assert!(
			ui.find("Team offsite").is_ok(),
			"the cached day is missing at {width}px"
		);
		assert!(
			ui.find("Syncing…").is_err(),
			"the removed loading status is visible at {width}px"
		);
	}
}

/// The view used by the flash overlay draws without needing the clock's
/// widgets, and must not panic when there is no flash in flight.
#[test]
fn the_overlay_renders_with_and_without_an_active_flash() {
	let mut state = state();

	{
		let mut ui = at(Size::new(800.0, 600.0), zenosyne::ui::flash::view(&state));
		let _: Result<_, _> = ui.find("nothing");
	}

	state.flash = Some(app::Flash {
		window: iced::window::Id::unique(),
		started: std::time::Instant::now(),
		settings: zenosyne::config::Flash::default(),
	});

	let mut ui = at(Size::new(800.0, 600.0), zenosyne::ui::flash::view(&state));
	let _: Result<_, _> = ui.find("nothing");
}

/// The left/right day arrows are gone: the month button opens a picker where
/// the user can tap a day directly instead of stepping one day at a time.
#[test]
fn the_calendar_offers_a_month_button_instead_of_day_arrows() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());

	let mut ui = render(&state, Size::new(200.0, 500.0));

	// The month picker already shows the date, so no separate day heading takes
	// a line above the controls. The grid's date strip below them may name it.
	let today = zenosyne::calendar::day_at(Local::now(), state.config.calendar.day_start_hour());
	let heading = zenosyne::calendar::day_heading(state.calendar.day, today);
	let month = ui.find("Thu, Oct 1 ▾")?.bounds();
	if let Ok(heading) = ui.find(heading.as_str()) {
		assert!(
			heading.bounds().y >= month.y + month.height,
			"the redundant day heading is still in the title bar"
		);
	}

	let _ = ui.click("Thu, Oct 1 ▾")?;

	let messages: Vec<Message> = ui.into_messages().collect();

	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Calendar(CalendarMessage::CalendarMonthToggled(MonthPicker::Panel))
		)),
		"expected the month button to open the month picker, got {messages:?}"
	);

	Ok(())
}

/// The month picker has to fit at 200px, show the month, and let a day be
/// picked.
#[test]
fn the_month_picker_shows_the_month_and_picks_a_day() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.config.calendar.first_day_of_week = zenosyne::calendar::first_day::FirstDayOfWeek::Monday;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());
	state.calendar.month_open = true;

	let mut ui = render(&state, Size::new(200.0, 700.0));

	assert!(
		ui.find("October 2026").is_ok(),
		"the month title is missing"
	);
	let mut previous_x = -1.0;
	for label in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
		let bounds = ui.find(label)?.bounds();
		assert!(bounds.x > previous_x, "{label} is out of order");
		previous_x = bounds.x;
	}

	let _ = ui.click("15")?;

	let messages: Vec<Message> = ui.into_messages().collect();

	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Calendar(CalendarMessage::CalendarMonthDayPicked(MonthPicker::Panel, day))
				if *day == chrono::NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()
		)),
		"expected the tapped day to be selected, got {messages:?}"
	);

	Ok(())
}

#[test]
fn the_month_picker_can_pick_a_holiday_after_hovering() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());
	state.calendar.month_open = true;
	let mut ui = render(&state, Size::new(200.0, 700.0));

	let date = ui.find("31")?.bounds().center();
	ui.point_at(date);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
		position: date,
	})]);
	ui.click("31")?;
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Calendar(CalendarMessage::CalendarMonthDayPicked(MonthPicker::Panel, day))
			if day == chrono::NaiveDate::from_ymd_opt(2026, 10, 31).unwrap()
	)));
	Ok(())
}

/// The picker keeps its own size in a roomy panel rather than spreading out,
/// and still opens from the panel while a range overview is up.
#[test]
fn the_panel_month_picker_fits_its_contents_beside_an_overview() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());
	state.view = zenosyne::app::CalendarView::Week;
	state.calendar.month_open = true;

	let mut ui = render(&state, Size::new(800.0, 700.0));
	let first = ui.find("15")?.bounds();
	let title = ui.find("October 2026")?.bounds();
	assert!(first.width < 60.0, "cell stretched to {}", first.width);
	assert!(title.x < 200.0, "picker is spread across the panel");

	Ok(())
}

/// The bounds of the navigation element with `id`.
fn nav(ui: &mut Simulator<'_>, id: &'static str) -> iced::Rectangle {
	ui.find(iced::widget::Id::from(id))
		.unwrap_or_else(|_| panic!("{id} is missing"))
		.bounds()
}

/// Match a label within one menu when navigation labels are repeated.
fn text_in<'a>(
	label: &'a str,
	area: iced::Rectangle,
) -> impl Fn(iced_test::selector::Candidate<'_>) -> Option<iced_test::selector::Target> + Send + 'a
{
	use iced_test::selector::{Candidate, Target};
	move |candidate: Candidate<'_>| match &candidate {
		Candidate::Text {
			content, bounds, ..
		} if *content == label && area.contains(bounds.center()) => Some(Target::from(candidate)),
		_ => None,
	}
}

/// The left labels disappear before the right icons move, in the same order
/// for every remembered planning view.
#[test]
fn the_tabs_are_one_row_in_two_groups() {
	use zenosyne::app::CalendarView;
	for view in [
		CalendarView::Day,
		CalendarView::Week,
		CalendarView::TwoWeek,
		CalendarView::Month,
		CalendarView::Schedule,
	] {
		for (width, agenda, plan, clock, life) in [
			(900.0, true, true, true, true),
			(355.0, false, true, true, true),
			(295.0, false, false, true, true),
			(255.0, false, false, false, true),
			(180.0, false, false, false, false),
		] {
			let mut state = state();
			state.plan_view = view;
			let label = zenosyne::ui::plan_view_label(&state);
			let mut ui = render(&state, Size::new(width, 500.0));
			let agenda_bounds = nav(&mut ui, "nav-agenda");
			let plan_bounds = nav(&mut ui, "nav-plan");
			assert_eq!(
				ui.find(text_in("Agenda", agenda_bounds)).is_ok(),
				agenda,
				"{width}px"
			);
			assert_eq!(
				ui.find(text_in(label, plan_bounds)).is_ok(),
				plan,
				"{label} at {width}px"
			);
			assert_eq!(
				ui.find(iced::widget::Id::new("nav-clock")).is_ok(),
				clock,
				"{width}px"
			);
			assert_eq!(
				ui.find(iced::widget::Id::new("nav-life")).is_ok(),
				life,
				"{width}px"
			);
			let mut bounds = vec![
				agenda_bounds,
				plan_bounds,
				nav(&mut ui, "plan-menu-toggle"),
				nav(&mut ui, "nav-tasks"),
				nav(&mut ui, "nav-more"),
			];
			assert!(ui.find(text_in("Tasks", bounds[3])).is_err());
			if clock {
				bounds.push(nav(&mut ui, "nav-clock"));
			}
			if life {
				bounds.push(nav(&mut ui, "nav-life"));
			}
			bounds.push(nav(&mut ui, "nav-settings"));
			for item in &bounds {
				assert!(
					item.x >= 0.0 && item.x + item.width <= width,
					"{item:?} at {width}px"
				);
			}
			for pair in bounds.windows(2) {
				assert!(pair[0].x + pair[0].width <= pair[1].x, "order at {width}px");
				assert!(
					(pair[0].center().y - pair[1].center().y).abs() < 1.0,
					"row at {width}px"
				);
			}
			assert!(bounds[0].y > 0.0, "top margin at {width}px");
		}
	}
}

/// Narrowing the window keeps the icon hit areas and task labels the same size.
#[test]
fn the_tab_text_keeps_its_size() {
	let mut state = state();
	state.screen = Screen::Inbox;
	let widths = [180.0, 220.0, 258.0, 300.0, 420.0, 900.0];
	let sizes: Vec<_> = widths
		.iter()
		.map(|&width| {
			let mut ui = render(&state, Size::new(width, 500.0));
			let plan = nav(&mut ui, "nav-plan");
			let inbox = ui.find("Unfinished").unwrap().bounds();
			let settings = nav(&mut ui, "nav-settings");
			(plan.height, inbox.width, settings.height)
		})
		.collect();
	assert!(
		sizes.windows(2).all(|pair| pair[0] == pair[1]),
		"navigation size changes across {widths:?}: {sizes:?}"
	);
}

/// At widths below the window minimum, the calendar popup holds the left controls.
#[test]
fn the_calendar_icon_shows_agenda_plan_and_tasks() -> Result<(), Error> {
	use zenosyne::app::CalendarView;
	let size = Size::new(160.0, 500.0);
	let mut state = state();
	state.plan_view = CalendarView::Schedule;
	let mut ui = render(&state, size);
	ui.click(iced::widget::Id::from("nav-do-plan"))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(state.popup, Some(Popup::DoPlanMenu));

	let mut ui = render(&state, size);
	let icon = nav(&mut ui, "nav-do-plan");
	let menu = nav(&mut ui, "do-plan-menu");
	assert!(menu.y >= icon.y + icon.height, "the popup covers the bar");
	assert!(menu.x >= 0.0 && menu.x + menu.width <= size.width);
	let tasks = nav(&mut ui, "nav-tasks");
	let arrow = nav(&mut ui, "plan-menu-toggle");
	assert!(arrow.x + arrow.width <= tasks.x && arrow.y == tasks.y);
	ui.click(iced::widget::Id::from("nav-plan"))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(state.view, CalendarView::Schedule);
	assert_eq!(state.popup, None, "choosing Plan puts the popup away");

	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::DoPlanMenuToggled),
	);
	let mut ui = render(&state, size);
	let menu = nav(&mut ui, "do-plan-menu");
	ui.click(text_in("Agenda", menu))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(state.screen, Screen::Calendar);
	assert!(!state.range_view_active());
	assert_eq!(state.popup, None, "choosing Agenda puts the popup away");

	// The arrow opens the Plan menu in the popup's place.
	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::DoPlanMenuToggled),
	);
	let mut ui = render(&state, size);
	ui.click(iced::widget::Id::from("plan-menu-toggle"))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(state.popup, Some(Popup::ViewMenu));

	// The Plan menu hangs from the Plan button in the popup, inside the window.
	let mut ui = render(&state, size);
	let switch = nav(&mut ui, "plan-switch");
	let menu = nav(&mut ui, "plan-menu");
	assert!((menu.x - switch.x).abs() < 0.01, "{menu:?} and {switch:?}");
	assert_eq!(menu.y, switch.y + switch.height);
	assert!(menu.x + menu.width <= size.width);
	Ok(())
}

/// When the window is too narrow for the planning submenus on one row, they
/// take another rather than shrinking, and the menus open below them.
#[test]
fn the_planning_submenus_wrap_instead_of_shrinking() -> Result<(), Error> {
	use zenosyne::app::CalendarView;
	let mut state = state();
	state.view = CalendarView::Week;
	state.plan_view = CalendarView::Week;
	for width in [180.0, 260.0, 420.0, 900.0] {
		let mut ui = render(&state, Size::new(width, 500.0));
		let area = nav(&mut ui, "plan-tabs");
		let labels = ["Schedule", "Unfinished", "Inbox", "Today", "Backlog"];
		let tabs: Vec<_> = labels
			.iter()
			.map(|label| ui.find(text_in(label, area)).unwrap().bounds())
			.collect();
		for (label, tab) in labels.iter().zip(&tabs) {
			assert!(
				tab.x >= 0.0 && tab.x + tab.width <= width,
				"{label} extends beyond the window at {width}px"
			);
		}
		let bottom = tabs
			.iter()
			.map(|tab| tab.y + tab.height)
			.fold(0.0, f32::max);
		drop(ui);

		state.popup = Some(Popup::MoreMenu);
		let mut ui = render(&state, Size::new(width, 500.0));
		let notepad = ui.find("Notepad")?.bounds();
		assert!(notepad.y > bottom, "More covers the submenus at {width}px");
		drop(ui);
		state.popup = None;
	}
	Ok(())
}

/// Editors are drawn by a separate window; navigation keeps its normal width.
#[test]
fn the_menu_keeps_its_width_when_editors_open() {
	let mut state = state();
	let base = state.calendar_width();
	state.calendar.open_event = Some("all-day".into());
	for block in [false, true] {
		state.timeblocking.block = block.then(|| "standup".into());
		let mut ui = at(Size::new(base, 600.0), zenosyne::ui::view(&state));
		let settings = ui
			.find(iced::widget::Id::from("nav-settings"))
			.expect("Settings icon")
			.bounds();
		assert!(settings.x + settings.width <= base + 0.5);
	}
}

/// Day planning shows task-list submenus, and More opens its dropdown.
#[test]
fn plan_day_has_task_tabs_and_more_opens_a_menu() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Settings;

	let mut ui = render(&state, Size::new(420.0, 600.0));
	assert!(ui.find("Inbox").is_err(), "Inbox is not a top-level tab");
	assert!(
		ui.find("Backlog").is_err(),
		"Backlog is not a top-level tab"
	);
	drop(ui);

	state.screen = Screen::Inbox;
	let mut ui = render(&state, Size::new(420.0, 600.0));
	for label in zenosyne::ui::TASKS_LABELS {
		assert!(ui.find(label).is_ok(), "{label:?} is missing under Tasks");
	}
	drop(ui);

	state.screen = Screen::Calendar;
	let mut ui = render(&state, Size::new(420.0, 600.0));
	let _ = ui.click(iced::widget::Id::from("nav-more"))?;
	assert!(
		ui.into_messages()
			.any(|m| matches!(m, Message::Navigation(NavigationMessage::MoreMenuToggled)))
	);

	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::MoreMenuToggled),
	);
	assert_eq!(state.popup, Some(Popup::MoreMenu));
	let mut ui = render(&state, Size::new(420.0, 600.0));
	for label in zenosyne::ui::MORE_LABELS {
		assert!(ui.find(label).is_ok(), "{label:?} is missing from More");
	}
	drop(ui);

	// Choosing a destination closes the menu.
	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Notes)),
	);
	assert_ne!(state.popup, Some(Popup::MoreMenu));

	Ok(())
}

#[test]
fn life_shows_its_pages_and_opens_an_area_in_a_side_panel() -> Result<(), Error> {
	let mut state = state();
	let mut ui = render(&state, Size::new(255.0, 500.0));
	ui.click(iced::widget::Id::from("nav-life"))?;
	let message = ui
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life))
			)
		})
		.expect("Life should select its view");
	let _ = app::update(&mut state, message);
	assert_eq!(state.screen, Screen::Life);

	let mut ui = render(&state, Size::new(200.0, 500.0));
	assert!(ui.find("Actions").is_err());
	assert!(ui.find(iced::widget::Id::new("nav-agenda")).is_ok());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::Life(zenosyne::life::Action::ShowPage(
			zenosyne::life::Page::Areas,
		)),
	);
	let mut ui = render(&state, Size::new(200.0, 700.0));
	assert!(ui.find("Personal").is_ok());
	assert!(ui.find("Other").is_ok());
	// The projects themselves are not listed on the page.
	assert!(ui.find("School/Calculus").is_err());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::Life(zenosyne::life::Action::Open(
			zenosyne::life::Selection::Area(zenosyne::config::OTHER_AREA),
		)),
	);
	let mut ui = render(&state, Size::new(200.0, 2400.0));
	assert!(ui.find("Work").is_ok());
	Ok(())
}

/// The settings gear opens Settings at every width.
#[test]
fn the_settings_tab_opens_the_settings() -> Result<(), Error> {
	for width in WIDTHS {
		let state = state();
		let mut ui = render(&state, Size::new(width, 600.0));
		ui.click(iced::widget::Id::from("nav-settings"))?;
		let messages: Vec<Message> = ui.into_messages().collect();
		assert!(
			messages.iter().any(|message| matches!(
				message,
				Message::Navigation(NavigationMessage::ScreenSelected(Screen::Settings))
			)),
			"clicking the gear produced {messages:?}"
		);
	}

	Ok(())
}

#[test]
fn settings_put_the_encryption_password_at_the_end_of_application() -> Result<(), Error> {
	for width in WIDTHS {
		let mut state = state();
		state.screen = Screen::Settings;
		state.config.voice.image_provider = "openrouter".into();
		let mut ui = render(&state, Size::new(width, 7000.0));
		let model = ui
			.find(iced::widget::Id::from("settings-ai-image_openrouter_model"))?
			.bounds();
		let application = ui.find("Application")?.bounds();
		let restart = ui.find("Restart and load the latest version")?.bounds();
		let password = ui
			.find(iced::widget::Id::from("settings-encryption-password"))?
			.bounds();
		assert!(model.y < application.y && application.y < restart.y && restart.y < password.y);
	}
	Ok(())
}

/// Each task list swatch offers its own color and a reset.
#[test]
fn google_task_lists_can_be_given_individual_colors() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());
	state.popup = Some(Popup::CalendarMenu);
	state.calendar.calendars.push(zenosyne::calendar::Calendar {
		id: "tasks:errands".into(),
		name: "Errands".into(),
		color: zenosyne::calendar::colors::TASK,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	state.calendar.color_editor = Some("tasks:errands".into());
	// The menu's height follows the window, as the app would report it.
	state.main_size = Size::new(200.0, 700.0);

	let mut ui = render(&state, Size::new(200.0, 700.0));

	let _ = ui.click("Reset to default")?;

	let messages: Vec<Message> = ui.into_messages().collect();

	assert!(
        messages.iter().any(
            |message| matches!(message, Message::Settings(SettingsMessage::TaskColorPicked(id, None)) if id == "tasks:errands")
        ),
        "expected the reset to be offered, got {messages:?}"
    );

	Ok(())
}

#[test]
fn toggling_a_calendar_off_hides_its_events_in_the_day_view() {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());
	state
		.config
		.calendar
		.set_calendar_enabled("personal", false);

	let mut ui = render(&state, Size::new(260.0, 600.0));

	assert!(
		ui.find("Team offsite").is_err(),
		"disabled calendar all-day events should not be listed"
	);
}

#[test]
fn a_task_details_card_has_no_google_tasks_link_or_status() {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());
	let task = state
		.calendar
		.events
		.iter_mut()
		.find(|event| event.id == "all-day")
		.unwrap();
	task.id = "task:abc".into();
	task.calendar_id = "tasks:list".into();
	task.details.status = "Needs action".into();
	task.details.link = "https://tasks.google.com/task/abc".into();
	task.details.description = "Bring the form".into();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("task:abc".into())),
	);

	let mut ui = render(&state, Size::new(260.0, 600.0));

	assert!(ui.find("Team offsite").is_ok());
	assert!(ui.find("Description").is_ok());
	assert!(ui.find("Needs action").is_err());
}

/// A long description must not bury the action buttons. They live in a fixed
/// footer, so clicking one has to succeed without scrolling the details.
/// `Simulator::click` only fires when the target is actually visible, which is
/// exactly the property this is checking.
#[test]
fn a_long_event_keeps_its_buttons_out_of_the_scroll() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());

	let standup = state
		.calendar
		.events
		.iter_mut()
		.find(|event| event.id == "standup")
		.unwrap();
	standup.details.location = "Room 4".into();
	standup.details.meeting = "https://meet.google.com/abc-defg-hij".into();
	standup.details.link = "https://calendar.google.com/event?eid=1".into();
	standup.details.description = (1..=80)
		.map(|line| format!("Line {line}"))
		.collect::<Vec<_>>()
		.join("\n");
	state.calendar.open_event = Some("standup".into());

	for size in [
		Size::new(180.0 + 360.0, 320.0),
		Size::new(200.0 + 360.0, 360.0),
		Size::new(260.0 + 360.0, 420.0),
	] {
		let mut ui = render(&state, size);
		let _ = ui.click("Close")?;

		let messages: Vec<Message> = ui.into_messages().collect();

		assert!(
			messages
				.iter()
				.any(|message| matches!(message, Message::Event(EventMessage::EventClosed))),
			"the Close button should be reachable at {size:?} without scrolling, got {messages:?}"
		);
	}

	Ok(())
}

/// Clicking an event near the top of the day view must ask for the details
/// card to open below it, so the clicked event stays visible. This drives the
/// real wire: the pointer watcher records the click, the canvas publishes the
/// open, and the update places the card. Nothing here may touch the scroll
/// position of the day grid.
#[test]
fn clicking_a_top_event_asks_for_the_details_below() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;
	state.calendar =
		zenosyne::calendar::Store::with_snapshot(zenosyne::calendar::sample_snapshot());

	let mut ui = render(&state, Size::new(260.0, 600.0));
	let _ = ui.click("Team offsite")?;

	let messages: Vec<Message> = ui.into_messages().collect();
	for message in messages {
		let _ = app::update(&mut state, message);
	}

	assert!(
		state.calendar.open_event.is_some(),
		"clicking the all-day chip should open an event"
	);
	assert!(
		state.calendar.details_below,
		"an event in the top half should place the details below it"
	);

	Ok(())
}

/// Task counts and calendar sync status stay out of the day view.
#[test]
fn the_calendar_omits_task_counts_and_sync_status() -> Result<(), Error> {
	let mut state = timeblocking_state();
	let day = state.calendar.day;
	let mut task = state.calendar.event("task:backlog").unwrap().clone();
	task.id = "task:today".into();
	task.title = "Outline today".into();
	task.all_day = true;
	task.start = day
		.and_hms_opt(0, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	task.end = task.start + chrono::Duration::days(1);
	state.calendar.add_event(task.clone());

	task.id = "task:timed".into();
	task.title = "Already on the calendar".into();
	task.all_day = false;
	task.start = day
		.and_hms_opt(9, 30, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	task.end = task.start + chrono::Duration::minutes(30);
	// A Calendar-backed time puts the task on the grid without a time-block
	// assignment.
	assert!(zenosyne::timeblocking::in_backlog(&task));
	state.calendar.add_event(task);
	assert!(
		state
			.calendar
			.timed_events(&state.config.calendar)
			.any(|event| event.id == "task:timed")
	);

	let mut ui = render(&state, Size::new(260.0, 600.0));
	assert!(ui.find("1 task not planned").is_err());
	let pending_count = state
		.calendar
		.events_on(day)
		.into_iter()
		.filter(|event| event.is_task() && !event.completed)
		.count();
	assert!(pending_count > 0);
	assert!(ui.find(format!("{pending_count} pending")).is_err());
	assert!(
		ui.find(
			state
				.calendar
				.last_sync
				.map(|at| format!("Synced {}", zenosyne::calendar::clock_label(at)))
				.unwrap_or_else(|| "Not synced yet".into())
		)
		.is_err()
	);
	assert!(ui.find("Show tasks").is_err());
	assert!(ui.find("Hide tasks").is_err());
	assert!(ui.find("Hide overdue tasks").is_err());
	assert!(ui.find("Show overdue tasks").is_err());
	assert!(ui.find("Drop tasks here to schedule this day").is_err());
	drop(ui);

	state.calendar.day = day.pred_opt().unwrap();
	let mut ui = render(&state, Size::new(260.0, 600.0));
	assert!(ui.find("0 tasks not planned").is_err());
	assert!(ui.find("1 task not planned").is_err());

	Ok(())
}

/// Opening the details for one event and then clicking a different one must
/// switch straight to the new event. A full-screen dismiss layer used to eat
/// that click and only close the card, so the switch needed two clicks.
#[test]
fn clicking_another_event_switches_the_open_details() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Calendar;

	let mut snapshot = zenosyne::calendar::sample_snapshot();
	let mut second = snapshot.events[0].clone();
	second.id = "second".into();
	second.title = "Second thing".into();
	snapshot.events.push(second);

	state.calendar = zenosyne::calendar::Store::with_snapshot(snapshot);
	state.calendar.open_event = Some("all-day".into());
	state.calendar.details_below = true;

	let mut ui = at(Size::new(320.0, 700.0), zenosyne::ui::view(&state));
	let _ = ui.click("Second thing")?;

	let messages: Vec<Message> = ui.into_messages().collect();

	assert!(
		messages.iter().any(
			|message| matches!(message, Message::Event(EventMessage::EventOpened(id)) if id == "second")
		),
		"clicking another event should open it, got {messages:?}"
	);

	Ok(())
}

/// Resync is the settings way to throw away cached days and fetch again.
#[test]
fn resync_calendar_and_tasks_data_is_offered_once_signed_in() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Settings;
	state.calendar.connection = zenosyne::calendar::Connection::SignedIn;

	let mut ui = render(&state, Size::new(420.0, 3200.0));

	let _ = ui.click("Resync calendar and tasks data")?;

	let messages: Vec<Message> = ui.into_messages().collect();
	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Calendar(CalendarMessage::CalendarResyncRequested)
		)),
		"clicking resync produced {messages:?}"
	);

	Ok(())
}

/// Notepad is the first regular More tile at every width.
#[test]
fn the_notepad_is_the_first_regular_tile_under_more() {
	for width in WIDTHS {
		let mut state = state();

		let mut ui = render(&state, Size::new(width, HEIGHT));
		assert!(ui.find("Note").is_err(), "Note is still a tab at {width}px");
		assert!(ui.find("Notepad").is_err(), "Notepad is a tab at {width}px");

		assert!(
			ui.find(iced::widget::Id::new("nav-agenda")).is_ok(),
			"the way back is missing at {width}px"
		);
		drop(ui);

		state.popup = Some(Popup::MoreMenu);
		let mut ui = render(&state, Size::new(width, HEIGHT));
		let notepad = ui.find("Notepad").expect("Notepad in More").bounds();
		for label in zenosyne::ui::MORE_LABELS.into_iter().skip(1) {
			let next = ui.find(label).unwrap().bounds();
			assert!(notepad.y + notepad.height <= next.y, "{label} at {width}px");
		}
	}
}

#[test]
fn more_prepends_clock_and_tree_and_keeps_their_actions() -> Result<(), Error> {
	for (width, clock, tree) in [
		(295.0, false, false),
		(255.0, true, false),
		(180.0, true, true),
	] {
		let mut state = state();
		state.popup = Some(Popup::MoreMenu);
		let size = Size::new(width, 500.0);
		let mut ui = render(&state, size);
		let notepad = ui.find("Notepad")?.bounds();
		assert_eq!(ui.find("Clock").is_ok(), clock, "{width}px");
		assert_eq!(ui.find("Tree").is_ok(), tree, "{width}px");
		if tree {
			let tree = ui.find("Tree")?.bounds();
			assert_eq!(tree.x, notepad.x, "Tree uses the full-width tile inset");
			assert!(tree.y < notepad.y);
		}
		if clock {
			let following = if tree {
				ui.find("Tree")?.bounds()
			} else {
				notepad
			};
			let clock = ui.find("Clock")?.bounds();
			assert_eq!(clock.x, notepad.x, "Clock uses the full-width tile inset");
			assert!(clock.y < following.y);
			if tree {
				let first_gap = following.center().y - clock.center().y;
				let second_gap = notepad.center().y - following.center().y;
				assert!((first_gap - second_gap).abs() < 1.0);
			}
			ui.click("Clock")?;
		}
		for message in ui.into_messages() {
			let _ = app::update(&mut state, message);
		}
		if clock {
			assert_eq!(state.popup, Some(Popup::Clock));
		}
		if tree {
			state.popup = Some(Popup::MoreMenu);
			let mut ui = render(&state, size);
			ui.click("Tree")?;
			for message in ui.into_messages() {
				let _ = app::update(&mut state, message);
			}
			assert_eq!(state.screen, Screen::Life);
			assert_eq!(state.popup, None);
		}
	}
	Ok(())
}

/// More reads top to bottom as Notepad, Habits and Notes, People, Travel and
/// Brain dump, then Routines and About, and every tile stays inside the
/// window. Its alarms are in the clock.
#[test]
fn the_more_menu_is_laid_out_in_rows_of_tiles() {
	for width in WIDTHS {
		let mut state = state();
		state.popup = Some(Popup::MoreMenu);
		let mut ui = render(&state, Size::new(width, 480.0));
		let mut at = |label: &str| ui.find(label).expect(label).bounds();
		let rows = [
			vec![at("Notepad")],
			vec![at("Habits"), at("Notes")],
			vec![at("People")],
			vec![at("Travel"), at("Brain dump")],
			vec![at("Routines"), at("About")],
		];
		for pair in rows.windows(2) {
			let bottom = pair[0].iter().map(|b| b.y + b.height).fold(0.0, f32::max);
			assert!(pair[1].iter().all(|b| bottom <= b.y), "rows at {width}px");
		}
		for row in &rows {
			for label in row {
				assert!(
					label.x >= 0.0 && label.x + label.width <= width,
					"at {width}px"
				);
			}
			if let [left, right] = row[..] {
				assert!(left.x + left.width <= right.x, "columns at {width}px");
			}
		}
	}
}

/// The habits item lives in the More menu and opens the Habits screen.
#[test]
fn the_habits_item_opens_the_habits() -> Result<(), Error> {
	let mut state = state();
	state.popup = Some(Popup::MoreMenu);
	let mut ui = render(&state, Size::new(420.0, 600.0));

	let _ = ui.click("Habits")?;

	let messages: Vec<Message> = ui.into_messages().collect();

	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Habits))
		)),
		"clicking the item produced {messages:?}"
	);

	Ok(())
}

/// The Notepad item opens the notepad and closes More at every width.
#[test]
fn the_notepad_item_opens_the_notepad() -> Result<(), Error> {
	for width in WIDTHS {
		let mut state = state();
		state.popup = Some(Popup::MoreMenu);
		let mut ui = render(&state, Size::new(width, HEIGHT));
		ui.click("Notepad")?;
		let message = ui.into_messages().next().expect("Notepad navigation");
		assert!(matches!(
			message,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Notepad))
		));
		let _ = app::update(&mut state, message);
		assert_eq!(state.screen, Screen::Notepad);
		assert_ne!(state.popup, Some(Popup::MoreMenu));
	}
	Ok(())
}

/// The size control belongs to the notepad, so it changes the size of the
/// text on the page and nothing else.
#[test]
fn the_text_size_can_be_changed_from_the_notepad() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Notepad;

	let mut ui = render(&state, Size::new(260.0, 600.0));

	let _ = ui.click("A+")?;

	let messages: Vec<Message> = ui.into_messages().collect();

	assert!(
		messages.iter().any(|message| matches!(
			message,
			Message::Notepad(NotepadMessage::NotepadFontSizeChanged(10))
		)),
		"clicking A+ produced {messages:?}"
	);

	Ok(())
}

/// Typing in the notepad has to be kept: the editor's actions have to reach
/// the state, and the state has to reach the config that is saved.
#[test]
fn typing_in_the_notepad_is_kept() -> Result<(), Error> {
	let mut state = state();
	state.screen = Screen::Notepad;

	let mut ui = render(&state, Size::new(260.0, 600.0));

	// Put the cursor in the page, which is what focuses the editor, and then
	// type into it.
	ui.point_at(Point::new(100.0, 400.0));
	ui.simulate(iced_test::simulator::click());
	ui.typewrite("milk");

	let messages: Vec<Message> = ui.into_messages().collect();

	for message in messages {
		let _ = app::update(&mut state, message);
	}

	assert_eq!(state.config.notepad.text, "milk");

	Ok(())
}

fn timeblocking_state() -> State {
	use zenosyne::timeblocking::{Metadata, UNDATED, block_key};
	let mut state = state();
	let mut snapshot = zenosyne::calendar::sample_snapshot();
	snapshot.day = Local::now().date_naive();
	state.config.calendar.app_calendar = Some("work".into());
	// The backlog fixture uses this list as its parked list.
	state.config.calendar.backlog_list = Some("tasks:list".into());
	let block = snapshot
		.events
		.iter_mut()
		.find(|e| e.id == "standup")
		.unwrap();
	// `earliest`: 1am happens twice on the day the clocks go back.
	block.start = chrono::Local::now()
		.date_naive()
		.and_hms_opt(1, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.earliest()
		.unwrap();
	block.end = block.start + chrono::Duration::hours(1);
	let key = block_key(block);
	let mut task = block.clone();
	task.id = "task:planned".into();
	task.calendar_id = "tasks:list".into();
	task.title = "Write proposal".into();
	task.all_day = true;
	set_task_metadata(
		&mut task,
		"Proposal notes",
		Metadata {
			block: Some(key),
			minutes: 90,
			order: 1,
			..Default::default()
		},
	);
	snapshot.events.push(task.clone());
	task.id = "task:backlog".into();
	task.title = "Research outline".into();
	task.start = UNDATED
		.and_hms_opt(0, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	task.end = task.start + chrono::Duration::days(1);
	set_task_metadata(&mut task, "", Metadata::default());
	snapshot.events.push(task.clone());
	task.id = "task:overdue".into();
	task.title = "Send invoice".into();
	set_task_metadata(
		&mut task,
		"",
		Metadata {
			deadline: Some(zenosyne_core::calendar::deadline::Deadline {
				date: (Local::now() - chrono::Duration::days(8)).date_naive(),
				time: None,
				each: None,
			}),
			..Default::default()
		},
	);
	task.start = Local::now() - chrono::Duration::days(8);
	task.end = task.start + chrono::Duration::days(1);
	snapshot.events.push(task);
	snapshot.calendars.push(zenosyne::calendar::Calendar {
		id: "tasks:list".into(),
		name: "Inbox".into(),
		color: iced::Color::from_rgb8(66, 133, 244),
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	state.calendar = zenosyne::calendar::Store::with_snapshot(snapshot);
	state
}

#[test]
fn planning_a_time_block_opens_a_panel_and_keeps_it_open_when_switching_blocks() -> Result<(), Error>
{
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	assert_eq!(state.timeblocking.block.as_deref(), Some("standup"));
	assert!(state.floating_editors());
	assert!(state.calendar.open_event.is_none());
	let mut ui = render(&state, Size::new(660.0, 720.0));
	// The block's own fields are edited in the event pane, not in this panel.
	assert!(ui.find("90m planned / 60m available").is_err());
	// Generate a preview only when explicitly requested for visual inspection.
	if std::env::var_os("TB_PREVIEW").is_some() {
		ui.snapshot(&iced::Theme::Light)
			.unwrap()
			.matches_image(std::path::Path::new("/tmp/timeblocking-preview"))
			.unwrap();
	}
	drop(ui);
	state.timeblocking.planner.gap = Some((0, 90, 120));
	state.timeblocking.todo_draft = "Call the client".into();
	let mut ui = render(&state, Size::new(900.0, 900.0));
	let _ = ui.click("Add task")?;
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(zenosyne::timeblocking::Action::AddTodo(id)) if id == "standup"
	)));
	drop(state);
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Backlog)),
	);
	assert!(state.timeblocking.block.is_none());
	Ok(())
}

#[test]
fn time_block_actions_follow_task_lists_and_delete_requires_confirmation() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	state.timeblocking.planner.gap = Some((0, 90, 120));

	for width in [500.0, 660.0] {
		let mut ui = render(&state, Size::new(width, 1000.0));
		let rail_end = ui.find("+ Add after block")?.bounds();
		let picker = ui.find("Add to block")?.bounds();
		let add = ui.find("Add task")?.bounds();
		let tasks = ui.find("Available tasks")?.bounds();
		let habits = ui.find("Available habits")?.bounds();
		let delete = ui.find("Delete")?.bounds();
		let close = ui.find("Close")?.bounds();
		assert!(rail_end.y + rail_end.height <= picker.y);
		assert!(picker.y + picker.height <= add.y);
		assert!(add.y + add.height < tasks.y);
		assert!(tasks.y + tasks.height < habits.y);
		assert!(habits.y + habits.height < delete.y);
		assert_eq!(delete.y, close.y);
		assert!(delete.x + delete.width <= close.x);
		assert!(close.x + close.width <= width);
		let _ = ui.click("Delete")?;
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Event(EventMessage::EventDeleteRequested(id)) if id == "standup"
		)));
	}

	let mut ui = render(&state, Size::new(660.0, 1000.0));
	let _ = ui.click("Close")?;
	assert!(
		ui.into_messages()
			.any(|message| matches!(message, Message::TimeBlocking(Action::Close)))
	);

	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventDeleteRequested("standup".into())),
	);
	assert_eq!(state.calendar.pending_delete.as_deref(), Some("standup"));
	let mut ui = render(&state, Size::new(660.0, 720.0));
	assert!(ui.find("Delete this event?").is_ok());
	let _ = ui.click("Cancel")?;
	assert!(
		ui.into_messages()
			.any(|message| matches!(message, Message::Event(EventMessage::EventDeleteCancelled)))
	);
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventDeleteCancelled),
	);
	assert!(state.calendar.event("standup").is_some());
	assert!(state.timeblocking.block.is_some());
	Ok(())
}

#[test]
fn event_details_sit_to_the_right_of_the_time_block_panel() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::Details("task:planned".into())),
	);
	assert!(state.timeblocking.block.is_some());
	assert!(state.calendar.open_event.is_some());

	let mut ui = render(&state, Size::new(400.0 + 360.0, 900.0));
	let block = ui.find("Stream 1")?.bounds();
	let details = ui.find("Complete task")?.bounds();

	assert!(
		block.x < details.x,
		"the panel should be left of the details: {block:?} {details:?}"
	);

	Ok(())
}

#[test]
fn planned_task_status_can_be_changed_and_undone_without_hiding_the_task() -> Result<(), Error> {
	use zenosyne::timeblocking::{self as tb, TaskStatus};
	let mut state = timeblocking_state();
	let id = "task:planned";
	let metrics = zenosyne::ui::layout::Metrics::of(Size::new(400.0, 1200.0));
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let original = state.calendar.event(id).unwrap().clone();
	for (ignore, expected) in [
		(false, TaskStatus::Completed),
		(false, TaskStatus::Active),
		(true, TaskStatus::Ignored),
		(true, TaskStatus::Active),
		(true, TaskStatus::Ignored),
		(false, TaskStatus::Completed),
		(true, TaskStatus::Ignored),
		(true, TaskStatus::Active),
	] {
		let previous = tb::task_status(state.calendar.event(id).unwrap());
		let message = if ignore {
			Message::Task(TaskMessage::TaskIgnoreToggled(id.into()))
		} else {
			Message::Task(TaskMessage::TaskToggled(id.into()))
		};
		let _ = app::update(&mut state, message);
		let task = state.calendar.event(id).unwrap().clone();
		assert_eq!(tb::task_status(&task), expected);
		assert_eq!(task.completed, expected != TaskStatus::Active);
		assert_eq!((task.start, task.end), (original.start, original.end));
		let _ = app::update(
			&mut state,
			Message::Task(TaskMessage::TaskCompletionSaved(
				id.into(),
				previous,
				Ok(task),
			)),
		);
		assert!(!state.task_operations.busy.contains_task(id));
		let task = state.calendar.event(id).unwrap();
		let mut actions = at(
			Size::new(260.0, 240.0),
			zenosyne::ui::timeblocking::task_actions(&state, task, &metrics),
		);
		assert!(
			actions
				.find(if expected == TaskStatus::Completed {
					"Uncomplete task"
				} else {
					"Complete task"
				})
				.is_ok()
		);
		let _ = actions.click(if expected == TaskStatus::Ignored {
			"Unignore Task"
		} else {
			"Ignore Task"
		})?;
		assert!(actions.into_messages().any(|message| matches!(message,
            Message::Task(TaskMessage::TaskIgnoreToggled(id)) if id == "task:planned")));
		assert!(
			tb::assigned(&state, state.calendar.event("standup").unwrap())
				.iter()
				.any(|task| task.id == id)
		);
		let mut ui = at(
			metrics.size,
			zenosyne::ui::timeblocking::panel(&state, &metrics),
		);
		assert!(ui.find("Write proposal").is_ok());
		assert!(
			ui.find(if expected == TaskStatus::Active {
				"○"
			} else {
				"●"
			})
			.is_ok()
		);
	}

	// A rejected unignore restores the ignored marker and keeps the assignment.
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskIgnoreToggled(id.into())),
	);
	let task = state.calendar.event(id).unwrap().clone();
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskCompletionSaved(
			id.into(),
			TaskStatus::Active,
			Ok(task),
		)),
	);
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskIgnoreToggled(id.into())),
	);
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskCompletionSaved(
			id.into(),
			TaskStatus::Ignored,
			Err("Offline".into()),
		)),
	);
	assert_eq!(
		tb::task_status(state.calendar.event(id).unwrap()),
		TaskStatus::Ignored
	);
	assert_eq!(state.calendar.error.as_deref(), Some("Offline"));
	let mut ui = at(
		metrics.size,
		zenosyne::ui::timeblocking::panel(&state, &metrics),
	);
	ui.click("Write proposal")?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let mut ui = at(
		metrics.size,
		zenosyne::ui::timeblocking::panel(&state, &metrics),
	);
	ui.click("Remove")?;
	assert!(ui.into_messages().any(|m| matches!(m,
        Message::TimeBlocking(tb::Action::Unassign(id)) if id == "task:planned")));
	Ok(())
}

/// The task editor has a project, a priority and a location. Picking one
/// saves it without closing the details.
#[test]
fn the_task_editor_sets_project_and_priority_and_offers_a_location() -> Result<(), Error> {
	use zenosyne::timeblocking::{Action, Priority};
	use zenosyne::travel::{Action as Travel, PickTarget};

	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventEditOpened("task:backlog".into())),
	);
	// Tall enough to fit the whole editor, since a click needs its target on screen.
	let size = Size::new(560.0, 2000.0);

	let mut ui = render(&state, size);
	let _ = ui.click("P1")?;
	assert!(ui.into_messages().any(|message| matches!(message,
        Message::TaskEditor(zenosyne::task_editor::Action::Priority(id, Some(Priority::P1))) if id == "task:backlog")));

	// Projects are added through a picker with its own search box.
	let mut ui = render(&state, size);
	let _ = ui.click("Add project")?;
	assert!(ui.into_messages().any(|message| matches!(message,
        Message::TaskEditor(zenosyne::task_editor::Action::ProjectPicker(id, true)) if id == "task:backlog")));
	let _ = app::update(
		&mut state,
		Message::TaskEditor(zenosyne::task_editor::Action::ProjectPicker(
			"task:backlog".into(),
			true,
		)),
	);
	state.task_editor_mut().project_query = "calc".into();
	let mut ui = render(&state, size);
	assert!(ui.find("Other/School/Calculus").is_ok());
	assert!(ui.find("Other/School/Homework").is_err());
	let _ = ui.click("Other/School/Calculus")?;
	assert!(ui.into_messages().any(|message| matches!(message,
        Message::TaskEditor(zenosyne::task_editor::Action::ProjectAdd(id, 3)) if id == "task:backlog")));

	// The location button opens the place search for this task.
	let mut ui = render(&state, size);
	let _ = ui.click("Add location")?;
	assert!(ui.into_messages().any(|message| matches!(message,
        Message::Travel(Travel::OpenPicker(PickTarget::Task(id))) if id == "task:backlog")));

	// The saved choice comes back on the task, and the details stay open.
	let _ = app::update(
		&mut state,
		Message::TaskEditor(zenosyne::task_editor::Action::ProjectAdd(
			"task:backlog".into(),
			2,
		)),
	);
	let mut saved = state.calendar.event("task:backlog").unwrap().clone();
	let mut data = saved
		.details
		.task_data
		.take()
		.unwrap_or(zenosyne::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		});
	data.metadata.projects = vec![2];
	data.metadata.priority = Some(Priority::P2);
	saved.details.task_data = Some(data);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::Saved("task:backlog".into(), Ok(saved))),
	);
	assert_eq!(state.calendar.open_event.as_deref(), Some("task:backlog"));

	let task = state.calendar.event("task:backlog").unwrap();
	let metadata = zenosyne::timeblocking::metadata(task);
	assert_eq!(
		(metadata.projects, metadata.priority),
		(vec![2], Some(Priority::P2))
	);
	let mut ui = render(&state, size);
	assert!(ui.find("Other/School/Homework").is_ok());
	Ok(())
}

/// Labels are typed into the task editor and added to the task.
#[test]
fn the_task_editor_adds_custom_labels() -> Result<(), Error> {
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventEditOpened("task:backlog".into())),
	);

	// Open the label picker, type a custom label, and click "Create label".
	let mut ui = render(&state, Size::new(560.0, 1400.0));
	let _ = ui.click("Add label")?;
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TaskEditor(zenosyne::task_editor::Action::LabelPicker(id, true))
			if id == "task:backlog"
	)));
	let _ = app::update(
		&mut state,
		Message::TaskEditor(zenosyne::task_editor::Action::LabelPicker(
			"task:backlog".into(),
			true,
		)),
	);
	state.task_editor_mut().label_draft = "deep work".into();

	let mut ui = render(&state, Size::new(560.0, 1400.0));
	assert!(ui.find("Search labels…").is_err()); // the typed text replaces the hint
	let _ = ui.click("Create label")?;
	assert!(ui.into_messages().any(|message| matches!(message,
        Message::TaskEditor(zenosyne::task_editor::Action::AddLabel(id, label))
            if id == "task:backlog" && label == "deep work")));
	Ok(())
}

#[test]
fn task_actions_are_ordered_reachable_and_delete_requires_confirmation() -> Result<(), Error> {
	for screen in [Screen::Calendar, Screen::Backlog] {
		for width in WIDTHS {
			let mut state = timeblocking_state();
			state.screen = screen;
			let _ = app::update(
				&mut state,
				Message::Event(EventMessage::EventEditOpened("task:backlog".into())),
			);
			let size = Size::new(width, 800.0);
			// Render the independent details editor at its configured width.
			let render_size = Size::new(width + 360.0, 800.0);
			let mut ui = render(&state, render_size);
			let mut bottom = 0.0;
			for label in [
				"Complete task",
				"Ignore Task",
				"Move to backlog",
				"Delete task",
			] {
				let bounds = ui.find(label)?.bounds();
				assert!(bounds.y >= bottom, "{label} is out of order");
				assert!(
					bounds.y + bounds.height <= size.height,
					"{label} is outside {width}px {screen:?}: {bounds:?}"
				);
				bottom = bounds.y + bounds.height;
			}
			let _ = ui.click("Ignore Task")?;
			assert!(ui.into_messages().any(|message| matches!(message,
                Message::Task(TaskMessage::TaskIgnoreToggled(id)) if id == "task:backlog")));
			let mut ui = render(&state, render_size);
			let _ = ui.click("Delete task")?;
			assert!(ui.into_messages().any(|message| matches!(message,
                Message::Task(TaskMessage::TaskDeleteRequested(id)) if id == "task:backlog")));
			let _ = app::update(
				&mut state,
				Message::Task(TaskMessage::TaskDeleteRequested("task:backlog".into())),
			);
			assert!(state.calendar.event("task:backlog").is_some());
			assert!(state.task_operations.busy.is_empty());
			let mut ui = render(&state, render_size);
			assert!(
				ui.find("Are you sure you want to delete this task?")
					.is_ok()
			);
			let _ = ui.click("Cancel")?;
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::Event(EventMessage::EventDeleteCancelled)
			)));
			let _ = app::update(
				&mut state,
				Message::Event(EventMessage::EventDeleteCancelled),
			);
			assert!(state.calendar.event("task:backlog").is_some());
			assert!(state.calendar.pending_delete.is_none());
		}
	}
	let mut state = timeblocking_state();
	let task = state.calendar.event("task:planned").unwrap();
	let key = zenosyne::timeblocking::task_key(task);
	state.config.task_work.start(
		key.clone(),
		task.title.clone(),
		zenosyne::timeblocking::metadata(task).block,
		chrono::Utc::now(),
	);
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskDeleteConfirmed("task:planned".into())),
	);
	assert!(
		state.task_operations.busy.is_empty(),
		"must request confirmation first"
	);
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskDeleteRequested("task:planned".into())),
	);
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskDeleteConfirmed("task:planned".into())),
	);
	assert!(state.task_operations.busy.contains_task("task:planned"));
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskDeleted("task:planned".into(), Ok(()))),
	);
	// The task stays in view, locked by the local edits, until Google
	// confirms the delete.
	assert!(state.calendar.event("task:planned").is_some());
	assert!(state.calendar.event("standup").is_some());
	assert!(state.task_operations.busy.is_empty());
	assert!(!state.config.task_work.running(&key));
	Ok(())
}

#[test]
fn the_task_field_is_always_open_beside_its_button_and_the_add_area_accepts_a_drop()
-> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableAll(true)),
	);
	// Nothing has to be picked on the rail or clicked first.
	assert!(state.timeblocking.planner.gap.is_none());
	let size = Size::new(400.0, 1200.0);
	let metrics = zenosyne::ui::layout::Metrics::of(size);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	let field = ui.find("Write a task")?.bounds();
	let add = ui.find("Add task")?.bounds();
	let search = ui.find("Search tasks and habits")?.bounds();
	assert!(ui.find("Cancel").is_err());
	assert!(ui.find("×").is_err());
	// The button sits beside the field, and searching comes after both.
	assert!(field.x + field.width <= add.x);
	assert!(add.y < field.y + field.height && field.y < add.y + add.height);
	assert!(field.y + field.height < search.y);
	assert!(add.y + add.height < search.y);
	ui.click("Write a task")?;
	ui.typewrite("Call the client");
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::TodoDraft(text)) if text == "Call the client"
	)));

	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	let slot = ui.find("Write a task")?;
	let task = ui.find("Research outline")?;
	let start = task.bounds().center();
	let end = slot.bounds().center();
	assert!(start.distance(end) >= 4.0);
	ui.point_at(start);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
		iced::mouse::Button::Left,
	))]);
	ui.point_at(end);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
		position: end,
	})]);
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(
		|message| matches!(message, Message::TimeBlocking(Action::Drag(id, _)) if id == "task:backlog")
	));
	for message in messages {
		let _ = app::update(&mut state, message);
	}
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	ui.point_at(end);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
		iced::mouse::Button::Left,
	))]);
	assert!(ui.into_messages().any(|message| {
		matches!(message, Message::TimeBlocking(Action::DropBlock(id)) if id == "standup")
	}));
	Ok(())
}

#[test]
fn picking_free_time_shows_where_new_items_go() -> Result<(), Error> {
	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let size = Size::new(400.0, 1200.0);
	let metrics = zenosyne::ui::layout::Metrics::of(size);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(
		ui.find("Adds after the last task, or in free time picked on the rail.")
			.is_ok()
	);
	ui.click("+ Add after block")?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert_eq!(state.timeblocking.planner.gap, Some((0, 90, 100)));
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Adds after the block ends.").is_ok());
	// The picked free time says so, and picking it again unpicks it.
	ui.click("Adding after block")?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	assert!(state.timeblocking.planner.gap.is_none());
	Ok(())
}

#[test]
fn dragging_a_planned_task_edge_changes_the_card_before_release() -> Result<(), Error> {
	use iced::{Event, mouse};
	use zenosyne::timeblocking::Action;

	let mut state = timeblocking_state();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::Plan("standup".into())),
	);
	let size = Size::new(400.0, 1200.0);
	let metrics = zenosyne::ui::layout::Metrics::of(size);
	let card = iced::widget::Id::new("planned-task:task:planned");
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	let before = ui.find(card.clone())?.bounds();
	let edge = Point::new(before.center_x(), before.y + before.height - 1.0);
	ui.point_at(edge);
	ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
		mouse::Button::Left,
	))]);
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let resize = state.timeblocking.planner.resize.as_ref().unwrap();
	assert_eq!(resize.id, "task:planned");
	assert!(!resize.start_edge);

	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	let position = edge + iced::Vector::new(0.0, 20.0);
	ui.point_at(position);
	ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find(card)?.bounds().height > before.height);
	ui.point_at(position);
	ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
		mouse::Button::Left,
	))]);
	assert!(
		ui.into_messages()
			.any(|message| matches!(message, Message::TimeBlocking(Action::ClockRail(_))))
	);
	Ok(())
}

#[test]
fn planned_item_editor_shows_both_endpoints_at_narrow_widths() -> Result<(), Error> {
	use zenosyne::ui::{
		controls::{clock_caption, day_caption},
		layout::Metrics,
		timeblocking::panel,
	};
	let mut state = timeblocking_state();
	let block = state.calendar.event_mut("standup").unwrap();
	block.details.options.block_streams = (0..3)
		.map(|id| zenosyne_core::timeblocking::planner::Stream {
			id,
			name: format!("Stream {}", id + 1),
		})
		.collect();
	block.start = block
		.start
		.date_naive()
		.and_hms_opt(23, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	block.end = block.start + chrono::Duration::hours(1);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let size = Size::new(400.0, 1000.0);
	let mut ui = at(size, panel(&state, &Metrics::of(size)));
	ui.click("Write proposal")?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let draft = state.timeblocking.planner.draft.as_ref().unwrap();
	let format = state.config.appearance.time_format;
	let start_clock = clock_caption(draft.start.time(), format);
	let end_clock = clock_caption(draft.end.time(), format);
	let start_day = day_caption(draft.start.date_naive());
	let end_day = day_caption(draft.end.date_naive());

	for width in [180.0, 260.0, 400.0] {
		let size = Size::new(width, 1500.0);
		let mut ui = at(size, panel(&state, &Metrics::of(size)));
		let rail_end = ui.find("+ Add after block")?.visible_bounds().unwrap();
		let start = ui.find("Start")?.visible_bounds().unwrap();
		let end = ui.find("End")?.visible_bounds().unwrap();
		let start_date = ui.find(start_day.as_str())?.visible_bounds().unwrap();
		let end_date = ui.find(end_day.as_str())?.visible_bounds().unwrap();
		let start_time = ui.find(start_clock.as_str())?.visible_bounds().unwrap();
		let end_time = ui.find(end_clock.as_str())?.visible_bounds().unwrap();
		assert!(rail_end.y + rail_end.height <= start.y, "at {width}px");
		assert!(start.y + start.height <= end.y, "at {width}px");
		assert!(
			start_date.y + start_date.height <= end_date.y,
			"at {width}px"
		);
		assert!(
			start_time.y + start_time.height <= end_time.y,
			"at {width}px"
		);
		let cancel = ui.find("Cancel")?.visible_bounds().unwrap();
		let close = ui.find("Close")?.visible_bounds().unwrap();
		let save = ui.find("Save")?.visible_bounds().unwrap();
		let remove = ui.find("Remove")?.visible_bounds().unwrap();
		let add_task = ui.find("Write a task")?.visible_bounds().unwrap();
		assert_eq!(cancel.size(), remove.size());
		assert!(end_time.y + end_time.height <= cancel.y, "at {width}px");
		assert!(remove.y + remove.height <= save.y, "at {width}px");
		assert!(save.y + save.height <= add_task.y, "at {width}px");
		assert!(add_task.y + add_task.height <= close.y, "at {width}px");
	}
	Ok(())
}

#[test]
fn one_search_filters_available_tasks_and_habits_without_hiding_the_rail() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	state.habits.library.habits.extend([
		zenosyne::habits::Habit::new("invoice", "File invoices"),
		zenosyne::habits::Habit::new("walk", "Take a walk"),
	]);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	let size = Size::new(400.0, 1000.0);
	let metrics = zenosyne::ui::layout::Metrics::of(size);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	ui.click("+ Add after block")?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Send invoice").is_ok());
	assert!(ui.find("File invoices").is_ok());
	assert!(ui.find("Take a walk").is_ok());
	ui.click("Search tasks and habits")?;
	ui.typewrite("invoice");
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::AvailableQuery(query)) if query == "invoice"
	)));

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableQuery("  INVOICE  ".into())),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Send invoice").is_ok());
	assert!(ui.find("File invoices").is_ok());
	assert!(ui.find("Research outline").is_err());
	assert!(ui.find("Take a walk").is_err());
	assert!(ui.find("Write proposal").is_ok());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableQuery("nope".into())),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("No matching tasks").is_ok());
	assert!(ui.find("No matching habits").is_ok());
	assert!(ui.find("Research outline").is_err());
	assert!(ui.find("Write proposal").is_ok());
	Ok(())
}

#[test]
fn available_task_titles_have_room_above_the_estimate_at_narrow_widths() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	let title = "Do video for cs department fundraising";
	state.calendar.event_mut("task:backlog").unwrap().title = title.into();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::Plan("standup".into())),
	);
	state.timeblocking.planner.gap = Some((0, 90, 120));
	state.timeblocking.available_query = "fundraising".into();
	for width in [180.0, 260.0, 320.0] {
		let size = Size::new(width, 1000.0);
		let metrics = zenosyne::ui::layout::Metrics::of(size);
		let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
		let title = ui.find(title)?.visible_bounds().unwrap();
		let estimate = ui.find("Estimate: 0m")?.visible_bounds().unwrap();
		assert!(title.y + title.height <= estimate.y, "at {width}px");
		assert!(title.height <= 52.0, "at {width}px, title is {title:?}");
		ui.click("+")?;
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::TimeBlocking(Action::Assign(task, block))
				if task == "task:backlog" && block == "standup"
		)));
	}
	Ok(())
}

#[test]
fn available_tasks_show_timed_tasks_with_all_tasks_or_show_planned() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	let mut task = state.calendar.event("task:backlog").unwrap().clone();
	task.id = "task:timed".into();
	task.title = "Scheduled call".into();
	task.all_day = false;
	task.start = state
		.calendar
		.day
		.and_hms_opt(9, 30, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	task.end = task.start + chrono::Duration::minutes(30);
	state.calendar.add_event(task);

	// Check the field itself, including when the task has no due day yet.
	// The clock time is Calendar-backed, but the date is still undated.
	let mut task = state.calendar.event("task:backlog").unwrap().clone();
	task.id = "task:undated-timed".into();
	task.title = "Undated call".into();
	task.all_day = false;
	task.start = zenosyne::timeblocking::UNDATED
		.and_hms_opt(10, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	task.end = task.start + chrono::Duration::minutes(30);
	state.calendar.add_event(task);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	state.timeblocking.planner.gap = Some((0, 90, 100));

	// Render just the panel so a task on the calendar cannot mask list filtering.
	let size = Size::new(400.0, 1500.0);
	let metrics = zenosyne::ui::layout::Metrics::of(size);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	// "All tasks" means every open task, planned ones included.
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Scheduled call").is_ok());
	assert!(ui.find("Undated call").is_ok());
	let all = ui.find("All tasks")?.bounds();
	let planned = ui.find("Show planned tasks")?.bounds();
	assert!(planned.y > all.y);
	ui.point_at(Point::new(
		planned.x + planned.width + 20.0,
		planned.center().y,
	));
	ui.simulate(iced_test::simulator::click());
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::AvailablePlanned(true))
	)));

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailablePlanned(true)),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Scheduled call").is_ok());
	assert!(ui.find("Undated call").is_ok());
	assert!(ui.find("Research outline").is_ok());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableAll(false)),
	);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableQuery("CALL".into())),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Scheduled call").is_ok());
	assert!(ui.find("Undated call").is_err());
	assert!(ui.find("Research outline").is_err());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailablePlanned(false)),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Scheduled call").is_err());
	assert!(ui.find("No matching tasks").is_ok());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailablePlanned(true)),
	);
	let _ = app::update(&mut state, Message::TimeBlocking(Action::Close));
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	assert!(!state.timeblocking.available_planned);
	assert!(!state.timeblocking.available_today_only);
	assert!(state.timeblocking.available_query.is_empty());
	Ok(())
}

#[test]
fn available_tasks_default_to_all_dates_and_can_show_only_today() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let mut state = timeblocking_state();
	let today = Local::now().date_naive();
	let mut later = state.calendar.event("task:backlog").unwrap().clone();
	later.id = "task:later".into();
	later.title = "Plan Friday".into();
	let tomorrow = today + chrono::Duration::days(1);
	later.start = tomorrow
		.and_hms_opt(9, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	later.end = later.start + chrono::Duration::days(1);
	state.calendar.add_event(later);
	let task = state.calendar.event_mut("task:backlog").unwrap();
	task.start = today
		.and_hms_opt(9, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.unwrap();
	task.end = task.start + chrono::Duration::days(1);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::Plan("standup".into())),
	);
	state.timeblocking.planner.gap = Some((0, 90, 100));

	let size = Size::new(400.0, 1000.0);
	let metrics = zenosyne::ui::layout::Metrics::of(size);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Plan Friday").is_ok());
	assert!(ui.find("Send invoice").is_ok());
	assert!(ui.find("Write proposal").is_ok());
	let label = ui.find("All tasks")?;
	let bounds = label.bounds();
	ui.point_at(Point::new(
		bounds.x + bounds.width + 20.0,
		bounds.center().y,
	));
	ui.simulate(iced_test::simulator::click());
	assert!(
		ui.into_messages()
			.any(|message| matches!(message, Message::TimeBlocking(Action::AvailableAll(false))))
	);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableAll(false)),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Plan Friday").is_err());
	assert!(ui.find("Send invoice").is_err());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::AvailableAll(true)),
	);
	let mut ui = at(size, zenosyne::ui::timeblocking::panel(&state, &metrics));
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Plan Friday").is_ok());
	assert!(ui.find("Send invoice").is_ok());
	Ok(())
}

#[test]
fn backlog_shows_unscheduled_tasks_with_independent_deadline_and_time_editors() -> Result<(), Error>
{
	let mut state = timeblocking_state();
	state.screen = Screen::Backlog;
	let mut ui = render(&state, Size::new(420.0, 720.0));
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Write proposal").is_err());
	assert!(ui.find("Send invoice").is_ok());
	let _ = ui.click("Research outline")?;
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(
		|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "task:backlog")
	));
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventEditOpened("task:backlog".into())),
	);
	assert_eq!(state.task_editor().title, "Research outline");
	let _ = app::update(
		&mut state,
		Message::TaskEditor(zenosyne::task_editor::Action::EditTitle),
	);
	let _ = app::update(
		&mut state,
		Message::TaskEditor(zenosyne::task_editor::Action::Title(
			"Revised outline".into(),
		)),
	);
	let mut ui = render(&state, Size::new(420.0, 720.0));
	ui.click(iced::widget::Id::new("task-title"))?;
	ui.tap_key(iced::keyboard::key::Named::Enter);
	assert!(ui.into_messages().any(|message| matches!(message,
		Message::TaskEditor(zenosyne::task_editor::Action::SaveTitle(id)) if id == "task:backlog"
	)));
	Ok(())
}

#[test]
fn backlog_shows_only_the_parked_list_and_filters_by_search() -> Result<(), Error> {
	use zenosyne::timeblocking::{Action, Metadata};
	let mut state = timeblocking_state();
	state.screen = Screen::Backlog;
	state.calendar.calendars.push(zenosyne::calendar::Calendar {
		id: "tasks:errands".into(),
		name: "Errands".into(),
		color: iced::Color::from_rgb8(52, 168, 83),
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	let mut errand = state.calendar.event("task:backlog").unwrap().clone();
	errand.id = "task:errand".into();
	errand.calendar_id = "tasks:errands".into();
	errand.title = "Buy stamps".into();
	set_task_metadata(&mut errand, "", Metadata::default());
	state.calendar.add_event(errand);

	// Only the configured backlog list is shown, not every unscheduled task.
	let mut ui = render(&state, Size::new(420.0, 720.0));
	for label in ["Inbox", "Research outline", "Send invoice"] {
		assert!(ui.find(label).is_ok(), "missing {label}");
	}
	assert!(
		ui.find("Buy stamps").is_err(),
		"a task on another list must not appear in the backlog"
	);
	let search = ui.find("Search title or description…")?;
	ui.point_at(search.bounds().center());
	ui.simulate(iced_test::simulator::click());
	ui.typewrite("outline");
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(Action::BacklogQuery(query)) if query == "outline"
	)));

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::BacklogQuery("INVOICE".into())),
	);
	let mut ui = render(&state, Size::new(420.0, 720.0));
	assert!(ui.find("Send invoice").is_ok());
	assert!(ui.find("Research outline").is_err());
	drop(ui);

	// The description is searched as well as the title.
	state
		.calendar
		.events
		.iter_mut()
		.find(|event| event.id == "task:backlog")
		.unwrap()
		.details
		.description = "Read the grant guidelines".into();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::BacklogQuery("grant".into())),
	);
	let mut ui = render(&state, Size::new(420.0, 720.0));
	assert!(ui.find("Research outline").is_ok());
	assert!(ui.find("Send invoice").is_err());
	drop(ui);

	// Choosing a different list in Settings changes what the backlog shows.
	state.config.calendar.backlog_list = Some("tasks:errands".into());
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::BacklogQuery(String::new())),
	);
	let mut ui = render(&state, Size::new(420.0, 720.0));
	assert!(ui.find("Buy stamps").is_ok());
	assert!(ui.find("Errands").is_ok());
	assert!(ui.find("Research outline").is_err());
	assert!(ui.find("Send invoice").is_err());
	drop(ui);

	// The list name and search stay inside a 180px window.
	let mut ui = render(&state, Size::new(180.0, 720.0));
	for label in ["Search title or description…", "Buy stamps"] {
		let bounds = ui.find(label)?.bounds();
		assert!(
			bounds.x >= -1.0 && bounds.x + bounds.width <= 181.0,
			"{label} escapes the 180px window: {bounds:?}"
		);
	}
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::BacklogQuery("nope".into())),
	);
	let mut ui = render(&state, Size::new(420.0, 720.0));
	assert!(ui.find("No matching tasks").is_ok());
	assert!(ui.find("Buy stamps").is_err());
	Ok(())
}

#[test]
fn the_triaged_tab_lists_triaged_tasks_without_a_triage_button() {
	let mut state = timeblocking_state();
	state.screen = Screen::Triaged;
	// Move the parked task onto the default triaged list.
	state
		.calendar
		.event_mut("task:backlog")
		.unwrap()
		.calendar_id = "tasks:Triaged".into();

	for width in [180.0, 420.0, 900.0] {
		let mut ui = render(&state, Size::new(width, 720.0));
		assert!(
			ui.find("Research outline").is_ok(),
			"missing task at {width}px"
		);
		assert!(ui.find("Move to backlog").is_ok());
		assert!(
			ui.find("Triage").is_err(),
			"an already-triaged task offers no Triage button at {width}px"
		);
	}
}

#[test]
fn overdue_tasks_can_be_hidden_without_hiding_backlog_or_events() {
	let mut state = timeblocking_state();
	assert!(
		state
			.calendar
			.all_day_events(&state.config.calendar)
			.any(|e| e.id == "task:overdue")
	);
	assert!(
		!state
			.calendar
			.all_day_events(&state.config.calendar)
			.any(|e| e.id == "task:backlog")
	);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::HideOverdue(true)),
	);
	assert!(
		!state
			.calendar
			.all_day_events(&state.config.calendar)
			.any(|e| e.id == "task:overdue")
	);
	assert!(state.calendar.event("task:backlog").is_some());
	assert!(state.calendar.event("standup").is_some());
}

#[test]
fn the_calendar_has_a_backlog_control_and_no_todos_menu() -> Result<(), Error> {
	let mut state = state();
	let mut ui = render(&state, Size::new(360.0, 600.0));
	ui.click(iced::widget::Id::new("plan-menu-toggle"))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let mut ui = render(&state, Size::new(360.0, 600.0));
	let menu = ui.find(iced::widget::Id::new("plan-menu"))?.bounds();
	ui.click(text_in("Multi-day", menu))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let mut ui = render(&state, Size::new(360.0, 600.0));
	ui.click("Backlog")?;
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::Navigation(NavigationMessage::PlanTabSelected(
			zenosyne::app::PlanTab::Backlog
		))
	)));
	Ok(())
}

#[test]
fn task_drag_handles_start_a_drag_and_task_rows_accept_a_drop() -> Result<(), Error> {
	use zenosyne::timeblocking::Action;
	let state = timeblocking_state();
	let task = state.calendar.event("task:backlog").unwrap();
	let metrics = zenosyne::ui::layout::Metrics::of(Size::new(400.0, 70.0));
	let mut ui = at(
		Size::new(400.0, 70.0),
		zenosyne::ui::timeblocking::task_row(&state, task, &metrics, false),
	);
	let origin = ui.find("⠿")?.bounds().center();
	ui.point_at(origin);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
		iced::mouse::Button::Left,
	))]);
	let position = Point::new(origin.x, origin.y + 8.0);
	ui.point_at(position);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
		position,
	})]);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
		iced::mouse::Button::Left,
	))]);
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(
		messages.iter().any(
			|m| matches!(m, Message::TimeBlocking(Action::Drag(id, _)) if id == "task:backlog")
		)
	);
	assert!(
		messages.iter().any(
			|m| matches!(m, Message::TimeBlocking(Action::DropTask(id)) if id == "task:backlog")
		)
	);
	Ok(())
}

#[test]
fn invalid_rescheduling_keeps_the_task_and_reports_the_date_problem() {
	let mut state = timeblocking_state();
	let before = state.calendar.event("task:backlog").unwrap().clone();
	let _ = app::update(
		&mut state,
		Message::TaskEditor(zenosyne::task_editor::Action::DueDate(
			"task:backlog".into(),
			"not a date".into(),
		)),
	);
	assert_eq!(state.calendar.event("task:backlog"), Some(&before));
	assert!(state.task_operations.busy.is_empty());
	assert!(
		state
			.calendar
			.error
			.as_deref()
			.unwrap()
			.contains("YYYY-MM-DD")
	);
}

#[test]
fn a_sync_started_before_a_task_edit_cannot_replace_the_edited_tasks() {
	let mut state = timeblocking_state();
	state.task_operations.revision = 2;
	let _ = app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSyncedAt(
			1,
			Ok(zenosyne::calendar::sample_snapshot()),
		)),
	);
	assert!(state.calendar.event("task:planned").is_some());
	assert!(state.calendar.event("task:backlog").is_some());
}

fn focus_state() -> State {
	use zenosyne::timeblocking::{self as tb, Action};
	let mut state = timeblocking_state();
	let now = chrono::Utc::now();
	let block = state.calendar.event_mut("standup").unwrap();
	block.start = (now - chrono::Duration::minutes(20)).with_timezone(&Local);
	block.end = block.start + chrono::Duration::hours(1);
	let block_key = tb::block_key(block);
	let planned = state.calendar.event_mut("task:planned").unwrap();
	let mut meta = tb::metadata(planned);
	meta.minutes = 30;
	planned.details.task_data.as_mut().unwrap().metadata = meta.clone();
	let key = tb::task_key(planned);
	let mut second = planned.clone();
	second.id = "task:second".into();
	second.title = "Review the draft".into();
	meta.minutes = 20;
	meta.order = 2;
	set_task_metadata(&mut second, "", meta.clone());
	state.calendar.add_event(second.clone());
	second.id = "task:done".into();
	second.title = "Gather references".into();
	second.completed = true;
	meta.order = 3;
	set_task_metadata(&mut second, "", meta.clone());
	state.calendar.add_event(second);
	state.config.task_work.start(
		key,
		"Write proposal".into(),
		Some(block_key),
		now - chrono::Duration::minutes(31),
	);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::View("standup".into())),
	);
	state
}

#[test]
fn focused_view_uses_a_modal_without_opening_or_expanding_the_sidebar() {
	let mut state = focus_state();
	assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
	assert!(state.timeblocking.block.is_none());
	let mut ui = render(&state, Size::new(900.0, 720.0));
	for label in [
		"Work",
		"Write proposal",
		"Review the draft",
		"Gather references",
		"Plan",
		"Actual",
	] {
		assert!(ui.find(label).is_ok(), "missing {label}");
	}
	drop(ui);
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(zenosyne::timeblocking::Action::CloseView),
	);
	assert!(state.timeblocking.focus.is_none());
	assert!(
		state.config.task_work.active().is_some(),
		"closing the view should retain the running task"
	);
}

#[test]
fn work_sessions_stop_on_completion_and_remain_visible_and_saved() {
	use zenosyne::timeblocking::{self as tb};
	let mut state = focus_state();
	let key = tb::task_key(state.calendar.event("task:planned").unwrap());
	let _ = app::update(
		&mut state,
		Message::Task(TaskMessage::TaskToggled("task:planned".into())),
	);
	assert!(!state.config.task_work.running(&key));
	assert!(state.calendar.event("task:planned").unwrap().completed);
	let block = state.calendar.event("standup").unwrap();
	assert!(
		tb::assigned_all(&state, block)
			.iter()
			.any(|e| e.id == "task:planned")
	);
	let elapsed = state.config.task_work.seconds(&key, chrono::Utc::now());
	assert!(elapsed >= 31 * 60);
	assert_eq!(
		elapsed,
		state
			.config
			.task_work
			.seconds(&key, chrono::Utc::now() + chrono::Duration::days(1))
	);
	let saved = toml::to_string(&state.config).unwrap();
	let restored: Config = toml::from_str(&saved).unwrap();
	assert_eq!(restored.task_work, state.config.task_work);
	let _ = app::update(
		&mut state,
		Message::WorkTracking(zenosyne::focus::Action::StartWork("task:done".into())),
	);
	assert!(
		state.config.task_work.active().is_none(),
		"completed tasks cannot start a timer"
	);
}

#[test]
fn start_and_stop_are_local_and_do_not_change_google_task_status() {
	use zenosyne::timeblocking::{self as tb};
	let mut state = focus_state();
	let second = state.calendar.event("task:second").unwrap();
	let key = tb::task_key(second);
	let _ = app::update(
		&mut state,
		Message::WorkTracking(zenosyne::focus::Action::StartWork("task:second".into())),
	);
	assert!(state.config.task_work.running(&key));
	assert_eq!(
		state
			.config
			.task_work
			.sessions
			.iter()
			.filter(|s| s.stopped_at.is_none())
			.count(),
		1
	);
	let _ = app::update(
		&mut state,
		Message::WorkTracking(zenosyne::focus::Action::StopWork("task:second".into())),
	);
	assert!(state.config.task_work.active().is_none());
	assert!(!state.calendar.event("task:second").unwrap().completed);
	assert!(state.task_operations.busy.is_empty());
}

#[test]
fn the_focus_overlay_blocks_controls_in_the_underlying_calendar() -> Result<(), Error> {
	let state = focus_state();
	let mut ui = render(&state, Size::new(900.0, 720.0));
	let _ = ui.click("View")?;
	assert!(
		!ui.into_messages()
			.any(|m| matches!(m, Message::Calendar(CalendarMessage::CalendarMenuToggled)))
	);
	Ok(())
}

#[test]
fn focused_timer_controls_remain_reachable_at_narrow_widths() -> Result<(), Error> {
	for width in [200.0, 320.0, 900.0] {
		let state = focus_state();
		let mut ui = render(&state, Size::new(width, 720.0));
		let _ = ui.click("Stop")?;
		assert!(
			ui.into_messages().any(
				|m| matches!(m,Message::WorkTracking(zenosyne::focus::Action::StopWork(id)) if id == "task:planned")
			),
			"Stop did not work at {width}px"
		);
	}
	Ok(())
}

/// Every task shows once, on the timeline, and has to be on screen with no
/// scrolling, however many tasks there are.
#[test]
fn focused_timeline_fits_the_window_without_scrolling() {
	use zenosyne::timeblocking as tb;
	for (width, height) in [
		(480.0, 900.0),
		(480.0, 600.0),
		(900.0, 720.0),
		(200.0, 720.0),
	] {
		let mut state = focus_state();
		let template = state.calendar.event("task:second").unwrap().clone();
		let mut meta = tb::metadata(&template);
		// Far more than the block's hour holds.
		meta.minutes = 45;
		for (index, id) in ["task:planned", "task:second", "task:errand"]
			.iter()
			.enumerate()
		{
			let mut task = template.clone();
			task.id = (*id).into();
			task.title = format!("Fitted task {index}");
			meta.order = 10 + index as i64;
			set_task_metadata(&mut task, "", meta.clone());
			if state.calendar.event_mut(id).is_some() {
				*state.calendar.event_mut(id).unwrap() = task;
			} else {
				state.calendar.add_event(task);
			}
		}
		let mut ui = render(&state, Size::new(width, height));
		let copies = title_bounds(&mut ui, "Fitted task 2");
		assert_eq!(copies.len(), 1, "at {width}x{height}");
		let last = copies[0];
		assert!(
			last.y >= 0.0 && last.y + last.height <= height,
			"{last:?} overflows at {width}x{height}"
		);
	}
}

/// Every copy of a title in the view, in drawing order.
fn title_bounds(ui: &mut Simulator<'_>, title: &str) -> Vec<iced::Rectangle> {
	use iced_test::selector::Candidate;
	let found = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
	let collected = found.clone();
	let title = title.to_owned();
	// Selecting nothing keeps the search going to the end of the tree.
	let _ = ui.find(move |candidate: Candidate<'_>| -> Option<()> {
		if let Candidate::Text {
			content, bounds, ..
		} = candidate
			&& content == title
		{
			collected.lock().unwrap().push(bounds);
		}
		None
	});
	found.lock().unwrap().clone()
}

#[test]
fn the_pomodoro_follows_work_on_any_task() {
	use zenosyne::timeblocking::{self as tb};
	let mut state = focus_state();
	let second = tb::task_key(state.calendar.event("task:second").unwrap());
	// Work already under way is picked up by the clock on its next tick.
	let _ = app::update(
		&mut state,
		Message::WorkTracking(zenosyne::focus::Action::WorkTick),
	);
	assert!(state.config.pomodoro.running());
	// A minute into the interval, so stopping leaves it part spent.
	state.config.pomodoro.running_since = Some(chrono::Utc::now() - chrono::Duration::seconds(60));
	let _ = app::update(
		&mut state,
		Message::WorkTracking(zenosyne::focus::Action::StopWork("task:planned".into())),
	);
	assert!(state.config.task_work.active().is_none());
	assert!(!state.config.pomodoro.running());
	let mut ui = render(&state, Size::new(900.0, 720.0));
	assert!(ui.find("Paused").is_ok());
	assert!(ui.find("24:00").is_ok());
	drop(ui);

	let _ = app::update(
		&mut state,
		Message::WorkTracking(zenosyne::focus::Action::StartWork("task:second".into())),
	);
	assert!(state.config.task_work.running(&second));
	assert!(state.config.pomodoro.running());
}

#[test]
fn the_pomodoro_lengths_are_behind_its_settings() -> Result<(), Error> {
	for width in [200.0, 480.0, 900.0] {
		let mut state = focus_state();
		let mut ui = render(&state, Size::new(width, 720.0));
		assert!(ui.find("POMODORO").is_err(), "{width}");
		drop(ui);
		let _ = app::update(
			&mut state,
			Message::WorkTracking(zenosyne::focus::Action::PomodoroMenu(true)),
		);
		let mut ui = render(&state, Size::new(width, 720.0));
		assert!(ui.find("25 min").is_ok(), "{width}");
		assert!(ui.find("5 min").is_ok(), "{width}");
		let plus = ui.find("+")?.bounds();
		assert!(plus.x + plus.width <= width, "+ cut off at {width}");
		let _ = ui.click("+")?;
		assert!(
			ui.into_messages().any(|m| matches!(
				m,
				Message::WorkTracking(zenosyne::focus::Action::PomodoroMinutes(true, 1))
			)),
			"{width}"
		);
	}
	Ok(())
}

#[test]
fn a_focused_task_line_completes_with_its_circle_and_opens_with_its_title() -> Result<(), Error> {
	let state = focus_state();
	let mut ui = render(&state, Size::new(480.0, 900.0));
	let _ = ui.click("Review the draft")?;
	let title = ui.find("Review the draft")?.bounds();
	ui.point_at(iced::Point::new(title.x - 15.0, title.center_y()));
	ui.simulate([
		iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
		iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
			iced::mouse::Button::Left,
		)),
	]);
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(
		|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "task:second")
	));
	assert!(
		messages.iter().any(
			|m| matches!(m, Message::Task(TaskMessage::TaskToggled(id)) if id == "task:second")
		)
	);
	Ok(())
}

#[test]
fn a_task_opened_from_the_focus_view_sits_beside_it_and_closes_first() {
	let mut state = focus_state();
	let main = iced::window::Id::unique();
	let editor = iced::window::Id::unique();
	state.main_window = Some(main);
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("task:second".into())),
	);
	assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
	assert_eq!(state.calendar.open_event.as_deref(), Some("task:second"));
	assert!(state.details_pane_open);
	state.editor_window = Some(editor);
	// Focus keeps the timeline's place in the panel; the task opens beside it.
	for (window, size, focus_shown) in [
		(main, Size::new(480.0, 900.0), true),
		(editor, Size::new(state.overlay_width(), 900.0), false),
	] {
		let mut ui = at(size, app::view(&state, window));
		assert_eq!(ui.find("Distracted").is_ok(), focus_shown, "{window:?}");
		assert_eq!(
			ui.find("Complete task").is_ok(),
			window == editor,
			"{window:?}"
		);
	}
	let _ = app::update(&mut state, Message::Event(EventMessage::EventClosed));
	assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
}

#[test]
fn google_sync_keeps_completed_block_tasks_and_stops_their_running_session() {
	let mut state = focus_state();
	let mut snapshot = zenosyne::calendar::sample_snapshot();
	snapshot.day = state.calendar.day;
	snapshot.events = state.calendar.events.clone();
	snapshot
		.events
		.iter_mut()
		.find(|e| e.id == "task:planned")
		.unwrap()
		.completed = true;
	let _ = app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarSynced(Ok(snapshot))),
	);
	assert!(state.config.task_work.active().is_none());
	let block = state.calendar.event("standup").unwrap();
	assert!(
		zenosyne::timeblocking::assigned_all(&state, block)
			.iter()
			.any(|e| e.id == "task:planned" && e.completed)
	);
}

#[test]
fn notes_navigation_and_toolbar_fit_every_width() -> Result<(), Error> {
	for width in WIDTHS {
		let mut state = state();
		state.popup = Some(Popup::MoreMenu);
		let mut ui = render(&state, Size::new(width, HEIGHT));
		ui.click("Notes")?;
		assert!(ui.into_messages().any(|m| matches!(
			m,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Notes))
		)));
		state.popup = None;
		state.screen = Screen::Inbox;
		let mut ui = render(&state, Size::new(width, HEIGHT));
		ui.click("Backlog")?;
		assert!(ui.into_messages().any(|m| matches!(
			m,
			Message::Navigation(NavigationMessage::PlanTabSelected(
				zenosyne::app::PlanTab::Backlog
			))
		)));
	}
	Ok(())
}

#[test]
fn switching_to_notes_closes_time_block_views() {
	let mut state = focus_state();
	state.timeblocking.block = Some("standup".into());

	state.timeblocking.dragging = Some("task:planned".into());
	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Notes)),
	);
	assert_eq!(state.screen, Screen::Notes);
	assert!(state.timeblocking.block.is_none());
	assert!(state.timeblocking.focus.is_none());
	assert!(state.timeblocking.block.is_none());
	assert!(state.timeblocking.dragging.is_none());
	assert!(state.config.task_work.active().is_some());
}

fn set_task_metadata(
	event: &mut zenosyne::calendar::Event,
	prose: &str,
	metadata: zenosyne::timeblocking::Metadata,
) {
	let id = match event.id.as_str() {
		"task:planned" => 100,
		"task:backlog" => 101,
		"task:overdue" => 102,
		"task:second" => 103,
		"task:done" => 104,
		"task:errand" => 105,
		other => panic!("Unknown fixture task: {other}"),
	};
	event.details.description = prose.into();
	event.details.task_data = Some(zenosyne::task_db::TaskData { id, metadata });
}

#[test]
fn deadline_and_time_editors_stay_inside_narrow_backlog_windows() -> Result<(), Error> {
	for width in WIDTHS {
		let mut state = timeblocking_state();
		state.screen = Screen::Backlog;
		let task = state.calendar.event_mut("task:backlog").unwrap();
		task.details.description = "Notes".into();
		task.details.task_data.as_mut().unwrap().metadata.deadline =
			Some(zenosyne_core::calendar::deadline::parse_input("2026-12-31").unwrap());
		let _ = app::update(
			&mut state,
			Message::Event(EventMessage::EventEditOpened("task:backlog".into())),
		);
		assert_eq!(state.task_editor().deadline, "2026-12-31");
		let mut ui = render(&state, Size::new(width, 720.0));
		for label in [
			"Research outline",
			"Deadline",
			"Due Date",
			"Move to backlog",
		] {
			let bounds = ui.find(label)?.bounds();
			assert!(
				bounds.x >= 0.0 && bounds.x + bounds.width <= width + 1.0,
				"{label} escapes the {width}px window: {bounds:?}"
			);
		}
	}
	Ok(())
}

#[test]
fn backlog_sections_are_ordered_and_accept_drops_on_headers_and_tasks() -> Result<(), Error> {
	use zenosyne::timeblocking::{Action, BacklogSection, Metadata};
	let mut state = timeblocking_state();
	state.screen = Screen::Backlog;
	let mut other = state.calendar.event("task:backlog").unwrap().clone();
	other.id = "task:second".into();
	other.title = "Next task".into();
	set_task_metadata(
		&mut other,
		"",
		Metadata {
			backlog_section: BacklogSection::NextMonth,
			..Default::default()
		},
	);
	state.calendar.add_event(other);
	let mut ui = render(&state, Size::new(420.0, 1200.0));
	let mut previous = 0.0;
	for section in BacklogSection::ALL {
		let bounds = ui.find(section.label())?.bounds();
		assert!(bounds.y > previous, "sections must be top to bottom");
		previous = bounds.y;
	}
	let someday = ui.find("Someday")?.bounds().y;
	let never = ui.find("Never")?.bounds().y;
	let task_y = ui.find("Research outline")?.bounds().y;
	assert!(task_y > someday && task_y < never);
	drop(ui);

	for section in BacklogSection::ALL {
		state.timeblocking.dragging = Some("task:backlog".into());
		let mut ui = render(&state, Size::new(420.0, 1200.0));
		let target = ui.find(section.label())?.bounds().center();
		ui.point_at(target);
		ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
			iced::mouse::Button::Left,
		))]);
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(
			messages.iter().any(|m| matches!(m,
				Message::TimeBlocking(Action::DropBacklogSection(value)) if *value == section
			)),
			"no drop for {section:?}: {messages:?}"
		);
	}

	// A drop on an occupied section's task uses the same section as its heading.
	state.timeblocking.dragging = Some("task:backlog".into());
	let mut ui = render(&state, Size::new(420.0, 1200.0));
	let target = ui.find("Next task")?.bounds().center();
	ui.point_at(target);
	ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
		iced::mouse::Button::Left,
	))]);
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(|m| matches!(
		m,
		Message::TimeBlocking(Action::DropBacklogSection(BacklogSection::NextMonth))
	)));
	for message in messages {
		let _ = app::update(&mut state, message);
	}
	assert!(state.timeblocking.dragging.is_none());
	assert!(state.task_operations.busy.contains_task("task:backlog"));
	Ok(())
}

#[test]
fn dropping_in_the_current_backlog_section_is_a_noop() {
	use zenosyne::timeblocking::{Action, BacklogSection};
	let mut state = timeblocking_state();
	state.screen = Screen::Backlog;
	state.timeblocking.dragging = Some("task:backlog".into());
	let before = state.calendar.event("task:backlog").unwrap().clone();
	let _ = app::update(
		&mut state,
		Message::TimeBlocking(Action::DropBacklogSection(BacklogSection::Someday)),
	);
	assert!(state.timeblocking.dragging.is_none());
	assert!(state.task_operations.busy.is_empty());
	assert_eq!(state.calendar.event("task:backlog"), Some(&before));
}

#[test]
fn a_distraction_is_recorded_from_the_focus_view_at_every_width() -> Result<(), Error> {
	use zenosyne::task_work::DISTRACTION_MINUTES;

	for width in [200.0, 320.0, 480.0, 900.0] {
		let size = Size::new(width, 900.0);
		let mut state = focus_state();
		let mut ui = render(&state, size);
		let edge = ui.find("Distracted")?.bounds();
		assert!(edge.x + edge.width <= width, "button cut off at {width}");
		let _ = ui.click("Distracted")?;
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(
			messages.iter().any(|m| matches!(
				m,
				Message::WorkTracking(zenosyne::focus::Action::OpenDistraction)
			)),
			"{width}"
		);
		let _ = app::update(
			&mut state,
			Message::WorkTracking(zenosyne::focus::Action::OpenDistraction),
		);

		let mut ui = render(&state, size);
		for minutes in DISTRACTION_MINUTES {
			let choice = ui.find(format!("+{minutes}m").as_str())?.bounds();
			assert!(choice.x + choice.width <= width, "+{minutes}m at {width}");
		}
		let _ = ui.click("+5m")?;
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(
			messages.iter().any(|m| matches!(
				m,
				Message::WorkTracking(zenosyne::focus::Action::AddDistraction(5))
			)),
			"{width}"
		);
		let _ = app::update(
			&mut state,
			Message::WorkTracking(zenosyne::focus::Action::AddDistraction(5)),
		);

		let mut ui = render(&state, size);
		assert!(ui.find("+5m").is_err(), "the choice closes at {width}");
		assert!(ui.find("5m").is_ok(), "{width}");
		let block = state.calendar.event("standup").unwrap();
		assert_eq!(
			state
				.config
				.task_work
				.distracted(&zenosyne::timeblocking::block_key(block)),
			(1, 5),
			"{width}"
		);
	}
	Ok(())
}

#[test]
fn a_distraction_habit_is_chosen_from_the_focus_view_at_every_width() -> Result<(), Error> {
	use zenosyne::habits::Habit;
	use zenosyne::timeblocking::DistractionCause;
	for width in [200.0, 320.0, 480.0, 900.0] {
		let size = Size::new(width, 900.0);
		let mut state = focus_state();
		let mut habit = Habit::new("phone", "Check phone");
		habit.distraction = true;
		state.habits.library.habits.push(habit);
		let _ = app::update(
			&mut state,
			Message::WorkTracking(zenosyne::focus::Action::OpenDistraction),
		);

		let mut ui = render(&state, size);
		assert!(ui.find("+5m").is_err(), "how long comes second at {width}");
		for label in ["Check phone", "Something else"] {
			let choice = ui.find(label)?.bounds();
			assert!(choice.x + choice.width <= width, "{label} at {width}");
		}
		let _ = ui.click("Check phone")?;
		let cause = DistractionCause::Habit("phone".into());
		assert!(
			ui.into_messages().any(|m| matches!(
				&m,
				Message::WorkTracking(zenosyne::focus::Action::ChooseDistraction(chosen)) if *chosen == cause
			)),
			"{width}"
		);
		let _ = app::update(
			&mut state,
			Message::WorkTracking(zenosyne::focus::Action::ChooseDistraction(cause)),
		);

		let mut ui = render(&state, size);
		assert!(ui.find("Check phone").is_ok(), "{width}");
		drop(ui);
		let _ = app::update(
			&mut state,
			Message::WorkTracking(zenosyne::focus::Action::AddDistraction(5)),
		);

		// The habit's own dialog comes up over the focus view, ready to save.
		let mut ui = render(&state, size);
		assert!(ui.find("5m").is_ok(), "{width}");
		let block = state.calendar.event("standup").unwrap();
		assert_eq!(
			state
				.config
				.task_work
				.distracted(&zenosyne::timeblocking::block_key(block)),
			(1, 5),
			"{width}"
		);
		let save = ui.find("Save")?.bounds();
		assert!(save.x + save.width <= width, "Save cut off at {width}");
		assert!(state.habits.day_dialog.is_some(), "{width}");
	}
	Ok(())
}

/// The end of a focused block offers to extend it, up to whatever comes next
/// and no further.
#[test]
fn the_block_end_extends_the_block_only_as_far_as_what_follows() -> Result<(), Error> {
	use zenosyne::focus::Action as Focus;
	for width in [200.0, 480.0, 900.0] {
		let mut state = focus_state();
		state
			.calendar
			.events
			.retain(|event| event.is_task() || event.id == "standup");
		let block = state.calendar.event("standup").unwrap().clone();
		let mut gym = block.clone();
		gym.id = "gym".into();
		gym.title = "Gym".into();
		gym.details = Default::default();
		gym.start = block.end + chrono::Duration::minutes(20);
		gym.end = gym.start + chrono::Duration::hours(1);
		state.calendar.add_event(gym);
		let mut ui = render(&state, Size::new(width, 900.0));
		assert!(ui.find("Gym").is_ok(), "what follows shows at {width}");
		let _ = ui.click(
			format!(
				"Ends {}",
				zenosyne::calendar::time_format::clock(
					block.end,
					state.config.appearance.time_format
				)
			)
			.as_str(),
		)?;
		assert!(
			ui.into_messages()
				.any(|m| matches!(m, Message::WorkTracking(Focus::EndMenu(true)))),
			"{width}"
		);
		let _ = app::update(&mut state, Message::WorkTracking(Focus::EndMenu(true)));
		let mut ui = render(&state, Size::new(width, 900.0));
		let _ = ui.click("+30m")?;
		assert!(
			!ui.into_messages()
				.any(|m| matches!(m, Message::WorkTracking(Focus::Extend(_)))),
			"+30m runs into the gym at {width}"
		);
		let mut ui = render(&state, Size::new(width, 900.0));
		let _ = ui.click("+15m")?;
		assert!(
			ui.into_messages()
				.any(|m| matches!(m, Message::WorkTracking(Focus::Extend(15)))),
			"{width}"
		);
		// Refused past the next event even when asked directly.
		let _ = app::update(&mut state, Message::WorkTracking(Focus::Extend(30)));
		assert_eq!(state.calendar.event("standup").unwrap().end, block.end);
		let _ = app::update(&mut state, Message::WorkTracking(Focus::Extend(15)));
		assert_eq!(
			state.calendar.event("standup").unwrap().end,
			block.end + chrono::Duration::minutes(15)
		);
		assert!(!state.work_tracking.end_menu);
	}
	Ok(())
}

#[test]
fn a_distraction_on_the_timeline_can_be_removed() {
	use zenosyne::focus::Action as Focus;
	let mut state = focus_state();
	let _ = app::update(&mut state, Message::WorkTracking(Focus::AddDistraction(10)));
	let index = state.config.task_work.distractions.len() - 1;
	let _ = app::update(
		&mut state,
		Message::WorkTracking(Focus::DistractionMenu(Some(index))),
	);
	let mut ui = render(&state, Size::new(480.0, 900.0));
	assert!(ui.find("Distracted 10m").is_ok());
	let _ = ui.click("Remove").unwrap();
	assert!(
		ui.into_messages()
			.any(|m| matches!(m, Message::WorkTracking(Focus::RemoveDistraction(i)) if i == index))
	);
	let _ = app::update(
		&mut state,
		Message::WorkTracking(Focus::RemoveDistraction(index)),
	);
	assert!(state.config.task_work.distractions.is_empty());
	assert!(state.work_tracking.distraction_menu.is_none());
}

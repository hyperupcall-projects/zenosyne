use super::*;
use crate::app::{Sidebar, update};
use crate::calendar::DraftKind;
use iced_test::Simulator;
use zenosyne_core::quick_menu::{Edit, Place, Slot, Wide};

fn state() -> State {
	let mut state = State::blank();
	state.sidebar = Some(Sidebar {
		width: 400.0,
		side: crate::panel::Side::Left,
	});
	state
}

fn simulator(state: &State, width: f32) -> Simulator<'_, Message> {
	Simulator::with_size(
		iced::Settings::default(),
		Size::new(width, 700.0),
		crate::ui::view(state),
	)
}

fn apply(state: &mut State, messages: Vec<Message>) {
	for message in messages {
		let _ = update(state, message);
	}
}

fn click(state: &mut State, id: &'static str) {
	let mut ui = simulator(state, 400.0);
	ui.click(Id::new(id)).unwrap();
	let messages = ui.into_messages().collect();
	apply(state, messages);
}

/// Presses a side's button, slides through `stops` about its middle and lets go.
fn slide_through(state: &mut State, side: Side, stops: &[(f32, f32)]) {
	let messages = {
		let mut ui = simulator(state, 400.0);
		let button = ui.find(Id::new(id(side))).unwrap().bounds().center();
		ui.point_at(button);
		ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
			mouse::Button::Left,
		))]);
		for (x, y) in stops {
			let position = Point::new(button.x + x, button.y - y);
			ui.point_at(position);
			ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
		}
		ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
			mouse::Button::Left,
		))]);
		ui.into_messages().collect()
	};
	apply(state, messages);
}

/// Slides to the circle that does this.
fn slide(state: &mut State, choice: Choice) {
	let place = state.config.mobile.place(choice).expect("it has a circle");
	let fan = state.config.mobile.fan(place.side);
	let index = fan.choices().position(|other| other == choice).unwrap();
	let spot = menu::spots(place.side, &fan.counts())[index];
	slide_through(state, place.side, &[spot.middle()]);
}

#[test]
fn releasing_a_stationary_hold_dismisses_the_quick_menu() {
	let mut state = state();
	let messages: Vec<_> = {
		let mut ui = simulator(&state, 400.0);
		let button = ui.find(Id::new(id(Side::Left))).unwrap().bounds().center();
		ui.point_at(button);
		ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
			mouse::Button::Left,
		))]);
		std::thread::sleep(HOLD);
		ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
			mouse::Button::Left,
		))]);
		ui.into_messages().collect()
	};
	assert!(matches!(
		messages.as_slice(),
		[
			Message::Navigation(NavigationMessage::QuickMenu(Side::Left, true)),
			Message::Navigation(NavigationMessage::QuickMenu(Side::Left, false)),
		]
	));
	apply(&mut state, messages);
	assert_eq!(state.popup, None);
}

#[test]
fn a_slower_button_waits_for_a_hold_but_not_for_a_click_or_a_slide() {
	use zenosyne_core::quick_menu::{Buttons, Pace};
	let opens = |messages: &[Message]| {
		let open = |message: &&Message| {
			matches!(
				message,
				Message::Navigation(NavigationMessage::QuickMenu(Side::Right, true))
			)
		};
		messages.iter().filter(open).count()
	};
	let slow = || {
		let mut state = state();
		let edit = Edit::Pace(Buttons::Round, Pace::Slow);
		state.config.mobile.edit(edit);
		state
	};
	let hold = Pace::Slow.hold(Buttons::Round);
	// Presses, waits, and then goes on or lets go.
	let press = |state: &State, wait: Duration, release: bool| -> Vec<Message> {
		let mut ui = simulator(state, 400.0);
		let button = ui.find(Id::new(id(Side::Right))).unwrap().bounds();
		ui.point_at(button.center());
		let left = mouse::Button::Left;
		ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(left))]);
		std::thread::sleep(wait);
		let frame = iced::window::Event::RedrawRequested(Instant::now());
		ui.simulate([Event::Window(frame)]);
		if release {
			ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(left))]);
		}
		ui.into_messages().collect()
	};
	let state = slow();
	assert_eq!(opens(&press(&state, Duration::ZERO, false)), 0, "not yet");
	assert_eq!(opens(&press(&state, hold, false)), 1, "once it was held");
	let mut clicked = slow();
	let messages = press(&clicked, Duration::ZERO, true);
	apply(&mut clicked, messages);
	assert_eq!(clicked.popup, Some(Popup::QuickMenu(Side::Right)));
	let mut slid = slow();
	slide(&mut slid, Choice::Open(Page::Life));
	assert_eq!((slid.screen, slid.popup), (Screen::Life, None));
	// The wide buttons have a pace of their own.
	assert_eq!(slid.config.mobile.pace(Buttons::Wide), Pace::Normal);
}

#[test]
fn the_footer_is_in_thirds_with_a_button_where_each_two_meet() {
	for width in [180.0, 220.0, 260.0, 320.0, 400.0, 900.0] {
		let mut state = state();
		state.sidebar.as_mut().unwrap().width = width;
		let mut ui = simulator(&state, width + state.screen_margin_width());
		let mut bounds = |id| ui.find(Id::new(id)).unwrap().bounds();
		let footer = bounds("panel-footer");
		let parts = ["activity-status", "panel-agenda-tasks", "nav-more"].map(&mut bounds);
		let buttons = Side::ALL.map(|side| bounds(id(side)));
		// As big as on the phone, unless the panel is too narrow for it.
		assert_eq!(footer.height, zenosyne_core::footer::HEIGHT + 1.0);
		if width >= 260.0 {
			assert_eq!(buttons.map(|button| button.width), [menu::BUTTON; 2]);
		}
		let [logs, middle, more] = parts;
		assert!((logs.width - more.width).abs() < 1.5, "{logs:?} {more:?}");
		assert!((logs.x - footer.x).abs() < 1.0);
		assert!((more.x + more.width - footer.x - footer.width).abs() < 1.5);
		assert!((middle.center_x() - footer.center_x()).abs() < 1.5);
		assert!(middle.width >= MIDDLE - 1.0, "{width}: {middle:?}");
		for (side, button) in Side::ALL.into_iter().zip(buttons) {
			let third = footer.x + footer.width * side.across();
			assert!(
				(button.center_x() - third).abs() < 1.0,
				"{width}: {button:?}"
			);
			assert!((button.y + button.height - footer.y - footer.height).abs() < 1.5);
		}
		let [left, right] = buttons;
		for (before, after) in [(logs, left), (left, middle), (middle, right), (right, more)] {
			assert!(before.x + before.width <= after.x + 0.5, "{width}");
		}
	}
}

#[test]
fn the_middle_switches_between_tasks_and_the_timeline_as_the_top_left_does() {
	let mut top = state();
	let mut foot = state();
	for _ in 0..3 {
		click(&mut top, "nav-agenda-tasks");
		click(&mut foot, "panel-agenda-tasks");
		assert_eq!(foot.screen, top.screen);
		assert_eq!(foot.standalone_tasks, top.standalone_tasks);
	}
}

#[test]
fn the_wide_buttons_do_what_was_chosen_for_them() {
	let choose = |state: &mut State, slot, wide| {
		state.config.mobile.edit(Edit::ChooseWide(slot, wide));
	};
	let mut state = state();
	choose(
		&mut state,
		Slot::Left,
		Wide::Circle(Choice::Open(Page::Notes)),
	);
	choose(&mut state, Slot::Middle, Wide::Add);
	choose(
		&mut state,
		Slot::Right,
		Wide::Circle(Choice::Open(Page::Food)),
	);
	{
		let mut ui = simulator(&state, 400.0);
		let mut x = |id| ui.find(Id::new(id)).unwrap().bounds().x;
		assert!(x("panel-wide-left") < x("panel-add-task"));
		assert!(x("panel-add-task") < x("panel-wide-right"));
		for gone in ["activity-status", "panel-agenda-tasks"] {
			assert!(ui.find(Id::new(gone)).is_err(), "{gone}");
		}
	}
	let before = state.screen;
	// Only the phone has this page.
	click(&mut state, "panel-wide-right");
	assert_eq!(state.screen, before);
	click(&mut state, "panel-wide-left");
	assert_eq!(state.screen, Screen::Notes);
	assert!(
		state
			.motion
			.pressed(crate::motion::Nav::of(Page::Notes))
			.is_some()
	);

	// The logs are in More instead.
	state.popup = Some(Popup::MoreMenu);
	let messages = {
		let mut ui = simulator(&state, 400.0);
		ui.click("Logs").unwrap();
		ui.into_messages().collect()
	};
	apply(&mut state, messages);
	assert!(state.activity.open);
	assert_eq!(state.popup, None);
}

#[test]
fn a_wide_button_of_any_page_fits_any_panel() {
	let check = |width: f32, slots: &[Slot], wide: Wide| {
		let mut state = state();
		state.sidebar.as_mut().unwrap().width = width;
		for slot in slots {
			state.config.mobile.edit(Edit::ChooseWide(*slot, wide));
		}
		let mut ui = simulator(&state, width + state.screen_margin_width());
		let footer = ui.find(Id::new("panel-footer")).unwrap().bounds();
		for slot in slots {
			let id = match wide {
				Wide::Logs => "activity-status".to_owned(),
				Wide::Toggle => "panel-agenda-tasks".to_owned(),
				Wide::More => "nav-more".to_owned(),
				Wide::Add => "panel-add-task".to_owned(),
				Wide::Circle(_) => format!("panel-wide-{}", slot.slug()),
			};
			let button = ui.find(Id::from(id)).unwrap().bounds();
			assert!(footer.x <= button.x + 0.5, "{wide}");
			assert!(button.x + button.width <= footer.x + footer.width + 0.5);
		}
	};
	for width in [180.0, 260.0, 400.0] {
		for wide in Wide::all() {
			// Those with an id for each slot are looked at together.
			if matches!(wide, Wide::Circle(_)) {
				check(width, &Slot::ALL, wide);
			} else {
				Slot::ALL
					.iter()
					.for_each(|slot| check(width, &[*slot], wide));
			}
		}
	}
}

/// Writes the bar as images to `ZENOSYNE_BAR_PREVIEW`, to look over.
#[test]
fn wide_buttons_preview() {
	let Some(folder) = std::env::var_os("ZENOSYNE_BAR_PREVIEW") else {
		return;
	};
	crate::fonts::install();
	let open = |page| Wide::Circle(Choice::Open(page));
	for (name, wide) in [
		("usual", Wide::USUAL),
		(
			"pages",
			[open(Page::MultiDay), open(Page::Month), open(Page::Food)],
		),
		("moved", [Wide::Toggle, Wide::Logs, open(Page::Life)]),
	] {
		let mut state = state();
		state.config.mobile.wide = wide;
		let theme = crate::theme::Catalog::built_in()
			.resolve("Light")
			.theme
			.clone();
		let mut ui = simulator(&state, 400.0);
		let path = std::path::Path::new(&folder).join(format!("desk-{name}"));
		ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
	}
}

#[test]
fn a_click_opens_one_menu_and_a_second_one_or_escape_closes_it() {
	for (side, names, others) in [
		(
			Side::Left,
			&[
				"Voice", "Picture", "Text", "Upload", "Habits", "Food", "Screen", "Cardio",
				"Strength", "Flow",
			][..],
			"multi-day",
		),
		(
			Side::Right,
			&[
				"Timer",
				"Multi-day",
				"Me",
				"Life",
				"Month",
				"People",
				"Notes",
				"Quick Note",
				"Agenda",
				"Boards",
			],
			"Record voice",
		),
	] {
		let mut state = state();
		assert!(simulator(&state, 400.0).find(names[0]).is_err());
		click(&mut state, id(side));
		assert_eq!(state.popup, Some(Popup::QuickMenu(side)));
		{
			let mut ui = simulator(&state, 400.0);
			for name in names {
				assert!(ui.find(*name).is_ok(), "{name}");
			}
			assert!(ui.find(Id::new(others)).is_err(), "{others}");
		}
		click(&mut state, id(side));
		assert_eq!(state.popup, None);
		click(&mut state, id(side));
		let escape = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
		let message = crate::app::key_message(&state, escape, Default::default()).unwrap();
		apply(&mut state, vec![message]);
		assert_eq!(state.popup, None);
	}
}

#[test]
fn a_slide_or_two_clicks_open_a_page() {
	for (page, screen) in [
		(Page::Habits, Screen::Habits),
		(Page::Strength, Screen::Strength),
		(Page::Flow, Screen::Flow),
		(Page::Life, Screen::Life),
		(Page::Notes, Screen::Notes),
		(Page::People, Screen::People),
		(Page::Me, Screen::Me),
	] {
		let mut sliding = state();
		slide(&mut sliding, Choice::Open(page));
		assert_eq!((sliding.screen, sliding.popup), (screen, None));
		let mut clicking = state();
		let side = clicking
			.config
			.mobile
			.place(Choice::Open(page))
			.unwrap()
			.side;
		click(&mut clicking, id(side));
		click(&mut clicking, page.slug());
		assert_eq!((clicking.screen, clicking.popup), (screen, None));
	}
}

#[test]
fn the_views_go_up_through_the_rungs_of_the_right_menu() {
	let up = [Page::MultiDay, Page::Month, Page::Agenda];
	let views = [
		CalendarView::Day,
		CalendarView::Month,
		CalendarView::Schedule,
	];
	for (page, view) in up.into_iter().zip(views) {
		let mut state = state();
		slide(&mut state, Choice::Open(page));
		assert_eq!((state.view, state.plan_view), (view, view), "{page:?}");
		assert_eq!(state.popup, None);
		assert!(showing(&state, page), "{page:?}");
		for other in up.into_iter().filter(|other| *other != page) {
			assert!(!showing(&state, other), "{other:?}");
		}
	}
}

/// Every place a circle can go to leads there from any page.
#[test]
fn every_page_the_desktop_has_opens() {
	use zenosyne_core::timekeeping::Tab;
	for page in Page::ALL.into_iter().filter(|page| page.on_desktop()) {
		let mut state = state();
		state.screen = Screen::Life;
		if page == Page::Life {
			state.screen = Screen::Notes;
		}
		let open = message(Choice::Open(page)).unwrap();
		apply(&mut state, vec![Message::Navigation(open)]);
		match page {
			Page::Timer | Page::Alarms | Page::Clock => {
				assert_eq!(state.popup, Some(Popup::Clock), "{page:?}");
				let tab = match page {
					Page::Timer => Tab::Timer,
					Page::Alarms => Tab::Alarm,
					_ => Tab::default(),
				};
				assert_eq!(state.timekeeping.tab, tab);
			}
			Page::More => assert_eq!(state.popup, Some(Popup::MoreMenu)),
			Page::AllApps | Page::OtherApps => {
				let drawer = zenosyne_core::app_drawer::Drawer::of(page).unwrap();
				assert_eq!(state.popup, Some(Popup::AppDrawer(drawer)));
			}
			Page::Logs => assert!(state.activity.open),
			Page::Toggle => assert!(state.current_agenda_or_tasks().is_some()),
			_ => assert!(showing(&state, page), "{page:?}"),
		}
	}
}

#[test]
fn the_toggle_goes_back_and_forth_from_a_circle_too() {
	let mut state = state();
	let toggle = Choice::Open(Page::Toggle);
	let place = Place {
		side: Side::Left,
		rung: 0,
		circle: 0,
	};
	state.config.mobile.edit(Edit::Choose(place, toggle));
	let mut seen = Vec::new();
	for _ in 0..3 {
		slide(&mut state, toggle);
		seen.push(state.current_agenda_or_tasks().unwrap().is_task_list());
	}
	assert!(seen[0] != seen[1] && seen[0] == seen[2], "{seen:?}");
}

#[test]
fn timer_opens_the_clock_on_its_timers() {
	let mut state = state();
	slide(&mut state, Choice::Open(Page::Timer));
	assert_eq!(state.popup, Some(Popup::Clock));
	let tab = zenosyne_core::timekeeping::Tab::Timer;
	assert_eq!(state.timekeeping.tab, tab);
}

#[test]
fn pages_only_the_phone_has_do_nothing() {
	for page in [Page::Food, Page::ScreenTime, Page::Fitness] {
		let mut state = state();
		let screen = state.screen;
		slide(&mut state, Choice::Open(page));
		assert_eq!((state.screen, state.popup), (screen, None));
		assert!(state.inbox.draft.is_none());
	}
	let mut state = state();
	click(&mut state, id(Side::Left));
	click(&mut state, "food");
	let open = Some(Popup::QuickMenu(Side::Left));
	assert_eq!(state.popup, open, "it stays to be read");
}

#[test]
fn each_circle_that_adds_opens_the_form_its_way() {
	// Picture and Upload would open a camera and a file picker.
	for (action, kind) in [
		(QuickAction::Manual, None),
		(QuickAction::Text, None),
		// The form is on a task until another kind is chosen.
		(QuickAction::Task, None),
		(QuickAction::Event, Some(DraftKind::Event)),
		(QuickAction::TimeBlock, Some(DraftKind::TimeBlock)),
		(QuickAction::Habit, Some(DraftKind::Habit)),
	] {
		for side in Side::ALL {
			let mut state = state();
			let place = Place {
				side,
				rung: 0,
				circle: 1,
			};
			let edit = Edit::Choose(place, Choice::Add(action));
			state.config.mobile.edit(edit);
			slide(&mut state, Choice::Add(action));
			let draft = state.inbox.draft.as_ref().expect("the form opens");
			assert_eq!((draft.kind, draft.capture), (kind, action.capture()));
			assert_eq!(state.popup, None);
		}
	}
}

#[test]
fn a_slide_back_or_well_past_or_a_click_beside_the_circles_closes_it() {
	for side in Side::ALL {
		for stops in [
			&[(0.0, 112.0), (0.0, 4.0)][..],
			&[(0.0, 112.0), (0.0, 400.0)],
			&[(0.0, 112.0), (0.0, -20.0)],
		] {
			let mut state = state();
			let before = (state.screen, state.view);
			slide_through(&mut state, side, stops);
			assert_eq!((state.screen, state.view), before, "{stops:?}");
			assert_eq!(state.popup, None, "{stops:?}");
			assert!(state.inbox.draft.is_none(), "{stops:?}");
		}
		let mut state = state();
		click(&mut state, id(side));
		let messages = {
			let mut ui = simulator(&state, 400.0);
			ui.point_at(Point::new(30.0, 200.0));
			ui.simulate(iced_test::simulator::click());
			ui.into_messages().collect()
		};
		apply(&mut state, messages);
		assert_eq!(state.popup, None);
	}
}

#[test]
fn a_page_no_circle_opens_is_in_more() {
	let mut state = state();
	state.popup = Some(Popup::MoreMenu);
	assert!(simulator(&state, 400.0).find("Habits").is_err());
	let habits = state.config.mobile.place(Choice::Open(Page::Habits));
	state.config.mobile.edit(Edit::Remove(habits.unwrap()));
	let messages: Vec<_> = {
		let mut ui = simulator(&state, 400.0);
		ui.click("Habits").unwrap();
		ui.into_messages().collect()
	};
	apply(&mut state, messages);
	assert_eq!((state.screen, state.popup), (Screen::Habits, None));
}

#[test]
fn notes_me_and_people_join_more_when_no_circle_opens_them() {
	for (page, screen, label) in [
		(Page::Notes, Screen::Notes, "Notes"),
		(Page::Me, Screen::Me, "Me"),
		(Page::People, Screen::People, "People"),
	] {
		let mut state = state();
		state.popup = Some(Popup::MoreMenu);
		assert!(simulator(&state, 400.0).find(label).is_err(), "{label}");
		let place = state.config.mobile.place(Choice::Open(page)).unwrap();
		state.config.mobile.edit(Edit::Remove(place));
		let messages: Vec<_> = {
			let mut ui = simulator(&state, 400.0);
			ui.click(label).unwrap();
			ui.into_messages().collect()
		};
		apply(&mut state, messages);
		assert_eq!((state.screen, state.popup), (screen, None), "{label}");
	}
}

#[test]
fn a_full_fan_fits_a_narrow_panel() {
	for side in Side::ALL {
		for counts in [[4, 4, 4], [3, 3, 1], [1, 2, 3]] {
			for width in [180.0, 240.0, 320.0, 400.0] {
				let spots = menu::spots(side, &counts);
				let scale = fit(&spots, side, Size::new(width, 700.0), width);
				let center = width * side.across();
				for (x, _) in spots.iter().map(|spot| spot.middle()) {
					let half = menu::CIRCLE / 2.0 * scale;
					let x = center + x * scale;
					assert!(x - half >= 0.0 && x + half <= width, "{width}: {x} {half}");
				}
			}
		}
	}
}

/// Writes the menus as images to `ZENOSYNE_QUICK_PREVIEW`, to look over.
#[test]
fn quick_menu_preview() {
	let Some(folder) = std::env::var_os("ZENOSYNE_QUICK_PREVIEW") else {
		return;
	};
	crate::fonts::install();
	for (name, width, open) in [
		("closed", 400.0, None),
		("closed-narrow", 180.0, None),
		("left", 400.0, Some((Side::Left, "habits"))),
		("right", 400.0, Some((Side::Right, "month"))),
		("right-narrow", 220.0, Some((Side::Right, "agenda"))),
	] {
		for scheme in ["Light", "Dark"] {
			let mut state = state();
			state.sidebar.as_mut().unwrap().width = width;
			state.config.appearance.theme = scheme.into();
			state.popup = open.map(|(side, _)| Popup::QuickMenu(side));
			let theme = crate::theme::Catalog::built_in()
				.resolve(scheme)
				.theme
				.clone();
			let mut ui = simulator(&state, width + state.screen_margin_width());
			if let Some((_, id)) = open {
				let position = ui.find(Id::new(id)).unwrap().bounds().center();
				ui.point_at(position);
				ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
				// Until it has sprung to its size and its picture is still.
				std::thread::sleep(zenosyne_core::motion::ICON);
			}
			let path = std::path::Path::new(&folder).join(format!("desk-{name}-{scheme}"));
			ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
		}
	}
}

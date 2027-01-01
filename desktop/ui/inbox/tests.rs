use super::*;
use crate::app::EventMessage;
use crate::inbox;
use crate::timeblocking as tb;
use iced::Size;

fn state_with_task(notes: &str) -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.events.clear();
	snapshot.calendars.push(calendar::Calendar {
		id: "tasks:inbox".into(),
		name: "Inbox".into(),
		color: calendar::colors::TASK,
		primary: false,
		selected_by_google: true,
		description: String::new(),
		owned: false,
	});
	let mut task = calendar::sample_snapshot().events.remove(0);
	task.id = "task:one".into();
	task.calendar_id = "tasks:inbox".into();
	task.title = "Reply to Sam".into();
	task.all_day = true;
	task.start = calendar::at_clock(tb::UNDATED, 0, 0);
	task.end = task.start + chrono::Duration::days(1);
	task.details = calendar::Details {
		description: notes.into(),
		..Default::default()
	};
	snapshot.events.push(task);
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.screen = crate::app::Screen::Inbox;
	state
}

fn simulator(state: &State, width: f32) -> iced_test::Simulator<'_, Message> {
	simulator_of(state, Size::new(width, 700.0))
}

fn simulator_of(state: &State, size: Size) -> iced_test::Simulator<'_, Message> {
	iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		crate::ui::view(state),
	)
}

#[test]
fn an_untriaged_task_is_listed_at_narrow_and_wide_widths() {
	for width in [320.0, 900.0] {
		let state = state_with_task("");
		let mut ui = simulator(&state, width);
		assert!(ui.find("Reply to Sam").is_ok());
	}
}

#[test]
fn task_list_headings_hide_the_count_and_offer_info() {
	let mut state = state_with_task("");
	for (screen, description) in [
		(
			crate::app::Screen::Overdue,
			"Tasks on any list or the calendar that are past their deadline or planned for an earlier day, and not done. This should be empty! Move tasks that you plan to do in inbox, schedule them for later, or move them to the backlog.",
		),
		(crate::app::Screen::Inbox, "Tasks waiting to be triaged"),
		(
			crate::app::Screen::Today,
			"Tasks for today that still need a time slot",
		),
		(
			crate::app::Screen::Triaged,
			"Tasks ready to be scheduled. Probably don't need this view, triaged tasks should show in projects and be schedule from there.",
		),
		(
			crate::app::Screen::Backlog,
			"Google Tasks parked on this list",
		),
	] {
		state.screen = screen;
		let mut ui = simulator(&state, 500.0);
		let icon = ui
			.find(iced::widget::Id::new("task-list-info"))
			.unwrap()
			.bounds();
		assert!(ui.find(description).is_err(), "{screen:?}");
		// The tab alone names the list: its label appears nowhere below.
		assert!(ui.find("Tasks").is_ok(), "{screen:?}");
		let tabs = ui
			.find(iced::widget::Id::new("plan-tabs"))
			.unwrap()
			.bounds();
		assert!(tabs.contains(icon.center()) || screen == crate::app::Screen::Triaged);
		for label in crate::ui::TASKS_LABELS {
			let below = move |candidate: iced_test::selector::Candidate<'_>| match candidate {
				iced_test::selector::Candidate::Text {
					content, bounds, ..
				} if content == label && bounds.y > tabs.y + tabs.height => Some(bounds),
				_ => None,
			};
			assert!(ui.find(below).is_err(), "{label} is repeated on {screen:?}");
		}
		if screen == crate::app::Screen::Inbox {
			let directory = tempfile::tempdir().unwrap();
			let image = directory.path().join("before");
			assert!(
				ui.snapshot(&iced::Theme::Light)
					.unwrap()
					.matches_image(&image)
					.unwrap()
			);
			let position = icon.center();
			ui.point_at(position);
			ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
				position,
			})]);
			assert!(
				!ui.snapshot(&iced::Theme::Light)
					.unwrap()
					.matches_image(&image)
					.unwrap()
			);
		}
	}
}

#[test]
fn task_list_with_one_task_has_no_count_pill() {
	let state = state_with_task("");
	let size = Size::new(500.0, 700.0);
	let metrics = Metrics::of(size);
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		size,
		view(&state, &metrics),
	);
	assert!(ui.find("Reply to Sam").is_ok());
	assert!(ui.find("1").is_err());
}

#[test]
fn navigation_divider_sits_directly_under_the_bar_above_the_submenus() {
	let mut state = state_with_task("");
	for (screen, standalone, view) in [
		(
			crate::app::Screen::Inbox,
			false,
			crate::app::CalendarView::Day,
		),
		(
			crate::app::Screen::Inbox,
			true,
			crate::app::CalendarView::Day,
		),
		(
			crate::app::Screen::Calendar,
			false,
			crate::app::CalendarView::Day,
		),
		(
			crate::app::Screen::Inbox,
			false,
			crate::app::CalendarView::Week,
		),
	] {
		state.screen = screen;
		state.standalone_tasks = standalone;
		state.view = view;
		for width in [200.0, 500.0] {
			let size = Size::new(width, 700.0);
			let metrics = Metrics::of(size);
			let mut ui = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				size,
				super::super::tabs(&state, &metrics),
			);
			let divider = ui
				.find(iced::widget::Id::new("nav-divider"))
				.unwrap()
				.bounds();
			assert_eq!(divider.height, 1.0);
			assert_eq!(divider.width, width);
			// Directly under the main row, whether or not submenus show.
			assert_eq!(
				divider.y + divider.height,
				super::super::nav_bar_height(&metrics)
			);
			let total = super::super::tabs_height(&state, &metrics);
			match ui.find(iced::widget::Id::new("plan-tabs")) {
				Ok(submenus) => {
					let submenus = submenus.bounds();
					assert!(submenus.y >= divider.y + divider.height);
					assert_eq!(submenus.y + submenus.height, total);
					for label in ["Unfinished", "Inbox", "Today", "Backlog"] {
						let tab = ui.find(label).unwrap().bounds();
						assert!(tab.y > divider.y, "{label} is above the rule");
					}
				}
				Err(_) => assert_eq!(total, divider.y + divider.height),
			}
		}
	}
}

#[test]
fn a_webextension_task_is_visible_in_the_inbox_on_ipc_delivery() {
	use crate::app::{Screen, SystemMessage};

	let mut state = State::blank();
	state.screen = Screen::Inbox;
	let request = serde_json::json!({
		"command": "add-to-inbox",
		"source": "webextension",
		"title": "Read the release notes",
		"notes": "https://example.org/releases",
		"url": "https://example.org/releases",
	});
	let handled = crate::webextension::handle_ipc(&request.to_string());
	let event = handled.event.expect(&handled.reply);
	assert_eq!(event.calendar_id, calendar::scheduled::LOCAL_INBOX);
	let (tx, rx) = std::sync::mpsc::channel();
	tx.send(event).unwrap();
	state.inbox_added_rx = Some(rx);

	let _ = crate::app::update(&mut state, Message::System(SystemMessage::InboxAddedPolled));

	assert!(inbox::tasks(&state)[0].details.sending);
	assert!(
		simulator(&state, 400.0)
			.find("Read the release notes")
			.is_ok()
	);
}

#[test]
fn opening_an_inbox_task_exposes_its_actions_in_the_details_pane() {
	let mut state = state_with_task("");
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("task:one".into())),
	);
	let metrics = Metrics::of(Size::new(320.0, 1800.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(320.0, 1800.0),
		crate::ui::calendar::details_pane(&state, &metrics),
	);
	ui.click("Triage").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::TimeBlocking(tb::Action::Triage(id)) if id == "task:one"
	)));
}

#[test]
fn a_task_title_opens_its_details_beside_the_list() {
	for width in [300.0, 800.0] {
		let state = state_with_task("");
		let mut ui = simulator(&state, width);
		ui.click("Reply to Sam").unwrap();
		assert!(ui.into_messages().any(
			|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "task:one")
		));
	}
}

#[test]
fn overdue_shows_the_day_and_estimate_with_clickable_titles() {
	for width in [320.0, 900.0] {
		let mut state = state_with_task("");
		state.screen = crate::app::Screen::Overdue;
		let yesterday = crate::inbox::today().pred_opt().unwrap();
		let task = &mut state.calendar.events[0];
		task.start = calendar::at_clock(yesterday, 0, 0);
		task.end = task.start + chrono::Duration::days(1);
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 100,
			metadata: tb::Metadata {
				minutes: 90,
				..Default::default()
			},
		});
		let mut ui = simulator(&state, width);
		// The heading, and the task's own day under its title.
		for label in ["Yesterday", "1h 30m"] {
			assert!(ui.find(label).is_ok(), "{label}");
		}
		ui.click("Reply to Sam").unwrap();
		assert!(ui.into_messages().any(|message| matches!(message,
			Message::Event(EventMessage::EventOpened(id)) if id == "task:one")));
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventOpened("task:one".into())),
		);
		assert_eq!(state.calendar.open_event.as_deref(), Some("task:one"));
		assert!(crate::app::shows_details(state.screen));
	}
}

#[test]
fn a_task_that_carries_nothing_says_so_in_one_line() {
	let state = state_with_task("");
	let mut ui = simulator(&state, 320.0);
	assert!(ui.find("No details yet").is_ok());
	// What is missing is not listed one by one.
	assert!(ui.find("No estimate").is_err());
	assert!(ui.find("None").is_err());
}

#[test]
fn an_invitation_waits_in_the_inbox_and_is_answered_from_there() {
	use crate::calendar::meeting::{Attendance, Guest, Response};
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let mut invitation = state
		.calendar
		.events
		.iter()
		.find(|event| !event.is_task())
		.cloned()
		.unwrap();
	invitation.id = "far-ahead".into();
	invitation.title = "Quarterly review".into();
	invitation.details.attendance = Attendance {
		guests: vec![Guest {
			email: "me@example.com".into(),
			..Default::default()
		}],
		own_email: Some("me@example.com".into()),
		..Default::default()
	};
	state.inbox.invitations = vec![invitation];
	state.screen = crate::app::Screen::Inbox;

	let mut ui = simulator(&state, 900.0);
	assert!(ui.find("Invitations").is_ok());
	assert!(ui.find("Quarterly review").is_ok());
	assert!(ui.find("Nothing to triage").is_err());
	ui.click("Yes").unwrap();
	let reply = ui
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::Event(EventMessage::EventReply(id, Response::Accepted))
					if id == "far-ahead"
			)
		})
		.expect("the answer is sent");

	// Answering works though the event isn't in the range on show. It
	// stays in the inbox, locked, until Google takes the answer.
	let _ = crate::app::update(&mut state, reply);
	assert_eq!(state.inbox.invitations.len(), 1);
	assert!(
		state
			.calendar
			.reply_pending(&state.inbox.invitations[0])
			.is_some()
	);
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventReplied("far-ahead".into(), Ok(()))),
	);
	assert!(state.inbox.invitations.is_empty());
}

#[test]
fn today_opens_from_plan_day_and_uses_the_shared_rows() {
	let mut state = state_with_task("");
	let day = crate::clock::now().date_naive();
	state.calendar.events[0].start = calendar::at_clock(day, 0, 0);
	state.calendar.events[0].end = calendar::at_clock(day.succ_opt().unwrap(), 0, 0);
	let mut ui = simulator(&state, 500.0);
	ui.click("Today").unwrap();
	let message = ui
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::Navigation(crate::app::NavigationMessage::PlanTabSelected(
					crate::app::PlanTab::Today
				))
			)
		})
		.unwrap();
	let _ = crate::app::update(&mut state, message);
	assert_eq!(state.screen, crate::app::Screen::Today);
	assert!(state.day_plan_active());
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("Reply to Sam").is_ok());
	ui.click("Reply to Sam").unwrap();
	assert!(ui.into_messages().any(|message| matches!(message,
		Message::Event(EventMessage::EventOpened(id)) if id == "task:one"
	)));
	state.calendar.events[0].completed = true;
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("Reply to Sam").is_err());
	assert!(ui.find("No tasks left to slot in today").is_ok());
}

#[test]
fn each_list_finds_titles_and_descriptions_with_its_own_field() {
	let mut state = state_with_task("Ask about the invoice\n");
	let mut plants = state.calendar.events[0].clone();
	plants.id = "task:two".into();
	plants.title = "Water plants".into();
	plants.details.description = String::new();
	state.calendar.events.push(plants);

	let mut ui = simulator(&state, 500.0);
	let search = ui.find("Find or add a task").unwrap();
	ui.point_at(search.bounds().center());
	ui.simulate(iced_test::simulator::click());
	ui.typewrite("invoice");
	let typed = ui
		.into_messages()
		.filter_map(|message| match message {
			Message::Inbox(Action::Search(List::Inbox, query)) => Some(query),
			_ => None,
		})
		.last();
	assert_eq!(typed.as_deref(), Some("invoice"));

	// The description matches the first task, and nothing matches the other.
	let _ = crate::app::update(
		&mut state,
		msg(Action::Search(List::Inbox, "INVOICE ".into())),
	);
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("Reply to Sam").is_ok());
	assert!(ui.find("Water plants").is_err());
	drop(ui);

	let _ = crate::app::update(&mut state, msg(Action::Search(List::Inbox, "water".into())));
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("Water plants").is_ok());
	assert!(ui.find("Reply to Sam").is_err());
	drop(ui);

	let _ = crate::app::update(&mut state, msg(Action::Search(List::Inbox, "nope".into())));
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("No matching tasks").is_ok());
	assert!(ui.find("Nothing to triage").is_err());
	drop(ui);

	// The Triaged list has a box of its own, which starts empty.
	state.screen = crate::app::Screen::Triaged;
	for task in &mut state.calendar.events {
		task.calendar_id = "tasks:triaged".into();
	}
	assert_eq!(state.inbox.query(List::Triaged), "");
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("Reply to Sam").is_ok());
	assert!(ui.find("Water plants").is_ok());
}

#[test]
fn an_empty_inbox_says_so() {
	let mut state = state_with_task("");
	state.calendar.events.clear();
	let mut ui = simulator(&state, 400.0);
	assert!(ui.find("Nothing to triage").is_ok());
}

#[test]
fn the_triaged_tab_lists_triaged_tasks_without_a_triage_button() {
	let mut state = state_with_task("");
	state.calendar.events[0].calendar_id = "tasks:triaged".into();
	state.screen = crate::app::Screen::Triaged;
	let mut ui = simulator(&state, 500.0);
	assert!(ui.find("Reply to Sam").is_ok());
	assert!(ui.find("Triage").is_err());
}

#[test]
fn new_tasks_stay_in_the_sidebar_with_every_planning_window_open() {
	use crate::app::{CalendarView, Sidebar};
	use iced::widget::Id;

	for (view, screen) in [
		(CalendarView::Day, crate::app::Screen::Calendar),
		(CalendarView::Day, crate::app::Screen::Inbox),
		(CalendarView::Week, crate::app::Screen::Inbox),
		(CalendarView::TwoWeek, crate::app::Screen::Inbox),
		(CalendarView::Month, crate::app::Screen::Inbox),
	] {
		let mut state = state_with_task("");
		state
			.config
			.mobile
			.edit(zenosyne_core::quick_menu::Edit::ChooseWide(
				zenosyne_core::quick_menu::Slot::Right,
				zenosyne_core::quick_menu::Wide::Add,
			));
		state.screen = screen;
		state.sidebar = Some(Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		state.view = view;
		state.main_window = Some(iced::window::Id::unique());
		state.editor_window = Some(iced::window::Id::unique());

		let mut ui = simulator(&state, 400.0);
		ui.click(Id::new("panel-add-task")).unwrap();
		let message = ui
			.into_messages()
			.find(|message| matches!(message, Message::Inbox(Action::NewTask)))
			.expect("manual entry opens a task");
		let _ = crate::app::update(&mut state, message);

		let mut main = simulator(&state, 400.0);
		assert!(main.find(Capture::Manual.label()).is_ok(), "{view:?}");
		assert!(main.find("Cancel").is_ok(), "{view:?}");
		assert!(
			main.find("✕").is_err(),
			"the heading has no close: {view:?}"
		);
		assert!(
			main.find(Id::new("nav-settings")).is_err(),
			"the navigation must be replaced by the form"
		);
		assert!(
			main.find("Reply to Sam").is_err(),
			"the task list must be replaced by the form"
		);
		assert!(
			main.find(Id::new("panel-add-task")).is_err(),
			"the footer must be replaced by the form"
		);
		let mut editor = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(900.0, 700.0),
			crate::ui::editor_window(&state),
		);
		assert!(editor.find(Capture::Manual.label()).is_err(), "{view:?}");
		drop(main);
		drop(editor);

		let _ = crate::app::update(&mut state, Message::Inbox(Action::Cancel));
		let mut main = simulator(&state, 400.0);
		assert!(main.find(Id::new("nav-settings")).is_ok(), "{view:?}");
		assert!(main.find(Id::new("panel-add-task")).is_ok());
	}
}

fn sidebar_state() -> State {
	use crate::app::Sidebar;
	let mut state = state_with_task("");
	state.sidebar = Some(Sidebar {
		width: 400.0,
		side: crate::panel::Side::Left,
	});
	let _ = crate::app::update(&mut state, msg(Action::NewTask));
	state
}

/// Clicks `target` and applies what it sends.
fn click_through(state: &mut State, target: &str) {
	let messages: Vec<_> = {
		let mut ui = simulator(state, 400.0);
		ui.click(target).unwrap();
		ui.into_messages().collect()
	};
	for message in messages {
		let _ = crate::app::update(state, message);
	}
}

#[test]
fn media_opens_inside_the_add_form_and_closes_again() {
	use iced::widget::Id;
	for capture in Capture::MULTIMEDIA {
		let mut state = sidebar_state();
		let _ = crate::app::update(&mut state, msg(Action::Title("Plan launch".into())));
		{
			let mut ui = simulator(&state, 400.0);
			assert!(ui.find(Capture::Manual.label()).is_ok());
			assert!(ui.find(Id::new("media-area")).is_err());
		}
		let _ = crate::app::update(&mut state, msg(Action::NewMultimedia(capture)));
		{
			let mut ui = simulator(&state, 400.0);
			let media = ui.find(Id::new("from-media")).unwrap().bounds();
			let area = ui.find(Id::new("media-area")).unwrap().bounds();
			let tabs = ui.find("Time Block").unwrap().bounds();
			assert!(media.y + media.height <= area.y, "{capture:?}");
			assert!(area.y + area.height <= tabs.y, "{capture:?}");
			// The heading and what was typed stay where they were.
			assert!(ui.find(Capture::Manual.label()).is_ok());
			assert!(ui.find(capture.label()).is_err(), "{capture:?}");
		}
		assert_eq!(state.inbox.draft.as_ref().unwrap().title, "Plan launch");

		click_through(&mut state, "×");
		let draft = state.inbox.draft.as_ref().expect("the form stays");
		assert_eq!(draft.capture, Capture::Manual);
		assert_eq!(draft.title, "Plan launch");
		assert!(!state.inbox.voice.active() && !state.inbox.image.busy);
		assert!(
			simulator(&state, 400.0)
				.find(Id::new("media-area"))
				.is_err()
		);
	}
}

#[test]
fn from_media_lists_the_ways_to_add_above_the_type_tabs() {
	use crate::app::Popup;
	use iced::widget::Id;
	use zenosyne_core::footer::FROM_MEDIA_LABEL;
	for dock in [false, true] {
		let mut state = if dock {
			let mut state = state_with_task("");
			state.task_creation_window = true;
			let _ = crate::app::update(&mut state, msg(Action::NewTask));
			state
		} else {
			sidebar_state()
		};
		let _ = crate::app::update(&mut state, msg(Action::Title("Plan launch".into())));
		{
			let mut ui = simulator(&state, 400.0);
			let media = ui.find(Id::new("from-media")).unwrap().bounds();
			let tabs = ui.find("Task").unwrap().bounds();
			assert!(media.y + media.height <= tabs.y, "above the tabs");
			for capture in Capture::MULTIMEDIA {
				assert!(ui.find(capture.label()).is_err(), "{capture:?}");
			}
		}
		click_through(&mut state, FROM_MEDIA_LABEL);
		assert_eq!(state.popup, Some(Popup::MediaMenu));
		{
			let mut ui = simulator(&state, 400.0);
			let media = ui.find(Id::new("from-media")).unwrap().bounds();
			let menu = ui.find(Id::new("media-menu")).unwrap().bounds();
			let gap = menu.y - (media.y + media.height);
			assert!((gap - 4.0).abs() < 1.0, "{menu:?} {media:?}");
			for capture in Capture::MULTIMEDIA {
				assert!(ui.find(capture.label()).is_ok(), "{capture:?}");
			}
		}

		click_through(&mut state, Capture::Voice.label());
		assert_eq!(state.popup, None);
		let draft = state.inbox.draft.as_ref().unwrap();
		assert_eq!(draft.capture, Capture::Voice);
		assert_eq!(draft.title, "Plan launch", "what was typed is kept");
		let mut ui = simulator(&state, 400.0);
		// It listens at once, in the same form.
		assert!(state.inbox.voice.recording());
		assert!(ui.find("Click to stop").is_ok());
		assert!(ui.find(FROM_MEDIA_LABEL).is_ok());
		assert!(ui.find(Id::new("media-menu")).is_err());
	}
}

#[test]
fn the_media_list_puts_itself_away_without_closing_the_form() {
	use zenosyne_core::footer::FROM_MEDIA_LABEL;
	// Clicking the form beside the list, or the button again, only puts the
	// list away.
	for target in ["Cancel", FROM_MEDIA_LABEL] {
		let mut state = sidebar_state();
		click_through(&mut state, FROM_MEDIA_LABEL);
		click_through(&mut state, target);
		assert_eq!(state.popup, None, "{target}");
		let draft = state.inbox.draft.as_ref().expect("the form stays");
		assert_eq!(draft.capture, Capture::Manual);
	}
	// The form closing takes the list with it.
	let mut state = sidebar_state();
	click_through(&mut state, FROM_MEDIA_LABEL);
	let _ = crate::app::update(&mut state, msg(Action::Cancel));
	assert_eq!(state.popup, None);
}

#[test]
fn a_new_items_kind_chip_opens_its_color() {
	let mut state = sidebar_state();
	let messages: Vec<_> = {
		use iced_test::selector::{Candidate, Target};
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find("Reset to default").is_err());
		// The type button above it says "Task" as well.
		let mut seen = 0;
		ui.click(move |candidate: Candidate<'_>| {
			seen += usize::from(
				matches!(&candidate, Candidate::Text { content, .. } if *content == "Task"),
			);
			(seen == 2).then(|| Target::from(candidate))
		})
		.unwrap();
		ui.into_messages().collect()
	};
	for message in messages {
		let _ = crate::app::update(&mut state, message);
	}
	assert_eq!(state.color_menu.as_deref(), Some(crate::inbox::DRAFT_ID));
	let mut ui = simulator(&state, 400.0);
	assert!(ui.find("Reset to default").is_ok());
}

#[test]
fn the_docks_plus_lists_manual_and_every_multimedia_way_before_a_form() {
	use zenosyne_core::footer;
	let mut state = state_with_task("");
	state.task_creation_window = true;
	state.popup = Some(crate::app::Popup::NewMenu);
	{
		let mut ui = simulator_of(&state, Size::new(440.0, 800.0));
		assert!(ui.find(footer::ADD_LABEL).is_ok());
		assert!(ui.find(footer::MULTIMEDIA_TIP).is_ok());
		for capture in Capture::MULTIMEDIA {
			assert!(ui.find(capture.label()).is_ok(), "{capture:?}");
		}
		assert!(ui.find("Time Block").is_err(), "no form yet");
	}
	for (label, expected) in [
		(footer::ADD_LABEL, Capture::Manual),
		(Capture::Voice.label(), Capture::Voice),
	] {
		let _ = crate::app::update(&mut state, msg(Action::Cancel));
		state.popup = Some(crate::app::Popup::NewMenu);
		let mut ui = simulator_of(&state, Size::new(440.0, 800.0));
		ui.click(label).unwrap();
		let message = ui
			.into_messages()
			.find(|m| {
				matches!(
					m,
					Message::Inbox(Action::NewTask | Action::NewMultimedia(_))
				)
			})
			.expect("choosing a way opens the form");
		let _ = crate::app::update(&mut state, message);
		assert_eq!(state.popup, None);
		assert_eq!(
			state.inbox.draft.as_ref().map(|d| d.capture),
			Some(expected)
		);
	}
}

#[test]
fn the_dock_popover_offers_every_type_in_the_same_form() {
	let mut state = state_with_task("");
	state.task_creation_window = true;
	let _ = crate::app::update(&mut state, msg(Action::NewTask));
	for (label, kind) in [
		("Event", calendar::DraftKind::Event),
		("Time Block", calendar::DraftKind::TimeBlock),
		("Habit", calendar::DraftKind::Habit),
		("Task", calendar::DraftKind::Task),
	] {
		let mut ui = simulator_of(&state, Size::new(440.0, 800.0));
		assert!(ui.find("Sleep").is_err());
		let task = ui.find("Task").unwrap().bounds();
		let tab = ui.find(label).unwrap().bounds();
		assert_eq!(task.y, tab.y, "{label} belongs on the same tab row");
		ui.click(label).unwrap();
		let message = ui
			.into_messages()
			.find(|message| {
				matches!(message,
					Message::Inbox(Action::KindSelected(value)) if *value == kind
				)
			})
			.expect("the dock offers the type selector");
		let _ = crate::app::update(&mut state, message);
	}
	let mut narrow = simulator_of(&state, Size::new(180.0, 800.0));
	let task = narrow.find("Task").unwrap().bounds();
	let habit = narrow.find("Habit").unwrap().bounds();
	assert!(task.y < habit.y, "tabs wrap on a narrow surface");
	for label in ["Task", "Event", "Time Block", "Habit"] {
		let bounds = narrow.find(label).unwrap().bounds();
		assert!(bounds.x + bounds.width <= 180.0 - FORM_SIDE_PAD, "{label}");
	}
}

#[test]
fn task_and_block_creation_use_duration_in_occurrence() {
	let mut state = sidebar_state();
	for (kind, meets) in [
		(calendar::DraftKind::Task, false),
		(calendar::DraftKind::Event, true),
		(calendar::DraftKind::TimeBlock, false),
		(calendar::DraftKind::Habit, false),
	] {
		let _ = crate::app::update(&mut state, msg(Action::KindSelected(kind)));
		let mut ui = simulator_of(&state, Size::new(400.0, 1600.0));
		assert!(ui.find("Organization").is_ok(), "{kind:?}");
		assert_eq!(ui.find("Meeting").is_ok(), meets, "{kind:?}");
		assert!(ui.find("Estimate").is_err(), "{kind:?}");
		if kind == calendar::DraftKind::Task {
			let duration = ui.find("Duration").unwrap().bounds();
			let organization = ui.find("Organization").unwrap().bounds();
			assert!(duration.y < organization.y);
		} else if kind == calendar::DraftKind::TimeBlock {
			assert!(
				ui.find(iced::widget::Id::new("event-duration-track"))
					.is_ok()
			);
		}
	}
}

#[test]
fn view_in_calendar_previews_the_form_and_returns_to_it() {
	use crate::inbox::preview::PreviewAction;
	for kind in [calendar::DraftKind::Task, calendar::DraftKind::Event] {
		let mut state = sidebar_state();
		let _ = crate::app::update(&mut state, msg(Action::Title("Plan launch".into())));
		let _ = crate::app::update(&mut state, msg(Action::KindSelected(kind)));
		// The forms scroll; a tall window keeps the button in reach.
		let mut ui = simulator_of(&state, Size::new(400.0, 1600.0));
		ui.click("View in calendar").unwrap();
		let message = ui
			.into_messages()
			.find(|message| {
				matches!(
					message,
					Message::Inbox(Action::Preview(PreviewAction::Open))
				)
			})
			.expect("the button opens the preview");
		let _ = crate::app::update(&mut state, message);
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find("1 new item").is_ok(), "{kind:?}");
		assert!(ui.find("Plan launch").is_ok(), "{kind:?}");
		assert!(ui.find("Day").is_ok() && ui.find("Week").is_ok());
		assert!(
			ui.find("Add").is_ok(),
			"a single item can be added from the preview"
		);
		assert!(
			ui.find("Event").is_err(),
			"the type selector gives way to the preview"
		);
		ui.click("Back to edit").unwrap();
		let message = ui
			.into_messages()
			.find(|message| {
				matches!(
					message,
					Message::Inbox(Action::Preview(PreviewAction::Close))
				)
			})
			.unwrap();
		let _ = crate::app::update(&mut state, message);
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find("View in calendar").is_ok());
	}
}

#[test]
fn the_preview_lists_several_items_in_the_day_and_week() {
	use crate::inbox::preview::{self, PreviewAction, Proposal, When};
	let mut state = sidebar_state();
	let today = crate::clock::now().date_naive();
	let at = |title: &str, day: chrono::NaiveDate, hour: u32| {
		let start = calendar::at_clock(day, hour, 0);
		Proposal {
			kind: calendar::DraftKind::Event,
			title: title.into(),
			when: Some(When {
				start,
				end: start + chrono::Duration::hours(1),
				all_day: false,
				repeat: None,
			}),
			color: calendar::colors::DEFAULT_EVENT,
		}
	};
	let tomorrow = today + chrono::Duration::days(1);
	let mut undated = at("Buy stamps", today, 0);
	undated.kind = calendar::DraftKind::Task;
	undated.when = None;
	let _ = preview::open(
		&mut state,
		vec![at("Standup", today, 9), at("Gym", tomorrow, 18), undated],
		false,
	);
	for span in [preview::Span::Week, preview::Span::Day] {
		let _ = crate::app::update(&mut state, msg(Action::Preview(PreviewAction::Span(span))));
		for width in [400.0, 900.0] {
			let mut ui = simulator(&state, width);
			assert!(ui.find("3 new items").is_ok());
			for title in ["Standup", "Gym", "Buy stamps"] {
				assert!(ui.find(title).is_ok(), "{title} in the list");
			}
			assert!(
				ui.find("Task · No date yet, so it won't show on the calendar")
					.is_ok()
			);
			// Several items from elsewhere are not saved by the form's Add.
			assert!(ui.find("Add").is_err());
		}
	}
}

#[test]
fn the_sidebar_selector_opens_every_creation_form_without_saving() {
	use crate::app::{CalendarView, Sidebar};
	let heading = Capture::Manual.label();
	for (label, kind) in [
		("Event", calendar::DraftKind::Event),
		("Time Block", calendar::DraftKind::TimeBlock),
		("Habit", calendar::DraftKind::Habit),
	] {
		let mut state = state_with_task("");
		state.sidebar = Some(Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		state.view = CalendarView::Week;
		state.editor_window = Some(iced::window::Id::unique());
		let _ = crate::app::update(&mut state, msg(Action::NewTask));
		let mut ui = simulator(&state, 400.0);
		ui.click(label).unwrap();
		let message = ui
			.into_messages()
			.find(|message| {
				matches!(message,
					Message::Inbox(Action::KindSelected(value)) if *value == kind
				)
			})
			.expect("the type selector switches the draft");
		let _ = crate::app::update(&mut state, message);
		assert!(!state.inbox.draft.as_ref().unwrap().saving);
		let mut ui = simulator(&state, 400.0);
		assert!(ui.find(heading).is_ok(), "{label}");
		assert!(ui.find("Add").is_ok(), "{label}");
		assert!(ui.find("Schedule").is_err());
		let mut editor = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(900.0, 700.0),
			crate::ui::editor_window(&state),
		);
		assert!(
			editor.find(heading).is_err(),
			"{label} stays in the sidebar"
		);
	}
}

#[test]
fn a_task_from_gmail_is_marked_and_a_plain_one_is_not() {
	let link = "https://mail.google.com/mail/u/0/#inbox/FMfcgzQgLjNPlfJCVRfnNkPGkLhWClCW";
	let state = state_with_task(link);
	let source = integrations::source_in(&state.calendar.events[0].details.description);
	assert_eq!(source.unwrap().url, link);
	// Drawing the row with the icon must not disturb the rest of it.
	let mut ui = simulator(&state, 300.0);
	assert!(ui.find("Reply to Sam").is_ok());
}

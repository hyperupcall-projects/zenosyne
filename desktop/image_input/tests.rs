use super::*;
use serde_json::json;

#[test]
fn isolated_tests_do_not_run_live_input_workers() {
	use iced::futures::{StreamExt, executor::block_on};
	use iced_runtime::{Action, task};

	let task = run_live_input::<()>(|| panic!("started a live input worker"));
	let mut stream = task::into_stream(task).unwrap();
	let Some(Action::Output(Err(error))) = block_on(stream.next()) else {
		panic!("expected the test isolation error");
	};
	assert_eq!(error, "Live image and text input is disabled in tests");
}

fn found(title: &str) -> Found {
	serde_json::from_value(json!({"title":title,"date":"2026-11-08","end_date":null,"start_time":"09:30","end_time":"10:45","description":"Bring notes","location":"Room 2"})).unwrap()
}
fn state() -> State {
	let mut s = State::blank();
	let _ = inbox::update(&mut s, inbox::Action::NewTask);
	s.inbox.image.events = vec![
		draft(found("One"), "cal".into(), Origin::Picture).unwrap(),
		draft(found("Two"), "cal".into(), Origin::Picture).unwrap(),
	];
	select(&mut s, 0);
	s
}
#[test]
fn extracts_times_notes_and_multiday_all_day_dates() {
	let d = draft(found("Meeting"), "cal".into(), Origin::Picture).unwrap();
	assert_eq!(d.start_text, "09:30");
	assert_eq!(d.end_text, "10:45");
	assert!(d.description.contains("Room 2"));
	assert!(!d.all_day);
	let mut f = found("Festival");
	f.start_time = None;
	f.end_time = None;
	f.end_date = Some("2026-11-10".into());
	let d = draft(f, "cal".into(), Origin::Picture).unwrap();
	assert!(d.all_day);
	assert_eq!(d.end_date_text, "2026-11-10");
	assert_eq!(d.end.date_naive().to_string(), "2026-11-11");
}
#[test]
fn missing_date_requires_manual_review_and_bad_dates_are_rejected() {
	let mut f = found("Unknown");
	f.date = None;
	assert!(
		draft(f, "cal".into(), Origin::Picture)
			.unwrap()
			.date_text
			.is_empty()
	);
	let mut f = found("Bad");
	f.date = Some("2026-02-30".into());
	assert!(draft(f, "cal".into(), Origin::Picture).is_err());
	let mut f = found("Bad");
	f.end_time = Some("08:00".into());
	assert!(draft(f, "cal".into(), Origin::Picture).is_err());
}
#[test]
fn edits_survive_selection_and_removal() {
	let mut s = state();
	s.calendar.edit_draft.as_mut().unwrap().title = "Edited".into();
	let _ = update(&mut s, Action::Select(1));
	let _ = update(&mut s, Action::Select(0));
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Edited");
	let _ = update(&mut s, Action::Remove(0));
	assert_eq!(s.inbox.image.events.len(), 1);
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Two");
	let _ = update(&mut s, Action::Remove(0));
	assert!(s.inbox.image.events.is_empty());
	// The task the proposals took the place of is back.
	let draft = s.inbox.draft.as_ref().unwrap();
	assert!(draft.kind.is_none() && draft.title.is_empty());
	assert!(inbox::creation::entry(&s).is_none());
}
#[test]
fn saving_one_keeps_other_proposals() {
	let mut s = state();
	s.inbox.draft.as_mut().unwrap().saving = true;
	assert!(saved(&mut s));
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Two");
	assert!(!s.inbox.draft.as_ref().unwrap().saving);
	assert!(!saved(&mut s));
}
#[test]
fn every_capture_uses_date_tiles_and_the_counted_footer_action() {
	use iced::Size;
	use iced_test::{Simulator, core::Settings};

	let size = Size::new(440., 700.);
	let metrics = crate::ui::layout::Metrics::of(size);
	for (capture, origin) in [
		(inbox::Capture::Text, Origin::Text),
		(inbox::Capture::Picture, Origin::Picture),
		(inbox::Capture::Upload, Origin::Picture),
		(inbox::Capture::Voice, Origin::Voice),
	] {
		let mut state = State::blank();
		let _ = inbox::update(&mut state, inbox::Action::NewTask);
		state.inbox.draft.as_mut().unwrap().capture = capture;
		propose(
			&mut state,
			vec![found("First event"), found("Second event")],
			origin,
		)
		.unwrap();
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			crate::ui::inbox::add_something_overlay(&state, &metrics),
		);
		for label in ["Nov", "08", "First event", "Add all (2)", "Add"] {
			assert!(ui.find(label).is_ok(), "{capture:?} is missing {label}");
		}
		assert!(ui.find("2 detected events").is_err());
		let mut list = Simulator::with_size(Settings::default(), size, review(&state));
		assert!(list.find("Add all (2)").is_err());
		drop(list);
		drop(ui);
		let _ = update(&mut state, Action::Remove(0));
		assert!(batch_button(&state, 14.).is_none());
	}
}
#[test]
fn a_batch_keeps_the_current_proposal_until_confirmation_and_stops_on_error() {
	use iced::Size;
	use iced_test::{Simulator, core::Settings};

	let mut s = state();
	let size = Size::new(440., 700.);
	let metrics = crate::ui::layout::Metrics::of(size);
	let mut ui = Simulator::with_size(
		Settings::default(),
		size,
		crate::ui::inbox::add_something_overlay(&s, &metrics),
	);
	ui.click("Add all (2)").unwrap();
	let add_all = ui.into_messages().next().unwrap();
	let _ = crate::app::update(&mut s, add_all);
	assert!(s.inbox.image.adding_all);
	assert!(s.inbox.draft.as_ref().unwrap().saving);
	let _ = update(&mut s, Action::Select(1));
	let _ = update(&mut s, Action::Remove(0));
	assert_eq!(s.inbox.image.selected, Some(0));
	assert_eq!(s.inbox.image.events.len(), 2);

	let saved = s.calendar.edit_draft.as_ref().unwrap();
	let event = calendar::Event::new("confirmed", "cal", "One", saved.start, saved.end);
	let _ = inbox::update(&mut s, inbox::Action::Created(Ok(event)));
	assert_eq!(s.inbox.image.events.len(), 1);
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Two");
	assert!(s.inbox.draft.as_ref().unwrap().saving);

	let error = "Google Calendar: Required (start.timeZone)";
	let refusal = calendar::google::GoogleError::from_status(
		"Google Calendar",
		400,
		"Required (start.timeZone)",
	);
	let _ = inbox::update(&mut s, inbox::Action::Created(Err(refusal.into())));
	assert!(!s.inbox.image.adding_all);
	assert!(!s.inbox.draft.as_ref().unwrap().saving);
	assert_eq!(s.inbox.image.events.len(), 1);
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Two");
	{
		let mut ui = Simulator::with_size(Settings::default(), Size::new(420., 260.), review(&s));
		assert!(ui.find(error).is_ok());
		assert!(ui.find("Show stack trace").is_err());
	}

	let id = s.calendar.edit_draft.as_ref().unwrap().creation_id.clone();
	let _ = inbox::update(&mut s, inbox::Action::Create);
	assert!(s.inbox.draft.as_ref().unwrap().saving);
	assert!(s.inbox.draft.as_ref().unwrap().error.is_none());
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().creation_id, id);
}
fn screenshot() -> Attachment {
	Attachment::new(
		"Screenshot.png".into(),
		include_bytes!("../../webextension/icons/icon-16.png").to_vec(),
	)
	.unwrap()
}
#[test]
fn a_picture_is_taken_at_once_and_shown_where_it_was_asked_for() {
	use iced::{Size, widget::Id};
	use iced_test::{Simulator, core::Settings};
	let size = Size::new(440., 700.);
	let metrics = crate::ui::layout::Metrics::of(size);
	for (capture, waiting, again) in [
		(inbox::Capture::Picture, "Taking picture…", "Retake picture"),
		(
			inbox::Capture::Upload,
			"Choosing a file…",
			"Choose another file…",
		),
	] {
		let mut s = State::blank();
		let _ = inbox::update(&mut s, inbox::Action::NewTask);
		let _ = inbox::update(&mut s, inbox::Action::Title("Buy bread".into()));
		let _ = inbox::update(&mut s, inbox::Action::NewMultimedia(capture));
		assert!(s.inbox.image.busy, "{capture:?} starts by itself");
		let id = s.inbox.image.generation;
		fn form<'a>(
			s: &'a State,
			size: Size,
			metrics: &crate::ui::layout::Metrics,
		) -> Simulator<'a, Message> {
			Simulator::with_size(
				Settings::default(),
				size,
				crate::ui::inbox::add_something_overlay(s, metrics),
			)
		}
		assert!(form(&s, size, &metrics).find(waiting).is_ok());

		let _ = update(&mut s, Action::Fetched(id, Ok(Some(screenshot()))));
		assert!(s.inbox.image.busy, "it is read right away");
		{
			let mut ui = form(&s, size, &metrics);
			let picture = ui.find(Id::new("captured-picture")).unwrap().bounds();
			let area = ui.find(Id::new("media-area")).unwrap().bounds();
			assert!(area.contains(picture.center()));
			assert!(ui.find("Reading picture…").is_ok());
		}
		let _ = update(&mut s, Action::Loaded(id, Ok(Some(vec![found("One")]))));
		let mut ui = form(&s, size, &metrics);
		assert!(ui.find(Id::new("captured-picture")).is_ok());
		assert!(ui.find(again).is_ok());
		assert!(ui.find("Time Block").is_ok(), "the form is still there");
		drop(ui);

		// Removing what was found brings back what was being typed.
		let _ = update(&mut s, Action::Remove(0));
		let draft = s.inbox.draft.as_ref().unwrap();
		assert_eq!((draft.kind, draft.title.as_str()), (None, "Buy bread"));
	}
}
#[test]
fn closing_the_file_picker_or_the_media_leaves_the_plain_form() {
	let mut s = State::blank();
	let upload = || inbox::Action::NewMultimedia(inbox::Capture::Upload);
	let _ = inbox::update(&mut s, upload());
	let id = s.inbox.image.generation;
	let _ = update(&mut s, Action::Fetched(id, Ok(None)));
	assert!(!s.inbox.image.busy);
	let capture = |s: &State| s.inbox.draft.as_ref().unwrap().capture;
	assert_eq!(capture(&s), inbox::Capture::Manual);

	// A picture arriving after it was put away is dropped.
	let _ = inbox::update(&mut s, upload());
	let id = s.inbox.image.generation;
	let _ = inbox::update(&mut s, inbox::Action::CloseMedia);
	assert_eq!(capture(&s), inbox::Capture::Manual);
	let _ = update(&mut s, Action::Fetched(id, Ok(Some(screenshot()))));
	assert!(!s.inbox.image.busy && s.inbox.image.picture.is_none());

	// A camera that cannot be opened says so and can be tried again.
	let _ = inbox::update(
		&mut s,
		inbox::Action::NewMultimedia(inbox::Capture::Picture),
	);
	let id = s.inbox.image.generation;
	let _ = update(&mut s, Action::Fetched(id, Err("No camera".into())));
	assert_eq!(s.inbox.image.error.as_deref(), Some("No camera"));
	assert!(!s.inbox.image.busy);
	assert_eq!(capture(&s), inbox::Capture::Picture);
}
#[test]
fn a_proposal_left_for_another_type_goes_back_to_the_list() {
	let mut s = state();
	let _ = inbox::update(
		&mut s,
		inbox::Action::KindSelected(calendar::DraftKind::Task),
	);
	assert!(s.inbox.image.selected.is_none());
	assert_eq!(s.inbox.image.events.len(), 2);
	assert_eq!(s.inbox.draft.as_ref().unwrap().title, "One");
	assert!(batch_button(&s, 14.).is_none());
	// Taking one off the list leaves the task alone.
	let _ = update(&mut s, Action::Remove(0));
	assert!(s.inbox.draft.as_ref().unwrap().kind.is_none());
	let _ = update(&mut s, Action::Select(0));
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Two");
	assert_eq!(s.inbox.image.selected, Some(0));
}
#[test]
fn stale_results_do_not_repopulate_a_closed_form() {
	let mut s = State::blank();
	let _ = update(&mut s, Action::Loaded(99, Ok(Some(vec![found("Old")]))));
	assert!(s.inbox.image.events.is_empty());
}
#[test]
fn each_capture_offers_its_own_sources() {
	use iced::Size;
	use iced_test::{Simulator, core::Settings};
	let mut s = State::blank();
	let _ = inbox::update(&mut s, inbox::Action::NewTask);
	fn view(s: &State, capture: inbox::Capture) -> Simulator<'_, Message> {
		Simulator::with_size(
			Settings::default(),
			Size::new(420., 300.),
			panel(s, capture),
		)
	}
	let mut ui = view(&s, inbox::Capture::Picture);
	ui.click("Take picture").unwrap();
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::Inbox(inbox::Action::Image(Action::Import(Source::Camera)))
	)));
	let mut ui = view(&s, inbox::Capture::Upload);
	assert!(ui.find("Take picture").is_err());
	assert!(ui.find("Paste screenshot").is_err());
	ui.click("Choose file…").unwrap();
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::Inbox(inbox::Action::Image(Action::Import(Source::File)))
	)));
	let mut ui = view(&s, inbox::Capture::Text);
	assert!(ui.find("Find events").is_ok());
	assert!(ui.find("Take picture").is_err());
	ui.click("Paste screenshot").unwrap();
	ui.click("Choose files…").unwrap();
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(|m| matches!(
		m,
		Message::Inbox(inbox::Action::Image(Action::PasteScreenshot))
	)));
	assert!(
		messages
			.iter()
			.any(|m| matches!(m, Message::Inbox(inbox::Action::Image(Action::AttachFiles))))
	);
}
#[test]
fn clipboard_attachments_are_previewed_and_can_be_removed_before_reading() {
	use iced::Size;
	use iced_test::{Simulator, core::Settings};

	let mut s = State::blank();
	let _ = inbox::update(&mut s, inbox::Action::NewMultimedia(inbox::Capture::Text));
	let id = begin(&mut s, Origin::Clipboard);
	s.inbox.image.loading_attachments = true;
	let schedule = Attachment::new("Schedule.csv".into(), b"Dentist,9am".to_vec()).unwrap();
	let _ = update(
		&mut s,
		Action::AttachmentsLoaded(id, vec![Ok(screenshot()), Ok(schedule)]),
	);
	assert!(!s.inbox.image.busy);
	assert!(s.inbox.image.events.is_empty());
	assert!(s.inbox.image.attachments[0].preview.is_some());
	assert!(s.inbox.image.attachments[1].preview.is_none());
	let mut ui = Simulator::with_size(
		Settings::default(),
		Size::new(440., 440.),
		panel(&s, inbox::Capture::Text),
	);
	assert!(ui.find("Screenshot.png").is_ok());
	assert!(ui.find("Schedule.csv").is_ok());
	ui.click("×").unwrap();
	let remove = ui
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::Inbox(inbox::Action::Image(Action::RemoveAttachment(0)))
			)
		})
		.unwrap();
	let _ = crate::app::update(&mut s, remove);
	assert_eq!(s.inbox.image.attachments.len(), 1);
	assert_eq!(s.inbox.image.attachments[0].file.name, "Schedule.csv");
	let _ = update(&mut s, Action::RemoveAttachment(0));
	let _ = update(&mut s, Action::ImportText);
	assert!(!s.inbox.image.busy);
}

#[test]
fn text_is_read_into_proposals_and_the_box_closes() {
	use std::sync::Arc;
	let mut s = State::blank();
	let _ = inbox::update(&mut s, inbox::Action::NewTask);
	let _ = inbox::update(&mut s, inbox::Action::NewMultimedia(inbox::Capture::Text));
	// Nothing to read yet.
	let _ = update(&mut s, Action::ImportText);
	assert!(!s.inbox.image.busy);
	let pasted = "Dentist Friday 9am\nTalk at the library, date to be confirmed";
	let _ = update(
		&mut s,
		Action::TextEdit(text_editor::Action::Edit(text_editor::Edit::Paste(
			Arc::new(pasted.into()),
		))),
	);
	let _ = update(&mut s, Action::ImportText);
	assert!(s.inbox.image.busy);
	assert_eq!(s.inbox.image.reading, Origin::Text);
	// The form is locked while the text is read.
	let _ = inbox::update(&mut s, inbox::Action::NewMultimedia(inbox::Capture::Voice));
	assert_eq!(
		s.inbox.draft.as_ref().unwrap().capture,
		inbox::Capture::Text
	);
	let id = s.inbox.image.generation;
	let _ = update(&mut s, Action::Loaded(id, Ok(Some(vec![]))));
	assert!(s.inbox.image.error.as_deref().unwrap().contains("text"));
	assert_eq!(s.inbox.image.text.text().trim(), pasted);
	let _ = update(&mut s, Action::ImportText);
	let mut talk = found("Talk");
	talk.date = None;
	let id = s.inbox.image.generation;
	let _ = update(
		&mut s,
		Action::Loaded(id, Ok(Some(vec![found("Dentist"), talk]))),
	);
	assert!(!s.inbox.image.busy && s.inbox.image.error.is_none());
	assert!(s.inbox.image.text.text().trim().is_empty());
	assert_eq!(s.inbox.image.events.len(), 2);
	assert_eq!(s.calendar.edit_draft.as_ref().unwrap().title, "Dentist");
	assert!(
		s.inbox.image.events[1]
			.description
			.contains("Date not found in text")
	);
}
#[test]
fn text_box_offers_find_events_once_there_is_text() {
	use iced::Size;
	use iced_test::{Simulator, core::Settings};
	let mut s = State::blank();
	let _ = inbox::update(&mut s, inbox::Action::NewTask);
	fn text(s: &State) -> Simulator<'_, Message> {
		Simulator::with_size(
			Settings::default(),
			Size::new(420., 300.),
			panel(s, inbox::Capture::Text),
		)
	}
	let mut ui = text(&s);
	ui.click("Find events").unwrap();
	assert!(ui.into_messages().next().is_none());
	s.inbox.image.text = text_editor::Content::with_text("Lunch with Sam tomorrow at noon");
	let mut ui = text(&s);
	ui.click("Find events").unwrap();
	assert!(
		ui.into_messages()
			.any(|m| matches!(m, Message::Inbox(inbox::Action::Image(Action::ImportText))))
	);
}

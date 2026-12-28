use super::*;

fn day(text: &str) -> NaiveDate {
	NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
}

fn event(title: &str, date: NaiveDate, start: u32, end: u32) -> Event {
	Event::new(
		title.to_owned(),
		"work".to_owned(),
		title.to_owned(),
		calendar::at_clock(date, start, 0),
		calendar::at_clock(date, end, 0),
	)
}

fn typed(title: &str, date: &str, start: &str, end: &str) -> NewEvent {
	NewEvent {
		title: title.to_owned(),
		description: String::new(),
		date: date.to_owned(),
		end_date: date.to_owned(),
		start: start.to_owned(),
		end: end.to_owned(),
		all_day: false,
		combined: false,
		color_input: String::new(),
		extras: Extras::default(),
	}
}

fn blue() -> Color {
	calendar::colors::DEFAULT_EVENT
}

#[test]
fn a_task_is_shown_on_its_due_date_at_its_time() {
	let settings = CalendarSettings::default();
	let shown = |due: &str, time: &str, minutes: u32| {
		let mut draft = TaskDraft {
			due: due.to_owned(),
			due_time: time.to_owned(),
			..TaskDraft::default()
		};
		draft.metadata.minutes = minutes;
		task(" Pay rent ", &draft, &settings, blue())
	};
	assert_eq!(shown("", "", 0).unwrap().when, None);
	let whole = shown("2026-11-17", "", 0).unwrap();
	assert_eq!(whole.title, "Pay rent");
	let when = whole.when.unwrap();
	assert!(when.all_day);
	assert_eq!(when.start, calendar::at_clock(day("2026-11-17"), 0, 0));
	let when = shown("2026-11-17", "09:00", 45).unwrap().when.unwrap();
	assert!(!when.all_day);
	assert_eq!((when.end - when.start).num_minutes(), 45);
	assert!(shown("2026-11-17", "late", 0).is_err());
}

#[test]
fn an_item_without_a_title_is_shown_and_one_that_ends_too_early_is_not() {
	let shown = |new: &NewEvent| item(Kind::Block, new, None, blue());
	let untitled = shown(&typed("", "2026-11-17", "09:00", "10:00")).unwrap();
	assert_eq!(untitled.shown_title(), "(New time block)");
	assert!(untitled.when.is_some());
	let early = NewEvent {
		end_date: "2026-11-16".to_owned(),
		..typed("Read", "2026-11-17", "09:00", "10:00")
	};
	assert!(shown(&early).is_err());
	// What was found in a picture may have no date yet.
	assert_eq!(shown(&typed("Party", "", "", "")).unwrap().when, None);
}

fn snapshot(events: Vec<Event>, date: NaiveDate) -> Snapshot {
	Snapshot {
		revision: 0,
		calendars: Vec::new(),
		events,
		day: date,
		fetched_at: zenosyne_core::clock::now(),
		notice: None,
	}
}

#[test]
fn new_items_stand_left_of_what_is_already_there() {
	let date = day("2026-11-17");
	let settings = CalendarSettings::default();
	let format = TimeFormat::TwentyFourHour;
	let new = item(
		Kind::Event,
		&typed("Dentist", "2026-11-17", "09:30", "10:30"),
		None,
		blue(),
	);
	let preview = Preview::new(vec![new.unwrap()], true, &settings);
	let there = snapshot(vec![event("Standup", date, 9, 11)], date);
	let column =
		|date, search: &Search| DayColumn::new(date, &there, &preview, &settings, search, format);
	let shown = column(date, &Search::default());
	assert_eq!(shown.new_count(), 1);
	let [dentist, standup] = &shown.blocks[..] else {
		panic!("{:?}", shown.blocks)
	};
	assert_eq!((dentist.proposal, standup.proposal), (Some(0), None));
	assert_eq!((dentist.slot.column, standup.slot.column), (0, 1));
	assert_eq!(standup.title, "Standup");
	assert_eq!(dentist.end_min - dentist.start_min, 60);
	assert!(
		column(day("2026-11-19"), &Search::default())
			.blocks
			.is_empty()
	);

	// Details hidden on the calendar are hidden here too.
	let private = Search {
		details_by_visibility: true,
		..Search::default()
	};
	let hidden = &column(date, &private).blocks[1];
	assert_eq!(hidden.title, calendar::search::PRIVATE_TITLE);
	assert_eq!(hidden.when, "");
}

/// The preview over an empty page, with a week of things already there.
#[component]
fn Shown(items: Vec<Proposal>, span: Span, busy: bool) -> Element {
	let settings = CalendarSettings::default();
	let preview = use_signal(|| {
		let mut preview = Preview::new(items.clone(), true, &settings);
		preview.span = span;
		Some(preview)
	});
	let date = day("2026-11-17");
	let mut events = vec![
		event("Standup", date, 9, 10),
		event("Design review", date, 10, 12),
		event("Lunch with Sam", date, 13, 14),
	];
	for ahead in 1..7 {
		events.push(event(
			"Standup",
			date + chrono::Duration::days(ahead),
			9,
			10,
		));
	}
	let mut holiday = event("Office closed", date, 0, 1);
	holiday.all_day = true;
	holiday.end = calendar::at_clock(day("2026-11-18"), 0, 0);
	events.push(holiday);
	let label = if items.len() > 1 {
		"Add all (3)"
	} else {
		"Add"
	};
	rsx! {
		div { class: "modal-backdrop editor-backdrop create-backdrop",
			if preview.read().is_some() {
				CalendarPreview {
					preview, settings, calendars: vec![], events, day: date,
					search: Search::default(), appearance: AppearanceSettings::default(),
					add_label: label, busy, on_add: |_| {},
				}
			} else {
				p { "The form" }
			}
		}
	}
}

fn several() -> Vec<Proposal> {
	let timed = |title, date, start, end| {
		item(Kind::Event, &typed(title, date, start, end), None, blue()).unwrap()
	};
	let mut trip = typed("Trip to Rome", "2026-11-20", "", "");
	trip.all_day = true;
	vec![
		timed("Dentist", "2026-11-17", "09:30", "10:30"),
		timed("Gym", "2026-11-19", "11:00", "12:30"),
		item(Kind::Event, &trip, None, calendar::colors::TASK).unwrap(),
	]
}

fn render(items: Vec<Proposal>, span: Span, busy: bool) -> String {
	let mut dom = VirtualDom::new_with_props(Shown, ShownProps { items, span, busy });
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

#[test]
fn the_preview_lists_the_new_items_and_marks_them_on_the_calendar() {
	let one = vec![several().remove(0)];
	let html = render(one, Span::Day, false);
	for shown in [
		"1 new item",
		"Tuesday, November 17",
		"Event · Tue, Nov 17 · 09:30",
		"aria-label=\"1: Dentist, ",
		"Office closed",
		"Design review",
		"‹ Back to edit",
		">Add<",
		calendar_preview::KEY,
	] {
		assert!(html.contains(shown), "{shown} missing: {html}");
	}
	assert_eq!(html.matches("preview-column").count(), 1);
	assert_eq!(html.matches("preview-block preview-old").count(), 3);
	assert_eq!(
		html.matches("<button").count(),
		html.matches("type=\"button\"").count()
	);

	let html = render(several(), Span::Week, false);
	assert!(html.contains("3 new items") && html.contains(">Add all (3)<"));
	assert!(html.contains("aria-label=\"Show Thursday, November 19, 1 new item\""));
	assert!(html.contains("aria-label=\"3: Trip to Rome\""));
	assert_eq!(html.matches("preview-block preview-new").count(), 2);

	if let Ok(directory) = std::env::var("ZENOSYNE_CREATE_PREVIEW") {
		for (name, items, span) in [
			("day", vec![several().remove(0)], Span::Day),
			("week", several(), Span::Week),
		] {
			crate::create::media_tests::write_preview(
				&directory,
				name,
				&render(items, span, false),
			);
		}
	}
}

#[test]
fn back_returns_from_the_preview_to_the_form() {
	// The days in view are read from the local database by a worker.
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap();
	let _guard = runtime.enter();
	for busy in [false, true] {
		let steps = crate::back::Steps::default();
		let mut dom = VirtualDom::new_with_props(
			Shown,
			ShownProps {
				items: several(),
				span: Span::Day,
				busy,
			},
		);
		dom.provide_root_context(steps.clone());
		dom.rebuild_in_place();
		dom.render_immediate_to_vec();
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.contains("The form"), !busy);
		// While something is saving there is nothing to go back to.
		assert_eq!(html.contains("calendar-preview"), busy);
	}
}

use super::*;
use zenosyne_core::ai_input::image::Found;
fn found() -> Found {
	Found {
		title: "Talk".into(),
		date: None,
		end_date: None,
		start_time: None,
		end_time: None,
		description: None,
		location: Some("Library".into()),
	}
}
#[test]
fn pictures_require_missing_dates_and_default_to_all_day_or_one_hour() {
	let draft = found_draft(found(), "picture").unwrap();
	assert!(draft.date.is_empty() && draft.all_day);
	assert!(draft.description.contains("Library"));
	assert!(draft.description.contains("Date not found in picture"));
	let from_text = found_draft(found(), "text").unwrap();
	assert!(from_text.description.contains("Date not found in text"));
	assert!(draft.range().is_err());
	let mut event = found();
	event.date = Some("2026-11-17".into());
	event.start_time = Some("23:30".into());
	let draft = found_draft(event, "picture").unwrap();
	assert_eq!(draft.end_date, "2026-11-18");
	assert_eq!(draft.end, "00:30");
	let (start, end) = draft.range().unwrap();
	assert_eq!(end - start, chrono::Duration::hours(1));
	let mut invalid = found();
	invalid.date = Some("2026-02-30".into());
	assert!(found_draft(invalid, "picture").is_err());
	let mut backwards = found();
	backwards.date = Some("2026-11-17".into());
	backwards.start_time = Some("10:00".into());
	backwards.end_time = Some("09:00".into());
	assert!(found_draft(backwards, "picture").is_err());
}
#[test]
fn switching_and_removing_proposals_preserves_edits() {
	fn app() -> Element {
		let title = use_signal(String::new);
		let description = use_signal(String::new);
		let date = use_signal(String::new);
		let end_date = use_signal(String::new);
		let start = use_signal(String::new);
		let end = use_signal(String::new);
		let all_day = use_signal(|| false);
		let combined = use_signal(|| false);
		let color_input = use_signal(String::new);
		let extras = use_signal(Extras::default);
		let form = EventForm {
			title,
			description,
			date,
			end_date,
			start,
			end,
			all_day,
			combined,
			color_input,
			extras,
		};
		let proposals = use_signal(|| {
			vec![
				found_draft(found(), "picture").unwrap(),
				found_draft(
					Found {
						title: "Concert".into(),
						..found()
					},
					"picture",
				)
				.unwrap(),
			]
		});
		let selected = use_signal(|| None);
		use_hook(move || {
			let mut review = Review {
				proposals,
				selected,
				form,
			};
			review.select(0);
			review.form.title.set("Edited talk".into());
			review.select(1);
			review.form.description.set("Keep my notes".into());
			review.select(0);
			assert_eq!((form.title)(), "Edited talk");
			review.remove(0);
			assert_eq!((form.title)(), "Concert");
			assert_eq!((form.description)(), "Keep my notes");
			review.remove(0);
			assert!((form.title)().is_empty());
		});
		rsx! {div {}}
	}
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
}
#[test]
fn a_time_chosen_on_the_grid_fills_in_the_sheet() {
	fn app() -> Element {
		let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
		let range = TimeRange {
			start: day.and_hms_opt(23, 30, 0).unwrap(),
			end: day.succ_opt().unwrap().and_hms_opt(0, 45, 0).unwrap(),
		};
		rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day,range,on_created:|_|{},on_close:|_|{}}}
	}
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	for field in [
		"value=\"2026-11-17\"",
		"value=\"2026-11-18\"",
		"value=\"23:30\"",
		"value=\"00:45\"",
		">Task<",
		">Time block<",
		">Habit<",
	] {
		assert!(html.contains(field), "{field} missing");
	}
	// The kinds of the desktop's Inbox, in its order; sleep is recorded
	// from the calendar.
	let tabs: Vec<usize> = [">Task<", ">Event<", ">Time block<", ">Habit<"]
		.iter()
		.map(|tab| html.find(tab).unwrap())
		.collect();
	assert!(tabs.is_sorted(), "tabs out of order");
	assert!(!html.contains(">Sleep<"), "Sleep is offered");
	assert!(html.contains("aria-label=\"Calendar: "), "opens on Event");
	let task = task_in_range(TimeRange {
		start: NaiveDate::from_ymd_opt(2026, 11, 17)
			.unwrap()
			.and_hms_opt(9, 15, 0)
			.unwrap(),
		end: NaiveDate::from_ymd_opt(2026, 11, 17)
			.unwrap()
			.and_hms_opt(10, 0, 0)
			.unwrap(),
	});
	assert_eq!(task.due, "2026-11-17");
	assert_eq!(task.due_time, "09:15");
	assert_eq!(task.metadata.minutes, 45);
}
#[test]
fn the_sheet_opens_on_manual_entry_with_the_title_beside_its_color_chip() {
	fn app() -> Element {
		rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day:NaiveDate::from_ymd_opt(2026,11,17).unwrap(),on_created:|_|{},on_close:|_|{}}}
	}
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	let chooser = html
		.find(&format!(
			"capture-label\">{}<",
			zenosyne_core::footer::ADD_LABEL
		))
		.unwrap();
	let tabs = html.find("create-tabs").unwrap();
	let title = html.find("aria-label=\"Title\"").unwrap();
	let chip = html.find("aria-label=\"Change color for Task\"").unwrap();
	assert!(chooser < tabs && tabs < title && title < chip);
	// It fills the screen, and Cancel left of Add closes it in place of a
	// close in the heading.
	assert!(html.contains("create-sheet"));
	assert!(
		!html.contains("modal-close") && !html.contains(">×<"),
		"{html}"
	);
	let cancel = html.find(">Cancel<").unwrap();
	let view = html.find(">View in calendar<").unwrap();
	assert!(chip < view && view < cancel);
	assert!(html[cancel..].contains(">Add<"));
	if let Ok(directory) = std::env::var("ZENOSYNE_CREATE_PREVIEW") {
		write_preview(&directory, "form", &html);
	}
	// The ways to add from media wait behind a button above the tabs.
	let media = html.find(zenosyne_core::footer::FROM_MEDIA_LABEL).unwrap();
	assert!(chooser < media && media < tabs);
	for capture in Capture::MULTIMEDIA {
		assert!(!html.contains(capture.label()), "{capture:?} shown");
	}
	// The capture buttons and color controls are put away.
	for gone in ["Start recording", "Find events", "Custom color"] {
		assert!(!html.contains(gone), "{gone} shown");
	}
}
/// Writes `html` to look at in a browser, in light and in dark.
pub(super) fn write_preview(directory: &str, name: &str, html: &str) {
	for scheme in ["light", "dark"] {
		let page = format!(
			"<!doctype html><html data-theme=\"{scheme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><div class=\"app\">{html}</div></html>",
			crate::style::preview_css()
		);
		std::fs::write(format!("{directory}/{name}-{scheme}.html"), page).unwrap();
	}
}

#[test]
fn a_new_task_starts_at_p3_until_another_priority_is_named() {
	let today = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
	let start = today.and_hms_opt(9, 0, 0).unwrap();
	let range = TimeRange {
		start,
		end: start + chrono::Duration::hours(1),
	};
	for draft in [TaskDraft::default(), task_in_range(range)] {
		let priority = |title: &str| {
			let (_, task) = draft.merge(title, today, &ProjectsSettings::default());
			task.metadata.priority
		};
		assert_eq!(priority("Water plants"), Some(tb::Priority::P3));
		assert_eq!(priority("Water plants p1"), Some(tb::Priority::P1));
	}
}

#[test]
fn a_new_task_offers_the_task_editors_controls() {
	fn app() -> Element {
		let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
		let range = TimeRange {
			start: day.and_hms_opt(9, 0, 0).unwrap(),
			end: day.and_hms_opt(9, 45, 0).unwrap(),
		};
		rsx! {
			CreateSheet {
				settings: CalendarSettings::default(),
				projects: ProjectsSettings::default(),
				calendars: vec![],
				default_calendar: None,
				day,
				range,
				on_created: |_| {},
				on_close: |_| {},
			}
		}
	}
	// A grid time opens on Event; a task without one opens on Task.
	fn task_app() -> Element {
		rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day:NaiveDate::from_ymd_opt(2026,11,17).unwrap(),on_created:|_|{},on_close:|_|{}}}
	}
	let mut dom = VirtualDom::new(task_app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	let occurrence = html.find("aria-label=\"Occurrence\"").unwrap();
	let details = html.find("aria-label=\"Details\"").unwrap();
	let organization = html.find("aria-label=\"Organization\"").unwrap();
	assert!(html[occurrence..details].contains(">Repeat</span>"));
	assert!(html[occurrence..details].contains("aria-label=\"Length\""));
	assert!(html[details..organization].contains(">Add location</button>"));
	for shown in [
		"aria-label=\"Occurrence\"",
		"aria-label=\"Details\"",
		"aria-label=\"Organization\"",
		"aria-label=\"Due date\"",
		"aria-label=\"Deadline\"",
		"Add project",
		"Add label",
		">P1<",
		"goes to the Inbox",
	] {
		assert!(html.contains(shown), "{shown} missing");
	}
	for gone in [
		"Task details",
		"Estimate (minutes)",
		"YYYY-MM-DD",
		"Clear due date",
		"Deadline time",
	] {
		assert!(!html.contains(gone), "{gone} shown");
	}
	// Every button in the sheet but Add leaves the form unsubmitted.
	let submits = html.matches("type=\"submit\"").count();
	assert_eq!(submits, 1);
	assert_eq!(
		html.matches("<button").count(),
		html.matches("type=\"button\"").count() + submits
	);

	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	assert!(
		html.contains("type=\"range\"") && html.contains("aria-label=\"Duration\""),
		"event duration slider"
	);
	assert!(html.contains("45 min"), "{html}");
}

#[test]
fn a_new_task_saves_its_location_and_repeat_together() {
	use calendar::operations;
	use recurrence::{Action, RepeatMode};

	let day = NaiveDate::from_ymd_opt(2031, 6, 12).unwrap();
	let settings = CalendarSettings::default();
	for (time, title) in [
		("", "Return library books"),
		("14:30", "Meet at the library"),
	] {
		let mut draft = TaskDraft::default();
		draft.change_repeat(Action::Repeat(RepeatMode::Weekly), day);
		assert_eq!(draft.due, day.to_string());
		draft.change_repeat(Action::Repeat(RepeatMode::Daily), day);
		draft.change_repeat(Action::Count("3".into()), day);
		draft.due_time = time.into();
		draft.deadline = "2031-06-13".into();
		draft.metadata.location = Some(42);
		let (_, draft) = draft.merge(title, day, &ProjectsSettings::default());
		let task = draft.save(title, "Bring the book bag", &settings).unwrap();
		let saved = operations::cached_event(&task.calendar_id, &task.id)
			.unwrap()
			.unwrap();
		assert_eq!(saved.start.date_naive(), day);
		assert_eq!(saved.all_day, time.is_empty());
		if !time.is_empty() {
			assert_eq!(calendar::clock_label(saved.start), time);
		}
		assert_eq!(tb::metadata(&saved).location, Some(42));
		assert!(tb::metadata(&saved).deadline.unwrap().each.is_some());
		assert_eq!(
			saved.details.recurrence,
			["RRULE:FREQ=DAILY;INTERVAL=1;COUNT=3"]
		);
	}

	let mut draft = TaskDraft::default();
	draft.change_repeat(Action::Repeat(RepeatMode::Weekly), day);
	draft.change_repeat(Action::Repeat(RepeatMode::Never), day);
	assert!(draft.repeat.is_none());
	draft.change_repeat(Action::Repeat(RepeatMode::Weekly), day);
	draft.set_due(String::new());
	assert!(draft.repeat.is_none());
}

/// The add sheet open on `kind`, with calendars and habits to pick from.
#[component]
fn ItemSheet(kind: Kind) -> Element {
	let habits = use_signal(|| zenosyne_core::habits::Library {
		habits: vec![Habit::new("read", "Read a book")],
		..Default::default()
	});
	use_context_provider(|| crate::habits::EventNames(habits));
	let calendar = |name: &str, color| Calendar {
		id: name.to_lowercase(),
		name: name.to_owned(),
		color,
		primary: name == "Personal",
		selected_by_google: true,
		description: String::new(),
		owned: true,
	};
	rsx! {
		CreateSheet {
			settings: CalendarSettings::default(),
			projects: ProjectsSettings::default(),
			calendars: vec![
				calendar("Personal", calendar::colors::DEFAULT_EVENT),
				calendar("Work", calendar::colors::TASK),
			],
			default_calendar: None,
			day: NaiveDate::from_ymd_opt(2026, 11, 17).unwrap(),
			initial_kind: kind,
			on_created: |_| {},
			on_close: |_| {},
		}
	}
}

#[test]
fn the_button_beside_the_start_sets_it_to_the_current_time() {
	use dioxus::core::{AttributeValue, Mutation};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, rc::Rc};
	use zenosyne_core::{calendar::at_clock, clock};

	let at = |hour, minute| {
		let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
		clock::freeze(at_clock(day, hour, minute).to_utc())
	};
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	let _morning = at(9, 0);
	let mut dom = VirtualDom::new_with_props(ItemSheet, ItemSheetProps { kind: Kind::Event });
	let edits = dom.rebuild_to_vec();
	let now = edits.edits.iter().find_map(|edit| match edit {
		Mutation::SetAttribute {
			name: "aria-label",
			value: AttributeValue::Text(label),
			id,
			..
		} if label == calendar::span::SET_NOW => Some(*id),
		_ => None,
	});
	let press = |dom: &mut VirtualDom| {
		let data = Rc::new(PlatformEventData::new(Box::new(
			SerializedMouseData::default(),
		))) as Rc<dyn Any>;
		dom.runtime()
			.handle_event("click", dioxus::core::Event::new(data, true), now.unwrap());
		dom.render_immediate(&mut dioxus::core::NoOpMutations);
		let html = dioxus_ssr::render(dom);
		["Start time", "End time"].map(|label| {
			let input = html
				.split(&format!("aria-label=\"{label}\""))
				.nth(1)
				.unwrap();
			let value = input.split("value=\"").nth(1).unwrap();
			value.split('"').next().unwrap().to_owned()
		})
	};
	// The start goes past the end, which follows it an hour later.
	let _evening = at(20, 45);
	assert_eq!(press(&mut dom), ["20:45", "21:45"]);
	// While it still ends later, the end stays.
	let _later = at(21, 5);
	assert_eq!(press(&mut dom), ["21:05", "21:45"]);
}

#[test]
fn every_kind_of_event_offers_the_sections_of_its_editor() {
	for kind in [Kind::Event, Kind::Block, Kind::Habit] {
		let mut dom = VirtualDom::new_with_props(ItemSheet, ItemSheetProps { kind });
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let section = |title: &str| {
			html.split(&format!("aria-label=\"{title}\""))
				.nth(1)
				.and_then(|rest| rest.split("</section>").next())
				.unwrap_or_default()
		};
		assert!(section("Occurrence").contains(">Repeat</span>"), "{kind:?}");
		let organization = section("Organization");
		assert!(organization.contains("Add project"), "{kind:?}");
		assert_eq!(organization.contains("Add label"), kind != Kind::Habit);
		// Only an event can have guests.
		for shown in ["Organizer", "Video call", "Add guests", "Guest permissions"] {
			assert_eq!(section("Meeting").contains(shown), kind == Kind::Event);
		}
		for shown in ["Availability", "Visibility", "Add notification"] {
			assert!(section("Other").contains(shown), "{kind:?} {shown}");
		}
		for habit in ["aria-label=\"Habit\"", "Match the title", "Read a book"] {
			assert_eq!(organization.contains(habit), kind == Kind::Habit, "{habit}");
		}
		let order: Vec<_> = ["Occurrence", "Details", "Organization", "Meeting", "Other"]
			.iter()
			.filter_map(|title| html.find(&format!("aria-label=\"{title}\"")))
			.collect();
		assert_eq!(order.len(), if kind == Kind::Event { 5 } else { 4 });
		assert!(order.is_sorted(), "{kind:?}");
		// An event or block starts off happening once; a habit always
		// repeats.
		let occurrence = section("Occurrence");
		let (_, repeat) = occurrence.split_once("class=\"repeat\"").unwrap();
		let on = repeat.contains("aria-checked=\"true\"");
		assert_eq!(on, kind == Kind::Habit);
		// Every button but Add leaves the form unsubmitted.
		let submits = html.matches("type=\"submit\"").count();
		assert_eq!(submits, 1);
		assert_eq!(
			html.matches("<button").count(),
			html.matches("type=\"button\"").count() + submits
		);
		if let Ok(directory) = std::env::var("ZENOSYNE_CREATE_PREVIEW") {
			write_preview(&directory, &format!("{kind:?}").to_lowercase(), &html);
		}
	}
}

#[test]
fn repeat_and_the_habit_picked_change_the_add_sheet() {
	use dioxus::core::{Mutation, Mutations};
	use dioxus::html::{
		PlatformEventData, SerializedFormData, SerializedHtmlEventConverter, SerializedMouseData,
		set_event_converter,
	};
	use std::{any::Any, rc::Rc};

	fn dispatch(dom: &mut VirtualDom, edits: &Mutations, name: &str, data: fn() -> Box<dyn Any>) {
		let ids: Vec<_> = edits
			.edits
			.iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name: found, id } if found == name => Some(*id),
				_ => None,
			})
			.collect();
		// The controls are not told apart here, so each is tried until one
		// has the effect looked for.
		for id in ids {
			let data = Rc::new(PlatformEventData::new(data())) as Rc<dyn Any>;
			dom.runtime()
				.handle_event(name, dioxus::core::Event::new(data, false), id);
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
			let html = dioxus_ssr::render(dom);
			if html.contains("Repeat interval") && name == "click"
				|| html.contains("value=\"Read a book\"")
			{
				return;
			}
		}
		panic!("no {name} listener had an effect");
	}

	// View in calendar, which is among them, reads the days with a worker.
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap();
	let _guard = runtime.enter();
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	let mut dom = VirtualDom::new_with_props(ItemSheet, ItemSheetProps { kind: Kind::Block });
	let edits = dom.rebuild_to_vec();
	assert!(!dioxus_ssr::render(&dom).contains("Repeat interval"));
	dispatch(&mut dom, &edits, "click", || {
		Box::<SerializedMouseData>::default()
	});

	// Picking a habit names the event after it.
	let mut dom = VirtualDom::new_with_props(ItemSheet, ItemSheetProps { kind: Kind::Habit });
	let edits = dom.rebuild_to_vec();
	dispatch(&mut dom, &edits, "change", || {
		Box::new(SerializedFormData::new("read".into(), Vec::new()))
	});
}

#[test]
fn a_new_time_block_and_habit_save_their_repeat_and_organization() {
	use calendar::operations::cached_event;
	use recurrence::{Action, RepeatMode};

	let day = NaiveDate::from_ymd_opt(2031, 6, 12).unwrap();
	let settings = CalendarSettings {
		app_calendar: Some("blocks".into()),
		..Default::default()
	};
	let mut new = NewEvent {
		title: " Deep work ".into(),
		description: "Phone away".into(),
		date: day.to_string(),
		end_date: day.to_string(),
		start: "09:00".into(),
		end: "10:30".into(),
		all_day: false,
		combined: false,
		color_input: String::new(),
		extras: Extras::default(),
	};
	let mut rule = Rule::never(day);
	rule.apply_action(Action::Repeat(RepeatMode::Daily), day);
	rule.apply_action(Action::Count("3".into()), day);
	let mut extras = Extras {
		projects: vec![4, 7],
		habit: Some("read".into()),
		..Default::default()
	};
	add_label(&mut extras.labels, " #focus ");
	add_label(&mut extras.labels, "Focus");
	add_label(&mut extras.labels, "#");
	assert_eq!(extras.labels, ["focus"]);

	let mut with = |extras: &Extras| {
		new.extras = extras.clone();
		new.clone()
	};
	let mut block = |extras: &Extras| {
		let (id, calendar) = create_time_block(&with(extras), &settings).unwrap();
		assert_eq!(calendar, "blocks");
		cached_event(&calendar, &id).unwrap().unwrap()
	};
	assert!(block(&extras).details.recurrence.is_empty());
	extras.rule = Some(rule);
	let saved = block(&extras);
	assert_eq!(saved.title, "Deep work");
	assert_eq!(calendar::clock_label(saved.start), "09:00");
	assert_eq!(calendar::clock_label(saved.end), "10:30");
	assert!(saved.details.description.contains("Phone away"));
	assert_eq!(saved.details.projects, [4, 7]);
	assert_eq!(saved.details.labels, ["focus"]);
	assert_eq!(
		saved.details.recurrence,
		["RRULE:FREQ=DAILY;INTERVAL=1;COUNT=3"]
	);

	let mut habit = |extras: &Extras| {
		let made = create_habit(&with(extras), &settings).unwrap();
		let saved = cached_event(&made.calendar_id, &made.id).unwrap().unwrap();
		(made.habit_id.unwrap(), saved)
	};
	let (id, saved) = habit(&extras);
	assert_eq!(id, "read");
	assert!(saved.is_habit());
	assert_eq!(saved.details.projects, [4, 7]);
	assert!(saved.details.labels.is_empty());
	assert_eq!(
		saved.details.recurrence,
		["RRULE:FREQ=DAILY;INTERVAL=1;COUNT=3"]
	);
	// Without one picked or a rule chosen, it matches the title and
	// repeats weekly.
	let (id, saved) = habit(&Extras::default());
	assert_eq!(crate::habits::for_title("deep work").unwrap(), id);
	assert!(saved.details.recurrence[0].contains("FREQ=WEEKLY"));
}

#[test]
fn a_new_event_saves_its_repeat_organization_meeting_and_options() {
	use calendar::event_options::{Action as OptionAction, Availability};
	use calendar::meeting::{Action as MeetingAction, Conference};
	use calendar::operations::cached_event;
	use recurrence::{Action, RepeatMode};

	let day = NaiveDate::from_ymd_opt(2031, 6, 12).unwrap();
	let mut rule = Rule::never(day);
	rule.apply_action(Action::Repeat(RepeatMode::Daily), day);
	rule.apply_action(Action::Count("3".into()), day);
	let mut extras = Extras {
		rule: Some(rule),
		projects: vec![4],
		labels: vec!["focus".into()],
		..Default::default()
	};
	extras
		.options
		.update(OptionAction::Availability(Availability::Free));
	// Still in the field when Add is pressed.
	extras
		.meeting
		.update(MeetingAction::Query("sam@example.com".into()));
	let mut new = NewEvent {
		title: "Planning".into(),
		description: "Bring the plan".into(),
		date: day.to_string(),
		end_date: day.to_string(),
		start: "09:00".into(),
		end: "10:00".into(),
		all_day: false,
		combined: false,
		color_input: String::new(),
		extras,
	};
	let draft = item_draft(&new, Kind::Event, "work").unwrap();
	assert_eq!(draft.meeting.guests.len(), 1);
	assert_eq!(draft.meeting.guests[0].email, "sam@example.com");

	let added = create_event(&new, "work").unwrap();
	let saved = cached_event("work", &added.id).unwrap().unwrap();
	assert_eq!(saved.title, "Planning");
	assert_eq!(saved.details.projects, [4]);
	assert_eq!(saved.details.labels, ["focus"]);
	assert_eq!(saved.details.options.transparency, Availability::Free);
	assert_eq!(
		saved.details.recurrence,
		["RRULE:FREQ=DAILY;INTERVAL=1;COUNT=3"]
	);

	// One that wants Zoom is added under the ID it was given, unless its
	// link is in the description already.
	new.extras
		.meeting
		.update(MeetingAction::Conference(Conference::Zoom));
	assert!(wants_zoom(&new));
	assert!(create_event(&new, "work").is_err(), "it has no ID yet");
	let id = calendar::operations::new_id().unwrap();
	new.extras.creation_id = Some(id.clone());
	assert_eq!(create_event(&new, "work").unwrap().id, id);
	new.description = "https://us02web.zoom.us/j/123456".into();
	assert!(!wants_zoom(&new));

	// It can cover whole days, and is refused without a title.
	new.all_day = true;
	assert!(item_draft(&new, Kind::Event, "work").unwrap().all_day);
	new.title.clear();
	assert!(create_event(&new, "work").is_err());
}

/// Sends `name` to each of its listeners in turn, every time on a new event
/// sheet, and hands over what came of it.
fn after_each(
	name: &str,
	data: fn() -> Box<dyn std::any::Any>,
	mut then: impl FnMut(&mut VirtualDom, &crate::back::Steps),
) {
	use dioxus::core::{Event, Mutation, NoOpMutations};
	use dioxus::html::{PlatformEventData, SerializedHtmlEventConverter, set_event_converter};
	use std::{any::Any, rc::Rc};

	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap();
	let _guard = runtime.enter();
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	for index in 0.. {
		let steps = crate::back::Steps::default();
		let props = ItemSheetProps { kind: Kind::Event };
		let mut dom = VirtualDom::new_with_props(ItemSheet, props);
		dom.provide_root_context(steps.clone());
		let listeners = dom.rebuild_to_vec().edits.into_iter();
		let id = listeners
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name: found, id } if found == name => Some(id),
				_ => None,
			})
			.nth(index);
		let Some(id) = id else {
			assert!(index > 0, "nothing listens for {name}");
			break;
		};
		dom.render_immediate(&mut NoOpMutations);
		let data = Rc::new(PlatformEventData::new(data())) as Rc<dyn Any>;
		dom.runtime().handle_event(name, Event::new(data, true), id);
		dom.render_immediate(&mut NoOpMutations);
		then(&mut dom, &steps);
	}
}

#[test]
fn enter_in_the_guests_field_does_not_add_the_event() {
	let mut adding = Vec::new();
	after_each(
		"submit",
		|| {
			Box::new(dioxus::html::SerializedFormData::new(
				String::new(),
				Vec::new(),
			))
		},
		|dom, _| adding.push(dioxus_ssr::render(dom).contains("Adding…")),
	);
	// The sheet's own form, and the guests' inside it.
	adding.sort_unstable();
	assert_eq!(adding, [false, true]);
}

#[test]
fn an_event_can_repeat_and_back_asks_before_that_is_lost() {
	const ASKED: &str = "Close without saving?";
	let mut repeated = 0;
	after_each(
		"click",
		|| Box::<dioxus::html::SerializedMouseData>::default(),
		|dom, steps| {
			let html = dioxus_ssr::render(dom);
			// The Habit tab always repeats.
			if !html.contains("Repeat interval") || html.contains("Match the title") {
				return;
			}
			repeated += 1;
			dom.in_runtime(|| steps.press());
			dom.render_immediate(&mut dioxus::core::NoOpMutations);
			assert!(dioxus_ssr::render(dom).contains(ASKED));
		},
	);
	assert_eq!(repeated, 1);
	// With nothing filled in there is nothing to ask about.
	let props = ItemSheetProps { kind: Kind::Event };
	let untouched = VirtualDom::new_with_props(ItemSheet, props);
	assert!(!crate::back::tests::asks(untouched));
}

#[test]
fn a_deadline_is_typed_as_a_day_and_an_optional_time() {
	assert_eq!(
		deadline_parts("2026-11-20 17:30"),
		("2026-11-20".into(), "17:30".into())
	);
	assert_eq!(
		deadline_parts("2026-11-20"),
		("2026-11-20".into(), String::new())
	);
	assert_eq!(deadline_parts(""), (String::new(), String::new()));
	assert_eq!(deadline_text("2026-11-20", "17:30"), "2026-11-20 17:30");
	assert_eq!(deadline_text("2026-11-20", ""), "2026-11-20");
	assert_eq!(deadline_text("", "17:30"), "");
	assert_eq!(
		date_time("2026-11-17", "23:30"),
		NaiveDate::from_ymd_opt(2026, 11, 17)
			.unwrap()
			.and_hms_opt(23, 30, 0)
	);
	assert_eq!(date_time("", "23:30"), None);
}

/// What the From media list was last told: a way to add, or to close.
type Outcome = std::rc::Rc<std::cell::Cell<Option<Option<Capture>>>>;

fn media_menu(outcome: Outcome) -> Element {
	let chosen = outcome.clone();
	rsx! {
		MediaMenu {
			on_choose: move |capture| chosen.set(Some(Some(capture))),
			on_close: move |()| outcome.set(Some(None)),
		}
	}
}

#[test]
fn the_media_list_offers_each_way_to_add_and_reports_the_one_tapped() {
	use dioxus::core::Mutation;
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, rc::Rc};

	let mut dom = VirtualDom::new_with_props(media_menu, Outcome::default());
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	let mut from = 0;
	for capture in Capture::MULTIMEDIA {
		let at = html[from..]
			.find(capture.label())
			.unwrap_or_else(|| panic!("{}", capture.label()));
		from += at;
	}

	// Tap each listener in turn, without leaning on the renderer's order.
	set_event_converter(Box::new(SerializedHtmlEventConverter));
	let mut outcomes = Vec::new();
	for index in 0.. {
		let outcome = Outcome::default();
		let mut dom = VirtualDom::new_with_props(media_menu, outcome.clone());
		let clicks: Vec<_> = dom
			.rebuild_to_vec()
			.edits
			.into_iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name, id } if name == "click" => Some(id),
				_ => None,
			})
			.collect();
		let Some(&target) = clicks.get(index) else {
			break;
		};
		let event = dioxus::core::Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, target);
		outcomes.push(outcome.get().expect("every tap answers"));
	}
	assert_eq!(outcomes.len(), Capture::MULTIMEDIA.len() + 1);
	assert!(outcomes.contains(&None), "tapping outside closes the list");
	for capture in Capture::MULTIMEDIA {
		assert!(outcomes.contains(&Some(capture)), "{capture:?}");
	}
}

#[test]
fn media_opens_between_its_button_and_the_tabs_of_the_same_sheet() {
	#[component]
	fn App(capture: Capture) -> Element {
		rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day:NaiveDate::from_ymd_opt(2026,11,17).unwrap(),capture,on_created:|_|{},on_close:|_|{}}}
	}
	for capture in Capture::MULTIMEDIA {
		let mut dom = VirtualDom::new_with_props(App, AppProps { capture });
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let at = |what: &str| {
			html.find(what)
				.unwrap_or_else(|| panic!("{capture:?} lacks {what}: {html}"))
		};
		let order = [
			at("capture-label\">Add<"),
			at(zenosyne_core::footer::FROM_MEDIA_LABEL),
			at("media-area"),
			at("create-tabs"),
			at("aria-label=\"Title\""),
		];
		assert!(order.is_sorted(), "{capture:?}: {order:?}");
	}
}
#[test]
fn a_shared_link_opens_a_task_draft_with_the_original_url() {
	fn app() -> Element {
		rsx! {
			CreateSheet {
				settings: CalendarSettings::default(), projects: ProjectsSettings::default(),
				calendars: vec![], default_calendar: None,
				day: NaiveDate::from_ymd_opt(2026, 11, 17).unwrap(),
				initial_text: ("An article".to_owned(), "https://example.com/article#section".to_owned()),
				on_created: |_| {}, on_close: |_| {},
			}
		}
	}
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	assert!(html.contains("An article"));
	assert!(html.contains("https://example.com/article#section"));
	assert!(html.contains(">Add</button>"));
}

#[test]
fn each_capture_shows_only_its_own_controls() {
	fn render(capture: Capture, shared_picture: Option<std::path::PathBuf>) -> String {
		#[component]
		fn App(capture: Capture, shared_picture: Option<std::path::PathBuf>) -> Element {
			let active = use_signal(|| false);
			rsx! {
				ai_input::Controls {
					settings: Default::default(), context: json!({}), capture, disabled: false, active,
					shared_picture,
					on_patch: |_| {}, on_events: |_| {}, on_close: |()| {},
				}
			}
		}
		let mut dom = VirtualDom::new_with_props(
			App,
			AppProps {
				capture,
				shared_picture,
			},
		);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}
	let all = [
		"Start recording",
		"Find events",
		"Take picture",
		">Choose file<",
		"Choose files",
		"Paste screenshot",
	];
	let clipboard_controls: &[_] = if cfg!(target_os = "android") {
		&["Find events", "Choose files", "Paste screenshot"]
	} else {
		&["Find events", "Choose files"]
	};
	for (capture, shown) in [
		(Capture::Voice, &["Start recording"][..]),
		(Capture::Text, clipboard_controls),
		(Capture::Picture, &["Take picture"][..]),
		(Capture::Upload, &[">Choose file<"][..]),
	] {
		let html = render(capture, None);
		for label in all {
			assert_eq!(
				html.contains(label),
				shown.contains(&label),
				"{capture:?}: {label}"
			);
		}
	}
	let html = render(Capture::Upload, Some("shared.image".into()));
	assert!(html.contains("Find events in shared picture"));
	assert!(!html.contains("Choose file"));
	assert!(!html.contains("Paste screenshot"));
}

#[test]
fn a_capture_from_the_quick_menu_starts_without_another_tap() {
	// With no image model set, starting stops at asking for one, so the
	// message tells whether the capture's button was pressed.
	const MISSING: &str = "Set the image model in Settings";
	#[component]
	fn App(capture: Capture, start: bool) -> Element {
		let active = use_signal(|| false);
		let settings = zenosyne_core::ai_input::Settings {
			image_provider: "openrouter".into(),
			image_openrouter_model: String::new(),
			..Default::default()
		};
		rsx! {
			ai_input::Controls {
				settings, context: json!({}), capture, disabled: false, active, start,
				on_patch: |_| {}, on_events: |_| {}, on_close: |()| {},
			}
		}
	}
	for (capture, start, started) in [
		(Capture::Picture, true, true),
		(Capture::Upload, true, true),
		(Capture::Picture, false, false),
		// Text waits to be typed, pasted or chosen.
		(Capture::Text, true, false),
	] {
		let mut dom = VirtualDom::new_with_props(App, AppProps { capture, start });
		dom.rebuild_in_place();
		dom.process_events();
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(
			html.contains(MISSING),
			started,
			"{capture:?} {start}: {html}"
		);
	}
}

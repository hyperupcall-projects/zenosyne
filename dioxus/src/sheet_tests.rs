use super::*;
use chrono::{Local, TimeZone};
use zenosyne_core::config::{Config, ProjectsSettings};
use zenosyne_core::notes::Library;

fn today() -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
}

fn render(app: fn() -> Element) -> String {
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

fn assert_offers(html: &str, wanted: &[&str]) {
	for text in wanted {
		assert!(html.contains(text), "{text} is missing from {html}");
	}
}

fn library() -> Library {
	let mut library = Library::default();
	let id = library.create("Trip plan", Vec::new());
	library.edit(&id, |note| {
		note.body = "# Packing\n\n- [x] Passport".to_owned()
	});
	library
}

#[test]
fn the_notes_list_offers_its_notes_search_and_new() {
	fn app() -> Element {
		let mut store = use_hook(notes::NotesStore::new);
		use_hook(move || store.library.set(library()));
		rsx! {
			notes::NotesPage { store }
		}
	}
	assert_offers(
		&render(app),
		&["Search notes", ">New<", "Trip plan", "Refresh"],
	);
}

#[test]
fn an_open_note_offers_its_tabs_colors_and_delete() {
	fn app() -> Element {
		let mut store = use_hook(notes::NotesStore::new);
		let id = use_hook(move || {
			let library = library();
			let id = library.notes[0].id.clone();
			store.library.set(library);
			id
		});
		rsx! {
			notes::OpenedNote { store, id, on_close: |_| {} }
		}
	}
	assert_offers(
		&render(app),
		&[
			">Edit<",
			">View<",
			"Open in default app",
			"Trip plan",
			"Butter",
			"Mint",
			"Delete note",
		],
	);
}

#[test]
fn adding_offers_every_kind_starting_with_a_task() {
	fn app() -> Element {
		rsx! {
			create::CreateSheet {
				settings: CalendarSettings::default(),
				projects: ProjectsSettings::default(),
				calendars: Vec::new(),
				default_calendar: None,
				day: today(),
				on_created: |_| {},
				on_close: |_| {},
			}
		}
	}
	assert_offers(
		&render(app),
		&[
			">Task<",
			">Event<",
			">Time block<",
			"placeholder=\"Add title\"",
			"goes to the Inbox",
		],
	);
}

#[test]
fn the_filter_tab_offers_each_filter() {
	fn app() -> Element {
		let search = use_signal(|| Search {
			time: chrono::NaiveTime::from_hms_opt(9, 30, 0),
			..Search::default()
		});
		rsx! {
			search::SearchFields {
				search,
				labels: vec!["deep".to_owned()],
				locations: vec!["Office".to_owned()],
				projects: ProjectsSettings::default(),
			}
		}
	}
	let html = render(app);
	assert_offers(
		&html,
		&[
			"Search description",
			"Search filters",
			"Time of day",
			"Any time",
			"Projects",
			"Add project",
			"Labels",
			"Event filters",
			"Show events that are",
			"Only show events with public visibility",
			"Busy or free",
			"Office",
			"deep",
			"Detail filter",
			"Show details by visibility",
			">Clear search<",
		],
	);
	let order = [
		"Search description",
		"Search filters",
		"Time of day",
		"Projects",
		"Labels",
		"Event filters",
		"Show events that are",
		"Only show events with public visibility",
		"Location",
		"Detail filter",
		"Show details by visibility",
		"Clear search",
	];
	for pair in order.windows(2) {
		assert!(
			html.find(pair[0]).unwrap() < html.find(pair[1]).unwrap(),
			"{} must be above {}",
			pair[0],
			pair[1]
		);
	}
}

#[test]
fn the_filter_keeps_empty_fields_visible() {
	fn app() -> Element {
		let search = use_signal(Search::default);
		rsx! { search::SearchFields { search, labels: Vec::new(), locations: Vec::new(), projects: ProjectsSettings::default() } }
	}
	let html = render(app);
	assert_offers(
		&html,
		&[
			"No projects",
			"Add project",
			"Labels",
			"No labels on the events loaded so far",
			"Location",
			"Any location",
		],
	);
}

/// A day with 51 unfinished tasks, one in the inbox, and an all-day item.
fn unresolved_day() -> Element {
	let start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
	let all_day = Event {
		all_day: true,
		..Event::new(
			"presentation",
			"school",
			"Final Project: Presentation",
			start,
			start + chrono::Duration::days(1),
		)
	};
	let snapshot = calendar::Snapshot {
		revision: 0,
		calendars: Vec::new(),
		events: vec![all_day],
		day: today(),
		fetched_at: start,
		notice: None,
	};
	let settings = CalendarSettings::default();
	let mut model = day::build_model(&snapshot, &settings);
	model.summary = DaySummary {
		unfinished: 51,
		inbox: 1,
		unslotted: 0,
	};
	let editing = use_signal(|| None::<Event>);
	let block = use_signal(|| None::<String>);
	rsx! {
		div { class: "app",
			div { class: "day-body",
				{timeline(&model, &[], &settings, &Default::default(), Marks { notes: &Default::default(), habits: &Default::default(), travel: &Default::default() }, TimeFormat::TwelveHour, block, editing, SleepTimer { busy: false, press: Callback::new(|_| {}) }, 1.0, &Search::default(), false)}
			}
		}
	}
}

#[test]
fn the_day_counts_unresolved_tasks_over_an_all_day_lane_in_the_grid() {
	let html = render(unresolved_day);
	if let Ok(path) = std::env::var("ZENOSYNE_DAY_PREVIEW") {
		std::fs::write(path, format!("<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}", crate::style::preview_css())).unwrap();
	}
	assert_offers(
		&html,
		&[
			">52 unresolved tasks<",
			"data-urgency=\"unfinished\"",
			"aria-expanded=\"false\"",
			"class=\"all-day-lane\"",
			"Final Project: Presentation",
		],
	);
	// The rows wait until the bar is opened.
	assert!(!html.contains(">Resolve<"), "{html}");
	// The lane is inside the grid's card, above its hours.
	let card = html.find("timeline-card").unwrap();
	let lane = html.find("all-day-lane").unwrap();
	let hours = html.find("timeline-scroll").unwrap();
	assert!(card < lane && lane < hours, "{html}");
}

#[test]
fn a_day_with_nothing_unresolved_says_so_in_green() {
	fn app() -> Element {
		let summary = DaySummary::default();
		rsx! { UnresolvedBar { summary } }
	}
	let html = render(app);
	assert_offers(&html, &["data-urgency=\"clear\"", "No unresolved tasks"]);
	assert!(!html.contains("<button"), "{html}");
}

#[test]
fn resolve_opens_the_tasks_list_for_each_kind() {
	assert_eq!(resolving_tab(UnresolvedKind::Unfinished), TaskTab::Overdue);
	assert_eq!(resolving_tab(UnresolvedKind::Inbox), TaskTab::Inbox);
	assert_eq!(resolving_tab(UnresolvedKind::Unslotted), TaskTab::Today);
}

#[test]
fn the_detail_filter_masks_timed_and_all_day_events_on_the_calendar() {
	fn app() -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
		let mut private = Event::new(
			"private-event",
			"work",
			"Sensitive appointment",
			start,
			start + chrono::Duration::hours(1),
		);
		let mut public = private.clone();
		public.id = "public-event".into();
		public.title = "Public lecture".into();
		public.details.options.visibility = calendar::event_options::Visibility::Public;
		let mut all_day = private.clone();
		all_day.id = "all-day".into();
		all_day.title = "Personal day".into();
		all_day.all_day = true;
		all_day.start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
		all_day.end = all_day.start + chrono::Duration::days(1);
		private.details.location = "Secret office".into();
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: Vec::new(),
			events: vec![private, public, all_day],
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let settings = CalendarSettings::default();
		let model = day::build_model(&snapshot, &settings);
		let editing = use_signal(|| None::<Event>);
		let block = use_signal(|| None::<String>);
		let search = Search {
			details_by_visibility: true,
			..Search::default()
		};
		assert_eq!(
			model
				.timed
				.iter()
				.find(|timed| timed.event.id == "private-event")
				.unwrap()
				.event
				.title,
			"Sensitive appointment"
		);
		timeline(
			&model,
			&[],
			&settings,
			&Default::default(),
			Marks {
				notes: &Default::default(),
				habits: &Default::default(),
				travel: &Default::default(),
			},
			TimeFormat::TwentyFourHour,
			block,
			editing,
			SleepTimer {
				busy: false,
				press: Callback::new(|_| {}),
			},
			1.0,
			&search,
			false,
		)
	}
	let html = render(app);
	assert!(html.contains("Public lecture"));
	assert!(html.matches(">Private<").count() >= 2);
	assert!(!html.contains("Sensitive appointment"));
	assert!(!html.contains("Personal day"));
	assert!(!html.contains("Secret office"));
}

#[test]
fn the_notepad_sheet_shows_only_the_notepad() {
	fn app() -> Element {
		let config = use_signal(Config::default);
		rsx! { scratch::ScratchSheet { config, on_close: |_| {} } }
	}
	let html = render(app);
	assert_offers(&html, &[">Quick Note<", ">View<", "Markdown"]);
	assert!(!html.contains(">Edit<"), "{html}");
	for other in [">Brain dump<", ">Projects<"] {
		assert!(!html.contains(other), "{other} is in {html}");
	}
}

#[test]
fn brain_dump_has_its_own_searchable_sheet() {
	fn app() -> Element {
		let config = use_signal(Config::default);
		rsx! { scratch::ScratchSheet { config, page: scratch::Page::BrainDump, on_close: |_| {} } }
	}
	let html = render(app);
	assert_offers(&html, &[">Brain dump<", "Search every page", ">Add today<"]);
	assert!(!html.contains(">Quick Note<"), "{html}");
	assert!(!html.contains(">Projects<"), "{html}");
}

fn render_list(app: fn() -> Element) -> String {
	render(app)
}

fn list_app(tab: TaskTab) -> Element {
	let start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
	let snapshot = calendar::Snapshot {
		revision: 0,
		calendars: Vec::new(),
		events: Vec::new(),
		day: today(),
		fetched_at: start,
		notice: None,
	};
	let config = use_signal(Config::default);
	let revision = use_signal(|| 0u32);
	let editing = use_signal(|| None::<Event>);
	task_list(tab, &snapshot, config, false, revision, editing)
}

#[test]
fn grid_events_mark_their_notes_and_locations() {
	fn app() -> Element {
		let at = |hour: u32| Local.with_ymd_and_hms(2026, 11, 4, hour, 0, 0).unwrap();
		let event = |id: &str, hour, location: &str| Event {
			details: calendar::Details {
				location: location.into(),
				..Default::default()
			},
			..Event::new(id, "work", id, at(hour), at(hour + 2))
		};
		let mut run = event("run", 10, "");
		run.details.habit = true;
		run.details.habit_id = Some("run".into());
		let events = vec![
			event("both", 1, "Cafe"),
			event("pin", 4, "Office"),
			event("plain", 7, ""),
			run,
		];
		let settings = CalendarSettings::default();
		let habits = zenosyne_core::habits::Library {
			habits: vec![zenosyne_core::habits::Habit::new("run", "Run")],
			..Default::default()
		};
		let mut library = Library::default();
		library.create(
			"Agenda",
			vec![notes::target_of(&events[0], &settings, &habits).unwrap()],
		);
		// A habit's notes show on its events.
		library.create("Route", vec![notes::habit_link("run", "Run")]);
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: vec![],
			events,
			day: today(),
			fetched_at: at(0),
			notice: None,
		};
		let model = day::build_model(&snapshot, &settings);
		let open = use_signal(|| None::<String>);
		let editing = use_signal(|| None::<Event>);
		timeline(
			&model,
			&[],
			&settings,
			&Default::default(),
			Marks {
				notes: &library,
				habits: &habits,
				travel: &Default::default(),
			},
			TimeFormat::TwentyFourHour,
			open,
			editing,
			SleepTimer {
				busy: false,
				press: Callback::new(|_| {}),
			},
			1.0,
			&Search::default(),
			false,
		)
	}
	let html = render(app);
	assert_eq!(html.matches("data-mark=\"note\"").count(), 2, "{html}");
	assert_eq!(html.matches("data-mark=\"location\"").count(), 2, "{html}");
	assert_eq!(html.matches("class=\"event-marks\"").count(), 3, "{html}");
	// Each icon is something to press, with a name to be read out.
	assert_eq!(
		html.matches("aria-label=\"Open note\"").count(),
		2,
		"{html}"
	);
	assert_eq!(
		html.matches("aria-label=\"Open location\"").count(),
		2,
		"{html}"
	);
}

#[test]
fn a_blocks_icons_open_its_newest_note_and_its_location_on_the_chosen_map() {
	let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
	let mut event = Event {
		details: calendar::Details {
			location: "Cafe Luna".into(),
			..Default::default()
		},
		..Event::new(
			"standup",
			"work",
			"Standup",
			start,
			start + chrono::Duration::hours(1),
		)
	};
	let settings = CalendarSettings::default();
	let habits = zenosyne_core::habits::Library::default();
	let mut library = Library::default();
	let link = notes::target_of(&event, &settings, &habits).unwrap();
	library.create("Older", vec![link.clone()]);
	let newer = library.create("Newer", vec![link]);
	for note in &mut library.notes {
		note.modified_ms = if note.id == newer { 2 } else { 1 };
	}
	let travel = zenosyne_core::places::PlaceSettings {
		map_app: zenosyne_core::places::MapApp::GoogleMaps,
		..Default::default()
	};
	let marks = Marks {
		notes: &library,
		habits: &habits,
		travel: &travel,
	};

	let marked = marks.of(&event, &settings, &Search::default());
	assert_eq!(marked.note.as_deref(), Some(newer.as_str()));
	assert_eq!(
		marked.location.as_deref(),
		Some("https://www.google.com/maps/search/?api=1&query=Cafe%20Luna")
	);

	event.details.location.clear();
	let marked = marks.of(&event, &settings, &Search::default());
	assert_eq!(marked.location, None);
	assert_eq!(marked.shown(), (true, false));
}

#[test]
fn all_timeline_blocks_share_the_action_menu() {
	fn app() -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
		let event = Event {
			details: calendar::Details {
				habit: true,
				..Default::default()
			},
			..Event::new(
				"run",
				"app",
				"Run",
				start,
				start + chrono::Duration::hours(1),
			)
		};
		let mut linked = event.clone();
		linked.id = "linked".into();
		linked.details.habit = false;
		linked.details.habit_id = Some("run".into());
		linked.completed = true;
		let mut block = event.clone();
		block.id = "block".into();
		block.details.habit = false;
		let meeting = Event::new("meeting", "work", "Standup", start, event.end);
		let mut sleep = Event::new(
			"night",
			calendar::sleep::SOURCE_ID,
			"Sleep",
			start,
			event.end,
		);
		sleep.details.sleep = Some(calendar::sleep::Record::planned(start.date_naive()));
		let mut task = Event::new("task:notes", "tasks:inbox", "File notes", start, event.end);
		task.completed = true;
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: vec![],
			events: vec![event, linked, block, meeting, sleep, task],
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..Default::default()
		};
		let model = day::build_model(&snapshot, &settings);
		let open = use_signal(|| None::<String>);
		let editing = use_signal(|| None::<Event>);
		let timer = SleepTimer {
			busy: false,
			press: EventHandler::new(|_| {}),
		};
		rsx! {
			for timed in &model.timed {
				{timed_event_view(timed, Placement::unstacked(timed), &Default::default(), BlockMarks::default(), TimeFormat::TwelveHour, open, editing, timer, 1.0, &Search::default())}
			}
		}
	}
	let html = render(app);
	assert_eq!(html.matches(">Execute<").count(), 2, "{html}");
	assert_eq!(html.matches(">Executed<").count(), 2, "{html}");
	assert_eq!(
		html.matches(calendar::timeline_actions::CHECK_PATH).count(),
		3,
		"{html}"
	);
	assert_eq!(
		html.matches(calendar::timeline_actions::EDIT_PATH).count(),
		6,
		"{html}"
	);
	assert_eq!(html.matches(">Plan<").count(), 1, "{html}");
	assert_eq!(html.matches(">Focus<").count(), 2, "{html}");
	assert_eq!(html.matches(">Record<").count(), 2, "{html}");
	assert_eq!(html.matches(">Done<").count(), 1, "{html}");
	assert_eq!(html.matches(">Edit<").count(), 6, "{html}");
	assert_eq!(
		html.matches("class=\"timeline-controls\"").count(),
		6,
		"{html}"
	);
	// The task is ticked off with its ring, as on the Tasks page.
	assert_eq!(html.matches("class=\"event-check\"").count(), 1, "{html}");
	let block = html
		.split_once("class=\"grid-event timeline-block\"")
		.unwrap()
		.1
		.split_once('>')
		.unwrap()
		.0;
	for scheme in ["light", "light-high-contrast", "dark", "dark-high-contrast"] {
		assert!(
			block.contains(&format!("--ev-fill-{scheme}:rgba(")),
			"{block}"
		);
	}
}

#[test]
fn an_event_starting_late_in_another_is_drawn_over_its_end() {
	fn app() -> Element {
		use chrono::TimeZone;
		let at = |hour: u32, minute: u32| {
			chrono::Local
				.from_local_datetime(&today().and_hms_opt(hour, minute, 0).unwrap())
				.unwrap()
		};
		let event = |id: &str, title: &str, start, end| Event::new(id, "work", title, start, end);
		let mut stretch = event("stretch", "Stretch", at(13, 0), at(14, 0));
		stretch.calendar_id = format!("{}work", calendar::ids::TASK_LIST);
		let mut run = event("run", "Run", at(18, 0), at(19, 0));
		run.details.habit = true;
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: vec![],
			events: vec![
				event("gym", "Gym", at(7, 0), at(7, 45)),
				event("breakfast", "Breakfast", at(7, 25), at(8, 15)),
				event("lecture", "CST334 Operating Systems", at(9, 0), at(10, 30)),
				event("lab", "Japan 350", at(10, 15), at(11, 30)),
				stretch,
				event("call", "Call with Sam", at(13, 40), at(14, 30)),
				event("standup", "Standup", at(16, 0), at(16, 30)),
				event("review", "Review", at(16, 15), at(17, 0)),
				run,
			],
			day: today(),
			fetched_at: at(8, 0),
			notice: None,
		};
		let settings = CalendarSettings::default();
		let model = day::build_model(&snapshot, &settings);
		let open = use_signal(|| None::<String>);
		let editing = use_signal(|| None::<Event>);
		let timer = SleepTimer {
			busy: false,
			press: EventHandler::new(|_| {}),
		};
		let search = Search::default();
		let width = Some(300.0);
		let when = |event: &Event| event_when(event, TimeFormat::TwentyFourHour);
		let marked = |_: &TimedEvent| BlockMarks::default();
		let facts = day_layout::Facts {
			search: &search,
			when: &when,
			marks: &marked,
		};
		let arranged =
			day_layout::arrange(&model.timed, &[], 1.0, width.map(|width| (width, &facts)));
		let height = scaled_px(24.0 * HOUR_HEIGHT);
		rsx! {
			div { class: "timeline-card", style: "width:340px;height:640px;",
				div { class: "timeline-scroll", id: "preview-scroll",
					div { class: "timeline", style: "height:{height};",
						div { class: "gutter" }
						div { class: "grid", style: "height:{height};",
							for ((timed, placed), joined) in model.timed.iter().zip(&arranged.events).zip(arranged.event_joins.clone()) {
								{timed_event_view(timed, Placement { placed: *placed, joined, width }, &Default::default(), BlockMarks::default(), TimeFormat::TwentyFourHour, open, editing, timer, 1.0, &search)}
							}
						}
					}
				}
			}
		}
	}
	let html = render(app);
	if let Ok(path) = std::env::var("ZENOSYNE_STACK_PREVIEW") {
		std::fs::write(
			path,
			format!(
				"<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body>{html}<script>document.getElementById('preview-scroll').scrollTop = 400;</script></body>",
				style::preview_css()
			),
		)
		.unwrap();
	}
	// Breakfast starts beside the gym's time, the lab and the call are
	// drawn over the ends of what they start in, the call below the
	// task's checkbox. Standup is too short to show its title above Review, so the two
	// go side by side.
	assert_eq!(html.matches("data-stacked=\"true\"").count(), 2, "{html}");
	assert!(
		html.contains("Standup<span class=\"event-inline\"> · 16:00</span>"),
		"{html}"
	);
	assert!(!html.contains("data-glyph="), "{html}");
	assert!(html.contains("class=\"event-check\""), "{html}");
}

#[test]
fn an_invitation_keeps_its_look_locked_while_its_answer_is_on_its_way() {
	use calendar::meeting::{Attendance, Guest, PendingReply, Response};
	#[derive(Props, Clone, PartialEq)]
	struct Props {
		/// The answer on its way, if any.
		sending: Option<Response>,
		/// The event's own answer.
		response: Response,
	}
	#[allow(non_snake_case)]
	fn App(props: Props) -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
		let mut event = Event::new(
			"review",
			"work",
			"Review",
			start,
			start + chrono::Duration::hours(1),
		);
		event.details.attendance = Attendance {
			guests: vec![Guest {
				email: "me@example.com".into(),
				response: props.response,
				..Default::default()
			}],
			own_email: Some("me@example.com".into()),
			..Default::default()
		};
		let replies = use_signal(|| {
			props
				.sending
				.map(|response| PendingReply {
					id: "review".into(),
					series: None,
					response,
					was_waiting: true,
				})
				.into_iter()
				.collect::<Vec<_>>()
		});
		use_context_provider(|| calendar_data::Replies(replies));
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: vec![],
			events: vec![event],
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let model = day::build_model(&snapshot, &CalendarSettings::default());
		let open = use_signal(|| None::<String>);
		let editing = use_signal(|| None::<Event>);
		let timer = SleepTimer {
			busy: false,
			press: EventHandler::new(|_| {}),
		};
		rsx! {
			for timed in &model.timed {
				{timed_event_view(timed, Placement::unstacked(timed), &Default::default(), BlockMarks::default(), TimeFormat::TwelveHour, open, editing, timer, 1.0, &Search::default())}
			}
		}
	}
	let render = |sending, response| {
		let mut dom = VirtualDom::new_with_props(App, Props { sending, response });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	};

	let waiting = render(None, Response::NeedsAction);
	assert!(
		waiting.contains("grid-event timeline-block invitation"),
		"{waiting}"
	);
	assert!(waiting.contains("data-sending=false"), "{waiting}");

	// Answered but not yet taken by Google: still an invitation, locked.
	let sending = render(Some(Response::Accepted), Response::NeedsAction);
	assert!(
		sending.contains("grid-event timeline-block invitation"),
		"{sending}"
	);
	assert!(sending.contains("data-sending=true"), "{sending}");

	let answered = render(None, Response::Accepted);
	assert!(!answered.contains("invitation"), "{answered}");
}

#[test]
fn tasks_on_the_calendar_have_a_done_action() {
	fn app() -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
		let task = |id: &str, title: &str, hour: u32, completed: bool| {
			let mut event = Event {
				completed,
				..Event::new(
					format!("task:{id}"),
					"tasks:inbox",
					title,
					start + chrono::Duration::hours(i64::from(hour)),
					start + chrono::Duration::hours(i64::from(hour) + 1),
				)
			};
			event.details.options.visibility = calendar::event_options::Visibility::Public;
			event
		};
		let mut meeting = task("meeting", "Standup", 0, false);
		meeting.id = "meeting".into();
		meeting.calendar_id = "work".into();
		let mut marker = task("due", "Deadline", 3, false);
		marker.id = "deadline:task:write".into();
		let mut hidden = task("secret", "Secret task", 4, false);
		hidden.details.options.visibility = calendar::event_options::Visibility::Private;
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: Vec::new(),
			events: vec![
				task("write", "Write notes", 0, false),
				task("done", "File notes", 1, true),
				meeting,
				marker,
				hidden,
			],
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let settings = CalendarSettings::default();
		let model = day::build_model(&snapshot, &settings);
		let editing = use_signal(|| None::<Event>);
		let block = use_signal(|| None::<String>);
		let search = Search {
			details_by_visibility: true,
			..Search::default()
		};
		timeline(
			&model,
			&[],
			&settings,
			&Default::default(),
			Marks {
				notes: &Default::default(),
				habits: &Default::default(),
				travel: &Default::default(),
			},
			TimeFormat::TwentyFourHour,
			block,
			editing,
			SleepTimer {
				busy: false,
				press: Callback::new(|_| {}),
			},
			1.0,
			&search,
			false,
		)
	}
	let html = render(app);
	assert_eq!(
		html.matches("class=\"timeline-primary task-primary\"")
			.count(),
		2,
		"{html}"
	);
	assert_eq!(html.matches("Mark complete").count(), 4, "{html}");
	assert_eq!(html.matches("Mark incomplete").count(), 4, "{html}");
	assert!(html.contains("aria-pressed=\"true\""), "{html}");
	assert!(html.contains("Write notes"), "{html}");
	assert!(!html.contains("Secret task"), "{html}");
}

#[test]
fn plan_opens_each_period_from_tasks_and_preserves_range_navigation() {
	fn app() -> Element {
		let mut page = use_signal(|| Page::Tasks);
		let view = use_signal(|| PlanView::MultiDay);
		let mut menu_open = use_signal(|| true);
		let mut plan_anchor = use_signal(|| today() - chrono::Duration::days(7));
		let current_day = use_signal(today);
		use_hook(move || {
			let nav = PlanNav {
				page,
				view,
				menu_open,
				plan_anchor,
				current_day,
			};
			for period in PlanView::ALL {
				page.set(Page::Tasks);
				menu_open.set(true);
				nav.choose(period);
				assert_eq!(*page.peek(), Page::Plan);
				assert_eq!(*view.peek(), period);
				assert!(!*menu_open.peek());
				{
					assert_eq!(*plan_anchor.peek(), today());
					let next = today() + chrono::Duration::days(7);
					plan_anchor.set(next);
					nav.choose(period);
					assert_eq!(*plan_anchor.peek(), next);
				}
			}
		});
		rsx! { div {} }
	}
	render(app);
}

#[test]
fn each_task_list_has_the_desktops_field_menu_and_empty_note() {
	for (html, empty) in [
		(
			render_list(|| list_app(TaskTab::Overdue)),
			"Nothing unfinished",
		),
		(
			render_list(|| list_app(TaskTab::Inbox)),
			"Nothing to triage",
		),
		(
			render_list(|| list_app(TaskTab::Today)),
			"No tasks left to slot in today",
		),
		(
			render_list(|| list_app(TaskTab::Backlog)),
			"No tasks on the Backlog list",
		),
	] {
		assert_offers(&html, &["placeholder=\"Find or add a task\"", empty]);
		// The menu comes after the field, on its right.
		let field = html.find("Find or add a task").unwrap();
		assert!(html.find("aria-haspopup=\"menu\"").unwrap() > field);
		// Sorting and cards wait in the menu.
		for gone in ["Sort by", "Select all", ">New task<"] {
			assert!(!html.contains(gone), "{gone}: {html}");
		}
	}
}

#[test]
fn a_task_list_leaves_its_name_and_explanation_to_the_tabs() {
	for html in [
		render_list(|| list_app(TaskTab::Overdue)),
		render_list(|| list_app(TaskTab::Inbox)),
		render_list(|| list_app(TaskTab::Today)),
		render_list(|| list_app(TaskTab::Backlog)),
	] {
		for gone in ["<h1", "<h2", "settings-info", "count-pill"] {
			assert!(!html.contains(gone), "{gone}: {html}");
		}
	}
}

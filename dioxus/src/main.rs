//! Zenosyne's Dioxus app.
//!
//! Do is the day's calendar, Plan shows a day, multiple days or month,
//! Tasks holds the Unfinished, Inbox, Today and Backlog lists,
//! More holds the notepad and other pages, and
//! Settings the settings. Tapping an item opens a sheet that edits it; a time
//! block first lists its assigned tasks.

zenosyne_core::init_test_storage!();

mod about;
mod agenda;
mod ai_input;
mod alarms;
#[cfg(target_os = "android")]
mod android_logging;
#[cfg(target_os = "android")]
mod android_start;
mod app;
mod assist;
mod back;
mod block_marks;
mod block_planner;
mod calendar_data;
mod calendar_gestures;
mod choice_sheet;
mod create;
mod dashboards;
mod day;
mod day_layout;
mod day_picker;
mod editor;
mod event_placement;
mod fan;
mod fitness;
mod focus;
mod food;
mod habits;
mod habits_charts;
mod life;
mod me;
mod measurements;
mod media_input;
mod metrics;
mod month_picker;
mod more;
mod motion;
mod nav_icon;
mod notes;
mod page_tabs;
mod page_title;
mod pages;
mod people;
mod plan;
mod reminders;
mod repeat;
mod schedule;
mod scratch;
mod screen_time;
mod sealed_token;
mod search;
mod setup;
mod sleep;
mod sleep_alarms;
mod sleep_automations;
mod style;
mod summary;
mod task_bulk;
mod task_list;
mod time_span;
mod timeline;
mod tracker_nav;
mod travel;
mod unresolved_bar;
mod warnings;
#[cfg(any(target_os = "android", test))]
mod widget;

#[cfg(target_os = "android")]
use android_start::*;
pub(crate) use block_marks::*;
use event_placement::*;
pub(crate) use month_picker::*;
use nav_icon::*;
use pages::*;
pub(crate) use timeline::*;
pub(crate) use unresolved_bar::*;

use chrono::{Datelike, Months, NaiveDate};
use dioxus::prelude::*;
// Dioxus's prelude re-exports an older JNI; use our direct dependency.
#[cfg(target_os = "android")]
use ::jni;
use zenosyne_core::calendar::date_button::DateButton;
use zenosyne_core::calendar::first_day::FirstDayOfWeek;
use zenosyne_core::calendar::holidays;
use zenosyne_core::calendar::search::Search;
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::config::CalendarSettings;
use zenosyne_core::theme as look;
use zenosyne_core::timeblocking as tb;
use zenosyne_core::unresolved::Kind as UnresolvedKind;

use back::Back;
use day::{DayModel, DaySummary, EditContext, TimeBlock, TimedEvent};
use plan::{PlanView, TaskTab};

#[cfg(not(target_os = "android"))]
fn main() {
	zenosyne_core::logging::init("dioxus-desktop");
	zenosyne_core::database_sync::start();
	dioxus::LaunchBuilder::desktop()
		.with_cfg(
			dioxus::desktop::Config::new()
				.with_window(
					dioxus::desktop::WindowBuilder::new()
						.with_title("Zenosyne — Day")
						.with_inner_size(dioxus::desktop::LogicalSize::new(1180.0, 900.0))
						.with_min_inner_size(dioxus::desktop::LogicalSize::new(760.0, 560.0)),
				)
				.with_menu(None::<dioxus::desktop::muda::Menu>)
				.with_background_color(window_background()),
		)
		.launch(App);
}

/// What shows before the first paint: the default light scheme's page color.
#[cfg(not(target_os = "android"))]
fn window_background() -> (u8, u8, u8, u8) {
	let [red, green, blue, alpha] = look::Scheme::Light
		.extended()
		.background
		.base
		.color
		.into_rgba8();
	(red, green, blue, alpha)
}

#[cfg(target_os = "android")]
fn main() {
	start_android_logging("android");
	zenosyne_core::database_sync::start();
	// Dioxus disables the context menu by default in release builds by injecting
	// a document-wide `contextmenu` handler that calls `preventDefault()`. On
	// Android the long-press text-selection and paste UI *is* the context menu,
	// so that would leave the OAuth client ID and secret fields with no way to
	// paste. Keep the context menu so those fields work.
	dioxus::LaunchBuilder::new()
		.with_cfg(dioxus::mobile::Config::new().with_disable_context_menu(false))
		.launch(App);
}

/// Setup until it is finished, then the app itself.
#[component]
fn App() -> Element {
	let mut finished = use_signal(|| setup::Progress::load().finished);
	use_context_provider(|| setup::Finished(finished));
	back::provide();
	if finished() {
		rsx! {
			app::Main {}
			assist::Peek {}
		}
	} else {
		rsx! { setup::SetupFlow { on_finish: move |_| finished.set(true) } }
	}
}

/// Resolve display-only deadline chips and note links to their stored entry.
fn linked_event(snapshot: calendar::Snapshot, id: &str) -> Option<Event> {
	let id = calendar::deadline::source_id(id);
	snapshot.events.into_iter().find(|event| {
		event.id == id
			|| event
				.details
				.task_data
				.as_ref()
				.is_some_and(|data| data.id.to_string() == id)
	})
}

/// One of the task lists, over everything loaded with its local edits.
fn task_list(
	tab: TaskTab,
	snapshot: &calendar::Snapshot,
	config: Signal<zenosyne_core::config::Config>,
	signed_in: bool,
	revision: Signal<u32>,
	editing: Signal<Option<Event>>,
) -> Element {
	let context = EditContext::new(&config.read(), snapshot);
	rsx! {
		task_list::TaskList { tab, config, context, signed_in, revision, editing }
	}
}

/// Back a day, to today and forward a day, beside the day's picker. A
/// little smaller than the buttons around them so the header fits a phone.
fn day_steps(selected: NaiveDate, today: NaiveDate, nav: DayNav) -> Element {
	let go = move |day: NaiveDate| nav.go_to(day, day == today);
	rsx! {
		div { class: "step-group", role: "group", aria_label: "Move through days",
			button { class: "btn step", title: "Previous day", aria_label: "Previous day",
				onclick: move |_| go(selected - chrono::Duration::days(1)),
				{step_icon(Step::Back)}
			}
			button { class: "btn step", title: "Today", aria_label: "Today",
				onclick: move |_| go(today),
				{step_icon(Step::Today)}
			}
			button { class: "btn step", title: "Next day", aria_label: "Next day",
				onclick: move |_| go(selected + chrono::Duration::days(1)),
				{step_icon(Step::Forward)}
			}
		}
	}
}

fn time_block_modal(
	block: &TimeBlock,
	context: &EditContext,
	close: Signal<Option<String>>,
	focus: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	writing: Signal<bool>,
	on_saved: impl FnMut(()) + 'static,
) -> Element {
	let mut editing = editing;
	let edited_block = block.event.clone();
	let planner = block.clone();
	let planner_context = context.clone();
	let on_saved = EventHandler::new(on_saved);
	let mut backdrop_close = close;
	let mut back_close = close;
	let mut button_close = close;
	let mut focus_close = close;
	let mut focus = focus;
	let focused = block.event.id.clone();
	let title = block.event.title.clone();
	let time = calendar::event_time_label(&block.event);
	let accent = css_color(
		block
			.event
			.display_color(&context.settings, &context.calendars),
	);
	let note_target = notes::target_of(&block.event, &context.settings, &Default::default());

	rsx! {
		// Close on the press that starts outside the sheet. Using pointerdown
		// (rather than click) means the tap that opened the sheet cannot also
		// close it, which matters on Android where a synthesized click can
		// arrive after the modal has mounted.
		div {
			class: "modal-backdrop",
			onpointerdown: move |_| {
				if !writing() {
					backdrop_close.set(None);
				}
			},
			Back {
				undo: move |()| {
					if !writing() {
						back_close.set(None);
					}
				},
			}
			div {
				class: "modal",
				onpointerdown: move |event| event.stop_propagation(),
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					div { class: "modal-mark", style: "background: {accent};" }
					div { class: "modal-titles",
						h2 { class: "modal-title", "{title}" }
						div { class: "modal-sub", "{time}" }
					}
					button {
						class: "modal-close",
						title: "Close",
						disabled: writing(),
						onclick: move |_| button_close.set(None),
						"×"
					}
				}
				div { class: "modal-body",
					if let Some(target) = note_target {
						notes::LinkedNotes { target }
					}
					div { class: "block-actions",
						button {
							class: "btn primary block-focus",
							r#type: "button",
							disabled: writing(),
							onclick: move |_| {
								focus.set(Some(focused.clone()));
								focus_close.set(None);
							},
							span { class: "focus-icon", dangerous_inner_html: focus::TARGET_ICON }
							"Focus"
						}
						button {
							class: "btn",
							r#type: "button",
							onclick: move |_| editing.set(Some(edited_block.clone())),
							"Edit block"
						}
					}
					editor::BlockTasks {
						key: "{planner.event.id}",
						block: planner,
						context: planner_context,
						busy: writing,
						on_open: move |task| editing.set(Some(task)),
						on_saved,
					}
				}
			}
		}
	}
}

pub(crate) fn css_color(color: zenosyne_core::Color) -> String {
	let red = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
	let green = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
	let blue = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"rgba({red}, {green}, {blue}, {:.2})",
		color.a.clamp(0.0, 1.0)
	)
}

/// Sync and Google log entries in one list, newest first, as the Log sheet
/// shows them: time, text, whether it failed, and a key for the list.
fn merged_log(
	sync: Vec<zenosyne_core::database_sync::LogEntry>,
	google: Vec<calendar::operations::LogEntry>,
) -> Vec<(String, String, bool, String)> {
	let mut entries: Vec<(chrono::DateTime<chrono::Local>, String, bool, String)> = sync
		.into_iter()
		.map(|entry| {
			(
				entry.at,
				entry.text,
				false,
				format!("sync-{}", entry.sequence),
			)
		})
		.chain(google.into_iter().map(|entry| {
			(
				entry.at,
				entry.text,
				entry.failed,
				format!("google-{}", entry.sequence),
			)
		}))
		.collect();
	entries.sort_by_key(|entry| std::cmp::Reverse(entry.0));
	entries
		.into_iter()
		.map(|(at, text, failed, key)| (at.format("%H:%M:%S").to_string(), text, failed, key))
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::TimeZone;

	#[test]
	fn month_picker_shows_one_icon_for_a_date_with_two_holidays() {
		fn picker() -> Element {
			let today = NaiveDate::from_ymd_opt(2033, 6, 19).unwrap();
			let shown = use_signal(|| calendar::first_of_month(today));
			let open = use_signal(|| true);
			let selected = use_signal(|| today);
			month_picker(
				"Choose a day".into(),
				today,
				Vec::new(),
				true,
				today,
				FirstDayOfWeek::Sunday,
				open,
				shown,
				Pick::Anchor(selected),
			)
		}
		let mut dom = VirtualDom::new(picker);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let (_, cell) = html.split_once("aria-label=\"19, ").unwrap();
		let (cell, _) = cell.split_once("</button>").unwrap();
		assert_eq!(cell.matches("class=\"month-holiday-icon\"").count(), 1);
		assert!(cell.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
		assert!(cell.contains("<strong>Juneteenth National Independence Day</strong>"));
		assert!(cell.contains("<strong>Father’s Day</strong>"));
		assert!(cell.contains("<small>Federal holiday</small>"));
		assert!(cell.contains("<small>Cultural holiday</small>"));
	}

	#[test]
	fn separated_events_explicitly_reset_every_corner() {
		let joined = joined_corners(calendar::layout::Joined {
			top_left: true,
			bottom_right: true,
			..Default::default()
		});
		assert_eq!(
			joined,
			format!(
				"--event-corners:0px {}px 0px {}px;",
				look::EVENT_RADIUS,
				look::EVENT_RADIUS
			)
		);
		let separated = joined_corners(calendar::layout::Joined::default());
		let radius = format!("{}px", look::EVENT_RADIUS);
		assert_eq!(
			separated,
			format!("--event-corners:{};", [radius.as_str(); 4].join(" "))
		);
	}

	#[test]
	fn a_short_trip_keeps_its_corners_but_drops_its_words() {
		let trip = day::TravelBox {
			block: 0,
			event_id: "standup".into(),
			label: "2 min walk".into(),
			minutes: 2,
			anchor_min: 9 * 60,
			time_block: false,
		};
		assert_eq!(travel_height(&trip, 1.0), look::TRAVEL_MIN_HEIGHT);
		assert!(travel_height(&trip, 1.0) < look::TRAVEL_LABEL_HEIGHT);
		let placed = calendar::layout::Stacked::beside(calendar::layout::Packed {
			column: 0,
			columns: 1,
			column_span: 1,
		});
		let style = travel_style(
			&trip,
			placed,
			calendar::layout::Joined::default(),
			calendar::colors::TRAVEL,
		);
		assert!(
			style.contains(&format!("height:min(max({}px, ", look::TRAVEL_MIN_HEIGHT)),
			"{style}"
		);

		// Zoomed in far enough, the same trip has room for its words.
		assert!(travel_height(&trip, 8.0) >= look::TRAVEL_LABEL_HEIGHT);
		// Without a time yet it keeps the height its words need.
		let unknown = day::TravelBox { minutes: 0, ..trip };
		assert_eq!(travel_height(&unknown, 1.0), look::TRAVEL_LABEL_HEIGHT);
	}

	#[test]
	fn the_log_sheet_merges_sync_and_google_entries_newest_first() {
		let at = chrono::Local
			.with_ymd_and_hms(2026, 11, 18, 9, 0, 0)
			.unwrap();
		let sync = zenosyne_core::database_sync::LogEntry {
			sequence: 7,
			at,
			text: "Database synced".into(),
		};
		let google = calendar::operations::LogEntry {
			sequence: 3,
			at: at + chrono::Duration::seconds(10),
			text: "Saved task".into(),
			failed: false,
		};
		let entries = merged_log(vec![sync], vec![google]);
		assert_eq!(entries.len(), 2);
		assert_eq!((&*entries[0].1, &*entries[0].3), ("Saved task", "google-3"));
		assert_eq!(
			(&*entries[1].1, &*entries[1].3),
			("Database synced", "sync-7")
		);
	}

	#[test]
	fn event_links_and_deadline_chips_open_the_original_task() {
		let mut snapshot = calendar::sample_snapshot();
		let mut task = snapshot.events.remove(0);
		task.id = "task:linked".into();
		task.details.task_data = Some(zenosyne_core::task_db::TaskData {
			id: 42,
			metadata: tb::Metadata {
				deadline: Some(calendar::deadline::Deadline {
					date: snapshot.day.succ_opt().unwrap(),
					time: None,
					each: None,
				}),
				..Default::default()
			},
		});
		snapshot.events = vec![task.clone()];
		let marker = calendar::deadline::marker(&task).unwrap();
		for id in [&task.id, "42", &marker.id] {
			assert_eq!(linked_event(snapshot.clone(), id), Some(task.clone()));
		}
		assert_eq!(linked_event(snapshot, "deleted"), None);
	}

	fn fit(height: f32, when: &str) -> day_layout::Label {
		day_layout::label(
			"Title".into(),
			when,
			None,
			day_layout::EventKind::Plain,
			height,
			None,
		)
	}

	#[test]
	fn a_short_event_has_room_for_its_title_only() {
		let text = fit(15.0, "9 – 9:15");
		assert_eq!((text.top, text.title_lines), (0.0, 1));
		assert!(text.times.is_empty());
		assert!(fit(30.0, "9 – 9:30").times.is_empty());
	}

	#[test]
	fn a_tall_event_gives_what_its_time_leaves_to_the_title() {
		let text = fit(60.0, "9 – 10");
		assert_eq!(text.times.len(), 1);
		assert_eq!(text.title_lines, 2);
	}

	#[test]
	fn a_sleep_block_keeps_both_of_its_time_lines_when_they_fit() {
		assert_eq!(fit(64.0, "Bed 23:00\nUp 7:00").times.len(), 2);
		assert_eq!(fit(40.0, "Bed 23:00\nUp 7:00").times.len(), 1);
	}
}

#[cfg(test)]
mod sheet_tests {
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
			4,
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
		assert_eq!(html.matches(">Done<").count(), 2, "{html}");
		assert_eq!(html.matches(">Edit<").count(), 6, "{html}");
		assert_eq!(
			html.matches("class=\"timeline-controls\"").count(),
			6,
			"{html}"
		);
		assert!(!html.contains("event-check"), "{html}");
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
			let event =
				|id: &str, title: &str, start, end| Event::new(id, "work", title, start, end);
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
		assert!(html.contains("timeline-primary task-primary"), "{html}");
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
			4,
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
}

//! The calendar scope: cache selection, day models and independently rendered surfaces.
use super::authentication::CalendarUnavailable;
use super::calendar_state::{CalendarEffects, DayData, use_day_data};
use super::*;
use crate::back::Back;
use zenosyne_core::footer;
use zenosyne_core::more_menu::Shape;
use zenosyne_core::quick_menu as menu;

#[component]
pub(super) fn Workspace() -> Element {
	let data = use_day_data();
	use_context_provider(|| data);
	warnings::Issues::provide();
	#[cfg(target_os = "android")]
	let shared = rsx! {
		super::share::SharedCreateSheet {}
		super::shortcut::LauncherShortcuts {}
	};
	#[cfg(not(target_os = "android"))]
	let shared = rsx! {};
	rsx! {
		navigation::Topbar {}
		navigation::SelectionLifetime {}
		navigation::PageHistory {}
		IssueTracker {}
		CalendarEffects {}
		sleep_controls::SleepStatus {}
		PageContent {}
		PanelFooter {}
		sheets::CalendarSheets {}
		sheets::AuxiliarySheets {}
		sheets::LogSheet { Warnings {} }
		sheets::ViewSheet {}
		tilt_menu::Choices {}
		{shared}
	}
}

#[component]
pub(super) fn PageContent() -> Element {
	let Navigation {
		page, life_page, ..
	} = use_context::<Navigation>();
	let Session { config, .. } = use_context::<Session>();
	rsx! {
		if page() == Page::Settings {
			settings::SettingsPage {}
		} else if page() == Page::Life {
			crate::life::LifePage { config, page: life_page }
		} else if page() == Page::ScreenTime {
			crate::screen_time::ScreenTimePage { config }
		} else if page() == Page::Food {
			crate::food::FoodPage { config }
		} else if page() == Page::Fitness {
			crate::fitness::FitnessPage { config }
		} else if page() == Page::Strength {
			PlaceholderPage { page: menu::Page::Strength }
		} else if page() == Page::Flow {
			PlaceholderPage { page: menu::Page::Flow }
		} else if page() == Page::Dashboards {
			crate::dashboards::DashboardsPage {}
		} else if page() == Page::Measurements {
			crate::measurements::MeasurementsPage {}
		} else if page() == Page::Notes {
			notes::NotesPage { store: use_context::<notes::NotesStore>() }
		} else if page() == Page::People {
			PeopleScreen {}
		} else {
			DayScreen {}
		}
	}
}

/// A screen that does not have its own page yet.
#[component]
fn PlaceholderPage(page: menu::Page) -> Element {
	// It has no days yet, so what it shows is always today's.
	let today = zenosyne_core::clock::now().date_naive();
	rsx! {
		main { key: "{page.slug()}", class: "placeholder-page", aria_label: page.label(),
			{crate::page_title::view(page, page.day_title(today, today))}
			p { "placeholder" }
		}
	}
}

/// The People page, with the sign-in its problems offer.
#[component]
fn PeopleScreen() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Auth {
		connect_google,
		connecting,
		..
	} = use_context::<Auth>();
	let settings = use_memo(move || config.read().calendar.clone());
	rsx! {
		people::PeoplePage {
			store: use_context::<Signal<people::Store>>(),
			settings: settings(),
			connecting,
			on_reconnect: move |()| {
				connect_google.call(settings());
			},
		}
	}
}

#[component]
pub(super) fn HeaderActions() -> Element {
	let Session { mut revision, .. } = use_context::<Session>();
	let Panels {
		mut show_actions,
		mut view_sheet,
		..
	} = use_context::<Panels>();
	let Selection { search_state, .. } = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		loaded: data,
		..
	} = use_context::<DayData>();
	let begin_alarm = navigation::use_begin_alarm();
	let pending = matches!(*data.state().read(), UseResourceState::Pending);
	let searching = search_state.read().is_modified();
	// View (Calendars and Filter) and Actions, beside the picker.
	let view_lit = view_sheet().is_some() || searching;
	let can_place_alarm = snapshot_memo.read().is_some();

	rsx! {
		button {
			class: if view_lit { "btn primary" } else { "btn" },
			aria_expanded: view_sheet().is_some().to_string(),
			onclick: move |_| {
				show_actions.set(false);
				view_sheet.set(Some(ViewTab::Calendars));
			},
			"View"
		}
		div { class: "month-anchor",
			button {
				class: if show_actions() { "btn primary" } else { "btn" },
				aria_expanded: show_actions().to_string(),
				onclick: move |_| show_actions.set(!show_actions()),
				"Actions"
			}
			if show_actions() {
				Back { undo: move |()| show_actions.set(false) }
				div { class: "month-dismiss", onclick: move |_| show_actions.set(false) }
				div { class: "actions-menu", role: "menu", aria_label: "Actions",
					button {
						class: "btn",
						disabled: pending || !signed_in(),
						onclick: move |_| {
							show_actions.set(false);
							revision.set(revision() + 1);
						},
						if pending { "Syncing…" } else { "Sync now" }
					}
					button { class: "btn", disabled: !can_place_alarm,
						onclick: move |_| begin_alarm.call(()), "Set alarm"
					}
				}
			}
		}
	}
}

#[component]
pub(super) fn DayHeader() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Navigation {
		current_day,
		mut page,
		month_open,
		month_shown,
		scrolled,
		follow_today,
		pending_open,
		..
	} = use_context::<Navigation>();
	let crate::food::Opening(mut food_day) = use_context();
	let Selection { selected_block, .. } = use_context::<Selection>();
	let day_nav = DayNav {
		current_day,
		selected_block,
		scrolled,
		follow_today,
		pending_open,
	};
	let settings = config.read().calendar.clone();
	let selected_day = current_day();
	let today = day::today(&settings);
	// The day's picker is labelled with the day in view, and is the way to
	// move between days.
	// Tasks shows only its lists, never the day.
	if page() == Page::Tasks {
		return rsx! {};
	}

	rsx! {
		div { class: "day-header",
			div { class: "day-controls compact-controls",
				{month_picker(
					DateButton::Day.label(selected_day, selected_day),
					selected_day,
					Vec::new(),
					selected_day == today,
					today,
					settings.first_day_of_week,
					month_open,
					month_shown,
					Pick::Day(day_nav),
				)}
				{day_steps(selected_day, today, day_nav)}
				HeaderActions {}
			}
			if page() == Page::Do {
				crate::food::DayFood {
					config,
					date: selected_day,
					on_open: move |date| {
						food_day.set(Some(date));
						page.set(Page::Food);
					},
				}
			}
		}
	}
}
#[component]
pub(super) fn DayBody() -> Element {
	let Session {
		config,
		mut revision,
		..
	} = use_context::<Session>();
	let Navigation {
		page,
		task_tab,
		current_day,
		mut scrolled,
		follow_today,
		pending_open,
		..
	} = use_context::<Navigation>();
	let Selection {
		selected_block,
		editing,
		search_state,
		calendar_zoom,
		..
	} = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		display,
		loaded: data,
		..
	} = use_context::<DayData>();
	let settings = config.read().calendar.clone();
	let notes_store = use_context::<notes::NotesStore>();
	let habits::EventNames(habit_names) = use_context();
	let selected_day = current_day();
	let swipable = page() == Page::Do;
	let previous = selected_day.pred_opt().unwrap_or(selected_day);
	let next = selected_day.succ_opt().unwrap_or(selected_day);
	let cache = calendar_data::use_swipe_cache(
		if swipable {
			vec![previous, selected_day, next]
		} else {
			Vec::new()
		},
		settings.day_start_hour(),
		revision,
	);
	let cached = cache.read();
	let search = search_state.read();
	let config_read = config.read();
	let names = habit_names.read();
	let notes = notes_store.library.read();
	let marks = crate::Marks {
		notes: &notes,
		habits: &names,
		travel: &config_read.travel,
	};
	let cached_day = |date| {
		let mut snapshot =
			calendar_data::swipe_snapshot(cached.as_ref()?.as_ref(), &[date])?.clone();
		snapshot.day = date;
		for event in &mut snapshot.events {
			names.name_event(event);
		}
		Some(snapshot)
	};
	let snapshot = snapshot_memo().or_else(|| swipable.then(|| cached_day(selected_day)).flatten());
	let (mut model, mut travel) = display();
	let display_day = |snapshot: &calendar::Snapshot| {
		let model = day::build_model(
			&day::filter_snapshot(snapshot, &search, &settings),
			&settings,
		);
		let travel = if search.is_modified() {
			Vec::new()
		} else {
			day::travel_boxes(&model, &config_read.travel)
		};
		(model, travel)
	};
	if model.is_none()
		&& let Some(snapshot) = &snapshot
	{
		let (local_model, local_travel) = display_day(snapshot);
		model = Some(local_model);
		travel = local_travel;
	}
	let time_format = config.read().appearance.time_format;
	let failure = data
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().err())
		.cloned();
	let fetch_error = failure.as_ref().and_then(calendar_data::LoadError::shown);
	// With nothing loaded yet, a retry on its way is still loading.
	let pending = matches!(*data.state().read(), UseResourceState::Pending)
		|| failure.is_some_and(|failure| failure.quiet);

	let SleepControl {
		sleep_busy,
		press_sleep,
		..
	} = use_context::<SleepControl>();
	let sleep_timer = SleepTimer {
		busy: sleep_busy(),
		press: press_sleep,
	};
	match &model {
		Some(model) => {
			// Tasks shows only its lists, with no grid beside them.
			let lists = (page() == Page::Tasks)
				.then_some(snapshot.as_ref())
				.flatten()
				.map(|snapshot| {
					task_list(task_tab(), snapshot, config, signed_in(), revision, editing)
				});
			let tasks_only = lists.is_some();
			let view = if tasks_only { "tasks" } else { "calendar" };
			let event_palette = style::EventPalette::new(&config_read.appearance);
			let current = timeline(
				model,
				&travel,
				&settings,
				&event_palette,
				marks,
				time_format,
				selected_block,
				editing,
				sleep_timer,
				calendar_zoom(),
				&search,
				false,
			);
			let render_preview = |date| {
				let Some(snapshot) = cached_day(date).or_else(|| {
					snapshot.as_ref().map(|snapshot| calendar::Snapshot {
						day: date,
						events: Vec::new(),
						..snapshot.clone()
					})
				}) else {
					return rsx! {};
				};
				let (model, travel) = display_day(&snapshot);
				timeline(
					&model,
					&travel,
					&settings,
					&event_palette,
					marks,
					time_format,
					selected_block,
					editing,
					sleep_timer,
					calendar_zoom(),
					&search,
					true,
				)
			};
			let content = if swipable {
				rsx! {
					calendar_gestures::SwipePages { swipe_key: selected_day.to_string(), previous: render_preview(previous), next: render_preview(next), {current} }
				}
			} else {
				current
			};
			let day_nav = DayNav {
				current_day,
				selected_block,
				scrolled,
				follow_today,
				pending_open,
			};
			rsx! {
				div { class: "day-body", "data-view": view,
					if let Some(lists) = lists {
						aside { id: "tasks-pane", class: "sidebar", aria_label: "Tasks",
							div { class: "sidebar-scroll", {lists} }
						}
					}
					if !tasks_only {
						{content}
					}
					if let Some(snapshot) = snapshot.as_ref().filter(|_| !tasks_only) {
						calendar_gestures::Gestures {
							context: EditContext::new(&config.read(), snapshot),
							zoom: calendar_zoom,
							on_saved: move |_| revision.set(revision() + 1),
							on_swipe: move |swipe: calendar_gestures::Swipe| {
								if *page.peek() != Page::Do || swipe.swipe_key != current_day.peek().to_string() {
									return;
								}
								let date = if swipe.forward { next } else { previous };
								day_nav.go_to(date, date == day::today(&config.peek().calendar));
								scrolled.set(true);
							},
						}
					}
				}
			}
		}
		None => rsx! { CalendarUnavailable { pending, fetch_error } },
	}
}
/// Follows the calendar's failures and notices for the footer and the log.
#[component]
fn IssueTracker() -> Element {
	let Auth { connect_error, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		loaded: data,
		..
	} = use_context::<DayData>();
	let fetch_error = data
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().err())
		.and_then(calendar_data::LoadError::shown);
	let notice = snapshot_memo
		.read()
		.as_ref()
		.and_then(|snapshot| snapshot.notice.clone());
	rsx! {
		warnings::IssueTracker {
			sync_error: fetch_error,
			connect_error: connect_error(),
			notice,
		}
	}
}

/// The failures and notices at the top of the log, with their remedies.
#[component]
fn Warnings() -> Element {
	let Session {
		config,
		mut revision,
		..
	} = use_context::<Session>();
	let Auth {
		connect_google,
		connecting,
		..
	} = use_context::<Auth>();
	let DayData { loaded: data, .. } = use_context::<DayData>();
	let SyncState { google_outage, .. } = use_context::<SyncState>();
	let pending = matches!(*data.state().read(), UseResourceState::Pending);
	// Not yet an error: see `calendar_data::LoadError::quiet`.
	let retrying = {
		let outage = google_outage.read();
		outage.ongoing() && !outage.reportable(zenosyne_core::clock::now())
	};
	rsx! {
		if retrying {
			p { class: "log-entry hint", role: "status",
				"Can't reach Google right now. Trying again shortly; what was loaded stays."
			}
		}
		warnings::IssueList {
			pending,
			connecting: connecting(),
			on_retry: move |_| revision.set(revision() + 1),
			on_connect: move |_| connect_google.call(config.read().calendar.clone()),
		}
	}
}
#[component]
pub(super) fn DayScreen() -> Element {
	let Session {
		config, revision, ..
	} = use_context::<Session>();
	let Navigation {
		current_day,
		page,
		plan_view,
		plan_days,
		plan_anchor,
		scrolled,
		plan_scrolled,
		follow_today,
		mut pending_open,
		..
	} = use_context::<Navigation>();
	let Panels {
		mut agenda_filter,
		mut show_create,
		mut create_capture,
		mut show_agenda,
		mut create_range,
		..
	} = use_context::<Panels>();
	let Selection {
		mut selected_block,
		mut editing,
		mut draft_range,
		search_state,
		calendar_zoom,
		..
	} = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		loaded,
		..
	} = use_context::<DayData>();
	let day_nav = DayNav {
		current_day,
		selected_block,
		scrolled,
		follow_today,
		pending_open,
	};
	let settings = config.read().calendar.clone();
	let today = day::today(&settings);
	let snapshot = snapshot_memo();
	let time_format = config.read().appearance.time_format;
	let range_page = (page() == Page::Plan).then(|| {
		rsx! {
			schedule::Planner {
				config,
				zoom: calendar_zoom,
				settings: settings.clone(),
				view: plan_view,
				count: plan_days,
				anchor: plan_anchor,
				scrolled_for: plan_scrolled,
				today,
				revision,
				time_format,
				search: search_state.read().clone(),
				header_actions: rsx! { HeaderActions {} },
				on_day: move |day| day_nav.show(day, day == day::today(&config.peek().calendar)),
				on_block: move |event: Event| {
					let day = day::event_day(&event, &config.peek().calendar);
					day_nav.show(day, day == day::today(&config.peek().calendar));
					selected_block.set(Some(event.id));
				},
				on_open: move |event: Event| {
					let day = day::event_day(&event, &config.peek().calendar);
					day_nav.show(day, day == day::today(&config.peek().calendar));
					pending_open.set(Some(PendingOpen::Linked(event.id)));
				},
			}
		}
	});
	rsx! {
			if page() == Page::Habits {
				habits::HabitsScreen {
					today: zenosyne_core::clock::now().date_naive(),
					time_format,
					settings: settings.clone(),
					projects: config.read().projects.clone(),
					signed_in: signed_in(),
					revision,
					schedule: habits::DaySchedule {
						date: current_day(),
						events: snapshot.map(|snapshot| snapshot.events).unwrap_or_default(),
						covered: loaded.read().as_ref().is_some_and(|result| {
							result.as_ref().is_ok_and(|(_, snapshot)| snapshot.day == current_day())
						}),
					},
					on_pick_day: move |day| day_nav.show(day, day == day::today(&config.peek().calendar)),
					on_open_event: move |event| editing.set(Some(event)),
					on_show_calendar: move |filter| {
						agenda_filter.set(Some(filter));
						show_agenda.set(true);
					},
				}
			} else if let Some(range_page) = range_page {
				{range_page}
			} else {
				DayHeader {}
				DayBody {}
			}
			alarms::PlacementControls { config }
			calendar_gestures::RangeControls {
				on_confirm: move |range| {
					create_capture.set(crate::ai_input::Capture::Manual);
					create_range.set(Some(range));
					draft_range.set(None);
					show_create.set(true);
				},
			}
	}
}

/// What the background work says at the foot of every page. Work briefly
/// replaces Logs, then an error waiting in the log, or Logs itself, comes back.
fn activity_label(
	saving: bool,
	loading: bool,
	syncing: bool,
	retrying: bool,
	error: bool,
) -> &'static str {
	if saving {
		footer::SAVING_LABEL
	} else if loading {
		footer::LOADING_LABEL
	} else if syncing {
		footer::SYNCING_LABEL
	} else if retrying {
		footer::RETRYING_LABEL
	} else if error {
		footer::ERROR_LABEL
	} else {
		footer::LOGS_LABEL
	}
}

/// Logs is tinted when a failed line newer than `seen` is waiting and the
/// log itself is closed.
fn logs_tinted(open: bool, log: &[calendar::operations::LogEntry], seen: u64) -> bool {
	!open
		&& log
			.iter()
			.any(|entry| entry.failed && entry.sequence > seen)
}

/// While the log is open, the newest failure in it has been looked at.
fn failure_seen(open: bool, log: &[calendar::operations::LogEntry], seen: u64) -> Option<u64> {
	if !open {
		return None;
	}
	let latest = log
		.iter()
		.filter(|entry| entry.failed)
		.map(|entry| entry.sequence)
		.max()
		.unwrap_or(0);
	(latest > seen).then_some(latest)
}

fn activity_class(busy: bool, attention: bool, unseen_error: bool) -> &'static str {
	match (busy, attention, unseen_error) {
		(true, _, true) => "panel-activity busy error",
		(true, _, false) => "panel-activity busy",
		(false, true, true) => "panel-activity attention error",
		(false, true, false) => "panel-activity attention",
		(false, false, true) => "panel-activity error",
		(false, false, false) => "panel-activity",
	}
}

/// The foot of every page, as on the desktop: three wide buttons, and a quick
/// menu's button between each two. One of them usually says what is happening in
/// the background, or Logs when nothing is.
/// Choosing a time or an alarm's minute brings a bar of its own, which takes
/// the footer's place.
#[component]
pub(super) fn PanelFooter() -> Element {
	let SyncState {
		google_sending,
		google_log,
		database_sync_status,
		database_unsent,
		mut seen_log_failure,
		google_outage,
		..
	} = use_context::<SyncState>();
	let Panels { show_log, .. } = use_context::<Panels>();
	let Selection {
		alarm_placement,
		draft_range,
		..
	} = use_context::<Selection>();
	let DayData {
		snapshot: snapshot_memo,
		loaded: data,
		..
	} = use_context::<DayData>();
	// Opening the log, from this button or from More, clears the tint. A
	// failure that arrives while the log is already open is on show, so it
	// does not tint the button after the log closes.
	use_effect(move || {
		if let Some(seen) = failure_seen(show_log(), &google_log(), seen_log_failure()) {
			seen_log_failure.set(seen);
		}
	});
	if alarm_placement().is_some() || draft_range().is_some() {
		return rsx! {};
	}
	let loading = matches!(*data.state().read(), UseResourceState::Pending);
	let sending = google_sending();
	let unsent = database_unsent();
	let database_waiting =
		unsent > 0 && zenosyne_core::database_sync::waiting_status(&database_sync_status());
	let syncing = unsent > 0 && !database_waiting;
	let retrying = database_waiting || google_outage.read().ongoing();
	let error = use_context::<warnings::Issues>().has_any();
	let attention = error;
	let label = activity_label(sending > 0, loading, syncing, retrying, error);
	let busy = sending > 0 || loading || syncing || retrying;
	let unseen_error = logs_tinted(show_log(), &google_log(), seen_log_failure());
	let can_create = snapshot_memo.read().is_some();
	let activity = bottom_bar::Activity {
		label,
		class: activity_class(busy, attention, unseen_error),
	};

	rsx! {
		bottom_bar::BottomBar { activity, can_create }
		quick_menu::QuickMenus { can_create }
	}
}

/// One of the footer's pictures, in the ink its `kind` picks out in the
/// stylesheet. The hand is filled in, the way an emoji's is.
pub(crate) fn footer_picture(kind: &'static str, picture: &'static [Shape]) -> Element {
	let palm = (kind == "manual").then(|| {
		let points = footer::outline(footer::MANUAL_PALM).into_iter().enumerate();
		let mut d: String = points
			.map(|(index, (x, y))| format!("{}{x} {y} ", if index == 0 { "M" } else { "L" }))
			.collect();
		d.push('Z');
		d
	});
	rsx! {
		svg {
			class: "panel-footer-icon {kind}", width: "20", height: "20", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			if let Some(d) = palm {
				path { class: "panel-footer-fill", d, stroke: "none" }
			}
			for shape in picture {
				path { d: crate::more::svg_path(*shape) }
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::activity_label;
	use zenosyne_core::calendar::operations::LogEntry;

	#[test]
	fn the_footer_says_logs_unless_work_is_under_way() {
		assert_eq!(activity_label(false, false, false, false, false), "Logs");
		assert_eq!(
			activity_label(false, true, false, false, false),
			"Loading..."
		);
		assert_eq!(activity_label(true, true, false, false, false), "Saving...");
		assert_eq!(
			activity_label(false, false, true, false, false),
			"Syncing..."
		);
		assert_eq!(
			activity_label(false, false, false, true, false),
			"Retrying..."
		);
	}

	#[test]
	fn the_footer_says_error_when_idle_with_an_issue() {
		assert_eq!(activity_label(false, false, false, false, true), "Error");
		assert_eq!(
			activity_label(false, true, false, false, true),
			"Loading..."
		);
		assert_eq!(activity_label(true, false, false, false, true), "Saving...");
	}

	#[test]
	fn placeholder_page_centers_placeholder_text() {
		use dioxus::prelude::*;
		use zenosyne_core::quick_menu::Page;
		fn app(page: Page) -> Element {
			rsx! { super::PlaceholderPage { page } }
		}
		for (page, label) in [(Page::Strength, "Strength"), (Page::Flow, "Flow")] {
			let mut dom = VirtualDom::new_with_props(app, page);
			dom.rebuild_in_place();
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(&format!("aria-label=\"{label}\"")), "{html}");
			assert!(html.contains("class=\"placeholder-page\""), "{html}");
			assert!(
				html.contains(&format!("</svg>Today&#39;s {label}</h2>")),
				"{html}"
			);
			assert!(html.contains(">placeholder<"), "{html}");
		}
	}

	fn failed(sequence: u64) -> LogEntry {
		LogEntry {
			sequence,
			at: chrono::Local::now(),
			text: "Save refused".into(),
			failed: true,
		}
	}

	#[test]
	fn a_failed_log_line_tints_logs_until_the_log_is_opened() {
		let log = vec![failed(3)];
		assert!(super::logs_tinted(false, &log, 0));
		assert!(!super::logs_tinted(true, &log, 0));
		assert_eq!(super::failure_seen(false, &log, 0), None);
		assert_eq!(super::failure_seen(true, &log, 0), Some(3));
		assert!(!super::logs_tinted(false, &log, 3));
		assert_eq!(super::failure_seen(true, &log, 3), None);

		let later = vec![failed(3), failed(4)];
		assert!(super::logs_tinted(false, &later, 3));
		assert_eq!(super::failure_seen(true, &later, 3), Some(4));
		assert_eq!(
			super::activity_class(false, false, true),
			"panel-activity error"
		);
		assert_eq!(super::activity_class(false, false, false), "panel-activity");
	}
}

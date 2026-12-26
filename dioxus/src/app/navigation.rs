//! Page navigation and the transient selections shared by calendar surfaces.
use super::*;
use crate::back::Back;
use zenosyne_core::theme::plan_layout::SWITCH_INTERVAL_LABEL;
#[derive(Clone, Copy)]
pub(super) struct Navigation {
	pub current_day: Signal<NaiveDate>,
	pub page: Signal<Page>,
	last_agenda_or_tasks: Signal<Page>,
	pub plan_view: Signal<PlanView>,
	pub plan_days: Signal<u8>,
	pub task_tab: Signal<TaskTab>,
	pub life_page: Signal<zenosyne_core::life::Page>,
	pub plan_menu_open: Signal<bool>,
	pub plan_anchor: Signal<NaiveDate>,
	pub month_open: Signal<bool>,
	pub month_shown: Signal<NaiveDate>,
	pub scrolled: Signal<bool>,
	/// The planner's period whose timeline has been put in place.
	pub plan_scrolled: Signal<Option<schedule::Period>>,
	pub follow_today: Signal<bool>,
	pub pending_open: Signal<Option<String>>,
}

impl Navigation {
	/// Opens a period of the planner, as its menu does.
	pub(super) fn select_plan(self, view: PlanView) {
		self.plan_nav().choose(view);
	}

	fn plan_nav(self) -> PlanNav {
		PlanNav {
			page: self.page,
			view: self.plan_view,
			menu_open: self.plan_menu_open,
			plan_anchor: self.plan_anchor,
			current_day: self.current_day,
		}
	}

	pub(super) fn select_page(mut self, page: Page) {
		if matches!(page, Page::Do | Page::Tasks) {
			self.last_agenda_or_tasks.set(page);
		}
		self.page.set(page);
	}
}
#[derive(Clone, Copy)]
pub(super) struct Panels {
	pub show_actions: Signal<bool>,
	pub view_sheet: Signal<Option<ViewTab>>,
	pub agenda_filter: Signal<Option<habits::CalendarFilter>>,
	pub show_notes: Signal<bool>,
	pub show_create: Signal<bool>,
	/// How the open creation sheet takes the item in. Manual entry has no
	/// source menu; anything else opens on the multimedia menu.
	pub create_capture: Signal<crate::ai_input::Capture>,
	/// The tab a launcher shortcut asked the creation sheet to open on.
	pub create_kind: Signal<Option<create::Kind>>,
	/// Whether the open creation sheet starts its capture by itself, as the
	/// quick menu asks: recording, or opening the camera or the file picker.
	pub create_started: Signal<bool>,
	pub show_agenda: Signal<bool>,
	pub show_scratch: Signal<Option<scratch::Page>>,
	pub show_more: Signal<bool>,
	pub show_me: Signal<bool>,
	pub show_people: Signal<bool>,
	pub show_clock: Signal<bool>,
	pub show_travel: Signal<bool>,
	pub show_log: Signal<bool>,
	pub show_about: Signal<bool>,
	pub note_opening: Signal<Option<String>>,
	pub create_range: Signal<Option<calendar_gestures::TimeRange>>,
}
#[derive(Clone, Copy)]
pub(super) struct Selection {
	pub selected_block: Signal<Option<String>>,
	/// The block whose focus page is open.
	pub focused_block: Signal<Option<String>>,
	pub editing: Signal<Option<Event>>,
	pub block_writing: Signal<bool>,
	pub alarm_placement: Signal<Option<chrono::NaiveDateTime>>,
	pub draft_range: Signal<Option<calendar_gestures::TimeRange>>,
	pub search_state: Signal<Search>,
	pub calendar_zoom: Signal<f32>,
}

pub(super) fn use_navigation(config: Signal<zenosyne_core::config::Config>) -> Navigation {
	let current_day = use_signal(|| day::today(&config.peek().calendar));
	let page = use_signal(|| Page::Do);
	let last_agenda_or_tasks = use_signal(|| Page::Do);
	let plan_view = use_signal(|| PlanView::MultiDay);
	let plan_days = use_signal(|| 3);
	let task_tab = use_signal(|| TaskTab::Overdue);
	let life_page = use_signal(Default::default);
	let plan_menu_open = use_signal(|| false);
	let plan_anchor = use_signal(|| *current_day.peek());
	let month_open = use_signal(|| false);
	let month_shown = use_signal(|| calendar::first_of_month(*current_day.peek()));
	let scrolled = use_signal(|| false);
	let plan_scrolled = use_signal(|| None);
	let follow_today = use_signal(|| true);
	let pending_open = use_signal(|| None::<String>);
	Navigation {
		current_day,
		page,
		last_agenda_or_tasks,
		plan_view,
		plan_days,
		task_tab,
		life_page,
		plan_menu_open,
		plan_anchor,
		month_open,
		month_shown,
		scrolled,
		plan_scrolled,
		follow_today,
		pending_open,
	}
}

pub(super) fn use_panels() -> Panels {
	let show_actions = use_signal(|| false);
	let view_sheet = use_signal(|| None::<ViewTab>);
	let agenda_filter = use_signal(|| None::<habits::CalendarFilter>);
	let show_notes = use_signal(|| false);
	let show_create = use_signal(|| false);
	let create_capture = use_signal(crate::ai_input::Capture::default);
	let create_kind = use_signal(|| None::<create::Kind>);
	let create_started = use_signal(|| false);
	let show_agenda = use_signal(|| false);
	let show_scratch = use_signal(|| None::<scratch::Page>);
	let show_more = use_signal(|| false);
	let show_me = use_signal(|| false);
	let show_people = use_signal(|| false);
	let show_clock = use_signal(|| false);
	let show_travel = use_signal(|| false);
	let show_log = use_signal(|| false);
	let show_about = use_signal(|| false);
	let note_opening = use_signal(|| None::<String>);
	let create_range = use_signal(|| None::<calendar_gestures::TimeRange>);
	use_context_provider(|| notes::NoteOpening(note_opening));
	use_context_provider(|| crate::me::Showing(show_me));
	Panels {
		show_actions,
		view_sheet,
		agenda_filter,
		show_notes,
		show_create,
		create_capture,
		create_kind,
		create_started,
		show_agenda,
		show_scratch,
		show_more,
		show_me,
		show_people,
		show_clock,
		show_travel,
		show_log,
		show_about,
		note_opening,
		create_range,
	}
}

pub(super) fn use_selection() -> Selection {
	let selected_block = use_signal(|| None::<String>);
	let focused_block = use_signal(|| None::<String>);
	let editing = use_signal(|| None::<Event>);
	let block_writing = use_signal(|| false);
	let alarm_placement = use_signal(|| None::<chrono::NaiveDateTime>);
	let draft_range = use_signal(|| None::<calendar_gestures::TimeRange>);
	let search_state = use_signal(Search::default);
	let calendar_zoom = use_signal(|| 1.0f32);
	use_effect(move || calendar_gestures::sync_zoom(calendar_zoom()));
	use_context_provider(|| alarms::Placement(alarm_placement));
	use_context_provider(|| calendar_gestures::DraftRange(draft_range));
	Selection {
		selected_block,
		focused_block,
		editing,
		block_writing,
		alarm_placement,
		draft_range,
		search_state,
		calendar_zoom,
	}
}

#[component]
pub(super) fn SelectionLifetime() -> Element {
	let Navigation {
		current_day,
		page,
		plan_view,
		..
	} = use_context::<Navigation>();
	let Selection {
		mut alarm_placement,
		mut draft_range,
		..
	} = use_context::<Selection>();
	use_effect(move || {
		if page() != Page::Do && !(page() == Page::Plan && plan_view() == PlanView::MultiDay) {
			alarm_placement.set(None);
		}
	});
	// A range belongs to the grid it was drawn on.
	use_effect(move || {
		let _ = (page(), plan_view(), current_day());
		draft_range.set(None);
	});
	rsx! {}
}

/// Adds `page` to the pages that led to it. Agenda is where the app opens, so
/// everything before it is forgotten there.
fn visit(trail: &mut Vec<Page>, page: Page) {
	if page == Page::Do {
		trail.clear();
	} else {
		trail.retain(|visited| *visited != page);
		trail.push(page);
	}
}

/// Back on a page with nothing open over it returns to the page before it, and
/// in the end to today's agenda. Only from there does it leave the app.
#[component]
pub(super) fn PageHistory() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let navigation = use_context::<Navigation>();
	let Navigation {
		current_day,
		page,
		scrolled,
		follow_today,
		pending_open,
		..
	} = navigation;
	let Selection { selected_block, .. } = use_context::<Selection>();
	let mut trail = use_hook(|| CopyValue::new(Vec::<Page>::new()));
	// The page is turned to in many ways, and all of them end up here.
	use_effect(move || visit(&mut trail.write(), page()));
	let today = config.with(|config| day::today(&config.calendar));
	let away = page() != Page::Do || current_day() != today;
	rsx! {
		if away {
			Back {
				under: true,
				undo: move |()| {
					if *page.peek() == Page::Do {
						DayNav { current_day, selected_block, scrolled, follow_today, pending_open }
							.go_to(day::today(&config.peek().calendar), true);
					} else {
						let before = trail.peek().iter().rev().nth(1).copied();
						trail.write().pop();
						navigation.select_page(before.unwrap_or(Page::Do));
					}
				},
			}
		}
	}
}

#[component]
pub(super) fn Topbar() -> Element {
	let navigation = use_context::<Navigation>();
	let Navigation {
		page,
		plan_view,
		task_tab,
		mut plan_menu_open,
		..
	} = navigation;
	let Panels {
		show_notes,
		show_scratch,
		mut show_more,
		mut show_clock,
		show_me,
		show_travel,
		show_log,
		show_about,
		..
	} = use_context::<Panels>();
	let mut open_settings = move || {
		show_more.set(false);
		show_clock.set(false);
		plan_menu_open.set(false);
		navigation.select_page(Page::Settings);
	};
	let plan_nav = navigation.plan_nav();
	let layout = plan_view().layout();
	let plan_active = plan_menu_open() || page() == Page::Plan;
	let more_active = show_more()
		|| matches!(page(), Page::Dashboards | Page::Measurements)
		|| show_notes()
		|| show_me()
		|| show_travel()
		|| show_log()
		|| show_about()
		|| show_scratch().is_some();
	let place = use_memo(move || {
		let page = page();
		let within = match page {
			Page::Plan => PlanView::ALL
				.iter()
				.position(|view| *view == plan_view())
				.unwrap_or_default(),
			Page::Tasks => TaskTab::ALL
				.iter()
				.position(|tab| *tab == task_tab())
				.unwrap_or_default(),
			_ => 0,
		};
		(page.place(), within)
	});
	crate::motion::use_page_slide(place);
	let task_tabs = (page() == Page::Tasks).then(|| {
		let shown = task_tab();
		let tabs = TaskTab::ALL.map(|tab| page_tabs::Tab {
			page: tab,
			label: tab.label(),
			icon: tab.icon(),
			dot: false,
		});
		let mut task_tab = task_tab;
		let pick = move |tab| {
			plan_menu_open.set(false);
			task_tab.set(tab);
		};
		// Keyed, so an explanation left open closes with its list.
		let info = rsx! {
			for tab in [shown] {
				settings::Info {
					key: "{tab.label()}",
					title: tab.label(),
					text: tab.explanation(),
				}
			}
		};
		let title = rsx! { h1 { "Tasks" } };
		rsx! {
			header { class: "page-tabs task-tabs",
				{page_tabs::view(title, "Task lists", tabs, shown, pick, info)}
			}
		}
	});
	let plan_menu = plan_menu_open().then(|| {
		rsx! {
			Back { undo: move |()| plan_menu_open.set(false) }
			div { class: "menu-dismiss", onclick: move |_| plan_menu_open.set(false) }
			div { class: "plan-menu", role: "menu", aria_label: "Plan",
				for view in PlanView::ALL {
					button {
						key: "{view.layout().label()}",
						class: "nav-tab nav-caption",
						role: "menuitemradio",
						aria_pressed: (plan_view() == view).to_string(),
						onclick: move |_| plan_nav.choose(view),
						{nav_icon(NavIcon::Plan(view.layout()))}
						"{view.layout().label()}"
					}
				}
			}
		}
	});

	// Tasks owns the list navigation beneath the bar.
	rsx! {
		header { class: "nav-card",
			div { class: "nav-row",
				AgendaTasks { class: "nav-tab nav-icon nav-agenda-tasks" }
				div { class: "plan-anchor",
					div { class: if plan_active { "plan-switch active" } else { "plan-switch" },
						button {
							class: "plan-main nav-caption",
							title: layout.label(),
							aria_label: layout.label(),
							aria_pressed: (page() == Page::Plan).to_string(),
							onclick: move |_| {
								show_clock.set(false);
								plan_nav.choose(plan_view());
							},
							{nav_icon(NavIcon::Plan(layout))}
							span { class: "plan-label", "{layout.label()}" }
						}
						button {
							class: "plan-toggle",
							title: SWITCH_INTERVAL_LABEL,
							aria_label: SWITCH_INTERVAL_LABEL,
							aria_expanded: plan_menu_open().to_string(),
							onclick: move |_| {
								show_clock.set(false);
								plan_menu_open.toggle();
							},
							"▾"
						}
					}
					{plan_menu}
				}
				div { class: "spacer" }
				button {
					class: if page() == Page::Life { "nav-tab nav-icon nav-more life-selected" } else { "nav-tab nav-icon nav-more" },
					title: "More",
					aria_label: "More",
					aria_pressed: more_active.to_string(),
					aria_expanded: show_more().to_string(),
					onclick: move |_| {
						show_clock.set(false);
						plan_menu_open.set(false);
						show_more.set(true);
					},
					{nav_icon(NavIcon::Masonry)}
				}
				button {
					class: "nav-tab nav-icon nav-clock",
					title: Item::Clock.label(),
					aria_label: Item::Clock.label(),
					aria_pressed: show_clock().to_string(),
					aria_expanded: show_clock().to_string(),
					aria_haspopup: "dialog",
					aria_controls: show_clock().then_some("clock-popup"),
					onclick: move |_| {
						plan_menu_open.set(false);
						show_clock.toggle();
					},
					timekeeping::NavbarIcon {}
				}
				button {
					class: "nav-tab nav-icon nav-life",
					title: "Life",
					aria_label: "Life",
					aria_pressed: (page() == Page::Life).to_string(),
					onclick: move |_| {
						show_more.set(false);
						show_clock.set(false);
						plan_menu_open.set(false);
						navigation.select_page(Page::Life);
					},
					LifeIcon {}
				}
				button {
					class: "nav-tab nav-icon",
					title: "Settings",
					aria_label: "Settings",
					aria_pressed: (page() == Page::Settings).to_string(),
					onclick: move |_| open_settings(),
					{nav_icon(NavIcon::Settings)}
				}
			}
			if show_clock() {
				timekeeping::Popup { on_close: move |()| show_clock.set(false) }
			}
		}
		// Beneath the bar and its rule, not part of it.
		{task_tabs}
	}
}

/// The switch between the day's timeline and the task lists, which returns to
/// the one last on show from anywhere else. It is at the top left and, for a
/// thumb, in the middle of the footer.
#[component]
pub(super) fn AgendaTasks(class: &'static str) -> Element {
	let navigation = use_context::<Navigation>();
	let Navigation {
		page,
		last_agenda_or_tasks,
		mut plan_menu_open,
		..
	} = navigation;
	let Panels { mut show_clock, .. } = use_context::<Panels>();
	let active = matches!(page(), Page::Do | Page::Tasks);
	let shown = if active {
		page()
	} else {
		last_agenda_or_tasks()
	};
	let label = match (active, shown == Page::Tasks) {
		(true, true) => "Switch to Agenda",
		(true, false) => "Switch to Tasks",
		(false, true) => "Return to Tasks",
		(false, false) => "Return to Agenda",
	};
	let (main_icon, corner_icon) = if shown == Page::Tasks {
		(NavIcon::Tasks, NavIcon::Calendar)
	} else {
		(NavIcon::Calendar, NavIcon::Tasks)
	};
	rsx! {
		button {
			class,
			title: label,
			aria_label: label,
			"data-active": active.to_string(),
			onclick: move |_| {
				show_clock.set(false);
				plan_menu_open.set(false);
				let target = match *page.peek() {
					Page::Do => Page::Tasks,
					Page::Tasks => Page::Do,
					_ => *last_agenda_or_tasks.peek(),
				};
				navigation.select_page(target);
			},
			span { class: "nav-agenda-tasks-icons", aria_hidden: "true",
				span { class: "nav-agenda-tasks-main", {nav_icon(main_icon)} }
				span { class: "nav-agenda-tasks-corner", {nav_icon(corner_icon)} }
			}
		}
	}
}

/// The Life tree, which grows as today's tasks and habits get done.
#[component]
fn LifeIcon() -> Element {
	let open = try_use_context::<crate::motion::Tree>().map_or(0, |tree| (tree.0)());
	nav_icon(NavIcon::Life(open))
}

pub(super) fn use_begin_alarm() -> Callback<()> {
	let Session { config, .. } = use_context::<Session>();
	let navigation = use_context::<Navigation>();
	let Navigation {
		current_day,
		scrolled,
		follow_today,
		pending_open,
		..
	} = navigation;
	let Panels {
		mut show_actions,
		mut show_clock,
		..
	} = use_context::<Panels>();
	let Selection {
		selected_block,
		mut alarm_placement,
		..
	} = use_context::<Selection>();
	let day_nav = DayNav {
		current_day,
		selected_block,
		scrolled,
		follow_today,
		pending_open,
	};
	use_callback(move |()| {
		let hour_start = config.peek().calendar.day_start_hour();
		let at = alarms::default_placement(*current_day.peek(), hour_start);
		let day = (at - chrono::Duration::hours(i64::from(hour_start))).date();
		show_actions.set(false);
		show_clock.set(false);
		navigation.select_page(Page::Do);
		day_nav.go_to(day, day == day::today(&config.peek().calendar));
		alarm_placement.set(Some(at));
		spawn(async move {
			let _ = document::eval(
				r#"
				await new Promise(resolve => requestAnimationFrame(resolve));
				window.__calendarGesture?.saved();
				const needle = document.querySelector('.alarm-needle');
				const scroller = needle?.closest('.timeline-scroll');
				if (scroller) scroller.scrollTop += needle.getBoundingClientRect().top
					- scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
				needle?.focus({preventScroll: true});
			"#,
			)
			.await;
		});
	})
}

#[component]
pub(super) fn NavigationProvider(children: Element) -> Element {
	let Session { config, .. } = use_context::<Session>();
	let navigation = use_navigation(config);
	use_context_provider(|| navigation);
	let panels = use_panels();
	use_context_provider(|| panels);
	use_context_provider(|| crate::ResolveTasks(resolve_tasks(navigation, panels)));
	let selection = use_selection();
	use_context_provider(|| selection);
	children
}

/// Opens the Tasks list for a kind of unresolved task, as the Tasks button
/// and then that list's tab would.
fn resolve_tasks(navigation: Navigation, panels: Panels) -> Callback<crate::UnresolvedKind> {
	let Navigation {
		mut task_tab,
		mut plan_menu_open,
		..
	} = navigation;
	let Panels { mut show_clock, .. } = panels;
	Callback::new(move |kind| {
		show_clock.set(false);
		plan_menu_open.set(false);
		task_tab.set(crate::resolving_tab(kind));
		navigation.select_page(Page::Tasks);
	})
}

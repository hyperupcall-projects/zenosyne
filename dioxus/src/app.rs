//! Mobile application composition. Each service and screen owns its subscriptions.
mod authentication;
mod bottom_bar;
mod calendar_state;
mod calendar_view;
mod google_calendars;
mod hold_menu;
pub(crate) use calendar_view::footer_picture;
mod navigation;
#[cfg(test)]
mod new_task_tests;
mod polling;
mod quick_menu;
pub(crate) mod settings;
#[cfg(target_os = "android")]
mod share;
mod sheets;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod shortcut;
mod sleep_controls;
#[cfg(test)]
mod tests;
mod tilt_menu;
pub(crate) mod timekeeping;
pub(crate) mod timetables;

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::calendar::date_button::DateButton;
use zenosyne_core::calendar::first_day::FirstDayOfWeek;
use zenosyne_core::calendar::search::Search;
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::config::CalendarSettings;
use zenosyne_core::more_menu::Item;

use crate::day::{DayModel, EditContext, Theme};
use crate::plan::{PlanView, TaskTab};
#[cfg(target_os = "android")]
use crate::widget;
use crate::{
	DayNav, NavIcon, Page, PendingOpen, Pick, PlanNav, SleepTimer, TimelinePane, ViewTab, about,
	agenda, ai_input, alarms, calendar_data, calendar_gestures, create, css_color, day, day_steps,
	editor, habits, merged_log, month_picker, more_menu, nav_icon, notes, page_tabs, people,
	place_timeline, reminders, schedule, scratch, search, setup, sleep, style, task_list,
	time_block_modal, timeline, travel, warnings,
};
use authentication::Auth;
use navigation::{Navigation, Panels, Selection};
use polling::{Session, SyncState};
use sleep_controls::SleepControl;

#[component]
pub(super) fn Main() -> Element {
	rsx! {
		polling::SessionProvider {
			navigation::NavigationProvider {
				authentication::AuthProvider {
					settings::SettingsProvider {
						sleep_controls::SleepProvider { Shell {} }
					}
				}
			}
		}
	}
}

/// Static composition: services and screens subscribe in their own scopes.
#[component]
fn Shell() -> Element {
	use_effect(|| {
		let _ = document::eval(include_str!("month_picker.js"));
	});
	let config = use_context::<Session>().config;
	crate::motion::use_motion(use_memo(move || {
		config.with(|config| crate::motion::preferences(&config.appearance))
	}));
	let tree = use_signal(|| 0);
	use_context_provider(|| crate::motion::Tree(tree));
	rsx! {
		document::Title { "Zenosyne · Day" }
		document::Style { {style::FONT_FACE.as_str()} }
		document::Style { {style::STYLESHEET.as_str()} }
		polling::PollLocalChanges {}
		GrowTree {}
		ScreenTimePublisher {}
		tilt_menu::Publisher {}
		FitnessPublisher {}
		polling::RefreshCalendar {}
		settings::ThemePreference {}
		crate::back::ScriptedMenus {}
		AppFrame { calendar_view::Workspace {} }
	}
}

/// Keeps the Life tree at what today's tasks, habits, workouts and water have
/// made of it.
#[component]
fn GrowTree() -> Element {
	let Session { config, revision } = use_context::<Session>();
	let calendar_data::Changes(changes) = use_context();
	let crate::fitness::Changes(workouts) = use_context();
	let crate::food::Changes(food) = use_context();
	let crate::motion::Tree(open) = use_context();
	let hour = use_memo(move || config.with(|config| config.calendar.day_start_hour()));
	let step_goal = use_memo(move || config.with(|config| config.fitness.step_goal));
	let water_goal = use_memo(move || {
		config.with(|config| (!config.food.hide_water).then(|| config.food.water_goal()))
	});
	let mut today = use_signal(|| day::today(&config.peek().calendar));
	// A new day starts with a bare tree, even in an app left open.
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(60)).await;
			let now = day::today(&config.peek().calendar);
			if *today.peek() != now {
				today.set(now);
			}
		}
	});
	let read = use_resource(move || {
		let _ = (revision(), changes(), workouts(), food());
		let (day, hour, steps, water) = (today(), hour(), step_goal(), water_goal());
		async move {
			editor::worker(move || crate::motion::read_growth(day, hour, steps, water))
				.await
				.map(|growth| (day, growth))
		}
	});
	crate::motion::use_tree(read, open);
	rsx! {}
}

/// Hands screen time's rules to the phone whenever they change.
#[component]
fn ScreenTimePublisher() -> Element {
	let config = use_context::<Session>().config;
	rsx! { crate::screen_time::Publisher { config } }
}

/// Hands the Fitness Tracker's settings to the phone whenever they change,
/// and takes up a recording that was cut short.
#[component]
fn FitnessPublisher() -> Element {
	let config = use_context::<Session>().config;
	rsx! { crate::fitness::Publisher { config } }
}

#[component]
fn AppFrame(children: Element) -> Element {
	let config = use_context::<Session>().config;
	let depth = use_memo(move || config.with(|config| config.views.border_width()));
	rsx! {
		div { class: "app", style: "--app-border-width: {depth()}px",
			crate::sleep_alarms::RingingBanner {}
			{children}
		}
	}
}

/// The same focus and sleep entry points for day and multi-day timeline controls.
pub(crate) fn timeline_controls_context() -> (Option<Callback<Event>>, Option<SleepTimer>) {
	let selection = try_use_context::<Selection>();
	let navigation = try_use_context::<Navigation>();
	let session = try_use_context::<Session>();
	let focus = use_callback(move |event: Event| {
		if let (Some(mut selection), Some(navigation), Some(session)) =
			(selection, navigation, session)
		{
			let settings = &session.config.peek().calendar;
			let day = day::event_day(&event, settings);
			DayNav {
				current_day: navigation.current_day,
				selected_block: selection.selected_block,
				scrolled: navigation.scrolled,
				follow_today: navigation.follow_today,
				pending_open: navigation.pending_open,
			}
			.show(day, day == day::today(settings));
			selection.focused_block.set(Some(event.id));
		}
	});
	let sleep = try_use_context::<SleepControl>().map(|control| SleepTimer {
		busy: (control.sleep_busy)(),
		press: control.press_sleep,
	});
	(selection.and(navigation).and(session).map(|_| focus), sleep)
}

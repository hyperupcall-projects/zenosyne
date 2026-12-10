//! Mobile application composition. Each service and screen owns its subscriptions.
mod authentication;
mod calendar_state;
mod calendar_view;
pub(crate) use calendar_view::footer_picture;
mod navigation;
mod polling;
pub(crate) mod settings;
#[cfg(target_os = "android")]
mod share;
mod sheets;
mod sleep_controls;
#[cfg(test)]
mod tests;
pub(crate) mod timekeeping;

use chrono::NaiveDate;
use dioxus::prelude::*;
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
	DayNav, NavIcon, Page, Pick, PlanNav, SCROLL_SCRIPT, SleepTimer, ViewTab, about, agenda,
	ai_input, alarms, calendar_data, calendar_gestures, create, css_color, day, day_steps, editor,
	habits, linked_event, merged_log, month_picker, more, nav_icon, nav_tab, notes, people,
	reminders, schedule, scratch, search, setup, sleep, style, task_list, time_block_modal,
	timeline, travel, warnings,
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
		let _ = document::eval(include_str!("../month_picker.js"));
	});
	rsx! {
		document::Title { "Zenosyne · Day" }
		document::Style { {style::FONT_FACE.as_str()} }
		document::Style { {style::STYLESHEET.as_str()} }
		polling::PollLocalChanges {}
		polling::RefreshCalendar {}
		settings::ThemePreference {}
		div { class: "app",
			calendar_view::Workspace {}
		}
	}
}

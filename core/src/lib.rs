//! The renderer-agnostic half of Zenosyne.
//!
//! Both the iced application and the Dioxus day view need calendars, OAuth,
//! Google Tasks and time-block metadata. Those modules live here without any
//! desktop UI dependencies, so they also cross-compile for Android.
//!
//! `config` holds the calendar settings both apps share and the minimal
//! data-only config the Dioxus app reads. The iced application embeds those
//! same settings in its full config. `settings` keeps both in the database.

pub mod about;
pub mod ai_input;
pub mod alarms;
#[cfg(target_os = "android")]
pub mod android;
pub mod app_drawer;
pub mod backups;
pub mod brain_dump;
pub mod calendar;
pub mod clock;
pub mod config;
pub mod dashboards;
pub mod database_migration;
pub mod database_sync;
pub mod fitness;
pub mod focus;
pub mod fonts;
pub mod food;
pub mod footer;
pub mod fsutil;
pub mod habit_edit;
pub mod habits;
pub mod hex;
pub mod hold_menu;
mod legacy_name;
pub mod life;
pub mod local_changes;
pub mod logging;
pub mod marks;
pub mod me;
pub mod metrics;
pub mod more_menu;
pub mod motion;
pub mod notes;
pub mod ocr;
pub mod outage;
pub mod people;
pub mod places;
pub mod plus_menu;
pub mod pomodoro;
pub mod quick_menu;
pub mod recurrence;
pub mod relational;
pub mod reminders;
pub mod routines;
pub mod screen_time;
pub mod sealed;
pub mod secrets;
pub mod settings;
pub mod shared_data;
pub mod slack;
pub mod sleep_alarms;
pub mod sounds;
pub mod task_bulk;
pub mod task_db;
pub mod task_edit;
pub mod task_input;
pub mod task_list;
pub mod task_work;
#[doc(hidden)]
pub mod test_storage;
pub mod theme;
pub mod tilt_menu;
pub mod timeblocking;
pub mod timekeeping;
pub mod timetables;
pub mod units;
pub mod unresolved;

/// The color type used by calendar events and settings.
pub use iced_core::Color;

init_test_storage!();

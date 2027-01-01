//! Google Calendar: calendars, today's events, and the bits of OAuth the UI
//! should not have to know about.

pub mod all_day;
pub mod api;
pub mod calendar_tasks;
pub mod client;
pub mod colors;
pub mod conversion;
pub mod date_button;
mod dates;
pub mod deadline;
mod draft;
pub mod edits;
mod event;
mod event_color;
pub mod event_options;
pub mod first_day;
pub mod google;
pub mod hidden;
pub mod holidays;
pub mod identity;
pub mod ids;
pub mod kind_labels;
pub mod layout;
pub mod meeting;
pub mod oauth;
pub mod operations;
pub mod preview;
pub mod projects;
pub mod repository;
mod sample;
pub mod schedule;
pub mod scheduled;
pub mod search;
pub(crate) mod send;
pub mod series;
pub mod shared_sign_in;
pub mod sleep;
pub mod sources;
pub mod span;
mod store;
pub mod summary;
pub mod task_metadata;
pub mod task_sort;
pub mod time_format;
pub mod timeline_actions;
mod visibility;
mod writes;

pub use dates::*;
pub use draft::*;
pub use event::*;
pub use sample::*;
pub use store::*;
pub use visibility::*;
pub use writes::*;

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Datelike, Local, Months, NaiveDate, Offset, TimeZone, Timelike, Utc};
use iced_core::Color;
use serde::{Deserialize, Serialize};

use crate::config::CalendarSettings;
pub use client::{GoogleClient, connect};
use google::GoogleError;

/// Google Calendar in the browser, opened on the day view.
pub const WEB_URL: &str = "https://calendar.google.com/calendar/r/day";

/// The settings page of the calendar `id` on Google Calendar in the browser,
/// signed in as the account that holds `calendars`.
pub fn settings_url(id: &str, calendars: &[Calendar]) -> String {
	use base64::Engine;
	let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(id);
	let mut url = format!("https://calendar.google.com/calendar/r/settings/calendar/{id}");
	if let Some(account) = calendars
		.iter()
		.find(|calendar| calendar.primary && !calendar.is_task_list())
	{
		url.push_str("?authuser=");
		url.push_str(&urlencoding::encode(&account.id));
	}
	url
}

/// Signs this device out of Google. The sign-in the devices share stays, for
/// the others; this one leaves it alone until it signs in again.
pub fn disconnect() {
	shared_sign_in::signed_out();
	oauth::clear_tokens();
}

/// Forgets everything incremental sync has stored (sync tokens, the copy of
/// the events and tasks), so the next sync fetches everything again. Blocking:
/// waits for a sync in progress.
pub fn forget_sync_state() -> Result<(), String> {
	api::incremental::reset()
}

#[cfg(test)]
mod tests;

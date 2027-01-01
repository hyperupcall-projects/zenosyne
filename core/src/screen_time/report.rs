//! What the phone measured, as its Android service reports it.
//!
//! When the app asks for it (and now and then on its own), the service puts
//! its days into the database ([`super::store`]) and writes how the phone
//! stands now into `files/screen-time/report.json`: what it is allowed to do,
//! the apps on it, a running focus session, the notifications it holds. That
//! file stays on the phone, as it is about nothing else.
//!
//! Usage before the service started comes from Android's usage statistics, so
//! a fresh install already has a week or so of history; what Android does not
//! record (websites, short videos, focus sessions, blocks) starts when the
//! service does.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use super::plan::Used;
use super::{Group, Settings, ShortVideoApp, sites};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
	/// When it was written, in milliseconds since the epoch.
	pub generated: i64,
	/// Names the phone in the database, where its days are (see
	/// [`super::store`]).
	pub device_id: String,
	pub device: Device,
	/// The apps that can be opened from the launcher.
	pub apps: Vec<AppInfo>,
	/// Oldest first, up to today. The service does not write them here: they
	/// are read from the database.
	pub days: Vec<Day>,
	/// The focus session running now.
	pub focus: Option<FocusSession>,
	/// A Sip and Stretch break running now, until then.
	pub break_until: Option<i64>,
	/// Notifications held for the next delivery.
	pub held: Vec<Held>,
	/// Apps installed after a group was made that it took in, by group id.
	pub caught: BTreeMap<String, Vec<String>>,
	/// Packages this app has suspended.
	pub suspended: Vec<String>,
}

/// What the phone allows the service to do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
	pub sdk: u32,
	/// Usage access, for history and accurate totals.
	pub usage_access: bool,
	/// The accessibility service, which does the blocking and counting.
	pub accessibility: bool,
	/// Notification access, to hold notifications.
	pub notification_listener: bool,
	/// Do Not Disturb access.
	pub dnd_access: bool,
	/// `WRITE_SECURE_SETTINGS`, for grayscale.
	pub secure_settings: bool,
	pub shizuku: Shizuku,
	pub notifications: bool,
	pub exact_alarms: bool,
}

/// Shizuku, which lets the app suspend other apps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shizuku {
	#[default]
	Missing,
	/// Installed but not running.
	Stopped,
	/// Running, but this app has not been allowed to use it.
	Denied,
	Ready,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppInfo {
	pub package: String,
	pub label: String,
	/// One of [`super::AppCategory`]'s ids, when the app names one.
	pub category: Option<String>,
	pub system: bool,
	pub browser: bool,
	/// When it was first installed, in milliseconds since the epoch.
	pub installed: i64,
	/// Its icon's file, relative to the report.
	pub icon: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
	pub date: NaiveDate,
	pub apps: BTreeMap<String, AppDay>,
	/// Screen time in each hour, in milliseconds.
	pub hours: Vec<u64>,
	pub unlocks: u32,
	/// Time on each website, by host, in milliseconds.
	pub sites: BTreeMap<String, u64>,
	/// Short videos, by package.
	pub videos: BTreeMap<String, Videos>,
	/// What the service counted for each group, by id.
	pub groups: BTreeMap<String, GroupDay>,
	/// Blocked opens, by package or host.
	pub blocked: BTreeMap<String, u32>,
	pub focus: FocusDay,
	pub nudges: u32,
	pub breaks: u32,
	/// Urge-surfing waves ridden to the end.
	pub urges: u32,
	/// Notifications held back.
	pub held: u32,
	/// Whether the service was running to count what Android does not:
	/// websites, short videos, groups and blocks. Without it, a day without
	/// any of them says nothing.
	pub counted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppDay {
	pub ms: u64,
	pub opens: u32,
	/// Milliseconds in each hour, for recent days.
	pub hours: Vec<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Videos {
	pub count: u32,
	/// Time spent in the short-video viewer.
	pub ms: u64,
}

impl Videos {
	/// How long a video held attention on average.
	pub fn attention_ms(self) -> Option<u64> {
		(self.count > 0).then(|| self.ms / u64::from(self.count))
	}
}

impl std::ops::AddAssign for Videos {
	fn add_assign(&mut self, other: Self) {
		self.count += other.count;
		self.ms += other.ms;
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupDay {
	pub ms: u64,
	pub opens: u32,
	pub extensions: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusDay {
	pub sessions: u32,
	pub completed: u32,
	pub ms: u64,
	/// Distractions blocked during sessions.
	pub blocked: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusSession {
	pub started: i64,
	pub until: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Held {
	pub package: String,
	pub title: String,
	/// When it was posted, in milliseconds since the epoch.
	pub at: i64,
	/// When it comes back.
	pub release: i64,
}

impl Report {
	pub fn day(&self, date: NaiveDate) -> Option<&Day> {
		self.days.iter().rev().find(|day| day.date == date)
	}

	pub fn app(&self, package: &str) -> Option<&AppInfo> {
		self.apps.iter().find(|app| app.package == package)
	}

	/// Time in browsers on `day` that no website was seen for, as on a new
	/// tab or while the service was not running.
	pub fn without_site_ms(&self, day: &Day) -> u64 {
		if !day.counted {
			return 0;
		}
		let browsers = self.apps.iter().filter(|app| app.browser);
		let ms: u64 = browsers
			.filter_map(|app| day.apps.get(&app.package))
			.map(|app| app.ms)
			.sum();
		ms.saturating_sub(day.sites.values().sum())
	}

	/// The app's name, or a readable guess from its package.
	pub fn label(&self, package: &str) -> String {
		match self.app(package) {
			Some(app) if !app.label.trim().is_empty() => app.label.clone(),
			_ => package_label(package),
		}
	}

	/// `count` days ending on `last`, each with its day if there is one.
	pub fn span(&self, last: NaiveDate, count: usize) -> Vec<(NaiveDate, Option<&Day>)> {
		(0..count)
			.rev()
			.map(|back| {
				let date = last - Duration::days(back as i64);
				(date, self.day(date))
			})
			.collect()
	}

	/// The average screen time of the `count` days before `date` that have
	/// any, or `None` without any.
	pub fn average_before(&self, date: NaiveDate, count: usize) -> Option<u64> {
		let totals: Vec<u64> = self
			.span(date - Duration::days(1), count)
			.into_iter()
			.filter_map(|(_, day)| day.map(Day::screen_ms))
			.filter(|total| *total > 0)
			.collect();
		(!totals.is_empty()).then(|| totals.iter().sum::<u64>() / totals.len() as u64)
	}

	/// Days in a row, ending today or yesterday, with a finished focus
	/// session.
	pub fn focus_streak(&self, today: NaiveDate) -> u32 {
		let focused = |date: NaiveDate| self.day(date).is_some_and(|day| day.focus.completed > 0);
		let mut date = if focused(today) {
			today
		} else {
			today - Duration::days(1)
		};
		let mut streak = 0;
		while focused(date) {
			streak += 1;
			date -= Duration::days(1);
		}
		streak
	}

	/// Whether the service has reported in at all.
	pub fn is_empty(&self) -> bool {
		self.generated == 0
	}
}

impl Day {
	/// Screen time: every app's time together.
	pub fn screen_ms(&self) -> u64 {
		self.apps.values().map(|app| app.ms).sum()
	}

	/// Opens of every app together.
	pub fn opens(&self) -> u32 {
		self.apps.values().map(|app| app.opens).sum()
	}

	/// The apps by time, most first, leaving out ones without any.
	pub fn top_apps(&self) -> Vec<(&str, &AppDay)> {
		let mut apps: Vec<(&str, &AppDay)> = self
			.apps
			.iter()
			.filter(|(_, app)| app.ms >= 1_000)
			.map(|(package, app)| (package.as_str(), app))
			.collect();
		apps.sort_by(|a, b| b.1.ms.cmp(&a.1.ms).then(a.0.cmp(b.0)));
		apps
	}

	/// Time on each site, by domain, most first.
	pub fn top_sites(&self) -> Vec<(String, u64)> {
		let mut domains: BTreeMap<String, u64> = BTreeMap::new();
		for (host, ms) in &self.sites {
			*domains.entry(sites::domain(host).to_owned()).or_default() += ms;
		}
		let mut list: Vec<(String, u64)> =
			domains.into_iter().filter(|(_, ms)| *ms >= 1_000).collect();
		list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
		list
	}

	/// Short videos in every app together.
	pub fn videos_total(&self) -> Videos {
		let mut total = Videos::default();
		for videos in self.videos.values() {
			total += *videos;
		}
		total
	}

	/// Short videos in one app's viewer, over its packages.
	pub fn videos_of(&self, app: ShortVideoApp) -> Videos {
		let mut total = Videos::default();
		for package in app.packages() {
			if let Some(videos) = self.videos.get(*package) {
				total += *videos;
			}
		}
		total
	}

	/// What `group` used on this day. The service's own count is exact,
	/// as it takes time in an app and on one of its sites once. Days it did
	/// not count fall back to adding up the group's apps and sites.
	pub fn group_used(&self, group: &Group) -> Used {
		if let Some(counted) = self.groups.get(&group.id.to_string()) {
			return Used {
				ms: counted.ms,
				opens: counted.opens,
				extensions: counted.extensions,
			};
		}
		let apps = group
			.apps
			.iter()
			.filter_map(|package| self.apps.get(package));
		let (app_ms, opens) =
			apps.fold((0, 0), |(ms, opens), app| (ms + app.ms, opens + app.opens));
		let site_ms: u64 = self
			.sites
			.iter()
			.filter(|(host, _)| group.has_site(host, ""))
			.map(|(_, ms)| ms)
			.sum();
		Used {
			ms: app_ms + site_ms,
			opens,
			extensions: 0,
		}
	}

	/// Screen time in each of the day's 24 hours.
	pub fn hourly(&self) -> [u64; 24] {
		let mut hours = [0; 24];
		for (slot, ms) in hours.iter_mut().zip(&self.hours) {
			*slot = *ms;
		}
		hours
	}

	/// Everything blocked, together.
	pub fn blocked_total(&self) -> u32 {
		self.blocked.values().sum()
	}
}

/// A readable name from a package: `com.instagram.android` → "Instagram".
pub fn package_label(package: &str) -> String {
	const GENERIC: [&str; 6] = ["android", "app", "mobile", "client", "lite", "free"];
	let part = package
		.split('.')
		.rev()
		.find(|part| !GENERIC.contains(part) && part.len() > 1)
		.unwrap_or(package);
	let mut chars = part.chars();
	match chars.next() {
		Some(first) => first.to_uppercase().chain(chars).collect(),
		None => package.to_owned(),
	}
}

/// The groups using a package, for the app's own page.
pub fn groups_of<'a>(settings: &'a Settings, package: &'a str) -> Vec<&'a Group> {
	settings.groups_with_app(package).collect()
}

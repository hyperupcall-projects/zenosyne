//! Screen time: what the phone tracks about the apps and websites used on
//! it, and the rules that limit, block or gently interrupt them.
//!
//! The rules are shared settings (the `screen_time` section), so a second
//! phone gets the same groups and nudges. Each group is a row of its own
//! (`screen_time.groups/<id>`). What a phone measured each day (its usage, its
//! short-video counts, its focus sessions) is in the database too, and shared
//! as well ([`store`]). How it stands right now, such as what Android allows
//! the service and the notifications it is holding, stays on it, in a
//! [`report::Report`].
//!
//! A group holds apps (by Android package) and websites (by domain, see
//! [`sites`]) together, under one shared daily limit. Groups can be blocked
//! outright, paused for a while, blocked during or outside timetables
//! ([`crate::timetables`]), and catch apps installed later.
//!
//! [`plan`] turns these settings into the file the Android service enforces.

pub mod plan;
pub mod report;
pub mod sites;
pub mod store;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

/// What every Android device uses to find this app's packages: the app
/// itself never counts towards, or is blocked by, any rule.
pub const OWN_PACKAGE: &str = "dev.kofler.zenosyne";

/// The rules, shared by every device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
	/// One row each, named by id.
	pub groups: Vec<Group>,
	/// Suspend a blocked app's package as well, so its icon turns gray on
	/// the home screen and it cannot open even while this app is closed.
	/// Needs Shizuku on the phone; without it apps are still blocked, by
	/// the accessibility service.
	pub pause_apps: bool,
	pub focus: FocusSettings,
	pub mindful: MindfulSettings,
	pub short_videos: ShortVideoSettings,
	pub grayscale: GrayscaleSettings,
	pub dnd: DndSettings,
	pub nudges: NudgeSettings,
	pub breaks: BreakSettings,
	pub urges: UrgeSettings,
	pub notifications: NotificationSchedule,
}

impl Settings {
	pub fn group(&self, id: u64) -> Option<&Group> {
		self.groups.iter().find(|group| group.id == id)
	}

	pub fn group_mut(&mut self, id: u64) -> Option<&mut Group> {
		self.groups.iter_mut().find(|group| group.id == id)
	}

	/// The groups by name, as lists show them.
	pub fn ordered(&self) -> Vec<&Group> {
		let mut groups: Vec<&Group> = self.groups.iter().collect();
		groups.sort_by_cached_key(|group| (group.name.to_lowercase(), group.id));
		groups
	}

	/// Adds a group with an id of its own, in the first color no other uses,
	/// and returns its id.
	pub fn add_group(&mut self, name: impl Into<String>, now_ms: i64) -> u64 {
		let id = next_id(self.groups.iter().map(|group| group.id), now_ms);
		let used: Vec<u8> = self.groups.iter().map(|group| group.color).collect();
		let color = (0..COLOR_COUNT)
			.find(|color| !used.contains(color))
			.unwrap_or((self.groups.len() % usize::from(COLOR_COUNT)) as u8);
		self.groups.push(Group {
			id,
			name: name.into(),
			color,
			created_ms: now_ms,
			..Group::default()
		});
		id
	}

	/// Takes a group out, and out of every rule that names it.
	pub fn remove_group(&mut self, id: u64) {
		self.groups.retain(|group| group.id != id);
		for targets in self.targets_mut() {
			targets.groups.retain(|other| *other != id);
		}
		self.focus.groups.retain(|other| *other != id);
	}

	/// Forgets a timetable that was deleted.
	pub fn forget_timetable(&mut self, id: u64) {
		for group in &mut self.groups {
			group.schedule.timetables.retain(|other| *other != id);
		}
		self.dnd.timetables.retain(|other| *other != id);
		self.notifications.timetables.retain(|other| *other != id);
	}

	fn targets_mut(&mut self) -> [&mut Targets; 5] {
		[
			&mut self.mindful.targets,
			&mut self.grayscale.targets,
			&mut self.nudges.targets,
			&mut self.breaks.targets,
			&mut self.urges.pause_targets,
		]
	}

	/// The groups holding `package`, whether chosen or caught.
	pub fn groups_with_app<'a>(&'a self, package: &'a str) -> impl Iterator<Item = &'a Group> {
		self.groups
			.iter()
			.filter(move |group| group.apps.iter().any(|app| app == package))
	}

	/// Adds the apps Android caught for each group (see [`NewApps`]) to it,
	/// unless they were taken out of it since. Returns whether any were.
	pub fn absorb_caught(
		&mut self,
		caught: &std::collections::BTreeMap<String, Vec<String>>,
	) -> bool {
		let mut changed = false;
		for (id, packages) in caught {
			let Some(group) = id.parse().ok().and_then(|id| self.group_mut(id)) else {
				continue;
			};
			for package in packages {
				if group.new_apps.is_on()
					&& !group.excluded.contains(package)
					&& !group.apps.contains(package)
				{
					group.apps.push(package.clone());
					changed = true;
				}
			}
		}
		changed
	}
}

/// How many colors a group can take; see `--screen-group-*` in the app.
pub const COLOR_COUNT: u8 = 8;

/// The group colors in their fixed order, light and dark: a categorical
/// palette whose neighbours stay apart under color-vision deficiency, each
/// hue stepped for its theme rather than flipped.
const GROUP_COLORS: [(u32, u32); COLOR_COUNT as usize] = [
	(0x25_7D_E0, 0x33_8C_ED),
	(0xF4_72_30, 0xE7_66_24),
	(0x00_B8_94, 0x00_A8_88),
	(0xF2_A6_00, 0xD2_8E_05),
	(0xEE_7F_AC, 0xE2_4D_8B),
	(0x00_8A_17, 0x0A_AC_23),
	(0x6A_4C_E2, 0x98_87_EF),
	(0xEC_46_47, 0xEB_62_63),
];

/// A group's color on a light or dark theme.
pub fn group_color(index: u8, dark: bool) -> iced_core::Color {
	let (light, night) = GROUP_COLORS[usize::from(index % COLOR_COUNT)];
	let rgb = if dark { night } else { light };
	iced_core::Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// An id above every one in `ids`, from the clock, so two devices adding a
/// group at once do not collide.
fn next_id(ids: impl Iterator<Item = u64>, now_ms: i64) -> u64 {
	let now = u64::try_from(now_ms).unwrap_or(0);
	now.max(ids.max().unwrap_or(0).saturating_add(1))
}

/// Apps and websites that share one daily limit and the same blocking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
	pub id: u64,
	pub name: String,
	/// An index into the group colors, below [`COLOR_COUNT`].
	pub color: u8,
	/// Off, a group neither counts against a limit nor blocks anything.
	/// Its apps' usage is still measured.
	#[serde(default = "yes")]
	pub enabled: bool,
	/// Android package names.
	pub apps: Vec<String>,
	/// Domains, optionally with a path: `reddit.com`, `youtube.com/shorts`.
	pub sites: Vec<String>,
	/// Which apps installed later join on their own.
	pub new_apps: NewApps,
	/// Apps taken out after joining on their own, which must not rejoin.
	pub excluded: Vec<String>,
	/// When the group was made, in milliseconds since the epoch. Apps
	/// installed after it are the new ones [`NewApps`] means.
	pub created_ms: i64,
	/// The daily limit on each day of the week, Monday first, in minutes.
	pub limits: [Option<u16>; 7],
	/// How many times a day its apps may be opened.
	pub open_limit: Option<u16>,
	/// Minutes before the limit at which a warning is posted.
	#[serde(default = "default_warnings")]
	pub warnings: Vec<u16>,
	/// Blocked all day, every day.
	pub blocked: bool,
	/// Blocked until then, in milliseconds since the epoch: a pause.
	pub paused_until: Option<i64>,
	/// Blocked during, or outside, some timetables.
	pub schedule: Schedule,
	/// How many times a day "5 more minutes" may be taken once the limit is
	/// reached. 0 makes the limit strict.
	#[serde(default = "default_extensions")]
	pub extensions: u8,
}

impl Default for Group {
	fn default() -> Self {
		Self {
			id: 0,
			name: String::new(),
			color: 0,
			enabled: true,
			apps: Vec::new(),
			sites: Vec::new(),
			new_apps: NewApps::default(),
			excluded: Vec::new(),
			created_ms: 0,
			limits: [None; 7],
			open_limit: None,
			warnings: default_warnings(),
			blocked: false,
			paused_until: None,
			schedule: Schedule::default(),
			extensions: default_extensions(),
		}
	}
}

fn yes() -> bool {
	true
}

fn default_warnings() -> Vec<u16> {
	vec![5]
}

fn default_extensions() -> u8 {
	1
}

/// How long "5 more minutes" is, in minutes.
pub const EXTENSION_MINUTES: u16 = 5;

impl Group {
	/// The limit on `date`, in minutes.
	pub fn limit_on(&self, date: NaiveDate) -> Option<u16> {
		self.limits[date.weekday().num_days_from_monday() as usize]
	}

	/// The one limit every day has, if they share one.
	pub fn same_limit(&self) -> Option<Option<u16>> {
		self.limits
			.iter()
			.all(|limit| *limit == self.limits[0])
			.then_some(self.limits[0])
	}

	pub fn has_limit(&self) -> bool {
		self.limits.iter().any(Option::is_some)
	}

	/// Whether it is paused at `now_ms`.
	pub fn paused_at(&self, now_ms: i64) -> bool {
		self.paused_until.is_some_and(|until| until > now_ms)
	}

	/// Whether `host` and `path` are one of its websites.
	pub fn has_site(&self, host: &str, path: &str) -> bool {
		self.sites
			.iter()
			.any(|site| sites::matches(site, host, path))
	}

	pub fn is_empty(&self) -> bool {
		self.apps.is_empty() && self.sites.is_empty() && !self.new_apps.is_on()
	}

	/// Takes an app out, keeping it from joining again on its own.
	pub fn remove_app(&mut self, package: &str) {
		self.apps.retain(|app| app != package);
		if self.new_apps.is_on() && !self.excluded.iter().any(|app| app == package) {
			self.excluded.push(package.to_owned());
		}
	}

	pub fn add_app(&mut self, package: &str) {
		self.excluded.retain(|app| app != package);
		if !self.apps.iter().any(|app| app == package) {
			self.apps.push(package.to_owned());
		}
	}

	/// What its rules are, in a few words: "1h a day · Blocked during Work".
	pub fn summary(
		&self,
		today: NaiveDate,
		timetable_name: impl Fn(u64) -> Option<String>,
	) -> String {
		let mut parts = Vec::new();
		if !self.enabled {
			return "Off".to_owned();
		}
		if self.blocked {
			parts.push("Always blocked".to_owned());
		}
		match self.same_limit() {
			Some(Some(minutes)) => parts.push(format!("{} a day", minutes_label(minutes))),
			Some(None) => {}
			None => match self.limit_on(today) {
				Some(minutes) => parts.push(format!("{} today", minutes_label(minutes))),
				None => parts.push("No limit today".to_owned()),
			},
		}
		if let Some(opens) = self.open_limit {
			parts.push(format!("{opens} opens"));
		}
		if self.schedule.mode != ScheduleMode::Off {
			let names: Vec<String> = self
				.schedule
				.timetables
				.iter()
				.filter_map(|id| timetable_name(*id))
				.collect();
			if !names.is_empty() {
				let word = match self.schedule.mode {
					ScheduleMode::During => "Blocked during",
					_ => "Only during",
				};
				parts.push(format!("{word} {}", names.join(", ")));
			}
		}
		if parts.is_empty() {
			"Tracked".to_owned()
		} else {
			parts.join(" · ")
		}
	}
}

/// "1h 30m", "45m", "2h".
pub fn minutes_label(minutes: u16) -> String {
	format_minutes(u64::from(minutes))
}

fn format_minutes(minutes: u64) -> String {
	match (minutes / 60, minutes % 60) {
		(0, minutes) => format!("{minutes}m"),
		(hours, 0) => format!("{hours}h"),
		(hours, minutes) => format!("{hours}h {minutes}m"),
	}
}

/// "2h 14m", "45m", "<1m", from milliseconds.
pub fn duration_label(ms: u64) -> String {
	let minutes = ms / 60_000;
	if minutes == 0 {
		return if ms == 0 {
			"0m".to_owned()
		} else {
			"<1m".to_owned()
		};
	}
	format_minutes(minutes)
}

/// "1:05", "12s", from milliseconds: how long a short video held attention.
pub fn seconds_label(ms: u64) -> String {
	let seconds = (ms + 500) / 1_000;
	if seconds < 60 {
		format!("{seconds}s")
	} else {
		format!("{}:{:02}", seconds / 60, seconds % 60)
	}
}

/// Which newly installed apps a group takes in. Android sorts apps into a
/// few categories; an app that names none only joins a group taking any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NewApps {
	pub any: bool,
	pub categories: Vec<AppCategory>,
}

impl NewApps {
	pub fn is_on(&self) -> bool {
		self.any || !self.categories.is_empty()
	}

	pub fn label(&self) -> String {
		if self.any {
			return "Every new app".to_owned();
		}
		match self.categories.as_slice() {
			[] => "Off".to_owned(),
			categories => format!(
				"New {}",
				categories
					.iter()
					.map(|category| category.plural())
					.collect::<Vec<_>>()
					.join(", ")
			),
		}
	}
}

/// Android's app categories (`ApplicationInfo.category`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
	Game,
	Social,
	Video,
	Audio,
	Image,
	News,
	Maps,
	Productivity,
}

impl AppCategory {
	pub const ALL: [Self; 8] = [
		Self::Game,
		Self::Social,
		Self::Video,
		Self::Audio,
		Self::Image,
		Self::News,
		Self::Maps,
		Self::Productivity,
	];

	pub fn id(self) -> &'static str {
		match self {
			Self::Game => "game",
			Self::Social => "social",
			Self::Video => "video",
			Self::Audio => "audio",
			Self::Image => "image",
			Self::News => "news",
			Self::Maps => "maps",
			Self::Productivity => "productivity",
		}
	}

	pub fn plural(self) -> &'static str {
		match self {
			Self::Game => "games",
			Self::Social => "social apps",
			Self::Video => "video apps",
			Self::Audio => "music and audio apps",
			Self::Image => "photo apps",
			Self::News => "news apps",
			Self::Maps => "maps",
			Self::Productivity => "productivity apps",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Game => "Games",
			Self::Social => "Social",
			Self::Video => "Video",
			Self::Audio => "Music & audio",
			Self::Image => "Photos",
			Self::News => "News",
			Self::Maps => "Maps",
			Self::Productivity => "Productivity",
		}
	}

	pub fn from_id(id: &str) -> Option<Self> {
		Self::ALL.into_iter().find(|category| category.id() == id)
	}
}

/// When a group is blocked by the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleMode {
	#[default]
	Off,
	/// Blocked while any of the timetables is open.
	During,
	/// Only usable while one of the timetables is open.
	Outside,
}

impl ScheduleMode {
	pub const ALL: [Self; 3] = [Self::Off, Self::During, Self::Outside];

	pub fn label(self) -> &'static str {
		match self {
			Self::Off => "No schedule",
			Self::During => "Blocked during",
			Self::Outside => "Only allowed during",
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Schedule {
	pub mode: ScheduleMode,
	/// Timetable ids ([`crate::timetables::Timetable::id`]).
	pub timetables: Vec<u64>,
}

/// The apps a nudge applies to: every app, or some groups and apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Targets {
	pub all: bool,
	pub groups: Vec<u64>,
	pub apps: Vec<String>,
}

impl Targets {
	pub fn is_empty(&self) -> bool {
		!self.all && self.groups.is_empty() && self.apps.is_empty()
	}

	/// Whether it covers `package`, given the groups.
	pub fn covers(&self, package: &str, settings: &Settings) -> bool {
		self.all
			|| self.apps.iter().any(|app| app == package)
			|| self
				.groups
				.iter()
				.filter_map(|id| settings.group(*id))
				.any(|group| group.apps.iter().any(|app| app == package))
	}

	pub fn summary(&self, settings: &Settings, app_label: impl Fn(&str) -> String) -> String {
		if self.all {
			return "Every app".to_owned();
		}
		let names: Vec<String> = self
			.groups
			.iter()
			.filter_map(|id| settings.group(*id).map(|group| group.name.clone()))
			.chain(self.apps.iter().map(|app| app_label(app)))
			.collect();
		match names.len() {
			0 => "No apps chosen".to_owned(),
			1..=3 => names.join(", "),
			count => format!("{}, {} and {} more", names[0], names[1], count - 2),
		}
	}
}

/// Focus sessions: a stretch of time with distracting apps blocked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusSettings {
	/// How long a session started from the app or the widget lasts.
	pub minutes: u16,
	/// Block every app except the allowed ones, rather than some groups.
	pub allowlist: bool,
	/// The groups blocked during a session; none means every group.
	pub groups: Vec<u64>,
	/// The apps still usable in allowlist mode, beside the phone and this app.
	pub allowed: Vec<String>,
	/// Silences the phone during a session.
	pub dnd: bool,
}

impl Default for FocusSettings {
	fn default() -> Self {
		Self {
			minutes: 25,
			allowlist: false,
			groups: Vec::new(),
			allowed: Vec::new(),
			dnd: false,
		}
	}
}

/// Lengths offered for a focus session, in minutes.
pub const FOCUS_LENGTHS: [u16; 6] = [15, 25, 45, 60, 90, 120];

/// A note shown on screen while an app is used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MindfulSettings {
	pub enabled: bool,
	pub targets: Targets,
	/// How long the app has been open this time.
	pub session: bool,
	/// How long it has been used today.
	pub today: bool,
	/// How many short videos were watched in it today.
	pub videos: bool,
	/// Notes shown in turn, a minute each. None shows only the times.
	pub messages: Vec<String>,
	pub position: Position,
}

impl Default for MindfulSettings {
	fn default() -> Self {
		Self {
			enabled: false,
			targets: Targets::default(),
			session: true,
			today: true,
			videos: true,
			messages: vec![
				"Is this what you meant to do?".to_owned(),
				"Take a breath. What do you need right now?".to_owned(),
			],
			position: Position::Top,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Position {
	#[default]
	Top,
	Bottom,
}

/// The apps whose short videos are counted, each by its own viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortVideoApp {
	Instagram,
	#[serde(rename = "youtube")]
	YouTube,
	#[serde(rename = "tiktok")]
	TikTok,
	Facebook,
	Snapchat,
}

impl ShortVideoApp {
	pub const ALL: [Self; 5] = [
		Self::Instagram,
		Self::YouTube,
		Self::TikTok,
		Self::Facebook,
		Self::Snapchat,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Instagram => "Instagram Reels",
			Self::YouTube => "YouTube Shorts",
			Self::TikTok => "TikTok",
			Self::Facebook => "Facebook Reels",
			Self::Snapchat => "Snapchat Spotlight",
		}
	}

	/// The Android packages that show these videos.
	pub fn packages(self) -> &'static [&'static str] {
		match self {
			Self::Instagram => &["com.instagram.android", "com.instagram.lite"],
			Self::YouTube => &["com.google.android.youtube", "app.revanced.android.youtube"],
			Self::TikTok => &["com.zhiliaoapp.musically", "com.ss.android.ugc.trill"],
			Self::Facebook => &["com.facebook.katana", "com.facebook.lite"],
			Self::Snapchat => &["com.snapchat.android"],
		}
	}

	pub fn of_package(package: &str) -> Option<Self> {
		Self::ALL
			.into_iter()
			.find(|app| app.packages().contains(&package))
	}

	/// Whether the whole app is a short-video feed, so its viewer cannot be
	/// blocked on its own.
	pub fn is_whole_app(self) -> bool {
		self == Self::TikTok
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortVideoSettings {
	/// Count the videos scrolled.
	pub enabled: bool,
	/// Show the live count on screen while watching.
	pub overlay: bool,
	pub apps: Vec<ShortVideoApp>,
	/// Leave the short-video viewer at once, keeping the rest of the app.
	pub block: bool,
	/// Leave it after this many videos a day.
	pub daily_limit: Option<u16>,
}

impl Default for ShortVideoSettings {
	fn default() -> Self {
		Self {
			enabled: true,
			overlay: false,
			apps: ShortVideoApp::ALL.to_vec(),
			block: false,
			daily_limit: None,
		}
	}
}

/// Gray only some apps, so the rest stay in color.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GrayscaleSettings {
	pub enabled: bool,
	pub targets: Targets,
}

/// Do Not Disturb at set times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DndSettings {
	pub enabled: bool,
	/// On while any of these timetables is open.
	pub timetables: Vec<u64>,
	/// Also on during focus sessions.
	pub focus: bool,
	pub mode: DndMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DndMode {
	/// Calls and messages Android's priority settings allow, and alarms.
	#[default]
	Priority,
	AlarmsOnly,
	Silence,
}

impl DndMode {
	pub const ALL: [Self; 3] = [Self::Priority, Self::AlarmsOnly, Self::Silence];

	pub fn label(self) -> &'static str {
		match self {
			Self::Priority => "Priority only",
			Self::AlarmsOnly => "Alarms only",
			Self::Silence => "Total silence",
		}
	}
}

/// Quick pings when use slips into autopilot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NudgeSettings {
	pub enabled: bool,
	pub targets: Targets,
	/// After this long in one app without a break, and as often again.
	pub session_minutes: Option<u16>,
	/// After opening the same app this many times …
	pub opens: Option<u16>,
	/// … within this many minutes.
	pub opens_window: u16,
	/// After this many short videos in a row.
	pub videos: Option<u16>,
}

impl Default for NudgeSettings {
	fn default() -> Self {
		Self {
			enabled: false,
			targets: Targets {
				all: true,
				..Targets::default()
			},
			session_minutes: Some(20),
			opens: Some(5),
			opens_window: 15,
			videos: Some(30),
		}
	}
}

/// Sip and Stretch: a short break that pauses apps after long use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BreakSettings {
	pub enabled: bool,
	pub targets: Targets,
	/// Continuous use before a break.
	pub after_minutes: u16,
	pub break_seconds: u16,
	/// Whether the break can be skipped (after a few seconds).
	pub skippable: bool,
}

impl Default for BreakSettings {
	fn default() -> Self {
		Self {
			enabled: false,
			targets: Targets {
				all: true,
				..Targets::default()
			},
			after_minutes: 45,
			break_seconds: 120,
			skippable: true,
		}
	}
}

/// Help riding out a craving, and a pause before opening some apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UrgeSettings {
	/// Offer urge surfing on block screens.
	pub surfing: bool,
	/// How long one wave lasts.
	pub seconds: u16,
	/// Breathe before some apps open.
	pub pause_before_open: bool,
	pub pause_seconds: u16,
	pub pause_targets: Targets,
	/// An app opened again within this many minutes skips the pause.
	pub grace_minutes: u16,
}

impl Default for UrgeSettings {
	fn default() -> Self {
		Self {
			surfing: true,
			seconds: 90,
			pause_before_open: false,
			pause_seconds: 10,
			pause_targets: Targets::default(),
			grace_minutes: 5,
		}
	}
}

/// Holds notifications back and delivers them together at set times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSchedule {
	pub enabled: bool,
	/// Minutes after midnight, in this device's time.
	pub deliveries: Vec<u16>,
	/// Hold every app's but the listed ones, rather than only theirs.
	pub hold_all: bool,
	pub apps: Vec<String>,
	/// Only hold while one of these timetables is open; none means always.
	pub timetables: Vec<u64>,
}

impl Default for NotificationSchedule {
	fn default() -> Self {
		Self {
			enabled: false,
			deliveries: vec![8 * 60, 12 * 60 + 30, 18 * 60],
			hold_all: true,
			apps: Vec::new(),
			timetables: Vec::new(),
		}
	}
}

impl NotificationSchedule {
	/// The delivery times, sorted, without repeats.
	pub fn tidy(&mut self) {
		for time in &mut self.deliveries {
			*time %= crate::timetables::DAY;
		}
		self.deliveries.sort_unstable();
		self.deliveries.dedup();
	}

	/// The next delivery after `minutes` past midnight, and whether it is
	/// tomorrow.
	pub fn next_delivery(&self, minutes: u16) -> Option<(u16, bool)> {
		let mut times = self.deliveries.clone();
		times.sort_unstable();
		times
			.iter()
			.find(|time| **time > minutes)
			.map(|time| (*time, false))
			.or_else(|| times.first().map(|time| (*time, true)))
	}
}

#[cfg(test)]
mod tests;

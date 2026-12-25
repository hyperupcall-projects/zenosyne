//! The settings both apps share, and the minimal config the Dioxus app reads.
//!
//! [`CalendarSettings`] is the one definition of the calendar settings, used
//! by both apps. [`Config`] is deliberately a subset of the iced app's config:
//! the Dioxus app only needs these parts. Both are kept in the database by
//! [`crate::settings`], which reads and writes only the parts each one has,
//! so the phone never disturbs the desktop's settings and the other way
//! around.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::calendar::colors;
use crate::hex::HexColor;
pub use crate::life::{CheckIn, Measure, Milestone, Pace, Review, Status};
use crate::life::{DueGroup, plural};
use crate::metrics::{Evidence, ObjectiveRule};
use crate::secrets::keys::SYNC_SERVER_PASSWORD;
use iced_core::Color;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
	pub voice: crate::ai_input::Settings,
	/// The OpenRouter API key, shared with every device.
	pub openrouter: crate::ai_input::OpenRouterSettings,
	pub alarm: crate::alarms::AlarmProfile,
	pub database_sync: DatabaseSyncSettings,
	pub notes: NotesSettings,
	pub calendar: CalendarSettings,
	pub projects: ProjectsSettings,
	pub travel: crate::places::PlaceSettings,
	pub appearance: AppearanceSettings,
	pub views: FrameSettings,
	pub notepad: NotepadText,
	pub brain_dump: crate::brain_dump::Dumps,
	/// Work sessions and distractions, shared with every device.
	pub task_work: crate::task_work::WorkLog,
	/// This device's own Pomodoro.
	pub pomodoro: crate::pomodoro::Pomodoro,
	pub reminders: crate::reminders::ReminderSettings,
	pub sleep_alarms: crate::sleep_alarms::Settings,
	pub sleep_automations: crate::sleep_alarms::Automations,
	/// App and website limits, blocking and nudges, shared with every device.
	pub screen_time: crate::screen_time::Settings,
	/// Who the Food Tracker's goals are for, shared with every device.
	pub food: crate::food::Settings,
	/// How workouts are recorded and shown, shared with every device.
	pub fitness: crate::fitness::Settings,
	/// What the Fitness Tracker does on this phone alone.
	pub fitness_device: crate::fitness::DeviceSettings,
	/// Preferences only the phone has a use for.
	pub mobile: crate::quick_menu::MobileSettings,
}

/// The device's own app frame. The Iced config stores more window options
/// alongside this setting under the same `views` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameSettings {
	#[serde(rename = "panel_border_inner_width")]
	pub border_width: f32,
}

impl Default for FrameSettings {
	fn default() -> Self {
		Self {
			border_width: Self::DEFAULT_BORDER_WIDTH,
		}
	}
}

impl FrameSettings {
	pub const DEFAULT_BORDER_WIDTH: f32 = 1.0;
	pub const MAX_BORDER_WIDTH: f32 = 5.0;

	pub fn border_width(&self) -> f32 {
		Self::clamp_border_width(self.border_width)
	}

	pub fn clamp_border_width(value: f32) -> f32 {
		if value.is_finite() {
			value.clamp(0.0, Self::MAX_BORDER_WIDTH)
		} else {
			Self::DEFAULT_BORDER_WIDTH
		}
	}
}

/// A setting of this device read on its own, or empty when it is not set or
/// cannot be read.
fn device_text(key: &str) -> String {
	let value = database().and_then(|path| crate::settings::device_value(&path, key));
	match value {
		Ok(value) => value
			.as_ref()
			.and_then(serde_json::Value::as_str)
			.unwrap_or_default()
			.to_owned(),
		Err(error) => {
			log::warn!("could not read the setting {key}: {error}");
			String::new()
		}
	}
}

/// Like [`device_text`], for a switch that is off until turned on.
fn device_flag(key: &str) -> bool {
	database()
		.and_then(|path| crate::settings::device_value(&path, key))
		.map_err(|error| log::warn!("could not read the setting {key}: {error}"))
		.is_ok_and(|value| value == Some(serde_json::Value::Bool(true)))
}

/// Device-local server settings. This device syncs with one server at a time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DatabaseSyncSettings {
	/// The Turso server. Empty, the default, disables sync with one.
	pub url: String,
	/// Whether to use the Zenosyne sync server (`sync-server`) rather than the
	/// Turso server. Its password is a secret, kept apart (see
	/// [`crate::secrets`]).
	pub zenosyne_server: bool,
	pub zenosyne_server_url: String,
}

/// The server a device syncs with.
#[derive(Clone, PartialEq, Eq)]
pub enum SyncServer {
	Turso { url: String },
	Zenosyne { url: String, password: String },
}

impl DatabaseSyncSettings {
	/// Reads only these, without the rest of the settings.
	pub fn load() -> Self {
		Self {
			url: device_text("database_sync.url"),
			zenosyne_server: device_flag("database_sync.zenosyne_server"),
			zenosyne_server_url: device_text("database_sync.zenosyne_server_url"),
		}
	}

	/// The server chosen, or `None` when sync is off.
	pub fn server(&self) -> Option<SyncServer> {
		let url = if self.zenosyne_server {
			&self.zenosyne_server_url
		} else {
			&self.url
		};
		let url = url.trim().to_owned();
		if url.is_empty() {
			return None;
		}
		Some(if self.zenosyne_server {
			let password = sync_server_password().unwrap_or_default();
			SyncServer::Zenosyne { url, password }
		} else {
			SyncServer::Turso { url }
		})
	}
}

/// The password of the Zenosyne sync server, if this device has it.
pub fn sync_server_password() -> Option<String> {
	crate::secrets::path()
		.ok_or_else(|| io::Error::other("no directory for secrets"))
		.and_then(|path| crate::secrets::read(&path, SYNC_SERVER_PASSWORD))
		.map_err(|error| log::warn!("could not read the sync server password: {error}"))
		.ok()
		.flatten()
}

/// Has this device sync with the Zenosyne sync server at `url` from now on.
pub fn save_zenosyne_sync_server(url: &str, password: &str) -> io::Result<()> {
	let secrets =
		crate::secrets::path().ok_or_else(|| io::Error::other("no directory for secrets"))?;
	save_zenosyne_sync_server_at(&database()?, &secrets, url, password)
}

fn save_zenosyne_sync_server_at(
	database: &Path,
	secrets: &Path,
	url: &str,
	password: &str,
) -> io::Result<()> {
	let url = zenosyne_server_url(url)
		.map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
	// First, so that the server is not chosen before there is a password.
	crate::secrets::write(secrets, SYNC_SERVER_PASSWORD, password.trim())?;
	update_at(database, |config| {
		config.database_sync.zenosyne_server = true;
		config.database_sync.zenosyne_server_url = url;
	})
}

/// Goes back to the Turso server. The other one's address and password stay
/// saved, to go forward again.
pub fn stop_zenosyne_sync_server() -> io::Result<()> {
	update_at(&database()?, |config| {
		config.database_sync.zenosyne_server = false;
	})
}

/// `url` as it is saved, or what is wrong with it.
pub fn zenosyne_server_url(url: &str) -> Result<String, String> {
	let url = url.trim().trim_end_matches('/');
	let Some((scheme, host)) = url.split_once("://") else {
		return Err("The address must start with https:// or http://".into());
	};
	if !["https", "http"].contains(&scheme.to_ascii_lowercase().as_str()) {
		return Err(format!(
			"The address starts with \"{scheme}://\"; use https:// or http://"
		));
	}
	if host
		.split(['/', '?', '#'])
		.next()
		.unwrap_or_default()
		.is_empty()
	{
		return Err("The address is missing a server name".into());
	}
	if host.contains('@') {
		return Err("Enter the password in its own field, not in the address".into());
	}
	if url.chars().any(char::is_whitespace) {
		return Err("The address cannot contain spaces".into());
	}
	Ok(url.to_owned())
}

/// Where the notes are kept, one Markdown file each. Empty, the
/// default, means nowhere: notes cannot be saved until it is set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesSettings {
	/// A directory; a leading `~/` is the home directory.
	pub directory: String,
}

impl NotesSettings {
	/// Reads only the notes directory, without the rest of the settings.
	pub fn load() -> Self {
		Self {
			directory: device_text("notes.directory"),
		}
	}

	pub fn is_empty(&self) -> bool {
		self.directory.trim().is_empty()
	}

	/// The directory, or `None` while none is set.
	pub fn path(&self) -> Option<PathBuf> {
		let directory = self.directory.trim();
		if directory.is_empty() {
			return None;
		}
		if let Some(rest) = directory.strip_prefix("~/")
			&& let Some(home) = directories::BaseDirs::new()
		{
			return Some(home.home_dir().join(rest));
		}
		Some(PathBuf::from(directory))
	}
}

/// Changes only this device's notes folder.
pub fn save_notes_directory(directory: &str) -> io::Result<()> {
	save_notes_directory_at(&database()?, directory)
}

fn save_notes_directory_at(database: &Path, directory: &str) -> io::Result<()> {
	update_at(database, |config| {
		config.notes.directory = directory.trim().to_owned();
	})
}

pub fn save_database_sync_url(url: &str) -> io::Result<()> {
	save_database_sync_url_at(&database()?, url)
}

/// Checks a sync server URL the way the sync client will read it. A blank URL
/// is valid: it disables sync.
pub fn validate_database_sync_url(url: &str) -> Result<(), String> {
	let url = url.trim();
	if url.is_empty() {
		return Ok(());
	}
	let Some((scheme, rest)) = url.split_once("://") else {
		return Err("The sync URL must start with https://, http://, libsql:// or turso://".into());
	};
	if !["https", "http", "libsql", "turso"].contains(&scheme.to_ascii_lowercase().as_str()) {
		return Err(format!(
			"Unsupported sync URL scheme \"{scheme}://\"; use https://, http://, libsql:// or turso://"
		));
	}
	let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
	if host.is_empty() {
		return Err("The sync URL is missing a server name".into());
	}
	if url.chars().any(char::is_whitespace) {
		return Err("The sync URL cannot contain spaces".into());
	}
	Ok(())
}

fn save_database_sync_url_at(database: &Path, url: &str) -> io::Result<()> {
	validate_database_sync_url(url).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
	update_at(database, |config| {
		config.database_sync.url = url.trim().to_owned();
	})
}

/// The part of `notepad` the Dioxus app edits. Its font size is the desktop's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotepadText {
	pub text: String,
}

/// The part of `appearance` the Dioxus app follows. The theme is left out:
/// it is chosen per device there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
	pub distance_unit: crate::places::DistanceUnit,
	pub time_format: crate::calendar::time_format::TimeFormat,
	pub hue: crate::theme::calendar::Hue,
	pub tune_colors: bool,
	pub tune_strength: crate::theme::calendar::TuneStrength,
	/// Whether buttons spring, pages slide and the Life tree grows on screen.
	pub animations: bool,
	/// Whether the interface makes quiet sounds. Alarms are apart from this.
	pub interface_sounds: bool,
}

impl Default for AppearanceSettings {
	fn default() -> Self {
		Self {
			time_format: crate::calendar::time_format::TimeFormat::TwentyFourHour,
			distance_unit: crate::places::DistanceUnit::default(),
			hue: crate::theme::calendar::Hue::default(),
			tune_colors: true,
			tune_strength: crate::theme::calendar::TuneStrength::default(),
			animations: true,
			interface_sounds: true,
		}
	}
}

impl AppearanceSettings {
	pub fn calendar_tuning(&self) -> Option<crate::theme::calendar::TuneStrength> {
		self.tune_colors.then_some(self.tune_strength)
	}

	/// Turns tuning off, keeping the last strength for when it comes back on.
	pub fn set_calendar_tuning(&mut self, tuning: Option<crate::theme::calendar::TuneStrength>) {
		self.tune_colors = tuning.is_some();
		if let Some(strength) = tuning {
			self.tune_strength = strength;
		}
	}
}

/// A project that tasks can be filed under.
///
/// Tasks refer to a project by `id`, never by name, so a project can be
/// renamed without losing track of what belongs to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
	pub id: u64,
	/// Slash-separated, so `School/Calculus` reads as a part of `School`.
	pub name: String,
	/// What the project is about, shown at the top of its page.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub summary: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub color: Option<HexColor>,
	/// Where the project's files are kept on disk.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub directory: Option<PathBuf>,
	/// The [`LifeArea`] it belongs to, or [`OTHER_AREA`] when unassigned.
	#[serde(default = "other_area_id", deserialize_with = "area_or_other")]
	pub area: u64,
}

impl Project {
	pub fn color(&self) -> Option<Color> {
		self.color.map(Color::from)
	}
}

/// The built-in editable life area. It can be renamed but cannot be removed.
pub const PERSONAL_AREA: u64 = 1;

/// The generated life area for projects and habits without an assigned area.
pub const OTHER_AREA: u64 = 0;

pub fn other_area_id() -> u64 {
	OTHER_AREA
}

/// Reads a project's or habit's area, treating null as unassigned.
pub fn area_or_other<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
	Ok(Option::<u64>::deserialize(d)?.unwrap_or(OTHER_AREA))
}

/// A part of life, such as health or work, with a vision of where it is
/// going, the goals that get it there, and the projects and habits in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LifeArea {
	pub id: u64,
	pub name: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub color: Option<HexColor>,
	/// A short description shown beneath the area's name in the Life view.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub summary: String,
	/// Markdown describing where this area of life is meant to go.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub vision: String,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub goals: Vec<Goal>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub objectives: Vec<Objective>,
}

impl LifeArea {
	pub fn new(id: u64, name: String) -> Self {
		Self {
			id,
			name,
			color: None,
			summary: String::new(),
			vision: String::new(),
			goals: Vec::new(),
			objectives: Vec::new(),
		}
	}

	pub fn color(&self) -> Option<Color> {
		self.color.map(Color::from)
	}

	/// Whether any objective of this area is carried out by `habit`.
	pub fn has_habit(&self, habit: &str) -> bool {
		self.objectives
			.iter()
			.any(|objective| objective.habits.iter().any(|h| h == habit))
	}

	/// Whether any objective of this area is carried out by `project`.
	pub fn has_project(&self, project: u64) -> bool {
		self.objectives
			.iter()
			.any(|objective| objective.projects.contains(&project))
	}

	pub fn goal(&self, id: u64) -> Option<&Goal> {
		self.goals.iter().find(|goal| goal.id == id)
	}

	pub fn objective(&self, id: u64) -> Option<&Objective> {
		self.objectives.iter().find(|objective| objective.id == id)
	}

	/// The objectives listed under `goal`.
	pub fn objectives_of(&self, goal: u64) -> impl Iterator<Item = &Objective> {
		self.objectives
			.iter()
			.filter(move |objective| objective.goal == goal)
	}

	/// How far a goal has come: the mean progress of its objectives that are
	/// measured and not dropped. A goal marked done is all the way there.
	pub fn goal_progress(&self, goal: &Goal, evidence: &dyn Evidence) -> Option<f64> {
		if goal.status == Status::Done {
			return Some(1.0);
		}
		crate::life::mean(
			self.objectives_of(goal.id)
				.filter(|objective| objective.status != Status::Dropped)
				.filter_map(|objective| objective.progress(evidence)),
		)
	}

	/// The mean progress of every measured objective that is not dropped.
	pub fn progress(&self, evidence: &dyn Evidence) -> Option<f64> {
		crate::life::mean(
			self.objectives
				.iter()
				.filter(|objective| objective.status != Status::Dropped)
				.filter_map(|objective| objective.progress(evidence)),
		)
	}
}

static GENERATED_AREA: LazyLock<LifeArea> = LazyLock::new(|| {
	let mut area = LifeArea::new(OTHER_AREA, "Other".to_owned());
	area.summary = "Automatically generated for uncategorized things.".to_owned();
	area
});

/// One goal of a life area: something aspired to, which can be reached in
/// more than one way. How it will be reached is up to its objectives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Goal {
	pub id: u64,
	pub name: String,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub description: String,
	/// Why it matters, to come back to when motivation runs low.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub why: String,
	#[serde(default, skip_serializing_if = "Status::is_default")]
	pub status: Status,
}

impl Goal {
	pub fn new(id: u64, name: String) -> Self {
		Self {
			id,
			name,
			description: String::new(),
			why: String::new(),
			status: Status::Active,
		}
	}
}

/// Something concrete that a life area works towards in service of one of
/// its goals: specific, measurable and bound to a time frame, like a
/// SMART goal or a key result. Carried out by habits and projects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Objective {
	pub id: u64,
	pub name: String,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub description: String,
	/// The required [`Goal`] of the same area it serves. Zero is accepted
	/// only while reading old data, for the one-time migration.
	#[serde(default, deserialize_with = "deserialize_objective_goal")]
	pub goal: u64,
	/// Habits that carry it out, by habit id.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub habits: Vec<String>,
	/// Projects that carry it out, by project id.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub projects: Vec<u64>,
	#[serde(default, skip_serializing_if = "Status::is_default")]
	pub status: Status,
	/// Chosen in the weekly review as something this week is about.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub focus: bool,
	/// When work on it began, which pace is measured from.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub start: Option<NaiveDate>,
	/// When it should be reached by.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub due: Option<NaiveDate>,
	#[serde(default, skip_serializing_if = "Measure::is_default")]
	pub measure: Measure,
	/// For [`Measure::Number`]: where it started.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub baseline: Option<f64>,
	/// For [`Measure::Number`]: where it should end up.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub target: Option<f64>,
	/// For [`Measure::Number`]: what is counted, such as `kg` or `km/week`.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub unit: String,
	/// For [`Measure::Number`]: the values recorded, oldest first.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub check_ins: Vec<CheckIn>,
	/// For [`Measure::Milestones`], in order.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub milestones: Vec<Milestone>,
	/// For [`Measure::Metric`]: which one, and the rule it is held against.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub metric: Option<ObjectiveRule>,
}

fn deserialize_objective_goal<'de, D: serde::Deserializer<'de>>(
	deserializer: D,
) -> Result<u64, D::Error> {
	Ok(Option::<u64>::deserialize(deserializer)?.unwrap_or_default())
}

impl Objective {
	pub fn new(id: u64, name: String, goal: u64) -> Self {
		Self {
			id,
			name,
			description: String::new(),
			goal,
			habits: Vec::new(),
			projects: Vec::new(),
			status: Status::Active,
			focus: false,
			start: None,
			due: None,
			measure: Measure::None,
			baseline: None,
			target: None,
			unit: String::new(),
			check_ins: Vec::new(),
			milestones: Vec::new(),
			metric: None,
		}
	}

	/// The latest value of a [`Measure::Number`] objective: the last
	/// check-in, or where it started.
	pub fn current(&self) -> Option<f64> {
		self.check_ins
			.last()
			.map(|check_in| check_in.value)
			.or(self.baseline)
	}

	/// How far along it is, from 0 to 1, when that can be told. A done
	/// objective is all the way there whatever its measure says.
	pub fn progress(&self, evidence: &dyn Evidence) -> Option<f64> {
		if self.status == Status::Done {
			return Some(1.0);
		}
		match self.measure {
			Measure::None => None,
			Measure::Number => {
				crate::life::number_progress(self.baseline?, self.target?, self.current()?)
			}
			Measure::Milestones => {
				let done = self.milestones.iter().filter(|m| m.done).count();
				(!self.milestones.is_empty()).then(|| done as f64 / self.milestones.len() as f64)
			}
			Measure::Habits => {
				crate::life::mean(self.habits.iter().filter_map(|habit| evidence.habit(habit)))
			}
			Measure::Metric => evidence.measured(self.id)?.results.progress,
		}
	}

	pub fn pace(&self, today: NaiveDate, evidence: &dyn Evidence) -> Pace {
		if self.status.is_open()
			&& self.measure == Measure::Metric
			&& evidence
				.measured(self.id)
				.is_some_and(|measured| measured.results.reached)
		{
			return Pace::Reached;
		}
		crate::life::pace(
			self.status,
			self.start,
			self.due,
			self.progress(evidence),
			today,
		)
	}

	/// What its measure reads right now.
	pub fn measure_detail(&self, evidence: &dyn Evidence) -> Option<String> {
		let unit = |value: f64| {
			let number = crate::habits::format_amount(value);
			if self.unit.trim().is_empty() {
				number
			} else {
				format!("{number} {}", self.unit.trim())
			}
		};
		match self.measure {
			Measure::None => None,
			Measure::Number => Some(match (self.current(), self.target) {
				(Some(current), Some(target)) => format!("{} of {}", unit(current), unit(target)),
				(None, Some(target)) => format!("Target {}", unit(target)),
				_ => "Set a start and a target".into(),
			}),
			Measure::Milestones => {
				let done = self.milestones.iter().filter(|m| m.done).count();
				Some(format!(
					"{done} of {}",
					plural(self.milestones.len(), "milestone", "milestones")
				))
			}
			Measure::Habits => {
				let score =
					crate::life::mean(self.habits.iter().filter_map(|habit| evidence.habit(habit)));
				Some(match score {
					Some(score) => format!(
						"{} · {:.0}% strength",
						plural(self.habits.len(), "habit", "habits"),
						score * 100.0
					),
					None => "No habits yet".into(),
				})
			}
			Measure::Metric => Some(match (&self.metric, evidence.measured(self.id)) {
				(Some(rule), Some(measured)) => format!(
					"{} · {}",
					measured.results.summary(&rule.target),
					rule.target.label(measured.metric.kind)
				),
				(Some(_), None) => "Nothing recorded yet".into(),
				(None, _) => "Choose a number to track".into(),
			}),
		}
	}

	/// Records `value` for `date`, replacing what was recorded that day.
	pub fn check_in(&mut self, date: NaiveDate, value: f64, note: String) {
		crate::life::upsert_by_date(
			&mut self.check_ins,
			date,
			CheckIn { date, value, note },
			|check_in| check_in.date,
		);
	}

	/// Adds a milestone at the end and returns its id.
	pub fn add_milestone(&mut self, name: String) -> u64 {
		let id = unique_id(self.milestones.iter().map(|m| m.id));
		self.milestones.push(Milestone {
			id,
			name,
			done: false,
		});
		id
	}
}

fn personal_area() -> LifeArea {
	LifeArea::new(PERSONAL_AREA, "Personal".to_owned())
}

fn default_areas() -> Vec<LifeArea> {
	vec![personal_area()]
}

/// The projects offered when editing a task, and the life areas they are
/// grouped under in the Life tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectsSettings {
	pub items: Vec<Project>,
	/// In the order they are listed.
	#[serde(default = "default_areas")]
	pub areas: Vec<LifeArea>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	project_goals: BTreeMap<u64, u64>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	habit_goals: BTreeMap<String, u64>,
	/// Weekly reviews, oldest first.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub reviews: Vec<Review>,
	/// Existing objectives without a goal have been moved to General once.
	/// An absent field identifies data from before goals were required.
	#[serde(default)]
	objective_goals_migrated: bool,
}

impl Default for ProjectsSettings {
	fn default() -> Self {
		// Fixed ids, so the defaults mean the same project on every machine.
		let items = [
			"Work",
			"School/Homework",
			"School/Calculus",
			"Personal",
			"Personal/Chores",
		]
		.into_iter()
		.zip(1..)
		.map(|(name, id)| Project {
			id,
			name: name.to_owned(),
			summary: String::new(),
			color: None,
			directory: None,
			area: OTHER_AREA,
		})
		.collect();

		let mut settings = Self {
			items,
			areas: default_areas(),
			project_goals: BTreeMap::new(),
			habit_goals: BTreeMap::new(),
			reviews: Vec::new(),
			objective_goals_migrated: true,
		};
		settings.sort();
		settings
	}
}

impl ProjectsSettings {
	/// Keeps the projects in alphabetical order, ignoring case.
	pub fn sort(&mut self) {
		self.items
			.sort_by_cached_key(|project| (project.name.to_lowercase(), project.id));
	}

	/// The projects in alphabetical order, whatever order the file lists them in.
	pub fn sorted(&self) -> Vec<&Project> {
		let mut projects: Vec<&Project> = self.items.iter().collect();
		projects.sort_by_cached_key(|project| (project.name.to_lowercase(), project.id));
		projects
	}

	/// Every project with its [`project_path`](Self::project_path), in
	/// alphabetical order of that path, ignoring case. Lists that mix
	/// projects from all life areas show the path, so they sort by it.
	pub fn sorted_paths(&self) -> Vec<(&Project, String)> {
		let mut projects: Vec<_> = self
			.items
			.iter()
			.map(|project| (project, self.project_path(project)))
			.collect();
		projects.sort_by_cached_key(|(project, path)| (path.to_lowercase(), project.id));
		projects
	}

	pub fn get(&self, id: u64) -> Option<&Project> {
		self.items.iter().find(|project| project.id == id)
	}

	/// A project label qualified by its life area, including any project subpath.
	pub fn project_path(&self, project: &Project) -> String {
		let area = self.area(project.area).unwrap_or(&GENERATED_AREA);
		format!("{}/{}", area.name, project.name)
	}

	/// Tidies `input` into a project name and checks that no other project
	/// (`except` is the one being renamed) already has it.
	///
	/// Spaces around a `/` are dropped and empty segments removed, so
	/// `School / Physics/` is the same project as `School/Physics`.
	pub fn clean_name(&self, input: &str, except: Option<u64>) -> Result<String, String> {
		let name = input
			.split('/')
			.map(str::trim)
			.filter(|segment| !segment.is_empty())
			.collect::<Vec<_>>()
			.join("/");

		if name.is_empty() {
			return Err("A project needs a name".to_owned());
		}

		let taken = self.items.iter().any(|project| {
			Some(project.id) != except && project.name.to_lowercase() == name.to_lowercase()
		});

		if taken {
			return Err(format!("There is already a project named {name}"));
		}

		Ok(name)
	}

	/// Adds a project and returns its id.
	pub fn add(&mut self, name: String) -> u64 {
		let id = self.next_id();
		self.items.push(Project {
			id,
			name,
			summary: String::new(),
			color: None,
			directory: None,
			area: OTHER_AREA,
		});
		self.sort();
		id
	}

	pub fn remove(&mut self, id: u64) {
		self.items.retain(|project| project.id != id);
		self.project_goals.remove(&id);
	}

	pub fn project_goal(&self, project: &Project) -> Option<u64> {
		let assigned = self.project_goals.get(&project.id).copied().filter(|goal| {
			self.area(project.area)
				.is_some_and(|area| area.goal(*goal).is_some())
		});
		self.resolve_goal(project.area, assigned, |objective| {
			objective.projects.contains(&project.id)
		})
	}

	pub fn habit_goal(&self, habit: &crate::habits::Habit) -> Option<u64> {
		self.resolve_goal(
			habit.area,
			self.habit_goals.get(&habit.id).copied(),
			|objective| objective.habits.contains(&habit.id),
		)
	}

	pub fn habit_area(&self, habit: &crate::habits::Habit) -> u64 {
		self.habit_goals
			.get(&habit.id)
			.and_then(|goal| self.find_goal(*goal))
			.map_or_else(|| self.resolve_area(habit.area), |(area, _)| area.id)
	}

	fn resolve_goal(
		&self,
		area: u64,
		assigned: Option<u64>,
		linked: impl Fn(&Objective) -> bool,
	) -> Option<u64> {
		assigned
			.filter(|id| self.find_goal(*id).is_some())
			.or_else(|| {
				let area = self.area(area)?;
				area.objectives
					.iter()
					.find(|objective| linked(objective) && area.goal(objective.goal).is_some())
					.map(|objective| objective.goal)
					.or_else(|| area.goals.first().map(|goal| goal.id))
			})
	}

	/// Record the inferred goal for legacy items once their goals are available.
	pub fn migrate_item_goals(&mut self, habits: &[crate::habits::Habit]) -> bool {
		let projects: Vec<_> = self
			.items
			.iter()
			.filter(|project| !self.project_goals.contains_key(&project.id))
			.filter_map(|project| self.project_goal(project).map(|goal| (project.id, goal)))
			.collect();
		let habits: Vec<_> = habits
			.iter()
			.filter(|habit| !self.habit_goals.contains_key(&habit.id))
			.filter_map(|habit| self.habit_goal(habit).map(|goal| (habit.id.clone(), goal)))
			.collect();
		let changed = !projects.is_empty() || !habits.is_empty();
		self.project_goals.extend(projects);
		self.habit_goals.extend(habits);
		changed
	}

	pub fn set_project_goal(&mut self, id: u64, goal: Option<u64>) {
		if let Some(goal) = goal {
			self.project_goals.insert(id, goal);
		} else {
			self.project_goals.remove(&id);
		}
	}

	pub fn set_habit_goal(&mut self, id: &str, goal: Option<u64>) -> bool {
		if self.habit_goals.get(id).copied() == goal {
			return false;
		}
		if let Some(goal) = goal {
			self.habit_goals.insert(id.to_owned(), goal);
		} else {
			self.habit_goals.remove(id);
		}
		true
	}

	pub fn area(&self, id: u64) -> Option<&LifeArea> {
		if id == OTHER_AREA {
			Some(&GENERATED_AREA)
		} else {
			self.areas.iter().find(|area| area.id == id)
		}
	}

	/// User-editable areas in their saved order, followed by the generated area.
	pub fn life_areas(&self) -> impl Iterator<Item = &LifeArea> {
		self.areas.iter().chain(std::iter::once(&*GENERATED_AREA))
	}

	/// Whether any project or habit is listed in the generated area. The Life
	/// tab leaves the area out when it would be empty.
	pub fn has_unassigned(&self, habits: &[crate::habits::Habit]) -> bool {
		self.items.iter().any(|project| {
			self.project_goal(project).is_none() && self.resolve_area(project.area) == OTHER_AREA
		}) || habits
			.iter()
			.any(|habit| self.habit_goal(habit).is_none() && self.habit_area(habit) == OTHER_AREA)
	}

	pub fn area_mut(&mut self, id: u64) -> Option<&mut LifeArea> {
		self.areas.iter_mut().find(|area| area.id == id)
	}

	/// The area something filed under `area` is listed in: that area when it
	/// exists, otherwise [`OTHER_AREA`]. An assignment can refer to an area
	/// that has not synced to this device yet.
	pub fn resolve_area(&self, area: u64) -> u64 {
		if self.area(area).is_some() {
			area
		} else {
			OTHER_AREA
		}
	}

	/// Puts back the Personal area if the data somehow lost it and repairs
	/// duplicate goal and objective ids.
	pub fn ensure_personal_area(&mut self) {
		if self.area(PERSONAL_AREA).is_none() {
			self.areas.insert(0, personal_area());
		}
		self.ensure_unique_life_ids();
	}

	/// Gives a new id to any goal or objective that shares its id with one in
	/// an earlier area. Ids used to be unique only within their area, but
	/// the Life tab finds goals and objectives by id alone. An objective
	/// keeps pointing at its goal, since both are in the same area.
	pub fn ensure_unique_life_ids(&mut self) -> bool {
		let mut changed = false;
		let mut goals = std::collections::HashSet::new();
		let mut objectives = std::collections::HashSet::new();
		let mut next = unique_id(self.areas.iter().flat_map(|a| {
			a.goals
				.iter()
				.map(|g| g.id)
				.chain(a.objectives.iter().map(|o| o.id))
		}));
		for area in &mut self.areas {
			let mut renamed = BTreeMap::new();
			for goal in &mut area.goals {
				if !goals.insert(goal.id) {
					renamed.insert(goal.id, next);
					goal.id = next;
					goals.insert(next);
					next += 1;
					changed = true;
				}
			}
			for objective in &mut area.objectives {
				if let Some(goal) = renamed.get(&objective.goal) {
					objective.goal = *goal;
				}
				if !objectives.insert(objective.id) {
					objective.id = next;
					objectives.insert(next);
					next += 1;
					changed = true;
				}
			}
		}
		changed
	}

	/// Preserves legacy objectives without a valid goal under a new General
	/// goal in each affected area. The saved flag prevents doing this again,
	/// even after General has been renamed or removed.
	pub fn migrate_objective_goals(&mut self) -> bool {
		if self.objective_goals_migrated {
			return false;
		}
		let mut next = unique_id(self.areas.iter().flat_map(|a| a.goals.iter().map(|g| g.id)));
		for area in &mut self.areas {
			let goals: std::collections::HashSet<_> = area.goals.iter().map(|g| g.id).collect();
			if area.objectives.iter().any(|o| !goals.contains(&o.goal)) {
				let goal = next;
				next += 1;
				area.goals.push(Goal::new(goal, "General".into()));
				for objective in &mut area.objectives {
					if !goals.contains(&objective.goal) {
						objective.goal = goal;
					}
				}
			}
		}
		self.objective_goals_migrated = true;
		true
	}

	/// Tidies an area name and checks that no other area (`except` is the
	/// one being renamed) already has it.
	pub fn clean_area_name(&self, input: &str, except: Option<u64>) -> Result<String, String> {
		let name = input.trim();
		if name.is_empty() {
			return Err("A life area needs a name".to_owned());
		}
		let taken = self
			.life_areas()
			.any(|area| Some(area.id) != except && area.name.to_lowercase() == name.to_lowercase());
		if taken {
			return Err(format!("There is already a life area named {name}"));
		}
		Ok(name.to_owned())
	}

	/// Adds a life area at the end of the list and returns its id.
	pub fn add_area(&mut self, name: String) -> u64 {
		let id = unique_id(self.areas.iter().map(|area| area.id));
		self.areas.push(LifeArea::new(id, name));
		id
	}

	/// Removes a user-created area and unassigns its projects. Its habits are
	/// kept elsewhere and are unassigned by the caller.
	pub fn remove_area(&mut self, id: u64) {
		if !matches!(id, PERSONAL_AREA | OTHER_AREA) {
			if let Some(area) = self.areas.iter().find(|area| area.id == id) {
				self.project_goals
					.retain(|_, goal| area.goal(*goal).is_none());
				self.habit_goals
					.retain(|_, goal| area.goal(*goal).is_none());
			}
			self.areas.retain(|area| area.id != id);
			for project in &mut self.items {
				if project.area == id {
					project.area = OTHER_AREA;
				}
			}
		}
	}

	/// Moves an area to where `over` is in the list: after it when moving
	/// down, before it when moving up.
	pub fn move_area(&mut self, id: u64, over: u64) {
		let position = |areas: &[LifeArea], id| areas.iter().position(|area| area.id == id);
		let (Some(from), Some(to)) = (position(&self.areas, id), position(&self.areas, over))
		else {
			return;
		};
		let area = self.areas.remove(from);
		self.areas.insert(to, area);
	}

	/// The area holding the goal with this id, with the goal.
	pub fn find_goal(&self, id: u64) -> Option<(&LifeArea, &Goal)> {
		self.areas
			.iter()
			.find_map(|area| area.goal(id).map(|goal| (area, goal)))
	}

	/// The area holding the objective with this id, with the objective.
	pub fn find_objective(&self, id: u64) -> Option<(&LifeArea, &Objective)> {
		self.areas
			.iter()
			.find_map(|area| area.objective(id).map(|objective| (area, objective)))
	}

	pub fn goal_mut(&mut self, id: u64) -> Option<&mut Goal> {
		self.areas
			.iter_mut()
			.find_map(|area| area.goals.iter_mut().find(|goal| goal.id == id))
	}

	pub fn objective_mut(&mut self, id: u64) -> Option<&mut Objective> {
		self.areas.iter_mut().find_map(|area| {
			area.objectives
				.iter_mut()
				.find(|objective| objective.id == id)
		})
	}

	/// Every objective, with the area it is in.
	pub fn all_objectives(&self) -> impl Iterator<Item = (&LifeArea, &Objective)> {
		self.areas
			.iter()
			.flat_map(|area| area.objectives.iter().map(move |o| (area, o)))
	}

	/// The objectives still to be reached, soonest due first, in the groups
	/// of the timeline that hold any.
	pub fn timeline(
		&self,
		today: NaiveDate,
		week: NaiveDate,
	) -> Vec<(DueGroup, Vec<(&LifeArea, &Objective)>)> {
		let mut objectives: Vec<_> = self
			.all_objectives()
			.filter(|(_, o)| o.status.is_open() || o.status == Status::Paused)
			.collect();
		objectives.sort_by_key(|(_, o)| (o.due.is_none(), o.due));
		DueGroup::ALL
			.into_iter()
			.map(|group| {
				let items: Vec<_> = objectives
					.iter()
					.copied()
					.filter(|(_, o)| DueGroup::of(o.due, today, week) == group)
					.collect();
				(group, items)
			})
			.filter(|(_, items)| !items.is_empty())
			.collect()
	}

	/// Whether a page of the Life screen has something waiting: an overdue
	/// objective, or a review that is still to do on the last day of the week,
	/// which starts on `week`.
	pub fn needs_attention(
		&self,
		page: crate::life::Page,
		today: NaiveDate,
		week: NaiveDate,
	) -> bool {
		match page {
			crate::life::Page::Areas => false,
			crate::life::Page::Timeline => self.all_objectives().any(|(_, objective)| {
				objective.status.is_open() && objective.due.is_some_and(|due| due < today)
			}),
			crate::life::Page::Review => {
				today >= week + chrono::Days::new(6)
					&& !self.review(week).is_some_and(|review| review.done)
			}
		}
	}

	/// The reviews written before the week starting `week`, newest first.
	pub fn earlier_reviews(&self, week: NaiveDate) -> impl Iterator<Item = &Review> {
		self.reviews
			.iter()
			.rev()
			.filter(move |r| r.date < week && !r.reflection.trim().is_empty())
			.take(6)
	}

	/// The objectives a project carries out.
	pub fn objectives_of_project(
		&self,
		project: u64,
	) -> impl Iterator<Item = (&LifeArea, &Objective)> {
		self.all_objectives()
			.filter(move |(_, objective)| objective.projects.contains(&project))
	}

	pub fn review(&self, week: NaiveDate) -> Option<&Review> {
		self.reviews.iter().find(|review| review.date == week)
	}

	/// The review of the week starting `week`, made if there is none yet.
	pub fn review_mut(&mut self, week: NaiveDate) -> &mut Review {
		let index = match self
			.reviews
			.binary_search_by_key(&week, |review| review.date)
		{
			Ok(index) => index,
			Err(index) => {
				self.reviews.insert(
					index,
					Review {
						date: week,
						reflection: String::new(),
						done: false,
					},
				);
				index
			}
		};
		&mut self.reviews[index]
	}

	/// Adds a goal to an area and returns its id.
	pub fn add_goal(&mut self, area: u64, name: String) -> Option<u64> {
		// Unique across every area, so a goal can be found by id alone.
		let id = unique_id(self.areas.iter().flat_map(|a| a.goals.iter().map(|g| g.id)));
		let area = self.area_mut(area)?;
		area.goals.push(Goal::new(id, name));
		Some(id)
	}

	/// Removes an empty goal. Its objectives must be moved or removed first.
	pub fn remove_goal(&mut self, id: u64) -> bool {
		let Some(area) = self.areas.iter_mut().find(|area| area.goal(id).is_some()) else {
			return false;
		};
		if area.objectives_of(id).next().is_some() {
			return false;
		}
		area.goals.retain(|goal| goal.id != id);
		self.project_goals.retain(|_, goal| *goal != id);
		self.habit_goals.retain(|_, goal| *goal != id);
		true
	}

	/// Adds an objective under an existing goal of its area and returns its id.
	pub fn add_objective(&mut self, area: u64, goal: u64, name: String) -> Option<u64> {
		// Unique across every area, so an objective can be found by id alone.
		let id = unique_id(
			self.areas
				.iter()
				.flat_map(|a| a.objectives.iter().map(|o| o.id)),
		);
		let area = self.area_mut(area)?;
		area.goal(goal)?;
		area.objectives.push(Objective::new(id, name, goal));
		Some(id)
	}

	/// An id that no project has had before, as far as the file can tell.
	///
	/// Ids are never handed out again after a removal that took the highest
	/// one, so a task left pointing at a removed project does not suddenly
	/// belong to a new one. The clock keeps them unique between runs.
	fn next_id(&self) -> u64 {
		unique_id(self.items.iter().map(|project| project.id))
	}
}

/// An id above every one in `taken`, from the clock so that ids stay unique
/// between runs and devices.
fn unique_id(taken: impl Iterator<Item = u64>) -> u64 {
	let now = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.map_or(0, |elapsed| elapsed.as_millis() as u64);
	let highest = taken.max().unwrap_or(0);

	now.max(highest + 1)
}

/// Google Calendar connection and which calendars are shown on the calendar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarSettings {
	/// OAuth client ID for a Desktop app created in Google Cloud. Empty until
	/// the user pastes one in Settings.
	pub client_id: String,
	/// Client secret from the same Desktop OAuth client. Google still issues
	/// one for installed apps; it is not treated as a real secret, but the
	/// token endpoint often wants it next to PKCE.
	pub client_secret: String,
	/// Calendar IDs the hamburger menu has toggled off.
	pub disabled: Vec<String>,
	/// Calendar-view source IDs, ordered from left to right for overlapping events.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub source_order: Vec<String>,
	/// Whether standalone Google Tasks are visible; tasks inside time blocks stay visible.
	pub show_tasks: bool,
	pub hide_overdue_tasks: bool,
	/// The discovered id of the app-owned Zenosyne calendar. Every event the
	/// app writes (time blocks and scheduled tasks) lives here. Managed by the
	/// app from the calendar list; not exposed as a user setting.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub app_calendar: Option<String>,
	/// The Google account every device should use, by its address. Managed by
	/// the app (see `calendar::shared_sign_in`); not exposed as a user setting.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub google_account: String,
	/// That account's sign-in, shared between devices: its address and
	/// refresh token, sealed with the encryption password. Managed by the app.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub google_sign_in: String,
	/// Google Tasks list for tasks moved to the backlog. None uses Backlog.
	pub backlog_list: Option<String>,
	/// Google Tasks list that collects triaged tasks until they are scheduled.
	/// None uses Triaged.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub triaged_list: Option<String>,
	/// Google Tasks list that collects new tasks until they are triaged. None
	/// uses Inbox.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub inbox_list: Option<String>,
	#[serde(default)]
	pub inbox_sort: crate::calendar::task_sort::InboxSort,
	#[serde(default)]
	pub overdue_sort: crate::calendar::task_sort::InboxSort,
	#[serde(default)]
	pub today_sort: crate::calendar::task_sort::InboxSort,
	/// The order within each of the backlog's horizons.
	#[serde(default = "soonest_due")]
	pub backlog_sort: crate::calendar::task_sort::InboxSort,
	/// Which metadata a task needs before it can leave the Inbox.
	#[serde(default)]
	pub triage: TriageRequirements,
	/// Minutes a task without an estimate lasts once it is given a time or
	/// goes into a time block, one of [`Self::TASK_MINUTES`]. Read it through
	/// [`Self::task_minutes`].
	pub default_task_minutes: u32,
	/// The hour the day ends, 0-5. 0 is midnight, the usual boundary. Set it
	/// to 3 and the day runs 3am to 3am, so the small hours stay with the
	/// evening they belong to. This only moves the view: an event keeps its
	/// real date and time, it is just drawn at the foot of the day it belongs
	/// to.
	pub day_end_hour: u32,
	/// Bedtime and wake-up time by wake-up weekday, Monday first.
	pub sleep_schedule: [crate::calendar::sleep::Times; 7],
	/// Dated weekday changes keep earlier nights on their previous schedule.
	pub sleep_schedule_changes: Vec<crate::calendar::sleep::ScheduleChange>,
	/// The first column of the month and two-week views, and the date pickers.
	pub first_day_of_week: crate::calendar::first_day::FirstDayOfWeek,
	/// Total visible days: 7 or 8 from the selected day, or 9 for 8 from the
	/// selected day plus the day before it.
	pub weekly_days: u32,
	/// Width of each day in the horizontally scrollable weekly view.
	pub weekly_day_width: u32,
	/// Show task cards instead of the weekly time grid.
	pub weekly_task_list: bool,
	/// Days side by side in the desktop day view, 1 to 3, as on the phone.
	pub day_columns: u32,
	/// Card placement in each day of the week board. Unlisted cards follow in time order.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub weekly_task_order: BTreeMap<String, Vec<String>>,
	/// Custom colors for Google Tasks lists, keyed by the calendar id
	/// (`tasks:<list>`). Google hands every list back with the same blue, so
	/// this is where a list gets a color of its own. A missing key means the
	/// shared task blue.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub task_colors: BTreeMap<String, HexColor>,
	/// Local calendar color overrides, keyed by Google Calendar ID.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub calendar_colors: BTreeMap<String, HexColor>,
	/// Color of all-day events on the Zenosyne calendar. None uses the
	/// built-in event color.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub event_color: Option<HexColor>,
	/// Color of sleep events on the Zenosyne calendar. None uses the built-in
	/// sleep gray.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sleep_color: Option<HexColor>,
	/// Color of time-block events on the Zenosyne calendar. None uses the
	/// built-in block color.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub time_block_color: Option<HexColor>,
	/// Color of scheduled task events on the Zenosyne calendar. None uses
	/// Google's task blue.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub task_event_color: Option<HexColor>,
	/// Color of habit events on the Zenosyne calendar. None uses the built-in
	/// grape. A habit with its own Google `colorId` keeps that color.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub habit_color: Option<HexColor>,
	/// Color of travel boxes. None uses the built-in light gray.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub travel_color: Option<HexColor>,
	/// The calendar new events are created on, by id. `None` means the primary
	/// calendar, falling back to the first writable one. Set from the calendar
	/// settings pane.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub default_calendar: Option<String>,
	/// Opening hours and other weekly stretches, drawn as rails beside the
	/// day view's hours. Each is switched on or off like a calendar, as
	/// `timetable:<id>` in `disabled`.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub timetables: Vec<crate::timetables::Timetable>,
	/// Whether the Invisible calendar's events have been copied into
	/// timetables. Managed by the app.
	#[serde(default, skip_serializing_if = "is_false")]
	pub invisible_imported: bool,
}

fn soonest_due() -> crate::calendar::task_sort::InboxSort {
	crate::calendar::task_sort::InboxSort::Due
}

fn is_false(value: &bool) -> bool {
	!value
}

impl Default for CalendarSettings {
	fn default() -> Self {
		Self {
			client_id: String::new(),
			client_secret: String::new(),
			disabled: Vec::new(),
			source_order: Vec::new(),
			show_tasks: true,
			hide_overdue_tasks: false,
			app_calendar: None,
			google_account: String::new(),
			google_sign_in: String::new(),
			backlog_list: None,
			triaged_list: None,
			inbox_list: None,
			inbox_sort: Default::default(),
			overdue_sort: Default::default(),
			today_sort: Default::default(),
			backlog_sort: soonest_due(),
			triage: TriageRequirements::default(),
			default_task_minutes: Self::DEFAULT_TASK_MINUTES,
			day_end_hour: 0,
			sleep_schedule: [Default::default(); 7],
			sleep_schedule_changes: Vec::new(),
			first_day_of_week: Default::default(),
			weekly_days: 8,
			weekly_day_width: 150,
			weekly_task_list: false,
			day_columns: 1,
			weekly_task_order: BTreeMap::new(),
			task_colors: BTreeMap::new(),
			calendar_colors: BTreeMap::new(),
			event_color: None,
			sleep_color: None,
			time_block_color: None,
			task_event_color: None,
			habit_color: None,
			travel_color: None,
			default_calendar: None,
			timetables: Vec::new(),
			invisible_imported: false,
		}
	}
}

/// Which days the week view shows, relative to the selected day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekRange {
	/// The selected day and the six after it: Wed to next Tue.
	Seven,
	/// The selected day and the seven after it: Wed to next Wed.
	Eight,
	/// `Eight`, with the day before the selected day in front: Tue to next Wed.
	EightAndYesterday,
}

impl WeekRange {
	pub const ALL: [Self; 3] = [Self::Seven, Self::Eight, Self::EightAndYesterday];

	/// The number of columns the range shows.
	pub fn days(self) -> u32 {
		match self {
			Self::Seven => 7,
			Self::Eight => 8,
			Self::EightAndYesterday => 9,
		}
	}
}

impl std::fmt::Display for WeekRange {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Seven => "7 days",
			Self::Eight => "8 days",
			Self::EightAndYesterday => "8 days + ystd.",
		})
	}
}

/// Which metadata a task must have before it can be triaged out of the Inbox.
/// Everything is required by default: the Inbox is where each task is given a
/// project, a priority and an estimate before it goes anywhere else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriageRequirements {
	pub estimate: bool,
	pub project: bool,
	pub priority: bool,
}

impl Default for TriageRequirements {
	fn default() -> Self {
		Self {
			estimate: true,
			project: true,
			priority: true,
		}
	}
}

impl CalendarSettings {
	/// What the settings say about [`Self::day_end_hour`], as it is easily
	/// taken for the end of every day in the app.
	pub const DAY_END_INFO: &str = "This is for the timeline and its blocks. Set to 3 AM, the hours after midnight stay with the evening before. Dashboards, and the numbers behind objectives and habits, end their day at midnight whatever is set here.";

	/// Synthetic source shared by every Google Tasks list.
	pub const GOOGLE_TASKS_ID: &str = "tasks:";

	/// The default task durations offered in Settings, in minutes.
	pub const TASK_MINUTES: [u32; 6] = [5, 10, 15, 20, 30, 60];

	/// The default task duration until another is chosen in Settings.
	pub const DEFAULT_TASK_MINUTES: u32 = 30;

	/// The Google Tasks list tasks are moved to for the backlog, unless
	/// another is chosen in Settings.
	pub const DEFAULT_BACKLOG_LIST: &str = "Backlog";

	/// The Google Tasks list triaged tasks are kept on, unless another is
	/// chosen in Settings.
	pub const DEFAULT_TRIAGED_LIST: &str = "Triaged";

	/// The name of the single calendar every event the app writes lives on.
	/// Created on first use; not customizable from Settings.
	pub const APP_CALENDAR_NAME: &str = "Zenosyne";

	/// The app calendar's name from before the project was called Zenosyne.
	/// A calendar the app created then is still recognized as its own.
	pub const LEGACY_APP_CALENDAR_NAME: &str = "TimeParagon";

	/// Whether `name` is the app calendar.
	pub fn is_app_calendar_name(name: &str) -> bool {
		let name = name.trim();
		name == Self::APP_CALENDAR_NAME || name == Self::LEGACY_APP_CALENDAR_NAME
	}

	/// How often the apps ask Google for what changed in the background.
	pub const REFRESH_EVERY: Duration = Duration::from_secs(2 * 60);

	/// The latest hour a day can end: 5am, which is as far into the morning
	/// as a late night is worth pushing the boundary. Midnight (0) is the
	/// default.
	pub const MAX_DAY_END_HOUR: u32 = 5;

	/// How many days the week view shows, yesterday included.
	pub fn weekly_days(&self) -> u32 {
		self.weekly_days.clamp(7, 9)
	}

	/// How far the week view's arrows move: the days shown from the selected
	/// day on. Yesterday is context, so it repeats as the next page's first
	/// column rather than being skipped.
	pub fn weekly_step(&self) -> u32 {
		self.weekly_days().min(8)
	}

	pub fn week_range(&self) -> WeekRange {
		match self.weekly_days() {
			7 => WeekRange::Seven,
			8 => WeekRange::Eight,
			_ => WeekRange::EightAndYesterday,
		}
	}

	pub fn set_week_range(&mut self, range: WeekRange) {
		self.weekly_days = range.days();
	}

	/// The days the week view shows for `anchor`.
	pub fn week_dates(&self, anchor: chrono::NaiveDate) -> Vec<chrono::NaiveDate> {
		crate::calendar::week_dates(anchor, self.weekly_days())
	}

	pub fn weekly_day_width(&self) -> u32 {
		self.weekly_day_width.clamp(100, 400)
	}

	/// The most days the day view puts side by side.
	pub const MAX_DAY_COLUMNS: u32 = 3;

	/// How many days the day view shows, clamped to what it supports.
	pub fn day_columns(&self) -> u32 {
		self.day_columns.clamp(1, Self::MAX_DAY_COLUMNS)
	}

	/// How long a task with this `estimate` lasts when it is scheduled: the
	/// estimate, or the default duration when it has none (0).
	pub fn task_minutes(&self, estimate: u32) -> u32 {
		if estimate > 0 {
			estimate
		} else {
			self.default_task_minutes()
		}
	}

	/// The default task duration, ignoring a saved one that is not offered.
	pub fn default_task_minutes(&self) -> u32 {
		if Self::TASK_MINUTES.contains(&self.default_task_minutes) {
			self.default_task_minutes
		} else {
			Self::DEFAULT_TASK_MINUTES
		}
	}

	/// Minutes past midnight at which the day ends, clamped to a real hour.
	pub fn day_end_minutes(&self) -> i32 {
		self.day_start_hour() as i32 * 60
	}

	/// The hour the day's window opens, which is the hour the previous day
	/// ended. The grid's top row is labelled with this hour.
	pub fn day_start_hour(&self) -> u32 {
		self.day_end_hour.min(Self::MAX_DAY_END_HOUR)
	}

	/// [`Self::day_start_hour`] as saved in the settings of the database
	/// `connection` is open on, read on its own by code already inside a
	/// transaction there.
	pub(crate) fn stored_day_start_hour(connection: &rusqlite::Connection) -> u32 {
		use rusqlite::OptionalExtension;
		let saved: Option<String> = connection
			.query_row(
				"SELECT value FROM settings WHERE key='calendar.day_end_hour'",
				[],
				|row| row.get(0),
			)
			.optional()
			.ok()
			.flatten();
		let hour = saved
			.and_then(|text| serde_json::from_str::<u32>(&text).ok())
			.unwrap_or(Self::default().day_end_hour);
		hour.min(Self::MAX_DAY_END_HOUR)
	}

	pub fn set_calendar_enabled(&mut self, id: &str, enabled: bool) {
		if enabled {
			self.disabled.retain(|hidden| hidden != id);
		} else if !self.disabled.iter().any(|hidden| hidden == id) {
			self.disabled.push(id.to_owned());
		}
	}

	/// The custom color set for a Google Tasks list, if it has one.
	pub fn task_color(&self, calendar_id: &str) -> Option<Color> {
		self.task_colors
			.get(calendar_id)
			.or_else(|| self.task_colors.get(Self::GOOGLE_TASKS_ID))
			.map(|color| color.0)
	}

	/// Sets a task list's custom color, or clears it back to Google's blue.
	pub fn set_task_color(&mut self, calendar_id: &str, color: Option<Color>) {
		// Picking the aggregate swatch applies to every list.
		if calendar_id == Self::GOOGLE_TASKS_ID {
			self.task_colors.clear();
		}
		match color {
			Some(color) => {
				self.task_colors
					.insert(calendar_id.to_owned(), HexColor(color));
			}
			None => {
				self.task_colors.remove(calendar_id);
			}
		}
	}

	/// The color all-day events are drawn in, or the built-in event color.
	pub fn event_color(&self) -> Color {
		self.event_color
			.map_or(colors::DEFAULT_EVENT, |color| color.0)
	}

	/// The color sleep events are drawn in, or the built-in travel gray.
	pub fn sleep_color(&self) -> Color {
		self.sleep_color
			.map_or(crate::calendar::sleep::COLOR, |color| color.0)
	}

	/// The color time-block events are drawn in, or the built-in block color.
	pub fn time_block_color(&self) -> Color {
		self.time_block_color
			.map_or(colors::TIME_BLOCK, |color| color.0)
	}

	/// The color scheduled task events are drawn in, or Google's task blue.
	pub fn task_event_color(&self) -> Color {
		self.task_event_color.map_or(colors::TASK, |color| color.0)
	}

	/// The color habit events are drawn in, unless the habit has a Google
	/// color of its own.
	pub fn habit_color(&self) -> Color {
		self.habit_color.map_or(colors::HABIT, |color| color.0)
	}

	/// The opaque fill of a travel box.
	pub fn travel_color(&self) -> Color {
		let mut color = self.travel_color.map_or(colors::TRAVEL, |color| color.0);
		color.a = 1.0;
		color
	}

	/// Sets the sleep color, or clears it back to the built-in travel gray.
	pub fn set_sleep_color(&mut self, color: Option<Color>) {
		self.sleep_color = color.map(HexColor);
	}

	/// Sets the time-block color, or clears it back to the built-in default.
	pub fn set_time_block_color(&mut self, color: Option<Color>) {
		self.time_block_color = color.map(HexColor);
	}

	/// Sets the scheduled task color, or clears it back to Google's blue.
	pub fn set_task_event_color(&mut self, color: Option<Color>) {
		self.task_event_color = color.map(HexColor);
	}

	/// Sets the habit color, or clears it back to the built-in grape.
	pub fn set_habit_color(&mut self, color: Option<Color>) {
		self.habit_color = color.map(HexColor);
	}
}

/// Where the app keeps its config, database, tokens and caches.
///
/// Mirrors the accessors of [`directories::ProjectDirs`], so callers read the
/// same way, but can also point at a scratch directory (see [`isolated`]).
#[derive(Debug, Clone)]
pub struct ProjectDirs {
	config: PathBuf,
	data: PathBuf,
	data_local: PathBuf,
	cache: PathBuf,
	state: Option<PathBuf>,
}

impl ProjectDirs {
	fn under(root: &Path) -> Self {
		Self {
			config: root.join("config"),
			data: root.join("data"),
			data_local: root.join("data-local"),
			cache: root.join("cache"),
			state: Some(root.join("state")),
		}
	}

	pub fn config_dir(&self) -> &Path {
		&self.config
	}

	pub fn data_dir(&self) -> &Path {
		&self.data
	}

	pub fn data_local_dir(&self) -> &Path {
		&self.data_local
	}

	pub fn cache_dir(&self) -> &Path {
		&self.cache
	}

	pub fn state_dir(&self) -> Option<&Path> {
		self.state.as_deref()
	}
}

pub fn project_dirs() -> Option<ProjectDirs> {
	if let Some(root) = crate::test_storage::root() {
		return Some(ProjectDirs::under(root));
	}
	let dirs = ProjectDirs::from(directories::ProjectDirs::from(
		"dev", "Zenosyne", "zenosyne",
	)?);
	static MIGRATED: OnceLock<()> = OnceLock::new();
	MIGRATED.get_or_init(|| {
		// The most recent name first: a directory moves only while the new
		// one does not exist yet.
		for (application, name) in LEGACY_NAMES {
			if let Some(legacy) = directories::ProjectDirs::from("dev", application, name) {
				migrate_legacy_dirs(&ProjectDirs::from(legacy), &dirs, name);
			}
		}
	});
	Some(dirs)
}

impl ProjectDirs {
	fn from(dirs: directories::ProjectDirs) -> Self {
		Self {
			config: dirs.config_dir().to_owned(),
			data: dirs.data_dir().to_owned(),
			data_local: dirs.data_local_dir().to_owned(),
			cache: dirs.cache_dir().to_owned(),
			state: dirs.state_dir().map(Path::to_owned),
		}
	}
}

/// The project's earlier names, newest first: it was TimeSlay, then
/// TimeParagon. Each named its directories and its database file.
const LEGACY_NAMES: [(&str, &str); 2] = [("TimeParagon", "timeparagon"), ("TimeSlay", "timeslay")];

/// Moves what the app kept under an old name, such as `timeparagon`, to the
/// Zenosyne directories. A directory is only moved when its new one does not exist
/// yet, so nothing is ever overwritten; `scripts/install.sh` does the same.
/// Inside the data directory the database is renamed too, its WAL first so
/// that an interruption never separates committed pages from the database.
fn migrate_legacy_dirs(legacy: &ProjectDirs, current: &ProjectDirs, name: &str) {
	let pairs = [
		(Some(&legacy.config), Some(&current.config)),
		(Some(&legacy.data), Some(&current.data)),
		(Some(&legacy.data_local), Some(&current.data_local)),
		(Some(&legacy.cache), Some(&current.cache)),
		(legacy.state.as_ref(), current.state.as_ref()),
	];
	for (old, new) in pairs {
		let (Some(old), Some(new)) = (old, new) else {
			continue;
		};
		// On Linux the data and local data directories are the same.
		if !old.is_dir() || new.exists() {
			continue;
		}
		let moved = new
			.parent()
			.map_or(Ok(()), std::fs::create_dir_all)
			.and_then(|()| std::fs::rename(old, new));
		match moved {
			Ok(()) => log::info!("moved {} to {}", old.display(), new.display()),
			Err(error) => log::error!(
				"could not move {} to {}: {error}",
				old.display(),
				new.display()
			),
		}
	}
	let directory = &current.data_local;
	let database = directory.join("zenosyne.sqlite3");
	let legacy_database = format!("{name}.sqlite3");
	if database.exists() || !directory.join(&legacy_database).exists() {
		return;
	}
	for suffix in ["-wal", "-shm", "-journal", ""] {
		let old = directory.join(format!("{legacy_database}{suffix}"));
		if !old.exists() {
			continue;
		}
		let new = directory.join(format!("zenosyne.sqlite3{suffix}"));
		if let Err(error) = std::fs::rename(&old, &new) {
			log::error!(
				"could not rename {} to {}: {error}",
				old.display(),
				new.display()
			);
			return;
		}
	}
	// Only a lock; the sync worker makes a new one under the new name.
	let _ = std::fs::remove_file(directory.join(format!("{name}-sync.owner")));
	log::info!("renamed the database to {}", database.display());
}

/// Whether this process uses disposable storage and local sync responses.
pub fn isolated() -> bool {
	crate::test_storage::root().is_some()
}

/// The settings file older versions kept. The first start of this version
/// imports it into the database and renames it (see [`crate::settings`]).
pub fn config_path() -> Option<PathBuf> {
	Some(project_dirs()?.config_dir().join("config.toml"))
}

/// The local database, which holds the settings.
fn database() -> io::Result<PathBuf> {
	crate::task_db::path()
		.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no data directory available"))
}

/// Changes the saved settings: reads them, lets `change` change them and saves
/// what it changed, with other writers held off in between. Settings this
/// type does not have (the desktop's) are left exactly as they are.
pub fn update<R>(change: impl FnOnce(&mut Config) -> R) -> io::Result<R> {
	update_at(&database()?, change)
}

fn update_at<R>(database: &Path, change: impl FnOnce(&mut Config) -> R) -> io::Result<R> {
	crate::settings::update(database, change)
}

/// Stores the Google OAuth client.
pub fn save_google_client(client_id: &str, client_secret: &str) -> io::Result<()> {
	save_google_client_at(&database()?, client_id, client_secret)
}

fn save_google_client_at(database: &Path, client_id: &str, client_secret: &str) -> io::Result<()> {
	update_at(database, |config| {
		config.calendar.client_id = client_id.trim().to_owned();
		config.calendar.client_secret = client_secret.trim().to_owned();
	})
}

/// Stores the travel method used until a trip chooses its own.
pub fn save_default_travel_mode(mode: crate::places::TravelMode) -> io::Result<()> {
	save_default_travel_mode_at(&database()?, mode)
}

fn save_default_travel_mode_at(database: &Path, mode: crate::places::TravelMode) -> io::Result<()> {
	update_at(database, |config| config.travel.default_mode = mode)
}

/// Stores which map "Open in Maps" opens a trip on.
pub fn save_map_app(app: crate::places::MapApp) -> io::Result<()> {
	save_map_app_at(&database()?, app)
}

fn save_map_app_at(database: &Path, app: crate::places::MapApp) -> io::Result<()> {
	update_at(database, |config| config.travel.map_app = app)
}

/// Points Home at a saved place, or clears it. The place itself stays saved.
pub fn save_home(place: Option<u64>) -> io::Result<()> {
	save_home_at(&database()?, place)
}

fn save_home_at(database: &Path, place: Option<u64>) -> io::Result<()> {
	update_at(database, |config| config.travel.home = place)
}

/// Saves which sources are switched off.
pub fn save_calendar_visibility(settings: &CalendarSettings) -> io::Result<()> {
	save_calendar_visibility_at(&database()?, settings)
}

fn save_calendar_visibility_at(database: &Path, settings: &CalendarSettings) -> io::Result<()> {
	update_at(database, |config| {
		config.calendar.disabled = settings.disabled.clone();
		config.calendar.show_tasks = settings.show_tasks;
	})
}

/// Saves the order of one task list, leaving the others as they are.
pub fn save_task_sort(
	list: crate::task_list::TaskListKind,
	sort: crate::calendar::task_sort::InboxSort,
) -> io::Result<()> {
	save_task_sort_at(&database()?, list, sort)
}

fn save_task_sort_at(
	database: &Path,
	list: crate::task_list::TaskListKind,
	sort: crate::calendar::task_sort::InboxSort,
) -> io::Result<()> {
	update_at(database, |config| {
		config.calendar.set_task_sort(list, sort);
	})
}

/// Saves the weekly sleep schedule and its dated changes.
pub fn save_sleep_schedule(settings: &CalendarSettings) -> io::Result<()> {
	save_sleep_schedule_at(&database()?, settings)
}

fn save_sleep_schedule_at(database: &Path, settings: &CalendarSettings) -> io::Result<()> {
	update_at(database, |config| {
		config.calendar.sleep_schedule = settings.sleep_schedule;
		config.calendar.sleep_schedule_changes = settings.sleep_schedule_changes.clone();
	})
}

/// Saves whether travel is shown on the calendar.
pub fn save_travel_show(show: bool) -> io::Result<()> {
	save_travel_show_at(&database()?, show)
}

fn save_travel_show_at(database: &Path, show: bool) -> io::Result<()> {
	update_at(database, |config| config.travel.show = show)
}

/// Replaces the reminder settings.
pub fn save_reminders(settings: &crate::reminders::ReminderSettings) -> io::Result<()> {
	save_reminders_at(&database()?, settings)
}

fn save_reminders_at(
	database: &Path,
	settings: &crate::reminders::ReminderSettings,
) -> io::Result<()> {
	update_at(database, |config| config.reminders = settings.clone())
}

/// Saves a place Mapbox found and returns its id, reusing one already saved.
pub fn save_found_place(found: &crate::places::Found) -> io::Result<u64> {
	save_found_place_at(&database()?, found)
}

fn save_found_place_at(database: &Path, found: &crate::places::Found) -> io::Result<u64> {
	update_at(database, |config| {
		crate::places::add_place(
			&mut config.travel.places,
			&found.name,
			&found.address,
			&found.place_id,
			found.lat,
			found.lng,
		)
	})
}

/// Records the saved place a calendar event was given, or forgets it. The iced
/// app prefers this over the event's location text, so a change has to reach it.
pub fn save_event_place(event_id: &str, place: Option<u64>) -> io::Result<()> {
	save_event_place_at(&database()?, event_id, place)
}

fn save_event_place_at(database: &Path, event_id: &str, place: Option<u64>) -> io::Result<()> {
	update_at(database, |config| match place {
		Some(place) => {
			config
				.travel
				.event_places
				.insert(event_id.to_owned(), place);
		}
		None => {
			config.travel.event_places.remove(event_id);
		}
	})
}

/// Changes a saved place's title. What Mapbox knows the place by stays as it
/// was, and a place another device has removed stays removed.
pub fn save_place_name(id: u64, name: &str) -> io::Result<()> {
	save_place_name_at(&database()?, id, name)
}

fn save_place_name_at(database: &Path, id: u64, name: &str) -> io::Result<()> {
	update_at(database, |config| {
		if let Some(place) = config.travel.places.iter_mut().find(|place| place.id == id) {
			place.name = name.trim().to_owned();
		}
	})
}

/// Chooses how the trip between two saved places is made.
pub fn save_travel_mode(
	leg: crate::places::Leg,
	mode: crate::places::TravelMode,
) -> io::Result<()> {
	save_travel_mode_at(&database()?, leg, mode)
}

fn save_travel_mode_at(
	database: &Path,
	leg: crate::places::Leg,
	mode: crate::places::TravelMode,
) -> io::Result<()> {
	update_at(database, |config| {
		config.travel.set_mode(leg.from, leg.to, mode);
	})
}

/// Keeps a trip that was worked out, for every device to draw.
pub fn save_travel_route(route: crate::places::SavedRoute) -> io::Result<()> {
	save_travel_route_at(&database()?, route)
}

fn save_travel_route_at(database: &Path, route: crate::places::SavedRoute) -> io::Result<()> {
	update_at(database, |config| config.travel.set_route(route))
}

/// Replaces the notepad's text. Its font size is a setting of each device.
pub fn save_notepad_text(text: &str) -> io::Result<()> {
	let notepad = NotepadText {
		text: text.to_owned(),
	};
	crate::shared_data::save_section(&database()?, "notepad", &notepad)
}

/// Replaces the brain dump pages.
pub fn save_brain_dump(dumps: &crate::brain_dump::Dumps) -> io::Result<()> {
	crate::shared_data::save_section(&database()?, "brain_dump", dumps)
}

/// Replaces the work sessions and distractions.
pub fn save_task_work(log: &crate::task_work::WorkLog) -> io::Result<()> {
	crate::shared_data::save_section(&database()?, "task_work", log)
}

/// Stores this device's Pomodoro.
pub fn save_pomodoro(timer: &crate::pomodoro::Pomodoro) -> io::Result<()> {
	update_at(&database()?, |config| config.pomodoro = timer.clone())
}

impl Config {
	/// Reads the settings, falling back to defaults for anything unreadable.
	pub fn load() -> Self {
		match database() {
			Ok(path) => Self::load_from(&path),
			Err(error) => {
				log::warn!("{error}; using default settings");
				Self::default()
			}
		}
	}

	fn load_from(database: &Path) -> Self {
		if let Some(dirs) = project_dirs()
			&& let Err(error) = crate::settings::import_sleep_alarms(
				database,
				&dirs.data_local_dir().join("sleep-alarm-settings.json"),
			) {
			log::warn!("could not import sleep alarms: {error}");
		}
		// The desktop's settings are not this type's, so they are not reported.
		match crate::settings::load::<Self>(database, |_| {}) {
			Ok(loaded) => {
				for problem in &loaded.problems {
					log::warn!("ignoring a setting that cannot be read: {problem}");
				}
				loaded.value
			}
			Err(error) => {
				log::warn!("could not read the settings, using defaults instead: {error}");
				Self::default()
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_estimate_wins_over_the_default_task_duration() {
		let mut settings: CalendarSettings = serde_json::from_str("{}").unwrap();
		assert_eq!(settings.task_minutes(0), 30);
		settings.default_task_minutes = 5;
		assert_eq!(settings.task_minutes(0), 5);
		assert_eq!(settings.task_minutes(45), 45);
		// Not offered, so not from this app's Settings.
		settings.default_task_minutes = 0;
		assert_eq!(settings.task_minutes(0), 30);
	}

	#[test]
	fn projects_and_habits_saved_without_an_area_are_read_as_unassigned() {
		for json in [
			r#"{"id":7,"name":"Old"}"#,
			r#"{"id":7,"name":"Old","area":null}"#,
		] {
			let project: Project = serde_json::from_str(json).unwrap();
			assert_eq!(project.area, OTHER_AREA, "{json}");
		}
		let habit: crate::habits::Habit = serde_json::from_value(
			serde_json::to_value(crate::habits::Habit::new("h", "Read"))
				.map(|mut v| {
					v.as_object_mut().unwrap().remove("area");
					v
				})
				.unwrap(),
		)
		.unwrap();
		assert_eq!(habit.area, OTHER_AREA);
		// From now on the area is always written.
		let written = serde_json::to_value(&habit).unwrap();
		assert_eq!(written["area"], OTHER_AREA);
	}

	#[test]
	fn legacy_items_keep_their_inferred_goals_after_reordering() {
		let mut projects = ProjectsSettings::default();
		let first = projects.add_goal(PERSONAL_AREA, "First".into()).unwrap();
		let second = projects.add_goal(PERSONAL_AREA, "Second".into()).unwrap();
		let objective = projects
			.add_objective(PERSONAL_AREA, second, "Existing link".into())
			.unwrap();
		let project = projects.add("Legacy project".into());
		projects
			.items
			.iter_mut()
			.find(|p| p.id == project)
			.unwrap()
			.area = PERSONAL_AREA;
		let mut habit = crate::habits::Habit::new("legacy", "Legacy habit");
		habit.area = PERSONAL_AREA;
		projects
			.objective_mut(objective)
			.unwrap()
			.habits
			.push(habit.id.clone());
		assert!(projects.migrate_item_goals(std::slice::from_ref(&habit)));
		assert!(!projects.migrate_item_goals(std::slice::from_ref(&habit)));

		let mut restored: ProjectsSettings =
			toml::from_str(&toml::to_string(&projects).unwrap()).unwrap();
		restored.area_mut(PERSONAL_AREA).unwrap().goals.swap(0, 1);
		assert_eq!(
			restored.project_goal(restored.get(project).unwrap()),
			Some(first)
		);
		assert_eq!(restored.habit_goal(&habit), Some(second));
		assert!(restored.remove_goal(first));
		assert_eq!(
			restored.project_goal(restored.get(project).unwrap()),
			Some(second)
		);
	}

	#[test]
	fn other_is_generated_and_displays_unassigned_projects() {
		let mut projects = ProjectsSettings::default();
		let other = projects.area(OTHER_AREA).unwrap();
		assert_eq!(other.name, "Other");
		assert_eq!(
			other.summary,
			"Automatically generated for uncategorized things."
		);
		assert!(other.vision.is_empty());
		assert!(projects.area_mut(OTHER_AREA).is_none());
		assert!(projects.add_goal(OTHER_AREA, "Fit".into()).is_none());
		assert!(projects.clean_area_name(" other ", None).is_err());
		assert_eq!(projects.life_areas().last().unwrap().id, OTHER_AREA);
		assert!(
			serde_json::to_value(&projects).unwrap()["areas"]
				.as_array()
				.unwrap()
				.iter()
				.all(|area| area["id"] != OTHER_AREA)
		);

		let area = projects.add_area("Health".into());
		projects.items[0].area = area;
		projects.remove_area(area);
		assert!(projects.items.iter().all(|p| p.area == OTHER_AREA));
		// Display missing areas in Other and preserve the stored assignment.
		projects.items[1].area = PERSONAL_AREA;
		projects.items[0].area = u64::MAX;
		projects.ensure_personal_area();
		assert_eq!(projects.resolve_area(projects.items[0].area), OTHER_AREA);
		assert_eq!(projects.items[0].area, u64::MAX);
		assert_eq!(projects.resolve_area(projects.items[1].area), PERSONAL_AREA);
	}

	#[test]
	fn other_has_something_in_it_only_with_unassigned_projects_or_habits() {
		let mut projects = ProjectsSettings::default();
		projects.items.clear();
		assert!(!projects.has_unassigned(&[]));

		let id = projects.add("Trail plan".into());
		assert!(projects.has_unassigned(&[]));
		projects.items[0].area = PERSONAL_AREA;
		assert!(!projects.has_unassigned(&[]));
		// An area that is gone counts as unassigned.
		projects.items[0].area = u64::MAX;
		assert!(projects.has_unassigned(&[]));
		projects.remove(id);

		let mut habit = crate::habits::Habit::new("h1", "Stretch");
		assert!(projects.has_unassigned(std::slice::from_ref(&habit)));
		habit.area = PERSONAL_AREA;
		assert!(!projects.has_unassigned(std::slice::from_ref(&habit)));
	}

	#[test]
	fn projects_from_all_areas_sort_by_their_path() {
		let mut projects = ProjectsSettings::default();
		let health = projects.add_area("Health".into());
		let zoo = projects.add_area("zoo".into());
		let gym = projects.add("Gym".into());
		let animals = projects.add("Animals".into());
		for (id, area) in [(gym, health), (animals, zoo)] {
			projects.items.iter_mut().find(|p| p.id == id).unwrap().area = area;
		}
		let paths: Vec<_> = projects
			.sorted_paths()
			.into_iter()
			.map(|(_, path)| path)
			.collect();
		assert_eq!(
			paths,
			[
				"Health/Gym",
				"Other/Personal",
				"Other/Personal/Chores",
				"Other/School/Calculus",
				"Other/School/Homework",
				"Other/Work",
				"zoo/Animals",
			]
		);
	}

	#[test]
	fn objectives_require_an_existing_goal_in_their_area() {
		let mut projects = ProjectsSettings::default();
		let health = projects.add_area("Health".into());
		let goal = projects.add_goal(PERSONAL_AREA, "Fit".into()).unwrap();
		let elsewhere = projects.add_goal(health, "Sleep well".into()).unwrap();
		for invalid in [0, elsewhere] {
			assert!(
				projects
					.add_objective(PERSONAL_AREA, invalid, "Run".into())
					.is_none()
			);
		}
		let objective = projects
			.add_objective(PERSONAL_AREA, goal, "Run".into())
			.unwrap();
		assert_eq!(projects.find_objective(objective).unwrap().1.goal, goal);
		assert!(!projects.remove_goal(goal));
		assert!(projects.find_goal(goal).is_some());
		assert!(projects.remove_goal(elsewhere));
	}

	#[test]
	fn legacy_objectives_are_preserved_under_general_goals_only_once() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("zenosyne.sqlite3");
		let legacy = serde_json::json!({
			"items": [],
			"areas": [
				{
					"id": 1, "name": "Personal",
					"goals": [{"id": 10, "name": "Fit"}],
					"objectives": [
						{"id": 100, "name": "Run", "goal": 10},
						{"id": 101, "name": "Read", "habits": ["h1"], "projects": [7],
						 "focus": true, "measure": "number", "target": 12,
						 "check_ins": [{"date": "2026-11-09", "value": 3}]},
						{"id": 102, "name": "Walk", "goal": null},
						{"id": 103, "name": "Plan", "goal": 20},
						{"id": 104, "name": "Travel", "goal": 999}
					]
				},
				{
					"id": 2, "name": "Health",
					"goals": [{"id": 20, "name": "Sleep well"}],
					"objectives": [{"id": 200, "name": "Sleep", "goal": null}]
				},
				{"id": 3, "name": "Work"}
			]
		});
		crate::shared_data::save_section(&path, "projects", &legacy).unwrap();
		let before = Config::load_from(&path);
		let mut after = before.clone();
		assert!(after.projects.migrate_objective_goals());
		assert!(!after.projects.migrate_objective_goals());

		for (old_area, area) in before.projects.areas.iter().zip(&after.projects.areas) {
			if area.id == 3 {
				assert!(
					area.goals.is_empty(),
					"areas without orphaned objectives stay as they were"
				);
				continue;
			}
			let general = area.goals.last().unwrap();
			assert_eq!(general.name, "General");
			for (old, objective) in old_area.objectives.iter().zip(&area.objectives) {
				let mut expected = old.clone();
				if old_area.goal(old.goal).is_none() {
					expected.goal = general.id;
				}
				assert_eq!(*objective, expected, "only the missing goal is changed");
			}
		}
		assert_ne!(
			after.projects.areas[0].goals[1].id,
			after.projects.areas[1].goals[1].id
		);
		crate::settings::save(&path, &before, &after).unwrap();
		let mut reloaded = Config::load_from(&path);
		assert_eq!(reloaded.projects, after.projects);
		assert!(
			!reloaded.projects.migrate_objective_goals(),
			"the saved flag survives a restart"
		);

		// Moving the objectives and removing General does not recreate it.
		let baseline = reloaded.clone();
		for area in &mut reloaded.projects.areas {
			if let Some(goal) = area.goals.first() {
				let goal = goal.id;
				for objective in &mut area.objectives {
					objective.goal = goal;
				}
				area.goals.truncate(1);
			}
		}
		crate::settings::save(&path, &baseline, &reloaded).unwrap();
		let mut again = Config::load_from(&path);
		assert!(!again.projects.migrate_objective_goals());
		assert_eq!(again.projects, reloaded.projects);
		assert!(
			again
				.projects
				.areas
				.iter()
				.flat_map(|a| &a.goals)
				.all(|g| g.name != "General")
		);
	}

	#[test]
	fn legacy_directories_and_database_are_moved_once() {
		use std::fs;
		let root = tempfile::tempdir().unwrap();
		let legacy = ProjectDirs::under(&root.path().join("old"));
		let current = ProjectDirs::under(&root.path().join("new"));
		fs::create_dir_all(&legacy.data_local).unwrap();
		fs::write(legacy.data_local.join("timeparagon.sqlite3"), "pages").unwrap();
		fs::write(legacy.data_local.join("timeparagon.sqlite3-wal"), "wal").unwrap();
		fs::write(legacy.data_local.join("timeparagon-sync.owner"), "").unwrap();
		fs::create_dir_all(&legacy.config).unwrap();
		fs::write(legacy.config.join("config.toml.imported"), "old").unwrap();
		// A directory the new name already has is left alone, both copies intact.
		fs::create_dir_all(legacy.state.as_ref().unwrap()).unwrap();
		fs::write(legacy.state.as_ref().unwrap().join("secrets.json"), "old").unwrap();
		fs::create_dir_all(current.state.as_ref().unwrap()).unwrap();

		migrate_legacy_dirs(&legacy, &current, "timeparagon");

		let local = &current.data_local;
		assert_eq!(
			fs::read_to_string(local.join("zenosyne.sqlite3")).unwrap(),
			"pages"
		);
		assert_eq!(
			fs::read_to_string(local.join("zenosyne.sqlite3-wal")).unwrap(),
			"wal"
		);
		assert!(!local.join("timeparagon.sqlite3").exists());
		assert!(!local.join("timeparagon-sync.owner").exists());
		assert!(!legacy.data_local.exists());
		assert!(current.config.join("config.toml.imported").exists());
		assert!(legacy.state.as_ref().unwrap().join("secrets.json").exists());
		assert!(
			!current
				.state
				.as_ref()
				.unwrap()
				.join("secrets.json")
				.exists()
		);

		// Running again, as every process does, changes nothing.
		fs::write(local.join("zenosyne.sqlite3"), "newer").unwrap();
		migrate_legacy_dirs(&legacy, &current, "timeparagon");
		assert_eq!(
			fs::read_to_string(local.join("zenosyne.sqlite3")).unwrap(),
			"newer"
		);
	}

	fn database() -> (tempfile::TempDir, PathBuf) {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("zenosyne.sqlite3");
		(directory, path)
	}

	/// A desktop setting this type knows nothing about, to check it survives.
	fn desktop_setting(path: &Path) -> Option<String> {
		let mut db = crate::task_db::Database::open(path).unwrap();
		let connection = db.connection();
		connection
			.execute(
				"INSERT INTO device_settings VALUES('window.width','321') ON CONFLICT DO NOTHING",
				[],
			)
			.unwrap();
		connection
			.query_row(
				"SELECT value FROM device_settings WHERE key='window.width'",
				[],
				|row| row.get(0),
			)
			.ok()
	}

	#[test]
	fn notes_folder_setting_preserves_desktop_settings() {
		let (_directory, path) = database();
		desktop_setting(&path);
		save_notes_directory_at(&path, "  ~/Documents/Shared Notes  ").unwrap();
		assert_eq!(
			Config::load_from(&path).notes.directory,
			"~/Documents/Shared Notes"
		);
		assert_eq!(desktop_setting(&path).as_deref(), Some("321"));
		save_notes_directory_at(&path, " ").unwrap();
		assert!(Config::load_from(&path).notes.path().is_none());
	}

	#[test]
	fn sync_url_defaults_to_disabled_and_preserves_other_settings() {
		assert!(Config::default().database_sync.url.is_empty());
		let (_directory, path) = database();
		desktop_setting(&path);
		save_database_sync_url_at(&path, "  https://sync.example.com  ").unwrap();
		assert_eq!(
			Config::load_from(&path).database_sync.url,
			"https://sync.example.com"
		);
		assert_eq!(desktop_setting(&path).as_deref(), Some("321"));
		save_database_sync_url_at(&path, "  ").unwrap();
		assert!(Config::load_from(&path).database_sync.url.is_empty());
	}

	#[test]
	fn invalid_sync_urls_are_rejected_and_not_saved() {
		for url in [
			"",
			"https://sync.example.com",
			"libsql://db.turso.io",
			"http://10.0.0.2:8080/",
		] {
			assert_eq!(validate_database_sync_url(url), Ok(()), "{url}");
		}
		for url in [
			"sync.example.com",
			"ftp://example.com",
			"https://",
			"https://a b.com",
		] {
			assert!(validate_database_sync_url(url).is_err(), "{url}");
		}
		let (_directory, path) = database();
		save_database_sync_url_at(&path, "https://sync.example.com").unwrap();
		let error = save_database_sync_url_at(&path, "sync.example.com").unwrap_err();
		assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
		assert_eq!(
			Config::load_from(&path).database_sync.url,
			"https://sync.example.com"
		);
	}

	#[test]
	fn the_zenosyne_sync_server_is_used_only_once_chosen() {
		let (directory, path) = database();
		let secrets = directory.path().join("secrets.json");
		save_database_sync_url_at(&path, "https://turso.example.com").unwrap();
		let load = || Config::load_from(&path).database_sync;
		let turso = |settings: DatabaseSyncSettings| matches!(settings.server(), Some(SyncServer::Turso { url }) if url == "https://turso.example.com");
		assert!(turso(load()));

		save_zenosyne_sync_server_at(&path, &secrets, " https://sync.example.com/ ", " word ")
			.unwrap();
		assert!(matches!(
			load().server(),
			Some(SyncServer::Zenosyne { url, .. }) if url == "https://sync.example.com"
		));
		// The password is with the secrets, not in the database.
		assert_eq!(
			crate::secrets::read::<String>(&secrets, SYNC_SERVER_PASSWORD).unwrap(),
			Some("word".into())
		);
		let stored = std::fs::read(&path).unwrap();
		assert!(!stored.windows(6).any(|bytes| bytes == b"\"word\""));

		// Going back finds the Turso server as it was, and keeps this one.
		update_at(&path, |config| config.database_sync.zenosyne_server = false).unwrap();
		assert!(turso(load()));
		assert_eq!(load().zenosyne_server_url, "https://sync.example.com");
	}

	#[test]
	fn addresses_of_the_zenosyne_sync_server_are_checked() {
		for (typed, saved) in [
			("https://sync.example.com", "https://sync.example.com"),
			(" http://10.0.0.2:8090/ ", "http://10.0.0.2:8090"),
		] {
			assert_eq!(zenosyne_server_url(typed).as_deref(), Ok(saved));
		}
		for typed in [
			"",
			"sync.example.com",
			"libsql://sync.example.com",
			"https://",
			"https://:word@sync.example.com",
			"https://a b.com",
		] {
			assert!(zenosyne_server_url(typed).is_err(), "{typed}");
		}
	}

	#[test]
	fn shared_documents_come_back_with_the_settings() {
		let (_directory, path) = database();
		let mut dumps = crate::brain_dump::Dumps::default();
		dumps.set(
			chrono::NaiveDate::from_ymd_opt(2026, 11, 4).unwrap(),
			"idea".into(),
		);
		crate::shared_data::save_section(&path, "brain_dump", &dumps).unwrap();
		let notepad = NotepadText { text: "new".into() };
		crate::shared_data::save_section(&path, "notepad", &notepad).unwrap();

		let read = Config::load_from(&path);
		assert_eq!(read.brain_dump, dumps);
		assert_eq!(read.notepad.text, "new");
	}

	#[test]
	fn the_time_format_is_read_from_the_shared_appearance_table() {
		let config: Config =
			toml::from_str("[appearance]\ntheme = \"Dark\"\ntime_format = \"compact\"").unwrap();
		assert_eq!(
			config.appearance.time_format,
			crate::calendar::time_format::TimeFormat::Compact
		);
		assert_eq!(
			Config::default().appearance.time_format,
			crate::calendar::time_format::TimeFormat::TwentyFourHour
		);
	}

	#[test]
	fn distance_unit_defaults_and_round_trips_in_shared_config() {
		use crate::places::DistanceUnit;
		let old: Config = toml::from_str("[appearance]\ntime_format = 'compact'").unwrap();
		assert_eq!(old.appearance.distance_unit, DistanceUnit::Kilometers);
		for unit in DistanceUnit::ALL {
			let mut config = old.clone();
			config.appearance.distance_unit = unit;
			let saved = toml::to_string(&config).unwrap();
			let restored: Config = toml::from_str(&saved).unwrap();
			assert_eq!(restored.appearance.distance_unit, unit);
		}
	}

	#[test]
	fn saving_the_client_keeps_other_settings() {
		let (_directory, path) = database();
		save_task_sort_at(
			&path,
			crate::task_list::TaskListKind::Inbox,
			crate::calendar::task_sort::InboxSort::ALL[1],
		)
		.unwrap();
		save_google_client_at(&path, " id ", " secret ").unwrap();
		save_google_client_at(&path, "id2", "secret2").unwrap();
		let config = Config::load_from(&path);
		assert_eq!(config.calendar.client_id, "id2");
		assert_eq!(config.calendar.client_secret, "secret2");
		assert_eq!(
			config.calendar.inbox_sort,
			crate::calendar::task_sort::InboxSort::ALL[1]
		);
	}

	#[test]
	fn travel_color_is_saved_and_stays_opaque() {
		let (_directory, path) = database();
		assert_eq!(
			Config::load_from(&path).calendar.travel_color(),
			colors::TRAVEL
		);
		let custom = Color::from_rgba8(0x18, 0x62, 0x40, 0.5);
		update_at(&path, |config| {
			config.calendar.travel_color = Some(HexColor(custom))
		})
		.unwrap();
		assert_eq!(
			Config::load_from(&path).calendar.travel_color(),
			Color::from_rgb8(0x18, 0x62, 0x40)
		);
		update_at(&path, |config| config.calendar.travel_color = None).unwrap();
		assert_eq!(
			Config::load_from(&path).calendar.travel_color(),
			colors::TRAVEL
		);
	}

	#[test]
	fn saving_the_sleep_schedule_reads_back_and_keeps_other_settings() {
		use crate::calendar::sleep;

		let (_directory, path) = database();
		save_travel_show_at(&path, true).unwrap();
		let mut settings = CalendarSettings::default();
		let from = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		sleep::set_weekday_times(
			&mut settings,
			from,
			sleep::Times {
				bedtime: chrono::NaiveTime::from_hms_opt(23, 15, 0).unwrap(),
				wakeup: chrono::NaiveTime::from_hms_opt(7, 30, 0).unwrap(),
			},
		);

		save_sleep_schedule_at(&path, &settings).unwrap();

		let config = Config::load_from(&path);
		assert!(config.travel.show);
		assert_eq!(config.calendar.sleep_schedule, settings.sleep_schedule);
		assert_eq!(
			config.calendar.sleep_schedule_changes,
			settings.sleep_schedule_changes
		);
	}

	#[test]
	fn saving_a_task_sort_reads_back_and_leaves_the_other_lists_alone() {
		use crate::calendar::task_sort::InboxSort;
		use crate::task_list::TaskListKind;

		let (_directory, path) = database();
		assert_eq!(
			Config::load_from(&path).calendar.backlog_sort,
			InboxSort::Due
		);
		let mut wanted = CalendarSettings::default();
		for sort in InboxSort::ALL {
			assert_eq!(InboxSort::parse(sort.name()), Some(sort));
			for list in TaskListKind::ALL {
				save_task_sort_at(&path, list, sort).unwrap();
				wanted.set_task_sort(list, sort);
				let saved = Config::load_from(&path).calendar;
				for list in TaskListKind::ALL {
					assert_eq!(saved.task_sort(list), wanted.task_sort(list));
				}
			}
		}
	}

	#[test]
	fn saving_reminders_reads_back_and_keeps_other_settings() {
		use crate::reminders::{ReminderSettings, Sound};
		use crate::sounds::Tone;

		let (_directory, path) = database();
		save_travel_show_at(&path, true).unwrap();
		let mut settings = ReminderSettings {
			enabled: true,
			..ReminderSettings::default()
		};
		settings.travel.alarms[0].sound = Sound::Tone { tone: Tone::Bell };
		settings.events.alarms[0].minutes_before = 25;
		settings.events.alarms.push(crate::reminders::Alarm {
			enabled: false,
			minutes_before: -15,
			sound: Sound::Tone { tone: Tone::Knock },
		});

		save_reminders_at(&path, &settings).unwrap();

		let config = Config::load_from(&path);
		assert_eq!(config.reminders, settings);
		assert!(config.travel.show);
		save_reminders_at(&path, &ReminderSettings::default()).unwrap();
		assert_eq!(
			Config::load_from(&path).reminders,
			ReminderSettings::default()
		);
	}

	#[test]
	fn saving_places_reuses_a_saved_place_and_links_events() {
		let (_directory, path) = database();
		let found = crate::places::Found {
			place_id: "mapbox-1".into(),
			name: "Library".into(),
			address: "1 Main St".into(),
			lat: 1.5,
			lng: 2.5,
		};

		let id = save_found_place_at(&path, &found).unwrap();
		assert_eq!(save_found_place_at(&path, &found).unwrap(), id);
		save_event_place_at(&path, "standup", Some(id)).unwrap();
		save_event_place_at(&path, "other", Some(id)).unwrap();
		save_event_place_at(&path, "other", None).unwrap();

		let saved = Config::load_from(&path);
		assert_eq!(saved.travel.places.len(), 1);
		assert_eq!(saved.travel.places[0].address, "1 Main St");
		assert_eq!(saved.travel.event_places.len(), 1);
		assert_eq!(saved.travel.event_places["standup"], id);
	}

	#[test]
	fn renaming_a_place_keeps_where_it_is() {
		let (_directory, path) = database();
		let found = crate::places::Found {
			place_id: "mapbox-1".into(),
			name: "Starbucks".into(),
			address: "1 Main St".into(),
			lat: 1.5,
			lng: 2.5,
		};
		let id = save_found_place_at(&path, &found).unwrap();

		save_place_name_at(&path, id, "  Study spot ").unwrap();
		save_place_name_at(&path, id + 1, "Gone").unwrap();

		let saved = Config::load_from(&path);
		assert_eq!(saved.travel.places.len(), 1);
		let place = &saved.travel.places[0];
		assert_eq!(place.name, "Study spot");
		assert_eq!(place.address, "1 Main St");
		assert_eq!(place.place_id, "mapbox-1");
		assert_eq!((place.lat, place.lng), (1.5, 2.5));
	}

	#[test]
	fn travel_choices_and_home_save_without_touching_other_settings() {
		use crate::places::{Found, MapApp, TravelMode};

		let (_directory, path) = database();
		crate::settings::update(&path, |config: &mut serde_json::Value| {
			*config = serde_json::json!({
				"appearance": {"theme": "Dark"},
				"calendar": {"client_id": "keep-client"}
			});
		})
		.unwrap();

		let found = Found {
			place_id: "mapbox-home".into(),
			name: "Apartment".into(),
			address: "9 Oak St".into(),
			lat: 3.0,
			lng: 4.0,
		};
		let id = save_found_place_at(&path, &found).unwrap();
		save_default_travel_mode_at(&path, TravelMode::Car).unwrap();
		save_map_app_at(&path, MapApp::GoogleMaps).unwrap();
		save_home_at(&path, Some(id)).unwrap();

		let saved = Config::load_from(&path);
		assert_eq!(saved.travel.default_mode, TravelMode::Car);
		assert_eq!(saved.travel.map_app, MapApp::GoogleMaps);
		assert_eq!(saved.travel.home, Some(id));
		assert_eq!(saved.travel.place(id).unwrap().address, "9 Oak St");
		assert_eq!(saved.calendar.client_id, "keep-client");

		save_home_at(&path, None).unwrap();
		let cleared = Config::load_from(&path);
		assert_eq!(cleared.travel.home, None);
		assert_eq!(cleared.travel.default_mode, TravelMode::Car);
		assert_eq!(cleared.travel.map_app, MapApp::GoogleMaps);
		assert_eq!(cleared.travel.place(id).unwrap().name, "Apartment");

		let all = crate::settings::load::<serde_json::Value>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(all["appearance"]["theme"], "Dark");
	}

	#[test]
	fn a_trips_method_and_times_read_back_and_replace_older_ones() {
		use crate::places::{Leg, Route, SavedRoute, TravelMode};

		let (_directory, path) = database();
		let leg = Leg { from: 1, to: 2 };
		let route = |seconds| SavedRoute {
			from: 1,
			to: 2,
			mode: TravelMode::Car,
			seconds,
			meters: 5000,
		};

		save_travel_mode_at(&path, leg, TravelMode::Bike).unwrap();
		save_travel_mode_at(&path, leg, TravelMode::Car).unwrap();
		save_travel_route_at(&path, route(600)).unwrap();
		save_travel_route_at(&path, route(660)).unwrap();

		let saved = Config::load_from(&path).travel;
		assert_eq!(saved.modes.len(), 1);
		assert_eq!(saved.mode_for(1, 2), TravelMode::Car);
		assert_eq!(saved.routes.len(), 1);
		assert_eq!(
			saved.route(leg),
			Some(Route {
				seconds: 660,
				meters: 5000
			})
		);
	}

	#[test]
	fn saving_visibility_keeps_other_settings() {
		let (_directory, path) = database();
		save_google_client_at(&path, "id", "").unwrap();
		let settings = CalendarSettings {
			disabled: vec!["work".into(), "zenosyne:habits".into()],
			show_tasks: false,
			..CalendarSettings::default()
		};
		save_calendar_visibility_at(&path, &settings).unwrap();

		let saved = Config::load_from(&path);
		assert_eq!(saved.calendar.disabled, settings.disabled);
		assert!(!saved.calendar.show_tasks);
		assert_eq!(saved.calendar.client_id, "id");
	}
}

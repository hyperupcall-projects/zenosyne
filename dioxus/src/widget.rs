//! Data for the Android home-screen widget.
//!
//! A widget cannot host the Dioxus WebView, so `android/kotlin` draws it
//! natively from `widget-day.json`, which this module writes into the app's
//! files directory. The app publishes every day it shows for today, and
//! `WidgetRefreshService` calls `refresh` to sync while the app is closed.
//! The snapshot also carries the theme; Kotlin never opens the database.

#[cfg(any(target_os = "android", test))]
use chrono::NaiveDate;
use serde::Serialize;
use zenosyne_core::Color;
use zenosyne_core::calendar::layout::{self, Span};
use zenosyne_core::calendar::{self, Event, time_format};
use zenosyne_core::config::{AppearanceSettings, Config};
use zenosyne_core::marks::{self, Mark};
use zenosyne_core::theme::{self as look, Scheme, calendar as calendar_look};

use crate::style::{EVENT_SCHEMES, EventPalette};

use crate::day::{self, DayModel, TravelBox};

#[derive(Debug, Serialize)]
struct WidgetDay {
	/// Calendar day as `YYYY-MM-DD`.
	day: String,
	heading: String,
	/// Minutes after midnight at which the displayed day starts.
	day_start_minutes: i32,
	updated: String,
	hours: Vec<String>,
	all_day: Vec<WidgetEntry>,
	items: Vec<WidgetItem>,
	/// The outline of each icon an item can show, by name, as SVG path data
	/// on a 24-unit grid. The app owns the shapes, so the widget draws the
	/// same icons as the app's grids.
	mark_paths: std::collections::BTreeMap<&'static str, &'static str>,
}

#[derive(Debug, Serialize)]
struct WidgetEntry {
	id: String,
	calendar_id: String,
	title: String,
	color: zenosyne_core::hex::HexColor,
	invitation: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	checked: Option<bool>,
}

#[derive(Debug, Serialize)]
struct WidgetItem {
	#[serde(flatten)]
	entry: WidgetEntry,
	time: String,
	start: i32,
	end: i32,
	/// The horizontal geometry is a fraction of the grid plus a number of rail lanes.
	left: (f32, f32),
	width: (f32, f32),
	rail_limit: (f32, f32),
	rail: bool,
	/// The trip that leads to this item, drawn just above it.
	#[serde(skip_serializing_if = "Option::is_none")]
	travel: Option<WidgetTravel>,
	/// The icons in its bottom-left corner, by name, in order: "note" when
	/// notes are connected to it, then "location" when it has one.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	marks: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
struct WidgetTravel {
	label: String,
	paint: [String; 3],
	/// How long the trip takes, or 0 when the desktop has not worked it out.
	minutes: u32,
	/// Half as wide as the item, as over a time block in the app.
	half_width: bool,
}

pub(crate) fn hex(color: Color) -> String {
	let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"#{:02x}{:02x}{:02x}",
		channel(color.r),
		channel(color.g),
		channel(color.b)
	)
}

/// The native renderer reads the same theme colors and dimensions as the WebView.
fn widget_style(appearance: &AppearanceSettings) -> serde_json::Value {
	let colors: std::collections::BTreeMap<_, _> = EVENT_SCHEMES
		.into_iter()
		.map(|(scheme, name)| {
			let palette = appearance.hue.extended(scheme);
			let base = palette.background.base;
			let today = calendar_look::day_strip_today(&palette);
			let high = matches!(scheme, Scheme::LightHighContrast | Scheme::DarkHighContrast);
			let shadow = look::EVENT_CHIP.color(palette.is_dark);
			let shade = look::DAY_HEADER.color(palette.is_dark);
			let alpha = |color: Color| (color.a * 255.0).round() as u8;
			(
				name,
				serde_json::json!({
					"surface": hex(base.color),
					"text": hex(base.text),
					"muted": hex(calendar_look::ink(base.color, palette.secondary.base.color, high)),
					"edge": hex(palette.background.strong.color),
					"edge_strong": hex(palette.background.stronger.color),
					"line": hex(look::over(base.color, look::HOUR_LINE)),
					"today": hex(today),
					"on_today": hex(calendar_look::ink(today, base.text, high)),
					"now": hex(calendar::colors::NEEDLE),
					"accent": hex(palette.primary.base.color),
					"on_accent": hex(palette.primary.base.text),
					"accent_soft": hex(palette.primary.weak.color),
					"on_accent_soft": hex(palette.primary.weak.text),
					"shadow": alpha(shadow),
					"header_shade": alpha(shade),
				}),
			)
		})
		.collect();
	serde_json::json!({
		"colors": colors,
		"event_radius": look::EVENT_RADIUS,
		"check_radius": look::RADIUS_MARK,
		"event_gap": look::EVENT_GAP,
		"event_pad_left": look::BLOCK_PADDING,
		"event_pad_right": look::BLOCK_PADDING_RIGHT,
		"event_top": look::BLOCK_TOP,
		"gutter": look::GUTTER,
		"needle_radius": look::NEEDLE_RADIUS,
		"shadow_y": look::EVENT_CHIP.y,
		"shadow_blur": look::EVENT_CHIP.blur,
		"travel_min": look::TRAVEL_MIN_HEIGHT,
		"travel_label_height": look::TRAVEL_LABEL_HEIGHT,
	})
}

/// `marked` says whether an event has notes and a location, for its icons.
fn widget_day(
	model: &DayModel,
	travel: &[TravelBox],
	config: &Config,
	updated: chrono::DateTime<chrono::Local>,
	marked: impl Fn(&Event) -> (bool, bool),
) -> WidgetDay {
	let settings = &config.calendar;
	let format = config.appearance.time_format;
	let entry = |event: &Event, title: String, color, checked: Option<bool>| WidgetEntry {
		id: calendar::deadline::source_id(&event.id).to_owned(),
		calendar_id: event.calendar_id.clone(),
		title,
		color: zenosyne_core::hex::HexColor(color),
		invitation: checked.is_none() && event.details.attendance.awaits_reply(),
		checked,
	};
	let spans: Vec<Span> = model
		.timed
		.iter()
		.map(|timed| Span {
			start_min: timed.start_min,
			end_min: timed
				.end_min
				.max(timed.start_min + crate::EVENT_MIN_HEIGHT as i32),
		})
		.collect();
	let packed_spans = layout::spans_with_travel(
		&spans,
		travel
			.iter()
			.map(|trip| (trip.block, trip.drawn_span(crate::HOUR_HEIGHT / 60.0))),
	);
	let rails: Vec<_> = model.timed.iter().map(|timed| timed.rail).collect();
	let use_priority = packed_spans != spans || rails.contains(&true);
	let ranks: Vec<_> = model
		.timed
		.iter()
		.map(|timed| {
			if use_priority {
				timed.priority
			} else {
				timed.column
			}
		})
		.collect();
	let packed = layout::pack_with_rails(&packed_spans, &ranks, &rails, false, |_, _| None);
	let travel_color = settings.travel_color();
	let travel_paint = [
		hex(travel_color),
		hex(calendar::colors::on_color(travel_color)),
		hex(look::over(travel_color, look::TRAVEL_EDGE)),
	];
	let items = model
		.timed
		.iter()
		.zip(spans)
		.zip(packed)
		.map(|((timed, span), slot)| {
			let (left, width) = slot.rail.fractions(slot.slot);
			WidgetItem {
				entry: entry(&timed.event, timed.title.clone(), timed.color, None),
				time: crate::event_when(&timed.event, format),
				start: span.start_min,
				end: span.end_min,
				left,
				width,
				rail_limit: slot.rail.lane_limit(),
				rail: slot.rail.is_rail(),
				travel: travel
					.iter()
					.find(|trip| trip.event_id == timed.event.id)
					.map(|trip| WidgetTravel {
						label: trip.label.clone(),
						paint: travel_paint.clone(),
						minutes: trip.minutes,
						half_width: trip.time_block,
					}),
				marks: {
					let (note, location) = marked(&timed.event);
					marks::marks(note, location).map(Mark::name).collect()
				},
			}
		})
		.collect();

	WidgetDay {
		day: model.day.to_string(),
		heading: crate::day_heading(model.day),
		day_start_minutes: settings.day_end_minutes(),
		updated: time_format::clock(updated, format),
		hours: (0..24)
			.map(|row| time_format::hour(day::hour_at(model.hour_start, row), format))
			.collect(),
		all_day: model
			.all_day
			.iter()
			.map(|event| {
				let title = if event.completed {
					format!("✓ {}", event.title)
				} else {
					event.title.clone()
				};
				entry(
					event,
					title,
					event.display_color(settings, &model.calendars),
					crate::shows_completion(event, &Default::default()).then_some(event.completed),
				)
			})
			.collect(),
		items,
		mark_paths: [Mark::Note, Mark::Location]
			.into_iter()
			.map(|mark| (mark.name(), mark.path()))
			.collect(),
	}
}

#[cfg(target_os = "android")]
fn path() -> Option<std::path::PathBuf> {
	// `prepare_android_storage` points HOME at `Context.getFilesDir()`.
	Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join("widget-day.json"))
}

/// Updates the day, or just its theme while retaining any cached day. Read the
/// saved preference under the same lock as the snapshot write so a background
/// refresh cannot restore an older theme after the app publishes a new one.
#[cfg(any(target_os = "android", test))]
fn write_snapshot(
	path: &std::path::Path,
	day: Option<&WidgetDay>,
	appearance: &AppearanceSettings,
	load_theme: impl FnOnce() -> day::Theme,
) -> std::io::Result<bool> {
	use zenosyne_core::fsutil::{Kind, write_atomic};
	zenosyne_core::fsutil::locked(path, || {
		let current = match std::fs::read(path) {
			Ok(bytes) => Some(bytes),
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
			Err(error) => return Err(error),
		};
		let mut snapshot = match day {
			Some(day) => serde_json::to_value(day)?,
			None => current
				.as_deref()
				.and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
				.filter(serde_json::Value::is_object)
				.unwrap_or_else(|| serde_json::json!({})),
		};
		snapshot["theme"] = load_theme().name().into();
		snapshot["style"] = widget_style(appearance);
		let palette = EventPalette::new(appearance);
		for lane in ["items", "all_day"] {
			if let Some(entries) = snapshot
				.get_mut(lane)
				.and_then(serde_json::Value::as_array_mut)
			{
				for entry in entries {
					if let Some(color) = entry["color"]
						.as_str()
						.and_then(|color| zenosyne_core::hex::parse(color).ok())
					{
						entry["paints"] =
							serde_json::json!(palette.paints(color).map(|paint| paint.map(hex)));
					}
				}
			}
		}
		let json = serde_json::to_vec(&snapshot)?;
		if current.as_deref() == Some(json.as_slice()) {
			return Ok(false);
		}
		write_atomic(path, &json, Kind::Cache)?;
		Ok(true)
	})
}

#[cfg(target_os = "android")]
fn write(day: Option<&WidgetDay>, appearance: &AppearanceSettings) -> bool {
	let Some(path) = path() else {
		return false;
	};
	match write_snapshot(&path, day, appearance, day::Theme::load) {
		Ok(changed) => changed,
		Err(error) => {
			log::warn!("Could not write widget snapshot: {error}");
			false
		}
	}
}

/// Publishes the saved preference even when no calendar day is available.
#[cfg(target_os = "android")]
pub fn publish_theme(appearance: &AppearanceSettings) {
	if write(None, appearance) {
		notify();
	}
}

/// Publishes the day the app is showing, if it is today. `marked` says
/// whether an event has notes and a location.
#[cfg(target_os = "android")]
pub fn publish(
	model: &DayModel,
	travel: &[TravelBox],
	today: NaiveDate,
	config: &Config,
	updated: chrono::DateTime<chrono::Local>,
	marked: impl Fn(&Event) -> (bool, bool),
) {
	if model.day == today
		&& write(
			Some(&widget_day(model, travel, config, updated, marked)),
			&config.appearance,
		) {
		notify();
	}
}

/// Tells the widget to redraw.
#[cfg(target_os = "android")]
pub fn notify() {
	crate::reminders::send(Some("dev.kofler.zenosyne.widget.DATA_CHANGED"), &[], None);
}

/// Syncs today and saves it for the widget. Blocking; returns false to retry.
#[cfg(target_os = "android")]
fn refresh() -> bool {
	let config = day::load_config();
	// A receipt Google keeps refusing must not also keep the widget and the
	// reminders stale, so carry on and only ask for the retry at the end. The
	// receipt stays on disk, and it still holds the alarm as stopped.
	let recorded = crate::sleep_alarms::record_wakeups(&config)
		.inspect_err(|error| log::warn!("Could not record alarm wake-up: {error}"))
		.is_ok();
	publish_theme(&config.appearance);
	// Standalone alarms do not depend on Google sign-in or calendar reminders.
	crate::reminders::publish(&config);
	// Nor does counting steps, nor copies of workouts, which this process makes
	// as the app may not run for days.
	crate::fitness::device::publish(&config, false);
	match zenosyne_core::fitness::Store::open() {
		Ok(store) => crate::fitness::device::export_due(&store),
		Err(error) => log::warn!("Could not open the workouts: {error}"),
	}
	if !day::signed_in() {
		// Nothing to sync with until the user signs in, so retrying cannot help.
		return recorded;
	}
	let today = day::today(&config.calendar);
	let mut snapshot = match day::load_day(today, &config.calendar) {
		Ok(snapshot) => snapshot,
		Err(error) => {
			log::warn!("Could not sync today for the widget: {error}");
			return false;
		}
	};
	crate::habits::name_events(&mut snapshot.events);
	let model = day::build_model(&snapshot, &config.calendar);
	let travel = day::travel_boxes(&model, &config.travel);
	// This runs while the app is closed, so it reads the notes and habits
	// the icons are looked up in for itself.
	let notes = zenosyne_core::notes::directory()
		.map(|directory| zenosyne_core::notes::Library::load(&directory))
		.unwrap_or_default();
	let habits = crate::habits::read(zenosyne_core::task_db::path()).library;
	let marks = crate::Marks {
		notes: &notes,
		habits: &habits,
		travel: &config.travel,
	};
	let search = zenosyne_core::calendar::search::Search::default();
	// Redraw here rather than on success: a stuck receipt fails the job after
	// the day was written.
	if write(
		Some(&widget_day(
			&model,
			&travel,
			&config,
			snapshot.fetched_at,
			|event| marks.of(event, &config.calendar, &search).shown(),
		)),
		&config.appearance,
	) {
		notify();
	}
	if config.reminders.any_enabled()
		|| config.sleep_alarms.any_enabled()
		|| config
			.sleep_automations
			.rules
			.iter()
			.any(|rule| rule.enabled)
	{
		refresh_reminders(&config, today);
	} else {
		crate::sleep_alarms::publish(&config);
	}
	// Rules synced while the app was closed reach the screen time service.
	crate::screen_time::device::publish(&config);
	recorded
}

/// Caches today and tomorrow, so reminders are planned from fresh events even
/// when the app has not been opened, then re-plans them.
#[cfg(target_os = "android")]
fn refresh_reminders(config: &zenosyne_core::config::Config, today: NaiveDate) {
	// Early reminders for tomorrow are due before the next morning's sync.
	if let Some(tomorrow) = today.succ_opt() {
		let _ = day::load_day(tomorrow, &config.calendar);
	}
	crate::reminders::publish(config);
}

/// `WidgetRefreshService.nativeRefresh`. The service runs in its own `:widget`
/// process, so nothing else in there has set up `ndk_context` or the storage
/// paths, and this cannot collide with the WebView activity doing the same.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_zenosyne_widget_WidgetRefreshService_nativeRefresh<
	'local,
>(
	mut env: jni::EnvUnowned<'local>,
	_service: jni::objects::JObject<'local>,
	context: jni::objects::JObject<'local>,
) -> jni::sys::jboolean {
	static PREPARED: std::sync::Once = std::sync::Once::new();

	env.with_env(|env| -> jni::errors::Result<jni::sys::jboolean> {
		PREPARED.call_once(|| {
			let vm = env.get_java_vm().expect("the JVM called us");
			let context = env.new_global_ref(context).expect("a valid context");
			// SAFETY: both stay valid for the process; the reference is leaked.
			unsafe {
				ndk_context::initialize_android_context(
					vm.get_raw().cast(),
					context.into_raw().cast(),
				);
			}
			crate::start_android_logging("android-widget");
			zenosyne_core::database_sync::start();
		});
		Ok(refresh())
	})
	.resolve::<jni::errors::LogErrorAndDefault>()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{DateTime, Local, TimeZone};
	use zenosyne_core::calendar::{Calendar, Snapshot};
	use zenosyne_core::config::CalendarSettings;
	use zenosyne_core::places::{Place, PlaceSettings, SavedRoute, TravelMode};

	fn date() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()
	}

	fn at(hour: u32, minute: u32) -> DateTime<Local> {
		Local
			.from_local_datetime(&date().and_hms_opt(hour, minute, 0).unwrap())
			.single()
			.unwrap()
	}

	fn event(id: &str, calendar_id: &str, start: DateTime<Local>, end: DateTime<Local>) -> Event {
		Event::new(
			id.to_owned(),
			calendar_id.to_owned(),
			id.to_owned(),
			start,
			end,
		)
	}

	fn calendar(id: &str) -> Calendar {
		Calendar {
			id: id.to_owned(),
			name: id.to_owned(),
			color: calendar::colors::DEFAULT_EVENT,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		}
	}

	fn build(events: Vec<Event>) -> WidgetDay {
		build_with_travel(events, &PlaceSettings::default())
	}

	fn build_with_travel(events: Vec<Event>, travel: &PlaceSettings) -> WidgetDay {
		let settings = CalendarSettings {
			app_calendar: Some("blocks".into()),
			..CalendarSettings::default()
		};
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![calendar("blocks"), calendar("work"), calendar("tasks:work")],
			events,
			day: date(),
			fetched_at: at(10, 0),
			notice: None,
		};
		let model = day::build_model(&snapshot, &settings);
		let config = Config {
			calendar: settings,
			appearance: AppearanceSettings {
				time_format: time_format::TimeFormat::Compact,
				..Default::default()
			},
			..Default::default()
		};
		let travel = day::travel_boxes(&model, travel);
		widget_day(&model, &travel, &config, snapshot.fetched_at, |event| {
			(event.title == "Standup", event.title == "Standup")
		})
	}

	#[test]
	fn short_items_that_would_collide_on_screen_share_columns() {
		// These do not overlap in time, but the first draws as 22 minutes.
		let day = build(vec![
			event("A", "work", at(9, 0), at(9, 15)),
			event("B", "work", at(9, 15), at(9, 30)),
			event("C", "work", at(11, 0), at(12, 0)),
		]);

		assert_eq!(day.items[0].end, 9 * 60 + 22);
		assert_eq!(day.items[0].width.0, 0.5);
		assert_eq!(day.items[1].width.0, 0.5);
		assert_ne!(day.items[0].left, day.items[1].left);
		assert_eq!(day.items[2].width.0, 1.0);
	}

	#[test]
	fn long_events_share_the_left_rail_and_all_day_tasks_keep_their_open_target() {
		let mut task = event("File the receipt", "tasks:work", at(0, 0), at(0, 0));
		task.all_day = true;
		task.completed = true;
		let widget = build(vec![
			task,
			event(
				"Conference",
				"work",
				at(8, 0) - chrono::Duration::days(1),
				at(17, 0),
			),
			event("Lunch", "work", at(12, 0), at(13, 0)),
		]);
		assert_eq!(widget.heading, "Mon Oct 26");
		assert!(widget.items[0].rail);
		assert_eq!(widget.items[0].width, (0.0, 1.0));
		assert_eq!(widget.items[1].left, (0.0, 1.0));
		assert_eq!(widget.all_day[0].title, "✓ File the receipt");
		assert_eq!(widget.all_day[0].id, "File the receipt");
		assert_eq!(widget.all_day[0].calendar_id, "tasks:work");
		assert_eq!(widget.all_day[0].checked, Some(true));
	}

	fn campus_trip() -> PlaceSettings {
		let place = |id: u64, name: &str| Place {
			id,
			name: name.to_owned(),
			address: String::new(),
			place_id: String::new(),
			lat: 0.0,
			lng: 0.0,
			favorite: false,
		};
		PlaceSettings {
			home: Some(1),
			places: vec![place(1, "Home"), place(2, "Campus")],
			default_mode: TravelMode::Bike,
			show: true,
			routes: vec![SavedRoute {
				from: 1,
				to: 2,
				mode: TravelMode::Bike,
				seconds: 1190,
				meters: 5300,
			}],
			..PlaceSettings::default()
		}
	}

	fn at_campus(mut event: Event) -> Event {
		event.details.location = "Campus".into();
		event
	}

	#[test]
	fn a_trip_reaches_the_widget_on_the_item_it_leads_to() {
		let day = build_with_travel(
			vec![
				event("Standup", "work", at(8, 0), at(8, 30)),
				at_campus(event("Lecture", "work", at(9, 0), at(10, 0))),
			],
			&campus_trip(),
		);

		assert!(day.items[0].travel.is_none());
		let travel = day.items[1].travel.as_ref().unwrap();
		assert_eq!(travel.label, "20 min bike ride");
		assert_eq!(travel.minutes, 20);
		assert!(!travel.half_width);

		let json = serde_json::to_value(&day).unwrap();
		assert!(json["items"][0].get("travel").is_none());
		assert_eq!(json["items"][1]["travel"]["minutes"], 20);
		assert!(
			json["items"][1]["travel"]["paint"][0]
				.as_str()
				.unwrap()
				.starts_with('#')
		);
	}

	#[test]
	fn a_trip_is_half_as_wide_over_a_time_block() {
		let day = build_with_travel(
			vec![at_campus(event("Study", "blocks", at(9, 0), at(10, 0)))],
			&campus_trip(),
		);
		assert!(day.items[0].travel.as_ref().unwrap().half_width);
	}

	#[test]
	fn the_file_format_matches_what_the_kotlin_reader_expects() {
		let day = build(vec![event("Standup", "work", at(9, 0), at(10, 0))]);
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("widget-day.json");
		write_snapshot(&path, Some(&day), &AppearanceSettings::default(), || {
			day::Theme::DarkHighContrast
		})
		.unwrap();
		let json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();

		assert_eq!(json["theme"], "dark-high-contrast");
		assert_eq!(json["day"], "2026-10-26");
		assert_eq!(json["hours"][15], "3p");
		assert_eq!(json["updated"], "10a");
		assert_eq!(json["items"][0]["start"], 540);
		assert_eq!(json["items"][0]["end"], 600);
		assert!(
			json["items"][0]["paints"][0][0]
				.as_str()
				.unwrap()
				.starts_with('#')
		);
		assert_eq!(
			json["items"][0]["marks"],
			serde_json::json!(["note", "location"])
		);
		for mark in [Mark::Note, Mark::Location] {
			assert_eq!(json["mark_paths"][mark.name()], mark.path());
		}
	}

	#[test]
	fn an_item_without_notes_or_a_location_has_no_icons() {
		let day = build(vec![event("Lunch", "work", at(12, 0), at(13, 0))]);
		assert!(day.items[0].marks.is_empty());
		let json = serde_json::to_value(&day).unwrap();
		assert!(json["items"][0].get("marks").is_none());
	}

	#[test]
	fn changing_theme_retains_the_cached_day_and_does_not_rewrite_unchanged_data() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("widget-day.json");
		let day = build(vec![event("Standup", "work", at(9, 0), at(10, 0))]);
		write_snapshot(&path, Some(&day), &AppearanceSettings::default(), || {
			day::Theme::Light
		})
		.unwrap();
		assert!(
			write_snapshot(&path, None, &AppearanceSettings::default(), || {
				day::Theme::SystemHighContrast
			})
			.unwrap()
		);
		let mut json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
		assert_eq!(
			json.as_object_mut().unwrap().remove("theme").unwrap(),
			"system-high-contrast"
		);
		assert_eq!(
			json.as_object_mut().unwrap().remove("style").unwrap(),
			widget_style(&AppearanceSettings::default())
		);
		let items = json["items"].as_array_mut().unwrap();
		for item in items {
			item.as_object_mut().unwrap().remove("paints");
		}
		assert_eq!(json, serde_json::to_value(&day).unwrap());
		assert!(
			!write_snapshot(&path, None, &AppearanceSettings::default(), || {
				day::Theme::SystemHighContrast
			})
			.unwrap()
		);
	}

	#[test]
	fn theme_is_available_before_the_first_day_and_survives_the_first_calendar_update() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("widget-day.json");
		assert!(
			write_snapshot(&path, None, &AppearanceSettings::default(), || {
				day::Theme::Dark
			})
			.unwrap()
		);
		let json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
		assert_eq!(json["theme"], "dark");
		assert!(json["style"]["colors"]["dark"].is_object());
		assert!(json.get("day").is_none());
		let day = build(vec![]);
		write_snapshot(&path, Some(&day), &AppearanceSettings::default(), || {
			day::Theme::Dark
		})
		.unwrap();
		let json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
		assert_eq!(json["theme"], "dark");
		assert_eq!(json["day"], "2026-10-26");
	}
}

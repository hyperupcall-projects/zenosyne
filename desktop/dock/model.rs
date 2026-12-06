//! What the dock draws: every timed span of the day, stacked by importance.
//!
//! The day view packs overlapping events into columns, with the sources the
//! user ranked highest on the left. The dock keeps them all: each span is
//! drawn full width, and the most important source is painted last so it sits
//! on top. Spans behind it still show wherever the top span does not cover.

use crate::calendar::time_format::TimeFormat;
use chrono::{DateTime, Local, NaiveDate};
use iced::Color;

use crate::calendar::layout::{self, Span};
use crate::calendar::{self, Event, Store};
use crate::config::CalendarSettings;
use crate::timeblocking;

/// Minutes in a day, the height of the strip in minutes.
pub const DAY_MINUTES: i32 = 24 * 60;

/// How many characters of a description the hover card keeps.
const DESCRIPTION_CHARS: usize = 360;

/// The shortest stretch of the day the strip will narrow to. Anything less
/// is a grid that has not been laid out yet, not a view worth copying.
const MIN_WINDOW_MINUTES: f32 = 15.0;

/// The shortest stretch of the day Ctrl+wheel zooms the strip in to.
pub const MIN_ZOOM_MINUTES: f32 = 60.0;

/// What the short card's last line says, so a card that offers more than
/// one event can say something else.
pub const CLICK_HINT: &str = "Click for everything";

/// The stretch of the day the strip lays out along its length, in minutes
/// into the day. Normally the whole day; with "Match the side panel's hours"
/// it is whatever the panel's grid was showing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayWindow {
	pub start_min: f32,
	pub end_min: f32,
}

impl DayWindow {
	pub const WHOLE_DAY: Self = Self {
		start_min: 0.0,
		end_min: DAY_MINUTES as f32,
	};

	/// The part of the day a scrolled hour grid shows: `top` and `height` are
	/// its viewport in pixels and `hour_height` how tall an hour is drawn.
	pub fn from_grid(top: f32, height: f32, hour_height: f32) -> Option<Self> {
		if hour_height.is_nan() || hour_height <= 0.0 {
			return None;
		}
		let per_minute = hour_height / 60.0;
		Self::new(top / per_minute, (top + height) / per_minute)
	}

	/// A window clamped to the day, or `None` when too little of it is left.
	pub fn new(start_min: f32, end_min: f32) -> Option<Self> {
		if !start_min.is_finite() || !end_min.is_finite() {
			return None;
		}
		let day = DAY_MINUTES as f32;
		let start_min = start_min.clamp(0.0, day);
		let end_min = end_min.clamp(0.0, day);
		(end_min - start_min >= MIN_WINDOW_MINUTES).then_some(Self { start_min, end_min })
	}

	pub fn length(&self) -> f32 {
		self.end_min - self.start_min
	}

	pub fn contains(&self, minute: f32) -> bool {
		(self.start_min..=self.end_min).contains(&minute)
	}

	/// Whether any of the span from `start_min` to `end_min` falls inside.
	pub fn overlaps(&self, start_min: f32, end_min: f32) -> bool {
		start_min < self.end_min && end_min > self.start_min
	}

	/// The window `factor` times closer, keeping `anchor_min` where it is on
	/// the strip. It never narrows past [`MIN_ZOOM_MINUTES`] or widens past
	/// the whole day, and slides rather than shrinks to stay inside the day.
	pub fn zoomed(self, factor: f32, anchor_min: f32) -> Self {
		if !factor.is_finite() || factor <= 0.0 || !anchor_min.is_finite() {
			return self;
		}
		let day = DAY_MINUTES as f32;
		let length = (self.length() / factor).clamp(MIN_ZOOM_MINUTES.min(self.length()), day);
		let anchor = anchor_min.clamp(self.start_min, self.end_min);
		let into = (anchor - self.start_min) / self.length();
		Self::slid_into_day(anchor - into * length, length)
	}

	/// The window moved `minutes` later in the day (earlier when negative),
	/// stopping at either end of the day.
	pub fn panned(self, minutes: f32) -> Self {
		if !minutes.is_finite() {
			return self;
		}
		Self::slid_into_day(self.start_min + minutes, self.length())
	}

	fn slid_into_day(start_min: f32, length: f32) -> Self {
		let day = DAY_MINUTES as f32;
		let length = length.min(day);
		let start_min = start_min.clamp(0.0, day - length);
		Self {
			start_min,
			end_min: start_min + length,
		}
	}

	/// How the window travels over IPC: two numbers of minutes.
	pub fn to_reply(self) -> String {
		format!("{} {}", self.start_min, self.end_min)
	}

	/// Reads [`Self::to_reply`] back. Anything else, including the empty
	/// reply of a panel that has not laid out its grid, is `None`.
	pub fn parse(reply: &str) -> Option<Self> {
		let mut numbers = reply.split_whitespace().map(str::parse::<f32>);
		let (Some(Ok(start)), Some(Ok(end)), None) =
			(numbers.next(), numbers.next(), numbers.next())
		else {
			return None;
		};
		Self::new(start, end)
	}
}

/// One coloured stretch of the strip.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
	/// The event this span belongs to, so a pinned card survives a refresh.
	pub id: String,
	pub start_min: i32,
	pub end_min: i32,
	pub color: Color,
	/// A ticked-off task is drawn faded rather than hidden.
	pub completed: bool,
	/// Rank of the source it came from; 0 is the highest priority.
	pub priority: usize,
	/// The short card shown while hovering.
	pub card: Card,
	/// Everything about the segment, shown once it is clicked.
	pub full: Card,
	/// The call to join from the clicked card, when the event has one.
	pub join: Option<Join>,
}

/// A button on the clicked card that opens the event's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
	/// Names the service, such as "Open in Zoom".
	pub label: String,
	pub url: String,
}

/// What a card says about a segment, laid out by `card.rs`.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
	pub kind: Kind,
	pub title: String,
	/// The event's colour, for the stripe, the track and the timeline.
	pub color: Color,
	/// When it starts and ends, in minutes into the strip's day. Unlike a
	/// segment's, these are not cut to the day, so a night keeps its length.
	pub start_min: i32,
	pub end_min: i32,
	pub start_label: String,
	pub end_label: String,
	pub body: Body,
	pub rows: Vec<Row>,
	/// A muted line at the bottom, such as how to open the full card.
	pub hint: Option<String>,
}

impl Card {
	/// A card that is only a title and a muted line, for the strip's buttons.
	pub fn note(title: impl Into<String>, hint: impl Into<String>) -> Self {
		Self {
			kind: Kind::Note,
			title: title.into(),
			color: Color::TRANSPARENT,
			start_min: 0,
			end_min: 0,
			start_label: String::new(),
			end_label: String::new(),
			body: Body::None,
			rows: Vec::new(),
			hint: Some(hint.into()),
		}
	}
}

/// What sort of thing a card is about, which picks the icon by its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Event,
	Task {
		done: bool,
	},
	/// A time block, which holds tasks.
	Block,
	Habit,
	Sleep,
	/// Not an event: what a button on the strip does.
	Note,
}

/// The picture under a card's title.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
	None,
	/// A bar from the start to the end, filled up to now.
	Track,
	/// A time block's tasks, end to end from its start.
	Timeline(Timeline),
	/// A recorded night: the plan and the sleep on the same scale.
	Night {
		slept: Stretch,
		planned: Stretch,
	},
}

#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
	pub tasks: Vec<Slot>,
	/// When the last task finishes, which is past the block's end when it
	/// is overbooked.
	pub finish_min: i32,
	pub finish_label: String,
}

/// One task in a block.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
	pub title: String,
	pub start_min: i32,
	pub minutes: i32,
	pub start_label: String,
	pub done: bool,
}

/// A stretch of time with its ends written out.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
	pub start_min: i32,
	pub end_min: i32,
	pub start_label: String,
	pub end_label: String,
}

/// A line of detail under the body: an icon and some text.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
	pub icon: Icon,
	pub text: String,
	/// Notes are quieter than the facts above them.
	pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
	Calendar,
	Layers,
	Repeat,
	Moon,
	User,
	Users,
	Pin,
	Video,
	Notes,
	Check,
}

/// Every timed span of `day`, ordered back to front: the last element is the
/// highest-priority source and is drawn on top of the rest.
pub fn segments(
	store: &Store,
	settings: &CalendarSettings,
	day: NaiveDate,
	time_format: TimeFormat,
) -> Vec<Segment> {
	let offset = settings.day_end_minutes();
	let timed = store.timed_events_on(day, settings);

	let spans: Vec<Span> = timed
		.iter()
		.map(|event| {
			let start = minutes_into_day(event.start, day, offset);
			let end = minutes_into_day(event.end, day, offset);
			let (start_min, end_min) = layout::clamp_day(start, end).unwrap_or_else(|| {
				let start = start.clamp(0, DAY_MINUTES);
				(start, (start + 15).min(DAY_MINUTES))
			});
			Span { start_min, end_min }
		})
		.collect();

	let all = &store.events;
	let sources = store.display_sources(settings);

	let mut found: Vec<Segment> = timed
		.iter()
		.zip(&spans)
		.map(|(event, span)| {
			let assigned = assigned_tasks(all, event, settings);
			let priority = sources
				.iter()
				.position(|source| source.id == event.source_id())
				.unwrap_or(usize::MAX);
			let color = event.display_color(settings, &store.calendars);
			let about = About {
				event,
				assigned: &assigned,
				block: timeblocking::is_block(event, settings) || !assigned.is_empty(),
				calendar: store
					.calendars
					.iter()
					.find(|calendar| calendar.id == event.calendar_id)
					.map(|calendar| calendar.name.as_str()),
				color,
				day,
				offset,
				time_format,
			};
			Segment {
				id: event.id.clone(),
				start_min: span.start_min,
				end_min: span.end_min,
				color,
				completed: event.is_task() && event.completed,
				priority,
				card: card(&about, false),
				full: card(&about, true),
				join: crate::ui::meetings::links(event)
					.first()
					.map(|meeting| Join {
						label: meeting.label().to_owned(),
						url: meeting.url().to_owned(),
					}),
			}
		})
		.collect();

	// The highest priority, rank 0, sorts last.
	found.sort_by(|a, b| {
		b.priority
			.cmp(&a.priority)
			.then(a.start_min.cmp(&b.start_min))
			.then_with(|| a.id.cmp(&b.id))
	});
	found
}

/// A stretch of the day covered by the same two or more segments. The strip
/// paints it in diagonal stripes of all their colours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlap {
	pub start_min: i32,
	pub end_min: i32,
	/// Indices of the segments covering it, front to back: the first is the
	/// one painted on top, the one a hover picks.
	pub members: Vec<usize>,
	/// Whether the stripes lean the other way. Overlaps that touch alternate,
	/// so the boundary between two different sets stays visible.
	pub flipped: bool,
}

impl Overlap {
	pub fn contains(&self, minute: f32) -> bool {
		self.start_min as f32 <= minute && minute < self.end_min as f32
	}
}

/// Every stretch of the day where segments overlap, in order. `segments` is
/// ordered back to front, as [`segments`] returns it.
pub fn overlaps(segments: &[Segment]) -> Vec<Overlap> {
	let mut edges: Vec<i32> = segments
		.iter()
		.flat_map(|segment| [segment.start_min, segment.end_min])
		.collect();
	edges.sort_unstable();
	edges.dedup();

	let mut found: Vec<Overlap> = Vec::new();
	for pair in edges.windows(2) {
		let (start_min, end_min) = (pair[0], pair[1]);
		let members: Vec<usize> = (0..segments.len())
			.rev()
			.filter(|&index| {
				let segment = &segments[index];
				segment.start_min <= start_min && end_min <= segment.end_min
			})
			.collect();
		if members.len() < 2 {
			continue;
		}
		match found.last_mut() {
			// One segment's edge inside another's span splits the stretch
			// without changing who covers it.
			Some(last) if last.end_min == start_min && last.members == members => {
				last.end_min = end_min;
			}
			last => {
				let flipped = last.is_some_and(|last| last.end_min == start_min && !last.flipped);
				found.push(Overlap {
					start_min,
					end_min,
					members,
					flipped,
				});
			}
		}
	}
	found
}

/// The tasks assigned to `event`, when it is a time block, in the order they
/// were arranged in.
fn assigned_tasks<'a>(
	all: &'a [Event],
	event: &Event,
	settings: &CalendarSettings,
) -> Vec<&'a Event> {
	if !timeblocking::is_block(event, settings) {
		return Vec::new();
	}
	timeblocking::tasks_in(event, all, settings.day_start_hour())
}

/// Where "right now" sits in the day, in minutes, or `None` outside the day.
pub fn now_minute(
	now: DateTime<Local>,
	day: NaiveDate,
	settings: &CalendarSettings,
) -> Option<f32> {
	let minutes = minutes_into_day(now, day, settings.day_end_minutes());
	(0..DAY_MINUTES).contains(&minutes).then(|| {
		use chrono::Timelike;
		minutes as f32 + now.second() as f32 / 60.0
	})
}

fn minutes_into_day(when: DateTime<Local>, day: NaiveDate, offset: i32) -> i32 {
	let days = (when.date_naive() - day).num_days() as i32;
	days * DAY_MINUTES + calendar::minutes_from_midnight(when) - offset
}

/// Everything a card is made from.
struct About<'a> {
	event: &'a Event,
	/// The tasks in it, when it is a time block.
	assigned: &'a [&'a Event],
	block: bool,
	/// The name of the calendar it is on.
	calendar: Option<&'a str>,
	color: Color,
	day: NaiveDate,
	/// Minutes past midnight at which the strip's day begins.
	offset: i32,
	time_format: TimeFormat,
}

impl About<'_> {
	fn minute(&self, when: DateTime<Local>) -> i32 {
		minutes_into_day(when, self.day, self.offset)
	}

	fn clock(&self, when: DateTime<Local>) -> String {
		calendar::time_format::clock(when, self.time_format)
	}

	fn stretch(&self, start: DateTime<Local>, end: DateTime<Local>) -> Stretch {
		Stretch {
			start_min: self.minute(start),
			end_min: self.minute(end),
			start_label: self.clock(start),
			end_label: self.clock(end),
		}
	}
}

/// `full` keeps the whole description and every guest; the hover card cuts
/// them short and says how to see the rest.
fn card(about: &About, full: bool) -> Card {
	let event = about.event;
	let details = &event.details;
	let night = details
		.sleep
		.as_ref()
		.and_then(|record| Some((record.actual_start?, record.actual_end?)));

	let kind = if details.sleep.is_some() {
		Kind::Sleep
	} else if event.is_task() {
		Kind::Task {
			done: event.completed,
		}
	} else if about.block {
		Kind::Block
	} else if event.is_habit() {
		Kind::Habit
	} else {
		Kind::Event
	};
	let title = match kind {
		Kind::Sleep => calendar::sleep::title(event),
		_ => event.title.clone(),
	};

	let body = match (kind, night) {
		(Kind::Block, _) => Body::Timeline(timeline(about)),
		(Kind::Sleep, Some((start, end))) => Body::Night {
			slept: about.stretch(start, end),
			planned: about.stretch(event.start, event.end),
		},
		_ => Body::Track,
	};

	let mut rows = Vec::new();
	let mut row = |icon, text: String, muted| rows.push(Row { icon, text, muted });
	if kind == Kind::Event
		&& let Some(name) = about.calendar.filter(|name| !name.trim().is_empty())
	{
		row(Icon::Calendar, name.trim().to_owned(), false);
	}
	if !details.organizer.trim().is_empty() {
		row(Icon::User, details.organizer.trim().to_owned(), false);
	}
	if !details.location.trim().is_empty() {
		row(Icon::Pin, details.location.trim().to_owned(), false);
	}
	if !details.meeting.trim().is_empty() {
		row(Icon::Video, details.meeting.trim().to_owned(), false);
	}
	if !details.attendees.is_empty() {
		let guests = if full {
			details.attendees.join(", ")
		} else {
			format!("{} attendees", details.attendees.len())
		};
		row(Icon::Users, guests, false);
	}
	let description = details.description.trim();
	if !description.is_empty() {
		let notes = if full {
			description.to_owned()
		} else {
			truncate(description, DESCRIPTION_CHARS)
		};
		row(Icon::Notes, notes, true);
	}

	Card {
		kind,
		title,
		color: about.color,
		start_min: about.minute(event.start),
		end_min: about.minute(event.end),
		start_label: about.clock(event.start),
		end_label: about.clock(event.end),
		body,
		rows,
		hint: (!full).then(|| CLICK_HINT.to_owned()),
	}
}

/// A block's tasks, end to end from its start, in the order they were
/// arranged in.
fn timeline(about: &About) -> Timeline {
	let block = about.event;
	let slots = timeblocking::layout(block, about.assigned);
	let tasks = about
		.assigned
		.iter()
		.zip(&slots)
		.map(|(task, &(start, end))| Slot {
			title: task.title.clone(),
			start_min: about.minute(start),
			minutes: (end - start).num_minutes() as i32,
			start_label: about.clock(start),
			done: task.completed,
		})
		.collect();
	let finish = slots.last().map_or(block.start, |&(_, end)| end);
	Timeline {
		tasks,
		finish_min: about.minute(finish),
		finish_label: about.clock(finish),
	}
}

fn truncate(text: &str, limit: usize) -> String {
	if text.chars().count() <= limit {
		return text.to_owned();
	}
	let mut short: String = text.chars().take(limit).collect();
	short.push('…');
	short
}

#[cfg(test)]
mod tests {
	use chrono::{Duration, TimeZone};

	use super::*;
	use crate::calendar::{Calendar, Details, Snapshot};

	fn at(day: NaiveDate, hour: u32, minute: u32) -> DateTime<Local> {
		Local
			.from_local_datetime(&day.and_hms_opt(hour, minute, 0).unwrap())
			.unwrap()
	}

	fn event(id: &str, calendar_id: &str, start: DateTime<Local>, minutes: i64) -> Event {
		Event {
			id: id.into(),
			calendar_id: calendar_id.into(),
			title: id.into(),
			start,
			end: start + Duration::minutes(minutes),
			all_day: false,
			color: Color::WHITE,
			completed: false,
			details: Details::default(),
		}
	}

	fn calendar(id: &str) -> Calendar {
		Calendar {
			id: id.into(),
			name: id.into(),
			color: Color::WHITE,
			primary: false,
			selected_by_google: true,
		}
	}

	fn store(events: Vec<Event>, day: NaiveDate) -> Store {
		Store::with_snapshot(Snapshot {
			revision: 0,
			calendars: vec![calendar("work"), calendar("home")],
			events,
			day,
			fetched_at: at(day, 8, 0),
			notice: None,
		})
	}

	#[test]
	fn every_overlapping_segment_is_kept_with_the_highest_priority_on_top() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 27).unwrap();
		let settings = CalendarSettings {
			source_order: vec!["home".into(), "work".into()],
			..CalendarSettings::default()
		};
		let store = store(
			vec![
				event("standup", "work", at(day, 9, 0), 60),
				event("dentist", "home", at(day, 9, 30), 60),
				event("lunch", "work", at(day, 12, 0), 30),
			],
			day,
		);

		let found = segments(&store, &settings, day, TimeFormat::TwentyFourHour);
		let titles: Vec<_> = found
			.iter()
			.map(|segment| segment.card.title.as_str())
			.collect();

		// Back to front, so `dentist` (home ranks first) is painted last.
		assert_eq!(titles, ["standup", "lunch", "dentist"]);
		assert!(found[0].priority > found[2].priority);
	}

	#[test]
	fn segments_carry_their_minutes_into_the_day() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 27).unwrap();
		let settings = CalendarSettings::default();
		let store = store(vec![event("standup", "work", at(day, 9, 15), 45)], day);

		let found = segments(&store, &settings, day, TimeFormat::TwentyFourHour);

		assert_eq!(found.len(), 1);
		assert_eq!((found[0].start_min, found[0].end_min), (555, 600));
	}

	#[test]
	fn now_is_only_marked_inside_the_day() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 27).unwrap();
		let settings = CalendarSettings::default();

		assert_eq!(now_minute(at(day, 10, 0), day, &settings), Some(600.0));
		assert_eq!(
			now_minute(at(day, 10, 0), day.succ_opt().unwrap(), &settings),
			None
		);
	}

	#[test]
	fn a_scrolled_grid_gives_the_minutes_it_shows() {
		// 60px an hour, scrolled two hours down, ten hours tall.
		let window = DayWindow::from_grid(120.0, 600.0, 60.0).unwrap();

		assert_eq!((window.start_min, window.end_min), (120.0, 720.0));
		assert_eq!(DayWindow::parse(&window.to_reply()), Some(window));
	}

	#[test]
	fn a_window_stays_inside_the_day_and_refuses_nonsense() {
		let window = DayWindow::from_grid(-50.0, 100_000.0, 60.0).unwrap();
		assert_eq!(window, DayWindow::WHOLE_DAY);

		// A grid that has not been laid out yet has no height.
		assert_eq!(DayWindow::from_grid(0.0, 0.0, 60.0), None);
		assert_eq!(DayWindow::from_grid(0.0, 600.0, 0.0), None);
		assert_eq!(DayWindow::new(f32::NAN, 600.0), None);

		for reply in ["", "120", "120 720 9", "a b", "720 120"] {
			assert_eq!(DayWindow::parse(reply), None, "{reply:?}");
		}
	}

	#[test]
	fn long_descriptions_are_cut_for_the_card() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 27).unwrap();
		let mut long = event("long", "work", at(day, 9, 0), 30);
		long.details.description = "x".repeat(1000);
		let store = store(vec![long], day);

		let found = segments(
			&store,
			&CalendarSettings::default(),
			day,
			TimeFormat::TwentyFourHour,
		);
		let notes = |card: &Card| {
			let row = card.rows.iter().find(|row| row.icon == Icon::Notes);
			row.unwrap().text.chars().count()
		};

		assert_eq!(notes(&found[0].card), DESCRIPTION_CHARS + 1);
		assert_eq!(found[0].card.hint.as_deref(), Some(CLICK_HINT));
		assert_eq!(notes(&found[0].full), 1000);
		assert_eq!(found[0].full.hint, None);
		// An event on a calendar names it, and times its bar.
		assert_eq!(found[0].card.kind, Kind::Event);
		assert_eq!(found[0].card.body, Body::Track);
		assert_eq!(found[0].card.rows[0].text, "work");
		assert_eq!((found[0].card.start_min, found[0].card.end_min), (540, 570));
		assert_eq!(found[0].card.start_label, "09:00");
	}

	#[test]
	fn a_time_block_lays_its_tasks_end_to_end_from_its_start() {
		let day = NaiveDate::from_ymd_opt(2026, 10, 27).unwrap();
		let settings = CalendarSettings {
			app_calendar: Some("blocks".into()),
			..CalendarSettings::default()
		};
		let task = |id: &str, block: &str, order: i64, minutes: u32| {
			let mut task = event(id, "tasks:list", at(day, 0, 0), 0);
			task.id = crate::calendar::ids::event_id(id);
			task.all_day = true;
			task.details.task_data = Some(crate::task_db::TaskData {
				id: 100,
				metadata: crate::timeblocking::Metadata {
					block: Some(block.to_owned()),
					minutes,
					order,
					..Default::default()
				},
			});
			task
		};
		let mut done = task("first", "blocks/b1", 1, 30);
		done.completed = true;
		let store = store(
			vec![
				event("b1", "blocks", at(day, 9, 0), 60),
				task("second", "blocks/b1", 2, 45),
				done,
				task("elsewhere", "blocks/other", 1, 30),
			],
			day,
		);

		let found = segments(&store, &settings, day, TimeFormat::TwentyFourHour);
		let block = found.iter().find(|s| s.card.title == "b1").unwrap();

		assert_eq!(block.card.kind, Kind::Block);
		let Body::Timeline(timeline) = &block.full.body else {
			panic!("a block shows its tasks: {:?}", block.full.body);
		};
		let tasks: Vec<_> = timeline
			.tasks
			.iter()
			.map(|slot| (slot.title.as_str(), slot.start_min, slot.minutes, slot.done))
			.collect();
		assert_eq!(
			tasks,
			[("first", 540, 30, true), ("second", 570, 45, false)]
		);
		// The tasks run a quarter of an hour past the block.
		assert_eq!(timeline.finish_min, 615);
		assert_eq!(timeline.finish_label, "10:15");
		assert_eq!(block.card.body, block.full.body);
	}

	fn span(id: &str, start_min: i32, end_min: i32) -> Segment {
		let card = Card {
			title: id.into(),
			..Card::note("", "")
		};
		Segment {
			id: id.into(),
			start_min,
			end_min,
			color: Color::WHITE,
			completed: false,
			priority: 0,
			full: card.clone(),
			card,
			join: None,
		}
	}

	#[test]
	fn overlaps_list_who_covers_each_stretch_front_to_back() {
		// Back to front: `c` is painted on top.
		let segments = [span("a", 60, 180), span("b", 120, 240), span("c", 150, 200)];

		let found = overlaps(&segments);
		let stretches: Vec<_> = found
			.iter()
			.map(|o| (o.start_min, o.end_min, o.members.clone()))
			.collect();

		assert_eq!(
			stretches,
			[
				(120, 150, vec![1, 0]),
				(150, 180, vec![2, 1, 0]),
				(180, 200, vec![2, 1]),
			]
		);
		assert!(found[1].contains(150.0) && !found[1].contains(180.0));
	}

	#[test]
	fn touching_overlaps_lean_opposite_ways_and_a_gap_resets_them() {
		let segments = [
			span("a", 60, 180),
			span("b", 120, 240),
			span("c", 150, 200),
			// Apart from the rest.
			span("d", 600, 660),
			span("e", 630, 700),
		];

		let flips: Vec<_> = overlaps(&segments).iter().map(|o| o.flipped).collect();

		assert_eq!(flips, [false, true, false, false]);
	}

	#[test]
	fn an_edge_that_changes_nothing_does_not_split_an_overlap() {
		// An empty span puts an edge inside the overlap without covering it.
		let segments = [span("a", 0, 120), span("b", 0, 120), span("c", 60, 60)];

		let found = overlaps(&segments);

		assert_eq!(found.len(), 1);
		assert_eq!((found[0].start_min, found[0].end_min), (0, 120));
	}

	#[test]
	fn back_to_back_segments_do_not_overlap() {
		assert!(overlaps(&[span("a", 0, 60), span("b", 60, 120)]).is_empty());
	}

	#[test]
	fn zooming_keeps_the_anchor_still_and_stays_inside_the_day() {
		let whole = DayWindow::WHOLE_DAY;

		let closer = whole.zoomed(2.0, 360.0);
		assert_eq!((closer.start_min, closer.end_min), (180.0, 900.0));

		// Near the start of the day the window slides instead of shrinking.
		let edge = whole.zoomed(2.0, 0.0);
		assert_eq!((edge.start_min, edge.end_min), (0.0, 720.0));

		// It stops at an hour, and never widens past the day.
		assert_eq!(whole.zoomed(1000.0, 600.0).length(), MIN_ZOOM_MINUTES);
		assert_eq!(closer.zoomed(0.01, 600.0), whole);
		assert_eq!(whole.zoomed(f32::NAN, 600.0), whole);
	}

	#[test]
	fn panning_moves_the_window_and_stops_at_the_ends_of_the_day() {
		let window = DayWindow::new(600.0, 720.0).unwrap();

		assert_eq!(window.panned(60.0), DayWindow::new(660.0, 780.0).unwrap());
		assert_eq!(
			window.panned(-10_000.0),
			DayWindow::new(0.0, 120.0).unwrap()
		);
		assert_eq!(
			window.panned(10_000.0),
			DayWindow::new(1320.0, 1440.0).unwrap()
		);
		assert_eq!(DayWindow::WHOLE_DAY.panned(60.0), DayWindow::WHOLE_DAY);
	}

	#[test]
	fn a_segment_carries_the_call_to_join_from_its_text() {
		let day = NaiveDate::from_ymd_opt(2026, 11, 4).unwrap();
		let mut podcast = event("podcast", "work", at(day, 9, 0), 60);
		podcast.details.description =
			"Record at https://riverside.fm/studio/acme?t=abc. Notes: https://example.com/doc"
				.into();
		let mut standup = event("standup", "work", at(day, 11, 0), 15);
		standup.details.meeting = "https://meet.google.com/abc-defg-hij".into();
		let store = store(
			vec![podcast, standup, event("lunch", "work", at(day, 12, 0), 30)],
			day,
		);
		let found = segments(
			&store,
			&CalendarSettings::default(),
			day,
			TimeFormat::TwentyFourHour,
		);
		let join = |id: &str| {
			found
				.iter()
				.find(|segment| segment.id == id)
				.unwrap()
				.join
				.clone()
				.map(|join| (join.label, join.url))
		};
		assert_eq!(
			join("podcast"),
			Some((
				"Open in Riverside".into(),
				"https://riverside.fm/studio/acme?t=abc".into()
			))
		);
		assert_eq!(
			join("standup"),
			Some((
				"Open in Google Meet".into(),
				"https://meet.google.com/abc-defg-hij".into()
			))
		);
		assert_eq!(join("lunch"), None);
	}
}

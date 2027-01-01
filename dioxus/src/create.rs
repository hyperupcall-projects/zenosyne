//! Adding things: a task with the quick-add keywords, an event, a time block,
//! or a habit. Sleep is recorded from the calendar itself, as on the desktop.

use crate::back::Back;
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use dioxus::prelude::*;
use zenosyne_core::ai_input::events::ReviewDate;
use zenosyne_core::calendar::all_day::Mode;
use zenosyne_core::calendar::first_day::FirstDayOfWeek;
use zenosyne_core::calendar::time_format::TimeFormat;
use zenosyne_core::calendar::{self, Calendar, Details, Event};
use zenosyne_core::config::{AppearanceSettings, CalendarSettings, Config, ProjectsSettings};
use zenosyne_core::habits::Habit;
use zenosyne_core::places::{Place, PlaceSettings};
use zenosyne_core::recurrence::{self, Rule};
use zenosyne_core::task_input::{self, Value};
use zenosyne_core::timeblocking as tb;

use crate::ai_input::{self, Capture, CaptureIcons, TaskDraft};
use crate::calendar_gestures::TimeRange;
use crate::day::{self, EditContext, Extras, NewEvent};
use crate::editor::{
	CalendarField, DescriptionField, Field, FormSection, HabitField, LabelsField, LocationField,
	MeetingEditor, NotificationsEditor, PresenceEditor, ProjectsField, add_label, worker,
};
use crate::page_tabs::{self, Tab};
use crate::recurrence::RepeatEditor;
use crate::time_span::{AllDay, DateChip, DurationSlider, Length, NowButton, TimeChip, TimeSpan};
use preview::CalendarPreview;
use serde_json::json;
use zenosyne_core::calendar::preview::Preview;
use zenosyne_core::calendar::search::Search;
use zenosyne_core::theme::tab_icons::TabIcon;

mod preview;

/// What the sheet adds, one per tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	Task,
	Event,
	Block,
	Habit,
}

/// When a new event starts by default: the next hour today, or 9 on another day.
fn default_times(day: NaiveDate, today: NaiveDate, now_hour: u32) -> (String, String) {
	let hour = if day == today {
		(now_hour + 1).min(22)
	} else {
		9
	};
	(format!("{hour:02}:00"), format!("{:02}:00", hour + 1))
}

/// `date` (`YYYY-MM-DD`) at `time` (`HH:MM`), when both read.
fn date_time(date: &str, time: &str) -> Option<NaiveDateTime> {
	let day = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
	let (hour, minute) = calendar::parse_clock(time)?;
	day.and_hms_opt(hour, minute, 0)
}

/// A typed deadline's day and, when it has one, its time.
fn deadline_parts(deadline: &str) -> (String, String) {
	let mut parts = deadline.trim().splitn(2, char::is_whitespace);
	let day = parts.next().unwrap_or_default().to_owned();
	let time = parts.next().unwrap_or_default().trim().to_owned();
	(day, time)
}

/// The deadline text for a day and an optional time. No day means none.
fn deadline_text(day: &str, time: &str) -> String {
	match (day.trim(), time.trim()) {
		("", _) => String::new(),
		(day, "") => day.to_owned(),
		(day, time) => format!("{day} {time}"),
	}
}

/// A task chosen for a time on the grid is due then, for that long.
fn task_in_range(range: TimeRange) -> TaskDraft {
	let mut task = TaskDraft {
		due: range.start.date().to_string(),
		due_time: range.start.format("%H:%M").to_string(),
		..TaskDraft::default()
	};
	task.metadata.minutes = range.minutes();
	task
}

/// A new event, time block or habit as the draft that edits one once it
/// exists.
fn item_draft(
	new: &NewEvent,
	kind: Kind,
	calendar_id: &str,
) -> Result<calendar::EditDraft, String> {
	let (start, end) = new.range()?;
	let habit = kind == Kind::Habit;
	let extras = &new.extras;
	let event = Event {
		all_day: new.all_day,
		details: Details {
			description: new.description.clone(),
			color_id: calendar::colors::selection(&new.color_input)?,
			habit,
			projects: extras.projects.clone(),
			// Habits have no labels, as in their editor.
			labels: if habit {
				Vec::new()
			} else {
				extras.labels.clone()
			},
			options: extras.options.clone(),
			..Default::default()
		},
		..Event::new(
			String::new(),
			calendar_id.to_owned(),
			new.title.trim(),
			start,
			end,
		)
	};
	let mut draft = calendar::EditDraft::from_event(&event);
	draft.combined = new.combined && !new.all_day;
	draft.meeting = extras.meeting.clone();
	draft.meeting.add_typed_address();
	draft.creation_id.clone_from(&extras.creation_id);
	draft.rule = item_rule(extras.rule.as_ref(), habit, start.date_naive());
	// Refused here, a rule that cannot be written leaves no new habit behind.
	draft.validate()?;
	Ok(draft)
}

/// The rule chosen, or the one a new item starts from.
fn item_rule(chosen: Option<&Rule>, habit: bool, first_day: NaiveDate) -> Rule {
	chosen.cloned().unwrap_or_else(|| {
		if habit {
			Rule::weekly(first_day)
		} else {
			Rule::never(first_day)
		}
	})
}

/// Whether adding this event still leaves Zoom to be added on Google Calendar.
fn wants_zoom(new: &NewEvent) -> bool {
	new.extras.meeting.zoom_wanted() && !calendar::meeting::has_zoom_link(&new.description)
}

/// Adds an event to `calendar_id`. Zoom can only be added on Google's own page
/// for the event, so one that wants it waits for Google and answers with its
/// link. Blocking: callers run it on a worker.
fn create_event(new: &NewEvent, calendar_id: &str) -> Result<calendar::api::Inserted, String> {
	let draft = item_draft(new, Kind::Event, calendar_id)?;
	if wants_zoom(new) {
		calendar::all_day::create_confirmed(&draft, &new.description, &draft.meeting)
			.map_err(|error| error.to_string())
	} else {
		calendar::all_day::create(calendar_id, &draft, &new.description, Some(&draft.meeting))
	}
}

/// Blocking: callers run it on a worker. Returns the block's id and calendar.
fn create_time_block(
	new: &NewEvent,
	settings: &CalendarSettings,
) -> Result<(String, String), String> {
	let app_calendar = settings.app_calendar.as_deref().unwrap_or_default();
	let draft = item_draft(new, Kind::Block, app_calendar)?;
	calendar::create_time_block_from(settings.app_calendar.as_deref(), &draft)
}

/// Adds a habit event counting towards the habit picked, or else the one of
/// its title, which is created when there is none, as the desktop's Inbox
/// does. Blocking: callers run it on a worker.
fn create_habit(
	new: &NewEvent,
	settings: &CalendarSettings,
) -> Result<calendar::api::HabitEvent, String> {
	let app_calendar = settings.app_calendar.as_deref().unwrap_or_default();
	let draft = item_draft(new, Kind::Habit, app_calendar)?;
	let habit = match &new.extras.habit {
		Some(id) => id.clone(),
		None => crate::habits::for_title(&new.title)?,
	};
	let color = Some(draft.color_input.as_str()).filter(|color| !color.is_empty());
	calendar::create_habit(&draft, color, &habit)
}

/// What a recognized keyword will set, in words.
fn token_label(value: &Value, projects: &ProjectsSettings) -> String {
	match value {
		Value::Due(day) => format!("Due {}", day.format("%b %-d")),
		Value::Deadline(day) => format!("Deadline {}", day.format("%b %-d")),
		Value::Label(label) => format!("Label {label}"),
		Value::Project(id) => format!(
			"Project {}",
			projects
				.get(*id)
				.map_or("?", |project| project.name.as_str())
		),
		Value::Priority(priority) => format!("Priority {priority:?}"),
		Value::Minutes(minutes) => format!("Estimate {}", day::duration_label(*minutes)),
	}
}

#[component]
pub fn CreateSheet(
	settings: CalendarSettings,
	#[props(default)] models: zenosyne_core::ai_input::Settings,
	projects: ProjectsSettings,
	#[props(default)] places: PlaceSettings,
	calendars: Vec<Calendar>,
	default_calendar: Option<String>,
	day: NaiveDate,
	/// The time already chosen on the grid, which every kind starts from.
	#[props(default)]
	range: Option<TimeRange>,
	/// What is at work under From media, above the type tabs. Manual entry
	/// leaves the space empty.
	#[props(default)]
	capture: Capture,
	/// The tab to open on, as Android's launcher shortcuts ask. Otherwise an
	/// event for a chosen time and a task for anything else.
	#[props(default)]
	initial_kind: Option<Kind>,
	/// Title and description supplied by Android's Share menu.
	#[props(default)]
	initial_text: (String, String),
	#[props(default)] shared_picture: Option<std::path::PathBuf>,
	/// Start recording, or open the camera or the file picker, right away.
	#[props(default)]
	start_capture: bool,
	/// What is loaded, from which label suggestions are drawn.
	#[props(default)]
	events: Vec<Event>,
	#[props(default = TimeFormat::TwentyFourHour)] time_format: TimeFormat,
	/// How the calendar looks and what its filter lets through, for View in
	/// calendar.
	#[props(default)]
	appearance: AppearanceSettings,
	#[props(default)] search: Search,
	#[props(default)] on_config: Option<EventHandler<Config>>,
	on_created: EventHandler<()>,
	on_close: EventHandler<()>,
) -> Element {
	let today = day::today(&settings);
	let (start, end) = range.map_or_else(
		|| default_times(day, today, zenosyne_core::clock::now().hour()),
		|range| {
			(
				range.start.format("%H:%M").to_string(),
				range.end.format("%H:%M").to_string(),
			)
		},
	);
	let mut kind = use_signal(|| {
		if let Some(kind) = initial_kind {
			kind
		} else if range.is_some() {
			Kind::Event
		} else {
			Kind::Task
		}
	});
	let (initial_title, initial_description) = initial_text;
	let mut title = use_signal(move || initial_title);
	let mut description = use_signal(move || initial_description);
	let mut color_input = use_signal(String::new);
	let event_extras = use_signal(Extras::default);
	let block_extras = use_signal(Extras::default);
	let habit_extras = use_signal(Extras::default);
	let mut date = use_signal(|| range.map_or(day, |range| range.start.date()).to_string());
	let mut end_date = use_signal(|| range.map_or(day, |range| range.end.date()).to_string());
	let mut all_day = use_signal(|| false);
	let mut combined = use_signal(|| false);
	let mut start = use_signal(move || start);
	let mut end = use_signal(move || end);
	let event_default = default_calendar
		.filter(|id| {
			calendars.iter().any(|calendar| {
				&calendar.id == id
					&& !calendar.is_task_list()
					&& !calendar.is_app_calendar(&settings)
			})
		})
		.or_else(|| {
			calendars
				.iter()
				.find(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(&settings))
				.map(|calendar| calendar.id.clone())
		});
	let mut calendar_id = use_signal(move || event_default.unwrap_or_default());
	let mut busy = use_signal(|| false);
	let mut adding_all = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	let mut previewed = use_signal(|| None::<Preview>);
	let mut ai_active = use_signal(|| false);
	let mut task_details = use_signal(|| range.map(task_in_range).unwrap_or_default());
	let mut proposals = use_signal(Vec::<NewEvent>::new);
	// What was on the sheet before a proposal took its place.
	let mut before = use_signal(|| None::<(Kind, NewEvent)>);
	let mut selected = use_signal(|| None::<usize>);
	let mut capture = use_signal(move || capture);
	// Counts the ways chosen from From media, so that each starts afresh.
	let mut media_run = use_signal(|| 0u32);
	let form = EventForm {
		title,
		description,
		date,
		end_date,
		start,
		end,
		all_day,
		combined,
		color_input,
		extras: event_extras,
	};
	// Each kind keeps its own extras; the text and times are shared.
	let extras_of = move |kind: Kind| match kind {
		Kind::Block => block_extras,
		Kind::Habit => habit_extras,
		Kind::Event | Kind::Task => event_extras,
	};
	let filled_in = move |kind: Kind| NewEvent {
		// Time blocks and habits are always timed.
		all_day: all_day() && kind == Kind::Event,
		combined: combined() && kind == Kind::Event,
		extras: extras_of(kind)(),
		..form.get()
	};
	let mut review = Review {
		proposals,
		selected,
		form,
	};
	let mut pick = move |index: usize| {
		if selected().is_none() {
			before.set(Some((kind(), form.get())));
		}
		review.select(index);
		kind.set(Kind::Event);
		error.set(None);
	};
	let (context_title, context_task) = task_details().merge(&title(), today, &projects);
	let task_anchor = calendar::deadline::parse_date(&context_task.due).unwrap_or(today);
	let ai_context = json!({"title":context_title,"description":description(),"due":context_task.due,"due_time":context_task.due_time,"deadline":context_task.deadline,"metadata":context_task.metadata,"projects":projects.items,"today":today.to_string()});
	let patch_projects = projects.clone();

	let targets: Vec<Calendar> = calendars
		.iter()
		.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(&settings))
		.cloned()
		.collect();
	// The kind chip beside the title, in the color chosen so far or else the
	// kind's own, as an item that exists shows it.
	let chip = {
		use zenosyne_core::calendar::colors;
		let (name, color) = match kind() {
			Kind::Task => ("Task", colors::TASK),
			Kind::Event => (
				"Event",
				targets
					.iter()
					.find(|calendar| calendar.id == calendar_id())
					.map_or(colors::DEFAULT_EVENT, |calendar| calendar.color),
			),
			Kind::Block => ("Time block", settings.time_block_color()),
			Kind::Habit => ("Habit", settings.habit_color()),
		};
		day::Source {
			name: name.to_owned(),
			color: colors::resolve(&color_input()).unwrap_or(color),
		}
	};
	let tokens: Vec<String> = if kind() == Kind::Task {
		task_input::detect(&title(), today, &projects)
			.iter()
			.map(|token| token_label(&token.value, &projects))
			.collect()
	} else {
		Vec::new()
	};
	// Whether the span has clock times, and how long it lasts when it does.
	let timed = !(kind() == Kind::Event && all_day());
	let timed_span = date_time(&date(), &start())
		.map(calendar::local_time)
		.zip(date_time(&end_date(), &end()).map(calendar::local_time))
		.filter(|(from, to)| from < to);
	let duration_occupied = timed_span
		.filter(|_| timed)
		.map_or_else(Vec::new, |(from, _)| {
			calendar::span::occupied(from, None, &events, &calendars, &settings)
		});
	let first_day = NaiveDate::parse_from_str(date().trim(), "%Y-%m-%d").unwrap_or(day);
	let habit = kind() == Kind::Habit;
	let mut extras = extras_of(kind());
	// A habit always repeats, so its switch is locked on.
	let rule = item_rule(extras.read().rule.as_ref(), habit, first_day);
	let week_start = settings.first_day_of_week;
	let default_minutes = settings.default_task_minutes();
	let tabs = [
		("Task", Kind::Task, TabIcon::Task),
		("Event", Kind::Event, TabIcon::Schedule),
		("Time block", Kind::Block, TabIcon::Timeline),
		("Habit", Kind::Habit, TabIcon::Habit),
	]
	.map(|(label, page, icon)| Tab {
		page,
		label,
		icon,
		dot: false,
	});
	let pick_kind = move |this: Kind| {
		if kind() == this {
			return;
		}
		if kind() == Kind::Event {
			review.stash();
			selected.set(None);
		}
		kind.set(this);
		error.set(None);
	};
	// What Add would save, or all that was found in media while that is being
	// gone through.
	let view_in_calendar = {
		let settings = settings.clone();
		let projects = projects.clone();
		let rule = rule.clone();
		let color = chip.color;
		move || -> Result<Preview, String> {
			let shown = kind();
			let new = filled_in(shown);
			let items = match (shown, selected()) {
				(Kind::Task, _) => {
					let (title, draft) = task_details().merge(&new.title, today, &projects);
					vec![preview::task(&title, &draft, &settings, color)?]
				}
				(Kind::Event, Some(current)) => proposals
					.read()
					.iter()
					.enumerate()
					.map(|(index, found)| {
						let found = if index == current { &new } else { found };
						let color = calendar::colors::resolve(&found.color_input).unwrap_or(color);
						let rule = found.extras.rule.clone().filter(Rule::repeats);
						preview::item(shown, found, rule, color)
					})
					.collect::<Result<Vec<_>, _>>()?,
				_ => {
					let repeat = Some(rule.clone()).filter(Rule::repeats);
					vec![preview::item(shown, &new, repeat, color)?]
				}
			};
			let mut preview = Preview::new(items, true, &settings);
			// The one being gone through is the one to bring into view.
			if let Some(current) = selected().filter(|_| shown == Kind::Event) {
				preview.pick(current, &settings);
			}
			Ok(preview)
		}
	};
	let preview_settings = settings.clone();
	let meeting_context = (kind() == Kind::Event).then(|| EditContext {
		settings: settings.clone(),
		projects: projects.clone(),
		places: places.clone(),
		calendars: calendars.clone(),
		events: events.clone(),
		time_format,
	});

	let submit_projects = projects.clone();
	let account = calendars
		.iter()
		.find(|calendar| calendar.primary && !calendar.is_task_list())
		.map(|calendar| calendar.id.clone());
	let save = Callback::new(move |batch: bool| {
		if busy() || ai_active() {
			return;
		}
		if batch {
			if selected().is_none() || proposals.read().len() < 2 {
				return;
			}
			review.select(0);
		}
		let settings = settings.clone();
		let projects = submit_projects.clone();
		let target = calendar_id();
		let chosen = kind();
		let account = account.clone();
		busy.set(true);
		adding_all.set(batch);
		error.set(None);
		spawn(async move {
			loop {
				let mut new = filled_in(chosen);
				if chosen == Kind::Event && wants_zoom(&new) && new.extras.creation_id.is_none() {
					match calendar::operations::new_id() {
						Ok(id) => {
							let mut extras = event_extras;
							extras.write().creation_id = Some(id.clone());
							new.extras.creation_id = Some(id);
						}
						Err(message) => {
							error.set(Some(message));
							break;
						}
					}
				}
				let settings = settings.clone();
				let target = target.clone();
				let account = account.clone();
				let saving_proposal = selected().filter(|_| chosen == Kind::Event);
				let (task_title, mut task) = task_details().merge(&new.title, today, &projects);
				let result = worker(move || match chosen {
					Kind::Task => {
						task.metadata.color = calendar::colors::selection(&new.color_input)?;
						task.save(&task_title, &new.description, &settings)
							.map(|_| ())
					}
					Kind::Event if target.is_empty() => Err("Choose a calendar".to_owned()),
					Kind::Event => {
						let added = create_event(&new, &target)?;
						if wants_zoom(&new)
							&& let Some(url) =
								calendar::meeting::zoom_setup_url(&added.link, account.as_deref())
						{
							// The event is added by now, and its editor offers this
							// page again.
							let _ = calendar::oauth::open_in_browser(&url);
						}
						Ok(())
					}
					Kind::Block => create_time_block(&new, &settings).map(|_| ()),
					Kind::Habit => create_habit(&new, &settings).map(|_| ()),
				})
				.await;
				if let Err(message) = result {
					// What is wrong is said on the form, where it can be put right.
					previewed.set(None);
					error.set(Some(message));
					break;
				}
				crate::motion::cue(zenosyne_core::motion::Cue::Add);
				on_created.call(());
				if let Some(index) = saving_proposal {
					proposals.write().remove(index);
					selected.set(None);
					let remaining = proposals.read().len();
					if remaining > 0 {
						review.select(index.min(remaining - 1));
						if batch {
							continue;
						}
						break;
					}
				}
				adding_all.set(false);
				busy.set(false);
				on_close.call(());
				return;
			}
			adding_all.set(false);
			busy.set(false);
		});
	});
	let proposal_count = proposals.read().len();
	let batch = selected().is_some() && (proposal_count > 1 || adding_all());

	rsx! {
		// A whole screen rather than a card over the calendar. Cancel at its foot
		// closes it, so the heading has no close of its own.
		div { class: "modal-backdrop editor-backdrop create-backdrop",
			Back {
				undo: move |()| {
					if !busy() {
						on_close.call(());
					}
				},
				unsaved: !busy()
					&& (!title().trim().is_empty()
						|| !description().trim().is_empty()
						|| [event_extras, block_extras, habit_extras]
							.iter()
							.any(|extras| *extras.read() != Extras::default())
						|| proposal_count > 0),
			}
			form { class: "modal editor create-sheet", role: "dialog", aria_label: "Add", onsubmit: move |event: FormEvent| { event.prevent_default(); save.call(false); },
				div { class: "modal-head create-head",
					span { class: "capture-heading",
						{Capture::Manual.colored_icon()}
						span { class: "capture-label", {Capture::Manual.label()} }
					}
				}
				div { class: "create-media",
					FromMedia {
						disabled: busy() || ai_active(),
						on_choose: move |chosen| {
							error.set(None);
							capture.set(chosen);
							media_run += 1;
						},
					}
					// A keyed list of one, so that choosing again starts again.
					for run in (capture() != Capture::Manual).then_some(media_run()).into_iter() {
						ai_input::Controls {
							key: "{run}",
							settings: models.clone(), context: ai_context.clone(), capture: capture(), disabled: busy(), active: ai_active,
							shared_picture: shared_picture.clone().filter(|_| run == 0), start: start_capture || run > 0,
							on_close: move |()| {
								capture.set(Capture::Manual);
								ai_active.set(false);
							},
							on_patch: {
								let projects = patch_projects.clone();
								move |patch: zenosyne_core::ai_input::voice::Patch| {
									if selected().is_some() {
										error.set(Some("Finish reviewing the calendar events before dictating a task.".into()));
										return;
									}
									error.set(None);
									// What was dictated is a task, whichever tab was open.
									kind.set(Kind::Task);
									let (plain_title, mut draft) = task_details().merge(&title(), today, &projects);
									draft.apply(&patch);
									title.set(patch.title.unwrap_or(plain_title));
									if let Some(value) = patch.description { description.set(value); }
									task_details.set(draft);
								}
							},
							on_events: move |(found, source): (Vec<zenosyne_core::ai_input::events::Found>, &'static str)| {
								match found.into_iter().map(|found| found_draft(found, source)).collect::<Result<Vec<_>,_>>() {
									Ok(events) => {
										let first = proposals.read().len();
										proposals.write().extend(events);
										pick(first);
									},
									Err(message) => error.set(Some(message)),
								}
							},
						}
					}
					if proposal_count > 0 {
						EventReview {
							proposals: proposals(), current: selected(), edited: form.get(), time_format, disabled: busy() || ai_active(),
							on_select: pick,
							on_remove: move |index| {
								let reviewing = selected().is_some();
								if selected() == Some(index) { error.set(None); }
								review.remove(index);
								if reviewing && selected().is_none() && let Some((was, item)) = before.take() {
									form.set(item);
									kind.set(was);
								}
							},
						}
					}
				}
				div { class: "page-tabs create-tabs",
					{page_tabs::list("What to add", tabs, kind(), busy() || ai_active(), pick_kind)}
				}
				div { class: "modal-body editor-body",
					if let Some(message) = error() {
						p { class: "editor-error", role: "alert", "{message}" }
					}
					div { class: "create-title-row",
						input {
							class: "client-input create-title",
							r#type: "text",
							placeholder: "Add title",
							aria_label: "Title",
							disabled: busy(),
							value: "{title}",
							oninput: move |event| title.set(event.value()),
						}
						crate::editor::ColorChip { source: chip, value: color_input(), busy: busy(),
							on_input: move |v| color_input.set(v),
							on_pick: move |v| color_input.set(v),
						}
					}
					if kind() == Kind::Task {
						if !tokens.is_empty() {
							div { class: "token-row",
								for token in tokens {
									span { key: "{token}", class: "meta-pill", "{token}" }
								}
							}
						}
						TaskDetails {
							draft: task_details,
							description,
							projects: projects.clone(),
							places: places.clone(),
							events: events.clone(),
							time_format,
							today,
							repeat_anchor: task_anchor,
							default_minutes,
							week_start,
							disabled: busy(),
							on_config,
							on_error: move |message| error.set(Some(message)),
						}
					} else {
						FormSection { title: "Occurrence",
							TimeSpan {
								// Time blocks and habits are always timed.
								all_day: (kind() == Kind::Event).then(|| rsx! {
									AllDay {
										mode: if combined() {
											Mode::Combined
										} else if all_day() {
											Mode::Only
										} else {
											Mode::Intraday
										},
										disabled: busy(),
										on_select: move |mode: Mode| {
											all_day.set(mode == Mode::Only);
											combined.set(mode == Mode::Combined);
										},
									}
								}),
								start_label: "Start",
								start: rsx! {
									DateChip {
										value: date(),
										label: "Start date",
										disabled: busy(),
										on_change: move |value: String| {
											// Keep the end from falling before the start.
											if end_date() < value {
												end_date.set(value.clone());
											}
											date.set(value);
										},
									}
									if timed {
										TimeChip {
											value: start(),
											label: "Start time",
											format: time_format,
											disabled: busy(),
											on_change: move |value| start.set(value),
										}
										NowButton {
											disabled: busy(),
											on_change: move |value: String| {
												// An end the start has gone past follows it.
												let from = date_time(&date(), &value).map(calendar::local_time);
												if let Some(((was, to), from)) = timed_span.zip(from)
													&& from >= to
												{
													let to = from + (to - was);
													end_date.set(to.date_naive().to_string());
													end.set(to.format("%H:%M").to_string());
												}
												start.set(value);
											},
										}
									}
								},
								length: timed_span.filter(|_| timed).map(|(from, to)| rsx! {
									DurationSlider {
										key: "{kind():?}",
										minutes: (to - from).num_minutes(),
										occupied: duration_occupied,
										disabled: busy(),
										on_change: move |minutes: i64| {
											if let Some(from) = date_time(&date(), &start()).map(calendar::local_time) {
												let to = from + chrono::Duration::minutes(minutes);
												end_date.set(to.date_naive().to_string());
												end.set(to.format("%H:%M").to_string());
											}
										},
									}
								}),
								// An all-day end date is the last day covered.
								end_label: "End",
								end: rsx! {
									DateChip {
										value: end_date(),
										label: "End date",
										disabled: busy(),
										on_change: move |value| end_date.set(value),
									}
									if timed {
										TimeChip {
											value: end(),
											label: "End time",
											format: time_format,
											disabled: busy(),
											on_change: move |value| end.set(value),
										}
									}
								},
							}
							// Keyed lists of one, so that each kind opens nothing in the next.
							for shown in [kind()] {
								RepeatEditor {
									key: "{shown:?}",
									rule: rule.clone(),
									anchor: first_day,
									first_day: week_start,
									busy: busy(),
									locked: habit,
									on_action: {
										let rule = rule.clone();
										move |action: recurrence::Action| {
											let mut next = rule.clone();
											next.apply_action(action, first_day);
											extras.write().rule = Some(next);
										}
									},
								}
							}
						}
						FormSection { title: "Details",
							if kind() == Kind::Event {
								CalendarField {
									calendars: targets,
									selected: calendar_id(),
									busy: busy(),
									on_pick: move |id| calendar_id.set(id),
								}
							}
							DescriptionField {
								value: description(),
								busy: busy(),
								on_input: move |value| description.set(value),
								on_commit: move |value| description.set(value),
							}
						}
						for shown in [kind()] {
							FormSection { key: "{shown:?}", title: "Organization",
								ProjectsField {
									selected: extras.read().projects.clone(),
									projects: projects.clone(),
									busy: busy(),
									on_add: move |id| {
										let mut extras = extras.write();
										if !extras.projects.contains(&id) {
											extras.projects.push(id);
											extras.projects.sort_unstable();
										}
									},
									on_remove: move |id| extras.write().projects.retain(|existing| *existing != id),
								}
								if habit {
									HabitField {
										current: extras.read().habit.clone(),
										none: Some("Match the title"),
										busy: busy(),
										on_pick: move |habit: Option<Habit>| {
											// The event goes by its habit's name.
											if let Some(habit) = &habit {
												title.set(habit.name.clone());
											}
											extras.write().habit = habit.map(|habit| habit.id);
										},
									}
								} else {
									LabelsField {
										labels: extras.read().labels.clone(),
										events: events.clone(),
										busy: busy(),
										on_add: move |label: String| add_label(&mut extras.write().labels, &label),
										on_remove: move |label: String| extras.write().labels.retain(|existing| existing != &label),
									}
								}
							}
						}
						if let Some(context) = meeting_context {
							FormSection { title: "Meeting",
								MeetingEditor {
									form: extras.read().meeting.clone(),
									event: None,
									block: false,
									context,
									busy: busy(),
									on_saved: |()| {},
									on_action: move |action: calendar::meeting::Action| extras.write().meeting.update(action),
								}
							}
						}
						FormSection { title: "Other",
							PresenceEditor {
								options: extras.read().options.clone(),
								busy: busy(),
								on_action: move |action| extras.write().options.update(action),
							}
							NotificationsEditor {
								options: extras.read().options.clone(),
								busy: busy(),
								on_action: move |action| extras.write().options.update(action),
							}
						}
					}
				}
				CreateActions {
					batch_count: batch.then_some(proposal_count),
					busy: busy(), adding_all: adding_all(), disabled: busy() || ai_active(),
					on_view: move |_| match view_in_calendar() {
						Ok(preview) => {
							error.set(None);
							previewed.set(Some(preview));
						}
						Err(message) => error.set(Some(message)),
					},
					on_batch: move |_| save.call(true),
					on_cancel: move |_| on_close.call(()),
				}
			}
			// Over the form rather than in its place, so that what was typed and
			// how far down it was scrolled are as they were.
			if previewed.read().is_some() {
				CalendarPreview {
					preview: previewed,
					settings: preview_settings,
					calendars: calendars.clone(),
					events: events.clone(),
					day,
					search,
					appearance,
					add_label: match (batch, busy()) {
						(true, true) => "Adding all…".to_owned(),
						(true, false) => format!("Add all ({proposal_count})"),
						(false, true) => "Adding…".to_owned(),
						(false, false) => "Add".to_owned(),
					},
					busy: busy(),
					on_add: move |()| save.call(batch),
				}
			}
		}
	}
}

#[component]
fn EventReview(
	proposals: Vec<NewEvent>,
	current: Option<usize>,
	edited: NewEvent,
	time_format: TimeFormat,
	disabled: bool,
	on_select: EventHandler<usize>,
	on_remove: EventHandler<usize>,
) -> Element {
	rsx! {
		div { class: "ai-review", role: "group", aria_label: "Detected events",
			for (index, cached) in proposals.iter().enumerate() {
				{
					let proposal = if Some(index) == current { &edited } else { cached };
					let date = ReviewDate::new(&proposal.date, &proposal.start, proposal.all_day, time_format);
					let name = if proposal.title.trim().is_empty() { "Untitled event" } else { &proposal.title };
					rsx! {
						div { class: "ai-proposal",
							button { class: "btn ai-proposal-pick", r#type: "button", disabled, aria_pressed: (Some(index) == current).to_string(),
								onclick: move |_| on_select.call(index),
								span { class: "ai-proposal-date", span { "{date.month}" } strong { "{date.day}" } }
								span { class: "ai-proposal-summary", strong { "{name}" } small { "{date.schedule}" } }
							}
							button { class: "btn icon ai-proposal-remove", r#type: "button", aria_label: "Remove {name}", disabled,
								onclick: move |_| on_remove.call(index), "×"
							}
						}
					}
				}
			}
		}
		hr { class: "ai-review-divider" }
	}
}

#[component]
fn CreateActions(
	batch_count: Option<usize>,
	busy: bool,
	adding_all: bool,
	disabled: bool,
	on_view: EventHandler<()>,
	on_batch: EventHandler<()>,
	on_cancel: EventHandler<()>,
) -> Element {
	rsx! {
		div { class: "editor-footer create-actions",
			button { class: "btn create-view", r#type: "button", disabled, onclick: move |_| on_view.call(()),
				{zenosyne_core::calendar::preview::LABEL}
			}
			if let Some(count) = batch_count {
				button { class: "btn", r#type: "button", disabled, onclick: move |_| on_batch.call(()),
					if adding_all { "Adding all…" } else { "Add all ({count})" }
				}
			}
			button { class: "btn", r#type: "button", disabled: busy, onclick: move |_| on_cancel.call(()), "Cancel" }
			button { class: "btn primary create-add", r#type: "submit", disabled,
				if busy && !adding_all { "Adding…" } else { "Add" }
			}
		}
	}
}

/// The button at the top of the add sheet, and the list that drops from it:
/// each way to fill the sheet in from voice, text or a picture.
#[component]
fn FromMedia(disabled: bool, on_choose: EventHandler<Capture>) -> Element {
	use zenosyne_core::footer;
	let mut open = use_signal(|| false);
	let shown = open() && !disabled;
	rsx! {
		div { class: "from-media",
			button {
				class: "btn from-media-button",
				r#type: "button",
				disabled,
				aria_haspopup: "menu",
				aria_expanded: shown.to_string(),
				onclick: move |_| open.toggle(),
				{crate::more_menu::layered_icon("panel-footer-icon", "multimedia", footer::multimedia(false))}
				{footer::FROM_MEDIA_LABEL}
			}
			if shown {
				MediaMenu {
					on_choose: move |capture| {
						open.set(false);
						on_choose.call(capture);
					},
					on_close: move |()| open.set(false),
				}
			}
		}
	}
}

#[component]
fn MediaMenu(on_choose: EventHandler<Capture>, on_close: EventHandler<()>) -> Element {
	rsx! {
		Back { undo: on_close }
		div { class: "menu-dismiss", onclick: move |_| on_close.call(()) }
		div { class: "media-menu", role: "menu", aria_label: zenosyne_core::footer::MULTIMEDIA_TIP,
			for option in Capture::MULTIMEDIA {
				button {
					key: "{option.label()}",
					class: "capture-option",
					r#type: "button",
					role: "menuitem",
					onclick: move |_| on_choose.call(option),
					span { class: "capture-icon-slot", {option.colored_icon()} }
					"{option.label()}"
				}
			}
		}
	}
}

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
struct EventForm {
	title: Signal<String>,
	description: Signal<String>,
	date: Signal<String>,
	end_date: Signal<String>,
	start: Signal<String>,
	end: Signal<String>,
	all_day: Signal<bool>,
	combined: Signal<bool>,
	color_input: Signal<String>,
	/// An event's; time blocks and habits have their own.
	extras: Signal<Extras>,
}
impl EventForm {
	fn get(self) -> NewEvent {
		NewEvent {
			title: (self.title)(),
			description: (self.description)(),
			date: (self.date)(),
			end_date: (self.end_date)(),
			start: (self.start)(),
			end: (self.end)(),
			all_day: (self.all_day)(),
			combined: (self.combined)(),
			color_input: (self.color_input)(),
			extras: (self.extras)(),
		}
	}
	fn set(mut self, value: NewEvent) {
		self.title.set(value.title);
		self.description.set(value.description);
		self.date.set(value.date);
		self.end_date.set(value.end_date);
		self.start.set(value.start);
		self.end.set(value.end);
		self.all_day.set(value.all_day);
		self.combined.set(value.combined);
		self.color_input.set(value.color_input);
		self.extras.set(value.extras);
	}
}
#[derive(Clone, Copy)]
struct Review {
	proposals: Signal<Vec<NewEvent>>,
	selected: Signal<Option<usize>>,
	form: EventForm,
}
impl Review {
	fn stash(&mut self) {
		if let Some(index) = (self.selected)()
			&& let Some(slot) = self.proposals.write().get_mut(index)
		{
			*slot = self.form.get();
		}
	}
	fn select(&mut self, index: usize) {
		self.stash();
		let value = self.proposals.read().get(index).cloned();
		if let Some(value) = value {
			self.selected.set(Some(index));
			self.form.set(value);
		}
	}
	fn remove(&mut self, index: usize) {
		self.stash();
		self.proposals.write().remove(index);
		let old = (self.selected)();
		self.selected.set(None);
		if let Some(old) = old {
			if !self.proposals.read().is_empty() {
				self.select(if old > index {
					old - 1
				} else {
					old.min(self.proposals.read().len() - 1)
				});
			} else {
				self.form.title.set(String::new());
				self.form.description.set(String::new());
			}
		}
	}
}

/// An event read from a `source` ("picture" or "text"), as a proposal to review.
fn found_draft(
	found: zenosyne_core::ai_input::events::Found,
	source: &str,
) -> Result<NewEvent, String> {
	use chrono::{NaiveDate, NaiveTime};
	let parse_date = |v: &str| {
		NaiveDate::parse_from_str(v, "%Y-%m-%d")
			.map_err(|_| "The model returned an invalid date".to_owned())
	};
	let parse_time = |v: &str| {
		NaiveTime::parse_from_str(v, "%H:%M")
			.map_err(|_| "The model returned an invalid time".to_owned())
	};
	let date = found.date.as_deref().map(parse_date).transpose()?;
	let end_date = found
		.end_date
		.as_deref()
		.map(parse_date)
		.transpose()?
		.or(date);
	let start = found.start_time.as_deref().map(parse_time).transpose()?;
	let end = found.end_time.as_deref().map(parse_time).transpose()?;

	if let Some(date) = date {
		use chrono::TimeZone;
		for (day, time) in [
			(date, start.unwrap_or_default()),
			(end_date.unwrap_or(date), end.unwrap_or_default()),
		] {
			if chrono::Local
				.from_local_datetime(&day.and_time(time))
				.single()
				.is_none()
			{
				return Err(format!(
					"The {source} has an ambiguous or nonexistent local time; edit it and try again"
				));
			}
		}
		if let (Some(start), Some(end)) = (start, end)
			&& end_date.unwrap_or(date).and_time(end) <= date.and_time(start)
		{
			return Err("The model returned an event ending before it starts".into());
		}
	}
	let mut description = found.description.unwrap_or_default();
	if let Some(location) = found.location.filter(|v| !v.is_empty()) {
		description.push_str(&format!("\nLocation: {location}"));
	}
	if date.is_none() {
		description.push_str(&format!(
			"\nDate not found in {source}; enter a date before adding."
		));
	}
	let mut draft = NewEvent {
		title: found.title,
		description,
		date: date.map(|v| v.to_string()).unwrap_or_default(),
		end_date: end_date.map(|v| v.to_string()).unwrap_or_default(),
		start: start
			.map(|v| v.format("%H:%M").to_string())
			.unwrap_or_default(),
		end: end
			.map(|v| v.format("%H:%M").to_string())
			.unwrap_or_default(),
		all_day: start.is_none(),
		combined: false,
		color_input: String::new(),
		extras: Extras::default(),
	};
	if let Some(start) = start
		&& end.is_none()
	{
		let (end, rollover) = start.overflowing_add_signed(chrono::Duration::hours(1));
		draft.end = end.format("%H:%M").to_string();
		if rollover > 0 {
			draft.end_date = end_date
				.and_then(|v| v.succ_opt())
				.map(|v| v.to_string())
				.unwrap_or_default();
		}
	}
	if date.is_some() {
		draft.range()?;
	}
	Ok(draft)
}

/// A new task's fields, with the controls and sections of the task editor.
/// Nothing is saved until Add.
#[component]
fn TaskDetails(
	mut draft: Signal<TaskDraft>,
	mut description: Signal<String>,
	projects: ProjectsSettings,
	places: PlaceSettings,
	events: Vec<Event>,
	time_format: TimeFormat,
	today: NaiveDate,
	repeat_anchor: NaiveDate,
	/// How long it lasts without an estimate.
	default_minutes: u32,
	week_start: FirstDayOfWeek,
	disabled: bool,
	on_config: Option<EventHandler<Config>>,
	on_error: EventHandler<String>,
) -> Element {
	let values = draft();
	let metadata = values.metadata.clone();
	let dated = !values.due.trim().is_empty();
	// Without a day, or for all of it, a task has no clock times.
	let timed = dated && !values.due_time.trim().is_empty();
	let start = calendar::parse_clock(&values.due_time)
		.filter(|_| timed)
		.map(|(hour, minute)| i64::from(hour * 60 + minute));
	// The estimate sets how long it lasts, the default duration without one.
	let length = i64::from(if metadata.minutes == 0 {
		default_minutes
	} else {
		metadata.minutes
	});
	let end_text = start.map(|start| {
		let end = (start + length).min(24 * 60 - 1);
		format!("{:02}:{:02}", end / 60, end % 60)
	});
	let (deadline_day, deadline_time) = deadline_parts(&values.deadline);
	let has_deadline = !deadline_day.is_empty();
	let place = metadata.location.and_then(|id| places.place(id)).cloned();
	let rule = values.repeat.unwrap_or_else(|| Rule::never(repeat_anchor));
	// A length chosen on the span is the estimate.
	let set_minutes = move |minutes: i64| {
		let mut draft = draft;
		draft.write().metadata.minutes = u32::try_from(minutes.clamp(1, 10080)).unwrap_or(30);
	};

	rsx! {
		FormSection { title: "Occurrence",
			Field { label: "Due Date",
				TimeSpan {
					all_day: dated.then(|| rsx! {
						AllDay {
							mode: if !timed {
								Mode::Only
							} else if metadata.all_day_combined {
								Mode::Combined
							} else {
								Mode::Intraday
							},
							disabled,
							on_select: move |mode: Mode| {
								let mut draft = draft.write();
								// One task, shown at its time and among the all-day items.
								draft.metadata.all_day_combined = mode == Mode::Combined;
								if mode == Mode::Only {
									draft.due_time.clear();
								} else if draft.due_time.trim().is_empty() {
									let due = NaiveDate::parse_from_str(&draft.due, "%Y-%m-%d").unwrap_or(today);
									draft.due_time = default_times(due, today, zenosyne_core::clock::now().hour()).0;
								}
							},
						}
					}),
					start_label: "Start",
					start: rsx! {
						DateChip {
							value: values.due.clone(),
							label: "Due date",
							disabled,
							on_change: move |value| draft.write().set_due(value),
						}
						if timed {
							TimeChip {
								value: values.due_time.clone(),
								label: "Start time",
								format: time_format,
								disabled,
								on_change: move |value| draft.write().due_time = value,
							}
							NowButton { disabled, on_change: move |value| draft.write().due_time = value }
						}
						if dated {
							button {
								class: "modal-close",
								r#type: "button",
								aria_label: "Clear due date",
								title: "Clear due date",
								disabled,
								onclick: move |_| draft.write().set_due(String::new()),
								"×"
							}
						}
					},
					length: start.map(|start| rsx! {
						Length {
							minutes: length,
							// A task starts and ends on its one day.
							longest: Some(24 * 60 - 1 - start),
							disabled,
							on_change: set_minutes,
						}
					}),
					end_label: timed.then_some("End"),
					end: end_text.map(|end| rsx! {
						TimeChip {
							value: end,
							label: "End time",
							format: time_format,
							disabled,
							on_change: move |value: String| {
								let end = calendar::parse_clock(&value).map(|(hour, minute)| i64::from(hour * 60 + minute));
								if let Some((start, end)) = start.zip(end).filter(|(start, end)| end > start) {
									set_minutes(end - start);
								}
							},
						}
					}),
				}
				if !dated {
					p { class: "hint", "Without a day, it goes to the Inbox, unless the title names one." }
				}
			}
			if !timed {
				Field { label: "Duration",
					Length {
						minutes: length,
						longest: Some(i64::from(zenosyne_core::task_bulk::MAX_ESTIMATE_MINUTES)),
						disabled,
						on_change: set_minutes,
					}
				}
			}
			RepeatEditor {
				rule,
				anchor: repeat_anchor,
				first_day: week_start,
				busy: disabled,
				on_action: move |action| draft.write().change_repeat(action, repeat_anchor),
			}
			Field { label: "Deadline",
				div { class: "span-fields",
					DateChip {
						value: deadline_day.clone(),
						label: "Deadline",
						disabled,
						on_change: move |day: String| {
							let mut draft = draft.write();
							let (_, time) = deadline_parts(&draft.deadline);
							draft.deadline = deadline_text(&day, &time);
						},
					}
					if has_deadline {
						TimeChip {
							value: deadline_time.clone(),
							label: "Deadline time",
							format: time_format,
							disabled,
							on_change: move |time: String| {
								let mut draft = draft.write();
								let (day, _) = deadline_parts(&draft.deadline);
								draft.deadline = deadline_text(&day, &time);
							},
						}
						button {
							class: "modal-close",
							r#type: "button",
							aria_label: "Clear deadline",
							title: "Clear deadline",
							disabled,
							onclick: move |_| draft.write().deadline.clear(),
							"×"
						}
					}
				}
			}
		}
		FormSection { title: "Details",
			DescriptionField {
				value: description(),
				busy: disabled,
				on_input: move |value| description.set(value),
				on_commit: move |value| description.set(value),
			}
			LocationField {
				current: place,
				text: String::new(),
				places: places.clone(),
				busy: disabled,
				on_error,
				on_pick: move |place: Option<Place>| {
					let id = place.map(|place| place.id);
					if let Some(on_config) = on_config
						&& id.is_some_and(|id| places.place(id).is_none())
					{
						on_config.call(day::load_config());
					}
					draft.write().metadata.location = id;
				},
			}
		}
		FormSection { title: "Organization",
			ProjectsField {
				selected: metadata.projects.clone(),
				projects,
				busy: disabled,
				on_add: move |id| {
					let mut draft = draft.write();
					if !draft.metadata.projects.contains(&id) {
						draft.metadata.projects.push(id);
						draft.metadata.projects.sort_unstable();
					}
				},
				on_remove: move |id| draft.write().metadata.projects.retain(|existing| *existing != id),
			}
			LabelsField {
				labels: metadata.labels.clone(),
				events,
				busy: disabled,
				on_add: move |label: String| add_label(&mut draft.write().metadata.labels, &label),
				on_remove: move |label: String| draft.write().metadata.labels.retain(|existing| existing != &label),
			}
			Field { label: "Priority",
				div { class: "editor-row",
					{
						tb::Priority::ALL.into_iter().map(|priority| {
							let selected = Some(priority) == metadata.priority;
							rsx! {
								button {
									key: "{priority.label()}",
									class: "btn editor-grow priority",
									"data-priority": priority.key(),
									r#type: "button",
									aria_pressed: selected.to_string(),
									disabled,
									onclick: move |_| draft.write().metadata.priority = Some(priority),
									"{priority.label()}"
								}
							}
						})
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod media_tests;

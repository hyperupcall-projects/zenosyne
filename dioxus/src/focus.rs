//! A time block's focus page, as on the desktop: a Pomodoro that runs with
//! work, the plan and what actually happened in two lanes against the
//! clock, the block's end marked clearly with what follows it underneath,
//! and a way to extend the block while nothing is in the way.
//!
//! The arithmetic is `zenosyne_core::focus`'s, shared with the desktop. Work
//! sessions and distractions are the shared work log, so work started here
//! shows on the desktop and the other way around; the Pomodoro is this
//! device's own.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::back::Back;
use chrono::{DateTime, Duration, Local, TimeZone, Utc};
use dioxus::prelude::*;
use zenosyne_core::calendar::time_format::{self, TimeFormat};
use zenosyne_core::calendar::{self, Event};
use zenosyne_core::config::{self, Config};
use zenosyne_core::focus::{self as model, Control, Progress, Span};
use zenosyne_core::pomodoro::{Mode, Phase, Pomodoro};
use zenosyne_core::task_work::{DISTRACTION_MINUTES, Distraction, Session, WorkLog};
use zenosyne_core::timeblocking::{self as tb, TaskStatus};

use crate::day::{EditContext, TimeBlock};
use crate::editor::worker;
use crate::time_span::NowButton;

/// Pixels per minute of the timeline, within these heights.
const PER_MINUTE: f32 = 3.2;
const MIN_HEIGHT: f32 = 420.0;
const MAX_HEIGHT: f32 = 780.0;
/// Room above and below the timeline for the outermost labels.
const TOP: f32 = 8.0;
const BOTTOM: f32 = 6.0;
/// The closest two time labels can be.
const LABEL_SPACING: f32 = 16.0;

/// The distraction icon: a target with an arrow in it.
pub const TARGET_ICON: &str = r#"<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="11" cy="13" r="8.5"/><circle cx="11" cy="13" r="4.8"/><circle cx="11" cy="13" r="2" fill="var(--danger)" stroke="none"/><path d="M11 13 20 4M17.5 3v3.5H21M19.8.8v3.4h3.4"/></svg>"#;

/// What is open over the page.
#[derive(Clone, Debug, PartialEq)]
enum Menu {
	None,
	Pomodoro,
	End,
	/// A distraction, by its index in the work log.
	Distraction(usize),
	/// A work session, by its index in the work log.
	Session(usize),
	/// What distracted: answered first when there are habits to choose.
	Cause,
	/// How long, with the habit that caused it, if one did.
	Length(Option<String>),
}

/// The page for one block, over everything else.
#[component]
pub fn FocusSheet(
	block: TimeBlock,
	context: EditContext,
	config: Signal<Config>,
	on_close: EventHandler<()>,
	/// Opens a task or event in its editor.
	on_open: EventHandler<Event>,
	/// Something was written that the calendar should reload for.
	on_saved: EventHandler<()>,
	on_brain_dump: EventHandler<()>,
	/// Opens the block's planning, to add a task.
	on_plan: EventHandler<()>,
) -> Element {
	let mut now = use_signal(Utc::now);
	let mut menu = use_signal(|| Menu::None);
	let mut error = use_signal(|| None::<String>);
	let extending = use_signal(|| false);
	// Which tasks can still be worked on, for the clock's ticks.
	let statuses = use_hook(|| Rc::new(RefCell::new(Statuses::default())));
	*statuses.borrow_mut() = Statuses::of(&block);
	let ticking = statuses.clone();
	use_future(move || {
		let statuses = ticking.clone();
		async move {
			loop {
				tokio::time::sleep(std::time::Duration::from_secs(1)).await;
				let at = Utc::now();
				now.set(at);
				let statuses = statuses.borrow().clone();
				if let Err(message) = change(config, |log, timer| {
					// Work stops when its task is ticked off, here or elsewhere.
					let finished = log
						.active()
						.is_some_and(|session| statuses.finished.contains(&session.task_key));
					if finished {
						log.stop_all(at);
					}
					timer.follow_work(log, at, |key| !statuses.finished.contains(key)) || finished
				}) {
					error.set(Some(message));
				}
			}
		}
	});

	let at = now();
	let data = config.read();
	let log = &data.task_work;
	let timer = &data.pomodoro;
	let time_format = data.appearance.time_format;
	let event = &block.event;
	let block_key = tb::block_key(event);
	let tasks: Vec<&Event> = block.tasks.iter().map(|task| &task.event).collect();
	let lanes = tb::planner::lanes(event, &tasks);
	let planned_until = model::planned_until(event, &lanes);
	let span = Span::new(event, planned_until);
	let height =
		((span.until - span.start).num_minutes() as f32 * PER_MINUTE).clamp(MIN_HEIGHT, MAX_HEIGHT);
	let geo = Geo { span, height };
	let following = model::following(
		event,
		&context.events,
		&context.calendars,
		&context.settings,
	);
	let status = timer.status(log.active().is_some(), at);
	let current = model::current(&tasks, log, timer).map(|task| task.id.clone());
	let (_, lost_minutes) = log.distracted(&block_key);

	// --------------------------------------------------------- status bar
	let menu_now = menu.read().clone();
	let mode_class = match status.mode {
		Mode::Fresh => "fresh",
		Mode::Paused => "paused",
		Mode::Work => "work",
		Mode::Break => "break",
	};
	let spent = format!("width:{:.2}%", status.spent() * 100.0);
	let pomodoro_menu = (menu_now == Menu::Pomodoro).then(|| {
		let work_minutes = timer.work_minutes;
		let break_minutes = timer.break_minutes;
		let fresh = timer.fresh();
		rsx! {
			div { class: "focus-pop focus-pomodoro-menu", role: "dialog", aria_label: "Pomodoro",
				div { class: "focus-pop-eyebrow", "POMODORO" }
				for (label, minutes, work) in [("Work", work_minutes, true), ("Break", break_minutes, false)] {
					div { class: "focus-length", key: "{label}",
						span { class: "focus-length-label", "{label}" }
						button { class: "btn small focus-step", r#type: "button", aria_label: "Shorter {label}",
							onclick: move |_| report(error, change(config, |log, timer| { timer.advance(log, Utc::now(), |_| true); timer.change_minutes(work, -1); true })),
							"−"
						}
						span { class: "focus-length-value", "{minutes} min" }
						button { class: "btn small focus-step", r#type: "button", aria_label: "Longer {label}",
							onclick: move |_| report(error, change(config, |log, timer| { timer.advance(log, Utc::now(), |_| true); timer.change_minutes(work, 1); true })),
							"+"
						}
					}
				}
				if !fresh {
					button { class: "btn small focus-quiet", r#type: "button",
						onclick: move |_| {
							menu.set(Menu::None);
							report(error, change(config, |log, timer| {
								let at = Utc::now();
								timer.advance(log, at, |_| true);
								timer.reset();
								timer.follow_work(log, at, |_| true);
								true
							}));
						},
						"Restart work interval"
					}
				}
			}
		}
	});

	let status_bar = rsx! {
		div { class: "focus-bar",
			div { class: "focus-clock-wrap",
				div { class: "focus-clock {mode_class}",
					span { class: "focus-phase", "{status.label()}" }
					button {
						class: "focus-time",
						r#type: "button",
						aria_label: "Change the Pomodoro",
						aria_expanded: "{menu_now == Menu::Pomodoro}",
						onclick: move |_| menu.set(if menu() == Menu::Pomodoro { Menu::None } else { Menu::Pomodoro }),
						"{status.clock()}"
					}
					span { class: "focus-underline", style: "{spent}" }
				}
				{pomodoro_menu}
			}
			div { class: "focus-bar-buttons",
				if status.mode == Mode::Break {
					button { class: "focus-bar-button", r#type: "button",
						onclick: move |_| report(error, change(config, |log, timer| {
							let at = Utc::now();
							timer.advance(log, at, |_| true);
							timer.skip_break(log, at, |_| true);
							true
						})),
						"Skip break"
					}
				}
				button { class: "focus-bar-button", r#type: "button", aria_label: "Distracted",
					onclick: move |_| {
						let habits = crate::habits::read(zenosyne_core::task_db::path()).library;
						menu.set(if habits.distraction_habits().is_empty() { Menu::Length(None) } else { Menu::Cause });
					},
					span { class: "focus-icon", dangerous_inner_html: TARGET_ICON }
					span { "Distracted" }
					if lost_minutes > 0 {
						span { class: "focus-lost", "{lost_minutes}m" }
					}
				}
				button { class: "focus-bar-button", r#type: "button", onclick: move |_| on_brain_dump.call(()), "Brain dump" }
			}
		}
	};

	// ----------------------------------------------------------- timeline
	let mut items: Vec<Element> = Vec::new();
	// The lines and their times. The end's and now's are named first, so
	// the others make way for them.
	let end_y = geo.y(span.end);
	let started = at >= span.start.with_timezone(&Utc);
	let ended = at >= span.end.with_timezone(&Utc);
	let now_y = geo.y_utc(at).clamp(TOP, height - BOTTOM);
	let mut named = vec![end_y];
	if started {
		named.push(now_y);
	}
	for mark in span.marks() {
		let y = geo.y(mark.at);
		if (y - end_y).abs() < 0.5 {
			continue;
		}
		let label = (mark.major && named.iter().all(|named| (y - named).abs() >= LABEL_SPACING))
			.then(|| time_format::clock(mark.at, time_format));
		if label.is_some() {
			named.push(y);
		}
		let class = if mark.major {
			"focus-line"
		} else {
			"focus-line minor"
		};
		items.push(rsx! {
			div { key: "line-{y}", class, style: "--y:{y:.1}",
				if let Some(label) = label { span { "{label}" } }
			}
		});
	}
	if started {
		items.push(rsx! { div { class: "focus-spent", style: "--h:{now_y:.1}" } });
	}
	items.push(rsx! { div { class: "focus-past", style: "--y:{end_y:.1}" } });

	// What follows the block, under its end, so it is not forgotten.
	let ahead: Vec<&&Event> = following
		.iter()
		.filter(|next| next.start < span.until)
		.collect();
	for next in &ahead {
		let top = geo.y(next.start).max(end_y + 3.0);
		let bottom = geo.y(next.end).min(height - 1.0);
		if bottom - top < 10.0 {
			continue;
		}
		let opened = (**next).clone();
		let color = crate::css_color(next.display_color(&context.settings, &context.calendars));
		let when = time_format::clock(next.start, time_format);
		let title = next.title.clone();
		items.push(rsx! {
			button {
				key: "next-{next.id}",
				class: "focus-next",
				r#type: "button",
				style: "--y:{top:.1};--h:{bottom - top:.1};--next-color:{color}",
				onclick: move |_| on_open.call(opened.clone()),
				span { class: "focus-next-time", "{when}" }
				span { class: "focus-next-title", "{title}" }
			}
		});
	}
	if ahead.is_empty() && height - BOTTOM - end_y >= 18.0 {
		let note = match following.first() {
			Some(next) => format!(
				"Next: {} at {}",
				next.title,
				time_format::clock(next.start, time_format)
			),
			None => "Nothing after this block".to_owned(),
		};
		items.push(
			rsx! { div { class: "focus-next-note", style: "--y:{end_y + 4.0:.1}", "{note}" } },
		);
	}

	// The plan.
	let columns = lanes.len().max(1);
	for (column, stream) in lanes.iter().enumerate() {
		for item in &stream.items {
			let top = geo.y(event.start + Duration::minutes(item.start));
			let bottom = geo.y(event.start + Duration::minutes(item.end));
			let card_height = (bottom - top - 3.0).max(4.0);
			items.push(plan_card(PlanCard {
				task: item.task.clone(),
				block: event.clone(),
				top,
				height: card_height,
				column,
				columns,
				current: current.as_deref() == Some(item.task.id.as_str()),
				progress: Progress::of(item.task, log, at),
				control: model::control(&tb::task_key(item.task), log, timer),
				config,
				error,
				on_open,
				on_saved,
			}));
		}
	}
	if planned_until < event.end {
		let from = planned_until.max(event.start);
		let top = geo.y(from);
		let free_height = geo.y(event.end) - top - 3.0;
		if free_height >= 12.0 {
			let free = model::minutes((event.end - from).num_minutes().max(0) as u64);
			items.push(rsx! {
				div { class: "focus-free", style: "--y:{top:.1};--h:{free_height:.1}",
					span { "{free} unplanned" }
					if free_height >= 30.0 {
						button { class: "focus-add", r#type: "button",
							onclick: move |_| on_plan.call(()),
							"Add task"
						}
					}
				}
			});
		}
	}

	// What actually happened.
	if at < span.until.with_timezone(&Utc)
		&& let Some(forecast) = status.forecast(timer, at)
	{
		let range = |(from, to): (DateTime<Utc>, DateTime<Utc>)| {
			let top = geo.y_utc(from).clamp(0.0, height);
			(top, geo.y_utc(to).clamp(0.0, height) - top)
		};
		if let Some(work) = forecast.work {
			let (top, size) = range(work);
			let pause = time_format::clock(work.1.with_timezone(&Local), time_format);
			items.push(rsx! {
				div { class: "focus-forecast", style: "--y:{top:.1};--h:{size:.1}",
					span { class: "focus-wide-only", "Break at {pause}" }
				}
			});
		}
		let (top, size) = range(forecast.rest);
		items.push(rsx! {
			div { class: "focus-forecast rest", style: "--y:{top:.1};--h:{size:.1}",
				span { class: "focus-wide-only", "Break" }
			}
		});
	}
	for worked in model::worked(log, event, &span, at) {
		let top = geo.y_utc(worked.start.max(span.start.with_timezone(&Utc)));
		let size = (geo.y_utc(worked.end.min(span.until.with_timezone(&Utc))) - top).max(4.0);
		let minutes = worked.minutes();
		let index = worked.index;
		let class = if worked.running {
			"focus-session running"
		} else {
			"focus-session"
		};
		let title = worked.title.clone();
		items.push(rsx! {
			button {
				key: "session-{index}",
				class,
				r#type: "button",
				style: "--y:{top:.1};--h:{size:.1}",
				aria_label: "{title}, {minutes} minutes",
				onclick: move |_| menu.set(Menu::Session(index)),
				if size > 13.0 {
					span { "{minutes}m" }
					span { class: "focus-wide-only", "\u{a0}· {title}" }
				}
			}
		});
	}
	for lost in model::lost(log, event) {
		let top = geo.y_utc(lost.start).max(0.0);
		let size = (geo.y_utc(lost.end).min(height) - top).max(4.0);
		if top > height {
			continue;
		}
		let index = lost.index;
		let minutes = lost.minutes;
		items.push(rsx! {
			button {
				key: "lost-{index}",
				class: "focus-lost-mark",
				r#type: "button",
				style: "--y:{top:.1};--h:{size:.1}",
				aria_label: "Distracted {minutes} minutes",
				onclick: move |_| menu.set(Menu::Distraction(index)),
			}
		});
	}
	if started {
		let label = time_format::clock(at.with_timezone(&Local), time_format);
		items
			.push(rsx! { div { class: "focus-now", style: "--y:{now_y:.1}", span { "{label}" } } });
	}

	// The end, marked so it cannot be missed. It opens the ways to extend.
	let end_label = format!(
		"{} {}",
		if ended { "Ended" } else { "Ends" },
		time_format::clock(span.end, time_format)
	);
	let end_time = time_format::clock(span.end, time_format);
	items.push(rsx! {
		div { class: "focus-end", style: "--y:{end_y:.1}",
			span { class: "focus-end-time", "{end_time}" }
			button {
				class: "focus-end-marker",
				r#type: "button",
				aria_expanded: "{menu_now == Menu::End}",
				onclick: move |_| menu.set(if menu() == Menu::End { Menu::None } else { Menu::End }),
				"{end_label}"
			}
		}
	});

	// ------------------------------------------------------------ menus
	let pomodoro_open = menu_now == Menu::Pomodoro;
	let sheet = match menu_now {
		Menu::End => Some(end_menu(EndMenu {
			block: event.clone(),
			following: following.iter().map(|next| (*next).clone()).collect(),
			time_format,
			busy: extending(),
			context: context.clone(),
			menu,
			error,
			extending,
			on_saved,
		})),
		Menu::Distraction(index) => log.distractions.get(index).map(|lost| {
			let at = time_format::clock(lost.recorded_at.with_timezone(&Local), time_format);
			let minutes = lost.minutes;
			let key = block_key.clone();
			rsx! {
				Popup { title: "Distracted {minutes}m", menu,
					p { class: "focus-pop-note", "Recorded at {at}" }
					button { class: "btn small", r#type: "button",
						onclick: move |_| {
							menu.set(Menu::None);
							let key = key.clone();
							report(error, change(config, move |log, _| {
								let ours = log.distractions.get(index).is_some_and(|d| d.block_key == key);
								if ours {
									log.distractions.remove(index);
								}
								ours
							}));
						},
						"Remove"
					}
				}
			}
		}),
		Menu::Session(index) => log.sessions.get(index).map(|session| {
			rsx! { SessionEditor { key: "{index}", index, session: session.clone(), time_format, config, menu } }
		}),
		Menu::Cause => {
			let habits: Vec<(String, String)> = crate::habits::read(zenosyne_core::task_db::path())
				.library
				.distraction_habits()
				.into_iter()
				.map(|habit| (habit.id.clone(), habit.name.clone()))
				.collect();
			Some(rsx! {
				Popup { title: "What distracted you?", menu,
					div { class: "focus-choices",
						for (id, name) in habits {
							button { key: "{id}", class: "btn", r#type: "button",
								onclick: move |_| menu.set(Menu::Length(Some(id.clone()))),
								"{name}"
							}
						}
						button { class: "btn focus-quiet", r#type: "button", onclick: move |_| menu.set(Menu::Length(None)), "Something else" }
					}
				}
			})
		}
		Menu::Length(cause) => {
			let key = block_key.clone();
			Some(rsx! {
				Popup { title: "How long were you distracted?", menu,
					div { class: "focus-choices row",
						for minutes in DISTRACTION_MINUTES {
							button {
								key: "{minutes}",
								class: "btn primary",
								r#type: "button",
								onclick: {
									let key = key.clone();
									let cause = cause.clone();
									move |_| {
										menu.set(Menu::None);
										let key = key.clone();
										report(error, change(config, move |log, _| {
											log.distractions.push(Distraction::new(key, minutes, Utc::now()));
											true
										}));
										if let Some(habit) = &cause
											&& let Err(message) = crate::habits::happened_now(habit, time_format)
										{
											error.set(Some(message));
										}
									}
								},
								"+{minutes}m"
							}
						}
					}
				}
			})
		}
		Menu::None | Menu::Pomodoro => None,
	};

	let title = event.title.clone();
	rsx! {
		div {
			class: "modal-backdrop focus-backdrop",
			onpointerdown: move |event| event.stop_propagation(),
			Back { undo: on_close }
			div { class: "focus-page", role: "dialog", aria_label: "Focus: {title}",
				header { class: "focus-head",
					h2 { class: "focus-title", "{title}" }
					button { class: "modal-close", r#type: "button", title: "Close", onclick: move |_| on_close.call(()), "×" }
				}
				{status_bar}
				if let Some(message) = error() {
					p { class: "editor-error", role: "alert", onclick: move |_| error.set(None), "{message}" }
				}
				div { class: "focus-scroll",
					div { class: "focus-columns",
						span { class: "focus-columns-plan", "Plan" }
						span { class: "focus-columns-actual", "Actual" }
					}
					div { class: "focus-area", style: "--est:{height:.0};height:max({height:.0}px, calc(100dvh - 230px))",
						div { class: "focus-lane" }
						{items.into_iter()}
					}
				}
				if pomodoro_open {
					Back { undo: move |()| menu.set(Menu::None) }
					div { class: "focus-dismiss", onclick: move |_| menu.set(Menu::None) }
				}
				{sheet}
			}
		}
	}
}

/// Which of the block's tasks are finished, by work log key.
#[derive(Clone, Debug, Default)]
struct Statuses {
	finished: HashSet<String>,
}

impl Statuses {
	fn of(block: &TimeBlock) -> Self {
		Self {
			finished: block
				.tasks
				.iter()
				.filter(|task| tb::task_status(&task.event) != TaskStatus::Active)
				.map(|task| tb::task_key(&task.event))
				.collect(),
		}
	}
}

/// Where things go on the timeline.
#[derive(Clone, Copy)]
struct Geo {
	span: Span,
	height: f32,
}

impl Geo {
	fn y(&self, at: DateTime<Local>) -> f32 {
		TOP + self.span.at(at) * (self.height - TOP - BOTTOM)
	}
	fn y_utc(&self, at: DateTime<Utc>) -> f32 {
		self.y(at.with_timezone(&Local))
	}
}

/// Changes the work log and the Pomodoro, and saves whichever changed.
/// `edit` says whether it changed anything.
fn change(
	mut config: Signal<Config>,
	edit: impl FnOnce(&mut WorkLog, &mut Pomodoro) -> bool,
) -> Result<(), String> {
	let (mut log, mut timer) = {
		let config = config.peek();
		(config.task_work.clone(), config.pomodoro.clone())
	};
	if !edit(&mut log, &mut timer) {
		return Ok(());
	}
	let (log_changed, timer_changed) = {
		let config = config.peek();
		(config.task_work != log, config.pomodoro != timer)
	};
	if log_changed {
		config::save_task_work(&log)
			.map_err(|error| format!("Could not save the work log: {error}"))?;
	}
	if timer_changed {
		config::save_pomodoro(&timer)
			.map_err(|error| format!("Could not save the Pomodoro: {error}"))?;
	}
	if log_changed || timer_changed {
		let mut config = config.write();
		config.task_work = log;
		config.pomodoro = timer;
	}
	Ok(())
}

fn report(mut error: Signal<Option<String>>, result: Result<(), String>) {
	if let Err(message) = result {
		error.set(Some(message));
	}
}

/// Starts work on `task` in `block`. A task that has no Zenosyne ID yet is
/// given one first, since work is recorded against it. On a break, the task
/// is only chosen as the one to go back to.
fn start(config: Signal<Config>, task: &Event, block: &Event) -> Result<bool, String> {
	let mut task = task.clone();
	let imported = task.details.task_data.is_none();
	if imported {
		let data = zenosyne_core::task_db::open()?.import(&task)?;
		task.details.task_data = Some(data);
	}
	let key = tb::task_key(&task);
	let block_key = tb::block_key(block);
	change(config, |log, timer| {
		let at = Utc::now();
		timer.advance(log, at, |_| true);
		if timer.running() && timer.phase == Phase::Break {
			timer.target = Some(Session {
				id: String::new(),
				task_key: key,
				task_title: task.title.clone(),
				block_key: Some(block_key),
				started_at: at,
				stopped_at: Some(at),
			});
			return true;
		}
		log.start(key, task.title.clone(), Some(block_key), at);
		timer.target = log.active().cloned();
		timer.follow_work(log, at, |_| true);
		true
	})?;
	Ok(imported)
}

fn stop(config: Signal<Config>, task: &Event) -> Result<(), String> {
	let key = tb::task_key(task);
	change(config, |log, timer| {
		let at = Utc::now();
		timer.advance(log, at, |_| true);
		log.stop(&key, at);
		if timer
			.target
			.as_ref()
			.is_some_and(|target| target.task_key == key)
		{
			timer.target = None;
		}
		timer.follow_work(log, at, |_| true);
		true
	})
}

#[derive(Clone)]
struct PlanCard {
	task: Event,
	block: Event,
	top: f32,
	height: f32,
	column: usize,
	columns: usize,
	current: bool,
	progress: Progress,
	control: Control,
	config: Signal<Config>,
	error: Signal<Option<String>>,
	on_open: EventHandler<Event>,
	on_saved: EventHandler<()>,
}

/// One task of the plan: tick it off, open it, start or stop work on it.
/// It fills from the top as its estimate is used up, and turns amber once
/// it has taken longer than planned.
fn plan_card(card: PlanCard) -> Element {
	let PlanCard {
		task,
		block,
		top,
		height,
		column,
		columns,
		current,
		progress,
		control,
		config,
		error,
		on_open,
		on_saved,
	} = card;
	let status = tb::task_status(&task);
	let open = status == TaskStatus::Active;
	let over = open && progress.over();
	let size = if height < 24.0 {
		"xs"
	} else if height < 46.0 {
		"sm"
	} else {
		"md"
	};
	let state = match status {
		TaskStatus::Completed => "done",
		TaskStatus::Ignored => "ignored",
		TaskStatus::Active if over => "over",
		TaskStatus::Active if current => "current",
		TaskStatus::Active => "",
	};
	let fill = if open { progress.fill() * 100.0 } else { 0.0 };
	let width = 1.0 / columns as f32;
	let left = width * column as f32;
	let style = format!("--y:{top:.1};--h:{height:.1};--col-left:{left:.4};--col-width:{width:.4}");
	let opened = task.clone();
	let title = task.title.clone();
	let meta = progress.label();
	let busy = task.details.sending;
	let acted = task.clone();
	rsx! {
		div { key: "task-{task.id}", class: "focus-card {size} {state}", style: "{style}", "data-sending": busy, "data-unsynced": task.details.unsynced,
			i { class: "focus-fill", style: "height:{fill:.1}%" }
			div { class: "focus-card-line",
				if size != "xs" {
					{crate::completion_control(&task)}
				}
				div { class: "focus-card-words",
					if height >= 15.0 {
						button { class: "focus-card-title", r#type: "button", onclick: move |_| on_open.call(opened.clone()), "{title}" {crate::unconfirmed_note(&task)} }
					}
					if size == "md" {
						div { class: "focus-card-meta", "{meta}" }
					}
				}
				if open && size != "xs" {
					button {
						class: match control {
							Control::Stop => "focus-act stop",
							_ if current => "focus-act primary",
							_ => "focus-act",
						},
						r#type: "button",
						disabled: busy && control != Control::Stop,
						onclick: move |_| {
							let result = match control {
								Control::Stop => stop(config, &acted).map(|()| false),
								Control::Start | Control::Next => {
									crate::motion::cue(zenosyne_core::motion::Cue::Start);
									start(config, &acted, &block)
								}
							};
							match result {
								Ok(true) => on_saved.call(()),
								Ok(false) => {}
								Err(message) => report(error, Err(message)),
							}
						},
						"{control.label()}"
					}
				}
			}
		}
	}
}

/// A small card over the page, with a title and Close.
#[component]
fn Popup(title: String, menu: Signal<Menu>, children: Element) -> Element {
	let mut menu = menu;
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| menu.set(Menu::None),
			Back { undo: move |()| menu.set(Menu::None) }
			div {
				class: "modal focus-sheet",
				role: "dialog",
				aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", "{title}" }
					button { class: "modal-close", r#type: "button", title: "Close", onclick: move |_| menu.set(Menu::None), "×" }
				}
				div { class: "modal-body", {children} }
			}
		}
	}
}

#[derive(Clone)]
struct EndMenu {
	block: Event,
	following: Vec<Event>,
	time_format: TimeFormat,
	busy: bool,
	context: EditContext,
	menu: Signal<Menu>,
	error: Signal<Option<String>>,
	extending: Signal<bool>,
	on_saved: EventHandler<()>,
}

/// Where the block ends, and how much longer it can be made. A choice that
/// would run into what follows is shown but cannot be taken.
fn end_menu(props: EndMenu) -> Element {
	let EndMenu {
		block,
		following,
		time_format,
		busy,
		context,
		mut menu,
		mut error,
		mut extending,
		on_saved,
	} = props;
	let after: Vec<&Event> = following.iter().collect();
	let options: Vec<(model::Extension, String)> = model::extensions(&block, &after)
		.into_iter()
		.map(|option| {
			let label = if option.until_next {
				format!("Until {}", time_format::clock(option.end, time_format))
			} else {
				format!("+{}", model::minutes(option.minutes as u64))
			};
			(option, label)
		})
		.collect();
	let note = match after.first() {
		Some(next) if !model::can_extend(&block, &after) => format!(
			"{} starts at {}, so there is no room to extend.",
			next.title,
			time_format::clock(next.start, time_format)
		),
		Some(next) => format!(
			"Next: {} at {}",
			next.title,
			time_format::clock(next.start, time_format)
		),
		None => "Nothing comes after it.".to_owned(),
	};
	let title = format!(
		"Block ends at {}",
		time_format::clock(block.end, time_format)
	);
	rsx! {
		Popup { title, menu,
			p { class: "focus-pop-note", "Extend by" }
			div { class: "focus-choices row",
				for (option, label) in options {
					button {
						key: "{option.minutes}",
						class: "btn",
						r#type: "button",
						disabled: !option.fits || busy || block.details.sending,
						onclick: {
							let block = block.clone();
							let context = context.clone();
							move |_| {
								if extending() {
									return;
								}
								extending.set(true);
								let block = block.clone();
								let context = context.clone();
								spawn(async move {
									let result = worker(move || {
										let mut draft = calendar::EditDraft::from_event(&block);
										draft.end = option.end;
										crate::day::save_event(&block, &draft, calendar::SaveScope::Current, &context)
									})
									.await;
									extending.set(false);
									match result {
										Ok(()) => {
											menu.set(Menu::None);
											on_saved.call(());
										}
										Err(message) => error.set(Some(message)),
									}
								});
							}
						},
						"{label}"
					}
				}
			}
			p { class: "focus-pop-note", "{note}" }
		}
	}
}

/// Change when a work session started and ended. A blank end keeps it
/// running.
#[component]
fn SessionEditor(
	index: usize,
	session: Session,
	time_format: TimeFormat,
	config: Signal<Config>,
	menu: Signal<Menu>,
) -> Element {
	let mut menu = menu;
	let start = session.started_at.with_timezone(&Local);
	let mut start_text = use_signal(|| start.format("%H:%M").to_string());
	let mut end_text = use_signal(|| {
		session
			.stopped_at
			.map(|end| end.with_timezone(&Local).format("%H:%M").to_string())
			.unwrap_or_default()
	});
	let mut problem = use_signal(|| None::<String>);
	let day = start.date_naive();
	let title = session.task_title.clone();
	rsx! {
		Popup { title: "Work session", menu,
			p { class: "focus-pop-note", "{title}" }
			div { class: "focus-session-times",
				div { class: "focus-session-start",
					label { "Start"
						input { class: "client-input", r#type: "time", value: "{start_text}", oninput: move |event| start_text.set(event.value()) }
					}
					NowButton { disabled: false, on_change: move |value| start_text.set(value) }
				}
				label { "End"
					input { class: "client-input", r#type: "time", value: "{end_text}", oninput: move |event| end_text.set(event.value()) }
				}
			}
			if let Some(message) = problem() {
				p { class: "editor-error", role: "alert", "{message}" }
			}
			div { class: "focus-choices row",
				button { class: "btn primary", r#type: "button",
					onclick: move |_| {
						match session_times(day, &start_text(), &end_text()) {
							Ok((start, end)) => {
								let result = change(config, |log, _| {
									let Some(session) = log.sessions.get_mut(index) else { return false };
									session.started_at = start;
									session.stopped_at = end;
									true
								});
								match result {
									Ok(()) => menu.set(Menu::None),
									Err(message) => problem.set(Some(message)),
								}
							}
							Err(message) => problem.set(Some(message)),
						}
					},
					"Save"
				}
				button { class: "btn danger", r#type: "button",
					onclick: move |_| {
						let result = change(config, |log, _| {
							if index < log.sessions.len() {
								log.sessions.remove(index);
								true
							} else {
								false
							}
						});
						match result {
							Ok(()) => menu.set(Menu::None),
							Err(message) => problem.set(Some(message)),
						}
					},
					"Delete"
				}
			}
		}
	}
}

/// A session's start and end from the times typed for it on `day`. An end
/// at or before the start is the next day's.
fn session_times(
	day: chrono::NaiveDate,
	start: &str,
	end: &str,
) -> Result<(DateTime<Utc>, Option<DateTime<Utc>>), String> {
	let at = |day: chrono::NaiveDate, (hour, minute): (u32, u32)| {
		day.and_hms_opt(hour, minute, 0)
			.and_then(|naive| Local.from_local_datetime(&naive).earliest())
			.ok_or_else(|| "That time does not exist in your time zone".to_owned())
	};
	let start_clock =
		calendar::parse_clock(start.trim()).ok_or_else(|| "Enter a start time".to_owned())?;
	let started = at(day, start_clock)?;
	if end.trim().is_empty() {
		return Ok((started.with_timezone(&Utc), None));
	}
	let end_clock =
		calendar::parse_clock(end.trim()).ok_or_else(|| "Enter an end time".to_owned())?;
	let end_day = if end_clock <= start_clock {
		day.succ_opt()
			.ok_or_else(|| "That end is out of range".to_owned())?
	} else {
		day
	};
	let ended = at(end_day, end_clock)?;
	Ok((started.with_timezone(&Utc), Some(ended.with_timezone(&Utc))))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::day::AssignedTask;

	use zenosyne_core::task_db::TaskData;

	fn event(id: &str, calendar: &str, title: &str, start: DateTime<Local>, minutes: i64) -> Event {
		Event::new(
			id,
			calendar,
			title,
			start,
			start + Duration::minutes(minutes),
		)
	}

	fn fixture() -> (TimeBlock, EditContext, Config) {
		let now = Local::now();
		let block = event(
			"block",
			"blocks",
			"Deep work: proposal",
			now - Duration::minutes(50),
			120,
		);
		let key = tb::block_key(&block);
		let mut config = Config::default();
		config.calendar.app_calendar = Some("blocks".into());
		let tasks: Vec<AssignedTask> = [
			("Outline the proposal", 25, true),
			("Write the budget section", 45, false),
			("Review the draft", 20, false),
		]
		.into_iter()
		.enumerate()
		.map(|(index, (title, minutes, done))| {
			let mut task = event(
				&format!("task:{index}"),
				"tasks:work",
				title,
				block.start,
				1440,
			);
			task.all_day = true;
			task.completed = done;
			task.details.task_data = Some(TaskData {
				id: index as i64 + 1,
				metadata: tb::Metadata {
					block: Some(key.clone()),
					minutes,
					order: index as i64 + 1,
					..Default::default()
				},
			});
			AssignedTask {
				status: tb::task_status(&task),
				event: task,
				minutes,
				list_name: "Work".into(),
			}
		})
		.collect();
		let utc = Utc::now();
		let log = &mut config.task_work;
		log.start(
			tb::task_key(&tasks[0].event),
			"Outline the proposal".into(),
			Some(key.clone()),
			utc - Duration::minutes(48),
		);
		log.stop(&tb::task_key(&tasks[0].event), utc - Duration::minutes(20));
		log.start(
			tb::task_key(&tasks[1].event),
			"Write the budget section".into(),
			Some(key.clone()),
			utc - Duration::minutes(17),
		);
		log.distractions
			.push(Distraction::new(key, 5, utc - Duration::minutes(25)));
		config.pomodoro.running_since = Some(utc - Duration::minutes(10));
		config.pomodoro.remaining = 15 * 60;
		let gym = event(
			"gym",
			"primary",
			"Gym",
			block.end + Duration::minutes(20),
			60,
		);
		let context = EditContext {
			settings: config.calendar.clone(),
			projects: Default::default(),
			places: Default::default(),
			calendars: Vec::new(),
			events: vec![block.clone(), gym],
			time_format: TimeFormat::TwelveHour,
		};
		let block = TimeBlock {
			event: block,
			tasks,
			capacity_minutes: 120,
			planned_minutes: 90,
		};
		(block, context, config)
	}

	#[allow(non_snake_case)]
	fn Harness() -> Element {
		let (block, context, config) = fixture();
		let config = use_signal(|| config);
		rsx! {
			FocusSheet {
				block,
				context,
				config,
				on_close: |_| {},
				on_open: |_| {},
				on_saved: |_| {},
				on_brain_dump: |_| {},
				on_plan: |_| {},
			}
		}
	}

	fn render() -> String {
		let mut dom = VirtualDom::new(Harness);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn the_page_shows_the_plan_the_work_and_what_follows_the_block() {
		let html = render();
		for expected in [
			"Deep work: proposal",
			"Distracted",
			"5m",
			"Brain dump",
			"Plan",
			"Actual",
			"Write the budget section",
			"17m of 45m",
			"Stop",
			"Gym",
			"30m unplanned",
			"focus-end-marker",
			"Ends ",
			"focus-lost-mark",
			"focus-session running",
		] {
			assert!(html.contains(expected), "missing {expected}");
		}
		if let Ok(path) = std::env::var("ZENOSYNE_FOCUS_PREVIEW") {
			std::fs::write(
				path,
				format!(
					"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body>{html}</body>",
					crate::style::preview_css()
				),
			)
			.unwrap();
		}
	}

	#[test]
	fn a_session_ending_before_it_starts_ends_the_next_day() {
		let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
		let (start, end) = session_times(day, "23:30", "00:15").unwrap();
		assert_eq!((end.unwrap() - start).num_minutes(), 45);
		let (_, open) = session_times(day, "09:00", "").unwrap();
		assert!(open.is_none());
		assert!(session_times(day, "nine", "").is_err());
	}

	#[test]
	fn the_target_icon_is_a_target_with_an_arrow() {
		assert_eq!(TARGET_ICON.matches("<circle").count(), 3);
		assert!(TARGET_ICON.contains("var(--danger)"));
	}
}

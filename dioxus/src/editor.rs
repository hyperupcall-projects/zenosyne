//! The sheets that edit what the day shows: tasks, events, habits, time blocks
//! and sleep.
//!
//! These offer the same fields as the iced details pane, and write through the
//! same shared functions. A task saves each field as it changes. An event stages
//! its fields until Save, apart from its location and a habit's completion.
//!
//! A sheet stays open while a write is running, so the result always has
//! somewhere to land. Closing during one waits for it to finish.

mod block_tasks;
mod conversion;
mod event;
mod fields;
mod meeting_fields;
mod parts;
mod sleep;
mod task;

pub(crate) use block_tasks::*;
use conversion::*;
use event::*;
pub(crate) use fields::*;
pub(crate) use meeting_fields::*;
pub(crate) use parts::*;
use sleep::*;
use task::*;

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::calendar::all_day::Mode;
use zenosyne_core::calendar::conversion::{Conversion, Kind as ConversionKind};
use zenosyne_core::calendar::event_options::{
	Action as OptionAction, Availability, EventOptions, Method, Unit, Visibility,
};
use zenosyne_core::calendar::meeting;
use zenosyne_core::calendar::{self, EditDraft, Event, SaveScope};
use zenosyne_core::config::{CalendarSettings, Config, ProjectsSettings};
use zenosyne_core::habits::Habit;
use zenosyne_core::places::{self, Found, Place, PlaceSettings};
use zenosyne_core::recurrence;
use zenosyne_core::task_edit::{self, Change};
use zenosyne_core::timeblocking as tb;

use crate::calendar_gestures::scope_choices;
use crate::choice_sheet::ChoiceSheet;
use crate::css_color;
use crate::day::{self, AssignedTask, EditContext, TaskFields, TimeBlock};
use crate::recurrence::RepeatEditor;
use crate::time_span::{
	self, AllDay, DateChip, DurationSlider, Length, NowButton, TimeChip, TimeSpan,
};
use zenosyne_core::calendar::colors::on_color;

/// Runs a blocking write off the UI thread.
pub(crate) async fn worker<T: Send + 'static>(
	work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
	tokio::task::spawn_blocking(work)
		.await
		.map_err(|error| format!("The save worker stopped: {error}"))
		.and_then(|result| result)
}

/// Set by a menu's Edit just before it opens the sheet, so the sheet starts
/// in the editor rather than the read-only summary. Taken when it mounts.
static OPEN_IN_EDITOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes the next sheet to open start in its editor.
pub(crate) fn open_next_in_editor() {
	OPEN_IN_EDITOR.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Ticks a task or habit off, or back on, and returns it as written. Blocks.
pub(crate) fn toggle_completion(event: &Event) -> Result<Event, String> {
	let mut updated = event.clone();
	updated.completed = !updated.completed;
	updated.details.habit_completed_at = updated.completed.then(zenosyne_core::clock::now);
	if updated.is_task() {
		calendar::set_linked_task_status(
			&updated,
			if updated.completed {
				tb::TaskStatus::Completed
			} else {
				tb::TaskStatus::Active
			},
		)
	} else {
		calendar::set_habit_completed(&updated)?;
		Ok(updated)
	}
}

/// The sheet for whatever kind of item `event` is. An item opens read-only,
/// apart from sleep and a habit being added, and its Edit button brings up
/// the editor.
#[component]
pub fn Editor(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	let mut editing =
		use_signal(|| OPEN_IN_EDITOR.swap(false, std::sync::atomic::Ordering::Relaxed));
	// The item as the summary last wrote it, such as just ticked off.
	let mut edited = use_signal(|| None::<Event>);
	let Some(event) = opened(event, &context) else {
		return rsx! {};
	};
	if editing() || event.details.sleep.is_some() || event.id == crate::habits::NEW_HABIT_ID {
		let event = edited().unwrap_or(event);
		rsx! { EditSheet { event, context, on_close, on_saved, on_config } }
	} else {
		rsx! {
			crate::summary::SummarySheet {
				event, context, on_close, on_saved,
				on_edit: move |current| {
					edited.set(Some(current));
					editing.set(true);
				},
			}
		}
	}
}

/// What opens for `event`: a deadline marker opens its task, and a habit's
/// event is named after the habit.
fn opened(event: Event, context: &EditContext) -> Option<Event> {
	let mut event = if calendar::deadline::is_marker(&event) {
		context
			.events
			.iter()
			.find(|original| original.id == calendar::deadline::source_id(&event.id))?
			.clone()
	} else {
		event
	};
	crate::habits::name_events(std::slice::from_mut(&mut event));
	Some(event)
}

/// The editor for whatever kind of item `event` is.
#[component]
fn EditSheet(
	event: Event,
	context: EditContext,
	on_close: EventHandler<()>,
	on_saved: EventHandler<()>,
	on_config: EventHandler<Config>,
) -> Element {
	if event.details.sleep.is_some() {
		rsx! { SleepEditor { event, context, on_close, on_saved, on_config } }
	} else if event.is_task()
		&& event.details.all_day_pair.is_none()
		&& !(event.is_calendar_task() && event.is_habit())
	{
		rsx! { TaskEditor { event, context, on_close, on_saved, on_config } }
	} else {
		rsx! { EventEditor { event, context, on_close, on_saved, on_config } }
	}
}

/// The frame every editor shares. Tapping outside does nothing: a stray tap
/// must not throw away what has been typed.
#[component]
pub(crate) fn Sheet(
	title: String,
	source: day::Source,
	on_close: EventHandler<()>,
	title_control: Option<Element>,
	#[props(default)] external_link: Option<String>,
	color_chip: Option<Element>,
	footer: Option<Element>,
	/// Whether closing it loses something that Back should ask about.
	#[props(default)]
	unsaved: bool,
	children: Element,
) -> Element {
	rsx! {
		div { class: "modal-backdrop editor-backdrop",
			Back { undo: on_close, unsaved }
			div { class: "modal editor", role: "dialog", aria_label: "{title}",
				div { class: "modal-head",
					div { class: "modal-titles",
						div { class: "modal-title-row",
							h2 { class: "modal-title",
								if let Some(control) = title_control {
									{control}
								} else {
									"{title}"
								}
							}
							if let Some(url) = external_link {
								button {
									class: "editor-external-btn",
									r#type: "button",
									title: "Open in Google Calendar",
									aria_label: "Open in Google Calendar",
									onclick: move |_| {
										let url = url.clone();
										spawn(async move {
											let _ = worker(move || calendar::oauth::open_in_browser(&url)).await;
										});
									},
									{open_external_icon()}
								}
							}
							if let Some(chip) = color_chip {
								{chip}
							} else {
								span {
									class: "kind-chip",
									style: "background: {css_color(source.color)}; color: {css_color(on_color(source.color))};",
									"{source.name}"
								}
							}
						}
					}
					button {
						class: "modal-close",
						title: "Close",
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body editor-body", {children} }
				if let Some(footer) = footer {
					div { class: "editor-footer", {footer} }
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, Local, TimeZone};
	use zenosyne_core::calendar::{Calendar, colors, sleep};
	use zenosyne_core::config::CalendarSettings;
	use zenosyne_core::task_db::TaskData;
	use zenosyne_core::timeblocking::Metadata;

	fn at(hour: u32) -> chrono::DateTime<Local> {
		Local.with_ymd_and_hms(2026, 10, 26, hour, 0, 0).unwrap()
	}

	/// Pins the clock to the year `at` falls in, well clear of its day, so
	/// dates are written without their year whenever the tests run.
	fn same_year() -> zenosyne_core::clock::Frozen {
		zenosyne_core::clock::freeze(
			(at(12) - chrono::Duration::days(60)).with_timezone(&chrono::Utc),
		)
	}

	fn event(id: &str, calendar_id: &str, title: &str) -> Event {
		Event::new(
			id.to_owned(),
			calendar_id.to_owned(),
			title.to_owned(),
			at(9),
			at(10),
		)
	}

	fn task() -> Event {
		let mut task = event("task:a", "tasks:work", "Write report");
		task.all_day = true;
		task.end = task.start + Duration::days(1);
		task.details.task_data = Some(TaskData {
			id: 1,
			metadata: Metadata {
				minutes: 45,
				projects: vec![1],
				labels: vec!["deep work".into()],
				priority: Some(tb::Priority::P2),
				..Metadata::default()
			},
		});
		task
	}

	fn context() -> EditContext {
		EditContext {
			settings: CalendarSettings {
				app_calendar: Some("blocks".into()),
				..CalendarSettings::default()
			},
			projects: ProjectsSettings::default(),
			places: PlaceSettings::default(),
			calendars: vec![Calendar {
				id: "work".into(),
				name: "Work".into(),
				color: colors::DEFAULT_EVENT,
				primary: false,
				selected_by_google: true,
				description: String::new(),
				owned: false,
			}],
			events: vec![task()],
			time_format: calendar::time_format::TimeFormat::TwelveHour,
		}
	}

	#[derive(Props, Clone, PartialEq)]
	struct HarnessProps {
		event: Event,
	}

	/// The editor behind the read-only summary's Edit button.
	#[allow(non_snake_case)]
	fn Harness(props: HarnessProps) -> Element {
		let context = context();
		let Some(event) = opened(props.event, &context) else {
			return rsx! {};
		};
		rsx! {
			EditSheet {
				event,
				context,
				on_close: |_| {},
				on_saved: |_| {},
				on_config: |_| {},
			}
		}
	}

	/// The sheet as it opens.
	#[allow(non_snake_case)]
	fn OpeningHarness(props: HarnessProps) -> Element {
		rsx! {
			Editor {
				event: props.event,
				context: context(),
				on_close: |_| {},
				on_saved: |_| {},
				on_config: |_| {},
			}
		}
	}

	fn render_opening(event: Event) -> String {
		let mut dom = VirtualDom::new_with_props(OpeningHarness, HarnessProps { event });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn a_description_keeps_the_same_input_when_see_more_appears_and_disappears() {
		use dioxus::core::{Event as DomEvent, Mutation};
		use dioxus::html::{
			PlatformEventData, SerializedFormData, SerializedHtmlEventConverter,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};

		fn description() -> Element {
			let mut value = use_signal(|| "One line".to_owned());
			rsx! {
				DescriptionField {
					value: value(),
					busy: false,
					on_input: move |text| value.set(text),
					on_commit: |_| {},
				}
			}
		}

		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new(description);
		let input = dom
			.rebuild_to_vec()
			.edits
			.into_iter()
			.find_map(|edit| match edit {
				Mutation::NewEventListener { name, id } if name == "input" => Some(id),
				_ => None,
			})
			.unwrap();
		for (value, rows, see_more) in [("1\n2\n3\n4\n5\n6\n7", 6, true), ("Short again", 2, false)]
		{
			let data = SerializedFormData::new(value.to_owned(), Vec::new());
			let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
			dom.runtime()
				.handle_event("input", DomEvent::new(data, true), input);
			let edits = dom.render_immediate_to_vec();
			assert!(!edits.edits.iter().any(|edit| matches!(
				edit,
				Mutation::NewEventListener { name, .. } if name == "input"
			)));
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(&format!("rows=\"{rows}\"")), "{html}");
			assert!(html.contains(value), "{html}");
			assert_eq!(html.contains(">See more<"), see_more, "{html}");
		}
	}

	#[test]
	fn a_calendar_is_picked_from_a_list_with_their_colors_which_back_closes() {
		use dioxus::core::{Event as DomEvent, Mutation, Mutations};
		use dioxus::html::{
			PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};

		fn field() -> Element {
			let mut selected = use_signal(|| "work".to_owned());
			let work = context().calendars.remove(0);
			let home = Calendar {
				id: "home".into(),
				name: "Home".into(),
				color: colors::TASK,
				..work.clone()
			};
			rsx! {
				CalendarField {
					calendars: vec![work, home],
					selected: selected(),
					busy: false,
					on_pick: move |id| selected.set(id),
				}
			}
		}
		fn clicks(edits: Mutations) -> Vec<dioxus::core::ElementId> {
			let edits = edits.edits.into_iter();
			edits
				.filter_map(|edit| match edit {
					Mutation::NewEventListener { name, id } if name == "click" => Some(id),
					_ => None,
				})
				.collect()
		}
		fn click(dom: &mut VirtualDom, id: dioxus::core::ElementId) -> Mutations {
			let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
			let event = DomEvent::new(Rc::new(data) as Rc<dyn Any>, true);
			dom.runtime().handle_event("click", event, id);
			dom.render_immediate_to_vec()
		}

		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let steps = crate::back::Steps::default();
		let mut dom = VirtualDom::new(field);
		dom.provide_root_context(steps.clone());
		let button = clicks(dom.rebuild_to_vec())[0];
		let dot = |color| format!("background: {};", css_color(color));
		let (work, home) = (dot(colors::DEFAULT_EVENT), dot(colors::TASK));
		let html = dioxus_ssr::render(&dom);
		assert!(html.find(&work).unwrap() < html.find(">Work<").unwrap());
		assert!(!html.contains("Home"));

		// Back closes the list and leaves the calendar as it was.
		click(&mut dom, button);
		let html = dioxus_ssr::render(&dom);
		assert!(html.find(&home).unwrap() < html.find(">Home<").unwrap());
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains(">Work<") && !html.contains("Home"));
		assert!(steps.is_empty());

		// One of the list's listeners picks Home.
		let count = clicks(click(&mut dom, button)).len();
		assert_eq!(count, 3, "outside the list, Work and Home");
		dom.in_runtime(|| steps.press());
		dom.render_immediate_to_vec();
		let picked = (0..count).filter(|index| {
			let id = clicks(click(&mut dom, button))[*index];
			click(&mut dom, id);
			let html = dioxus_ssr::render(&dom);
			assert!(!html.contains("calendar-choice-menu"));
			html.contains("Calendar: Home")
		});
		assert!(picked.count() >= 1);
	}

	#[test]
	fn an_item_opens_read_only_with_edit_in_place_of_save() {
		let mut event = task();
		event.details.description = "Check the totals".into();
		let html = render_opening(event);
		assert!(html.contains(">Check the totals<"), "{html}");
		assert!(
			html.contains(">Status<") && html.contains(">Not done<"),
			"{html}"
		);
		let footer = html.split("class=\"editor-footer\"").nth(1).unwrap();
		let close = footer.find(">Close<").unwrap();
		let edit = footer.find(">Edit<").unwrap();
		assert!(close < edit);
		// Changing, moving and deleting wait behind Edit.
		for editor_only in [
			">Save<",
			">Move to inbox<",
			"aria-label=\"Delete\"",
			"Organization",
		] {
			assert!(!html.contains(editor_only), "{editor_only} in {html}");
		}
	}

	#[test]
	fn sleep_and_a_new_habit_open_in_their_editors() {
		let mut habit = event(crate::habits::NEW_HABIT_ID, "blocks", "Stretch");
		habit.details.habit = true;
		let html = render_opening(habit);
		assert!(!html.contains(">Edit<"), "{html}");
		let mut night = event("night", "blocks", "Sleep");
		night.details.sleep = Some(calendar::sleep::Record::planned(night.end.date_naive()));
		let html = render_opening(night);
		assert!(!html.contains(">Edit<"), "{html}");
	}

	fn render(event: Event) -> String {
		let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { event });
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn an_occurrence_offers_the_answers_and_the_series_choice_of_the_desktop() {
		use calendar::meeting::{Attendance, Guest};
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			occurrence: bool,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let mut event = task();
			event.id = "review".into();
			event.details.task_data = None;
			event.details.recurring_event_id = props.occurrence.then(|| "series".into());
			event.details.attendance = Attendance {
				guests: vec![Guest {
					email: "me@example.com".into(),
					..Default::default()
				}],
				own_email: Some("me@example.com".into()),
				..Default::default()
			};
			rsx! {
				MeetingActions {
					event,
					settings: CalendarSettings::default(),
					reply_to_series: false,
					on_saved: |_| {},
					on_action: |_| {},
				}
			}
		}
		let render = |occurrence| {
			let mut dom = VirtualDom::new_with_props(App, Props { occurrence });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		};
		let occurrence = render(true);
		let (yes, no, maybe) = (
			occurrence.find(">Yes<").unwrap(),
			occurrence.find(">No<").unwrap(),
			occurrence.find(">Maybe<").unwrap(),
		);
		assert!(yes < no && no < maybe, "{occurrence}");
		assert!(
			occurrence.contains("Answer for all events in the series"),
			"{occurrence}"
		);
		let one_off = render(false);
		assert!(
			!one_off.contains("Answer for all events in the series"),
			"{one_off}"
		);
	}

	#[test]
	fn an_answer_on_its_way_locks_the_answers_until_google_takes_it() {
		use calendar::meeting::{Attendance, Guest, PendingReply, Response};
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			sending: Option<Response>,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let mut event = task();
			event.id = "review".into();
			event.details.task_data = None;
			event.details.attendance = Attendance {
				guests: vec![Guest {
					email: "me@example.com".into(),
					..Default::default()
				}],
				own_email: Some("me@example.com".into()),
				..Default::default()
			};
			let replies = use_signal(|| {
				props
					.sending
					.map(|response| PendingReply {
						id: "review".into(),
						series: None,
						response,
						was_waiting: true,
					})
					.into_iter()
					.collect::<Vec<_>>()
			});
			use_context_provider(|| crate::calendar_data::Replies(replies));
			rsx! {
				MeetingActions {
					event,
					settings: CalendarSettings::default(),
					reply_to_series: false,
					on_saved: |_| {},
					on_action: |_| {},
				}
			}
		}
		let render = |sending| {
			let mut dom = VirtualDom::new_with_props(App, Props { sending });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		};

		let waiting = render(None);
		assert!(!waiting.contains("Sending your answer"), "{waiting}");
		assert!(!waiting.contains("disabled"), "{waiting}");
		assert!(!waiting.contains(r#"aria-pressed="true""#), "{waiting}");

		let sending = render(Some(Response::Tentative));
		assert!(
			sending.contains("Sending your answer to Google…"),
			"{sending}"
		);
		assert_eq!(sending.matches("disabled").count(), 3, "{sending}");
		// The answer on its way is the one picked out.
		assert!(
			sending.contains(
				r#"class="btn primary editor-grow" aria-pressed="true" disabled=true>Maybe<"#
			),
			"{sending}"
		);
		assert_eq!(
			sending.matches(r#"aria-pressed="true""#).count(),
			1,
			"{sending}"
		);
	}

	#[test]
	fn a_task_repeating_with_its_block_takes_its_schedule_from_the_block() {
		let mut repeating = task();
		repeating.id = "t_20261026T160000Z".into();
		repeating.calendar_id = "blocks".into();
		repeating.all_day = false;
		repeating.details.recurring_event_id = Some("t".into());
		repeating
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.block_series = Some("blocks/b".into());
		let html = render(repeating);
		assert_offers(
			&html,
			&["Repeats with its time block", "Stop from this day"],
		);
		assert!(!html.contains(">Due Date<"));
		assert!(!html.contains("class=\"editor-label\">Repeat<"));
		// A task of its own keeps its scheduling.
		assert!(render(task()).contains(">Due Date<"));
	}

	#[derive(Props, Clone, PartialEq)]
	struct BlockHarnessProps {
		block: TimeBlock,
	}

	#[allow(non_snake_case)]
	fn BlockHarness(props: BlockHarnessProps) -> Element {
		let busy = use_signal(|| false);
		rsx! {
			BlockTasks {
				block: props.block,
				context: context(),
				busy,
				on_open: |_| {},
				on_saved: |_| {},
			}
		}
	}

	/// A repeating block holding `task`, as its block task list shows it.
	fn render_block(task: Event) -> String {
		use dioxus::core::{AttributeValue, Mutation};
		use dioxus::html::{
			PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};
		let mut block = event("b_20261026T160000Z", "blocks", "Deep work");
		block.details.recurring_event_id = Some("b".into());
		let block = TimeBlock {
			event: block,
			tasks: vec![AssignedTask {
				event: task,
				status: tb::TaskStatus::Active,
				minutes: 45,
				list_name: "Work".into(),
			}],
			capacity_minutes: 60,
			planned_minutes: 45,
		};
		let mut dom = VirtualDom::new_with_props(BlockHarness, BlockHarnessProps { block });
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mounted = dom.rebuild_to_vec();
		let card = mounted
			.edits
			.iter()
			.find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(label),
					id,
					..
				} if label == "Edit Write report timing" => Some(*id),
				_ => None,
			})
			.expect("planned card");
		let click =
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>;
		dom.runtime()
			.handle_event("click", dioxus::core::Event::new(click, true), card);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_offers(
			&html,
			&[
				"Edit planned item",
				"Move earlier",
				"Move later",
				"Start date",
				"End date",
			],
		);
		assert!(!html.contains("<select"));
		html
	}

	#[test]
	fn a_one_off_in_a_repeating_block_offers_to_repeat_with_it() {
		let mut one_off = task();
		one_off.id = "one-off".into();
		one_off.calendar_id = "blocks".into();
		one_off.all_day = false;
		let data = one_off.details.task_data.as_mut().unwrap();
		data.metadata.block = Some("blocks/b_20261026T160000Z".into());
		let html = render_block(one_off.clone());
		assert_offers(
			&html,
			&["This day only", "Repeat Write report with this block"],
		);
		assert!(!html.contains("Repeats with this block"));

		// One repeating with it offers to stop instead.
		let mut repeating = one_off;
		repeating.id = "t_20261026T160000Z".into();
		repeating.details.recurring_event_id = Some("t".into());
		let data = repeating.details.task_data.as_mut().unwrap();
		data.metadata.block = None;
		data.metadata.block_series = Some("blocks/b".into());
		let html = render_block(repeating);
		assert_offers(&html, &["↻ Repeats with this block", "Stop Write report"]);
		assert!(!html.contains("This day only"));
	}

	#[track_caller]
	fn assert_offers(html: &str, wanted: &[&str]) {
		for text in wanted {
			assert!(html.contains(text), "missing {text:?} in {html}");
		}
	}

	#[test]
	fn a_repeating_task_offers_which_occurrences_to_delete() {
		// The backlog choices also open from a button.
		let menus = |html: &str| html.matches("aria-expanded=\"false\"").count();
		let html = render(task());
		assert!(html.contains("Delete task"));
		let plain = menus(&html);
		let mut repeating = task();
		repeating.id = "t_20261026T160000Z".into();
		repeating.calendar_id = "blocks".into();
		repeating.details.recurring_event_id = Some("t".into());
		let html = render(repeating);
		assert!(html.contains("Delete task"));
		assert_eq!(menus(&html), plain + 1);
	}

	#[test]
	fn a_scheduled_task_places_deadline_directly_after_repeat() {
		let mut task = task();
		task.id = "scheduled-report".into();
		task.calendar_id = "blocks".into();
		let html = render(task);
		let repeat = html.find("class=\"editor-label\">Repeat").unwrap();
		let deadline = html.find("class=\"editor-label\">Deadline").unwrap();
		let description = html.find("class=\"editor-label\">Description").unwrap();
		assert!(repeat < deadline && deadline < description);
	}

	#[test]
	fn any_task_can_repeat_unless_its_time_block_owns_its_schedule() {
		// A task on a list, with no day yet, can start repeating too.
		let html = render(task());
		assert!(html.contains("class=\"editor-label\">Repeat"));
		let mut planned = task();
		planned.id = "planned".into();
		planned.calendar_id = "blocks".into();
		planned.all_day = false;
		planned.details.task_data.as_mut().unwrap().metadata.block =
			Some("blocks/b_20261026T160000Z".into());
		let html = render(planned);
		assert!(!html.contains("class=\"editor-label\">Repeat"));
	}

	#[test]
	fn a_tasks_due_date_uses_the_same_rail_as_an_event() {
		// A task due on a day has its day and the All-day control, no times.
		let html = render(task());
		assert_offers(
			&html,
			&[
				"aria-checked=\"true\" aria-label=\"All-day\"",
				"aria-label=\"Intraday &#38; All-day\"",
				"aria-label=\"Due date\"",
			],
		);
		for gone in ["aria-label=\"Start time\"", ">End<", "Save time"] {
			assert!(!html.contains(gone), "{gone}");
		}

		// One on "Intraday & All-day" is timed, with the middle chosen.
		let mut combined = task();
		combined.all_day = false;
		combined.end = combined.start + Duration::minutes(45);
		combined
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.all_day_combined = true;
		let html = render(combined);
		assert_offers(
			&html,
			&[
				"aria-checked=\"true\" aria-label=\"Intraday &#38; All-day\"",
				"aria-label=\"Start time\"",
			],
		);

		// A saved estimate still lets the timing controls change the duration.
		let mut timed = task();
		timed.all_day = false;
		timed.end = timed.start + Duration::minutes(45);
		let html = render(timed);
		assert_offers(
			&html,
			&[
				"aria-label=\"Start time\"",
				"aria-label=\"Length\"",
				">45 min<",
				"aria-label=\"End time\"",
			],
		);
		assert!(!html.contains("aria-label=\"End time\" disabled"));
		assert!(!html.contains("Estimate (minutes)"));

		// An undated task can have a duration without choosing a date.
		let mut undated = task();
		undated.start = tb::UNDATED
			.and_hms_opt(0, 0, 0)
			.unwrap()
			.and_local_timezone(Local)
			.unwrap();
		undated.end = undated.start + Duration::days(1);
		let html = render(undated);
		assert_offers(&html, &[">Choose date<", "aria-label=\"Length\""]);
		assert!(!html.contains("class=\"all-day\""));
	}

	#[test]
	fn either_combined_entry_opens_with_the_middle_mode_selected() {
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			event: Event,
			other: Event,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let mut context = context();
			context.events = vec![props.other];
			rsx! {
				EditSheet {
					event: props.event,
					context,
					on_close: |_| {},
					on_saved: |_| {},
					on_config: |_| {},
				}
			}
		}
		let mut timed = task();
		timed.id = "timed".into();
		timed.calendar_id = "blocks".into();
		timed.all_day = false;
		timed.start = calendar::at_clock(timed.start.date_naive(), 9, 0);
		timed.end = timed.start + Duration::minutes(45);
		timed.details.all_day_pair = Some("pair".into());
		let mut whole = timed.clone();
		whole.id = "whole".into();
		whole.details.task_data = None;
		whole.all_day = true;
		whole.start = calendar::at_clock(timed.start.date_naive(), 0, 0);
		whole.end = calendar::at_clock(timed.start.date_naive().succ_opt().unwrap(), 0, 0);
		for (event, other) in [(timed.clone(), whole.clone()), (whole, timed)] {
			let mut dom = VirtualDom::new_with_props(App, Props { event, other });
			dom.rebuild_in_place();
			let html = dioxus_ssr::render(&dom);
			assert_offers(
				&html,
				&[
					"aria-checked=\"true\" aria-label=\"Intraday &#38; All-day\"",
					"aria-label=\"Start time\"",
				],
			);
		}
	}

	#[test]
	fn a_task_renders_its_metadata() {
		let html = render(task());
		assert_offers(&html, &["Write report", "Other/Work", "deep work", "P2"]);
		let occurrence = html
			.split_once("aria-label=\"Occurrence\"")
			.and_then(|(_, section)| section.split_once("</section>"))
			.map(|(section, _)| section)
			.unwrap();
		assert_offers(occurrence, &["aria-label=\"Length\"", ">45 min<"]);
	}

	#[test]
	fn the_priority_picker_offers_p3_p2_p1_with_the_most_urgent_rightmost() {
		let html = render(task());
		let at = |priority: &str| {
			html.find(&format!("data-priority=\"{priority}\""))
				.unwrap_or_else(|| panic!("no {priority} button in {html}"))
		};
		assert!(at("p3") < at("p2") && at("p2") < at("p1"), "{html}");
		// The task is P2, so only that button is pressed.
		let pressed = html.matches("aria-pressed=\"true\"").count();
		let p2 = &html[at("p2")..at("p1")];
		assert!(p2.contains("aria-pressed=\"true\""), "{p2}");
		assert_eq!(pressed, 1, "{html}");
	}

	#[test]
	fn an_event_groups_its_fields_and_shows_its_attendees() {
		let _clock = same_year();
		let mut meeting = event("m1", "work", "Standup");
		meeting.details.organizer = "boss@example.com".into();
		meeting.details.attendees = vec!["pat@example.com".into()];
		let html = render(meeting);
		assert_offers(
			&html,
			&[
				"kind-chip",
				">Event<",
				"Standup",
				"boss@example.com",
				"pat@example.com",
			],
		);
		// The start and end on one rail, with the length between them and
		// the all-day switch above, then the repeat switch.
		let occurrence = html
			.split("aria-label=\"Occurrence\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		let fields: Vec<_> = [
			"section-icon",
			">Intraday<",
			"span-rail span-start span-joined",
			">Start<",
			">Oct 26<",
			"aria-label=\"Start date\"",
			">9:00 AM<",
			"aria-label=\"Start time\"",
			"class=\"duration-slider\"",
			">1 hr<",
			"aria-label=\"Duration\"",
			"span-rail span-end",
			">End<",
			"aria-label=\"End date\"",
			">10:00 AM<",
			"aria-label=\"End time\"",
			">Repeat<",
		]
		.into_iter()
		.map(|text| {
			occurrence
				.find(text)
				.unwrap_or_else(|| panic!("missing {text}"))
		})
		.collect();
		assert!(fields.windows(2).all(|pair| pair[0] < pair[1]));
		// Picking a day or time opens Android's own picker.
		assert_eq!(occurrence.matches("type=\"date\"").count(), 2);
		assert_eq!(occurrence.matches("type=\"time\"").count(), 2);
		let sections: Vec<_> = ["Occurrence", "Details", "Organization", "Meeting", "Other"]
			.into_iter()
			.map(|title| html.find(&format!("aria-label=\"{title}\"")).unwrap())
			.collect();
		assert!(sections.windows(2).all(|pair| pair[0] < pair[1]));
		let other = &html[*sections.last().unwrap()..];
		let fields: Vec<_> = [
			"editor-presence",
			"Availability",
			"Visibility",
			"Notifications",
			"Enable default calendar reminder",
			"Enable default category reminder",
			"Add notification",
			"Hidden",
			"Hide from calendar",
		]
		.into_iter()
		.map(|label| other.find(label).unwrap())
		.collect();
		assert!(fields.windows(2).all(|pair| pair[0] < pair[1]));
		assert_eq!(other.matches("role=\"switch\"").count(), 3);
		assert_eq!(other.matches("class=\"editor-reminder-info\"").count(), 5);
		// Every section but Other has its icon.
		assert_eq!(html.matches("class=\"section-icon\"").count(), 4);
		assert!(!other.contains("section-icon"));
	}

	#[test]
	fn back_closes_an_event_or_a_night_nobody_changed_without_asking() {
		let _frozen = same_year();
		let mut day = event("m1", "work", "Offsite");
		day.all_day = true;
		let mut night = event("night", "blocks", "Sleep");
		night.details.sleep = Some(calendar::sleep::Record::planned(night.end.date_naive()));
		for event in [event("m1", "work", "Sam OH"), day, night] {
			let dom = VirtualDom::new_with_props(Harness, HarnessProps { event });
			assert!(!crate::back::tests::asks(dom));
		}
	}

	#[test]
	fn an_event_title_is_edited_in_the_heading() {
		use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
		use dioxus::html::{
			PlatformEventData, SerializedFocusData, SerializedFormData,
			SerializedHtmlEventConverter, SerializedKeyboardData, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};

		fn labelled(edits: &Mutations, label: &str) -> ElementId {
			edits
				.edits
				.iter()
				.find_map(|edit| match edit {
					Mutation::SetAttribute {
						name: "aria-label",
						value: AttributeValue::Text(found),
						id,
						..
					} if found == label => Some(*id),
					Mutation::NewEventListener { name, id } if name == label => Some(*id),
					_ => None,
				})
				.unwrap_or_else(|| panic!("missing {label}"))
		}
		fn dispatch(dom: &VirtualDom, name: &str, id: ElementId, data: impl Any) {
			let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
			dom.runtime()
				.handle_event(name, dioxus::core::Event::new(data, true), id);
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new_with_props(
			Harness,
			HarnessProps {
				event: event("m1", "work", "Sam OH"),
			},
		);
		let initial = dom.rebuild_to_vec();
		let options = labelled(&initial, "Options for Event");
		let html = dioxus_ssr::render(&dom);
		assert_offers(&html, &[">Sam OH<", "aria-label=\"Options for Event\""]);
		assert!(!html.contains("modal-mark"));
		assert!(!html.contains("aria-label=\"Title\""));
		assert!(!html.contains("editor-label\">Title"));

		dispatch(
			&dom,
			"click",
			labelled(&initial, "Edit title: Sam OH"),
			SerializedMouseData::default(),
		);
		let editing = dom.render_immediate_to_vec();
		let input = labelled(&editing, "input");
		dispatch(
			&dom,
			"input",
			input,
			SerializedFormData::new("Sam office hours".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(
			&dom,
			"keydown",
			input,
			SerializedKeyboardData::new(
				Key::Enter,
				Code::Enter,
				Location::Standard,
				false,
				Modifiers::empty(),
				false,
			),
		);
		let finished = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert_offers(
			&html,
			&[
				"aria-label=\"Sam office hours\"",
				">Sam office hours<",
				">Save<",
			],
		);
		assert!(!html.contains("aria-label=\"Title\""));

		// A second edit can be cancelled without losing the staged title.
		dispatch(
			&dom,
			"click",
			labelled(&finished, "Edit title: Sam office hours"),
			SerializedMouseData::default(),
		);
		let editing = dom.render_immediate_to_vec();
		let input = labelled(&editing, "input");
		dispatch(
			&dom,
			"input",
			input,
			SerializedFormData::new("Discard this".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(
			&dom,
			"keydown",
			input,
			SerializedKeyboardData::new(
				Key::Escape,
				Code::Escape,
				Location::Standard,
				false,
				Modifiers::empty(),
				false,
			),
		);
		let finished = dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains(">Sam office hours<"));

		// Tapping another control also leaves the edit in the event draft.
		dispatch(
			&dom,
			"click",
			labelled(&finished, "Edit title: Sam office hours"),
			SerializedMouseData::default(),
		);
		let editing = dom.render_immediate_to_vec();
		let input = labelled(&editing, "input");
		dispatch(
			&dom,
			"input",
			input,
			SerializedFormData::new("Sam OH updated".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(&dom, "blur", input, SerializedFocusData::default());
		dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains(">Sam OH updated<"));

		dispatch(&dom, "click", options, SerializedMouseData::default());
		let menu = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.find("item-color-palette").unwrap() < html.find("Convert to task").unwrap());
		dispatch(
			&dom,
			"click",
			labelled(&menu, "Convert to task"),
			SerializedMouseData::default(),
		);
		let confirmation = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Unsaved edits won’t carry over"));
		assert!(html.contains("Confirm conversion"));
		dispatch(
			&dom,
			"click",
			labelled(&confirmation, "Cancel event conversion"),
			SerializedMouseData::default(),
		);
		dom.render_immediate_to_vec();
		assert!(!dioxus_ssr::render(&dom).contains("Confirm conversion"));
		assert!(dioxus_ssr::render(&dom).contains(">Sam OH updated<"));
	}

	#[test]
	fn an_all_day_event_has_days_but_no_times_or_length() {
		let mut holiday = event("m1", "work", "Holiday");
		holiday.all_day = true;
		holiday.end = holiday.start + Duration::days(2);
		let html = render(holiday);
		assert_offers(
			&html,
			&[
				"aria-checked=\"true\" aria-label=\"All-day\"",
				">All-day<",
				"aria-label=\"Start date\"",
				// The last day covered, not Google's exclusive end.
				"aria-label=\"End date\" value=\"2026-10-27\"",
			],
		);
		for gone in ["aria-label=\"Start time\"", "aria-label=\"Length\""] {
			assert!(!html.contains(gone), "{gone}");
		}
	}

	#[test]
	fn an_occurrence_of_a_series_offers_scoped_saves_once_its_rule_loads() {
		let mut occurrence = event("m1_1", "work", "Standup");
		occurrence.details.recurring_event_id = Some("m1".into());
		let html = render(occurrence);
		assert_offers(
			&html,
			&[
				">Save<",
				"More ways to save",
				"More ways to delete",
				"Loading the repeat schedule",
			],
		);
	}

	#[test]
	fn details_organization_meeting_header_and_footer_follow_new_layout() {
		let _clock = same_year();
		let mut meeting = event("m1", "work", "Planning");
		meeting.details.link = "https://calendar.google.com/event?eid=abc".into();
		meeting.details.description = "1\n2\n3\n4\n5\n6\n7".into();
		meeting.details.organizer = "Alice".into();
		meeting.details.organizer_email = "alice@example.com".into();
		meeting.details.attendance.organizer = true;
		let html = render(meeting);
		// Open in Google Calendar icon sits before the colored chip in the header.
		let open_pos = html.find("Open in Google Calendar").unwrap();
		let chip_pos = html.find("editor-color-control").unwrap();
		assert!(open_pos < chip_pos);
		// Details section has Description (with attached See more for >6 lines) and Location.
		let details_section = html
			.split("aria-label=\"Details\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		assert_offers(details_section, &["Description", "See more", "Location"]);
		// Organization section has Add project (no +) and Add label.
		let org_section = html
			.split("aria-label=\"Organization\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		assert_offers(org_section, &[">Add project<", ">Add label<"]);
		assert!(!org_section.contains("+ Add project"));
		// Meeting section has Organizer (with Change), Video call, and two-column Guests + Guest permissions.
		let meeting_section = html
			.split("aria-label=\"Meeting\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		let org_idx = meeting_section.find("Organizer").unwrap();
		let video_idx = meeting_section.find("Video call").unwrap();
		let two_col_idx = meeting_section.find("editor-meeting-guests").unwrap();
		let guests_idx = meeting_section.find("Guests").unwrap();
		let perms_idx = meeting_section.find("Guest permissions").unwrap();
		assert!(
			org_idx < video_idx
				&& video_idx < two_col_idx
				&& two_col_idx < guests_idx
				&& guests_idx < perms_idx
		);
		assert!(meeting_section.contains(">Change<"));
		// Footer has trash, Close, Save in order.
		let footer = html.split("class=\"editor-footer\"").nth(1).unwrap();
		let trash_idx = footer.find("aria-label=\"Delete\"").unwrap();
		let close_idx = footer.find(">Close<").unwrap();
		let save_idx = footer.find(">Save<").unwrap();
		assert!(trash_idx < close_idx && close_idx < save_idx);
	}

	#[test]
	fn a_habit_offers_completion_and_the_same_time_fields_as_an_event() {
		let mut habit = event("h1", "blocks", "Stretch");
		let event_html = render(habit.clone());
		habit.details.habit = true;
		let html = render(habit);
		assert_offers(
			&html,
			&[
				"kind-chip",
				">Habit<",
				"Mark as done",
				"aria-label=\"Start date\"",
				"aria-label=\"Start time\"",
				"aria-label=\"End date\"",
				"aria-label=\"End time\"",
			],
		);
		let scheduling = |html: &str| {
			html.split("aria-label=\"Occurrence\"")
				.nth(1)
				.unwrap()
				.split("</section>")
				.next()
				.unwrap()
				.to_owned()
		};
		// The same time fields; only a habit's repeat is locked on.
		let times = |html: &str| {
			scheduling(html)
				.split("<div class=\"repeat\">")
				.next()
				.unwrap()
				.to_owned()
		};
		assert_eq!(times(&html), times(&event_html));
		assert!(scheduling(&html).contains("repeat-switch locked"));
		assert!(!scheduling(&event_html).contains("repeat-switch locked"));
		// A habit is always timed.
		assert!(!html.contains("class=\"all-day\""));
	}

	#[test]
	fn a_planned_habit_uses_the_habit_editor() {
		let mut planned = task();
		planned.id = "planned-read".into();
		planned.calendar_id = "blocks".into();
		planned
			.details
			.task_data
			.as_mut()
			.unwrap()
			.metadata
			.habit_id = Some("read".into());
		planned.details.task_data.as_mut().unwrap().metadata.block = Some("blocks/b".into());
		let html = render(planned);
		assert_offers(&html, &[">Habit<", "Mark as done"]);
		assert!(!html.contains("aria-label=\"Edit title:"));
		assert!(!html.contains("Complete task"));
	}

	#[test]
	fn a_linked_independent_habit_has_a_readonly_title() {
		let mut habit = event("h1", "blocks", "Read");
		habit.details.habit = true;
		habit.details.habit_id = Some("read".into());
		let html = render(habit);
		assert_offers(&html, &[">Habit<", ">Read<"]);
		assert!(!html.contains("aria-label=\"Edit title:"));
		let html = render(event("e1", "work", "Meeting"));
		assert!(html.contains("aria-label=\"Edit title:"));
	}

	#[test]
	fn a_habit_events_organization_picks_its_habit() {
		fn app() -> Element {
			let habits = use_signal(|| {
				let mut library = zenosyne_core::habits::Library::default();
				let mut retired = Habit::new("retired", "Old routine");
				retired.archived = true;
				library.habits = vec![
					Habit::new("read", "Read"),
					Habit::new("walk", "Walk"),
					retired,
				];
				library
			});
			use_context_provider(|| crate::habits::EventNames(habits));
			let mut habit = event("h1", "blocks", "Read");
			habit.details.habit = true;
			habit.details.habit_id = Some("read".into());
			rsx! { Harness { event: habit } }
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let organization = html
			.split("aria-label=\"Organization\"")
			.nth(1)
			.unwrap()
			.split("</section>")
			.next()
			.unwrap();
		assert_offers(
			organization,
			&["Add project", "aria-label=\"Habit\"", ">None<", ">Walk<"],
		);
		assert!(!organization.contains("Old routine"));
		assert!(!organization.contains("Add label"));
		let read = organization.split("value=\"read\"").nth(1).unwrap();
		assert!(read.split('>').next().unwrap().contains("selected"));
	}

	#[test]
	fn a_block_is_edited_as_an_event() {
		let html = render(event("b1", "blocks", "Deep work"));
		assert_offers(
			&html,
			&[
				"kind-chip",
				">Time Block<",
				"Deep work",
				"aria-label=\"Duration\"",
			],
		);
		// A time block is always timed.
		assert!(!html.contains("class=\"all-day\""));
		assert!(!html.contains("Estimate (minutes)"));
	}

	#[test]
	fn a_night_offers_go_to_bed_and_wake_up_times() {
		let mut night = event("s1", "blocks", "Sleep");
		night.start = at(1);
		night.end = at(9);
		night.details.sleep = Some(sleep::Record::planned(at(9).date_naive()));
		// Half an hour before the planned bedtime.
		let now = night.start - Duration::minutes(30);
		let _clock = zenosyne_core::clock::freeze(now.to_utc());
		let html = render(night.clone());
		assert_offers(
			&html,
			&[
				">Sleep matrix<",
				"<span>6h</span><span>7:00AM</span>",
				"<span>9h</span><span>10:00AM</span>",
				"<span>Target 8h</span><span>9:00AM</span>",
				">Go to bed<",
			],
		);
		assert!(!html.contains("Actual sleep"));

		sleep::go_to_bed(&mut night, now).unwrap();
		let html = render(night);
		assert_offers(
			&html,
			&[
				"aria-label=\"Bedtime\" value=\"00:30\"",
				"aria-label=\"Wake-up time\" value=\"09:00\"",
				"<span>6h</span><span>6:30AM</span>",
				"<span>Target 8h 30m</span><span>9:00AM</span>",
			],
		);
		assert!(!html.contains(">Go to bed<") && !html.contains(">Wake up<"));
	}

	#[test]
	fn a_night_far_from_now_offers_no_go_to_bed() {
		let mut night = event("s1", "blocks", "Sleep");
		night.start = at(1);
		night.end = at(9);
		night.details.sleep = Some(sleep::Record::planned(at(9).date_naive()));
		let _clock = zenosyne_core::clock::freeze(
			(at(1) - chrono::Duration::days(2)).with_timezone(&chrono::Utc),
		);
		let html = render(night);
		assert!(!html.contains(">Go to bed<") && !html.contains(">Wake up<"));
	}

	#[test]
	fn sleep_offers_its_times_and_confidence() {
		let _clock = same_year();
		let mut night = event("s1", "blocks", "Sleep");
		night.details.sleep = Some(sleep::Record::planned(at(9).date_naive()));
		let html = render(night);
		assert_offers(
			&html,
			&[
				">Sleep<",
				"kind-chip",
				"aria-label=\"Occurrence\"",
				">Oct 26<",
				"aria-label=\"Duration\"",
				"aria-label=\"Wake-up time\"",
			],
		);
		// Its days follow from its times, so only the times are picked.
		assert!(!html.contains("type=\"date\""));
		assert_eq!(html.matches("span-native\" type=\"time\"").count(), 2);
	}
}

//! The day that the Home of the Food and Fitness Trackers and of Screen time
//! shows: a week of days under the title, and a calendar for any other day.
//!
//! A sideways swipe turns to the week before or after without picking a day.
//! The calendar reaches the same days, for whoever does not swipe. Home itself
//! opens on today, whatever was picked before.

use chrono::{Datelike, Duration, Months, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::calendar::first_day::FirstDayOfWeek;

use crate::food::widgets::{Dialog, Icon, icon};

/// How far a finger goes sideways to turn the week, in pixels.
const SWIPE: f64 = 36.0;

/// The weeks turned to since a day was picked.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Turned {
	/// The day that was picked then. Picking another forgets this.
	from: NaiveDate,
	weeks: i64,
}

/// The first day of the week in view.
fn week_in_view(day: NaiveDate, turned: Option<Turned>, first: FirstDayOfWeek) -> NaiveDate {
	let weeks = turned
		.filter(|turned| turned.from == day)
		.map_or(0, |turned| turned.weeks);
	first.week_start(day) + Duration::weeks(weeks)
}

/// The month a week is named after: the picked day's, or else the one most of
/// the week is in.
fn month_of(week: NaiveDate, day: NaiveDate) -> String {
	let of = if (0..7).contains(&(day - week).num_days()) {
		day
	} else {
		week + Duration::days(3)
	};
	of.format("%B %Y").to_string()
}

/// Which way a finger went, if far enough and more sideways than down: 1 to
/// the week after, -1 to the one before.
fn swiped(from: (f64, f64), to: (f64, f64)) -> Option<i64> {
	let (dx, dy) = (to.0 - from.0, to.1 - from.1);
	(dx.abs() >= SWIPE && dx.abs() > 1.5 * dy.abs()).then_some(if dx < 0.0 { 1 } else { -1 })
}

#[component]
pub(crate) fn DayPicker(
	/// The day that is shown.
	day: NaiveDate,
	today: NaiveDate,
	first_weekday: FirstDayOfWeek,
	/// The last day there can be anything on, if there is one.
	#[props(default)]
	last: Option<NaiveDate>,
	/// What the calendar has under the days of the month in view.
	#[props(default)]
	marks: Vec<Mark>,
	/// Told a day of the month in view when the calendar opens and turns.
	#[props(default)]
	on_month: EventHandler<NaiveDate>,
	on_pick: EventHandler<NaiveDate>,
) -> Element {
	let mut turned = use_signal(|| None::<Turned>);
	// The side the week in view came from: 1 from the right, -1 from the left.
	let mut side = use_signal(|| 0i64);
	let mut touched = use_signal(|| None::<(f64, f64)>);
	let mut choosing = use_signal(|| false);
	let week = week_in_view(day, turned(), first_weekday);
	let can_turn =
		move |by: i64| by < 0 || last.is_none_or(|last| week + Duration::weeks(by) <= last);
	let mut turn = move |by: i64| {
		if can_turn(by) {
			let weeks = (week - first_weekday.week_start(day)).num_weeks() + by;
			side.set(by);
			turned.set(Some(Turned { from: day, weeks }));
		}
	};
	let mut pick = move |date: NaiveDate| {
		side.set((first_weekday.week_start(date) - week).num_days().signum());
		turned.set(None);
		on_pick.call(date);
	};
	rsx! {
		section { class: "food-card day-picker", aria_label: "Day shown",
			div { class: "day-picker-head",
				span { class: "day-picker-month", role: "status", "{month_of(week, day)}" }
				button {
					class: "food-round",
					r#type: "button",
					title: "Choose a day",
					aria_label: "Choose a day",
					aria_haspopup: "dialog",
					onclick: move |_| {
						on_month.call(day);
						choosing.set(true);
					},
					{icon(Icon::Calendar, 24)}
				}
			}
			div {
				class: "day-picker-weeks",
				onpointerdown: move |event| {
					// A mouse has the calendar.
					let touch = event.is_primary() && event.pointer_type() != "mouse";
					let at = event.client_coordinates();
					touched.set(touch.then_some((at.x, at.y)));
				},
				onpointercancel: move |_| touched.set(None),
				onpointerup: move |event| {
					let at = event.client_coordinates();
					if let Some(by) = touched.take().and_then(|from| swiped(from, (at.x, at.y))) {
						turn(by);
					}
				},
				// In a list for its key: another week is another row, which
				// slides in from the side it was on.
				for week in [week] {
					div {
						key: "{week}",
						class: "day-picker-week",
						"data-from": match side() {
							0 => None,
							1.. => Some("right"),
							_ => Some("left"),
						},
						for date in (0..7).map(|offset| week + Duration::days(offset)) {
							button {
								key: "{date}",
								class: "day-picker-day",
								r#type: "button",
								disabled: last.is_some_and(|last| date > last),
								"data-today": (date == today).to_string(),
								aria_pressed: (date == day).to_string(),
								aria_label: spoken(date, today),
								onclick: move |_| pick(date),
								span { {date.format("%a").to_string()} }
								strong { "{date.day()}" }
							}
						}
					}
				}
			}
		}
		if choosing() {
			Calendar {
				day,
				today,
				first_weekday,
				last,
				marks,
				on_month,
				on_pick: move |date| {
					choosing.set(false);
					pick(date);
				},
				on_close: move |()| choosing.set(false),
			}
		}
	}
}

/// "Monday, September 1", and whether that is today.
fn spoken(date: NaiveDate, today: NaiveDate) -> String {
	let name = date.format("%A, %B %-d");
	if date == today {
		format!("{name}, today")
	} else {
		name.to_string()
	}
}

/// Any day, from its month.
#[component]
fn Calendar(
	day: NaiveDate,
	today: NaiveDate,
	first_weekday: FirstDayOfWeek,
	last: Option<NaiveDate>,
	marks: Vec<Mark>,
	on_month: EventHandler<NaiveDate>,
	on_pick: EventHandler<NaiveDate>,
	on_close: EventHandler<()>,
) -> Element {
	let mut shown = use_signal(|| day);
	rsx! {
		Dialog {
			title: "Choose a day",
			on_close: move |()| on_close.call(()),
			footer: rsx! {
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| on_pick.call(today),
					"Today"
				}
			},
			Month {
				shown: shown(),
				day,
				today,
				first_weekday,
				last,
				marks,
				on_turn: move |other| {
					shown.set(other);
					on_month.call(other);
				},
				on_pick: move |date| on_pick.call(date),
			}
		}
	}
}

/// A mark under a day of a [`Month`], and how it is read out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Mark {
	pub date: NaiveDate,
	pub name: &'static str,
	pub said: &'static str,
}

/// A month of days to pick one from, with the ways to the months beside it.
#[component]
fn Month(
	/// A day of the month in view.
	shown: NaiveDate,
	/// The day that is picked.
	day: NaiveDate,
	today: NaiveDate,
	first_weekday: FirstDayOfWeek,
	#[props(default)] last: Option<NaiveDate>,
	#[props(default)] marks: Vec<Mark>,
	/// Told the same day of the month to turn to.
	on_turn: EventHandler<NaiveDate>,
	on_pick: EventHandler<NaiveDate>,
) -> Element {
	let first = shown.with_day(1).unwrap_or(shown);
	let start = first_weekday.week_start(first);
	let after = first + Months::new(1);
	// Whole weeks, up to the one the month ends in.
	let cells = ((after - start).num_days() + 6) / 7 * 7;
	let days = (0..cells).map(|offset| start + Duration::days(offset));
	let turn = move |other: Option<NaiveDate>| {
		move |_| {
			if let Some(other) = other {
				on_turn.call(other);
			}
		}
	};
	rsx! {
		div { class: "food-month-head",
			button {
				class: "food-round",
				r#type: "button",
				title: "Previous month",
				aria_label: "Previous month",
				onclick: turn(shown.checked_sub_months(Months::new(1))),
				{icon(Icon::Previous, 20)}
			}
			strong { role: "status", "{shown.format(\"%B %Y\")}" }
			button {
				class: "food-round",
				r#type: "button",
				title: "Next month",
				aria_label: "Next month",
				disabled: last.is_some_and(|last| after > last),
				onclick: turn(shown.checked_add_months(Months::new(1))),
				{icon(Icon::Next, 20)}
			}
		}
		div { class: "food-month-grid",
			for name in first_weekday.short_labels() {
				span { key: "{name}", class: "food-weekday", "{name}" }
			}
			for date in days {
				{
					let mark = marks.iter().find(|mark| mark.date == date);
					let said = mark.map_or(String::new(), |mark| format!(", {}", mark.said));
					rsx! {
						button {
							key: "{date}",
							class: "food-day",
							r#type: "button",
							disabled: last.is_some_and(|last| date > last),
							"data-outside": (date.month() != shown.month()).to_string(),
							"data-today": (date == today).to_string(),
							aria_pressed: (date == day).to_string(),
							aria_label: "{spoken(date, today)}{said}",
							onclick: move |_| on_pick.call(date),
							span { "{date.day()}" }
							i { "data-mark": mark.map_or("", |mark| mark.name) }
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;
	use dioxus::core::{AttributeValue, ElementId, Mutation};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
		SerializedPointerData, set_event_converter,
	};
	use std::any::Any;
	use std::cell::RefCell;
	use std::rc::Rc;

	fn date(year: i32, month: u32, day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(year, month, day).unwrap()
	}

	#[test]
	fn a_week_starts_where_the_calendar_says_and_keeps_its_day() {
		let monday = date(2025, 9, 1);
		assert_eq!(week_in_view(monday, None, FirstDayOfWeek::Monday), monday);
		assert_eq!(
			week_in_view(monday, None, FirstDayOfWeek::Sunday),
			date(2025, 8, 31)
		);
		let turned = Some(Turned {
			from: monday,
			weeks: -2,
		});
		assert_eq!(
			week_in_view(monday, turned, FirstDayOfWeek::Monday),
			date(2025, 8, 18)
		);
		// Another day is shown in its own week.
		assert_eq!(
			week_in_view(date(2025, 9, 9), turned, FirstDayOfWeek::Monday),
			date(2025, 9, 8)
		);
	}

	#[test]
	fn a_week_is_named_after_the_month_of_its_picked_day() {
		let week = date(2025, 8, 31);
		assert_eq!(month_of(week, date(2025, 8, 31)), "August 2025");
		assert_eq!(month_of(week, date(2025, 9, 1)), "September 2025");
		// Turned away from the picked day, after where most of it is.
		assert_eq!(month_of(week, date(2025, 7, 1)), "September 2025");
	}

	#[test]
	fn only_a_sideways_swipe_turns_the_week() {
		assert_eq!(swiped((200.0, 50.0), (120.0, 60.0)), Some(1));
		assert_eq!(swiped((120.0, 50.0), (200.0, 40.0)), Some(-1));
		assert_eq!(swiped((200.0, 50.0), (190.0, 50.0)), None);
		assert_eq!(swiped((200.0, 50.0), (150.0, 250.0)), None);
	}

	type Picked = Rc<RefCell<Vec<NaiveDate>>>;

	/// The picker on Wednesday, September 3, 2025, which is today unless told
	/// otherwise, in weeks from Monday.
	fn picker(day: NaiveDate, last: Option<NaiveDate>) -> (VirtualDom, Picked, Picked) {
		#[derive(Clone)]
		struct Setup(NaiveDate, Option<NaiveDate>, Picked, Picked);
		#[component]
		fn Root() -> Element {
			let Setup(first, last, picked, months) = use_context::<Setup>();
			let mut day = use_signal(|| first);
			rsx! {
				DayPicker {
					day: day(),
					today: NaiveDate::from_ymd_opt(2025, 9, 3).unwrap(),
					first_weekday: FirstDayOfWeek::Monday,
					last,
					on_month: move |shown| months.borrow_mut().push(shown),
					on_pick: move |date| {
						picked.borrow_mut().push(date);
						day.set(date);
					},
				}
			}
		}
		let (picked, months) = (Picked::default(), Picked::default());
		let setup = Setup(day, last, picked.clone(), months.clone());
		let mut dom = VirtualDom::new(Root).with_root_context(setup);
		dom.rebuild_in_place();
		(dom, picked, months)
	}

	#[test]
	fn a_week_has_its_month_its_days_and_the_picked_one() {
		let today = date(2025, 9, 3);
		let (dom, ..) = picker(today, Some(today));
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("September 2025"), "{html}");
		assert_eq!(html.matches("day-picker-day").count(), 7, "{html}");
		for (name, number) in [("Mon", 1), ("Wed", 3), ("Sun", 7)] {
			assert!(
				html.contains(&format!("<span>{name}</span><strong>{number}</strong>")),
				"{html}"
			);
		}
		assert_eq!(html.matches(r#"aria-pressed="true""#).count(), 1, "{html}");
		assert!(html.contains("Wednesday, September 3, today"), "{html}");
		// Thursday to Sunday are still to come.
		assert_eq!(html.matches("disabled").count(), 4, "{html}");
		// It does not slide in when the page opens.
		assert!(!html.contains("data-from"), "{html}");
		// Where days to come can be planned, all can be picked.
		let html = dioxus_ssr::render(&picker(today, None).0);
		assert!(!html.contains("disabled"), "{html}");
	}

	#[test]
	fn the_calendar_reaches_any_other_day() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let today = date(2025, 9, 3);
		let (mut dom, picked, months) = picker(today, Some(today));
		let edits = dom.rebuild_to_vec().edits;
		let click = || PlatformEventData::new(Box::<SerializedMouseData>::default());
		// Every button but the calendar's is a day.
		let [calendar] = unlabelled(&edits)[..] else {
			panic!("{edits:?}");
		};
		let opened = send(&mut dom, "click", calendar, click());
		let html = dioxus_ssr::render(&dom);
		preview(&html);
		assert!(html.contains(r#"class="food-month-grid""#), "{html}");
		assert!(picked.borrow().is_empty());
		// Whoever marks the days hears which month they are of.
		assert_eq!(*months.borrow(), [today]);
		let first = labelled(&opened, "Monday, September 1");
		send(&mut dom, "click", first, click());
		assert_eq!(*picked.borrow(), [date(2025, 9, 1)]);
		let html = dioxus_ssr::render(&dom);
		assert!(!html.contains("food-month-grid"), "{html}");
	}

	/// `ZENOSYNE_DAY_PICKER_PREVIEW=<dir>` saves the open calendar as a page to
	/// look at.
	fn preview(html: &str) {
		let Ok(directory) = std::env::var("ZENOSYNE_DAY_PICKER_PREVIEW") else {
			return;
		};
		for theme in ["light", "dark"] {
			std::fs::write(
				std::path::Path::new(&directory).join(format!("calendar-{theme}.html")),
				format!(
					"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\"><main class=\"food-page\"><div class=\"food-body\">{html}</div></main></div></body></html>",
					crate::style::preview_css()
				),
			)
			.unwrap();
		}
	}

	#[test]
	fn a_month_marks_its_days_and_ends_at_the_last() {
		#[component]
		fn Root() -> Element {
			let turned = use_context::<Picked>();
			let day = NaiveDate::from_ymd_opt(2025, 9, 3).unwrap();
			rsx! {
				Month {
					shown: day,
					day,
					today: day,
					first_weekday: FirstDayOfWeek::Sunday,
					last: day,
					marks: vec![Mark { date: day, name: "on", said: "on track" }],
					on_turn: move |other| turned.borrow_mut().push(other),
					on_pick: |_| {},
				}
			}
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let turned = Picked::default();
		let mut dom = VirtualDom::new(Root).with_root_context(turned.clone());
		let edits = dom.rebuild_to_vec().edits;
		for button in unlabelled(&edits) {
			let click = PlatformEventData::new(Box::<SerializedMouseData>::default());
			send(&mut dom, "click", button, click);
		}
		let mut turned = turned.borrow().clone();
		turned.sort();
		assert_eq!(turned, [date(2025, 8, 3), date(2025, 10, 3)]);
		let html = dioxus_ssr::render(&dom);
		// August 31 to October 4.
		assert_eq!(html.matches(r#"class="food-day""#).count(), 35, "{html}");
		assert_eq!(html.matches(r#"data-outside="true""#).count(), 5, "{html}");
		assert!(html.contains("September 3, today, on track"), "{html}");
		// The next month, and every day after the third.
		assert_eq!(html.matches("disabled").count(), 1 + 31, "{html}");
	}

	/// The elements that listen for `name`, in the order they are drawn.
	pub(crate) fn listeners(edits: &[Mutation], name: &str) -> Vec<ElementId> {
		edits
			.iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name: on, id } if on == name => Some(*id),
				_ => None,
			})
			.collect()
	}

	/// The one with this name, among those whose names were worked out.
	fn labelled(edits: &[Mutation], label: &str) -> ElementId {
		let named = |edit: &Mutation| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(text),
				id,
				..
			} if text == label => Some(*id),
			_ => None,
		};
		edits.iter().find_map(named).expect(label)
	}

	/// The buttons whose names are always the same.
	pub(crate) fn unlabelled(edits: &[Mutation]) -> Vec<ElementId> {
		let mut buttons = listeners(edits, "click");
		for edit in edits {
			if let Mutation::SetAttribute {
				name: "aria-label",
				id,
				..
			} = edit
			{
				buttons.retain(|button| button != id);
			}
		}
		buttons
	}

	pub(crate) fn send(
		dom: &mut VirtualDom,
		name: &str,
		id: ElementId,
		data: PlatformEventData,
	) -> Vec<Mutation> {
		let event = dioxus::core::Event::new(Rc::new(data) as Rc<dyn Any>, true);
		dom.runtime().handle_event(name, event, id);
		dom.render_immediate_to_vec().edits
	}

	fn pointer(kind: &str, x: f64) -> PlatformEventData {
		let mut data = serde_json::to_value(SerializedMouseData::default()).unwrap();
		let more = serde_json::json!({
			"client_x": x, "client_y": 80.0,
			"pointer_id": 1, "width": 1.0, "height": 1.0, "pressure": 0.5,
			"tangential_pressure": 0.0, "tilt_x": 0, "tilt_y": 0, "twist": 0,
			"pointer_type": kind, "is_primary": true,
		});
		for (key, value) in more.as_object().unwrap() {
			data[key] = value.clone();
		}
		let data: SerializedPointerData = serde_json::from_value(data).unwrap();
		PlatformEventData::new(Box::new(data))
	}

	#[test]
	fn a_swipe_turns_the_week_and_a_press_picks_a_day_of_it() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let today = date(2025, 9, 3);
		let (mut dom, picked, _) = picker(today, Some(today));
		let edits = dom.rebuild_to_vec().edits;
		let weeks = listeners(&edits, "pointerdown")[0];
		let swipe = |dom: &mut VirtualDom, kind: &str, from: f64, to: f64| {
			send(dom, "pointerdown", weeks, pointer(kind, from));
			send(dom, "pointerup", weeks, pointer(kind, to))
		};
		// Nothing comes after this week, and a mouse does not swipe.
		assert!(swipe(&mut dom, "touch", 300.0, 100.0).is_empty());
		assert!(swipe(&mut dom, "mouse", 100.0, 300.0).is_empty());
		let edits = swipe(&mut dom, "touch", 100.0, 300.0);
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("August 2025"), "{html}");
		assert!(
			html.contains("<span>Mon</span><strong>25</strong>"),
			"{html}"
		);
		assert!(html.contains(r#"data-from="left""#), "{html}");
		// Turning the week picks nothing.
		assert!(picked.borrow().is_empty());
		assert!(!html.contains(r#"aria-pressed="true""#), "{html}");
		let days = listeners(&edits, "click");
		assert_eq!(days.len(), 7);
		let click = || PlatformEventData::new(Box::<SerializedMouseData>::default());
		for day in days {
			send(&mut dom, "click", day, click());
		}
		let mut all = picked.borrow().clone();
		all.sort();
		let week: Vec<_> = (25..=31).map(|day| date(2025, 8, day)).collect();
		assert_eq!(all, week);
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches(r#"aria-pressed="true""#).count(), 1, "{html}");
	}
}

//! The button that names a date or period, and the calendar it opens.

use super::*;

/// What picking a day in a month picker moves.
#[derive(Clone, Copy)]
pub(crate) enum Pick {
	/// The day in view.
	Day(DayNav),
	/// The first day of a planning window.
	Anchor(Signal<NaiveDate>),
}

impl Pick {
	fn pick(self, day: NaiveDate, today: NaiveDate) {
		match self {
			Self::Day(nav) => nav.go_to(day, day == today),
			Self::Anchor(mut anchor) => anchor.set(day),
		}
	}
}

/// The width of a date button's widest text, for the stylesheet to add its
/// padding to, so the buttons after it stay put as the date changes.
pub(crate) fn date_button_width(kind: DateButton) -> String {
	format!("--date-width:{:.2}em", kind.width_in_ems())
}

/// The picker button, labelled with what is in view, and the month it opens:
/// the desktop's way between days and ranges. The month is named on the left,
/// with a month back, today and a month forward on the right; `preview`
/// marks the days of the range in view.
#[allow(clippy::too_many_arguments)]
pub(crate) fn month_picker(
	label: String,
	selected: NaiveDate,
	preview: Vec<NaiveDate>,
	shows_today: bool,
	today: NaiveDate,
	first_day: FirstDayOfWeek,
	mut open: Signal<bool>,
	mut shown: Signal<NaiveDate>,
	pick: Pick,
) -> Element {
	let month = shown();
	let days = if open() {
		calendar::month_grid(month, first_day)
	} else {
		Vec::new()
	};
	let cells = days.into_iter().map(move |day| {
		let mut class = String::from("month-day");
		if day.month() != month.month() {
			class.push_str(" outside");
		}
		if preview.contains(&day) {
			class.push_str(" in-range");
		}
		if day == selected && preview.is_empty() {
			class.push_str(" selected");
		}
		if day == today {
			class.push_str(" today");
		}
		let number = day.day();
		let holidays = holidays::on(day);
		let holiday = holidays.clone().next();
		let label = holiday.map(|_| {
			let mut label = number.to_string();
			for holiday in holidays.clone() {
				use std::fmt::Write;
				let _ = write!(label, ", {}, {}", holiday.name, holiday.category);
			}
			label
		});
		if holiday.is_some() {
			class.push_str(" month-holiday");
		}
		rsx! {
			button {
				key: "{day}",
				class: "{class}",
				aria_label: label,
				onclick: move |_| {
					open.set(false);
					pick.pick(day, today);
				},
				if let Some(holiday) = holiday {
					span {
						class: "month-holiday-icon",
						aria_hidden: "true",
						style: "color: {css_color(holiday.color)}",
						dangerous_inner_html: holiday.svg,
					}
					span { class: "month-holiday-number", "{number}" }
					span { class: "month-holiday-tooltip", role: "tooltip", hidden: true,
						for holiday in holidays {
							span { key: "{holiday.name}",
								strong { "{holiday.name}" }
								small { "{holiday.category}" }
							}
						}
					}
				} else {
					"{number}"
				}
			}
		}
	});
	let picker = open().then(|| {
		let heading = calendar::month_heading(month);
		rsx! {
			Back { undo: move |()| open.set(false) }
			div { class: "month-dismiss", onclick: move |_| open.set(false) }
			div { class: "month-picker", role: "dialog", aria_label: "Choose a day",
				div { class: "month-head",
					span { class: "month-name", "{heading}" }
					button {
						class: "btn icon",
						title: "Previous month",
						aria_label: "Previous month",
						onclick: move |_| {
							if let Some(previous) = month.checked_sub_months(Months::new(1)) {
								shown.set(previous);
							}
						},
						{step_icon(Step::Back)}
					}
					button {
						class: "btn icon",
						title: "Today",
						aria_label: "Today",
						onclick: move |_| {
							open.set(false);
							pick.pick(today, today);
						},
						{step_icon(Step::Today)}
					}
					button {
						class: "btn icon",
						title: "Next month",
						aria_label: "Next month",
						onclick: move |_| {
							if let Some(next) = month.checked_add_months(Months::new(1)) {
								shown.set(next);

							}
						},
						{step_icon(Step::Forward)}
					}
				}
				div { class: "month-grid",
					for weekday in first_day.short_labels() {
						span { key: "{weekday}", class: "month-weekday", "{weekday}" }
					}
					{cells}
				}
			}
		}
	});

	rsx! {
		div { class: "month-anchor",
			button {
				class: if shows_today { "btn date-button today" } else if open() { "btn date-button primary" } else { "btn date-button" },
				aria_expanded: open().to_string(),
				onclick: move |_| {
					if !open() {
						shown.set(calendar::first_of_month(selected));
					}
					open.set(!open());
				},
				style: date_button_width(DateButton::Day),
				"{label}"
			}
			{picker}
		}
	}
}

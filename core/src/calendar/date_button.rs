//! The button that names the dates on screen and opens the month picker.
//!
//! It is as wide as the widest date it can show, so the buttons after it stay
//! where they are when the date changes.

use std::cell::RefCell;

use chrono::{Datelike, NaiveDate};

use super::{month_day_label, month_heading, month_long, month_short, weekday_month_day_label};

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const TEXT_WEIGHT: u16 = 400;

/// How a date button writes the dates on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateButton {
	/// "Thu, Jan 7"
	Day,
	/// "Jan 4 – Jan 10"
	Week,
	/// "1/4 – 1/10", for a narrow window.
	ShortWeek,
	/// "Jan 4 – Jan 17, 2027", with both years where they differ.
	TwoWeeks,
	/// "January 2027"
	Month,
	/// "Jan 7, 2027"
	Date,
}

impl DateButton {
	/// The button's text for `first` to `last`. Those that name one date use
	/// `first`.
	pub fn label(self, first: NaiveDate, last: NaiveDate) -> String {
		let dates = match self {
			Self::Day => weekday_month_day_label(first),
			Self::Week => format!("{} – {}", month_day_label(first), month_day_label(last)),
			Self::ShortWeek => {
				format!("{} – {}", first.format("%-m/%-d"), last.format("%-m/%-d"))
			}
			Self::TwoWeeks if first.year() == last.year() => {
				format!(
					"{} – {}, {}",
					month_day_label(first),
					month_day_label(last),
					last.year()
				)
			}
			Self::TwoWeeks => format!(
				"{}, {} – {}, {}",
				month_day_label(first),
				first.year(),
				month_day_label(last),
				last.year()
			),
			Self::Month => month_heading(first),
			Self::Date => format!("{}, {}", month_day_label(first), first.year()),
		};
		format!("{dates} ▾")
	}

	/// A text at least as wide as any [`label`](Self::label), for making room.
	/// It joins the widest of each part, so it need not be a real date.
	pub fn widest_label(self) -> String {
		thread_local! {
			static WIDEST: RefCell<Vec<(DateButton, String)>> = const { RefCell::new(Vec::new()) };
		}
		WIDEST.with_borrow_mut(|known| {
			if let Some((_, label)) = known.iter().find(|(button, _)| *button == self) {
				return label.clone();
			}
			let label = self.measure_widest();
			known.push((self, label.clone()));
			label
		})
	}

	fn measure_widest(self) -> String {
		let day = widest((1..=31).map(|day| day.to_string()));
		let month = || widest((1..=12).map(|month| month_short(month).to_owned()));
		let year = || widest((0..=9).map(|digit| digit.to_string())).repeat(4);
		let dates = match self {
			Self::Day => {
				let weekday = widest(WEEKDAYS.map(str::to_owned));
				format!("{weekday}, {} {day}", month())
			}
			Self::Week => format!("{0} {day} – {0} {day}", month()),
			Self::ShortWeek => {
				let month = widest((1..=12).map(|month| month.to_string()));
				format!("{month}/{day} – {month}/{day}")
			}
			// Two weeks only span two years from December to January.
			Self::TwoWeeks => format!("Dec {day}, {0} – Jan {day}, {0}", year()),
			Self::Month => {
				let month = widest((1..=12).map(|month| month_long(month).to_owned()));
				format!("{month} {}", year())
			}
			Self::Date => format!("{} {day}, {}", month(), year()),
		};
		format!("{dates} ▾")
	}

	/// The width of the widest text, in ems of the bundled font.
	pub fn width_in_ems(self) -> f32 {
		crate::fonts::text_width(&self.widest_label(), 1.0, TEXT_WEIGHT)
	}
}

fn widest(texts: impl IntoIterator<Item = String>) -> String {
	let width = |text: &String| crate::fonts::text_width(text, 1.0, TEXT_WEIGHT);
	texts
		.into_iter()
		.max_by(|a, b| width(a).total_cmp(&width(b)))
		.unwrap_or_default()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::Days;

	#[test]
	fn every_date_fits_in_the_room_made_for_it() {
		let start = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
		// A year has every date of the others. The weekdays need several, in
		// steps that still reach each of them.
		for (button, days, span, step) in [
			(DateButton::Day, 1, 365 * 7, 3),
			(DateButton::Week, 7, 365, 1),
			(DateButton::ShortWeek, 7, 365, 1),
			(DateButton::TwoWeeks, 14, 365, 1),
			(DateButton::Month, 1, 365, 28),
			(DateButton::Date, 1, 365, 1),
		] {
			let room = button.width_in_ems();
			for offset in (0..span).step_by(step) {
				let first = start + Days::new(offset);
				let label = button.label(first, first + Days::new(days - 1));
				let width = crate::fonts::text_width(&label, 1.0, TEXT_WEIGHT);
				assert!(width <= room + 0.01, "{label}: {width} in {room}");
			}
		}
	}

	#[test]
	fn dates_are_written_for_their_view() {
		let date = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
		let (first, last) = (date(2027, 1, 4), date(2027, 1, 10));
		for (button, label) in [
			(DateButton::Day, "Mon, Jan 4 ▾"),
			(DateButton::Week, "Jan 4 – Jan 10 ▾"),
			(DateButton::ShortWeek, "1/4 – 1/10 ▾"),
			(DateButton::TwoWeeks, "Jan 4 – Jan 10, 2027 ▾"),
			(DateButton::Month, "January 2027 ▾"),
			(DateButton::Date, "Jan 4, 2027 ▾"),
		] {
			assert_eq!(button.label(first, last), label);
		}
		assert_eq!(
			DateButton::TwoWeeks.label(date(2026, 12, 28), last),
			"Dec 28, 2026 – Jan 10, 2027 ▾"
		);
	}
}

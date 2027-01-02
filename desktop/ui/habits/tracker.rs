//! The habit tracker's own pages: the days, Home, statistics and preferences.

use chrono::{Datelike, Duration, NaiveDate};
use iced::widget::{Space, column, container, row, stack, text};
use iced::{Alignment, Element, Fill};

use super::{card, charts, day_button, icon_button, medium, msg, palette_color};
use crate::app::{CalendarMessage, Message, MonthPicker, State};
use crate::habits::Action;
use crate::ui::layout::Metrics;
use crate::ui::{button, controls, motion, page_tabs};
use zenosyne_core::calendar::{self, time_format};
use zenosyne_core::habits::{
	self as model,
	tracker::{self, Tab},
};
use zenosyne_core::quick_menu::Page;

pub(super) fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let tab = state.habits.tab;
	let title = if tab == Tab::Home {
		Page::Habits.day_title(state.calendar.day, today(state))
	} else {
		Page::Habits.tab_title(tab.label())
	};
	let title = controls::place_title(Page::Habits, title, None, metrics);
	let inset = metrics.padding;
	let mut page = column![controls::inset_right(title, inset)]
		.spacing(metrics.spacing)
		.width(Fill)
		.height(Fill);
	if tab == Tab::Home {
		page = page.push(controls::inset_right(days(state, metrics), inset));
	}
	if let Some(error) = &state.habits.error {
		page = page.push(text(error).size(metrics.label()).style(text::danger));
	}
	let content = match tab {
		Tab::Home => home(state, metrics),
		Tab::Statistics => statistics(state, metrics),
		Tab::Settings => preferences(state, metrics),
	};
	let room = controls::page_room(metrics).bottom(metrics.spacing);
	let scroll = controls::card_pane(content, room, None);
	let tabs = Tab::ALL.map(|item| page_tabs::Tab {
		label: item.label(),
		icon: item.icon(),
		active: item == tab,
		dot: false,
		message: Some(msg(Action::ChooseTab(item))),
	});
	let footer = row![
		page_tabs::strip(
			Vec::from(tabs),
			(metrics.size.width - 76.0 - 2.0 * inset).max(80.0)
		),
		icon_button(
			text("+").size(20).center().into(),
			"Add habit",
			msg(Action::New)
		),
	]
	.spacing(8)
	.align_y(Alignment::Center);
	let page = container(page.push(scroll).push(controls::inset_right(footer, inset)))
		.padding(controls::edge_padding(inset))
		.width(Fill)
		.height(Fill);
	if tab == Tab::Home && state.calendar.month_open {
		stack![
			page,
			crate::ui::calendar::month_overlay(state, MonthPicker::Panel, metrics)
		]
		.into()
	} else {
		page.into()
	}
}

fn control<'a>(label: impl Into<String>, metrics: &Metrics) -> button::Button<'a, Message> {
	button(text(label.into()).size(metrics.label())).style(controls::secondary)
}

fn today(state: &State) -> NaiveDate {
	calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour())
}

fn days<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let day = state.calendar.day;
	let today = today(state);
	let first = state.config.calendar.first_day_of_week;
	let start = first.week_start(day);
	let choose = |day| Message::Calendar(CalendarMessage::CalendarDaySelected(day));
	let days = row(first
		.short_labels()
		.into_iter()
		.enumerate()
		.map(|(offset, label)| {
			let date = start + Duration::days(offset as i64);
			button(
				column![
					text(label).size(metrics.label() - 3.0),
					text(date.day().to_string()).size(metrics.label()),
				]
				.align_x(Alignment::Center)
				.width(Fill),
			)
			.padding([4, 0])
			.width(Fill)
			.style(if date == day {
				controls::primary
			} else {
				controls::ghost
			})
			.on_press(choose(date))
			.into()
		}))
	.spacing(3);
	let month = control(format!("{} ▾", calendar::month_heading(day)), metrics).on_press(
		Message::Calendar(CalendarMessage::CalendarMonthToggled(MonthPicker::Panel)),
	);
	let toolbar = row![
		month,
		Space::new().width(Fill),
		control("‹", metrics).on_press(choose(day - Duration::weeks(1))),
		control("Today", metrics).on_press(choose(today)),
		control("›", metrics).on_press(choose(day + Duration::weeks(1))),
	]
	.spacing(3)
	.align_y(Alignment::Center);
	card(column![toolbar, days].spacing(7).into())
}

fn home<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let store = &state.habits;
	let day = state.calendar.day;
	let entries = tracker::planned(
		&store.library,
		day,
		state.config.calendar.day_start_hour(),
		&state.calendar.events,
		state.calendar.is_covered(day),
		store
			.series
			.iter()
			.map(|series| (series.id.as_str(), series.habit_id.as_deref())),
		&|id| store.computed(id),
	);
	if entries.is_empty() {
		return text(if store.library.habits.is_empty() {
			"No habits yet. Press + to add one."
		} else {
			"No habits to show for this day."
		})
		.size(metrics.label())
		.style(text::secondary)
		.into();
	}
	let mut rows = column![].width(Fill);
	for (index, entry) in entries.iter().enumerate() {
		let previous = index.checked_sub(1).map(|index| &entries[index]);
		if let Some(previous) = previous {
			rows = rows.push(Space::new().height(entry.gap_after(previous) as f32));
		}
		if previous.is_none_or(|previous| previous.part != entry.part) {
			rows = rows.push(
				container(text(entry.part.label()).size(metrics.label()).style(medium))
					.padding([4, 0]),
			);
		}
		let habit = entry.habit;
		let time = entry
			.time
			.map(|time| time_format::clock(time, state.config.appearance.time_format));
		let title = text(&habit.name).size(metrics.label() + 1.0);
		let open = button(title)
			.width(Fill)
			.style(controls::ghost)
			.on_press(msg(Action::Open(habit.id.clone())));
		let mark = day_button(
			habit,
			entry.record_day,
			tracker::status(store.computed(&habit.id), entry.record_day),
			42.0,
		);
		let record = controls::locked(
			container(row![stripe(habit.color), open, mark].align_y(Alignment::Center))
				.width(Fill)
				.style(controls::tracker_surface),
			store.writing.contains(&habit.id),
		);
		let record = motion::squash(record, state.motion.mark(&habit.id));
		// Only a habit with a time has one beside it.
		let time = time.map(|time| {
			text(time)
				.size(metrics.label() - 2.0)
				.style(medium)
				.width(metrics.label() * 4.8)
		});
		rows = rows.push(
			row![]
				.push(time)
				.push(record)
				.spacing(4)
				.align_y(Alignment::Center),
		);
	}
	rows.into()
}

/// The habit's own color at the start of its row.
fn stripe<'a>(color: u8) -> Element<'a, Message> {
	container(Space::new())
		.width(3)
		.height(24)
		.style(move |theme: &iced::Theme| iced::widget::container::Style {
			background: Some(palette_color(color, theme.extended_palette().is_dark).into()),
			border: iced::border::rounded(controls::RADIUS_MARK),
			..Default::default()
		})
		.into()
}

#[derive(Clone, PartialEq)]
struct AreaChoice {
	id: Option<u64>,
	name: String,
}

impl std::fmt::Display for AreaChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

fn statistics<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let store = &state.habits;
	let projects = &state.config.projects;
	let visible = tracker::statistics(&store.library, &|id| store.computed(id), store.today());
	let selected = store
		.statistics_area
		.filter(|id| projects.area(*id).is_some());
	let mut choices = vec![AreaChoice {
		id: None,
		name: "All life areas".to_owned(),
	}];
	choices.extend(
		projects
			.life_areas()
			.filter(|area| {
				selected == Some(area.id)
					|| visible
						.iter()
						.any(|habit| projects.habit_area(habit) == area.id)
			})
			.map(|area| AreaChoice {
				id: Some(area.id),
				name: area.name.clone(),
			}),
	);
	let choice = choices.iter().find(|area| area.id == selected).cloned();
	let groups: Vec<_> = tracker::groups(projects, &visible, selected).collect();
	let mut export = control("Export as CSV", metrics);
	if !groups.is_empty() {
		export = export.on_press(msg(Action::ExportStatistics));
	}
	let last = state.calendar.day.min(store.today());
	let days: Vec<_> = (0..7)
		.rev()
		.map(|back| last - Duration::days(back))
		.collect();
	let width = ((metrics.size.width - 2.0 * metrics.padding) / 9.0).clamp(16.0, 35.0);
	let mut body = column![
		row![
			controls::pick_list(choices, choice, |area| msg(Action::StatisticsArea(area.id)))
				.text_size(metrics.label()),
			export,
		]
		.spacing(6)
		.wrap()
		.vertical_spacing(6),
		text(format!("Seven days through {}", last.format("%b %-d")))
			.size(metrics.label() - 1.0)
			.style(medium),
	]
	.spacing(8)
	.width(Fill);
	if groups.is_empty() {
		body = body.push(
			text("No habits match this filter.")
				.size(metrics.label())
				.style(medium),
		);
	}
	for (area, habits) in groups {
		body = body.push(text(&area.name).size(metrics.label() + 2.0));
		for habit in habits {
			let computed = store.computed(&habit.id);
			let score = computed.map_or(0.0, |computed| computed.score(last));
			let name = row![
				charts::ring(score, habit.color, 18.0),
				text(&habit.name).size(metrics.label()),
				text(format!("{:.0}%", score * 100.0))
					.size(metrics.label() - 2.0)
					.style(medium),
			]
			.spacing(6)
			.align_y(Alignment::Center);
			let name = button(name)
				.width(Fill)
				.style(controls::ghost)
				.on_press(msg(Action::Open(habit.id.clone())));
			let marks = row(days
				.iter()
				.map(|&day| day_button(habit, day, tracker::status(computed, day), width)));
			let history: Element<'_, Message> = if metrics.size.width < 370.0 {
				column![name, container(marks).align_right(Fill)].into()
			} else {
				row![name, marks].align_y(Alignment::Center).into()
			};
			let history = controls::locked(
				container(history)
					.width(Fill)
					.style(controls::tracker_surface),
				store.writing.contains(&habit.id),
			);
			body = body.push(motion::squash(history, state.motion.mark(&habit.id)));
		}
	}
	body.into()
}

fn preferences<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let library = &state.habits.library;
	let mut export = control("Export all as CSV", metrics);
	if !library.habits.is_empty() {
		export = export.on_press(msg(Action::Export(None)));
	}
	column![
		card(
			column![
				text("Display").size(metrics.label() + 2.0),
				controls::checkbox(library.hide_archived)
					.label("Hide archived habits")
					.text_size(metrics.label())
					.on_toggle(|hide| msg(Action::HideArchived(hide))),
				controls::checkbox(library.hide_completed)
					.label("Hide completed in Today")
					.text_size(metrics.label())
					.on_toggle(|hide| msg(Action::HideCompleted(hide))),
				text("Order within groups")
					.size(metrics.label())
					.style(medium),
				row![
					controls::pick_list(model::SortKey::ALL, Some(library.sort), |key| msg(
						Action::Sort(key)
					))
					.text_size(metrics.label()),
					control(
						if library.reversed {
							"Reverse order ↓"
						} else {
							"Reverse order ↑"
						},
						metrics
					)
					.on_press_maybe(
						(library.sort != model::SortKey::Manual)
							.then_some(msg(Action::Sort(library.sort)))
					),
				]
				.spacing(6)
				.wrap()
				.vertical_spacing(6),
			]
			.spacing(8)
			.into()
		),
		distraction_habits(state, metrics),
		card(
			column![
				text("Habit records").size(metrics.label() + 2.0),
				text("Export scores, checkmarks, and recorded values for all habits.")
					.size(metrics.label())
					.style(medium),
				export,
			]
			.spacing(8)
			.into()
		),
	]
	.spacing(10)
	.width(Fill)
	.into()
}

#[derive(Clone, PartialEq)]
struct HabitChoice<'a> {
	id: &'a str,
	name: &'a str,
}

impl std::fmt::Display for HabitChoice<'_> {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.name)
	}
}

fn distraction_habits<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let library = &state.habits.library;
	let mut body = column![
		text("Distracting habits").size(metrics.label() + 2.0),
		text(
			"The Distracted button in a time block lists these habits and records the one you choose."
		)
		.size(metrics.label())
		.style(medium),
	]
	.spacing(8);
	for habit in library.distraction_habits() {
		let remove = control("Remove", metrics)
			.on_press(msg(Action::SetDistraction(habit.id.clone(), false)));
		let name = text(habit.name.as_str()).size(metrics.label());
		let entry: Element<'_, Message> = if metrics.breakpoint.is_compact() {
			column![name, remove].spacing(2.0).width(Fill).into()
		} else {
			row![name.width(Fill), remove]
				.spacing(metrics.spacing)
				.align_y(Alignment::Center)
				.into()
		};
		body = body.push(entry);
	}
	let available: Vec<_> = library
		.habits
		.iter()
		.filter(|habit| !habit.distraction && !habit.archived)
		.map(|habit| HabitChoice {
			id: &habit.id,
			name: &habit.name,
		})
		.collect();
	if !available.is_empty() {
		body = body.push(
			controls::pick_list(available, None::<HabitChoice<'_>>, |habit| {
				msg(Action::SetDistraction(habit.id.to_owned(), true))
			})
			.placeholder("Add a habit")
			.text_size(metrics.label())
			.width(Fill),
		);
	}
	card(body.into())
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced_test::{Simulator, core::Settings};

	#[test]
	fn the_title_says_which_tab_it_is_and_whether_the_day_is_today() {
		let mut state = State::blank();
		let now = today(&state);
		for (tab, day, title) in [
			(Tab::Home, now, "Today's Habits"),
			(Tab::Home, now - Duration::days(1), "Habits"),
			(Tab::Statistics, now, "Habits Statistics"),
			(Tab::Settings, now, "Habits Settings"),
		] {
			state.habits.tab = tab;
			state.calendar.day = day;
			for width in [200.0, 420.0] {
				let size = iced::Size::new(width, 900.0);
				let metrics = Metrics::of(size);
				let mut ui =
					Simulator::with_size(Settings::default(), size, view(&state, &metrics));
				let shown = ui.find(title).expect(title).bounds();
				assert!(shown.x + shown.width <= width, "{title} at {width}");
			}
		}
	}

	#[test]
	fn distraction_habits_are_listed_added_and_removed_in_habits_settings() {
		let mut state = State::blank();
		state.habits.tab = Tab::Settings;
		let mut phone = model::Habit::new("phone", "Check phone");
		phone.distraction = true;
		let mut old = model::Habit::new("old", "Archived distraction");
		old.distraction = true;
		old.archived = true;
		state.habits.library.habits = vec![phone, old, model::Habit::new("read", "Read a book")];

		for width in [200.0, 420.0, 900.0] {
			let size = iced::Size::new(width, 900.0);
			let metrics = Metrics::of(size);
			let mut ui = Simulator::with_size(Settings::default(), size, view(&state, &metrics));
			assert!(ui.find("Distracting habits").is_ok(), "{width}");
			assert!(ui.find("Check phone").is_ok(), "{width}");
			assert!(ui.find("Archived distraction").is_err(), "{width}");
			let remove = ui.find("Remove").unwrap().bounds();
			assert!(remove.x + remove.width <= width, "cut off at {width}");
			let _ = ui.click("Remove").unwrap();
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::Habits(Action::SetDistraction(id, false)) if id == "phone"
			)));
		}

		let _ = crate::habits::update(&mut state, Action::SetDistraction("read".into(), true));
		let _ = crate::habits::update(&mut state, Action::SetDistraction("phone".into(), false));
		let names: Vec<_> = state
			.habits
			.library
			.distraction_habits()
			.into_iter()
			.map(|habit| habit.name.as_str())
			.collect();
		assert_eq!(names, ["Read a book"]);
	}
}

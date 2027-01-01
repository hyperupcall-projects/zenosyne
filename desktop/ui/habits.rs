//! Habits tracker, statistics, and the habit editor and record dialog.

mod charts;
mod tracker;

use crate::ui::button;
use chrono::{Datelike, Duration, NaiveDate};
use iced::widget::{Space, canvas, column, container, mouse_area, radio, row, stack, text};
use iced::{Alignment, Color, Element, Fill, Font, Theme, font, mouse};

use crate::app::{EventMessage, FormField, Message, State};
use crate::habits::{
	Action, Bucket, FIRST_WEEKDAY, Form, FormAction, FrequencyKind, Habit, Icons, Kind, Log, Menu,
	Outcome, Series, Status,
};
use zenosyne_core::habits::{self as model, PALETTE_SIZE, palette_color};

use super::layout::Metrics;
use super::target_editor;
use charts::{CalendarChart, DayMark, FrequencyChart};
use zenosyne_core::habits::day_mark;
use zenosyne_core::metrics::Edit;

/// Room for Loop's habit screen, which is laid out for a phone.
pub const PANEL_WIDTH: f32 = 420.0;

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn msg(action: Action) -> Message {
	Message::Habits(action)
}

fn form_msg(action: FormAction) -> Message {
	Message::Habits(Action::Form(action))
}

fn colored(index: u8) -> impl Fn(&Theme) -> text::Style {
	move |theme: &Theme| text::Style {
		color: Some(palette_color(index, theme.extended_palette().is_dark)),
	}
}

fn medium(theme: &Theme) -> text::Style {
	text::Style {
		color: Some(
			theme
				.extended_palette()
				.background
				.base
				.text
				.scale_alpha(0.6),
		),
	}
}

// --------------------------------------------------------------------- list

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	if state.editor_window.is_none() && state.habit_panel_open() {
		return panel(state, metrics);
	}
	tracker::view(state, metrics)
}

fn weekday_name(day: NaiveDate) -> &'static str {
	WEEKDAYS[day.weekday().num_days_from_monday() as usize]
}

fn day_button<'a>(
	habit: &'a Habit,
	day: NaiveDate,
	status: Status,
	width: f32,
) -> Element<'a, Message> {
	let cell = button(
		canvas(DayMark {
			mark: day_mark::DayMark::of(habit, status, day),
			color: habit.color,
		})
		.width(Fill)
		.height(Fill),
	)
	.padding(0)
	.width(width)
	.height(44)
	.style(crate::ui::controls::ghost)
	.on_press(msg(Action::OpenDay(habit.id.clone(), day)));
	mouse_area(cell)
		.on_right_press(msg(Action::OpenDay(habit.id.clone(), day)))
		.into()
}

// -------------------------------------------------------------------- menus

fn menu_overlay<'a>(
	page: Element<'a, Message>,
	menu: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(msg(Action::CloseMenu));
	let width = (metrics.size.width - metrics.padding * 2.0).clamp(120.0, 210.0);
	let card = container(menu)
		.width(width)
		.padding(6)
		.style(crate::ui::controls::surface);
	let placed = container(iced::widget::opaque(card))
		.padding(iced::Padding {
			top: 40.0,
			right: metrics.padding,
			..iced::Padding::ZERO
		})
		.align_right(Fill);
	stack![page, dismiss, placed].into()
}

fn menu_item<'a>(
	label: impl Into<String>,
	action: Action,
	metrics: &Metrics,
) -> Element<'a, Message> {
	button(text(label.into()).size(metrics.label()))
		.width(Fill)
		.style(crate::ui::controls::ghost)
		.on_press(msg(action))
		.into()
}

/// The pane beside the list: the add and edit page, or a habit's page.
pub fn panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	if let Some(form) = &state.habits.form {
		return form_page(state, form, metrics);
	}
	let Some(habit) = state.habits.selected_habit() else {
		return Space::new().into();
	};
	habit_page(state, habit, metrics)
}

fn card<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
	container(content)
		.padding([12, 14])
		.width(Fill)
		.style(crate::ui::controls::tracker_surface)
		.into()
}

fn card_title<'a>(title: &'a str, color: u8, metrics: &Metrics) -> Element<'a, Message> {
	text(title)
		.size(metrics.label() + 3.0)
		.style(colored(color))
		.into()
}

/// A card title with Loop's period spinner beside it.
fn titled_spinner<'a>(
	title: &'a str,
	color: u8,
	options: &'static [Bucket],
	selected: Bucket,
	on_select: impl Fn(Bucket) -> Action + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	row![
		container(card_title(title, color, metrics)).width(Fill),
		crate::ui::controls::pick_list(options, Some(selected), move |bucket| msg(on_select(
			bucket
		)))
		.text_size(metrics.label()),
	]
	.align_y(Alignment::Center)
	.into()
}

fn signed_percent(value: f64) -> String {
	let percent = (value * 100.0).round() as i64;
	if percent > 0 {
		format!("+{percent}%")
	} else {
		format!("{percent}%")
	}
}

fn overview<'a>(state: &'a State, habit: &'a Habit, metrics: &Metrics) -> Element<'a, Message> {
	let today = state.habits.today();
	let computed = state.habits.computed(&habit.id);
	let score_on = |day| computed.map_or(0.0, |computed| computed.score(day));
	let now = score_on(today);
	let stat = |value: String, name: &'static str| {
		column![
			text(value)
				.size(metrics.label() + 2.0)
				.style(colored(habit.color)),
			text(name).size(metrics.label()).style(medium),
		]
		.width(Fill)
		.spacing(1)
	};
	card(
		column![
			card_title("Overview", habit.color, metrics),
			row![
				container(charts::ring(now, habit.color, 44.0)).padding(iced::Padding {
					right: 16.0,
					left: 6.0,
					..iced::Padding::ZERO
				}),
				stat(format!("{}%", (now * 100.0).round() as i64), "Score"),
				stat(
					signed_percent(now - score_on(today - Duration::days(30))),
					"Month"
				),
				stat(
					signed_percent(now - score_on(today - Duration::days(365))),
					"Year"
				),
				stat(
					model::format_amount(computed.map_or(0.0, |computed| computed.total())),
					"Total"
				),
			]
			.align_y(Alignment::Center),
		]
		.spacing(10)
		.into(),
	)
}

fn habit_page<'a>(state: &'a State, habit: &'a Habit, metrics: &Metrics) -> Element<'a, Message> {
	let store = &state.habits;
	let library = &store.library;
	let today = store.today();
	let color = habit.color;
	let empty = model::Computed::default();
	let computed = store.computed(&habit.id).unwrap_or(&empty);

	let score = charts::chart(
		charts::ScoreChart {
			series: model::score_series(computed, library.score_bucket, FIRST_WEEKDAY, today),
			bucket: library.score_bucket,
			color,
		},
		220.0,
	);
	let history = charts::chart(
		charts::HistoryChart {
			series: model::history_series(computed, library.history_bucket, FIRST_WEEKDAY, today),
			bucket: library.history_bucket,
			color,
			target: None,
		},
		200.0,
	);
	let calendar = charts::chart(
		CalendarChart {
			habit_id: habit.id.clone(),
			statuses: computed.clone(),
			color,
			today,
			first_weekday: FIRST_WEEKDAY,
			weekday_names: WEEKDAYS,
		},
		charts::CALENDAR_HEIGHT,
	);
	let frequency = charts::chart(
		FrequencyChart {
			computed: computed.clone(),
			color,
			today,
			weekday_names: WEEKDAYS,
			first_weekday: FIRST_WEEKDAY.num_days_from_monday() as usize,
		},
		charts::FREQUENCY_HEIGHT,
	);

	let streaks = computed.best_streaks(10);
	let streaks: Element<'a, Message> = if streaks.is_empty() {
		text("Nothing yet")
			.size(metrics.label())
			.style(text::secondary)
			.into()
	} else {
		let height = streaks.len() as f32 * charts::STREAK_ROW;
		charts::chart(charts::StreakChart { streaks, color }, height)
	};

	let mut subtitle = column![].spacing(4);
	if !habit.question.is_empty() {
		subtitle = subtitle.push(
			text(&habit.question)
				.size(metrics.label() + 2.0)
				.style(colored(color)),
		);
	}
	let mut goal = habit.goal_label();
	if habit.archived {
		goal.push_str(" · Archived");
	}
	subtitle = subtitle.push(
		row![
			canvas(GlyphIcon(Glyph::Calendar)).width(14).height(14),
			text(goal).size(metrics.label()).style(medium),
		]
		.spacing(6)
		.align_y(Alignment::Center),
	);
	if let Some(measure) = &habit.measure {
		subtitle = subtitle.push(
			text(measure.label(habit.kind))
				.size(metrics.label())
				.style(medium),
		);
	}
	if let Some(rule) = habit.rule_label() {
		subtitle = subtitle.push(
			text(format!("Marks itself: {rule}"))
				.size(metrics.label())
				.style(medium),
		);
	}
	if !habit.notes.is_empty() {
		subtitle = subtitle.push(text(&habit.notes).size(metrics.label()).style(medium));
	}
	let projects = &state.config.projects;
	let id = habit.id.clone();
	subtitle = subtitle
		.push(
			row![
				text("Life area").size(metrics.label()).style(medium),
				super::life::habit_area_picker(state, habit, metrics),
			]
			.spacing(8)
			.align_y(Alignment::Center),
		)
		.push(
			row![
				text("Life goal").size(metrics.label()).style(medium),
				super::life::goal_picker(
					projects,
					projects.habit_goal(habit),
					move |goal| Message::Life(crate::life::Action::HabitGoal(id.clone(), goal)),
					metrics,
				),
			]
			.spacing(8)
			.align_y(Alignment::Center),
		);
	let subtitle = container(subtitle)
		.padding([10, 16])
		.width(Fill)
		.style(crate::ui::controls::summary_surface);

	let mut cards = column![
		overview(state, habit, metrics),
		card(crate::ui::notes::section(
			state,
			crate::notes::habit_link(&habit.id, habit.name.clone()),
			metrics,
		)),
		card(
			column![
				titled_spinner(
					"Score",
					color,
					&Bucket::SCORE,
					library.score_bucket,
					Action::ScoreBucket,
					metrics,
				),
				score,
			]
			.spacing(8)
			.into(),
		),
		card(
			column![
				titled_spinner(
					"History",
					color,
					&Bucket::HISTORY,
					library.history_bucket,
					Action::HistoryBucket,
					metrics,
				),
				history,
			]
			.spacing(8)
			.into(),
		),
	]
	.spacing(3)
	.width(Fill);
	if let Some(measure) = &habit.measure {
		cards = cards.push(value_card(habit, measure, today, metrics));
	}
	cards = cards
		.push(card(
			column![card_title("Calendar", color, metrics), calendar]
				.spacing(8)
				.into(),
		))
		.push(card(
			column![card_title("Best streaks", color, metrics), streaks]
				.spacing(8)
				.into(),
		))
		.push(card(
			column![card_title("Frequency", color, metrics), frequency]
				.spacing(8)
				.into(),
		));
	// A habit to avoid has nothing to schedule.
	if habit.kind != Kind::No {
		cards = cards.push(events_card(state, habit, metrics));
	}

	let page = column![
		page_header(&habit.name, color, habit_actions(habit)),
		crate::ui::controls::scrollable(column![subtitle, cards].spacing(0)).height(Fill),
	]
	.width(Fill)
	.height(Fill);

	if store.menu == Some(Menu::Habit) {
		menu_overlay(page.into(), habit_menu(habit, metrics), metrics)
	} else {
		page.into()
	}
}

/// The numbers recorded for a habit, added up over the target's period, with the
/// target as a line across them.
fn value_card<'a>(
	habit: &'a Habit,
	measure: &'a model::Measure,
	today: NaiveDate,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let series = model::value_series(habit, FIRST_WEEKDAY, today);
	let chart: Element<'a, Message> = if series.is_empty() {
		text("Nothing yet")
			.size(metrics.label())
			.style(text::secondary)
			.into()
	} else {
		charts::chart(
			charts::HistoryChart {
				series,
				bucket: measure.bucket(),
				color: habit.color,
				target: measure.target,
			},
			200.0,
		)
	};
	card(
		column![card_title("Value", habit.color, metrics), chart]
			.spacing(8)
			.into(),
	)
}

/// Loop's colored bar: back, the name, then the actions.
fn page_header<'a>(
	title: &'a str,
	color: u8,
	actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
	let mut bar = row![
		container(
			text(title)
				.size(18)
				.font(Font {
					weight: font::Weight::Medium,
					..Font::DEFAULT
				})
				.wrapping(text::Wrapping::None)
				.color(Color::WHITE),
		)
		.width(Fill)
		.clip(true),
	]
	.spacing(8)
	.align_y(Alignment::Center);
	for action in actions {
		bar = bar.push(action);
	}
	bar = bar.push(
		button(text("Close").color(Color::WHITE))
			.padding([4, 6])
			.style(crate::ui::controls::ghost)
			.on_press(msg(Action::Close)),
	);
	container(bar)
		.padding([6, 8])
		.width(Fill)
		.style(move |theme: &Theme| container::Style {
			// Loop's dark theme keeps the bar black, as a pale color would
			// leave its white text unreadable.
			background: Some(
				if theme.extended_palette().is_dark {
					Color::BLACK
				} else {
					palette_color(color, false)
				}
				.into(),
			),
			..Default::default()
		})
		.into()
}

fn habit_actions<'a>(habit: &'a Habit) -> Vec<Element<'a, Message>> {
	vec![
		header_button(
			Glyph::Pencil,
			"Edit",
			msg(Action::EditHabit(habit.id.clone())),
			habit.color,
		),
		header_button(
			Glyph::Dots,
			"More",
			msg(Action::Menu(Menu::Habit)),
			habit.color,
		),
	]
}

fn habit_menu<'a>(habit: &'a Habit, metrics: &Metrics) -> Element<'a, Message> {
	column![
		menu_item(
			if habit.archived {
				"Unarchive"
			} else {
				"Archive"
			},
			Action::ToggleArchived(habit.id.clone()),
			metrics,
		),
		menu_item(
			"Export as CSV",
			Action::Export(Some(habit.id.clone())),
			metrics,
		),
		menu_item("Delete", Action::DeleteRequested(habit.id.clone()), metrics),
	]
	.spacing(2)
	.into()
}

/// An unlinked event, offered for connecting to the open habit.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EventChoice {
	id: String,
	label: String,
}

impl std::fmt::Display for EventChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.label)
	}
}

/// The habit events that count towards this habit. This part has no counterpart
/// in Loop, and is what ties a habit to the calendar.
fn events_card<'a>(state: &'a State, habit: &'a Habit, metrics: &Metrics) -> Element<'a, Message> {
	let store = &state.habits;
	let mut body = column![card_title("Calendar events", habit.color, metrics)]
		.spacing(8)
		.width(Fill);
	let events = store.events_of(&habit.id);
	if events.is_empty() {
		body = body.push(
			text("Nothing on the calendar yet. Doing the habit is tracked either way.")
				.size(metrics.label())
				.style(text::secondary),
		);
	}
	for series in events {
		body = body.push(event_row(state, series, metrics));
	}

	let mut add = crate::ui::controls::quiet_button(text("Add event").size(metrics.label()));
	if state.calendar.is_signed_in() && !store.busy {
		add = add.on_press(msg(Action::AddEvent(habit.id.clone())));
	}
	let mut show =
		crate::ui::controls::quiet_button(text("Show on calendar").size(metrics.label()));
	if !store.events_of(&habit.id).is_empty() {
		show = show.on_press(msg(Action::ShowOnCalendar(habit.id.clone())));
	}
	body = body.push(row![add, show].spacing(6));

	let choices: Vec<EventChoice> = store
		.unlinked_events()
		.into_iter()
		.map(|series| EventChoice {
			id: series.id.clone(),
			label: format!("{} · {}", series.title, series.recurrence_label()),
		})
		.collect();
	if !choices.is_empty() {
		let habit_id = habit.id.clone();
		body = body.push(
			crate::ui::controls::pick_list(choices, None::<EventChoice>, move |choice| {
				msg(Action::LinkEvent(choice.id, habit_id.clone()))
			})
			.placeholder("Connect an existing event…")
			.text_size(metrics.label())
			.width(Fill),
		);
	}
	if !state.calendar.is_signed_in() {
		body = body.push(
			text("Connect Google Calendar in Settings to add events.")
				.size(metrics.label() - 1.0)
				.style(text::secondary),
		);
	}
	card(body.into())
}

fn event_row<'a>(state: &'a State, series: &'a Series, metrics: &Metrics) -> Element<'a, Message> {
	let format = state.config.appearance.time_format;
	let busy = state.habits.busy;
	let font = crate::ui::controls::pending_font(
		iced::Font::DEFAULT,
		state.habits.writing.contains(&series.id),
	);
	let mut edit =
		crate::ui::controls::quiet_button(text("Edit").size(metrics.label())).padding([2, 6]);
	let mut unlink =
		crate::ui::controls::quiet_button(text("Disconnect").size(metrics.label())).padding([2, 6]);
	if !busy {
		edit = edit.on_press(msg(Action::EditEvent(series.id.clone())));
		unlink = unlink.on_press(msg(Action::UnlinkEvent(series.id.clone())));
	}
	crate::ui::controls::locked(
		column![
			row![
				super::calendar::color_circle(series.color(&state.config.calendar)),
				text(&series.title)
					.size(metrics.label())
					.font(font)
					.width(Fill),
				edit,
				unlink,
			]
			.spacing(6)
			.align_y(Alignment::Center),
			text(format!(
				"{} · {}",
				series.recurrence_label(),
				crate::calendar::time_format::range(series.start, series.end, format),
			))
			.size(metrics.label() - 1.0)
			.font(font)
			.style(text::secondary),
		]
		.spacing(2),
		state.habits.writing.contains(&series.id),
	)
}

// --------------------------------------------------------- add and edit page

fn field_label<'a>(name: &'a str, metrics: &Metrics) -> Element<'a, Message> {
	text(name).size(metrics.label() - 1.0).style(medium).into()
}

fn number_input<'a>(
	value: &'a str,
	on_input: impl Fn(String) -> FormAction + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	crate::ui::controls::text_input("", value)
		.on_input(move |value| form_msg(on_input(value)))
		.size(metrics.label())
		.width(46)
		.into()
}

fn frequency_section<'a>(form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let choice = |kind: FrequencyKind, label: String| {
		radio(label, kind, Some(form.kind), |kind| {
			form_msg(FormAction::Kind(kind))
		})
		.text_size(metrics.label())
		.size(15)
	};
	let bare = |kind: FrequencyKind| {
		radio("", kind, Some(form.kind), |kind| {
			form_msg(FormAction::Kind(kind))
		})
		.size(15)
		.spacing(0)
	};
	let words = |words: &'static str| text(words).size(metrics.label());

	let weekdays = {
		let mut days = row![].spacing(2);
		for (index, name) in WEEKDAYS.iter().enumerate() {
			let on = form.weekdays[index];
			days = days.push(
				button(text(*name).size(metrics.label() - 2.0).center())
					.padding([3, 5])
					.style(move |theme: &Theme, status| {
						if on {
							crate::ui::controls::primary(theme, status)
						} else {
							crate::ui::controls::secondary(theme, status)
						}
					})
					.on_press(form_msg(FormAction::Weekday(index))),
			);
		}
		days
	};

	column![
		choice(FrequencyKind::EveryDay, "Every day".to_owned()),
		row![
			bare(FrequencyKind::TimesPerDay),
			number_input(&form.per_day, FormAction::PerDay, metrics),
			words("times per day"),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		row![
			bare(FrequencyKind::EveryXDays),
			words("Every"),
			number_input(&form.every_days, FormAction::EveryDays, metrics),
			words("days"),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		row![
			bare(FrequencyKind::TimesPerWeek),
			number_input(&form.per_week, FormAction::PerWeek, metrics),
			words("times per week"),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		row![
			bare(FrequencyKind::TimesPerMonth),
			number_input(&form.per_month, FormAction::PerMonth, metrics),
			words("times per month"),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		row![
			bare(FrequencyKind::TimesInDays),
			number_input(&form.in_times, FormAction::InTimes, metrics),
			words("times in"),
			number_input(&form.in_days, FormAction::InDays, metrics),
			words("days"),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		choice(FrequencyKind::Weekdays, "On these days".to_owned()),
		weekdays,
	]
	.spacing(6)
	.into()
}

/// "Did it" or "Avoided it", which a habit keeps once it is created.
fn kind_section<'a>(form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let locked = form.id.is_some();
	let mut buttons = row![].spacing(4);
	for kind in [Kind::Yes, Kind::No] {
		let on = form.habit_kind == kind;
		let mut choice = button(
			text(kind.label())
				.size(metrics.label())
				.center()
				.width(Fill),
		)
		.width(Fill)
		.style(move |theme: &Theme, status| {
			if on {
				crate::ui::controls::primary(theme, status)
			} else {
				crate::ui::controls::secondary(theme, status)
			}
		});
		if !locked {
			choice = choice.on_press(form_msg(FormAction::HabitKind(kind)));
		}
		buttons = buttons.push(choice);
	}
	let hint = match form.habit_kind {
		Kind::Yes => "Tick it off when you do it. Doing it again that day counts the same.",
		Kind::No => "Something to avoid. Every day you don't do it counts as a success.",
	};
	column![
		field_label("Type", metrics),
		buttons,
		text(hint).size(metrics.label() - 2.0).style(medium),
	]
	.spacing(4)
	.into()
}

/// How often it is meant to happen. A habit to avoid is meant to never happen.
fn goal_section<'a>(form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	match form.habit_kind {
		Kind::Yes => column![
			field_label("Frequency", metrics),
			frequency_section(form, metrics)
		]
		.spacing(6)
		.into(),
		Kind::No => Space::new().into(),
	}
}

/// A number to record each day, on either type of habit.
fn measure_section<'a>(form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let hint = match form.habit_kind {
		Kind::Yes => {
			"Record a number each day, such as miles run. The target is what you aim to reach, and it is drawn on the Value chart. The number does not change the score."
		}
		Kind::No => {
			"Record a number each day, such as how many you had. The target is the most you aim to stay under, and it is drawn on the Value chart. The number does not change the score."
		}
	};
	let mut section = column![
		crate::ui::controls::toggler(form.measured)
			.label("Track a value")
			.text_size(metrics.label())
			.on_toggle(|value| form_msg(FormAction::Measured(value))),
		text(hint).size(metrics.label() - 2.0).style(medium),
	]
	.spacing(2);
	if form.measured {
		let period = |days: u32, label: &'static str| {
			radio(label, days, Some(form.target_days), |days| {
				form_msg(FormAction::TargetDays(days))
			})
			.text_size(metrics.label())
			.size(15)
		};
		section = section.push(
			column![
				row![
					column![
						field_label("Target", metrics),
						crate::ui::controls::text_input("(Optional)", &form.target)
							.on_input(|value| form_msg(FormAction::Target(value)))
							.size(metrics.label()),
					]
					.spacing(3)
					.width(Fill),
					column![
						field_label("Unit", metrics),
						crate::ui::controls::text_input("e.g. miles", &form.unit)
							.on_input(|value| form_msg(FormAction::Unit(value)))
							.size(metrics.label()),
					]
					.spacing(3)
					.width(Fill),
				]
				.spacing(8),
				row![
					period(1, "Per day"),
					period(7, "Per week"),
					period(30, "Per month"),
				]
				.spacing(16),
			]
			.spacing(8)
			.padding(iced::Padding {
				top: 6.0,
				..iced::Padding::ZERO
			}),
		);
	}
	section.into()
}

/// Which icons the list draws this habit's days with, with a sample of each.
fn icons_section<'a>(form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let mut buttons = row![].spacing(4);
	for (icons, label) in [(Icons::Symbols, "Symbols"), (Icons::Faces, "Faces")] {
		let on = form.icons == icons;
		buttons = buttons.push(
			button(text(label).size(metrics.label()).center().width(Fill))
				.width(Fill)
				.on_press(form_msg(FormAction::Icons(icons)))
				.style(move |theme: &Theme, status| {
					if on {
						crate::ui::controls::primary(theme, status)
					} else {
						crate::ui::controls::secondary(theme, status)
					}
				}),
		);
	}
	let mut samples = row![].spacing(4);
	for status in [Status::Yes, Status::No, Status::Skip] {
		samples = samples.push(
			canvas(DayMark {
				mark: day_mark::DayMark::sample(status, form.icons),
				color: form.color,
			})
			.width(32)
			.height(32),
		);
	}
	column![field_label("Icons", metrics), buttons, samples]
		.spacing(4)
		.into()
}

fn color_section<'a>(selected: u8) -> Element<'a, Message> {
	let mut swatches = row![].spacing(4);
	for index in 0..PALETTE_SIZE {
		let on = index == selected;
		swatches = swatches.push(
			button(Space::new().width(22).height(22))
				.padding(0)
				.style(move |theme: &Theme, _status| {
					let palette = theme.extended_palette();
					button::Style {
						background: Some(palette_color(index, palette.is_dark).into()),
						border: iced::Border {
							color: if on {
								palette.background.base.text
							} else {
								Color::TRANSPARENT
							},
							width: 2.0,
							radius: crate::ui::controls::RADIUS_ROUND.into(),
						},
						..Default::default()
					}
				})
				.on_press(form_msg(FormAction::Color(index))),
		);
	}
	swatches.wrap().vertical_spacing(4).into()
}

/// Which list of metrics is the habit form's.
const RULE_KEY: &str = "habit-form";

/// A number that marks the habit's days by itself, if one does.
fn rule_section<'a>(state: &'a State, form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let mut section = column![
		crate::ui::controls::toggler(form.ruled)
			.label("Mark it by a number")
			.text_size(metrics.label())
			.on_toggle(|value| form_msg(FormAction::Ruled(value))),
		text(form.rule_hint())
			.size(metrics.label() - 2.0)
			.style(medium),
	]
	.spacing(4);
	if !form.ruled {
		return section.into();
	}
	let target = form.rule.target();
	let name = (!target.metric.is_empty()).then(|| {
		form.rule
			.metric()
			.or_else(|| state.metrics.metric(&target.metric))
			.map_or_else(
				|| "No longer available".to_owned(),
				|metric| metric.name.clone(),
			)
	});
	let choose = crate::metrics::Choose::new(|metric| {
		form_msg(FormAction::Rule(Edit::Metric(Box::new(metric))))
	});
	section = section
		.push(target_editor::metric_field(RULE_KEY, name, choose, metrics))
		.push(target_editor::metric_list(state, RULE_KEY, metrics));
	if target.metric.is_empty() {
		return section.into();
	}
	let on = |edit| form_msg(FormAction::Rule(edit));
	section
		.push(target_editor::rule_row(&form.rule, on, metrics))
		.push(target_editor::window_row(
			&form.rule,
			&zenosyne_core::metrics::habits::WINDOWS,
			on,
			metrics,
		))
		.push(
			crate::ui::controls::checkbox(form.rule_past)
				.label("Also mark the days before today")
				.text_size(metrics.label())
				.on_toggle(|value| form_msg(FormAction::RulePast(value))),
		)
		.push(target_editor::missing(&form.rule, metrics))
		.into()
}

fn form_page<'a>(state: &'a State, form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let toggle =
		|value: bool, label: &'static str, hint: &'static str, on: fn(bool) -> FormAction| {
			column![
				crate::ui::controls::toggler(value)
					.label(label)
					.text_size(metrics.label())
					.on_toggle(move |value| form_msg(on(value))),
				text(hint).size(metrics.label() - 2.0).style(medium),
			]
			.spacing(2)
		};
	let mut fields = column![
        kind_section(form, metrics),
        column![
            field_label("Name", metrics),
            crate::ui::controls::text_input("e.g. Exercise", &form.name)
                .id(crate::habits::NAME_FIELD)
                .on_input(|value| form_msg(FormAction::Name(value)))
                .on_submit(msg(Action::SaveForm))
                .size(metrics.label()),
        ]
        .spacing(3),
        column![
            field_label("Question", metrics),
            crate::ui::controls::text_input("e.g. Did you exercise today?", &form.question)
                .on_input(|value| form_msg(FormAction::Question(value)))
                .on_submit(msg(Action::SaveForm))
                .size(metrics.label()),
        ]
        .spacing(3),
        column![
            field_label("Life goal", metrics),
            super::life::goal_picker(
                &state.config.projects,
                form.life_goal.or_else(|| {
                    state.habits.library.habit(form.id.as_deref()?)
                        .and_then(|habit| state.config.projects.habit_goal(habit))
                }),
                |goal| form_msg(FormAction::LifeGoal(goal)),
                metrics,
            ),
        ].spacing(3),
        column![field_label("Color", metrics), color_section(form.color)].spacing(3),
        icons_section(form, metrics),
        goal_section(form, metrics),
        measure_section(form, metrics),
        rule_section(state, form, metrics),
        toggle(
            form.skip_days,
            "Enable skip days",
            "Adds \"Skipped\" to each day's choices. Skipped days pause the score and keep the streak going, for when the habit could not be done.",
            FormAction::SkipDays,
        ),
        toggle(
            form.question_marks,
            "Show question mark for missing data",
            "Days with nothing recorded show a question mark rather than a cross, and on a habit to do, each day's choices add \"Not sure\" to return it to having no data.",
            FormAction::QuestionMarks,
        ),
        column![
            field_label("Notes", metrics),
            crate::ui::controls::text_editor_with_history(&state.form_editors.habit_notes, |action| Message::Event(EventMessage::FormEdited(
                    FormField::HabitNotes,
                    action,
                )))
                .placeholder("(Optional)")
                .size(metrics.label())
                .height(100)
                .padding(8),
        ]
        .spacing(3),
    ]
    .spacing(metrics.spacing * 2.0)
    .width(Fill);
	if let Some(error) = &form.error {
		fields = fields.push(
			text(error.clone())
				.size(metrics.label())
				.style(text::danger),
		);
	}

	let color = form.color;
	let title = if form.id.is_some() {
		"Edit habit"
	} else {
		"Create habit"
	};
	column![
		page_header(
			title,
			color,
			vec![
				super::pane_actions::menu(
					state,
					crate::app::PaneMenu::HabitForm,
					metrics,
					[super::pane_actions::copy("Copy name", &form.name)],
				),
				button(text("Save").size(metrics.label()).color(Color::WHITE))
					.style(crate::ui::controls::ghost)
					.on_press(msg(Action::SaveForm))
					.into(),
			],
		),
		crate::ui::controls::scroll_pane(fields, 14).height(Fill),
	]
	.width(Fill)
	.height(Fill)
	.into()
}

// ------------------------------------------------------------------- dialogs

/// Everything a day can record, opened by a click on any of its marks. Nothing
/// changes until it is saved.
pub fn day_dialog<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(dialog) = &state.habits.day_dialog else {
		return Space::new().into();
	};
	let Some(habit) = state.habits.library.habit(&dialog.habit_id) else {
		return Space::new().into();
	};
	let question = if !habit.question.is_empty() {
		habit.question.as_str()
	} else {
		match habit.kind {
			Kind::Yes => "Did you do it?",
			Kind::No => "Did you avoid it?",
		}
	};

	let counted = |label: &str, count: usize| {
		if count > 0 {
			format!("{label} · {count}")
		} else {
			label.to_owned()
		}
	};
	let (good, bad) = match habit.kind {
		Kind::Yes => (
			("Did it".to_owned(), Outcome::Done),
			("Didn't".to_owned(), Outcome::NotDone),
		),
		Kind::No => (
			(
				counted("Avoided it", dialog.resisted.len()),
				Outcome::NotDone,
			),
			(counted("Slipped", dialog.happened.len()), Outcome::Done),
		),
	};
	let mut choices = vec![good, bad];
	if habit.skip_days {
		choices.push(("Skipped".to_owned(), Outcome::Skipped));
	}
	// A habit to avoid is answered by its logs, so it has no "Not sure".
	if habit.rule.is_some() {
		choices.push(("By its number".to_owned(), Outcome::Unanswered));
	} else if habit.question_marks && habit.kind == Kind::Yes {
		choices.push(("Not sure".to_owned(), Outcome::Unanswered));
	}
	let mut outcomes = row![].spacing(4);
	for (label, outcome) in choices {
		// On a habit to avoid, "Avoided it" and "Slipped" pick which log shows.
		let on = if dialog.avoid && matches!(outcome, Outcome::Done | Outcome::NotDone) {
			dialog.view == outcome
				&& !matches!(dialog.outcome, Outcome::Skipped | Outcome::Unanswered)
		} else {
			dialog.outcome == outcome
		};
		outcomes = outcomes.push(
			button(text(label).size(metrics.label() - 1.0).center().width(Fill))
				.width(Fill)
				.padding([5, 2])
				.on_press(msg(Action::DayOutcome(outcome)))
				.style(move |theme: &Theme, status| {
					if on {
						crate::ui::controls::primary(theme, status)
					} else {
						crate::ui::controls::secondary(theme, status)
					}
				}),
		);
	}

	let mut body = column![
		text(format!(
			"{} · {} {}",
			habit.name,
			weekday_name(dialog.day),
			dialog.day.format("%b %-d")
		))
		.size(metrics.label() + 1.0),
		text(question).size(metrics.label() - 1.0).style(medium),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	if let Some(note) = habit.rule_note(dialog.day) {
		body = body.push(text(note).size(metrics.label() - 2.0).style(medium));
	}
	if let Some(measure) = habit
		.measure
		.as_ref()
		.filter(|measure| measure.target.is_some())
	{
		body = body.push(
			text(format!("Target: {}", measure.label(habit.kind)))
				.size(metrics.label() - 2.0)
				.style(medium),
		);
	}
	body = body.push(outcomes);

	let unit = habit.measure.as_ref().map(|measure| measure.unit.as_str());
	if dialog.shows_happened() {
		let add = if habit.kind == Kind::Yes && dialog.goal > 1 {
			format!("Add entry ({} of {})", dialog.times(), dialog.goal)
		} else {
			"Add entry".to_owned()
		};
		body = body.push(day_log(dialog, Log::Happened, add, unit, metrics));
	} else if dialog.avoid && dialog.outcome != Outcome::Skipped {
		body = body.push(day_log(
			dialog,
			Log::Resisted,
			"Add entry".to_owned(),
			unit,
			metrics,
		));
	}
	// Not having done a habit to do leaves nothing to measure.
	let didnt = habit.kind == Kind::Yes && dialog.outcome == Outcome::NotDone;
	if let Some(measure) = habit.measure.as_ref().filter(|_| !didnt) {
		// A habit to avoid records amounts on its entries alone.
		let field = if dialog.avoid && (!dialog.shows_happened() || dialog.happened.is_empty()) {
			column![]
		} else if dialog.happened.is_empty() || dialog.outcome != Outcome::Done {
			let unit = if measure.unit.is_empty() {
				"Value".to_owned()
			} else {
				format!("Value in {}", measure.unit)
			};
			column![
				text(unit).size(metrics.label() - 1.0).style(medium),
				crate::ui::controls::text_input("None", &dialog.value)
					.id(crate::habits::DAY_FIELD)
					.on_input(|value| msg(Action::DayValue(value)))
					.on_submit(msg(Action::SaveDay))
					.size(metrics.label()),
			]
			.spacing(3)
		} else if dialog.shows_happened()
			&& let Some(total) = dialog.logged_total()
		{
			// The day's value is what its entries add up to.
			column![
				text(format!(
					"Total: {} {}",
					zenosyne_core::habits::format_amount(total),
					measure.unit
				))
				.size(metrics.label() - 1.0)
				.style(medium)
			]
		} else {
			column![]
		};
		body = body.push(field);
	}
	if let Some(error) = &dialog.error {
		body = body.push(
			text(error.clone())
				.size(metrics.label() - 1.0)
				.style(text::danger),
		);
	}
	body = body.push(
		row![
			Space::new().width(Fill),
			button(text("Cancel").size(metrics.label()).center())
				.on_press(msg(Action::CloseDay))
				.style(crate::ui::controls::secondary),
			button(text("Save").size(metrics.label()).center())
				.on_press(msg(Action::SaveDay))
				.style(crate::ui::controls::primary),
		]
		.spacing(6),
	);
	let card = container(body)
		.padding(16)
		.width(Fill)
		.max_width(340)
		.style(crate::ui::controls::surface);
	overlay(card.into(), msg(Action::CloseDay))
}

/// One of the day dialog's logs: a button that logs an entry at the current
/// time, and each entry with its time, its amount when `unit` is given, and an
/// X to remove it, and a comment under them. All can be changed in place.
fn day_log<'a>(
	dialog: &'a crate::habits::DayDialog,
	log: Log,
	add: String,
	unit: Option<&'a str>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	// Wider than the gap within an entry, so each entry reads as one.
	let mut entries = column![].spacing(12);
	for (index, entry) in dialog.log(log).iter().enumerate() {
		let mut line = row![
			crate::ui::controls::text_input("No time recorded", &entry.time)
				.on_input(move |time| msg(Action::LogTime(log, index, time)))
				.on_submit(msg(Action::SaveDay))
				.size(metrics.label() - 1.0)
				.padding([3, 6])
				.width(if unit.is_some() {
					iced::Length::Fixed(96.0)
				} else {
					Fill
				}),
		]
		.spacing(6)
		.align_y(Alignment::Center);
		if let Some(unit) = unit {
			line = line.push(text("for").size(metrics.label() - 1.0).style(medium));
			line = line.push(
				crate::ui::controls::text_input("0", &entry.amount)
					.on_input(move |amount| msg(Action::LogAmount(log, index, amount)))
					.on_submit(msg(Action::SaveDay))
					.size(metrics.label() - 1.0)
					.padding([3, 6])
					.width(56),
			);
			line = line.push(
				text(if unit.is_empty() { "" } else { unit })
					.size(metrics.label() - 1.0)
					.style(medium)
					.width(Fill),
			);
		}
		line = line.push(
			button(text("×").size(metrics.label()).center().width(Fill))
				.padding(0)
				.width(24)
				.style(crate::ui::controls::ghost)
				.on_press(msg(Action::LogRemove(log, index))),
		);
		// Under the time and amount, lined up with them rather than the X.
		let note = container(
			crate::ui::controls::text_input("Comment", &entry.note)
				.on_input(move |note| msg(Action::LogNote(log, index, note)))
				.on_submit(msg(Action::SaveDay))
				.size(metrics.label() - 1.0)
				.padding([3, 6]),
		)
		.padding(iced::Padding {
			right: 30.0,
			..Default::default()
		});
		entries = entries.push(column![line, note].spacing(4));
	}
	column![
		crate::ui::controls::quiet_button(
			text(format!("+ {add}"))
				.size(metrics.label() - 1.0)
				.width(Fill),
		)
		.width(Fill)
		.padding([4, 8])
		.on_press(msg(Action::LogAdd(log))),
		container(crate::ui::controls::scrollable(entries)).max_height(300),
	]
	.spacing(6)
	.into()
}

/// The "are you sure" prompt for deleting a habit and its record.
pub fn delete_confirmation<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(id) = state.habits.confirm_delete.as_deref() else {
		return Space::new().into();
	};
	let Some(habit) = state.habits.library.habit(id) else {
		return Space::new().into();
	};

	let mut delete = button(text("Delete").size(metrics.label()).center().width(Fill))
		.width(Fill)
		.style(crate::ui::controls::danger);
	if !state.habits.busy {
		delete = delete.on_press(msg(Action::DeleteConfirmed(id.to_owned())));
	}
	let buttons = row![
		button(text("Cancel").size(metrics.label()).center().width(Fill))
			.width(Fill)
			.on_press(msg(Action::DeleteCancelled))
			.style(crate::ui::controls::secondary),
		delete,
	]
	.spacing(metrics.spacing)
	.width(Fill);

	let mut body = column![
		text("Delete this habit?").size(crate::ui::controls::popup_title_size(metrics)),
		text(&habit.name)
			.size(metrics.label())
			.style(text::secondary),
		text("Its whole record is removed. Archive it instead to keep the record.")
			.size(metrics.label() - 1.0)
			.style(text::secondary),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	let events = state.habits.events_of(id).len();
	if events > 0 {
		body = body.push(
			crate::ui::controls::checkbox(state.habits.delete_events)
				.label(if events == 1 {
					"Also delete its event from Google Calendar".to_owned()
				} else {
					format!("Also delete its {events} events from Google Calendar")
				})
				.text_size(metrics.label() - 1.0)
				.on_toggle(|delete| msg(Action::DeleteEventsToggled(delete))),
		);
	}
	let card = container(body.push(buttons))
		.padding(16)
		.width(Fill)
		.max_width(360)
		.style(crate::ui::controls::surface);

	overlay(card.into(), msg(Action::DeleteCancelled))
}

/// A dimmed backdrop that dismisses on a click, with `card` centred over it.
fn overlay<'a>(card: Element<'a, Message>, dismiss: Message) -> Element<'a, Message> {
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(dismiss)
		.on_scroll(|_| Message::Ignored);
	let foreground = container(
		mouse_area(card)
			.on_press(Message::Ignored)
			.on_scroll(|_| Message::Ignored),
	)
	.padding(16)
	.center_x(Fill)
	.center_y(Fill);
	stack![backdrop, foreground].into()
}

// --------------------------------------------------------------------- icons

/// Line icons, drawn so they do not depend on the fonts installed.
#[derive(Debug, Clone, Copy)]
enum Glyph {
	Pencil,
	Dots,
	Calendar,
}

struct GlyphIcon(Glyph);

/// `tint` overrides the theme's text color, for the colored header bar.
struct TintedIcon(Glyph, Color);

fn draw_glyph(
	glyph: Glyph,
	color: Color,
	renderer: &iced::Renderer,
	bounds: iced::Rectangle,
) -> Vec<canvas::Geometry> {
	use canvas::{Frame, LineCap, LineJoin, Path, Stroke};
	use iced::Point;
	let mut frame = Frame::new(renderer, bounds.size());
	let s = bounds.width.min(bounds.height) / 16.0;
	let p = |x: f32, y: f32| Point::new(x * s, y * s);
	let stroke = Stroke {
		style: canvas::Style::Solid(color),
		width: 1.6 * s,
		line_cap: LineCap::Round,
		line_join: LineJoin::Round,
		..Default::default()
	};
	let lines = |frame: &mut Frame, points: &[(f32, f32)]| {
		let shape = Path::new(|builder| {
			for (index, (x, y)) in points.iter().enumerate() {
				if index == 0 {
					builder.move_to(p(*x, *y));
				} else {
					builder.line_to(p(*x, *y));
				}
			}
		});
		frame.stroke(&shape, stroke);
	};
	match glyph {
		Glyph::Pencil => {
			lines(
				&mut frame,
				&[
					(2.5, 13.5),
					(3.0, 10.5),
					(10.5, 3.0),
					(13.0, 5.5),
					(5.5, 13.0),
					(2.5, 13.5),
				],
			);
		}
		Glyph::Dots => {
			for y in [3.5, 8.0, 12.5] {
				frame.fill(&Path::circle(p(8.0, y), 1.5 * s), color);
			}
		}
		Glyph::Calendar => {
			frame.fill(
				&Path::rounded_rectangle(
					p(2.0, 3.0),
					iced::Size::new(12.0 * s, 11.0 * s),
					(1.5 * s).into(),
				),
				color,
			);
			lines(&mut frame, &[(5.0, 1.5), (5.0, 3.5)]);
			lines(&mut frame, &[(11.0, 1.5), (11.0, 3.5)]);
		}
	}
	vec![frame.into_geometry()]
}

impl canvas::Program<Message> for GlyphIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: iced::Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let color = theme
			.extended_palette()
			.background
			.base
			.text
			.scale_alpha(0.65);
		draw_glyph(self.0, color, renderer, bounds)
	}
}

impl canvas::Program<Message> for TintedIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		_theme: &Theme,
		bounds: iced::Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		draw_glyph(self.0, self.1, renderer, bounds)
	}
}

fn icon_button<'a>(
	content: Element<'a, Message>,
	hint: &'a str,
	message: Message,
) -> Element<'a, Message> {
	iced::widget::tooltip(
		button(container(content).center_x(20).center_y(20))
			.padding(4)
			.style(crate::ui::controls::ghost)
			.on_press(message),
		text(hint).size(12),
		iced::widget::tooltip::Position::Bottom,
	)
	.style(crate::ui::controls::surface)
	.into()
}

fn header_button<'a>(
	glyph: Glyph,
	hint: &'a str,
	message: Message,
	_color: u8,
) -> Element<'a, Message> {
	iced::widget::tooltip(
		button(canvas(TintedIcon(glyph, Color::WHITE)).width(16).height(16))
			.padding(6)
			.style(|_theme: &Theme, status| button::Style {
				background: matches!(status, button::Status::Hovered | button::Status::Pressed)
					.then(|| Color::WHITE.scale_alpha(0.15).into()),
				border: iced::Border {
					radius: crate::ui::controls::RADIUS_SMALL.into(),
					..Default::default()
				},
				..Default::default()
			})
			.on_press(message),
		text(hint).size(12),
		iced::widget::tooltip::Position::Bottom,
	)
	.style(crate::ui::controls::surface)
	.into()
}

#[cfg(test)]
mod tests;

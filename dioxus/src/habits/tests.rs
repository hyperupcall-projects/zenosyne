use super::*;

#[test]
fn habits_that_cannot_be_read_are_never_saved_over() {
	let directory = tempfile_dir();
	let path = directory.join("test.sqlite3");
	let mut initial = read(Some(path.clone()));
	initial.library.habits.push(Habit::new("a", "Run"));
	initial.save();
	rusqlite::Connection::open(&path)
		.unwrap()
		.execute("UPDATE habits SET created='not a date'", [])
		.unwrap();
	let mut saved = read(Some(path.clone()));
	assert!(saved.error.is_some());
	saved.library.habits.push(Habit::new("a", "Run"));
	saved.save();
	assert!(read(Some(path)).error.is_some(), "still the bad contents");
	std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn habits_survive_being_saved_and_read_back() {
	let directory = tempfile_dir();
	let path = directory.join("nested").join("test.sqlite3");
	let mut saved = read(Some(path.clone()));
	assert_eq!(saved.error, None);
	saved.library.habits.push(Habit::new("a", "Run"));
	saved.save();
	assert_eq!(saved.error, None);
	assert_eq!(read(Some(path)).library.habits.len(), 1);
	std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn back_from_an_edit_returns_to_its_habit_and_from_anything_else_to_the_list() {
	let mut ui = Ui::default();
	ui.open("run".to_owned());
	let mut form = Form::new();
	form.id = Some("run".to_owned());
	ui.page = Page::Form(Box::new(form));
	ui.back();
	assert_eq!(ui.page, Page::Habit("run".to_owned()));
	ui.back();
	assert_eq!(ui.page, Page::List);
	ui.page = Page::Form(Box::default());
	ui.back();
	assert_eq!(ui.page, Page::List);
}

#[test]
fn an_event_counts_towards_its_series_habit_then_its_own() {
	let mut library = Library::default();
	library.habits.push(Habit::new("a", "Run"));
	library.habits.push(Habit::new("b", "Read"));
	let start = calendar::at_clock(NaiveDate::from_ymd_opt(2026, 11, 7).unwrap(), 9, 0);
	let mut event = Event {
		details: calendar::Details {
			habit: true,
			recurring_event_id: Some("old".to_owned()),
			..Default::default()
		},
		..Event::new(
			"old_1".to_owned(),
			"c".to_owned(),
			"Read".to_owned(),
			start,
			start,
		)
	};
	assert_eq!(habit_of(&library, &[], &event), None);
	event.details.habit_id = Some("a".to_owned());
	assert_eq!(habit_of(&library, &[], &event), Some("a"));
	event.details.habit_id = Some("gone".to_owned());
	assert_eq!(habit_of(&library, &[], &event), None);
}

fn today() -> NaiveDate {
	NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
}

fn run() -> Habit {
	let mut habit = Habit::new("run", "Run");
	habit.created = Some(today() - Duration::days(20));
	habit.question = "Did you run today?".to_owned();
	habit.add_rep(today());
	habit.add_rep(today() - Duration::days(2));
	habit
}

#[derive(Props, Clone, PartialEq)]
struct HarnessProps {
	ui: Ui,
	habits: Vec<Habit>,
	date: NaiveDate,
}

#[allow(non_snake_case)]
fn Harness(props: HarnessProps) -> Element {
	let numbers = use_signal(Default::default);
	use_context_provider(|| crate::metrics::Numbers(numbers));
	let saved = use_signal(|| for_tests(props.habits.clone()));
	let ui = use_signal(|| props.ui.clone());
	let ctx = Ctx {
		saved,
		ui,
		series: use_signal(Vec::new),
		reload_series: use_signal(|| 0),
		revision: use_signal(|| 0),
		today: today(),
		time_format: TimeFormat::TwentyFourHour,
	};
	let mut projects = ProjectsSettings::default();
	projects
		.areas
		.push(zenosyne_core::config::LifeArea::new(2, "Health".into()));
	screen(
		ctx,
		CalendarSettings::default(),
		projects,
		false,
		DaySchedule {
			date: props.date,
			events: Vec::new(),
			covered: false,
		},
		EventHandler::new(|_| {}),
		EventHandler::new(|_| {}),
		EventHandler::new(|_| {}),
	)
}

fn render(ui: Ui, habits: Vec<Habit>) -> String {
	render_on(today(), ui, habits)
}

fn render_on(date: NaiveDate, ui: Ui, habits: Vec<Habit>) -> String {
	let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { ui, habits, date });
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

/// `ZENOSYNE_HABITS_PREVIEW=<dir>` saves each screen as a page to look at.
fn preview(name: &str, html: &str) {
	let Ok(directory) = std::env::var("ZENOSYNE_HABITS_PREVIEW") else {
		return;
	};
	for theme in ["light", "dark"] {
		std::fs::write(
			std::path::Path::new(&directory).join(format!("{name}-{theme}.html")),
			format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\">{html}</div></body></html>",
				crate::style::preview_css()
			),
		)
		.unwrap();
	}
}

fn assert_offers(html: &str, wanted: &[&str]) {
	for text in wanted {
		assert!(html.contains(text), "{text} is missing from {html}");
	}
}

#[test]
fn the_title_says_which_tab_it_is_and_whether_the_day_is_today() {
	use model::tracker::Tab;
	let now = crate::day::today(&CalendarSettings::default());
	for (tab, date, title) in [
		(Tab::Home, now, "Today&#39;s Habits"),
		(Tab::Home, now - Duration::days(1), "Habits"),
		(Tab::Statistics, now, "Habits Statistics"),
		(Tab::Settings, now, "Habits Settings"),
	] {
		let ui = Ui {
			tab,
			..Ui::default()
		};
		let html = render_on(date, ui, vec![run()]);
		let title = format!("</svg>{title}</h2>");
		assert_offers(&html, &[&title, "var(--footer-habits-0)"]);
	}
}

#[test]
fn an_empty_tab_offers_to_add_a_habit_without_needing_google() {
	let html = render(Ui::default(), Vec::new());
	assert_offers(
		&html,
		&[
			"Add habit",
			"Choose a day",
			"No habits yet. Press + to add one.",
		],
	);
	let (_, nav) = html.split_once(r#"<nav class="tracker-nav""#).unwrap();
	use zenosyne_core::{motion::icon::Icon, theme::tab_icons::TabIcon};
	let sunrise = Icon::Tab(TabIcon::Sunrise).class(0);
	let places = [
		&sunrise,
		"<span>Today</span>",
		"tracker-nav-add",
		"<span>Statistics</span>",
		"<span>Settings</span>",
	]
	.map(|item| nav.find(item).unwrap_or_else(|| panic!("{item}: {nav}")));
	assert!(places.is_sorted(), "{nav}");
}

#[test]
fn home_shows_the_shared_picker_and_one_mark_for_the_selected_day() {
	let html = render(Ui::default(), vec![run()]);
	preview("home", &html);
	assert_offers(
		&html,
		&[
			">Run<",
			"Anytime",
			"Choose a day",
			"Run on Wed Nov 4",
			"day-picker-week",
		],
	);
	assert!(!html.contains("Run on Sun Nov 1"), "{html}");
}

#[test]
fn statistics_uses_life_areas_and_settings_has_the_filters_and_full_export() {
	use model::tracker::Tab;

	let mut habit = run();
	habit.area = 2;
	habit.section = Some("legacy".into());
	let unassigned = Habit::new("read", "Read");
	let mut ui = Ui {
		tab: Tab::Statistics,
		..Ui::default()
	};
	let html = render(ui.clone(), vec![habit.clone(), unassigned.clone()]);
	preview("statistics", &html);
	assert_offers(
		&html,
		&[">Health<", ">Other<", "Run on Sun Nov 1", "Export as CSV"],
	);
	ui.area = Some(2);
	let html = render(ui, vec![habit.clone(), unassigned]);
	assert!(!html.contains(">Read<"), "{html}");

	habit.distraction = true;
	let available = Habit::new("read", "Read");
	let mut archived = Habit::new("old", "Archived distraction");
	archived.archived = true;
	archived.distraction = true;
	let html = render(
		Ui {
			tab: Tab::Settings,
			..Ui::default()
		},
		vec![habit, available, archived],
	);
	preview("settings", &html);
	assert_offers(
		&html,
		&[
			"Hide archived habits",
			"Hide completed in Today",
			"Distracting habits",
			"Remove Run from distraction habits",
			"Add a habit",
			">Read</option>",
			"Export all as CSV",
		],
	);
	assert!(!html.contains("Add section"), "{html}");
	assert!(!html.contains("Archived distraction"), "{html}");
}

#[test]
fn a_habit_takes_the_screen_with_every_card_of_loops_page_and_a_way_back() {
	let ui = Ui {
		page: Page::Habit("run".to_owned()),
		..Ui::default()
	};
	let html = render(ui, vec![run()]);
	assert_offers(
		&html,
		&[
			"aria-label=\"Back\"",
			"aria-label=\"Edit\"",
			"Did you run today?",
			"Every day",
			">Overview<",
			">Score<",
			">History<",
			">Calendar<",
			">Best streaks<",
			">Frequency<",
			">Calendar events<",
			"Add event",
			"Show on calendar",
			"Connect Google Calendar in Settings to add events.",
		],
	);
	assert!(
		!html.contains(">Value<"),
		"only a habit with a value has the chart"
	);
}

#[test]
fn a_habit_to_avoid_has_no_events_and_a_value_has_its_chart() {
	let mut habit = run();
	habit.kind = Kind::No;
	habit.measure = Some(model::Measure {
		unit: "cups".to_owned(),
		target: Some(2.0),
		days: 1,
	});
	habit.set_value(today(), Some(3.0));
	let ui = Ui {
		page: Page::Habit("run".to_owned()),
		..Ui::default()
	};
	let html = render(ui, vec![habit]);
	preview("habit", &html);
	assert_offers(&html, &[">Value<", "Target 2"]);
	assert!(!html.contains(">Calendar events<"), "{html}");
}

#[test]
fn back_asks_about_a_habit_form_only_once_it_was_changed() {
	let asks = |form: Form| {
		let ui = Ui {
			page: Page::Form(Box::new(form)),
			..Ui::default()
		};
		let habits = vec![run()];
		crate::back::tests::asks(VirtualDom::new_with_props(
			Harness,
			HarnessProps {
				ui,
				habits,
				date: today(),
			},
		))
	};
	for mut form in [Form::default(), Form::from_habit(&run())] {
		assert!(!asks(form.clone()));
		form.apply(FormAction::Name("Read".to_owned()));
		assert!(asks(form));
	}
}

#[test]
fn the_form_offers_loops_frequencies_and_the_new_ones() {
	let ui = Ui {
		page: Page::Form(Box::default()),
		..Ui::default()
	};
	let html = render(ui, Vec::new());
	preview("form", &html);
	assert_offers(
		&html,
		&[
			"Create habit",
			">Save<",
			"Type",
			"Name",
			"Question",
			"Color",
			"Symbols",
			"Faces",
			"Every day",
			"times per day",
			"times per week",
			"times per month",
			"times in",
			"On these days",
			"Track a value",
			"Enable skip days",
			"Show question mark for missing data",
			"Notes",
		],
	);
	assert!(!html.contains("Section"), "no sections to choose from yet");
}

#[test]
fn a_number_can_mark_a_habit_by_a_rule_set_in_its_form() {
	use zenosyne_core::metrics::{Definition, Unit};

	let mut form = Form::from_habit(&run());
	form.apply(FormAction::Ruled(true));
	let page = |form: &Form| Ui {
		page: Page::Form(Box::new(form.clone())),
		..Ui::default()
	};
	let html = render(page(&form), vec![run()]);
	assert_offers(&html, &["Mark it by a number", "Choose a measurement…"]);
	assert!(!html.contains("At least"), "{html}");

	let pages = Definition::new(
		"Pages read",
		Unit::parse("pages"),
		Default::default(),
		Default::default(),
	)
	.metric();
	form.apply(FormAction::Rule(Edit::Metric(Box::new(pages))));
	let html = render(page(&form), vec![run()]);
	assert_offers(
		&html,
		&[
			"Pages read",
			"Enter a number",
			"Also mark the days before today",
		],
	);
}

#[test]
fn editing_keeps_the_kind_and_hides_legacy_sections() {
	let ui = Ui {
		page: Page::Form(Box::new(Form::from_habit(&run()))),
		..Ui::default()
	};
	let mut habits = vec![run()];
	habits[0].section = Some("s".to_owned());
	let mut dom = VirtualDom::new_with_props(
		Harness,
		HarnessProps {
			ui,
			habits,
			date: today(),
		},
	);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	assert_offers(&html, &["Edit habit", "disabled"]);
	assert!(!html.contains("Section"));
}

#[test]
fn a_day_offers_everything_its_habit_can_record() {
	let mut habit = run();
	habit.skip_days = true;
	habit.question_marks = true;
	habit.measure = Some(model::Measure {
		unit: "miles".to_owned(),
		target: None,
		days: 1,
	});
	let dialog = DayDialog::new(&habit, today(), TimeFormat::TwentyFourHour);
	let ui = Ui {
		day: Some(dialog),
		..Ui::default()
	};
	let html = render(ui, vec![habit]);
	preview("day", &html);
	assert_offers(
		&html,
		&[
			"Run · Wed Nov 4",
			"Did you run today?",
			"Did it",
			"Didn&#39;t",
			"Skipped",
			"Not sure",
			"+ Add entry",
			"Comment",
			"Cancel",
			">Save<",
		],
	);
}

#[test]
fn deleting_asks_first_and_offers_archiving_instead() {
	let ui = Ui {
		confirm_delete: Some("run".to_owned()),
		..Ui::default()
	};
	let html = render(ui, vec![run()]);
	preview("delete", &html);
	assert_offers(
		&html,
		&[
			"Delete this habit?",
			"Archive it instead to keep the record.",
			">Delete<",
		],
	);
}

fn tempfile_dir() -> PathBuf {
	let directory = std::env::temp_dir().join(format!(
		"zenosyne-habits-{}-{:?}",
		std::process::id(),
		std::thread::current().id()
	));
	std::fs::create_dir_all(&directory).unwrap();
	directory
}

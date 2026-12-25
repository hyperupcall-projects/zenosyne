//! Dashboards kept in a database of their own and read from numbers put there
//! the way the app puts them.

use std::path::PathBuf;

use chrono::{Days, NaiveDate, NaiveTime};

use super::chart::{self, Ink, Shape};
use super::store::{Change, Library};
use super::view::{self, AVERAGE, Moment, Nothing};
use super::*;
use crate::calendar::first_day::FirstDayOfWeek;
use crate::food::Drink;
use crate::metrics::{
	Better, Comparison, Definition, Edit, Kind, Metric, Reading, Rule, State, Store as Numbers,
	Success, Window,
};
use crate::motion::Cue;

fn day(number: u32) -> NaiveDate {
	NaiveDate::from_ymd_opt(2030, 5, number).unwrap()
}

struct Fixture {
	_directory: tempfile::TempDir,
	path: PathBuf,
}

impl Fixture {
	fn new() -> Self {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("tasks.db");
		Self {
			_directory: directory,
			path,
		}
	}

	fn store(&self) -> Store {
		Store::at(&self.path)
	}

	fn weigh(&self, readings: &[(NaiveDate, f64)]) {
		let numbers = Numbers::at(&self.path);
		for (date, kg) in readings {
			numbers.put_weight(*date, *kg).unwrap();
		}
	}

	/// A metric of the person's own that adds up, with these entries.
	fn pages(&self, entries: &[(NaiveDate, f64)]) -> Metric {
		let numbers = Numbers::at(&self.path);
		let definition = Definition::new(
			"Pages read",
			Unit::parse("pages"),
			Kind::Flow,
			Better::Higher,
		);
		numbers.put_definition(&definition).unwrap();
		for (date, value) in entries {
			let at = date.and_time(NaiveTime::from_hms_opt(20, 0, 0).unwrap());
			numbers
				.put_reading(&Reading::new(definition.key(), at, *value))
				.unwrap();
		}
		definition.metric()
	}

	fn view(&self, body: Body, moment: Moment) -> View {
		let widget = Widget {
			id: "w".into(),
			dashboard: "d".into(),
			position: 1.0,
			body,
		};
		view::read(&self.path, &[widget], moment).unwrap().remove(0)
	}
}

fn moment(range: Range, back: u32, today: NaiveDate) -> Moment {
	Moment {
		range,
		back,
		today,
		first_day: FirstDayOfWeek::Monday,
	}
}

fn now(today: NaiveDate) -> Now {
	Now {
		at: today.and_time(NaiveTime::from_hms_opt(9, 30, 0).unwrap()),
		first_day: FirstDayOfWeek::Monday,
	}
}

#[test]
fn ranges_cover_whole_days_up_to_today_and_page_back() {
	let today = day(20);
	let week = Range::Days(7);
	assert_eq!(week.span(0, today), Some(Period::new(day(14), day(20))));
	assert_eq!(week.span(1, today), Some(Period::new(day(7), day(13))));
	assert_eq!(
		Range::Month.span(0, today),
		Some(Period::new(day(1), day(20))),
		"nothing after today"
	);
	let april = |number| NaiveDate::from_ymd_opt(2030, 4, number).unwrap();
	assert_eq!(
		Range::Month.span(1, today),
		Some(Period::new(april(1), april(30)))
	);
	let year = Range::Year.span(1, today).unwrap();
	assert_eq!((year.start.year(), year.days()), (2029, 365));
	assert_eq!(Range::All.span(0, today), None);
	// So far this month is held against as much of the last one.
	assert_eq!(
		Range::Month.before(Period::new(day(1), day(20))),
		Period::new(april(1), april(20))
	);
	assert_eq!(
		week.before(Period::new(day(14), day(20))),
		Period::new(day(7), day(13))
	);
	for range in Range::CHOICES {
		assert_eq!(Range::from(String::from(range)), range);
	}
	assert_eq!(Range::from("fortnight".to_owned()), Range::default());
}

#[test]
fn widgets_flow_into_as_many_columns_as_there_are() {
	let widths = [1, 1, 1, 1, 4, 2, 2];
	let four = rows(&widths, 4);
	assert_eq!(four.len(), 3);
	assert_eq!(four[0], [(0, 1), (1, 1), (2, 1), (3, 1)]);
	let two = rows(&widths, 2);
	assert_eq!(
		two,
		vec![
			vec![(0, 1), (1, 1)],
			vec![(2, 1), (3, 1)],
			vec![(4, 2)],
			vec![(5, 2)],
			vec![(6, 2)],
		]
	);
	assert!(rows(&widths, 1).iter().all(|row| row.len() == 1));
	assert_eq!((columns(260.0), columns(480.0), columns(1200.0)), (1, 2, 4));
}

#[test]
fn a_dashboard_is_kept_as_it_was_made() {
	let fixture = Fixture::new();
	let store = fixture.store();
	assert_eq!(store.load().unwrap(), Library::default());
	let mut library = Library::default();
	let (id, change) = library.create(Template::Nutrition, &[]);
	library.apply(&change);
	store.save(&change).unwrap();
	assert_eq!(store.load().unwrap(), library);
	assert_eq!(library.dashboard(&id).unwrap().name, "Nutrition");
	let (second, change) = library.create(Template::Nutrition, &[]);
	library.apply(&change);
	store.save(&change).unwrap();
	assert_eq!(library.dashboard(&second).unwrap().name, "Nutrition 2");

	// Deleting one takes its widgets along, and undo brings both back.
	let before = library.clone();
	let change = library.delete(&id);
	let undo = library.apply(&change);
	store.save(&change).unwrap();
	assert_eq!(library.widgets_of(&id).count(), 0);
	assert_eq!(store.load().unwrap(), library);
	library.apply(&undo);
	store.save(&undo).unwrap();
	assert_eq!(library, before);
	assert_eq!(store.load().unwrap(), before);

	assert_eq!(store.last_open(), None);
	store.remember(&id).unwrap();
	assert_eq!(store.last_open(), Some(id));
}

#[test]
fn every_template_makes_widgets_that_can_be_read() {
	let fixture = Fixture::new();
	let pages = fixture.pages(&[(day(3), 10.0)]);
	let catalog = crate::metrics::current(&fixture.path, day(20))
		.unwrap()
		.catalog;
	assert!(catalog.contains(&pages));
	for template in Template::ALL {
		let library = Library::default();
		let (_, change) = library.create(template, &catalog);
		let views = view::read(
			&fixture.path,
			&change.widgets,
			moment(Range::default(), 0, day(20)),
		)
		.unwrap();
		assert_eq!(views.len(), change.widgets.len());
		for view in views {
			// Every number there is a real one; it only has no values yet.
			assert_eq!(
				view.content,
				Content::Nothing(Nothing::NoData(None)),
				"{} on {template:?}",
				view.title
			);
		}
	}
}

#[test]
fn what_a_newer_version_keeps_in_a_widget_stays() {
	let body: Body = serde_json::from_value(serde_json::json!({
		"kind": "line", "metrics": ["body.weight"], "sparkles": {"many": true}
	}))
	.unwrap();
	assert_eq!(body.kind, WidgetKind::Line);
	let kept = serde_json::to_value(&body).unwrap();
	assert_eq!(kept["sparkles"]["many"], true);
}

fn order(library: &Library, dashboard: &str) -> Vec<String> {
	library
		.widgets_of(dashboard)
		.map(|widget| widget.body.title.clone())
		.collect()
}

#[test]
fn widgets_can_be_put_anywhere_however_often() {
	let mut library = Library::default();
	let (id, change) = library.create(Template::Blank, &[]);
	library.apply(&change);
	for name in ["a", "b", "c", "d"] {
		let body = Body {
			title: name.into(),
			..Body::of(WidgetKind::Number, "body.weight")
		};
		let (_, change) = library.add_widget(&id, body);
		library.apply(&change);
	}
	let by_name = |library: &Library, name: &str| {
		library
			.widgets
			.iter()
			.find(|widget| widget.body.title == name)
			.unwrap()
			.id
			.clone()
	};
	let (a, d) = (by_name(&library, "a"), by_name(&library, "d"));
	let change = library.drop_widget(&d, &a);
	assert_eq!(
		change.widgets.len(),
		1,
		"only the one that moved is written"
	);
	library.apply(&change);
	assert_eq!(order(&library, &id), ["d", "a", "b", "c"]);
	let change = library.drop_widget(&d, &by_name(&library, "b"));
	library.apply(&change);
	assert_eq!(order(&library, &id), ["a", "b", "d", "c"]);
	library.apply(&library.step_widget(&d, false).clone());
	assert_eq!(order(&library, &id), ["a", "d", "b", "c"]);
	assert!(library.step_widget(&a, false).is_empty(), "already first");

	// Halving the room between two runs out in the end; the others then make
	// more, and the order holds.
	for _ in 0..200 {
		let widgets: Vec<_> = library.widgets_of(&id).map(|one| one.id.clone()).collect();
		let change = library.drop_widget(&widgets[2], &widgets[1]);
		library.apply(&change);
		let now: Vec<_> = library.widgets_of(&id).map(|one| one.id.clone()).collect();
		assert_eq!(
			now,
			[
				widgets[0].clone(),
				widgets[2].clone(),
				widgets[1].clone(),
				widgets[3].clone()
			]
		);
	}
}

#[test]
fn a_number_says_how_it_changed() {
	let fixture = Fixture::new();
	fixture.weigh(&[(day(2), 100.0), (day(12), 96.0), (day(18), 95.0)]);
	let body = Body::of(WidgetKind::Number, "body.weight");
	let view = fixture.view(body.clone(), moment(Range::Days(7), 0, day(20)));
	assert_eq!((&*view.title, &*view.caption), ("Weight", "May 18"));
	assert!(view.log.is_some(), "it is written down by hand");
	let Content::Number(number) = view.content else {
		panic!("a number");
	};
	assert_eq!(number.text(), "95 kg");
	let change = number.change.unwrap();
	assert_eq!(change.text, "−1 kg");
	assert_eq!(change.since, "from the 7 days before");
	assert_eq!((change.up, change.good), (Some(false), None));

	// The last reading stands until there is another, however old.
	let later = fixture.view(body, moment(Range::Days(7), 0, day(31)));
	let Content::Number(number) = later.content else {
		panic!("a number");
	};
	assert_eq!(number.text(), "95 kg");
	assert_eq!(number.change.unwrap().text, "No change");
}

#[test]
fn an_average_day_does_not_count_today_until_it_is_over() {
	let fixture = Fixture::new();
	let water = |number, ml| Drink {
		id: format!("{number}"),
		date: day(number),
		time: NaiveTime::MIN,
		ml,
	};
	let food = crate::food::Store::at(&fixture.path);
	for (number, ml) in [(18, 2000.0), (19, 1000.0), (20, 60.0)] {
		food.put_drink(&water(number, ml)).unwrap();
	}
	let body = Body {
		unit: Some(Unit::Milliliter),
		..Body::of(WidgetKind::Number, "food.water")
	};
	let value = |today| {
		let view = fixture.view(body.clone(), moment(Range::Days(7), 0, today));
		let Content::Number(number) = view.content else {
			panic!("a number");
		};
		number.value
	};
	assert_eq!(value(day(20)), 1500.0);
	assert_eq!(value(day(21)), 1020.0, "it is over");
}

#[test]
fn a_rule_for_a_week_is_shown_week_by_week() {
	let fixture = Fixture::new();
	let entries: Vec<_> = (1..=28).map(|number| (day(number), 10.0)).collect();
	let pages = fixture.pages(&entries);
	let target = Target {
		metric: pages.key.clone(),
		window: Window::Week,
		agg: Agg::Sum,
		rule: Rule::new(Comparison::AtLeast, 60.0),
		unit: pages.shown.clone(),
		success: Success::in_a_row(4),
	};
	let body = Body {
		target: Some(target),
		..Body::of(WidgetKind::Bars, pages.key.as_str())
	};
	let moment = moment(Range::Days(28), 0, day(28));
	let view = fixture.view(body.clone(), moment);
	let Content::Chart(shown) = &view.content else {
		panic!("a chart");
	};
	assert_eq!(shown.bucket, Bucket::Week);
	assert_eq!(shown.rule.as_ref().unwrap().low, Some(60.0));
	let values: Vec<_> = shown.series[0]
		.points
		.iter()
		.map(|point| point.value.unwrap())
		.collect();
	assert_eq!(values, [70.0; 4], "always seven days");

	// Day by day, a line at 60 would be about something else.
	let daily = fixture.view(
		Body {
			bucket: Bucket::Day,
			..body
		},
		moment,
	);
	let Content::Chart(shown) = &daily.content else {
		panic!("a chart");
	};
	assert_eq!(shown.rule, None);
	assert!(
		daily
			.caption
			.ends_with("the goal is at least 60 pages a week"),
		"{}",
		daily.caption
	);
}

#[test]
fn a_goal_shows_every_period_and_what_is_not_known() {
	let fixture = Fixture::new();
	let pages = fixture.pages(&[(day(10), 30.0), (day(11), 5.0), (day(13), 40.0)]);
	let mut body = Body::of(WidgetKind::Goal, pages.key.as_str());
	let moment = moment(Range::Days(7), 0, day(14));
	assert_eq!(
		fixture.view(body.clone(), moment).content,
		Content::Nothing(Nothing::NoRule)
	);
	body.target = Some(Target {
		metric: pages.key.clone(),
		window: Window::Day,
		agg: Agg::Sum,
		rule: Rule::new(Comparison::AtLeast, 20.0),
		unit: pages.shown.clone(),
		success: Success::often(5, 7),
	});
	let view = fixture.view(body, moment);
	assert_eq!(view.caption, "At least 20 pages a day");
	let Content::Goal(goal) = &view.content else {
		panic!("a goal: {:?}", view.content);
	};
	let states: Vec<_> = goal.periods.iter().map(|one| one.state).collect();
	assert_eq!(states[..2], [State::Met, State::Missed]);
	assert_eq!(goal.met(), 2);
	let table = view.table(day(14));
	assert_eq!(table.head, ["When", "Pages read", "Goal"]);
	assert_eq!(table.rows.last().unwrap(), &["May 10", "30 pages", "Met"]);
	let drawing = chart::draw(&view.content, 200.0, 100.0);
	assert_eq!(drawing.spots.len(), goal.periods.len());
}

#[test]
fn a_heatmap_tells_none_from_unknown() {
	let fixture = Fixture::new();
	let entries: Vec<_> = (0..90)
		.map(|back| (day(30) - Days::new(back), (back % 5) as f64 * 10.0))
		.collect();
	let pages = fixture.pages(&entries);
	let body = Body::of(WidgetKind::Heatmap, pages.key.as_str());
	let view = fixture.view(body.clone(), moment(Range::Days(90), 0, day(30)));
	let Content::Heatmap(heatmap) = &view.content else {
		panic!("a heatmap");
	};
	assert_eq!((heatmap.least, heatmap.most), (0.0, 40.0));
	assert_eq!(
		[0.0, 1.0, 20.0, 40.0, 900.0].map(|value| heatmap.shade(value)),
		[0, 1, 3, 5, 5]
	);
	for (width, height) in [(330.0, 150.0), (150.0, 150.0), (900.0, 280.0)] {
		let drawing = chart::draw(&view.content, width, height);
		inside(&drawing);
		assert!(
			drawing.spots.len() > 60,
			"{} at {width}",
			drawing.spots.len()
		);
	}
	// The last day of February makes way for the name of March.
	let view = fixture.view(body.clone(), moment(Range::Days(90), 0, day(28)));
	let drawing = chart::draw(&view.content, 330.0, 150.0);
	let months: Vec<_> = drawing
		.shapes
		.iter()
		.filter_map(|shape| match shape {
			Shape::Text { y, text, .. } if *y < 10.0 => Some(text.as_str()),
			_ => None,
		})
		.collect();
	assert_eq!(months, ["Mar", "Apr", "May"]);
	// A month is laid out like a calendar's page.
	let month = fixture.view(body, moment(Range::Days(30), 0, day(30)));
	let drawing = chart::draw(&month.content, 330.0, 200.0);
	inside(&drawing);
	assert_eq!(drawing.spots.len(), 30);
	assert_eq!(drawing.spots[0].title, "Wednesday, May 1");
}

/// Checks that nothing is drawn outside of the chart.
fn inside(drawing: &chart::Drawing) {
	let fits = |x: f32, y: f32| {
		assert!(
			(-0.6..=drawing.width + 0.6).contains(&x) && (-0.6..=drawing.height + 0.6).contains(&y),
			"({x}, {y}) is outside of {} × {}",
			drawing.width,
			drawing.height
		);
	};
	for shape in &drawing.shapes {
		match shape {
			Shape::Rect {
				x,
				y,
				width,
				height,
				..
			}
			| Shape::Frame {
				x,
				y,
				width,
				height,
				..
			} => {
				fits(*x, *y);
				fits(x + width, y + height);
			}
			Shape::Path { points, .. } | Shape::Area { points, .. } => {
				points.iter().for_each(|(x, y)| fits(*x, *y));
			}
			Shape::Dot { x, y, .. } | Shape::Text { x, y, .. } => fits(*x, *y),
		}
	}
	for spot in &drawing.spots {
		fits(spot.x, spot.y);
		fits(spot.x + spot.width, spot.y + spot.height);
	}
}

#[test]
fn charts_fit_every_size_and_range() {
	let fixture = Fixture::new();
	let today = day(30);
	let days: Vec<_> = (0..500)
		.step_by(4)
		.map(|back| today - Days::new(back))
		.collect();
	let pages: Vec<_> = days
		.iter()
		.enumerate()
		.map(|(index, date)| (*date, (index * 37 % 90) as f64))
		.collect();
	let pages = fixture.pages(&pages);
	let weights: Vec<_> = days
		.iter()
		.step_by(3)
		.enumerate()
		.map(|(index, date)| (*date, 80.0 + (index % 7) as f64))
		.collect();
	fixture.weigh(&weights);
	let widgets: Vec<Widget> = WidgetKind::ALL
		.into_iter()
		.flat_map(|kind| [(kind, pages.key.as_str()), (kind, "body.weight")])
		.map(|(kind, key)| Widget {
			id: format!("{kind:?} {key}"),
			dashboard: "d".into(),
			position: 1.0,
			body: Body {
				average: true,
				..Body::of(kind, key)
			},
		})
		.collect();
	for range in Range::CHOICES {
		for view in view::read(&fixture.path, &widgets, moment(range, 0, today)).unwrap() {
			for (width, height) in [(140.0, 60.0), (330.0, 150.0), (1100.0, 280.0)] {
				let drawing = chart::draw(&view.content, width, height);
				inside(&drawing);
				let Content::Chart(shown) = &view.content else {
					continue;
				};
				let bars = drawing
					.shapes
					.iter()
					.filter(|shape| matches!(shape, Shape::Rect { .. }))
					.count();
				assert!(bars <= 62, "{bars} bars for {range:?}");
				assert_eq!(drawing.spots.len(), shown.series[0].points.len());
				assert!(!drawing.shapes.iter().any(|shape| matches!(
					shape,
					Shape::Rect { width, .. } if *width > 24.0
				)));
			}
		}
	}
}

#[test]
fn several_metrics_share_one_axis_or_are_left_out() {
	let fixture = Fixture::new();
	let pages = fixture.pages(&[(day(19), 30.0)]);
	fixture.weigh(&[(day(18), 90.0), (day(19), 89.0)]);
	let mut body = Body::of(WidgetKind::Line, "body.weight");
	body.metrics.push(pages.key);
	body.average = true;
	let view = fixture.view(body, moment(Range::Days(7), 0, day(20)));
	assert!(
		view.caption
			.ends_with("Pages read left out, as its unit is another"),
		"{}",
		view.caption
	);
	let Content::Chart(shown) = &view.content else {
		panic!("a chart");
	};
	assert_eq!(shown.series.len(), 1);
	assert!(!shown.from_zero, "a weight is not held against nothing");
	let legend = chart::legend(shown);
	assert_eq!(legend[1], (Ink::Series(0), AVERAGE.to_owned()));
}

#[test]
fn ticks_are_round_and_hold_every_value() {
	let plain = Unit::Gram;
	assert_eq!(
		chart::ticks(0.0, 143.0, 3, &plain),
		[0.0, 50.0, 100.0, 150.0]
	);
	assert_eq!(
		chart::ticks(88.2, 91.0, 4, &plain),
		[88.0, 89.0, 90.0, 91.0]
	);
	assert_eq!(
		chart::ticks(0.0, 200.0, 4, &Unit::Minute),
		[0.0, 60.0, 120.0, 180.0, 240.0]
	);
	assert_eq!(
		chart::ticks(0.0, 1.8, 4, &Unit::Hour),
		[0.0, 0.5, 1.0, 1.5, 2.0]
	);
	for (low, high) in [(0.0, 0.001), (-5.0, 7.0), (1e6, 1e6 + 3.0)] {
		let ticks = chart::ticks(low, high, 4, &plain);
		assert!(ticks[0] <= low && ticks[ticks.len() - 1] >= high);
		assert!(ticks.len() < 8);
	}
}

#[test]
fn a_form_asks_only_for_what_is_missing() {
	let fixture = Fixture::new();
	fixture.weigh(&[(day(1), 90.0)]);
	let catalog = crate::metrics::current(&fixture.path, day(2))
		.unwrap()
		.catalog;
	let find = |key: &str| {
		let metric = catalog.iter().find(|metric| metric.key.as_str() == key);
		Box::new(metric.unwrap().clone())
	};
	let mut form = WidgetForm::new("d", None);
	assert_eq!(form.finish(), Err("Choose a number to show"));
	form.apply(WidgetEdit::Metric(0, find("body.weight")));
	assert_eq!(form.kind(), WidgetKind::Line, "what suits a reading");
	assert_eq!(form.body().width, 2);
	form.apply(WidgetEdit::Metric(0, find("food.protein")));
	assert_eq!(form.kind(), WidgetKind::Bars);
	form.apply(WidgetEdit::Metric(1, find("food.fat")));
	form.apply(WidgetEdit::Metric(2, find("food.water")));
	assert_eq!(form.names().len(), 2, "water is not weighed");
	assert!(!form.fits(&find("food.fat")), "already there");
	form.apply(WidgetEdit::Kind(WidgetKind::Number));
	assert_eq!((form.body().width, form.body().metrics.len()), (1, 1));
	form.apply(WidgetEdit::Kind(WidgetKind::Bars));
	assert_eq!(form.body().metrics.len(), 2, "it was only not shown");

	form.apply(WidgetEdit::Kind(WidgetKind::Goal));
	assert_eq!(form.finish(), Err("Enter a number"));
	form.apply(WidgetEdit::RuleEdit(Edit::Value("120".into())));
	let body = form.finish().unwrap();
	assert_eq!(body.target.as_ref().unwrap().rule.value, 120.0);
	assert_eq!(body.metrics.len(), 1);

	let widget = Widget {
		id: "w".into(),
		dashboard: "d".into(),
		position: 1.0,
		body: body.clone(),
	};
	assert_eq!(WidgetForm::edit(&widget, &catalog).finish(), Ok(body));
	assert_eq!(
		WidgetForm::new("d", Some(WidgetKind::Note)).finish(),
		Err("Write something")
	);
}

/// Carries out what the page asks for, as an app does.
fn carry_out(page: &mut Page, fixture: &Fixture, effects: Vec<Effect>, now: Now) -> Vec<Cue> {
	let mut cues = Vec::new();
	let mut effects = std::collections::VecDeque::from(effects);
	while let Some(effect) = effects.pop_front() {
		if let Effect::Cue(cue) = effect {
			cues.push(cue);
		} else if let Some(act) = effect.run(&fixture.path) {
			effects.extend(page.act(act, &[], now));
		}
	}
	cues
}

#[test]
fn the_page_does_what_its_buttons_say() {
	let fixture = Fixture::new();
	let now = now(day(20));
	fixture.weigh(&[(day(18), 90.0), (day(19), 89.0)]);
	let catalog = crate::metrics::current(&fixture.path, day(20))
		.unwrap()
		.catalog;
	let weight = catalog
		.iter()
		.find(|metric| metric.key == MetricKey::weight())
		.unwrap();
	let mut page = Page::default();
	macro_rules! act {
		($act:expr) => {{
			let effects = page.act($act, &catalog, now);
			let cues = carry_out(&mut page, &fixture, effects, now);
			assert_eq!(page.error, None);
			assert_eq!(
				fixture.store().load().unwrap(),
				page.library,
				"all of it is saved"
			);
			cues
		}};
	}
	act!(load(&fixture.path, page.edits()));
	assert!(page.loaded && page.dashboard().is_none());
	act!(Act::Create(Template::Blank));
	assert!(page.editing, "there is nothing to look at yet");
	act!(Act::StartNaming);
	act!(Act::NameTyped(" Body ".into()));
	act!(Act::SaveName);
	assert_eq!(page.dashboard().unwrap().name, "Body");

	act!(Act::AddWidget(None));
	act!(Act::SaveWidget);
	assert!(page.form().is_some(), "it has no number yet");
	act!(Act::Widget(WidgetEdit::Metric(0, Box::new(weight.clone()))));
	assert!(matches!(
		page.preview.as_ref().unwrap().content,
		Content::Chart(_)
	));
	assert_eq!(act!(Act::SaveWidget), [Cue::Arrange]);
	assert_eq!(page.over, None);
	let id = page.widgets().next().unwrap().id.clone();
	assert_eq!(page.views[&id].title, "Weight");

	act!(Act::SizeWidget(id.clone(), 9, Height::Tall));
	assert_eq!(page.library.widget(&id).unwrap().body.width, COLUMNS);
	act!(Act::DuplicateWidget(id.clone()));
	let copy = page.widgets().nth(1).unwrap().id.clone();
	assert_eq!(
		act!(Act::DropWidget(copy.clone(), id.clone())),
		[Cue::Arrange]
	);
	assert_eq!(page.widgets().next().unwrap().id, copy);
	// Making a widget takes the whole page, which comes back to it.
	act!(Act::EditWidget(copy.clone()));
	assert_eq!(
		page.act(Act::Close, &catalog, now),
		[Effect::Reveal(copy.clone())]
	);
	act!(Act::EditWidget(copy.clone()));
	assert!(
		page.act(Act::SaveWidget, &catalog, now)
			.contains(&Effect::Reveal(copy.clone()))
	);
	act!(Act::RemoveWidget(copy));
	assert_eq!(page.notice.as_ref().unwrap().text, "Removed Weight");
	act!(Act::Undo);
	assert_eq!(page.widgets().count(), 2);
	assert_eq!(page.notice, None);

	act!(Act::StartLog(Box::new(weight.clone())));
	act!(Act::SaveLog);
	let Some(Over::Log(log)) = &page.over else {
		panic!("still open");
	};
	assert_eq!(log.error.as_deref(), Some("Enter a number"));
	act!(Act::LogUnit(Unit::Pound));
	act!(Act::LogValue("200".into()));
	assert_eq!(act!(Act::SaveLog), [Cue::Add]);
	let readings = Numbers::at(&fixture.path)
		.readings(&MetricKey::weight())
		.unwrap();
	let logged = readings.iter().map(|one| one.value).fold(0.0, f64::max);
	assert!((logged - 90.718).abs() < 0.001, "{logged}");

	act!(Act::Range(Range::Days(7)));
	assert_eq!(page.span_label(day(20)), "May 14 – 20");
	act!(Act::Earlier);
	assert_eq!(page.span_label(day(20)), "May 7 – 13");
	assert!(matches!(
		page.views[&id].content,
		Content::Nothing(Nothing::NoData(Some(_)))
	));
	act!(Act::Later);
	act!(Act::Later);
	assert_eq!(page.back, 0, "there is nothing after today");

	act!(Act::Duplicate);
	assert_eq!(page.dashboard().unwrap().name, "Body copy");
	assert_eq!(page.widgets().count(), 2);
	let copied = page.current.clone().unwrap();
	act!(Act::MoveDashboard(copied.clone(), false));
	assert_eq!(page.library.dashboards[0].id, copied);
	act!(Act::AskDelete);
	act!(Act::Delete);
	assert_eq!(page.dashboard().unwrap().name, "Body");
	act!(Act::Undo);
	assert_eq!(page.current, Some(copied), "it is open again");
	assert_eq!(page.widgets().count(), 2);
}

#[test]
fn changes_are_written_one_after_another() {
	let now = now(day(20));
	let mut page = Page::default();
	page.act(Act::Loaded(0, Ok(Library::default()), None), &[], now);
	let saves = |effects: Vec<Effect>| -> Vec<Change> {
		effects
			.into_iter()
			.filter_map(|effect| match effect {
				Effect::Save(change) => Some(change),
				_ => None,
			})
			.collect()
	};
	assert_eq!(
		saves(page.act(Act::Create(Template::Blank), &[], now)).len(),
		1
	);
	page.act(Act::StartNaming, &[], now);
	page.act(Act::NameTyped("Mine".into()), &[], now);
	assert!(
		saves(page.act(Act::SaveName, &[], now)).is_empty(),
		"it waits for the first"
	);
	// What was read meanwhile is older than what is on the screen.
	let older = Act::Loaded(page.edits(), Ok(Library::default()), None);
	page.act(older, &[], now);
	assert_eq!(page.dashboard().unwrap().name, "Mine");
	let next = saves(page.act(Act::Saved(Ok(())), &[], now));
	assert_eq!(next[0].dashboards[0].name, "Mine");
	assert!(saves(page.act(Act::Saved(Ok(())), &[], now)).is_empty());
	// So is what a read brings that began before they were saved.
	page.act(Act::Loaded(1, Ok(Library::default()), None), &[], now);
	assert_eq!(page.dashboard().unwrap().name, "Mine");
	let newer = Act::Loaded(page.edits(), Ok(Library::default()), None);
	page.act(newer, &[], now);
	assert_eq!(page.dashboard(), None);
}

#[test]
fn a_size_changes_by_what_can_be_seen_of_it() {
	assert_eq!(step_width(4, 2, false), Some(1));
	assert_eq!(step_width(4, 2, true), None);
	assert_eq!(step_width(1, 2, true), Some(2));
	assert_eq!(step_width(1, 4, false), None);
	assert_eq!(Height::Short.step(true), Some(Height::Normal));
	assert_eq!(Height::Tall.step(true), None);
}

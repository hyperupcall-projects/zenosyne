//! What a widget shows, worked out from the metrics when it is looked at.
//!
//! Everything the two apps would otherwise each decide is decided here: how
//! days are put together, which rule applies, what a number is compared with
//! and the words that say so. [`super::chart`] turns the result into shapes.

use chrono::{Days, NaiveDate};

use super::{Body, MOST_SERIES, Range, Widget, WidgetKind};
use crate::calendar::first_day::FirstDayOfWeek;
use crate::metrics::{
	Agg, Bucket, HISTORY, Kind, Metric, Period, PeriodResult, Point, Reader, Rule, State, Target,
	Unit, Window,
};

type Result<T> = std::result::Result<T, String>;

/// The time a dashboard is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
	pub range: Range,
	/// How many ranges ago.
	pub back: u32,
	pub today: NaiveDate,
	/// Which weekday the days of a heatmap begin with. No rule or chart
	/// follows it.
	pub first_day: FirstDayOfWeek,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
	/// The widget's ID.
	pub id: String,
	pub title: String,
	/// What the numbers are, under the title: "Daily average 1,850 kcal".
	pub caption: String,
	/// What to write down here, for a metric that is written down by hand.
	pub log: Option<Metric>,
	pub content: Content,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
	Number(Number),
	Chart(Chart),
	Heatmap(Heatmap),
	Goal(Goal),
	Note(String),
	Nothing(Nothing),
}

/// Why there is nothing to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nothing {
	/// No metric has been chosen.
	Unset,
	/// What it measured was deleted, or only a newer version knows it.
	Gone,
	/// Nothing was recorded in this time. It was, last on this day.
	NoData(Option<NaiveDate>),
	/// A goal without a rule.
	NoRule,
}

impl Nothing {
	pub fn text(self, today: NaiveDate) -> String {
		match self {
			Self::Unset => "Choose a number to show".into(),
			Self::Gone => "What this measured is no longer there".into(),
			Self::NoData(None) => "Nothing recorded yet".into(),
			Self::NoData(Some(last)) => format!(
				"Nothing recorded in this time. The last was {}.",
				Period::day(last).label(today)
			),
			Self::NoRule => "Set the rule to hold it against".into(),
		}
	}
}

/// How a number moved since the time before.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
	/// "−1.2 lb", "No change".
	pub text: String,
	/// "from the 30 days before".
	pub since: String,
	pub up: Option<bool>,
	/// Whether that is good, if it can be said.
	pub good: Option<bool>,
}

/// A rule and whether it held when it was last settled.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
	/// "at least 100 g a day".
	pub rule: String,
	pub met: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Number {
	pub value: f64,
	pub unit: Unit,
	pub change: Option<Change>,
	pub held: Option<Held>,
	/// How it got there, for the small line.
	pub points: Vec<Point>,
	/// How each of `points` was put together.
	pub kind: Kind,
}

impl Number {
	pub fn text(&self) -> String {
		self.unit.show(self.value)
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
	pub name: String,
	pub points: Vec<Point>,
	/// Whether a line runs over days nothing was recorded on. It does between
	/// two readings, which are not taken every day; a gap in amounts is a gap.
	pub connects: bool,
}

/// Where a rule lies on a chart, in the chart's unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
	pub label: String,
	pub low: Option<f64>,
	pub high: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
	pub bars: bool,
	pub series: Vec<Series>,
	/// The first one's average over the seven days up to each day.
	pub average: Option<Vec<Option<f64>>>,
	pub unit: Unit,
	pub bucket: Bucket,
	/// Whether the axis begins at zero.
	pub from_zero: bool,
	pub rule: Option<Line>,
	pub today: NaiveDate,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Heatmap {
	/// Every day of the time shown.
	pub days: Vec<Point>,
	pub unit: Unit,
	/// The value the darkest square stands for, and the lightest.
	pub least: f64,
	pub most: f64,
	pub first_day: FirstDayOfWeek,
	pub today: NaiveDate,
}

/// How many shades a heatmap has, besides that of none.
pub const SHADES: u8 = 5;

impl Heatmap {
	/// The shade of a value: 0 for none, up to [`SHADES`].
	pub fn shade(&self, value: f64) -> u8 {
		if self.least == 0.0 && value <= 0.0 {
			return 0;
		}
		let range = self.most - self.least;
		if range <= 0.0 {
			return SHADES;
		}
		let share = ((value - self.least) / range).clamp(0.0, 1.0);
		((share * f64::from(SHADES)).ceil() as u8).clamp(1, SHADES)
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct Goal {
	pub rule: String,
	/// The periods of the time shown, oldest first.
	pub periods: Vec<PeriodResult>,
	pub unit: Unit,
	/// "day", "week".
	pub noun: &'static str,
	/// In a row, up to now, and the most there ever were.
	pub streak: u32,
	pub best: u32,
	pub today: NaiveDate,
}

impl Goal {
	pub fn met(&self) -> u32 {
		self.count(State::Met)
	}

	fn count(&self, state: State) -> u32 {
		self.periods.iter().filter(|one| one.state == state).count() as u32
	}

	/// "18 of 24 days".
	pub fn summary(&self) -> String {
		let decided = self.met() + self.count(State::Missed);
		format!("{} of {}", self.met(), self.nouns(decided))
	}

	/// "5 days in a row, 12 at best".
	pub fn streaks(&self) -> String {
		match (self.streak, self.best) {
			(0, 0) => String::new(),
			(now, best) if now >= best => format!("{} in a row, the most yet", self.nouns(now)),
			(now, best) => format!("{} in a row, {best} at best", self.nouns(now)),
		}
	}

	fn nouns(&self, count: u32) -> String {
		crate::life::plural(count as usize, self.noun, &format!("{}s", self.noun))
	}
}

/// A view as rows of text, the newest first. Every widget can be read this
/// way, so that nothing is told by color or position alone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
	pub head: Vec<String>,
	pub rows: Vec<Vec<String>>,
}

impl View {
	pub fn table(&self, today: NaiveDate) -> Table {
		const NONE: &str = "–";
		let show = |unit: &Unit, value: Option<f64>| {
			value.map_or_else(|| NONE.to_owned(), |value| unit.show(value))
		};
		let head = |rest: Vec<String>| {
			std::iter::once("When".to_owned())
				.chain(rest)
				.collect::<Vec<_>>()
		};
		let single = |points: &[Point], unit: &Unit| Table {
			head: head(vec![self.title.clone()]),
			rows: points
				.iter()
				.rev()
				.map(|point| vec![point.period.label(today), show(unit, point.value)])
				.collect(),
		};
		match &self.content {
			Content::Number(number) => single(&number.points, &number.unit),
			Content::Heatmap(heatmap) => single(&heatmap.days, &heatmap.unit),
			Content::Chart(chart) => {
				let mut names: Vec<_> = chart.series.iter().map(|one| one.name.clone()).collect();
				if chart.average.is_some() {
					names.push(AVERAGE.into());
				}
				let count = chart.series.first().map_or(0, |one| one.points.len());
				Table {
					head: head(names),
					rows: (0..count)
						.rev()
						.map(|index| {
							let mut row = vec![chart.series[0].points[index].period.label(today)];
							row.extend(
								chart
									.series
									.iter()
									.map(|one| show(&chart.unit, one.points[index].value)),
							);
							row.extend(
								chart
									.average
									.iter()
									.map(|average| show(&chart.unit, average[index])),
							);
							row
						})
						.collect(),
				}
			}
			Content::Goal(goal) => Table {
				head: head(vec![self.title.clone(), "Goal".into()]),
				rows: goal
					.periods
					.iter()
					.rev()
					.map(|one| {
						vec![
							one.period.label(today),
							show(&goal.unit, one.value),
							one.state.label().into(),
						]
					})
					.collect(),
			},
			Content::Note(_) | Content::Nothing(_) => Table::default(),
		}
	}

	/// Whether [`Self::table`] has anything in it.
	pub fn has_table(&self) -> bool {
		!matches!(self.content, Content::Note(_) | Content::Nothing(_))
	}
}

/// What the line over the readings is called.
pub const AVERAGE: &str = "7-day average";

/// The first day anything is read from, for all time.
const LONG_AGO: NaiveDate = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();

/// Reads what `widgets` show. It goes through a lot, so it belongs on a
/// worker.
pub fn read(path: &std::path::Path, widgets: &[Widget], moment: Moment) -> Result<Vec<View>> {
	let since = widgets
		.iter()
		.map(|widget| since(&widget.body, moment))
		.min()
		.unwrap_or(moment.today);
	let reader = Reader::open(path, since, moment.today)?;
	Ok(widgets
		.iter()
		.map(|widget| {
			let content = view(&reader, &widget.body, moment).unwrap_or_else(|error| {
				log::warn!("could not read a widget: {error}");
				Shown::nothing(Nothing::Gone)
			});
			View {
				id: widget.id.clone(),
				title: if widget.body.title.trim().is_empty() {
					content.title
				} else {
					widget.body.title.trim().to_owned()
				},
				caption: content.caption,
				log: content.log,
				content: content.content,
			}
		})
		.collect())
}

/// How far back the reader has to go for `body`.
fn since(body: &Body, moment: Moment) -> NaiveDate {
	let range = body.range.unwrap_or(moment.range);
	match range.span(moment.back, moment.today) {
		None => LONG_AGO,
		// The time before it, and what an average or a streak looks back on.
		Some(span) => (range.before(span).start - Days::new(7)).min(moment.today - HISTORY),
	}
}

/// A [`View`] but for the title and ID its widget gives it.
struct Shown {
	title: String,
	caption: String,
	log: Option<Metric>,
	content: Content,
}

impl Shown {
	fn nothing(nothing: Nothing) -> Self {
		Self {
			title: String::new(),
			caption: String::new(),
			log: None,
			content: Content::Nothing(nothing),
		}
	}
}

/// "Protein", "Protein and Fat", "Protein, Carbs and Fat".
fn listed(names: &[&str]) -> String {
	match names {
		[] => String::new(),
		[one] => (*one).to_owned(),
		[rest @ .., last] => format!("{} and {last}", rest.join(", ")),
	}
}

fn view(reader: &Reader, body: &Body, moment: Moment) -> Result<Shown> {
	if body.kind == WidgetKind::Note {
		return Ok(Shown {
			content: Content::Note(body.text.clone()),
			..Shown::nothing(Nothing::Unset)
		});
	}
	let Some(first) = body.metrics.first() else {
		return Ok(Shown {
			title: body.kind.label().into(),
			..Shown::nothing(Nothing::Unset)
		});
	};
	let Some(metric) = reader.metric(first)? else {
		return Ok(Shown {
			title: body.kind.label().into(),
			..Shown::nothing(Nothing::Gone)
		});
	};
	let unit = body
		.unit
		.clone()
		.filter(|unit| metric.unit.converts_to(unit))
		.unwrap_or_else(|| metric.shown.clone());

	let mut metrics = vec![metric];
	let mut left_out = Vec::new();
	if body.kind.takes_more() {
		for key in body.metrics.iter().skip(1).take(MOST_SERIES - 1) {
			match reader.metric(key)? {
				Some(other) if other.unit.converts_to(&unit) => metrics.push(other),
				Some(other) => left_out.push(other.name),
				None => {}
			}
		}
	}
	let names: Vec<&str> = metrics.iter().map(|metric| metric.name.as_str()).collect();
	let title = listed(&names);
	let log = Some(&metrics[0]).filter(|metric| metric.manual).cloned();

	let range = body.range.unwrap_or(moment.range);
	let span = match range.span(moment.back, moment.today) {
		Some(span) => span,
		None => {
			let mut first = moment.today;
			for metric in &metrics {
				first = first.min(reader.first_day(&metric.key)?.unwrap_or(moment.today));
			}
			Period::new(first, moment.today)
		}
	};
	let asked = Asked {
		reader,
		body,
		range,
		span,
		unit,
		today: moment.today,
		first_day: moment.first_day,
	};
	let (mut caption, content) = match body.kind {
		WidgetKind::Number => asked.number(&metrics[0])?,
		WidgetKind::Line | WidgetKind::Bars => asked.chart(&metrics)?,
		WidgetKind::Heatmap => asked.heatmap(&metrics[0])?,
		WidgetKind::Goal => asked.goal(&metrics[0])?,
		WidgetKind::Note => unreachable!("handled above"),
	};
	if let Some(own) = body.range
		&& !matches!(content, Content::Nothing(_))
	{
		caption = join(caption, own.label().to_lowercase());
	}
	if !left_out.is_empty() {
		let left_out: Vec<&str> = left_out.iter().map(String::as_str).collect();
		caption = join(
			caption,
			format!("{} left out, as its unit is another", listed(&left_out)),
		);
	}
	Ok(Shown {
		title,
		caption,
		log,
		content,
	})
}

/// Adds to what is said under a title.
fn join(caption: String, more: String) -> String {
	match (caption.is_empty(), more.is_empty()) {
		(_, true) => caption,
		(true, false) => more,
		(false, false) => format!("{caption} · {more}"),
	}
}

struct Asked<'a> {
	reader: &'a Reader,
	body: &'a Body,
	range: Range,
	span: Period,
	unit: Unit,
	today: NaiveDate,
	first_day: FirstDayOfWeek,
}

/// Whether numbers put together over `bucket` days with `agg` are what
/// `target` is about: 150 minutes a week says nothing about one day.
fn compares(target: &Target, kind: Kind, bucket: Bucket, agg: Agg) -> bool {
	if kind == Kind::Level || agg != Agg::Sum {
		// A reading, or an average day.
		return kind == Kind::Level || target.window == Window::Day || target.agg == Agg::Mean;
	}
	match target.window {
		Window::Day => bucket == Bucket::Day,
		Window::Week => bucket == Bucket::Week,
		Window::Month => bucket == Bucket::Month,
		Window::Rolling(_) => target.agg == Agg::Mean && bucket == Bucket::Day,
	}
}

/// How many bars can still be told apart on a chart.
const MOST_BARS: u32 = 62;

impl Asked<'_> {
	/// Why a widget with no values has none.
	fn no_data(&self, metric: &Metric) -> Result<(String, Content)> {
		let last = self
			.reader
			.latest(&metric.key, self.today)?
			.map(|(date, _)| date);
		Ok((String::new(), Content::Nothing(Nothing::NoData(last))))
	}

	/// The rule this widget has, unless it is about something else.
	fn target(&self, metric: &Metric) -> Option<&Target> {
		self.body
			.target
			.as_ref()
			.filter(|target| target.unit.converts_to(&metric.unit))
	}

	/// How the days are put together when nobody chose, and the most that may
	/// be drawn side by side.
	fn plan(&self, metric: &Metric, count: usize) -> (Bucket, Agg) {
		let days = self.span.days();
		let target = self.target(metric);
		let bars = self.body.kind == WidgetKind::Bars;
		let mut bucket = match self.body.bucket {
			Bucket::Auto => match target.map(|target| target.window) {
				// A rule for a week is best seen week by week.
				Some(Window::Week) if metric.kind == Kind::Flow && days >= 14 => Bucket::Week,
				Some(Window::Month) if metric.kind == Kind::Flow && days >= 60 => Bucket::Month,
				_ if bars => Bucket::Auto.for_days(days),
				_ if days <= 120 => Bucket::Day,
				_ if days <= 750 => Bucket::Week,
				_ => Bucket::Month,
			},
			chosen => chosen,
		};
		let most = if bars {
			MOST_BARS / count.max(1) as u32
		} else {
			750
		};
		if bucket == Bucket::Day && days > most {
			bucket = Bucket::Week;
		}
		if bucket == Bucket::Week && days / 7 > most {
			bucket = Bucket::Month;
		}
		let agg = self.body.agg.unwrap_or(match metric.kind {
			// One day's reading speaks for it; a week's average does for a week.
			Kind::Level if bucket == Bucket::Day => metric.agg,
			Kind::Level => Agg::Mean,
			// So that a rule for each day still says something about a week.
			Kind::Flow
				if bucket != Bucket::Day
					&& target.is_some_and(|target| target.window == Window::Day) =>
			{
				Agg::Mean
			}
			Kind::Flow => metric.agg,
		});
		// The total of one day is what every way of putting it together says.
		let agg = if bucket == Bucket::Day && metric.kind == Kind::Flow {
			Agg::Sum
		} else {
			agg
		};
		(bucket, agg)
	}

	/// How one number is made of all of the time shown.
	fn whole(&self, metric: &Metric) -> Agg {
		self.body.agg.unwrap_or(metric.agg)
	}

	fn number(&self, metric: &Metric) -> Result<(String, Content)> {
		let agg = self.whole(metric);
		let value_over = |span: Period| -> Result<Option<(NaiveDate, f64)>> {
			if metric.kind == Kind::Level && agg == Agg::Latest {
				// The last reading counts until there is another.
				return Ok(self
					.reader
					.latest(&metric.key, span.end)?
					.map(|(date, value)| (date, metric.value_in(value, &self.unit))));
			}
			Ok(self
				.reader
				.total(metric, span, agg, &self.unit)?
				.value
				.map(|value| (span.end, value)))
		};
		let Some((date, value)) = value_over(self.span)? else {
			return self.no_data(metric);
		};
		let mut caption = agg.label(metric.kind).to_owned();
		if metric.kind == Kind::Level && agg == Agg::Latest && date != self.today {
			caption = Period::day(date).label(self.today);
		}
		let change = if self.range.has_pages() {
			value_over(self.range.before(self.span))?.map(|(_, before)| {
				let change = value - before;
				// What rounds to nothing is nothing.
				let same = self.unit.show(change.abs()) == self.unit.show(0.0);
				Change {
					text: if same {
						"No change".into()
					} else {
						self.unit.show_change(change)
					},
					since: match self.range {
						Range::Month => "from the month before".into(),
						Range::Year => "from the year before".into(),
						_ => format!("from the {} days before", self.span.days()),
					},
					up: (!same).then_some(change > 0.0),
					good: if same {
						None
					} else {
						metric.better.is_good(change)
					},
				}
			})
		} else {
			None
		};
		let held = match self.target(metric) {
			None => None,
			Some(target) => self
				.reader
				.results(target, None, None)?
				.map(|results| Held {
					rule: target.label(metric.kind),
					met: results
						.periods
						.iter()
						.rev()
						.filter(|one| one.period.start <= self.span.end)
						.find(|one| one.state.is_decided())
						.map(|one| one.state == State::Met),
				}),
		};
		let days = self.span.days();
		let (bucket, each) = match metric.kind {
			_ if days <= 45 => (Bucket::Day, metric.agg),
			Kind::Level => (Bucket::Week, Agg::Mean),
			Kind::Flow => (Bucket::Auto.for_days(days), metric.agg),
		};
		let points = self
			.reader
			.series(metric, self.span, bucket, each, &self.unit)?;
		Ok((
			caption,
			Content::Number(Number {
				value,
				unit: self.unit.clone(),
				change,
				held,
				points,
				kind: metric.kind,
			}),
		))
	}

	fn chart(&self, metrics: &[Metric]) -> Result<(String, Content)> {
		let bars = self.body.kind == WidgetKind::Bars;
		let main = &metrics[0];
		let (bucket, agg) = self.plan(main, metrics.len());
		let mut series = Vec::new();
		for metric in metrics {
			let agg = if Agg::choices(metric.kind).contains(&agg) {
				agg
			} else {
				metric.agg
			};
			series.push(Series {
				name: metric.name.clone(),
				points: self
					.reader
					.series(metric, self.span, bucket, agg, &self.unit)?,
				connects: metric.kind == Kind::Level,
			});
		}
		if series
			.iter()
			.all(|one| one.points.iter().all(|point| point.value.is_none()))
		{
			return self.no_data(main);
		}
		let average = if self.body.average && !bars && bucket == Bucket::Day && metrics.len() == 1 {
			let mut average = Vec::new();
			for point in &series[0].points {
				let day = point.period.end;
				let week = Period::new(day - Days::new(6), day);
				average.push(
					self.reader
						.total(main, week, Agg::Mean, &self.unit)?
						.value
						// Nothing is said about days before the first.
						.filter(|_| point.value.is_some() || main.kind == Kind::Level),
				);
			}
			Some(average)
		} else {
			None
		};
		let target = self.target(main);
		let mut caption = String::new();
		if metrics.len() == 1 {
			let whole = self.whole(main);
			// The last reading is at the end of the line already.
			let whole = if whole == Agg::Latest {
				Agg::Mean
			} else {
				whole
			};
			if let Some(value) = self.reader.total(main, self.span, whole, &self.unit)?.value {
				caption = format!("{} {}", whole.label(main.kind), self.unit.show(value));
			}
		}
		caption = join(
			caption,
			match (bucket, agg, main.kind) {
				(Bucket::Week, Agg::Sum, _) => "total of each week".into(),
				(Bucket::Month, Agg::Sum, _) => "total of each month".into(),
				(Bucket::Week, ..) => "by week".into(),
				(Bucket::Month, ..) => "by month".into(),
				_ => String::new(),
			},
		);
		let rule = target.and_then(|target| {
			compares(target, main.kind, bucket, agg).then(|| line(target, main.kind, &self.unit))
		});
		if let (Some(target), None) = (target, &rule) {
			caption = join(caption, format!("the goal is {}", target.label(main.kind)));
		}
		Ok((
			caption,
			Content::Chart(Chart {
				bars,
				series,
				average,
				unit: self.unit.clone(),
				bucket,
				from_zero: bars || main.kind == Kind::Flow,
				rule,
				today: self.today,
			}),
		))
	}

	fn heatmap(&self, metric: &Metric) -> Result<(String, Content)> {
		let agg = match metric.kind {
			Kind::Flow => Agg::Sum,
			Kind::Level => self.whole(metric),
		};
		let days = self
			.reader
			.series(metric, self.span, Bucket::Day, agg, &self.unit)?;
		let mut values: Vec<f64> = days.iter().filter_map(|day| day.value).collect();
		if values.is_empty() {
			return self.no_data(metric);
		}
		values.sort_by(f64::total_cmp);
		// One day far beyond the others would leave them all alike.
		let most = values[(values.len() - 1) * 19 / 20];
		let (least, most) = match metric.kind {
			Kind::Flow if most > 0.0 => (0.0, most),
			Kind::Flow => (0.0, values[values.len() - 1]),
			Kind::Level => (values[0], values[values.len() - 1]),
		};
		let whole = match self.whole(metric) {
			Agg::Latest => Agg::Mean,
			agg => agg,
		};
		let caption = self
			.reader
			.total(metric, self.span, whole, &self.unit)?
			.value
			.map_or_else(String::new, |value| {
				format!("{} {}", whole.label(metric.kind), self.unit.show(value))
			});
		Ok((
			caption,
			Content::Heatmap(Heatmap {
				days,
				unit: self.unit.clone(),
				least,
				most,
				first_day: self.first_day,
				today: self.today,
			}),
		))
	}

	fn goal(&self, metric: &Metric) -> Result<(String, Content)> {
		let Some(target) = self.target(metric) else {
			return Ok((String::new(), Content::Nothing(Nothing::NoRule)));
		};
		let target = Target {
			metric: metric.key.clone(),
			..target.clone()
		};
		let Some(results) = self.reader.results(&target, None, None)? else {
			return Ok((String::new(), Content::Nothing(Nothing::Gone)));
		};
		let periods: Vec<PeriodResult> = results
			.periods
			.iter()
			.filter(|one| one.period.end >= self.span.start && one.period.start <= self.span.end)
			.filter(|one| {
				// A rolling week is held against the day it ends on.
				!matches!(target.window, Window::Rolling(_)) || self.span.contains(one.period.end)
			})
			.copied()
			.collect();
		if periods.iter().all(|one| one.state == State::Unknown) {
			return self.no_data(metric);
		}
		let rule = target.label(metric.kind);
		Ok((
			capitalized(&rule),
			Content::Goal(Goal {
				rule,
				periods,
				unit: target.unit.clone(),
				noun: target.window.noun(),
				streak: results.streak,
				best: results.best_streak,
				today: self.today,
			}),
		))
	}
}

fn capitalized(text: &str) -> String {
	let mut letters = text.chars();
	letters.next().map_or_else(String::new, |first| {
		first.to_uppercase().chain(letters).collect()
	})
}

fn line(target: &Target, kind: Kind, unit: &Unit) -> Line {
	let (low, high) = Rule::band(&target.rule);
	let shown =
		|value: Option<f64>| value.map(|value| target.unit.convert(value, unit).unwrap_or(value));
	Line {
		label: match kind {
			Kind::Level => target.rule.label(&target.unit),
			Kind::Flow => target.label(kind),
		},
		low: shown(low),
		high: shown(high),
	}
}

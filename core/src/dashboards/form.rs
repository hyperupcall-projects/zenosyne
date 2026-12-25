//! A widget while it is being made or changed.

use super::{Body, COLUMNS, Height, MOST_SERIES, Range, Widget, WidgetKind};
use crate::metrics::{Agg, Bucket, Edit, Kind, Metric, MetricKey, TargetForm, Unit};

#[derive(Debug, Clone, PartialEq)]
pub struct WidgetForm {
	/// The widget being changed. Nothing for a new one.
	pub id: Option<String>,
	pub dashboard: String,
	/// Everything but its rule.
	body: Body,
	/// What its metrics are, as far as they are known, in the same order.
	metrics: Vec<Option<Metric>>,
	pub rule: Option<TargetForm>,
	/// Whether the kind was chosen, rather than taken from the metric.
	chosen: bool,
}

/// A change to one part of a [`WidgetForm`].
#[derive(Debug, Clone, PartialEq)]
pub enum WidgetEdit {
	Kind(WidgetKind),
	Title(String),
	Text(String),
	/// The metric at this place; one more when it is past the last.
	Metric(usize, Box<Metric>),
	RemoveMetric(usize),
	Unit(Unit),
	/// Nothing leaves it to the metric.
	Agg(Option<Agg>),
	Bucket(Bucket),
	Average(bool),
	/// Nothing follows the dashboard.
	Range(Option<Range>),
	Width(u8),
	Height(Height),
	/// Hold it against a rule, or stop.
	Rule(bool),
	RuleEdit(Edit),
}

impl WidgetKind {
	/// What shows most about `metric`.
	fn suiting(metric: &Metric) -> Self {
		match metric.kind {
			_ if metric.key.parts().0 == "habit_times" => Self::Heatmap,
			Kind::Level => Self::Line,
			Kind::Flow => Self::Bars,
		}
	}
}

impl WidgetForm {
	/// A new widget at the end of `dashboard`.
	pub fn new(dashboard: &str, kind: Option<WidgetKind>) -> Self {
		Self {
			id: None,
			dashboard: dashboard.to_owned(),
			body: Body::new(kind.unwrap_or_default(), Vec::new()),
			metrics: Vec::new(),
			rule: None,
			chosen: kind.is_some(),
		}
	}

	pub fn edit(widget: &Widget, catalog: &[Metric]) -> Self {
		let find = |key: &MetricKey| catalog.iter().find(|metric| metric.key == *key).cloned();
		let metrics: Vec<_> = widget.body.metrics.iter().map(find).collect();
		let rule = widget.body.target.as_ref().map(|target| {
			TargetForm::edit(target, metrics.first().and_then(|metric| metric.as_ref()))
		});
		Self {
			id: Some(widget.id.clone()),
			dashboard: widget.dashboard.clone(),
			body: widget.body.clone(),
			metrics,
			rule,
			chosen: true,
		}
	}

	pub fn kind(&self) -> WidgetKind {
		self.body.kind
	}

	/// What it shows but for its rule.
	pub fn parts(&self) -> &Body {
		&self.body
	}

	pub fn metric(&self) -> Option<&Metric> {
		self.metrics.first()?.as_ref()
	}

	/// The names of its metrics. One that is gone has none.
	pub fn names(&self) -> Vec<Option<String>> {
		let count = if self.body.kind.takes_more() {
			MOST_SERIES
		} else {
			1
		};
		self.metrics
			.iter()
			.take(count)
			.map(|metric| metric.as_ref().map(|metric| metric.name.clone()))
			.collect()
	}

	/// Whether another metric can go on the same chart.
	pub fn has_room(&self) -> bool {
		self.body.kind.takes_more() && !self.metrics.is_empty() && self.metrics.len() < MOST_SERIES
	}

	/// Whether `metric` can go beside the first one: they share an axis, so
	/// they have to share what is measured.
	pub fn fits(&self, metric: &Metric) -> bool {
		self.metric()
			.is_none_or(|first| first.unit.converts_to(&metric.unit))
			&& !self.body.metrics.contains(&metric.key)
	}

	pub fn units(&self) -> Vec<Unit> {
		self.metric()
			.map(|metric| metric.shown.alternatives())
			.unwrap_or_default()
	}

	/// The unit it is shown in.
	pub fn unit(&self) -> Unit {
		self.body
			.unit
			.clone()
			.or_else(|| self.metric().map(|metric| metric.shown.clone()))
			.unwrap_or_default()
	}

	/// The ways its values can become one. The first leaves it to the metric.
	pub fn aggs(&self) -> Vec<(Option<Agg>, String)> {
		let Some(metric) = self.metric() else {
			return Vec::new();
		};
		std::iter::once((None, "Automatic".to_owned()))
			.chain(
				Agg::choices(metric.kind)
					.iter()
					.map(|agg| (Some(*agg), agg.label(metric.kind).to_owned())),
			)
			.collect()
	}

	/// Whether an average line says anything about it.
	pub fn takes_average(&self) -> bool {
		self.body.kind == WidgetKind::Line && self.metrics.len() == 1
	}

	/// The title its metrics give it, shown while it has none of its own.
	pub fn usual_title(&self) -> String {
		match self.metric() {
			Some(metric) => metric.name.clone(),
			None => self.body.kind.label().to_owned(),
		}
	}

	pub fn apply(&mut self, edit: WidgetEdit) {
		match edit {
			WidgetEdit::Kind(kind) => {
				self.chosen = true;
				self.choose_kind(kind);
			}
			WidgetEdit::Title(title) => self.body.title = title,
			WidgetEdit::Text(text) => self.body.text = text,
			WidgetEdit::Metric(place, metric) => self.choose_metric(place, *metric),
			WidgetEdit::RemoveMetric(place) => {
				if place > 0 && place < self.metrics.len() {
					self.metrics.remove(place);
					self.body.metrics.remove(place);
				}
			}
			WidgetEdit::Unit(unit) => self.body.unit = Some(unit),
			WidgetEdit::Agg(agg) => self.body.agg = agg,
			WidgetEdit::Bucket(bucket) => self.body.bucket = bucket,
			WidgetEdit::Average(average) => self.body.average = average,
			WidgetEdit::Range(range) => self.body.range = range,
			WidgetEdit::Width(width) => self.body.width = width.clamp(1, COLUMNS),
			WidgetEdit::Height(height) => self.body.height = height,
			WidgetEdit::Rule(true) => self.start_rule(),
			WidgetEdit::Rule(false) => self.rule = None,
			WidgetEdit::RuleEdit(edit) => {
				if let Some(rule) = &mut self.rule {
					rule.apply(edit);
				}
			}
		}
	}

	fn choose_kind(&mut self, kind: WidgetKind) {
		// A size nobody changed goes with the kind.
		if (self.body.width, self.body.height) == self.body.kind.usual_size() {
			(self.body.width, self.body.height) = kind.usual_size();
		}
		self.body.kind = kind;
		if kind == WidgetKind::Goal && self.rule.is_none() {
			self.start_rule();
		}
	}

	fn start_rule(&mut self) {
		self.rule = self.metric().map(TargetForm::new);
	}

	fn choose_metric(&mut self, place: usize, metric: Metric) {
		if place > 0 {
			if place < self.metrics.len() {
				self.body.metrics[place] = metric.key.clone();
				self.metrics[place] = Some(metric);
			} else if self.has_room() && self.fits(&metric) {
				self.body.metrics.push(metric.key.clone());
				self.metrics.push(Some(metric));
			}
			return;
		}
		if !self.chosen {
			self.choose_kind(WidgetKind::suiting(&metric));
		}
		if self
			.body
			.unit
			.as_ref()
			.is_some_and(|unit| !metric.unit.converts_to(unit))
		{
			self.body.unit = None;
		}
		if self
			.body
			.agg
			.is_some_and(|agg| !Agg::choices(metric.kind).contains(&agg))
		{
			self.body.agg = None;
		}
		if let Some(rule) = &mut self.rule {
			rule.apply(Edit::Metric(Box::new(metric.clone())));
		}
		// The others stay if they still share an axis with it.
		let mut others: Vec<_> = self
			.body
			.metrics
			.drain(..)
			.zip(self.metrics.drain(..))
			.skip(1)
			.filter(|(key, other)| {
				*key != metric.key
					&& other
						.as_ref()
						.is_some_and(|other| other.unit.converts_to(&metric.unit))
			})
			.collect();
		others.insert(0, (metric.key.clone(), Some(metric)));
		(self.body.metrics, self.metrics) = others.into_iter().unzip();
		if self.body.kind == WidgetKind::Goal && self.rule.is_none() {
			self.start_rule();
		}
	}

	/// What it shows as it is, to look at while it is being changed. A rule
	/// still missing its number is left out.
	pub fn body(&self) -> Body {
		let kind = self.body.kind;
		let mut body = self.body.clone();
		body.target = self
			.rule
			.as_ref()
			.filter(|_| kind == WidgetKind::Goal || kind.takes_rule())
			.and_then(|rule| rule.finish().ok());
		if kind == WidgetKind::Note {
			body.metrics.clear();
		} else {
			body.text.clear();
		}
		if !kind.takes_more() {
			body.metrics.truncate(1);
		}
		if !self.takes_average() {
			body.average = false;
		}
		body
	}

	/// What to save, once there is enough of it.
	pub fn finish(&self) -> Result<Body, &'static str> {
		let kind = self.body.kind;
		if kind == WidgetKind::Note {
			if self.body.text.trim().is_empty() && self.body.title.trim().is_empty() {
				return Err("Write something");
			}
			return Ok(self.body());
		}
		if self.metrics.is_empty() {
			return Err("Choose a number to show");
		}
		match &self.rule {
			Some(rule) if kind == WidgetKind::Goal || kind.takes_rule() => {
				rule.finish()?;
			}
			None if kind == WidgetKind::Goal => return Err("Choose a number to show"),
			_ => {}
		}
		Ok(self.body())
	}
}

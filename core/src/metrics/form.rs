//! A target as it is being typed, for the screens that edit one.

use super::{
	Agg, Comparison, Kind, Metric, Success, SuccessKind, Target, Unit, Window, parse_number,
};

/// A [`Target`] with its numbers as text, so that a field can be empty or
/// half typed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TargetForm {
	/// Everything but its numbers.
	target: Target,
	/// The metric, unless it is gone or not known yet.
	metric: Option<Metric>,
	pub value: String,
	pub other: String,
	pub met: String,
	pub of: String,
}

/// A change to one part of a [`TargetForm`].
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
	Metric(Box<Metric>),
	Comparison(Comparison),
	Value(String),
	Other(String),
	Unit(Unit),
	Window(Window),
	Agg(Agg),
	Success(SuccessKind),
	Met(String),
	Of(String),
}

/// A number as someone would have typed it.
fn typed(value: f64) -> String {
	format!("{value}")
}

impl TargetForm {
	/// For a metric just chosen.
	pub fn new(metric: &Metric) -> Self {
		Self {
			value: String::new(),
			..Self::edit(&Target::for_metric(metric), Some(metric))
		}
	}

	pub fn edit(target: &Target, metric: Option<&Metric>) -> Self {
		let mut form = Self {
			value: typed(target.rule.value),
			other: String::new(),
			target: target.clone(),
			metric: metric.cloned(),
			..Self::default()
		};
		if target.rule.is.second().is_some() {
			form.other = typed(target.rule.other);
		}
		form.show_success();
		form
	}

	/// What it is but for its numbers, which are as they last were.
	pub fn target(&self) -> &Target {
		&self.target
	}

	pub fn metric(&self) -> Option<&Metric> {
		self.metric.as_ref()
	}

	/// Whether its values add up over a day. Without the metric, going by how
	/// they are put together.
	pub fn kind(&self) -> Kind {
		match (&self.metric, self.target.agg) {
			(Some(metric), _) => metric.kind,
			(None, Agg::Sum) => Kind::Flow,
			(None, _) => Kind::Level,
		}
	}

	/// The units its numbers can be in.
	pub fn units(&self) -> Vec<Unit> {
		let mut units = self
			.metric
			.as_ref()
			.map_or(&self.target.unit, |metric| &metric.shown)
			.alternatives();
		if !units.contains(&self.target.unit) {
			units.push(self.target.unit.clone());
		}
		units
	}

	pub fn apply(&mut self, edit: Edit) {
		match edit {
			Edit::Metric(metric) => self.choose_metric(&metric),
			Edit::Comparison(is) => self.choose_comparison(is),
			Edit::Value(text) => self.value = text,
			Edit::Other(text) => self.other = text,
			// The number stays as typed: someone who typed 200 before choosing
			// pounds meant pounds.
			Edit::Unit(unit) => self.target.unit = unit,
			Edit::Window(window) => self.choose_window(window),
			Edit::Agg(agg) => self.target.agg = agg,
			Edit::Success(kind) => self.choose_success(kind),
			Edit::Met(text) => self.met = text,
			Edit::Of(text) => self.of = text,
		}
	}

	/// Another metric. The number stays if it can be one of that metric.
	fn choose_metric(&mut self, metric: &Metric) {
		if self.target.metric == metric.key {
			return;
		}
		let was = std::mem::replace(self, Self::new(metric));
		if !was.target.metric.is_empty() && was.target.unit.converts_to(&metric.unit) {
			self.value = was.value;
			self.other = was.other;
			self.target.rule.is = was.target.rule.is;
			self.target.unit = was.target.unit;
		}
	}

	fn choose_comparison(&mut self, is: Comparison) {
		if is.second().is_none() {
			self.other.clear();
		}
		self.target.rule.is = is;
	}

	fn choose_window(&mut self, window: Window) {
		let kind = self.kind();
		let usual = self.target.success == Success::usual(kind, self.target.window);
		self.target.window = window;
		self.target.agg = match (kind, window) {
			// One reading speaks for a day, and an average for longer.
			(Kind::Level, Window::Day) => Agg::Latest,
			(Kind::Level, _) => Agg::Mean,
			(Kind::Flow, _) => Agg::Sum,
		};
		if usual {
			self.target.success = Success::usual(kind, window);
			self.show_success();
		}
	}

	fn choose_success(&mut self, kind: SuccessKind) {
		self.target.success = match kind {
			SuccessKind::Now => Success::default(),
			SuccessKind::Often => Success::often(5, 7),
			SuccessKind::InARow => Success::in_a_row(4),
		};
		self.show_success();
	}

	fn show_success(&mut self) {
		let (met, of) = self.target.success.counts();
		self.met = met.to_string();
		self.of = of.to_string();
	}

	/// The target, once there is enough to go on.
	pub fn finish(&self) -> Result<Target, &'static str> {
		if self.target.metric.is_empty() {
			return Err("Choose a number to track");
		}
		let mut target = self.target.clone();
		target.rule.value = parse_number(&self.value).ok_or("Enter a number")?;
		target.rule.other = match target.rule.is {
			Comparison::Between => parse_number(&self.other).ok_or("Enter both numbers")?,
			Comparison::Near => parse_number(&self.other).ok_or("Enter how far off it may be")?,
			_ => 0.0,
		};
		target.rule.validate()?;
		let count = |text: &str| {
			text.trim()
				.parse::<u32>()
				.ok()
				.filter(|count| (1..=366).contains(count))
				.ok_or("Enter how many times it has to hold")
		};
		match target.success.kind {
			SuccessKind::Now => {}
			SuccessKind::Often => {
				target.success = Success::often(count(&self.met)?, count(&self.of)?);
				if target.success.met > target.success.of {
					return Err("It cannot hold more often than it is looked at");
				}
			}
			SuccessKind::InARow => target.success = Success::in_a_row(count(&self.met)?),
		}
		Ok(target)
	}
}

#[cfg(test)]
mod tests {
	use super::super::{Better, Group, Rule};
	use super::*;

	fn weight() -> Metric {
		Metric::new(
			"body.weight",
			"Weight",
			Group::Body,
			Unit::Kilogram,
			Kind::Level,
		)
		.better(Better::Lower)
	}
	fn protein() -> Metric {
		Metric::new(
			"food.protein",
			"Protein",
			Group::Food,
			Unit::Gram,
			Kind::Flow,
		)
	}

	#[test]
	fn a_target_is_kept_as_it_was_typed() {
		let mut form = TargetForm::new(&weight());
		assert_eq!(form.value, "", "nothing to delete first");
		assert_eq!(form.finish(), Err("Enter a number"));
		form.value = "200".into();
		form.apply(Edit::Unit(Unit::Pound));
		let target = form.finish().unwrap();
		assert_eq!(target.rule, Rule::new(Comparison::Below, 200.0));
		assert_eq!(target.label(Kind::Level), "under 200 lb");
		assert_eq!(TargetForm::edit(&target, None).finish(), Ok(target));

		form.apply(Edit::Window(Window::Rolling(7)));
		assert_eq!(
			form.finish().unwrap().label(Kind::Level),
			"7-day average under 200 lb"
		);
	}

	#[test]
	fn a_second_number_is_asked_for_only_when_it_is_needed() {
		let mut form = TargetForm::new(&protein());
		form.value = "150".into();
		form.apply(Edit::Comparison(Comparison::Near));
		assert_eq!(form.finish(), Err("Enter how far off it may be"));
		form.other = "15".into();
		let target = form.finish().unwrap();
		assert_eq!(target.rule, Rule::near(150.0, 15.0));
		assert_eq!(target.success, Success::often(5, 7));
		form.apply(Edit::Comparison(Comparison::AtLeast));
		assert_eq!(
			form.finish().unwrap().rule,
			Rule::new(Comparison::AtLeast, 150.0)
		);
	}

	#[test]
	fn how_often_follows_the_window_until_it_is_chosen() {
		let mut form = TargetForm::new(&protein());
		form.value = "1".into();
		form.apply(Edit::Window(Window::Week));
		assert_eq!(form.finish().unwrap().success, Success::in_a_row(4));
		form.met = "2".into();
		assert_eq!(form.finish().unwrap().success, Success::in_a_row(2));
		form.apply(Edit::Success(SuccessKind::Often));
		form.met = "9".into();
		assert!(form.finish().is_err(), "9 of 7");
		form.met = String::new();
		assert!(form.finish().is_err());
	}

	#[test]
	fn another_metric_keeps_a_number_that_can_be_one_of_it() {
		let mut form = TargetForm::new(&protein());
		form.value = "150".into();
		let fat = Metric::new("food.fat", "Fat", Group::Food, Unit::Gram, Kind::Flow);
		form.apply(Edit::Metric(Box::new(fat)));
		assert_eq!(form.value, "150");
		let sleep = Metric::new("s", "Sleep", Group::Sleep, Unit::Hour, Kind::Flow);
		form.apply(Edit::Metric(Box::new(sleep)));
		assert_eq!(form.value, "");
	}
}

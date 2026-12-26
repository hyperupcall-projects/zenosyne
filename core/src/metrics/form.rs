//! A target as it is being typed, for the screens that edit one.

use chrono::NaiveDate;

use super::{
	Agg, Comparison, Kind, MeasurementRule, Metric, Milestone, Success, SuccessKind, Target, Unit,
	Window, parse_number,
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

/// A milestone as it is being typed.
#[derive(Debug, Clone, PartialEq)]
pub struct MilestoneForm {
	pub id: String,
	pub value: String,
	pub other: String,
	added: Option<NaiveDate>,
	/// It has never had a number, so it is not one yet.
	new: bool,
}

/// A [`MeasurementRule`] with its numbers as text.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleForm {
	/// The rule it was, which the next one takes the place of.
	id: Option<String>,
	/// Everything the milestones share. The numbers in it are not looked at.
	form: TargetForm,
	/// Where it started. Empty for the first value.
	pub started_at: String,
	/// Whether that is what was measured, rather than what someone typed.
	started_at_measured: bool,
	/// In the order they were in when the form was opened, so that none moves
	/// while it is typed into.
	pub milestones: Vec<MilestoneForm>,
}

/// A change to a [`RuleForm`].
#[derive(Debug, Clone, PartialEq)]
pub enum RuleEdit {
	/// To what the milestones share.
	Shared(Edit),
	StartedAt(String),
	/// A milestone's number, by its ID.
	Value(String, String),
	/// The second one, for a rule with two.
	Other(String, String),
	Add,
	Remove(String),
}

impl RuleForm {
	pub fn change(&mut self, edit: RuleEdit, today: NaiveDate) {
		match edit {
			RuleEdit::Shared(edit) => self.apply(edit),
			RuleEdit::StartedAt(text) => {
				self.started_at = text;
				self.started_at_measured = false;
			}
			RuleEdit::Value(id, text) => self.set_value(&id, text),
			RuleEdit::Other(id, text) => self.set_other(&id, text),
			RuleEdit::Add => self.add(today),
			RuleEdit::Remove(id) => self.remove(&id),
		}
	}

	/// What an objective with this rule is called when it has no name of its
	/// own: "Weight under 200 lb", for the last of its milestones.
	pub fn name(&self) -> Option<String> {
		let rule = self.finish().ok()?;
		let target = rule.target(rule.milestones().last()?);
		let metric = self.form.metric()?;
		Some(format!("{} {}", metric.name, target.label(metric.kind)))
	}

	/// For a rule not there yet, whose one number `form` may already have.
	pub fn new(form: TargetForm, started_at: String, today: NaiveDate) -> Self {
		let mut rule = Self {
			id: None,
			started_at,
			started_at_measured: true,
			milestones: Vec::new(),
			form,
		};
		rule.add(today);
		rule.milestones[0].value.clone_from(&rule.form.value);
		rule.milestones[0].other.clone_from(&rule.form.other);
		rule
	}

	pub fn edit(rule: &MeasurementRule, metric: Option<&Metric>) -> Self {
		let second = rule.first_target().rule.is.second().is_some();
		Self {
			id: Some(rule.id.clone()),
			form: TargetForm::edit(rule.first_target(), metric),
			started_at: rule.started_at.map(typed).unwrap_or_default(),
			started_at_measured: false,
			milestones: rule
				.milestones()
				.iter()
				.map(|milestone| MilestoneForm {
					id: milestone.id.clone(),
					value: typed(milestone.value),
					other: if second {
						typed(milestone.other)
					} else {
						String::new()
					},
					added: milestone.added,
					new: false,
				})
				.collect(),
		}
	}

	/// What the milestones share, for the fields that edit it.
	pub fn shared(&self) -> &TargetForm {
		&self.form
	}

	/// Changes what the milestones share. A number is each milestone's own
	/// (see [`Self::set_value`]).
	pub fn apply(&mut self, edit: Edit) {
		let unit = self.form.target.unit.clone();
		self.form.apply(edit);
		// A typed number stays as it is in any unit. A measured one is what it
		// is in only one.
		if self.started_at_measured
			&& let Some(value) = parse_number(&self.started_at)
				.filter(|_| unit != self.form.target.unit)
				.and_then(|value| unit.convert(value, &self.form.target.unit))
		{
			self.started_at = typed((value * 10.0).round() / 10.0);
		}
		if self.form.target.rule.is.second().is_none() {
			for milestone in &mut self.milestones {
				milestone.other.clear();
			}
		}
	}

	/// Goes on with another measurement, whose rule starts out as `form`. The
	/// milestones stay if their numbers can be ones of it.
	pub fn change_measurement(&mut self, form: TargetForm, started_at: String) {
		let keeps = self.form.target.unit.converts_to(&form.target.unit);
		self.form = form;
		self.started_at = started_at;
		self.started_at_measured = true;
		if !keeps {
			self.milestones.truncate(1);
			for milestone in &mut self.milestones {
				milestone.value.clear();
				milestone.other.clear();
			}
		}
	}

	/// An empty milestone at the end.
	pub fn add(&mut self, today: NaiveDate) {
		let Milestone { id, added, .. } = Milestone::new(0.0, 0.0, today);
		self.milestones.push(MilestoneForm {
			id,
			value: String::new(),
			other: String::new(),
			added,
			new: true,
		});
	}

	fn milestone(&mut self, id: &str) -> Option<&mut MilestoneForm> {
		self.milestones.iter_mut().find(|each| each.id == id)
	}

	pub fn set_value(&mut self, id: &str, text: String) {
		if let Some(milestone) = self.milestone(id) {
			milestone.value = text;
		}
	}

	pub fn set_other(&mut self, id: &str, text: String) {
		if let Some(milestone) = self.milestone(id) {
			milestone.other = text;
		}
	}

	/// Takes a milestone away, unless it is the only one.
	pub fn remove(&mut self, id: &str) {
		if self.milestones.len() > 1 {
			self.milestones.retain(|milestone| milestone.id != id);
		}
	}

	/// The milestones with something in them. One just added is not missing a
	/// number until something is typed, as long as there is another.
	fn filled(&self) -> impl Iterator<Item = &MilestoneForm> {
		let any = self.milestones.iter().any(|each| !each.new);
		self.milestones.iter().filter(move |each| {
			!(any && each.new && each.value.trim().is_empty() && each.other.trim().is_empty())
		})
	}

	/// The rule, once there is enough to go on.
	pub fn finish(&self) -> Result<MeasurementRule, &'static str> {
		let mut milestones = Vec::new();
		let mut target = None;
		for each in self.filled() {
			let mut form = self.form.clone();
			form.value.clone_from(&each.value);
			form.other.clone_from(&each.other);
			let one = form.finish()?;
			milestones.push(Milestone {
				id: each.id.clone(),
				value: one.rule.value,
				other: one.rule.other,
				added: each.added,
			});
			target.get_or_insert(one);
		}
		let started_at = match self.started_at.trim() {
			"" => None,
			text => Some(parse_number(text).ok_or("Enter a number to start at, or nothing")?),
		};
		let target = target.ok_or("Enter a number")?;
		MeasurementRule::with(self.id.clone(), target, started_at, milestones)
			.ok_or("Enter a number")
	}

	/// Goes on editing `rule`, which it has been saved as.
	pub fn saved(&mut self, rule: &MeasurementRule) {
		self.id = Some(rule.id.clone());
		for milestone in &mut self.milestones {
			milestone.new &= !rule
				.milestones()
				.iter()
				.any(|saved| saved.id == milestone.id);
		}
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

	#[test]
	fn a_measured_start_follows_the_unit_and_a_typed_one_does_not() {
		let today = NaiveDate::from_ymd_opt(2030, 5, 1).unwrap();
		let mut form = RuleForm::new(TargetForm::new(&weight()), "95".into(), today);
		form.change(RuleEdit::Shared(Edit::Unit(Unit::Pound)), today);
		assert_eq!(form.started_at, "209.4");
		form.change(RuleEdit::StartedAt("210".into()), today);
		form.change(RuleEdit::Shared(Edit::Unit(Unit::Kilogram)), today);
		assert_eq!(form.started_at, "210");
	}

	#[test]
	fn a_rule_gains_milestones_as_they_are_typed() {
		let today = NaiveDate::from_ymd_opt(2030, 5, 1).unwrap();
		let mut form = RuleForm::new(TargetForm::new(&weight()), String::new(), today);
		assert_eq!(form.finish(), Err("Enter a number"));
		form.apply(Edit::Unit(Unit::Pound));
		let first = form.milestones[0].id.clone();
		form.set_value(&first, "200".into());
		form.started_at = "a lot".into();
		assert!(form.finish().is_err());
		form.started_at = "220".into();
		let rule = form.finish().unwrap();
		assert_eq!(rule.started_at, Some(220.0));
		form.saved(&rule);

		// An empty one waits, and does not hold up the others.
		form.add(today);
		assert_eq!(form.finish().as_ref(), Ok(&rule));
		let second = form.milestones[1].id.clone();
		form.set_value(&second, "19x".into());
		assert_eq!(form.finish(), Err("Enter a number"));
		form.set_value(&second, "190".into());
		let two = form.finish().unwrap();
		assert_eq!(form.name().as_deref(), Some("Weight under 190 lb"));
		assert_eq!((&two.id, two.milestones().len()), (&rule.id, 2));
		form.saved(&two);
		// Clearing it to type another number does not take it away.
		form.set_value(&second, String::new());
		assert_eq!(form.finish(), Err("Enter a number"));
		form.set_value(&second, "210".into());
		let turned = form.finish().unwrap();
		assert_eq!(turned.milestones()[0].id, second, "the nearer one first");
		assert_eq!(form.milestones[0].id, first, "the form stays as it was");
		form.remove(&second);
		assert_eq!(form.finish().unwrap(), rule);
		assert_eq!(RuleForm::edit(&rule, Some(&weight())).finish(), Ok(rule));
	}
}

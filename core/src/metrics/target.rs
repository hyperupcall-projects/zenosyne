//! A rule a metric is held against, and how often it has to hold.
//!
//! These are saved inside other things (an objective, a habit, a widget) that
//! devices merge field by field, so every shape a rule can take has the same
//! fields. Half of one device's rule and half of another's is then still a
//! rule.

use serde::{Deserialize, Serialize};

use super::units::close;
use super::{Agg, Kind, Metric, MetricKey, Unit, Window};

/// What a value is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
	Below,
	AtMost,
	#[default]
	AtLeast,
	Above,
	/// From one value to another, both included.
	Between,
	/// A value, give or take another.
	Near,
}

impl Comparison {
	pub const ALL: [Self; 6] = [
		Self::Below,
		Self::AtMost,
		Self::AtLeast,
		Self::Above,
		Self::Between,
		Self::Near,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Below => "Under",
			Self::AtMost => "At most",
			Self::AtLeast => "At least",
			Self::Above => "Over",
			Self::Between => "Between",
			Self::Near => "Close to",
		}
	}

	/// What the second number is, for the ones that have it.
	pub fn second(self) -> Option<&'static str> {
		match self {
			Self::Between => Some("and"),
			Self::Near => Some("±"),
			_ => None,
		}
	}
}

/// A comparison with its numbers, in the unit they were typed in: 200 lb is
/// kept as 200, and never comes back as 199.99.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
	pub is: Comparison,
	pub value: f64,
	/// The upper end of [`Comparison::Between`], or how far off
	/// [`Comparison::Near`] may be.
	#[serde(skip_serializing_if = "is_zero")]
	pub other: f64,
}

#[allow(
	clippy::trivially_copy_pass_by_ref,
	reason = "serde passes a reference"
)]
fn is_zero(value: &f64) -> bool {
	*value == 0.0
}

impl Rule {
	pub fn new(is: Comparison, value: f64) -> Self {
		Self {
			is,
			value,
			other: 0.0,
		}
	}

	pub fn between(low: f64, high: f64) -> Self {
		Self {
			is: Comparison::Between,
			value: low,
			other: high,
		}
	}

	pub fn near(value: f64, tolerance: f64) -> Self {
		Self {
			is: Comparison::Near,
			value,
			other: tolerance,
		}
	}

	/// The lowest and highest values that are fine.
	pub fn band(&self) -> (Option<f64>, Option<f64>) {
		match self.is {
			Comparison::Below | Comparison::AtMost => (None, Some(self.value)),
			Comparison::AtLeast | Comparison::Above => (Some(self.value), None),
			Comparison::Between => (
				Some(self.value.min(self.other)),
				Some(self.value.max(self.other)),
			),
			Comparison::Near => {
				let off = self.other.abs();
				(Some(self.value - off), Some(self.value + off))
			}
		}
	}

	pub fn holds(&self, value: f64) -> bool {
		let (low, high) = self.band();
		// A limit itself is outside of "under" and "over", and inside of the
		// others, whichever side of it rounding left the value on.
		let edge = !matches!(self.is, Comparison::Below | Comparison::Above);
		let above = low.is_none_or(|low| if close(value, low) { edge } else { value > low });
		let under = high.is_none_or(|high| {
			if close(value, high) {
				edge
			} else {
				value < high
			}
		});
		above && under
	}

	/// Whether an amount that can only grow has already settled it.
	pub(super) fn settled(&self, so_far: f64) -> Option<bool> {
		let (low, high) = self.band();
		if high.is_some() {
			// Past the upper limit it cannot come back; short of it, it still
			// can go past.
			let over = !Self {
				is: if self.is == Comparison::Below {
					Comparison::Below
				} else {
					Comparison::AtMost
				},
				value: high.unwrap_or_default(),
				other: 0.0,
			}
			.holds(so_far);
			return over.then_some(false);
		}
		low?;
		self.holds(so_far).then_some(true)
	}

	/// "under 200 lb", "150 g ± 15".
	pub fn label(&self, unit: &Unit) -> String {
		let show = |value| unit.show(value);
		match self.is {
			Comparison::Below => format!("under {}", show(self.value)),
			Comparison::AtMost => format!("at most {}", show(self.value)),
			Comparison::AtLeast => format!("at least {}", show(self.value)),
			Comparison::Above => format!("over {}", show(self.value)),
			Comparison::Between => {
				let (low, high) = self.band();
				format!(
					"{} to {}",
					unit.number(low.unwrap_or_default()),
					show(high.unwrap_or_default())
				)
			}
			Comparison::Near => format!("{} ± {}", show(self.value), unit.number(self.other.abs())),
		}
	}

	/// Why it cannot be used, if it cannot.
	pub fn validate(&self) -> Result<(), &'static str> {
		if !self.value.is_finite() || !self.other.is_finite() {
			return Err("Enter a number");
		}
		if self.is == Comparison::Near && self.other <= 0.0 {
			return Err("Enter how far off it may be");
		}
		Ok(())
	}
}

/// How often a rule has to hold before a goal is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuccessKind {
	/// It holds now.
	#[default]
	Now,
	/// In so many of the last periods.
	Often,
	/// In so many periods in a row.
	InARow,
}

impl SuccessKind {
	pub const ALL: [Self; 3] = [Self::Now, Self::Often, Self::InARow];

	pub fn label(self) -> &'static str {
		match self {
			Self::Now => "As soon as it holds",
			Self::Often => "Most of the time",
			Self::InARow => "Several in a row",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Success {
	pub kind: SuccessKind,
	/// How many periods it has to hold in.
	pub met: u32,
	/// Out of how many, for [`SuccessKind::Often`].
	pub of: u32,
}

impl Default for Success {
	fn default() -> Self {
		Self {
			kind: SuccessKind::Now,
			met: 1,
			of: 1,
		}
	}
}

impl Success {
	pub fn often(met: u32, of: u32) -> Self {
		Self {
			kind: SuccessKind::Often,
			met,
			of,
		}
	}

	pub fn in_a_row(met: u32) -> Self {
		Self {
			kind: SuccessKind::InARow,
			met,
			of: met,
		}
	}

	/// What to start with: a reading has arrived once it is there, and an
	/// amount has to be kept up.
	pub fn usual(kind: Kind, window: Window) -> Self {
		match (kind, window) {
			(Kind::Level, _) => Self::default(),
			(Kind::Flow, Window::Day | Window::Rolling(_)) => Self::often(5, 7),
			(Kind::Flow, Window::Week) => Self::in_a_row(4),
			(Kind::Flow, Window::Month) => Self::in_a_row(3),
		}
	}

	/// The numbers, made to fit: at least one, and no more than there are.
	pub fn counts(&self) -> (u32, u32) {
		let of = self.of.clamp(1, 366);
		match self.kind {
			SuccessKind::Often => (self.met.clamp(1, of), of),
			_ => (self.met.clamp(1, 366), self.met.clamp(1, 366)),
		}
	}
}

/// A metric held against a rule.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Target {
	pub metric: MetricKey,
	pub window: Window,
	pub agg: Agg,
	pub rule: Rule,
	/// The unit the rule's numbers are in, as they were typed.
	pub unit: Unit,
	pub success: Success,
}

impl Target {
	/// A target to start from: what usually suits the metric, with its number
	/// still to fill in.
	pub fn for_metric(metric: &Metric) -> Self {
		Self {
			metric: metric.key.clone(),
			window: Window::Day,
			agg: Agg::usual(metric.kind),
			rule: Rule::new(
				match (metric.kind, metric.better) {
					(Kind::Level, super::Better::Higher) => Comparison::AtLeast,
					(Kind::Level, _) => Comparison::Below,
					(Kind::Flow, super::Better::Lower) => Comparison::AtMost,
					(Kind::Flow, _) => Comparison::AtLeast,
				},
				0.0,
			),
			unit: metric.shown.clone(),
			success: Success::usual(metric.kind, Window::Day),
		}
	}

	/// "under 200 lb", "at most 0 min a week", "150 g ± 15 a day".
	pub fn label(&self, kind: Kind) -> String {
		let rule = self.rule.label(&self.unit);
		match (kind, self.agg, self.window) {
			(Kind::Level, Agg::Latest, _) => rule,
			(Kind::Level, agg, window) => {
				let what = match agg {
					Agg::Mean => "average",
					Agg::Min => "lowest",
					_ => "highest",
				};
				match window {
					Window::Rolling(days) => format!("{days}-day {what} {rule}"),
					window => format!("{what} {rule} {}", window.per()),
				}
			}
			(Kind::Flow, Agg::Sum | Agg::Latest, window) => format!("{rule} {}", window.per()),
			(Kind::Flow, _, Window::Day) => format!("{rule} a day"),
			(Kind::Flow, agg, window) => {
				format!("{} {rule} {}", agg.label(kind).to_lowercase(), window.per())
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_limit_is_in_or_out_by_its_comparison_despite_rounding() {
		let there_and_back = Unit::Kilogram
			.convert(
				Unit::Pound.convert(200.0, &Unit::Kilogram).unwrap(),
				&Unit::Pound,
			)
			.unwrap();
		for value in [200.0, there_and_back, 200.0 + 1e-10, 200.0 - 1e-10] {
			assert!(!Rule::new(Comparison::Below, 200.0).holds(value));
			assert!(Rule::new(Comparison::AtMost, 200.0).holds(value));
			assert!(Rule::new(Comparison::AtLeast, 200.0).holds(value));
			assert!(!Rule::new(Comparison::Above, 200.0).holds(value));
		}
		assert!(Rule::new(Comparison::Below, 200.0).holds(199.9));
		assert!(!Rule::new(Comparison::AtMost, 0.0).holds(0.01));
		assert!(Rule::new(Comparison::AtMost, 0.0).holds(0.0));
		let protein = Rule::near(150.0, 15.0);
		assert!(protein.holds(135.0) && protein.holds(165.0));
		assert!(!protein.holds(134.0) && !protein.holds(166.0));
		assert!(
			Rule::between(165.0, 135.0).holds(150.0),
			"either way around"
		);
	}

	#[test]
	fn a_growing_amount_settles_a_rule_only_when_it_cannot_change_again() {
		let at_most = Rule::new(Comparison::AtMost, 30.0);
		assert_eq!(at_most.settled(30.0), None);
		assert_eq!(at_most.settled(31.0), Some(false));
		assert_eq!(Rule::new(Comparison::AtMost, 0.0).settled(0.0), None);
		assert_eq!(
			Rule::new(Comparison::Below, 30.0).settled(30.0),
			Some(false)
		);
		let at_least = Rule::new(Comparison::AtLeast, 30.0);
		assert_eq!(at_least.settled(29.0), None);
		assert_eq!(at_least.settled(30.0), Some(true));
		let near = Rule::near(150.0, 15.0);
		assert_eq!(
			near.settled(150.0),
			None,
			"there is still time to overdo it"
		);
		assert_eq!(near.settled(170.0), Some(false));
	}

	#[test]
	fn a_target_says_what_it_asks_for() {
		let target = |rule, unit, window, agg| Target {
			rule,
			unit,
			window,
			agg,
			..Target::default()
		};
		let below = Rule::new(Comparison::Below, 200.0);
		assert_eq!(
			target(below, Unit::Pound, Window::Day, Agg::Latest).label(Kind::Level),
			"under 200 lb"
		);
		assert_eq!(
			target(below, Unit::Pound, Window::Rolling(7), Agg::Mean).label(Kind::Level),
			"7-day average under 200 lb"
		);
		assert_eq!(
			target(
				Rule::new(Comparison::AtMost, 0.0),
				Unit::Minute,
				Window::Week,
				Agg::Sum
			)
			.label(Kind::Flow),
			"at most 0 min a week"
		);
		assert_eq!(
			target(Rule::near(150.0, 15.0), Unit::Gram, Window::Day, Agg::Sum).label(Kind::Flow),
			"150 g ± 15 a day"
		);
	}

	#[test]
	fn a_rule_keeps_the_number_that_was_typed_and_survives_missing_fields() {
		let target = Target {
			metric: MetricKey::weight(),
			rule: Rule::new(Comparison::Below, 200.0),
			unit: Unit::Pound,
			..Target::default()
		};
		let json = serde_json::to_value(&target).unwrap();
		assert_eq!(json["rule"]["value"], 200.0);
		assert_eq!(json["unit"], "lb");
		assert_eq!(serde_json::from_value::<Target>(json).unwrap(), target);
		let partial: Target =
			serde_json::from_value(serde_json::json!({"rule": {"is": "between"}})).unwrap();
		assert_eq!(partial.rule.is, Comparison::Between);
	}
}

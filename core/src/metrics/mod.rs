//! Numbers from everywhere in the app, read the same way.
//!
//! A **metric** ([`Metric`]) says what is counted, in which unit, and whether
//! its values add up. A **series** ([`Reader::series`]) is its values over
//! time. A **target** ([`Target`]) holds a series against a rule, such as
//! "under 200 lb", "0 minutes a week" or "150 g a day, give or take 15".
//! Goals, habits and dashboards all read numbers through here.
//!
//! What another feature records stays where it is: protein is worked out from
//! the food diary, minutes from the work log, and so on ([`sources`]). Only
//! numbers with no other home are kept here, as readings ([`store`]). So no
//! number is ever in two places that can disagree.
//!
//! Results are worked out when they are looked at and never stored.
//!
//! Two things hold for everything here:
//!
//! - A day runs from midnight to midnight, whatever hour the timeline's day
//!   ends at. That setting only moves what is planned.
//! - A week is always seven days. It never follows the calendar's first day
//!   of the week; see [`Window::periods`].
//!
//! A day nothing was recorded on is unknown, which is neither met nor missed.

mod catalog;
mod form;
pub mod habits;
pub mod objectives;
mod results;
mod series;
mod sources;
pub mod store;
mod target;
#[cfg(test)]
mod tests;
mod units;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub use catalog::{Better, Group, Kind, Metric};
pub use form::{Edit, TargetForm};
pub use objectives::{Evidence, Measured, ObjectiveRule};
pub use results::{Crossing, PeriodResult, Results, State};
pub use series::{Agg, Bucket, Period, Point, Window};
pub use sources::{HISTORY, Reader};
pub use store::{Definition, Reading, Store};
pub use target::{Comparison, Rule, Success, SuccessKind, Target};
pub use units::{Dimension, Unit, parse_number};

type Result<T> = std::result::Result<T, String>;

/// What the screens that use metrics keep at hand: how the objectives
/// measured by one stand, and everything there is to choose from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Current {
	pub objectives: BTreeMap<u64, Measured>,
	pub catalog: Vec<Metric>,
}

impl Current {
	pub fn metric(&self, key: &MetricKey) -> Option<&Metric> {
		self.catalog.iter().find(|metric| metric.key == *key)
	}
}

/// Reads [`Current`] from the database at `path`. It goes through a lot, so it
/// belongs on a worker.
pub fn current(path: &Path, today: NaiveDate) -> Result<Current> {
	let config: crate::config::Config = crate::settings::load(path, |_| {})
		.map_err(|error| error.to_string())?
		.value;
	Ok(Current {
		objectives: objectives::measure(path, &config.projects, today)?,
		catalog: Reader::recent(path, today)?.catalog()?,
	})
}

/// Names a metric for good: `body.weight`, `food.protein`,
/// `screen.app:com.instagram.android`, `custom:3f…`. What it is called and
/// which unit it is shown in can change; this cannot.
///
/// A key this build does not know, from a newer one, is kept as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MetricKey(String);

impl MetricKey {
	pub fn new(key: impl Into<String>) -> Self {
		Self(key.into())
	}

	/// The body's weight, which the Food Tracker also reads and writes.
	pub fn weight() -> Self {
		Self::new("body.weight")
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}

	/// What comes before the colon, and what after: an app, a habit.
	pub fn parts(&self) -> (&str, Option<&str>) {
		match self.0.split_once(':') {
			Some((name, subject)) => (name, Some(subject)),
			None => (&self.0, None),
		}
	}
}

impl fmt::Display for MetricKey {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.0)
	}
}

impl From<&str> for MetricKey {
	fn from(key: &str) -> Self {
		Self::new(key)
	}
}

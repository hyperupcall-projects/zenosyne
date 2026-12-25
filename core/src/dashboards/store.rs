//! Where dashboards are kept, and changing them.
//!
//! Every change is a [`Change`]: the rows to write and to delete. Applying one
//! to a [`Library`] gives the change that takes it back, which is all undo
//! needs, and [`Store::save`] writes the same rows to the database.

use std::path::{Path, PathBuf};

use rusqlite::TransactionBehavior;
use serde_json::Value;

use super::{Body, Dashboard, Range, Template, Widget};
use crate::metrics::Metric;
use crate::settings::schema::{DASHBOARD_WIDGETS, DASHBOARDS};
use crate::task_db::{self, Database, keys};

type Result<T> = std::result::Result<T, String>;

/// Every dashboard, with its widgets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Library {
	/// In the order they are listed.
	pub dashboards: Vec<Dashboard>,
	/// Those of every dashboard, each one's in order.
	pub widgets: Vec<Widget>,
}

/// Rows to write and to delete.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
	pub dashboards: Vec<Dashboard>,
	pub widgets: Vec<Widget>,
	pub gone_dashboards: Vec<String>,
	pub gone_widgets: Vec<String>,
}

impl Change {
	pub fn is_empty(&self) -> bool {
		*self == Self::default()
	}

	fn dashboard(dashboard: Dashboard) -> Self {
		Self {
			dashboards: vec![dashboard],
			..Self::default()
		}
	}

	fn widget(widget: Widget) -> Self {
		Self {
			widgets: vec![widget],
			..Self::default()
		}
	}
}

fn new_id() -> String {
	crate::food::new_id()
}

/// The positions that put something at `index` among `others`: its own, and
/// new ones for all of them when there is no room left between two.
fn place(others: &[f64], index: usize) -> (f64, Option<Vec<f64>>) {
	let index = index.min(others.len());
	let before = index.checked_sub(1).and_then(|index| others.get(index));
	let after = others.get(index);
	let position = match (before, after) {
		(None, None) => 1.0,
		(Some(before), None) => before + 1.0,
		(None, Some(after)) => after - 1.0,
		(Some(before), Some(after)) => (before + after) / 2.0,
	};
	let fits = before.is_none_or(|before| *before < position)
		&& after.is_none_or(|after| position < *after);
	if fits {
		return (position, None);
	}
	let spread = (0..others.len())
		.map(|other| (other + usize::from(other >= index)) as f64 + 1.0)
		.collect();
	(index as f64 + 1.0, Some(spread))
}

impl Library {
	fn sort(&mut self) {
		self.dashboards.sort_by(|a, b| {
			a.position
				.total_cmp(&b.position)
				.then_with(|| a.id.cmp(&b.id))
		});
		self.widgets.sort_by(|a, b| {
			a.position
				.total_cmp(&b.position)
				.then_with(|| a.id.cmp(&b.id))
		});
	}

	pub fn dashboard(&self, id: &str) -> Option<&Dashboard> {
		self.dashboards.iter().find(|dashboard| dashboard.id == id)
	}

	pub fn widget(&self, id: &str) -> Option<&Widget> {
		self.widgets.iter().find(|widget| widget.id == id)
	}

	/// The widgets of dashboard `id`, in order.
	pub fn widgets_of(&self, id: &str) -> impl Iterator<Item = &Widget> {
		self.widgets
			.iter()
			.filter(move |widget| widget.dashboard == id)
	}

	/// Makes `change`, and says how to take it back.
	pub fn apply(&mut self, change: &Change) -> Change {
		let mut undo = Change::default();
		for id in &change.gone_dashboards {
			undo.dashboards.extend(self.dashboard(id).cloned());
			self.dashboards.retain(|dashboard| dashboard.id != *id);
		}
		for id in &change.gone_widgets {
			undo.widgets.extend(self.widget(id).cloned());
			self.widgets.retain(|widget| widget.id != *id);
		}
		for dashboard in &change.dashboards {
			match self
				.dashboards
				.iter_mut()
				.find(|known| known.id == dashboard.id)
			{
				Some(known) => undo
					.dashboards
					.push(std::mem::replace(known, dashboard.clone())),
				None => {
					undo.gone_dashboards.push(dashboard.id.clone());
					self.dashboards.push(dashboard.clone());
				}
			}
		}
		for widget in &change.widgets {
			match self.widgets.iter_mut().find(|known| known.id == widget.id) {
				Some(known) => undo.widgets.push(std::mem::replace(known, widget.clone())),
				None => {
					undo.gone_widgets.push(widget.id.clone());
					self.widgets.push(widget.clone());
				}
			}
		}
		self.sort();
		undo
	}

	/// `name`, or that with a number after it if one is already called so.
	fn free_name(&self, name: &str) -> String {
		let taken = |name: &str| {
			self.dashboards
				.iter()
				.any(|dashboard| dashboard.name == name)
		};
		if !taken(name) {
			return name.to_owned();
		}
		(2..)
			.map(|number| format!("{name} {number}"))
			.find(|name| !taken(name))
			.unwrap_or_default()
	}

	fn last_position(&self) -> f64 {
		self.dashboards
			.last()
			.map_or(1.0, |dashboard| dashboard.position + 1.0)
	}

	fn page(&self, name: &str, range: Range, bodies: Vec<Body>, position: f64) -> (String, Change) {
		let id = new_id();
		let widgets = bodies
			.into_iter()
			.enumerate()
			.map(|(index, body)| Widget {
				id: new_id(),
				dashboard: id.clone(),
				position: index as f64 + 1.0,
				body,
			})
			.collect();
		let change = Change {
			dashboards: vec![Dashboard {
				id: id.clone(),
				name: self.free_name(name),
				range,
				position,
			}],
			widgets,
			..Change::default()
		};
		(id, change)
	}

	/// A new dashboard at the end of the list, and its ID.
	pub fn create(&self, template: Template, catalog: &[Metric]) -> (String, Change) {
		self.page(
			template.name(),
			template.range(),
			template.widgets(catalog),
			self.last_position(),
		)
	}

	/// A copy of dashboard `id` right after it.
	pub fn duplicate(&self, id: &str) -> Option<(String, Change)> {
		let index = self
			.dashboards
			.iter()
			.position(|dashboard| dashboard.id == id)?;
		let original = &self.dashboards[index];
		let bodies = self
			.widgets_of(id)
			.map(|widget| widget.body.clone())
			.collect();
		let positions: Vec<f64> = self.dashboards.iter().map(|one| one.position).collect();
		let (position, spread) = place(&positions, index + 1);
		let (id, mut change) = self.page(
			&format!("{} copy", original.name),
			original.range,
			bodies,
			position,
		);
		change
			.dashboards
			.extend(self.spread_dashboards(spread, None));
		Some((id, change))
	}

	/// Every dashboard but `without`, at the positions `spread` gives.
	fn spread_dashboards(&self, spread: Option<Vec<f64>>, without: Option<&str>) -> Vec<Dashboard> {
		self.dashboards
			.iter()
			.filter(|dashboard| Some(dashboard.id.as_str()) != without)
			.zip(spread.into_iter().flatten())
			.map(|(dashboard, position)| Dashboard {
				position,
				..dashboard.clone()
			})
			.collect()
	}

	pub fn rename(&self, id: &str, name: &str) -> Change {
		let name = name.trim();
		match self.dashboard(id) {
			Some(dashboard) if !name.is_empty() && dashboard.name != name => {
				Change::dashboard(Dashboard {
					name: name.into(),
					..dashboard.clone()
				})
			}
			_ => Change::default(),
		}
	}

	pub fn set_range(&self, id: &str, range: Range) -> Change {
		match self.dashboard(id) {
			Some(dashboard) if dashboard.range != range => Change::dashboard(Dashboard {
				range,
				..dashboard.clone()
			}),
			_ => Change::default(),
		}
	}

	/// Deletes a dashboard and everything on it.
	pub fn delete(&self, id: &str) -> Change {
		Change {
			gone_dashboards: vec![id.to_owned()],
			gone_widgets: self
				.widgets_of(id)
				.map(|widget| widget.id.clone())
				.collect(),
			..Change::default()
		}
	}

	/// Moves a dashboard one up or down the list.
	pub fn move_dashboard(&self, id: &str, down: bool) -> Change {
		let Some(index) = self
			.dashboards
			.iter()
			.position(|dashboard| dashboard.id == id)
		else {
			return Change::default();
		};
		let to = if down {
			index + 1
		} else {
			index.wrapping_sub(1)
		};
		if to >= self.dashboards.len() {
			return Change::default();
		}
		let others: Vec<f64> = self
			.dashboards
			.iter()
			.filter(|dashboard| dashboard.id != id)
			.map(|dashboard| dashboard.position)
			.collect();
		let (position, spread) = place(&others, to);
		let mut change = Change::dashboard(Dashboard {
			position,
			..self.dashboards[index].clone()
		});
		change
			.dashboards
			.extend(self.spread_dashboards(spread, Some(id)));
		change
	}

	/// A widget showing `body` at the end of `dashboard`, and its ID.
	pub fn add_widget(&self, dashboard: &str, body: Body) -> (String, Change) {
		let count = self.widgets_of(dashboard).count();
		self.insert(dashboard, body, count)
	}

	fn insert(&self, dashboard: &str, body: Body, index: usize) -> (String, Change) {
		let id = new_id();
		let widget = Widget {
			id: id.clone(),
			dashboard: dashboard.to_owned(),
			position: 0.0,
			body,
		};
		(id, self.put_at(widget, index))
	}

	/// Puts `widget` at `index` among the others on its dashboard.
	fn put_at(&self, widget: Widget, index: usize) -> Change {
		let others: Vec<&Widget> = self
			.widgets_of(&widget.dashboard)
			.filter(|other| other.id != widget.id)
			.collect();
		let positions: Vec<f64> = others.iter().map(|other| other.position).collect();
		let (position, spread) = place(&positions, index);
		let mut change = Change::widget(Widget { position, ..widget });
		change
			.widgets
			.extend(others.into_iter().zip(spread.into_iter().flatten()).map(
				|(other, position)| Widget {
					position,
					..other.clone()
				},
			));
		change
	}

	/// Has widget `id` show `body`.
	pub fn set_body(&self, id: &str, body: Body) -> Change {
		match self.widget(id) {
			Some(widget) if widget.body != body => Change::widget(Widget {
				body,
				..widget.clone()
			}),
			_ => Change::default(),
		}
	}

	pub fn remove_widget(&self, id: &str) -> Change {
		Change {
			gone_widgets: vec![id.to_owned()],
			..Change::default()
		}
	}

	fn index_of(&self, widget: &Widget) -> usize {
		self.widgets_of(&widget.dashboard)
			.position(|other| other.id == widget.id)
			.unwrap_or_default()
	}

	/// A copy of widget `id` right after it.
	pub fn duplicate_widget(&self, id: &str) -> Option<(String, Change)> {
		let widget = self.widget(id)?;
		Some(self.insert(
			&widget.dashboard,
			widget.body.clone(),
			self.index_of(widget) + 1,
		))
	}

	/// Moves widget `id` one place earlier or later.
	pub fn step_widget(&self, id: &str, later: bool) -> Change {
		let Some(widget) = self.widget(id) else {
			return Change::default();
		};
		let index = self.index_of(widget);
		let to = if later {
			index + 1
		} else {
			index.wrapping_sub(1)
		};
		if to >= self.widgets_of(&widget.dashboard).count() {
			return Change::default();
		}
		self.put_at(widget.clone(), to)
	}

	/// Puts widget `id` where widget `onto` is, which makes room for it.
	pub fn drop_widget(&self, id: &str, onto: &str) -> Change {
		let (Some(widget), Some(onto)) = (self.widget(id), self.widget(onto)) else {
			return Change::default();
		};
		if widget.id == onto.id || widget.dashboard != onto.dashboard {
			return Change::default();
		}
		self.put_at(widget.clone(), self.index_of(onto))
	}

	/// Moves widget `id` to the end of another dashboard.
	pub fn send_widget(&self, id: &str, dashboard: &str) -> Change {
		match self.widget(id) {
			Some(widget)
				if widget.dashboard != dashboard && self.dashboard(dashboard).is_some() =>
			{
				self.put_at(
					Widget {
						dashboard: dashboard.to_owned(),
						..widget.clone()
					},
					usize::MAX,
				)
			}
			_ => Change::default(),
		}
	}
}

/// The database dashboards are kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
	path: PathBuf,
}

impl Store {
	/// This device's database.
	pub fn open() -> Result<Self> {
		task_db::path()
			.map(Self::at)
			.ok_or_else(|| "There is nowhere to keep dashboards on this device.".into())
	}

	pub fn at(path: impl Into<PathBuf>) -> Self {
		Self { path: path.into() }
	}

	pub fn path(&self) -> &Path {
		&self.path
	}

	pub fn load(&self) -> Result<Library> {
		let mut database = Database::open(&self.path)?;
		let db = database.connection();
		let mut library = Library {
			dashboards: DASHBOARDS.parsed(db, "", [])?,
			widgets: DASHBOARD_WIDGETS.parsed(db, "", [])?,
		};
		library.sort();
		Ok(library)
	}

	/// The dashboard this device had open last.
	pub fn last_open(&self) -> Option<String> {
		task_db::read_document(&self.path, keys::DASHBOARD)
			.inspect_err(|error| log::warn!("could not read which dashboard was open: {error}"))
			.ok()
			.flatten()
	}

	pub fn remember(&self, id: &str) -> Result<()> {
		task_db::write_document(&self.path, keys::DASHBOARD, id).map_err(|error| error.to_string())
	}

	/// Writes a change's rows, all or none of them.
	pub fn save(&self, change: &Change) -> Result<()> {
		if change.is_empty() {
			return Ok(());
		}
		let text = |error: rusqlite::Error| error.to_string();
		let mut database = Database::open(&self.path)?;
		let tx = database
			.connection()
			.transaction_with_behavior(TransactionBehavior::Immediate)
			.map_err(text)?;
		for id in &change.gone_widgets {
			DASHBOARD_WIDGETS
				.delete(&tx, &[Value::from(id.as_str())])
				.map_err(text)?;
		}
		for id in &change.gone_dashboards {
			DASHBOARDS
				.delete(&tx, &[Value::from(id.as_str())])
				.map_err(text)?;
		}
		for dashboard in &change.dashboards {
			DASHBOARDS.put(&tx, dashboard)?;
		}
		for widget in &change.widgets {
			DASHBOARD_WIDGETS.put(&tx, widget)?;
		}
		tx.commit().map_err(text)
	}
}

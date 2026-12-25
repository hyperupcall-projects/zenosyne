//! The dashboards page: what is open on it and what every button does.
//!
//! Both apps keep one [`Page`], draw it, and send it an [`Act`] for whatever
//! the person does. It answers with the [`Effect`]s to carry out: what to
//! save, what to read again, what to sound. So the two behave alike, and all
//! of it can be tried without a window.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

use super::store::{Change, Library, Store};
use super::view::Moment;
use super::{
	Body, Dashboard, Height, Range, Template, View, Widget, WidgetEdit, WidgetForm, WidgetKind,
};
use crate::calendar::first_day::FirstDayOfWeek;
use crate::metrics::{Metric, Reading, Unit, parse_number};
use crate::motion::Cue;

/// The moment something is done, and the settings it depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
	pub at: NaiveDateTime,
	pub first_day: FirstDayOfWeek,
}

impl Now {
	pub fn today(&self) -> NaiveDate {
		self.at.date()
	}
}

/// Asks to be sure before something is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
	pub title: String,
	pub text: String,
}

/// What is open over the dashboard.
#[derive(Debug, Clone, PartialEq)]
pub enum Over {
	/// The list of dashboards.
	Dashboards,
	/// What a new one can start from.
	Templates,
	/// What can be done with the one that is open.
	Menu,
	/// Its name, being typed.
	Name(String),
	/// Whether to delete it.
	Delete(Question),
	/// The widget being made or changed.
	Widget(Box<WidgetForm>),
	/// What can be done with the widget with this ID.
	WidgetMenu(String),
	/// Its values as a table.
	Table(String),
	Log(LogForm),
}

/// A value being written down for a metric.
#[derive(Debug, Clone, PartialEq)]
pub struct LogForm {
	pub metric: Metric,
	pub value: String,
	pub unit: Unit,
	pub day: NaiveDate,
	pub error: Option<String>,
}

/// Something that was just done, and whether it can be taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
	pub text: String,
	pub undo: bool,
}

/// A widget that was just put somewhere, for the app to answer with movement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
	pub widget: String,
	pub cue: Cue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
	/// The database answered: what is in it, and which dashboard was open
	/// last. The number is [`Page::edits`] from when it was asked.
	Loaded(u64, Result<Library, String>, Option<String>),
	Viewed(u64, Result<Vec<View>, String>),
	Previewed(u64, Box<Result<Vec<View>, String>>),
	Saved(Result<(), String>),
	Logged(Result<(), String>),
	/// The numbers or the day changed.
	Refresh,

	ShowDashboards,
	ShowTemplates,
	ShowMenu,
	Close,

	Choose(String),
	Create(Template),
	StartNaming,
	NameTyped(String),
	SaveName,
	Duplicate,
	AskDelete,
	Delete,
	MoveDashboard(String, bool),

	Range(Range),
	Earlier,
	Later,
	Latest,

	Edit(bool),
	AddWidget(Option<WidgetKind>),
	EditWidget(String),
	Widget(WidgetEdit),
	SaveWidget,
	ShowWidgetMenu(String),
	ShowTable(String),
	DuplicateWidget(String),
	RemoveWidget(String),
	/// One place earlier, or later.
	StepWidget(String, bool),
	/// Onto another one's place.
	DropWidget(String, String),
	SizeWidget(String, u8, Height),
	SendWidget(String, String),

	StartLog(Box<Metric>),
	LogValue(String),
	LogUnit(Unit),
	LogDay(NaiveDate),
	SaveLog,

	Undo,
	HideNotice,
}

/// What the app has to do for the page.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
	/// Read these widgets and answer [`Act::Viewed`] with the number.
	View(u64, Vec<Widget>, Moment),
	/// The same for a widget being made, answered with [`Act::Previewed`].
	Preview(u64, Widget, Moment),
	/// Write it and answer [`Act::Saved`].
	Save(Change),
	/// Write it down and answer [`Act::Logged`].
	Log(Reading),
	/// Open this dashboard the next time.
	Remember(String),
	/// Scroll until this widget is in sight.
	Reveal(String),
	Cue(Cue),
}

impl Effect {
	/// What to tell the page when it could not be carried out at all, so that
	/// it does not wait for an answer.
	pub fn failed(&self, error: &str) -> Option<Act> {
		let error = error.to_owned();
		match self {
			Self::View(asked, ..) => Some(Act::Viewed(*asked, Err(error))),
			Self::Save(_) => Some(Act::Saved(Err(error))),
			Self::Log(_) => Some(Act::Logged(Err(error))),
			Self::Preview(..) | Self::Remember(_) | Self::Reveal(_) | Self::Cue(_) => None,
		}
	}

	/// Carries it out in the database at `path`, away from the screen, and
	/// says what came of it. What only the app itself can do does nothing.
	pub fn run(self, path: &Path) -> Option<Act> {
		match self {
			Self::View(asked, widgets, moment) => Some(Act::Viewed(
				asked,
				super::view::read(path, &widgets, moment),
			)),
			Self::Preview(asked, widget, moment) => Some(Act::Previewed(
				asked,
				Box::new(super::view::read(path, &[widget], moment)),
			)),
			Self::Save(change) => Some(Act::Saved(Store::at(path).save(&change))),
			Self::Log(reading) => Some(Act::Logged(
				crate::metrics::Store::at(path).put_reading(&reading),
			)),
			Self::Remember(id) => {
				if let Err(error) = Store::at(path).remember(&id) {
					log::warn!("could not keep which dashboard is open: {error}");
				}
				None
			}
			Self::Reveal(_) | Self::Cue(_) => None,
		}
	}
}

/// Reads the dashboards at `path`, `edits` being [`Page::edits`].
pub fn load(path: &Path, edits: u64) -> Act {
	let store = Store::at(path);
	Act::Loaded(edits, store.load(), store.last_open())
}

/// How much can be taken back.
const MOST_UNDO: usize = 50;

#[derive(Debug, Clone, Default)]
pub struct Page {
	pub library: Library,
	/// Whether the library was read. Until then nothing is known about it.
	pub loaded: bool,
	/// The open dashboard.
	pub current: Option<String>,
	/// How many ranges ago it is showing.
	pub back: u32,
	/// Whether the widgets can be moved and changed.
	pub editing: bool,
	pub over: Option<Over>,
	/// What each widget shows, by its ID.
	pub views: BTreeMap<String, View>,
	/// What the widget being made shows.
	pub preview: Option<View>,
	/// Whether newer values are on their way.
	pub reading: bool,
	pub notice: Option<Notice>,
	pub error: Option<String>,
	/// The last widget that was added or moved.
	pub moved: Option<Moved>,
	undo: Vec<(String, Change)>,
	saving: bool,
	/// Changes that wait for the one being saved, so that they are written in
	/// the order they were made.
	waiting: VecDeque<Change>,
	/// How many changes were made here.
	edits: u64,
	/// Number what was asked for, so that a late answer to an older question
	/// is not taken for the newest.
	asked: u64,
	previewed: u64,
}

impl Page {
	pub fn dashboard(&self) -> Option<&Dashboard> {
		self.library.dashboard(self.current.as_deref()?)
	}

	/// The widgets of the open dashboard, in order.
	pub fn widgets(&self) -> impl Iterator<Item = &Widget> {
		let id = self.current.as_deref().unwrap_or_default();
		self.library.widgets_of(id)
	}

	pub fn range(&self) -> Range {
		self.dashboard()
			.map(|dashboard| dashboard.range)
			.unwrap_or_default()
	}

	/// "Nov 26 – Dec 25", for the time that is shown.
	pub fn span_label(&self, today: NaiveDate) -> String {
		match self.range().span(self.back, today) {
			Some(span) => span.label(today),
			None => "Since the first entry".into(),
		}
	}

	/// Counts the changes made here. A read that began before the last one does
	/// not have it, so it is not taken over.
	pub fn edits(&self) -> u64 {
		self.edits
	}

	/// What there is to take back.
	pub fn undo_label(&self) -> Option<&str> {
		self.undo.last().map(|(label, _)| label.as_str())
	}

	pub fn form(&self) -> Option<&WidgetForm> {
		match &self.over {
			Some(Over::Widget(form)) => Some(form),
			_ => None,
		}
	}

	fn moment(&self, now: Now) -> Moment {
		Moment {
			range: self.range(),
			back: self.back,
			today: now.today(),
			first_day: now.first_day,
		}
	}

	/// Asks for what the open dashboard shows. What it showed last stays until
	/// the answer is there.
	fn view(&mut self, now: Now) -> Vec<Effect> {
		let widgets: Vec<Widget> = self.widgets().cloned().collect();
		self.views
			.retain(|id, _| widgets.iter().any(|widget| widget.id == *id));
		self.asked += 1;
		self.reading = !widgets.is_empty();
		if widgets.is_empty() {
			return Vec::new();
		}
		vec![Effect::View(self.asked, widgets, self.moment(now))]
	}

	fn preview(&mut self, now: Now) -> Vec<Effect> {
		let Some(form) = self.form() else {
			self.preview = None;
			return Vec::new();
		};
		let body = form.body();
		if body.metrics.is_empty() && body.kind != WidgetKind::Note {
			self.preview = None;
			return Vec::new();
		}
		let widget = Widget {
			id: String::new(),
			dashboard: form.dashboard.clone(),
			position: 0.0,
			body,
		};
		self.previewed += 1;
		vec![Effect::Preview(self.previewed, widget, self.moment(now))]
	}

	/// Makes a change that can be taken back, calling it `label`.
	fn change(&mut self, label: &str, change: Change) -> Vec<Effect> {
		if change.is_empty() {
			return Vec::new();
		}
		let undo = self.library.apply(&change);
		self.undo.push((label.to_owned(), undo));
		if self.undo.len() > MOST_UNDO {
			self.undo.remove(0);
		}
		self.save(change)
	}

	fn save(&mut self, change: Change) -> Vec<Effect> {
		self.error = None;
		self.edits += 1;
		if self.saving {
			self.waiting.push_back(change);
			return Vec::new();
		}
		self.saving = true;
		vec![Effect::Save(change)]
	}

	fn say(&mut self, text: impl Into<String>, undo: bool) {
		self.notice = Some(Notice {
			text: text.into(),
			undo,
		});
	}

	/// Opens dashboard `id`, or the first one when there is no such.
	fn open(&mut self, id: Option<String>) {
		let id = id
			.filter(|id| self.library.dashboard(id).is_some())
			.or_else(|| {
				self.library
					.dashboards
					.first()
					.map(|dashboard| dashboard.id.clone())
			});
		if self.current != id {
			self.back = 0;
			self.views.clear();
			self.moved = None;
		}
		self.current = id;
	}

	fn go_to(&mut self, id: String, now: Now) -> Vec<Effect> {
		self.over = None;
		self.editing = false;
		self.open(Some(id));
		let mut effects = self.view(now);
		effects.extend(self.current.clone().map(Effect::Remember));
		effects
	}

	/// What a widget is called in a sentence.
	fn name_of(&self, id: &str) -> String {
		self.views
			.get(id)
			.map(|view| view.title.clone())
			.filter(|title| !title.is_empty())
			.unwrap_or_else(|| "The widget".into())
	}

	fn moved(&mut self, widget: &str, cue: Cue) -> Vec<Effect> {
		self.moved = Some(Moved {
			widget: widget.to_owned(),
			cue,
		});
		vec![Effect::Cue(cue), Effect::Reveal(widget.to_owned())]
	}

	/// Does `act`, and says what the app has to do for it. `catalog` is every
	/// metric there is.
	pub fn act(&mut self, act: Act, catalog: &[Metric], now: Now) -> Vec<Effect> {
		match act {
			Act::Loaded(edits, Ok(library), last) => {
				// What is still being saved is not in what was read. Saving it
				// brings on another read.
				if self.saving || edits != self.edits {
					return Vec::new();
				}
				let first = !self.loaded;
				self.loaded = true;
				if !first && library == self.library {
					return Vec::new();
				}
				self.library = library;
				if first {
					self.error = None;
				} else {
					// Another device changed something. Taking back an older
					// change could undo that as well.
					self.undo.clear();
					self.notice = None;
				}
				self.open(self.current.clone().or(last));
				self.view(now)
			}
			Act::Loaded(_, Err(error), _) => {
				self.error = Some(error);
				Vec::new()
			}
			Act::Viewed(asked, views) => {
				if asked != self.asked {
					return Vec::new();
				}
				self.reading = false;
				match views {
					Ok(views) => {
						for view in views {
							self.views.insert(view.id.clone(), view);
						}
					}
					Err(error) => self.error = Some(error),
				}
				Vec::new()
			}
			Act::Previewed(asked, views) => {
				if asked == self.previewed
					&& let Ok(views) = *views
				{
					self.preview = views.into_iter().next();
				}
				Vec::new()
			}
			Act::Saved(result) => {
				self.saving = false;
				if let Err(error) = result {
					self.error = Some(format!("It could not be saved: {error}"));
				}
				match self.waiting.pop_front() {
					Some(next) => {
						self.saving = true;
						vec![Effect::Save(next)]
					}
					None => Vec::new(),
				}
			}
			Act::Logged(Ok(())) => {
				self.say("Written down", false);
				let mut effects = self.view(now);
				effects.push(Effect::Cue(Cue::Add));
				effects
			}
			Act::Logged(Err(error)) => {
				self.error = Some(format!("It could not be saved: {error}"));
				Vec::new()
			}
			Act::Refresh => {
				if self.loaded {
					self.view(now)
				} else {
					Vec::new()
				}
			}

			Act::ShowDashboards => self.show(Over::Dashboards),
			Act::ShowTemplates => self.show(Over::Templates),
			Act::ShowMenu => self.show(Over::Menu),
			Act::ShowWidgetMenu(id) => self.show(Over::WidgetMenu(id)),
			Act::ShowTable(id) => self.show(Over::Table(id)),
			Act::Close => {
				// Making a widget takes the whole page, which then has to come
				// back to where it was.
				let changed = self.form().and_then(|form| form.id.clone());
				self.over = None;
				self.preview = None;
				changed.map(Effect::Reveal).into_iter().collect()
			}

			Act::Choose(id) => self.go_to(id, now),
			Act::Create(template) => {
				let (id, change) = self.library.create(template, catalog);
				let mut effects = self.change("New dashboard", change);
				effects.extend(self.go_to(id, now));
				// There is nothing on it to look at yet.
				let empty = self.widgets().next().is_none();
				self.editing = empty;
				effects.push(Effect::Cue(Cue::Arrange));
				effects
			}
			Act::StartNaming => {
				let name = self
					.dashboard()
					.map(|dashboard| dashboard.name.clone())
					.unwrap_or_default();
				self.show(Over::Name(name))
			}
			Act::NameTyped(name) => {
				if let Some(Over::Name(typed)) = &mut self.over {
					*typed = name;
				}
				Vec::new()
			}
			Act::SaveName => {
				let Some(Over::Name(name)) = self.over.take() else {
					return Vec::new();
				};
				let id = self.current.clone().unwrap_or_default();
				self.change("Rename", self.library.rename(&id, &name))
			}
			Act::Duplicate => {
				let id = self.current.clone().unwrap_or_default();
				let Some((copy, change)) = self.library.duplicate(&id) else {
					return Vec::new();
				};
				let mut effects = self.change("Duplicate", change);
				effects.extend(self.go_to(copy, now));
				effects
			}
			Act::AskDelete => {
				let Some(dashboard) = self.dashboard() else {
					return Vec::new();
				};
				let question = Question {
					title: format!("Delete “{}”?", dashboard.name),
					text: "Its widgets go with it, on every device. What they show was recorded elsewhere and stays."
						.into(),
				};
				self.show(Over::Delete(question))
			}
			Act::Delete => {
				let id = self.current.clone().unwrap_or_default();
				let Some(dashboard) = self.library.dashboard(&id) else {
					return Vec::new();
				};
				let deleted = format!("Deleted “{}”", dashboard.name);
				let next = self.neighbor(&id);
				let mut effects = self.change("Delete", self.library.delete(&id));
				effects.extend(self.go_to(next.unwrap_or_default(), now));
				self.say(deleted, true);
				effects
			}
			Act::MoveDashboard(id, down) => {
				self.change("Move", self.library.move_dashboard(&id, down))
			}

			Act::Range(range) => {
				let id = self.current.clone().unwrap_or_default();
				self.back = 0;
				let mut effects = self.change("Time shown", self.library.set_range(&id, range));
				effects.extend(self.view(now));
				effects
			}
			Act::Earlier => self.page_to(self.back.saturating_add(1), now),
			Act::Later => self.page_to(self.back.saturating_sub(1), now),
			Act::Latest => self.page_to(0, now),

			Act::Edit(editing) => {
				self.editing = editing;
				self.over = None;
				Vec::new()
			}
			Act::AddWidget(kind) => {
				let Some(id) = self.current.clone() else {
					return Vec::new();
				};
				self.preview = None;
				self.show(Over::Widget(Box::new(WidgetForm::new(&id, kind))))
			}
			Act::EditWidget(id) => {
				let Some(widget) = self.library.widget(&id) else {
					return Vec::new();
				};
				let form = WidgetForm::edit(widget, catalog);
				self.preview = self.views.get(&id).cloned();
				self.show(Over::Widget(Box::new(form)));
				self.preview(now)
			}
			Act::Widget(edit) => {
				let Some(Over::Widget(form)) = &mut self.over else {
					return Vec::new();
				};
				let before = form.body();
				form.apply(edit);
				if form.body() == before && self.preview.is_some() {
					return Vec::new();
				}
				self.preview(now)
			}
			Act::SaveWidget => self.save_widget(now),
			Act::DuplicateWidget(id) => {
				self.over = None;
				let Some((copy, change)) = self.library.duplicate_widget(&id) else {
					return Vec::new();
				};
				let mut effects = self.change("Duplicate", change);
				effects.extend(self.view(now));
				effects.extend(self.moved(&copy, Cue::Arrange));
				effects
			}
			Act::RemoveWidget(id) => {
				self.over = None;
				let removed = format!("Removed {}", self.name_of(&id));
				let effects = self.change("Remove", self.library.remove_widget(&id));
				self.say(removed, true);
				effects
			}
			Act::StepWidget(id, later) => {
				let change = self.library.step_widget(&id, later);
				self.rearrange(&id, change)
			}
			Act::DropWidget(id, onto) => {
				let change = self.library.drop_widget(&id, &onto);
				self.rearrange(&id, change)
			}
			Act::SizeWidget(id, width, height) => {
				let Some(widget) = self.library.widget(&id) else {
					return Vec::new();
				};
				let body = Body {
					width: width.clamp(1, super::COLUMNS),
					height,
					..widget.body.clone()
				};
				self.change("Resize", self.library.set_body(&id, body))
			}
			Act::SendWidget(id, dashboard) => {
				self.over = None;
				let Some(to) = self.library.dashboard(&dashboard) else {
					return Vec::new();
				};
				let sent = format!("Moved {} to {}", self.name_of(&id), to.name);
				let effects = self.change("Move", self.library.send_widget(&id, &dashboard));
				self.say(sent, true);
				effects
			}

			Act::StartLog(metric) => {
				let unit = metric.shown.clone();
				self.show(Over::Log(LogForm {
					metric: *metric,
					value: String::new(),
					unit,
					day: now.today(),
					error: None,
				}))
			}
			Act::LogValue(value) => self.log(|log| log.value = value),
			Act::LogUnit(unit) => self.log(|log| log.unit = unit),
			Act::LogDay(day) => self.log(|log| log.day = day.min(now.today())),
			Act::SaveLog => self.save_log(now),

			Act::Undo => {
				let Some((_, change)) = self.undo.pop() else {
					return Vec::new();
				};
				self.notice = None;
				// A dashboard that comes back is what was asked for.
				let back = change
					.dashboards
					.iter()
					.find(|dashboard| self.library.dashboard(&dashboard.id).is_none())
					.map(|dashboard| dashboard.id.clone());
				self.library.apply(&change);
				let mut effects = self.save(change);
				self.open(back.or_else(|| self.current.clone()));
				effects.extend(self.view(now));
				effects
			}
			Act::HideNotice => {
				self.notice = None;
				self.error = None;
				Vec::new()
			}
		}
	}

	fn show(&mut self, over: Over) -> Vec<Effect> {
		self.over = Some(over);
		Vec::new()
	}

	fn page_to(&mut self, back: u32, now: Now) -> Vec<Effect> {
		if back == self.back || !self.range().has_pages() {
			return Vec::new();
		}
		if self.range().span(back, now.today()).is_none() {
			return Vec::new();
		}
		self.back = back;
		self.view(now)
	}

	/// The dashboard to go to when `id` is deleted.
	fn neighbor(&self, id: &str) -> Option<String> {
		let dashboards = &self.library.dashboards;
		let index = dashboards.iter().position(|one| one.id == id)?;
		dashboards
			.get(index + 1)
			.or_else(|| dashboards.get(index.checked_sub(1)?))
			.map(|dashboard| dashboard.id.clone())
	}

	fn rearrange(&mut self, id: &str, change: Change) -> Vec<Effect> {
		if change.is_empty() {
			return Vec::new();
		}
		let mut effects = self.change("Move", change);
		effects.extend(self.moved(id, Cue::Arrange));
		effects
	}

	fn save_widget(&mut self, now: Now) -> Vec<Effect> {
		let Some(form) = self.form() else {
			return Vec::new();
		};
		let Ok(body) = form.finish() else {
			return Vec::new();
		};
		let added = form.id.is_none();
		let (id, change) = match form.id.clone() {
			Some(id) => {
				let change = self.library.set_body(&id, body);
				(id, change)
			}
			None => self.library.add_widget(&form.dashboard, body),
		};
		self.over = None;
		// What it showed while it was being made is what it shows now.
		if let Some(preview) = self.preview.take() {
			let view = View {
				id: id.clone(),
				..preview
			};
			self.views.insert(id.clone(), view);
		}
		let mut effects = self.change(if added { "Add" } else { "Change" }, change);
		effects.extend(self.view(now));
		if added {
			effects.extend(self.moved(&id, Cue::Arrange));
		} else {
			effects.push(Effect::Reveal(id));
		}
		effects
	}

	fn log(&mut self, change: impl FnOnce(&mut LogForm)) -> Vec<Effect> {
		if let Some(Over::Log(log)) = &mut self.over {
			log.error = None;
			change(log);
		}
		Vec::new()
	}

	fn save_log(&mut self, now: Now) -> Vec<Effect> {
		let Some(Over::Log(log)) = &mut self.over else {
			return Vec::new();
		};
		let Some(value) = parse_number(&log.value) else {
			log.error = Some("Enter a number".into());
			return Vec::new();
		};
		let value = log.unit.convert(value, &log.metric.unit).unwrap_or(value);
		let time = if log.day == now.today() {
			now.at.time()
		} else {
			// Another day's is not known to the minute.
			NaiveTime::from_hms_opt(12, 0, 0).unwrap_or_default()
		};
		let reading = Reading::new(log.metric.key.clone(), log.day.and_time(time), value);
		self.over = None;
		vec![Effect::Log(reading)]
	}
}

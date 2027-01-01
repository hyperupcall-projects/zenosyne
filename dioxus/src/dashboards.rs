//! Dashboards (More → Dashboards): the widgets of the one that is open, the
//! row above them that says which time they show, and everything that opens
//! over them.
//!
//! What each button does is in [`zenosyne_core::dashboards::Page`], which the
//! desktop's page (`desktop/ui/dashboards.rs`) uses too.

pub(crate) mod chart;
mod editor;
mod sheets;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::time::Duration;

use crate::back::Back;
use chrono::NaiveDate;
use dioxus::core::{Runtime, current_scope_id};
use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::dashboards::view::{Change, Goal, Number};
use zenosyne_core::dashboards::{
	Act, Content, Effect, Height, Now, Page, Range, View, Widget, WidgetKind, chart as shapes,
	columns, load, step_width,
};
use zenosyne_core::metrics::{Current, Metric};

use crate::editor::worker;
use crate::metrics::{Numbers, choose};
pub(crate) use chart::variables as chart_variables;
use chart::{Picture, swatch};

/// The room around a widget's content, on both sides together.
const PADDING: f32 = 24.0;
/// How wide the page is taken to be until it has been measured.
const USUAL_WIDTH: f32 = 340.0;
/// How long a notice stays.
const NOTICE: Duration = Duration::from_secs(8);

/// A widget on its way to another one's place.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Drag {
	widget: String,
	over: Option<String>,
}

/// The dashboards, kept while the app is open: a change that was just made
/// is saved even when the page is left at once.
#[derive(Clone, Copy)]
pub(crate) struct Board {
	page: Signal<Page>,
	/// Where they are kept. Without it, nothing is read or written.
	path: CopyValue<Option<PathBuf>>,
	config: Signal<Config>,
	numbers: Signal<Current>,
	/// The place on a widget's chart that was tapped.
	spot: Signal<Option<(String, usize)>>,
	drag: Signal<Option<Drag>>,
	/// Counts the changes to the dashboards in the database, and to anything
	/// a widget can show, whoever made them.
	changes: Signal<u64>,
	readings: Signal<u64>,
	/// What it waits for goes on after whatever asked for it has closed.
	scope: ScopeId,
}

/// Keeps the dashboards at `path` for every page inside.
pub(crate) fn provide(config: Signal<Config>, path: Option<PathBuf>) -> Board {
	let Numbers(numbers) = use_context();
	let page = use_signal(Page::default);
	let spot = use_signal(|| None);
	let drag = use_signal(|| None);
	let changes = use_signal(|| 0);
	let readings = use_signal(|| 0);
	let path = use_hook(|| CopyValue::new(path));
	use_context_provider(|| Board {
		page,
		path,
		config,
		numbers,
		spot,
		drag,
		changes,
		readings,
		scope: current_scope_id(),
	})
}

impl Board {
	/// Told by whoever watches the database what moved in it.
	pub(crate) fn changed(mut self, dashboards: bool, readings: bool) {
		if dashboards {
			self.changes += 1;
		}
		if readings {
			self.readings += 1;
		}
	}

	fn today() -> NaiveDate {
		zenosyne_core::clock::now().date_naive()
	}

	fn send(mut self, act: Act) {
		let now = Now {
			at: zenosyne_core::clock::now().naive_local(),
			first_day: self.config.peek().calendar.first_day_of_week,
		};
		if self.spot.peek().is_some() {
			self.spot.set(None);
		}
		let effects = self
			.page
			.write()
			.act(act, &self.numbers.peek().catalog, now);
		for effect in effects {
			self.carry_out(effect);
		}
	}

	fn carry_out(self, effect: Effect) {
		if let Effect::Cue(cue) = effect {
			let page = self.page.peek();
			let moved = page.moved.as_ref().filter(|moved| moved.cue == cue);
			match moved {
				Some(moved) => {
					crate::motion::cue_on(cue, &format!("[data-widget=\"{}\"]", moved.widget));
				}
				None => crate::motion::cue(cue),
			}
			return;
		}
		if let Effect::Reveal(widget) = effect {
			reveal(&widget);
			return;
		}
		let Some(path) = self.path.peek().clone() else {
			return;
		};
		let failed = effect.failed("The save worker stopped");
		// Started here, so that it is done even if the app closes now.
		let done = tokio::task::spawn_blocking(move || effect.run(&path));
		Runtime::current().in_scope(self.scope, || {
			spawn(async move {
				if let Some(answer) = done.await.unwrap_or(failed) {
					self.send(answer);
				}
			})
		});
	}
}

/// Scrolls just enough to show the whole of a widget. The page may be about to
/// put it there or somewhere else, so it looks again a little later.
fn reveal(widget: &str) {
	let _ = document::eval(&format!(
		"const show = () => document.querySelector('[data-widget=\"{widget}\"]')\
			?.scrollIntoView({{ block: 'nearest' }});\
		for (const wait of [0, 60, 200]) setTimeout(show, wait);"
	));
}

/// A line icon for the page's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Icon {
	Plus,
	Pencil,
	More,
	Down,
	Up,
	Earlier,
	Later,
	Narrower,
	Wider,
	Shorter,
	Taller,
	Trash,
	Check,
	Cross,
}

impl Icon {
	fn path(self) -> &'static str {
		match self {
			Self::Plus => "M12 5v14M5 12h14",
			Self::Pencil => "M4 20l1-4L16.5 4.5l3 3L8 19zM14.5 6.5l3 3",
			Self::More => "M5.5 12v.01M12 12v.01M18.5 12v.01",
			Self::Down => "M6 9.5l6 6 6-6",
			Self::Up => "M6 14.5l6-6 6 6",
			Self::Earlier => "M14.5 6l-6 6 6 6",
			Self::Later => "M9.5 6l6 6-6 6",
			Self::Narrower => "M3 12h6M6 9l3 3-3 3M21 12h-6M18 9l-3 3 3 3",
			Self::Wider => "M4 12h16M7 9l-3 3 3 3M17 9l3 3-3 3",
			Self::Shorter => "M12 3v6M9 6l3 3 3-3M12 21v-6M9 18l3-3 3 3",
			Self::Taller => "M12 4v16M9 7l3-3 3 3M9 17l3 3 3-3",
			Self::Trash => "M5 7h14M10 7V4.5h4V7M7 7l.8 13h8.4L17 7M10.5 11v5.5M13.5 11v5.5",
			Self::Check => "M5 12.5l4.5 4.5L19 7.5",
			Self::Cross => "M6.5 6.5l11 11M17.5 6.5l-11 11",
		}
	}
}

fn icon(icon: Icon, size: u32) -> Element {
	rsx! {
		svg {
			class: "dash-icon",
			width: "{size}", height: "{size}", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: if icon == Icon::More { "2.8" } else { "1.9" },
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: icon.path() }
		}
	}
}

/// A button that shows only a picture. Without an act it is there but cannot
/// be pressed.
fn icon_button(board: Board, picture: Icon, name: &str, act: Option<Act>) -> Element {
	rsx! {
		button {
			class: "dash-round",
			r#type: "button",
			title: "{name}",
			aria_label: "{name}",
			disabled: act.is_none(),
			onclick: move |event| {
				event.stop_propagation();
				if let Some(act) = act.clone() {
					board.send(act);
				}
			},
			{icon(picture, 20)}
		}
	}
}

/// `options` with `chosen` among them. A value from another device or a newer
/// build may not be one this one offers.
fn with<T: PartialEq>(mut options: Vec<T>, chosen: T) -> Vec<T> {
	if !options.contains(&chosen) {
		options.push(chosen);
	}
	options
}

// --------------------------------------------------------------------- page

/// Reads the dashboards when the page opens and whenever they changed, and
/// what they show whenever that did.
fn use_reading(board: Board) {
	use_resource(move || {
		let _ = (board.changes)();
		let path = board.path.peek().clone();
		let edits = board.page.peek().edits();
		// A read that a newer one overtakes is not waited for.
		async move {
			let Some(path) = path else {
				return;
			};
			match worker(move || Ok(load(&path, edits))).await {
				Ok(loaded) => board.send(loaded),
				Err(error) => board.send(Act::Loaded(edits, Err(error), None)),
			}
		}
	});
	use_effect(move || {
		let _ = (board.readings)();
		board.send(Act::Refresh);
	});
}

#[derive(serde::Deserialize)]
struct Gesture {
	kind: String,
	#[serde(default)]
	id: Option<String>,
}

/// Holding a widget and dragging it to another one's place.
fn use_gestures(board: Board) {
	use_future(move || async move {
		let mut drag = board.drag;
		let mut gestures = document::eval(include_str!("dashboards/gestures.js"));
		while let Ok(Gesture { kind, id }) = gestures.recv::<Gesture>().await {
			match (kind.as_str(), id) {
				("start", Some(widget)) => drag.set(Some(Drag { widget, over: None })),
				("over", over) => {
					if let Some(drag) = drag.write().as_mut() {
						drag.over = over;
					}
				}
				("drop", _) => {
					if let Some(Drag {
						widget,
						over: Some(over),
					}) = drag.take()
					{
						board.send(Act::DropWidget(widget, over));
					}
				}
				_ => drag.set(None),
			}
		}
	});
	let mut drag = board.drag;
	use_drop(move || {
		drag.set(None);
		let _ = document::eval("window.__widgetDrag?.abort();");
	});
}

#[component]
pub(crate) fn DashboardsPage() -> Element {
	let board = use_context::<Board>();
	use_reading(board);
	use_gestures(board);
	let page = board.page.read();
	let making = page.form().is_some();
	rsx! {
		main { class: "dash-page", aria_label: "Dashboards",
			if making {
				editor::Editor {}
			} else {
				Header {}
				div { class: "dash-body",
					if let Some(error) = &page.error {
						p { class: "error-text", role: "alert", "{error}" }
					}
					if !page.loaded {
						if page.error.is_none() {
							p { class: "hint", role: "status", "Loading…" }
						}
					} else if page.dashboard().is_none() {
						p { class: "hint",
							"Put any numbers Zenosyne records side by side: weight, food, screen time, habits, focus. Start with one of these and change it however you like."
						}
						{sheets::templates(board)}
					} else {
						TimeRow {}
						if page.widgets().next().is_none() {
							Empty {}
						} else {
							Grid {}
						}
					}
				}
			}
			NoticeBar {}
			sheets::Sheets {}
		}
	}
}

/// Which dashboard is open, with the others behind it, and what can be done
/// with it.
#[component]
fn Header() -> Element {
	let board = use_context::<Board>();
	let page = board.page.read();
	let Some(dashboard) = page.dashboard() else {
		return rsx! {
			header { class: "dash-head", {crate::page_title::view(zenosyne_core::quick_menu::Page::Dashboards, "Dashboards")} }
		};
	};
	rsx! {
		header { class: "dash-head",
			h2 { class: "page-title",
				{crate::page_title::picture(zenosyne_core::quick_menu::Page::Dashboards)}
				button {
					class: "dash-switch",
					r#type: "button",
					aria_haspopup: "dialog",
					onclick: move |_| board.send(Act::ShowDashboards),
					span { "{dashboard.name}" }
					{icon(Icon::Down, 18)}
				}
			}
			{icon_button(board, Icon::Plus, "Add a widget", Some(Act::AddWidget(None)))}
			if page.editing {
				Back { undo: move |()| board.send(Act::Edit(false)) }
				button {
					class: "btn primary small",
					r#type: "button",
					onclick: move |_| board.send(Act::Edit(false)),
					"Done"
				}
			} else {
				{icon_button(board, Icon::Pencil, "Edit layout", Some(Act::Edit(true)))}
			}
			{icon_button(board, Icon::More, "More", Some(Act::ShowMenu))}
		}
	}
}

/// The time every widget shows that has none of its own.
#[component]
fn TimeRow() -> Element {
	let board = use_context::<Board>();
	let page = board.page.read();
	let range = page.range();
	let pages = range.has_pages();
	let span = page.span_label(Board::today());
	rsx! {
		div { class: "dash-time",
			{choose(
				"Time shown",
				with(Range::CHOICES.to_vec(), range),
				&range,
				|range| range.label(),
				move |range| board.send(Act::Range(range)),
			)}
			div { class: "dash-pages",
				if pages {
					{icon_button(board, Icon::Earlier, "Earlier", Some(Act::Earlier))}
				}
				span { "{span}" }
				if pages {
					{icon_button(board, Icon::Later, "Later", (page.back > 0).then_some(Act::Later))}
				}
			}
			if page.back > 0 {
				button {
					class: "btn small",
					r#type: "button",
					onclick: move |_| board.send(Act::Latest),
					"Latest"
				}
			}
		}
	}
}

/// A dashboard with nothing on it yet: the kinds of widget to begin with.
#[component]
fn Empty() -> Element {
	let board = use_context::<Board>();
	rsx! {
		h3 { class: "dash-empty", "Nothing on it yet" }
		p { class: "hint", "What should the first widget be?" }
		{kinds(None, move |kind| board.send(Act::AddWidget(Some(kind))))}
	}
}

/// The kinds of widget, each with a picture of it.
fn kinds(chosen: Option<WidgetKind>, on_pick: impl Fn(WidgetKind) + Copy + 'static) -> Element {
	rsx! {
		div { class: "dash-kinds",
			for kind in WidgetKind::ALL {
				button {
					key: "{kind.label()}",
					class: "dash-kind",
					r#type: "button",
					aria_pressed: chosen.map(|chosen| (chosen == kind).to_string()),
					onclick: move |_| on_pick(kind),
					{chart::picture(kind)}
					span { "{kind.label()}" }
				}
			}
		}
	}
}

/// What was just done, with the way back. It leaves on its own; the menu
/// still has the way back.
#[component]
fn NoticeBar() -> Element {
	let board = use_context::<Board>();
	let notice = use_memo(move || board.page.read().notice.clone());
	use_resource(move || {
		let shown = notice().is_some();
		async move {
			if shown {
				tokio::time::sleep(NOTICE).await;
				board.send(Act::HideNotice);
			}
		}
	});
	let Some(notice) = notice() else {
		return rsx! {};
	};
	rsx! {
		div { class: "dash-notice", role: "status",
			span { "{notice.text}" }
			if notice.undo {
				button { r#type: "button", onclick: move |_| board.send(Act::Undo), "Undo" }
			}
		}
	}
}

// ------------------------------------------------------------------ widgets

/// The widgets, in as many columns as there is room for. The browser breaks
/// them into rows the way [`zenosyne_core::dashboards::rows`] does.
#[component]
fn Grid() -> Element {
	let board = use_context::<Board>();
	let mut width = use_signal(|| USUAL_WIDTH);
	let page = board.page.read();
	let columns = columns(width());
	let one = width() / f32::from(columns);
	rsx! {
		div {
			class: "dash-grid",
			style: "--columns:{columns}",
			"data-editing": "{page.editing}",
			onresize: move |event| {
				if let Ok(size) = event.get_content_box_size() {
					let measured = size.width as f32;
					if measured > 1.0 && *width.peek() != measured {
						width.set(measured);
					}
				}
			},
			for widget in page.widgets() {
				WidgetCard {
					key: "{widget.id}",
					widget: widget.clone(),
					view: page.views.get(&widget.id).cloned(),
					editing: page.editing,
					columns,
					room: one * f32::from(widget.body.width.clamp(1, columns)) - PADDING - 10.0,
				}
			}
			if page.editing {
				button {
					class: "btn dash-add",
					r#type: "button",
					onclick: move |_| board.send(Act::AddWidget(None)),
					{icon(Icon::Plus, 18)}
					"Add a widget"
				}
			}
		}
	}
}

#[component]
fn WidgetCard(
	widget: Widget,
	view: Option<View>,
	editing: bool,
	columns: u8,
	room: f32,
) -> Element {
	let board = use_context::<Board>();
	let id = widget.id.clone();
	let drag = board.drag.read();
	let state = match &*drag {
		Some(drag) if drag.widget == id => Some("dragged"),
		Some(drag) if drag.over.as_ref() == Some(&id) => Some("target"),
		_ => None,
	};
	let width = widget.body.width.clamp(1, columns);
	let height = widget.body.height.pixels() - PADDING;
	let spot = board.spot.read();
	let spot = spot
		.as_ref()
		.filter(|(over, _)| *over == id)
		.map(|(_, spot)| *spot);
	let mut spots = board.spot;
	let on_spot = use_callback({
		let id = id.clone();
		move |spot: Option<usize>| spots.set(spot.map(|spot| (id.clone(), spot)))
	});
	rsx! {
		article {
			class: "dash-card",
			style: "grid-column:span {width}",
			"data-widget": "{id}",
			"data-drag": state,
			aria_label: view.as_ref().map(|view| view.title.clone()),
			div { class: "dash-shown", style: "min-height:{height}px",
				if let Some(view) = &view {
					{shown(Some(board), view, room, height, spot, on_spot)}
				}
			}
			if editing {
				{tools(board, &widget, columns)}
			}
		}
	}
}

/// What changes a widget where it is, under it while the layout is edited.
fn tools(board: Board, widget: &Widget, columns: u8) -> Element {
	let id = || widget.id.clone();
	let body = &widget.body;
	let size = |width: Option<u8>, height: Option<Height>| {
		(width.is_some() || height.is_some()).then(|| {
			Act::SizeWidget(
				id(),
				width.unwrap_or(body.width),
				height.unwrap_or(body.height),
			)
		})
	};
	let narrower = size(step_width(body.width, columns, false), None);
	let wider = size(step_width(body.width, columns, true), None);
	let shorter = size(None, body.height.step(false));
	let taller = size(None, body.height.step(true));
	rsx! {
		div { class: "dash-tools",
			{icon_button(board, Icon::Earlier, "Move earlier", Some(Act::StepWidget(id(), false)))}
			{icon_button(board, Icon::Later, "Move later", Some(Act::StepWidget(id(), true)))}
			{icon_button(board, Icon::Narrower, "Narrower", narrower)}
			{icon_button(board, Icon::Wider, "Wider", wider)}
			{icon_button(board, Icon::Shorter, "Shorter", shorter)}
			{icon_button(board, Icon::Taller, "Taller", taller)}
			{icon_button(board, Icon::Pencil, "Change", Some(Act::EditWidget(id())))}
			{icon_button(board, Icon::Trash, "Remove", Some(Act::RemoveWidget(id())))}
		}
	}
}

fn log_button(board: Board, metric: &Metric) -> Element {
	let act = Act::StartLog(Box::new(metric.clone()));
	icon_button(board, Icon::Plus, "Write a value down", Some(act))
}

/// A widget's title and what it shows, in `height` pixels at the least and
/// about `room` wide. `board` is there on a dashboard, and not where a widget
/// is being made.
fn shown(
	board: Option<Board>,
	view: &View,
	room: f32,
	height: f32,
	spot: Option<usize>,
	on_spot: EventHandler<Option<usize>>,
) -> Element {
	let log = board.and_then(|board| Some((board, view.log.as_ref()?)));
	let legend = match &view.content {
		Content::Chart(shown) => shapes::legend(shown),
		_ => Vec::new(),
	};
	let picture = |left: f32| {
		rsx! {
			Picture {
				content: view.content.clone(),
				room: (room, left.max(14.0)),
				label: format!("{}, {}", view.title, view.caption),
				spot,
				on_spot,
			}
		}
	};
	// A note without a title begins at the top.
	let untitled = view.title.is_empty() && matches!(view.content, Content::Note(_));
	rsx! {
		div { class: "dash-card-head",
			if untitled {
				if let Content::Note(words) = &view.content {
					div { class: "dash-note", crate::notes::NoteView { source: words.clone() } }
				}
			} else {
				div { class: "dash-names",
					h3 { "{view.title}" }
					if !view.caption.is_empty() {
						p { "{view.caption}" }
					}
				}
			}
			if let Some((board, metric)) = log
				&& matches!(view.content, Content::Chart(_) | Content::Heatmap(_) | Content::Goal(_))
			{
				{log_button(board, metric)}
			}
			if let Some(board) = board {
				{icon_button(board, Icon::More, "More", Some(Act::ShowWidgetMenu(view.id.clone())))}
			}
		}
		match &view.content {
			Content::Number(number) => rsx! {
				div { class: "dash-value",
					strong { "{number.text()}" }
					if let Some((board, metric)) = log {
						{log_button(board, metric)}
					}
				}
				{below(number)}
				// A short one with a rule has no room for the small line.
				if number.points.len() > 1 && (number.held.is_none() || height > 130.0) {
					{picture(height - 100.0)}
				}
			},
			Content::Goal(goal) => rsx! {
				{goal_words(goal)}
				{picture(height - 88.0)}
			},
			Content::Chart(_) => rsx! {
				{picture(height - 36.0 - if legend.is_empty() { 0.0 } else { 20.0 })}
				if !legend.is_empty() {
					div { class: "dash-legend",
						for (ink, name) in legend {
							span { key: "{name}", {swatch(ink)} "{name}" }
						}
					}
				}
			},
			Content::Heatmap(_) => picture(height - 36.0),
			Content::Note(words) if !untitled => rsx! {
				div { class: "dash-note", crate::notes::NoteView { source: words.clone() } }
			},
			Content::Note(_) => rsx! {},
			Content::Nothing(nothing) => rsx! {
				div { class: "dash-nothing",
					p { "{nothing.text(Board::today())}" }
					if let Some((board, metric)) = log {
						button {
							class: "btn small",
							r#type: "button",
							onclick: {
								let metric = metric.clone();
								move |_| board.send(Act::StartLog(Box::new(metric.clone())))
							},
							"Write it down"
						}
					}
				}
			},
		}
	}
}

/// How a number changed, and whether it keeps to its rule. Only good news is
/// colored: what is not is said by its sign alone, as nobody is scolded here.
fn below(number: &Number) -> Element {
	let good = |good: Option<bool>| (good == Some(true)).then_some("dash-good");
	rsx! {
		if let Some(Change { text, since, up, good: is_good }) = &number.change {
			p { class: "dash-change",
				span { class: good(*is_good),
					match up {
						Some(true) => "↑ ",
						Some(false) => "↓ ",
						None => "",
					}
					"{text}"
				}
				" {since}"
			}
		}
		if let Some(held) = &number.held {
			p { class: "dash-change",
				span { class: good(held.met),
					match held.met {
						Some(true) => "✓ ",
						Some(false) => "✗ ",
						None => "",
					}
				}
				"{held.rule}"
			}
		}
	}
}

fn goal_words(goal: &Goal) -> Element {
	let streaks = goal.streaks();
	rsx! {
		div { class: "dash-goal",
			strong { "{goal.summary()}" }
			if !streaks.is_empty() {
				p { class: "dash-change", "{streaks}" }
			}
		}
	}
}

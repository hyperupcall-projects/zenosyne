//! The Life tab. The main window shows one of three pages (Areas, Timeline,
//! Review). A life area picked from Areas takes the place of the list there,
//! and a goal, objective, project or habit opens in the side panel, each
//! linking on to the others.

mod area;
mod goal;
mod objective;
mod pages;
mod parts;
mod project;

pub use area::*;
pub(crate) use goal::*;
use objective::*;
use pages::*;
use parts::*;
use project::*;

use crate::ui::button;
use chrono::NaiveDate;
use iced::font::Weight;
use iced::widget::{Space, canvas, column, container, mouse_area, progress_bar, row, stack, text};
use iced::{Alignment, Border, Color, Element, Fill, Font, Length, Theme, mouse};
use zenosyne_core::life::Structure;
use zenosyne_core::life::due_label;
use zenosyne_core::metrics::{Evidence, Kind, RuleEdit, RuleForm, SuccessKind, Unit, Window};
use zenosyne_core::notes::Pastel;

use crate::app::{Message, State};
use crate::config::{LifeArea, Measure, OTHER_AREA, Objective, Pace, ProjectsSettings, Status};
use crate::life::{
	Action, Adding, Horizon, Open, Page, Selection, VisionMode, habit_score, project_tasks,
};

use super::calendar::{color_chip, color_circle, item_color_picker, kind_chip};
use super::controls;
use super::layout::Metrics;
use super::page_tabs;
use super::section_icon::{ActionIcon, action as icon};
use super::target_editor;

/// What an area or project without a color of its own is drawn with.
const NO_COLOR: Color = Color::from_rgb(0.62, 0.62, 0.64);

/// Room for a goal's, objective's or project's page in the side window.
pub const PANEL_WIDTH: f32 = 560.0;

pub(crate) const AREA_SUMMARY_ID: &str = "life-area-summary";

const BOLD: Font = Font {
	weight: Weight::Bold,
	..Font::DEFAULT
};

fn msg(action: Action) -> Message {
	Message::Life(action)
}

fn open_msg(selection: Selection) -> Message {
	msg(Action::Open(selection))
}

fn open_beside_msg(selection: Selection) -> Message {
	msg(Action::OpenBeside(selection))
}

fn area_color(area: &LifeArea) -> Color {
	area.color().unwrap_or(NO_COLOR)
}

fn percent(value: f64) -> String {
	format!("{:.0}%", value * 100.0)
}

// ---------------------------------------------------------------------------
// The main window.

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	// Keep the pages visible when the panel has its own side window. Embedded
	// hosts without a main window still need somewhere to show the details.
	if state.editor_window.is_none() && state.life_panel_open() {
		return panel(state, metrics);
	}

	let area_open = state.life.open.as_ref().filter(|_| state.life_area_open());
	let page = state.life.page;
	let tabs = Page::ALL
		.map(|which| page_tabs::Tab {
			label: which.label(),
			icon: match which {
				Page::Areas => page_tabs::Icon::Areas,
				Page::Timeline => page_tabs::Icon::Timeline,
				Page::Review => page_tabs::Icon::Review,
			},
			active: which == page,
			dot: crate::life::needs_attention(state, which),
			// The tab an area is open under leads back to the list.
			message: Some(msg(if which == page && area_open.is_some() {
				Action::Close
			} else {
				Action::ShowPage(which)
			})),
		})
		.into();
	let add = page_tabs::Trailing::Add {
		caption: "Add area",
		adding: state.life.adding_area,
		shown: page == Page::Areas && area_open.is_none(),
		message: msg(Action::ToggleAdd(Adding::Area)),
	};

	let inset = metrics.padding;
	let scrolled = |body| controls::card_pane(body, controls::page_room(metrics), None);
	let body: Element<'a, Message> = match (page, area_open) {
		(_, Some(open)) => column![
			controls::inset_right(area_bar(state, open, metrics), inset),
			scrolled(area_page(state, open, metrics)),
		]
		.spacing(metrics.spacing)
		.height(Fill)
		.into(),
		(Page::Areas, None) => scrolled(areas_page(state, metrics)).into(),
		(Page::Timeline, None) => scrolled(timeline_page(state, metrics)).into(),
		(Page::Review, None) => scrolled(review_page(state, metrics)).into(),
	};
	// An area slides in from the right of its list, which slides back in from
	// the left.
	let (key, order) = match area_open.map(|open| open.selection) {
		Some(Selection::Area(id)) => (id + 1, 1),
		_ => (0, 0),
	};

	let view = container(
		column![
			controls::inset_right(
				page_tabs::view(
					zenosyne_core::quick_menu::Page::Life,
					"Life",
					tabs,
					add,
					metrics
				),
				inset
			),
			super::motion::page(body, key, order),
		]
		.spacing(metrics.spacing)
		.height(Fill),
	)
	.padding(controls::edge_padding(inset))
	.width(Fill)
	.height(Fill);
	// A card in the air keeps the closed hand wherever the pointer goes.
	if state.life.dragging.is_some_and(|drag| drag.moved) {
		mouse_area(view)
			.interaction(mouse::Interaction::Grabbing)
			.into()
	} else {
		view.into()
	}
}

// ---------------------------------------------------------------------------
// The side panel.

/// What is open beside the main window: what was picked from the area's page
/// there, or else whatever is open.
pub fn panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	if state.life_habit_open() {
		return habit_panel(state, metrics);
	}
	if state.life_area_open() {
		return beside_panel(state, metrics);
	}
	match &state.life.open {
		Some(open) => open_panel(state, open, metrics),
		None => Space::new().into(),
	}
}

/// The goal, objective or project opened beside an area's page. What it sends
/// is done to it rather than to the area's page.
fn beside_panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(open) = &state.life.beside else {
		return Space::new().into();
	};
	open_panel(state, open, metrics).map(|message| match message {
		Message::Life(action) => msg(Action::Beside(Box::new(action))),
		message => message,
	})
}

fn open_panel<'a>(state: &'a State, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;

	// Where it sits, each step of which can be opened.
	let mut crumbs = row![].spacing(2).align_y(Alignment::Center);
	let crumb = |caption: String, to: Selection| {
		button(text(caption).size(size - 1.0).style(text::secondary))
			.padding([2, 4])
			.on_press(open_msg(to))
			.style(controls::ghost)
	};
	let separator = || text("›").size(size - 1.0).style(text::secondary);
	match open.selection {
		Selection::Goal(id) => {
			if let Some((area, _)) = projects.find_goal(id) {
				crumbs = crumbs.push(crumb(area.name.clone(), Selection::Area(area.id)));
			}
		}
		Selection::Objective(id) => {
			if let Some((area, objective)) = projects.find_objective(id) {
				crumbs = crumbs.push(crumb(area.name.clone(), Selection::Area(area.id)));
				if let Some(goal) = area.goal(objective.goal) {
					crumbs = crumbs.push(separator());
					crumbs = crumbs.push(crumb(goal.name.clone(), Selection::Goal(goal.id)));
				}
			}
		}
		// A project's area leads its title instead.
		Selection::Project(_) | Selection::Area(_) => {}
	}

	// A step back to somewhere the crumbs lead needs no button of its own.
	let in_crumbs = |previous: &Selection| match (open.selection, *previous) {
		(Selection::Goal(id), Selection::Area(area)) => projects
			.find_goal(id)
			.is_some_and(|(in_area, _)| in_area.id == area),
		(Selection::Objective(id), previous) => {
			projects
				.find_objective(id)
				.is_some_and(|(area, objective)| match previous {
					Selection::Area(id) => area.id == id,
					Selection::Goal(id) => objective.goal == id,
					_ => false,
				})
		}
		_ => false,
	};
	let mut top = row![].spacing(6).align_y(Alignment::Center);
	if open
		.back
		.last()
		.is_some_and(|previous| !in_crumbs(previous))
	{
		top = top.push(
			button(text("‹ Back").size(size))
				.on_press(msg(Action::Back))
				.style(controls::ghost),
		);
	}
	top = top.push(container(crumbs.wrap()).width(Fill));
	top = top.push(more_menu(state, open, metrics));
	top = top.push(
		button(text("Close").size(size))
			.on_press(msg(Action::Close))
			.style(controls::ghost),
	);

	let body = match open.selection {
		// An area's page is in the main window.
		Selection::Area(_) => None,
		Selection::Goal(id) => projects
			.find_goal(id)
			.map(|(area, goal)| goal_panel(state, area, goal, open, metrics)),
		Selection::Objective(id) => projects
			.find_objective(id)
			.map(|(area, objective)| objective_panel(state, area, objective, open, metrics)),
		Selection::Project(id) => projects
			.get(id)
			.map(|project| project_panel(state, project, open, metrics)),
	}
	.unwrap_or_else(|| Space::new().into());

	let inset = metrics.padding;
	container(
		column![
			controls::inset_right(top, inset),
			controls::card_pane(body, controls::page_room(metrics), None),
		]
		.spacing(metrics.spacing)
		.width(Fill)
		.height(Fill),
	)
	.padding(controls::edge_padding(inset))
	.width(Fill)
	.height(Fill)
	.into()
}

/// How the title of what is open is edited.
struct TitleEdit<'a> {
	/// The saved name, shown until the title is clicked.
	name: &'a str,
	/// What is typed into the box once it is.
	typed: &'a str,
	placeholder: &'static str,
	on_input: Option<Box<dyn Fn(String) -> Message + 'a>>,
	/// The area a project's name is shown under, as `Area/Project`, which
	/// opens the area. Only the project's part is typed into.
	area: Option<&'a LifeArea>,
}

/// The name of what is open with its kind in a chip pinned to the top-right,
/// as on an event's page. Pointing at the name outlines it, and clicking it
/// turns it into a box to type a new one into. With `color_menu`, the chip
/// opens it for choosing the color.
fn panel_title<'a>(
	open: &'a Open,
	kind: &'static str,
	color: Color,
	title: TitleEdit<'a>,
	color_menu: Option<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let title_size = title_size(metrics);
	let area_prefix = |area: &LifeArea| {
		text(format!("{}/", area.name))
			.size(title_size)
			.wrapping(text::Wrapping::WordOrGlyph)
	};
	let editable = title.on_input.is_some();
	let title: Element<'a, Message> = if open.editing_title
		&& let Some(on_input) = title.on_input
	{
		let input = controls::text_input(title.placeholder, title.typed)
			.id(iced::widget::Id::new(open.title_id))
			.on_input(on_input)
			.on_submit(msg(Action::FinishTitle))
			.size(title_size)
			.width(Fill);
		let line: Element<'a, Message> = match title.area {
			Some(area) => row![area_prefix(area).style(text::secondary), input]
				.spacing(4)
				.align_y(Alignment::Center)
				.into(),
			None => input.into(),
		};
		let mut field = column![line].spacing(4);
		match &open.name_error {
			Some(error) => field = field.push(text(error).size(size).style(text::danger)),
			None => {
				field = field.push(
					text("Press Enter when done")
						.size(size - 2.0)
						.style(text::secondary),
				)
			}
		}
		field.into()
	} else {
		let untitled = title.name.trim().is_empty();
		let shown = if untitled {
			title.placeholder
		} else {
			title.name
		};
		let mut caption = text(shown)
			.size(title_size)
			.font(BOLD)
			.wrapping(text::Wrapping::WordOrGlyph);
		if untitled {
			caption = caption.style(text::secondary);
		}
		let name: Element<'a, Message> = if editable {
			button(caption)
				.padding(0)
				.style(controls::ghost)
				.on_press(msg(Action::EditTitle))
				.width(if title.area.is_some() {
					Length::Shrink
				} else {
					Fill
				})
				.into()
		} else {
			caption.into()
		};
		match title.area {
			Some(area) => row![
				button(area_prefix(area))
					.padding(0)
					.style(controls::ghost)
					.on_press(open_msg(Selection::Area(area.id))),
				name,
			]
			.wrap()
			.into(),
			None => name,
		}
	};
	let chip = match color_menu {
		Some(menu) => color_chip(
			kind.to_owned(),
			color,
			open.color_menu,
			msg(Action::ColorMenu),
			msg(Action::CloseColorMenu),
			menu,
			metrics,
		),
		None => kind_chip(kind.to_owned(), color, metrics),
	};
	row![container(title).width(Fill), chip]
		.spacing(8)
		.align_y(Alignment::Start)
		.width(Fill)
		.into()
}

/// The color controls under an area's or project's kind chip.
fn color_menu<'a>(open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	item_color_picker(
		&open.color_input,
		metrics,
		|input| msg(Action::ColorInput(input)),
		|input| msg(Action::ColorInput(input)),
	)
}

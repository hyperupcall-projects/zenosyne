//! The dashboards page: the widgets of the one that is open, the row above
//! them that says which time they show, and everything that opens over them.
//!
//! What each button does is in [`zenosyne_core::dashboards::Page`].

use std::borrow::Cow;

use iced::widget::{Space, column, container, mouse_area, row, stack, text};
use iced::{Alignment, Element, Fill, Font, Length, Padding, Theme, font, mouse};
use zenosyne_core::dashboards::{
	Act, Content, Height, LogForm, Over, Page, Question, Range, Template, View, Widget, WidgetEdit,
	WidgetForm, WidgetKind, chart as shapes, columns, rows, step_width,
	view::{Goal, Number},
};
use zenosyne_core::metrics::{Bucket, Metric, Unit, Window};

use super::layout::Metrics;
use super::recurrence::segmented;
use super::section_icon::{ActionIcon, action as icon};
use super::target_editor::{self, choose};
use super::{anchored_menu, button, chart, controls, notes};
use crate::app::{Message, State};
use crate::dashboards::{Action, LOG_ID, NAME_ID, PREVIEW, mark, metric_field};
use crate::metrics::Choose;

/// The room between two widgets.
const GAP: f32 = 10.0;
/// The padding inside one.
const PADDING: f32 = 12.0;
const MENU_WIDTH: f32 = 220.0;

fn quiet_color(theme: &Theme) -> iced::Color {
	theme.extended_palette().secondary.base.color
}

fn quiet<'a>(content: impl text::IntoFragment<'a>, size: f32) -> text::Text<'a> {
	text(content).size(size).style(text::secondary)
}

fn bold<'a>(content: impl text::IntoFragment<'a>, size: f32) -> text::Text<'a> {
	text(content).size(size).font(Font {
		weight: font::Weight::Semibold,
		..Font::DEFAULT
	})
}

/// A small button that shows only a picture, with its name in a tooltip.
/// Without a message it is there but cannot be pressed.
fn icon_button<'a>(
	picture: ActionIcon,
	hint: &'a str,
	message: Option<Message>,
) -> Element<'a, Message> {
	let enabled = message.is_some();
	iced::widget::tooltip(
		button(icon(picture, 14.0, move |theme| {
			let color = controls::card_color(theme).text;
			color.scale_alpha(if enabled { 1.0 } else { 0.35 })
		}))
		.padding(5)
		.style(controls::ghost)
		.on_press_maybe(message),
		text(hint).size(12),
		iced::widget::tooltip::Position::Bottom,
	)
	.padding(6)
	.style(controls::surface)
	.into()
}

// --------------------------------------------------------------------- page

const SCROLLER: &str = "dashboard-widgets";

/// Scrolls just enough to show the whole of a widget.
pub fn reveal(widget: &str) -> iced::Task<Message> {
	controls::reveal(mark(widget).into(), iced::widget::Id::new(SCROLLER))
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let page = &state.dashboards.page;
	if let Some(form) = page.form() {
		return editor(state, form, metrics);
	}
	let inset = metrics.padding;
	let mut body = column![controls::inset_right(header(page, metrics), inset)]
		.spacing(metrics.spacing)
		.width(Fill)
		.height(Fill);
	let content: Element<'a, Message> = if !page.loaded {
		Space::new().into()
	} else if page.dashboard().is_none() {
		start(metrics)
	} else {
		body = body.push(controls::inset_right(time_row(state, metrics), inset));
		if page.widgets().next().is_none() {
			empty(metrics)
		} else {
			grid(state, metrics)
		}
	};
	let list = controls::card_pane(
		content,
		controls::page_room(metrics),
		iced::widget::Id::new(SCROLLER),
	);
	// Dropping a widget counts wherever on the page it happens; leaving the
	// page puts it back.
	body = body.push(
		mouse_area(list)
			.on_release(Message::Dashboards(Action::Dropped))
			.on_exit(Message::Dashboards(Action::DragCancelled)),
	);
	let page_body = container(body)
		.padding(controls::edge_padding(inset))
		.width(Fill)
		.height(Fill);
	stack![page_body, notice(page, metrics)].into()
}

/// Which dashboard is open, with the others behind it, and what can be done
/// with it.
fn header<'a>(page: &'a Page, metrics: &Metrics) -> Element<'a, Message> {
	let size = controls::popup_title_size(metrics);
	let Some(dashboard) = page.dashboard() else {
		return controls::place_title(
			zenosyne_core::quick_menu::Page::Dashboards,
			"Dashboards",
			None,
			metrics,
		)
		.into();
	};
	let title = button(
		row![
			container(
				text(&dashboard.name)
					.size(size)
					.font(Font {
						weight: font::Weight::Bold,
						..Font::DEFAULT
					})
					.wrapping(text::Wrapping::None),
			)
			.max_width(
				(metrics.size.width
					- metrics.padding * 2.0
					- controls::place_picture_size(metrics)
					- if page.editing { 200.0 } else { 150.0 })
				.max(80.0)
			)
			.clip(true),
			icon(ActionIcon::ChevronDown, 12.0, quiet_color),
		]
		.spacing(8)
		.align_y(Alignment::Center),
	)
	.padding([2, 6])
	.style(controls::ghost)
	.on_press(if page.over == Some(Over::Dashboards) {
		Act::Close.into()
	} else {
		Act::ShowDashboards.into()
	});
	let picture = super::quick_menu::picture(
		zenosyne_core::quick_menu::Page::Dashboards,
		controls::place_picture_size(metrics),
	);
	let title = anchored_menu::anchored_popover(
		title,
		dashboards_menu(page, metrics),
		page.over == Some(Over::Dashboards),
		Act::Close.into(),
		(metrics.size.width - metrics.padding * 2.0).min(320.0),
	);
	let more = anchored_menu::anchored_dropdown(
		icon_button(
			ActionIcon::More,
			"More",
			Some(if page.over == Some(Over::Menu) {
				Act::Close.into()
			} else {
				Act::ShowMenu.into()
			}),
		),
		dashboard_menu(page, metrics),
		page.over == Some(Over::Menu),
		Act::Close.into(),
		MENU_WIDTH,
	);
	let mut bar = row![
		picture,
		container(title).width(Fill),
		icon_button(
			ActionIcon::Plus,
			"Add a widget",
			Some(Act::AddWidget(None).into()),
		),
	]
	.spacing(2)
	.align_y(Alignment::Center);
	bar = if page.editing {
		bar.push(
			button(text("Done").size(metrics.label()))
				.padding([4, 10])
				.style(controls::primary)
				.on_press(Act::Edit(false).into()),
		)
	} else {
		bar.push(icon_button(
			ActionIcon::Pencil,
			"Edit layout",
			Some(Act::Edit(true).into()),
		))
	};
	bar.push(more).into()
}

/// The time every widget shows that has none of its own.
fn time_row<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let page = &state.dashboards.page;
	let today = crate::clock::now().date_naive();
	let range = page.range();
	let mut bar = row![choose(
		with(Range::CHOICES.to_vec(), range),
		&range,
		|range| range.label(),
		|range| Act::Range(range).into(),
		metrics,
	)]
	.spacing(4)
	.align_y(Alignment::Center);
	if range.has_pages() {
		bar = bar.push(icon_button(
			ActionIcon::ChevronLeft,
			"Earlier",
			Some(Act::Earlier.into()),
		));
	}
	bar = bar.push(
		text(page.span_label(today))
			.size(metrics.label())
			.wrapping(text::Wrapping::None),
	);
	if range.has_pages() {
		bar = bar.push(icon_button(
			ActionIcon::ChevronRight,
			"Later",
			(page.back > 0).then(|| Act::Later.into()),
		));
	}
	if page.back > 0 {
		bar = bar.push(
			button(text("Latest").size(metrics.label()))
				.padding([3, 8])
				.style(controls::ghost)
				.on_press(Act::Latest.into()),
		);
	}
	bar.wrap().vertical_spacing(4).into()
}

/// `options` with `chosen` among them. A value from another device or a newer
/// build may not be one this one offers.
fn with<T: PartialEq>(mut options: Vec<T>, chosen: T) -> Vec<T> {
	if !options.contains(&chosen) {
		options.push(chosen);
	}
	options
}

/// What was just done, with the way back. It stays until the next thing that
/// can be taken back, or until it is put away.
fn notice<'a>(page: &'a Page, metrics: &Metrics) -> Element<'a, Message> {
	let Some(notice) = &page.notice else {
		return Space::new().into();
	};
	let size = metrics.label();
	let mut line = row![text(&notice.text).size(size).width(Fill)]
		.spacing(6)
		.align_y(Alignment::Center);
	if notice.undo {
		line = line.push(
			button(text("Undo").size(size))
				.padding([4, 10])
				.style(controls::subtle_primary)
				.on_press(Act::Undo.into()),
		);
	}
	line = line.push(icon_button(
		ActionIcon::Cross,
		"Put away",
		Some(Act::HideNotice.into()),
	));
	container(iced::widget::opaque(
		container(line)
			.padding(Padding::new(8.0).left(12.0))
			.max_width(420)
			.style(controls::surface),
	))
	.padding(metrics.padding)
	.center_x(Fill)
	.align_bottom(Fill)
	.into()
}

// -------------------------------------------------------------- empty pages

/// Before there is any dashboard: what a first one can be.
fn start<'a>(metrics: &Metrics) -> Element<'a, Message> {
	column![
		quiet(
			"Put any numbers Zenosyne records side by side: weight, food, screen time, habits, focus. Start with one of these and change it however you like.",
			metrics.label(),
		),
		templates(metrics),
	]
	.spacing(metrics.spacing)
	.into()
}

fn templates<'a>(metrics: &Metrics) -> Element<'a, Message> {
	column(Template::ALL.map(|template| {
		choice(
			template.label(),
			template.hint(),
			Act::Create(template),
			metrics,
		)
	}))
	.spacing(6)
	.into()
}

/// A row that is pressed whole: a name with a line about it.
fn choice<'a>(name: &'a str, hint: &'a str, act: Act, metrics: &Metrics) -> Element<'a, Message> {
	button(
		column![
			bold(name, metrics.label() + 1.0),
			quiet(hint, metrics.label() - 1.0),
		]
		.spacing(2)
		.width(Fill),
	)
	.padding([8, 12])
	.width(Fill)
	.style(controls::secondary)
	.on_press(act.into())
	.into()
}

/// A dashboard with nothing on it yet: the kinds of widget to begin with.
fn empty<'a>(metrics: &Metrics) -> Element<'a, Message> {
	column![
		bold("Nothing on it yet", metrics.label() + 2.0),
		quiet("What should the first widget be?", metrics.label()),
		kinds(None, metrics, |kind| Act::AddWidget(Some(kind)).into()),
	]
	.spacing(metrics.spacing)
	.into()
}

/// The kinds of widget, each with a picture of it.
fn kinds<'a>(
	chosen: Option<WidgetKind>,
	metrics: &Metrics,
	on_press: impl Fn(WidgetKind) -> Message,
) -> Element<'a, Message> {
	let tile = |kind: WidgetKind| {
		let chosen = chosen == Some(kind);
		button(
			column![
				container(chart::picture(kind)).height(28),
				text(kind.label()).size(metrics.label()),
			]
			.spacing(4)
			.width(Fill)
			.align_x(Alignment::Center),
		)
		.padding([8, 6])
		.width(Fill)
		.style(move |theme: &Theme, status| {
			let mut style = controls::secondary(theme, status);
			if chosen {
				style.border.color = theme.palette().primary;
				style.border.width = 2.0;
			}
			style
		})
		.on_press(on_press(kind))
	};
	let mut tiles = column![].spacing(6);
	for three in WidgetKind::ALL.chunks(3) {
		tiles = tiles.push(row(three.iter().map(|kind| tile(*kind).into())).spacing(6));
	}
	tiles.into()
}

// ------------------------------------------------------------------ widgets

/// The widgets, in as many columns as there is room for.
fn grid<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let page = &state.dashboards.page;
	let room = metrics.size.width - metrics.padding * 2.0;
	let columns = columns(room);
	let one = (room - GAP * f32::from(columns - 1)) / f32::from(columns);
	let widgets: Vec<&Widget> = page.widgets().collect();
	let widths: Vec<u8> = widgets.iter().map(|widget| widget.body.width).collect();
	let mut lines = column![].spacing(GAP).width(Fill);
	for line in rows(&widths, columns) {
		// Neighbors are as tall as the tallest of them, so that rows line up.
		let height = line
			.iter()
			.map(|(index, _)| widgets[*index].body.height.pixels())
			.fold(0.0, f32::max);
		let taken: u8 = line.iter().map(|(_, width)| width).sum();
		let last = line.len() - 1;
		let mut cards = row![].spacing(GAP).width(Fill);
		for (place, (index, width)) in line.into_iter().enumerate() {
			let card = widget(state, widgets[index], height, columns, metrics);
			let wide = f32::from(width) * one + GAP * f32::from(width - 1);
			// The last one gives way to the scrollbar while there is one.
			let wide = if place == last && taken == columns {
				Fill
			} else {
				Length::Fixed(wide)
			};
			cards = cards.push(container(card).width(wide));
		}
		lines = lines.push(cards);
	}
	if page.editing {
		lines = lines.push(
			button(
				row![
					icon(ActionIcon::Plus, metrics.label(), quiet_color),
					quiet("Add a widget", metrics.label()),
				]
				.spacing(6)
				.align_y(Alignment::Center),
			)
			.padding(10)
			.width(Fill)
			.style(controls::secondary)
			.on_press(Act::AddWidget(None).into()),
		);
	}
	// The notice at the bottom does not cover the last one.
	if page.notice.is_some() {
		lines = lines.push(Space::new().height(48));
	}
	lines.into()
}

fn widget<'a>(
	state: &'a State,
	widget: &'a Widget,
	height: f32,
	columns: u8,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let page = &state.dashboards.page;
	let id = &widget.id;
	let body: Element<'a, Message> = match page.views.get(id) {
		Some(view) => shown(state, id, view, height, Some(page), metrics),
		None => Space::new().width(Fill).height(Fill).into(),
	};
	let drag = state.dashboards.drag.as_ref();
	let target = drag.is_some_and(|drag| drag.over.as_ref() == Some(id));
	let dragged = drag.is_some_and(|drag| drag.widget == *id);
	let mut card = column![container(body).height(height - PADDING * 2.0)].spacing(6);
	if page.editing {
		card = card.push(tools(widget, columns));
	}
	let card = container(card)
		.id(iced::widget::Id::from(mark(id)))
		.padding(PADDING)
		.width(Fill)
		.style(move |theme: &Theme| {
			let mut style = controls::card_surface(theme);
			if target {
				style.border.color = theme.palette().primary;
				style.border.width = 2.0;
			}
			if dragged {
				style.background = Some(theme.extended_palette().background.weak.color.into());
			}
			style
		});
	let card = super::motion::squash(card, state.motion.mark(&mark(id)));
	let mut area = mouse_area(card);
	if page.editing {
		area = area
			.on_press(Message::Dashboards(Action::Drag(id.clone())))
			.on_enter(Message::Dashboards(Action::DragOver(id.clone())))
			.interaction(if drag.is_some() {
				mouse::Interaction::Grabbing
			} else {
				mouse::Interaction::Grab
			});
	}
	area.into()
}

/// What changes a widget where it is, under it while the layout is edited.
fn tools<'a>(widget: &'a Widget, columns: u8) -> Element<'a, Message> {
	let id = &widget.id;
	let body = &widget.body;
	let size = |width: Option<u8>, height: Option<Height>| {
		let sized = width.is_some() || height.is_some();
		sized.then(|| {
			Act::SizeWidget(
				id.clone(),
				width.unwrap_or(body.width),
				height.unwrap_or(body.height),
			)
			.into()
		})
	};
	row![
		icon_button(
			ActionIcon::ChevronLeft,
			"Move earlier",
			Some(Act::StepWidget(id.clone(), false).into()),
		),
		icon_button(
			ActionIcon::ChevronRight,
			"Move later",
			Some(Act::StepWidget(id.clone(), true).into()),
		),
		icon_button(
			ActionIcon::Narrower,
			"Narrower",
			size(step_width(body.width, columns, false), None),
		),
		icon_button(
			ActionIcon::Wider,
			"Wider",
			size(step_width(body.width, columns, true), None),
		),
		icon_button(
			ActionIcon::Shorter,
			"Shorter",
			size(None, body.height.step(false)),
		),
		icon_button(
			ActionIcon::Taller,
			"Taller",
			size(None, body.height.step(true)),
		),
		icon_button(
			ActionIcon::Pencil,
			"Change",
			Some(Act::EditWidget(id.clone()).into()),
		),
		icon_button(
			ActionIcon::Trash,
			"Remove",
			Some(Act::RemoveWidget(id.clone()).into()),
		),
	]
	.wrap()
	.into()
}

/// A widget's title and what it shows, `height` tall with its padding. `page`
/// is there on a dashboard, and not where one is being made.
fn shown<'a>(
	state: &'a State,
	id: &'a str,
	view: &'a View,
	height: f32,
	page: Option<&'a Page>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let words: Element<'a, Message> = match &view.content {
		// A note without a title begins at the top.
		Content::Note(note) if view.title.is_empty() => {
			controls::scrollable(notes::rendered_plainly(note, size))
				.width(Fill)
				.height(Fill)
				.into()
		}
		_ => container(
			column![
				bold(&view.title, size).wrapping(text::Wrapping::None),
				quiet(&view.caption, size - 2.0).wrapping(text::Wrapping::None),
			]
			.spacing(1),
		)
		.width(Fill)
		.clip(true)
		.into(),
	};
	let mut heading = row![words].spacing(2);
	if let Some(page) = page {
		if let Some(metric) = &view.log {
			heading = heading.push(icon_button(
				ActionIcon::Plus,
				"Write a value down",
				Some(Act::StartLog(Box::new(metric.clone())).into()),
			));
		}
		let open = page.over == Some(Over::WidgetMenu(id.to_owned()));
		heading = heading.push(anchored_menu::anchored_dropdown(
			icon_button(
				ActionIcon::More,
				"More",
				Some(if open {
					Act::Close.into()
				} else {
					Act::ShowWidgetMenu(id.to_owned()).into()
				}),
			),
			widget_menu(page, id, view, open, metrics),
			open,
			Act::Close.into(),
			MENU_WIDTH,
		));
	}
	let picture = || {
		let hover = state
			.dashboards
			.hover
			.as_ref()
			.filter(|(over, _)| over == id)
			.map(|(_, spot)| spot.as_ref());
		let id = id.to_owned();
		chart::chart(Cow::Borrowed(&view.content), hover, move |spot| {
			Message::Dashboards(Action::Hover(id.clone(), spot))
		})
	};
	let mut card = column![heading].spacing(6).width(Fill).height(Fill);
	match &view.content {
		Content::Number(number) => {
			card = card.push(headline(number, size));
			// A short one with a rule has no room for the small line.
			if number.points.len() > 1 && (number.held.is_none() || height > 150.0) {
				card = card.push(picture());
			}
		}
		Content::Goal(goal) => {
			card = card.push(goal_words(goal, size)).push(picture());
		}
		Content::Chart(shown) => {
			let legend = shapes::legend(shown);
			card = card.push(picture());
			if !legend.is_empty() {
				let names = legend.into_iter().map(|(ink, name)| {
					row![chart::swatch(ink), quiet(name, size - 2.0)]
						.spacing(4)
						.align_y(Alignment::Center)
						.into()
				});
				card = card.push(row(names).spacing(10).wrap());
			}
		}
		Content::Heatmap(_) => card = card.push(picture()),
		Content::Note(_) if view.title.is_empty() => {}
		Content::Note(words) => {
			card = card.push(
				controls::scrollable(notes::rendered_plainly(words, size))
					.width(Fill)
					.height(Fill),
			);
		}
		Content::Nothing(nothing) => {
			card = card.push(
				container(quiet(nothing.text(crate::clock::now().date_naive()), size).center())
					.center(Fill),
			);
		}
	}
	card.into()
}

/// One number, big, and how it changed.
fn headline<'a>(number: &'a Number, size: f32) -> Element<'a, Message> {
	let mut lines = column![bold(number.text(), size * 2.0)].spacing(2);
	if let Some(change) = &number.change {
		let arrow = match change.up {
			Some(true) => "↑ ",
			Some(false) => "↓ ",
			None => "",
		};
		let good = change.good;
		let moved = text(format!("{arrow}{}", change.text))
			.size(size - 1.0)
			.style(move |theme: &Theme| judged(theme, good));
		lines = lines.push(
			row![moved, quiet(&change.since, size - 1.0)]
				.spacing(4)
				.wrap(),
		);
	}
	if let Some(held) = &number.held {
		let mark = match held.met {
			Some(true) => "✓ ",
			Some(false) => "✗ ",
			None => "",
		};
		let met = held.met;
		lines = lines.push(
			row![
				text(mark)
					.size(size - 1.0)
					.style(move |theme: &Theme| judged(theme, met)),
				quiet(&held.rule, size - 1.0),
			]
			.wrap(),
		);
	}
	lines.into()
}

/// The color of something good. What is not is said by its sign alone, as
/// nobody is scolded here.
fn judged(theme: &Theme, good: Option<bool>) -> text::Style {
	let palette = theme.extended_palette();
	text::Style {
		color: Some(if good == Some(true) {
			palette.success.base.color
		} else {
			palette.secondary.base.color
		}),
	}
}

fn goal_words<'a>(goal: &'a Goal, size: f32) -> Element<'a, Message> {
	let mut lines = column![bold(goal.summary(), size * 1.5)].spacing(1);
	let streaks = goal.streaks();
	if !streaks.is_empty() {
		lines = lines.push(quiet(streaks, size - 1.0));
	}
	lines.into()
}

// -------------------------------------------------------------------- menus

fn menu<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	container(content)
		.padding(6)
		.width(Fill)
		.style(controls::surface)
		.into()
}

fn menu_item<'a>(
	label: impl text::IntoFragment<'a>,
	act: Act,
	metrics: &Metrics,
) -> Element<'a, Message> {
	button(text(label).size(metrics.label()))
		.padding([5, 8])
		.width(Fill)
		.style(controls::ghost)
		.on_press(act.into())
		.into()
}

/// The dashboards to switch to, and to put in order.
fn dashboards_menu<'a>(page: &'a Page, metrics: &Metrics) -> Element<'a, Message> {
	if page.over != Some(Over::Dashboards) {
		return Space::new().into();
	}
	let dashboards = &page.library.dashboards;
	let mut list = column![].spacing(2);
	for (index, dashboard) in dashboards.iter().enumerate() {
		let id = &dashboard.id;
		let open = page.current.as_ref() == Some(id);
		let tick: Element<'a, Message> = if open {
			icon(ActionIcon::Check, 12.0, |theme| theme.palette().primary)
		} else {
			Space::new().width(12).into()
		};
		let mut line = row![
			button(
				row![tick, text(&dashboard.name).size(metrics.label())]
					.spacing(8)
					.align_y(Alignment::Center),
			)
			.padding([5, 8])
			.width(Fill)
			.style(controls::ghost)
			.on_press(Act::Choose(id.clone()).into())
		]
		.align_y(Alignment::Center);
		if dashboards.len() > 1 {
			line = line
				.push(icon_button(
					ActionIcon::ChevronUp,
					"Move up",
					(index > 0).then(|| Act::MoveDashboard(id.clone(), false).into()),
				))
				.push(icon_button(
					ActionIcon::ChevronDown,
					"Move down",
					(index + 1 < dashboards.len())
						.then(|| Act::MoveDashboard(id.clone(), true).into()),
				));
		}
		list = list.push(line);
	}
	menu(
		column![
			container(controls::scrollable(list)).max_height(320),
			iced::widget::rule::horizontal(1),
			menu_item("New dashboard…", Act::ShowTemplates, metrics),
		]
		.spacing(4),
	)
}

fn dashboard_menu<'a>(page: &'a Page, metrics: &Metrics) -> Element<'a, Message> {
	if page.over != Some(Over::Menu) {
		return Space::new().into();
	}
	let mut items = column![
		menu_item("Add a widget…", Act::AddWidget(None), metrics),
		menu_item(
			if page.editing {
				"Done editing"
			} else {
				"Edit layout"
			},
			Act::Edit(!page.editing),
			metrics,
		),
		menu_item("Rename…", Act::StartNaming, metrics),
		menu_item("Duplicate", Act::Duplicate, metrics),
		menu_item("New dashboard…", Act::ShowTemplates, metrics),
	];
	if let Some(label) = page.undo_label() {
		items = items.push(menu_item(format!("Undo “{label}”"), Act::Undo, metrics));
	}
	menu(items.push(menu_item("Delete…", Act::AskDelete, metrics)))
}

fn widget_menu<'a>(
	page: &'a Page,
	id: &'a str,
	view: &'a View,
	open: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	if !open {
		return Space::new().into();
	}
	let id = || id.to_owned();
	let mut items = column![menu_item("Change…", Act::EditWidget(id()), metrics)];
	if view.has_table() {
		items = items.push(menu_item("Show as a table", Act::ShowTable(id()), metrics));
	}
	if let Some(metric) = &view.log {
		items = items.push(menu_item(
			"Write a value down…",
			Act::StartLog(Box::new(metric.clone())),
			metrics,
		));
	}
	items = items
		.push(menu_item("Duplicate", Act::DuplicateWidget(id()), metrics))
		.push(menu_item(
			"Move earlier",
			Act::StepWidget(id(), false),
			metrics,
		))
		.push(menu_item(
			"Move later",
			Act::StepWidget(id(), true),
			metrics,
		));
	for other in &page.library.dashboards {
		if page.current.as_ref() != Some(&other.id) {
			items = items.push(menu_item(
				format!("Move to “{}”", other.name),
				Act::SendWidget(id(), other.id.clone()),
				metrics,
			));
		}
	}
	items = items.push(menu_item("Remove", Act::RemoveWidget(id()), metrics));
	menu(container(controls::scrollable(items)).max_height(360))
}

// ------------------------------------------------------------------ dialogs

/// What is open over the whole window, if anything is.
pub fn dialog<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let page = &state.dashboards.page;
	let body = match page.over.as_ref()? {
		Over::Templates => column![
			controls::page_title("New dashboard", None, metrics),
			quiet(
				"Everything on it can be changed afterwards.",
				metrics.label()
			),
			container(controls::scrollable(templates(metrics)))
				.max_height((metrics.size.height - 200.0).max(160.0)),
			row![
				Space::new().width(Fill),
				plain("Cancel", Act::Close, metrics)
			],
		]
		.spacing(12)
		.into(),
		Over::Name(name) => naming(name, metrics),
		Over::Delete(question) => deleting(question, metrics),
		Over::Table(id) => table(page.views.get(id)?, metrics),
		Over::Log(log) => logging(log, metrics),
		Over::Dashboards | Over::Menu | Over::WidgetMenu(_) | Over::Widget(_) => return None,
	};
	Some(controls::modal(body, Act::Close.into()))
}

fn plain<'a>(label: &'a str, act: Act, metrics: &Metrics) -> Element<'a, Message> {
	button(text(label).size(metrics.label()))
		.padding([6, 12])
		.style(controls::secondary)
		.on_press(act.into())
		.into()
}

fn naming<'a>(name: &'a str, metrics: &Metrics) -> Element<'a, Message> {
	let ready = !name.trim().is_empty();
	column![
		controls::page_title("Rename the dashboard", None, metrics),
		controls::text_input("Name", name)
			.id(NAME_ID)
			.on_input(|name| Act::NameTyped(name).into())
			.on_submit_maybe(ready.then(|| Act::SaveName.into()))
			.size(metrics.label())
			.padding([6, 8]),
		row![
			Space::new().width(Fill),
			plain("Cancel", Act::Close, metrics),
			button(text("Rename").size(metrics.label()))
				.padding([6, 12])
				.style(controls::primary)
				.on_press_maybe(ready.then(|| Act::SaveName.into())),
		]
		.spacing(8),
	]
	.spacing(12)
	.into()
}

fn deleting<'a>(question: &'a Question, metrics: &Metrics) -> Element<'a, Message> {
	column![
		controls::page_title(&question.title, None, metrics),
		text(&question.text).size(metrics.label()),
		row![
			Space::new().width(Fill),
			plain("Cancel", Act::Close, metrics),
			button(text("Delete").size(metrics.label()))
				.padding([6, 12])
				.style(controls::danger)
				.on_press(Act::Delete.into()),
		]
		.spacing(8),
	]
	.spacing(12)
	.into()
}

/// A widget's values in words, the newest first.
fn table<'a>(view: &'a View, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let table = view.table(crate::clock::now().date_naive());
	let line = |cells: Vec<String>, head: bool| {
		row(cells.into_iter().enumerate().map(|(place, cell)| {
			let cell = text(cell).size(size);
			let cell = if head {
				cell.style(text::secondary)
			} else {
				cell
			};
			let side = if place == 0 {
				Alignment::Start
			} else {
				Alignment::End
			};
			cell.width(Fill).align_x(side).into()
		}))
		.spacing(8)
		.width(Fill)
	};
	let mut lines = column![].width(Fill);
	for cells in table.rows {
		lines = lines
			.push(container(line(cells, false)).padding([5, 0]))
			.push(iced::widget::rule::horizontal(1));
	}
	column![
		controls::page_heading(&view.title, &view.caption, None, metrics),
		container(controls::scroll_header(
			container(line(table.head, true)).padding(Padding::ZERO.right(12)),
			controls::scroll_pane(lines, Padding::ZERO.right(12)),
			4.0,
		))
		.max_height((metrics.size.height - 210.0).max(140.0)),
		row![
			Space::new().width(Fill),
			plain("Close", Act::Close, metrics)
		],
	]
	.spacing(10)
	.into()
}

/// Writing down a value for a metric that is written down by hand.
fn logging<'a>(log: &'a LogForm, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let mut line = row![
		controls::text_input("Value", &log.value)
			.id(LOG_ID)
			.on_input(|value| Act::LogValue(value).into())
			.on_submit(Act::SaveLog.into())
			.size(size)
			.padding([6, 8])
			.width(110),
	]
	.spacing(8)
	.align_y(Alignment::Center);
	let units = log.metric.shown.alternatives();
	line = if units.len() > 1 {
		line.push(choose(
			units,
			&log.unit,
			|unit: &Unit| unit.symbol().to_owned(),
			|unit| Act::LogUnit(unit).into(),
			metrics,
		))
	} else {
		line.push(quiet(log.unit.symbol().to_owned(), size))
	};
	line = line.push(controls::date_chip(
		&log.day.to_string(),
		false,
		true,
		size,
		|day| match day.parse() {
			Ok(day) => Act::LogDay(day).into(),
			Err(_) => Message::Ignored,
		},
	));
	let mut form = column![
		controls::page_title(&log.metric.name, None, metrics),
		line.wrap().vertical_spacing(6),
	]
	.spacing(12);
	if let Some(error) = &log.error {
		form = form.push(text(error).size(size).style(text::danger));
	}
	form.push(
		row![
			Space::new().width(Fill),
			plain("Cancel", Act::Close, metrics),
			button(text("Save").size(size))
				.padding([6, 12])
				.style(controls::primary)
				.on_press(Act::SaveLog.into()),
		]
		.spacing(8),
	)
	.into()
}

// ------------------------------------------------------- the widget's editor

fn edit(edit: WidgetEdit) -> Message {
	Act::Widget(edit).into()
}

/// Makes or changes a widget. What it will look like stays on top while its
/// settings scroll underneath.
fn editor<'a>(state: &'a State, form: &'a WidgetForm, metrics: &Metrics) -> Element<'a, Message> {
	let page = &state.dashboards.page;
	let size = metrics.label();
	let inset = metrics.padding;
	let ready = form.finish();
	let title = if form.id.is_some() {
		"Change widget"
	} else {
		"Add a widget"
	};
	let heading = row![
		controls::page_title(title, None, metrics),
		plain("Cancel", Act::Close, metrics),
		button(text(if form.id.is_some() { "Save" } else { "Add" }).size(size))
			.padding([6, 12])
			.style(controls::primary)
			.on_press_maybe(ready.is_ok().then(|| Act::SaveWidget.into())),
	]
	.spacing(8)
	.align_y(Alignment::Center);

	let parts = form.parts();
	let height = parts.height.pixels().min(metrics.size.height * 0.35);
	let sample: Element<'a, Message> = match &page.preview {
		Some(view) => shown(state, PREVIEW, view, height, None, metrics),
		None => container(quiet(
			ready
				.as_ref()
				.err()
				.copied()
				.unwrap_or("It will be shown here"),
			size,
		))
		.center(Fill)
		.into(),
	};
	let sample = container(sample)
		.padding(PADDING)
		.width(Fill)
		.height(height)
		.style(controls::card_surface);

	let mut settings = column![field(
		"Show as",
		column![
			kinds(Some(form.kind()), metrics, |kind| edit(WidgetEdit::Kind(
				kind
			))),
			quiet(form.kind().hint(), size - 1.0),
		]
		.spacing(6),
		metrics,
	),]
	.spacing(14)
	.width(Fill);
	if form.kind() == WidgetKind::Note {
		settings = settings.push(field("Text", note(state, metrics), metrics));
	} else {
		settings = settings.push(field(
			form.kind().numbers_label(),
			numbers(state, form, metrics),
			metrics,
		));
	}
	settings = settings.push(field(
		"Title",
		controls::text_input(&form.usual_title(), &parts.title)
			.on_input(|title| edit(WidgetEdit::Title(title)))
			.size(size)
			.padding([6, 8]),
		metrics,
	));
	if form.metric().is_some() && form.kind() != WidgetKind::Note {
		settings = settings.push(details(form, metrics));
		settings = settings.push(target(form, metrics));
	}
	settings = settings.push(field("Size", sizes(form, metrics), metrics));
	if form.id.is_some()
		&& let Err(missing) = ready
	{
		settings = settings.push(quiet(missing, size));
	}

	container(
		column![
			controls::inset_right(heading, inset),
			controls::inset_right(sample, inset),
			controls::scroll_pane(settings, Padding::ZERO.right(inset).bottom(inset))
				.width(Fill)
				.height(Fill),
		]
		.spacing(12),
	)
	.padding(controls::edge_padding(inset))
	.width(Fill)
	.height(Fill)
	.into()
}

fn field<'a>(
	label: &'a str,
	content: impl Into<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	column![
		controls::field_label(label, metrics.label() - 1.0),
		content.into()
	]
	.spacing(5)
	.width(Fill)
	.into()
}

fn note<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	controls::text_editor_with_history(&state.dashboards.note, |action| {
		Message::Dashboards(Action::Note(action))
	})
	.placeholder("Anything to keep beside the numbers. Markdown works.")
	.size(metrics.label())
	.height(140)
	.into()
}

/// The numbers it shows. The ones after the first share its axis, so only
/// those that measure the same are offered.
fn numbers<'a>(state: &'a State, form: &'a WidgetForm, metrics: &Metrics) -> Element<'a, Message> {
	let chooser = |place: usize| {
		let choose = Choose::new(move |metric| edit(WidgetEdit::Metric(place, Box::new(metric))));
		if place == 0 {
			return choose;
		}
		let first = form.metric().map(|first| first.unit.clone());
		let taken = form.parts().metrics.clone();
		choose.among(move |metric: &Metric| {
			!taken.contains(&metric.key)
				&& first
					.as_ref()
					.is_none_or(|first| first.converts_to(&metric.unit))
		})
	};
	let names = form.names();
	let count = names.len();
	let several = count > 1;
	let mut list = column![].spacing(6).width(Fill);
	for (place, name) in names.into_iter().enumerate() {
		let key = metric_field(place);
		let name = Some(name.unwrap_or_else(|| "No longer there".into()));
		let mut line = row![].spacing(8).align_y(Alignment::Center);
		if several {
			line = line.push(chart::swatch(shapes::Ink::Series(place as u8)));
		}
		line = line.push(target_editor::metric_field(
			&key,
			name,
			chooser(place),
			metrics,
		));
		if place > 0 {
			line = line.push(icon_button(
				ActionIcon::Cross,
				"Take it off",
				Some(edit(WidgetEdit::RemoveMetric(place))),
			));
		}
		list = list
			.push(line)
			.push(target_editor::metric_list(state, &key, metrics));
	}
	if count == 0 {
		let key = metric_field(0);
		list = list
			.push(target_editor::metric_field(&key, None, chooser(0), metrics))
			.push(target_editor::metric_list(state, &key, metrics));
	} else if form.has_room() {
		let key = metric_field(count);
		list = list
			.push(target_editor::metric_field(
				&key,
				Some("Add another beside it…".into()),
				chooser(count),
				metrics,
			))
			.push(target_editor::metric_list(state, &key, metrics));
	}
	list.into()
}

/// A setting's name on the left and its choices on the right.
fn setting<'a>(
	label: &'a str,
	content: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	row![text(label).size(metrics.label()).width(Fill), content]
		.spacing(8)
		.align_y(Alignment::Center)
		.into()
}

fn details<'a>(form: &'a WidgetForm, metrics: &Metrics) -> Element<'a, Message> {
	let parts = form.parts();
	let mut lines = column![].spacing(4).width(Fill);
	let units = form.units();
	if units.len() > 1 {
		lines = lines.push(setting(
			"Unit",
			choose(
				units,
				&form.unit(),
				|unit: &Unit| unit.symbol().to_owned(),
				|unit| edit(WidgetEdit::Unit(unit)),
				metrics,
			),
			metrics,
		));
	}
	if form.kind() != WidgetKind::Goal {
		let aggs = form.aggs();
		let names = aggs.clone();
		lines = lines.push(setting(
			"Taken together as",
			choose(
				aggs.into_iter().map(|(agg, _)| agg),
				&parts.agg,
				move |agg| {
					names
						.iter()
						.find(|(one, _)| one == agg)
						.map(|(_, name)| name.clone())
						.unwrap_or_default()
				},
				|agg| edit(WidgetEdit::Agg(agg)),
				metrics,
			),
			metrics,
		));
	}
	if form.kind().takes_bucket() {
		lines = lines.push(setting(
			"One point for each",
			choose(
				Bucket::ALL,
				&parts.bucket,
				|bucket| bucket.label().to_owned(),
				|bucket| edit(WidgetEdit::Bucket(bucket)),
				metrics,
			),
			metrics,
		));
	}
	if form.takes_average() {
		lines = lines.push(setting(
			"7-day average",
			controls::toggler(parts.average)
				.on_toggle(|average| edit(WidgetEdit::Average(average)))
				.into(),
			metrics,
		));
	}
	let ranges: Vec<Option<Range>> = std::iter::once(None)
		.chain(Range::CHOICES.map(Some))
		.collect();
	lines = lines.push(setting(
		"Time",
		choose(
			with(ranges, parts.range),
			&parts.range,
			|range| range.map_or_else(|| "The dashboard's".to_owned(), Range::label),
			|range| edit(WidgetEdit::Range(range)),
			metrics,
		),
		metrics,
	));
	field("Details", lines, metrics)
}

/// The rule it is held against: a goal always has one, and a chart can show
/// it as a line.
fn target<'a>(form: &'a WidgetForm, metrics: &Metrics) -> Element<'a, Message> {
	let goal = form.kind() == WidgetKind::Goal;
	if !goal && !form.kind().takes_rule() {
		return Space::new().into();
	}
	let mut lines = column![].spacing(6).width(Fill);
	if !goal {
		lines = lines.push(setting(
			"Hold it against a target",
			controls::toggler(form.rule.is_some())
				.on_toggle(|on| edit(WidgetEdit::Rule(on)))
				.into(),
			metrics,
		));
	}
	if let Some(rule) = &form.rule {
		let on = |change| edit(WidgetEdit::RuleEdit(change));
		lines = lines
			.push(target_editor::rule_row(rule, on, metrics))
			.push(target_editor::window_row(
				rule,
				&Window::CHOICES,
				on,
				metrics,
			))
			.push(target_editor::missing(rule, metrics));
	}
	field(if goal { "Goal" } else { "Target" }, lines, metrics)
}

fn sizes<'a>(form: &'a WidgetForm, metrics: &Metrics) -> Element<'a, Message> {
	let parts = form.parts();
	let widths = [(1, "1"), (2, "2"), (3, "3"), (4, "4")].map(|(width, label)| {
		(
			label,
			parts.width == width,
			Some(edit(WidgetEdit::Width(width))),
		)
	});
	let heights = Height::ALL.map(|height| {
		(
			height.label(),
			parts.height == height,
			Some(edit(WidgetEdit::Height(height))),
		)
	});
	column![
		setting("Columns", segmented(widths, metrics.label()), metrics),
		setting("Height", segmented(heights, metrics.label()), metrics),
		quiet(
			"A wide window has four columns, a narrow one fewer.",
			metrics.label() - 1.0
		),
	]
	.spacing(6)
	.into()
}

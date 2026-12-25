//! Choosing a metric and the rule it is held against. Objectives, habits and
//! dashboards all edit theirs here.

use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Element, Fill, Length, Theme};
use zenosyne_core::metrics::{
	Agg, Better, Comparison, Edit, Group, Kind, SuccessKind, TargetForm, Unit, Window,
};

use super::layout::Metrics;
use super::section_icon::{ActionIcon, action as icon};
use super::{button, controls};
use crate::app::{Message, State};
use crate::metrics::{Action, Choose, NewMetric, Picking};

/// One of a fixed set, with the name it goes by.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Choice<T> {
	pub id: T,
	pub name: String,
}

impl<T> std::fmt::Display for Choice<T> {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

/// A drop-down of `options`, as wide as what is chosen.
pub(super) fn choose<'a, T: Clone + PartialEq + 'a>(
	options: impl IntoIterator<Item = T>,
	chosen: &T,
	name: impl Fn(&T) -> String,
	on_select: impl Fn(T) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let options: Vec<_> = options
		.into_iter()
		.map(|id| Choice {
			name: name(&id),
			id,
		})
		.collect();
	let selected = Choice {
		id: chosen.clone(),
		name: name(chosen),
	};
	controls::pick_list(options, Some(selected), move |to: Choice<T>| {
		on_select(to.id)
	})
	.text_size(metrics.label())
	.padding([4, 6])
	.style(controls::quiet_pick_list_style)
	.into()
}

fn msg(action: Action) -> Message {
	Message::Metrics(action)
}

fn quiet<'a>(content: impl text::IntoFragment<'a>, metrics: &Metrics) -> text::Text<'a> {
	text(content).size(metrics.label()).style(text::secondary)
}

/// The button that shows which metric is chosen, and opens the list
/// ([`metric_list`]) to choose another from. `key` tells this field from
/// others.
pub(super) fn metric_field<'a>(
	key: &str,
	name: Option<String>,
	choose: Choose,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let caption = name.unwrap_or_else(|| "Choose a number…".into());
	button(
		row![
			text(caption).size(metrics.label()).width(Fill),
			icon(ActionIcon::ChevronDown, metrics.label(), |theme: &Theme| {
				theme.extended_palette().secondary.base.color
			}),
		]
		.spacing(6)
		.align_y(Alignment::Center),
	)
	.padding([5, 8])
	.width(Fill)
	.style(controls::secondary)
	.on_press(msg(Action::Pick(key.to_owned(), choose)))
	.into()
}

/// How tall the list may get before it scrolls.
const LIST_HEIGHT: f32 = 260.0;

/// The list under the field with `key`, while it is open.
pub(super) fn metric_list<'a>(
	state: &'a State,
	key: &str,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	Some(open_list(state, state.metrics.picking(key)?, metrics))
}

fn open_list<'a>(
	state: &'a State,
	picking: &'a Picking,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	if let Some(new) = &picking.new {
		return card(new_metric(new, metrics));
	}
	let mut list = column![].width(Fill);
	let mut any = false;
	for group in Group::ALL {
		let mut heading = Some(group.label());
		for metric in state
			.metrics
			.current
			.catalog
			.iter()
			.filter(|metric| metric.group == group && picking.lists(metric))
		{
			any = true;
			if let Some(heading) = heading.take() {
				list = list.push(
					container(text(heading).size(size - 1.0).style(text::secondary))
						.padding([4, 8]),
				);
			}
			list = list.push(
				button(
					row![
						text(&metric.name).size(size).width(Fill),
						text(metric.shown.symbol())
							.size(size - 1.0)
							.style(text::secondary),
					]
					.spacing(6)
					.align_y(Alignment::Center),
				)
				.padding([4, 8])
				.width(Fill)
				.style(controls::ghost)
				.on_press_with(move || msg(Action::Chosen(Box::new(metric.clone())))),
			);
		}
	}
	if !any {
		list = list.push(
			container(quiet(
				"Nothing Zenosyne records goes by that name.",
				metrics,
			))
			.padding(8),
		);
	}
	let mut content = column![
		controls::text_input("Search: weight, protein, an app…", &picking.query)
			.id(crate::metrics::SEARCH_ID)
			.on_input(|query| msg(Action::Query(query)))
			.size(size)
			.padding([5, 8])
			.width(Fill),
		container(controls::scrollable(list)).max_height(LIST_HEIGHT),
	]
	.spacing(4);
	if picking.makes_new() {
		let make = if picking.query.trim().is_empty() {
			"Make up your own…".to_owned()
		} else {
			format!("Make up “{}”…", picking.query.trim())
		};
		content = content.push(
			button(text(make).size(size))
				.padding([5, 8])
				.width(Fill)
				.style(controls::ghost)
				.on_press(msg(Action::New(true))),
		);
	}
	card(content)
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	container(content)
		.padding(6)
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

/// What makes up a metric of the person's own.
fn new_metric<'a>(new: &'a NewMetric, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let field = |placeholder: &str, value: &str, on: fn(String) -> Action| {
		controls::text_input(placeholder, value)
			.on_input(move |text| msg(on(text)))
			.on_submit(msg(Action::Create))
			.size(size)
			.padding([5, 8])
			.width(Fill)
	};
	let mut form = column![
		text("A number of your own").size(size + 1.0),
		quiet(
			"You write it down yourself, on a dashboard, and can hold it against a rule like any other.",
			metrics
		),
		field("Name, such as Pages read", &new.name, Action::NewName),
		field("Unit, such as pages (optional)", &new.unit, Action::NewUnit),
		choose(
			Kind::ALL,
			&new.kind,
			|kind| kind.label().to_owned(),
			|kind| msg(Action::NewKind(kind)),
			metrics,
		),
		row![
			quiet("What is good:", metrics),
			choose(
				[Better::Higher, Better::Lower, Better::Neither],
				&new.better,
				|better| better.label().to_owned(),
				|better| msg(Action::NewBetter(better)),
				metrics,
			),
		]
		.spacing(4)
		.align_y(Alignment::Center),
	]
	.spacing(6)
	.width(Fill);
	if let Some(error) = &new.error {
		form = form.push(text(error).size(size).style(text::danger));
	}
	form.push(
		row![
			button(text("Create").size(size))
				.style(controls::primary)
				.on_press(msg(Action::Create)),
			button(text("Back").size(size))
				.style(controls::secondary)
				.on_press(msg(Action::New(false))),
		]
		.spacing(6),
	)
	.into()
}

/// The rule alone: "at least", 150, "g".
pub(super) fn rule_row<'a>(
	form: &'a TargetForm,
	on: impl Fn(Edit) -> Message + Clone + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let number = |placeholder: &str, value: &str, edit: fn(String) -> Edit| {
		let on = on.clone();
		controls::text_input(placeholder, value)
			.on_input(move |text| on(edit(text)))
			.size(metrics.label())
			.padding([3, 6])
			.width(Length::Fixed(metrics.label() * 5.0))
	};
	let target = form.target();
	let is = target.rule.is;
	let mut line = row![
		choose(
			Comparison::ALL,
			&is,
			|is| is.label().to_owned(),
			{
				let on = on.clone();
				move |is| on(Edit::Comparison(is))
			},
			metrics,
		),
		number("Number", &form.value, Edit::Value),
	]
	.spacing(6)
	.align_y(Alignment::Center);
	if let Some(second) = is.second() {
		line = line
			.push(quiet(second, metrics))
			.push(number("Number", &form.other, Edit::Other));
	}
	let units = form.units();
	if units.len() > 1 {
		let on = on.clone();
		line = line.push(choose(
			units,
			&target.unit,
			|unit: &Unit| unit.symbol().to_owned(),
			move |unit| on(Edit::Unit(unit)),
			metrics,
		));
	} else {
		line = line.push(quiet(target.unit.symbol().to_owned(), metrics));
	}
	line.wrap().vertical_spacing(4).into()
}

/// Over how long each number is taken, and which one when there are several.
pub(super) fn window_row<'a>(
	form: &'a TargetForm,
	windows: &[Window],
	on: impl Fn(Edit) -> Message + Clone + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let target = form.target();
	let kind = form.kind();
	let mut line = row![choose(
		windows.iter().copied(),
		&target.window,
		|window| window.label(),
		{
			let on = on.clone();
			move |window| on(Edit::Window(window))
		},
		metrics,
	)]
	.spacing(6)
	.align_y(Alignment::Center);
	if target.window != Window::Day {
		line = line.push(choose(
			Agg::choices(kind).iter().copied(),
			&target.agg,
			move |agg| agg.label(kind).to_owned(),
			move |agg| on(Edit::Agg(agg)),
			metrics,
		));
	}
	line.wrap().vertical_spacing(4).into()
}

/// How often the rule has to hold for the whole to be reached.
pub(super) fn success_row<'a>(
	form: &'a TargetForm,
	on: impl Fn(Edit) -> Message + Clone + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let target = form.target();
	let noun = target.window.noun();
	let count = |value: &str, edit: fn(String) -> Edit| {
		let on = on.clone();
		controls::text_input("", value)
			.on_input(move |text| on(edit(text)))
			.size(metrics.label())
			.padding([3, 6])
			.width(Length::Fixed(metrics.label() * 2.8))
	};
	let picker = choose(
		SuccessKind::ALL,
		&target.success.kind,
		|kind| kind.label().to_owned(),
		{
			let on = on.clone();
			move |kind| on(Edit::Success(kind))
		},
		metrics,
	);
	let line = match target.success.kind {
		SuccessKind::Now => row![picker],
		SuccessKind::Often => row![
			picker,
			count(&form.met, Edit::Met),
			quiet("of the last", metrics),
			count(&form.of, Edit::Of),
			quiet(format!("{noun}s"), metrics),
		],
		SuccessKind::InARow => row![
			picker,
			count(&form.met, Edit::Met),
			quiet(format!("{noun}s"), metrics),
		],
	};
	line.spacing(6)
		.align_y(Alignment::Center)
		.wrap()
		.vertical_spacing(4)
		.into()
}

/// What is still missing, if anything is.
pub(super) fn missing<'a>(form: &TargetForm, metrics: &Metrics) -> Element<'a, Message> {
	match form.finish() {
		Ok(_) => Space::new().into(),
		Err(missing) => quiet(missing, metrics).into(),
	}
}

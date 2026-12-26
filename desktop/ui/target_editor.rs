//! Choosing a metric and the rule it is held against. Objectives, habits and
//! dashboards all edit theirs here.

use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Element, Fill, Length, Theme};
use zenosyne_core::metrics::{
	Agg, Better, Comparison, Edit, Group, Kind, MilestoneForm, RuleEdit, RuleForm, SuccessKind,
	TargetForm, Unit, Window,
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
	let caption = name.unwrap_or_else(|| "Choose a measurement…".into());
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
		text("A measurement of your own").size(size + 1.0),
		quiet(
			"You write it down yourself, under Measurements or on a dashboard, and can hold it against a rule like any other.",
			metrics
		),
		field("Name, such as Pages read", &new.name, Action::NewName).id(crate::metrics::NEW_NAME_ID),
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
	let mut line = row![comparison(form, on.clone(), metrics)]
		.spacing(6)
		.align_y(Alignment::Center);
	let edit = |edit: fn(String) -> Edit| {
		let on = on.clone();
		move |text| on(edit(text))
	};
	line = line.push(number(&form.value, edit(Edit::Value), metrics));
	if let Some(second) = form.target().rule.is.second() {
		line =
			line.push(quiet(second, metrics))
				.push(number(&form.other, edit(Edit::Other), metrics));
	}
	line.push(unit(form, on, metrics))
		.wrap()
		.vertical_spacing(4)
		.into()
}

fn number<'a>(
	value: &str,
	on_input: impl Fn(String) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	controls::text_input("Number", value)
		.on_input(on_input)
		.size(metrics.label())
		.padding([3, 6])
		.width(Length::Fixed(metrics.label() * 5.0))
		.into()
}

/// "under", "at least".
fn comparison<'a>(
	form: &TargetForm,
	on: impl Fn(Edit) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	choose(
		Comparison::ALL,
		&form.target().rule.is,
		|is| is.label().to_owned(),
		move |is| on(Edit::Comparison(is)),
		metrics,
	)
}

/// The unit the numbers are in, to choose if there are others.
fn unit<'a>(
	form: &TargetForm,
	on: impl Fn(Edit) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let units = form.units();
	let unit = &form.target().unit;
	if units.len() < 2 {
		return quiet(unit.symbol().to_owned(), metrics).into();
	}
	choose(
		units,
		unit,
		|unit: &Unit| unit.symbol().to_owned(),
		move |unit| on(Edit::Unit(unit)),
		metrics,
	)
}

/// A milestone's number, or both of them.
fn milestone_numbers<'a>(
	form: &RuleForm,
	milestone: &MilestoneForm,
	on: impl Fn(RuleEdit) -> Message + Clone + 'a,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let edit = |edit: fn(String, String) -> RuleEdit| {
		let (on, id) = (on.clone(), milestone.id.clone());
		move |text| on(edit(id.clone(), text))
	};
	let mut numbers = vec![number(&milestone.value, edit(RuleEdit::Value), metrics)];
	if let Some(second) = form.shared().target().rule.is.second() {
		numbers.push(quiet(second, metrics).into());
		numbers.push(number(&milestone.other, edit(RuleEdit::Other), metrics));
	}
	numbers
}

/// A measurement's rule: "under", 200, "lb". With more than one milestone the
/// numbers are in [`milestones`] instead.
pub(super) fn is_row<'a>(
	form: &RuleForm,
	on: impl Fn(RuleEdit) -> Message + Clone + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let shared = {
		let on = on.clone();
		move |edit| on(RuleEdit::Shared(edit))
	};
	let mut line = row![comparison(form.shared(), shared.clone(), metrics)]
		.spacing(6)
		.align_y(Alignment::Center);
	if let [only] = form.milestones.as_slice() {
		for part in milestone_numbers(form, only, on, metrics) {
			line = line.push(part);
		}
	}
	line.push(unit(form.shared(), shared, metrics))
		.wrap()
		.vertical_spacing(4)
		.into()
}

/// The milestones of a rule, when there are several, each with what `stands`
/// says of it, and a way to add another.
pub(super) fn milestones<'a>(
	form: &RuleForm,
	stands: impl Fn(&str) -> Option<String>,
	on: impl Fn(RuleEdit) -> Message + Clone + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let mut list = column![].spacing(4);
	if form.milestones.len() > 1 {
		for milestone in &form.milestones {
			let mut line = row![].spacing(6).align_y(Alignment::Center);
			for part in milestone_numbers(form, milestone, on.clone(), metrics) {
				line = line.push(part);
			}
			let unit = form.shared().target().unit.symbol().to_owned();
			list = list.push(
				line.push(quiet(unit, metrics))
					.push(
						text(stands(&milestone.id).unwrap_or_default())
							.size(size - 1.0)
							.width(Fill),
					)
					.push(
						button(text("×").size(size))
							.padding([0, 6])
							.on_press(on(RuleEdit::Remove(milestone.id.clone())))
							.style(controls::ghost),
					),
			);
		}
	}
	list.push(
		button(text("+ Add milestone").size(size))
			.padding([4, 6])
			.on_press(on(RuleEdit::Add))
			.style(controls::ghost),
	)
	.into()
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
	missing_from(form.finish().err(), metrics)
}

/// The same, from what a form said when it was finished.
pub(super) fn missing_from<'a>(
	missing: Option<&'static str>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	match missing {
		None => Space::new().into(),
		Some(missing) => quiet(missing, metrics).into(),
	}
}

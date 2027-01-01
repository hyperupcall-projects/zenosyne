//! The Me screen: the user's weight, height, birthday and gender.

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Fill};
use zenosyne_core::food::profile::Gender;
use zenosyne_core::me::{DESCRIPTION, Form, age_label};

use super::controls;
use super::layout::Metrics;
use crate::app::{Message, State};
use crate::me::{Action, Edit};
use crate::ui::button;

/// Room for the longest number, and for a whole date.
const NUMBER_WIDTH: f32 = 72.0;
const DATE_WIDTH: f32 = 120.0;

fn edit(edit: Edit) -> Message {
	Message::Me(Action::Edit(edit))
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let store = &state.me;
	let size = metrics.label();
	let mut page = column![controls::place_heading(
		zenosyne_core::quick_menu::Page::Me,
		"Me",
		DESCRIPTION,
		None,
		metrics
	)]
	.spacing(metrics.spacing)
	.width(Fill);
	if let Some(form) = &store.form {
		page = page.push(
			container(fields(state, form, metrics))
				.padding(metrics.padding.max(8.0))
				.width(Fill)
				.style(controls::card_surface),
		);
	}
	if let Some(problem) = &store.problem {
		page = page.push(text(problem.as_str()).size(size).style(text::danger));
	}
	if let Some(form) = &store.form {
		let mut foot = row![
			controls::action_button(text("Save").size(size)).on_press_maybe(
				(!store.saving && form.is_changed()).then_some(Message::Me(Action::Save))
			)
		]
		.spacing(metrics.spacing)
		.align_y(Alignment::Center);
		if store.saved {
			foot = foot.push(text("Saved").size(size).style(text::secondary));
		}
		page = page.push(foot);
	} else if store.problem.is_none() {
		page = page.push(text("Loading…").size(size).style(text::secondary));
	}
	let inset = metrics.padding;
	container(controls::card_pane(
		page,
		controls::page_room(metrics).top(inset),
		None,
	))
	.padding(controls::edge_padding(inset))
	.width(Fill)
	.height(Fill)
	.into()
}

fn fields<'a>(state: &State, form: &'a Form, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let (fields, units) = (&form.fields, form.units);
	let input = |hint: &str, value: &str, width: f32, change: fn(String) -> Edit| {
		controls::text_input(hint, value)
			.on_input(move |text| edit(change(text)))
			.on_submit(Message::Me(Action::Save))
			.size(size)
			.width(width)
	};
	let unit = |unit: &'static str| text(unit).size(size).style(text::secondary);
	let field = |label: &'a str, control: Element<'a, Message>| {
		column![controls::field_label(label, size), control].spacing(4)
	};
	let line = |children: Vec<Element<'a, Message>>| -> Element<'a, Message> {
		row(children).spacing(6).align_y(Alignment::Center).into()
	};

	let weight = line(vec![
		input("", &fields.weight, NUMBER_WIDTH, Edit::Weight).into(),
		unit(units.weight_unit()).into(),
	]);
	let mut height = vec![
		input("", &fields.height, NUMBER_WIDTH, Edit::Height).into(),
		unit(if units.in_miles() { "ft" } else { "cm" }).into(),
	];
	if units.in_miles() {
		height.push(input("", &fields.inches, NUMBER_WIDTH, Edit::Inches).into());
		height.push(unit("in").into());
	}
	let mut birthday =
		vec![input("YYYY-MM-DD", &fields.birthday, DATE_WIDTH, Edit::Birthday).into()];
	if let Some(age) = age_label(&fields.birthday, crate::routines::today(state)) {
		birthday.push(text(age).size(size).style(text::secondary).into());
	}
	let genders = Gender::ALL.map(|gender| {
		button(text(gender.label()).size(size))
			.padding([4, 10])
			.style(controls::nav(fields.gender == Some(gender)))
			.on_press(edit(Edit::Gender(gender)))
			.into()
	});

	column![
		field("Weight", weight),
		field("Height", line(height)),
		field("Birthday", line(birthday)),
		field("Gender", row(genders).spacing(4).wrap().into()),
	]
	.spacing(metrics.spacing.max(10.0))
	.width(Fill)
	.into()
}

//! More → Measurements: the list of them, each with where it comes from, its
//! last value and what goes by it. The phone's is in
//! `dioxus/src/measurements.rs`.

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Fill, Font, Length};
use zenosyne_core::metrics::Measurement;
use zenosyne_core::metrics::followed::{DESCRIPTION, NONE_YET, REMOVES_READINGS};

use super::controls;
use super::layout::Metrics;
use super::{chart, target_editor};
use crate::app::{Message, State};
use crate::measurements::{Action, NEW_KEY, open};
use crate::metrics::Choose;
use crate::ui::button;

/// How many of the last values are listed.
const LAST: usize = 7;
const CHART_HEIGHT: f32 = 170.0;
const BOLD: Font = Font {
	weight: iced::font::Weight::Bold,
	..Font::DEFAULT
};

fn msg(action: Action) -> Message {
	Message::Measurements(action)
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let all = &state.metrics.current.measurements;
	let making = state.metrics.picking(NEW_KEY).is_some();
	let made = Choose::new(|metric| msg(Action::Made(Box::new(metric))));
	let new = button(text(if making { "Cancel" } else { "New measurement" }).size(size))
		.style(if making {
			controls::secondary
		} else {
			controls::primary
		})
		.on_press(Message::Metrics(crate::metrics::Action::Make(
			NEW_KEY.into(),
			made,
		)));
	let mut page = column![
		row![
			container(controls::place_heading(
				zenosyne_core::quick_menu::Page::Measurements,
				"Measurements",
				DESCRIPTION,
				None,
				metrics
			))
			.width(Fill),
			new,
		]
		.spacing(metrics.spacing)
		.align_y(Alignment::Center),
	]
	.push(target_editor::metric_list(state, NEW_KEY, metrics))
	.spacing(metrics.spacing)
	.width(Fill);
	if all.is_empty() {
		page = page.push(text(NONE_YET).size(size).style(text::secondary));
	}
	let shown = open(state).map(|one| &one.metric.key);
	for (caption, used) in [("In use", true), ("Not used now", false)] {
		let some: Vec<_> = all.iter().filter(|one| one.in_use() == used).collect();
		if some.is_empty() {
			continue;
		}
		page = page.push(controls::section_heading(
			caption,
			Some(some.len()),
			size + 2.0,
		));
		for one in some {
			page = page.push(card(state, one, shown == Some(&one.metric.key), metrics));
		}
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

fn quiet<'a>(caption: impl text::IntoFragment<'a>, metrics: &Metrics) -> text::Text<'a> {
	text(caption)
		.size(metrics.label() - 1.0)
		.style(text::secondary)
		.wrapping(text::Wrapping::WordOrGlyph)
}

fn card<'a>(
	state: &'a State,
	one: &'a Measurement,
	open: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::clock::now().date_naive();
	let mut words = column![
		text(&one.metric.name)
			.size(size + 1.0)
			.font(BOLD)
			.wrapping(text::Wrapping::WordOrGlyph),
		quiet(one.source(), metrics),
	]
	.spacing(1)
	.width(Fill);
	for used in &one.used_by {
		words = words.push(quiet(used.label(), metrics));
	}
	let value = column![
		text(one.value().unwrap_or_else(|| "–".into()))
			.size(size + 1.0)
			.font(BOLD)
	]
	.push(one.when(today).map(|when| quiet(when, metrics)))
	.spacing(1)
	.align_x(Alignment::End);
	let mut card = column![
		button(
			row![words, value]
				.spacing(12)
				.align_y(Alignment::Center)
				.width(Fill)
		)
		.padding([8, 12])
		.width(Fill)
		.style(controls::bare)
		.on_press(msg(Action::Toggle(one.metric.key.clone())))
	]
	.width(Fill);
	if open {
		card = card.push(
			container(details(state, one, metrics))
				.padding(iced::Padding::from([0, 12]).bottom(10))
				.width(Fill),
		);
	}
	container(card)
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

fn details<'a>(state: &'a State, one: &'a Measurement, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let store = &state.measurements;
	let today = crate::clock::now().date_naive();
	let mut content = column![].spacing(8).width(Fill);
	if let Some(shown) = one.chart(today) {
		content = content.push(
			container(chart::chart(
				std::borrow::Cow::Owned(shown),
				store.hover.as_deref(),
				|spot| msg(Action::Hover(spot)),
			))
			.height(CHART_HEIGHT)
			.width(Fill),
		);
	}
	if one.metric.manual {
		content = content.push(
			row![
				controls::text_input("Value today", &store.value)
					.on_input(|value| msg(Action::Value(value)))
					.on_submit(msg(Action::WriteDown))
					.size(size)
					.width(Length::Fixed(size * 9.0)),
				quiet(one.metric.shown.symbol(), metrics),
				button(text("Write it down").size(size))
					.style(controls::secondary)
					.on_press(msg(Action::WriteDown)),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		);
	}
	if let Some(error) = &store.error {
		content = content.push(text(error).size(size).style(text::danger));
	}
	let last = one.last(LAST, today);
	if last.is_empty() {
		content = content.push(quiet("Nothing recorded in the last 90 days.", metrics));
	}
	content = content.push(
		column(last.into_iter().map(|(when, value)| {
			row![
				quiet(when, metrics).width(Length::Fixed(size * 7.0)),
				text(value).size(size - 1.0),
			]
			.spacing(6)
			.into()
		}))
		.spacing(2),
	);
	if !one.can_be_removed() {
		return content.into();
	}
	if !store.confirm_remove {
		return content
			.push(
				button(text("Remove from the list").size(size))
					.style(controls::ghost)
					.on_press(msg(Action::Remove)),
			)
			.into();
	}
	content
		.push(quiet(
			format!("Remove {}? {REMOVES_READINGS}", one.metric.name),
			metrics,
		))
		.push(
			row![
				button(text("Remove").size(size))
					.style(controls::danger)
					.on_press(msg(Action::ConfirmRemove)),
				button(text("Keep").size(size))
					.style(controls::secondary)
					.on_press(msg(Action::KeepIt)),
			]
			.spacing(6),
		)
		.into()
}

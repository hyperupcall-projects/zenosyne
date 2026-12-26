//! Making a widget, or changing one. What it will look like stays on top
//! while its settings scroll underneath.

use crate::back::Back;
use dioxus::prelude::*;
use zenosyne_core::dashboards::chart::Ink;
use zenosyne_core::dashboards::{Act, COLUMNS, Height, Range, WidgetEdit, WidgetForm, WidgetKind};
use zenosyne_core::metrics::{Bucket, Metric, Window};

use super::chart::swatch;
use super::{Board, Icon, PADDING, USUAL_WIDTH, icon, kinds, shown, with};
use crate::habits::toggle;
use crate::metrics::{MetricField, choose, rule_fields, window_fields};

#[component]
pub(super) fn Editor() -> Element {
	let board = use_context::<Board>();
	let page = board.page.read();
	let mut spot = use_signal(|| None::<usize>);
	let opened = use_hook(|| page.form().cloned());
	let on_spot = use_callback(move |to| spot.set(to));
	let mut edit = move |edit| {
		if spot.peek().is_some() {
			spot.set(None);
		}
		board.send(Act::Widget(edit));
	};
	let Some(form) = page.form() else {
		return rsx! {};
	};
	let unsaved = opened.as_ref() != Some(form);
	let new = form.id.is_none();
	let ready = form.finish();
	let kind = form.kind();
	let parts = form.parts();
	let height = parts.height.pixels();
	rsx! {
		Back { undo: move |()| board.send(Act::Close), unsaved }
		header { class: "dash-head",
			h2 { if new { "Add a widget" } else { "Change widget" } }
			button {
				class: "btn small",
				r#type: "button",
				onclick: move |_| board.send(Act::Close),
				"Cancel"
			}
			button {
				class: "btn primary small",
				r#type: "button",
				disabled: ready.is_err(),
				onclick: move |_| board.send(Act::SaveWidget),
				if new { "Add" } else { "Save" }
			}
		}
		div { class: "dash-sample",
			div { class: "dash-card", style: "height:min({height}px, 32vh)",
				div { class: "dash-shown",
					match &page.preview {
						Some(view) => shown(
							None,
							view,
							USUAL_WIDTH - PADDING,
							height - PADDING,
							spot(),
							on_spot,
						),
						None => rsx! {
							div { class: "dash-nothing",
								p { {ready.as_ref().err().copied().unwrap_or("It will be shown here")} }
							}
						},
					}
				}
			}
		}
		div { class: "dash-body dash-settings",
			{section("Show as", rsx! {
				{kinds(Some(kind), move |kind| board.send(Act::Widget(WidgetEdit::Kind(kind))))}
				p { class: "hint", "{kind.hint()}" }
			})}
			if kind == WidgetKind::Note {
				{section("Text", rsx! {
					textarea {
						class: "client-input",
						rows: "5",
						aria_label: "Text",
						placeholder: "Anything to keep beside the numbers. Markdown works.",
						// Only at first: written again for every letter, it
						// would undo those typed in the meantime.
						initial_value: "{parts.text}",
						oninput: move |event| edit(WidgetEdit::Text(event.value())),
					}
				})}
			} else {
				{section(kind.numbers_label(), numbers(board, form))}
			}
			{section("Title", rsx! {
				input {
					class: "client-input",
					r#type: "text",
					aria_label: "Title",
					placeholder: "{form.usual_title()}",
					initial_value: "{parts.title}",
					oninput: move |event| edit(WidgetEdit::Title(event.value())),
				}
			})}
			if form.metric().is_some() && kind != WidgetKind::Note {
				{section("Details", details(board, form))}
				{target(board, form)}
			}
			{section("Size", sizes(board, form))}
			if !new && let Err(missing) = ready {
				p { class: "hint", role: "status", "{missing}" }
			}
		}
	}
}

fn section(label: &str, content: Element) -> Element {
	rsx! {
		section { key: "{label}", class: "dash-section",
			h3 { "{label}" }
			{content}
		}
	}
}

/// A setting's name on the left and its choices on the right.
fn setting(label: &str, content: Element) -> Element {
	rsx! {
		div { key: "{label}", class: "dash-setting",
			span { "{label}" }
			{content}
		}
	}
}

/// The numbers it shows. The ones after the first share its axis, so only
/// those that measure the same are offered.
fn numbers(board: Board, form: &WidgetForm) -> Element {
	let names = form.names();
	let count = names.len();
	let pick = move |place: usize| {
		move |metric| board.send(Act::Widget(WidgetEdit::Metric(place, Box::new(metric))))
	};
	let fits = {
		let first = form.metric().map(|first| first.unit.clone());
		let taken = form.parts().metrics.clone();
		move |metric: &Metric| {
			!taken.contains(&metric.key)
				&& first
					.as_ref()
					.is_none_or(|first| first.converts_to(&metric.unit))
		}
	};
	rsx! {
		for (place, name) in names.into_iter().enumerate() {
			div { key: "{place}", class: "dash-number",
				if count > 1 {
					{swatch(Ink::Series(place as u8))}
				}
				MetricField {
					name: Some(name.unwrap_or_else(|| "No longer there".into())),
					among: (place > 0).then(|| Callback::new({
						let fits = fits.clone();
						move |metric: Metric| fits(&metric)
					})),
					on_pick: pick(place),
				}
				if place > 0 {
					button {
						class: "dash-round",
						r#type: "button",
						title: "Take it off",
						aria_label: "Take it off",
						onclick: move |_| board.send(Act::Widget(WidgetEdit::RemoveMetric(place))),
						{icon(Icon::Cross, 20)}
					}
				}
			}
		}
		if count == 0 {
			MetricField { on_pick: pick(0) }
		} else if form.has_room() {
			MetricField {
				name: "Add another beside it…",
				among: Callback::new(move |metric: Metric| fits(&metric)),
				on_pick: pick(count),
			}
		}
	}
}

fn details(board: Board, form: &WidgetForm) -> Element {
	let parts = form.parts();
	let units = form.units();
	let aggs = form.aggs();
	let names = aggs.clone();
	let ranges: Vec<Option<Range>> = std::iter::once(None)
		.chain(Range::CHOICES.map(Some))
		.collect();
	let edit = move |edit| board.send(Act::Widget(edit));
	rsx! {
		if units.len() > 1 {
			{setting("Unit", choose(
				"Unit",
				units,
				&form.unit(),
				|unit| unit.symbol().to_owned(),
				move |unit| edit(WidgetEdit::Unit(unit)),
			))}
		}
		if form.kind() != WidgetKind::Goal {
			{setting("Taken together as", choose(
				"Taken together as",
				aggs.into_iter().map(|(agg, _)| agg).collect(),
				&parts.agg,
				move |agg| {
					let named = names.iter().find(|(one, _)| one == agg);
					named.map(|(_, name)| name.clone()).unwrap_or_default()
				},
				move |agg| edit(WidgetEdit::Agg(agg)),
			))}
		}
		if form.kind().takes_bucket() {
			{setting("One point for each", choose(
				"One point for each",
				Bucket::ALL.to_vec(),
				&parts.bucket,
				|bucket| bucket.label().to_owned(),
				move |bucket| edit(WidgetEdit::Bucket(bucket)),
			))}
		}
		if form.takes_average() {
			{toggle("7-day average", parts.average, move |on| edit(WidgetEdit::Average(on)))}
		}
		{setting("Time", choose(
			"Time",
			with(ranges, parts.range),
			&parts.range,
			|range| range.map_or_else(|| "The dashboard's".to_owned(), Range::label),
			move |range| edit(WidgetEdit::Range(range)),
		))}
	}
}

/// The rule it is held against: a goal always has one, and a chart can show
/// it as a line.
fn target(board: Board, form: &WidgetForm) -> Element {
	let goal = form.kind() == WidgetKind::Goal;
	if !goal && !form.kind().takes_rule() {
		return rsx! {};
	}
	let on = EventHandler::new(move |change| {
		board.send(Act::Widget(WidgetEdit::RuleEdit(change)));
	});
	section(
		if goal { "Goal" } else { "Target" },
		rsx! {
			if !goal {
				{toggle("Hold it against a target", form.rule.is_some(), move |on| board.send(Act::Widget(WidgetEdit::Rule(on))))}
			}
			if let Some(rule) = &form.rule {
				{rule_fields(rule, on)}
				{window_fields(rule, &Window::CHOICES, on)}
				if let Err(missing) = rule.finish() {
					p { class: "hint", "{missing}" }
				}
			}
		},
	)
}

/// One of a few, side by side.
fn segments<T: Copy + PartialEq + 'static>(
	label: &str,
	options: Vec<(T, String)>,
	chosen: T,
	on_pick: impl Fn(T) + Copy + 'static,
) -> Element {
	rsx! {
		div { class: "dash-segments", role: "group", aria_label: "{label}",
			for (option, name) in options {
				button {
					key: "{name}",
					r#type: "button",
					aria_pressed: (option == chosen).to_string(),
					onclick: move |_| on_pick(option),
					"{name}"
				}
			}
		}
	}
}

fn sizes(board: Board, form: &WidgetForm) -> Element {
	let parts = form.parts();
	let widths = (1..=COLUMNS)
		.map(|width| (width, width.to_string()))
		.collect();
	let heights = Height::ALL
		.map(|height| (height, height.label().to_owned()))
		.to_vec();
	rsx! {
		{setting("Columns", segments("Columns", widths, parts.width, move |width| {
			board.send(Act::Widget(WidgetEdit::Width(width)));
		}))}
		{setting("Height", segments("Height", heights, parts.height, move |height| {
			board.send(Act::Widget(WidgetEdit::Height(height)));
		}))}
		p { class: "hint", "A phone has two columns, a wide window four." }
	}
}

//! The clock rail in the time-block sheet.
use crate::back::Back;
use chrono::Duration;
use dioxus::prelude::*;
use zenosyne_core::calendar::{self, Event, time_format::TimeFormat};
use zenosyne_core::timeblocking::{self as tb, planner as plan};

use crate::time_span::{DateChip, Length, NowButton, TimeChip, TimeSpan};

pub type Gap = (u8, i64, i64);

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
struct Drop {
	id: String,
	stream: u8,
	y: f32,
	edge: Option<String>,
}

#[component]
fn Gestures(on_drop: EventHandler<Drop>) -> Element {
	let mut handler = use_signal(|| on_drop);
	use_effect(use_reactive!(|on_drop| handler.set(on_drop)));
	use_future(move || async move {
		let mut eval = document::eval(include_str!("clock_rail_gestures.js"));
		while let Ok(drop) = eval.recv::<Drop>().await {
			handler.peek().call(drop);
		}
	});
	use_drop(|| {
		let _ = document::eval("window.__blockRailGesture?.abort();");
	});
	rsx! {}
}

#[component]
pub fn ClockRail(
	block: Event,
	tasks: Vec<Event>,
	format: TimeFormat,
	busy: bool,
	selected: Option<String>,
	gap: Option<Gap>,
	picker: Element,
	item_actions: Element,
	on_item: EventHandler<String>,
	on_gap: EventHandler<Gap>,
	on_edit: EventHandler<plan::Edit>,
	on_close: EventHandler<()>,
) -> Element {
	let mut menu = use_signal(|| None::<u8>);
	let tasks: Vec<_> = tasks.iter().collect();
	let lanes = plan::lanes(&block, &tasks);
	let duration = (block.end - block.start).num_minutes().max(1);
	let now = (zenosyne_core::clock::now() - block.start).num_minutes();
	let rail = plan::Rail::new(duration, &lanes, now);
	let height = rail.y(rail.extent) + 17.0;
	// Wide enough for the format's longest label, such as "10:30PM".
	let gutter = if format == TimeFormat::TwelveHour {
		54
	} else {
		44
	};
	let editing = lanes.iter().find_map(|lane| {
		lane.items
			.iter()
			.position(|entry| selected.as_deref() == Some(entry.task.id.as_str()))
			.map(|index| (lane, index))
	});
	let split = editing
		.map(|(lane, index)| rail.y(lane.items[index].end) + 8.0)
		.or_else(|| gap.map(|(_, start, end)| (rail.y(start) + 28.0).min(rail.y(end)) + 8.0));
	let track = |top, end| {
		segment(
			&block, &lanes, &rail, duration, now, format, busy, top, end, on_item, on_gap,
		)
	};
	let first = track(0.0, split.unwrap_or(height));
	let second = split.map(|split| track(split, height));
	let gesture_rail = rail.clone();
	let active_menu = menu();
	let menu_lane = active_menu.and_then(|id| {
		lanes
			.iter()
			.find(|lane| lane.id == id)
			.map(|lane| (id, lane.name.clone()))
	});
	rsx! {
		Gestures {
			on_drop: move |drop: Drop| {
				if busy || !drop.y.is_finite() || drop.y.abs() > 1_000_000.0 { return; }
				let offset = gesture_rail.minute_at(drop.y);
				let edit = match drop.edge.as_deref() {
					Some(edge) => plan::Edit::Resize { id: drop.id, start_edge: edge == "start", offset },
					None => plan::Edit::Move { id: drop.id, stream: drop.stream, offset },
				};
				on_edit.call(edit);
			}
		}
		div { class: "block-clock-rail", "data-plan-rail": "",
			div { class: "block-rail-scroller",
				div { class: "block-rail-columns", style: "--streams: {lanes.len()};--rail-gutter: {gutter}px;",
					div { class: "block-rail-head",
						span { aria_hidden: "true" }
						for lane in &lanes {
							div { key: "{lane.id}", class: "block-rail-lane-head",
								div { class: "block-rail-stream",
									StreamTitle { id: lane.id, name: lane.name.clone(), busy, on_edit }
									button {
										class: "btn small block-rail-more",
										aria_label: "Stream {lane.id + 1} actions",
										aria_expanded: (active_menu == Some(lane.id)).to_string(),
										disabled: busy,
										onclick: {
											let id = lane.id;
											move |_| {
												menu.set(if menu() == Some(id) { None } else { Some(id) });
											}
										},
										"⋯"
									}
								}
							}
						}
					}
					{first}
					if let Some((lane, index)) = editing {
						ItemEditor {
							key: "{lane.items[index].task.id}",
							initial: plan::draft(&block, &lane.items[index]),
							block_start: block.start,
							format,
							busy,
							earlier: plan::can_step(lane, index, true),
							later: plan::can_step(lane, index, false),
							actions: item_actions,
							on_edit,
							on_close,
						}
					} else if gap.is_some() {
						div { class: "block-rail-inline", {picker} }
					}
					{second}
				}
			}
			if let Some((id, title)) = menu_lane {
				div {
					class: "modal-backdrop block-menu-backdrop",
					onclick: move |event| { event.stop_propagation(); menu.set(None); },
					onpointerdown: move |event| event.stop_propagation(),
					onkeydown: move |event| {
						event.stop_propagation();
						if event.key() == Key::Escape {
							event.prevent_default();
							menu.set(None);
						}
					},
					Back { undo: move |()| menu.set(None) }
					div {
						class: "modal block-menu-dialog",
						role: "dialog", aria_modal: "true", aria_label: "{title} actions",
						onclick: move |event| event.stop_propagation(),
						div { class: "modal-head",
							h2 { class: "modal-title", "{title}" }
							button {
								class: "modal-close", aria_label: "Close",
								onclick: move |_| menu.set(None), "×"
							}
						}
						div { class: "block-menu-body",
							if lanes.len() < plan::MAX_STREAMS as usize {
								button { class: "btn small", onclick: move |_| {
									menu.set(None);
									on_edit.call(plan::Edit::AddStream);
								}, "Add work stream" }
							}
							if lanes.len() > 1 {
								button { class: "btn small danger", onclick: move |_| {
									menu.set(None);
									on_edit.call(plan::Edit::RemoveStream(id));
								}, "Remove this stream" }
							}
						}
					}
				}
			}
		}
	}
}

/// A stream's name becomes a field after a tap, like the sheet's own title.
#[component]
fn StreamTitle(id: u8, name: String, busy: bool, on_edit: EventHandler<plan::Edit>) -> Element {
	let mut draft = use_signal(|| None::<String>);
	rsx! {
		crate::editor::EditableTitle {
			value: draft().unwrap_or_else(|| name.clone()),
			busy,
			readonly: false,
			on_input: move |value| draft.set(Some(value)),
			on_commit: move |_| {
				let typed = draft.take().unwrap_or_else(|| name.clone());
				if typed.trim() != name.trim() {
					on_edit.call(plan::Edit::NameStream(id, typed));
				}
			},
		}
	}
}

#[allow(clippy::too_many_arguments)]
fn segment(
	block: &Event,
	lanes: &[plan::Lane<'_>],
	rail: &plan::Rail,
	duration: i64,
	now: i64,
	format: TimeFormat,
	busy: bool,
	top: f32,
	end: f32,
	on_item: EventHandler<String>,
	on_gap: EventHandler<Gap>,
) -> Element {
	let height = (end - top).max(1.0);
	let y = |time| 8.0 + rail.y(time) - top;
	let ticks = rail.ticks(duration);
	let visible = |minute| (4.0..height - 1.0).contains(&y(minute));
	let position = |start, end| {
		let (start, end) = (y(start).max(0.0), y(end).min(height));
		(end - start > 3.0).then(|| format!("top:{start:.2}px;height:{:.2}px", end - start - 2.0))
	};
	rsx! {
		div { class: "block-rail-segment", style: "height:{height:.2}px", "data-rail-origin": "{top - 8.0}",
			div { class: "block-rail-axis",
				for &tick in &ticks {
					if visible(tick) {
						span { class: if tick == duration { "block-rail-tick end" } else { "block-rail-tick" },
							style: "top:{y(tick):.2}px",
							"{calendar::time_format::clock((block.start + Duration::minutes(tick)).time(), format)}"
						}
					}
				}
			}
			for lane in lanes {
				div { key: "{lane.id}", class: "block-rail-track", "data-plan-stream": "{lane.id}",
					for &tick in &ticks {
						if visible(tick) {
							i { class: if tick == duration { "block-rail-line end" } else { "block-rail-line" },
								style: "top:{y(tick):.2}px" }
						}
					}
					for (start, end) in plan::insertion_slots(lane, duration, now) {
						if let Some(style) = position(start, end) {
							button { class: "block-rail-gap", style,
								disabled: busy,
								aria_label: if start >= duration { "Add after the block" } else { "Add to the free time" },
								onclick: {
									let slot = (lane.id, start, end);
									move |_| on_gap.call(slot)
								},
								if y(start) >= 0.0 {
									if start >= duration { "+ Add after block" } else { "+ {calendar::span::label(end - start)} free" }
								}
							}
						}
					}
					for entry in &lane.items {
						if let Some(style) = position(entry.start, entry.end) {
							button { key: "{entry.task.id}", class: "grid-event block-rail-task",
								"data-plan-task": "{entry.task.id}",
								"data-plan-start-y": "{rail.y(entry.start)}",
								"data-plan-end-y": "{rail.y(entry.end)}",
								"data-plan-blocked": (busy || entry.task.details.sending).to_string(),
								"data-sending": entry.task.details.sending,
								"data-unsynced": entry.task.details.unsynced,
								aria_label: crate::spoken_name(
									entry.task,
									&format!("Edit {} timing", entry.task.title),
								),
								style, disabled: busy || entry.task.details.sending,
								onclick: {
									let id = entry.task.id.clone();
									move |_| on_item.call(id.clone())
								},
								span { class: "block-rail-status", "{crate::status_icon(tb::task_status(entry.task))}" }
								span { class: "block-rail-task-title", "{entry.task.title}" }
								span { class: "block-rail-estimate", "{entry.end - entry.start}m" }
							}
						}
					}
				}
			}
			if (0..duration).contains(&now) && visible(now) {
				i { class: "block-rail-now", style: "top:{y(now):.2}px" }
			}
		}
	}
}

#[component]
fn ItemEditor(
	initial: calendar::EditDraft,
	block_start: chrono::DateTime<chrono::Local>,
	format: TimeFormat,
	busy: bool,
	earlier: bool,
	later: bool,
	actions: Element,
	on_edit: EventHandler<plan::Edit>,
	on_close: EventHandler<()>,
) -> Element {
	let mut draft = use_signal(|| initial.clone());
	let mut change = move |field| plan::change_field(&mut draft.write(), field, block_start);
	let value = draft();
	let first = value.id.clone();
	let last = value.id.clone();
	rsx! {
		section { class: "block-rail-inline", aria_label: "Edit planned item",
			Back {
				undo: move |()| {
					if !busy {
						on_close.call(());
					}
				},
				unsaved: value != initial,
			}
			h3 { class: "section-title", "{value.title}" }
			div { class: "block-rail-item-fields",
				TimeSpan {
					start_label: "Start",
					start: rsx! {
						DateChip { value: value.date_text.clone(), label: "Start date", disabled: busy,
							on_change: move |text| change(plan::Field::StartDate(text)) }
						TimeChip { value: value.start_text.clone(), label: "Start time", format, disabled: busy,
							on_change: move |text| change(plan::Field::StartTime(text)) }
						NowButton { disabled: busy, on_change: move |text| change(plan::Field::StartTime(text)) }
					},
					length: rsx! { Length { minutes: (value.end - value.start).num_minutes(), disabled: busy,
						on_change: move |minutes| change(plan::Field::Length(minutes)) } },
					end_label: "End",
					end: rsx! {
						DateChip { value: value.end_date_text.clone(), label: "End date", disabled: busy,
							on_change: move |text| change(plan::Field::EndDate(text)) }
						TimeChip { value: value.end_text.clone(), label: "End time", format, disabled: busy,
							on_change: move |text| change(plan::Field::EndTime(text)) }
					},
				}
				div { class: "block-rail-order",
					button { class: "btn small", disabled: busy || !earlier, aria_label: "Move earlier",
						onclick: move |_| on_edit.call(plan::Edit::Step { id: first.clone(), earlier: true }),
						span { aria_hidden: "true", "↑ " } "Move earlier"
					}
					button { class: "btn small", disabled: busy || !later, aria_label: "Move later",
						onclick: move |_| on_edit.call(plan::Edit::Step { id: last.clone(), earlier: false }),
						span { aria_hidden: "true", "↓ " } "Move later"
					}
				}
			}
			div { class: "editor-row",
				button { class: "btn small", onclick: move |_| on_close.call(()), disabled: busy, "Cancel" }
				button { class: "btn small primary", disabled: busy || value.end <= value.start,
					onclick: move |_| {
						let draft = draft();
						on_edit.call(plan::Edit::Timing { id: draft.id, start: draft.start, minutes: (draft.end - draft.start).num_minutes() });
					},
					"Save"
				}
			}
			{actions}
		}
	}
}

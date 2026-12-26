//! "View in calendar": the add sheet's items over the day or week they land
//! in, before anything is saved, as on the desktop. What it shows is worked out
//! in `zenosyne_core::calendar::preview`; this draws it over the form, which
//! stays as it was underneath.

use super::*;
use zenosyne_core::Color;
use zenosyne_core::calendar::layout::{self, Packed};
use zenosyne_core::calendar::preview::{self as calendar_preview, Proposal, Span, When};
use zenosyne_core::calendar::{DraftKind, Snapshot};

use crate::style::EventPalette;
use crate::{HOUR_HEIGHT, scaled_px};

/// Where a box is until the day's boxes are laid out.
const UNPLACED: Packed = Packed {
	column: 0,
	columns: 1,
	column_span: 1,
};
/// How many of a day's existing all-day items are named before a count.
const ALL_DAY_NAMED: usize = 2;
/// The row at the top of a day with nothing timed to bring into view.
const FIRST_ROW: i32 = 7;

/// The task being filled in, on its due date.
pub(super) fn task(
	title: &str,
	draft: &TaskDraft,
	settings: &CalendarSettings,
	color: Color,
) -> Result<Proposal, String> {
	let when = if draft.due.trim().is_empty() {
		None
	} else {
		let day = calendar::deadline::parse_date(&draft.due)?;
		let timed = !draft.due_time.trim().is_empty();
		let (start, end) = if timed {
			let start = zenosyne_core::ai_input::voice::due_start(&draft.due, &draft.due_time)
				.map_err(|error| error.to_string())?;
			let minutes = settings.task_minutes(draft.metadata.minutes);
			(start, start + chrono::Duration::minutes(i64::from(minutes)))
		} else {
			let after = day.succ_opt().ok_or("Invalid due date")?;
			let midnight = |day| calendar::at_clock(day, 0, 0);
			(midnight(day), midnight(after))
		};
		Some(When {
			start,
			end,
			all_day: !timed,
			repeat: draft.repeat.clone(),
		})
	};
	Ok(Proposal {
		kind: DraftKind::Task,
		title: title.trim().to_owned(),
		when,
		color,
	})
}

/// The event, time block or habit being filled in, or one found in media,
/// which may lack a date so far.
pub(super) fn item(
	kind: Kind,
	new: &NewEvent,
	repeat: Option<Rule>,
	color: Color,
) -> Result<Proposal, String> {
	let when = if new.date.trim().is_empty() {
		None
	} else {
		let (start, end) = new.span()?;
		Some(When {
			start,
			end,
			all_day: new.all_day,
			repeat,
		})
	};
	Ok(Proposal {
		kind: match kind {
			Kind::Task => DraftKind::Task,
			Kind::Event => DraftKind::Event,
			Kind::Block => DraftKind::TimeBlock,
			Kind::Habit => DraftKind::Habit,
		},
		title: new.title.trim().to_owned(),
		when,
		color,
	})
}

/// One box on a day's grid.
#[derive(Clone, Debug, PartialEq)]
struct Block {
	title: String,
	when: String,
	start_min: i32,
	end_min: i32,
	color: Color,
	/// Which of the new items it is. None for what is there already.
	proposal: Option<usize>,
	slot: Packed,
}

/// What is drawn for one day.
struct DayColumn {
	day: NaiveDate,
	blocks: Vec<Block>,
	/// The new all-day items.
	all_day: Vec<usize>,
	/// The titles of the all-day items that are there already.
	existing: Vec<String>,
	now_min: Option<i32>,
}

impl DayColumn {
	fn new(
		day: NaiveDate,
		snapshot: &Snapshot,
		preview: &Preview,
		settings: &CalendarSettings,
		search: &Search,
		format: TimeFormat,
	) -> Self {
		let offset = settings.day_end_minutes();
		let mut snapshot = if search.is_modified() {
			day::filter_snapshot(snapshot, search, settings)
		} else {
			snapshot.clone()
		};
		snapshot.day = day;
		let model = day::build_model(&snapshot, settings);
		// The new ones first, and so to the left where an hour is crowded.
		let mut blocks = Vec::new();
		let mut all_day = Vec::new();
		for (index, proposal) in preview.proposals.iter().enumerate() {
			let found = proposal.occurrences_on(day, offset);
			if proposal.when.as_ref().is_some_and(|when| when.all_day) {
				all_day.extend((!found.is_empty()).then_some(index));
				continue;
			}
			for (start, end) in found {
				let minutes = |at| day::minutes_into_day(at, day, offset);
				let Some((start_min, end_min)) = layout::clamp_day(minutes(start), minutes(end))
				else {
					continue;
				};
				blocks.push(Block {
					title: proposal.shown_title(),
					when: calendar::time_format::range(start, end, format),
					start_min,
					end_min,
					color: proposal.color,
					proposal: Some(index),
					slot: UNPLACED,
				});
			}
		}
		blocks.extend(model.timed.iter().map(|timed| Block {
			title: day::display_title(&timed.event, search),
			when: if search.hides_details(&timed.event) {
				String::new()
			} else {
				crate::event_when(&timed.event, format)
			},
			start_min: timed.start_min,
			end_min: timed.end_min,
			color: day::display_color(&timed.event, settings, &model.calendars, search),
			proposal: None,
			slot: UNPLACED,
		}));
		let spans: Vec<_> = blocks
			.iter()
			.map(|block| layout::Span {
				start_min: block.start_min,
				end_min: block.end_min,
			})
			.collect();
		let order: Vec<_> = blocks
			.iter()
			.map(|block| usize::from(block.proposal.is_none()))
			.collect();
		for (block, slot) in blocks
			.iter_mut()
			.zip(layout::pack_prioritized(&spans, &order))
		{
			block.slot = slot;
		}
		Self {
			day,
			blocks,
			all_day,
			existing: model
				.all_day
				.iter()
				.filter(|event| !event.is_task())
				.map(|event| day::display_title(event, search))
				.collect(),
			now_min: model.now_min,
		}
	}

	/// How many new things are on it.
	fn new_count(&self) -> usize {
		self.all_day.len() + self.blocks.iter().filter(|b| b.proposal.is_some()).count()
	}
}

/// A number in an item's own color, the same in the list and on the calendar.
fn badge(index: usize) -> Element {
	rsx! {
		span { class: "preview-badge", "{index + 1}" }
	}
}

#[component]
pub(super) fn CalendarPreview(
	/// There is one while this is on screen.
	mut preview: Signal<Option<Preview>>,
	settings: CalendarSettings,
	calendars: Vec<Calendar>,
	/// What is on `day`, until the days in view have been read.
	events: Vec<Event>,
	day: NaiveDate,
	search: Search,
	appearance: AppearanceSettings,
	/// What the button that saves says: it adds the one item, or all of them.
	add_label: String,
	busy: bool,
	on_add: EventHandler<()>,
) -> Element {
	let time_format = appearance.time_format;
	let hour_start = settings.day_start_hour();
	let shown = preview.read().clone();
	let days = shown
		.as_ref()
		.map(|preview| preview.days(&settings))
		.unwrap_or_default();
	let loaded = {
		let days = days.clone();
		use_resource(use_reactive!(|(days, hour_start)| async move {
			worker(move || {
				let path =
					zenosyne_core::task_db::path().ok_or("Cannot locate the local database")?;
				let read = calendar::repository::read(&path, &days, hour_start)?;
				Ok((days, read.snapshot))
			})
			.await
			.ok()
		}))
	};
	// Brings the picked item a little below the top whenever it, or the days
	// in view, change. It waits a frame for the new days to be drawn.
	let top = shown.as_ref().map(|preview| {
		let minute = preview.top_minute(&settings).unwrap_or(FIRST_ROW * 60);
		(preview.span, preview.anchor, preview.focus, minute)
	});
	use_effect(use_reactive!(|(top,)| {
		let Some((.., minute)) = top else { return };
		let share = f64::from(minute) / (24.0 * 60.0);
		document::eval(&format!(
			"requestAnimationFrame(() => {{ const pane = document.querySelector('.preview-scroll'); if (pane) pane.scrollTop = pane.scrollHeight * {share}; }});"
		));
	}));
	let Some(shown) = shown else {
		return rsx! {};
	};

	let loaded = loaded.read();
	let snapshot = crate::calendar_data::swipe_snapshot(
		loaded.as_ref().and_then(|loaded| loaded.as_ref()),
		&days,
	)
	.cloned()
	.unwrap_or_else(|| Snapshot {
		revision: 0,
		calendars,
		events: if days.contains(&day) {
			events
		} else {
			Vec::new()
		},
		day,
		fetched_at: zenosyne_core::clock::now(),
		notice: None,
	});
	let columns: Vec<_> = days
		.iter()
		.map(|&day| DayColumn::new(day, &snapshot, &shown, &settings, &search, time_format))
		.collect();
	let palette = EventPalette::new(&appearance);
	let week = shown.span == Span::Week;
	let today = day::today(&settings);
	let any_all_day = columns
		.iter()
		.any(|column| !column.all_day.is_empty() || !column.existing.is_empty());
	let focused = move |index: usize| shown.focus == Some(index);
	let pick = {
		let settings = settings.clone();
		Callback::new(move |index: usize| {
			if let Some(preview) = preview.write().as_mut() {
				preview.pick(index, &settings);
			}
		})
	};
	let mut change = move |change: &dyn Fn(&mut Preview)| {
		if let Some(preview) = preview.write().as_mut() {
			change(preview);
		}
	};
	let back = move || {
		if !busy {
			preview.set(None);
		}
	};
	let (unit, count) = (if week { "week" } else { "day" }, days.len());
	rsx! {
		div { class: "calendar-preview", role: "dialog", aria_label: calendar_preview::LABEL,
			Back { undo: move |()| { let mut back = back; back(); } }
			div { class: "preview-head",
				button { class: "btn preview-back", r#type: "button", disabled: busy,
					onclick: move |_| { let mut back = back; back(); },
					"‹ Back to edit"
				}
				{crate::food::widgets::segments(
					"Show",
					[(Span::Day, "Day"), (Span::Week, "Week")],
					Some(shown.span),
					move |span| change(&|preview| preview.span = span),
				)}
			}
			div { class: "preview-items",
				p { class: "preview-count", "{shown.count_label()}" }
				for (index, proposal) in shown.proposals.iter().enumerate() {
					button {
						key: "{index}",
						class: "preview-item",
						r#type: "button",
						aria_pressed: focused(index).to_string(),
						style: palette.style(proposal.color),
						onclick: move |_| pick.call(index),
						{badge(index)}
						span { class: "preview-item-text",
							strong { "{proposal.shown_title()}" }
							small { "{proposal.detail(time_format)}" }
						}
					}
				}
			}
			div { class: "preview-nav",
				button { class: "btn step", r#type: "button", aria_label: "Previous {unit}",
					onclick: move |_| change(&|preview| preview.shift(-1)), "‹"
				}
				h2 { aria_live: "polite", "{shown.range_label(&settings)}" }
				button { class: "btn step", r#type: "button", aria_label: "Next {unit}",
					onclick: move |_| change(&|preview| preview.shift(1)), "›"
				}
			}
			div { class: "preview-calendar", "data-span": unit, style: "--preview-days:{count};",
				if week {
					div { class: "preview-heads",
						span {}
						for column in &columns {
							{
								let day = column.day;
								let new = column.new_count();
								let new_label = match new {
									0 => String::new(),
									1 => ", 1 new item".to_owned(),
									new => format!(", {new} new items"),
								};
								rsx! {
									button {
										key: "{day}",
										class: "preview-day",
										r#type: "button",
										aria_label: format!("Show {}{new_label}", day.format("%A, %B %-d")),
										aria_current: (day == today).then_some("date"),
										onclick: move |_| change(&|preview| preview.show_day(day)),
										span { "{day.format(\"%a\")}" }
										strong { "{day.format(\"%-d\")}" }
										// A dot for each new item, so a busy week shows
										// where they fall.
										span { class: "preview-dots", aria_hidden: "true", {"•".repeat(new.min(4))} }
									}
								}
							}
						}
					}
				}
				if any_all_day {
					div { class: "preview-all-day",
						span { class: "day-strip-label", "All day" }
						for column in &columns {
							div { key: "{column.day}", class: "preview-chips",
								for &index in &column.all_day {
									button {
										key: "{index}",
										class: "preview-chip preview-new",
										r#type: "button",
										aria_label: "{index + 1}: {shown.proposals[index].shown_title()}",
										aria_pressed: focused(index).to_string(),
										style: palette.style(shown.proposals[index].color),
										onclick: move |_| pick.call(index),
										{badge(index)}
										span { class: "preview-block-title", "{shown.proposals[index].shown_title()}" }
									}
								}
								for (index, title) in column.existing.iter().take(if week { 0 } else { ALL_DAY_NAMED }).enumerate() {
									span { key: "old-{index}", class: "preview-chip preview-old", "{title}" }
								}
								{
									let more = column.existing.len() - if week { 0 } else { column.existing.len().min(ALL_DAY_NAMED) };
									rsx! {
										if more > 0 {
											span { class: "preview-more", if week { "+{more}" } else { "+{more} more" } }
										}
									}
								}
							}
						}
					}
				}
				div { class: "preview-scroll",
					div { class: "preview-grid", style: "height:{scaled_px(24.0 * HOUR_HEIGHT)};",
						div { class: "gutter",
							for row in 0..24u32 {
								span { key: "{row}", class: "hour-label", style: "top:calc({scaled_px(row as f32 * HOUR_HEIGHT)} + 2px);",
									"{calendar::time_format::hour(day::hour_at(hour_start, row), time_format)}"
								}
							}
						}
						for column in &columns {
							div { key: "{column.day}", class: "grid preview-column", aria_label: column.day.format("%A, %B %-d").to_string(),
								for row in 1..24 {
									div { key: "{row}", class: "hour-line", style: "top:{scaled_px(row as f32 * HOUR_HEIGHT)};" }
								}
								for (index, block) in column.blocks.iter().enumerate() {
									{block_view(index, block, &palette, block.proposal.is_some_and(&focused), pick)}
								}
								if let Some(minutes) = column.now_min {
									div { class: "now-line", style: "top:{scaled_px(minutes as f32 * HOUR_HEIGHT / 60.0)};" }
								}
							}
						}
					}
				}
			}
			p { class: "preview-key", {calendar_preview::KEY} }
			div { class: "editor-footer create-actions",
				button { class: "btn", r#type: "button", disabled: busy, onclick: move |_| { let mut back = back; back(); }, "Back to edit" }
				button { class: "btn primary create-add", r#type: "button", disabled: busy, onclick: move |_| on_add.call(()), "{add_label}" }
			}
		}
	}
}

fn block_view(
	index: usize,
	block: &Block,
	palette: &EventPalette,
	focused: bool,
	pick: Callback<usize>,
) -> Element {
	let hours = |minutes: i32| scaled_px(minutes as f32 * HOUR_HEIGHT / 60.0);
	let share = |columns: usize| 100.0 * columns as f32 / block.slot.columns.max(1) as f32;
	let style = format!(
		"top:{};height:{};left:{:.4}%;width:calc({:.4}% - 2px);{}",
		hours(block.start_min),
		hours(block.end_min - block.start_min),
		share(block.slot.column),
		share(block.slot.column_span),
		palette.style(block.color),
	);
	let text = rsx! {
		span { class: "preview-block-text",
			span { class: "preview-block-title", "{block.title}" }
			span { class: "preview-block-when", "{block.when}" }
		}
	};
	match block.proposal {
		Some(proposal) => rsx! {
			button {
				key: "{index}",
				class: "preview-block preview-new",
				r#type: "button",
				aria_label: "{proposal + 1}: {block.title}, {block.when}",
				aria_pressed: focused.to_string(),
				style,
				onclick: move |_| pick.call(proposal),
				{text}
				{badge(proposal)}
			}
		},
		None => rsx! {
			div { key: "{index}", class: "preview-block preview-old", style, {text} }
		},
	}
}

#[cfg(test)]
mod tests;

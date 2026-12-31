//! Timetables on the phone: a narrow rail each beside the day's hours, the
//! open hours of the one tapped tinted across the grid with its times, and
//! their section and editor in View → Calendars. The timetables themselves
//! are shared settings (see [`zenosyne_core::timetables`]).

use super::*;
use crate::back::Back;
use crate::time_span::{DurationSlider, NowButton, TimeChip, TimeSpan};
use zenosyne_core::calendar::span::Occupied;
use zenosyne_core::calendar::time_format::TimeFormat;
use zenosyne_core::timetables::{self as model, Block, Timetable, WEEKDAYS};

/// The timetable tapped on the day view, whose open hours are tinted.
#[derive(Clone, Copy)]
pub(crate) struct Focus(Signal<Option<u64>>);

pub(super) fn provide() {
	let focus = use_signal(|| None);
	use_context_provider(|| Focus(focus));
}

fn color(table: &Timetable) -> String {
	css_color(table.color.0)
}

/// Minutes from the top of the day as a share of the grid's height.
fn percent(minutes: i32) -> f32 {
	minutes as f32 / 14.4
}

/// The rails of the timetables switched on, between the hours and the grid.
/// Tapping one tints its open hours, and tapping it again puts them away.
#[component]
pub(crate) fn Rails(tables: Vec<Timetable>, day: NaiveDate, hour_start: u32) -> Element {
	let Some(Focus(mut focus)) = try_use_context::<Focus>() else {
		return rsx! {};
	};
	if tables.is_empty() {
		return rsx! {};
	}
	let focused = focus();
	rsx! {
		div { class: "timetable-rails", aria_label: "Timetables",
			for (index, table) in tables.iter().enumerate() {
				for (run, block) in table.runs_on(day, hour_start).into_iter().enumerate() {
					{
						let id = table.id;
						let left = model::RAIL_GAP + index as f32 * (model::RAIL_WIDTH + model::RAIL_GAP);
						let top = percent(block.from);
						let height = percent(block.to - block.from);
						rsx! {
							button {
								key: "{id}-{run}",
								class: "timetable-rail",
								r#type: "button",
								aria_label: "{table.name}",
								title: "{table.name}",
								aria_pressed: (focused == Some(id)).to_string(),
								"data-dim": focused.is_some_and(|other| other != id).to_string(),
								style: "left:{left}px;top:calc({top}% + 1px);height:calc({height}% - 2px);--timetable-color:{color(table)};",
								onclick: move |_| {
									let next = (*focus.peek() != Some(id)).then_some(id);
									focus.set(next);
								},
							}
						}
					}
				}
			}
		}
	}
}

/// The tapped timetable's open hours, tinted across the grid, and where it
/// opens and closes: `Library Hours, 9a`, the time in bold.
#[component]
pub(crate) fn Bands(
	tables: Vec<Timetable>,
	day: NaiveDate,
	hour_start: u32,
	format: TimeFormat,
) -> Element {
	let Some(Focus(focus)) = try_use_context::<Focus>() else {
		return rsx! {};
	};
	let Some(table) = focus().and_then(|id| tables.iter().find(|table| table.id == id)) else {
		return rsx! {};
	};
	let runs = table.runs_on(day, hour_start);
	let marks = model::marks(&table.name, &runs, format);
	let shade = color(table);
	rsx! {
		for (index, run) in runs.iter().enumerate() {
			div {
				key: "band-{index}",
				class: "timetable-band",
				style: "top:{percent(run.from)}%;height:{percent(run.to - run.from)}%;--timetable-color:{shade};",
			}
		}
		for (index, mark) in marks.iter().enumerate() {
			{
				// Above the line where it opens and below where it closes, so
				// the label sits outside the open hours, unless that is off
				// the grid.
				let below = if mark.opens { mark.minutes < 30 } else { mark.minutes <= 1_410 };
				rsx! {
					div {
						key: "mark-{index}",
						class: if below { "timetable-mark below" } else { "timetable-mark" },
						style: "top:{percent(mark.minutes)}%;--timetable-color:{shade};",
						span { class: "timetable-tag", "{mark.name}" strong { "{mark.time}" } }
					}
				}
			}
		}
	}
}

/// A timetable being added or changed. Nothing is saved until Save.
#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
	table: Timetable,
	is_new: bool,
	/// The day of the week whose blocks are shown, Monday being 0.
	day: usize,
}

impl Draft {
	/// A new timetable, opened on today's weekday, for [`Editor`].
	pub(crate) fn new_table(others: &[Timetable]) -> Self {
		Self {
			table: Timetable::new("", others),
			is_new: true,
			day: today_index(),
		}
	}

	fn blocks(&mut self) -> &mut Vec<Block> {
		&mut self.table.days[self.day]
	}
}

fn today_index() -> usize {
	use chrono::Datelike;
	zenosyne_core::clock::now().weekday().num_days_from_monday() as usize
}

/// `HH:MM` as minutes past midnight.
fn minutes_of(value: &str) -> Option<u16> {
	let (hour, minute) = calendar::parse_clock(value)?;
	Some((hour * 60 + minute) as u16)
}

/// `minutes` past midnight as `HH:MM`, the next day's included.
fn clock_value(minutes: u16) -> String {
	format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// The Zenosyne Timetables section of View → Calendars: each timetable with
/// its switch, and beside the heading a way to add one. A timetable's swatch
/// opens only its colors, floating over the rows under it; its name opens
/// the whole timetable in a dialog.
#[component]
pub(super) fn Section(calendars: Vec<calendar::Calendar>) -> Element {
	let Session { mut config, .. } = use_context::<Session>();
	let mut draft = use_signal(|| None::<Draft>);
	let mut coloring = use_signal(|| None::<u64>);
	let mut error = use_signal(|| None::<String>);
	let settings = config.read().calendar.clone();
	let format = config.read().appearance.time_format;
	let finish = move |result: Result<zenosyne_core::config::Config, String>| match result {
		Ok(saved) => {
			config.set(saved);
			error.set(None);
			draft.set(None);
		}
		Err(message) => error.set(Some(message)),
	};
	let rows = model::ordered(&settings).into_iter().map(|table| {
		let id = table.id;
		let source = table.source_id();
		let enabled = calendar::calendar_enabled(&source, &settings);
		let open = coloring() == Some(id);
		let calendars = calendars.clone();
		let edit = table.clone();
		let recolor = table.clone();
		rsx! {
			div { key: "{id}", class: "travel-source-row",
				div { class: "color-popover-anchor",
					button {
						class: "source-swatch",
						r#type: "button",
						aria_label: "Color for {table.name}",
						aria_expanded: open,
						style: "background:{color(table)};",
						onclick: move |_| coloring.set((!open).then_some(id)),
					}
					if open {
						ColorPopover { on_close: move |()| coloring.set(None),
							div { class: "item-color-palette", role: "group", aria_label: "Color",
								for index in 0..model::COLORS.len() {
									{
										let shade = model::color(index);
										let chosen = table.color == shade;
										let recolor = recolor.clone();
										rsx! {
											button {
												key: "{index}",
												class: "item-color-swatch",
												r#type: "button",
												aria_label: "Color {index + 1}",
												aria_pressed: chosen,
												style: "background:{css_color(shade.0)};color:white;",
												onclick: move |_| {
													let mut table = recolor.clone();
													table.color = shade;
													coloring.set(None);
													match zenosyne_core::config::update(|config| {
														model::save(&mut config.calendar, table);
														config.clone()
													}) {
														Ok(saved) => {
															config.set(saved);
															error.set(None);
														}
														Err(message) => error.set(Some(format!(
															"Could not save the timetable: {message}"
														))),
													}
												},
												if chosen { "✓" }
											}
										}
									}
								}
							}
						}
					}
				}
				button {
					class: "source-name source-name-button",
					r#type: "button",
					aria_label: "Edit {table.name}",
					onclick: move |_| {
						coloring.set(None);
						draft.set(Some(Draft {
							table: edit.clone(),
							is_new: false,
							day: today_index(),
						}));
					},
					"{table.name}"
				}
				button {
					class: "source-row source-switch-only",
					role: "switch",
					aria_label: "Show {table.name}",
					aria_checked: enabled.to_string(),
					onclick: move |_| match day::set_source_enabled(&calendars, &source, !enabled) {
						Ok(saved) => {
							config.set(saved);
							error.set(None);
						}
						Err(message) => error.set(Some(message)),
					},
					span { class: "source-switch", span { class: "source-knob" } }
				}
			}
		}
	});
	let others = settings.timetables.clone();
	rsx! {
		section { class: "source-section",
			div { class: "source-heading-row",
				h3 { class: "source-heading", "Zenosyne Timetables" }
				button {
					class: "source-add",
					r#type: "button",
					aria_label: "New timetable",
					title: "New timetable",
					onclick: move |_| {
						coloring.set(None);
						draft.set(Some(Draft {
							table: Timetable::new("", &others),
							is_new: true,
							day: today_index(),
						}));
					},
					"+"
				}
			}
			if let Some(message) = error() { p { class: "error-text", "{message}" } }
			{rows}
			if draft.read().is_some() {
				Editor { draft, format, on_done: finish }
			}
		}
	}
}

/// A card floating under the swatch it belongs to, over the rows below it.
/// A tap anywhere else puts it away.
#[component]
pub(super) fn ColorPopover(on_close: EventHandler<()>, children: Element) -> Element {
	rsx! {
		Back { undo: on_close }
		div {
			class: "popover-dismiss",
			onclick: move |event| {
				event.stop_propagation();
				on_close.call(());
			},
		}
		div { class: "color-popover", role: "dialog", aria_label: "Color",
			onkeydown: move |event| {
				if event.key() == Key::Escape {
					on_close.call(());
				}
			},
			{children}
		}
	}
}

/// The dialog a timetable's name opens, over the View sheet: its name,
/// colour and description, and for each day of the week its blocks, each set
/// by a start, a length and an end as an event's are.
#[component]
pub(crate) fn Editor(
	draft: Signal<Option<Draft>>,
	format: TimeFormat,
	on_done: EventHandler<Result<zenosyne_core::config::Config, String>>,
) -> Element {
	// What it was opened with, to know whether closing it would lose anything.
	let mut opened = use_hook(|| CopyValue::new(None::<Timetable>));
	let Some(current) = draft() else {
		opened.set(None);
		return rsx! {};
	};
	if opened.peek().is_none() {
		opened.set(Some(current.table.clone()));
	}
	let unsaved = opened.peek().as_ref() != Some(&current.table);
	let mut change = move |edit: &dyn Fn(&mut Draft)| {
		if let Some(draft) = draft.write().as_mut() {
			edit(draft);
		}
	};
	let day = current.day;
	let table = &current.table;
	let blocks = table.days[day].clone();
	let save = move |_| {
		let Some(mut current) = draft() else {
			return;
		};
		current.table.name = match current.table.name.trim() {
			"" => "Timetable".to_owned(),
			name => name.to_owned(),
		};
		current.table.description = current.table.description.trim().to_owned();
		let table = current.table;
		on_done.call(
			zenosyne_core::config::update(|config| {
				model::save(&mut config.calendar, table);
				config.clone()
			})
			.map_err(|error| format!("Could not save the timetable: {error}")),
		);
	};
	let delete = move |_| {
		let Some(current) = draft() else {
			return;
		};
		let id = current.table.id;
		on_done.call(
			zenosyne_core::config::update(|config| {
				model::remove(&mut config.calendar, id);
				config.clone()
			})
			.map_err(|error| format!("Could not delete the timetable: {error}")),
		);
	};
	let title = if current.is_new {
		"New timetable"
	} else {
		"Edit timetable"
	};
	rsx! {
		div {
			class: "modal-backdrop timetable-backdrop",
			onclick: move |event| {
				// The View sheet under this one closes on a tap outside it too.
				event.stop_propagation();
				draft.set(None);
			},
			Back { undo: move |()| draft.set(None), unsaved }
			div {
				class: "modal",
				role: "dialog",
				aria_modal: "true",
				aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						draft.set(None);
					}
				},
				div { class: "modal-head",
					h2 { class: "modal-title", "{title}" }
					div { class: "spacer" }
					button {
						class: "modal-close",
						r#type: "button",
						title: "Close",
						onclick: move |_| draft.set(None),
						"×"
					}
				}
				div { class: "modal-body timetable-editor",
					input {
						class: "client-input",
						aria_label: "Name",
						placeholder: "Name, like Library Hours",
						value: "{table.name}",
						oninput: move |event| change(&|draft| draft.table.name = event.value()),
					}
					div { class: "item-color-palette", role: "group", aria_label: "Color",
						for index in 0..model::COLORS.len() {
							{
								let shade = model::color(index);
								let chosen = table.color == shade;
								rsx! {
									button {
										key: "{index}",
										class: "item-color-swatch",
										r#type: "button",
										aria_label: "Color {index + 1}",
										aria_pressed: chosen,
										style: "background:{css_color(shade.0)};color:white;",
										onclick: move |_| change(&|draft| draft.table.color = model::color(index)),
										if chosen { "✓" }
									}
								}
							}
						}
					}
					input {
						class: "client-input",
						aria_label: "Description",
						placeholder: "Description (optional)",
						value: "{table.description}",
						oninput: move |event| change(&|draft| draft.table.description = event.value()),
					}
					div { class: "sheet-tabs timetable-days", role: "tablist",
						for (index, name) in WEEKDAYS.iter().enumerate() {
							button {
								key: "{index}",
								class: "nav-tab",
								r#type: "button",
								role: "tab",
								aria_label: "{name}",
								aria_pressed: (index == day).to_string(),
								"data-empty": table.days[index].is_empty().to_string(),
								onclick: move |_| change(&|draft| draft.day = index),
								"{&name[..3]}"
							}
						}
					}
					for (index, block) in blocks.iter().copied().enumerate() {
						{
							let ends = WEEKDAYS[(day + usize::from(block.end / model::DAY)) % 7];
							let occupied: Vec<Occupied> = blocks
								.iter()
								.enumerate()
								.filter(|&(other, _)| other != index)
								.map(|(_, other)| Occupied {
									from: f64::from(other.start) - f64::from(block.start),
									to: f64::from(other.end) - f64::from(block.start),
								})
								.collect();
							rsx! {
								div { key: "{day}-{index}", class: "timetable-block",
									TimeSpan {
										start_label: "Start",
										start: rsx! {
											span { class: "timetable-weekday", "{&WEEKDAYS[day][..3]}" }
											TimeChip {
												value: clock_value(block.start),
												label: "Start time",
												format,
												disabled: false,
												on_change: move |value: String| {
													if let Some(start) = minutes_of(&value) {
														change(&|draft| if let Some(block) = draft.blocks().get_mut(index) {
															*block = block.starting(start);
														});
													}
												},
											}
											NowButton {
												disabled: false,
												on_change: move |value: String| {
													if let Some(start) = minutes_of(&value) {
														change(&|draft| if let Some(block) = draft.blocks().get_mut(index) {
															*block = block.starting(start);
														});
													}
												},
											}
										},
										length: rsx! {
											DurationSlider {
												key: "{day}-{index}",
												minutes: i64::from(block.length()),
												longest: Some(i64::from(model::DAY)),
												occupied,
												disabled: false,
												on_change: move |minutes: i64| {
													let length = minutes.clamp(1, i64::from(model::DAY)) as u16;
													change(&|draft| if let Some(block) = draft.blocks().get_mut(index) {
														*block = Block::new(block.start, length);
													});
												},
											}
										},
										end_label: "End",
										end: rsx! {
											span { class: "timetable-weekday", "{&ends[..3]}" }
											TimeChip {
												value: clock_value(block.end),
												label: "End time",
												format,
												disabled: false,
												on_change: move |value: String| {
													if let Some(end) = minutes_of(&value) {
														change(&|draft| if let Some(block) = draft.blocks().get_mut(index) {
															*block = block.ending(end);
														});
													}
												},
											}
										},
									}
									button {
										class: "btn small timetable-remove",
										r#type: "button",
										onclick: move |_| change(&|draft| {
											if index < draft.blocks().len() {
												draft.blocks().remove(index);
											}
										}),
										"Remove"
									}
								}
							}
						}
					}
					if blocks.is_empty() {
						p { class: "empty-note", "No blocks on {WEEKDAYS[day]}." }
					}
					button {
						class: "btn editor-wide",
						r#type: "button",
						onclick: move |_| change(&|draft| {
							let next = model::next_block(draft.blocks());
							draft.blocks().push(next);
						}),
						"Add block"
					}
					div { class: "editor-row",
						if !current.is_new {
							button { class: "btn danger", r#type: "button", onclick: delete, "Delete" }
						}
						div { class: "spacer" }
						button {
							class: "btn",
							r#type: "button",
							onclick: move |_| draft.set(None),
							"Cancel"
						}
						button {
							class: "btn primary",
							r#type: "button",
							onclick: save,
							if current.is_new { "Add" } else { "Save" }
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use dioxus::dioxus_core::VirtualDom;

	fn library() -> Timetable {
		let mut table = Timetable::new("Library Hours", &[]);
		for day in &mut table.days {
			day.push(Block::new(9 * 60, 8 * 60));
		}
		table
	}

	fn day() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 6, 10).unwrap()
	}

	fn render(app: fn(bool) -> Element, focused: bool) -> String {
		let mut dom = VirtualDom::new_with_props(app, focused);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[component]
	fn Day(focused: bool) -> Element {
		let table = library();
		let id = table.id;
		let focus = use_signal(move || focused.then_some(id));
		use_context_provider(|| Focus(focus));
		rsx! {
			Rails { tables: vec![table.clone()], day: day(), hour_start: 0 }
			Bands { tables: vec![table], day: day(), hour_start: 0, format: TimeFormat::Compact }
		}
	}

	#[test]
	fn a_rail_shows_the_open_hours_and_its_labels_only_once_tapped() {
		let html = render(|focused| rsx! { Day { focused } }, false);
		assert!(html.contains("class=\"timetable-rail\""));
		assert!(html.contains("aria-label=\"Library Hours\""));
		assert!(html.contains("top:calc(37.5% + 1px)"));
		assert!(!html.contains("timetable-band"));

		let html = render(|focused| rsx! { Day { focused } }, true);
		assert!(html.contains("timetable-band"));
		assert!(html.contains("Library Hours, <strong>9a</strong>"));
		assert!(html.contains("Library Hours, <strong>5p</strong>"));
		assert!(!html.contains("Open"));
	}

	#[component]
	fn Sheet(editing: bool) -> Element {
		let mut config = zenosyne_core::config::Config::default();
		config.calendar.timetables.push(library());
		let config = use_signal(|| config);
		let revision = use_signal(|| 0);
		use_context_provider(|| Session { config, revision });
		rsx! { Section { calendars: Vec::new() } }
	}

	#[test]
	fn the_view_sheet_lists_timetables_with_their_switches() {
		let html = render(|editing| rsx! { Sheet { editing } }, false);
		assert!(html.contains("Zenosyne Timetables"));
		assert!(html.contains("Library Hours"));
		assert!(html.contains("aria-checked=\"true\""));
		assert!(html.contains("New timetable"));
	}

	#[component]
	fn Open(night: bool) -> Element {
		let mut table = library();
		if night {
			table.days[4] = vec![Block::new(22 * 60, 4 * 60)];
		}
		let draft = use_signal(|| {
			Some(Draft {
				table,
				is_new: false,
				day: 4,
			})
		});
		rsx! { Editor { draft, format: TimeFormat::Compact, on_done: move |_| {} } }
	}

	#[test]
	fn the_editor_sets_each_block_of_the_chosen_day_with_a_start_length_and_end() {
		let html = render(|night| rsx! { Open { night } }, false);
		assert!(!html.contains("Copy to every day"));
		assert!(html.contains("role=\"dialog\""));
		for text in [
			"Edit timetable",
			"Start",
			"End",
			"Add block",
			"Remove",
			"Delete",
			"Save",
		] {
			assert!(html.contains(text), "{text} is missing");
		}
		assert!(html.contains("aria-label=\"Friday\" aria-pressed=\"true\""));
		assert!(html.contains("value=\"09:00\""));
		assert!(html.contains("value=\"17:00\""));

		// A block past midnight ends on the next day.
		let html = render(|night| rsx! { Open { night } }, true);
		assert!(html.contains("class=\"timetable-weekday\">Fri<"));
		assert!(html.contains("class=\"timetable-weekday\">Sat<"));
		assert!(html.contains("value=\"02:00\""));
	}
}

//! Timetables on the desktop: the one picked out on the day view, and the
//! editor in View → Calendars. The timetables themselves are shared settings
//! (see [`zenosyne_core::timetables`]).

use std::collections::HashMap;

use iced::Task;
use zenosyne_core::timetables::{self as model, Block, Timetable};

use crate::app::{Message, State, queue_save};

#[derive(Debug, Default)]
pub struct Timetables {
	/// The timetable whose hours are tinted and labelled on the day view,
	/// picked by clicking its rail.
	pub focus: Option<u64>,
	/// The timetable being added or changed, in a dialog over View →
	/// Calendars.
	pub editor: Option<Editor>,
	/// Whether this process has asked for the Invisible calendar to be
	/// copied since the last refresh.
	importing: bool,
}

/// A timetable being added or changed. Nothing is saved until Save.
#[derive(Debug, Clone, PartialEq)]
pub struct Editor {
	pub draft: Timetable,
	pub is_new: bool,
	/// The day of the week whose blocks are shown, Monday being 0.
	pub day: usize,
	/// How far each block's length track reaches, by day and block, so the
	/// scale stays put between drags.
	pub track_limits: HashMap<(usize, usize), i64>,
}

#[derive(Debug, Clone)]
pub enum Action {
	/// Picks a timetable out on the day view, or puts it back.
	Focus(u64),
	New,
	Edit(u64),
	/// Gives a saved timetable a color straight from its swatch's palette,
	/// without opening the editor.
	Recolor(u64, iced::Color),
	Name(String),
	Description(String),
	Color(iced::Color),
	/// Shows a day of the week's blocks.
	Day(usize),
	AddBlock,
	RemoveBlock(usize),
	/// A block's start, as `HH:MM`, keeping its length.
	Start(usize, String),
	/// A block's end, as `HH:MM`. One at or before the start is the next day.
	End(usize, String),
	/// A block's length from its track, and how far the track now reaches.
	Length {
		index: usize,
		minutes: i64,
		track_limit: i64,
	},
	Save,
	Cancel,
	Delete,
	/// The Invisible calendar copy finished.
	Imported(Result<bool, String>),
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	let timetables = &mut state.timetables;
	match action {
		Action::Focus(id) => {
			timetables.focus = (timetables.focus != Some(id)).then_some(id);
			Task::none()
		}
		Action::New => {
			let draft = Timetable::new("", &state.config.calendar.timetables);
			timetables.editor = Some(Editor {
				draft,
				is_new: true,
				day: today_index(),
				track_limits: HashMap::new(),
			});
			Task::none()
		}
		Action::Edit(id) => {
			if let Some(table) = state
				.config
				.calendar
				.timetables
				.iter()
				.find(|table| table.id == id)
			{
				timetables.editor = Some(Editor {
					draft: table.clone(),
					is_new: false,
					day: today_index(),
					track_limits: HashMap::new(),
				});
			}
			Task::none()
		}
		Action::Recolor(id, color) => {
			state.calendar.color_editor = None;
			let Some(table) = state
				.config
				.calendar
				.timetables
				.iter_mut()
				.find(|table| table.id == id)
			else {
				return Task::none();
			};
			table.color = color.into();
			queue_save(state)
		}
		Action::Cancel => {
			timetables.editor = None;
			Task::none()
		}
		Action::Save => {
			let Some(editor) = timetables.editor.take() else {
				return Task::none();
			};
			let mut table = editor.draft;
			table.name = match table.name.trim() {
				"" => "Timetable".to_owned(),
				name => name.to_owned(),
			};
			table.description = table.description.trim().to_owned();
			model::save(&mut state.config.calendar, table);
			queue_save(state)
		}
		Action::Delete => {
			let Some(editor) = timetables.editor.take() else {
				return Task::none();
			};
			if timetables.focus == Some(editor.draft.id) {
				timetables.focus = None;
			}
			if editor.is_new {
				return Task::none();
			}
			model::remove(&mut state.config.calendar, editor.draft.id);
			queue_save(state)
		}
		Action::Imported(result) => {
			timetables.importing = false;
			if let Err(error) = result {
				log::warn!("could not copy the Invisible calendar into timetables: {error}");
			}
			Task::none()
		}
		action => {
			if let Some(editor) = timetables.editor.as_mut() {
				edit(editor, action);
			}
			Task::none()
		}
	}
}

/// A change to the timetable in the editor.
fn edit(editor: &mut Editor, action: Action) {
	let day = editor.day;
	let blocks = &mut editor.draft.days[day];
	match action {
		Action::Name(name) => editor.draft.name = name,
		Action::Description(text) => editor.draft.description = text,
		Action::Color(color) => editor.draft.color = color.into(),
		Action::Day(day) => editor.day = day.min(6),
		Action::AddBlock => {
			blocks.push(model::next_block(blocks));
		}
		Action::RemoveBlock(index) => {
			if index < blocks.len() {
				blocks.remove(index);
				editor.track_limits.retain(|&(other, _), _| other != day);
			}
		}
		Action::Start(index, value) => {
			if let (Some(block), Some(start)) = (blocks.get_mut(index), minutes_of(&value)) {
				*block = block.starting(start);
			}
		}
		Action::End(index, value) => {
			if let (Some(block), Some(end)) = (blocks.get_mut(index), minutes_of(&value)) {
				*block = block.ending(end);
			}
		}
		Action::Length {
			index,
			minutes,
			track_limit,
		} => {
			if let Some(block) = blocks.get_mut(index) {
				*block = Block::new(block.start, minutes.clamp(1, i64::from(model::DAY)) as u16);
				editor.track_limits.insert((day, index), track_limit);
			}
		}
		_ => {}
	}
}

/// Asks for the Invisible calendar to be copied into timetables, unless it
/// has been, or this process is already at it. Runs after a refresh, when
/// the calendar and its events are in the database.
pub fn import_after_refresh(state: &mut State) -> Task<Message> {
	if state.config.calendar.invisible_imported || state.timetables.importing {
		return Task::none();
	}
	let Some(database) = state.calendar.database().map(ToOwned::to_owned) else {
		return Task::none();
	};
	state.timetables.importing = true;
	let today = crate::clock::now().date_naive();
	crate::blocking::run(move || {
		model::import_invisible_calendar(&database, today).map_err(|error| error.to_string())
	})
	.map(|result| Message::Timetables(Action::Imported(result)))
}

/// Today's day of the week, Monday being 0.
fn today_index() -> usize {
	use chrono::Datelike;
	crate::clock::now().weekday().num_days_from_monday() as usize
}

/// `HH:MM` as minutes past midnight.
fn minutes_of(text: &str) -> Option<u16> {
	let (hour, minute) = zenosyne_core::calendar::parse_clock(text)?;
	Some((hour * 60 + minute) as u16)
}

/// `minutes` past midnight as `HH:MM`, the next day's included.
pub fn clock_value(minutes: u16) -> String {
	format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn run(state: &mut State, action: Action) {
		let _ = update(state, action);
	}

	fn editor(state: &State) -> &Editor {
		state.timetables.editor.as_ref().unwrap()
	}

	#[test]
	fn a_new_timetable_gets_blocks_per_day_and_is_saved_on_save() {
		let mut state = State::blank();
		run(&mut state, Action::New);
		run(&mut state, Action::Name("  Library Hours ".into()));
		run(&mut state, Action::Day(0));
		run(&mut state, Action::AddBlock);
		run(&mut state, Action::Start(0, "08:00".into()));
		run(&mut state, Action::End(0, "23:00".into()));
		run(&mut state, Action::AddBlock);
		assert_eq!(editor(&state).draft.days[0].len(), 2);
		run(&mut state, Action::RemoveBlock(1));
		// Saturday is shorter, and set on its own.
		run(&mut state, Action::Day(5));
		run(&mut state, Action::AddBlock);
		run(&mut state, Action::Start(0, "10:00".into()));
		run(
			&mut state,
			Action::Length {
				index: 0,
				minutes: 7 * 60,
				track_limit: 8 * 60,
			},
		);
		assert!(state.config.calendar.timetables.is_empty());
		run(&mut state, Action::Save);

		let tables = &state.config.calendar.timetables;
		assert_eq!(tables.len(), 1);
		assert_eq!(tables[0].name, "Library Hours");
		assert_eq!(
			tables[0].days[0],
			vec![Block {
				start: 8 * 60,
				end: 23 * 60
			}]
		);
		assert_eq!(
			tables[0].days[5],
			vec![Block {
				start: 10 * 60,
				end: 17 * 60
			}]
		);
		assert!(tables[0].days[1].is_empty());
		assert!(state.timetables.editor.is_none());
	}

	#[test]
	fn an_end_before_the_start_runs_past_midnight() {
		let mut state = State::blank();
		run(&mut state, Action::New);
		run(&mut state, Action::Day(4));
		run(&mut state, Action::AddBlock);
		run(&mut state, Action::Start(0, "22:00".into()));
		run(&mut state, Action::End(0, "02:00".into()));
		let block = editor(&state).draft.days[4][0];
		assert_eq!((block.start, block.end), (22 * 60, 26 * 60));
	}

	#[test]
	fn a_color_picked_from_the_swatch_is_saved_and_closes_the_palette() {
		let mut state = State::blank();
		let table = Timetable::new("Gym", &[]);
		let id = table.id;
		model::save(&mut state.config.calendar, table);
		state.calendar.color_editor = Some(model::source_id(id));
		let color = model::color(3);
		run(&mut state, Action::Recolor(id, color.into()));
		assert_eq!(state.config.calendar.timetables[0].color, color);
		assert_eq!(state.calendar.color_editor, None);
		assert!(state.timetables.editor.is_none());
	}

	#[test]
	fn cancelling_keeps_the_saved_timetable_and_deleting_removes_its_switch() {
		let mut state = State::blank();
		let mut table = Timetable::new("Gym", &[]);
		table.days[0].push(Block::new(6 * 60, 60));
		let id = table.id;
		model::save(&mut state.config.calendar, table.clone());
		zenosyne_core::calendar::set_source_enabled(
			&mut state.config.calendar,
			&[],
			&model::source_id(id),
			false,
		);
		run(&mut state, Action::Edit(id));
		run(&mut state, Action::Name("Pool".into()));
		run(&mut state, Action::Cancel);
		assert_eq!(state.config.calendar.timetables, vec![table]);

		run(&mut state, Action::Focus(id));
		assert_eq!(state.timetables.focus, Some(id));
		run(&mut state, Action::Edit(id));
		run(&mut state, Action::Delete);
		assert!(state.config.calendar.timetables.is_empty());
		assert!(state.config.calendar.disabled.is_empty());
		assert_eq!(state.timetables.focus, None);
	}

	#[test]
	fn clicking_a_rail_again_puts_its_hours_away() {
		let mut state = State::blank();
		run(&mut state, Action::Focus(7));
		run(&mut state, Action::Focus(7));
		assert_eq!(state.timetables.focus, None);
	}
}

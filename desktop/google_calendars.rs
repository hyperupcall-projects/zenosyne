//! A Google calendar's dialog, opened from its name in View → Calendars: its
//! name and description, which go to Google, and its color, which is
//! Zenosyne's own.

use iced::widget::text_editor;
use iced::{Color, Task};

use crate::app::{Message, State, queue_save};

/// The calendar being changed. Nothing is saved until Save.
#[derive(Debug, Clone)]
pub struct Editor {
	pub id: String,
	/// The name and description as Google had them when the dialog opened.
	pub saved_name: String,
	pub saved_description: String,
	pub name: String,
	pub description: text_editor::Content,
	/// The color in Zenosyne, or `None` for Google's.
	pub color: Option<Color>,
	/// Google's color, shown while `color` is `None`.
	pub google_color: Color,
	/// Whether the user owns the calendar, so Google lets them rename it.
	pub owned: bool,
	/// Whether the new name and description are on their way to Google.
	pub saving: bool,
	pub error: Option<String>,
}

impl Editor {
	/// Whether there is a name or description to send to Google.
	fn renamed(&self) -> bool {
		self.name.trim() != self.saved_name
			|| self.description.text().trim() != self.saved_description
	}
}

#[derive(Debug, Clone)]
pub enum Action {
	Open(String),
	Name(String),
	Description(text_editor::Action),
	/// A color for Zenosyne, or `None` to go back to Google's.
	Color(Option<Color>),
	Save,
	Cancel,
	/// Google took the new name and description, or did not.
	Saved {
		id: String,
		name: String,
		description: String,
		result: Result<(), String>,
	},
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Open(id) => {
			state.calendar.color_editor = None;
			state.calendar_dialog = state
				.calendar
				.calendars
				.iter()
				.find(|calendar| calendar.id == id && !calendar.is_task_list())
				.map(|calendar| Editor {
					id: calendar.id.clone(),
					saved_name: calendar.name.clone(),
					saved_description: calendar.description.clone(),
					name: calendar.name.clone(),
					description: text_editor::Content::with_text(&calendar.description),
					color: state
						.config
						.calendar
						.calendar_colors
						.get(&calendar.id)
						.map(|color| color.0),
					google_color: calendar.color,
					owned: calendar.owned,
					saving: false,
					error: None,
				});
			Task::none()
		}
		Action::Cancel => {
			state.calendar_dialog = None;
			Task::none()
		}
		Action::Saved {
			id,
			name,
			description,
			result,
		} => match result {
			Ok(()) => {
				for calendar in state.calendar.calendars.iter_mut().filter(|c| c.id == id) {
					calendar.name.clone_from(&name);
					calendar.description.clone_from(&description);
				}
				if state
					.calendar_dialog
					.as_ref()
					.is_some_and(|editor| editor.id == id)
				{
					state.calendar_dialog = None;
				}
				Task::none()
			}
			Err(error) => {
				if let Some(editor) = state.calendar_dialog.as_mut().filter(|e| e.id == id) {
					editor.saving = false;
					editor.error = Some(error);
				}
				Task::none()
			}
		},
		Action::Save => save(state),
		action => {
			if let Some(editor) = state.calendar_dialog.as_mut().filter(|e| !e.saving) {
				match action {
					Action::Name(name) => editor.name = name,
					Action::Description(action) => editor.description.perform(action),
					Action::Color(color) => editor.color = color,
					_ => {}
				}
			}
			Task::none()
		}
	}
}

/// Keeps the color, and sends a changed name or description to Google. The
/// dialog stays open, its fields locked, until Google answers.
fn save(state: &mut State) -> Task<Message> {
	let Some(editor) = state.calendar_dialog.as_mut().filter(|e| !e.saving) else {
		return Task::none();
	};
	if editor.owned && editor.name.trim().is_empty() {
		editor.error = Some("A calendar needs a name".to_owned());
		return Task::none();
	}
	let colors = &mut state.config.calendar.calendar_colors;
	let color_changed = colors.get(&editor.id).map(|color| color.0) != editor.color;
	match editor.color {
		Some(color) => {
			colors.insert(editor.id.clone(), crate::hex::HexColor(color));
		}
		None => {
			colors.remove(&editor.id);
		}
	}
	let send = if editor.owned && editor.renamed() {
		editor.saving = true;
		editor.error = None;
		let settings = state.config.calendar.clone();
		let id = editor.id.clone();
		let name = editor.name.trim().to_owned();
		let description = editor.description.text().trim().to_owned();
		let sent = (id.clone(), name.clone(), description.clone());
		crate::blocking::run(move || {
			zenosyne_core::calendar::update_calendar(&settings, &id, &name, &description)
		})
		.map(move |result| {
			let (id, name, description) = sent.clone();
			Message::CalendarDialog(Action::Saved {
				id,
				name,
				description,
				result,
			})
		})
	} else {
		state.calendar_dialog = None;
		Task::none()
	};
	if color_changed {
		Task::batch([send, queue_save(state)])
	} else {
		send
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::calendar::Calendar;

	fn state() -> State {
		let mut state = State::blank();
		let calendar = |id: &str, owned: bool| Calendar {
			id: id.to_owned(),
			name: "Work".to_owned(),
			color: Color::from_rgb8(0x42, 0x85, 0xF4),
			primary: false,
			selected_by_google: true,
			description: "Day job".to_owned(),
			owned,
		};
		state.calendar.calendars = vec![calendar("work", true), calendar("shared", false)];
		state
	}

	fn run(state: &mut State, action: Action) {
		let _ = update(state, action);
	}

	#[test]
	fn a_color_alone_is_kept_in_zenosyne_and_closes_the_dialog() {
		let mut state = state();
		let red = Color::from_rgb8(0xD0, 0x6B, 0x64);
		run(&mut state, Action::Open("work".into()));
		run(&mut state, Action::Color(Some(red)));
		assert!(state.config.calendar.calendar_colors.is_empty());
		run(&mut state, Action::Save);
		assert_eq!(state.config.calendar.calendar_colors["work"].0, red);
		assert!(state.calendar_dialog.is_none());

		run(&mut state, Action::Open("work".into()));
		assert_eq!(state.calendar_dialog.as_ref().unwrap().color, Some(red));
		run(&mut state, Action::Color(None));
		run(&mut state, Action::Save);
		assert!(state.config.calendar.calendar_colors.is_empty());
	}

	#[test]
	fn a_rename_waits_for_google_and_a_refusal_keeps_the_dialog_open() {
		let mut state = state();
		run(&mut state, Action::Open("work".into()));
		run(&mut state, Action::Name("  Home ".into()));
		run(
			&mut state,
			Action::Description(text_editor::Action::Move(text_editor::Motion::DocumentEnd)),
		);
		run(
			&mut state,
			Action::Description(text_editor::Action::Edit(text_editor::Edit::Enter)),
		);
		run(
			&mut state,
			Action::Description(text_editor::Action::Edit(text_editor::Edit::Insert('!'))),
		);
		let editor = state.calendar_dialog.as_ref().unwrap();
		assert_eq!(editor.description.text().trim(), "Day job\n!");
		assert!(editor.renamed());
		// The write itself is the core's; here only its answer is played.
		let editor = state.calendar_dialog.as_mut().unwrap();
		editor.saving = true;
		run(&mut state, Action::Name("ignored while saving".into()));
		assert_eq!(state.calendar_dialog.as_ref().unwrap().name, "  Home ");

		run(
			&mut state,
			Action::Saved {
				id: "work".into(),
				name: "Home".into(),
				description: "Evenings".into(),
				result: Err("Google said no".into()),
			},
		);
		let editor = state.calendar_dialog.as_ref().unwrap();
		assert!(!editor.saving);
		assert_eq!(editor.error.as_deref(), Some("Google said no"));
		assert_eq!(state.calendar.calendars[0].name, "Work");

		run(
			&mut state,
			Action::Saved {
				id: "work".into(),
				name: "Home".into(),
				description: "Evenings".into(),
				result: Ok(()),
			},
		);
		assert!(state.calendar_dialog.is_none());
		assert_eq!(state.calendar.calendars[0].name, "Home");
		assert_eq!(state.calendar.calendars[0].description, "Evenings");
	}

	#[test]
	fn a_blank_name_is_refused_and_a_shared_calendar_is_never_renamed() {
		let mut state = state();
		run(&mut state, Action::Open("work".into()));
		run(&mut state, Action::Name("  ".into()));
		run(&mut state, Action::Save);
		let editor = state.calendar_dialog.as_ref().unwrap();
		assert!(!editor.saving);
		assert!(editor.error.is_some());

		run(&mut state, Action::Open("shared".into()));
		run(&mut state, Action::Name("Mine now".into()));
		run(&mut state, Action::Save);
		assert!(state.calendar_dialog.is_none());
		assert_eq!(state.calendar.calendars[1].name, "Work");
	}

	#[test]
	fn closing_the_view_menu_puts_the_dialog_away() {
		let mut state = state();
		state.popup = Some(crate::app::Popup::CalendarMenu);
		run(&mut state, Action::Open("work".into()));
		let _ = crate::app::update(
			&mut state,
			Message::Calendar(crate::app::CalendarMessage::CalendarMenuToggled),
		);
		assert!(state.calendar_dialog.is_none());
	}
}

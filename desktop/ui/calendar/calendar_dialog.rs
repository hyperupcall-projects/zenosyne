//! The dialog a Google calendar's name opens over View → Calendars: its name
//! and description, as Google has them, its color in Zenosyne, and a way to
//! its settings on Google Calendar.

use super::*;
use iced::widget::column;

use crate::google_calendars::{Action, Editor};
use crate::ui::controls;

fn msg(action: Action) -> Message {
	Message::CalendarDialog(action)
}

/// The calendar being changed, in a dialog over the sheet, or nothing when
/// none is.
pub(super) fn dialog<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let editor = state.calendar_dialog.as_ref()?;
	let body = controls::scroll_pane(
		editor_view(editor, &state.calendar.calendars, metrics),
		iced::Padding::ZERO.right(controls::SCROLLBAR_GUTTER),
	)
	.height(Length::Shrink);
	Some(controls::modal(body, msg(Action::Cancel)))
}

fn editor_view<'a>(
	editor: &'a Editor,
	calendars: &[calendar::Calendar],
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let editable = !editor.saving;
	let mut body = column![text("Google calendar").size(size + 2.0)]
		.spacing(metrics.spacing)
		.width(Fill);

	if editor.owned {
		// Without an action the box is locked, while Google is being told.
		let mut description = controls::text_editor(&editor.description)
			.placeholder("Description (optional)")
			.size(size)
			.height(Length::Fixed(120.0));
		if editable {
			description = description.on_action(|action| msg(Action::Description(action)));
		}
		body = body
			.push(controls::field_label("Name", size))
			.push(
				controls::text_input("Name", &editor.name)
					.size(size)
					.on_input_maybe(editable.then_some(|name| msg(Action::Name(name))))
					.on_submit_maybe(editable.then(|| msg(Action::Save))),
			)
			.push(controls::field_label("Description", size))
			.push(description);
	} else {
		body = body.push(text(&editor.name).size(size + 4.0));
		if !editor.saved_description.is_empty() {
			body = body.push(text(&editor.saved_description).size(size));
		}
		body = body.push(
			text("Only its owner can rename this calendar or change its description.")
				.size(size - 1.0)
				.style(text::secondary),
		);
	}

	let current = editor.color.unwrap_or(editor.google_color);
	let palette = menu::palette_rows(
		calendar::colors::calendar_palette(),
		Some(current),
		|color| msg(Action::Color(Some(color))),
	);
	let reset = button(
		text("Reset to default")
			.size(size - 1.0)
			.center()
			.width(Fill),
	)
	.width(Fill)
	.on_press_maybe((editor.color.is_some() && editable).then(|| msg(Action::Color(None))))
	.style(controls::secondary);
	body = body
		.push(controls::field_label("Color", size))
		.push(palette)
		.push(reset);

	if let Some(error) = &editor.error {
		body = body.push(text(error).size(size).style(text::danger));
	}

	let settings = row![
		Space::new().width(Fill),
		button(text("Open in Google Calendar Settings").size(size))
			.on_press(Message::OpenEventLink(calendar::settings_url(
				&editor.id, calendars,
			)))
			.style(controls::secondary),
	];
	let footer = row![
		Space::new().width(Fill),
		button(text("Cancel").size(size))
			.on_press(msg(Action::Cancel))
			.style(controls::secondary),
		button(text(if editor.saving { "Saving…" } else { "Save" }).size(size))
			.on_press_maybe(editable.then(|| msg(Action::Save)))
			.style(controls::primary),
	]
	.spacing(metrics.spacing)
	.align_y(Alignment::Center);
	body.push(settings).push(footer).into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced_test::Simulator;

	fn sheet(state: &State) -> Simulator<'_, Message> {
		let metrics = Metrics::of(state.main_size);
		Simulator::with_size(
			Default::default(),
			metrics.size,
			popup_overlay(state, &metrics),
		)
	}

	fn calendars(state: &mut State) {
		let calendar = |id: &str, name: &str, owned: bool| calendar::Calendar {
			id: id.to_owned(),
			name: name.to_owned(),
			color: Color::from_rgb8(0x42, 0x85, 0xF4),
			primary: false,
			selected_by_google: true,
			description: "What it is for".to_owned(),
			owned,
		};
		state.calendar.calendars = vec![
			calendar("work", "Work", true),
			calendar("holidays", "Holidays", false),
		];
	}

	#[test]
	fn a_calendar_s_name_opens_its_dialog() {
		let mut state = State::blank();
		state.main_size = Size::new(900.0, 1_400.0);
		state.popup = Some(Popup::CalendarMenu);
		calendars(&mut state);
		let mut ui = sheet(&state);
		ui.click("Work").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::CalendarDialog(Action::Open(id)) if id == "work"
		)));

		let _ = crate::google_calendars::update(&mut state, Action::Open("work".into()));
		let mut ui = sheet(&state);
		assert!(ui.find("Google calendar").is_ok());
		assert!(ui.find("Color").is_ok());
		assert!(ui.find("Description").is_ok());
		assert!(
			ui.find("Only its owner can rename this calendar or change its description.")
				.is_err()
		);
		ui.click("Open in Google Calendar Settings").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::OpenEventLink(url)
				if url == "https://calendar.google.com/calendar/r/settings/calendar/d29yaw"
		)));

		let _ = crate::google_calendars::update(&mut state, Action::Open("holidays".into()));
		let mut ui = sheet(&state);
		assert!(ui.find("Holidays").is_ok());
		assert!(
			ui.find("Only its owner can rename this calendar or change its description.")
				.is_ok()
		);
		assert!(ui.find("Description").is_err());
	}
}

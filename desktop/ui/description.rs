//! Inline description editor shared by task, event and habit details,
//! expanding from 2 to 6 lines with an attached "See more" popup when longer.
use super::layout::Metrics;
use crate::app::EventMessage;
use crate::app::{Message, State};
use crate::editor;
use crate::ui::button;
use iced::widget::{Space, column, container, mouse_area, row, stack, text};
use iced::{Border, Color, Element, Fill, Theme};

const MIN_LINES: usize = 2;
const MAX_LINES: usize = 6;

/// How many visual lines `value` occupies at font `size` inside `available_width`.
pub fn visual_lines(value: &str, size: f32, available_width: f32) -> usize {
	let inner_width = (available_width - 20.0).max(80.0);
	let mut total = 0usize;
	for line in value.split('\n') {
		if line.is_empty() {
			total += 1;
		} else {
			let width = super::calendar::text_width_of(line, size);
			total += ((width / inner_width).ceil() as usize).max(1);
		}
	}
	total.max(1)
}

/// Inline description textarea under a "Description" label: at least 2 lines
/// high, growing up to 6 lines as the user types, and attaching a "See more"
/// button directly beneath the textarea when the text exceeds 6 lines.
pub fn inline_editor<'a>(
	id: &str,
	content: &'a editor::Content,
	value: &str,
	disabled: bool,
	metrics: &Metrics,
	on_action: impl Fn(editor::Action) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	let size = metrics.label();
	let available_width = (metrics.size.width - metrics.padding * 2.0 - 24.0 - 16.0).max(120.0);
	let lines = visual_lines(value, size, available_width);
	let shown = lines.clamp(MIN_LINES, MAX_LINES);
	let height = shown as f32 * (size * 1.35) + 12.0;
	let overflows = lines > MAX_LINES;

	let editor = if disabled {
		super::controls::text_editor(&content.raw)
	} else {
		super::controls::text_editor_with_history(content, on_action)
	}
	.placeholder("Add description")
	.size(size)
	.height(height)
	.style(move |theme: &Theme, status| {
		let mut style = super::controls::editor_style(theme, status);
		if overflows {
			style.border = Border {
				color: Color::TRANSPARENT,
				width: 0.0,
				radius: iced::border::Radius {
					top_left: crate::ui::controls::RADIUS_CONTROL,
					top_right: crate::ui::controls::RADIUS_CONTROL,
					bottom_right: 0.0,
					bottom_left: 0.0,
				},
			};
		}
		style
	});

	// Keep the editor at the same position in the widget tree across resizes.
	let mut field = column![editor].width(Fill);
	if overflows {
		let see_more = button(text("See more").size(size - 1.0).center().width(Fill))
			.width(Fill)
			.padding([5, 8])
			.on_press(Message::Event(EventMessage::DescriptionOpen(id.to_owned())))
			.style(|theme: &Theme, status| {
				let palette = theme.extended_palette();
				let background = match status {
					button::Status::Hovered => palette.background.weak.color,
					button::Status::Pressed => palette.background.strong.color,
					_ => palette.background.weaker.color,
				};
				button::Style {
					background: Some(background.into()),
					text_color: palette.secondary.base.color,
					border: Border {
						color: Color::TRANSPARENT,
						width: 0.0,
						radius: iced::border::Radius {
							top_left: 0.0,
							top_right: 0.0,
							bottom_right: crate::ui::controls::RADIUS_CONTROL,
							bottom_left: crate::ui::controls::RADIUS_CONTROL,
						},
					},
					..button::Style::default()
				}
			});
		field = field.push(iced::widget::rule::horizontal(1)).push(see_more);
	}
	let field = container(field)
		.clip(overflows)
		.width(Fill)
		.style(move |theme: &Theme| {
			if overflows {
				container::Style {
					background: Some(super::controls::card_color(theme).color.into()),
					border: Border {
						color: super::controls::edge_color(theme),
						width: 1.0,
						radius: super::controls::RADIUS_CONTROL.into(),
					},
					..Default::default()
				}
			} else {
				container::Style::default()
			}
		});

	let mut body = column![crate::ui::controls::field_label("Description", size), field,]
		.spacing(6)
		.width(Fill);
	if let Some(links) = super::links::for_editor(value, size) {
		body = body.push(container(links).id(iced::widget::Id::new("description-links")));
	}
	body.into()
}

pub fn overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let mut description = column![
		text("Description").size(metrics.label() + 6.0),
		super::controls::text_editor_with_history(&state.description_editor, |action| {
			Message::Event(EventMessage::DescriptionEdited(action))
		})
		.placeholder("Add description")
		.size(metrics.label())
		.height((metrics.size.height - 180.0).clamp(80.0, 480.0)),
	]
	.spacing(12);
	if let Some(links) = super::links::for_editor(&state.description_editor.text(), metrics.label())
	{
		description = description.push(links);
	}
	let card = container(
		description.push(
			row![
				button("Save description").on_press(Message::Event(EventMessage::DescriptionSave)),
				button("Cancel")
					.on_press(Message::Event(EventMessage::DescriptionClose))
					.style(super::controls::secondary),
			]
			.spacing(8),
		),
	)
	.padding(16)
	.width(Fill)
	.max_width(640)
	.style(super::controls::surface);
	stack![
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				})
		)
		.on_press(Message::Event(EventMessage::DescriptionClose))
		.on_scroll(|_| Message::Ignored),
		container(
			mouse_area(card)
				.on_press(Message::Ignored)
				.on_scroll(|_| Message::Ignored)
		)
		.padding(16)
		.center_x(Fill)
		.center_y(Fill),
	]
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::advanced::renderer::Headless;
	use iced::keyboard::{Key, Modifiers, key::Named};
	use iced::{Event, Renderer, Size, mouse};
	use iced_runtime::{UserInterface, user_interface};

	fn key_press(key: impl Into<Key>, modifiers: Modifiers) -> Event {
		let key = key.into();
		Event::Keyboard(iced::keyboard::Event::KeyPressed {
			key: key.clone(),
			modified_key: key,
			physical_key: iced::keyboard::key::Physical::Unidentified(
				iced::keyboard::key::NativeCode::Unidentified,
			),
			location: iced::keyboard::Location::Standard,
			modifiers,
			repeat: false,
			text: None,
		})
	}

	#[test]
	fn multiline_description_keeps_focus_through_undo_and_redo() {
		let size = Size::new(360.0, 400.0);
		let metrics = Metrics::of(size);
		let mut renderer = iced::futures::executor::block_on(Renderer::new(
			iced::Font::DEFAULT,
			iced::Pixels(16.0),
			Some("tiny-skia"),
		))
		.unwrap();
		let original = "one\ntwo\nthree\nfour\nfive\ncafé";
		let expanded = "one\ntwo\nthree\nfour\nfive\ncafé\n";
		let mut content = editor::Content::with_text(original);
		let mut cache = user_interface::Cache::default();
		let command = Modifiers::COMMAND;
		let press = iced_test::simulator::click().chain([
			key_press(Named::End, command),
			key_press(Named::Enter, Modifiers::empty()),
		]);
		for (events, expected) in [
			(press.collect::<Vec<_>>(), expanded),
			(
				vec![key_press(Key::Character("z".into()), command)],
				original,
			),
			(
				vec![key_press(
					Key::Character("z".into()),
					command | Modifiers::SHIFT,
				)],
				expanded,
			),
			(
				vec![key_press(Key::Character("z".into()), command)],
				original,
			),
			(
				vec![key_press(Key::Character("y".into()), command)],
				expanded,
			),
		] {
			let value = content.text();
			let mut ui = UserInterface::build(
				inline_editor("item", &content, &value, false, &metrics, |action| {
					Message::Event(EventMessage::DescriptionEdited(action))
				}),
				size,
				cache,
				&mut renderer,
			);
			let mut messages = Vec::new();
			let (_, statuses) = ui.update(
				&events,
				mouse::Cursor::Available(iced::Point::new(16.0, 45.0)),
				&mut renderer,
				&mut iced::advanced::clipboard::Null,
				&mut messages,
			);
			assert_eq!(statuses.last(), Some(&iced::event::Status::Captured));
			cache = ui.into_cache();
			for message in messages {
				if let Message::Event(EventMessage::DescriptionEdited(action)) = message {
					content.perform(action);
				}
			}
			assert_eq!(content.text(), expected);
		}
	}

	#[test]
	fn description_links_open_the_full_http_or_https_url() {
		let metrics = Metrics::of(Size::new(360.0, 800.0));
		for url in [
			"http://example.com/notes",
			"https://example.com/notes?q=1&view=full#section",
		] {
			let value = format!("{url}.\nMore notes");
			let content = editor::Content::with_text(&value);
			let mut ui = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(600.0, 300.0),
				inline_editor("item-id", &content, &value, false, &metrics, |_| {
					Message::Ignored
				}),
			);
			let links = ui
				.find(iced::widget::Id::new("description-links"))
				.unwrap()
				.bounds();
			ui.point_at(iced::Point::new(
				links.x + 10.0,
				links.y + links.height * 0.5,
			));
			ui.simulate(iced_test::simulator::click());
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::OpenEventLink(target) if target == url
			)));
		}
	}

	#[test]
	fn see_more_appears_only_past_six_lines_and_opens_popup() {
		let metrics = Metrics::of(Size::new(360.0, 800.0));
		let short = "line 1\nline 2\nline 3";
		let short_content = editor::Content::with_text(short);
		let mut ui_short = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(360.0, 400.0),
			inline_editor("item-id", &short_content, short, false, &metrics, |_| {
				Message::Ignored
			}),
		);
		assert!(ui_short.find("Description").is_ok());
		assert!(ui_short.find("See more").is_err());

		let long = "1\n2\n3\n4\n5\n6\n7";
		let long_content = editor::Content::with_text(long);
		let mut ui_long = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(360.0, 400.0),
			inline_editor("item-id", &long_content, long, false, &metrics, |_| {
				Message::Ignored
			}),
		);
		ui_long.click("See more").unwrap();
		assert!(ui_long.into_messages().any(|message| matches!(
			message,
			Message::Event(EventMessage::DescriptionOpen(id)) if id == "item-id"
		)));
	}
}

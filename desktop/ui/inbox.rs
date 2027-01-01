//! The Inbox tab: tasks waiting to be triaged, and the form that adds one.

use crate::ui::button;
use iced::widget::{Space, column, container, mouse_area, responsive, row, stack, text};
use iced::{Center, Element, Fill};

use super::layout::Metrics;
use super::page_tabs::{self, Icon};
use super::source_icon;
use crate::app::SystemMessage;
use crate::app::{Message, Screen, State};
use crate::calendar::{self, Event};
use crate::inbox::{Action, Capture, Draft};
// Which Tasks list a card is drawn for, so the actions can differ.
use crate::inbox::TaskList as List;
use crate::integrations;

fn msg(action: Action) -> Message {
	Message::Inbox(action)
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Inbox)
}

pub fn overdue<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Overdue)
}

pub fn today<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Today)
}

/// The Triaged tab: tasks confirmed out of the Inbox but not yet scheduled.
pub fn triaged<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	list_view(state, metrics, List::Triaged)
}

/// What belongs in the list on `screen`.
pub(super) fn explanation(screen: Screen) -> Option<&'static str> {
	Some(match screen {
		Screen::Overdue => {
			"Tasks on any list or the calendar that are past their deadline or planned for an earlier day, and not done. This should be empty! Move tasks that you plan to do in inbox, schedule them for later, or move them to the backlog."
		}
		Screen::Inbox => "Tasks waiting to be triaged",
		Screen::Today => "Tasks for today that still need a time slot",
		Screen::Triaged => {
			"Tasks ready to be scheduled. Probably don't need this view, triaged tasks should show in projects and be schedule from there."
		}
		Screen::Backlog => "Google Tasks parked on this list",
		_ => return None,
	})
}

fn list_view<'a>(state: &'a State, metrics: &Metrics, list: List) -> Element<'a, Message> {
	super::task_list::view(state, list.screen(), metrics, |finder| {
		if list != List::Inbox {
			return None;
		}
		let mut body = column![
			text("Invitations")
				.size(metrics.label() + 1.0)
				.style(text::secondary)
		]
		.spacing(metrics.spacing);
		let mut any = false;
		for invitation in &state.inbox.invitations {
			if finder.matches(invitation) {
				any = true;
				body = body.push(invitation_card(state, invitation, metrics));
			}
		}
		any.then(|| body.into())
	})
}

/// An invitation waiting for an answer, which can be given right here. Answering
/// a repeating one answers its whole series, as that's what is listed.
fn invitation_card<'a>(
	state: &'a State,
	event: &'a Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let time_format = state.config.appearance.time_format;
	let mut when = super::calendar::schedule_line(event, time_format);
	if !event.details.recurrence.is_empty() {
		when = format!("Repeats · from {when}");
	}
	let mut card = column![
		button(text(event.title.clone()).size(metrics.label()).width(Fill))
			.padding(0)
			.width(Fill)
			.style(crate::ui::controls::ghost)
			.on_press(msg(Action::OpenInvitation(event.id.clone()))),
		text(when)
			.size(metrics.label() - 1.0)
			.style(text::secondary),
	]
	.spacing(6)
	.width(Fill);
	if !event.details.organizer.is_empty() {
		card = card.push(
			text(format!("From {}", event.details.organizer))
				.size(metrics.label() - 1.0)
				.style(text::secondary),
		);
	}
	container(card.push(super::calendar::reply_buttons(state, event, metrics)))
		.padding(metrics.padding)
		.width(Fill)
		.style(crate::ui::controls::card_surface)
		.into()
}

/// The add something popup, drawn over everything including the tabs.
///
/// The panel, the dock's popover and the main window all show the same
/// [`creation_form`], so every type looks alike wherever it is made. Only
/// what holds the form differs.
pub fn add_something_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(draft) = &state.inbox.draft else {
		return Space::new().into();
	};
	// The preview takes the form's place, with its own way back to it.
	let content = match state.inbox.preview.as_ref() {
		Some(preview) => super::calendar::preview_view(state, preview, metrics),
		None => {
			let metrics = *metrics;
			responsive(move |size| creation_form(state, draft, &metrics, size.width)).into()
		}
	};
	if state.sidebar.is_some() && !state.task_creation_window {
		return content;
	}
	// The card keeps one height whichever type is chosen, so switching types
	// leaves it where it is rather than jumping.
	let card = container(content)
		.width(Fill)
		.height(iced::Length::Fixed(
			(metrics.size.height - 32.0).clamp(80.0, 720.0),
		))
		.max_width(if state.task_creation_window { 440 } else { 420 })
		.style(crate::ui::controls::surface);
	if state.task_creation_window {
		let viewport_height = metrics.size.height;
		let bounds = move |size: iced::Size| {
			Message::System(SystemMessage::TaskPopoverBounds(iced::Rectangle {
				x: 0.0,
				y: (viewport_height - size.height).max(0.0),
				width: size.width,
				height: size.height,
			}))
		};
		return container(
			iced::widget::sensor(card.id("dock-task-card"))
				.key((viewport_height.to_bits(), state.inbox.voice.debug_open))
				.on_show(bounds)
				.on_resize(bounds),
		)
		.width(Fill)
		.height(Fill)
		.align_y(iced::alignment::Vertical::Bottom)
		.into();
	}
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(msg(Action::Cancel))
		.on_scroll(|_| Message::Ignored);
	let foreground = container(
		mouse_area(card)
			.on_press(Message::Ignored)
			.on_scroll(|_| Message::Ignored),
	)
	.padding(16)
	.center_x(Fill)
	.center_y(Fill);
	stack![backdrop, foreground].into()
}

/// One form for every kind of new item: a heading, the ways to fill it in from
/// media, the type selector, the chosen type's fields, and the same actions at
/// the foot. The fields scroll while everything around them stays put.
fn creation_form<'a>(
	state: &'a State,
	draft: &'a Draft,
	metrics: &Metrics,
	width: f32,
) -> Element<'a, Message> {
	use calendar::DraftKind;

	let label = metrics.label();
	let kind = draft.kind.unwrap_or(DraftKind::Task);
	let busy =
		draft.saving || draft.fetching || state.inbox.voice.active() || state.inbox.image.busy;
	let cancel = (!draft.saving).then_some(msg(Action::Cancel));

	let capture = draft.capture;
	let mut title = row![].spacing(8).align_y(Center);
	let title_size = crate::ui::controls::popup_title_size(metrics);
	title = title.push(capture_icon(Capture::Manual, title_size + 4.0));
	// Cancel at the foot closes the form, so the heading has no close of its own.
	let heading = title.push(
		text(Capture::Manual.label())
			.size(title_size)
			.font(iced::Font {
				weight: iced::font::Weight::Bold,
				..iced::Font::DEFAULT
			}),
	);

	let mut form = column![].spacing(metrics.spacing).width(Fill).height(Fill);
	let media_open = state.popup == Some(crate::app::Popup::MediaMenu);
	form = form.push(from_media_button(media_open, busy, metrics));
	if capture != Capture::Manual {
		form = form.push(media_area(state, capture, draft.saving));
	}
	let reviewing = !state.inbox.image.events.is_empty();
	if reviewing {
		form = form.push(crate::image_input::review(state));
	}
	let tabs = [
		("Task", Icon::Task, DraftKind::Task),
		("Event", Icon::Schedule, DraftKind::Event),
		("Time Block", Icon::Timeline, DraftKind::TimeBlock),
		("Habit", Icon::Habit, DraftKind::Habit),
	]
	.map(|(label, icon, value)| page_tabs::Tab {
		label,
		icon,
		active: kind == value,
		dot: false,
		message: (!busy).then(|| msg(Action::KindSelected(value))),
	});
	form = form.push(page_tabs::strip(tabs.into(), width - 2.0 * FORM_SIDE_PAD));
	if kind == DraftKind::Task
		&& let Some(source) = &draft.source
	{
		form = form.push(source_chip(source, draft, metrics));
	}

	let fields = match (&draft.event, kind) {
		(Some(task), DraftKind::Task) => super::timeblocking::fields(state, task, metrics),
		(None, DraftKind::Task) => Space::new().into(),
		_ => draft.entry.as_ref().map_or_else(
			|| Space::new().into(),
			|entry| super::calendar::event_editor(state, entry, metrics),
		),
	};
	form = form.push(crate::ui::controls::scrollable(fields).height(Fill));
	if let Some(error) = draft.error.as_ref()
		&& !reviewing
	{
		form = form.push(draft_error(error, label));
	}

	let add = button(
		text(if draft.saving && !state.inbox.image.adding_all {
			"Adding…"
		} else if draft.fetching {
			"Reading link…"
		} else {
			"Add"
		})
		.size(label)
		.center(),
	)
	.style(crate::ui::controls::primary)
	.on_press_maybe((!busy).then_some(msg(Action::Create)));
	let footer = row![
		view_in_calendar_button(state, metrics),
		Space::new().width(Fill),
		button(text("Cancel").size(label).center())
			.style(crate::ui::controls::secondary)
			.on_press_maybe(cancel),
	]
	.spacing(metrics.spacing)
	.align_y(Center);
	let footer: Element<'_, Message> = match crate::image_input::batch_button(state, label) {
		Some(batch) if metrics.size.width < 320.0 => column![
			footer,
			row![Space::new().width(Fill), batch, add]
				.spacing(metrics.spacing)
				.align_y(Center),
		]
		.spacing(metrics.spacing)
		.into(),
		Some(batch) => footer.push(batch).push(add).into(),
		None => footer.push(add).into(),
	};
	form = form.push(footer);
	// The heading sits apart from the rest, over a rule that runs the card's
	// full width, with room under it before the form begins. The sides and
	// top keep the preview's insets, so moving between them shifts nothing.
	let form = container(form)
		.padding(iced::Padding {
			top: FORM_TOP_PAD,
			right: FORM_SIDE_PAD,
			bottom: 8.0,
			left: FORM_SIDE_PAD,
		})
		.width(Fill)
		.height(Fill);
	let menu = media_open.then(|| media_menu(metrics));
	column![
		container(heading).padding([8, 12]).width(Fill),
		iced::widget::rule::horizontal(1).style(super::footer_divider),
		// Always a stack, so the form keeps its state when the list comes and
		// goes.
		stack![form].push(menu),
	]
	.width(Fill)
	.height(Fill)
	.into()
}

/// The space between the creation form's heading and its first row.
const FORM_TOP_PAD: f32 = 12.0;
const FORM_SIDE_PAD: f32 = 12.0;

/// What was chosen from From media, at work under that button: the recording,
/// the text box or the picture, and a way to put it away.
fn media_area(state: &State, capture: Capture, saving: bool) -> Element<'_, Message> {
	let controls = match capture {
		Capture::Voice => crate::voice::panel(state),
		_ => crate::image_input::panel(state, capture),
	};
	let close = iced::widget::tooltip(
		button(text("×").size(16).center())
			.width(28)
			.height(28)
			.padding(0)
			.style(crate::ui::controls::ghost)
			.on_press_maybe((!saving).then_some(msg(Action::CloseMedia))),
		text("Close").size(12),
		iced::widget::tooltip::Position::Top,
	)
	.style(crate::ui::controls::surface);
	container(row![container(controls).width(Fill), close].spacing(6))
		.id("media-area")
		.width(Fill)
		.padding(8)
		.style(crate::ui::controls::row_surface)
		.into()
}

pub(crate) fn draft_error(error: &crate::inbox::DraftError, size: f32) -> Element<'_, Message> {
	text(&error.message).size(size).style(text::danger).into()
}

/// The picture each way of capturing an item is shown with: the footer's
/// hand for the form itself, or the colored picture of its multimedia source.
pub(crate) fn capture_icon<'a>(capture: Capture, size: f32) -> Element<'a, Message> {
	match capture {
		Capture::Manual => super::footer_icon(super::FooterIcon::Manual, size),
		Capture::Voice => super::layered_icon(zenosyne_core::footer::voice, size),
		Capture::Text => super::layered_icon(zenosyne_core::footer::paste_text, size),
		Capture::Picture => super::layered_icon(zenosyne_core::footer::camera, size),
		Capture::Upload => super::layered_icon(zenosyne_core::footer::upload, size),
	}
}

/// How wide the From media list opens.
const MEDIA_MENU_WIDTH: f32 = 300.0;

/// How tall the From media button is, so its list can open just under it.
fn from_media_height(metrics: &Metrics) -> f32 {
	metrics.label().max(super::FOOTER_ICON) + 12.0
}

/// The button at the top of the creation form that lists the ways to fill it
/// in from voice, text or a picture.
fn from_media_button<'a>(open: bool, busy: bool, metrics: &Metrics) -> Element<'a, Message> {
	use zenosyne_core::footer;
	let content = row![
		super::footer_icon(super::FooterIcon::Multimedia, super::FOOTER_ICON),
		text(footer::FROM_MEDIA_LABEL)
			.size(metrics.label())
			.wrapping(text::Wrapping::None),
	]
	.spacing(6)
	.align_y(Center);
	container(
		button(container(content).center_x(Fill).center_y(Fill))
			.width(Fill)
			.height(Fill)
			.padding([0, 6])
			.style(move |theme: &iced::Theme, status| {
				crate::ui::controls::secondary(theme, super::footer_status(status, open))
			})
			.on_press_maybe((!busy).then_some(Message::Navigation(
				crate::app::NavigationMessage::MediaMenuToggled,
			))),
	)
	.id("from-media")
	.width(Fill)
	.height(from_media_height(metrics))
	.into()
}

/// The list the From media button opens: the ways to take an item in from
/// voice, text or a picture, in a card hanging over the form from that button.
/// Choosing one starts it there.
fn media_menu<'a>(metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(
			crate::app::NavigationMessage::MediaMenuToggled,
		))
		.on_scroll(|_| Message::Ignored);
	let list = multimedia_items(column![].spacing(2).width(Fill), metrics, 10.0);
	let card = container(list)
		.id("media-menu")
		.width(Fill)
		.max_width(MEDIA_MENU_WIDTH)
		.padding(4)
		.style(crate::ui::controls::surface);
	let aligned = container(iced::widget::opaque(card))
		.width(Fill)
		.height(Fill)
		.align_x(iced::alignment::Horizontal::Center)
		.align_y(iced::alignment::Vertical::Top)
		.padding(iced::Padding {
			top: FORM_TOP_PAD + from_media_height(metrics) + 4.0,
			right: 6.0,
			bottom: 0.0,
			left: 6.0,
		});
	stack![dismiss, aligned].into()
}

/// A row in the dock's or the From media list: a picture, then what it does.
fn menu_item<'a>(
	icon: Option<Element<'a, Message>>,
	label: &'static str,
	size: f32,
	indent: f32,
	message: Message,
) -> Element<'a, Message> {
	let mut content = row![].spacing(8).align_y(Center);
	if let Some(icon) = icon {
		content = content.push(icon);
	}
	content = content.push(text(label).size(size).width(Fill));
	button(content)
		.width(Fill)
		.padding(iced::Padding {
			top: 8.0,
			bottom: 8.0,
			left: indent,
			right: 10.0,
		})
		.style(crate::ui::controls::ghost)
		.on_press(message)
		.into()
}

/// The ways to add from multimedia, appended to `list`, each `indent` in
/// from its left edge.
fn multimedia_items<'a>(
	mut list: iced::widget::Column<'a, Message>,
	metrics: &Metrics,
	indent: f32,
) -> iced::widget::Column<'a, Message> {
	let label = metrics.label();
	for capture in Capture::MULTIMEDIA {
		list = list.push(menu_item(
			Some(capture_icon(capture, (label + 6.0).max(super::FOOTER_ICON))),
			capture.label(),
			label,
			indent,
			msg(Action::NewMultimedia(capture)),
		));
	}
	list
}

/// How wide the menu the dock's plus opens is.
const DOCK_MENU_WIDTH: f32 = 260.0;

/// The menu the dock's plus opens beside it, before any form: the plain form,
/// or one of the ways to add from multimedia. Choosing one opens the form in
/// the menu's place, with that way already started.
///
/// It sits at the popover's edge nearest the plus, and reports where it is,
/// so only it takes clicks.
pub(super) fn dock_add_menu<'a>(state: &State, metrics: &Metrics) -> Element<'a, Message> {
	use crate::config::DockSide;
	use zenosyne_core::footer;

	let label = metrics.label();
	let icon_size = label + 6.0;
	let manual = menu_item(
		Some(super::footer_icon(super::FooterIcon::Manual, icon_size)),
		footer::ADD_LABEL,
		label,
		10.0,
		msg(Action::NewTask),
	);
	let heading = container(
		row![
			super::footer_icon(super::FooterIcon::Multimedia, icon_size),
			text(footer::MULTIMEDIA_TIP)
				.size(label)
				.width(Fill)
				.style(|theme: &iced::Theme| text::Style {
					color: Some(theme.extended_palette().background.strong.text),
				}),
		]
		.spacing(8)
		.align_y(Center),
	)
	.padding([8, 10]);
	let divider = container(iced::widget::rule::horizontal(1)).padding([2, 6]);
	// The ways to add from multimedia sit under their heading, their pictures
	// lined up with its words.
	let list = multimedia_items(
		column![manual, divider, heading].spacing(2).width(Fill),
		metrics,
		10.0 + icon_size + 8.0,
	);
	let width = DOCK_MENU_WIDTH.min(metrics.size.width);
	let card = container(list)
		.id("dock-add-menu")
		.width(width)
		.padding(4)
		.style(crate::ui::controls::surface);

	// The plus is at the bottom of a dock down the side, and at the right end
	// of one along the top or bottom of the screen. The popover is pinned
	// beside it, on its left only for a dock on the right.
	let side = state.config.views.dock_side;
	let from_left = side == DockSide::Left;
	let from_top = side == DockSide::Top;
	let viewport = metrics.size;
	let bounds = move |size: iced::Size| {
		Message::System(SystemMessage::TaskPopoverBounds(iced::Rectangle {
			x: if from_left {
				0.0
			} else {
				(viewport.width - size.width).max(0.0)
			},
			y: if from_top {
				0.0
			} else {
				(viewport.height - size.height).max(0.0)
			},
			width: size.width,
			height: size.height,
		}))
	};
	container(
		iced::widget::sensor(card)
			.key((viewport.width.to_bits(), viewport.height.to_bits()))
			.on_show(bounds)
			.on_resize(bounds),
	)
	.width(Fill)
	.height(Fill)
	.align_x(if from_left {
		iced::alignment::Horizontal::Left
	} else {
		iced::alignment::Horizontal::Right
	})
	.align_y(if from_top {
		iced::alignment::Vertical::Top
	} else {
		iced::alignment::Vertical::Bottom
	})
	.into()
}

/// Where a pasted link came from, and a way to stop treating it as one.
fn source_chip<'a>(
	source: &'a integrations::Source,
	draft: &'a Draft,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let mut chip = row![
		source_icon::logo(source.kind, 16.0),
		text(if draft.fetching {
			format!("Reading {} link…", source.kind.name())
		} else {
			format!("From {}", source.kind.name())
		})
		.size(metrics.label())
		.width(Fill),
	]
	.spacing(6)
	.align_y(Center);
	if !draft.saving {
		chip = chip.push(
			button(text("×").size(metrics.label()))
				.padding([0, 6])
				.style(crate::ui::controls::ghost)
				.on_press(msg(Action::ClearSource)),
		);
	}
	chip.into()
}

/// Opens the calendar preview of what the form would create.
pub(crate) fn view_in_calendar_button<'a>(
	state: &'a State,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let busy = state
		.inbox
		.draft
		.as_ref()
		.is_none_or(|draft| draft.saving || draft.fetching)
		|| state.inbox.voice.active()
		|| state.inbox.image.busy;
	button(
		text(calendar::preview::LABEL)
			.size(metrics.label())
			.center(),
	)
	.style(crate::ui::controls::secondary)
	.on_press_maybe((!busy).then_some(msg(Action::Preview(
		crate::inbox::preview::PreviewAction::Open,
	))))
	.into()
}

#[cfg(test)]
mod tests;

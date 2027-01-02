//! The footer: Logs, the switch, More and Add, and the activity log that opens over
//! it.

use super::*;
use iced::widget::column;

/// Height of the bottom footer bar with the rule on top of it, as on the phone.
pub(super) const PANEL_ACTION_HEIGHT: f32 = zenosyne_core::footer::HEIGHT + 1.0;

/// The footer's pictures, and the smallest the From media list's may be.
pub(crate) const FOOTER_ICON: f32 = 23.0;

/// The space around the Logs card, between it and the footer and window edges.
const ACTIVITY_LOG_GAP: f32 = 4.0;

/// The destinations kept inside the More menu.
pub const MORE_LABELS: [&str; 5] = ["Measurements", "Travel", "Brain dump", "Routines", "About"];

/// The same switch as a wide button of the footer.
fn footer_switch<'a>(state: &'a State, room: WideRoom) -> Element<'a, Message> {
	let active = state.current_agenda_or_tasks().is_some();
	let padding = Padding {
		top: 1.0,
		left: 1.0,
		..Padding::ZERO
	};
	let (face, label) = agenda_tasks_face(state, FOOTER_ICON - 1.0, padding);
	let face = container(face).width(AGENDA_TASKS_WIDTH - 4.0).height(Fill);
	let switch = button(container(face).center_x(Fill).height(Fill))
		.width(Fill)
		.height(Fill)
		.padding(0)
		.on_press(Message::Navigation(NavigationMessage::AgendaTasksPressed))
		.style(move |theme: &iced::Theme, status| {
			let mut style = controls::footer_neutral(theme, status);
			if active && status == button::Status::Active {
				let weak = theme.extended_palette().primary.weak;
				style.background = Some(weak.color.into());
				style.text_color = weak.text;
			}
			room.style(theme, style)
		});
	container(
		tooltip(switch, text(label).size(12), tooltip::Position::Top).style(controls::surface),
	)
	.id("panel-agenda-tasks")
	.width(Fill)
	.height(Fill)
	.into()
}

/// The footer's pictures: the logs and the multimedia picture painted in
/// layers of color, and the hand filled in, the way an emoji's is.
#[derive(Clone, Copy)]
pub(super) enum FooterIcon {
	Logs,
	Multimedia,
	Manual,
}

/// The hand of the New button.
struct Hand;

impl iced::widget::canvas::Program<Message> for Hand {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &iced::Theme,
		bounds: iced::Rectangle,
		_cursor: iced::mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		paint_hand(&mut frame, scale, theme.extended_palette().is_dark);
		vec![frame.into_geometry()]
	}
}

/// Draws the hand with its square's top left corner at the frame's origin.
pub(super) fn paint_hand(frame: &mut iced::widget::canvas::Frame, scale: f32, dark: bool) {
	use iced::widget::canvas::{self, LineCap, LineJoin, Path, Stroke};
	let palm = Path::new(|builder| {
		for (index, (x, y)) in footer::outline(footer::MANUAL_PALM).into_iter().enumerate() {
			let point = iced::Point::new(x * scale, y * scale);
			if index == 0 {
				builder.move_to(point);
			} else {
				builder.line_to(point);
			}
		}
		builder.close();
	});
	frame.fill(&palm, footer::MANUAL_FILL);
	let ink = Stroke {
		style: canvas::Style::Solid(footer::manual_color(dark)),
		width: 2.0 * scale,
		line_cap: LineCap::Round,
		line_join: LineJoin::Round,
		..Default::default()
	};
	for shape in footer::MANUAL {
		frame.stroke(&more_menu::path(*shape, scale), ink);
	}
}

/// Draws a picture's layers back to front, each moved as `part` says.
pub(super) fn paint_layers(
	frame: &mut iced::widget::canvas::Frame,
	scale: f32,
	layers: Vec<footer::Layer>,
	part: impl Fn(usize) -> zenosyne_core::motion::icon::Part,
) {
	use iced::widget::canvas::{self, LineCap, LineJoin, Stroke};
	for (index, layer) in layers.into_iter().enumerate() {
		let path = more_menu::path(layer.shape, scale);
		motion::posed(frame, scale, part(index), |frame| match layer.paint {
			footer::Paint::Fill(color) => frame.fill(&path, color),
			footer::Paint::Stroke { color, width } => frame.stroke(
				&path,
				Stroke {
					style: canvas::Style::Solid(color),
					width: width * scale,
					line_cap: LineCap::Round,
					line_join: LineJoin::Round,
					..Default::default()
				},
			),
		});
	}
}

/// A picture painted in layers of color, back to front, in the theme's
/// light or dark colors.
#[derive(Clone, Copy)]
pub(crate) struct Layered(pub footer::Picture);

impl iced::widget::canvas::Program<Message> for Layered {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &iced::Theme,
		bounds: iced::Rectangle,
		_cursor: iced::mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let layers = (self.0)(theme.extended_palette().is_dark);
		paint_layers(&mut frame, scale, layers, |_| {
			zenosyne_core::motion::icon::Part::REST
		});
		vec![frame.into_geometry()]
	}
}

/// A layered picture drawn `size` pixels square.
pub(crate) fn layered_icon<'a>(picture: footer::Picture, size: f32) -> Element<'a, Message> {
	iced::widget::canvas(Layered(picture))
		.width(size)
		.height(size)
		.into()
}

pub(super) fn footer_icon<'a>(icon: FooterIcon, size: f32) -> Element<'a, Message> {
	match icon {
		FooterIcon::Logs => layered_icon(footer::logs, size),
		FooterIcon::Multimedia => layered_icon(footer::multimedia, size),
		FooterIcon::Manual => iced::widget::canvas(Hand).width(size).height(size).into(),
	}
}

pub(super) fn footer_divider(theme: &iced::Theme) -> iced::widget::rule::Style {
	iced::widget::rule::Style {
		color: theme.extended_palette().background.strong.color,
		radius: 0.0.into(),
		fill_mode: iced::widget::rule::FillMode::Full,
		snap: true,
	}
}

/// How much room a wide button of the footer has for what it says.
#[derive(Clone, Copy)]
struct WideRoom {
	width: f32,
	/// A picture and "Logs" need this much. In less, the labels go and only the
	/// pictures are left.
	labels: bool,
	gap: f32,
	pad: f32,
	/// Its [boxes](hold_menu) are open.
	held: bool,
}

impl WideRoom {
	fn new(width: f32) -> Self {
		let compact = width < 90.0;
		Self {
			width,
			labels: width >= 62.0,
			gap: if compact { 4.0 } else { 6.0 },
			pad: if compact { 4.0 } else { 6.0 },
			held: false,
		}
	}

	/// How the button looks. While its boxes stand on it, it is as plain as they
	/// are.
	fn style(self, theme: &iced::Theme, style: button::Style) -> button::Style {
		if self.held {
			controls::footer_neutral(theme, button::Status::Active)
		} else {
			style
		}
	}

	/// Whether a picture and `name` fit beside each other.
	fn fits(self, name: &str) -> bool {
		let letters = name.chars().count() as f32 * NAV_LABEL * 0.62;
		self.labels && FOOTER_ICON + self.gap + letters + 2.0 * self.pad <= self.width
	}
}

/// One of the footer's wide buttons, which does what Settings chose for it.
fn wide_button<'a>(
	state: &'a State,
	nav_metrics: &Metrics,
	slot: Slot,
	width: f32,
) -> Element<'a, Message> {
	let room = WideRoom {
		held: state.popup == Some(Popup::HoldMenu(slot)),
		..WideRoom::new(width)
	};
	match state.config.mobile.wide(slot) {
		Wide::Logs => activity_button(state, room),
		Wide::Toggle => footer_switch(state, room),
		Wide::More => more_button(state, nav_metrics, room),
		Wide::Add => add_button(room),
		Wide::Circle(choice) => choice_button(state, slot, choice, room),
	}
}

fn more_active(state: &State, metrics: &Metrics) -> bool {
	let fit = nav_fit(metrics);
	state.popup == Some(Popup::MoreMenu)
		|| (fit.clock_in_more && state.popup == Some(Popup::Clock))
		|| (fit.life_in_more && state.screen == Screen::Life)
		|| matches!(
			state.screen,
			Screen::Travel
				| Screen::Measurements
				| Screen::BrainDump
				| Screen::Routines
				| Screen::About
		)
}

/// Opens the More drawer of the remaining places in the app.
fn more_button<'a>(state: &'a State, metrics: &Metrics, room: WideRoom) -> Element<'a, Message> {
	let active = more_active(state, metrics);
	let open = state.popup == Some(Popup::MoreMenu);
	let label = room
		.labels
		.then(|| text("More").size(NAV_LABEL).wrapping(text::Wrapping::None));
	let icon = nav_icon::pressed_view(
		nav_icon::Icon::Masonry,
		FOOTER_ICON,
		active,
		state.motion.pressed(Nav::More),
	);
	let content = row![icon]
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			let status = footer_status(status, open);
			let mut style = controls::footer_neutral(theme, status);
			if active && !open && status == button::Status::Active {
				let weak = theme.extended_palette().primary.weak;
				style.background = Some(weak.color.into());
				style.text_color = weak.text;
			}
			room.style(theme, style)
		})
		.on_press(Message::Navigation(NavigationMessage::MoreMenuToggled));
	wide_tip(button, "More".to_owned()).id("nav-more").into()
}

/// Opens the add form.
fn add_button<'a>(room: WideRoom) -> Element<'a, Message> {
	let label = room.labels.then(|| {
		text(footer::ADD_LABEL)
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
	});
	let content = row![footer_icon(FooterIcon::Manual, FOOTER_ICON)]
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			room.style(theme, controls::footer_neutral(theme, status))
		})
		.on_press(Message::Inbox(crate::inbox::Action::NewTask));
	wide_tip(button, footer::ADD_LABEL.to_owned())
		.id("panel-add-task")
		.into()
}

/// A page that has nothing on it yet but its title.
pub(super) fn unfinished<'a>(page: Page, metrics: &Metrics) -> Element<'a, Message> {
	// It has no days yet, so what it shows is always today's.
	let today = crate::clock::now().date_naive();
	column![
		super::controls::place_title(page, page.day_title(today, today), None, metrics),
		container(text("placeholder")).center(Fill),
	]
	.padding(metrics.padding)
	.into()
}

/// Does what a circle of the quick menus could. A page that is only on the phone
/// is dimmed.
fn choice_button<'a>(
	state: &State,
	slot: Slot,
	choice: Choice,
	room: WideRoom,
) -> Element<'a, Message> {
	let pressed = match choice {
		Choice::Open(page) => state.motion.pressed(Nav::of(page)),
		Choice::Add(_) => None,
	};
	let face = quick_menu::Face::of(choice, &state.config.calendar).pressed(pressed);
	let picture = iced::widget::canvas(face)
		.width(FOOTER_ICON)
		.height(FOOTER_ICON);
	let label = room.fits(choice.name()).then(|| {
		text(choice.name())
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
	});
	let content = row![picture]
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let current = quick_menu::is_current(state, choice);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			let mut style = controls::footer_neutral(theme, status);
			if current && status == button::Status::Active {
				let weak = theme.extended_palette().primary.weak;
				style.background = Some(weak.color.into());
				style.text_color = weak.text;
			}
			room.style(theme, style)
		})
		.on_press_maybe(quick_menu::message(choice).map(Message::Navigation));
	wide_tip(button, quick_menu::caption(choice))
		.id(format!("panel-wide-{}", slot.slug()))
		.into()
}

fn wide_face<'a>(
	content: impl Into<Element<'a, Message>>,
	room: WideRoom,
) -> button::Button<'a, Message> {
	button(
		container(content)
			.clip(true)
			.width(Fill)
			.height(Fill)
			.center_x(Fill)
			.center_y(Fill),
	)
	.width(Fill)
	.height(Fill)
	.padding(Padding::from([0.0, room.pad]))
}

fn wide_tip<'a>(
	button: button::Button<'a, Message>,
	tip: String,
) -> iced::widget::Container<'a, Message> {
	container(tooltip(button, text(tip).size(12), tooltip::Position::Top).style(controls::surface))
		.width(Fill)
		.height(Fill)
}

/// The bottom action bar, laid out as the phone's is, in thirds: three wide
/// buttons, usually background activity / Logs, the switch between the task lists
/// and the timeline, and More. A [quick menu](quick_menu)'s
/// button stands where each two meet. Its words are the size of the navigation's,
/// and its pictures nearly fill the bar's height.
pub(super) fn panel_footer<'a>(
	state: &'a State,
	nav_metrics: &Metrics,
	width: Length,
	available_width: f32,
) -> Element<'a, Message> {
	let space = quick_menu::space(available_width);
	// What is left of an outer third beside half a button, and of the middle one
	// between two halves.
	let third = available_width / 3.0 - space / 2.0;
	let [left, middle, right] = Slot::ALL.map(|slot| {
		let room = match slot {
			Slot::Middle => third - space / 2.0,
			Slot::Left | Slot::Right => third,
		};
		wide_button(state, nav_metrics, slot, room)
	});
	// Where a quick menu's button stands.
	let standing = || {
		container(Space::new())
			.width(space)
			.height(Fill)
			.style(|theme: &iced::Theme| container::Style {
				background: Some(controls::card_color(theme).color.into()),
				..Default::default()
			})
	};
	let buttons = row![
		container(left).width(third).height(Fill),
		standing(),
		middle,
		standing(),
		container(right).width(third).height(Fill),
	]
	.spacing(0)
	.width(Fill)
	.height(Fill)
	.align_y(Alignment::Center);

	let footer = container(
		column![
			iced::widget::rule::horizontal(1).style(footer_divider),
			buttons,
		]
		.spacing(0)
		.width(Fill)
		.height(Fill),
	)
	.id("panel-footer")
	.width(width)
	.height(PANEL_ACTION_HEIGHT)
	.style(|theme: &iced::Theme| container::Style {
		shadow: controls::elevated(theme, look::BAR.upward()),
		..Default::default()
	});
	// A stack draws what is not at its bottom over everything before it. The
	// page scrolls in a layer of its own, which would cover the shadow.
	iced::widget::stack![
		Space::new().width(width).height(PANEL_ACTION_HEIGHT),
		footer
	]
	.into()
}

/// A footer button whose popup is open stays drawn pressed, so it is plain
/// which button the card above belongs to.
pub(super) fn footer_status(
	status: crate::ui::button::Status,
	open: bool,
) -> crate::ui::button::Status {
	use crate::ui::button::Status;
	if open && status != Status::Disabled {
		Status::Pressed
	} else {
		status
	}
}

/// Usually the foot of the panel's left side: what is happening in the
/// background, or "Logs" when nothing is. It opens the log either way, as its tooltip
/// says. A failure left unread tints the button until that press.
/// Without room for both, a label that says more than "Logs" stands alone.
fn activity_button<'a>(state: &State, room: WideRoom) -> Element<'a, Message> {
	let unseen = state.activity.unseen_failure;
	let open = state.activity.open;
	// The longest thing it says, "Retrying...", with its picture.
	let roomy = room.width >= 97.0;
	let label = room.labels.then(|| {
		text(state.activity.label().to_owned())
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
	});
	let picture = roomy || !room.labels || state.activity.label() == footer::LOGS_LABEL;
	let content = row![]
		.push(picture.then(|| footer_icon(FooterIcon::Logs, FOOTER_ICON)))
		.push(label)
		.spacing(room.gap)
		.align_y(Alignment::Center);
	let button = wide_face(content, room)
		.style(move |theme: &iced::Theme, status| {
			let status = footer_status(status, open);
			let style = if unseen {
				controls::footer_alert(theme, status)
			} else {
				controls::footer_neutral(theme, status)
			};
			room.style(theme, style)
		})
		.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	wide_tip(button, footer::LOGS_TIP.to_owned())
		.id("activity-status")
		.into()
}

/// The space either side of a log entry's time, inside its copy button.
const LOG_TIME_PAD: f32 = 3.0;

/// The log of background work, in a card floating just above the foot of the
/// panel, inset from its edges, so its rounded corners and border never land
/// on the footer's rule or the window's edge.
pub(super) fn activity_log<'a>(
	state: &'a State,
	metrics: &Metrics,
	footer_width: f32,
) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	let time_format = state.config.appearance.time_format;
	let time_size = metrics.label() - 1.0;
	let times: Vec<String> = state
		.activity
		.log()
		.map(|entry| crate::calendar::time_format::clock(entry.at, time_format))
		.collect();
	// The times are right-aligned in a column as wide as the widest, so
	// "4p" and "10:46p" end at the same place and every entry's text starts
	// at the same place.
	let time_width = times
		.iter()
		.collect::<std::collections::BTreeSet<_>>()
		.into_iter()
		.map(|time| calendar::text_width_of(time, time_size).ceil())
		.fold(0.0, f32::max);

	let mut entries = column![].spacing(6.0).width(Fill);
	let mut empty = true;
	for (entry, time) in state.activity.log().zip(times) {
		empty = false;
		let what = if entry.repeats > 1 {
			format!("{} (×{})", entry.text, entry.repeats)
		} else {
			entry.text.clone()
		};
		let what = text(what).size(metrics.label()).width(Fill);
		let what = if entry.failed {
			what.style(text::danger)
		} else {
			what
		};
		// The time fills in under the pointer and copies the entry, so an
		// error can be pasted into a report.
		let time = button(
			text(time)
				.size(time_size)
				.style(text::secondary)
				.wrapping(text::Wrapping::None)
				.align_x(iced::alignment::Horizontal::Right)
				.width(Fill),
		)
		.width(time_width + 2.0 * LOG_TIME_PAD)
		.padding([0.0, LOG_TIME_PAD])
		.style(crate::ui::controls::bare)
		.on_press(Message::Navigation(
			NavigationMessage::ActivityLogEntryCopied(entry.text.clone()),
		));
		entries = entries.push(row![time, what].spacing(5.0));
	}
	if empty {
		entries = entries.push(
			text("Nothing has happened yet.")
				.size(metrics.label())
				.style(text::secondary),
		);
	}

	let inset = 10.0;
	let panel = column![
		crate::ui::controls::inset_right(
			text("Logs").size(metrics.label() + 2.0).font(iced::Font {
				weight: iced::font::Weight::Bold,
				..iced::Font::DEFAULT
			}),
			inset
		),
		container(
			crate::ui::controls::scroll_pane(entries, Padding::ZERO.right(inset)).width(Fill)
		)
		.max_height((metrics.size.height * 0.6).max(120.0)),
	]
	.spacing(8.0)
	.width(Fill);

	let card = container(panel)
		.id("activity-log")
		.width(Fill)
		.padding(crate::ui::controls::edge_padding(inset))
		.style(crate::ui::controls::surface);

	let aligned = column![
		Space::new().height(Fill),
		container(iced::widget::opaque(card))
			.padding(Padding {
				bottom: PANEL_ACTION_HEIGHT + ACTIVITY_LOG_GAP,
				left: ACTIVITY_LOG_GAP,
				right: ACTIVITY_LOG_GAP,
				..Default::default()
			})
			.width(footer_width),
	]
	.width(Fill)
	.height(Fill);

	let layers: Vec<Element<'a, Message>> = vec![dismiss.into(), aligned.into()];
	iced::widget::stack(layers).into()
}

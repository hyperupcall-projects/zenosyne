//! The navigation along the top: Agenda and Tasks, Plan with its menu of views, and
//! the buttons after them.

use super::*;
use iced::widget::column;

/// The Plan button names the overview currently selected.
pub fn plan_view_label(state: &State) -> &'static str {
	planning_layout(state.plan_view).label()
}

const PLANNING_VIEWS: [CalendarView; 5] = [
	CalendarView::Day,
	CalendarView::Week,
	CalendarView::TwoWeek,
	CalendarView::Month,
	CalendarView::Schedule,
];

fn planning_layout(view: CalendarView) -> PlanLayout {
	match view {
		CalendarView::Day => PlanLayout::MultiDay,
		CalendarView::Week => PlanLayout::Week,
		CalendarView::TwoWeek => PlanLayout::TwoWeeks,
		CalendarView::Month => PlanLayout::Month,
		CalendarView::Schedule => PlanLayout::AgendaList,
	}
}

/// The tabs of the task lists.
pub const TASKS_LABELS: [&str; 4] = ["Unfinished", "Inbox", "Today", "Backlog"];

/// A little breathing room between the menu and the top of the window.
const TAB_TOP_MARGIN: f32 = 4.0;

/// Inset from the left and right edges of the navigation card.
const TAB_SIDE_MARGIN: f32 = 6.0;

/// The least space between the left and right groups of the bar.
const TAB_GROUP_GAP: f32 = 8.0;

pub(super) const NAV_LABEL: f32 = 13.0;

const NAV_TAB_HEIGHT: f32 = 30.0;

const NAV_ICON: f32 = 22.0;

pub(super) const AGENDA_TASKS_WIDTH: f32 = 36.0;

const NAV_CAPTION_GAP: f32 = 4.0;

const PLAN_MENU_GAP: f32 = NAV_CAPTION_GAP + 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct CalendarNavSize {
	icon: f32,
	arrow: f32,
	gap: f32,
}

impl CalendarNavSize {
	const STANDARD: Self = Self {
		icon: NAV_TAB_HEIGHT,
		arrow: 24.0,
		gap: 3.0,
	};
	const TIGHT: Self = Self {
		icon: 24.0,
		arrow: 18.0,
		gap: 1.0,
	};

	fn icon_row_width(self) -> f32 {
		AGENDA_TASKS_WIDTH + self.icon + self.gap + self.arrow + 1.0
	}

	fn button_width(self, label: &str, show_label: bool, metrics: &Metrics) -> f32 {
		if show_label {
			NAV_ICON + NAV_CAPTION_GAP + tab_width(label, metrics)
		} else {
			self.icon
		}
	}
}

/// Drops Plan's label before moving tools into More. At the tightest widths
/// Plan opens its menu directly instead of using a split button.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct NavFit {
	plan_label: bool,
	pub(super) clock_in_more: bool,
	pub(super) life_in_more: bool,
	folded: bool,
	calendar_size: CalendarNavSize,
}

pub(super) fn nav_fit(metrics: &Metrics) -> NavFit {
	let side = tab_height(metrics);
	let gap = icon_gap(metrics);
	let right = 3.0 * side + 2.0 * gap;
	let chrome = TAB_GROUP_GAP + 2.0 * TAB_SIDE_MARGIN;
	let standard = CalendarNavSize::STANDARD;
	let room = metrics.size.width - (standard.icon_row_width() + chrome + right);
	let plan_width = PlanLayout::ALL
		.map(|view| standard.button_width(view.label(), true, metrics))
		.into_iter()
		.fold(side, f32::max)
		- side;
	let room_with_one_tool = metrics.size.width - (chrome + side);
	let calendar_size = if room_with_one_tool < standard.icon_row_width() {
		CalendarNavSize::TIGHT
	} else {
		standard
	};
	NavFit {
		plan_label: room >= plan_width,
		clock_in_more: room < 0.0,
		life_in_more: room < -(side + gap),
		folded: room_with_one_tool < calendar_size.icon_row_width(),
		calendar_size,
	}
}

/// Space to each side of a tab's label.
fn tab_pad(_metrics: &Metrics) -> f32 {
	4.0
}

/// Space between neighbouring tabs.
fn tab_gap(_metrics: &Metrics) -> f32 {
	3.0
}

/// Space between the icons at the right of the bar.
fn icon_gap(metrics: &Metrics) -> f32 {
	if metrics.size.width < 200.0 {
		1.0
	} else {
		tab_gap(metrics)
	}
}

/// The width a tab labelled `label` takes.
fn tab_width(label: &str, metrics: &Metrics) -> f32 {
	calendar::text_width_of(label, NAV_LABEL) + 2.0 * tab_pad(metrics)
}

/// The tabs of the task lists, shown beneath the bar. In a planning overview
/// they lead with the schedule that the lists plan for.
fn task_tabs(state: &State) -> Option<Vec<page_tabs::Tab>> {
	use page_tabs::Icon;

	let planning = state.range_view_active();
	if !planning && !state.screen.is_task_list() {
		return None;
	}
	let schedule = planning.then_some((
		"Schedule",
		Icon::Schedule,
		PlanTab::Schedule,
		Screen::Calendar,
	));
	let [unfinished, inbox, today, backlog] = TASKS_LABELS;
	let lists = [
		(
			unfinished,
			Icon::Unfinished,
			PlanTab::Overdue,
			Screen::Overdue,
		),
		(inbox, Icon::Inbox, PlanTab::Inbox, Screen::Inbox),
		(today, Icon::Today, PlanTab::Today, Screen::Today),
		(backlog, Icon::Backlog, PlanTab::Backlog, Screen::Backlog),
	];
	Some(
		schedule
			.into_iter()
			.chain(lists)
			.map(|(label, icon, target, screen)| page_tabs::Tab {
				label,
				icon,
				active: state.screen == screen,
				dot: false,
				message: Some(Message::Navigation(NavigationMessage::PlanTabSelected(
					target,
				))),
			})
			.collect(),
	)
}

/// The info symbol after the task tabs, explaining the list on show.
fn task_tabs_info(state: &State) -> page_tabs::Trailing<'static> {
	inbox::explanation(state.screen)
		.filter(|_| state.screen != Screen::Triaged)
		.map_or(page_tabs::Trailing::Nothing, page_tabs::Trailing::Info)
}

const TASKS_TITLE: &str = "Tasks";

/// The Agenda/Tasks switch and Plan on the left, with the tools on the right.
///
/// The task lists show their title and tabs beneath the main row.
pub(crate) fn tabs<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let fit = nav_fit(metrics);

	let left = row![
		agenda_tasks_switch(state, metrics),
		plan_button(state, metrics, fit)
	]
	.spacing(fit.calendar_size.gap)
	.align_y(Center);
	let mut tools = row![].spacing(icon_gap(metrics));
	if !fit.clock_in_more {
		tools = tools.push(icon_tab(
			nav_icon::Icon::Clock(timekeeping::sweep(state)),
			Item::Clock.label(),
			"nav-clock",
			state.motion.pressed(Nav::Clock),
			state.popup == Some(Popup::Clock),
			Message::Navigation(NavigationMessage::ClockToggled),
			tab_height(metrics),
		));
	}
	if !fit.life_in_more {
		tools = tools.push(icon_tab(
			nav_icon::Icon::Tree(state.motion.tree),
			"Life",
			"nav-life",
			state.motion.pressed(Nav::Life),
			state.screen == Screen::Life,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life)),
			tab_height(metrics),
		));
	}
	let settings = icon_tab(
		nav_icon::Icon::Settings,
		"Settings",
		"nav-settings",
		state.motion.pressed(Nav::Settings),
		state.screen == Screen::Settings,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Settings)),
		tab_height(metrics),
	);

	let bar = container(
		row![container(left).width(Fill), tools.push(settings),]
			.spacing(TAB_GROUP_GAP)
			.align_y(Center),
	)
	.padding(Padding {
		left: TAB_SIDE_MARGIN,
		right: TAB_SIDE_MARGIN,
		top: TAB_TOP_MARGIN,
		bottom: 0.0,
	})
	.width(Fill);

	// The navigation is one card pinned to the top of the window, with a
	// dark rule directly beneath it. The planning submenus sit below that
	// rule, on the page rather than in the bar.
	let card = container(bar)
		.padding(Padding {
			bottom: TAB_TOP_MARGIN,
			..Padding::ZERO
		})
		.width(Fill)
		.style(|theme: &iced::Theme| container::Style {
			border: iced::Border::default(),
			shadow: controls::elevated(theme, look::BAR),
			..controls::card_surface(theme)
		});
	let navigation = column![
		card,
		container(iced::widget::rule::horizontal(1).style(footer_divider))
			.id("nav-divider")
			.width(Fill)
	]
	.width(Fill);
	let Some(tabs) = task_tabs(state) else {
		return navigation.into();
	};

	navigation
		.push(
			container(page_tabs::view(
				zenosyne_core::quick_menu::Page::Tasks,
				TASKS_TITLE,
				tabs,
				task_tabs_info(state),
				metrics,
			))
			.id("plan-tabs")
			.width(Fill)
			.padding(Padding {
				left: metrics.padding,
				right: metrics.padding,
				top: TAB_TOP_MARGIN,
				bottom: 0.0,
			}),
		)
		.into()
}

/// Whether Plan is lit: its menu is open, or a planning view is on show.
pub(super) fn plan_active(state: &State) -> bool {
	state.popup == Some(Popup::ViewMenu)
		|| state.range_view_active()
		|| (state.day_plan_active() && state.screen.is_task_list())
}

/// The picture and the name of the switch between the task lists and the
/// timeline, which is at the top left and usually in the footer: the one it
/// was last on, `size` tall, with the other in its corner.
pub(super) fn agenda_tasks_face<'a>(
	state: &'a State,
	size: f32,
	padding: Padding,
) -> (Element<'a, Message>, &'static str) {
	let active = state.current_agenda_or_tasks().is_some();
	let pressed = state.motion.pressed(Nav::AgendaTasks);
	let tasks = state.remembered_agenda_or_tasks().is_task_list();
	let (main, alternate) = if tasks {
		(nav_icon::Icon::Tasks, nav_icon::Icon::Calendar)
	} else {
		(nav_icon::Icon::Calendar, nav_icon::Icon::Tasks)
	};
	let label = match (active, tasks) {
		(true, true) => "Switch to Agenda",
		(true, false) => "Switch to Tasks",
		(false, true) => "Return to Tasks",
		(false, false) => "Return to Agenda",
	};
	let main = container(nav_icon::pressed_view(main, size, false, pressed))
		.width(Fill)
		.height(Fill)
		.padding(padding);
	let badge = container(nav_icon::pressed_view(alternate, 12.0, false, pressed))
		.padding(1)
		.style(|theme| container::Style {
			background: Some(controls::card_color(theme).color.into()),
			border: iced::Border {
				color: controls::nav_edge_color(theme),
				width: 1.0,
				radius: controls::RADIUS_SMALL.into(),
			},
			..Default::default()
		});
	let badge = container(badge)
		.width(Fill)
		.height(Fill)
		.align_x(Alignment::End)
		.align_y(Alignment::End)
		.padding(1);
	(iced::widget::stack![main, badge].into(), label)
}

fn agenda_tasks_switch<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let padding = Padding {
		top: 2.0,
		left: 4.0,
		..Padding::ZERO
	};
	let (face, label) = agenda_tasks_face(state, NAV_ICON, padding);
	let switch = button(face)
		.width(AGENDA_TASKS_WIDTH)
		.height(tab_height(metrics))
		.padding(0)
		.on_press(Message::Navigation(NavigationMessage::AgendaTasksPressed))
		.style(controls::nav_box(state.current_agenda_or_tasks().is_some()));
	nav_target(switch, label, "nav-agenda-tasks", true)
}

/// The Plan control retains the last planning period.
fn plan_button<'a>(state: &'a State, metrics: &Metrics, fit: NavFit) -> Element<'a, Message> {
	let size = fit.calendar_size;
	let show_plan = fit.plan_label;
	let active = plan_active(state);
	let icon = nav_icon::Icon::Plan(planning_layout(state.plan_view));
	if fit.folded {
		return container(icon_tab(
			icon,
			SWITCH_INTERVAL_LABEL,
			"plan-menu-toggle",
			state.motion.pressed(Nav::Plan),
			active,
			Message::Navigation(NavigationMessage::ViewMenuToggled),
			tab_height(metrics),
		))
		.id("plan-switch")
		.into();
	}
	let label = plan_view_label(state);
	let period = button(nav_caption(
		icon,
		state.motion.pressed(Nav::Plan),
		label,
		show_plan,
		active,
	))
	.width(size.button_width(label, show_plan, metrics))
	.height(tab_height(metrics))
	.padding(Padding::from([
		0.0,
		if show_plan { tab_pad(metrics) } else { 0.0 },
	]))
	.on_press(plan_view_message(state.plan_view))
	.style(view_half_style(active));
	container(
		row![
			nav_target(period, label, "nav-plan", !show_plan),
			iced::widget::rule::vertical(1).style(|theme| iced::widget::rule::Style {
				color: controls::nav_edge_color(theme),
				..iced::widget::rule::default(theme)
			}),
			nav_target(
				button(text("▾").size(NAV_LABEL).center())
					.width(size.arrow)
					.height(tab_height(metrics))
					.padding(0)
					.on_press(Message::Navigation(NavigationMessage::ViewMenuToggled))
					.style(view_half_style(active)),
				SWITCH_INTERVAL_LABEL,
				"plan-menu-toggle",
				state.popup != Some(Popup::ViewMenu),
			),
		]
		.height(tab_height(metrics))
		.align_y(Center),
	)
	.id("plan-switch")
	.style(view_button_style(active))
	.into()
}

fn nav_caption<'a>(
	icon: nav_icon::Icon,
	pressed: Option<std::time::Instant>,
	label: &'static str,
	show_label: bool,
	active: bool,
) -> Element<'a, Message> {
	let mut content = row![nav_icon::pressed_view(icon, NAV_ICON, active, pressed)].align_y(Center);
	if show_label {
		content = content
			.spacing(NAV_CAPTION_GAP)
			.push(text(label).size(NAV_LABEL).wrapping(text::Wrapping::None));
	}
	container(content).center_x(Fill).center_y(Fill).into()
}

/// The height of the navigation bar alone, down to and including the rule
/// beneath it.
pub(super) fn nav_bar_height(metrics: &Metrics) -> f32 {
	TAB_TOP_MARGIN + tab_height(metrics) + TAB_TOP_MARGIN + 1.0
}

/// The height `tabs` takes, including the task lists' title and tabs when
/// they are shown.
pub(super) fn tabs_height(state: &State, metrics: &Metrics) -> f32 {
	let tasks = task_tabs(state).map_or(0.0, |tabs| {
		TAB_TOP_MARGIN + page_tabs::height(TASKS_TITLE, &tabs, &task_tabs_info(state), metrics)
	});
	nav_bar_height(metrics) + tasks
}

fn tab_height(_metrics: &Metrics) -> f32 {
	NAV_TAB_HEIGHT
}

/// An icon destination with the same hit area and active style as the tabs.
fn icon_tab<'a>(
	icon: nav_icon::Icon,
	label: &'static str,
	id: &'static str,
	pressed: Option<std::time::Instant>,
	active: bool,
	message: Message,
	width: f32,
) -> Element<'a, Message> {
	let button = button(nav_caption(icon, pressed, label, false, active))
		.width(width)
		.height(NAV_TAB_HEIGHT)
		.padding(0)
		.on_press(message)
		.style(controls::nav_box(active));
	nav_target(button, label, id, true)
}

fn nav_target<'a>(
	button: button::Button<'a, Message>,
	label: &'static str,
	id: &'static str,
	show_tooltip: bool,
) -> Element<'a, Message> {
	let content: Element<'a, Message> = if show_tooltip {
		tooltip(button, text(label).size(12), tooltip::Position::Bottom)
			.style(controls::surface)
			.into()
	} else {
		button.into()
	};
	container(content).id(id).into()
}

/// The shared background, border and shadow behind both halves of the switcher.
fn view_button_style(active: bool) -> impl Fn(&iced::Theme) -> container::Style {
	move |theme: &iced::Theme| {
		let palette = theme.extended_palette();
		let base = if active {
			palette.primary.weak
		} else {
			palette.background.weakest
		};

		container::Style {
			background: Some(base.color.into()),
			text_color: Some(base.text),
			border: iced::Border {
				color: controls::nav_edge_color(theme),
				width: 1.0,
				radius: controls::RADIUS_CONTROL.into(),
			},
			shadow: controls::elevated(
				theme,
				if active {
					look::NAV_ACTIVE
				} else {
					look::BUTTON
				},
			),
			..Default::default()
		}
	}
}

/// A transparent button half that tints when hovered or pressed, so each side
/// of the switcher responds on its own without breaking the shared shape.
fn view_half_style(active: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
	move |theme: &iced::Theme, status: button::Status| {
		let palette = theme.extended_palette();
		let base = if active {
			palette.primary.weak
		} else {
			palette.background.weakest
		};
		let background = match status {
			button::Status::Hovered if active => Some(iced::Color::WHITE.scale_alpha(0.08).into()),
			button::Status::Hovered => Some(iced::Color::BLACK.scale_alpha(0.05).into()),
			button::Status::Pressed => Some(iced::Color::BLACK.scale_alpha(0.10).into()),
			_ => None,
		};

		button::Style {
			background,
			text_color: base.text,
			..Default::default()
		}
	}
}

/// Both halves use the same action for the remembered planning period.
pub(crate) fn plan_view_message(view: CalendarView) -> Message {
	match view {
		CalendarView::Day => Message::Navigation(NavigationMessage::PlanDaySelected),
		CalendarView::Week => Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
		CalendarView::TwoWeek => Message::Calendar(CalendarMessage::CalendarTwoWeekViewSelected),
		CalendarView::Month => Message::Calendar(CalendarMessage::CalendarMonthViewSelected),
		CalendarView::Schedule => Message::Calendar(CalendarMessage::CalendarScheduleViewSelected),
	}
}

/// The Plan menu selects a planning range without toggling it off.
pub(super) fn view_menu<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ViewMenuToggled));

	let mut panel = column![].spacing(2.0).width(Fill);
	for view in PLANNING_VIEWS {
		let selected = state.plan_view == view;
		let layout = planning_layout(view);
		panel = panel.push(
			button(
				row![
					nav_icon::view(nav_icon::Icon::Plan(layout), NAV_ICON, selected),
					text(layout.label())
						.size(metrics.label())
						.wrapping(text::Wrapping::None),
				]
				.spacing(PLAN_MENU_GAP)
				.align_y(Center),
			)
			.width(Fill)
			.padding(button::DEFAULT_PADDING.horizontal(tab_pad(metrics)))
			.on_press(plan_view_message(view))
			.style(controls::top_nav(selected)),
		);
	}

	let fit = nav_fit(metrics);
	let left = TAB_SIDE_MARGIN + AGENDA_TASKS_WIDTH + fit.calendar_size.gap;
	let width = plan_menu_width(metrics).min((metrics.size.width - left).max(1.0));
	let card = container(panel)
		.id("plan-menu")
		.width(Length::Fixed(width))
		.padding(POPUP_PAD)
		.style(crate::ui::controls::surface);

	let top = TAB_TOP_MARGIN + tab_height(metrics);
	let layers: Vec<Element<'a, Message>> = vec![dismiss.into(), below_nav(top, left, card.into())];
	iced::widget::stack(layers).into()
}

/// Width of the Plan menu, including the pictures and padding.
fn plan_menu_width(metrics: &Metrics) -> f32 {
	let longest = PlanLayout::ALL
		.into_iter()
		.map(|view| calendar::text_width_of(view.label(), metrics.label()))
		.fold(0.0_f32, f32::max);
	longest + NAV_ICON + PLAN_MENU_GAP + 2.0 * (POPUP_PAD + tab_pad(metrics))
}

/// Padding inside a navigation popup card.
const POPUP_PAD: f32 = 6.0;

/// Places a popup card `left` pixels from the window edge, `top` pixels down.
fn below_nav<'a>(top: f32, left: f32, card: Element<'a, Message>) -> Element<'a, Message> {
	column![
		Space::new().height(top),
		container(row![iced::widget::opaque(card), Space::new().width(Fill)])
			.padding(Padding {
				left,
				..Default::default()
			})
			.width(Fill),
	]
	.width(Fill)
	.align_x(Alignment::Start)
	.into()
}

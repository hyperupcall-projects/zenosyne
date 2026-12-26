//! The settings tab and the timer-hits-zero menu.

use crate::calendar::first_day::FirstDayOfWeek;
use crate::calendar::time_format::TimeFormat;
use crate::ui::button;
use iced::widget::{column, container, mouse_area, row, text};
use iced::{Center, Element, Fill, Length, Theme};

use crate::app::{CalendarMessage, SettingsMessage};
use crate::app::{LayoutField, Message, SlackMoment, State};
use crate::calendar;
use crate::config;
use crate::integrations::accounts;

use super::controls::with_info;
use super::layout::{Breakpoint, Metrics};
pub(super) use zenosyne_core::alarms::repeat_label;

const SHORTCUTS_INFO: &str = "Global shortcuts. Each action can have several, and any of them triggers it. Combine Ctrl, Alt, Shift or Super with a letter, number or named key (e.g. Space or F2).";
const NOTES_INFO: &str = "To see the same notes on mobile, sync this folder and choose its copy there. Colors and connections use database sync.";
const DOCK_RESERVATION_INFO: &str =
	"Enabling prevents maximized windows from overlapping the dock.";
const PANEL_RESERVATION_INFO: &str =
	"Enabling prevents maximized windows from overlapping the panel.";
const DOCK_FOLLOWS_PANEL_INFO: &str = "Instead of the whole day, the dock shows only the hours the side panel's calendar showed, at its zoom and scroll position.";
const MULTIMONITOR_INFO: &str = "Remembered for each combination of connected displays. A new combination keeps the current choices until you change them. The primary display is the one set in the system's display settings.";
const TRANSITION_INFO: &str = "Customize the app's transition effects for KDE.";
const CALENDAR_ORDER_INFO: &str =
	"Top to bottom sets left to right when events overlap. App-managed task lists are omitted.";
const SLEEP_INFO: &str = "Each row is the night ending on that weekday. Bedtimes later than wake-up are on the preceding evening. Changes apply from today through four weeks ahead.";
const GOOGLE_OAUTH_INFO: &str = "Create a Desktop OAuth client in Google Cloud; enable the Calendar API, Tasks API, and the Gmail API. Allow http://127.0.0.1 as a redirect.";
const TASKS_INFO: &str = "A task cannot leave the Inbox until every required field is filled in.";
const DEFAULT_DURATION_INFO: &str = "How long a task without an estimated time lasts once you give it a time or put it in a time block. Tasks already scheduled keep their length.";
const DISTRACTION_INFO: &str = "\"Distracted\" in a time block asks which of these it was, then records it on that habit. Create habits from the Habits page.";
const SLACK_INFO: &str = "Done through the Zenosyne Slack bridge, which must be running. Connect each workspace with the bridge's private link so it may change your status and notifications. Changes end with the time block, and are undone when the routine ends or Zenosyne closes.";
const GMAIL_INFO: &str = "Use to fetch the title and description of Gmail emails from their URL, and to list contacts under People.";

/// A calendar offered in the default-calendar picker. The name is shown to
/// the user; the id is what gets saved as the default.
#[derive(Clone, PartialEq)]
struct CalendarOption {
	id: String,
	name: String,
}

impl std::fmt::Display for CalendarOption {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "{}", self.name)
	}
}

#[derive(Clone, PartialEq)]
struct NumberOption {
	value: u32,
	label: String,
}

impl std::fmt::Display for NumberOption {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.label)
	}
}

/// Show every value in a dropdown, including in narrow panels.
fn number_dropdown<'a>(
	values: impl IntoIterator<Item = u32>,
	selected: u32,
	label: impl Fn(u32) -> String,
	on_select: impl Fn(u32) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let options: Vec<_> = values
		.into_iter()
		.map(|value| NumberOption {
			value,
			label: label(value),
		})
		.collect();
	let selected = options
		.iter()
		.find(|option| option.value == selected)
		.cloned();
	fitted(
		super::controls::pick_list(options, selected, move |option| on_select(option.value))
			.text_size(metrics.label()),
		metrics,
	)
}

/// A dropdown beside its caption, as wide as its longest option.
///
/// A dropdown draws its choice on one line and wraps whatever does not fit
/// out of sight, under its arrow, so sizing it to the row cut off longer
/// choices. It is kept to half the window so a long option still leaves its
/// caption room. Stacked under its caption, it spans the row like the rest.
fn fitted<'a, T, L, V>(
	select: iced::widget::PickList<'a, T, L, V, Message, iced::Theme, iced::Renderer>,
	metrics: &Metrics,
) -> Element<'a, Message>
where
	T: ToString + PartialEq + Clone + 'a,
	L: std::borrow::Borrow<[T]> + 'a,
	V: std::borrow::Borrow<T> + 'a,
{
	if metrics.breakpoint.is_compact() {
		select.width(Fill).into()
	} else {
		container(select.width(Length::Shrink))
			.max_width(metrics.size.width / 2.0)
			.into()
	}
}

fn days_shown<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	choice(
		"Days in week view",
		config::WeekRange::ALL.to_vec(),
		Some(state.config.calendar.week_range()),
		|range| Message::Settings(SettingsMessage::CalendarWeekRangeChanged(range)),
		metrics,
	)
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	// There is one settings page rather than one per tab: everything is set
	// from the same place.
	let content = column![
		section("Preferences", preferences(state, metrics), metrics),
		section(
			"Desktop preferences",
			desktop_preferences(state, metrics),
			metrics
		),
		section("Calendar", calendar(state, metrics), metrics),
		section(
			"Reminders",
			super::reminders::settings_section(state, metrics),
			metrics
		),
		section_with_info("Tasks", TASKS_INFO, tasks(state, metrics), metrics),
		section("Habits", habits(state, metrics), metrics),
		section(
			"Database sync",
			state.sync_server.view(
				&state.config.database_sync,
				metrics.label(),
				metrics.spacing,
			),
			metrics
		),
		section_with_info(
			"Notes",
			NOTES_INFO,
			column![
				text("Notes folder").size(metrics.label()),
				super::controls::text_input("~/Documents/Notes", &state.notes.directory_input)
					.on_input(
						|value| Message::Settings(SettingsMessage::NotesDirectoryChanged(value))
					)
					.on_submit(Message::Settings(SettingsMessage::NotesDirectoryApply))
					.size(metrics.label()),
				row![
					crate::ui::controls::quiet_button(text("Choose folder").size(metrics.label()))
						.on_press(Message::Settings(SettingsMessage::NotesDirectoryBrowse)),
					crate::ui::controls::action_button(text("Apply").size(metrics.label()))
						.on_press(Message::Settings(SettingsMessage::NotesDirectoryApply)),
				]
				.spacing(metrics.spacing),
			]
			.spacing(metrics.spacing)
			.into(),
			metrics
		),
		section_with_info("Sleep", SLEEP_INFO, sleep(state, metrics), metrics),
		section(
			"Travel",
			super::travel::settings_section(state, metrics),
			metrics
		),
		section("AI", crate::voice::settings(state, metrics), metrics),
		section(
			"Account integrations",
			integrations(state, metrics),
			metrics
		),
		section_with_info("Slack", SLACK_INFO, slack(state, metrics), metrics),
		section("Application", application(state, metrics), metrics),
	]
	.spacing(metrics.spacing)
	.padding(iced::Padding {
		top: 2.0,
		left: 3.0,
		right: 3.0,
		bottom: 8.0,
	})
	.width(Fill);

	column![
		super::controls::inset_right(
			super::controls::section_heading(
				"Settings",
				None,
				if metrics.breakpoint.is_compact() {
					16.0
				} else {
					21.0
				}
			),
			metrics.padding
		),
		crate::ui::controls::scroll_pane(content, iced::Padding::ZERO.right(metrics.padding))
			.height(Fill)
			.width(Fill),
	]
	.spacing(metrics.spacing)
	.padding(super::controls::edge_padding(metrics.padding))
	.width(Fill)
	.height(Fill)
	.into()
}

fn heading<'a>(label: &'a str, metrics: &Metrics) -> Element<'a, Message> {
	super::controls::section_heading(label, None, heading_size(metrics)).into()
}

/// Section headings sit a step above the bold subsection titles inside them.
fn heading_size(metrics: &Metrics) -> f32 {
	metrics.label() + 3.0
}

fn section<'a>(
	label: &'a str,
	body: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	card(heading(label, metrics), body, metrics)
}

fn section_with_info<'a>(
	label: &'a str,
	info: &'a str,
	body: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	card(
		super::controls::section_heading(label, None, heading_size(metrics))
			.push(super::controls::info_tip(info, metrics.label()))
			.into(),
		body,
		metrics,
	)
}

fn card<'a>(
	heading: Element<'a, Message>,
	body: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	container(column![heading, body].spacing(metrics.spacing))
		.padding(metrics.padding)
		.width(Fill)
		.style(super::controls::card_surface)
		.into()
}

/// A labelled row that stacks vertically once there is no room for two
/// columns, which is what keeps every control reachable at 200px.
///
/// The label is owned rather than borrowed because most callers build it
/// from the value they are showing.
pub(super) fn field<'a>(
	label: impl Into<String>,
	control: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	labelled(text(label.into()).size(metrics.label()), control, metrics)
}

/// A [`field`] whose label carries an info symbol.
pub(super) fn field_with_info<'a>(
	label: impl Into<String>,
	info: &'a str,
	control: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let caption = text(label.into()).size(metrics.label()).width(Fill);
	labelled(with_info(caption, info, metrics.label()), control, metrics)
}

/// A [`field_with_info`] whose caption is already built.
pub(super) fn field_with_caption<'a>(
	caption: Element<'a, Message>,
	info: &'a str,
	control: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	labelled(with_info(caption, info, metrics.label()), control, metrics)
}

fn labelled<'a>(
	caption: impl Into<Element<'a, Message>>,
	control: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let caption = container(caption);

	if metrics.breakpoint.is_compact() {
		column![caption, control].spacing(2.0).width(Fill).into()
	} else {
		row![caption.width(Length::FillPortion(2)), control]
			.spacing(metrics.spacing)
			.align_y(Center)
			.into()
	}
}

/// A chooser that survives a narrow window.
///
/// Dropdown overlays need more width than they have in compact mode, so there
/// the control becomes a button that cycles to the next option on each tap.
pub(super) fn choice<'a, T>(
	label: &'a str,
	options: Vec<T>,
	selected: Option<T>,
	on_select: impl Fn(T) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message>
where
	T: ToString + PartialEq + Clone + 'a,
{
	if metrics.breakpoint.is_compact() {
		let shown = selected
			.as_ref()
			.map(ToString::to_string)
			.unwrap_or_else(|| "-".to_owned());

		let next = next_option(&options, selected.as_ref());

		let control = button(text(shown).size(metrics.label()).center().width(Fill)).width(Fill);

		let control = match next {
			Some(value) => control.on_press(on_select(value)),
			None => control,
		};

		field(
			label,
			control.style(crate::ui::controls::secondary).into(),
			metrics,
		)
	} else {
		field(
			label,
			fitted(
				crate::ui::controls::pick_list(options, selected, on_select)
					.text_size(metrics.label()),
				metrics,
			),
			metrics,
		)
	}
}

/// The option after `selected`, wrapping around at the end.
fn next_option<T: PartialEq + Clone>(options: &[T], selected: Option<&T>) -> Option<T> {
	if options.is_empty() {
		return None;
	}

	let index = selected
		.and_then(|current| options.iter().position(|option| option == current))
		.map_or(0, |index| (index + 1) % options.len());

	options.get(index).cloned()
}

fn preferences<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.calendar;
	container(
		column![
			choice(
				"Time format",
				TimeFormat::ALL.to_vec(),
				Some(state.config.appearance.time_format),
				|v0| Message::Settings(SettingsMessage::TimeFormatSelected(v0)),
				metrics,
			),
			choice(
				"First day of the week",
				FirstDayOfWeek::ALL.to_vec(),
				Some(settings.first_day_of_week),
				|v0| Message::Settings(SettingsMessage::FirstDayOfWeekSelected(v0)),
				metrics,
			),
			days_shown(state, metrics),
			field_with_info(
				"End of day",
				config::CalendarSettings::DAY_END_INFO,
				number_dropdown(
					0..=config::CalendarSettings::MAX_DAY_END_HOUR,
					settings.day_start_hour(),
					|hour| {
						if hour == 0 {
							"Midnight".to_owned()
						} else {
							calendar::time_format::hour(hour, state.config.appearance.time_format)
						}
					},
					|v0| Message::Settings(SettingsMessage::CalendarDayEndChanged(v0)),
					metrics,
				),
				metrics,
			),
			choice(
				"Distance unit",
				config::DistanceUnit::ALL.to_vec(),
				Some(state.config.appearance.distance_unit),
				|unit| Message::Settings(SettingsMessage::DistanceUnitSelected(unit)),
				metrics,
			),
			choice(
				"Weight unit",
				config::WeightUnit::ALL.to_vec(),
				Some(state.config.appearance.weight_unit),
				|unit| Message::Settings(SettingsMessage::WeightUnitSelected(unit)),
				metrics,
			),
			choice(
				"Temperature unit",
				config::TemperatureUnit::ALL.to_vec(),
				Some(state.config.appearance.temperature_unit),
				|unit| Message::Settings(SettingsMessage::TemperatureUnitSelected(unit)),
				metrics,
			),
			choice(
				"Energy unit",
				config::EnergyUnit::ALL.to_vec(),
				Some(state.config.appearance.energy_unit),
				|unit| Message::Settings(SettingsMessage::EnergyUnitSelected(unit)),
				metrics,
			),
			choice(
				"Speed unit",
				config::SpeedUnit::ALL.to_vec(),
				Some(state.config.appearance.speed_unit),
				|unit| Message::Settings(SettingsMessage::SpeedUnitSelected(unit)),
				metrics,
			),
			subsection(
				"Theme",
				column![
					choice(
						"Mode",
						crate::theme::picker_names(&state.catalog),
						Some(crate::theme::selected_name(
							&state.catalog,
							&state.config.appearance.theme,
						)),
						|v0| Message::Settings(SettingsMessage::ThemeSelected(v0)),
						metrics,
					),
					choice(
						"Hue",
						zenosyne_core::theme::calendar::Hue::ALL.to_vec(),
						Some(state.config.appearance.hue),
						|hue| Message::Settings(SettingsMessage::HueSelected(hue)),
						metrics,
					),
					color_tuning(state.config.appearance.calendar_tuning(), metrics),
				]
				.spacing(metrics.spacing)
				.width(Fill)
				.into(),
				metrics,
			),
			container(switch(
				"Animations",
				state.config.appearance.animations,
				|on| Message::Settings(SettingsMessage::AnimationsToggled(on)),
				metrics,
			))
			.width(Fill),
			container(switch(
				"Interface sounds",
				state.config.appearance.interface_sounds,
				|on| Message::Settings(SettingsMessage::InterfaceSoundsToggled(on)),
				metrics,
			))
			.width(Fill),
			container(switch(
				"Dock hour lines",
				state.config.views.dock_hour_lines,
				|v0| Message::Settings(SettingsMessage::DockHourLinesToggled(v0)),
				metrics,
			))
			.id("dock-hour-lines")
			.width(Fill),
		]
		.spacing(metrics.spacing),
	)
	.id("time-format")
	.width(Fill)
	.into()
}

fn desktop_preferences<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	column![
		subsection("Reserve space", reserve_space(state, metrics), metrics),
		subsection_with_info(
			"Desktop transition",
			TRANSITION_INFO,
			windowing(state, metrics),
			metrics
		),
		subsection("Borders", borders(state, metrics), metrics),
		subsection("Dock", dock(state, metrics), metrics),
		subsection("Side panel", panel(state, metrics), metrics),
		subsection(
			"Quick menus",
			super::quick_menu_editor::view(state, metrics),
			metrics
		),
		subsection_with_info(
			"Keyboard shortcuts",
			SHORTCUTS_INFO,
			shortcuts(state, metrics),
			metrics
		),
		subsection_with_info(
			"Multimonitor",
			MULTIMONITOR_INFO,
			multimonitor(state, metrics),
			metrics
		),
		subsection_with_info("Backups", &BACKUPS_INFO, backups(state, metrics), metrics),
	]
	.spacing(metrics.spacing * 2.0)
	.into()
}

/// What the info symbol beside "Backups" says. It names the folder, which is
/// only known at run time.
static BACKUPS_INFO: std::sync::LazyLock<String> =
	std::sync::LazyLock::new(zenosyne_core::backups::info);

fn backups<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	container(switch(
		"Back up the database daily",
		state.config.backups.enabled,
		|on| Message::Settings(SettingsMessage::BackupsToggled(on)),
		metrics,
	))
	.id("backups-enabled")
	.width(Fill)
	.into()
}

fn subsection<'a>(
	label: &'a str,
	body: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	column![subsection_title(label, metrics), body]
		.spacing(metrics.spacing)
		.width(Fill)
		.into()
}

fn subsection_with_info<'a>(
	label: &'a str,
	info: &'a str,
	body: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let title = subsection_title(label, metrics).width(Fill);
	column![with_info(title, info, metrics.label()), body]
		.spacing(metrics.spacing)
		.width(Fill)
		.into()
}

pub(crate) fn subsection_title<'a>(label: &'a str, metrics: &Metrics) -> iced::widget::Text<'a> {
	text(label).size(metrics.label() + 1.0).font(iced::Font {
		weight: iced::font::Weight::Bold,
		..iced::Font::DEFAULT
	})
}

fn reserve_space<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let views = &state.config.views;

	column![
		with_info(
			container(switch(
				"Reserve screen space for the dock",
				views.dock_reserve_space,
				|v0| Message::Settings(SettingsMessage::DockReserveSpaceToggled(v0)),
				metrics,
			))
			.id("dock-reservation")
			.width(Fill),
			DOCK_RESERVATION_INFO,
			metrics.label(),
		),
		with_info(
			container(switch(
				"Reserve screen space for the side panel",
				views.panel_reserve_space,
				|v0| Message::Settings(SettingsMessage::PanelReserveSpaceToggled(v0)),
				metrics,
			))
			.id("panel-reservation")
			.width(Fill),
			PANEL_RESERVATION_INFO,
			metrics.label(),
		),
	]
	.spacing(metrics.spacing)
	.into()
}

fn borders<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let views = &state.config.views;
	column![
		layout_number("Border depth", LayoutField::BorderWidth, state, metrics),
		border_color_input("Border color", views.border_color, state, metrics),
	]
	.spacing(metrics.spacing)
	.into()
}

fn dock<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	column![
		choice(
			"Screen edge",
			crate::config::DockSide::ALL.to_vec(),
			Some(state.config.views.dock_side),
			|v0| Message::Settings(SettingsMessage::DockSideSelected(v0)),
			metrics,
		),
		layout_number(
			"Corner radius",
			LayoutField::DockBorderRadius,
			state,
			metrics
		),
		layout_number("Dock width", LayoutField::DockWidth, state, metrics),
		layout_number("Left margin", LayoutField::DockLeftMargin, state, metrics),
		layout_number("Right margin", LayoutField::DockRightMargin, state, metrics),
		with_info(
			container(switch(
				"Match the side panel's hours",
				state.config.views.dock_follows_panel,
				|v0| Message::Settings(SettingsMessage::DockFollowsPanelToggled(v0)),
				metrics,
			))
			.id("dock-follows-panel")
			.width(Fill),
			DOCK_FOLLOWS_PANEL_INFO,
			metrics.label(),
		),
	]
	.spacing(metrics.spacing)
	.into()
}

/// A choice for "Show dock on" or "Show panel on".
#[derive(Clone, PartialEq)]
struct MonitorOption {
	choice: config::MonitorChoice,
	label: String,
}

impl std::fmt::Display for MonitorOption {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.label)
	}
}

/// "All displays", "Active display", "Primary display", then every monitor
/// connected, then `chosen` if it is a monitor not connected now, so the
/// choice still shows.
fn monitor_options(state: &State, chosen: &config::MonitorChoice) -> Vec<MonitorOption> {
	use config::MonitorChoice;
	let mut options = vec![
		MonitorOption {
			choice: MonitorChoice::All,
			label: "All displays".to_owned(),
		},
		MonitorOption {
			choice: MonitorChoice::Active,
			label: "Active display".to_owned(),
		},
		MonitorOption {
			choice: MonitorChoice::Primary,
			label: "Primary display".to_owned(),
		},
	];
	options.extend(state.monitors.iter().map(|monitor| MonitorOption {
		choice: MonitorChoice::Named(monitor.name.clone()),
		label: monitor.label(),
	}));
	if let MonitorChoice::Named(name) = chosen
		&& !state.monitors.iter().any(|monitor| &monitor.name == name)
	{
		options.push(MonitorOption {
			choice: chosen.clone(),
			label: format!("{name} (not connected)"),
		});
	}
	options
}

fn monitor_choice<'a>(
	label: &'a str,
	chosen: config::MonitorChoice,
	state: &State,
	on_select: fn(config::MonitorChoice) -> SettingsMessage,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let options = monitor_options(state, &chosen);
	let selected = options
		.iter()
		.find(|option| option.choice == chosen)
		.cloned();
	choice(
		label,
		options,
		selected,
		move |option| Message::Settings(on_select(option.choice)),
		metrics,
	)
}

fn multimonitor<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let choices = state.monitor_choices();
	column![
		container(monitor_choice(
			"Show dock on",
			choices.dock,
			state,
			SettingsMessage::DockMonitorSelected,
			metrics,
		))
		.id("dock-monitor")
		.width(Fill),
		container(monitor_choice(
			"Show panel on",
			choices.panel,
			state,
			SettingsMessage::PanelMonitorSelected,
			metrics,
		))
		.id("panel-monitor")
		.width(Fill),
	]
	.spacing(metrics.spacing)
	.into()
}

fn panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	column![
		layout_number("Screen margin", LayoutField::ScreenMargin, state, metrics),
		layout_number(
			"Corner radius",
			LayoutField::PanelBorderRadius,
			state,
			metrics
		),
	]
	.spacing(metrics.spacing)
	.into()
}

fn border_color_input<'a>(
	label: &str,
	current: crate::hex::HexColor,
	state: &'a State,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let shown = state
		.border_color_input
		.clone()
		.unwrap_or_else(|| current.to_string());
	let input = crate::ui::controls::text_input("#RRGGBB", &shown)
		.id("border-color")
		.size(metrics.label())
		.width(Fill)
		.on_input(|input| Message::Settings(SettingsMessage::BorderColorInput(input)))
		.on_submit(Message::Settings(SettingsMessage::BorderColorSubmitted));
	field(label, input.into(), metrics)
}

fn application<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	column![
		crate::ui::controls::action_button(
			text("Full sync").size(metrics.label()).center().width(Fill),
		)
		.width(Fill)
		.on_press(Message::Settings(SettingsMessage::FullSyncRequested)),
		restart(metrics),
		state
			.encryption_password
			.view(metrics.label(), metrics.spacing),
	]
	.spacing(metrics.spacing)
	.into()
}

fn restart<'a>(metrics: &Metrics) -> Element<'a, Message> {
	column![
		crate::ui::controls::action_button(
			text("Restart and load the latest version")
				.size(metrics.label())
				.center()
				.width(Fill),
		)
		.width(Fill)
		.on_press(Message::Settings(SettingsMessage::RestartRequested))
	]
	.spacing(metrics.spacing)
	.into()
}

fn windowing<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let views = &state.config.views;
	let mut section = column![choice(
		"Window animation",
		crate::config::WindowAnimation::ALL.to_vec(),
		Some(views.window_animation),
		|v0| Message::Settings(SettingsMessage::WindowAnimationSelected(v0)),
		metrics,
	)]
	.spacing(metrics.spacing);
	if views.window_animation == crate::config::WindowAnimation::FadeIn {
		section = section.push(layout_number(
			"Fade duration (ms, 0–5000)",
			LayoutField::FadeDuration,
			state,
			metrics,
		));
	}
	section.into()
}

fn layout_number<'a>(
	label: &str,
	kind: LayoutField,
	state: &'a State,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let value = kind.value(state);
	let step = match kind {
		LayoutField::CalendarWidth
		| LayoutField::CalendarWeekWidth
		| LayoutField::CalendarMonthWidth
		| LayoutField::TimeBlockWidth
		| LayoutField::DetailWidth => 10.0,
		LayoutField::ScreenMargin
		| LayoutField::BorderRadius
		| LayoutField::DockBorderRadius
		| LayoutField::PanelBorderRadius
		| LayoutField::DockWidth
		| LayoutField::DockLeftMargin
		| LayoutField::DockRightMargin
		| LayoutField::BorderWidth => 1.0,
		LayoutField::FadeDuration => 10.0,
	};
	let (min, max) = kind.bounds();
	let shown = state
		.view_layout_input
		.as_ref()
		.filter(|(field, _)| *field == kind)
		.map_or_else(|| format!("{value:.0}"), |(_, input)| input.clone());
	let input = crate::ui::controls::text_input("", &shown)
		.id(format!("layout-{kind:?}"))
		.size(metrics.label())
		.on_input(move |input| {
			Message::Settings(SettingsMessage::ViewLayoutInputChanged(kind, input))
		})
		.on_submit(Message::Settings(
			SettingsMessage::ViewLayoutInputSubmitted(kind),
		));
	let stepper = crate::ui::controls::stepper(
		input,
		metrics.label(),
		(value < max).then(|| kind.changed((value + step).min(max))),
		(value > min).then(|| kind.changed((value - step).max(min))),
	);
	// Allow room for four digits between the buttons even in the narrowest
	// two-column settings layout.
	let width = if metrics.breakpoint.is_compact() {
		Fill
	} else {
		Length::Fixed(100.0)
	};
	field(label, container(stepper).width(width).into(), metrics)
}

fn shortcuts<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let mut section = column![].spacing(metrics.spacing);
	for action in crate::panel::Action::ALL {
		section = section.push(shortcut_action(state, action, metrics));
	}
	indent(section.into(), metrics)
}

fn shortcut_action<'a>(
	state: &'a State,
	action: crate::panel::Action,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let editor = &state.shortcut_editors[action.index()];
	let bound = state.config.panel.shortcuts(action);

	let name = row![
		text(action.label()).size(metrics.label()),
		super::controls::info_tip(action.description(), metrics.label()),
	]
	.spacing(4)
	.align_y(Center);
	let mut current = row![name].spacing(6).align_y(Center);

	if bound.is_empty() {
		current = current.push(
			text("No shortcut")
				.size(metrics.label())
				.style(text::secondary),
		);
	}
	for (index, shortcut) in bound.iter().enumerate() {
		current = current.push(shortcut_chip(action, index, shortcut, editor.busy, metrics));
	}

	let mut input =
		crate::ui::controls::text_input("e.g. Super+F", &editor.input).size(metrics.label());
	let mut add = crate::ui::controls::action_button(
		text(if editor.busy { "Applying…" } else { "Add" }).size(metrics.label()),
	);
	if !editor.busy {
		input = input
			.on_input(move |value| {
				Message::Settings(SettingsMessage::ShortcutInputChanged(action, value))
			})
			.on_submit(Message::Settings(SettingsMessage::ShortcutAdded(action)));
		if !editor.input.trim().is_empty() {
			add = add.on_press(Message::Settings(SettingsMessage::ShortcutAdded(action)));
		}
	}
	let adder = row![input, add].spacing(4).align_y(Center);

	// Side by side once there is room, so each action takes a single line.
	let entry: Element<'a, Message> = if metrics.breakpoint == Breakpoint::Wide {
		row![
			current
				.width(Length::FillPortion(3))
				.wrap()
				.vertical_spacing(4),
			adder.width(Length::FillPortion(2)),
		]
		.spacing(metrics.spacing)
		.align_y(Center)
		.into()
	} else {
		column![current.wrap().vertical_spacing(4), adder]
			.spacing(4)
			.into()
	};

	let mut section = column![entry].spacing(4);
	if let Some(result) = &editor.result {
		section = section.push(match result {
			Ok(message) => text(message).size(metrics.label()).style(text::success),
			Err(error) => text(error).size(metrics.label()).style(text::danger),
		});
	}
	section.into()
}

/// A bound shortcut as a pill, with its remove button inside.
fn shortcut_chip<'a>(
	action: crate::panel::Action,
	index: usize,
	shortcut: &'a str,
	busy: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let remove = iced::widget::tooltip(
		button(text("×").size(metrics.label()).center())
			.padding([0, 4])
			.style(crate::ui::controls::ghost)
			.on_press_maybe((!busy).then_some(Message::Settings(
				SettingsMessage::ShortcutRemoved(action, index),
			))),
		text("Remove").size(12),
		iced::widget::tooltip::Position::Bottom,
	)
	.style(crate::ui::controls::surface);

	container(
		row![
			text(display_shortcut(shortcut)).size(metrics.label()),
			remove
		]
		.spacing(2)
		.align_y(Center),
	)
	.padding(iced::Padding {
		top: 1.0,
		right: 2.0,
		bottom: 1.0,
		left: 8.0,
	})
	.style(crate::ui::controls::tag)
	.into()
}

fn display_shortcut(shortcut: &str) -> String {
	shortcut
		.split('+')
		.map(|part| {
			if part.trim().eq_ignore_ascii_case("meta") {
				"Super"
			} else {
				part.trim()
			}
		})
		.collect::<Vec<_>>()
		.join("+")
}

fn calendar_order<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let sources = state.calendar.display_sources(&state.config.calendar);
	let dragging = state.calendar_source_drag.is_some();
	let mut section = column![].spacing(6.0).width(Fill);
	for source in sources {
		let id = source.id.clone();
		let lifted = state
			.calendar_source_drag
			.as_ref()
			.is_some_and(|drag| drag.id == source.id);
		let content = row![
			text("⠿").size(metrics.label() + 2.0).style(text::secondary),
			text(source.name).size(metrics.label()).width(Fill),
		]
		.spacing(8.0)
		.align_y(Center)
		.width(Fill);
		let area = mouse_area(content)
			.on_press(Message::Calendar(CalendarMessage::CalendarSourcePressed(
				id.clone(),
			)))
			.on_enter(Message::Calendar(CalendarMessage::CalendarSourceEntered(
				id.clone(),
			)))
			.on_release(Message::Calendar(CalendarMessage::CalendarSourceDragEnded))
			.interaction(if dragging {
				iced::mouse::Interaction::Grabbing
			} else {
				iced::mouse::Interaction::Grab
			});
		let entry = container(area)
			.padding([8, 10])
			.width(Fill)
			.style(move |theme: &Theme| {
				let mut style = crate::ui::controls::row_surface(theme);
				if lifted {
					style.border.color = theme.extended_palette().primary.base.color;
					style.border.width = 1.0;
				}
				style
			});
		section = section.push(entry);
	}
	indent(section.into(), metrics)
}

fn sleep<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.calendar;
	let time_format = state.config.appearance.time_format;
	let bold = iced::Font {
		weight: iced::font::Weight::Bold,
		..iced::Font::DEFAULT
	};

	// One line per night: "Mon [11:45 p] to [8:00 a]".
	let mut schedule = column![].spacing(4);
	let weekdays = settings.first_day_of_week.weekdays();
	let labels = settings.first_day_of_week.short_labels();
	for (day, label) in weekdays.into_iter().zip(labels) {
		let times = settings.sleep_schedule[day.num_days_from_monday() as usize];
		let time_field = |name: &'static str, bedtime: bool, value: chrono::NaiveTime| {
			let key = format!("sleep-schedule:{day}:{name}");
			let open = crate::ui::controls::clock_state(state, &key);
			crate::ui::controls::plain_clock(
				time_format,
				&value.format("%H:%M").to_string(),
				key,
				open,
				true,
				metrics.label(),
				move |value| {
					Message::Settings(SettingsMessage::SleepTimeChanged(day, bedtime, value))
				},
			)
		};
		schedule = schedule.push(
			row![
				text(label)
					.size(metrics.label())
					.font(bold)
					.width(metrics.label() * 3.0),
				time_field("Bedtime", true, times.bedtime),
				text("to").size(metrics.label()),
				time_field("Wake-up", false, times.wakeup),
			]
			.spacing(metrics.spacing)
			.align_y(Center),
		);
	}

	column![
		schedule,
		subsection_with_info(
			"Sleep alarms",
			super::sleep_alarms::INFO,
			super::sleep_alarms::settings_section(state, metrics),
			metrics,
		),
		subsection_with_info(
			"Sleep automations",
			zenosyne_core::sleep_alarms::AUTOMATIONS_INFO,
			super::sleep_alarms::automation_section(state, metrics),
			metrics,
		),
	]
	.spacing(metrics.spacing * 2.0)
	.into()
}

fn calendar<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	column![
		subsection("Google Calendar", google_calendar(state, metrics), metrics),
		subsection_with_info(
			"Calendar view order",
			CALENDAR_ORDER_INFO,
			calendar_order(state, metrics),
			metrics,
		),
	]
	.spacing(metrics.spacing * 2.0)
	.into()
}

fn google_calendar<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.calendar;
	let connected = state.calendar.is_signed_in();
	let ready = !state.calendar.is_busy();

	let mut section = column![
		field_with_info(
			"OAuth client ID",
			GOOGLE_OAUTH_INFO,
			crate::ui::controls::text_input("Desktop client ID", &settings.client_id)
				.on_input(|v0| Message::Settings(SettingsMessage::GoogleClientIdChanged(v0)))
				.size(metrics.label())
				.into(),
			metrics,
		),
		field(
			"Client secret",
			crate::ui::controls::text_input("optional", &settings.client_secret)
				.on_input(|v0| Message::Settings(SettingsMessage::GoogleClientSecretChanged(v0)))
				.secure(true)
				.size(metrics.label())
				.into(),
			metrics,
		)
	]
	.spacing(metrics.spacing);

	let connect_label = if state.calendar.sync == calendar::SyncState::Connecting {
		"Waiting for Google…"
	} else if connected {
		"Reconnect"
	} else {
		"Connect Google Calendar"
	};
	let connect = button(
		text(connect_label)
			.size(metrics.label())
			.center()
			.width(Fill),
	)
	.width(Fill)
	.style(crate::ui::controls::primary)
	.on_press_maybe(ready.then_some(Message::Settings(SettingsMessage::GoogleConnectRequested)));
	section = if connected {
		let disconnect = button(
			text("Disconnect")
				.size(metrics.label())
				.center()
				.width(Fill),
		)
		.width(Fill)
		.style(crate::ui::controls::secondary)
		.on_press_maybe(ready.then_some(Message::Settings(
			SettingsMessage::GoogleDisconnectRequested,
		)));
		section.push(row![connect, disconnect].spacing(metrics.spacing))
	} else {
		section.push(connect)
	};

	let resync_label = if state.calendar.sync == calendar::SyncState::Syncing {
		"Syncing…"
	} else {
		"Resync calendar and tasks data"
	};
	let mut resync = button(
		text(resync_label)
			.size(metrics.label())
			.center()
			.width(Fill),
	)
	.width(Fill)
	.style(crate::ui::controls::secondary);
	if connected && ready {
		resync = resync.on_press(Message::Calendar(CalendarMessage::CalendarResyncRequested));
	}
	section = section.push(resync);

	// New plain events use regular Google calendars; task lists and the
	// calendar reserved for Zenosyne's own kinds are excluded.
	let options: Vec<calendar::Calendar> = state
		.calendar
		.calendars
		.iter()
		.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(settings))
		.cloned()
		.collect();

	let selected = options
		.iter()
		.find(|calendar| settings.default_calendar.as_deref() == Some(calendar.id.as_str()))
		.cloned();

	let option_map: Vec<CalendarOption> = options
		.iter()
		.map(|calendar| CalendarOption {
			id: calendar.id.clone(),
			name: calendar.name.clone(),
		})
		.collect();

	let selected_option = selected.map(|calendar| CalendarOption {
		id: calendar.id.clone(),
		name: calendar.name.clone(),
	});

	section = section.push(field(
		"Default calendar for new events",
		fitted(
			crate::ui::controls::pick_list(
				option_map,
				selected_option,
				|option: CalendarOption| {
					Message::Settings(SettingsMessage::DefaultCalendarSelected(option.id))
				},
			)
			.text_size(metrics.label()),
			metrics,
		),
		metrics,
	));

	indent(section.into(), metrics)
}

/// Keep a single named default choice, with an empty ID so destinations still
/// find or create the default list when tasks are filed.
fn task_list_options(
	task_lists: &[CalendarOption],
	default_name: &str,
	configured: Option<&str>,
) -> (Vec<CalendarOption>, Option<CalendarOption>) {
	let default = CalendarOption {
		id: String::new(),
		name: default_name.to_owned(),
	};
	let uses_default = configured.is_none_or(str::is_empty)
		|| task_lists
			.iter()
			.any(|list| Some(list.id.as_str()) == configured && list.name == default_name);
	let mut options = vec![default.clone()];
	options.extend(
		task_lists
			.iter()
			.filter(|list| list.name != default_name)
			.cloned(),
	);
	let selected = if uses_default {
		Some(default)
	} else {
		options
			.iter()
			.find(|list| Some(list.id.as_str()) == configured)
			.cloned()
	};
	(options, selected)
}

/// The Google Tasks lists the app files tasks into. Each task list is chosen
/// here: where scheduled tasks, backlog, triaged tasks and new tasks land.
fn google_tasks<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.calendar;
	let task_lists: Vec<CalendarOption> = state
		.calendar
		.calendars
		.iter()
		.filter(|calendar| calendar.is_task_list())
		.map(|calendar| CalendarOption {
			id: calendar.id.clone(),
			name: calendar.name.clone(),
		})
		.collect();

	let mut section = column![].spacing(metrics.spacing);

	let (options, selected) = task_list_options(
		&task_lists,
		crate::config::CalendarSettings::DEFAULT_BACKLOG_LIST,
		settings.backlog_list.as_deref(),
	);
	section = section.push(field(
		"List for backlog tasks",
		fitted(
			crate::ui::controls::pick_list(options, selected, |option: CalendarOption| {
				Message::TimeBlocking(crate::timeblocking::Action::BacklogDestination(
					(!option.id.is_empty()).then_some(option.id),
				))
			})
			.text_size(metrics.label()),
			metrics,
		),
		metrics,
	));

	let (options, selected) = task_list_options(
		&task_lists,
		crate::config::CalendarSettings::DEFAULT_TRIAGED_LIST,
		settings.triaged_list.as_deref(),
	);
	section = section.push(field(
		"List for triaged tasks",
		fitted(
			crate::ui::controls::pick_list(options, selected, |option: CalendarOption| {
				Message::TimeBlocking(crate::timeblocking::Action::TriagedDestination(
					(!option.id.is_empty()).then_some(option.id),
				))
			})
			.text_size(metrics.label()),
			metrics,
		),
		metrics,
	));

	let (options, selected) = task_list_options(
		&task_lists,
		crate::inbox::DEFAULT_LIST,
		settings.inbox_list.as_deref(),
	);
	section = section.push(field(
		"List for new tasks (Inbox)",
		fitted(
			crate::ui::controls::pick_list(options, selected, |option: CalendarOption| {
				Message::Inbox(crate::inbox::Action::List(
					(!option.id.is_empty()).then_some(option.id),
				))
			})
			.text_size(metrics.label()),
			metrics,
		),
		metrics,
	));

	section.into()
}

/// What a task needs before it can leave the Inbox, and the Google Tasks lists
/// tasks are filed into. A task cannot be triaged until every field switched
/// on here has been filled in.
fn tasks<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.calendar;
	let mut section = column![].spacing(metrics.spacing);
	section = section.push(switch(
		"Require an estimated time",
		settings.triage.estimate,
		|required| Message::TimeBlocking(crate::timeblocking::Action::RequireEstimate(required)),
		metrics,
	));
	section = section.push(switch(
		"Require a project",
		settings.triage.project,
		|required| Message::TimeBlocking(crate::timeblocking::Action::RequireProject(required)),
		metrics,
	));
	section = section.push(switch(
		"Require a priority",
		settings.triage.priority,
		|required| Message::TimeBlocking(crate::timeblocking::Action::RequirePriority(required)),
		metrics,
	));
	section = section.push(field_with_info(
		"Default duration",
		DEFAULT_DURATION_INFO,
		number_dropdown(
			config::CalendarSettings::TASK_MINUTES,
			settings.default_task_minutes(),
			|minutes| format!("{minutes} minutes"),
			|minutes| {
				Message::TimeBlocking(crate::timeblocking::Action::DefaultTaskMinutes(minutes))
			},
			metrics,
		),
		metrics,
	));
	indent(
		column![
			section,
			subsection("Google Tasks", google_tasks(state, metrics), metrics),
		]
		.spacing(metrics.spacing * 2.0)
		.into(),
		metrics,
	)
}

/// Habit settings. Distracting habits are the ones a time block's
/// "Distracted" button asks about.
fn habits<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	subsection_with_info(
		"Distracting habits",
		DISTRACTION_INFO,
		distraction_habits(state, metrics),
		metrics,
	)
}

/// The habits a time block's "Distracted" button asks about.
fn distraction_habits<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	use crate::habits::Action;
	let library = &state.habits.library;
	let chosen = library.distraction_habits();
	let mut section = column![].spacing(metrics.spacing);
	for habit in &chosen {
		let remove = button(text("Remove").size(metrics.label()))
			.style(crate::ui::controls::secondary)
			.on_press(Message::Habits(Action::SetDistraction(
				habit.id.clone(),
				false,
			)));
		let name = text(habit.name.as_str()).size(metrics.label());
		let entry: Element<'a, Message> = if metrics.breakpoint.is_compact() {
			column![name, remove].spacing(2.0).width(Fill).into()
		} else {
			row![name.width(Fill), remove]
				.spacing(metrics.spacing)
				.align_y(Center)
				.into()
		};
		section = section.push(entry);
	}
	let available: Vec<CalendarOption> = library
		.habits
		.iter()
		.filter(|habit| !habit.distraction && !habit.archived)
		.map(|habit| CalendarOption {
			id: habit.id.clone(),
			name: habit.name.clone(),
		})
		.collect();
	if !available.is_empty() {
		section = section.push(
			crate::ui::controls::pick_list(available, None::<CalendarOption>, |option| {
				Message::Habits(Action::SetDistraction(option.id, true))
			})
			.placeholder("Add a habit")
			.text_size(metrics.label())
			.width(Fill),
		);
	}
	indent(section.into(), metrics)
}

/// Services a pasted link can come from, and the accounts each one reads as.
fn integrations<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let accounts = &state.accounts;

	let mut section = column![with_info(
		text("Gmail").size(metrics.label()).width(Fill),
		GMAIL_INFO,
		metrics.label(),
	)]
	.spacing(metrics.spacing);

	if accounts.emails.is_empty() {
		section = section.push(
			text("No extra accounts connected")
				.size(metrics.label())
				.style(text::secondary),
		);
	}
	for email in &accounts.emails {
		let remove = button(text("Remove").size(metrics.label()))
			.style(crate::ui::controls::secondary)
			.on_press(Message::Accounts(accounts::Action::Remove(email.clone())));
		let entry: Element<'a, Message> = if metrics.breakpoint.is_compact() {
			column![text(email.as_str()).size(metrics.label()), remove]
				.spacing(2.0)
				.width(Fill)
				.into()
		} else {
			row![
				text(email.as_str()).size(metrics.label()).width(Fill),
				remove
			]
			.spacing(metrics.spacing)
			.align_y(Center)
			.into()
		};
		section = section.push(entry);
	}

	let mut add = button(
		text(if accounts.connecting {
			"Waiting for Google…"
		} else {
			"Add Google account"
		})
		.size(metrics.label())
		.center()
		.width(Fill),
	)
	.width(Fill)
	.style(crate::ui::controls::primary);
	if !accounts.connecting {
		add = add.on_press(Message::Accounts(accounts::Action::Add));
	}
	section = section.push(add);

	indent(section.into(), metrics)
}

/// Checkboxes for the moments a Slack change applies in: either, both or
/// neither can be ticked.
fn slack_moments<'a>(
	label: &'a str,
	when: zenosyne_core::slack::When,
	on_toggle: fn(SlackMoment, bool) -> SettingsMessage,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let mut boxes = column![text(label).size(metrics.label())].spacing(metrics.spacing);
	for moment in SlackMoment::ALL {
		boxes = boxes.push(
			crate::ui::controls::checkbox(moment.get(when))
				.label(moment.label())
				.text_size(metrics.label())
				.on_toggle(move |on| Message::Settings(on_toggle(moment, on))),
		);
	}
	indent(boxes.into(), metrics)
}

fn slack<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	use zenosyne_core::slack::{DEFAULT_STATUS_TEXT, StatusEmoji};
	let settings = &state.config.slack;

	let (selected_emoji, shown_text) = if settings.custom_status {
		(settings.status_emoji, settings.status_text.as_str())
	} else {
		(StatusEmoji::default(), DEFAULT_STATUS_TEXT)
	};
	let at_defaults = selected_emoji == StatusEmoji::default() && shown_text == DEFAULT_STATUS_TEXT;

	let emojis = StatusEmoji::ALL.into_iter().map(|emoji| {
		button(text(emoji.glyph()).size(metrics.label() + 4.0).center())
			.style(if emoji == selected_emoji {
				crate::ui::controls::primary
			} else {
				crate::ui::controls::secondary
			})
			.on_press(Message::Settings(
				SettingsMessage::SlackStatusEmojiSelected(emoji),
			))
			.into()
	});
	let mut reset = crate::ui::controls::quiet_button(text("Reset").size(metrics.label()));
	if !at_defaults {
		reset = reset.on_press(Message::Settings(SettingsMessage::SlackStatusReset));
	}
	let input = crate::ui::controls::text_input(DEFAULT_STATUS_TEXT, shown_text)
		.on_input(|value| Message::Settings(SettingsMessage::SlackStatusTextChanged(value)))
		.size(metrics.label());

	let status = column![
		slack_moments(
			"Change Slack message when",
			settings.status_when,
			SettingsMessage::SlackStatusWhenToggled,
			metrics,
		),
		indent(
			column![
				text("Emoji").size(metrics.label()),
				container(
					iced::widget::Row::with_children(emojis)
						.spacing(metrics.spacing)
						.wrap()
				)
				.id("slack-status-emoji"),
				text("Text").size(metrics.label()),
				input,
				reset,
			]
			.spacing(metrics.spacing)
			.into(),
			metrics,
		),
	]
	.spacing(metrics.spacing);

	column![
		subsection("Status message", status.into(), metrics),
		subsection(
			"Notifications",
			slack_moments(
				"Pause Slack notifications when",
				settings.pause_notifications_when,
				SettingsMessage::SlackPauseNotificationsWhenToggled,
				metrics,
			),
			metrics,
		),
	]
	.spacing(metrics.spacing * 2.0)
	.into()
}

pub(super) fn switch<'a>(
	label: &'a str,
	value: bool,
	on_toggle: impl Fn(bool) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	crate::ui::controls::toggler(value)
		.label(label)
		.text_size(metrics.label())
		.on_toggle(on_toggle)
		.width(Fill)
		.into()
}

/// How far calendar colors move toward the theme: Off, Low, or Medium.
/// The chosen stop is named above the slider.
fn color_tuning<'a>(
	tuning: Option<zenosyne_core::theme::calendar::TuneStrength>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	use zenosyne_core::theme::calendar::TuneStrength;
	field(
		"Color tuning",
		column![
			text(TuneStrength::tuning_label(tuning)).size(metrics.label()),
			crate::ui::controls::slider(
				0..=TuneStrength::TUNING_MAX,
				TuneStrength::tuning_position(tuning),
				|position| {
					Message::Settings(SettingsMessage::ColorTuningSelected(
						TuneStrength::tuning_at(position),
					))
				},
			),
		]
		.spacing(2.0)
		.width(Fill)
		.into(),
		metrics,
	)
}

/// Indents a subsection so the sliders visibly belong to their toggle.
pub(super) fn indent<'a>(content: Element<'a, Message>, metrics: &Metrics) -> Element<'a, Message> {
	container(content)
		.padding(iced::Padding {
			left: if metrics.breakpoint.is_compact() {
				0.0
			} else {
				6.0
			},
			..iced::Padding::ZERO
		})
		.width(Fill)
		.into()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_saved_google_sign_in_can_be_renewed_directly() {
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		state.calendar.connection = calendar::Connection::SignedIn;
		let size = iced::Size::new(420.0, 600.0);
		let metrics = Metrics::of(size);
		let mut ui =
			Simulator::with_size(Settings::default(), size, google_calendar(&state, &metrics));
		ui.click("Reconnect").unwrap();
		assert!(matches!(
			ui.into_messages().next(),
			Some(Message::Settings(SettingsMessage::GoogleConnectRequested))
		));

		state.calendar.sync = calendar::SyncState::Connecting;
		let _ = crate::app::update(
			&mut state,
			Message::Settings(SettingsMessage::GoogleConnected(Err(
				"Google sign-in was cancelled".into(),
			))),
		);
		assert!(state.calendar.is_signed_in());
		assert!(!state.calendar.is_busy());
	}

	#[test]
	fn task_list_defaults_are_selected_once_and_keep_automatic_creation() {
		for default_name in [
			config::CalendarSettings::DEFAULT_BACKLOG_LIST,
			config::CalendarSettings::DEFAULT_TRIAGED_LIST,
			crate::inbox::DEFAULT_LIST,
		] {
			let custom = CalendarOption {
				id: "tasks:custom".into(),
				name: "Personal".into(),
			};
			// The named default remains selectable before Google has created it.
			let (options, selected) =
				task_list_options(std::slice::from_ref(&custom), default_name, None);
			assert_eq!(options.len(), 2);
			let selected = selected.unwrap();
			assert_eq!(selected.name, default_name);
			assert!(selected.id.is_empty(), "default must use find-or-create");

			let lists = vec![
				CalendarOption {
					id: "tasks:default".into(),
					name: default_name.into(),
				},
				custom,
			];
			for configured in [None, Some(""), Some("tasks:default")] {
				let (options, selected) = task_list_options(&lists, default_name, configured);
				assert_eq!(options.len(), 2);
				assert_eq!(
					options
						.iter()
						.filter(|list| list.name == default_name)
						.count(),
					1
				);
				let selected = selected.unwrap();
				assert_eq!(selected.name, default_name);
				assert!(selected.id.is_empty());
			}
			let (_, selected) = task_list_options(&lists, default_name, Some("tasks:custom"));
			assert_eq!(selected.unwrap().id, "tasks:custom");
		}
	}

	#[test]
	fn slack_moments_are_independent_and_status_defaults_can_be_reset() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};
		use zenosyne_core::slack::{DEFAULT_STATUS_TEXT, StatusEmoji};

		let mut state = State::blank();
		let size = iced::Size::new(420.0, 1200.0);
		let metrics = Metrics::of(size);
		{
			let mut ui = Simulator::with_size(Settings::default(), size, slack(&state, &metrics));
			let message = ui.find("Change Slack message when").unwrap().bounds();
			let pause = ui.find("Pause Slack notifications when").unwrap().bounds();
			assert!(message.y < pause.y);
			assert!(
				ui.find("Customize status text and emoji").is_err(),
				"emoji and text stay visible without a customize switch"
			);
			for emoji in StatusEmoji::ALL {
				ui.find(emoji.glyph()).unwrap();
			}
			ui.find(DEFAULT_STATUS_TEXT).unwrap();
			let emoji = ui.find("Emoji").unwrap().bounds();
			let text = ui.find("Text").unwrap().bounds();
			let reset = ui.find("Reset").unwrap().bounds();
			assert!(emoji.y < text.y && text.y < reset.y);
		}

		let send = |state: &mut State, message: SettingsMessage| {
			let _ = app::update(state, Message::Settings(message));
		};
		send(
			&mut state,
			SettingsMessage::SlackStatusWhenToggled(SlackMoment::Routine, true),
		);
		send(
			&mut state,
			SettingsMessage::SlackPauseNotificationsWhenToggled(SlackMoment::TimeBlock, true),
		);
		send(
			&mut state,
			SettingsMessage::SlackPauseNotificationsWhenToggled(SlackMoment::Routine, true),
		);
		let slack_settings = &state.config.slack;
		assert!(!slack_settings.status_when.time_block && slack_settings.status_when.routine);
		assert!(
			slack_settings.pause_notifications_when.time_block
				&& slack_settings.pause_notifications_when.routine
		);
		assert_eq!(
			state.config.slack.status(),
			(StatusEmoji::PersonInLotusPosition, DEFAULT_STATUS_TEXT)
		);

		let mut ui = Simulator::with_size(Settings::default(), size, slack(&state, &metrics));
		ui.click("📚").unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		for message in messages {
			let _ = app::update(&mut state, message);
		}
		assert_eq!(state.config.slack.status_emoji, StatusEmoji::Books);

		send(
			&mut state,
			SettingsMessage::SlackStatusTextChanged("Heads down".into()),
		);
		assert_eq!(
			state.config.slack.status(),
			(StatusEmoji::Books, "Heads down")
		);
		let mut ui = Simulator::with_size(Settings::default(), size, slack(&state, &metrics));
		ui.click("Reset").unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		for message in messages {
			let _ = app::update(&mut state, message);
		}
		assert_eq!(
			state.config.slack.status(),
			(StatusEmoji::PersonInLotusPosition, DEFAULT_STATUS_TEXT)
		);
		assert_eq!(state.config.slack.status_emoji, StatusEmoji::default());
		assert_eq!(state.config.slack.status_text, DEFAULT_STATUS_TEXT);
	}

	#[test]
	fn sleep_settings_live_in_their_own_section() {
		use iced_test::{Simulator, core::Settings};

		let state = State::blank();
		let size = iced::Size::new(420.0, 1200.0);
		let metrics = Metrics::of(size);
		let mut ui = Simulator::with_size(Settings::default(), size, sleep(&state, &metrics));
		// Each night is one line: the weekday, its bedtime and its wake-up.
		let monday = ui.find("Mon").unwrap().bounds();
		let tuesday = ui.find("Tue").unwrap().bounds();
		assert!(monday.y + monday.height <= tuesday.y);
		let alarms = ui.find("Sleep alarms").unwrap().bounds();
		let saturday = ui.find("Sat").unwrap().bounds();
		assert!(
			saturday.y < alarms.y,
			"Sleep alarms comes after the schedule"
		);
		let automations = ui.find("Sleep automations").unwrap().bounds();
		let bedtime = ui.find("Go to bed").unwrap().bounds();
		let wake = ui.find("Wake up").unwrap().bounds();
		assert!(alarms.y < automations.y && automations.y < bedtime.y && bedtime.y < wake.y);
	}

	#[test]
	fn sleep_weekdays_follow_the_preferred_week_start() {
		use iced_test::{Simulator, core::Settings};
		let mut state = State::blank();
		let size = iced::Size::new(420.0, 1400.0);
		let metrics = Metrics::of(size);
		for first in FirstDayOfWeek::ALL {
			state.config.calendar.first_day_of_week = first;
			let mut ui = Simulator::with_size(Settings::default(), size, sleep(&state, &metrics));
			let positions: Vec<_> = first
				.short_labels()
				.into_iter()
				.map(|label| ui.find(label).unwrap().bounds().y)
				.collect();
			assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
		}
	}

	#[test]
	fn settings_sections_keep_calendar_reminders_tasks_and_habits_together() {
		use iced_test::{Simulator, core::Settings};

		let state = State::blank();
		let size = iced::Size::new(420.0, 6000.0);
		let metrics = Metrics::of(size);
		let mut ui = Simulator::with_size(Settings::default(), size, view(&state, &metrics));
		let positions: Vec<_> = [
			"Desktop preferences",
			"Google Calendar",
			"Reminders",
			"Google Tasks",
			"Distracting habits",
			"Database sync",
		]
		.into_iter()
		.map(|label| ui.find(label).unwrap().bounds().y)
		.collect();
		assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
		assert!(ui.find("Habits").is_ok());
		assert!(ui.find("Distraction habits").is_err());
	}

	#[test]
	fn calendar_section_nests_google_calendar_before_calendar_view_order() {
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
		let size = iced::Size::new(420.0, 2400.0);
		let metrics = Metrics::of(size);

		let mut ui = Simulator::with_size(Settings::default(), size, calendar(&state, &metrics));
		let positions: Vec<_> = [
			"Google Calendar",
			"OAuth client ID",
			"Default calendar for new events",
			"Calendar view order",
			"Personal",
		]
		.into_iter()
		.map(|label| ui.find(label).unwrap().bounds().y)
		.collect();
		assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
		assert!(ui.find("Up").is_err(), "no Up button");
		assert!(ui.find("Down").is_err(), "no Down button");
		let grip = ui.find("⠿").unwrap().bounds();
		let personal = ui.find("Personal").unwrap().bounds();
		assert!(grip.x < personal.x, "the grip is on the left");
	}

	#[test]
	fn task_controls_live_in_their_sections() {
		use iced_test::{Simulator, core::Settings};

		let state = State::blank();
		let size = iced::Size::new(420.0, 2400.0);
		let metrics = Metrics::of(size);

		// The default Google Tasks lists are a subsection of Tasks, below the
		// triage requirements.
		let mut ui = Simulator::with_size(Settings::default(), size, tasks(&state, &metrics));
		let positions: Vec<_> = ["Google Tasks", "List for backlog tasks"]
			.into_iter()
			.map(|label| ui.find(label).unwrap().bounds().y)
			.collect();
		assert!(positions[0] > 0.0, "the triage switches come first");
		assert!(positions[0] < positions[1]);
		assert!(ui.find("Default duration").unwrap().bounds().y < positions[0]);

		// The dropdown opens onto every duration, also in a narrow panel.
		for width in [200.0, 420.0] {
			let size = iced::Size::new(width, 2400.0);
			let metrics = Metrics::of(size);
			let mut chosen = Vec::new();
			// Its options are drawn rather than found by their text, so click
			// down the open menu.
			for offset in (12..260).step_by(6) {
				let mut ui =
					Simulator::with_size(Settings::default(), size, tasks(&state, &metrics));
				let label = ui.find("Default duration").unwrap().bounds();
				let y = if metrics.breakpoint.is_compact() {
					label.y + label.height + 14.0
				} else {
					label.center_y()
				};
				for y in [y, y + offset as f32] {
					let position = iced::Point::new(width - 50.0, y);
					ui.point_at(position);
					let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
						position,
					})]);
					let _ = ui.simulate(iced_test::simulator::click());
				}
				for message in ui.into_messages() {
					if let Message::TimeBlocking(crate::timeblocking::Action::DefaultTaskMinutes(
						minutes,
					)) = message
					{
						chosen.push(minutes);
					}
				}
			}
			chosen.dedup();
			assert_eq!(
				chosen,
				config::CalendarSettings::TASK_MINUTES,
				"at {width}px"
			);
		}
	}

	#[test]
	fn distraction_habits_are_listed_added_and_removed_at_every_width() {
		use crate::habits::{Action, Habit};
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		let mut phone = Habit::new("phone", "Check phone");
		phone.distraction = true;
		let mut old = Habit::new("old", "Archived distraction");
		old.distraction = true;
		old.archived = true;
		state.habits.library.habits = vec![phone, old, Habit::new("read", "Read a book")];

		for width in [200.0, 420.0, 900.0] {
			let size = iced::Size::new(width, 900.0);
			let metrics = Metrics::of(size);
			let mut ui = Simulator::with_size(Settings::default(), size, habits(&state, &metrics));
			assert!(ui.find("Distracting habits").is_ok(), "{width}");
			let mut ui = Simulator::with_size(
				Settings::default(),
				size,
				distraction_habits(&state, &metrics),
			);
			assert!(ui.find("Check phone").is_ok(), "{width}");
			assert!(ui.find("Archived distraction").is_err(), "{width}");
			let remove = ui.find("Remove").unwrap().bounds();
			assert!(remove.x + remove.width <= width, "cut off at {width}");
			let _ = ui.click("Remove").unwrap();
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::Habits(Action::SetDistraction(id, false)) if id == "phone"
			)));
		}

		let _ = crate::habits::update(&mut state, Action::SetDistraction("read".into(), true));
		let _ = crate::habits::update(&mut state, Action::SetDistraction("phone".into(), false));
		let names: Vec<_> = state
			.habits
			.library
			.distraction_habits()
			.iter()
			.map(|habit| habit.name.as_str())
			.collect();
		assert_eq!(names, ["Read a book"]);
	}

	#[test]
	fn week_day_choices_show_the_start_day_and_switch_in_a_narrow_panel() {
		use crate::config::WeekRange;
		use iced_test::{Simulator, core::Settings};

		let size = iced::Size::new(200.0, 400.0);
		let metrics = Metrics::of(size);
		for (range, next) in [
			(WeekRange::Seven, WeekRange::Eight),
			(WeekRange::Eight, WeekRange::EightAndYesterday),
			(WeekRange::EightAndYesterday, WeekRange::Seven),
		] {
			let mut state = State::blank();
			state.config.calendar.set_week_range(range);
			let label = range.to_string();
			let mut ui =
				Simulator::with_size(Settings::default(), size, days_shown(&state, &metrics));
			ui.click(label.as_str()).unwrap();
			assert!(ui.into_messages().any(|message| matches!(
				message, Message::Settings(SettingsMessage::CalendarWeekRangeChanged(value)) if value == next
			)));
		}
	}

	#[test]
	fn reservation_switches_are_reachable_and_independent_at_narrow_widths() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};

		for width in [180.0, 420.0] {
			let mut state = State::blank();
			let size = iced::Size::new(width, 400.0);
			let metrics = Metrics::of(size);
			let mut ui =
				Simulator::with_size(Settings::default(), size, reserve_space(&state, &metrics));
			ui.click(iced::widget::Id::from("dock-reservation"))
				.unwrap();
			for message in ui.into_messages() {
				let _ = app::update(&mut state, message);
			}
			assert!(state.config.views.dock_reserve_space);
			assert!(!state.config.views.panel_reserve_space);

			let mut ui =
				Simulator::with_size(Settings::default(), size, reserve_space(&state, &metrics));
			ui.click(iced::widget::Id::from("panel-reservation"))
				.unwrap();
			for message in ui.into_messages() {
				let _ = app::update(&mut state, message);
			}
			assert!(state.config.views.dock_reserve_space);
			assert!(state.config.views.panel_reserve_space);
		}
	}

	#[test]
	fn the_end_of_day_says_what_it_is_for() {
		use iced_test::{Simulator, core::Settings};

		let state = State::blank();
		let size = iced::Size::new(620.0, 800.0);
		let metrics = Metrics::of(size);
		let theme = crate::theme::Catalog::built_in()
			.resolve("Light")
			.theme
			.clone();
		let folder = tempfile::tempdir().unwrap();
		let picture = std::env::var_os("ZENOSYNE_METRICS_PREVIEW").map_or_else(
			|| folder.path().join("settings"),
			|folder| std::path::PathBuf::from(folder).join("settings-day-end"),
		);
		let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
		let closed = folder.path().join("closed");
		assert!(ui.snapshot(&theme).unwrap().matches_hash(&closed).unwrap());
		let label = ui.find("End of day").unwrap().bounds();
		// The symbol is at the end of the label's side of the row.
		ui.point_at(iced::Point::new(
			label.x + label.width + 4.0 + metrics.label() / 2.0,
			label.center_y(),
		));
		let _ = ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
			std::time::Instant::now(),
		))]);
		let opened = ui.snapshot(&theme).unwrap();
		assert!(opened.matches_image(&picture).unwrap());
		assert!(!opened.matches_hash(&closed).unwrap(), "nothing opened");
	}

	#[test]
	fn dock_hour_lines_live_in_preferences() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		let size = iced::Size::new(420.0, 800.0);
		let metrics = Metrics::of(size);

		let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
		ui.click(iced::widget::Id::from("dock-hour-lines")).unwrap();
		for message in ui.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert!(!state.config.views.dock_hour_lines);

		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			desktop_preferences(&state, &metrics),
		);
		assert!(ui.find(iced::widget::Id::from("dock-hour-lines")).is_err());
	}

	#[test]
	fn color_tuning_names_its_stop_and_turning_it_off_keeps_the_strength() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};
		use zenosyne_core::theme::calendar::TuneStrength;

		let mut state = State::blank();
		let size = iced::Size::new(420.0, 800.0);
		let metrics = Metrics::of(size);
		let mut ui = Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
		assert!(ui.find("Color tuning").is_ok());
		assert!(ui.find("Medium").is_ok());
		assert!(ui.find("Tune colors").is_err());
		drop(ui);

		for (tuning, shown) in [
			(Some(TuneStrength::Medium), "Medium"),
			(None, "Off"),
			(Some(TuneStrength::Low), "Low"),
		] {
			let before = state.config.appearance.tune_strength;
			let _ = app::update(
				&mut state,
				Message::Settings(SettingsMessage::ColorTuningSelected(tuning)),
			);
			assert_eq!(state.config.appearance.calendar_tuning(), tuning);
			assert_eq!(
				state.config.appearance.tune_strength,
				tuning.unwrap_or(before)
			);
			let mut ui =
				Simulator::with_size(Settings::default(), size, preferences(&state, &metrics));
			assert!(ui.find(shown).is_ok(), "{shown}");
		}
	}

	#[test]
	fn matching_the_side_panel_is_a_dock_setting() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		let size = iced::Size::new(420.0, 800.0);
		let metrics = Metrics::of(size);
		assert!(!state.config.views.dock_follows_panel);

		let mut ui = Simulator::with_size(Settings::default(), size, dock(&state, &metrics));
		ui.click(iced::widget::Id::from("dock-follows-panel"))
			.unwrap();
		for message in ui.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert!(state.config.views.dock_follows_panel);
	}

	fn two_monitors() -> Vec<crate::monitors::Monitor> {
		use crate::monitors::Monitor;
		vec![
			Monitor {
				name: "eDP-1".into(),
				description: String::new(),
				primary: false,
			},
			Monitor {
				name: "DP-1".into(),
				description: "Dell U2720Q".into(),
				primary: true,
			},
		]
	}

	#[test]
	fn the_dock_and_the_panel_offer_the_same_monitors() {
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		state.monitors = two_monitors();
		let choices = state.monitor_choices();
		for chosen in [choices.dock, choices.panel] {
			let labels: Vec<_> = monitor_options(&state, &chosen)
				.into_iter()
				.map(|option| option.label)
				.collect();
			assert_eq!(
				labels,
				[
					"All displays",
					"Active display",
					"Primary display",
					"eDP-1",
					"DP-1 (Dell U2720Q)"
				]
			);
		}

		let size = iced::Size::new(420.0, 800.0);
		let metrics = Metrics::of(size);
		let mut ui =
			Simulator::with_size(Settings::default(), size, multimonitor(&state, &metrics));
		for label in ["Show dock on", "Show panel on"] {
			assert!(ui.find(label).is_ok(), "missing {label}");
		}
	}

	#[test]
	fn the_dock_and_the_panel_are_each_put_on_a_monitor() {
		use crate::app;
		use crate::config::MonitorChoice::{Active, All, Named, Primary};
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		state.monitors = two_monitors();
		let setup = state.monitor_setup().unwrap();
		// Narrow, each choice is a button that steps through the options.
		let size = iced::Size::new(200.0, 400.0);
		let metrics = Metrics::of(size);
		for (label, on_select) in [
			(
				"Show dock on",
				SettingsMessage::DockMonitorSelected as fn(_) -> _,
			),
			("Show panel on", SettingsMessage::PanelMonitorSelected),
		] {
			for (shown, next) in [
				("Active display", Primary),
				("Primary display", Named("eDP-1".into())),
				("eDP-1", Named("DP-1".into())),
				("DP-1 (Dell U2720Q)", All),
				("All displays", Active),
			] {
				let chosen = if label == "Show dock on" {
					state.monitor_choices().dock
				} else {
					state.monitor_choices().panel
				};
				let control = monitor_choice(label, chosen, &state, on_select, &metrics);
				let mut ui = Simulator::with_size(Settings::default(), size, control);
				ui.click(shown).unwrap();
				for message in ui.into_messages() {
					let _ = app::update(&mut state, message);
				}
				let choices = state.monitor_choices();
				let (changed, other) = if label == "Show dock on" {
					(choices.dock, choices.panel)
				} else {
					(choices.panel, choices.dock)
				};
				assert_eq!(changed, next, "{label} after {shown}");
				// The other stays as it is: at the default for the panel,
				// and back there for the dock once it has been round.
				assert_eq!(other, Active, "{label} after {shown}");
				// Saved for these monitors.
				assert_eq!(
					state.config.views.monitor_setups.get(&setup),
					Some(&state.monitor_choices())
				);
			}
		}
	}

	#[test]
	fn a_chosen_monitor_that_is_unplugged_still_shows() {
		let state = State::blank();
		let labels: Vec<_> = monitor_options(&state, &config::MonitorChoice::Named("DP-3".into()))
			.into_iter()
			.map(|option| option.label)
			.collect();
		assert_eq!(
			labels,
			[
				"All displays",
				"Active display",
				"Primary display",
				"DP-3 (not connected)"
			]
		);
	}

	#[test]
	fn backups_are_turned_on_in_desktop_preferences() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		let size = iced::Size::new(420.0, 800.0);
		let metrics = Metrics::of(size);
		assert!(!state.config.backups.enabled);

		let mut ui = Simulator::with_size(Settings::default(), size, backups(&state, &metrics));
		ui.click(iced::widget::Id::from("backups-enabled")).unwrap();
		for message in ui.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert!(state.config.backups.enabled);
	}

	#[test]
	fn a_shortcut_is_removed_from_its_pill() {
		use crate::panel::Action;
		use iced_test::{Simulator, core::Settings};

		let state = State::blank();
		for width in [180.0, 420.0] {
			let size = iced::Size::new(width, 300.0);
			let metrics = Metrics::of(size);
			let mut ui = Simulator::with_size(
				Settings::default(),
				size,
				shortcut_action(&state, Action::ToggleVisibility, &metrics),
			);
			ui.click("×").unwrap();
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::Settings(SettingsMessage::ShortcutRemoved(
					Action::ToggleVisibility,
					0
				))
			)));
		}
	}

	#[test]
	fn desktop_preferences_keeps_subsections_in_order() {
		use iced_test::{Simulator, core::Settings};

		let state = State::blank();
		let size = iced::Size::new(420.0, 2400.0);
		let metrics = Metrics::of(size);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			desktop_preferences(&state, &metrics),
		);

		let positions: Vec<_> = [
			"Reserve space",
			"Desktop transition",
			"Borders",
			"Dock",
			"Side panel",
			"Quick menus",
			"Keyboard shortcuts",
			"Multimonitor",
			"Backups",
		]
		.into_iter()
		.map(|label| ui.find(label).unwrap().bounds().y)
		.collect();
		assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

		for id in ["dock-reservation", "panel-reservation", "backups-enabled"] {
			assert!(ui.find(iced::widget::Id::from(id)).is_ok(), "missing {id}");
		}
	}

	#[test]
	fn layout_number_buttons_step_and_stop_at_the_limits() {
		use crate::app;
		use iced_test::{Simulator, core::Settings};

		let mut state = State::blank();
		state.config.views.dock_left_margin = Some(10.0);
		state.config.views.dock_right_margin = Some(20.0);
		for (kind, step) in [
			(LayoutField::CalendarWidth, 10.0),
			(LayoutField::CalendarWeekWidth, 10.0),
			(LayoutField::CalendarMonthWidth, 10.0),
			(LayoutField::TimeBlockWidth, 10.0),
			(LayoutField::DetailWidth, 10.0),
			(LayoutField::ScreenMargin, 1.0),
			(LayoutField::DockWidth, 1.0),
			(LayoutField::DockLeftMargin, 1.0),
			(LayoutField::DockRightMargin, 1.0),
			(LayoutField::BorderWidth, 1.0),
		] {
			for width in [180.0, 260.0, 420.0] {
				let size = iced::Size::new(width, 100.0);
				let metrics = Metrics::of(size);
				for delta in [-step, step] {
					let before = kind.value(&state);
					let mut ui = Simulator::with_size(
						Settings::default(),
						size,
						layout_number("Size (px)", kind, &state, &metrics),
					);
					let input = ui
						.find(iced::widget::Id::from(format!("layout-{kind:?}")))
						.unwrap()
						.bounds();
					assert!(
						input.width >= 30.0,
						"number must remain editable at {width}px"
					);
					assert!(input.x >= 0.0 && input.x + input.width <= width);
					let minus = ui.find("−").unwrap().bounds();
					let plus = ui.find("+").unwrap().bounds();
					assert!(minus.x + minus.width <= input.x);
					assert!(input.x + input.width <= plus.x);
					ui.click(if delta > 0.0 { "+" } else { "−" }).unwrap();
					for message in ui.into_messages() {
						let _ = app::update(&mut state, message);
					}
					assert_eq!(kind.value(&state), before + delta);
				}
			}
		}
		for (value, label) in [(0.0, "−"), (30.0, "+")] {
			state.config.views.margin = value;
			let size = iced::Size::new(180.0, 100.0);
			let mut ui = Simulator::with_size(
				Settings::default(),
				size,
				layout_number(
					"Margin",
					LayoutField::ScreenMargin,
					&state,
					&Metrics::of(size),
				),
			);
			ui.click(label).unwrap();
			assert_eq!(ui.into_messages().count(), 0);
		}
	}

	#[test]
	fn the_first_day_of_the_week_defaults_to_sunday_and_persists() {
		use crate::{app, config::Config, theme::Catalog};
		use iced_test::{Simulator, core::Settings};

		let old: Config = toml::from_str("[calendar]\nweekly_day_width = 150\n").unwrap();
		assert_eq!(old.calendar.first_day_of_week, FirstDayOfWeek::Sunday);
		let mut state = State::new(old, Catalog::built_in());
		for expected in FirstDayOfWeek::ALL {
			let _ = app::update(
				&mut state,
				Message::Settings(SettingsMessage::FirstDayOfWeekSelected(expected)),
			);
			let saved = toml::to_string(&state.config).unwrap();
			let restored: Config = toml::from_str(&saved).unwrap();
			assert_eq!(restored.calendar.first_day_of_week, expected);
		}

		// In a narrow panel the choice is a button that moves to the next day.
		let size = iced::Size::new(180.0, 400.0);
		state.config.calendar.first_day_of_week = FirstDayOfWeek::Sunday;
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			preferences(&state, &Metrics::of(size)),
		);
		ui.click("Sunday").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Settings(SettingsMessage::FirstDayOfWeekSelected(
				FirstDayOfWeek::Monday
			))
		)));
	}

	#[test]
	fn distance_unit_choices_persist_without_changing_cached_routes() {
		use crate::{
			app,
			config::{Config, DistanceUnit, SavedRoute, TravelMode},
		};
		use iced_test::{Simulator, core::Settings};

		let old: Config = toml::from_str("[appearance]\ntheme = 'Sakura'\n").unwrap();
		assert_eq!(old.appearance.distance_unit, DistanceUnit::Kilometers);
		let mut state = State::blank();
		state.config.travel.routes.push(SavedRoute {
			from: 1,
			to: 2,
			mode: TravelMode::Walk,
			seconds: 600,
			meters: 1609,
		});
		let cached = state.config.travel.routes.clone();
		for unit in [DistanceUnit::Miles, DistanceUnit::Kilometers] {
			let _ = app::update(
				&mut state,
				Message::Settings(SettingsMessage::DistanceUnitSelected(unit)),
			);
			let saved = toml::to_string(&state.config).unwrap();
			let restored: Config = toml::from_str(&saved).unwrap();
			assert_eq!(restored.appearance.distance_unit, unit);
			assert_eq!(restored.travel.routes, cached);
			let shared: zenosyne_core::config::Config = toml::from_str(&saved).unwrap();
			assert_eq!(shared.appearance.distance_unit, unit);
			assert_eq!(shared.travel.routes, cached);
		}
		let size = iced::Size::new(180.0, 600.0);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			preferences(&state, &Metrics::of(size)),
		);
		ui.click("Kilometers").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Settings(SettingsMessage::DistanceUnitSelected(DistanceUnit::Miles))
		)));
	}

	#[test]
	fn the_units_follow_each_other_and_are_kept() {
		use crate::{app, config::Config};
		use iced_test::{Simulator, core::Settings};
		use zenosyne_core::units::{EnergyUnit, SpeedUnit, TemperatureUnit, WeightUnit};

		let mut state = State::blank();
		let size = iced::Size::new(420.0, 1200.0);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			preferences(&state, &Metrics::of(size)),
		);
		let tops = [
			"Distance unit",
			"Weight unit",
			"Temperature unit",
			"Energy unit",
			"Speed unit",
			"Theme",
		]
		.map(|label| ui.find(label).expect(label).bounds().y);
		assert!(tops.is_sorted(), "{tops:?}");
		drop(ui);

		for message in [
			SettingsMessage::WeightUnitSelected(WeightUnit::Pounds),
			SettingsMessage::TemperatureUnitSelected(TemperatureUnit::Fahrenheit),
			SettingsMessage::EnergyUnitSelected(EnergyUnit::Kilojoules),
			SettingsMessage::SpeedUnitSelected(SpeedUnit::MilesPerHour),
		] {
			let _ = app::update(&mut state, Message::Settings(message));
		}
		let saved = toml::to_string(&state.config).unwrap();
		let shared: zenosyne_core::config::Config = toml::from_str(&saved).unwrap();
		assert_eq!(shared.appearance.units(), state.config.appearance.units());
		assert_eq!(shared.appearance.weight_unit, WeightUnit::Pounds);
		assert_eq!(
			shared.appearance.temperature_unit,
			TemperatureUnit::Fahrenheit
		);
		assert_eq!(shared.appearance.energy_unit, EnergyUnit::Kilojoules);
		assert_eq!(shared.appearance.speed_unit, SpeedUnit::MilesPerHour);
		let restored: Config = toml::from_str(&saved).unwrap();
		assert_eq!(restored.appearance, state.config.appearance);
	}

	#[test]
	fn time_format_choices_update_and_persist_the_preference() {
		use crate::{app, calendar::time_format::TimeFormat, config::Config, theme::Catalog};
		use iced_test::{Simulator, core::Settings};

		let old: Config = toml::from_str("[appearance]\ntheme = 'Sakura'\n").unwrap();
		assert_eq!(old.appearance.time_format, TimeFormat::TwentyFourHour);
		let mut state = State::new(old, Catalog::built_in());
		for expected in TimeFormat::ALL {
			let _ = app::update(
				&mut state,
				Message::Settings(SettingsMessage::TimeFormatSelected(expected)),
			);
			assert_eq!(state.config.appearance.time_format, expected);
			let saved = toml::to_string(&state.config).unwrap();
			let restored: Config = toml::from_str(&saved).unwrap();
			assert_eq!(restored.appearance.time_format, expected);
		}
		for width in [180.0, 420.0] {
			let size = iced::Size::new(width, 400.0);
			let mut ui = Simulator::with_size(
				Settings::default(),
				size,
				preferences(&state, &Metrics::of(size)),
			);
			if width < 200.0 {
				ui.click("24 hr").unwrap();
				assert!(ui.into_messages().any(|message| matches!(
					message,
					Message::Settings(SettingsMessage::TimeFormatSelected(TimeFormat::TwelveHour))
				)));
			} else {
				// Pick lists draw their labels directly, so operate the control by position.
				ui.point_at(iced::Point::new(width - 30.0, 15.0));
				ui.simulate([
					iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
						iced::keyboard::Modifiers::CTRL,
					)),
					iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
						delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
					}),
				]);
				assert!(ui.into_messages().any(|message| matches!(
					message,
					Message::Settings(SettingsMessage::TimeFormatSelected(TimeFormat::Compact))
				)));
			}
		}
	}

	#[test]
	fn calendar_widths_are_independent_and_persist() {
		use crate::{app, config::Config};
		let mut state = State::blank();
		for (field, value) in [
			(LayoutField::CalendarWidth, 300.0),
			(LayoutField::CalendarWeekWidth, 900.0),
			(LayoutField::CalendarMonthWidth, 1100.0),
		] {
			let _ = app::update(&mut state, field.changed(value));
		}
		let restored: Config = toml::from_str(&toml::to_string(&state.config).unwrap()).unwrap();
		assert_eq!(restored.views.calendar_width(200.0), 300.0);
		assert_eq!(restored.views.calendar_week_width(200.0), 900.0);
		assert_eq!(restored.views.calendar_month_width(), 1100.0);
	}

	#[test]
	fn appearance_border_edits_are_shared_with_the_dock() {
		use crate::app;
		let mut state = State::blank();
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::BorderWidthChanged(2.0)),
		);
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::BorderColorInput("#ABCDEF".into())),
		);
		let dock = crate::dock::config::DockConfig::load(&state.config.views);
		assert_eq!(dock.border_width, 2.0);
		assert_eq!(dock.border_color.to_string(), "#ABCDEF");
	}

	#[test]
	fn cycling_wraps_around_the_options() {
		let options = vec!["a", "b", "c"];

		assert_eq!(next_option(&options, Some(&"a")), Some("b"));
		assert_eq!(next_option(&options, Some(&"c")), Some("a"));
	}

	#[test]
	fn cycling_from_nothing_selects_the_first_option() {
		let options = vec!["a", "b"];

		assert_eq!(next_option(&options, None), Some("a"));
	}

	#[test]
	fn cycling_an_empty_list_selects_nothing() {
		assert_eq!(next_option::<&str>(&[], None), None);
	}

	#[test]
	fn repeat_labels_read_naturally() {
		assert_eq!(repeat_label(0), "Repeat until dismissed");
		assert_eq!(repeat_label(1), "Play once");
		assert_eq!(repeat_label(3), "Play 3 times");
	}
}

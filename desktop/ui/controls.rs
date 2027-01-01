//! Shared native form controls, following calendar/popover and stacked-form layouts.
use super::layout::Metrics;
use crate::app::{Message, State};
use crate::calendar::first_day::FirstDayOfWeek;
use crate::calendar::time_format::TimeFormat;
use crate::ui::button;
use chrono::{Datelike, Months, NaiveDate, NaiveTime, Timelike};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Layout, Widget, layout, renderer};
use iced::widget::{Space, column, container, mouse_area, row, rule, stack, text};
use iced::{Border, Color, Element, Fill, Renderer, Shadow, Theme, Vector, mouse};
use std::sync::Arc;
use zenosyne_core::quick_menu::Page;
use zenosyne_core::theme as look;
use zenosyne_core::timeblocking::Priority;

/// Consistent section captions for metadata editors.
/// Shows fields that are owned elsewhere grayed out, with `reason` above
/// them. Nothing in them can be pressed or typed into.
pub fn owned_elsewhere<'a>(
	reason: &'a str,
	content: impl Into<Element<'a, Message>>,
	size: f32,
) -> Element<'a, Message> {
	let content: Element<'a, Message> = content.into().map(|_| Message::Ignored);
	let veil = mouse_area(container(Space::new()).width(Fill).height(Fill).style(
		|theme: &Theme| {
			container::Style {
				background: Some(
					Color {
						a: 0.6,
						..theme.palette().background
					}
					.into(),
				),
				..Default::default()
			}
		},
	))
	.on_press(Message::Ignored)
	.interaction(mouse::Interaction::NotAllowed);
	column![
		text(reason).size(size).style(text::secondary),
		stack![content, veil],
	]
	.spacing(8)
	.width(Fill)
	.into()
}

/// An info symbol that shows `description` while the pointer is over it.
pub fn info_tip<'a>(description: &'a str, size: f32) -> Element<'a, Message> {
	iced::widget::tooltip(
		super::nav_icon::view(super::nav_icon::Icon::Info, size, false),
		container(text(description).size(12)).max_width(240),
		iced::widget::tooltip::Position::Bottom,
	)
	.gap(4)
	.padding(6)
	.style(surface)
	.into()
}

/// `content` with an info symbol at the end of its row. The content should
/// fill the row: the symbol is then measured first, so a long label wraps
/// instead of pushing it out of a narrow window.
pub fn with_info<'a>(
	content: impl Into<Element<'a, Message>>,
	description: &'a str,
	size: f32,
) -> Element<'a, Message> {
	row![content.into(), info_tip(description, size)]
		.spacing(4)
		.align_y(iced::Center)
		.width(Fill)
		.into()
}

pub fn field_label<'a>(label: &'a str, size: f32) -> iced::widget::Text<'a> {
	text(label)
		.size(size)
		.font(iced::Font {
			weight: iced::font::Weight::Bold,
			..iced::Font::DEFAULT
		})
		.style(text::secondary)
}

type Change = Arc<dyn Fn(String) -> Message + Send + Sync>;
#[derive(Clone)]
pub struct Picker {
	pub value: String,
	pub month: NaiveDate,
	pub focus: NaiveDate,
	pub change: Change,
	pub optional: bool,
	pub with_time: bool,
	pub time: Option<NaiveTime>,
}
impl Picker {
	fn selected_value(&self, day: NaiveDate) -> String {
		match self.time.filter(|_| self.with_time) {
			Some(t) => format!("{} {}", day, t.format("%H:%M")),
			None => day.to_string(),
		}
	}
}
impl std::fmt::Debug for Picker {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Picker")
			.field("value", &self.value)
			.finish()
	}
}
#[derive(Debug, Clone)]
pub enum Action {
	Open(Picker),
	Close,
	Month(i32),
	Move(i64),
	Year(i32),
	Select(NaiveDate),
	Clear,
	Time(String),
	ToggleTime,
	/// Open the clock popover of the time field with this key, or close it.
	Clock(Option<String>),
	/// Switch the open clock popover's dial to minutes, or back to hours.
	ClockMinutes(bool),
	/// Apply a clock change and close its popover.
	ClockTime(Box<Message>),
}

pub fn update(state: &mut State, action: Action) -> iced::Task<Message> {
	match action {
		Action::Open(p) => {
			state.clock_open = None;
			state.picker = Some(p);
			// Blur the underlying editor so its caret cannot consume calendar keys.
			return iced::widget::operation::focus(iced::widget::Id::new("calendar-picker-focus"));
		}
		Action::Close => {
			state.clock_open = None;
			state.picker = None;
		}
		Action::Move(days) => {
			if let Some(p) = &mut state.picker
				&& let Some(day) = p.focus.checked_add_signed(chrono::Duration::days(days))
			{
				p.focus = day;
				p.month = crate::calendar::first_of_month(day);
			}
		}
		Action::Month(delta) => {
			if let Some(p) = &mut state.picker {
				let next = if delta < 0 {
					p.month
						.checked_sub_months(Months::new(delta.unsigned_abs()))
				} else {
					p.month.checked_add_months(Months::new(delta as u32))
				};
				if let Some(next) = next {
					p.month = next;
					p.focus = next;
				}
			}
		}
		Action::Year(year) => {
			if let Some(p) = &mut state.picker
				&& let Some(day) = p.month.with_year(year)
			{
				p.month = day;
				p.focus = day;
			}
		}
		Action::Clock(key) => {
			state.notes.attach_target = None;
			state.clock_open = key;
			state.clock_minutes = false;
		}
		Action::ClockMinutes(minutes) => state.clock_minutes = minutes,
		Action::ClockTime(message) => {
			state.clock_open = None;
			return iced::Task::done(*message);
		}
		Action::ToggleTime => {
			state.clock_open = None;
			if let Some(p) = &mut state.picker {
				p.time = if p.time.is_some() {
					None
				} else {
					NaiveTime::from_hms_opt(9, 0, 0)
				};
			}
		}
		Action::Time(value) => {
			if let Some(p) = &mut state.picker {
				p.time = NaiveTime::parse_from_str(&value, "%H:%M").ok();
			}
		}
		Action::Select(day) => {
			state.clock_open = None;
			if let Some(p) = state.picker.take() {
				let value = p.selected_value(day);
				return iced::Task::done((p.change)(value));
			}
		}
		Action::Clear => {
			state.clock_open = None;
			if let Some(p) = state.picker.take() {
				return iced::Task::done((p.change)(String::new()));
			}
		}
	}
	iced::Task::none()
}
fn msg(a: Action) -> Message {
	Message::Picker(a)
}

/// The day and optional time in a picker field's `YYYY-MM-DD[ HH:MM]` value.
fn parse_value(value: &str) -> (Option<NaiveDate>, Option<NaiveTime>) {
	let day = value
		.get(..10)
		.and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok());
	let time = value
		.get(11..)
		.and_then(|v| NaiveTime::parse_from_str(v, "%H:%M").ok());
	(day, time)
}

/// The message that opens the calendar picker on `value`.
pub(crate) fn open_picker(
	value: &str,
	optional: bool,
	with_time: bool,
	change: impl Fn(String) -> Message + Send + Sync + 'static,
) -> Message {
	let (day, time) = parse_value(value);
	let focus = day.unwrap_or_else(|| crate::clock::now().date_naive());
	msg(Action::Open(Picker {
		value: value.into(),
		month: crate::calendar::first_of_month(focus),
		focus,
		change: Arc::new(change),
		optional,
		with_time,
		time,
	}))
}

/// Readable date trigger; ISO formatting stays at the data boundary.
pub fn date<'a>(
	time_format: TimeFormat,
	value: &str,
	optional: bool,
	with_time: bool,
	enabled: bool,
	size: f32,
	change: impl Fn(String) -> Message + Send + Sync + 'static,
) -> crate::ui::button::Button<'a, Message> {
	let (day, time) = parse_value(value);
	let caption = day
		.map(|d| {
			format!(
				"{}{}",
				d.format("%b %-d, %Y"),
				time.map(|t| format!(" · {}", crate::calendar::time_format::clock(t, time_format)))
					.unwrap_or_default()
			)
		})
		.unwrap_or_else(|| "Choose date".into());
	let trigger = button(
		row![
			calendar_icon(size + 3.0),
			text(caption).size(size).width(Fill),
			text("⌄").size(size)
		]
		.spacing(8)
		.align_y(iced::Center),
	)
	.padding([8, 10])
	.width(Fill)
	.style(secondary);
	trigger.on_press_maybe(enabled.then(|| open_picker(value, optional, with_time, change)))
}

/// An outlined calendar page, `size` square, in the secondary text color.
pub fn calendar_icon<'a>(size: f32) -> Element<'a, Message> {
	iced::widget::canvas(CalendarIcon)
		.width(size)
		.height(size)
		.into()
}

struct CalendarIcon;

impl iced::widget::canvas::Program<Message> for CalendarIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: iced::Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		use iced::widget::canvas::{Frame, LineCap, LineJoin, Path, Stroke};
		let mut frame = Frame::new(renderer, bounds.size());
		// Drawn on a 24-unit grid.
		let s = bounds.width.min(bounds.height) / 24.0;
		let p = |x: f32, y: f32| iced::Point::new(x * s, y * s);
		let stroke = Stroke::default()
			.with_color(
				theme
					.extended_palette()
					.background
					.base
					.text
					.scale_alpha(0.7),
			)
			.with_width((2.0 * s).max(1.2))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		frame.stroke(
			&Path::rounded_rectangle(
				p(3.0, 4.0),
				iced::Size::new(18.0 * s, 18.0 * s),
				(2.5 * s).into(),
			),
			stroke,
		);
		for (from, to) in [
			((8.0, 2.0), (8.0, 6.0)),
			((16.0, 2.0), (16.0, 6.0)),
			((3.0, 10.0), (21.0, 10.0)),
		] {
			frame.stroke(&Path::line(p(from.0, from.1), p(to.0, to.1)), stroke);
		}
		vec![frame.into_geometry()]
	}
}

/// "Nov 30", with the year only when it is not this one.
pub fn day_caption(day: NaiveDate) -> String {
	let label = crate::calendar::month_day_label(day);
	if day.year() == crate::clock::now().year() {
		label
	} else {
		format!("{label}, {}", day.year())
	}
}

/// A compact date trigger: "Nov 30", with the year only when it is not this
/// one. An `optional` day can be cleared from the picker.
pub fn date_chip<'a>(
	value: &str,
	optional: bool,
	enabled: bool,
	size: f32,
	change: impl Fn(String) -> Message + Send + Sync + 'static,
) -> crate::ui::button::Button<'a, Message> {
	let caption = parse_value(value)
		.0
		.map(day_caption)
		.unwrap_or_else(|| "Choose date".into());
	button(
		row![
			calendar_icon(size + 5.0),
			text(caption).size(size).font(iced::Font {
				weight: iced::font::Weight::Semibold,
				..iced::Font::DEFAULT
			}),
		]
		.spacing(8)
		.align_y(iced::Center),
	)
	.padding([7, 10])
	.style(secondary)
	.on_press_maybe(enabled.then(|| open_picker(value, optional, false, change)))
}

/// The period names a 12-hour clock shows, morning first.
fn periods(time_format: TimeFormat) -> [&'static str; 2] {
	if time_format.is_compact() {
		["a", "p"]
	} else {
		["AM", "PM"]
	}
}

/// "10:00 AM", "10:00 a", or "10:00": always with minutes, so a start and an
/// end read alike.
pub fn clock_caption(time: NaiveTime, time_format: TimeFormat) -> String {
	if time_format.is_24_hour() {
		return time.format("%H:%M").to_string();
	}
	let period = periods(time_format)[usize::from(time.hour() >= 12)];
	format!(
		"{}:{:02} {period}",
		(time.hour() + 11) % 12 + 1,
		time.minute()
	)
}

/// Whether the clock popover of the time field `key` is open, and if so
/// whether its dial is picking minutes.
pub fn clock_state(state: &State, key: &str) -> Option<bool> {
	(state.clock_open.as_deref() == Some(key)).then_some(state.clock_minutes)
}

/// One field for a clock time, as `value` (`HH:MM`). Pressing it opens the
/// [`super::clock_dial`] popover. `key` names the field so only its own
/// popover opens; `open` is its [`clock_state`].
pub fn clock<'a>(
	time_format: TimeFormat,
	value: &str,
	key: String,
	open: Option<bool>,
	enabled: bool,
	size: f32,
	change: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	clock_weighted(
		iced::font::Weight::Semibold,
		time_format,
		value,
		key,
		open,
		enabled,
		size,
		change,
	)
}

/// A [`clock`] whose time is drawn at the regular weight, for lists of
/// times where none needs to stand out.
pub fn plain_clock<'a>(
	time_format: TimeFormat,
	value: &str,
	key: String,
	open: Option<bool>,
	enabled: bool,
	size: f32,
	change: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	clock_weighted(
		iced::font::Weight::Normal,
		time_format,
		value,
		key,
		open,
		enabled,
		size,
		change,
	)
}

#[allow(clippy::too_many_arguments)]
fn clock_weighted<'a>(
	weight: iced::font::Weight,
	time_format: TimeFormat,
	value: &str,
	key: String,
	open: Option<bool>,
	enabled: bool,
	size: f32,
	change: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	let parsed = NaiveTime::parse_from_str(value, "%H:%M").ok();
	let caption = parsed.map_or_else(|| "Set time".to_owned(), |t| clock_caption(t, time_format));
	let showing = open.filter(|_| enabled);
	let chip = button(text(caption).size(size).font(iced::Font {
		weight,
		..iced::Font::DEFAULT
	}))
	.padding([7, 9])
	.style(if showing.is_some() {
		subtle_primary
	} else {
		secondary
	})
	.on_press_maybe(enabled.then(|| msg(Action::Clock(open.is_none().then_some(key)))));
	let popover: Element<'a, Message> = match showing {
		Some(minutes) => {
			let change = change.clone();
			let change = move |value| {
				if minutes {
					msg(Action::ClockTime(Box::new(change(value))))
				} else {
					change(value)
				}
			};
			super::clock_dial::popover(time_format, parsed, minutes, change)
		}
		None => Space::new().into(),
	};
	super::anchored_menu::anchored_popover(
		chip,
		popover,
		showing.is_some(),
		msg(Action::Clock(None)),
		super::clock_dial::WIDTH,
	)
}

pub fn overlay<'a>(
	p: &'a Picker,
	metrics: &Metrics,
	time_format: TimeFormat,
	first_day: FirstDayOfWeek,
	clock_open: Option<bool>,
) -> Element<'a, Message> {
	let size = metrics.label();
	let selected = p
		.value
		.get(..10)
		.and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok());
	let today = crate::clock::now().date_naive();
	let arrow = |caption, delta| {
		button(text(caption).center())
			.padding([6, 10])
			.style(secondary)
			.on_press(msg(Action::Month(delta)))
	};
	let years: Vec<i32> =
		((p.month.year() - 100).max(1)..=(p.month.year() + 100).min(9999)).collect();
	let header: Element<'a, Message> = if metrics.size.width < 300.0 {
		column![
			row![
				arrow("‹", -1),
				text(p.month.format("%b %Y").to_string())
					.size(size)
					.width(Fill)
					.center(),
				arrow("›", 1)
			]
			.spacing(4)
			.align_y(iced::Center),
			row![
				text("Year").size(size).width(Fill),
				pick_list(years.clone(), Some(p.month.year()), |y| msg(Action::Year(
					y
				)))
				.text_size(size)
			]
			.spacing(4)
			.align_y(iced::Center)
		]
		.spacing(6)
		.into()
	} else {
		row![
			arrow("‹", -1),
			text(p.month.format("%B").to_string())
				.size(size + 2.0)
				.width(Fill)
				.center(),
			pick_list(years, Some(p.month.year()), |y| msg(Action::Year(y))).text_size(size),
			arrow("›", 1)
		]
		.spacing(6)
		.align_y(iced::Center)
		.into()
	};
	let weekdays = row(first_day.initials().map(|s| {
		text(s)
			.size(size - 1.0)
			.style(text::secondary)
			.width(Fill)
			.center()
			.into()
	}))
	.spacing(3);
	let days = crate::calendar::month_grid(p.month, first_day);
	let weeks = column(
		days.chunks(7)
			.map(|week| {
				row(week.iter().map(|&day| {
					button(
						text(day.day().to_string())
							.font(iced::Font::MONOSPACE)
							.size(size)
							.center(),
					)
					.width(Fill)
					.height(32)
					.padding(0)
					.style(move |theme: &Theme, status| {
						let mut s = if Some(day) == selected {
							primary(theme, status)
						} else {
							bare(theme, status)
						};
						s.border.radius = RADIUS_SMALL.into();
						if day == today || day == p.focus {
							s.border.width = 1.0;
							s.border.color = theme.palette().primary;
						}
						if day.month() != p.month.month() {
							s.text_color = s.text_color.scale_alpha(0.4);
						}
						s
					})
					.on_press(msg(Action::Select(day)))
					.into()
				}))
				.spacing(3)
				.into()
			})
			.collect::<Vec<Element<'a, Message>>>(),
	)
	.spacing(3);
	let mut body = column![
		row![
			text("Choose date").size(size + 3.0).width(Fill),
			button(text("×")).style(ghost).on_press(msg(Action::Close))
		]
		.align_y(iced::Center),
		header,
		weekdays,
		weeks
	]
	.spacing(10);
	if p.with_time {
		body = body.push(
			button(
				text(if p.time.is_some() {
					"Remove time"
				} else {
					"+ Add time"
				})
				.size(size),
			)
			.style(ghost)
			.on_press(msg(Action::ToggleTime)),
		);
		if let Some(t) = p.time {
			body = body.push(clock(
				time_format,
				&t.format("%H:%M").to_string(),
				"date-picker:time".into(),
				clock_open,
				true,
				size,
				|v| msg(Action::Time(v)),
			));
		}
	}
	let mut shortcuts = row![
		button(text("Today").size(size))
			.style(secondary)
			.on_press(msg(Action::Select(today))),
		button(text("Tomorrow").size(size))
			.style(secondary)
			.on_press(msg(Action::Select(today.succ_opt().unwrap_or(today))))
	]
	.spacing(6);
	if p.optional {
		shortcuts = shortcuts.push(
			button(text("Clear").size(size))
				.style(ghost)
				.on_press(msg(Action::Clear)),
		);
	}
	body = body.push(shortcuts.wrap()).push(
		text("Arrow keys to move · Enter to select · Esc to close")
			.size(size - 2.0)
			.style(text::secondary),
	);
	let card = container(scroll_pane(body, 14))
		.width(320)
		.max_height((metrics.size.height - 32.0).max(100.0))
		.style(surface);
	stack![
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(Color::BLACK.scale_alpha(0.28).into()),
					..Default::default()
				})
		)
		.on_press(msg(Action::Close)),
		container(
			mouse_area(card)
				.on_press(Message::Ignored)
				.on_scroll(|_| Message::Ignored)
		)
		.padding(12)
		.center_x(Fill)
		.center_y(Fill)
	]
	.into()
}

/// A consistent title hierarchy with an accent marker and optional live count.
pub fn section_heading<'a>(
	label: impl Into<String>,
	count: Option<usize>,
	size: f32,
) -> iced::widget::Row<'a, Message> {
	let mut heading = row![
		text(label.into())
			.wrapping(text::Wrapping::WordOrGlyph)
			.size(size)
			.font(iced::Font {
				weight: iced::font::Weight::Bold,
				..iced::Font::DEFAULT
			})
			.width(Fill)
	]
	.spacing(6)
	.align_y(iced::Center)
	.width(Fill);
	if let Some(count) = count {
		heading = heading.push(
			container(text(count.to_string()).size((size - 4.0).max(11.0)))
				.padding([0, 7])
				.style(tag),
		);
	}
	heading
}

/// A page's title, as [`page_heading`] draws it but without the line under it.
pub fn page_title<'a>(
	title: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> iced::widget::Row<'a, Message> {
	section_heading(title, count, popup_title_size(metrics))
}

/// How big a page's title is, as on About. Every popup's heading is drawn
/// at this size too, so they all read alike.
pub fn popup_title_size(metrics: &Metrics) -> f32 {
	if metrics.breakpoint.is_compact() {
		16.0
	} else {
		look::TITLE_SIZE
	}
}

/// The space between a page's picture and its name.
pub const PLACE_GAP: f32 = 8.0;

/// How big the picture before a page's name is.
pub fn place_picture_size(metrics: &Metrics) -> f32 {
	(popup_title_size(metrics) * 1.25).round()
}

/// The title of a place in the app: its picture from the menus, then its name.
/// Every page has one. A popup that asks something, or is about one thing, has
/// a [`page_title`], which is the words alone.
pub fn place_title<'a>(
	place: Page,
	title: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> iced::widget::Row<'a, Message> {
	row![
		super::quick_menu::picture(place, place_picture_size(metrics)),
		page_title(title, count, metrics),
	]
	.spacing(PLACE_GAP)
	.align_y(iced::Center)
}

/// The same over a line that explains it.
pub fn place_heading<'a>(
	place: Page,
	title: impl Into<String>,
	subtitle: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> iced::widget::Column<'a, Message> {
	column![
		place_title(place, title, count, metrics),
		text(subtitle.into())
			.size(metrics.label())
			.style(text::secondary)
	]
	.spacing(1)
	.width(Fill)
}

pub fn page_heading<'a>(
	title: impl Into<String>,
	subtitle: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> iced::widget::Column<'a, Message> {
	column![
		page_title(title, count, metrics),
		text(subtitle.into())
			.size(metrics.label())
			.style(text::secondary)
	]
	.spacing(1)
	.width(Fill)
}

/// A task list's title and its explanation, available on the info symbol.
pub fn task_list_heading<'a>(
	title: impl Into<String>,
	description: &'a str,
	metrics: &Metrics,
) -> iced::widget::Column<'a, Message> {
	let title = text(title.into())
		.size(popup_title_size(metrics))
		.font(iced::Font {
			weight: iced::font::Weight::Bold,
			..iced::Font::DEFAULT
		})
		.wrapping(text::Wrapping::WordOrGlyph)
		.width(Fill);
	column![
		row![
			title,
			container(info_tip(description, metrics.label())).id("task-list-info")
		]
		.spacing(6)
		.align_y(iced::Center)
	]
	.width(Fill)
}

/// Put actions below headings when a side-by-side toolbar would squeeze the title.
pub fn page_toolbar<'a>(
	title: iced::widget::Column<'a, Message>,
	action: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	if metrics.size.width < 300.0 {
		column![title, action].spacing(metrics.spacing).into()
	} else {
		row![title, action]
			.spacing(metrics.spacing)
			.align_y(iced::Center)
			.into()
	}
}

pub use zenosyne_core::theme::{
	RADIUS_CARD, RADIUS_CONTROL, RADIUS_MARK, RADIUS_ROUND, RADIUS_ROW, RADIUS_SMALL, SCRIM,
};

/// The dim behind a question, or the boxes of a held button, as this renderer has
/// to be handed it. Blending in linear light leaves black far weaker than its alpha
/// says, so it takes more to look as dark as on the phone.
pub(crate) fn dim_color(is_dark: bool) -> Color {
	let share = look::question_scrim(is_dark).a;
	let left = Color::from_rgb(1.0 - share, 1.0 - share, 1.0 - share).into_linear()[0];
	Color::BLACK.scale_alpha(1.0 - left)
}

/// The shadow of something this far off the page.
pub(crate) fn elevated(theme: &Theme, elevation: look::Elevation) -> Shadow {
	Shadow {
		color: elevation.linear_color(theme.extended_palette().is_dark),
		offset: Vector::new(0.0, elevation.y),
		blur_radius: elevation.blur,
	}
}

/// The white surface everything sits on.
pub fn card_color(theme: &Theme) -> iced::theme::palette::Pair {
	theme.extended_palette().background.weakest
}

/// The defined edge of cards and controls.
pub fn edge_color(theme: &Theme) -> Color {
	theme.extended_palette().background.strong.color
}

/// A section or list card.
pub fn card_surface(theme: &Theme) -> container::Style {
	let card = card_color(theme);
	container::Style {
		background: Some(card.color.into()),
		text_color: Some(card.text),
		border: Border {
			color: edge_color(theme),
			width: 1.0,
			radius: RADIUS_CARD.into(),
		},
		shadow: elevated(theme, look::CARD),
		..Default::default()
	}
}

/// A card on a tracker's page, as on the phone: the same card, closer to it.
pub fn tracker_surface(theme: &Theme) -> container::Style {
	container::Style {
		shadow: elevated(theme, look::TRACKER_CARD),
		..card_surface(theme)
	}
}

/// One item inside a card or list.
pub fn row_surface(theme: &Theme) -> container::Style {
	container::Style {
		border: Border {
			radius: RADIUS_ROW.into(),
			..card_surface(theme).border
		},
		shadow: elevated(theme, look::ROW),
		..card_surface(theme)
	}
}

/// A count, duration or label pill.
pub fn tag(theme: &Theme) -> container::Style {
	let palette = theme.extended_palette();
	container::Style {
		background: Some(palette.background.base.color.into()),
		text_color: Some(palette.secondary.base.color),
		border: Border {
			color: palette.background.neutral.color,
			width: 1.0,
			radius: RADIUS_ROUND.into(),
		},
		..Default::default()
	}
}

/// A card tinted with the accent, for totals and summaries.
pub fn summary_surface(theme: &Theme) -> container::Style {
	let accent = theme.extended_palette().primary.weak;
	container::Style {
		background: Some(accent.color.into()),
		text_color: Some(accent.text),
		..card_surface(theme)
	}
}

/// The border drawn around anything whose change is still on its way to the
/// cloud (Google Calendar, Tasks, Contacts, …). The Dioxus day view draws the
/// same color, as `--pending-border`.
pub use zenosyne_core::theme::PENDING_BORDER;

/// The font for text whose change is still on its way to the cloud: italic,
/// so it reads as not yet final. Pair it with [`locked`], which adds the
/// [`PENDING_BORDER`].
pub fn pending_font(font: iced::Font, pending: bool) -> iced::Font {
	if pending {
		iced::Font {
			style: iced::font::Style::Italic,
			..font
		}
	} else {
		font
	}
}

/// Outlines an event or task whose change is still on its way to Google
/// ([`zenosyne_core::calendar::Details::sending`]) in [`PENDING_BORDER`], and
/// keeps the pointer off it until Google answers, so it cannot be changed
/// again in the meantime. The text inside is made italic by its builder,
/// with [`pending_font`].
pub fn locked<'a>(content: impl Into<Element<'a, Message>>, locked: bool) -> Element<'a, Message> {
	let content = content.into();
	if !locked {
		return content;
	}
	stack![
		content,
		iced::widget::opaque(
			mouse_area(
				container(Space::new())
					.width(Fill)
					.height(Fill)
					.style(pending_outline)
			)
			.interaction(mouse::Interaction::NotAllowed)
		),
	]
	.into()
}

/// Outlines an item that is not on Google as shown, as [`locked`] does: one
/// being sent, or whose change is `busy` some other way, is locked too, while
/// a new task only on this device can still be used.
pub fn unconfirmed<'a>(
	content: impl Into<Element<'a, Message>>,
	details: &zenosyne_core::calendar::Details,
	busy: bool,
) -> Element<'a, Message> {
	let content = content.into();
	if details.sending || busy || !details.unsynced {
		return locked(content, details.sending || busy);
	}
	stack![
		content,
		container(Space::new())
			.width(Fill)
			.height(Fill)
			.style(pending_outline)
	]
	.into()
}

fn pending_outline(_theme: &Theme) -> container::Style {
	container::Style {
		border: Border {
			color: PENDING_BORDER,
			width: 2.0,
			radius: RADIUS_ROW.into(),
		},
		..container::Style::default()
	}
}

/// Floating dialogs and menus: the same card, lifted well off the page.
/// How wide a dialog from [`modal`] is at most, its padding included.
pub const MODAL_WIDTH: f32 = 460.0;
/// The padding inside a dialog from [`modal`].
pub const MODAL_PADDING: f32 = 20.0;

/// A dialog over a dimmed backdrop; clicking the backdrop sends `cancel`.
pub fn modal<'a>(body: impl Into<Element<'a, Message>>, cancel: Message) -> Element<'a, Message> {
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(cancel);
	let card = container(
		mouse_area(
			container(body)
				.padding(MODAL_PADDING)
				.max_width(MODAL_WIDTH)
				.style(surface),
		)
		.on_press(Message::Ignored),
	)
	.padding(16)
	.center_x(Fill)
	.center_y(Fill);
	stack![backdrop, card].into()
}

pub fn surface(theme: &Theme) -> container::Style {
	container::Style {
		shadow: elevated(theme, look::FLOATING),
		..card_surface(theme)
	}
}

fn button_elevation(status: button::Status) -> look::Elevation {
	match status {
		button::Status::Disabled => look::Elevation {
			alpha: 0.0,
			y: 0.0,
			blur: 0.0,
		},
		button::Status::Pressed => look::BUTTON_PRESSED,
		button::Status::Hovered => look::BUTTON_HOVERED,
		button::Status::Active => look::BUTTON,
	}
}

fn raised(mut s: button::Style, theme: &Theme, status: button::Status) -> button::Style {
	let elevation = button_elevation(status);
	s.border.radius = RADIUS_CONTROL.into();
	s.border.width = 1.0;
	s.shadow = elevated(theme, elevation);
	s
}

fn filled(
	theme: &Theme,
	status: button::Status,
	accent: iced::theme::palette::Pair,
) -> button::Style {
	let shade = |by: f32| look::shade(accent.color, by);
	let background = match status {
		button::Status::Hovered => shade(look::FILLED_HOVER_SHADE),
		button::Status::Pressed => shade(look::FILLED_PRESS_SHADE),
		_ => accent.color,
	};
	let disabled = status == button::Status::Disabled;
	raised(
		button::Style {
			background: Some(
				background
					.scale_alpha(if disabled { 0.45 } else { 1.0 })
					.into(),
			),
			text_color: accent.text.scale_alpha(if disabled { 0.8 } else { 1.0 }),
			border: Border {
				color: shade(look::FILLED_EDGE_SHADE).scale_alpha(if disabled {
					0.45
				} else {
					1.0
				}),
				..Default::default()
			},
			..Default::default()
		},
		theme,
		status,
	)
}

pub fn primary(t: &Theme, s: button::Status) -> button::Style {
	filled(t, s, t.extended_palette().primary.base)
}

pub fn danger(t: &Theme, s: button::Status) -> button::Style {
	filled(t, s, t.extended_palette().danger.base)
}

/// One button of a priority picker, with a stronger outline when selected.
pub fn priority(
	priority: Priority,
	chosen: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
	move |t, s| {
		let palette = t.extended_palette();
		let paint = match look::priority::paint(priority, palette.is_dark, chosen) {
			Some(paint) => paint,
			None if chosen => look::priority::Paint {
				fill: palette.background.weak.color,
				ink: palette.background.weak.text,
				edge: palette.background.stronger.color,
			},
			None => return secondary(t, s),
		};
		let tint = match s {
			button::Status::Hovered => 0.03,
			button::Status::Pressed => 0.06,
			_ => 0.0,
		};
		let opacity = if s == button::Status::Disabled {
			0.45
		} else {
			1.0
		};
		let mut style = raised(
			button::Style {
				background: Some(
					look::tint(paint.fill, paint.ink, tint)
						.scale_alpha(opacity)
						.into(),
				),
				text_color: paint.ink.scale_alpha(opacity),
				border: Border {
					color: paint.edge.scale_alpha(opacity),
					..Default::default()
				},
				..Default::default()
			},
			t,
			s,
		);
		if chosen {
			style.border.width = 2.0;
		}
		style
	}
}

/// A task's priority where it is only shown, tinted like its picker button.
pub fn priority_badge<'a>(priority: Priority, size: f32) -> Element<'a, Message> {
	container(text(priority.label()).size(size))
		.padding([0, 6])
		.style(move |t: &Theme| {
			let paint = look::priority::paint(priority, t.extended_palette().is_dark, false);
			container::Style {
				background: paint.map(|paint| paint.fill.into()),
				text_color: paint.map(|paint| paint.ink),
				border: Border {
					radius: RADIUS_CONTROL.into(),
					..Default::default()
				},
				..Default::default()
			}
		})
		.into()
}

pub fn secondary(t: &Theme, s: button::Status) -> button::Style {
	let palette = t.extended_palette();
	let card = card_color(t);
	let (background, text_color, edge) = match s {
		button::Status::Hovered => (
			palette.background.weaker.color,
			palette.background.weaker.text,
			palette.background.stronger.color,
		),
		button::Status::Pressed => (
			palette.background.weak.color,
			palette.background.weak.text,
			palette.background.stronger.color,
		),
		button::Status::Disabled => (
			palette.background.base.color,
			palette.secondary.base.color,
			palette.background.neutral.color,
		),
		button::Status::Active => (card.color, card.text, edge_color(t)),
	};
	raised(
		button::Style {
			background: Some(background.into()),
			text_color,
			border: Border {
				color: edge,
				..Default::default()
			},
			..Default::default()
		},
		t,
		s,
	)
}

/// One side of a split button: the filled primary or the plain secondary
/// label, clear at rest so the shell's rounded fill and edge show through, and
/// tinted on its own when hovered or pressed.
pub fn split_half(filled: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
	move |t, s| {
		let mut style = if filled {
			primary(t, s)
		} else {
			secondary(t, s)
		};
		if matches!(s, button::Status::Active | button::Status::Disabled) {
			style.background = None;
		}
		style.border = Border::default();
		style.shadow = Shadow::default();
		style
	}
}

/// The outline, fill, and lift a split button's halves sit in, matching a
/// single primary or secondary button at rest.
pub fn split_shell(filled: bool) -> impl Fn(&Theme) -> container::Style {
	move |t| {
		let style = if filled {
			primary(t, button::Status::Active)
		} else {
			secondary(t, button::Status::Active)
		};
		container::Style {
			background: style.background,
			text_color: Some(style.text_color),
			border: style.border,
			shadow: style.shadow,
			..Default::default()
		}
	}
}

/// A card that is a button: as high off the page as the cards that are not,
/// and higher under the pointer.
pub fn card_button(t: &Theme, s: button::Status) -> button::Style {
	let mut style = secondary(t, s);
	style.border.radius = RADIUS_ROW.into();
	match s {
		button::Status::Active => style.shadow = elevated(t, look::ROW),
		button::Status::Hovered => style.shadow = elevated(t, look::ROW_HOVERED),
		button::Status::Pressed | button::Status::Disabled => {}
	}
	style
}

/// The secondary button with square corners, for buttons flush against the
/// panel's edges, which leave no room for a shadow.
pub fn square(t: &Theme, s: button::Status) -> button::Style {
	let mut style = secondary(t, s);
	style.border.radius = 0.0.into();
	style.shadow = Shadow::default();
	style
}

/// Flat neutral segment in the bottom bar (e.g. Logs).
pub fn footer_neutral(t: &Theme, s: button::Status) -> button::Style {
	let palette = t.extended_palette();
	let card = card_color(t);
	let (background, text_color) = match s {
		button::Status::Hovered => (
			palette.background.weaker.color,
			palette.background.weaker.text,
		),
		button::Status::Pressed => (palette.background.weak.color, palette.background.weak.text),
		button::Status::Disabled => (palette.background.base.color, palette.secondary.base.color),
		button::Status::Active => (card.color, card.text),
	};
	button::Style {
		background: Some(background.into()),
		text_color,
		border: Border::default(),
		..Default::default()
	}
}

/// The Logs button after a failure was written into the log and not yet
/// opened: the same segment, with its fill pulled a little toward red.
pub fn footer_alert(t: &Theme, s: button::Status) -> button::Style {
	let mut style = footer_neutral(t, s);
	if s == button::Status::Disabled {
		return style;
	}
	if let Some(iced::Background::Color(background)) = style.background {
		style.background =
			Some(look::tint(background, t.extended_palette().danger.base.color, 0.25).into());
	}
	style
}

/// A quiet primary tint that keeps the normal button's readable text and edge.
pub fn subtle_primary(t: &Theme, s: button::Status) -> button::Style {
	let mut style = secondary(t, s);
	let amount = match s {
		button::Status::Active => look::TODAY_TINT,
		button::Status::Hovered => look::TODAY_HOVER_TINT,
		button::Status::Pressed => look::TODAY_PRESS_TINT,
		button::Status::Disabled => return style,
	};
	if let Some(iced::Background::Color(background)) = style.background {
		style.background = Some(look::tint(background, t.palette().primary, amount).into());
	}
	style
}

/// A borderless button that fills in when the pointer reaches it.
pub fn ghost(t: &Theme, s: button::Status) -> button::Style {
	let palette = t.extended_palette();
	let (background, edge, text_color) = match s {
		button::Status::Hovered => (
			palette.background.weaker.color,
			palette.background.neutral.color,
			palette.background.weaker.text,
		),
		button::Status::Pressed => (
			palette.background.weak.color,
			palette.background.neutral.color,
			palette.background.weak.text,
		),
		button::Status::Disabled => (
			Color::TRANSPARENT,
			Color::TRANSPARENT,
			palette.secondary.base.color,
		),
		button::Status::Active => (
			Color::TRANSPARENT,
			Color::TRANSPARENT,
			palette.background.base.text,
		),
	};
	button::Style {
		background: Some(background.into()),
		text_color,
		border: Border {
			color: edge,
			width: 1.0,
			radius: RADIUS_CONTROL.into(),
		},
		..Default::default()
	}
}

/// A bare label that fills in under the pointer, with no edge: a log entry's
/// time, which copies the entry.
pub fn bare(t: &Theme, s: button::Status) -> button::Style {
	let mut style = ghost(t, s);
	style.border.width = 0.0;
	style
}

/// A navigation entry: outlined in the accent while its page is on show.
pub fn nav(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
	move |t, s| {
		if !active {
			return ghost(t, s);
		}
		let palette = t.extended_palette();
		let tint = match s {
			button::Status::Active | button::Status::Disabled => palette.primary.weak.color,
			_ => iced::theme::palette::mix(
				palette.primary.weak.color,
				palette.primary.base.color,
				0.2,
			),
		};
		button::Style {
			background: Some(tint.into()),
			text_color: palette.primary.weak.text,
			border: Border {
				color: palette.primary.base.color,
				width: 1.0,
				radius: RADIUS_CONTROL.into(),
			},
			shadow: elevated(t, look::NAV_ACTIVE),
			..Default::default()
		}
	}
}

pub(super) fn nav_edge_color(theme: &Theme) -> Color {
	if crate::theme::is_high_contrast(theme) {
		theme.extended_palette().background.stronger.color
	} else {
		edge_color(theme)
	}
}

pub(super) fn top_nav(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
	let nav = nav(active);
	move |theme, status| {
		let mut style = nav(theme, status);
		style.border.color = nav_edge_color(theme);
		style
	}
}

/// The same for a box in the bar itself, which stands off it. The one whose
/// page is on show is pressed in.
pub(super) fn nav_box(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
	let nav = top_nav(active);
	move |theme, status| {
		let mut style = nav(theme, status);
		if !active {
			style.shadow = elevated(theme, button_elevation(status));
		}
		style
	}
}

fn field_border(theme: &Theme, emphasis: bool) -> Border {
	Border {
		color: if emphasis {
			theme.extended_palette().primary.base.color
		} else {
			edge_color(theme)
		},
		width: 1.0,
		radius: RADIUS_CONTROL.into(),
	}
}

pub fn input_style(
	theme: &Theme,
	status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
	let palette = theme.extended_palette();
	let emphasis = matches!(
		status,
		iced::widget::text_input::Status::Hovered
			| iced::widget::text_input::Status::Focused { .. }
	);
	iced::widget::text_input::Style {
		background: if status == iced::widget::text_input::Status::Disabled {
			palette.background.base.color
		} else {
			card_color(theme).color
		}
		.into(),
		border: field_border(theme, emphasis),
		icon: palette.secondary.base.color,
		placeholder: palette.secondary.base.color,
		value: card_color(theme).text,
		selection: palette.primary.weak.color,
	}
}

/// A title typed in place, which looks like the heading it becomes: no edge
/// or fill until it is pointed at, as a title that is clicked to edit takes on
/// [`ghost`]'s, and the field's own edge while typing.
pub fn title_input_style(
	theme: &Theme,
	status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
	use iced::widget::text_input::Status;
	let palette = theme.extended_palette();
	let mut style = input_style(theme, status);
	match status {
		Status::Active | Status::Disabled => {
			style.background = Color::TRANSPARENT.into();
			style.border.color = Color::TRANSPARENT;
		}
		Status::Hovered => {
			style.background = palette.background.weaker.color.into();
			style.border.color = palette.background.neutral.color;
		}
		Status::Focused { .. } => {}
	}
	style
}

/// A text box whose edge and fill only show while it is pointed at or typed
/// into, as [`title_input_style`].
pub fn quiet_editor_style(
	theme: &Theme,
	status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
	use iced::widget::text_editor::Status;
	let mut style = editor_style(theme, status);
	if matches!(status, Status::Active | Status::Disabled) {
		style.background = Color::TRANSPARENT.into();
		style.border.color = Color::TRANSPARENT;
	}
	style
}

pub fn editor_style(
	theme: &Theme,
	status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
	let palette = theme.extended_palette();
	let emphasis = matches!(
		status,
		iced::widget::text_editor::Status::Hovered
			| iced::widget::text_editor::Status::Focused { .. }
	);
	iced::widget::text_editor::Style {
		background: if status == iced::widget::text_editor::Status::Disabled {
			palette.background.base.color
		} else {
			card_color(theme).color
		}
		.into(),
		border: field_border(theme, emphasis),
		placeholder: palette.secondary.base.color,
		value: card_color(theme).text,
		selection: palette.primary.weak.color,
	}
}

pub fn pick_list_style(
	theme: &Theme,
	status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
	let palette = theme.extended_palette();
	iced::widget::pick_list::Style {
		text_color: card_color(theme).text,
		placeholder_color: palette.secondary.base.color,
		handle_color: palette.secondary.base.color,
		background: card_color(theme).color.into(),
		border: field_border(theme, status != iced::widget::pick_list::Status::Active),
	}
}

/// A dropdown that reads as its value until it is pointed at or open.
fn quiet_pick_list_style(
	theme: &Theme,
	status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
	let mut style = pick_list_style(theme, status);
	if status == iced::widget::pick_list::Status::Active {
		style.background = Color::TRANSPARENT.into();
		style.border.color = Color::TRANSPARENT;
	}
	style
}

pub fn menu_style(theme: &Theme) -> iced::widget::overlay::menu::Style {
	let accent = theme.extended_palette().primary.weak;
	iced::widget::overlay::menu::Style {
		background: card_color(theme).color.into(),
		border: Border {
			color: edge_color(theme),
			width: 1.0,
			radius: RADIUS_CONTROL.into(),
		},
		text_color: card_color(theme).text,
		selected_text_color: accent.text,
		selected_background: accent.color.into(),
		shadow: elevated(theme, look::MENU),
	}
}

pub fn scrollable_style(
	theme: &Theme,
	status: iced::widget::scrollable::Status,
) -> iced::widget::scrollable::Style {
	let palette = theme.extended_palette();
	let base = iced::widget::scrollable::default(theme, status);
	let rail = |hovered: bool| iced::widget::scrollable::Rail {
		background: None,
		border: Border::default(),
		scroller: iced::widget::scrollable::Scroller {
			background: if hovered {
				palette.background.stronger.color
			} else {
				palette.background.strong.color
			}
			.into(),
			border: Border {
				radius: RADIUS_ROUND.into(),
				..Default::default()
			},
		},
	};
	let (vertical, horizontal) = match status {
		iced::widget::scrollable::Status::Active { .. } => (false, false),
		iced::widget::scrollable::Status::Hovered {
			is_vertical_scrollbar_hovered,
			is_horizontal_scrollbar_hovered,
			..
		} => (
			is_vertical_scrollbar_hovered,
			is_horizontal_scrollbar_hovered,
		),
		iced::widget::scrollable::Status::Dragged {
			is_vertical_scrollbar_dragged,
			is_horizontal_scrollbar_dragged,
			..
		} => (
			is_vertical_scrollbar_dragged,
			is_horizontal_scrollbar_dragged,
		),
	};
	iced::widget::scrollable::Style {
		vertical_rail: rail(vertical),
		horizontal_rail: rail(horizontal),
		gap: None,
		..base
	}
}

pub fn checkbox_style(
	theme: &Theme,
	status: iced::widget::checkbox::Status,
) -> iced::widget::checkbox::Style {
	let palette = theme.extended_palette();
	let (is_checked, hovered, disabled) = match status {
		iced::widget::checkbox::Status::Active { is_checked } => (is_checked, false, false),
		iced::widget::checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
		iced::widget::checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
	};
	let accent = palette.primary.base;
	iced::widget::checkbox::Style {
		background: if is_checked {
			accent.color.scale_alpha(if disabled { 0.5 } else { 1.0 })
		} else {
			card_color(theme).color
		}
		.into(),
		icon_color: accent.text,
		border: Border {
			color: if is_checked || hovered {
				accent.color
			} else {
				palette.background.stronger.color
			},
			width: 1.5,
			radius: RADIUS_SMALL.into(),
		},
		text_color: None,
	}
}

/// A round choice in the accent, matching [`checkbox_style`].
pub fn radio_style(
	theme: &Theme,
	status: iced::widget::radio::Status,
) -> iced::widget::radio::Style {
	let palette = theme.extended_palette();
	let (is_selected, hovered) = match status {
		iced::widget::radio::Status::Active { is_selected } => (is_selected, false),
		iced::widget::radio::Status::Hovered { is_selected } => (is_selected, true),
	};
	let accent = palette.primary.base.color;
	iced::widget::radio::Style {
		background: card_color(theme).color.into(),
		dot_color: accent,
		border_width: 1.5,
		border_color: if is_selected || hovered {
			accent
		} else {
			palette.background.stronger.color
		},
		text_color: None,
	}
}

pub fn toggler_style(
	theme: &Theme,
	status: iced::widget::toggler::Status,
) -> iced::widget::toggler::Style {
	let palette = theme.extended_palette();
	let on = matches!(
		status,
		iced::widget::toggler::Status::Active { is_toggled: true }
			| iced::widget::toggler::Status::Hovered { is_toggled: true }
			| iced::widget::toggler::Status::Disabled { is_toggled: true }
	);
	let edge = if on {
		palette.primary.strong.color
	} else {
		palette.background.stronger.color
	};
	iced::widget::toggler::Style {
		background: if on {
			palette.primary.base.color
		} else {
			palette.background.weak.color
		}
		.into(),
		background_border_width: 1.0,
		background_border_color: edge,
		foreground: card_color(theme).color.into(),
		foreground_border_width: 1.0,
		foreground_border_color: edge,
		text_color: None,
		border_radius: None,
		padding_ratio: 0.1,
	}
}

pub fn slider_style(
	theme: &Theme,
	status: iced::widget::slider::Status,
) -> iced::widget::slider::Style {
	let palette = theme.extended_palette();
	iced::widget::slider::Style {
		rail: iced::widget::slider::Rail {
			backgrounds: (
				palette.primary.base.color.into(),
				palette.background.neutral.color.into(),
			),
			width: 4.0,
			border: Border {
				radius: RADIUS_ROUND.into(),
				..Default::default()
			},
		},
		handle: iced::widget::slider::Handle {
			shape: iced::widget::slider::HandleShape::Circle { radius: 7.0 },
			background: card_color(theme).color.into(),
			border_width: if status == iced::widget::slider::Status::Active {
				1.0
			} else {
				2.0
			},
			border_color: palette.primary.base.color,
		},
	}
}

// The themed constructors. A style set here applies everywhere the widget is
// used, and a call site can still override it with its own `.style`.

/// The main action of a form or page.
pub fn action_button<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> button::Button<'a, M> {
	button(content).style(primary)
}

/// A supporting action.
pub fn quiet_button<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> button::Button<'a, M> {
	button(content).style(secondary)
}

pub fn text_input<'a, M: Clone + 'a>(
	placeholder: &str,
	value: &str,
) -> iced::widget::text_input::TextInput<'a, M, Theme, iced::Renderer> {
	iced::widget::text_input(placeholder, value).style(input_style)
}

/// A centered number field with `−` and `+` on either side, inside one
/// outline. `None` disables its button.
pub fn stepper<'a, M: Clone + 'a>(
	input: iced::widget::text_input::TextInput<'a, M, Theme, iced::Renderer>,
	size: f32,
	on_increment: Option<M>,
	on_decrement: Option<M>,
) -> Element<'a, M> {
	let step = |glyph: &'static str, radius, on_press: Option<M>| {
		button(
			text(glyph)
				.size(size + 2.0)
				.center()
				.width(Fill)
				.height(Fill),
		)
		.padding(0)
		.width(24)
		.height(Fill)
		.style(move |theme, status| {
			let mut style = ghost(theme, status);
			style.border = Border {
				radius,
				..Border::default()
			};
			if status == button::Status::Disabled {
				style.text_color = style.text_color.scale_alpha(0.65);
			}
			style
		})
		.on_press_maybe(on_press)
	};
	let corner = RADIUS_CONTROL - 1.0;
	container(
		row![
			step("−", iced::border::left(corner), on_decrement),
			rule::vertical(1),
			input
				.style(stepper_input_style)
				.align_x(iced::Center)
				.padding([5, 3])
				.width(Fill),
			rule::vertical(1),
			step("+", iced::border::right(corner), on_increment),
		]
		.height(iced::Shrink),
	)
	.padding(1)
	.style(stepper_frame)
	.into()
}

fn stepper_frame(theme: &Theme) -> container::Style {
	container::Style {
		background: Some(card_color(theme).color.into()),
		border: field_border(theme, false),
		..Default::default()
	}
}

fn stepper_input_style(
	theme: &Theme,
	status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
	let mut style = input_style(theme, status);
	style.background = Color::TRANSPARENT.into();
	style.border = if matches!(status, iced::widget::text_input::Status::Focused { .. }) {
		Border {
			radius: 0.0.into(),
			..style.border
		}
	} else {
		Border::default()
	};
	style
}

type MultilineEditor<'a, M> = iced::widget::text_editor::TextEditor<
	'a,
	iced::advanced::text::highlighter::PlainText,
	M,
	Theme,
	iced::Renderer,
>;

pub fn text_editor<'a, M: Clone + 'a>(
	content: &'a iced::widget::text_editor::Content,
) -> MultilineEditor<'a, M> {
	multiline_editor(content, |_| None)
}

pub fn text_editor_with_history<'a, M: Clone + 'a>(
	content: &'a crate::editor::Content,
	on_action: impl Fn(crate::editor::Action) -> M + Clone + 'a,
) -> MultilineEditor<'a, M> {
	use crate::editor::Action;
	use iced::widget::text_editor::{Binding, Status};

	let on_shortcut = on_action.clone();
	multiline_editor(&content.raw, move |press| {
		if !matches!(press.status, Status::Focused { .. })
			|| !press.modifiers.command()
			|| press.modifiers.alt()
		{
			return None;
		}
		let action = match (
			press.key.to_latin(press.physical_key)?.to_ascii_lowercase(),
			press.modifiers.shift(),
		) {
			('z', false) => Action::Undo,
			('z', true) | ('y', false) => Action::Redo,
			_ => return None,
		};
		Some(Binding::Custom(on_shortcut(action)))
	})
	.on_action(move |action| on_action(Action::Editor(action)))
}

pub(crate) fn multiline_editor<'a, M: Clone + 'a>(
	content: &'a iced::widget::text_editor::Content,
	extra_binding: impl Fn(
		&iced::widget::text_editor::KeyPress,
	) -> Option<iced::widget::text_editor::Binding<M>>
	+ 'a,
) -> MultilineEditor<'a, M> {
	use iced::keyboard::{Key, key::Named};
	use iced::widget::text_editor::{Binding, Motion, Status};

	iced::widget::text_editor(content)
		.style(editor_style)
		.key_binding(move |press| {
			if let Some(binding) = extra_binding(&press) {
				return Some(binding);
			}
			if matches!(press.status, Status::Focused { .. })
				&& press.key == Key::Named(Named::Backspace)
				&& press.modifiers.control()
				&& !press.modifiers.alt()
				&& !press.modifiers.logo()
			{
				let cursor = content.cursor();
				if cursor
					.selection
					.is_some_and(|anchor| anchor != cursor.position)
				{
					Some(Binding::Backspace)
				} else {
					// Iced 0.14 lacks a word-delete binding; reuse its word motion.
					Some(Binding::Sequence(vec![
						Binding::Select(Motion::WordLeft),
						Binding::Backspace,
					]))
				}
			} else {
				Binding::from_key_press(press)
			}
		})
}

pub fn pick_list<'a, T, L, V, M>(
	options: L,
	selected: Option<V>,
	on_selected: impl Fn(T) -> M + 'a,
) -> PickList<'a, T, L, V, M>
where
	T: ToString + PartialEq + Clone + 'a,
	L: std::borrow::Borrow<[T]> + 'a,
	V: std::borrow::Borrow<T> + 'a,
	M: Clone + 'a,
{
	PickList {
		inner: iced::widget::pick_list(options, selected, on_selected)
			.style(pick_list_style)
			.menu_style(menu_style),
		raised: true,
	}
}

/// A dropdown, as high off the page as the buttons beside it. Iced's own casts
/// no shadow.
pub struct PickList<'a, T, L, V, M>
where
	T: ToString + PartialEq + Clone,
	L: std::borrow::Borrow<[T]> + 'a,
	V: std::borrow::Borrow<T> + 'a,
{
	inner: iced::widget::PickList<'a, T, L, V, M, Theme, Renderer>,
	raised: bool,
}

impl<'a, T, L, V, M> PickList<'a, T, L, V, M>
where
	T: ToString + PartialEq + Clone + 'a,
	L: std::borrow::Borrow<[T]> + 'a,
	V: std::borrow::Borrow<T> + 'a,
	M: Clone + 'a,
{
	fn with(
		self,
		change: impl FnOnce(
			iced::widget::PickList<'a, T, L, V, M, Theme, Renderer>,
		) -> iced::widget::PickList<'a, T, L, V, M, Theme, Renderer>,
	) -> Self {
		Self {
			inner: change(self.inner),
			..self
		}
	}

	pub fn placeholder(self, placeholder: impl Into<String>) -> Self {
		self.with(|inner| inner.placeholder(placeholder))
	}

	pub fn width(self, width: impl Into<iced::Length>) -> Self {
		self.with(|inner| inner.width(width))
	}

	pub fn padding(self, padding: impl Into<iced::Padding>) -> Self {
		self.with(|inner| inner.padding(padding))
	}

	pub fn text_size(self, size: impl Into<iced::Pixels>) -> Self {
		self.with(|inner| inner.text_size(size))
	}

	pub fn text_line_height(self, height: impl Into<text::LineHeight>) -> Self {
		self.with(|inner| inner.text_line_height(height))
	}

	/// Reads as its value, flat on the page, until it is pointed at or open.
	pub fn quiet(self) -> Self {
		Self {
			raised: false,
			..self.with(|inner| inner.style(quiet_pick_list_style))
		}
	}
}

impl<'a, T, L, V, M> From<PickList<'a, T, L, V, M>> for Element<'a, M>
where
	T: ToString + PartialEq + Clone + 'a,
	L: std::borrow::Borrow<[T]> + 'a,
	V: std::borrow::Borrow<T> + 'a,
	M: Clone + 'a,
{
	fn from(list: PickList<'a, T, L, V, M>) -> Self {
		if list.raised {
			container(list.inner).style(beneath_button).into()
		} else {
			list.inner.into()
		}
	}
}

/// The shadow of a button, for what stands on a page as one does but has no
/// shadow of its own.
pub fn beneath_button(theme: &Theme) -> container::Style {
	container::Style {
		border: Border::default().rounded(RADIUS_CONTROL),
		shadow: elevated(theme, look::BUTTON),
		..Default::default()
	}
}

/// How wide a scrollbar is drawn.
pub const SCROLLBAR_WIDTH: f32 = 6.0;
/// The room on either side of a scrollbar, between it and the content and
/// between it and the edge of the pane it runs along.
pub const SCROLLBAR_MARGIN: f32 = 3.0;
/// The width a scrollbar takes beside its content, margins included.
pub const SCROLLBAR_GUTTER: f32 = SCROLLBAR_WIDTH + SCROLLBAR_MARGIN * 2.0;

/// The one look every scrollbar in the app shares: a narrow bar with a little
/// room on either side.
pub fn scrollbar() -> iced::widget::scrollable::Scrollbar {
	iced::widget::scrollable::Scrollbar::new()
		.width(SCROLLBAR_WIDTH)
		.scroller_width(SCROLLBAR_WIDTH)
		.margin(SCROLLBAR_MARGIN)
}

/// A vertical scroller whose bar takes room of its own beside the content, but
/// only while there is something to scroll. When everything fits the content
/// keeps the full width.
///
/// The bar runs along the scroller's own right edge, so a scroller inside a
/// padded card draws it inside that padding; [`scroll_pane`] puts it on the
/// card's edge instead.
pub fn scrollable<'a, M: 'a>(
	content: impl Into<Element<'a, M>>,
) -> iced::widget::scrollable::Scrollable<'a, M, Theme, iced::Renderer> {
	iced::widget::scrollable(content)
		.direction(iced::widget::scrollable::Direction::Vertical(
			scrollbar().spacing(0),
		))
		.style(scrollable_style)
}

/// A [`scrollable`] that pads its content itself, for a scroller that fills a
/// card or panel: its bar then runs along the edge of the card, as the time
/// grids' do, rather than inside padding around the scroller.
///
/// The bar sits in the content's right padding and takes only what more room
/// it needs while there is something to scroll, so the content is never
/// further from the bar than [`SCROLLBAR_MARGIN`] beyond that padding.
pub fn scroll_pane<'a, M: 'a>(
	content: impl Into<Element<'a, M>>,
	padding: impl Into<iced::Padding>,
) -> iced::widget::scrollable::Scrollable<'a, M, Theme, iced::Renderer> {
	let padding = padding.into();
	iced::widget::scrollable(container(content).padding(padding))
		.direction(iced::widget::scrollable::Direction::Vertical(
			// A negative spacing gives back the part of the bar's room that the
			// right padding already leaves free.
			scrollbar().spacing(-padding.right.min(SCROLLBAR_GUTTER)),
		))
		.style(scrollable_style)
}

/// Scrolls `scroller` just enough to show the whole of the container `row`.
pub fn reveal(row: iced::widget::Id, scroller: iced::widget::Id) -> iced::Task<Message> {
	use iced::advanced::widget::operation::{Operation, Outcome, scrollable};
	use iced::{Rectangle, Vector, widget::Id};

	struct Reveal {
		row: Id,
		scroller: Id,
		pane: Option<(Rectangle, Vector)>,
		bounds: Option<Rectangle>,
	}

	impl Operation<Message> for Reveal {
		fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
			operate(self);
		}

		fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
			if id == Some(&self.row) {
				self.bounds = Some(bounds);
			}
		}

		fn scrollable(
			&mut self,
			id: Option<&Id>,
			bounds: Rectangle,
			_content: Rectangle,
			translation: Vector,
			_state: &mut dyn scrollable::Scrollable,
		) {
			if id == Some(&self.scroller) {
				self.pane = Some((bounds, translation));
			}
		}

		fn finish(&self) -> Outcome<Message> {
			let (Some((pane, translation)), Some(row)) = (self.pane, self.bounds) else {
				return Outcome::None;
			};
			let top = row.y - translation.y;
			let (above, below) = (pane.y - top, top + row.height - pane.y - pane.height);
			let y = if above > 0.0 {
				translation.y - above - 8.0
			} else if below > 0.0 {
				translation.y + below + 8.0
			} else {
				return Outcome::None;
			};
			Outcome::Chain(Box::new(scrollable::scroll_to(
				self.scroller.clone(),
				scrollable::AbsoluteOffset {
					x: None,
					y: Some(y.max(0.0)),
				},
			)))
		}
	}

	iced::advanced::widget::operate(Reveal {
		row,
		scroller,
		pane: None,
		bounds: None,
	})
}

/// The padding of a pane whose [`scroll_pane`] runs along its right edge: all
/// of `padding` but the right side, which the scroller and the pane's other
/// parts, through [`inset_right`], each pad themselves.
pub fn edge_padding(padding: f32) -> iced::Padding {
	iced::Padding::new(padding).right(0.0)
}

/// The free space around the last part of a page padded with [`edge_padding`]:
/// the page's own padding, and the gap to what is above.
pub fn page_room(metrics: &Metrics) -> iced::Padding {
	iced::Padding::new(metrics.padding).top(metrics.spacing)
}

/// A [`scroll_pane`] of cards in a page padded with [`edge_padding`]. Once
/// there is something to scroll, a scroller cuts off whatever is past its
/// edges, shadows included, so this one reaches out over the `room` around it
/// and keeps its content where it was.
pub fn card_pane<'a, M: 'a>(
	content: impl Into<Element<'a, M>>,
	room: iced::Padding,
	id: impl Into<Option<iced::widget::Id>>,
) -> container::Container<'a, M, Theme, Renderer> {
	let mut pane = scroll_pane(content, room).width(Fill).height(Fill);
	if let Some(id) = id.into() {
		pane = pane.id(id);
	}
	// The right side is the scroller's already.
	container(pane)
		.padding(iced::Padding {
			top: -room.top,
			right: 0.0,
			bottom: -room.bottom,
			left: -room.left,
		})
		.width(Fill)
		.height(Fill)
}

/// A part of a pane padded with [`edge_padding`], kept as far from the pane's
/// right edge as the content of the pane's [`scroll_pane`].
pub fn inset_right<'a, M: 'a>(
	content: impl Into<Element<'a, M>>,
	padding: f32,
) -> container::Container<'a, M, Theme, Renderer> {
	container(content).padding(iced::Padding::ZERO.right(padding))
}

/// A vertical scroller whose bar floats over the content, for time grids
/// whose columns have to stay lined up with headings outside the scroller.
pub fn overlaid_scrollable<'a, M: 'a>(
	content: impl Into<Element<'a, M>>,
) -> iced::widget::scrollable::Scrollable<'a, M, Theme, iced::Renderer> {
	iced::widget::scrollable(content)
		.direction(iced::widget::scrollable::Direction::Vertical(scrollbar()))
		.style(scrollable_style)
}

/// A header above a [`scrollable`] or [`scroll_pane`] whose right edge moves in
/// with the list's while the list's scrollbar is shown, so columns in the
/// header stay over the columns of the rows below. The list's content has to
/// fill its width.
pub fn scroll_header<'a, M: 'a>(
	header: impl Into<Element<'a, M>>,
	list: impl Into<Element<'a, M>>,
	spacing: f32,
) -> Element<'a, M> {
	Element::new(ScrollHeader {
		children: [header.into(), list.into()],
		spacing,
	})
}

struct ScrollHeader<'a, M> {
	children: [Element<'a, M>; 2],
	spacing: f32,
}

impl<M> Widget<M, Theme, Renderer> for ScrollHeader<'_, M> {
	fn children(&self) -> Vec<Tree> {
		self.children.iter().map(Tree::new).collect()
	}
	fn diff(&self, tree: &mut Tree) {
		tree.diff_children(&self.children);
	}
	fn size(&self) -> iced::Size<iced::Length> {
		iced::Size::new(Fill, Fill)
	}
	fn layout(
		&mut self,
		tree: &mut Tree,
		renderer: &Renderer,
		limits: &layout::Limits,
	) -> layout::Node {
		let max = limits.max();
		let [header, list] = &mut self.children;
		let [header_tree, list_tree] = &mut tree.children[..] else {
			unreachable!("a scroll header has two children");
		};
		let mut lay_out_header = |width: f32| {
			header.as_widget_mut().layout(
				header_tree,
				renderer,
				&layout::Limits::new(iced::Size::ZERO, iced::Size::new(width, max.height)),
			)
		};
		let mut header_node = lay_out_header(max.width);
		let top = header_node.size().height + self.spacing;
		let list_node = list.as_widget_mut().layout(
			list_tree,
			renderer,
			&layout::Limits::new(
				iced::Size::ZERO,
				iced::Size::new(max.width, (max.height - top).max(0.0)),
			),
		);
		// Whatever room the shown bar takes from the list's content.
		let gutter = list_node
			.children()
			.first()
			.filter(|content| content.size().height > list_node.size().height)
			.map_or(0.0, |content| list_node.size().width - content.size().width);
		if gutter > 0.0 {
			header_node = lay_out_header((max.width - gutter).max(0.0));
		}
		let height = top + list_node.size().height;
		layout::Node::with_children(
			iced::Size::new(max.width, height),
			vec![header_node, list_node.move_to(iced::Point::new(0.0, top))],
		)
	}
	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &iced::Rectangle,
	) {
		for ((child, tree), layout) in self
			.children
			.iter()
			.zip(&tree.children)
			.zip(layout.children())
		{
			child
				.as_widget()
				.draw(tree, renderer, theme, style, layout, cursor, viewport);
		}
	}
	fn operate(
		&mut self,
		tree: &mut Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn Operation,
	) {
		operation.traverse(&mut |operation| {
			for ((child, tree), layout) in self
				.children
				.iter_mut()
				.zip(&mut tree.children)
				.zip(layout.children())
			{
				child
					.as_widget_mut()
					.operate(tree, layout, renderer, operation);
			}
		});
	}
	fn update(
		&mut self,
		tree: &mut Tree,
		event: &iced::Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, M>,
		viewport: &iced::Rectangle,
	) {
		for ((child, tree), layout) in self
			.children
			.iter_mut()
			.zip(&mut tree.children)
			.zip(layout.children())
		{
			child.as_widget_mut().update(
				tree, event, layout, cursor, renderer, clipboard, shell, viewport,
			);
		}
	}
	fn mouse_interaction(
		&self,
		tree: &Tree,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &iced::Rectangle,
		renderer: &Renderer,
	) -> mouse::Interaction {
		self.children
			.iter()
			.zip(&tree.children)
			.zip(layout.children())
			.map(|((child, tree), layout)| {
				child
					.as_widget()
					.mouse_interaction(tree, layout, cursor, viewport, renderer)
			})
			.max()
			.unwrap_or_default()
	}
	fn overlay<'b>(
		&'b mut self,
		tree: &'b mut Tree,
		layout: Layout<'b>,
		renderer: &Renderer,
		viewport: &iced::Rectangle,
		translation: iced::Vector,
	) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
		iced::advanced::overlay::from_children(
			&mut self.children,
			tree,
			layout,
			renderer,
			viewport,
			translation,
		)
	}
}

pub fn checkbox<'a, M: 'a>(
	is_checked: bool,
) -> iced::widget::checkbox::Checkbox<'a, M, Theme, iced::Renderer> {
	iced::widget::checkbox(is_checked).style(checkbox_style)
}

pub fn toggler<'a, M: 'a>(
	is_checked: bool,
) -> iced::widget::toggler::Toggler<'a, M, Theme, iced::Renderer> {
	iced::widget::toggler(is_checked).style(toggler_style)
}

pub fn slider<'a, T, M>(
	range: std::ops::RangeInclusive<T>,
	value: T,
	on_change: impl Fn(T) -> M + 'a,
) -> iced::widget::slider::Slider<'a, T, M, Theme>
where
	T: Copy + From<u8> + PartialOrd,
	M: Clone + 'a,
{
	iced::widget::slider(range, value, on_change).style(slider_style)
}

/// Shows the normal arrow where a widget reports [`mouse::Interaction::Idle`],
/// such as `opaque` or a disabled text input. `iced_layershell` draws that
/// interaction as the busy spinner. Wrap the root of a layer surface's view: the
/// layers of a stack still need to see `Idle` to stop hovers reaching those below.
///
/// An overlay's `Idle` is turned into [`IDLE_OVERLAY`] instead: anything but
/// `None` keeps the widgets beneath it from being hovered through it.
pub fn arrow_when_idle<'a, M: 'a>(content: Element<'a, M>) -> Element<'a, M> {
	Element::new(ArrowWhenIdle { content })
}

struct ArrowWhenIdle<'a, M> {
	content: Element<'a, M>,
}

impl<M> Widget<M, Theme, Renderer> for ArrowWhenIdle<'_, M> {
	crate::ui::delegate::delegate!(M, content, same;
		tag, state, children, diff, size, layout, draw, operate, update);

	fn mouse_interaction(
		&self,
		tree: &Tree,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &iced::Rectangle,
		renderer: &Renderer,
	) -> mouse::Interaction {
		match self
			.content
			.as_widget()
			.mouse_interaction(tree, layout, cursor, viewport, renderer)
		{
			mouse::Interaction::Idle => mouse::Interaction::None,
			interaction => interaction,
		}
	}

	fn overlay<'b>(
		&'b mut self,
		tree: &'b mut Tree,
		layout: Layout<'b>,
		renderer: &Renderer,
		viewport: &iced::Rectangle,
		translation: iced::Vector,
	) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
		self.content
			.as_widget_mut()
			.overlay(tree, layout, renderer, viewport, translation)
			.map(arrow_when_idle_overlay)
	}
}

/// What an overlay's `Idle` becomes on a layer surface. `iced_layershell` has
/// no shape for it but the default arrow, and over a menu it would still be
/// the right one if it ever got its own.
pub const IDLE_OVERLAY: mouse::Interaction = mouse::Interaction::ContextMenu;

fn arrow_when_idle_overlay<'a, M: 'a>(
	inner: iced::advanced::overlay::Element<'a, M, Theme, Renderer>,
) -> iced::advanced::overlay::Element<'a, M, Theme, Renderer> {
	iced::advanced::overlay::Element::new(Box::new(ArrowWhenIdleOverlay { inner }))
}

struct ArrowWhenIdleOverlay<'a, M> {
	inner: iced::advanced::overlay::Element<'a, M, Theme, Renderer>,
}

impl<'a, M: 'a> iced::advanced::Overlay<M, Theme, Renderer> for ArrowWhenIdleOverlay<'a, M> {
	fn layout(&mut self, renderer: &Renderer, bounds: iced::Size) -> layout::Node {
		self.inner.as_overlay_mut().layout(renderer, bounds)
	}
	fn draw(
		&self,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
	) {
		self.inner
			.as_overlay()
			.draw(renderer, theme, style, layout, cursor);
	}
	fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
		self.inner
			.as_overlay_mut()
			.operate(layout, renderer, operation);
	}
	fn update(
		&mut self,
		event: &iced::Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, M>,
	) {
		self.inner
			.as_overlay_mut()
			.update(event, layout, cursor, renderer, clipboard, shell);
	}
	fn mouse_interaction(
		&self,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
	) -> mouse::Interaction {
		match self
			.inner
			.as_overlay()
			.mouse_interaction(layout, cursor, renderer)
		{
			mouse::Interaction::Idle => IDLE_OVERLAY,
			interaction => interaction,
		}
	}
	fn overlay<'b>(
		&'b mut self,
		layout: Layout<'b>,
		renderer: &Renderer,
	) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
		self.inner
			.as_overlay_mut()
			.overlay(layout, renderer)
			.map(arrow_when_idle_overlay)
	}
	fn index(&self) -> f32 {
		self.inner.as_overlay().index()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::EventEditMessage;
	use iced::advanced::renderer::Headless;

	#[test]
	fn applying_clock_time_closes_the_clock_popover() {
		let mut state = State::blank();
		state.clock_open = Some("event:start".into());

		let _ = update(&mut state, Action::ClockTime(Box::new(Message::Ignored)));

		assert_eq!(state.clock_open, None);
	}

	#[test]
	fn opaque_areas_show_the_arrow_and_still_cover_the_layers_below() {
		let view: Element<'_, Message> = arrow_when_idle(
			stack![
				mouse_area(Space::new().width(Fill).height(Fill))
					.interaction(mouse::Interaction::Pointer),
				iced::widget::opaque(Space::new().width(Fill).height(Fill)),
			]
			.into(),
		);
		let mut renderer = iced::futures::executor::block_on(Renderer::new(
			iced::Font::DEFAULT,
			iced::Pixels(16.0),
			Some("tiny-skia"),
		))
		.unwrap();
		let mut ui = iced_runtime::UserInterface::build(
			view,
			iced::Size::new(100.0, 100.0),
			iced_runtime::user_interface::Cache::default(),
			&mut renderer,
		);
		let position = iced::Point::new(50.0, 50.0);
		let (state, _) = ui.update(
			&[iced::Event::Mouse(mouse::Event::CursorMoved { position })],
			mouse::Cursor::Available(position),
			&mut renderer,
			&mut iced::advanced::clipboard::Null,
			&mut Vec::new(),
		);
		assert!(matches!(
			state,
			iced_runtime::user_interface::State::Updated {
				mouse_interaction: mouse::Interaction::None,
				..
			}
		));
	}

	#[test]
	fn an_open_menu_shows_the_arrow_over_its_card_and_covers_what_is_below() {
		let menu = super::super::anchored_menu::anchored_dropdown(
			Space::new().width(20).height(20),
			iced::widget::opaque(Space::new().width(Fill).height(60)),
			true,
			Message::EventEdit(EventEditMessage::ColorMenuClosed),
			80.0,
		);
		let view: Element<'_, Message> = arrow_when_idle(
			stack![
				mouse_area(Space::new().width(Fill).height(Fill))
					.interaction(mouse::Interaction::Text),
				container(menu).align_right(Fill),
			]
			.into(),
		);
		let mut renderer = iced::futures::executor::block_on(Renderer::new(
			iced::Font::DEFAULT,
			iced::Pixels(16.0),
			Some("tiny-skia"),
		))
		.unwrap();
		let mut ui = iced_runtime::UserInterface::build(
			view,
			iced::Size::new(100.0, 100.0),
			iced_runtime::user_interface::Cache::default(),
			&mut renderer,
		);
		// Inside the card, which hangs below the button at the right edge.
		let position = iced::Point::new(60.0, 50.0);
		let (state, _) = ui.update(
			&[iced::Event::Mouse(mouse::Event::CursorMoved { position })],
			mouse::Cursor::Available(position),
			&mut renderer,
			&mut iced::advanced::clipboard::Null,
			&mut Vec::new(),
		);
		assert!(matches!(
			state,
			iced_runtime::user_interface::State::Updated {
				mouse_interaction: IDLE_OVERLAY,
				..
			}
		));
	}

	#[test]
	fn a_failure_pulls_the_logs_button_a_little_toward_red() {
		let catalog = crate::theme::Catalog::built_in();
		for name in ["Light", "Dark"] {
			let theme = &catalog.get(name).unwrap().theme;
			let danger = theme.extended_palette().danger.base.color;
			for status in [
				button::Status::Active,
				button::Status::Hovered,
				button::Status::Pressed,
			] {
				let plain = color_of(footer_neutral(theme, status));
				let alert = color_of(footer_alert(theme, status));
				assert!(
					distance(alert, danger) < distance(plain, danger),
					"{name} {status:?}: alert {alert:?} is no closer to red than {plain:?}"
				);
				assert!(
					distance(alert, plain) < distance(alert, danger),
					"{name} {status:?}: tint is too strong ({alert:?} vs {plain:?})"
				);
			}
		}
	}

	fn color_of(style: button::Style) -> Color {
		match style.background {
			Some(iced::Background::Color(color)) => color,
			other => panic!("button fill was {other:?}"),
		}
	}

	fn distance(a: Color, b: Color) -> f32 {
		let dr = a.r - b.r;
		let dg = a.g - b.g;
		let db = a.b - b.b;
		(dr * dr + dg * dg + db * db).sqrt()
	}

	#[test]
	fn high_contrast_neutral_buttons_keep_readable_text_in_each_active_state() {
		let catalog = crate::theme::Catalog::built_in();
		for name in ["Light high contrast", "Dark high contrast"] {
			let theme = &catalog.get(name).unwrap().theme;
			for status in [
				button::Status::Active,
				button::Status::Hovered,
				button::Status::Pressed,
			] {
				let style = secondary(theme, status);
				let Some(iced::Background::Color(background)) = style.background else {
					panic!("{name}: missing button fill");
				};
				assert!(
					background.relative_contrast(style.text_color) >= 4.5,
					"{name}: button text"
				);
			}
			// Secondary palette colors also carry form labels and placeholders.
			assert!(
				theme
					.palette()
					.background
					.relative_contrast(theme.extended_palette().secondary.base.color)
					>= 4.5,
				"{name}: muted text"
			);
		}
	}

	#[test]
	fn split_buttons_draw_labels_and_chevrons_that_stand_out_from_their_fill() {
		let catalog = crate::theme::Catalog::built_in();
		for (hue, name) in zenosyne_core::theme::calendar::Hue::ALL
			.into_iter()
			.flat_map(|hue| catalog.names().into_iter().map(move |name| (hue, name)))
		{
			let theme = &catalog.resolve_hue(&name, hue).theme;
			let name = format!("{name} {hue:?}");
			let palette = theme.extended_palette();
			// The Save side's chevron and divider use the filled accent's label;
			// the Delete side's use the page text.
			for (filled, mark) in [
				(true, palette.primary.base.text),
				(false, palette.background.base.text),
			] {
				let Some(iced::Background::Color(fill)) = split_shell(filled)(theme).background
				else {
					panic!("{name}: missing split fill");
				};
				let label = split_half(filled)(theme, button::Status::Active).text_color;
				for (what, color) in [("label", label), ("chevron", mark)] {
					assert!(
						fill.relative_contrast(color) >= 3.0,
						"{name}: split {what} on {} fill",
						if filled { "save" } else { "delete" }
					);
				}
			}
		}
	}

	fn picker(value: &str, with_time: bool) -> Picker {
		let day = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
		Picker {
			value: value.into(),
			month: crate::calendar::first_of_month(day),
			focus: day,
			change: Arc::new(|v0| Message::EventEdit(EventEditMessage::EventEditDateChanged(v0))),
			optional: true,
			with_time,
			time: NaiveTime::from_hms_opt(23, 47, 0),
		}
	}
	#[test]
	fn selecting_dates_preserves_optional_time_and_minute_precision() {
		let p = picker("", true);
		assert_eq!(p.selected_value(p.focus), "2028-02-29 23:47");
		let p = picker("", false);
		assert_eq!(p.selected_value(p.focus), "2028-02-29");
	}
	#[test]
	fn calendar_navigation_crosses_month_and_year_boundaries() {
		let mut state = State::blank();
		let _ = update(&mut state, Action::Open(picker("", false)));
		let _ = update(&mut state, Action::Move(1));
		assert_eq!(
			state.picker.as_ref().unwrap().focus.to_string(),
			"2028-03-01"
		);
		let _ = update(&mut state, Action::Month(-3));
		assert_eq!(
			state.picker.as_ref().unwrap().month.to_string(),
			"2027-12-01"
		);
		let _ = update(&mut state, Action::Close);
		assert!(state.picker.is_none());
	}

	fn headless() -> Renderer {
		iced::futures::executor::block_on(Renderer::new(
			iced::Font::DEFAULT,
			iced::Pixels(16.0),
			Some("tiny-skia"),
		))
		.unwrap()
	}

	/// Lays out a view in a 200×100 window twice, as a later frame would with
	/// the scroller's state carried over, and returns the second layout.
	fn lay_out(mut view: Element<'_, Message>) -> layout::Node {
		let renderer = headless();
		let mut tree = Tree::new(&view);
		let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(200.0, 100.0));
		view.as_widget_mut().layout(&mut tree, &renderer, &limits);
		view.as_widget_mut().layout(&mut tree, &renderer, &limits)
	}

	fn rows(height: f32) -> Space {
		Space::new().width(Fill).height(height)
	}

	#[test]
	fn a_scroller_keeps_the_full_width_until_there_is_something_to_scroll() {
		let fits = lay_out(scrollable(rows(60.0)).height(Fill).into());
		assert_eq!(fits.children()[0].size().width, 200.0);

		let overflows = lay_out(scrollable(rows(600.0)).height(Fill).into());
		assert_eq!(overflows.size().width, 200.0);
		assert_eq!(
			overflows.children()[0].size().width,
			200.0 - SCROLLBAR_GUTTER
		);
	}

	#[test]
	fn a_scroll_header_moves_in_with_the_list_only_while_it_scrolls() {
		let header_width = |list_height: f32| {
			let node = lay_out(scroll_header(
				rows(20.0),
				scrollable(rows(list_height)).height(Fill),
				4.0,
			));
			let [header, list] = node.children() else {
				panic!("a scroll header lays out two children");
			};
			assert_eq!(list.bounds().y, 24.0);
			assert_eq!(list.size().height, 76.0);
			header.size().width
		};
		assert_eq!(header_width(40.0), 200.0);
		assert_eq!(header_width(400.0), 200.0 - SCROLLBAR_GUTTER);
	}

	/// A pane's bar runs along its edge, in the content's right padding, and
	/// takes only the room that padding leaves short, so the content always
	/// ends one margin before the bar, as a time grid's does.
	#[test]
	fn a_scroll_pane_puts_its_bar_in_the_content_padding() {
		let bar_left = 200.0 - SCROLLBAR_MARGIN - SCROLLBAR_WIDTH;
		for padding in [0.0, 4.0, 8.0, 12.0, 16.0] {
			let fits = lay_out(scroll_pane(rows(60.0), padding).height(Fill).into());
			assert_eq!(fits.children()[0].size().width, 200.0);

			let overflows = lay_out(scroll_pane(rows(600.0), padding).height(Fill).into());
			let content = overflows.children()[0].size().width;
			assert_eq!(content, 200.0 - (SCROLLBAR_GUTTER - padding).max(0.0));
			let content_right = content - padding;
			assert_eq!(
				bar_left - content_right,
				SCROLLBAR_MARGIN.max(padding - SCROLLBAR_WIDTH - SCROLLBAR_MARGIN),
				"with {padding} padding"
			);
		}
	}

	/// The cards stay where the page puts them, and the scroller's own edges,
	/// where it cuts off their shadows, are out where the page ends.
	#[test]
	fn a_card_pane_reaches_past_its_cards_by_the_room_around_them() {
		let room = iced::Padding {
			top: 4.0,
			right: 12.0,
			bottom: 10.0,
			left: 8.0,
		};
		let page = lay_out(card_pane(rows(600.0), room, None).into());
		assert_eq!(page.size(), iced::Size::new(200.0, 100.0));

		let scroller = &page.children()[0];
		assert_eq!(scroller.bounds().position(), iced::Point::new(-8.0, -4.0));
		assert_eq!(scroller.size(), iced::Size::new(208.0, 114.0));

		let cards = &scroller.children()[0].children()[0];
		let at = scroller.bounds().position() + (cards.bounds().position() - iced::Point::ORIGIN);
		assert_eq!(at, iced::Point::ORIGIN);
	}

	#[test]
	fn a_scroll_header_moves_in_with_a_pane_by_what_its_bar_takes() {
		let header_width = |list_height: f32| {
			let node = lay_out(scroll_header(
				rows(20.0),
				scroll_pane(rows(list_height), iced::Padding::ZERO.right(8.0)).height(Fill),
				4.0,
			));
			node.children()[0].size().width
		};
		assert_eq!(header_width(40.0), 200.0);
		assert_eq!(header_width(400.0), 200.0 - (SCROLLBAR_GUTTER - 8.0));
	}
}

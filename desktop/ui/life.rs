//! The Life tab. The main window shows one of three pages (Areas, Timeline,
//! Review). A life area picked from Areas takes the place of the list there,
//! and a goal, objective, project or habit opens in the side panel, each
//! linking on to the others.

use crate::ui::button;
use chrono::NaiveDate;
use iced::font::Weight;
use iced::widget::{
	PickList, Space, canvas, column, container, mouse_area, progress_bar, row, stack, text,
};
use iced::{Alignment, Border, Color, Element, Fill, Font, Length, Theme, mouse};
use zenosyne_core::life::Structure;
use zenosyne_core::life::due_label;
use zenosyne_core::metrics::{Evidence, Kind, RuleEdit, RuleForm, SuccessKind, Unit, Window};
use zenosyne_core::notes::Pastel;

use crate::app::{Message, State};
use crate::config::{LifeArea, Measure, OTHER_AREA, Objective, Pace, ProjectsSettings, Status};
use crate::life::{
	Action, Adding, Horizon, Open, Page, Selection, VisionMode, habit_score, project_tasks,
};

use super::calendar::{color_chip, color_circle, item_color_picker, kind_chip};
use super::controls;
use super::layout::Metrics;
use super::page_tabs;
use super::section_icon::{ActionIcon, action as icon};
use super::target_editor;

/// What an area or project without a color of its own is drawn with.
const NO_COLOR: Color = Color::from_rgb(0.62, 0.62, 0.64);

/// Room for a goal's, objective's or project's page in the side window.
pub const PANEL_WIDTH: f32 = 560.0;

pub(crate) const AREA_SUMMARY_ID: &str = "life-area-summary";

const BOLD: Font = Font {
	weight: Weight::Bold,
	..Font::DEFAULT
};

fn msg(action: Action) -> Message {
	Message::Life(action)
}

fn open_msg(selection: Selection) -> Message {
	msg(Action::Open(selection))
}

fn open_beside_msg(selection: Selection) -> Message {
	msg(Action::OpenBeside(selection))
}

fn area_color(area: &LifeArea) -> Color {
	area.color().unwrap_or(NO_COLOR)
}

fn percent(value: f64) -> String {
	format!("{:.0}%", value * 100.0)
}

// ---------------------------------------------------------------------------
// Small pieces shared by the pages and the panel.

fn label<'a>(caption: impl text::IntoFragment<'a>, metrics: &Metrics) -> text::Text<'a, Theme> {
	text(caption)
		.size(metrics.label() - 1.0)
		.style(text::secondary)
		.wrapping(text::Wrapping::WordOrGlyph)
}

fn heading<'a>(
	caption: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	controls::section_heading(caption, count, metrics.label() + 2.0).into()
}

/// How big the name of what is open in the panel is.
fn title_size(metrics: &Metrics) -> f32 {
	metrics.label() + 13.0
}

/// A section's heading in the panel, which more can be put beside.
fn panel_heading<'a>(
	caption: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> iced::widget::Row<'a, Message> {
	controls::section_heading(caption, count, metrics.label() + 7.0)
}

/// The Add button beside a list's heading, which shows the box to type the
/// new item into, and puts it away again as Cancel.
fn add_toggle<'a>(
	caption: &'static str,
	adding: Adding,
	shown: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	button(
		text(if shown { "Cancel" } else { caption })
			.size(metrics.label())
			.center(),
	)
	.on_press(msg(Action::ToggleAdd(adding)))
	.style(if shown {
		controls::secondary
	} else {
		controls::primary
	})
	.into()
}

/// The box a new item's name is typed into, shown under its list's heading
/// once its Add button is pressed.
fn add_box<'a>(
	adding: Adding,
	placeholder: &str,
	value: &str,
	on_input: impl Fn(String) -> Message + 'a,
	on_submit: Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let input = controls::text_input(placeholder, value)
		.id(iced::widget::Id::new(adding.input_id()))
		.on_input(on_input)
		.on_submit(on_submit.clone())
		.size(size)
		.width(Fill);
	let add = button(text("Add").size(size).center())
		.on_press(on_submit)
		.style(controls::primary);
	row![input, add]
		.spacing(6)
		.align_y(Alignment::Center)
		.into()
}

fn gap<'a>() -> Element<'a, Message> {
	Space::new().height(Length::Fixed(6.0)).into()
}

/// A progress bar in `color`; empty when progress cannot be told.
fn bar<'a>(
	value: Option<f64>,
	color: impl Fn(&Theme) -> Color + 'a,
	girth: f32,
) -> Element<'a, Message> {
	progress_bar(0.0..=1.0, value.unwrap_or(0.0).clamp(0.0, 1.0) as f32)
		.girth(girth)
		.style(move |theme: &Theme| progress_bar::Style {
			background: controls::edge_color(theme).into(),
			bar: color(theme).into(),
			border: Border {
				radius: (girth / 2.0).into(),
				..Border::default()
			},
		})
		.into()
}

/// A bar with its percentage beside it.
fn progress_line<'a>(value: Option<f64>, color: Color, metrics: &Metrics) -> Element<'a, Message> {
	row![
		container(bar(value, move |_| color, 6.0)).width(Fill),
		text(value.map(percent).unwrap_or_else(|| "–".into()))
			.size(metrics.label() - 1.0)
			.width(Length::Fixed(38.0))
			.align_x(iced::alignment::Horizontal::Right),
	]
	.spacing(8)
	.align_y(Alignment::Center)
	.into()
}

/// A rounded tag in one of the theme's tones.
fn chip<'a>(caption: impl Into<String>, tone: Tone, size: f32) -> Element<'a, Message> {
	container(text(caption.into()).size(size - 2.0))
		.padding([1, 7])
		.style(move |theme: &Theme| {
			let p = theme.extended_palette();
			let pair = match tone {
				Tone::Good => p.success.weak,
				Tone::Warn => p.warning.weak,
				Tone::Bad => p.danger.weak,
				Tone::Accent => p.primary.weak,
				Tone::Quiet => p.background.strong,
			};
			container::Style {
				background: Some(pair.color.into()),
				text_color: Some(pair.text),
				border: Border {
					radius: 8.0.into(),
					..Border::default()
				},
				..container::Style::default()
			}
		})
		.into()
}

#[derive(Debug, Clone, Copy)]
enum Tone {
	Good,
	Warn,
	Bad,
	Accent,
	Quiet,
}

fn pace_tone(pace: Pace) -> Tone {
	match pace {
		Pace::Done | Pace::Reached | Pace::OnTrack => Tone::Good,
		Pace::Behind => Tone::Warn,
		Pace::Overdue => Tone::Bad,
		Pace::Open => Tone::Accent,
		Pace::Paused | Pace::Dropped => Tone::Quiet,
	}
}

/// What a tone is drawn in on the page itself, rather than as a tag.
fn tone_color(theme: &Theme, tone: Tone) -> Color {
	let p = theme.extended_palette();
	match tone {
		Tone::Good => p.success.strong.color,
		Tone::Warn => p.warning.strong.color,
		Tone::Bad => p.danger.strong.color,
		Tone::Accent => p.primary.base.color,
		Tone::Quiet => p.background.strongest.color,
	}
}

fn secondary_color(theme: &Theme) -> Color {
	theme.extended_palette().secondary.base.color
}

/// Progress in the color of its pace, with a mark at the share of the time
/// frame `gone` by: a bar short of its mark is behind.
fn pace_bar<'a>(value: Option<f64>, gone: Option<f64>, pace: Pace) -> Element<'a, Message> {
	const HEIGHT: f32 = 14.0;
	let tone = pace_tone(pace);
	let bar = container(bar(value, move |theme| tone_color(theme, tone), 6.0))
		.center_y(Length::Fixed(HEIGHT))
		.width(Fill);
	let Some(gone) = gone else {
		return bar.into();
	};
	let before = (gone.clamp(0.0, 1.0) * 1000.0) as u16;
	let side = |share: u16| Space::new().width(Length::FillPortion(share.max(1)));
	let mark =
		container(Space::new().width(2.0).height(HEIGHT)).style(|theme: &Theme| container::Style {
			background: Some(theme.palette().text.into()),
			..container::Style::default()
		});
	stack![bar, row![side(before), mark, side(1000 - before)]].into()
}

/// How far along an objective is, as a ring that fills clockwise.
struct Ring {
	value: f32,
	tone: Tone,
}

impl canvas::Program<Message> for Ring {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: iced::Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		const WIDTH: f32 = 3.0;
		let mut frame = canvas::Frame::new(renderer, bounds.size());
		let radius = (bounds.width.min(bounds.height) - WIDTH) / 2.0;
		let stroke = canvas::Stroke::default().with_width(WIDTH);
		frame.stroke(
			&canvas::Path::circle(frame.center(), radius),
			stroke.with_color(controls::edge_color(theme)),
		);
		if self.value > 0.0 {
			let start = -std::f32::consts::FRAC_PI_2;
			let arc = canvas::path::Arc {
				center: frame.center(),
				radius,
				start_angle: iced::Radians(start),
				end_angle: iced::Radians(start + self.value.min(1.0) * std::f32::consts::TAU),
			};
			frame.stroke(
				&canvas::Path::new(|path| path.arc(arc)),
				stroke.with_color(tone_color(theme, self.tone)),
			);
		}
		vec![frame.into_geometry()]
	}
}

/// Leads an objective in a list: a ring for one that is measured, and
/// otherwise a circle that marks it done, or not done again.
fn objective_mark<'a>(
	objective: &Objective,
	progress: Option<f64>,
	pace: Pace,
) -> Element<'a, Message> {
	const SIZE: f32 = MARK;
	let done = objective.status == Status::Done;
	if objective.measure != Measure::None && !done {
		return canvas(Ring {
			value: progress.unwrap_or(0.0) as f32,
			tone: pace_tone(pace),
		})
		.width(SIZE)
		.height(SIZE)
		.into();
	}
	let to = if done { Status::Active } else { Status::Done };
	let inside: Element<'a, Message> = if done {
		icon(ActionIcon::Check, SIZE - 4.0, |theme| {
			theme.extended_palette().success.strong.text
		})
	} else {
		Space::new().into()
	};
	button(container(inside).center(Fill))
		.padding(0)
		.width(SIZE)
		.height(SIZE)
		.on_press(msg(Action::ObjectiveStatus(objective.id, to)))
		.style(move |theme: &Theme, status| {
			let p = theme.extended_palette();
			let pointed = matches!(status, button::Status::Hovered | button::Status::Pressed);
			let (background, edge) = match (done, pointed) {
				(true, _) => (p.success.strong.color, p.success.strong.color),
				(false, true) => (p.primary.weak.color, p.primary.base.color),
				(false, false) => (Color::TRANSPARENT, p.background.strongest.color),
			};
			button::Style {
				background: Some(background.into()),
				border: Border {
					color: edge,
					width: 1.5,
					radius: (SIZE / 2.0).into(),
				},
				..button::Style::default()
			}
		})
		.into()
}

/// A thin line between groups.
fn hairline<'a>() -> Element<'a, Message> {
	container(Space::new().width(Fill).height(1.0))
		.style(|theme: &Theme| container::Style {
			background: Some(theme.extended_palette().background.weak.color.into()),
			..container::Style::default()
		})
		.into()
}

/// The tinted heading of rows in a card, more so while it is open in the panel
/// beside. One at the `top` is rounded into the card's corners.
fn card_head(top: bool, picked: bool) -> impl Fn(&Theme) -> container::Style {
	let radius = if top { controls::RADIUS_ROW - 1.0 } else { 0.0 };
	move |theme| container::Style {
		background: Some(
			if picked {
				picked_fill(theme)
			} else {
				theme.extended_palette().background.weaker.color
			}
			.into(),
		),
		border: Border {
			radius: iced::border::top(radius),
			..Border::default()
		},
		..container::Style::default()
	}
}

/// Rows in a card, which has room inside its edge for their fills.
fn card<'a>(rows: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
	container(rows)
		.padding(1)
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

fn pace_chip<'a>(pace: Pace, size: f32) -> Element<'a, Message> {
	chip(pace.label(), pace_tone(pace), size)
}

/// Where an objective sits: its goal and area.
fn objective_context(area: &LifeArea, objective: &Objective) -> String {
	match area.goal(objective.goal) {
		Some(goal) => format!("{} · {}", goal.name, area.name),
		None => area.name.clone(),
	}
}

/// An objective as a card: what it serves, how far along it is, and when
/// it is due. Opens it in the panel.
fn objective_card<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	note: Option<String>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::life::today();
	let progress = objective.progress(state);
	let pace = objective.pace(today, state);

	let mut footer = row![].spacing(8).align_y(Alignment::Center);
	if let Some(detail) = objective.measure_detail(state) {
		footer = footer.push(label(detail, metrics).width(Fill));
	} else {
		footer = footer.push(Space::new().width(Fill));
	}
	if let Some(due) = objective.due {
		footer = footer.push(label(due_label(due, today), metrics));
	}

	let mut content = column![
		row![
			color_circle(area_color(area)),
			text(&objective.name)
				.size(size + 1.0)
				.font(BOLD)
				.wrapping(text::Wrapping::WordOrGlyph)
				.width(Fill),
			pace_chip(pace, size),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		label(objective_context(area, objective), metrics),
	]
	.spacing(4)
	.width(Fill);
	if objective.measure != Measure::None || objective.status == Status::Done {
		content = content.push(progress_line(progress, area_color(area), metrics));
	}
	content = content.push(footer);
	if let Some(note) = note {
		content = content.push(
			text(note)
				.size(size - 1.0)
				.style(|theme: &Theme| text::Style {
					color: Some(theme.extended_palette().warning.strong.color),
				}),
		);
	}

	button(content)
		.on_press(open_msg(Selection::Objective(objective.id)))
		.padding([10, 12])
		.width(Fill)
		.style(controls::secondary)
		.into()
}

/// A compact row for an objective inside a goal or area.
fn objective_row<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::life::today();
	let progress = objective.progress(state);
	let pace = objective.pace(today, state);
	let mut right = row![].spacing(6).align_y(Alignment::Center);
	if objective.focus {
		right = right.push(chip("Focus", Tone::Accent, size));
	}
	right = right.push(pace_chip(pace, size));

	let mut words = column![
		row![
			text(&objective.name)
				.size(size)
				.font(BOLD)
				.wrapping(text::Wrapping::WordOrGlyph)
				.width(Fill),
			right,
		]
		.spacing(6)
		.align_y(Alignment::Center)
	]
	.spacing(4)
	.width(Fill);
	if objective.measure != Measure::None || objective.status == Status::Done {
		words = words.push(progress_line(progress, area_color(area), metrics));
	}
	let mut details = Vec::new();
	if let Some(detail) = objective.measure_detail(state) {
		details.push(detail);
	}
	if let Some(due) = objective.due {
		details.push(due_label(due, today));
	}
	if !details.is_empty() {
		words = words.push(label(details.join(" · "), metrics));
	}

	button(words)
		.on_press(open_msg(Selection::Objective(objective.id)))
		.padding([6, 10])
		.width(Fill)
		.style(controls::secondary)
		.into()
}

fn empty_state<'a>(title: &'a str, hint: &'a str, metrics: &Metrics) -> Element<'a, Message> {
	container(
		column![
			text(title).size(metrics.label() + 1.0),
			label(hint, metrics),
		]
		.spacing(4),
	)
	.padding([12, 14])
	.width(Fill)
	.style(controls::row_surface)
	.into()
}

fn habit_dot<'a>(index: u8) -> Element<'a, Message> {
	dot(index, true, 10.0)
}

fn dot<'a>(index: u8, filled: bool, size: f32) -> Element<'a, Message> {
	container(Space::new().width(size).height(size))
		.style(move |theme: &Theme| container::Style {
			background: Some(if filled {
				zenosyne_core::habits::palette_color(index, theme.extended_palette().is_dark).into()
			} else {
				controls::edge_color(theme).into()
			}),
			border: Border {
				radius: controls::RADIUS_ROW.into(),
				..Border::default()
			},
			..container::Style::default()
		})
		.into()
}

/// The last seven days of a habit, oldest first.
fn week_dots<'a>(state: &'a State, habit: &'a crate::habits::Habit) -> Element<'a, Message> {
	let today = state.habits.today();
	let computed = state.habits.computed(&habit.id);
	let mut dots = row![].spacing(3).align_y(Alignment::Center);
	for back in (0..7).rev() {
		let day = today - chrono::Days::new(back);
		let done = computed.is_some_and(|c| c.status(day).completed());
		dots = dots.push(dot(habit.color, done, 9.0));
	}
	dots.into()
}

/// [`week_dots`], each of which opens what its day can record.
fn week_buttons<'a>(state: &'a State, habit: &'a crate::habits::Habit) -> Element<'a, Message> {
	let today = state.habits.today();
	let computed = state.habits.computed(&habit.id);
	let mut dots = row![].align_y(Alignment::Center);
	for back in (0..7).rev() {
		let day = today - chrono::Days::new(back);
		let done = computed.is_some_and(|c| c.status(day).completed());
		dots = dots.push(
			button(dot(habit.color, done, 9.0))
				.padding([5, 2])
				.on_press(Message::Habits(crate::habits::Action::OpenDay(
					habit.id.clone(),
					day,
				)))
				.style(controls::bare),
		);
	}
	dots.into()
}

/// Remove, and then the yes or no that removing waits for.
fn remove_control<'a>(
	open: &'a Open,
	what: &'static str,
	consequence: &'static str,
	metrics: &Metrics,
) -> Element<'a, Message> {
	confirm_remove(open, what, consequence, metrics).unwrap_or_else(|| {
		button(text(format!("Remove {what}")).size(metrics.label()))
			.on_press(msg(Action::Remove))
			.style(controls::danger)
			.into()
	})
}

/// The yes or no that removing waits for, once it is asked for.
fn confirm_remove<'a>(
	open: &'a Open,
	what: &'static str,
	consequence: &'static str,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	let size = metrics.label();
	open.confirm_remove.then(|| {
		column![
			text(format!("Remove this {what}? {consequence}")).size(size),
			row![
				button(text("Remove").size(size))
					.on_press(msg(Action::ConfirmRemove))
					.style(controls::danger),
				button(text("Keep").size(size))
					.on_press(msg(Action::CancelRemove))
					.style(controls::secondary),
			]
			.spacing(6),
		]
		.spacing(4)
		.into()
	})
}

/// The less common things to do with an open Life item.
fn more_menu<'a>(state: &State, open: &'a Open, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let size = metrics.label();
	let item = |caption: &'static str, action: Action| {
		button(text(caption).size(size))
			.padding([5, 9])
			.width(Fill)
			.on_press(msg(action))
	};
	let mut items = column![].spacing(2);
	let projects = &state.config.projects;
	let name = match open.selection {
		Selection::Area(id) => {
			let area = projects.area(id)?;
			let removable = id != OTHER_AREA && id != crate::config::PERSONAL_AREA;
			if removable {
				items = items.push(item("Remove life area", Action::Remove).style(remove_item));
			}
			&area.name
		}
		Selection::Objective(id) => {
			items = items.push(item("Remove objective", Action::Remove).style(remove_item));
			&projects.find_objective(id)?.1.name
		}
		Selection::Goal(id) => &projects.find_goal(id)?.1.name,
		Selection::Project(id) => &projects.get(id)?.name,
	};
	items = items.push(
		button(text("Copy name").size(size))
			.padding([5, 9])
			.width(Fill)
			.style(controls::bare)
			.on_press(msg(Action::CopyName(name.clone()))),
	);
	let trigger = super::pane_actions::menu_button(
		"More actions",
		metrics.icon_button(),
		open.more_menu,
		msg(Action::MoreMenu),
	);
	let menu = container(items)
		.padding(4)
		.width(Fill)
		.style(controls::surface);
	Some(super::anchored_menu::anchored_dropdown(
		trigger,
		iced::widget::opaque(menu),
		open.more_menu,
		msg(Action::CloseMoreMenu),
		size * 15.0,
	))
}

/// A menu entry that removes something.
fn remove_item(theme: &Theme, status: button::Status) -> button::Style {
	button::Style {
		text_color: theme.extended_palette().danger.strong.color,
		..controls::bare(theme, status)
	}
}

/// A text box and an add button beside it, in `style`.
fn add_row<'a>(
	placeholder: &str,
	value: &str,
	caption: &'static str,
	on_input: impl Fn(String) -> Message + 'a,
	on_submit: Message,
	style: fn(&Theme, button::Status) -> button::Style,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let input = controls::text_input(placeholder, value)
		.on_input(on_input)
		.on_submit(on_submit.clone())
		.size(size)
		.width(Fill);
	let add = button(text(caption).size(size).center())
		.on_press(on_submit)
		.style(style);
	row![input, add]
		.spacing(6)
		.align_y(Alignment::Center)
		.into()
}

/// An item offered in a picker.
#[derive(Debug, Clone, PartialEq)]
struct Choice<T> {
	id: T,
	name: String,
}

impl<T> std::fmt::Display for Choice<T> {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

/// A dropdown of a fixed set of choices, showing the chosen one.
fn dropdown<'a, T: Copy + PartialEq + 'a>(
	options: &[T],
	current: T,
	caption: impl Fn(T) -> &'static str,
	on_select: impl Fn(T) -> Message + 'a,
	size: f32,
) -> PickList<'a, Choice<T>, Vec<Choice<T>>, Choice<T>, Message> {
	let choice = |id| Choice {
		id,
		name: caption(id).to_owned(),
	};
	let options: Vec<_> = options.iter().copied().map(choice).collect();
	controls::pick_list(options, Some(choice(current)), move |to: Choice<T>| {
		on_select(to.id)
	})
	.text_size(size - 1.0)
}

fn area_choices(projects: &ProjectsSettings) -> Vec<Choice<u64>> {
	projects
		.life_areas()
		.map(|area| Choice {
			id: area.id,
			name: if area.id == OTHER_AREA {
				"Other (unassigned)"
			} else {
				&area.name
			}
			.to_owned(),
		})
		.collect()
}

pub(crate) fn goal_picker<'a>(
	projects: &ProjectsSettings,
	current: Option<u64>,
	on_select: impl Fn(u64) -> Message + 'a,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let choices: Vec<_> = projects
		.areas
		.iter()
		.flat_map(|area| {
			area.goals.iter().map(move |goal| Choice {
				id: goal.id,
				name: format!("{} / {}", area.name, goal.name),
			})
		})
		.collect();
	if choices.is_empty() {
		return label("No life goals yet.", metrics).into();
	}
	let current = choices
		.iter()
		.find(|choice| Some(choice.id) == current)
		.cloned();
	controls::pick_list(choices, current, move |to| on_select(to.id))
		.placeholder("Choose a goal")
		.text_size(metrics.label() - 1.0)
		.width(Fill)
		.into()
}

// ---------------------------------------------------------------------------
// The main window.

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	// Keep the pages visible when the panel has its own side window. Embedded
	// hosts without a main window still need somewhere to show the details.
	if state.editor_window.is_none() && state.life_panel_open() {
		return panel(state, metrics);
	}

	let area_open = state.life.open.as_ref().filter(|_| state.life_area_open());
	let page = state.life.page;
	let tabs = Page::ALL
		.map(|which| page_tabs::Tab {
			label: which.label(),
			icon: match which {
				Page::Areas => page_tabs::Icon::Areas,
				Page::Timeline => page_tabs::Icon::Timeline,
				Page::Review => page_tabs::Icon::Review,
			},
			active: which == page,
			dot: crate::life::needs_attention(state, which),
			// The tab an area is open under leads back to the list.
			message: Some(msg(if which == page && area_open.is_some() {
				Action::Close
			} else {
				Action::ShowPage(which)
			})),
		})
		.into();
	let add = page_tabs::Trailing::Add {
		caption: "Add area",
		adding: state.life.adding_area,
		shown: page == Page::Areas && area_open.is_none(),
		message: msg(Action::ToggleAdd(Adding::Area)),
	};

	let inset = metrics.padding;
	let scrolled = |body| {
		controls::scroll_pane(body, iced::Padding::ZERO.right(inset))
			.width(Fill)
			.height(Fill)
	};
	let body: Element<'a, Message> = match (page, area_open) {
		(_, Some(open)) => column![
			controls::inset_right(area_bar(state, open, metrics), inset),
			scrolled(area_page(state, open, metrics)),
		]
		.spacing(metrics.spacing)
		.height(Fill)
		.into(),
		(Page::Areas, None) => scrolled(areas_page(state, metrics)).into(),
		(Page::Timeline, None) => scrolled(timeline_page(state, metrics)).into(),
		(Page::Review, None) => scrolled(review_page(state, metrics)).into(),
	};
	// An area slides in from the right of its list, which slides back in from
	// the left.
	let (key, order) = match area_open.map(|open| open.selection) {
		Some(Selection::Area(id)) => (id + 1, 1),
		_ => (0, 0),
	};

	let view = container(
		column![
			controls::inset_right(page_tabs::view("Life", tabs, add, metrics), inset),
			super::motion::page(body, key, order),
		]
		.spacing(metrics.spacing)
		.height(Fill),
	)
	.padding(controls::edge_padding(inset))
	.width(Fill)
	.height(Fill);
	// A card in the air keeps the closed hand wherever the pointer goes.
	if state.life.dragging.is_some_and(|drag| drag.moved) {
		mouse_area(view)
			.interaction(mouse::Interaction::Grabbing)
			.into()
	} else {
		view.into()
	}
}

/// The way back to the list of areas, over an area's page.
fn area_bar<'a>(state: &'a State, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	row![
		button(text("‹ Back").size(metrics.label()))
			.padding([5, 6])
			.on_press(msg(Action::Close))
			.style(controls::ghost),
		Space::new().width(Fill),
		more_menu(state, open, metrics),
	]
	.align_y(Alignment::Center)
	.into()
}

fn areas_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let size = metrics.label();

	// The gap a dragged card would be dropped into, counted from the gap
	// above the first card: below the card it is over when moving down,
	// above it when moving up.
	let drop_gap = state.life.dragging.and_then(|drag| {
		let index = |id| projects.areas.iter().position(|area| area.id == id);
		let (from, to) = (index(drag.id)?, index(drag.over?)?);
		Some(if from < to { to + 1 } else { to })
	});
	let count = projects.areas.len();
	// The gaps between the cards hold the line showing where a drop lands, so
	// it appears without moving anything.
	let slot = |index: usize| {
		let height = if index == 0 || index == count {
			4.0
		} else {
			metrics.spacing
		};
		let mut slot = container(Space::new())
			.width(Fill)
			.height(Length::Fixed(height))
			.center_y(Length::Fixed(height));
		if drop_gap == Some(index) {
			slot = container(
				container(Space::new())
					.width(Fill)
					.height(Length::Fixed(3.0))
					.style(|theme: &Theme| container::Style {
						background: Some(theme.extended_palette().primary.base.color.into()),
						border: Border {
							radius: 2.0.into(),
							..Border::default()
						},
						..container::Style::default()
					}),
			)
			.width(Fill)
			.height(Length::Fixed(height))
			.center_y(Length::Fixed(height));
		}
		slot
	};
	let mut list = column![].width(Fill);
	for (index, area) in projects.areas.iter().enumerate() {
		list = list.push(slot(index));
		list = list.push(area_card(state, area, metrics));
	}
	list = list.push(slot(count));
	let other = projects
		.area(OTHER_AREA)
		.filter(|_| projects.has_unassigned(&state.habits.library.habits));

	let mut page = column![].spacing(metrics.spacing).width(Fill);
	if state.life.adding_area {
		page = page.push(add_box(
			Adding::Area,
			"New life area, e.g. Health",
			&state.life.new_name,
			|name| msg(Action::NewName(name)),
			msg(Action::Add),
			metrics,
		));
		if let Some(error) = &state.life.add_error {
			page = page.push(text(error).size(size).style(text::danger));
		}
	}
	page.push(mouse_area(list).on_exit(msg(Action::AreasExited)))
		.push(other.map(|other| area_card(state, other, metrics)))
		.into()
}

fn area_card<'a>(state: &'a State, area: &'a LifeArea, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let drag = state.life.dragging;
	let lifted = drag.is_some_and(|drag| drag.id == area.id);
	// Pressed and not yet moved, it is still a click.
	let pressing = lifted && drag.is_some_and(|drag| !drag.moved);
	let hovered = drag.is_none() && state.life.hovered == Some(area.id);

	// Only its name and summary: the rest is on its page.
	let top = row![
		color_circle(area_color(area)),
		text(&area.name)
			.wrapping(text::Wrapping::WordOrGlyph)
			.size(size + 2.0)
			.font(BOLD)
			.width(Fill),
	]
	.spacing(8)
	.align_y(Alignment::Center);

	let mut content = column![top].spacing(5).width(Fill);
	if !area.summary.trim().is_empty() {
		content = content.push(label(area.summary.trim(), metrics));
	}

	// The generated card uses a regular click. The others handle presses
	// and releases through the mouse area so they can be dragged.
	let card = button(content)
		.padding([10, 12])
		.width(Fill)
		.style(move |theme: &Theme, status| {
			let status = if area.id == OTHER_AREA {
				status
			} else if pressing {
				button::Status::Pressed
			} else if hovered {
				button::Status::Hovered
			} else {
				button::Status::Active
			};
			let mut style = controls::secondary(theme, status);
			if lifted && !pressing {
				style.border.color = theme.extended_palette().primary.base.color;
				style.border.width = 1.5;
				style.background = style
					.background
					.map(|background| background.scale_alpha(0.6));
				style.text_color = style.text_color.scale_alpha(0.6);
			}
			style
		});
	if area.id == OTHER_AREA {
		return card.on_press(open_msg(Selection::Area(area.id))).into();
	}
	mouse_area(card)
		.on_press(msg(Action::AreaPressed(area.id)))
		.on_release(msg(Action::AreaReleased(area.id)))
		.on_enter(msg(Action::AreaEntered(area.id)))
		.on_exit(msg(Action::AreaExited(area.id)))
		.interaction(if drag.is_some_and(|drag| drag.moved) {
			mouse::Interaction::Grabbing
		} else {
			mouse::Interaction::Pointer
		})
		.into()
}

fn timeline_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let today = crate::life::today();
	let groups = projects.timeline(today, crate::life::week_start(state, today));
	let empty = groups.is_empty();

	let mut page = column![].spacing(metrics.spacing).width(Fill);
	for (group, items) in groups {
		page = page.push(heading(group.label(), Some(items.len()), metrics));
		for (area, objective) in items {
			let date: Element<'a, Message> = match objective.due {
				Some(due) => column![
					text(due.format("%b").to_string()).size(metrics.label() - 2.0),
					text(due.format("%-d").to_string()).size(metrics.label() + 6.0),
				]
				.align_x(Alignment::Center)
				.width(Length::Fixed(40.0))
				.into(),
				None => Space::new().width(Length::Fixed(40.0)).into(),
			};
			page = page.push(
				row![date, objective_card(state, area, objective, None, metrics)]
					.spacing(8)
					.align_y(Alignment::Center),
			);
		}
		page = page.push(gap());
	}
	if empty {
		page = page.push(empty_state(
			"Nothing scheduled",
			"Give objectives a due date to see them laid out here.",
			metrics,
		));
	}
	page.into()
}

fn review_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let size = metrics.label();
	let week = state
		.life
		.review
		.week
		.unwrap_or_else(|| crate::life::review_week(state));
	let review = projects.review(week);
	let finished = review.is_some_and(|r| r.done);
	let today = crate::life::today();

	let title = format!(
		"Week of {} – {}",
		week.format("%b %-d"),
		(week + chrono::Days::new(6)).format("%b %-d")
	);
	let finish = button(
		text(if finished {
			"Review done ✓"
		} else {
			"Finish review"
		})
		.size(size),
	)
	.on_press(msg(Action::FinishReview))
	.style(if finished {
		controls::secondary
	} else {
		controls::primary
	});
	let mut page = column![
		row![
			text(title).size(size + 3.0).width(Fill),
			finish
		]
		.spacing(8)
		.align_y(Alignment::Center),
		label(
			"Take ten minutes: check in on what you are working towards, pick next week's focus, and write down what you learned.",
			metrics,
		),
	]
	.spacing(metrics.spacing)
	.width(Fill);

	// 1. Check in on what is open.
	let open: Vec<_> = projects
		.all_objectives()
		.filter(|(_, o)| o.status.is_open())
		.collect();
	page = page.push(gap());
	page = page.push(heading(
		"1. Check in on your objectives",
		Some(open.len()),
		metrics,
	));
	if open.is_empty() {
		page = page.push(label("No active objectives.", metrics));
	}
	for (area, objective) in &open {
		page = page.push(review_check_in(state, area, objective, today, metrics));
	}

	// 2. Next week's focus.
	page = page.push(gap());
	page = page.push(heading("2. Choose what to focus on", None, metrics));
	page = page.push(label("Three to five objectives is plenty.", metrics));
	let mut picks = column![].spacing(4);
	for (area, objective) in &open {
		let id = objective.id;
		picks = picks.push(
			controls::checkbox(objective.focus)
				.label(format!("{}  ·  {}", objective.name, area.name))
				.text_size(size)
				.on_toggle(move |on| msg(Action::Focus(id, on))),
		);
	}
	page = page.push(picks);

	// 3. Reflection.
	page = page.push(gap());
	page = page.push(heading("3. Reflect", None, metrics));
	page = page.push(
		controls::text_editor(&state.life.review.reflection)
			.placeholder("What went well? What didn't? What will you do differently next week?")
			.on_action(|action| msg(Action::ReviewEdited(action)))
			.size(size + 1.0)
			.height(Length::Fixed((metrics.size.height * 0.25).max(120.0))),
	);

	// Earlier reviews.
	let earlier: Vec<_> = projects.earlier_reviews(week).collect();
	if !earlier.is_empty() {
		page = page.push(gap());
		page = page.push(heading("Earlier reviews", Some(earlier.len()), metrics));
		for review in earlier {
			page = page.push(
				column![
					label(
						format!("Week of {}", review.date.format("%b %-d, %Y")),
						metrics
					),
					container(super::notes::rendered(&review.reflection, size))
						.padding(10.0)
						.width(Fill)
						.style(super::notes::note_surface(Pastel::default())),
				]
				.spacing(4),
			);
		}
	}

	page.into()
}

/// One objective in the review, with what checking in on it takes.
fn review_check_in<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	today: NaiveDate,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let progress = objective.progress(state);
	let pace = objective.pace(today, state);

	let mut content = column![
		row![
			color_circle(area_color(area)),
			button(
				text(&objective.name)
					.size(size)
					.font(BOLD)
					.wrapping(text::Wrapping::WordOrGlyph)
			)
			.padding(0)
			.on_press(open_msg(Selection::Objective(id)))
			.style(controls::ghost)
			.width(Fill),
			pace_chip(pace, size),
		]
		.spacing(8)
		.align_y(Alignment::Center),
	]
	.spacing(6)
	.width(Fill);
	if objective.measure != Measure::None {
		content = content.push(progress_line(progress, area_color(area), metrics));
	}

	let control: Element<'a, Message> = match objective.measure {
		Measure::Number => {
			let typed = state
				.life
				.review
				.check_ins
				.get(&id)
				.map(String::as_str)
				.unwrap_or_default();
			let placeholder = match objective.current() {
				Some(current) => format!(
					"Now {} {}",
					crate::life::format_number(current),
					objective.unit
				),
				None => "Current value".into(),
			};
			add_row(
				placeholder.trim(),
				typed,
				"Check in",
				move |value| msg(Action::ReviewCheckInValue(id, value)),
				msg(Action::ReviewCheckIn(id)),
				controls::secondary,
				metrics,
			)
		}
		Measure::Milestones => {
			let mut list = column![].spacing(3);
			for milestone in &objective.milestones {
				let m = milestone.id;
				list = list.push(super::motion::squash(
					controls::checkbox(milestone.done)
						.label(milestone.name.as_str())
						.text_size(size)
						.on_toggle(move |_| msg(Action::ToggleMilestone(id, m))),
					state.motion.mark(&crate::motion::milestone_id(id, m)),
				));
			}
			if objective.milestones.is_empty() {
				list = list.push(label("No milestones yet. Open it to add some.", metrics));
			}
			list.into()
		}
		Measure::Metric if let Some(unit) = written_down_in(state, objective) => {
			let typed = (state.life.review.check_ins.get(&id))
				.map(String::as_str)
				.unwrap_or_default();
			column![
				label(objective.measure_detail(state).unwrap_or_default(), metrics),
				add_row(
					&value_today(unit),
					typed,
					"Check in",
					move |value| msg(Action::ReviewCheckInValue(id, value)),
					msg(Action::ReviewCheckIn(id)),
					controls::secondary,
					metrics,
				),
			]
			.spacing(6)
			.into()
		}
		Measure::Habits | Measure::Metric => {
			label(objective.measure_detail(state).unwrap_or_default(), metrics).into()
		}
		Measure::None => button(text("Mark done").size(size - 1.0))
			.on_press(msg(Action::ObjectiveStatus(id, Status::Done)))
			.style(controls::secondary)
			.into(),
	};
	content = content.push(control);

	container(content)
		.padding([8, 10])
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

// ---------------------------------------------------------------------------
// The side panel.

/// What is open beside the main window: what was picked from the area's page
/// there, or else whatever is open.
pub fn panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	if state.life_habit_open() {
		return habit_panel(state, metrics);
	}
	if state.life_area_open() {
		return beside_panel(state, metrics);
	}
	match &state.life.open {
		Some(open) => open_panel(state, open, metrics),
		None => Space::new().into(),
	}
}

/// The goal, objective or project opened beside an area's page. What it sends
/// is done to it rather than to the area's page.
fn beside_panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(open) = &state.life.beside else {
		return Space::new().into();
	};
	open_panel(state, open, metrics).map(|message| match message {
		Message::Life(action) => msg(Action::Beside(Box::new(action))),
		message => message,
	})
}

fn open_panel<'a>(state: &'a State, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;

	// Where it sits, each step of which can be opened.
	let mut crumbs = row![].spacing(2).align_y(Alignment::Center);
	let crumb = |caption: String, to: Selection| {
		button(text(caption).size(size - 1.0).style(text::secondary))
			.padding([2, 4])
			.on_press(open_msg(to))
			.style(controls::ghost)
	};
	let separator = || text("›").size(size - 1.0).style(text::secondary);
	match open.selection {
		Selection::Goal(id) => {
			if let Some((area, _)) = projects.find_goal(id) {
				crumbs = crumbs.push(crumb(area.name.clone(), Selection::Area(area.id)));
			}
		}
		Selection::Objective(id) => {
			if let Some((area, objective)) = projects.find_objective(id) {
				crumbs = crumbs.push(crumb(area.name.clone(), Selection::Area(area.id)));
				if let Some(goal) = area.goal(objective.goal) {
					crumbs = crumbs.push(separator());
					crumbs = crumbs.push(crumb(goal.name.clone(), Selection::Goal(goal.id)));
				}
			}
		}
		// A project's area leads its title instead.
		Selection::Project(_) | Selection::Area(_) => {}
	}

	// A step back to somewhere the crumbs lead needs no button of its own.
	let in_crumbs = |previous: &Selection| match (open.selection, *previous) {
		(Selection::Goal(id), Selection::Area(area)) => projects
			.find_goal(id)
			.is_some_and(|(in_area, _)| in_area.id == area),
		(Selection::Objective(id), previous) => {
			projects
				.find_objective(id)
				.is_some_and(|(area, objective)| match previous {
					Selection::Area(id) => area.id == id,
					Selection::Goal(id) => objective.goal == id,
					_ => false,
				})
		}
		_ => false,
	};
	let mut top = row![].spacing(6).align_y(Alignment::Center);
	if open
		.back
		.last()
		.is_some_and(|previous| !in_crumbs(previous))
	{
		top = top.push(
			button(text("‹ Back").size(size))
				.on_press(msg(Action::Back))
				.style(controls::ghost),
		);
	}
	top = top.push(container(crumbs.wrap()).width(Fill));
	top = top.push(more_menu(state, open, metrics));
	top = top.push(
		button(text("Close").size(size))
			.on_press(msg(Action::Close))
			.style(controls::ghost),
	);

	let body = match open.selection {
		// An area's page is in the main window.
		Selection::Area(_) => None,
		Selection::Goal(id) => projects
			.find_goal(id)
			.map(|(area, goal)| goal_panel(state, area, goal, open, metrics)),
		Selection::Objective(id) => projects
			.find_objective(id)
			.map(|(area, objective)| objective_panel(state, area, objective, open, metrics)),
		Selection::Project(id) => projects
			.get(id)
			.map(|project| project_panel(state, project, open, metrics)),
	}
	.unwrap_or_else(|| Space::new().into());

	let inset = metrics.padding;
	container(
		column![
			controls::inset_right(top, inset),
			controls::scroll_pane(body, iced::Padding::ZERO.right(inset))
				.width(Fill)
				.height(Fill),
		]
		.spacing(metrics.spacing)
		.width(Fill)
		.height(Fill),
	)
	.padding(controls::edge_padding(inset))
	.width(Fill)
	.height(Fill)
	.into()
}

/// How the title of what is open is edited.
struct TitleEdit<'a> {
	/// The saved name, shown until the title is clicked.
	name: &'a str,
	/// What is typed into the box once it is.
	typed: &'a str,
	placeholder: &'static str,
	on_input: Option<Box<dyn Fn(String) -> Message + 'a>>,
	/// The area a project's name is shown under, as `Area/Project`, which
	/// opens the area. Only the project's part is typed into.
	area: Option<&'a LifeArea>,
}

/// The name of what is open with its kind in a chip pinned to the top-right,
/// as on an event's page. Pointing at the name outlines it, and clicking it
/// turns it into a box to type a new one into. With `color_menu`, the chip
/// opens it for choosing the color.
fn panel_title<'a>(
	open: &'a Open,
	kind: &'static str,
	color: Color,
	title: TitleEdit<'a>,
	color_menu: Option<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let title_size = title_size(metrics);
	let area_prefix = |area: &LifeArea| {
		text(format!("{}/", area.name))
			.size(title_size)
			.wrapping(text::Wrapping::WordOrGlyph)
	};
	let editable = title.on_input.is_some();
	let title: Element<'a, Message> = if open.editing_title
		&& let Some(on_input) = title.on_input
	{
		let input = controls::text_input(title.placeholder, title.typed)
			.id(iced::widget::Id::new(open.title_id))
			.on_input(on_input)
			.on_submit(msg(Action::FinishTitle))
			.size(title_size)
			.width(Fill);
		let line: Element<'a, Message> = match title.area {
			Some(area) => row![area_prefix(area).style(text::secondary), input]
				.spacing(4)
				.align_y(Alignment::Center)
				.into(),
			None => input.into(),
		};
		let mut field = column![line].spacing(4);
		match &open.name_error {
			Some(error) => field = field.push(text(error).size(size).style(text::danger)),
			None => {
				field = field.push(
					text("Press Enter when done")
						.size(size - 2.0)
						.style(text::secondary),
				)
			}
		}
		field.into()
	} else {
		let untitled = title.name.trim().is_empty();
		let shown = if untitled {
			title.placeholder
		} else {
			title.name
		};
		let mut caption = text(shown)
			.size(title_size)
			.font(BOLD)
			.wrapping(text::Wrapping::WordOrGlyph);
		if untitled {
			caption = caption.style(text::secondary);
		}
		let name: Element<'a, Message> = if editable {
			button(caption)
				.padding(0)
				.style(controls::ghost)
				.on_press(msg(Action::EditTitle))
				.width(if title.area.is_some() {
					Length::Shrink
				} else {
					Fill
				})
				.into()
		} else {
			caption.into()
		};
		match title.area {
			Some(area) => row![
				button(area_prefix(area))
					.padding(0)
					.style(controls::ghost)
					.on_press(open_msg(Selection::Area(area.id))),
				name,
			]
			.wrap()
			.into(),
			None => name,
		}
	};
	let chip = match color_menu {
		Some(menu) => color_chip(
			kind.to_owned(),
			color,
			open.color_menu,
			msg(Action::ColorMenu),
			msg(Action::CloseColorMenu),
			menu,
			metrics,
		),
		None => kind_chip(kind.to_owned(), color, metrics),
	};
	row![container(title).width(Fill), chip]
		.spacing(8)
		.align_y(Alignment::Start)
		.width(Fill)
		.into()
}

/// The color controls under an area's or project's kind chip.
fn color_menu<'a>(open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	item_color_picker(
		&open.color_input,
		metrics,
		|input| msg(Action::ColorInput(input)),
		|input| msg(Action::ColorInput(input)),
	)
}

/// The page of the area in `open`, under [`area_bar`].
fn area_page<'a>(state: &'a State, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let Selection::Area(id) = open.selection else {
		return Space::new().into();
	};
	let Some(area) = state.config.projects.area(id) else {
		return Space::new().into();
	};
	let size = metrics.label();
	let editable = area.id != OTHER_AREA;
	// The goal, objective or project open in the panel beside, marked in the lists.
	let picked = state
		.life_beside_open()
		.then(|| state.life.beside.as_ref().map(|beside| beside.selection))
		.flatten();

	let mut page = column![panel_title(
		open,
		"Area",
		area_color(area),
		TitleEdit {
			name: &area.name,
			typed: &open.name,
			placeholder: "Life area name",
			on_input: editable.then(|| Box::new(|name| msg(Action::Rename(name))) as _),
			area: None,
		},
		editable.then(|| color_menu(open, metrics)),
		metrics,
	)]
	.spacing(metrics.spacing)
	.width(Fill);

	page = page.push(confirm_remove(
		open,
		"life area",
		"Its projects and habits move to Other, and its goals and objectives are removed.",
		metrics,
	));

	if !editable {
		page = page.push(label(area.summary.as_str(), metrics));
	} else {
		page = page.push(
			controls::text_editor(&open.summary)
				.id(iced::widget::Id::new(AREA_SUMMARY_ID))
				.placeholder("Briefly describe this part of your life")
				.on_action(|action| msg(Action::SummaryEdited(action)))
				.size(size)
				.padding(4)
				.style(controls::quiet_editor_style),
		);
		page = page.push(vision(area, open, metrics));

		// Goals, with the progress they are listed by.
		let filter = state.life.goal_filter;
		let filter_picker = dropdown(
			&Status::ALL,
			filter,
			Status::label,
			|status| msg(Action::GoalFilter(status)),
			size,
		);
		page = page.push(gap());
		page = page.push(
			panel_heading("Goals", None, metrics)
				.push(filter_picker)
				.push(add_toggle(
					"Add goal",
					Adding::Goal,
					open.adding_goal,
					metrics,
				))
				.spacing(8),
		);
		if open.adding_goal {
			page = page.push(add_box(
				Adding::Goal,
				"New goal",
				&open.new_goal,
				|name| msg(Action::NewGoal(name)),
				msg(Action::AddGoal),
				metrics,
			));
		}
		let goals: Vec<_> = area
			.goals
			.iter()
			.filter(|goal| goal.status == filter)
			.collect();
		for goal in goals.iter().copied() {
			page = page.push(goal_card(state, area, goal, open, picked, metrics));
		}
		if area.goals.is_empty() {
			page = page.push(label(
				"What do you want in this part of your life? Goals can be big and open-ended.",
				metrics,
			));
		} else if goals.is_empty() {
			page = page.push(label(
				format!("No {} goals.", filter.label().to_lowercase()),
				metrics,
			));
		}
	}

	if area.goals.is_empty() {
		page = page
			.push(gap())
			.push(project_list(state, area.id, None, open, metrics));
		page = page
			.push(gap())
			.push(habit_list(state, area.id, None, metrics));
	}

	page.into()
}

/// An area's vision: one line of how it starts until it is opened.
fn vision<'a>(area: &'a LifeArea, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let to = |caption: &'static str, mode: VisionMode| {
		button(text(caption).size(size - 1.0))
			.padding([2, 6])
			.on_press(msg(Action::VisionMode(mode)))
	};
	let title = || text("Vision").size(size).font(BOLD);
	let written = !area.vision.trim().is_empty();
	match open.vision_mode {
		VisionMode::Edit => column![
			row![
				title().width(Fill),
				to("Done", VisionMode::View).style(controls::secondary),
			]
			.align_y(Alignment::Center),
			controls::text_editor(&open.vision)
				.placeholder(
					"Picture this part of your life a few years from now. Markdown works: # headings, - bullets, **bold**",
				)
				.on_action(|action| msg(Action::VisionEdited(action)))
				.size(size + 1.0)
				.height(Length::Fixed((metrics.size.height * 0.3).max(140.0))),
		]
		.spacing(4)
		.into(),
		_ if !written => row![
			title(),
			label("Picture this part of your life in a few years.", metrics).width(Fill),
			to("Write", VisionMode::Edit).style(controls::secondary),
		]
		.spacing(8)
		.align_y(Alignment::Center)
		.into(),
		VisionMode::View => container(
			column![
				row![
					title().width(Fill),
					to("Edit", VisionMode::Edit).style(super::notes::on_note),
					to("Fold", VisionMode::Folded).style(super::notes::on_note),
				]
				.align_y(Alignment::Center),
				super::notes::rendered(&area.vision, size + 1.0),
			]
			.spacing(4),
		)
		.padding([5, 10])
		.width(Fill)
		.style(super::notes::note_surface(Pastel::default()))
		.into(),
		VisionMode::Folded => container(
			button(
				row![
					title(),
					container(
						text(first_words(&area.vision, 60))
							.size(size)
							.wrapping(text::Wrapping::None)
					)
					.width(Fill)
					.clip(true),
					text("Read").size(size - 1.0),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			)
			.padding([4, 10])
			.width(Fill)
			.on_press(msg(Action::VisionMode(VisionMode::View)))
			.style(super::notes::on_note),
		)
		.width(Fill)
		.style(super::notes::note_surface(Pastel::default()))
		.into(),
	}
}

/// How Markdown starts, without its marks: whole words of its first line of
/// text, up to `limit` characters.
fn first_words(markdown: &str, limit: usize) -> String {
	let line = markdown
		.lines()
		.map(|line| {
			line.trim_start_matches(|c: char| c.is_whitespace() || "#>-*+".contains(c))
				.replace(['*', '`'], "")
		})
		.find(|line| !line.trim().is_empty())
		.unwrap_or_default();
	let line = line.trim();
	if line.chars().count() <= limit {
		return line.to_owned();
	}
	let cut: String = line.chars().take(limit).collect();
	let words = cut
		.rsplit_once(' ')
		.map_or(cut.as_str(), |(words, _)| words);
	format!("{}…", words.trim_end_matches([',', '.', ';', ':']))
}

/// A goal on an area's page: its name and description over the objectives
/// that reach it. The habits and projects that carry out an objective hang
/// under it, and those with no objective follow, in line with the objectives.
/// Each opens in the panel beside.
fn goal_card<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: &'a crate::config::Goal,
	open: &'a Open,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let selection = Selection::Goal(goal.id);
	let adding = open.adding_objective_to == Some(goal.id);
	let objectives: Vec<_> = area.objectives_of(goal.id).collect();

	let mut words = column![
		text(&goal.name)
			.size(size + 2.0)
			.font(BOLD)
			.wrapping(text::Wrapping::WordOrGlyph)
	]
	.spacing(1)
	.width(Fill);
	if !goal.description.trim().is_empty() {
		words = words.push(label(goal.description.trim(), metrics));
	}
	let caption = if adding {
		"Cancel"
	} else if objectives.is_empty() {
		"+ Objective"
	} else {
		"+"
	};
	let add = button(text(caption).size(if caption == "+" { size + 4.0 } else { size }))
		.padding([3, 8])
		.on_press(msg(Action::ToggleAdd(Adding::ObjectiveOf(goal.id))))
		.style(controls::ghost);
	let head = container(
		row![
			button(words)
				.padding([6, 9])
				.width(Fill)
				.on_press(open_beside_msg(selection))
				.style(controls::bare),
			add,
		]
		.spacing(4)
		.align_y(Alignment::Center),
	)
	.padding(iced::Padding::ZERO.right(6))
	.style(card_head(true, picked == Some(selection)));

	let mut rows = column![head].width(Fill);
	for objective in objectives {
		rows = rows
			.push(hairline())
			.push(objective_line(state, objective, picked, metrics))
			.push(carriers(state, objective, picked, metrics));
	}
	if adding {
		rows = rows.push(hairline());
		rows = rows.push(
			container(new_objective(
				state,
				Adding::ObjectiveOf(goal.id),
				goal.id,
				open,
				metrics,
			))
			.padding([6, 9]),
		);
	}
	for line in loose_lines(state, area, goal.id, picked, metrics) {
		rows = rows.push(hairline()).push(line);
	}
	card(
		rows.push(hairline())
			.push(new_project_line(goal.id, open, metrics)),
	)
}

/// The width of what leads a row in a card: an objective's mark, a habit's
/// dot or a project's folder.
const MARK: f32 = 16.0;
/// The space on either side of it.
const MARK_GAP: f32 = 9.0;
/// How far a nested row stops short of the card's edge.
const NESTED_INSET: f32 = 4.0;
/// The narrowest page with room for a habit's week beside its name.
const WEEK_MIN_WIDTH: f32 = 340.0;

/// A habit or project as a row in a card, led by `mark`. One that is `nested`
/// is set in as far as the name of the objective over it, and is shorter.
fn item_line<'a>(
	mark: Element<'a, Message>,
	name: String,
	trailing: Option<Element<'a, Message>>,
	on_press: Message,
	picked: bool,
	nested: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let line = button(
		row![
			container(mark).center_x(Length::Fixed(MARK)),
			text(name)
				.size(metrics.label())
				.wrapping(text::Wrapping::WordOrGlyph)
				.width(Fill),
		]
		.push(trailing)
		.spacing(MARK_GAP)
		.align_y(Alignment::Center),
	)
	.padding(if nested {
		iced::Padding::from([4.0, MARK_GAP]).right(MARK_GAP - NESTED_INSET)
	} else {
		iced::Padding::from([6.0, MARK_GAP])
	})
	.width(Fill)
	.on_press(on_press)
	.style(controls::bare);
	let line = container(line)
		.width(Fill)
		.style(move |theme: &Theme| container::Style {
			background: picked.then(|| picked_fill(theme).into()),
			border: Border {
				radius: if nested { controls::RADIUS_ROW } else { 0.0 }.into(),
				..Border::default()
			},
			..container::Style::default()
		});
	container(line)
		.padding(iced::Padding::ZERO.left(if nested { MARK + MARK_GAP } else { 0.0 }))
		.into()
}

fn habit_line<'a>(
	state: &'a State,
	habit: &'a crate::habits::Habit,
	nested: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let picked =
		state.life_habit_open() && state.life.beside_habit.as_deref() == Some(habit.id.as_str());
	let name = if habit.archived {
		format!("{} · Archived", habit.name)
	} else {
		habit.name.clone()
	};
	item_line(
		habit_dot(habit.color),
		name,
		(metrics.size.width >= WEEK_MIN_WIDTH).then(|| week_dots(state, habit)),
		msg(Action::OpenHabit(habit.id.clone())),
		picked,
		nested,
		metrics,
	)
}

fn project_line<'a>(
	project: &'a crate::config::Project,
	open: fn(Selection) -> Message,
	picked: Option<Selection>,
	nested: bool,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let color = project.color().unwrap_or(NO_COLOR);
	let selection = Selection::Project(project.id);
	item_line(
		icon(ActionIcon::Folder, metrics.label() + 1.0, move |_| color),
		project.name.clone(),
		None,
		open(selection),
		picked == Some(selection),
		nested,
		metrics,
	)
}

/// The habits and projects that carry out an objective, hung from its mark by
/// a thin line. Nothing when there are none.
fn carriers<'a>(
	state: &'a State,
	objective: &'a Objective,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	let habits = objective
		.habits
		.iter()
		.filter_map(|habit| state.habits.library.habit(habit))
		.map(|habit| habit_line(state, habit, true, metrics));
	let projects = objective
		.projects
		.iter()
		.filter_map(|&project| state.config.projects.get(project))
		.map(|project| project_line(project, open_beside_msg, picked, true, metrics));
	let lines: Vec<_> = habits.chain(projects).collect();
	if lines.is_empty() {
		return None;
	}
	let guide =
		container(Space::new().width(1.0).height(Fill)).style(|theme: &Theme| container::Style {
			background: Some(controls::edge_color(theme).into()),
			..container::Style::default()
		});
	Some(
		stack![
			container(column(lines)).padding(iced::Padding::ZERO.right(NESTED_INSET).bottom(5)),
			container(guide).padding(
				iced::Padding::ZERO
					.left(MARK_GAP + (MARK - 1.0) / 2.0)
					.bottom(8)
			),
		]
		.into(),
	)
}

/// The habits and projects of a goal that no objective of its area is carried
/// out by.
fn loose_lines<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: u64,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let habits = habits_in(state, area.id, Some(goal))
		.into_iter()
		.filter(|habit| !area.has_habit(&habit.id))
		.map(|habit| habit_line(state, habit, false, metrics));
	let projects = projects_in(state, area.id, Some(goal))
		.into_iter()
		.filter(|project| !area.has_project(project.id))
		.map(|project| project_line(project, open_beside_msg, picked, false, metrics));
	habits.chain(projects).collect()
}

/// The last row of a goal's card, which adds a project to the goal.
fn new_project_line<'a>(goal: u64, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	if open.adding_project_to != Some(goal) {
		return button(
			row![
				container(text("+").size(size + 2.0).style(text::secondary))
					.center_x(Length::Fixed(MARK)),
				text("Project").size(size).style(text::secondary),
			]
			.spacing(MARK_GAP)
			.align_y(Alignment::Center),
		)
		.padding([4.0, MARK_GAP])
		.width(Fill)
		.on_press(msg(Action::ToggleAdd(Adding::ProjectOf(goal))))
		.style(controls::bare)
		.into();
	}
	let draft = open.new_projects.get(&goal);
	let cancel = button(text("Cancel").size(size))
		.on_press(msg(Action::ToggleAdd(Adding::ProjectOf(goal))))
		.style(controls::ghost);
	let mut field = column![
		row![
			container(add_box(
				Adding::ProjectOf(goal),
				"New project, e.g. School/Physics",
				draft.map_or("", |draft| draft.name.as_str()),
				move |name| msg(Action::NewProject(goal, name)),
				msg(Action::AddProject(goal)),
				metrics,
			))
			.width(Fill),
			cancel,
		]
		.spacing(4)
		.align_y(Alignment::Center)
	]
	.spacing(4);
	if let Some(error) = draft.and_then(|draft| draft.error.as_deref()) {
		field = field.push(text(error).size(size).style(text::danger));
	}
	container(field).padding([6.0, MARK_GAP]).into()
}

/// The fill of what is open in the panel beside, under a card's own text.
fn picked_fill(theme: &Theme) -> Color {
	let p = theme.extended_palette();
	// The dark tint is strong enough to swallow the quieter text on it.
	let share = if p.is_dark { 0.4 } else { 1.0 };
	iced::theme::palette::mix(
		controls::card_color(theme).color,
		p.primary.weak.color,
		share,
	)
}

/// An objective in its goal's card, on one line.
fn objective_line<'a>(
	state: &'a State,
	objective: &'a Objective,
	picked: Option<Selection>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::life::today();
	let progress = objective.progress(state);
	let pace = objective.pace(today, state);
	let selection = Selection::Objective(objective.id);
	let picked = picked == Some(selection);

	let mut details = Vec::new();
	if objective.status.is_open() {
		details.extend(progress.map(percent));
		if pace == Pace::Behind {
			details.push(pace.label().to_owned());
		}
		details.push(match objective.due {
			Some(due) => {
				let due_in = due_label(due, today);
				// "Due" is plain from a date alone.
				match due_in.strip_prefix("Due ") {
					Some(date) if (due - today).num_days() > 6 => date.to_owned(),
					_ => due_in,
				}
			}
			None => "No due date".into(),
		});
	} else {
		details.push(pace.label().to_owned());
	}
	let tone = matches!(pace, Pace::Behind | Pace::Overdue).then(|| pace_tone(pace));

	let mut line = row![
		text(&objective.name)
			.size(size)
			.wrapping(text::Wrapping::WordOrGlyph)
			.width(Fill)
	]
	.spacing(6)
	.align_y(Alignment::Center);
	if objective.focus {
		line = line.push(icon(ActionIcon::StarFilled, size, |theme| {
			theme.palette().primary
		}));
	}
	line = line.push(
		text(details.join(" · "))
			.size(size - 1.0)
			.style(move |theme: &Theme| text::Style {
				color: Some(match tone {
					Some(tone) => tone_color(theme, tone),
					None => secondary_color(theme),
				}),
			}),
	);

	container(
		row![
			container(objective_mark(objective, progress, pace))
				.padding(iced::Padding::ZERO.left(MARK_GAP)),
			button(line)
				.padding([6, 9])
				.width(Fill)
				.on_press(open_beside_msg(selection))
				.style(controls::bare),
		]
		.align_y(Alignment::Center),
	)
	.style(move |theme: &Theme| container::Style {
		background: picked.then(|| picked_fill(theme).into()),
		..container::Style::default()
	})
	.into()
}

/// The projects and habits of a goal, on its page.
fn goal_items<'a>(
	state: &'a State,
	area: u64,
	goal: u64,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let draft = open.new_projects.get(&goal);
	let mut projects = column![
		project_list(state, area, Some(goal), open, metrics),
		add_row(
			"New project",
			draft.map_or("", |draft| draft.name.as_str()),
			"Add project",
			move |name| msg(Action::NewProject(goal, name)),
			msg(Action::AddProject(goal)),
			controls::primary,
			metrics,
		),
	]
	.spacing(6);
	if let Some(error) = draft.and_then(|draft| draft.error.as_deref()) {
		projects = projects.push(text(error).size(metrics.label()).style(text::danger));
	}
	column![projects, habit_list(state, area, Some(goal), metrics)]
		.spacing(metrics.spacing)
		.width(Fill)
		.into()
}

/// The projects under a goal, or in an area and under none.
fn projects_in(state: &State, area: u64, goal: Option<u64>) -> Vec<&crate::config::Project> {
	let projects = &state.config.projects;
	projects
		.sorted()
		.into_iter()
		.filter(|project| match goal {
			Some(goal) => projects.project_goal(project) == Some(goal),
			None => {
				projects.project_goal(project).is_none()
					&& projects.resolve_area(project.area) == area
			}
		})
		.collect()
}

/// The habits under a goal, or in an area and under none.
fn habits_in(state: &State, area: u64, goal: Option<u64>) -> Vec<&crate::habits::Habit> {
	let projects = &state.config.projects;
	(state.habits.library.habits.iter())
		.filter(|habit| match goal {
			Some(goal) => projects.habit_goal(habit) == Some(goal),
			None => projects.habit_goal(habit).is_none() && projects.habit_area(habit) == area,
		})
		.collect()
}

/// Lines in a card, with a thin line between them.
fn lines_card<'a>(lines: impl Iterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
	let rows = lines
		.enumerate()
		.fold(column![].width(Fill), |rows, (index, line)| {
			rows.push((index > 0).then(hairline)).push(line)
		});
	card(rows)
}

fn project_list<'a>(
	state: &'a State,
	area: u64,
	goal: Option<u64>,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let (picked, open_with) = match open.selection {
		Selection::Area(_) => (
			state.life.beside.as_ref().map(|beside| beside.selection),
			open_beside_msg as fn(Selection) -> Message,
		),
		_ => (None, open_msg as fn(Selection) -> Message),
	};
	let in_area = projects_in(state, area, goal);
	let mut list = column![].spacing(6);
	match goal {
		Some(_) => list = list.push(panel_heading("Projects", None, metrics)),
		None => {
			list = list.push(
				panel_heading("Projects", None, metrics)
					.push(add_toggle(
						"Add project",
						Adding::Project,
						open.adding_project,
						metrics,
					))
					.spacing(8),
			);
			if open.adding_project {
				list = list.push(add_box(
					Adding::Project,
					"New project, e.g. School/Physics",
					&open.new_project,
					|name| msg(Action::NewAreaProject(name)),
					msg(Action::AddAreaProject),
					metrics,
				));
				if let Some(error) = &open.new_project_error {
					list = list.push(text(error).size(size).style(text::danger));
				}
			}
		}
	}
	if in_area.is_empty() {
		list = list.push(label("No projects.", metrics));
	} else {
		list =
			list.push(lines_card(in_area.into_iter().map(|project| {
				project_line(project, open_with, picked, false, metrics)
			})));
	}
	list.into()
}

/// The habits in an area with no goals, or under a goal. On an area's page
/// each opens its page from the Habits tab beside it, where its area and goal
/// can be changed.
fn habit_list<'a>(
	state: &'a State,
	area: u64,
	goal: Option<u64>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let habits = habits_in(state, area, goal);
	let list = column![panel_heading("Habits", None, metrics)].spacing(6);
	if habits.is_empty() {
		list.push(label("No habits.", metrics))
	} else {
		list.push(lines_card(
			(habits.into_iter()).map(|habit| habit_line(state, habit, false, metrics)),
		))
	}
	.into()
}

/// The page of the habit picked from an area's page, as on the Habits tab.
/// Its Close button dismisses the habit and keeps the area open.
pub fn habit_panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	super::habits::panel(state, metrics).map(|message| match message {
		Message::Habits(crate::habits::Action::Close) => msg(Action::CloseHabit),
		message => message,
	})
}

/// The life area a habit is listed in, chosen on its page.
pub(crate) fn habit_area_picker<'a>(
	state: &'a State,
	habit: &'a crate::habits::Habit,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let options = area_choices(projects);
	let current = options
		.iter()
		.find(|choice| choice.id == projects.habit_area(habit))
		.cloned();
	let id = habit.id.clone();
	controls::pick_list(options, current, move |to: Choice<u64>| {
		msg(Action::MoveHabit(id.clone(), to.id))
	})
	.text_size(metrics.label())
	.into()
}

/// The least height of a box for a few lines of text, which grows with what
/// is written.
fn three_lines(size: f32) -> f32 {
	3.0 * size * 1.3 + 10.0
}

fn goal_panel<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: &'a crate::config::Goal,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = goal.id;

	let summary = controls::text_editor(&open.goal_summary)
		.placeholder("What reaching it looks like")
		.on_action(|action| msg(Action::GoalSummaryEdited(action)))
		.size(size)
		.min_height(three_lines(size));
	let why = controls::text_editor(&open.goal_why)
		.placeholder("Why does this matter to you?")
		.on_action(|action| msg(Action::GoalWhyEdited(action)))
		.size(size)
		.min_height(three_lines(size));

	let status_picker = dropdown(
		&Status::ALL,
		goal.status,
		Status::label,
		move |status| msg(Action::GoalStatus(id, status)),
		size,
	);

	let mut page = column![
		panel_title(
			open,
			"Goal",
			area_color(area),
			TitleEdit {
				name: &goal.name,
				typed: &goal.name,
				placeholder: "Untitled goal",
				on_input: Some(Box::new(move |name| msg(Action::GoalName(id, name)))),
				area: None,
			},
			None,
			metrics,
		),
		label("Summary", metrics),
		summary,
		label("Why it matters", metrics),
		why,
	]
	.spacing(metrics.spacing)
	.width(Fill);

	let objectives: Vec<_> = area.objectives_of(id).collect();
	let has_objectives = !objectives.is_empty();
	page = page.push(gap());
	page = page.push(
		panel_heading("Objectives", None, metrics)
			.push(add_toggle(
				"Add objective",
				Adding::Objective,
				open.adding_objective,
				metrics,
			))
			.spacing(8),
	);
	page = page.push(label(
		"How will you reach it? Make each objective specific and measurable, with a date.",
		metrics,
	));
	if open.adding_objective {
		page = page.push(new_objective(state, Adding::Objective, id, open, metrics));
	}
	for objective in objectives {
		page = page.push(objective_row(state, area, objective, metrics));
	}

	page = page
		.push(gap())
		.push(goal_items(state, area.id, id, open, metrics));

	let remove = if has_objectives {
		label(
			"Move or remove this goal's objectives before removing the goal.",
			metrics,
		)
		.into()
	} else {
		remove_control(open, "goal", "", metrics)
	};
	page.push(gap())
		.push(
			row![status_picker, container(remove).width(Fill)]
				.spacing(10)
				.align_y(Alignment::Center),
		)
		.into()
}

/// The two kinds of objective, to choose between.
fn structure_picker<'a>(
	chosen: Structure,
	on: impl Fn(Structure) -> Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	row(Structure::ALL.map(|structure| {
		button(text(structure.label()).size(metrics.label()))
			.padding([4, 10])
			.style(controls::nav(structure == chosen))
			.on_press(on(structure))
			.into()
	}))
	.spacing(4)
	.wrap()
	.into()
}

/// The box a new objective is made in. A structured one needs a measurement
/// and a rule before it can be added; its name can be left to those.
fn new_objective<'a>(
	state: &'a State,
	adding: Adding,
	goal: u64,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let structured = open.new_structure == Structure::Structured;
	let named = open.new_rule.as_ref().and_then(RuleForm::name);
	let placeholder = match named {
		Some(name) if structured => format!("Name, or leave it as “{name}”"),
		_ if structured => "Name (optional), e.g. Be under 200 lb".to_owned(),
		_ => "New objective, e.g. Run 30 km a week by March".to_owned(),
	};
	let mut content = column![
		structure_picker(
			open.new_structure,
			|structure| msg(Action::NewStructure(structure)),
			metrics,
		),
		label(open.new_structure.hint(), metrics),
	]
	.spacing(6)
	.width(Fill);
	if structured {
		let choose = crate::metrics::Choose::new(move |metric| {
			msg(Action::NewMeasured(goal, Box::new(metric)))
		});
		let lines = rule_lines(
			state,
			&format!("new-objective-{goal}"),
			open.new_rule.as_ref(),
			choose,
			|edit| msg(Action::NewRule(edit)),
			|_| None,
			metrics,
		);
		content = lines
			.into_iter()
			.fold(content, |content, line| content.push(line));
	}
	content = content.push(add_box(
		adding,
		&placeholder,
		&open.new_objective,
		|name| msg(Action::NewObjective(name)),
		msg(Action::AddObjective),
		metrics,
	));
	if let Some(error) = open.new_objective_error {
		content = content.push(text(error).size(metrics.label()).style(text::danger));
	}
	content.into()
}

/// A setting on an objective's page: what it is, then its value.
fn property<'a>(
	caption: &'static str,
	value: impl Into<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	row![
		label(caption, metrics).width(Length::Fixed(metrics.label() * 6.4)),
		container(value).width(Fill),
	]
	.spacing(6)
	.align_y(Alignment::Center)
	.into()
}

/// An offer in the menu under an objective's due date.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DueChoice {
	Never,
	On(NaiveDate),
	By(Horizon, NaiveDate),
	Pick,
}

impl std::fmt::Display for DueChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Never => f.write_str("No due date"),
			Self::On(date) => f.write_str(&full_date(*date)),
			Self::By(horizon, end) => write!(
				f,
				"End of {} · {}",
				horizon.label().to_lowercase(),
				end.format("%b %-d")
			),
			Self::Pick => f.write_str("Choose a date…"),
		}
	}
}

fn full_date(date: NaiveDate) -> String {
	date.format("%b %-d, %Y").to_string()
}

/// When an objective runs from and to.
fn objective_dates<'a>(
	state: &State,
	objective: &Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let today = crate::life::today();
	let week = crate::life::week_start(state, today);
	let value = |date: Option<NaiveDate>| date.map(|d| d.to_string()).unwrap_or_default();

	let start = button(text(objective.start.map_or("No start".into(), full_date)).size(size))
		.padding([4, 6])
		.on_press(controls::open_picker(
			&value(objective.start),
			true,
			false,
			move |value| msg(Action::Start(id, value)),
		))
		.style(controls::ghost);

	let mut choices = vec![DueChoice::Never];
	choices.extend(Horizon::ALL.map(|horizon| DueChoice::By(horizon, horizon.end(today, week))));
	choices.push(DueChoice::Pick);
	let picker_value = value(objective.due);
	let due = controls::pick_list(
		choices,
		Some(objective.due.map_or(DueChoice::Never, DueChoice::On)),
		move |choice| match choice {
			DueChoice::Never => msg(Action::Due(id, String::new())),
			DueChoice::On(date) => msg(Action::Due(id, date.to_string())),
			DueChoice::By(horizon, _) => msg(Action::DueBy(id, horizon)),
			DueChoice::Pick => controls::open_picker(&picker_value, true, false, move |value| {
				msg(Action::Due(id, value))
			}),
		},
	)
	.text_size(size)
	.padding([4, 6])
	.style(controls::quiet_pick_list_style);

	row![start, label("to", metrics), due]
		.spacing(4)
		.align_y(Alignment::Center)
		.wrap()
		.into()
}

fn objective_panel<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;

	let description =
		controls::text_input("Details: what, how much, by when", &objective.description)
			.on_input(move |description| msg(Action::ObjectiveDescription(id, description)))
			.size(size)
			.padding(4)
			.style(controls::title_input_style)
			.width(Fill);

	// The goal it serves.
	let goal_options: Vec<_> = area
		.goals
		.iter()
		.map(|goal| Choice {
			id: goal.id,
			name: goal.name.clone(),
		})
		.collect();
	let selected_goal = goal_options
		.iter()
		.find(|c| c.id == objective.goal)
		.cloned();
	let goal_picker = controls::pick_list(goal_options, selected_goal, move |to: Choice<u64>| {
		msg(Action::ObjectiveGoal(id, to.id))
	})
	.text_size(size)
	.padding([4, 6])
	.style(controls::quiet_pick_list_style);
	let status_picker = dropdown(
		&Status::ALL,
		objective.status,
		Status::label,
		move |status| msg(Action::ObjectiveStatus(id, status)),
		size + 1.0,
	)
	.padding([4, 6])
	.style(controls::quiet_pick_list_style);
	let structure = objective.measure.structure();
	let kind = structure_picker(
		structure,
		move |to| {
			msg(Action::Measure(
				id,
				match to {
					_ if to == structure => objective.measure,
					Structure::Structured => Measure::Metric,
					Structure::Unstructured => Measure::None,
				},
			))
		},
		metrics,
	);
	// A number checked in by hand is only there for those that have one.
	let mut unstructured = Measure::UNSTRUCTURED.to_vec();
	if objective.measure == Measure::Number {
		unstructured.push(Measure::Number);
	}
	let measure_picker = dropdown(
		&unstructured,
		objective.measure,
		Measure::label,
		move |measure| msg(Action::Measure(id, measure)),
		size + 1.0,
	)
	.padding([4, 6])
	.style(controls::quiet_pick_list_style);

	// Only an active objective can be in focus.
	let focused = objective.focus;
	let accent = move |theme: &Theme| {
		if focused {
			theme.palette().primary
		} else {
			secondary_color(theme)
		}
	};
	let star = if focused {
		ActionIcon::StarFilled
	} else {
		ActionIcon::Star
	};
	let focus = objective.status.is_open().then(|| {
		button(
			row![
				icon(star, size, accent),
				text("Focus this week")
					.size(size)
					.style(move |theme: &Theme| text::Style {
						color: Some(accent(theme)),
					}),
			]
			.spacing(5)
			.align_y(Alignment::Center),
		)
		.padding([4, 6])
		.on_press(msg(Action::Focus(id, !focused)))
		.style(controls::ghost)
	});

	let mut measure = column![property("Kind", kind, metrics)].spacing(4);
	if structure == Structure::Unstructured {
		measure = measure.push(property("Progress", measure_picker, metrics));
	}
	match objective.measure {
		Measure::Number => {
			measure = measure.push(property(
				"",
				number_range(objective, open, metrics),
				metrics,
			));
			// It needs a number to reach.
			if objective.target.is_some() {
				measure = measure.push(property(
					"",
					column![
						button(text("Make it a measurement").size(size))
							.on_press(msg(Action::MakeMeasurement(id)))
							.style(controls::secondary),
						label(
							"Keeps what was checked in as a measurement of its own, with a rule and milestones.",
							metrics,
						),
					]
					.spacing(4),
					metrics,
				));
			}
		}
		Measure::Metric => {
			for line in metric_rule(state, objective, open, metrics) {
				measure = measure.push(line);
			}
		}
		_ => {}
	}

	column![
		panel_title(
			open,
			"Objective",
			area_color(area),
			TitleEdit {
				name: &objective.name,
				typed: &objective.name,
				placeholder: "Untitled objective",
				on_input: Some(Box::new(move |name| msg(Action::ObjectiveName(id, name)))),
				area: None,
			},
			None,
			metrics,
		),
		description,
		confirm_remove(
			open,
			"objective",
			"Its check-ins and milestones go with it.",
			metrics,
		),
		hairline(),
		objective_progress(state, objective, open, metrics),
		hairline(),
		column![
			property(
				"Status",
				row![status_picker, focus]
					.spacing(4)
					.align_y(Alignment::Center),
				metrics
			),
			property("Goal", goal_picker, metrics),
		]
		.spacing(2),
		hairline(),
		column![
			property("Dates", objective_dates(state, objective, metrics), metrics),
			measure,
		]
		.spacing(2),
		hairline(),
		carried_out_by(state, objective, metrics),
	]
	.spacing(metrics.spacing.min(8.0))
	.width(Fill)
	.into()
}

/// How an objective is going, and what moves it along: today's value, the
/// milestones to tick, or that it is done.
fn objective_progress<'a>(
	state: &'a State,
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let today = crate::life::today();
	let progress = objective.progress(state);
	let pace = objective.pace(today, state);
	let done = objective.status == Status::Done;

	let set = |caption: &'static str, status: Status| {
		button(text(caption).size(size - 1.0))
			.on_press(msg(Action::ObjectiveStatus(id, status)))
			.style(controls::secondary)
	};
	if objective.measure == Measure::None {
		let act = match objective.status {
			Status::Done => set("Reopen", Status::Active),
			_ => set("Mark as done", Status::Done),
		};
		return row![act, Space::new().width(Fill), pace_chip(pace, size)]
			.align_y(Alignment::Center)
			.into();
	}

	let gone = objective
		.status
		.is_open()
		.then(|| zenosyne_core::life::elapsed(objective.start, objective.due, today))
		.flatten();
	let mut content = column![
		row![
			text(objective.measure_detail(state).unwrap_or_default())
				.size(size)
				.width(Fill),
			pace_chip(pace, size),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		row![
			container(pace_bar(progress, gone, pace)).width(Fill),
			text(progress.map(percent).unwrap_or_else(|| "–".into()))
				.size(size)
				.width(Length::Fixed(size * 2.8))
				.align_x(iced::alignment::Horizontal::Right),
		]
		.spacing(8)
		.align_y(Alignment::Center),
	]
	.spacing(4)
	.width(Fill);
	if done {
		return content.push(set("Reopen", Status::Active)).into();
	}
	match objective.measure {
		Measure::Number => content = content.push(check_ins(objective, open, metrics)),
		Measure::Milestones => {
			content = content.push(milestone_editor(state, objective, open, metrics))
		}
		Measure::Habits => {
			content = content.push(label(
				"Progress is the average strength of the habits below.",
				metrics,
			));
		}
		Measure::Metric => {
			content = content.push(metric_record(state, objective, open, metrics));
			if pace == Pace::Reached {
				content = content.push(set("Mark as done", Status::Done));
			}
		}
		Measure::None => {}
	}
	content.into()
}

/// The measurement an objective is measured by, and the rule it is held
/// against.
fn metric_rule<'a>(
	state: &'a State,
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let id = objective.id;
	let today = crate::life::today();
	let measured = state.measured(id);
	let stands = |milestone: &str| {
		let measured = measured?;
		let place = (measured.steps.iter()).position(|step| step.milestone.id == milestone)?;
		Some(measured.milestones(today).swap_remove(place).1)
	};
	rule_lines(
		state,
		&format!("objective-{id}"),
		open.rule.as_ref(),
		crate::metrics::Choose::new(move |metric| msg(Action::Metric(id, Box::new(metric)))),
		move |edit| msg(Action::Rule(id, edit)),
		stands,
		metrics,
	)
}

/// The fields that choose a measurement and set the rule it is held against.
/// `key` tells them from others, and `stands` says how a milestone does.
fn rule_lines<'a>(
	state: &'a State,
	key: &str,
	form: Option<&'a RuleForm>,
	choose: crate::metrics::Choose,
	on: impl Fn(RuleEdit) -> Message + Clone + 'a,
	stands: impl Fn(&str) -> Option<String>,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let name = form.map(|form| {
		let form = form.shared();
		form.metric()
			.or_else(|| state.metrics.metric(&form.target().metric))
			.map_or_else(
				|| "No longer available".to_owned(),
				|metric| metric.name.clone(),
			)
	});
	let mut lines = vec![property(
		"Measurement",
		target_editor::metric_field(key, name, choose, metrics),
		metrics,
	)];
	if let Some(list) = target_editor::metric_list(state, key, metrics) {
		lines.push(property("", list, metrics));
	}
	let Some(form) = form else {
		return lines;
	};
	let shared = {
		let on = on.clone();
		move |edit| on(RuleEdit::Shared(edit))
	};
	lines.push(property(
		"Is",
		target_editor::is_row(form, on.clone(), metrics),
		metrics,
	));
	lines.push(property(
		"Milestones",
		target_editor::milestones(form, stands, on.clone(), metrics),
		metrics,
	));
	lines.push(property(
		"Over",
		target_editor::window_row(form.shared(), &Window::CHOICES, shared.clone(), metrics),
		metrics,
	));
	lines.push(property(
		"Reached",
		target_editor::success_row(form.shared(), shared, metrics),
		metrics,
	));
	let target = form.shared().target();
	if form.shared().kind() == Kind::Level && target.success.kind == SuccessKind::Now {
		lines.push(property(
			"Started at",
			row![
				controls::text_input("First reading", &form.started_at)
					.on_input(move |text| on(RuleEdit::StartedAt(text)))
					.size(metrics.label())
					.padding([3, 6])
					.width(Length::Fixed(metrics.label() * 7.0)),
				label(target.unit.symbol().to_owned(), metrics),
			]
			.spacing(6)
			.align_y(Alignment::Center),
			metrics,
		));
	}
	lines.push(property(
		"",
		target_editor::missing_from(form.finish().err(), metrics),
		metrics,
	));
	lines
}

/// How an objective measured by a metric has gone: since when its rule holds,
/// how often it did, and each time that changed.
fn metric_record<'a>(
	state: &'a State,
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	/// How far back its history goes on the page.
	const MOST: usize = 30;
	let size = metrics.label();
	let today = crate::life::today();
	let mut content = column![].spacing(2).width(Fill);
	let line = |name: String, value: String| {
		row![
			label(name, metrics).width(Length::Fixed(size * 7.0)),
			text(value).size(size - 1.0).width(Fill),
		]
		.spacing(6)
		.align_y(Alignment::Center)
	};
	if let Some(unit) = written_down_in(state, objective) {
		content = content.push(
			container(add_row(
				&value_today(unit),
				&open.check_in,
				"Check in",
				|value| msg(Action::CheckInValue(value)),
				msg(Action::CheckIn),
				controls::secondary,
				metrics,
			))
			.padding(iced::Padding::ZERO.bottom(4)),
		);
	}
	let mut hidden = 0;
	if let Some(measured) = state.measured(objective.id) {
		let (results, target) = (&measured.results, &measured.target);
		for (name, value) in results.facts(target, today) {
			content = content.push(line(name.to_owned(), value));
		}
		if open.show_all {
			for crossing in results.crossings.iter().take(MOST) {
				content = content.push(line(crossing.period.label(today), crossing.label(target)));
			}
		}
		hidden += results.crossings.len();
	}
	// What was written down by hand before it was linked is still its past.
	if open.show_all {
		for check_in in objective.check_ins.iter().rev().take(MOST) {
			content = content.push(line(
				full_date(check_in.date),
				format!(
					"Checked in {} {}",
					crate::life::format_number(check_in.value),
					objective.unit
				),
			));
		}
	}
	hidden += objective.check_ins.len();
	if hidden > 0 {
		content = content.push(
			button(
				text(if open.show_all {
					"Hide its history"
				} else {
					"Show its history"
				})
				.size(size - 1.0)
				.style(text::secondary),
			)
			.padding([2, 6])
			.on_press(msg(Action::ShowAll))
			.style(controls::ghost),
		);
	}
	content.into()
}

/// The unit an objective's number is written down in, if it is one that the
/// person writes down.
fn written_down_in<'a>(state: &'a State, objective: &Objective) -> Option<&'a Unit> {
	let rule = state.metrics.rule(objective.measured_by()?)?;
	(state.metrics.metric(rule.measurement())?.manual).then(|| rule.unit())
}

fn value_today(unit: &Unit) -> String {
	match unit.symbol() {
		"" => "Value today".into(),
		symbol => format!("Value today, in {symbol}"),
	}
}

/// What a number starts at and is to reach, and its unit.
fn number_range<'a>(
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let field = |placeholder: &str, value: &str| {
		controls::text_input(placeholder, value)
			.size(size)
			.padding([3, 6])
			.width(Fill)
	};
	row![
		container(label("From", metrics)).padding(iced::Padding::ZERO.left(6)),
		field("e.g. 90", &open.baseline).on_input(|text| msg(Action::Baseline(text))),
		label("to", metrics),
		field("e.g. 80", &open.target).on_input(|text| msg(Action::Target(text))),
		field("kg, km/week, …", &objective.unit).on_input(move |unit| msg(Action::Unit(id, unit))),
	]
	.spacing(6)
	.align_y(Alignment::Center)
	.into()
}

/// Today's value for a number, over the latest ones.
fn check_ins<'a>(
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	/// How many are listed before asking for more, and at most.
	const RECENT: usize = 3;
	const MOST: usize = 12;
	let size = metrics.label();
	let id = objective.id;
	let mut content = column![
		row![
			controls::text_input("Value today", &open.check_in)
				.on_input(|value| msg(Action::CheckInValue(value)))
				.on_submit(msg(Action::CheckIn))
				.size(size)
				.width(Length::FillPortion(2)),
			controls::text_input("Note (optional)", &open.check_in_note)
				.on_input(|note| msg(Action::CheckInNote(note)))
				.on_submit(msg(Action::CheckIn))
				.size(size)
				.width(Length::FillPortion(3)),
			button(text("Check in").size(size).center())
				.on_press(msg(Action::CheckIn))
				.style(controls::secondary),
		]
		.spacing(6)
		.align_y(Alignment::Center),
	]
	.spacing(2)
	.width(Fill);

	let shown = if open.show_all { MOST } else { RECENT };
	for check_in in objective.check_ins.iter().rev().take(shown) {
		let date = check_in.date;
		content = content.push(
			row![
				label(full_date(date), metrics).width(Length::Fixed(size * 7.0)),
				text(format!(
					"{} {}",
					crate::life::format_number(check_in.value),
					objective.unit
				))
				.size(size - 1.0)
				.width(Length::Fixed(size * 6.5)),
				label(check_in.note.as_str(), metrics).width(Fill),
				unlink_button(Action::RemoveCheckIn(id, date), metrics),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		);
	}
	if objective.check_ins.len() > RECENT {
		content = content.push(
			button(
				text(if open.show_all {
					"Show fewer"
				} else {
					"Show earlier"
				})
				.size(size - 1.0)
				.style(text::secondary),
			)
			.padding([2, 6])
			.on_press(msg(Action::ShowAll))
			.style(controls::ghost),
		);
	}
	content.into()
}

/// The × that takes something off a list.
fn unlink_button<'a>(action: Action, metrics: &Metrics) -> Element<'a, Message> {
	button(text("×").size(metrics.label()))
		.padding([0, 6])
		.on_press(msg(action))
		.style(controls::ghost)
		.into()
}

fn milestone_editor<'a>(
	state: &'a State,
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let mut list = column![].spacing(4).width(Fill);
	for milestone in &objective.milestones {
		let m = milestone.id;
		list = list.push(
			row![
				container(super::motion::squash(
					controls::checkbox(milestone.done)
						.label(milestone.name.as_str())
						.text_size(size)
						.on_toggle(move |_| msg(Action::ToggleMilestone(id, m))),
					state.motion.mark(&crate::motion::milestone_id(id, m)),
				))
				.width(Fill),
				button(text("×").size(size))
					.padding([0, 6])
					.on_press(msg(Action::RemoveMilestone(id, m)))
					.style(controls::ghost),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		);
	}
	if objective.milestones.is_empty() {
		list = list.push(label("Break it into steps you can tick off.", metrics));
	}
	list.push(add_row(
		"New milestone",
		&open.new_milestone,
		"Add",
		|name| msg(Action::NewMilestone(name)),
		msg(Action::AddMilestone),
		controls::secondary,
		metrics,
	))
	.into()
}

/// The habits and projects that carry out an objective, in one card. Each kind
/// has its own band, icon and rows: a habit shows its week, a project its open
/// tasks.
fn carried_out_by<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let band = |kind: ActionIcon, caption: &'static str, count: usize, top: bool| {
		container(
			row![
				icon(kind, size + 1.0, secondary_color),
				text(caption).size(size).font(BOLD).width(Fill),
				label(count.to_string(), metrics),
			]
			.spacing(7)
			.align_y(Alignment::Center),
		)
		.padding([4, 10])
		.width(Fill)
		.style(card_head(top, false))
	};
	let mut rows = column![band(
		ActionIcon::Repeat,
		"Habits",
		objective.habits.len(),
		true
	)]
	.width(Fill);
	for line in habit_lines(state, objective, metrics) {
		rows = rows.push(line).push(hairline());
	}
	rows = rows.push(add_habit(state, objective, metrics));
	rows = rows.push(hairline()).push(band(
		ActionIcon::Folder,
		"Projects",
		objective.projects.len(),
		false,
	));
	for line in project_lines(state, objective, metrics) {
		rows = rows.push(line).push(hairline());
	}
	rows = rows.push(add_project(state, objective, metrics));
	column![heading("Carried out by", None, metrics), card(rows)]
		.spacing(6)
		.into()
}

fn habit_lines<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let size = metrics.label();
	let id = objective.id;
	objective
		.habits
		.iter()
		.filter_map(|habit| state.habits.library.habit(habit))
		.map(|habit| {
			let mut caption = habit.name.clone();
			if habit.archived {
				caption.push_str(" · Archived");
			}
			let strength = habit_score(state, &habit.id)
				.map(percent)
				.unwrap_or_default();
			container(
				row![
					// As wide as a project's icon, so the names line up.
					container(habit_dot(habit.color)).center_x(Length::Fixed(size + 1.0)),
					text(caption)
						.size(size)
						.wrapping(text::Wrapping::WordOrGlyph)
						.width(Fill),
					week_buttons(state, habit),
					label(strength, metrics)
						.width(Length::Fixed(size * 2.6))
						.align_x(iced::alignment::Horizontal::Right),
					unlink_button(Action::RemoveHabit(id, habit.id.clone()), metrics),
				]
				.spacing(7)
				.align_y(Alignment::Center),
			)
			.padding(iced::Padding::from([5, 10]).right(4))
			.into()
		})
		.collect()
}

/// Any other habit can be added; it moves out of whatever objective it served
/// before.
fn add_habit<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let id = objective.id;
	let habits = &state.habits.library.habits;
	let options: Vec<Choice<String>> = habits
		.iter()
		.filter(|habit| !habit.archived && !objective.habits.contains(&habit.id))
		.map(|habit| Choice {
			id: habit.id.clone(),
			name: habit.name.clone(),
		})
		.collect();
	let none = if habits.is_empty() {
		"No habits yet. Create them in Habits."
	} else {
		"Every habit is already here."
	};
	add_picker(options, "Add a habit…", none, metrics, move |habit| {
		Action::AddHabit(id, habit)
	})
}

fn project_lines<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Vec<Element<'a, Message>> {
	let size = metrics.label();
	let id = objective.id;
	let projects = &state.config.projects;
	objective
		.projects
		.iter()
		.filter_map(|&project| projects.get(project))
		.map(|project| {
			let color = project.color().unwrap_or(NO_COLOR);
			let open_tasks = zenosyne_core::life::plural(
				project_tasks(state, project.id).len(),
				"open task",
				"open tasks",
			);
			row![
				button(
					row![
						icon(ActionIcon::Folder, size + 1.0, move |_| color),
						text(projects.project_path(project))
							.size(size)
							.wrapping(text::Wrapping::WordOrGlyph)
							.width(Fill),
						label(open_tasks, metrics),
					]
					.spacing(7)
					.align_y(Alignment::Center),
				)
				.on_press(open_msg(Selection::Project(project.id)))
				.padding(iced::Padding::from([5, 10]).right(7))
				.width(Fill)
				.style(controls::bare),
				unlink_button(Action::UnlinkProject(id, project.id), metrics),
			]
			.align_y(Alignment::Center)
			.padding(iced::Padding::ZERO.right(4))
			.into()
		})
		.collect()
}

fn add_project<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let id = objective.id;
	let options: Vec<Choice<u64>> = state
		.config
		.projects
		.sorted_paths()
		.into_iter()
		.filter(|(project, _)| !objective.projects.contains(&project.id))
		.map(|(project, name)| Choice {
			id: project.id,
			name,
		})
		.collect();
	let none = if state.config.projects.items.is_empty() {
		"No projects yet."
	} else {
		"Every project is already here."
	};
	add_picker(options, "Link a project…", none, metrics, move |project| {
		Action::LinkProject(id, project)
	})
}

/// The last row of a band, which adds to it, or says why there is nothing to
/// add.
fn add_picker<'a, T: Clone + PartialEq + 'a>(
	options: Vec<Choice<T>>,
	placeholder: &'static str,
	none: &'static str,
	metrics: &Metrics,
	action: impl Fn(T) -> Action + 'a,
) -> Element<'a, Message> {
	if options.is_empty() {
		return container(label(none, metrics)).padding([5, 10]).into();
	}
	controls::pick_list(options, None::<Choice<T>>, move |choice: Choice<T>| {
		msg(action(choice.id))
	})
	.placeholder(placeholder)
	.text_size(metrics.label() - 1.0)
	.padding([5, 10])
	.width(Fill)
	.style(controls::quiet_pick_list_style)
	.into()
}

/// The objectives a project carries out, linked and unlinked in place.
fn project_objectives<'a>(
	state: &'a State,
	project: u64,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;
	let mut list = column![panel_heading("Related objectives", None, metrics)]
		.spacing(6)
		.width(Fill);
	let mut linked = false;
	for (area, objective) in projects.objectives_of_project(project) {
		linked = true;
		let id = objective.id;
		list = list.push(
			row![
				objective_row(state, area, objective, metrics),
				button(text("×").size(size))
					.padding([0, 6])
					.on_press(msg(Action::UnlinkProject(id, project)))
					.style(controls::ghost),
			]
			.spacing(4)
			.align_y(Alignment::Center),
		);
	}

	// Finished and dropped objectives have no more work to link.
	let options: Vec<Choice<u64>> = projects
		.all_objectives()
		.filter(|(_, objective)| !matches!(objective.status, Status::Done | Status::Dropped))
		.filter(|(_, objective)| !objective.projects.contains(&project))
		.map(|(area, objective)| Choice {
			id: objective.id,
			name: format!("{} / {}", area.name, objective.name),
		})
		.collect();
	if !options.is_empty() {
		list = list.push(
			controls::pick_list(options, None::<Choice<u64>>, move |objective| {
				msg(Action::LinkProject(objective.id, project))
			})
			.placeholder("Link an objective…")
			.text_size(size - 1.0)
			.width(Fill),
		);
	} else if !linked {
		list = list.push(label(
			"No objectives to link. Add them from a goal.",
			metrics,
		));
	}
	list.into()
}

fn project_panel<'a>(
	state: &'a State,
	project: &'a crate::config::Project,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = project.id;
	let projects = &state.config.projects;

	let mut page = column![panel_title(
		open,
		"Project",
		project.color().unwrap_or(NO_COLOR),
		TitleEdit {
			name: &project.name,
			typed: &open.name,
			placeholder: "Project name",
			on_input: Some(Box::new(|name| msg(Action::Rename(name)))),
			area: projects.area(projects.resolve_area(project.area)),
		},
		Some(color_menu(open, metrics)),
		metrics,
	)]
	.spacing(metrics.spacing)
	.width(Fill);

	page = page.push(label("Summary", metrics));
	page = page.push(
		controls::text_editor(&open.project_summary)
			.placeholder("What is this project about?")
			.on_action(|action| msg(Action::ProjectSummaryEdited(action)))
			.size(size)
			.min_height(three_lines(size)),
	);

	page = page.push(gap());
	page = page.push(project_objectives(state, id, metrics));

	// Details.
	let options = area_choices(projects);
	let current = options
		.iter()
		.find(|choice| choice.id == projects.resolve_area(project.area))
		.cloned();
	let area_picker = controls::pick_list(options, current, move |to: Choice<u64>| {
		msg(Action::MoveProject(id, to.id))
	})
	.text_size(size - 1.0);
	let directory = controls::text_input("Directory, e.g. ~/Projects/site", &open.directory)
		.on_input(|directory| msg(Action::ProjectDirectory(directory)))
		.size(size)
		.width(Fill);
	page = page.push(gap());
	page = page.push(panel_heading("Details", None, metrics));
	page = page.push(
		column![
			label("Life area", metrics),
			area_picker,
			label("Goal", metrics),
			goal_picker(
				projects,
				projects.project_goal(project),
				move |goal| msg(Action::ProjectGoal(id, goal)),
				metrics
			),
			label("Directory", metrics),
			directory,
		]
		.spacing(4),
	);

	// Its open tasks.
	let tasks = project_tasks(state, id);
	page = page.push(gap());
	page = page.push(panel_heading("Open tasks", None, metrics));
	if tasks.is_empty() {
		page = page.push(label("No open tasks filed under it.", metrics));
	}
	let mut list = column![].spacing(2);
	for task in tasks.iter().take(15) {
		list = list.push(
			row![
				text("○").size(size - 1.0).style(text::secondary),
				text(task.title.as_str())
					.size(size)
					.wrapping(text::Wrapping::WordOrGlyph)
					.width(Fill),
			]
			.spacing(8),
		);
	}
	if tasks.len() > 15 {
		list = list.push(label(format!("and {} more", tasks.len() - 15), metrics));
	}
	page = page.push(list);
	page = page.push(gap());
	page = page.push(remove_control(
		open,
		"project",
		"Tasks filed under it lose their project.",
		metrics,
	));
	page.into()
}

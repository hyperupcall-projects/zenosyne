//! What every page and panel of Life is made of: labels, bars, chips, marks, cards
//! and pickers.

use super::*;
use iced::widget::column;

// ---------------------------------------------------------------------------
// Small pieces shared by the pages and the panel.

pub(super) fn label<'a>(
	caption: impl text::IntoFragment<'a>,
	metrics: &Metrics,
) -> text::Text<'a, Theme> {
	text(caption)
		.size(metrics.label() - 1.0)
		.style(text::secondary)
		.wrapping(text::Wrapping::WordOrGlyph)
}

pub(super) fn heading<'a>(
	caption: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	controls::section_heading(caption, count, metrics.label() + 2.0).into()
}

/// How big the name of what is open in the panel is.
pub(super) fn title_size(metrics: &Metrics) -> f32 {
	metrics.label() + 13.0
}

/// A section's heading in the panel, which more can be put beside.
pub(super) fn panel_heading<'a>(
	caption: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> iced::widget::Row<'a, Message> {
	controls::section_heading(caption, count, metrics.label() + 7.0)
}

/// The Add button beside a list's heading, which shows the box to type the
/// new item into, and puts it away again as Cancel.
pub(super) fn add_toggle<'a>(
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
pub(super) fn add_box<'a>(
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

pub(super) fn gap<'a>() -> Element<'a, Message> {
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
pub(super) fn progress_line<'a>(
	value: Option<f64>,
	color: Color,
	metrics: &Metrics,
) -> Element<'a, Message> {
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
pub(super) fn chip<'a>(caption: impl Into<String>, tone: Tone, size: f32) -> Element<'a, Message> {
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
					radius: crate::ui::controls::RADIUS_ROW.into(),
					..Border::default()
				},
				..container::Style::default()
			}
		})
		.into()
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Tone {
	Good,
	Warn,
	Bad,
	Accent,
	Quiet,
}

pub(super) fn pace_tone(pace: Pace) -> Tone {
	match pace {
		Pace::Done | Pace::Reached | Pace::OnTrack => Tone::Good,
		Pace::Behind => Tone::Warn,
		Pace::Overdue => Tone::Bad,
		Pace::Open => Tone::Accent,
		Pace::Paused | Pace::Dropped => Tone::Quiet,
	}
}

/// What a tone is drawn in on the page itself, rather than as a tag.
pub(super) fn tone_color(theme: &Theme, tone: Tone) -> Color {
	let p = theme.extended_palette();
	match tone {
		Tone::Good => p.success.strong.color,
		Tone::Warn => p.warning.strong.color,
		Tone::Bad => p.danger.strong.color,
		Tone::Accent => p.primary.base.color,
		Tone::Quiet => p.background.strongest.color,
	}
}

pub(super) fn secondary_color(theme: &Theme) -> Color {
	theme.extended_palette().secondary.base.color
}

/// Progress in the color of its pace, with a mark at the share of the time
/// frame `gone` by: a bar short of its mark is behind.
pub(super) fn pace_bar<'a>(
	value: Option<f64>,
	gone: Option<f64>,
	pace: Pace,
) -> Element<'a, Message> {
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
pub(super) fn objective_mark<'a>(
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
pub(super) fn hairline<'a>() -> Element<'a, Message> {
	container(Space::new().width(Fill).height(1.0))
		.style(|theme: &Theme| container::Style {
			background: Some(theme.extended_palette().background.weak.color.into()),
			..container::Style::default()
		})
		.into()
}

/// The tinted heading of rows in a card, more so while it is open in the panel
/// beside. One at the `top` is rounded into the card's corners.
pub(super) fn card_head(top: bool, picked: bool) -> impl Fn(&Theme) -> container::Style {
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
pub(super) fn card<'a>(rows: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
	container(rows)
		.padding(1)
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

pub(super) fn pace_chip<'a>(pace: Pace, size: f32) -> Element<'a, Message> {
	chip(pace.label(), pace_tone(pace), size)
}

pub(super) fn empty_state<'a>(
	title: &'a str,
	hint: &'a str,
	metrics: &Metrics,
) -> Element<'a, Message> {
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

pub(super) fn habit_dot<'a>(index: u8) -> Element<'a, Message> {
	dot(index, true, 10.0)
}

pub(super) fn dot<'a>(index: u8, filled: bool, size: f32) -> Element<'a, Message> {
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
pub(super) fn week_dots<'a>(
	state: &'a State,
	habit: &'a crate::habits::Habit,
) -> Element<'a, Message> {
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
pub(super) fn week_buttons<'a>(
	state: &'a State,
	habit: &'a crate::habits::Habit,
) -> Element<'a, Message> {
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
pub(super) fn remove_control<'a>(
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
pub(super) fn confirm_remove<'a>(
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
pub(super) fn more_menu<'a>(
	state: &State,
	open: &'a Open,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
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
	let trigger = crate::ui::pane_actions::menu_button(
		"More actions",
		metrics.icon_button(),
		open.more_menu,
		msg(Action::MoreMenu),
	);
	let menu = container(items)
		.padding(4)
		.width(Fill)
		.style(controls::surface);
	Some(crate::ui::anchored_menu::anchored_dropdown(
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
pub(super) fn add_row<'a>(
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
pub(super) struct Choice<T> {
	pub(super) id: T,
	pub(super) name: String,
}

impl<T> std::fmt::Display for Choice<T> {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

/// A dropdown of a fixed set of choices, showing the chosen one.
pub(super) fn dropdown<'a, T: Copy + PartialEq + 'a>(
	options: &[T],
	current: T,
	caption: impl Fn(T) -> &'static str,
	on_select: impl Fn(T) -> Message + 'a,
	size: f32,
) -> controls::PickList<'a, Choice<T>, Vec<Choice<T>>, Choice<T>, Message> {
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

pub(super) fn area_choices(projects: &ProjectsSettings) -> Vec<Choice<u64>> {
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

/// The fill of what is open in the panel beside, under a card's own text.
pub(super) fn picked_fill(theme: &Theme) -> Color {
	let p = theme.extended_palette();
	// The dark tint is strong enough to swallow the quieter text on it.
	let share = if p.is_dark { 0.4 } else { 1.0 };
	iced::theme::palette::mix(
		controls::card_color(theme).color,
		p.primary.weak.color,
		share,
	)
}

/// Lines in a card, with a thin line between them.
pub(super) fn lines_card<'a>(
	lines: impl Iterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
	let rows = lines
		.enumerate()
		.fold(column![].width(Fill), |rows, (index, line)| {
			rows.push((index > 0).then(hairline)).push(line)
		});
	card(rows)
}

/// The least height of a box for a few lines of text, which grows with what
/// is written.
pub(super) fn three_lines(size: f32) -> f32 {
	3.0 * size * 1.3 + 10.0
}

/// A setting on an objective's page: what it is, then its value.
pub(super) fn property<'a>(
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

/// The × that takes something off a list.
pub(super) fn unlink_button<'a>(action: Action, metrics: &Metrics) -> Element<'a, Message> {
	button(text("×").size(metrics.label()))
		.padding([0, 6])
		.on_press(msg(action))
		.style(controls::ghost)
		.into()
}

/// The last row of a band, which adds to it, or says why there is nothing to
/// add.
pub(super) fn add_picker<'a, T: Clone + PartialEq + 'a>(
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
	.quiet()
	.into()
}

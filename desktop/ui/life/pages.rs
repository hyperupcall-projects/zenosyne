//! The three pages: Areas, Timeline and Review.

use super::*;
use iced::widget::column;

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
		.style(controls::card_button)
		.into()
}

/// A compact row for an objective inside a goal or area.
pub(super) fn objective_row<'a>(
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

/// The way back to the list of areas, over an area's page.
pub(super) fn area_bar<'a>(
	state: &'a State,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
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

pub(super) fn areas_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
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
							radius: crate::ui::controls::RADIUS_MARK.into(),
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
			let mut style = controls::card_button(theme, status);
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
	mouse_area(card.springs(drag.is_none() || pressing))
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

pub(super) fn timeline_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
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

pub(super) fn review_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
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
					container(crate::ui::notes::rendered(&review.reflection, size))
						.padding(10.0)
						.width(Fill)
						.style(crate::ui::notes::note_surface(Pastel::default())),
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
				list = list.push(crate::ui::motion::squash(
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

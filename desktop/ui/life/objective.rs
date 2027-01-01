//! An objective's panel: its dates, its progress, the rule it is held against, and
//! the habits and projects that carry it out.

use super::*;
use iced::widget::column;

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
	.quiet();

	row![start, label("to", metrics), due]
		.spacing(4)
		.align_y(Alignment::Center)
		.wrap()
		.into()
}

pub(super) fn objective_panel<'a>(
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
	.quiet();
	let status_picker = dropdown(
		&Status::ALL,
		objective.status,
		Status::label,
		move |status| msg(Action::ObjectiveStatus(id, status)),
		size + 1.0,
	)
	.padding([4, 6])
	.quiet();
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
	.quiet();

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
pub(super) fn rule_lines<'a>(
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
pub(super) fn written_down_in<'a>(state: &'a State, objective: &Objective) -> Option<&'a Unit> {
	let rule = state.metrics.rule(objective.measured_by()?)?;
	(state.metrics.metric(rule.measurement())?.manual).then(|| rule.unit())
}

pub(super) fn value_today(unit: &Unit) -> String {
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
pub(super) fn check_ins<'a>(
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
				container(crate::ui::motion::squash(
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

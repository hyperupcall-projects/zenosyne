//! The Life page: the desktop's Areas, Timeline and Review, to read. Editing
//! takes place on the desktop.

use std::collections::{BTreeMap, HashMap};

use chrono::{Days, NaiveDate};
use dioxus::prelude::*;
use zenosyne_core::config::{Config, LifeArea, Measure, OTHER_AREA, Objective, Pace, Status};
use zenosyne_core::life::{Page, due_label};
use zenosyne_core::metrics::{Evidence, Measured};
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::{css_color, habits, page_tabs};

/// What the objectives are measured by.
#[derive(Debug, Default, PartialEq)]
struct Known {
	/// How strong each habit is that measures one.
	habits: HashMap<String, f64>,
	numbers: BTreeMap<u64, Measured>,
}

impl Evidence for Known {
	fn habit(&self, habit: &str) -> Option<f64> {
		self.habits.get(habit).copied()
	}

	fn measured(&self, objective: u64) -> Option<&Measured> {
		self.numbers.get(&objective)
	}
}

#[component]
pub(crate) fn LifePage(config: Signal<Config>, page: Signal<Page>) -> Element {
	let today = zenosyne_core::clock::now().date_naive();
	let shown = page();
	let content = match shown {
		Page::Areas => rsx! { Areas { config } },
		Page::Timeline => rsx! { Timeline { config, today } },
		Page::Review => rsx! { Review { config, today } },
	};
	let config = config.read();
	let week = config.calendar.first_day_of_week.week_start(today);
	let tabs = Page::ALL.map(|page| page_tabs::Tab {
		page,
		label: page.label(),
		icon: match page {
			Page::Areas => TabIcon::Areas,
			Page::Timeline => TabIcon::Timeline,
			Page::Review => TabIcon::Review,
		},
		dot: config.projects.needs_attention(page, today, week),
	});
	let title = crate::page_title::view(zenosyne_core::quick_menu::Page::Life, "Life");
	let mut page = page;
	rsx! {
		main { class: "life-page",
			header { class: "page-tabs",
				{page_tabs::view(title, "Life pages", tabs, shown, move |tab| page.set(tab), rsx! {})}
			}
			// Keyed, so each page starts at its top.
			for tab in [shown] {
				div { key: "{tab.label()}", class: "life-areas", role: "tabpanel", aria_label: tab.label(),
					{content.clone()}
				}
			}
		}
	}
}

/// The Life areas in desktop order.
#[component]
fn Areas(config: Signal<Config>) -> Element {
	let habits::EventNames(habit_names) = use_context();
	let mut expanded = use_signal(std::collections::BTreeSet::new);
	let config_read = config.read();
	let projects = &config_read.projects;
	let show_other = projects.has_unassigned(&habit_names.read().habits);
	rsx! {
		for area in projects.life_areas().filter(|area| show_other || area.id != OTHER_AREA) {
			section { class: "life-area", key: "{area.id}",
				h2 { "{area.name}" }
				if !area.summary.is_empty() {
					p { "{area.summary}" }
				}
				if !area.goals.is_empty() {
					button {
						class: "btn",
						aria_expanded: expanded.read().contains(&area.id).to_string(),
						onclick: {
							let id = area.id;
							move |_| {
								let mut expanded = expanded.write();
								if !expanded.remove(&id) {
									expanded.insert(id);
								}
							}
						},
						if expanded.read().contains(&area.id) { "Show less" } else { "Show all" }
					}
					ul {
						for goal in &area.goals {
							li { key: "{goal.id}",
								"{goal.name}"
								if expanded.read().contains(&area.id) {
									AreaItems { config, area: area.id, goal: Some(goal.id) }
								}
							}
						}
					}
				} else {
					AreaItems { config, area: area.id, goal: None }
				}
			}
		}
	}
}

#[component]
fn AreaItems(config: Signal<Config>, area: u64, goal: Option<u64>) -> Element {
	let habits::EventNames(habit_names) = use_context();
	let config = config.read();
	let projects = &config.projects;
	let habits = habit_names.read();
	rsx! {
		h3 { "Projects" }
		ul {
			for project in projects.sorted().into_iter().filter(|project| match goal {
				Some(goal) => projects.project_goal(project) == Some(goal),
				None => projects.project_goal(project).is_none() && projects.resolve_area(project.area) == area,
			}) {
				li { key: "{project.id}", "{project.name}" }
			}
		}
		h3 { "Habits" }
		ul {
			for habit in habits.habits.iter().filter(|habit| match goal {
				Some(goal) => projects.habit_goal(habit) == Some(goal),
				None => projects.habit_goal(habit).is_none() && projects.habit_area(habit) == area,
			}) {
				li { key: "{habit.id}",
					"{habit.name}"
					if habit.archived { " · Archived" }
				}
			}
		}
	}
}

/// Objectives by when they are due.
#[component]
fn Timeline(config: Signal<Config>, today: NaiveDate) -> Element {
	let known = use_known(config, today);
	let config = config.read();
	let known = known.read();
	let week = config.calendar.first_day_of_week.week_start(today);
	let groups = config.projects.timeline(today, week);
	rsx! {
		if groups.is_empty() {
			p { class: "empty-note",
				"Nothing scheduled. Give objectives a due date on the desktop to see them laid out here."
			}
		}
		for (group, items) in groups {
			section { key: "{group.label()}", class: "life-group",
				h2 { "{group.label()}" span { class: "life-count", "{items.len()}" } }
				for (area, objective) in items {
					{objective_card(area, objective, today, &known)}
				}
			}
		}
	}
}

/// This week's review and the ones before it.
#[component]
fn Review(config: Signal<Config>, today: NaiveDate) -> Element {
	let known = use_known(config, today);
	let config = config.read();
	let known = known.read();
	let projects = &config.projects;
	let week = config.calendar.first_day_of_week.week_start(today);
	let review = projects.review(week);
	let done = review.is_some_and(|review| review.done);
	let reflection = review
		.map(|review| review.reflection.trim())
		.unwrap_or_default();
	let open: Vec<_> = projects
		.all_objectives()
		.filter(|(_, objective)| objective.status.is_open())
		.collect();
	let focus: Vec<_> = open.iter().filter(|(_, o)| o.focus).collect();
	let earlier: Vec<_> = projects.earlier_reviews(week).collect();
	rsx! {
		section { class: "life-area",
			h2 { {format!("Week of {} – {}", week.format("%b %-d"), (week + Days::new(6)).format("%b %-d"))} }
			p { class: "hint",
				if done { "Review done ✓" } else { "Not reviewed yet. Finish the review on the desktop." }
			}
		}
		section { class: "life-group",
			h2 { "Focus" }
			if focus.is_empty() {
				p { class: "empty-note", "No objectives in focus." }
			} else {
				ul { class: "life-focus",
					for (area, objective) in focus {
						li { key: "{objective.id}", "{objective.name}" span { class: "hint", " · {area.name}" } }
					}
				}
			}
		}
		section { class: "life-group",
			h2 { "Objectives" span { class: "life-count", "{open.len()}" } }
			if open.is_empty() {
				p { class: "empty-note", "No active objectives." }
			}
			for (area, objective) in open.iter().copied() {
				{objective_card(area, objective, today, &known)}
			}
		}
		section { class: "life-group",
			h2 { "Reflection" }
			if reflection.is_empty() {
				p { class: "empty-note", "Nothing written this week." }
			} else {
				div { class: "life-area", crate::notes::NoteView { source: reflection.to_owned() } }
			}
		}
		if !earlier.is_empty() {
			section { class: "life-group",
				h2 { "Earlier reviews" span { class: "life-count", "{earlier.len()}" } }
				for review in earlier {
					div { key: "{review.date}", class: "life-area",
						p { class: "hint", {format!("Week of {}", review.date.format("%b %-d, %Y"))} }
						crate::notes::NoteView { source: review.reflection.clone() }
					}
				}
			}
		}
	}
}

/// Works out only the habits that measure an objective, since each takes going
/// through its whole history.
fn use_known(config: Signal<Config>, today: NaiveDate) -> Memo<Known> {
	let habits::EventNames(library) = use_context();
	let crate::metrics::Numbers(numbers) = use_context();
	use_memo(use_reactive((&today,), move |(today,)| {
		let config = config.read();
		let library = library.read();
		let habits = config
			.projects
			.all_objectives()
			.filter(|(_, objective)| objective.measure == Measure::Habits)
			.flat_map(|(_, objective)| &objective.habits)
			.filter_map(|id| {
				let habit = library.habit(id)?;
				Some((id.clone(), habit.compute(today).score(today)))
			})
			.collect();
		Known {
			habits,
			numbers: numbers.read().objectives.clone(),
		}
	}))
}

fn pace_tone(pace: Pace) -> &'static str {
	match pace {
		Pace::Done | Pace::Reached | Pace::OnTrack => "good",
		Pace::Behind => "warn",
		Pace::Overdue => "bad",
		Pace::Open => "accent",
		Pace::Paused | Pace::Dropped => "quiet",
	}
}

/// An objective: what it serves, how far along it is, and when it is due.
fn objective_card(
	area: &LifeArea,
	objective: &Objective,
	today: NaiveDate,
	known: &Known,
) -> Element {
	let pace = objective.pace(today, known);
	let color = area
		.color()
		.map(css_color)
		.unwrap_or_else(|| "rgb(158,158,163)".to_owned());
	let context = match area.goal(objective.goal) {
		Some(goal) => format!("{} · {}", goal.name, area.name),
		None => area.name.clone(),
	};
	let bar = (objective.measure != Measure::None || objective.status == Status::Done)
		.then(|| objective.progress(known).unwrap_or_default() * 100.0);
	let detail = objective.measure_detail(known);
	let measured = known
		.measured(objective.id)
		.filter(|_| objective.measure == Measure::Metric);
	let facts = measured
		.map(|measured| measured.results.facts(&measured.target, today))
		.unwrap_or_default();
	// A single one is the objective itself.
	let milestones = measured
		.filter(|measured| measured.steps.len() > 1)
		.map(|measured| measured.milestones(today))
		.unwrap_or_default();
	rsx! {
		article { key: "{objective.id}", class: "life-objective",
			div { class: "life-objective-head",
				span { class: "day-dot", style: "background: {color};" }
				h3 { "{objective.name}" }
				span { class: "life-pace", "data-tone": pace_tone(pace), "{pace.label()}" }
			}
			p { class: "hint", "{context}" }
			if let Some(percent) = bar {
				div { class: "life-progress",
					div { style: "width: {percent:.0}%; background: {color};" }
				}
			}
			if detail.is_some() || objective.due.is_some() {
				div { class: "life-objective-foot hint",
					span { {detail.unwrap_or_default()} }
					if let Some(due) = objective.due {
						span { {due_label(due, today)} }
					}
				}
			}
			if !milestones.is_empty() {
				h4 { class: "life-milestones", "Milestones" }
				dl { class: "life-facts hint",
					for (index, (name, stands)) in milestones.into_iter().enumerate() {
						dt { key: "{index}", "{name}" }
						dd { "{stands}" }
					}
				}
			}
			if !facts.is_empty() {
				dl { class: "life-facts hint",
					for (name, value) in facts {
						dt { key: "{name}", "{name}" }
						dd { "{value}" }
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::config::PERSONAL_AREA;
	use zenosyne_core::habits::{Habit, Library};
	use zenosyne_core::metrics::{
		self, Comparison, Current, MeasurementRule, MetricKey, Milestone, Rule, Store, Target,
		Unit, objectives,
	};

	fn config(today: NaiveDate) -> Config {
		let mut config = Config::default();
		let projects = &mut config.projects;
		let goal = projects.add_goal(PERSONAL_AREA, "Get fit".into()).unwrap();
		let week = config.calendar.first_day_of_week.week_start(today);
		let mut add = |name: &str, due| {
			let id = projects
				.add_objective(PERSONAL_AREA, goal, name.into())
				.unwrap();
			projects.objective_mut(id).unwrap().due = due;
			id
		};
		let run = add("Run a 10k", Some(today - Days::new(3)));
		let stretch = add("Stretch most days", Some(today + Days::new(400)));
		add("Learn to swim", None);
		let run = projects.objective_mut(run).unwrap();
		run.measure = Measure::Number;
		run.baseline = Some(0.0);
		run.target = Some(10.0);
		run.unit = "km".into();
		run.check_in(today, 6.0, String::new());
		let stretch = projects.objective_mut(stretch).unwrap();
		stretch.measure = Measure::Habits;
		stretch.habits = vec!["stretch".into()];
		stretch.focus = true;
		projects.review_mut(week - Days::new(7)).reflection = "Slept **well**".into();
		config
	}

	#[derive(Clone, PartialEq, Props)]
	struct PreviewProps {
		config: Config,
		page: Page,
		numbers: Current,
	}

	#[allow(non_snake_case)]
	fn Preview(props: PreviewProps) -> Element {
		let config = use_signal(|| props.config.clone());
		let page = use_signal(|| props.page);
		let names = use_signal(|| {
			let mut library = Library::default();
			library
				.habits
				.push(Habit::new("stretch", "Stretch each morning"));
			library
		});
		use_context_provider(|| habits::EventNames(names));
		let numbers = use_signal(|| props.numbers.clone());
		use_context_provider(|| crate::metrics::Numbers(numbers));
		rsx! { LifePage { config, page } }
	}

	fn render(config: Config, page: Page) -> String {
		render_with(config, page, Current::default())
	}

	fn render_with(config: Config, page: Page, numbers: Current) -> String {
		let props = PreviewProps {
			config,
			page,
			numbers,
		};
		let mut dom = VirtualDom::new_with_props(Preview, props);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	fn today() -> NaiveDate {
		zenosyne_core::clock::now().date_naive()
	}

	#[test]
	fn the_timeline_groups_objectives_by_when_they_are_due() {
		let html = render(config(today()), Page::Timeline);
		let at = |text: &str| {
			html.find(text)
				.unwrap_or_else(|| panic!("{text} is missing from {html}"))
		};
		assert!(at("<h2>Overdue") < at("Run a 10k"));
		assert!(at("Run a 10k") < at("<h2>Later"));
		assert!(at("<h2>Later") < at("Stretch most days"));
		assert!(at("Stretch most days") < at("<h2>No due date"));
		assert!(at("<h2>No due date") < at("Learn to swim"));
		at("3 days overdue");
		at("6 km of 10 km");
		at("width: 60%");
		at("1 habit · 0% strength");
		at("Get fit · Personal");
		assert!(!html.contains("This month"));
	}

	#[test]
	fn an_objective_measured_by_a_number_says_how_it_has_gone() {
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("zenosyne.sqlite3");
		let store = Store::at(&path);
		for (ago, kilograms) in [(30, 100.0), (2, 90.0)] {
			store
				.put_weight(today() - Days::new(ago), kilograms)
				.unwrap();
		}
		let mut config = config(today());
		let id = config.projects.all_objectives().next().unwrap().1.id;
		let weight = metrics::Reader::recent(&path, today())
			.unwrap()
			.metric(&MetricKey::weight())
			.unwrap()
			.unwrap();
		let mut target = Target::for_metric(&weight);
		target.unit = Unit::Pound;
		target.rule = Rule {
			is: Comparison::Below,
			value: 200.0,
			..Rule::default()
		};
		let objective = config.projects.objective_mut(id).unwrap();
		objective.start = Some(today() - Days::new(30));
		let mut rule = MeasurementRule::new(target, Some(220.0), today());
		rule.add(Milestone::new(190.0, 0.0, today()));
		store.put_rule(&rule).unwrap();
		objective.measure_by(&rule, today());
		let current = Current {
			objectives: objectives::measure(&path, &config.projects, today()).unwrap(),
			..Current::default()
		};
		let html = render_with(config, Page::Review, current);
		for text in [
			"198.4 lb · under 190 lb · 1 of 2 milestones",
			">Milestones<",
			">under 200 lb<",
			">Reached ",
			">Under way<",
			&zenosyne_core::metrics::Period::day(today() - Days::new(2)).label(today()),
		] {
			assert!(html.contains(text), "{text} is missing from {html}");
		}
	}

	#[test]
	fn an_overdue_objective_marks_the_timeline_tab() {
		let dotted = |html: &str| {
			let timeline = html
				.split("role=\"tab\"")
				.find(|tab| tab.contains(">Timeline<"))
				.unwrap()
				.to_owned();
			timeline.contains("page-tab-dot")
		};
		let mut config = config(today());
		assert!(dotted(&render(config.clone(), Page::Areas)));
		let area = config.projects.area_mut(PERSONAL_AREA).unwrap();
		area.objectives[0].status = Status::Done;
		assert!(!dotted(&render(config, Page::Areas)));
	}

	#[test]
	fn the_review_shows_this_week_and_the_ones_before() {
		let mut config = config(today());
		let html = render(config.clone(), Page::Review);
		for text in [
			"Not reviewed yet",
			"Nothing written this week.",
			"Earlier reviews",
			"Slept ",
			"<h2>Focus</h2>",
		] {
			assert!(html.contains(text), "{text} is missing from {html}");
		}
		let week = config.calendar.first_day_of_week.week_start(today());
		let review = config.projects.review_mut(week);
		review.done = true;
		review.reflection = "Ran twice".into();
		let html = render(config, Page::Review);
		assert!(html.contains("Review done ✓"), "{html}");
		assert!(html.contains("Ran twice"), "{html}");
		assert!(!html.contains("Nothing written this week."), "{html}");
	}
}

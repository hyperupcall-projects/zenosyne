use super::*;
use crate::day_picker::DayPicker;
use crate::fitness::moving;
use crate::food::widgets::{Icon, icon};
use crate::page_title;
use model::tracker::{self, Tab};
use zenosyne_core::quick_menu;

pub(super) fn row_id(habit: &str) -> String {
	use base64::Engine;
	format!(
		"habit-row-{}",
		base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(habit)
	)
}

pub(super) fn tabs(
	ctx: Ctx,
	library: &Library,
	computed: &HashMap<String, Computed>,
	projects: &ProjectsSettings,
	settings: &CalendarSettings,
	schedule: &DaySchedule,
	on_pick_day: EventHandler<NaiveDate>,
) -> Element {
	let mut ui = ctx.ui;
	let tab = ui.read().tab;
	let error = ctx
		.saved
		.read()
		.error
		.clone()
		.or_else(|| ui.read().error.clone());
	let day = schedule.date;
	let scroll_key = if tab == Tab::Home {
		day.to_string()
	} else {
		tab.label().to_owned()
	};
	let picker_today = crate::day::today(settings);
	let timeline = (tab == Tab::Home)
		.then(|| home(ctx, library, computed, schedule, settings.day_start_hour()));
	rsx! {
		main { class: "food-page habits-tracker", aria_label: "Habits",
			if tab == Tab::Home {
				div { class: "habits-day-header",
					{page_title::view(quick_menu::Page::Habits, quick_menu::Page::Habits.day_title(day, picker_today))}
					DayPicker { day, today: picker_today, first_weekday: settings.first_day_of_week, on_pick: on_pick_day }
				}
			}
			div { class: "food-body", key: "{scroll_key}",
				if tab != Tab::Home {
					{page_title::view(quick_menu::Page::Habits, quick_menu::Page::Habits.tab_title(tab.label()))}
				}
				if let Some(error) = error {
					p { class: "habit-error", role: "alert", "{error}" }
				}
				{export_notice(ui)}
				match tab {
					Tab::Home => rsx! { {timeline} },
					Tab::Statistics => statistics(ctx, library, computed, projects, day),
					Tab::Settings => preferences(ctx, library),
				}
			}
			nav { class: "food-nav", aria_label: "Habits",
				{tab_button(ui, tab, Tab::Home)}
				button { class: "food-nav-add", r#type: "button", aria_label: "Add habit", title: "Add habit",
					onclick: move |_| {
						let mut ui = ui.write();
						ui.confirm_delete = None;
						ui.page = Page::Form(Box::default());
					},
					{icon(Icon::Plus, 26)}
				}
				{tab_button(ui, tab, Tab::Statistics)}
				{tab_button(ui, tab, Tab::Settings)}
			}
		}
	}
}

fn tab_button(mut ui: Signal<Ui>, current: Tab, tab: Tab) -> Element {
	rsx! {
		button {
			class: "food-nav-item",
			r#type: "button",
			aria_current: (current == tab).then_some("page"),
			onclick: move |_| ui.write().tab = tab,
			{moving(tab.icon(), 24)}
			span { "{tab.label()}" }
		}
	}
}

fn home(
	ctx: Ctx,
	library: &Library,
	computed: &HashMap<String, Computed>,
	schedule: &DaySchedule,
	day_start_hour: u32,
) -> Element {
	let series = ctx.series.read();
	let rows = tracker::planned(
		library,
		schedule.date,
		day_start_hour,
		&schedule.events,
		schedule.covered,
		series
			.iter()
			.map(|series| (series.id.as_str(), series.habit_id.as_deref())),
		&|id| computed.get(id),
	);
	let empty = rows.is_empty();
	let timeline = rows.iter().enumerate().map(|(index, row)| {
		let habit = row.habit;
		let status = tracker::status(computed.get(&habit.id), row.record_day);
		let time = row.time.map(|time| time_format::clock(time, ctx.time_format));
		let previous = index.checked_sub(1).map(|index| &rows[index]);
		let heading = previous.is_none_or(|previous| previous.part != row.part);
		let gap = previous.map_or(0, |previous| row.gap_after(previous));
		let mut ui = ctx.ui;
		let id = habit.id.clone();
		rsx! {
			div { key: "{habit.id}", class: "habits-timeline-slot", style: "margin-top: {gap}px",
				if heading {
					h3 { class: "habits-period", "{row.part.label()}" }
				}
				div { class: "habits-timeline-line",
					if let Some(time) = time {
						span { class: "habits-time", "{time}" }
					} else {
						span { class: "habits-time", aria_hidden: "true", "•" }
					}
					div { id: row_id(&habit.id), class: "habit-row habits-timeline-card", style: "{habit_color(habit.color)}",
						button { class: "habit-identity", onclick: move |_| ui.write().open(id.clone()),
							span { class: "habit-name", "{habit.name}" }
						}
						{day_button(ctx, habit, row.record_day, status)}
					}
				}
			}
		}
	});
	rsx! {
		if empty {
			p { class: "habit-empty",
				if library.habits.is_empty() { "No habits yet. Press + to add one." }
				else { "No habits to show for this day." }
			}
		} else {
			div { class: "habits-timeline", {timeline} }
		}
	}
}

fn statistics(
	ctx: Ctx,
	library: &Library,
	computed: &HashMap<String, Computed>,
	projects: &ProjectsSettings,
	day: NaiveDate,
) -> Element {
	let mut ui = ctx.ui;
	let area = ui.read().area.filter(|id| projects.area(*id).is_some());
	let visible = tracker::statistics(library, &|id| computed.get(id), ctx.today);
	let groups: Vec<_> = tracker::groups(projects, &visible, area).collect();
	let exported: Vec<_> = groups
		.iter()
		.flat_map(|(_, habits)| habits.iter().map(|habit| (*habit).clone()))
		.collect();
	let empty = exported.is_empty();
	let exporting = ui.read().exporting;
	let choices = projects.life_areas().filter(|candidate| {
		area == Some(candidate.id)
			|| visible
				.iter()
				.any(|habit| projects.habit_area(habit) == candidate.id)
	});
	let through = day.min(ctx.today);
	let through_label = through.format("%b %-d").to_string();
	rsx! {
		div { class: "habits-stats-tools",
			label { class: "habit-field",
				span { class: "habit-field-label", "Life area" }
				select { class: "client-input", aria_label: "Life area",
					value: area.map(|id| id.to_string()).unwrap_or_default(),
					onchange: move |event| ui.write().area = event.value().parse().ok(),
					option { value: "", selected: area.is_none(), "All life areas" }
					for candidate in choices {
						option { key: "{candidate.id}", value: "{candidate.id}", selected: area == Some(candidate.id), "{candidate.name}" }
					}
				}
			}
			button { class: "btn", disabled: empty || exporting,
				onclick: move |_| export(ui, exported.clone(), Some("Zenosyne Habits Selection"), ctx.today),
				if exporting { "Exporting…" } else { "Export as CSV" }
			}
		}
		if empty {
			p { class: "habit-empty", "No habits match this filter." }
		}
		if !empty {
			p { class: "habit-hint", "Seven days through {through_label}" }
		}
		for (area, habits) in groups {
			section { key: "{area.id}", class: "habits-area",
				h3 { "{area.name}" }
				for habit in habits {
					{statistics_row(ctx, habit, computed.get(&habit.id), through)}
				}
			}
		}
	}
}

fn statistics_row(ctx: Ctx, habit: &Habit, computed: Option<&Computed>, end: NaiveDate) -> Element {
	let mut ui = ctx.ui;
	let id = habit.id.clone();
	let score = computed.map_or(0.0, |computed| computed.score(end));
	let percent = format!("{:.0}%", score * 100.0);
	let marks = (0..7)
		.rev()
		.filter_map(|offset| end.checked_sub_signed(Duration::days(offset)))
		.map(|day| day_button(ctx, habit, day, tracker::status(computed, day)));
	rsx! {
		div { key: "{habit.id}", id: row_id(&habit.id), class: "habit-row habits-stat-row", style: "{habit_color(habit.color)}",
			button { class: "habit-identity", onclick: move |_| ui.write().open(id.clone()),
				charts::Ring { score, size: 20.0 }
				span { class: "habit-name", "{habit.name}" }
				small { class: "habit-hint", title: "Habit score", "{percent}" }
				if habit.archived { small { class: "habit-hint", "Archived" } }
			}
			div { class: "habits-stat-days", {marks} }
		}
	}
}

fn preferences(ctx: Ctx, library: &Library) -> Element {
	let habits = library.habits.clone();
	let sort = library.sort;
	let exporting = ctx.ui.read().exporting;
	rsx! {
		div { class: "food-card habit-field",
			h3 { "Display" }
			{check_item("Hide archived habits", library.hide_archived, move |hide| commit(ctx.saved, |library| library.hide_archived = hide))}
			{check_item("Hide completed in Today", library.hide_completed, move |hide| commit(ctx.saved, |library| library.hide_completed = hide))}
			div { class: "habits-stats-tools",
				label { class: "habit-field",
					span { class: "habit-field-label", "Order within groups" }
					select { class: "client-input", aria_label: "Order within groups",
						onchange: move |event| {
							let selected = event.value();
							if let Some(key) = model::SortKey::ALL.into_iter().find(|key| key.to_string() == selected) {
								commit(ctx.saved, |library| library.choose_sort(key));
							}
						},
						for key in model::SortKey::ALL {
							option { value: "{key}", selected: key == sort, "{key}" }
						}
					}
				}
				if sort != model::SortKey::Manual {
					button { class: "btn", aria_pressed: library.reversed.to_string(),
						onclick: move |_| commit(ctx.saved, |library| library.choose_sort(sort)),
						"Reverse order"
					}
				}
			}
		}
		DistractionHabits { saved: ctx.saved }
		div { class: "food-card habit-field",
			h3 { "Habit records" }
			p { class: "habit-hint", "Export scores, checkmarks, and recorded values for all habits." }
			button { class: "btn", disabled: habits.is_empty() || exporting,
				onclick: move |_| export(ctx.ui, habits.clone(), None, ctx.today),
				if exporting { "Exporting…" } else { "Export all as CSV" }
			}
		}
	}
}

fn set_distraction(path: Option<PathBuf>, id: &str, value: bool) -> Result<Saved, String> {
	let (storage, mut library) = Storage::load(path)?;
	library
		.habit_mut(id)
		.ok_or("This habit no longer exists")?
		.distraction = value;
	storage.save(&library)?;
	Ok(Saved {
		library,
		storage,
		error: None,
	})
}

#[component]
fn DistractionHabits(mut saved: Signal<Saved>) -> Element {
	let names = try_use_context::<EventNames>();
	let mut error = use_signal(|| None::<String>);
	let update = use_callback(move |(id, value): (String, bool)| {
		let path = saved.peek().storage.path().map(|path| path.to_owned());
		match set_distraction(path, &id, value) {
			Ok(updated) => {
				if let Some(EventNames(mut names)) = names {
					names.set(updated.library.clone());
				}
				saved.set(updated);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	});
	let saved = saved.read();
	let chosen = saved.library.distraction_habits();
	let available: Vec<_> = saved
		.library
		.habits
		.iter()
		.filter(|habit| !habit.distraction && !habit.archived)
		.collect();
	rsx! {
		section { class: "food-card habit-field", aria_label: "Distracting habits",
			h3 { "Distracting habits" }
			p { class: "habit-hint", "The Distracted button in a time block lists these habits and records the one you choose." }
			for habit in chosen {
				div { class: "settings-field", key: "{habit.id}",
					span { "{habit.name}" }
					button { class: "btn", r#type: "button", aria_label: "Remove {habit.name} from distraction habits",
						onclick: { let id = habit.id.clone(); move |_| update.call((id.clone(), false)) },
						"Remove"
					}
				}
			}
			if !available.is_empty() {
				label { class: "habit-field",
					span { class: "habit-field-label", "Add a habit" }
					select { class: "client-input", value: "",
						onchange: move |event: FormEvent| {
							let id = event.value();
							if !id.is_empty() { update.call((id, true)); }
						},
						option { value: "", selected: true, disabled: true, "Add a habit" }
						for habit in available { option { key: "{habit.id}", value: "{habit.id}", "{habit.name}" } }
					}
				}
			}
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn distraction_selection_preserves_other_habits_and_can_be_removed() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("habits.sqlite3");
		let (storage, mut library) = Storage::load(Some(path.clone())).unwrap();
		library.habits.push(Habit::new("phone", "Phone"));
		library.habits.push(Habit::new("walk", "Walk"));
		storage.save(&library).unwrap();
		set_distraction(Some(path.clone()), "phone", true).unwrap();
		let saved = read(Some(path.clone()));
		assert_eq!(saved.library.distraction_habits()[0].id, "phone");
		assert_eq!(saved.library.habits[1], library.habits[1]);
		set_distraction(Some(path.clone()), "phone", false).unwrap();
		assert!(read(Some(path)).library.distraction_habits().is_empty());
		assert!(set_distraction(None, "phone", true).is_err());
	}
}

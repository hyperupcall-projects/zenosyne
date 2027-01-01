use super::*;
use crate::task_bulk::Lists;
use zenosyne_core::calendar::{self, Calendar};

fn task(id: &str, list: &str, title: &str, days: Option<i64>) -> Event {
	let day = days.map_or(tb::UNDATED, |days| {
		zenosyne_core::clock::now().date_naive() + Duration::days(days)
	});
	let start = calendar::at_clock(day, 0, 0);
	Event {
		all_day: true,
		details: calendar::Details {
			task_data: Some(zenosyne_core::task_db::TaskData {
				id: 7,
				metadata: tb::Metadata::default(),
			}),
			..Default::default()
		},
		..Event::new(
			format!("task:{id}"),
			list,
			title,
			start,
			start + Duration::days(1),
		)
	}
}

fn metadata(task: &mut Event) -> &mut tb::Metadata {
	&mut task.details.task_data.as_mut().unwrap().metadata
}

fn inbox() -> Vec<Event> {
	vec![
		task("0", "tasks:inbox", "File the receipt", None),
		task("1", "tasks:inbox", "Call the plumber", None),
		task("2", "tasks:inbox", "Renew the passport", None),
	]
}

#[derive(Props, Clone)]
struct Props {
	tab: TaskTab,
	events: Vec<Event>,
	/// What was done in the list before it is drawn.
	before: fn(&mut Lists),
}

impl PartialEq for Props {
	fn eq(&self, _: &Self) -> bool {
		true
	}
}

#[allow(non_snake_case)]
fn Harness(props: Props) -> Element {
	let before = props.before;
	use_hook(move || before(&mut LISTS.write()));
	let calendars = ["Inbox", "Backlog"]
		.map(|name| Calendar {
			id: format!("tasks:{}", name.to_lowercase()),
			name: name.to_owned(),
			color: calendar::colors::TASK,
			primary: false,
			selected_by_google: true,
			description: String::new(),
			owned: false,
		})
		.to_vec();
	let snapshot = calendar::Snapshot {
		revision: 0,
		calendars,
		events: props.events.clone(),
		day: zenosyne_core::clock::now().date_naive(),
		fetched_at: zenosyne_core::clock::now(),
		notice: None,
	};
	let config = use_signal(Config::default);
	let context = EditContext::new(&config.read(), &snapshot);
	let revision = use_signal(|| 0);
	let editing = use_signal(|| None);
	rsx! {
		TaskList { tab: props.tab, config, context, signed_in: false, revision, editing }
	}
}

fn render(tab: TaskTab, events: Vec<Event>, before: fn(&mut Lists)) -> String {
	let mut dom = VirtualDom::new_with_props(
		Harness,
		Props {
			tab,
			events,
			before,
		},
	);
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

/// The row of the task `id`, up to the next one.
fn row<'a>(html: &'a str, id: &str) -> &'a str {
	let start = html
		.find(&format!("data-task-row=\"task:{id}\""))
		.unwrap_or_else(|| panic!("no row {id}: {html}"));
	let rest = &html[start + 1..];
	rest.find("data-task-row").map_or(rest, |end| &rest[..end])
}

fn pick(lists: &mut Lists, ids: &[&str]) {
	let tasks = inbox();
	let shown: Vec<&Event> = tasks.iter().collect();
	for id in ids {
		lists.toggle(TaskTab::Inbox, id, &shown);
	}
}

#[test]
fn a_task_only_on_this_device_is_marked_and_can_still_be_used() {
	let mut events = inbox();
	events[0].details.unsynced = true;
	events[1].details.sending = true;
	let html = render(TaskTab::Inbox, events, |_| {});
	let (unsynced, sending) = (row(&html, "0"), row(&html, "1"));
	assert!(unsynced.contains("data-unsynced=true"), "{unsynced}");
	assert!(unsynced.contains("data-sending=false"), "{unsynced}");
	assert!(unsynced.contains("task-actions"), "{unsynced}");
	assert!(!sending.contains("task-actions"), "{sending}");
	assert!(sending.contains("data-sending=true"), "{sending}");
}

#[test]
fn a_row_says_what_the_task_carries_in_one_line() {
	let mut events = inbox();
	metadata(&mut events[0]).minutes = 90;
	metadata(&mut events[0]).labels = vec!["errands".into()];
	metadata(&mut events[1]).priority = Some(Priority::P1);
	let html = render(TaskTab::Inbox, events, |_| {});
	let first = row(&html, "0");
	assert!(
		first.contains("1h 30m") && first.contains("#errands"),
		"{first}"
	);
	assert!(row(&html, "1").contains("data-priority=\"p1\""), "{html}");
	assert!(row(&html, "2").contains("No details yet"), "{html}");
	for gone in ["Created", "Modified", "type=\"checkbox\"", "Select all"] {
		assert!(!html.contains(gone), "{gone}: {html}");
	}
}

#[test]
fn unfinished_tasks_are_under_their_age_with_a_way_to_move_them_together() {
	let events = vec![
		task("0", "tasks:inbox", "File the receipt", Some(-1)),
		task("1", "tasks:inbox", "Call the plumber", Some(-60)),
	];
	let html = render(TaskTab::Overdue, events, |_| {});
	let at = |text: &str| html.find(text).unwrap_or_else(|| panic!("{text}: {html}"));
	assert!(at(">Yesterday</h3>") < at("File the receipt"));
	assert!(at("File the receipt") < at(">Older</h3>"));
	assert!(at(">Older</h3>") < at("Call the plumber"));
	assert_eq!(html.matches("Move all to today").count(), 2);
	assert!(html.contains("data-late=true"), "{html}");
}

#[test]
fn a_lists_menu_offers_cards_only_where_there_are_any() {
	for tab in TaskTab::ALL {
		let before: fn(&mut Lists) = match tab {
			TaskTab::Overdue => |lists| lists.open(TaskTab::Overdue, Some(Menu::View)),
			TaskTab::Inbox => |lists| lists.open(TaskTab::Inbox, Some(Menu::View)),
			TaskTab::Today => |lists| lists.open(TaskTab::Today, Some(Menu::View)),
			TaskTab::Backlog => |lists| lists.open(TaskTab::Backlog, Some(Menu::View)),
		};
		let html = render(tab, Vec::new(), before);
		assert!(html.contains("Sort by"), "{html}");
		assert_eq!(
			html.contains("Show as cards"),
			tab.kind().has_cards(),
			"{tab:?}"
		);
	}
}

#[test]
fn the_actions_of_every_picked_task_are_on_the_one_picked_last() {
	let html = render(TaskTab::Inbox, inbox(), |lists| {
		pick(lists, &["task:0", "task:2"]);
	});
	let last = row(&html, "2");
	assert!(last.contains("2 picked"), "{last}");
	assert!(last.contains("data-pinned=true"), "{last}");
	assert!(last.contains("aria-label=\"Finish\""), "{last}");
	assert!(!row(&html, "0").contains("data-pinned=true"), "{html}");
	assert!(!row(&html, "1").contains("task-actions"), "{html}");
}

#[test]
fn a_tasks_own_menu_holds_only_what_no_other_button_does() {
	let html = render(TaskTab::Inbox, inbox(), |lists| {
		lists.open(TaskTab::Inbox, Some(Menu::More("task:1".into())));
	});
	let menu = &row(&html, "1")[row(&html, "1").find("role=\"menu\"").unwrap()..];
	assert_eq!(menu.matches("role=\"menuitem\"").count(), 3, "{menu}");
	for label in ["Edit details", "Ignore", "Delete"] {
		assert!(menu.contains(label), "{label}: {menu}");
	}
}

#[test]
fn a_list_does_not_offer_the_place_its_tasks_are_already() {
	let today = render(
		TaskTab::Today,
		vec![task("0", "tasks:inbox", "File the receipt", Some(0))],
		|_| {},
	);
	assert!(!today.contains("Move to today"), "{today}");
	assert!(today.contains("Move to the backlog"), "{today}");
	let backlog = render(
		TaskTab::Backlog,
		vec![task("0", "tasks:backlog", "File the receipt", None)],
		|_| {},
	);
	assert!(backlog.contains("Move to today"), "{backlog}");
	assert!(!backlog.contains("Move to the backlog"), "{backlog}");
}

#[test]
fn the_field_says_what_it_found_or_where_a_new_task_would_go() {
	let found = render(TaskTab::Inbox, inbox(), |lists| {
		lists.type_in(TaskTab::Inbox, "plumber".into());
	});
	assert!(found.contains("1 found"), "{found}");
	assert!(found.contains("Add new"), "{found}");
	assert!(!found.contains("File the receipt"), "{found}");

	let new = render(TaskTab::Inbox, inbox(), |lists| {
		lists.type_in(TaskTab::Inbox, "Buy stamps ~30m p1".into());
	});
	assert!(new.contains("Goes to Inbox"), "{new}");
	assert!(new.contains(">30m</span>"), "{new}");
	assert!(new.contains("No matching tasks"), "{new}");
}

#[test]
fn cards_come_one_at_a_time_with_an_edge_for_each_underneath_up_to_two() {
	for (count, edges) in [(1, 0), (2, 1), (3, 2)] {
		let html = render(TaskTab::Inbox, inbox()[..count].to_vec(), |lists| {
			lists.show_cards(TaskTab::Inbox, true);
		});
		assert_eq!(html.matches("--depth:").count(), edges, "{html}");
		assert_eq!(html.matches("data-task-card=").count(), 1, "{html}");
		assert!(html.contains(&format!("{count} left")), "{html}");
	}
}

#[test]
fn an_inbox_card_ends_in_triage_once_its_details_are_filled_in() {
	let button = |html: &str| {
		let at = html.find("task-triage").unwrap();
		html[at..at + html[at..].find('>').unwrap()].to_owned()
	};
	let cards: fn(&mut Lists) = |lists| lists.show_cards(TaskTab::Inbox, true);
	let html = render(TaskTab::Inbox, inbox()[..1].to_vec(), cards);
	assert!(button(&html).contains("disabled"), "{html}");
	assert!(html.contains("before it can be triaged"), "{html}");

	let mut ready = inbox()[..1].to_vec();
	*metadata(&mut ready[0]) = tb::Metadata {
		minutes: 25,
		projects: vec![1],
		priority: Some(Priority::P2),
		..Default::default()
	};
	let html = render(TaskTab::Inbox, ready, cards);
	assert!(!button(&html).contains("disabled"), "{html}");
	// An estimate no choice offers is still shown as it is.
	assert!(html.contains(">25m</option>"), "{html}");

	let late = vec![task("0", "tasks:inbox", "File the receipt", Some(-1))];
	let html = render(TaskTab::Overdue, late, |lists| {
		lists.show_cards(TaskTab::Overdue, true);
	});
	assert!(html.contains("data-task-card=\"last\""), "{html}");
	assert!(!html.contains("task-triage"), "{html}");
}

#[test]
fn a_card_on_its_way_off_goes_the_way_it_was_sent_and_takes_no_taps() {
	let html = render(TaskTab::Inbox, inbox(), |lists| {
		lists.show_cards(TaskTab::Inbox, true);
		lists.skip(TaskTab::Inbox, &inbox());
	});
	let leaving = &html[html.find("task-leaving").unwrap()..];
	assert!(leaving.contains("data-way=\"left\""), "{leaving}");
	assert!(
		leaving[..leaving.find('>').unwrap()].contains("inert"),
		"{leaving}"
	);
	assert!(html.contains("3 left"), "{html}");
}

#[test]
fn finished_tasks_are_folded_away_at_the_end() {
	let mut events = inbox();
	events[1].completed = true;
	events[1].details.task_updated_at = Some(zenosyne_core::clock::utc_now());
	let folded = render(TaskTab::Inbox, events.clone(), |_| {});
	assert!(folded.contains("Finished today"), "{folded}");
	assert!(!folded.contains("Call the plumber"), "{folded}");
	let open = render(TaskTab::Inbox, events, |lists| lists.finished_open = true);
	assert!(open.contains("Open Call the plumber again"), "{open}");
}

/// The whole way: what is typed becomes a task in the database, finishing
/// it is saved, and so is undoing that.
#[test]
fn a_task_typed_in_is_added_finished_and_put_back() {
	thread_local! {
		static HERE: std::cell::Cell<Option<Here>> = const { std::cell::Cell::new(None) };
	}
	#[allow(non_snake_case)]
	fn App(event: Event) -> Element {
		let context = EditContext {
			events: if event.id.is_empty() {
				Vec::new()
			} else {
				vec![event]
			},
			settings: Default::default(),
			projects: Default::default(),
			places: Default::default(),
			calendars: Vec::new(),
			time_format: Config::default().appearance.time_format,
		};
		let config = use_signal(Config::default);
		let revision = use_signal(|| 0);
		let here = use_hook(|| {
			CopyValue::new(World {
				tab: TaskTab::Inbox,
				config,
				revision,
				listed: context.events.clone(),
				context,
			})
		});
		HERE.set(Some(here));
		// Drawn again as writes start and end, like the list itself.
		let busy = LISTS.read().adding || !LISTS.read().idle();
		rsx! { "{busy}" }
	}
	/// Runs `start` in the app, and what it set off until it is done.
	fn run(event: Event, steps: &[fn(Here)]) -> (Option<String>, Vec<bool>) {
		assert!(zenosyne_core::config::isolated());
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_all()
			.build()
			.unwrap();
		runtime.block_on(async {
			let mut dom = VirtualDom::new_with_props(App, event.clone());
			dom.rebuild_in_place();
			let mut undoable = Vec::new();
			for step in steps {
				dom.in_scope(ScopeId::ROOT, || step(HERE.get().unwrap()));
				let settled = async {
					while dom.in_scope(ScopeId::ROOT, || {
						let lists = LISTS.peek();
						lists.adding || !lists.idle()
					}) {
						dom.wait_for_work().await;
						dom.render_immediate(&mut dioxus::core::NoOpMutations);
					}
				};
				tokio::time::timeout(std::time::Duration::from_secs(30), settled)
					.await
					.expect("the write finishes");
				undoable.push(dom.in_scope(ScopeId::ROOT, || {
					let lists = LISTS.peek();
					assert_eq!(lists.error, None);
					lists
						.notice
						.as_ref()
						.is_some_and(|notice| notice.undo.is_some())
				}));
			}
			let text = dom.in_scope(ScopeId::ROOT, || {
				LISTS
					.peek()
					.notice
					.as_ref()
					.map(|notice| notice.text.clone())
			});
			(text, undoable)
		})
	}
	let nobody = Event::new(
		"",
		"",
		"",
		zenosyne_core::clock::now(),
		zenosyne_core::clock::now(),
	);
	let (said, undoable) = run(
		nobody,
		&[|here| {
			LISTS
				.write()
				.type_in(TaskTab::Inbox, "Buy stamps ~30m p1".into());
			task_bulk::add(here);
		}],
	);
	assert_eq!(said.as_deref(), Some("Added “Buy stamps” to the Inbox"));
	assert_eq!(undoable, [true]);

	let saved = zenosyne_core::task_edit::create_inbox_task(
		&Default::default(),
		"Water the plants",
		"",
		None,
		None,
	)
	.unwrap();
	let mut saved = saved;
	saved.details.sending = false;
	let (said, undoable) = run(
		saved,
		&[
			|here| {
				let id = here.peek().listed[0].id.clone();
				task_bulk::act(here, Action::Complete, &Target::Task(id));
			},
			task_bulk::undo,
		],
	);
	// The message goes once its Undo is used.
	assert_eq!(said, None);
	assert_eq!(undoable, [true, false]);
}

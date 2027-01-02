use super::*;
use QuickAction::{Event, Picture, Text, Upload, Voice};

fn at(side: Side, rung: usize, circle: usize) -> Place {
	Place { side, rung, circle }
}

#[test]
fn titles_say_which_tab_it_is_and_only_today_is_todays() {
	let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
	let yesterday = today.pred_opt().unwrap();
	for (page, name) in [
		(Page::Fitness, "Cardio"),
		(Page::Food, "Food"),
		(Page::ScreenTime, "Screen Time"),
		(Page::Habits, "Habits"),
		(Page::Strength, "Strength"),
		(Page::Flow, "Flow"),
	] {
		assert_eq!(page.day_title(today, today), format!("Today's {name}"));
		assert_eq!(page.day_title(yesterday, today), name);
		assert_eq!(page.tab_title("Settings"), format!("{name} Settings"));
	}
}

fn first_rung(settings: &MobileSettings) -> Vec<Choice> {
	settings.left.rungs()[0].clone()
}

fn adds(actions: [QuickAction; 4]) -> Vec<Choice> {
	actions.map(Choice::Add).to_vec()
}

/// Every number of circles on up to three rungs.
fn arrangements() -> impl Iterator<Item = Vec<usize>> {
	let one = 1..=RING;
	one.flat_map(|first| {
		(0..=RING).flat_map(move |second| {
			let last = if second == 0 { 0 } else { RING };
			(0..=last).map(move |third| {
				let mut counts = vec![first, second, third];
				counts.retain(|count| *count > 0);
				counts
			})
		})
	})
}

#[test]
fn the_right_button_has_the_views_going_up_through_three_rungs() {
	let right = Fan::usual(Side::Right);
	assert_eq!(
		(right.rungs().len(), Fan::usual(Side::Left).rungs().len()),
		(3, 3)
	);
	let circles: Vec<_> = right
		.choices()
		.zip(spots(Side::Right, &right.counts()))
		.collect();
	for (rung, page) in [Page::MultiDay, Page::Month, Page::Agenda]
		.into_iter()
		.enumerate()
	{
		let (_, spot) = circles
			.iter()
			.find(|(choice, _)| *choice == Choice::Open(page))
			.unwrap();
		// Agenda has Notes at its left, and so is a little to the right.
		let straight = page != Page::Agenda;
		assert_eq!(spot.x.abs() < 0.001, straight, "{page:?}: {spot:?}");
		assert_eq!(spot.reach, REACH[rung], "{page:?}");
	}
	let middle = |page| {
		let circle = circles
			.iter()
			.find(|(choice, _)| *choice == Choice::Open(page));
		circle.unwrap().1.middle()
	};
	for page in [Page::Life, Page::Timer] {
		assert!(middle(page).0 < 0.0, "{page:?}");
	}
	// Me is just under People, at the right.
	let (people, me) = (middle(Page::People), middle(Page::Me));
	assert!(me.0 > 0.0 && (people.0 - me.0).abs() < CIRCLE / 2.0);
	assert!(me.1 < people.1);
	// Notes and Quick Note sit left of Agenda on the top rung, Dashboards right.
	let notes = middle(Page::Notes);
	let notepad = middle(Page::Notepad);
	let agenda = middle(Page::Agenda);
	let dashboards = middle(Page::Dashboards);
	assert!(notes.0 < notepad.0 && notepad.0 < agenda.0 && agenda.0 < dashboards.0);
	assert!(
		circles
			.iter()
			.all(|(_, spot)| spot.middle().1 <= agenda.1 + 0.001)
	);
}

#[test]
fn a_circle_can_be_given_what_another_has_and_both_keep_it() {
	let mut settings = MobileSettings::default();
	let mut choose = |circle, action| {
		let place = at(Side::Left, 0, circle);
		let picked = settings.edit(Edit::Choose(place, Choice::Add(action)));
		assert_eq!(picked, (circle < 4).then_some(Part::Circle(place)));
		first_rung(&settings)
	};
	assert_eq!(choose(3, Event), adds([Voice, Picture, Text, Event]));
	assert_eq!(choose(0, Event), adds([Event, Picture, Text, Event]));
	assert_eq!(choose(0, Event), adds([Event, Picture, Text, Event]));
	assert_eq!(choose(4, Upload), adds([Event, Picture, Text, Event]));

	// The other button's circles stay as they are too.
	let agenda = at(Side::Right, 2, 1);
	settings.edit(Edit::Choose(agenda, Choice::Open(Page::Habits)));
	assert_eq!(settings.choice(agenda), Some(Choice::Open(Page::Habits)));
	assert_eq!(
		settings.choice(at(Side::Left, 1, 0)),
		Some(Choice::Open(Page::Habits))
	);
}

#[test]
fn circles_and_rungs_are_added_up_to_three_of_four_and_removed_down_to_one() {
	let mut settings = MobileSettings::default();
	// The left button's first two rungs are full, and the third has room for more.
	assert!(!settings.can_add(Side::Left, 0) && !settings.can_add(Side::Left, 3));
	let added = settings.edit(Edit::Add(Side::Left, 2)).unwrap();
	assert_eq!(added, Part::Circle(at(Side::Left, 2, 2)));
	assert_eq!(settings.left.counts(), [4, 4, 3]);
	assert!(settings.can_add(Side::Left, 2) && !settings.can_add(Side::Left, 3));
	// What it does was on no other circle.
	let choices: Vec<_> = settings
		.left
		.choices()
		.chain(settings.right.choices())
		.collect();
	for (index, choice) in choices.iter().enumerate() {
		assert!(!choices[..index].contains(choice), "{choice}");
	}

	// Both can be filled.
	for side in Side::ALL {
		for rung in 0..RUNGS {
			while settings.edit(Edit::Add(side, rung)).is_some() {}
		}
		assert_eq!(settings.fan(side).counts(), [RING; RUNGS]);
		// Both apps have everything that was put there.
		for choice in settings.fan(side).choices() {
			if let Choice::Open(page) = choice
				&& !Fan::usual(side).choices().any(|usual| usual == choice)
			{
				assert!(page.on_phone() && page.on_desktop(), "{choice}");
			}
		}
	}

	for side in Side::ALL {
		while settings.can_remove(side) {
			settings.edit(Edit::Remove(at(side, 0, 0)));
		}
		settings.edit(Edit::Remove(at(side, 0, 0)));
		assert_eq!(settings.fan(side).counts(), [1], "{side:?} keeps one");
	}
	assert!(settings.left_out().count() >= 2);

	for side in Side::ALL {
		settings.edit(Edit::Reset(Menu::Round(side)));
	}
	assert!(settings.is_default());
	assert_eq!(settings.left_out().count(), 0);
}

#[test]
fn a_wide_button_does_anything_a_circle_can_and_what_another_one_does() {
	let mut settings = MobileSettings::default();
	let month = Wide::Circle(Choice::Open(Page::Month));
	let picked = settings.edit(Edit::ChooseWide(Slot::Middle, month));
	assert_eq!(picked, Some(Part::Wide(Slot::Middle)));
	assert_eq!(settings.wide, [Wide::Logs, month, Wide::More]);
	// Its circle stays.
	assert!(settings.place(Choice::Open(Page::Month)).is_some());
	settings.edit(Edit::ChooseWide(Slot::Left, Wide::More));
	assert_eq!(settings.wide, [Wide::More, month, Wide::More]);
	assert!(
		!settings.is_usual(Menu::Round(Side::Left)) && !settings.is_usual(Menu::Round(Side::Right))
	);
	settings.edit(Edit::Reset(Menu::Round(Side::Left)));
	assert!(settings.is_default());

	let all: Vec<_> = Wide::all().collect();
	// Logs, the toggle, More and adding by hand are there once each.
	assert_eq!(all.len(), Choice::all().count());
	for (index, wide) in all.iter().enumerate() {
		let label = wide.label().to_lowercase();
		assert!(label.contains(&wide.name().to_lowercase()), "{wide}");
		assert!(
			!all[..index]
				.iter()
				.any(|other| other.label() == wide.label())
		);
	}
}

#[test]
fn everything_a_button_does_is_under_one_heading_and_none_is_empty() {
	for category in Category::ALL {
		let under = |choice: &Choice| choice.category() == category;
		assert!(Choice::all().filter(under).count() > 2, "{category:?}");
		// A wide button has the same under each, in the same order.
		let wide = Wide::all().map(Wide::choice).filter(under);
		assert!(wide.eq(Choice::all().filter(under)), "{category:?}");
	}
	let sorted = |choice: Choice| Category::ALL.contains(&choice.category());
	assert!(Choice::all().all(sorted));
}

#[test]
fn more_has_what_neither_a_circle_nor_a_wide_button_leads_to() {
	let mut settings = MobileSettings::default();
	let habits = Choice::Open(Page::Habits);
	settings.edit(Edit::Remove(settings.place(habits).unwrap()));
	assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Habits]);
	settings.edit(Edit::ChooseWide(Slot::Left, Wide::Circle(habits)));
	assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Logs]);
	// A circle can have the logs too.
	let logs = Edit::Choose(at(Side::Left, 0, 0), Choice::Open(Page::Logs));
	settings.edit(logs);
	assert_eq!(settings.left_out().count(), 0);
	// The clock is the clock, whichever part of it opens.
	let timer = settings.place(Choice::Open(Page::Timer)).unwrap();
	settings.edit(Edit::Remove(timer));
	assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Clock]);
	let Some(Part::Circle(added)) = settings.edit(Edit::Add(Side::Left, 2)) else {
		panic!("expected room on rung 3");
	};
	settings.edit(Edit::Choose(added, Choice::Open(Page::Clock)));
	assert_eq!(settings.left_out().count(), 0);
}

#[test]
fn a_wide_button_has_up_to_six_boxes_and_as_few_as_none() {
	let mut settings = MobileSettings::default();
	let views = Stack::usual(Slot::Middle);
	assert_eq!(settings.held(Slot::Middle), &views);
	for slot in [Slot::Left, Slot::Right] {
		while !settings.held(slot).is_empty() {
			settings.edit(Edit::RemoveBox(slot, 0));
		}
		let added = settings.edit(Edit::AddBox(slot));
		assert_eq!(added, Some(Part::Box(slot, 0)));
	}
	let [logs, more] = [Slot::Left, Slot::Right].map(|slot| settings.held(slot).choices()[0]);
	assert_ne!(logs, more, "a new one does what no other does");

	let voice = Choice::Add(Voice);
	let picked = settings.edit(Edit::ChooseBox(Slot::Left, 0, voice));
	assert_eq!(picked, Some(Part::Box(Slot::Left, 0)));
	assert_eq!(settings.held(Slot::Left).choices(), [voice]);
	assert_eq!(settings.edit(Edit::ChooseBox(Slot::Left, 1, voice)), None);

	while settings.edit(Edit::AddBox(Slot::Middle)).is_some() {}
	let boxes = settings.held(Slot::Middle).choices();
	assert_eq!(boxes.len(), crate::hold_menu::MOST);
	assert_eq!(boxes[..3], *views.choices());

	// Resetting one leaves the others as they are.
	assert!(!settings.is_usual(Menu::Held(Slot::Middle)));
	settings.edit(Edit::Reset(Menu::Held(Slot::Middle)));
	assert!(settings.is_usual(Menu::Held(Slot::Middle)));
	assert!(settings.is_usual(Menu::Round(Side::Left)));
	assert_eq!(settings.held(Slot::Left).choices(), [voice]);

	for slot in Slot::ALL {
		for _ in 0..4 {
			settings.edit(Edit::RemoveBox(slot, 0));
		}
		assert!(settings.held(slot).is_empty(), "{slot:?}");
	}
}

#[test]
fn a_page_only_a_box_leads_to_is_not_in_more() {
	let mut settings = MobileSettings::default();
	let habits = Choice::Open(Page::Habits);
	settings.edit(Edit::Remove(settings.place(habits).unwrap()));
	assert_eq!(settings.left_out().collect::<Vec<_>>(), [Item::Habits]);
	settings.edit(Edit::ChooseBox(Slot::Middle, 1, habits));
	assert_eq!(settings.left_out().count(), 0);
}

#[test]
fn every_place_in_the_navigation_can_be_chosen() {
	for page in [Page::Toggle, Page::Settings, Page::More, Page::Logs] {
		assert!(Choice::all().any(|choice| choice == Choice::Open(page)));
		assert!(page.on_phone() && page.on_desktop(), "{page:?}");
	}
	// Whatever More leads to can have a button of its own.
	use crate::more_menu::{OVERFLOW, PHONE_ROWS, ROWS};
	let rows = ROWS.iter().chain(&PHONE_ROWS).copied().flatten();
	for item in OVERFLOW.iter().chain(rows) {
		let there = Page::ALL.into_iter().any(|page| page.item() == Some(*item));
		assert!(there, "{item:?}");
	}
	for layout in PlanLayout::ALL {
		let there = Page::ALL
			.into_iter()
			.any(|page| page.view() == Some(layout));
		assert!(there, "{layout:?}");
	}
	// Each has a name of its own, short enough for its circle.
	for (index, choice) in Choice::all().enumerate() {
		assert!(choice.name().chars().count() <= 10, "{choice}");
		let same = |other: &Choice| other.name() == choice.name();
		assert_eq!(Choice::all().position(|other| same(&other)), Some(index));
	}
}

/// They are kept by the same words, and a wide button has its own way to.
#[test]
fn the_logs_and_the_toggle_are_the_same_on_a_wide_button_as_on_a_circle() {
	for (page, wide) in [
		(Page::Logs, Wide::Logs),
		(Page::Toggle, Wide::Toggle),
		(Page::More, Wide::More),
	] {
		let kept = serde_json::to_value(Wide::Circle(Choice::Open(page))).unwrap();
		assert_eq!(serde_json::from_value::<Wide>(kept).unwrap(), wide);
	}
}

#[test]
fn resetting_one_menu_leaves_the_other_as_it_is() {
	let mut settings = MobileSettings::default();
	let voice = Choice::Add(Voice);
	let notes = at(Side::Right, 2, 0);
	settings.edit(Edit::Choose(notes, voice));
	settings.edit(Edit::Remove(at(Side::Left, 0, 0)));
	settings.edit(Edit::Reset(Menu::Round(Side::Left)));
	assert!(
		settings.is_usual(Menu::Round(Side::Left)) && !settings.is_usual(Menu::Round(Side::Right))
	);
	assert_eq!(settings.choice(notes), Some(voice));
	settings.edit(Edit::Reset(Menu::Round(Side::Right)));
	assert!(settings.is_default());
}

/// `distance` pixels away, `angle` degrees above the right, about a button in
/// the middle of the screen with two full rungs.
fn slide(angle: f32, distance: f32, held: Option<usize>) -> Option<usize> {
	let (y, x) = angle.to_radians().sin_cos();
	aim(&fan(&[RING, RING]), x * distance, y * distance, held)
}

#[test]
fn the_circles_keep_apart_and_fit_a_narrow_phone() {
	const PHONE: f32 = 320.0;
	for (side, across) in [
		(None, 0.5),
		(Some(Side::Left), Side::Left.across()),
		(Some(Side::Right), Side::Right.across()),
	] {
		for counts in arrangements() {
			let middles: Vec<_> = arrange(side, &counts)
				.into_iter()
				.map(Spot::middle)
				.collect();
			assert_eq!(middles.len(), counts.iter().sum::<usize>());
			for (index, a) in middles.iter().enumerate() {
				let x = PHONE * across + a.0;
				let room = CIRCLE / 2.0;
				assert!(
					x >= room && x <= PHONE - room,
					"{side:?} {counts:?}, {index}: {x}"
				);
				// Clear of the footer.
				assert!(a.1 >= 41.0, "{side:?} {counts:?}, {index}: {a:?}");
				for b in &middles[..index] {
					let apart = (a.0 - b.0).hypot(a.1 - b.1);
					assert!(
						apart >= CIRCLE + 4.0,
						"{side:?} {counts:?}, {index}: {apart}"
					);
				}
			}
			let mut rest = &middles[..];
			for count in counts {
				let (rung, after) = rest.split_at(count);
				assert!(rung.is_sorted_by(|a, b| a.0 < b.0), "left to right");
				rest = after;
			}
		}
	}
}

#[test]
fn what_adds_a_circle_stands_clear_of_the_rest() {
	for side in Side::ALL {
		for counts in arrangements() {
			let circles = spots(side, &counts);
			let mut adders: Vec<_> = counts
				.iter()
				.enumerate()
				.filter(|(_, count)| **count < RING)
				.map(|(rung, count)| (adder(side, rung, *count), ADDER))
				.collect();
			if counts.len() < RUNGS {
				adders.push((adder(side, counts.len(), 0), CIRCLE));
			}
			for (spot, size) in adders {
				let (x, y) = spot.middle();
				let across = 320.0 * side.across() + x;
				assert!(across >= size / 2.0 && across <= 320.0 - size / 2.0);
				assert!(y >= 36.0, "{side:?} {counts:?}: {y}");
				for circle in &circles {
					let (a, b) = circle.middle();
					let apart = (a - x).hypot(b - y);
					assert!(
						apart >= (CIRCLE + size) / 2.0 + 4.0,
						"{side:?} {counts:?}: {apart}"
					);
				}
			}
		}
	}
}

#[test]
fn what_adds_a_circle_to_a_menu_in_the_middle_has_room_on_a_small_phone() {
	for (rung, count) in (0..RUNGS).flat_map(|rung| (0..RING).map(move |count| (rung, count))) {
		let size = if count == 0 { CIRCLE } else { ADDER };
		let (x, y) = fan_adder(rung, count).middle();
		assert!(x.abs() + size / 2.0 <= 160.0, "{rung} {count}: {x}");
		assert!(y > 0.0, "{rung} {count}: {y}");
		let mut counts = vec![0; rung];
		counts.push(count);
		for circle in fan(&counts) {
			let (a, b) = circle.middle();
			let apart = (a - x).hypot(b - y);
			assert!(apart >= (CIRCLE + size) / 2.0 + 1.0, "{rung} {count}");
		}
	}
}

#[test]
fn the_two_buttons_mirror_each_other() {
	for counts in arrangements() {
		let left = spots(Side::Left, &counts);
		let right = spots(Side::Right, &counts);
		let mut start = 0;
		for count in counts {
			for index in 0..count {
				let (a, b) = (left[start + index], right[start + count - 1 - index]);
				assert!((a.x + b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001);
			}
			start += count;
		}
	}
}

#[test]
fn a_slide_to_any_circle_of_any_fan_picks_it() {
	for side in [None, Some(Side::Left), Some(Side::Right)] {
		for counts in arrangements() {
			let spots = arrange(side, &counts);
			for (index, spot) in spots.iter().enumerate() {
				let (x, y) = spot.middle();
				assert_eq!(aim(&spots, x, y, None), Some(index), "{side:?} {counts:?}");
			}
			let last = spots.last().unwrap();
			let (x, y) = (last.x * 340.0, last.y * 340.0);
			assert_eq!(aim(&spots, x, y, Some(spots.len() - 1)), None);
		}
	}
	assert_eq!(aim(&[], 0.0, 100.0, None), None);
}

#[test]
fn a_slide_picks_the_inner_ring_by_direction_and_the_outer_by_going_further() {
	for (index, spot) in fan(&[RING, RING]).into_iter().enumerate() {
		// Past the outer ring, the direction is enough.
		if index >= RING {
			let (x, y) = spot.middle();
			assert_eq!(
				aim(&fan(&[RING, RING]), x * 1.3, y * 1.3, None),
				Some(index)
			);
		}
	}
	for (angle, circle) in [
		(170.0, 0),
		(157.0, 0),
		(112.0, 1),
		(68.0, 2),
		(22.0, 3),
		(0.0, 3),
	] {
		for distance in [30.0, 80.0, 115.0] {
			assert_eq!(
				slide(angle, distance, None),
				Some(circle),
				"{angle}° {distance}"
			);
		}
	}
}

#[test]
fn a_slide_well_past_the_last_circle_that_way_picks_nothing() {
	// Not on the circle's own edge, nor so far that a thumb cannot get there.
	let edge = REACH[1] + CIRCLE / 2.0;
	assert!(RETURN < LEAVE && REACH[1] + RETURN >= edge + 24.0);
	assert!(REACH[1] + LEAVE <= edge + CIRCLE);
	for angle in [48.0, 76.0, 90.0, 104.0, 132.0] {
		let circle = slide(angle, REACH[1], None);
		assert!(circle.is_some());
		assert_eq!(slide(angle, 258.0, circle), circle, "{angle}°");
		assert_eq!(slide(angle, 260.0, circle), None, "{angle}°");
		// It has to come back a little before it picks again.
		assert_eq!(slide(angle, 250.0, None), None, "{angle}°");
		assert_eq!(slide(angle, 247.0, None), circle, "{angle}°");
		assert_eq!(slide(angle, 600.0, None), None, "{angle}°");
	}
	// The last rung has only its middle circles, so beside them the one before
	// is the last there is.
	let spots = spots(Side::Right, &[3, 3, 2]);
	let slide = |angle: f32, distance: f32| {
		let (y, x) = angle.to_radians().sin_cos();
		aim(&spots, x * distance, y * distance, Some(3))
	};
	assert_eq!(slide(112.0, 250.0), Some(3));
	assert_eq!(slide(118.0, 270.0), None);
	assert_eq!(slide(90.0, 264.0), Some(6));
}

#[test]
fn a_slide_back_or_down_picks_nothing_and_one_between_two_keeps_its_circle() {
	assert_eq!(slide(112.0, 27.0, None), None);
	assert_eq!(slide(112.0, 27.0, Some(1)), Some(1));
	assert_eq!(slide(112.0, 10.0, Some(1)), None);
	assert_eq!(slide(-90.0, 60.0, None), None);
	assert_eq!(slide(88.0, 110.0, Some(1)), Some(1));
	assert_eq!(slide(88.0, 110.0, Some(2)), Some(2));
	assert_eq!(slide(80.0, 110.0, Some(1)), Some(2));
}

#[test]
fn every_label_contains_the_word_in_its_circle() {
	for choice in Choice::all() {
		let (label, name) = (choice.label().to_lowercase(), choice.name().to_lowercase());
		assert!(label.contains(&name), "{label}: {name}");
	}
}

fn load(path: &std::path::Path) -> crate::settings::Loaded<crate::config::Config> {
	crate::settings::load::<crate::config::Config>(path, |_| {}).unwrap()
}

fn store(path: &std::path::Path, mobile: serde_json::Value) {
	let everything = serde_json::json!({"mobile": mobile, "calendar": {"day_end_hour": 3}});
	crate::settings::save(path, &serde_json::json!({}), &everything).unwrap();
}

#[test]
fn the_circles_are_kept_in_the_database() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("test.db");
	let mut chosen = MobileSettings::default();
	chosen.edit(Edit::Choose(at(Side::Left, 0, 1), Choice::Add(Event)));
	chosen.edit(Edit::Remove(at(Side::Right, 2, 0)));
	chosen.edit(Edit::Add(Side::Left, 2));
	chosen.edit(Edit::ChooseWide(
		Slot::Right,
		Wide::Circle(Choice::Add(Voice)),
	));
	chosen.edit(Edit::AddBox(Slot::Left));
	chosen.edit(Edit::RemoveBox(Slot::Middle, 1));
	crate::settings::update(&path, |config: &mut crate::config::Config| {
		assert_eq!(config.mobile, MobileSettings::default());
		config.mobile = chosen.clone();
	})
	.unwrap();
	assert_eq!(load(&path).value.mobile, chosen);
}

#[test]
fn the_inner_circles_chosen_before_the_rungs_could_be_are_kept() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("test.db");
	store(
		&path,
		serde_json::json!({"quick_menu": ["voice", "event", "habit", "upload"]}),
	);
	let loaded = load(&path);
	assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
	let mobile = loaded.value.mobile;
	let chosen = adds([Voice, Event, QuickAction::Habit, Upload]);
	assert_eq!(first_rung(&mobile), chosen);
	assert_eq!(mobile.left.rungs()[1], Fan::usual(Side::Left).rungs()[1]);
	assert_eq!(mobile.right, Fan::usual(Side::Right));
}

#[test]
fn wide_buttons_that_make_no_sense_go_back_and_nothing_else_does() {
	for bad in [
		serde_json::json!(["logs", "hologram", "add"]),
		serde_json::json!(["logs", "add"]),
		serde_json::json!("logs"),
	] {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		store(
			&path,
			serde_json::json!({"wide_buttons": bad, "quick_menu_right": [["life"]]}),
		);
		let loaded = load(&path);
		assert_eq!(loaded.value.mobile.wide, Wide::USUAL, "{bad}");
		assert_eq!(loaded.value.mobile.right.counts(), [1], "{bad}");
		assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
	}
}

#[test]
fn each_kind_of_button_has_its_own_pace() {
	let mut settings = MobileSettings::default();
	// Until someone chooses, a round button opens as it is pressed.
	assert_eq!(settings.hold(Buttons::Round), Duration::ZERO);
	assert_eq!(settings.hold(Buttons::Wide), crate::hold_menu::HOLD);
	for buttons in Buttons::ALL {
		let [slow, normal, fast] = Pace::ALL.map(|pace| pace.hold(buttons));
		assert!(slow > normal && normal > fast, "{buttons:?}");
	}
	settings.edit(Edit::Pace(Buttons::Round, Pace::Slow));
	assert_eq!(settings.pace(Buttons::Wide), Pace::Normal);
	settings.edit(Edit::Pace(Buttons::Wide, Pace::Fast));
	assert_eq!(settings.pace(Buttons::Round), Pace::Slow);
	for menu in Menu::ALL {
		settings.edit(Edit::Reset(menu));
		assert!(settings.is_usual(menu));
	}
	assert_eq!(settings.pace(Buttons::Round), Pace::Slow, "it stays");

	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("test.db");
	store(
		&path,
		serde_json::json!({"quick_menu_pace": "slow", "hold_menu_pace": "warp"}),
	);
	let loaded = load(&path);
	assert_eq!(loaded.value.mobile.round_pace, Pace::Slow);
	assert_eq!(loaded.value.mobile.wide_pace, Pace::Normal);
	assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
}

/// They were stored empty beside a change to the one in the middle.
#[test]
fn buttons_at_the_sides_from_before_they_had_boxes_get_the_usual_ones() {
	let directory = tempfile::tempdir().unwrap();
	let path = directory.path().join("test.db");
	store(
		&path,
		serde_json::json!({"hold_menus": [[], ["month"], ["life"]]}),
	);
	let loaded = load(&path);
	assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
	let mobile = loaded.value.mobile;
	assert_eq!(mobile.held(Slot::Left), &Stack::usual(Slot::Left));
	let only = |page| [Choice::Open(page)];
	assert_eq!(mobile.held(Slot::Middle).choices(), only(Page::Month));
	assert_eq!(mobile.held(Slot::Right).choices(), only(Page::Life));
}

#[test]
fn boxes_that_were_all_taken_away_stay_away() {
	for slot in Slot::ALL {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		crate::settings::update(&path, |config: &mut crate::config::Config| {
			while !config.mobile.held(slot).is_empty() {
				config.mobile.edit(Edit::RemoveBox(slot, 0));
			}
		})
		.unwrap();
		let loaded = load(&path);
		assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
		for other in Slot::ALL {
			let held = loaded.value.mobile.held(other);
			assert_eq!(held.is_empty(), other == slot, "{slot:?} {other:?}");
		}
	}
}

#[test]
fn boxes_that_make_no_sense_go_back_and_nothing_else_does() {
	for bad in [
		serde_json::json!([[], ["hologram"], []]),
		serde_json::json!([[], []]),
		serde_json::json!([vec!["life"; crate::hold_menu::MOST + 1], [], []]),
		serde_json::json!("month"),
	] {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		store(
			&path,
			serde_json::json!({"hold_menus": bad, "quick_menu_right": [["life"]]}),
		);
		let loaded = load(&path);
		let usual = MobileSettings::default().held;
		assert_eq!(loaded.value.mobile.held, usual, "{bad}");
		assert_eq!(loaded.value.mobile.right.counts(), [1], "{bad}");
		assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
	}
}

#[test]
fn circles_that_make_no_sense_put_that_button_back_and_nothing_else() {
	for bad in [
		// One that a newer version stored.
		serde_json::json!([["voice", "hologram"]]),
		serde_json::json!(["voice", "hologram", "text", "upload"]),
		serde_json::json!([]),
		serde_json::json!([["voice"], []]),
		serde_json::json!([["voice"], ["text"], ["event"], ["month"]]),
		serde_json::json!([["voice", "text", "event", "month", "life"]]),
	] {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("test.db");
		store(
			&path,
			serde_json::json!({"quick_menu": bad, "quick_menu_right": [["life"]]}),
		);
		let loaded = load(&path);
		assert_eq!(loaded.value.mobile.left, Fan::usual(Side::Left), "{bad}");
		assert_eq!(loaded.value.mobile.right.counts(), [1], "{bad}");
		assert_eq!(loaded.value.calendar.day_end_hour, 3);
		assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
	}
}

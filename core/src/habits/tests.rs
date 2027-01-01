use super::*;

const EPSILON: f64 = 0.00002;

fn today() -> NaiveDate {
	NaiveDate::from_ymd_opt(2015, 1, 25).unwrap()
}

fn ago(days: i64) -> NaiveDate {
	today() - Duration::days(days)
}

#[test]
fn distraction_habits_leave_out_archived_ones_and_old_records_still_load() {
	let mut library = Library::default();
	for (id, distraction, archived) in [
		("phone", true, false),
		("read", false, false),
		("old", true, true),
	] {
		let mut habit = Habit::new(id, id);
		habit.distraction = distraction;
		habit.archived = archived;
		library.habits.push(habit);
	}
	let ids: Vec<_> = library
		.distraction_habits()
		.iter()
		.map(|habit| habit.id.as_str())
		.collect();
	assert_eq!(ids, ["phone"]);

	let plain = serde_json::to_value(Habit::new("read", "Read")).unwrap();
	assert!(plain.get("distraction").is_none(), "left out until set");
	let old: Habit = serde_json::from_value(plain).unwrap();
	assert!(!old.distraction);
	let chosen = serde_json::to_string(&library.habits[0]).unwrap();
	let restored: Habit = serde_json::from_str(&chosen).unwrap();
	assert!(restored.distraction);
}

fn habit(frequency: Frequency) -> Habit {
	let mut habit = Habit::new("h", "Habit");
	habit.frequency = frequency;
	habit
}

fn check(habit: &mut Habit, from: i64, to: i64) {
	for days in from..to {
		habit.marks.insert(ago(days), Mark::Yes);
	}
}

fn assert_scores(habit: &Habit, expected: &[f64]) {
	let computed = habit.compute(today());
	for (days, value) in expected.iter().enumerate() {
		let actual = computed.score(ago(days as i64));
		assert!(
			(actual - value).abs() < EPSILON,
			"{days} days ago: expected {value}, got {actual}"
		);
	}
}

// The next four are Loop's own ScoreTest and ScoreListTest vectors.
#[test]
fn a_daily_score_step_matches_loop() {
	for (previous, check, expected) in [
		(0.0, 1.0, 0.051922),
		(0.5, 1.0, 0.525961),
		(0.75, 1.0, 0.762981),
		(0.0, 0.0, 0.0),
		(0.5, 0.0, 0.474039),
		(0.75, 0.0, 0.711058),
	] {
		assert!((compute_score(1.0, previous, check) - expected).abs() < EPSILON);
	}
}

#[test]
fn a_weekly_score_step_matches_loop() {
	let weekly = 1.0 / 3.0;
	for (previous, check, expected) in [
		(0.0, 1.0, 0.030314),
		(0.5, 1.0, 0.515157),
		(0.75, 1.0, 0.757578),
		(0.5, 0.0, 0.484842),
		(0.75, 0.0, 0.727263),
	] {
		assert!((compute_score(weekly, previous, check) - expected).abs() < EPSILON);
	}
}

#[test]
fn scores_over_a_run_match_loop() {
	let mut habit = habit(Frequency::DAILY);
	check(&mut habit, 0, 20);
	assert_scores(
		&habit,
		&[
			0.655747, 0.636894, 0.617008, 0.596033, 0.573910, 0.550574, 0.525961, 0.500000,
			0.472617, 0.443734, 0.413270, 0.381137, 0.347244, 0.311495, 0.273788, 0.234017,
			0.192067, 0.147820, 0.101149, 0.051922, 0.0, 0.0, 0.0,
		],
	);
}

#[test]
fn skipped_days_hold_the_score_as_in_loop() {
	let mut habit = habit(Frequency::DAILY);
	check(&mut habit, 0, 20);
	for days in [5, 10, 11] {
		habit.marks.insert(ago(days), Mark::Skip);
	}
	assert_scores(
		&habit,
		&[
			0.596033, 0.573910, 0.550574, 0.525961, 0.500000, 0.472617, 0.472617, 0.443734,
			0.413270, 0.381137, 0.347244, 0.347244, 0.347244, 0.311495, 0.273788, 0.234017,
			0.192067, 0.147820, 0.101149, 0.051922, 0.0, 0.0, 0.0,
		],
	);
}

#[test]
fn a_missing_day_decays_the_score_as_in_loop() {
	let mut habit = habit(Frequency::DAILY);
	habit.marks.insert(ago(5), Mark::Yes);
	habit.marks.insert(ago(4), Mark::Skip);
	assert_scores(
		&habit,
		&[
			0.041949, 0.044247, 0.046670, 0.049226, 0.051922, 0.051922, 0.0,
		],
	);
}

// Loop's EntryListTest.testComputeBoolean.
#[test]
fn a_repetition_covers_the_days_after_it() {
	let mut habit = habit(Frequency::Interval { times: 1, days: 3 });
	for days in [4, 9, 10] {
		habit.marks.insert(ago(days), Mark::Yes);
	}
	let computed = habit.compute(today());
	for (days, expected) in [
		(1, Status::Unknown),
		(2, Status::Auto),
		(3, Status::Auto),
		(4, Status::Yes),
		(5, Status::Unknown),
		(6, Status::Unknown),
		(7, Status::Auto),
		(8, Status::Auto),
		(9, Status::Yes),
		(10, Status::Yes),
		(11, Status::Auto),
		(12, Status::Auto),
		(13, Status::Unknown),
	] {
		assert_eq!(computed.status(ago(days)), expected, "{days} days ago");
	}
}

#[test]
fn times_per_week_covers_the_week_once_met() {
	let mut habit = habit(Frequency::Interval { times: 2, days: 7 });
	habit.marks.insert(ago(6), Mark::Yes);
	habit.marks.insert(ago(4), Mark::Yes);
	let computed = habit.compute(today());
	assert_eq!(computed.status(ago(5)), Status::Auto);
	assert_eq!(computed.status(ago(0)), Status::Auto);
	assert_eq!(computed.status(ago(4)), Status::Yes);
	// One repetition alone is not enough to cover anything.
	let mut once = self::habit(Frequency::Interval { times: 2, days: 7 });
	once.marks.insert(ago(6), Mark::Yes);
	assert_eq!(once.compute(today()).status(ago(5)), Status::Unknown);
}

#[test]
fn a_weekday_goal_covers_days_until_the_next_chosen_one() {
	// 2015-01-25 is a Sunday, so these are the two Mondays before it.
	let mut days = [false; 7];
	days[0] = true;
	let mut habit = habit(Frequency::Weekdays { days });
	habit.marks.insert(ago(13), Mark::Yes);
	let computed = habit.compute(today());
	assert_eq!(computed.status(ago(13)), Status::Yes);
	assert_eq!(computed.status(ago(7)), Status::Auto);
	assert_eq!(
		computed.status(ago(6)),
		Status::Unknown,
		"that Monday was missed"
	);
	assert_eq!(habit.frequency.label(), "Every Monday");
	assert_eq!(habit.frequency.fraction(), (1, 7));
}

#[test]
fn a_times_per_day_goal_needs_every_repetition() {
	let mut habit = habit(Frequency::TimesPerDay { times: 3 });
	habit.marks.insert(ago(1), Mark::Reps(1));
	habit.marks.insert(ago(0), Mark::Yes);
	let computed = habit.compute(today());
	assert_eq!(computed.status(ago(1)), Status::Partial(1));
	assert!(!computed.status(ago(1)).completed());
	assert_eq!(computed.status(ago(0)), Status::Yes);
	assert_eq!(computed.total(), 1.0, "only the finished day counts");
	// A third of a day earns a third of the credit.
	let third = compute_score(1.0, 0.0, 1.0 / 3.0);
	assert!((computed.score(ago(1)) - third).abs() < EPSILON);
}

#[test]
fn clicking_cycles_through_loops_states() {
	let mut plain = habit(Frequency::DAILY);
	assert_eq!(plain.toggled(Status::Unknown), Some(Mark::Yes));
	assert_eq!(plain.toggled(Status::Auto), Some(Mark::Yes));
	assert_eq!(plain.toggled(Status::Yes), Some(Mark::No));
	assert_eq!(plain.toggled(Status::No), Some(Mark::Yes));

	plain.skip_days = true;
	assert_eq!(plain.toggled(Status::Yes), Some(Mark::Skip));
	assert_eq!(plain.toggled(Status::Skip), Some(Mark::No));

	plain.question_marks = true;
	assert_eq!(plain.toggled(Status::No), None, "back to no data");
	assert_eq!(plain.toggled(Status::Unknown), Some(Mark::Yes));
}

#[test]
fn clicking_a_times_per_day_goal_counts_up_to_done() {
	let habit = habit(Frequency::TimesPerDay { times: 3 });
	assert_eq!(habit.toggled(Status::Unknown), Some(Mark::Reps(1)));
	assert_eq!(habit.toggled(Status::Partial(1)), Some(Mark::Reps(2)));
	assert_eq!(habit.toggled(Status::Partial(2)), Some(Mark::Reps(3)));
	assert_eq!(habit.toggled(Status::Yes), Some(Mark::No));
}

#[test]
fn calendar_occurrences_add_and_remove_repetitions() {
	let mut habit = habit(Frequency::TimesPerDay { times: 2 });
	habit.add_rep(today());
	assert_eq!(habit.marks[&today()], Mark::Reps(1));
	habit.add_rep(today());
	assert_eq!(habit.compute(today()).status(today()), Status::Yes);
	habit.remove_rep(today());
	assert_eq!(habit.marks[&today()], Mark::Reps(1));
	habit.remove_rep(today());
	assert!(!habit.marks.contains_key(&today()));
}

#[test]
fn streaks_are_runs_of_completed_days_with_the_best_newest_first() {
	let mut habit = habit(Frequency::DAILY);
	check(&mut habit, 0, 2);
	check(&mut habit, 3, 8);
	check(&mut habit, 9, 10);
	habit.marks.insert(ago(11), Mark::Skip);
	let best = habit.compute(today()).best_streaks(2);
	assert_eq!(best.len(), 2);
	assert_eq!((best[0].start, best[0].end), (ago(1), ago(0)));
	assert_eq!((best[1].start, best[1].end), (ago(7), ago(3)));
}

#[test]
fn periods_group_and_keep_gaps() {
	let mut habit = habit(Frequency::DAILY);
	habit.marks.insert(ago(0), Mark::Yes);
	habit.marks.insert(ago(1), Mark::Yes);
	habit.marks.insert(ago(15), Mark::Yes);
	let computed = habit.compute(today());
	let weeks = history_series(&computed, Bucket::Week, Weekday::Mon, today());
	let counts: Vec<f64> = weeks.iter().map(|(_, count)| *count).collect();
	assert_eq!(counts, [2.0, 0.0, 1.0]);
	assert_eq!(weeks[0].0, NaiveDate::from_ymd_opt(2015, 1, 19).unwrap());
	assert_eq!(
		Bucket::Quarter.start(today(), Weekday::Mon),
		NaiveDate::from_ymd_opt(2015, 1, 1).unwrap()
	);
}

#[test]
fn weekday_frequency_counts_each_month() {
	let mut habit = habit(Frequency::DAILY);
	habit.marks.insert(today(), Mark::Yes); // a Sunday
	habit.marks.insert(ago(7), Mark::Yes);
	let months = weekday_frequency(&habit.compute(today()));
	let month = NaiveDate::from_ymd_opt(2015, 1, 1).unwrap();
	assert_eq!(months[&month][6], 2.0);
	assert_eq!(
		weekdays_in_month(month)[3],
		5,
		"January 2015 has 5 Thursdays"
	);
}

#[test]
fn extra_times_on_a_yes_habit_are_noted_but_count_the_same() {
	let mut once = habit(Frequency::DAILY);
	let mut thrice = habit(Frequency::DAILY);
	once.marks.insert(ago(1), Mark::Yes);
	thrice.marks.insert(ago(1), Mark::Reps(3));
	assert_eq!(thrice.times_on(ago(1)), 3);
	assert_eq!(once.times_on(ago(1)), 1);
	let (once, thrice) = (once.compute(today()), thrice.compute(today()));
	assert_eq!(thrice.status(ago(1)), Status::Yes);
	assert_eq!(once.score(today()), thrice.score(today()));
	assert_eq!(once.total(), thrice.total());
	assert_eq!(once.best_streaks(1), thrice.best_streaks(1));
}

fn abstain(days_old: i64) -> Habit {
	let mut habit = Habit::new("n", "Smoke");
	habit.kind = Kind::No;
	habit.created = Some(ago(days_old));
	habit
}

#[test]
fn a_no_habit_succeeds_on_every_day_it_is_not_done() {
	let mut habit = abstain(19);
	let computed = habit.compute(today());
	assert_eq!(computed.status(today()), Status::Clean);
	assert_eq!(computed.total(), 20.0);
	// The same climb a perfect daily habit makes.
	assert!((computed.score(today()) - 0.655747).abs() < EPSILON);
	assert_eq!(computed.best_streaks(1)[0].length(), 20);

	habit.marks.insert(ago(5), Mark::Reps(2));
	let computed = habit.compute(today());
	assert_eq!(computed.status(ago(5)), Status::Slipped(2));
	assert!(
		computed.score(ago(5)) < computed.score(ago(6)),
		"doing it hurts"
	);
	assert_eq!(computed.total(), 19.0);
	assert_eq!(computed.best_streaks(1)[0].start, ago(19));
	assert_eq!(computed.best_streaks(1)[0].end, ago(6));
}

#[test]
fn clicking_a_no_habit_records_doing_it_and_back() {
	let mut habit = abstain(3);
	assert_eq!(habit.toggled(Status::Clean), Some(Mark::Reps(1)));
	assert_eq!(habit.toggled(Status::Slipped(1)), None, "clean again");
	habit.skip_days = true;
	assert_eq!(habit.toggled(Status::Slipped(1)), Some(Mark::Skip));
	assert_eq!(habit.toggled(Status::Skip), None);
}

#[test]
fn a_no_habit_with_question_marks_only_trusts_days_said_to_be_clean() {
	let mut habit = abstain(3);
	habit.question_marks = true;
	assert_eq!(habit.compute(today()).status(ago(1)), Status::Unknown);
	assert_eq!(habit.toggled(Status::Unknown), Some(Mark::No));
	habit.toggle(ago(1), Status::Unknown);
	let computed = habit.compute(today());
	assert_eq!(computed.status(ago(1)), Status::Clean);
	assert_eq!(computed.total(), 1.0);
}

#[test]
fn amounts_read_cleanly() {
	assert_eq!(format_amount(2.5), "2.5");
	assert_eq!(format_amount(10.0), "10");
	assert_eq!(format_amount(0.25), "0.25");
	assert_eq!(format_amount(0.0), "0");
}

#[test]
fn labels_use_loops_words() {
	let interval = |times, days| Frequency::Interval { times, days };
	assert_eq!(interval(1, 1).label(), "Every day");
	assert_eq!(interval(7, 7).label(), "Every day");
	assert_eq!(interval(1, 7).label(), "Every week");
	assert_eq!(interval(1, 3).label(), "Every 3 days");
	assert_eq!(interval(2, 7).label(), "2 times per week");
	assert_eq!(interval(10, 30).label(), "10 times per month");
	assert_eq!(interval(3, 8).label(), "3 times in 8 days");
	assert_eq!(
		Frequency::TimesPerDay { times: 2 }.label(),
		"2 times per day"
	);
	let mut days = [false; 7];
	days[0] = true;
	days[2] = true;
	assert_eq!(Frequency::Weekdays { days }.label(), "Every Mon, Wed");
}

#[test]
fn sorting_matches_the_chosen_key_and_reverses_on_a_second_choice() {
	let mut library = Library::default();
	for (id, color, days) in [("b", 5, 10), ("a", 9, 0), ("c", 1, 20)] {
		let mut habit = Habit::new(id, id);
		habit.color = color;
		check(&mut habit, 0, days);
		library.habits.push(habit);
	}
	let computed: BTreeMap<String, Computed> = library
		.habits
		.iter()
		.map(|habit| (habit.id.clone(), habit.compute(today())))
		.collect();
	let order = |library: &Library| -> Vec<String> {
		library
			.visible(&|id| computed.get(id), today())
			.iter()
			.map(|habit| habit.id.clone())
			.collect()
	};
	assert_eq!(order(&library), ["b", "a", "c"], "manual keeps its order");
	library.choose_sort(SortKey::Name);
	assert_eq!(order(&library), ["a", "b", "c"]);
	library.choose_sort(SortKey::Name);
	assert_eq!(order(&library), ["c", "b", "a"]);
	library.choose_sort(SortKey::Color);
	assert_eq!(order(&library), ["c", "b", "a"]);
	library.choose_sort(SortKey::Score);
	assert_eq!(order(&library), ["c", "b", "a"]);
	library.choose_sort(SortKey::Status);
	assert_eq!(order(&library).last().unwrap(), "a", "not done today");
	library.choose_sort(SortKey::Manual);
	library.move_habit("c", "b");
	assert_eq!(order(&library), ["c", "b", "a"]);
}

#[test]
fn resisting_a_no_habit_is_recorded_without_changing_the_score() {
	let today = today();
	let mut plain = Habit::new("a", "Smoke");
	plain.kind = Kind::No;
	plain.created = Some(today - Duration::days(10));
	let mut resisted = plain.clone();
	resisted.set_resisted(today, 2);
	assert_eq!(resisted.resisted_on(today), 2);
	let (plain, resisted) = (plain.compute(today), resisted.compute(today));
	assert_eq!(resisted.status(today), Status::Clean);
	assert_eq!(resisted.score(today), plain.score(today));
	assert_eq!(resisted.total(), plain.total());
}

#[test]
fn resisting_says_a_day_was_clean_even_where_nothing_else_is_known() {
	let today = today();
	let mut habit = Habit::new("a", "Smoke");
	habit.kind = Kind::No;
	habit.question_marks = true;
	habit.created = Some(today);
	let yesterday = today - Duration::days(1);
	assert_eq!(habit.compute(today).status(yesterday), Status::Unknown);
	habit.set_resisted(yesterday, 1);
	assert_eq!(habit.compute(today).status(yesterday), Status::Clean);
	assert_eq!(habit.compute(today).first_day(), yesterday);
	habit.set_resisted(yesterday, 0);
	assert!(habit.resisted.is_empty());
	assert_eq!(habit.compute(today).status(yesterday), Status::Unknown);
}

#[test]
fn a_slip_and_a_resisted_count_do_not_overwrite_each_other() {
	let today = today();
	let mut habit = Habit::new("a", "Smoke");
	habit.kind = Kind::No;
	habit.set_resisted(today, 3);
	habit.marks.insert(today, Mark::Reps(1));
	assert_eq!(habit.compute(today).status(today), Status::Slipped(1));
	assert_eq!(habit.resisted_on(today), 3);
	habit.marks.remove(&today);
	assert_eq!(habit.compute(today).status(today), Status::Clean);
	assert_eq!(habit.resisted_on(today), 3);
}

fn sectioned() -> Library {
	let mut library = Library::default();
	for (id, section) in [
		("a", None),
		("b", Some("x")),
		("c", Some("y")),
		("d", Some("x")),
		("e", None),
		("f", Some("gone")),
	] {
		let mut habit = Habit::new(id, id);
		habit.section = section.map(str::to_owned);
		library.habits.push(habit);
	}
	for id in ["y", "x", "empty"] {
		library.sections.push(Section {
			id: id.to_owned(),
			name: id.to_owned(),
			collapsed: false,
		});
	}
	library
}

fn layout(library: &Library) -> Vec<(Option<String>, Vec<String>)> {
	library
		.grouped(library.habits.iter().collect())
		.into_iter()
		.map(|(section, habits)| {
			(
				section.map(|section| section.id.clone()),
				habits.iter().map(|habit| habit.id.clone()).collect(),
			)
		})
		.collect()
}

fn group(id: Option<&str>, habits: &[&str]) -> (Option<String>, Vec<String>) {
	(
		id.map(str::to_owned),
		habits.iter().map(|habit| (*habit).to_owned()).collect(),
	)
}

#[test]
fn habits_are_grouped_in_section_order_with_the_rest_first() {
	assert_eq!(
		layout(&sectioned()),
		[
			group(None, &["a", "e", "f"]),
			group(Some("y"), &["c"]),
			group(Some("x"), &["b", "d"]),
			group(Some("empty"), &[]),
		]
	);
}

#[test]
fn a_section_with_every_habit_filtered_out_is_left_out() {
	let library = sectioned();
	let visible = library.habits.iter().filter(|habit| habit.id != "c");
	let groups = library.grouped(visible.collect());
	let names: Vec<_> = groups
		.iter()
		.map(|(section, _)| section.map(|section| section.id.as_str()))
		.collect();
	assert_eq!(names, [None, Some("x"), Some("empty")]);
}

#[test]
fn moving_a_habit_onto_another_takes_it_into_that_section() {
	let mut library = sectioned();
	library.move_habit("a", "c");
	assert_eq!(library.habit("a").unwrap().section.as_deref(), Some("y"));
	library.move_habit("a", "e");
	assert_eq!(library.habit("a").unwrap().section, None);
}

#[test]
fn moving_a_habit_to_a_section_puts_it_at_the_top() {
	let mut library = sectioned();
	library.move_to_section("a", "x");
	assert_eq!(layout(&library)[2], group(Some("x"), &["a", "b", "d"]),);
	library.move_to_section("d", "x");
	assert_eq!(layout(&library)[2], group(Some("x"), &["d", "a", "b"]),);
	library.move_to_section("b", "empty");
	assert_eq!(layout(&library)[3], group(Some("empty"), &["b"]));
}

#[test]
fn deleting_a_section_keeps_its_habits() {
	let mut library = sectioned();
	library.remove_section("x");
	assert_eq!(library.habits.len(), 6);
	assert_eq!(library.habit("b").unwrap().section, None);
	assert_eq!(library.sections.len(), 2);
}

#[test]
fn sections_shift_within_the_list_and_stop_at_its_ends() {
	let mut library = sectioned();
	let order = |library: &Library| -> Vec<String> {
		library.sections.iter().map(|s| s.id.clone()).collect()
	};
	library.shift_section("y", true);
	assert_eq!(order(&library), ["y", "x", "empty"]);
	library.shift_section("y", false);
	assert_eq!(order(&library), ["x", "y", "empty"]);
	library.shift_section("empty", false);
	assert_eq!(order(&library), ["x", "y", "empty"]);
}

#[test]
fn a_file_from_before_sections_still_loads() {
	let json = r#"{"habits":[{"id":"a","name":"Run"}]}"#;
	let library: Library = serde_json::from_str(json).unwrap();
	assert!(library.sections.is_empty());
	assert_eq!(library.habits[0].section, None);
	assert!(library.habits[0].resisted.is_empty());
}

#[test]
fn archived_and_completed_habits_can_be_hidden() {
	let mut library = Library::default();
	let mut archived = Habit::new("archived", "Archived");
	archived.archived = true;
	let mut done = Habit::new("done", "Done");
	done.marks.insert(today(), Mark::Yes);
	library.habits = vec![archived, done, Habit::new("open", "Open")];
	let computed: BTreeMap<String, Computed> = library
		.habits
		.iter()
		.map(|habit| (habit.id.clone(), habit.compute(today())))
		.collect();
	let ids = |library: &Library| -> Vec<String> {
		library
			.visible(&|id| computed.get(id), today())
			.iter()
			.map(|habit| habit.id.clone())
			.collect()
	};
	assert_eq!(ids(&library), ["done", "open"]);
	library.hide_archived = false;
	library.hide_completed = true;
	assert_eq!(ids(&library), ["archived", "open"]);
}

#[test]
fn a_library_survives_saving_and_older_files_still_load() {
	let mut library = Library::default();
	let mut habit = habit(Frequency::Weekdays {
		days: [true, false, false, false, false, false, false],
	});
	habit.marks.insert(today(), Mark::Reps(2));
	habit.marks.insert(ago(1), Mark::Skip);
	library.habits.push(habit);
	let text = serde_json::to_string(&library).unwrap();
	assert_eq!(serde_json::from_str::<Library>(&text).unwrap(), library);

	let sparse: Library = serde_json::from_str(r#"{"habits":[{"id":"x","name":"Old"}]}"#).unwrap();
	assert!(sparse.hide_archived);
	assert_eq!(sparse.habits[0].color, DEFAULT_COLOR);
	assert_eq!(sparse.habits[0].frequency, Frequency::DAILY);
}

#[test]
fn the_crc_matches_the_standard_check_value() {
	assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn export_lays_files_out_as_loop_does() {
	let mut habit = habit(Frequency::DAILY);
	habit.name = "Read, a lot / daily".into();
	check(&mut habit, 0, 3);
	let bytes = export_archive(&[&habit], &[], today());
	let text = String::from_utf8_lossy(&bytes);
	assert!(bytes.starts_with(b"PK\x03\x04"));
	for name in [
		"Habits.csv",
		"001 Read a lot  daily/Scores.csv",
		"001 Read a lot  daily/Checkmarks.csv",
		"Scores.csv",
		"Checkmarks.csv",
	] {
		assert!(text.contains(name), "{name}");
	}
	assert!(
		text.contains("\"Read, a lot / daily\""),
		"commas are quoted"
	);
	assert!(text.contains("2015-01-25,YES_MANUAL"));
	assert!(text.contains("2015-01-25,0.1478"));
}

#[test]
fn a_day_entry_reads_back_what_was_saved_for_either_kind() {
	let day = today();
	for kind in [Kind::Yes, Kind::No] {
		let mut habit = Habit::new("h", "Run");
		habit.kind = kind;
		let entry = DayEntry {
			outcome: Outcome::Done,
			times: 2,
			resisted: if kind == Kind::No { 3 } else { 0 },
			value: Some(1.5),
		};
		habit.set_entry(day, entry);
		assert_eq!(habit.entry(day), entry);
		habit.set_entry(
			day,
			DayEntry {
				outcome: Outcome::NotDone,
				times: 0,
				resisted: 0,
				value: None,
			},
		);
		assert!(habit.marks.is_empty() && habit.values.is_empty());
		assert_eq!(habit.entry(day).outcome, Outcome::NotDone);
	}
}

#[test]
fn question_marks_keep_not_done_apart_from_no_answer() {
	let day = today();
	let mut habit = Habit::new("h", "Run");
	habit.question_marks = true;
	assert_eq!(habit.entry(day).outcome, Outcome::Unanswered);
	let mut entry = habit.entry(day);
	entry.outcome = Outcome::NotDone;
	habit.set_entry(day, entry);
	assert_eq!(habit.entry(day).outcome, Outcome::NotDone);
	entry.outcome = Outcome::Unanswered;
	habit.set_entry(day, entry);
	assert!(habit.marks.is_empty());
}

#[test]
fn a_value_never_changes_the_score_on_either_kind() {
	for kind in [Kind::Yes, Kind::No] {
		let mut plain = Habit::new("h", "Run");
		plain.kind = kind;
		plain.created = Some(ago(10));
		plain.marks.insert(ago(3), Mark::Reps(1));
		let mut measured = plain.clone();
		measured.measure = Some(Measure {
			unit: "miles".into(),
			target: Some(2.0),
			days: 1,
		});
		measured.set_value(ago(3), Some(5.0));
		measured.set_value(ago(1), Some(1.0));
		let (plain, measured) = (plain.compute(today()), measured.compute(today()));
		assert_eq!(plain.score(today()), measured.score(today()));
		assert_eq!(plain.status(ago(1)), measured.status(ago(1)));
		assert_eq!(plain.total(), measured.total());
	}
}

#[test]
fn a_target_reads_by_kind_and_period() {
	let mut measure = Measure {
		unit: "miles".into(),
		target: Some(2.5),
		days: 7,
	};
	assert_eq!(measure.label(Kind::Yes), "At least 2.5 miles per week");
	assert_eq!(measure.label(Kind::No), "At most 2.5 miles per week");
	measure.target = None;
	assert_eq!(measure.label(Kind::Yes), "Tracking miles");
	measure.unit.clear();
	assert_eq!(measure.label(Kind::No), "Tracking a value");
}

#[test]
fn values_add_up_over_the_targets_period_and_keep_gaps() {
	// 2015-01-25 is a Sunday, the last day of its week.
	let mut habit = Habit::new("h", "Run");
	habit.measure = Some(Measure {
		unit: "miles".into(),
		target: Some(10.0),
		days: 7,
	});
	habit.set_value(ago(0), Some(4.0));
	habit.set_value(ago(6), Some(6.0));
	habit.set_value(ago(14), Some(1.5));
	let series = value_series(&habit, Weekday::Mon, today());
	let week = NaiveDate::from_ymd_opt(2015, 1, 19).unwrap();
	assert_eq!(
		series,
		[
			(week, 10.0),
			(week - Duration::days(7), 0.0),
			(week - Duration::days(14), 1.5),
		]
	);
	assert!(value_series(&Habit::new("e", "E"), Weekday::Mon, today()).is_empty());
}

#[test]
fn a_value_before_any_other_record_is_still_reached() {
	let mut habit = Habit::new("h", "Run");
	habit.set_value(ago(5), Some(1.0));
	assert_eq!(habit.compute(today()).first_day(), ago(5));
}

#[test]
fn a_saved_habit_with_a_measure_reads_back_the_same() {
	let mut habit = Habit::new("h", "Run");
	habit.kind = Kind::No;
	habit.measure = Some(Measure {
		unit: "miles".into(),
		target: Some(2.0),
		days: 7,
	});
	habit.set_value(today(), Some(1.25));
	habit.set_resisted(today(), 2);
	habit.section = Some("s".into());
	let json = serde_json::to_string(&habit).unwrap();
	assert!(!json.contains("target_type") && !json.contains("\"unit\":\"\",\"target\":0"));
	assert_eq!(serde_json::from_str::<Habit>(&json).unwrap(), habit);
}

#[test]
fn export_carries_sections_targets_values_and_times_resisted() {
	let mut run = Habit::new("r", "Run");
	run.section = Some("s".into());
	run.measure = Some(Measure {
		unit: "miles".into(),
		target: Some(2.0),
		days: 7,
	});
	run.set_value(today(), Some(1.125));
	let mut smoke = Habit::new("n", "Smoke");
	smoke.kind = Kind::No;
	smoke.created = Some(today());
	smoke.set_resisted(today(), 4);
	let plain = Habit::new("p", "Plain");
	let sections = [Section {
		id: "s".into(),
		name: "Morning".into(),
		collapsed: false,
	}];
	let bytes = export_archive(&[&run, &smoke, &plain], &sections, today());
	let text = String::from_utf8_lossy(&bytes);
	assert!(text.contains("Position,Name,Type,Section,Unit,Target Type,Target Value,Target Days"));
	assert!(text.contains("001,Run,DID_IT,Morning,miles,AT_LEAST,2,7,"));
	assert!(text.contains("002,Smoke,AVOIDED_IT,,,,,,"));
	assert!(text.contains("Date,Status,Times,Resisted,Value"));
	assert!(text.contains("2015-01-25,UNKNOWN,0,0,1.125"), "{text}");
	assert!(text.contains("2015-01-25,CLEAN,0,4,"), "{text}");
	assert!(text.contains("Values.csv") && text.contains("Date,Run\n2015-01-25,1.125"));
	assert!(text.contains("Resisted.csv") && text.contains("Date,Smoke\n2015-01-25,4"));
}

#[test]
fn export_leaves_out_values_and_resisted_when_there_are_none() {
	let plain = Habit::new("p", "Plain");
	let bytes = export_archive(&[&plain], &[], today());
	let text = String::from_utf8_lossy(&bytes);
	assert!(!text.contains("Values.csv") && !text.contains("Resisted.csv"));
}

#[test]
fn a_habit_saved_before_icons_existed_keeps_symbols() {
	let habit: Habit = serde_json::from_str(r#"{"id":"h","name":"Read"}"#).unwrap();
	assert_eq!(habit.icons, Icons::Symbols);
}

#[test]
fn log_times_read_as_typed() {
	let t = |h, m| NaiveTime::from_hms_opt(h, m, 0);
	for (text, time) in [
		("20:05", t(20, 5)),
		("8:05pm", t(20, 5)),
		("8.05p", t(20, 5)),
		("8:05 PM", t(20, 5)),
		("11p", t(23, 0)),
		("2pm", t(14, 0)),
		("12a", t(0, 0)),
		("12:30p", t(12, 30)),
		("805p", t(20, 5)),
		("9", t(9, 0)),
		("13p", None),
		("8:5", None),
		("noon", None),
		("", None),
	] {
		assert_eq!(parse_log_time(text), time, "{text}");
	}
	assert_eq!(parse_log_amount("12m"), Some(12.0));
	assert_eq!(parse_log_amount("2.5 mins"), Some(2.5));
	assert_eq!(parse_log_amount("-3"), None);
	assert_eq!(parse_log_amount("lots"), None);
}

#[test]
fn a_log_keeps_its_entries() {
	let day = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
	let mut habit: Habit = serde_json::from_str(
		r#"{"id":"h","name":"Smoke","kind":"no","marks":{"2026-11-05":{"reps":2}},
                "log":{"2026-11-05":{"happened":[{"at":"20:05:00"}]}}}"#,
	)
	.unwrap();
	let at = NaiveTime::from_hms_opt(20, 5, 0);
	assert_eq!(
		habit.happened_log_on(day),
		vec![LogEntry::default(), LogEntry::new(at, None)],
		"the count from before is kept, untimed"
	);
	let late = LogEntry::new(NaiveTime::from_hms_opt(23, 0, 0), Some(12.0));
	habit.set_log(day, &[late.clone(), LogEntry::new(at, Some(6.0))], &[]);
	let back: Habit = serde_json::from_str(&serde_json::to_string(&habit).unwrap()).unwrap();
	let logged = back.happened_log_on(day);
	let without_ids = |entries: &[LogEntry]| {
		entries
			.iter()
			.map(|entry| LogEntry {
				id: String::new(),
				..entry.clone()
			})
			.collect::<Vec<_>>()
	};
	assert_eq!(without_ids(&logged), [LogEntry::new(at, Some(6.0)), late]);
	// Each entry logged is given its own ID, and keeps it when it changes.
	assert!(logged.iter().all(|entry| !entry.id.is_empty()));
	assert_ne!(logged[0].id, logged[1].id);
	let mut edited = logged.clone();
	edited[0].note = "after dinner".into();
	habit.set_log(day, &edited, &[]);
	assert_eq!(habit.happened_log_on(day), edited);
}

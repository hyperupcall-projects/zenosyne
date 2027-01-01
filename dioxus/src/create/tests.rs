use super::*;

#[test]
fn event_review_renders_live_date_tiles_and_counted_footer_actions() {
	fn app() -> Element {
		let event = |title: &str, date: &str, start: Option<&str>| {
			found_draft(
				zenosyne_core::ai_input::events::Found {
					title: title.into(),
					date: Some(date.into()),
					end_date: None,
					start_time: start.map(str::to_owned),
					end_time: None,
					description: None,
					location: None,
				},
				"text",
			)
			.unwrap()
		};
		let proposals = vec![
			event("Old title", "2026-12-16", Some("13:00")),
			event("Conference", "2026-12-18", None),
		];
		rsx! {
			EventReview { proposals, current: 0, edited: event("New title", "2026-12-17", Some("14:00")),
				time_format: TimeFormat::TwentyFourHour, disabled: false, on_select: |_| {}, on_remove: |_| {}, }
			CreateActions { batch_count: Some(2), busy: false, adding_all: false, disabled: false, on_view: |_| {}, on_batch: |_| {}, on_cancel: |_| {} }
		}
	}
	let mut dom = VirtualDom::new(app);
	dom.rebuild_in_place();
	let html = dioxus_ssr::render(&dom);
	for label in [
		">Dec<",
		">17<",
		">18<",
		">14:00<",
		">All day<",
		"Remove New title",
		"aria-pressed=\"true\"",
	] {
		assert!(html.contains(label), "missing {label}");
	}
	assert!(!html.contains("Old title"));
	let divider = html.find("ai-review-divider").unwrap();
	let footer = html.find("create-actions").unwrap();
	let cancel = html.find(">Cancel<").unwrap();
	let batch = html.find(">Add all (2)<").unwrap();
	let add = html.find(">Add<").unwrap();
	assert!(divider < footer && footer < batch && batch < cancel && cancel < add);
}

#[test]
fn a_new_event_starts_at_the_next_hour_today_and_at_nine_otherwise() {
	let today = NaiveDate::from_ymd_opt(2026, 11, 4).unwrap();
	let other = today.succ_opt().unwrap();
	assert_eq!(
		default_times(today, today, 13),
		("14:00".into(), "15:00".into())
	);
	assert_eq!(
		default_times(other, today, 13),
		("09:00".into(), "10:00".into())
	);
	// Late at night it still ends on the same day.
	assert_eq!(
		default_times(today, today, 23),
		("22:00".into(), "23:00".into())
	);
}

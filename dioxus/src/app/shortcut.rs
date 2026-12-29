//! The launcher's shortcuts: holding Zenosyne's icon offers New event, New
//! task, New time block and Record workout. The notification of a recording is
//! one more. `android/kotlin/dev/kofler/zenosyne/shortcuts` records which one
//! was picked, then brings the app forward, and this opens the creation sheet
//! on that tab, or the Fitness Tracker.

use dioxus::prelude::*;
use serde::Deserialize;

use super::navigation::{Navigation, Panels, Selection};
use super::{DayNav, Page, PendingOpen, Session};
use crate::back::Steps;
use crate::{ai_input::Capture, create::Kind, fitness};
use chrono::NaiveDate;

/// Written by `ShortcutActivity` in `Context.getFilesDir()`.
const REQUEST_FILE: &str = "create-shortcut";

/// How long after the tap the sheet is still wanted. Beyond this, the request
/// is from an app start that never reached the screen.
const FRESH_MILLIS: u128 = 30_000;

#[derive(Deserialize)]
struct Request {
	kind: String,
	at: u128,
	day: Option<NaiveDate>,
	id: Option<String>,
	calendar: Option<String>,
}

/// What a shortcut opens.
#[derive(PartialEq, Eq, Debug)]
enum Target {
	Create(Kind),
	Fitness(fitness::Start),
	Day {
		day: NaiveDate,
		event: Option<(String, String)>,
	},
}

/// What a request written at `now` asks for, when it is fresh and known.
fn parse(text: &str, now: u128) -> Option<Target> {
	let request: Request = serde_json::from_str(text).ok()?;
	if now.saturating_sub(request.at) >= FRESH_MILLIS {
		return None;
	}
	match request.kind.as_str() {
		"event" => Some(Target::Create(Kind::Event)),
		"task" => Some(Target::Create(Kind::Task)),
		"block" => Some(Target::Create(Kind::Block)),
		"workout" => Some(Target::Fitness(fitness::Start::Record)),
		"fitness" => Some(Target::Fitness(fitness::Start::Recording)),
		"widget-day" => Some(Target::Day {
			day: request.day?,
			event: None,
		}),
		"widget-event" => Some(Target::Day {
			day: request.day?,
			event: Some((request.id?, request.calendar?)),
		}),
		_ => None,
	}
}

/// Whether a shortcut was just picked, and which. Consumes the request.
fn take_request() -> Option<Target> {
	// Android's launcher setup points HOME to the activity's filesDir.
	let path = std::path::PathBuf::from(std::env::var_os("HOME")?).join(REQUEST_FILE);
	let claimed = path.with_extension("claimed");
	std::fs::rename(&path, &claimed).ok()?;
	let text = std::fs::read_to_string(&claimed);
	let _ = std::fs::remove_file(&claimed);
	let text = text.ok()?;
	let now = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.ok()?
		.as_millis();
	parse(&text, now)
}

#[component]
pub(super) fn LauncherShortcuts() -> Element {
	let Panels {
		mut show_create,
		mut create_capture,
		mut create_kind,
		mut create_started,
		mut create_range,
		..
	} = use_context::<Panels>();
	let mut navigation = use_context::<Navigation>();
	let Session { config, .. } = use_context::<Session>();
	let Selection { selected_block, .. } = use_context::<Selection>();
	let steps = use_context::<Steps>();
	let day_nav = DayNav {
		current_day: navigation.current_day,
		selected_block,
		scrolled: navigation.scrolled,
		follow_today: navigation.follow_today,
		pending_open: navigation.pending_open,
	};
	let fitness::Opening(mut fitness_start) = use_context();
	use_future(move || {
		let steps = steps.clone();
		async move {
			// As for shares: Android can bring an already-focused window to the
			// front without a focus event, so also check while visible.
			let mut watcher = document::eval(
				r#"
const check = () => {
    if (document.visibilityState === 'visible') dioxus.send(true);
};
document.addEventListener('visibilitychange', check);
window.addEventListener('focus', check);
setInterval(check, 1000);
check();
await new Promise(() => {});
"#,
			);
			while watcher.recv::<bool>().await.is_ok() {
				let kind = match take_request() {
					Some(Target::Create(kind)) => kind,
					Some(Target::Fitness(start)) => {
						fitness_start.set(Some(start));
						show_create.set(false);
						navigation.select_page(Page::Fitness);
						continue;
					}
					Some(Target::Day { day, event }) => {
						if !steps.clear().await {
							continue;
						}
						navigation.select_page(Page::Do);
						day_nav.show(day, day == crate::day::today(&config.peek().calendar));
						if let Some((id, calendar)) = event {
							navigation
								.pending_open
								.set(Some(PendingOpen::Widget { id, calendar }));
						}
						continue;
					}
					None => continue,
				};
				create_capture.set(Capture::Manual);
				create_range.set(None);
				create_started.set(false);
				create_kind.set(Some(kind));
				show_create.set(true);
			}
		}
	});
	rsx! {}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_fresh_request_opens_its_tab() {
		let at = 1_000_000;
		for (name, kind) in [
			("event", Target::Create(Kind::Event)),
			("task", Target::Create(Kind::Task)),
			("block", Target::Create(Kind::Block)),
			("workout", Target::Fitness(fitness::Start::Record)),
			("fitness", Target::Fitness(fitness::Start::Recording)),
		] {
			let text = format!(r#"{{"kind":"{name}","at":{at}}}"#);
			assert_eq!(parse(&text, at + 500), Some(kind));
		}
	}

	#[test]
	fn a_widget_tap_carries_the_day_and_exact_event_identity() {
		assert_eq!(
			parse(
				r#"{"kind":"widget-event","at":1000000,"day":"2026-10-26","id":"meeting","calendar":"work"}"#,
				1_000_100
			),
			Some(Target::Day {
				day: NaiveDate::from_ymd_opt(2026, 10, 26).unwrap(),
				event: Some(("meeting".into(), "work".into())),
			}),
		);
		assert_eq!(
			parse(
				r#"{"kind":"widget-event","at":1000000,"day":"2026-10-26","id":"meeting"}"#,
				1_000_100
			),
			None
		);
	}

	#[test]
	fn a_stale_or_unknown_request_is_ignored() {
		let at = 1_000_000;
		assert_eq!(
			parse(r#"{"kind":"event","at":1000000}"#, at + FRESH_MILLIS),
			None
		);
		assert_eq!(parse(r#"{"kind":"sleep","at":1000000}"#, at), None);
		assert_eq!(parse("event", at), None);
	}
}

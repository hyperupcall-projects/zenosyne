//! The app's part of the menu that holding the power button shows. Android
//! draws that menu itself, from what is published here, and says what was
//! chosen from it. See `core/src/tilt_menu.rs`.

use super::*;
use crate::back::Steps;
use std::path::Path;
use zenosyne_core::quick_menu::Choice;
use zenosyne_core::tilt_menu;

/// Read by `TiltMenu.kt` in `Context.getFilesDir()`.
const MENU_FILE: &str = "tilt-menu.json";
/// Written by `Assist.kt` there.
const CHOICE_FILE: &str = "assist-choice";

/// How long after it was chosen something is still wanted. Beyond this, it is
/// from an app start that never reached the screen.
const FRESH_MILLIS: u128 = 30_000;

/// Hands the menu to the phone whenever it changes, also when another device
/// changed it.
#[component]
pub(super) fn Publisher() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let menu = use_memo(move || {
		config.with(|config| {
			let animate = config.appearance.animations;
			tilt_menu::snapshot(&config.mobile.power_menu, &config.calendar, animate)
		})
	});
	use_effect(move || {
		if let Some(directory) = directory()
			&& let Err(error) = publish(&directory, &menu.read())
		{
			log::warn!("Could not write the power button's menu: {error}");
		}
	});
	rsx! {}
}

fn publish(directory: &Path, menu: &tilt_menu::Snapshot) -> std::io::Result<()> {
	use zenosyne_core::fsutil::{Kind, write_atomic};
	let path = directory.join(MENU_FILE);
	let text = serde_json::to_vec(menu)?;
	if std::fs::read(&path).is_ok_and(|written| written == text) {
		return Ok(());
	}
	write_atomic(&path, &text, Kind::Private)
}

/// Where Android and the app leave each other these files. Nowhere else has
/// the menu.
fn directory() -> Option<std::path::PathBuf> {
	// Android's launcher setup points HOME to the activity's filesDir.
	cfg!(target_os = "android")
		.then(|| std::env::var_os("HOME"))
		.flatten()
		.map(Into::into)
}

#[derive(serde::Deserialize)]
struct Request {
	choice: String,
	at: u128,
}

/// What a request written at `now` asks for, when it is fresh and known.
fn parse(text: &str, now: u128) -> Option<Choice> {
	let request: Request = serde_json::from_str(text).ok()?;
	let fresh = now.saturating_sub(request.at) < FRESH_MILLIS;
	fresh.then(|| tilt_menu::chosen(&request.choice)).flatten()
}

/// What was just chosen, if anything was. Consumes the request.
fn take_choice(directory: &Path) -> Option<Choice> {
	let path = directory.join(CHOICE_FILE);
	let text = std::fs::read_to_string(&path).ok()?;
	let _ = std::fs::remove_file(&path);
	let now = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.ok()?
		.as_millis();
	parse(&text, now)
}

/// Opens what is chosen from the menu, closing whatever was open over the page.
#[component]
pub(super) fn Choices() -> Element {
	let choose = quick_menu::use_choose();
	let steps = try_use_context::<Steps>();
	let news = use_coroutine(move |mut news: UnboundedReceiver<()>| {
		let steps = steps.clone();
		async move {
			// One may be waiting from before the app had started.
			loop {
				if let Some(choice) = directory().and_then(|directory| take_choice(&directory)) {
					let cleared = match &steps {
						Some(steps) => steps.clear().await,
						None => true,
					};
					if cleared {
						choose.call(choice);
					}
				}
				if news.recv().await.is_err() {
					break;
				}
			}
		}
	});
	use_hook(move || {
		let news = news.tx();
		let tell: Tell = Box::new(move || {
			let _ = news.unbounded_send(());
		});
		*TELL.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(tell);
	});
	rsx! {}
}

type Tell = Box<dyn Fn() + Send>;

/// Passes the news on from Android's thread.
static TELL: std::sync::Mutex<Option<Tell>> = std::sync::Mutex::new(None);

/// `Assist.nativeChosen`: something was chosen while the app was running.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_zenosyne_assist_Assist_nativeChosen<'local>(
	_env: ::jni::EnvUnowned<'local>,
	_assist: ::jni::objects::JObject<'local>,
) {
	let tell = TELL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
	if let Some(tell) = tell.as_ref() {
		tell();
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use zenosyne_core::config::Config;
	use zenosyne_core::quick_menu::{Page, QuickAction};

	#[test]
	fn a_fresh_choice_is_taken_once() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join(CHOICE_FILE);
		assert_eq!(take_choice(directory.path()), None);
		let now = std::time::SystemTime::now()
			.duration_since(std::time::UNIX_EPOCH)
			.unwrap()
			.as_millis();
		std::fs::write(&path, format!(r#"{{"choice":"food","at":{now}}}"#)).unwrap();
		let food = Some(Choice::Open(Page::Food));
		assert_eq!(take_choice(directory.path()), food);
		assert_eq!(take_choice(directory.path()), None);
		assert!(!path.exists());
	}

	#[test]
	fn a_stale_or_unknown_choice_is_ignored() {
		let at = 1_000_000;
		let voice = r#"{"choice":"voice","at":1000000}"#;
		assert_eq!(
			parse(voice, at + 500),
			Some(Choice::Add(QuickAction::Voice))
		);
		assert_eq!(parse(voice, at + FRESH_MILLIS), None);
		assert_eq!(parse(r#"{"choice":"hologram","at":1000000}"#, at), None);
		assert_eq!(parse("food", at), None);
	}

	/// The names `TiltMenu.kt` reads the menu by.
	#[test]
	fn the_menu_is_written_as_android_reads_it() {
		let directory = tempfile::tempdir().unwrap();
		let config = Config::default();
		let menu = tilt_menu::snapshot(&config.mobile.power_menu, &config.calendar, true);
		publish(directory.path(), &menu).unwrap();
		publish(directory.path(), &menu).unwrap();
		let text = std::fs::read(directory.path().join(MENU_FILE)).unwrap();
		let json: serde_json::Value = serde_json::from_slice(&text).unwrap();
		assert_eq!(json["on"], true);
		assert!(json.get("wait").is_none());
		assert_eq!(json["tilt"], 1.0);
		assert_eq!(json["hold"], 700);
		assert_eq!(json["animate"], true);
		assert_eq!(json["panel"]["radius"], zenosyne_core::theme::RADIUS_CARD);
		assert_eq!(
			json["button"]["radius"],
			zenosyne_core::theme::RADIUS_CONTROL
		);
		let buttons = json["buttons"].as_array().unwrap();
		assert_eq!(buttons.len(), tilt_menu::BUTTONS);
		let food = &buttons[0];
		assert_eq!(food["choice"], "food");
		assert_eq!(food["name"], "Food");
		assert_eq!(food["label"], "Food Tracker");
		assert_eq!(
			(&food["corner"], &food["side"]),
			(&0.0.into(), &24.0.into())
		);
		for layer in food["layers"].as_array().unwrap() {
			for key in ["path", "light", "dark"] {
				assert!(layer[key].is_string(), "{layer}");
			}
			assert!(layer.get("width").is_none_or(|width| width.is_number()));
		}
	}
}

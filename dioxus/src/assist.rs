//! Opening Zenosyne by holding the power button.
//!
//! Android lets the digital assistant own that gesture, so
//! `android/kotlin/dev/kofler/zenosyne/assist` makes Zenosyne one when the
//! user turns it on here. When the phone is locked, that Kotlin shows today's
//! schedule read-only. When it is unlocked, it opens the app as a quick look:
//! the whole app, under a bar that dismisses it, until anything else is
//! touched, which keeps the app open as usual.

// Dioxus's prelude re-exports an older JNI; use our direct dependency.
#[cfg(target_os = "android")]
use ::jni;
use dioxus::prelude::*;
#[cfg(target_os = "android")]
use serde::Deserialize;

/// What Android says about the power-button shortcut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(target_os = "android", derive(Deserialize))]
#[cfg_attr(target_os = "android", serde(default))]
pub struct Status {
	/// Zenosyne offers itself as a digital assistant.
	pub enabled: bool,
	/// The user has picked it as the digital assistant.
	pub held: bool,
}

/// Whether this build can offer the shortcut at all.
pub const SUPPORTED: bool = cfg!(target_os = "android");

#[cfg(target_os = "android")]
fn request(op: &str) -> Result<Status, String> {
	use jni::{
		JValue, jni_sig, jni_str,
		objects::{JClass, JObject, JString},
	};

	let context = ndk_context::android_context();
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	let text = vm
		.attach_current_thread(|env| -> jni::errors::Result<String> {
			// Borrow the runtime-owned global context without taking ownership.
			let raw_activity = context.context().cast();
			let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
			// The app's classes are not visible to this thread's class loader.
			let loader = env
				.call_method(
					&activity,
					jni_str!("getClassLoader"),
					jni_sig!("()Ljava/lang/ClassLoader;"),
					&[],
				)?
				.l()?;
			let name = env.new_string("dev.kofler.zenosyne.assist.Assist")?;
			let class = env
				.call_method(
					loader,
					jni_str!("loadClass"),
					jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
					&[JValue::Object(&name)],
				)?
				.l()?;
			let class = JClass::cast_local(env, class)?;
			let input = env.new_string(serde_json::json!({ "op": op }).to_string())?;
			let output = env
				.call_static_method(
					class,
					jni_str!("run"),
					jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"),
					&[JValue::Object(&activity), JValue::Object(&input)],
				)?
				.l()?;
			JString::cast_local(env, output)?.try_to_string(env)
		})
		.map_err(|error| format!("Android assistant settings: {error}"))?;
	let value: serde_json::Value =
		serde_json::from_str(&text).map_err(|error| error.to_string())?;
	if let Some(error) = value.get("error").and_then(serde_json::Value::as_str) {
		return Err(error.to_owned());
	}
	serde_json::from_value(value).map_err(|error| error.to_string())
}

#[cfg(not(target_os = "android"))]
fn request(_op: &str) -> Result<Status, String> {
	Ok(Status::default())
}

pub fn status() -> Status {
	request("status").unwrap_or_default()
}

/// Turns the shortcut on or off, then opens Android's digital assistant
/// page, since only the user can pick the assistant.
pub fn set_enabled(enabled: bool) -> Result<Status, String> {
	request(if enabled { "enable" } else { "disable" })
}

pub fn open_assistant_settings() -> Result<Status, String> {
	request("open_settings")
}

/// How long after the power button a quick look is still wanted. Beyond
/// this, the request is from an app start that never reached the screen.
#[cfg(target_os = "android")]
const PEEK_FRESH_MILLIS: u128 = 15_000;

/// Whether the power button just asked for a quick look. Consumes the request.
fn take_peek_request() -> bool {
	#[cfg(target_os = "android")]
	{
		// `prepare_android_storage` points HOME at `Context.getFilesDir()`.
		let Some(home) = std::env::var_os("HOME") else {
			return false;
		};
		let path = std::path::PathBuf::from(home).join("assist-peek");
		let Ok(text) = std::fs::read_to_string(&path) else {
			return false;
		};
		let _ = std::fs::remove_file(&path);
		let now = std::time::SystemTime::now()
			.duration_since(std::time::UNIX_EPOCH)
			.map(|elapsed| elapsed.as_millis())
			.unwrap_or_default();
		text.trim()
			.parse::<u128>()
			.is_ok_and(|at| now.saturating_sub(at) < PEEK_FRESH_MILLIS)
	}
	#[cfg(not(target_os = "android"))]
	false
}

/// Sends the app to the background, back to whatever was on screen before.
fn send_to_back() {
	#[cfg(target_os = "android")]
	{
		use jni::{JValue, jni_sig, jni_str, objects::JObject};

		let context = ndk_context::android_context();
		let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
		let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
			let raw_activity = context.context().cast();
			let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
			env.call_method(
				&activity,
				jni_str!("moveTaskToBack"),
				jni_sig!("(Z)Z"),
				&[JValue::Bool(true)],
			)?;
			Ok(())
		});
	}
}

/// Reports when the app comes into view or leaves it, and when the page is
/// touched anywhere but the quick look's bar.
const WATCH_SCRIPT: &str = r#"
if (window.__assistPeek) window.__assistPeek.abort();
const control = new AbortController();
window.__assistPeek = control;
const signal = control.signal;
const report = () => dioxus.send(document.visibilityState === 'visible' ? 'shown' : 'hidden');
document.addEventListener('visibilitychange', report, { signal });
window.addEventListener('focus', report, { signal });
document.addEventListener('pointerdown', (event) => {
    if (!document.documentElement.classList.contains('assist-peek')) return;
    if (event.target.closest('.assist-peek-bar')) return;
    dioxus.send('touched');
}, { signal, capture: true });
await new Promise(() => {});
"#;

/// The quick look: a bar over the app that dismisses it. Touching the app
/// anywhere else leaves it open as usual.
#[component]
pub fn Peek() -> Element {
	let mut active = use_signal(take_peek_request);
	use_future(move || async move {
		let mut eval = document::eval(WATCH_SCRIPT);
		while let Ok(message) = eval.recv::<String>().await {
			match message.as_str() {
				"shown" => {
					if take_peek_request() {
						active.set(true);
					}
				}
				// Whether dismissed or left another way, the next time the
				// app is opened normally it opens in full.
				"hidden" | "touched" => active.set(false),
				_ => {}
			}
		}
	});
	use_effect(move || {
		let method = if active() { "add" } else { "remove" };
		let _ = document::eval(&format!(
			"document.documentElement.classList.{method}('assist-peek');"
		));
	});
	let dismiss = move |_| {
		active.set(false);
		send_to_back();
	};
	rsx! {
		if active() {
			div {
				class: "assist-peek-bar",
				role: "button",
				aria_label: "Dismiss Zenosyne",
				onclick: dismiss,
				div { class: "assist-peek-handle" }
				span { "Tap here to dismiss · tap anything below to open" }
			}
		}
	}
}

/// The switch in Settings and in setup.
#[component]
pub fn PowerButtonSettings(heading: bool) -> Element {
	let mut status = use_signal(status);
	let mut error = use_signal(|| None::<String>);
	// The user picks the assistant in Android's settings, so read it again
	// when they come back from there.
	use_future(move || async move {
		let mut eval = document::eval(
			r#"
if (window.__assistStatus) window.__assistStatus.abort();
const control = new AbortController();
window.__assistStatus = control;
document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') dioxus.send(true);
}, { signal: control.signal });
await new Promise(() => {});
"#,
		);
		while eval.recv::<bool>().await.is_ok() {
			status.set(self::status());
		}
	});
	let mut apply = move |result: Result<Status, String>| match result {
		Ok(now) => {
			status.set(now);
			error.set(None);
		}
		Err(message) => error.set(Some(message)),
	};
	let current = status();
	const HOW_IT_WORKS: &str = "Press and hold the power button to open Zenosyne. When your phone is locked, it shows today's schedule without unlocking.";
	rsx! {
		if heading {
			crate::sleep::InfoTitle { title: "Power button", info: HOW_IT_WORKS }
		} else {
			p { class: "hint", "{HOW_IT_WORKS}" }
		}
		label { class: "settings-field",
			span { "Open Zenosyne with the power button" }
			input {
				r#type: "checkbox",
				checked: current.enabled,
				onchange: move |event| apply(set_enabled(event.checked())),
			}
		}
		if current.enabled && current.held {
			p { class: "setup-ok", "✓ Zenosyne is your digital assistant." }
		} else if current.enabled {
			div { class: "state-actions settings-title",
				button {
					class: "btn",
					r#type: "button",
					onclick: move |_| apply(open_assistant_settings()),
					"Choose digital assistant"
				}
				crate::app::settings::Info {
					title: "Choose digital assistant",
					text: "Choose Zenosyne as the Digital assistant app. If the power button still opens the power menu, set Settings → System → Gestures → Press and hold power button to Digital assistant. On Samsung, use Advanced features → Side button."
				}
			}
		} else if current.held {
			div { class: "settings-title",
				p { class: "setup-ok", role: "status", "Zenosyne is still your digital assistant." }
				crate::app::settings::Info {
					title: "Digital assistant",
					text: "Choose another digital assistant on the Android settings page that opened."
				}
			}
		}
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nothing_asks_for_a_quick_look_off_android() {
		assert!(!take_peek_request());
		assert_eq!(status(), Status::default());
	}
}

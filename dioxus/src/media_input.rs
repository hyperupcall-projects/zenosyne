//! Native Android capture; temporary files are private and never attached to tasks.
use serde_json::{Value, json};

pub fn request(value: Value) -> Result<Value, String> {
	#[cfg(target_os = "android")]
	{
		zenosyne_core::android::run(
			"dev.kofler.zenosyne.input.MediaInput",
			&value,
			"Android media input",
		)
		.map_err(|error| error.to_string())
	}
	#[cfg(not(target_os = "android"))]
	{
		let _ = value;
		Err("Native media capture is available in the Android app.".into())
	}
}
pub fn cancel(id: &str) {
	let _ = request(json!({"op":"cancel", "id":id}));
}
/// Puts text on the clipboard: Android's own in the app, the web view's
/// elsewhere. `label` names the clip where Android shows it.
pub fn copy(label: &str, text: &str) -> Result<(), String> {
	#[cfg(target_os = "android")]
	{
		request(json!({"op":"copy","id":"copy","label":label,"text":text})).map(|_| ())
	}
	#[cfg(not(target_os = "android"))]
	{
		let _ = label;
		let text = serde_json::to_string(text).map_err(|error| error.to_string())?;
		dioxus::prelude::document::eval(&format!("navigator.clipboard.writeText({text})"));
		Ok(())
	}
}

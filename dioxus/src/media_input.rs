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

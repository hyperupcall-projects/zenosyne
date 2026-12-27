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

/// Whether [`Capture`] works on this device.
pub const CAPTURES: bool = cfg!(target_os = "android");

/// A photo or recording on its way from the phone. Its file is deleted once
/// it was read, or when this is dropped.
pub struct Capture {
	id: String,
}

impl Capture {
	/// Opens the camera ("camera"), the pictures ("picture") or the
	/// microphone ("voice").
	pub fn start(source: &str) -> Result<Self, String> {
		static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
		let id = format!(
			"capture-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
		);
		request(json!({"op":"start","id":id,"source":source}))?;
		Ok(Self { id })
	}

	/// Names it for [`Self::stop`], which ends a recording and keeps it.
	pub fn id(&self) -> String {
		self.id.clone()
	}

	pub fn stop(id: &str) {
		let _ = request(json!({"op":"stop","id":id}));
	}

	/// What was captured, or `None` when it was called off.
	pub async fn bytes(&self) -> Result<Option<Vec<u8>>, String> {
		self.followed(|_| {}).await
	}

	/// The same, with `follow` told all the while what the phone says about it.
	/// A recording has a "phase" and a "level".
	pub async fn followed(
		&self,
		mut follow: impl FnMut(&Value),
	) -> Result<Option<Vec<u8>>, String> {
		loop {
			tokio::time::sleep(std::time::Duration::from_millis(50)).await;
			let value = request(json!({"op":"poll","id":self.id}))?;
			follow(&value);
			if value["cancelled"].as_bool() == Some(true) {
				return Ok(None);
			}
			if let Some(path) = value["path"].as_str() {
				let path = path.to_owned();
				return crate::editor::worker(move || {
					let bytes = std::fs::read(&path).map_err(|error| error.to_string());
					let _ = std::fs::remove_file(&path);
					bytes.map(Some)
				})
				.await;
			}
		}
	}
}

impl Drop for Capture {
	fn drop(&mut self) {
		cancel(&self.id);
	}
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

//! Drafts handed over by the Android Sharesheet.

use std::{fs, path::PathBuf};

use dioxus::prelude::*;
use serde::Deserialize;

use super::{polling::Session, sheets::NewItemSheet};
use crate::{ai_input::Capture, day};

#[derive(Clone, Deserialize)]
struct SharedText {
	text: String,
	title: Option<String>,
}

impl SharedText {
	fn draft(self) -> (String, String) {
		let title = self
			.title
			.as_deref()
			.into_iter()
			.chain(std::iter::once(self.text.as_str()))
			.flat_map(str::lines)
			.map(str::trim)
			.find(|line| !line.is_empty())
			.unwrap_or("Shared text")
			.chars()
			.take(120)
			.collect();
		(title, self.text)
	}
}

#[derive(Clone)]
enum SharedItem {
	Text(SharedText),
	Picture,
}

fn next_share() -> Option<(PathBuf, SharedItem)> {
	// Android's launcher setup points HOME to the same filesDir the receiver uses.
	let directory = PathBuf::from(std::env::var_os("HOME")?).join("incoming-shares");
	let mut entries: Vec<_> = fs::read_dir(directory)
		.ok()?
		.flatten()
		.filter(|entry| {
			matches!(
				entry.path().extension().and_then(|ext| ext.to_str()),
				Some("json" | "image")
			)
		})
		.collect();
	entries.sort_by_cached_key(|entry| {
		(
			entry.metadata().and_then(|meta| meta.modified()).ok(),
			entry.file_name(),
		)
	});
	entries.into_iter().find_map(|entry| {
		let path = entry.path();
		if path.extension().is_some_and(|ext| ext == "image") {
			return Some((path, SharedItem::Picture));
		}
		let text = fs::read(&path).ok()?;
		let text = serde_json::from_slice(&text).ok()?;
		Some((path, SharedItem::Text(text)))
	})
}

#[component]
pub(super) fn SharedCreateSheet() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let mut current = use_signal(next_share);
	use_future(move || async move {
		// Check on resume and while visible so a share also arrives when Android
		// brings an already-focused window to the front without a focus event.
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
			if current.peek().is_none()
				&& let Some(share) = next_share()
			{
				current.set(Some(share));
			}
		}
	});
	let Some((path, item)) = current() else {
		return rsx! {};
	};
	let (capture, initial_text, shared_picture) = match item {
		SharedItem::Text(text) => (Capture::Manual, text.draft(), None),
		SharedItem::Picture => (Capture::Upload, Default::default(), Some(path.clone())),
	};
	let day = day::today(&config.read().calendar);
	let key = path.to_string_lossy().into_owned();
	rsx! {
		div { class: "shared-create-sheet", key: "{key}",
			NewItemSheet {
				day,
				capture,
				initial_text,
				shared_picture,
				on_close: move |()| {
					let _ = fs::remove_file(&path);
					current.set(next_share());
				},
			}
		}
	}
}

//! Every button in the app is the springy one.

use std::path::{Path, PathBuf};

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
	for entry in std::fs::read_dir(directory).unwrap() {
		let path = entry.unwrap().path();
		if path.is_dir() {
			sources(&path, found);
		} else if path.extension().is_some_and(|extension| extension == "rs") {
			found.push(path);
		}
	}
}

/// The view source, without a trailing test module.
fn production_code(code: &str) -> &str {
	for marker in [
		"#[cfg(test)]\nmod tests {",
		"#[cfg(test)]\npub(crate) mod tests {",
		"#[cfg(test)]\npub mod tests {",
	] {
		if let Some((production, _)) = code.split_once(marker) {
			return production;
		}
	}
	code
}

/// Whether `code` brings iced's own `button` into a view.
fn takes_iceds_button(code: &str) -> bool {
	if code.contains("iced::widget::button") || code.contains("iced::widget::Button") {
		return true;
	}
	code.split("widget::{").skip(1).any(|rest| {
		let names = rest.split('}').next().unwrap();
		names
			.split(|c: char| !c.is_alphanumeric() && c != '_')
			.any(|name| name == "button" || name == "Button")
	})
}

#[test]
fn no_view_uses_iceds_stiff_button() {
	let mut files = Vec::new();
	sources(
		&Path::new(env!("CARGO_MANIFEST_DIR")).join("desktop"),
		&mut files,
	);
	assert!(files.len() > 50);
	let stiff: Vec<_> = files
		.into_iter()
		.filter(|path| !path.ends_with("ui/button.rs") && !path.ends_with("tests.rs"))
		.filter(|path| {
			let code = std::fs::read_to_string(path).unwrap();
			// Tests may put any button inside the widget they are about.
			takes_iceds_button(production_code(&code))
		})
		.collect();
	assert!(
		stiff.is_empty(),
		"use `crate::ui::button` instead: {stiff:?}"
	);
}

#[test]
fn a_nested_import_is_noticed() {
	assert!(takes_iceds_button(
		"use iced::{\n\twidget::{Space, button, row},\n};"
	));
	assert!(!takes_iceds_button(
		"use iced::widget::{Space, row};\nuse crate::ui::button;"
	));
	assert!(!takes_iceds_button(production_code(
		"use crate::ui::button;\n#[cfg(test)]\npub(crate) mod tests {\n\tuse iced::widget::button;\n}\n"
	)));
	assert!(takes_iceds_button(production_code(
		"#[cfg(test)]\nmod tests;\nuse iced::widget::button;\n"
	)));
}

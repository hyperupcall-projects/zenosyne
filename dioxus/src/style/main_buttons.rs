//! The button in the app's main color may be wider than the others, but not taller.
use std::collections::BTreeSet;
use std::path::Path;

/// Every file of a kind under one of the app's folders.
fn files(folder: &str, kind: &str) -> Vec<String> {
	fn read(folder: &Path, kind: &str, found: &mut Vec<String>) {
		for entry in std::fs::read_dir(folder).unwrap() {
			let path = entry.unwrap().path();
			if path.is_dir() {
				read(&path, kind, found);
			} else if path.extension().is_some_and(|extension| extension == kind) {
				found.push(std::fs::read_to_string(path).unwrap());
			}
		}
	}
	let mut found = Vec::new();
	let here = Path::new(env!("CARGO_MANIFEST_DIR"));
	read(&here.join(folder), kind, &mut found);
	found
}

/// The classes that such a button has anywhere, besides the one of every button.
fn classes() -> BTreeSet<String> {
	let sources = files("src", "rs");
	let texts = sources.iter().flat_map(|source| source.split('"'));
	let buttons = texts
		.map(|text| text.split(' ').collect::<Vec<_>>())
		.filter(|classes| classes.contains(&"btn") && classes.contains(&"primary"));
	// A small one is less tall, which is fine.
	let others = buttons
		.flatten()
		.filter(|class| !["btn", "small"].contains(class));
	others.map(str::to_owned).collect()
}

#[test]
fn a_main_button_is_never_taller_than_the_others() {
	let classes = classes();
	for known in ["primary", "create-add", "food-wide", "fit-start"] {
		assert!(classes.contains(known), "{known}: {classes:?}");
	}
	let sheets = files("assets", "css");
	for rule in sheets.iter().flat_map(|sheet| sheet.split('}')) {
		let Some((selector, body)) = rule.rsplit_once('{') else {
			continue;
		};
		let is_one = selector.split(',').any(|selector| {
			let last = selector.split_whitespace().next_back().unwrap_or("");
			let mut of_last = last.split(['.', ':']).skip(1);
			of_last.any(|class| classes.contains(class))
		});
		let sizes = ["height:", "min-height:", "font-size:"];
		let taller = body
			.split([';', '\n'])
			.find(|line| sizes.iter().any(|size| line.trim().starts_with(size)));
		assert!(
			!is_one || taller.is_none(),
			"{} has {}",
			selector.trim(),
			taller.unwrap_or_default().trim()
		);
	}
}

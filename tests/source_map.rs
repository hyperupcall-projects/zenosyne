//! `docs/source-map.md` matches the source, and modules are laid out as it says.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ROOTS: [&str; 3] = ["core/src", "desktop", "dioxus/src"];

fn root() -> &'static Path {
	Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
	for entry in std::fs::read_dir(directory).unwrap() {
		let path = entry.unwrap().path();
		if path.is_dir() {
			files(&path, found);
		} else {
			found.push(path);
		}
	}
}

/// What is between backticks in `text`.
fn names(text: &str) -> impl Iterator<Item = &str> {
	text.split('`').skip(1).step_by(2)
}

/// The modules the map names under each of `ROOTS`.
fn mapped(map: &str) -> [BTreeSet<String>; 3] {
	let mut found = [const { BTreeSet::new() }; 3];
	for line in map.lines().filter(|line| line.starts_with("| ")) {
		let cells: Vec<&str> = line.trim_matches('|').split('|').collect();
		// The heading of a table names the roots themselves.
		if cells.len() != 4 || line.contains("`core/src/`") {
			continue;
		}
		for (found, cell) in found.iter_mut().zip(&cells[1..]) {
			found.extend(names(cell).map(str::to_owned));
		}
	}
	found
}

fn map() -> String {
	std::fs::read_to_string(root().join("docs/source-map.md")).unwrap()
}

#[test]
fn everything_the_map_names_is_there() {
	let map = map();
	let mut missing = Vec::new();
	for (directory, names) in ROOTS.iter().zip(mapped(&map)) {
		assert!(names.len() > 40, "only {} under {directory}", names.len());
		for name in names {
			let path = format!("{directory}/{name}.rs");
			if !root().join(&path).is_file() {
				missing.push(path);
			}
		}
	}
	// `name` and `//!` are in the words about the layout.
	let paths = names(&map)
		.filter(|name| name.contains('/') && !name.contains(' '))
		.filter(|name| !name.starts_with("name/") && !name.starts_with("//"));
	for path in paths {
		let module = ROOTS
			.iter()
			.any(|directory| root().join(format!("{directory}/{path}.rs")).is_file());
		if !module && !root().join(path).exists() {
			missing.push(path.to_owned());
		}
	}
	assert!(missing.is_empty(), "not in the source: {missing:#?}");
}

#[test]
fn the_map_names_every_module() {
	let mut left_out = Vec::new();
	for (directory, named) in ROOTS.iter().zip(mapped(&map())) {
		let parts: &[&str] = if *directory == "desktop" {
			&["", "ui/"]
		} else {
			&[""]
		};
		for part in parts {
			for entry in std::fs::read_dir(root().join(directory).join(part)).unwrap() {
				let path = entry.unwrap().path();
				if path.extension().is_none_or(|extension| extension != "rs") {
					continue;
				}
				let name = format!("{part}{}", path.file_stem().unwrap().to_str().unwrap());
				if !named.contains(&name) {
					left_out.push(format!("{directory}/{name}.rs"));
				}
			}
		}
	}
	assert!(
		left_out.is_empty(),
		"add these to docs/source-map.md: {left_out:#?}"
	);
}

#[test]
fn a_module_is_beside_the_folder_of_its_parts() {
	let mut strays = Vec::new();
	for directory in ROOTS {
		let directory = root().join(directory);
		let mut found = Vec::new();
		files(&directory, &mut found);
		for path in found {
			if path.extension().is_none_or(|extension| extension != "rs") {
				continue;
			}
			let folder = path.parent().unwrap();
			if path.ends_with("mod.rs")
				|| (folder != directory && !folder.with_extension("rs").is_file())
			{
				strays.push(path);
			}
		}
	}
	assert!(strays.is_empty(), "laid out in another way: {strays:#?}");
}

//! Corners and shadows come from `core/src/theme.rs` in both apps, where
//! they are named for what a thing is, and not from numbers in a view.

use std::path::{Path, PathBuf};

use zenosyne_core::theme as look;

/// What may keep its own number, and why. Each has to be found, so that one
/// that is no longer needed goes.
const EXCEPTIONS: [(&str, &str); 5] = [
	// Not corners: circles drawn on a canvas, by their size.
	("desktop/ui/habits/charts.rs", "const RADIUS: f32 = 9.5;"),
	(
		"desktop/ui/calendar/preview.rs",
		"const BADGE_RADIUS: f32 = 7.5;",
	),
	// An icon, rounded by a share of whatever size it is.
	("dioxus/assets/screen_time.css", "border-radius: 22%;"),
	// These follow the outline of a picture, not a box.
	(
		"dioxus/assets/time_span.css",
		"filter: drop-shadow(0 1.5px 2px rgba(0, 0, 0, 0.15));",
	),
	(
		"dioxus/assets/food.css",
		"filter: drop-shadow(0 0 2px rgb(0 0 0 / 0.6));",
	),
];

fn root() -> &'static Path {
	Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn files(directory: &Path, extension: &str, found: &mut Vec<PathBuf>) {
	for entry in std::fs::read_dir(directory).unwrap() {
		let path = entry.unwrap().path();
		if path.is_dir() {
			files(&path, extension, found);
		} else if path.extension().is_some_and(|it| it == extension) {
			found.push(path);
		}
	}
}

/// Whether `text` starts with a number other than zero.
fn starts_with_size(text: &str) -> bool {
	let number: String = text
		.trim_start()
		.chars()
		.take_while(|c| c.is_ascii_digit() || *c == '.')
		.collect();
	// `6.0.into()` leaves the dot of the call behind.
	number
		.trim_end_matches('.')
		.parse::<f32>()
		.is_ok_and(|size| size > 0.0)
}

/// Whether a line of a desktop view rounds or casts by a number of its own.
fn strays_in_rust(line: &str) -> bool {
	let line = line.trim();
	if line.starts_with("//") {
		return false;
	}
	let after = |marker: &str| line.split(marker).skip(1).any(starts_with_size);
	let number_into = |marker: &str| {
		line.split(marker)
			.skip(1)
			.any(|rest| starts_with_size(rest) && rest.contains(".into()"))
	};
	number_into("radius: ")
		|| number_into("radius = ")
		|| after("RADIUS: f32 =")
		|| after(".rounded(")
		|| after("border::rounded(")
		|| after("blur_radius: ")
		|| [
			"top_left: ",
			"top_right: ",
			"bottom_left: ",
			"bottom_right: ",
		]
		.into_iter()
		.any(after)
}

/// Whether a declaration in the phone's stylesheet does.
fn strays_in_css(declaration: &str) -> bool {
	let Some((name, value)) = declaration.split_once(':') else {
		return false;
	};
	let (name, value) = (name.trim(), value.trim());
	if name.ends_with("radius") {
		// A `calc` takes a gap or an edge off a shared size.
		return !value.contains("var(--")
			&& value != "50%"
			&& value != "999px"
			&& value.split_whitespace().any(starts_with_size);
	}
	if name == "box-shadow" {
		// Rings are edges: they have no blur.
		return value.split(", ").any(|shadow| {
			let lengths: Vec<_> = shadow
				.split_whitespace()
				.filter(|part| part.starts_with(|c: char| c.is_ascii_digit() || c == '-'))
				.filter(|part| !part.starts_with("--"))
				.collect();
			lengths.get(2).is_some_and(|blur| starts_with_size(blur))
		});
	}
	value.contains("drop-shadow(") && !value.contains("var(--")
}

fn without_comments(css: &str) -> String {
	let mut plain = String::new();
	let mut rest = css;
	while let Some((before, comment)) = rest.split_once("/*") {
		plain.push_str(before);
		rest = comment.split_once("*/").map_or("", |(_, after)| after);
	}
	plain.push_str(rest);
	plain
}

/// Each rule's selector and what is in it, those inside a media query too.
fn rules(css: &str) -> Vec<(String, String)> {
	without_comments(css)
		.split('}')
		.filter_map(|rule| rule.rsplit_once('{'))
		.map(|(selector, body)| {
			let selector = selector.rsplit('{').next().unwrap();
			let selector = selector.split_whitespace().collect::<Vec<_>>().join(" ");
			(selector, body.to_owned())
		})
		.collect()
}

fn declarations(css: &str) -> Vec<String> {
	without_comments(css)
		.split(['{', '}', ';'])
		.map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
		.filter(|part| part.contains(':'))
		.collect()
}

#[test]
fn corners_and_shadows_are_the_shared_ones() {
	let mut strays = Vec::new();
	let mut views = vec![root().join("desktop/ui.rs")];
	files(&root().join("desktop/ui"), "rs", &mut views);
	views.retain(|path| !path.ends_with("tests.rs"));
	assert!(views.len() > 50);
	for path in views {
		let code = std::fs::read_to_string(&path).unwrap();
		let code = code.split("#[cfg(test)]\nmod tests {").next().unwrap();
		let name = path.strip_prefix(root()).unwrap().display().to_string();
		for line in code.lines().filter(|line| strays_in_rust(line)) {
			strays.push((name.clone(), line.trim().to_owned()));
		}
	}
	let mut sheets = Vec::new();
	files(&root().join("dioxus/assets"), "css", &mut sheets);
	assert!(sheets.len() > 5);
	for path in sheets {
		let css = std::fs::read_to_string(&path).unwrap();
		let name = path.strip_prefix(root()).unwrap().display().to_string();
		for found in declarations(&css)
			.into_iter()
			.filter(|it| strays_in_css(it))
		{
			strays.push((name.clone(), format!("{found};")));
		}
	}
	for (file, code) in EXCEPTIONS {
		let before = strays.len();
		strays.retain(|(name, line)| name != file || line != code);
		assert!(strays.len() < before, "no longer needed: {file}: {code}");
	}
	assert!(
		strays.is_empty(),
		"take these from `core/src/theme.rs`: {strays:#?}"
	);
}

/// Habits, Food, Cardio and Screen Time are tight throughout. What is still
/// round there is a dot, a thin bar or a circle, and is listed here.
#[test]
fn the_trackers_keep_tight_corners_and_shadows() {
	const ROUND: [(&str, &str); 12] = [
		("food.css", ".food-budget-key i"),
		("food.css", ".food-macro-name i, .food-amount-energy i"),
		("food.css", ".food-bar"),
		("food.css", ".food-bar-part"),
		("food.css", ".food-day i"),
		("food.css", ".food-bmi"),
		("fitness.css", ".fit-bar-mean"),
		("fitness.css", ".fit-dot"),
		("fitness.css", ".fit-ramp"),
		("screen_time.css", ".screen-meter"),
		("screen_time.css", ".screen-meter-fill"),
		("screen_time.css", ".screen-urge-wave"),
	];
	let mut loose = Vec::new();
	for sheet in ["food.css", "fitness.css", "screen_time.css"] {
		let css = std::fs::read_to_string(root().join("dioxus/assets").join(sheet)).unwrap();
		for (selector, body) in rules(&css) {
			let round = body.contains("radius: 999px") || body.contains("radius: 50%");
			let wide = body.contains("var(--shadow-card)");
			if wide || (round && !ROUND.contains(&(sheet, selector.as_str()))) {
				loose.push(format!("{sheet}: {selector}"));
			}
		}
	}
	assert!(loose.is_empty(), "tighten these: {loose:#?}");
}

#[test]
fn what_android_draws_for_screen_time_has_the_same_corners() {
	let android = root().join("dioxus/android");
	let overlays =
		std::fs::read_to_string(android.join("kotlin/dev/kofler/zenosyne/screentime/Overlays.kt"))
			.unwrap();
	for (name, radius) in [
		("RADIUS_CARD", look::RADIUS_CARD),
		("RADIUS_CONTROL", look::RADIUS_CONTROL),
	] {
		let line = format!("const val {name} = {radius}f\n");
		assert!(overlays.contains(&line), "{line}");
	}
	assert_eq!(
		overlays.matches("cornerRadius = ").count(),
		overlays.matches("cornerRadius = dp(RADIUS_").count()
	);
	let button =
		std::fs::read_to_string(android.join("res/drawable/screen_time_widget_button.xml"))
			.unwrap();
	assert!(button.contains(&format!("android:radius=\"{}dp\"", look::RADIUS_CONTROL)));
}

#[test]
fn the_extension_uses_the_same_corners_and_shadows() {
	let css = std::fs::read_to_string(root().join("webextension/popup.css")).unwrap();
	for (name, radius) in [
		("card", look::RADIUS_CARD),
		("row", look::RADIUS_ROW),
		("control", look::RADIUS_CONTROL),
		("small", look::RADIUS_SMALL),
	] {
		let line = format!("--ts-radius-{name}: {radius}px;");
		assert!(css.contains(&line), "{line}");
	}
	for (name, shadow) in [
		("card", look::FLOATING),
		("row", look::ROW),
		("button", look::BUTTON),
		("button-hover", look::BUTTON_HOVERED),
	] {
		let line = format!(
			"--ts-shadow-{name}: 0 {}px {}px rgba(0, 0, 0, {});",
			shadow.y, shadow.blur, shadow.alpha
		);
		assert!(css.contains(&line), "{line}");
	}
}

#[test]
fn strays_are_noticed() {
	for line in [
		"radius: 6.0.into(),",
		"style.border.radius = 4.0.into();",
		"const BAR_RADIUS: f32 = 4.0;",
		"border: Border::default().rounded(3),",
		"blur_radius: 3.0,",
		"top_left: 4.0,",
	] {
		assert!(strays_in_rust(line), "{line}");
	}
	for line in [
		"radius: 0.0.into(),",
		"radius: controls::RADIUS_ROW.into(),",
		"radius: (SIZE / 2.0).into(),",
		"// radius: 6.0.into(),",
	] {
		assert!(!strays_in_rust(line), "{line}");
	}
	for line in [
		"border-radius: 4px",
		"border-radius: 0 5px 5px 0",
		"box-shadow: 0 2px 8px #0004",
		"box-shadow: var(--shadow-round), 0 1px 4px red",
	] {
		assert!(strays_in_css(line), "{line}");
	}
	for line in [
		"border-radius: 0",
		"border-radius: 999px",
		"border-radius: calc(var(--radius-row) - 1px)",
		"box-shadow: inset 0 0 0 1.5px var(--accent)",
		"box-shadow: var(--shadow-round), 0 0 0 4px var(--card)",
	] {
		assert!(!strays_in_css(line), "{line}");
	}
}

//! What the app looks like while it opens.
//!
//! The styles, the theme and the fonts are in the head of the WebView's first
//! page, so there is never an element without them. `document::Style` is no
//! good for that: Dioxus adds its style only after the elements it came with
//! have been drawn, and every opening showed them bare for a moment.
//!
//! Until that page is there, Android shows the window's own background, which
//! `android/MainActivity.kt` and `Opening.kt` give the page's color.

use zenosyne_core::config::AppearanceSettings;

use crate::day::{self, Theme};
use crate::style;

/// The head of the first page, in the saved theme.
pub(crate) fn head() -> String {
	page_head(Theme::load(), &day::load_config().appearance)
}

/// The encoding comes first, as Dioxus's own page does not name one and the
/// styles are not plain ASCII. The theme is set before the styles that ask for it.
/// The font is asked for right away: it would otherwise only be read once there
/// is text, which would be missing until then.
fn page_head(theme: Theme, appearance: &AppearanceSettings) -> String {
	format!(
		"<meta charset=\"utf-8\">\
		 <script>Object.assign(document.documentElement.dataset, \
		 {{ theme: '{theme}', hue: '{hue}', motion: '{motion}' }});</script>\
		 <style>{rules}</style><style>{fonts}</style>\
		 <script>document.fonts.load('1em \"{family}\"').catch(() => {{}});</script>",
		theme = theme.name(),
		hue = appearance.hue.id(),
		motion = if appearance.animations { "on" } else { "off" },
		rules = *style::STYLESHEET,
		fonts = *style::FONT_FACE,
		family = zenosyne_core::fonts::FAMILY,
	)
}

/// The name of the Android style with this page's background, in
/// `android/res/values/page_colors.xml`.
#[cfg(any(target_os = "android", test))]
fn android_style(theme: Theme, hue: zenosyne_core::theme::calendar::Hue) -> String {
	format!("Page_{}_{}", theme.name().replace('-', "_"), hue.id())
}

/// Tells Android which background to open the app with from now on. Blocking.
#[cfg(target_os = "android")]
pub(crate) fn publish(theme: Theme, appearance: &AppearanceSettings) {
	let request = serde_json::json!({ "style": android_style(theme, appearance.hue) });
	if let Err(error) =
		zenosyne_core::android::run("dev.kofler.zenosyne.opening.Opening", &request, "Opening")
	{
		log::warn!("{error}");
	}
}

#[cfg(test)]
mod tests {
	use std::fmt::Write;
	use std::path::{Path, PathBuf};

	use zenosyne_core::theme::Scheme;
	use zenosyne_core::theme::calendar::Hue;

	use super::*;
	use crate::widget::hex;

	fn directory() -> &'static Path {
		Path::new(env!("CARGO_MANIFEST_DIR"))
	}

	fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
		for entry in std::fs::read_dir(directory).unwrap() {
			let path = entry.unwrap().path();
			if path.is_dir() {
				sources(&path, found);
			} else if path.extension().is_some_and(|it| it == "rs") {
				found.push(path);
			}
		}
	}

	#[test]
	fn the_first_page_comes_with_its_theme_styles_and_fonts() {
		let mut appearance = AppearanceSettings {
			hue: Hue::Teal,
			..Default::default()
		};
		appearance.animations = false;
		let head = page_head(Theme::Dark, &appearance);

		let at = |part: &str| head.find(part).unwrap_or_else(|| panic!("no {part:.60}"));
		let theme = at("{ theme: 'dark', hue: 'teal', motion: 'off' }");
		let rules = at(style::STYLESHEET.as_str());
		let fonts = at(style::FONT_FACE.as_str());
		// A browser looks for the encoding in the first 1024 bytes only.
		assert_eq!(at("<meta charset=\"utf-8\">"), 0);
		assert!(theme < rules);
		assert!(fonts < at("document.fonts.load('1em \"Zenosyne Sans\"')"));

		// Nothing in the styles ends them early, or is where Dioxus looks for
		// the end of the page's head and body to add to them.
		for (tag, count) in [
			("</style", 2),
			("</script", 2),
			("</head", 0),
			("</body", 0),
		] {
			assert_eq!(head.matches(tag).count(), count, "{tag}");
		}
		// Whatever had to be fetched could come after the first elements.
		for late in ["<link", "src=", "@import", "url(http"] {
			assert!(!head.contains(late), "{late}");
		}
	}

	#[test]
	fn no_styles_are_added_once_the_page_is_drawn() {
		let mut files = Vec::new();
		sources(&directory().join("src"), &mut files);
		assert!(files.len() > 100);
		for path in files {
			if path.ends_with("src/opening.rs") {
				continue;
			}
			let source = std::fs::read_to_string(&path).unwrap();
			for late in ["document::Style", "document::Link", "create_style"] {
				assert!(
					!source.contains(late),
					"{}: {late} comes after the elements it is for have been drawn. \
					 Put the styles in a sheet of `style.rs`.",
					path.display()
				);
			}
		}

		let main = std::fs::read_to_string(directory().join("src/main.rs")).unwrap();
		let launches: Vec<&str> = main.split("LaunchBuilder::").skip(1).collect();
		assert_eq!(launches.len(), 2, "one for Android and one for the desktop");
		for launch in launches {
			let launch = launch.split(".launch(App)").next().unwrap();
			assert!(launch.contains(".with_custom_head(opening::head())"));
		}
	}

	/// The background of each theme and hue, for Android's own styles: the
	/// file for a light phone and the one for a dark phone.
	fn page_colors() -> [(&'static str, String); 2] {
		const START: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
			<!-- Written by the tests of dioxus/src/opening.rs, which say how when\n\
			\x20    it no longer matches core/src/theme. -->\n<resources>\n";
		let color = |hue: Hue, scheme: Scheme| hex(hue.extended(scheme).background.base.color);
		let mut day = START.to_owned();
		let mut night = START.to_owned();
		for theme in Theme::ALL {
			let (base, by_day, by_night) = match theme {
				Theme::Light => ("PageLight", Scheme::Light, None),
				Theme::LightHighContrast => ("PageLight", Scheme::LightHighContrast, None),
				Theme::Dark => ("PageDark", Scheme::Dark, None),
				Theme::DarkHighContrast => ("PageDark", Scheme::DarkHighContrast, None),
				Theme::System => ("PageSystem", Scheme::Light, Some(Scheme::Dark)),
				Theme::SystemHighContrast => (
					"PageSystem",
					Scheme::LightHighContrast,
					Some(Scheme::DarkHighContrast),
				),
			};
			for hue in Hue::ALL {
				let style = android_style(theme, hue);
				let name = style.to_lowercase();
				let add = |file: &mut String, scheme| {
					writeln!(
						file,
						"    <color name=\"{name}\">{}</color>",
						color(hue, scheme)
					)
					.unwrap();
				};
				add(&mut day, by_day);
				if let Some(scheme) = by_night {
					add(&mut night, scheme);
				}
				writeln!(
					day,
					"    <style name=\"{style}\" parent=\"{base}\">\n        \
					 <item name=\"android:windowBackground\">@color/{name}</item>\n    </style>"
				)
				.unwrap();
			}
		}
		[
			("values/page_colors.xml", day + "</resources>\n"),
			("values-night/page_colors.xml", night + "</resources>\n"),
		]
	}

	#[test]
	fn android_opens_the_app_in_the_colors_of_its_page() {
		for (file, expected) in page_colors() {
			let path = directory().join("android/res").join(file);
			if std::env::var_os("ZENOSYNE_WRITE_PAGE_COLORS").is_some() {
				std::fs::create_dir_all(path.parent().unwrap()).unwrap();
				std::fs::write(&path, &expected).unwrap();
			}
			assert!(
				std::fs::read_to_string(&path).is_ok_and(|found| found == expected),
				"{} is out of date. Run this test with ZENOSYNE_WRITE_PAGE_COLORS=1.",
				path.display()
			);
		}
		let manifest = std::fs::read_to_string(directory().join("AndroidManifest.xml")).unwrap();
		let first = android_style(Theme::default(), Hue::default());
		assert!(manifest.contains(&format!("android:theme=\"@style/{first}\"")));
	}

	#[test]
	fn no_change_to_the_phone_ends_the_app() {
		// All that Android 14 has. Dioxus exits once its activity is made again.
		const CHANGES: [&str; 18] = [
			"mcc",
			"mnc",
			"locale",
			"touchscreen",
			"keyboard",
			"keyboardHidden",
			"navigation",
			"orientation",
			"screenLayout",
			"uiMode",
			"screenSize",
			"smallestScreenSize",
			"density",
			"layoutDirection",
			"colorMode",
			"grammaticalGender",
			"fontScale",
			"fontWeightAdjustment",
		];
		let manifest = std::fs::read_to_string(directory().join("AndroidManifest.xml")).unwrap();
		let (before, after) = manifest
			.split_once("android:name=\"dev.dioxus.main.MainActivity\"")
			.unwrap();
		let activity = before.rsplit_once("<activity").unwrap().1.to_owned()
			+ after.split_once('>').unwrap().0;
		let handled: Vec<&str> = activity
			.split_once("android:configChanges=\"")
			.and_then(|(_, rest)| rest.split_once('"'))
			.map(|(changes, _)| changes.split('|').collect())
			.unwrap_or_default();
		for change in CHANGES {
			assert!(handled.contains(&change), "{change}");
		}
	}
}
